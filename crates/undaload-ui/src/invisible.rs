//! I2P, para los torrents que están en esa red. Se enciende en Ajustes, al lado de la búsqueda privada, o pidiéndoselo a
//! Undine. El trabajo lo hace [`undaload_engines::i2p`]; aquí está cómo se cuenta.

use std::time::Duration;

use tokio_util::sync::{CancellationToken, DropGuard};
use undaload_engines::componentes::Componente;
use undaload_engines::i2p::EstadoI2p;

use crate::formato;
use crate::runtime::{self, Evento};
use crate::state::State;

/// Mientras entra se mira a menudo; una vez dentro, solo por si se cae.
const ENTRANDO: Duration = Duration::from_secs(1);
const DENTRO: Duration = Duration::from_secs(10);

/// Cómo va, y quién lo está mirando.
#[derive(Debug, Default)]
pub struct Estado {
    /// Nada mientras los torrents no se hayan puesto en marcha.
    pub como: Option<EstadoI2p>,
    vigia: Option<DropGuard>,
}

pub(crate) fn poner(s: &mut State, puesto: bool) {
    if s.preferencias.i2p != puesto {
        runtime::preferir(s, |p| p.i2p = puesto);
        crate::a_fondo::aplicar_red(s);
    }
}

/// Cuenta los cambios mientras esté encendido. Apagado, nadie mira nada.
pub(crate) fn vigilar(s: &mut State) {
    if !s.preferencias.i2p {
        s.i2p = Estado::default();
        return;
    }
    if s.i2p.vigia.is_some() {
        return;
    }
    let corte = CancellationToken::new();
    s.i2p.vigia = Some(corte.clone().drop_guard());
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let mut antes = None;
        loop {
            let ahora = motores.estado_i2p();
            if ahora != antes {
                buzon.enviar(Evento::I2p(ahora));
                antes = ahora;
            }
            let espera = if ahora == Some(EstadoI2p::Dentro) {
                DENTRO
            } else {
                ENTRANDO
            };
            tokio::select! {
                biased;
                () = corte.cancelled() => return,
                () = tokio::time::sleep(espera) => {}
            }
        }
    });
}

/// Lo que hay que descargar para encenderlo. Nada si ya está.
fn lo_que_falta(s: &State) -> Option<String> {
    let gestor = s.entorno.componentes()?;
    gestor
        .detectar(Componente::I2p)
        .is_none()
        .then(|| formato::tamano(gestor.lo_que_baja(Componente::I2p)))
}

/// Lo que pasa al encenderlo, para quien lo tiene que aceptar.
pub(crate) fn lo_que_hace(s: &State) -> String {
    let que = t!(
        "En los torrents que solo están en I2P nadie verá tu dirección. A los demás no les cambia nada."
    );
    match lo_que_falta(s) {
        Some(ocupa) => format!("{que} {}", tf!("Se descargan {ocupa}.")),
        None => que.to_owned(),
    }
}

/// El renglón de Ajustes.
pub(crate) fn como_va(s: &State) -> String {
    if !s.preferencias.i2p {
        return match lo_que_falta(s) {
            Some(ocupa) => tf!(
                "En los torrents de esa red nadie ve tu dirección. Al encenderlo se descargan {ocupa}"
            ),
            None => t!("En los torrents de esa red nadie ve tu dirección").to_owned(),
        };
    }
    match s.i2p.como {
        None => t!("Entra en cuanto se pongan en marcha tus torrents"),
        Some(EstadoI2p::Preparando) => t!("Preparando I2P; los torrents de esa red esperan"),
        Some(EstadoI2p::Entrando) => {
            t!("Entrando en I2P. La primera vez tarda uno o dos minutos")
        }
        Some(EstadoI2p::Dentro) => {
            t!("Dentro de I2P: en los torrents de esa red nadie ve tu dirección")
        }
        Some(EstadoI2p::Fallo) => {
            t!("No he podido entrar en I2P. Se sigue intentando, y los torrents de esa red esperan")
        }
    }
    .to_owned()
}
