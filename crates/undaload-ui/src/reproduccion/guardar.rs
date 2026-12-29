//! Guardar algo de lo que se está viendo en un archivo nuevo, a su lado: un trozo, solo el sonido, o el mismo
//! sin las pistas que no se quieren.

use std::path::PathBuf;

use undaload_engines::sacar::{Formato, Pedido, Que, Sonido};
use undaload_reproductor::Tipo;

use super::Viendo;
use super::repetir::Repite;
use crate::biblioteca::acciones;
use crate::menus::Linea;
use crate::state::State;

const TROZO: &str = "guardar:trozo";
const GIF: &str = "guardar:gif";
const SOLO: &str = "guardar:solo";
const SONIDO: &str = "guardar:sonido:";
const SONIDO_DEL_TROZO: &str = "guardar:sonido-del-trozo";

/// El archivo de lo que se ve, si está entero en el disco: de lo que aún baja no hay nada que guardar.
fn entero(s: &State, v: &Viendo) -> Option<PathBuf> {
    let acabada = s.fila_por_id(&v.id).is_none_or(|f| f.terminada());
    let suelto = v.en_linea.is_none() && v.disco().is_none();
    v.en_disco().filter(|_| acabada && suelto)
}

fn trozo(v: &Viendo) -> Option<(f64, f64)> {
    match v.repite {
        Repite::Trozo(desde, hasta) => Some((desde, hasta)),
        _ => None,
    }
}

/// Qué puesto ocupa la pista puesta entre las de su clase que van dentro del archivo.
fn puesto(v: &Viendo, tipo: Tipo) -> Option<usize> {
    let mut suyas: Vec<_> = v
        .de(tipo)
        .filter(|p| p.origen.is_none())
        .filter_map(|p| Some((p.flujo?, p.puesta)))
        .collect();
    suyas.sort_unstable();
    suyas.iter().position(|(_, puesta)| *puesta)
}

/// Lo que se puede guardar de lo que se está viendo.
pub(super) fn lineas(s: &State, v: &Viendo) -> Option<Vec<Vec<Linea>>> {
    entero(s, v)?;
    let mut grupos = Vec::new();
    if trozo(v).is_some() {
        grupos.push(vec![
            Linea::nueva(TROZO, t!("Este trozo")),
            Linea::nueva(GIF, t!("Este trozo, en GIF")),
            Linea::nueva(SONIDO_DEL_TROZO, t!("El sonido de este trozo")),
        ]);
    }
    if puesto(v, Tipo::Audio).is_some() {
        let suyos = Sonido::TODOS.into_iter().map(|como| {
            let n = como.nombre();
            Linea::nueva(format!("{SONIDO}{n}"), tf!("Solo el sonido, en {n}"))
        });
        grupos.push(suyos.collect());
        let otras = |tipo| v.de(tipo).filter(|p| p.origen.is_none()).count() > 1;
        if otras(Tipo::Audio) || otras(Tipo::Subtitulos) {
            let nombre = if puesto(v, Tipo::Subtitulos).is_some() {
                t!("Solo con este sonido y estos subtítulos")
            } else {
                t!("Solo con este sonido")
            };
            grupos.push(vec![Linea::nueva(SOLO, nombre)]);
        }
    }
    (!grupos.is_empty()).then_some(grupos)
}

/// Hace lo elegido en ese menú. Dice si era suyo.
pub(super) fn elegir(s: &mut State, elegido: &str) -> bool {
    if !elegido.starts_with("guardar:") {
        return false;
    }
    let Some(v) = &s.viendo else { return true };
    let Some(ruta) = entero(s, v) else {
        return true;
    };
    let sonido = puesto(v, Tipo::Audio).unwrap_or_default();
    let pedido = match elegido {
        TROZO => Pedido {
            que: Que::Video,
            trozo: trozo(v),
        },
        GIF => Pedido {
            que: Que::En(Formato::Gif),
            trozo: trozo(v),
        },
        SONIDO_DEL_TROZO => Pedido {
            que: Que::Sonido(Sonido::Mp3, sonido),
            trozo: trozo(v),
        },
        SOLO => Pedido {
            que: Que::Solo {
                sonido,
                textos: puesto(v, Tipo::Subtitulos),
            },
            trozo: None,
        },
        otro => {
            let como = Sonido::TODOS
                .into_iter()
                .find(|c| otro.strip_prefix(SONIDO) == Some(c.nombre()));
            let Some(como) = como else { return true };
            Pedido {
                que: Que::Sonido(como, sonido),
                trozo: None,
            }
        }
    };
    let titulo = v.titulo.clone();
    if acciones::sacar(s, &tf!("«{titulo}»"), ruta, pedido)
        && let Some(v) = &mut s.viendo
    {
        v.decir(t!("Guardándolo a su lado. Se avisa al acabar"));
    }
    true
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::escenas::pista;

    #[test]
    fn el_puesto_es_el_de_dentro_del_archivo() {
        let mut v = Viendo::nuevo(7, "aa", 0, Path::new("Sintel.mkv"));
        let con = |id, tipo, flujo, puesta| undaload_reproductor::Pista {
            flujo,
            ..pista(id, tipo, "", "", puesta)
        };
        let suelto = undaload_reproductor::Pista {
            origen: Some("http://127.0.0.1:1/a.srt".into()),
            ..con(3, Tipo::Subtitulos, Some(0), true)
        };
        v.pistas = vec![
            con(2, Tipo::Audio, Some(4), true),
            con(1, Tipo::Audio, Some(1), false),
            con(1, Tipo::Subtitulos, Some(2), false),
            suelto,
        ];
        assert_eq!(puesto(&v, Tipo::Audio), Some(1));
        assert_eq!(
            puesto(&v, Tipo::Subtitulos),
            None,
            "los de fuera no van dentro"
        );
        v.repite = Repite::Desde(3.0);
        assert_eq!(trozo(&v), None, "a medio marcar no es un trozo");
    }
}
