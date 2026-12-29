//! Lo que Undine lleva cuando pasa algo en la app: lo que le cae, lo que se le escapa, el gorro de las madrugadas.
//! Las mismas crestas que `adornos` y `trastos`, que le pasan aquí lo que no es suyo.

use std::f32::consts::{PI, TAU};

use super::adornos::{Adorno, Capa, Ella, aro, corazon, destello, estrella, trazo, vueltas};
use super::trazo::{P, Trazo, suave};

/// Una pieza con cuerpo, sin nada que la recorte.
fn pieza(z: &mut Trazo, puntos: &[P], por: &dyn Fn(P) -> P, cuerpo: f32, aire: f32) {
    let puestos: Vec<P> = puntos.iter().map(|p| por(*p)).collect();
    z.forma(&puestos, trazo(cuerpo, aire), |_| 1.0);
}

/// Un hilo: con `punta`, se afila en los extremos.
fn hilo(z: &mut Trazo, puntos: &[P], por: &dyn Fn(P) -> P, fuerza: f32, ancho: f32, punta: bool) {
    let puestos: Vec<P> = puntos.iter().map(|p| por(*p)).collect();
    z.linea(&puestos, fuerza, ancho, punta);
}

/// Alrededor de `centro`, girado y a su tamaño.
fn puesto([cx, cy]: P, giro: f32, k: f32) -> impl Fn(P) -> P {
    let (s, c) = giro.sin_cos();
    move |[x, y]: P| [cx + (x * c - y * s) * k, cy + (x * s + y * c) * k]
}

/// Una caja con las esquinas algo redondas.
fn caja([ancho, alto]: P) -> [P; 8] {
    let (a, b) = (ancho * 0.86, alto * 0.82);
    [
        [-a, -alto],
        [a, -alto],
        [ancho, -b],
        [ancho, b],
        [a, alto],
        [-a, alto],
        [-ancho, b],
        [-ancho, -b],
    ]
}

/// Una llama que baila.
fn llama(z: &mut Trazo, por: &dyn Fn(P) -> P, [x, y]: P, r: f32, t: f32) {
    let baila = 0.22 * r * (t * 5.3 + x * 9.0).sin();
    pieza(
        z,
        &[
            [x + baila, y - 1.9 * r],
            [x + 0.72 * r + 0.4 * baila, y - 0.55 * r],
            [x + 0.44 * r, y + 0.35 * r],
            [x - 0.44 * r, y + 0.35 * r],
            [x - 0.72 * r + 0.4 * baila, y - 0.55 * r],
        ],
        por,
        1.05,
        1.0,
    );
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
    let crece = |[cx, cy]: P| move |[x, y]: P| [cx + (x - cx) * k, cy + (y - cy) * k];
    let delante = capa == Capa::Delante;
    match que {
        Adorno::Caen if !delante => {
            // Lo que baja hacia sus brazos: tres flechas, cada una donde la otra.
            for i in 0..3 {
                let s = (vueltas(t, 14.0) + i as f32 / 3.0).fract();
                let y = -1.42 + 0.62 * s;
                let ve = (s * PI).sin() * k;
                let a = 0.20 + 0.05 * s;
                z.linea(
                    &[[-a, y - 0.10], [0.0, y + 0.05], [a, y - 0.10]],
                    1.3 * ve,
                    0.95,
                    true,
                );
            }
        }
        Adorno::Bulto if delante => {
            let por = |p: P| cuerpo(crece([0.0, 0.74])(p));
            let caja = caja([0.25, 0.185]).map(|[x, y]| [x, y + 0.755]);
            pieza(z, &caja, &por, 0.20, 2.0);
            hilo(z, &[[0.0, 0.585], [0.0, 0.925]], &por, 1.2, 0.9, false);
            hilo(z, &[[-0.235, 0.75], [0.235, 0.75]], &por, 1.2, 0.9, false);
            for l in [-1.0, 1.0] {
                pieza(
                    z,
                    &[
                        [0.0, 0.575],
                        [l * 0.10, 0.48],
                        [l * 0.165, 0.525],
                        [l * 0.09, 0.585],
                    ],
                    &por,
                    0.5,
                    0.9,
                );
            }
        }
        Adorno::Bulto => {
            for i in 0..6 {
                let a = PI * (1.08 + 0.168 * i as f32);
                let s = (vueltas(t, 10.0) + 0.41 * i as f32).fract();
                let r = 1.02 + 0.20 * s;
                destello(
                    z,
                    [r * a.cos(), 0.02 + 0.98 * r * a.sin()],
                    0.055 * k,
                    1.1 * (s * PI).sin() * k,
                );
            }
        }
        Adorno::SeEscapa if !delante => {
            // Un avión de papel que se va, con su rastro.
            let s = vueltas(t, 6.0).fract();
            let en = |s: f32| [0.50 + 0.66 * s, -0.42 - 0.62 * s - 0.10 * (s * 7.0).sin()];
            let ve = suave(0.0, 0.12, s) * suave(1.0, 0.80, s) * k;
            for i in 1..7 {
                let atras = s - 0.055 * i as f32;
                if atras > 0.0 {
                    z.mancha(en(atras), [0.017, 0.017], ve * (1.2 - 0.15 * i as f32));
                }
            }
            let por = puesto(en(s), -0.62 - 0.35 * (s * 7.0).cos(), ve);
            pieza(
                z,
                &[[0.21, 0.0], [-0.17, -0.115], [-0.10, 0.0]],
                &por,
                0.85,
                1.4,
            );
            pieza(
                z,
                &[[0.21, 0.0], [-0.10, 0.0], [-0.13, 0.085]],
                &por,
                0.35,
                1.0,
            );
        }
        Adorno::Vela if delante => {
            // El gorro de dormir cae hacia un lado y acaba en borla.
            let por = |p: P| cabeza(crece([0.0, -0.46])(p));
            let cae = 0.035 * (t * 1.1).sin();
            pieza(
                z,
                &[
                    [-0.47, -0.42],
                    [-0.41, -0.68],
                    [-0.16, -0.88],
                    [0.18, -0.92],
                    [0.50, -0.78],
                    [0.72 + cae, -0.42],
                    [0.74 + cae, -0.08],
                    [0.65 + cae, -0.10],
                    [0.58, -0.44],
                    [0.45, -0.50],
                    [0.0, -0.53],
                ],
                &por,
                0.34,
                1.6,
            );
            for (x, y) in [
                (-0.24, -0.66),
                (0.04, -0.76),
                (0.32, -0.68),
                (0.56, -0.56),
                (0.66, -0.30),
            ] {
                z.mancha(por([x, y]), [0.032, 0.032], 0.0);
            }
            pieza(
                z,
                &[
                    [-0.52, -0.43],
                    [-0.27, -0.55],
                    [0.0, -0.585],
                    [0.27, -0.55],
                    [0.52, -0.43],
                    [0.50, -0.33],
                    [0.26, -0.43],
                    [0.0, -0.465],
                    [-0.26, -0.43],
                    [-0.50, -0.33],
                ],
                &por,
                0.10,
                1.2,
            );
            pieza(
                z,
                &aro([0.70 + cae, -0.02], [0.085, 0.085], 10),
                &por,
                0.12,
                1.2,
            );
            // Y la vela en su palmatoria.
            let vela = puesto([mano[0], mano[1] - 0.02], 0.0, 1.35 * k);
            pieza(
                z,
                &caja([0.055, 0.13]).map(|[x, y]| [x, y - 0.12]),
                &vela,
                0.14,
                1.2,
            );
            pieza(
                z,
                &[[-0.15, 0.0], [0.15, 0.0], [0.10, 0.065], [-0.10, 0.065]],
                &vela,
                0.55,
                1.2,
            );
            llama(z, &vela, [0.0, -0.285], 0.050, t);
        }
        Adorno::Vela => {
            // El halo de la vela.
            for i in 0..12 {
                let a = i as f32 / 12.0 * TAU + 0.12 * (t * 0.7).sin();
                let r = 0.27 + 0.03 * (t * 5.3 + i as f32).sin();
                z.mancha(
                    [mano[0] + r * a.cos(), mano[1] - 0.43 + r * a.sin()],
                    [0.015, 0.015],
                    0.75 * k,
                );
            }
        }
        Adorno::Tirita if delante => {
            let por = |p: P| cabeza(crece([0.38, -0.40])(p));
            // El chichón, que late, con dos tiritas cruzadas.
            let r = 0.185 + 0.010 * (t * 3.2).sin();
            pieza(z, &aro([0.40, -0.50], [r, r * 0.92], 14), &por, 0.05, 1.8);
            for l in [-1.0, 1.0] {
                let tira = puesto([0.40, -0.51], l * 0.72, 1.0);
                let tira: Vec<P> = caja([0.150, 0.042]).map(&tira).to_vec();
                pieza(z, &tira, &por, 0.82, 0.9);
            }
            z.mancha(por([0.40, -0.51]), [0.022, 0.022], 0.0);
            for i in 0..3 {
                let a = vueltas(t, 9.0) * TAU + i as f32 / 3.0 * TAU;
                let p = [0.46 + 0.36 * a.cos(), -0.78 + 0.10 * a.sin()];
                let lejos = 0.62 + 0.38 * a.sin();
                pieza(z, &estrella(p, 0.075 * lejos, a, 5), &por, 0.9 * lejos, 0.8);
            }
        }
        Adorno::Lazo if delante => {
            let por = |p: P| cabeza(crece([0.0, -0.62])(p));
            let vuela = 0.025 * (t * 2.0).sin();
            for l in [-1.0, 1.0] {
                // Las cintas, detrás de los lazos.
                hilo(
                    z,
                    &[
                        [l * 0.05, -0.62],
                        [l * 0.20, -0.45],
                        [l * (0.24 + vuela), -0.26],
                        [l * (0.36 + vuela), -0.12],
                    ],
                    &por,
                    1.15,
                    1.3,
                    true,
                );
                pieza(
                    z,
                    &[
                        [l * 0.03, -0.66],
                        [l * 0.22, -0.90 + vuela],
                        [l * 0.45, -0.88 + vuela],
                        [l * 0.49, -0.66],
                        [l * 0.40, -0.47],
                        [l * 0.20, -0.52],
                    ],
                    &por,
                    0.62,
                    1.6,
                );
                hilo(
                    z,
                    &[[l * 0.12, -0.67], [l * 0.24, -0.72], [l * 0.34, -0.71]],
                    &por,
                    0.0,
                    0.7,
                    true,
                );
            }
            pieza(z, &aro([0.0, -0.655], [0.080, 0.090], 12), &por, 0.20, 1.6);
        }
        Adorno::Lazo => {
            for i in 0..5 {
                let (x, y) = [
                    (-1.02, -0.42),
                    (1.05, -0.58),
                    (-0.72, -0.98),
                    (0.86, 0.16),
                    (-1.10, 0.34),
                ][i];
                let ve = (vueltas(t, 12.0 + i as f32) + 0.21 * i as f32).fract();
                destello(
                    z,
                    [x, y],
                    (0.07 + 0.02 * (i % 2) as f32) * k,
                    (ve * PI).sin(),
                );
            }
        }
        Adorno::Tarta if delante => {
            let por = |[x, y]: P| cuerpo([x * 0.92 * k, 1.02 + (y - 0.96) * 0.86 * k]);
            // El plato y dos pisos, con el glaseado cayendo.
            pieza(z, &aro([0.0, 0.955], [0.40, 0.045], 16), &por, 0.10, 1.4);
            pieza(
                z,
                &caja([0.31, 0.105]).map(|[x, y]| [x, y + 0.845]),
                &por,
                0.16,
                1.4,
            );
            pieza(
                z,
                &caja([0.20, 0.085]).map(|[x, y]| [x, y + 0.680]),
                &por,
                0.16,
                1.2,
            );
            for (ancho, alto, n) in [(0.30, 0.765, 5), (0.19, 0.612, 3)] {
                let onda: Vec<P> = (0..=n * 2)
                    .map(|i| {
                        let s = i as f32 / (n * 2) as f32;
                        let baja = if i % 2 == 1 { 0.055 } else { 0.012 };
                        [-ancho + 2.0 * ancho * s, alto + baja]
                    })
                    .collect();
                hilo(z, &onda, &por, 1.25, 1.0, false);
            }
            for x in [-0.115, 0.0, 0.115] {
                pieza(
                    z,
                    &caja([0.017, 0.055]).map(|[a, y]| [x + a, y + 0.542]),
                    &por,
                    0.7,
                    0.8,
                );
                llama(z, &por, [x, 0.462], 0.028, t);
            }
        }
        Adorno::Tarta => {
            for i in 0..14 {
                let i = i as f32;
                let s = (vueltas(t, 7.0 + (i * 3.0) % 5.0) + i * 0.618).fract();
                let x = -1.35 + 2.6 * (i * 0.713).fract();
                let a = t * 2.2 + i;
                let y = -1.05 + 2.0 * s;
                let (dx, dy) = (0.030 * a.cos(), 0.030 * a.sin());
                z.linea(
                    &[[x - dx, y - dy], [x + dx, y + dy]],
                    1.25 * (s * PI).sin() * k,
                    0.8,
                    false,
                );
            }
        }
        Adorno::Cable if delante => {
            // La clavija en una mano; el enchufe, en la otra. No llegan.
            let chispa = suave(0.72, 0.80, vueltas(t, 9.0).fract());
            for (l, [x, y]) in [(-1.0, otra), (1.0, mano)] {
                let por = puesto([x, y - 0.03], 0.0, 1.22 * k);
                let cae: Vec<P> = (0..7)
                    .map(|i| {
                        let s = i as f32 / 6.0;
                        [
                            l * (0.10 + 0.46 * s),
                            0.36 * s + 0.09 * (s * 5.0 + t * 1.4 + l).sin() * s,
                        ]
                    })
                    .collect();
                hilo(z, &cae, &por, 1.15, 1.0, true);
                pieza(
                    z,
                    &caja([0.095, 0.082]).map(|[a, b]| [a + l * 0.02, b]),
                    &por,
                    0.42,
                    1.6,
                );
                if l > 0.0 {
                    for b in [-0.036, 0.036] {
                        hilo(z, &[[-0.075, b], [-0.185, b]], &por, 1.3, 0.75, false);
                    }
                } else {
                    for b in [-0.036, 0.036] {
                        z.mancha(por([0.075, b]), [0.024, 0.019], 0.0);
                    }
                }
            }
            let medio = [(mano[0] + otra[0]) / 2.0, (mano[1] + otra[1]) / 2.0 - 0.03];
            for i in 0..5 {
                let a = i as f32 / 5.0 * TAU + 0.5;
                let (s, c) = a.sin_cos();
                z.linea(
                    &[
                        [medio[0] + 0.045 * c, medio[1] + 0.045 * s],
                        [medio[0] + 0.120 * c, medio[1] + 0.120 * s],
                    ],
                    1.3 * chispa * k,
                    0.7,
                    true,
                );
            }
        }
        Adorno::Escoba if delante => {
            let barre = 0.16 * (t * 3.0).sin();
            let por = puesto([mano[0], mano[1] - 0.10], barre * 0.55 + 0.10, 0.80 * k);
            hilo(z, &[[0.0, -0.52], [0.0, 0.46]], &por, 1.35, 1.25, false);
            pieza(
                z,
                &[
                    [-0.070, 0.40],
                    [0.070, 0.40],
                    [0.135, 0.58],
                    [0.200, 0.86],
                    [0.0, 0.82],
                    [-0.200, 0.86],
                    [-0.135, 0.58],
                ],
                &por,
                0.22,
                1.6,
            );
            for x in [-0.085, 0.0, 0.085] {
                hilo(
                    z,
                    &[[x * 0.5, 0.52], [x, 0.66], [x * 1.4, 0.80]],
                    &por,
                    1.0,
                    0.6,
                    true,
                );
            }
            hilo(
                z,
                &[[-0.105, 0.505], [0.105, 0.505]],
                &por,
                1.35,
                0.9,
                false,
            );
            // Lo que levanta.
            for i in 0..5 {
                let s = (vueltas(t, 15.0) + 0.2 * i as f32).fract();
                z.mancha(
                    [
                        mano[0] - 0.24 - 0.34 * s - 0.05 * i as f32,
                        0.98 - 0.24 * (s * PI).sin(),
                    ],
                    [0.024, 0.024],
                    1.1 * (1.0 - s) * k,
                );
            }
        }
        Adorno::GafasSol if delante => {
            let por = |p: P| cabeza([p[0], p[1] - 0.5 * (1.0 - k)]);
            for l in [-1.0, 1.0] {
                pieza(
                    z,
                    &[
                        [l * 0.045, 0.005],
                        [l * 0.20, -0.025],
                        [l * 0.355, -0.005],
                        [l * 0.350, 0.115],
                        [l * 0.255, 0.215],
                        [l * 0.110, 0.200],
                        [l * 0.050, 0.110],
                    ],
                    &por,
                    1.30,
                    1.2,
                );
                // El brillo pasa por los cristales.
                let s = suave(0.55, 0.95, vueltas(t, 7.0).fract());
                let x = l * 0.20 - 0.13 + 0.26 * s;
                for b in [0.0, 0.045] {
                    hilo(
                        z,
                        &[[x + b - 0.03, 0.155], [x + b + 0.03, 0.025]],
                        &por,
                        0.0,
                        0.8,
                        false,
                    );
                    z.mancha(por([x + b, 0.09]), [0.014, 0.050], 0.0);
                }
                hilo(
                    z,
                    &[[l * 0.35, 0.020], [l * 0.46, 0.005], [l * 0.50, 0.030]],
                    &por,
                    1.2,
                    0.9,
                    true,
                );
            }
            hilo(
                z,
                &[[-0.055, 0.035], [0.0, 0.020], [0.055, 0.035]],
                &por,
                1.3,
                1.0,
                false,
            );
        }
        Adorno::GafasSol => {
            // El sol, asomado detrás.
            let c = [0.88, -0.74];
            pieza(z, &aro(c, [0.20 * k, 0.20 * k], 18), &|p| p, 0.62, 1.0);
            for i in 0..12 {
                let a = i as f32 / 12.0 * TAU + vueltas(t, 1.0) * TAU;
                let largo = if i % 2 == 0 { 0.13 } else { 0.08 };
                let (s, co) = a.sin_cos();
                z.linea(
                    &[
                        [c[0] + 0.26 * co * k, c[1] + 0.26 * s * k],
                        [
                            c[0] + (0.26 + largo) * co * k,
                            c[1] + (0.26 + largo) * s * k,
                        ],
                    ],
                    1.15 * k,
                    0.85,
                    true,
                );
            }
        }
        Adorno::Farolillo if delante => {
            let mece = 0.16 * (t * 1.7).sin();
            let por = puesto([mano[0], mano[1] - 0.02], mece, k);
            hilo(z, &[[0.0, 0.0], [0.0, 0.12]], &por, 1.2, 0.8, false);
            pieza(z, &aro([0.0, 0.33], [0.175, 0.205], 16), &por, 0.16, 1.8);
            for x in [0.60, 0.0] {
                for l in [-1.0, 1.0] {
                    hilo(
                        z,
                        &[
                            [l * 0.05 * x, 0.14],
                            [l * 0.175 * x, 0.33],
                            [l * 0.05 * x, 0.52],
                        ],
                        &por,
                        0.75,
                        0.55,
                        true,
                    );
                }
            }
            for y in [0.135, 0.525] {
                pieza(
                    z,
                    &caja([0.085, 0.024]).map(|[a, b]| [a, b + y]),
                    &por,
                    0.9,
                    0.9,
                );
            }
            llama(z, &por, [0.0, 0.365], 0.052, t);
            hilo(
                z,
                &[[0.0, 0.55], [0.02, 0.63], [0.0, 0.70]],
                &por,
                1.1,
                0.8,
                true,
            );
        }
        Adorno::Farolillo => {
            let c = [0.86, -0.84];
            let luna: Vec<P> = (0..14)
                .map(|i| {
                    let a = PI * (0.32 + 1.36 * i as f32 / 13.0);
                    [c[0] + 0.23 * k * a.cos(), c[1] + 0.23 * k * a.sin()]
                })
                .chain((0..10).map(|i| {
                    let a = PI * (1.56 - 1.12 * i as f32 / 9.0);
                    [
                        c[0] + (0.085 + 0.175 * a.cos()) * k,
                        c[1] + 0.175 * k * a.sin(),
                    ]
                }))
                .collect();
            pieza(z, &luna, &|p| p, 0.75, 1.0);
            for i in 0..6 {
                let (x, y) = [
                    (0.44, -1.14),
                    (1.22, -0.44),
                    (-0.44, -1.14),
                    (-1.22, -1.08),
                    (1.18, -1.18),
                    (-1.14, 0.18),
                ][i];
                let ve = 0.45 + 0.55 * (t * 1.1 + i as f32 * 1.9).sin().abs();
                destello(z, [x, y], 0.045 * k, ve * k);
            }
        }
        Adorno::Estruendo if !delante => {
            // Lo que grita, a los dos lados: rayos que llegan hasta sus manos.
            for l in [-1.0, 1.0] {
                for i in 0..3 {
                    let s = (vueltas(t, 22.0) + i as f32 / 3.0).fract();
                    let lejos = 1.36 - 0.44 * s;
                    let ve = (s * PI).sin() * k;
                    let alto = 0.12 + 0.20 * (1.0 - s);
                    z.linea(
                        &[
                            [l * lejos, -0.10 - alto],
                            [l * (lejos - 0.07), -0.10 - alto * 0.35],
                            [l * (lejos + 0.05), -0.10 + alto * 0.10],
                            [l * (lejos - 0.05), -0.10 + alto],
                        ],
                        1.35 * ve,
                        1.0,
                        false,
                    );
                }
            }
        }
        Adorno::Pergamino if delante => {
            let por = |p: P| cuerpo(crece([0.0, 0.50])(p));
            // Se desenrolla y sigue por debajo del agua.
            let onda = |y: f32| 0.022 * (y * 7.0 - t * 1.6).sin();
            let mut hoja: Vec<P> = (0..8)
                .map(|i| {
                    let y = 0.52 + 0.115 * i as f32;
                    [-0.29 + onda(y), y]
                })
                .collect();
            hoja.extend((0..8).rev().map(|i| {
                let y = 0.52 + 0.115 * i as f32;
                [0.29 + onda(y), y]
            }));
            pieza(z, &hoja, &por, 0.05, 1.8);
            for i in 0..6 {
                let s = (vueltas(t, 6.0) + i as f32 / 6.0).fract();
                let y = 0.60 + 0.60 * (1.0 - s);
                let largo = 0.12 + 0.09 * ((i * 7) % 5) as f32 / 4.0;
                let ve = suave(0.0, 0.10, s) * suave(1.0, 0.90, s);
                hilo(
                    z,
                    &[
                        [-0.20 + onda(y), y],
                        [-0.20 + 2.0 * largo * 0.95 + onda(y), y],
                    ],
                    &por,
                    0.95 * ve,
                    0.62,
                    false,
                );
            }
            pieza(
                z,
                &caja([0.355, 0.050]).map(|[a, b]| [a, b + 0.515]),
                &por,
                0.40,
                1.4,
            );
            for l in [-1.0, 1.0] {
                pieza(
                    z,
                    &aro([l * 0.375, 0.515], [0.040, 0.062], 10),
                    &por,
                    0.95,
                    0.9,
                );
            }
        }
        Adorno::Reloj if delante => {
            let mece = 0.20 * (t * 1.9).sin();
            let por = puesto([mano[0], mano[1] - 0.02], mece, k);
            for i in 0..5 {
                z.mancha(por([0.0, 0.020 + 0.030 * i as f32]), [0.014, 0.014], 1.3);
            }
            pieza(
                z,
                &caja([0.032, 0.026]).map(|[a, b]| [a, b + 0.165]),
                &por,
                0.9,
                0.8,
            );
            pieza(z, &aro([0.0, 0.365], [0.180, 0.180], 20), &por, 0.05, 1.8);
            for i in 0..4 {
                let a = i as f32 / 4.0 * TAU;
                z.mancha(
                    por([0.128 * a.cos(), 0.365 + 0.128 * a.sin()]),
                    [0.014, 0.014],
                    1.2,
                );
            }
            // La que corre va a saltos, como las de verdad.
            let v = vueltas(t, 120.0);
            let salto = v.floor() + suave(0.0, 0.25, v.fract());
            for (a, largo) in [(-0.9_f32, 0.070), (salto * TAU / 12.0, 0.112)] {
                let (s, c) = a.sin_cos();
                hilo(
                    z,
                    &[[0.0, 0.365], [largo * s, 0.365 - largo * c]],
                    &por,
                    1.3,
                    0.72,
                    false,
                );
            }
        }
        Adorno::Dobles => {
            // La misma ficha, dos veces: una nítida y otra que se le separa y vuelve.
            if !delante {
                return;
            }
            let separa = 0.5 + 0.5 * (t * 1.3).sin();
            for (l, [x, y]) in [(-1.0, otra), (1.0, mano)] {
                let por = puesto([x + l * (0.10 + 0.05 * separa), y - 0.24], l * 0.10, k);
                pieza(z, &caja([0.150, 0.200]), &por, 0.22, 1.6);
                pieza(z, &corazon([0.0, -0.045], 0.068), &por, 0.95, 0.9);
                for y in [0.085, 0.130] {
                    hilo(z, &[[-0.080, y], [0.080, y]], &por, 0.95, 0.6, false);
                }
            }
            for i in 0..2 {
                let y = -1.12 - 0.075 * i as f32;
                hilo(z, &[[-0.13, y], [0.13, y]], &|p| p, 1.2 * k, 0.95, false);
            }
        }
        Adorno::Maleta => {
            if !delante {
                return;
            }
            let bota = 0.018 * (t * 4.4).sin().abs();
            let por = puesto([0.86, 0.92 - bota], 0.06, k);
            let mut asa = vec![
                [-0.10, -0.24],
                [-0.09, -0.355],
                [0.09, -0.355],
                [0.10, -0.24],
            ];
            hilo(z, &asa, &por, 1.25, 1.1, false);
            asa.clear();
            pieza(z, &caja([0.33, 0.25]), &por, 0.24, 2.0);
            for x in [-0.215, 0.215] {
                hilo(z, &[[x, -0.24], [x, 0.24]], &por, 1.1, 0.85, false);
            }
            // Las pegatinas de donde ha estado.
            pieza(
                z,
                &estrella([-0.075, -0.075], 0.090, 0.3, 5),
                &por,
                0.95,
                0.9,
            );
            pieza(z, &corazon([0.085, 0.070], 0.068), &por, 0.95, 0.9);
        }
        _ => {}
    }
}
