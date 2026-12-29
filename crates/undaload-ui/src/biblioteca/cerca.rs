//! Lo que la persona ya tiene en este Mac y la Biblioteca no enseña. Se busca una vez, en segundo plano y con topes,
//! en Documentos, Películas, Descargas y donde baje el aMule que tenga aparte; se ofrece donde se vería, y un «no» vale
//! para siempre.
//!
//! macOS pregunta antes de dejar leer Documentos o Descargas. Sin saber que ya se puede, no se lee nada de ellas: se
//! dice, y se mira solo si la persona lo pide. En lo que guardan las apps TV y Música no se entra nunca: con solo
//! abrirlo, macOS pregunta si se le deja la biblioteca de Apple Music.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use undaload_engines::biblioteca::es_paquete;

use super::{Clase, Lectura, Noticia, acciones, se_mira};
use crate::formato;
use crate::runtime::{self, Evento};
use crate::state::{Pantalla, State};
use crate::visor::Especie;

/// Con menos, no es una colección que se eche en falta.
const VIDEOS: usize = 12;
const LIBROS: usize = 25;
const CANCIONES: usize = 40;
/// Un vídeo más pequeño no es una película ni un capítulo.
const DE_VIDEO: u64 = 80_000_000;
/// Hasta dónde se busca.
const HONDO: usize = 4;
const ENTRADAS: usize = 40_000;
const PLAZO: Duration = Duration::from_secs(4);
/// Si casi todo está en una de dentro, es esa.
const CASI_TODO: f32 = 0.8;

/// Una carpeta con muchas cosas que no salen en la Biblioteca.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hallada {
    pub carpeta: PathBuf,
    pub clase: Clase,
    pub cuantas: usize,
    /// Cómo se llega a ella: «aMule Downloads › Películas».
    pub camino: String,
}

/// En qué se está.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Cerca {
    #[default]
    SinMirar,
    Mirando,
    /// No hay nada que ofrecer, o ya se ha contestado.
    Nada,
    Hallada(Hallada),
    /// Puede haberlo en estas, y para mirarlo macOS va a preguntar.
    PorPermiso(Vec<PathBuf>),
}

/// Dónde se busca, y si se puede leer sin que macOS pregunte.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Sitio {
    ruta: PathBuf,
    libre: bool,
}

/// Las carpetas de siempre. `de_amule`, donde baja el que haya aparte; `suya`, la de Undaload, si con ella ya se dio permiso
/// para Descargas; `todo`, que macOS le deja leer el disco entero.
fn sitios(casa: &Path, de_amule: Option<PathBuf>, suya: Option<&Path>, todo: bool) -> Vec<Sitio> {
    let descargas = casa.join("Downloads");
    // De serie guardaba ahí, y macOS preguntó.
    let ya_guarda = suya.is_some_and(|s| s.parent() == Some(&descargas) && s.is_dir());
    let guardadas = ["Documents", "Desktop", "Downloads"].map(|c| casa.join(c));
    let libre = |r: &Path| {
        todo || ya_guarda && r.starts_with(&descargas)
            || r.starts_with(casa) && !guardadas.iter().any(|g| r.starts_with(g))
    };
    let mut hay: Vec<Sitio> = Vec::new();
    let siempre = ["Documents", "Movies", "Downloads"].map(|c| casa.join(c));
    for ruta in siempre.into_iter().chain(de_amule) {
        if !hay.iter().any(|s| ruta.starts_with(&s.ruta)) {
            hay.push(Sitio {
                libre: libre(&ruta),
                ruta,
            });
        }
    }
    hay
}

/// ¿Puede leer el disco entero? Se sabe por una que solo se abre así, y preguntarlo no saca ningún aviso.
fn con_acceso_total() -> bool {
    std::fs::File::open("/Library/Application Support/com.apple.TCC/TCC.db").is_ok()
}

/// Lo que se cuenta sin leer su nombre, que cuesta más que encontrarlo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Cosa {
    Video,
    Cancion,
    Libro,
    Comic,
}

impl Cosa {
    const TODAS: [(Self, usize); 4] = [
        (Self::Video, VIDEOS),
        (Self::Cancion, CANCIONES),
        (Self::Libro, LIBROS),
        (Self::Comic, LIBROS),
    ];

    fn de(ruta: &Path, mide: impl FnOnce() -> u64) -> Option<Self> {
        match Especie::de(ruta) {
            Especie::Video => (mide() >= DE_VIDEO).then_some(Self::Video),
            Especie::Musica => Some(Self::Cancion),
            Especie::Libro => Some(Self::Libro),
            Especie::Comic => Some(Self::Comic),
            _ => None,
        }
    }

    /// Qué son la mayoría, por el nombre de unas cuantas. Nada si son vídeos de la persona.
    fn clase(self, muestra: &[PathBuf]) -> Option<Clase> {
        let suya = match self {
            Self::Cancion => return Some(Clase::Musica),
            Self::Libro => return Some(Clase::Libros),
            Self::Comic => return Some(Clase::Comics),
            Self::Video => |c: Clase| {
                muestra
                    .iter()
                    .filter(move |r| Lectura::de(r, false, &[]).clase == c)
                    .count()
            },
        };
        let (peliculas, series) = (suya(Clase::Peliculas), suya(Clase::Series));
        if (peliculas + series) * 2 < muestra.len() {
            None
        } else if peliculas >= series {
            Some(Clase::Peliculas)
        } else {
            Some(Clase::Series)
        }
    }
}

/// ¿Es donde guardan lo suyo las apps TV y Música de Apple?
fn de_apple(ruta: &Path) -> bool {
    ["Movies/TV", "Music/Music", "Music/iTunes"]
        .iter()
        .any(|suya| ruta.ends_with(suya))
}

/// Busca en `raiz` la carpeta con más cosas que no estén ya.
fn buscar(raiz: &Path, saltar: &dyn Fn(&Path) -> bool) -> Option<Hallada> {
    /// Los nombres que se leen para saber qué son.
    const MUESTRA: usize = 24;
    let empieza = Instant::now();
    let mut por_carpeta: HashMap<PathBuf, HashMap<Cosa, Vec<PathBuf>>> = HashMap::new();
    let mut quedan = vec![(raiz.to_owned(), 0_usize)];
    let mut vistas = 0;
    while let Some((carpeta, nivel)) = quedan.pop() {
        for e in std::fs::read_dir(&carpeta).into_iter().flatten().flatten() {
            vistas += 1;
            if vistas > ENTRADAS || empieza.elapsed() > PLAZO {
                // Con lo que ya se ha visto basta para saber si hay muchas.
                quedan.clear();
                break;
            }
            let (ruta, nombre) = (e.path(), e.file_name());
            let Ok(tipo) = e.file_type() else { continue };
            if nombre.to_string_lossy().starts_with('.') || saltar(&ruta) {
                continue;
            }
            if tipo.is_dir() {
                if nivel < HONDO && !es_paquete(&ruta) && !de_apple(&ruta) {
                    quedan.push((ruta, nivel + 1));
                }
            } else if tipo.is_file()
                && let Some(cosa) = Cosa::de(&ruta, || e.metadata().map_or(0, |m| m.len()))
            {
                let suya = por_carpeta.entry(carpeta.clone()).or_default();
                suya.entry(cosa).or_default().push(ruta);
            }
        }
    }
    let mut con_dentro: HashMap<&Path, HashMap<Cosa, usize>> = HashMap::new();
    for (carpeta, cosas) in &por_carpeta {
        for arriba in carpeta.ancestors().take_while(|a| a.starts_with(raiz)) {
            let suma = con_dentro.entry(arriba).or_default();
            for (cosa, suyas) in cosas {
                *suma.entry(*cosa).or_default() += suyas.len();
            }
        }
    }
    let halladas = Cosa::TODAS.into_iter().filter_map(|(cosa, minimo)| {
        let tiene = |c: &Path| con_dentro.get(c)?.get(&cosa).copied();
        let de_dentro = |c: &Path| {
            let hijas = con_dentro.keys().filter(|h| h.parent() == Some(c));
            hijas
                .filter_map(|h| Some((*h, tiene(h)?)))
                // Con las mismas, siempre la misma.
                .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(a.0)))
        };
        // Documentos entera no se ofrece: la de dentro que más tenga.
        let (mut carpeta, mut n) = de_dentro(raiz)?;
        while let Some((otra, suyas)) = de_dentro(carpeta)
            && suyas as f32 >= n as f32 * CASI_TODO
        {
            (carpeta, n) = (otra, suyas);
        }
        if n < minimo {
            return None;
        }
        let dentro = por_carpeta.iter().filter(|(c, _)| c.starts_with(carpeta));
        let suyas = dentro.filter_map(|(_, cosas)| cosas.get(&cosa)).flatten();
        let muestra: Vec<PathBuf> = suyas.take(MUESTRA).cloned().collect();
        Some((carpeta, cosa.clase(&muestra)?, n))
    });
    let (carpeta, clase, cuantas) = halladas.max_by_key(|(_, _, n)| *n)?;
    let camino = carpeta.strip_prefix(raiz).unwrap_or(carpeta);
    let camino: Vec<_> = camino
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect();
    Some(Hallada {
        camino: camino.join(" › "),
        carpeta: carpeta.to_owned(),
        clase,
        cuantas,
    })
}

/// La mejor de todos los sitios que se pueden leer, y los que no.
fn mirar(sitios: &[Sitio], ya: &[PathBuf], no: &BTreeSet<PathBuf>) -> Cerca {
    let saltar = |r: &Path| no.contains(r) || ya.iter().any(|y| r == y);
    let libres = sitios.iter().filter(|s| s.libre);
    let halladas = libres.filter_map(|s| buscar(&s.ruta, &saltar));
    if let Some(mejor) = halladas.max_by_key(|h| h.cuantas) {
        return Cerca::Hallada(mejor);
    }
    let cerradas = sitios
        .iter()
        .filter(|s| !s.libre && !no.contains(&s.ruta) && s.ruta.is_dir());
    let cerradas: Vec<PathBuf> = cerradas.map(|s| s.ruta.clone()).collect();
    if cerradas.is_empty() {
        Cerca::Nada
    } else {
        Cerca::PorPermiso(cerradas)
    }
}

/// Al estar en la Biblioteca, una vez en cada sesión.
pub(crate) fn latir(s: &mut State) {
    let b = &s.biblioteca;
    let toca = b.cerca == Cerca::SinMirar
        && s.pantalla == Pantalla::Biblioteca
        && b.cargada
        && b.obrero.is_some()
        && !b.mirando;
    if !toca {
        return;
    }
    s.biblioteca.cerca = Cerca::Nada;
    // Compilada para trabajar no mira en la casa de nadie; en un recorrido, la suya es de mentira.
    let puede = {
        use undaload_sistema::desarrollo::{admite_servidores_de_aqui, solo_en_este_mac};
        !solo_en_este_mac() || admite_servidores_de_aqui()
    };
    let casa = std::env::var_os("HOME").map(PathBuf::from);
    if let Some(casa) = casa.filter(|_| puede) {
        empezar(s, &casa, None);
    }
}

/// Busca. `pedidos`, los que la persona ha dicho que se miren aunque macOS pregunte.
fn empezar(s: &mut State, casa: &Path, pedidos: Option<Vec<PathBuf>>) {
    let b = &s.biblioteca;
    let ya: Vec<PathBuf> = b
        .carpetas
        .iter()
        .map(|(c, _)| c.clone())
        .chain(b.general.clone())
        .collect();
    let no = s.preferencias.biblioteca.no_ofrecer.clone();
    // Guardar en la suya ya no hace preguntar por Descargas entera: quien la estrena así no ha dado ese permiso.
    let general = b
        .general
        .clone()
        .filter(|_| !s.preferencias.descargas_sin_permiso);
    let (casa, buzon) = (casa.to_owned(), s.entorno.buzon());
    s.biblioteca.cerca = Cerca::Mirando;
    s.entorno.runtime.spawn_blocking(move || {
        let sitios = match pedidos {
            Some(suyos) => suyos
                .into_iter()
                .map(|ruta| Sitio { ruta, libre: true })
                .collect(),
            None => sitios(
                &casa,
                undaload_engines::amuled::carpeta_del_otro_amule(),
                general.as_deref(),
                con_acceso_total(),
            ),
        };
        let cerca = mirar(&sitios, &ya, &no);
        buzon.enviar(Evento::Biblioteca(Noticia::Cerca(cerca)));
    });
}

/// Lo que ha salido.
pub(super) fn recibir(s: &mut State, cerca: Cerca) {
    s.biblioteca.cerca = cerca;
    repasar(s);
}

/// Lo que ya está en la Biblioteca no se ofrece, tampoco si se añade con la tarjeta delante. Y quien ha añadido una
/// carpeta de Documentos ya sabe añadir de ahí las que le falten.
pub(super) fn repasar(s: &mut State) {
    let b = &mut s.biblioteca;
    let nada = match &mut b.cerca {
        Cerca::PorPermiso(suyos) => {
            suyos.retain(|sitio| !b.carpetas.iter().any(|(c, _)| c.starts_with(sitio)));
            suyos.is_empty()
        }
        Cerca::Hallada(h) => {
            let carpeta = h.carpeta.clone();
            se_mira(b, &carpeta)
        }
        _ => false,
    };
    if nada {
        s.biblioteca.cerca = Cerca::Nada;
    }
}

/// La persona contesta a lo que se le ofrece.
pub fn contestar(s: &mut State, si: bool) {
    match std::mem::replace(&mut s.biblioteca.cerca, Cerca::Nada) {
        Cerca::Hallada(h) if si => acciones::anadir_carpetas(s, vec![h.carpeta]),
        Cerca::Hallada(h) => no_mas(s, [h.carpeta]),
        Cerca::PorPermiso(suyos) => {
            // Dicho que sí o que no, no se vuelve a preguntar.
            no_mas(s, suyos.clone());
            if si {
                empezar(s, Path::new("/"), Some(suyos));
            }
        }
        otra => s.biblioteca.cerca = otra,
    }
}

fn no_mas(s: &mut State, suyos: impl IntoIterator<Item = PathBuf>) {
    runtime::preferir(s, |p| p.biblioteca.no_ofrecer.extend(suyos));
}

/// Lo que se dice, y en letra pequeña.
pub fn dicho(c: &Cerca) -> Option<(String, String)> {
    match c {
        Cerca::Hallada(h) => {
            let n = formato::cantidad(h.cuantas as u64);
            let que = match h.clase {
                Clase::Peliculas => t!("películas"),
                Clase::Series => t!("capítulos de series"),
                Clase::Musica => "canciones",
                Clase::Comics => t!("cómics"),
                _ => "libros",
            };
            Some((
                tf!("Tienes {n} {que} en {}", h.camino),
                t!("Si la añades se ven aquí y siguen donde están. No se comparte nada.")
                    .to_owned(),
            ))
        }
        Cerca::PorPermiso(suyos) => {
            let nombres: Vec<String> = suyos.iter().map(|r| en_palabras(r)).collect();
            let donde = match nombres.as_slice() {
                [uno] => uno.clone(),
                [demas @ .., ultimo] => format!("{} o {ultimo}", demas.join(", ")),
                [] => return None,
            };
            Some((
                tf!("¿Tienes películas, música o libros en {donde}?"),
                t!("Undaload puede buscar una carpeta con muchas, para que se vean aquí. Antes, macOS te preguntará si le \
                 dejas mirar.")
                    .to_owned(),
            ))
        }
        _ => None,
    }
}

/// Como la llama el Finder.
fn en_palabras(ruta: &Path) -> String {
    let nombre = ruta
        .file_name()
        .unwrap_or(ruta.as_os_str())
        .to_string_lossy();
    match &*nombre {
        "Documents" => t!("Documentos").to_owned(),
        "Downloads" => t!("Descargas").to_owned(),
        "Movies" => t!("Películas").to_owned(),
        otra => tf!("«{otra}»"),
    }
}

#[cfg(test)]
#[path = "tests_cerca.rs"]
mod tests;
