//! Los programas que usa Undaload por dentro, en Ajustes.

use undaload_engines::piezas::{EstadoPieza, Pieza, Situacion};

use crate::state::State;
use crate::vista::ajustes::Apartado;

fn pieza(pieza: Pieza, version: &str, situacion: Situacion) -> EstadoPieza {
    EstadoPieza {
        pieza,
        version: Some(version.to_owned()),
        anterior: None,
        apartada: None,
        situacion,
    }
}

fn todas() -> Vec<EstadoPieza> {
    [
        (Pieza::Amule, "3.2.0"),
        (Pieza::Clamav, "1.5.5"),
        (Pieza::SieteZip, "26.06"),
        (Pieza::Mpv, "0.42.0"),
        (Pieza::YtDlp, "2026.12.12"),
        (Pieza::Deno, "2.9.10"),
        (Pieza::Ffmpeg, "9.1"),
        (Pieza::Splash, "1.9.2"),
        (Pieza::Qwen4, "2026.12.16"),
        (Pieza::Dflash2, "2026.12.16"),
        (Pieza::Llama, "b13721"),
    ]
    .map(|(p, v)| pieza(p, v, Situacion::AlDia))
    .into()
}

fn abrir(s: &mut State, estados: Vec<EstadoPieza>) {
    super::ajustes(s);
    s.selectores.pedido = Some(Apartado::Piezas);
    // Es lo último de la página: buscándolo se ve entero.
    s.selectores.filtro = rune::TextEdit::new("usa por dentro");
    s.piezas = crate::piezas::Piezas {
        estados,
        mirado: 1_798_281_000,
        ..Default::default()
    };
}

/// Lo normal: todo al día, y de una se puede volver atrás.
pub(super) fn al_dia(s: &mut State) {
    let mut estados = todas();
    estados[5].anterior = Some("2.9.9".to_owned());
    abrir(s, estados);
}

/// Cada cosa que puede pasar, con las frases más largas.
pub(super) fn con_problemas(s: &mut State) {
    let mut estados = todas();
    estados[0].situacion =
        Situacion::Esperando(t!("esperando a que se deje de usar la de ahora").to_owned());
    estados[1].situacion =
        Situacion::Averiada(t!("sus archivos han cambiado o ya no están").to_owned());
    estados[2].situacion = Situacion::Preparando;
    estados[3].apartada = Some("0.43.0".to_owned());
    estados[4].situacion = Situacion::HayNueva("2026.12.26".to_owned());
    estados[5].anterior = Some("2.9.9".to_owned());
    abrir(s, estados);
    s.piezas.sin_lista = Some(42);
}

/// Con la búsqueda privada, ClamAV no quiere a quien llega por Tor: lo dice su fila.
pub(super) fn lista_sin_tor(s: &mut State) {
    abrir(s, todas());
    s.selectores.filtro = rune::TextEdit::new("virus");
    s.preferencias.privada = true;
    s.tor = undaload_sources::EstadoTor::Lista;
    s.lista_sin_tor = true;
}

/// Recién abierta, aún no se ha mirado nada.
pub(super) fn sin_mirar(s: &mut State) {
    abrir(s, Vec::new());
    s.piezas.mirado = 0;
}
