//! Cuánto deja preguntar cada servicio, según lo que publica, y con quién comparte la cuenta. Se queda siempre por debajo:
//! la misma conexión la pueden estar usando otros programas.
//!
//! Lo publicado, leído el 26 de diciembre de 2026, se apunta en cada uno.

use std::time::Duration;

const SEGUNDO: Duration = Duration::from_secs(1);
pub(super) const MINUTO: Duration = Duration::from_secs(60);
pub(super) const HORA: Duration = Duration::from_secs(60 * 60);
/// Lo que se guarda una lectura para no repetirla durante una búsqueda.
const UN_RATO: Duration = Duration::from_secs(300);

/// Como mucho tantas preguntas en ese tiempo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tope {
    pub cuantas: usize,
    pub en: Duration,
}

/// Lo que se respeta con un servicio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limite {
    /// Quién lleva la cuenta: los que la comparten se llaman igual.
    pub casa: &'static str,
    /// Lo que pasa entre el inicio de una pregunta y el de la siguiente.
    pub entre: Duration,
    /// Tras un rato sin preguntarle, cuántas pueden ir seguidas. Se descuentan de las siguientes: a la larga van igual de
    /// espaciadas.
    pub de_golpe: u32,
    /// Además de eso, sus cuotas. Varias, si las tiene por minuto y por hora.
    pub topes: &'static [Tope],
    /// Cuánto vale una respuesta suya. Donde hay pocas preguntas, lo que ya se sabe dura más.
    pub vida: Duration,
}

/// Unas cuotas, para siempre: «9 en MINUTO».
macro_rules! topes {
    ($($cuantas:literal en $en:expr),+) => {{
        const SUYOS: &[Tope] = &[$(Tope { cuantas: $cuantas, en: $en }),+];
        SUYOS
    }};
}

const fn limite(casa: &'static str, entre: Duration, topes: &'static [Tope]) -> Limite {
    Limite {
        casa,
        entre,
        de_golpe: 1,
        topes,
        vida: UN_RATO,
    }
}

/// El de quien no publica ninguno: una cada dos segundos. La segunda puede ir detrás de la primera, que suele ser la misma
/// búsqueda sin su errata o en inglés, y es a la que se está esperando.
pub const SIN_PUBLICAR: Limite = Limite {
    de_golpe: 2,
    ..limite("", Duration::from_secs(2), &[])
};

/// Wikimedia deja 200 por minuto a quien dice en su nombre cómo encontrarlo, como la app ([`crate::agente`]).
const WIKIMEDIA: Limite = Limite {
    casa: "wikimedia",
    entre: Duration::from_millis(400),
    de_golpe: 1,
    topes: topes![140 en MINUTO],
    vida: Duration::from_secs(24 * 60 * 60),
};

/// Lo publicado por el servicio que atiende `host`, que puede cambiar con lo que se le pida.
#[must_use]
pub fn de(host: &str, ruta: &str) -> Option<Limite> {
    let es = |dominio: &str| {
        host.strip_suffix(dominio)
            .is_some_and(|antes| antes.is_empty() || antes.ends_with('.'))
    };
    let limite = if host == "upload.wikimedia.org" || host == "thumb.wikimedia.org" {
        // Los archivos no son la API: no cuentan en su cuota.
        limite("wikimedia-archivos", SEGUNDO, &[])
    } else if es("wikimedia.org")
        || es("wikipedia.org")
        || es("wikidata.org")
        || es("wikisource.org")
    {
        WIKIMEDIA
    } else if host == "covers.openlibrary.org" {
        limite("openlibrary-portadas", SEGUNDO, topes![90 en UN_RATO])
    } else if es("openlibrary.org") {
        // Tres por segundo a quien dice cómo encontrarlo.
        limite("openlibrary", Duration::from_millis(400), &[])
    } else if es("gallica.bnf.fr") {
        gallica(ruta)
    } else if es("zenodo.org") {
        if ruta.starts_with("/api/records") && ruta.contains('?') {
            limite(
                "zenodo-busqueda",
                SEGUNDO,
                topes![25 en MINUTO, 900 en HORA],
            )
        } else {
            limite("zenodo", SEGUNDO, topes![30 en MINUTO, 900 en HORA])
        }
    } else if es("openaire.eu") {
        limite("openaire", SEGUNDO, topes![55 en HORA])
    } else if es("openalex.org") {
        limite("openalex", Duration::from_millis(200), &[])
    } else if host == "api.github.com" {
        // Buscar lleva su propia cuenta, de diez por minuto.
        if ruta.starts_with("/search/") {
            Limite {
                vida: Duration::from_secs(60 * 60),
                ..limite("github-busqueda", SEGUNDO, topes![9 en MINUTO])
            }
        } else {
            limite("github-api", SEGUNDO, topes![55 en HORA])
        }
    } else if es("github.com")
        || es("githubusercontent.com")
        || es("github.io")
        || es("githubassets.com")
    {
        limite("github", SEGUNDO, &[])
    } else if es("gitlab.com") {
        limite("gitlab", SEGUNDO, topes![55 en HORA])
    } else if es("huggingface.co") || es("hf.co") || es("hf.space") {
        let entre = Duration::from_millis(300);
        if ruta.starts_with("/api/") {
            limite("huggingface", entre, topes![450 en UN_RATO])
        } else if ruta.contains("/resolve/") {
            limite("huggingface-archivos", entre, topes![2_700 en UN_RATO])
        } else {
            limite("huggingface-paginas", entre, topes![90 en UN_RATO])
        }
    } else if es("modrinth.com") {
        limite(
            "modrinth",
            Duration::from_millis(250),
            topes![270 en MINUTO],
        )
    } else if es("sepiasearch.org") {
        let topes = topes![45 en Duration::from_secs(10)];
        limite("sepiasearch", Duration::from_millis(250), topes)
    } else if es("metmuseum.org") {
        limite("met", Duration::from_millis(50), &[])
    } else if es("musicbrainz.org") || es("coverartarchive.org") {
        limite("musicbrainz", Duration::from_millis(1_100), &[])
    } else if es("dbpedia.org") {
        // Deja cien por segundo y cincuenta a la vez.
        Limite {
            vida: Duration::from_secs(24 * 60 * 60),
            ..limite("dbpedia", Duration::from_millis(250), &[])
        }
    } else if es("archlinux.org") {
        // Lo que pide en su `robots.txt`, y sin dos seguidas.
        limite("archlinux", Duration::from_secs(2), &[])
    } else if es("tvmaze.com") {
        let topes = topes![18 en Duration::from_secs(10)];
        limite("tvmaze", Duration::from_millis(500), topes)
    } else if es("archive.org") || es("librivox.org") {
        // LibriVox se apoya en Internet Archive, y ninguno publica una cifra. Lo que se mira de los ejemplares de una lista
        // que ya ha llegado va aparte: son dos preguntas como mucho, y detrás de las búsquedas llegaría tarde.
        let casa = if ruta.contains("q=identifier%3A") {
            "archive-ejemplares"
        } else {
            "archive-librivox"
        };
        Limite {
            casa,
            ..SIN_PUBLICAR
        }
    } else if es("itch.io") {
        // Las listas de lo más popular son las mismas en cada búsqueda y cambian despacio.
        Limite {
            casa: "itch",
            vida: Duration::from_secs(6 * 60 * 60),
            ..SIN_PUBLICAR
        }
    } else {
        return None;
    };
    Some(limite)
}

/// Gallica cuenta aparte cada cosa que da, y todas juntas, 150 por minuto.
fn gallica(ruta: &str) -> Limite {
    let ruta = ruta.split('?').next().unwrap_or(ruta);
    if ruta.starts_with("/SRU") || ruta.starts_with("/services/Categories") {
        limite("gallica-busqueda", SEGUNDO, topes![9 en MINUTO])
    } else if ruta.ends_with("manifest.json") {
        limite("gallica-manifiestos", SEGUNDO, topes![4 en MINUTO])
    } else if ruta.ends_with(".texteBrut") || ruta.contains("RequestDigitalElement") {
        limite("gallica-textos", SEGUNDO, topes![5 en MINUTO])
    } else {
        limite("gallica", Duration::from_millis(700), topes![80 en MINUTO])
    }
}

/// Lo que deja preguntar cada servicio según su documentación, leída el 26 de diciembre de 2026: a qué dirección,
/// cuántas veces y en cuánto tiempo. Las de Wikimedia y Open Library son para quien les dice cómo encontrarlo.
#[cfg(test)]
pub(super) const PUBLICADO: [(&str, &str, u128, Duration); 24] = {
    const DIEZ: Duration = Duration::from_secs(10);
    [
        ("www.wikidata.org", "/w/api.php?a=1", 200, MINUTO),
        ("openlibrary.org", "/search.json?q=1", 180, MINUTO),
        ("covers.openlibrary.org", "/b/id/1-M.jpg", 100, UN_RATO),
        ("gallica.bnf.fr", "/SRU?query=1", 10, MINUTO),
        ("gallica.bnf.fr", "/iiif/ark:/a/manifest.json", 5, MINUTO),
        ("gallica.bnf.fr", "/ark:/a.texteBrut", 6, MINUTO),
        (
            "gallica.bnf.fr",
            "/iiif/ark:/a/f1/full/a/0/native.jpg",
            100,
            MINUTO,
        ),
        ("zenodo.org", "/api/records?q=1", 30, MINUTO),
        ("zenodo.org", "/api/records?q=1", 2_000, HORA),
        ("zenodo.org", "/api/records/1", 60, MINUTO),
        ("api.openaire.eu", "/search/publications?a=1", 60, HORA),
        ("api.openalex.org", "/works?a=1", 600, MINUTO),
        ("api.github.com", "/repos/a/b", 60, HORA),
        ("api.github.com", "/search/repositories?q=1", 10, MINUTO),
        ("gitlab.com", "/api/v4/projects?a=1", 60, HORA),
        ("huggingface.co", "/api/models?a=1", 500, UN_RATO),
        ("huggingface.co", "/a/b/resolve/main/c", 3_000, UN_RATO),
        ("huggingface.co", "/a/b", 100, UN_RATO),
        ("api.modrinth.com", "/v2/search?a=1", 300, MINUTO),
        (
            "collectionapi.metmuseum.org",
            "/public/collection/v1/search?q=1",
            4_800,
            MINUTO,
        ),
        ("musicbrainz.org", "/ws/2/artist?a=1", 60, MINUTO),
        ("coverartarchive.org", "/release/1", 60, MINUTO),
        ("api.tvmaze.com", "/search/shows?q=1", 20, DIEZ),
        ("sepiasearch.org", "/api/v1/search/videos?a=1", 50, DIEZ),
    ]
};

#[cfg(test)]
mod pruebas {
    use super::*;

    fn casa(host: &str, ruta: &str) -> &'static str {
        de(host, ruta).map_or("", |l| l.casa)
    }

    #[test]
    fn los_que_comparten_cuenta_la_comparten_aqui() {
        for host in [
            "commons.wikimedia.org",
            "es.wikipedia.org",
            "www.wikidata.org",
            "es.wikisource.org",
        ] {
            assert_eq!(casa(host, "/w/api.php"), "wikimedia", "{host}");
        }
        assert_eq!(casa("archive.org", "/"), casa("www.librivox.org", "/"));
        let ejemplares = crate::adaptadores::openlibrary::ruta_de_ejemplares(&["a".to_owned()]);
        assert_ne!(casa("archive.org", "/"), casa("archive.org", &ejemplares));
        // Que acabe igual no lo hace suyo.
        assert_eq!(de("noeswikipedia.org", "/"), None);
        assert_eq!(de("wikipedia.org.example.test", "/"), None);
    }

    #[test]
    fn cada_cosa_de_un_servicio_lleva_su_cuenta() {
        let github = |ruta| casa("api.github.com", ruta);
        assert_ne!(github("/search/repositories?q=a"), github("/repos/a/b"));
        let gallica = |ruta| casa("gallica.bnf.fr", ruta);
        assert_ne!(
            gallica("/SRU?query=a"),
            gallica("/iiif/ark:/a/f1/full/1200,/0/native.jpg")
        );
        // Una portada no gasta de lo poco que hay para preguntar.
        assert_ne!(casa("upload.wikimedia.org", "/a.jpg"), "wikimedia");
    }

    #[test]
    fn a_arch_no_se_le_hacen_dos_preguntas_seguidas() {
        let l = de("archlinux.org", "/releng/releases/json/").expect("tiene el suyo");
        assert_eq!((l.entre, l.de_golpe), (Duration::from_secs(2), 1));
    }

    #[test]
    fn ninguno_pasa_de_lo_que_publica() {
        for (host, ruta, cuantas, en) in PUBLICADO {
            let l = de(host, ruta).expect("publica el suyo");
            let por_ritmo = en.as_millis() / l.entre.as_millis().max(1) + u128::from(l.de_golpe);
            let por_tope = l
                .topes
                .iter()
                .filter(|t| t.en >= en)
                .map(|t| t.cuantas as u128)
                .min();
            let caben = por_tope.map_or(por_ritmo, |t| t.min(por_ritmo));
            assert!(
                caben <= cuantas,
                "{host}{ruta}: {caben} y no más de {cuantas}"
            );
        }
    }
}
