//! Averiguar antes de hablar: las fichas públicas y la Wikipedia a la vez, y lo que dice cada una con su página. Lo que no consta se dice
//! que no consta.

use std::time::Duration;

use undaload_sources::fichas::consta::{self, Articulo, Consta};
use undaload_sources::fichas::detalle::{Candidata, Detalle, Que};

use super::{Noticia, ha_leido};
use crate::runtime::Evento;
use crate::state::State;
use crate::unico::suyas;

/// Lo que se espera a cada sitio.
const PLAZO: Duration = Duration::from_secs(9);
const LARGO: usize = 160;

/// «"Ocho apellidos vascos" (2014), "Ocho apellidos catalanes" (2015)».
pub(super) fn nombradas(suyas: &[Candidata]) -> String {
    let suyas = suyas.iter().map(|c| {
        let ano = c.año.map(|a| format!(" ({a})")).unwrap_or_default();
        format!("\"{}\"{ano}", suyas::corto(&c.nombre))
    });
    suyas.collect::<Vec<_>>().join(", ")
}

/// Mira `que` en todos a la vez y se lo cuenta a esa llamada. `dato` es lo que hace falta saber de ello.
pub(super) fn averiguar(s: &mut State, llamada: String, que: &str, dato: &str) {
    ha_leido(s);
    let red = s
        .preferencias
        .datos_publicos
        .then(|| s.entorno.infra().transporte_de_obras())
        .flatten();
    let corto = |t: &str| t.trim().chars().take(LARGO).collect::<String>();
    let (que, dato) = (corto(que), corto(dato));
    let idioma = match undaload_idioma::actual() {
        undaload_idioma::Idioma::Ingles => "en",
        undaload_idioma::Idioma::Chino => "zh",
        _ => "es",
    };
    let (vez, buzon) = (s.directo.vez, s.entorno.buzon());
    s.entorno.lanzar(async move {
        let (dice, consultado) = match red.filter(|_| !que.is_empty()) {
            Some(red) => {
                let red = red.as_ref();
                let (peli, serie, dicen) = tokio::join!(
                    a_tiempo(consta::consta(red, &que, None, None, Que::Pelicula)),
                    a_tiempo(consta::consta(red, &que, None, None, Que::Serie)),
                    a_tiempo(consta::wikipedia(red, idioma, &que, &dato)),
                );
                lo_averiguado(&que, [("film", peli), ("series", serie)], dicen)
            }
            None => {
                let dice = "It could not be looked up: que is empty, or they do not let the app ask public sites.";
                (dice.to_owned(), Vec::new())
            }
        };
        let noticia = Noticia::Averiguado(llamada, dice, consultado);
        buzon.enviar(Evento::Directo(vez, Box::new(noticia)));
    });
}

async fn a_tiempo<T>(pregunta: impl Future<Output = Result<T, String>>) -> Option<T> {
    tokio::time::timeout(PLAZO, pregunta).await.ok()?.ok()
}

/// Lo que ha contestado cada sitio, con quién lo dice, y las páginas de donde sale.
fn lo_averiguado(
    que: &str,
    fichas: [(&str, Option<Consta>); 2],
    dicen: Option<Vec<Articulo>>,
) -> (String, Vec<(String, String)>) {
    let (mut dice, mut consultado) = (Vec::new(), Vec::new());
    for (clase, consta) in fichas {
        dice.push(match consta {
            Some(Consta::Es(d)) => {
                let suyas = d.fuentes.iter().map(|f| (d.nombre.clone(), f.url.clone()));
                consultado.extend(suyas);
                de_su_ficha(clase, &d)
            }
            Some(Consta::Varias(v)) => {
                format!("More than one {clase} has that name: {}.", nombradas(&v))
            }
            Some(Consta::NoConsta(v)) if v.is_empty() => {
                format!("Nothing called \"{que}\" is on record as {clase}.")
            }
            Some(Consta::NoConsta(v)) => format!(
                "Nothing called \"{que}\" is on record as {clase}. With a similar name: {}.",
                nombradas(&v)
            ),
            None => format!("Whether there is a {clase} with that name is not known: the records have not answered."),
        });
    }
    match dicen {
        Some(articulos) if !articulos.is_empty() => {
            for a in articulos {
                let suyo: Vec<String> = a.dice.iter().map(|p| p.replace('"', "'")).collect();
                dice.push(format!(
                    "Wikipedia, \"{}\": \"{}\"",
                    a.titulo,
                    suyo.join(" […] ")
                ));
                consultado.push((a.titulo, a.url));
            }
        }
        Some(_) => dice.push("Wikipedia has nothing on it.".to_owned()),
        None => dice.push("Wikipedia has not answered.".to_owned()),
    }
    dice.push(
        "Anything that is not here has not been confirmed. If two of these disagree, say both."
            .to_owned(),
    );
    (dice.join("\n"), consultado)
}

fn todos(v: &[String]) -> Vec<&str> {
    v.iter().map(String::as_str).collect()
}

fn de_su_ficha(clase: &str, d: &Detalle) -> String {
    let no_consta = |que: &str| format!("{que} not known");
    let lista = |que: &str, suyos: Vec<&str>| {
        (!suyos.is_empty()).then(|| format!("{que}: {}", suyos.join(", ")))
    };
    let reparto = d
        .reparto
        .iter()
        .take(6)
        .map(|q| q.nombre.as_str())
        .collect();
    let partes = [
        Some(format!("The {clase} \"{}\"", d.titulo())),
        Some(d.año.map_or_else(|| no_consta("year"), |a| a.to_string())),
        Some(
            d.minutos
                .map_or_else(|| no_consta("length"), undaload_brain::agente::undine::dura),
        ),
        lista("kind", todos(&d.generos)),
        lista("directed by", todos(&d.direccion)),
        lista("with", reparto),
        d.idioma_original
            .as_ref()
            .map(|i| format!("original language: {i}")),
        d.saga.as_ref().map(|x| format!("part of: {x}")),
        (!d.sinopsis.is_empty()).then(|| format!("\"{}\"", d.sinopsis.replace('"', "'"))),
    ];
    partes.into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// «Ocho apellidos gallegos» no consta: se dice, con las que sí, y sin afirmar nada que no se haya leído.
    #[test]
    fn de_lo_que_no_consta_se_dice_que_no_consta() {
        let una = |nombre: &str, año| Candidata {
            id: "wd:Q1".into(),
            nombre: nombre.into(),
            dato: String::new(),
            año: Some(año),
        };
        let parecidas = vec![
            una("Ocho apellidos vascos", 2014),
            una("Ocho apellidos catalanes", 2015),
        ];
        let (dice, consultado) = lo_averiguado(
            "Ocho apellidos gallegos",
            [
                ("film", Some(Consta::NoConsta(parecidas))),
                ("series", None),
            ],
            Some(Vec::new()),
        );
        assert!(
            dice.contains("Nothing called \"Ocho apellidos gallegos\" is on record as film"),
            "{dice}"
        );
        assert!(
            dice.contains("\"Ocho apellidos catalanes\" (2015)"),
            "{dice}"
        );
        assert!(
            dice.contains("series with that name is not known"),
            "{dice}"
        );
        assert!(consultado.is_empty());
    }

    #[test]
    fn de_su_ficha_lo_que_falta_se_dice() {
        let d = Detalle {
            nombre: "El día de la bestia".into(),
            año: Some(1995),
            ..Detalle::default()
        };
        assert_eq!(
            de_su_ficha("film", &d),
            "The film \"El día de la bestia\" · 1995 · length not known"
        );
    }
}
