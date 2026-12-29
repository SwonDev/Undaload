//! Una dirección web en el buscador: se propone abrirla en el navegador de Undaload. Intro hace lo de siempre, que con
//! un enlace es ver qué hay para bajar y con unas letras, buscarlas.

use rune::{Key, KeyEvent, Mods, TextEdit};
use undaload_engines::formatos;
use undaload_navega::direccion::{self, Entrada};

use crate::enlace::Enlace;
use crate::formato;
use crate::navegador::puente;
use crate::runtime;
use crate::state::State;
use crate::sugerencias;
use crate::webs;

/// Lo que se propone mientras se escribe.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WebEscrita {
    /// La dirección a la que se iría.
    pub url: Option<String>,
    /// Es la portada de una web que aún no está entre las de la persona: se le puede preguntar siempre.
    pub por_anadir: bool,
    /// La que está señalada con las flechas.
    pub elegida: Option<usize>,
}

/// Lo que se puede hacer con ella, en el orden en que sale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hacer {
    Abrir,
    /// Ver qué hay para bajar.
    Bajar,
    Buscar,
    /// Buscar siempre en ella.
    Anadir,
}

impl Hacer {
    pub fn dice(self) -> &'static str {
        match self {
            Self::Abrir => t!("Abrir en el navegador de Undaload"),
            Self::Bajar => t!("Ver qué se puede descargar"),
            Self::Buscar => t!("Buscarlo en las fuentes"),
            Self::Anadir => t!("Añadir web"),
        }
    }
}

impl WebEscrita {
    /// Las propuestas, si lo escrito es una web.
    pub fn propuestas(&self, escrito: &str) -> Vec<Hacer> {
        if self.url.is_none() {
            return Vec::new();
        }
        let enlace = Enlace::leer(escrito).is_some();
        let mut suyas = vec![
            Hacer::Abrir,
            if enlace { Hacer::Bajar } else { Hacer::Buscar },
        ];
        suyas.extend(self.por_anadir.then_some(Hacer::Anadir));
        suyas
    }
}

/// «libro.epub» y «fotos.zip» son archivos, aunque haya webs que acaban así. Con una barra o «https» ya no hay duda.
fn es_un_archivo(escrito: &str) -> bool {
    /// También son formatos, pero lo corriente es que sean una web. Las de dos letras, como «.py», son de un país.
    const DE_WEB: [&str; 8] = ["com", "org", "app", "pub", "one", "int", "run", "band"];
    !escrito.contains('/')
        && escrito.rsplit_once('.').is_some_and(|(_, final_)| {
            final_.len() > 2
                && !DE_WEB.iter().any(|w| final_.eq_ignore_ascii_case(w))
                && formatos::de_extension(final_).is_some()
        })
}

/// La página que abre lo escrito. Un torrent, un archivo o lo de la red de casa no es una web a la que ir.
pub(crate) fn web_en(escrito: &str) -> Option<String> {
    let escrito = escrito.trim();
    if es_un_archivo(escrito) || !matches!(Enlace::leer(escrito), None | Some(Enlace::Pagina(_))) {
        return None;
    }
    match direccion::entender(escrito) {
        Entrada::Ir(url) => Some(url),
        _ => None,
    }
}

/// ¿Es la portada de una web que aún no se ha añadido? Una página de dentro suele ser de lo que se quiere bajar.
fn por_anadir(s: &State, url: &str) -> bool {
    let portada = url
        .split_once("://")
        .and_then(|(_, resto)| resto.split_once('/'))
        .is_none_or(|(_, ruta)| ruta.is_empty());
    let suya = direccion::sitio(url);
    let ya_esta = s
        .preferencias
        .webs
        .iter()
        .any(|w| direccion::sitio(&w.plantilla) == suya);
    portada && suya.is_some() && !ya_esta
}

/// Ha cambiado lo escrito.
pub fn mirar(s: &mut State) {
    let url = web_en(&s.consulta.text);
    s.web_escrita = WebEscrita {
        por_anadir: url.as_deref().is_some_and(|url| por_anadir(s, url)),
        url,
        elegida: None,
    };
    sugerencias::mirar(s);
}

pub fn quitar(s: &mut State) {
    s.web_escrita = WebEscrita::default();
    sugerencias::quitar(s);
}

/// Las flechas señalan una y Escape las quita. Dice si la tecla era suya.
pub fn tecla(s: &mut State, ev: &KeyEvent) -> bool {
    let todas = s.web_escrita.propuestas(&s.consulta.text);
    let cuantas = todas.len();
    if cuantas == 0 {
        return sugerencias::tecla(s, ev);
    }
    if ev.mods != Mods::default() {
        return false;
    }
    if ev.key == Key::Escape {
        quitar(s);
        return true;
    }
    let Some(elegida) = sugerencias::con_flechas(&ev.key, cuantas, s.web_escrita.elegida) else {
        return false;
    };
    s.web_escrita.elegida = elegida;
    // El teclado sigue en el campo: a quien no ve la pantalla hay que decirle cuál es.
    if let Some(i) = s.web_escrita.elegida {
        s.anuncios.push(todas[i].dice().to_owned());
    }
    true
}

/// Intro: la señalada y, sin ninguna, lo de siempre.
pub fn aceptar(s: &mut State) {
    if sugerencias::aceptar(s) {
        return;
    }
    let todas = s.web_escrita.propuestas(&s.consulta.text);
    let elegida = s.web_escrita.elegida.and_then(|i| todas.get(i).copied());
    hacer(s, elegida.unwrap_or(Hacer::Buscar));
}

pub fn hacer(s: &mut State, que: Hacer) {
    let WebEscrita { url, .. } = std::mem::take(&mut s.web_escrita);
    match (que, url) {
        (Hacer::Abrir, Some(url)) => {
            s.consulta = TextEdit::new("");
            puente::abrir(s, Some(url));
        }
        (Hacer::Anadir, Some(url)) => {
            s.consulta = TextEdit::new("");
            webs::abrir_con(s, &url);
        }
        _ => runtime::buscar(s),
    }
}

/// «Abre archive.org en el navegador» y «abre el navegador», dicho al asistente. Lo de fuera es si va a una web.
pub fn pedida_en(frase: &str) -> Option<Option<String>> {
    const VERBOS: [&str; 9] = [
        "abre ",
        "abreme ",
        "abrir ",
        "ve a ",
        "vete a ",
        "entra en ",
        "llevame a ",
        "open ",
        "go to ",
    ];
    const DONDE: [&str; 7] = [
        " en el navegador",
        " en tu navegador",
        " en el navegador de undaload",
        " in the browser",
        " in your browser",
        "在浏览器中",
        "在浏览器里",
    ];
    let limpia = frase.trim().trim_end_matches(['.', '!', '。', '！']);
    // «用浏览器打开 archive.org».
    let limpia = limpia
        .strip_prefix("用浏览器打开")
        .or_else(|| limpia.strip_prefix("打开"))
        .map_or_else(
            || limpia.to_owned(),
            |resto| format!("open {}", resto.trim()),
        );
    let llana = formato::llano(&limpia);
    let verbo = VERBOS.iter().find(|v| llana.starts_with(**v))?;
    let resto = llana[verbo.len()..].trim();
    if matches!(
        resto,
        "el navegador" | "tu navegador" | "el navegador de undaload" | "the browser" | "浏览器"
    ) {
        return Some(None);
    }
    let sin_donde = DONDE
        .iter()
        .fold(resto, |r, d| r.strip_suffix(d).unwrap_or(r));
    let sin_que = [
        "la web de ",
        "la web ",
        "la pagina de ",
        "la pagina ",
        "la ",
    ]
    .iter()
    .find_map(|q| sin_donde.strip_prefix(q))
    .unwrap_or(sin_donde);
    // La dirección se toma como se escribió: sin tildes ni mayúsculas podría ser otra.
    let escrita = limpia
        .split_whitespace()
        .find(|p| formato::llano(p) == sin_que)?;
    web_en(escrita).map(Some)
}

textos! { pub(crate) const EN_EL_MAC: &str = t!("El navegador de Undaload está en el Mac. Desde aquí, abre la web en el de tu móvil."); }

/// Si el mensaje pide ir a una web, la abre. No hace falta el modelo. Desde el móvil no se abre nada en el Mac.
pub(crate) fn atender(s: &mut State, frase: &str) -> bool {
    let Some(url) = pedida_en(frase) else {
        return false;
    };
    let desde_el_movil = s.casa.movil.habla;
    let dicho = match url.as_deref().and_then(direccion::sitio) {
        _ if desde_el_movil => EN_EL_MAC.to_owned(),
        Some(sitio) => tf!("Abro {sitio} en el navegador de Undaload."),
        None => t!("Abro el navegador de Undaload.").to_owned(),
    };
    runtime::dice_la_persona(s, frase);
    s.mensajes.push(crate::state::Mensaje::nuevo(
        crate::state::Rol::Asistente,
        dicho,
    ));
    if !desde_el_movil {
        puente::abrir(s, url);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn con(escrito: &str) -> State {
        let mut s = State {
            consulta: TextEdit::new(escrito),
            ..State::default()
        };
        mirar(&mut s);
        s
    }

    #[test]
    fn solo_una_web_se_propone_abrir_y_siempre_la_primera() {
        for (escrito, propone) in [
            ("https://archive.org/details/nosferatu", Some(Hacer::Bajar)),
            ("archive.org", Some(Hacer::Buscar)),
            ("  gutenberg.org/ebooks/2000 ", Some(Hacer::Buscar)),
            ("Nosferatu, de 1922", None),
            ("informe.pdf", None),
            ("El Quijote.epub", None),
            ("quijote.epub", None),
            ("fotos.zip", None),
            ("undaload.app", Some(Hacer::Buscar)),
            (
                "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567",
                None,
            ),
            ("http://192.168.1.1", None),
            ("", None),
        ] {
            let s = con(escrito);
            let hay = s.web_escrita.propuestas(&s.consulta.text);
            let mut toca = propone.map_or(Vec::new(), |otra| vec![Hacer::Abrir, otra]);
            // De la portada de una web, además, que se busque siempre en ella.
            if matches!(escrito, "archive.org" | "undaload.app") {
                toca.push(Hacer::Anadir);
            }
            assert_eq!(hay, toca, "{escrito}");
        }
    }

    #[test]
    fn las_flechas_dan_la_vuelta_pasando_por_lo_escrito_y_escape_las_quita() {
        let mut s = con("archive.org");
        let mut va = Vec::new();
        for _ in 0..4 {
            assert!(tecla(&mut s, &Key::Down.into()));
            va.push(s.web_escrita.elegida);
        }
        assert_eq!(va, [Some(0), Some(1), Some(2), None]);
        let dichas = [Hacer::Abrir, Hacer::Buscar, Hacer::Anadir].map(Hacer::dice);
        assert_eq!(s.anuncios, dichas, "se oye cuál es");
        assert!(tecla(&mut s, &Key::Up.into()));
        assert_eq!(s.web_escrita.elegida, Some(2));
        assert!(tecla(&mut s, &Key::Escape.into()));
        assert!(!tecla(&mut s, &Key::Down.into()), "ya no hay ninguna");
        assert_eq!(s.consulta.text, "archive.org", "lo escrito se queda");
    }

    /// Quien ya sabe en qué web está pega su dirección: se abre el cuadro de siempre, con ella puesta.
    #[test]
    fn de_la_portada_de_una_web_se_propone_anadirla() {
        let mut s = con("https://biblioteca.example/");
        let suyas = s.web_escrita.propuestas(&s.consulta.text);
        assert_eq!(suyas.last(), Some(&Hacer::Anadir));
        // Sin red privada disponible nada sale a la red en esta prueba.
        s.entorno.infra.privada(true);
        hacer(&mut s, Hacer::Anadir);
        let Some(crate::state::Dialogo::Web(cuadro)) = &s.dialogo else {
            panic!("se abre el cuadro");
        };
        assert_eq!(cuadro.direccion.text, "https://biblioteca.example/");
        assert!(s.consulta.text.is_empty());
    }

    #[test]
    fn se_entiende_dicho_al_asistente_y_lo_demas_es_del_modelo() {
        for (frase, web) in [
            (
                "Abre archive.org en el navegador",
                Some(Some("https://archive.org/")),
            ),
            ("abre https://www.gutenberg.org/ebooks/2000", {
                Some(Some("https://www.gutenberg.org/ebooks/2000"))
            }),
            (
                "Ve a la web es.wikipedia.org.",
                Some(Some("https://es.wikipedia.org/")),
            ),
            (
                "Open archive.org in the browser",
                Some(Some("https://archive.org/")),
            ),
            (
                "用浏览器打开 archive.org",
                Some(Some("https://archive.org/")),
            ),
            ("Abre el navegador", Some(None)),
            ("Abre la biblioteca", None),
            ("Abre Nosferatu", None),
            ("Abre quijote.epub", None),
            ("Abre los ajustes de macOS", None),
            ("¿Qué es archive.org?", None),
        ] {
            let dicho = pedida_en(frase);
            assert_eq!(dicho.as_ref().map(Option::as_deref), web, "{frase}");
        }
    }
}
