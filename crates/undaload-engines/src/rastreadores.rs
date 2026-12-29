//! Lista pública de rastreadores para torrents no privados.
//!
//! La fuente es [ngosang/trackerslist](https://github.com/ngosang/trackerslist), la que usan los
//! clientes habituales; se renueva una vez al día por HTTPS y no se distribuye con la app. De ella
//! solo entra lo que parece un rastreador de Internet: nunca una dirección de este equipo o de la
//! red local.

use std::path::Path;
use std::time::{Duration, SystemTime};

use undaload_sources::net::url_es_local;

use crate::Result;
use crate::salida::Salida;

/// Lista diaria de los rastreadores que mejor contestan.
pub const FUENTE: &str =
    "https://raw.githubusercontent.com/ngosang/trackerslist/master/trackers_best.txt";

const RENOVAR: Duration = Duration::from_secs(24 * 60 * 60);
const MAXIMO_BYTES: usize = 64 * 1024;
/// Cuántos rastreadores se añaden como mucho a un torrent.
const MAXIMO: usize = 30;
const MAXIMO_LARGO: usize = 512;

/// ¿Es la dirección de un rastreador de Internet?
#[must_use]
pub fn es_valido(url: &str) -> bool {
    url.len() <= MAXIMO_LARGO
        && !url.chars().any(|c| c.is_whitespace() || c.is_control())
        && reqwest::Url::parse(url)
            .is_ok_and(|u| matches!(u.scheme(), "udp" | "http" | "https") && u.host_str().is_some())
        && !url_es_local(url)
}

/// ¿Va solo por I2P? Uno de fuera lo sacaría de ahí: la sesión lo trataría como a los demás, y en la DHT y en
/// ese rastreador constaría la dirección de verdad.
#[must_use]
pub fn solo_i2p(lista: &[String]) -> bool {
    !lista.is_empty()
        && lista
            .iter()
            .all(|url| reqwest::Url::parse(url).is_ok_and(|u| librqbit::i2p::is_i2p_tracker(&u)))
}

/// Rastreadores válidos de un texto con uno por línea (también separados por espacios).
#[must_use]
pub fn leer(texto: &str) -> Vec<String> {
    let mut lista: Vec<String> = Vec::new();
    for url in texto.split_whitespace() {
        // Tal como lo entiende todo el mundo: «HTTPS://A.example» y «https://a.example» son el mismo.
        let suyo = reqwest::Url::parse(url).map_or_else(|_| url.to_owned(), Into::into);
        if es_valido(url) && !lista.contains(&suyo) {
            lista.push(suyo);
        }
        if lista.len() == MAXIMO {
            break;
        }
    }
    lista
}

/// La copia guardada, por vieja que sea.
#[must_use]
pub fn guardada(ruta: &Path) -> Vec<String> {
    std::fs::metadata(ruta)
        .ok()
        .filter(|m| m.len() <= MAXIMO_BYTES as u64)
        .and_then(|_| std::fs::read_to_string(ruta).ok())
        .map(|texto| leer(&texto))
        .unwrap_or_default()
}

/// ¿Falta la copia o tiene más de un día?
#[must_use]
pub fn caducada(ruta: &Path) -> bool {
    std::fs::metadata(ruta)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .is_none_or(|edad| edad >= RENOVAR)
}

/// Descarga la lista y la guarda en `ruta`. Una respuesta sin un solo rastreador no sustituye a la
/// copia anterior. Va por `salida`.
pub async fn renovar(ruta: &Path, url: &str, salida: &Salida) -> Result<Vec<String>> {
    let (http, _) = salida.abrir(
        reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(20))
            .timeout(Duration::from_secs(60))
            .user_agent("Undaload")
            .https_only(true),
    )?;
    let mut respuesta = http.get(url).send().await?.error_for_status()?;
    let mut bytes = Vec::new();
    while let Some(trozo) = respuesta.chunk().await? {
        if bytes.len().saturating_add(trozo.len()) > MAXIMO_BYTES {
            return Err("la lista de rastreadores es demasiado grande".into());
        }
        bytes.extend_from_slice(&trozo);
    }
    let lista = leer(&String::from_utf8_lossy(&bytes));
    if lista.is_empty() {
        return Err("la lista de rastreadores llegó vacía".into());
    }
    if let Some(padre) = ruta.parent() {
        tokio::fs::create_dir_all(padre).await?;
    }
    let temporal = ruta.with_extension("tmp");
    tokio::fs::write(&temporal, lista.join("\n")).await?;
    tokio::fs::rename(&temporal, ruta).await?;
    Ok(lista)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_entran_rastreadores_de_internet() {
        let lista = leer(
            "udp://tracker.ejemplo.org:1337/announce\n\n\
             udp://tracker.ejemplo.org:1337/announce\n\
             http://127.0.0.1/announce\nhttp://192.168.1.1:80/a\nudp://localhost:80\n\
             udp://[::1]:80/a\nfile:///etc/passwd\nws://x.org/a\nnada\n\
             https://otro.ejemplo.org/announce\n",
        );
        assert_eq!(
            lista,
            [
                "udp://tracker.ejemplo.org:1337/announce",
                "https://otro.ejemplo.org/announce"
            ]
        );
        assert_eq!(leer(&"udp://a.org:1 ".repeat(5)).len(), 1);
        // Con el esquema en mayúsculas se daba por malo.
        assert_eq!(
            leer("HTTPS://Uno.example/Announce https://uno.example/Announce UDP://dos.example:80"),
            ["https://uno.example/Announce", "udp://dos.example:80"]
        );
        for no in ["HTTP://127.0.0.1/a", "UDP://localhost:80", "FTP://a.org/x"] {
            assert!(!es_valido(no), "{no}");
        }
    }

    #[test]
    fn una_copia_reciente_no_caduca_y_una_ausente_si() {
        let ruta = std::env::temp_dir().join(format!("undaload-lista-{}", std::process::id()));
        assert!(caducada(&ruta));
        assert!(guardada(&ruta).is_empty());
        std::fs::write(&ruta, "udp://a.ejemplo.org:80/announce").expect("escribir");
        assert!(!caducada(&ruta));
        assert_eq!(guardada(&ruta).len(), 1);
        std::fs::remove_file(&ruta).expect("borrar");
    }

    #[tokio::test]
    #[ignore = "usa la red"]
    async fn en_vivo_la_lista_publica_contesta() {
        let ruta = std::env::temp_dir().join(format!("undaload-lista-vivo-{}", std::process::id()));
        let lista = renovar(&ruta, FUENTE, &Salida::default())
            .await
            .expect("lista");
        println!("{} rastreadores", lista.len());
        assert!(lista.len() > 5, "{lista:?}");
        std::fs::remove_file(&ruta).expect("borrar");
    }

    /// Con uno solo de fuera ya no va solo por I2P, y sin ninguno tampoco: sin rastreadores se busca gente en la DHT.
    #[test]
    fn va_solo_por_i2p_si_van_todos() {
        let van = |l: &[&str]| solo_i2p(&l.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());
        assert!(van(&["http://uno.i2p/announce", "http://DOS.I2P:80/a"]));
        for no in [
            &[][..],
            &["http://uno.i2p/announce", "udp://t.ejemplo.org:1/a"],
            &["http://uno.i2p.ejemplo.org/a"],
            &["http://ejemplo.org/uno.i2p"],
            &["http://uno.i2p@ejemplo.org/a"],
            &["http://uno.i2p/a", "nada"],
        ] {
            assert!(!van(no), "{no:?}");
        }
    }
}
