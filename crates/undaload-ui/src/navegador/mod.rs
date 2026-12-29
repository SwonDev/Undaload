//! El navegador de Undaload. Hay dos lados: [`puente`], que es de la app y le pone el camino, el filtro y las
//! descargas, y lo demás, que corre en un proceso aparte con su propia ventana. El motor es el WebKit de macOS
//! (`undaload-navega`).

pub mod escenas;
pub mod estado;
pub mod libro;
pub mod mandos;
mod otra_salida;
mod paneles;
mod portadas;
#[cfg(test)]
mod pruebas;
pub mod puente;
pub mod router;
pub mod vista;

use std::io::BufReader;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use rune::compose::StatelessCompositor;
use rune::{
    App, AppSpec, CloseResponse, QuitCleanup, SharedWindowSpec, Titlebar, Tx, WindowOptions,
};
use undaload_navega::dicho::{self, Orden};
use undaload_sistema::diario;

use estado::{Arranque, Nav};

const TAMANO: (f32, f32) = (1120.0, 740.0);
const TAMANO_MINIMO: (f32, f32) = (390.0, 420.0);
/// Con esto Rune deja los botones de la ventana a la altura de las pestañas.
const SEMAFOROS: f32 = 44.0;
/// Lo que se espera al disco sin soltar la ventana, y lo que se le deja después, ya sin ella.
const UN_MOMENTO: Duration = Duration::from_millis(300);
const PARA_ESCRIBIR: Duration = Duration::from_secs(10);

pub use undaload_navega::le_toca;

/// Si a este proceso le toca ser el navegador, lo es hasta que se cierra y da con qué código salir. Va al
/// principio de `main`.
#[must_use]
pub fn atender() -> Option<i32> {
    if !undaload_navega::le_toca() {
        return None;
    }
    undaload_idioma::poner_el_del_entorno();
    let mut entrada = BufReader::new(std::io::stdin());
    let Some(Orden::Empezar(empezar)) =
        dicho::oir(&mut entrada).and_then(|linea| dicho::entender(&linea))
    else {
        return Some(1);
    };
    let (manda, ordenes) = mpsc::channel();
    let arranque = Arranque {
        empezar: *empezar,
        ordenes,
        salida: Arc::new(Mutex::new(Box::new(std::io::stdout()))),
    };
    let callado = arranque.empezar.callado;
    let app = con(arranque);
    let asa = app.handle();
    std::thread::spawn(move || {
        while let Some(linea) = dicho::oir(&mut entrada) {
            if let Some(orden) = dicho::entender::<Orden>(&linea) {
                // La ventana del que va callado la abre la persona, cuando quiere mirar.
                let mirarlo = callado && orden == Orden::Delante;
                if manda.send(orden).is_err() {
                    break;
                }
                if mirarlo {
                    asa.open();
                }
            }
            asa.update(|_: &mut Nav, tx: &mut Tx| tx.request_poll());
        }
        // La app se ha cerrado o ya no lo quiere: una ventana que no sabe por dónde salir no se queda abierta.
        asa.quit();
        std::thread::sleep(PARA_ESCRIBIR + Duration::from_secs(1));
        std::process::exit(0);
    });
    app.run();
    Some(0)
}

/// El de verdad, a falta de ventana. Se arranca en el hilo principal, que es donde vive WebKit.
pub fn con(arranque: Arranque) -> App<Nav> {
    crate::palabras::poner();
    let callado = arranque.empezar.callado;
    ARRANQUE.with(|a| a.replace(Some(arranque)));
    let app = app(Nav::default);
    if callado {
        CALLADO.with(|c| c.replace(Some(app.handle())));
        // Sin ventana ni icono en el Dock, y sin quitarle el sitio a lo que tenga la persona delante.
        app.windowless().accessory()
    } else {
        app
    }
}

thread_local! {
    /// Con qué se arranca: `AppSpec` admite una función y no lo que lleve dentro.
    static ARRANQUE: std::cell::RefCell<Option<Arranque>> = const { std::cell::RefCell::new(None) };
    /// Con qué se esconde la ventana del que entra solo en el router.
    static CALLADO: std::cell::RefCell<Option<rune::AppHandle<Nav>>> = const { std::cell::RefCell::new(None) };
}

fn app(nada: fn() -> Nav) -> App<Nav> {
    let mut spec = AppSpec::new(t!("Undaload"), TAMANO, nada, vista::view);
    spec.min_size = Some(TAMANO_MINIMO);
    spec.scenes = escenas::ESCENAS;
    spec.families = ("system-ui", "ui-monospace");
    spec.setup = Some(|n, despertador| {
        if let Some(arranque) = ARRANQUE.with(|a| a.take()) {
            *n = Nav::con(arranque);
        }
        n.poner_en_marcha(despertador);
    });
    spec.poll = Some(Nav::latir_con_agua);
    let mut app = App::new(spec);
    for uno in mandos::menus() {
        app = app.menu_item(uno);
    }
    app.effect_compositor(crate::vista::Pintor::default())
        .prewarm_shaders(crate::vista::sombreadores().cloned())
        .transparent(true)
        .titlebar(Titlebar::new(SEMAFOROS))
        .on_key_capture(mandos::tecla)
        .on_close_request(al_querer_cerrar)
        .on_close(al_cerrarse)
        .keep_running()
        // Con dos procesos de la misma app, macOS elige a cuál le da lo que se abre desde fuera.
        .on_open_url(|n, url, _| n.del_mac(vec![url.to_owned()], Vec::new()))
        .on_open_files(|n, rutas, _| n.del_mac(Vec::new(), rutas.to_vec()))
        .on_quit(|n, _| {
            n.despedirse();
            // Al cerrar la sesión del Mac no se da más tiempo que este. Con el disco libre sobra casi todo.
            n.esperar_a_escribir(UN_MOMENTO);
        })
        .on_quit_cleanup(PARA_ESCRIBIR, acabar_de_escribir)
}

/// Las ventanas ya no se ven: lo que falte por escribir acaba detrás. Si el disco no contesta se sale igual, y en él sigue
/// entero lo último que se guardó.
fn acabar_de_escribir(n: &mut Nav, limpieza: QuitCleanup, _: &mut Tx) {
    let Some(hilo) = n.escribiendo() else {
        return limpieza.finish();
    };
    std::thread::spawn(move || {
        match hilo.join() {
            Ok(Ok(())) => {}
            Ok(Err(motivo)) => diario::anotar("navegador", format!("al irse: {motivo}")),
            Err(_) => diario::anotar("navegador", "al irse: ha fallado al escribir"),
        }
        limpieza.finish();
    });
}

/// Cerrar la ventana en la que se mira cómo va lo del router es solo dejar de mirar: sigue en ello.
fn al_querer_cerrar(n: &mut Nav, _: &mut Tx) -> CloseResponse {
    if !n.sigue_sin_que_la_miren() {
        return CloseResponse::Close;
    }
    CALLADO.with(|c| {
        if let Some(asa) = &*c.borrow() {
            asa.hide();
        }
    });
    CloseResponse::Defer
}

fn al_cerrarse(n: &mut Nav, tx: &mut Tx) {
    let clave = tx.window_key().map(str::to_owned);
    if n.al_cerrar(clave.as_deref()) {
        n.guardar();
        tx.quit();
    }
}

/// Otra ventana del navegador.
fn ventana(clave: &str, privada: bool, puesto: usize) -> SharedWindowSpec<Nav> {
    let titulo = if privada {
        t!("Ventana privada · Undaload")
    } else {
        t!("Undaload")
    };
    // En cascada: dos iguales no se tapan.
    let corre = 60.0 + 28.0 * puesto as f64;
    SharedWindowSpec::new(clave, titulo, TAMANO, vista::view)
        .options(
            WindowOptions::default()
                .min_size(TAMANO_MINIMO)
                .transparent(true),
        )
        .titlebar(Titlebar::new(SEMAFOROS))
        .logical_position((corre, corre + 20.0))
        .compositor(StatelessCompositor::new(crate::vista::Pintor::default()))
        .poll(Nav::latir_con_agua)
        .on_key_capture(mandos::tecla)
        .on_close(al_cerrarse)
}

/// El mismo sin ventana, sin WebKit y sin red, para capturas. Con `UNDALOAD_PAGINA=<imagen>`, donde va la página
/// se pinta esa.
pub fn app_del_visor() -> App<Nav> {
    fn con_muestra() -> Nav {
        let leer = |clave: &str| std::env::var(clave).ok();
        let mut n = Nav::default();
        n.muestra = std::env::var_os("UNDALOAD_PAGINA")
            .and_then(|ruta| std::fs::read(ruta).ok())
            .and_then(|datos| rune::image::png_rgba8(&datos).ok())
            .map(|i| {
                let (ancho, alto) = i.dimensions();
                rune::Pixels::from_rgba(ancho, alto, i.into_raw())
            });
        if let Some(identidad) =
            leer("UNDALOAD_IDENTIDAD").and_then(|id| crate::temas::Identidad::de_id(&id))
        {
            n.aspecto =
                crate::apariencia::Apariencia::nueva(identidad, crate::transparencia::DE_SERIE);
        }
        n
    }
    undaload_idioma::poner_el_del_entorno();
    crate::palabras::poner();
    crate::poner_lo_de_macos();
    app(con_muestra)
}
