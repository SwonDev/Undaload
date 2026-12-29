//! El idioma de la app: el del Mac mientras no se elija otro, y lo que hay que rehacer cuando cambia.

use std::borrow::Cow;
use std::sync::OnceLock;

use rune::{El, IntoTextStr};
use undaload_idioma::Idioma;

use crate::runtime;
use crate::state::State;

/// El que habla la app si no se ha elegido ninguno. Solo lo pone quien arranca la de verdad o el visor: las pruebas
/// se quedan en español, y cambiarlo en una no toca a las demás.
static DE_PARTIDA: OnceLock<Idioma> = OnceLock::new();

/// Como [`rune::text`]. Si es la frase de un motor, que siempre las dice en español, sale en el idioma de la app.
pub(crate) fn text(dicho: impl IntoTextStr) -> El {
    let dicho = dicho.into_text_str();
    match undaload_idioma::frase(&dicho) {
        Cow::Owned(suya) => rune::text(suya),
        Cow::Borrowed(_) => rune::text(dicho),
    }
}

/// Lo mismo para lo que va a un botón, a una ayuda o al lector de pantalla.
pub(crate) fn dicho(dicho: impl Into<String>) -> String {
    let dicho = dicho.into();
    match undaload_idioma::frase(&dicho) {
        Cow::Owned(suya) => suya,
        Cow::Borrowed(_) => dicho,
    }
}

/// Hace `tarea` escribiendo en español, como los motores: su motivo se guarda así y se traduce al enseñarlo. Escrito ya
/// en otro idioma, se quedaría en él al cambiar el de la app.
pub(crate) async fn en_espanol<T>(tarea: impl Future<Output = T>) -> T {
    let mut tarea = std::pin::pin!(tarea);
    std::future::poll_fn(|cx| undaload_idioma::con(Idioma::Espanol, || tarea.as_mut().poll(cx)))
        .await
}

/// El primero de los idiomas de este Mac que habla la app. También vale el que se le ponga solo a ella en Ajustes
/// del Sistema.
pub fn del_mac() -> Idioma {
    let codigos = rune_objc::autoreleasepool(|| {
        let suyos = rune_objc::foundation::NSLocale::preferred_languages();
        (0..suyos.count())
            .filter_map(|i| suyos.object_at_index(i))
            // SAFETY: `preferredLanguages` es una lista de `NSString`, y cada una sigue viva mientras se lee.
            .map(|codigo| unsafe { rune_objc::NSString::read_ptr(codigo.as_ptr().cast_const()) })
            .collect::<Vec<String>>()
    });
    Idioma::del_mac(&codigos)
}

/// La región puesta en este Mac, como «es_ES». Es la de sus fechas y monedas, y no la de dónde está: no se pregunta nada.
pub(crate) fn region_del_mac() -> String {
    rune_objc::autoreleasepool(|| {
        rune_objc::foundation::NSLocale::current_locale()
            .locale_identifier()
            .to_string()
    })
}

/// El país de este Mac, con dos letras: el del ajuste de región, y no el del idioma. No se pregunta a la red.
pub(crate) fn pais_del_mac() -> Option<String> {
    pais_de(&region_del_mac())
}

/// «es_ES» o «zh-Hans_CN»; con la región cambiada a mano, «es_ES@rg=mxzzzz».
fn pais_de(identificador: &str) -> Option<String> {
    let (base, ajustes) = identificador.split_once('@').unwrap_or((identificador, ""));
    let a_mano = ajustes
        .split(';')
        .find_map(|a| a.strip_prefix("rg="))
        .and_then(|rg| rg.get(..2));
    let del_idioma = base
        .split(['_', '-'])
        .skip(1)
        .find(|parte| parte.len() == 2);
    a_mano
        .or(del_idioma)
        .filter(|p| p.chars().all(|c| c.is_ascii_alphabetic()))
        .map(str::to_ascii_uppercase)
}

/// Antes de crear la app.
pub fn empezar(idioma: Idioma) {
    undaload_idioma::poner(*DE_PARTIDA.get_or_init(|| idioma));
    undaload_sources::region::poner(&region_del_mac());
}

fn de_partida() -> Idioma {
    DE_PARTIDA.get().copied().unwrap_or_default()
}

/// ¿Se puede guardar? Vacío es el del Mac.
pub(crate) fn se_puede_elegir(id: &str) -> bool {
    id.is_empty() || Idioma::TODOS.iter().any(|i| i.id() == id)
}

/// El que ha elegido la persona, si ha elegido.
pub fn elegido(s: &State) -> Option<Idioma> {
    Idioma::TODOS
        .into_iter()
        .find(|i| i.id() == s.preferencias.idioma)
}

/// Pone el que toca según lo elegido. La pantalla se vuelve a dibujar entera y la barra de menús se rehace sola.
pub(crate) fn aplicar(s: &State) {
    let toca = elegido(s).unwrap_or_else(de_partida);
    if DE_PARTIDA.get().is_none() {
        undaload_idioma::poner_en_este_hilo(toca);
        return;
    }
    if toca == undaload_idioma::actual() {
        return;
    }
    undaload_idioma::poner(toca);
    crate::palabras::poner();
    s.menu_traducido.set(false);
}

/// Lo cambia al momento y lo recuerda. `None` es el del Mac.
pub fn elegir(s: &mut State, idioma: Option<Idioma>) {
    let id = idioma.map(Idioma::id).unwrap_or_default().to_owned();
    runtime::preferir(s, |p| p.idioma = id);
    aplicar(s);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formato;

    #[test]
    fn elegir_idioma_cambia_la_app_al_momento_y_se_puede_volver() {
        let mut s = State::default();
        elegir(&mut s, Some(Idioma::Ingles));
        assert_eq!(s.preferencias.idioma, "en");
        assert_eq!(formato::tamano(25_123_456_789), "25.1 GB");
        elegir(&mut s, Some(Idioma::Chino));
        assert_eq!(formato::duracion(720), "12 分钟");
        elegir(&mut s, None);
        assert_eq!(s.preferencias.idioma, "");
        assert_eq!(formato::tamano(25_123_456_789), "25,1 GB");
    }

    /// «No cabe» se quedaba en el idioma en que se escribió al cambiar el de la app.
    #[test]
    fn el_motivo_de_un_alta_cambia_con_el_idioma() {
        let en = |idioma, dicho: &str| {
            undaload_idioma::con(idioma, || undaload_idioma::frase(dicho).into_owned())
        };
        let hilo = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("hilo");
        let motivo = undaload_idioma::con(Idioma::Ingles, || {
            let suyo = hilo.block_on(en_espanol(async {
                tokio::task::yield_now().await;
                crate::sitio::frase(25_123_456_789, 1_000_000_000)
            }));
            assert_eq!(
                undaload_idioma::actual(),
                Idioma::Ingles,
                "al acabar se vuelve"
            );
            suyo
        });
        assert!(motivo.starts_with("No cabe. Ocupa 25,1 GB"), "{motivo}");
        for idioma in [Idioma::Ingles, Idioma::Chino] {
            let esperado = undaload_idioma::con(idioma, || {
                crate::sitio::frase(25_123_456_789, 1_000_000_000)
            });
            assert_eq!(en(idioma, &motivo), esperado);
        }
        // Con el código del servidor.
        let sin_archivo = "El archivo no está en esa dirección (error 404)";
        assert!(!en(Idioma::Ingles, sin_archivo).contains("archivo"));
    }

    #[test]
    fn uno_guardado_que_no_existe_es_como_no_haber_elegido() {
        let mut s = State::default();
        s.preferencias.idioma = "tlh".to_owned();
        assert_eq!(elegido(&s), None);
        assert!(!se_puede_elegir("tlh"));
        assert!(se_puede_elegir("") && se_puede_elegir("zh-Hans"));
    }

    #[test]
    fn el_pais_es_el_de_la_region_y_no_el_del_idioma() {
        for (identificador, pais) in [
            ("es_ES", Some("ES")),
            ("zh-Hans_CN", Some("CN")),
            ("en_US@currency=EUR;rg=mxzzzz", Some("MX")),
            ("es_419", None),
            ("es", None),
        ] {
            assert_eq!(pais_de(identificador).as_deref(), pais, "{identificador}");
        }
    }
}
