//! La prenda que lleva todo el día: una sola, debajo de lo que coja en las manos, sin tapar su cara ni su melena. Cuál toca
//! se decide en `vestuario`.

use std::f32::consts::TAU;

use super::adornos::{self, Adorno, Capa, Ella, aro};
use super::trazo::{Forma, P, Trazo};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Traje {
    #[default]
    Suyo,
    /// Bufanda y manoplas.
    Abrigo,
    /// Una flor en el pelo.
    Verano,
    Lluvia,
    Dormir,
    Escafandra,
    Detective,
    Biblioteca,
    Taller,
    Cartera,
    Cascos,
    /// El de un día grande.
    Fiesta(Adorno),
}

impl Traje {
    /// ¿Cabe con lo que lleva ahora? Si no, se lo quita mientras.
    pub fn cabe_con(self, adorno: Adorno) -> bool {
        match self {
            Self::Suyo => true,
            Self::Abrigo | Self::Cascos => !adorno.al_cuello(),
            // La bola de cobre no deja sitio para nada más.
            Self::Escafandra => !adorno.en_la_cabeza() && !adorno.al_cuello(),
            _ => !adorno.en_la_cabeza(),
        }
    }
}

fn tela(cuerpo: f32, aire: f32) -> Forma {
    Forma {
        cuerpo,
        cresta: 1.15,
        ancho: 0.66,
        sombra: 1.0,
        aire,
    }
}

/// `k`, cuánto se lo ha puesto ya, de 0 a 1.
#[allow(
    clippy::too_many_lines,
    reason = "un dibujo por rama, y ninguna decide nada"
)]
pub fn vestir(z: &mut Trazo, que: Traje, k: f32, t: f32, capa: Capa, ella: &Ella<'_>) {
    if k <= 0.02 {
        return;
    }
    if let Traje::Fiesta(adorno) = que {
        adornos::dibujar(z, adorno, k, t, capa, ella);
        return;
    }
    if capa == Capa::Detras {
        return;
    }
    let todo = |_: P| 1.0;
    // Crece desde su sitio: lo de la cabeza, desde la coronilla; lo demás, desde el cuello.
    let ca: &dyn Fn(P) -> P = &|[x, y]: P| (ella.cabeza)([x * k, -0.5 + (y + 0.5) * k]);
    let cu: &dyn Fn(P) -> P = &|[x, y]: P| (ella.cuerpo)([x * k, 0.55 + (y - 0.55) * k]);
    let en = |p: &[P], por: &dyn Fn(P) -> P| p.iter().map(|q| por(*q)).collect::<Vec<P>>();
    match que {
        Traje::Suyo | Traje::Fiesta(_) => {}
        Traje::Dormir => {
            // Un gorro largo que le cae a un lado, con su bola y un remiendo.
            let c = 0.03 * (t * 1.1).sin();
            z.forma(
                &en(
                    &[
                        [-0.50, -0.40],
                        [-0.44, -0.68],
                        [-0.20, -0.90],
                        [0.12, -0.92],
                        [0.46, -0.76],
                        [0.72, -0.44 + c],
                        [0.80, -0.10 + c],
                        [0.70, -0.06 + c],
                        [0.58, -0.34 + c],
                        [0.50, -0.42],
                    ],
                    ca,
                ),
                tela(0.26, 1.4),
                todo,
            );
            z.forma(
                &en(
                    &[
                        [-0.55, -0.42],
                        [-0.28, -0.53],
                        [0.0, -0.56],
                        [0.28, -0.53],
                        [0.55, -0.42],
                        [0.53, -0.29],
                        [0.27, -0.40],
                        [0.0, -0.43],
                        [-0.27, -0.40],
                        [-0.53, -0.29],
                    ],
                    ca,
                ),
                tela(0.52, 1.4),
                todo,
            );
            z.forma(
                &en(&aro([0.755, 0.0 + c], [0.085, 0.085], 14), ca),
                tela(0.60, 1.4),
                todo,
            );
            for (a, b) in [
                ([-0.34, -0.60], [-0.12, -0.84]),
                ([-0.06, -0.60], [0.16, -0.84]),
                ([0.22, -0.60], [0.44, -0.72]),
            ] {
                z.linea(&en(&[a, b], ca), 1.1, 0.55, false);
            }
        }
        Traje::Escafandra => {
            // De buzo antiguo: la bola de cobre, abierta por delante, con su cuello de tuercas y la válvula.
            // La bola entera, en gajos, y el hueco de la ventana sin tocar: por él se la ve.
            let n = 28;
            let fuera = |i: usize| {
                let a = i as f32 / n as f32 * TAU;
                [0.74 * a.cos(), -0.09 + 0.70 * a.sin()]
            };
            let dentro = |i: usize| {
                let a = i as f32 / n as f32 * TAU;
                [0.50 * a.cos(), 0.03 + 0.46 * a.sin()]
            };
            let mut anillo: Vec<P> = (0..=n).map(fuera).collect();
            anillo.extend((0..=n).rev().map(dentro));
            z.forma(
                &en(&anillo, ca),
                Forma {
                    cuerpo: 0.17,
                    cresta: 0.0,
                    ancho: 0.5,
                    sombra: 0.0,
                    aire: 0.0,
                },
                todo,
            );
            let mut b = en(&(0..n).map(fuera).collect::<Vec<_>>(), ca);
            b.push(b[0]);
            z.linea(&b, 1.5, 0.9, false);
            let mut b = en(&(0..n).map(dentro).collect::<Vec<_>>(), ca);
            b.push(b[0]);
            z.linea(&b, 1.5, 0.9, false);
            for i in 0..8 {
                let a = (i as f32 + 0.5) / 8.0 * TAU;
                z.mancha(
                    ca([0.62 * a.cos(), -0.03 + 0.58 * a.sin()]),
                    [0.034, 0.034],
                    1.5,
                );
            }
            z.forma(
                &en(
                    &[
                        [-0.50, 0.49],
                        [-0.24, 0.56],
                        [0.24, 0.56],
                        [0.50, 0.49],
                        [0.56, 0.62],
                        [0.28, 0.72],
                        [-0.28, 0.72],
                        [-0.56, 0.62],
                    ],
                    cu,
                ),
                tela(0.42, 1.2),
                todo,
            );
            for x in [-0.40, -0.20, 0.0, 0.20, 0.40_f32] {
                z.mancha(cu([x, 0.645 - 0.10 * x * x * 2.0]), [0.028, 0.028], 0.0);
            }
            z.forma(
                &en(&aro([0.70, 0.04], [0.075, 0.12], 12), ca),
                tela(0.55, 1.2),
                todo,
            );
        }
        Traje::Detective => {
            // Gorra de dos viseras, con sus orejeras atadas arriba.
            z.forma(
                &en(
                    &[
                        [-0.50, -0.40],
                        [-0.47, -0.66],
                        [-0.24, -0.86],
                        [0.0, -0.91],
                        [0.24, -0.86],
                        [0.47, -0.66],
                        [0.50, -0.40],
                        [0.0, -0.50],
                    ],
                    ca,
                ),
                tela(0.28, 1.4),
                todo,
            );
            z.forma(
                &en(
                    &[
                        [-0.44, -0.46],
                        [0.0, -0.54],
                        [0.44, -0.46],
                        [0.40, -0.27],
                        [0.0, -0.33],
                        [-0.40, -0.27],
                    ],
                    ca,
                ),
                tela(0.50, 1.4),
                todo,
            );
            z.forma(
                &en(
                    &[[0.44, -0.50], [0.76, -0.36], [0.80, -0.27], [0.52, -0.31]],
                    ca,
                ),
                tela(0.50, 1.2),
                todo,
            );
            z.forma(
                &en(
                    &[
                        [-0.44, -0.50],
                        [-0.76, -0.36],
                        [-0.80, -0.27],
                        [-0.52, -0.31],
                    ],
                    ca,
                ),
                tela(0.50, 1.2),
                todo,
            );
            for x in [-0.24, 0.0, 0.24_f32] {
                z.linea(&en(&[[x, -0.53], [x * 0.55, -0.90]], ca), 0.95, 0.5, false);
            }
            z.linea(
                &en(&[[-0.46, -0.62], [0.0, -0.71], [0.46, -0.62]], ca),
                0.95,
                0.5,
                false,
            );
            z.forma(
                &en(&[[0.0, -0.91], [-0.17, -1.0], [-0.17, -0.84]], ca),
                tela(0.62, 1.2),
                todo,
            );
            z.forma(
                &en(&[[0.0, -0.91], [0.17, -1.0], [0.17, -0.84]], ca),
                tela(0.62, 1.2),
                todo,
            );
        }
        Traje::Biblioteca => {
            // Un lápiz atravesado en el moño y las gafas caídas en la nariz.
            z.linea(&en(&[[-0.34, -0.60], [0.40, -0.90]], ca), 1.6, 1.15, false);
            z.forma(
                &en(&[[0.38, -0.925], [0.50, -0.94], [0.415, -0.855]], ca),
                tela(0.95, 1.0),
                todo,
            );
            z.mancha(ca([-0.36, -0.592]), [0.045, 0.04], 1.4);
            adornos::dibujar(z, Adorno::Gafas, k, t, Capa::Delante, ella);
        }
        Traje::Taller => {
            // Las gafas de taller subidas a la frente, con su goma.
            z.linea(
                &en(
                    &[
                        [-0.56, -0.26],
                        [-0.40, -0.40],
                        [0.0, -0.47],
                        [0.40, -0.40],
                        [0.56, -0.26],
                    ],
                    ca,
                ),
                1.4,
                1.3,
                false,
            );
            for l in [-1.0, 1.0_f32] {
                z.forma(
                    &en(&aro([l * 0.185, -0.43], [0.165, 0.135], 18), ca),
                    tela(0.12, 1.6),
                    todo,
                );
                let mut b = en(&aro([l * 0.185, -0.43], [0.115, 0.088], 16), ca);
                b.push(b[0]);
                z.linea(&b, 1.2, 0.55, false);
                z.linea(
                    &en(&[[l * 0.185 - 0.05, -0.40], [l * 0.185 + 0.03, -0.475]], ca),
                    1.4,
                    0.6,
                    false,
                );
            }
        }
        Traje::Cartera => {
            // Gorra de plato con su chapa, y la bandolera con una carta que asoma.
            z.forma(
                &en(
                    &[
                        [-0.56, -0.62],
                        [-0.38, -0.84],
                        [0.0, -0.92],
                        [0.38, -0.84],
                        [0.56, -0.62],
                        [0.44, -0.53],
                        [0.0, -0.61],
                        [-0.44, -0.53],
                    ],
                    ca,
                ),
                tela(0.28, 1.4),
                todo,
            );
            z.forma(
                &en(
                    &[
                        [-0.44, -0.55],
                        [0.0, -0.63],
                        [0.44, -0.55],
                        [0.44, -0.42],
                        [0.0, -0.49],
                        [-0.44, -0.42],
                    ],
                    ca,
                ),
                tela(0.60, 1.4),
                todo,
            );
            z.forma(
                &en(
                    &[
                        [-0.40, -0.44],
                        [0.0, -0.51],
                        [0.40, -0.44],
                        [0.30, -0.31],
                        [0.0, -0.345],
                        [-0.30, -0.31],
                    ],
                    ca,
                ),
                tela(0.95, 1.4),
                todo,
            );
            z.mancha(ca([0.0, -0.735]), [0.075, 0.055], 0.0);
            z.linea(
                &en(&[[-0.05, -0.74], [0.0, -0.715], [0.05, -0.74]], ca),
                1.4,
                0.55,
                false,
            );
            z.linea(
                &en(&[[-0.15, 0.42], [0.10, 0.62], [0.36, 0.82]], cu),
                1.5,
                1.2,
                false,
            );
            z.forma(
                &en(
                    &[[0.30, 0.74], [0.48, 0.70], [0.50, 0.80], [0.32, 0.84]],
                    cu,
                ),
                tela(0.06, 1.4),
                todo,
            );
            z.forma(
                &en(
                    &[[0.24, 0.80], [0.60, 0.76], [0.64, 1.02], [0.28, 1.06]],
                    cu,
                ),
                tela(0.34, 1.4),
                todo,
            );
            z.linea(
                &en(&[[0.25, 0.81], [0.45, 0.93], [0.61, 0.77]], cu),
                1.3,
                0.6,
                false,
            );
        }
        Traje::Cascos => {
            // Al cuello, para cuando no suena nada.
            z.linea(
                &en(
                    &[
                        [-0.31, 0.49],
                        [-0.24, 0.60],
                        [0.0, 0.645],
                        [0.24, 0.60],
                        [0.31, 0.49],
                    ],
                    cu,
                ),
                1.5,
                1.2,
                false,
            );
            for l in [-1.0, 1.0_f32] {
                z.forma(
                    &en(&aro([l * 0.30, 0.47], [0.085, 0.115], 16), cu),
                    tela(0.58, 1.5),
                    todo,
                );
                z.mancha(cu([l * 0.30, 0.47]), [0.03, 0.05], 0.05);
            }
        }
        Traje::Verano => {
            // Una flor de hibisco en el pelo.
            let c = [0.42, -0.42_f32];
            for i in 0..5 {
                let a = i as f32 / 5.0 * TAU - 0.3;
                z.forma(
                    &en(
                        &aro(
                            [c[0] + 0.135 * a.cos(), c[1] + 0.135 * a.sin()],
                            [0.105, 0.105],
                            14,
                        ),
                        ca,
                    ),
                    tela(0.10, 1.8),
                    todo,
                );
            }
            z.forma(&en(&aro(c, [0.062, 0.062], 12), ca), tela(1.2, 1.6), todo);
        }
        Traje::Lluvia => {
            // Gorro de marinero de lluvia, con el ala caída por detrás.
            z.forma(
                &en(
                    &[
                        [-0.42, -0.46],
                        [-0.38, -0.74],
                        [-0.18, -0.89],
                        [0.18, -0.89],
                        [0.38, -0.74],
                        [0.42, -0.46],
                        [0.0, -0.52],
                    ],
                    ca,
                ),
                tela(0.30, 1.4),
                todo,
            );
            z.forma(
                &en(
                    &[
                        [-0.42, -0.50],
                        [0.0, -0.56],
                        [0.42, -0.50],
                        [0.66, -0.22],
                        [0.72, 0.02],
                        [0.52, -0.16],
                        [0.26, -0.33],
                        [0.0, -0.37],
                        [-0.26, -0.33],
                        [-0.52, -0.16],
                        [-0.72, 0.02],
                        [-0.66, -0.22],
                    ],
                    ca,
                ),
                tela(0.48, 1.4),
                todo,
            );
            z.linea(&en(&[[-0.14, -0.88], [-0.17, -0.57]], ca), 1.0, 0.5, false);
            z.linea(&en(&[[0.14, -0.88], [0.17, -0.57]], ca), 1.0, 0.5, false);
        }
        Traje::Abrigo => {
            // Dos vueltas al cuello, un cabo con flecos por delante, y las manoplas.
            z.forma(
                &en(
                    &[
                        [-0.12, 0.54],
                        [0.13, 0.52],
                        [0.20, 0.74],
                        [0.24, 0.96],
                        [-0.04, 0.99],
                        [-0.07, 0.76],
                    ],
                    cu,
                ),
                tela(0.78, 1.7),
                todo,
            );
            for y in [0.72, 0.84_f32] {
                z.linea(
                    &en(
                        &[[-0.05 + 0.02 * (y - 0.7), y + 0.012], [0.21, y - 0.012]],
                        cu,
                    ),
                    0.1,
                    1.0,
                    false,
                );
            }
            for x in [0.0, 0.07, 0.14, 0.21_f32] {
                z.linea(
                    &en(&[[x, 0.985 - 0.09 * x], [x + 0.008, 1.05 - 0.09 * x]], cu),
                    1.3,
                    0.6,
                    false,
                );
            }
            z.forma(
                &en(
                    &[
                        [-0.36, 0.44],
                        [-0.18, 0.51],
                        [0.0, 0.53],
                        [0.18, 0.51],
                        [0.36, 0.44],
                        [0.37, 0.55],
                        [0.20, 0.64],
                        [0.0, 0.665],
                        [-0.20, 0.64],
                        [-0.37, 0.55],
                    ],
                    cu,
                ),
                tela(0.95, 1.8),
                todo,
            );
            z.forma(
                &en(
                    &[
                        [-0.31, 0.35],
                        [-0.16, 0.42],
                        [0.0, 0.44],
                        [0.16, 0.42],
                        [0.31, 0.35],
                        [0.34, 0.45],
                        [0.18, 0.525],
                        [0.0, 0.545],
                        [-0.18, 0.525],
                        [-0.34, 0.45],
                    ],
                    cu,
                ),
                tela(0.70, 1.7),
                todo,
            );
            for ([x, y], l) in [(ella.mano, -1.0), (ella.otra, 1.0_f32)] {
                z.forma(
                    &aro([x + l * 0.09 * k, y + 0.005], [0.05 * k, 0.055 * k], 10),
                    tela(0.62, 1.2),
                    todo,
                );
                z.forma(
                    &aro([x, y - 0.02], [0.115 * k, 0.12 * k], 14),
                    tela(0.62, 1.4),
                    todo,
                );
                z.linea(
                    &[[x - 0.10 * k, y + 0.115 * k], [x + 0.10 * k, y + 0.115 * k]],
                    1.5,
                    1.2,
                    false,
                );
            }
        }
    }
}
