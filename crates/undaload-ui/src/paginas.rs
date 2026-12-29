//! Enlaces que no son de una red P2P: la página de un vídeo, una lista, o un archivo alojado en
//! algún sitio. Al pegar uno se mira qué hay detrás y se enseña antes de bajar nada.

use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;

use undaload_engines::credenciales;
use undaload_engines::directa::{PorDonde, Sondeo, nombre_de_obra, va_en_claro};
use undaload_engines::enlaces;
use undaload_engines::manager::{AltaDeLista, EngineManager};
use undaload_engines::metalink::{self, DeMetalink};
use undaload_engines::musica::DeFuera;
use undaload_engines::salud;
use undaload_engines::video::{
    Calidad, Contenido, DeLista, ElementoLista, Emision, Ficha, Lista, Manifiesto, Opciones,
    Subtitulos, Trozo, apellido,
};

use crate::altas::Pedido;
use crate::biblioteca::Clase;
use crate::enlace::{Enlace, Hallado};
use crate::errores::Sujeto;
use crate::lista_web::{self, Eleccion};
use crate::lote::Pedida;
use crate::modo::Modo;
use crate::nombrar;
use crate::por_la_normal;
use crate::reglas::{self, Cosa};
use crate::reproduccion::{Directo, Publicacion};
use crate::runtime::{self, Con, Evento};
use crate::sitio;
use crate::state::{Alta, Dialogo, State, Tono};

/// Carpeta, dentro de la de descargas, donde van los vídeos si no se elige otra.
pub const CARPETA: &str = "Vídeos";
textos! { /// Lo que se dice de una página pegada entre archivos. También sirve para saber que es eso.
pub(crate) const ES_UNA_PAGINA: &str =
    t!("Es una página y no un archivo: ábrela sola para ver qué lleva"); }
/// La de las galerías de imágenes.
pub const CARPETA_IMAGENES: &str = "Imágenes";
/// Un pegado añade de golpe más de esto; escribiendo a mano se espera a que se pida.
const SALTO: usize = 8;

/// Lo que hay detrás de una dirección.
#[derive(Clone, Debug, PartialEq)]
pub enum QueHay {
    /// Un archivo.
    Archivo {
        /// Nombre, si se sabe.
        nombre: Option<String>,
        /// Tamaño en bytes, si se sabe.
        tamano: Option<u64>,
        /// SHA-256 que publica el alojamiento.
        sha256: Option<String>,
        /// Google mostró que no ha podido analizar el archivo antes de ofrecerlo.
        google_sin_analizar: bool,
    },
    /// Un vídeo.
    Video(Ficha),
    /// Varios.
    Lista(Lista),
    /// Una lista de copias (`.metalink`): cada archivo, con su huella y de dónde se baja.
    Copias(Vec<DeMetalink>),
    /// Una emisora o una emisión: se oye o se ve, y no hay archivo que bajar.
    Emision(Emitida),
    /// No cifra, y no se le ha pedido nada: antes hay que aceptarlo.
    SinCifrar,
    /// Es una página y para leerla hay que instalar antes lo de vídeo.
    FaltanVideos,
    /// Es una web de imágenes y falta lo que lee galerías.
    FaltanGalerias,
}

impl QueHay {
    /// Calidades entre las que elegir; ninguna si no es vídeo.
    pub fn calidades(&self) -> Vec<Calidad> {
        match self {
            Self::Archivo { .. }
            | Self::Copias(_)
            | Self::Emision(_)
            | Self::SinCifrar
            | Self::FaltanVideos
            | Self::FaltanGalerias => Vec::new(),
            Self::Lista(l) if l.imagenes || l.archivos_directos => Vec::new(),
            Self::Video(f) => f.calidades(),
            Self::Lista(_) => Calidad::DE_LISTA.to_vec(),
        }
    }
}

/// Lo que se sabe de algo que se emite.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Emitida {
    pub directo: Directo,
    /// Cómo se llama, si lo dice.
    pub nombre: Option<String>,
    pub genero: Option<String>,
    pub kbps: Option<u32>,
    /// Su dirección, si la pegada era la de una lista que lleva a ella.
    pub url: Option<String>,
}

/// La página que se está mirando en el diálogo.
#[derive(Clone, Debug)]
pub struct Pagina {
    /// Dirección.
    pub url: String,
    /// Lo que hay; `None` mientras se mira.
    pub que: Option<Result<QueHay, String>>,
    /// Calidad elegida.
    pub calidad: Calidad,
    /// Lo demás que se ha elegido.
    pub opciones: Opciones,
    /// Qué se baja, si es una lista.
    pub eleccion: Eleccion,
    /// Están a la vista las opciones que casi nadie toca.
    pub mas: bool,
    /// Se ha pedido bajar la lista antes de acabar de leerla.
    pub al_acabar: bool,
    /// Siguen llegando vídeos de la lista.
    pub llegando: bool,
    /// Los dos campos de «Solo un trozo», si se ha pedido.
    pub trozo: Option<CamposTrozo>,
    /// De una lista, bajar también lo que vaya saliendo.
    pub seguir: bool,
    /// Una emisión se graba desde que empezó.
    pub desde_el_principio: bool,
    /// Con su huella, en pausa o aceptado sin cifrar.
    pub modo: Modo,
    /// Mientras exista esta página interesa lo que se está leyendo de ella.
    viva: Arc<()>,
}

impl Pagina {
    /// Una dirección con lo que se sepa de ella y sin nada elegido.
    #[must_use]
    pub fn nueva(url: String, que: Option<Result<QueHay, String>>) -> Self {
        Self {
            url,
            que,
            calidad: Calidad::default(),
            opciones: Opciones::default(),
            eleccion: Eleccion::default(),
            mas: false,
            al_acabar: false,
            llegando: false,
            trozo: None,
            seguir: false,
            desde_el_principio: false,
            modo: Modo::default(),
            viva: Arc::new(()),
        }
    }

    /// El vídeo que hay, si es uno.
    #[must_use]
    pub fn video(&self) -> Option<&Ficha> {
        match &self.que {
            Some(Ok(QueHay::Video(f))) => Some(f),
            _ => None,
        }
    }

    /// La emisión que hay, si es una.
    #[must_use]
    pub fn emision(&self) -> Option<Emision> {
        self.video()?.emision
    }

    /// Todo lo elegido, con el trozo ya leído.
    ///
    /// # Errors
    /// Con lo que hay que corregir del trozo escrito.
    pub fn elegido(&self) -> Result<Opciones, String> {
        let trozo = match &self.trozo {
            Some(campos) if self.emision().is_none() => {
                campos.leer(self.video().and_then(|f| f.duracion))?
            }
            _ => None,
        };
        Ok(Opciones {
            // Un trozo no se parte: ya es una parte.
            partir: self.opciones.partir && trozo.is_none(),
            trozo,
            ..self.opciones.clone()
        })
    }

    /// Lo que se añade al nombre por ser solo una parte.
    #[must_use]
    pub fn apellido(&self) -> String {
        let trozo = self.elegido().ok().and_then(|o| o.trozo);
        trozo.map(|t| apellido(&t)).unwrap_or_default()
    }

    /// Lo que ocupa lo que se va a bajar, si se sabe.
    #[must_use]
    pub fn pesa(&self) -> Option<u64> {
        let version = self
            .video()?
            .formatos
            .version(self.calidad, &self.elegido().ok()?)?;
        version.peso.map(|p| p.bytes)
    }
}

/// Desde dónde y hasta dónde, como lo escribe la persona.
#[derive(Clone, Debug, Default)]
pub struct CamposTrozo {
    pub desde: rune::TextEdit,
    pub hasta: rune::TextEdit,
}

impl CamposTrozo {
    /// El trozo escrito; nada si no recorta nada.
    fn leer(&self, dura: Option<std::time::Duration>) -> Result<Option<Trozo>, String> {
        let de = |campo: &rune::TextEdit| match campo.text.trim() {
            "" => Ok(None),
            texto => segundos(texto)
                .map(Some)
                .ok_or_else(|| tf!("«{texto}» no es un minuto del vídeo. Escríbelo así: 1:05")),
        };
        let (desde, hasta) = (de(&self.desde)?, de(&self.hasta)?);
        if desde.is_none() && hasta.is_none() {
            return Ok(None);
        }
        let trozo = Trozo {
            desde: desde.unwrap_or(0),
            hasta,
        };
        if hasta.is_some_and(|h| h <= trozo.desde) {
            return Err(t!("El final tiene que ir después del principio").to_owned());
        }
        if dura.is_some() && trozo.dura(dura).is_none() {
            let dura = dura.map_or(0, |d| d.as_secs());
            return Err(tf!(
                "El vídeo dura {}: el trozo empieza después",
                crate::formato::reloj(dura)
            ));
        }
        Ok(Some(trozo))
    }
}

/// Los segundos de «1:05», «1:02:05», «65» o «1.05».
fn segundos(texto: &str) -> Option<u32> {
    let partes: Vec<u32> = texto
        .split([':', '.'])
        .map(|p| p.trim().parse().ok())
        .collect::<Option<_>>()?;
    let (ultimas, primera) = (partes.get(1..)?, partes.first()?);
    if partes.len() > 3 || ultimas.iter().any(|p| *p >= 60) {
        return None;
    }
    ultimas
        .iter()
        .try_fold(*primera, |total, p| total.checked_mul(60)?.checked_add(*p))
}

/// Cómo se quisieron los últimos vídeos de una web: así no hay que repetirlo cada vez. El trozo, los capítulos
/// sueltos y el idioma del sonido son de un vídeo y no se recuerdan.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Costumbre {
    /// Clave de la calidad.
    calidad: String,
    ligero: bool,
    sin_subtitulos: bool,
    /// Cuándo se usó, para olvidar las más viejas.
    cuando: i64,
}

/// De cuántas webs se recuerda.
const WEBS_RECORDADAS: usize = 100;

/// El servidor de una dirección, sin «www.» ni «m.».
pub(crate) fn servidor(url: &str) -> Option<String> {
    let resto = url.split_once("://")?.1;
    let servidor = resto.split(['/', '?', '#']).next()?.rsplit('@').next()?;
    let servidor = servidor.split(':').next()?.to_ascii_lowercase();
    let corto = ["www.", "m."]
        .iter()
        .find_map(|p| servidor.strip_prefix(p))
        .unwrap_or(&servidor);
    (!corto.is_empty()).then(|| corto.to_owned())
}

/// De qué web es una dirección. Un manifiesto está en un servidor cualquiera: cuenta la página en que suena.
fn web_de(url: &str) -> Option<String> {
    match Manifiesto::leer(url) {
        Some(suelto) => servidor(&suelto.pagina?),
        None => servidor(url),
    }
}

/// Apunta cómo se ha querido lo de esta web. Lo de fábrica también: es lo que se ha elegido.
fn recordar(s: &mut State, p: &Pagina) {
    // Con la búsqueda privada no se apunta por qué webs se pasa.
    let Some(web) = web_de(&con_lo_sabido(s, &p.url)).filter(|_| !s.preferencias.privada) else {
        return;
    };
    let costumbre = Costumbre {
        calidad: p.calidad.clave().into_owned(),
        ligero: p.opciones.ligero,
        sin_subtitulos: p.opciones.subtitulos == Subtitulos::Ninguno,
        cuando: crate::consultor::ahora(),
    };
    runtime::preferir(s, |p| {
        p.por_web.insert(web, costumbre);
        while p.por_web.len() > WEBS_RECORDADAS {
            let vieja = p.por_web.iter().min_by_key(|(_, c)| c.cuando);
            let Some(vieja) = vieja.map(|(web, _)| web.clone()) else {
                break;
            };
            p.por_web.remove(&vieja);
        }
    });
}

/// Pone una página como se quiso la última de su web.
fn como_siempre(s: &State, pagina: &mut Pagina) {
    let suya =
        web_de(&con_lo_sabido(s, &pagina.url)).and_then(|web| s.preferencias.por_web.get(&web));
    if let Some(c) = suya {
        pagina.calidad = Calidad::desde_clave(&c.calidad).unwrap_or_default();
        pagina.opciones.ligero = c.ligero;
        if c.sin_subtitulos {
            pagina.opciones.subtitulos = Subtitulos::Ninguno;
        }
    }
}

/// ¿Acaba en la extensión de un archivo que se baja tal cual?
pub(crate) fn es_archivo(url: &str) -> bool {
    // En un servidor de archivos no hay otra cosa.
    let de_archivos = ["ftp://", "ftps://", "sftp://"].iter().any(|p| {
        url.get(..p.len())
            .is_some_and(|u| u.eq_ignore_ascii_case(p))
    });
    if de_archivos {
        return true;
    }
    const EXTENSIONES: [&str; 34] = [
        "zip", "7z", "rar", "gz", "xz", "bz2", "zst", "tar", "tgz", "dmg", "pkg", "iso", "img",
        "exe", "msi", "deb", "rpm", "apk", "pdf", "epub", "mobi", "cbz", "cbr", "mp3", "m4a",
        "flac", "ogg", "opus", "wav", "mp4", "mkv", "webm", "mov", "avi",
    ];
    let sin_consulta = url.split(['?', '#']).next().unwrap_or(url);
    // Solo cuenta lo que va detrás del servidor: «ejemplo.zip» puede ser un dominio.
    let Some((_, ruta)) = sin_consulta
        .split_once("://")
        .and_then(|(_, r)| r.split_once('/'))
    else {
        return false;
    };
    ruta.rsplit('/')
        .next()
        .and_then(|n| n.rsplit_once('.'))
        .is_some_and(|(_, e)| EXTENSIONES.contains(&e.to_ascii_lowercase().as_str()))
}

/// La dirección escrita en el diálogo, si es de una página.
fn escrita(s: &State) -> Option<String> {
    let Some(Dialogo::Anadir { texto, .. }) = &s.dialogo else {
        return None;
    };
    match Enlace::varios(&texto.text).as_slice() {
        [Enlace::Pagina(url)] => Some(url.clone()),
        _ => None,
    }
}

/// La huella que se ha puesto al lado de la dirección.
fn huella_escrita(s: &State) -> Option<String> {
    let Some(Dialogo::Anadir { texto, .. }) = &s.dialogo else {
        return None;
    };
    let hay = Hallado::en(&texto.text);
    hay.huellas.into_iter().next().map(|(_, huella)| huella)
}

/// De los vídeos que manda el navegador guarda aparte de dónde salen y cómo se titulan, y deja en el campo su
/// dirección: lo añadido lo escribe una web y no es para leerlo.
fn guardar_manifiestos(s: &mut State) {
    let Some(Dialogo::Anadir { texto, .. }) = &mut s.dialogo else {
        return;
    };
    if !texto.text.contains("#undaload=") {
        return;
    }
    let mut limpio = texto.text.clone();
    for enlace in Enlace::varios(&texto.text) {
        if let Enlace::Pagina(entera) = &enlace
            && let Some(suelto) = Manifiesto::leer(entera)
            && suelto.url != *entera
        {
            limpio = limpio.replace(entera.as_str(), &suelto.url);
            s.manifiestos.insert(suelto.url.clone(), suelto);
        }
    }
    *texto = rune::TextEdit::new(limpio);
}

/// La dirección con lo que se sepa de ella por el navegador.
pub(crate) fn con_lo_sabido(s: &State, url: &str) -> String {
    s.manifiestos
        .get(url)
        .map_or_else(|| url.to_owned(), Manifiesto::direccion)
}

/// Cambió lo escrito: si se acaba de pegar la dirección de una página, se mira sin pedirlo.
pub fn al_escribir(s: &mut State) {
    let largo = match &s.dialogo {
        Some(Dialogo::Anadir { texto, .. }) => texto.text.len(),
        _ => 0,
    };
    let pegado = largo > s.largo_enlace + SALTO;
    // A mano, letra a letra, se ve lo que se escribe; lo pegado, en su línea hasta que se pulse en él.
    s.enlace_entero = !pegado && largo > 0 && (s.enlace_entero || largo != s.largo_enlace);
    guardar_manifiestos(s);
    s.largo_enlace = match &s.dialogo {
        Some(Dialogo::Anadir { texto, .. }) => texto.text.len(),
        _ => 0,
    };
    let enlaces = match &s.dialogo {
        Some(Dialogo::Anadir { texto, .. }) => Enlace::varios(&texto.text),
        _ => Vec::new(),
    };
    crate::lote::al_escribir(s);
    let unico = (enlaces.len() == 1).then(|| &enlaces[0]);
    nombrar::al_escribir(s, unico, pegado);
    let url = escrita(s);
    if s.pagina.as_ref().map(|p| &p.url) != url.as_ref() {
        s.pagina = None;
        if pegado {
            mirar(s);
        }
    } else if s.pagina.is_some() {
        let huella = huella_escrita(s);
        if let Some(p) = &mut s.pagina {
            p.modo.huella = huella;
        }
    }
}

/// Lo que hay que descargar para leer páginas, en palabras de la persona.
pub fn peso_de_videos(s: &State) -> String {
    crate::formato::tamano(s.entorno.motores().videos().map_or_else(
        || undaload_engines::componentes::bytes_de_video(|_| false),
        |v| v.por_instalar(),
    ))
}

/// Lo que se dice antes de pedir nada a una dirección que no cifra.
pub fn aviso_sin_cifrar(url: &str, con_huella: bool, en_privado: bool) -> &'static str {
    let con_clave = credenciales::lleva(url);
    if en_privado && con_clave {
        t!(
            "Esa dirección no cifra, y lleva tu contraseña: por Tor la leería quien lleva la salida. Si sigues, va por tu \
         conexión, donde también se puede leer, y la web verá tu dirección."
        )
    } else if en_privado {
        t!(
            "Esa web no cifra, y por Tor lo leería quien lleva la salida. Si sigues, va por tu conexión: la web verá tu \
         dirección. De este servidor no se te pregunta más."
        )
    } else if con_clave {
        t!(
            "Esa dirección no cifra, y lleva tu contraseña: quien esté por el camino podría leerla, y también lo que \
         descargas. Si sigues, vale solo para esta vez y no se guarda."
        )
    } else if con_huella {
        t!(
            "Esa web no cifra: por el camino se puede ver qué descargas. Al terminar se sabrá si alguien lo ha cambiado."
        )
    } else {
        t!(
            "Esa web no cifra: por el camino alguien podría ver o cambiar lo que descargas. Al terminar se analiza igual, \
         pero no se puede saber si es el original."
        )
    }
}

/// La misma dirección contesta cifrada: es la que se queda en el cuadro, y ya no hay nada que aceptar.
pub fn cambiar_a_cifrada(s: &mut State, antes: &str, cifrada: &str) {
    let Some(pagina) = s.pagina.as_mut().filter(|p| p.url == antes) else {
        return; // ya se escribió otra cosa
    };
    cifrada.clone_into(&mut pagina.url);
    if let Some(Dialogo::Anadir { texto, .. }) = &mut s.dialogo {
        *texto = rune::TextEdit::new(texto.text.replacen(antes, cifrada, 1));
        s.largo_enlace = texto.text.len();
    }
}

/// Lo que se estaba mirando por la conexión de siempre se deja, y se vuelve a mirar por Tor.
pub(crate) fn al_encender_privada(s: &mut State) {
    let mirando = |p: &Pagina| p.que.is_none() && !p.modo.por_tor;
    if s.pagina.as_ref().is_some_and(mirando) {
        s.pagina = None;
        mirar(s);
    }
}

/// Mira qué hay en la dirección escrita.
pub fn mirar(s: &mut State) {
    let falta = |que: &QueHay| {
        s.pagina.as_ref().is_some_and(|p| {
            let dicho = p.que.as_ref().and_then(|q| q.as_ref().ok());
            dicho.is_some_and(|q| std::mem::discriminant(q) == std::mem::discriminant(que))
        })
    };
    // Lo que falte se trae sin preguntar. Con datos limitados se dice antes cuánto es, y la segunda petición es la que acepta.
    let sin_limite = s
        .entorno
        .componentes()
        .is_none_or(|c| !c.con_red_limitada());
    let instalar = Instalar {
        videos: sin_limite || falta(&QueHay::FaltanVideos),
        galerias: sin_limite || falta(&QueHay::FaltanGalerias),
    };
    let Some(url) = escrita(s) else { return };
    let ahora = falta(&QueHay::SinCifrar);
    let aceptada = ahora
        || por_la_normal::aceptado(s, &url)
        || s.pagina
            .as_ref()
            .is_some_and(|p| p.url == url && p.modo.en_claro);
    if s.pagina
        .as_ref()
        .is_some_and(|p| p.url == url && p.que.is_none())
    {
        return;
    }
    if ahora {
        por_la_normal::aceptar(s, &url);
    }
    let mut pagina = Pagina::nueva(url.clone(), None);
    como_siempre(s, &mut pagina);
    pagina.modo = Modo {
        huella: huella_escrita(s),
        ..por_la_normal::modo_para(s, &url, aceptada)
    };
    let motores = pagina.modo.motores(&s.entorno.motores());
    let viva = Arc::downgrade(&pagina.viva);
    s.pagina = Some(pagina);
    let buzon = s.entorno.buzon();
    let entera = con_lo_sabido(s, &url);
    // Lo que se mira por la conexión de siempre se deja al encender la búsqueda privada.
    let cierre = (!s.preferencias.privada).then(|| motores.cierre());
    let mira = async move {
        let por_donde = if aceptada {
            PorDonde::TalCual
        } else {
            motores.por_donde(&entera).await
        };
        let (url, entera) = match por_donde {
            PorDonde::TalCual => (url, entera),
            PorDonde::Cifrada(cifrada) => {
                buzon.enviar(Evento::PaginaCifrada(url, cifrada.clone()));
                (cifrada.clone(), cifrada)
            }
            PorDonde::HayQuePreguntar => {
                buzon.enviar(Evento::Pagina(url, Ok(QueHay::SinCifrar)));
                return;
            }
        };
        let (de, tandas) = (url.clone(), buzon.clone());
        let que = que_hay(&motores, &entera, instalar, move |tanda| {
            // Cerrado el cuadro o escrita otra dirección, no hay que seguir leyendo.
            if viva.strong_count() == 0 {
                return false;
            }
            if let Contenido::Lista(lista) = tanda {
                tandas.enviar(Evento::TandaDeLista(de.clone(), lista));
            }
            true
        })
        .await;
        buzon.enviar(Evento::Pagina(url, que));
    };
    s.entorno.lanzar(async move {
        if let Some(cierre) = cierre {
            cierre.mientras(mira).await;
        } else {
            mira.await;
        }
    });
}

/// Qué hacer con lo que ha contestado el servidor.
#[derive(Debug, PartialEq)]
enum Paso {
    /// Ya hay respuesta.
    Responder(Box<Result<QueHay, String>>),
    /// Hay que leer la página con lo de vídeo. Si tampoco puede y el servidor había dado un error,
    /// se cuenta ese: «no sé bajar de esa página» no explica que no existe.
    Leer { si_falla: Option<String> },
}

/// Nunca se instala nada por una dirección que no contesta ni, con datos limitados, sin haberlo dicho.
fn siguiente(sondeo: Result<Sondeo, String>, archivo: bool, listos: bool, instalar: bool) -> Paso {
    let si_falla = match sondeo {
        Ok(Sondeo::Archivo(a)) => {
            return Paso::Responder(Box::new(Ok(QueHay::Archivo {
                nombre: a.nombre,
                tamano: a.tamano,
                sha256: None,
                google_sin_analizar: false,
            })));
        }
        Ok(Sondeo::GoogleDriveSinAnalizar(a)) => {
            return Paso::Responder(Box::new(Ok(QueHay::Archivo {
                nombre: a.nombre,
                tamano: a.tamano,
                sha256: None,
                google_sin_analizar: true,
            })));
        }
        // Se añade, y en su fila se preguntan.
        Ok(Sondeo::ConPuerta) => {
            return Paso::Responder(Box::new(Ok(QueHay::Archivo {
                nombre: None,
                tamano: None,
                sha256: None,
                google_sin_analizar: false,
            })));
        }
        Ok(Sondeo::Emisora(e)) => {
            return Paso::Responder(Box::new(Ok(QueHay::Emision(Emitida {
                directo: Directo::Radio,
                nombre: e.nombre,
                genero: e.genero,
                kbps: e.kbps,
                url: None,
            }))));
        }
        // Con todo instalado, probar con yt-dlp no cuesta nada: algunas webs de vídeo no
        // contestan a esta pregunta y sí a la suya.
        Err(e) if archivo || !listos => return Paso::Responder(Box::new(Err(e))),
        Err(e) => Some(e),
        Ok(Sondeo::Rechazo(codigo)) if archivo => {
            // Qué ha pasado, con palabras; el número, para quien sepa leerlo.
            let que = match codigo {
                401 | 403 => tf!("El servidor no deja descargar este archivo (error {codigo})"),
                404 | 410 => tf!("El archivo no está en esa dirección (error {codigo})"),
                429 => tf!(
                    "El servidor pide esperar un poco antes de volver a probar (error {codigo})"
                ),
                451 => tf!("El servidor no puede darlo por motivos legales (error {codigo})"),
                c if salud::se_arregla_esperando(c) => {
                    tf!(
                        "El servidor falla ahora; prueba otra vez dentro de un rato (error {codigo})"
                    )
                }
                _ => tf!("El servidor no ha entregado el archivo (error {codigo})"),
            };
            return Paso::Responder(Box::new(Err(que)));
        }
        Ok(Sondeo::Pagina | Sondeo::Rechazo(_)) => None,
    };
    if !listos && !instalar {
        return Paso::Responder(Box::new(Ok(QueHay::FaltanVideos)));
    }
    Paso::Leer { si_falla }
}

/// Lo que se puede instalar ya.
#[derive(Clone, Copy, Debug, Default)]
struct Instalar {
    videos: bool,
    galerias: bool,
}

/// Lo que hay en la página de una web de imágenes. Nada si no hay ninguna: se mira como las demás.
async fn galeria(
    videos: &undaload_engines::video::Videos,
    url: &str,
    instalar: bool,
    llega: &mut (impl FnMut(Contenido) -> bool + Send),
) -> Option<Result<QueHay, String>> {
    // Antes de ofrecer que se instale algo que no se podría usar.
    if let Err(no) = videos.puede_leer_galerias() {
        return Some(Err(no.to_owned()));
    }
    if !videos.lee_galerias() && !instalar {
        // Si es un vídeo no hace falta instalar nada más.
        if videos.listo()
            && let Ok(hay) = leer_con_lo_de_video(videos, url, None, &mut *llega).await
        {
            return Some(Ok(hay));
        }
        return Some(Ok(QueHay::FaltanGalerias));
    }
    match videos.mirar_galeria(url, &mut *llega).await {
        // Una publicación con un vídeo se baja mejor como vídeo, con sus calidades.
        Ok(Some(l)) if l.solo_videos() && videos.listo() => {
            let como_video = leer_con_lo_de_video(videos, url, None, llega).await;
            Some(como_video.or(Ok(QueHay::Lista(l))))
        }
        Ok(lista) => lista.map(|l| Ok(QueHay::Lista(l))),
        Err(e) => {
            let no = undaload_engines::fallos::en_frase(e);
            Some(if videos.listo() {
                leer_con_lo_de_video(videos, url, Some(no), llega).await
            } else {
                Err(no)
            })
        }
    }
}

async fn que_hay(
    motores: &EngineManager,
    url: &str,
    instalar: Instalar,
    mut llega: impl FnMut(Contenido) -> bool + Send,
) -> Result<QueHay, String> {
    if undaload_engines::video::es_emision_suelta(url) {
        // Una cámara no se pregunta antes: se vería dos veces.
        return Ok(QueHay::Emision(Emitida {
            directo: Directo::Imagen,
            nombre: None,
            genero: None,
            kbps: None,
            url: None,
        }));
    }
    if es_lista_de_emisoras(url) {
        return de_una_lista(motores, url, instalar, &mut llega).await;
    }
    // El manifiesto de un vídeo se serviría como un archivo de texto: no hay que preguntar qué es.
    if Manifiesto::leer(url).is_some() {
        let videos = motores
            .videos()
            .ok_or(t!("Aquí no se pueden descargar vídeos"))?;
        if !videos.listo() && !instalar.videos {
            return Ok(QueHay::FaltanVideos);
        }
        return leer_con_lo_de_video(&videos, url, None, llega).await;
    }
    if undaload_engines::video::es_galeria(url)
        && let Some(videos) = motores.videos()
        && let Some(hay) = galeria(&videos, url, instalar.galerias, &mut llega).await
    {
        return hay;
    }
    if metalink::lo_es(url) {
        let lista = motores.traer(url, metalink::MAXIMO).await;
        return lista
            .and_then(|bytes| metalink::leer(&bytes))
            .map(QueHay::Copias)
            .map_err(undaload_engines::fallos::en_frase);
    }
    if enlaces::reconocer(url).is_some() {
        let url_motor = crate::enlace::url_para_motor(url);
        let r = motores
            .mirar_enlace(url_motor.as_str())
            .await
            .map_err(undaload_engines::fallos::en_frase)?;
        if !r.archivos.is_empty() {
            let total = r.archivos.len();
            let lista = Lista {
                url: url.to_owned(),
                titulo: r.nombre.clone().unwrap_or_else(|| {
                    // Es el nombre de la carpeta en el disco: en el idioma de la persona.
                    undaload_idioma::con(undaload_idioma::de_la_app(), || {
                        tf!("Carpeta de {}", r.alojamiento.nombre())
                    })
                }),
                autor: Some(r.alojamiento.nombre().to_owned()),
                total: Some(total as u64),
                canal: false,
                completa: true,
                elementos: r
                    .archivos
                    .iter()
                    .map(|archivo| ElementoLista {
                        url: archivo.url.clone(),
                        titulo: archivo.nombre.clone(),
                        tamano: archivo.tamano,
                        sha256: archivo.sha256.clone(),
                        ..ElementoLista::default()
                    })
                    .collect(),
                imagenes: false,
                archivos_directos: true,
            };
            return Ok(QueHay::Lista(lista));
        }
        let mut nombre = r.nombre;
        let mut tamano = r.tamano;
        let mut google_sin_analizar = false;
        if nombre.is_none()
            || tamano.is_none()
            || r.alojamiento == enlaces::Alojamiento::GoogleDrive
        {
            match motores.mirar_archivo(&r.url).await {
                Ok(Sondeo::Archivo(archivo)) => {
                    nombre = nombre.or(archivo.nombre);
                    tamano = tamano.or(archivo.tamano);
                }
                Ok(Sondeo::GoogleDriveSinAnalizar(archivo)) => {
                    nombre = nombre.or(archivo.nombre);
                    tamano = tamano.or(archivo.tamano);
                    google_sin_analizar = true;
                }
                // Lo que da un sitio de archivos es un archivo, diga lo que diga de su tipo.
                Ok(Sondeo::Emisora(_)) => {}
                Ok(Sondeo::Pagina) => {
                    return Err(if r.alojamiento == enlaces::Alojamiento::GoogleDrive {
                        t!("Google Drive mostró una página de confirmación en vez del archivo. Ábrelo en el navegador de Undaload y acepta la descarga allí").to_owned()
                    } else {
                        tf!(
                            "{} mostró una página en vez del archivo. Ábrela en el navegador de Undaload",
                            r.alojamiento.nombre()
                        )
                    });
                }
                Ok(Sondeo::ConPuerta | Sondeo::Rechazo(401 | 403)) => {
                    return Err(tf!(
                        "{} pide permiso, cuenta o contraseña para ese enlace",
                        r.alojamiento.nombre()
                    ));
                }
                Ok(Sondeo::Rechazo(429)) => {
                    return Err(tf!(
                        "{} ha puesto un límite por ahora; prueba más tarde o abre el enlace en el navegador de Undaload",
                        r.alojamiento.nombre()
                    ));
                }
                Ok(Sondeo::Rechazo(404)) => {
                    return Err(tf!(
                        "{} no encuentra ese archivo: puede estar borrado o el enlace haber caducado; compruébalo en el navegador de Undaload",
                        r.alojamiento.nombre()
                    ));
                }
                Ok(Sondeo::Rechazo(410)) => {
                    return Err(tf!(
                        "{} ya no tiene ese archivo; pide otro enlace a quien lo compartió",
                        r.alojamiento.nombre()
                    ));
                }
                Ok(Sondeo::Rechazo(codigo)) if salud::se_arregla_esperando(codigo) => {
                    return Err(tf!(
                        "{} falla ahora (error {codigo}); prueba otra vez dentro de un rato",
                        r.alojamiento.nombre()
                    ));
                }
                Ok(Sondeo::Rechazo(codigo)) => {
                    return Err(tf!(
                        "{} ha rechazado el enlace (error {codigo}); ábrelo en el navegador de Undaload",
                        r.alojamiento.nombre()
                    ));
                }
                Err(motivo) if nombre.is_none() => {
                    return Err(undaload_engines::fallos::en_frase(motivo));
                }
                Err(_) => {}
            }
        }
        return Ok(QueHay::Archivo {
            nombre,
            tamano,
            sha256: r.sha256,
            google_sin_analizar,
        });
    }
    let sondeo = motores
        .mirar_archivo(url)
        .await
        .map_err(undaload_engines::fallos::en_frase);
    let videos = motores.videos();
    let listos = videos
        .as_ref()
        .is_some_and(undaload_engines::video::Videos::listo);
    let si_falla = match siguiente(sondeo, es_archivo(url), listos, instalar.videos) {
        Paso::Responder(respuesta) => return *respuesta,
        Paso::Leer { si_falla } => si_falla,
    };
    let videos = videos.ok_or(t!("Aquí no se pueden descargar vídeos"))?;
    leer_con_lo_de_video(&videos, url, si_falla, llega).await
}

/// La lista que dan muchas emisoras para oírlas: dentro lleva su dirección.
pub(crate) fn es_lista_de_emisoras(url: &str) -> bool {
    let ruta = url
        .split(['?', '#'])
        .next()
        .unwrap_or(url)
        .to_ascii_lowercase();
    [".pls", ".m3u", ".xspf"].iter().any(|e| ruta.ends_with(e))
}

/// Las direcciones de una lista que está en `url`. Las que van a medias, como `directo.mp3`, cuelgan de donde está ella.
fn las_de_una_lista(url: &str, bytes: &[u8]) -> impl Iterator<Item = DeFuera> + use<> {
    let base = reqwest::Url::parse(url).ok();
    let carpeta = base.as_ref().map_or("/", |b| b.path());
    let carpeta = Path::new(carpeta).parent().unwrap_or(Path::new("/"));
    let lista = undaload_engines::musica::leer_lista(bytes, carpeta);
    let a_medias = lista.entradas.into_iter().filter_map(move |suya| {
        let entera = base.as_ref()?.join(suya.ruta.to_str()?).ok()?;
        Some(DeFuera {
            url: entera.into(),
            titulo: suya.titulo,
        })
    });
    lista.de_fuera.into_iter().chain(a_medias)
}

/// Mira la primera emisora de una lista que conteste.
fn de_una_lista<'a>(
    motores: &'a EngineManager,
    url: &'a str,
    instalar: Instalar,
    llega: &'a mut (dyn FnMut(Contenido) -> bool + Send),
) -> Pin<Box<dyn Future<Output = Result<QueHay, String>> + Send + 'a>> {
    // Se llaman la una a la otra: sin caja, su tamaño no se acabaría nunca.
    Box::pin(async move {
        /// Las que se prueban, y lo que mide como mucho una lista así.
        const PRUEBAS: usize = 4;
        const TOPE: usize = 256 * 1024;
        let bytes = motores.traer(url, TOPE).await;
        let bytes = bytes.map_err(undaload_engines::fallos::en_frase)?;
        let mut fallo = t!("Esa lista no lleva a ninguna emisora").to_owned();
        for suya in las_de_una_lista(url, &bytes).take(PRUEBAS) {
            // Una lista que lleva a otra no se sigue más.
            if es_lista_de_emisoras(&suya.url) || es_mas_insegura(url, &suya.url) {
                continue;
            }
            match que_hay(motores, &suya.url, instalar, &mut *llega).await {
                Ok(QueHay::Emision(e)) => {
                    return Ok(QueHay::Emision(Emitida {
                        nombre: e.nombre.or(suya.titulo),
                        url: Some(suya.url),
                        ..e
                    }));
                }
                Ok(_) => {}
                Err(no) => fallo = no,
            }
        }
        Err(fallo)
    })
}

/// La emisora a la que lleva una lista.
pub(crate) async fn emisora_de_una_lista(
    motores: &EngineManager,
    url: &str,
) -> Result<Emitida, String> {
    match de_una_lista(motores, url, Instalar::default(), &mut |_| true).await? {
        QueHay::Emision(e) => Ok(e),
        _ => Err(t!("Esa lista no lleva a ninguna emisora").to_owned()),
    }
}

/// Aceptar una dirección que cifra no es aceptar que mande a otra que no.
fn es_mas_insegura(de: &str, a: &str) -> bool {
    va_en_claro(a) && !va_en_claro(de)
}

async fn leer_con_lo_de_video(
    videos: &undaload_engines::video::Videos,
    url: &str,
    si_falla: Option<String>,
    llega: impl FnMut(Contenido) -> bool + Send,
) -> Result<QueHay, String> {
    let leido = videos.mirar_seguido(url, llega).await;
    match leido.map_err(|e| {
        let dicho = undaload_engines::fallos::en_frase(e);
        // Lo que se arregla entrando con la cuenta, o que el vídeo ya no esté, explica más que el error del servidor.
        si_falla
            .filter(|_| {
                !undaload_engines::video::pide_cuenta(&dicho)
                    && !undaload_engines::video::ya_no_esta(&dicho)
            })
            .unwrap_or(dicho)
    })? {
        Contenido::Video(f) => Ok(QueHay::Video(f)),
        Contenido::Lista(l) => Ok(QueHay::Lista(l)),
    }
}

/// Llegan más vídeos de una lista que se está leyendo.
pub fn recibir_tanda(s: &mut State, url: &str, mut tanda: Lista) {
    let Some(pagina) = s.pagina.as_mut().filter(|p| p.url == url) else {
        return;
    };
    pagina.llegando = true;
    match &mut pagina.que {
        Some(Ok(QueHay::Lista(lista))) => lista.elementos.append(&mut tanda.elementos),
        _ => {
            let que = QueHay::Lista(tanda);
            nombrar::de_pagina(s, url, &que);
            if let Some(pagina) = &mut s.pagina {
                pagina.que = Some(Ok(que));
            }
        }
    }
}

/// Llegó lo que hay en una página.
pub fn recibir(s: &mut State, url: &str, que: Result<QueHay, String>) {
    let Some(pagina) = s.pagina.as_mut().filter(|p| p.url == url) else {
        return; // ya se escribió otra cosa
    };
    if let Ok(que) = &que {
        let calidades = que.calidades();
        if !calidades.contains(&pagina.calidad) {
            // Lo más parecido por debajo a lo que se quería; si no lo hay, lo mejor.
            let parecida = match pagina.calidad {
                Calidad::Hasta(tope) => calidades
                    .iter()
                    .find(|c| matches!(c, Calidad::Hasta(alto) if *alto <= tope)),
                _ => None,
            };
            let mayor = match (que, calidades.first()) {
                // «La mejor» puede estar por debajo de lo que se quería.
                (QueHay::Video(f), Some(Calidad::Mejor)) => f
                    .formatos
                    .version(Calidad::Mejor, &Opciones::default())
                    .and_then(|v| v.alto),
                _ => None,
            };
            let vale_la_mejor = match (pagina.calidad, mayor) {
                (Calidad::Hasta(tope), Some(mayor)) => mayor <= u32::from(tope),
                _ => false,
            };
            let elegida = parecida.filter(|_| !vale_la_mejor).or(calidades.first());
            if let Some(elegida) = elegida {
                pagina.calidad = *elegida;
            }
        }
    }
    if let Ok(que) = &que {
        nombrar::de_pagina(s, url, que);
    }
    if let Some(pagina) = &mut s.pagina {
        pagina.que = Some(que);
        pagina.llegando = false;
        // Se pidió sin esperar a que acabara de llegar.
        if std::mem::take(&mut pagina.al_acabar) {
            if pagina.modo.en_pausa {
                runtime::anadir_en_pausa(s);
            } else {
                runtime::anadir(s);
            }
        }
    }
}

impl Emitida {
    /// Cómo se llama: si no lo dice, el sitio en el que está.
    pub fn titulo(&self, pegada: &str) -> String {
        let suya = self.url.as_deref().unwrap_or(pegada);
        self.nombre
            .clone()
            .or_else(|| servidor(suya))
            .unwrap_or_else(|| suya.to_owned())
    }

    fn publicacion(self, pegada: &str) -> Publicacion {
        let titulo = self.titulo(pegada);
        Publicacion::emitida(
            self.url.unwrap_or_else(|| pegada.to_owned()),
            titulo,
            self.directo,
        )
    }
}

/// Ve sin grabarlo lo que se está emitiendo en la página que se mira.
pub fn ver_lo_que_se_emite(s: &mut State) {
    let Some(p) = s.pagina.take() else { return };
    let Some(titulo) = p.video().map(|f| f.titulo.clone()) else {
        s.pagina = Some(p);
        return;
    };
    s.dialogo = None;
    let url = con_lo_sabido(s, &p.url);
    crate::reproduccion::ver_en_linea(s, Publicacion::emitida(url, titulo, Directo::Imagen));
}

/// Ve el vídeo de la dirección pegada sin descargarlo. Si no se puede, como con la búsqueda privada, se dice por qué y el
/// cuadro se queda como estaba.
pub fn ver_sin_descargar(s: &mut State) {
    let Some(p) = &s.pagina else { return };
    let Some(f) = p.video().filter(|f| f.emision.is_none()) else {
        return;
    };
    let publicacion = Publicacion {
        pagina: p.url.clone(),
        titulo: f.titulo.clone(),
        de_audio: solo_suena(f),
        duracion: f.duracion.map(|d| d.as_secs_f64()),
        adulta: undaload_engines::video::web_de_adultos(&p.url),
        directo: None,
        episodio: false,
    };
    let se_puede = !s.preferencias.privada;
    crate::reproduccion::ver_en_linea(s, publicacion);
    if se_puede {
        s.dialogo = None;
        s.pagina = None;
    }
}

/// No trae imagen: se oye.
pub(crate) fn solo_suena(f: &Ficha) -> bool {
    let calidades = f.calidades();
    !calidades.is_empty() && calidades.iter().all(|c| c.es_audio())
}

/// Guarda en Música la emisora de la dirección pegada, sin ponerla.
pub fn seguir_la_emisora(s: &mut State) {
    let Some(p) = s.pagina.take() else { return };
    let Some(Ok(QueHay::Emision(e))) = p.que else {
        s.pagina = Some(p);
        return;
    };
    s.dialogo = None;
    let suya = e.publicacion(&p.url);
    crate::musica::podcast::seguir_emisora(s, suya.pagina, suya.titulo);
}

/// Baja lo que se ha encontrado. Sin haberlo mirado todavía, lo mira.
pub fn bajar(s: &mut State, carpeta: Option<PathBuf>, en_pausa: bool) {
    let Some(pagina) = s.pagina.clone() else {
        mirar(s);
        return;
    };
    let que = match pagina.que {
        None => return,
        Some(Err(_)) => {
            mirar(s);
            return;
        }
        Some(Ok(QueHay::SinCifrar | QueHay::FaltanVideos | QueHay::FaltanGalerias)) => {
            mirar(s);
            return;
        }
        Some(Ok(ref que)) => que.clone(),
    };
    if let QueHay::Emision(e) = que {
        s.dialogo = None;
        s.pagina = None;
        crate::reproduccion::ver_en_linea(s, e.publicacion(&pagina.url));
        return;
    }
    if let QueHay::Copias(lista) = que {
        s.dialogo = None;
        s.pagina = None;
        // Si solo hay copias sin cifrar, el cuadro lo ha dicho antes de llegar aquí.
        let mut pedidas = de_metalink(lista, carpeta, en_pausa);
        for p in &mut pedidas {
            // Lo ha dicho el cuadro, y ha dicho que sí.
            let url = p.enlace.texto().to_owned();
            if va_en_claro(&url) {
                por_la_normal::aceptar(s, &url);
            }
            p.modo = Modo {
                en_pausa: p.modo.en_pausa,
                huella: p.modo.huella.take(),
                copias: std::mem::take(&mut p.modo.copias),
                ..por_la_normal::modo_para(s, &url, true)
            };
        }
        crate::lote::pedir(s, pedidas);
        return;
    }
    let modo = Modo {
        en_pausa,
        ..pagina.modo.clone()
    };
    if let QueHay::Lista(lista) = que {
        if pagina.llegando {
            // En cuanto se sepan todos.
            if let Some(p) = &mut s.pagina {
                p.al_acabar = true;
                p.modo = modo;
            }
            return;
        }
        let lista_seguida = lista.clone();
        let c = Cosa {
            clase: if lista.archivos_directos {
                None
            } else {
                Some(if lista.imagenes {
                    Clase::Imagenes
                } else {
                    Clase::Videos
                })
            },
            ..Cosa::default()
        }
        .de_la_web(&pagina.url);
        if let Some(carpeta) = &carpeta {
            reglas::ofrecer(s, &c, carpeta, &lista.titulo);
        }
        // No se vuelve a pedir sola si la app se cierra: volvería entera, con lo que se ha quitado.
        let con = Con {
            pedido: None,
            ..Con::nuevo(s, &c, carpeta, |carpeta| Pedido::Enlace {
                texto: pagina.url.clone(),
                carpeta,
                calidad: None,
                modo: modo.clone(),
            })
        };
        // El cuadro se queda con lo elegido: solo hay que arreglar eso, o escoger otra carpeta.
        if let Some(motivo) = con.contra {
            s.avisar(Tono::Mal(Sujeto::llamado(&lista.titulo)), motivo);
            return;
        }
        let pedida = DePagina {
            url: pagina.url,
            lista: pagina.eleccion.pedido(&lista),
            calidad: pagina.calidad,
            carpeta: con
                .decidido
                .carpeta
                .clone()
                .or_else(|| {
                    if lista.archivos_directos {
                        s.entorno.descargas.clone().or_else(|| carpeta_de_videos(s))
                    } else if lista.imagenes {
                        s.entorno
                            .descargas
                            .as_ref()
                            .map(|d| d.join(CARPETA_IMAGENES))
                    } else {
                        carpeta_de_videos(s)
                    }
                })
                .map(|c| lista_web::carpeta(&c, &lista)),
            imagenes: lista.imagenes,
            archivos_directos: lista.archivos_directos,
            titulo: lista.titulo,
            modo,
        };
        if !pedida.lista.elegidos.is_empty() {
            if let Some(p) = s.pagina.take().filter(|_| !pedida.imagenes) {
                recordar(s, &p);
                if p.seguir {
                    crate::seguir_webs::seguir_lista(s, &p.url, &lista_seguida);
                }
            }
            s.dialogo = None;
            s.pagina = None;
            bajar_lista(s, pedida, con);
        }
        return;
    }
    // Con su contraseña no es otra vez lo mismo: es lo que le falta para seguir.
    if ya_esta(s, &pagina) && !credenciales::lleva(&pagina.url) {
        runtime::decir_que_ya_esta(s, &Enlace::Pagina(pagina.url.clone()).nombre());
        s.dialogo = None;
        s.pagina = None;
        s.nombrar = None;
        return;
    }
    let ocupa = pagina.pesa();
    let detras = pagina.apellido();
    let mut opciones = match pagina.elegido() {
        Ok(opciones) => opciones,
        // Lo que falla está escrito debajo de su campo.
        Err(_) => return,
    };
    if pagina.emision().is_some() {
        opciones.directo = Some(crate::grabar::pedir(
            pagina.desde_el_principio,
            crate::consultor::ahora(),
        ));
    }
    if matches!(que, QueHay::Video(_)) {
        recordar(s, &pagina);
    }
    let calidad = pagina.calidad;
    let url = pagina.url;
    let (pedido, _) = nombrar::decidido(s, &url);
    // El que se ha enseñado, con su número si ya había otro igual.
    let (titulo, video) = match que {
        QueHay::Archivo {
            nombre,
            tamano,
            sha256,
            google_sin_analizar: _,
        } => {
            let mut modo = modo;
            if modo.huella.is_none() {
                modo.huella = sha256;
            }
            let suelto = Suelto {
                suyo: pedido.is_some(),
                nombre: pedido.or(nombre),
                url,
                tamano,
                carpeta,
                modo,
            };
            s.dialogo = None;
            s.pagina = None;
            let c = Cosa::de_nombre(&suelto.titulo(), tamano).de_la_web(&suelto.url);
            let a_donde = suelto
                .carpeta
                .clone()
                .or_else(|| runtime::segun_regla(s, &c));
            if let Some(libre) = sitio::no_cabe(s, tamano, a_donde.as_deref()) {
                let titulo = suelto.titulo();
                let pendiente = sitio::Pendiente::Archivo(Box::new(suelto));
                sitio::preguntar(s, titulo, tamano.unwrap_or_default(), libre, pendiente);
                return;
            }
            bajar_suelto(s, suelto);
            return;
        }
        QueHay::Video(f) => (
            nombrar::el_que_queda(
                s,
                &format!("{}{detras}", pedido.as_deref().unwrap_or(&f.titulo)),
            ),
            (f.url, f.titulo),
        ),
        QueHay::Lista(_)
        | QueHay::Copias(_)
        | QueHay::Emision(_)
        | QueHay::SinCifrar
        | QueHay::FaltanVideos
        | QueHay::FaltanGalerias => {
            return;
        }
    };
    let titulo_suyo = video.1.clone();
    let pedido = Video {
        clave: url,
        url: video.0,
        titulo: video.1.clone(),
        nombre: match (pedido, detras.is_empty()) {
            (pedido, true) => pedido,
            (Some(pedido), false) => Some(format!("{pedido}{detras}")),
            (None, false) => Some(format!("{}{detras}", nombre_de_obra(&titulo_suyo))),
        },
        queda: titulo,
        calidad,
        opciones,
        carpeta,
        modo,
    };
    let a_donde = pedido
        .carpeta
        .clone()
        .or_else(|| runtime::segun_regla(s, &pedido.cosa()));
    s.dialogo = None;
    s.pagina = None;
    if let Some(libre) = sitio::no_cabe(s, ocupa, a_donde.as_deref()) {
        let titulo = pedido.queda.clone();
        let pendiente = sitio::Pendiente::Video(Box::new(pedido));
        sitio::preguntar(s, titulo, ocupa.unwrap_or_default(), libre, pendiente);
        return;
    }
    bajar_video(s, pedido);
}

/// ¿Está ya en Descargas el vídeo que se mira, tal como se quiere?
#[must_use]
pub fn ya_esta(s: &State, p: &Pagina) -> bool {
    // Otra grabación de la misma emisión es otra cosa.
    if p.emision().is_some() {
        return false;
    }
    let opciones = p.elegido().unwrap_or_default();
    let id = undaload_engines::video::id_con(&p.url, p.calidad, &opciones);
    let suyo = p
        .video()
        .map(|f| undaload_engines::video::id_con(&f.url, p.calidad, &opciones));
    s.filas()
        .iter()
        .any(|f| f.id == id || suyo.as_ref() == Some(&f.id))
        || p.video().is_none() && runtime::ya_esta(s, &Enlace::Pagina(p.url.clone()), p.calidad)
}

/// Un vídeo tal como se quiere.
#[derive(Clone, Debug)]
pub struct Video {
    /// La dirección que se escribió.
    clave: String,
    url: String,
    titulo: String,
    /// El que ha escrito la persona, si lo ha cambiado.
    nombre: Option<String>,
    /// Con el que queda.
    queda: String,
    calidad: Calidad,
    opciones: Opciones,
    /// La elegida a mano.
    pub carpeta: Option<PathBuf>,
    modo: Modo,
}

impl Video {
    /// Lo que se sabe de él, para las reglas de la persona.
    pub(crate) fn cosa(&self) -> Cosa {
        let c = Cosa {
            clase: Some(Clase::Videos),
            nombre: Some(self.titulo.clone()),
            ..Cosa::default()
        };
        c.de_la_web(&self.url)
    }

    /// El identificador que tendrá.
    pub(crate) fn id(&self) -> String {
        undaload_engines::video::id_con(&self.url, self.calidad, &self.opciones)
    }

    fn a_pedido(&self, carpeta: Option<PathBuf>) -> Pedido {
        Pedido::Video {
            clave: self.clave.clone(),
            url: self.url.clone(),
            titulo: self.titulo.clone(),
            nombre: self.nombre.clone(),
            queda: self.queda.clone(),
            calidad: self.calidad.clave().into_owned(),
            opciones: self.opciones.a_json(),
            carpeta,
            modo: self.modo.clone(),
        }
    }

    /// El que se pidió, tal como se quería.
    pub(crate) fn de_pedido(pedido: Pedido) -> Option<Self> {
        let Pedido::Video {
            clave,
            url,
            titulo,
            nombre,
            queda,
            calidad,
            opciones,
            carpeta,
            modo,
        } = pedido
        else {
            return None;
        };
        Some(Self {
            clave,
            url,
            titulo,
            nombre,
            queda,
            calidad: Calidad::desde_clave(&calidad).unwrap_or_default(),
            opciones: Opciones::desde_json(&opciones),
            carpeta,
            modo,
        })
    }
}

/// Baja un vídeo, sin preguntar ya por el sitio.
pub(crate) fn bajar_video(s: &mut State, v: Video) {
    if let Some(carpeta) = &v.carpeta {
        reglas::ofrecer(s, &v.cosa(), carpeta, &v.queda);
    }
    dar_de_alta_video(s, v, None, true);
}

/// Se lo pide al motor. Con `celebrar` lleva a Descargas.
pub(crate) fn dar_de_alta_video(s: &mut State, v: Video, lote: Option<u64>, celebrar: bool) {
    let motores = v.modo.motores(&s.entorno.motores());
    let clave = v.clave.clone();
    let mut con = Con::nuevo(s, &v.cosa(), v.carpeta.clone(), |c| v.a_pedido(c));
    con.lote = lote;
    let (carpeta, contra) = con.a_donde();
    let carpeta = carpeta.or_else(|| carpeta_de_videos(s));
    let queda = v.queda.clone();
    let tarea = async move {
        if let Some(motivo) = contra {
            return Err(motivo);
        }
        motores
            .agregar_video(
                &v.url,
                Some(&v.titulo),
                v.calidad,
                &v.opciones,
                carpeta,
                v.nombre.as_deref(),
            )
            .map_err(undaload_engines::fallos::en_frase)
    };
    if celebrar {
        runtime::alta(s, clave.clone(), queda, true, con, tarea);
    } else {
        runtime::alta_callada(s, clave.clone(), queda, true, con, tarea);
    }
    if let Some(alta) = s.altas.get_mut(&clave) {
        alta.con_su_nombre = true;
    }
}

/// Baja un vídeo nuevo de un canal que se sigue, como se quieren los de su web y en la carpeta del canal.
pub(crate) fn bajar_lo_nuevo(s: &mut State, url: &str, titulo: &str, de: &str) {
    let mut pagina = Pagina::nueva(url.to_owned(), None);
    como_siempre(s, &mut pagina);
    let video = Video {
        clave: url.to_owned(),
        url: url.to_owned(),
        titulo: titulo.to_owned(),
        nombre: None,
        queda: nombre_de_obra(titulo),
        calidad: pagina.calidad,
        opciones: pagina.opciones,
        carpeta: carpeta_de_videos(s).map(|c| c.join(nombre_de_obra(de))),
        modo: Modo::default(),
    };
    dar_de_alta_video(s, video, None, false);
}

/// Baja lo que se está viendo en línea como se baja desde la búsqueda, sin salir de donde se está.
pub(crate) fn bajar_lo_que_se_ve(s: &mut State, url: &str, titulo: &str) {
    let video = Video {
        clave: url.to_owned(),
        url: url.to_owned(),
        titulo: titulo.to_owned(),
        nombre: None,
        queda: nombre_de_obra(titulo),
        calidad: Calidad::default(),
        opciones: Opciones::default(),
        carpeta: None,
        modo: Modo::default(),
    };
    dar_de_alta_video(s, video, None, false);
}

/// Lo elegido de una lista, con cómo y dónde se quiere.
struct DePagina {
    url: String,
    titulo: String,
    lista: DeLista,
    calidad: Calidad,
    /// Es una galería de imágenes.
    imagenes: bool,
    /// La lista contiene enlaces estables de archivos compartidos.
    archivos_directos: bool,
    /// La suya, ya con su nombre.
    carpeta: Option<PathBuf>,
    modo: Modo,
}

fn bajar_lista(s: &mut State, pedida: DePagina, con: Con) {
    let motores = pedida.modo.motores(&s.entorno.motores());
    let buzon = s.entorno.buzon();
    runtime::alta(
        s,
        pedida.url.clone(),
        pedida.titulo.clone(),
        true,
        con,
        async move {
            let (url, titulo) = (pedida.url.clone(), pedida.titulo.clone());
            let (clave, avisa) = (url.clone(), buzon.clone());
            let (fin, faltan) = tokio::task::spawn_blocking(move || {
                let entra = |id: &str| avisa.enviar(crate::fuera::Noticia::entra(&clave, id));
                dar_de_alta_lista(&motores, &pedida, &entra)
            })
            .await
            .map_err(|e| undaload_engines::fallos::frase(&e))?;
            if fin.as_ref().is_err_and(|e| e == *YA_ESTAN) {
                buzon.enviar(Evento::ListaAlDia(url, titulo));
            } else if let Some(faltan) = faltan.filter(|_| fin.is_ok()) {
                buzon.enviar(Evento::Faltan(url, faltan));
            }
            fin
        },
    );
}

textos! { /// Lo que se dice al pedir una lista de la que ya se tiene todo.
const YA_ESTAN: &str = t!("Ya los tienes todos"); }

/// De una lista vale con que entre alguno: el fallo de los demás no quita los que sí.
fn dar_de_alta_lista(
    motores: &EngineManager,
    pedida: &DePagina,
    entra: &(dyn Fn(&str) + Sync),
) -> (Result<String, String>, Option<Faltan>) {
    let Some(carpeta) = &pedida.carpeta else {
        return (Err(t!("No hay carpeta donde guardarlos").to_owned()), None);
    };
    let hecho = if pedida.archivos_directos {
        let mut alta = AltaDeLista::default();
        for (_, archivo) in &pedida.lista.elegidos {
            match motores.agregar_directa_con_huella(
                &archivo.url,
                Some(&archivo.titulo),
                Some(carpeta.to_path_buf()),
                archivo.sha256.as_deref(),
            ) {
                Ok(id) if alta.ids.contains(&id) => alta.ya_estaban += 1,
                Ok(id) => {
                    entra(&id);
                    alta.ids.push(id);
                }
                Err(error) => alta.fallos.push((
                    archivo.url.clone(),
                    archivo.titulo.clone(),
                    undaload_engines::fallos::en_frase(error),
                )),
            }
        }
        Ok(alta)
    } else if pedida.imagenes {
        motores.agregar_imagenes(&pedida.lista, carpeta)
    } else {
        motores.agregar_lista(&pedida.lista, pedida.calidad, &Opciones::default(), carpeta)
    };
    let hecho = match hecho {
        Ok(hecho) => hecho,
        Err(e) => return (Err(undaload_engines::fallos::en_frase(e)), None),
    };
    // Cada uno, y no solo el primero: de ahí sale que lo privado y lo de adultos no se nombre fuera.
    for id in &hecho.ids {
        entra(id);
    }
    let fin = match (hecho.ids.into_iter().next(), hecho.fallos.first()) {
        (Some(id), _) => Ok(id),
        (None, Some((_, _, motivo))) => Err(motivo.clone()),
        (None, None) => Err((*YA_ESTAN).to_owned()),
    };
    let faltan = (!hecho.fallos.is_empty()).then_some(Faltan {
        de: pedida.lista.elegidos.len(),
        cuales: hecho.fallos,
    });
    (fin, faltan)
}

/// Las copias que cifran o, si no hay ninguna, todas.
fn las_mejores(copias: Vec<String>) -> Vec<String> {
    let (en_claro, cifradas): (Vec<String>, Vec<String>) =
        copias.into_iter().partition(|c| va_en_claro(c));
    if cifradas.is_empty() {
        en_claro
    } else {
        cifradas
    }
}

/// ¿Hay algún archivo que solo se da sin cifrar?
pub fn solo_en_claro(lista: &[DeMetalink]) -> bool {
    lista
        .iter()
        .any(|a| a.copias.iter().all(|c| va_en_claro(c)))
}

/// Lo que hay que pedir de una lista de copias: cada archivo, de todos sus sitios a la vez y con su huella.
pub(crate) fn de_metalink(
    lista: Vec<DeMetalink>,
    carpeta: Option<PathBuf>,
    en_pausa: bool,
) -> Vec<Pedida> {
    lista
        .into_iter()
        .filter_map(|a| {
            let mut copias = las_mejores(a.copias).into_iter();
            let enlace = Enlace::leer(&copias.next()?)?;
            let copias: Vec<String> = copias.collect();
            Some(Pedida {
                modo: Modo {
                    en_pausa,
                    en_orden: false,
                    huella: a.huella,
                    copias,
                    en_claro: false,
                    por_tor: false,
                    por_la_normal: false,
                    elegidos: None,
                },
                ..Pedida::simple(enlace, carpeta.clone())
            })
        })
        .collect()
}

/// El archivo que hay en una dirección, con cómo y dónde se quiere.
#[derive(Clone, Debug)]
pub struct Suelto {
    pub url: String,
    pub nombre: Option<String>,
    /// El nombre lo ha escrito la persona.
    pub suyo: bool,
    /// Lo que ocupa, si lo ha dicho el servidor.
    pub tamano: Option<u64>,
    pub carpeta: Option<PathBuf>,
    pub modo: Modo,
}

impl Suelto {
    fn titulo(&self) -> String {
        self.nombre
            .clone()
            .unwrap_or_else(|| Enlace::Pagina(self.url.clone()).nombre())
    }
}

/// Baja un archivo de una web, sin preguntar ya por el sitio.
pub(crate) fn bajar_suelto(s: &mut State, suelto: Suelto) {
    let motores = suelto.modo.motores(&s.entorno.motores());
    let titulo = suelto.titulo();
    let Suelto {
        url,
        nombre,
        suyo,
        tamano,
        carpeta,
        modo,
    } = suelto;
    let c = Cosa::de_nombre(&titulo, tamano).de_la_web(&url);
    if let Some(carpeta) = &carpeta {
        reglas::ofrecer(s, &c, carpeta, &titulo);
    }
    let con = Con::nuevo(s, &c, carpeta, |carpeta| Pedido::Enlace {
        texto: url.clone(),
        carpeta,
        calidad: None,
        modo: modo.clone(),
    });
    let (carpeta, contra) = con.a_donde();
    runtime::alta(s, url.clone(), titulo, true, con, async move {
        if let Some(motivo) = contra {
            return Err(motivo);
        }
        let id = motores
            .agregar_directa_con_copias(
                &url,
                &modo.copias,
                nombre.as_deref(),
                carpeta,
                modo.huella.as_deref(),
            )
            .map_err(undaload_engines::fallos::en_frase)?;
        if let Some(nombre) = nombre.filter(|_| suyo) {
            apuntar_nombre(&motores, &id, &nombre);
        }
        Ok(id)
    });
}

/// Los vídeos de una lista que no se han podido añadir.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Faltan {
    /// Cuántos se pidieron.
    pub de: usize,
    /// Dirección, título y por qué no.
    pub cuales: Vec<(String, String, String)>,
}

impl Faltan {
    fn aviso(&self) -> String {
        tf!(
            "Se han añadido {} de {}",
            self.de - self.cuales.len(),
            self.de
        )
    }

    fn nombres(&self) -> String {
        const A_LA_VISTA: usize = 3;
        let mut dichos: Vec<String> = self
            .cuales
            .iter()
            .take(A_LA_VISTA)
            .map(|(_, titulo, _)| tf!("«{titulo}»"))
            .collect();
        match self.cuales.len().saturating_sub(A_LA_VISTA) {
            0 => {}
            1 => dichos.push(t!("y otro más").to_owned()),
            n => dichos.push(tf!("y otros {n}")),
        }
        tf!("Faltan {}", dichos.join(", "))
    }
}

/// Dice cuántos han entrado, y deja a la vista cada uno de los que no con su motivo.
pub(crate) fn contar_los_que_faltan(s: &mut State, faltan: Faltan) {
    s.avisar(Tono::Mal(Sujeto::llamado(faltan.nombres())), faltan.aviso());
    for (url, titulo, motivo) in faltan.cuales {
        let alta = Alta {
            titulo,
            fallo: Some(motivo),
            de_la_web: true,
            ..Alta::default()
        };
        s.altas.insert(url, alta);
    }
}

/// Carpeta de los vídeos si no se elige otra.
pub fn carpeta_de_videos(s: &State) -> Option<PathBuf> {
    s.entorno.descargas.as_ref().map(|d| d.join(CARPETA))
}

/// Lo que la persona ha escrito se enseña tal cual. Si no se puede guardar, solo se pierde eso.
fn apuntar_nombre(motores: &EngineManager, id: &str, nombre: &str) {
    if let Err(e) = motores.store().guardar_nombre(id, nombre) {
        undaload_sistema::diario::anotar("nombres", e);
    }
}

textos! { /// Por qué no ha entrado una que no cifra. En su fila hay un botón para seguir.
pub(crate) const NO_CIFRA: &str =
    t!("No cifra: por el camino podría verse o cambiarse. No se ha descargado nada"); }
textos! { pub(crate) const NO_CIFRA_LA_CLAVE: &str =
t!("No cifra: tu contraseña viajaría a la vista. No se ha mandado"); }

textos! { /// Lo mismo, con la búsqueda privada puesta.
pub(crate) const NO_CIFRA_POR_TOR: &str =
    t!("No cifra, y por Tor lo leería quien lleva la salida. No se ha descargado nada"); }

pub(crate) fn sin_permiso(url: &str, por_tor: bool) -> &'static str {
    if por_tor {
        *NO_CIFRA_POR_TOR
    } else if credenciales::lleva(url) {
        *NO_CIFRA_LA_CLAVE
    } else {
        *NO_CIFRA
    }
}

/// La dirección por la que hay que pedirlo: la misma o, si no cifra, la cifrada de ese sitio.
///
/// # Errors
/// Si solo se puede sin cifrar y nadie lo ha aceptado.
pub(crate) async fn sin_que_se_vea(motores: &EngineManager, url: String) -> Result<String, String> {
    match motores.por_donde(&url).await {
        PorDonde::TalCual => Ok(url),
        PorDonde::Cifrada(cifrada) => Ok(cifrada),
        PorDonde::HayQuePreguntar => Err(sin_permiso(&url, motores.va_por_tor()).to_owned()),
    }
}

/// Mira qué hay en una dirección y lo baja sin preguntar, para cuando se pegan varias. Dice cada una que `entra`.
pub async fn bajar_directo(
    motores: &EngineManager,
    url: String,
    carpeta: Option<PathBuf>,
    descargas: Option<PathBuf>,
    calidad: Calidad,
    modo: &Modo,
    entra: &(dyn Fn(&str) + Sync),
) -> Result<(String, Option<Faltan>), String> {
    let url = sin_que_se_vea(motores, url).await?;
    // Con su huella ya se sabe que es un archivo.
    if modo.huella.is_some() || !modo.copias.is_empty() {
        let vale = |c: &&String| modo.en_claro || !va_en_claro(c);
        let copias: Vec<String> = modo.copias.iter().filter(vale).cloned().collect();
        return motores
            .agregar_directa_con_copias(&url, &copias, None, carpeta, modo.huella.as_deref())
            .map(|id| (id, None))
            .map_err(undaload_engines::fallos::en_frase);
    }
    // Llega de un diálogo que ya ha avisado de que las páginas instalan lo de vídeo; de una
    // dirección con pinta de archivo no avisó, así que no lo instala.
    let instalar = Instalar {
        videos: !es_archivo(&url),
        galerias: false,
    };
    let que = que_hay(motores, &url, instalar, |_| true).await?;
    let de_serie = |suya: &str| carpeta.clone().or(descargas.as_ref().map(|d| d.join(suya)));
    let carpeta_de_imagenes = de_serie(CARPETA_IMAGENES);
    let carpeta_de_videos = de_serie(CARPETA);
    match que {
        QueHay::Archivo { nombre, sha256, .. } => motores
            .agregar_directa_con_huella(&url, nombre.as_deref(), carpeta, sha256.as_deref())
            .map(|id| (id, None))
            .map_err(undaload_engines::fallos::en_frase),
        QueHay::Video(f) => motores
            .agregar_video(
                &f.url,
                Some(&f.titulo),
                calidad,
                &Opciones::default(),
                carpeta_de_videos,
                None,
            )
            .map(|id| (id, None))
            .map_err(undaload_engines::fallos::en_frase),
        QueHay::Lista(lista) => {
            let (fin, faltan) = dar_de_alta_lista(
                motores,
                &DePagina {
                    url,
                    lista: Eleccion::default().pedido(&lista),
                    calidad,
                    carpeta: if lista.archivos_directos {
                        carpeta.or(descargas)
                    } else if lista.imagenes {
                        carpeta_de_imagenes
                    } else {
                        carpeta_de_videos
                    }
                    .map(|c| lista_web::carpeta(&c, &lista)),
                    imagenes: lista.imagenes,
                    archivos_directos: lista.archivos_directos,
                    titulo: lista.titulo,
                    modo: modo.clone(),
                },
                entra,
            );
            fin.map(|id| (id, faltan))
        }
        QueHay::Copias(lista) => {
            // En un lote cada enlace es una descarga: de la lista, la primera.
            let Some(uno) = lista.into_iter().next() else {
                return Err((*ES_UNA_PAGINA).to_owned());
            };
            let copias = las_mejores(uno.copias);
            let Some((primera, demas)) = copias.split_first() else {
                return Err((*ES_UNA_PAGINA).to_owned());
            };
            if va_en_claro(primera) && !modo.en_claro {
                return Err(sin_permiso(primera, motores.va_por_tor()).to_owned());
            }
            motores
                .agregar_directa_con_copias(
                    primera,
                    demas,
                    Some(&uno.nombre),
                    carpeta,
                    uno.huella.as_deref(),
                )
                .map(|id| (id, None))
                .map_err(undaload_engines::fallos::en_frase)
        }
        QueHay::FaltanGalerias => {
            Err(t!("Es una web de imágenes: pega la dirección sola para ver qué lleva").to_owned())
        }
        QueHay::Emision(_) => {
            Err(t!("Es una emisión: pega su dirección sola para oírla o verla").to_owned())
        }
        QueHay::SinCifrar => Err(sin_permiso(&url, motores.va_por_tor()).to_owned()),
        QueHay::FaltanVideos => Err((*ES_UNA_PAGINA).to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pegar una dirección que no cifra no le pide nada: se pregunta, y solo al aceptarlo se mira qué hay.
    #[test]
    fn a_una_web_sin_cifrar_no_se_le_pide_nada_hasta_aceptarlo() {
        let base = std::env::temp_dir().join(format!("undaload-sin-cifrar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let entorno = runtime::Entorno::en(&base.join("datos"), &base.join("bajadas"));
        let mut s = State {
            entorno: entorno.expect("entorno"),
            ..State::default()
        };
        for (url, dicho) in [
            ("http://127.0.0.1:9/a.zip", "podría ver o cambiar"),
            ("ftp://ana:secreto@127.0.0.1:9/a.zip", "tu contraseña"),
        ] {
            s.pagina = None;
            s.largo_enlace = 0;
            s.dialogo = Some(Dialogo::Anadir {
                texto: rune::TextEdit::new(url),
                carpeta: None,
            });
            let hasta_saberlo = |s: &mut State| {
                let limite = std::time::Instant::now() + std::time::Duration::from_secs(20);
                while s.pagina.as_ref().is_none_or(|p| p.que.is_none()) {
                    assert!(std::time::Instant::now() < limite, "no contesta");
                    std::thread::sleep(std::time::Duration::from_millis(5));
                    runtime::poll(s, 0.0, &mut rune::Tx::default());
                }
            };
            al_escribir(&mut s);
            hasta_saberlo(&mut s);
            let p = s.pagina.as_ref().expect("se mira");
            assert_eq!(p.que, Some(Ok(QueHay::SinCifrar)));
            assert!(!p.modo.en_claro, "nadie lo ha aceptado");
            assert!(aviso_sin_cifrar(url, false, false).contains(dicho));

            runtime::anadir(&mut s);
            let p = s.pagina.as_ref().expect("sigue delante");
            assert!(p.modo.en_claro && p.que.is_none(), "ahora sí se mira");
            hasta_saberlo(&mut s);
            assert!(s.altas.is_empty(), "y mirar no lo baja");
        }
        let _ = std::fs::remove_dir_all(base);
    }

    /// Si su servidor también cifra, el cuadro se queda con esa dirección y no hay nada que preguntar.
    #[test]
    fn si_tambien_esta_cifrada_es_la_que_se_queda() {
        let (antes, cifrada) = ("http://a.example/x.zip", "https://a.example/x.zip");
        let mut s = State {
            dialogo: Some(Dialogo::Anadir {
                texto: rune::TextEdit::new(antes),
                carpeta: None,
            }),
            pagina: Some(Pagina::nueva(antes.into(), None)),
            ..State::default()
        };
        cambiar_a_cifrada(&mut s, "http://otra.example/x.zip", cifrada);
        assert_eq!(escrita(&s).as_deref(), Some(antes), "llegó tarde");
        cambiar_a_cifrada(&mut s, antes, cifrada);
        assert_eq!(escrita(&s).as_deref(), Some(cifrada));
        let hay = QueHay::Archivo {
            nombre: Some("x.zip".into()),
            tamano: None,
            sha256: None,
            google_sin_analizar: false,
        };
        recibir(&mut s, cifrada, Ok(hay));
        assert!(matches!(
            s.pagina.as_ref().and_then(|p| p.que.as_ref()),
            Some(Ok(QueHay::Archivo { .. }))
        ));
    }

    #[test]
    fn lo_que_va_a_medias_en_una_lista_cuelga_de_donde_esta_ella() {
        let lista = "\u{feff}#EXTM3U\n\n# Un comentario\n#EXTINF:-1,La de siempre\ndirecto.mp3?sid=1\n\
                     ../otra/baja.aac\n/raiz.mp3\nhttps://b.example/x.mp3\n";
        let hay: Vec<_> =
            las_de_una_lista("https://a.example/radio/hoy/l.m3u?t=1", lista.as_bytes())
                .map(|d| (d.url, d.titulo))
                .collect();
        let suelta = |url: &str| (url.to_owned(), None);
        assert_eq!(
            hay,
            [
                suelta("https://b.example/x.mp3"),
                (
                    "https://a.example/radio/hoy/directo.mp3?sid=1".to_owned(),
                    Some("La de siempre".to_owned())
                ),
                suelta("https://a.example/radio/otra/baja.aac"),
                suelta("https://a.example/raiz.mp3"),
            ]
        );
    }

    /// De una lista de copias se usan las que cifran. Si algún archivo no tiene ninguna, hay que decirlo.
    #[test]
    fn de_una_lista_de_copias_se_usan_las_que_cifran() {
        let de = |copias: &[&str]| DeMetalink {
            nombre: "a.iso".into(),
            tamano: None,
            huella: Some("a".repeat(64)),
            copias: copias.iter().map(|c| (*c).to_owned()).collect(),
        };
        let mezcla = de(&[
            "http://a.example/a.iso",
            "https://b.example/a.iso",
            "ftp://c.example/a.iso",
        ]);
        let ninguna = de(&["http://a.example/a.iso", "ftp://c.example/a.iso"]);
        assert!(!solo_en_claro(std::slice::from_ref(&mezcla)));
        assert!(solo_en_claro(&[mezcla.clone(), ninguna.clone()]));
        let pedidas = de_metalink(vec![mezcla, ninguna], None, false);
        assert_eq!(pedidas[0].enlace.texto(), "https://b.example/a.iso");
        assert!(pedidas[0].modo.copias.is_empty());
        assert_eq!(pedidas[1].enlace.texto(), "http://a.example/a.iso");
        assert!(
            pedidas.iter().all(|p| !p.modo.en_claro),
            "nadie lo ha aceptado"
        );
    }

    /// Al reabrir la app o al reintentar, un trozo no puede volver como el vídeo entero.
    #[test]
    fn un_video_se_vuelve_a_pedir_con_todo_lo_que_se_eligio() {
        let v = Video {
            clave: "https://youtu.be/a".into(),
            url: "https://www.youtube.com/watch?v=a".into(),
            titulo: "Corto".into(),
            nombre: Some("El mío (0.10-0.25)".into()),
            queda: "El mío (0.10-0.25)".into(),
            calidad: Calidad::Hasta(480),
            opciones: Opciones {
                trozo: Some(Trozo {
                    desde: 10,
                    hasta: Some(25),
                }),
                ligero: true,
                ..Opciones::default()
            },
            carpeta: None,
            modo: Modo {
                en_pausa: true,
                ..Modo::default()
            },
        };
        let guardado = serde_json::to_vec(&v.a_pedido(Some("/tmp/x".into()))).expect("json");
        let pedido: Pedido = serde_json::from_slice(&guardado).expect("pedido");
        let vuelto = Video::de_pedido(pedido).expect("vídeo");
        assert_eq!(vuelto.id(), v.id());
        assert_eq!(vuelto.opciones, v.opciones);
        assert_eq!(vuelto.modo, v.modo, "se añadió en pausa");
        assert_eq!((vuelto.nombre, vuelto.queda), (v.nombre, v.queda));
        assert_eq!(vuelto.carpeta, Some("/tmp/x".into()));
    }

    /// Una regla que lleva a un disco que no está para la lista sin perder lo que se había quitado.
    #[test]
    fn una_lista_que_no_puede_ir_a_su_sitio_no_cierra_el_cuadro() {
        let mut s = State::default();
        let url = "https://v.example/lista";
        s.dialogo = Some(Dialogo::Anadir {
            texto: rune::TextEdit::new(url),
            carpeta: None,
        });
        let elementos = ["a", "b"].map(|t| undaload_engines::video::ElementoLista {
            url: format!("https://v.example/{t}"),
            titulo: t.into(),
            ..Default::default()
        });
        let lista = Lista {
            titulo: "Curso".into(),
            elementos: elementos.to_vec(),
            completa: true,
            ..Lista::default()
        };
        s.pagina = Some(Pagina::nueva(url.into(), Some(Ok(QueHay::Lista(lista)))));
        crate::lista_web::alternar(&mut s, 0);
        s.preferencias.reglas.todas = vec![reglas::Regla {
            cuando: reglas::Cuando::Clase(Clase::Videos),
            carpeta: "/Volumes/No está puesto/Vídeos".into(),
            idioma: None,
            limite: crate::reglas::Limite::default(),
        }];
        bajar(&mut s, None, false);
        assert!(s.dialogo.is_some() && s.altas.is_empty());
        let p = s.pagina.as_ref().expect("sigue");
        let Some(Ok(QueHay::Lista(lista))) = &p.que else {
            panic!("sigue la lista");
        };
        assert_eq!(p.eleccion.elegidos(lista), [1]);
    }

    #[test]
    fn no_se_instala_nada_sin_respuesta_ni_sin_avisar() {
        let no_existe = || Err("Esa dirección no existe (error 404)".to_owned());
        let falta = Paso::Responder(Box::new(Ok(QueHay::FaltanVideos)));
        let leer = Paso::Leer { si_falla: None };
        // Sin respuesta, se cuenta y punto: ni se ofrece instalar aunque se haya aceptado.
        for instalar in [false, true] {
            assert!(matches!(
                siguiente(no_existe(), false, false, instalar),
                Paso::Responder(r) if r.as_ref().as_ref().is_err_and(|e| e.contains("404"))
            ));
        }
        // Una página, sin lo de vídeo: primero se dice; aceptado, se lee.
        for sondeo in [Sondeo::Pagina, Sondeo::Rechazo(403)] {
            assert_eq!(siguiente(Ok(sondeo.clone()), false, false, false), falta);
            assert_eq!(siguiente(Ok(sondeo), false, false, true), leer);
        }
        // Ya instalado, se prueba aunque la web no contestara, pero si tampoco puede se cuenta
        // el 404 y no «no sé bajar de esa página».
        assert!(matches!(
            siguiente(no_existe(), false, true, false),
            Paso::Leer { si_falla: Some(e) } if e.contains("404")
        ));
        // Un archivo que el servidor niega o que no existe no es un vídeo.
        let radio = undaload_engines::directa::DeEmisora::default();
        for listos in [false, true] {
            let paso = siguiente(Ok(Sondeo::Emisora(radio.clone())), false, listos, false);
            assert!(
                matches!(&paso, Paso::Responder(r) if matches!(**r, Ok(QueHay::Emision(_)))),
                "una emisora se oye, y lo que falte se dice al ofrecerla: {paso:?}"
            );
        }
        assert!(matches!(
            siguiente(Ok(Sondeo::Rechazo(403)), true, true, false),
            Paso::Responder(r) if r.as_ref().as_ref().is_err_and(|e| e.contains("403"))
        ));
        assert!(matches!(
            siguiente(no_existe(), true, true, false),
            Paso::Responder(r) if r.is_err()
        ));
    }

    #[test]
    fn un_trozo_se_escribe_como_se_lee_en_el_reproductor() {
        assert_eq!(segundos("1:05"), Some(65));
        assert_eq!(segundos("1:02:05"), Some(3_725));
        assert_eq!(segundos("90"), Some(90));
        assert_eq!(segundos("2.30"), Some(150));
        for mal in ["", "a", "1:75", "1:2:3:4", "-3", "1:"] {
            assert_eq!(segundos(mal), None, "{mal}");
        }
        let campos = |desde: &str, hasta: &str| CamposTrozo {
            desde: rune::TextEdit::new(desde),
            hasta: rune::TextEdit::new(hasta),
        };
        let dura = Some(std::time::Duration::from_secs(100));
        assert_eq!(campos("", "").leer(dura), Ok(None));
        let hasta = Trozo {
            desde: 0,
            hasta: Some(30),
        };
        assert_eq!(campos("", "0:30").leer(dura), Ok(Some(hasta)));
        assert!(
            campos("0:30", "0:10")
                .leer(dura)
                .unwrap_err()
                .contains("después")
        );
        assert!(campos("2:00", "").leer(dura).unwrap_err().contains("1:40"));
        assert!(campos("dos", "").leer(dura).unwrap_err().contains("1:05"));
    }

    #[test]
    fn cada_web_recuerda_como_se_quiso_la_ultima_vez() {
        for (url, web) in [
            ("https://www.YouTube.com/watch?v=a", Some("youtube.com")),
            ("https://m.youtube.com:443/a", Some("youtube.com")),
            ("https://vimeo.com?x=1", Some("vimeo.com")),
            ("nada", None),
        ] {
            assert_eq!(servidor(url).as_deref(), web);
        }
        let mut s = State::default();
        let mut p = Pagina::nueva("https://www.youtube.com/watch?v=a".into(), None);
        p.calidad = Calidad::Mp3;
        p.opciones.subtitulos = Subtitulos::Ninguno;
        recordar(&mut s, &p);
        let mut otra = Pagina::nueva("https://youtube.com/watch?v=b".into(), None);
        como_siempre(&s, &mut otra);
        assert_eq!(otra.calidad, Calidad::Mp3);
        assert_eq!(otra.opciones.subtitulos, Subtitulos::Ninguno);
        let mut de_otra = Pagina::nueva("https://vimeo.com/1".into(), None);
        como_siempre(&s, &mut de_otra);
        assert_eq!(de_otra.calidad, Calidad::default());
        // En privado no se apunta por dónde se pasa.
        s.preferencias.privada = true;
        p.url = "https://otra.example/1".into();
        recordar(&mut s, &p);
        assert_eq!(s.preferencias.por_web.len(), 1);
    }

    #[test]
    fn de_lo_que_manda_el_navegador_solo_se_ve_la_direccion() {
        let con = "https://c.example/m.m3u8?t=1#undaload=%7B%22pagina%22%3A%22https%3A%2F%2Fw.example%2Fver%3Fsesion%3D9%22%2C%22titulo%22%3A%22Charla%22%7D";
        let mut s = State {
            dialogo: Some(Dialogo::Anadir {
                texto: rune::TextEdit::new(con),
                carpeta: None,
            }),
            ..State::default()
        };
        guardar_manifiestos(&mut s);
        let url = escrita(&s).expect("sigue siendo una página");
        assert_eq!(url, "https://c.example/m.m3u8?t=1");
        let entera = con_lo_sabido(&s, &url);
        assert!(!entera.contains("sesion"), "{entera}");
        let suelto = Manifiesto::leer(&entera).expect("lo es");
        assert_eq!(suelto.titulo.as_deref(), Some("Charla"));
        assert_eq!(web_de(&entera).as_deref(), Some("w.example"));
    }

    #[test]
    fn distingue_un_archivo_de_una_pagina() {
        for si in [
            "https://ejemplo.org/a/libro.PDF",
            "https://ejemplo.org/x.tar.gz?token=1",
            "http://ejemplo.org/v/clip.mp4#t=3",
        ] {
            assert!(es_archivo(si), "{si}");
        }
        for no in [
            "https://ejemplo.zip",
            "https://ejemplo.org/",
            "https://www.youtube.com/watch?v=aqz-KE-bpKQ",
            "https://ejemplo.org/pagina.html",
        ] {
            assert!(!es_archivo(no), "{no}");
        }
    }

    #[test]
    fn lo_que_llega_de_otra_direccion_no_cuenta_y_la_calidad_existe() {
        let mut s = State {
            pagina: Some(Pagina::nueva("https://a.example/v".into(), None)),
            ..State::default()
        };
        let solo_audio = QueHay::Video(Ficha {
            url: "https://a.example/v".into(),
            titulo: "Un tema".into(),
            formatos: undaload_engines::video::Formatos::leer(&serde_json::json!({
                "formats": [{"format_id": "a", "vcodec": "none", "acodec": "mp3"}],
            })),
            ..Ficha::default()
        });
        recibir(&mut s, "https://b.example/v", Ok(solo_audio.clone()));
        assert!(s.pagina.as_ref().unwrap().que.is_none());
        recibir(&mut s, "https://a.example/v", Ok(solo_audio));
        assert_eq!(s.pagina.as_ref().unwrap().calidad, Calidad::SoloAudio);
    }
}
