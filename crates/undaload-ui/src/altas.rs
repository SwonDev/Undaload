//! Lo que se está añadiendo y su motor aún no conoce. Un magnet puede pasar minutos buscando a quien lo
//! comparte: si la app se cierra mientras tanto, al abrirla se vuelve a pedir.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use undaload_engines::busca::Cuenta;
use undaload_engines::guardado;
use undaload_engines::manager::Recuento;
use undaload_engines::salud::{self, CausaFallo};
use undaload_engines::video::Calidad;
use undaload_sources::abierto::{Adjunto, Proyecto};
use undaload_sources::category::Category;
use undaload_sources::hash::InfoHash;
use undaload_sources::hit::SearchHit;
use undaload_sources::obra;
use undaload_sources::procedencia::Procedencia;
use undaload_sources::source::SourceKind;

use crate::enlace::Enlace;
use crate::formato;
use crate::lote::Pedida;
use crate::modo::Modo;
use crate::por_la_normal;
use crate::programas::{self, Que};
use crate::runtime;
use crate::state::{Alta, Resultado, State};

const ARCHIVO: &str = "altas.json";
/// Segundos. Si lleva más cuando se dice que no hay nadie, ya se dijo antes de cerrar la app o de reintentar.
const ACABA_DE_EMPEZAR: u64 = 5 * 60;

/// Qué pidió la persona, con lo justo para volver a pedirlo.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Pedido {
    /// Un enlace que se pegó o se abrió.
    Enlace {
        texto: String,
        carpeta: Option<PathBuf>,
        /// De un vídeo, en qué calidad.
        #[serde(default)]
        calidad: Option<String>,
        /// En pausa, con huella…
        #[serde(default)]
        modo: Modo,
    },
    /// Un vídeo con todo lo que se eligió: un trozo no puede volver entero.
    Video {
        clave: String,
        url: String,
        titulo: String,
        nombre: Option<String>,
        queda: String,
        calidad: String,
        opciones: serde_json::Value,
        carpeta: Option<PathBuf>,
        #[serde(default)]
        modo: Modo,
    },
    /// Un resultado de la búsqueda.
    Resultado {
        titulo: String,
        fuente: String,
        categoria: String,
        infohash: Option<String>,
        magnet: Option<String>,
        torrent: Option<String>,
        directa: Option<String>,
        pagina: Option<String>,
        privado: bool,
        carpeta: Option<PathBuf>,
        /// Autor, licencia y huella publicada: sin la huella, al reanudar no se comprobaría.
        #[serde(default)]
        autor: Option<String>,
        #[serde(default)]
        licencia: Option<String>,
        #[serde(default)]
        huella: Option<String>,
    },
    /// Algo de un proyecto abierto, y si después hay que instalarlo.
    Programa {
        resultado: Box<Pedido>,
        proyecto: DeProyecto,
        que: DeQue,
        instalar: bool,
    },
}

/// De un [`Proyecto`], lo que hace falta para volver a mirar su versión.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeProyecto {
    forja: String,
    id: String,
    autor: String,
    nombre: String,
    web: String,
    rama: String,
}

/// Un [`Que`] que se puede guardar.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum DeQue {
    ParaMac,
    ParaInstalar,
    Codigo,
    Archivo {
        nombre: String,
        url: String,
        tamano: Option<u64>,
        sha256: Option<String>,
    },
}

impl From<&Que> for DeQue {
    fn from(que: &Que) -> Self {
        match que {
            Que::ParaMac => Self::ParaMac,
            Que::ParaInstalar => Self::ParaInstalar,
            Que::Codigo => Self::Codigo,
            Que::Archivo(a) => Self::Archivo {
                nombre: a.nombre.clone(),
                url: a.url.clone(),
                tamano: a.tamano,
                sha256: a.sha256.clone(),
            },
        }
    }
}

impl From<DeQue> for Que {
    fn from(que: DeQue) -> Self {
        match que {
            DeQue::ParaMac => Self::ParaMac,
            DeQue::ParaInstalar => Self::ParaInstalar,
            DeQue::Codigo => Self::Codigo,
            DeQue::Archivo {
                nombre,
                url,
                tamano,
                sha256,
            } => Self::Archivo(Adjunto {
                nombre,
                url,
                tamano,
                sha256,
                git: None,
            }),
        }
    }
}

impl DeProyecto {
    fn proyecto(self) -> Option<Proyecto> {
        Some(Proyecto {
            forja: fuente(&self.forja)?,
            id: self.id,
            autor: self.autor,
            nombre: self.nombre,
            descripcion: String::new(),
            estrellas: 0,
            licencia: None,
            lenguaje: None,
            actualizado: None,
            archivado: false,
            web: self.web,
            rama: self.rama,
        })
    }
}

fn fuente(id: &str) -> Option<SourceKind> {
    SourceKind::ALL.into_iter().find(|k| k.id() == id)
}

impl Pedido {
    pub(crate) fn de_programa(
        r: &Resultado,
        p: &Proyecto,
        que: &Que,
        instalar: bool,
        carpeta: Option<PathBuf>,
    ) -> Self {
        Self::Programa {
            resultado: Box::new(Self::de_resultado(r, carpeta)),
            proyecto: DeProyecto {
                forja: p.forja.id().to_owned(),
                id: p.id.clone(),
                autor: p.autor.clone(),
                nombre: p.nombre.clone(),
                web: p.web.clone(),
                rama: p.rama.clone(),
            },
            que: que.into(),
            instalar,
        }
    }

    pub(crate) fn de_resultado(r: &Resultado, carpeta: Option<PathBuf>) -> Self {
        let hit = &r.hit;
        Self::Resultado {
            titulo: hit.title.clone(),
            fuente: hit.source.id().to_owned(),
            categoria: hit.category.id().to_owned(),
            infohash: hit.infohash.as_ref().map(InfoHash::to_hex),
            magnet: hit.magnet.clone(),
            torrent: hit.torrent_url.clone(),
            directa: hit.descarga_directa.clone(),
            pagina: hit.source_url.clone(),
            privado: hit.private,
            carpeta,
            autor: crate::procedencia::de(r).autor,
            licencia: crate::procedencia::de(r).licencia,
            huella: hit.procedencia.huella.clone(),
        }
    }
}

/// Apunta qué se pidió con el alta `clave`, para no perderla al cerrar.
pub(crate) fn recordar(s: &mut State, clave: &str, pedido: Pedido) {
    if let Some(alta) = s.altas.get_mut(clave) {
        alta.pedido = Some(pedido);
        guardar(s);
    }
}

/// Guarda las que siguen en marcha, con lo que llevan buscando. Las que fallaron y no siguen ya se han contado.
pub(crate) fn guardar(s: &State) {
    let Some(ruta) = s.entorno.junto_a_ajustes(ARCHIVO) else {
        return;
    };
    let pendientes: Vec<Value> = s
        .altas
        .values()
        .filter(|a| a.fallo.is_none() || a.sigue)
        .filter_map(|a| con_desde(a.pedido.as_ref()?, a.busca.0.cuando()))
        .collect();
    let ninguna = pendientes.is_empty();
    let mut lista = Value::Array(pendientes);
    undaload_engines::credenciales::limpiar(&mut lista);
    if let Ok(bytes) = serde_json::to_vec(&lista) {
        s.entorno.en_fila(move || {
            if ninguna && !ruta.exists() {
                return;
            }
            // Si no se puede, solo se pierde lo que esté entrando si la app se cierra ahora.
            let _ = guardado::guardar(&ruta, &bytes);
        });
    }
}

/// Con qué se apunta, dentro de cada pedido, desde cuándo se busca. Una versión que no lo conozca lo pasa por alto.
const DESDE: &str = "desde";

fn con_desde(pedido: &Pedido, desde: SystemTime) -> Option<Value> {
    let mut suyo = serde_json::to_value(pedido).ok()?;
    let segundos = desde.duration_since(UNIX_EPOCH).ok()?.as_secs();
    if let Some(Value::Object(dentro)) = suyo.as_object_mut().and_then(|o| o.values_mut().next()) {
        dentro.insert(DESDE.to_owned(), segundos.into());
    }
    Some(suyo)
}

/// Los guardados, cada uno con desde cuándo se buscaba, si consta.
fn leer_guardadas(bytes: &[u8]) -> Option<Vec<(Pedido, Option<SystemTime>)>> {
    let todas: Vec<Value> = serde_json::from_slice(bytes).ok()?;
    todas
        .into_iter()
        .map(|suyo| {
            let dentro = suyo.as_object().and_then(|o| o.values().next());
            let desde = dentro
                .and_then(|d| d.get(DESDE)?.as_u64())
                .and_then(|n| UNIX_EPOCH.checked_add(Duration::from_secs(n)))
                .filter(|d| *d <= SystemTime::now());
            Some((serde_json::from_value(suyo).ok()?, desde))
        })
        .collect()
}

/// Deja de buscar una de la que no aparecía nadie, y dice desde cuándo se buscaba. Con las demás no hace nada.
pub(crate) fn dejar_de_buscar(s: &State, clave: &str) -> Option<SystemTime> {
    let alta = s.altas.get(clave).filter(|a| a.sigue)?;
    alta.corte.0.notify_one();
    Some(alta.busca.0.cuando())
}

/// Quita de la lista una que falló, para pedirla de otra manera.
pub(crate) fn soltar(s: &mut State, clave: &str) {
    dejar_de_buscar(s, clave);
    s.altas.remove(clave);
}

/// Se lleva un rato buscando y no aparece nadie, o nadie contesta. Se dice una vez, y se sigue buscando.
pub(crate) fn sin_nadie(s: &mut State, clave: &str) {
    let reservada = crate::fuera::es_en_privado(s, clave);
    let Some(alta) = s.altas.get_mut(clave).filter(|a| a.fallo.is_none()) else {
        return;
    };
    let cuenta = alta.busca.0.cuenta();
    let dicho = salud::sin_nadie(&cuenta);
    (alta.fallo, alta.sigue) = (Some(dicho.clone()), true);
    // Al reabrir la app ya se sabía, y de un lote se cuenta el conjunto.
    let ya_se_sabia = cuenta.lleva > ACABA_DE_EMPEZAR;
    let callar = ya_se_sabia || alta.lote.is_some();
    let preguntar = crate::recuento::de_las_otras(&alta.otras);
    guardar(s);
    // El número de la lista no puede decir otra cosa.
    if cuenta.contestan > 0
        && let Some(id) = runtime::id_de_enlace(clave).or_else(|| Some(clave.to_owned()))
    {
        let ahora = Recuento {
            semillas: cuenta.semillas,
            otros: 0,
            cuando: crate::consultor::ahora(),
        };
        let contados = HashMap::from([(id.to_ascii_lowercase(), ahora)]);
        crate::recuento::poner(s, &HashSet::new(), &contados);
    }
    if !callar {
        let de = crate::errores::Sujeto::Alta(clave.to_owned());
        s.avisar(crate::state::Tono::Mal(de), dicho);
    }
    if reservada || preguntar.is_empty() {
        return;
    }
    let (buzon, motores, clave) = (s.entorno.buzon(), s.entorno.motores(), clave.to_owned());
    s.entorno.lanzar(async move {
        let contados = motores.contar_gente(&preguntar, |_| {}).await;
        buzon.enviar(runtime::Evento::OtrasContadas(clave, contados));
    });
}

/// Ya se sabe cuánta gente tienen las demás copias: se ofrece la mejor, y no se cambia sola.
pub(crate) fn otras_contadas(s: &mut State, clave: &str, contados: &HashMap<String, Recuento>) {
    if let Some(alta) = s.altas.get_mut(clave).filter(|a| a.sigue) {
        alta.otra = crate::recuento::la_mejor(&alta.otras, contados).map(Box::new);
    }
    crate::recuento::poner(s, &HashSet::new(), contados);
}

/// Baja la otra copia en el mismo sitio, y deja de buscar esta.
pub fn bajar_la_otra(s: &mut State, clave: &str) {
    let Some(alta) = s.altas.get(clave) else {
        return;
    };
    let (Some(otra), carpeta) = (alta.otra.clone(), alta.decidido.carpeta.clone()) else {
        return;
    };
    // Si no cabe se pregunta, y mientras tanto esta sigue.
    if let Some(libre) = crate::sitio::no_cabe(s, otra.hit.size, carpeta.as_deref()) {
        let titulo = crate::obra::de_resultado(&otra);
        let tamano = otra.hit.size.unwrap_or_default();
        return crate::sitio::preguntar(
            s,
            titulo,
            tamano,
            libre,
            crate::sitio::Pendiente::Resultado(otra),
        );
    }
    runtime::cancelar_alta(s, clave);
    runtime::pedir_resultado(s, &otra, carpeta);
}

/// Cómo va una que aún no ha entrado, para la lista: qué se está haciendo y, si se espera, cuándo se vuelve a mirar.
pub fn como_va(alta: &Alta) -> String {
    if alta.de_la_web {
        return t!("Preguntando al servidor").to_owned();
    }
    if !alta.sigue {
        return t!("Buscando quién lo comparte").to_owned();
    }
    let mira = t!("Sigue mirando sola");
    otra_vez(alta).map_or_else(|| mira.to_owned(), |cuando| format!("{mira} · {cuando}"))
}

/// Cuándo se vuelve a preguntar; nada si se está preguntando ahora.
fn otra_vez(alta: &Alta) -> Option<String> {
    Some(match alta.busca.0.cuenta().vuelve_en? {
        0..60 => t!("otra vez enseguida").to_owned(),
        falta => tf!("otra vez en {}", formato::duracion(falta)),
    })
}

/// Lo mismo donde solo cabe un renglón corto.
pub fn como_va_en_corto(alta: &Alta) -> String {
    match otra_vez(alta).filter(|_| alta.sigue) {
        Some(cuando) => formato::mayuscula(&cuando),
        None => como_va(alta),
    }
}

/// Por qué no ha entrado, para enseñarlo en su fila. De la que sigue buscando, solo qué pasa: que sigue lo dice
/// [`como_va`]. `corto`: donde la fila es estrecha.
pub fn por_que_no_entra(alta: &Alta, corto: bool) -> Option<String> {
    let fallo = alta.fallo.as_ref()?;
    if !alta.sigue {
        return Some(fallo.clone());
    }
    let c = alta.busca.0.cuenta();
    Some(if c.hay_alguien() {
        match c.gente {
            0 => t!("Hay gente, pero aún no contesta").to_owned(),
            1 => t!("Hay una persona, pero aún no contesta").to_owned(),
            n if corto => tf!("Hay {n}, pero no contestan"),
            n => tf!("Hay {n} personas, pero aún no contestan"),
        }
    } else {
        t!("Todavía nadie lo comparte").to_owned()
    })
}

/// A quién se ha preguntado, qué han contestado y cuánto lleva: para quien quiere saber más. Nada si no se busca a nadie.
pub fn con_detalle(alta: &Alta) -> Option<String> {
    if alta.de_la_web || !alta.busca.0.buscando() {
        return None;
    }
    let c = alta.busca.0.cuenta();
    let sabe = que_se_sabe(&c);
    Some(if c.lleva >= 60 {
        format!("{sabe} · {}", tf!("lleva {}", formato::duracion(c.lleva)))
    } else {
        sabe
    })
}

fn que_se_sabe(c: &Cuenta) -> String {
    match c {
        c if c.gente > 0 && c.hay_alguien() && c.no_contesta >= c.gente => match c.gente {
            1 => t!("Hay una persona, y no contesta").to_owned(),
            n => tf!("Hay {n} personas, y ninguna contesta"),
        },
        c if c.gente > 0 && c.hay_alguien() => match c.gente {
            1 => t!("Hay una persona; preguntándole qué trae").to_owned(),
            n => tf!("Hay {n} personas; preguntándoles qué trae"),
        },
        c if c.rastreadores == 0 => {
            t!("No trae rastreadores: se busca en la red de torrents").to_owned()
        }
        c if c.contestan == 0 => match c.rastreadores {
            1 => t!("Preguntando a un rastreador").to_owned(),
            n => tf!("Preguntando a {n} rastreadores"),
        },
        c if c.conocen > 0 => tf!(
            "Contestan {} de {} rastreadores, y {} conocen a alguien",
            c.contestan,
            c.rastreadores,
            c.conocen
        ),
        c => tf!(
            "Contestan {} de {} rastreadores, y no conocen a nadie",
            c.contestan,
            c.rastreadores
        ),
    }
}

/// Vuelve a pedir lo que se quedó a medias al cerrar, sin cambiar de pantalla ni hacer ruido.
pub(crate) fn reanudar(s: &mut State) {
    let Some(ruta) = s.entorno.junto_a_ajustes(ARCHIVO) else {
        return;
    };
    undaload_engines::credenciales::purgar(&ruta);
    let pendientes = guardado::leer(&ruta, leer_guardadas).unwrap_or_default();
    s.reanudando = true;
    for (pedido, desde) in pendientes {
        s.buscada_desde = desde;
        volver_a_pedir(s, pedido, None);
    }
    s.buscada_desde = None;
    s.reanudando = false;
    // Lo que ya había entrado no se vuelve a mirar.
    guardar(s);
}

/// Pide otra vez lo mismo, si no ha entrado ya.
fn volver_a_pedir(s: &mut State, pedido: Pedido, lote: Option<u64>) {
    match pedido {
        Pedido::Enlace {
            texto,
            carpeta,
            calidad,
            modo,
        } => {
            let Some(enlace) = Enlace::leer(&texto) else {
                return;
            };
            let calidad = calidad
                .and_then(|c| Calidad::desde_clave(&c))
                .unwrap_or_default();
            if !tiene(s, enlace.identificadores(calidad).into_iter().next()) {
                let pedida = Pedida {
                    enlace,
                    carpeta,
                    calidad,
                    modo,
                    regla_compartir: None,
                };
                runtime::pedir_enlace(s, pedida, lote);
            }
        }
        Pedido::Video { .. } => {
            let Some(video) = crate::paginas::Video::de_pedido(pedido) else {
                return;
            };
            if !tiene(s, Some(video.id())) {
                crate::paginas::dar_de_alta_video(s, video, lote, false);
            }
        }
        Pedido::Resultado { .. } => {
            let Some((resultado, carpeta)) = resultado_de(pedido) else {
                return;
            };
            if !tiene(s, runtime::previsto(&resultado)) {
                runtime::pedir_resultado(s, &resultado, carpeta);
            }
        }
        // Aunque ya hubiera entrado: si se cerró antes de apuntar que era para instalar, se apunta.
        Pedido::Programa {
            resultado,
            proyecto,
            que,
            instalar,
        } => {
            let (Some((mut resultado, carpeta)), Some(proyecto)) =
                (resultado_de(*resultado), proyecto.proyecto())
            else {
                return;
            };
            resultado.proyecto = Some(proyecto);
            programas::pedir(s, &resultado, que.into(), instalar, carpeta);
        }
    }
}

/// ¿Se puede volver a pedir esta sin más?
pub fn se_reintenta(alta: &Alta) -> bool {
    let puede_volver = |f: &String| !undaload_engines::video::ya_no_esta(f);
    alta.fallo.as_ref().is_some_and(puede_volver) && alta.pedido.is_some()
}

/// Lo que arregla una que ha fallado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Salida {
    HacerSitio,
    /// Otra copia de lo mismo, con esta gente comprobada.
    OtraCopia(u64),
    /// Con lo que se busca otra copia.
    BuscarOtra(String),
    Reintentar,
    /// No cifra: que siga si la persona dice que sí.
    SinCifrar,
    /// No cifra y está puesta la búsqueda privada: que vaya por su conexión si la persona dice que sí.
    PorLaNormal,
    /// Ese enlace, para corregirlo o ver qué lleva: igual no iba a entrar.
    Enlace(&'static str, String),
    /// No hay con qué volver a pedirla ni qué buscar.
    Descartar,
}

impl Salida {
    pub fn nombre(&self) -> &'static str {
        match self {
            Self::HacerSitio => t!("Hacer sitio"),
            Self::OtraCopia(_) => t!("Descargar otra"),
            Self::BuscarOtra(_) => t!("Buscar otra"),
            Self::Reintentar => t!("Reintentar"),
            Self::SinCifrar => t!("Seguir sin cifrar"),
            Self::PorLaNormal => t!("Descargar por mi conexión"),
            Self::Enlace(nombre, _) => nombre,
            Self::Descartar => t!("Descartar"),
        }
    }
}

/// El botón que toca con una que ha fallado. Nada si no ha fallado.
pub fn salida(alta: &Alta) -> Option<Salida> {
    let fallo = alta.fallo.as_deref()?;
    let causa = CausaFallo::clasificar_texto(fallo, None);
    if fallo == *crate::paginas::NO_CIFRA_POR_TOR && alta.pedido.is_some() {
        return Some(Salida::PorLaNormal);
    }
    if let Some(Pedido::Enlace { texto, .. }) = &alta.pedido {
        if [
            *crate::paginas::NO_CIFRA,
            *crate::paginas::NO_CIFRA_LA_CLAVE,
        ]
        .contains(&fallo)
        {
            return Some(Salida::SinCifrar);
        }
        let nombre = if fallo == *crate::paginas::ES_UNA_PAGINA {
            Some(t!("Ver qué lleva"))
        } else {
            fallo
                .starts_with("Esa dirección no existe")
                .then_some(t!("Corregir el enlace"))
        };
        if let Some(nombre) = nombre {
            return Some(Salida::Enlace(nombre, texto.clone()));
        }
    }
    if let Some(r) = &alta.otra {
        return Some(Salida::OtraCopia(r.hit.seeders.unwrap_or_default()));
    }
    let otra = || alta.consulta.clone().map(Salida::BuscarOtra);
    let igual = || se_reintenta(alta).then_some(Salida::Reintentar);
    Some(match causa {
        CausaFallo::DiscoLleno => Salida::HacerSitio,
        // Otra vez la misma tampoco la tendría nadie.
        CausaFallo::AtascadoMetadatos | CausaFallo::AtascadoUltimoTrozo => {
            otra().or_else(igual).unwrap_or(Salida::Descartar)
        }
        _ => igual().or_else(otra).unwrap_or(Salida::Descartar),
    })
}

/// Un fallo de cada clase con el botón que le sale, para la tabla de los fallos.
#[cfg(test)]
pub(crate) fn salidas_de_muestra() -> Vec<(String, &'static str)> {
    let pedido = Pedido::Enlace {
        texto: "https://ejemplo.org/a".to_owned(),
        carpeta: None,
        calidad: None,
        modo: Modo::default(),
    };
    [
        crate::sitio::frase(9_000_000_000, 1_000_000_000),
        CausaFallo::AtascadoMetadatos.mensaje_usuario(None),
        "El servidor tarda demasiado en contestar".to_owned(),
        "Esa dirección no existe (error 404)".to_owned(),
        "Tu regla lo lleva al disco «Cine», que no está conectado. Conéctalo y reinténtalo"
            .to_owned(),
        (*crate::paginas::ES_UNA_PAGINA).to_owned(),
        (*crate::paginas::NO_CIFRA).to_owned(),
    ]
    .into_iter()
    .map(|fallo| {
        let alta = Alta {
            fallo: Some(fallo.clone()),
            consulta: Some("Metropolis 1927".to_owned()),
            pedido: Some(pedido.clone()),
            ..Alta::default()
        };
        (fallo, salida(&alta).map_or("", |s| s.nombre()))
    })
    .collect()
}

/// Vuelve a pedir una que falló.
pub fn reintentar(s: &mut State, clave: &str) {
    reintentar_estas(s, vec![clave.to_owned()]);
}

/// Vuelve a pedir una que no cifra: la persona ha dicho que sí.
pub fn seguir_sin_cifrar(s: &mut State, clave: &str) {
    if let Some(Pedido::Enlace { modo, .. }) =
        s.altas.get_mut(clave).and_then(|a| a.pedido.as_mut())
    {
        modo.en_claro = true;
        reintentar(s, clave);
    }
}

/// Que esa vaya por la conexión de la persona, y con ella todas las que esperan lo mismo del mismo servidor.
pub fn seguir_por_la_normal(s: &mut State, clave: &str) {
    let de = |a: &Alta| match a.pedido.as_ref()? {
        Pedido::Enlace { texto, .. } => Some(texto.clone()),
        Pedido::Resultado { .. } => {
            let (r, _) = resultado_de(a.pedido.clone()?)?;
            r.hit.descarga_directa
        }
        _ => None,
    };
    let Some(url) = s.altas.get(clave).and_then(de) else {
        return;
    };
    por_la_normal::aceptar(s, &url);
    let suyas: Vec<(String, String)> = s
        .altas
        .iter()
        .filter(|(_, a)| salida(a) == Some(Salida::PorLaNormal))
        .filter_map(|(c, a)| Some((c.clone(), de(a)?)))
        .filter(|(_, url)| por_la_normal::aceptado(s, url))
        .collect();
    for (c, url) in &suyas {
        let suyo = por_la_normal::modo_para(s, url, true);
        if let Some(Pedido::Enlace { modo, .. }) =
            s.altas.get_mut(c).and_then(|a| a.pedido.as_mut())
        {
            (modo.en_claro, modo.por_tor, modo.por_la_normal) =
                (suyo.en_claro, suyo.por_tor, suyo.por_la_normal);
        }
    }
    reintentar_estas(s, suyas.into_iter().map(|(c, _)| c).collect());
}

/// Vuelve a pedir todo lo que falló, y solo eso.
pub fn reintentar_todas(s: &mut State) {
    let claves = s
        .altas
        .iter()
        .filter(|(_, a)| se_reintenta(a))
        .map(|(clave, _)| clave.clone())
        .collect();
    reintentar_estas(s, claves);
}

fn reintentar_estas(s: &mut State, claves: Vec<String>) {
    let lote = (claves.len() > 1).then(|| crate::lote::abrir(s, claves.len()));
    for clave in claves {
        let Some(pedido) = s.altas.get_mut(&clave).and_then(|a| {
            a.fallo.as_ref()?;
            a.pedido.take()
        }) else {
            continue;
        };
        // Con `sigue`, la que ya buscaba se corta y esta sigue contando desde entonces.
        s.buscada_desde = dejar_de_buscar(s, &clave);
        s.altas.remove(&clave);
        volver_a_pedir(s, pedido, lote);
    }
    s.buscada_desde = None;
    guardar(s);
}

/// ¿Le dio tiempo a entrar antes de cerrar?
fn tiene(s: &State, id: Option<String>) -> bool {
    let motores = s.entorno.motores();
    id.is_some_and(|id| matches!(motores.store().obtener(&id), Ok(Some(_))))
}

pub(crate) fn resultado_de(pedido: Pedido) -> Option<(Resultado, Option<PathBuf>)> {
    let Pedido::Resultado {
        titulo,
        fuente,
        categoria,
        infohash,
        magnet,
        torrent,
        directa,
        pagina,
        privado,
        carpeta,
        autor,
        licencia,
        huella,
    } = pedido
    else {
        return None;
    };
    let source = self::fuente(&fuente)?;
    let category = Category::ALL.into_iter().find(|c| c.id() == categoria)?;
    let ficha = obra::leer(&titulo, category);
    let hit = SearchHit {
        title: titulo,
        source,
        category,
        category_code: None,
        infohash: infohash.as_deref().and_then(InfoHash::from_hex),
        magnet,
        torrent_url: torrent,
        descarga_directa: directa,
        idioma: undaload_sources::idioma::Idioma::NoDice,
        trackers: vec![],
        size: None,
        seeders: None,
        leechers: None,
        file_count: None,
        grabs: None,
        added: None,
        imdb_id: None,
        sha256s: vec![],
        quality: None,
        source_url: pagina,
        private: privado,
        trusted: None,
        tambien_en: vec![],
        video: None,
        procedencia: Procedencia {
            autor,
            licencia,
            huella,
            ..Procedencia::default()
        },
    };
    let resultado = Resultado {
        hit,
        score: 0.0,
        archivos: vec![],
        proyecto: None,
        juego: None,
        ficha,
        otros_nombres: vec![],
        aviso: None,
        gente: crate::recuento::Cuenta::default(),
    };
    Some((resultado, carpeta))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::Entorno;
    use crate::state::Pantalla;
    use std::path::Path;
    use std::time::Duration;

    const ID: &str = "0123456789abcdef0123456789abcdef01234567";

    fn abrir(base: &Path) -> State {
        let mut s = State {
            entorno: Entorno::en(&base.join("datos"), &base.join("bajadas")).expect("entorno"),
            ..State::default()
        };
        reanudar(&mut s);
        s
    }

    fn cerrar(mut s: State) {
        crate::salir::soltar_lo_pendiente(&mut s);
        s.entorno.cierre()();
    }

    /// Lo que espera a entrar se guarda sin su contraseña, y lo que dejó otra versión se limpia al abrir.
    #[test]
    fn lo_que_espera_no_guarda_la_contrasena_del_enlace() {
        let base =
            std::env::temp_dir().join(format!("undaload-altas-clave-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let mut s = abrir(&base);
        let ruta = s.entorno.junto_a_ajustes(ARCHIVO).expect("ruta");
        let pedido = Pedido::Enlace {
            texto: "ftp://ana:secreto@127.0.0.1:9/a.zip".into(),
            carpeta: None,
            calidad: None,
            modo: Modo::default(),
        };
        let alta = Alta {
            pedido: Some(pedido.clone()),
            ..Alta::default()
        };
        s.altas.insert("a".into(), alta);
        guardar(&s);
        s.entorno.fin_de_la_fila().recv().expect("escrito");
        let limpio = |que: &str| {
            let hay = std::fs::read_to_string(&ruta).expect(que);
            assert!(
                hay.contains("127.0.0.1:9/a.zip") && !hay.contains("secreto"),
                "{que}: {hay}"
            );
        };
        limpio("al guardar");
        cerrar(s);
        std::fs::write(&ruta, serde_json::to_vec(&[pedido]).expect("json")).expect("como antes");
        undaload_engines::credenciales::purgar(&ruta);
        limpio("lo de antes");
        let _ = std::fs::remove_dir_all(base);
    }

    /// Una que no cifra se queda parada, diciéndolo, hasta que la persona dice que siga.
    #[test]
    fn una_que_no_cifra_espera_a_que_se_diga_que_si() {
        let base =
            std::env::temp_dir().join(format!("undaload-altas-claro-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let mut s = abrir(&base);
        let url = "http://127.0.0.1:9/a.zip";
        let enlace = Enlace::leer(url).expect("enlace");
        runtime::pedir_enlace(&mut s, Pedida::simple(enlace, None), None);
        let limite = std::time::Instant::now() + Duration::from_secs(20);
        while s.altas.get(url).is_some_and(|a| a.fallo.is_none()) {
            assert!(std::time::Instant::now() < limite, "no contesta");
            std::thread::sleep(Duration::from_millis(5));
            runtime::poll(&mut s, 0.0, &mut rune::Tx::default());
        }
        assert_eq!(salida(&s.altas[url]), Some(Salida::SinCifrar));
        seguir_sin_cifrar(&mut s, url);
        let otra_vez = &s.altas[url];
        assert!(otra_vez.fallo.is_none());
        let aceptada = |p: &Pedido| matches!(p, Pedido::Enlace { modo, .. } if modo.en_claro);
        assert!(otra_vez.pedido.as_ref().is_some_and(aceptada));
        cerrar(s);
        let _ = std::fs::remove_dir_all(base);
    }

    /// La que lleva horas sin que nadie la comparta también se guarda, con lo que lleva, y lo que dejó otra versión se lee.
    #[test]
    fn la_que_no_aparece_se_sigue_buscando_al_volver_a_abrir() {
        let base =
            std::env::temp_dir().join(format!("undaload-altas-sigue-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let mut s = abrir(&base);
        let ruta = s.entorno.junto_a_ajustes(ARCHIVO).expect("ruta");
        let antes = Pedido::Enlace {
            texto: format!("magnet:?xt=urn:btih:{ID}&dn=Sintel"),
            carpeta: None,
            calidad: None,
            modo: Modo::default(),
        };
        std::fs::create_dir_all(ruta.parent().expect("carpeta")).expect("carpeta");
        std::fs::write(&ruta, serde_json::to_vec(&[antes]).expect("json")).expect("como antes");
        reanudar(&mut s);
        let clave = s.altas.keys().next().expect("se pide").clone();
        let hace_dos_horas = SystemTime::now() - Duration::from_secs(7200);
        if let Some(alta) = s.altas.get_mut(&clave) {
            alta.busca.0 =
                std::sync::Arc::new(undaload_engines::busca::Busqueda::desde(hace_dos_horas));
        }
        sin_nadie(&mut s, &clave);
        assert!(s.altas[&clave].sigue && s.aviso.is_none());
        cerrar(s);

        let mut s = abrir(&base);
        let alta = &s.altas[&clave];
        assert!(alta.fallo.is_none() && !alta.sigue, "se busca de nuevo");
        assert!((7200..7260).contains(&alta.busca.0.cuenta().lleva));
        // Reintentar no la busca dos veces ni pierde la cuenta.
        sin_nadie(&mut s, &clave);
        reintentar(&mut s, &clave);
        assert_eq!(s.altas.len(), 1);
        assert!((7200..7260).contains(&s.altas[&clave].busca.0.cuenta().lleva));
        runtime::cancelar_alta(&mut s, &clave);
        cerrar(s);
        assert!(abrir(&base).altas.is_empty(), "cancelada no vuelve");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Se cierra la app mientras la web dice qué versión hay: al volver se baja y se sigue queriendo instalar.
    #[test]
    fn un_programa_que_se_iba_a_instalar_tampoco_se_pierde_al_cerrar() {
        let base = std::env::temp_dir().join(format!("undaload-altas-prog-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let mut s = abrir(&base);
        let mut muestra = State::default();
        let (_, preparar) = crate::escenas::ESCENAS
            .iter()
            .find(|(n, _)| *n == "programa")
            .expect("escena");
        preparar(&mut muestra);
        let mut r = muestra.abierto.expect("programa");
        // A esta no se le puede preguntar: sin salir a Internet, el motor no llega a saber de ella.
        let proyecto = r.proyecto.as_mut().expect("proyecto");
        proyecto.forja = SourceKind::Ed2k;
        let otra = base.join("otra carpeta");
        assert!(programas::pedir(
            &mut s,
            &r,
            Que::ParaMac,
            true,
            Some(otra.clone())
        ));
        let clave = r.clave();
        let antes = s.altas[&clave].clone();
        assert!(matches!(
            &antes.pedido,
            Some(Pedido::Programa { instalar: true, .. })
        ));
        cerrar(s);

        let mut s = abrir(&base);
        assert_eq!(s.pantalla, Pantalla::default(), "no se cambia de sitio");
        assert_eq!(s.altas[&clave].pedido, antes.pedido);
        assert_eq!(s.altas[&clave].titulo, antes.titulo);

        // Entra, y al acabar se propone instalarla aunque se cierre otra vez.
        for evento in [
            runtime::Evento::ProyectoBajado {
                clave: clave.clone(),
                del_proyecto: clave.clone(),
                id: "directa:1".into(),
                instalar: true,
            },
            runtime::Evento::Alta {
                clave,
                resultado: Ok("directa:1".into()),
            },
        ] {
            runtime::aplicar(&mut s, evento);
        }
        assert!(s.altas.is_empty() && s.por_instalar.contains("directa:1"));
        cerrar(s);
        let ajustes = base.join("datos/ajustes.json");
        let guardadas = crate::preferencias::Preferencias::guardadas(&ajustes).expect("ajustes");
        assert!(guardadas.por_instalar.contains("directa:1"));
        let s = abrir(&base);
        assert!(s.altas.is_empty(), "no se pide otra vez");
        cerrar(s);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Una lista de vídeos que entra a medias ya se ha contado: no se vuelve a pedir entera al abrir.
    #[test]
    fn una_lista_que_entro_a_medias_no_se_pide_otra_vez() {
        let base =
            std::env::temp_dir().join(format!("undaload-altas-lista-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let mut s = abrir(&base);
        let url = "https://videos.example/lista";
        s.altas.insert(url.into(), crate::state::Alta::default());
        let texto = url.to_owned();
        let carpeta = None;
        let calidad = None;
        recordar(
            &mut s,
            url,
            Pedido::Enlace {
                texto,
                carpeta,
                calidad,
                modo: Modo::default(),
            },
        );
        // Se escribe por detrás.
        let guardadas = |s: &State| {
            s.entorno.fin_de_la_fila().recv().expect("escrito");
            let ruta = base.join("datos").join(ARCHIVO);
            guardado::leer(&ruta, |b| serde_json::from_slice::<Vec<Pedido>>(b).ok())
        };
        assert_eq!(guardadas(&s).map(|g| g.len()), Some(1));
        let faltan = crate::paginas::Faltan {
            de: 2,
            cuales: vec![("https://a.example".into(), "Dos".into(), "privado".into())],
        };
        runtime::aplicar(&mut s, runtime::Evento::Faltan(url.into(), faltan));
        assert_eq!(guardadas(&s).map(|g| g.len()), Some(0));
        cerrar(s);
        let _ = std::fs::remove_dir_all(&base);
    }
}
