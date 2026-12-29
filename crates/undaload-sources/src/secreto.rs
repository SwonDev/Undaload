//! Las claves que llevan dentro algunas direcciones: la de un rastreador privado, la de un indexador o la de una cuenta.
//! Quien las tenga puede hacerse pasar por la persona: nada que salga de este Mac las lleva.

use reqwest::Url;

use crate::magnet::decode_component;

/// ¿Lleva la dirección de este rastreador algo con lo que hacerse pasar por la persona? Un rastreador público no necesita
/// nada detrás de su nombre, así que ante la duda se contesta que sí.
#[must_use]
pub fn en_un_rastreador(direccion: &str) -> bool {
    let Ok(url) = Url::parse(direccion.trim()) else {
        return true;
    };
    url.query().is_some()
        || con_usuario(&url)
        || en_el_servidor(&url)
        || url.path_segments().is_some_and(|mut s| {
            s.any(|p| p.len() >= 16 && p.chars().all(|c| c.is_ascii_alphanumeric()))
        })
}

/// Lo mismo de cualquier otra dirección, que puede llevar detrás lo que se busca o el número de lo que enseña.
#[must_use]
pub fn en_una_direccion(direccion: &str) -> bool {
    let Ok(url) = Url::parse(direccion.trim()) else {
        return true;
    };
    con_usuario(&url)
        || en_el_servidor(&url)
        || url
            .query_pairs()
            .any(|(nombre, valor)| es_de_clave(&nombre) || lo_parece(&valor))
        || url.path_segments().is_some_and(|mut s| s.any(lo_parece))
        || url.fragment().is_some_and(tras_la_almohadilla)
}

/// «#access_token=…»: así devuelven la sesión algunos sitios. Lo que no tiene nombre no cuenta: suele ser un apartado de la
/// página, o la clave con la que se descifra un archivo, que sin ella no se abre y no es de la persona.
fn tras_la_almohadilla(resto: &str) -> bool {
    let pares = resto.trim_start_matches(['!', '/', '?']).split('&');
    pares
        .filter_map(|p| p.split_once('='))
        .any(|(nombre, valor)| !valor.is_empty() && es_de_clave(&decode_component(nombre)))
}

/// La dirección hasta donde se puede enseñar. Sin claves, entera; si no se entiende, nada.
#[must_use]
pub fn sin_clave(direccion: &str) -> Option<String> {
    let mut url = Url::parse(direccion.trim()).ok()?;
    if !en_una_direccion(direccion) {
        return Some(direccion.to_owned());
    }
    if en_el_servidor(&url) {
        return None;
    }
    let _ = url.set_username("");
    let _ = url.set_password(None);
    url.set_query(None);
    url.set_fragment(None);
    let limpia: Vec<String> = url
        .path_segments()?
        .take_while(|p| !lo_parece(p))
        .map(str::to_owned)
        .collect();
    url.set_path(&limpia.join("/"));
    Some(url.into())
}

/// El enlace para dárselo a otra persona: sin los rastreadores ni las direcciones que llevan clave. Nada si solo había de
/// esos: es de un sitio privado, y sin su rastreador no sirve.
#[must_use]
pub fn enlace_para_compartir(enlace: &str) -> Option<String> {
    let empieza = enlace
        .get(..8)
        .is_some_and(|e| e.eq_ignore_ascii_case("magnet:?"));
    if !empieza {
        return Some(enlace.to_owned());
    }
    let (mut quedan, mut fuera) = (0, 0);
    let suyos: Vec<&str> = enlace[8..]
        .split('&')
        .filter(|trozo| {
            let (nombre, valor) = trozo.split_once('=').unwrap_or((trozo, ""));
            // «tr.1» es otro rastreador.
            let nombre = nombre.split('.').next().unwrap_or_default();
            let valor = decode_component(valor);
            match nombre.to_ascii_lowercase().as_str() {
                "tr" if valor.trim().is_empty() => false,
                "tr" => {
                    let vale = !en_un_rastreador(&valor);
                    *(if vale { &mut quedan } else { &mut fuera }) += 1;
                    vale
                }
                "ws" | "as" | "mt" => !en_una_direccion(&valor),
                "xs" => valor.starts_with("urn:") || !en_una_direccion(&valor),
                _ => true,
            }
        })
        .collect();
    (quedan > 0 || fuera == 0).then(|| format!("magnet:?{}", suyos.join("&")))
}

fn con_usuario(url: &Url) -> bool {
    !url.username().is_empty() || url.password().is_some()
}

/// «0123456789abcdef.rastreador.org».
fn en_el_servidor(url: &Url) -> bool {
    url.domain().is_some_and(|d| d.split('.').any(lo_parece))
}

fn es_de_clave(nombre: &str) -> bool {
    const ENTEROS: [&str; 5] = ["uid", "sid", "sig", "pwd", "auth"];
    const DENTRO: [&str; 8] = [
        "passkey",
        "apikey",
        "token",
        "secret",
        "password",
        "torrent_pass",
        "signature",
        "credential",
    ];
    let nombre = nombre.to_ascii_lowercase();
    ENTEROS.contains(&nombre.as_str())
        || nombre.ends_with("key")
        || nombre.starts_with("auth")
        || DENTRO.iter().any(|d| nombre.contains(d))
}

/// Letras y cifras revueltas, y muchas: ningún nombre se escribe así.
fn lo_parece(trozo: &str) -> bool {
    let cambios = trozo
        .as_bytes()
        .windows(2)
        .filter(|p| p[0].is_ascii_digit() != p[1].is_ascii_digit())
        .count();
    trozo.len() >= 16 && cambios >= 3 && trozo.bytes().all(|b| b.is_ascii_alphanumeric())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const CLAVE: &str = "0a1b2c3d4e5f60718293a4b5c6d7e8f9";
    const HUELLA: &str = "xt=urn:btih:536a1a49b03b7c2cd3310bcf9dc1307ac8e32c8c";

    #[test]
    fn se_reconoce_el_rastreador_que_lleva_la_clave() {
        for publico in [
            "udp://tracker.ejemplo.org:80/announce",
            "https://t.ejemplo.org/announce",
            "http://t.ejemplo.org:2710/announce.php",
        ] {
            assert!(!en_un_rastreador(publico), "{publico}");
        }
        for privado in [
            "https://t.ejemplo.org/announce?passkey=x".to_owned(),
            format!("https://t.ejemplo.org/{CLAVE}/announce"),
            format!("https://{CLAVE}.ejemplo.org/announce"),
            "https://ana:luna@t.ejemplo.org/announce".to_owned(),
            "esto no es una dirección".to_owned(),
        ] {
            assert!(en_un_rastreador(&privado), "{privado}");
        }
    }

    #[test]
    fn el_enlace_se_da_sin_clave_y_el_de_un_sitio_privado_no_se_da() {
        let publico = "tr=udp%3A%2F%2Ftracker.ejemplo.org%3A80%2Fannounce";
        let privado = "tr=https%3A%2F%2Ft.ejemplo.org%2Fannounce%3Fpasskey%3Dx";
        let de = |resto: &str| enlace_para_compartir(&format!("magnet:?{HUELLA}&dn=Obra&{resto}"));
        let limpio = Some(format!("magnet:?{HUELLA}&dn=Obra&{publico}"));
        assert_eq!(de(&format!("{publico}&{privado}")), limpio);
        assert_eq!(
            de(&format!("{publico}&{}", privado.replace("tr=", "TR.1="))),
            limpio
        );
        let semilla = format!("ws=https%3A%2F%2Fw.ejemplo.org%2F{CLAVE}%2Fobra");
        assert_eq!(de(&format!("{publico}&{semilla}")), limpio);
        assert_eq!(de(privado), None, "sin su rastreador no sirve");
        // Sin rastreadores se encuentra por su huella.
        let solo = format!("magnet:?{HUELLA}");
        assert_eq!(enlace_para_compartir(&solo), Some(solo.clone()));
        let ed2k = "ed2k://|file|libro.pdf|500|0123456789ABCDEF0123456789ABCDEF|/";
        assert_eq!(enlace_para_compartir(ed2k).as_deref(), Some(ed2k));
    }

    /// Algunos sitios devuelven la sesión detrás de la almohadilla. Un apartado de la página, o la clave que descifra un
    /// archivo de MEGA, no son de la persona, y sin ella el enlace no se abre.
    #[test]
    fn la_sesion_que_va_tras_la_almohadilla_tampoco_se_ensena() {
        for con in [
            "#access_token=ana&expires=3600",
            "#/?state=x&id_token=ana",
            "#!apiKey=ana",
        ] {
            let con = format!("https://ejemplo.org/entrar{con}");
            assert!(en_una_direccion(&con), "{con}");
            assert_eq!(
                sin_clave(&con).as_deref(),
                Some("https://ejemplo.org/entrar")
            );
        }
        for igual in [
            "https://ejemplo.org/guia#instalar".to_owned(),
            "https://ejemplo.org/guia#pagina=3&token=".to_owned(),
            format!("https://mega.nz/file/abc#{CLAVE}"),
        ] {
            assert_eq!(sin_clave(&igual).as_deref(), Some(igual.as_str()));
        }
    }
}
