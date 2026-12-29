//! Lo de la Biblioteca en Spotlight, con su portada. El índice es de la app y no sale del Mac.
//!
//! Se guarda qué se ha puesto y cómo era: así solo se toca lo que cambia, y lo que se borra se quita aunque la
//! app se cerrara a la mitad. Si ese apunte falta o es viejo, se vacía el índice y se hace de nuevo.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rune::SpotlightItem;
use serde::{Deserialize, Serialize};
use undaload_engines::guardado;
use undaload_engines::hash::sha256_bytes;
use undaload_engines::taller::Lanzador;

use super::{Noticia, detalle_de, se_puede_ensenar, titulo_de};
use crate::biblioteca::{self, Clase, Ficha, miniaturas};
use crate::caratulas;
use crate::state::State;

const DOMINIO: &str = "biblioteca";
/// Si cambia lo que se pone de cada cosa, se vuelve a hacer entero.
const VERSION: u32 = 1;
/// De tanto en tanto se rehace, por si macOS ha perdido algo.
const CADUCA: u64 = 14 * 86_400;
const TANDA: usize = 200;
/// Las portadas que se preparan en cada vuelta: abrir un cómic cuesta, y no corre prisa.
const PORTADAS: usize = 12;
/// Lado mayor de una portada, en píxeles.
const LADO: u32 = 256;
/// Aunque la Biblioteca no cambie, puede haber llegado una carátula o acabado un análisis.
const RONDA: Duration = Duration::from_secs(90);
/// Con portadas por hacer se sigue antes.
pub(super) const SEGUIDO: Duration = Duration::from_secs(8);

/// El índice del sistema.
pub(super) trait Indice: Send + Sync {
    fn poner(&self, cosas: &[SpotlightItem]) -> Result<(), String>;
    fn quitar(&self, ids: &[String]) -> Result<(), String>;
    fn vaciar(&self) -> Result<(), String>;
}

struct DeMacos;

impl Indice for DeMacos {
    fn poner(&self, cosas: &[SpotlightItem]) -> Result<(), String> {
        rune::spotlight_index(cosas).map_err(|e| e.to_string())
    }

    fn quitar(&self, ids: &[String]) -> Result<(), String> {
        rune::spotlight_delete(ids).map_err(|e| e.to_string())
    }

    fn vaciar(&self) -> Result<(), String> {
        rune::spotlight_delete_domain(DOMINIO).map_err(|e| e.to_string())
    }
}

/// Lo que se ha hecho en una vuelta.
#[derive(Debug, Default)]
pub struct Hecho {
    /// Qué portadas hay.
    portadas: HashSet<i64>,
    /// Quedan portadas por hacer.
    pub(super) faltan: bool,
}

/// Si está encendido y si va lo de adultos.
type Puesto = (bool, bool);

#[derive(Default)]
pub struct Spotlight {
    /// En marcha solo en la app de verdad, dentro de su paquete.
    pub(super) indice: Option<Arc<dyn Indice>>,
    /// Lo que había en la Biblioteca la última vez, y cómo estaba puesto.
    visto: Option<(Arc<Vec<Arc<Ficha>>>, Puesto)>,
    cuando: Option<Instant>,
    trabajando: bool,
    hecho: Hecho,
}

impl Spotlight {
    /// El archivo de la portada de algo, si está hecha.
    pub(super) fn portada(&self, id: i64) -> Option<String> {
        self.hecho
            .portadas
            .contains(&id)
            .then(|| format!("{id}.jpg"))
    }

    pub(super) fn acabar(&mut self, hecho: Hecho) {
        self.trabajando = false;
        self.hecho = hecho;
    }
}

/// Lo que se apunta de lo que ya está puesto.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
struct Apunte {
    version: u32,
    desde: u64,
    puestas: BTreeMap<i64, String>,
}

/// De dónde puede salir una portada.
#[derive(Clone, Debug)]
enum Origen {
    /// La carátula que ya tiene la app, por su clave.
    Caratula(PathBuf),
    /// La primera página o la propia foto.
    Archivo(PathBuf),
    Ninguno,
}

/// Una cosa que puede salir.
#[derive(Clone, Debug)]
pub(super) struct Cosa {
    id: i64,
    titulo: String,
    detalle: String,
    claves: Vec<String>,
    tipo: &'static str,
    origen: Origen,
}

/// Quita de Spotlight todo lo de la app: se va de este Mac.
pub(crate) fn vaciar(s: &mut State) {
    let suyo = &mut s.fuera.spotlight;
    suyo.trabajando = true;
    if let Some(indice) = suyo.indice.take()
        && let Err(e) = indice.vaciar()
    {
        undaload_sistema::diario::anotar("spotlight", e);
    }
}

pub(super) fn identificador(id: i64) -> String {
    format!("{DOMINIO}:{id}")
}

pub(super) fn numero(identificador: &str) -> Option<i64> {
    identificador
        .strip_prefix(DOMINIO)?
        .strip_prefix(':')?
        .parse()
        .ok()
}

fn tipo(clase: Clase) -> &'static str {
    match clase {
        Clase::Peliculas | Clase::Series | Clase::Videos => "public.movie",
        Clase::Musica => "public.audio",
        Clase::Imagenes => "public.image",
        Clase::Programas | Clase::Juegos => "public.executable",
        _ => "public.content",
    }
}

fn cosa(f: &Ficha, caratulas: Option<&Path>) -> Cosa {
    let origen = match f.l.clase {
        // Se puede encender que se nombre, no que se vea.
        _ if f.adulta => Origen::Ninguno,
        Clase::Peliculas | Clase::Series | Clase::Videos => caratulas
            .map(|c| caratulas::archivo(c, &caratulas::de_la_ficha(f).0))
            .map_or(Origen::Ninguno, Origen::Caratula),
        _ if miniaturas::tiene(f) && !f.e.en_nube => Origen::Archivo(f.e.ruta.clone()),
        _ => Origen::Ninguno,
    };
    let grupo = f.l.grupo.iter().map(|g| g.titulo.clone());
    Cosa {
        id: f.e.id,
        titulo: titulo_de(f),
        detalle: detalle_de(f),
        claves: grupo
            .chain([f.l.titulo.clone(), f.l.clase.uno().to_owned()])
            .chain(f.e.etiquetas.iter().cloned())
            .collect(),
        tipo: tipo(f.l.clase),
        origen,
    }
}

/// Mira si hay algo que cambiar en Spotlight y lo encarga.
pub(super) fn latir(s: &mut State) {
    let encendido = s.preferencias.en_spotlight;
    let con_adultos = crate::adultos::se_dice_fuera(s);
    let suyo = &mut s.fuera.spotlight;
    if suyo.trabajando || !s.biblioteca.cargada {
        return;
    }
    if suyo.indice.is_none() && super::quien::paquete().is_some() && rune::spotlight_available() {
        suyo.indice = Some(Arc::new(DeMacos));
    }
    let Some(indice) = suyo.indice.clone() else {
        return;
    };
    let igual = suyo.visto.as_ref().is_some_and(|(fichas, antes)| {
        Arc::ptr_eq(fichas, &s.biblioteca.fichas) && *antes == (encendido, con_adultos)
    });
    let espera = if suyo.hecho.faltan { SEGUIDO } else { RONDA };
    if igual && (!encendido || suyo.cuando.is_some_and(|c| c.elapsed() < espera)) {
        return;
    }
    let Some(carpeta) = super::carpeta(s) else {
        return;
    };
    let caratulas = caratulas::carpeta(s);
    let filas = biblioteca::filas_por_id(s);
    let salen: Vec<usize> = if encendido {
        let fichas = s.biblioteca.fichas.iter().enumerate();
        fichas
            .filter(|(_, f)| se_puede_ensenar(s, &filas, f))
            .map(|(i, _)| i)
            .collect()
    } else {
        Vec::new()
    };
    let fichas = Arc::clone(&s.biblioteca.fichas);
    let lanzador = s.biblioteca.miniaturas.lanzador.clone();
    let suyo = &mut s.fuera.spotlight;
    suyo.visto = Some((Arc::clone(&fichas), (encendido, con_adultos)));
    suyo.cuando = Some(Instant::now());
    suyo.trabajando = true;
    let buzon = s.entorno.buzon();
    s.entorno.asa().spawn_blocking(move || {
        let cosas = salen
            .into_iter()
            .map(|i| cosa(&fichas[i], caratulas.as_deref()))
            .collect();
        let hecho = poner_al_dia(&carpeta, cosas, &*indice, |ruta| {
            miniatura(lanzador.clone()?, ruta)
        });
        buzon.enviar(Noticia::Spotlight(hecho).into());
    });
}

fn miniatura(lanzador: Lanzador, ruta: &Path) -> Option<Vec<u8>> {
    let lamina = miniaturas::abrir(lanzador, ruta, LADO as f32)?;
    let (ancho, alto) = lamina.mide();
    let puntos = lamina.rgba()?;
    let rgb: Vec<u8> = puntos
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|[r, g, b, a]| {
            // Lo que se transparenta, sobre blanco.
            let (a, resto) = (u32::from(*a), 255 - u32::from(*a));
            [*r, *g, *b].map(|c| ((u32::from(c) * a + 255 * resto) / 255) as u8)
        })
        .collect();
    rune::encode_jpeg_rgb8(ancho, alto, &rgb, 80).ok()
}

/// Deja el índice con esas cosas y ninguna más.
fn poner_al_dia(
    carpeta: &Path,
    mut cosas: Vec<Cosa>,
    indice: &dyn Indice,
    miniatura: impl Fn(&Path) -> Option<Vec<u8>>,
) -> Hecho {
    let (donde, portadas) = (carpeta.join("spotlight.json"), carpeta.join("portadas"));
    let ahora = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let apunte: Option<Apunte> = std::fs::read(&donde)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .filter(|a: &Apunte| a.version == VERSION && ahora.saturating_sub(a.desde) < CADUCA);
    let mut hecho = hacer_portadas(&portadas, &cosas, miniatura);
    let de_cero = apunte.is_none();
    let mut apunte = apunte.unwrap_or_default();
    if de_cero {
        if cosas.is_empty() && !donde.exists() && !portadas.exists() {
            return hecho;
        }
        if let Err(e) = indice.vaciar() {
            undaload_sistema::diario::anotar("spotlight", e);
            return hecho;
        }
        apunte = Apunte {
            version: VERSION,
            desde: ahora,
            ..Apunte::default()
        };
    }
    let siguen: HashSet<i64> = cosas.iter().map(|c| c.id).collect();
    let sobran: Vec<i64> = apunte
        .puestas
        .keys()
        .copied()
        .filter(|id| !siguen.contains(id))
        .collect();
    if !sobran.is_empty() {
        let ids: Vec<String> = sobran.iter().map(|id| identificador(*id)).collect();
        if let Err(e) = indice.quitar(&ids) {
            undaload_sistema::diario::anotar("spotlight", e);
            return hecho;
        }
        for id in &sobran {
            apunte.puestas.remove(id);
        }
    }
    cosas.retain_mut(|c| {
        let con_portada = hecho.portadas.contains(&c.id);
        let huella = huella(c, con_portada);
        if apunte.puestas.get(&c.id) == Some(&huella) {
            return false;
        }
        apunte.puestas.insert(c.id, huella);
        true
    });
    for tanda in cosas.chunks(TANDA) {
        let suyas: Vec<SpotlightItem> = tanda
            .iter()
            .map(|c| articulo(c, hecho.portadas.contains(&c.id).then_some(&*portadas)))
            .collect();
        if let Err(e) = indice.poner(&suyas) {
            undaload_sistema::diario::anotar("spotlight", e);
            for c in tanda {
                apunte.puestas.remove(&c.id);
            }
            hecho.faltan = true;
        }
    }
    if (de_cero || !sobran.is_empty() || !cosas.is_empty())
        && let Ok(bytes) = serde_json::to_vec(&apunte)
        && let Err(e) = guardado::guardar(&donde, &bytes)
    {
        undaload_sistema::diario::anotar("spotlight", e);
    }
    hecho
}

fn articulo(c: &Cosa, portadas: Option<&Path>) -> SpotlightItem {
    let suyo = SpotlightItem::new(identificador(c.id), &c.titulo)
        .domain(DOMINIO)
        .description(&c.detalle)
        .keywords(&c.claves)
        .content_type(c.tipo);
    match portadas {
        Some(p) => suyo.thumbnail_url(p.join(format!("{}.jpg", c.id)).to_string_lossy()),
        None => suyo,
    }
}

fn huella(c: &Cosa, con_portada: bool) -> String {
    let todo = format!(
        "{}\0{}\0{}\0{}\0{con_portada}",
        c.titulo,
        c.detalle,
        c.claves.join("\0"),
        c.tipo
    );
    sha256_bytes(todo.as_bytes())[..16].to_owned()
}

/// Quita las portadas de lo que ya no sale y prepara unas cuantas de las que faltan.
fn hacer_portadas(
    carpeta: &Path,
    cosas: &[Cosa],
    miniatura: impl Fn(&Path) -> Option<Vec<u8>>,
) -> Hecho {
    let siguen: HashSet<i64> = cosas.iter().map(|c| c.id).collect();
    let mut hecho = Hecho::default();
    // Un archivo vacío: se intentó y no hay de dónde sacarla.
    let mut intentadas = HashSet::new();
    for e in std::fs::read_dir(carpeta).into_iter().flatten().flatten() {
        let ruta = e.path();
        let id = ruta
            .file_stem()
            .and_then(|n| n.to_str())
            .and_then(|n| n.parse::<i64>().ok());
        match id.filter(|id| siguen.contains(id)) {
            None => {
                let _ = std::fs::remove_file(ruta);
            }
            Some(id) if e.metadata().is_ok_and(|m| m.len() > 0) => {
                hecho.portadas.insert(id);
            }
            Some(id) => {
                intentadas.insert(id);
            }
        }
    }
    let mut quedan = PORTADAS;
    for c in cosas {
        if hecho.portadas.contains(&c.id) || intentadas.contains(&c.id) {
            continue;
        }
        let bytes = match &c.origen {
            Origen::Ninguno => continue,
            // Puede llegar más tarde: no se da por perdida.
            Origen::Caratula(ruta) => match std::fs::read(ruta) {
                Ok(bytes) => Some(bytes),
                Err(_) => continue,
            },
            Origen::Archivo(_) if quedan == 0 => {
                hecho.faltan = true;
                continue;
            }
            Origen::Archivo(ruta) => {
                quedan -= 1;
                miniatura(ruta)
            }
        };
        if super::canal::carpeta(carpeta).is_err() {
            break;
        }
        let hay = bytes.is_some();
        let suya = carpeta.join(format!("{}.jpg", c.id));
        if std::fs::write(suya, bytes.unwrap_or_default()).is_ok() && hay {
            hecho.portadas.insert(c.id);
        }
    }
    hecho
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Un índice que solo apunta lo que tiene.
    #[derive(Default)]
    pub struct DeMentira {
        pub hay: Mutex<BTreeMap<String, SpotlightItem>>,
        pub puestas: Mutex<usize>,
        pub vaciado: Mutex<usize>,
    }

    impl Indice for DeMentira {
        fn poner(&self, cosas: &[SpotlightItem]) -> Result<(), String> {
            for c in cosas {
                c.validate().map_err(|e| e.to_string())?;
                self.hay
                    .lock()
                    .unwrap()
                    .insert(c.id().to_owned(), c.clone());
            }
            *self.puestas.lock().unwrap() += cosas.len();
            Ok(())
        }

        fn quitar(&self, ids: &[String]) -> Result<(), String> {
            for id in ids {
                self.hay.lock().unwrap().remove(id);
            }
            Ok(())
        }

        fn vaciar(&self) -> Result<(), String> {
            self.hay.lock().unwrap().clear();
            *self.vaciado.lock().unwrap() += 1;
            Ok(())
        }
    }

    fn una(id: i64, titulo: &str, origen: Origen) -> Cosa {
        Cosa {
            id,
            titulo: titulo.into(),
            detalle: "Cómic · CBZ · 10 MB".into(),
            claves: vec!["Cómic".into()],
            tipo: "public.content",
            origen,
        }
    }

    #[test]
    fn solo_se_toca_lo_que_cambia_y_lo_borrado_se_va_con_su_portada() {
        let c = std::env::temp_dir().join(format!("undaload-spotlight-{}", std::process::id()));
        let indice = DeMentira::default();
        let foto = |_: &Path| Some(vec![1, 2, 3]);
        let comic = || Origen::Archivo("/a.cbz".into());
        let todas = || vec![una(1, "Uno", comic()), una(2, "Dos", Origen::Ninguno)];
        let hecho = poner_al_dia(&c, todas(), &indice, foto);
        assert_eq!(hecho.portadas, HashSet::from([1]));
        let suya = indice.hay.lock().unwrap()["biblioteca:1"].clone();
        assert!(
            suya.thumbnail_url_str()
                .unwrap()
                .ends_with("/portadas/1.jpg")
        );
        assert_eq!(*indice.puestas.lock().unwrap(), 2);
        poner_al_dia(&c, todas(), &indice, foto);
        assert_eq!(*indice.puestas.lock().unwrap(), 2, "nada ha cambiado");
        poner_al_dia(
            &c,
            vec![una(2, "Otro nombre", Origen::Ninguno)],
            &indice,
            foto,
        );
        assert_eq!(*indice.puestas.lock().unwrap(), 3);
        assert_eq!(
            indice.hay.lock().unwrap().keys().collect::<Vec<_>>(),
            ["biblioteca:2"]
        );
        assert!(!c.join("portadas/1.jpg").exists());
        // Apagarlo es quedarse sin nada.
        poner_al_dia(&c, vec![], &indice, foto);
        assert!(indice.hay.lock().unwrap().is_empty());
        assert_eq!(*indice.vaciado.lock().unwrap(), 1, "solo la primera vez");
        std::fs::remove_dir_all(c).unwrap();
    }

    #[test]
    fn sin_el_apunte_se_vacia_y_se_hace_de_nuevo() {
        let c = std::env::temp_dir().join(format!("undaload-spotlight-b-{}", std::process::id()));
        let indice = DeMentira::default();
        let nada = |_: &Path| None;
        poner_al_dia(&c, vec![una(1, "Uno", Origen::Ninguno)], &indice, nada);
        std::fs::write(c.join("spotlight.json"), "roto").unwrap();
        poner_al_dia(&c, vec![una(2, "Dos", Origen::Ninguno)], &indice, nada);
        assert_eq!(
            indice.hay.lock().unwrap().keys().collect::<Vec<_>>(),
            ["biblioteca:2"]
        );
        std::fs::remove_dir_all(c).unwrap();
    }

    #[test]
    fn las_portadas_se_hacen_de_pocas_en_pocas_y_la_que_no_sale_no_se_repite() {
        let c = std::env::temp_dir().join(format!("undaload-spotlight-c-{}", std::process::id()));
        let cosas: Vec<Cosa> = (0..PORTADAS as i64 + 3)
            .map(|i| una(i, "Uno", Origen::Archivo("/a.cbz".into())))
            .collect();
        let abiertas = Mutex::new(0);
        let sin_suerte = |_: &Path| {
            *abiertas.lock().unwrap() += 1;
            None
        };
        assert!(hacer_portadas(&c, &cosas, sin_suerte).faltan);
        assert!(!hacer_portadas(&c, &cosas, sin_suerte).faltan);
        hacer_portadas(&c, &cosas, sin_suerte);
        assert_eq!(*abiertas.lock().unwrap(), cosas.len());
        std::fs::remove_dir_all(c).unwrap();
    }

    #[test]
    fn de_lo_elegido_en_spotlight_se_sabe_que_es() {
        assert_eq!(numero(&identificador(42)), Some(42));
        assert_eq!(numero("otra:42"), None);
        assert_eq!(numero("biblioteca:x"), None);
    }

    /// Encendido que se nombre, sale su título y ninguna imagen.
    #[test]
    fn de_lo_de_adultos_solo_sale_como_se_llama() {
        for adulto in [false, true] {
            let e = undaload_engines::store::Elemento {
                ruta: "/x/Una obra.mkv".into(),
                adulto: Some(adulto),
                ..Default::default()
            };
            let l = biblioteca::Lectura::de(&e.ruta, false, &[]);
            let c = cosa(&Ficha::nueva(e, l), Some(Path::new("/caratulas")));
            assert_eq!(c.titulo, "Una obra");
            assert_eq!(matches!(c.origen, Origen::Ninguno), adulto);
        }
    }
}
