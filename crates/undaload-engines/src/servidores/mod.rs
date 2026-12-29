//! Lo que la persona tiene en su Jellyfin o en su Emby: las películas, las series y los vídeos de un servidor de
//! casa, que salen en la Biblioteca junto a los del Mac.
//!
//! - [`cliente`]: habla con el servidor. Solo con uno de casa, y nunca le sigue a otro sitio.
//! - [`certificado`]: qué se hace con uno del que macOS no se fía.
//! - [`rutas`]: el nombre y la carpeta que tendría cada cosa si estuviera en un disco. Con ellos se reconoce qué
//!   episodio es, igual que con un archivo.
//! - [`lector`]: lee un vídeo del servidor por trozos, tal cual está.
//! - [`buscar`]: pregunta en la red de casa quién hay.
//!
//! La contraseña se usa una vez y se suelta. Lo que queda es el testigo que da el servidor, que guarda la interfaz en
//! el Llavero: aquí solo está en la memoria.

mod buscar;
pub(crate) mod certificado;
mod cliente;
mod lector;
mod rutas;

#[cfg(test)]
pub(crate) mod de_mentira;
#[cfg(test)]
mod tests;

use std::fmt;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub use buscar::buscar;
pub use certificado::{Certificado, Pega};
pub(crate) use cliente::Cliente;
pub(crate) use cliente::{camino_de_subtitulos, camino_del_video};
pub(crate) use lector::{Abriendo, EnServidor, LectorLejano, PorRangos};
pub(crate) use rutas::van_juntos;
pub use rutas::{de_que_servidor, es_de_servidor};

/// Quién lo hace: los dos vienen del mismo sitio y se hablan casi igual.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tipo {
    #[default]
    Jellyfin,
    Emby,
}

impl Tipo {
    #[must_use]
    pub fn nombre(self) -> &'static str {
        match self {
            Self::Jellyfin => "Jellyfin",
            Self::Emby => "Emby",
        }
    }
}

/// Uno que está en la red de casa, o el que hay en la dirección que ha escrito la persona.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hallado {
    /// Con qué se reconoce, se le ponga la dirección que se le ponga.
    pub id: String,
    pub nombre: String,
    /// «http://192.168.1.20:8096».
    pub direccion: String,
    pub tipo: Tipo,
}

/// Uno en el que se ha entrado.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Servidor {
    pub id: String,
    pub nombre: String,
    pub direccion: String,
    pub tipo: Tipo,
    /// Quién es la persona para él.
    pub usuario: String,
    pub usuario_nombre: String,
    /// Con qué se presenta este Mac. Es uno por servidor y al azar: con el mismo no se podría entrar con dos
    /// usuarios, y no dice nada del Mac.
    pub dispositivo: String,
    /// La huella del certificado que la persona ha dicho que es el suyo. Vale para esta dirección, con su puerto, y entonces no
    /// vale ningún otro. Sin ella decide macOS.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub huella: Option<String>,
}

/// Lo que consta de algo que se ha empezado a ver.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Marca {
    pub visto: bool,
    /// Por dónde se iba.
    pub segundo: f64,
    /// Cuándo se vio, en segundos Unix. Cero si no se sabe.
    pub cuando: i64,
}

impl Marca {
    /// Está igual de visto, se viera cuando se viera. Los servidores redondean por dónde se iba.
    pub(crate) fn dice_lo_mismo(self, otra: Self) -> bool {
        self.visto == otra.visto && (self.segundo - otra.segundo).abs() < 2.0
    }
}

/// Unos subtítulos que el servidor tiene en su propio archivo. Los que van dentro del vídeo llegan con él.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subtitulo {
    pub indice: u32,
    pub ruta: PathBuf,
}

/// Un vídeo del servidor.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pieza {
    /// El nombre que tendría en un disco. Empieza por una carpeta que no existe en ningún Mac.
    pub ruta: PathBuf,
    /// Qué es para el servidor, y cuál de sus copias.
    pub item: String,
    pub fuente: String,
    /// Cero si el servidor no lo dice.
    pub tamano: u64,
    /// Segundos Unix.
    pub anadido: i64,
    pub duracion: Option<f64>,
    pub subtitulos: Vec<Subtitulo>,
    /// Qué es para el servidor la obra entera: la serie de un episodio, o él mismo.
    pub obra: Option<String>,
    pub marca: Marca,
    /// El servidor dice que es para adultos.
    pub adulta: bool,
}

impl Pieza {
    /// Su número en la Biblioteca. Los del Mac son positivos. No depende de cómo se llame: si el servidor le cambia el
    /// título, sigue siendo la misma, con su favorito y sus colecciones.
    #[must_use]
    pub fn id(&self) -> i64 {
        let servidor = de_que_servidor(&self.ruta).unwrap_or_default();
        let senas = format!("{servidor}\0{}\0{}", self.item, self.fuente);
        let huella = crate::hash::sha256_bytes(senas.as_bytes());
        let corta = i64::from_str_radix(&huella[..15], 16).unwrap_or(1);
        -corta.max(1)
    }
}

/// Lo que se le cuenta al servidor.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Aviso {
    /// Se empieza a ver desde este segundo.
    Empieza(f64),
    /// Va por este, y si está en pausa.
    Va(f64, bool),
    /// Se ha dejado de ver en este.
    Acaba(f64),
    /// La persona lo ha dado por visto, o ha dicho que no lo está.
    Visto(bool),
}

impl Aviso {
    /// De qué habla, para que lo último de una cosa no borre lo de la otra.
    pub(crate) fn clase(self) -> &'static str {
        match self {
            Self::Visto(_) => "visto",
            Self::Empieza(_) | Self::Va(..) | Self::Acaba(_) => "sitio",
        }
    }

    /// Lo que se le puede contar más tarde si ahora no contesta. Lo demás solo vale mientras se ve.
    fn se_guarda(self) -> bool {
        matches!(self, Self::Acaba(_) | Self::Visto(_))
    }
}

/// Lo que se quedó sin contar porque el servidor no contestaba.
#[derive(Clone, Debug, PartialEq)]
pub struct Pendiente {
    pub item: String,
    pub fuente: String,
    pub aviso: Aviso,
    pub cuando: i64,
}

impl Pendiente {
    pub(crate) fn se_puede_guardar(&self) -> bool {
        self.aviso.se_guarda()
    }
}

/// Lo que ha cambiado en un servidor desde la última vez.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Repaso {
    /// Hay algo que antes no había, o al revés.
    pub cambia: bool,
    /// Cuántas cosas tiene.
    pub cuantas: usize,
    /// Lo que se ha visto en otro aparato: cómo está ahora y cómo estaba. Sin nada, no se sabía.
    pub vistas: Vec<(Pieza, Option<Marca>)>,
}

/// Por qué no se ha podido hablar con él.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fallo {
    /// Está apagado, o este Mac no está en casa.
    NoContesta,
    /// El testigo ya no vale: hay que volver a entrar.
    SinPermiso,
    /// Su certificado no vale, y solo la persona sabe si es el suyo. No se le ha mandado nada.
    Certificado(Box<Certificado>),
    /// Quien hizo su certificado lo ha anulado. A eso la persona no puede decir que sí, y no se le ha mandado nada.
    Anulado,
    /// Lo demás, dicho para la persona.
    Otro(String),
}

impl fmt::Display for Fallo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoContesta => "Ese servidor no contesta",
            Self::SinPermiso => "El servidor pide volver a entrar",
            Self::Certificado(_) => "Este Mac no se fía del certificado de ese servidor",
            Self::Anulado => {
                "El certificado de ese servidor está anulado por quien lo hizo: puede que quien contesta no sea él. No se le ha mandado nada"
            }
            Self::Otro(motivo) => motivo,
        })
    }
}

impl Fallo {
    /// ¿Es de todo el servidor, y no de una cosa suelta? Entonces lo suyo deja de estar a la vista, y lo que faltaba por
    /// contarle se queda para cuando vuelva.
    pub(crate) fn es_de_todo(&self) -> bool {
        match self {
            Self::NoContesta | Self::SinPermiso | Self::Certificado(_) | Self::Anulado => true,
            Self::Otro(_) => false,
        }
    }
}

impl std::error::Error for Fallo {}

/// ¿Se le puede poner a una dirección? Lo que dice un servidor de lo suyo no puede llevar a otro sitio.
fn vale_de_id(id: &str) -> bool {
    (1..=80).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

/// Lo que va con un vídeo: los demás episodios de su serie y los subtítulos de todos.
pub(crate) fn al_lado(piezas: &[Pieza]) -> Vec<(PathBuf, u64)> {
    let mut suyos: Vec<(PathBuf, u64)> = piezas
        .iter()
        .flat_map(|p| {
            let subtitulos = p.subtitulos.iter().map(|s| (s.ruta.clone(), 1));
            std::iter::once((p.ruta.clone(), p.tamano)).chain(subtitulos)
        })
        .collect();
    suyos.sort();
    suyos
}
