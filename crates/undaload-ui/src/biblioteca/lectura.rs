//! Qué es cada archivo de la Biblioteca, leído de su nombre y de la carpeta en la que está. Cuesta, así que
//! se hace una vez, fuera del hilo de la interfaz, y se guarda en el índice.

use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use undaload_engines::biblioteca::datos::Datos;
use undaload_engines::control::TipoContenido;
use undaload_engines::politica::TipoArchivo;
use undaload_estampas::Obra;
use undaload_sources::Category;
use undaload_sources::comic;

use super::obras::{Leida, Parte};
use crate::continuar;
use crate::icons;
use crate::obra;
use crate::visor::Especie;

/// Cambia cuando cambia cómo se lee: lo guardado antes se vuelve a leer.
const VERSION: u8 = 8;

/// En qué apartado de la Biblioteca va.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Clase {
    Peliculas,
    Series,
    /// Los que no se sabe que sean ni una cosa ni otra.
    Videos,
    Musica,
    Comics,
    Libros,
    Imagenes,
    Juegos,
    Programas,
    /// Las que se llevan a un móvil o una tableta.
    Android,
    Modelos,
    Documentos,
    /// Para crear: texturas, objetos en 3D, tipos de letra, partituras MIDI…
    Recursos,
    Otros,
}

impl Clase {
    /// Todas, en el orden de serie del lateral.
    pub const TODAS: [Self; 14] = [
        Self::Peliculas,
        Self::Series,
        Self::Videos,
        Self::Musica,
        Self::Comics,
        Self::Libros,
        Self::Imagenes,
        Self::Juegos,
        Self::Programas,
        Self::Android,
        Self::Modelos,
        Self::Documentos,
        Self::Recursos,
        Self::Otros,
    ];

    /// Con qué nombre se recuerda.
    pub fn id(self) -> &'static str {
        match self {
            Self::Peliculas => "peliculas",
            Self::Series => "series",
            Self::Videos => "videos",
            Self::Musica => "musica",
            Self::Comics => "comics",
            Self::Libros => "libros",
            Self::Imagenes => "imagenes",
            Self::Juegos => "juegos",
            Self::Programas => "programas",
            Self::Android => "android",
            Self::Recursos => "recursos",
            Self::Modelos => "modelos",
            Self::Documentos => "documentos",
            Self::Otros => "otros",
        }
    }

    pub fn de_id(id: &str) -> Option<Self> {
        Self::TODAS.into_iter().find(|c| c.id() == id)
    }

    /// Nombre del apartado, y de su carpeta al ordenar.
    pub fn titulo(self) -> &'static str {
        match self {
            Self::Peliculas => t!("Películas"),
            Self::Series => t!("Series"),
            Self::Videos => t!("Vídeos"),
            Self::Musica => t!("Música"),
            Self::Comics => t!("Cómics"),
            Self::Libros => t!("Libros"),
            Self::Imagenes => t!("Imágenes"),
            Self::Juegos => t!("Juegos"),
            Self::Programas => t!("Programas"),
            Self::Android => t!("Apps de Android"),
            Self::Recursos => t!("Recursos"),
            Self::Modelos => t!("Modelos"),
            Self::Documentos => t!("Documentos"),
            Self::Otros => t!("Otros"),
        }
    }

    /// Lo que se dice de uno solo.
    pub fn uno(self) -> &'static str {
        match self {
            Self::Peliculas => t!("Película"),
            Self::Series => t!("Serie"),
            Self::Videos => t!("Vídeo"),
            Self::Musica => t!("Música"),
            Self::Comics => t!("Cómic"),
            Self::Libros => t!("Libro"),
            Self::Imagenes => t!("Imagen"),
            Self::Juegos => t!("Juego"),
            Self::Programas => t!("Programa"),
            Self::Android => t!("App de Android"),
            Self::Recursos => t!("Recurso"),
            Self::Modelos => t!("Modelo"),
            Self::Documentos => t!("Documento"),
            Self::Otros => t!("Otro"),
        }
    }

    /// Cómo se cuentan los que van dentro de un grupo.
    pub fn cuenta(self, n: usize) -> String {
        let (uno, varios) = match self {
            Self::Series => (
                t!("capítulo"; "de una serie"),
                t!("capítulos"; "de una serie"),
            ),
            Self::Musica => (t!("canción"), t!("canciones")),
            Self::Comics => (t!("número"), t!("números")),
            Self::Imagenes => (t!("foto"), t!("fotos")),
            _ => (t!("archivo"), t!("archivos")),
        };
        let cuantos = crate::formato::cantidad(n as u64);
        format!("{cuantos} {}", if n == 1 { uno } else { varios })
    }

    /// ¿Lo que cuenta [`Self::cuenta`] va en femenino?
    pub fn cuenta_en_femenino(self) -> bool {
        matches!(self, Self::Musica | Self::Imagenes)
    }

    pub fn icono(self) -> &'static rune::Icon {
        match self {
            Self::Peliculas => &icons::PELICULA,
            Self::Series => &icons::SERIE,
            Self::Videos => &icons::VIDEO,
            Self::Musica => &icons::MUSICA,
            Self::Comics => &icons::COMIC,
            Self::Libros => &icons::LIBRO,
            Self::Imagenes => &icons::IMAGEN,
            Self::Juegos => &icons::JUEGO,
            Self::Programas => &icons::PROGRAMA,
            Self::Android => &icons::MOVIL,
            Self::Recursos => &icons::RECURSO,
            Self::Modelos => &icons::MODELO,
            Self::Documentos => &icons::DOCUMENTO,
            Self::Otros => &icons::OTROS,
        }
    }

    /// Lo que se sabe de uno de los suyos para dibujarlo.
    pub(crate) fn obra(self, titulo: &str) -> Obra<'_> {
        let de = |c| crate::estampas::obra(c, titulo);
        match self {
            Self::Peliculas => de(Category::Movies),
            Self::Videos => Obra {
                clase: undaload_estampas::Clase::Video,
                ..de(Category::Movies)
            },
            Self::Series => de(Category::Tv),
            Self::Musica => de(Category::Music),
            Self::Comics => Obra {
                clase: undaload_estampas::Clase::Comic,
                ..de(Category::Libros)
            },
            Self::Libros => de(Category::Libros),
            Self::Documentos => Obra {
                clase: undaload_estampas::Clase::Documento,
                ..de(Category::Otros)
            },
            Self::Imagenes => Obra {
                clase: undaload_estampas::Clase::Imagen,
                ..de(Category::Otros)
            },
            Self::Juegos => de(Category::Games),
            Self::Programas => de(Category::Programas),
            Self::Android => de(Category::Android),
            Self::Recursos => de(Category::Recursos),
            Self::Modelos => de(Category::Modelos),
            Self::Otros => de(Category::Otros),
        }
    }

    /// Los suyos se enseñan juntos: los capítulos de una temporada, las canciones de un disco, las fotos de
    /// una carpeta.
    pub fn se_junta(self) -> bool {
        matches!(
            self,
            Self::Series | Self::Musica | Self::Imagenes | Self::Comics
        )
    }
}

/// Aquello de lo que es parte: una temporada, un disco, una serie de cómic, una carpeta de fotos.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grupo {
    pub clave: String,
    pub titulo: String,
}

/// Lo que se ha leído de un archivo.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lectura {
    version: u8,
    pub clase: Clase,
    pub titulo: String,
    pub grupo: Option<Grupo>,
    /// Qué puesto tiene en su grupo: temporada y capítulo, o tomo y número. Los especiales de un cómic, desde
    /// [`ESPECIALES`].
    pub puesto: Option<(u32, u32)>,
    /// Los decimales de su número, en centésimas: el 7.5 de un cómic va detrás del 7.
    #[serde(default)]
    pub fraccion: u32,
    /// Hasta qué número llega, si trae varios.
    #[serde(default)]
    pub hasta: Option<u32>,
    /// «T2 · E5», «#38».
    pub parte: Option<String>,
    /// «4K», «Castellano», «FLAC».
    pub como: Vec<String>,
    /// Su nombre o su carpeta dicen que es para adultos.
    pub adulta: bool,
    /// De un vídeo, de qué obra es.
    pub obra: Option<Leida>,
    /// Con cuáles va y en qué puesto, si lo dice delante de su nombre.
    pub numerada: Option<Numerada>,
    /// De un libro o un cómic, lo que dice de sí mismo. Se lee después, que cuesta más.
    #[serde(default)]
    pub dice: Option<DeSi>,
    /// Cómo se llamaba en la tarjeta de la que se descargó. Si se le cambia el nombre al archivo, se olvida.
    #[serde(default)]
    pub tarjeta: Option<String>,
}

/// «027 - [Fuera del UCM] Spider-Man (2002)»: la colección y el puesto que le puso quien la ordenó.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Numerada {
    pub coleccion: String,
    pub puesto: u32,
}

/// Lo que un archivo lleva escrito dentro: quién lo hizo, de qué serie es.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeSi {
    pub titulo: Option<String>,
    pub autor: Option<String>,
    pub serie: Option<String>,
    pub numero: Option<u32>,
    pub año: Option<u16>,
    /// Cuándo se hizo una foto o un vídeo, con la hora de donde se hizo.
    pub hecha: Option<i64>,
    /// Qué se ve en una foto: «playa», «perro».
    pub ve: Vec<String>,
    /// Cómo es a grandes rasgos, para encontrar las que se parecen.
    pub huella: Option<u64>,
}

impl From<Option<Datos>> for DeSi {
    fn from(d: Option<Datos>) -> Self {
        let d = d.unwrap_or_default();
        Self {
            titulo: d.titulo,
            autor: d.autor,
            serie: d.serie,
            numero: d.numero,
            año: d.año,
            ..Self::default()
        }
    }
}

impl Lectura {
    /// La guardada, si se entiende y es de ahora.
    pub fn guardada(texto: &str) -> Option<Self> {
        serde_json::from_str(texto)
            .ok()
            .filter(|l: &Self| l.version == VERSION)
    }

    pub fn escrita(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Lee un archivo. `raices` son las carpetas que se miran: su nombre no dice nada de lo que hay dentro.
    pub fn de(ruta: &Path, paquete: bool, raices: &[PathBuf]) -> Self {
        undaload_engines::disco::reconocer(ruta);
        let especie = match Especie::de(ruta) {
            Especie::Otro if paquete => Especie::Carpeta,
            especie => especie,
        };
        let nombre = if paquete && especie == Especie::Carpeta {
            ruta.file_name()
        } else {
            ruta.file_stem()
        };
        let nombre = nombre.unwrap_or_default().to_string_lossy();
        let leida = obra::leer(&nombre, ruta.to_str());
        let mut l = Self {
            version: VERSION,
            clase: clase_de(ruta, especie),
            titulo: leida.titulo.clone(),
            grupo: None,
            puesto: None,
            fraccion: 0,
            hasta: None,
            parte: None,
            como: leida.como_viene.clone(),
            adulta: de_adultos(ruta),
            obra: None,
            numerada: undaload_sources::numerada::leer(&nombre).map(|n| Numerada {
                coleccion: n.coleccion.to_owned(),
                puesto: n.puesto,
            }),
            dice: None,
            tarjeta: None,
        };
        if especie == Especie::Video {
            l.leer_video(ruta);
        }
        match l.clase {
            Clase::Musica => {
                l.grupo = carpeta_que_dice(ruta, raices, true);
                l.puesto = primer_numero(&nombre).map(|n| (disco_de(ruta), n));
            }
            Clase::Imagenes => l.grupo = carpeta_que_dice(ruta, raices, false),
            Clase::Comics | Clase::Libros => {
                // Con su extensión: sin ella no se sabe que lo de los corchetes es de un cómic o de un libro.
                let entero = ruta.file_name().unwrap_or_default().to_string_lossy();
                let suya = obra::leer(&entero, ruta.to_str());
                let rotulado = undaload_sources::rotulo::leer(&entero).is_some();
                if rotulado {
                    l.titulo.clone_from(&suya.titulo);
                    l.como.clone_from(&suya.como_viene);
                }
                if l.clase == Clase::Comics {
                    let suyo = if rotulado { &suya.titulo } else { &*nombre };
                    l.leer_comic(&entero, suyo);
                }
            }
            _ => {}
        }
        l
    }

    fn leer_video(&mut self, ruta: &Path) {
        self.obra = Leida::de(ruta);
        self.clase = match &self.obra {
            Some(o) if o.parte.is_some() => Clase::Series,
            Some(_) => Clase::Peliculas,
            None if en_carpeta_de(ruta, TipoContenido::Peliculas) => Clase::Peliculas,
            None => Clase::Videos,
        };
        if let Some(o) = self.obra.take() {
            let titulo = match o.año {
                Some(a) if o.parte.is_none() => format!("{} ({a})", o.titulo),
                _ => o.titulo.clone(),
            };
            self.con_su_obra(&titulo, &o.clave, o.parte.as_ref());
            self.obra = Some(o);
        }
    }

    /// Lo que se enseña de un vídeo que es de una obra: su nombre, qué parte es y con qué temporada va.
    pub(super) fn con_su_obra(&mut self, titulo: &str, clave: &str, parte: Option<&Parte>) {
        let Some(p) = parte else {
            self.clase = Clase::Peliculas;
            titulo.clone_into(&mut self.titulo);
            (self.grupo, self.puesto, self.parte) = (None, None, None);
            return;
        };
        self.clase = Clase::Series;
        self.titulo = format!("{titulo} · {}", p.escrita());
        self.parte = Some(p.escrita());
        self.puesto = Some(p.puesto());
        self.grupo = Some(match p.temporada {
            Some(t) => Grupo {
                clave: format!("{clave}:{t}"),
                titulo: format!("{titulo} · T{t}"),
            },
            None => Grupo {
                clave: clave.to_owned(),
                titulo: titulo.to_owned(),
            },
        });
    }

    /// ¿Falta mirar qué dice de sí mismo?
    pub fn sin_mirar(&self) -> bool {
        self.dice.is_none() && matches!(self.clase, Clase::Libros | Clase::Comics)
    }

    /// ¿Falta por mirar cuándo se hizo o qué se ve?
    pub fn sin_ver(&self) -> bool {
        self.dice.is_none() && matches!(self.clase, Clase::Imagenes | Clase::Videos)
    }

    /// Lo escrito dentro manda sobre el nombre del archivo, que lo pone cualquiera.
    pub(super) fn con_lo_que_dice(&mut self) {
        let Some(d) = &self.dice else { return };
        match (self.clase, &d.serie, d.numero) {
            (Clase::Comics, Some(serie), Some(n)) => {
                // Del mismo número, el nombre puede decir más: su tomo, sus decimales o que es un anual.
                let del_nombre = self.puesto.is_some_and(|(_, suyo)| suyo == n);
                let parte = self
                    .parte
                    .take()
                    .filter(|_| del_nombre)
                    .unwrap_or_else(|| format!("#{n}"));
                if !del_nombre {
                    (self.puesto, self.fraccion, self.hasta) = (Some((0, n)), 0, None);
                }
                self.titulo = format!("{serie} {parte}");
                self.parte = Some(parte);
                self.grupo = Some(Grupo {
                    clave: format!("comic:{}", crate::formato::llano(serie)),
                    titulo: serie.clone(),
                });
            }
            (Clase::Libros, ..) => {
                if let Some(t) = d.titulo.as_ref().filter(|t| t.chars().count() > 1) {
                    self.titulo.clone_from(t);
                }
            }
            _ => {}
        }
    }

    /// Se llama como en su tarjeta. De un vídeo, si dice de qué obra es, va con las demás copias de ella; devuelve lo que decía
    /// su archivo, si era otra cosa. Lo que es parte de algo conserva la suya, y una canción, lo que lleva escrito: se llama
    /// así el disco.
    pub(super) fn con_su_tarjeta(&mut self, ruta: &Path) -> Option<Leida> {
        let tarjeta = self.tarjeta.clone()?;
        match self.clase {
            Clase::Musica => {
                if let Some(g) = &mut self.grupo {
                    g.titulo = tarjeta;
                }
            }
            Clase::Imagenes => {}
            Clase::Peliculas | Clase::Series | Clase::Videos => {
                let dicho = undaload_sources::archivo::de_publicacion(&tarjeta);
                let vale = dicho.is_some_and(|o| o.año.is_some() || o.parte.is_some());
                let suya = vale
                    .then(|| obra::leer_archivo(ruta, obra::Vino::Solo(&tarjeta)))
                    .flatten()
                    .map(Leida::from);
                if suya.is_some() && suya != self.obra {
                    return std::mem::replace(&mut self.obra, suya);
                }
                if self.obra.is_none() {
                    self.titulo = tarjeta;
                }
            }
            _ if self.parte.is_none() => self.titulo = tarjeta,
            _ => {}
        }
        None
    }

    /// `archivo`, con su extensión; `nombre`, el que se enseña si no se sabe más.
    fn leer_comic(&mut self, archivo: &str, nombre: &str) {
        let c = comic::leer(archivo);
        let Some(parte) = c.parte().filter(|_| !c.serie.is_empty()) else {
            return;
        };
        let titulo = crate::formato::titulo(&c.serie);
        // Si el número tiene su propio nombre, se queda entero.
        if undaload_sources::rotulo::antes_del_subtitulo(nombre).is_none() {
            self.titulo = format!("{titulo} {parte}");
        }
        self.parte = Some(parte);
        let cual = c.cual().unwrap_or_default();
        // Con tomo y número manda el tomo. Los anuales y los especiales van detrás de los numerados.
        let tomo = c.tomo.filter(|_| c.numero.is_some());
        let especial = c.especial.as_ref().map_or(0, |(clase, _)| match clase {
            comic::Clase::Anual => ESPECIALES,
            comic::Clase::Especial => 2 * ESPECIALES,
            comic::Clase::Recopilatorio => 3 * ESPECIALES,
        });
        self.puesto = Some((
            especial + tomo.map_or(0, comic::Cifra::entero),
            cual.entero(),
        ));
        self.fraccion = cual.decimales();
        self.hasta = c
            .numero
            .filter(|n| n.hasta > n.desde)
            .map(|n| n.hasta.entero());
        self.grupo = Some(Grupo {
            clave: format!("comic:{}", crate::formato::llano(&titulo)),
            titulo,
        });
    }
}

/// Desde qué puesto van los anuales, los especiales y los recopilatorios de un cómic: ningún tomo llega.
pub const ESPECIALES: u32 = 10_000;

/// La carpeta en la que se ordena lo de adultos.
pub const CARPETA_ADULTOS: &str = "Adultos";

fn de_adultos(ruta: &Path) -> bool {
    let en_su_carpeta = ruta
        .parent()
        .is_some_and(|c| c.components().any(|c| c.as_os_str() == CARPETA_ADULTOS));
    en_su_carpeta || continuar::identificar(ruta).es_adulta()
}

fn en_carpeta_de(ruta: &Path, tipo: TipoContenido) -> bool {
    ruta.parent().is_some_and(|c| {
        c.components()
            .any(|c| c == Component::Normal(tipo.nombre_carpeta().as_ref()))
    })
}

const DE_ANDROID: &[&str] = &["apk", "xapk", "apks", "apkm", "aab"];

/// Con lo que se hace otra cosa. Un juego de texturas llega en un ZIP que lo dice en su nombre:
/// «Wood049_2K-JPG».
fn es_recurso(ruta: &Path) -> bool {
    const SUELTOS: &[&str] = &[
        "blend", "glb", "gltf", "fbx", "obj", "stl", "usdz", "usd", "dae", "3ds", "3mf", "hdr",
        "exr", "ttf", "otf", "ttc", "woff", "woff2", "mid", "midi", "sf2", "abr", "mrpack",
    ];
    let texturas = || {
        let nombre = ruta.file_stem().unwrap_or_default().to_string_lossy();
        nombre.rsplit_once('_').is_some_and(|(_, fin)| {
            fin.split_once('-').is_some_and(|(k, como)| {
                let k = k.strip_suffix(['K', 'k']).unwrap_or_default();
                !k.is_empty()
                    && k.bytes().all(|b| b.is_ascii_digit())
                    && ["JPG", "PNG", "EXR"].contains(&como.to_uppercase().as_str())
            })
        })
    };
    crate::reproduccion::es_de(ruta, SUELTOS)
        || crate::reproduccion::es_de(ruta, &["zip"]) && texturas()
}

fn clase_de(ruta: &Path, especie: Especie) -> Clase {
    let en = |tipo| en_carpeta_de(ruta, tipo);
    if crate::reproduccion::es_de(ruta, DE_ANDROID) {
        return Clase::Android;
    }
    if es_recurso(ruta) {
        return Clase::Recursos;
    }
    match especie {
        // Lo afina su nombre.
        Especie::Video => Clase::Videos,
        Especie::Musica => Clase::Musica,
        Especie::Comic => Clase::Comics,
        Especie::Libro => Clase::Libros,
        Especie::Imagen => Clase::Imagenes,
        Especie::Modelo => Clase::Modelos,
        Especie::Documento if en(TipoContenido::Libros) => Clase::Libros,
        Especie::Documento => Clase::Documentos,
        Especie::Programa | Especie::Comprimido | Especie::Carpeta | Especie::Otro
            if en(TipoContenido::Juegos) =>
        {
            Clase::Juegos
        }
        Especie::Programa if para_este_mac(ruta) => Clase::Programas,
        _ if en(TipoContenido::Modelos) => Clase::Modelos,
        _ if en(TipoContenido::Programas) => Clase::Programas,
        _ => Clase::Otros,
    }
}

/// Un guion o un documento con macros puede ejecutar código, y no es un programa que buscar aquí.
fn para_este_mac(ruta: &Path) -> bool {
    TipoArchivo::de(ruta).alto_riesgo()
        && crate::reproduccion::es_de(
            ruta,
            &[
                "app", "dmg", "pkg", "mpkg", "iso", "exe", "msi", "ipa", "jar", "deb", "rpm",
            ],
        )
}

/// La carpeta de un archivo, si su nombre dice algo: un disco o un álbum.
fn carpeta_que_dice(ruta: &Path, raices: &[PathBuf], por_discos: bool) -> Option<Grupo> {
    let mut carpeta = ruta.parent()?;
    if por_discos && es_un_disco(carpeta) {
        carpeta = carpeta.parent()?;
    }
    let nombre = carpeta.file_name()?.to_string_lossy();
    // Las carpetas de la app se llaman en español, se hable en el que se hable.
    let de_serie = undaload_idioma::con(undaload_idioma::Idioma::Espanol, || {
        Clase::TODAS.iter().any(|c| c.titulo() == nombre)
    });
    (!raices.iter().any(|r| r == carpeta) && !de_serie).then(|| Grupo {
        clave: format!("carpeta:{}", carpeta.display()),
        titulo: crate::formato::titulo(&nombre),
    })
}

/// «CD1», «Disco 2».
fn es_un_disco(carpeta: &Path) -> bool {
    let nombre = carpeta.file_name().unwrap_or_default().to_string_lossy();
    let nombre = nombre.to_lowercase();
    ["cd", "disco", "disc", "disk"].iter().any(|p| {
        nombre.strip_prefix(p).is_some_and(|resto| {
            let resto = resto.trim_matches([' ', '-', '_', '.']);
            !resto.is_empty() && resto.bytes().all(|b| b.is_ascii_digit())
        })
    })
}

fn disco_de(ruta: &Path) -> u32 {
    ruta.parent()
        .filter(|c| es_un_disco(c))
        .and_then(Path::file_name)
        .and_then(|n| primer_numero(&n.to_string_lossy()))
        .unwrap_or(0)
}

fn primer_numero(texto: &str) -> Option<u32> {
    let desde = texto.find(|c: char| c.is_ascii_digit())?;
    let cifras: String = texto[desde..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    cifras.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leer(ruta: &str) -> Lectura {
        Lectura::de(Path::new(ruta), false, &["/yo/Undaload".into()])
    }

    #[test]
    fn cada_uno_va_a_su_apartado() {
        for (ruta, clase) in [
            ("/yo/Undaload/Metropolis.1927.2160p.mkv", Clase::Peliculas),
            ("/yo/Undaload/Películas/Sin año.mkv", Clase::Peliculas),
            ("/yo/Undaload/Silo.S02E05.mkv", Clase::Series),
            ("/yo/Undaload/IMG_0032.MOV", Clase::Videos),
            ("/yo/Undaload/Disco/01 Uno.flac", Clase::Musica),
            ("/yo/Undaload/Número 1.cbz", Clase::Comics),
            ("/yo/Undaload/Quijote.epub", Clase::Libros),
            ("/yo/Undaload/Libros/Quijote.pdf", Clase::Libros),
            ("/yo/Undaload/Informe.pdf", Clase::Documentos),
            ("/yo/Undaload/faro.heic", Clase::Imagenes),
            ("/yo/Undaload/Juegos/OpenTTD.dmg", Clase::Juegos),
            ("/yo/Undaload/Blender.dmg", Clase::Programas),
            ("/yo/Undaload/Programas/NewPipe.apk", Clase::Android),
            ("/yo/Undaload/Otros/silla.glb", Clase::Recursos),
            ("/yo/Undaload/Otros/Wood049_2K-JPG.zip", Clase::Recursos),
            ("/yo/Undaload/Otros/fotos_del-JPG.zip", Clase::Otros),
            ("/yo/Undaload/copia.command", Clase::Otros),
            ("/yo/Undaload/qwen.gguf", Clase::Modelos),
            ("/yo/Undaload/cosas.zip", Clase::Otros),
        ] {
            assert_eq!(leer(ruta).clase, clase, "{ruta}");
        }
    }

    #[test]
    fn se_sabe_de_que_es_parte_y_en_que_puesto() {
        let l = leer("/yo/Undaload/Silo.S02E05.HDR.mkv");
        assert_eq!(l.grupo.as_ref().unwrap().titulo, "Silo · T2");
        assert_eq!(
            (l.puesto, l.titulo.as_str()),
            (Some((2, 5)), "Silo · T2 · E5")
        );
        assert_eq!(l.grupo, leer("/yo/Undaload/Silo/Silo.S02E06.mkv").grupo);
        let l = leer("/yo/Undaload/Nina Simone - Montreux/CD2/03 Sinnerman.flac");
        assert_eq!(l.grupo.unwrap().titulo, "Nina Simone - Montreux");
        assert_eq!(l.puesto, Some((2, 3)));
        assert_eq!(
            leer("/yo/Undaload/suelta.mp3").grupo,
            None,
            "la carpeta de todo no es un disco"
        );
        assert_eq!(leer("/yo/Undaload/Música/suelta.mp3").grupo, None);
        assert_eq!(
            leer("/yo/Undaload/Faros/1.jpg").grupo.unwrap().titulo,
            "Faros"
        );
    }

    /// Como en Descargas: sin corchetes, con el nombre del número si lo tiene, y ordenado con los de su serie.
    #[test]
    fn un_comic_con_corchetes_se_lee_y_va_con_su_serie() {
        let l = Lectura::de(
            Path::new("/yo/[Marvel] Ultimate Spiderman 01 - Duende 1 y 2 [v2][Panini][CRG].cbz"),
            false,
            &[],
        );
        assert_eq!(l.titulo, "Ultimate Spiderman 01 - Duende 1 y 2");
        assert_eq!(l.puesto, Some((0, 1)));
        assert_eq!(l.grupo.unwrap().titulo, "Ultimate Spiderman");
        let l = Lectura::de(Path::new("/yo/Saga [03] [Norma][CRG].cbr"), false, &[]);
        assert_eq!(l.titulo, "Saga #3");
    }

    #[test]
    fn de_un_comic_se_sabe_la_serie_y_cual_es() {
        let de = |nombre: &str| Lectura::de(&Path::new("/yo").join(nombre), false, &[]);
        for (nombre, serie, parte, puesto) in [
            (
                "Pepper&Carrot 038 (2024) (digital).cbz",
                "Pepper&Carrot",
                "#38",
                (0, 38),
            ),
            (
                "Pepper&Carrot - Ep. 38.cbz",
                "Pepper&Carrot",
                "#38",
                (0, 38),
            ),
            ("Fábulas_libres_#07.cbz", "Fábulas libres", "#7", (0, 7)),
            ("Manga CC v02.cbz", "Manga CC", "T2", (0, 2)),
            ("Manga CC v04 c021.cbz", "Manga CC", "T4 #21", (4, 21)),
            ("Año 2099 #3.cbz", "Año 2099", "#3", (0, 3)),
            ("Faros #7.5.cbz", "Faros", "#7.5", (0, 7)),
            (
                "Faros Annual #1 (2020).cbz",
                "Faros",
                "Annual #1",
                (ESPECIALES, 1),
            ),
        ] {
            let l = de(nombre);
            assert_eq!(l.grupo.expect("tiene serie").titulo, serie, "{nombre}");
            assert_eq!(l.parte.as_deref(), Some(parte), "{nombre}");
            assert_eq!(l.puesto, Some(puesto), "{nombre}");
            assert_eq!(l.titulo, format!("{serie} {parte}"), "{nombre}");
        }
        for nombre in [
            "Watchmen.cbz",
            "Historia 1999.cbz",
            "300.cbz",
            "(1) raro.cbz",
        ] {
            assert_eq!(de(nombre).grupo, None, "{nombre}");
        }
        assert_eq!(de("Faros #7.5.cbz").fraccion, 50);
        assert_eq!(de("Faros c001-006.cbz").hasta, Some(6));
    }

    /// Su ficha de dentro guarda el número sin decimales: no le quita al nombre lo que dice de más.
    #[test]
    fn la_ficha_de_un_comic_no_borra_lo_que_dice_su_nombre() {
        let con = |nombre: &str, numero| {
            let mut l = Lectura::de(&Path::new("/yo").join(nombre), false, &[]);
            l.dice = Some(DeSi {
                serie: Some("Faros del Norte".to_owned()),
                numero: Some(numero),
                ..DeSi::default()
            });
            l.con_lo_que_dice();
            (l.titulo, l.puesto, l.fraccion)
        };
        assert_eq!(
            con("Faros #7.5.cbz", 7),
            ("Faros del Norte #7.5".to_owned(), Some((0, 7)), 50)
        );
        assert_eq!(
            con("Faros #7.5.cbz", 9),
            ("Faros del Norte #9".to_owned(), Some((0, 9)), 0)
        );
    }

    #[test]
    fn lo_leido_se_guarda_y_lo_de_otra_version_no_vale() {
        let l = leer("/yo/Undaload/Silo.S02E05.mkv");
        assert_eq!(Lectura::guardada(&l.escrita()), Some(l.clone()));
        let vieja = Lectura { version: 0, ..l };
        assert_eq!(Lectura::guardada(&vieja.escrita()), None);
        assert_eq!(Lectura::guardada("{"), None);
    }
}
