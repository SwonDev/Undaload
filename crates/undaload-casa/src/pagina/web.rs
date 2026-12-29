//! Lo que es la página en sí: va dentro de la app y no trae nada de fuera.

use std::sync::LazyLock;

use bytes::Bytes;
use hyper::Response;
use hyper::header::{CONTENT_TYPE, HeaderValue};

use super::Mando;
use crate::escucha::{Respuesta, lleno};

macro_rules! iconos {
    ($($nombre:literal),+ $(,)?) => {
        [$(($nombre, include_str!(concat!("../../../../assets/icons/", $nombre, ".svg")))),+]
    };
}

/// Los de la app, tal cual: al cambiar uno allí cambia aquí.
const ICONOS: &[(&str, &str)] = &iconos![
    "descarga",
    "descarga-cubeta-lleno",
    "descarga-flecha",
    "lupa",
    "lupa-lleno",
    "biblioteca",
    "biblioteca-lleno",
    "enviar",
    "compartir",
    "pausar",
    "seguir",
    "quitar",
    "mas",
    "musica",
    "pelicula",
    "documento",
    "hecho",
    "alerta",
    "volver",
    "desplegar",
    "asistente",
    "asistente-lleno",
    "menos",
    "portatil",
    "pista-anterior",
    "siguiente",
    "retroceder",
    "adelantar",
    "volumen",
    "silencio",
];

static PORTADA: LazyLock<String> = LazyLock::new(|| {
    let simbolos: String = ICONOS
        .iter()
        .filter_map(|(nombre, svg)| {
            let (_, resto) = svg.split_once('>')?;
            let dentro = resto.rsplit_once("</svg>")?.0;
            Some(format!(
                r#"<symbol id="i-{nombre}" viewBox="0 0 24 24">{dentro}</symbol>"#
            ))
        })
        .collect();
    include_str!("../web/index.html").replace("<!--iconos-->", &simbolos)
});
const ESTILO: &str = include_str!("../web/estilo.css");
const GUION: &str = include_str!("../web/pagina.js");
const AGUA: &str = include_str!("../web/agua.js");
const UNDINE: &str = include_str!("../web/undine.js");
const CHARLA: &str = include_str!("../web/charla.js");
const MANDO: &str = include_str!("../web/mando.js");
/// Para ponerla en la pantalla de inicio. Sin colores: los pone la página, que sigue el tema de la app.
const MANIFIESTO: &str = r##"{"name":"Undaload","short_name":"Undaload","lang":"es","start_url":"/","scope":"/","display":"standalone","icons":[{"src":"/icono.png","sizes":"256x256","type":"image/png","purpose":"any"}],"shortcuts":[{"name":"Undine","url":"/#undine"},{"name":"Buscar","url":"/#buscar"}]}"##;
pub(crate) const ICONO: &[u8] = include_bytes!("../../../../assets/icono-puntos.png");

/// El sentido de sus textos en los catálogos: aquí la clave es el literal entero, con sus huecos `${…}`.
const SENTIDO: &str = "página del móvil";

/// En el idioma de la app, el mismo en el que llega lo que contesta el Mac. Se cambian los textos enteros, entre sus
/// comillas o sus etiquetas, y no se toca nada más.
fn en_su_idioma(fuente: &'static str) -> Bytes {
    let suyos = undaload_idioma::del_sentido(SENTIDO);
    if suyos.is_empty() {
        return fuente.into();
    }
    let mut dicho = fuente.to_owned();
    for (clave, suyo) in suyos {
        for (abre, cierra) in [("\"", "\""), ("`", "`"), (">", "<")] {
            let entero = [abre, clave, cierra].concat();
            if dicho.contains(&entero) {
                dicho = dicho.replace(&entero, &[abre, suyo, cierra].concat());
            }
        }
    }
    let idioma = undaload_idioma::actual().id();
    dicho
        .replace("lang=\"es\"", &format!("lang=\"{idioma}\""))
        .replace("\"lang\":\"es\"", &format!("\"lang\":\"{idioma}\""))
        .into()
}

pub(super) fn dar(camino: &str, mando: &dyn Mando) -> Option<Respuesta> {
    let (tipo, datos) = match camino {
        "/" => ("text/html; charset=utf-8", en_su_idioma(&PORTADA)),
        "/estilo.css" => ("text/css; charset=utf-8", ESTILO.into()),
        "/tema.css" => ("text/css; charset=utf-8", mando.colores().into()),
        "/pagina.js" => ("text/javascript; charset=utf-8", en_su_idioma(GUION)),
        "/agua.js" => ("text/javascript; charset=utf-8", AGUA.into()),
        "/undine.js" => ("text/javascript; charset=utf-8", UNDINE.into()),
        "/charla.js" => ("text/javascript; charset=utf-8", en_su_idioma(CHARLA)),
        "/mando.js" => ("text/javascript; charset=utf-8", en_su_idioma(MANDO)),
        "/manifiesto.webmanifest" => ("application/manifest+json", en_su_idioma(MANIFIESTO)),
        "/icono.png" | "/favicon.ico" => ("image/png", Bytes::from_static(ICONO)),
        _ => return None,
    };
    let mut r = Response::new(lleno(datos));
    r.headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static(tipo));
    Some(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_portada_lleva_los_iconos_que_usa_y_nada_de_fuera() {
        let portada = PORTADA.clone();
        let guiones = [GUION, AGUA, UNDINE, CHARLA, MANDO];
        let usados = [portada.as_str(), &guiones.concat(), MANIFIESTO].concat();
        for trozo in usados.split("#i-").skip(1) {
            let fin = trozo.find(|c: char| !c.is_ascii_lowercase() && c != '-');
            let nombre = &trozo[..fin.unwrap_or(trozo.len())];
            if !nombre.is_empty() {
                assert!(ICONOS.iter().any(|(n, _)| *n == nombre), "falta «{nombre}»");
            }
        }
        assert!(
            ICONOS
                .iter()
                .all(|(n, _)| portada.contains(&format!("id=\"i-{n}\"")))
        );
        for ajeno in [
            "http://", "https://", "//cdn", "style=", "onclick", "<script>",
        ] {
            let propio = usados
                .replace("http://www.w3.org", "")
                .replace("https://${", "");
            assert!(!propio.contains(ajeno), "{ajeno}");
        }
        assert!(
            guiones
                .iter()
                .all(|g| !g.contains("innerHTML") && !g.contains("eval("))
        );
        // Los que piden por su nombre los que dibujan con él: también tienen que estar.
        for nombre in [
            "seguir", "pausar", "volumen", "silencio", "hecho", "alerta", "menos",
        ] {
            assert!(ICONOS.iter().any(|(n, _)| *n == nombre), "falta «{nombre}»");
        }
        assert!(serde_json::from_str::<serde_json::Value>(MANIFIESTO).is_ok());
        assert!(!ESTILO.contains("url(") && !ESTILO.contains("@import"));
    }

    /// Una comilla o una etiqueta en una traducción rompería la página.
    #[test]
    fn en_cada_idioma_se_cambian_los_textos_y_no_el_codigo() {
        use undaload_idioma::Idioma;

        assert_eq!(en_su_idioma(GUION), GUION.as_bytes());
        for idioma in [Idioma::Ingles, Idioma::Chino] {
            undaload_idioma::con(idioma, || {
                let suyos = undaload_idioma::del_sentido(SENTIDO);
                for fuente in [&PORTADA, GUION, CHARLA, MANDO, MANIFIESTO] {
                    let suya = String::from_utf8(en_su_idioma(fuente).to_vec()).unwrap();
                    for signo in ['"', '`', '<', '{', '('] {
                        let cuantos = |t: &str| t.matches(signo).count();
                        assert_eq!(cuantos(&suya), cuantos(fuente), "{idioma:?}: {signo}");
                    }
                    let en_espanol = |t: &str| t.contains("\"es\"");
                    assert_eq!(
                        en_espanol(&suya),
                        suyos.is_empty() && en_espanol(fuente),
                        "{idioma:?}"
                    );
                }
            });
        }
    }
}
