//! Mirar cómo ha quedado algo que se acaba de pedir. Casi nada cambia en el acto: una descarga tarda en pararse, y una tele en contestar.

use std::time::{Duration, Instant};

use undaload_brain::agente::recibo::Recibo;
use undaload_engines::EstadoDescarga;

use crate::reproduccion::Viendo;
use crate::reproduccion::antes::{Cual, Va};
use crate::state::{Fila, State};

/// Lo más que se espera a verlo.
const PLAZO: Duration = Duration::from_secs(8);
/// Para una tele: lo que se le da para contestar y, después, lo que tarda en cogerlo.
const PLAZO_DE_LA_TELE: Duration = Duration::from_secs(25);

/// Lo que se ve ahora mismo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Visto {
    /// Ha quedado como se quería.
    Si,
    /// Todavía no.
    No,
    /// No hay manera de mirarlo.
    NoSeSabe,
    /// Espera a que ella conteste algo que tiene delante.
    Ella(String),
    /// Ya se sabe que no, y por qué.
    NoVa(String),
}

impl From<bool> for Visto {
    fn from(si: bool) -> Self {
        if si { Self::Si } else { Self::No }
    }
}

impl From<Option<bool>> for Visto {
    fn from(visto: Option<bool>) -> Self {
        visto.map_or(Self::NoSeSabe, Self::from)
    }
}

/// Algo que se está esperando a ver.
pub(crate) struct Mira {
    ve: Box<dyn Fn(&State) -> Visto + Send>,
    desde: Instant,
    plazo: Duration,
    que: String,
    si_no: String,
}

impl std::fmt::Debug for Mira {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mira")
            .field("que", &self.que)
            .finish_non_exhaustive()
    }
}

impl Mira {
    pub(crate) fn nueva<V: Into<Visto>>(
        ve: impl Fn(&State) -> V + Send + 'static,
        que: impl Into<String>,
        si_no: impl Into<String>,
    ) -> Self {
        Self {
            ve: Box::new(move |s| ve(s).into()),
            desde: Instant::now(),
            plazo: PLAZO,
            que: que.into(),
            si_no: si_no.into(),
        }
    }

    /// Eso, en una tele que primero hay que encontrar.
    pub(super) fn en_la_tele(cual: Cual) -> Self {
        Self {
            plazo: PLAZO_DE_LA_TELE,
            ..Self::nueva(
                move |s| en_la_tele(s, &cual),
                "Se está viendo en la tele.",
                "No está en ninguna tele: hay alguna en la red, pero no lo ha cogido.",
            )
        }
    }

    /// Cómo ha quedado, si ya se ve o ya no se espera más.
    pub(crate) fn fin(&self, s: &State) -> Option<Recibo> {
        let visto = match (self.ve)(s) {
            Visto::Ella(que) => return Some(Recibo::FaltaElla(que)),
            Visto::NoVa(por) => return Some(Recibo::NoHecho(por)),
            Visto::Si => Some(true),
            _ if self.desde.elapsed() < self.plazo => return None,
            Visto::No => Some(false),
            Visto::NoSeSabe => None,
        };
        Some(Recibo::mirado(visto, self.que.clone(), self.si_no.clone()))
    }
}

/// Esa descarga está parada, o no queda ninguna en marcha.
pub(super) fn parada(s: &State, id: Option<&str>) -> bool {
    let quieta = |f: &Fila| f.terminada() || f.estado == EstadoDescarga::Pausada;
    match id {
        Some(id) => s.fila_por_id(id).is_none_or(|f| quieta(&f)),
        None => s.filas().iter().all(quieta),
    }
}

/// Si se está viendo ese archivo de la Biblioteca. `en_tele`, si tenía que ser en una tele.
pub(super) fn se_esta_viendo(s: &State, id: i64, en_tele: bool) -> Visto {
    let Some(f) = s.biblioteca.ficha(id) else {
        return Visto::No;
    };
    let suyo = s.viendo.as_ref().filter(|v| {
        !v.ruta.as_os_str().is_empty() && (f.e.ruta.ends_with(&v.ruta) || v.ruta == f.e.ruta)
    });
    como_se_ve(s, suyo, en_tele)
}

/// Cómo va lo que se ha pedido para la tele, desde que se busca una.
fn en_la_tele(s: &State, cual: &Cual) -> Visto {
    match (s.antes_de_la_tele.como_va(cual), cual) {
        (None | Some(Va::Buscando), _) => Visto::No,
        (Some(Va::SinTele(por)), _) => Visto::NoVa(por.clone()),
        (Some(Va::Abierto), Cual::Suya(id)) => se_esta_viendo(s, *id, true),
        (Some(Va::Abierto), Cual::Descarga(id)) => {
            como_se_ve(s, s.viendo.as_ref().filter(|v| v.id == *id), true)
        }
    }
}

fn como_se_ve(s: &State, suyo: Option<&Viendo>, en_tele: bool) -> Visto {
    match suyo {
        Some(v) if en_tele && v.en_la_tele() => Visto::Si,
        Some(v) if en_tele && v.panel_tele => Visto::Ella(
            "The list of TVs is open and none has been chosen: nothing is on a TV.".to_owned(),
        ),
        Some(_) if !en_tele => Visto::Si,
        // Un libro o un documento se enseñan en el visor.
        None if !en_tele && s.visor.abierto.is_some() => Visto::Si,
        _ if s.dialogo.is_some() => {
            Visto::Ella("The app has asked them something before opening it.".to_owned())
        }
        _ => Visto::No,
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn hasta_que_no_se_ve_no_esta_hecho() {
        let mut s = State::default();
        let mira =
            |s: &State| Mira::nueva(|s: &State| s.preferencias.avisar, "Puesto.", "No.").fin(s);
        s.preferencias.avisar = false;
        assert_eq!(mira(&s), None, "aún se espera");
        s.preferencias.avisar = true;
        assert!(mira(&s).expect("ya se ve").esta_hecho());
        let tarde = Mira {
            desde: Instant::now().checked_sub(PLAZO).expect("hace un rato"),
            ..Mira::nueva(|_: &State| None::<bool>, "Pedido.", "No.")
        };
        let fin = tarde.fin(&s).expect("ya no se espera más");
        assert_eq!(fin, Recibo::NoSeSabe("Pedido.".to_owned()));
        let ella = Mira::nueva(|_: &State| Visto::Ella("Un cuadro.".to_owned()), "", "");
        assert_eq!(
            ella.fin(&s),
            Some(Recibo::FaltaElla("Un cuadro.".to_owned()))
        );
    }

    /// «Nosferatu está en la tele del salón», sin ninguna tele.
    #[test]
    fn sin_tele_no_esta_en_la_tele() {
        let s = State::default();
        assert_eq!(se_esta_viendo(&s, 1, true), Visto::No);
        assert_eq!(en_la_tele(&s, &Cual::Suya(1)), Visto::No);
        let ya = Mira::nueva(|_: &State| Visto::NoVa("No hay.".to_owned()), "", "");
        assert_eq!(ya.fin(&s), Some(Recibo::NoHecho("No hay.".to_owned())));
        assert!(parada(&s, None));
    }
}
