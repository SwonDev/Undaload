//! Undine, el espíritu del agua que da cara al asistente: chibi, y hecha con el mismo trazo que el mar. `figura` la
//! dibuja entera en cada fotograma, `trazo` la pasa a puntos y `undine.wgsl` los pinta con las tintas del tema; aquí
//! se decide qué hace y cómo pasa de un gesto a otro.
//!
//! Un gesto sale siempre de lo que está pasando de verdad: ver [`Gesto::toca`]. Encima lleva un humor: el que le deja
//! lo que se le pide (`siente`) y el que le da que la toquen. Lo que dice (`dichos`, `letras`) es solo cómo le sienta:
//! lo que hay que saber ya está escrito al lado. Cuando nadie le pide nada tiene sus ratos (`ratos`), y a veces dice algo
//! de lo que acaba de pasar (`iniciativa`, `ocurrencias`). Se fija en lo que hace la persona: en lo que escribe
//! (`borrador`), en lo que cambia o arrastra delante de ella y en lo que ha hecho mientras no la veía (`sucesos`), y en lo
//! que va siendo costumbre (`costumbres`). Con el modelo a mano, a veces lo dice de otra manera (`chispa`). Entre su sitio
//! grande y el pequeño va nadando (`viaje`).

mod adornos;
mod animos;
mod borrador;
mod chispa;
pub(crate) mod costumbres;
mod delicado;
mod dichos;
mod emocion;
mod enseres;
pub(crate) mod fiesta;
mod figura;
pub(crate) mod freno;
pub(crate) mod gesto;
mod guion;
mod habla;
mod iniciativa;
mod letras;
mod ocurrencias;
pub(crate) mod oida;
mod ratos;
mod sentir;
mod siente;
mod sucesos;
pub(crate) mod tira;
mod trajes;
mod trastos;
mod trazo;
pub(crate) mod vestuario;
mod viaje;

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use crate::idioma::text;
use rune::{
    AudioDeviceEvent, AudioDeviceWatcher, Color, Cursor, El, Live, Pixels, ShaderSpec, TextStyle,
    Tx, el, list_audio_output_devices, row,
};

use undaload_brain::ocurrente::Ocurrente;

use self::adornos::Adorno;
use self::animos::{Animo, Cuerpo, Situacion};
use self::emocion::{Aire, Emocion, Fuerza};
use self::figura::{Momento, Ojos, PIEZAS, Pose, VUELTA};
pub(crate) use self::freno::Contesta;
use self::freno::Habla;
use self::habla::{Boca, Cara, Compas, Habla as Hablando, Voz};
use self::iniciativa::{Accion, Memoria, Ocurrencia};
use self::letras::{Dicho, Ritmo};
use self::ratos::{Ambiente, Hace, Rato};
use self::sentir::Sentido;
pub(crate) use self::sucesos::Cosa;
use self::sucesos::{Arrastrado, Cola, Enchufes, Foto, Recuento, Suceso};
use self::trajes::Traje;
use self::trazo::{P, Trazo};
use self::vestuario::{Oficio, Percha};
use self::viaje::Viaje;

use super::Lienzo;
use super::tinta::{Ajustes, con_tinta};
use crate::agente::{DePaso, Estado};
use crate::dictamen::Dictamen;
use crate::runtime::Evento;
use crate::state::{Pantalla, Rol, State};

pub(crate) static UNDINE: LazyLock<ShaderSpec> =
    LazyLock::new(|| ShaderSpec::new(include_str!("undine.wgsl")));

/// Segundos que tarda en salir del mar.
const SALE: f32 = 1.5;
/// Segundos que se alegra, y que lo siente.
const ALEGRIA: f32 = 2.6;
const PENA: f32 = 4.0;
/// Segundos sin que pase nada hasta que se duerme.
const SUENO: f32 = 210.0;
/// Segundos sin que pase nada hasta que baja de cadencia, como el mar.
const VIGILIA: f32 = 12.0;
/// Segundos que sigue al puntero después de que se pare.
const ATENTA: f32 = 4.0;
/// Segundos que le dura lo que saca cuando algo le llega mucho.
const MUCHO: f32 = 2.6;
/// Con las manos sueltas, atenta a quien le escucha: así cuenta las cosas.
const HABLANDO: Pose = Pose {
    cejas: 0.5,
    sonrie: 0.6,
    izquierdo: [-0.36, 0.70, -0.20, 0.80],
    derecho: [0.38, 0.70, 0.24, 0.80],
    gota: 0.0,
    ..Pose::QUIETA
};
/// Lo menos que pasa entre dos dibujos, en segundos: a 120 por segundo no se distingue de a 60, y cuesta el doble.
const DIBUJO: f64 = 0.014;
/// Segundos que le dura lo que siente al oír algo, y con lo hallado delante.
const SIENTE: f32 = 4.6;
const HALLA: f32 = 6.5;
/// Lo que tarda en ir nadando de un sitio a otro, y el fundido del final con su dibujo de siempre.
const NADO: f32 = 2.0;
const FUNDE: f32 = 0.16;
/// Segundos sin que pase nada hasta su primer rato, y entre un rato y otro, como poco.
const OCIO: f32 = 7.0;
/// Lo que tarda en meterse en el mar, y lo que lleva dormida cuando empieza a soñar.
const HUNDE: f32 = 0.9;
/// Lo que tarda en levantarse para hablar, y lo fuera que está al cambiar de tamaño: con la cabeza a la altura de antes.
const SE_LEVANTA: f32 = 0.45;
const ASOMADA: f32 = 0.275;
/// Segundos sin que se mueva la conversación para apartarse de ella o volver, y los que lleva a la vista si acaba de
/// salir: entonces no se la ve irse.
const PARADA: f64 = 0.35;
const RECIEN: f64 = 0.5;
/// Lo que tarda en fundirse cuando no puede moverse.
const FUNDE_QUIETA: f32 = 0.18;
const SUENA: f32 = 5.0;
/// Toques seguidos que la enfadan un poco.
const HARTA: f32 = 3.4;
/// Toques seguidos que la marean, y lo que tarda en olvidar cada uno.
const MAREA: f32 = 5.5;
const OLVIDA: f32 = 0.75;

/// Frases seguidas en las que no repite ninguna.
const RECUERDA: usize = 14;
/// Cada cuánto mira si algo es ya una costumbre, mientras se la ve.
const REPASA: f32 = 20.0;

/// Lo que le llega de fuera del hilo de la ventana.
#[derive(Debug)]
pub enum Noticia {
    /// Los discos que hay enchufados.
    Enchufados(Vec<PathBuf>),
    /// Por dónde se puede oír: el identificador y el nombre de cada salida.
    Suena(Vec<(String, String)>),
    /// Lo que se le ha ocurrido al modelo, y de qué vez.
    Ocurre(u64, Option<Ocurrente>),
}

/// Lo que ha salido de una búsqueda, tal como se le enseña a la persona.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Halla {
    Algo,
    /// Se parece, y no es lo que pedía.
    Casi,
    /// Se le pregunta cuál de ellas es.
    Duda,
    Nada,
}

/// Lo que hace.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Gesto {
    #[default]
    Quieta,
    /// La persona está escribiendo.
    Escucha,
    /// El modelo contesta.
    Piensa,
    /// Hay una tarea en marcha.
    Trabaja,
    /// La tarea ha salido.
    Consigue,
    /// La tarea se ha cortado.
    NoPuede,
    /// Espera un permiso o una respuesta.
    Pregunta,
    /// Hace rato que no pasa nada.
    Duerme,
}

impl Gesto {
    #[cfg(test)]
    pub const TODOS: [Self; 8] = [
        Self::Quieta,
        Self::Escucha,
        Self::Piensa,
        Self::Trabaja,
        Self::Consigue,
        Self::NoPuede,
        Self::Pregunta,
        Self::Duerme,
    ];

    /// El que toca por lo que está pasando. Lo que dura un momento lo lleva [`Undine`].
    fn toca(s: &State) -> Self {
        let espera = s
            .agente
            .trabajos
            .last()
            .is_some_and(|t| t.estado == Estado::Pregunta);
        if espera || crate::agente::espera_permiso(s) {
            Self::Pregunta
        } else if s.hueco.sin_sitio() {
            Self::NoPuede
        } else if crate::agente::trabaja_sin_esperar(s) {
            Self::Trabaja
        } else if s.pensando {
            Self::Piensa
        } else if !s.borrador.text.is_empty() {
            Self::Escucha
        } else if ha_fallado(s) {
            Self::NoPuede
        } else {
            Self::Quieta
        }
    }

    fn pose(self) -> Pose {
        let quieta = Pose::QUIETA;
        match self {
            Self::Quieta => quieta,
            Self::Escucha => Pose {
                cabeza: 0.10,
                vuelve: 0.4,
                mira: [0.5, 0.7],
                cejas: 0.9,
                derecho: [0.44, 0.70, 0.60, 0.30],
                gota: 0.0,
                ..quieta
            },
            Self::Piensa => Pose {
                cabeza: -0.09,
                vuelve: -0.4,
                mira: [-0.8, -1.0],
                sonrie: 0.1,
                cejas: 0.5,
                derecho: [0.40, 0.78, 0.22, 0.46],
                gota: 0.0,
                ..quieta
            },
            Self::Trabaja => Pose {
                cabeza: 0.02,
                mira: [0.0, 1.0],
                parpado: 0.85,
                sonrie: 0.5,
                izquierdo: [-0.40, 0.62, -0.23, 0.78],
                derecho: [0.40, 0.62, 0.23, 0.78],
                gota: 0.0,
                bola: 1.0,
                ..quieta
            },
            Self::Consigue => Pose {
                cabeza: -0.04,
                parpado: 0.0,
                sonrie: 1.0,
                abre: 1.0,
                cejas: 1.0,
                izquierdo: [-0.52, 0.70, -0.76, 0.20],
                derecho: [0.52, 0.70, 0.76, 0.20],
                gota: 0.0,
                ..quieta
            },
            Self::NoPuede => Pose {
                cabeza: 0.11,
                mira: [0.1, 0.9],
                parpado: 0.80,
                sonrie: -0.8,
                cejas: -1.0,
                izquierdo: [-0.30, 0.70, -0.08, 0.80],
                derecho: [0.30, 0.70, 0.08, 0.82],
                caida: 1.0,
                gota: 0.0,
                ..quieta
            },
            Self::Pregunta => Pose {
                cabeza: 0.12,
                vuelve: 0.3,
                cejas: 0.9,
                sonrie: 0.2,
                abre: 0.6,
                derecho: [0.42, 0.70, 0.68, 0.48],
                gota: 0.0,
                duda: 1.0,
                ..quieta
            },
            Self::Duerme => Pose {
                cabeza: 0.15,
                parpado: 0.0,
                sonrie: 0.3,
                cejas: 0.0,
                izquierdo: [-0.30, 0.72, -0.05, 0.76],
                derecho: [0.30, 0.72, 0.05, 0.79],
                caida: 0.5,
                gota: 0.0,
                burbuja: 1.0,
                ..quieta
            },
        }
    }
}

/// En qué anda mientras piensa o busca: va cambiando, para que se note que sigue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Faena {
    Teclea,
    Otea,
    Remueve,
    Cavila,
    Pesca,
    Rastrea,
    Consulta,
    Apunta,
    // Estas no salen por turno: son de lo que está haciendo.
    Lee,
    Carga,
    CruzaLosDedos,
}

impl Faena {
    const RONDA: [Self; 8] = [
        Self::Teclea,
        Self::Otea,
        Self::Remueve,
        Self::Cavila,
        Self::Pesca,
        Self::Rastrea,
        Self::Consulta,
        Self::Apunta,
    ];

    /// La de cada cosa que usa el modelo. Lo que no está aquí es de un momento, o no se parece a nada.
    fn de_la_herramienta(nombre: &str) -> Option<Self> {
        Some(match nombre {
            "buscar" | "ver_mas" | "averiguar" | "buscar_en_internet" | "que_ha_fallado" => {
                Self::Rastrea
            }
            "leer_texto" | "leer_pagina" | "leer_pagina_web" | "descargas" | "ver_temas"
            | "ver_extensiones" => Self::Lee,
            "bajar" | "bajar_de_pagina" | "con_descargas" | "poner_en_carpetas" | "quitar" => {
                Self::Carga
            }
            "plan" | "corregir_ficha" | "reglas_de_carpetas" | "listas_de_musica"
            | "escribir_extension" | "crear_tema" | "seguir_a" => Self::Apunta,
            "ir_a_web" | "ver_app" => Self::Otea,
            _ => return None,
        })
    }

    fn dura(self) -> f32 {
        match self {
            Self::Teclea => 5.0,
            Self::Otea => 4.2,
            Self::Remueve => 3.6,
            Self::Cavila => 3.2,
            Self::Pesca => 4.6,
            Self::Rastrea | Self::Consulta | Self::Apunta => 4.0,
            Self::Lee | Self::Carga | Self::CruzaLosDedos => 4.0,
        }
    }

    fn aire(self) -> Aire {
        let quieta = Pose {
            gota: 0.0,
            ..Pose::QUIETA
        };
        let (pose, adorno) = match self {
            Self::Teclea => (
                Pose {
                    mira: [0.0, 0.9],
                    parpado: 0.9,
                    sonrie: 0.4,
                    izquierdo: [-0.56, 0.72, -0.40, 0.93],
                    derecho: [0.56, 0.72, 0.40, 0.93],
                    ..quieta
                },
                Adorno::Ordenador,
            ),
            Self::Otea => (
                Pose {
                    cabeza: 0.02,
                    vuelve: 0.5,
                    mira: [0.8, 0.0],
                    sonrie: 0.4,
                    cejas: 0.6,
                    derecho: [0.56, 0.62, 0.52, 0.20],
                    ..quieta
                },
                Adorno::Catalejo,
            ),
            Self::Remueve => (Gesto::Trabaja.pose(), Adorno::Nada),
            Self::Cavila => (Gesto::Piensa.pose(), Adorno::Nada),
            Self::Pesca => (
                Pose {
                    cabeza: 0.05,
                    vuelve: 0.6,
                    mira: [0.9, 0.7],
                    sonrie: 0.4,
                    izquierdo: [-0.30, 0.76, 0.30, 0.78],
                    derecho: [0.46, 0.72, 0.56, 0.66],
                    ..quieta
                },
                Adorno::Cana,
            ),
            Self::Rastrea => (
                Pose {
                    cabeza: -0.08,
                    vuelve: -0.6,
                    mira: [-0.8, 0.6],
                    cejas: 0.4,
                    sonrie: 0.3,
                    izquierdo: [-0.44, 0.62, -0.66, 0.50],
                    derecho: [0.50, 0.70, 0.40, 0.46],
                    ..quieta
                },
                Adorno::Lupa,
            ),
            Self::Consulta => (
                Pose {
                    cabeza: -0.07,
                    mira: [-0.4, 0.9],
                    parpado: 0.8,
                    cejas: -0.5,
                    sonrie: 0.1,
                    izquierdo: [-0.50, 0.68, -0.41, 0.80],
                    derecho: [0.50, 0.68, 0.41, 0.80],
                    ..quieta
                },
                Adorno::Mapa,
            ),
            Self::Apunta => (
                Pose {
                    cabeza: 0.09,
                    vuelve: -0.6,
                    mira: [-0.9, -0.2],
                    parpado: 0.85,
                    sonrie: 0.5,
                    derecho: [0.48, 0.68, 0.60, 0.44],
                    ..quieta
                },
                Adorno::Pluma,
            ),
            Self::Lee => (
                Pose {
                    cabeza: 0.05,
                    mira: [0.0, 1.0],
                    parpado: 0.78,
                    sonrie: 0.3,
                    izquierdo: [-0.44, 0.68, -0.35, 0.86],
                    derecho: [0.44, 0.68, 0.35, 0.86],
                    ..quieta
                },
                Adorno::Libro,
            ),
            Self::Carga => (
                Pose {
                    cabeza: -0.06,
                    mira: [0.3, 0.5],
                    sonrie: 0.5,
                    cejas: 0.5,
                    izquierdo: [-0.44, 0.74, -0.24, 0.78],
                    derecho: [0.44, 0.74, 0.24, 0.76],
                    ..quieta
                },
                Adorno::Bulto,
            ),
            // Los puños pegados a la barbilla y los ojos apretados: que salga, que salga.
            Self::CruzaLosDedos => (
                Pose {
                    cabeza: 0.06,
                    sonrie: 0.2,
                    tuerce: 0.6,
                    cejas: -0.5,
                    izquierdo: [-0.62, 0.70, -0.13, 0.40],
                    derecho: [0.62, 0.70, 0.13, 0.40],
                    ..quieta
                },
                Adorno::Nada,
            ),
        };
        Aire {
            pose,
            ojos: if self == Self::CruzaLosDedos {
                Ojos::Apretados
            } else {
                Ojos::Suyos
            },
            adorno,
            bota: 0.0,
            tiembla: 0.0,
        }
    }
}

/// Lo deprisa que va cada pieza, en vueltas por segundo: los ojos mandan, las manos siguen y el pelo cae.
const PRISA: [f32; PIEZAS] = [
    1.3, 1.3, 2.4, 2.4, 3.0, 2.2, 1.9, 2.2, 1.7, 1.7, 1.35, 1.35, 1.7, 1.7, 1.35, 1.35, 0.7, 1.6,
    1.1, 0.8, 1.6, 1.9,
];
/// Dónde está cada cosa en las piezas de la pose.
const CABEZA: usize = 0;
const VUELVE: usize = 1;
const MIRA: usize = 2;
const PARPADO: usize = 4;
const BOLA: usize = 18;
const CEJAS: usize = 5;
const SONRIE: usize = 6;
const DERECHO: usize = 12;
const GOTA: usize = 17;
/// Lo que lleva con algo entre manos cuando empieza a cruzar los dedos.
const TARDA_EN_SALIR: f32 = 7.0;
/// Lo que se levanta el pelo cuando el cuerpo baja al hablar, y al revés.
const TIRA_EL_BOTE: f32 = 0.014;

/// Lo que mide una unidad de la figura mientras nada, en puntos: la de su sitio grande.
const UNIDAD_DEL_VUELO: f32 = 305.0 / 2.56;

/// Cuánto de ella se ve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encuadre {
    /// Entera, saliendo del mar.
    Entera,
    /// De la cintura para arriba, deshecha en los bordes.
    Busto,
}

impl Encuadre {
    /// Izquierda, arriba, ancho y alto, en medidas de la figura.
    fn marco(self) -> [f32; 4] {
        match self {
            Self::Entera => [-1.58, -1.06, 2.92, 2.56],
            Self::Busto => [-1.58, -1.05, 2.84, 2.02],
        }
    }

    /// Lo que mide una unidad de la figura, en puntos.
    fn unidad(self, alto: f32) -> f32 {
        alto / self.marco()[3]
    }

    /// Los puntos que baja al meterse en el mar.
    pub fn hondo(self, alto: f32) -> f32 {
        figura::HONDO * self.unidad(alto)
    }

    /// El ancho que le toca a ese alto.
    pub fn ancho(self, alto: f32) -> f32 {
        let [_, _, ancho, suyo] = self.marco();
        (alto * ancho / suyo).round()
    }

    /// Lado de un punto a esa altura. En medios puntos: en Retina, píxeles enteros.
    fn lado(self, alto: f32) -> f32 {
        let filas = match self {
            Self::Entera => 122.0,
            Self::Busto => 72.0,
        };
        (2.0 * alto / filas).round().max(3.0) / 2.0
    }
}

/// Lo que se está dibujando: a qué medida, dónde, y cuándo fue la última vez.
struct Pizarra {
    medida: (Encuadre, u32),
    trazo: Trazo,
    cuando: f64,
}

/// Dónde está en la ventana.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sitio {
    encuadre: Encuadre,
    caja: [f32; 4],
}

impl Sitio {
    fn unidad(self) -> f32 {
        self.encuadre.unidad(self.caja[3])
    }

    /// Un punto de la figura, en la ventana.
    fn de(self, [x, y]: P) -> P {
        let ([izquierda, arriba, ..], u) = (self.encuadre.marco(), self.unidad());
        [
            self.caja[0] + (x - izquierda) * u,
            self.caja[1] + (y - arriba) * u,
        ]
    }
}

/// Mientras va nadando de un sitio a otro.
struct Vuelo {
    viaje: Viaje,
    /// De 0 a 1.
    u: f32,
    /// Lo que ocupa, en la ventana.
    caja: [f32; 4],
    lado: f32,
    trazo: Trazo,
    puntos: Pixels,
    /// Columna de su eje, y cuánto amanecer cruza cada una: los colores van con ella.
    eje: Live<f32>,
    amanecer: Live<f32>,
    ve: Live<f32>,
    /// Dónde hay algo que leer, en la ventana: ahí se apaga.
    se_lee: RefCell<Vec<[f32; 4]>>,
    cuando: f64,
}

/// Lado de un punto mientras nada.
const LADO_DEL_VUELO: f32 = 2.0;

/// Lo que la hace estar de un modo durante un rato.
#[derive(Clone, Copy, Debug)]
struct Humor {
    emocion: Emocion,
    queda: f32,
    /// Lo que lleva así: con eso pasa de un momento a otro.
    lleva: f32,
    fuerza: Fuerza,
    /// Adivinado por las palabras que se han dicho: lo que diga el modelo sabe más.
    de_oidas: bool,
}

impl Humor {
    /// Cómo está en ese momento: vuelve a su postura de siempre entre una y otra.
    fn aire(self) -> Aire {
        let aire = self.emocion.aire();
        let pose = match (self.lleva / self.emocion.compas()) as usize % 4 {
            1 => self.emocion.otros()[0],
            3 => self.emocion.otros()[1],
            _ => aire.pose,
        };
        Aire { pose, ..aire }.con_fuerza(self.fuerza)
    }
}

/// Segundos sin nada que hacer hasta que se le nota el ánimo: antes está como siempre.
const ASIENTA: f32 = 2.5;
/// Lo que le dura un ánimo, en segundos: entre veinte minutos y hora y media.
const DURA_EL_ANIMO: [f32; 2] = [1_200.0, 5_400.0];
/// Lo que se acuerda de cómo ha ido.
const UNA_HORA: f64 = 3_600.0;
/// Ánimos seguidos en los que no repite ninguno.
const SIN_REPETIR: usize = 5;

/// El ánimo de fondo: lo que se le nota entre una cosa y otra.
struct Fondo {
    /// Hasta que se sabe qué hora es y cómo va todo, ninguno.
    animo: Option<Animo>,
    /// Cuándo toca otro. Con algo que lo cambie, ya.
    hasta: f64,
    ultimos: Vec<Animo>,
    /// Lo que lleva sin nada que hacer. Con él pasa de una postura a otra.
    asentada: f32,
    cuerpo: Cuerpo,
    /// Lo que la respiración se ha separado de la de siempre.
    aliento: f32,
    /// Cuándo y cómo ha salido lo de la última hora.
    ha_salido: VecDeque<(f64, bool)>,
}

impl Default for Fondo {
    fn default() -> Self {
        Self {
            animo: None,
            hasta: 0.0,
            ultimos: vec![],
            asentada: 0.0,
            cuerpo: Cuerpo::SUYO,
            aliento: 0.0,
            ha_salido: VecDeque::new(),
        }
    }
}

impl Fondo {
    /// Cómo está puesta, si se le nota.
    fn postura(&self) -> Option<(Pose, Cuerpo)> {
        let t = self.asentada - ASIENTA;
        self.animo.filter(|_| t > 0.0).map(|a| a.postura(t))
    }

    /// Ha salido algo, bien o mal: eso cambia el ánimo sin esperar.
    fn apuntar(&mut self, ahora: f64, bien: bool) {
        self.ha_salido.push_back((ahora, bien));
        self.hasta = ahora;
    }

    /// `libre`, si nadie le pide nada.
    /// `suyo`, cómo pone el cuerpo por lo que se está hablando.
    fn mover(&mut self, dt: f32, libre: bool, suyo: Option<Cuerpo>) {
        self.asentada = if libre && suyo.is_none() {
            self.asentada + dt
        } else {
            0.0
        };
        let meta = suyo
            // Estando a lo suyo no le salen signos: no le ha dicho nadie nada.
            .or_else(|| self.postura().map(|(_, c)| Cuerpo { sale: 0.0, ..c }))
            .unwrap_or(Cuerpo::SUYO);
        // Al hablar, el cuerpo va con lo que siente: más despacio, una risa no le movería los hombros.
        let prisa = if suyo.is_some() { 16.0 } else { 4.5 };
        let paso = 1.0 - (-dt * prisa).exp();
        let va = |de: &mut f32, a: f32| *de += (a - *de) * paso;
        va(&mut self.cuerpo.peso, meta.peso);
        va(&mut self.cuerpo.encoge, meta.encoge);
        va(&mut self.cuerpo.ritmo, meta.ritmo);
        va(&mut self.cuerpo.tiembla, meta.tiembla);
        va(&mut self.cuerpo.rubor, meta.rubor);
        // Un signo se va antes de que salga otro, y con el cuerpo a lo suyo no espera.
        if self.cuerpo.signo == meta.signo {
            va(&mut self.cuerpo.sale, meta.sale);
        } else {
            self.cuerpo.sale -= dt * 6.0;
            if self.cuerpo.sale <= 0.0 {
                (self.cuerpo.signo, self.cuerpo.sale) = (meta.signo, 0.0);
            }
        }
        va(&mut self.cuerpo.manos, meta.manos);
        va(&mut self.cuerpo.brillo, meta.brillo);
        va(&mut self.cuerpo.guina, meta.guina);
        self.aliento =
            (self.aliento + dt * (self.cuerpo.ritmo - Cuerpo::SUYO.ritmo)) % std::f32::consts::TAU;
    }

    /// Pasa a otro ánimo, si le toca.
    fn cambiar(&mut self, ahora: f64, s: &Situacion, azar: &mut dyn FnMut(usize) -> usize) {
        let nuevo = Animo::elegir(s, &self.ultimos, azar);
        self.ultimos.push(nuevo);
        if self.ultimos.len() > SIN_REPETIR {
            self.ultimos.remove(0);
        }
        self.animo = Some(nuevo);
        let [min, max] = DURA_EL_ANIMO;
        self.hasta = ahora + f64::from(min + (max - min) * azar(1_000) as f32 / 1_000.0);
    }
}

/// El rato en el que anda: cuál, por qué paso va y lo que le queda de él.
#[derive(Clone, Copy, Debug)]
struct Ratito {
    cual: Rato,
    paso: usize,
    queda: f32,
}

/// Cómo está.
pub struct Undine {
    tiempo: Live<f32>,
    /// De 0, bajo el agua, a 1, fuera.
    sale: f32,
    /// Los puntos de ahora mismo, y con qué se sacan.
    puntos: Pixels,
    pizarra: RefCell<Option<Pizarra>>,
    /// Va por un paso intermedio, que no se ve: no se dibuja.
    pub(crate) de_paso: bool,
    /// Lo cerrados que están los ojos ahora, con el parpadeo.
    parpado: f32,
    /// Dónde va cada pieza y a qué velocidad.
    va: [[f32; 2]; PIEZAS],
    pelo: [[f32; 2]; 2],
    gesto: Gesto,
    /// Desde cuándo está así, y cuánto hace que no pasa nada.
    lleva: f32,
    descanso: f32,
    /// Segundos hasta el próximo parpadeo; por debajo de cero, está en él.
    parpadeo: f32,
    azar: u32,
    gotas: f32,
    antes: Option<f64>,
    /// Lo último que se contó de la tarea: así solo se alegra una vez.
    contada: Option<(u64, bool)>,
    /// Dónde está su cara en la ventana, y si se ha pintado en esta vista.
    sitio: Cell<Option<[f32; 2]>>,
    puntero: Option<[f32; 2]>,
    atenta: f32,
    lista: Cell<bool>,
    /// Para las escenas: se queda en este.
    pub fijo: Option<Gesto>,
    humor: Option<Humor>,
    /// Alguien dice cómo está, y no lo que pasa en la app: en una celebración.
    manda: Option<Aire>,
    /// La faena de ahora, por su orden en la ronda, y lo que le queda.
    faena: (usize, f32),
    /// La de lo que está usando el modelo, y lo que lleva con ella: manda sobre la ronda.
    usa: Option<(Faena, f32)>,
    /// Lo que lleva encima, sus ojos, y cuánto ha salido.
    adorno: Adorno,
    ojos: Ojos,
    puesto: f32,
    bota: f32,
    tiembla: f32,
    /// De 0 a 1: el anillo de agua, y la vuelta que da sobre sí misma. En cero, nada.
    poder: f32,
    pirueta: f32,
    /// Toques seguidos, y cuántos le han dado en total.
    racha: f32,
    toques: usize,
    dicho: Option<Dicho>,
    /// Lo que está proponiendo, mientras lo dice: de qué clase y qué.
    propone: Option<(String, String)>,
    /// El mar está bajando por donde habla: lo dice cuando acabe.
    espera_al_mar: bool,
    /// Lo que hace cuando nadie le pide nada, lo que falta para el próximo, y el último, para no repetir.
    rato: Option<Ratito>,
    ocio: f32,
    ultimo: Option<Rato>,
    ambiente: Ambiente,
    /// Se está metiendo en el mar.
    hunde: bool,
    /// Asomada, está encima de la conversación: se mete en el mar mientras debajo quede algo por leer. `sube`, mientras
    /// vuelve a salir.
    aparta: bool,
    sube: bool,
    /// Lo que lleva bajado al apartarse, de 0 a 1: la conversación va ocupando justo eso.
    cede: f32,
    asomada: Cell<bool>,
    debajo: bool,
    /// La conversación se acaba de mover, cuándo fue la última vez y desde cuándo se la ve.
    corre: bool,
    corrida: f64,
    desde: Option<f64>,
    memoria: Memoria,
    /// La última idea que ha dado.
    idea: usize,
    /// El último mensaje de la persona al que ha puesto cara, y la búsqueda de la que ya ha visto lo hallado.
    oido: Option<usize>,
    hallada: Option<(u64, Halla)>,
    /// Ya ha dicho que no cabe, y las veces que ha acabado cabiendo.
    apretada: bool,
    /// Ya se ha enterado de que lo último no se pudo.
    fallada: bool,
    cupo: u32,
    donde: Option<Sitio>,
    vuelo: Option<Vuelo>,
    /// Lo que se ve su dibujo de siempre: mientras nada, nada.
    ve: Live<f32>,
    con_letra: bool,
    /// Dónde empieza en la ventana lo que la lleva.
    pub panel: [f32; 2],
    /// Cuándo se miró por última vez sin moverse.
    en_calma: Option<f64>,
    /// Se la está viendo. Lo que pase mientras no, se cuenta al volver.
    a_la_vista: bool,
    /// Con qué tema se la ve; lo dice la vista, que es quien sabe el del Mac.
    oscuro: Cell<Option<bool>>,
    foto: Option<Foto>,
    cola: Cola,
    recuento: Recuento,
    enchufes: Enchufes,
    /// Quien avisa de que se enchufa algo que suena. Solo mientras se la ve.
    oye: Option<AudioDeviceWatcher>,
    oye_pedido: bool,
    escribe: borrador::Lectura,
    pub(super) costumbres: costumbres::Costumbres,
    repasa: f32,
    /// Lo que se está arrastrando encima, y por dónde va.
    arrastre: Option<Arrastrado>,
    viene: Option<[f32; 2]>,
    /// Las últimas frases que ha dicho.
    dichas: VecDeque<String>,
    chispa: chispa::Chispa,
    fondo: Fondo,
    /// Hacia dónde echaba el peso, y lo que se le iba la cabeza y se encogía al hablar en el dibujo de antes: el pelo llega
    /// tarde también a eso.
    fondo_antes: [f32; 3],
    percha: Percha,
    /// Lo último que ha hecho y tiene su prenda, y cuándo.
    oficio: Option<(Oficio, f64)>,
    /// La hora de la última vuelta.
    reloj: f64,
    /// Lo que está contestando en la conversación, letra a letra.
    habla: Option<Hablando>,
    /// Lo que se ha levantado para hablar, de 0 a 1: sale del agua hasta la cintura y más cerca. Y si en esta conversación ya se
    /// ha levantado: el sitio que ocupó no se devuelve, o al callarse se movería lo que se está leyendo.
    levantada: f32,
    guarda_sitio: Option<u64>,
    /// Cómo lleva el cuerpo lo que dice en el bocadillo.
    compas: Compas,
    /// De qué conversación, y hasta qué mensaje ha mirado: lo que ya estaba no se dice.
    de_que: Option<u64>,
    vistos: usize,
    /// El reloj de la letra, y cuándo salió la última.
    letra: Option<f64>,
    salio: f64,
    /// Lo que hay pintado deja parte de una respuesta sin enseñar.
    esconde: Cell<bool>,
    /// La boca del bocadillo: la de la conversación la lleva `habla`.
    boca: Boca,
    /// Cómo le sienta la conversación, y si va de algo delicado: entonces ni prendas, ni saltos, ni ocurrencias.
    sentido: Option<Sentido>,
    delicada: bool,
    /// De qué mensaje lo ha sabido leyéndolo, y cuántos más puede escribir la persona de otra cosa antes de darlo por pasado.
    triste: Option<usize>,
    aun: u8,
}

impl Default for Undine {
    fn default() -> Self {
        let pose = Gesto::Quieta.pose().piezas();
        Self {
            tiempo: Live::new(0.0),
            sale: 1.0,
            puntos: Pixels::from_rgba(1, 1, vec![0, 0, 0, 255]),
            pizarra: RefCell::new(None),
            de_paso: false,
            parpado: pose[PARPADO],
            va: pose.map(|p| [p, 0.0]),
            pelo: [[0.0; 2]; 2],
            gesto: Gesto::Quieta,
            lleva: 0.0,
            descanso: 0.0,
            parpadeo: 3.0,
            azar: 0x9e37_79b9,
            gotas: 0.0,
            antes: None,
            contada: None,
            sitio: Cell::new(None),
            puntero: None,
            atenta: 0.0,
            lista: Cell::new(false),
            fijo: None,
            humor: None,
            manda: None,
            faena: (0, Faena::RONDA[0].dura()),
            usa: None,
            adorno: Adorno::Nada,
            ojos: Ojos::Suyos,
            puesto: 0.0,
            bota: 0.0,
            tiembla: 0.0,
            poder: 0.0,
            pirueta: 0.0,
            racha: 0.0,
            toques: 0,
            dicho: None,
            propone: None,
            espera_al_mar: false,
            rato: None,
            ocio: OCIO,
            ultimo: None,
            ambiente: Ambiente::default(),
            hunde: false,
            aparta: false,
            sube: false,
            cede: 0.0,
            asomada: Cell::new(false),
            debajo: false,
            corre: false,
            corrida: f64::NEG_INFINITY,
            desde: None,
            memoria: Memoria::default(),
            idea: usize::MAX,
            oido: None,
            hallada: None,
            apretada: false,
            fallada: false,
            cupo: 0,
            donde: None,
            vuelo: None,
            ve: Live::new(1.0),
            con_letra: false,
            panel: [0.0; 2],
            en_calma: None,
            a_la_vista: false,
            oscuro: Cell::new(None),
            foto: None,
            cola: Cola::default(),
            recuento: Recuento::default(),
            enchufes: Enchufes::default(),
            oye: None,
            oye_pedido: false,
            escribe: borrador::Lectura::default(),
            costumbres: costumbres::Costumbres::default(),
            repasa: 0.0,
            arrastre: None,
            viene: None,
            dichas: VecDeque::new(),
            chispa: chispa::Chispa::default(),
            fondo: Fondo::default(),
            fondo_antes: [0.0; 3],
            percha: Percha::default(),
            oficio: None,
            reloj: 0.0,
            habla: None,
            levantada: 0.0,
            guarda_sitio: None,
            compas: Compas::default(),
            de_que: None,
            vistos: 0,
            letra: None,
            salio: 0.0,
            esconde: Cell::new(false),
            boca: Boca::default(),
            sentido: None,
            delicada: false,
            triste: None,
            aun: 0,
        }
    }
}

impl Undine {
    /// Empieza otra vista: nadie la ha puesto todavía. `lista`, si ya se puede dibujar.
    pub(crate) fn otra_vista(&self, lista: bool) {
        self.lista.set(lista);
        self.sitio.set(None);
        self.asomada.set(false);
    }

    /// Asoma por detrás de donde se escribe, justo encima de la conversación.
    pub(crate) fn se_asoma(&self) {
        self.asomada.set(true);
    }

    /// Se ha movido la conversación; `debajo`, si queda algo que ella tapa.
    pub(crate) fn se_corre(&mut self, debajo: bool) {
        (self.corre, self.debajo) = (true, debajo);
    }

    /// Está bajo el agua del todo: donde se la veía, se lee.
    pub(crate) fn sumergida(&self) -> bool {
        self.aparta && self.ve.get() <= 0.0
    }

    /// Cuánto de su sitio es ya de la conversación, de 0 a 1.
    /// Cuánto se ha levantado para hablar.
    pub(crate) fn en_pie(&self) -> f32 {
        trazo::suave(0.0, 1.0, self.levantada)
    }

    /// Se la dibuja en grande.
    pub(crate) fn se_levanta(&self) -> bool {
        self.levantada > 0.0
    }

    /// Lo que tiene suyo encima de donde se escribe, de 0, asomada, a 1, en pie.
    pub(crate) fn sitio_suyo(&self) -> f32 {
        if self.guarda_sitio.is_some() && self.guarda_sitio == self.de_que {
            1.0
        } else {
            self.en_pie()
        }
    }

    pub(crate) fn cede(&self) -> f32 {
        self.cede
    }

    /// Va al ritmo de la pantalla: está haciendo algo o acaba de hacerlo.
    pub fn despierta(&self) -> bool {
        self.descanso < VIGILIA
    }

    /// Se queda en un gesto, ya puesta: para las escenas.
    pub fn fijar(&mut self, gesto: Gesto) {
        self.fijo = Some(gesto);
        self.gesto = gesto;
        let pose = gesto.pose().piezas();
        self.va = pose.map(|p| [p, 0.0]);
        self.gotas = if gesto == Gesto::Consigue { 0.35 } else { 0.0 };
        self.parpado = pose[PARPADO];
        self.dibujar();
    }

    /// Se queda con un humor, ya puesto y diciendo lo suyo: para las escenas.
    pub fn fijar_humor(&mut self, texto: &str) {
        self.fijar(Gesto::Quieta);
        if let Some(e) = siente::de_texto(texto) {
            self.fijar_emocion(e);
            self.decir(dichos::al_oir(e)[0], None, Ritmo::de(e));
            if let Some(d) = &mut self.dicho {
                d.quieto();
            }
            self.dibujar();
        }
    }

    /// Se queda con esa prenda, por su nombre en Ajustes: para las escenas.
    pub fn fijar_traje(&mut self, id: &str) {
        self.fijar(Gesto::Quieta);
        let suya = vestuario::PRENDAS.iter().find(|(suyo, ..)| *suyo == id);
        self.percha.quiere = suya.and_then(|(.., t)| *t).unwrap_or_default();
        self.vestir_ya();
        self.dibujar();
    }

    /// Se queda mirando algo que se arrastra, con ese nombre: para las escenas.
    pub fn fijar_arrastre(&mut self, nombre: &str) {
        let que = Arrastrado::de(&[PathBuf::from(nombre)]);
        self.fijar_emocion(que.cara());
        self.arrastre = Some(que);
    }

    /// Se queda preguntando por lo que se acaba de ver: para las escenas.
    pub fn fijar_vuelta(&mut self, titulo: &str) {
        let mut recuento = Recuento::default();
        recuento.suma(Cosa::Visto, 1, Some(titulo.to_owned()));
        let r = Suceso::Vuelve(recuento).reaccion();
        self.fijar_diciendo(&r.decir(r.frases[0]), r.caras[0], r.accion);
    }

    /// Se queda proponiendo algo que se bajó hace un mes: para las escenas.
    pub fn fijar_ocurrencia(&mut self, titulo: &str) {
        let titulo = iniciativa::corto(titulo);
        let texto = undaload_idioma::rotulo(dichos::OLVIDADA[0]).replace("{n}", "31");
        let accion = Accion::Abrir(0, titulo.clone());
        self.fijar_diciendo(
            &texto.replace("{t}", &titulo),
            Emocion::Curiosa,
            Some(accion),
        );
    }

    fn fijar_diciendo(&mut self, texto: &str, e: Emocion, accion: Option<Accion>) {
        self.fijar_emocion(e);
        self.decir(texto, accion, Ritmo::de(e));
        if let Some(d) = &mut self.dicho {
            d.quieto();
        }
    }

    /// Se queda sintiendo eso, sin decir nada.
    fn fijar_emocion(&mut self, e: Emocion) {
        self.fijar(Gesto::Quieta);
        self.humor = Some(Humor {
            emocion: e,
            queda: f32::INFINITY,
            lleva: 0.0,
            fuerza: Fuerza::Normal,
            de_oidas: false,
        });
        self.vestir_ya();
        self.dibujar();
    }

    /// Se queda diciendo que no cabe: para las escenas.
    pub fn fijar_dicho_sin_sitio(&mut self) {
        self.fijar(Gesto::NoPuede);
        self.decir(dichos::NO_QUEPO, None, Ritmo::Cae);
        if let Some(d) = &mut self.dicho {
            d.quieto();
        }
    }

    /// Se queda en una de sus faenas, con lo que lleva ya puesto: para las escenas.
    pub fn fijar_faena(&mut self, cual: usize) {
        self.fijar(Gesto::Trabaja);
        self.faena = (cual % Faena::RONDA.len(), f32::INFINITY);
        self.vestir_ya();
        self.dibujar();
    }

    /// La dibuja como está, si alguien la ha puesto.
    fn dibujar(&self) {
        if let Some(p) = &mut *self.pizarra.borrow_mut() {
            self.dibujar_en(p);
        }
    }

    fn dibujar_en(&self, p: &mut Pizarra) {
        let mut pose = self.va.map(|[donde, _]| donde);
        pose[PARPADO] = self.parpado;
        pose[CABEZA] += self.al_hablar().ladea(self.brio());
        let mut momento = self.momento();
        // La pirueta: una vuelta entera sobre su eje, alzándose un poco.
        if self.pirueta > 0.0 {
            let s = trazo::suave(0.0, 1.0, self.pirueta);
            momento.camara.vuelta = (std::f32::consts::TAU * s).cos();
            momento.camara.en = [0.0, -0.10 * (std::f32::consts::PI * s).sin()];
        }
        if p.medida.0 == Encuadre::Busto {
            momento.mar = figura::MAR_AL_PECHO;
        }
        figura::dibujar(&mut p.trazo, &Pose::de(pose), &momento);
        if p.medida.0 == Encuadre::Busto {
            p.trazo.deshacer_bordes();
        }
        let (ancho, alto, puntos) = p.trazo.imagen();
        self.puntos.set(ancho, alto, puntos);
    }

    fn momento(&self) -> Momento {
        // Lo que se pone sale pasándose un poco de grande.
        let s = self.puesto;
        let puesto = s * (1.0 + 0.9 * (1.0 - s) * s * 2.0);
        let cara = self.al_hablar();
        let sale = if self.levantada > 0.0 {
            self.sale.min(ASOMADA + (1.0 - ASOMADA) * self.en_pie())
        } else {
            self.sale
        };
        Momento {
            t: self.tiempo.get(),
            sale,
            pelo: self.pelo.map(|[donde, _]| donde),
            gotas: if self.delicada { 0.0 } else { self.gotas },
            ojos: self.ojos,
            adorno: self.adorno,
            puesto,
            bota: self.bota,
            tiembla: self.tiembla,
            poder: self.poder,
            traje: self.percha.puesto,
            vestido: self.percha.cuanto,
            peso: self.fondo.cuerpo.peso,
            encoge: self.fondo.cuerpo.encoge + cara.encoge(self.brio()),
            aliento: self.fondo.aliento,
            rubor: self.fondo.cuerpo.rubor,
            signo: self.fondo.cuerpo.signo,
            signo_sale: self.fondo.cuerpo.sale,
            manos: self.fondo.cuerpo.manos,
            brillo: self.fondo.cuerpo.brillo,
            guina: self.fondo.cuerpo.guina,
            boca: [cara.boca.abre * cara.fuerza, cara.boca.redonda],
            habla: cara.fuerza,
            ..Momento::QUIETO
        }
    }

    /// Cómo tiene que estar ahora: por lo que siente, por lo que hace, o por lo que pasa.
    fn aire(&self) -> Aire {
        if let Some(aire) = self.manda {
            return aire;
        }
        let de_gesto = |adorno: Adorno| Aire {
            pose: self.gesto.pose(),
            ojos: Ojos::Suyos,
            adorno,
            bota: 0.0,
            tiembla: 0.0,
        };
        if self.delicada {
            return self.en_serio();
        }
        match (self.gesto, self.humor) {
            // Lo que espera respuesta o acaba de salir mal no se tapa con una mueca.
            (Gesto::Pregunta | Gesto::NoPuede, _) => de_gesto(Adorno::Nada),
            (_, Some(h)) => h.aire(),
            // Lo que cuenta lo cuenta como le sienta, y deja lo que tenga en las manos.
            (Gesto::Trabaja | Gesto::Piensa | Gesto::Quieta, None) if self.hablando() => Aire {
                pose: self.con_lo_que_siente(HABLANDO, 1.0),
                ..de_gesto(Adorno::Nada)
            },
            (Gesto::Quieta, None) if self.sentido.is_some() => Aire {
                pose: self.con_lo_que_siente(
                    Pose {
                        gota: 0.0,
                        ..Pose::QUIETA
                    },
                    1.0,
                ),
                ..de_gesto(Adorno::Nada)
            },
            // Escuchando, la postura es de escuchar y la cara, de lo que se habla.
            (Gesto::Escucha, None) if self.sentido.is_some() => {
                let pose = self.gesto.pose();
                let suya = self.con_lo_que_siente(pose, 0.8);
                Aire {
                    pose: Pose {
                        cejas: suya.cejas,
                        sonrie: suya.sonrie,
                        parpado: suya.parpado.max(0.6),
                        ..pose
                    },
                    ..de_gesto(Adorno::Nada)
                }
            }
            (Gesto::Trabaja | Gesto::Piensa, None)
                if self.fijo != Some(self.gesto) || self.faena.1.is_infinite() =>
            {
                match self.usa {
                    // Si tarda, se queda con la esperanza.
                    Some((_, lleva)) if lleva > TARDA_EN_SALIR => Faena::CruzaLosDedos,
                    Some((cual, _)) => cual,
                    None => Faena::RONDA[self.faena.0],
                }
                .aire()
            }
            (Gesto::Consigue, None) => Aire {
                bota: 0.7,
                ..de_gesto(Adorno::Estrellas)
            },
            (Gesto::Duerme, None) if self.lleva > SUENA => de_gesto(Adorno::Sueño),
            (Gesto::Quieta, None) if self.rato.is_some() => {
                let r = self.rato.expect("acaba de mirarse");
                let pasos = r.cual.pasos();
                pasos[r.paso.min(pasos.len() - 1)].aire
            }
            (Gesto::Quieta, None) => self.fondo.postura().map_or_else(
                || de_gesto(Adorno::Nada),
                |(pose, cuerpo)| Aire {
                    pose,
                    tiembla: cuerpo.tiembla,
                    ..de_gesto(Adorno::Nada)
                },
            ),
            _ => de_gesto(Adorno::Nada),
        }
    }

    /// Con algo delicado escucha: sin objetos ni sonrisa, haga lo que haga.
    fn en_serio(&self) -> Aire {
        let base = match self.gesto {
            Gesto::Pregunta | Gesto::Escucha => self.gesto.pose(),
            _ => HABLANDO,
        };
        let suya = self.con_lo_que_siente(base, 1.0);
        Aire {
            pose: Pose {
                sonrie: suya.sonrie.min(0.05),
                abre: 0.0,
                cejas: suya.cejas.min(-0.75),
                gota: 0.0,
                duda: 0.0,
                burbuja: 0.0,
                bola: 0.0,
                ..suya
            },
            ojos: Ojos::Suyos,
            adorno: Adorno::Nada,
            bota: 0.0,
            tiembla: 0.0,
        }
    }

    /// Acaba de leer algo delicado, o se lo ha dicho el modelo: deja lo que tuviera y se pone a escuchar.
    fn ponerse_seria(&mut self) {
        /// Lo que puede escribir la persona de otra cosa sin que se dé por pasado.
        const AUN: u8 = 3;
        (self.delicada, self.aun) = (true, AUN);
        (self.humor, self.dicho, self.usa, self.propone) = (None, None, None, None);
        (self.pirueta, self.gotas) = (0.0, 0.0);
        self.dejar_el_rato();
        let ya = [Animo::Tierna, Animo::Apenada, Animo::Acompana];
        if self.sentido.is_none_or(|s| !ya.contains(&s.animo)) {
            self.sentido = Sentido::de("ternura", "normal").map(|(s, _)| s);
        }
    }

    /// Se pone lo que toca sin esperar.
    fn vestir_ya(&mut self) {
        let a = self.aire();
        self.poner_aire(&a);
    }

    fn poner_aire(&mut self, a: &Aire) {
        let pose = a.pose.piezas();
        self.va = pose.map(|p| [p, 0.0]);
        self.parpado = pose[PARPADO];
        (self.adorno, self.ojos, self.bota, self.tiembla) = (a.adorno, a.ojos, a.bota, a.tiembla);
        self.puesto = 1.0;
        self.percha.ya(self.adorno);
    }

    /// Se quita lo que lleva y se pone lo que toca: nunca dos cosas a la vez.
    fn vestir(&mut self, dt: f32) {
        let a = self.aire();
        if (self.adorno, self.ojos) == (a.adorno, a.ojos) {
            self.puesto = (self.puesto + dt * 3.4).min(1.0);
        } else {
            let sin_nada = self.adorno == Adorno::Nada && self.ojos == Ojos::Suyos;
            self.puesto -= dt * 7.0;
            if self.puesto <= 0.0 || sin_nada {
                (self.adorno, self.ojos, self.puesto) = (a.adorno, a.ojos, 0.0);
            }
        }
        let paso = 1.0 - (-dt * 6.0).exp();
        self.bota += (a.bota - self.bota) * paso;
        self.tiembla += (a.tiembla - self.tiembla) * paso;
        self.percha.vestir(self.adorno, dt);
    }

    fn uno_de<T: Copy>(&mut self, de: &[T]) -> T {
        let i = (self.al_azar() * de.len() as f32) as usize;
        de[i.min(de.len() - 1)]
    }

    /// Una de esas frases que no haya dicho hace poco. Si ya las ha dicho todas, la que hace más.
    fn fresca(&mut self, de: &[&'static str]) -> &'static str {
        let mut azar = self.azar;
        let mut elige = |n: usize| {
            azar = otro_azar(azar);
            azar as usize % n.max(1)
        };
        let frase = self
            .costumbres
            .una(de, crate::consultor::ahora(), &mut elige);
        self.azar = azar;
        frase
    }

    fn decir(&mut self, texto: &str, idea: Option<Accion>, ritmo: Ritmo) {
        if self.delicada {
            // Ni dichos de espera, ni ocurrencias: lo que tenga que decir lo dice contestando.
            return;
        }
        let texto = &*undaload_idioma::rotulo(texto); // Dos veces seguidas lo mismo suena a máquina.
        if self.dicho.as_ref().is_none_or(|d| d.texto != texto) {
            self.propone = None;
            self.dicho = Some(Dicho::nuevo(texto, idea, ritmo));
            self.dichas.push_back(texto.to_owned());
            if self.dichas.len() > RECUERDA {
                self.dichas.pop_front();
            }
        }
    }

    fn sentir(&mut self, emocion: Emocion, queda: f32) {
        self.sentir_con(emocion, queda, Fuerza::Normal);
    }

    fn sentir_con(&mut self, emocion: Emocion, queda: f32, fuerza: Fuerza) {
        if self.delicada {
            return;
        }
        self.humor = Some(Humor {
            emocion,
            queda,
            lleva: 0.0,
            fuerza,
            de_oidas: false,
        });
        self.descanso = 0.0;
        self.dejar_el_rato();
    }

    /// Deja lo que estuviera haciendo por su cuenta.
    fn dejar_el_rato(&mut self) {
        self.rato = None;
        self.hunde = false;
        self.ocio = OCIO + 9.0 * self.al_azar();
    }

    /// Empieza un paso de un rato, con lo que pase en él.
    fn empezar_paso(&mut self, cual: Rato, paso: usize) {
        let pasos = cual.pasos();
        let Some(p) = pasos.get(paso).copied() else {
            self.ultimo = Some(cual);
            self.dejar_el_rato();
            return;
        };
        self.rato = Some(Ratito {
            cual,
            paso,
            queda: p.dura,
        });
        self.hunde = p.hace == Hace::Hunde;
        match p.hace {
            Hace::Salpica => self.gotas = f32::EPSILON,
            Hace::Gira => self.pirueta = f32::EPSILON,
            Hace::Hunde | Hace::Nada => {}
        }
        if !p.dice.is_empty() {
            self.decir(p.dice, None, Ritmo::Flota);
        }
    }

    /// Cuando nadie le pide nada, se entretiene: un rato, un descanso, otro rato. Con lo que haya alrededor.
    fn entretenerse(&mut self, dt: f32) {
        // Con algo de lo que se ha hablado todavía encima no se pone a jugar.
        if self.gesto != Gesto::Quieta
            || self.humor.is_some()
            || self.sentido.is_some()
            || self.delicada
            || self.habla.is_some()
            || self.vuelo.is_some()
            || self.fijo.is_some()
        {
            if self.rato.is_some() && self.fijo.is_none() {
                self.dejar_el_rato();
            }
            return;
        }
        if let Some(r) = &mut self.rato {
            r.queda -= dt;
            if r.queda <= 0.0 {
                let (cual, paso) = (r.cual, r.paso + 1);
                self.empezar_paso(cual, paso);
            }
            return;
        }
        self.ocio -= dt;
        if self.ocio > 0.0 || self.dicho.is_some() {
            return;
        }
        let hora = crate::formato::hora_del_dia();
        let valen: Vec<Rato> = Rato::TODOS
            .into_iter()
            .filter(|r| r.pega(hora, self.ambiente) && Some(*r) != self.ultimo)
            .collect();
        let cual = self.uno_de(&valen);
        self.empezar_paso(cual, 0);
    }

    /// Se le ha ocurrido algo.
    fn soltar(&mut self, o: Ocurrencia) {
        self.sentir_con(o.emocion, HALLA + 1.0, o.fuerza);
        if o.fuerza != Fuerza::Apenas {
            self.gotas = f32::EPSILON;
        }
        if o.fuerza == Fuerza::Mucho {
            self.pirueta = f32::EPSILON;
        }
        self.decir(&o.texto, o.accion, Ritmo::de(o.emocion));
        if let Some((clase, cual)) = &o.propone {
            let ahora = crate::consultor::ahora();
            self.costumbres
                .propuesta(clase, cual, Contesta::Hecha, ahora);
        }
        self.propone = o.propone;
        self.cola.descansar();
    }

    /// Una idea que no sea la de antes.
    fn otra_idea(&mut self) -> (&'static str, &'static str, Emocion) {
        let n = dichos::IDEAS.len();
        let mut i = (self.al_azar() * n as f32) as usize % n;
        if i == self.idea {
            i = (i + 1) % n;
        }
        self.idea = i;
        dichos::IDEAS[i]
    }

    /// Le ha llegado lo que se pide.
    fn oir(&mut self, emocion: Emocion) {
        self.sentir(emocion, SIENTE);
        if let Some(h) = &mut self.humor {
            h.de_oidas = true;
        }
        let dice = self.fresca(dichos::al_oir(emocion));
        self.decir(dice, None, Ritmo::de(emocion));
        self.faena = (0, Faena::RONDA[0].dura());
    }

    /// La persona la ha tocado: salpica y se alegra. A ratos propone algo que buscar; si no paran, se marea.
    pub fn tocar(&mut self) {
        let dormia = self.gesto == Gesto::Duerme;
        self.descanso = 0.0;
        self.memoria.callar();
        self.racha += 1.0;
        self.toques += 1;
        if self.vuelo.is_some() {
            return;
        }
        self.gotas = f32::EPSILON;
        self.poder = f32::EPSILON;
        if self.racha > MAREA {
            self.racha = 0.0;
            self.pirueta = f32::EPSILON;
            self.sentir(Emocion::Mareo, 4.0);
            let dice = self.fresca(dichos::al_oir(Emocion::Mareo));
            self.decir(dice, None, Ritmo::Gira);
            return;
        }
        if matches!(self.gesto, Gesto::Trabaja | Gesto::Piensa) {
            let dice = self.fresca(&dichos::OCUPADA);
            self.decir(dice, None, Ritmo::Bota);
            return;
        }
        if matches!(self.gesto, Gesto::Pregunta | Gesto::NoPuede) {
            return;
        }
        if dormia {
            self.sentir(Emocion::Sorpresa, 2.6);
            let dice = self.fresca(&dichos::DESPIERTA);
            self.decir(dice, None, Ritmo::Bota);
            return;
        }
        if self.racha > HARTA {
            self.sentir(Emocion::Enfado, 3.0);
            let dice = self.fresca(dichos::al_oir(Emocion::Enfado));
            self.decir(dice, None, Ritmo::Late);
            return;
        }
        // Una de cada dos, una idea.
        if self.toques.is_multiple_of(2) {
            let (dice, idea, emocion) = self.otra_idea();
            self.sentir(emocion, 7.0);
            self.decir(
                dice,
                Some(Accion::Escribir(idea.to_owned())),
                Ritmo::de(emocion),
            );
            return;
        }
        let emocion = self.uno_de(&[
            Emocion::Contenta,
            Emocion::Risa,
            Emocion::Magia,
            Emocion::Asombro,
            Emocion::Rubor,
            Emocion::Musica,
            Emocion::Complice,
            Emocion::Sorpresa,
            Emocion::Fiesta,
            Emocion::Anime,
            Emocion::Baile,
            Emocion::Orgullo,
            Emocion::Curiosa,
            Emocion::Verano,
            Emocion::Heroina,
            Emocion::Dinosaurio,
        ]);
        if matches!(emocion, Emocion::Contenta | Emocion::Magia | Emocion::Baile) {
            self.pirueta = f32::EPSILON;
        }
        self.sentir(emocion, 3.4);
        let dice = match emocion {
            Emocion::Rubor | Emocion::Risa => dichos::TOCADA[0],
            // Lo que se pone lo cuenta ella; con lo demás, un chapuzón.
            _ if self.al_azar() < 0.6 => self.fresca(dichos::al_oir(emocion)),
            _ => self.fresca(&dichos::TOCADA[1..]),
        };
        self.decir(dice, None, Ritmo::de(emocion));
    }

    /// Está en `caja`, en la ventana. Si estaba en otro sitio, va nadando.
    fn colocar(&mut self, encuadre: Encuadre, caja: [f32; 4]) {
        let nuevo = Sitio { encuadre, caja };
        let Some(antes) = self.donde.replace(nuevo) else {
            return;
        };
        let centro = [0.0, 0.2];
        let (de, a) = (antes.de(centro), nuevo.de(centro));
        // Sin moverse de verdad (la ventana que cambia de medida), o sin animación, está allí y ya.
        if (a[0] - de[0]).hypot(a[1] - de[1]) < 90.0 || self.antes.is_none() || self.fijo.is_some()
        {
            return;
        }
        let (de, sale, viene) = match &self.vuelo {
            // Se da la vuelta a medio camino: sigue desde donde está.
            Some(v) => {
                let c = v.viaje.camara(v.u);
                let u = UNIDAD_DEL_VUELO;
                let en = [v.caja[0] + c.en[0] * u, v.caja[1] + c.en[1] * u];
                (en, c.tamano, (v.viaje.nada(v.u) > 0.5).then_some(c.giro))
            }
            None => (de, antes.unidad() / UNIDAD_DEL_VUELO, None),
        };
        self.zarpar(de, sale, a, nuevo.unidad() / UNIDAD_DEL_VUELO, viene);
    }

    fn zarpar(&mut self, de: P, sale: f32, a: P, llega: f32, viene: Option<f32>) {
        let u = UNIDAD_DEL_VUELO;
        let [de, a] = [de, a].map(|[x, y]| [x / u, y / u]);
        let en_ventana = Viaje {
            de,
            a,
            sale,
            llega,
            viene,
        };
        let (min, max) = en_ventana.ocupa();
        // En puntos enteros: la rejilla no baila.
        let caja = [
            (min[0] * u).floor().max(0.0),
            (min[1] * u).floor().max(0.0),
            ((max[0] - min[0]) * u).ceil(),
            ((max[1] - min[1]) * u).ceil(),
        ];
        let lleva = |[x, y]: P| [x - caja[0] / u, y - caja[1] / u];
        let (columnas, filas) = (
            (caja[2] / LADO_DEL_VUELO).ceil() as usize,
            (caja[3] / LADO_DEL_VUELO).ceil() as usize,
        );
        // Lo que acaba de decir lo dice al llegar; lo de antes se queda atrás.
        if self.dicho.as_mut().is_some_and(|d| !d.otra_vez()) {
            self.dicho = None;
        }
        self.ve.set(0.0);
        self.vuelo = Some(Vuelo {
            viaje: Viaje {
                de: lleva(de),
                a: lleva(a),
                ..en_ventana
            },
            u: 0.0,
            caja,
            lado: LADO_DEL_VUELO,
            trazo: Trazo::nuevo(columnas, filas, LADO_DEL_VUELO / u, [0.0; 2]),
            puntos: Pixels::from_rgba(1, 1, vec![0, 0, 0, 255]),
            eje: Live::new(0.0),
            amanecer: Live::new(0.0),
            ve: Live::new(1.0),
            se_lee: RefCell::default(),
            cuando: f64::MIN,
        });
        self.dibujar_vuelo(f64::MAX);
    }

    /// Nada un poco más. Al llegar se funde con su dibujo de siempre.
    fn nadar(&mut self, dt: f32, ahora: f64) {
        let Some(v) = &mut self.vuelo else {
            return;
        };
        v.u += dt / NADO;
        if v.u >= 1.0 {
            let pasa = ((v.u - 1.0) * NADO / FUNDE).min(1.0);
            v.ve.set(1.0 - pasa);
            self.ve.set(pasa);
            if pasa >= 1.0 {
                self.vuelo = None;
            }
            return;
        }
        self.dibujar_vuelo(ahora);
    }

    fn dibujar_vuelo(&mut self, ahora: f64) {
        let mut pose = self.va.map(|[donde, _]| donde);
        pose[PARPADO] = self.parpado;
        let momento = self.momento();
        let Some(v) = &mut self.vuelo else {
            return;
        };
        if ahora - v.cuando < DIBUJO {
            return;
        }
        v.cuando = ahora.min(1e300);
        if ahora == f64::MAX {
            v.cuando = f64::MIN;
        }
        let u = v.u.min(1.0);
        let camara = v.viaje.camara(u);
        let nada = v.viaje.nada(u);
        let pose = Pose {
            gota: 0.0,
            sonrie: pose_alegre(pose, nada),
            mira: v.viaje.mira(u),
            ..Pose::de(pose)
        };
        let momento = Momento {
            nada,
            brazada: v.viaje.brazada(u),
            dobla: [0.07, 0.05].map(|hace| v.viaje.dobla(u, hace)),
            camara,
            sale: 1.0,
            adorno: Adorno::Nada,
            ojos: Ojos::Suyos,
            // Las manoplas y la bolsa estorban para nadar.
            vestido: match momento.traje {
                Traje::Abrigo | Traje::Cartera => 0.0,
                _ => momento.vestido,
            },
            ..momento
        };
        figura::dibujar(&mut v.trazo, &pose, &momento);
        v.viaje.estela(&mut v.trazo, u, momento.t);
        let (ancho, alto, mut puntos) = v.trazo.imagen();
        for donde in v.se_lee.get_mut().iter() {
            apagar(
                &mut puntos,
                ancho as usize,
                v.lado,
                [v.caja[0], v.caja[1]],
                *donde,
            );
        }
        v.puntos.set(ancho, alto, puntos);
        let unidad = v.lado / UNIDAD_DEL_VUELO;
        v.eje.set(camara.en[0] / unidad);
        v.amanecer
            .set(1.16 / Encuadre::Entera.marco()[2] * unidad / camara.tamano);
    }

    /// Se va a ver a esa medida: si no es la de antes, se dibuja ya.
    fn poner(&self, encuadre: Encuadre, alto: f32, lado: f32) {
        let medida = (encuadre, (alto * 2.0) as u32);
        let mut pizarra = self.pizarra.borrow_mut();
        if pizarra.as_ref().is_some_and(|p| p.medida == medida) {
            return;
        }
        let [x, y, _, suyo] = encuadre.marco();
        let unidad = suyo / alto;
        let mut nueva = Pizarra {
            medida,
            trazo: Trazo::nuevo(
                (encuadre.ancho(alto) / lado).ceil() as usize,
                (alto / lado).ceil() as usize,
                lado * unidad,
                [x, y],
            ),
            cuando: f64::MIN,
        };
        self.dibujar_en(&mut nueva);
        *pizarra = Some(nueva);
    }

    fn al_azar(&mut self) -> f32 {
        self.azar = otro_azar(self.azar);
        (self.azar >> 8) as f32 / 16_777_216.0
    }

    /// Decide el gesto: el que toca, salvo que se esté alegrando o sintiéndolo.
    fn decidir(&mut self, toca: Gesto, tarea: Option<(u64, bool)>) {
        if let Some(fijo) = self.fijo {
            self.gesto = fijo;
            return;
        }
        let trabajaba = matches!(self.gesto, Gesto::Trabaja | Gesto::Piensa | Gesto::Pregunta);
        let acaba = tarea.filter(|_| tarea != self.contada);
        self.contada = tarea;
        let nuevo = match (toca, self.gesto) {
            (Gesto::Quieta | Gesto::Escucha, _) if trabajaba && acaba.is_some() => {
                if acaba.is_some_and(|(_, bien)| bien) {
                    Gesto::Consigue
                } else {
                    Gesto::NoPuede
                }
            }
            (Gesto::Quieta, Gesto::Consigue) if self.lleva < ALEGRIA => Gesto::Consigue,
            (Gesto::Quieta, Gesto::NoPuede) if self.lleva < PENA => Gesto::NoPuede,
            (Gesto::Quieta, _) if self.descanso > SUENO => Gesto::Duerme,
            (toca, _) => toca,
        };
        if nuevo != self.gesto {
            self.gesto = nuevo;
            self.lleva = 0.0;
            if nuevo != Gesto::Duerme {
                self.descanso = 0.0;
            }
            if matches!(nuevo, Gesto::Consigue | Gesto::NoPuede) {
                self.fondo
                    .apuntar(self.antes.unwrap_or_default(), nuevo == Gesto::Consigue);
            }
            if nuevo == Gesto::Consigue {
                self.gotas = f32::EPSILON;
                let como = self.uno_de(&[
                    Emocion::Contenta,
                    Emocion::Fiesta,
                    Emocion::Orgullo,
                    Emocion::Animo,
                ]);
                self.sentir(como, ALEGRIA);
            }
        }
        // Esperar a que haya memoria puede ser largo: moverse sin parar gasta justo lo que falta.
        if !matches!(toca, Gesto::Quieta | Gesto::NoPuede) {
            self.descanso = 0.0;
        }
    }

    /// Mueve cada pieza hacia su sitio, con muelles que no rebotan: un gesto a medias pasa al siguiente sin salto.
    fn mover(&mut self, dt: f32) {
        let mut meta = self.aire().pose.piezas();
        let t = self.tiempo.get();
        if meta[BOLA] > 0.5 {
            // Las manos dan vueltas al agua.
            let (s, c) = (t * 3.6).sin_cos();
            for (i, k) in [(10, c), (11, s), (14, -c), (15, -s)] {
                meta[i] += 0.022 * k;
            }
        }
        self.acompanar(&mut meta);
        if self.adorno == Adorno::Ordenador {
            // Teclea, a rachas, y lee de lado a lado.
            let racha = (t * 0.9).sin().max(0.0);
            meta[11] += 0.05 * racha * (t * 17.0).sin();
            meta[15] += 0.05 * racha * (t * 19.0).cos();
            meta[MIRA] = 0.5 * (t * 1.7).sin();
        }
        // Sigue al puntero mientras se mueve, si no está a lo suyo.
        if let (true, Some([px, py]), Some([x, y]), Gesto::Quieta | Gesto::Pregunta) = (
            self.atenta > 0.0 && self.vuelo.is_none(),
            self.puntero,
            self.sitio.get(),
            self.gesto,
        ) {
            let (dx, dy) = (px - x, py - y);
            let lejos = dx.hypot(dy).max(140.0);
            meta[MIRA] = 1.1 * dx / lejos;
            meta[MIRA + 1] = 1.1 * dy / lejos;
            meta[VUELVE] = 0.9 * dx / lejos;
            meta[CABEZA] += 0.05 * dx / lejos;
        }
        for (i, [donde, prisa]) in self.va.iter_mut().enumerate() {
            let f = std::f32::consts::TAU * PRISA[i];
            let lejos = *donde - meta[i];
            let empuje = *prisa + f * lejos;
            let queda = (-f * dt).exp();
            *donde = meta[i] + (lejos + empuje * dt) * queda;
            *prisa = (*prisa - f * empuje * dt) * queda;
        }
        // Tira del pelo lo que gira la cabeza y lo que sube y baja el cuerpo.
        let (cara, brio) = (self.al_hablar(), self.brio());
        let ahora = [self.fondo.cuerpo.peso, cara.ladea(brio), cara.encoge(brio)];
        let antes = std::mem::replace(&mut self.fondo_antes, ahora);
        let [peso, ladea, encoge] = std::array::from_fn(|i| (ahora[i] - antes[i]) / dt.max(0.001));
        let gira = self.va[CABEZA][1] + 0.12 * self.va[VUELVE][1] + 0.46 * peso + ladea;
        let tiron = [-0.11 * gira, 0.045 * gira.abs() - TIRA_EL_BOTE * encoge];
        figura::mecer_el_pelo(&mut self.pelo, tiron, dt);
    }

    /// Avanza hasta `ahora`. Sin nadie que la mire, o si algo pide `calma`, no hace nada. Devuelve si hace falta
    /// otro fotograma.
    #[must_use]
    pub fn avanzar(
        &mut self,
        ahora: f64,
        visible: bool,
        calma: bool,
        toca: Gesto,
        tarea: Option<(u64, bool)>,
        puntero: Option<[f32; 2]>,
    ) -> bool {
        if !visible || self.sitio.get().is_none() {
            self.antes = None;
            self.contada = tarea;
            // Al volver no viene nadando de donde estuvo.
            if self.donde.take().is_some() {
                (self.vuelo, self.dicho) = (None, None);
            }
            if self.aparta || self.sube {
                (self.aparta, self.sube, self.sale) = (false, false, 1.0);
            }
            self.cede = 0.0;
            self.ve.set(1.0);
            return false;
        }
        // Mientras no se puede dibujar tampoco se mueve, pero a quien la toca le contesta.
        if calma || !self.lista.get() {
            // Quieta en su gesto: dice lo mismo sin moverse.
            let antes = (self.gesto, self.humor.map(|h| h.emocion));
            if self.vuelo.take().is_some() {
                self.ve.set(1.0);
            }
            self.dejar_el_rato();
            let dt = self
                .en_calma
                .replace(ahora)
                .map_or(0.0, |antes| (ahora - antes).clamp(0.0, 1.0)) as f32;
            if self.sale < 1.0 && !self.sumergida() {
                self.sale = 1.0;
                self.dibujar();
            }
            // Quieta tampoco nada: se funde.
            let (ve, paso) = (self.ve.get(), dt / FUNDE_QUIETA);
            // Una cosa detrás de otra: lo que se lee entra cuando ella ya no está, y se va antes de que vuelva.
            let (ve, cede) = match (self.aparta, self.cede) {
                (true, _) if ve > 0.0 => ((ve - paso).max(0.0), self.cede),
                (true, cede) => (ve, (cede + paso).min(1.0)),
                (false, cede) if cede > 0.0 => (ve, (cede - paso).max(0.0)),
                (false, _) => ((ve + paso).min(1.0), 0.0),
            };
            self.ve.set(ve);
            self.cede = cede;
            self.sube &= ve < 1.0;
            let funde = self.sube || cede > 0.0 && cede < 1.0 || self.aparta && cede < 1.0;
            if !self.sube {
                self.pasar_el_humor(dt);
            }
            if let Some(d) = self.dicho.as_mut().filter(|_| !self.sube) {
                d.quieto();
                if !self.espera_al_mar && !d.esperar(dt) {
                    self.dicho = None;
                }
            }
            self.decidir(toca, tarea);
            if matches!(self.gesto, Gesto::Consigue | Gesto::NoPuede) && self.fijo.is_none() {
                self.gesto = toca;
            }
            (self.fondo.asentada, self.fondo.cuerpo) = (0.0, Cuerpo::SUYO);
            if (self.gesto, self.humor.map(|h| h.emocion)) != antes
                || self.antes.is_some()
                || self.percha.desfasada(self.adorno)
            {
                self.vestir_ya();
                (self.bota, self.tiembla, self.poder, self.pirueta) = (0.0, 0.0, 0.0, 0.0);
                self.pelo = [[0.0; 2]; 2];
                self.gotas = 0.0;
                self.sale = 1.0;
                self.dibujar();
            }
            (self.antes, self.levantada) = (None, 0.0);
            // Lo que dice y su mueca se acaban aunque no se mueva: para eso basta mirar de vez en cuando.
            self.descanso = VIGILIA;
            return funde
                || self.dicho.is_some()
                || self.humor.is_some_and(|h| h.queda.is_finite());
        }
        self.en_calma = None;
        let dt = self
            .antes
            .replace(ahora)
            .map_or(0.0, |antes| (ahora - antes).clamp(0.0, 0.05)) as f32;
        self.tiempo.set((self.tiempo.get() + dt) % VUELTA);
        self.lleva += dt;
        self.descanso += dt;
        self.atenta = (self.atenta - dt).max(0.0);
        if puntero != self.puntero {
            self.puntero = puntero;
            self.atenta = ATENTA;
            self.descanso = self.descanso.min(VIGILIA * 0.5);
        }
        if self.sumergida() {
            self.sale = 0.0;
        }
        self.sale = if self.hunde || self.aparta {
            (self.sale - dt / HUNDE).max(0.0)
        } else {
            (self.sale + dt / SALE).min(1.0)
        };
        if (self.aparta || self.sube) && self.vuelo.is_none() {
            // Al final solo queda el agua que la tapa, y también se va.
            self.ve.set((self.sale / 0.15).min(1.0));
        }
        // Va con su cabeza, que al salir llega arriba antes de acabar de asentarse.
        let bajada = (1.0 - self.sale).powi(2);
        self.cede = if self.aparta || self.sube {
            bajada
        } else {
            bajada.min(self.cede)
        };
        self.sube &= self.sale < 0.8;
        self.decidir(toca, tarea);
        if self.sumergida() {
            // Debajo del agua no gasta nada.
            (self.humor, self.antes) = (None, None);
            return false;
        }
        if self.gotas > 0.0 {
            self.gotas += dt / 1.3;
            if self.gotas >= 1.0 {
                self.gotas = 0.0;
            }
        }
        for (cual, tarda) in [(&mut self.poder, 1.1), (&mut self.pirueta, 0.9)] {
            if *cual > 0.0 {
                *cual += dt / tarda;
                if *cual >= 1.0 {
                    *cual = 0.0;
                }
            }
        }
        self.racha = (self.racha - dt / OLVIDA).max(0.0);
        if self.vuelo.is_none() && !self.sube {
            // Nadando no se le pasa: la mueca y lo que dice esperan a que llegue.
            self.pasar_el_humor(dt);
            if !self.espera_al_mar && self.dicho.as_mut().is_some_and(|d| !d.avanzar(dt)) {
                self.dicho = None;
            }
        }
        if let Some((_, lleva)) = &mut self.usa {
            *lleva += dt;
            let sigue = matches!(self.gesto, Gesto::Trabaja | Gesto::Piensa);
            if !sigue || *lleva > TARDA_EN_SALIR + 4.0 {
                self.usa = None;
            }
        }
        self.faena.1 -= dt;
        if self.faena.1 <= 0.0 {
            let otra = (self.faena.0 + 1) % Faena::RONDA.len();
            self.faena = (otra, Faena::RONDA[otra].dura());
            if matches!(self.gesto, Gesto::Trabaja | Gesto::Piensa)
                && self.dicho.is_none()
                && otra % 2 == 1
            {
                let dice = self.fresca(&dichos::FAENA);
                self.decir(dice, None, Ritmo::Teclea);
            }
        }
        self.entretenerse(dt);
        let libre = self.gesto == Gesto::Quieta
            && self.humor.is_none()
            && self.rato.is_none()
            && self.vuelo.is_none()
            && self.dicho.is_none()
            && self.habla.is_none()
            && self.fijo.is_none()
            && !self.aparta;
        let hablando = self.habla.is_some() || !matches!(toca, Gesto::Quieta);
        if self
            .sentido
            .as_mut()
            .is_some_and(|s| !s.pasar(dt, hablando))
        {
            self.sentido = None;
        }
        // El cuerpo, con lo que siente; y si no siente nada, con el ánimo del día.
        let suyo = self
            .sentido
            .filter(|_| self.humor.is_none() && self.rato.is_none() && self.vuelo.is_none())
            .map(|s| s.animo.postura(s.lleva).1.a_medias(s.cuanto()))
            // Con algo delicado, ni corazones.
            .map(|c| Cuerpo {
                sale: if self.delicada { 0.0 } else { c.sale },
                ..c
            });
        self.fondo.mover(dt, libre, suyo);
        self.levantarse(dt);
        self.mover_la_boca(dt);
        self.vestir(dt);
        self.mover(dt);
        self.nadar(dt, ahora);
        self.parpadear(dt);
        // Mientras nada no se ve el de siempre: solo hace falta al llegar.
        let llega = self.vuelo.as_ref().is_none_or(|v| v.u > 0.94);
        if let Some(p) = &mut *self.pizarra.borrow_mut()
            && llega
            && !self.de_paso
            && ahora - p.cuando >= DIBUJO
        {
            p.cuando = ahora;
            self.dibujar_en(p);
        }
        true
    }

    /// Esa postura, llevada hacia la de lo que siente. `cuanto` baja lo que se le nota.
    fn con_lo_que_siente(&self, pose: Pose, cuanto: f32) -> Pose {
        let Some(s) = &self.sentido else {
            return pose;
        };
        let (suya, _) = s.animo.postura(s.lleva);
        let (de, a, k) = (pose.piezas(), suya.piezas(), cuanto * s.cuanto());
        Pose::de(std::array::from_fn(|i| de[i] + (a[i] - de[i]) * k))
    }

    /// Para hablar sale del agua hasta la cintura; al acabar, o cuando se le contesta, vuelve a su sitio.
    fn levantarse(&mut self, dt: f32) {
        let habla = self.habla.is_some() && self.vuelo.is_none() && !self.aparta;
        let paso = dt / SE_LEVANTA;
        self.levantada = if habla {
            (self.levantada + paso).min(1.0)
        } else {
            (self.levantada - paso).max(0.0)
        };
        if self.levantada >= 1.0 {
            self.guarda_sitio = self.de_que;
        }
    }

    /// Está diciendo algo en la conversación.
    fn hablando(&self) -> bool {
        self.habla.as_ref().is_some_and(|h| !h.cierra())
    }

    /// Cómo se le pone la cara al hablar, en la conversación o en su bocadillo.
    fn al_hablar(&self) -> Cara {
        if let Some(h) = &self.habla {
            return h.cara();
        }
        let dice = self.dicho.as_ref().is_some_and(|d| d.boca().is_some());
        let fuerza = f32::from(u8::from(dice || self.boca.abre > 0.10));
        self.compas.cara(self.boca, fuerza)
    }

    /// Las ganas con las que mueve el cuerpo al hablar: con algo delicado o triste no da botes.
    fn brio(&self) -> f32 {
        match self.sentido.map(|s| s.animo) {
            _ if self.delicada => 0.35,
            Some(Animo::Apenada | Animo::ConSueno | Animo::SeDespide) => 0.40,
            Some(Animo::Tierna | Animo::Avergonzada | Animo::Preocupada) => 0.65,
            _ => 1.0,
        }
    }

    /// La boca del bocadillo sigue a sus letras.
    fn mover_la_boca(&mut self, dt: f32) {
        let meta = self.dicho.as_ref().and_then(Dicho::boca);
        self.boca = self.boca.hacia(meta.unwrap_or_default(), dt);
        match &mut self.dicho {
            Some(d) => d.acompasar(&mut self.compas, dt),
            None => self.compas.pasar(false, dt),
        }
    }

    /// Acompaña lo que dice: la cabeza va con las frases, sube en una pregunta y la mano sale en lo que importa.
    fn acompanar(&self, meta: &mut [f32; PIEZAS]) {
        let c = self.al_hablar();
        let suya: [f32; 4] = std::array::from_fn(|i| meta[DERECHO + i]);
        c.lleva(meta, self.tiempo.get());
        if self.habla.is_some() {
            meta[GOTA] = 0.0;
        }
        if self.adorno != Adorno::Nada {
            // Con algo en la mano no la mueve.
            meta[DERECHO..DERECHO + 4].copy_from_slice(&suya);
        }
        if self.habla.as_ref().is_some_and(Hablando::cierra) {
            // Al acabar mira a quien le ha hablado.
            (meta[MIRA], meta[MIRA + 1], meta[VUELVE]) = (0.0, 0.0, 0.0);
            if meta[SONRIE] > 0.0 && !self.delicada {
                meta[SONRIE] = (meta[SONRIE] + 0.25).min(1.0);
            }
        }
    }

    /// Parpadea a destiempo: a veces, dos veces seguidas.
    fn parpadear(&mut self, dt: f32) {
        const PARPADEO: f32 = 0.16;
        self.parpadeo -= dt;
        let cierra = if self.parpadeo < 0.0 {
            (std::f32::consts::PI * (-self.parpadeo / PARPADEO).min(1.0)).sin()
        } else {
            0.0
        };
        if self.parpadeo <= -PARPADEO {
            let azar = self.al_azar();
            self.parpadeo = if azar < 0.15 { 0.12 } else { 2.2 + 4.5 * azar };
        }
        self.parpado = self.va[PARPADO][0].clamp(0.0, 1.1) * (1.0 - cierra);
    }

    fn pasar_el_humor(&mut self, dt: f32) {
        if let Some(h) = &mut self.humor {
            h.queda -= dt;
            h.lleva += dt;
            if h.queda <= 0.0 {
                self.humor = None;
            }
        }
    }

    /// Lo que tiene apuntado de lo hecho mientras no se la ve.
    #[cfg(test)]
    pub(crate) fn hecho(&self, cosa: Cosa) -> usize {
        self.recuento.de(cosa)
    }

    /// ¿Lleva algo en la mano o en la cabeza?
    pub(crate) fn lleva_algo(&self) -> bool {
        self.aire().adorno != Adorno::Nada
    }

    #[cfg(test)]
    pub(crate) fn se_la_ve(&self) -> bool {
        self.a_la_vista
    }

    /// Lo que dice ahora, y si está mirando algo que se arrastra: para los recorridos.
    #[cfg(test)]
    pub(crate) fn se_le_nota(&self) -> (Option<&str>, bool) {
        let dice = self.dicho.as_ref().map(|d| d.texto.as_str());
        (dice, self.arrastre.is_some() && self.humor.is_some())
    }

    #[cfg(test)]
    fn piezas(&self) -> [f32; PIEZAS] {
        self.va.map(|[donde, _]| donde)
    }
}

/// Nadando sonríe, aunque viniera seria.
fn pose_alegre(pose: [f32; PIEZAS], nada: f32) -> f32 {
    const SONRIE: usize = 6;
    pose[SONRIE] + (0.95 - pose[SONRIE]) * nada
}

/// Lo que la última tarea ha dejado: cuál es y si salió. Las que no han hecho nada, o ha parado la persona, no
/// son ni una alegría ni una pena.
fn ultima_tarea(s: &State) -> Option<(u64, bool)> {
    let t = s.agente.trabajos.last()?;
    match &t.estado {
        Estado::Hecha => t
            .pasos
            .iter()
            .any(|p| p.marcha == DePaso::Hecho && !p.mira)
            .then_some((t.id, true)),
        Estado::Cortada(_) => Some((t.id, false)),
        _ => None,
    }
}

/// ¿Lo último de la conversación es que algo no se pudo?
fn ha_fallado(s: &State) -> bool {
    s.mensajes.last().is_some_and(|m| m.rol == Rol::Fallo)
}

/// El modelo es ella: cuando no cabe en la memoria lo dice, y se alegra cuando por fin cabe.
fn apretarse(s: &mut State) {
    let sin_sitio = s.hueco.sin_sitio();
    if sin_sitio && !s.undine.apretada {
        s.undine.humor = None;
        s.undine.descanso = 0.0;
        s.undine.decir(dichos::NO_QUEPO, None, Ritmo::Cae);
    }
    s.undine.apretada = sin_sitio;
    if std::mem::replace(&mut s.undine.cupo, s.hueco.cupo) != s.hueco.cupo {
        s.undine.sentir(Emocion::Contenta, SIENTE);
        s.undine.gotas = f32::EPSILON;
        let dice = s.undine.fresca(&dichos::YA_QUEPO);
        s.undine.decir(dice, None, Ritmo::Bota);
    }
}

/// Le pone cara a lo último que ha pedido la persona, y a lo que se ha hallado. Una vez a cada cosa.
fn escuchar(s: &mut State) {
    apretarse(s);
    // Con un fallo delante no va de broma: se calla lo que tuviera a medias.
    let falla = ha_fallado(s);
    if falla && !std::mem::replace(&mut s.undine.fallada, falla) {
        (s.undine.humor, s.undine.dicho) = (None, None);
    }
    s.undine.fallada = falla;
    let ultimo = s.mensajes.iter().rposition(|m| m.rol == Rol::Usuario);
    let en_ello =
        s.pensando || super::asistente::buscando(s) || crate::agente::trabaja_sin_esperar(s);
    if ultimo != s.undine.oido {
        s.undine.oido = ultimo;
        // Una conversación que se abre de otro día ya pasó.
        if let Some(i) = ultimo.filter(|_| en_ello) {
            let texto = &s.mensajes[i].texto;
            let siente = siente::de_texto(texto);
            if delicado::lo_es(texto) {
                s.undine.triste = Some(i);
                s.undine.ponerse_seria();
            } else if s.undine.delicada {
                s.undine.aun = s.undine.aun.saturating_sub(1);
                if s.undine.aun == 0 {
                    (s.undine.delicada, s.undine.sentido) = (false, None);
                }
            }
            // Si el modelo ya ha dicho cómo le sienta, no hace falta adivinarlo.
            let ya_lo_sabe = s.undine.sentido.is_some_and(|x| x.lleva < SIENTE);
            if let Some(e) = siente.filter(|_| !ya_lo_sabe && !s.undine.delicada) {
                s.undine.oir(e);
            }
        }
    }
    let Some(m) = s.mensajes.last() else {
        return;
    };
    let Some(b) = s.busqueda.as_ref().filter(|b| Some(b.id) == m.busqueda) else {
        return;
    };
    if super::asistente::buscando(s) {
        return;
    }
    let (id, hay) = (b.id, m.resultados.len());
    let elegida = m.veredicto.is_some();
    let a_medias = m
        .veredicto
        .as_ref()
        .is_some_and(|v| matches!(v.dictamen, Dictamen::Quiza { .. } | Dictamen::NoEsta { .. }));
    let pregunta = crate::encontrar::pregunta_cual(m);
    // Con lo que se buscó de verdad se entiende mejor que con cómo se pidió.
    let siente = siente::de_texto(&b.texto).or_else(|| b.categoria.and_then(siente::de_categoria));
    let halla = match hay {
        // Preguntar cuál de las dos no es haberse quedado sin nada.
        _ if pregunta => Halla::Duda,
        0 => Halla::Nada,
        _ if a_medias => Halla::Casi,
        _ => Halla::Algo,
    };
    // Lo que se enseña puede cambiar al acabar de mirar: con otra cosa delante, la cara es otra.
    let antes = s.undine.hallada.replace((id, halla));
    if antes == Some((id, halla)) {
        return;
    }
    if antes.is_some_and(|(de, _)| de == id) {
        (s.undine.humor, s.undine.dicho) = (None, None);
    }
    if halla == Halla::Duda || s.undine.delicada {
        return;
    }
    if halla == Halla::Casi {
        // Se parece, pero no es lo que se pedía: ni lo celebra ni lo llora.
        s.undine.sentir(Emocion::Curiosa, SIENTE);
    } else if halla == Halla::Algo {
        let e = siente.unwrap_or(Emocion::Contenta);
        s.undine.sentir(e, HALLA);
        s.undine.gotas = f32::EPSILON;
        // La última habla de varios sin escoger.
        let sirven = dichos::HALLADO.len() - usize::from(hay == 1 || elegida);
        let dice = s.undine.fresca(&dichos::HALLADO[..sirven]);
        s.undine.decir(dice, None, Ritmo::de(e));
    } else {
        s.undine.sentir(Emocion::Drama, SIENTE);
        let dice = s.undine.fresca(&dichos::NADA);
        s.undine.decir(dice, None, Ritmo::Cae);
    }
}

/// ¿Puede decir algo suyo? Con la persona escribiendo, con algo delante o esperando algo de ella, no.
fn puede_hablar(s: &State) -> bool {
    let u = &s.undine;
    u.sitio.get().is_some()
        && Gesto::toca(s) == Gesto::Quieta
        && !matches!(u.gesto, Gesto::Duerme | Gesto::Consigue | Gesto::NoPuede)
        && u.dicho.is_none()
        && u.humor.is_none()
        && u.vuelo.is_none()
        && u.habla.is_none()
        && !u.aparta
        && !u.sube
        && !s.arrastrando
        && s.dialogo.is_none()
        && s.percances.is_empty()
        && !super::asistente::buscando(s)
}

/// Lo que ha pasado desde la última vuelta.
fn pasado(s: &State, ahora: f64) -> f32 {
    s.undine
        .antes
        .map_or(0.0, |antes| (ahora - antes).clamp(0.0, 1.0)) as f32
}

/// Se fija en lo que pasa delante de ella. Aquí no habla: pone caras con lo que se escribe y apunta lo demás.
fn fijarse(s: &mut State, ahora: f64, visible: bool, calma: bool) {
    let se_ve = visible && s.undine.sitio.get().is_some();
    let se_veia = std::mem::replace(&mut s.undine.a_la_vista, se_ve);
    let vuelve = se_ve && !se_veia;
    if se_veia && !se_ve {
        // Al volver no sigue con la cara de antes.
        s.undine.humor = None;
    }
    escuchar_enchufes(s, se_ve && !calma);
    let Some(oscuro) = s.undine.oscuro.get().filter(|_| se_ve) else {
        s.undine.chispa.ceder();
        return;
    };
    let foto = Foto::de(s, oscuro);
    let antes = s.undine.foto.replace(foto);
    if calma {
        // Callada quiere decir callada: lo que pasa ahora tampoco lo cuenta después. Al ponerle el modo tranquilo se le
        // nota en la cara.
        if antes.is_some_and(|a| !a.tranquilo) && foto.tranquilo && se_le_puede_notar(s) {
            s.undine.sentir(Emocion::Calma, SIENTE);
        }
        s.undine.chispa.ceder();
        s.undine.cola = Cola::default();
        s.undine.recuento = Recuento::default();
        s.undine.escribe = borrador::Lectura::default();
        return;
    }
    s.undine.costumbres.en_privado = s.preferencias.privada;
    if s.preferencias.privada {
        // Lo que iba a nombrar antes de ponerlo tampoco lo nombra.
        s.undine.cola.sin_nombres();
        s.undine.chispa.sin_nombres();
    }
    let dt = pasado(s, ahora);
    s.undine.cola.envejece(dt);
    if s.undine.chispa.espera() && !puede_hablar(s) {
        s.undine.chispa.ceder();
        s.undine.chispa.envejece(dt);
    }
    if let Some(antes) = antes {
        for suceso in foto.desde(antes) {
            s.undine.cola.llega(suceso);
        }
    }
    s.undine.repasa -= dt;
    if vuelve || s.undine.repasa <= 0.0 {
        s.undine.repasa = REPASA;
        repasar(s, vuelve);
    }
    leer_lo_que_escribe(s, dt);
    s.undine.ambiente = Ambiente {
        suena: crate::musica::sonando(s),
        baja: s.activas() > 0,
    };
}

/// ¿Se le puede poner una cara? Lo que espera respuesta o ha salido mal no se tapa.
fn se_le_puede_notar(s: &State) -> bool {
    matches!(Gesto::toca(s), Gesto::Quieta | Gesto::Escucha)
        && !matches!(s.undine.gesto, Gesto::NoPuede | Gesto::Consigue)
        && s.undine.vuelo.is_none()
}

/// Lo que va siendo costumbre y, si se la acaba de volver a ver, lo que se ha hecho mientras.
fn repasar(s: &mut State, vuelve: bool) {
    let ahora = crate::consultor::ahora();
    let mut c = std::mem::take(&mut s.undine.costumbres);
    let (dia, _) = crate::formato::dia_y_hora(ahora);
    let de_verlo = c.vistos(s, ahora);
    let hay = [
        c.trasnocha(&dia, crate::formato::hora_del_dia()),
        c.obras(s),
    ];
    s.undine.costumbres = c;
    if vuelve {
        s.undine.cola.asentar();
        let mut memoria = std::mem::take(&mut s.undine.memoria);
        if let Some(n) = memoria.de_golpe(s) {
            s.undine.recuento.suma(Cosa::Bajado, n, None);
        }
        s.undine.memoria = memoria;
        let mut recuento = std::mem::take(&mut s.undine.recuento);
        if de_verlo.is_some() {
            // Ya lo dice eso, y mejor.
            recuento.sin_lo_visto();
        }
        if !recuento.nada() {
            s.undine.cola.llega(Suceso::Vuelve(recuento));
        }
    }
    for suceso in hay.into_iter().flatten().chain(de_verlo) {
        s.undine.cola.llega(suceso);
    }
}

/// La cara de lo que va saliendo en el campo. En privado ni lo mira.
fn leer_lo_que_escribe(s: &mut State, dt: f32) {
    if s.preferencias.privada {
        s.undine.escribe = borrador::Lectura::default();
        return;
    }
    let en = (
        s.mensajes.vuelta(),
        s.mensajes.iter().rposition(|m| m.rol == Rol::Usuario),
    );
    let cara = s.undine.escribe.mirar(&s.borrador.text, en, dt);
    if let Some(e) = cara
        && se_le_puede_notar(s)
        && !delicado::lo_es(&s.borrador.text)
    {
        s.undine.sentir(e, SIENTE);
    }
}

/// Si no pasa nada y está a la vista, cuenta lo que ha visto o lo que se le ocurra. Una cosa, y a descansar.
fn proponer(s: &mut State, ahora: f64) {
    if !puede_hablar(s) {
        return;
    }
    // Se le ha pedido que calle: ni saluda ni cuenta nada. La cara la sigue poniendo.
    let hora = crate::consultor::ahora();
    let calla = s.preferencias.habla == Habla::Nada || s.undine.costumbres.callada(hora);
    if calla || s.undine.delicada {
        s.undine.cola = Cola::default();
        return;
    }
    let dt = pasado(s, ahora);
    s.undine.cola.pasa(dt);
    if let Some(o) = s.undine.chispa.pasa(dt) {
        s.undine.soltar(o);
        return;
    }
    if s.undine.chispa.espera() {
        return;
    }
    if let Some(suceso) = s.undine.cola.toca() {
        if suceso.saluda() {
            s.undine.memoria.ya_saluda(crate::consultor::ahora());
        }
        s.undine.memoria.callar();
        let o = contada(s, &suceso);
        entregar(s, o);
        return;
    }
    if s.undine.cola.descansa() {
        s.undine.memoria.descansar(dt);
        return;
    }
    let mut memoria = std::mem::take(&mut s.undine.memoria);
    let mut costumbres = std::mem::take(&mut s.undine.costumbres);
    let mut azar = s.undine.azar;
    let mut elige = |n: usize| {
        azar = otro_azar(azar);
        azar as usize % n.max(1)
    };
    let ocurrencia = memoria.pensar(s, dt, hora, &mut costumbres, &mut elige);
    s.undine.azar = azar;
    s.undine.memoria = memoria;
    s.undine.costumbres = costumbres;
    if let Some(o) = ocurrencia {
        entregar(s, o);
    }
}

/// El número que sigue: siempre los mismos, partiendo del mismo.
fn otro_azar(mut azar: u32) -> u32 {
    azar ^= azar << 13;
    azar ^= azar >> 17;
    azar ^ (azar << 5)
}

/// Lo que dice de un suceso: una cara, algo que lleva y una frase que no haya dicho hace poco.
fn contada(s: &mut State, suceso: &Suceso) -> Ocurrencia {
    let r = suceso.reaccion();
    let emocion = s.undine.uno_de(r.caras);
    let frase = s.undine.fresca(r.frases);
    Ocurrencia {
        texto: r.decir(frase),
        accion: r.accion,
        emocion,
        fuerza: r.fuerza,
        de: r.de,
        titulo: r.t,
        propone: None,
    }
}

/// Lo dice ya o, con el modelo a mano, le da un momento para decirlo de otra manera.
fn entregar(s: &mut State, o: Ocurrencia) {
    if let Some(o) = chispa::pedir(s, o) {
        s.undine.soltar(o);
    }
}

/// El modelo hace falta para algo de verdad.
pub(crate) fn ceder(s: &mut State) {
    s.undine.chispa.ceder();
}

/// La persona ha hecho algo. Si se la está viendo no se apunta: lo ha visto.
pub(crate) fn apuntar(s: &mut State, cosa: Cosa, cuantas: usize, titulo: Option<String>) {
    let callada = !s.preferencias.undine || s.preferencias.privada;
    let oficio = match cosa {
        Cosa::Ordenado | Cosa::Deshecho => Some(Oficio::Ordena),
        Cosa::Compartido => Some(Oficio::Reparte),
        _ => None,
    };
    if let Some(oficio) = oficio.filter(|_| !callada) {
        trabajar_de(s, oficio);
    }
    if cuantas > 0 && !callada && !s.undine.a_la_vista {
        s.undine.recuento.suma(cosa, cuantas, titulo);
    }
}

/// ¿Se le puede proponer algo ahora? Cuenta para todas, las que se le ocurren a ella y las del asistente: tres al día, una
/// cada dos horas, y nunca lo que ya se le ha dicho que no. `cual`, con qué se reconoce lo que se propone.
pub(crate) fn puede_proponer(s: &State, clase: &str, cual: &str) -> bool {
    let ahora = crate::consultor::ahora();
    s.preferencias.habla != Habla::Nada && s.undine.costumbres.puede_proponer(clase, cual, ahora)
}

/// Y avisar de algo que hace falta saber: sin tope, pero un «no» también vale.
pub(crate) fn puede_avisar(s: &State, clase: &str, cual: &str) -> bool {
    let ahora = crate::consultor::ahora();
    s.undine.costumbres.puede_avisar(clase, cual, ahora)
}

/// Se ha propuesto algo, o se ha contestado a ello.
pub(crate) fn propuesta(s: &mut State, clase: &str, cual: &str, que: Contesta) {
    let ahora = crate::consultor::ahora();
    s.undine.costumbres.propuesta(clase, cual, que, ahora);
}

/// Que calle hasta mañana, o que ya puede hablar.
pub(crate) fn callar(s: &mut State, si: bool) {
    let ahora = crate::consultor::ahora();
    s.undine.costumbres.callar(si.then_some(ahora));
    if si {
        // Lo dice con un gesto.
        s.undine.dicho = None;
        s.undine.sentir(Emocion::Complice, SIENTE);
    }
}

/// ¿Se le ha pedido que calle hasta mañana?
pub(crate) fn esta_callada(s: &State) -> bool {
    s.undine.costumbres.callada(crate::consultor::ahora())
}

/// Contesta a lo que está proponiendo.
fn contestar(s: &mut State, que: Contesta) {
    s.undine.dicho = None;
    if let Some((clase, cual)) = s.undine.propone.take() {
        propuesta(s, &clase, &cual, que);
    }
    if que == Contesta::Rechazada {
        s.undine.humor = None;
    }
}

/// Cómo le sienta lo que se está hablando, según el modelo: una palabra de su lista (`sentir`) y «apenas», «normal» o
/// «mucho». `delicado`, si va de una muerte, una enfermedad o alguien que está mal. La última manda. Devuelve `false`, y no
/// cambia nada, si no están en la lista.
pub(crate) fn siente(s: &mut State, que: &str, fuerza: &str, delicado: bool) -> bool {
    let Some((sentido, saca)) = Sentido::de(que, fuerza) else {
        return false;
    };
    let u = &mut s.undine;
    // Lo que ella ha leído en ese mensaje no se lo quita el modelo: si se le ha pasado, sigue siendo triste.
    let triste = delicado || u.triste.is_some() && u.triste == u.oido;
    let animo = sentido.animo;
    if triste {
        u.ponerse_seria();
        if !matches!(animo, Animo::Tierna | Animo::Apenada | Animo::Preocupada) {
            return true;
        }
    } else {
        u.delicada = false;
        // Lo que se adivinó por las palabras sobra. Lo que ha pasado en la app, no: esto se le notará después.
        if u.humor.is_some_and(|h| h.de_oidas) {
            u.humor = None;
        }
    }
    match &mut u.sentido {
        // Sigue sintiendo lo mismo: no vuelve a empezar el gesto.
        Some(antes) if antes.animo == animo => {
            let lleva = std::mem::replace(antes, sentido).lleva;
            antes.lleva = lleva;
        }
        otro => *otro = Some(sentido),
    }
    if triste {
        return true;
    }
    if let Some(e) = saca.filter(|_| u.humor.is_none()) {
        u.sentir(e, MUCHO);
    }
    u.descanso = 0.0;
    true
}

/// Se está hablando de algo delicado: ni sonidos alegres, ni saltos, ni bromas.
pub(crate) fn delicada(s: &State) -> bool {
    s.undine.delicada
}

/// ¿Se la ve hablar? Con calma, con un lector de pantalla o sin tenerla delante, lo que contesta sale entero.
fn se_la_ve_hablar(s: &State) -> bool {
    let calma = s.oceano.quieto.get() || s.tranquilo;
    s.preferencias.undine
        && !calma
        && s.pantalla == Pantalla::Asistente
        && s.undine.a_la_vista
        && s.undine.fijo.is_none()
        && !s.voz.se_oye()
}

/// ¿Trae tarjetas esa respuesta, suyas o en otro mensaje de lo mismo que se ha pedido?
fn con_tarjetas(s: &State, cual: usize) -> bool {
    let suya = s.mensajes.get(cual);
    let propia = suya.is_some_and(|m| {
        m.propuesta.is_some() || m.encargo.is_some() || m.fuentes.is_some() || m.agente.is_some()
    });
    let pedido = s.mensajes[..cual]
        .iter()
        .rposition(|m| m.rol == Rol::Usuario)
        .map_or(cual, |i| i + 1);
    let mut de_lo_mismo = s.mensajes[pedido..]
        .iter()
        .take_while(|m| m.rol != Rol::Usuario);
    propia || de_lo_mismo.any(|m| !crate::sonidos::se_dice(m))
}

/// Dice lo que contesta, letra a letra. Lo que ya estaba al abrir la conversación no se dice.
fn contestar_hablando(s: &mut State, dt: f32, visible: bool, calma: bool) {
    let (de_que, hay) = (s.mensajes.vuelta(), s.mensajes.len());
    let puede = visible && !calma && se_la_ve_hablar(s);
    let cambia = s.undine.de_que.replace(de_que) != Some(de_que);
    if cambia || !puede || s.undine.vistos > hay {
        (s.undine.habla, s.undine.vistos) = (None, hay);
        if cambia {
            (s.undine.sentido, s.undine.delicada) = (None, false);
            s.undine.triste = None;
        }
        return;
    }
    for i in s.undine.vistos..hay {
        let m = &s.mensajes[i];
        if m.rol == Rol::Usuario {
            (s.undine.habla, s.undine.vistos) = (None, i + 1);
        } else if crate::sonidos::se_dice(m) && !m.texto.trim().is_empty() {
            // La de antes se queda entera.
            (s.undine.habla, s.undine.vistos) = (Some(Hablando::nueva(i)), i + 1);
            s.undine.dicho = None;
        }
    }
    let Some(mut h) = s.undine.habla.take() else {
        return;
    };
    let Some(m) = s.mensajes.get(h.cual) else {
        return;
    };
    // Lo que se copia o se recorre no se hace esperar: el texto, entero, y ella lo dice igual.
    h.entera = h.entera || habla::se_consulta(&m.texto);
    h.viva = h.viva || con_tarjetas(s, h.cual);
    let ultimo = h.cual + 1 == hay;
    let llega = ultimo && (s.pensando || crate::agente::trabaja_sin_esperar(s));
    let respira = h.cara().aire;
    let voz = se_oye(s, Some(h.cual), h.leido());
    let por_oir = s.preferencias.habla_undine();
    if h.avanzar(&m.texto, llega, voz, por_oir, dt) {
        if h.cara().aire > respira {
            // Con cada punto, un parpadeo.
            s.undine.parpadeo = s.undine.parpadeo.min(0.05);
        }
        s.undine.descanso = 0.0;
        s.undine.habla = Some(h);
    }
}

/// Cómo ha quedado el texto de lo que contesta.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Texto {
    /// Se lee algo distinto de antes.
    pub cambia: bool,
    /// Lo que hay en pantalla tapa algo que ya se puede leer: se pinta esté como esté la ventana.
    pub urge: bool,
    /// Aún falta letra por salir: hay que volver enseguida.
    pub falta: bool,
}

/// Pone al día la letra de lo que contesta. Va con su propio reloj, y no con el dibujo, el mar, la voz ni los fotogramas:
/// si algo de eso se para, el texto sale entero igual. Se puede llamar varias veces en la misma vuelta.
pub(crate) fn texto_al_dia(s: &mut State, ahora: f64, visible: bool, calma: bool) -> Texto {
    /// Lo que puede estar quieta la letra. Más que la pausa más larga al hablar.
    const QUIETA: f64 = 0.7;
    let va = |u: &Undine| {
        let lee = |h: &Hablando| (h.cual, if h.entera { usize::MAX } else { h.leido() });
        (u.habla.as_ref().map(lee), u.vistos)
    };
    let antes = va(&s.undine);
    let hace = s.undine.letra.replace(ahora).map_or(0.0, |a| ahora - a);
    // Tras un parón no se recupera de golpe lo que no se ha visto, pero cuenta como parada.
    contestar_hablando(s, hace.clamp(0.0, 0.25) as f32, visible, calma);
    let leido = va(&s.undine);
    if leido != antes || s.undine.habla.is_none() {
        s.undine.salio = ahora;
    }
    let falta = |s: &State| {
        let h = s.undine.habla.as_ref()?;
        let texto = &s.mensajes.get(h.cual)?.texto;
        (!h.entera && h.leido() < texto.len()).then_some(())
    };
    if falta(s).is_some() && ahora - s.undine.salio > QUIETA {
        que_acabe(s);
    }
    let falta = falta(s).is_some();
    Texto {
        cambia: va(&s.undine) != antes,
        urge: !falta && s.undine.esconde.get(),
        falta,
    }
}

/// Lo que se está oyendo de ese mensaje, o del bocadillo. `leido`, hasta dónde va la letra: un trozo que aún no suena no la
/// para hasta que llega a él.
fn se_oye(s: &State, cual: Option<usize>, leido: usize) -> Option<Voz> {
    let d = crate::sonidos::diciendo(s).filter(|d| d.mensaje == cual)?;
    let ultima = d.guion.last()?;
    if d.segundos > ultima.cuando + ultima.dura {
        return None;
    }
    // La letra que suena ahora se pinta en el próximo fotograma.
    let van = d
        .guion
        .partition_point(|s| s.cuando <= d.segundos + DIBUJO as f32);
    let Some(suena) = van.checked_sub(1).map(|i| d.guion[i]) else {
        return (d.desde <= leido).then_some(Voz {
            hasta: d.desde,
            vocal: None,
            fuerte: false,
        });
    };
    // Suelta la vocal un poco antes: si no, en «la mala» no cerraría la boca entre una sílaba y otra.
    let sigue = d.segundos < suena.cuando + 0.7 * suena.dura;
    Some(Voz {
        hasta: d.desde + suena.hasta,
        vocal: sigue.then_some(suena.vocal),
        fuerte: sigue && suena.fuerte,
    })
}

/// Lo mismo que [`se_lee`], para pintarlo: sin las marcas de cursiva y negrita, y dónde van. Lo que falta por salir está ya en
/// su sitio, pero sin tinta: así ni los renglones ni las tarjetas de debajo se mueven mientras habla.
pub(crate) fn se_ve(s: &State, i: usize, texto: &str) -> (String, Vec<rune::Span>) {
    let (limpio, mut marcas) = crate::directo::dibujado(texto);
    let hasta = se_lee(s, i, texto).len();
    if hasta == texto.len() {
        return (limpio, marcas);
    }
    // De lo escrito a lo que se ve solo se quitan asteriscos.
    let mut ve = limpio.chars().peekable();
    let mut corta = 0;
    for c in texto[..hasta].chars() {
        if ve.next_if_eq(&c).is_some() {
            corta += c.len_utf8();
        }
    }
    let sin_tinta = |de: usize, a: usize| {
        let mut tramo = rune::Span::new(de, a);
        tramo.color = Some(Color::TRANSPARENT);
        tramo
    };
    let (mut tramos, mut va) = (Vec::with_capacity(marcas.len() * 2 + 1), corta);
    for m in std::mem::take(&mut marcas) {
        let (de, a) = (m.start as usize, m.end as usize);
        if de < corta {
            let mut dicho = m.clone();
            dicho.end = m.end.min(u32::try_from(corta).unwrap_or(u32::MAX));
            tramos.push(dicho);
        }
        if a > corta {
            let de = de.max(corta);
            if de > va {
                tramos.push(sin_tinta(va, de));
            }
            let mut falta = m;
            falta.start = u32::try_from(de).unwrap_or(u32::MAX);
            falta.color = Some(Color::TRANSPARENT);
            tramos.push(falta);
            va = a;
        }
    }
    if va < limpio.len() {
        tramos.push(sin_tinta(va, limpio.len()));
    }
    marcas = tramos;
    (limpio, marcas)
}

/// Lo que se lee ya del mensaje `i`: mientras lo dice, hasta donde va. Lo que no está diciendo, siempre entero: antes que
/// dejar algo en blanco, que se vea de golpe.
pub(crate) fn se_lee<'a>(s: &State, i: usize, texto: &'a str) -> &'a str {
    match &s.undine.habla {
        Some(h) if h.cual == i => {
            let lee = h.se_lee(texto);
            s.undine.esconde.set(lee.len() < texto.len());
            lee
        }
        Some(_) => texto,
        None => {
            s.undine.esconde.set(false);
            texto
        }
    }
}

/// Que diga lo último de la conversación como si acabara de llegar: para las escenas.
pub(crate) fn que_diga_lo_ultimo(s: &mut State) {
    s.undine.de_que = Some(s.mensajes.vuelta());
    s.undine.vistos = s.mensajes.len().saturating_sub(1);
    s.undine.a_la_vista = true;
}

/// Un clic o una tecla: lo que esté diciendo se enseña entero y se calla.
pub(crate) fn que_acabe(s: &mut State) {
    if let Some(h) = &mut s.undine.habla
        && let Some(m) = s.mensajes.get(h.cual)
    {
        h.callar(&m.texto);
    }
}

/// El modelo usa esa herramienta: se la ve hacerlo.
pub(crate) fn con_las_manos(s: &mut State, herramienta: &str) {
    if let Some(faena) = Faena::de_la_herramienta(herramienta) {
        s.undine.usa = Some((faena, 0.0));
    }
}

/// Está haciendo algo que tiene su prenda.
pub(crate) fn trabajar_de(s: &mut State, oficio: Oficio) {
    s.undine.oficio = Some((oficio, s.undine.reloj));
}

/// El ánimo y la prenda que tocan, según lo que está pasando.
fn ponerse(s: &mut State, ahora: f64) {
    if let Some(oficio) = vestuario::oficio(s) {
        trabajar_de(s, oficio);
    }
    s.undine.percha.quiere = if s.undine.delicada {
        Traje::Suyo
    } else {
        vestuario::toca(s, s.undine.oficio, ahora)
    };
    // En las escenas y en las pruebas, solo si dicen qué día es.
    let sin_dia = s.entorno.mudo && s.celebra.hoy.is_none();
    if sin_dia || ahora < s.undine.fondo.hasta {
        return;
    }
    let dia = crate::celebra::dia_de_hoy(s);
    let ha_salido = &mut s.undine.fondo.ha_salido;
    ha_salido.retain(|(cuando, _)| ahora - cuando < UNA_HORA);
    let bien = ha_salido.iter().filter(|(_, bien)| *bien).count();
    let mal = ha_salido.len() - bien;
    let mejora = mal > 0 && ha_salido.back().is_some_and(|(_, bien)| *bien);
    let bajando = s.activas() > 0;
    let situacion = Situacion {
        hora: s.celebra.hora(),
        estacion: crate::celebra::estacion(s, dia),
        bien,
        mal,
        mejora,
        baja: bajando,
        parada: bajando
            && s.transferencias
                .iter()
                .all(|t| t.velocidad.is_none_or(|v| v == 0)),
        suena: crate::musica::sonando(s),
        escribe: !s.borrador.text.is_empty(),
        de_fiesta: crate::celebra::fiesta(s, dia).is_some(),
        callada: crate::celebra::se_calla_hoy(s),
    };
    let u = &mut s.undine;
    let mut azar = u.azar;
    let mut elige = |n: usize| {
        azar = otro_azar(azar);
        azar as usize % n.max(1)
    };
    u.fondo.cambiar(ahora, &situacion, &mut elige);
    u.azar = azar;
}

/// Ha acabado de ver o de leer algo. De lo de adultos, ni eso.
pub(crate) fn apuntar_acabado(s: &mut State, cosa: Cosa, descarga: &str, ruta: &Path) {
    if crate::continuar::es_adulta(s, descarga, ruta) {
        return;
    }
    let titulo = costumbres::titulo_de(s, descarga, ruta);
    apuntar(s, cosa, 1, titulo);
}

/// Se arrastra algo sobre la ventana, o ha dejado de arrastrarse. Lo mira venir; si cae aquí se alegra, y si no, lo siente.
pub(crate) fn arrastrar(s: &mut State, dentro: bool, rutas: Option<&[PathBuf]>) {
    let calma = s.oceano.quieto.get() || s.tranquilo;
    let atiende = s.preferencias.undine && s.undine.a_la_vista && !calma;
    s.undine.viene = None;
    if dentro {
        let rutas = rutas.unwrap_or_default();
        let de_adultos = |r: &PathBuf| {
            let nombre = r.file_name().unwrap_or_default().to_string_lossy();
            crate::avisos_del_mac::es_de_adultos(&nombre)
        };
        let que = (atiende && se_le_puede_notar(s) && !rutas.iter().any(de_adultos))
            .then(|| Arrastrado::de(rutas));
        s.undine.arrastre = que;
        if let Some(que) = que {
            s.undine.dicho = None;
            s.undine.sentir(que.cara(), f32::INFINITY);
        }
        return;
    }
    let Some(que) = s.undine.arrastre.take() else {
        return;
    };
    s.undine.humor = None;
    // Quien lo recoge ya ha dicho que no se arrastra nada: si no lo ha dicho nadie, se ha ido.
    let suceso = if s.arrastrando {
        Suceso::SeVa
    } else {
        Suceso::Suelta(que)
    };
    let libre = atiende && Gesto::toca(s) == Gesto::Quieta && s.dialogo.is_none();
    if libre {
        let o = contada(s, &suceso);
        s.undine.memoria.callar();
        s.undine.soltar(o);
    } else if atiende && se_le_puede_notar(s) {
        // Con el cuadro que pregunta qué hacer con ello delante, solo la cara.
        let cara = s.undine.uno_de(suceso.reaccion().caras);
        s.undine.sentir(cara, SIENTE);
    }
}

/// Por dónde va lo que se arrastra, en la ventana: lo sigue con la mirada.
pub(crate) fn viene_por(s: &mut State, x: f32, y: f32) {
    s.undine.viene = s.undine.arrastre.map(|_| [x, y]);
}

/// Pide que macOS avise si se enchufa algo que suena, y lo deja en cuanto no se la ve.
fn escuchar_enchufes(s: &mut State, si: bool) {
    if !si || s.entorno.mudo {
        s.undine.oye_pedido = false;
        if s.undine.oye.take().is_some() {
            s.undine.enchufes.sordo();
        }
        return;
    }
    let cambia = match &s.undine.oye {
        Some(oye) => oye
            .take_events()
            .iter()
            .any(|e| matches!(e, AudioDeviceEvent::OutputDevicesChanged)),
        // Si macOS no quiere, no se le insiste hasta que se la vuelva a ver.
        None if s.undine.oye_pedido => return,
        None => {
            let Some(despertar) = s.entorno.despertador() else {
                return;
            };
            s.undine.oye_pedido = true;
            s.undine.oye = AudioDeviceWatcher::open(despertar).ok();
            s.undine.oye.is_some()
        }
    };
    if !cambia {
        return;
    }
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        // Puede esperar al servicio de sonido.
        let leer = || {
            let salidas = list_audio_output_devices();
            salidas.into_iter().map(|d| (d.id, d.name)).collect()
        };
        if let Ok(hay) = tokio::task::spawn_blocking(leer).await {
            buzon.enviar(Evento::DeUndine(Noticia::Suena(hay)));
        }
    });
}

pub(crate) fn recibir(s: &mut State, noticia: Noticia) {
    let suceso = match noticia {
        Noticia::Enchufados(hay) => s.undine.enchufes.discos(hay, &s.biblioteca.lectores),
        Noticia::Suena(hay) => s.undine.enchufes.suena(&hay),
        Noticia::Ocurre(vez, dicho) => {
            s.undine.chispa.recibir(vez, dicho);
            None
        }
    };
    // Enchufado hace una hora ya no es noticia.
    let calla = !s.undine.a_la_vista;
    if let Some(suceso) = suceso.filter(|e| !calla && !(s.preferencias.privada && e.nombra())) {
        s.undine.cola.llega(suceso);
    }
}

/// Lo que deja una vuelta: si hace falta otro fotograma, y si hay que rehacer la vista.
pub(crate) struct Latido {
    pub sigue: bool,
    pub cambia: bool,
}

/// Una vuelta de la app: decide qué hace y la mueve.
pub(crate) fn latir(s: &mut State, ahora: f64, visible: bool, calma: bool, tx: &mut Tx) -> Latido {
    if !s.undine.con_letra {
        s.undine.con_letra = true;
        tx.add_static_font(letras::LETRA);
    }
    vuelta(s, ahora, visible, calma)
}

/// Con el mar bajando por donde habla, se calla. Como al nadar: lo que acaba de decir lo dice luego entero, y lo de
/// antes se queda atrás.
fn esperar_al_mar(s: &mut State) {
    let baja = super::asistente::baja_el_mar(s);
    let u = &mut s.undine;
    if baja
        && !u.espera_al_mar
        && u.dicho.as_mut().is_some_and(|d| !d.otra_vez())
        && u.fijo.is_none()
    {
        u.dicho = None;
    }
    u.espera_al_mar = baja;
}

/// Asomada tapa lo que queda por leer: se mete en el mar hasta que se llega al final. Hablando, trabajando o con algo que
/// decir, no. Con la rueda en marcha espera a que se pare: si no, subiría y bajaría con cada toque.
fn apartarse(s: &mut State, ahora: f64, visible: bool) {
    let ocupada = s.arrastrando
        || !matches!(Gesto::toca(s), Gesto::Quieta | Gesto::Escucha)
        || matches!(s.undine.gesto, Gesto::Consigue | Gesto::NoPuede)
        || s.undine.dicho.is_some()
        || s.undine.hablando()
        || s.undine.vuelo.is_some()
        || s.undine.chispa.espera()
        || s.undine.cola.espera_algo();
    let u = &mut s.undine;
    if !visible || u.sitio.get().is_none() {
        u.desde = None;
        return;
    }
    let desde = *u.desde.get_or_insert(ahora);
    if std::mem::take(&mut u.corre) {
        u.corrida = ahora;
    }
    let quiere = u.asomada.get() && u.debajo && !ocupada;
    if quiere == u.aparta || u.fijo.is_some() {
        return;
    }
    let recien = ahora - desde < RECIEN;
    let por_la_rueda = u.asomada.get() && !ocupada;
    if por_la_rueda && !recien && ahora - u.corrida < PARADA {
        return;
    }
    (u.aparta, u.sube) = (quiere, !quiere);
    if quiere {
        u.dejar_el_rato();
        if recien {
            (u.sale, u.cede) = (0.0, 1.0);
            u.ve.set(0.0);
        }
    }
}

fn vuelta(s: &mut State, ahora: f64, visible: bool, calma: bool) -> Latido {
    // Moverla no rehace la vista; que empiece a hablar o a nadar, o lo deje, sí.
    let puesto = |u: &Undine| {
        let dice = u.dicho.as_ref().map(|d| d.texto.clone());
        let agua = (u.aparta, u.sube, u.sumergida(), u.cede.to_bits());
        let en_pie = (u.levantada.to_bits(), u.sitio_suyo().to_bits());
        (dice, u.vuelo.is_some(), u.espera_al_mar, agua, en_pie)
    };
    let antes = puesto(&s.undine);
    s.undine.reloj = ahora;
    if let Some(oye) = crate::sonidos::diciendo(s).filter(|d| d.mensaje.is_none())
        && let Some(d) = &mut s.undine.dicho
    {
        d.al_paso_de(&oye.guion, oye.segundos);
    }
    esperar_al_mar(s);
    if s.preferencias.undine && s.undine.fijo.is_none() {
        escuchar(s);
        fijarse(s, ahora, visible, calma);
        if s.undine.a_la_vista {
            ponerse(s, ahora);
        }
        if visible && !calma {
            proponer(s, ahora);
        }
    }
    apartarse(s, ahora, visible);
    let (toca, tarea) = (Gesto::toca(s), ultima_tarea(s));
    let puntero = s.undine.viene.or(s.brillos.puntero());
    let sigue = s
        .undine
        .avanzar(ahora, visible, calma, toca, tarea, puntero);
    Latido {
        sigue,
        cambia: puesto(&s.undine) != antes,
    }
}

impl Undine {
    /// Con qué se pinta a esa medida: su reloj, el punto, en qué columna está su eje y cuánto del amanecer cruza cada una.
    fn ajustes(&self, encuadre: Encuadre, alto: f32) -> Ajustes {
        let lado = encuadre.lado(alto);
        let [x, _, ancho, suyo] = encuadre.marco();
        let unidad = lado * suyo / alto;
        Ajustes::new()
            .live_f32(&self.tiempo)
            .f32(lado)
            .f32(-x / unidad)
            .f32(1.16 / ancho * unidad)
    }
}

/// Lo dibujado, con las tintas del tema.
fn pintada(l: &Lienzo, pieza: El, puntos: &Pixels, ajustes: Ajustes) -> El {
    let ajustes =
        l.tk.puntos
            .iter()
            .fold(ajustes, |a, tinta: &Color| a.color(*tinta));
    con_tinta(pieza, &UNDINE, ajustes, Some(puntos))
}

/// Ella, de `alto` puntos. `sitio`, dónde queda su cara en la ventana, para que sepa hacia dónde mirar.
pub(crate) fn undine(s: &State, l: &Lienzo, encuadre: Encuadre, alto: f32, sitio: [f32; 2]) -> El {
    let u = &s.undine;
    if !super::tapada(s) {
        u.sitio.set(Some(sitio));
        u.oscuro.set(Some(l.tk.dark));
    }
    let lado = encuadre.lado(alto);
    u.poner(encuadre, alto, lado);
    let ajustes = u.ajustes(encuadre, alto);
    let pieza = el()
        .key(if u.lista.get() {
            "undine"
        } else {
            "undine-compilando"
        })
        .size(encuadre.ancho(alto), alto)
        .role("button")
        .label(t!("Undine"))
        .description_static(t!("Tócala y te propone algo que buscar"))
        .cursor(Cursor::Pointer)
        .radius(alto * 0.2)
        .live_opacity(&u.ve)
        .on_layout(move |s: &mut State, caja| s.undine.colocar(encuadre, caja))
        .on_press(|s: &mut State, _: &mut Tx| {
            s.undine.tocar();
        });
    pintada(l, pieza, &u.puntos, ajustes)
}

/// Apaga los puntos que caen en `donde`, y según se acercan: lo que apaga cada uno va en azul. `desde`, la esquina de la
/// imagen en la ventana, y `lado`, lo que mide un punto.
fn apagar(puntos: &mut [u8], columnas: usize, lado: f32, desde: P, donde: [f32; 4]) {
    /// En lo que se va apagando al acercarse.
    const FILO: f32 = 14.0;
    let [x, y, w, h] = donde;
    // La última fila no es dibujo.
    let filas = (puntos.len() / 4 / columnas.max(1)).saturating_sub(1);
    let tramo = |de: f32, mide: f32, origen: f32, tope: usize| {
        let celda = |v: f32| (((v - origen) / lado).floor().max(0.0) as usize).min(tope);
        celda(de - FILO)..celda(de + mide + FILO + lado)
    };
    for fila in tramo(y, h, desde[1], filas) {
        let cy = desde[1] + (fila as f32 + 0.5) * lado;
        let dy = (y - cy).max(cy - y - h).max(0.0);
        for columna in tramo(x, w, desde[0], columnas) {
            let cx = desde[0] + (columna as f32 + 0.5) * lado;
            let dx = (x - cx).max(cx - x - w).max(0.0);
            let apaga = trazo::suave(FILO, 0.0, dx.hypot(dy));
            let azul = &mut puntos[(fila * columnas + columna) * 4 + 2];
            *azul = (*azul).max((apaga * 255.0) as u8);
        }
    }
}

/// Ella nadando de un sitio a otro. Va por detrás de lo que se lee, y donde lo cruza se apaga un poco. `panel`, dónde empieza
/// en la ventana lo que la lleva.
pub(crate) fn nadando(
    s: &State,
    l: &Lienzo,
    panel: [f32; 2],
    se_lee: fn(&State) -> Vec<[f32; 4]>,
) -> Option<El> {
    let v = s.undine.vuelo.as_ref()?;
    *v.se_lee.borrow_mut() = se_lee(s);
    let ajustes = Ajustes::new()
        .live_f32(&s.undine.tiempo)
        .f32(v.lado)
        .live_f32(&v.eje)
        .live_f32(&v.amanecer);
    let pieza = el()
        .key("undine-nadando")
        .absolute(v.caja[0] - panel[0], v.caja[1] - panel[1])
        .size(v.caja[2], v.caja[3])
        .inert()
        .a11y_hidden()
        .live_opacity(&v.ve);
    Some(pintada(l, pieza, &v.puntos, ajustes))
}

/// Ella por delante del velo que cubre la ventana al arrastrar algo: si no, no se la vería mirarlo. Se pone justo encima
/// de donde se dice que se suelte.
pub(crate) fn sobre_el_velo(s: &State, l: &Lienzo) -> Option<El> {
    /// Lo que sube sobre el centro lo que dice el velo.
    const SUBE: f32 = 60.0;
    let u = &s.undine;
    u.arrastre.filter(|_| s.pantalla == Pantalla::Asistente)?;
    let Sitio {
        encuadre,
        caja: [_, _, ancho, alto],
    } = u.donde?;
    let (x, y) = (
        ((l.ancho - ancho) * 0.5).round(),
        (l.alto * 0.5 - SUBE - alto).round().max(0.0),
    );
    let aqui = Sitio {
        encuadre,
        caja: [x, y, ancho, alto],
    };
    // Desde aquí mira, y no desde donde estaba.
    u.sitio.set(Some(aqui.de([0.0, 0.0])));
    let pieza = el()
        .key("undine-lo-ve-venir")
        .absolute(x, y)
        .size(ancho, alto)
        .inert()
        .a11y_hidden();
    Some(pintada(l, pieza, &u.puntos, u.ajustes(encuadre, alto)))
}

/// Lo que dice, en un renglón o en varios de `ancho` puntos como mucho. Una idea se pulsa y queda escrita.
pub(crate) fn lo_que_dice(s: &State, l: &Lienzo, ancho: f32) -> Option<El> {
    let u = &s.undine;
    let habla = u.vuelo.is_none() && !u.aparta && !u.sube && !super::asistente::baja_el_mar(s);
    habla.then(|| bocadillo(u, l, ancho)).flatten()
}

/// El bocadillo de lo que esté diciendo.
fn bocadillo(u: &Undine, l: &Lienzo, ancho: f32) -> Option<El> {
    let d = u.dicho.as_ref()?;
    let cuerpo = l.k.text_size(17.0);
    let letra = TextStyle::new(cuerpo, 500.0).family(letras::FAMILIA);
    let tinta = if d.idea.is_some() {
        l.tk.accent
    } else {
        l.tk.tinta[0]
    };
    let palabras = d.palabras.iter().enumerate().map(|(i, p)| {
        row()
            .key(format!("p{i}"))
            .a11y_hidden()
            .children(p.iter().enumerate().map(|(j, c)| {
                text(c.signo.clone())
                    .key(format!("l{j}"))
                    .font(letra)
                    .color(tinta)
                    .live_offset(&c.sitio)
                    .live_rotation(&c.giro)
                    .live_scale(&c.crece)
                    .live_opacity(&c.ve)
            }))
    });
    let globo = super::piezas::cristal(
        l,
        row()
            .max_w(ancho)
            .px(14.0)
            .py(9.0)
            .gap(if d.seguido { 0.0 } else { cuerpo * 0.27 })
            .flex_wrap()
            .justify_center(),
    )
    .key("undine-dice")
    .radius(l.k.text_size(18.0))
    .live_opacity(&d.ve)
    .children(palabras);
    let propone = u.propone.is_some();
    Some(match d.idea.clone() {
        // A lo que propone se le puede decir que no, y no vuelve.
        Some(idea) if propone => row()
            .key("undine-propone")
            .gap(4.0)
            .items_center()
            .child(con_idea(globo, d, idea))
            .child(
                super::piezas::cristal(l, row().size(26.0, 26.0).center())
                    .key("undine-ahora-no")
                    .live_opacity(&d.ve)
                    .role("button")
                    .label(t!("Ahora no, y no me lo vuelvas a proponer"))
                    .radius(13.0)
                    .cursor(Cursor::Pointer)
                    .press_scale(0.94)
                    .on_press(|s: &mut State, _: &mut Tx| contestar(s, Contesta::Rechazada))
                    .child(rune::icon(&crate::icons::QUITAR, 11.0).color(l.tk.tinta[1])),
            ),
        Some(idea) => con_idea(globo, d, idea),
        None => globo
            .role("note")
            .label(crate::idioma::dicho(d.texto.clone()))
            .inert(),
    })
}

/// El globo que se pulsa para hacer lo que dice.
fn con_idea(globo: El, d: &Dicho, idea: Accion) -> El {
    globo
        .role("button")
        .label(crate::idioma::dicho(format!(
            "{}. {}",
            d.texto,
            idea.dice()
        )))
        .cursor(Cursor::Pointer)
        .press_scale(0.97)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            contestar(s, Contesta::Aceptada);
            idea.clone().hacer(s, tx);
        })
}

#[cfg(test)]
mod pruebas;

#[cfg(test)]
mod tests {
    use super::*;

    struct Banco {
        u: Undine,
        t: f64,
    }

    impl Banco {
        fn nuevo() -> Self {
            let u = Undine::default();
            u.otra_vista(true);
            u.sitio.set(Some([400.0, 300.0]));
            Self { u, t: 0.0 }
        }

        /// Pasa `segundos` a 120 por segundo. Ninguna pieza da un salto entre dos fotogramas.
        fn pasar(&mut self, segundos: f64, toca: Gesto, tarea: Option<(u64, bool)>) {
            let fin = self.t + segundos;
            while self.t < fin {
                self.t += 1.0 / 120.0;
                let antes = self.u.piezas();
                assert!(self.u.avanzar(self.t, true, false, toca, tarea, None));
                for (i, (a, b)) in antes.iter().zip(self.u.piezas()).enumerate() {
                    assert!(
                        (a - b).abs() < 0.12,
                        "{:?}: la pieza {i} salta",
                        self.u.gesto
                    );
                }
            }
        }
    }

    /// Lo dice una vez, se queda quieta mientras espera, y se alegra cuando por fin cabe.
    #[test]
    fn dice_que_no_cabe_y_se_alegra_cuando_cabe() {
        let mut s = State {
            pantalla: crate::state::Pantalla::Asistente,
            mensajes: vec![crate::state::Mensaje::nuevo(Rol::Usuario, "hola")].into(),
            ..State::default()
        };
        let dice = |s: &State| s.undine.dicho.as_ref().map(|d| d.texto.clone());
        crate::hueco::muestra(
            &mut s,
            Some(undaload_brain::memoria::Falta::default()),
            None,
        );
        escuchar(&mut s);
        assert_eq!(dice(&s).as_deref(), Some(dichos::NO_QUEPO));
        assert_eq!(Gesto::toca(&s), Gesto::NoPuede);
        s.undine.dicho = None;
        escuchar(&mut s);
        assert!(dice(&s).is_none(), "una vez por espera");
        crate::hueco::dejar(&mut s);
        s.hueco.cupo += 1;
        escuchar(&mut s);
        let dicho = dice(&s).expect("se alegra");
        assert!(dichos::YA_QUEPO.contains(&dicho.as_str()), "{dicho}");
        assert_eq!(s.undine.humor.map(|h| h.emocion), Some(Emocion::Contenta));
        // Dejarlo no es que haya cabido.
        crate::hueco::muestra(
            &mut s,
            Some(undaload_brain::memoria::Falta::default()),
            None,
        );
        escuchar(&mut s);
        crate::hueco::dejar(&mut s);
        (s.undine.dicho, s.undine.humor) = (None, None);
        escuchar(&mut s);
        assert!(s.undine.humor.is_none());
        // Esperar media hora no la tiene moviéndose media hora.
        let mut b = Banco::nuevo();
        b.pasar(f64::from(VIGILIA) + 4.0, Gesto::NoPuede, None);
        assert!(!b.u.despierta() && b.u.gesto == Gesto::NoPuede);
    }

    /// La cara es de lo que se enseña al final: ni pena con un resultado delante, ni alegría sin ninguno.
    #[test]
    fn la_cara_es_la_de_lo_que_se_ensena() {
        use undaload_sources::{Category, SourceKind};
        let kind = SourceKind::InternetArchive;
        let uno = crate::escenas::resultado("Nosferatu", kind, Category::Movies, 1, 4);
        let mut s = State {
            pantalla: crate::state::Pantalla::Asistente,
            busqueda: Some(crate::state::Busqueda {
                id: 1,
                texto: "nosferatu".into(),
                ..Default::default()
            }),
            mensajes: vec![crate::state::Mensaje {
                busqueda: Some(1),
                ..crate::state::Mensaje::nuevo(Rol::Asistente, "Busco «nosferatu».")
            }]
            .into(),
            ..State::default()
        };
        let siente = |s: &State| s.undine.humor.map(|h| h.emocion);
        escuchar(&mut s);
        assert_eq!(siente(&s), Some(Emocion::Drama));
        // Mirando a fondo ha salido.
        s.mensajes.get_mut(0).expect("está").resultados = vec![uno];
        escuchar(&mut s);
        assert!(siente(&s).is_some_and(|e| e != Emocion::Drama));
        let dice = s.undine.dicho.as_ref().map(|d| d.texto.clone());
        assert!(dice.is_some_and(|d| !dichos::NADA.contains(&d.as_str())));
        // Con lo mismo delante no lo repite.
        s.undine.humor = None;
        escuchar(&mut s);
        assert!(siente(&s).is_none());
        // Al final no era lo que pedía, y no hay nada que enseñar.
        s.mensajes.get_mut(0).expect("está").resultados.clear();
        escuchar(&mut s);
        assert_eq!(siente(&s), Some(Emocion::Drama));
    }

    #[test]
    fn pasa_de_un_gesto_a_otro_sin_saltos_tambien_a_medias() {
        let mut b = Banco::nuevo();
        for desde in Gesto::TODOS {
            for hasta in Gesto::TODOS {
                b.u.fijo = Some(desde);
                b.pasar(0.15, Gesto::Quieta, None);
                b.u.fijo = Some(hasta);
                b.pasar(0.15, Gesto::Quieta, None);
            }
        }
        b.u.fijo = Some(Gesto::Escucha);
        b.pasar(2.5, Gesto::Quieta, None);
        let meta = Gesto::Escucha.pose().piezas();
        for (i, (a, b)) in b.u.piezas().iter().zip(meta).enumerate() {
            assert!((a - b).abs() < 0.03, "la pieza {i} no llega: {a} y {b}");
        }
    }

    #[test]
    fn se_alegra_una_vez_por_tarea_y_solo_si_ha_salido() {
        let mut b = Banco::nuevo();
        b.pasar(0.5, Gesto::Trabaja, None);
        assert_eq!(b.u.gesto, Gesto::Trabaja);
        b.pasar(0.5, Gesto::Quieta, Some((1, true)));
        assert_eq!(b.u.gesto, Gesto::Consigue);
        b.pasar(3.0, Gesto::Quieta, Some((1, true)));
        assert_eq!(b.u.gesto, Gesto::Quieta);
        b.pasar(0.5, Gesto::Trabaja, Some((1, true)));
        b.pasar(0.5, Gesto::Quieta, Some((2, false)));
        assert_eq!(b.u.gesto, Gesto::NoPuede);
        // La para la persona: no hay nada que celebrar ni que sentir.
        b.pasar(5.0, Gesto::Trabaja, None);
        b.pasar(0.5, Gesto::Quieta, None);
        assert_eq!(b.u.gesto, Gesto::Quieta);
    }

    #[test]
    fn se_duerme_si_no_pasa_nada_y_se_despierta_al_escribir() {
        let mut b = Banco::nuevo();
        b.pasar(f64::from(SUENO) + 1.0, Gesto::Quieta, None);
        assert_eq!(b.u.gesto, Gesto::Duerme);
        assert!(!b.u.despierta(), "dormida gasta menos");
        b.pasar(0.2, Gesto::Escucha, None);
        assert_eq!(b.u.gesto, Gesto::Escucha);
        assert!(b.u.despierta());
    }

    #[test]
    fn con_calma_dice_lo_mismo_sin_moverse_y_sin_verse_no_hace_nada() {
        let mut b = Banco::nuevo();
        assert!(!b.u.avanzar(1.0, true, true, Gesto::Pregunta, None, None));
        assert_eq!(b.u.gesto, Gesto::Pregunta);
        assert_eq!(b.u.piezas(), Gesto::Pregunta.pose().piezas());
        assert!(!b.u.avanzar(2.0, false, false, Gesto::Trabaja, None, None));
        b.u.sitio.set(None);
        assert!(!b.u.avanzar(3.0, true, false, Gesto::Trabaja, None, None));
        assert_eq!(b.u.gesto, Gesto::Pregunta);
    }

    /// Lo que se dibuja de ella en ese instante.
    fn puntos(gesto: Gesto, t: f32) -> Vec<u8> {
        let mut trazo = Trazo::nuevo(146, 128, 0.02, [-1.58, -1.06]);
        let momento = Momento {
            t,
            ..Momento::QUIETO
        };
        figura::dibujar(&mut trazo, &gesto.pose(), &momento);
        trazo.imagen().2
    }

    /// Y con un aire: lo que siente o la faena en la que anda.
    fn con_aire(a: &Aire, t: f32) -> Vec<u8> {
        let mut trazo = Trazo::nuevo(146, 128, 0.02, [-1.58, -1.06]);
        let momento = Momento {
            t,
            ojos: a.ojos,
            adorno: a.adorno,
            puesto: 1.0,
            bota: a.bota,
            tiembla: a.tiembla,
            ..Momento::QUIETO
        };
        figura::dibujar(&mut trazo, &a.pose, &momento);
        trazo.imagen().2
    }

    /// Una por emoción, y las faenas.
    fn aires() -> Vec<(String, Aire)> {
        let emociones = Emocion::TODAS
            .into_iter()
            .map(|e| (format!("{e:?}"), e.aire()));
        let faenas = Faena::RONDA
            .into_iter()
            .map(|f| (format!("{f:?}"), f.aire()));
        emociones.chain(faenas).collect()
    }

    fn cambian(uno: &[u8], otro: &[u8]) -> usize {
        uno.iter()
            .zip(otro)
            .filter(|(a, b)| a.abs_diff(**b) > 60)
            .count()
    }

    #[test]
    fn cada_emocion_se_ve_distinta_y_su_bucle_no_tiene_costura() {
        let todos: Vec<_> = aires()
            .into_iter()
            .map(|(n, a)| (n, con_aire(&a, 1.0), a))
            .collect();
        for (i, (uno, dibujo, aire)) in todos.iter().enumerate() {
            for (otro, suyo, _) in &todos[i + 1..] {
                let cambian = cambian(dibujo, suyo);
                assert!(
                    cambian > 300,
                    "{uno} y {otro} se parecen demasiado: {cambian}"
                );
            }
            let salta = cambian(&con_aire(aire, 0.0), &con_aire(aire, VUELTA));
            assert!(salta < 12, "{uno} salta al volver a empezar: {salta}");
        }
    }

    #[test]
    fn siente_lo_que_oye_lo_dice_y_se_le_pasa() {
        let mut b = Banco::nuevo();
        b.u.oir(Emocion::Miedo);
        b.pasar(1.0, Gesto::Piensa, None);
        assert_eq!((b.u.adorno, b.u.ojos), (Adorno::Fantasma, Ojos::Puntitos));
        assert_eq!(b.u.dicho.as_ref().map(|d| d.ritmo), Some(Ritmo::Tiembla));
        // Se le pasa, y sigue con lo suyo: una faena detrás de otra.
        b.pasar(f64::from(SIENTE) + 1.0, Gesto::Piensa, None);
        assert_ne!(b.u.adorno, Adorno::Fantasma);
        let mut vistos = vec![];
        for _ in 0..80 {
            b.pasar(0.5, Gesto::Trabaja, None);
            if b.u.puesto > 0.9 && !vistos.contains(&b.u.adorno) {
                vistos.push(b.u.adorno);
            }
        }
        for adorno in [Adorno::Ordenador, Adorno::Catalejo, Adorno::Nada] {
            assert!(vistos.contains(&adorno), "{adorno:?} no sale: {vistos:?}");
        }
        // Lo que espera una respuesta no se tapa con una mueca.
        b.u.oir(Emocion::Risa);
        b.pasar(1.0, Gesto::Pregunta, None);
        assert_eq!((b.u.adorno, b.u.ojos), (Adorno::Nada, Ojos::Suyos));
    }

    #[test]
    fn al_tocarla_responde_cada_vez_propone_y_si_no_paran_se_marea() {
        let mut b = Banco::nuevo();
        let mut ideas = 0;
        for _ in 0..12 {
            b.u.tocar();
            b.pasar(0.4, Gesto::Quieta, None);
            assert!(b.u.poder > 0.0 && b.u.humor.is_some());
            ideas += usize::from(b.u.dicho.as_ref().is_some_and(|d| d.idea.is_some()));
            b.pasar(4.0, Gesto::Quieta, None);
        }
        assert_eq!(ideas, 6, "una de cada dos veces");
        for _ in 0..9 {
            b.u.tocar();
            b.pasar(0.1, Gesto::Quieta, None);
            if b.u.humor.is_some_and(|h| h.emocion == Emocion::Mareo) {
                return;
            }
        }
        panic!("no se marea");
    }

    #[test]
    fn va_nadando_de_un_sitio_a_otro_y_se_puede_dar_la_vuelta() {
        let (grande, chica) = ([600.0, 160.0, 348.0, 305.0], [280.0, 640.0, 138.0, 116.0]);
        let mut b = Banco::nuevo();
        b.pasar(0.1, Gesto::Quieta, None);
        b.u.colocar(Encuadre::Entera, grande);
        assert!(b.u.vuelo.is_none(), "la primera vez está ahí y ya");
        b.u.colocar(Encuadre::Entera, [610.0, 170.0, 348.0, 305.0]);
        assert!(b.u.vuelo.is_none(), "la ventana ha cambiado de medida");
        b.u.colocar(Encuadre::Busto, chica);
        assert!(b.u.vuelo.is_some() && b.u.ve.get() == 0.0);
        b.u.oir(Emocion::Miedo);
        b.pasar(0.1, Gesto::Piensa, None);
        b.pasar(f64::from(NADO) * 0.45, Gesto::Piensa, None);
        let a_medias = |u: &Undine| {
            let v = u.vuelo.as_ref().expect("sigue nadando");
            let c = v.viaje.camara(v.u);
            [0, 1].map(|i| v.caja[i] + c.en[i] * UNIDAD_DEL_VUELO)
        };
        let antes = a_medias(&b.u);
        b.u.colocar(Encuadre::Entera, grande);
        let luego = a_medias(&b.u);
        assert!(
            (antes[0] - luego[0]).hypot(antes[1] - luego[1]) < 2.0,
            "{antes:?} {luego:?}"
        );
        b.pasar(f64::from(NADO + FUNDE) + 0.1, Gesto::Quieta, None);
        assert!(b.u.vuelo.is_none() && b.u.ve.get() == 1.0);
        assert!(b.u.dicho.is_some(), "lo que iba a decir lo dice al llegar");
        // Con calma no nada: está donde tiene que estar.
        (b.u.dicho, b.u.humor) = (None, None);
        assert!(!b.u.avanzar(b.t + 0.1, true, true, Gesto::Quieta, None, None));
        b.u.colocar(Encuadre::Busto, chica);
        assert!(b.u.vuelo.is_none() && b.u.ve.get() == 1.0);
    }

    #[test]
    fn se_apaga_solo_donde_hay_algo_que_leer() {
        // Cien por cincuenta puntos de dos, desde el (40, 60), y la fila que no es dibujo.
        let mut puntos = [200, 100, 0, 255].repeat(100 * 50);
        puntos.extend([128, 128, 128, 255].repeat(100));
        apagar(
            &mut puntos,
            100,
            2.0,
            [40.0, 60.0],
            [100.0, 90.0, 60.0, 20.0],
        );
        let azul = |x: f32, y: f32| {
            let (c, f) = ((x - 40.0) / 2.0, (y - 60.0) / 2.0);
            puntos[(f as usize * 100 + c as usize) * 4 + 2]
        };
        assert_eq!(azul(130.0, 100.0), 255, "debajo del texto");
        assert!((1..255).contains(&azul(167.0, 100.0)), "al acercarse");
        for [x, y] in [[60.0, 100.0], [190.0, 100.0], [130.0, 140.0]] {
            assert_eq!(azul(x, y), 0, "lejos, como siempre: {x}, {y}");
        }
        assert!(puntos.chunks(4).all(|p| p[0] != 0 && p[3] == 255));
        assert!(puntos[100 * 50 * 4..].chunks(4).all(|p| p[2] == 128));
        // Fuera de la imagen no hay nada que apagar.
        apagar(
            &mut puntos,
            100,
            2.0,
            [40.0, 60.0],
            [-500.0, 900.0, 60.0, 20.0],
        );
    }

    /// Se mete en el mar y sale con su movimiento de siempre; quieta, se funde. Lo que iba a decir lo dice al salir.
    #[test]
    fn se_aparta_metiendose_en_el_mar_y_vuelve() {
        for calma in [false, true] {
            let mut b = Banco::nuevo();
            let correr = |b: &mut Banco, segundos: f64| {
                let fin = b.t + segundos;
                while b.t < fin {
                    b.t += 1.0 / 60.0;
                    let _ = b.u.avanzar(b.t, true, calma, Gesto::Quieta, None, None);
                }
            };
            correr(&mut b, 0.5);
            assert!(b.u.ve.get() == 1.0 && !b.u.sumergida());
            b.u.aparta = true;
            correr(&mut b, 0.1);
            assert!(!b.u.sumergida(), "calma {calma}: no desaparece de golpe");
            correr(&mut b, f64::from(HUNDE));
            assert!(b.u.sumergida() && b.u.cede == 1.0, "calma {calma}");
            assert!(!b.u.avanzar(b.t + 0.1, true, calma, Gesto::Quieta, None, None));
            (b.u.aparta, b.u.sube) = (false, true);
            b.u.decir("Ya estoy", None, Ritmo::Bota);
            correr(&mut b, f64::from(SALE) + 0.2);
            assert!(
                !b.u.sube && b.u.ve.get() == 1.0 && b.u.sale > 0.99 && b.u.cede == 0.0,
                "calma {calma}"
            );
            assert!(b.u.dicho.is_some(), "calma {calma}: lo dice al salir");
        }
    }

    #[test]
    fn cada_gesto_se_ve_distinto() {
        let todos = Gesto::TODOS.map(|g| puntos(g, 1.0));
        for (i, uno) in todos.iter().enumerate() {
            for (j, otro) in todos.iter().enumerate().skip(i + 1) {
                let cambian = uno
                    .iter()
                    .zip(otro)
                    .filter(|(a, b)| a.abs_diff(**b) > 60)
                    .count();
                assert!(
                    cambian > 300,
                    "{:?} y {:?} se parecen demasiado: {cambian}",
                    Gesto::TODOS[i],
                    Gesto::TODOS[j]
                );
            }
        }
    }

    /// Lo mismo con cada prenda: se distinguen, y ninguna da un salto al volver a empezar.
    #[test]
    fn cada_prenda_se_ve_distinta() {
        let con = |traje: Traje, t: f32| {
            let mut trazo = Trazo::nuevo(146, 128, 0.02, [-1.58, -1.06]);
            let momento = Momento {
                t,
                traje,
                vestido: 1.0,
                ..Momento::QUIETO
            };
            figura::dibujar(&mut trazo, &Pose::QUIETA, &momento);
            trazo.imagen().2
        };
        let todas: Vec<Traje> = vestuario::PRENDAS.iter().filter_map(|(.., t)| *t).collect();
        assert_eq!(con(Traje::Suyo, 1.0), puntos(Gesto::Quieta, 1.0));
        for (i, una) in todas.iter().enumerate() {
            for otra in &todas[i + 1..] {
                let cambian = cambian(&con(*una, 1.0), &con(*otra, 1.0));
                assert!(cambian > 300, "{una:?} y {otra:?}: {cambian}");
            }
            let salta = cambian(&con(*una, 0.0), &con(*una, VUELTA));
            assert!(salta < 12, "{una:?} salta: {salta}");
        }
    }

    /// El ánimo se le nota cuando no pasa nada, sin dar saltos, y lo deja en cuanto se le habla.
    #[test]
    fn el_animo_se_nota_en_la_calma_y_se_va_al_hablarle() {
        for animo in Animo::TODOS {
            let mut b = Banco::nuevo();
            b.u.fondo.animo = Some(animo);
            b.pasar(2.0, Gesto::Quieta, None);
            assert_eq!(b.u.fondo.cuerpo, Cuerpo::SUYO, "{animo:?}: aún no");
            b.pasar(4.0, Gesto::Quieta, None);
            let (pose, _) = b.u.fondo.postura().expect("ya se le nota");
            assert_eq!(b.u.adorno, Adorno::Nada, "sin nada en las manos");
            assert!(pose.gota == 0.0 && b.u.va[17][0] < 0.2, "{animo:?}");
            b.pasar(1.5, Gesto::Escucha, None);
            assert!(b.u.fondo.postura().is_none());
            assert!(b.u.fondo.cuerpo.peso.abs() < 0.02, "{animo:?}");
        }
        // Con calma, y sin saber qué hora es, está como siempre.
        let mut b = Banco::nuevo();
        b.pasar(5.0, Gesto::Quieta, None);
        assert_eq!(b.u.piezas()[17], Pose::QUIETA.gota);
    }

    fn en_la_charla(textos: &[(Rol, &str)]) -> State {
        let mut s = State {
            pantalla: Pantalla::Asistente,
            mensajes: textos
                .iter()
                .map(|(rol, t)| crate::state::Mensaje::nuevo(*rol, *t))
                .collect::<Vec<_>>()
                .into(),
            ..State::default()
        };
        s.undine.otra_vista(true);
        s.undine.sitio.set(Some([400.0, 300.0]));
        s.undine.oscuro.set(Some(true));
        s
    }

    /// Pasan `segundos` con la app delante.
    fn vueltas_de(s: &mut State, t: &mut f64, segundos: f64) {
        let fin = *t + segundos;
        while *t < fin {
            *t += 1.0 / 60.0;
            texto_al_dia(s, *t, true, false);
            let _ = vuelta(s, *t, true, false);
        }
    }

    /// Lo que ya estaba no se dice; lo nuevo sale letra a letra moviendo la boca, y con un clic se enseña entero.
    #[test]
    fn contesta_hablando_y_un_clic_lo_ensena_todo() {
        let texto = "He encontrado la que buscabas, y está en español. ¿La pongo ahora mismo?";
        let mut s = en_la_charla(&[(Rol::Usuario, "hola"), (Rol::Asistente, texto)]);
        let mut t = 0.0;
        vueltas_de(&mut s, &mut t, 0.5);
        assert!(s.undine.habla.is_none() && se_lee(&s, 1, texto) == texto);
        let nuevo = |rol, t: &str| crate::state::Mensaje::nuevo(rol, t);
        s.mensajes.push(nuevo(Rol::Usuario, "otra"));
        s.mensajes.push(nuevo(Rol::Asistente, texto));
        assert!(texto_al_dia(&mut s, t, true, false).falta);
        assert_eq!(se_lee(&s, 3, texto), "", "no se ve entero un instante");
        vueltas_de(&mut s, &mut t, 0.8);
        let va = se_lee(&s, 3, texto).len();
        assert!((4..texto.len() / 2).contains(&va), "{va}");
        let mut abre = 0.0_f32;
        for _ in 0..30 {
            vueltas_de(&mut s, &mut t, 1.0 / 60.0);
            abre = abre.max(s.undine.momento().boca[0]);
        }
        assert!(abre > 0.5, "mueve la boca: {abre}");
        que_acabe(&mut s);
        assert_eq!(se_lee(&s, 3, texto), texto);
        vueltas_de(&mut s, &mut t, 1.5);
        assert!(s.undine.momento().habla < 0.01, "y la cierra");
        // Ha preguntado: se queda con esa cara hasta que se le contesta o se cansa.
        assert!(!s.undine.hablando() && s.undine.al_hablar().pregunta > 0.9);
        assert!(s.undine.va[CEJAS][0] > 1.4, "las cejas arriba");
        vueltas_de(&mut s, &mut t, 17.0);
        assert!(s.undine.habla.is_none());
    }

    const LARGA: &str = "He encontrado siete copias, y la que más gente comparte está en español. Dura una hora y cuarto, \
                         pesa poco y se ve bien. Las otras son más pequeñas, pero dos no dicen el idioma y una está \
                         cortada por el final. ¿Te bajo la primera o prefieres que siga buscando?";

    /// La respuesta sale entera pase lo que pase con ella, con el agua, con la voz o con la ventana.
    #[test]
    fn el_texto_no_depende_de_nada() {
        type Pasa = fn(&mut State, f64) -> (bool, bool);
        let casos: [(&str, f64, Pasa); 9] = [
            // La voz no suena nunca en las pruebas: aquí es un Mac sin salida de sonido.
            ("con la voz encendida y sin salida", 7.0, |_, _| {
                (true, false)
            }),
            ("con el volumen a cero", 7.0, |s, _| {
                s.preferencias.volumen_voz = 0;
                (true, false)
            }),
            ("con la voz apagada", 7.0, |s, _| {
                s.preferencias.voz_undine = Some(false);
                (true, false)
            }),
            ("sin sitio donde dibujarla", 7.0, |s, _| {
                s.undine.sitio.set(None);
                s.undine.antes = None;
                (true, false)
            }),
            ("en modo tranquilo", 0.0, |s, _| {
                s.tranquilo = true;
                (true, true)
            }),
            ("con movimiento reducido", 0.0, |s, _| {
                s.oceano.quieto.set(true);
                (true, true)
            }),
            ("con la ventana tapada", 0.0, |_, _| (false, false)),
            ("si se tapa a mitad", 1.1, |_, t| (t < 1.0, false)),
            ("si se va a otra pantalla a mitad", 1.1, |s, t| {
                if t > 1.0 {
                    s.pantalla = Pantalla::Descargas;
                }
                (true, false)
            }),
        ];
        for (caso, tope, pasa) in casos {
            let mut s = en_la_charla(&[(Rol::Usuario, "hola")]);
            s.undine.a_la_vista = true;
            pasa(&mut s, 0.0);
            texto_al_dia(&mut s, 0.0, true, false);
            s.mensajes
                .push(crate::state::Mensaje::nuevo(Rol::Asistente, LARGA));
            let mut t = 0.0;
            loop {
                let (visible, calma) = pasa(&mut s, t);
                texto_al_dia(&mut s, t, visible, calma);
                if se_lee(&s, 1, LARGA) == LARGA {
                    break;
                }
                assert!(
                    t <= tope,
                    "{caso}: a los {t:.1} s se lee «{}»",
                    se_lee(&s, 1, LARGA)
                );
                t += 1.0 / 60.0;
            }
        }
    }

    /// Un enlace sale entero desde el principio. Con una tarjeta en la misma respuesta se dice letra a letra, más vivo.
    #[test]
    fn lo_que_se_copia_sale_entero_y_con_tarjetas_va_mas_vivo() {
        let nuevo = |t: &str| crate::state::Mensaje::nuevo(Rol::Asistente, t);
        for (tarjeta, texto) in [
            (true, "Esta es la que mejor se ve, de 1927."),
            (false, "Está en https://archive.org/x"),
        ] {
            let mut s = en_la_charla(&[(Rol::Usuario, "hola")]);
            s.undine.a_la_vista = true;
            texto_al_dia(&mut s, 0.0, true, false);
            if tarjeta {
                let mut m = nuevo("");
                m.busqueda = Some(1);
                s.mensajes.push(m);
            }
            s.mensajes.push(nuevo(texto));
            let como = texto_al_dia(&mut s, 0.02, true, false);
            let h = s.undine.habla.as_ref().expect("lo dice");
            assert_eq!((h.viva, h.entera), (tarjeta, !tarjeta), "{texto}");
            assert_eq!(como.falta, tarjeta);
            let lee = se_lee(&s, s.mensajes.len() - 1, texto);
            assert_eq!(lee == texto, !tarjeta, "«{lee}»");
        }
    }

    /// Si las vueltas dejan de llegar, la primera que llegue lo enseña todo; y al volver a la charla está entero.
    #[test]
    fn tras_un_paron_sale_entero_y_se_pide_pintar() {
        let mut s = en_la_charla(&[(Rol::Usuario, "hola")]);
        s.undine.a_la_vista = true;
        texto_al_dia(&mut s, 0.0, true, false);
        s.mensajes
            .push(crate::state::Mensaje::nuevo(Rol::Asistente, LARGA));
        for n in 1..60 {
            assert!(texto_al_dia(&mut s, f64::from(n) / 60.0, true, false).falta);
        }
        assert!(se_lee(&s, 1, LARGA).len() < LARGA.len());
        // Un minuto sin vueltas, y además tapada.
        let como = texto_al_dia(&mut s, 61.0, false, false);
        assert!(como.urge && como.cambia && !como.falta, "{como:?}");
        assert_eq!(se_lee(&s, 1, LARGA), LARGA);
        assert!(!texto_al_dia(&mut s, 61.1, false, false).urge, "ya pintado");
        s.pantalla = Pantalla::Descargas;
        texto_al_dia(&mut s, 62.0, true, false);
        s.pantalla = Pantalla::Asistente;
        texto_al_dia(&mut s, 63.0, true, false);
        assert_eq!(se_lee(&s, 1, LARGA), LARGA, "al volver no lo repite");
    }

    /// Con la app entera: llega una respuesta y acaba pintada, sin que nadie toque nada.
    #[test]
    fn en_la_app_la_ultima_respuesta_acaba_pintada_entera() {
        let mut rt = crate::app_aislada().headless_runtime((1120.0, 740.0), rune::Env::default());
        rt.update(|s, _| {
            s.pantalla = Pantalla::Asistente;
            s.mensajes
                .push(crate::state::Mensaje::nuevo(Rol::Usuario, "hola"));
        });
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        rt.update(|s, _| {
            s.mensajes
                .push(crate::state::Mensaje::nuevo(Rol::Asistente, LARGA));
        });
        for _ in 0..60 * 7 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(se_lee(&rt.state, 1, LARGA), LARGA);
        assert!(!rt.state.undine.esconde.get(), "lo pintado es lo entero");
    }

    /// «Mi abuelo, que ya no está»: se pone seria al leerlo, sin esperar al modelo; ni dice nada mientras piensa, ni saca
    /// nada, ni sonríe. Al rato de hablar de otra cosa se le pasa.
    #[test]
    fn con_algo_triste_escucha_desde_que_lo_lee() {
        let mut s = en_la_charla(&[(Rol::Usuario, "hola"), (Rol::Asistente, "¡Hola!")]);
        let mut t = 0.0;
        vueltas_de(&mut s, &mut t, 0.5);
        let dice = |s: &mut State, que: &str| {
            s.mensajes
                .push(crate::state::Mensaje::nuevo(Rol::Usuario, que));
            s.pensando = true;
        };
        dice(&mut s, "Esa la veía siempre con mi abuelo, que ya no está.");
        // Quince segundos pensando, que es cuando salían los dichos y las faenas.
        for i in 0..150 {
            vueltas_de(&mut s, &mut t, 0.1);
            assert!(delicada(&s), "desde la primera vuelta");
            assert!(s.undine.dicho.is_none(), "«Casi lo veo…»");
            assert_eq!(s.undine.aire().adorno, Adorno::Nada);
            assert!(i < 10 || s.undine.va[SONRIE][0] < 0.1, "sonríe a los {i}");
        }
        // Aunque el modelo se despiste, ese mensaje sigue siendo triste.
        assert!(siente(&mut s, "alegría", "mucho", false));
        assert!(delicada(&s) && s.undine.humor.is_none());
        s.mensajes.push(crate::state::Mensaje::nuevo(
            Rol::Asistente,
            "Lo siento mucho. Aquí estoy.",
        ));
        s.pensando = false;
        vueltas_de(&mut s, &mut t, 6.0);
        assert!(s.undine.va[SONRIE][0] < 0.1, "al callarse tampoco");
        for (otra, sigue) in [("Gracias", true), ("Ponme algo", true), ("De risa", false)] {
            dice(&mut s, otra);
            vueltas_de(&mut s, &mut t, 0.3);
            assert_eq!(delicada(&s), sigue, "{otra}");
            s.pensando = false;
        }
    }

    /// Mientras lo dice tampoco se ven los asteriscos, y la negrita va solo donde ya se lee.
    #[test]
    fn lo_que_dice_a_medias_se_pinta_sin_marcas() {
        let texto = "Hay **tres copias** y una es buena, creo yo.";
        let mut s = en_la_charla(&[(Rol::Usuario, "hola")]);
        let mut t = 0.0;
        vueltas_de(&mut s, &mut t, 0.1);
        s.mensajes
            .push(crate::state::Mensaje::nuevo(Rol::Asistente, texto));
        let entero = crate::directo::dibujado(texto).0;
        let mut a_medias = 0;
        for _ in 0..90 {
            vueltas_de(&mut s, &mut t, 1.0 / 60.0);
            let (ve, marcas) = se_ve(&s, 1, texto);
            assert_eq!(ve, entero, "lo que falta ya está en su sitio");
            // En orden, sin pisarse, y sin tinta todo lo que va detrás de lo dicho.
            assert!(marcas.windows(2).all(|p| p[0].end <= p[1].start));
            let falta = |m: &&rune::Span| m.color == Some(Color::TRANSPARENT);
            let Some(corta) = marcas.iter().find(falta).map(|m| m.start) else {
                continue;
            };
            let sin_tinta: u32 = marcas.iter().filter(falta).map(|m| m.end - m.start).sum();
            assert_eq!(sin_tinta as usize, entero.len() - corta as usize);
            a_medias += usize::from(corta > 0);
        }
        assert!(a_medias > 20, "{a_medias}");
    }

    #[test]
    fn con_calma_o_en_otra_pantalla_lo_que_contesta_sale_entero() {
        for cambia in [
            (|s| s.tranquilo = true) as fn(&mut State),
            |s| s.preferencias.undine = false,
            |s| s.pantalla = Pantalla::Descargas,
        ] {
            let mut s = en_la_charla(&[]);
            let mut t = 0.0;
            vueltas_de(&mut s, &mut t, 0.2);
            cambia(&mut s);
            s.mensajes
                .push(crate::state::Mensaje::nuevo(Rol::Asistente, "Ya está."));
            assert_eq!(se_lee(&s, 0, "Ya está."), "Ya está.");
        }
    }

    /// Lo que dice el modelo manda sobre las palabras sueltas; lo que pasa en la app, sobre los dos; y se le pasa despacio.
    #[test]
    fn siente_lo_que_se_habla_y_le_dura() {
        let mut s = en_la_charla(&[(Rol::Usuario, "hola")]);
        let mut t = 0.0;
        vueltas_de(&mut s, &mut t, 0.2);
        assert!(!siente(&mut s, "melancolía", "normal", true));
        assert!(!delicada(&s), "lo que no está en la lista no cambia nada");
        s.undine.oir(Emocion::Risa);
        assert!(siente(&mut s, "tristeza", "normal", false));
        assert!(s.undine.humor.is_none(), "la risa era de oídas");
        vueltas_de(&mut s, &mut t, 2.0);
        assert!(s.undine.piezas()[SONRIE] < -0.2, "se le nota en la cara");
        // Llega una descarga: eso va antes, y después vuelve.
        s.undine.sentir(Emocion::Contenta, 1.0);
        assert!(siente(&mut s, "tristeza", "normal", false));
        assert!(s.undine.humor.is_some());
        vueltas_de(&mut s, &mut t, 20.0);
        assert!(s.undine.rato.is_none(), "no se pone a bailar");
        assert!(s.undine.piezas()[SONRIE] < -0.2);
        vueltas_de(&mut s, &mut t, 90.0);
        assert!(s.undine.sentido.is_none(), "se le ha pasado");
    }

    #[test]
    fn con_algo_delicado_ni_prendas_ni_saltos_ni_ocurrencias() {
        let mut s = en_la_charla(&[(Rol::Usuario, "hola")]);
        "detective".clone_into(&mut s.preferencias.traje);
        let mut t = 0.0;
        vueltas_de(&mut s, &mut t, 1.0);
        assert_eq!(s.undine.percha.puesto, Traje::Detective);
        s.undine.sentir_con(Emocion::Fiesta, 9.0, Fuerza::Mucho);
        assert!(siente(&mut s, "ternura", "mucho", true) && delicada(&s));
        vueltas_de(&mut s, &mut t, 150.0);
        let u = &s.undine;
        assert_eq!((u.percha.puesto, u.adorno), (Traje::Suyo, Adorno::Nada));
        assert!(u.rato.is_none() && u.dicho.is_none() && u.pirueta == 0.0);
        // La charla cambia, y vuelve a ser la de siempre.
        assert!(siente(&mut s, "alegría", "normal", false) && !delicada(&s));
        vueltas_de(&mut s, &mut t, 1.0);
        assert_eq!(s.undine.percha.puesto, Traje::Detective);
    }

    /// Lo pequeño se celebra poco y lo grande, más; y se sigue reconociendo.
    #[test]
    fn cada_emocion_tiene_tres_fuerzas() {
        for e in Emocion::TODAS {
            let aire = e.aire();
            let poco = aire.con_fuerza(Fuerza::Apenas);
            let mucho = aire.con_fuerza(Fuerza::Mucho);
            assert!(poco.bota <= aire.bota && aire.bota <= mucho.bota, "{e:?}");
            assert_eq!((poco.adorno, mucho.adorno), (aire.adorno, aire.adorno));
            let quieta = |a: &Aire| -> f32 {
                let (de, a) = (Pose::QUIETA.piezas(), a.pose.piezas());
                de.iter().zip(a).map(|(x, y)| (x - y).abs()).sum()
            };
            assert!(quieta(&poco) < quieta(&aire) + 0.5, "{e:?}");
        }
    }

    /// Todos sus ritmos caben en la vuelta: al volver a empezar no da un salto.
    #[test]
    fn el_bucle_no_tiene_costura() {
        for gesto in Gesto::TODOS {
            let (antes, luego) = (puntos(gesto, 0.0), puntos(gesto, VUELTA));
            let peor = antes.iter().zip(&luego).map(|(a, b)| a.abs_diff(*b)).max();
            assert!(peor < Some(12), "{gesto:?} salta: {peor:?}");
        }
    }

    /// Cada emoción tiene tres momentos que se distinguen, y mientras dura pasa por todos.
    #[test]
    fn cada_emocion_se_mueve_de_un_momento_a_otro() {
        for e in Emocion::TODAS {
            let aire = e.aire();
            let suyos = [aire.pose, e.otros()[0], e.otros()[1]]
                .map(|pose| con_aire(&Aire { pose, ..aire }, 1.0));
            for (i, j) in [(0, 1), (0, 2), (1, 2)] {
                let cambian = cambian(&suyos[i], &suyos[j]);
                assert!(cambian > 120, "{e:?}: {i} y {j} casi iguales: {cambian}");
            }
            let mut h = Humor {
                emocion: e,
                queda: 9.0,
                lleva: 0.0,
                fuerza: Fuerza::Normal,
                de_oidas: false,
            };
            let mut vistas = vec![];
            for i in 0..40 {
                h.lleva = i as f32 * e.compas() / 4.0;
                let pose = h.aire().pose;
                if !vistas.contains(&pose) {
                    vistas.push(pose);
                }
            }
            assert_eq!(vistas.len(), 3, "{e:?}");
        }
    }

    /// Cada cosa que usa tiene su gesto; si tarda, cruza los dedos, y luego sigue con la ronda.
    #[test]
    fn se_la_ve_hacer_lo_que_hace() {
        for (herramienta, adorno) in [
            ("buscar", Adorno::Lupa),
            ("leer_pagina", Adorno::Libro),
            ("bajar", Adorno::Bulto),
            ("plan", Adorno::Pluma),
        ] {
            let mut b = Banco::nuevo();
            b.pasar(0.5, Gesto::Piensa, None);
            b.u.usa = Faena::de_la_herramienta(herramienta).map(|f| (f, 0.0));
            b.pasar(1.5, Gesto::Piensa, None);
            assert_eq!(b.u.adorno, adorno, "{herramienta}");
            b.pasar(f64::from(TARDA_EN_SALIR), Gesto::Piensa, None);
            assert_eq!(b.u.ojos, Ojos::Apretados, "{herramienta}");
            b.pasar(5.0, Gesto::Piensa, None);
            assert!(b.u.usa.is_none());
        }
        // Al acabar no se queda con ello en la mano.
        let mut b = Banco::nuevo();
        b.u.usa = Some((Faena::Carga, 0.0));
        b.pasar(1.5, Gesto::Quieta, None);
        assert!(b.u.usa.is_none() && b.u.adorno != Adorno::Bulto);
    }

    /// Sin que nadie le pida nada se entretiene, no repite el último, y lo deja en cuanto se le habla.
    #[test]
    fn se_entretiene_sola_y_lo_deja_en_cuanto_se_le_habla() {
        let mut b = Banco::nuevo();
        let mut vistos: Vec<Rato> = vec![];
        for _ in 0..(150.0 / 0.25) as usize {
            b.pasar(0.25, Gesto::Quieta, None);
            if let Some(r) = b.u.rato
                && vistos.last() != Some(&r.cual)
            {
                vistos.push(r.cual);
            }
        }
        assert!(vistos.len() >= 5, "{vistos:?}");
        assert!(vistos.windows(2).all(|p| p[0] != p[1]), "{vistos:?}");
        while b.u.rato.is_none() {
            b.pasar(0.25, Gesto::Quieta, None);
        }
        b.pasar(0.1, Gesto::Escucha, None);
        assert!(b.u.rato.is_none() && !b.u.hunde);
        assert_eq!(b.u.gesto, Gesto::Escucha);
    }

    /// Todos sus ratos acaban, y ninguno la deja bajo el agua ni dando saltos entre un paso y otro.
    #[test]
    fn cada_rato_empieza_y_acaba() {
        for r in Rato::TODOS {
            let mut b = Banco::nuevo();
            b.pasar(0.1, Gesto::Quieta, None);
            b.u.empezar_paso(r, 0);
            let dura: f32 = r.pasos().iter().map(|p| p.dura).sum();
            assert!((3.0..12.0).contains(&dura), "{r:?} dura {dura}");
            b.pasar(f64::from(dura) + 0.3, Gesto::Quieta, None);
            assert!(b.u.rato.is_none(), "{r:?} no acaba");
            b.pasar(f64::from(SALE), Gesto::Quieta, None);
            assert!(b.u.sale > 0.99, "{r:?} se queda dentro");
        }
    }
}
