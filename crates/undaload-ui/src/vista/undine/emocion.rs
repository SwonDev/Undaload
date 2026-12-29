//! Cómo se pone Undine según lo que se le pida: cada emoción es una pose, unos ojos, algo que lleva y su manera de moverse.

use super::adornos::Adorno;
use super::figura::{Ojos, Pose};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Emocion {
    Miedo,
    Risa,
    Lista,
    Amor,
    Accion,
    Espacio,
    Musica,
    Juego,
    Lectura,
    Magia,
    Misterio,
    Cocina,
    Mar,
    Drama,
    Infancia,
    Asombro,
    Deporte,
    Cine,
    Navidad,
    Arte,
    Oeste,
    Rubor,
    Contenta,
    Mareo,
    Pirata,
    Realeza,
    Heroina,
    Anime,
    Robot,
    Ciencia,
    Naturaleza,
    Animales,
    Dinosaurio,
    Viaje,
    Verano,
    Lluvia,
    Fiesta,
    Brujas,
    Motor,
    Rock,
    Orquesta,
    Canto,
    Baile,
    Estudio,
    Obra,
    Guardia,
    Calma,
    Poesia,
    Frio,
    Dragones,
    Historia,
    Saludo,
    Gracias,
    Animo,
    Orgullo,
    Sorpresa,
    Curiosa,
    Enfado,
    Aburrida,
    Complice,
    Atenta,
    Atrapa,
    Escapa,
    Trasnocha,
    Golpe,
    Estreno,
    Tarta,
    SinCable,
    Barre,
    Sol,
    Noche,
    Oidos,
    Pergamino,
    Espera,
    Doble,
    Maletas,
}

/// Cuánto se le nota: algo pequeño no se celebra como lo que llevaba cinco días.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fuerza {
    Apenas,
    #[default]
    Normal,
    Mucho,
}

/// Lo que la hace distinta.
#[derive(Clone, Copy, Debug)]
pub struct Aire {
    pub pose: Pose,
    pub ojos: Ojos,
    pub adorno: Adorno,
    pub bota: f32,
    pub tiembla: f32,
}

impl Aire {
    /// La misma cara, con menos o con más ganas. Lo que lleva puesto no cambia: es lo que la hace distinta.
    pub fn con_fuerza(self, fuerza: Fuerza) -> Self {
        match fuerza {
            Fuerza::Normal => self,
            Fuerza::Apenas => {
                let quieta = Pose {
                    gota: 0.0,
                    ..Pose::QUIETA
                };
                let (de, a) = (quieta.piezas(), self.pose.piezas());
                let a_medias = std::array::from_fn(|i| de[i] + 0.62 * (a[i] - de[i]));
                Self {
                    pose: Pose::de(a_medias),
                    bota: 0.3 * self.bota,
                    tiembla: 0.6 * self.tiembla,
                    ..self
                }
            }
            Fuerza::Mucho => Self {
                pose: Pose {
                    cabeza: 1.25 * self.pose.cabeza,
                    cejas: (1.25 * self.pose.cejas).clamp(-1.0, 1.0),
                    sonrie: (1.2 * self.pose.sonrie).clamp(-1.0, 1.0),
                    abre: (self.pose.abre + 0.25).min(1.0),
                    ..self.pose
                },
                bota: (self.bota + 0.45).min(1.0),
                ..self
            },
        }
    }
}

impl Emocion {
    pub const TODAS: [Self; 76] = [
        Self::Miedo,
        Self::Risa,
        Self::Lista,
        Self::Amor,
        Self::Accion,
        Self::Espacio,
        Self::Musica,
        Self::Juego,
        Self::Lectura,
        Self::Magia,
        Self::Misterio,
        Self::Cocina,
        Self::Mar,
        Self::Drama,
        Self::Infancia,
        Self::Asombro,
        Self::Deporte,
        Self::Cine,
        Self::Navidad,
        Self::Arte,
        Self::Oeste,
        Self::Rubor,
        Self::Contenta,
        Self::Mareo,
        Self::Pirata,
        Self::Realeza,
        Self::Heroina,
        Self::Anime,
        Self::Robot,
        Self::Ciencia,
        Self::Naturaleza,
        Self::Animales,
        Self::Dinosaurio,
        Self::Viaje,
        Self::Verano,
        Self::Lluvia,
        Self::Fiesta,
        Self::Brujas,
        Self::Motor,
        Self::Rock,
        Self::Orquesta,
        Self::Canto,
        Self::Baile,
        Self::Estudio,
        Self::Obra,
        Self::Guardia,
        Self::Calma,
        Self::Poesia,
        Self::Frio,
        Self::Dragones,
        Self::Historia,
        Self::Saludo,
        Self::Gracias,
        Self::Animo,
        Self::Orgullo,
        Self::Sorpresa,
        Self::Curiosa,
        Self::Enfado,
        Self::Aburrida,
        Self::Complice,
        Self::Atenta,
        Self::Atrapa,
        Self::Escapa,
        Self::Trasnocha,
        Self::Golpe,
        Self::Estreno,
        Self::Tarta,
        Self::SinCable,
        Self::Barre,
        Self::Sol,
        Self::Noche,
        Self::Oidos,
        Self::Pergamino,
        Self::Espera,
        Self::Doble,
        Self::Maletas,
    ];

    /// La pone algo que pasa en la app, y no lo que se pide: en otro momento no pinta nada.
    pub fn es_de_un_suceso(self) -> bool {
        matches!(
            self,
            Self::Atenta
                | Self::Atrapa
                | Self::Escapa
                | Self::Trasnocha
                | Self::Golpe
                | Self::Estreno
                | Self::Tarta
                | Self::SinCable
                | Self::Barre
                | Self::Sol
                | Self::Noche
                | Self::Oidos
                | Self::Pergamino
                | Self::Espera
                | Self::Doble
                | Self::Maletas
        )
    }

    /// Como se llama en `datos/undine.txt`.
    pub fn nombre(self) -> &'static str {
        match self {
            Self::Miedo => "miedo",
            Self::Risa => "risa",
            Self::Lista => "lista",
            Self::Amor => "amor",
            Self::Accion => "accion",
            Self::Espacio => "espacio",
            Self::Musica => "musica",
            Self::Juego => "juego",
            Self::Lectura => "lectura",
            Self::Magia => "magia",
            Self::Misterio => "misterio",
            Self::Cocina => "cocina",
            Self::Mar => "mar",
            Self::Drama => "drama",
            Self::Infancia => "infancia",
            Self::Asombro => "asombro",
            Self::Deporte => "deporte",
            Self::Cine => "cine",
            Self::Navidad => "navidad",
            Self::Arte => "arte",
            Self::Oeste => "oeste",
            Self::Rubor => "rubor",
            Self::Contenta => "contenta",
            Self::Mareo => "mareo",
            Self::Pirata => "pirata",
            Self::Realeza => "realeza",
            Self::Heroina => "heroina",
            Self::Anime => "anime",
            Self::Robot => "robot",
            Self::Ciencia => "ciencia",
            Self::Naturaleza => "naturaleza",
            Self::Animales => "animales",
            Self::Dinosaurio => "dinosaurio",
            Self::Viaje => "viaje",
            Self::Verano => "verano",
            Self::Lluvia => "lluvia",
            Self::Fiesta => "fiesta",
            Self::Brujas => "brujas",
            Self::Motor => "motor",
            Self::Rock => "rock",
            Self::Orquesta => "orquesta",
            Self::Canto => "canto",
            Self::Baile => "baile",
            Self::Estudio => "estudio",
            Self::Obra => "obra",
            Self::Guardia => "guardia",
            Self::Calma => "calma",
            Self::Poesia => "poesia",
            Self::Frio => "frio",
            Self::Dragones => "dragones",
            Self::Historia => "historia",
            Self::Saludo => "saludo",
            Self::Gracias => "gracias",
            Self::Animo => "animo",
            Self::Orgullo => "orgullo",
            Self::Sorpresa => "sorpresa",
            Self::Curiosa => "curiosa",
            Self::Enfado => "enfado",
            Self::Aburrida => "aburrida",
            Self::Complice => "complice",
            Self::Atenta => "atenta",
            Self::Atrapa => "atrapa",
            Self::Escapa => "escapa",
            Self::Trasnocha => "trasnocha",
            Self::Golpe => "golpe",
            Self::Estreno => "estreno",
            Self::Tarta => "tarta",
            Self::SinCable => "sin_cable",
            Self::Barre => "barre",
            Self::Sol => "sol",
            Self::Noche => "noche",
            Self::Oidos => "oidos",
            Self::Pergamino => "pergamino",
            Self::Espera => "espera",
            Self::Doble => "doble",
            Self::Maletas => "maletas",
        }
    }

    pub fn aire(self) -> Aire {
        let q = Pose {
            gota: 0.0,
            ..Pose::QUIETA
        };
        let aire = |pose: Pose, ojos: Ojos, adorno: Adorno| Aire {
            pose,
            ojos,
            adorno,
            bota: 0.0,
            tiembla: 0.0,
        };
        let sujeta = Pose {
            izquierdo: [-0.40, 0.66, -0.26, 0.84],
            derecho: [0.40, 0.66, 0.26, 0.84],
            mira: [0.0, 0.8],
            ..q
        };
        match self {
            Self::Atenta => Aire {
                bota: 0.55,
                ..aire(
                    Pose {
                        cabeza: -0.02,
                        mira: [0.0, -0.95],
                        cejas: 0.95,
                        sonrie: 0.9,
                        abre: 0.75,
                        izquierdo: [-0.70, 0.40, -0.49, -0.12],
                        derecho: [0.70, 0.40, 0.49, -0.12],
                        ..q
                    },
                    Ojos::Brillantes,
                    Adorno::Caen,
                )
            },
            Self::Atrapa => Aire {
                bota: 0.45,
                ..aire(
                    Pose {
                        cabeza: 0.07,
                        sonrie: 1.0,
                        cejas: 0.8,
                        abre: 0.5,
                        izquierdo: [-0.44, 0.74, -0.24, 0.78],
                        derecho: [0.44, 0.74, 0.24, 0.76],
                        ..q
                    },
                    Ojos::Apretados,
                    Adorno::Bulto,
                )
            },
            Self::Escapa => aire(
                Pose {
                    cabeza: 0.06,
                    vuelve: 0.55,
                    mira: [0.7, -0.75],
                    cejas: -0.7,
                    sonrie: -0.45,
                    abre: 0.25,
                    izquierdo: [-0.38, 0.68, -0.30, 0.84],
                    derecho: [0.50, 0.60, 0.80, 0.22],
                    ..q
                },
                Ojos::Suyos,
                Adorno::SeEscapa,
            ),
            Self::Trasnocha => aire(
                Pose {
                    cabeza: -0.07,
                    parpado: 0.38,
                    cejas: 0.1,
                    sonrie: 0.35,
                    caida: 0.35,
                    izquierdo: [-0.38, 0.68, -0.24, 0.86],
                    derecho: [0.46, 0.70, 0.64, 0.56],
                    ..q
                },
                Ojos::Suyos,
                Adorno::Vela,
            ),
            Self::Golpe => aire(
                Pose {
                    cabeza: -0.10,
                    cejas: -0.6,
                    sonrie: -0.25,
                    abre: 0.2,
                    izquierdo: [-0.40, 0.66, -0.28, 0.84],
                    derecho: [0.40, 0.66, 0.28, 0.84],
                    ..q
                },
                Ojos::Guiño,
                Adorno::Tirita,
            ),
            Self::Estreno => Aire {
                bota: 0.25,
                ..aire(
                    Pose {
                        cabeza: 0.08,
                        vuelve: 0.2,
                        sonrie: 1.0,
                        cejas: 0.9,
                        izquierdo: [-0.48, 0.66, -0.72, 0.74],
                        derecho: [0.48, 0.66, 0.72, 0.74],
                        ..q
                    },
                    Ojos::Brillantes,
                    Adorno::Lazo,
                )
            },
            Self::Tarta => Aire {
                bota: 0.2,
                ..aire(
                    Pose {
                        cabeza: 0.03,
                        mira: [0.0, 0.5],
                        sonrie: 1.0,
                        cejas: 0.9,
                        abre: 0.6,
                        izquierdo: [-0.48, 0.78, -0.36, 0.93],
                        derecho: [0.48, 0.78, 0.36, 0.93],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Tarta,
                )
            },
            Self::SinCable => aire(
                Pose {
                    cabeza: -0.05,
                    mira: [0.0, 0.85],
                    cejas: -0.4,
                    sonrie: -0.2,
                    abre: 0.3,
                    izquierdo: [-0.40, 0.74, -0.27, 0.70],
                    derecho: [0.40, 0.74, 0.27, 0.70],
                    ..q
                },
                Ojos::Suyos,
                Adorno::Cable,
            ),
            Self::Barre => Aire {
                bota: 0.2,
                ..aire(
                    Pose {
                        cabeza: 0.06,
                        sonrie: 0.8,
                        cejas: 0.6,
                        izquierdo: [-0.30, 0.74, 0.40, 0.82],
                        derecho: [0.46, 0.66, 0.60, 0.52],
                        ..q
                    },
                    Ojos::Apretados,
                    Adorno::Escoba,
                )
            },
            Self::Sol => aire(
                Pose {
                    cabeza: -0.07,
                    vuelve: 0.2,
                    sonrie: 0.9,
                    cejas: 0.7,
                    izquierdo: [-0.46, 0.70, -0.66, 0.84],
                    derecho: [0.46, 0.64, 0.66, 0.40],
                    ..q
                },
                Ojos::Suyos,
                Adorno::GafasSol,
            ),
            Self::Noche => aire(
                Pose {
                    cabeza: 0.05,
                    mira: [0.4, -0.2],
                    sonrie: 0.75,
                    cejas: 0.6,
                    izquierdo: [-0.38, 0.68, -0.28, 0.84],
                    derecho: [0.50, 0.58, 0.82, 0.30],
                    ..q
                },
                Ojos::Suyos,
                Adorno::Farolillo,
            ),
            Self::Oidos => aire(
                Pose {
                    cabeza: 0.0,
                    cejas: -0.9,
                    sonrie: -0.3,
                    abre: 0.35,
                    izquierdo: [-0.72, 0.48, -0.45, 0.06],
                    derecho: [0.72, 0.48, 0.45, 0.06],
                    ..q
                },
                Ojos::Apretados,
                Adorno::Estruendo,
            ),
            Self::Pergamino => aire(
                Pose {
                    cabeza: 0.04,
                    mira: [0.0, 0.95],
                    cejas: 0.9,
                    sonrie: 0.1,
                    abre: 0.55,
                    izquierdo: [-0.48, 0.66, -0.37, 0.55],
                    derecho: [0.48, 0.66, 0.37, 0.55],
                    ..q
                },
                Ojos::Suyos,
                Adorno::Pergamino,
            ),
            Self::Espera => aire(
                Pose {
                    cabeza: 0.08,
                    vuelve: 0.45,
                    mira: [0.8, 0.45],
                    parpado: 0.8,
                    cejas: 0.3,
                    sonrie: 0.15,
                    izquierdo: [-0.40, 0.70, -0.18, 0.76],
                    derecho: [0.50, 0.62, 0.78, 0.40],
                    ..q
                },
                Ojos::Suyos,
                Adorno::Reloj,
            ),
            Self::Doble => aire(
                Pose {
                    cabeza: 0.07,
                    mira: [0.0, 0.0],
                    cejas: 0.5,
                    sonrie: 0.1,
                    abre: 0.35,
                    izquierdo: [-0.50, 0.66, -0.76, 0.56],
                    derecho: [0.50, 0.66, 0.76, 0.56],
                    ..q
                },
                Ojos::Suyos,
                Adorno::Dobles,
            ),
            Self::Maletas => Aire {
                bota: 0.35,
                ..aire(
                    Pose {
                        cabeza: 0.07,
                        sonrie: 1.0,
                        cejas: 0.9,
                        abre: 0.7,
                        izquierdo: [-0.66, 0.42, -0.49, -0.04],
                        derecho: [0.48, 0.70, 0.76, 0.62],
                        ..q
                    },
                    Ojos::Apretados,
                    Adorno::Maleta,
                )
            },
            Self::Miedo => Aire {
                tiembla: 1.0,
                ..aire(
                    Pose {
                        cabeza: -0.05,
                        vuelve: -0.4,
                        cejas: -0.9,
                        sonrie: -0.5,
                        abre: 0.75,
                        izquierdo: [-0.40, 0.62, -0.31, 0.27],
                        derecho: [0.40, 0.62, 0.31, 0.27],
                        ..q
                    },
                    Ojos::Puntitos,
                    Adorno::Fantasma,
                )
            },
            Self::Risa => Aire {
                bota: 1.0,
                ..aire(
                    Pose {
                        cabeza: -0.10,
                        cejas: 1.0,
                        sonrie: 1.0,
                        abre: 1.35,
                        izquierdo: [-0.42, 0.66, -0.20, 0.72],
                        derecho: [0.46, 0.66, 0.74, 0.40],
                        ..q
                    },
                    Ojos::Apretados,
                    Adorno::Lagrimas,
                )
            },
            Self::Lista => aire(
                Pose {
                    cabeza: 0.05,
                    vuelve: 0.2,
                    cejas: 0.8,
                    sonrie: 0.6,
                    izquierdo: [-0.42, 0.66, -0.20, 0.80],
                    derecho: [0.44, 0.66, 0.36, 0.20],
                    ..q
                },
                Ojos::Suyos,
                Adorno::Gafas,
            ),
            Self::Amor => Aire {
                bota: 0.25,
                ..aire(
                    Pose {
                        cabeza: 0.09,
                        sonrie: 0.9,
                        cejas: 0.8,
                        izquierdo: [-0.34, 0.66, -0.07, 0.56],
                        derecho: [0.34, 0.66, 0.08, 0.58],
                        ..q
                    },
                    Ojos::Corazones,
                    Adorno::Corazones,
                )
            },
            Self::Accion => aire(
                Pose {
                    cabeza: -0.04,
                    vuelve: 0.5,
                    mira: [0.6, 0.0],
                    parpado: 0.72,
                    cejas: -1.4,
                    sonrie: 0.6,
                    izquierdo: [-0.46, 0.62, -0.42, 0.46],
                    derecho: [0.50, 0.66, 0.80, 0.42],
                    ..q
                },
                Ojos::Suyos,
                Adorno::Cinta,
            ),
            Self::Espacio => aire(
                Pose {
                    cabeza: 0.04,
                    mira: [0.3, -0.9],
                    sonrie: 0.6,
                    abre: 0.4,
                    cejas: 0.9,
                    izquierdo: [-0.44, 0.62, -0.72, 0.56],
                    derecho: [0.44, 0.62, 0.72, 0.52],
                    ..q
                },
                Ojos::Suyos,
                Adorno::Casco,
            ),
            Self::Musica => Aire {
                bota: 0.55,
                ..aire(
                    Pose {
                        cabeza: 0.07,
                        parpado: 0.0,
                        sonrie: 0.8,
                        cejas: 0.6,
                        izquierdo: [-0.46, 0.66, -0.68, 0.46],
                        derecho: [0.46, 0.66, 0.68, 0.56],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Cascos,
                )
            },
            Self::Juego => aire(
                Pose {
                    cejas: -0.6,
                    sonrie: 0.6,
                    izquierdo: [-0.42, 0.68, -0.29, 0.86],
                    derecho: [0.42, 0.68, 0.29, 0.86],
                    ..sujeta
                },
                Ojos::Suyos,
                Adorno::Mando,
            ),
            Self::Lectura => aire(
                Pose {
                    cabeza: 0.04,
                    sonrie: 0.4,
                    parpado: 0.82,
                    izquierdo: [-0.44, 0.68, -0.35, 0.86],
                    derecho: [0.44, 0.68, 0.35, 0.86],
                    ..sujeta
                },
                Ojos::Suyos,
                Adorno::Libro,
            ),
            Self::Magia => aire(
                Pose {
                    cabeza: 0.07,
                    vuelve: 0.4,
                    mira: [0.8, -0.5],
                    sonrie: 0.9,
                    cejas: 0.9,
                    derecho: [0.44, 0.70, 0.64, 0.44],
                    ..q
                },
                Ojos::Suyos,
                Adorno::Varita,
            ),
            Self::Misterio => aire(
                Pose {
                    cabeza: 0.08,
                    vuelve: 0.3,
                    mira: [0.2, 0.3],
                    cejas: -0.5,
                    sonrie: 0.1,
                    derecho: [0.52, 0.72, 0.46, 0.42],
                    ..q
                },
                Ojos::Suyos,
                Adorno::Lupa,
            ),
            Self::Cocina => aire(
                Pose {
                    cabeza: 0.05,
                    sonrie: 0.9,
                    cejas: 0.7,
                    derecho: [0.44, 0.70, 0.64, 0.42],
                    ..q
                },
                Ojos::Suyos,
                Adorno::Chef,
            ),
            Self::Mar => aire(
                Pose {
                    cabeza: 0.03,
                    mira: [0.2, -0.3],
                    sonrie: 0.9,
                    abre: 0.5,
                    cejas: 0.9,
                    izquierdo: [-0.48, 0.60, -0.76, 0.42],
                    derecho: [0.48, 0.60, 0.76, 0.42],
                    ..q
                },
                Ojos::Suyos,
                Adorno::Pez,
            ),
            Self::Drama => aire(
                Pose {
                    cabeza: 0.13,
                    mira: [0.0, 0.7],
                    parpado: 0.78,
                    cejas: -1.0,
                    sonrie: -0.9,
                    caida: 0.8,
                    izquierdo: [-0.32, 0.68, -0.08, 0.70],
                    derecho: [0.32, 0.68, 0.10, 0.72],
                    ..q
                },
                Ojos::Suyos,
                Adorno::Lagrimas,
            ),
            Self::Infancia => Aire {
                bota: 0.35,
                ..aire(
                    Pose {
                        cabeza: 0.06,
                        mira: [0.7, -0.8],
                        sonrie: 0.95,
                        abre: 0.7,
                        cejas: 1.0,
                        derecho: [0.44, 0.70, 0.66, 0.46],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Globo,
                )
            },
            Self::Asombro => aire(
                Pose {
                    sonrie: 0.7,
                    abre: 0.9,
                    cejas: 1.0,
                    izquierdo: [-0.38, 0.66, -0.17, 0.50],
                    derecho: [0.38, 0.66, 0.17, 0.50],
                    ..q
                },
                Ojos::Estrellas,
                Adorno::Estrellas,
            ),
            Self::Deporte => aire(
                Pose {
                    cabeza: 0.03,
                    vuelve: 0.3,
                    mira: [0.8, -0.2],
                    sonrie: 0.8,
                    cejas: 0.4,
                    derecho: [0.56, 0.62, 0.86, 0.14],
                    ..q
                },
                Ojos::Suyos,
                Adorno::Balon,
            ),
            Self::Cine => aire(
                Pose {
                    cabeza: 0.02,
                    sonrie: 0.8,
                    abre: 0.5,
                    izquierdo: [-0.40, 0.70, -0.20, 0.86],
                    derecho: [0.40, 0.70, 0.20, 0.86],
                    ..sujeta
                },
                Ojos::Suyos,
                Adorno::Palomitas,
            ),
            Self::Navidad => Aire {
                bota: 0.2,
                ..aire(
                    Pose {
                        cabeza: 0.05,
                        sonrie: 0.95,
                        abre: 0.6,
                        cejas: 0.9,
                        izquierdo: [-0.46, 0.66, -0.68, 0.46],
                        derecho: [0.46, 0.66, 0.68, 0.46],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Navidad,
                )
            },
            Self::Arte => aire(
                Pose {
                    cabeza: 0.06,
                    vuelve: 0.4,
                    mira: [0.9, 0.0],
                    sonrie: 0.5,
                    parpado: 0.85,
                    derecho: [0.46, 0.72, 0.60, 0.52],
                    ..q
                },
                Ojos::Suyos,
                Adorno::Pincel,
            ),
            Self::Oeste => aire(
                Pose {
                    cabeza: -0.05,
                    vuelve: 0.3,
                    mira: [0.5, 0.0],
                    parpado: 0.62,
                    cejas: -0.8,
                    sonrie: 0.5,
                    izquierdo: [-0.44, 0.66, -0.30, 0.86],
                    derecho: [0.44, 0.66, 0.30, 0.86],
                    ..q
                },
                Ojos::Suyos,
                Adorno::Sombrero,
            ),
            Self::Rubor => aire(
                Pose {
                    cabeza: 0.10,
                    vuelve: -0.3,
                    sonrie: 0.4,
                    abre: 0.3,
                    cejas: 0.9,
                    izquierdo: [-0.38, 0.62, -0.20, 0.13],
                    derecho: [0.40, 0.62, 0.20, 0.17],
                    ..q
                },
                Ojos::Suyos,
                Adorno::Nada,
            ),
            Self::Contenta => Aire {
                bota: 0.8,
                ..aire(
                    Pose {
                        cabeza: -0.03,
                        parpado: 0.0,
                        sonrie: 1.0,
                        abre: 1.0,
                        cejas: 1.0,
                        izquierdo: [-0.52, 0.66, -0.76, 0.24],
                        derecho: [0.52, 0.66, 0.76, 0.24],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Estrellas,
                )
            },
            Self::Mareo => aire(
                Pose {
                    cabeza: 0.16,
                    sonrie: -0.3,
                    abre: 0.5,
                    cejas: -0.4,
                    izquierdo: [-0.42, 0.68, -0.60, 0.72],
                    derecho: [0.42, 0.68, 0.60, 0.70],
                    ..q
                },
                Ojos::Espirales,
                Adorno::Estrellas,
            ),
            Self::Pirata => Aire {
                bota: 0.0,
                tiembla: 0.0,
                ..aire(
                    Pose {
                        cabeza: -0.05,
                        vuelve: 0.4,
                        mira: [0.6, 0.0],
                        cejas: -0.7,
                        sonrie: 0.9,
                        abre: 0.5,
                        izquierdo: [-0.46, 0.64, -0.34, 0.78],
                        derecho: [0.52, 0.66, 0.84, 0.30],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Parche,
                )
            },
            Self::Realeza => Aire {
                bota: 0.0,
                tiembla: 0.0,
                ..aire(
                    Pose {
                        cabeza: -0.03,
                        vuelve: -0.2,
                        mira: [0.0, -0.2],
                        parpado: 0.72,
                        cejas: 0.6,
                        sonrie: 0.7,
                        izquierdo: [-0.44, 0.66, -0.36, 0.86],
                        derecho: [0.50, 0.66, 0.70, 0.36],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Corona,
                )
            },
            Self::Heroina => Aire {
                bota: 0.15,
                tiembla: 0.0,
                ..aire(
                    Pose {
                        cabeza: -0.06,
                        vuelve: 0.3,
                        mira: [0.4, -0.5],
                        cejas: -0.8,
                        sonrie: 0.8,
                        izquierdo: [-0.52, 0.62, -0.30, 0.78],
                        derecho: [0.52, 0.52, 0.72, -0.02],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Capa,
                )
            },
            Self::Anime => Aire {
                bota: 0.3,
                tiembla: 0.0,
                ..aire(
                    Pose {
                        cabeza: 0.07,
                        sonrie: 0.95,
                        abre: 0.6,
                        cejas: 1.0,
                        izquierdo: [-0.40, 0.64, -0.24, 0.40],
                        derecho: [0.40, 0.64, 0.24, 0.40],
                        ..q
                    },
                    Ojos::Brillantes,
                    Adorno::Petalos,
                )
            },
            Self::Robot => Aire {
                bota: 0.0,
                tiembla: 0.0,
                ..aire(
                    Pose {
                        cabeza: 0.0,
                        sonrie: 0.0,
                        cejas: 0.0,
                        izquierdo: [-0.52, 0.58, -0.56, 0.36],
                        derecho: [0.52, 0.66, 0.58, 0.82],
                        ..q
                    },
                    Ojos::Cuadrados,
                    Adorno::Antena,
                )
            },
            Self::Ciencia => Aire {
                bota: 0.0,
                tiembla: 0.0,
                ..aire(
                    Pose {
                        cabeza: 0.06,
                        vuelve: 0.5,
                        mira: [0.9, -0.1],
                        sonrie: 0.7,
                        abre: 0.3,
                        cejas: 0.9,
                        derecho: [0.48, 0.70, 0.66, 0.46],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Matraz,
                )
            },
            Self::Naturaleza => Aire {
                bota: 0.0,
                tiembla: 0.0,
                ..aire(
                    Pose {
                        cabeza: 0.06,
                        vuelve: 0.3,
                        mira: [0.6, -0.7],
                        sonrie: 0.8,
                        cejas: 0.9,
                        derecho: [0.48, 0.66, 0.68, 0.32],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Mariposas,
                )
            },
            Self::Animales => Aire {
                bota: 0.0,
                tiembla: 0.0,
                ..aire(
                    Pose {
                        cabeza: 0.11,
                        vuelve: 0.6,
                        mira: [0.9, 0.7],
                        sonrie: 0.95,
                        cejas: 0.9,
                        izquierdo: [-0.36, 0.66, -0.16, 0.62],
                        derecho: [0.44, 0.70, 0.64, 0.74],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Gatito,
                )
            },
            Self::Dinosaurio => Aire {
                bota: 0.35,
                tiembla: 0.0,
                ..aire(
                    Pose {
                        cabeza: 0.03,
                        cejas: -0.8,
                        sonrie: 0.8,
                        abre: 1.1,
                        izquierdo: [-0.46, 0.60, -0.44, 0.36],
                        derecho: [0.46, 0.60, 0.44, 0.36],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Capucha,
                )
            },
            Self::Viaje => Aire {
                bota: 0.0,
                tiembla: 0.0,
                ..aire(
                    Pose {
                        cabeza: 0.04,
                        vuelve: 0.2,
                        mira: [0.3, 0.8],
                        sonrie: 0.6,
                        cejas: 0.5,
                        izquierdo: [-0.50, 0.68, -0.41, 0.80],
                        derecho: [0.50, 0.68, 0.41, 0.80],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Mapa,
                )
            },
            Self::Verano => Aire {
                bota: 0.2,
                tiembla: 0.0,
                ..aire(
                    Pose {
                        cabeza: 0.05,
                        sonrie: 0.95,
                        abre: 0.5,
                        cejas: 0.8,
                        izquierdo: [-0.52, 0.62, -0.78, 0.44],
                        derecho: [0.52, 0.62, 0.76, 0.40],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Flotador,
                )
            },
            Self::Lluvia => Aire {
                bota: 0.0,
                tiembla: 0.0,
                ..aire(
                    Pose {
                        cabeza: 0.06,
                        mira: [0.2, -0.8],
                        sonrie: 0.5,
                        cejas: 0.5,
                        izquierdo: [-0.44, 0.62, -0.62, 0.46],
                        derecho: [0.40, 0.70, 0.52, 0.52],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Paraguas,
                )
            },
            Self::Fiesta => Aire {
                bota: 0.8,
                tiembla: 0.0,
                ..aire(
                    Pose {
                        cabeza: -0.04,
                        sonrie: 1.0,
                        abre: 1.1,
                        cejas: 1.0,
                        izquierdo: [-0.52, 0.62, -0.74, 0.16],
                        derecho: [0.52, 0.62, 0.74, 0.16],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Fiesta,
                )
            },
            Self::Brujas => Aire {
                bota: 0.0,
                tiembla: 0.0,
                ..aire(
                    Pose {
                        cabeza: 0.08,
                        vuelve: 0.5,
                        mira: [0.8, 0.5],
                        parpado: 0.75,
                        cejas: -0.8,
                        sonrie: 0.9,
                        abre: 0.4,
                        izquierdo: [-0.40, 0.62, -0.20, 0.54],
                        derecho: [0.46, 0.66, 0.62, 0.56],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Bruja,
                )
            },
            Self::Motor => Aire {
                bota: 0.0,
                tiembla: 0.35,
                ..aire(
                    Pose {
                        cabeza: -0.03,
                        vuelve: 0.2,
                        mira: [0.2, -0.1],
                        cejas: -1.0,
                        sonrie: 0.8,
                        abre: 0.4,
                        izquierdo: [-0.44, 0.66, -0.23, 0.80],
                        derecho: [0.44, 0.66, 0.23, 0.80],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Volante,
                )
            },
            Self::Rock => Aire {
                bota: 0.7,
                tiembla: 0.0,
                ..aire(
                    Pose {
                        cabeza: 0.14,
                        parpado: 0.0,
                        cejas: -0.8,
                        sonrie: 1.0,
                        abre: 1.0,
                        izquierdo: [-0.52, 0.60, -0.44, 0.60],
                        derecho: [0.46, 0.68, 0.16, 0.84],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Guitarra,
                )
            },
            Self::Orquesta => Aire {
                bota: 0.0,
                tiembla: 0.0,
                ..aire(
                    Pose {
                        cabeza: 0.05,
                        parpado: 0.0,
                        sonrie: 0.6,
                        cejas: 0.7,
                        izquierdo: [-0.50, 0.60, -0.68, 0.30],
                        derecho: [0.48, 0.64, 0.62, 0.36],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Batuta,
                )
            },
            Self::Canto => Aire {
                bota: 0.25,
                tiembla: 0.0,
                ..aire(
                    Pose {
                        cabeza: 0.09,
                        vuelve: 0.2,
                        parpado: 0.0,
                        cejas: 0.9,
                        sonrie: 0.7,
                        abre: 1.2,
                        izquierdo: [-0.52, 0.62, -0.78, 0.34],
                        derecho: [0.46, 0.68, 0.32, 0.54],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Micro,
                )
            },
            Self::Baile => Aire {
                bota: 0.4,
                tiembla: 0.0,
                ..aire(
                    Pose {
                        cabeza: -0.09,
                        vuelve: -0.3,
                        mira: [-0.5, 0.2],
                        parpado: 0.78,
                        sonrie: 0.8,
                        cejas: 0.7,
                        izquierdo: [-0.52, 0.50, -0.50, 0.02],
                        derecho: [0.50, 0.68, 0.66, 0.50],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Abanico,
                )
            },
            Self::Estudio => Aire {
                bota: 0.0,
                tiembla: 0.0,
                ..aire(
                    Pose {
                        cabeza: 0.03,
                        vuelve: 0.3,
                        mira: [0.5, 0.0],
                        cejas: 0.8,
                        sonrie: 0.6,
                        abre: 0.5,
                        izquierdo: [-0.44, 0.66, -0.34, 0.84],
                        derecho: [0.48, 0.66, 0.66, 0.36],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Birrete,
                )
            },
            Self::Obra => Aire {
                bota: 0.0,
                tiembla: 0.0,
                ..aire(
                    Pose {
                        cabeza: 0.04,
                        vuelve: 0.4,
                        mira: [0.8, 0.3],
                        cejas: -0.4,
                        sonrie: 0.7,
                        derecho: [0.50, 0.66, 0.74, 0.42],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Martillo,
                )
            },
            Self::Guardia => Aire {
                bota: 0.0,
                tiembla: 0.0,
                ..aire(
                    Pose {
                        cabeza: -0.02,
                        mira: [0.0, 0.0],
                        cejas: -1.0,
                        sonrie: 0.3,
                        izquierdo: [-0.48, 0.64, -0.33, 0.74],
                        derecho: [0.48, 0.64, 0.33, 0.74],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Escudo,
                )
            },
            Self::Calma => Aire {
                bota: 0.0,
                tiembla: 0.0,
                ..aire(
                    Pose {
                        cabeza: 0.0,
                        parpado: 0.0,
                        sonrie: 0.5,
                        cejas: 0.4,
                        izquierdo: [-0.48, 0.74, -0.70, 0.80],
                        derecho: [0.48, 0.74, 0.70, 0.80],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Loto,
                )
            },
            Self::Poesia => Aire {
                bota: 0.0,
                tiembla: 0.0,
                ..aire(
                    Pose {
                        cabeza: 0.08,
                        vuelve: -0.5,
                        mira: [-0.8, -0.3],
                        parpado: 0.8,
                        cejas: 0.6,
                        sonrie: 0.6,
                        izquierdo: [-0.36, 0.66, -0.10, 0.60],
                        derecho: [0.48, 0.68, 0.64, 0.50],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Pluma,
                )
            },
            Self::Frio => Aire {
                bota: 0.0,
                tiembla: 0.6,
                ..aire(
                    Pose {
                        cabeza: 0.05,
                        cejas: -0.5,
                        sonrie: 0.2,
                        abre: 0.4,
                        izquierdo: [-0.38, 0.66, -0.22, 0.58],
                        derecho: [0.38, 0.66, 0.22, 0.58],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Bufanda,
                )
            },
            Self::Dragones => Aire {
                bota: 0.0,
                tiembla: 0.0,
                ..aire(
                    Pose {
                        cabeza: 0.07,
                        vuelve: 0.7,
                        mira: [1.0, -0.7],
                        sonrie: 0.9,
                        abre: 0.7,
                        cejas: 1.0,
                        derecho: [0.50, 0.62, 0.72, 0.18],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Dragon,
                )
            },
            Self::Historia => Aire {
                bota: 0.0,
                tiembla: 0.0,
                ..aire(
                    Pose {
                        cabeza: -0.03,
                        vuelve: 0.3,
                        mira: [0.6, 0.2],
                        parpado: 0.8,
                        cejas: 0.5,
                        sonrie: 0.4,
                        izquierdo: [-0.40, 0.68, -0.12, 0.70],
                        derecho: [0.50, 0.66, 0.70, 0.42],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Laurel,
                )
            },
            Self::Saludo => Aire {
                bota: 0.45,
                tiembla: 0.0,
                ..aire(
                    Pose {
                        cabeza: 0.09,
                        sonrie: 1.0,
                        abre: 0.9,
                        cejas: 1.0,
                        izquierdo: [-0.42, 0.68, -0.58, 0.78],
                        derecho: [0.54, 0.54, 0.70, 0.06],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Saluda,
                )
            },
            Self::Gracias => Aire {
                bota: 0.0,
                tiembla: 0.0,
                ..aire(
                    Pose {
                        cabeza: 0.10,
                        parpado: 0.0,
                        sonrie: 0.95,
                        cejas: 0.8,
                        izquierdo: [-0.32, 0.66, -0.06, 0.60],
                        derecho: [0.46, 0.70, 0.60, 0.50],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Ramo,
                )
            },
            Self::Animo => Aire {
                bota: 0.9,
                tiembla: 0.0,
                ..aire(
                    Pose {
                        cabeza: -0.05,
                        sonrie: 1.0,
                        abre: 1.2,
                        cejas: 0.9,
                        izquierdo: [-0.54, 0.56, -0.70, 0.08],
                        derecho: [0.54, 0.62, 0.70, 0.56],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Pompones,
                )
            },
            Self::Orgullo => Aire {
                bota: 0.0,
                tiembla: 0.0,
                ..aire(
                    Pose {
                        cabeza: -0.08,
                        vuelve: -0.2,
                        parpado: 0.0,
                        cejas: 0.6,
                        sonrie: 0.95,
                        izquierdo: [-0.58, 0.64, -0.24, 0.82],
                        derecho: [0.58, 0.64, 0.24, 0.82],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Medalla,
                )
            },
            Self::Sorpresa => Aire {
                bota: 0.3,
                tiembla: 0.0,
                ..aire(
                    Pose {
                        cabeza: -0.05,
                        cejas: 1.0,
                        sonrie: 0.1,
                        abre: 1.2,
                        izquierdo: [-0.46, 0.60, -0.62, 0.34],
                        derecho: [0.46, 0.60, 0.62, 0.34],
                        ..q
                    },
                    Ojos::Puntitos,
                    Adorno::Exclama,
                )
            },
            Self::Curiosa => Aire {
                bota: 0.0,
                tiembla: 0.0,
                ..aire(
                    Pose {
                        cabeza: 0.17,
                        vuelve: 0.6,
                        mira: [0.9, -0.4],
                        cejas: 0.8,
                        sonrie: 0.3,
                        abre: 0.3,
                        izquierdo: [-0.40, 0.68, -0.14, 0.74],
                        derecho: [0.40, 0.76, 0.26, 0.44],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Interroga,
                )
            },
            Self::Enfado => Aire {
                bota: 0.0,
                tiembla: 0.2,
                ..aire(
                    Pose {
                        cabeza: -0.06,
                        vuelve: -0.7,
                        mira: [-0.9, 0.1],
                        parpado: 0.7,
                        cejas: -1.5,
                        sonrie: -0.8,
                        izquierdo: [-0.44, 0.70, 0.12, 0.66],
                        derecho: [0.44, 0.70, -0.12, 0.72],
                        ..q
                    },
                    Ojos::Suyos,
                    Adorno::Vapor,
                )
            },
            Self::Aburrida => Aire {
                bota: 0.0,
                tiembla: 0.0,
                ..aire(
                    Pose {
                        cabeza: 0.15,
                        vuelve: 0.2,
                        cejas: 0.0,
                        sonrie: -0.2,
                        caida: 0.4,
                        izquierdo: [-0.34, 0.72, -0.10, 0.84],
                        derecho: [0.46, 0.76, 0.33, 0.33],
                        ..q
                    },
                    Ojos::Rayas,
                    Adorno::Nada,
                )
            },
            Self::Complice => Aire {
                bota: 0.0,
                tiembla: 0.0,
                ..aire(
                    Pose {
                        cabeza: 0.10,
                        vuelve: 0.2,
                        sonrie: 0.95,
                        cejas: 0.8,
                        izquierdo: [-0.42, 0.68, -0.56, 0.80],
                        derecho: [0.44, 0.70, 0.52, 0.34],
                        ..q
                    },
                    Ojos::Guiño,
                    Adorno::Nada,
                )
            },
        }
    }

    /// Los otros momentos de lo mismo: va de uno a otro mientras lo siente, y así no se queda en una foto.
    pub fn otros(self) -> [Pose; 2] {
        let p = self.aire().pose;
        match self {
            Self::Atenta => [
                Pose {
                    cabeza: -0.07,
                    vuelve: -0.4,
                    mira: [-0.5, -0.9],
                    izquierdo: [-0.68, 0.34, -0.46, -0.20],
                    derecho: [0.72, 0.46, 0.49, 0.00],
                    ..p
                },
                Pose {
                    cabeza: 0.07,
                    vuelve: 0.4,
                    mira: [0.5, -0.9],
                    abre: 1.0,
                    izquierdo: [-0.72, 0.46, -0.49, 0.00],
                    derecho: [0.68, 0.34, 0.46, -0.20],
                    ..p
                },
            ],
            Self::Atrapa => [
                Pose {
                    cabeza: -0.08,
                    abre: 0.0,
                    sonrie: 0.9,
                    ..p
                },
                Pose {
                    cabeza: 0.03,
                    mira: [0.0, 0.7],
                    abre: 0.8,
                    ..p
                },
            ],
            Self::Escapa => [
                Pose {
                    cabeza: 0.09,
                    vuelve: 0.7,
                    mira: [0.9, -0.9],
                    derecho: [0.54, 0.54, 0.84, 0.12],
                    abre: 0.45,
                    ..p
                },
                Pose {
                    cabeza: -0.05,
                    vuelve: 0.1,
                    mira: [0.1, 0.8],
                    parpado: 0.6,
                    sonrie: -0.6,
                    abre: 0.0,
                    derecho: [0.44, 0.70, 0.58, 0.68],
                    ..p
                },
            ],
            Self::Trasnocha => [
                Pose {
                    cabeza: -0.13,
                    parpado: 0.08,
                    abre: 0.9,
                    sonrie: 0.1,
                    izquierdo: [-0.42, 0.60, -0.16, 0.36],
                    ..p
                },
                Pose {
                    cabeza: 0.05,
                    parpado: 0.55,
                    mira: [0.6, 0.2],
                    ..p
                },
            ],
            Self::Golpe => [
                Pose {
                    cabeza: 0.05,
                    mira: [0.4, -0.9],
                    sonrie: -0.4,
                    izquierdo: [-0.46, 0.60, -0.52, 0.06],
                    ..p
                },
                Pose {
                    cabeza: -0.04,
                    sonrie: 0.6,
                    abre: 0.0,
                    cejas: 0.3,
                    ..p
                },
            ],
            Self::Estreno => [
                Pose {
                    cabeza: -0.08,
                    vuelve: -0.5,
                    abre: 0.4,
                    izquierdo: [-0.46, 0.70, -0.66, 0.84],
                    derecho: [0.50, 0.58, 0.70, 0.36],
                    ..p
                },
                Pose {
                    cabeza: 0.02,
                    parpado: 0.0,
                    izquierdo: [-0.40, 0.62, -0.22, 0.24],
                    derecho: [0.40, 0.62, 0.22, 0.24],
                    ..p
                },
            ],
            Self::Tarta => [
                Pose {
                    cabeza: -0.04,
                    parpado: 0.0,
                    abre: 0.0,
                    sonrie: 0.8,
                    ..p
                },
                Pose {
                    cabeza: 0.0,
                    mira: [0.0, 0.8],
                    abre: 0.42,
                    sonrie: -0.1,
                    cejas: 0.6,
                    ..p
                },
            ],
            Self::SinCable => [
                Pose {
                    cabeza: 0.07,
                    vuelve: 0.4,
                    mira: [0.6, 0.8],
                    ..p
                },
                Pose {
                    cabeza: 0.0,
                    mira: [0.0, 0.0],
                    cejas: 0.6,
                    abre: 0.0,
                    izquierdo: [-0.42, 0.72, -0.34, 0.66],
                    derecho: [0.42, 0.72, 0.34, 0.66],
                    ..p
                },
            ],
            Self::Barre => [
                Pose {
                    cabeza: -0.05,
                    vuelve: -0.3,
                    derecho: [0.44, 0.68, 0.50, 0.54],
                    izquierdo: [-0.30, 0.76, 0.32, 0.84],
                    ..p
                },
                Pose {
                    cabeza: 0.09,
                    abre: 0.6,
                    derecho: [0.48, 0.64, 0.66, 0.50],
                    izquierdo: [-0.28, 0.72, 0.46, 0.80],
                    ..p
                },
            ],
            Self::Sol => [
                Pose {
                    cabeza: 0.06,
                    vuelve: -0.3,
                    izquierdo: [-0.50, 0.58, -0.44, 0.02],
                    derecho: [0.44, 0.70, 0.62, 0.80],
                    ..p
                },
                Pose {
                    cabeza: -0.03,
                    abre: 0.6,
                    derecho: [0.50, 0.56, 0.64, 0.12],
                    ..p
                },
            ],
            Self::Noche => [
                Pose {
                    cabeza: -0.05,
                    vuelve: -0.4,
                    mira: [-0.6, -0.6],
                    derecho: [0.50, 0.60, 0.80, 0.34],
                    ..p
                },
                Pose {
                    cabeza: 0.09,
                    vuelve: 0.4,
                    mira: [0.8, 0.1],
                    sonrie: 0.9,
                    abre: 0.3,
                    derecho: [0.52, 0.54, 0.78, 0.22],
                    ..p
                },
            ],
            Self::Oidos => [
                Pose {
                    cabeza: -0.09,
                    abre: 0.0,
                    sonrie: -0.6,
                    ..p
                },
                Pose {
                    cabeza: 0.09,
                    abre: 0.7,
                    ..p
                },
            ],
            Self::Pergamino => [
                Pose {
                    cabeza: -0.05,
                    mira: [-0.6, 0.95],
                    abre: 0.8,
                    ..p
                },
                Pose {
                    cabeza: 0.0,
                    mira: [0.0, 0.0],
                    abre: 0.0,
                    sonrie: 0.5,
                    cejas: 0.4,
                    ..p
                },
            ],
            Self::Espera => [
                Pose {
                    cabeza: -0.06,
                    vuelve: -0.2,
                    mira: [-0.2, -0.8],
                    sonrie: -0.1,
                    ..p
                },
                Pose {
                    cabeza: 0.04,
                    vuelve: 0.0,
                    mira: [0.0, 0.0],
                    sonrie: 0.6,
                    derecho: [0.50, 0.58, 0.76, 0.32],
                    ..p
                },
            ],
            Self::Doble => [
                Pose {
                    cabeza: -0.08,
                    vuelve: -0.6,
                    mira: [-1.0, 0.1],
                    ..p
                },
                Pose {
                    cabeza: 0.08,
                    vuelve: 0.6,
                    mira: [1.0, 0.1],
                    ..p
                },
            ],
            Self::Maletas => [
                Pose {
                    cabeza: -0.05,
                    izquierdo: [-0.62, 0.40, -0.40, -0.10],
                    ..p
                },
                Pose {
                    cabeza: 0.10,
                    abre: 0.3,
                    izquierdo: [-0.70, 0.44, -0.49, 0.08],
                    ..p
                },
            ],
            Self::Miedo => [
                Pose {
                    cabeza: 0.04,
                    vuelve: 0.4,
                    parpado: 0.5,
                    izquierdo: [-0.40, 0.62, -0.18, 0.12],
                    derecho: [0.40, 0.62, 0.18, 0.12],
                    ..p
                },
                Pose {
                    cabeza: 0.09,
                    vuelve: 0.8,
                    mira: [1.0, -0.3],
                    abre: 1.1,
                    izquierdo: [-0.40, 0.62, -0.20, 0.13],
                    derecho: [0.44, 0.62, 0.40, 0.40],
                    ..p
                },
            ],
            Self::Risa => [
                Pose {
                    cabeza: 0.12,
                    izquierdo: [-0.42, 0.66, -0.10, 0.66],
                    derecho: [0.42, 0.66, 0.12, 0.70],
                    ..p
                },
                Pose {
                    cabeza: -0.02,
                    abre: 1.0,
                    izquierdo: [-0.50, 0.60, -0.70, 0.34],
                    derecho: [0.42, 0.62, 0.22, 0.10],
                    ..p
                },
            ],
            Self::Lista => [
                Pose {
                    cabeza: -0.05,
                    vuelve: -0.3,
                    mira: [-0.6, 0.6],
                    izquierdo: [-0.42, 0.66, -0.30, 0.80],
                    derecho: [0.42, 0.76, 0.24, 0.45],
                    ..p
                },
                Pose {
                    cabeza: 0.02,
                    mira: [0.0, 0.0],
                    sonrie: 0.9,
                    abre: 0.5,
                    derecho: [0.46, 0.60, 0.50, 0.06],
                    ..p
                },
            ],
            Self::Amor => [
                Pose {
                    cabeza: -0.10,
                    parpado: 0.0,
                    izquierdo: [-0.40, 0.62, -0.24, 0.20],
                    derecho: [0.40, 0.62, 0.24, 0.20],
                    ..p
                },
                Pose {
                    cabeza: 0.03,
                    abre: 0.6,
                    izquierdo: [-0.50, 0.60, -0.66, 0.30],
                    derecho: [0.50, 0.60, 0.66, 0.30],
                    ..p
                },
            ],
            Self::Accion => [
                Pose {
                    vuelve: -0.3,
                    mira: [-0.6, 0.0],
                    izquierdo: [-0.50, 0.66, -0.80, 0.42],
                    derecho: [0.46, 0.62, 0.42, 0.46],
                    ..p
                },
                Pose {
                    cabeza: 0.05,
                    abre: 0.9,
                    izquierdo: [-0.46, 0.58, -0.30, 0.40],
                    derecho: [0.56, 0.50, 0.70, 0.00],
                    ..p
                },
            ],
            Self::Espacio => [
                Pose {
                    cabeza: -0.08,
                    vuelve: -0.5,
                    mira: [-0.8, -0.6],
                    izquierdo: [-0.50, 0.54, -0.70, 0.18],
                    derecho: [0.46, 0.68, 0.70, 0.74],
                    ..p
                },
                Pose {
                    cabeza: 0.10,
                    mira: [0.6, 0.4],
                    izquierdo: [-0.46, 0.70, -0.74, 0.76],
                    derecho: [0.50, 0.54, 0.74, 0.22],
                    ..p
                },
            ],
            Self::Musica => [
                Pose {
                    cabeza: -0.09,
                    izquierdo: [-0.46, 0.60, -0.58, 0.20],
                    derecho: [0.46, 0.66, 0.66, 0.70],
                    ..p
                },
                Pose {
                    cabeza: 0.09,
                    abre: 0.7,
                    izquierdo: [-0.46, 0.66, -0.66, 0.70],
                    derecho: [0.46, 0.60, 0.58, 0.20],
                    ..p
                },
            ],
            Self::Juego => [
                Pose {
                    cabeza: -0.11,
                    vuelve: -0.4,
                    mira: [-0.5, 0.7],
                    cejas: -1.2,
                    sonrie: 0.2,
                    ..p
                },
                Pose {
                    cabeza: 0.10,
                    vuelve: 0.4,
                    mira: [0.4, 0.5],
                    cejas: 1.0,
                    sonrie: 1.0,
                    abre: 0.9,
                    ..p
                },
            ],
            Self::Lectura => [
                Pose {
                    cabeza: -0.03,
                    mira: [-0.6, 0.9],
                    parpado: 0.7,
                    ..p
                },
                Pose {
                    cabeza: 0.02,
                    mira: [0.0, -0.2],
                    cejas: 1.0,
                    sonrie: 0.7,
                    abre: 0.6,
                    parpado: 1.0,
                    ..p
                },
            ],
            Self::Magia => [
                Pose {
                    cabeza: -0.06,
                    vuelve: -0.2,
                    mira: [0.4, 0.4],
                    derecho: [0.50, 0.58, 0.70, 0.20],
                    ..p
                },
                Pose {
                    cabeza: 0.04,
                    parpado: 0.0,
                    abre: 0.7,
                    izquierdo: [-0.50, 0.60, -0.72, 0.36],
                    derecho: [0.46, 0.70, 0.60, 0.60],
                    ..p
                },
            ],
            Self::Misterio => [
                Pose {
                    cabeza: -0.08,
                    vuelve: -0.6,
                    mira: [-0.9, 0.2],
                    ..p
                },
                Pose {
                    cabeza: 0.12,
                    vuelve: 0.5,
                    cejas: 0.9,
                    sonrie: 0.8,
                    abre: 0.4,
                    izquierdo: [-0.40, 0.76, -0.22, 0.45],
                    ..p
                },
            ],
            Self::Cocina => [
                Pose {
                    cabeza: -0.05,
                    mira: [0.8, 0.2],
                    derecho: [0.46, 0.66, 0.54, 0.62],
                    ..p
                },
                Pose {
                    cabeza: 0.08,
                    parpado: 0.0,
                    izquierdo: [-0.40, 0.70, -0.18, 0.44],
                    derecho: [0.46, 0.68, 0.64, 0.36],
                    ..p
                },
            ],
            Self::Mar => [
                Pose {
                    cabeza: -0.08,
                    vuelve: -0.5,
                    mira: [-0.7, -0.4],
                    izquierdo: [-0.50, 0.52, -0.70, 0.12],
                    ..p
                },
                Pose {
                    cabeza: 0.08,
                    vuelve: 0.5,
                    mira: [0.7, -0.4],
                    derecho: [0.50, 0.52, 0.70, 0.12],
                    ..p
                },
            ],
            Self::Drama => [
                Pose {
                    cabeza: 0.04,
                    parpado: 0.0,
                    izquierdo: [-0.38, 0.64, -0.20, 0.22],
                    derecho: [0.32, 0.70, 0.08, 0.76],
                    ..p
                },
                Pose {
                    cabeza: -0.08,
                    mira: [-0.2, -0.5],
                    sonrie: -0.6,
                    abre: 0.5,
                    ..p
                },
            ],
            Self::Infancia => [
                Pose {
                    cabeza: -0.06,
                    mira: [0.4, -1.0],
                    izquierdo: [-0.50, 0.60, -0.70, 0.26],
                    ..p
                },
                Pose {
                    cabeza: 0.10,
                    parpado: 0.0,
                    izquierdo: [-0.40, 0.66, -0.16, 0.56],
                    ..p
                },
            ],
            Self::Asombro => [
                Pose {
                    cabeza: 0.06,
                    izquierdo: [-0.42, 0.62, -0.26, 0.22],
                    derecho: [0.42, 0.62, 0.26, 0.22],
                    ..p
                },
                Pose {
                    cabeza: -0.06,
                    mira: [0.0, -0.8],
                    izquierdo: [-0.50, 0.60, -0.72, 0.38],
                    derecho: [0.50, 0.60, 0.72, 0.38],
                    ..p
                },
            ],
            Self::Deporte => [
                Pose {
                    cabeza: -0.05,
                    mira: [0.7, -0.6],
                    cejas: -0.8,
                    derecho: [0.56, 0.60, 0.80, 0.26],
                    ..p
                },
                Pose {
                    cabeza: 0.05,
                    abre: 1.0,
                    izquierdo: [-0.52, 0.56, -0.66, 0.10],
                    derecho: [0.56, 0.60, 0.84, 0.20],
                    ..p
                },
            ],
            Self::Cine => [
                Pose {
                    cabeza: -0.04,
                    cejas: 1.0,
                    abre: 1.0,
                    mira: [0.0, -0.3],
                    ..p
                },
                Pose {
                    cabeza: 0.06,
                    abre: 0.2,
                    izquierdo: [-0.40, 0.66, -0.12, 0.40],
                    ..p
                },
            ],
            Self::Navidad => [
                Pose {
                    cabeza: -0.08,
                    mira: [-0.4, -0.9],
                    izquierdo: [-0.50, 0.58, -0.66, 0.24],
                    ..p
                },
                Pose {
                    cabeza: 0.09,
                    parpado: 0.0,
                    izquierdo: [-0.38, 0.66, -0.18, 0.56],
                    derecho: [0.38, 0.66, 0.18, 0.56],
                    ..p
                },
            ],
            Self::Arte => [
                Pose {
                    cabeza: -0.10,
                    vuelve: 0.2,
                    parpado: 0.55,
                    cejas: -0.4,
                    derecho: [0.48, 0.64, 0.62, 0.36],
                    ..p
                },
                Pose {
                    cabeza: 0.10,
                    sonrie: 0.9,
                    izquierdo: [-0.40, 0.76, -0.20, 0.46],
                    derecho: [0.46, 0.72, 0.64, 0.62],
                    ..p
                },
            ],
            Self::Oeste => [
                Pose {
                    cabeza: 0.05,
                    vuelve: -0.3,
                    mira: [-0.6, 0.1],
                    derecho: [0.48, 0.62, 0.60, 0.44],
                    ..p
                },
                Pose {
                    cabeza: -0.03,
                    sonrie: 0.9,
                    derecho: [0.46, 0.56, 0.34, -0.16],
                    ..p
                },
            ],
            Self::Rubor => [
                Pose {
                    cabeza: 0.06,
                    vuelve: 0.4,
                    mira: [0.4, 0.8],
                    izquierdo: [-0.32, 0.70, -0.06, 0.74],
                    derecho: [0.32, 0.70, 0.06, 0.76],
                    ..p
                },
                Pose {
                    cabeza: -0.05,
                    parpado: 0.0,
                    izquierdo: [-0.38, 0.62, -0.18, 0.10],
                    derecho: [0.38, 0.62, 0.18, 0.10],
                    ..p
                },
            ],
            Self::Contenta => [
                Pose {
                    cabeza: 0.07,
                    izquierdo: [-0.52, 0.66, -0.74, 0.50],
                    derecho: [0.52, 0.58, 0.68, 0.06],
                    ..p
                },
                Pose {
                    cabeza: -0.09,
                    izquierdo: [-0.52, 0.58, -0.68, 0.06],
                    derecho: [0.52, 0.66, 0.74, 0.50],
                    ..p
                },
            ],
            Self::Mareo => [
                Pose {
                    cabeza: -0.16,
                    izquierdo: [-0.42, 0.66, -0.56, 0.52],
                    derecho: [0.42, 0.70, 0.62, 0.84],
                    ..p
                },
                Pose {
                    cabeza: 0.05,
                    abre: 0.9,
                    izquierdo: [-0.40, 0.62, -0.30, 0.20],
                    derecho: [0.42, 0.68, 0.60, 0.70],
                    ..p
                },
            ],
            Self::Pirata => [
                Pose {
                    cabeza: 0.07,
                    vuelve: -0.4,
                    mira: [-0.7, 0.2],
                    abre: 1.0,
                    derecho: [0.54, 0.54, 0.72, 0.04],
                    ..p
                },
                Pose {
                    cabeza: -0.09,
                    sonrie: 0.6,
                    abre: 0.0,
                    izquierdo: [-0.40, 0.74, -0.18, 0.46],
                    derecho: [0.46, 0.68, 0.30, 0.82],
                    ..p
                },
            ],
            Self::Realeza => [
                Pose {
                    cabeza: 0.06,
                    vuelve: 0.4,
                    mira: [0.6, 0.2],
                    derecho: [0.50, 0.58, 0.66, 0.18],
                    ..p
                },
                Pose {
                    cabeza: -0.07,
                    parpado: 0.0,
                    sonrie: 0.9,
                    izquierdo: [-0.36, 0.66, -0.08, 0.62],
                    derecho: [0.46, 0.68, 0.60, 0.70],
                    ..p
                },
            ],
            Self::Heroina => [
                Pose {
                    cabeza: 0.03,
                    vuelve: 0.0,
                    mira: [0.0, 0.0],
                    izquierdo: [-0.56, 0.64, -0.26, 0.80],
                    derecho: [0.56, 0.64, 0.26, 0.80],
                    ..p
                },
                Pose {
                    cabeza: 0.06,
                    vuelve: -0.4,
                    abre: 0.9,
                    izquierdo: [-0.52, 0.52, -0.72, -0.02],
                    derecho: [0.52, 0.62, 0.30, 0.78],
                    ..p
                },
            ],
            Self::Anime => [
                Pose {
                    cabeza: -0.10,
                    abre: 1.0,
                    izquierdo: [-0.42, 0.60, -0.28, 0.20],
                    derecho: [0.42, 0.60, 0.28, 0.20],
                    ..p
                },
                Pose {
                    cabeza: 0.12,
                    izquierdo: [-0.46, 0.64, -0.60, 0.44],
                    derecho: [0.46, 0.56, 0.44, 0.02],
                    ..p
                },
            ],
            Self::Robot => [
                Pose {
                    cabeza: 0.09,
                    izquierdo: [-0.52, 0.66, -0.58, 0.82],
                    derecho: [0.52, 0.58, 0.56, 0.36],
                    ..p
                },
                Pose {
                    cabeza: -0.09,
                    abre: 0.5,
                    izquierdo: [-0.52, 0.58, -0.56, 0.36],
                    derecho: [0.52, 0.58, 0.56, 0.36],
                    ..p
                },
            ],
            Self::Ciencia => [
                Pose {
                    cabeza: -0.04,
                    mira: [0.9, 0.3],
                    cejas: -0.5,
                    sonrie: 0.2,
                    derecho: [0.48, 0.66, 0.62, 0.38],
                    ..p
                },
                Pose {
                    cabeza: 0.10,
                    parpado: 0.0,
                    sonrie: 1.0,
                    abre: 0.9,
                    izquierdo: [-0.50, 0.58, -0.68, 0.16],
                    derecho: [0.48, 0.70, 0.68, 0.54],
                    ..p
                },
            ],
            Self::Naturaleza => [
                Pose {
                    cabeza: -0.08,
                    vuelve: -0.6,
                    mira: [-0.9, -0.6],
                    izquierdo: [-0.48, 0.62, -0.70, 0.30],
                    derecho: [0.40, 0.70, 0.56, 0.76],
                    ..p
                },
                Pose {
                    cabeza: 0.10,
                    parpado: 0.0,
                    izquierdo: [-0.42, 0.68, -0.60, 0.74],
                    derecho: [0.42, 0.68, 0.60, 0.74],
                    ..p
                },
            ],
            Self::Animales => [
                Pose {
                    cabeza: 0.04,
                    parpado: 0.0,
                    abre: 0.4,
                    derecho: [0.46, 0.70, 0.70, 0.66],
                    ..p
                },
                Pose {
                    cabeza: 0.14,
                    abre: 0.8,
                    izquierdo: [-0.40, 0.62, -0.22, 0.24],
                    derecho: [0.44, 0.70, 0.62, 0.82],
                    ..p
                },
            ],
            Self::Dinosaurio => [
                Pose {
                    cabeza: -0.09,
                    vuelve: -0.4,
                    izquierdo: [-0.46, 0.56, -0.54, 0.16],
                    derecho: [0.46, 0.62, 0.40, 0.50],
                    ..p
                },
                Pose {
                    cabeza: 0.10,
                    vuelve: 0.4,
                    abre: 0.3,
                    cejas: 0.9,
                    izquierdo: [-0.46, 0.62, -0.40, 0.50],
                    derecho: [0.46, 0.56, 0.54, 0.16],
                    ..p
                },
            ],
            Self::Viaje => [
                Pose {
                    cabeza: -0.08,
                    vuelve: -0.4,
                    mira: [-0.6, 0.8],
                    cejas: -0.6,
                    sonrie: 0.0,
                    ..p
                },
                Pose {
                    cabeza: 0.06,
                    vuelve: 0.5,
                    mira: [0.8, -0.3],
                    sonrie: 1.0,
                    abre: 0.7,
                    izquierdo: [-0.50, 0.68, -0.41, 0.80],
                    derecho: [0.54, 0.58, 0.80, 0.22],
                    ..p
                },
            ],
            Self::Verano => [
                Pose {
                    cabeza: -0.09,
                    izquierdo: [-0.50, 0.54, -0.60, 0.12],
                    derecho: [0.52, 0.66, 0.78, 0.58],
                    ..p
                },
                Pose {
                    cabeza: 0.10,
                    abre: 0.0,
                    izquierdo: [-0.44, 0.56, -0.34, -0.06],
                    derecho: [0.44, 0.56, 0.34, -0.06],
                    ..p
                },
            ],
            Self::Lluvia => [
                Pose {
                    cabeza: -0.05,
                    vuelve: -0.5,
                    mira: [-0.8, 0.0],
                    izquierdo: [-0.50, 0.62, -0.84, 0.40],
                    ..p
                },
                Pose {
                    cabeza: 0.09,
                    parpado: 0.0,
                    sonrie: 0.9,
                    izquierdo: [-0.38, 0.68, -0.14, 0.62],
                    ..p
                },
            ],
            Self::Fiesta => [
                Pose {
                    cabeza: 0.10,
                    izquierdo: [-0.52, 0.66, -0.76, 0.46],
                    derecho: [0.52, 0.54, 0.62, -0.02],
                    ..p
                },
                Pose {
                    cabeza: -0.10,
                    izquierdo: [-0.52, 0.54, -0.62, -0.02],
                    derecho: [0.52, 0.66, 0.76, 0.46],
                    ..p
                },
            ],
            Self::Brujas => [
                Pose {
                    cabeza: -0.07,
                    vuelve: -0.4,
                    mira: [-0.7, 0.0],
                    abre: 0.9,
                    izquierdo: [-0.46, 0.60, -0.62, 0.32],
                    derecho: [0.46, 0.60, 0.62, 0.32],
                    ..p
                },
                Pose {
                    cabeza: 0.10,
                    sonrie: 0.6,
                    izquierdo: [-0.38, 0.66, -0.08, 0.58],
                    derecho: [0.38, 0.66, 0.08, 0.60],
                    ..p
                },
            ],
            Self::Motor => [
                Pose {
                    cabeza: 0.13,
                    vuelve: 0.5,
                    mira: [0.8, 0.0],
                    izquierdo: [-0.42, 0.62, -0.18, 0.72],
                    derecho: [0.44, 0.70, 0.20, 0.92],
                    ..p
                },
                Pose {
                    cabeza: -0.13,
                    vuelve: -0.5,
                    mira: [-0.8, 0.0],
                    abre: 0.9,
                    izquierdo: [-0.44, 0.70, -0.20, 0.92],
                    derecho: [0.42, 0.62, 0.18, 0.72],
                    ..p
                },
            ],
            Self::Rock => [
                Pose {
                    cabeza: -0.13,
                    abre: 0.5,
                    izquierdo: [-0.50, 0.62, -0.38, 0.64],
                    derecho: [0.46, 0.68, 0.18, 0.78],
                    ..p
                },
                Pose {
                    cabeza: 0.04,
                    abre: 1.3,
                    izquierdo: [-0.52, 0.60, -0.50, 0.58],
                    derecho: [0.54, 0.52, 0.66, -0.02],
                    ..p
                },
            ],
            Self::Orquesta => [
                Pose {
                    cabeza: -0.07,
                    izquierdo: [-0.48, 0.64, -0.60, 0.56],
                    derecho: [0.50, 0.58, 0.66, 0.16],
                    ..p
                },
                Pose {
                    cabeza: 0.08,
                    cejas: -0.7,
                    izquierdo: [-0.50, 0.54, -0.60, 0.08],
                    derecho: [0.48, 0.68, 0.62, 0.52],
                    ..p
                },
            ],
            Self::Canto => [
                Pose {
                    cabeza: -0.10,
                    abre: 0.7,
                    izquierdo: [-0.38, 0.66, -0.10, 0.60],
                    ..p
                },
                Pose {
                    cabeza: 0.04,
                    cejas: -0.6,
                    abre: 1.35,
                    izquierdo: [-0.52, 0.54, -0.60, 0.00],
                    ..p
                },
            ],
            Self::Baile => [
                Pose {
                    cabeza: 0.09,
                    vuelve: 0.4,
                    mira: [0.6, 0.3],
                    izquierdo: [-0.50, 0.68, -0.62, 0.76],
                    derecho: [0.52, 0.54, 0.62, 0.20],
                    ..p
                },
                Pose {
                    cabeza: 0.02,
                    parpado: 0.0,
                    izquierdo: [-0.50, 0.50, -0.40, -0.10],
                    derecho: [0.48, 0.66, 0.56, 0.42],
                    ..p
                },
            ],
            Self::Estudio => [
                Pose {
                    cabeza: -0.05,
                    vuelve: -0.3,
                    mira: [-0.5, 0.1],
                    abre: 0.0,
                    izquierdo: [-0.42, 0.76, -0.22, 0.45],
                    ..p
                },
                Pose {
                    cabeza: 0.07,
                    abre: 0.9,
                    derecho: [0.50, 0.60, 0.70, 0.22],
                    ..p
                },
            ],
            Self::Obra => [
                Pose {
                    cabeza: -0.05,
                    mira: [0.8, 0.0],
                    parpado: 0.7,
                    sonrie: 0.2,
                    izquierdo: [-0.42, 0.68, -0.20, 0.80],
                    ..p
                },
                Pose {
                    cabeza: 0.09,
                    sonrie: 1.0,
                    izquierdo: [-0.54, 0.64, -0.24, 0.82],
                    ..p
                },
            ],
            Self::Guardia => [
                Pose {
                    cabeza: -0.05,
                    vuelve: -0.8,
                    mira: [-1.0, 0.0],
                    ..p
                },
                Pose {
                    cabeza: 0.05,
                    vuelve: 0.8,
                    mira: [1.0, 0.0],
                    ..p
                },
            ],
            Self::Calma => [
                Pose {
                    cabeza: 0.03,
                    sonrie: 0.7,
                    izquierdo: [-0.46, 0.68, -0.14, 0.62],
                    derecho: [0.46, 0.68, 0.14, 0.62],
                    ..p
                },
                Pose {
                    cabeza: 0.0,
                    izquierdo: [-0.50, 0.48, -0.16, -0.12],
                    derecho: [0.50, 0.48, 0.16, -0.12],
                    ..p
                },
            ],
            Self::Poesia => [
                Pose {
                    cabeza: 0.03,
                    parpado: 0.0,
                    sonrie: 0.8,
                    derecho: [0.48, 0.66, 0.62, 0.42],
                    ..p
                },
                Pose {
                    cabeza: -0.06,
                    vuelve: 0.4,
                    mira: [0.6, -0.8],
                    izquierdo: [-0.48, 0.60, -0.66, 0.34],
                    ..p
                },
            ],
            Self::Frio => [
                Pose {
                    cabeza: 0.09,
                    parpado: 0.0,
                    izquierdo: [-0.36, 0.64, -0.10, 0.46],
                    derecho: [0.36, 0.64, 0.10, 0.46],
                    ..p
                },
                Pose {
                    cabeza: -0.03,
                    mira: [0.3, -0.7],
                    sonrie: 0.7,
                    abre: 0.7,
                    izquierdo: [-0.44, 0.68, 0.14, 0.72],
                    derecho: [0.44, 0.68, -0.14, 0.76],
                    ..p
                },
            ],
            Self::Dragones => [
                Pose {
                    cabeza: -0.03,
                    abre: 0.0,
                    derecho: [0.48, 0.66, 0.66, 0.36],
                    ..p
                },
                Pose {
                    cabeza: 0.12,
                    parpado: 0.0,
                    izquierdo: [-0.40, 0.66, -0.14, 0.58],
                    derecho: [0.50, 0.60, 0.70, 0.12],
                    ..p
                },
            ],
            Self::Historia => [
                Pose {
                    cabeza: 0.06,
                    vuelve: 0.5,
                    mira: [0.8, 0.4],
                    derecho: [0.50, 0.62, 0.66, 0.32],
                    ..p
                },
                Pose {
                    cabeza: -0.05,
                    vuelve: -0.2,
                    mira: [-0.2, -0.3],
                    abre: 0.7,
                    izquierdo: [-0.50, 0.58, -0.68, 0.20],
                    ..p
                },
            ],
            Self::Saludo => [
                Pose {
                    derecho: [0.54, 0.54, 0.84, 0.12],
                    cabeza: 0.12,
                    ..p
                },
                Pose {
                    derecho: [0.52, 0.52, 0.58, 0.02],
                    cabeza: 0.05,
                    ..p
                },
            ],
            Self::Gracias => [
                Pose {
                    cabeza: 0.17,
                    mira: [0.0, 0.8],
                    ..p
                },
                Pose {
                    cabeza: 0.02,
                    parpado: 1.0,
                    abre: 0.6,
                    derecho: [0.50, 0.64, 0.68, 0.40],
                    ..p
                },
            ],
            Self::Animo => [
                Pose {
                    izquierdo: [-0.54, 0.62, -0.70, 0.56],
                    derecho: [0.54, 0.56, 0.70, 0.08],
                    cabeza: 0.05,
                    ..p
                },
                Pose {
                    izquierdo: [-0.50, 0.52, -0.52, -0.02],
                    derecho: [0.50, 0.52, 0.52, -0.02],
                    cabeza: 0.0,
                    ..p
                },
            ],
            Self::Orgullo => [
                Pose {
                    cabeza: 0.03,
                    parpado: 0.75,
                    mira: [0.0, 0.1],
                    ..p
                },
                Pose {
                    cabeza: -0.05,
                    izquierdo: [-0.58, 0.64, -0.24, 0.82],
                    derecho: [0.40, 0.66, 0.10, 0.60],
                    ..p
                },
            ],
            Self::Sorpresa => [
                Pose {
                    cabeza: 0.06,
                    izquierdo: [-0.42, 0.62, -0.26, 0.24],
                    derecho: [0.42, 0.62, 0.26, 0.24],
                    ..p
                },
                Pose {
                    cabeza: 0.0,
                    sonrie: 0.8,
                    abre: 0.9,
                    ..p
                },
            ],
            Self::Curiosa => [
                Pose {
                    cabeza: -0.14,
                    vuelve: -0.6,
                    mira: [-0.9, -0.3],
                    derecho: [0.40, 0.70, 0.14, 0.74],
                    izquierdo: [-0.40, 0.76, -0.26, 0.44],
                    ..p
                },
                Pose {
                    cabeza: 0.04,
                    mira: [0.2, 0.0],
                    cejas: 1.0,
                    abre: 0.7,
                    ..p
                },
            ],
            Self::Enfado => [
                Pose {
                    cabeza: 0.05,
                    vuelve: 0.5,
                    mira: [0.8, 0.3],
                    ..p
                },
                Pose {
                    cabeza: -0.03,
                    vuelve: 0.0,
                    mira: [0.0, 0.0],
                    abre: 0.6,
                    izquierdo: [-0.50, 0.60, -0.46, 0.56],
                    derecho: [0.50, 0.60, 0.46, 0.56],
                    ..p
                },
            ],
            Self::Aburrida => [
                Pose {
                    cabeza: -0.12,
                    izquierdo: [-0.46, 0.76, -0.33, 0.33],
                    derecho: [0.34, 0.72, 0.10, 0.84],
                    ..p
                },
                Pose {
                    cabeza: 0.09,
                    abre: 1.0,
                    sonrie: 0.0,
                    izquierdo: [-0.40, 0.70, -0.20, 0.86],
                    derecho: [0.42, 0.64, 0.12, 0.34],
                    ..p
                },
            ],
            Self::Complice => [
                Pose {
                    cabeza: -0.05,
                    abre: 0.6,
                    derecho: [0.46, 0.62, 0.56, 0.20],
                    ..p
                },
                Pose {
                    cabeza: 0.12,
                    abre: 0.0,
                    derecho: [0.40, 0.68, 0.16, 0.36],
                    ..p
                },
            ],
        }
    }

    /// Cuánto se queda en cada momento, en segundos: lo movido va deprisa.
    pub fn compas(self) -> f32 {
        match self {
            Self::Saludo | Self::Animo => 0.42,
            Self::Rock | Self::Fiesta | Self::Musica | Self::Contenta => 0.70,
            Self::Orquesta | Self::Baile | Self::Motor | Self::Robot | Self::Dinosaurio => 0.95,
            Self::Calma | Self::Poesia | Self::Drama | Self::Lectura | Self::Aburrida => 2.40,
            _ => 1.55,
        }
    }
}
