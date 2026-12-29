//! Con la búsqueda privada puesta, las webs y los vídeos se descargan por Tor. Hay dos cosas que la persona puede mandar por
//! su conexión: lo que un servidor solo da sin cifrar, que por Tor lo leería quien lleva la salida, y una descarga que por
//! Tor va demasiado despacio. Siempre lo dice ella, y lo primero se pregunta una vez por servidor.

use undaload_engines::directa::va_en_claro;

use crate::enlace::Enlace;
use crate::errores::Sujeto;
use crate::modo::Modo;
use crate::runtime;
use crate::state::{State, Tono};

fn servidor(url: &str) -> Option<String> {
    let url = reqwest::Url::parse(url.trim()).ok()?;
    url.host_str().map(str::to_ascii_lowercase)
}

/// ¿Tendría que ir por Tor? Lo que está en casa de la persona no: a ello no se llega por él.
pub fn en_privado(s: &State, url: &str) -> bool {
    s.preferencias.privada && !undaload_sources::net::url_es_local(url)
}

/// Los torrents y eD2k no pueden ir por Tor. Con la búsqueda privada puesta, quien los pida lo lee antes de que salgan.
pub fn no_va_por_tor(s: &State, enlace: &str) -> bool {
    s.preferencias.privada
        && Enlace::varios(enlace)
            .iter()
            .any(|e| !matches!(e, Enlace::Pagina(_)))
}

/// ¿Ha dicho ya que lo de ese servidor, que no cifra, vaya por su conexión?
pub fn aceptado(s: &State, url: &str) -> bool {
    en_privado(s, url)
        && va_en_claro(url)
        && servidor(url).is_some_and(|suyo| s.preferencias.sin_cifrar_fuera_de_tor.contains(&suyo))
}

/// Lo dice ahora. Vale para todo lo de ese servidor.
pub fn aceptar(s: &mut State, url: &str) {
    if !en_privado(s, url) {
        return;
    }
    if let Some(suyo) = servidor(url) {
        runtime::preferir(s, |p| {
            p.sin_cifrar_fuera_de_tor.insert(suyo);
        });
    }
}

/// Cómo se pide lo que hay en `url`: por dónde, y si puede ir sin cifrar.
pub fn modo_para(s: &State, url: &str, aceptada: bool) -> Modo {
    let en_claro = va_en_claro(url) && (aceptada || aceptado(s, url));
    let por_la_normal = en_privado(s, url) && en_claro;
    Modo {
        en_claro,
        por_la_normal,
        por_tor: s.preferencias.privada && !por_la_normal,
        ..Modo::default()
    }
}

/// «Descargarla por mi conexión».
pub fn pasar(s: &mut State, id: &str, nombre: &str) {
    match s.entorno.motores().bajar_por_la_normal(id) {
        Ok(()) => {
            s.van_por_tor.remove(id);
            s.avisar_de(
                Tono::Bien,
                t!("Sigue por tu conexión"),
                runtime::por_donde_se_descarga(s),
            );
        }
        Err(e) => s.avisar(
            Tono::Mal(Sujeto::llamado(nombre)),
            undaload_engines::fallos::en_frase(e),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Una vez por servidor, y solo lo que no cifra. Con la búsqueda privada apagada no cuenta ni se apunta nada.
    #[test]
    fn se_pregunta_una_vez_por_servidor_y_solo_en_privado() {
        let mut s = State::default();
        let (uno, otro) = ("http://faro.example/a.zip", "http://Faro.example/b.zip");
        aceptar(&mut s, uno);
        assert!(s.preferencias.sin_cifrar_fuera_de_tor.is_empty());
        let apagada = modo_para(&s, uno, true);
        assert!(apagada.en_claro && !apagada.por_tor && !apagada.por_la_normal);
        s.preferencias.privada = true;
        let antes = modo_para(&s, uno, false);
        assert!(antes.por_tor && !antes.en_claro && !antes.por_la_normal);
        aceptar(&mut s, uno);
        let despues = modo_para(&s, otro, false);
        assert!(despues.por_la_normal && despues.en_claro && !despues.por_tor);
        for sigue in ["https://faro.example/a.zip", "http://cabo.example/a.zip"] {
            assert!(modo_para(&s, sigue, false).por_tor, "{sigue}");
        }
        let en_casa = modo_para(&s, "http://192.168.1.20/a.zip", true);
        assert!(en_casa.en_claro && !en_casa.por_la_normal);
    }

    #[test]
    fn solo_los_torrents_y_ed2k_se_dicen_antes() {
        const IMAN: &str = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567";
        let mut s = State::default();
        for (enlace, no_va) in [
            (IMAN.to_owned(), true),
            ("https://a.invalid/faro.torrent".to_owned(), true),
            ("https://a.invalid/faro.zip".to_owned(), false),
            (format!("https://a.invalid/faro.zip {IMAN}"), true),
        ] {
            s.preferencias.privada = true;
            assert_eq!(no_va_por_tor(&s, &enlace), no_va, "{enlace}");
            s.preferencias.privada = false;
            assert!(!no_va_por_tor(&s, &enlace), "apagada: {enlace}");
        }
    }

    /// Pegadas varias, la que no cifra se queda con su botón. Al decirle que sí siguen ella y las demás de su servidor.
    #[test]
    fn decir_que_si_a_una_vale_para_las_de_su_servidor() {
        use crate::altas::{Pedido, Salida, salida, seguir_por_la_normal};
        use crate::state::Alta;
        let mut s = State::default();
        s.preferencias.privada = true;
        for url in [
            "http://a.invalid/1",
            "http://a.invalid/2",
            "http://b.invalid/3",
        ] {
            let alta = Alta {
                fallo: Some(crate::paginas::sin_permiso(url, true).to_owned()),
                pedido: Some(Pedido::Enlace {
                    texto: url.to_owned(),
                    carpeta: None,
                    calidad: None,
                    modo: modo_para(&s, url, false),
                }),
                ..Alta::default()
            };
            assert_eq!(salida(&alta), Some(Salida::PorLaNormal));
            s.altas.insert(url.to_owned(), alta);
        }
        seguir_por_la_normal(&mut s, "http://a.invalid/1");
        let falla = |s: &State, url: &str| s.altas.get(url).is_some_and(|a| a.fallo.is_some());
        assert!(!falla(&s, "http://a.invalid/1") && !falla(&s, "http://a.invalid/2"));
        assert!(falla(&s, "http://b.invalid/3"));
    }
}
