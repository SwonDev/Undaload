//! Cuántas veces por segundo se dibuja la app cuando nadie la toca. Un fotograma que pide otro sin que haga falta no
//! se ve, pero duplica lo que gasta: aquí se comprueba lo que pide cada pantalla al acabar uno.

use undaload_encierro as _;

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use rune::{Env, Runtime};
use undaload_ui::escenas;
use undaload_ui::state::State;

/// Las pantallas en las que se queda la ventana abierta un rato largo.
const PANTALLAS: [&str; 11] = [
    "inicio",
    "resultados",
    "biblioteca-llena",
    "descargas",
    "undine-quieta",
    "asistente-vacio",
    "undine-trabaja",
    "musica",
    "explorar",
    "resultado-civitai-entera",
    "resultado-gutenberg-entera",
];
/// Lo que pide el fotograma de los sombreadores (`tinta.rs`) es uno para todo el proceso: con dos ventanas de prueba a la
/// vez, cada una despertaría a la otra.
static DE_UNA_EN_UNA: Mutex<()> = Mutex::new(());

/// Con qué está la ventana.
#[derive(Clone, Copy)]
struct Puesta {
    con_foco: bool,
    /// Otra la tapa entera y se ve a través de ella.
    tras_cristal: bool,
}

/// Espera a que estén puestas las portadas de puntos. Se hacen en otros hilos, con el reloj de verdad, y durante la ola con la
/// que llegan se dibuja a la velocidad de la pantalla: si una cae mientras se cuenta, según lo cargado que esté el Mac, parece
/// que la pantalla quieta pide de más.
fn con_sus_portadas(rt: &mut Runtime<State>, escena: &str) {
    let empieza = Instant::now();
    let mut seguidos = 0;
    while seguidos < 5 {
        assert!(
            empieza.elapsed() < Duration::from_secs(60),
            "{escena}: sus portadas no llegan"
        );
        std::thread::sleep(Duration::from_millis(10));
        rt.frame(0.05);
        seguidos = if rt.state.estampas.puestas() {
            seguidos + 1
        } else {
            0
        };
    }
}

/// Deja la pantalla `antes` segundos sin que nadie la toque y cuenta los fotogramas que pide en los diez siguientes.
/// Si está tras un cristal, luego se quita y se cuentan otros diez. Cada uno sale en un refresco de pantalla, como con ventana: el primero en el que ya se ha cumplido su hora.
fn fotogramas(escena: &str, puesta: Puesta, refrescos: f64, antes: f64) -> [usize; 2] {
    const CUENTA: f64 = 10.0;
    let mut rt = undaload_ui::app_aislada().headless_runtime((1512.0, 866.0), Env::new(true, 2.0));
    let (_, preparar) = escenas::ESCENAS
        .iter()
        .find(|(nombre, _)| *nombre == escena)
        .expect("escena");
    preparar(&mut rt.state);
    rt.state.oceano.en_foco.set(puesta.con_foco);
    rt.state.oceano.tras_cristal.set(puesta.tras_cristal);
    let refresco = 1.0 / refrescos;
    con_sus_portadas(&mut rt, escena);
    let (mut t, mut van) = (0.0, [0; 2]);
    let tandas = if puesta.tras_cristal { 2.0 } else { 1.0 };
    while t < antes + CUENTA * tandas {
        let quitado = t >= antes + CUENTA;
        if quitado {
            rt.state.oceano.tras_cristal.set(false);
        }
        let espera = if rt.animating() || rt.live_pending() {
            0.0
        } else {
            rt.next_wake().map_or(1.0, |e| e.as_secs_f64())
        };
        let paso = (espera / refresco - 1e-6).ceil().max(1.0) * refresco;
        rt.frame(paso);
        t += paso;
        van[usize::from(quitado)] += usize::from(t >= antes);
    }
    van
}

#[test]
fn sin_que_nadie_la_toque_se_dibuja_treinta_veces_por_segundo() {
    let _turno = DE_UNA_EN_UNA.lock().unwrap_or_else(PoisonError::into_inner);
    let mut mal = Vec::new();
    for escena in PANTALLAS {
        for (con_foco, antes, refrescos) in
            [(false, 5.0, 60.0), (false, 5.0, 120.0), (true, 25.0, 120.0)]
        {
            let puesta = Puesta {
                con_foco,
                tras_cristal: false,
            };
            let [van, _] = fotogramas(escena, puesta, refrescos, antes);
            println!("{escena:<18} foco {con_foco:<5} a {refrescos} Hz: {van} en diez segundos");
            if van > 310 {
                mal.push((escena, con_foco, van));
            }
        }
    }
    assert!(
        mal.is_empty(),
        "piden fotogramas de más en diez segundos: {mal:?}"
    );
}

/// Detrás de una ventana de cristal basta con adivinar que se mueve. Al quitarla vuelve a su ritmo sin que nadie la
/// toque.
#[test]
fn tras_una_ventana_de_cristal_se_dibuja_ocho_veces_por_segundo() {
    /// Donde más se nota lo que pida el ritmo de la pantalla.
    const REFRESCOS: f64 = 120.0;
    let _turno = DE_UNA_EN_UNA.lock().unwrap_or_else(PoisonError::into_inner);
    let puesta = Puesta {
        con_foco: false,
        tras_cristal: true,
    };
    let mut mal = Vec::new();
    for escena in PANTALLAS {
        let [tras, sin_nada] = fotogramas(escena, puesta, REFRESCOS, 5.0);
        println!("{escena:<18} {tras} tras el cristal y {sin_nada} sin él");
        if tras > 85 || sin_nada < 280 {
            mal.push((escena, tras, sin_nada));
        }
    }
    assert!(
        mal.is_empty(),
        "fotogramas en diez segundos, tras el cristal y sin él: {mal:?}"
    );
}
