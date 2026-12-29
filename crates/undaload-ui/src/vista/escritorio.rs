//! Lo que hay detrás de la ventana en las capturas: el escritorio desenfocado y los tres botones los pone macOS, y sin
//! ventana no hay macOS. Sin esto salía todo sobre un gris claro que en la app no se ve nunca.
//!
//! El escritorio es de muestra, y la cuenta, la de verdad: [`crate::transparencia::Reparto::escritorio`], comprobada
//! contra los filtros de macOS. Sus tonos salen de medir por zonas la app en la pantalla de un Mac, en oscuro y con otra
//! ventana oscura detrás. En la app no se pide nunca, y entonces aquí no se hace nada.

use std::cell::{Cell, RefCell};

use rune::{Color, El, Pixels, SurfaceFit, el};

use super::Lienzo;
use crate::transparencia::Reparto;

thread_local! {
    static DE_MUESTRA: Cell<bool> = const { Cell::new(false) };
    /// El último que se ha hecho, y con qué reparto: es el mismo de un fotograma a otro.
    static HECHO: RefCell<Option<(Reparto, Pixels)>> = const { RefCell::new(None) };
}

/// Desde ahora, en este hilo, detrás de las ventanas se ve un escritorio. Solo lo dice el visor de las capturas.
pub(crate) fn poner_uno_de_muestra() {
    DE_MUESTRA.set(true);
}

/// Lo que mide, en puntos: cabe cualquier ventana de una captura.
const MIDE: [f32; 2] = [2600.0, 1700.0];
/// Uno de sus puntos son diez de la ventana. Desenfocado no se nota, y con cuatro cada captura tardaba cinco segundos más.
const GRANO: f32 = 10.0;

/// El escritorio, para poner debajo de todo en una ventana con las esquinas de `radio`. Nada si es la app.
pub(crate) fn detras(l: &Lienzo, radio: f32) -> Option<El> {
    if !DE_MUESTRA.get() {
        return None;
    }
    let reparto = l.tk.reparto();
    let puntos = HECHO.with_borrow_mut(|hecho| match hecho {
        Some((el_mismo, puntos)) if *el_mismo == reparto => puntos.clone(),
        _ => {
            let puntos = pintar(&reparto);
            *hecho = Some((reparto, puntos.clone()));
            puntos
        }
    });
    let entero = el()
        .absolute(0.0, 0.0)
        .size(MIDE[0], MIDE[1])
        .pixels_fit(&puntos, SurfaceFit::Fill);
    Some(
        el().key("escritorio-de-muestra")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .inert()
            .a11y_hidden()
            .clip_rounded(radio)
            .child(entero),
    )
}

/// Los tres botones de la ventana, en una barra de título de `alto`. Van encima de todo, como los de macOS.
pub(crate) fn botones(alto: f32) -> Option<El> {
    const LADO: f32 = 14.0;
    /// Cerrar, minimizar y ampliar: dónde empieza cada uno y su color.
    const SON: [(f32, [u8; 3]); 3] = [
        (16.0, [243, 90, 80]),
        (39.0, [253, 189, 1]),
        (62.0, [31, 190, 2]),
    ];
    DE_MUESTRA.get().then(|| {
        let y = ((alto - LADO) / 2.0).floor();
        el().key("botones-de-muestra")
            .absolute(0.0, 0.0)
            .w_full()
            .h(alto)
            .inert()
            .a11y_hidden()
            .children(SON.map(|(x, [r, g, b])| {
                el().absolute(x, y)
                    .size(LADO, LADO)
                    .radius(LADO / 2.0)
                    .fill(Color::srgb_u8(r, g, b))
            }))
    })
}

/// Un escritorio oscuro con otra ventana encima: su lista a la izquierda, su cabecera y sus renglones. En `x`, `y`
/// puntos de la ventana, de 0 a 1. Es gris: el tono lo pone la app. En claro lo es también lo de detrás, como en un Mac
/// que va entero en claro.
fn de_muestra(x: f32, y: f32, oscuro: bool) -> f32 {
    let paso = |de: f32, a: f32, v: f32| {
        let t = ((v - de) / (a - de)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let entre = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let lista = entre(0.215, 0.160, paso(60.0, 560.0, y));
    let hoja = entre(0.100, 0.066, paso(36.0, 58.0, y));
    // Sus renglones, tan desenfocados que solo dejan manchas.
    let manchas = [
        (420.0, 170.0, 190.0, 70.0),
        (900.0, 330.0, 260.0, 60.0),
        (640.0, 560.0, 240.0, 80.0),
        (1250.0, 640.0, 220.0, 110.0),
        (1500.0, 200.0, 180.0, 160.0),
        (2100.0, 900.0, 400.0, 260.0),
    ]
    .map(|(cx, cy, rx, ry): (f32, f32, f32, f32)| {
        let d = ((x - cx) / rx).powi(2) + ((y - cy) / ry).powi(2);
        0.022 * (-d).exp()
    });
    let v = entre(
        lista,
        hoja + manchas.iter().sum::<f32>(),
        paso(215.0, 235.0, x),
    );
    if oscuro { v } else { 1.0 - v * 0.8 }
}

/// El escritorio como lo deja macOS: desenfocado y con la luz frenada.
fn pintar(reparto: &Reparto) -> Pixels {
    let [ancho, alto] = MIDE.map(|m| (m / GRANO) as usize);
    let punto = |i: usize| (i as f32 + 0.5) * GRANO;
    // Solo en oscuro se le pone tope al blanco.
    let oscuro = reparto.tope.is_some();
    let crudo: Vec<f32> = (0..alto)
        .flat_map(|y| (0..ancho).map(move |x| de_muestra(punto(x), punto(y), oscuro)))
        .collect();
    let sigma = reparto.desenfoque / GRANO;
    let a_lo_ancho = desenfocar(&crudo, ancho, 1, sigma);
    let hecho = desenfocar(&a_lo_ancho, ancho, ancho, sigma);
    let rgba = hecho
        .iter()
        .flat_map(|v| {
            let [r, g, b] = reparto
                .escritorio([*v; 3])
                .map(|c| (c * 255.0).round() as u8);
            [r, g, b, 255]
        })
        .collect();
    Pixels::from_rgba(ancho as u32, alto as u32, rgba)
}

/// Una pasada del desenfoque, a lo ancho (`paso` 1) o a lo alto (`paso`, el ancho). En los bordes se repite el último,
/// como hace macOS.
fn desenfocar(de: &[f32], ancho: usize, paso: usize, sigma: f32) -> Vec<f32> {
    let alcance = (sigma * 3.0).ceil() as isize;
    let pesos: Vec<f32> = (-alcance..=alcance)
        .map(|d| (-0.5 * (d as f32 / sigma).powi(2)).exp())
        .collect();
    let total: f32 = pesos.iter().sum();
    let largo = if paso == 1 { ancho } else { de.len() / ancho };
    (0..de.len())
        .map(|i| {
            let aqui = if paso == 1 { i % ancho } else { i / ancho } as isize;
            let suma: f32 = (-alcance..=alcance)
                .zip(&pesos)
                .map(|(d, peso)| {
                    let alli = (aqui + d).clamp(0, largo as isize - 1);
                    peso * de[(i as isize + (alli - aqui) * paso as isize) as usize]
                })
                .sum();
            suma / total
        })
        .collect()
}

#[cfg(test)]
mod pruebas {
    use rune::tooling::{HeadlessStepper, HeadlessStepperConfig};

    use super::*;
    use crate::state::State;
    use crate::theme::Tema;

    const ANCHO: f32 = 1507.0;

    fn visor(tema: Tema) -> HeadlessStepper<State> {
        visor_de("biblioteca-adultos", tema)
    }

    fn visor_de(escena: &str, tema: Tema) -> HeadlessStepper<State> {
        let ajustes = HeadlessStepperConfig::default()
            .size(ANCHO, 856.0)
            .scene(escena)
            .gpu_timestamps(false);
        let mut visor = HeadlessStepper::new(crate::app_aislada(), ajustes).expect("visor");
        // Se midió con la ventana delante. Sin foco se esmerila más, y no se abre con él.
        visor.runtime_mut().window_focus(true);
        visor.update(|s, tx| {
            s.tema = tema;
            tx.instant();
        });
        visor.step_frames(60).expect("asentar");
        visor
    }

    /// Lo que se ve de una zona de la ventana: el valor del medio de cada color.
    fn zona(visor: &mut HeadlessStepper<State>, [x, y, w, h]: [f32; 4]) -> [u8; 3] {
        let (f, _) = visor.step_and_read_rgba().expect("fotograma");
        let escala = f.width as f32 / ANCHO;
        let en = |v: f32| (v * escala) as usize;
        std::array::from_fn(|canal| {
            let mut suyos: Vec<u8> = (en(y)..en(y + h))
                .flat_map(|fila| (en(x)..en(x + w)).map(move |col| (fila, col)))
                .map(|(fila, col)| f.bytes[(fila * f.width as usize + col) * 4 + canal])
                .collect();
            suyos.sort_unstable();
            suyos[suyos.len() / 2]
        })
    }

    /// Medido en la pantalla de un Mac, en sRGB, donde no hay nada escrito.
    #[test]
    fn se_parece_a_la_app_de_verdad() {
        const SE_NOTA: u8 = 6;
        poner_uno_de_muestra();
        let mut visor = visor(Tema::Oscuro);
        for (donde, zona_, medido) in [
            ("el lateral", [60.0, 490.0, 120.0, 40.0], [41, 43, 44]),
            (
                "la barra, a la izquierda",
                [250.0, 12.0, 280.0, 34.0],
                [43, 44, 45],
            ),
            (
                "el panel, arriba",
                [700.0, 200.0, 500.0, 90.0],
                [28, 31, 33],
            ),
            ("el panel", [500.0, 350.0, 900.0, 250.0], [24, 28, 30]),
        ] {
            let sale = zona(&mut visor, zona_);
            let lejos = (0..3)
                .map(|i| sale[i].abs_diff(medido[i]))
                .max()
                .expect("tres");
            assert!(
                lejos < SE_NOTA,
                "{donde}: sale {sale:?} y en la app es {medido:?}"
            );
        }
        // Y la barra de abajo, que es de vidrio y mira lo que tiene detrás.
        let mut con_barra = visor_de("asistente-consejo", Tema::Oscuro);
        let sale = zona(&mut con_barra, [1350.0, 810.0, 30.0, 20.0]);
        for (i, medido) in [51, 53, 56].into_iter().enumerate() {
            assert!(
                sale[i].abs_diff(medido) < SE_NOTA,
                "la barra de abajo: {sale:?}"
            );
        }
        // Y están los tres botones.
        for (x, rojo) in [(20.0, 243), (43.0, 253), (66.0, 31)] {
            assert!(zona(&mut visor, [x, 24.0, 6.0, 6.0])[0].abs_diff(rojo) < 2);
        }
        DE_MUESTRA.set(false);
    }

    /// Sin pedirlo no se pone nada: en la app lo de detrás es cosa de macOS.
    #[test]
    fn si_no_se_pide_no_hay_nada_de_muestra() {
        assert!(botones(55.0).is_none());
        let sale = zona(&mut visor(Tema::Oscuro), [60.0, 490.0, 120.0, 40.0]);
        assert!(sale[0] > 80, "sale {sale:?}, y Rune pone un gris claro");
    }

    #[test]
    fn el_desenfoque_no_aclara_ni_oscurece() {
        let liso = desenfocar(&[0.3; 60], 10, 1, 4.0);
        assert!(liso.iter().all(|v| (v - 0.3).abs() < 1e-5));
        let mut uno = vec![0.0; 400];
        uno[210] = 1.0;
        let hecho = desenfocar(&desenfocar(&uno, 20, 1, 1.0), 20, 20, 1.0);
        assert!((hecho.iter().sum::<f32>() - 1.0).abs() < 1e-3);
        assert!(hecho[210] > hecho[211] && (hecho[209] - hecho[211]).abs() < 1e-6);
        assert!((hecho[190] - hecho[230]).abs() < 1e-6);
    }
}
