//! Lo nuevo de lo que se sigue: está en Descargas hasta que la persona lo abre, lo baja o lo descarta, aunque
//! entre medias se cierre la app. Primero se guarda aquí y después se da por avisado; al revés, un cierre lo
//! perdería para siempre.
//!
//! Los enlaces de los canales y de los indexadores de la persona pueden llevar una clave suya: esos van al
//! Llavero, como la dirección de los canales, y en el archivo solo queda con qué buscarlos.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rune::credentials::Credentials;
use serde::{Deserialize, Serialize};
use undaload_engines::fallos::en_frase;
use undaload_engines::guardado;
use undaload_engines::hash::sha256_bytes;
use undaload_sources::SourceKind;
use undaload_sources::veto::{self, Donde};

use crate::altas::{self, Pedido};
use crate::consultor::ahora;
use crate::errores::{Aviso, Lleva, Sujeto};
use crate::personas::{Estreno, Persona, Salida};
use crate::runtime::{self, Evento, LLAVERO};
use crate::sitio;
use crate::state::{Resultado, State, Tono};

const ARCHIVO: &str = "novedades.json";
/// Con qué nombre van sus enlaces al Llavero.
const CUENTA: &str = "novedades";
/// Las que se enseñan sin pedirlo: un canal puede traer cien de golpe.
pub(crate) const A_LA_VISTA: usize = 20;
const SIETE_DIAS: i64 = 7 * 86_400;

/// Lo que se sabe de una novedad además de qué es.
#[derive(Clone, Debug, PartialEq)]
struct Apunte {
    cuando: i64,
    /// El canal que la tenía que bajar solo, mientras no lo haya hecho.
    por_bajar: Option<String>,
    /// Ya se ha dicho que no cabe.
    no_cabia: bool,
    /// Su enlace está en el Llavero y no se ha podido leer.
    sin_leer: Option<String>,
    /// Ya se ha abierto su ficha: se quita al salir de Descargas.
    mirada: bool,
}

/// Lo que acompaña a las listas de novedades y de obras nuevas.
#[derive(Debug, Default)]
pub struct Apuntes {
    de: HashMap<String, Apunte>,
    /// Las que aún esperan a que el Llavero dé su enlace.
    esperan: Vec<Guardada>,
    en_el_llavero: Direcciones,
    /// Las últimas que se han descartado, por si se deshace.
    descartadas: Descartadas,
    /// Ya se sabe cuánto queda en el disco, o que no se puede saber.
    disco_mirado: bool,
    /// Se han pedido ver todas.
    pub(crate) todas: bool,
}

#[derive(Debug, Default)]
struct Descartadas {
    novedades: Vec<(Resultado, Option<Apunte>)>,
    estrenos: Vec<(Estreno, Option<Apunte>)>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Guardado {
    novedades: Vec<Guardada>,
    obras: Vec<Obra>,
}

/// Un resultado, con lo justo para volver a enseñarlo y bajarlo.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Guardada {
    pedido: Pedido,
    tamano: Option<u64>,
    semillas: Option<u64>,
    cuando: i64,
    #[serde(default)]
    por_bajar: Option<String>,
    /// Con qué se busca su enlace en el Llavero.
    #[serde(default)]
    secreta: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Obra {
    persona: String,
    de: String,
    obra: String,
    titulo: String,
    salida: Hacer,
    cuando: i64,
}

/// Una [`Salida`] que se puede guardar.
#[derive(Clone, Debug, Serialize, Deserialize)]
enum Hacer {
    Copia(Box<Guardada>),
    Pagina(String),
    Buscar(String),
    Juego(String),
}

/// Por dónde se baja algo.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
struct Enlaces {
    magnet: Option<String>,
    torrent: Option<String>,
    directa: Option<String>,
    pagina: Option<String>,
}

/// Los enlaces que van al Llavero.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Direcciones(BTreeMap<String, Enlaces>);

impl std::fmt::Debug for Direcciones {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Direcciones({})", self.0.len())
    }
}

/// ¿Puede llevar su enlace una clave de la persona?
fn es_secreto(r: &Resultado) -> bool {
    r.hit.source == SourceKind::Torznab
}

impl Guardada {
    /// La que se escribe y, si es de los que no van en el archivo, su enlace.
    fn de(r: &Resultado, apunte: &Apunte) -> (Self, Option<Enlaces>) {
        let mut suya = Self {
            pedido: Pedido::de_resultado(r, None),
            tamano: r.hit.size,
            semillas: r.hit.seeders,
            cuando: apunte.cuando,
            por_bajar: apunte.por_bajar.clone(),
            secreta: apunte.sin_leer.clone(),
        };
        if !es_secreto(r) || suya.secreta.is_some() {
            return (suya, None);
        }
        suya.secreta = Some(sha256_bytes(r.clave().as_bytes()));
        let enlaces = suya.enlaces().map(EnlacesDe::sacar);
        (suya, enlaces)
    }

    fn enlaces(&mut self) -> Option<EnlacesDe<'_>> {
        match &mut self.pedido {
            Pedido::Resultado {
                magnet,
                torrent,
                directa,
                pagina,
                ..
            } => Some(EnlacesDe {
                magnet,
                torrent,
                directa,
                pagina,
            }),
            _ => None,
        }
    }

    fn resultado(mut self, enlaces: Option<Enlaces>) -> Option<(Resultado, Apunte)> {
        let sin_leer = self.secreta.take().filter(|_| enlaces.is_none());
        if let (Some(suyos), Some(enlaces)) = (self.enlaces(), enlaces) {
            suyos.poner(enlaces);
        }
        let (mut r, _) = altas::resultado_de(self.pedido)?;
        r.hit.size = self.tamano;
        r.hit.seeders = self.semillas;
        let apunte = Apunte {
            cuando: self.cuando,
            por_bajar: self.por_bajar,
            // Al abrir de nuevo se vuelve a decir: el aviso duró unos segundos.
            no_cabia: false,
            sin_leer,
            mirada: false,
        };
        Some((r, apunte))
    }
}

/// Los enlaces de un [`Pedido`], para sacarlos o volver a ponerlos.
struct EnlacesDe<'a> {
    magnet: &'a mut Option<String>,
    torrent: &'a mut Option<String>,
    directa: &'a mut Option<String>,
    pagina: &'a mut Option<String>,
}

impl EnlacesDe<'_> {
    fn sacar(self) -> Enlaces {
        Enlaces {
            magnet: self.magnet.take(),
            torrent: self.torrent.take(),
            directa: self.directa.take(),
            pagina: self.pagina.take(),
        }
    }

    fn poner(self, e: Enlaces) {
        *self.magnet = e.magnet;
        *self.torrent = e.torrent;
        *self.directa = e.directa;
        *self.pagina = e.pagina;
    }
}

/// Con qué se apunta una obra nueva, que no es el de ninguna copia.
fn de_obra(obra: &str) -> String {
    format!("obra {obra}")
}

/// Lee lo que quedó la última vez.
pub(crate) fn empezar(s: &mut State) {
    let Some(ruta) = s.entorno.junto_a_ajustes(ARCHIVO) else {
        return;
    };
    let guardado: Guardado =
        guardado::leer(&ruta, |b| serde_json::from_slice(b).ok()).unwrap_or_default();
    let vale = |titulo: &str| !veto::vetado(titulo, Donde::Corriente);
    for obra in guardado.obras.into_iter().filter(|o| vale(&o.titulo)) {
        if let Hacer::Copia(g) = &obra.salida
            && g.secreta.is_some()
        {
            // Sin su enlace ya no se puede bajar, pero sí buscar.
            let titulo = obra.titulo.clone();
            reponer_obra(
                s,
                Obra {
                    salida: Hacer::Buscar(titulo),
                    ..obra
                },
            );
            continue;
        }
        reponer_obra(s, obra);
    }
    let (secretas, claras): (Vec<_>, Vec<_>) = guardado
        .novedades
        .into_iter()
        .partition(|g| g.secreta.is_some());
    let claras = claras.into_iter().filter_map(|g| g.resultado(None));
    for (r, apunte) in claras.filter(|(r, _)| crate::consultor::se_admite(r, Donde::Corriente)) {
        s.apuntes.de.insert(r.clave(), apunte);
        s.novedades.push(r);
    }
    if secretas.is_empty() {
        return;
    }
    s.apuntes.esperan = secretas;
    let (llavero, buzon) = (s.entorno.llavero(), s.entorno.buzon());
    // macOS puede preguntar antes a la persona: la ventana no espera por eso.
    s.entorno.asa().spawn_blocking(move || {
        buzon.enviar(Evento::Direcciones(leer_direcciones(&llavero)));
    });
}

fn reponer_obra(s: &mut State, o: Obra) {
    let salida = match o.salida {
        Hacer::Copia(g) => match g.resultado(None) {
            Some((r, _)) => Salida::Copia(Box::new(r)),
            None => Salida::Buscar(o.titulo.clone()),
        },
        Hacer::Pagina(url) => Salida::Pagina(url),
        Hacer::Buscar(texto) => Salida::Buscar(texto),
        Hacer::Juego(id) => Salida::Juego(id),
    };
    s.apuntes.de.insert(de_obra(&o.obra), Apunte::de(o.cuando));
    let de_quien = Persona {
        id: o.persona.clone(),
        ..Persona::default()
    };
    s.estrenos.push(Estreno {
        clase: de_quien.clase(),
        persona: o.persona,
        de: o.de,
        obra: o.obra,
        titulo: o.titulo,
        salida,
    });
}

impl Apunte {
    fn de(cuando: i64) -> Self {
        Self {
            cuando,
            por_bajar: None,
            no_cabia: false,
            sin_leer: None,
            mirada: false,
        }
    }
}

/// Nada si el Llavero no se deja leer; que no haya ninguna no es un fallo.
fn leer_direcciones(llavero: &Credentials) -> Option<Direcciones> {
    let secreto = llavero
        .read_account(LLAVERO, CUENTA)
        .inspect_err(|e| undaload_sistema::diario::anotar("llavero", e))
        .ok()?;
    let leidas = secreto.and_then(|s| serde_json::from_slice(s.secret()).ok());
    Some(leidas.unwrap_or_default())
}

/// El Llavero ha contestado: lo que esperaba su enlace se enseña ya. Sin él se enseña igual, y se puede buscar.
pub(crate) fn recibir_direcciones(s: &mut State, leidas: Option<Direcciones>) {
    let leidas = leidas.unwrap_or_default();
    for g in std::mem::take(&mut s.apuntes.esperan) {
        let enlaces = g.secreta.as_ref().and_then(|id| leidas.0.get(id)).cloned();
        let Some((r, apunte)) = g.resultado(enlaces) else {
            continue;
        };
        if !crate::consultor::se_admite(&r, Donde::Corriente) {
            continue;
        }
        let clave = r.clave();
        if !s.novedades.iter().any(|n| n.clave() == clave) {
            s.apuntes.de.insert(clave, apunte);
            s.novedades.push(r);
        }
    }
    s.apuntes.en_el_llavero = leidas;
    cambian(s);
}

/// Si lo que se mandó guardar ha llegado al disco. Solo lo sabe lo que va detrás en la cola.
#[derive(Clone, Default)]
pub(crate) struct Consta(Arc<AtomicBool>);

impl Consta {
    pub(crate) fn ya(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

/// Guarda las dos listas por detrás y, cuando ya no se pueden perder, hace `luego`.
pub(crate) fn guardar(s: &mut State, luego: impl FnOnce() + Send + 'static) -> Consta {
    let consta = Consta::default();
    let Some(ruta) = s.entorno.junto_a_ajustes(ARCHIVO) else {
        consta.0.store(true, Ordering::Release);
        luego();
        return consta;
    };
    let hoy = ahora();
    let apunte = |clave: &str| {
        let suyo = s.apuntes.de.get(clave).cloned();
        suyo.unwrap_or_else(|| Apunte::de(hoy))
    };
    let mut direcciones = Direcciones::default();
    // Las que no se han podido leer siguen en el Llavero.
    let mut conservar: HashSet<String> = HashSet::new();
    let mut una = |r: &Resultado, apunte: &Apunte| {
        let (suya, enlaces) = Guardada::de(r, apunte);
        match (&suya.secreta, enlaces) {
            (Some(id), Some(enlaces)) => {
                direcciones.0.insert(id.clone(), enlaces);
            }
            (Some(id), None) => {
                conservar.insert(id.clone());
            }
            (None, _) => {}
        }
        suya
    };
    let mut novedades: Vec<Guardada> = s
        .novedades
        .iter()
        .map(|r| (r, apunte(&r.clave())))
        .filter(|(_, suyo)| !suyo.mirada)
        .map(|(r, suyo)| una(r, &suyo))
        .collect();
    novedades.extend(s.apuntes.esperan.iter().cloned());
    let obras = s
        .estrenos
        .iter()
        .map(|e| {
            let suyo = apunte(&de_obra(&e.obra));
            Obra {
                persona: e.persona.clone(),
                de: e.de.clone(),
                obra: e.obra.clone(),
                titulo: e.titulo.clone(),
                salida: match &e.salida {
                    // De una copia así se guarda qué buscar: el enlace no puede ir en claro.
                    Salida::Copia(r) if es_secreto(r) => Hacer::Buscar(e.titulo.clone()),
                    Salida::Copia(r) => Hacer::Copia(Box::new(Guardada::de(r, &suyo).0)),
                    Salida::Pagina(url) => Hacer::Pagina(url.clone()),
                    Salida::Buscar(texto) => Hacer::Buscar(texto.clone()),
                    Salida::Juego(id) => Hacer::Juego(id.clone()),
                },
                cuando: suyo.cuando,
            }
        })
        .collect();
    conservar.extend(s.apuntes.esperan.iter().filter_map(|g| g.secreta.clone()));
    let guardado = Guardado { novedades, obras };
    let datos = serde_json::to_vec(&guardado);
    let iguales = direcciones == s.apuntes.en_el_llavero && conservar.is_empty();
    s.apuntes.en_el_llavero = direcciones.clone();
    let (llavero, buzon) = (s.entorno.llavero(), s.entorno.buzon());
    let de_nuevo = s.al_dia.otra_firma();
    let suyo = consta.clone();
    s.entorno.en_fila(move || {
        let escrito = datos.map_err(Into::into);
        let escrito = escrito.and_then(|datos| guardado::guardar_con_anterior(&ruta, &datos));
        let bien = escrito.is_ok();
        if let Err(e) = escrito {
            let motivo = en_frase(e);
            buzon.enviar(Evento::NoSePudo(
                Sujeto::LaApp,
                tf!("No se pudo guardar lo nuevo de lo que sigues: {motivo}"),
            ));
        }
        suyo.0.store(bien, Ordering::Release);
        // El Llavero se pone al día aunque la lista no se haya podido escribir: la próxima vez ya no se vería que ha cambiado.
        let en_el_llavero =
            iguales || escribir_direcciones(&llavero, direcciones, &conservar, de_nuevo);
        if bien && en_el_llavero {
            luego();
        }
    });
    consta
}

/// Deja en el Llavero esos enlaces y los de `conservar` que ya hubiera.
fn escribir_direcciones(
    llavero: &Credentials,
    mut direcciones: Direcciones,
    conservar: &HashSet<String>,
    de_nuevo: bool,
) -> bool {
    if !conservar.is_empty() {
        let Some(hay) = leer_direcciones(llavero) else {
            // Escribir encima borraría lo que hay.
            return false;
        };
        let siguen = hay.0.into_iter().filter(|(id, _)| conservar.contains(id));
        direcciones.0.extend(siguen);
    }
    let fin = if direcciones.0.is_empty() {
        llavero.delete_account(LLAVERO, CUENTA).map(|_| ())
    } else {
        // El Llavero recuerda quién la creó: firmada de otra manera, la app tiene que crearla otra vez.
        if de_nuevo {
            let _ = llavero.delete_account(LLAVERO, CUENTA);
        }
        let datos = serde_json::to_vec(&direcciones).unwrap_or_default();
        llavero.write_account(LLAVERO, CUENTA, &datos)
    };
    fin.inspect_err(|e| undaload_sistema::diario::anotar("llavero", e))
        .is_ok()
}

/// Lo que se hizo con las listas de antes hay que volver a hacerlo.
fn cambian(s: &mut State) {
    crate::continuar::ensuciar(s);
    s.biblioteca.semana_al_dia = false;
}

/// Llegan estas. Las que ya estaban a la vista no se repiten; devuelve las demás.
pub(crate) fn llegan(s: &mut State, nuevas: &[Resultado]) -> Vec<Resultado> {
    let mut hay: HashSet<String> = s.novedades.iter().map(Resultado::clave).collect();
    let recien: Vec<Resultado> = nuevas
        .iter()
        .filter(|r| hay.insert(r.clave()))
        .cloned()
        .collect();
    if recien.is_empty() {
        return recien;
    }
    let cuando = ahora();
    for r in &recien {
        s.apuntes.de.insert(r.clave(), Apunte::de(cuando));
    }
    s.novedades.splice(0..0, recien.iter().cloned());
    cambian(s);
    recien
}

/// Una obra nueva de alguien a quien se sigue.
pub(crate) fn llega_obra(s: &mut State, estreno: Estreno) {
    s.apuntes
        .de
        .insert(de_obra(&estreno.obra), Apunte::de(ahora()));
    s.estrenos.retain(|e| e.obra != estreno.obra);
    s.estrenos.insert(0, estreno);
    cambian(s);
}

/// La persona la ha abierto o ya se está bajando.
pub(crate) fn quitar(s: &mut State, clave: &str) {
    let antes = s.novedades.len();
    s.novedades.retain(|r| r.clave() != clave);
    s.apuntes.de.remove(clave);
    if s.novedades.len() < antes {
        cambian(s);
        guardar(s, || ());
    }
}

/// La persona la ha abierto sin salir de Descargas. Deja de ser nueva, y su fila se queda hasta que se vaya de ahí.
pub(crate) fn mirada(s: &mut State, clave: &str) {
    if !s.novedades.iter().any(|r| r.clave() == clave) {
        return;
    }
    let de = &mut s.apuntes.de;
    let suyo = de
        .entry(clave.to_owned())
        .or_insert_with(|| Apunte::de(ahora()));
    if suyo.mirada {
        return;
    }
    suyo.mirada = true;
    suyo.por_bajar = None;
    guardar(s, || ());
}

/// ¿Es de esa serie?
pub(crate) fn es_de(r: &Resultado, serie: &str) -> bool {
    let titulo = crate::formato::titulo(&r.hit.title).to_lowercase();
    titulo.starts_with(&serie.to_lowercase())
}

/// Lleva a la primera de esa serie, y el teclado con ella: que se sepa cuál es aunque ya se estuviera en Descargas.
pub(crate) fn ensenar(s: &mut State, serie: &str) {
    s.ir_a(crate::state::Pantalla::Descargas);
    let Some(cual) = s.novedades.iter().position(|r| es_de(r, serie)) else {
        return;
    };
    // Las que no caben a la primera están recogidas.
    s.apuntes.todas |= cual >= A_LA_VISTA;
    let clave = format!("novedad-{}", s.novedades[cual].clave());
    s.donde.ensenar(clave, "abrir-ficha");
}

/// Se sale de Descargas: las que se han mirado ya no están al volver.
pub(crate) fn quitar_las_miradas(s: &mut State) {
    let de = &mut s.apuntes.de;
    let antes = s.novedades.len();
    s.novedades.retain(|r| {
        let clave = r.clave();
        let se_va = de.get(&clave).is_some_and(|a| a.mirada);
        if se_va {
            de.remove(&clave);
        }
        !se_va
    });
    if s.novedades.len() < antes {
        cambian(s);
    }
}

/// Lo mismo con una obra.
pub(crate) fn quitar_obra(s: &mut State, obra: &str) {
    s.estrenos.retain(|e| e.obra != obra);
    s.apuntes.de.remove(&de_obra(obra));
    cambian(s);
    guardar(s, || ());
}

/// La persona no la quiere: ni se enseña ni se baja sola.
pub fn descartar(s: &mut State, clave: &str) {
    let (fuera, quedan) = std::mem::take(&mut s.novedades)
        .into_iter()
        .partition(|r| r.clave() == clave);
    s.novedades = quedan;
    descartadas(s, fuera, Vec::new());
}

pub fn descartar_obra(s: &mut State, obra: &str) {
    let (fuera, quedan) = std::mem::take(&mut s.estrenos)
        .into_iter()
        .partition(|e| e.obra == obra);
    s.estrenos = quedan;
    descartadas(s, Vec::new(), fuera);
}

/// Todas las de la lista de novedades.
pub fn descartar_todas(s: &mut State) {
    let fuera = std::mem::take(&mut s.novedades);
    descartadas(s, fuera, Vec::new());
}

fn descartadas(s: &mut State, novedades: Vec<Resultado>, estrenos: Vec<Estreno>) {
    let cuantas = novedades.len() + estrenos.len();
    if cuantas == 0 {
        return;
    }
    let de_una = novedades
        .first()
        .map(crate::obra::de_resultado)
        .or_else(|| estrenos.first().map(|e| e.titulo.clone()));
    let de = &mut s.apuntes.de;
    s.apuntes.descartadas = Descartadas {
        novedades: novedades
            .into_iter()
            .map(|r| {
                let suyo = de.remove(&r.clave());
                (r, suyo)
            })
            .collect(),
        estrenos: estrenos
            .into_iter()
            .map(|e| {
                let suyo = de.remove(&de_obra(&e.obra));
                (e, suyo)
            })
            .collect(),
    };
    cambian(s);
    guardar(s, || ());
    s.poner_aviso(Aviso {
        texto: if cuantas == 1 {
            t!("Descartada").to_owned()
        } else {
            tf!("{cuantas} descartadas")
        },
        detalle: de_una.filter(|_| cuantas == 1).unwrap_or_default(),
        tono: Tono::Bien,
        hasta: None,
        lleva: Some(Lleva::ReponerNovedades),
    });
}

/// Vuelve a poner lo último que se ha descartado.
pub fn reponer(s: &mut State) {
    let Descartadas {
        novedades,
        estrenos,
    } = std::mem::take(&mut s.apuntes.descartadas);
    for (r, suyo) in novedades.into_iter().rev() {
        s.apuntes.de.extend(suyo.map(|a| (r.clave(), a)));
        s.novedades.insert(0, r);
    }
    for (e, suyo) in estrenos.into_iter().rev() {
        s.apuntes.de.extend(suyo.map(|a| (de_obra(&e.obra), a)));
        s.estrenos.insert(0, e);
    }
    cambian(s);
    guardar(s, || ());
}

/// Baja sola la de un canal. Si no cabe, se dice una vez y se queda esperando a que haya sitio.
pub(crate) fn bajar_sola(s: &mut State, r: &Resultado, canal: Option<&str>) {
    // La carpeta del canal manda sobre las reglas.
    let suya = canal.and_then(|id| crate::canales::dentro::carpeta_de(s, id));
    let destino = suya
        .clone()
        .or_else(|| runtime::segun_regla(s, &crate::reglas::Cosa::de_resultado(r)));
    let clave = r.clave();
    let ya_dicho = s.apuntes.de.get(&clave).is_some_and(|a| a.no_cabia);
    if let (Some(canal), Some(suyo)) = (canal, s.apuntes.de.get_mut(&clave)) {
        suyo.por_bajar = Some(canal.to_owned());
    }
    // Al abrir, el canal puede contestar antes que el disco. Se vuelve a mirar en cuanto conteste.
    if canal.is_some() && s.disco.is_none() && !s.apuntes.disco_mirado {
        return;
    }
    // Lo que se baja solo no abre cuadros.
    let no_cabe = sitio::no_cabe(s, r.hit.size, destino.as_deref())
        .or_else(|| sitio::no_cabe(s, r.hit.size, None));
    match no_cabe {
        Some(_) if ya_dicho => {}
        Some(libre) => {
            if let Some(suyo) = s.apuntes.de.get_mut(&clave) {
                suyo.no_cabia = true;
            }
            let frase = sitio::frase(r.hit.size.unwrap_or_default(), libre);
            let luego = if canal.is_some() {
                t!(" Se descargará sola cuando haya sitio.")
            } else {
                ""
            };
            s.avisar(
                Tono::Mal(Sujeto::llamado(crate::obra::de_resultado(r))),
                format!("{frase}{luego}"),
            );
        }
        None => crate::canales::dentro::pedir(s, r, suya),
    }
}

/// La persona ha cancelado su descarga: no se vuelve a pedir sola.
pub(crate) fn no_bajar(s: &mut State, clave: &str) {
    let pendiente = s.apuntes.de.get_mut(clave).and_then(|a| a.por_bajar.take());
    if pendiente.is_some() {
        guardar(s, || ());
    }
}

/// Se sabe cuánto queda en el disco: quizá cabe algo que esperaba.
pub(crate) fn al_mirar_el_disco(s: &mut State) {
    s.apuntes.disco_mirado = true;
    reintentar(s, false);
}

/// Vuelve a pedir lo que un canal tenía que bajar y no se pudo. Lo que ha fallado se deja para la vuelta de los
/// canales: probar cada pocos segundos sería avisar cada pocos segundos.
pub(crate) fn reintentar(s: &mut State, tambien_lo_fallado: bool) {
    let baja_solo = |id: &str| {
        let canales = &s.preferencias.canales;
        canales.iter().any(|c| c.id == id && c.bajar)
    };
    let pendientes: Vec<(Resultado, String)> = s
        .novedades
        .iter()
        .filter_map(|r| {
            let clave = r.clave();
            let canal = s.apuntes.de.get(&clave)?.por_bajar.clone()?;
            let toca = match s.altas.get(&clave) {
                None => true,
                // La que sigue buscando no se pide otra vez.
                Some(alta) => alta.fallo.is_some() && !alta.sigue && tambien_lo_fallado,
            };
            (toca && baja_solo(&canal) && r.descargable()).then(|| (r.clone(), canal))
        })
        .collect();
    for (r, canal) in pendientes {
        if s.descarga_de(&r).is_some() {
            quitar(s, &r.clave());
        } else {
            bajar_sola(s, &r, Some(&canal));
        }
    }
}

/// ¿Ha llegado en los últimos siete días?
fn de_la_semana(s: &State, clave: &str, hasta: i64) -> bool {
    s.apuntes
        .de
        .get(clave)
        .is_none_or(|a| a.cuando > hasta - SIETE_DIAS)
}

/// Los episodios nuevos de la semana que acaba en `hasta`.
pub(crate) fn episodios(s: &State, hasta: i64) -> impl Iterator<Item = &Resultado> {
    s.novedades
        .iter()
        .filter(move |r| de_la_semana(s, &r.clave(), hasta))
}

/// Las obras nuevas de esa semana.
pub(crate) fn obras(s: &State, hasta: i64) -> impl Iterator<Item = &Estreno> {
    s.estrenos
        .iter()
        .filter(move |e| de_la_semana(s, &de_obra(&e.obra), hasta))
}

#[cfg(test)]
mod tests;
