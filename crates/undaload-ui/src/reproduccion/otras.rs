//! Más vídeos a la vez, cada uno en su ventana.
//!
//! El de la app vive en [`State::viendo`]; los demás, aquí. Para no escribir dos veces lo que se hace con un
//! vídeo, mientras se atiende a uno de estos se le pone en el sitio del de la app y luego se devuelve cada uno
//! al suyo: [`con`]. Lo que es de una sola ventana (la lista de lo que viene después, los paneles, el flotante)
//! no se ofrece en ellas.

use std::cell::Cell;
use std::sync::Arc;
use std::time::Duration;

use rune::compose::StatelessCompositor;
use rune::{ColorScheme, Key, KeyEvent, SharedWindowSpec, Tx, WindowHandle, WindowOptions};
use undaload_reproductor::Orden;

use super::detras::Detras;
use super::{Fase, SIN_TOCAR, Viendo, ajustar_tamano, apuntar, cerrar, mandos, previa};
use crate::errores::Sujeto;
use crate::state::{State, Tono};

/// Más vídeos a la vez no los mueve ningún Mac con holgura.
const TOPE: usize = 6;
/// Lo que mide al abrirse el lado mayor.
const LADO: f32 = 720.0;
pub(crate) const MINIMO: (f32, f32) = (320.0, 200.0);

/// Un vídeo en su propia ventana.
#[derive(Default)]
pub struct Otra {
    clave: String,
    /// Falta hasta que hay con qué abrirla, y en las escenas.
    ventana: Option<WindowHandle>,
    viendo: Option<Viendo>,
    detras: Detras,
    /// Los controles se ven.
    pub controles: bool,
    pub movido: Cell<bool>,
    quieto_desde: f64,
}

impl std::fmt::Debug for Otra {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Otra")
            .field("clave", &self.clave)
            .finish_non_exhaustive()
    }
}

impl Otra {
    /// Con qué se reconoce su ventana.
    pub fn clave(&self) -> &str {
        &self.clave
    }

    pub(super) fn viendo_mut(&mut self) -> Option<&mut Viendo> {
        self.viendo.as_mut()
    }

    /// Lo que se ve en ella.
    pub fn viendo(&self) -> Option<&Viendo> {
        self.viendo.as_ref()
    }
}

/// La de esa ventana.
pub fn de_clave<'a>(s: &'a State, clave: &str) -> Option<&'a Otra> {
    s.cine.otras.iter().find(|o| o.clave == clave)
}

/// La que espera algo pedido con ese número.
pub(super) fn de_quien(s: &State, numero: u64) -> Option<String> {
    let suya = |o: &&Otra| o.viendo.as_ref().is_some_and(|v| v.numero == numero);
    s.cine.otras.iter().find(suya).map(|o| o.clave.clone())
}

/// Hace algo con el vídeo de esa ventana como si fuera el de la app. Si al acabar ya no se ve nada, se cierra.
pub fn con<T>(s: &mut State, clave: &str, hacer: impl FnOnce(&mut State) -> T) -> Option<T> {
    let i = s.cine.otras.iter().position(|o| o.clave == clave)?;
    // Lo que se está haciendo ya es con una de estas.
    if s.cine.en_otra {
        return None;
    }
    let mut suya = std::mem::take(&mut s.cine.otras[i]);
    s.cine.otras[i].clave.clone_from(&suya.clave);
    let flotante = s.flotante.take();
    let dormir = s.musica.dormir.take();
    std::mem::swap(&mut s.viendo, &mut suya.viendo);
    std::mem::swap(&mut s.cine.detras, &mut suya.detras);
    s.cine.en_otra = true;
    let hecho = hacer(s);
    s.cine.en_otra = false;
    std::mem::swap(&mut s.cine.detras, &mut suya.detras);
    std::mem::swap(&mut s.viendo, &mut suya.viendo);
    s.musica.dormir = dormir;
    s.flotante = flotante;
    if let Some(v) = &mut suya.viendo {
        // Detrás solo va lo que está en la misma descarga: lo demás se abriría en la ventana de la app.
        v.siguiente
            .take_if(|x| x.en_otra.is_some() || x.de_la_cola.is_some());
    }
    if let Some(sitio) = s.cine.otras.iter().position(|o| o.clave == suya.clave) {
        if suya.viendo.is_some() {
            s.cine.otras[sitio] = suya;
        } else {
            s.cine.otras.remove(sitio);
            if let Some(ventana) = &suya.ventana {
                ventana.close();
            }
        }
    }
    Some(hecho)
}

/// Hace algo con lo que se ve en la app y con lo de cada una de sus ventanas.
pub(super) fn con_todas(s: &mut State, hacer: impl Fn(&mut State)) {
    hacer(s);
    let claves: Vec<String> = s.cine.otras.iter().map(|o| o.clave.clone()).collect();
    for clave in claves {
        con(s, &clave, &hacer);
    }
}

/// Lo que se está viendo en la app pasa a su propia ventana, y la de la app queda libre.
pub fn sacar(s: &mut State, tx: &mut Tx) {
    if s.cine.en_otra || !se_puede(s) {
        return;
    }
    super::seguir(s);
    super::recoger(s);
    if s.viendo.as_ref().is_some_and(|v| v.entera.get()) {
        tx.set_full_screen(false);
    }
    let Some(v) = s.viendo.take() else { return };
    s.cine.recoger();
    guardar(s, v);
    abrir_las_que_faltan(s, tx);
}

/// Hay un vídeo que se puede llevar a otra ventana.
pub fn se_puede(s: &State) -> bool {
    !s.cine.en_otra
        && s.cine.otras.len() < TOPE
        && s.viendo.as_ref().is_some_and(|v| {
            v.fase == Fase::Abierto && v.enviable() && v.tele.is_none() && v.en_linea.is_none()
        })
}

/// Lo que se abra ahora irá a otra ventana, sin tocar lo que se esté viendo. Dice si cabe.
pub(super) fn cabe(s: &mut State) -> bool {
    if s.cine.otras.len() < TOPE {
        return true;
    }
    s.avisar(
        Tono::Mal(Sujeto::LaApp),
        t!("Ya hay muchos vídeos abiertos: cierra antes alguno"),
    );
    false
}

/// Le hace su sitio. La ventana se abre en el siguiente latido, que es quien puede.
pub(super) fn guardar(s: &mut State, mut v: Viendo) {
    let numero = s.entorno.numero();
    v.lista = None;
    v.previa = previa::Previa::default();
    v.cambia = None;
    v.recolocar = true;
    v.ampliada = false;
    v.siguiente
        .take_if(|x| x.en_otra.is_some() || x.de_la_cola.is_some());
    s.cine.otras.push(Otra {
        clave: format!("otra-{numero}"),
        viendo: Some(v),
        controles: true,
        movido: Cell::new(true),
        ..Otra::default()
    });
}

/// Abre las ventanas de los que aún no la tienen.
pub(super) fn abrir_las_que_faltan(s: &mut State, tx: &mut Tx) {
    for (i, o) in s.cine.otras.iter_mut().enumerate() {
        if o.ventana.is_some() {
            continue;
        }
        let Some(v) = &o.viendo else { continue };
        let asa = tx.open_shared_window(ventana(&o.clave, &v.titulo, v.proporcion_util(), i));
        if let Some(r) = &v.reproductor {
            let suya = asa.clone();
            r.despertar_a(Arc::new(move || suya.wake_app()));
        }
        o.ventana = Some(asa);
    }
}

/// Cómo es la ventana.
pub(crate) fn ventana(
    clave: &str,
    titulo: &str,
    proporcion: f32,
    puesto: usize,
) -> SharedWindowSpec<State> {
    let (ancho, alto) = if proporcion >= 1.0 {
        (LADO, LADO / proporcion)
    } else {
        (LADO * proporcion, LADO)
    };
    // En cascada: dos iguales no se tapan.
    let corre = 60.0 + 32.0 * puesto as f64;
    SharedWindowSpec::new(clave, titulo, (ancho, alto), crate::vista::otra::ver)
        .options(WindowOptions::default().min_size(MINIMO))
        .logical_position((corre, corre + 20.0))
        .color_scheme(ColorScheme::Dark)
        .compositor(StatelessCompositor::new(crate::vista::Pintor::default()))
        .poll(latir)
        .on_key_capture(tecla)
        .on_close(al_cerrarse)
        .on_open_failed(|s, motivo, tx| {
            undaload_sistema::diario::anotar("otra ventana", motivo);
            if let Some(clave) = suya(tx) {
                s.cine.otras.retain(|o| o.clave != clave);
                s.avisar(
                    Tono::Mal(Sujeto::LaApp),
                    t!("macOS no ha dejado abrir otra ventana"),
                );
            }
        })
}

/// La ventana de quien llama.
fn suya(tx: &Tx) -> Option<String> {
    tx.window_key().map(str::to_owned)
}

fn al_cerrarse(s: &mut State, tx: &mut Tx) {
    if let Some(clave) = suya(tx) {
        con(s, &clave, cerrar);
    }
}

/// Las teclas son las de siempre. Escape sale de pantalla completa o cierra la lista; la ventana se cierra con ⌘W.
fn tecla(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(clave) = suya(tx) else { return false };
    if super::mandos::de_otros(s, ev) {
        return false;
    }
    con(s, &clave, |s| {
        if let Some(v) = &s.viendo {
            v.movido.set(true);
        }
        if ev.key == Key::Escape {
            let entera = s.viendo.as_ref().is_some_and(|v| v.entera.get());
            if entera {
                tx.set_full_screen(false);
            }
            return entera;
        }
        mandos::tecla(s, ev, tx)
    })
    .unwrap_or_default()
}

/// Late con su ventana.
fn latir(s: &mut State, ahora: f64, tx: &mut Tx) -> bool {
    let Some(clave) = suya(tx) else { return false };
    let (mut movido, mut con_teclado) = (false, false);
    let cambia = con(s, &clave, |s| {
        let Some(v) = &mut s.viendo else { return false };
        let viendose = v.fase == Fase::Abierto && !v.pausa && !v.acabado;
        v.vela.ajustar_pantalla(viendose);
        ajustar_tamano(v, ahora, tx);
        let mut cambio = previa::latir(v, ahora, tx);
        cambio |= v.latir_letrero(ahora, tx);
        movido = v.movido.take() | v.cambia_el_foco(tx);
        con_teclado = v.teclado_en_un_control(tx);
        if v.toca_apuntar() {
            apuntar(s, false);
        }
        cambio | super::captura::latir(s, tx) | super::tramos::latir(s)
    })
    .unwrap_or_default();
    let Some(o) = s.cine.otras.iter_mut().find(|o| o.clave == clave) else {
        return cambia;
    };
    if o.movido.take() || movido {
        o.quieto_desde = ahora;
    }
    let quieta = o
        .viendo
        .as_ref()
        .is_none_or(|v| v.pausa || v.acabado || v.fase != Fase::Abierto || v.arrastre.is_some());
    let restan = SIN_TOCAR - (ahora - o.quieto_desde);
    if restan > 0.0 {
        tx.wake_after(Duration::from_secs_f64(restan + 0.05));
    }
    let visibles = quieta || restan > 0.0 || con_teclado;
    if let Some(v) = &mut o.viendo {
        v.apartar_subtitulos(visibles, s.oceano.quieto.get());
    }
    std::mem::replace(&mut o.controles, visibles) != visibles || cambia
}

/// Lo mismo a todas: por dónde suena, el desfase.
pub(super) fn a_todas(s: &State, orden: &Orden) {
    for v in s.cine.otras.iter().filter_map(|o| o.viendo.as_ref()) {
        v.ordenar(orden.clone());
    }
}

/// Lo mismo con cada una, como si fuera la de la app.
pub(super) fn en_cada_una(s: &mut State, hacer: fn(&mut State)) {
    let claves: Vec<String> = s.cine.otras.iter().map(|o| o.clave.clone()).collect();
    for clave in claves {
        con(s, &clave, hacer);
    }
}

/// Una descarga ya no está: lo que se viera de ella se cierra.
pub(super) fn soltar(s: &mut State, id: &str) {
    let de_ella = |o: &Otra| o.viendo.as_ref().is_some_and(|v| v.id == id);
    for o in s.cine.otras.iter().filter(|o| de_ella(o)) {
        if let Some(ventana) = &o.ventana {
            ventana.close();
        }
    }
    s.cine.otras.retain(|o| !de_ella(o));
}

/// La app se cierra: por dónde iba cada uno queda apuntado.
pub(super) fn al_salir(s: &mut State) {
    let claves: Vec<String> = s.cine.otras.iter().map(|o| o.clave.clone()).collect();
    for clave in claves {
        con(s, &clave, |s| apuntar(s, true));
    }
}

/// Lo que se ve pasa a su ventana, sin abrirla: para las escenas (`--window otra`).
pub(crate) fn de_muestra(s: &mut State, controles: bool) {
    let Some(v) = s.viendo.take() else { return };
    v.movido.set(controles);
    rune::scene_window(ventana("otra", &v.titulo, v.proporcion_util(), 0));
    guardar(s, v);
    if let Some(o) = s.cine.otras.last_mut() {
        o.clave = "otra".into();
        o.controles = controles;
        o.movido.set(controles);
        o.quieto_desde = if controles { 0.0 } else { -SIN_TOCAR };
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use rune::{Env, Mods};
    use undaload_reproductor::{Suceso, Tipo};

    use super::*;
    use crate::reproduccion::{alternar_pausa, recibir_suceso};

    fn video(numero: u64, titulo: &str) -> Viendo {
        let mut v = Viendo::nuevo(numero, &format!("suyo:/v/{titulo}"), 0, Path::new(titulo));
        v.mostrar(100.0, 900.0, 0.5);
        v.pistas = vec![crate::escenas::pista(1, Tipo::Imagen, "", "", true)];
        v
    }

    #[test]
    fn cada_uno_va_por_su_lado() {
        let mut s = State::default();
        let mut uno = video(7, "Uno.mkv");
        let ordenes_uno = uno.de_prueba();
        s.viendo = Some(uno);
        assert!(se_puede(&s));
        let v = s.viendo.take().expect("abierto");
        guardar(&mut s, v);
        let clave = s.cine.otras[0].clave.clone();
        let mut dos = video(8, "Dos.mkv");
        let ordenes_dos = dos.de_prueba();
        s.viendo = Some(dos);

        con(&mut s, &clave, alternar_pausa);
        assert_eq!(ordenes_uno.borrow().last(), Some(&Orden::Pausa(true)));
        assert!(ordenes_dos.borrow().is_empty(), "el de la app ni se entera");
        // Lo que cuenta su proceso llega a él, y no al que está en la app.
        recibir_suceso(&mut s, 7, Suceso::Tiempo(321.0));
        recibir_suceso(&mut s, 8, Suceso::Tiempo(12.0));
        let segundo = |v: Option<&Viendo>| v.expect("abierto").segundo_de_verdad();
        assert_eq!(segundo(s.cine.otras[0].viendo()), 321.0);
        assert_eq!(segundo(s.viendo.as_ref()), 12.0);

        // Cerrarlo es solo cosa suya.
        con(&mut s, &clave, cerrar);
        assert!(s.cine.otras.is_empty() && s.viendo.is_some());
        assert_eq!(con(&mut s, &clave, |_| ()), None);
    }

    /// De la app a su ventana, con sus botones y sus teclas, y a la vez otro vídeo en la de la app.
    #[test]
    fn se_abre_se_maneja_y_se_cierra_en_su_ventana() {
        let mut rt = crate::app_aislada().headless_runtime((1120.0, 740.0), Env::default());
        rt.update(|s, _| {
            s.foco = None;
            s.viendo = Some(video(7, "Uno.mkv"));
        });
        rt.frame(0.02);
        rt.update(sacar);
        rt.frame(0.02);
        assert!(rt.state.viendo.is_none(), "la app queda libre");
        let abiertas: Vec<String> = rt
            .shared_window_keys()
            .into_iter()
            .map(str::to_owned)
            .collect();
        assert_eq!(abiertas.len(), 1);
        rt.update(|s, _| s.viendo = Some(video(8, "Dos.mkv")));
        rt.frame(0.02);

        let tecla = |t: &str| KeyEvent {
            key: Key::Text(t.into()),
            mods: Mods::default(),
        };
        rt.with_window(&abiertas[0], |w| {
            w.frame(0.02);
            assert!(w.find("barra-otra").is_some() && w.find("tiempo-otra").is_some());
            w.click("pausa-otra");
            w.frame(0.02);
            w.key(tecla("m"));
            w.frame(0.02);
        });
        let suyo = rt.state.cine.otras[0].viendo().expect("abierto");
        assert!(suyo.pausa && suyo.silencio);
        // El botón derecho, en ella: su menú lo pinta macOS, que esta ventana es más pequeña que un menú.
        let menu = rt.with_window(&abiertas[0], |w| {
            w.secondary_down(200.0, 80.0);
            w.secondary_up(200.0, 80.0);
            w.frame(0.02);
            let hay = w.popup_menu().map(crate::menus::elegibles);
            w.resolve_popup(None).expect("se cierra");
            w.frame(0.02);
            hay
        });
        let menu = menu.expect("hay ventana");
        assert!(menu.is_some_and(|m| !m.is_empty()));
        assert!(rt.state.menus.abierto.is_none(), "la app no pinta nada");
        let el_de_la_app = rt.state.viendo.as_ref().expect("abierto");
        assert!(!el_de_la_app.pausa && !el_de_la_app.silencio);
        // Lo que queda o lo que dura vale para todos, se pulse donde se pulse.
        let dicen = |s: &State| {
            let suyo = s.cine.otras[0].viendo().expect("abierto");
            let el_de_la_app = s.viendo.as_ref().expect("abierto");
            [suyo, el_de_la_app].map(|v| v.reloj[1].get().to_string())
        };
        assert!(dicen(&rt.state).iter().all(|d| d.starts_with('−')));
        rt.with_window(&abiertas[0], |w| {
            w.click("lo-que-queda");
            w.frame(0.02);
        });
        assert!(rt.state.preferencias.dice_lo_que_dura);
        assert_eq!(dicen(&rt.state), ["15:00", "15:00"]);
        rt.update(|s, _| crate::reproduccion::cambiar_el_reloj(s));
        assert!(dicen(&rt.state).iter().all(|d| d.starts_with('−')));

        rt.update(|s, _| soltar(s, "suyo:/v/Uno.mkv"));
        rt.frame(0.02);
        rt.frame(0.02);
        assert!(rt.state.cine.otras.is_empty() && rt.state.viendo.is_some());
        assert!(rt.shared_window_keys().is_empty());
    }

    #[test]
    fn al_acabar_no_se_lleva_por_delante_lo_de_la_app() {
        let mut s = State::default();
        guardar(&mut s, video(7, "Uno.mkv"));
        s.viendo = Some(video(8, "Dos.mkv"));
        s.musica.dormir = Some(crate::musica::Dormir::AlAcabar);
        recibir_suceso(&mut s, 7, Suceso::Final(true));
        assert!(s.cine.otras[0].viendo().is_some_and(|v| v.acabado));
        assert_eq!(s.musica.dormir, Some(crate::musica::Dormir::AlAcabar));
        assert_eq!(
            s.cine.detras.paso(),
            crate::reproduccion::detras::Paso::Quieto
        );
        soltar(&mut s, "suyo:/v/Uno.mkv");
        assert!(s.cine.otras.is_empty());
    }
}
