//! Más cosas que Undine se pone o saca. Las mismas crestas que `adornos`, que le pasa aquí lo que no es suyo.

use std::f32::consts::{PI, TAU};

use super::adornos::{Adorno, Capa, Ella, aro, corazon, destello, estrella, sube, trazo, vueltas};
use super::trazo::{P, Trazo, suave};

/// Un número entre 0 y 1 que siempre es el mismo para `i`.
fn azar(i: usize, k: f32) -> f32 {
    ((i as f32 * 12.9898 + k * 78.233).sin() * 43_758.547)
        .fract()
        .abs()
}

fn gira([x, y]: P, a: f32) -> P {
    let (s, c) = a.sin_cos();
    [x * c - y * s, x * s + y * c]
}

/// Una nota de música.
fn nota(z: &mut Trazo, [x, y]: P, r: f32, fuerza: f32) {
    z.mancha([x, y], [0.036 * r, 0.028 * r], 1.2 * fuerza);
    z.linea(
        &[
            [x + 0.030 * r, y],
            [x + 0.030 * r, y - 0.13 * r],
            [x + 0.085 * r, y - 0.10 * r],
        ],
        1.05 * fuerza,
        0.5,
        false,
    );
}

/// Un copo o un pétalo: una hoja pequeña, girada.
fn hoja(z: &mut Trazo, [x, y]: P, [largo, ancho]: P, giro: f32, cuerpo: f32) {
    let p = [
        [-largo, 0.0],
        [-largo * 0.2, -ancho],
        [largo, 0.0],
        [-largo * 0.2, ancho],
    ]
    .map(|q| {
        let [a, b] = gira(q, giro);
        [x + a, y + b]
    });
    z.forma(&p, trazo(cuerpo, 1.0), |_| 1.0);
}

/// Una cola: gruesa donde nace y en punta al final.
fn cola(z: &mut Trazo, eje: &[P], grueso: f32, cuerpo: f32) {
    let n = eje.len() - 1;
    let lado = |i: usize, l: f32| {
        let (a, b) = (eje[i.saturating_sub(1)], eje[(i + 1).min(n)]);
        let largo = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-4);
        let g = l * grueso * (1.0 - 0.86 * i as f32 / n as f32);
        [
            eje[i][0] - (b[1] - a[1]) / largo * g,
            eje[i][1] + (b[0] - a[0]) / largo * g,
        ]
    };
    let mut p: Vec<P> = (0..=n).map(|i| lado(i, 1.0)).collect();
    p.extend((0..=n).rev().map(|i| lado(i, -1.0)));
    z.forma(&p, trazo(cuerpo, 1.2), |_| 1.0);
}

/// `k`, cuánto ha salido, de 0 a 1.
#[allow(
    clippy::too_many_lines,
    reason = "un dibujo por rama, y ninguna decide nada"
)]
pub fn dibujar(z: &mut Trazo, que: Adorno, k: f32, t: f32, capa: Capa, ella: &Ella<'_>) {
    let Ella {
        mano,
        otra,
        cabeza,
        cuerpo,
    } = *ella;
    let todo = |_: P| 1.0;
    let con =
        |puntos: &[P], por: &dyn Fn(P) -> P| puntos.iter().map(|p| por(*p)).collect::<Vec<P>>();
    let crece = |[cx, cy]: P| move |[x, y]: P| [cx + (x - cx) * k, cy + (y - cy) * k];
    // Algo que cuelga de la mano: se dibuja alrededor de cero.
    let en_mano = |[x, y]: P| [mano[0] + x * k, mano[1] + y * k];
    let delante = capa == Capa::Delante;
    match que {
        Adorno::Parche if delante => {
            let por = |p: P| cabeza(crece([0.0, -0.2])(p));
            // El pañuelo, con su nudo al viento.
            z.forma(
                &con(
                    &[
                        [-0.57, -0.24],
                        [-0.50, -0.50],
                        [-0.24, -0.66],
                        [0.06, -0.69],
                        [0.34, -0.60],
                        [0.55, -0.38],
                        [0.58, -0.22],
                        [0.30, -0.27],
                        [0.0, -0.29],
                        [-0.30, -0.27],
                    ],
                    &por,
                ),
                trazo(0.52, 1.6),
                todo,
            );
            for [x, y] in [[-0.32, -0.42], [-0.06, -0.52], [0.22, -0.46], [0.42, -0.34]] {
                z.mancha(por([x, y]), [0.030, 0.030], 0.0);
            }
            for i in 0..2 {
                let i = i as f32;
                let cola: Vec<P> = (0..5)
                    .map(|j| {
                        let s = j as f32 / 4.0;
                        por([
                            0.57 + 0.36 * s,
                            -0.26 + 0.16 * i * s + 0.05 * (s * 4.0 - t * 3.6 + i).sin() * s,
                        ])
                    })
                    .collect();
                z.linea(&cola, 1.2, 1.1, true);
            }
            z.linea(
                &con(&[[-0.40, -0.18], [-0.05, -0.02], [0.10, 0.04]], &por),
                1.1,
                0.55,
                false,
            );
            z.linea(&con(&[[0.27, 0.05], [0.47, -0.06]], &por), 1.1, 0.55, false);
            z.forma(
                &con(&aro([0.182, 0.085], [0.118, 0.125], 12), &por),
                trazo(1.25, 1.2),
                todo,
            );
            z.mancha(por([0.145, 0.035]), [0.024, 0.018], 0.2);
        }
        Adorno::Corona => {
            if delante {
                let por = |p: P| cabeza(crece([0.0, -0.58])(p));
                z.forma(
                    &con(
                        &[
                            [-0.32, -0.56],
                            [-0.36, -0.70],
                            [-0.41, -0.93],
                            [-0.30, -0.80],
                            [-0.19, -0.74],
                            [-0.10, -0.86],
                            [0.0, -1.03],
                            [0.10, -0.86],
                            [0.19, -0.74],
                            [0.30, -0.80],
                            [0.41, -0.93],
                            [0.36, -0.70],
                            [0.32, -0.56],
                            [0.0, -0.61],
                        ],
                        &por,
                    ),
                    trazo(0.34, 1.8),
                    todo,
                );
                for [x, y, r] in [
                    [-0.20, -0.655, 0.026],
                    [0.0, -0.70, 0.038],
                    [0.20, -0.655, 0.026],
                ] {
                    z.mancha(por([x, y]), [r, r * 1.2], 1.35);
                    z.mancha(por([x - r * 0.3, y - r * 0.4]), [r * 0.3, r * 0.3], 0.0);
                }
                for (i, [x, y]) in [[-0.41, -0.95], [0.0, -1.0], [0.41, -0.95]]
                    .into_iter()
                    .enumerate()
                {
                    let ve = (t * 1.8 + i as f32 * 2.1).sin().max(0.0);
                    destello(z, por([x, y]), 0.09 * ve, 1.2 * ve * k);
                }
            }
        }
        Adorno::Capa => {
            if delante {
                // El antifaz: una banda que rodea cada ojo, con las puntas hacia arriba.
                for l in [-1.0, 1.0] {
                    let fuera = [
                        [0.0, 0.020],
                        [0.110, -0.105],
                        [0.300, -0.115],
                        [0.480, -0.215],
                        [0.400, 0.060],
                        [0.310, 0.240],
                        [0.150, 0.262],
                        [0.035, 0.150],
                        [0.0, 0.100],
                    ];
                    let dentro = (0..=10).map(|i| {
                        let a = PI + TAU * i as f32 / 10.0;
                        [0.182 + 0.112 * a.cos(), 0.082 - 0.128 * a.sin()]
                    });
                    let banda: Vec<P> = fuera
                        .into_iter()
                        .chain(dentro)
                        .map(|[x, y]| cabeza([l * x, y]))
                        .collect();
                    z.forma(&banda, trazo(0.80 * k, 1.0), |_| k);
                }
                // Su emblema: una gota.
                let [x, y] = cuerpo([0.0, 0.52]);
                z.forma(
                    &[
                        [x, y - 0.085 * k],
                        [x + 0.050 * k, y + 0.010 * k],
                        [x, y + 0.055 * k],
                        [x - 0.050 * k, y + 0.010 * k],
                    ],
                    trazo(1.1, 1.0),
                    todo,
                );
            } else {
                let borde: Vec<P> = (0..=8)
                    .map(|i| {
                        let s = i as f32 / 8.0;
                        cuerpo([
                            (-1.18 + 2.05 * s) * k,
                            1.02 + 0.10 * (s * 11.0 - t * 3.0).sin() - 0.10 * (s - 0.5).abs(),
                        ])
                    })
                    .collect();
                let mut capa = vec![
                    cuerpo([0.20, 0.40]),
                    cuerpo([0.0, 0.36]),
                    cuerpo([-0.20, 0.40]),
                ];
                capa.push(cuerpo([-0.62 * k, 0.66 + 0.03 * (t * 3.0).sin()]));
                capa.extend(borde);
                capa.push(cuerpo([0.56 * k, 0.66 + 0.03 * (t * 3.0 + 1.0).sin()]));
                z.forma(&capa, trazo(0.42, 1.8), todo);
                for i in 0..4 {
                    let x = -0.75 + 0.42 * i as f32;
                    z.linea(
                        &con(
                            &[
                                [x * 0.25, 0.48],
                                [x * 0.70, 0.74],
                                [x, 0.98 + 0.05 * (t * 3.0 - x * 5.0).sin()],
                            ],
                            cuerpo,
                        ),
                        0.8 * k,
                        0.6,
                        true,
                    );
                }
            }
        }
        Adorno::Petalos => {
            let (de, a) = if delante { (12, 18) } else { (0, 12) };
            for i in de..a {
                let s = (vueltas(t, 5.0 + (i % 4) as f32) + azar(i, 3.0)).fract();
                let x = -1.45 + 2.7 * azar(i, 1.0) + 0.34 * s + 0.10 * (t * 1.1 + i as f32).sin();
                hoja(
                    z,
                    [x, -1.05 + 2.15 * s],
                    [
                        0.062 * k,
                        0.034 * k * (0.35 + 0.65 * (t * 1.7 + i as f32).sin().abs()),
                    ],
                    t * 0.8 + i as f32,
                    0.75 * (s * PI).sin(),
                );
            }
        }
        Adorno::Antena if delante => {
            for l in [-1.0, 1.0] {
                let mueve = 0.03 * (t * 2.6 + l).sin();
                let punta = cabeza([l * (0.30 + 0.24 * k) + mueve, -0.60 - 0.36 * k]);
                z.linea(
                    &[cabeza([l * 0.28, -0.52]), cabeza([l * 0.36, -0.74]), punta],
                    1.25,
                    0.62,
                    false,
                );
                let late = if (vueltas(t, 25.0) + 0.25 * l).rem_euclid(1.0) < 0.5 {
                    1.0
                } else {
                    0.3
                };
                z.forma(
                    &aro(punta, [0.058 * k, 0.058 * k], 9),
                    trazo(late, 1.0),
                    todo,
                );
                // Las orejas, atornilladas.
                let c = cabeza([l * 0.55, 0.06]);
                z.forma(&aro(c, [0.075 * k, 0.120 * k], 12), trazo(0.45, 1.4), todo);
                z.linea(
                    &[[c[0], c[1] - 0.055 * k], [c[0], c[1] + 0.055 * k]],
                    1.2 * k,
                    0.6,
                    false,
                );
            }
            // Lo que calcula, en cuadros.
            for i in 0..6 {
                let ([x, y], ve) = sube(i + 40, t, 0.7);
                let [x, y] = [x * 0.5 + if i % 2 == 0 { 0.92 } else { -1.02 }, y];
                let r = 0.030 * ve * k;
                z.linea(
                    &[
                        [x - r, y - r],
                        [x + r, y - r],
                        [x + r, y + r],
                        [x - r, y + r],
                        [x - r, y - r],
                    ],
                    1.1 * ve * k,
                    0.5,
                    false,
                );
            }
        }
        Adorno::Matraz if delante => {
            let ladea = 0.16 * (t * 1.6).sin();
            let por = |p: P| en_mano(gira([p[0], p[1] - 0.02], ladea));
            z.forma(
                &con(
                    &[
                        [-0.045, -0.36],
                        [0.045, -0.36],
                        [0.045, -0.22],
                        [0.155, -0.02],
                        [0.130, 0.045],
                        [-0.130, 0.045],
                        [-0.155, -0.02],
                        [-0.045, -0.22],
                    ],
                    &por,
                ),
                trazo(0.08, 1.6),
                todo,
            );
            // Dentro, agua que sigue a nivel.
            z.forma(
                &con(
                    &[
                        gira([-0.115, -0.085], -ladea),
                        [0.0, -0.095 + 0.012 * (t * 4.0).sin()],
                        gira([0.115, -0.085], -ladea),
                        [0.118, 0.020],
                        [-0.118, 0.020],
                    ],
                    &por,
                ),
                trazo(0.85, 0.0),
                todo,
            );
            z.linea(
                &con(&[[-0.070, -0.365], [0.070, -0.365]], &por),
                1.3,
                0.8,
                false,
            );
            for i in 0..7 {
                let s = (vueltas(t, 24.0) + azar(i, 2.0)).fract();
                let r = (0.018 + 0.026 * azar(i, 4.0)) * (s * PI).sin();
                let [x, y] = por([
                    0.10 * (azar(i, 5.0) - 0.5) * (1.0 + 3.0 * s),
                    -0.40 - 0.42 * s,
                ]);
                z.forma(&aro([x, y], [r * k, r * k], 8), trazo(0.10, 0.4), todo);
            }
        }
        Adorno::Mariposas => {
            for i in 0..3 {
                if delante == (i == 1) {
                    continue;
                }
                let f = i as f32 * 2.1;
                let [x, y] = [
                    [0.98, -0.30][0] * (t * 0.5 + f).cos() + 0.10,
                    -0.34 + 0.34 * (t * 0.9 + f).sin() + 0.04 * (t * 5.0 + f).sin(),
                ];
                let bate = 0.25 + 0.75 * (t * 6.0 + f).sin().abs();
                let r = 0.165 * k;
                for l in [-1.0, 1.0] {
                    let ala = [
                        [0.0, 0.0],
                        [l * 0.55 * bate, -0.95],
                        [l * 1.05 * bate, -0.72],
                        [l * 0.80 * bate, -0.05],
                        [l * 0.86 * bate, 0.50],
                        [l * 0.42 * bate, 0.62],
                    ]
                    .map(|[a, b]| [x + a * r, y + b * r]);
                    z.forma(&ala, trazo(0.42, 1.0), todo);
                }
                z.linea(&[[x, y - 0.5 * r], [x, y + 0.6 * r]], 1.3 * k, 0.6, false);
            }
        }
        Adorno::Gatito if delante => {
            // Un gato de agua que ha venido a verla.
            let [ox, oy] = [0.86, 1.14 - 0.02 * (t * 1.4).sin()];
            let por = |[x, y]: P| [ox + x * k, oy + (y - 0.02) * k];
            let rabo: Vec<P> = (0..7)
                .map(|i| {
                    let s = i as f32 / 6.0;
                    por([
                        0.17 + 0.20 * s + 0.07 * (t * 1.8 - s * 2.6).sin() * s,
                        -0.06 - 0.36 * s,
                    ])
                })
                .collect();
            cola(z, &rabo, 0.050 * k, 0.26);
            z.forma(
                &con(
                    &[
                        [-0.17, 0.0],
                        [-0.18, -0.16],
                        [-0.10, -0.30],
                        [0.06, -0.30],
                        [0.17, -0.18],
                        [0.20, 0.0],
                    ],
                    &por,
                ),
                trazo(0.26, 1.4),
                todo,
            );
            let mira = 0.02 * (t * 0.7).sin();
            z.forma(
                &con(
                    &[
                        [-0.205, -0.40],
                        [-0.205, -0.62],
                        [-0.095, -0.54],
                        [0.015, -0.54],
                        [0.125, -0.62],
                        [0.125, -0.40],
                        [0.055, -0.27],
                        [-0.135, -0.27],
                    ],
                    &por,
                ),
                trazo(0.16, 1.4),
                todo,
            );
            let cierra = vueltas(t, 16.0).fract() < 0.06;
            for l in [-1.0, 1.0] {
                let c = por([-0.04 + l * 0.072 + mira, -0.415]);
                z.mancha(c, [0.024 * k, if cierra { 0.006 } else { 0.034 * k }], 1.3);
                for j in 0..2 {
                    let j = j as f32;
                    z.linea(
                        &con(
                            &[
                                [-0.04 + l * 0.11, -0.352 + 0.022 * j],
                                [-0.04 + l * 0.235, -0.372 + 0.045 * j],
                            ],
                            &por,
                        ),
                        0.8,
                        0.36,
                        true,
                    );
                }
            }
            z.linea(
                &con(
                    &[
                        [-0.085, -0.345],
                        [-0.062, -0.328],
                        [-0.04, -0.345],
                        [-0.018, -0.328],
                        [0.005, -0.345],
                    ],
                    &por,
                ),
                1.1,
                0.42,
                false,
            );
        }
        Adorno::Capucha => {
            if delante {
                // La capucha de dinosaurio, con sus dientes y sus púas.
                let por = |p: P| cabeza(crece([0.0, -0.1])(p));
                let mut fuera: Vec<P> = vec![];
                for i in 0..=12 {
                    let a = PI * (1.06 - 1.12 * i as f32 / 12.0);
                    fuera.push([0.66 * a.cos(), -0.06 - 0.72 * a.sin()]);
                }
                let dentro = (0..=10).map(|i| {
                    let a = PI * (-0.02 + 1.04 * i as f32 / 10.0);
                    [0.47 * a.cos(), -0.01 - 0.36 * a.sin()]
                });
                let mut capucha = fuera.clone();
                capucha.extend(dentro);
                z.forma(&con(&capucha, &por), trazo(0.36, 1.8), todo);
                for i in 0..7 {
                    let x = -0.36 + 0.12 * i as f32;
                    let y = -0.37 * (1.0 - (x / 0.50).powi(2)).max(0.0).sqrt();
                    z.forma(
                        &con(
                            &[[x - 0.05, y - 0.01], [x + 0.05, y - 0.01], [x, y + 0.095]],
                            &por,
                        ),
                        trazo(0.0, 1.0),
                        todo,
                    );
                }
                for l in [-1.0, 1.0] {
                    z.mancha(por([l * 0.24, -0.60]), [0.048, 0.056], 1.3);
                    z.mancha(por([l * 0.24 - 0.012, -0.622]), [0.014, 0.014], 0.0);
                }
            } else {
                for i in 0..5 {
                    let a = PI * (0.28 + 0.15 * i as f32);
                    let (s, c) = a.sin_cos();
                    let q = |r: f32, d: f32| {
                        cabeza([
                            (r * c - d * s) * (0.9 + 0.1 * k),
                            -0.06 - (r * s + d * c) * (0.9 + 0.1 * k),
                        ])
                    };
                    z.forma(
                        &[q(0.66, -0.13), q(0.66 + 0.24 * k, 0.0), q(0.66, 0.13)],
                        trazo(0.7, 1.2),
                        todo,
                    );
                }
                let rabo: Vec<P> = (0..8)
                    .map(|i| {
                        let s = i as f32 / 7.0;
                        [
                            -0.35 - 0.95 * s * k,
                            0.98 - 0.42 * s * s + 0.10 * (t * 1.9 - s * 3.0).sin() * s,
                        ]
                    })
                    .collect();
                cola(z, &rabo, 0.15 * k, 0.36);
                for (i, [x, y]) in rabo.iter().enumerate().take(6).skip(1) {
                    let r = 0.10 - 0.012 * i as f32;
                    z.forma(
                        &[
                            [x - r * 0.7, y - 0.05],
                            [x - 0.02, y - 0.05 - r * 1.5],
                            [x + r * 0.7, y - 0.05],
                        ],
                        trazo(0.7, 1.0),
                        todo,
                    );
                }
            }
        }
        Adorno::Mapa if delante => {
            let por = |p: P| cuerpo(crece([0.0, 0.82])(p));
            let dobla = 0.012 * (t * 1.7).sin();
            z.forma(
                &con(
                    &[
                        [-0.42, 0.63],
                        [-0.21, 0.665 + dobla],
                        [0.0, 0.63],
                        [0.21, 0.665 - dobla],
                        [0.42, 0.63],
                        [0.43, 0.95],
                        [0.21, 0.985],
                        [0.0, 0.95],
                        [-0.21, 0.985],
                        [-0.43, 0.95],
                    ],
                    &por,
                ),
                trazo(0.12, 1.4),
                todo,
            );
            for x in [-0.21, 0.0, 0.21] {
                let y = if x == 0.0 { 0.64 } else { 0.675 };
                z.linea(&con(&[[x, y], [x, y + 0.30]], &por), 0.7, 0.45, false);
            }
            // El camino, a pasitos, hasta la equis.
            let anda = vueltas(t, 9.0).fract();
            for i in 0..9 {
                let s = i as f32 / 8.0;
                if s > anda * 1.35 {
                    break;
                }
                z.mancha(
                    por([-0.32 + 0.56 * s, 0.86 - 0.10 * (s * 5.0).sin()]),
                    [0.014, 0.012],
                    1.25,
                );
            }
            for l in [-1.0, 1.0] {
                z.linea(
                    &con(
                        &[
                            [0.30 - 0.035, 0.80 - l * 0.035],
                            [0.30 + 0.035, 0.80 + l * 0.035],
                        ],
                        &por,
                    ),
                    1.3,
                    0.66,
                    false,
                );
            }
        }
        Adorno::Flotador => {
            let mece = 0.018 * (t * 1.6).sin();
            let c = cuerpo([0.0, 0.86 + mece]);
            if delante {
                // Medio flotador por delante; el otro medio queda detrás de ella.
                let mut medio: Vec<P> = (0..=10)
                    .map(|i| {
                        let a = PI * i as f32 / 10.0;
                        [c[0] + 0.56 * k * a.cos(), c[1] + 0.20 * k * a.sin()]
                    })
                    .collect();
                medio.extend((0..=10).rev().map(|i| {
                    let a = PI * i as f32 / 10.0;
                    [c[0] + 0.36 * k * a.cos(), c[1] - 0.03 + 0.09 * k * a.sin()]
                }));
                z.forma(&medio, trazo(0.18, 1.6), todo);
                for i in 0..4 {
                    let a = PI * (0.16 + 0.22 * i as f32);
                    z.linea(
                        &[
                            [c[0] + 0.37 * k * a.cos(), c[1] - 0.02 + 0.10 * k * a.sin()],
                            [c[0] + 0.55 * k * a.cos(), c[1] + 0.19 * k * a.sin()],
                        ],
                        1.1,
                        1.6,
                        false,
                    );
                }
                // La cabeza del pato.
                let p = |[x, y]: P| [c[0] + (0.52 + x) * k, c[1] + (y - 0.10) * k];
                z.forma(
                    &con(
                        &[
                            [-0.06, 0.06],
                            [-0.05, -0.10],
                            [-0.10, -0.24],
                            [0.0, -0.36],
                            [0.12, -0.30],
                            [0.13, -0.18],
                            [0.07, -0.08],
                            [0.10, 0.06],
                        ],
                        &p,
                    ),
                    trazo(0.20, 1.4),
                    todo,
                );
                z.forma(
                    &con(&[[0.12, -0.25], [0.25, -0.22], [0.12, -0.17]], &p),
                    trazo(0.95, 1.0),
                    todo,
                );
                z.mancha(p([0.045, -0.255]), [0.018, 0.024], 1.3);
                // Las gafas de sol.
                for l in [-1.0, 1.0] {
                    let lente = con(
                        &[
                            [l * 0.045, 0.005],
                            [l * 0.180, -0.030],
                            [l * 0.325, 0.000],
                            [l * 0.300, 0.150],
                            [l * 0.180, 0.200],
                            [l * 0.070, 0.140],
                        ],
                        cabeza,
                    );
                    z.forma(&lente, trazo(1.15 * k, 1.0), |_| k);
                    z.linea(
                        &con(&[[l * 0.18 - 0.06, 0.05], [l * 0.18 - 0.02, 0.015]], cabeza),
                        0.0,
                        0.6,
                        true,
                    );
                    z.mancha(cabeza([l * 0.18 - 0.050, 0.045]), [0.030, 0.018], 0.15);
                }
                z.linea(
                    &con(&[[-0.05, 0.030], [0.0, 0.015], [0.05, 0.030]], cabeza),
                    1.3 * k,
                    0.7,
                    false,
                );
            } else {
                z.forma(&aro(c, [0.56 * k, 0.17 * k], 16), trazo(0.30, 1.4), todo);
            }
        }
        Adorno::Paraguas => {
            let c = [0.10, -0.52];
            let ancho = 1.02 * k;
            if delante {
                z.linea(
                    &[
                        [mano[0] - 0.09, mano[1] + 0.12 * k],
                        [mano[0] - 0.02, mano[1] + 0.18 * k],
                        [mano[0] + 0.02, mano[1] + 0.10 * k],
                        mano,
                        [mano[0] - 0.02, c[1]],
                    ],
                    1.3,
                    0.70,
                    false,
                );
                // La tela, por encima de la cabeza, con sus picos.
                let mut tela: Vec<P> = (0..=12)
                    .map(|i| {
                        let a = PI * (1.0 - i as f32 / 12.0);
                        [c[0] + ancho * a.cos(), c[1] - 0.50 * k * a.sin()]
                    })
                    .collect();
                for i in (0..8).rev() {
                    let s = (i as f32 + 0.5) / 8.0;
                    tela.push([
                        c[0] + ancho * (2.0 * s - 1.0),
                        c[1] + if i % 2 == 0 { -0.015 } else { 0.075 },
                    ]);
                }
                z.forma(&tela, trazo(0.30, 2.0), todo);
                for i in 0..3 {
                    let l = i as f32 - 1.0;
                    z.linea(
                        &[
                            [c[0], c[1] - 0.49 * k],
                            [c[0] + l * 0.34 * k, c[1] - 0.30 * k],
                            [c[0] + l * 0.50 * k, c[1] + 0.02],
                        ],
                        0.95,
                        0.5,
                        true,
                    );
                }
                // Lo que escurre por los picos.
                for i in 0..4 {
                    let s = (vueltas(t, 17.0) + i as f32 * 0.27).fract();
                    let x = c[0] + ancho * (-0.94 + 0.62 * i as f32);
                    let r = 0.022 * (1.0 - s * 0.5) * k;
                    z.mancha(
                        [x, c[1] + 0.06 + 1.3 * s * s],
                        [r * 0.8, r * 1.3],
                        1.2 * (1.0 - s),
                    );
                }
            } else {
                for i in 0..22 {
                    let s = (vueltas(t, 26.0 + (i % 5) as f32) + azar(i, 7.0)).fract();
                    let x = -1.55 + 2.9 * azar(i, 8.0);
                    if (x - c[0]).abs() < ancho * 0.94 {
                        continue;
                    }
                    let ve = (s * PI).sin() * k;
                    let y = -1.05 + 2.1 * s;
                    z.linea(&[[x, y], [x - 0.02, y + 0.12]], 1.05 * ve, 0.44, true);
                }
            }
        }

        Adorno::Fiesta => {
            if delante {
                let por = |p: P| cabeza(crece([0.05, -0.56])(p));
                z.forma(
                    &con(
                        &[
                            [-0.20, -0.56],
                            [-0.05, -0.80],
                            [0.10, -1.03],
                            [0.20, -0.80],
                            [0.30, -0.53],
                            [0.05, -0.50],
                        ],
                        &por,
                    ),
                    trazo(0.40, 1.6),
                    todo,
                );
                for i in 0..3 {
                    let y = -0.62 - 0.12 * i as f32;
                    let a = 0.19 - 0.055 * i as f32;
                    z.linea(
                        &con(
                            &[
                                [0.05 - a, y + 0.03],
                                [0.06, y + 0.055],
                                [0.06 + a, y - 0.005],
                            ],
                            &por,
                        ),
                        1.2,
                        0.6,
                        false,
                    );
                }
                z.forma(
                    &con(&estrella([0.10, -0.99], 0.10, t * 0.8, 6), &por),
                    trazo(0.9, 1.0),
                    todo,
                );
            }
            let (de, a) = if delante { (16, 24) } else { (0, 16) };
            for i in de..a {
                let s = (vueltas(t, 8.0 + (i % 5) as f32) + azar(i, 9.0)).fract();
                let x = -1.45 + 2.7 * azar(i, 1.5) + 0.06 * (t * 2.2 + i as f32).sin();
                let ve = (s * PI).sin() * k;
                let a = t * 2.6 + i as f32;
                let [dx, dy] = gira([0.030, 0.0], a);
                let y = -1.05 + 2.1 * s;
                z.linea(&[[x - dx, y - dy], [x + dx, y + dy]], 1.3 * ve, 0.8, false);
            }
        }
        Adorno::Bruja if delante => {
            let por = |p: P| cabeza(crece([0.0, -0.46])(p));
            let dobla = 0.04 * (t * 1.3).sin();
            z.forma(
                &con(
                    &[
                        [-0.34, -0.46],
                        [-0.24, -0.72],
                        [-0.06, -0.94],
                        [0.16, -1.02],
                        [0.40 + dobla, -0.90],
                        [0.24, -0.84],
                        [0.25, -0.68],
                        [0.35, -0.46],
                    ],
                    &por,
                ),
                trazo(0.70, 1.6),
                todo,
            );
            z.forma(
                &con(
                    &[
                        [-0.82, -0.36],
                        [-0.42, -0.50],
                        [0.0, -0.54],
                        [0.42, -0.50],
                        [0.82, -0.36],
                        [0.46, -0.33],
                        [0.0, -0.36],
                        [-0.46, -0.33],
                    ],
                    &por,
                ),
                trazo(0.70, 1.6),
                todo,
            );
            z.linea(
                &con(&[[-0.32, -0.565], [0.0, -0.61], [0.33, -0.565]], &por),
                0.0,
                1.1,
                false,
            );
            // La calabaza, con su vela dentro.
            let [ox, oy] = [0.90, 0.96 - 0.02 * (t * 1.6).sin()];
            let q = |[x, y]: P| [ox + x * k, oy + y * k];
            for (x, r) in [(-0.13, 0.13), (0.13, 0.13), (0.0, 0.15)] {
                z.forma(
                    &con(&aro([x, 0.0], [r, 0.185], 12), &q),
                    trazo(0.34, 1.2),
                    todo,
                );
            }
            z.linea(&con(&[[0.0, -0.18], [0.05, -0.27]], &q), 1.3, 0.9, false);
            let luz = 0.8 + 0.5 * (t * 7.0).sin() * (t * 4.3).sin();
            for l in [-1.0, 1.0] {
                z.forma(
                    &con(
                        &[[l * 0.13, -0.02], [l * 0.04, -0.02], [l * 0.085, -0.10]],
                        &q,
                    ),
                    trazo(0.7 + 0.5 * luz, 0.6),
                    todo,
                );
            }
            z.linea(
                &con(
                    &[
                        [-0.14, 0.05],
                        [-0.07, 0.10],
                        [-0.03, 0.06],
                        [0.03, 0.10],
                        [0.07, 0.06],
                        [0.14, 0.05],
                    ],
                    &q,
                ),
                1.0 + 0.3 * luz,
                0.8,
                false,
            );
        }
        Adorno::Volante => {
            if delante {
                // Las gafas de piloto, en la frente.
                z.linea(
                    &con(&[[-0.56, -0.26], [0.0, -0.335], [0.56, -0.26]], cabeza),
                    1.2 * k,
                    1.1,
                    false,
                );
                for l in [-1.0, 1.0] {
                    let c = [l * 0.175, -0.315];
                    z.forma(
                        &con(&aro(c, [0.150 * k, 0.110 * k], 14), cabeza),
                        trazo(0.22, 1.6),
                        todo,
                    );
                    z.linea(
                        &con(
                            &[[c[0] - 0.07, c[1] + 0.01], [c[0] - 0.02, c[1] - 0.05]],
                            cabeza,
                        ),
                        1.1 * k,
                        0.5,
                        true,
                    );
                }
                let c = cuerpo([0.0, 0.84]);
                let r = 0.23 * k;
                let g = 0.55 * (t * 1.7).sin();
                let mut rueda = aro(c, [r, r * 0.92], 20);
                rueda.push(rueda[0]);
                z.linea(&rueda, 1.4, 1.25, false);
                for i in 0..3 {
                    let a = g + PI / 2.0 + i as f32 / 3.0 * TAU;
                    z.linea(
                        &[c, [c[0] + r * a.cos(), c[1] + r * 0.92 * a.sin()]],
                        1.2,
                        0.8,
                        false,
                    );
                }
                z.mancha(c, [0.05 * k, 0.05 * k], 1.2);
            } else {
                for i in 0..10 {
                    let s = (vueltas(t, 38.0) + i as f32 * 0.387).fract();
                    let y = -0.95 + 1.95 * (i as f32 * 0.618).fract();
                    let x = 1.35 - 3.0 * s;
                    z.linea(
                        &[[x, y], [x + 0.40, y], [x + 0.80, y]],
                        1.2 * (s * PI).sin() * k,
                        0.6,
                        true,
                    );
                }
            }
        }
        Adorno::Guitarra if delante => {
            let por = |p: P| {
                let [x, y] = gira(p, 0.40 + 0.04 * (t * 4.4).sin());
                cuerpo([0.08 + x * k, 0.82 + y * k])
            };
            z.forma(
                &con(
                    &[
                        [-0.16, -0.030],
                        [-0.66, -0.024],
                        [-0.66, 0.024],
                        [-0.16, 0.030],
                    ],
                    &por,
                ),
                trazo(0.75, 1.2),
                todo,
            );
            z.forma(
                &con(
                    &[
                        [-0.64, -0.05],
                        [-0.78, -0.065],
                        [-0.80, 0.0],
                        [-0.76, 0.06],
                        [-0.64, 0.045],
                    ],
                    &por,
                ),
                trazo(0.5, 1.2),
                todo,
            );
            z.forma(
                &con(
                    &[
                        [-0.17, -0.07],
                        [-0.20, -0.19],
                        [-0.06, -0.16],
                        [0.06, -0.12],
                        [0.24, -0.20],
                        [0.33, -0.10],
                        [0.24, 0.0],
                        [0.32, 0.13],
                        [0.20, 0.20],
                        [0.04, 0.14],
                        [-0.10, 0.18],
                        [-0.19, 0.10],
                    ],
                    &por,
                ),
                trazo(0.30, 1.8),
                todo,
            );
            z.mancha(por([0.04, 0.0]), [0.055 * k, 0.055 * k], 1.1);
            for j in 0..2 {
                let y = -0.012 + 0.024 * j as f32;
                let vibra = 0.004 * (t * 37.0 + j as f32).sin();
                z.linea(
                    &con(&[[-0.64, y], [-0.10, y + vibra], [0.20, y]], &por),
                    0.7,
                    0.34,
                    false,
                );
            }
            // Los rayos que echa.
            for i in 0..4 {
                let s = (vueltas(t, 22.0) + i as f32 * 0.25).fract();
                let l = if i % 2 == 0 { 1.0 } else { -1.0 };
                let [x, y] = [l * (0.72 + 0.42 * s), 0.35 - 0.95 * s + 0.12 * i as f32];
                let r = 0.11 * (s * PI).sin() * k;
                z.linea(
                    &[
                        [x - r * 0.4, y - r],
                        [x + r * 0.35, y - r * 0.1],
                        [x - r * 0.25, y],
                        [x + r * 0.4, y + r],
                    ],
                    1.35 * (s * PI).sin() * k,
                    0.7,
                    false,
                );
            }
        }
        Adorno::Batuta => {
            if delante {
                let a = -0.9 + 0.7 * (t * 2.0).sin();
                let (s, c) = a.sin_cos();
                z.linea(
                    &[mano, [mano[0] + 0.40 * c * k, mano[1] + 0.40 * s * k]],
                    1.25,
                    0.6,
                    true,
                );
                z.mancha(mano, [0.040 * k, 0.040 * k], 1.1);
            } else {
                // Un pentagrama que ondea alrededor de ella.
                let onda = |x: f32, i: f32| -0.52 + 0.085 * i + 0.13 * (x * 2.6 - t * 1.4).sin();
                for i in 0..5 {
                    let i = i as f32;
                    let linea: Vec<P> = (0..=20)
                        .map(|j| {
                            let x = -1.5 + 2.8 * j as f32 / 20.0;
                            [x, onda(x, i)]
                        })
                        .collect();
                    z.linea(&linea, 0.62 * k, 0.40, true);
                }
                for i in 0..6 {
                    let s = (vueltas(t, 7.0) + i as f32 / 6.0).fract();
                    let x = 1.25 - 2.6 * s;
                    nota(
                        z,
                        [x, onda(x, ((i * 7) % 5) as f32)],
                        1.15,
                        (s * PI).sin().sqrt() * k,
                    );
                }
            }
        }
        Adorno::Micro if delante => {
            let boca = cabeza([0.20, 0.34]);
            let (x, y) = (
                boca[0] * k + mano[0] * (1.0 - k),
                boca[1] * k + mano[1] * (1.0 - k),
            );
            z.linea(
                &[[x + 0.02, y + 0.05], [mano[0] - 0.01, mano[1] + 0.06]],
                1.4,
                1.2,
                false,
            );
            z.forma(
                &aro([x, y], [0.078 * k, 0.082 * k], 12),
                trazo(0.55, 1.2),
                todo,
            );
            for i in 0..2 {
                let i = i as f32;
                z.linea(
                    &[
                        [x - 0.055, y - 0.02 + 0.04 * i],
                        [x + 0.055, y - 0.03 + 0.04 * i],
                    ],
                    0.9 * k,
                    0.36,
                    false,
                );
            }
            for i in 0..5 {
                let ([x, y], ve) = sube(i + 60, t, 1.0);
                let l = if i % 2 == 0 { 0.95 } else { -1.05 };
                nota(z, [x * 0.45 + l, y], 1.1, ve * k);
            }
        }
        Adorno::Abanico if delante => {
            let abre = 0.55 + 0.45 * (t * 2.4).sin();
            let base = -0.62;
            let varilla = |i: f32, r: f32| {
                let a = base - PI * 0.42 + (i - 0.5) * 1.75 * abre;
                en_mano([r * a.cos(), r * a.sin()])
            };
            let mut tela = vec![];
            for i in 0..=8 {
                tela.push(varilla(i as f32 / 8.0, 0.36));
            }
            for i in (0..=6).rev() {
                tela.push(varilla(i as f32 / 6.0, 0.15));
            }
            z.forma(&tela, trazo(0.34, 1.6), todo);
            for i in 0..=6 {
                z.linea(
                    &[varilla(i as f32 / 6.0, 0.02), varilla(i as f32 / 6.0, 0.35)],
                    0.95,
                    0.42,
                    false,
                );
            }
            // La flor del pelo.
            let c = cabeza([0.42, -0.40]);
            for i in 0..6 {
                let a = i as f32 / 6.0 * TAU + 0.05 * (t * 1.5).sin();
                z.forma(
                    &aro(
                        [c[0] + 0.085 * k * a.cos(), c[1] + 0.085 * k * a.sin()],
                        [0.062 * k, 0.062 * k],
                        8,
                    ),
                    trazo(0.30, 0.9),
                    todo,
                );
            }
            z.mancha(c, [0.045 * k, 0.045 * k], 1.3);
        }
        Adorno::Birrete if delante => {
            let por = |p: P| cabeza(crece([0.0, -0.56])(p));
            z.forma(
                &con(
                    &[
                        [-0.33, -0.48],
                        [-0.30, -0.68],
                        [0.0, -0.72],
                        [0.30, -0.68],
                        [0.33, -0.48],
                        [0.0, -0.54],
                    ],
                    &por,
                ),
                trazo(0.62, 1.2),
                todo,
            );
            z.forma(
                &con(
                    &[
                        [-0.60, -0.76],
                        [-0.30, -0.84],
                        [0.0, -0.92],
                        [0.30, -0.84],
                        [0.60, -0.76],
                        [0.30, -0.69],
                        [0.0, -0.62],
                        [-0.30, -0.69],
                    ],
                    &por,
                ),
                trazo(0.80, 1.8),
                todo,
            );
            let cae = 0.09 * (t * 2.1).sin();
            let borla = [
                [0.0, -0.77],
                [0.34, -0.74],
                [0.50, -0.66],
                [0.52 + cae * 0.5, -0.52],
                [0.53 + cae, -0.40],
            ];
            z.linea(&con(&borla, &por), 1.3, 0.62, false);
            z.forma(
                &con(
                    &[
                        [0.50 + cae, -0.42],
                        [0.57 + cae, -0.42],
                        [0.585 + cae * 1.2, -0.29],
                        [0.485 + cae * 1.2, -0.29],
                    ],
                    &por,
                ),
                trazo(0.9, 1.0),
                todo,
            );
            // El puntero con el que explica.
            z.linea(&[mano, en_mano([0.26, -0.34])], 1.25, 0.62, false);
            destello(
                z,
                en_mano([0.28, -0.37]),
                0.08 * (t * 2.0).sin().max(0.0),
                k,
            );
        }
        Adorno::Martillo if delante => {
            let por = |p: P| cabeza(crece([0.0, -0.40])(p));
            z.forma(
                &con(
                    &[
                        [-0.56, -0.34],
                        [-0.52, -0.62],
                        [-0.30, -0.84],
                        [0.0, -0.92],
                        [0.30, -0.84],
                        [0.52, -0.62],
                        [0.56, -0.34],
                        [0.0, -0.42],
                    ],
                    &por,
                ),
                trazo(0.18, 1.8),
                todo,
            );
            z.forma(
                &con(
                    &[
                        [-0.68, -0.33],
                        [0.0, -0.45],
                        [0.68, -0.33],
                        [0.62, -0.25],
                        [0.0, -0.35],
                        [-0.62, -0.25],
                    ],
                    &por,
                ),
                trazo(0.40, 1.2),
                todo,
            );
            for x in [-0.14, 0.0, 0.14] {
                z.linea(&con(&[[x, -0.52], [x * 0.9, -0.86]], &por), 1.0, 0.6, true);
            }
            // Golpea: baja de golpe y sube despacio.
            let s = vueltas(t, 20.0).fract();
            let a = 0.75 * (suave(0.0, 0.62, s) - suave(0.66, 0.78, s)) - 0.35;
            let q = |p: P| en_mano(gira(p, -a));
            z.linea(&con(&[[0.0, 0.08], [0.0, -0.34]], &q), 1.35, 0.9, false);
            z.forma(
                &con(
                    &[
                        [-0.13, -0.42],
                        [0.10, -0.42],
                        [0.14, -0.36],
                        [0.10, -0.29],
                        [-0.13, -0.29],
                    ],
                    &q,
                ),
                trazo(0.70, 1.2),
                todo,
            );
            let salta = suave(0.76, 0.80, s) * suave(1.0, 0.82, s);
            for i in 0..5 {
                let b = -0.3 + i as f32 * 0.5;
                let r = 0.16 + 0.22 * (s - 0.76).max(0.0) * 4.0;
                let c = q([-0.13, -0.355]);
                destello(
                    z,
                    [c[0] - r * b.cos(), c[1] - r * b.sin() * 0.7],
                    0.05 * salta,
                    1.3 * salta * k,
                );
            }
        }
        Adorno::Escudo if delante => {
            let por = |p: P| cuerpo(crece([0.0, 0.80])(p));
            z.forma(
                &con(
                    &[
                        [0.0, 0.52],
                        [0.15, 0.575],
                        [0.31, 0.575],
                        [0.31, 0.78],
                        [0.20, 0.98],
                        [0.0, 1.09],
                        [-0.20, 0.98],
                        [-0.31, 0.78],
                        [-0.31, 0.575],
                        [-0.15, 0.575],
                    ],
                    &por,
                ),
                trazo(0.26, 2.0),
                todo,
            );
            z.linea(
                &con(&[[-0.125, 0.79], [-0.035, 0.885], [0.145, 0.685]], &por),
                1.4,
                1.2,
                false,
            );
            for i in 0..2 {
                let s = (vueltas(t, 10.0) + 0.5 * i as f32).fract();
                let c = cuerpo([0.0, 0.30]);
                let r = 0.55 + 0.75 * s;
                let mut anillo = aro(c, [r, r * 0.86], 30);
                anillo.push(anillo[0]);
                z.linea(&anillo, 0.75 * (s * PI).sin() * k, 0.6, false);
            }
        }
        Adorno::Loto => {
            if delante {
                for (i, l) in [(0, -2.0), (1, 2.0), (2, -1.0), (3, 1.0), (4, 0.0_f32)] {
                    let a = l * 0.42;
                    let largo = 0.30 - 0.03 * l.abs();
                    let [ox, oy] = cuerpo([0.0, 1.12]);
                    let p = [
                        [-0.075, -0.06],
                        [-0.085, -largo * 0.6],
                        [0.0, -largo],
                        [0.085, -largo * 0.6],
                        [0.075, -0.06],
                    ]
                    .map(|q| {
                        let [x, y] = gira(q, a);
                        [ox + (x + l * 0.10) * k, oy + y * k]
                    });
                    z.forma(&p, trazo(0.16 + 0.05 * i as f32, 1.2), todo);
                }
            } else {
                for i in 0..3 {
                    let r = 0.78 + 0.17 * i as f32 + 0.03 * (t * 1.0 + i as f32).sin();
                    let mut halo = aro(cabeza([0.0, -0.06]), [r * k, r * k], 32);
                    halo.push(halo[0]);
                    z.linea(&halo, (0.85 - 0.22 * i as f32) * k, 0.45, false);
                }
                for i in 0..5 {
                    let a = t * 0.5 + i as f32 / 5.0 * TAU;
                    let [x, y] = cabeza([0.95 * a.cos(), -0.06 + 0.95 * a.sin()]);
                    z.mancha([x, y], [0.040 * k, 0.040 * k], 1.0);
                }
            }
        }
        Adorno::Pluma if delante => {
            let [x, y] = mano;
            let q = |[a, b]: P| [x + a * k, y + b * k];
            z.forma(
                &con(
                    &[
                        [0.02, 0.0],
                        [0.02, -0.16],
                        [0.10, -0.34],
                        [0.26, -0.50],
                        [0.24, -0.34],
                        [0.20, -0.20],
                        [0.10, -0.08],
                    ],
                    &q,
                ),
                trazo(0.24, 1.4),
                todo,
            );
            z.linea(
                &con(&[[-0.03, 0.10], [0.05, -0.12], [0.22, -0.44]], &q),
                1.2,
                0.5,
                false,
            );
            // Lo que escribe se queda en el aire.
            let v = vueltas(t, 8.0).fract();
            let letra: Vec<P> = (0..30)
                .map(|i| i as f32 / 29.0)
                .filter(|s| *s <= v * 1.3)
                .map(|s| {
                    [
                        -1.30 + 0.62 * s + 0.045 * (s * 44.0).cos(),
                        -0.30 + 0.055 * (s * 44.0).sin() - 0.10 * s,
                    ]
                })
                .collect();
            if letra.len() > 2 {
                z.linea(&letra, 1.1 * k * suave(1.0, 0.86, v), 0.5, false);
            }
        }
        Adorno::Bufanda => {
            if delante {
                let por = |p: P| cuerpo(crece([0.0, 0.45])(p));
                z.forma(
                    &con(
                        &[
                            [-0.25, 0.38],
                            [0.0, 0.445],
                            [0.25, 0.38],
                            [0.28, 0.48],
                            [0.16, 0.565],
                            [0.0, 0.585],
                            [-0.16, 0.565],
                            [-0.28, 0.48],
                        ],
                        &por,
                    ),
                    trazo(0.48, 1.6),
                    todo,
                );
                let vuela = |s: f32| 0.07 * (s * 3.6 - t * 2.4).sin() * s;
                let mut cola = vec![];
                for i in 0..=5 {
                    let s = i as f32 / 5.0;
                    cola.push([0.10 + 0.24 * s, 0.52 + 0.42 * s + vuela(s)]);
                }
                for i in (0..=5).rev() {
                    let s = i as f32 / 5.0;
                    cola.push([0.24 + 0.27 * s, 0.50 + 0.36 * s + vuela(s)]);
                }
                z.forma(&con(&cola, &por), trazo(0.48, 1.4), todo);
                for i in 1..4 {
                    let s = i as f32 / 4.0;
                    z.linea(
                        &con(
                            &[
                                [0.10 + 0.24 * s, 0.52 + 0.42 * s + vuela(s)],
                                [0.24 + 0.27 * s, 0.50 + 0.36 * s + vuela(s)],
                            ],
                            &por,
                        ),
                        0.15,
                        0.8,
                        false,
                    );
                }
                // El vaho: dos volutas que se deshacen.
                for i in 0..2 {
                    let v = (vueltas(t, 12.0) + 0.5 * i as f32).fract();
                    let humo: Vec<P> = (0..6)
                        .map(|j| {
                            let u = j as f32 / 5.0;
                            cabeza([
                                0.16 + 0.34 * v + 0.20 * u,
                                0.30 - 0.10 * v - 0.05 * (u * 5.0 + i as f32).sin(),
                            ])
                        })
                        .collect();
                    z.linea(&humo, 1.0 * (v * PI).sin() * k, 0.6, true);
                }
            } else {
                for i in 0..12 {
                    let s = (vueltas(t, 5.0 + (i % 4) as f32) + azar(i, 6.0)).fract();
                    let [x, y] = [
                        -1.4 + 2.65 * azar(i, 2.5) + 0.08 * (t * 0.9 + i as f32).sin(),
                        -1.05 + 2.1 * s,
                    ];
                    let r = 0.055 * k * (s * PI).sin();
                    for j in 0..3 {
                        let a = t * 0.4 + j as f32 * PI / 3.0;
                        z.linea(
                            &[
                                [x - r * a.cos(), y - r * a.sin()],
                                [x + r * a.cos(), y + r * a.sin()],
                            ],
                            0.95 * k,
                            0.36,
                            false,
                        );
                    }
                }
            }
        }
        Adorno::Dragon if delante => {
            let [ox, oy] = [
                0.90 + 0.04 * (t * 0.8).sin(),
                -0.40 + 0.07 * (t * 1.6).sin(),
            ];
            let q = |[x, y]: P| [ox + x * k, oy + y * k];
            let bate = (t * 5.0).sin();
            let ala = |d: f32| {
                [
                    [0.06, -0.02],
                    [0.10 + d, -0.24 - 0.14 * bate],
                    [0.30 + d, -0.30 - 0.16 * bate],
                    [0.26 + d, -0.12 - 0.05 * bate],
                    [0.18, 0.02],
                ]
            };
            z.forma(&con(&ala(0.05), &q), trazo(0.16, 1.2), todo);
            let rabo: Vec<P> = (0..7)
                .map(|i| {
                    let s = i as f32 / 6.0;
                    q([
                        0.16 + 0.26 * s,
                        0.10 + 0.20 * s + 0.07 * (t * 2.6 - s * 4.0).sin() * s,
                    ])
                })
                .collect();
            cola(z, &rabo, 0.060 * k, 0.32);
            z.forma(
                &con(
                    &[
                        [-0.08, -0.02],
                        [0.02, -0.10],
                        [0.17, -0.04],
                        [0.20, 0.10],
                        [0.08, 0.17],
                        [-0.05, 0.12],
                    ],
                    &q,
                ),
                trazo(0.32, 1.4),
                todo,
            );
            z.forma(
                &con(
                    &[
                        [-0.32, -0.06],
                        [-0.29, -0.15],
                        [-0.20, -0.20],
                        [-0.17, -0.32],
                        [-0.11, -0.22],
                        [-0.03, -0.28],
                        [-0.03, -0.14],
                        [-0.06, 0.0],
                        [-0.20, 0.02],
                    ],
                    &q,
                ),
                trazo(0.22, 1.4),
                todo,
            );
            z.mancha(q([-0.165, -0.115]), [0.022 * k, 0.030 * k], 1.3);
            z.forma(&con(&ala(-0.02), &q), trazo(0.30, 1.2), todo);
            // Echa gotas en vez de fuego.
            for i in 0..6 {
                let s = (vueltas(t, 21.0) + i as f32 / 6.0).fract();
                let r = (0.018 + 0.030 * s) * (1.0 - s);
                z.mancha(
                    q([-0.34 - 0.40 * s, -0.05 + 0.10 * s * (i as f32 * 2.3).sin()]),
                    [r * k, r * k],
                    1.2,
                );
            }
        }
        Adorno::Vapor => {
            if delante {
                // La señal del enfado.
                let c = cabeza([0.44, -0.44]);
                let r = 0.10 * k * (1.0 + 0.14 * (t * 5.0).sin());
                for i in 0..4 {
                    let a = PI / 4.0 + i as f32 * PI / 2.0;
                    let g = |p: P| {
                        let [x, y] = gira(p, a);
                        [c[0] + x * r, c[1] + y * r]
                    };
                    z.linea(
                        &[
                            g([1.1, -0.30]),
                            g([0.42, -0.16]),
                            g([0.42, 0.16]),
                            g([1.1, 0.30]),
                        ],
                        1.35,
                        0.8,
                        false,
                    );
                }
            } else {
                for i in 0..8 {
                    let l = if i % 2 == 0 { -1.0 } else { 1.0 };
                    let s = (vueltas(t, 16.0) + (i / 2) as f32 * 0.25).fract();
                    let c = cabeza([l * (0.60 + 0.42 * s), -0.10 - 0.34 * s]);
                    let r = (0.05 + 0.12 * s) * k;
                    z.forma(
                        &aro(c, [r, r * 0.8], 9),
                        trazo(0.30 * (1.0 - s), 0.8),
                        |_| 1.0 - s,
                    );
                }
            }
        }
        Adorno::Medalla if delante => {
            for l in [-1.0, 1.0] {
                z.linea(
                    &con(&[[l * 0.15, 0.42], [l * 0.09, 0.56], [0.0, 0.66]], cuerpo),
                    1.3 * k,
                    1.3,
                    false,
                );
            }
            let c = cuerpo([0.0, 0.75]);
            z.forma(
                &estrella(c, 0.150 * k, 0.10 * (t * 1.2).sin(), 10),
                trazo(0.55, 1.2),
                todo,
            );
            z.forma(&aro(c, [0.098 * k, 0.098 * k], 14), trazo(0.12, 1.2), todo);
            z.linea(
                &[
                    [c[0] - 0.022, c[1] - 0.030],
                    [c[0] + 0.006, c[1] - 0.052],
                    [c[0] + 0.006, c[1] + 0.050],
                ],
                1.35 * k,
                0.72,
                false,
            );
            for i in 0..5 {
                let a = i as f32 / 5.0 * TAU + t * 0.3;
                let ve = (t * 2.0 + i as f32 * 1.9).sin().max(0.0);
                destello(
                    z,
                    [c[0] + 0.36 * a.cos(), c[1] + 0.26 * a.sin()],
                    0.07 * ve,
                    1.1 * ve * k,
                );
            }
        }
        Adorno::Exclama if delante => {
            let bota = 0.03 * (t * 6.0).sin().abs();
            let [x, y] = [0.80, -0.62 - bota];
            z.forma(
                &[
                    [x - 0.062 * k, y - 0.26 * k],
                    [x + 0.062 * k, y - 0.26 * k],
                    [x + 0.026 * k, y + 0.06 * k],
                    [x - 0.026 * k, y + 0.06 * k],
                ],
                trazo(1.0, 1.6),
                todo,
            );
            z.mancha([x, y + 0.15 * k], [0.045 * k, 0.045 * k], 1.35);
            let c = cabeza([0.0, -0.06]);
            for i in 0..9 {
                let a = PI * (1.05 + 0.9 * i as f32 / 8.0);
                if (i as f32 - 6.3).abs() < 1.0 {
                    continue;
                }
                let r = 0.86 + 0.05 * (t * 6.0 + i as f32).sin();
                z.linea(
                    &[
                        [c[0] + r * a.cos(), c[1] + r * a.sin()],
                        [
                            c[0] + (r + 0.16 * k) * a.cos(),
                            c[1] + (r + 0.16 * k) * a.sin(),
                        ],
                    ],
                    1.25 * k,
                    0.7,
                    true,
                );
            }
        }
        Adorno::Saluda if delante => {
            for i in 0..2 {
                let r = 0.15 + 0.075 * i as f32;
                for l in [-1.0, 1.0] {
                    let arco: Vec<P> = (0..5)
                        .map(|j| {
                            let a = -PI / 2.0 + l * (0.55 + 0.17 * j as f32);
                            en_mano([r * a.cos(), r * a.sin()])
                        })
                        .collect();
                    z.linea(
                        &arco,
                        1.1 * k * (0.55 + 0.45 * (t * 7.0 + i as f32).sin().abs()),
                        0.5,
                        true,
                    );
                }
            }
        }
        Adorno::Ramo if delante => {
            for i in 0..5 {
                let a = -PI / 2.0 + (i as f32 - 2.0) * 0.34;
                let r = 0.33 - 0.03 * (i as f32 - 2.0).abs();
                let c = en_mano([r * a.cos(), r * a.sin() + 0.02]);
                z.linea(&[en_mano([0.0, 0.08]), c], 1.0, 0.45, false);
                for j in 0..5 {
                    let b = j as f32 / 5.0 * TAU + t * 0.3 + i as f32;
                    z.forma(
                        &aro(
                            [c[0] + 0.050 * k * b.cos(), c[1] + 0.050 * k * b.sin()],
                            [0.040 * k, 0.040 * k],
                            7,
                        ),
                        trazo(0.26, 0.7),
                        todo,
                    );
                }
                z.mancha(c, [0.028 * k, 0.028 * k], 1.3);
            }
            z.forma(
                &con(
                    &[[-0.10, -0.12], [0.10, -0.12], [0.030, 0.14], [-0.030, 0.14]],
                    &en_mano,
                ),
                trazo(0.16, 1.2),
                todo,
            );
            z.linea(
                &con(&[[-0.07, -0.02], [0.0, 0.0], [0.07, -0.02]], &en_mano),
                1.3,
                0.9,
                false,
            );
        }
        Adorno::Pompones if delante => {
            for (i, c) in [mano, otra].into_iter().enumerate() {
                let g = 0.6 * (t * 6.0 + i as f32).sin();
                for j in 0..14 {
                    let a = j as f32 / 14.0 * TAU + g;
                    let r = (0.13 + 0.045 * azar(j, 3.0)) * k;
                    z.linea(
                        &[
                            c,
                            [
                                c[0] + r * 0.6 * (a + 0.2).cos(),
                                c[1] + r * 0.6 * (a + 0.2).sin(),
                            ],
                            [c[0] + r * a.cos(), c[1] + r * a.sin()],
                        ],
                        1.2,
                        0.66,
                        true,
                    );
                }
                z.mancha(c, [0.055 * k, 0.055 * k], 0.9);
            }
        }
        Adorno::Laurel if delante => {
            for l in [-1.0, 1.0] {
                for i in 0..6 {
                    let a = PI / 2.0 - l * (0.24 + 0.22 * i as f32);
                    let [x, y] = cabeza([0.60 * a.cos(), -0.10 - 0.56 * a.sin()]);
                    let fuera = -a + l * 0.55;
                    hoja(z, [x, y], [0.105 * k, 0.042 * k], fuera, 0.52);
                }
            }
            // Un rollo, abierto en la mano.
            z.forma(
                &con(
                    &[[-0.12, -0.24], [0.12, -0.24], [0.12, 0.12], [-0.12, 0.12]],
                    &en_mano,
                ),
                trazo(0.10, 1.4),
                todo,
            );
            for y in [-0.25, 0.13] {
                z.linea(&con(&[[-0.155, y], [0.155, y]], &en_mano), 1.35, 1.2, false);
            }
            for i in 0..4 {
                let y = -0.16 + 0.07 * i as f32;
                z.linea(
                    &con(
                        &[[-0.075, y], [0.075 - 0.05 * f32::from(i == 3), y]],
                        &en_mano,
                    ),
                    0.95,
                    0.4,
                    false,
                );
            }
        }
        Adorno::Sueño if delante => {
            // Lo que sueña: va cambiando dentro de la nube.
            let c = [0.84, -0.68];
            for (i, r) in [(0.0, 0.030), (1.0, 0.050)] {
                let p = cabeza([0.50 + 0.07 * i, -0.30 - 0.12 * i]);
                z.forma(&aro(p, [r * k, r * k], 8), trazo(0.06, 0.6), todo);
            }
            let nube: Vec<P> = (0..22)
                .map(|i| {
                    let a = i as f32 / 22.0 * TAU;
                    let r = 1.0 + 0.10 * (a * 6.0 + 0.3 * (t * 0.8).sin()).cos();
                    [c[0] + 0.42 * r * k * a.cos(), c[1] + 0.28 * r * k * a.sin()]
                })
                .collect();
            z.forma(&nube, trazo(0.05, 1.4), todo);
            let v = vueltas(t, 6.0).fract() * 3.0;
            let ve = suave(0.0, 0.18, v.fract()) * suave(1.0, 0.82, v.fract()) * k;
            match v as usize {
                0 => {
                    let x = c[0] - 0.12 + 0.24 * v.fract();
                    let mueve = 0.03 * (t * 6.0).sin();
                    z.forma(
                        &[
                            [0.12, 0.0],
                            [0.04, -0.065],
                            [-0.07, 0.0],
                            [-0.14, -0.06 + mueve],
                            [-0.14, 0.06 + mueve],
                            [-0.07, 0.0],
                            [0.04, 0.065],
                        ]
                        .map(|[a, b]| [x + a * ve, c[1] + b * ve]),
                        trazo(0.75, 1.4),
                        todo,
                    );
                }
                1 => z.forma(&corazon(c, 0.12 * ve), trazo(0.9, 1.6), todo),
                _ => z.forma(&estrella(c, 0.15 * ve, t * 0.5, 5), trazo(0.9, 1.4), todo),
            }
        }
        Adorno::Pompas if delante => {
            let a = en_mano([-0.02, -0.17]);
            z.linea(&[mano, en_mano([-0.01, -0.10])], 1.2, 0.55, false);
            let mut anillo = aro(a, [0.062 * k, 0.075 * k], 12);
            anillo.push(anillo[0]);
            z.linea(&anillo, 1.25, 0.5, false);
            for i in 0..8 {
                let s = (vueltas(t, 9.0) + i as f32 / 8.0).fract();
                let r =
                    (0.045 + 0.085 * azar(i, 2.0)) * suave(0.0, 0.25, s) * suave(1.0, 0.93, s) * k;
                let c = [
                    a[0] + 0.10
                        + 0.75 * s * (0.4 + azar(i, 5.0))
                        + 0.05 * (t * 1.3 + i as f32).sin(),
                    a[1] - 0.04 - 0.95 * s * (0.35 + 0.65 * azar(i, 6.0)),
                ];
                z.forma(&aro(c, [r, r], 14), trazo(0.03, 0.8), todo);
                z.mancha(
                    [c[0] - r * 0.36, c[1] - r * 0.40],
                    [r * 0.20, r * 0.16],
                    1.0,
                );
            }
        }
        Adorno::Cana if delante => {
            let tira = 0.05 * (t * 1.1).sin();
            let punta = [mano[0] + 0.52 * k, mano[1] - 0.66 * k + tira];
            z.linea(
                &[
                    [mano[0] - 0.08, mano[1] + 0.12],
                    mano,
                    [mano[0] + 0.30 * k, mano[1] - 0.45 * k + tira * 0.3],
                    punta,
                ],
                1.35,
                0.75,
                true,
            );
            let boya = [
                punta[0] + 0.02 + 0.02 * (t * 0.9).sin(),
                1.05 + 0.03 * (t * 1.9).sin(),
            ];
            z.linea(
                &[punta, [punta[0] + 0.05, (punta[1] + boya[1]) * 0.5], boya],
                0.8 * k,
                0.32,
                false,
            );
            z.forma(
                &aro(boya, [0.045 * k, 0.055 * k], 10),
                trazo(0.15, 1.0),
                todo,
            );
            z.mancha([boya[0], boya[1] - 0.025], [0.042 * k, 0.024 * k], 1.3);
            for i in 0..2 {
                let s = (vueltas(t, 9.0) + 0.5 * i as f32).fract();
                let r = 0.06 + 0.20 * s;
                let mut onda = aro([boya[0], boya[1] + 0.05], [r, r * 0.25], 16);
                onda.push(onda[0]);
                z.linea(&onda, 0.9 * (1.0 - s) * k, 0.4, false);
            }
        }
        Adorno::Barquito if delante => {
            let s = vueltas(t, 3.0).fract();
            let x = -1.30 + 2.45 * s;
            let y = 1.07 + 0.030 * (t * 1.7).sin();
            let a = 0.09 * (t * 1.7 + 0.8).sin();
            let ve = suave(0.0, 0.08, s) * suave(1.0, 0.92, s) * k;
            let q = |p: P| {
                let [a, b] = gira(p, a);
                [x + a * ve, y + b * ve]
            };
            z.forma(
                &con(&[[0.0, -0.36], [0.14, -0.10], [-0.14, -0.10]], &q),
                trazo(0.12, 1.4),
                todo,
            );
            z.linea(&con(&[[0.0, -0.35], [0.0, -0.10]], &q), 0.9, 0.4, false);
            z.forma(
                &con(
                    &[
                        [-0.27, -0.17],
                        [-0.12, -0.10],
                        [0.0, -0.12],
                        [0.12, -0.10],
                        [0.27, -0.17],
                        [0.15, 0.04],
                        [-0.15, 0.04],
                    ],
                    &q,
                ),
                trazo(0.22, 1.6),
                todo,
            );
        }
        Adorno::Malabares if delante => {
            for i in 0..3 {
                let s = (vueltas(t, 13.0) + i as f32 / 3.0).fract();
                let (de, a, u) = if s < 0.5 {
                    (mano, otra, s * 2.0)
                } else {
                    (otra, mano, s * 2.0 - 1.0)
                };
                let c = [
                    de[0] + (a[0] - de[0]) * u,
                    de[1] + (a[1] - de[1]) * u - 0.10 - 3.4 * u * (1.0 - u) * k * 0.95,
                ];
                let gota = [
                    [0.0, -0.115],
                    [0.060, -0.010],
                    [0.062, 0.055],
                    [0.0, 0.105],
                    [-0.062, 0.055],
                    [-0.060, -0.010],
                ]
                .map(|[x, y]| [c[0] + x * k, c[1] + y * k]);
                z.forma(&gota, trazo(0.35, 1.2), todo);
                z.mancha([c[0] - 0.020, c[1] + 0.012], [0.016, 0.020], 0.0);
            }
        }
        Adorno::Notas if delante => {
            for i in 0..4 {
                let s = (vueltas(t, 9.0) + i as f32 / 4.0).fract();
                let [x, y] = cabeza([0.22 + 0.62 * s + 0.05 * (s * 9.0).sin(), 0.22 - 0.72 * s]);
                nota(z, [x, y], 0.8 + 0.6 * s, (s * PI).sin() * k);
            }
        }
        Adorno::Peine if delante => {
            let q = |p: P| en_mano(gira(p, 0.55));
            z.linea(&con(&[[-0.19, 0.0], [0.19, 0.0]], &q), 1.35, 1.0, false);
            for i in 0..8 {
                let x = -0.17 + 0.048 * i as f32;
                z.linea(&con(&[[x, 0.0], [x, 0.10]], &q), 1.1, 0.36, false);
            }
            for i in 0..4 {
                let ve = (t * 2.2 + i as f32 * 1.6).sin().max(0.0);
                destello(
                    z,
                    cabeza([-0.75 + 0.18 * i as f32, -0.62 + 0.22 * ((i % 2) as f32)]),
                    0.07 * ve,
                    1.1 * ve * k,
                );
            }
        }
        Adorno::Helado if delante => {
            z.forma(
                &con(
                    &[
                        [-0.085, -0.10],
                        [0.085, -0.10],
                        [0.010, 0.16],
                        [-0.010, 0.16],
                    ],
                    &en_mano,
                ),
                trazo(0.42, 1.2),
                todo,
            );
            for i in 0..2 {
                let i = i as f32;
                z.linea(
                    &con(
                        &[
                            [-0.07 + 0.03 * i, -0.06 + 0.07 * i],
                            [0.03, 0.05 + 0.02 * i],
                        ],
                        &en_mano,
                    ),
                    0.9,
                    0.36,
                    false,
                );
                z.linea(
                    &con(
                        &[
                            [0.07 - 0.03 * i, -0.06 + 0.07 * i],
                            [-0.03, 0.05 + 0.02 * i],
                        ],
                        &en_mano,
                    ),
                    0.9,
                    0.36,
                    false,
                );
            }
            z.forma(
                &con(&aro([0.0, -0.18], [0.115, 0.105], 12), &en_mano),
                trazo(0.14, 1.4),
                todo,
            );
            z.forma(
                &con(&aro([0.01, -0.325], [0.088, 0.082], 12), &en_mano),
                trazo(0.28, 1.2),
                todo,
            );
            z.mancha(en_mano([0.02, -0.425]), [0.030 * k, 0.030 * k], 1.3);
            // Se derrite un poco.
            let s = vueltas(t, 11.0).fract();
            z.mancha(
                en_mano([-0.075, -0.09 + 0.40 * s * s]),
                [0.015 * k, 0.022 * k],
                1.0 - s,
            );
        }
        Adorno::Dibuja if delante => {
            // Con el dedo mojado, un corazón en el aire.
            let v = vueltas(t, 9.0).fract();
            let c = [0.86, -0.30];
            let borde = corazon(c, 0.26);
            let n = borde.len();
            let hasta = (v * 1.35).min(1.0) * n as f32;
            let mut camino: Vec<P> = vec![];
            for i in 0..=(hasta as usize) {
                camino.push(borde[i % n]);
            }
            if camino.len() > 2 {
                z.linea(&camino, 1.25 * k * suave(1.0, 0.88, v), 0.8, false);
            }
            if hasta < n as f32 {
                destello(z, borde[hasta as usize % n], 0.09, 1.2 * k);
            }
        }
        Adorno::Taza if delante => {
            let por = |p: P| cuerpo(crece([0.0, 0.72])(p));
            let mut asa = con(&aro([0.215, 0.735], [0.070, 0.070], 10), &por);
            asa.push(asa[0]);
            z.linea(&asa, 1.25, 0.8, false);
            z.forma(
                &con(
                    &[
                        [-0.18, 0.62],
                        [0.0, 0.64],
                        [0.18, 0.62],
                        [0.165, 0.80],
                        [0.09, 0.875],
                        [-0.09, 0.875],
                        [-0.165, 0.80],
                    ],
                    &por,
                ),
                trazo(0.12, 1.6),
                todo,
            );
            z.forma(
                &con(&corazon([0.0, 0.755], 0.050), &por),
                trazo(0.9, 1.0),
                todo,
            );
            for i in 0..3 {
                let x = -0.09 + 0.09 * i as f32;
                let sube = (vueltas(t, 8.0) + 0.33 * i as f32).fract();
                let humo: Vec<P> = (0..6)
                    .map(|j| {
                        let s = j as f32 / 5.0;
                        por([
                            x + 0.035 * (s * 6.0 - t * 2.0 + i as f32).sin(),
                            0.58 - 0.24 * s - 0.05 * sube,
                        ])
                    })
                    .collect();
                z.linea(&humo, 0.95 * (sube * PI).sin(), 0.6, true);
            }
        }
        Adorno::Interroga if delante => {
            let v = vueltas(t, 14.0).fract() * 4.0;
            for i in 0..3 {
                let ve = suave(i as f32, i as f32 + 0.5, v) * suave(4.0, 3.5, v);
                let [x, y] = [0.66 + 0.15 * i as f32, -0.52 - 0.13 * i as f32];
                z.forma(
                    &aro([x, y - 0.03 * ve], [0.052 * ve * k, 0.052 * ve * k], 9),
                    trazo(0.75, 1.0),
                    todo,
                );
            }
        }
        _ => super::enseres::dibujar(z, que, k, t, capa, ella),
    }
}
