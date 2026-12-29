//! El último recurso de una ficha: buscar la obra en la web y que un modelo señale dónde pone lo que falta. La app busca, lee y
//! comprueba; el modelo solo dice qué frase es ([`rellenar`]). De la persona sale el título, el autor y el año, y nada más.

use std::sync::Arc;
use std::time::Duration;

use undaload_brain::rellenar::{self, Hueco, Obra, Pagina, Rellenado};
use undaload_sources::explorar::Escrito;
use undaload_sources::por_dentro::{PorDentro, Que};

use crate::agente::ojos::Abiertos;
use crate::lector::Lector;
use crate::lengua::ModeloAMano;
use crate::state::State;

/// Páginas que se leen de lo que sale: con tres se ve si se contradicen.
const PAGINAS: usize = 3;
/// Entre cuántas se eligen, que algunas no se dejan leer.
const ENTRE: usize = 6;
const UNA_PAGINA: Duration = Duration::from_secs(12);
/// Lo que se le dedica entero. La ficha no espera: ya está abierta con lo suyo.
const TODO: Duration = Duration::from_secs(90);

/// Con qué se busca. No lo hay si la persona lo ha apagado o no tiene modelo.
pub(crate) struct EnLaWeb {
    lector: Lector,
    modelo: ModeloAMano,
    idioma: &'static str,
}

impl EnLaWeb {
    pub(super) fn de(s: &State) -> Option<Self> {
        if !s.preferencias.completar_fichas || !s.preferencias.internet_de_undine {
            return None;
        }
        Some(Self {
            lector: Lector::con(s, &Abiertos::default()),
            modelo: ModeloAMano::de(s)?,
            idioma: match undaload_idioma::actual() {
                undaload_idioma::Idioma::Ingles => "en",
                undaload_idioma::Idioma::Chino => "zh",
                _ => "es",
            },
        })
    }

    /// Lo que dicen las páginas de esa obra, sin aquello en lo que no coinciden.
    pub(super) async fn averiguar(&self, obra: &Obra, faltan: &[Hueco]) -> Vec<Rellenado> {
        // Sin su año ni quién la hizo no se distingue de otra que se llame igual.
        if faltan.is_empty() || obra.año.is_none() && obra.autor.is_none() {
            return Vec::new();
        }
        let hecho = tokio::time::timeout(TODO, self.leer_y_preguntar(obra, faltan)).await;
        hecho.unwrap_or_default()
    }

    async fn leer_y_preguntar(&self, obra: &Obra, faltan: &[Hueco]) -> Vec<Rellenado> {
        let Ok(salen) = self.lector.buscar(&que_buscar(obra), self.idioma).await else {
            return Vec::new();
        };
        let mut dicen = Vec::new();
        for sale in salen.into_iter().take(ENTRE) {
            if dicen.len() == PAGINAS {
                break;
            }
            let leida =
                tokio::time::timeout(UNA_PAGINA, self.lector.leer(&sale.direccion, "")).await;
            let Ok(Ok(p)) = leida else { continue };
            let pagina = Arc::new(Pagina {
                titulo: p.leida.titulo,
                texto: sin_enlaces(&p.leida.texto),
                direccion: p.direccion,
            });
            let suyo = self
                .modelo
                .preguntar(|config| {
                    let pagina = pagina.clone();
                    async move { rellenar::rellenar(&config, obra, faltan, &pagina).await }
                })
                .await;
            match suyo {
                Some(Ok(suyo)) if !suyo.is_empty() => dicen.push(suyo),
                Some(Ok(_)) => {}
                Some(Err(e)) => {
                    undaload_sistema::diario::anotar("fichas", format!("el modelo no la lee: {e}"));
                    break;
                }
                // Está con la persona, o no está puesto: otro día.
                None => break,
            }
        }
        rellenar::de_acuerdo(dicen)
    }
}

fn que_buscar(obra: &Obra) -> String {
    let año = obra.año.map(|a| a.to_string());
    let partes = [
        Some(format!("\"{}\"", obra.titulo.replace('"', " "))),
        obra.autor.clone(),
        año,
        Some(obra.que_es.clone()),
    ];
    let partes: Vec<String> = partes
        .into_iter()
        .flatten()
        .filter(|p| !p.is_empty())
        .collect();
    partes.join(" ")
}

/// El texto llega en Markdown con sus direcciones dentro: «[Murnau](https://…)» se lee «Murnau», que es como lo copia el modelo.
pub(super) fn sin_enlaces(texto: &str) -> String {
    let mut sale = String::with_capacity(texto.len());
    let mut resto = texto;
    while let Some(i) = resto.find("](") {
        let (antes, despues) = resto.split_at(i);
        // La dirección puede llevar paréntesis: «…/Dune_(novela)».
        let mut dentro = 0_i32;
        let seguido = despues[1..].char_indices().take_while(|(_, c)| *c != '\n');
        let fin = seguido.into_iter().find_map(|(n, c)| {
            dentro += match c {
                '(' => 1,
                ')' => -1,
                _ => 0,
            };
            (dentro == 0).then_some(n + 2)
        });
        let abre = antes.rfind('[');
        match (abre, fin) {
            (Some(a), Some(fin)) => {
                let imagen = antes[..a].ends_with('!');
                sale.push_str(antes[..a].trim_end_matches('!'));
                if !imagen {
                    sale.push_str(&antes[a + 1..]);
                }
                resto = &despues[fin..];
            }
            _ => {
                sale.push_str(antes);
                sale.push_str("](");
                resto = &despues[2..];
            }
        }
    }
    sale.push_str(resto);
    sale.replace("**", "").replace("__", "")
}

/// Lo que han dicho, como lo enseña la ficha: con la página de la que sale cada cosa.
pub(super) fn como_ficha(dicho: Vec<Rellenado>) -> PorDentro {
    let mut p = PorDentro::default();
    for r in dicho {
        match r.hueco {
            Hueco::DeQueVa => p
                .textos
                .push((Que::DeQueVa, Escrito::de_markdown(&r.valor))),
            Hueco::Fecha => p.datos.push(("Año", r.valor)),
            Hueco::Quien => p.datos.push(("Autor", r.valor)),
        }
        let casa = reqwest::Url::parse(&r.de)
            .ok()
            .and_then(|u| Some(u.host_str()?.trim_start_matches("www.").to_owned()));
        if let Some(casa) = casa
            && !p.segun.iter().any(|(_, url)| *url == r.de)
        {
            p.segun.push((casa, r.de));
        }
    }
    p
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_texto_se_lee_sin_direcciones() {
        for (con, sin) in [
            (
                "La dirigió [F. W. Murnau](https://a.example/Murnau_(cine)) en 1922.",
                "La dirigió F. W. Murnau en 1922.",
            ),
            (
                "![cartel](https://a.example/x.jpg)Un **conde**.",
                "Un conde.",
            ),
            ("Sin cerrar [así](https://a", "Sin cerrar [así](https://a"),
            ("Una lista [1] (y más)", "Una lista [1] (y más)"),
        ] {
            assert_eq!(sin_enlaces(con), sin);
        }
    }

    #[test]
    fn solo_sale_lo_que_se_sabe_de_la_obra() {
        let obra = Obra {
            titulo: "Nosferatu".into(),
            que_es: "película".into(),
            año: Some(1922),
            autor: None,
        };
        assert_eq!(que_buscar(&obra), "\"Nosferatu\" 1922 película");
    }

    #[test]
    fn cada_dato_dice_de_que_pagina_sale() {
        let de = "https://www.cine.example/nosferatu".to_owned();
        let p = como_ficha(vec![
            Rellenado {
                hueco: Hueco::Fecha,
                valor: "1922".into(),
                de: de.clone(),
            },
            Rellenado {
                hueco: Hueco::Quien,
                valor: "F. W. Murnau".into(),
                de: de.clone(),
            },
        ]);
        assert_eq!(p.segun, [("cine.example".to_owned(), de)]);
        assert_eq!(p.datos.len(), 2);
    }
}
