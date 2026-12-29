//! La música en su ventana pequeña, encima de las demás apps: carátula, título, onda y mandos.
//!
//! Es otra ventana de Rune sobre el mismo estado, como el vídeo flotante, y se arrima igual a las esquinas.

use std::time::Duration;

use rune::compose::StatelessCompositor;
use rune::{KeyEvent, SharedWindowSpec, Spring, Tx, WindowHandle, WindowOptions, WindowPlacement};

use crate::errores::Sujeto;
use crate::reproduccion::{Esquina, Marco, encadenar, iman};
use crate::runtime::preferir;
use crate::state::{State, Tono};

/// Lo que mide.
pub const MEDIDA: [f32; 2] = [380.0, 84.0];
/// Radio de sus esquinas.
pub const RADIO: f32 = 16.0;
/// Lo que tiene que llevar quieta para que se arrime.
const QUIETA: f64 = 0.15;
const VUELO: Spring = Spring::new(0.42, 0.0);
/// `NSFloatingWindowLevel`.
const FLOTA: isize = 3;

/// La ventana.
#[derive(Default)]
pub struct Ventanita {
    clave: String,
    /// Falta en las escenas.
    asa: Option<WindowHandle>,
    marco: Option<Marco>,
    zona: Option<Marco>,
    revisar: Option<f64>,
}

impl std::fmt::Debug for Ventanita {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ventanita")
            .field("clave", &self.clave)
            .finish_non_exhaustive()
    }
}

impl Ventanita {
    /// Con qué se reconoce su ventana.
    pub fn clave(&self) -> &str {
        &self.clave
    }
}

/// Una abierta, para las escenas: `--window musica`.
pub(crate) fn de_muestra(s: &mut State) {
    rune::scene_window(ventana("musica", [40.0, 60.0, MEDIDA[0], MEDIDA[1]]));
    s.musica.ventanita = Some(Ventanita {
        clave: "musica".to_owned(),
        ..Ventanita::default()
    });
}

/// Cómo es. La abre [`abrir`]; las escenas la usan tal cual.
pub(crate) fn ventana(clave: &str, [x, y, ancho, alto]: Marco) -> SharedWindowSpec<State> {
    let opciones = WindowOptions::default()
        .borderless(true)
        .transparent(true)
        .resizable(false)
        .macos(|m| {
            m.nonactivating_panel(true)
                .level(FLOTA)
                .shadow(true)
                .corner_radius(RADIO)
        });
    SharedWindowSpec::new(
        clave,
        t!("Música"),
        (ancho, alto),
        crate::vista::musica::ventanita,
    )
    .options(opciones)
    .logical_position((f64::from(x), f64::from(y)))
    .open_inactive()
    .compositor(StatelessCompositor::new(crate::vista::Pintor::default()))
    .poll(latir)
    .on_key_capture(tecla)
    .on_placement(al_colocar)
    .on_close(|s, tx| {
        if es_esta(s, tx) {
            s.musica.ventanita = None;
            s.bandeja.otra_cerrada();
            super::reducir(s);
        }
    })
    .on_open_failed(|s, motivo, tx| {
        undaload_sistema::diario::anotar("ventana de la música", motivo);
        if es_esta(s, tx) {
            super::reducir(s);
            s.avisar(
                Tono::Mal(Sujeto::LaApp),
                t!("macOS no ha dejado abrir la ventana de la música"),
            );
        }
    })
}

pub(super) fn abrir(s: &mut State, tx: &mut Tx) {
    let clave = format!("musica-{}", s.entorno.numero());
    let mide = MEDIDA.map(|n| (n * s.apariencia.suelta()).round());
    let sitio = crate::sistema::marcos_de_la_ventana()
        .map(|(_, zona)| s.preferencias.flotante_esquina.sitio(zona, mide));
    let marco = sitio.unwrap_or([24.0, 48.0, mide[0], mide[1]]);
    let asa = tx.open_shared_window(ventana(&clave, marco));
    s.musica.ventanita = Some(Ventanita {
        clave,
        asa: Some(asa),
        ..Ventanita::default()
    });
}

/// La cierra, si la hay, y recuerda en qué esquina estaba.
pub(super) fn recoger(s: &mut State) {
    let Some(v) = s.musica.ventanita.take() else {
        return;
    };
    if let Some(asa) = &v.asa {
        asa.close();
    }
    if let (Some(marco), Some(zona)) = (v.marco, v.zona) {
        let esquina = Esquina::de(marco, zona);
        if s.preferencias.flotante_esquina != esquina {
            preferir(s, |p| p.flotante_esquina = esquina);
        }
    }
}

/// Sin nada en la cola no hay ventana. Dice si la ha cerrado.
pub(super) fn cuadrar(s: &mut State) -> bool {
    let sobra = s.musica.ventanita.is_some() && !s.musica.hay();
    if sobra {
        super::reducir(s);
    }
    sobra
}

fn es_esta(s: &State, tx: &Tx) -> bool {
    s.musica
        .ventanita
        .as_ref()
        .is_some_and(|v| tx.window_key() == Some(v.clave()))
}

fn al_colocar(s: &mut State, p: WindowPlacement, tx: &mut Tx) -> bool {
    if es_esta(s, tx)
        && let Some(v) = &mut s.musica.ventanita
    {
        (v.marco, v.zona) = crate::sistema::marcos(&p).unzip();
        v.revisar = Some(tx.clock() + QUIETA);
        tx.wake_after(Duration::from_secs_f64(QUIETA));
    }
    false
}

fn latir(s: &mut State, ahora: f64, tx: &mut Tx) -> bool {
    if !es_esta(s, tx) {
        return false;
    }
    let Some(v) = &mut s.musica.ventanita else {
        return false;
    };
    let Some(cuando) = v.revisar else {
        return false;
    };
    if ahora < cuando {
        tx.wake_after(Duration::from_secs_f64(cuando - ahora));
    } else if crate::sistema::con_ventana() && undaload_reproductor::boton_pulsado() {
        v.revisar = Some(ahora + QUIETA);
        tx.wake_after(Duration::from_secs_f64(QUIETA));
    } else {
        v.revisar = None;
        if let Some(sitio) = v.marco.zip(v.zona).and_then(|(m, z)| iman(m, z)) {
            tx.motion(VUELO);
            tx.set_window_frame(sitio);
        }
    }
    false
}

fn tecla(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    use rune::Key;
    if crate::teclas::apagada(s, ev, tx)
        || !es_esta(s, tx)
        || ev.mods.cmd
        || ev.mods.ctrl
        || ev.mods.alt
    {
        return false;
    }
    match &ev.key {
        Key::Escape => super::alternar_ventanita(s, tx),
        Key::Text(t) if t == " " && !tx.focus_visible() => super::alternar(s),
        Key::Text(t) if t.eq_ignore_ascii_case("n") => encadenar::siguiente(s),
        Key::Text(t) if t.eq_ignore_ascii_case("p") => super::alternar_ventanita(s, tx),
        Key::Left => {
            let paso = crate::reproduccion::salto(s);
            crate::reproduccion::saltar(s, -paso);
        }
        Key::Right => {
            let paso = crate::reproduccion::salto(s);
            crate::reproduccion::saltar(s, paso);
        }
        _ => return false,
    }
    true
}
