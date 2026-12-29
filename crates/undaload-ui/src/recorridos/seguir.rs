//! Lo nuevo de lo que se sigue, de la fuente a la lista de descargas.

use super::{Persona, con_ajustes, datos, en_el_llavero, internet, mac, recorrido};
use crate::canales::Canal;
use crate::state::State;

const MIB: usize = 1 << 20;
/// Lo que muchos sitios meten en sus direcciones para saber de quién son.
const CLAVE: &str = "clave-de-la-persona";

/// Un `.torrent` de un archivo, con huellas inventadas: vale para que entre en la lista.
pub(super) fn torrent(nombre: &str, tamano: usize) -> Vec<u8> {
    let trozos = tamano.div_ceil(MIB);
    let mut t = format!(
        "d4:infod6:lengthi{tamano}e4:name{}:{nombre}12:piece lengthi{MIB}e6:pieces{}:",
        nombre.len(),
        trozos * 20
    )
    .into_bytes();
    t.extend(std::iter::repeat_n(7, trozos * 20));
    t.extend(b"ee");
    t
}

/// El canal, con estas entregas de 50 MB. Se titulan como su archivo, sin las carpetas de su dirección.
pub(super) fn rss(entregas: &[&str]) -> String {
    let entradas: String = entregas
        .iter()
        .map(|nombre| {
            let url = format!("https://canal.prueba/{nombre}.torrent?de={CLAVE}");
            let titulo = nombre.rsplit('/').next().unwrap_or(nombre);
            internet::poner(&url, torrent(titulo, 50 * MIB));
            format!(
                "<item><title>{titulo}</title><guid>{nombre}</guid><enclosure url=\"{url}\" \
                 type=\"application/x-bittorrent\" length=\"{}\"/></item>",
                50 * MIB
            )
        })
        .collect();
    format!("<rss version=\"2.0\"><channel><title>Mi canal</title>{entradas}</channel></rss>")
}

pub(super) const EL_CANAL: &str = "https://canal.prueba/rss";

fn en_la_lista(s: &State, nombre: &str) -> bool {
    s.filas().iter().any(|f| f.nombre.contains(nombre))
}

fn es_novedad(s: &State, nombre: &str) -> bool {
    s.novedades.iter().any(|r| r.hit.title.contains(nombre))
}

recorrido!(
    /// Un canal que baja solo y el disco lleno: se dice, no se pierde al cerrar y se baja cuando hay sitio. Su
    /// dirección, que lleva una clave, no queda escrita en claro.
    un_canal_baja_solo_aunque_no_quepa_a_la_primera,
    || {
        con_ajustes(|p| {
            p.canales = vec![Canal {
                id: "c1".into(),
                nombre: "Mi canal".into(),
                bajar: true,
                ..Canal::default()
            }];
        });
        en_el_llavero("c1", &format!("{EL_CANAL}?de={CLAVE}"));
        internet::poner(EL_CANAL, rss(&["Vieja"]));
        let mut p = Persona::abre();
        p.hasta("se lee por primera vez", |s| {
            s.motivos_seguido.contains_key("c1")
        });
        assert!(p.s().novedades.is_empty(), "lo que ya había no es nuevo");
        p.cierra();

        internet::poner(EL_CANAL, rss(&["Vieja", "Recien"]));
        mac::queda_en_el_disco(Some(10 * MIB as u64));
        let mut p = Persona::abre();
        p.hasta("sale en Novedades", |s| es_novedad(s, "Recien"));
        p.sin_que("se baja sin caber", |s| {
            en_la_lista(s, "Recien") || !s.altas.is_empty()
        });
        let dichos = p.dichos();
        assert!(dichos.iter().any(|d| d.contains("No cabe")), "{dichos:?}");
        p.cierra();
        let escrito = std::fs::read_to_string(datos().join("novedades.json")).expect("guardado");
        assert!(escrito.contains("Recien"));
        assert!(!escrito.contains(CLAVE), "la clave no va en claro");

        // Sigue sin caber, y ya no está en el canal: lo que se guardó tiene que bastar.
        internet::poner(EL_CANAL, rss(&["Vieja"]));
        let mut p = Persona::abre();
        p.hasta("sigue en Novedades", |s| es_novedad(s, "Recien"));
        p.cierra();

        mac::queda_en_el_disco(None);
        let mut p = Persona::abre();
        p.hasta("se baja sola", |s| en_la_lista(s, "Recien"));
        p.hasta("deja de ser novedad", |s| !es_novedad(s, "Recien"));
        assert!(!en_la_lista(p.s(), "Vieja"));
    }
);

recorrido!(
    /// Lo que se baja desde Novedades deja de estar en ellas, y no vuelve al reabrir.
    lo_que_se_baja_deja_de_ser_novedad,
    || {
        con_ajustes(|p| {
            p.canales = vec![Canal {
                id: "c1".into(),
                nombre: "Mi canal".into(),
                ..Canal::default()
            }];
        });
        en_el_llavero("c1", EL_CANAL);
        internet::poner(EL_CANAL, rss(&["Vieja"]));
        let mut p = Persona::abre();
        p.hasta("se lee por primera vez", |s| {
            s.motivos_seguido.contains_key("c1")
        });
        p.cierra();
        internet::poner(EL_CANAL, rss(&["Vieja", "Elegida", "Quieta"]));
        let mut p = Persona::abre();
        p.hasta("salen en Novedades", |s| {
            es_novedad(s, "Elegida") && es_novedad(s, "Quieta")
        });
        p.rt.update(|s, _| {
            let suya = s.novedades.iter().find(|r| r.hit.title == "Elegida");
            let suya = suya.expect("se acaba de ver").clone();
            crate::runtime::descargar(s, &suya);
        });
        // La fila puede salir en la lista un momento antes de que se confirme que ha entrado.
        p.hasta("entra y deja de ser novedad", |s| {
            en_la_lista(s, "Elegida") && !es_novedad(s, "Elegida")
        });
        assert!(es_novedad(p.s(), "Quieta"));
        p.cierra();
        let p = Persona::abre();
        assert!(!es_novedad(p.s(), "Elegida") && es_novedad(p.s(), "Quieta"));
    }
);
