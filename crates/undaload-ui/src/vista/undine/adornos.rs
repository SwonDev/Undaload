//! Lo que Undine se pone o saca según lo que esté pasando: cada cosa, con unas pocas crestas del mismo mar.

use std::f32::consts::{PI, TAU};

use super::trazo::{Forma, P, Trazo};

/// Lo que lleva. Solo una cosa a la vez.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Adorno {
    #[default]
    Nada,
    Ordenador,
    Catalejo,
    Gafas,
    Fantasma,
    Corazones,
    Cascos,
    Mando,
    Libro,
    Varita,
    Lupa,
    Globo,
    Casco,
    Cinta,
    Chef,
    Pez,
    Estrellas,
    Lagrimas,
    Balon,
    Palomitas,
    Navidad,
    Pincel,
    Sombrero,
    Parche,
    Corona,
    Capa,
    Petalos,
    Antena,
    Matraz,
    Mariposas,
    Gatito,
    Capucha,
    Mapa,
    Flotador,
    Paraguas,
    Fiesta,
    Bruja,
    Volante,
    Guitarra,
    Batuta,
    Micro,
    Abanico,
    Birrete,
    Martillo,
    Escudo,
    Loto,
    Pluma,
    Bufanda,
    Dragon,
    Vapor,
    Medalla,
    Exclama,
    Saluda,
    Ramo,
    Pompones,
    Laurel,
    Sueño,
    Pompas,
    Cana,
    Barquito,
    Malabares,
    Notas,
    Peine,
    Helado,
    Dibuja,
    Taza,
    Interroga,
    Caen,
    Bulto,
    SeEscapa,
    Vela,
    Tirita,
    Lazo,
    Tarta,
    Cable,
    Escoba,
    GafasSol,
    Farolillo,
    Estruendo,
    Pergamino,
    Reloj,
    Dobles,
    Maleta,
}

impl Adorno {
    /// ¿Se lleva en la cabeza o en la cara?
    pub fn en_la_cabeza(self) -> bool {
        matches!(
            self,
            Self::Gafas
                | Self::Cascos
                | Self::Casco
                | Self::Cinta
                | Self::Chef
                | Self::Navidad
                | Self::Sombrero
                | Self::Parche
                | Self::Corona
                | Self::Antena
                | Self::Capucha
                | Self::Fiesta
                | Self::Bruja
                | Self::Birrete
                | Self::Laurel
                | Self::Lazo
                | Self::GafasSol
                | Self::Catalejo
                | Self::Capa
                | Self::Flotador
                | Self::Volante
                | Self::Martillo
                | Self::Vela
        )
    }

    /// ¿Se lleva al cuello o a los hombros?
    pub fn al_cuello(self) -> bool {
        matches!(
            self,
            Self::Bufanda
                | Self::Capa
                | Self::Dragon
                | Self::Medalla
                | Self::Cascos
                | Self::Capucha
        )
    }
}

/// Cuándo toca dibujarlo respecto a ella.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Capa {
    Detras,
    Delante,
}

pub(super) fn trazo(cuerpo: f32, aire: f32) -> Forma {
    Forma {
        cuerpo,
        cresta: 1.0,
        ancho: 0.62,
        sombra: 1.0,
        aire,
    }
}

pub(super) fn aro([x, y]: P, [rx, ry]: P, n: usize) -> Vec<P> {
    (0..n)
        .map(|i| {
            let a = i as f32 / n as f32 * TAU;
            [x + rx * a.cos(), y + ry * a.sin()]
        })
        .collect()
}

pub fn corazon([x, y]: P, r: f32) -> Vec<P> {
    [
        [0.0, 0.95],
        [-0.70, 0.30],
        [-0.98, -0.25],
        [-0.62, -0.78],
        [-0.18, -0.68],
        [0.0, -0.32],
        [0.18, -0.68],
        [0.62, -0.78],
        [0.98, -0.25],
        [0.70, 0.30],
    ]
    .map(|[a, b]| [x + a * r, y + b * r])
    .to_vec()
}

pub fn estrella([x, y]: P, r: f32, giro: f32, puntas: usize) -> Vec<P> {
    (0..puntas * 2)
        .map(|i| {
            let a = i as f32 / (puntas * 2) as f32 * TAU - PI / 2.0 + giro;
            let r = if i % 2 == 0 { r } else { r * 0.46 };
            [x + r * a.cos(), y + r * a.sin()]
        })
        .collect()
}

/// Un destello de cuatro puntas.
pub fn destello(z: &mut Trazo, [x, y]: P, r: f32, fuerza: f32) {
    z.linea(&[[x - r, y], [x, y], [x + r, y]], fuerza, 0.42, true);
    z.linea(
        &[[x, y - r * 1.3], [x, y], [x, y + r * 1.3]],
        fuerza,
        0.42,
        true,
    );
}

/// Cuántas veces ha pasado algo que ocurre `n` veces en lo que tarda todo en volver a empezar.
pub(super) fn vueltas(t: f32, n: f32) -> f32 {
    t / super::figura::VUELTA * n
}

/// Lo que sube y se deshace, repartido alrededor: dónde va el `i` de `n`, y cuánto se ve.
pub(super) fn sube(i: usize, t: f32, prisa: f32) -> (P, f32) {
    let azar = |k: f32| {
        ((i as f32 * 12.9898 + k * 78.233).sin() * 43_758.547)
            .fract()
            .abs()
    };
    let s = (t * prisa / TAU + azar(1.0)).fract();
    (
        [
            (azar(2.0) - 0.5) * 2.0 + 0.08 * (t * 1.2 + i as f32).sin(),
            0.45 - 1.5 * s,
        ],
        (s * PI).sin(),
    )
}

/// Dónde están sus partes: las manos, y lo que lleva un punto de la cabeza o del cuerpo a donde está ahora.
pub struct Ella<'a> {
    pub mano: P,
    /// La mano izquierda.
    pub otra: P,
    pub cabeza: &'a dyn Fn(P) -> P,
    pub cuerpo: &'a dyn Fn(P) -> P,
}

/// `k`, cuánto ha salido, de 0 a 1.
#[allow(
    clippy::too_many_lines,
    reason = "un dibujo por rama, y ninguna decide nada"
)]
pub fn dibujar(z: &mut Trazo, que: Adorno, k: f32, t: f32, capa: Capa, ella: &Ella<'_>) {
    let Ella {
        mano,
        cabeza,
        cuerpo,
        ..
    } = *ella;
    if k <= 0.02 {
        return;
    }
    let todo = |_: P| 1.0;
    let con =
        |puntos: &[P], por: &dyn Fn(P) -> P| puntos.iter().map(|p| por(*p)).collect::<Vec<P>>();
    // Lo que se lleva puesto crece desde su sitio.
    let crece = |[cx, cy]: P| move |[x, y]: P| [cx + (x - cx) * k, cy + (y - cy) * k];
    let delante = capa == Capa::Delante;
    match que {
        Adorno::Nada => {}
        Adorno::Gafas if delante => {
            for l in [-1.0, 1.0] {
                let mut lente = aro([l * 0.182, 0.095], [0.142, 0.136], 14);
                lente.push(lente[0]);
                z.linea(&con(&lente, cabeza), 1.25 * k, 0.60, false);
                z.linea(
                    &con(
                        &[[l * 0.32, 0.075], [l * 0.40, 0.045], [l * 0.47, 0.055]],
                        cabeza,
                    ),
                    1.1 * k,
                    0.55,
                    false,
                );
                // Un reflejo las cruza de vez en cuando.
                let brillo = (vueltas(t, 13.0) + l * 0.02).rem_euclid(1.0) * 5.0;
                if brillo < 1.0 {
                    let x = l * 0.182 - 0.10 + 0.20 * brillo;
                    z.linea(
                        &con(&[[x + 0.045, 0.0], [x - 0.045, 0.19]], cabeza),
                        1.3 * (brillo * PI).sin() * k,
                        0.7,
                        true,
                    );
                }
            }
            z.linea(
                &con(&[[-0.045, 0.080], [0.0, 0.062], [0.045, 0.080]], cabeza),
                1.2 * k,
                0.55,
                false,
            );
        }
        Adorno::Ordenador if delante => {
            let c = crece([0.0, 0.96]);
            let por = |p: P| cuerpo(c(p));
            z.forma(
                &con(
                    &[
                        [-0.30, 0.60],
                        [-0.33, 0.57],
                        [0.0, 0.555],
                        [0.33, 0.57],
                        [0.35, 0.60],
                        [0.375, 0.78],
                        [0.385, 0.95],
                        [0.0, 0.965],
                        [-0.385, 0.95],
                        [-0.375, 0.78],
                    ],
                    &por,
                ),
                trazo(0.20, 1.6),
                todo,
            );
            // La ola de la marca, en la tapa.
            let espiral: Vec<P> = (0..12)
                .map(|i| {
                    let s = i as f32 / 11.0;
                    let a = 2.6 + s * 6.4;
                    [
                        0.082 * (1.0 - 0.72 * s) * a.cos(),
                        0.765 + 0.078 * (1.0 - 0.72 * s) * a.sin(),
                    ]
                })
                .collect();
            z.linea(&con(&espiral, &por), 1.2, 0.66, false);
            z.forma(
                &con(
                    &[
                        [-0.46, 0.955],
                        [0.46, 0.955],
                        [0.48, 0.99],
                        [0.40, 1.01],
                        [-0.40, 1.01],
                        [-0.48, 0.99],
                    ],
                    &por,
                ),
                trazo(0.45, 1.0),
                todo,
            );
            // La luz de la pantalla le da en la cara: unos y ceros que suben.
            for i in 0..9 {
                let s = (t * 0.55 / TAU * 2.0 + i as f32 * 0.371).fract();
                let x = ((i * 37 % 17) as f32 / 16.0 - 0.5) * 0.56;
                z.mancha(
                    por([x, 0.55 - 0.26 * s]),
                    [0.011, 0.016],
                    0.95 * (s * PI).sin(),
                );
            }
        }
        Adorno::Catalejo if delante => {
            // Mira el horizonte de lado a lado.
            let a = -0.10 + 0.10 * (t * 0.7).sin();
            let (s, c) = a.sin_cos();
            let eje = |u: f32, v: f32| cabeza([0.20 + (u * c - v * s) * k, 0.09 + u * s + v * c]);
            for (de, a, g) in [
                (0.02, 0.26, 0.050),
                (0.24, 0.48, 0.066),
                (0.46, 0.70, 0.084),
            ] {
                z.forma(
                    &[
                        eje(de, -g),
                        eje(a, -g * 1.05),
                        eje(a + 0.012, 0.0),
                        eje(a, g * 1.05),
                        eje(de, g),
                        eje(de - 0.012, 0.0),
                    ],
                    trazo(0.26, 1.2),
                    todo,
                );
            }
            let brillo = 0.5 + 0.5 * (t * 1.9).sin();
            destello(z, eje(0.78, 0.0), 0.06 + 0.03 * brillo, 0.9 * brillo * k);
        }
        Adorno::Fantasma if !delante || k > 0.0 => {
            if delante {
                return;
            }
            // Asoma por detrás, y se esconde si se le mira mucho.
            let asoma = 0.5 + 0.5 * (t * 0.8).sin();
            let (x, y) = (
                0.86 + 0.10 * asoma,
                -0.42 - 0.10 * asoma + 0.03 * (t * 1.7).sin(),
            );
            let r = 0.21 * k;
            let mut forma = vec![
                [x - r, y + r * 0.9],
                [x - r * 0.98, y - r * 0.1],
                [x - r * 0.62, y - r * 0.86],
                [x, y - r * 1.12],
                [x + r * 0.62, y - r * 0.86],
                [x + r * 0.98, y - r * 0.1],
                [x + r, y + r * 0.9],
            ];
            for i in 0..5 {
                let u = 1.0 - (i as f32 + 0.5) / 5.0 * 2.0;
                let baja = if i % 2 == 0 { 1.22 } else { 0.92 };
                forma.push([
                    x + r * u * 0.9,
                    y + r * (baja + 0.10 * (t * 2.1 + i as f32).sin()),
                ]);
            }
            z.forma(&forma, trazo(0.16, 1.4), todo);
            for l in [-1.0, 1.0] {
                z.mancha([x + l * r * 0.34, y - r * 0.28], [r * 0.15, r * 0.23], 1.3);
            }
            z.mancha([x, y + r * 0.22], [r * 0.16, r * 0.20], 1.2);
        }
        Adorno::Corazones => {
            let (de, a) = if delante { (4, 9) } else { (0, 4) };
            for i in de..a {
                let ([x, y], ve) = sube(i, t, 0.8);
                let r = (0.080 + 0.045 * ((i * 7 % 5) as f32 / 4.0)) * ve * k;
                if r > 0.012 {
                    z.forma(&corazon([x * 1.10, y], r), trazo(0.85, 2.0), todo);
                }
            }
        }
        Adorno::Cascos if delante => {
            z.linea(
                &con(
                    &[
                        [-0.55, 0.0],
                        [-0.53, -0.36],
                        [-0.30, -0.63],
                        [0.02, -0.70],
                        [0.34, -0.61],
                        [0.55, -0.34],
                        [0.57, 0.0],
                    ],
                    cabeza,
                ),
                1.3 * k,
                1.15,
                false,
            );
            let ritmo = 1.0 + 0.06 * (t * 4.0).sin().max(0.0);
            for l in [-1.0, 1.0] {
                z.forma(
                    &con(
                        &aro(
                            [l * 0.55 + 0.01, 0.08],
                            [0.085 * k * ritmo, 0.150 * k * ritmo],
                            12,
                        ),
                        cabeza,
                    ),
                    trazo(0.62, 1.4),
                    todo,
                );
            }
            for i in 0..5 {
                let ([x, y], ve) = sube(i + 20, t, 0.9);
                if ve * k < 0.2 {
                    continue;
                }
                let [x, y] = [x * 0.55 + if i % 2 == 0 { 0.85 } else { -0.95 }, y];
                z.mancha([x, y], [0.036 * ve, 0.028 * ve], 1.2);
                z.linea(
                    &[[x + 0.030, y], [x + 0.030, y - 0.13], [x + 0.085, y - 0.10]],
                    1.05 * ve * k,
                    0.5,
                    false,
                );
            }
        }
        Adorno::Mando if delante => {
            let por = |p: P| cuerpo(crece([0.0, 0.80])(p));
            let ladea = 0.05 * (t * 1.9).sin();
            let por = |[x, y]: P| por([x, y + x * ladea]);
            z.forma(
                &con(
                    &[
                        [-0.20, 0.69],
                        [0.0, 0.705],
                        [0.20, 0.69],
                        [0.30, 0.74],
                        [0.35, 0.90],
                        [0.29, 0.95],
                        [0.18, 0.86],
                        [0.0, 0.855],
                        [-0.18, 0.86],
                        [-0.29, 0.95],
                        [-0.35, 0.90],
                        [-0.30, 0.74],
                    ],
                    &por,
                ),
                trazo(0.24, 1.6),
                todo,
            );
            z.linea(
                &con(&[[-0.235, 0.785], [-0.135, 0.785]], &por),
                1.2,
                0.62,
                false,
            );
            z.linea(
                &con(&[[-0.185, 0.740], [-0.185, 0.830]], &por),
                1.2,
                0.62,
                false,
            );
            let pulsa = (t * 3.1).sin() > 0.2;
            z.mancha(
                por([0.15, 0.805]),
                [0.024, 0.024],
                if pulsa { 1.3 } else { 0.7 },
            );
            z.mancha(
                por([0.22, 0.765]),
                [0.024, 0.024],
                if pulsa { 0.7 } else { 1.3 },
            );
        }
        Adorno::Libro if delante => {
            let por = |p: P| cuerpo(crece([0.0, 0.88])(p));
            for l in [-1.0, 1.0] {
                z.forma(
                    &con(
                        &[
                            [0.0, 0.70],
                            [l * 0.16, 0.655],
                            [l * 0.35, 0.685],
                            [l * 0.37, 0.90],
                            [l * 0.17, 0.875],
                            [0.0, 0.925],
                        ],
                        &por,
                    ),
                    trazo(0.16, 1.4),
                    todo,
                );
                for i in 0..3 {
                    let y = 0.735 + 0.048 * i as f32;
                    z.linea(
                        &con(
                            &[[l * 0.07, y + 0.005], [l * 0.18, y - 0.015], [l * 0.29, y]],
                            &por,
                        ),
                        0.8,
                        0.45,
                        true,
                    );
                }
            }
            // Pasa la hoja.
            let pasa = vueltas(t, 19.0).fract() * 3.0;
            if pasa < 1.0 {
                let x = 0.34 * (pasa * PI).cos();
                let alza = 0.13 * (pasa * PI).sin();
                z.linea(
                    &con(
                        &[[0.0, 0.70], [x * 0.6, 0.66 - alza], [x, 0.69 - alza]],
                        &por,
                    ),
                    1.1,
                    0.5,
                    false,
                );
                z.linea(
                    &con(&[[x, 0.69 - alza], [x, 0.90 - alza * 0.7]], &por),
                    1.1,
                    0.5,
                    false,
                );
            }
        }
        Adorno::Varita if delante => {
            let mueve = 0.35 * (t * 1.6).sin();
            let (s, c) = (-1.05 + mueve).sin_cos();
            let punta = [mano[0] + 0.36 * c * k, mano[1] + 0.36 * s * k];
            z.linea(&[mano, punta], 1.3, 0.8, false);
            z.forma(
                &estrella(punta, 0.095 * k, t * 0.6, 5),
                trazo(0.8, 1.2),
                todo,
            );
            for i in 0..8 {
                let v = (t * 1.1 / TAU * 3.0 + i as f32 / 8.0).fract();
                let a = -1.05 + 0.35 * ((t - v * 0.9) * 1.6).sin();
                let r = 0.40 + 0.35 * v;
                destello(
                    z,
                    [
                        mano[0] + r * a.cos() + 0.10 * (i as f32).sin(),
                        mano[1] + r * a.sin() + 0.25 * v,
                    ],
                    0.035 * (1.0 - v),
                    (1.0 - v) * k,
                );
            }
        }
        Adorno::Lupa if delante => {
            let c = cabeza([0.185, 0.095]);
            let mut borde = aro(c, [0.185 * k, 0.185 * k], 16);
            borde.push(borde[0]);
            z.linea(&borde, 1.3, 0.85, false);
            z.linea(
                &[[c[0] + 0.13 * k, c[1] + 0.14 * k], mano],
                1.35,
                1.1,
                false,
            );
            z.linea(
                &[[c[0] - 0.11, c[1] - 0.10], [c[0] - 0.045, c[1] - 0.145]],
                0.9 * k,
                0.5,
                true,
            );
        }
        Adorno::Globo => {
            let y = mano[1] - 0.62 * k + 0.02 * (t * 1.3).sin();
            let x = mano[0] + 0.14 + 0.05 * (t * 0.9).sin();
            if delante {
                z.linea(
                    &[
                        mano,
                        [mano[0] + 0.10, (mano[1] + y) * 0.5 + 0.1],
                        [x, y + 0.20 * k],
                    ],
                    0.9,
                    0.42,
                    false,
                );
                z.forma(
                    &[
                        [x, y - 0.21 * k],
                        [x + 0.17 * k, y - 0.08 * k],
                        [x + 0.13 * k, y + 0.10 * k],
                        [x, y + 0.20 * k],
                        [x - 0.13 * k, y + 0.10 * k],
                        [x - 0.17 * k, y - 0.08 * k],
                    ],
                    trazo(0.34, 1.4),
                    todo,
                );
                z.linea(
                    &[
                        [x - 0.09 * k, y - 0.02],
                        [x - 0.075 * k, y - 0.10 * k],
                        [x - 0.02, y - 0.145 * k],
                    ],
                    1.0,
                    0.5,
                    true,
                );
            }
        }
        Adorno::Casco => {
            if delante {
                let c = cabeza([0.0, -0.12]);
                let r = 0.80 * k;
                let mut borde = aro(c, [r, r * 0.94], 26);
                borde.push(borde[0]);
                z.linea(&borde, 1.15 * k, 0.72, false);
                z.linea(
                    &[
                        [c[0] - r * 0.80, c[1] - r * 0.18],
                        [c[0] - r * 0.66, c[1] - r * 0.50],
                        [c[0] - r * 0.38, c[1] - r * 0.70],
                    ],
                    0.95 * k,
                    0.7,
                    true,
                );
            } else {
                for i in 0..12 {
                    let i = i as f32;
                    let (x, y) = (
                        (i * 2.399).cos() * (0.75 + 0.06 * i),
                        (i * 2.399).sin() * (0.55 + 0.05 * i) - 0.1,
                    );
                    destello(
                        z,
                        [x, y],
                        0.045,
                        k * (0.35 + 0.65 * (t * 1.1 + i * 1.9).sin().max(0.0)),
                    );
                }
                // Un planeta pequeño, con su anillo.
                let [x, y] = [1.04, -0.62];
                z.forma(
                    &aro([x, y], [0.10 * k, 0.10 * k], 12),
                    trazo(0.4, 1.0),
                    todo,
                );
                z.linea(
                    &[
                        [x - 0.19 * k, y + 0.05],
                        [x, y + 0.045],
                        [x + 0.19 * k, y - 0.05],
                    ],
                    1.1 * k,
                    0.5,
                    true,
                );
            }
        }
        Adorno::Cinta => {
            if delante {
                z.forma(
                    &con(
                        &[
                            [-0.545, -0.30],
                            [-0.28, -0.265],
                            [0.0, -0.255],
                            [0.28, -0.265],
                            [0.54, -0.30],
                            [0.555, -0.20],
                            [0.29, -0.16],
                            [0.0, -0.15],
                            [-0.29, -0.16],
                            [-0.555, -0.20],
                        ],
                        cabeza,
                    ),
                    trazo(0.70 * k, 1.0),
                    |_| k,
                );
            } else {
                // Las puntas de la cinta y las líneas de velocidad.
                for i in 0..2 {
                    let i = i as f32;
                    let cola: Vec<P> = (0..6)
                        .map(|j| {
                            let s = j as f32 / 5.0;
                            [
                                0.52 + 0.55 * s * k,
                                -0.20
                                    + 0.10 * i
                                    + 0.07 * (s * 5.0 - t * 4.1 + i).sin() * s
                                    + 0.10 * s * (i - 0.5),
                            ]
                        })
                        .collect();
                    z.linea(&con(&cola, cabeza), 1.2 * k, 0.95, true);
                }
                for i in 0..7 {
                    let s = (t * 2.0 / TAU * 3.0 + i as f32 * 0.387).fract();
                    let y = -0.85 + 1.75 * (i as f32 * 0.618).fract();
                    let x = 1.35 - 2.9 * s;
                    z.linea(
                        &[[x, y], [x + 0.35, y], [x + 0.70, y]],
                        1.2 * (s * PI).sin() * k,
                        0.62,
                        true,
                    );
                }
            }
        }
        Adorno::Chef if delante => {
            let por = |p: P| cabeza(crece([0.0, -0.50])(p));
            z.forma(
                &con(
                    &[
                        [-0.30, -0.56],
                        [-0.42, -0.72],
                        [-0.36, -0.95],
                        [-0.14, -0.99],
                        [0.03, -1.05],
                        [0.20, -0.99],
                        [0.38, -0.94],
                        [0.44, -0.72],
                        [0.32, -0.56],
                    ],
                    &por,
                ),
                trazo(0.14, 1.4),
                todo,
            );
            z.forma(
                &con(
                    &[
                        [-0.33, -0.60],
                        [0.0, -0.64],
                        [0.34, -0.60],
                        [0.35, -0.47],
                        [0.0, -0.52],
                        [-0.34, -0.47],
                    ],
                    &por,
                ),
                trazo(0.42, 1.0),
                todo,
            );
            for i in 0..3 {
                let x = -0.17 + 0.17 * i as f32;
                z.linea(&con(&[[x, -0.67], [x * 1.1, -0.80]], &por), 0.8, 0.5, true);
            }
            z.linea(
                &[mano, [mano[0] + 0.05, mano[1] - 0.22 * k]],
                1.2,
                0.75,
                false,
            );
            z.forma(
                &aro(
                    [mano[0] + 0.06, mano[1] - 0.29 * k],
                    [0.055 * k, 0.078 * k],
                    10,
                ),
                trazo(0.6, 1.0),
                todo,
            );
        }
        Adorno::Pez if delante => {
            // Salta de un lado a otro por delante de ella.
            for i in 0..2 {
                let i = i as f32;
                let s = (vueltas(t, 19.0) + i * 0.47).fract();
                let lado = 1.0 - 2.0 * i;
                let (x, y) = (lado * (-1.15 + 2.3 * s), 1.15 - 7.6 * s * (1.0 - s) * k);
                let a = (-7.6 * (1.0 - 2.0 * s)).atan2(2.3) * lado;
                let (sn, cs) = a.sin_cos();
                let g = |[u, v]: P| {
                    let (u, v) = (u * 1.35 * lado, v * 1.35);
                    [x + u * cs - v * sn, y + u * sn + v * cs]
                };
                let mueve = 0.035 * (t * 7.0).sin();
                z.forma(
                    &[
                        [0.13, 0.0],
                        [0.06, -0.055],
                        [-0.04, -0.045],
                        [-0.10, -0.008],
                        [-0.17, -0.065 + mueve],
                        [-0.15, mueve],
                        [-0.17, 0.065 + mueve],
                        [-0.10, 0.008],
                        [-0.04, 0.045],
                        [0.06, 0.055],
                    ]
                    .map(g),
                    trazo(0.70, 2.4),
                    todo,
                );
                z.mancha(g([0.075, -0.012]), [0.012, 0.012], 0.0);
            }
        }
        Adorno::Estrellas => {
            let n = if delante { 4 } else { 8 };
            for i in 0..n {
                let i = i as f32 + if delante { 8.0 } else { 0.0 };
                let (x, y) = (
                    (i * 2.399).cos() * (0.62 + 0.07 * i),
                    (i * 2.399).sin() * (0.50 + 0.05 * i) - 0.08,
                );
                destello(z, [x, y], 0.085 * k, k * (t * 2.0 + i * 1.7).sin().max(0.0));
            }
        }
        Adorno::Lagrimas if delante => {
            for i in 0..4 {
                let l = if i % 2 == 0 { -1.0 } else { 1.0 };
                let s = (vueltas(t, 31.0) + i as f32 * 0.31).fract();
                let [x, y] = cabeza([l * (0.20 + 0.10 * s), 0.20 + 0.42 * s * s]);
                let r = 0.030 * (s * PI).sin().max(0.35) * k;
                z.forma(
                    &[
                        [x, y - r * 1.9],
                        [x + r, y + r * 0.1],
                        [x, y + r],
                        [x - r, y + r * 0.1],
                    ],
                    trazo(0.9, 0.8),
                    todo,
                );
            }
        }
        Adorno::Balon if delante => {
            let bota = (t * 1.5).sin().abs();
            let (x, y) = (mano[0] + 0.02, mano[1] - 0.20 - 0.42 * bota * k);
            let r = 0.135 * k;
            z.forma(
                &aro(
                    [x, y],
                    [
                        r * (1.0 + 0.10 * (1.0 - bota).powi(6)),
                        r * (1.0 - 0.10 * (1.0 - bota).powi(6)),
                    ],
                    14,
                ),
                trazo(0.18, 1.4),
                todo,
            );
            let g = t * 1.2;
            z.forma(
                &(0..5)
                    .map(|i| {
                        let a = g + i as f32 / 5.0 * TAU;
                        [x + r * 0.36 * a.cos(), y + r * 0.36 * a.sin()]
                    })
                    .collect::<Vec<_>>(),
                trazo(1.1, 0.0),
                todo,
            );
            for i in 0..5 {
                let a = g + i as f32 / 5.0 * TAU;
                z.linea(
                    &[
                        [x + r * 0.42 * a.cos(), y + r * 0.42 * a.sin()],
                        [x + r * 0.92 * a.cos(), y + r * 0.92 * a.sin()],
                    ],
                    0.9,
                    0.45,
                    false,
                );
            }
        }
        Adorno::Palomitas if delante => {
            let por = |p: P| cuerpo(crece([0.0, 0.98])(p));
            for i in 0..9 {
                let i = i as f32;
                let s = (vueltas(t, 44.0) + i * 0.273).fract();
                let x = (i * 0.37).fract() * 0.42 - 0.21;
                let salta = if i > 5.0 {
                    0.62 * s * (1.0 - s) * 4.0 * 0.45
                } else {
                    0.0
                };
                let [a, b] = por([
                    x * (1.0 + s * f32::from(u8::from(i > 5.0))),
                    0.665 - 0.02 * (i * 2.1).sin() - salta,
                ]);
                z.forma(&aro([a, b], [0.045, 0.040], 7), trazo(0.30, 0.8), todo);
            }
            z.forma(
                &con(
                    &[
                        [-0.24, 0.68],
                        [0.0, 0.70],
                        [0.24, 0.68],
                        [0.185, 0.98],
                        [0.0, 1.0],
                        [-0.185, 0.98],
                    ],
                    &por,
                ),
                trazo(0.10, 1.4),
                todo,
            );
            for i in 0..4 {
                let x = -0.15 + 0.10 * i as f32;
                z.linea(
                    &con(&[[x, 0.72], [x * 0.80, 0.965]], &por),
                    0.85,
                    0.8,
                    false,
                );
            }
        }
        Adorno::Navidad => {
            if delante {
                let por = |p: P| cabeza(crece([0.0, -0.46])(p));
                let cae = 0.03 * (t * 1.4).sin();
                z.forma(
                    &con(
                        &[
                            [-0.47, -0.42],
                            [-0.40, -0.70],
                            [-0.16, -0.95],
                            [0.16, -1.02],
                            [0.46, -0.90],
                            [0.66 + cae, -0.62],
                            [0.60 + cae, -0.56],
                            [0.42, -0.70],
                            [0.44, -0.44],
                            [0.0, -0.52],
                        ],
                        &por,
                    ),
                    trazo(0.52, 1.6),
                    todo,
                );
                z.forma(
                    &con(
                        &[
                            [-0.53, -0.44],
                            [-0.28, -0.555],
                            [0.0, -0.59],
                            [0.28, -0.555],
                            [0.53, -0.44],
                            [0.51, -0.32],
                            [0.27, -0.42],
                            [0.0, -0.46],
                            [-0.27, -0.42],
                            [-0.51, -0.32],
                        ],
                        &por,
                    ),
                    trazo(0.12, 1.2),
                    todo,
                );
                z.forma(
                    &con(&aro([0.66 + cae, -0.545], [0.085, 0.085], 10), &por),
                    trazo(0.12, 1.2),
                    todo,
                );
            } else {
                for i in 0..16 {
                    let i = i as f32;
                    let s = (vueltas(t, 6.0 + (i * 5.0) % 7.0) + i * 0.618).fract();
                    z.mancha(
                        [
                            -1.35 + 2.6 * (i * 0.713).fract() + 0.06 * (t * 0.9 + i).sin(),
                            -1.05 + 2.1 * s,
                        ],
                        [0.014, 0.014],
                        1.0 * k * (s * PI).sin(),
                    );
                }
            }
        }
        Adorno::Pincel if delante => {
            let v = t * 1.3;
            let punta = [
                mano[0] + 0.24 + 0.05 * v.cos(),
                mano[1] - 0.20 + 0.05 * v.sin(),
            ];
            z.linea(&[mano, punta], 1.25 * k, 0.85, false);
            z.mancha(punta, [0.034 * k, 0.034 * k], 1.3);
            // La pintura se queda en el aire un momento.
            let rastro: Vec<P> = (0..14)
                .map(|i| {
                    let a = v - i as f32 * 0.26;
                    [
                        mano[0] + 0.30 + 0.15 * a.cos(),
                        mano[1] - 0.26 + 0.11 * (a * 2.0).sin(),
                    ]
                })
                .collect();
            z.linea(&rastro, 1.1 * k, 1.2, true);
        }
        Adorno::Sombrero if delante => {
            let por = |p: P| cabeza(crece([0.0, -0.44])(p));
            z.forma(
                &con(
                    &[
                        [-0.34, -0.46],
                        [-0.32, -0.78],
                        [-0.16, -0.90],
                        [0.0, -0.82],
                        [0.17, -0.90],
                        [0.33, -0.78],
                        [0.35, -0.46],
                    ],
                    &por,
                ),
                trazo(0.30, 1.4),
                todo,
            );
            z.forma(
                &con(
                    &[
                        [-0.78, -0.52],
                        [-0.40, -0.47],
                        [0.0, -0.50],
                        [0.40, -0.47],
                        [0.78, -0.52],
                        [0.52, -0.31],
                        [0.0, -0.37],
                        [-0.52, -0.31],
                    ],
                    &por,
                ),
                trazo(0.36, 1.4),
                todo,
            );
            z.linea(
                &con(&[[-0.33, -0.55], [0.0, -0.59], [0.34, -0.55]], &por),
                1.2,
                0.9,
                false,
            );
        }
        _ => super::trastos::dibujar(z, que, k, t, capa, ella),
    }
}
