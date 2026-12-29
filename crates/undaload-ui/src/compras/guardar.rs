//! Guardar lo comprado: qué archivos, dónde, y si lo guardado sigue bien y es lo último.
//!
//! Cada archivo es una descarga corriente a la carpeta elegida: se reanuda si se corta y pasa por el mismo
//! análisis que todo. itch.io no publica la huella de lo que vende, así que al llegar se mira que mida lo que
//! dice, y se apunta la huella de ese momento: con ella se sabe después si la copia ha cambiado.
//!
//! Una versión nueva va a su propia carpeta. La anterior no se toca nunca.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use undaload_engines::EstadoDescarga;
use undaload_engines::control::TipoContenido;
use undaload_engines::directa::id_con_huella;
use undaload_engines::fallos::{Diciendo as _, HaFallado as _};
use undaload_engines::salud::volumen_ausente;
use undaload_sources::compras::{Archivo, Para, Tipo, Version};
use undaload_sources::cuentas::Sitio;

use super::{Compras, Cuadro, Mal, Noticia, ParaQue};
use crate::biblioteca::acciones;
use crate::descarga::{self, Que};
use crate::errores::Sujeto;
use crate::runtime::{self, Evento, preferir};
use crate::state::{Dialogo, State, Tono, Verificacion};
use crate::visor::Especie;
use crate::{cuentas, formato, sitio};

/// Cada cuánto se mira solo si hay versiones nuevas, si la persona lo ha encendido.
const CADA: i64 = 24 * 3_600;

/// Lo que la persona quiere guardar, y dónde.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Gustos {
    /// Dónde; vacía es en la de juegos.
    pub carpeta: PathBuf,
    /// Lo de qué sistemas.
    pub para: BTreeSet<Para>,
    /// También la música, los libros y lo demás que lo acompaña.
    pub extras: bool,
    /// Bajar las versiones nuevas de lo guardado sin preguntar.
    pub solas: bool,
}

impl Default for Gustos {
    fn default() -> Self {
        Self {
            carpeta: PathBuf::new(),
            para: BTreeSet::from([Para::Mac]),
            extras: false,
            solas: false,
        }
    }
}

/// Cómo está una copia.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Salud {
    /// Mide lo que dice itch.io y sigue como llegó.
    #[default]
    Bien,
    /// Llegó midiendo otra cosa que la que dice itch.io.
    NoMide,
    /// El análisis no la dio por buena.
    ConDudas,
    /// Ha cambiado desde que llegó.
    Cambiada,
    /// Su disco está, y ella no.
    Falta,
    /// Su disco no está puesto.
    SinDisco,
}

impl Salud {
    /// Lo que se dice de ella.
    pub fn frase(self) -> &'static str {
        match self {
            Self::Bien => t!("Guardado"),
            Self::NoMide => t!("No mide lo que dice itch.io"),
            Self::ConDudas => t!("El análisis no lo da por bueno"),
            Self::Cambiada => t!("Ha cambiado desde que lo guardaste"),
            Self::Falta => t!("Ya no está donde se guardó"),
            Self::SinDisco => t!("Su disco no está conectado"),
        }
    }

    /// Lo mismo en una palabra o dos, para lo que va encima de una portada.
    pub fn corta(self) -> &'static str {
        match self {
            Self::Bien => t!("Guardado"),
            Self::NoMide => t!("Mide otra cosa"),
            Self::ConDudas => t!("Sin garantías"),
            Self::Cambiada => t!("Ha cambiado"),
            Self::Falta => t!("Falta"),
            Self::SinDisco => t!("Sin su disco"),
        }
    }

    /// ¿Hay que volver a bajarla para tener copia?
    pub fn no_vale(self) -> bool {
        matches!(self, Self::NoMide | Self::Cambiada | Self::Falta)
    }
}

/// Un archivo guardado.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Copia {
    /// Número del juego.
    pub juego: u64,
    /// Cómo era en itch.io al guardarlo.
    pub archivo: Archivo,
    pub ruta: PathBuf,
    /// La descarga con la que llegó.
    pub descarga: String,
    /// Lo que mide.
    pub tamano: u64,
    /// Su huella al llegar.
    pub sha256: String,
    /// Cuándo, en segundos Unix.
    pub cuando: i64,
    #[serde(default)]
    pub salud: Salud,
}

/// Un archivo que se está bajando para guardarlo.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Encargo {
    pub juego: u64,
    pub archivo: Archivo,
    /// Su descarga.
    pub descarga: String,
}

/// Una descarga por pedir.
struct Pedido {
    id: String,
    url: String,
    nombre: String,
    carpeta: PathBuf,
}

/// Cómo está un archivo respecto a lo guardado.
#[derive(Clone, Debug, PartialEq)]
pub enum Estado<'a> {
    /// No hay copia.
    Sin,
    /// Bajando, y cuánto lleva de 0 a 1.
    Bajando(f32),
    /// Parada en Descargas: allí se dice por qué y qué hacer.
    Parada,
    /// Guardado.
    Copia(&'a Copia),
    /// Guardado, y hay otra versión.
    Vieja(&'a Copia),
}

/// Cómo está un archivo de un juego.
pub fn estado<'a>(s: &'a State, juego: u64, a: &Archivo) -> Estado<'a> {
    let c = &s.compras;
    if let Some(e) = c
        .registro
        .encargos
        .iter()
        .find(|e| e.juego == juego && e.archivo.id == a.id)
    {
        return match s.fila_por_id(&e.descarga) {
            Some(f) if f.estado == EstadoDescarga::Error => Estado::Parada,
            Some(f) => Estado::Bajando((f.progreso / 100.0).clamp(0.0, 1.0) as f32),
            None => Estado::Bajando(0.0),
        };
    }
    match ultima(c, juego, a.id) {
        None => Estado::Sin,
        Some(copia) if a.version.es_otra(&copia.archivo.version) => Estado::Vieja(copia),
        Some(copia) => Estado::Copia(copia),
    }
}

/// La última copia de un archivo.
fn ultima(c: &Compras, juego: u64, archivo: u64) -> Option<&Copia> {
    c.copias(juego)
        .filter(|x| x.archivo.id == archivo)
        .max_by_key(|x| x.cuando)
}

/// Los archivos de un juego de los que hay otra versión que la guardada. Cuenta también uno que haya ocupado el
/// puesto del guardado: hay autores que quitan el viejo y suben otro.
pub fn nuevas(s: &State, juego: u64) -> Vec<&Archivo> {
    let c = &s.compras;
    let Some(hay) = c.archivos(juego) else {
        return Vec::new();
    };
    let guardados: BTreeSet<u64> = c.copias(juego).map(|x| x.archivo.id).collect();
    if guardados.is_empty() {
        return Vec::new();
    }
    let releva = |a: &Archivo| {
        !guardados.contains(&a.id)
            && c.copias(juego).any(|x| {
                let g = &x.archivo;
                hay.iter().all(|h| h.id != g.id)
                    && (g.tipo, g.demo, &g.para) == (a.tipo, a.demo, &a.para)
            })
    };
    hay.iter()
        .filter(|a| a.se_baja())
        .filter(|a| {
            ultima(c, juego, a.id).map_or_else(
                || releva(a),
                |copia| a.version.es_otra(&copia.archivo.version),
            )
        })
        .collect()
}

/// Los archivos de un juego que entran en lo que quiere la persona. La demo, solo si no hay otra cosa.
fn elegidos<'a>(archivos: &'a [Archivo], g: &Gustos) -> Vec<&'a Archivo> {
    let para: Vec<Para> = g.para.iter().copied().collect();
    let entra = |a: &&Archivo| {
        a.se_baja()
            && match a.tipo {
                Tipo::Principal => a.sirve_en(&para),
                Tipo::Extra => g.extras,
            }
    };
    let enteros = archivos
        .iter()
        .any(|a| a.tipo == Tipo::Principal && !a.demo && entra(&a));
    archivos
        .iter()
        .filter(entra)
        .filter(|a| !a.demo || !enteros)
        .collect()
}

/// Lo que se guardaría.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cuenta {
    /// De cuántos juegos aún no se sabe qué archivos tienen.
    pub por_saber: usize,
    /// De cuántos no se ha podido saber.
    pub sin_saber: usize,
    /// Cuántos no tienen nada de lo elegido.
    pub sin_nada: usize,
    /// Cuántos están ya guardados enteros.
    pub ya: usize,
    /// Qué archivos: el juego y el número del archivo.
    pub archivos: Vec<(u64, u64)>,
    /// Lo que ocupan.
    pub ocupan: u64,
    /// Alguno no dice cuánto mide.
    pub a_ojo: bool,
}

/// Echa la cuenta de lo que se guardaría de esos juegos.
pub fn cuenta(s: &State, juegos: &[u64]) -> Cuenta {
    let c = &s.compras;
    let g = &s.preferencias.compras;
    let mut cuenta = Cuenta::default();
    for juego in juegos {
        let Some(hay) = c.archivos(*juego) else {
            if c.sin_saber.contains_key(juego) {
                cuenta.sin_saber += 1;
            } else {
                cuenta.por_saber += 1;
            }
            continue;
        };
        let suyos = elegidos(hay, g);
        if suyos.is_empty() {
            cuenta.sin_nada += 1;
            continue;
        }
        let antes = cuenta.archivos.len();
        for a in suyos {
            let falta = match estado(s, *juego, a) {
                Estado::Sin | Estado::Vieja(_) => true,
                Estado::Copia(copia) => copia.salud.no_vale(),
                Estado::Bajando(_) | Estado::Parada => false,
            };
            if falta {
                cuenta.archivos.push((*juego, a.id));
                cuenta.ocupan += a.tamano.unwrap_or_default();
                cuenta.a_ojo |= a.tamano.is_none();
            }
        }
        if cuenta.archivos.len() == antes {
            cuenta.ya += 1;
        }
    }
    cuenta
}

/// Dónde se guarda. Con el cuadro abierto, donde diga él.
pub fn carpeta(s: &State) -> PathBuf {
    if let Some(Dialogo::Compras(Cuadro::Guardar {
        carpeta: Some(suya),
        ..
    })) = &s.dialogo
    {
        return suya.clone();
    }
    let suya = &s.preferencias.compras.carpeta;
    if !suya.as_os_str().is_empty() {
        return suya.clone();
    }
    s.entorno
        .motores()
        .carpeta_para(TipoContenido::Juegos)
        .unwrap_or_else(|_| s.entorno.carpeta_de_descargas())
        .join("itch.io")
}

/// La carpeta o, si aún no se ha hecho, la que la va a contener: en esa se mira cuánto queda.
pub(crate) fn la_que_hay(carpeta: &Path) -> &Path {
    let hay = carpeta.ancestors().find(|r| r.is_dir());
    hay.unwrap_or(carpeta)
}

/// Abre el cuadro para elegir qué se guarda de esos juegos.
pub fn proponer(s: &mut State, juegos: Vec<u64>) {
    proponer_en(s, juegos, None);
}

/// Lo mismo, con el sitio ya dicho.
pub(crate) fn proponer_en(s: &mut State, juegos: Vec<u64>, carpeta: Option<PathBuf>) {
    if juegos.is_empty() {
        return;
    }
    if let Some(no) = contra(s) {
        s.avisar(Tono::Mal(Sujeto::llamado("itch.io")), no);
        return;
    }
    let faltan: Vec<u64> = juegos
        .iter()
        .copied()
        .filter(|j| s.compras.archivos(*j).is_none() && !s.compras.preguntando.contains(j))
        .collect();
    s.abrir(Dialogo::Compras(Cuadro::Guardar { juegos, carpeta }));
    if !faltan.is_empty() {
        super::preguntar(s, faltan, ParaQue::Elegir);
    }
}

/// Por qué no se puede bajar nada de itch.io ahora.
pub(crate) fn contra(s: &State) -> Option<&'static str> {
    if s.preferencias.privada {
        Some(*cuentas::CALLADAS)
    } else if !super::dentro(s) {
        Some(t!("Entra en itch.io para guardar lo que has comprado"))
    } else {
        None
    }
}

/// Pide otra carpeta para lo que se guarde desde ahora.
pub fn elegir_carpeta(_: &mut State, tx: &mut rune::Tx) {
    runtime::elegir_carpeta(tx, |s, ruta| en_carpeta(s, &ruta));
}

/// Se guarda ahí desde ahora. En un disco entero, en una carpeta suya.
pub(crate) fn en_carpeta(s: &mut State, ruta: &Path) {
    let suya = if ruta.ends_with("itch.io") {
        ruta.to_owned()
    } else {
        ruta.join("itch.io")
    };
    if let Some(Cuadro::Guardar { carpeta, .. }) = super::cuadro(s) {
        *carpeta = Some(suya);
    } else {
        preferir(s, |p| p.compras.carpeta = suya);
    }
}

/// Quiere lo de ese sistema, o deja de quererlo.
pub fn alternar(s: &mut State, para: Para) {
    preferir(s, |p| {
        if !p.compras.para.remove(&para) {
            p.compras.para.insert(para);
        }
    });
}

/// Acepta el cuadro.
pub fn aceptar(s: &mut State) {
    let Some(Cuadro::Guardar { juegos, carpeta }) = super::cuadro(s) else {
        return;
    };
    let (juegos, elegida) = (juegos.clone(), carpeta.clone());
    let suya = cuenta(s, &juegos);
    if suya.por_saber > 0 || suya.archivos.is_empty() {
        return;
    }
    if let Err(motivo) = guardar(s, &suya) {
        s.avisar(Tono::Mal(Sujeto::llamado("itch.io")), motivo);
        return;
    }
    s.dialogo = None;
    if let Some(elegida) = elegida {
        preferir(s, |p| p.compras.carpeta = elegida);
    }
    s.compras.elegidas.clear();
    s.estallar();
    s.avisar(
        Tono::Bien,
        match suya.archivos.len() {
            1 => t!("Guardando 1 archivo. Va en Descargas").to_owned(),
            n => tf!(
                "Guardando {} archivos. Van en Descargas",
                formato::cantidad(n as u64)
            ),
        },
    );
}

/// Guarda un solo archivo, sin cuadro.
pub fn uno(s: &mut State, juego: u64, archivo: u64) {
    let Some(a) = s
        .compras
        .archivos(juego)
        .and_then(|h| h.iter().find(|a| a.id == archivo))
    else {
        return;
    };
    let suya = Cuenta {
        archivos: vec![(juego, archivo)],
        ocupan: a.tamano.unwrap_or_default(),
        ..Cuenta::default()
    };
    if let Err(motivo) = guardar(s, &suya) {
        s.avisar(Tono::Mal(Sujeto::llamado("itch.io")), motivo);
    }
}

/// Baja las versiones nuevas de esos juegos.
pub fn poner_al_dia(s: &mut State, juegos: &[u64]) -> usize {
    let mut suya = Cuenta::default();
    for juego in juegos {
        for a in nuevas(s, *juego) {
            if matches!(estado(s, *juego, a), Estado::Sin | Estado::Vieja(_)) {
                suya.archivos.push((*juego, a.id));
                suya.ocupan += a.tamano.unwrap_or_default();
            }
        }
    }
    if suya.archivos.is_empty() {
        return 0;
    }
    match guardar(s, &suya) {
        Ok(()) => suya.archivos.len(),
        Err(motivo) => {
            s.avisar(Tono::Mal(Sujeto::llamado("itch.io")), motivo);
            0
        }
    }
}

/// Pide las descargas. No empieza ninguna si su disco no está o no caben todas.
pub(crate) fn guardar(s: &mut State, que: &Cuenta) -> Result<(), String> {
    if let Some(no) = contra(s) {
        return Err(no.to_owned());
    }
    let carpeta = carpeta(s);
    if let Some(disco) = volumen_ausente(&carpeta) {
        return Err(sin_disco(&disco));
    }
    if let Some(libre) = sitio::no_cabe(s, Some(que.ocupan), Some(la_que_hay(&carpeta))) {
        return Err(sitio::frase(que.ocupan, libre));
    }
    // Sin recordarla, el análisis no miraría lo que llegue a una carpeta que no es de la app.
    if !s.preferencias.destinos.contains(&carpeta) {
        runtime::recordar_destino(s, &carpeta);
    }
    let mut pedidos = Vec::new();
    let mut encargos = Vec::new();
    let mut titulos = Vec::new();
    for (juego, archivo) in &que.archivos {
        let c = &s.compras;
        let Some(compra) = c.de(*juego) else { continue };
        let Some(a) = c
            .archivos(*juego)
            .and_then(|h| h.iter().find(|a| a.id == *archivo))
        else {
            continue;
        };
        let (id, url) = descarga_nueva(s, c.servidor.descarga(compra, a));
        let suya = carpeta.join(nombre_de_carpeta(&compra.titulo, &format!("itch-{juego}")));
        let hay_otra = ultima(c, *juego, a.id).is_some() || !nuevas(s, *juego).is_empty();
        titulos.push((id.clone(), titulo(&compra.titulo, a)));
        pedidos.push(Pedido {
            id: id.clone(),
            url,
            nombre: a.nombre.clone(),
            carpeta: if hay_otra {
                suya.join(carpeta_de_version(&a.version))
            } else {
                suya
            },
        });
        encargos.push(Encargo {
            juego: *juego,
            archivo: a.clone(),
            descarga: id,
        });
    }
    s.compras.registro.encargos.extend(encargos);
    super::recordar(s);
    preferir(s, |p| p.proyectos.extend(titulos));
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let quien = buzon.clone();
        let fin = tokio::task::spawn_blocking(move || {
            for p in pedidos {
                let hecho = motores.agregar_directa(&p.url, Some(&p.nombre), Some(p.carpeta));
                if let Err(e) = hecho {
                    let motivo = undaload_engines::fallos::en_frase(e);
                    quien.enviar(Evento::Compras(Noticia::NoPedida(p.id, motivo)));
                }
            }
        });
        fin.await.ha_fallado("compras");
        buzon.despertar();
    });
    s.entorno.pulso().notify_one();
    Ok(())
}

/// Con qué dirección se pide y con qué se la conoce. Una que ya terminó no se puede volver a pedir igual: la
/// nueva lleva detrás qué vez es, que tampoco se le manda a nadie.
fn descarga_nueva(s: &State, base: String) -> (String, String) {
    let ya = |id: &str| s.fila_por_id(id).is_some_and(|f| f.terminada());
    let mut url = base.clone();
    let mut vez = 1;
    loop {
        let id = id_con_huella(&url, None);
        if !ya(&id) {
            return (id, url);
        }
        vez += 1;
        url = format!("{base}.{vez}");
    }
}

/// Un nombre de carpeta sacado de un texto que ha escrito cualquiera; si no queda nada, `si_no`.
fn nombre_de_carpeta(texto: &str, si_no: &str) -> String {
    let limpio: String = texto
        .chars()
        .map(|c| {
            if matches!(c, '/' | ':' | '\\') || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .collect();
    let limpio = limpio.trim().trim_matches('.').trim();
    if limpio.is_empty() {
        si_no.to_owned()
    } else {
        limpio.to_owned()
    }
}

/// Lo que se dice si el disco elegido no está.
pub fn sin_disco(disco: &str) -> String {
    tf!("El disco «{disco}», donde guardas lo comprado, no está conectado")
}

/// Cómo se llama en Descargas: el juego y, si hace falta para saber cuál es, el archivo.
fn titulo(juego: &str, a: &Archivo) -> String {
    let detras = match (&a.titulo, a.para.as_slice()) {
        (Some(t), _) if a.tipo == Tipo::Extra => t.clone(),
        (None, _) if a.tipo == Tipo::Extra => a.nombre.clone(),
        (_, [uno]) => uno.nombre().to_owned(),
        _ => return juego.to_owned(),
    };
    format!("{juego} · {detras}")
}

/// La carpeta de una versión: «1.2.3», «n.º 14» o la fecha en que se subió.
fn carpeta_de_version(v: &Version) -> String {
    // Sin mover de hora: si se viaja, la carpeta sigue llamándose igual.
    let dicha = v
        .dicha()
        .or_else(|| v.cuando().map(formato::fecha_sin_hora));
    nombre_de_carpeta(&dicha.unwrap_or_default(), &v.sello())
}

pub(super) fn no_pedida(s: &mut State, id: &str, motivo: &str) {
    let suyo = Sujeto::descarga(id);
    s.compras.registro.encargos.retain(|e| e.descarga != id);
    super::recordar(s);
    s.avisar_de(
        Tono::Mal(suyo),
        t!("No se ha podido empezar a guardar"),
        motivo,
    );
}

/// Cómo está la descarga de un encargo.
enum Paso {
    Sigue,
    /// Terminada, y si el análisis la da por buena.
    Llega(PathBuf, bool),
    /// El análisis ha encontrado algo malo.
    Mala,
    /// Se ha quitado de Descargas.
    Quitada,
}

fn paso(s: &State, e: &Encargo) -> Paso {
    let Some(f) = s.fila_por_id(&e.descarga) else {
        return if s.compras.vistas.contains(&e.descarga) {
            Paso::Quitada
        } else {
            Paso::Sigue
        };
    };
    if !f.terminada() || f.comprobando {
        return Paso::Sigue;
    }
    let Some(ruta) = f.ruta.map(PathBuf::from) else {
        return Paso::Sigue;
    };
    match s.verificaciones.get(&e.descarga) {
        None | Some(Verificacion::Analizando) => Paso::Sigue,
        Some(v) if crate::vista::es_limpia(v) => Paso::Llega(ruta, true),
        Some(Verificacion::Hecha(r)) if !r.aislados.is_empty() || !r.sin_aislar.is_empty() => {
            Paso::Mala
        }
        Some(_) => Paso::Llega(ruta, false),
    }
}

/// Da por guardado lo que haya terminado.
pub(super) fn latir(s: &mut State) -> bool {
    if s.compras.registro.encargos.is_empty() {
        return false;
    }
    let encargos = s.compras.registro.encargos.clone();
    let mut cambio = false;
    for e in encargos {
        if s.fila_por_id(&e.descarga).is_some() {
            s.compras.vistas.insert(e.descarga.clone());
        }
        match paso(s, &e) {
            Paso::Sigue => continue,
            Paso::Llega(ruta, _) => {
                if !s.compras.midiendo.insert(e.descarga.clone()) {
                    continue;
                }
                let buzon = s.entorno.buzon();
                // Lee el archivo entero.
                s.entorno.runtime.spawn_blocking(move || {
                    let fin = medir(&ruta).map(|(mide, huella)| (ruta, mide, huella));
                    buzon.enviar(Evento::Compras(Noticia::Medida(e.descarga, fin)));
                });
            }
            Paso::Mala | Paso::Quitada => {
                olvidar_encargo(s, &e.descarga);
                cambio = true;
            }
        }
    }
    cambio
}

fn olvidar_encargo(s: &mut State, id: &str) {
    s.compras.registro.encargos.retain(|e| e.descarga != id);
    s.compras.vistas.remove(id);
    super::recordar(s);
}

fn medir(ruta: &Path) -> Result<(u64, String), String> {
    let no = t!("No se ha podido leer lo guardado");
    let mide = std::fs::metadata(ruta).diciendo("compras", no)?.len();
    let huella = undaload_engines::hash::sha256_archivo(ruta).diciendo("compras", no)?;
    Ok((mide, huella))
}

pub(super) fn medida(s: &mut State, id: &str, fin: Result<(PathBuf, u64, String), String>) {
    s.compras.midiendo.remove(id);
    let Some(e) = s
        .compras
        .registro
        .encargos
        .iter()
        .find(|e| e.descarga == id)
        .cloned()
    else {
        return;
    };
    let titulo = s
        .compras
        .de(e.juego)
        .map(|c| c.titulo.clone())
        .unwrap_or_default();
    let limpia = matches!(paso(s, &e), Paso::Llega(_, true));
    olvidar_encargo(s, id);
    let (ruta, tamano, sha256) = match fin {
        Ok(leida) => leida,
        Err(motivo) => {
            s.avisar(Tono::Mal(Sujeto::llamado(&titulo)), motivo);
            return;
        }
    };
    let salud = if e.archivo.tamano.is_some_and(|t| t != tamano) {
        Salud::NoMide
    } else if limpia {
        Salud::Bien
    } else {
        Salud::ConDudas
    };
    if salud == Salud::NoMide {
        s.avisar(Tono::Mal(Sujeto::llamado(&titulo)), salud.frase());
    }
    // Vuelta a bajar al mismo sitio, es la misma copia.
    let copias = &mut s.compras.registro.copias;
    copias.retain(|c| c.ruta != ruta);
    copias.push(Copia {
        juego: e.juego,
        archivo: e.archivo,
        ruta,
        descarga: id.to_owned(),
        tamano,
        sha256,
        cuando: crate::consultor::ahora(),
        salud,
    });
    super::recordar(s);
}

/// Los juegos de los que hay copia.
pub(crate) fn guardados(s: &State) -> Vec<u64> {
    let suyos: BTreeSet<u64> = s.compras.registro.copias.iter().map(|c| c.juego).collect();
    suyos.into_iter().collect()
}

/// De lo guardado, de lo que no se sabe si hay otra versión: ya no sale en su lista y no hay por quién preguntar, itch.io no
/// ha contestado, o no se ha llegado a preguntarle.
pub(crate) fn sin_contestar(s: &State) -> Vec<u64> {
    let c = &s.compras;
    let mut suyos = guardados(s);
    suyos
        .retain(|j| c.de(*j).is_none() || c.sin_saber.contains_key(j) || c.preguntando.contains(j));
    suyos
}

/// Pregunta si hay versiones nuevas de lo guardado.
pub fn mirar_nuevas(s: &mut State) {
    if let Some(no) = contra(s) {
        s.avisar(Tono::Mal(Sujeto::llamado("itch.io")), no);
        return;
    }
    mirar(s, ParaQue::Avisar);
}

fn mirar(s: &mut State, para: ParaQue) {
    let suyos = guardados(s);
    if suyos.is_empty() || s.compras.mirando.is_some() {
        return;
    }
    super::preguntar(s, suyos, para);
}

pub(super) fn mirados(s: &mut State, para: ParaQue) {
    // Los que no ha dado tiempo a preguntar porque se cerró la sesión.
    if !super::dentro(s) {
        s.compras.preguntando.clear();
    }
    super::recordar(s);
    if para == ParaQue::Elegir || s.compras.mirando.take().is_none() || !super::dentro(s) {
        return;
    }
    let suyos = guardados(s);
    if let Some(mal) = suyos.iter().find_map(|j| s.compras.sin_saber.get(j)) {
        // A medias no se da por mirado: la próxima vez se vuelve a preguntar.
        let dicho = mal.frase();
        if para == ParaQue::Avisar || *mal == Mal::Tienda(undaload_sources::compras::Fallo::Fuera) {
            s.avisar(Tono::Mal(Sujeto::llamado("itch.io")), dicho);
        }
        if para == ParaQue::PonerAlDia {
            s.compras.registro.miradas = Some(crate::consultor::ahora());
        }
    } else {
        s.compras.registro.miradas = Some(crate::consultor::ahora());
    }
    super::recordar(s);
    if para == ParaQue::PonerAlDia {
        let n = poner_al_dia(s, &suyos);
        if n > 0 {
            s.avisar(Tono::Bien, dicho_de_nuevas(n, true));
        }
        return;
    }
    let n: usize = suyos.iter().map(|j| nuevas(s, *j).len()).sum();
    if n > 0 {
        s.compras.filtro = super::Filtro::Nuevas;
        s.avisar(Tono::Bien, dicho_de_nuevas(n, false));
        return;
    }
    // De lo que itch.io no ha contestado ya se ha dicho por qué.
    let fuera: Vec<u64> = suyos
        .iter()
        .copied()
        .filter(|j| s.compras.de(*j).is_none())
        .collect();
    let copias = &s.compras.registro.copias;
    let suyas = copias.iter().filter(|c| fuera.contains(&c.juego));
    let suyas: Vec<&str> = suyas.map(|c| c.archivo.nombre.as_str()).collect();
    let suyas = Sujeto::Llamado(suyas.join(", "));
    match fuera.len() {
        0 if sin_contestar(s).is_empty() => {
            s.avisar(Tono::Bien, t!("Lo que tienes guardado es lo último"));
        }
        0 => {}
        1 => s.avisar(Tono::Mal(suyas), t!("De una compra guardada no se sabe si hay otra versión: ya no sale en tu lista de itch.io")),
        n => s.avisar(Tono::Mal(suyas), tf!("De {n} compras guardadas no se sabe si hay otra versión: ya no salen en tu lista de itch.io")),
    }
}

fn dicho_de_nuevas(n: usize, bajando: bool) -> String {
    match (n, bajando) {
        (1, false) => t!("Hay 1 versión nueva").to_owned(),
        (n, false) => tf!("Hay {n} versiones nuevas"),
        (1, true) => t!("Guardando 1 versión nueva de tus compras").to_owned(),
        (n, true) => tf!("Guardando {n} versiones nuevas de tus compras"),
    }
}

/// Bajar solas las versiones nuevas, o dejar de hacerlo.
pub fn alternar_solas(s: &mut State) {
    preferir(s, |p| p.compras.solas = !p.compras.solas);
}

/// Con el ajuste encendido, una vez al día mira si hay versiones nuevas y las baja. Con su disco sin poner no se
/// pregunta nada: no habría dónde dejarlas.
pub(super) fn al_dia_sola(s: &mut State) -> bool {
    if !s.preferencias.compras.solas
        || s.compras.mirando.is_some()
        || s.sin_red
        || contra(s).is_some()
        || !cuentas::lista(s, Sitio::Itch)
        || s.entorno.cuentas().clave_de(Sitio::Itch).is_none()
    {
        return false;
    }
    let ahora = crate::consultor::ahora();
    if s.compras
        .registro
        .miradas
        .is_some_and(|m| ahora.saturating_sub(m) < CADA)
        || s.compras.registro.copias.is_empty()
        || volumen_ausente(&carpeta(s)).is_some()
    {
        return false;
    }
    mirar(s, ParaQue::PonerAlDia);
    true
}

/// Vuelve a leer todo lo guardado y mira si sigue como llegó.
pub fn comprobar(s: &mut State) {
    if s.compras.comprobando || s.compras.registro.copias.is_empty() {
        return;
    }
    s.compras.comprobando = true;
    let copias = s.compras.registro.copias.clone();
    let buzon = s.entorno.buzon();
    s.entorno.runtime.spawn_blocking(move || {
        let como = copias
            .into_iter()
            .map(|c| {
                let salud = como_esta(&c);
                (c.ruta, salud)
            })
            .collect();
        buzon.enviar(Evento::Compras(Noticia::Comprobadas(como)));
    });
}

/// Cómo está una copia, o el nombre del disco que hay que conectar para saberlo.
pub(super) fn como_esta(c: &Copia) -> Result<Salud, String> {
    if let Some(disco) = volumen_ausente(&c.ruta) {
        return Err(disco);
    }
    Ok(match medir(&c.ruta) {
        Err(_) => Salud::Falta,
        Ok((_, huella)) if huella != c.sha256 => Salud::Cambiada,
        Ok(_) if c.archivo.tamano.is_some_and(|t| t != c.tamano) => Salud::NoMide,
        Ok(_) if c.salud == Salud::ConDudas => Salud::ConDudas,
        Ok(_) => Salud::Bien,
    })
}

pub(super) fn comprobadas(s: &mut State, como: Vec<(PathBuf, Result<Salud, String>)>) {
    s.compras.comprobando = false;
    let (mut mal, mut discos) = (Vec::new(), BTreeSet::new());
    for (ruta, salud) in como {
        if let Some(c) = s
            .compras
            .registro
            .copias
            .iter_mut()
            .find(|c| c.ruta == ruta)
        {
            match salud {
                Ok(salud) => {
                    c.salud = salud;
                    if salud.no_vale() {
                        mal.push(c.archivo.nombre.clone());
                    }
                }
                Err(disco) => {
                    // De la que ya se sabía algo malo se sigue sabiendo: al volver el disco no pasa por buena.
                    if c.salud == Salud::Bien {
                        c.salud = Salud::SinDisco;
                    }
                    discos.insert(disco);
                }
            }
        }
    }
    super::recordar(s);
    match mal.len() {
        0 if discos.is_empty() => {
            s.avisar(Tono::Bien, t!("Todo lo guardado sigue como llegó"));
        }
        0 => {}
        1 => s.avisar(
            Tono::Mal(Sujeto::llamado(&mal[0])),
            t!("Una copia ya no vale. Puedes volver a descargarla"),
        ),
        n => s.avisar(
            Tono::Mal(Sujeto::Llamado(mal.join(", "))),
            tf!("{n} copias ya no valen. Puedes volver a descargarlas"),
        ),
    }
    // Aparte: lo que no se ha podido mirar no está mal, y se arregla de otra manera.
    let n = discos.len();
    match discos.pop_first() {
        None => {}
        Some(disco) if n == 1 => s.avisar(
            Tono::Mal(Sujeto::LaApp),
            tf!("Conecta el disco «{disco}» y vuelve a comprobar"),
        ),
        Some(_) => s.avisar(
            Tono::Mal(Sujeto::LaApp),
            tf!("{n} discos no están conectados. Conéctalos y vuelve a comprobar"),
        ),
    }
}

/// Por dónde se llega a una copia para hacer algo con ella.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Por {
    /// Su descarga.
    Descarga(String),
    /// Ya no está en Descargas, y sigue en la Biblioteca.
    Biblioteca(i64),
    /// Solo se sabe dónde se guardó.
    Ruta(PathBuf),
}

/// Lo que se haría con una copia: lo mismo que ofrece su descarga —instalar, abrir, jugar…— o, si se quitó de la
/// lista, su archivo en la Biblioteca. De una que sigue como llegó, al menos dónde está.
pub fn que_toca(s: &State, c: &Copia) -> Option<(Por, Que, String)> {
    let (por, que, opciones) = if let Some(f) = s.fila_por_id(&c.descarga) {
        let opciones = descarga::opciones(s, &f);
        let que = descarga::lo_que_toca(s, &f, &opciones)?;
        (Por::Descarga(c.descarga.clone()), que, opciones)
    } else if let Some(id) = acciones::conocidos(s, std::slice::from_ref(&c.ruta)).first() {
        let opciones = acciones::opciones(s, &[*id]);
        let que = descarga::lo_que_toca_de_suyo(s, &c.ruta, &opciones)?;
        (Por::Biblioteca(*id), que, opciones)
    } else {
        return (c.salud == Salud::Bien).then(|| {
            let nombre = t!("Mostrar en el Finder").to_owned();
            (Por::Ruta(c.ruta.clone()), Que::Finder, nombre)
        });
    };
    let nombre = descarga::ofrece(&opciones, que)?.nombre.clone();
    Some((por, que, nombre))
}

/// ¿Es ya usarla, y no prepararla ni enseñar dónde está o qué lleva?
pub fn es_usarla(que: Que, ruta: &Path) -> bool {
    let especie = Especie::de(ruta);
    match que {
        Que::Jugar | Que::AbrirApp => true,
        Que::Abrir => !matches!(especie, Especie::Comprimido | Especie::Programa),
        Que::Ver => !matches!(
            especie,
            Especie::Comprimido | Especie::Programa | Especie::Otro | Especie::Modelo
        ),
        _ => false,
    }
}

/// Hace eso.
pub fn usar(s: &mut State, por: &Por, que: Que, tx: &mut rune::Tx) {
    match por {
        Por::Descarga(id) => crate::entregar::hacer(s, id, que, tx),
        Por::Biblioteca(id) => acciones::hacer(s, &[*id], que, tx),
        Por::Ruta(ruta) => crate::entregar::entregar_archivo(s, ruta, que, tx),
    }
}
