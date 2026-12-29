//! Más de un libro a la vez, cada uno en su ventana.
//!
//! El de la app vive en [`State::visor`]; los demás, aquí, cada uno con sus [`Visores`]. Como con los vídeos, mientras se
//! atiende a uno de estos se le pone en el sitio del de la app y luego se devuelve cada uno al suyo: [`con`]. Así el
//! lector es el mismo en las dos partes, con sus notas, su letra y su buscador. Al pintar no se cambia nada de sitio: se
//! mira en el que toca, que es [`este`].

use std::cell::Cell;
use std::rc::Rc;

use rune::compose::StatelessCompositor;
use rune::{KeyEvent, SharedWindowSpec, TextEdit, Tx, WindowHandle, WindowOptions};

use super::{Visores, apuntar, cerrar, salir_de_entera};
use crate::errores::Sujeto;
use crate::state::{State, Tono};

/// Con más no se sabe cuál es cuál.
const TOPE: usize = 4;
/// Lo que mide al abrirse: una página cómoda.
const MIDE: (f32, f32) = (760.0, 860.0);
const MINIMO: (f32, f32) = (390.0, 420.0);

/// En qué ventana está un visor. Nada es la de la app.
pub(crate) type Ventana = Option<Rc<str>>;

/// Los que están en su ventana.
#[derive(Debug, Default)]
pub struct Lecturas {
    otras: Vec<Otra>,
    /// En la que se ha tocado algo por última vez: lo que llega sin decir de dónde viene es de ella.
    activa: Ventana,
    /// La que se está pintando.
    pinta: Cell<Option<usize>>,
}

#[derive(Default)]
struct Otra {
    clave: Rc<str>,
    /// Falta en las escenas.
    ventana: Option<WindowHandle>,
    visor: Visores,
    /// Le ha llegado algo y aún no lo ha pintado.
    cambia: bool,
}

impl std::fmt::Debug for Otra {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Otra")
            .field("clave", &self.clave)
            .finish_non_exhaustive()
    }
}

impl Lecturas {
    /// Hay alguno en su ventana.
    pub(crate) fn hay(&self) -> bool {
        !self.otras.is_empty()
    }
}

fn puesto(s: &State, ventana: &Ventana) -> Option<usize> {
    let clave = ventana.as_ref()?;
    s.lecturas.otras.iter().position(|o| o.clave == *clave)
}

/// La ventana de quien llama. La de la app no es ninguna de estas.
fn de_tx(s: &State, tx: &Tx) -> Ventana {
    let clave = tx.window_key()?;
    let suya = s.lecturas.otras.iter().find(|o| &*o.clave == clave)?;
    Some(Rc::clone(&suya.clave))
}

/// La que se llama así, si es de un libro.
pub(crate) fn de_clave(s: &State, clave: &str) -> Option<Ventana> {
    let mut otras = s.lecturas.otras.iter();
    let suya = otras.find(|o| &*o.clave == clave)?;
    Some(Some(Rc::clone(&suya.clave)))
}

/// El que se está pintando o, si no se pinta ninguno, con el que se está trabajando.
pub(crate) fn este(s: &State) -> &Visores {
    // Mientras se atiende a uno está en el sitio del de la app.
    if s.visor.ventana.is_some() {
        return &s.visor;
    }
    let otra = s.lecturas.pinta.get().and_then(|i| s.lecturas.otras.get(i));
    otra.map_or(&s.visor, |o| &o.visor)
}

/// Dónde está ese: lo que se hace más tarde, como pintar una fila al llegar a ella, tiene que recordarlo.
pub(crate) fn ventana_de(s: &State) -> Ventana {
    este(s).ventana.clone()
}

/// El de esa ventana.
pub(crate) fn el_de<'a>(s: &'a State, ventana: &Ventana) -> &'a Visores {
    match puesto(s, ventana) {
        Some(i) if s.visor.ventana != *ventana => &s.lecturas.otras[i].visor,
        _ => &s.visor,
    }
}

pub(crate) fn el_de_mut<'a>(s: &'a mut State, ventana: &Ventana) -> &'a mut Visores {
    match puesto(s, ventana) {
        Some(i) if s.visor.ventana != *ventana => &mut s.lecturas.otras[i].visor,
        _ => &mut s.visor,
    }
}

/// El de la ventana en la que se ha tocado algo por última vez.
pub(super) fn el_activo(s: &mut State) -> &mut Visores {
    let activa = s.lecturas.activa.clone();
    el_de_mut(s, &activa)
}

/// Cómo se llega a lo que se escribe en el visor que se está pintando, esté en la ventana que esté.
pub(crate) fn campo(
    s: &State,
    cual: fn(&mut Visores) -> &mut TextEdit,
) -> impl 'static + Fn(&mut State) -> &mut TextEdit {
    let ventana = ventana_de(s);
    move |s: &mut State| cual(el_de_mut(s, &ventana))
}

/// Pinta algo del visor de esa ventana.
pub(crate) fn pintando<T>(s: &State, ventana: &Ventana, hacer: impl FnOnce() -> T) -> T {
    let antes = s.lecturas.pinta.replace(puesto(s, ventana));
    let hecho = hacer();
    s.lecturas.pinta.set(antes);
    hecho
}

/// En la que se ha tocado algo por última vez.
pub(super) fn activa(s: &State) -> Ventana {
    s.lecturas.activa.clone()
}

/// Se está tocando algo ahí.
pub(crate) fn tocar(s: &mut State, ventana: &Ventana) {
    if s.visor.ventana.is_none() && s.lecturas.activa != *ventana {
        s.lecturas.activa.clone_from(ventana);
    }
}

/// Cambia de sitio el de la app y uno de estos. Otra vez, y vuelven. Lo que es de todos no se mueve.
fn cambiar(app: &mut Visores, otro: &mut Visores) {
    std::mem::swap(app, otro);
    std::mem::swap(&mut app.trae, &mut otro.trae);
    std::mem::swap(&mut app.marcas, &mut otro.marcas);
    std::mem::swap(&mut app.en_privado, &mut otro.en_privado);
    std::mem::swap(&mut app.gustos, &mut otro.gustos);
    std::mem::swap(&mut app.lanzador, &mut otro.lanzador);
    std::mem::swap(&mut app.con_letra, &mut otro.con_letra);
    std::mem::swap(&mut app.suena, &mut otro.suena);
}

/// Hace algo con el visor de esa ventana como si fuera el de la app. Si al acabar ya no se ve nada en ella, se cierra.
pub(crate) fn con<T>(s: &mut State, ventana: &Ventana, hacer: impl FnOnce(&mut State) -> T) -> T {
    let suyo = puesto(s, ventana).filter(|_| s.visor.ventana.is_none());
    let Some(i) = suyo else {
        return hacer(s);
    };
    cambiar(&mut s.visor, &mut s.lecturas.otras[i].visor);
    let hecho = hacer(s);
    // Mientras tanto no se abre ni se quita ninguna: está en el mismo puesto.
    cambiar(&mut s.visor, &mut s.lecturas.otras[i].visor);
    if s.lecturas.otras[i].visor.abierto.is_none() {
        let suya = s.lecturas.otras.remove(i);
        if s.lecturas.activa.as_ref() == Some(&suya.clave) {
            s.lecturas.activa = None;
        }
        if let Some(ventana) = &suya.ventana {
            ventana.close();
        }
    }
    hecho
}

/// Lo mismo con el de la ventana de quien llama.
pub(crate) fn con_la_suya<T>(
    s: &mut State,
    tx: &mut Tx,
    hacer: impl FnOnce(&mut State, &mut Tx) -> T,
) -> T {
    let ventana = de_tx(s, tx);
    tocar(s, &ventana);
    con(s, &ventana, |s| hacer(s, tx))
}

/// Con el de la app y con cada uno de los demás.
pub(super) fn con_todos(s: &mut State, hacer: impl Fn(&mut State)) {
    let activa = s.lecturas.activa.take();
    hacer(s);
    let claves: Vec<Ventana> = (s.lecturas.otras.iter())
        .map(|o| Some(Rc::clone(&o.clave)))
        .collect();
    for ventana in &claves {
        con(s, ventana, &hacer);
    }
    s.lecturas.activa = activa.filter(|a| s.lecturas.otras.iter().any(|o| o.clave == *a));
}

/// Hace algo con el que espera lo que se pidió con ese número, y le dice a su ventana que se pinte.
pub(super) fn con_quien(
    s: &mut State,
    espera: impl Fn(&Visores) -> bool,
    hacer: impl FnOnce(&mut State),
) {
    let suya = s.lecturas.otras.iter_mut().find(|o| espera(&o.visor));
    let ventana = suya.map(|o| {
        o.cambia = true;
        if let Some(v) = &o.ventana {
            v.wake_app();
        }
        Rc::clone(&o.clave)
    });
    con(s, &ventana, hacer);
}

/// ¿Se puede llevar a otra ventana lo que se está leyendo?
pub(crate) fn se_puede(s: &State) -> bool {
    s.visor.ventana.is_none()
        && (s.visor.abierto.as_ref()).is_some_and(|a| a.visor.se_lleva() && a.visor.listo())
}

/// Lo que se está leyendo en la app pasa a su propia ventana, y la de la app queda libre para abrir otro.
pub(crate) fn sacar(s: &mut State, tx: &mut Tx) {
    if !se_puede(s) {
        return;
    }
    if s.lecturas.otras.len() >= TOPE {
        s.avisar(
            Tono::Mal(Sujeto::LaApp),
            t!("Ya hay muchos libros abiertos: cierra antes alguno"),
        );
        return;
    }
    salir_de_entera(s, tx);
    let numero = s.entorno.numero();
    let i = llevar(s, format!("lectura-{numero}").into());
    let o = &mut s.lecturas.otras[i];
    let titulo = (o.visor.abierto.as_ref()).map_or(String::new(), |a| a.pase.titulo.clone());
    o.ventana = Some(tx.open_shared_window(ventana(&o.clave, &titulo, i)));
}

/// Le hace su sitio, y dice cuál.
fn llevar(s: &mut State, clave: Rc<str>) -> usize {
    let mut visor = Visores::default();
    cambiar(&mut s.visor, &mut visor);
    // El que se queda en la app es uno nuevo, sin nada abierto.
    visor.ventana = Some(Rc::clone(&clave));
    visor.medida.set([0.0; 2]);
    if let Some(a) = &visor.abierto {
        a.movido.set(true);
    }
    s.lecturas.otras.push(Otra {
        clave,
        visor,
        ..Otra::default()
    });
    s.lecturas.otras.len() - 1
}

/// Cómo es su ventana.
fn ventana(clave: &str, titulo: &str, puesto: usize) -> SharedWindowSpec<State> {
    // En cascada: dos iguales no se tapan.
    let corre = 80.0 + 36.0 * puesto as f64;
    SharedWindowSpec::new(clave, titulo, MIDE, crate::vista::lectura::ver)
        .options(WindowOptions::default().min_size(MINIMO))
        .logical_position((corre, corre))
        .compositor(StatelessCompositor::new(crate::vista::Pintor::default()))
        .poll(latir)
        .on_key_capture(tecla)
        .on_key(|s, ev, tx| de_tx(s, tx).is_some() && super::tecla_sobrante(s, ev, tx))
        .on_focus(|s, tiene, tx| {
            if tiene {
                let suya = de_tx(s, tx);
                tocar(s, &suya);
            }
        })
        .on_close(|s, tx| {
            let suya = de_tx(s, tx);
            if suya.is_some() {
                con(s, &suya, cerrar);
            }
        })
        .on_open_failed(|s, motivo, tx| {
            undaload_sistema::diario::anotar("otra lectura", motivo);
            let suya = de_tx(s, tx);
            if suya.is_some() {
                con(s, &suya, cerrar);
                s.avisar(
                    Tono::Mal(Sujeto::LaApp),
                    t!("macOS no ha dejado abrir otra ventana"),
                );
            }
        })
}

fn tecla(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    de_tx(s, tx).is_some() && super::tecla(s, ev, tx)
}

/// Late con su ventana.
fn latir(s: &mut State, ahora: f64, tx: &mut Tx) -> bool {
    let suya = de_tx(s, tx);
    let Some(i) = puesto(s, &suya) else {
        return false;
    };
    let cambia = std::mem::take(&mut s.lecturas.otras[i].cambia);
    let titulo = |s: &State| {
        let abierto = el_de(s, &suya).abierto.as_ref();
        abierto.map(|a| a.pase.titulo.clone())
    };
    let antes = titulo(s);
    let late = con(s, &suya, |s| super::latir(s, ahora, tx));
    // Ha pasado al siguiente, o ya se sabe cómo se llama por dentro.
    if let Some(ahora) = titulo(s).filter(|t| cambia || antes.as_ref() != Some(t)) {
        tx.set_title(ahora);
    }
    late || cambia
}

/// Se cierran todos los que cumplan eso, guardando por dónde se iba.
pub(crate) fn cerrar_los_que(s: &mut State, sobra: impl Fn(&State, &super::Pase) -> bool) -> bool {
    let claves: Vec<Ventana> = s
        .lecturas
        .otras
        .iter()
        .filter(|o| (o.visor.abierto.as_ref()).is_some_and(|a| sobra(s, &a.pase)))
        .map(|o| Some(Rc::clone(&o.clave)))
        .collect();
    for ventana in &claves {
        con(s, ventana, cerrar);
    }
    !claves.is_empty()
}

/// La app se cierra: por dónde se iba en cada uno queda apuntado.
pub(super) fn al_salir(s: &mut State) {
    con_todos(s, apuntar);
}

/// Lo que se lee pasa a su ventana, sin abrirla: para las escenas (`--window lectura`).
pub(crate) fn de_muestra(s: &mut State) {
    let titulo = (s.visor.abierto.as_ref()).map_or(String::new(), |a| a.pase.titulo.clone());
    rune::scene_window(ventana("lectura", &titulo, 0));
    llevar(s, "lectura".into());
}

#[cfg(test)]
mod pruebas {
    use std::time::Duration;

    use rune::{Env, Key, Mods, Runtime};
    use undaload_engines::store::Marca;

    use super::*;
    use crate::visor::documento::muestras::{self, Libro};

    fn por_donde(s: &State, ventana: &Ventana) -> Option<Marca> {
        el_de(s, ventana).abierto.as_ref()?.visor.marca()
    }

    /// Deja pasar el tiempo en las dos ventanas hasta que lo de las dos está compuesto.
    fn asentar(rt: &mut Runtime<State>, clave: &str) {
        for _ in 0..400 {
            rt.update(|_, tx| tx.request_poll());
            rt.frame(0.02);
            rt.with_window(clave, |w| {
                w.update(|_, tx| tx.request_poll());
                w.frame(0.02);
            });
            let suya = de_clave(&rt.state, clave).unwrap_or_default();
            if rt.state.visor.listo() && el_de(&rt.state, &suya).listo() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("no acaban de componerse");
    }

    #[test]
    fn dos_libros_a_la_vez_cada_uno_por_su_pagina() {
        let mut rt = crate::app_aislada().headless_runtime((1120.0, 740.0), Env::default());
        rt.update(|s, _| {
            s.foco = None;
            muestras::libro(s, Libro::Desliza);
        });
        for _ in 0..200 {
            rt.update(|_, tx| tx.request_poll());
            rt.frame(0.02);
            if se_puede(&rt.state) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        rt.update(sacar);
        rt.frame(0.02);
        assert!(rt.state.visor.abierto.is_none(), "la app queda libre");
        let clave = rt.shared_window_keys()[0].to_owned();
        let suya = de_clave(&rt.state, &clave).expect("es de un libro");
        rt.update(|s, _| muestras::libro(s, Libro::Pagina));
        asentar(&mut rt, &clave);

        let (el_suyo, el_de_la_app) = (
            por_donde(&rt.state, &suya).expect("abierto"),
            por_donde(&rt.state, &None).expect("abierto"),
        );
        rt.with_window(&clave, |w| {
            for _ in 0..3 {
                w.key(KeyEvent {
                    key: Key::Right,
                    mods: Mods::default(),
                });
                for _ in 0..60 {
                    w.frame(0.02);
                }
            }
        });
        assert_ne!(por_donde(&rt.state, &suya), Some(el_suyo), "pasa página");
        assert_eq!(por_donde(&rt.state, &None), Some(el_de_la_app));
        assert!(rt.state.visor.ventana.is_none(), "cada uno en su sitio");

        // Lo que es de todos no se va con uno: la marca de cada uno queda en la app.
        rt.update(|s, _| con(s, &suya, cerrar));
        rt.frame(0.02);
        rt.frame(0.02);
        assert!(!rt.state.lecturas.hay() && rt.state.visor.abierto.is_some());
        assert!(rt.shared_window_keys().is_empty());
    }

    #[test]
    fn lo_que_se_pide_en_una_ventana_llega_a_esa() {
        let mut s = State::default();
        for clave in ["una", "otra"] {
            muestras::libro(&mut s, Libro::Pagina);
            llevar(&mut s, clave.into());
        }
        muestras::libro(&mut s, Libro::Pagina);
        let numero = |s: &State, v: &Ventana| el_de(s, v).numero;
        let otra = de_clave(&s, "otra").expect("está");
        let (suyo, el_de_la_app) = (numero(&s, &otra), numero(&s, &None));
        assert_ne!(suyo, el_de_la_app);
        let mut fue = None;
        con_quien(
            &mut s,
            |v| v.numero == suyo,
            |s| fue = s.visor.ventana.clone(),
        );
        assert_eq!(fue, otra);
        assert_eq!(numero(&s, &None), el_de_la_app);
        // Al pintar se mira en el suyo, y al acabar, otra vez en el de la app.
        let visto = pintando(&s, &otra, || este(&s).numero);
        assert_eq!((visto, este(&s).numero), (suyo, el_de_la_app));
        assert!(cerrar_los_que(&mut s, |_, _| true));
        assert!(!s.lecturas.hay() && s.visor.abierto.is_some());
    }
}
