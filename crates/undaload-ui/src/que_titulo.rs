//! «La del robot que se enamora» no nombra nada, y buscar esas palabras no lo encuentra. Si el modelo ya está cargado, Undine propone
//! cuál es encima de los resultados, y se pulsa. No se carga a propósito, y solo se ofrece lo que alguna fuente tiene. Al modelo se
//! le pregunta en el Mac; a las fuentes, por el título, como en cualquier búsqueda y por el mismo camino.
//!
//! «La del conejo gordo de blender» no parece una descripción: se le pregunta cuando buscarla no ha dado nada con ese nombre.

use undaload_brain::assistant::Assistant;
use undaload_brain::consejo::Idea;
use undaload_brain::sin_titulo;
use undaload_sources::category::Category;
use undaload_sources::publicacion::nombre_llano;

use crate::consultor;
use crate::runtime::{self, Evento};
use crate::state::State;

/// Un título que puede ser el que se describe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Titulo {
    /// Como se lee: «WALL·E».
    pub nombre: String,
    pub año: Option<u16>,
    /// Lo que se busca al pulsarlo.
    consulta: String,
}

/// Cómo va. Desde que se mira ocupa su renglón, para que lo de debajo no se mueva cuando se sepa.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QueSera {
    Mirando,
    Es(Vec<Titulo>),
    NoSeSabe,
}

/// Se acaba de buscar eso desde Buscar: si describe algo en vez de nombrarlo, se mira qué puede ser.
pub(crate) fn mirar(s: &mut State, id: u64, escrito: &str) {
    if sin_titulo::duda(escrito).is_none() {
        if let Some(b) = s.busqueda.as_mut().filter(|b| b.id == id) {
            b.si_no_sale = Some(escrito.to_owned());
        }
        return;
    }
    preguntar(s, id, escrito, false);
}

/// Han contestado todas. Si no hay nada que lleve lo escrito, puede que lo contara en vez de nombrarlo. Se mira una vez.
pub(crate) fn si_no_ha_salido(s: &mut State) {
    /// Una palabra sola es un nombre.
    const PALABRAS: usize = 2;
    let Some(b) = s.busqueda.as_mut().filter(|b| b.pendientes() == 0) else {
        return;
    };
    let id = b.id;
    let Some(escrito) = b.si_no_sale.take() else {
        return;
    };
    // En chino van juntas, y suelen ser de dos letras.
    let en_chino = escrito.chars().filter(|c| *c >= '\u{2E80}').count() / 2;
    let palabras = escrito.split_whitespace().count().max(en_chino);
    if palabras >= PALABRAS && !crate::mas::hay_buenas(s) {
        preguntar(s, id, &escrito, true);
    }
}

fn preguntar(s: &mut State, id: u64, escrito: &str, sin_nada: bool) {
    let Some(propio) = s.entorno.modelo_propio() else {
        return;
    };
    // Lo que pide la persona va antes que una ocurrencia.
    crate::vista::undine::ceder(s);
    let (modelo, escrito) = (s.asistente.chat_model.clone(), escrito.to_owned());
    let (buzon, infra) = (s.entorno.buzon(), s.entorno.infra());
    let suyo = crate::mas::lo_conocido(s);
    s.entorno.lanzar(async move {
        let Some(config) = propio.ya_cargado(&modelo).await else {
            return;
        };
        buzon.enviar(Evento::QueSera(id, QueSera::Mirando));
        let asistente = Assistant::new(config);
        let mut ideas = if sin_nada {
            sin_titulo::que_sera_sin_nada(&asistente, &escrito).await
        } else {
            sin_titulo::que_sera(&asistente, &escrito).await
        };
        // Devolver lo mismo no es saber qué es, y ya se ha buscado.
        let llano = nombre_llano(&escrito);
        ideas.retain(|(_, i)| nombre_llano(&i.titulo) != llano || llano.is_empty());
        let suyo = std::sync::Arc::new(suyo);
        // Las dos a la vez, y se enseñan en el orden en que las propone.
        let miradas: Vec<_> = ideas
            .into_iter()
            .map(|(clase, idea)| {
                let (suyo, infra) = (suyo.clone(), infra.clone());
                tokio::spawn(async move {
                    let clase = consultor::categoria_de(clase);
                    let consulta = lo_hay(&idea, clase, &suyo, &infra).await?;
                    Some(Titulo {
                        consulta,
                        nombre: idea.titulo,
                        año: idea.año,
                    })
                })
            })
            .collect();
        let mut suyos = Vec::new();
        for m in miradas {
            suyos.extend(m.await.ok().flatten());
        }
        let sera = if suyos.is_empty() {
            QueSera::NoSeSabe
        } else {
            QueSera::Es(suyos)
        };
        buzon.enviar(Evento::QueSera(id, sera));
    });
}

/// Con qué nombre lo tiene alguna fuente: el que se lee o, si no, el original.
async fn lo_hay(
    idea: &Idea,
    clase: Option<Category>,
    suyo: &consultor::Conocido,
    infra: &std::sync::Arc<consultor::InfraRed>,
) -> Option<String> {
    for nombre in std::iter::once(&idea.titulo).chain(&idea.original) {
        if consultor::lo_tiene_alguna(nombre, clase, suyo, infra).await {
            return Some(nombre.clone());
        }
    }
    None
}

/// Lo que se ha sabido de esa búsqueda. Si ya se está en otra, no le importa a nadie.
pub(crate) fn recibir(s: &mut State, id: u64, sera: QueSera) {
    if let Some(b) = s.busqueda.as_mut().filter(|b| b.id == id) {
        b.que_sera = Some(sera);
    }
}

/// Ha pulsado ese: se busca.
pub fn buscarlo(s: &mut State, cual: usize) {
    let suyo = s.busqueda.as_ref().and_then(|b| match &b.que_sera {
        Some(QueSera::Es(suyos)) => suyos.get(cual).cloned(),
        _ => None,
    });
    if let Some(t) = suyo {
        s.consulta = rune::TextEdit::new(&t.consulta);
        runtime::buscar(s);
    }
}

/// Para las escenas: con lo que ya se sabe.
pub(crate) fn de_muestra(suyos: &[(&str, Option<u16>)]) -> QueSera {
    let suyos = suyos.iter().map(|(nombre, año)| Titulo {
        nombre: (*nombre).to_owned(),
        año: *año,
        consulta: (*nombre).to_owned(),
    });
    QueSera::Es(suyos.collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Busqueda;

    fn con(id: u64) -> State {
        State {
            busqueda: Some(Busqueda {
                id,
                ..Busqueda::default()
            }),
            ..State::default()
        }
    }

    #[test]
    fn lo_que_llega_tarde_de_otra_busqueda_no_se_pinta() {
        let mut s = con(2);
        recibir(&mut s, 1, QueSera::NoSeSabe);
        assert_eq!(s.busqueda.as_ref().expect("la hay").que_sera, None);
        recibir(&mut s, 2, QueSera::Mirando);
        let suya = s.busqueda.as_ref().expect("la hay").que_sera.clone();
        assert_eq!(suya, Some(QueSera::Mirando));
    }

    /// Lo que no parece una descripción se guarda por si no sale nada, y se mira una sola vez.
    #[test]
    fn lo_que_no_da_nada_se_mira_al_acabar_y_una_vez() {
        let mut s = con(1);
        mirar(&mut s, 1, "la del conejo gordo de blender");
        let guardado = |s: &State| s.busqueda.as_ref().expect("la hay").si_no_sale.clone();
        assert!(guardado(&s).is_some());
        si_no_ha_salido(&mut s);
        assert_eq!(guardado(&s), None);
        // La que ya se nota que describe se pregunta al buscar, y no otra vez al acabar.
        let mut s = con(1);
        mirar(&mut s, 1, "la peli del payaso de las alcantarillas");
        assert_eq!(guardado(&s), None);
    }

    /// Sin modelo cargado no se pregunta ni se guarda sitio; y un título tampoco se consulta.
    #[test]
    fn sin_modelo_no_se_mira() {
        for escrito in ["la del robot que se enamora", "Metropolis"] {
            let mut s = con(1);
            mirar(&mut s, 1, escrito);
            assert_eq!(s.busqueda.as_ref().expect("la hay").que_sera, None);
        }
    }
}
