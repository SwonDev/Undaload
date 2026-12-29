//! El vídeo en su ventana pequeña, encima de lo demás, mientras la de la app sigue libre.
//!
//! Es una segunda ventana de Rune sobre el mismo estado: el reproductor no se entera del cambio,
//! solo de a quién despertar cuando hay imagen. Que exista depende de [`State::flotante`];
//! [`cuadrar`] la cierra si deja de haber qué ver, venga de donde venga.

use std::cell::Cell;
use std::sync::Arc;
use std::time::Duration;

use rune::compose::StatelessCompositor;
use rune::{
    ColorScheme, Key, KeyEvent, SharedWindowSpec, Spring, Tx, Waker, WindowHandle, WindowOptions,
    WindowPlacement,
};
use serde::{Deserialize, Serialize};

use super::{Fase, SIN_TOCAR, Viendo, ajustar_tamano, cerrar, seguir, tecla_comun};
use crate::errores::Sujeto;
use crate::runtime::preferir;
use crate::state::{State, Tono};

/// Lado del cuadrado que ocupa lo mismo: 360 × 203 puntos en panorámico.
pub const LADO: f32 = 270.0;
/// Menos no deja sitio a los botones.
pub(crate) const MINIMO: (f32, f32) = (200.0, 112.0);
/// Hueco que queda con los bordes de la pantalla.
const MARGEN: f32 = 20.0;
/// Desde cuánto tira una esquina.
const IMAN: f32 = 72.0;
/// Lo que tiene que llevar quieta para que se recoloque.
const QUIETA: f64 = 0.15;
/// Radio de las esquinas de la ventana.
pub const RADIO: f32 = 12.0;
/// Hasta que se sabe la de verdad.
const PANORAMICA: f32 = 16.0 / 9.0;
/// Llega a su sitio con un poco de peso y sin rebotar.
const VUELO: Spring = Spring::new(0.42, 0.0);

/// `[x, y, ancho, alto]` en puntos del escritorio, desde arriba a la izquierda.
pub type Marco = [f32; 4];

/// Esquina de la pantalla en la que se deja.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Esquina {
    ArribaIzquierda,
    ArribaDerecha,
    AbajoIzquierda,
    #[default]
    AbajoDerecha,
}

impl Esquina {
    const TODAS: [Self; 4] = [
        Self::ArribaIzquierda,
        Self::ArribaDerecha,
        Self::AbajoIzquierda,
        Self::AbajoDerecha,
    ];

    /// Dónde queda en ella algo de esa medida.
    pub(crate) fn sitio(self, zona: Marco, [ancho, alto]: [f32; 2]) -> Marco {
        let [x, y, w, h] = zona;
        let (izquierda, derecha) = (x + MARGEN, x + w - ancho - MARGEN);
        let (arriba, abajo) = (y + MARGEN, y + h - alto - MARGEN);
        let (x, y) = match self {
            Self::ArribaIzquierda => (izquierda, arriba),
            Self::ArribaDerecha => (derecha, arriba),
            Self::AbajoIzquierda => (izquierda, abajo),
            Self::AbajoDerecha => (derecha, abajo),
        };
        [x, y, ancho, alto]
    }

    /// Le da otra medida sin mover de su sitio esta esquina de la ventana.
    fn con_medida(self, [x, y, w, h]: Marco, [ancho, alto]: [f32; 2]) -> Marco {
        let derecha = matches!(self, Self::ArribaDerecha | Self::AbajoDerecha);
        let abajo = matches!(self, Self::AbajoIzquierda | Self::AbajoDerecha);
        [
            if derecha { x + w - ancho } else { x },
            if abajo { y + h - alto } else { y },
            ancho,
            alto,
        ]
    }

    /// La que le queda más a mano a `marco`.
    pub(crate) fn de(marco: Marco, zona: Marco) -> Self {
        let centro = |m: Marco| [m[0] + m[2] / 2.0, m[1] + m[3] / 2.0];
        let ([x, y], [cx, cy]) = (centro(marco), centro(zona));
        match (x < cx, y < cy) {
            (true, true) => Self::ArribaIzquierda,
            (false, true) => Self::ArribaDerecha,
            (true, false) => Self::AbajoIzquierda,
            (false, false) => Self::AbajoDerecha,
        }
    }
}

/// La esquina tira de una ventana que se ha dejado cerca. `None` si está lejos o ya está en ella.
pub(crate) fn iman(marco: Marco, zona: Marco) -> Option<Marco> {
    let lejos = |sitio: Marco| (marco[0] - sitio[0]).abs().max((marco[1] - sitio[1]).abs());
    Esquina::TODAS
        .map(|e| e.sitio(zona, [marco[2], marco[3]]))
        .into_iter()
        .find(|sitio| lejos(*sitio) <= IMAN)
        .filter(|sitio| lejos(*sitio) > 0.5)
}

/// Medida que ocupa lo mismo que un cuadrado de `lado` con esa proporción.
fn medida(lado: f32, proporcion: f32) -> [f32; 2] {
    let raiz = proporcion.sqrt();
    let (ancho, alto) = (lado * raiz, lado / raiz);
    let falta = (MINIMO.0 / ancho).max(MINIMO.1 / alto).max(1.0);
    [ancho * falta, alto * falta]
}

/// El hueco que ocupa la imagen dentro de `marco`, centrada.
fn imagen_en([x, y, ancho, alto]: Marco, proporcion: f32) -> Marco {
    let w = ancho.min(alto * proporcion);
    let h = w / proporcion;
    [x + (ancho - w) / 2.0, y + (alto - h) / 2.0, w, h]
}

/// La ventana pequeña.
#[derive(Default)]
pub struct Flotante {
    clave: String,
    /// Falta en las escenas.
    ventana: Option<WindowHandle>,
    /// Con la que está ahora mismo.
    proporcion: f32,
    /// A dónde va nada más abrirse.
    destino: Option<Marco>,
    marco: Option<Marco>,
    zona: Option<Marco>,
    /// Cuándo se mira si hay una esquina cerca.
    revisar: Option<f64>,
    /// El puntero está encima, o se maneja con el teclado.
    encima: bool,
    pub movido: Cell<bool>,
    quieto_desde: f64,
    /// Los controles se ven.
    pub controles: bool,
}

impl std::fmt::Debug for Flotante {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Flotante")
            .field("clave", &self.clave)
            .field("marco", &self.marco)
            .finish_non_exhaustive()
    }
}

impl Flotante {
    /// Con qué se reconoce su ventana: cada una tiene la suya, y la anterior puede estar yéndose.
    pub fn clave(&self) -> &str {
        &self.clave
    }

    fn cerrar_ventana(&self) {
        if let Some(ventana) = &self.ventana {
            ventana.close();
        }
    }
}

impl Viendo {
    /// La de la imagen, o una panorámica mientras no se sabe. Una exagerada no daría una ventana.
    pub(crate) fn proporcion_util(&self) -> f32 {
        self.proporcion
            .map_or(PANORAMICA, |p| (p as f32).clamp(0.4, 3.0))
    }
}

/// Lo que se está viendo en la ventana de la app, y no en la pequeña.
pub fn en_la_ventana(s: &State) -> Option<&Viendo> {
    s.viendo.as_ref().filter(|v| {
        let recogida = s.cine.recogida && !v.es_musica();
        s.flotante.is_none()
            && !recogida
            && !v.en_su_pagina
            && (!v.es_musica() || s.musica.a_la_vista())
    })
}

/// Hay un vídeo que se puede sacar o devolver.
pub fn se_puede_sacar(s: &State) -> bool {
    s.flotante.is_some()
        || s.viendo
            .as_ref()
            .is_some_and(|v| v.fase == Fase::Abierto && v.enviable() && v.tele.is_none())
}

/// Lo saca o lo devuelve.
pub fn alternar(s: &mut State, tx: &mut Tx) {
    if s.flotante.is_some() {
        volver(s);
    } else {
        sacar(s, tx);
    }
}

/// Cómo es la ventana. La abre [`sacar`]; las escenas la usan tal cual.
pub(crate) fn ventana(clave: &str, [x, y, ancho, alto]: Marco) -> SharedWindowSpec<State> {
    // Un panel que no activa la app: pulsar en él no quita el sitio a lo que se esté usando, y es
    // lo único que macOS deja poner sobre la pantalla completa de otra app. Rune lo hace ya de
    // todos los escritorios.
    let opciones = WindowOptions::default()
        .borderless(true)
        .transparent(true)
        .min_size(MINIMO)
        .macos(|m| {
            m.nonactivating_panel(true)
                .level(FLOTA)
                .shadow(true)
                .corner_radius(RADIO)
        });
    SharedWindowSpec::new(
        clave,
        t!("Vídeo flotante"),
        (ancho, alto),
        crate::vista::flotante::ver,
    )
    .options(opciones)
    .logical_position((f64::from(x), f64::from(y)))
    .aspect_ratio((ancho, alto))
    .color_scheme(ColorScheme::Dark)
    .open_inactive()
    .compositor(StatelessCompositor::new(crate::vista::Pintor::default()))
    .poll(latir)
    .on_key_capture(tecla)
    .on_placement(al_colocar)
    .on_close(al_cerrarse)
    .on_open_failed(|s, motivo, tx| {
        undaload_sistema::diario::anotar("vídeo flotante", motivo);
        if es_esta(s, tx) {
            volver(s);
            s.avisar(
                Tono::Mal(Sujeto::LaApp),
                t!("macOS no ha dejado sacar el vídeo a su ventana"),
            );
        }
    })
}

/// `NSFloatingWindowLevel`.
const FLOTA: isize = 3;

/// Saca el vídeo a su ventana, que sale de donde se estaba viendo y va a su esquina.
pub fn sacar(s: &mut State, tx: &mut Tx) {
    if s.flotante.is_some() || !se_puede_sacar(s) {
        return;
    }
    // Quien lo saca ya ha decidido seguir viéndolo.
    seguir(s);
    let clave = format!("flotante-{}", s.entorno.numero());
    let (lado, esquina) = (
        s.preferencias.flotante_lado,
        s.preferencias.flotante_esquina,
    );
    let Some(v) = &mut s.viendo else { return };
    v.lista = None;
    let entera = v.entera.get();
    if entera {
        v.ampliada = false;
        tx.set_full_screen(false);
    }
    let proporcion = v.proporcion_util();
    let [ancho, alto] = medida(lado, proporcion);
    let principal = crate::sistema::marcos_de_la_ventana();
    let destino = principal.map(|(_, zona)| esquina.sitio(zona, [ancho, alto]));
    let desde = match principal {
        Some((contenido, _)) if !entera => imagen_en(contenido, proporcion),
        _ => destino.unwrap_or([MARGEN, MARGEN * 2.0, ancho, alto]),
    };
    let asa = tx.open_shared_window(ventana(&clave, desde));
    s.flotante = Some(Flotante {
        clave,
        ventana: Some(asa),
        proporcion,
        destino,
        controles: true,
        movido: Cell::new(true),
        ..Flotante::default()
    });
    cambiar_de_ventana(s);
}

/// Vuelve a verse en la ventana de la app, por donde va.
pub fn volver(s: &mut State) {
    if s.flotante.is_none() {
        return;
    }
    recoger(s);
    crate::sistema::abrir_ventana();
}

/// Cierra la ventana pequeña, si la hay, y recuerda cómo se dejó.
pub(super) fn recoger(s: &mut State) {
    let Some(f) = s.flotante.take() else { return };
    f.cerrar_ventana();
    recordar(s, &f);
    cambiar_de_ventana(s);
}

fn recordar(s: &mut State, f: &Flotante) {
    let (Some(marco), Some(zona)) = (f.marco, f.zona) else {
        return;
    };
    let (lado, esquina) = ((marco[2] * marco[3]).sqrt(), Esquina::de(marco, zona));
    let p = &s.preferencias;
    if (p.flotante_lado - lado).abs() > 1.0 || p.flotante_esquina != esquina {
        preferir(s, |p| {
            p.flotante_lado = lado;
            p.flotante_esquina = esquina;
        });
    }
}

/// La imagen pasa a la otra ventana: despierta a esa, y el tamaño se mide de nuevo en ella.
fn cambiar_de_ventana(s: &mut State) {
    let despertar = despertador_de_la_imagen(s);
    let Some(v) = &mut s.viendo else { return };
    v.previa = super::previa::Previa::default();
    v.cambia = None;
    v.recolocar = true;
    v.movido.set(true);
    v.controles = true;
    if let (Some(r), Some(despertar)) = (&v.reproductor, despertar) {
        r.despertar_a(despertar);
    }
}

/// A quién se avisa de que hay imagen nueva. Con el vídeo fuera, la ventana de la app no se entera
/// de cada fotograma.
pub(crate) fn despertador_de_la_imagen(s: &State) -> Option<Waker> {
    match &s.flotante {
        Some(f) => {
            let ventana = f.ventana.clone()?;
            Some(Arc::new(move || ventana.wake_app()))
        }
        None => s.entorno.despertador(),
    }
}

/// Sin nada que ver no hay ventana pequeña.
pub(super) fn cuadrar(s: &mut State) {
    if s.viendo.is_none() {
        recoger(s);
    }
}

fn es_esta(s: &State, tx: &Tx) -> bool {
    s.flotante
        .as_ref()
        .is_some_and(|f| tx.window_key() == Some(f.clave()))
}

/// La persona ha cerrado la ventana pequeña: deja de verlo.
fn al_cerrarse(s: &mut State, tx: &mut Tx) {
    // Si la ha cerrado la app, aquí ya no es la suya.
    if es_esta(s, tx) {
        s.bandeja.otra_cerrada();
        recoger(s);
        cerrar(s);
    }
}

/// El puntero entra o sale de ella.
pub fn apuntar_a(s: &mut State, dentro: bool) {
    if let Some(f) = &mut s.flotante {
        f.encima = dentro;
        f.movido.set(dentro);
    }
}

/// La ventana se ha movido o ha cambiado de tamaño.
fn al_colocar(s: &mut State, p: WindowPlacement, tx: &mut Tx) -> bool {
    if es_esta(s, tx)
        && let Some(f) = &mut s.flotante
    {
        (f.marco, f.zona) = crate::sistema::marcos(&p).unzip();
        f.revisar = Some(tx.clock() + QUIETA);
        tx.wake_after(Duration::from_secs_f64(QUIETA));
    }
    false
}

/// Late con la ventana pequeña. Lo que no depende de ella sigue en el latido de la app.
fn latir(s: &mut State, ahora: f64, tx: &mut Tx) -> bool {
    cuadrar(s);
    if !es_esta(s, tx) {
        return false;
    }
    let (Some(f), Some(v)) = (&mut s.flotante, &mut s.viendo) else {
        return false;
    };
    ajustar_tamano(v, ahora, tx);
    let cambia = super::previa::latir(v, ahora, tx);
    let proporcion = v.proporcion_util();
    if let Some(destino) = f.destino.take() {
        tx.motion(VUELO);
        tx.set_window_frame(destino);
    } else if v.proporcion.is_some() && (proporcion - f.proporcion).abs() > 0.01 {
        // Otro capítulo puede ser más ancho: ocupa lo mismo, donde está.
        f.proporcion = proporcion;
        tx.set_window_aspect_ratio(Some((proporcion, 1.0)));
        if let (Some(marco), Some(zona)) = (f.marco, f.zona) {
            let medida = medida((marco[2] * marco[3]).sqrt(), proporcion);
            tx.motion(VUELO);
            tx.set_window_frame(Esquina::de(marco, zona).con_medida(marco, medida));
        }
    }
    if let Some(cuando) = f.revisar {
        if ahora < cuando {
            tx.wake_after(Duration::from_secs_f64(cuando - ahora));
        } else if crate::sistema::con_ventana() && undaload_reproductor::boton_pulsado() {
            // Quieta, pero aún en la mano.
            f.revisar = Some(ahora + QUIETA);
            tx.wake_after(Duration::from_secs_f64(QUIETA));
        } else {
            f.revisar = None;
            if let Some(sitio) = f.marco.zip(f.zona).and_then(|(m, z)| iman(m, z)) {
                tx.motion(VUELO);
                tx.set_window_frame(sitio);
            }
        }
    }

    if f.movido.take() | v.cambia_el_foco(tx) {
        f.quieto_desde = ahora;
    }
    let a_la_mano = f.encima || tx.focus_visible();
    let restan = SIN_TOCAR - (ahora - f.quieto_desde);
    if a_la_mano && restan > 0.0 {
        tx.wake_after(Duration::from_secs_f64(restan + 0.05));
    }
    let visibles = (a_la_mano && restan > 0.0)
        || v.teclado_en_un_control(tx)
        || v.acabado
        || matches!(v.fase, Fase::Fallo(_));
    v.apartar_subtitulos(visibles, s.oceano.quieto.get());
    std::mem::replace(&mut f.controles, visibles) != visibles || cambia
}

/// Teclas con la ventana pequeña delante.
fn tecla(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if super::mandos::de_otros(s, ev) {
        return false;
    }
    if let Some(f) = &mut s.flotante {
        f.encima = true;
        f.movido.set(true);
    }
    let vuelve = match &ev.key {
        Key::Escape => true,
        Key::Text(t) => matches!(t.to_lowercase().as_str(), "p" | "f"),
        _ => false,
    };
    if vuelve {
        volver(s);
        return true;
    }
    tecla_comun(s, ev, tx)
}

/// Un vídeo ya fuera, sin nada detrás: para las escenas.
pub(crate) fn de_muestra(s: &mut State) {
    let proporcion = s
        .viendo
        .as_ref()
        .map_or(PANORAMICA, Viendo::proporcion_util);
    let [ancho, alto] = medida(LADO, proporcion);
    rune::scene_window(ventana("flotante", [40.0, 60.0, ancho, alto]));
    s.flotante = Some(Flotante {
        clave: "flotante".into(),
        proporcion,
        encima: true,
        controles: true,
        movido: Cell::new(true),
        ..Flotante::default()
    });
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use rune::{App, Env, Mods, Runtime};
    use undaload_reproductor::{Orden, Suceso, Tipo};

    use super::*;
    use crate::reproduccion::{Siguiente, abrir, recibir_suceso};
    use crate::state::Verificacion;

    const PANTALLA: Marco = [0.0, 30.0, 1_440.0, 800.0];

    fn viendo() -> Viendo {
        let mut v = Viendo::nuevo(7, "aa", 0, Path::new("Sintel.mkv"));
        v.mostrar(600.0, 3_600.0, 0.5);
        v.pistas = vec![crate::escenas::pista(1, Tipo::Imagen, "", "", true)];
        v
    }

    /// La app sin pantalla, con un vídeo puesto.
    fn app() -> Runtime<State> {
        let mut rt = crate::app_aislada().headless_runtime((1120.0, 740.0), Env::default());
        rt.update(|s, _| {
            s.foco = None;
            s.viendo = Some(viendo());
        });
        rt.frame(0.02);
        rt.frame(0.02);
        rt
    }

    fn pulsar(rt: &mut Runtime<State>, tecla: Key) {
        rt.key(KeyEvent {
            key: tecla,
            mods: Mods::default(),
        });
        rt.frame(0.02);
    }

    fn letra(l: &str) -> Key {
        Key::Text(l.into())
    }

    /// Las ventanas pequeñas abiertas.
    fn fuera(rt: &Runtime<State>) -> Vec<String> {
        rt.shared_window_keys()
            .into_iter()
            .map(str::to_owned)
            .collect()
    }

    fn en_la_pequena<R>(rt: &mut Runtime<State>, f: impl FnOnce(&mut Runtime<State>) -> R) -> R {
        let clave = fuera(rt).pop().expect("hay ventana pequeña");
        let sale = rt.with_window(&clave, |w| {
            w.frame(0.02);
            let sale = f(w);
            w.frame(0.02);
            sale
        });
        rt.frame(0.02);
        sale.expect("sigue abierta")
    }

    #[test]
    fn la_esquina_tira_de_cerca_y_de_lejos_no() {
        let medida = [360.0, 202.5];
        let sitio = Esquina::AbajoDerecha.sitio(PANTALLA, medida);
        assert_eq!(sitio, [1_060.0, 607.5, 360.0, 202.5]);
        assert_eq!(iman(sitio, PANTALLA), None, "ya está");
        let mover = |dx: f32, dy: f32| [sitio[0] + dx, sitio[1] + dy, sitio[2], sitio[3]];
        assert_eq!(iman(mover(-60.0, 12.0), PANTALLA), Some(sitio));
        assert_eq!(iman(mover(-60.0, -90.0), PANTALLA), None);
        assert_eq!(iman([500.0, 300.0, 360.0, 202.5], PANTALLA), None);
        // En una pantalla a la izquierda de la principal también.
        let otra = [-1_920.0, 0.0, 1_920.0, 1_080.0];
        let arriba = Esquina::ArribaIzquierda.sitio(otra, medida);
        assert_eq!(arriba[..2], [-1_900.0, 20.0]);
        assert_eq!(iman([-1_880.0, 60.0, 360.0, 202.5], otra), Some(arriba));
        assert_eq!(Esquina::de(arriba, otra), Esquina::ArribaIzquierda);
    }

    #[test]
    fn cambia_de_forma_sin_cambiar_de_tamano_y_siempre_caben_los_botones() {
        let [ancho, alto] = medida(LADO, PANORAMICA);
        assert!((ancho - 360.0).abs() < 0.1 && (alto - 202.5).abs() < 0.1);
        let [w, h] = medida(LADO, 9.0 / 16.0);
        assert!((w * h - ancho * alto).abs() < 1.0 && h > w);
        for proporcion in [0.4, 1.0, 2.39, 3.0] {
            let [w, h] = medida(20.0, proporcion);
            assert!(w >= MINIMO.0 - 0.1 && h >= MINIMO.1 - 0.1);
            assert!((w / h - proporcion).abs() < 0.01, "sin deformar");
        }
        // Sale justo de donde se veía: sin las bandas negras.
        assert_eq!(
            imagen_en([100.0, 50.0, 1_600.0, 1_000.0], 2.0),
            [100.0, 150.0, 1_600.0, 800.0]
        );
    }

    #[test]
    fn se_saca_y_se_devuelve_las_veces_que_sea_sin_perder_el_punto() {
        let mut rt = app();
        let ordenes = rt
            .state
            .viendo
            .as_mut()
            .expect("abierto")
            .escuchar_ordenes();
        let mut claves = Vec::new();
        for vuelta in 0..5 {
            assert!(rt.find("controles").is_some(), "vuelta {vuelta}");
            pulsar(&mut rt, letra("p"));
            rt.frame(0.02);
            assert_eq!(fuera(&rt).len(), 1, "vuelta {vuelta}");
            claves.extend(fuera(&rt));
            assert!(rt.find("controles").is_none(), "la app queda libre");
            en_la_pequena(&mut rt, |w| {
                assert!(w.find("pausa-flotante").is_some());
                // Una vez con el botón y otra con la tecla.
                if vuelta % 2 == 0 {
                    // Sin el puntero encima no hay botón que pulsar.
                    w.pointer_move(100.0, 60.0);
                    w.frame(0.02);
                    w.frame(0.02);
                    w.click("devolver");
                } else {
                    w.key(KeyEvent {
                        key: Key::Escape,
                        mods: Mods::default(),
                    });
                }
            });
            rt.frame(0.02);
            assert!(fuera(&rt).is_empty() && rt.state.flotante.is_none());
        }
        claves.dedup();
        assert_eq!(claves.len(), 5, "cada ventana tiene su nombre");
        let v = rt.state.viendo.as_ref().expect("se sigue viendo");
        assert_eq!((v.ahora(), v.pausa), (600.0, false));
        let corta =
            |o: &Orden| matches!(o, Orden::Abrir { .. } | Orden::Pausa(_) | Orden::Ir { .. });
        assert!(!ordenes.borrow().iter().any(corta), "nada lo interrumpe");
    }

    #[test]
    fn mientras_esta_fuera_en_la_app_se_escribe_y_se_busca() {
        let mut rt = app();
        pulsar(&mut rt, letra("p"));
        pulsar(&mut rt, letra(" "));
        pulsar(&mut rt, Key::Right);
        let mira = |rt: &Runtime<State>| {
            let v = rt.state.viendo.as_ref().expect("abierto");
            (v.pausa, v.ahora())
        };
        assert_eq!(mira(&rt), (false, 600.0), "sus teclas ya no son del vídeo");
        assert!(rt.find("consulta").is_some());
        en_la_pequena(&mut rt, |w| {
            for tecla in [letra(" "), Key::Right] {
                w.key(KeyEvent {
                    key: tecla,
                    mods: Mods::default(),
                });
                w.frame(0.02);
            }
        });
        assert_eq!(mira(&rt), (true, 610.0), "en la suya sí");
    }

    #[test]
    fn los_botones_salen_con_el_puntero_y_se_van_con_el() {
        let mut rt = app();
        pulsar(&mut rt, letra("p"));
        let visibles = |w: &Runtime<State>| w.state.flotante.as_ref().map(|f| f.controles);
        en_la_pequena(&mut rt, |w| {
            w.frame(0.02);
            assert_eq!(visibles(w), Some(false), "nadie la mira");
            w.pointer_move(100.0, 60.0);
            w.frame(0.02);
            w.frame(0.02);
            assert_eq!(visibles(w), Some(true));
            w.frame(3.0);
            w.frame(0.02);
            assert_eq!(visibles(w), Some(false), "quieto un rato, se apartan");
        });
    }

    #[test]
    fn sin_nada_que_ver_no_queda_ninguna_ventana() {
        type Caso = (&'static str, fn(&mut State));
        let casos: [Caso; 4] = [
            ("se cierra", cerrar),
            ("se quita la descarga", |s| {
                crate::runtime::ordenar(s, crate::runtime::Orden::Quitar, "aa");
            }),
            ("tiene malware", |s| {
                let malo = Verificacion::Hecha(undaload_engines::verificacion::Resumen {
                    aislados: vec!["a.mkv".into()],
                    ..Default::default()
                });
                let evento = crate::runtime::Evento::Verificacion("aa".into(), malo);
                crate::runtime::aplicar(s, evento);
            }),
            ("no se puede incrustar", |s| {
                recibir_suceso(s, 7, Suceso::Muerto)
            }),
        ];
        for (nombre, hacer) in casos {
            let mut rt = app();
            pulsar(&mut rt, letra("p"));
            assert_eq!(fuera(&rt).len(), 1);
            rt.update(|s, _| hacer(s));
            for _ in 0..3 {
                rt.frame(0.02);
            }
            assert!(rt.state.viendo.is_none(), "{nombre}");
            assert!(rt.state.flotante.is_none(), "{nombre}");
            assert!(fuera(&rt).is_empty(), "{nombre}");
        }
    }

    #[test]
    fn cerrarla_es_dejar_de_ver_y_se_apunta_por_donde_iba() {
        let mut rt = app();
        pulsar(&mut rt, letra("p"));
        let clave = fuera(&rt).pop().expect("abierta");
        assert!(rt.request_close_window(&clave));
        rt.frame(0.02);
        assert!(rt.state.viendo.is_none() && rt.state.flotante.is_none());
        assert_eq!(rt.state.por_donde_iba[&("aa".to_owned(), 0)].segundo, 600.0);
    }

    #[test]
    fn el_siguiente_capitulo_sigue_fuera_y_otro_video_se_ve_en_la_app() {
        let archivo = |indice, ruta: &str| undaload_engines::detalle::Archivo {
            indice,
            ruta: ruta.into(),
            tamano: 10,
            bajado: 0,
            elegido: true,
            prioritario: false,
            recuperable: None,
        };
        let mut rt = app();
        rt.update(|s, _| {
            let v = s.viendo.as_mut().expect("abierto");
            v.archivos = vec![archivo(0, "S/S.S01E01.mkv"), archivo(1, "S/S.S01E02.mkv")];
            v.siguiente = Some(Siguiente {
                indice: 1,
                titulo: "S".into(),
                en_otra: None,
                de_la_cola: None,
            });
            v.acabado = true;
        });
        pulsar(&mut rt, letra("p"));
        let antes = fuera(&rt);
        en_la_pequena(&mut rt, |w| w.click("siguiente-flotante"));
        rt.frame(0.02);
        assert_eq!(rt.state.viendo.as_ref().map(|v| v.indice), Some(1));
        assert_eq!(fuera(&rt), antes, "la misma ventana");
        // Pedir desde la app lo que ya se ve fuera solo lo trae.
        rt.update(|s, _| abrir(s, "aa", 1, Path::new("S/S.S01E02.mkv"), vec![]));
        rt.frame(0.02);
        assert!(fuera(&rt).is_empty() && rt.state.viendo.is_some());
        rt.update(|s, _| s.viendo = Some(viendo()));
        rt.frame(0.02);
        pulsar(&mut rt, letra("p"));
        assert_eq!(fuera(&rt).len(), 1);
        rt.update(|s, _| abrir(s, "bb", 0, Path::new("Otro.mkv"), vec![]));
        rt.frame(0.02);
        assert_eq!(rt.state.viendo.as_ref().map(|v| v.id.as_str()), Some("bb"));
        assert!(fuera(&rt).is_empty());
    }

    #[test]
    fn cerrar_la_ventana_de_la_app_no_lo_para() {
        let mut rt = app();
        pulsar(&mut rt, letra("p"));
        rt.update(crate::disposicion::al_cerrar);
        assert!(rt.state.viendo.is_some() && rt.state.flotante.is_some());
        rt.update(|s, _| volver(s));
        rt.update(crate::disposicion::al_cerrar);
        assert!(rt.state.viendo.is_none());
    }

    /// Mientras se abre no se sabe cómo es la imagen: la ventana espera, y luego cambia de forma
    /// donde está.
    #[test]
    fn un_capitulo_con_otra_forma_no_la_lleva_a_otro_sitio() {
        let mut rt = app();
        rt.update(|s, _| s.viendo.as_mut().expect("abierto").proporcion = Some(2.0));
        pulsar(&mut rt, letra("p"));
        en_la_pequena(&mut rt, |w| w.frame(0.02));
        let hueco = |rt: &Runtime<State>| rt.state.viendo.as_ref().map(|v| v.hueco.get());
        let antes = hueco(&rt).expect("abierto");
        assert!(antes[0] > 100.0);
        let marco = [500.0, 300.0, 400.0, 200.0];
        rt.update(|s, _| {
            let f = s.flotante.as_mut().expect("fuera");
            (f.marco, f.zona) = (Some(marco), Some(PANTALLA));
            super::super::abrir_en_su_sitio(s, "aa", 1, Path::new("Dos.mkv"), vec![]);
        });
        let pide = |rt: &mut Runtime<State>| {
            // Sin fotograma antes: se llevaría lo que se quiere ver.
            let clave = fuera(rt).pop().expect("abierta");
            let pedido = rt.with_window(&clave, |w| {
                w.host.window_frame = None;
                w.update(|s, tx| {
                    latir(s, tx.clock(), tx);
                });
                w.host.window_frame.map(|f| (f.origin, f.size))
            });
            pedido.expect("abierta")
        };
        assert_eq!(pide(&mut rt), None, "aún no se sabe");
        assert_eq!(hueco(&rt), Some(antes), "ya se sabe a qué tamaño se pinta");
        rt.update(|s, _| s.viendo.as_mut().expect("abierto").proporcion = Some(1.0));
        let (origen, medida) = pide(&mut rt).expect("cambia de forma");
        let ((x, y), (ancho, alto)) = (origen.expect("sitio"), medida.expect("medida"));
        assert!((ancho - alto).abs() < 0.1 && (ancho * alto - 80_000.0).abs() < 10.0);
        // La esquina de la ventana más cercana al borde, la de arriba a la izquierda, no se mueve.
        assert_eq!((x, y), (500.0, 300.0));
    }

    /// Dejada cerca de una esquina va a ella; moverla la app no la vuelve a mover.
    #[test]
    fn al_soltarla_cerca_de_una_esquina_se_encaja() {
        let mut rt = app();
        pulsar(&mut rt, letra("p"));
        let soltar_en = |rt: &mut Runtime<State>, x: i32, y: i32| {
            en_la_pequena(rt, |w| {
                w.host.window_frame = None;
                w.update(|s, tx| {
                    let p = WindowPlacement {
                        position: (x * 2, y * 2),
                        content_position: (x * 2, y * 2),
                        content_size: (720, 405),
                        scale: 2.0,
                        work_area: Some(((0, 60), (2_880, 1_600))),
                        ..WindowPlacement::default()
                    };
                    al_colocar(s, p, tx);
                    latir(s, tx.clock() + QUIETA / 2.0, tx);
                    assert!(s.flotante.as_ref().is_some_and(|f| f.revisar.is_some()));
                    latir(s, tx.clock() + QUIETA * 1.5, tx);
                });
                w.host.window_frame.and_then(|f| f.origin)
            })
        };
        assert_eq!(soltar_en(&mut rt, 1_020, 580), Some((1_060.0, 607.5)));
        assert_eq!(soltar_en(&mut rt, 500, 300), None, "lejos se queda");
        assert_eq!(soltar_en(&mut rt, 1_060, 607), None, "ya encajada");
    }

    #[test]
    fn se_recuerda_cuanto_ocupa_y_en_que_esquina() {
        let mut s = State {
            viendo: Some(viendo()),
            flotante: Some(Flotante {
                marco: Some([30.0, 60.0, 480.0, 270.0]),
                zona: Some(PANTALLA),
                ..Flotante::default()
            }),
            ..State::default()
        };
        volver(&mut s);
        assert_eq!(s.preferencias.flotante_esquina, Esquina::ArribaIzquierda);
        assert!((s.preferencias.flotante_lado - 360.0).abs() < 0.1);
        let escrito = serde_json::to_string(&s.preferencias).expect("se escribe");
        assert!(escrito.contains(r#""flotante_esquina":"arriba-izquierda""#));
    }

    #[test]
    fn solo_se_saca_lo_que_tiene_imagen() {
        let mut s = State::default();
        assert!(!se_puede_sacar(&s));
        let mut v = viendo();
        v.pistas = vec![crate::escenas::pista(1, Tipo::Audio, "", "", true)];
        s.viendo = Some(v);
        sacar(&mut s, &mut Tx::default());
        assert!(s.flotante.is_none(), "una canción no");
    }

    /// Los controles de la ventana pequeña tienen nombre y se llega a ellos con el tabulador.
    #[test]
    fn se_maneja_sin_raton() {
        let app = App::new(crate::app_spec_aislada());
        let mut rt = app.headless_runtime((1120.0, 740.0), Env::default());
        rt.update(|s, tx| {
            s.viendo = Some(viendo());
            sacar(s, tx);
        });
        rt.frame(0.02);
        en_la_pequena(&mut rt, |w| {
            let mut visitados = Vec::new();
            for _ in 0..4 {
                w.key(KeyEvent {
                    key: Key::Tab,
                    mods: Mods::default(),
                });
                w.frame(0.02);
                let con_foco = w.elements().into_iter().find(|e| e.focused);
                let ruta = con_foco.map(|e| e.path.to_string()).unwrap_or_default();
                visitados.extend(ruta.rsplit('/').next().map(str::to_owned));
            }
            for boton in ["cerrar-flotante", "devolver", "pausa-flotante"] {
                assert!(
                    visitados.iter().any(|v| v == boton),
                    "{boton}: {visitados:?}"
                );
            }
        });
    }
}
