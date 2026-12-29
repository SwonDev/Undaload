//! Un mando de juego como mando a distancia. macOS lo enlaza en Bluetooth; aquí solo se mira qué se pulsa, y
//! nada más que mientras se ve un vídeo.

use std::time::Duration;

use rune::Tx;
use undaload_reproductor::Tipo;

use super::{
    Fase, alternar_pantalla, alternar_pausa, capitulos, detras, escapar, poner_volumen, saltar,
    salto, siguiente_pista, tele, ver_siguiente,
};
use crate::state::State;

/// Cada cuánto se mira si hay uno.
const BUSCAR: f64 = 2.0;
/// Cada cuánto se mira qué se pulsa, si lo hay.
const MIRAR: Duration = Duration::from_millis(50);
/// En pausa mucho rato nadie lo tiene en la mano: se mira menos.
const DESCUIDO: f64 = 120.0;
/// Lo que se tarda en repetir al dejarlo pulsado, y luego cada cuánto.
const ESPERA: f64 = 0.45;
const RITMO: f64 = 0.16;
/// Lo que hay que inclinar la palanca.
const INCLINADA: f32 = 0.55;

/// Lo que se puede pulsar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Boton {
    A,
    B,
    X,
    Y,
    Arriba,
    Abajo,
    Izquierda,
    Derecha,
    L1,
    R1,
    L2,
    R2,
    Menu,
    Opciones,
}

impl Boton {
    const TODOS: [Self; 14] = [
        Self::A,
        Self::B,
        Self::X,
        Self::Y,
        Self::Arriba,
        Self::Abajo,
        Self::Izquierda,
        Self::Derecha,
        Self::L1,
        Self::R1,
        Self::L2,
        Self::R2,
        Self::Menu,
        Self::Opciones,
    ];

    fn bit(self) -> u16 {
        1 << self as u16
    }

    /// Dejarlo pulsado es pulsarlo muchas veces.
    fn repite(self) -> bool {
        matches!(
            self,
            Self::Arriba | Self::Abajo | Self::Izquierda | Self::Derecha | Self::L2 | Self::R2
        )
    }
}

/// Lo que se sabe de los mandos.
#[derive(Clone, Copy, Debug, Default)]
pub struct Mandos {
    hay: bool,
    buscado: Option<f64>,
    pulsados: u16,
    desde: f64,
    repetido: f64,
    tocado: f64,
}

impl Mandos {
    /// Lo que hay que hacer con lo que está pulsado ahora. A lo nuevo se contesta siempre; lo que sigue pulsado,
    /// solo si es de los que se repiten.
    fn nuevos(&mut self, pulsados: u16, ahora: f64) -> Vec<Boton> {
        let recientes = pulsados & !self.pulsados;
        let cambia = pulsados != self.pulsados;
        self.pulsados = pulsados;
        if cambia {
            self.desde = ahora;
            self.repetido = ahora;
        }
        if pulsados != 0 {
            self.tocado = ahora;
        }
        let toca = pulsados != 0 && ahora - self.desde >= ESPERA && ahora - self.repetido >= RITMO;
        if toca {
            self.repetido = ahora;
        }
        Boton::TODOS
            .into_iter()
            .filter(|b| recientes & b.bit() != 0 || toca && b.repite() && pulsados & b.bit() != 0)
            .collect()
    }
}

/// Mira el mando, si hay un vídeo a la vista. Dice si ha hecho algo.
pub(super) fn latir(s: &mut State, ahora: f64, tx: &mut Tx) -> bool {
    let viendose = s
        .viendo
        .as_ref()
        .is_some_and(|v| !v.de_audio && v.fase == Fase::Abierto);
    // Las pruebas no miran lo que haya enchufado.
    if !viendose || s.entorno.mudo {
        s.cine.mando = Mandos::default();
        return false;
    }
    let m = &mut s.cine.mando;
    if m.buscado.is_none_or(|b| ahora - b >= BUSCAR) {
        if m.buscado.is_none() {
            m.tocado = ahora;
        }
        m.buscado = Some(ahora);
        m.hay = sistema::hay();
    }
    if !m.hay {
        return false;
    }
    let pulsados = sistema::pulsados();
    let nuevos = m.nuevos(pulsados, ahora);
    let en_pausa = s.viendo.as_ref().is_some_and(|v| v.pausa);
    let cuanto = if en_pausa && ahora - m.tocado > DESCUIDO {
        MIRAR * 10
    } else {
        MIRAR
    };
    crate::reloj::Reloj::Mando.en(tx, cuanto);
    let algo = !nuevos.is_empty();
    for b in nuevos {
        hacer(s, b, tx);
    }
    algo
}

/// Lo que hace cada botón: lo mismo que su tecla.
pub(crate) fn hacer(s: &mut State, b: Boton, tx: &mut Tx) {
    s.cine.tocado();
    if let Some(v) = &s.viendo {
        v.movido.set(true);
    }
    let volumen = f64::from(tele::sonido(s).map_or(0.0, |(v, _)| v));
    match b {
        // Con una pregunta delante, es decir que sí o que no.
        Boton::A if s.cine.detras.paso() != detras::Paso::Quieto => detras::sigo_aqui(s),
        Boton::B if s.cine.detras.paso() != detras::Paso::Quieto => detras::quedarse(s),
        Boton::A => alternar_pausa(s),
        Boton::B => escapar(s, tx),
        Boton::X => siguiente_pista(s, Tipo::Subtitulos),
        Boton::Y => siguiente_pista(s, Tipo::Audio),
        Boton::Arriba => poner_volumen(s, (volumen + 5.0).min(volumen.max(100.0)), true),
        Boton::Abajo => poner_volumen(s, volumen - 5.0, true),
        Boton::Izquierda => {
            let n = salto(s);
            saltar(s, -n);
        }
        Boton::Derecha => {
            let n = salto(s);
            saltar(s, n);
        }
        Boton::L1 => capitulos::saltar(s, -1),
        Boton::R1 => capitulos::saltar(s, 1),
        Boton::L2 => saltar(s, -super::mandos::SALTO_LARGO),
        Boton::R2 => saltar(s, super::mandos::SALTO_LARGO),
        Boton::Menu => alternar_pantalla(s, tx),
        Boton::Opciones => ver_siguiente(s),
    }
}

/// Lo que se le pregunta a macOS.
mod sistema {
    use std::ffi::{c_char, c_int, c_void};
    use std::sync::OnceLock;

    use rune_objc::{AnyObject, class, msg_send};

    use super::{Boton, INCLINADA};

    const MARCO: &std::ffi::CStr =
        c"/System/Library/Frameworks/GameController.framework/GameController";
    const RTLD_LAZY: c_int = 1;

    unsafe extern "C" {
        fn dlopen(ruta: *const c_char, modo: c_int) -> *mut c_void;
    }

    /// Se carga la primera vez que hace falta: quien no ve vídeos no lo necesita.
    fn cargado() -> bool {
        static CARGADO: OnceLock<bool> = OnceLock::new();
        // SAFETY: es un marco de macOS, con su ruta terminada en cero, y no se descarga nunca.
        *CARGADO.get_or_init(|| !unsafe { dlopen(MARCO.as_ptr(), RTLD_LAZY) }.is_null())
    }

    /// Hace algo con cada mando enlazado que tenga los botones de siempre.
    fn cada_uno(mut hacer: impl FnMut(*mut AnyObject)) {
        if !cargado() {
            return;
        }
        // SAFETY: el marco está cargado; son métodos de clase y propiedades que se leen en el hilo principal,
        // que es el de la interfaz, y nada de lo prestado se guarda.
        unsafe {
            let todos: *mut AnyObject = msg_send![class!(GCController), controllers];
            if todos.is_null() {
                return;
            }
            let cuantos: usize = msg_send![todos, count];
            for i in 0..cuantos.min(4) {
                let uno: *mut AnyObject = msg_send![todos, objectAtIndex: i];
                let botones: *mut AnyObject = msg_send![uno, extendedGamepad];
                if !botones.is_null() {
                    hacer(botones);
                }
            }
        }
    }

    pub(super) fn hay() -> bool {
        let mut hay = false;
        cada_uno(|_| hay = true);
        hay
    }

    pub(super) fn pulsados() -> u16 {
        let mut todos = 0;
        cada_uno(|g| {
            // SAFETY: `g` es un `GCExtendedGamepad` vivo mientras dura la vuelta; todo son propiedades suyas.
            // Las opcionales pueden ser nulas, y mandarle algo a nada en Objective-C da cero.
            unsafe {
                let mut si = |b: Boton, boton: *mut AnyObject| {
                    if !boton.is_null() {
                        let puesto: bool = msg_send![boton, isPressed];
                        if puesto {
                            todos |= b.bit();
                        }
                    }
                };
                si(Boton::A, msg_send![g, buttonA]);
                si(Boton::B, msg_send![g, buttonB]);
                si(Boton::X, msg_send![g, buttonX]);
                si(Boton::Y, msg_send![g, buttonY]);
                si(Boton::L1, msg_send![g, leftShoulder]);
                si(Boton::R1, msg_send![g, rightShoulder]);
                si(Boton::L2, msg_send![g, leftTrigger]);
                si(Boton::R2, msg_send![g, rightTrigger]);
                si(Boton::Menu, msg_send![g, buttonMenu]);
                si(Boton::Opciones, msg_send![g, buttonOptions]);
                let cruz: *mut AnyObject = msg_send![g, dpad];
                si(Boton::Arriba, msg_send![cruz, up]);
                si(Boton::Abajo, msg_send![cruz, down]);
                si(Boton::Izquierda, msg_send![cruz, left]);
                si(Boton::Derecha, msg_send![cruz, right]);
                let palanca: *mut AnyObject = msg_send![g, leftThumbstick];
                let eje: *mut AnyObject = msg_send![palanca, xAxis];
                let x: f32 = msg_send![eje, value];
                if x <= -INCLINADA {
                    todos |= Boton::Izquierda.bit();
                } else if x >= INCLINADA {
                    todos |= Boton::Derecha.bit();
                }
            }
        });
        todos
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn macos_contesta_aunque_no_haya_ninguno() {
            assert!(super::cargado());
            // Con ninguno o con el que haya, no se cae.
            let _ = (super::hay(), super::pulsados());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use undaload_reproductor::Orden;

    use super::*;
    use crate::reproduccion::Viendo;

    #[test]
    fn dejarlo_pulsado_repite_solo_lo_que_se_repite() {
        let mut m = Mandos::default();
        let (a, derecha) = (Boton::A.bit(), Boton::Derecha.bit());
        assert_eq!(m.nuevos(a, 1.0), [Boton::A]);
        assert_eq!(m.nuevos(a, 3.0), [], "la pausa no se repite");
        assert_eq!(m.nuevos(0, 3.1), []);
        assert_eq!(m.nuevos(derecha, 4.0), [Boton::Derecha]);
        assert_eq!(m.nuevos(derecha, 4.2), []);
        let veces = (0..20)
            .map(|i| m.nuevos(derecha, 4.45 + f64::from(i) * 0.05).len())
            .sum::<usize>();
        assert!((5..=7).contains(&veces), "{veces} en un segundo");
        // Pulsar otro mientras tanto vale por él.
        assert_eq!(m.nuevos(derecha | a, 5.6), [Boton::A]);
    }

    #[test]
    fn cada_boton_hace_lo_de_su_tecla() {
        let mut s = State::default();
        let mut v = Viendo::nuevo(7, "aa", 0, Path::new("Sintel.mkv"));
        v.mostrar(100.0, 900.0, 0.5);
        let ordenes = v.de_prueba();
        s.viendo = Some(v);
        let mut tx = Tx::default();
        hacer(&mut s, Boton::R2, &mut tx);
        assert_eq!(
            ordenes.borrow().last(),
            Some(&Orden::Ir {
                segundo: 130.0,
                exacto: true
            })
        );
        hacer(&mut s, Boton::A, &mut tx);
        assert_eq!(ordenes.borrow().last(), Some(&Orden::Pausa(true)));
        hacer(&mut s, Boton::B, &mut tx);
        assert!(s.viendo.is_none());
    }
}
