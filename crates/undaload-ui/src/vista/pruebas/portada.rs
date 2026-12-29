//! La portada de Buscar y el lateral son los que eligió la persona: no cambia ni un punto porque cambie otra cosa. Un
//! tamaño común de los botones movió dos puntos las cruces de «Recientes», y no lo vio nadie.
//!
//! Se compara con `portada.txt`, una huella por cada cuadro de 48 puntos. Solo si la persona los pide de otra manera:
//!
//! ```sh
//! UNDALOAD_REFERENCIA=dónde-dejarla.txt cargo test -p undaload-ui --lib la_portada_y_el_lateral
//! ```

use std::fmt::Write as _;

use rune::tooling::{HeadlessStepper, HeadlessStepperConfig};

use crate::state::State;
use crate::theme::Tema;

/// Lo que mide de lado cada cuadro, en puntos de la pantalla.
const CUADRO: usize = 96;
const ESCALA: f32 = 2.0;
/// Hasta dónde llega el lateral.
const LATERAL: f32 = 232.0;
/// Se lee al pasar la prueba: así se puede guardar otra sin volver a compilar.
const DE_SIEMPRE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/vista/pruebas/portada.txt");

/// Una escena ya quieta, con lo que se le cambie.
fn quieta(
    escena: &str,
    (ancho, alto): (f32, f32),
    cambiar: impl FnOnce(&mut State),
) -> HeadlessStepper<State> {
    let ajustes = HeadlessStepperConfig::default()
        .size(ancho, alto)
        .scale(ESCALA)
        .scene(escena)
        .gpu_timestamps(false);
    let mut visor = HeadlessStepper::new(crate::app_aislada(), ajustes).expect("visor");
    visor.update(|s, tx| {
        cambiar(s);
        tx.instant();
    });
    visor.step_frames(120).expect("asentar");
    visor
}

/// Lo que se ve de una escena hasta `hasta` puntos de ancho, cuadro a cuadro: un renglón por fila.
fn huellas(escena: &str, tema: Tema, medida: (f32, f32), hasta: f32) -> Vec<Vec<String>> {
    let mut visor = quieta(escena, medida, |s| s.tema = tema);
    let (f, _) = visor.step_and_read_rgba().expect("fotograma");
    let ancho = f.width as usize;
    let puntos = f.bytes.as_chunks::<4>().0;
    let alto = puntos.len() / ancho;
    let hasta = ancho.min((hasta * ESCALA) as usize);
    let cuadro = |x0: usize, y0: usize| {
        let filas = y0..(y0 + CUADRO).min(alto);
        let suyos =
            filas.flat_map(|y| &puntos[y * ancho + x0..y * ancho + (x0 + CUADRO).min(hasta)]);
        // FNV-1a. No es por seguridad: basta con que un punto distinto dé otra.
        let huella = suyos.flat_map(|p| &p[..3]).fold(0x811c_9dc5_u32, |h, b| {
            (h ^ u32::from(*b)).wrapping_mul(0x0100_0193)
        });
        format!("{huella:08x}")
    };
    (0..alto)
        .step_by(CUADRO)
        .map(|y| (0..hasta).step_by(CUADRO).map(|x| cuadro(x, y)).collect())
        .collect()
}

#[test]
fn la_portada_y_el_lateral_son_los_de_siempre() {
    let macos = undaload_sistema::detectar_version().expect("versión de macOS");
    let de_siempre = std::fs::read_to_string(DE_SIEMPRE).unwrap_or_default();
    // Cada versión dibuja las letras a su manera.
    let mut ahora = format!("macOS {macos}\n");
    let mut cambian = Vec::new();
    let entera = f32::MAX;
    let casos = [
        ("inicio", (1512.0, 866.0), entera),
        ("inicio", (390.0, 780.0), entera),
        ("biblioteca-lista", (1512.0, 866.0), LATERAL),
        ("descargas", (1512.0, 866.0), LATERAL),
    ];
    let temas = [("oscuro", Tema::Oscuro), ("claro", Tema::Claro)];
    let casos = casos.iter().flat_map(|c| temas.map(|t| (*c, t)));
    for ((escena, medida, hasta), (nombre, tema)) in casos {
        let titulo = format!("{escena}, {nombre}, {} x {}", medida.0, medida.1);
        let hay = huellas(escena, tema, medida, hasta);
        let antes: Vec<Vec<&str>> = de_siempre
            .split("\n\n")
            .find_map(|b| b.strip_prefix(&titulo))
            .map(|b| b.trim().lines().map(|l| l.split(' ').collect()).collect())
            .unwrap_or_default();
        for (y, fila) in hay.iter().enumerate() {
            for (x, huella) in fila.iter().enumerate() {
                if antes.get(y).and_then(|f| f.get(x)) != Some(&huella.as_str()) {
                    let punto = |n: usize| (n * CUADRO) as f32 / ESCALA;
                    cambian.push(format!("{titulo}, desde {}, {}", punto(x), punto(y)));
                }
            }
        }
        let filas: Vec<String> = hay.iter().map(|f| f.join(" ")).collect();
        write!(ahora, "\n{titulo}\n{}\n", filas.join("\n")).expect("escribir");
    }
    if let Some(donde) = std::env::var_os("UNDALOAD_REFERENCIA") {
        std::fs::write(donde, ahora).expect("guardar");
        return;
    }
    if !de_siempre.is_empty() && de_siempre.lines().next() != ahora.lines().next() {
        undaload_sistema::desarrollo::se_salta(
            "la portada y el lateral se guardaron con otra versión de macOS",
        );
        return;
    }
    assert!(
        cambian.is_empty(),
        "han cambiado {} cuadros de 48 puntos:\n{}",
        cambian.len(),
        cambian.join("\n")
    );
}

/// Con cuatro recientes a 740 la última cabe entera, y salía medio apagada, como si hubiera algo debajo. El reloj es el
/// mismo dibujo en todas las filas: si el de la cuarta no se ve como el de la primera, es que se apaga.
#[test]
fn en_la_portada_el_lateral_solo_se_apaga_si_queda_algo_por_ver() {
    const BUSCADAS: [&str; 5] = ["Metrópolis", "Nosferatu", "Nina Simone", "Blender", "Silo"];
    // Lo más que se separan los relojes de la primera y la cuarta, y lo que se separa el primero de su fondo.
    let relojes = |tema: Tema, cuantas: usize| {
        let mut visor = quieta("inicio", (1120.0, 740.0), |s| {
            s.tema = tema;
            s.preferencias.recientes = BUSCADAS[..cuantas].iter().map(|b| (*b).into()).collect();
        });
        let (f, _) = visor.step_and_read_rgba().expect("fotograma");
        let puntos = f.bytes.as_chunks::<4>().0;
        let elementos = visor.runtime().elements();
        let reloj = |busqueda: &str| -> Vec<[u8; 4]> {
            let suyo = format!("/reciente-{busqueda}/#0");
            let e = elementos.iter().find(|e| e.path.ends_with(&suyo));
            let [x, y, w, h] = e.expect("su reloj").rect.map(|v| (v * ESCALA) as usize);
            let filas = (y..y + h).map(|y| y * f.width as usize + x);
            filas.flat_map(|i| puntos[i..i + w].to_vec()).collect()
        };
        let separa = |a: &[u8; 4], b: &[u8; 4]| (0..3).map(|i| a[i].abs_diff(b[i])).max();
        let (primero, cuarto) = (reloj(BUSCADAS[0]), reloj(BUSCADAS[3]));
        let entre = primero
            .iter()
            .zip(&cuarto)
            .filter_map(|(a, b)| separa(a, b));
        let del_fondo = primero.iter().filter_map(|p| separa(p, &primero[0]));
        (
            entre.max().expect("puntos"),
            del_fondo.max().expect("puntos"),
        )
    };
    for tema in [Tema::Oscuro, Tema::Claro] {
        let (cambia, dibujo) = relojes(tema, 4);
        assert!(dibujo > 80, "{tema:?}: el reloj no se ve ({dibujo})");
        assert!(cambia < 12, "{tema:?}: cabe entera y se apaga ({cambia})");
        let (cambia, _) = relojes(tema, 5);
        assert!(
            cambia > 15,
            "{tema:?}: hay una más debajo y no se nota ({cambia})"
        );
    }
}
