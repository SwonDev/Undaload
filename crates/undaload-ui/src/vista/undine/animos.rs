//! El ánimo de fondo: lo que se le nota entre una cosa y otra, sin nada en las manos y sin decirlo. Las emociones son
//! reacciones a algo; esto cambia despacio, con la hora, con el año y con cómo va la última hora.

use undaload_sistema::celebradas::Estacion;

use super::figura::{Pose, Signo};
use super::trazo::suave;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Animo {
    Tranquila,
    Concentrada,
    Traviesa,
    Timida,
    Pensativa,
    Impaciente,
    Satisfecha,
    RecienLevantada,
    Despejada,
    MediaTarde,
    Madrugada,
    Contenta,
    Ilusionada,
    Preocupada,
    Aliviada,
    Atenta,
    Curiosa,
    Acompana,
    Distraida,
    Nostalgica,
    Esceptica,
    Orgullosa,
    ConFrio,
    Acalorada,
    ConSueno,
    // Estos no salen solos: son de la conversación.
    Tierna,
    Apenada,
    Risuena,
    Sorprendida,
    Apurada,
    Avergonzada,
    Animosa,
    Agradecida,
    SeDespide,
}

/// Cómo pone el cuerpo: hacia dónde echa el peso, cuánto se encoge (por debajo de cero, se estira), a qué ritmo respira y lo
/// que tirita.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cuerpo {
    pub peso: f32,
    pub encoge: f32,
    pub ritmo: f32,
    pub tiembla: f32,
    pub rubor: f32,
    /// Lo que le sale junto a la frente, y cuánto ha salido.
    pub signo: Signo,
    pub sale: f32,
    /// Lo que se le ven las manos cuando las levanta.
    pub manos: f32,
    /// El brillo de los ojos.
    pub brillo: f32,
    /// Lo cerrado que tiene un ojo solo.
    pub guina: f32,
}

impl Cuerpo {
    pub const SUYO: Self = Self {
        peso: 0.0,
        encoge: 0.0,
        ritmo: 1.6,
        tiembla: 0.0,
        rubor: 0.0,
        signo: Signo::Nada,
        sale: 0.0,
        manos: 0.0,
        brillo: 0.0,
        guina: 0.0,
    };
}

/// Lo que se sabe al cambiar de ánimo.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Situacion {
    pub hora: u32,
    pub estacion: Option<Estacion>,
    /// Lo que ha salido bien y mal en la última hora, y si lo último ha sido bueno después de algo malo.
    pub bien: usize,
    pub mal: usize,
    pub mejora: bool,
    /// Baja algo, o tendría que bajar y no baja.
    pub baja: bool,
    pub parada: bool,
    pub suena: bool,
    /// La persona ha escrito hace poco.
    pub escribe: bool,
    pub de_fiesta: bool,
    /// Un día de silencio.
    pub callada: bool,
}

impl Cuerpo {
    /// Lo mismo, notándosele menos: `k`, de 0 a 1.
    #[must_use]
    pub fn a_medias(self, k: f32) -> Self {
        let va = |de: f32, a: f32| de + (a - de) * k;
        let suyo = Self::SUYO;
        Self {
            peso: va(suyo.peso, self.peso),
            encoge: va(suyo.encoge, self.encoge),
            ritmo: va(suyo.ritmo, self.ritmo),
            tiembla: va(suyo.tiembla, self.tiembla),
            rubor: va(suyo.rubor, self.rubor),
            signo: self.signo,
            // Si apenas lo siente, no le sale: solo la postura.
            sale: self.sale * suave(0.60, 0.80, k),
            manos: va(suyo.manos, self.manos),
            brillo: va(suyo.brillo, self.brillo),
            guina: va(suyo.guina, self.guina),
        }
    }
}

/// Lo que se ve el signo de su frente, en segundos.
const DURA_EL_SIGNO: f32 = 2.0;

/// Lo que está diciendo adiós con la mano antes de que le entre el sueño.
const ADIOS: f32 = 2.8;

/// Va de un valor a otro por pasos: en qué segundo empieza cada uno y a cuánto llega. Vuelve a empezar cada `vuelta`.
fn va(t: f32, vuelta: f32, pasos: &[(f32, f32)]) -> f32 {
    let t = t % vuelta;
    pasos
        .iter()
        .fold(pasos.last().map_or(0.0, |p| p.1), |v, (de, a)| {
            v + (a - v) * super::trazo::suave(0.0, 0.45, t - de)
        })
}

impl Animo {
    /// Los que tiene sola, según el día.
    pub const TODOS: [Self; 25] = [
        Self::Tranquila,
        Self::Concentrada,
        Self::Traviesa,
        Self::Timida,
        Self::Pensativa,
        Self::Impaciente,
        Self::Satisfecha,
        Self::RecienLevantada,
        Self::Despejada,
        Self::MediaTarde,
        Self::Madrugada,
        Self::Contenta,
        Self::Ilusionada,
        Self::Preocupada,
        Self::Aliviada,
        Self::Atenta,
        Self::Curiosa,
        Self::Acompana,
        Self::Distraida,
        Self::Nostalgica,
        Self::Esceptica,
        Self::Orgullosa,
        Self::ConFrio,
        Self::Acalorada,
        Self::ConSueno,
    ];

    #[cfg(test)]
    pub const DE_LA_CHARLA: [Self; 9] = [
        Self::Tierna,
        Self::Apenada,
        Self::Risuena,
        Self::Sorprendida,
        Self::Apurada,
        Self::Avergonzada,
        Self::Animosa,
        Self::Agradecida,
        Self::SeDespide,
    ];

    /// Cómo está a los `t` segundos de ponerse así.
    #[allow(clippy::too_many_lines, reason = "una postura por rama")]
    pub fn postura(self, t: f32) -> (Pose, Cuerpo) {
        let s = |v: f32| (t * v).sin();
        let q = Pose {
            gota: 0.0,
            ..Pose::QUIETA
        };
        let mut c = Cuerpo::SUYO;
        let pose = match self {
            // Tranquila: las manos recogidas en el regazo, se mece entera y respira despacio.
            Self::Tranquila => {
                c.ritmo = 1.0;
                c.peso = 0.28 * s(0.785);
                c.encoge = 0.15;
                Pose {
                    parpado: 0.80,
                    sonrie: 0.55,
                    cejas: 0.15,
                    cabeza: 0.05 * s(0.785),
                    mira: [0.25 * s(0.4), 0.0],
                    izquierdo: [-0.66, 0.70, -0.05, 0.655],
                    derecho: [0.66, 0.70, 0.05, 0.670],
                    ..q
                }
            }
            // Concentrada: encogida sobre lo suyo, la mano en la barbilla y la otra sujetando el codo. Casi no se mueve.
            Self::Concentrada => {
                c.encoge = 0.75;
                c.ritmo = 1.2;
                c.peso = -0.18;
                let toca = va(t, 4.0, &[(0.0, 0.0), (2.2, 1.0), (2.8, 0.0)]);
                Pose {
                    parpado: 0.60,
                    sonrie: -0.02,
                    cejas: -0.75,
                    cabeza: -0.10 + 0.03 * toca,
                    mira: [
                        -0.25 + 0.5 * va(t, 4.0, &[(0.0, 0.0), (1.2, 1.0), (2.6, 0.0)]),
                        0.85,
                    ],
                    caida: 0.25,
                    izquierdo: [-0.38, 0.70, 0.20, 0.72],
                    derecho: [0.40, 0.74, 0.11, 0.41 - 0.025 * toca],
                    ..q
                }
            }
            // Traviesa: la cabeza echada a un lado, las manos a la espalda, media sonrisa, y guiña un ojo.
            Self::Traviesa => {
                let l = va(t, 3.4, &[(0.0, -1.0), (1.7, 1.0)]);
                c.peso = 0.75;
                c.encoge = -0.40 + 0.25 * (t * 7.2).sin().abs();
                c.guina = va(t, 3.4, &[(0.0, 0.0), (0.4, 1.0), (1.9, 0.0)]);
                Pose {
                    parpado: 0.90,
                    sonrie: 1.0,
                    tuerce: -0.5,
                    cejas: 0.6,
                    cabeza: 0.27 + 0.03 * l,
                    vuelve: -0.3,
                    mira: [-0.5, -0.1],
                    izquierdo: [-0.40, 0.60, -0.13, 0.76],
                    derecho: [0.40, 0.60, 0.13, 0.76],
                    ..q
                }
            }
            // Tímida: se encoge, junta los dedos delante del pecho, mira un momento y aparta la vista.
            Self::Timida => {
                c.encoge = 0.95;
                c.peso = 0.22 * s(1.57);
                let ve = va(t, 4.0, &[(0.0, 0.0), (1.4, 1.0), (2.3, 0.0)]);
                let d = 0.028 * (t * 6.3).sin().max(0.0);
                Pose {
                    parpado: 0.62 + 0.38 * ve,
                    sonrie: 0.30,
                    cejas: 0.95,
                    cabeza: 0.20 - 0.12 * ve,
                    vuelve: -0.8 + 0.8 * ve,
                    mira: [-0.9 + 0.9 * ve, 0.75 - 0.75 * ve],
                    caida: 0.20,
                    izquierdo: [-0.30, 0.66, -0.055 - d, 0.545],
                    derecho: [0.30, 0.66, 0.055 + d, 0.545],
                    ..q
                }
            }
            // Pensativa: echada hacia atrás, el dedo en la mejilla y la vista arriba; ladea la cabeza cuando se le ocurre otra cosa.
            Self::Pensativa => {
                c.peso = 0.55;
                c.ritmo = 1.2;
                let l = va(t, 4.0, &[(0.0, 0.0), (2.0, 1.0)]);
                Pose {
                    parpado: 0.92,
                    sonrie: 0.10,
                    cejas: 0.55,
                    cabeza: 0.16 - 0.24 * l,
                    vuelve: 0.5 - 1.0 * l,
                    mira: [0.8 - 1.5 * l, -0.95],
                    izquierdo: [-0.36, 0.70, 0.10, 0.76],
                    derecho: [0.44, 0.66, 0.25, 0.30 - 0.02 * s(5.0)],
                    ..q
                }
            }
            // Impaciente: el peso en una cadera, una mano en la cintura y la otra dando golpecitos; suspira.
            Self::Impaciente => {
                let x = va(t, 4.0, &[(0.0, 0.0), (2.7, 1.0), (3.5, 0.0)]);
                c.peso = -0.85;
                c.encoge = 0.55 * x - 0.1;
                let g = 0.05 * (t * 13.0).sin().max(0.0) * (1.0 - x);
                Pose {
                    parpado: 0.85 - 0.45 * x,
                    sonrie: -0.15 - 0.2 * x,
                    abre: 0.35 * x,
                    cejas: -0.35 + 0.5 * x,
                    cabeza: 0.12 - 0.05 * x,
                    vuelve: 0.5,
                    mira: [0.95, -0.55 * (1.0 - x)],
                    caida: 0.5 * x,
                    izquierdo: [-0.46, 0.60, -0.17, 0.72],
                    derecho: [0.46, 0.68, 0.58, 0.60 + g],
                    ..q
                }
            }
            // Satisfecha: estirada, las dos manos en la cintura, los ojos cerrados y un par de cabezadas.
            Self::Satisfecha => {
                c.encoge = -0.75;
                c.ritmo = 1.3;
                let asiente = va(
                    t,
                    4.0,
                    &[(0.0, 0.0), (1.0, 1.0), (1.5, 0.0), (2.0, 1.0), (2.5, 0.0)],
                );
                Pose {
                    parpado: 0.06,
                    sonrie: 0.95,
                    cejas: 0.6,
                    cabeza: -0.04 + 0.05 * s(0.785),
                    mira: [0.0, 0.9 * asiente - 0.4],
                    izquierdo: [-0.47, 0.58, -0.16, 0.70],
                    derecho: [0.47, 0.58, 0.16, 0.70],
                    ..q
                }
            }
            // Recién levantada: se despereza con los dos brazos arriba, bosteza y se le caen.
            Self::RecienLevantada => {
                let e = va(t, 4.0, &[(0.0, 0.0), (0.8, 1.0), (2.4, 0.0)]);
                c.encoge = 0.55 - 1.3 * e;
                c.peso = 0.35 * e * s(2.0);
                Pose {
                    parpado: 0.40 - 0.36 * e,
                    sonrie: 0.1,
                    abre: 1.15 * e,
                    cejas: 0.6 * e - 0.1,
                    cabeza: 0.10 - 0.16 * e,
                    caida: 0.55 - 0.4 * e,
                    izquierdo: [
                        -0.34 - 0.28 * e,
                        0.74 - 0.40 * e,
                        -0.38 - 0.44 * e,
                        0.94 - 1.18 * e,
                    ],
                    derecho: [
                        0.34 + 0.26 * e,
                        0.74 - 0.40 * e,
                        0.38 + 0.38 * e,
                        0.94 - 1.20 * e,
                    ],
                    ..q
                }
            }
            // Despejada: derecha, los hombros atrás, mira a todas partes de un golpe.
            Self::Despejada => {
                let l = va(t, 3.2, &[(0.0, -1.0), (1.0, 0.0), (1.8, 1.0)]);
                c.encoge = -0.6;
                c.ritmo = 2.0;
                Pose {
                    parpado: 1.08,
                    sonrie: 0.8,
                    cejas: 0.7,
                    abre: 0.25,
                    cabeza: 0.05 * l,
                    vuelve: 0.9 * l,
                    mira: [1.1 * l, -0.1],
                    izquierdo: [-0.42, 0.66, -0.52, 0.84],
                    derecho: [0.42, 0.66, 0.52, 0.84],
                    ..q
                }
            }
            // A media tarde: apoyada en una mano, mirando pasar el agua.
            Self::MediaTarde => {
                c.peso = 0.65;
                c.encoge = 0.5;
                c.ritmo = 1.0;
                Pose {
                    parpado: 0.72,
                    sonrie: 0.35,
                    cejas: 0.1,
                    cabeza: 0.22 + 0.02 * s(0.785),
                    vuelve: -0.5,
                    mira: [-0.7 + 0.5 * s(0.5), 0.5],
                    caida: 0.2,
                    izquierdo: [-0.34, 0.72, 0.06, 0.80],
                    derecho: [0.46, 0.72, 0.30, 0.34],
                    ..q
                }
            }
            // De madrugada: el dedo en los labios, baja la voz y mira a los lados.
            Self::Madrugada => {
                let l = va(t, 4.0, &[(0.0, 0.0), (1.4, -1.0), (2.4, 1.0), (3.4, 0.0)]);
                c.encoge = 0.65;
                Pose {
                    parpado: 0.80,
                    sonrie: 0.45,
                    cejas: 0.5,
                    cabeza: 0.04 + 0.05 * l,
                    vuelve: 0.4 * l,
                    mira: [1.0 * l, 0.0],
                    izquierdo: [-0.36, 0.72, -0.12, 0.84],
                    derecho: [0.38, 0.62, 0.03, 0.33],
                    ..q
                }
            }
            // Contenta: bota despacio y los brazos la acompañan.
            Self::Contenta => {
                let k = (t * 4.6).sin();
                c.encoge = -0.25 * k.max(0.0) + 0.25 * (-k).max(0.0);
                c.peso = 0.25 * s(2.3);
                Pose {
                    sonrie: 1.0,
                    cejas: 0.8,
                    abre: 0.95,
                    // Con cada balanceo, un momento con los ojos cerrados de gusto.
                    parpado: if s(1.15) > 0.55 { 0.04 } else { 0.95 },
                    cabeza: 0.07 * s(2.3),
                    izquierdo: [-0.44, 0.62, -0.66, 0.58 - 0.09 * k],
                    derecho: [0.44, 0.62, 0.66, 0.58 - 0.09 * k],
                    ..q
                }
            }
            // Ilusionada: las manos juntas en el pecho, los ojos con brillo, la boca abierta y no para quieta.
            Self::Ilusionada => {
                c.encoge = -0.45 + 0.35 * (t * 5.5).sin().abs();
                c.ritmo = 2.4;
                c.brillo = 1.0;
                (c.signo, c.sale) = (Signo::Destellos, 1.0);
                Pose {
                    parpado: 1.10,
                    sonrie: 1.0,
                    abre: 1.05,
                    cejas: 1.0,
                    cabeza: 0.07 * s(2.6),
                    mira: [0.0, -0.5],
                    izquierdo: [-0.62, 0.74, -0.05, 0.415],
                    derecho: [0.62, 0.74, 0.05, 0.415],
                    ..q
                }
            }
            // Preocupada: se abraza un brazo, se balancea poco y vuelve a mirar a lo mismo.
            Self::Preocupada => {
                let l = va(t, 4.0, &[(0.0, 0.0), (1.6, 1.0), (3.0, 0.0)]);
                c.encoge = 0.7;
                c.peso = 0.20 * s(2.1);
                Pose {
                    parpado: 0.95,
                    sonrie: -0.45,
                    cejas: 1.0,
                    cabeza: -0.08,
                    vuelve: 0.6 * l,
                    mira: [0.9 * l, 0.35],
                    caida: 0.3,
                    izquierdo: [-0.36, 0.72, 0.22, 0.66],
                    derecho: [0.34, 0.74, 0.38, 0.94],
                    ..q
                }
            }
            // Aliviada: la mano en el pecho, suelta el aire entero y se le bajan los hombros.
            Self::Aliviada => {
                let e = va(t, 4.0, &[(0.0, 0.0), (0.5, 1.0), (1.5, 0.0)]);
                c.encoge = 0.55 - 1.1 * e;
                Pose {
                    parpado: 0.10 + 0.55 * va(t, 4.0, &[(0.0, 0.0), (2.6, 1.0)]),
                    sonrie: 0.6 - 0.4 * e,
                    abre: 0.40 * (1.0 - e) * va(t, 4.0, &[(0.0, 0.0), (1.5, 1.0), (2.3, 0.0)]),
                    cejas: 0.7,
                    cabeza: 0.12 - 0.12 * e,
                    caida: 0.25 * (1.0 - e),
                    izquierdo: [-0.34, 0.74, -0.42, 0.94],
                    derecho: [0.36, 0.68, 0.03, 0.56],
                    ..q
                }
            }
            // Atenta: se inclina hacia quien habla, la mano en la oreja, y asiente.
            Self::Atenta => {
                let asiente = va(t, 4.0, &[(0.0, 0.0), (1.6, 1.0), (2.0, 0.0)]);
                c.peso = 0.8;
                c.encoge = 0.2;
                Pose {
                    parpado: 1.0,
                    sonrie: 0.35,
                    cejas: 0.7,
                    cabeza: 0.16 + 0.05 * asiente,
                    vuelve: 0.5,
                    mira: [0.4, 0.5 * asiente],
                    izquierdo: [-0.36, 0.70, -0.16, 0.82],
                    derecho: [0.62, 0.40, 0.49, 0.06],
                    ..q
                }
            }
            // Curiosa: estira el cuello a un lado y al otro para verlo mejor.
            Self::Curiosa => {
                let l = va(t, 3.6, &[(0.0, -1.0), (1.8, 1.0)]);
                c.peso = 1.0 * l;
                c.encoge = -0.35;
                (c.signo, c.sale) = (Signo::Duda, 1.0);
                Pose {
                    parpado: 1.08,
                    sonrie: 0.3,
                    abre: 0.25,
                    cejas: 0.8,
                    cabeza: 0.20 * l,
                    vuelve: 0.4 * l,
                    mira: [0.5 * l, 0.2],
                    izquierdo: [-0.40, 0.72, -0.34, 0.90],
                    derecho: [0.40, 0.72, 0.34, 0.90],
                    ..q
                }
            }
            // Acompaña en silencio: sentada en el agua, las manos juntas abajo, y mira hacia donde está la persona.
            Self::Acompana => {
                c.encoge = 1.0;
                c.ritmo = 0.9;
                c.peso = 0.12 * s(0.6);
                Pose {
                    parpado: 0.78,
                    sonrie: 0.40,
                    cejas: 0.2,
                    cabeza: 0.05,
                    mira: [0.0, -0.35],
                    caida: 0.1,
                    izquierdo: [-0.32, 0.74, -0.05, 0.86],
                    derecho: [0.32, 0.74, 0.05, 0.86],
                    ..q
                }
            }
            // Distraída: la mirada se le va detrás de algo que flota, y vuelve de golpe.
            Self::Distraida => {
                let u = (t % 4.0) / 4.0;
                let sigue = if u < 0.8 {
                    u / 0.8
                } else {
                    1.0 - ((u - 0.8) / 0.05).min(1.0)
                };
                c.peso = -0.2 + 0.9 * sigue;
                c.ritmo = 1.2;
                Pose {
                    parpado: 0.85 + 0.2 * f32::from(u > 0.82),
                    sonrie: 0.2,
                    abre: 0.2 * sigue,
                    cejas: 0.3,
                    cabeza: 0.02 + 0.12 * sigue,
                    vuelve: -0.5 + 1.4 * sigue,
                    mira: [-0.6 + 1.7 * sigue, -0.6 - 0.4 * (sigue * 6.0).sin()],
                    izquierdo: [-0.34, 0.74, -0.40, 0.95],
                    derecho: [0.42, 0.68, 0.56 + 0.06 * sigue, 0.66 - 0.16 * sigue],
                    ..q
                }
            }
            // Nostálgica: la mano en la mejilla, los ojos lejos y el pelo sin fuerza.
            Self::Nostalgica => {
                c.peso = -0.6;
                c.encoge = 0.35;
                c.ritmo = 0.9;
                Pose {
                    parpado: 0.66,
                    sonrie: 0.22,
                    cejas: 0.65,
                    cabeza: -0.18 + 0.02 * s(0.6),
                    vuelve: -0.8,
                    mira: [-0.9, -0.5],
                    caida: 0.45,
                    izquierdo: [-0.46, 0.66, -0.29, 0.32],
                    derecho: [0.34, 0.74, 0.02, 0.80],
                    ..q
                }
            }
            // Escéptica: los brazos cruzados, ladeada, y una ceja que no se lo cree.
            Self::Esceptica => {
                let l = va(t, 4.0, &[(0.0, 0.0), (1.8, 1.0), (3.2, 0.0)]);
                c.peso = -0.5;
                Pose {
                    parpado: 0.58,
                    sonrie: -0.18,
                    cejas: -0.55 + 0.5 * l,
                    cabeza: -0.13 + 0.05 * l,
                    vuelve: 0.4,
                    mira: [0.8, 0.0 - 0.8 * l],
                    izquierdo: [-0.42, 0.70, 0.15, 0.62],
                    derecho: [0.42, 0.70, -0.15, 0.70],
                    ..q
                }
            }
            // Orgullosa: las manos en la cintura, bien estirada, y mira de reojo si la miran.
            Self::Orgullosa => {
                let l = va(t, 4.0, &[(0.0, 0.0), (2.0, 1.0), (2.7, 0.0)]);
                c.encoge = -0.85;
                Pose {
                    parpado: 0.50 + 0.3 * l,
                    sonrie: 0.70 + 0.3 * l,
                    cejas: 0.35,
                    cabeza: -0.12,
                    vuelve: -0.7 + 0.5 * l,
                    mira: [-1.0 + 1.6 * l, -0.4],
                    izquierdo: [-1.00, 0.60, -0.17, 0.80],
                    derecho: [1.00, 0.60, 0.17, 0.80],
                    ..q
                }
            }
            // Con frío: se abraza, se encoge y tirita.
            Self::ConFrio => {
                c.encoge = 1.05;
                c.tiembla = 0.55;
                c.ritmo = 2.6;
                Pose {
                    parpado: 0.80,
                    sonrie: -0.25,
                    cejas: 0.8,
                    cabeza: 0.06,
                    mira: [0.0, 0.1],
                    izquierdo: [-0.40, 0.64, 0.19, 0.52],
                    derecho: [0.40, 0.64, -0.19, 0.58],
                    ..q
                }
            }
            // Acalorada: se abanica con la mano, el pelo caído y la boca abierta.
            Self::Acalorada => {
                c.encoge = 0.35;
                c.peso = -0.35;
                let g = 0.08 * (t * 10.0).sin();
                Pose {
                    parpado: 0.55,
                    sonrie: 0.0,
                    abre: 0.45,
                    cejas: 0.6,
                    cabeza: -0.14,
                    caida: 0.6,
                    mira: [0.3, 0.2],
                    izquierdo: [-0.34, 0.76, -0.42, 0.98],
                    derecho: [0.56, 0.48, 0.44 + g, 0.18 - 0.4 * g],
                    ..q
                }
            }
            // Tierna: las dos manos en el pecho, la cabeza ladeada y la mirada quieta en quien le habla.
            Self::Tierna => {
                c.peso = 0.22 * s(0.9);
                c.encoge = 0.20;
                c.ritmo = 1.0;
                c.rubor = 0.35;
                (c.signo, c.sale) = (Signo::Corazon, 1.0);
                Pose {
                    parpado: 0.80,
                    sonrie: 0.55,
                    cejas: -0.35,
                    cabeza: 0.17 + 0.02 * s(0.9),
                    mira: [0.0, -0.15],
                    izquierdo: [-0.36, 0.66, 0.03, 0.56],
                    derecho: [0.36, 0.66, -0.01, 0.62],
                    ..q
                }
            }
            // Apenada: hundida, el pelo sin fuerza, las cejas caídas y la vista en el suelo; suspira y apenas la levanta.
            Self::Apenada => {
                let ve = va(t, 6.0, &[(0.0, 0.0), (3.4, 1.0), (4.6, 0.0)]);
                c.encoge = 1.15 - 0.25 * ve;
                c.peso = -0.30;
                c.ritmo = 0.8;
                Pose {
                    parpado: 0.66,
                    sonrie: -1.5,
                    cejas: -1.9,
                    cabeza: -0.17 + 0.05 * ve,
                    mira: [-0.6, 3.2 - 1.6 * ve],
                    caida: 1.0,
                    izquierdo: [-0.24, 0.78, -0.06, 0.98],
                    derecho: [0.24, 0.78, 0.06, 1.00],
                    ..q
                }
            }
            // Risueña: a carcajadas, con las manos en la barriga, echada hacia atrás y los hombros subiendo y bajando.
            Self::Risuena => {
                let rie = va(t, 3.4, &[(0.0, 1.0), (1.7, 0.45), (2.4, 1.0)]);
                c.encoge = 0.30 - 0.85 * rie * (t * 8.6).sin().abs();
                c.peso = -0.55;
                c.rubor = 0.35;
                Pose {
                    parpado: 0.04,
                    sonrie: 1.25,
                    abre: 0.95 + 0.30 * rie,
                    cejas: 0.9,
                    cabeza: -0.20 + 0.05 * s(8.6) * rie,
                    mira: [0.0, -0.6],
                    izquierdo: [-0.52, 0.62, -0.10, 0.70],
                    derecho: [0.52, 0.62, 0.10, 0.74],
                    ..q
                }
            }
            // Sorprendida: se estira, las manos a las mejillas y los ojos muy abiertos.
            Self::Sorprendida => {
                let pasa = va(t, 60.0, &[(0.0, 1.0), (1.6, 0.35)]);
                c.encoge = -0.75 * pasa;
                (c.signo, c.sale) = (Signo::Rayos, (2.0 * pasa - 0.7).max(0.0));
                Pose {
                    parpado: 1.02 + 0.13 * pasa,
                    sonrie: 0.28,
                    abre: 0.30 + 1.00 * pasa,
                    cejas: 1.0 + 0.8 * pasa,
                    cabeza: -0.05,
                    mira: [0.0, -0.2],
                    izquierdo: [-0.47, 0.60, -0.31, 0.27],
                    derecho: [0.47, 0.60, 0.31, 0.27],
                    ..q
                }
            }
            // Apurada: se rasca la cabeza con el codo bien abierto, la boca torcida, una gota y la vista que se le escapa.
            Self::Apurada => {
                let l = va(t, 3.6, &[(0.0, -1.0), (1.2, 0.1), (1.9, 0.9), (2.9, -1.0)]);
                c.encoge = 0.30;
                c.peso = -0.60;
                c.rubor = 0.35;
                (c.signo, c.sale) = (Signo::Gota, 1.0);
                Pose {
                    parpado: 0.92,
                    sonrie: 0.0,
                    tuerce: 1.0,
                    cejas: -0.80,
                    cabeza: -0.10 + 0.03 * l,
                    vuelve: 0.4 * l,
                    mira: [1.3 * l, -0.2],
                    izquierdo: [-0.34, 0.74, -0.30, 0.92],
                    derecho: [1.02, 0.34, 0.50, 0.00 + 0.045 * s(9.0)],
                    ..q
                }
            }
            // Avergonzada: colorada, con las manos en las mejillas, encogida, y mira a otra parte.
            Self::Avergonzada => {
                let ve = va(t, 4.4, &[(0.0, 0.0), (2.4, 1.0), (3.4, 0.0)]);
                c.encoge = 1.30 - 0.30 * ve;
                c.peso = 0.60;
                c.rubor = 1.0;
                c.manos = 0.6;
                Pose {
                    parpado: 0.72,
                    sonrie: 0.0,
                    tuerce: -0.9,
                    cejas: -1.20,
                    cabeza: 0.13 - 0.04 * ve,
                    vuelve: 0.2,
                    mira: [1.8 - 1.5 * ve, -2.4],
                    izquierdo: [-0.74, 0.74, -0.31, 0.25],
                    derecho: [0.80, 0.74, 0.43, 0.29],
                    ..q
                }
            }
            // Animosa: los dos puños arriba, que bajan y vuelven a subir, y una sonrisa de oreja a oreja.
            Self::Animosa => {
                let k = va(t, 2.4, &[(0.0, 1.0), (0.45, 0.0), (0.85, 1.0), (1.9, 0.0)]);
                c.encoge = 0.15 - 0.90 * k;
                c.rubor = 0.25;
                c.manos = 1.3;
                Pose {
                    parpado: 1.0,
                    sonrie: 1.0,
                    abre: 1.10 + 0.20 * k,
                    cejas: 1.0,
                    cabeza: 0.06 * s(5.2),
                    mira: [0.0, -0.3],
                    izquierdo: [-0.98, 0.86, -0.72, 0.36 - 0.36 * k],
                    derecho: [0.98, 0.86, 0.72, 0.36 - 0.36 * k],
                    ..q
                }
            }
            // Agradecida: las manos juntas delante de la barbilla y una reverencia, que repite más corta.
            Self::Agradecida => {
                let v = va(
                    t,
                    60.0,
                    &[(0.0, 0.0), (0.4, 1.0), (1.5, 0.0), (2.4, 0.45), (3.0, 0.0)],
                );
                c.encoge = 0.10 + 1.00 * v;
                c.rubor = 0.25;
                Pose {
                    parpado: 0.90 - 0.86 * v,
                    sonrie: 0.90,
                    cejas: 0.30,
                    cabeza: 0.04 + 0.10 * v,
                    mira: [0.0, 0.5 * v - 0.1],
                    izquierdo: [-0.58, 0.72, -0.045, 0.36],
                    derecho: [0.58, 0.72, 0.045, 0.36],
                    ..q
                }
            }
            // Se despide: dice adiós con la mano y luego le puede el sueño.
            Self::SeDespide if t < ADIOS => {
                let mano = 0.14 * s(8.0);
                c.peso = -0.35;
                c.manos = 1.0;
                Pose {
                    parpado: 0.95,
                    sonrie: 0.90,
                    cejas: 0.6,
                    cabeza: -0.08 + 0.03 * s(4.0),
                    izquierdo: [-0.34, 0.72, -0.44, 0.92],
                    derecho: [0.98, 0.46, 0.96 + mano, -0.22 + 0.4 * mano.abs()],
                    ..q
                }
            }
            Self::SeDespide => return Self::ConSueno.postura(t - ADIOS),
            // Con sueño: los brazos colgando, se le va cayendo la cabeza y de pronto se despierta.
            Self::ConSueno => {
                let u = (t % 4.0) / 4.0;
                let cae = if u < 0.82 {
                    (u / 0.82).powi(2)
                } else {
                    1.0 - ((u - 0.82) / 0.06).min(1.0)
                };
                c.encoge = 0.35 + 0.75 * cae;
                c.ritmo = 0.9;
                c.peso = 0.45 * cae;
                Pose {
                    parpado: 0.62 - 0.60 * cae,
                    sonrie: 0.05,
                    cejas: -0.15 + 0.9 * (1.0 - cae) * f32::from(u > 0.86),
                    cabeza: 0.04 + 0.30 * cae,
                    mira: [0.0, 0.8 * cae],
                    caida: 0.35 + 0.45 * cae,
                    izquierdo: [-0.30, 0.74, -0.33, 0.96],
                    derecho: [0.30, 0.74, 0.33, 0.96],
                    ..q
                }
            }
        };
        // El signo sale al cambiar de ánimo, y se va: fijo toda la charla, cansaría.
        c.sale *= suave(DURA_EL_SIGNO + 0.5, DURA_EL_SIGNO, t);
        (pose, c)
    }

    /// Cuánto pega con lo que pasa. Cero: ahora no.
    fn pega(self, s: &Situacion) -> usize {
        let h = s.hora;
        let si = |cuando: bool, cuanto: usize| if cuando { cuanto } else { 0 };
        if s.callada {
            return match self {
                Self::Tranquila | Self::Acompana => 3,
                Self::Atenta | Self::Pensativa => 2,
                _ => 0,
            };
        }
        // Lo que acaba de pasar pesa más que la hora.
        let pasa_algo = s.mejora || s.mal > 0 || s.parada;
        match self {
            Self::RecienLevantada => si((6..=9).contains(&h), 5),
            Self::Despejada => si((9..=13).contains(&h), 4),
            Self::MediaTarde => si((16..=19).contains(&h), 4),
            Self::ConSueno => si(!(6..23).contains(&h), 4),
            Self::Madrugada => si(h < 6, 5),
            Self::Tranquila => si(!pasa_algo, 3),
            Self::Contenta => si(s.mal == 0, 2) + 3 * s.bien.min(2),
            Self::Satisfecha => 3 * s.bien.min(2),
            Self::Aliviada => si(s.mejora, 9),
            Self::Preocupada => si(s.mal > 0 && !s.mejora, 8),
            Self::Impaciente => si(s.parada, 7),
            Self::Ilusionada => si(s.de_fiesta, 6) + si(s.baja && !s.parada, 4),
            Self::Atenta => 1 + si(s.escribe, 4),
            Self::Curiosa => 2 + si(s.escribe, 2),
            Self::Concentrada => 1 + si(s.escribe || s.baja, 2),
            Self::Acompana => 1 + si(s.suena, 5),
            Self::Distraida | Self::Pensativa => si(!pasa_algo, 2),
            Self::Traviesa => si(!pasa_algo && (10..=22).contains(&h), 2),
            Self::Timida | Self::Esceptica => 1,
            // Salen de lo que se habla, no de la hora.
            Self::Tierna
            | Self::Apenada
            | Self::Risuena
            | Self::Sorprendida
            | Self::Apurada
            | Self::Avergonzada
            | Self::Animosa
            | Self::Agradecida
            | Self::SeDespide => 0,
            Self::Nostalgica => 1 + si(s.estacion == Some(Estacion::Otoño), 2),
            Self::Orgullosa => 1 + si(s.bien > 0, 2),
            Self::ConFrio => si(
                s.estacion == Some(Estacion::Invierno),
                2 + si(!(10..20).contains(&h), 1),
            ),
            Self::Acalorada => si(
                s.estacion == Some(Estacion::Verano) && (12..=18).contains(&h),
                4,
            ),
        }
    }

    /// El que toca ahora, sin repetir los `ultimos`. `azar` da un número menor que el que se le pasa.
    pub fn elegir(s: &Situacion, ultimos: &[Self], azar: &mut dyn FnMut(usize) -> usize) -> Self {
        let pesos = Self::TODOS.map(|a| if ultimos.contains(&a) { 0 } else { a.pega(s) });
        let mut cae = azar(pesos.iter().sum::<usize>().max(1));
        for (a, peso) in Self::TODOS.into_iter().zip(pesos) {
            if cae < peso {
                return a;
            }
            cae -= peso;
        }
        Self::Tranquila
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn azar() -> impl FnMut(usize) -> usize {
        let mut n = 7_u32;
        move |de| {
            n = super::super::otro_azar(n);
            n as usize % de.max(1)
        }
    }

    /// Mil días abriéndola a ratos: salen todos, ninguno se hace pesado y no se repite uno de los cinco últimos.
    #[test]
    fn en_mil_dias_salen_todos_y_ninguno_cansa() {
        let mut elige = azar();
        let mut veces = std::collections::HashMap::<Animo, usize>::new();
        let mut ultimos: Vec<Animo> = vec![];
        for dia in 0..1_000_usize {
            let estacion = [
                Estacion::Invierno,
                Estacion::Primavera,
                Estacion::Verano,
                Estacion::Otoño,
            ][dia / 91 % 4];
            for hora in [1, 8, 11, 17, 20, 22] {
                let suerte = elige(10);
                let s = Situacion {
                    hora,
                    estacion: Some(estacion),
                    bien: usize::from(suerte > 5),
                    mal: usize::from(suerte < 2),
                    mejora: suerte == 9,
                    baja: suerte.is_multiple_of(3),
                    parada: suerte == 3,
                    suena: suerte == 4,
                    escribe: suerte.is_multiple_of(2),
                    ..Situacion::default()
                };
                let cual = Animo::elegir(&s, &ultimos, &mut elige);
                assert!(!ultimos.contains(&cual), "{cual:?} otra vez");
                ultimos.push(cual);
                if ultimos.len() > 5 {
                    ultimos.remove(0);
                }
                *veces.entry(cual).or_default() += 1;
            }
        }
        assert_eq!(veces.len(), Animo::TODOS.len(), "{veces:?}");
        for (cual, van) in veces {
            assert!((30..=720).contains(&van), "{cual:?}: {van} de 6.000");
        }
    }

    #[test]
    fn va_con_lo_que_pasa() {
        let mut elige = azar();
        let mut salen = |s: Situacion| -> Vec<Animo> {
            (0..400)
                .map(|_| Animo::elegir(&s, &[], &mut elige))
                .collect()
        };
        let de_dia = Situacion {
            hora: 12,
            ..Situacion::default()
        };
        let hay = salen(de_dia);
        for nunca in [
            Animo::ConSueno,
            Animo::Madrugada,
            Animo::ConFrio,
            Animo::Preocupada,
            Animo::Impaciente,
        ] {
            assert!(!hay.contains(&nunca), "{nunca:?} sin motivo");
        }
        let falla = salen(Situacion { mal: 2, ..de_dia });
        assert!(falla.contains(&Animo::Preocupada));
        assert!(!falla.contains(&Animo::Contenta) && !falla.contains(&Animo::Traviesa));
        let callada = salen(Situacion {
            callada: true,
            bien: 3,
            ..de_dia
        });
        assert!(!callada.contains(&Animo::Contenta) && !callada.contains(&Animo::Traviesa));
    }

    /// Mientras dura no se queda congelada, y ninguna postura se sale de lo que sabe dibujarse.
    #[test]
    fn todos_se_mueven_y_caben() {
        for a in Animo::TODOS.into_iter().chain(Animo::DE_LA_CHARLA) {
            let posturas = (0..240).map(|i| a.postura(i as f32 / 30.0));
            let mut vistas = std::collections::HashSet::new();
            for (p, c) in posturas {
                assert!((0.0..=1.2).contains(&p.parpado), "{a:?}: {}", p.parpado);
                assert!(c.peso.abs() <= 1.1 && c.encoge.abs() <= 2.3, "{a:?}: {c:?}");
                vistas.insert(
                    p.piezas()
                        .map(|v| (v * 100.0) as i32)
                        .into_iter()
                        .chain([(c.peso * 100.0) as i32])
                        .collect::<Vec<_>>(),
                );
            }
            // Dos se quedan quietas a propósito: les basta con respirar.
            assert!(
                vistas.len() > 3 || matches!(a, Animo::ConFrio | Animo::Acompana),
                "{a:?}: {}",
                vistas.len()
            );
        }
    }
}
