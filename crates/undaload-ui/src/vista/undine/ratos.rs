//! Lo que hace cuando nadie le pide nada: ratos cortos, cada uno con su principio y su final. Todos caben en una mirada, y
//! ninguno pide atención.

use super::adornos::Adorno;
use super::emocion::{Aire, Emocion};
use super::figura::{Ojos, Pose};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rato {
    Bosteza,
    Pompas,
    Pesca,
    Barquito,
    CuentaEstrellas,
    Malabares,
    Cucu,
    Estornuda,
    Tararea,
    SePeina,
    Merienda,
    Visita,
    Corazon,
    Baila,
    Lee,
    Mariposa,
    Flota,
    Taza,
    Dinosaurio,
    Curiosea,
    Investiga,
    Despega,
    Aborda,
    Dirige,
    Guitarrea,
    Cocina,
    Pinta,
    Conjura,
    Repasa,
    Robotea,
    Chaparron,
    Medita,
    Entrena,
    Canturrea,
    Vigila,
    Explora,
}

/// Lo que hay alrededor: con música se canta, y mientras algo baja se vigila.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ambiente {
    pub suena: bool,
    pub baja: bool,
}

/// Lo que pasa al empezar un paso, además de cambiar de postura.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hace {
    Nada,
    Salpica,
    Gira,
    /// Se mete en el mar mientras dure el paso.
    Hunde,
}

#[derive(Clone, Copy, Debug)]
pub struct Paso {
    pub aire: Aire,
    pub dura: f32,
    pub hace: Hace,
    pub dice: &'static str,
}

fn paso(pose: Pose, adorno: Adorno, dura: f32) -> Paso {
    Paso {
        aire: Aire {
            pose,
            ojos: Ojos::Suyos,
            adorno,
            bota: 0.0,
            tiembla: 0.0,
        },
        dura,
        hace: Hace::Nada,
        dice: "",
    }
}

impl Paso {
    fn ojos(mut self, ojos: Ojos) -> Self {
        self.aire.ojos = ojos;
        self
    }

    fn mueve(mut self, bota: f32, tiembla: f32) -> Self {
        (self.aire.bota, self.aire.tiembla) = (bota, tiembla);
        self
    }

    fn hace(mut self, hace: Hace) -> Self {
        self.hace = hace;
        self
    }

    fn dice(mut self, dice: &'static str) -> Self {
        self.dice = dice;
        self
    }
}

/// Uno de los tres momentos de una emoción, tal como se siente.
fn de(e: Emocion, momento: usize, dura: f32) -> Paso {
    let aire = e.aire();
    let pose = match momento {
        0 => aire.pose,
        otro => e.otros()[(otro - 1) % 2],
    };
    Paso {
        aire: Aire { pose, ..aire },
        dura,
        hace: Hace::Nada,
        dice: "",
    }
}

/// Los tres, seguidos.
fn entera(e: Emocion, dura: f32) -> Vec<Paso> {
    (0..3).map(|i| de(e, i, dura)).collect()
}

/// Y diciendo algo en el segundo.
fn diciendo(e: Emocion, dura: f32, dice: &'static str) -> Vec<Paso> {
    let mut pasos = entera(e, dura);
    pasos[1].dice = dice;
    pasos
}

impl Rato {
    pub const TODOS: [Self; 36] = [
        Self::Bosteza,
        Self::Pompas,
        Self::Pesca,
        Self::Barquito,
        Self::CuentaEstrellas,
        Self::Malabares,
        Self::Cucu,
        Self::Estornuda,
        Self::Tararea,
        Self::SePeina,
        Self::Merienda,
        Self::Visita,
        Self::Corazon,
        Self::Baila,
        Self::Lee,
        Self::Mariposa,
        Self::Flota,
        Self::Taza,
        Self::Dinosaurio,
        Self::Curiosea,
        Self::Investiga,
        Self::Despega,
        Self::Aborda,
        Self::Dirige,
        Self::Guitarrea,
        Self::Cocina,
        Self::Pinta,
        Self::Conjura,
        Self::Repasa,
        Self::Robotea,
        Self::Chaparron,
        Self::Medita,
        Self::Entrena,
        Self::Canturrea,
        Self::Vigila,
        Self::Explora,
    ];

    /// ¿Pega a esta hora y con lo que hay alrededor? Por la mañana no se bosteza, y las estrellas se cuentan de noche.
    pub fn pega(self, hora: u32, a: Ambiente) -> bool {
        // Con música puesta no hay quien se siente a leer.
        if a.suena
            && matches!(
                self,
                Self::Bosteza | Self::Lee | Self::Repasa | Self::Medita
            )
        {
            return false;
        }
        match self {
            Self::Dirige | Self::Guitarrea | Self::Canturrea => a.suena,
            Self::Vigila => a.baja,
            Self::Despega => !(8..20).contains(&hora),
            Self::Cocina => (12..15).contains(&hora) || (19..22).contains(&hora),
            Self::Pinta | Self::Entrena => (8..21).contains(&hora),
            Self::Medita => !(9..19).contains(&hora),
            Self::Bosteza => !(9..21).contains(&hora),
            Self::CuentaEstrellas => !(7..21).contains(&hora),
            Self::Merienda => (11..21).contains(&hora),
            Self::Mariposa | Self::Barquito => (7..21).contains(&hora),
            Self::Taza => !(12..17).contains(&hora),
            _ => true,
        }
    }

    pub fn pasos(self) -> Vec<Paso> {
        let q = Pose {
            gota: 0.0,
            ..Pose::QUIETA
        };
        match self {
            Self::Bosteza => vec![
                paso(
                    Pose {
                        cabeza: 0.06,
                        parpado: 0.6,
                        cejas: 0.2,
                        sonrie: 0.2,
                        ..q
                    },
                    Adorno::Nada,
                    1.0,
                ),
                paso(
                    Pose {
                        cabeza: -0.08,
                        parpado: 0.0,
                        cejas: 0.9,
                        sonrie: 0.0,
                        abre: 1.35,
                        izquierdo: [-0.52, 0.52, -0.64, -0.02],
                        derecho: [0.42, 0.62, 0.12, 0.34],
                        ..q
                    },
                    Adorno::Nada,
                    1.6,
                )
                .dice(t!("Aaaah…")),
                paso(
                    Pose {
                        cabeza: 0.10,
                        parpado: 0.55,
                        sonrie: 0.4,
                        izquierdo: [-0.40, 0.62, -0.20, 0.13],
                        ..q
                    },
                    Adorno::Nada,
                    1.3,
                ),
            ],
            Self::Pompas => vec![
                paso(
                    Pose {
                        cabeza: 0.04,
                        vuelve: 0.4,
                        mira: [0.8, 0.3],
                        abre: 0.5,
                        sonrie: 0.0,
                        derecho: [0.44, 0.70, 0.40, 0.46],
                        ..q
                    },
                    Adorno::Pompas,
                    2.6,
                ),
                paso(
                    Pose {
                        cabeza: -0.03,
                        vuelve: 0.5,
                        mira: [0.8, -0.8],
                        sonrie: 0.9,
                        cejas: 0.9,
                        derecho: [0.48, 0.70, 0.58, 0.50],
                        ..q
                    },
                    Adorno::Pompas,
                    3.0,
                ),
                paso(
                    Pose {
                        cabeza: 0.08,
                        vuelve: 0.6,
                        mira: [0.9, -0.5],
                        sonrie: 1.0,
                        abre: 0.8,
                        izquierdo: [-0.50, 0.60, -0.68, 0.34],
                        derecho: [0.50, 0.66, 0.66, 0.40],
                        ..q
                    },
                    Adorno::Pompas,
                    2.2,
                ),
            ],
            Self::Pesca => vec![
                paso(
                    Pose {
                        cabeza: 0.05,
                        vuelve: 0.6,
                        mira: [0.9, 0.7],
                        sonrie: 0.4,
                        izquierdo: [-0.30, 0.76, 0.30, 0.78],
                        derecho: [0.46, 0.72, 0.56, 0.66],
                        ..q
                    },
                    Adorno::Cana,
                    5.0,
                ),
                paso(
                    Pose {
                        cabeza: -0.05,
                        vuelve: 0.7,
                        mira: [1.0, 0.8],
                        cejas: 1.0,
                        sonrie: 0.2,
                        abre: 0.8,
                        izquierdo: [-0.30, 0.70, 0.30, 0.68],
                        derecho: [0.48, 0.64, 0.58, 0.52],
                        ..q
                    },
                    Adorno::Cana,
                    1.0,
                )
                .dice(t!("¡Pica, pica!")),
                paso(
                    Pose {
                        cabeza: -0.04,
                        sonrie: 1.0,
                        abre: 1.0,
                        cejas: 1.0,
                        izquierdo: [-0.52, 0.60, -0.70, 0.18],
                        derecho: [0.52, 0.60, 0.70, 0.18],
                        ..q
                    },
                    Adorno::Pez,
                    2.8,
                )
                .mueve(0.5, 0.0)
                .hace(Hace::Salpica),
            ],
            Self::Barquito => vec![
                paso(
                    Pose {
                        cabeza: 0.10,
                        vuelve: -0.6,
                        mira: [-0.9, 0.9],
                        sonrie: 0.7,
                        cejas: 0.7,
                        ..q
                    },
                    Adorno::Barquito,
                    3.0,
                ),
                paso(
                    Pose {
                        cabeza: 0.12,
                        mira: [0.0, 1.0],
                        sonrie: 0.1,
                        abre: 0.6,
                        izquierdo: [-0.36, 0.70, -0.14, 0.62],
                        derecho: [0.36, 0.70, 0.14, 0.62],
                        ..q
                    },
                    Adorno::Barquito,
                    2.6,
                )
                .dice(t!("Fuuuu…")),
                paso(
                    Pose {
                        cabeza: 0.04,
                        vuelve: 0.6,
                        mira: [0.9, 0.8],
                        sonrie: 0.95,
                        derecho: [0.54, 0.56, 0.72, 0.14],
                        ..q
                    },
                    Adorno::Barquito,
                    3.2,
                ),
            ],
            Self::CuentaEstrellas => vec![
                paso(
                    Pose {
                        cabeza: -0.10,
                        vuelve: 0.3,
                        mira: [0.6, -1.0],
                        sonrie: 0.6,
                        derecho: [0.52, 0.56, 0.62, 0.00],
                        ..q
                    },
                    Adorno::Estrellas,
                    2.0,
                )
                .dice(t!("Una, dos, tres…")),
                paso(
                    Pose {
                        cabeza: -0.06,
                        vuelve: -0.5,
                        mira: [-0.8, -1.0],
                        sonrie: 0.6,
                        abre: 0.4,
                        izquierdo: [-0.52, 0.56, -0.62, 0.00],
                        ..q
                    },
                    Adorno::Estrellas,
                    2.2,
                ),
                paso(
                    Pose {
                        cabeza: 0.09,
                        mira: [0.0, 0.0],
                        sonrie: -0.1,
                        cejas: 0.9,
                        derecho: [0.40, 0.78, 0.22, 0.46],
                        ..q
                    },
                    Adorno::Estrellas,
                    2.0,
                )
                .dice(t!("…me he perdido")),
            ],
            Self::Malabares => vec![
                paso(
                    Pose {
                        cabeza: -0.03,
                        mira: [0.0, -1.0],
                        cejas: 0.6,
                        sonrie: 0.6,
                        izquierdo: [-0.46, 0.66, -0.52, 0.52],
                        derecho: [0.46, 0.66, 0.52, 0.52],
                        ..q
                    },
                    Adorno::Malabares,
                    2.4,
                ),
                paso(
                    Pose {
                        cabeza: 0.05,
                        vuelve: 0.3,
                        mira: [0.5, -1.0],
                        sonrie: 1.0,
                        abre: 0.7,
                        izquierdo: [-0.46, 0.70, -0.52, 0.60],
                        derecho: [0.46, 0.62, 0.52, 0.46],
                        ..q
                    },
                    Adorno::Malabares,
                    2.4,
                ),
                paso(
                    Pose {
                        cabeza: -0.05,
                        vuelve: -0.3,
                        mira: [-0.5, -1.0],
                        sonrie: 0.8,
                        cejas: 1.0,
                        izquierdo: [-0.46, 0.62, -0.52, 0.46],
                        derecho: [0.46, 0.70, 0.52, 0.60],
                        ..q
                    },
                    Adorno::Malabares,
                    2.4,
                ),
                paso(
                    Pose {
                        cabeza: 0.10,
                        parpado: 0.0,
                        sonrie: 0.95,
                        izquierdo: [-0.40, 0.62, -0.20, 0.13],
                        derecho: [0.44, 0.70, 0.58, 0.74],
                        ..q
                    },
                    Adorno::Nada,
                    1.4,
                )
                .hace(Hace::Salpica)
                .dice(t!("¡Ups!")),
            ],
            Self::Cucu => vec![
                paso(
                    Pose {
                        cabeza: 0.05,
                        vuelve: 0.2,
                        mira: [0.3, 0.5],
                        sonrie: 0.8,
                        izquierdo: [-0.38, 0.62, -0.18, 0.12],
                        derecho: [0.38, 0.62, 0.18, 0.12],
                        parpado: 0.0,
                        ..q
                    },
                    Adorno::Nada,
                    1.2,
                ),
                paso(q, Adorno::Nada, 2.2).hace(Hace::Hunde),
                paso(
                    Pose {
                        cabeza: -0.05,
                        sonrie: 1.0,
                        abre: 1.1,
                        cejas: 1.0,
                        izquierdo: [-0.52, 0.58, -0.66, 0.10],
                        derecho: [0.52, 0.58, 0.66, 0.10],
                        ..q
                    },
                    Adorno::Nada,
                    2.0,
                )
                .mueve(0.6, 0.0)
                .hace(Hace::Salpica)
                .dice(t!("¡Cucú!")),
            ],
            Self::Estornuda => vec![
                paso(
                    Pose {
                        cabeza: -0.10,
                        parpado: 0.35,
                        cejas: 0.8,
                        sonrie: -0.2,
                        abre: 0.8,
                        izquierdo: [-0.38, 0.66, -0.14, 0.46],
                        ..q
                    },
                    Adorno::Nada,
                    1.1,
                )
                .mueve(0.0, 0.5)
                .dice("A… a…"),
                paso(
                    Pose {
                        cabeza: 0.18,
                        cejas: -0.6,
                        sonrie: -0.4,
                        abre: 1.0,
                        izquierdo: [-0.36, 0.62, -0.10, 0.34],
                        derecho: [0.36, 0.62, 0.10, 0.34],
                        ..q
                    },
                    Adorno::Nada,
                    0.8,
                )
                .ojos(Ojos::Apretados)
                .hace(Hace::Salpica)
                .dice(t!("¡Achís!")),
                paso(
                    Pose {
                        cabeza: 0.06,
                        vuelve: -0.3,
                        mira: [-0.4, 0.4],
                        cejas: 0.8,
                        sonrie: 0.4,
                        izquierdo: [-0.36, 0.64, -0.08, 0.36],
                        ..q
                    },
                    Adorno::Nada,
                    1.6,
                ),
            ],
            Self::Tararea => vec![
                paso(
                    Pose {
                        cabeza: 0.09,
                        parpado: 0.0,
                        sonrie: 0.7,
                        abre: 0.3,
                        ..q
                    },
                    Adorno::Notas,
                    1.2,
                )
                .mueve(0.25, 0.0),
                paso(
                    Pose {
                        cabeza: -0.09,
                        parpado: 0.0,
                        sonrie: 0.8,
                        izquierdo: [-0.44, 0.66, -0.60, 0.58],
                        ..q
                    },
                    Adorno::Notas,
                    1.2,
                )
                .mueve(0.25, 0.0),
                paso(
                    Pose {
                        cabeza: 0.09,
                        parpado: 0.0,
                        sonrie: 0.7,
                        abre: 0.5,
                        derecho: [0.46, 0.60, 0.60, 0.30],
                        ..q
                    },
                    Adorno::Notas,
                    1.2,
                )
                .mueve(0.25, 0.0),
                paso(
                    Pose {
                        cabeza: -0.07,
                        sonrie: 0.95,
                        ..q
                    },
                    Adorno::Notas,
                    1.2,
                )
                .mueve(0.25, 0.0),
            ],
            Self::SePeina => vec![
                paso(
                    Pose {
                        cabeza: 0.10,
                        vuelve: -0.4,
                        mira: [-0.6, -0.4],
                        parpado: 0.8,
                        sonrie: 0.6,
                        derecho: [0.52, 0.52, 0.46, -0.30],
                        ..q
                    },
                    Adorno::Peine,
                    1.5,
                ),
                paso(
                    Pose {
                        cabeza: 0.12,
                        vuelve: -0.4,
                        parpado: 0.0,
                        sonrie: 0.7,
                        derecho: [0.56, 0.58, 0.58, 0.16],
                        ..q
                    },
                    Adorno::Peine,
                    1.2,
                ),
                paso(
                    Pose {
                        cabeza: 0.10,
                        vuelve: -0.4,
                        mira: [-0.6, -0.4],
                        parpado: 0.8,
                        sonrie: 0.6,
                        derecho: [0.52, 0.52, 0.46, -0.30],
                        ..q
                    },
                    Adorno::Peine,
                    1.3,
                ),
                paso(
                    Pose {
                        cabeza: -0.07,
                        sonrie: 0.95,
                        cejas: 0.8,
                        izquierdo: [-0.50, 0.58, -0.56, 0.10],
                        ..q
                    },
                    Adorno::Nada,
                    1.6,
                )
                .ojos(Ojos::Guiño),
            ],
            Self::Merienda => vec![
                paso(
                    Pose {
                        cabeza: 0.05,
                        vuelve: 0.4,
                        mira: [0.8, 0.2],
                        sonrie: 0.8,
                        cejas: 0.9,
                        derecho: [0.46, 0.70, 0.54, 0.50],
                        ..q
                    },
                    Adorno::Helado,
                    1.6,
                ),
                paso(
                    Pose {
                        cabeza: 0.09,
                        vuelve: 0.5,
                        parpado: 0.0,
                        sonrie: 0.3,
                        abre: 0.7,
                        derecho: [0.42, 0.68, 0.28, 0.52],
                        ..q
                    },
                    Adorno::Helado,
                    1.0,
                ),
                paso(
                    Pose {
                        cabeza: -0.05,
                        cejas: 1.0,
                        sonrie: 0.9,
                        izquierdo: [-0.40, 0.62, -0.24, 0.22],
                        derecho: [0.46, 0.70, 0.56, 0.52],
                        ..q
                    },
                    Adorno::Helado,
                    2.2,
                )
                .ojos(Ojos::Estrellas)
                .dice(t!("Mmm…")),
                paso(
                    Pose {
                        cabeza: 0.13,
                        cejas: -0.8,
                        sonrie: -0.5,
                        izquierdo: [-0.40, 0.58, -0.26, -0.16],
                        derecho: [0.46, 0.70, 0.56, 0.54],
                        ..q
                    },
                    Adorno::Helado,
                    1.6,
                )
                .ojos(Ojos::Apretados)
                .mueve(0.0, 0.7)
                .dice(t!("¡Qué frío!")),
            ],
            Self::Visita => vec![
                paso(
                    Pose {
                        cabeza: 0.05,
                        vuelve: 0.7,
                        mira: [1.0, 0.8],
                        cejas: 1.0,
                        sonrie: 0.2,
                        abre: 0.7,
                        ..q
                    },
                    Adorno::Gatito,
                    1.4,
                ),
                paso(
                    Pose {
                        cabeza: 0.12,
                        vuelve: 0.7,
                        mira: [1.0, 0.9],
                        sonrie: 0.95,
                        derecho: [0.46, 0.70, 0.66, 0.66],
                        ..q
                    },
                    Adorno::Gatito,
                    2.0,
                ),
                paso(
                    Pose {
                        cabeza: 0.13,
                        vuelve: 0.6,
                        parpado: 0.0,
                        sonrie: 0.95,
                        derecho: [0.46, 0.70, 0.74, 0.62],
                        ..q
                    },
                    Adorno::Gatito,
                    2.6,
                )
                .dice(t!("Prrr…")),
                paso(
                    Pose {
                        cabeza: 0.04,
                        vuelve: 0.4,
                        mira: [0.8, 0.6],
                        sonrie: 0.8,
                        derecho: [0.54, 0.56, 0.70, 0.20],
                        ..q
                    },
                    Adorno::Gatito,
                    1.6,
                ),
            ],
            Self::Corazon => vec![
                paso(
                    Pose {
                        cabeza: 0.04,
                        vuelve: 0.6,
                        mira: [0.9, -0.4],
                        parpado: 0.85,
                        sonrie: 0.6,
                        derecho: [0.54, 0.60, 0.70, 0.08],
                        ..q
                    },
                    Adorno::Dibuja,
                    4.8,
                ),
                paso(
                    Pose {
                        cabeza: 0.10,
                        parpado: 0.0,
                        sonrie: 0.95,
                        izquierdo: [-0.38, 0.66, -0.08, 0.58],
                        derecho: [0.38, 0.66, 0.08, 0.60],
                        ..q
                    },
                    Adorno::Corazones,
                    2.4,
                ),
            ],
            Self::Baila => vec![
                paso(
                    Pose {
                        cabeza: 0.09,
                        parpado: 0.0,
                        sonrie: 0.9,
                        izquierdo: [-0.50, 0.66, -0.70, 0.60],
                        derecho: [0.50, 0.54, 0.60, 0.04],
                        ..q
                    },
                    Adorno::Notas,
                    0.8,
                )
                .mueve(0.5, 0.0),
                paso(
                    Pose {
                        cabeza: -0.09,
                        parpado: 0.0,
                        sonrie: 0.9,
                        izquierdo: [-0.50, 0.54, -0.60, 0.04],
                        derecho: [0.50, 0.66, 0.70, 0.60],
                        ..q
                    },
                    Adorno::Notas,
                    0.8,
                )
                .mueve(0.5, 0.0),
                paso(
                    Pose {
                        cabeza: 0.0,
                        sonrie: 1.0,
                        abre: 0.8,
                        izquierdo: [-0.50, 0.50, -0.40, -0.10],
                        derecho: [0.50, 0.50, 0.40, -0.10],
                        ..q
                    },
                    Adorno::Notas,
                    1.1,
                )
                .mueve(0.3, 0.0)
                .hace(Hace::Gira),
                paso(
                    Pose {
                        cabeza: 0.09,
                        parpado: 0.0,
                        sonrie: 0.9,
                        izquierdo: [-0.50, 0.66, -0.70, 0.60],
                        derecho: [0.50, 0.54, 0.60, 0.04],
                        ..q
                    },
                    Adorno::Notas,
                    0.8,
                )
                .mueve(0.5, 0.0),
                paso(
                    Pose {
                        cabeza: 0.12,
                        parpado: 0.0,
                        sonrie: 0.95,
                        izquierdo: [-0.42, 0.72, -0.64, 0.82],
                        derecho: [0.34, 0.68, 0.02, 0.66],
                        ..q
                    },
                    Adorno::Nada,
                    1.5,
                ),
            ],
            Self::Lee => vec![
                paso(
                    Pose {
                        cabeza: 0.06,
                        mira: [-0.6, 0.9],
                        parpado: 0.8,
                        sonrie: 0.4,
                        izquierdo: [-0.44, 0.68, -0.35, 0.86],
                        derecho: [0.44, 0.68, 0.35, 0.86],
                        ..q
                    },
                    Adorno::Libro,
                    3.2,
                ),
                paso(
                    Pose {
                        cabeza: 0.03,
                        mira: [0.6, 0.9],
                        parpado: 0.8,
                        sonrie: 0.5,
                        izquierdo: [-0.44, 0.68, -0.35, 0.86],
                        derecho: [0.44, 0.68, 0.35, 0.86],
                        ..q
                    },
                    Adorno::Libro,
                    3.0,
                ),
                paso(
                    Pose {
                        cabeza: -0.04,
                        mira: [0.0, 0.7],
                        cejas: 1.0,
                        sonrie: 0.2,
                        abre: 0.9,
                        izquierdo: [-0.40, 0.62, -0.24, 0.22],
                        derecho: [0.44, 0.68, 0.35, 0.86],
                        ..q
                    },
                    Adorno::Libro,
                    1.8,
                )
                .dice(t!("¡No puede ser!")),
            ],
            Self::Mariposa => vec![
                paso(
                    Pose {
                        cabeza: -0.05,
                        vuelve: 0.5,
                        mira: [0.8, -0.8],
                        cejas: 0.9,
                        sonrie: 0.6,
                        ..q
                    },
                    Adorno::Mariposas,
                    2.6,
                ),
                paso(
                    Pose {
                        cabeza: 0.08,
                        vuelve: 0.6,
                        mira: [0.9, -0.3],
                        cejas: 0.9,
                        sonrie: 0.9,
                        derecho: [0.50, 0.62, 0.70, 0.24],
                        ..q
                    },
                    Adorno::Mariposas,
                    3.0,
                ),
                paso(
                    Pose {
                        cabeza: 0.05,
                        vuelve: -0.6,
                        mira: [-0.9, -0.6],
                        sonrie: 0.9,
                        abre: 0.4,
                        izquierdo: [-0.50, 0.60, -0.70, 0.26],
                        ..q
                    },
                    Adorno::Mariposas,
                    2.6,
                ),
            ],
            Self::Flota => vec![
                paso(
                    Pose {
                        parpado: 0.0,
                        cabeza: 0.0,
                        sonrie: 0.5,
                        izquierdo: [-0.48, 0.74, -0.70, 0.80],
                        derecho: [0.48, 0.74, 0.70, 0.80],
                        ..q
                    },
                    Adorno::Loto,
                    5.5,
                )
                .dice(t!("Ommm…")),
                paso(
                    Pose {
                        cabeza: 0.05,
                        parpado: 0.5,
                        mira: [0.5, 0.0],
                        sonrie: 0.6,
                        izquierdo: [-0.48, 0.74, -0.70, 0.80],
                        derecho: [0.48, 0.74, 0.70, 0.80],
                        ..q
                    },
                    Adorno::Loto,
                    1.2,
                ),
                paso(
                    Pose {
                        parpado: 0.0,
                        sonrie: 0.6,
                        izquierdo: [-0.46, 0.68, -0.14, 0.62],
                        derecho: [0.46, 0.68, 0.14, 0.62],
                        ..q
                    },
                    Adorno::Loto,
                    3.5,
                ),
            ],
            Self::Taza => vec![
                paso(
                    Pose {
                        cabeza: 0.04,
                        mira: [0.0, 0.8],
                        sonrie: 0.6,
                        izquierdo: [-0.40, 0.66, -0.19, 0.78],
                        derecho: [0.40, 0.66, 0.19, 0.78],
                        ..q
                    },
                    Adorno::Taza,
                    2.6,
                ),
                paso(
                    Pose {
                        cabeza: 0.10,
                        parpado: 0.0,
                        abre: 0.35,
                        sonrie: 0.1,
                        izquierdo: [-0.40, 0.62, -0.19, 0.68],
                        derecho: [0.40, 0.62, 0.19, 0.68],
                        ..q
                    },
                    Adorno::Taza,
                    1.6,
                )
                .dice(t!("Fffu…")),
                paso(
                    Pose {
                        cabeza: -0.03,
                        parpado: 0.0,
                        sonrie: 0.95,
                        izquierdo: [-0.40, 0.66, -0.19, 0.76],
                        derecho: [0.40, 0.66, 0.19, 0.76],
                        ..q
                    },
                    Adorno::Taza,
                    3.0,
                ),
            ],
            Self::Dinosaurio => vec![
                paso(
                    Pose {
                        cabeza: 0.05,
                        vuelve: -0.4,
                        mira: [-0.7, 0.2],
                        sonrie: 0.8,
                        izquierdo: [-0.46, 0.62, -0.42, 0.48],
                        derecho: [0.46, 0.62, 0.42, 0.48],
                        ..q
                    },
                    Adorno::Capucha,
                    1.4,
                ),
                paso(
                    Pose {
                        cejas: -1.0,
                        sonrie: 0.8,
                        abre: 1.3,
                        cabeza: -0.05,
                        izquierdo: [-0.46, 0.56, -0.50, 0.22],
                        derecho: [0.46, 0.56, 0.50, 0.22],
                        ..q
                    },
                    Adorno::Capucha,
                    1.6,
                )
                .mueve(0.0, 0.5)
                .dice(t!("¡Rawr!")),
                paso(
                    Pose {
                        cabeza: 0.10,
                        parpado: 0.0,
                        sonrie: 0.95,
                        izquierdo: [-0.40, 0.62, -0.18, 0.18],
                        derecho: [0.46, 0.62, 0.42, 0.48],
                        ..q
                    },
                    Adorno::Capucha,
                    1.8,
                ),
            ],
            Self::Curiosea => vec![
                paso(
                    Pose {
                        cabeza: 0.16,
                        vuelve: 0.8,
                        mira: [1.0, 0.3],
                        cejas: 0.9,
                        sonrie: 0.3,
                        ..q
                    },
                    Adorno::Interroga,
                    1.8,
                ),
                paso(
                    Pose {
                        cabeza: -0.15,
                        vuelve: -0.8,
                        mira: [-1.0, 0.3],
                        cejas: 0.9,
                        sonrie: 0.3,
                        ..q
                    },
                    Adorno::Interroga,
                    1.8,
                ),
                paso(
                    Pose {
                        cabeza: 0.03,
                        sonrie: 0.8,
                        cejas: 0.7,
                        izquierdo: [-0.42, 0.68, -0.56, 0.80],
                        ..q
                    },
                    Adorno::Nada,
                    1.4,
                ),
            ],
            Self::Investiga => vec![
                de(Emocion::Misterio, 0, 2.2),
                de(Emocion::Misterio, 1, 2.0).dice(t!("Aquí hay gota encerrada")),
                de(Emocion::Sorpresa, 0, 1.6).hace(Hace::Salpica),
            ],
            Self::Despega => vec![
                de(Emocion::Espacio, 0, 2.0).dice(t!("Tres, dos, uno…")),
                de(Emocion::Espacio, 1, 2.4),
                de(Emocion::Espacio, 2, 2.4),
            ],
            Self::Aborda => vec![
                de(Emocion::Pirata, 0, 2.0),
                de(Emocion::Pirata, 1, 2.2).dice(t!("¡Tesoro a la vista!")),
                de(Emocion::Pirata, 2, 2.0).hace(Hace::Salpica),
            ],
            Self::Dirige => entera(Emocion::Orquesta, 2.8),
            Self::Guitarrea => vec![
                de(Emocion::Rock, 0, 2.0),
                de(Emocion::Rock, 1, 2.0),
                de(Emocion::Rock, 2, 2.0).hace(Hace::Gira),
            ],
            Self::Cocina => diciendo(Emocion::Cocina, 2.6, t!("Le falta una pizca de sal")),
            Self::Pinta => diciendo(Emocion::Arte, 2.8, t!("No te muevas, que te saco bien")),
            Self::Conjura => vec![
                de(Emocion::Magia, 0, 2.2).dice(t!("Abracadabra, gota de cabra")),
                de(Emocion::Magia, 1, 2.0).hace(Hace::Salpica),
                de(Emocion::Asombro, 0, 1.8),
            ],
            Self::Repasa => entera(Emocion::Estudio, 3.0),
            Self::Robotea => diciendo(Emocion::Robot, 2.2, t!("Bip. Bop. Glup")),
            Self::Chaparron => entera(Emocion::Lluvia, 2.6),
            Self::Medita => entera(Emocion::Calma, 3.4),
            Self::Entrena => diciendo(Emocion::Deporte, 2.2, t!("Uno, dos… uno, dos…")),
            Self::Canturrea => entera(Emocion::Canto, 2.6),
            Self::Vigila => diciendo(Emocion::Guardia, 2.4, t!("Todo baja en orden")),
            Self::Explora => vec![
                de(Emocion::Viaje, 0, 2.4),
                de(Emocion::Viaje, 1, 2.2).dice(t!("Por aquí no he nadado yo")),
                de(Emocion::Curiosa, 0, 1.8),
            ],
        }
    }
}
