//! La copia para llevarse Undaload a otro Mac: un solo archivo con todo lo que la persona ha hecho o puesto, sin lo
//! bajado ni las claves del Llavero. Qué va y qué no se decide cosa por cosa en [`que_va`]. Lo que se lee de un archivo
//! es de fuera: se comprueba entero antes de enseñar nada, se enseña lo que va a cambiar y no se pisa nada.

pub mod de_antes;
pub mod que_va;
mod suyo;

use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use undaload_engines::fallos::Diciendo as _;
use undaload_engines::manager::{EngineManager, TorrentGuardado, VistaGuardada, examinar_guardado};

use undaload_brain::acciones::Costumbres;

use crate::adultos::Adultos;
use crate::canales::Canal;
use crate::errores::Sujeto;
use crate::formato;
use crate::marcha::{ConAlgo, SinNada};
use crate::preferencias::{
    Cuando, Cuantas, CuantoSeComparte, Horas, Indexador, Preferencias, Tramo, a_compartir,
};
use crate::reglas::Regla;
use crate::runtime::{self, Evento};
use crate::state::{Dialogo, State, Tono};
use suyo::{Aqui, DeAdultos, Personal, Previsto};
use undaload_engines::rqbit::RED_POR_ELEGIR;
use undaload_sistema::tuneles::Tunel;

/// Extensión de las copias.
pub const EXTENSION: &str = "undaload-copia";

/// ¿Es una copia?
pub fn es_copia(ruta: &Path) -> bool {
    ruta.extension().is_some_and(|e| {
        let suyas = [EXTENSION];
        suyas.iter().any(|suya| e.eq_ignore_ascii_case(suya))
    })
}

const FORMATO: &str = "undaload-copia";
/// La 2 lleva también lo que la persona ha hecho. Una app que no lo sepa traer no puede darla por traída.
const VERSION: u32 = 2;
/// Lo más que puede pesar una copia: miles de `.torrent`, no archivos descargados.
const MAXIMO: u64 = 512 << 20;
const MAX_TORRENTS: usize = 5_000;
const MAX_VISTAS: usize = 100_000;
/// Más que lo que la app llega a recordar de cualquier cosa.
const MAX_LISTA: usize = 10_000;
const MAX_TEXTO: usize = 2_048;
/// Lo que mide una clave que lleva dentro una ruta y su nombre.
const MAX_RUTA: usize = 8_192;
const MAX_REGLAS: usize = 200;
/// Y las cosas que no se bajan nunca.
const MAX_NUNCA: usize = 200;

/// Las partes que se pueden traer por separado.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parte {
    Ajustes,
    Aspecto,
    Series,
    Busquedas,
    Posiciones,
    Torrents,
    Biblioteca,
    Lectura,
    Musica,
    Conversaciones,
}

impl Parte {
    pub const TODAS: [Self; 10] = [
        Self::Torrents,
        Self::Biblioteca,
        Self::Posiciones,
        Self::Lectura,
        Self::Musica,
        Self::Series,
        Self::Busquedas,
        Self::Ajustes,
        Self::Aspecto,
        Self::Conversaciones,
    ];

    #[must_use]
    pub fn nombre(self) -> &'static str {
        match self {
            Self::Ajustes => t!("Ajustes"),
            Self::Aspecto => t!("Aspecto y reproductor"),
            Self::Series => t!("Series, indexadores y webs tuyas"),
            Self::Busquedas => t!("Búsquedas recientes"),
            Self::Posiciones => t!("Lo visto y por dónde ibas"),
            Self::Torrents => t!("Torrents"),
            Self::Biblioteca => t!("Favoritos, colecciones y correcciones"),
            Self::Lectura => t!("Subrayados, notas y marcas"),
            Self::Musica => t!("Listas de música, pódcast y emisoras"),
            Self::Conversaciones => t!("Conversaciones con Undine y lo que recuerda de ti"),
        }
    }

    /// Qué lleva, dicho antes de guardarla.
    #[must_use]
    pub fn que_lleva(self) -> &'static str {
        match self {
            Self::Ajustes => {
                t!("Los ajustes, los atajos, las reglas y lo que Undine recuerda de ti")
            }
            Self::Aspecto => t!("El aspecto y cómo te gusta ver, leer y oír"),
            Self::Series => t!("Las series, las personas, los canales y las webs que sigues"),
            Self::Busquedas => t!("Las búsquedas recientes"),
            Self::Posiciones => t!("Lo que has visto y leído, y por dónde ibas"),
            Self::Torrents => t!("Los .torrent, con sus ajustes"),
            Self::Biblioteca => t!(
                "Los favoritos, las colecciones, las estrellas, lo que has corregido y el tiempo jugado"
            ),
            Self::Lectura => t!("Los subrayados, las notas y las páginas marcadas"),
            Self::Musica => t!("Las listas de música, lo que has oído, los pódcast y las emisoras"),
            Self::Conversaciones => t!("Las conversaciones con Undine"),
        }
    }
}

fn encendido() -> bool {
    true
}

/// Los ajustes que viajan, uno a uno: lo que no está aquí no va.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ajustes {
    bajada_kib: u32,
    subida_kib: u32,
    ratio: f64,
    dias_compartiendo: u32,
    rastreadores_publicos: bool,
    puerto: u16,
    abrir_puerto: bool,
    /// Las copias de antes no lo dicen, y de fábrica está encendido.
    #[serde(default = "encendido")]
    mantener_id_alta: bool,
    ed2k: bool,
    privada: bool,
    horario: Horas,
    bajar_series: bool,
    mejorar: bool,
    vigilar: bool,
    vigilada: PathBuf,
    destinos: Vec<PathBuf>,
    interfaz: String,
    /// Cuál es esa VPN. Las copias de antes no lo dicen.
    #[serde(default)]
    vpn: Option<crate::la_vpn::Elegida>,
    avisar: bool,
    descomprimir: bool,
    /// Las copias de antes no lo dicen.
    #[serde(default)]
    tirar_comprimido: bool,
    desvelar: bool,
    recordar_busquedas: bool,
    /// Las copias de antes no lo dicen, y de fábrica está encendido.
    #[serde(default = "encendido")]
    caratulas: bool,
    #[serde(default = "encendido")]
    datos_publicos: bool,
    completar_fichas: bool,
    #[serde(default = "encendido")]
    internet_de_undine: bool,
    #[serde(default = "encendido")]
    fichas_de_casa: bool,
    /// Nada si allí no se le ha preguntado, o si la copia es de antes.
    #[serde(default)]
    fichas_de_lo_mio: Option<bool>,
    sonidos: bool,
    #[serde(default)]
    sonidos_elegidos: bool,
    #[serde(default)]
    volumen_sonidos: Option<u8>,
    #[serde(default)]
    voz_undine: Option<bool>,
    #[serde(default)]
    volumen_voz: Option<u8>,
    #[serde(default)]
    terminar_siempre: bool,
    /// Icono en la barra de menús.
    barra: bool,
    al_cerrar: SinNada,
    al_salir: ConAlgo,
    /// Las copias de antes no lo dicen, y de fábrica está encendido.
    #[serde(default = "encendido")]
    iniciar_en_la_barra: bool,
    /// Lo que el asistente recuerda: campos cerrados, nada de texto libre.
    costumbres: Costumbres,
    /// Las reglas propias. Su carpeta es una de `destinos`, y se empareja con ellas.
    reglas: Vec<Regla>,
    /// Enseñar la semana, y a qué hora es «Esta noche».
    semana: bool,
    hora_de_noche: u8,
    /// Cuándo se baja, cuánto a la vez y cuánto se comparte.
    horas_lentas: Tramo,
    lenta_bajada_kib: u32,
    lenta_subida_kib: u32,
    bajar: Cuando,
    horas_de_bajar: Tramo,
    a_la_vez: Cuantas,
    nunca: Vec<String>,
    reparto: CuantoSeComparte,
    #[serde(default)]
    compartiendo_a_la_vez: u32,
    solo_rastreadores: bool,
    #[serde(default = "encendido")]
    avisar_de_copiado: bool,
    letras_sueltas: bool,
    #[serde(default)]
    tapar_titulos: bool,
    /// Nada si la copia es de antes: se queda lo elegido aquí. Nombrarlo fuera, como el candado, se decide en cada Mac.
    #[serde(default)]
    adultos: Option<Adultos>,
}

impl Default for Ajustes {
    fn default() -> Self {
        Self::de(&Preferencias::default())
    }
}

impl Ajustes {
    fn de(p: &Preferencias) -> Self {
        Self {
            bajada_kib: p.bajada_kib,
            subida_kib: p.subida_kib,
            ratio: p.ratio,
            dias_compartiendo: p.dias_compartiendo,
            rastreadores_publicos: p.rastreadores_publicos,
            puerto: p.puerto,
            abrir_puerto: p.abrir_puerto,
            mantener_id_alta: p.mantener_id_alta,
            ed2k: p.ed2k,
            privada: p.privada,
            horario: p.horario,
            bajar_series: p.bajar_series,
            mejorar: p.mejorar,
            vigilar: p.vigilar,
            vigilada: p.vigilada.clone(),
            destinos: p.destinos.clone(),
            interfaz: p.interfaz.clone(),
            vpn: p.vpn.clone(),
            avisar: p.avisar,
            descomprimir: p.descomprimir,
            tirar_comprimido: p.tirar_comprimido,
            desvelar: p.desvelar,
            recordar_busquedas: p.recordar_busquedas,
            caratulas: p.caratulas,
            datos_publicos: p.datos_publicos,
            internet_de_undine: p.internet_de_undine,
            completar_fichas: p.completar_fichas,
            fichas_de_casa: p.fichas_de_casa,
            fichas_de_lo_mio: p.fichas_de_lo_mio,
            sonidos: p.sonidos,
            sonidos_elegidos: p.sonidos_elegidos,
            volumen_sonidos: Some(p.volumen_sonidos),
            voz_undine: p.voz_undine,
            volumen_voz: Some(p.volumen_voz),
            terminar_siempre: p.terminar_siempre,
            barra: p.barra,
            al_cerrar: p.al_cerrar,
            al_salir: p.al_salir,
            iniciar_en_la_barra: p.iniciar_en_la_barra,
            costumbres: p.costumbres.clone(),
            reglas: p.reglas.todas.clone(),
            semana: p.semana,
            hora_de_noche: p.noche.hora,
            horas_lentas: p.horas_lentas,
            lenta_bajada_kib: p.lenta_bajada_kib,
            lenta_subida_kib: p.lenta_subida_kib,
            bajar: p.bajar,
            horas_de_bajar: p.horas_de_bajar,
            a_la_vez: p.a_la_vez,
            nunca: p.nunca.clone(),
            reparto: p.reparto,
            compartiendo_a_la_vez: p.compartiendo_a_la_vez,
            solo_rastreadores: p.solo_rastreadores,
            avisar_de_copiado: p.avisar_de_copiado,
            letras_sueltas: p.letras_sueltas,
            tapar_titulos: p.tapar_titulos,
            adultos: Some(p.adultos),
        }
    }
}

/// Cómo se ve y cómo se reproduce.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Aspecto {
    tema: String,
    /// Vacío es el del Mac. Las copias de antes no lo dicen.
    idioma: String,
    identidad: String,
    /// Los temas que ha hecho: con qué se guardan y su archivo entero.
    temas: Vec<(String, String)>,
    /// Y sus extensiones: el archivo de cada una.
    extensiones: Vec<String>,
    icono: String,
    transparencia: f32,
    densidad: String,
    letra: String,
    ampliacion: u16,
    efectos: String,
    volumen: f32,
    tamano_subtitulos: f32,
    /// De qué país son los días grandes, su cumpleaños y la prenda de Undine. Las copias de antes no lo dicen.
    fiestas_de: String,
    cumple: String,
    traje: String,
}

impl Default for Aspecto {
    fn default() -> Self {
        Self::de(&Preferencias::default())
    }
}

impl Aspecto {
    fn de(p: &Preferencias) -> Self {
        Self {
            tema: p.tema.clone(),
            idioma: p.idioma.clone(),
            identidad: p.identidad.clone(),
            temas: Vec::new(),
            extensiones: Vec::new(),
            icono: p.icono.clone(),
            transparencia: p.transparencia,
            densidad: p.densidad.clone(),
            letra: p.letra.clone(),
            ampliacion: p.ampliacion,
            efectos: p.efectos.clone(),
            volumen: p.volumen,
            tamano_subtitulos: p.tamano_subtitulos,
            fiestas_de: p.fiestas_de.clone(),
            cumple: p.cumple.clone(),
            traje: p.traje.clone(),
        }
    }
}

/// Con qué se reconoce este Mac en una copia. No dice cuál es: ni su nombre ni su número de serie.
fn este_equipo() -> String {
    let cual = undaload_sistema::cual_es_este_equipo();
    if cual.is_empty() {
        return String::new();
    }
    let huella = undaload_engines::hash::sha256_bytes(&[b"undaload copia ", &cual[..]].concat());
    huella.chars().take(32).collect()
}

/// El contenido de una copia.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Copia {
    formato: String,
    version: u32,
    /// Huella del Mac del que salió, para saber si es este. Las copias de antes no la llevan.
    equipo: String,
    /// Carpeta de descargas del Mac del que salió.
    descargas: PathBuf,
    /// Y su carpeta personal.
    casa: PathBuf,
    ajustes: Ajustes,
    aspecto: Aspecto,
    /// Los demás ajustes que van, como están en su archivo.
    mas: serde_json::Map<String, serde_json::Value>,
    suyo: Personal,
    series: Vec<String>,
    personas: Vec<crate::personas::Persona>,
    episodios_vistos: Vec<String>,
    indexadores: Vec<Indexador>,
    webs: Vec<undaload_sources::propio::Buscador>,
    /// Solo nombre y regla: su dirección está en el Llavero.
    canales: Vec<Canal>,
    recientes: Vec<String>,
    posiciones: Vec<VistaGuardada>,
    torrents: Vec<TorrentGuardado>,
}

/// Lo que se sabe de cada torrent antes de traerlo.
#[derive(Clone, Debug, PartialEq)]
pub struct Previo {
    pub nombre: String,
    /// Dónde irá, si no es dentro de las descargas.
    pub fuera: Option<PathBuf>,
    /// Ya está en la lista: no se toca.
    pub ya_esta: bool,
    pub hay_archivos: bool,
    pub apartado: bool,
    /// Lo que ocupa entero.
    pub tamano: u64,
    /// Por qué no se puede traer.
    pub fallo: Option<String>,
}

/// La copia leída, con lo que se ha decidido sobre ella.
#[derive(Clone, Debug)]
pub struct Traer {
    pub copia: Arc<Copia>,
    /// Lo marcado, en el orden de [`Parte::TODAS`].
    pub partes: [bool; Parte::TODAS.len()],
    /// Carpetas del otro Mac fuera de sus descargas, con la de aquí si la hay. Sin ella, los
    /// torrents van a las descargas y los ajustes que la nombran no se aplican.
    pub carpetas: Vec<(PathBuf, Option<PathBuf>)>,
    pub torrents: Vec<Previo>,
    pub previsto: Previsto,
    /// De qué archivo se ha leído.
    origen: PathBuf,
    /// La carpeta de descargas de este Mac.
    descargas: PathBuf,
    /// Las VPN que hay en este Mac.
    tuneles: Vec<Tunel>,
}

impl Traer {
    /// Lo que les falta por bajar a los torrents que traiga, que entran en pausa.
    #[must_use]
    pub fn por_bajar(&self) -> u64 {
        self.torrents
            .iter()
            .filter(|p| !p.ya_esta && !p.hay_archivos && p.fallo.is_none())
            .fold(0, |suma, p| suma.saturating_add(p.tamano))
    }

    #[must_use]
    pub fn lleva(&self, parte: Parte) -> bool {
        Parte::TODAS
            .iter()
            .position(|p| *p == parte)
            .is_some_and(|i| self.partes[i])
    }

    /// ¿Es de este Mac, de antes de traer otra?
    #[must_use]
    pub fn es_de_antes(&self) -> bool {
        de_antes::es_de_antes(&self.origen)
    }

    /// ¿Tiene algo de esa parte? Lo que no trae no se ofrece.
    #[must_use]
    pub fn trae(&self, parte: Parte) -> bool {
        let de_antes = matches!(
            parte,
            Parte::Ajustes
                | Parte::Aspecto
                | Parte::Series
                | Parte::Busquedas
                | Parte::Posiciones
                | Parte::Torrents
        );
        de_antes || self.copia.suyo.lleva_de(parte) || que_va::trae(&self.copia.mas, parte)
    }

    /// La carpeta de aquí para la que en el otro Mac era `base`, si se sabe.
    fn pareja(&self, base: &Path) -> Option<PathBuf> {
        if let Ok(resto) = base.strip_prefix(&self.copia.descargas)
            && !self.copia.descargas.as_os_str().is_empty()
            && resto
                .components()
                .all(|c| matches!(c, Component::Normal(_)))
        {
            return Some(self.descargas.join(resto));
        }
        self.carpetas
            .iter()
            .find(|(vieja, _)| vieja == base)
            .and_then(|(_, aqui)| aqui.clone())
    }

    /// Dónde irá un torrent. Se comprueba el destino entero, con el nombre que trae el archivo: si
    /// no es un sitio donde dejar cosas de fuera, va a las descargas.
    #[must_use]
    pub fn destino(&self, torrent: &TorrentGuardado) -> PathBuf {
        let carpeta = Path::new(&torrent.carpeta);
        let en = |base: &Path| self.pareja(base).unwrap_or_else(|| self.descargas.clone());
        let propio = carpeta.file_name().filter(|_| torrent.propia);
        let pedido = match (carpeta.parent(), propio) {
            (Some(base), Some(nombre)) => en(base).join(nombre),
            _ => en(carpeta),
        };
        if self.aceptable(&pedido) {
            return pedido;
        }
        propio
            .map(|nombre| self.descargas.join(nombre))
            .filter(|c| self.aceptable(c))
            .unwrap_or_else(|| self.descargas.clone())
    }

    /// ¿Puede acabar algo de un archivo ajeno en `destino`? En las descargas, dentro de la carpeta
    /// personal o en otro disco, y nunca en lo oculto ni en `Library`, donde hay cosas que el
    /// sistema ejecuta solo. Se mira la ruta real, sin enlaces y sin distinguir mayúsculas.
    fn aceptable(&self, destino: &Path) -> bool {
        if !destino.is_absolute() || destino.components().any(|c| c == Component::ParentDir) {
            return false;
        }
        let llano = |p: &Path| PathBuf::from(resuelto(p).to_string_lossy().to_lowercase());
        let real = llano(destino);
        let limpio = |resto: &Path| {
            resto.components().all(|c| {
                matches!(c, Component::Normal(n) if !n.to_string_lossy().starts_with('.'))
                    && c.as_os_str() != "library"
            })
        };
        if let Ok(resto) = real.strip_prefix(llano(&self.descargas)) {
            return limpio(resto);
        }
        let casa = std::env::var_os("HOME").map(PathBuf::from);
        casa.iter()
            .map(PathBuf::as_path)
            .chain([Path::new("/Volumes")])
            .any(|base| {
                real.strip_prefix(llano(base))
                    .is_ok_and(|resto| !resto.as_os_str().is_empty() && limpio(resto))
            })
    }

    /// Vuelve a mirar qué pasará con cada torrent.
    pub fn repasar(&mut self, ya_esta: impl Fn(&str) -> bool) {
        let previos = self
            .copia
            .torrents
            .iter()
            .map(|t| {
                let destino = self.destino(t);
                let fuera = (!destino.starts_with(&self.descargas)).then(|| destino.clone());
                match examinar_guardado(t, &destino) {
                    Ok(e) => Previo {
                        ya_esta: ya_esta(&e.infohash),
                        nombre: t.nombre.clone().unwrap_or(e.nombre),
                        fuera,
                        hay_archivos: e.hay_archivos,
                        apartado: e.apartado,
                        tamano: e.tamano,
                        fallo: None,
                    },
                    Err(e) => Previo {
                        nombre: t
                            .nombre
                            .clone()
                            .unwrap_or_else(|| t!("Un torrent").to_owned()),
                        fuera,
                        ya_esta: false,
                        hay_archivos: false,
                        apartado: false,
                        tamano: 0,
                        fallo: Some(undaload_engines::fallos::en_frase(e)),
                    },
                }
            })
            .collect();
        self.torrents = previos;
    }

    fn preparar(copia: Copia, descargas: PathBuf, tuneles: Vec<Tunel>) -> Self {
        let mut traer = Self {
            // Las conversaciones, solo si se eligen también aquí.
            partes: Parte::TODAS.map(|p| p != Parte::Conversaciones),
            copia: Arc::new(copia),
            carpetas: Vec::new(),
            torrents: Vec::new(),
            previsto: Previsto::default(),
            origen: PathBuf::new(),
            descargas,
            tuneles,
        };
        let c = Arc::clone(&traer.copia);
        let de_torrents = c.torrents.iter().filter_map(base_de);
        let de_ajustes = c
            .ajustes
            .destinos
            .iter()
            .chain([&c.ajustes.vigilada])
            .chain(&c.suyo.base.carpetas)
            .map(PathBuf::as_path);
        let mut sueltas: Vec<PathBuf> = de_torrents
            .chain(de_ajustes)
            .filter(|base| !base.as_os_str().is_empty())
            .filter(|base| c.descargas.as_os_str().is_empty() || !base.starts_with(&c.descargas))
            .map(Path::to_path_buf)
            .collect();
        sueltas.sort();
        sueltas.dedup();
        traer.carpetas = sueltas
            .into_iter()
            .map(|vieja| {
                // La misma ruta existe aquí (un disco externo, otra carpeta tuya): se propone.
                let aqui = if traer.solo_de_la_biblioteca(&vieja) {
                    traer.propuesta(&vieja)
                } else {
                    traer.es_de_aqui(&vieja).then(|| vieja.clone())
                };
                (vieja, aqui)
            })
            .collect();
        traer
    }

    /// Lo que cambiará: cada frase, y si es algo que después actúa solo. Sale de comparar lo de
    /// ahora con lo que quedará, así que no puede decir otra cosa que lo que se hace.
    #[must_use]
    pub fn cambios(&self, p: &Preferencias) -> Vec<(String, bool)> {
        let mut despues = p.clone();
        self.juntar(&mut despues);
        let mut frases = Vec::new();
        let (antes, ahora) = (Ajustes::de(p), Ajustes::de(&despues));
        let si = |v: bool| if v { t!("sí") } else { t!("no") }.to_owned();
        let tope = |v: u32| match v {
            0 => t!("sin límite").to_owned(),
            v => formato::tope(u64::from(v) * 1024),
        };
        let veces = |v: f64| match v {
            1.0 => t!("tanto como lo descargado").to_owned(),
            v if v > 0.0 => tf!("{} veces lo descargado", formato::decimal(v)),
            _ => t!("sin límite").to_owned(),
        };
        let mut cambia = |que: &str, de: String, a: String, solo: bool| {
            if de != a {
                frases.push((format!("{que}: {de} → {a}"), solo));
            }
        };
        cambia(
            t!("Límite de descarga"),
            tope(antes.bajada_kib),
            tope(ahora.bajada_kib),
            false,
        );
        cambia(
            t!("Límite de subida"),
            tope(antes.subida_kib),
            tope(ahora.subida_kib),
            false,
        );
        cambia(
            t!("Compartir hasta subir"),
            veces(antes.ratio),
            veces(ahora.ratio),
            false,
        );
        cambia(
            t!("Días compartiendo"),
            antes.dias_compartiendo.to_string(),
            ahora.dias_compartiendo.to_string(),
            false,
        );
        cambia(
            t!("Horario de descarga lenta"),
            antes.horario.nombre().into(),
            ahora.horario.nombre().into(),
            false,
        );
        cambia(
            t!("Límite de descarga en las horas lentas"),
            tope(antes.lenta_bajada_kib),
            tope(ahora.lenta_bajada_kib),
            false,
        );
        cambia(
            t!("Límite de subida en las horas lentas"),
            tope(antes.lenta_subida_kib),
            tope(ahora.lenta_subida_kib),
            false,
        );
        cambia(
            t!("Cuándo se descarga"),
            antes.bajar.nombre().into(),
            ahora.bajar.nombre().into(),
            true,
        );
        cambia(
            t!("Cuántas a la vez"),
            antes.a_la_vez.nombre(),
            ahora.a_la_vez.nombre(),
            false,
        );
        cambia(
            t!("Cuántos se comparten a la vez"),
            a_compartir(antes.compartiendo_a_la_vez),
            a_compartir(ahora.compartiendo_a_la_vez),
            false,
        );
        cambia(
            t!("Cuánto se comparte"),
            antes.reparto.nombre().into(),
            ahora.reparto.nombre().into(),
            true,
        );
        cambia(
            t!("Como piden los rastreadores privados"),
            si(antes.solo_rastreadores),
            si(ahora.solo_rastreadores),
            true,
        );
        cambia(
            t!("No descargar nunca"),
            antes.nunca.join(", "),
            ahora.nunca.join(", "),
            true,
        );
        cambia(
            t!("Avisar si has copiado un enlace"),
            si(antes.avisar_de_copiado),
            si(ahora.avisar_de_copiado),
            false,
        );
        cambia(
            t!("Teclas de una letra"),
            si(antes.letras_sueltas),
            si(ahora.letras_sueltas),
            false,
        );
        cambia(
            t!("Tapar los títulos de lo que no he visto"),
            si(antes.tapar_titulos),
            si(ahora.tapar_titulos),
            false,
        );
        cambia(
            t!("Búsqueda privada"),
            si(antes.privada),
            si(ahora.privada),
            false,
        );
        cambia(
            t!("Descargar solos los episodios nuevos"),
            si(antes.bajar_series),
            si(ahora.bajar_series),
            true,
        );
        cambia(
            t!("Cambiar por una copia mejor"),
            si(antes.mejorar),
            si(ahora.mejorar),
            false,
        );
        cambia(
            t!("Vigilar una carpeta de .torrent"),
            si(antes.vigilar),
            si(ahora.vigilar),
            true,
        );
        let carpeta = |v: &Path| {
            if v.as_os_str().is_empty() {
                t!("la de siempre").to_owned()
            } else {
                v.display().to_string()
            }
        };
        cambia(
            t!("Carpeta vigilada"),
            carpeta(&antes.vigilada),
            carpeta(&ahora.vigilada),
            true,
        );
        cambia(
            t!("Puerto"),
            antes.puerto.to_string(),
            ahora.puerto.to_string(),
            true,
        );
        cambia(
            t!("Abrir el puerto en el router"),
            si(antes.abrir_puerto),
            si(ahora.abrir_puerto),
            true,
        );
        cambia(
            t!("Avisar si se cierran los puertos"),
            si(antes.mantener_id_alta),
            si(ahora.mantener_id_alta),
            true,
        );
        cambia(t!("Red eD2k"), si(antes.ed2k), si(ahora.ed2k), true);
        cambia(
            t!("Rastreadores públicos"),
            si(antes.rastreadores_publicos),
            si(ahora.rastreadores_publicos),
            false,
        );
        cambia(t!("Avisos"), si(antes.avisar), si(ahora.avisar), false);
        // Si nadie los eligió, lo que diga la copia es solo cómo venían.
        if ahora.sonidos_elegidos {
            cambia(t!("Sonidos"), si(antes.sonidos), si(ahora.sonidos), false);
            let habla = |a: &Ajustes| si(a.voz_undine.unwrap_or(a.sonidos));
            cambia(t!("Voz de Undine"), habla(&antes), habla(&ahora), false);
        }
        cambia(
            t!("Icono en la barra de menús"),
            si(antes.barra),
            si(ahora.barra),
            false,
        );
        cambia(
            t!("Al cerrar la ventana"),
            antes.al_cerrar.nombre().to_owned(),
            ahora.al_cerrar.nombre().to_owned(),
            false,
        );
        cambia(
            t!("Al pulsar ⌘Q con algo en marcha"),
            antes.al_salir.nombre().to_owned(),
            ahora.al_salir.nombre().to_owned(),
            false,
        );
        cambia(
            t!("Al iniciar sesión, en la barra de menús"),
            si(antes.iniciar_en_la_barra),
            si(ahora.iniciar_en_la_barra),
            false,
        );
        cambia(
            t!("Descomprimir al terminar"),
            si(antes.descomprimir),
            si(ahora.descomprimir),
            false,
        );
        cambia(
            t!("Tirar el comprimido después"),
            si(antes.tirar_comprimido),
            si(ahora.tirar_comprimido),
            false,
        );
        cambia(
            t!("Que no se duerma"),
            si(antes.desvelar),
            si(ahora.desvelar),
            false,
        );
        cambia(
            t!("Contenido para adultos"),
            antes.adultos.unwrap_or_default().nombre().to_owned(),
            ahora.adultos.unwrap_or_default().nombre().to_owned(),
            false,
        );
        cambia(
            t!("Recordar búsquedas"),
            si(antes.recordar_busquedas),
            si(ahora.recordar_busquedas),
            false,
        );
        cambia(
            t!("Buscar carátulas"),
            si(antes.caratulas),
            si(ahora.caratulas),
            false,
        );
        cambia(
            t!("Preguntar a fichas públicas"),
            si(antes.datos_publicos),
            si(ahora.datos_publicos),
            false,
        );
        cambia(
            t!("Dejar que Undine mire en internet"),
            si(antes.internet_de_undine),
            si(ahora.internet_de_undine),
            false,
        );
        cambia(
            t!("Completar fichas con la web"),
            si(antes.completar_fichas),
            si(ahora.completar_fichas),
            false,
        );
        cambia(
            t!("Preguntar por las obras de la Biblioteca"),
            si(antes.fichas_de_casa),
            si(ahora.fichas_de_casa),
            false,
        );
        cambia(
            t!("Preguntar por las que ya tenías"),
            si(antes.fichas_de_lo_mio == Some(true)),
            si(ahora.fichas_de_lo_mio == Some(true)),
            false,
        );
        if ahora.interfaz != antes.interfaz {
            let dicho = if ahora.interfaz == RED_POR_ELEGIR {
                t!("La VPN del otro Mac no está aquí: nada se descargará hasta que elijas una en Ajustes")
                    .to_owned()
            } else {
                tf!(
                    "Solo se descargará por la VPN «{}» (comprueba que aquí es la tuya); eD2k se apaga",
                    ahora.vpn.as_ref().map_or(&ahora.interfaz, |v| &v.nombre)
                )
            };
            frases.push((dicho, true));
        }
        for destino in despues.destinos.iter().filter(|d| !p.destinos.contains(d)) {
            frases.push((
                tf!("Carpeta de destino nueva: {}", destino.display()),
                false,
            ));
        }
        for (vieja, aqui) in &self.carpetas {
            let de_ajustes = self.lleva(Parte::Ajustes)
                && (*vieja == self.copia.ajustes.vigilada
                    || self.copia.ajustes.destinos.contains(vieja));
            let suya =
                self.lleva(Parte::Biblioteca) && self.copia.suyo.base.carpetas.contains(vieja);
            if (de_ajustes || suya) && aqui.is_none() {
                frases.push((
                    tf!("{} no está en este Mac: no se apunta", vieja.display()),
                    false,
                ));
            }
        }
        for regla in despues.reglas.todas.iter() {
            if !p.reglas.todas.contains(regla) {
                frases.push((tf!("Regla nueva: {}", regla.frase()), false));
            }
        }
        if antes.costumbres != ahora.costumbres {
            frases.push((
                t!("Undine sabrá lo que prefieres en el otro Mac").to_owned(),
                false,
            ));
        }
        let demas = que_va::cambian(p, &despues);
        let de_aspecto = demas.iter().any(|(parte, ..)| *parte == Parte::Aspecto);
        frases.extend(demas.into_iter().filter_map(|(_, dicho, de, a)| {
            use serde_json::Value;
            let corto = |v: &Value| match v {
                Value::Bool(v) => Some(si(*v)),
                Value::Number(n) => Some(n.to_string()),
                Value::Null => Some(t!("automático").to_owned()),
                _ => None,
            };
            let frase = match (corto(&de), corto(&a)) {
                _ if dicho.is_empty() => return None,
                (Some(de), Some(a)) => format!("{dicho}: {de} → {a}"),
                _ => tf!("Cambia: {}", formato::minuscula(dicho)),
            };
            Some((frase, false))
        }));
        if !p.biblioteca.ordenar_lo_que_llega && despues.biblioteca.ordenar_lo_que_llega {
            frases.push((
                t!("Lo que termine de descargarse irá solo a su carpeta de la Biblioteca")
                    .to_owned(),
                true,
            ));
        }
        if de_aspecto || Aspecto::de(p) != Aspecto::de(&despues) {
            frases.push((
                t!("Cambian el tema, los colores o el reproductor").to_owned(),
                false,
            ));
        }
        let gente = despues.personas.len() - p.personas.len();
        if gente > 0 {
            frases.push((
                match gente {
                    1 => t!("1 persona o canal más que seguir").to_owned(),
                    n => tf!("{n} personas o canales más que seguir"),
                },
                false,
            ));
        }
        let nuevas = despues.series.len() - p.series.len();
        if nuevas > 0 {
            // En aviso, y dice por qué: puede bajarse sin que nadie lo pida.
            frases.push((
                match nuevas {
                    1 => t!("1 serie más; lo nuevo puede descargarse solo").to_owned(),
                    n => tf!("{n} series más; lo nuevo puede descargarse solo"),
                },
                true,
            ));
        }
        let nuevos = despues.indexadores.len() - p.indexadores.len();
        if nuevos > 0 {
            frases.push((tf!("Indexadores: {nuevos} más, sin su clave"), false));
        }
        match despues.webs.len() - p.webs.len() {
            0 => {}
            1 => frases.push((t!("1 web más en la que buscar").to_owned(), false)),
            n => frases.push((tf!("{n} webs más en las que buscar"), false)),
        }
        let canales = despues.canales_por_terminar.len() - p.canales_por_terminar.len();
        if canales > 0 {
            frases.push((
                match canales {
                    1 => t!("1 canal esperará en Ajustes a que pegues su dirección, que está en el \
                          Llavero del otro Mac")
                        .to_owned(),
                    n => tf!(
                        "{n} canales esperarán en Ajustes a que pegues sus direcciones, que están en \
                         el Llavero del otro Mac"
                    ),
                },
                false,
            ));
        }
        let busquedas = despues.recientes.len() - p.recientes.len();
        if busquedas > 0 {
            frases.push((tf!("Búsquedas recientes: {busquedas} más"), false));
        }
        if self.lleva(Parte::Posiciones) && !self.copia.posiciones.is_empty() {
            frases.push((
                tf!(
                    "Por dónde ibas: {} archivos; donde este Mac ya lo sepa, manda este",
                    self.copia.posiciones.len()
                ),
                false,
            ));
        }
        frases.extend(self.lo_que_anade().into_iter().map(|f| (f, false)));
        frases
    }

    /// Junta en `p` lo marcado. Las listas se suman; nada de lo de aquí se quita.
    pub fn juntar(&self, p: &mut Preferencias) {
        let c = &self.copia;
        if self.lleva(Parte::Ajustes) {
            let a = &c.ajustes;
            p.bajada_kib = a.bajada_kib;
            p.subida_kib = a.subida_kib;
            p.ratio = a.ratio;
            p.dias_compartiendo = a.dias_compartiendo;
            p.rastreadores_publicos = a.rastreadores_publicos;
            // Dos Mac de la misma casa no pueden tener el mismo en el router.
            if c.equipo.is_empty() || c.equipo == este_equipo() {
                p.puerto = a.puerto;
            }
            p.abrir_puerto = a.abrir_puerto;
            p.mantener_id_alta = a.mantener_id_alta;
            p.ed2k = a.ed2k;
            p.privada = a.privada;
            p.horario = a.horario;
            p.bajar_series = a.bajar_series;
            p.mejorar = a.mejorar;
            p.avisar = a.avisar;
            p.descomprimir = a.descomprimir;
            p.tirar_comprimido = a.tirar_comprimido;
            p.desvelar = a.desvelar;
            p.recordar_busquedas = a.recordar_busquedas;
            p.caratulas = a.caratulas;
            p.datos_publicos = a.datos_publicos;
            p.internet_de_undine = a.internet_de_undine;
            p.completar_fichas = a.completar_fichas;
            p.fichas_de_casa = a.fichas_de_casa;
            p.fichas_de_lo_mio = a.fichas_de_lo_mio.or(p.fichas_de_lo_mio);
            if a.sonidos_elegidos {
                p.elegir_sonidos(a.sonidos, a.voz_undine.unwrap_or(a.sonidos));
            }
            p.volumen_sonidos = a.volumen_sonidos.unwrap_or(p.volumen_sonidos).min(100);
            p.volumen_voz = a.volumen_voz.unwrap_or(p.volumen_voz).min(100);
            p.terminar_siempre = a.terminar_siempre;
            p.barra = a.barra;
            p.al_cerrar = a.al_cerrar;
            p.al_salir = a.al_salir;
            p.iniciar_en_la_barra = a.iniciar_en_la_barra;
            // Donde este Mac ya sepa lo que prefieres, manda lo suyo.
            let mut costumbres = a.costumbres.clone();
            costumbres.sumar(p.costumbres.clone());
            p.costumbres = costumbres;
            // La de este Mac manda. Sin ninguna, se pone la de la copia; si aquí no está, se para
            // todo hasta que se elija.
            if p.interfaz.is_empty() && !a.interfaz.is_empty() && a.interfaz != RED_POR_ELEGIR {
                crate::la_vpn::de_una_copia(p, &a.interfaz, a.vpn.as_ref(), &self.tuneles);
            }
            // Una carpeta vigilada añade sola lo que aparezca: solo con una de aquí.
            if a.vigilada.as_os_str().is_empty() {
                p.vigilar = a.vigilar;
                p.vigilada = PathBuf::new();
            } else if let Some(aqui) = self.pareja(&a.vigilada).filter(|c| self.es_de_aqui(c)) {
                p.vigilar = a.vigilar;
                p.vigilada = aqui;
            }
            p.horas_lentas = a.horas_lentas;
            p.lenta_bajada_kib = a.lenta_bajada_kib;
            p.lenta_subida_kib = a.lenta_subida_kib;
            p.bajar = a.bajar;
            p.horas_de_bajar = a.horas_de_bajar;
            p.a_la_vez = a.a_la_vez;
            p.reparto = a.reparto;
            p.compartiendo_a_la_vez = a.compartiendo_a_la_vez;
            p.solo_rastreadores = a.solo_rastreadores;
            p.avisar_de_copiado = a.avisar_de_copiado;
            p.letras_sueltas = a.letras_sueltas;
            p.tapar_titulos = a.tapar_titulos;
            p.adultos = a.adultos.unwrap_or(p.adultos);
            sumar(&mut p.nunca, &a.nunca);
            p.nunca.truncate(MAX_NUNCA);
            p.semana = a.semana;
            if crate::noche::HORAS.contains(&a.hora_de_noche) {
                p.noche.hora = a.hora_de_noche;
            }
            for regla in a.reglas.iter().filter(|r| r.vale()).take(MAX_REGLAS) {
                // Sin su carpeta aquí no se sabe dónde llevar nada, y de lo mismo manda la de este Mac.
                // La que cuelga de las descargas se crea al usarla; cualquier otra tiene que estar.
                let sirve = |c: &PathBuf| {
                    self.aceptable(c) && (c.is_dir() || c.starts_with(&self.descargas))
                };
                if let Some(aqui) = self.pareja(&regla.carpeta).filter(sirve) {
                    if !p.destinos.contains(&aqui) {
                        p.destinos.push(aqui.clone());
                    }
                    p.reglas.sumar(Regla {
                        carpeta: aqui,
                        ..regla.clone()
                    });
                }
            }
            for destino in &a.destinos {
                if let Some(aqui) = self.pareja(destino).filter(|c| self.es_de_aqui(c))
                    && !p.destinos.contains(&aqui)
                {
                    p.destinos.push(aqui);
                }
            }
        }
        if self.lleva(Parte::Aspecto) {
            let a = &c.aspecto;
            p.tema.clone_from(&a.tema);
            p.idioma.clone_from(&a.idioma);
            p.identidad.clone_from(&a.identidad);
            p.icono.clone_from(&a.icono);
            p.transparencia = a.transparencia;
            p.densidad.clone_from(&a.densidad);
            p.letra.clone_from(&a.letra);
            p.ampliacion = a.ampliacion;
            p.efectos.clone_from(&a.efectos);
            p.volumen = a.volumen;
            p.tamano_subtitulos = a.tamano_subtitulos;
            p.fiestas_de.clone_from(&a.fiestas_de);
            p.cumple.clone_from(&a.cumple);
            p.traje.clone_from(&a.traje);
        }
        if self.lleva(Parte::Series) {
            sumar(&mut p.series, &c.series);
            for persona in &c.personas {
                if persona.vale() && !p.personas.iter().any(|x| x.id == persona.id) {
                    p.personas.push(persona.clone());
                }
            }
            for (n, indexador) in c.indexadores.iter().enumerate() {
                if !p.indexadores.iter().any(|o| o.base == indexador.base) {
                    // Un identificador nuevo: el del archivo podría nombrar una clave que ya está en
                    // el Llavero, y se enviaría a la dirección que diga el archivo.
                    p.indexadores.push(Indexador {
                        id: format!("indexador-{}-{n}", crate::consultor::ahora()),
                        nombre: indexador.nombre.clone(),
                        base: indexador.base.clone(),
                        apagado: false,
                    });
                }
            }
            crate::webs::traer_de_otro(&mut p.webs, &c.webs);
            for canal in &c.canales {
                let ya = p
                    .canales
                    .iter()
                    .chain(&p.canales_por_terminar)
                    .any(|o| o.nombre == canal.nombre && o.regla == canal.regla);
                if !ya {
                    p.canales_por_terminar.push(Canal {
                        id: format!(
                            "pendiente-{}-{}",
                            crate::consultor::ahora(),
                            p.canales_por_terminar.len()
                        ),
                        // Una carpeta de fuera no decide dónde se guarda nada aquí.
                        carpeta: None,
                        ..canal.clone()
                    });
                }
            }
        }
        if self.lleva(Parte::Busquedas) {
            sumar(&mut p.recientes, &c.recientes);
        }
        que_va::poner(p, &c.mas, |parte| self.lleva(parte));
    }

    /// Una carpeta que ya existe y donde se puede dejar algo de fuera.
    fn es_de_aqui(&self, carpeta: &Path) -> bool {
        carpeta.is_dir() && self.aceptable(carpeta)
    }
}

/// La carpeta en la que estaba un torrent, sin la que era solo suya.
fn base_de(t: &TorrentGuardado) -> Option<&Path> {
    let carpeta = Path::new(&t.carpeta);
    if t.propia {
        carpeta.parent()
    } else {
        Some(carpeta)
    }
}

/// La ruta sin enlaces simbólicos hasta donde existe, y lo que falta tal cual.
fn resuelto(ruta: &Path) -> PathBuf {
    ruta.ancestors()
        .find_map(|base| {
            let real = base.canonicalize().ok()?;
            Some(real.join(ruta.strip_prefix(base).ok()?))
        })
        .unwrap_or_else(|| ruta.to_path_buf())
}

fn sumar(aqui: &mut Vec<String>, de_fuera: &[String]) {
    for cosa in de_fuera {
        if !aqui.contains(cosa) {
            aqui.push(cosa.clone());
        }
    }
}

/// Lee y comprueba una copia.
///
/// # Errors
/// Con lo que se le dice a la persona.
pub fn leer(datos: &[u8]) -> Result<Copia, String> {
    if datos.len() as u64 > MAXIMO {
        return Err(t!("Ese archivo es demasiado grande para ser una copia").to_owned());
    }
    let mut copia: Copia = serde_json::from_slice(datos).diciendo(
        "copia",
        t!("Ese archivo no es una copia de Undaload o está dañado"),
    )?;
    let suyos = [FORMATO];
    if !suyos.contains(&copia.formato.as_str()) {
        return Err(t!("Ese archivo no es una copia de Undaload").to_owned());
    }
    if copia.version > VERSION {
        return Err(t!("La copia es de una versión más nueva: actualiza Undaload").to_owned());
    }
    let listas = [
        copia.series.len(),
        copia.episodios_vistos.len(),
        copia.indexadores.len(),
        copia.webs.len(),
        copia.canales.len(),
        copia.recientes.len(),
        copia.ajustes.destinos.len(),
    ];
    let textos = copia
        .series
        .iter()
        .chain(&copia.episodios_vistos)
        .chain(&copia.recientes)
        .chain(copia.indexadores.iter().flat_map(|i| [&i.nombre, &i.base]))
        .chain(copia.canales.iter().map(|c| &c.nombre))
        .chain([
            &copia.ajustes.interfaz,
            &copia.aspecto.tema,
            &copia.aspecto.idioma,
            &copia.aspecto.identidad,
            &copia.aspecto.icono,
            &copia.aspecto.densidad,
            &copia.aspecto.letra,
            &copia.aspecto.efectos,
            &copia.aspecto.fiestas_de,
            &copia.aspecto.cumple,
            &copia.aspecto.traje,
        ]);
    if listas.iter().any(|n| *n > MAX_LISTA)
        || copia.torrents.len() > MAX_TORRENTS
        || copia.posiciones.len() > MAX_VISTAS
        || textos.into_iter().any(|t| t.len() > MAX_TEXTO)
        || !copia.suyo.cabe()
    {
        return Err(t!("La copia trae más de lo que una copia puede traer").to_owned());
    }
    copia.suyo.arreglar();
    // Las mismas reglas que al añadirlo a mano: cifrado si sale de casa.
    copia.indexadores.retain(|i| {
        let base = i.base.to_ascii_lowercase();
        runtime::es_direccion_web(&i.base)
            && (base.starts_with("https://") || crate::consultor::en_casa(&i.base))
    });
    let a = &mut copia.ajustes;
    if !a.ratio.is_finite() || a.ratio < 0.0 {
        a.ratio = 0.0;
    }
    let de_serie = Aspecto::default();
    let acotar = |v: f32, max: f32, si_no: f32| {
        if v.is_finite() {
            v.clamp(0.0, max)
        } else {
            si_no
        }
    };
    let v = &mut copia.aspecto;
    v.transparencia = acotar(v.transparencia, 1.0, de_serie.transparencia);
    v.volumen = acotar(v.volumen, 100.0, de_serie.volumen);
    v.tamano_subtitulos = acotar(v.tamano_subtitulos, 300.0, de_serie.tamano_subtitulos).max(50.0);
    if crate::theme::Tema::de_id(&v.tema).is_none() {
        v.tema = de_serie.tema;
    }
    if !crate::idioma::se_puede_elegir(&v.idioma) {
        v.idioma = de_serie.idioma;
    }
    if !crate::celebra::se_puede_elegir(&v.fiestas_de) {
        v.fiestas_de = de_serie.fiestas_de;
    }
    if crate::celebra::cumple(&v.cumple).is_none() {
        v.cumple = de_serie.cumple;
    }
    if !crate::vista::undine::vestuario::se_puede_elegir(&v.traje) {
        v.traje = de_serie.traje;
    }
    if crate::temas::Identidad::de_id(&v.identidad).is_none()
        && !crate::mis_temas::es_suyo(&v.identidad)
    {
        v.identidad = de_serie.identidad;
    }
    if crate::icono::Icono::de_id(&v.icono).is_none() {
        v.icono = de_serie.icono;
    }
    if crate::apariencia::Densidad::de_id(&v.densidad).is_none() {
        v.densidad = de_serie.densidad;
    }
    if crate::apariencia::Letra::de_id(&v.letra).is_none() {
        v.letra = de_serie.letra;
    }
    if !crate::apariencia::AMPLIACIONES.contains(&v.ampliacion) {
        v.ampliacion = de_serie.ampliacion;
    }
    if crate::apariencia::Efectos::de_id(&v.efectos).is_none() {
        v.efectos = de_serie.efectos;
    }
    Ok(copia)
}

fn leer_archivo(ruta: &Path) -> Result<Copia, String> {
    let archivo =
        std::fs::File::open(ruta).diciendo("copia", t!("No se puede abrir ese archivo"))?;
    let ficha = archivo
        .metadata()
        .ok()
        .filter(std::fs::Metadata::is_file)
        .ok_or(t!("Eso no es un archivo"))?;
    if ficha.len() > MAXIMO {
        return Err(t!("Ese archivo es demasiado grande para ser una copia").to_owned());
    }
    let mut datos = Vec::new();
    archivo
        .take(MAXIMO + 1)
        .read_to_end(&mut datos)
        .diciendo("copia", t!("No se puede leer ese archivo"))?;
    let datos = de_antes::descomprimir(datos).diciendo(
        "copia",
        t!("Ese archivo no es una copia de Undaload o está dañado"),
    )?;
    leer(&datos)
}

/// Lo que se saca de la interfaz para una copia.
struct DeAqui {
    ajustes: Ajustes,
    aspecto: Aspecto,
    series: Vec<String>,
    personas: Vec<crate::personas::Persona>,
    episodios_vistos: Vec<String>,
    indexadores: Vec<Indexador>,
    webs: Vec<undaload_sources::propio::Buscador>,
    canales: Vec<Canal>,
    recientes: Vec<String>,
    descargas: PathBuf,
    mas: serde_json::Map<String, serde_json::Value>,
    /// Llega detrás de lo que se esté guardando.
    suyo: tokio::sync::oneshot::Receiver<Result<Personal, String>>,
    /// Los pódcast que llevan una clave en su dirección: no van.
    con_clave: usize,
}

impl DeAqui {
    fn de(s: &mut State, con_conversaciones: bool) -> Self {
        let (suyo, con_clave) = suyo::pedir(s, con_conversaciones);
        let p = &s.preferencias;
        Self {
            mas: que_va::sacar(p),
            suyo,
            con_clave,
            ajustes: Ajustes::de(p),
            aspecto: Aspecto {
                temas: s.mis_temas.para_llevar(),
                extensiones: crate::mis_extensiones::para_llevar(s),
                ..Aspecto::de(p)
            },
            series: p.series.clone(),
            personas: p.personas.clone(),
            episodios_vistos: s.avisos.vistos.claves().to_vec(),
            indexadores: p.indexadores.clone(),
            webs: p.webs.clone(),
            canales: p
                .canales
                .iter()
                .chain(&p.canales_por_terminar)
                .cloned()
                .collect(),
            recientes: p.recientes.clone(),
            descargas: s.entorno.carpeta_de_descargas(),
        }
    }
}

impl DeAqui {
    /// Quita de los ajustes lo que nombra algo de adultos: a quién se sigue, qué se busca y dónde. Dice si había algo.
    fn apartar(&mut self, fuera: &DeAdultos) -> bool {
        let habia = self.con_nombre();
        let va = |nombre: &str| !fuera.nombra(nombre);
        self.recientes.retain(|b| va(b));
        self.series.retain(|t| va(t));
        self.episodios_vistos.retain(|t| va(t));
        // Lo que se sigue de una web lleva lo buscado en su identificador.
        self.personas.retain(|p| va(&p.nombre) && va(&p.id));
        self.webs.retain(|w| va(&w.nombre) && va(&w.plantilla));
        self.indexadores.retain(|i| va(&i.nombre) && va(&i.base));
        self.canales.retain(|c| va(&c.nombre));
        if let Some(serde_json::Value::Array(por_ver)) = self.mas.get_mut("por_ver") {
            por_ver.retain(|t| t.as_str().is_none_or(va));
        }
        for campo in ["lo_nuevo", "tiempo_jugado"] {
            if let Some(serde_json::Value::Object(suyos)) = self.mas.get_mut(campo) {
                suyos.retain(|clave, _| va(clave));
            }
        }
        self.con_nombre() < habia
    }

    /// Cuántas cosas lleva de las que mira [`Self::apartar`].
    fn con_nombre(&self) -> usize {
        let demas = self.mas.values().map(|v| match v {
            serde_json::Value::Array(l) => l.len(),
            serde_json::Value::Object(o) => o.len(),
            _ => 0,
        });
        self.recientes.len()
            + self.series.len()
            + self.episodios_vistos.len()
            + self.personas.len()
            + self.webs.len()
            + self.indexadores.len()
            + self.canales.len()
            + demas.sum::<usize>()
    }
}

/// Reúne la copia y la escribe en `ruta`. Devuelve lo que se le cuenta a la persona.
async fn escribir(
    motores: Arc<EngineManager>,
    mut aqui: DeAqui,
    ruta: PathBuf,
    con_privados: bool,
    fuera: DeAdultos,
    comprimida: bool,
) -> Result<String, String> {
    let frase = undaload_engines::fallos::en_frase;
    let llega = &mut aqui.suyo;
    let mut suyo = llega.await.diciendo(
        "copia",
        t!("No se pudo leer lo que has visto, guardado y corregido"),
    )??;
    let de_lo_hecho = fuera.apartar(&mut suyo);
    let se_queda_algo = aqui.apartar(&fuera) || de_lo_hecho;
    let recogida = motores
        .torrents_para_copia(con_privados, &fuera.ids)
        .await
        .map_err(frase)?;
    let mut posiciones = motores.vistas_para_copia().map_err(frase)?;
    // Una posición lleva la huella del torrent, que basta para saber cuál es.
    posiciones.retain(|p| !fuera.ids.contains(&p.infohash));
    let cuantos = recogida.torrents.len();
    let copia = Copia {
        formato: FORMATO.to_owned(),
        version: VERSION,
        equipo: este_equipo(),
        descargas: aqui.descargas,
        casa: std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default(),
        mas: aqui.mas,
        suyo,
        ajustes: aqui.ajustes,
        aspecto: aqui.aspecto,
        series: aqui.series,
        personas: aqui.personas,
        episodios_vistos: aqui.episodios_vistos,
        indexadores: aqui.indexadores,
        webs: aqui.webs,
        canales: aqui.canales,
        recientes: aqui.recientes,
        posiciones,
        torrents: recogida.torrents,
    };
    let datos = serde_json::to_vec(&copia).map_err(|e| frase(e.into()))?;
    // Lo que no se podría volver a traer no se da por guardado.
    leer(&datos)?;
    let datos = if comprimida {
        de_antes::comprimir(&datos).map_err(|e| frase(e.into()))?
    } else {
        datos
    };
    // Lo que dejara a medio escribir un cierre de golpe está en la carpeta de la persona.
    undaload_engines::guardado::recoger_restos(&ruta);
    undaload_engines::guardado::guardar(&ruta, &datos).map_err(frase)?;
    let mut dicho = tf!("Copia guardada con {cuantos} torrents");
    if recogida.privados > 0 {
        dicho.push_str(&tf!(
            "; {} privados se han quedado fuera",
            recogida.privados
        ));
    }
    if recogida.apartados > 0 && fuera.se_dice {
        dicho.push_str(&tf!(
            "; {} de adultos se han quedado fuera",
            recogida.apartados
        ));
    } else if se_queda_algo && fuera.se_dice {
        dicho.push_str(t!("; lo de adultos se ha quedado fuera"));
    }
    if aqui.con_clave > 0 {
        dicho.push_str(&tf!(
            "; {} pódcast con tu clave en la dirección se han quedado fuera",
            aqui.con_clave
        ));
    }
    if recogida.ilegibles > 0 {
        dicho.push_str(&tf!("; {} no se han podido leer", recogida.ilegibles));
    }
    Ok(dicho)
}

/// Abre el diálogo de guardar.
pub fn preguntar_guardar(s: &mut State) {
    s.abrir(Dialogo::GuardarCopia {
        con_privados: false,
        // Quien lo tiene con lo demás no espera que falte.
        con_adultos: crate::adultos::con_lo_demas(s),
        con_conversaciones: false,
    });
}

/// Marca si va lo de adultos. Con el candado echado, antes hay que abrirlo.
pub fn alternar_adultos(s: &mut State) {
    if crate::candado::cerrado(s) {
        return crate::candado::pedir(s, crate::candado::Para::Ver);
    }
    if let Some(Dialogo::GuardarCopia { con_adultos, .. }) = &mut s.dialogo {
        *con_adultos = !*con_adultos;
    }
}

/// Pide dónde y la guarda.
pub fn guardar(s: &mut State, tx: &mut rune::Tx) {
    let Some(Dialogo::GuardarCopia {
        con_privados,
        con_adultos,
        con_conversaciones,
    }) = s.dialogo.take()
    else {
        return;
    };
    let opciones = rune::FileDialogOptions {
        file_name: Some(tf!("Mi Undaload.{EXTENSION}")),
        ..rune::FileDialogOptions::default()
    };
    tx.save_file(
        opciones,
        move |s: &mut State, respuesta, _: &mut rune::Tx| match respuesta {
            Ok(Some(ruta)) => guardar_en(s, ruta, con_privados, con_adultos, con_conversaciones),
            Ok(None) => {}
            Err(e) => crate::runtime::sin_selector(s, &e, t!("archivos")),
        },
    );
}

/// Guarda lo de Undaload junto a la copia de la Biblioteca, sin preguntar ni decir nada. Va lo de siempre: ni lo privado, ni
/// lo de adultos, ni las conversaciones.
pub(crate) fn guardar_callada(s: &mut State, en: &Path) {
    let aqui = DeAqui::de(s, false);
    let fuera = DeAdultos::que_se_quedan(s);
    let motores = s.entorno.motores();
    let ruta = en.join(tf!("Mi Undaload.{EXTENSION}"));
    s.entorno.lanzar(async move {
        if let Err(e) = escribir(motores, aqui, ruta, false, fuera, false).await {
            undaload_sistema::diario::anotar("respaldo", e);
        }
    });
}

fn guardar_en(
    s: &mut State,
    ruta: PathBuf,
    con_privados: bool,
    con_adultos: bool,
    con_conversaciones: bool,
) {
    let aqui = DeAqui::de(s, con_conversaciones);
    let fuera = if con_adultos {
        DeAdultos::default()
    } else {
        DeAdultos::que_se_quedan(s)
    };
    let motores = s.entorno.motores();
    let buzon = s.entorno.buzon();
    let pulso = s.entorno.pulso.clone();
    s.avisar(Tono::Bien, t!("Guardando la copia…"));
    let a_medias = s.entorno.a_medias();
    s.entorno.lanzar(async move {
        let _a_medias = a_medias;
        let fin = escribir(motores, aqui, ruta, con_privados, fuera, false).await;
        buzon.enviar(Evento::CopiaHecha(fin));
        pulso.notify_one();
    });
}

/// Pide el archivo de una copia.
pub fn elegir(tx: &mut rune::Tx) {
    let extensiones = vec![EXTENSION.to_owned()];
    let opciones = rune::FileDialogOptions {
        filters: vec![(t!("Copia de Undaload").to_owned(), extensiones)],
        confirm_label: Some(t!("Elegir").to_owned()),
        ..rune::FileDialogOptions::default()
    };
    tx.open_file(
        opciones,
        |s: &mut State, respuesta, _: &mut rune::Tx| match respuesta {
            Ok(Some(ruta)) => abrir(s, ruta),
            Ok(None) => {}
            Err(e) => crate::runtime::sin_selector(s, &e, t!("archivos")),
        },
    );
}

/// Lee una copia sin parar la interfaz y enseña lo que haría.
pub fn abrir(s: &mut State, ruta: PathBuf) {
    let motores = s.entorno.motores();
    let buzon = s.entorno.buzon();
    let pulso = s.entorno.pulso.clone();
    let descargas = s.entorno.carpeta_de_descargas();
    let aqui = Aqui::de(s);
    s.copia_leyendose = true;
    s.entorno.lanzar(async move {
        let leida = tokio::task::spawn_blocking(move || {
            let copia = leer_archivo(&ruta)?;
            let mut traer = Traer::preparar(
                copia,
                descargas,
                undaload_sistema::tuneles::hay().unwrap_or_default(),
            );
            traer.repasar(|id| motores.ya_en_la_lista(id));
            traer.prever(motores.store(), &aqui)?;
            traer.origen = ruta;
            Ok(traer)
        })
        .await
        .diciendo("copia", t!("No se pudo leer la copia"))
        .flatten();
        buzon.enviar(Evento::CopiaLeida(leida.map(Box::new)));
        pulso.notify_one();
    });
}

/// Ya se ha leído.
pub fn recibir(s: &mut State, leida: Result<Box<Traer>, String>) {
    s.copia_leyendose = false;
    match leida {
        Ok(traer) => s.abrir(Dialogo::TraerCopia(traer)),
        Err(motivo) => s.avisar(Tono::Mal(Sujeto::llamado(t!("Ajustes"))), motivo),
    }
}

/// Marca o desmarca una parte.
pub fn alternar(s: &mut State, parte: usize) {
    if let Some(Dialogo::TraerCopia(t)) = &mut s.dialogo
        && let Some(marcada) = t.partes.get_mut(parte)
    {
        *marcada = !*marcada;
    }
}

/// Que Undine recuerde lo que trae la copia, o que no.
pub fn alternar_recuerdos(s: &mut State) {
    if let Some(Dialogo::TraerCopia(t)) = &mut s.dialogo {
        t.previsto.sin_recuerdos = !t.previsto.sin_recuerdos;
    }
}

/// Enseña todo lo que recordaría, por largo que sea.
pub fn ver_los_recuerdos(s: &mut State) {
    if let Some(Dialogo::TraerCopia(t)) = &mut s.dialogo {
        t.previsto.recuerda_entero = true;
    }
}

/// Elige qué carpeta de aquí hace de la del otro Mac.
pub fn emparejar(tx: &mut rune::Tx, cual: usize) {
    runtime::elegir_carpeta(tx, move |s, ruta| {
        let motores = s.entorno.motores();
        let buzon = s.entorno.buzon();
        let pulso = s.entorno.pulso.clone();
        let suyo = Aqui::de(s);
        let Some(Dialogo::TraerCopia(t)) = &mut s.dialogo else {
            return;
        };
        let Some((_, aqui)) = t.carpetas.get_mut(cual) else {
            return;
        };
        *aqui = Some(ruta);
        let mut traer = t.clone();
        s.entorno.lanzar(async move {
            let repasado = tokio::task::spawn_blocking(move || {
                traer.repasar(|id| motores.ya_en_la_lista(id));
                if let Err(e) = traer.prever(motores.store(), &suyo) {
                    undaload_sistema::diario::anotar("copia", e);
                }
                traer
            });
            if let Ok(traer) = repasado.await {
                buzon.enviar(Evento::CopiaRepasada(traer));
                pulso.notify_one();
            }
        });
    });
}

/// Con la carpeta nueva ya se sabe qué pasará; lo marcado mientras tanto se respeta.
pub fn repasada(s: &mut State, mut traer: Box<Traer>) {
    if let Some(Dialogo::TraerCopia(actual)) = &mut s.dialogo {
        traer.partes = actual.partes;
        *actual = traer;
    }
}

/// La persona ha dicho que sí: primero se guarda lo de ahora, por si quiere volver.
pub fn aplicar(s: &mut State) {
    let esperando = s.preferencias.interfaz == RED_POR_ELEGIR;
    if esperando && matches!(&s.dialogo, Some(Dialogo::TraerCopia(t)) if t.lleva(Parte::Torrents)) {
        s.avisar(Tono::Mal(Sujeto::LaApp), t!("Elige antes en Ajustes si descargas por una VPN: mientras tanto no entra ningún torrent"));
        return;
    }
    let Some(Dialogo::TraerCopia(traer)) = s.dialogo.take() else {
        return;
    };
    let aqui = DeAqui::de(s, true);
    let motores = s.entorno.motores();
    let buzon = s.entorno.buzon();
    let pulso = s.entorno.pulso.clone();
    let antes = de_antes::sitio(s);
    s.avisar(
        Tono::Bien,
        t!("Guardando lo de ahora antes de traer la copia…"),
    );
    let a_medias = s.entorno.a_medias();
    s.entorno.lanzar(async move {
        let _a_medias = a_medias;
        let guardado = match antes {
            // Entera: es para volver atrás en este Mac, y no sale de los datos de la app.
            Some(ruta) => {
                let nada_fuera = DeAdultos::default();
                escribir(motores, aqui, ruta, true, nada_fuera, true)
                    .await
                    .map(drop)
            }
            None => Ok(()),
        };
        buzon.enviar(Evento::CopiaPreparada(traer, guardado));
        pulso.notify_one();
    });
}

/// Con lo de antes a salvo, trae lo marcado.
pub fn preparada(s: &mut State, traer: Box<Traer>, guardado: Result<(), String>) {
    if let Err(motivo) = guardado {
        s.avisar(
            Tono::Mal(Sujeto::LaApp),
            tf!("No se ha traído nada: no se pudo guardar lo de ahora ({motivo})"),
        );
        return;
    }
    de_antes::medir(s);
    empieza(s, &traer.origen);
    // El libro que se esté leyendo guardaría al cerrarse lo suyo de antes, sin lo que llega.
    if s.visor.abierto.is_some() {
        crate::visor::cerrar(s);
    }
    crate::visor::otras::cerrar_los_que(s, |_, _| true);
    let (antes_red, antes_privada) = (s.preferencias.interfaz.clone(), s.preferencias.privada);
    let mut juntas = s.preferencias.clone();
    traer.juntar(&mut juntas);
    if traer.lleva(Parte::Aspecto) {
        let suyo = &traer.copia.aspecto;
        if let Some(id) = crate::mis_temas::traer(s, &suyo.temas, &suyo.identidad) {
            juntas.identidad = id;
        }
        crate::mis_extensiones::traer(s, &suyo.extensiones);
    }
    juntas.sin_lo_vetado();
    // Puede traer apagada la búsqueda privada: lo dicho hasta ahora con ella no se guarda.
    crate::conversaciones::marcar_privada(s);
    runtime::preferir(s, |p| *p = juntas);
    if traer.lleva(Parte::Series) {
        for clave in &traer.copia.episodios_vistos {
            s.avisos.vistos.apuntar(clave.clone());
        }
        crate::avisos::guardar(s);
    }
    let hecho = traer_lo_suyo(s, &traer);
    runtime::aplicar_traidos(s, antes_privada);
    // Con la VPN sin elegir no entra nada: esa se pone después de dar de alta, que es en pausa. Una de
    // verdad, antes que nada: lo que ya bajaba no puede seguir por la otra mientras tanto.
    let red = (s.preferencias.interfaz != antes_red).then(|| s.preferencias.interfaz.clone());
    if red.is_some() {
        s.amule = None;
    }
    let vpn = red.clone().filter(|r| r != RED_POR_ELEGIR);
    if vpn.is_some() {
        let nuevas = s.preferencias.clone();
        crate::proxy::fijar(s, &nuevas);
        // La lista de VPN es de cuando se leyó la copia.
        crate::la_vpn::mirar(s);
    }
    let motores = s.entorno.motores();
    let buzon = s.entorno.buzon();
    let pulso = s.entorno.pulso.clone();
    let a_medias = s.entorno.a_medias();
    s.entorno.lanzar(async move {
        let _a_medias = a_medias;
        let mut fallos = 0;
        let mut traidos = 0;
        // Primero lo que no se puede volver a hacer.
        let suyo = hecho
            .await
            .unwrap_or_else(|_| Err(t!("la app se estaba cerrando").to_owned()));
        if vpn.is_some()
            && let Err(e) = motores.aplicar_red().await
        {
            undaload_sistema::diario::anotar("copia", e);
            fallos += 1;
        }
        // Si lo suyo no ha cabido, los torrents tampoco: se dice y se vuelve a traer entera.
        if traer.lleva(Parte::Torrents) && suyo.is_ok() {
            for (torrent, previo) in traer.copia.torrents.iter().zip(&traer.torrents) {
                if previo.ya_esta {
                    continue;
                }
                match motores
                    .traer_torrent(torrent, &traer.destino(torrent))
                    .await
                {
                    Ok(()) => traidos += 1,
                    Err(e) => {
                        undaload_sistema::diario::anotar("copia", e);
                        fallos += 1;
                    }
                }
            }
        }
        if let Some(red) = red.filter(|_| vpn.is_none()) {
            // Sin decir cuál, la sesión no se abre, y eso es lo que se quiere.
            let _ = motores.elegir_red(Some(red)).await;
        }
        if traer.lleva(Parte::Posiciones) {
            // Lo visto de una descarga que no ha entrado se queda sin ella.
            let b = &traer.copia.suyo.base;
            let descargas = (b.vistos.iter().filter_map(|(_, v)| v.descarga.clone()))
                .chain(b.miradas.iter().filter_map(|m| m.descarga.clone()))
                .collect();
            let puestas = motores.traer_vistas(&traer.copia.posiciones).map(drop);
            let sueltas = motores.store().soltar_las_que_faltan(&descargas);
            for e in [puestas, sueltas].into_iter().filter_map(Result::err) {
                undaload_sistema::diario::anotar("copia", e);
                fallos += 1;
            }
        }
        if let Err(motivo) = suyo {
            buzon.enviar(Evento::CopiaTraida(Err(motivo)));
            pulso.notify_one();
            return;
        }
        let mut dicho = t!("Copia traída").to_owned();
        if traidos > 0 {
            dicho.push_str(&tf!(": {traidos} torrents, en pausa"));
        }
        if fallos > 0 {
            dicho.push_str(&tf!("; {fallos} cosas no han podido ser"));
        }
        dicho.push_str(t!(". Para aplicarlo todo hay que volver a abrir Undaload"));
        buzon.enviar(Evento::CopiaTraida(Ok(dicho)));
        pulso.notify_one();
    });
}

/// Dónde se apunta que se está trayendo una: si la app se cierra a mitad, al volver se dice.
const A_MEDIAS: &str = "trayendo.json";

fn empieza(s: &State, origen: &Path) {
    if let Some(ruta) = s.entorno.junto_a_ajustes(A_MEDIAS)
        && let Ok(datos) = serde_json::to_vec(origen)
    {
        s.entorno.en_fila(move || {
            if let Err(e) = undaload_engines::guardado::guardar(&ruta, &datos) {
                undaload_sistema::diario::anotar("copia", e);
            }
        });
    }
}

/// Al abrir la app: si la última vez se quedó una a medio traer, se dice una vez y se puede seguir.
pub(crate) fn empezar(s: &mut State) {
    de_antes::medir(s);
    let Some(ruta) = s.entorno.junto_a_ajustes(A_MEDIAS) else {
        return;
    };
    let Some(origen) = std::fs::read(&ruta)
        .ok()
        .and_then(|datos| serde_json::from_slice::<PathBuf>(&datos).ok())
    else {
        return;
    };
    s.entorno.en_fila(move || {
        let _ = std::fs::remove_file(&ruta);
    });
    s.copia_a_medias = Some(origen);
    avisar_a_medias(s, t!("La copia del otro Mac se quedó a medio traer"));
}

fn avisar_a_medias(s: &mut State, texto: &str) {
    s.poner_aviso(crate::errores::Aviso {
        texto: texto.to_owned(),
        detalle: t!("Vuelve a traerla: lo que ya está no se repite").to_owned(),
        tono: Tono::Mal(Sujeto::LaApp),
        hasta: None,
        lleva: Some(crate::errores::Lleva::Copia),
    });
}

/// Vuelve a enseñar la que se quedó a medias.
pub(crate) fn seguir(s: &mut State) {
    if let Some(ruta) = s.copia_a_medias.take() {
        abrir(s, ruta);
    }
}

/// Ha acabado de traerse, o no ha podido ser.
pub(crate) fn traida(s: &mut State, fin: Result<String, String>) {
    let apuntada = s.entorno.junto_a_ajustes(A_MEDIAS);
    let origen = apuntada.and_then(|ruta| {
        let datos = std::fs::read(&ruta).ok()?;
        s.entorno.en_fila(move || {
            let _ = std::fs::remove_file(&ruta);
        });
        serde_json::from_slice::<PathBuf>(&datos).ok()
    });
    match fin {
        // Parte de lo traído se lee al abrir: se queda ahí hasta que lo pulse o lo cierre.
        Ok(dicho) => s.poner_aviso(crate::errores::Aviso {
            texto: dicho,
            detalle: String::new(),
            tono: Tono::Bien,
            hasta: Some(f64::INFINITY),
            lleva: Some(crate::errores::Lleva::VolverAAbrir),
        }),
        Err(motivo) => {
            s.copia_a_medias = origen.or(s.copia_a_medias.take());
            avisar_a_medias(s, &tf!("La copia no se ha traído entera: {motivo}"));
        }
    }
}

/// Suma lo que la persona hizo en el otro Mac a lo de aquí. Lo de la base, todo o nada. Al acabar dice si está todo en
/// el disco, y si no, por qué.
fn traer_lo_suyo(
    s: &mut State,
    traer: &Traer,
) -> tokio::sync::oneshot::Receiver<Result<(), String>> {
    let suyo = &traer.copia.suyo;
    if traer.lleva(Parte::Musica) {
        crate::musica::podcast::seguir_todos(s, suyo.podcast.clone());
    }
    if traer.lleva(Parte::Lectura) {
        crate::visor::gustos::sumar(s, &suyo.lectura);
    }
    if traer.lleva(Parte::Biblioteca) {
        let nuevas = traer.previsto.nuevas.clone();
        if !nuevas.is_empty() {
            crate::biblioteca::acciones::anadir_carpetas(s, nuevas);
        }
    }
    let aqui = Aqui::de(s);
    let charlas = traer
        .lleva(Parte::Conversaciones)
        .then(|| (suyo.conversaciones.clone(), aqui.conversaciones.clone()));
    let recuerda = aqui
        .recuerda
        .clone()
        .filter(|_| traer.lleva(Parte::Conversaciones) && !traer.previsto.sin_recuerdos)
        .map(|con| (con, crate::apuntes::que_valgan(suyo.recuerda.clone())));
    let abierta = s.conversaciones.abierta().map(str::to_owned);
    let marcado = traer.lo_marcado();
    let (almacen, buzon) = (s.entorno.motores().store().clone(), s.entorno.buzon());
    // Lo que se acaba de cambiar en la app, para ver que ha llegado al disco.
    let lectura = s
        .entorno
        .junto_a_ajustes("lectura.json")
        .filter(|_| traer.lleva(Parte::Lectura))
        .map(|ruta| (ruta, crate::visor::gustos::para_copia(s)));
    let podcast = s
        .entorno
        .junto_a_ajustes("podcast.json")
        .filter(|_| traer.lleva(Parte::Musica))
        .map(|ruta| (ruta, s.musica.podcast.seguidos.clone()));
    let (acabado, espera) = tokio::sync::oneshot::channel();
    let ajustes = s.entorno.constan_los_ajustes();
    // Por la fila: detrás de lo que se esté guardando y delante de lo que venga.
    s.entorno.en_fila(move || {
        let sumado = almacen
            .sumar_lo_suyo(&marcado, &aqui.como(), crate::consultor::ahora())
            .map_err(undaload_engines::fallos::en_frase);
        let charlas = match charlas {
            Some((charlas, Some(carpeta))) => {
                crate::conversaciones::traer(&carpeta, &charlas, abierta.as_deref()).map(drop)
            }
            _ => Ok(()),
        };
        let charlas = charlas.and_then(|()| match recuerda {
            Some((con, suyo)) => con.traer(suyo).map_err(undaload_engines::fallos::en_frase),
            None => Ok(()),
        });
        let constan = ajustes()
            && lectura.is_none_or(|(ruta, hay)| crate::visor::gustos::consta(&ruta, &hay))
            && podcast.is_none_or(|(ruta, hay)| crate::musica::podcast::consta(&ruta, &hay));
        let (sumado, fin) = match sumado {
            Ok(sumado) => (Some(Box::new(sumado)), charlas),
            Err(motivo) => (None, Err(motivo)),
        };
        let fin = fin.and_then(|()| match constan {
            true => Ok(()),
            false => Err(t!("no se ha podido escribir en el disco").to_owned()),
        });
        // Primero lo que se vuelve a leer: el aviso va detrás.
        buzon.enviar(Evento::CopiaSumada(sumado));
        let _ = acabado.send(fin);
    });
    espera
}

/// Lo suyo ya está en la base: se vuelve a leer, y se ve sin reabrir.
pub fn sumada(s: &mut State, sumado: Option<Box<undaload_engines::store::Sumado>>) {
    if let Some(id) = sumado.and_then(|x| x.quiero_ver) {
        runtime::preferir(s, |p| p.quiero_ver = Some(id));
    }
    crate::continuar::empezar(s);
    crate::reproduccion::leer_como_se_ven(s);
    crate::musica::releer(s);
    crate::conversaciones::releer(s);
    crate::apuntes::han_llegado(s);
    match &s.biblioteca.obrero {
        Some(obrero) => obrero.releer(),
        None => s.biblioteca.ensuciar(),
    }
}

/// Una copia de otro Mac para las capturas.
#[must_use]
pub fn de_muestra() -> Traer {
    let mut copia = Copia {
        series: vec!["Silo".to_owned()],
        recientes: vec!["Sintel".to_owned()],
        canales: vec![Canal {
            nombre: "Novedades de Blender".to_owned(),
            ..Canal::default()
        }],
        ..Copia::default()
    };
    copia.ajustes.bajada_kib = 2_048;
    copia.torrents = vec![TorrentGuardado::default(); 3];
    copia.suyo = Personal::de_muestra();
    let previo = |nombre: &str, ya_esta, hay_archivos, apartado| Previo {
        nombre: nombre.to_owned(),
        fuera: None,
        ya_esta,
        hay_archivos,
        apartado,
        tamano: 0,
        fallo: None,
    };
    Traer {
        copia: Arc::new(copia),
        partes: Parte::TODAS.map(|p| p != Parte::Conversaciones),
        carpetas: vec![("/Volumes/Cine/Animación".into(), None)],
        torrents: vec![
            previo("Sintel.2010.2160p.BluRay", false, false, false),
            previo(t!("Big Buck Bunny"), true, false, false),
            previo("Ubuntu 26.04 para PC", false, false, true),
        ],
        previsto: Previsto::de_muestra(),
        origen: PathBuf::new(),
        descargas: "/Users/tú/Downloads/Undaload".into(),
        tuneles: Vec::new(),
    }
}

#[cfg(test)]
mod tests;
