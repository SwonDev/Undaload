//! Por dónde suena: por donde suene el Mac o por la salida que se elija aquí, que se recuerda. Si la elegida no
//! está (unos auriculares apagados), suena por la del Mac, y vuelve a ella en cuanto aparece. Si se va mientras suena por
//! ella, se para: lo que se oía en unos auriculares no sigue solo por los altavoces.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use undaload_reproductor::Orden;

use super::desfase::{Salida, recibir_salida};
use super::{Fase, alternar_pausa, otras};
use crate::runtime::preferir;
use crate::state::State;

/// La salida elegida, con su nombre: también se dice cuando no está.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Elegida {
    pub id: String,
    pub nombre: String,
}

/// Lo que se sabe de las salidas del Mac.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Leidas {
    /// La que usa macOS ahora.
    pub del_mac: Option<Salida>,
    /// Todas.
    pub todas: Vec<Salida>,
}

/// La elegida, si está enchufada.
fn presente(s: &State) -> Option<&Salida> {
    let elegida = s.preferencias.cine.salida.as_ref()?;
    s.salidas.todas.iter().find(|x| x.id == elegida.id)
}

/// Con qué se le dice al reproductor. Mientras no se haya leído la lista, se confía en que está.
fn para_el_reproductor(s: &State) -> Option<String> {
    let elegida = s.preferencias.cine.salida.as_ref()?;
    (s.salidas.todas.is_empty() || presente(s).is_some()).then(|| elegida.id.clone())
}

/// La orden con la que empieza un reproductor recién arrancado. Sin nada si suena por la del Mac.
pub(super) fn al_empezar(s: &State) -> Option<Orden> {
    para_el_reproductor(s).map(|id| Orden::Salida(Some(id)))
}

fn aplicar(s: &mut State) {
    let suena = presente(s).or(s.salidas.del_mac.as_ref()).cloned();
    let orden = Orden::Salida(para_el_reproductor(s));
    if s.salidas.dicha != Some(orden.clone()) {
        if let Some(v) = &s.viendo {
            v.ordenar(orden.clone());
        }
        super::encadenar::al_relevo(s, orden.clone());
        super::otras::a_todas(s, &orden);
        s.salidas.dicha = Some(orden);
    }
    recibir_salida(s, suena);
}

/// Lo que puede tardar macOS en decir que se ha ido una por la que ya no suena.
const HACE_NADA: Duration = Duration::from_secs(3);

/// La salida por la que sonaba y que ya no está, si se acaba de ir.
fn perdida(s: &State, quedan: &[Salida]) -> Option<String> {
    let x = &s.salidas;
    let reciente = x.reciente.as_ref();
    let reciente = reciente.filter(|(_, cuando)| cuando.elapsed() < HACE_NADA);
    let por = x.actual.iter().map(|a| &a.id);
    por.chain(reciente.map(|(id, _)| id))
        .filter(|id| !quedan.iter().any(|q| q.id == **id))
        .find_map(|id| x.todas.iter().find(|t| t.id == *id))
        .map(|t| t.nombre.clone())
}

/// Para lo que esté sonando en este Mac.
fn callar(s: &mut State) {
    let suena = s.viendo.as_ref().is_some_and(|v| {
        let quieto = v.pausa || v.acabado || v.ofrece.is_some() || v.fase != Fase::Abierto;
        !quieto && !v.en_la_tele() && v.espera_a_que_llegue().is_none()
    });
    if suena {
        alternar_pausa(s);
    }
}

/// Ha cambiado lo que hay enchufado, o por dónde suena el Mac.
pub fn recibir(s: &mut State, leidas: Leidas) {
    if s.viendo.is_none() {
        return;
    }
    let perdida = perdida(s, &leidas.todas);
    if perdida.is_some() {
        // Antes de cambiar de salida: que no se escape nada por los altavoces.
        otras::en_cada_una(s, callar);
        callar(s);
    }
    let antes = presente(s).is_some();
    let sabidas = !s.salidas.todas.is_empty();
    s.salidas.todas = leidas.todas;
    s.salidas.del_mac = leidas.del_mac;
    let ahora = presente(s).is_some();
    if s.salidas.dicha.is_none() {
        // El reproductor ya empezó por la elegida.
        s.salidas.dicha = Some(Orden::Salida(
            s.preferencias.cine.salida.as_ref().map(|e| e.id.clone()),
        ));
    }
    aplicar(s);
    if let Some(nombre) = perdida {
        if let Some(v) = &mut s.viendo {
            v.decir(tf!("«{}» ya no está: en pausa", nombre));
        }
    } else if sabidas
        && antes != ahora
        && let Some(e) = s.preferencias.cine.salida.clone()
        && let Some(v) = &mut s.viendo
    {
        v.decir(if ahora {
            tf!("Suena por «{}»", e.nombre)
        } else {
            tf!("«{}» ya no está: suena por la del Mac", e.nombre)
        });
    }
}

/// Elige por dónde suena; sin nada, por donde suene el Mac. Vale para todo lo que se vea y se oiga.
pub fn elegir(s: &mut State, id: Option<&str>) {
    let elegida = id.and_then(|id| {
        let suya = s.salidas.todas.iter().find(|x| x.id == id)?;
        Some(Elegida {
            id: suya.id.clone(),
            nombre: suya.nombre.clone(),
        })
    });
    if id.is_some() && elegida.is_none() {
        return;
    }
    let dicho = elegida.as_ref().map_or_else(
        || t!("Suena por donde suene el Mac").to_owned(),
        |e| tf!("Suena por «{}»", e.nombre),
    );
    preferir(s, |p| p.cine.salida = elegida);
    aplicar(s);
    if let Some(v) = &mut s.viendo {
        v.lista = None;
        v.decir(dicho);
    }
}

/// La elegida, si ahora no está: se dice en la lista.
pub fn ausente(s: &State) -> Option<&str> {
    let elegida = s.preferencias.cine.salida.as_ref()?;
    (!s.salidas.todas.is_empty() && presente(s).is_none()).then_some(elegida.nombre.as_str())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::reproduccion::{Viendo, desfase};

    fn una(id: &str) -> Salida {
        Salida {
            id: id.into(),
            nombre: format!("Salida {id}"),
        }
    }

    fn hay(todas: &[&str]) -> Leidas {
        Leidas {
            del_mac: Some(una(todas[0])),
            todas: todas.iter().map(|id| una(id)).collect(),
        }
    }

    /// Sin haber elegido ninguna: suena por la del Mac, que eran unos auriculares.
    #[test]
    fn al_irse_por_la_que_sonaba_se_para_y_al_cambiar_de_una_a_otra_no() {
        for avisa_antes in [false, true] {
            let mut s = State::default();
            let mut v = Viendo::nuevo(7, "aa", 0, Path::new("Sintel.mkv"));
            v.mostrar(600.0, 3_600.0, 0.5);
            let _ordenes = v.de_prueba();
            s.viendo = Some(v);
            let parado = |s: &State| s.viendo.as_ref().is_some_and(|v| v.pausa);
            recibir(&mut s, hay(&["altavoces", "cascos", "tele"]));
            recibir(&mut s, hay(&["cascos", "altavoces", "tele"]));
            // Se apaga otra por la que no sonaba.
            recibir(&mut s, hay(&["cascos", "altavoces"]));
            assert!(!parado(&s));
            if avisa_antes {
                recibir(&mut s, hay(&["altavoces", "cascos"]));
                assert!(!parado(&s), "las dos están: ha cambiado la persona");
            }
            recibir(&mut s, hay(&["altavoces"]));
            assert!(parado(&s));
        }
    }

    #[test]
    fn la_elegida_se_recuerda_y_si_se_va_suena_por_la_del_mac() {
        let mut s = State::default();
        let mut v = Viendo::nuevo(7, "aa", 0, Path::new("Sintel.mkv"));
        v.mostrar(600.0, 3_600.0, 0.5);
        let ordenes = v.de_prueba();
        s.viendo = Some(v);
        s.preferencias.desfases.insert("cascos".into(), 0.2);
        recibir(&mut s, hay(&["altavoces", "cascos"]));
        assert!(ordenes.borrow().is_empty(), "ya suena por ahí");
        elegir(&mut s, Some("cascos"));
        assert_eq!(
            ordenes.borrow()[..],
            [Orden::Salida(Some("cascos".into())), Orden::Desfase(0.2)],
            "con su desfase, y no el de la del Mac"
        );
        ordenes.borrow_mut().clear();
        recibir(&mut s, hay(&["altavoces"]));
        // Seguía sonando por los altavoces, a la vista de todos: ahora se para antes de cambiar.
        assert_eq!(
            ordenes.borrow()[..],
            [Orden::Pausa(true), Orden::Salida(None), Orden::Desfase(0.0)]
        );
        assert_eq!(ausente(&s), Some("Salida cascos"));
        ordenes.borrow_mut().clear();
        recibir(&mut s, hay(&["altavoces", "cascos"]));
        assert_eq!(ordenes.borrow()[0], Orden::Salida(Some("cascos".into())));
        let parado = s.viendo.as_ref().is_some_and(|v| v.pausa);
        assert!(parado, "volver a ponérselos no lo pone en marcha");
        assert_eq!(desfase(&s), 0.2);
        // Una que no existe no se puede elegir.
        elegir(&mut s, Some("tele"));
        assert_eq!(
            s.preferencias.cine.salida.as_ref().map(|e| &*e.id),
            Some("cascos")
        );
        elegir(&mut s, None);
        assert_eq!(al_empezar(&s), None);
    }
}
