//! Una tarea a medias, en el disco: para seguirla aunque se cierre la app. Un archivo por tarea, junto a las
//! conversaciones, que se borra al terminarla o al borrar su conversación. En privado no se escribe nada.
//!
//! No se guarda ningún permiso. La marca de haber leído algo de otros, sí.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use undaload_brain::agente::Tarea;
use undaload_engines::fallos::HaFallado as _;
use undaload_engines::guardado;

use super::{Asas, DePaso, Estado, Paso, Trabajo, trabajo};
use crate::consultor::ahora;
use crate::icons;
use crate::runtime::Evento;
use crate::state::{Rol, State};

const CARPETA: &str = "conversaciones/tareas";
const VERSION: u32 = 1;
/// Lo más que ocupa una. Mayor no la ha escrito la app.
const MAXIMO: u64 = 8 << 20;

#[derive(Serialize)]
struct Escrita<'a> {
    version: u32,
    tarea: &'a Tarea,
    asas: &'a Asas,
    hechos: Vec<&'a str>,
}

#[derive(Debug, Deserialize)]
struct Guardada {
    version: u32,
    tarea: Tarea,
    asas: Asas,
    #[serde(default)]
    hechos: Vec<String>,
    /// En el disco no lleva ninguna clave.
    #[serde(skip)]
    limpia: bool,
}

/// Una que se ha leído del disco, con el nombre con el que se pidió.
#[derive(Debug)]
pub struct Leida {
    archivo: String,
    guardada: Box<Guardada>,
}

/// Solo cifras y guiones: un nombre suyo no puede llevar a otra carpeta.
fn vale(nombre: &str) -> bool {
    !nombre.is_empty()
        && nombre.len() <= 40
        && nombre.bytes().all(|b| b.is_ascii_digit() || b == b'-')
}

fn ruta(s: &State, nombre: &str) -> Option<PathBuf> {
    let carpeta = s.entorno.junto_a_ajustes(CARPETA)?;
    vale(nombre).then(|| carpeta.join(format!("{nombre}.json")))
}

/// Escribe cómo va. En fila con lo demás: una escritura atrasada no puede resucitar una borrada.
pub(super) fn escribir(s: &mut State, id: u64) {
    if s.preferencias.privada || s.conversaciones.privada() {
        return;
    }
    let Some(t) = s.agente.trabajos.iter().find(|t| t.id == id) else {
        return;
    };
    let (Some(archivo), Some(tarea)) = (&t.archivo, &t.tarea) else {
        return;
    };
    let hechos = t
        .pasos
        .iter()
        .filter(|p| p.marcha == DePaso::Hecho && !p.mira)
        .map(|p| p.que.as_str())
        .collect();
    let bytes = serde_json::to_vec(&Escrita {
        version: VERSION,
        tarea,
        asas: &t.asas,
        hechos,
    });
    let (Ok(bytes), Some(ruta)) = (bytes, ruta(s, archivo)) else {
        return;
    };
    s.entorno.en_fila(move || {
        if let Some(carpeta) = ruta.parent() {
            std::fs::create_dir_all(carpeta).ha_fallado("asistente");
        }
        if let Err(e) = guardado::guardar(&ruta, &bytes) {
            undaload_sistema::diario::anotar("asistente", undaload_engines::fallos::en_frase(e));
        }
    });
}

pub(super) fn borrar(s: &State, nombre: &str) {
    if let Some(ruta) = ruta(s, nombre) {
        s.entorno.en_fila(move || {
            quitar(&ruta);
        });
    }
}

/// Al borrar una conversación, también lo que se quedó a medias en ella. `conversacion` es su archivo.
pub fn tirar_las_de(conversacion: &Path) {
    #[derive(Deserialize)]
    struct Suya {
        #[serde(default)]
        mensajes: Vec<Dicho>,
    }
    #[derive(Deserialize)]
    struct Dicho {
        #[serde(default)]
        tarea: Option<String>,
    }
    let Some(carpeta) = conversacion.parent().map(|c| c.join("tareas")) else {
        return;
    };
    let suya: Option<Suya> = std::fs::read(conversacion)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok());
    for nombre in suya
        .into_iter()
        .flat_map(|s| s.mensajes)
        .filter_map(|m| m.tarea)
    {
        if vale(&nombre) {
            quitar(&carpeta.join(format!("{nombre}.json")));
        }
    }
}

/// Puede no haber nada guardado de esa tarea, y entonces no hay nada que quitar.
fn quitar(ruta: &Path) {
    if ruta.exists() {
        std::fs::remove_file(ruta).ha_fallado("asistente");
    }
}

fn leer(ruta: &Path) -> Option<Guardada> {
    let datos = ruta.symlink_metadata().ok()?;
    if !datos.is_file() || datos.len() > MAXIMO {
        return None;
    }
    let mut leida: Guardada = serde_json::from_slice(&std::fs::read(ruta).ok()?).ok()?;
    // Al seguirla le llegaría al modelo.
    leida.limpia = !leida.tarea.tapar_claves();
    (leida.version == VERSION).then_some(leida)
}

/// Reescribe las que se guardaron con alguna clave, que era antes de quitarlas al escribirlas.
pub(crate) fn limpiar(carpeta: &Path) {
    for entrada in std::fs::read_dir(carpeta).into_iter().flatten().flatten() {
        let ruta = entrada.path();
        let suya = ruta.extension().is_some_and(|e| e == "json")
            && ruta.file_stem().and_then(|n| n.to_str()).is_some_and(vale);
        let Some(g) = suya.then(|| leer(&ruta)).flatten().filter(|g| !g.limpia) else {
            continue;
        };
        let bytes = serde_json::to_vec(&Escrita {
            version: g.version,
            tarea: &g.tarea,
            asas: &g.asas,
            hechos: g.hechos.iter().map(String::as_str).collect(),
        });
        if let Ok(bytes) = bytes
            && let Err(e) = guardado::guardar(&ruta, &bytes)
        {
            undaload_sistema::diario::anotar("asistente", undaload_engines::fallos::en_frase(e));
        }
    }
}

/// Busca en el disco la que se quedó a medias en la conversación que se acaba de abrir: solo la última.
pub(super) fn traer(s: &mut State) {
    let nombre = s
        .mensajes
        .iter()
        .rfind(|m| m.rol == Rol::Asistente)
        .and_then(|m| m.tarea.clone());
    let Some((nombre, ruta)) = nombre.and_then(|n| ruta(s, &n).map(|r| (n, r))) else {
        return;
    };
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        let leida = tokio::task::spawn_blocking(move || leer(&ruta)).await;
        if let Ok(Some(guardada)) = leida {
            buzon.enviar(Evento::TareaGuardada(Leida {
                archivo: nombre,
                guardada: Box::new(guardada),
            }));
        }
    });
}

pub(super) fn recibir(s: &mut State, leida: Leida) {
    let Some(i) = s
        .mensajes
        .iter()
        .rposition(|m| m.tarea.as_ref() == Some(&leida.archivo) && m.agente.is_none())
    else {
        return;
    };
    let Guardada {
        tarea,
        asas,
        hechos,
        ..
    } = *leida.guardada;
    s.agente.ultimo += 1;
    let id = s.agente.ultimo;
    s.agente.trabajos.push(Trabajo {
        repetidas: tarea.con_repetidas,
        solo_vistas: undaload_brain::camino::solo_las_vistas(&tarea.peticion),
        topes: tarea.topes(),
        empezada: ahora(),
        halladas: Vec::new(),
        insiste: 0,
        bajadas: Vec::new(),
        del_mac: None,
        por_dentro: None,
        id,
        estado: Estado::Cortada(t!("Se quedó a medias al cerrar Undaload").to_owned()),
        pasos: hechos
            .into_iter()
            .map(|que| Paso {
                marcha: DePaso::Hecho,
                ..Paso::nuevo(&icons::HECHO, que, false)
            })
            .collect(),
        permiso: None,
        opciones: Vec::new(),
        citas: Vec::new(),
        hace_sitio: false,
        ocupado: false,
        desplegada: false,
        asas,
        // Lo que se dejó encargado con palabras era para entonces.
        encargado: None,
        con_recibo: tarea.encargada,
        tarea: Some(Box::new(tarea)),
        esperas: Vec::new(),
        hilo: None,
        abiertos: super::mcp::Abiertos::default(),
        ojos: super::ojos::Abiertos::default(),
        archivo: Some(leida.archivo),
        desde_movil: false,
    });
    if let Some(m) = s.mensajes.get_mut(i) {
        m.agente = Some(id);
    }
    s.mensajes.tocar(i);
    debug_assert!(trabajo(s, id).is_some());
}
