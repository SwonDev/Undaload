//! Lo que se le cuenta al servidor de casa del que es lo que se ve: que se ha empezado, por dónde va y dónde se deja.
//! Así se sigue en la tele del salón por donde se dejó aquí.

use undaload_engines::fallos::HaFallado as _;
use undaload_engines::servidores::{Aviso, es_de_servidor};

use super::Viendo;
use crate::servidores::contar;
use crate::state::State;

/// Ya se ve. En privado, o si se ha pedido no apuntarlo, el servidor no se entera.
pub(super) fn empieza(s: &mut State) {
    let privada = s.preferencias.privada;
    let Some(v) = &s.viendo else { return };
    if v.contado || privada || v.sin_rastro(s) || !es_de_servidor(&v.ruta) {
        return;
    }
    contar(s, &v.ruta, Aviso::Empieza(v.tiempo));
    if let Some(v) = &mut s.viendo {
        v.contado = true;
    }
}

/// ¿Se ha quedado sin archivo lejos del final?
pub(super) fn se_ha_cortado(v: &Viendo) -> bool {
    es_de_servidor(&v.ruta)
        && v.duracion
            .is_some_and(|d| v.tiempo < (d - 60.0).max(d * 0.9))
}

pub(super) fn va(s: &State) {
    if let Some(v) = s.viendo.as_ref().filter(|v| v.contado) {
        contar(s, &v.ruta, Aviso::Va(v.tiempo, v.pausa));
    }
}

/// Dónde se deja: entero, si ya estaba en los créditos.
fn final_de(s: &State) -> Option<Aviso> {
    let v = s.viendo.as_ref().filter(|v| v.contado)?;
    let visto = v.acabado || v.tiempo > 0.0 && v.recuerdo() == 0.0;
    let segundo = v.duracion.filter(|_| visto).unwrap_or(v.tiempo);
    Some(Aviso::Acaba(segundo))
}

pub(super) fn acaba(s: &mut State) {
    if let Some(aviso) = final_de(s)
        && let Some(v) = &mut s.viendo
    {
        v.contado = false;
        let ruta = v.ruta.clone();
        contar(s, &ruta, aviso);
    }
}

/// La app se cierra, o el Mac se duerme: no hay tiempo de hablar con él. Queda apuntado, y se le cuenta al volver.
pub(super) fn al_salir(s: &State) {
    if let (Some(aviso), Some(v)) = (final_de(s), &s.viendo) {
        let motores = s.entorno.motores();
        let _ = motores
            .dejar_para_el_servidor(&v.ruta, aviso)
            .ha_fallado("servidores");
    }
}
