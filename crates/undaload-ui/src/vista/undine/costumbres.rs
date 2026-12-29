//! Lo que recuerda de un día para otro: cuándo se abrió la app, si se cerró bien, qué madrugadas y qué hitos ya ha dicho.
//! No guarda ningún nombre: de lo que ya ha contado, y de cada frase que ha dicho, solo queda una huella. No sale de este Mac, y sin ella no se apunta
//! nada.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use undaload_engines::guardado;
use undaload_engines::hash::sha256_bytes;

use super::freno::{Contesta, Freno};
use super::sucesos::Suceso;
use crate::al_dia::VERSION;
use crate::continuar::{self, identificar};
use crate::formato;
use crate::state::State;

const ARCHIVO: &str = "undine.json";
const DIA: i64 = 86_400;
const ANO: i64 = 365 * DIA;
/// Días sin abrirla a partir de los que se la ha echado de menos.
const DE_MENOS: i64 = 4;
/// Lo que dura un aniversario: quien no la abra ese día también lo celebra.
const DE_FIESTA: i64 = 20 * DIA;
/// Lo que tarda en volver a contar lo mismo.
const OLVIDA: i64 = 21 * DIA;
/// Madrugadas seguidas que ya son una costumbre.
const NOCHES: usize = 3;
/// Las obras que merecen decirse.
const REDONDOS: [usize; 4] = [100, 500, 1_000, 5_000];
/// Entre el final de una película y el de la siguiente: menos es que se han marcado a mano; más, que no fueron seguidas.
const SEGUIDAS: std::ops::Range<i64> = 40 * 60..5 * 3_600;
/// Lo que se acaba de ver.
const RECIEN: i64 = 90 * 60;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Guardado {
    /// La primera vez que consta que se usó.
    desde: i64,
    ultima: i64,
    version: String,
    /// La app está abierta: si al abrirla ya lo estaba, se cerró mal.
    abierta: bool,
    /// El último día que se abrió, y cuántas veces.
    veces: (String, u32),
    /// Las últimas madrugadas, «2026-12-25».
    noches: Vec<String>,
    /// Lo que se dice una sola vez.
    hitos: BTreeSet<String>,
    /// Lo ya contado, por su huella, y cuándo.
    contado: BTreeMap<String, i64>,
    /// Las frases que ha dicho, por su huella, y cuándo.
    dicho: BTreeMap<String, i64>,
    /// Cuántas obras había la última vez que se contaron.
    obras: Option<usize>,
    /// Lo que ha propuesto y lo que se le ha contestado.
    freno: Freno,
    /// Hasta cuándo se le ha pedido que calle.
    callada_hasta: i64,
}

/// Lo que se puede contar de lo que recuerda. Los nombres no están: solo quedan huellas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Recuerda {
    pub desde: i64,
    pub frases: usize,
    pub noes: usize,
    pub noches: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Olvida {
    Frases,
    Noes,
    Noches,
    Todo,
}

#[derive(Debug, Default)]
pub struct Costumbres {
    ruta: Option<PathBuf>,
    g: Guardado,
    escrito: Arc<Escrito>,
    /// Con qué índice y con cuántas marcas se miró por última vez.
    indice: Option<u64>,
    marcas: Option<usize>,
    /// En privado no se apunta nada: se acuerda mientras dure, y ya.
    pub(super) en_privado: bool,
    de_paso: BTreeMap<String, i64>,
}

/// Lo que hay en el disco, para no escribir lo mismo ni dejar lo de antes encima de lo de ahora.
#[derive(Debug, Default)]
struct Escrito {
    vez: AtomicU64,
    /// De qué vez es, y qué dice.
    puesto: Mutex<(u64, Vec<u8>)>,
}

impl Escrito {
    /// La vez que le toca a lo que se va a escribir.
    fn turno(&self) -> u64 {
        self.vez.fetch_add(1, Ordering::Relaxed) + 1
    }

    fn poner(&self, ruta: &Path, vez: u64, datos: Vec<u8>) {
        let mut puesto = self.puesto.lock().unwrap_or_else(PoisonError::into_inner);
        if vez <= puesto.0 {
            return;
        }
        // Si alguien lo ha borrado, vuelve a hacer falta.
        if datos == puesto.1 && ruta.exists() {
            // Consta igual: si no, una de antes que llegue tarde pasaría por nueva.
            puesto.0 = vez;
            return;
        }
        match guardado::guardar(ruta, &datos) {
            Ok(()) => *puesto = (vez, datos),
            Err(e) => undaload_sistema::diario::anotar("undine", e),
        }
    }
}

/// Con qué se apunta algo sin decir qué es.
fn huella(que: &str) -> String {
    let mut h = sha256_bytes(que.as_bytes());
    h.truncate(16);
    h
}

impl Costumbres {
    /// Se abre la app. Devuelve lo que hay que decir de cómo se dejó y de cuándo.
    pub fn abrir(
        &mut self,
        ruta: Option<PathBuf>,
        primera_descarga: Option<i64>,
        ahora: i64,
    ) -> Vec<Suceso> {
        let leido: Option<Guardado> = ruta
            .as_deref()
            .and_then(|r| guardado::leer(r, |b| serde_json::from_slice(b).ok()));
        self.ruta = ruta;
        let mut hay = vec![];
        self.g = match leido {
            Some(g) => g,
            // Quien ya la usaba no la estrena hoy: consta desde su primera descarga.
            None => Guardado {
                desde: primera_descarga.unwrap_or(ahora).min(ahora),
                ultima: ahora,
                version: VERSION.to_owned(),
                ..Guardado::default()
            },
        };
        let g = &mut self.g;
        if g.abierta {
            hay.push(Suceso::TrasFallo);
        }
        if g.version != VERSION {
            hay.push(Suceso::TrasActualizar);
        }
        let dias = (ahora - g.ultima) / DIA;
        if dias >= DE_MENOS {
            hay.push(Suceso::TrasDias(dias));
        }
        let anos = (ahora - g.desde) / ANO;
        if anos > 0 && (ahora - g.desde) % ANO < DE_FIESTA && g.hitos.insert(format!("ano-{anos}"))
        {
            hay.push(Suceso::Aniversario(anos));
        }
        let hoy = formato::dia_y_hora(ahora).0;
        g.veces = if g.veces.0 == hoy {
            (hoy, g.veces.1 + 1)
        } else {
            (hoy, 1)
        };
        VERSION.clone_into(&mut g.version);
        (g.abierta, g.ultima) = (true, ahora);
        g.contado.retain(|_, cuando| ahora - *cuando < OLVIDA);
        g.dicho.retain(|_, cuando| ahora - *cuando < OLVIDA);
        self.guardar_ya();
        hay
    }

    /// Se cierra la app como es debido.
    pub fn cerrar(&mut self, ahora: i64) {
        if self.g.abierta {
            (self.g.abierta, self.g.ultima) = (false, ahora);
            self.guardar_ya();
        }
    }

    /// Al abrir y al cerrar la app, antes de seguir.
    fn guardar_ya(&self) {
        if let Some((ruta, vez, datos)) = self.por_guardar() {
            self.escrito.poner(&ruta, vez, datos);
        }
    }

    /// Con la app en marcha no se espera al disco.
    fn guardar(&self) {
        let Some((ruta, vez, datos)) = self.por_guardar() else {
            return;
        };
        let escrito = Arc::clone(&self.escrito);
        let hilo = std::thread::Builder::new().name("undine".to_owned());
        if let Err(e) = hilo.spawn(move || escrito.poner(&ruta, vez, datos)) {
            undaload_sistema::diario::anotar("undine", e);
        }
    }

    fn por_guardar(&self) -> Option<(PathBuf, u64, Vec<u8>)> {
        let ruta = self.ruta.clone()?;
        match serde_json::to_vec_pretty(&self.g) {
            Ok(datos) => Some((ruta, self.escrito.turno(), datos)),
            Err(e) => {
                undaload_sistema::diario::anotar("undine", e);
                None
            }
        }
    }

    /// ¿Lo ha contado hace poco?
    pub fn contado(&self, que: &str) -> bool {
        self.g.contado.contains_key(&huella(que))
    }

    pub fn contar(&mut self, que: &str, ahora: i64) {
        self.g.contado.insert(huella(que), ahora);
        self.guardar();
    }

    /// Cuál de estas frases toca: una que no haya dicho en tres semanas, y si no queda ninguna, la que hace más. `azar` da
    /// un número menor que el que se le pasa, y solo desempata.
    pub fn elegir(
        &mut self,
        de: &[&str],
        ahora: i64,
        azar: &mut dyn FnMut(usize) -> usize,
    ) -> usize {
        let huellas: Vec<String> = de.iter().map(|f| huella(f)).collect();
        let cuando = |h: &String| self.de_paso.get(h).max(self.g.dicho.get(h)).copied();
        let sin_decir: Vec<usize> = (0..de.len())
            .filter(|i| cuando(&huellas[*i]).is_none_or(|c| ahora - c >= OLVIDA))
            .collect();
        let cual = if sin_decir.is_empty() {
            (0..de.len())
                .min_by_key(|i| cuando(&huellas[*i]))
                .unwrap_or_default()
        } else {
            sin_decir[azar(sin_decir.len()).min(sin_decir.len() - 1)]
        };
        let Some(suya) = huellas.into_iter().nth(cual) else {
            return cual;
        };
        // Dos en el mismo segundo también van una detrás de otra.
        let ultima = self.g.dicho.values().chain(self.de_paso.values()).max();
        let ahora = ultima.map_or(ahora, |u| ahora.max(u + 1));
        if self.en_privado {
            self.de_paso.insert(suya, ahora);
        } else {
            self.g.dicho.insert(suya, ahora);
            self.guardar();
        }
        cual
    }

    /// Una de estas, solo si queda alguna que no haya dicho en tres semanas.
    pub fn una_nueva(
        &mut self,
        de: &[&'static str],
        ahora: i64,
        azar: &mut dyn FnMut(usize) -> usize,
    ) -> Option<&'static str> {
        let nueva = |f: &&str| {
            let h = huella(f);
            let cuando = self.de_paso.get(&h).max(self.g.dicho.get(&h));
            cuando.is_none_or(|c| ahora - c >= OLVIDA)
        };
        de.iter().any(nueva).then(|| self.una(de, ahora, azar))
    }

    /// ¿Se le ha pedido que calle hasta mañana?
    pub fn callada(&self, ahora: i64) -> bool {
        ahora < self.g.callada_hasta
    }

    /// Hasta las seis de la mañana que viene: quien trasnocha no la oye en cuanto dan las doce. `None`, ya puede hablar.
    pub fn callar(&mut self, ahora: Option<i64>) {
        const DESPIERTA: i64 = 6 * 3_600;
        self.g.callada_hasta = ahora.map_or(0, |ahora| {
            let aqui = undaload_sistema::calendario::en_la_hora_de_aqui(ahora);
            ahora + DIA - (aqui - DESPIERTA).rem_euclid(DIA)
        });
        self.guardar();
    }

    pub fn puede_proponer(&self, clase: &str, cual: &str, ahora: i64) -> bool {
        let suya = huella(&format!("{clase}:{cual}"));
        !self.callada(ahora) && self.g.freno.puede_proponer(clase, &suya, ahora)
    }

    pub fn puede_avisar(&self, clase: &str, cual: &str, ahora: i64) -> bool {
        let suya = huella(&format!("{clase}:{cual}"));
        !self.callada(ahora) && self.g.freno.puede_avisar(clase, &suya, ahora)
    }

    pub fn propuesta(&mut self, clase: &str, cual: &str, que: Contesta, ahora: i64) {
        let suya = huella(&format!("{clase}:{cual}"));
        self.g.freno.apuntar(clase, suya, que, ahora);
        if !self.en_privado {
            self.guardar();
        }
    }

    /// Lo que recuerda, para enseñarlo: desde cuándo consta que se usa, las frases dichas, los «no» y si trasnocha.
    pub fn recuerda(&self) -> Recuerda {
        Recuerda {
            desde: self.g.desde,
            frases: self.g.dicho.len() + self.g.contado.len(),
            noes: self.g.freno.descartadas(),
            noches: self.g.noches.len(),
        }
    }

    pub fn olvidar(&mut self, que: Olvida, ahora: i64) {
        let g = &mut self.g;
        match que {
            Olvida::Frases => {
                g.dicho.clear();
                g.contado.clear();
            }
            Olvida::Noes => g.freno.olvidar(),
            Olvida::Noches => g.noches.clear(),
            Olvida::Todo => {
                *g = Guardado {
                    // Lo que hace falta para seguir: que está abierta, y qué versión es.
                    desde: ahora,
                    ultima: ahora,
                    version: std::mem::take(&mut g.version),
                    abierta: g.abierta,
                    veces: std::mem::take(&mut g.veces),
                    // Lo que ya tenía no vuelve a ser noticia.
                    obras: g.obras,
                    ..Guardado::default()
                };
            }
        }
        self.de_paso.clear();
        self.guardar();
    }

    /// Cuántas veces se ha abierto hoy, con esta.
    pub fn veces_hoy(&self) -> u32 {
        self.g.veces.1
    }

    pub fn una(
        &mut self,
        de: &[&'static str],
        ahora: i64,
        azar: &mut dyn FnMut(usize) -> usize,
    ) -> &'static str {
        de.get(self.elegir(de, ahora, azar))
            .copied()
            .unwrap_or_default()
    }

    /// La persona está delante a esta hora.
    pub fn trasnocha(&mut self, dia: &str, hora: u32) -> Option<Suceso> {
        if hora >= 5 || self.g.noches.last().is_some_and(|n| n == dia) {
            return None;
        }
        let en_dias = |d: &str| {
            let mut n = d.split('-').map(|n| n.parse::<i64>().ok());
            Some(formato::dias_hasta(n.next()??, n.next()??, n.next()??))
        };
        let hoy = en_dias(dia)?;
        // Un día por medio, y se vuelve a empezar.
        if self.g.noches.last().and_then(|n| en_dias(n)) != Some(hoy - 1) {
            self.g.noches.clear();
        }
        self.g.noches.push(dia.to_owned());
        let van = self.g.noches.len();
        self.guardar();
        // A la tercera, y no todas las que sigan.
        (van == NOCHES).then_some(Suceso::Madrugadas)
    }

    /// Las obras que hay en la Biblioteca, si ha cambiado. A quien ya las tenía no se le cuenta.
    pub fn obras(&mut self, s: &State) -> Option<Suceso> {
        let b = &s.biblioteca;
        let indice = b.numero_de_indice();
        if !b.cargada || self.indice.replace(indice) == Some(indice) {
            return None;
        }
        self.pasa_de(b.obras_distintas())
    }

    fn pasa_de(&mut self, cuantas: usize) -> Option<Suceso> {
        let antes = self.g.obras.replace(cuantas);
        if antes == Some(cuantas) {
            return None;
        }
        let pasados = REDONDOS.into_iter().filter(|n| cuantas >= *n);
        let nuevo = pasados
            .filter(|n| self.g.hitos.insert(format!("obras-{n}")))
            .last();
        self.guardar();
        let antes = antes?;
        nuevo.filter(|n| antes < *n).map(Suceso::Obras)
    }

    /// Lo que se deduce de lo último que se ha visto.
    pub fn vistos(&mut self, s: &State, ahora: i64) -> Option<Suceso> {
        let cuantas = s.vistos.todos().count();
        if self.marcas.replace(cuantas) == Some(cuantas) || s.preferencias.privada {
            return None;
        }
        let vistos = s.vistos.por_fecha(false);
        let (clave, ultimo) = *vistos.first()?;
        if ahora - ultimo.cuando > RECIEN {
            return None;
        }
        let descarga = ultimo.descarga.as_deref().unwrap_or_default();
        if super::sucesos::se_nombra(s, descarga, &ultimo.ruta)
            && let Some(titulo) = es_el_ultimo(s, &ultimo.ruta)
            && !self.contado(clave)
        {
            self.contar(clave, ahora);
            return Some(Suceso::SerieAcabada(titulo));
        }
        let finales: Vec<i64> = vistos
            .iter()
            .filter(|(_, v)| es_pelicula(&v.ruta))
            .map(|(_, v)| v.cuando)
            .take(4)
            .collect();
        let seguidas = 1 + finales
            .windows(2)
            .take_while(|p| SEGUIDAS.contains(&(p[0] - p[1])))
            .count();
        let que = format!("tercera:{clave}");
        if seguidas != 3 || finales.first() != Some(&ultimo.cuando) || self.contado(&que) {
            return None;
        }
        self.contar(&que, ahora);
        Some(Suceso::TerceraPelicula)
    }
}

fn es_pelicula(ruta: &std::path::Path) -> bool {
    let que = identificar(ruta);
    crate::reproduccion::Clase::de(ruta) == Some(crate::reproduccion::Clase::Video)
        && que.conocida()
        && que.parte.is_none()
        && !que.de_serie()
}

/// Si es el último capítulo que hay de una serie, y no se espera ninguno más, cómo se llama ella.
fn es_el_ultimo(s: &State, ruta: &std::path::Path) -> Option<String> {
    let b = &s.biblioteca;
    let f = b.fichas.iter().find(|f| f.e.ruta == ruta)?;
    let obra = f.obra.as_ref().filter(|o| o.serie && !f.adulta)?;
    let parte = f.parte.as_ref()?;
    let detalle = b.saber.detalle(&obra.clave)?;
    let hoy = formato::dia_y_hora(crate::consultor::ahora()).0;
    if crate::biblioteca::obras::proximo(detalle, &hoy).is_some() {
        return None;
    }
    let ultimo = detalle
        .serie
        .as_ref()?
        .temporadas
        .iter()
        .flat_map(|t| t.episodios.iter().map(move |e| (t.numero, e.numero)))
        .max()?;
    (ultimo == (parte.temporada?, parte.hasta)).then(|| obra.titulo.clone())
}

/// Lee lo que recuerda. Sin ella no se lee ni se apunta nada.
pub(crate) fn empezar(s: &mut State) {
    if !s.preferencias.undine {
        return;
    }
    let ruta = s.entorno.junto_a_ajustes(ARCHIVO);
    let primera = s
        .entorno
        .motores()
        .store()
        .cuando_terminaron()
        .ok()
        .and_then(|t| t.values().copied().filter(|t| *t > 0).min());
    let ahora = crate::consultor::ahora();
    let hay = s.undine.costumbres.abrir(ruta, primera, ahora);
    // Lo que ha pasado con los datos ya se cuenta entero en su cuadro.
    let con_percance = !s.percances.is_empty();
    for suceso in hay {
        if !(con_percance && suceso == Suceso::TrasFallo) {
            s.undine.cola.llega(suceso);
        }
    }
}

pub(crate) fn al_salir(s: &mut State) {
    s.undine.costumbres.cerrar(crate::consultor::ahora());
}

/// Lo que acaba de verse o leerse, para contarlo al volver.
pub(crate) fn titulo_de(s: &State, descarga: &str, ruta: &std::path::Path) -> Option<String> {
    super::sucesos::se_nombra(s, descarga, ruta).then(|| {
        let que = continuar::identificar(ruta);
        if que.conocida() {
            que.titulo.clone()
        } else {
            s.titulo_de_archivo(descarga, ruta, &[])
        }
    })
}

#[cfg(test)]
mod tests {
    use undaload_engines::store::Visto;

    use super::*;

    const AHORA: i64 = 1_798_200_000;

    fn carpeta(nombre: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!("undine-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        base
    }

    fn abre(ruta: &std::path::Path, ahora: i64) -> (Costumbres, Vec<Suceso>) {
        let mut c = Costumbres::default();
        let hay = c.abrir(Some(ruta.to_owned()), None, ahora);
        (c, hay)
    }

    #[test]
    fn sabe_si_se_cerro_mal_cuantos_dias_hace_y_si_estrena_version() {
        let base = carpeta("abrir");
        let ruta = base.join(ARCHIVO);
        let (mut c, hay) = abre(&ruta, AHORA);
        assert_eq!(hay, [], "la primera vez no hay nada que contar");
        c.cerrar(AHORA + 60);
        let (_, hay) = abre(&ruta, AHORA + 120);
        assert_eq!(hay, []);
        let (mut c, hay) = abre(&ruta, AHORA + 180);
        assert_eq!(hay, [Suceso::TrasFallo], "la anterior no se cerró");
        c.cerrar(AHORA + 200);
        let (mut c, hay) = abre(&ruta, AHORA + 9 * DIA);
        assert_eq!(hay, [Suceso::TrasDias(8)]);
        "0.0.1".clone_into(&mut c.g.version);
        c.cerrar(AHORA + 9 * DIA + 5);
        let (_, hay) = abre(&ruta, AHORA + 9 * DIA + 10);
        assert_eq!(hay, [Suceso::TrasActualizar]);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn el_aniversario_se_dice_una_vez_y_cuenta_desde_la_primera_descarga() {
        let base = carpeta("ano");
        let ruta = base.join(ARCHIVO);
        let mut c = Costumbres::default();
        let hay = c.abrir(Some(ruta.clone()), Some(AHORA - ANO - DIA), AHORA);
        assert_eq!(hay, [Suceso::Aniversario(1)]);
        c.cerrar(AHORA);
        assert_eq!(abre(&ruta, AHORA + DIA).1, []);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_la_tercera_madrugada_seguida_lo_dice_y_no_a_la_cuarta() {
        let mut c = Costumbres::default();
        let mut noche = |dia: &str, hora| c.trasnocha(dia, hora);
        assert_eq!(noche("2026-12-30", 2), None);
        assert_eq!(noche("2026-12-31", 4), None);
        assert_eq!(noche("2026-12-31", 1), None, "es la misma");
        assert_eq!(noche("2027-01-01", 12), None, "eso es de día");
        assert_eq!(noche("2027-01-01", 3), Some(Suceso::Madrugadas));
        assert_eq!(noche("2027-01-02", 3), None);
        assert_eq!(noche("2027-01-04", 3), None, "se cortó");
        assert_eq!(noche("2027-01-05", 3), None);
        assert_eq!(noche("2027-01-06", 3), Some(Suceso::Madrugadas));
    }

    #[test]
    fn celebra_pasar_de_cien_y_no_haberlas_tenido_ya() {
        let mut c = Costumbres::default();
        assert_eq!(c.pasa_de(98), None);
        assert_eq!(c.pasa_de(101), Some(Suceso::Obras(100)));
        assert_eq!(c.pasa_de(97), None);
        assert_eq!(c.pasa_de(103), None, "una vez");
        let mut veterana = Costumbres::default();
        assert_eq!(veterana.pasa_de(740), None);
        assert_eq!(veterana.pasa_de(1_002), Some(Suceso::Obras(1_000)));
    }

    /// Lo último que se apunta es lo que queda, llegue cuando llegue, y lo que no cambia no se escribe.
    #[test]
    fn lo_de_antes_no_pisa_a_lo_de_ahora_ni_se_escribe_dos_veces() {
        let base = carpeta("escribir");
        let ruta = base.join(ARCHIVO);
        let escrito = Escrito::default();
        let (antes, ahora) = (escrito.turno(), escrito.turno());
        escrito.poner(&ruta, ahora, b"ahora".to_vec());
        escrito.poner(&ruta, antes, b"antes".to_vec());
        let hay = || std::fs::read(&ruta).unwrap();
        assert_eq!(hay(), b"ahora");
        // Para saber si se escribe: si dice lo mismo, esto se queda como está.
        std::fs::write(&ruta, b"sin tocar").unwrap();
        escrito.poner(&ruta, escrito.turno(), b"ahora".to_vec());
        assert_eq!(hay(), b"sin tocar", "dice lo mismo");
        // De tres, la última dice lo que ya había: la segunda, si llega tarde, tampoco la pisa.
        let (tarde, vuelve) = (escrito.turno(), escrito.turno());
        escrito.poner(&ruta, vuelve, b"ahora".to_vec());
        escrito.poner(&ruta, tarde, b"otra cosa".to_vec());
        assert_eq!(hay(), b"sin tocar");
        // Lo ha borrado alguien: diga lo mismo o no, se vuelve a hacer.
        std::fs::remove_file(&ruta).unwrap();
        escrito.poner(&ruta, escrito.turno(), b"ahora".to_vec());
        assert_eq!(hay(), b"ahora");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Quien cierra la app con algo a medio escribir no lo pierde.
    #[test]
    fn al_cerrar_queda_todo_lo_contado() {
        let base = carpeta("cerrar");
        let ruta = base.join(ARCHIVO);
        let (mut c, _) = abre(&ruta, AHORA);
        for i in 0..20 {
            c.contar(&format!("cosa {i}"), AHORA);
        }
        c.cerrar(AHORA + 60);
        let (c, hay) = abre(&ruta, AHORA + 120);
        assert_eq!(hay, []);
        assert!((0..20).all(|i| c.contado(&format!("cosa {i}"))));
        let _ = std::fs::remove_dir_all(&base);
    }

    fn con_vistas(cuales: &[(&str, i64)]) -> State {
        let mut s = State::default();
        s.vistos
            .poner_de_muestra(cuales.iter().map(|(nombre, cuando)| {
                let visto = Visto {
                    visto: true,
                    cuando: *cuando,
                    titulo: (*nombre).to_owned(),
                    ruta: PathBuf::from(format!("/cine/{nombre}.mkv")),
                    ..Visto::default()
                };
                ((*nombre).to_owned(), visto)
            }));
        s
    }

    #[test]
    fn tres_peliculas_seguidas_y_no_tres_marcadas_de_golpe() {
        const DOS_HORAS: i64 = 7_200;
        let tarde = |paso| {
            con_vistas(&[
                ("Metropolis (1927)", AHORA - 2 * paso),
                ("Nosferatu (1922)", AHORA - paso),
                ("Haxan (1922)", AHORA),
            ])
        };
        let mira = |s: &State| Costumbres::default().vistos(s, AHORA + 60);
        assert_eq!(mira(&tarde(DOS_HORAS)), Some(Suceso::TerceraPelicula));
        let mut c = Costumbres::default();
        let s = tarde(DOS_HORAS);
        assert!(c.vistos(&s, AHORA + 60).is_some());
        c.marcas = None;
        assert_eq!(c.vistos(&s, AHORA + 90), None, "al reabrir no la repite");
        assert_eq!(mira(&tarde(2)), None, "se han marcado a mano");
        assert_eq!(mira(&tarde(DIA)), None, "una al día");
        let mut s = tarde(DOS_HORAS);
        s.preferencias.privada = true;
        assert_eq!(mira(&s), None);
    }

    #[test]
    fn lo_contado_no_se_repite_ni_deja_dicho_que_era() {
        let base = carpeta("contado");
        let ruta = base.join(ARCHIVO);
        let (mut c, _) = abre(&ruta, AHORA);
        c.contar("olvidada:Metrópolis", AHORA);
        c.cerrar(AHORA);
        let escrito = std::fs::read_to_string(&ruta).unwrap();
        assert!(!escrito.contains("Metr"), "{escrito}");
        let (mut c, _) = abre(&ruta, AHORA + DIA);
        assert!(c.contado("olvidada:Metrópolis"));
        c.cerrar(AHORA + DIA);
        let (c, _) = abre(&ruta, AHORA + OLVIDA + DIA);
        assert!(!c.contado("olvidada:Metrópolis"), "ya se puede repetir");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Un azar que no lo es: siempre la primera.
    fn siempre(_: usize) -> usize {
        0
    }

    #[test]
    fn no_repite_una_frase_hasta_haber_dicho_las_demas_aunque_se_cierre() {
        let base = carpeta("frases");
        let ruta = base.join(ARCHIVO);
        let frases = ["una", "dos", "tres", "cuatro"];
        let mut dichas = vec![];
        for dia in 0..8 {
            // Cada día se abre y se cierra.
            let (mut c, _) = abre(&ruta, AHORA + dia * DIA);
            dichas.push(c.una(&frases, AHORA + dia * DIA, &mut siempre));
            c.cerrar(AHORA + dia * DIA + 60);
        }
        assert_eq!(dichas[..4], frases);
        assert_eq!(dichas[4..], frases, "vuelve por la que hace más");
        let guardado = std::fs::read_to_string(&ruta).unwrap();
        assert!(!guardado.contains("tres"), "solo la huella");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn lo_que_recuerda_se_olvida_y_no_vuelve_al_abrir() {
        let base = carpeta("olvidar");
        let ruta = base.join(ARCHIVO);
        let (mut c, _) = abre(&ruta, AHORA);
        c.una(&["una", "dos"], AHORA, &mut siempre);
        c.propuesta("olvidada", "Metrópolis", Contesta::Rechazada, AHORA);
        assert!(!c.puede_avisar("olvidada", "Metrópolis", AHORA + ANO));
        assert_eq!((c.recuerda().frases, c.recuerda().noes), (1, 1));
        c.cerrar(AHORA + 1);
        let (mut c, _) = abre(&ruta, AHORA + 60);
        assert_eq!(c.recuerda().noes, 1, "se acuerda al volver");
        c.olvidar(Olvida::Noes, AHORA + 61);
        assert!(c.puede_avisar("olvidada", "Metrópolis", AHORA + 62));
        c.olvidar(Olvida::Todo, AHORA + 63);
        c.cerrar(AHORA + 64);
        let (c, hay) = abre(&ruta, AHORA + 120);
        assert_eq!(hay, [], "olvidar no parece un fallo ni una versión nueva");
        assert_eq!((c.recuerda().frases, c.recuerda().noes), (0, 0));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn callada_hasta_manana_y_ni_un_minuto_mas() {
        let mut c = Costumbres::default();
        c.callar(Some(AHORA));
        assert!(c.callada(AHORA + 60) && !c.puede_avisar("x", "y", AHORA + 60));
        assert!(!c.callada(AHORA + DIA));
        c.callar(None);
        assert!(!c.callada(AHORA + 60));
    }

    #[test]
    fn en_privado_no_apunta_lo_que_dice() {
        let base = carpeta("en-privado");
        let ruta = base.join(ARCHIVO);
        let (mut c, _) = abre(&ruta, AHORA);
        c.en_privado = true;
        let dos = [0, 1].map(|_| c.una(&["una", "dos"], AHORA, &mut siempre));
        assert_eq!(dos, ["una", "dos"], "mientras dura, tampoco se repite");
        c.cerrar(AHORA + 1);
        let (c, _) = abre(&ruta, AHORA + 60);
        assert!(c.g.dicho.is_empty());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Mil días abriéndola por la noche casi siempre y otras veces a otras horas: ningún saludo vuelve en una semana.
    #[test]
    fn en_mil_dias_ningun_saludo_se_repite_en_la_misma_semana() {
        let mut c = Costumbres::default();
        let mut azar = 7_u32;
        let mut elige = |n: usize| {
            azar = super::super::otro_azar(azar);
            azar as usize % n.max(1)
        };
        let mut ultima: std::collections::HashMap<&str, i64> = std::collections::HashMap::new();
        let mut veces = 0;
        for dia in 0..1000_i64 {
            for (rato, cada) in [(4, 1), (1, 2), (3, 3), (0, 9)] {
                if dia % cada != 0 {
                    continue;
                }
                let frases = super::super::dichos::BUENAS[rato];
                let dice = c.una(frases, AHORA + dia * DIA, &mut elige);
                if let Some(antes) = ultima.insert(dice, dia) {
                    assert!(dia - antes > 7, "«{dice}» a los {} días", dia - antes);
                }
                veces += 1;
            }
        }
        assert!(veces > 1900);
    }
}
