//! La figura de Undine: chibi, hecha de crestas como las del mar. x = 0 es su eje; y crece hacia abajo; la cara va de
//! -0,46 a 0,42 y el mar del que sale está en 1,12.

use std::f32::consts::{PI, TAU};

use super::adornos::{self, Adorno, Capa};
use super::trajes::{self, Traje};
use super::trazo::{Camara, Forma, P, Trazo, suave};

/// Segundos que tarda todo su movimiento en volver a empezar: los ritmos de aquí son múltiplos de una décima.
pub const VUELTA: f32 = 20.0 * PI;

/// Cómo está puesta.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    /// Giro de la cabeza, y hacia dónde vuelve la cara.
    pub cabeza: f32,
    pub vuelve: f32,
    pub mira: [f32; 2],
    /// 1, ojos abiertos; 0, cerrados.
    pub parpado: f32,
    /// Cejas: 1, alegres; -1, tristes.
    pub cejas: f32,
    /// Boca: de -1, pena, a 1, sonrisa; y cuánto se abre.
    pub sonrie: f32,
    pub abre: f32,
    /// Codo y mano. El derecho es el que queda a la derecha de quien la mira.
    pub izquierdo: [f32; 4],
    pub derecho: [f32; 4],
    /// El pelo pierde la fuerza y cae.
    pub caida: f32,
    /// La gota sobre la mano, el agua que da vueltas entre las manos, y la burbuja de cuando duerme.
    pub gota: f32,
    pub bola: f32,
    pub burbuja: f32,
    /// La gota se dobla en interrogación.
    pub duda: f32,
    /// La boca torcida: un lado sube y el otro baja.
    pub tuerce: f32,
}

pub const PIEZAS: usize = 22;

impl Pose {
    pub const QUIETA: Self = Self {
        cabeza: 0.03,
        vuelve: 0.0,
        mira: [0.0, 0.0],
        parpado: 1.0,
        cejas: 0.2,
        sonrie: 0.7,
        abre: 0.0,
        izquierdo: [-0.36, 0.66, -0.60, 0.80],
        derecho: [0.40, 0.72, 0.66, 0.47],
        caida: 0.0,
        gota: 1.0,
        bola: 0.0,
        burbuja: 0.0,
        duda: 0.0,
        tuerce: 0.0,
    };

    pub fn piezas(self) -> [f32; PIEZAS] {
        let ([a, b, c, d], [e, f, g, h]) = (self.izquierdo, self.derecho);
        let [mx, my] = self.mira;
        [
            self.cabeza,
            self.vuelve,
            mx,
            my,
            self.parpado,
            self.cejas,
            self.sonrie,
            self.abre,
            a,
            b,
            c,
            d,
            e,
            f,
            g,
            h,
            self.caida,
            self.gota,
            self.bola,
            self.burbuja,
            self.duda,
            self.tuerce,
        ]
    }

    pub fn de(
        [
            ca,
            vu,
            mx,
            my,
            pa,
            ce,
            so,
            ab,
            a,
            b,
            c,
            d,
            e,
            f,
            g,
            h,
            cai,
            go,
            bo,
            bu,
            du,
            tu,
        ]: [f32; PIEZAS],
    ) -> Self {
        Self {
            cabeza: ca,
            vuelve: vu,
            mira: [mx, my],
            parpado: pa,
            cejas: ce,
            sonrie: so,
            abre: ab,
            izquierdo: [a, b, c, d],
            derecho: [e, f, g, h],
            caida: cai,
            gota: go,
            bola: bo,
            burbuja: bu,
            duda: du,
            tuerce: tu,
        }
    }
}

/// Cómo son sus ojos.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ojos {
    #[default]
    Suyos,
    /// De miedo: muy abiertos, con la pupila hecha un punto.
    Puntitos,
    Corazones,
    Estrellas,
    /// De mareo.
    Espirales,
    /// Apretados de reír.
    Apretados,
    /// Enormes y con brillos, de dibujos japoneses.
    Brillantes,
    /// De máquina.
    Cuadrados,
    /// Uno cerrado.
    Guiño,
    /// Ni fu ni fa: medio cerrados y rectos.
    Rayas,
}

/// Lo que se le dibuja junto a la frente.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Signo {
    #[default]
    Nada,
    /// De apuro.
    Gota,
    Corazon,
    /// De sorpresa: tres rayas que salen de ella.
    Rayos,
    Duda,
    /// De ilusión.
    Destellos,
}

/// Lo que no es pose: el momento, lo que lleva, cuánto ha salido del mar, y lo que le queda de moverse al pelo.
#[derive(Clone, Copy, Debug)]
pub struct Momento {
    pub t: f32,
    pub sale: f32,
    /// Por dónde pasa buceando y cuánto levanta el agua ahí.
    pub lomo: P,
    pub pelo: P,
    /// De 0 a 1, el salto de gotas de cuando algo sale bien.
    pub gotas: f32,
    pub ojos: Ojos,
    pub adorno: Adorno,
    /// Cuánto ha salido el adorno.
    pub puesto: f32,
    /// La boca de quien habla, `[cuánto se abre, si se redondea]`, y cuánto manda sobre la de la pose.
    pub boca: P,
    pub habla: f32,
    /// La prenda del día, y cuánto se la ha puesto ya.
    pub traje: Traje,
    pub vestido: f32,
    /// Hacia dónde echa el peso, cuánto se encoge (o se estira, por debajo de cero) y lo que se adelanta al respirar.
    pub peso: f32,
    pub encoge: f32,
    pub aliento: f32,
    /// Lo que se le suben los colores.
    pub rubor: f32,
    /// Lo que le sale junto a la frente, y cuánto ha salido.
    pub signo: Signo,
    pub signo_sale: f32,
    /// Lo que se le ven las manos si las levanta: en pequeño, el brazo solo no dice nada.
    pub manos: f32,
    /// Lo que le brillan los ojos.
    pub brillo: f32,
    /// Lo que cierra un ojo solo, el de la derecha de quien la mira.
    pub guina: f32,
    /// Lo que da botes y lo que tiembla.
    pub bota: f32,
    pub tiembla: f32,
    /// De 0 a 1, el anillo de agua que sale de ella al tocarla.
    pub poder: f32,
    /// Nada: sin mar propio, con el vestido y el pelo detrás.
    pub nada: f32,
    /// A qué altura pasa por delante el mar del que sale.
    pub mar: f32,
    /// Por dónde va la brazada, y lo que las piernas y el pelo siguen aún por donde iba la cabeza.
    pub brazada: f32,
    pub dobla: P,
    pub camara: Camara,
}

impl Momento {
    pub const QUIETO: Self = Self {
        t: 0.0,
        sale: 1.0,
        lomo: [0.0; 2],
        pelo: [0.0; 2],
        gotas: 0.0,
        ojos: Ojos::Suyos,
        adorno: Adorno::Nada,
        puesto: 0.0,
        boca: [0.0; 2],
        habla: 0.0,
        traje: Traje::Suyo,
        vestido: 0.0,
        peso: 0.0,
        encoge: 0.0,
        aliento: 0.0,
        rubor: 0.0,
        signo: Signo::Nada,
        signo_sale: 0.0,
        manos: 0.0,
        brillo: 0.0,
        guina: 0.0,
        bota: 0.0,
        tiembla: 0.0,
        poder: 0.0,
        nada: 0.0,
        mar: 1.12,
        brazada: 0.0,
        dobla: [0.0; 2],
        camara: Camara::QUIETA,
    };
}

/// De busto, el mar le llega más arriba: sin él, acabaría cortada en el aire.
pub const MAR_AL_PECHO: f32 = 0.74;

/// Mechones de atrás: olas que se levantan y rompen, de la del fondo a la de delante.
const OLAS: [&[P]; 4] = [
    &[
        [0.10, -0.58],
        [-0.25, -0.66],
        [-0.62, -0.62],
        [-0.92, -0.70],
        [-1.20, -0.92],
        [-1.36, -0.90],
        [-1.40, -0.74],
        [-1.30, -0.66],
        [-1.24, -0.74],
        [-1.16, -0.66],
        [-1.20, -0.48],
        [-0.95, -0.26],
        [-0.60, -0.10],
        [-0.20, 0.20],
    ],
    &[
        [0.10, -0.52],
        [-0.30, -0.52],
        [-0.60, -0.38],
        [-0.88, -0.30],
        [-1.18, -0.42],
        [-1.40, -0.40],
        [-1.47, -0.22],
        [-1.37, -0.12],
        [-1.29, -0.20],
        [-1.21, -0.10],
        [-1.27, 0.06],
        [-1.00, 0.16],
        [-0.60, 0.24],
        [-0.20, 0.40],
    ],
    &[
        [0.05, -0.45],
        [-0.40, -0.34],
        [-0.62, -0.06],
        [-0.84, 0.12],
        [-1.10, 0.10],
        [-1.28, 0.18],
        [-1.31, 0.36],
        [-1.20, 0.44],
        [-1.13, 0.36],
        [-1.05, 0.46],
        [-1.10, 0.60],
        [-0.84, 0.62],
        [-0.56, 0.56],
        [-0.30, 0.50],
    ],
    &[
        [-0.05, -0.40],
        [-0.50, -0.20],
        [-0.56, 0.16],
        [-0.66, 0.42],
        [-0.84, 0.56],
        [-0.92, 0.72],
        [-0.84, 0.84],
        [-0.73, 0.80],
        [-0.73, 0.71],
        [-0.64, 0.76],
        [-0.62, 0.86],
        [-0.44, 0.74],
        [-0.34, 0.58],
        [-0.20, 0.40],
    ],
];
const RIZO: [P; 18] = [
    [0.0, -0.60],
    [0.34, -0.56],
    [0.55, -0.30],
    [0.60, 0.04],
    [0.62, 0.34],
    [0.72, 0.56],
    [0.90, 0.66],
    [1.00, 0.58],
    [0.96, 0.48],
    [0.88, 0.50],
    [0.91, 0.40],
    [1.06, 0.42],
    [1.10, 0.60],
    [0.98, 0.76],
    [0.76, 0.80],
    [0.54, 0.72],
    [0.42, 0.56],
    [0.30, 0.40],
];
const CARA: [P; 12] = [
    [0.0, -0.46],
    [0.28, -0.38],
    [0.40, -0.12],
    [0.395, 0.10],
    [0.31, 0.29],
    [0.13, 0.405],
    [0.0, 0.42],
    [-0.13, 0.405],
    [-0.31, 0.29],
    [-0.395, 0.10],
    [-0.40, -0.12],
    [-0.28, -0.38],
];
const FLEQUILLO: [P; 25] = [
    [0.10, -0.64],
    [0.36, -0.56],
    [0.53, -0.32],
    [0.56, 0.0],
    [0.52, 0.24],
    [0.45, 0.40],
    [0.43, 0.20],
    [0.41, -0.04],
    [0.33, -0.20],
    [0.24, -0.26],
    [0.20, -0.15],
    [0.12, -0.24],
    [0.05, -0.12],
    [-0.06, -0.22],
    [-0.13, -0.08],
    [-0.24, -0.17],
    [-0.31, -0.02],
    [-0.40, -0.10],
    [-0.42, 0.10],
    [-0.44, 0.26],
    [-0.50, 0.44],
    [-0.56, 0.24],
    [-0.58, -0.04],
    [-0.53, -0.34],
    [-0.30, -0.58],
];
const MECHAS: [&[P]; 6] = [
    &[
        [0.14, -0.60],
        [-0.02, -0.50],
        [-0.16, -0.32],
        [-0.22, -0.17],
    ],
    &[[0.16, -0.60], [0.08, -0.46], [0.03, -0.30], [0.03, -0.16]],
    &[[0.18, -0.60], [0.22, -0.46], [0.21, -0.30], [0.19, -0.19]],
    &[
        [0.12, -0.60],
        [-0.16, -0.54],
        [-0.34, -0.34],
        [-0.38, -0.10],
    ],
    &[
        [0.08, -0.62],
        [-0.28, -0.52],
        [-0.46, -0.24],
        [-0.49, 0.10],
        [-0.49, 0.34],
    ],
    &[
        [0.24, -0.58],
        [0.40, -0.42],
        [0.48, -0.14],
        [0.48, 0.16],
        [0.45, 0.34],
    ],
];
/// La cresta de la marca, rompiendo sobre la cabeza.
const CRESTA: [P; 14] = [
    [-0.16, -0.56],
    [-0.25, -0.72],
    [-0.22, -0.90],
    [-0.05, -1.01],
    [0.14, -0.99],
    [0.27, -0.88],
    [0.29, -0.75],
    [0.21, -0.67],
    [0.11, -0.70],
    [0.10, -0.79],
    [0.02, -0.84],
    [-0.05, -0.78],
    [-0.03, -0.66],
    [0.12, -0.58],
];
const LOMO: [P; 6] = [
    [-0.12, -0.62],
    [-0.16, -0.76],
    [-0.08, -0.90],
    [0.07, -0.93],
    [0.18, -0.86],
    [0.20, -0.77],
];
const PECHO: [P; 8] = [
    [-0.10, 0.37],
    [0.10, 0.37],
    [0.150, 0.48],
    [0.165, 0.60],
    [0.09, 0.64],
    [-0.09, 0.64],
    [-0.165, 0.60],
    [-0.150, 0.48],
];
/// Los volantes del vestido, del de abajo al de arriba.
const VOLANTES: [&[P]; 3] = [
    &[
        [-0.10, 0.38],
        [0.10, 0.38],
        [0.16, 0.55],
        [0.30, 0.82],
        [0.50, 1.06],
        [0.58, 1.22],
        [0.40, 1.17],
        [0.24, 1.27],
        [0.06, 1.18],
        [-0.10, 1.27],
        [-0.28, 1.18],
        [-0.44, 1.25],
        [-0.58, 1.18],
        [-0.48, 1.04],
        [-0.29, 0.80],
        [-0.16, 0.55],
    ],
    &[
        [-0.10, 0.38],
        [0.10, 0.38],
        [0.16, 0.55],
        [0.28, 0.78],
        [0.43, 0.97],
        [0.31, 0.96],
        [0.18, 1.04],
        [0.04, 0.96],
        [-0.12, 1.04],
        [-0.26, 0.96],
        [-0.43, 0.98],
        [-0.28, 0.78],
        [-0.16, 0.55],
    ],
    &[
        [-0.10, 0.38],
        [0.10, 0.38],
        [0.15, 0.53],
        [0.24, 0.70],
        [0.32, 0.78],
        [0.21, 0.79],
        [0.10, 0.85],
        [-0.01, 0.79],
        [-0.12, 0.85],
        [-0.22, 0.79],
        [-0.32, 0.78],
        [-0.24, 0.70],
        [-0.15, 0.53],
    ],
];

const fn forma(cuerpo: f32, ancho: f32, sombra: f32, aire: f32) -> Forma {
    Forma {
        cuerpo,
        cresta: 1.0,
        ancho,
        sombra,
        aire,
    }
}

fn gira([x, y]: P, [cx, cy]: P, a: f32) -> P {
    let (s, c) = a.sin_cos();
    let (x, y) = (x - cx, y - cy);
    [cx + x * c - y * s, cy + x * s + y * c]
}

/// Un brazo del hombro a la mano, con el codo entre medias.
fn brazo(hombro: P, [cx, cy, mx, my]: [f32; 4], grueso: f32) -> Vec<P> {
    let punto = |t: f32| {
        let u = 1.0 - t;
        [
            u * u * hombro[0] + 2.0 * u * t * cx + t * t * mx,
            u * u * hombro[1] + 2.0 * u * t * cy + t * t * my,
        ]
    };
    let lado = |t: f32, s: f32| {
        let (a, b) = (punto(t - 0.05), punto(t + 0.05));
        let l = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-4);
        let g = s * grueso * (1.15 - 0.45 * t + 0.35 * (-((t - 0.95) / 0.12).powi(2)).exp());
        let p = punto(t);
        [p[0] - (b[1] - a[1]) / l * g, p[1] + (b[0] - a[0]) / l * g]
    };
    let mut p: Vec<P> = [0.0, 0.3, 0.6, 0.95]
        .iter()
        .map(|t| lado(*t, 1.0))
        .collect();
    let (a, b) = (punto(0.95), punto(1.0));
    let l = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-4);
    p.push([
        mx + (b[0] - a[0]) / l * grueso * 0.9,
        my + (b[1] - a[1]) / l * grueso * 0.9,
    ]);
    p.extend([0.95, 0.6, 0.3, 0.0].iter().map(|t| lado(*t, -1.0)));
    p
}

/// Un brazo de los dos con los que nada: de delante de la cabeza a la cadera, abierto al empujar y pegado al volver.
fn brazada(a: f32) -> [f32; 4] {
    let delante = 0.5 - 0.5 * (a + 0.35 * a.cos()).sin();
    let abre = (delante * PI).sin() * (0.35 + 0.65 * (0.5 + 0.5 * a.cos()));
    [
        0.44 + 0.38 * delante + 0.18 * abre,
        0.70 - 0.98 * delante,
        0.46 - 0.12 * delante + 0.62 * abre,
        1.00 - 2.08 * delante,
    ]
}

/// Lo que baja al meterse en el mar del todo, en medidas de la figura.
pub const HONDO: f32 = 1.7;

/// La dibuja entera, con el mar del que sale.
pub fn dibujar(z: &mut Trazo, p: &Pose, m: &Momento) {
    z.limpiar();
    z.mirar_desde(m.camara);
    let t = m.t;
    let todo = |_: P| 1.0;
    // Los botes, como una pelota: rápidos abajo y colgados arriba. El temblor, nervioso y corto.
    let bote = m.bota * (t * 4.4).sin().abs();
    let sube = (1.0 - m.sale).powi(2) * HONDO - 0.075 * bote;
    let tiembla = m.tiembla * 0.011 * ((t * 41.0).sin() + 0.6 * (t * 67.3).sin());
    let respira = (t * 1.6 + m.aliento).sin();
    // El cuerpo se mece; la cabeza va encima, con su giro y un poco tarde.
    let cuerpo = |[x, y]: P| {
        let alto = suave(1.2, 0.4, y);
        [
            x * (1.0 + 0.012 * respira * alto)
                + 0.016 * (t * 0.8).sin() * alto
                + tiembla * alto
                + 0.15 * m.peso * alto * alto,
            y - 0.012 * respira * alto + sube + 0.085 * m.encoge * alto,
        ]
    };
    let cuello = cuerpo([0.0, 0.42]);
    let cabeza = |[x, y]: P| {
        let q = gira(
            [x, y],
            [0.0, 0.42],
            p.cabeza + 0.014 * (t * 0.8 - 0.6).sin(),
        );
        [
            q[0] + cuello[0],
            q[1] + cuello[1] - 0.42 - 0.010 * (t * 1.6 + m.aliento - 0.5).sin(),
        ]
    };
    // Lo que está por delante en la cara se desplaza más al volverla.
    let cara = |[x, y]: P| cabeza([x + 0.055 * p.vuelve, y + 0.030 * p.mira[1] * 0.5]);
    // El pelo es agua: una onda lo recorre de la raíz a la punta, y llega tarde a lo que gira la cabeza.
    let pelo = |fase: f32| {
        move |[x, y]: P| {
            let lejos = suave(0.45, 1.45, x.hypot(y + 0.1));
            let onda = (x * 4.4 + t * 1.5 + fase).sin();
            let [hx, hy] = m.pelo;
            let q = [
                x * (1.0 - 0.22 * p.caida * lejos)
                    + lejos * (0.030 * (y * 3.4 + t * 1.1 + fase).sin() + hx),
                y + lejos * (0.052 * onda * (1.0 - 0.6 * p.caida) + 0.34 * p.caida + hy),
            ];
            let c = cabeza(q);
            // Las puntas siguen menos el giro que la raíz.
            // Nadando va detrás, estirado por el agua.
            let q = [
                q[0] * (1.0 - 0.34 * m.nada * lejos)
                    + 0.11 * m.nada * lejos * (m.brazada - 1.4 - q[1] * 2.4 + 0.4 * fase).sin(),
                q[1] + m.nada * lejos * (0.70 + 0.10 * (m.brazada + 0.3 * fase).cos()),
            ];
            let q = gira(q, [0.0, 0.0], m.dobla[1] * m.nada * lejos);
            let c = [
                c[0] + (cabeza(q)[0] - c[0]) * m.nada,
                c[1] + (cabeza(q)[1] - c[1]) * m.nada,
            ];
            let quieta = [q[0] + cuello[0], q[1] + cuello[1] - 0.42];
            [0, 1].map(|i| c[i] + (quieta[i] - c[i]) * lejos * 0.7)
        }
    };
    let lleva =
        |puntos: &[P], por: &dyn Fn(P) -> P| puntos.iter().map(|q| por(*q)).collect::<Vec<P>>();

    let ella = adornos::Ella {
        mano: cuerpo([p.derecho[2], p.derecho[3]]),
        otra: cuerpo([p.izquierdo[2], p.izquierdo[3]]),
        cabeza: &cabeza,
        cuerpo: &cuerpo,
    };
    if m.poder > 0.0 {
        poder(z, m, cuerpo([0.0, 0.25]));
    }
    trajes::vestir(z, m.traje, m.vestido, t, Capa::Detras, &ella);
    adornos::dibujar(z, m.adorno, m.puesto, t, Capa::Detras, &ella);
    for (i, ola) in OLAS.iter().enumerate() {
        let por = pelo(i as f32 * 1.3);
        z.forma(
            &lleva(ola, &por),
            forma([0.10, 0.16, 0.24, 0.32][i], 1.45, 0.42, 1.0),
            todo,
        );
    }
    let por = pelo(4.0);
    z.forma(&lleva(&RIZO, &por), forma(0.24, 1.36, 0.6, 0.8), todo);
    z.linea(
        &lleva(
            &[[0.49, 0.16], [0.54, 0.44], [0.68, 0.66], [0.86, 0.70]],
            &por,
        ),
        0.9,
        0.88,
        true,
    );
    for (i, volante) in VOLANTES.iter().enumerate() {
        let i = i as f32;
        let vuelo = |[x, y]: P| {
            let bajo = suave(0.55, 1.2, y);
            // La patada baja de la cadera a las puntas, cada vez más abierta.
            let patada = 0.40 * m.nada * bajo * bajo * (m.brazada - 0.9 - y * 1.9).sin();
            let q = cuerpo([
                // Nadando, el vestido es una cola de agua: se afina, se alarga y ondea.
                x * (1.0 - 0.62 * m.nada * suave(0.55, 0.95, y)
                    + 0.34 * m.nada * suave(1.0, 1.25, y))
                    + bajo * 0.030 * (t * 0.9 + i).sin()
                    + patada,
                y + bajo * (0.020 * (x * 9.0 + t * 1.6 + i * 1.7).sin() + 0.46 * m.nada),
            ]);
            gira(
                q,
                cuerpo([0.0, 0.58]),
                m.dobla[0] * m.nada * suave(0.50, 1.5, y),
            )
        };
        z.forma(
            &lleva(volante, &vuelo),
            forma(0.20 + 0.09 * i, 1.24, 0.55, 0.0),
            todo,
        );
    }
    let detras = |z: &mut Trazo, capa: Capa| {
        adornos::dibujar(z, m.adorno, m.puesto, t, capa, &ella);
    };
    let mano = |[cx, cy, mx, my]: [f32; 4], f: f32| {
        let (c, m) = (cuerpo([cx, cy]), cuerpo([mx, my]));
        [c[0], c[1], m[0], m[1] + 0.008 * (t * 1.6 + f).sin()]
    };
    // Las manos que suben a la cara pasan por delante de ella.
    // Y las que teclean, por delante del ordenador.
    let teclea = m.adorno == Adorno::Ordenador && m.puesto > 0.5;
    // Nadando, también: el pelo va detrás y no las tapa.
    let arriba = |b: [f32; 4]| teclea || m.nada > 0.5 || (b[2].abs() < 0.50 && b[3] < 0.42);
    let [izquierdo, derecho] = [p.izquierdo, p.derecho].map(|b| {
        let l = b[2].signum();
        let r = brazada(m.brazada);
        [0, 1, 2, 3].map(|i| b[i] + (r[i] * if i % 2 == 0 { l } else { 1.0 } - b[i]) * m.nada)
    });
    let brazos = [
        ([-0.115, 0.52], izquierdo, 0.0),
        ([0.115, 0.52], derecho, 1.0),
    ];
    let un_brazo = |z: &mut Trazo, (hombro, b, f): (P, [f32; 4], f32)| {
        z.forma(
            &brazo(cuerpo(hombro), mano(b, f), 0.056 + 0.020 * m.manos),
            forma(0.10 + 0.12 * m.manos, 0.72, 0.95, 1.4),
            todo,
        );
        if m.manos > 0.05 && b[3] < 0.35 {
            let [.., x, y] = mano(b, f);
            let r = 0.100 * m.manos;
            let puño: Vec<P> = (0..10)
                .map(|i| i as f32 / 10.0 * TAU)
                .map(|a| [x + r * a.cos(), y + r * a.sin()])
                .collect();
            z.forma(&puño, forma(0.42, 1.0, 1.0, 0.3), todo);
        }
    };
    for b in brazos.into_iter().filter(|b| !arriba(b.1)) {
        un_brazo(z, b);
    }
    // El canesú va encima: los brazos salen de él.
    z.forma(
        &lleva(&PECHO, &cuerpo),
        Forma {
            cresta: 0.55,
            ..forma(0.38, 0.9, 0.15, 0.0)
        },
        todo,
    );

    z.forma(&lleva(&CARA, &cabeza), forma(0.045, 0.6, 1.0, 0.8), todo);
    let de_espaldas = m.camara.de_espaldas();
    if !de_espaldas {
        rostro(z, p, m, &cara);
    }
    z.forma(
        &lleva(&FLEQUILLO, &|[x, y]| cabeza([x + 0.02 * p.vuelve, y])),
        forma(0.30, 0.96, 0.85, 1.0),
        todo,
    );
    if !de_espaldas && p.cejas.abs() > 1.0 {
        // Muy alzadas o muy caídas se le ven por encima del flequillo: debajo no se notarían.
        for l in [-1.0, 1.0] {
            ceja(z, p, l, &cara);
        }
    }
    if de_espaldas {
        // Por detrás, la cabeza es toda pelo.
        z.forma(&lleva(&CARA, &cabeza), forma(0.34, 0.9, 0.6, 0.0), todo);
    }
    for mecha in MECHAS {
        z.linea(&lleva(mecha, &cabeza), 1.0, 0.68, true);
    }
    let rompe = |[x, y]: P| {
        let alto = suave(-0.56, -1.0, y);
        cabeza([
            x + alto * (0.028 * (t * 1.3).sin() + m.pelo[0] * 1.4),
            y + alto * (0.012 * (t * 1.6 + 1.0).sin() + 0.16 * p.caida),
        ])
    };
    z.forma(&lleva(&CRESTA, &rompe), forma(0.30, 0.96, 0.9, 0.8), todo);
    z.linea(&lleva(&LOMO, &rompe), 0.9, 0.6, true);
    trajes::vestir(z, m.traje, m.vestido, t, Capa::Delante, &ella);
    detras(z, Capa::Delante);
    for b in brazos.into_iter().filter(|b| arriba(b.1)) {
        un_brazo(z, b);
    }
    if m.signo_sale > 0.05 && !de_espaldas {
        // Va con ella, pero no se ladea.
        signo(z, m, &|[x, y]| [x + cuello[0], y + cuello[1] - 0.42]);
    }
    agua(z, p, m, &cuerpo);

    // El mar del que sale: dos crestas que pasan por delante.
    if m.nada > 0.98 {
        return;
    }
    for (alto, vaiven, largo, fase, corre, relleno) in [
        (m.mar, 0.045, 0.95, 0.4, 0.7, 0.20),
        (m.mar + 0.12, 0.035, 0.70, 2.1, 1.1, 0.34),
    ] {
        let mut borde: Vec<P> = (0..=38)
            .map(|i| {
                let x = -1.55 + i as f32 * 0.08;
                let ola = vaiven * (TAU * x / largo - fase - t * corre).cos()
                    + 0.3
                        * vaiven
                        * (TAU * x / (largo * 0.41) + 2.0 * fase - t * (corre + 0.4)).cos();
                let lomo = m.lomo[1] * (-((x - m.lomo[0]) / 0.17).powi(2)).exp();
                [
                    x,
                    alto + ola - lomo + 0.10 * (x.abs() - 0.75).max(0.0).powf(1.5),
                ]
            })
            .collect();
        borde.extend([[1.49, m.mar + 0.63], [-1.55, m.mar + 0.63]]);
        z.forma(&borde, forma(relleno, 1.6, 0.55, 0.0), |[x, y]| {
            suave(1.25, 0.75, (x + 0.05).abs())
                * suave(m.mar + 0.38, m.mar + 0.12, y)
                * (1.0 - m.nada)
        });
    }
}

/// Lo que se dibuja junto a la frente, por el lado en que no la tapa el pelo: en pequeño dice más que la cara.
fn signo(z: &mut Trazo, m: &Momento, cabeza: &dyn Fn(P) -> P) {
    let (t, k) = (m.t, m.signo_sale);
    let [x, y] = [0.72, -0.42];
    match m.signo {
        Signo::Nada => {}
        Signo::Gota => {
            // Resbala, y vuelve a salir.
            let baja = adornos::vueltas(t, 18.0).fract();
            let y = y + 0.09 * baja;
            let r = 0.135 * k * suave(0.0, 0.12, baja).max(0.75);
            let gota = [
                [x - 0.35 * r, y - 1.75 * r],
                [x + 0.62 * r, y - 0.45 * r],
                [x + 0.80 * r, y + 0.35 * r],
                [x + 0.10 * r, y + r],
                [x - 0.70 * r, y + 0.45 * r],
                [x - 0.68 * r, y - 0.40 * r],
            ];
            z.forma(&gota.map(cabeza), forma(0.30, 1.0, 1.0, 1.6), |_| 1.0);
            z.mancha(
                cabeza([x - 0.22 * r, y + 0.1 * r]),
                [0.2 * r, 0.28 * r],
                0.0,
            );
        }
        Signo::Corazon => {
            let r = 0.150 * k * (1.0 + 0.10 * (t * 3.0).sin());
            let suyo = adornos::corazon([x, y + 0.02 * (t * 1.5).sin()], r);
            let suyo: Vec<P> = suyo.into_iter().map(cabeza).collect();
            z.forma(&suyo, forma(0.55, 1.2, 1.0, 1.4), |_| 1.0);
        }
        Signo::Rayos => {
            for a in [-0.80_f32, -0.42, -0.04] {
                let (s, c) = a.sin_cos();
                let raya = [0.72, 0.72 + 0.24 * k].map(|r| [r * c, r * s - 0.12]);
                z.linea(&raya.map(cabeza), 1.3 * k, 0.72, false);
            }
        }
        Signo::Destellos => {
            for (dx, dy, r, fase) in [(0.0, 0.0, 0.15, 0.0), (0.21, 0.24, 0.10, 2.1)] {
                let r = r * k * (0.82 + 0.18 * (t * 4.0 + fase).sin());
                adornos::destello(z, cabeza([x + dx, y + dy]), r, 1.4);
            }
        }
        Signo::Duda => {
            let y = y + 0.02 * (t * 1.9).sin();
            let duda = [
                [-0.085, -0.090],
                [-0.055, -0.160],
                [0.015, -0.180],
                [0.085, -0.135],
                [0.080, -0.055],
                [0.015, 0.000],
                [0.0, 0.065],
            ];
            let duda = duda.map(|[a, b]| cabeza([x + a * k, y + b * k]));
            z.linea(&duda, 1.35 * k, 0.80, false);
            z.mancha(cabeza([x, y + 0.155 * k]), [0.028 * k, 0.028 * k], 1.3);
        }
    }
}

/// La boca al hablar: un poco más grande que callada, para que se lea también en pequeño. Las comisuras siguen siendo las de
/// lo que siente.
fn boca_que_habla(z: &mut Trazo, p: &Pose, m: &Momento, cara: &dyn Fn(P) -> P) {
    let [abre, redonda] = m.boca;
    let y = 0.236;
    let sube = 0.026 * p.sonrie;
    if abre < 0.10 {
        let ancho = 0.062 - 0.014 * redonda.max(0.0);
        let labios = [
            [-ancho, y - sube],
            [-ancho * 0.4, y + sube * 0.7],
            [ancho * 0.4, y + sube * 0.7],
            [ancho, y - sube],
        ];
        z.linea(&labios.map(cara), 1.2, 0.68, false);
        return;
    }
    // Ancha y baja en la i, alta en la a, pequeña y redonda en la u.
    let w = 0.088 + 0.020 * (-redonda).max(0.0) - 0.036 * redonda.max(0.0);
    let hondo = abre * (0.142 - 0.052 * (-redonda).max(0.0) - 0.012 * redonda.max(0.0));
    // Menos que esto no llega a un punto, y parecería callada.
    let hondo = hondo.max(0.052);
    let techo = y - 0.24 * hondo - 0.010;
    let plana = 1.0 - redonda.max(0.0);
    let boca = [
        [-w, techo + 0.22 * hondo - sube * plana],
        [-w * 0.5, techo + 0.010 * plana],
        [w * 0.5, techo + 0.010 * plana],
        [w, techo + 0.22 * hondo - sube * plana],
        [w * 0.68, techo + hondo * 0.80],
        [0.0, techo + hondo],
        [-w * 0.68, techo + hondo * 0.80],
    ];
    z.forma(&boca.map(cara), forma(0.95, 1.0, 1.0, 0.6), |_| 1.0);
}

/// Una ceja. Con pena baja por fuera; pasando de 1 o de -1, es para tanto y se marca más.
fn ceja(z: &mut Trazo, p: &Pose, l: f32, cara: &dyn Fn(P) -> P) {
    let x = l * 0.178;
    let mucho = (p.cejas.abs() - 1.0).clamp(0.0, 1.0);
    let sube =
        -0.018 * p.cejas.clamp(0.0, 1.0) + if p.cejas < 0.0 { 0.062 } else { -0.050 } * mucho;
    let pena = 0.050 * (-p.cejas).max(0.0);
    let arco = 0.026
        + if p.cejas > 0.0 {
            0.020 * mucho
        } else {
            -0.020 * mucho
        };
    let puntos = [
        [x - l * 0.075, -0.150 + sube - pena * 0.6],
        [x + l * 0.01, -0.150 - arco + sube],
        [x + l * 0.085, -0.150 + sube + pena],
    ];
    // Sobre el flequillo necesita un hueco: entre mechones no se distinguiría.
    if mucho > 0.3 {
        for q in puntos {
            z.mancha(cara(q), [0.052, 0.042], 0.0);
        }
    }
    z.linea(
        &puntos.map(cara),
        0.75 + 0.55 * mucho,
        0.52 + 0.20 * mucho,
        false,
    );
}

/// Ojos, cejas, mejillas y boca.
fn rostro(z: &mut Trazo, p: &Pose, m: &Momento, cara: &dyn Fn(P) -> P) {
    let t = m.t;
    let linea = |z: &mut Trazo, puntos: &[P], f: f32, a: f32| {
        z.linea(
            &puntos.iter().map(|q| cara(*q)).collect::<Vec<_>>(),
            f,
            a,
            false,
        );
    };
    let grueso = 0.68;
    for l in [-1.0, 1.0] {
        let parpado = p.parpado * if l > 0.0 { 1.0 - m.guina } else { 1.0 };
        let abierto = suave(0.12, 0.45, parpado);
        let x = l * 0.178;
        if m.ojos != Ojos::Suyos {
            ojo(z, m, l, cara);
        } else if abierto > 0.0 {
            let alto = 0.128 * parpado.clamp(0.2, 1.1) * abierto;
            // Al cerrarse, el párpado baja hasta donde queda cerrado y no más: si no, las pestañas llegan a la boca.
            let cierra = (alto / 0.128).min(1.0);
            let c = [
                x + 0.016 * p.mira[0],
                0.085
                    + 0.012 * p.mira[1]
                    + (0.128 - alto).max(0.0) * 0.10
                    + (0.128 - alto).min(0.0) * 0.35,
            ];
            z.mancha(cara(c), [0.082, alto], 1.3);
            // Más claro abajo, como el agua con la luz detrás, y dos brillos que no se mueven con la mirada.
            z.mancha(
                cara([c[0] + 0.010 * p.mira[0], c[1] + alto * 0.42]),
                [0.052, alto * 0.47],
                0.62,
            );
            z.mancha(
                cara([x - 0.022 + 0.006 * p.mira[0], c[1] - alto * 0.43]),
                [0.030, 0.038 * abierto].map(|r| r * (1.0 + 0.45 * m.brillo)),
                0.0,
            );
            z.mancha(
                cara([x + 0.030, c[1] + alto * 0.50]),
                [0.014, 0.017 * abierto].map(|r| r * (1.0 + 0.9 * m.brillo)),
                0.0,
            );
            let techo = c[1] - alto;
            linea(
                z,
                &[
                    [x - l * 0.098, techo + 0.068 * cierra],
                    [x - l * 0.05, techo - 0.005],
                    [x + l * 0.04, techo - 0.019],
                    [x + l * 0.105, techo + 0.035 * cierra],
                    [x + l * 0.135, techo + 0.008],
                ],
                1.2,
                grueso,
            );
        } else {
            // Cerrados: de alegría, el arco va hacia arriba; de sueño, hacia abajo.
            let (arco, y) = if p.sonrie > 0.85 {
                (-0.060, 0.105)
            } else {
                (0.036, 0.085)
            };
            linea(
                z,
                &[
                    [x - 0.078, y],
                    [x - 0.042, y + arco * 0.8],
                    [x, y + arco],
                    [x + 0.042, y + arco * 0.8],
                    [x + 0.078, y],
                ],
                1.25,
                grueso * 1.25,
            );
        }
        if p.cejas.abs() <= 1.0 {
            ceja(z, p, l, cara);
        }
        // Colorada del todo, la mejilla es grande y se llena de puntos, por debajo de los ojos.
        let mucho = suave(0.6, 1.0, m.rubor);
        let rubor = 0.32 + 0.20 * p.sonrie.max(0.0) + 0.55 * m.rubor.min(0.6) + 0.12 * mucho;
        let mejilla = [
            0.062 + 0.022 * m.rubor + 0.020 * mucho,
            0.027 + 0.016 * m.rubor + 0.018 * mucho,
        ];
        let en = [l * (0.285 - 0.020 * mucho), 0.218 + 0.034 * mucho];
        z.mancha(cara(en), mejilla, rubor);
    }
    if m.habla > 0.5 {
        boca_que_habla(z, p, m, cara);
        return;
    }
    let ancho = 0.048 + 0.020 * p.sonrie.abs() + 0.022 * p.tuerce.abs();
    let baja = 0.040 * p.sonrie;
    let y = 0.240 - 0.4 * baja;
    let tiembla = 0.004 * (t * 5.0).sin() * (-p.sonrie).max(0.0);
    if p.abre > 0.05 {
        // De alegría, media luna; de asombro, redonda.
        let (a, w) = (p.abre, 0.042 + 0.066 * p.sonrie.max(0.0));
        let plana = suave(0.3, 0.9, p.sonrie);
        let hondo = (0.074 + 0.036 * plana) * a.min(1.25);
        let techo = y - 0.030 * a * (1.0 - plana);
        let boca = [
            [-w, techo + 0.004],
            [0.0, techo - 0.008 * (1.0 - plana)],
            [w, techo + 0.004],
            [w * 0.74, y + hondo * 0.66],
            [0.0, y + hondo],
            [-w * 0.74, y + hondo * 0.66],
        ];
        z.forma(&boca.map(cara), forma(0.95, 1.0, 1.0, 0.6), |_| 1.0);
    }
    linea(
        z,
        &[
            [-ancho, y - 0.030 * p.tuerce],
            [-ancho * 0.4, y + baja * 0.75 + tiembla + 0.026 * p.tuerce],
            [ancho * 0.4, y + baja * 0.75 - tiembla - 0.026 * p.tuerce],
            [ancho, y + 0.030 * p.tuerce],
        ],
        1.2 * (1.0 - suave(0.05, 0.4, p.abre)),
        0.64,
    );
}

/// Lo que lleva entre manos: la gota, el remolino, la duda y la burbuja, y las gotas sueltas.
fn agua(z: &mut Trazo, p: &Pose, m: &Momento, cuerpo: &dyn Fn(P) -> P) {
    let t = m.t;
    let mano = cuerpo([p.derecho[2], p.derecho[3]]);
    let flota = 0.014 * (t * 1.9).sin();
    if p.gota > 0.05 {
        let (k, [x, y]) = (p.gota, [mano[0] + 0.075, mano[1] - 0.235 + flota]);
        let gota = [
            [0.0, -0.110],
            [0.055, -0.010],
            [0.060, 0.060],
            [0.0, 0.110],
            [-0.060, 0.060],
            [-0.055, -0.010],
        ]
        .map(|[a, b]| [x + a * k, y + b * k]);
        z.forma(&gota, forma(0.28, 0.64, 1.0, 1.6), |_| 1.0);
        z.mancha([x - 0.020 * k, y + 0.012 * k], [0.015 * k, 0.020 * k], 0.0);
    }
    if p.duda > 0.05 {
        let (k, [x, y]) = (p.duda, [mano[0] + 0.09, mano[1] - 0.30 + flota]);
        let signo = [
            [-0.070, -0.075],
            [-0.045, -0.130],
            [0.015, -0.145],
            [0.070, -0.110],
            [0.070, -0.050],
            [0.020, -0.005],
            [0.0, 0.050],
        ]
        .map(|[a, b]| [x + a * k, y + b * k]);
        z.linea(&signo, 1.25 * k, 0.95, false);
        z.mancha([x, y + 0.125 * k], [0.026 * k, 0.026 * k], 1.2);
    }
    if p.bola > 0.05 {
        // El agua da vueltas entre las manos: tres crestas que se persiguen.
        let otra = cuerpo([p.izquierdo[2], p.izquierdo[3]]);
        let [x, y] = [(mano[0] + otra[0]) * 0.5, (mano[1] + otra[1]) * 0.5 - 0.03];
        let r = 0.155 * p.bola;
        z.mancha([x, y], [r * 1.02, r * 1.02], 0.0);
        let aro: Vec<P> = (0..12)
            .map(|i| {
                let a = i as f32 / 12.0 * TAU;
                [x + r * a.cos(), y + r * a.sin()]
            })
            .collect();
        z.forma(&aro, forma(0.22, 0.7, 1.0, 1.2), |_| 1.0);
        for i in 0..3 {
            let espiral: Vec<P> = (0..7)
                .map(|k| {
                    let s = k as f32 / 6.0;
                    let a = i as f32 / 3.0 * TAU + s * 2.6 - t * 3.6;
                    [x + r * 0.88 * s * a.cos(), y + r * 0.88 * s * a.sin()]
                })
                .collect();
            z.linea(&espiral, 1.05, 0.6, true);
        }
    }
    if p.burbuja > 0.05 {
        let hincha = 0.75 + 0.25 * (t * 1.6).sin();
        let r = 0.085 * p.burbuja * hincha;
        let [x, y] = cuerpo([0.13 + r, 0.24]);
        let aro: Vec<P> = (0..10)
            .map(|i| {
                let a = i as f32 / 10.0 * TAU;
                [x + r * a.cos(), y + r * a.sin()]
            })
            .collect();
        z.forma(&aro, forma(0.03, 0.5, 1.0, 1.0), |_| 1.0);
        z.mancha([x - r * 0.35, y - r * 0.38], [r * 0.20, r * 0.20], 1.0);
    }
    // Gotas sueltas que suben y se deshacen.
    for (i, [x, y]) in [
        [-0.78, 1.00],
        [0.80, 1.02],
        [0.66, 0.95],
        [-0.68, 0.92],
        [0.42, 1.05],
    ]
    .into_iter()
    .enumerate()
    {
        let i = i as f32;
        let sube = (t / VUELTA * (5.0 + i) + i * 0.37).fract();
        let r = 0.018 * (sube * PI).sin();
        z.mancha(
            [x + 0.03 * (t * 0.7 + i).sin(), y - 0.30 * sube],
            [r, r],
            1.0,
        );
    }
    if m.gotas > 0.0 && m.gotas < 1.0 {
        for i in 0..14 {
            let f = i as f32 / 13.0;
            let (a, v) = (
                -PI * (0.08 + 0.84 * f),
                1.05 + 0.45 * ((i * 7 % 5) as f32 / 4.0),
            );
            let s = m.gotas * 1.25;
            let r = 0.026 * (1.0 - m.gotas) + 0.006;
            z.mancha(
                [
                    a.cos() * v * s * 0.95,
                    0.95 + a.sin() * v * s + 1.25 * s * s,
                ],
                [r, r * 1.2],
                1.1 * suave(1.0, 0.7, m.gotas),
            );
        }
    }
}

/// Los que no son los suyos de siempre.
fn ojo(z: &mut Trazo, m: &Momento, l: f32, cara: &dyn Fn(P) -> P) {
    let (t, x, y) = (m.t, l * 0.178, 0.09);
    let con = |p: &[P]| p.iter().map(|q| cara(*q)).collect::<Vec<P>>();
    match m.ojos {
        Ojos::Suyos => {}
        Ojos::Puntitos => {
            let mut borde: Vec<P> = (0..14)
                .map(|i| {
                    let a = i as f32 / 14.0 * TAU;
                    [x + 0.092 * a.cos(), y + 0.128 * a.sin()]
                })
                .collect();
            borde.push(borde[0]);
            z.linea(&con(&borde), 1.2, 0.62, false);
            z.mancha(
                cara([x + 0.012 * (t * 2.3).sin(), y + 0.01]),
                [0.030, 0.034],
                1.3,
            );
        }
        Ojos::Corazones => {
            let r = 0.118 * (1.0 + 0.13 * (t * 4.4).sin().max(0.0));
            z.forma(
                &con(&adornos::corazon([x, y], r)),
                forma(1.0, 1.6, 1.0, 0.6),
                |_| 1.0,
            );
            z.mancha(cara([x - 0.040, y - 0.045]), [0.022, 0.020], 0.0);
        }
        Ojos::Estrellas => {
            let r = 0.140 * (1.0 + 0.10 * (t * 3.6).sin());
            z.forma(
                &con(&adornos::estrella([x, y], r, 0.10 * (t * 1.6).sin(), 5)),
                forma(1.0, 1.6, 1.0, 0.6),
                |_| 1.0,
            );
        }
        Ojos::Espirales => {
            let espiral: Vec<P> = (0..20)
                .map(|i| {
                    let s = i as f32 / 19.0;
                    let a = s * 13.0 - t * 5.0 * l;
                    [x + 0.115 * s * a.cos(), y + 0.125 * s * a.sin()]
                })
                .collect();
            z.linea(&con(&espiral), 1.15, 0.52, false);
        }
        Ojos::Brillantes => {
            z.mancha(cara([x, y + 0.010]), [0.108, 0.150], 1.3);
            z.mancha(cara([x, y + 0.090]), [0.074, 0.058], 0.55);
            let late = 1.0 + 0.12 * (t * 3.0).sin();
            z.mancha(
                cara([x - 0.034, y - 0.056]),
                [0.040 * late, 0.050 * late],
                0.0,
            );
            z.mancha(
                cara([x + 0.042, y + 0.030]),
                [0.022 * late, 0.026 * late],
                0.0,
            );
            z.mancha(cara([x - 0.030, y + 0.080]), [0.013, 0.013], 0.0);
            z.linea(
                &con(&[
                    [x - l * 0.115, y - 0.085],
                    [x - l * 0.02, y - 0.158],
                    [x + l * 0.095, y - 0.130],
                    [x + l * 0.150, y - 0.085],
                ]),
                1.3,
                0.80,
                false,
            );
        }
        Ojos::Cuadrados => {
            // Parpadean apagándose, y recorren lo que leen.
            let r = [0.088, 0.100];
            let caja = [
                [-1.0, -1.0],
                [1.0, -1.0],
                [1.0, 1.0],
                [-1.0, 1.0],
                [-1.0, -1.0],
            ]
            .map(|[a, b]| [x + a * r[0], y + b * r[1]]);
            for lado in caja.windows(2) {
                z.linea(&con(lado), 1.25, 0.60, false);
            }
            let mira = 0.036 * (t * 1.9).sin();
            z.mancha(cara([x + mira, y]), [0.036, 0.046], 1.35);
        }
        Ojos::Guiño if l > 0.0 => {
            z.linea(
                &con(&[
                    [x - 0.090, y + 0.030],
                    [x - 0.030, y - 0.030],
                    [x + 0.040, y - 0.026],
                    [x + 0.095, y + 0.030],
                ]),
                1.35,
                0.85,
                false,
            );
        }
        Ojos::Guiño => {
            z.mancha(cara([x, y + 0.004]), [0.084, 0.130], 1.3);
            z.mancha(cara([x, y + 0.060]), [0.052, 0.058], 0.62);
            z.mancha(cara([x - 0.022, y - 0.050]), [0.032, 0.040], 0.0);
        }
        Ojos::Rayas => {
            z.mancha(
                cara([x + 0.030 * (t * 0.5).sin(), y + 0.050]),
                [0.070, 0.058],
                1.2,
            );
            z.linea(
                &con(&[
                    [x - 0.105, y + 0.002],
                    [x, y - 0.006],
                    [x + 0.105, y + 0.002],
                ]),
                1.35,
                0.80,
                false,
            );
        }
        Ojos::Apretados => {
            z.linea(
                &con(&[[x - l * -0.075, y - 0.065], [x - l * 0.070, y + 0.005]]),
                1.3,
                0.78,
                false,
            );
            z.linea(
                &con(&[[x - l * 0.070, y + 0.005], [x - l * -0.075, y + 0.070]]),
                1.3,
                0.78,
                false,
            );
        }
    }
}

/// Al tocarla: anillos de agua que se abren desde ella, con destellos que se van con ellos.
fn poder(z: &mut Trazo, m: &Momento, [x, y]: P) {
    for i in 0..3 {
        let s = (m.poder * 1.35 - i as f32 * 0.16).clamp(0.0, 1.0);
        if s <= 0.0 || s >= 1.0 {
            continue;
        }
        let r = 0.35 + 0.90 * (1.0 - (1.0 - s).powi(3));
        let mut anillo: Vec<P> = (0..36)
            .map(|k| {
                let a = k as f32 / 36.0 * TAU;
                let r = r * (1.0 + 0.030 * (a * 7.0 + m.t * 3.0 + i as f32).sin());
                [x + r * a.cos(), y + r * 0.88 * a.sin()]
            })
            .collect();
        anillo.push(anillo[0]);
        z.linea(&anillo, 1.15 * (1.0 - s).powf(0.7), 0.9, false);
    }
    for i in 0..14 {
        let i = i as f32;
        let a = i * 2.399;
        let r = 0.45 + (0.50 + 0.28 * (i * 0.618).fract()) * (1.0 - (1.0 - m.poder).powi(2));
        let ve = (m.poder * PI).sin();
        adornos::destello(
            z,
            [x + r * a.cos(), y + r * 0.85 * a.sin()],
            0.075 * ve,
            1.1 * ve,
        );
    }
}

/// El pelo es agua: algo tira de él, y al pararse se balancea. Cada eje, dónde está y a qué velocidad va.
pub fn mecer_el_pelo(pelo: &mut [[f32; 2]; 2], tiron: P, dt: f32) {
    let f = TAU * 1.1;
    for ([donde, prisa], tiron) in pelo.iter_mut().zip(tiron) {
        *prisa += (f * f * (tiron - *donde) - 2.0 * 0.28 * f * *prisa) * dt;
        *donde = (*donde + *prisa * dt).clamp(-0.16, 0.16);
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Al parpadear, y con cualquier boca, los ojos y la boca no se juntan en una sola raya: ni grande ni en pequeño.
    #[test]
    fn los_ojos_y_la_boca_no_se_tocan() {
        for (filas, alto) in [(122.0, 2.56), (72.0, 2.02)] {
            let lado = alto / filas;
            for sonrie in [-0.6, 0.0, 0.6, 1.0] {
                for (abre, redonda, habla) in [
                    (0.0, 0.0, 0.0),
                    (0.0, 0.0, 1.0),
                    (1.0, 0.0, 1.0),
                    (0.4, -1.0, 1.0),
                ] {
                    for k in 0..=20 {
                        let p = Pose {
                            sonrie,
                            parpado: 1.05 * k as f32 / 20.0,
                            ..Pose::QUIETA
                        };
                        let m = Momento {
                            boca: [abre, redonda],
                            habla,
                            ..Momento::QUIETO
                        };
                        let mut z = Trazo::nuevo(80, 60, lado, [-40.0 * lado, -0.35]);
                        rostro(&mut z, &p, &m, &|q| q);
                        let (ancho, alto, puntos) = z.imagen();
                        let (ancho, alto) = (ancho as usize, alto as usize);
                        let lleno = |x: usize, y: usize| puntos[4 * (y * ancho + x)] > 60;
                        // Se llena desde la boca, y no puede llegar a la altura de los ojos.
                        let boca = ((0.20 + 0.35) / lado) as usize;
                        let mut van: Vec<(usize, usize)> = (boca..alto)
                            .filter(|y| lleno(ancho / 2, *y))
                            .map(|y| (ancho / 2, y))
                            .collect();
                        assert!(!van.is_empty(), "sin boca: {p:?}");
                        let mut vistos = vec![false; ancho * alto];
                        while let Some((x, y)) = van.pop() {
                            if std::mem::replace(&mut vistos[y * ancho + x], true) {
                                continue;
                            }
                            let arriba = -0.35 + y as f32 * lado;
                            assert!(arriba > 0.10, "se tocan: {p:?} {m:?}");
                            for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                                let (x, y) = (x.wrapping_add_signed(dx), y.wrapping_add_signed(dy));
                                if x < ancho && y < alto && lleno(x, y) {
                                    van.push((x, y));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
