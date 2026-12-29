//! Apunta en el diario cada vez que la ventana hace esperar: cuánto, por qué y en qué sección. No sale ningún nombre ni
//! título, y no gasta mientras no se toca nada.
//!
//! Son tres esperas. La ventana parada la vigila Rune, que duerme entre tanto. Una pulsación que tarda en atenderse, o una
//! sección que tarda en verse, pueden pasar sin que nada esté parado: Rune las guarda hasta el siguiente fotograma, y ese
//! puede no llegar.
//!
//! Al abrir la app se es más exigente: el primer medio minuto con la ventana a la vista se mide cada vuelta y cada
//! fotograma, y se apunta desde mucho antes. Después eso se apaga y no queda nada midiendo.

use std::cell::Cell;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use rune::{
    App, Diagnostic, DiagnosticCode, FrameGate, FrameStage, FrameStageEvent, PresentedOutcome,
    StageBoundary, Tx, WindowPointerEvent, WindowPointerKind,
};
use undaload_sistema::diario;

use crate::state::{Pantalla, State};

/// Lo que se apunta. De un mismo tropiezo pueden salir las tres, y cada una dice algo distinto.
#[derive(Clone, Copy)]
enum Clase {
    Parada,
    SinAtender,
    SinVerse,
}

/// Desde cuánto se apunta.
const TOPE: Duration = Duration::from_millis(250);
/// Con el Mac ahogado se pararía a cada rato: una vez por minuto de cada clase basta para saberlo.
const CADA: Duration = Duration::from_secs(60);
/// Desde cuánto se apunta al abrir la app, que es cuando más cosas hace y más se nota.
const TOPE_AL_ABRIR: Duration = Duration::from_millis(50);
/// Lo que dura eso desde que la ventana está a la vista.
const AL_ABRIR: Duration = Duration::from_secs(30);
/// Los apuntes que caben en ese rato: con el Mac ahogado serían todos los fotogramas.
const APUNTES_AL_ABRIR: u8 = 24;

/// En qué sección se está, por su puesto en [`Pantalla::TODAS`].
static SECCION: AtomicU8 = AtomicU8::new(0);
/// Qué está haciendo al ponerse al día. Nada fuera de eso.
static PASO: Mutex<&str> = Mutex::new("");
/// Cómo estaba al pararse.
static AL_PARARSE: Mutex<Parada> = Mutex::new(Parada {
    seccion: 0,
    paso: "",
    lecturas: 0,
});
/// Deja pasar las etapas de cada fotograma mientras se acaba de abrir.
static ETAPAS: LazyLock<FrameGate> = LazyLock::new(|| FrameGate::new(false));
/// El último apunte de cada clase.
static ULTIMAS: Mutex<[Option<Instant>; 3]> = Mutex::new([None; 3]);

thread_local! {
    /// Cuándo se dio la última pulsación y cuándo se atendió. Nada en las pruebas y en el visor, que no vigilan.
    static PULSACION: Cell<Option<(Instant, Instant)>> = const { Cell::new(None) };
    /// Cuándo se ha cambiado de sección, mientras no se sabe si ya se ve.
    static CAMBIO: Cell<Option<Instant>> = const { Cell::new(None) };
    static VIGILA: Cell<bool> = const { Cell::new(false) };
    /// Desde cuándo está la ventana a la vista por primera vez.
    static A_LA_VISTA: Cell<Option<Instant>> = const { Cell::new(None) };
    /// Los apuntes que se han hecho al abrir.
    static APUNTADOS: Cell<u8> = const { Cell::new(0) };
    /// Lo que va tardando la vuelta de ahora, si se acaba de abrir.
    static CUENTA: Cell<Option<Cuenta>> = const { Cell::new(None) };
}

struct Parada {
    seccion: u8,
    paso: &'static str,
    /// Cuántas veces había esperado ya la app a traer memoria del disco.
    lecturas: u64,
}

/// Una vuelta, por pasos.
#[derive(Clone, Copy)]
struct Cuenta {
    empieza: Instant,
    paso: (&'static str, Instant),
    mayor: (&'static str, Duration),
}

impl Cuenta {
    fn nueva(ahora: Instant) -> Self {
        Self {
            empieza: ahora,
            paso: ("", ahora),
            mayor: ("", Duration::ZERO),
        }
    }

    fn sigue(&mut self, paso: &'static str, ahora: Instant) {
        let lleva = ahora.saturating_duration_since(self.paso.1);
        if lleva > self.mayor.1 {
            self.mayor = (self.paso.0, lleva);
        }
        self.paso = (paso, ahora);
    }
}

/// Un fotograma, por etapas. Unas van dentro de otras: de cada una cuenta solo lo suyo.
#[derive(Default)]
struct Fotograma {
    abiertas: Vec<(FrameStage, Instant, Duration)>,
    /// Lo que lleva cada una: el texto se mide a trozos.
    suyo: Vec<(FrameStage, Duration)>,
}

impl Fotograma {
    /// Al acabar el fotograma, cuánto ha tardado y qué ha sido lo más largo.
    fn pasa(
        &mut self,
        etapa: FrameStage,
        borde: StageBoundary,
        ahora: Instant,
    ) -> Option<(Duration, FrameStage, Duration)> {
        if borde == StageBoundary::Begin {
            if etapa == FrameStage::Redraw {
                *self = Self::default();
            }
            self.abiertas.push((etapa, ahora, Duration::ZERO));
            return None;
        }
        // Un final sin principio es de lo que ya estaba en marcha al empezar a mirar.
        let (_, desde, dentro) = self.abiertas.pop_if(|a| a.0 == etapa)?;
        let todo = ahora.saturating_duration_since(desde);
        let suyo = todo.saturating_sub(dentro);
        match self.suyo.iter_mut().find(|(e, _)| *e == etapa) {
            Some((_, lleva)) => *lleva += suyo,
            None => self.suyo.push((etapa, suyo)),
        }
        if let Some(fuera) = self.abiertas.last_mut() {
            fuera.2 += todo;
        }
        if etapa != FrameStage::Redraw {
            return None;
        }
        let (mayor, cuanto) = *self.suyo.iter().max_by_key(|(_, lleva)| *lleva)?;
        Some((todo, mayor, cuanto))
    }
}

/// Pone a vigilar la ventana de la app.
pub(crate) fn poner(app: App<State>) -> App<State> {
    rune::on_diagnostic(escuchar);
    VIGILA.set(true);
    let mut fotograma = Fotograma::default();
    app.stall_watchdog(TOPE)
        .on_window_pointer(pulsada)
        .on_frame_stage_when(ETAPAS.clone(), move |e: &FrameStageEvent| {
            if let Some((todo, etapa, suyo)) = fotograma.pasa(e.stage(), e.boundary(), e.at())
                && todo >= TOPE_AL_ABRIR
            {
                al_abrir(de_fotograma(
                    todo,
                    SECCION.load(Ordering::Relaxed),
                    etapa,
                    suyo,
                ));
            }
        })
}

/// ¿Se acaba de abrir?
fn recien_abierta(desde: Option<Instant>, ahora: Instant) -> bool {
    desde.is_some_and(|d| ahora.saturating_duration_since(d) < AL_ABRIR)
}

/// Mientras exista, la ventana se está poniendo al día.
pub(crate) struct Vuelta(());

/// Empieza una vuelta de la ventana.
pub(crate) fn vuelta(pantalla: Pantalla, tx: &mut Tx) -> Vuelta {
    latir(pantalla, tx);
    if VIGILA.get() {
        let ahora = Instant::now();
        if A_LA_VISTA.get().is_none() && tx.window_visible() {
            A_LA_VISTA.set(Some(ahora));
        }
        let recien = recien_abierta(A_LA_VISTA.get(), ahora);
        ETAPAS.set_enabled(recien);
        CUENTA.set(recien.then(|| Cuenta::nueva(ahora)));
    }
    Vuelta(())
}

/// Lo que viene ahora en esta vuelta. Va en minúscula y sin nada de la persona: puede acabar en el diario.
pub(crate) fn paso(que: &'static str) {
    *PASO.lock().unwrap_or_else(PoisonError::into_inner) = que;
    if let Some(mut cuenta) = CUENTA.get() {
        cuenta.sigue(que, Instant::now());
        CUENTA.set(Some(cuenta));
    }
}

impl Drop for Vuelta {
    fn drop(&mut self) {
        *PASO.lock().unwrap_or_else(PoisonError::into_inner) = "";
        let Some(mut cuenta) = CUENTA.take() else {
            return;
        };
        let ahora = Instant::now();
        cuenta.sigue("", ahora);
        let todo = ahora.saturating_duration_since(cuenta.empieza);
        if todo >= TOPE_AL_ABRIR {
            al_abrir(de_vuelta(
                todo,
                SECCION.load(Ordering::Relaxed),
                cuenta.mayor,
            ));
        }
    }
}

/// Apunta algo del primer rato, si aún caben.
fn al_abrir(dicho: String) {
    let van = APUNTADOS.get();
    if van < APUNTES_AL_ABRIR {
        APUNTADOS.set(van + 1);
        escribir(dicho);
    }
}

/// Una espera de la persona: desde [`TOPE`] siempre, y al abrir desde bastante antes.
fn espera_de(clase: Clase, espera: Duration, decir: fn(Duration, u8) -> String) {
    let seccion = SECCION.load(Ordering::Relaxed);
    if espera >= TOPE {
        apuntar(clase, decir(espera, seccion));
    } else if espera >= TOPE_AL_ABRIR && recien_abierta(A_LA_VISTA.get(), Instant::now()) {
        al_abrir(format!("al abrir, {}", decir(espera, seccion)));
    }
}

/// Rune acaba de atender algo del puntero.
fn pulsada(p: &WindowPointerEvent) {
    if !matches!(p.kind(), WindowPointerKind::Down | WindowPointerKind::Up) {
        return;
    }
    let Some(dada) = p.input_time() else { return };
    PULSACION.set(Some((dada, p.at())));
    let espera = p.at().saturating_duration_since(dada);
    espera_de(Clase::SinAtender, espera, de_atender);
}

/// Se cambia de sección.
pub(crate) fn cambia(pantalla: Pantalla) {
    en(pantalla);
    if VIGILA.get() {
        CAMBIO.set(Some(Instant::now()));
    }
}

/// Desde cuándo espera la persona: desde la pulsación que ha cambiado de sección o, si no ha sido ninguna, desde el cambio.
/// Una pulsación consta cuando se ha acabado de atender, así que la suya acaba después.
fn desde(pulsacion: Option<(Instant, Instant)>, cambio: Instant) -> Instant {
    match pulsacion {
        Some((dada, atendida)) if dada <= cambio && cambio <= atendida => dada,
        _ => cambio,
    }
}

/// En cada vuelta de la ventana. Solo hace algo más que apuntar la sección si se acaba de cambiar a ella.
fn latir(pantalla: Pantalla, tx: &mut Tx) {
    en(pantalla);
    let Some(cambio) = CAMBIO.take() else { return };
    let desde = desde(PULSACION.get(), cambio);
    tx.after_presented(move |_: &mut State, como, _| {
        let vista = match como {
            PresentedOutcome::Presented(cuando) => cuando.unwrap_or_else(Instant::now),
            // Se ha tapado o cerrado antes: nadie la esperaba.
            PresentedOutcome::Discarded => return,
        };
        let espera = vista.saturating_duration_since(desde);
        espera_de(Clase::SinVerse, espera, de_verse);
    });
}

/// La persona está en esa sección.
fn en(pantalla: Pantalla) {
    SECCION.store(puesto(pantalla), Ordering::Relaxed);
}

fn puesto(pantalla: Pantalla) -> u8 {
    let puesto = Pantalla::TODAS.iter().position(|p| *p == pantalla);
    puesto.and_then(|n| u8::try_from(n).ok()).unwrap_or(0)
}

/// Llega desde el hilo que vigila, no desde el parado.
fn escuchar(d: &Diagnostic) {
    let mut parada = AL_PARARSE.lock().unwrap_or_else(PoisonError::into_inner);
    match d.code() {
        DiagnosticCode::UiStalled => {
            *parada = Parada {
                seccion: SECCION.load(Ordering::Relaxed),
                paso: *PASO.lock().unwrap_or_else(PoisonError::into_inner),
                lecturas: lecturas_del_disco(),
            };
        }
        DiagnosticCode::UiResumed => {
            let traidas = lecturas_del_disco().saturating_sub(parada.lecturas);
            apuntar(
                Clase::Parada,
                frase(d.message(), parada.seccion, parada.paso, traidas),
            );
        }
        _ => {}
    }
}

/// Ni la ventana ni quien la vigila esperan al disco: se escribe en otro hilo.
fn apuntar(clase: Clase, dicho: String) {
    let ahora = Instant::now();
    if toca(
        &mut ULTIMAS.lock().unwrap_or_else(PoisonError::into_inner)[clase as usize],
        ahora,
    ) {
        escribir(dicho);
    }
}

fn escribir(dicho: String) {
    let hilo = std::thread::Builder::new().name("vigilante".to_owned());
    let _ = hilo.spawn(move || diario::anotar("ventana", dicho));
}

fn de_vuelta(todo: Duration, seccion: u8, mayor: (&str, Duration)) -> String {
    let (todo, seccion, suyo) = (todo.as_millis(), nombre(seccion), mayor.1.as_millis());
    let paso = if mayor.0.is_empty() {
        "algo sin nombre"
    } else {
        mayor.0
    };
    format!("al abrir, {todo} ms para ponerse al día en {seccion}: lo más largo, {paso}, {suyo} ms")
}

fn de_fotograma(todo: Duration, seccion: u8, etapa: FrameStage, suyo: Duration) -> String {
    let (todo, seccion, suyo) = (todo.as_millis(), nombre(seccion), suyo.as_millis());
    let haciendo = match etapa {
        FrameStage::Poll => "ponerse al día",
        FrameStage::Input => "atender una orden",
        FrameStage::View => "montar la pantalla",
        FrameStage::Commit | FrameStage::Apply | FrameStage::Motion => "colocar lo montado",
        FrameStage::Layout => "medir cajas",
        FrameStage::Text
        | FrameStage::TextWarm
        | FrameStage::SystemFontFallback
        | FrameStage::GlyphAtlas => "dar forma a los textos",
        FrameStage::Paint | FrameStage::Damage | FrameStage::Occlude | FrameStage::Layers => {
            "preparar el dibujo"
        }
        FrameStage::Upload | FrameStage::Encode | FrameStage::Submit => "pasarlo a la gráfica",
        FrameStage::Acquire | FrameStage::Present | FrameStage::DisplayLink => {
            "esperar a macOS o a la gráfica"
        }
        FrameStage::A11y => "contárselo a otras apps",
        _ => "lo demás",
    };
    format!("al abrir, un fotograma de {todo} ms en {seccion}: lo más largo, {haciendo}, {suyo} ms")
}

fn de_atender(espera: Duration, seccion: u8) -> String {
    let (ms, seccion) = (espera.as_millis(), nombre(seccion));
    format!("una pulsación en {seccion} ha esperado {ms} ms a que se atendiera")
}

fn de_verse(espera: Duration, seccion: u8) -> String {
    let (ms, seccion) = (espera.as_millis(), nombre(seccion));
    format!("{seccion} ha tardado {ms} ms en verse desde que se pidió")
}

/// ¿Ha pasado ya un rato desde el último apunte?
fn toca(ultima: &mut Option<Instant>, ahora: Instant) -> bool {
    let toca = ultima.is_none_or(|u| ahora.saturating_duration_since(u) >= CADA);
    if toca {
        *ultima = Some(ahora);
    }
    toca
}

fn nombre(seccion: u8) -> &'static str {
    match Pantalla::TODAS.get(usize::from(seccion)) {
        Some(Pantalla::Buscar) | None => "Buscar",
        Some(Pantalla::Asistente) => "Asistente",
        Some(Pantalla::Descargas) => "Descargas",
        Some(Pantalla::Biblioteca) => "Biblioteca",
        Some(Pantalla::Compartir) => "Compartir",
        Some(Pantalla::Fuentes) => "Fuentes",
        Some(Pantalla::Ajustes) => "Ajustes",
    }
}

fn frase(mensaje: &str, seccion: u8, paso: &str, traidas: u64) -> String {
    let seccion = nombre(seccion);
    let (cuanto, fase) = leer(mensaje);
    let cuanto = cuanto.map_or_else(|| "un rato".to_owned(), |ms| format!("{ms} ms"));
    let haciendo = match fase {
        "view" => "al montar la pantalla",
        "layout" => "al medir textos y cajas",
        "paint" => "al preparar el dibujo",
        "present" => "al entregar el dibujo a macOS",
        "poll" => "al ponerse al día",
        "handler" => "al atender una orden",
        "update" => "al aplicar un cambio",
        "turn" => "esperando a macOS o a la gráfica",
        _ => "sin saber haciendo qué",
    };
    let paso = if fase == "poll" && !paso.is_empty() {
        format!(" ({paso})")
    } else {
        String::new()
    };
    format!(
        "parada {cuanto} en {seccion}, {haciendo}{paso}; {traidas} lecturas de memoria en disco"
    )
}

/// Cuántos milisegundos y en qué fase: «… resumed after 812 ms stall in phase view (window "main")».
fn leer(mensaje: &str) -> (Option<u64>, &str) {
    let tras = |que: &str| {
        let (_, resto) = mensaje.split_once(que)?;
        resto.split(' ').next()
    };
    (
        tras("resumed after ").and_then(|ms| ms.parse().ok()),
        tras("in phase ").unwrap_or_default(),
    )
}

/// Las veces que la app ha tenido que esperar a que macOS le traiga del disco algo de su memoria.
fn lecturas_del_disco() -> u64 {
    // SAFETY: la llamada solo escribe en una estructura propia, a cero y del tipo que pide.
    let uso = unsafe {
        let mut uso: libc::rusage = std::mem::zeroed();
        if libc::getrusage(libc::RUSAGE_SELF, &raw mut uso) != 0 {
            return 0;
        }
        uso
    };
    u64::try_from(uso.ru_majflt).unwrap_or(0)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Tal como lo escribe Rune. Si cambia, se apunta igual, sin el detalle.
    #[test]
    fn dice_cuanto_se_ha_parado_haciendo_que_y_donde() {
        let de_rune =
            "UI thread ThreadId(1) resumed after 812 ms stall in phase view (window \"main\")";
        assert_eq!(leer(de_rune), (Some(812), "view"));
        assert_eq!(
            frase(de_rune, 6, "el Dock", 340),
            "parada 812 ms en Ajustes, al montar la pantalla; 340 lecturas de memoria en disco"
        );
        let sin_ventana = "UI thread ThreadId(1) resumed after 1204 ms stall in phase turn";
        assert_eq!(leer(sin_ventana), (Some(1_204), "turn"));
        let al_dia = "UI thread ThreadId(1) resumed after 304 ms stall in phase poll";
        assert_eq!(
            frase(al_dia, 5, "el Dock", 1),
            "parada 304 ms en Fuentes, al ponerse al día (el Dock); 1 lecturas de memoria en disco"
        );
        assert!(frase(al_dia, 5, "", 1).contains("al ponerse al día;"));
        assert_eq!(
            frase("otra cosa", 0, "", 0),
            "parada un rato en Buscar, sin saber haciendo qué; 0 lecturas de memoria en disco"
        );
    }

    /// El diario tapa lo que parezca un nombre o una clave: el apunte tiene que llegar entero.
    #[test]
    fn el_diario_no_le_quita_nada() {
        for (i, _) in Pantalla::TODAS.iter().enumerate() {
            let dicho = frase(
                "resumed after 99999 ms stall in phase present",
                u8::try_from(i).unwrap(),
                "",
                123_456,
            );
            assert_eq!(diario::limpio(&dicho), dicho);
            for dicho in [
                de_atender(Duration::from_secs(3), u8::try_from(i).unwrap()),
                de_verse(Duration::from_secs(3), u8::try_from(i).unwrap()),
            ] {
                assert_eq!(diario::limpio(&dicho), dicho);
            }
        }
    }

    /// Los pasos se llaman donde se dan: se leen de ahí, para que el de mañana también cuente.
    #[test]
    fn todos_los_pasos_se_pueden_apuntar() {
        let fuentes = include_str!("runtime.rs");
        let mut pasos: Vec<&str> = fuentes
            .split("vigilante::paso(\"")
            .skip(1)
            .filter_map(|resto| resto.split_once('"').map(|(paso, _)| paso))
            .collect();
        let (_, suyos) = fuentes.split_once("fn de_quien(").expect("lo que llega");
        let (suyos, _) = suyos.split_once("\n}\n").expect("acaba");
        pasos.extend(suyos.split('"').skip(1).step_by(2));
        assert!(pasos.len() > 20, "{pasos:?}");
        pasos.extend(crate::runtime::PUESTA.iter().map(|(paso, _)| *paso));
        for paso in pasos {
            let en_poll = "resumed after 300 ms stall in phase poll";
            for dicho in [
                frase(en_poll, 5, paso, 1),
                de_vuelta(TOPE_AL_ABRIR, 5, (paso, TOPE_AL_ABRIR)),
            ] {
                assert_eq!(diario::limpio(&dicho), dicho);
                assert!(dicho.contains(paso), "{dicho}");
            }
        }
    }

    #[test]
    fn de_una_vuelta_se_dice_el_paso_mas_largo() {
        let cero = Instant::now();
        let a_los = |ms| cero + Duration::from_millis(ms);
        let mut c = Cuenta::nueva(cero);
        c.sigue("uno", a_los(1));
        c.sigue("dos", a_los(5));
        c.sigue("tres", a_los(65));
        c.sigue("", a_los(80));
        assert_eq!(c.mayor, ("dos", Duration::from_millis(60)));
        assert_eq!(
            de_vuelta(Duration::from_millis(80), 5, c.mayor),
            "al abrir, 80 ms para ponerse al día en Fuentes: lo más largo, dos, 60 ms"
        );
    }

    /// El texto se mide dentro de la caja, y la caja dentro de todo lo demás: la culpa es de quien ha tardado.
    #[test]
    fn de_un_fotograma_se_dice_la_etapa_que_ha_tardado() {
        use FrameStage::{Layout, Paint, Redraw, Runtime, Text};
        use StageBoundary::{Begin, End};
        let cero = Instant::now();
        let mut f = Fotograma::default();
        // Empezado a medias: lo que se cierra sin haberse abierto no cuenta.
        assert!(f.pasa(Runtime, End, cero).is_none());
        let mut ultimo = None;
        for (etapa, borde, ms) in [
            (Redraw, Begin, 0),
            (Runtime, Begin, 1),
            (Layout, Begin, 2),
            (Text, Begin, 4),
            (Text, End, 29),
            (Paint, Begin, 29),
            (Paint, End, 33),
            (Text, Begin, 33),
            (Text, End, 58),
            (Layout, End, 58),
            (Runtime, End, 59),
            (Redraw, End, 60),
        ] {
            assert!(ultimo.is_none());
            ultimo = f.pasa(etapa, borde, cero + Duration::from_millis(ms));
        }
        let ms = Duration::from_millis;
        assert_eq!(ultimo, Some((ms(60), Text, ms(50))));
        assert_eq!(
            de_fotograma(ms(60), 5, Text, ms(50)),
            "al abrir, un fotograma de 60 ms en Fuentes: lo más largo, dar forma a los textos, 50 ms"
        );
    }

    #[test]
    fn solo_se_es_exigente_el_primer_medio_minuto_a_la_vista() {
        let vista = Instant::now();
        assert!(!recien_abierta(None, vista));
        assert!(recien_abierta(Some(vista), vista + AL_ABRIR / 2));
        assert!(!recien_abierta(Some(vista), vista + AL_ABRIR));
    }

    /// Se cuenta lo que ha esperado la persona, no solo lo que ha tardado la app en ponerse.
    #[test]
    fn el_cambio_de_seccion_se_cuenta_desde_la_pulsacion_que_lo_pide() {
        let dada = Instant::now();
        let atendida = dada + Duration::from_secs(2);
        let cambio = atendida - Duration::from_millis(1);
        assert_eq!(desde(Some((dada, atendida)), cambio), dada);
        // Una de hace rato no lo ha pedido: habrá sido el teclado, o el asistente.
        let luego = atendida + Duration::from_secs(9);
        assert_eq!(desde(Some((dada, atendida)), luego), luego);
        assert_eq!(desde(None, cambio), cambio);
        assert_eq!(
            de_verse(atendida - dada, 6),
            "Ajustes ha tardado 2000 ms en verse desde que se pidió"
        );
        assert_eq!(
            de_atender(atendida - dada, 2),
            "una pulsación en Descargas ha esperado 2000 ms a que se atendiera"
        );
    }

    #[test]
    fn se_apunta_una_vez_por_minuto() {
        let (mut ultima, ahora) = (None, Instant::now());
        assert!(toca(&mut ultima, ahora));
        assert!(!toca(&mut ultima, ahora + CADA / 2));
        assert!(toca(&mut ultima, ahora + CADA));
    }

    #[test]
    fn cada_seccion_se_dice_por_su_nombre() {
        let en = |p| frase("resumed after 300 ms stall in phase poll", puesto(p), "", 0);
        assert!(en(Pantalla::Buscar).contains(" en Buscar,"));
        assert!(en(Pantalla::Descargas).contains(" en Descargas,"));
        assert!(en(Pantalla::Ajustes).contains(" en Ajustes,"));
    }
}
