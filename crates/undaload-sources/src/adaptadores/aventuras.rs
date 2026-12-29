//! Aventuras gráficas que sus dueños dejan repartir gratis y que se abren con `ScummVM`. La lista va dentro de la app:
//! para enseñarla no se le pregunta a nadie.
//!
//! Se bajan de donde las publica el propio proyecto `ScummVM` en `SourceForge`, y Dračí historie, de la web de su autor.
//! Cada permiso se leyó el 28-dic-2026 en `permiso_en`. Quedan fuera las que no lo tienen escrito, y dos que sí:
//! The White Chamber, porque su autor pide en su página que no se reparta desde otro sitio, y The Secret of Tremendous
//! Corporation, que en su página solo viene para Windows y Linux.

use crate::category::Category;
use crate::hit::SearchHit;
use crate::idioma::Idioma;
use crate::juego::{Encaje, Juego, Partida, Permiso, Pieza};
use crate::source::SourceKind;

use super::comunes::{contiene_todos, resultado};

/// Con lo que también se encuentran.
const TEMAS: &str = "aventura gráfica clásico clásica retro gratis gratuito scummvm";
const SOURCEFORGE: &str = "https://downloads.sourceforge.net/project/scummvm/extras/";
const CARPETAS: &str = "https://sourceforge.net/projects/scummvm/files/extras/";
/// De dónde se puede bajar una: lo que no empiece así no es de esta lista.
pub const ORIGENES: [&str; 2] = [SOURCEFORGE, "https://www.ucw.cz/draci-historie/binary/"];

struct Aventura {
    titulo: &'static str,
    /// Cómo más la puede llamar quien la busca.
    tambien: &'static str,
    autor: &'static str,
    /// En qué idioma se abre y cómo se le dice a la persona. Sin nombre, no consta.
    idioma: (&'static str, Option<&'static str>),
    edicion: Option<&'static str>,
    genero: &'static str,
    /// Lo mismo en cada enlace de descarga.
    origen: &'static str,
    /// Archivo, bytes y SHA-256. El juego, delante.
    piezas: &'static [(&'static str, u64, &'static str)],
    pagina: &'static str,
    permiso_en: &'static str,
    /// La licencia, si tiene nombre.
    licencia: Option<&'static str>,
}

const LISTA: [Aventura; 8] = [
    Aventura {
        titulo: "Dráscula: The Vampire Strikes Back",
        tambien: "drácula el vampiro",
        autor: "Alcachofa Soft",
        idioma: ("es", Some("Español")),
        edicion: None,
        genero: "Aventura gráfica",
        origen: "Drascula_%20The%20Vampire%20Strikes%20Back/",
        piezas: &[
            (
                "drascula-1.0.zip",
                32_842_993,
                "b731f6cb5a22ba8b4c3b3362f570b9a10a67b6cb0b395394b19a94b36e4e42de",
            ),
            (
                "drascula-audio-2.0.zip",
                36_531_704,
                "7e6afba36eed13dd02e0360119e9a6a8d0e7b334ddc11d7c46ab7faceb8fe401",
            ),
            (
                "drascula-int-1.1.zip",
                34_855_203,
                "24d894925c02993d0cd59013cd228b5e5c68c77d0dc57045a2aa2aba4e344388",
            ),
        ],
        pagina: "Drascula_%20The%20Vampire%20Strikes%20Back/",
        permiso_en: "https://metadata.ftp-master.debian.org/changelogs/main/d/drascula/drascula_1.0+ds4-2_copyright",
        licencia: None,
    },
    Aventura {
        titulo: "Lure of the Temptress",
        tambien: "",
        autor: "Revolution Software",
        idioma: ("es", Some("Español")),
        edicion: None,
        genero: "Aventura gráfica",
        origen: "Lure%20of%20the%20Temptress/",
        piezas: &[(
            "lure-es-1.1.zip",
            2_176_970,
            "9306b9faad8c0a8189d3cbbfead511fc4d993655cc845cb8e15369baed2f7bb7",
        )],
        pagina: "Lure%20of%20the%20Temptress/",
        permiso_en: "https://metadata.ftp-master.debian.org/changelogs/main/l/lure-of-the-temptress/lure-of-the-temptress_1.1+ds3-1_copyright",
        licencia: None,
    },
    Aventura {
        titulo: "Sołtys",
        tambien: "soltys",
        autor: "L.K. Avalon",
        idioma: ("es", Some("Español")),
        edicion: None,
        genero: "Aventura gráfica",
        origen: "Soltys/",
        piezas: &[(
            "soltys-es-v1.0.zip",
            3_527_349,
            "913db60d16a3c7faa2f8d02a09ea925792614bfebdc46c6df8f89ac277a35302",
        )],
        pagina: "Soltys/",
        permiso_en: "https://raw.githubusercontent.com/gentoo/gentoo/master/licenses/Soltys",
        licencia: None,
    },
    Aventura {
        titulo: "Beneath a Steel Sky",
        tambien: "bajo un cielo de acero",
        autor: "Revolution Software",
        // Los textos se piden en español: si no los tiene, sale en inglés.
        idioma: ("es", None),
        edicion: Some("En CD, con voces"),
        genero: "Aventura gráfica",
        origen: "Beneath%20a%20Steel%20Sky/",
        piezas: &[(
            "bass-cd-1.2.zip",
            69_377_781,
            "53209b9400eab6fd7fa71518b2f357c8de75cfeaa5ba57024575ab79cc974593",
        )],
        pagina: "Beneath%20a%20Steel%20Sky/",
        permiso_en: "https://metadata.ftp-master.debian.org/changelogs/main/b/beneath-a-steel-sky/beneath-a-steel-sky_0.0372-9_copyright",
        licencia: None,
    },
    Aventura {
        titulo: "Flight of the Amazon Queen",
        tambien: "",
        autor: "John Passfield, Steve Stamatiadis",
        idioma: ("en", Some("Inglés")),
        edicion: Some("En CD, con voces"),
        genero: "Aventura gráfica",
        origen: "Flight%20of%20the%20Amazon%20Queen/",
        piezas: &[(
            "FOTAQ_Talkie-1.1.zip",
            33_744_817,
            "a25cdd5e003a0a5e402af99b218cc7ea81ad032cb36b8c05df3bd1167038d8a8",
        )],
        pagina: "Flight%20of%20the%20Amazon%20Queen/",
        permiso_en: "https://metadata.ftp-master.debian.org/changelogs/main/f/flight-of-the-amazon-queen/flight-of-the-amazon-queen_1.0.0-11_copyright",
        licencia: None,
    },
    Aventura {
        titulo: "Dračí historie",
        tambien: "draci historie dragon history historia de dragones",
        autor: "NoSense",
        idioma: ("en", Some("Inglés")),
        edicion: None,
        genero: "Aventura gráfica",
        origen: ORIGENES[1],
        piezas: &[(
            "dh-en-2012.zip",
            3_310_860,
            "807c625902051639a35871da2c5138615ae2c327c5f12eebb8dd22628874ae23",
        )],
        pagina: "https://www.ucw.cz/draci-historie/index-en.html",
        permiso_en: "https://www.ucw.cz/draci-historie/index-en.html",
        licencia: Some("GPL 2.0"),
    },
    Aventura {
        titulo: "Sfinx",
        tambien: "",
        autor: "L.K. Avalon",
        idioma: ("en", Some("Inglés")),
        edicion: None,
        genero: "Aventura gráfica",
        origen: "Sfinx/",
        piezas: &[(
            "sfinx-en-v1.1.zip",
            16_549_117,
            "f516b30a046526f78cbc923d8f907d267ab964ccd9b770afc72350e8d467ec4d",
        )],
        pagina: "Sfinx/",
        permiso_en: "https://fredygames.com/media/games/sfinx/LICENSE.txt",
        licencia: None,
    },
    Aventura {
        titulo: "DreamWeb",
        tambien: "",
        autor: "Neil Dodwell, David Dew",
        idioma: ("es", Some("Español")),
        edicion: Some("En CD, con voces"),
        genero: "Aventura para adultos",
        origen: "Dreamweb/",
        piezas: &[(
            "dreamweb-cd-es-1.1.zip",
            171_154_186,
            "1f10045952d2348d2775c05c0b95ff4f35c60d6e9be109893157ef63d4444803",
        )],
        pagina: "Dreamweb/",
        permiso_en: "https://raw.githubusercontent.com/gentoo/gentoo/master/licenses/Dreamweb",
        licencia: None,
    },
];

fn entera(base: &str, resto: &str) -> String {
    if resto.starts_with("https://") {
        resto.to_owned()
    } else {
        format!("{base}{resto}")
    }
}

/// Las que casan con `texto`; vacío, todas. `ya_hay` dice cuáles trae otra fuente, y esas no se repiten.
pub fn buscar(texto: &str, ya_hay: impl Fn(&str) -> bool) -> Vec<(SearchHit, Juego)> {
    let palabras = crate::rank::palabras_clave(texto);
    LISTA
        .iter()
        .filter(|a| {
            let pajar = format!("{} {} {} {TEMAS}", a.titulo, a.genero, a.tambien);
            !ya_hay(a.titulo) && contiene_todos(&pajar, &palabras)
        })
        .map(una)
        .collect()
}

fn una(a: &Aventura) -> (SearchHit, Juego) {
    let mut hit = resultado(SourceKind::Aventuras, Category::Games, a.titulo.to_owned());
    hit.size = Some(a.piezas.iter().map(|(_, bytes, _)| bytes).sum());
    hit.source_url = Some(entera(CARPETAS, a.pagina));
    hit.idioma = match a.idioma {
        (_, None) => Idioma::NoDice,
        ("es", _) => Idioma::Castellano,
        ("en", _) => Idioma::Ingles,
        _ => Idioma::Otro,
    };
    hit.procedencia.autor = Some(a.autor.to_owned());
    hit.procedencia.licencia = Some(
        a.licencia
            .unwrap_or(t!("Gratis, con permiso de sus dueños"))
            .to_owned(),
    );
    hit.procedencia.licencia_url = Some(a.permiso_en.to_owned());
    let origen = entera(SOURCEFORGE, a.origen);
    let piezas = a.piezas.iter().map(|(nombre, bytes, sha256)| Pieza {
        nombre: (*nombre).to_owned(),
        url: format!("{origen}{nombre}"),
        tamano: Some(*bytes),
        sha256: (*sha256).to_owned(),
    });
    let juego = Juego {
        genero: Some(a.genero.to_owned()),
        temas: vec![a.tambien.to_owned(), TEMAS.to_owned()],
        idioma: a.idioma.1.map(str::to_owned),
        edicion: a.edicion,
        permiso: Permiso::Dado(match a.licencia {
            Some(l) => tf!("{l}, de {}", a.autor),
            None => tf!("Gratis, con permiso de {}", a.autor),
        }),
        graficos: Some(t!("Los mismos: se reparte el juego entero").to_owned()),
        encaje: Encaje::SegunSuAutor,
        partida: Some(Partida {
            piezas: piezas.collect(),
            idioma: a.idioma.0.to_owned(),
        }),
        ..Juego::default()
    };
    (hit, juego)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cada_aventura_dice_de_quien_es_con_que_permiso_y_de_donde_sale() {
        let todas = buscar("", |_| false);
        assert_eq!(todas.len(), LISTA.len());
        for (hit, juego) in &todas {
            let cual = &hit.title;
            assert!(hit.procedencia.autor.is_some(), "{cual}");
            for enlace in [&hit.source_url, &hit.procedencia.licencia_url] {
                let enlace = enlace.as_deref().expect(cual);
                assert!(enlace.starts_with("https://"), "{enlace}");
                // Su web pide que no se la recorra: aquí no se le pregunta nada.
                assert!(!enlace.contains("scummvm.org"), "{enlace}");
            }
            assert!(
                matches!(&juego.permiso, Permiso::Dado(p) if !p.is_empty()),
                "{cual}"
            );
            let partida = juego.partida.as_ref().expect(cual);
            for p in &partida.piezas {
                assert!(ORIGENES.iter().any(|o| p.url.starts_with(o)), "{}", p.url);
                assert!(p.nombre.ends_with(".zip") && p.url.ends_with(&p.nombre));
                assert!(!p.url.contains(' ') && !p.url.contains(".."), "{}", p.url);
                assert!(p.tamano.is_some_and(|t| t > 1_000_000), "{cual}");
                assert!(
                    p.sha256.len() == 64 && p.sha256.bytes().all(|b| b.is_ascii_hexdigit()),
                    "{cual}: {}",
                    p.sha256
                );
            }
        }
    }

    #[test]
    fn se_buscan_por_su_nombre_y_no_se_repiten() {
        let nombres = |texto: &str| -> Vec<String> {
            buscar(texto, |_| false)
                .into_iter()
                .map(|(h, _)| h.title)
                .collect()
        };
        assert_eq!(nombres("drácula"), ["Dráscula: The Vampire Strikes Back"]);
        assert_eq!(nombres("soltys"), ["Sołtys"]);
        assert_eq!(nombres("aventura gráfica").len(), LISTA.len());
        assert!(nombres("monkey island").is_empty());
        // Con la fuente que ya las trae, solo queda la que ella no tiene.
        let sin = buscar("", |t| t != "Dračí historie");
        assert_eq!(sin.len(), 1);
    }
}
