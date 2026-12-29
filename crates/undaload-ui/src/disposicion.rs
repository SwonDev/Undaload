//! Cómo deja la persona la ventana: dónde está y cuánto mide, la sección, las anchuras y el orden.
//! Se guarda solo, tras un momento quieto, y al cerrar.

use std::path::Path;
use std::time::Duration;
use undaload_engines::fallos::HaFallado as _;

use rune::{CloseResponse, QuitReason, QuitResponse, Tx, WindowPlacement};
use rune_kit::shell::PaneState;
use serde::{Deserialize, Serialize};

use crate::marcha::{self, Fin, Marcha};
use crate::preferencias::Preferencias;
use crate::runtime;
use crate::state::{Dialogo, Orden, Pantalla, State};

/// Tiempo que se espera antes de guardar: arrastrar un borde no escribe en disco a cada punto.
const REPOSO: f64 = 1.0;
/// Entre qué anchuras puede estar la ficha.
pub const DETALLE_MINIMO: f32 = 300.0;
pub const DETALLE_MAXIMO: f32 = 560.0;

/// Marco de la ventana, en píxeles del escritorio.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ventana {
    x: i32,
    y: i32,
    ancho: u32,
    alto: u32,
    escala: f64,
    maximizada: bool,
    completa: bool,
}

impl Ventana {
    /// Lo que dice el sistema ahora. Maximizada o a pantalla completa, se conserva el marco de
    /// antes: es al que hay que volver.
    fn con(antes: Option<Self>, p: &WindowPlacement) -> Self {
        let ((x, y), (ancho, alto)) = p.restore.unwrap_or((p.position, p.content_size));
        let ahora = Self {
            x,
            y,
            ancho,
            alto,
            escala: p.scale,
            maximizada: p.maximized,
            completa: p.full_screen,
        };
        match antes {
            Some(antes) if p.restore.is_none() && (p.maximized || p.full_screen) => Self {
                maximizada: p.maximized,
                completa: p.full_screen,
                ..antes
            },
            _ => ahora,
        }
    }

    /// Para reabrirla allí. Si esa pantalla ya no está, Rune la pone donde una nueva.
    pub fn colocacion(&self) -> WindowPlacement {
        WindowPlacement {
            position: (self.x, self.y),
            content_position: (self.x, self.y),
            content_size: (self.ancho, self.alto),
            scale: self.escala,
            maximized: self.maximizada,
            full_screen: self.completa,
            ..WindowPlacement::default()
        }
    }

    /// La guardada, si la hay y tiene sentido.
    pub fn leer(ruta: &Path) -> Option<Self> {
        let leida: Self = serde_json::from_slice(&std::fs::read(ruta).ok()?).ok()?;
        (leida.ancho > 0 && leida.alto > 0 && leida.escala.is_finite() && leida.escala > 0.0)
            .then_some(leida)
    }

    fn guardar(&self, ruta: &Path) {
        // Perderla solo cambia dónde se abre la próxima vez.
        if let Ok(bytes) = serde_json::to_vec(self) {
            let _ = undaload_engines::guardado::guardar(ruta, &bytes).ha_fallado("ventana");
        }
    }
}

/// El sistema ha movido o redimensionado la ventana.
pub fn al_colocar(s: &mut State, p: WindowPlacement, tx: &mut Tx) -> bool {
    if !p.minimized {
        let ahora = Ventana::con(s.ventana, &p);
        if s.ventana != Some(ahora) {
            s.ventana = Some(ahora);
            s.ventana_nueva = true;
            // Que `poll` la vea aunque nada más haya cambiado.
            tx.request_poll();
        }
    }
    false
}

fn pantalla_de(id: &str) -> Option<Pantalla> {
    Pantalla::TODAS.into_iter().find(|p| p.id() == id)
}

fn orden_de(id: &str) -> Option<Orden> {
    Orden::TODOS.into_iter().find(|o| o.id() == id)
}

/// Deja la app como se dejó.
pub fn restaurar(s: &mut State) {
    let p = &s.preferencias;
    let mut lateral = PaneState::new(crate::preferencias::LATERAL)
        .range(196.0, 300.0)
        .with_width(p.lateral);
    lateral.set_open(!p.lateral_cerrado);
    s.lateral = lateral;
    s.ancho_detalle = p.detalle.clamp(DETALLE_MINIMO, DETALLE_MAXIMO);
    s.orden = orden_de(&p.orden).unwrap_or_default();
    if let Some(pantalla) = pantalla_de(&p.seccion) {
        s.ir_a(pantalla);
    }
}

/// Las preferencias con la disposición de ahora.
fn de_ahora(s: &State) -> Preferencias {
    Preferencias {
        seccion: s.pantalla.id().to_owned(),
        orden: s.orden.id().to_owned(),
        lateral: s.lateral.width(),
        lateral_cerrado: !s.lateral.is_open(),
        detalle: s.ancho_detalle,
        ..s.preferencias.clone()
    }
}

fn hay_cambios(s: &State) -> bool {
    let p = &s.preferencias;
    s.ventana_nueva
        || s.pantalla.id() != p.seccion
        || s.orden.id() != p.orden
        || s.lateral.width() != p.lateral
        || s.lateral.is_open() == p.lateral_cerrado
        || s.ancho_detalle != p.detalle
}

/// En cada vuelta: guarda lo cambiado cuando lleva un momento quieto.
pub(crate) fn recordar(s: &mut State, ahora: f64, tx: &mut Tx) {
    if !hay_cambios(s) {
        s.por_guardar = None;
        return;
    }
    match s.por_guardar {
        Some(cuando) if ahora >= cuando => guardar_ya(s),
        Some(cuando) => tx.wake_after(Duration::from_secs_f64(cuando - ahora)),
        None => {
            s.por_guardar = Some(ahora + REPOSO);
            tx.wake_after(Duration::from_secs_f64(REPOSO));
        }
    }
}

/// Guarda ya lo que haya cambiado.
pub fn guardar_ya(s: &mut State) {
    s.por_guardar = None;
    if !hay_cambios(s) || crate::abriendo::a_medias(s) {
        return;
    }
    let nuevas = de_ahora(s);
    runtime::preferir(s, |p| *p = nuevas);
    if std::mem::take(&mut s.ventana_nueva)
        && let (Some(ventana), Some(ruta)) = (s.ventana, s.entorno.junto_a_ajustes("ventana.json"))
    {
        s.entorno.en_fila(move || ventana.guardar(&ruta));
    }
}

/// La persona cierra la ventana: con algo en marcha sigue en la barra de menús; sin nada, lo que eligiera.
pub fn pedir_cierre(s: &mut State, tx: &mut Tx) -> CloseResponse {
    match marcha::al_cerrar_la_ventana(Marcha::de(s), s.preferencias.al_cerrar) {
        Fin::Salir => {
            tx.quit();
            CloseResponse::Defer
        }
        Fin::ALaBarra | Fin::Preguntar => CloseResponse::Close,
    }
}

/// Alguien pide salir: la persona, con ⌘Q o desde el Dock, o macOS al apagarse, que nunca espera.
pub fn pedir_salida(s: &mut State, motivo: QuitReason, tx: &mut Tx) -> QuitResponse {
    let preguntado = matches!(s.dialogo, Some(Dialogo::Salir))
        || s.cuadros_detras.iter().any(|d| matches!(d, Dialogo::Salir));
    let la_persona = motivo == QuitReason::User;
    match crate::despedida::deja_salir(s) {
        Some(true) => return QuitResponse::Quit,
        // Cortarlo dejaría la mitad en el Mac. A macOS, que se apaga, no se le hace esperar.
        Some(false) if la_persona => return QuitResponse::Defer,
        _ => {}
    }
    // Hay utilidades que cierran las apps que se quedan sin ventanas, y piden salir como si fuera ella. Quien
    // acaba de cerrar la ventana quería justo lo contrario: ni se sale ni se le vuelve a poner delante.
    if la_persona && s.bandeja.recien_sin_ventanas() {
        return QuitResponse::Defer;
    }
    match marcha::al_pedir_salir(
        Marcha::de(s),
        s.preferencias.al_salir,
        la_persona,
        preguntado,
    ) {
        Fin::Salir => QuitResponse::Quit,
        Fin::ALaBarra => {
            tx.close_window();
            QuitResponse::Defer
        }
        Fin::Preguntar => {
            // La ventana puede estar cerrada o minimizada.
            crate::sistema::abrir_ventana();
            s.abrir(Dialogo::Salir);
            QuitResponse::Defer
        }
    }
}

/// A la pregunta de ⌘Q: todo sigue en la barra de menús.
pub fn seguir_en_la_barra(s: &mut State, tx: &mut Tx) {
    s.dialogo = None;
    tx.close_window();
}

/// A la pregunta de ⌘Q: sigue en la barra y se cierra sola en cuanto no quede nada por acabar.
pub fn salir_al_acabar(s: &mut State, tx: &mut Tx) {
    crate::al_acabar::elegir(s, crate::al_acabar::AlAcabar::Salir);
    seguir_en_la_barra(s, tx);
}

/// La ventana se ha cerrado: lo que solo tenía sentido viéndola, se para.
pub fn al_cerrar(s: &mut State, tx: &mut Tx) {
    // El vídeo flotante y el que se ve en la tele no la necesitan.
    let sin_ella = s.flotante.is_some() || s.viendo.as_ref().is_some_and(|v| v.en_la_tele());
    if !sin_ella {
        crate::reproduccion::apartar(s);
    }
    guardar_ya(s);
    // Cerrarla ya contesta a la pregunta: al volver no puede seguir ahí.
    if matches!(s.dialogo, Some(Dialogo::Salir)) {
        s.dialogo = None;
    }
    if !rune::quitting() {
        crate::bandeja::al_cerrar_la_ventana(s, tx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn colocacion(x: i32, ancho: u32) -> WindowPlacement {
        WindowPlacement {
            position: (x, 40),
            content_position: (x, 70),
            content_size: (ancho, 1_400),
            scale: 2.0,
            ..WindowPlacement::default()
        }
    }

    #[test]
    fn a_pantalla_completa_se_conserva_el_marco_al_que_volver() {
        let normal = Ventana::con(None, &colocacion(100, 2_000));
        let mut completa = colocacion(0, 3_456);
        completa.full_screen = true;
        let guardada = Ventana::con(Some(normal), &completa);
        assert!(guardada.completa);
        assert_eq!((guardada.x, guardada.ancho), (100, 2_000));
        let vuelta = guardada.colocacion();
        assert_eq!(vuelta.content_size, (2_000, 1_400));
        assert!(vuelta.full_screen);
    }

    #[test]
    fn una_ventana_guardada_sin_sentido_no_se_usa() {
        let ruta =
            std::env::temp_dir().join(format!("undaload-ventana-{}.json", std::process::id()));
        let buena = Ventana::con(None, &colocacion(-900, 1_800));
        buena.guardar(&ruta);
        assert_eq!(Ventana::leer(&ruta), Some(buena));
        std::fs::write(
            &ruta,
            r#"{"x":0,"y":0,"ancho":0,"alto":0,"escala":0,"maximizada":false,"completa":false}"#,
        )
        .unwrap();
        assert_eq!(Ventana::leer(&ruta), None);
        std::fs::write(&ruta, "{roto").unwrap();
        assert_eq!(Ventana::leer(&ruta), None);
        std::fs::remove_file(ruta).unwrap();
    }

    #[test]
    fn la_disposicion_se_guarda_tras_un_rato_y_vuelve() {
        let mut s = State::default();
        s.ir_a(Pantalla::Fuentes);
        s.orden = Orden::Tamano;
        s.lateral.set_width(280.0);
        s.ancho_detalle = 420.0;
        let mut tx = Tx::default();
        recordar(&mut s, 10.0, &mut tx);
        assert_eq!(s.preferencias.seccion, "", "aún no");
        recordar(&mut s, 11.5, &mut tx);
        assert_eq!(s.preferencias.seccion, "fuentes");

        let mut otra = State {
            preferencias: s.preferencias.clone(),
            ..State::default()
        };
        restaurar(&mut otra);
        assert_eq!(otra.pantalla, Pantalla::Fuentes);
        assert_eq!(otra.orden, Orden::Tamano);
        assert_eq!(otra.lateral.width(), 280.0);
        assert_eq!(otra.ancho_detalle, 420.0);
        assert!(
            !hay_cambios(&otra),
            "recién restaurada no hay nada que guardar"
        );
    }

    #[test]
    fn lo_que_no_se_entiende_vuelve_a_fabrica() {
        let mut s = State {
            preferencias: Preferencias {
                seccion: "otra".into(),
                orden: "raro".into(),
                lateral: 9_000.0,
                detalle: 10.0,
                ..Preferencias::default()
            },
            ..State::default()
        };
        restaurar(&mut s);
        assert_eq!(s.pantalla, Pantalla::Buscar);
        assert_eq!(s.orden, Orden::Mejores);
        assert_eq!(s.lateral.width(), 300.0);
        assert_eq!(s.ancho_detalle, DETALLE_MINIMO);
    }
}
