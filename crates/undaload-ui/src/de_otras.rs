//! Traer lo de otras apps de ver, leer y oír: por dónde se iba, lo visto, los subrayados, los pódcast y la música. Va en
//! el mismo cuadro que lo de los programas de descargas ([`crate::torrents::abrir_traer`]).
//!
//! Se ofrece una vez, donde se ven las cosas, y solo si hay alguna de esas apps. Antes de traer nada se dice qué es; de
//! lo que ya consta aquí, vale lo más nuevo. Todo queda en un recibo con lo que había antes: se puede quitar otro día, y
//! lo que desde entonces haya cambiado se deja como está.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use rune::Tx;
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;
use undaload_engines::de_otras::{self as motor, App, DeUna, Libro, Punto, Que, Tinta};
use undaload_engines::guardado;
use undaload_engines::musica::Lista;
use undaload_engines::store::{Cuenta, Mirada, Store, Visto};

use crate::biblioteca::acciones::{self, Vuelta, apilar};
use crate::biblioteca::{Clase, Ficha, Sitio, corregir, obras::Averiguada};
use crate::continuar::{self, clave_de_visto, identificar};
use crate::errores::Sujeto;
use crate::formato;
use crate::musica::podcast::{self, Seguido};
use crate::musica::{self, listas};
use crate::reproduccion::{self, Publicacion, SUYO, indice_en_su_carpeta};
use crate::runtime::{self, Evento};
use crate::state::{Dialogo, EnOtros, State, Tono, Traida};
use crate::visor::documento::traidos;

/// Los que se nombran de cada clase; los demás se cuentan.
const NOMBRADOS: usize = 3;
const RECIBO: &str = "de-otras.json";
/// Carpetas de música que se añaden como mucho.
const MAX_CARPETAS: usize = 100;
/// Lo que puede bailar la duración de la misma canción en dos archivos, en segundos.
const HOLGURA: f64 = 3.0;

/// Lo que se sabe de esto desde que se abre la app.
#[derive(Clone, Debug, Default)]
pub struct Estado {
    /// Las apps de las que se ofrece traer lo suyo.
    pub(crate) hay: Vec<App>,
}

/// Lo que cuenta el trabajo de fondo.
#[derive(Debug)]
pub enum Noticia {
    /// Las apps que hay en este Mac.
    Hay(Vec<App>),
    /// Lo que se trajo, para quitarlo.
    Quitar(Option<Box<Recibo>>),
    /// No se ha podido quitar, y por qué: sigue todo como estaba.
    NoSeQuita(String),
    /// Lo que se acaba de traer está guardado: ya se puede deshacer.
    Guardado,
    /// No se ha podido guardar: se deja como estaba.
    SinGuardar(Box<Recibo>),
}

/// Lo leído, y lo que se traería de ello.
#[derive(Clone, Debug, Default)]
pub struct Tuyo {
    /// Recién leído. Al llegar se convierte en `lotes`.
    pub(crate) leidas: Vec<(App, Result<DeUna, String>)>,
    /// Los subrayados que ya se trajeron otra vez.
    pub(crate) sabidos: HashSet<i64>,
    /// Lo que ya se ha oído aquí, si lo leído trae canciones.
    pub(crate) oidas: HashMap<PathBuf, Cuenta>,
    pub lotes: Vec<Lote>,
    /// Las que no se han podido leer, y por qué.
    pub fallos: Vec<(App, String)>,
    /// De qué apps se trajo algo que aún se puede quitar, y cuándo.
    pub antes: Option<(Vec<String>, i64)>,
    /// Ya se ha mirado en las de Apple.
    pub apple: bool,
}

/// Lo que se traería de una app.
#[derive(Clone, Debug)]
pub struct Lote {
    pub app: App,
    pub elegido: bool,
    miradas: Vec<Mirada>,
    vistos: Vec<(String, Visto)>,
    libros: Vec<traidos::Traido>,
    programas: Vec<Seguido>,
    musica: DeMusica,
    /// Lo que ya constaba aquí, o es más nuevo aquí.
    pub ya: usize,
    /// Lo que se dejó a medias y no se sabe qué archivo es.
    pub sin_reconocer: usize,
}

/// La música que se traería.
#[derive(Clone, Debug, Default)]
struct DeMusica {
    /// De cada archivo, lo que constaba y lo que pasa a constar.
    oidas: Vec<(PathBuf, Cuenta, Cuenta)>,
    favoritas: Vec<PathBuf>,
    /// Por su clave en la Biblioteca.
    estrellas: Vec<(String, u8)>,
    listas: Vec<(String, Vec<PathBuf>)>,
    /// Las que hay que añadir para que se vea.
    carpetas: Vec<PathBuf>,
    /// Las que no están en este Mac o no suenan fuera de su app.
    fuera: usize,
    /// Cómo se llaman unas cuantas de las oídas, las favoritas y las que tienen estrellas.
    nombres: [Vec<String>; 3],
}

impl DeMusica {
    fn vacia(&self) -> bool {
        self.oidas.is_empty()
            && self.favoritas.is_empty()
            && self.estrellas.is_empty()
            && self.listas.is_empty()
            && self.carpetas.is_empty()
    }
}

/// Lo traído y lo que había en su sitio.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Recibo {
    cuando: i64,
    apps: Vec<String>,
    miradas: Vec<(Mirada, Option<Mirada>)>,
    vistos: Vec<(String, Visto, Option<Visto>)>,
    libros: Vec<String>,
    subrayados: HashSet<i64>,
    programas: Vec<String>,
    oidas: Vec<(PathBuf, Cuenta, Cuenta)>,
    favoritas: Vec<PathBuf>,
    estrellas: Vec<(String, u8)>,
    listas: Vec<(String, Vec<PathBuf>)>,
    carpetas: Vec<PathBuf>,
}

fn cuantos(n: usize) -> String {
    formato::cantidad(n as u64)
}

/// «14 que ya has visto», con unos cuantos nombres detrás.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Renglon {
    pub dicho: String,
    /// «Silo · T1 · E3, Metropolis (1927) y 12 más».
    pub cuales: String,
}

impl Lote {
    fn nuevo(app: App) -> Self {
        Self {
            app,
            elegido: true,
            miradas: Vec::new(),
            vistos: Vec::new(),
            libros: Vec::new(),
            programas: Vec::new(),
            musica: DeMusica::default(),
            ya: 0,
            sin_reconocer: 0,
        }
    }

    /// ¿No hay nada nuevo que traer?
    pub fn vacio(&self) -> bool {
        self.miradas.is_empty()
            && self.vistos.is_empty()
            && self.libros.is_empty()
            && self.programas.is_empty()
            && self.musica.vacia()
    }

    /// Qué trae, clase por clase. Lo de adultos se cuenta y no se nombra.
    pub fn renglones(&self) -> Vec<Renglon> {
        let mut salen = Vec::new();
        let mut poner = |n: usize, dicho: String, nombres: Vec<&str>| {
            if n > 0 {
                salen.push(Renglon {
                    dicho,
                    cuales: nombrados(&nombres, n),
                });
            }
        };
        let a_medias: Vec<&Mirada> = self.miradas.iter().collect();
        let n = a_medias.len();
        poner(
            n,
            match n {
                1 => t!("Una que dejaste a medias, por donde ibas").to_owned(),
                _ => tf!("{} que dejaste a medias, por donde ibas", cuantos(n)),
            },
            a_medias
                .iter()
                .filter(|m| !m.adulta)
                .map(|m| m.titulo.as_str())
                .collect(),
        );
        let n = self.vistos.len();
        poner(
            n,
            match n {
                1 => t!("Una que ya has visto").to_owned(),
                _ => tf!("{} que ya has visto", cuantos(n)),
            },
            self.vistos
                .iter()
                .filter(|(_, v)| !v.adulto)
                .map(|(_, v)| v.titulo.as_str())
                .collect(),
        );
        let con_rayas: Vec<&traidos::Traido> =
            self.libros.iter().filter(|x| x.subrayados > 0).collect();
        let rayas: usize = con_rayas.iter().map(|x| x.subrayados).sum();
        let titulos = |v: &[&traidos::Traido]| -> Vec<String> {
            v.iter().map(|x| x.titulo.clone()).collect()
        };
        let suyos = titulos(&con_rayas);
        poner(
            con_rayas.len(),
            match (rayas, con_rayas.len()) {
                (1, _) => t!("Un subrayado").to_owned(),
                (_, 1) => tf!("{} subrayados de un libro", cuantos(rayas)),
                (_, n) => tf!("{} subrayados de {} libros", cuantos(rayas), cuantos(n)),
            },
            suyos.iter().map(String::as_str).collect(),
        );
        let con_parte: Vec<&traidos::Traido> = self.libros.iter().filter(|x| x.parte).collect();
        let n = con_parte.len();
        let suyos = titulos(&con_parte);
        poner(
            n,
            match n {
                1 => t!("Por dónde ibas en un libro").to_owned(),
                _ => tf!("Por dónde ibas en {} libros", cuantos(n)),
            },
            suyos.iter().map(String::as_str).collect(),
        );
        let n = self.programas.len();
        poner(
            n,
            match n {
                1 => t!("Un pódcast que sigues").to_owned(),
                _ => tf!("{} pódcast que sigues", cuantos(n)),
            },
            self.programas.iter().map(|p| p.titulo.as_str()).collect(),
        );
        let m = &self.musica;
        let [oidas, favoritas, con_estrellas] = &m.nombres;
        let n = m.oidas.len();
        poner(
            n,
            match n {
                1 => t!("Una canción, con las veces que la has oído").to_owned(),
                _ => tf!("{} canciones, con las veces que las has oído", cuantos(n)),
            },
            oidas.iter().map(String::as_str).collect(),
        );
        let n = m.favoritas.len();
        poner(
            n,
            match n {
                1 => t!("Una canción favorita").to_owned(),
                _ => tf!("{} canciones favoritas", cuantos(n)),
            },
            favoritas.iter().map(String::as_str).collect(),
        );
        let n = m.estrellas.len();
        poner(
            n,
            match n {
                1 => t!("Una canción con tus estrellas").to_owned(),
                _ => tf!("{} canciones con tus estrellas", cuantos(n)),
            },
            con_estrellas.iter().map(String::as_str).collect(),
        );
        let n = m.listas.len();
        poner(
            n,
            match n {
                1 => t!("Una lista de canciones").to_owned(),
                _ => tf!("{} listas de canciones", cuantos(n)),
            },
            m.listas.iter().map(|(n, _)| n.as_str()).collect(),
        );
        let carpetas: Vec<String> = m
            .carpetas
            .iter()
            .map(|c| formato::ruta_visible(c))
            .collect();
        poner(
            m.carpetas.len(),
            t!("Su música se verá en tu Biblioteca, sin moverla de su sitio").to_owned(),
            carpetas.iter().map(String::as_str).collect(),
        );
        salen
    }

    /// Lo que se queda allí, y por qué.
    pub fn se_queda(&self) -> Option<String> {
        let ya = match self.ya {
            0 => None,
            1 => Some(t!("Otra cosa ya la tenías aquí, igual o más reciente.").to_owned()),
            n => Some(tf!(
                "Otras {} ya las tenías aquí, igual o más recientes.",
                cuantos(n)
            )),
        };
        let huella = match self.sin_reconocer {
            0 => None,
            1 => Some(
                t!("Hay una cosa que no se sabe de qué archivo es: añade su carpeta a la Biblioteca y vuelve a traerla.")
                    .to_owned(),
            ),
            n => Some(tf!(
                "Hay {} cosas que no se sabe de qué archivo son: añade su carpeta a la Biblioteca y vuelve a traerlas.",
                cuantos(n)
            )),
        };
        let fuera = match self.musica.fuera {
            0 => None,
            1 => Some(
                t!("Hay una canción que no está en este Mac o que solo suena en Apple Music.")
                    .to_owned(),
            ),
            n => Some(tf!(
                "Hay {} canciones que no están en este Mac o que solo suenan en Apple Music.",
                cuantos(n)
            )),
        };
        let juntas: Vec<String> = ya.into_iter().chain(huella).chain(fuera).collect();
        (!juntas.is_empty()).then(|| juntas.join(" "))
    }
}

/// Unos cuantos nombres sin repetir y cuántos más hay.
fn nombrados(nombres: &[&str], hay: usize) -> String {
    let mut dichos: Vec<&str> = Vec::new();
    for n in nombres {
        if dichos.len() == NOMBRADOS {
            break;
        }
        if !n.is_empty() && !dichos.contains(n) {
            dichos.push(n);
        }
    }
    let lista = dichos.join(", ");
    match hay - dichos.len().min(hay) {
        0 => lista,
        _ if dichos.is_empty() => String::new(),
        n => tf!("{lista} y {} más", cuantos(n)),
    }
}

/// Al abrir la app: si aún no se ha ofrecido, mira qué apps hay. No abre nada suyo.
pub(crate) fn empezar(s: &mut State) {
    if s.preferencias.biblioteca.otras_ofrecidas {
        return;
    }
    let Some(casa) = casa(s) else { return };
    let buzon = s.entorno.buzon();
    s.entorno.runtime.spawn_blocking(move || {
        buzon.enviar(Evento::DeOtras(Noticia::Hay(motor::hay(&casa))));
    });
}

fn casa(s: &State) -> Option<PathBuf> {
    let soporte = s.entorno.soporte.as_deref()?;
    motor::casa_de(soporte).map(Path::to_owned)
}

pub(crate) fn recibir(s: &mut State, noticia: Noticia) {
    match noticia {
        Noticia::Hay(apps) => s.de_otras.hay = apps,
        Noticia::Quitar(recibo) => devolver(s, recibo.map(|r| *r)),
        Noticia::NoSeQuita(motivo) => {
            s.avisar_de(
                Tono::Mal(Sujeto::LaApp),
                t!("No se ha quitado nada de lo que trajiste"),
                &motivo,
            );
        }
        Noticia::Guardado => {
            olvidar_la_vuelta(s);
            apilar(s, Vuelta::DeOtras);
        }
        Noticia::SinGuardar(recibo) => dejar_como_estaba(s, *recibo),
    }
}

/// Las apps de las que se ofrece traer lo suyo, si toca: una vez, y donde se vería.
pub fn se_ofrece(s: &State) -> Option<String> {
    let b = &s.biblioteca;
    let aqui = b.dentro.is_none()
        && matches!(
            b.sitio,
            Sitio::Todo
                | Sitio::Clase(Clase::Peliculas | Clase::Series | Clase::Videos | Clase::Libros)
        );
    let hay = &s.de_otras.hay;
    if !aqui || hay.is_empty() || s.preferencias.biblioteca.otras_ofrecidas {
        return None;
    }
    let nombres: Vec<&str> = hay.iter().map(|a| a.nombre()).collect();
    let lista = match nombres.as_slice() {
        [demas @ .., ultima] if !demas.is_empty() => {
            tf!("{} y {ultima}", demas.join(", "))
        }
        otras => otras.concat(),
    };
    Some(tf!("Tráete lo tuyo de {lista}"))
}

/// Lo que dice la persona: verlo, o que no se le ofrezca más. Sigue estando en el menú Archivo.
pub fn contestar(s: &mut State, si: bool) {
    runtime::preferir(s, |p| p.biblioteca.otras_ofrecidas = true);
    s.de_otras.hay.clear();
    if si {
        crate::torrents::abrir_traer(s);
    }
}

/// Lo que hace falta para leer lo de otras apps sin la interfaz delante.
pub(crate) struct Lectura {
    casa: Option<PathBuf>,
    conocidos: Vec<PathBuf>,
    almacen: Store,
    recibo: Option<PathBuf>,
}

impl Lectura {
    pub(crate) fn nueva(s: &State) -> Self {
        Self {
            casa: casa(s),
            conocidos: s
                .biblioteca
                .fichas
                .iter()
                .filter(|f| f.e.tirado == 0 && !f.e.falta && !f.de_servidor())
                .map(|f| f.e.ruta.clone())
                .collect(),
            almacen: s.entorno.motores().store().clone(),
            recibo: s.entorno.junto_a_ajustes(RECIBO),
        }
    }

    /// Lo de las apps que hay. Bloquea.
    pub(crate) fn leer(&self) -> Tuyo {
        let leidas = self
            .casa
            .as_deref()
            .map(|c| motor::leer(c, &self.conocidos))
            .unwrap_or_default();
        self.con(leidas)
    }

    /// Lo de Libros y Podcasts. Bloquea hasta que se conteste a macOS.
    fn de_apple(&self) -> Tuyo {
        let leidas = self.casa.as_deref().map(motor::leer_de_apple);
        Tuyo {
            apple: true,
            ..self.con(leidas.unwrap_or_default())
        }
    }

    fn con(&self, leidas: Vec<motor::Leida>) -> Tuyo {
        let leidas = leidas
            .into_iter()
            .map(|(app, suyo)| {
                let suyo = suyo.map_err(undaload_engines::fallos::en_frase);
                (app, suyo.map(|d| self.con_sentido(d)))
            })
            .collect::<Vec<(App, Result<DeUna, String>)>>();
        let con_musica = leidas
            .iter()
            .any(|(_, d)| d.as_ref().is_ok_and(|d| !d.canciones.is_empty()));
        Tuyo {
            leidas,
            sabidos: traidos::sabidos(&self.almacen),
            oidas: if con_musica {
                self.almacen.oidas().unwrap_or_default()
            } else {
                HashMap::new()
            },
            antes: self
                .recibo
                .as_deref()
                .and_then(leer_recibo)
                .map(|r| (r.apps, r.cuando)),
            ..Tuyo::default()
        }
    }

    /// De lo que ya no está en su sitio, solo vale lo que su nombre dice qué es. De paso quedan leídos los nombres, que
    /// es lo que cuesta.
    fn con_sentido(&self, mut suyo: DeUna) -> DeUna {
        let conocidos: HashSet<&Path> = self.conocidos.iter().map(PathBuf::as_path).collect();
        let vale = |ruta: &Path| {
            let dicho = identificar(ruta).conocida();
            dicho || conocidos.contains(ruta) || ruta.is_absolute() && ruta.is_file()
        };
        let habia = suyo.puntos.len();
        suyo.puntos.retain(|p| vale(&p.ruta));
        suyo.sin_reconocer += habia - suyo.puntos.len();
        suyo.vistos.retain(|v| match &v.que {
            Que::Archivo(ruta) => vale(ruta),
            otra => vale(&con_nombre(otra, None)),
        });
        for c in &mut suyo.canciones {
            let hallada = c.ruta.take().and_then(|r| cancion_en(r, &conocidos));
            if let Some((ruta, tamano)) = hallada {
                (c.ruta, c.tamano) = (Some(ruta), tamano);
            }
        }
        suyo.carpeta = suyo.carpeta.take().and_then(|c| c.canonicalize().ok());
        suyo
    }
}

/// Una canción que sigue donde dice y se puede oír, y lo que mide. Con su ruta como la escribe el disco: las tildes de su
/// nombre pueden ir de dos maneras, y la Biblioteca la conoce por la suya.
fn cancion_en(ruta: PathBuf, conocidos: &HashSet<&Path>) -> Option<(PathBuf, u64)> {
    let ruta = if conocidos.contains(ruta.as_path()) {
        ruta
    } else {
        ruta.canonicalize().ok()?
    };
    let datos = ruta.metadata().ok().filter(std::fs::Metadata::is_file)?;
    // El recibo la guarda escrita.
    ruta.to_str()?;
    reproduccion::es_audio(&ruta).then_some((ruta, datos.len()))
}

/// Las carpetas que hay que añadir para que se vean esas canciones: lo primero que cuelga de donde su app guarda la
/// música o, si están en otro sitio, la suya. Nunca un disco entero ni la carpeta personal.
fn carpetas_de<'a>(
    canciones: impl Iterator<Item = &'a Path>,
    de_su_app: Option<&Path>,
) -> Vec<PathBuf> {
    let vale = |c: &PathBuf| c.components().count() > 3;
    let mut hay: BTreeSet<PathBuf> = BTreeSet::new();
    for ruta in canciones {
        let dentro = de_su_app.and_then(|c| {
            let primera = ruta.strip_prefix(c).ok()?.components().next()?;
            Some(c.join(primera)).filter(|x| x != ruta)
        });
        let suya = dentro.filter(vale);
        let suya = suya.or_else(|| Some(ruta.parent()?.to_owned()).filter(vale));
        hay.extend(suya);
    }
    let mut salen: Vec<PathBuf> = Vec::new();
    // En orden, la que contiene a otra va delante de ella.
    for c in hay {
        if salen.len() < MAX_CARPETAS && !salen.iter().any(|x| c.starts_with(x)) {
            salen.push(c);
        }
    }
    salen
}

/// El nombre que tendría su archivo: con él se reconoce el día que se tenga. `serie` es como se llama aquí.
fn con_nombre(que: &Que, serie: Option<&str>) -> PathBuf {
    let limpio = |t: &str| t.replace(['/', ':'], " ");
    PathBuf::from(match que {
        Que::Archivo(ruta) => return ruta.clone(),
        Que::Pelicula { titulo, año, .. } => match año {
            Some(año) => format!("{} ({año}).mkv", limpio(titulo)),
            None => format!("{}.mkv", limpio(titulo)),
        },
        Que::Episodio {
            serie: suya,
            temporada,
            episodio,
            ..
        } => format!(
            "{} S{temporada:02}E{episodio:02}.mkv",
            limpio(serie.unwrap_or(suya))
        ),
    })
}

/// Lo que ya hay aquí, puesto para buscar en ello.
struct Aqui<'a> {
    s: &'a State,
    /// De cada archivo de la Biblioteca, su descarga.
    archivos: HashMap<&'a Path, Option<&'a str>>,
    /// Las obras, por su número de IMDb y por cada uno de sus nombres.
    por_imdb: HashMap<&'a str, &'a str>,
    por_nombre: HashMap<(String, Option<u16>), &'a str>,
    /// Los archivos de cada obra.
    de_obra: HashMap<&'a str, Vec<&'a crate::biblioteca::Ficha>>,
}

impl<'a> Aqui<'a> {
    fn de(s: &'a State) -> Self {
        let mut suyo = Self {
            s,
            archivos: HashMap::new(),
            por_imdb: HashMap::new(),
            por_nombre: HashMap::new(),
            de_obra: HashMap::new(),
        };
        for f in s.biblioteca.fichas.iter() {
            suyo.archivos
                .insert(f.e.ruta.as_path(), f.e.descarga.as_deref());
            if let Some(o) = &f.obra {
                suyo.de_obra.entry(o.clave.as_str()).or_default().push(f);
            }
        }
        for (clave, averiguada) in &s.biblioteca.saber.averiguadas {
            let Averiguada::Una(d) = averiguada else {
                continue;
            };
            if !suyo.de_obra.contains_key(clave.as_str()) {
                continue;
            }
            if let Some(imdb) = &d.imdb {
                suyo.por_imdb.insert(imdb, clave);
            }
            let año = d.año.filter(|_| d.serie.is_none());
            for nombre in d.otros.iter().chain([&d.nombre]) {
                suyo.por_nombre.insert((formato::llano(nombre), año), clave);
            }
        }
        suyo
    }

    /// Con qué se apunta un archivo: el suyo de la Biblioteca o el que hay en el disco.
    fn id(&self, ruta: &Path) -> String {
        match self.archivos.get(ruta) {
            Some(Some(descarga)) => (*descarga).to_owned(),
            _ => format!("{SUYO}{}", ruta.display()),
        }
    }

    /// Qué archivo sería aquí lo que se vio. Aunque allí se llame «The Godfather», aquí es «El padrino».
    fn ruta_de(&self, que: &Que) -> PathBuf {
        let (nombre, año, imdb) = match que {
            Que::Archivo(ruta) => return ruta.clone(),
            Que::Pelicula { titulo, año, imdb } => (titulo, *año, imdb),
            Que::Episodio { serie, imdb, .. } => (serie, None, imdb),
        };
        let clave = imdb
            .as_deref()
            .and_then(|i| self.por_imdb.get(i))
            .or_else(|| self.por_nombre.get(&(formato::llano(nombre), año)));
        let suyos = clave.and_then(|c| self.de_obra.get(c));
        let Some(suyos) = suyos else {
            return con_nombre(que, None);
        };
        match que {
            Que::Episodio {
                temporada,
                episodio,
                ..
            } => {
                let este = suyos.iter().find(|f| {
                    let parte = identificar(&f.e.ruta).parte;
                    matches!(parte, Some(undaload_sources::publicacion::Numero::Episodios {
                        temporada: t, desde, hasta,
                    }) if t == *temporada && (desde..=hasta).contains(episodio))
                });
                let serie = suyos.first().and_then(|f| f.obra.as_ref());
                este.map_or_else(
                    || con_nombre(que, serie.map(|o| o.nombre())),
                    |f| f.e.ruta.clone(),
                )
            }
            _ => suyos
                .first()
                .map_or_else(|| con_nombre(que, None), |f| f.e.ruta.clone()),
        }
    }

    /// Qué archivo de aquí es una canción de allí y cuánto mide: el suyo o, si no está, uno que se llama igual, es del
    /// mismo artista y dura lo mismo.
    fn cancion(
        &self,
        c: &motor::Cancion,
        por_nombre: &HashMap<(String, String), Vec<usize>>,
    ) -> Option<(PathBuf, u64)> {
        if let Some(ruta) = &c.ruta {
            return Some((ruta.clone(), c.tamano));
        }
        let m = &self.s.musica;
        let clave = (formato::llano(&c.titulo), formato::llano(&c.artista));
        let suya = por_nombre.get(&clave)?.iter().find(|i| {
            let dura = m.indice.dicho.get(**i).map_or(0.0, |d| d.dura);
            c.duracion > 0.0 && dura > 0.0 && (dura - c.duracion).abs() <= HOLGURA
        })?;
        let pieza = &m.fichas.get(*suya)?.pieza;
        Some((pieza.ruta.clone(), pieza.tamano))
    }

    /// Lo de una biblioteca de música: de lo que aquí ya conste, vale lo que diga más.
    fn musica(&self, suyo: &DeUna, oidas: &HashMap<PathBuf, Cuenta>, lote: &mut Lote) {
        if suyo.canciones.is_empty() {
            return;
        }
        let m = &self.s.musica;
        let mut por_nombre: HashMap<(String, String), Vec<usize>> = HashMap::new();
        for (i, d) in m.indice.dicho.iter().enumerate() {
            if !d.titulo.is_empty() && !d.artista.is_empty() {
                let clave = (formato::llano(&d.titulo), formato::llano(&d.artista));
                por_nombre.entry(clave).or_default().push(i);
            }
        }
        let b = &self.s.biblioteca;
        let fichas: HashMap<&Path, &Ficha> = b
            .fichas
            .iter()
            .map(|f| (f.e.ruta.as_path(), f.as_ref()))
            .collect();
        let aqui: Vec<Option<(PathBuf, u64)>> = suyo
            .canciones
            .iter()
            .map(|c| self.cancion(c, &por_nombre))
            .collect();
        // Dos suyas pueden ser aquí el mismo archivo.
        let mut juntas: BTreeMap<&Path, (u64, motor::Cancion)> = BTreeMap::new();
        for (c, donde) in suyo.canciones.iter().zip(&aqui) {
            let Some((ruta, tamano)) = donde else {
                lote.musica.fuera += 1;
                continue;
            };
            let (_, suya) = juntas.entry(ruta).or_insert_with(|| (*tamano, c.clone()));
            suya.veces = suya.veces.max(c.veces);
            suya.ultima = suya.ultima.max(c.ultima);
            suya.estrellas = suya.estrellas.max(c.estrellas);
            suya.favorita |= c.favorita;
        }
        // Las que más han sonado, primero: son las que se nombran.
        let mut juntas: Vec<(&Path, (u64, motor::Cancion))> = juntas.into_iter().collect();
        juntas.sort_by_key(|(_, (_, c))| std::cmp::Reverse(c.veces));
        let nombrar = |nombres: &mut Vec<String>, c: &motor::Cancion| {
            if nombres.len() < 2 * NOMBRADOS {
                nombres.push(c.titulo.clone());
            }
        };
        let hay = &mut lote.musica;
        for (ruta, (tamano, c)) in &juntas {
            let ficha = fichas.get(ruta).copied();
            let habia = m
                .ficha(ruta)
                .map(|x| (x.oida.veces, x.oida.ultima))
                .or_else(|| oidas.get(*ruta).copied())
                .unwrap_or_default();
            let pasa = (habia.0.max(c.veces), habia.1.max(c.ultima));
            if pasa != habia {
                hay.oidas.push((ruta.to_path_buf(), habia, pasa));
                nombrar(&mut hay.nombres[0], c);
            } else if c.veces > 0 {
                lote.ya += 1;
            }
            if c.favorita && (ficha.is_some_and(|f| f.e.favorito) || m.se_espera(ruta)) {
                lote.ya += 1;
            } else if c.favorita {
                hay.favoritas.push(ruta.to_path_buf());
                nombrar(&mut hay.nombres[1], c);
            }
            let Some(estrellas) = c.estrellas else {
                continue;
            };
            match corregir::clave_y_estrellas(self.s, ficha, ruta, *tamano) {
                (_, Some(_)) => lote.ya += 1,
                (clave, None) => {
                    hay.estrellas.push((clave, estrellas));
                    nombrar(&mut hay.nombres[2], c);
                }
            }
        }
        for l in &suyo.listas {
            let suyas = l.canciones.iter().filter_map(|i| aqui.get(*i)?.as_ref());
            let rutas: Vec<PathBuf> = suyas.map(|(r, _)| r.clone()).collect();
            if rutas.is_empty() {
                continue;
            }
            let otro = format!("{} ({})", l.nombre, suyo.app.nombre());
            let de_aqui = |nombre: &str| m.listas.iter().find(|x| x.nombre == nombre);
            let igual = |nombre: &str| {
                de_aqui(nombre).is_some_and(|x| x.reglas.is_none() && x.rutas == rutas)
            };
            if igual(&l.nombre) || igual(&otro) {
                lote.ya += 1;
                continue;
            }
            // La que aquí se llama igual y lleva otras se queda como está.
            let nombre = match de_aqui(&l.nombre) {
                Some(_) => otro,
                None => l.nombre.clone(),
            };
            hay.listas.push((nombre, rutas));
        }
        let sin_ver = juntas
            .iter()
            .map(|(ruta, _)| *ruta)
            .filter(|r| !fichas.contains_key(r) && !crate::biblioteca::se_mira(b, r));
        hay.carpetas = carpetas_de(sin_ver, suyo.carpeta.as_deref());
    }

    fn lote(&self, suyo: &DeUna, sabidos: &HashSet<i64>, oidas: &HashMap<PathBuf, Cuenta>) -> Lote {
        let mut lote = Lote::nuevo(suyo.app);
        self.musica(suyo, oidas, &mut lote);
        lote.sin_reconocer = suyo.sin_reconocer;
        let mut miradas: HashMap<String, Mirada> = HashMap::new();
        let mut vistos: HashMap<String, Visto> = HashMap::new();
        for p in &suyo.puntos {
            self.punto(p, &mut lote, &mut miradas, &mut vistos);
        }
        for v in &suyo.vistos {
            self.visto(&self.ruta_de(&v.que), v.cuando, &mut lote, &mut vistos);
        }
        for o in &suyo.oidos {
            let publicacion = Publicacion {
                pagina: o.url.clone(),
                titulo: o.titulo.clone(),
                de_audio: true,
                duracion: o.duracion,
                adulta: false,
                directo: None,
                episodio: true,
            };
            let mirada = Mirada {
                obra: publicacion.obra(),
                titulo: o.titulo.clone(),
                segundo: o.segundo,
                duracion: o.duracion,
                de_audio: true,
                cuando: o.cuando,
                ..Mirada::default()
            };
            if o.segundo >= continuar::MINIMO {
                self.mirada(mirada, &mut lote, &mut miradas);
            }
        }
        lote.miradas = miradas.into_values().collect();
        lote.miradas
            .sort_by(|a, b| b.cuando.cmp(&a.cuando).then_with(|| a.obra.cmp(&b.obra)));
        lote.vistos = vistos.into_iter().collect();
        lote.vistos
            .sort_by(|(a, x), (b, y)| y.cuando.cmp(&x.cuando).then_with(|| a.cmp(b)));
        for libro in &suyo.libros {
            let (traido, ya) = traidos::preparar(suyo.app.nombre(), libro, color, sabidos);
            lote.ya += ya;
            lote.libros.extend(traido);
        }
        let seguidos = &self.s.musica.podcast.seguidos;
        for p in &suyo.programas {
            if seguidos.iter().any(|x| x.url == p.canal) {
                lote.ya += 1;
                continue;
            }
            lote.programas.push(Seguido {
                url: p.canal.clone(),
                titulo: p.titulo.clone(),
                autor: p.autor.clone(),
                imagen: p.imagen.clone(),
                ..Seguido::default()
            });
        }
        lote
    }

    fn punto(
        &self,
        p: &Punto,
        lote: &mut Lote,
        miradas: &mut HashMap<String, Mirada>,
        vistos: &mut HashMap<String, Visto>,
    ) {
        let de_audio = reproduccion::Clase::de(&p.ruta) == Some(reproduccion::Clase::Audio);
        let corta = de_audio && p.duracion.is_none_or(|d| d < continuar::AUDIO_LARGO);
        // Una canción se vuelve a oír entera, y asomarse unos segundos no es haber empezado.
        if corta || p.segundo < continuar::MINIMO {
            return;
        }
        if p.duracion
            .is_some_and(|d| continuar::en_los_creditos(p.segundo, d))
        {
            self.visto(&p.ruta, p.cuando, lote, vistos);
            return;
        }
        let id = self.id(&p.ruta);
        let dicho = self.s.vistos.dicho(&clave_de_visto(&id, &p.ruta));
        if dicho.is_some_and(|v| v.visto) {
            // Aquí ya consta vista: a medias parecería que no.
            lote.ya += 1;
            return;
        }
        let identidad = identificar(&p.ruta);
        let esta = self.archivos.contains_key(p.ruta.as_path()) || p.ruta.is_absolute();
        let en_su_torrent = |d: &&continuar::Dentro| p.ruta.ends_with(&d.ruta);
        let dentro = self.s.continuar.dentro.get(&id);
        let mirada = Mirada {
            obra: identidad.obra(&id),
            indice: dentro
                .and_then(|d| d.iter().find(en_su_torrent))
                .map_or_else(|| indice_en_su_carpeta(&p.ruta), |d| d.indice),
            ruta: p.ruta.to_string_lossy().into_owned(),
            titulo: titulo_de(&p.ruta),
            segundo: p.segundo,
            duracion: p.duracion,
            de_audio,
            adulta: continuar::es_adulta(self.s, &id, &p.ruta),
            cuando: p.cuando,
            oculta: false,
            descarga: esta.then_some(id),
        };
        self.mirada(mirada, lote, miradas);
    }

    /// De cada obra vale lo último que se vio allí, y solo si lleva más lejos que lo de aquí.
    fn mirada(&self, m: Mirada, lote: &mut Lote, miradas: &mut HashMap<String, Mirada>) {
        let aqui = self.s.continuar.miradas().get(&m.obra);
        if !aporta(&m, aqui) {
            lote.ya += 1;
            return;
        }
        if miradas.get(&m.obra).is_none_or(|a| a.cuando < m.cuando) {
            miradas.insert(m.obra.clone(), m);
        }
    }

    /// Lo que la persona ha dicho aquí, sea que sí o que no, no se toca.
    fn visto(
        &self,
        ruta: &Path,
        cuando: i64,
        lote: &mut Lote,
        vistos: &mut HashMap<String, Visto>,
    ) {
        let id = self.id(ruta);
        let clave = clave_de_visto(&id, ruta);
        if self.s.vistos.dicho(&clave).is_some() {
            lote.ya += 1;
            return;
        }
        let nuevo = Visto {
            visto: true,
            cuando,
            titulo: titulo_de(ruta),
            ruta: ruta.to_owned(),
            descarga: (!id.starts_with(SUYO)).then(|| id.clone()),
            adulto: continuar::es_adulta(self.s, &id, ruta),
        };
        let suyo = vistos.entry(clave).or_insert_with(|| nuevo.clone());
        if suyo.cuando < cuando {
            *suyo = nuevo;
        }
    }
}

/// ¿Dice algo que aquí no se sepa? Es más nuevo y lleva más lejos.
pub(crate) fn aporta(m: &Mirada, aqui: Option<&Mirada>) -> bool {
    aqui.is_none_or(|a| a.cuando < m.cuando && continuar::mas_adelante(m, a))
}

fn titulo_de(ruta: &Path) -> String {
    let suya = identificar(ruta);
    match &suya.capitulo {
        Some(c) => format!("{} · {c}", suya.titulo),
        None => suya.titulo.clone(),
    }
}

fn color(tinta: Tinta) -> usize {
    match tinta {
        Tinta::Verde | Tinta::Azul => 0,
        Tinta::Amarillo => 1,
        Tinta::Rojo => 2,
        Tinta::Morado => 3,
    }
}

/// Convierte lo leído en lo que se traería: solo lo que aquí no está.
pub(crate) fn preparar(s: &State, tuyo: &mut Tuyo) {
    if tuyo.leidas.is_empty() {
        return;
    }
    let aqui = Aqui::de(s);
    for (app, suyo) in std::mem::take(&mut tuyo.leidas) {
        match suyo {
            Ok(suyo) => {
                let lote = aqui.lote(&suyo, &tuyo.sabidos, &tuyo.oidas);
                if !lote.vacio() || lote.se_queda().is_some() {
                    tuyo.lotes.push(lote);
                }
            }
            Err(motivo) => tuyo.fallos.push((app, motivo)),
        }
    }
}

/// ¿Hay algo elegido que traer?
pub(crate) fn hay_que_traer(tuyo: &Tuyo) -> bool {
    tuyo.lotes.iter().any(|l| l.elegido && !l.vacio())
}

fn hallado(s: &mut State) -> Option<&mut EnOtros> {
    match &mut s.dialogo {
        Some(Dialogo::Traer(Traida::Hallado(hay))) => Some(hay),
        _ => None,
    }
}

/// Elige o deja fuera uno de los programas de descargas.
pub fn alternar_programa(s: &mut State, nombre: &'static str) {
    if let Some(hay) = hallado(s)
        && !hay.fuera.remove(nombre)
    {
        hay.fuera.insert(nombre);
    }
}

pub fn alternar(s: &mut State, i: usize) {
    if let Some(lote) = hallado(s).and_then(|h| h.tuyo.lotes.get_mut(i)) {
        lote.elegido = !lote.elegido;
    }
}

/// Mira también en Libros y Podcasts de Apple: macOS pregunta por cada una.
pub fn mirar_en_apple(s: &mut State) {
    anadir(s, |lectura| Ok(lectura.de_apple()));
}

/// Lo que da otra app en un archivo, la carpeta de un lector de libros o la de un eMule.
pub fn elegir(_: &mut State, tx: &mut Tx) {
    let opciones = rune::FileDialogOptions {
        allow_directories: true,
        confirm_label: Some(t!("Elegir").to_owned()),
        ..rune::FileDialogOptions::default()
    };
    tx.open_file(opciones, |s: &mut State, dicho, _: &mut Tx| match dicho {
        Ok(Some(ruta)) => de_un_archivo(s, ruta),
        Ok(None) => {}
        Err(e) => runtime::sin_selector(s, &e, t!("archivos")),
    });
}

/// Abre el cuadro con lo que hay en un archivo de los que dan otras apps.
pub(crate) fn abrir_archivo(s: &mut State, ruta: PathBuf) {
    s.abrir(Dialogo::Traer(Traida::Hallado(EnOtros::default())));
    de_un_archivo(s, ruta);
}

fn de_un_archivo(s: &mut State, ruta: PathBuf) {
    if ruta.is_dir() && undaload_engines::emule::examinar(&ruta).is_ok() {
        crate::torrents::elegida_la_de_emule(s, ruta);
        return;
    }
    anadir(s, move |lectura| {
        let suyo = motor::de_un_archivo(&ruta)?;
        let app = suyo.app;
        Ok(lectura.con(vec![(app, Ok(suyo))]))
    });
}

/// Lee algo más y lo suma a lo que ya se ve en el cuadro.
fn anadir(
    s: &mut State,
    leer: impl FnOnce(&Lectura) -> undaload_engines::Result<Tuyo> + Send + 'static,
) {
    let Some(hay) = hallado(s) else { return };
    let mut hay = hay.clone();
    let lectura = Lectura::nueva(s);
    s.abrir(Dialogo::Traer(Traida::Mirando));
    let buzon = s.entorno.buzon();
    s.entorno.runtime.spawn_blocking(move || {
        hay.fallo = None;
        match leer(&lectura) {
            Ok(nuevo) => {
                // Mirar otra vez la misma app no la repite.
                let apps: Vec<App> = nuevo.leidas.iter().map(|(a, _)| *a).collect();
                hay.tuyo.lotes.retain(|l| !apps.contains(&l.app));
                hay.tuyo.fallos.retain(|(a, _)| !apps.contains(a));
                hay.tuyo.leidas = nuevo.leidas;
                hay.tuyo.sabidos = nuevo.sabidos;
                hay.tuyo.oidas = nuevo.oidas;
                hay.tuyo.antes = nuevo.antes;
                hay.tuyo.apple |= nuevo.apple;
            }
            Err(e) => hay.fallo = Some(undaload_engines::fallos::en_frase(e)),
        }
        buzon.enviar(Evento::Examinado(hay));
    });
}

fn leer_recibo(ruta: &Path) -> Option<Recibo> {
    guardado::leer(ruta, |b| serde_json::from_slice(b).ok())
}

/// Lo que se ha traído de cada app, dicho.
pub(crate) type Dicho = Vec<(App, Vec<Renglon>)>;

/// Pone aquí lo elegido. Lo de los libros se guarda aparte: es lo último que devuelve.
fn poner(s: &mut State, tuyo: &Tuyo) -> (Recibo, Dicho, Vec<traidos::Traido>) {
    let mut recibo = Recibo {
        cuando: crate::consultor::ahora(),
        ..Recibo::default()
    };
    let mut dicho = Vec::new();
    let mut libros = Vec::new();
    for lote in tuyo.lotes.iter().filter(|l| l.elegido && !l.vacio()) {
        dicho.push((lote.app, lote.renglones()));
        recibo.apps.push(lote.app.nombre().to_owned());
        for m in &lote.miradas {
            // Dos apps pueden traer lo mismo: queda lo que lleve más lejos.
            let habia = s.continuar.miradas().get(&m.obra).cloned();
            if aporta(m, habia.as_ref()) {
                continuar::poner(s, m.clone());
                recibo.apuntar(m.clone(), habia);
            }
        }
        let nuevos: Vec<(String, Visto)> = lote
            .vistos
            .iter()
            .filter(|(clave, _)| s.vistos.dicho(clave).is_none())
            .cloned()
            .collect();
        crate::vistos::poner(
            s,
            nuevos
                .iter()
                .map(|(c, v)| (c.clone(), Some(v.clone())))
                .collect(),
        );
        recibo
            .vistos
            .extend(nuevos.into_iter().map(|(c, v)| (c, v, None)));
        for x in &lote.libros {
            recibo.libros.push(x.clave.clone());
            recibo.subrayados.extend(&x.ids);
            libros.push(x.clone());
        }
        recibo
            .programas
            .extend(podcast::seguir_todos(s, lote.programas.clone()));
        poner_musica(s, &lote.musica, &mut recibo);
    }
    (recibo, dicho, libros)
}

/// Pone lo de la música. Las carpetas, lo último: al mirarlas llegan canciones que ya encuentran lo suyo.
fn poner_musica(s: &mut State, m: &DeMusica, recibo: &mut Recibo) {
    // Mientras se miraba qué traer ha podido sonar una, o ha podido ponerle estrellas: manda lo de aquí, y lo demás se trae igual.
    let sigue_igual = |(ruta, antes, _): &&(PathBuf, Cuenta, Cuenta)| {
        let suya = s.musica.ficha(ruta);
        suya.is_none_or(|c| (c.oida.veces, c.oida.ultima) == *antes)
    };
    let oidas: Vec<_> = m.oidas.iter().filter(sigue_igual).cloned().collect();
    musica::cambiar_cuentas(s, oidas.clone());
    recibo.oidas.extend(oidas);
    musica::favoritas_de_otra(s, &m.favoritas, true);
    recibo.favoritas.extend(m.favoritas.iter().cloned());
    let sin_estrellas = |(clave, _): &&(String, u8)| {
        let suya = s.biblioteca.saber.apuntadas.get(clave);
        suya.is_none_or(|a| a.estrellas.is_none())
    };
    let nuevas: Vec<_> = m.estrellas.iter().filter(sin_estrellas).cloned().collect();
    let estrellas: Vec<_> = nuevas
        .iter()
        .map(|(clave, n)| (clave.clone(), None, Some(*n)))
        .collect();
    corregir::traer_estrellas(s, &estrellas);
    recibo.estrellas.extend(nuevas);
    let nuevas = m.listas.iter().map(|(nombre, rutas)| Lista {
        nombre: nombre.clone(),
        rutas: rutas.clone(),
        ..Lista::default()
    });
    listas::guardar_todas(s, nuevas.collect());
    recibo.listas.extend(m.listas.iter().cloned());
    if !m.carpetas.is_empty() {
        acciones::anadir_carpetas(s, m.carpetas.clone());
        recibo.carpetas.extend(m.carpetas.iter().cloned());
    }
}

/// ¿Está en la base lo que se ha traído de música?
fn esta_la_musica(almacen: &Store, recibo: &Recibo) -> undaload_engines::Result<bool> {
    if !recibo.oidas.is_empty() {
        let hay = almacen.oidas()?;
        if (recibo.oidas.iter()).any(|(ruta, _, puesta)| hay.get(ruta) != Some(puesta)) {
            return Ok(false);
        }
    }
    if !recibo.estrellas.is_empty() {
        let hay: HashMap<String, Option<u8>> = almacen
            .obras()?
            .into_iter()
            .map(|a| (a.clave, a.estrellas))
            .collect();
        if (recibo.estrellas.iter()).any(|(clave, n)| hay.get(clave) != Some(&Some(*n))) {
            return Ok(false);
        }
    }
    if recibo.listas.is_empty() {
        return Ok(true);
    }
    let hay = almacen.listas()?;
    Ok((recibo.listas.iter())
        .all(|(nombre, rutas)| hay.iter().any(|l| l.nombre == *nombre && l.rutas == *rutas)))
}

/// Cuando acabe de guardarse, si ha podido ser.
pub(crate) type Guardandose = oneshot::Receiver<Result<(), String>>;

/// Trae lo elegido. Se ve en el acto; hasta que no esté guardado no se da por traído, y si no se puede, se deja todo
/// como estaba. Devuelve lo que se ha traído, dicho.
pub(crate) fn traer(s: &mut State, tuyo: &Tuyo) -> (Dicho, Guardandose) {
    let (avisar, espera) = oneshot::channel();
    let (recibo, dicho, libros) = poner(s, tuyo);
    if dicho.is_empty() {
        let _ = avisar.send(Ok(()));
        return (dicho, espera);
    }
    let ruta = s.entorno.junto_a_ajustes(RECIBO);
    let almacen = s.entorno.motores().store().clone();
    let buzon = s.entorno.buzon();
    s.entorno.en_fila(move || {
        let fin = guardar(&almacen, ruta.as_deref(), &libros, &recibo)
            .map_err(undaload_engines::fallos::en_frase);
        buzon.enviar(Evento::DeOtras(match &fin {
            Ok(()) => Noticia::Guardado,
            Err(_) => Noticia::SinGuardar(Box::new(recibo)),
        }));
        let _ = avisar.send(fin);
    });
    (dicho, espera)
}

/// Guarda los libros y el recibo, y comprueba que lo demás, que se ha escrito antes por la misma fila, está en la base.
/// O todo o nada: si algo falla, los libros vuelven a estar como estaban.
fn guardar(
    almacen: &Store,
    ruta: Option<&Path>,
    libros: &[traidos::Traido],
    recibo: &Recibo,
) -> undaload_engines::Result<()> {
    let mut habia = Vec::new();
    let mut escribir = || -> undaload_engines::Result<()> {
        for x in libros {
            habia.push((x, almacen.apuntes(&x.clave)?));
            traidos::guardar(almacen, x)?;
        }
        let miradas = almacen.miradas()?;
        let vistos = almacen.vistos()?;
        let estan = recibo
            .miradas
            .iter()
            .all(|(puesta, _)| miradas.iter().any(|m| misma(m, puesta)))
            && (recibo.vistos.iter()).all(|(clave, v, _)| vistos.get(clave) == Some(v))
            && esta_la_musica(almacen, recibo)?;
        if !estan {
            return Err(t!("no se han podido guardar los cambios").into());
        }
        let Some(ruta) = ruta else { return Ok(()) };
        // Lo último: con él escrito, está todo y se puede quitar.
        let junto = match leer_recibo(ruta) {
            Some(antes) => antes.y(recibo.clone()),
            None => recibo.clone(),
        };
        guardado::guardar_con_anterior(ruta, &serde_json::to_vec(&junto)?)
    };
    let fin = escribir();
    if fin.is_err() {
        for (x, antes) in habia {
            if let Err(e) = almacen.guardar_apuntes(&x.clave, antes.as_deref(), x.cuando) {
                undaload_sistema::diario::anotar("de otras", e);
            }
        }
    }
    fin
}

/// Lo último que se trajo ya no se puede deshacer, o se va a volver a poner.
fn olvidar_la_vuelta(s: &mut State) {
    s.biblioteca
        .vueltas
        .retain(|v| !matches!(v, Vuelta::DeOtras));
}

impl Recibo {
    /// Apunta por dónde se va ahora con una obra y lo que había. Si lo que había también se trajo, lo de antes de eso.
    fn apuntar(&mut self, puesta: Mirada, habia: Option<Mirada>) {
        let suya = self.miradas.iter_mut().find(|(m, _)| m.obra == puesta.obra);
        match suya {
            Some((antes, _)) if habia.as_ref().is_some_and(|h| misma(h, antes)) => *antes = puesta,
            // Entre tanto se vio aquí: lo de antes es eso.
            Some(todo) => *todo = (puesta, habia),
            None => self.miradas.push((puesta, habia)),
        }
    }

    /// Lo traído otro día y lo de ahora, juntos: de cada cosa, lo que había antes del primero.
    fn y(mut self, nuevo: Self) -> Self {
        for (puesta, habia) in nuevo.miradas {
            self.apuntar(puesta, habia);
        }
        self.vistos.extend(nuevo.vistos);
        self.libros.extend(nuevo.libros);
        self.subrayados.extend(nuevo.subrayados);
        self.programas.extend(nuevo.programas);
        self.oidas.extend(nuevo.oidas);
        self.favoritas.extend(nuevo.favoritas);
        self.estrellas.extend(nuevo.estrellas);
        self.listas.extend(nuevo.listas);
        self.carpetas.extend(nuevo.carpetas);
        for app in nuevo.apps {
            if !self.apps.contains(&app) {
                self.apps.push(app);
            }
        }
        self.cuando = nuevo.cuando;
        self
    }
}

/// ¿Sigue igual que se dejó? Un número con decimales puede volver del disco con el último cambiado.
fn misma(una: &Mirada, otra: &Mirada) -> bool {
    una.obra == otra.obra
        && una.cuando == otra.cuando
        && una.ruta == otra.ruta
        && (una.segundo - otra.segundo).abs() < 0.01
}

/// Quita todo lo que se trajo. Lo que ha cambiado desde entonces se queda.
pub fn quitar(s: &mut State) {
    olvidar_la_vuelta(s);
    let ruta = s.entorno.junto_a_ajustes(RECIBO);
    let almacen = s.entorno.motores().store().clone();
    let buzon = s.entorno.buzon();
    // Detrás de lo que aún se esté guardando.
    s.entorno.en_fila(move || {
        let recibo = ruta.as_deref().and_then(leer_recibo);
        if let Some(r) = &recibo
            && let Err(e) = traidos::quitar(&almacen, &r.libros, &r.subrayados)
        {
            // El recibo se queda: se puede volver a intentar.
            let motivo = undaload_engines::fallos::en_frase(e);
            buzon.enviar(Evento::DeOtras(Noticia::NoSeQuita(motivo)));
            return;
        }
        if let Some(ruta) = &ruta {
            // Con el de antes, que si no volvería.
            for cual in [ruta.clone(), guardado::anterior(ruta)] {
                if let Err(e) = std::fs::remove_file(cual)
                    && e.kind() != std::io::ErrorKind::NotFound
                {
                    undaload_sistema::diario::anotar("de otras", e);
                }
            }
        }
        buzon.enviar(Evento::DeOtras(Noticia::Quitar(recibo.map(Box::new))));
    });
}

fn devolver(s: &mut State, recibo: Option<Recibo>) {
    let Some(recibo) = recibo else {
        s.avisar(Tono::Bien, t!("No hay nada que quitar"));
        return;
    };
    let suyo = recibo.apps.join(", ");
    dejar_como_estaba(s, recibo);
    if matches!(s.dialogo, Some(Dialogo::Traer(_))) {
        s.dialogo = None;
    }
    s.avisar(Tono::Bien, tf!("Quitado lo que trajiste de {suyo}"));
}

/// Vuelve lo que había, menos donde haya cambiado algo desde entonces.
fn dejar_como_estaba(s: &mut State, recibo: Recibo) {
    // El libro que se esté leyendo tiene los suyos a mano: si no los suelta, los volvería a guardar.
    traidos::soltar_en_el_abierto(s, &recibo.subrayados);
    for (puesta, habia) in recibo.miradas {
        let sigue = s.continuar.miradas().get(&puesta.obra);
        if sigue.is_some_and(|m| misma(m, &puesta)) {
            continuar::dejar_como(s, &puesta.obra, habia);
        }
    }
    let vuelven = recibo
        .vistos
        .into_iter()
        .filter(|(clave, puesto, _)| s.vistos.dicho(clave) == Some(puesto))
        .map(|(clave, _, habia)| (clave, habia))
        .collect();
    crate::vistos::poner(s, vuelven);
    podcast::dejar_todos(s, &recibo.programas);
    // De lo último a lo primero: si se trajo dos veces, así se llega a lo que había.
    let oidas = recibo.oidas.into_iter().rev();
    musica::cambiar_cuentas(
        s,
        oidas.map(|(r, habia, puesta)| (r, puesta, habia)).collect(),
    );
    musica::favoritas_de_otra(s, &recibo.favoritas, false);
    let estrellas = recibo.estrellas.into_iter();
    let estrellas: Vec<_> = estrellas.map(|(c, n)| (c, Some(n), None)).collect();
    corregir::traer_estrellas(s, &estrellas);
    listas::quitar_las_traidas(s, recibo.listas);
    for carpeta in &recibo.carpetas {
        if s.biblioteca.carpetas.iter().any(|(c, _)| c == carpeta) {
            acciones::quitar_carpeta(s, carpeta);
        }
    }
}

/// Lo que se traería, para las escenas y las pruebas.
pub(crate) fn de_muestra(s: &State) -> Tuyo {
    let punto = |ruta: &str, segundo, duracion, cuando| Punto {
        ruta: ruta.into(),
        segundo,
        duracion: Some(duracion),
        cuando,
    };
    let visto = |que, cuando| motor::Visto { que, cuando };
    let raya = |dice: &str, tinta| motor::Subrayado {
        dice: dice.to_owned(),
        nota: String::new(),
        tinta,
        cuando: 1_766_000_000,
    };
    let libro = |titulo: &str, autor: &str, parte, subrayados| Libro {
        titulo: titulo.to_owned(),
        autor: autor.to_owned(),
        ruta: None,
        parte,
        subrayados,
    };
    let leidas = vec![
        DeUna {
            puntos: vec![
                punto("/v/Silo S01E03 1080p.mkv", 1_390.0, 2_900.0, 1_766_600_000),
                punto("/v/Metropolis (1927).mkv", 3_100.0, 9_180.0, 1_766_500_000),
                punto("/v/Nosferatu (1922).mkv", 800.0, 5_640.0, 1_766_400_000),
                punto("/v/The General (1926).mkv", 900.0, 4_700.0, 1_766_300_000),
            ],
            sin_reconocer: 2,
            ..DeUna::nueva(App::Iina)
        },
        DeUna {
            vistos: (1..=9)
                .map(|episodio| {
                    let que = Que::Episodio {
                        serie: "Silo".to_owned(),
                        imdb: None,
                        temporada: 1,
                        episodio,
                    };
                    visto(que, 1_765_000_000 + i64::from(episodio) * 86_400)
                })
                .collect(),
            ..DeUna::nueva(App::Trakt)
        },
        DeUna {
            libros: vec![
                libro(
                    "Los pazos de Ulloa",
                    "Emilia Pardo Bazán",
                    Some(0.4),
                    vec![
                        raya(
                            "Por más que el jinete trataba de sofrenarlo",
                            Tinta::Amarillo,
                        ),
                        raya("iba el jinete colorado, no como un pimiento", Tinta::Azul),
                    ],
                ),
                libro(
                    "Don Quijote de la Mancha",
                    "Miguel de Cervantes Saavedra",
                    None,
                    vec![raya("En un lugar de la Mancha", Tinta::Rojo)],
                ),
            ],
            ..DeUna::nueva(App::Calibre)
        },
    ];
    let mut tuyo = Tuyo {
        leidas: leidas.into_iter().map(|d| (d.app, Ok(d))).collect(),
        ..Tuyo::default()
    };
    preparar(s, &mut tuyo);
    tuyo
}

/// Lo que se traería de Apple Music, para la escena y las pruebas: una lista, lo que dice de tres canciones que están y una
/// que solo suena en ella.
pub(crate) fn de_muestra_de_musica(s: &State) -> Tuyo {
    let cancion = |titulo: &str, ruta: Option<&str>, veces, estrellas| motor::Cancion {
        titulo: titulo.to_owned(),
        artista: "Orquesta de la Bahía".to_owned(),
        duracion: 184.0,
        ruta: ruta.map(PathBuf::from),
        tamano: 4_000_000,
        veces,
        ultima: 1_766_000_000,
        estrellas,
        favorita: veces > 20,
    };
    let casa = "/Users/ana/Music/Music/Media.localized";
    let suya = |archivo: &str| format!("{casa}/Music/Orquesta de la Bahía/Mareas/{archivo}");
    let suyo = DeUna {
        canciones: vec![
            cancion("Pleamar", Some(&suya("01 Pleamar.m4a")), 48, Some(5)),
            cancion("Bajamar", Some(&suya("02 Bajamar.m4a")), 31, Some(4)),
            cancion("Resaca", Some(&suya("03 Resaca.m4a")), 7, None),
            cancion("Solo en la suya", None, 12, None),
        ],
        listas: vec![
            motor::ListaDeMusica {
                nombre: "Para el coche".to_owned(),
                canciones: vec![1, 0, 3],
            },
            motor::ListaDeMusica {
                nombre: "Domingo por la mañana".to_owned(),
                canciones: vec![2],
            },
        ],
        carpeta: Some(casa.into()),
        ..DeUna::nueva(App::AppleMusic)
    };
    let mut tuyo = Tuyo {
        leidas: vec![(App::AppleMusic, Ok(suyo))],
        ..Tuyo::default()
    };
    preparar(s, &mut tuyo);
    tuyo
}

#[cfg(test)]
mod pruebas;
