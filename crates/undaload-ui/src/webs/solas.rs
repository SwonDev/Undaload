//! Las fuentes que se arreglan solas: se mudan, dejan de querer programas en su página o contestan de otra manera. La persona
//! no se entera, salvo que haga falta ella; en Fuentes queda dicho qué pasó, y se puede deshacer.
//!
//! Una mudanza a otro dominio no se sigue sola: se le pregunta a la persona, enseñándole los dos. Y solo si la dice la propia
//! web, para siempre, y lo que hay al otro lado se llama igual. Ni su sesión ni su clave van con ella.

use undaload_sources::propio::{self, Arreglo, Buscador, Cambio, Llegada, NoVale};

use super::{DeLaPersona, preguntar};
use crate::consultor::{self, InfraRed};
use crate::runtime::preferir;
use crate::state::State;

/// Su nombre entero y de verdad, sin adornarlo: el que lleva letras de otro alfabeto sale como «xn--…», que con ellas uno
/// puede parecer otro.
pub(crate) fn servidor(url: &str) -> Option<String> {
    Some(reqwest::Url::parse(url).ok()?.host_str()?.to_owned())
}

/// A dónde se ha mudado la web de `url`, si lo dice ella y es la misma. `nombre` es cómo se llamaba, si se sabe.
pub(super) async fn mudanza(url: &str, nombre: &str, infra: &InfraRed) -> Option<String> {
    let antes = servidor(url)?;
    let seguir = async |url: &str| {
        let cliente = infra.cliente_de_web(
            reqwest::Url::parse(url)
                .ok()?
                .origin()
                .ascii_serialization(),
        );
        let (direccion, respuesta, siempre) = cliente.seguir_la_mudanza(url).await.ok()?;
        let otra = !propio::mismo_sitio(&servidor(&direccion)?, &antes);
        Some((
            Llegada {
                direccion,
                respuesta,
            },
            siempre,
            otra,
        ))
    };
    let (mut llega, mut siempre, mut otra) = seguir(url).await?;
    if !otra {
        // No manda a ningún sitio: puede que lo diga en su página.
        (llega, siempre, otra) = seguir(&propio::mudanza_anunciada(&llega)?).await?;
    }
    (otra && siempre && propio::es_la_misma(&antes, nombre, url, &llega)).then_some(llega.direccion)
}

/// Lo que se le pregunta a la persona cuando una dice que se ha mudado: dónde estaba y dónde dice que está.
pub(crate) fn se_muda(antes: &str, nueva: &str) -> String {
    let ahora = servidor(nueva).unwrap_or_default();
    tf!("{antes} dice que ahora está en {ahora}. ¿Busco allí?")
}

/// A dónde dice esa que se ha mudado, si la persona aún no ha contestado.
pub(super) fn espera_a_la_persona(web: &Buscador, vivas: &super::Vivas) -> Option<String> {
    match (&web.mudanza, vivas.estado(&web.id)) {
        (Some(m), _) => (!m.no).then(|| m.a.clone()),
        (None, super::Estado::SeMuda(nueva)) => Some(nueva),
        _ => None,
    }
}

/// La nueva, con lo que ha pasado y cómo estaba. Si no ha cambiado nada, tal cual.
pub(super) fn con_su_historia(mut nueva: Buscador, web: &Buscador, que: Arreglo) -> Buscador {
    let igual =
        nueva.plantilla == web.plantilla && nueva.cuerpo == web.cuerpo && nueva.forma == web.forma;
    if igual {
        nueva.cambio.clone_from(&web.cambio);
        return nueva;
    }
    nueva.cambio = Some(Box::new(Cambio {
        que,
        cuando: consultor::ahora() / 1_000,
        antes: Buscador {
            cambio: None,
            ..web.clone()
        },
    }));
    nueva
}

/// Se arregló sola y ya no va. ¿Va otra vez como estaba antes?
pub(super) async fn la_de_antes(web: &Buscador, infra: &InfraRed) -> Option<Buscador> {
    let antes = &web.cambio.as_ref()?.antes;
    let red = DeLaPersona::con_lo_suyo(infra, antes);
    let palabra = antes.palabra.as_deref()?;
    let hay = preguntar(antes, palabra, &red).await.ok()?;
    (!hay.is_empty()).then(|| Buscador {
        nombre: web.nombre.clone(),
        apagado: web.apagado,
        ..antes.clone()
    })
}

/// Por qué se arregla, dicho luego en Fuentes.
pub(super) fn que_le_pasa(motivo: Option<&NoVale>) -> Arreglo {
    if motivo.is_some_and(NoVale::no_quiere_programas) {
        Arreglo::PorSuInterfaz
    } else {
        Arreglo::HaCambiado
    }
}

/// Lo último que se le ha arreglado sola, para su renglón de Fuentes, y cuándo, en segundos Unix.
#[must_use]
pub fn lo_que_paso(s: &State, id: &str) -> Option<(String, i64)> {
    let web = s.preferencias.webs.iter().find(|b| b.id == id)?;
    let c = web.cambio.as_ref()?;
    let dicho = match c.que {
        Arreglo::SeMudo => {
            let sitio = web.dicha.as_deref().and_then(servidor).unwrap_or_default();
            let sitio = sitio.trim_start_matches("www.");
            tf!("Se mudó a {sitio}. Ya está puesta")
        }
        Arreglo::PorSuInterfaz => t!(
            "Su página no deja buscar a los programas: se usa la dirección que publica para ellos"
        )
        .to_owned(),
        Arreglo::HaCambiado => t!("Cambió por dentro. Ya está al día").to_owned(),
    };
    Some((dicho, c.cuando))
}

/// La deja como estaba antes de arreglarse sola.
pub fn volver(s: &mut State, id: &str) {
    preferir(s, |p| {
        if let Some(b) = p.webs.iter_mut().find(|b| b.id == id)
            && let Some(c) = b.cambio.take()
        {
            *b = Buscador {
                nombre: b.nombre.clone(),
                apagado: b.apagado,
                ..c.antes
            };
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La «а» y la «о» de la segunda son rusas: a la vista serían el mismo nombre.
    #[test]
    fn dos_nombres_que_parecen_el_mismo_no_se_ven_iguales() {
        let dicho = se_muda(
            &servidor("https://faros.org/x").expect("vale"),
            "https://fаrоs.org/",
        );
        assert!(dicho.contains("faros.org dice"), "{dicho}");
        assert!(dicho.contains("en xn--"), "{dicho}");
        assert!(!dicho.contains("fаrоs"), "{dicho}");
    }
}
