//! Carpetas iguales entre los Mac de la persona: lo que se pone, se cambia o se quita en una pasa a la otra.
//!
//! De cada archivo se lleva la cuenta de quién lo ha cambiado y cuántas veces. Con ella se sabe si uno ya conocía lo del
//! otro, y entonces se pone lo nuevo, o si los dos lo han cambiado a la vez, y entonces se quedan los dos. No se mira el
//! reloj para decidir si algo se pierde: solo para elegir cuál de los dos conserva el nombre.
//!
//! Cada Mac escribe únicamente en su disco. Aquí están las reglas; en [`disco`], lo que se lee y se escribe.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization as _;

pub mod disco;
mod hacer;

pub use hacer::{Fin, Igualador, Mirada, Tarea, soltar};

/// Entradas en un solo envío.
pub const POR_ENVIO: usize = 500;
/// Lo que admite macOS en una ruta es 1.024, y delante va la carpeta de la persona.
const LARGO: usize = 900;
const HONDO: usize = 60;
/// Nadie tiene más Mac.
const MAX_APARATOS: usize = 32;
/// Quitar de una vez más de estos, si además son la mitad de los que hay, se pregunta antes.
const MUCHOS: usize = 20;

/// Cuántas veces lo ha cambiado cada aparato.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version(BTreeMap<String, u64>);

impl Version {
    /// Lo que se sabía, más un cambio hecho aquí. La cuenta no baja de la hora: un Mac restaurado de una copia vieja
    /// repetiría un número que los demás ya vieron con otra cosa dentro.
    #[must_use]
    pub fn cambiada_en(&self, aparato: &str, ahora: u64) -> Self {
        let mut suya = self.clone();
        let veces = suya.0.entry(aparato.to_owned()).or_default();
        *veces = veces.saturating_add(1).max(ahora);
        suya
    }

    /// Lo que se sabe después de haber visto las dos.
    #[must_use]
    pub fn con(&self, otra: &Self) -> Self {
        let mut junta = self.clone();
        for (aparato, veces) in &otra.0 {
            let mia = junta.0.entry(aparato.clone()).or_default();
            *mia = (*veces).max(*mia);
        }
        junta
    }

    /// `None` si cada una tiene algo que la otra no conocía.
    #[must_use]
    pub fn frente_a(&self, otra: &Self) -> Option<Ordering> {
        let conoce = |una: &Self, otra: &Self| {
            let mut suyos = otra.0.iter();
            suyos.all(|(a, n)| una.0.get(a).copied().unwrap_or_default() >= *n)
        };
        match (conoce(self, otra), conoce(otra, self)) {
            (true, true) => Some(Ordering::Equal),
            (true, false) => Some(Ordering::Greater),
            (false, true) => Some(Ordering::Less),
            (false, false) => None,
        }
    }
}

/// Lo que hay en un sitio de la carpeta.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cosa {
    Archivo {
        tamano: u64,
        /// SHA-256, en hexadecimal.
        suma: String,
        #[serde(default)]
        ejecuta: bool,
    },
    Carpeta,
    /// Un enlace a otra cosa de la misma carpeta.
    Enlace(String),
    /// Se quitó.
    Nada,
}

impl Cosa {
    #[must_use]
    pub fn suma(&self) -> Option<&str> {
        match self {
            Self::Archivo { suma, .. } => Some(suma),
            _ => None,
        }
    }

    #[must_use]
    pub fn tamano(&self) -> u64 {
        match self {
            Self::Archivo { tamano, .. } => *tamano,
            _ => 0,
        }
    }
}

/// Lo que un Mac sabe de un sitio de la carpeta.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entrada {
    /// Dentro de la carpeta, con `/` y las tildes de una sola manera.
    pub ruta: String,
    pub cosa: Cosa,
    pub version: Version,
    /// Cuándo se modificó, en nanosegundos.
    #[serde(default)]
    pub fecha: i64,
    /// Vino de Internet y macOS lo tiene marcado.
    #[serde(default)]
    pub marcado: bool,
    /// Cómo se llama el Mac donde se cambió: va en el nombre de la copia que se queda al lado.
    #[serde(default)]
    pub quien: String,
    /// Lo que había antes del último cambio, si era un archivo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub antes: Option<String>,
}

impl Entrada {
    /// ¿Se puede hacer caso? Viene de otro: lo que no tenga sentido se tira.
    #[must_use]
    pub fn vale(&self) -> bool {
        let suma = |s: &str| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit());
        ruta_vale(&self.ruta)
            && se_pasa(&self.ruta)
            && !self.version.0.is_empty()
            && self.version.0.len() <= MAX_APARATOS
            && self.version.0.keys().all(|a| a.len() <= 128)
            && self.antes.as_deref().is_none_or(suma)
            && self.quien.len() <= 512
            && match &self.cosa {
                Cosa::Archivo { suma: s, .. } => suma(s),
                Cosa::Enlace(a) => enlace_vale(&self.ruta, a),
                Cosa::Carpeta | Cosa::Nada => true,
            }
    }
}

/// Un sitio de dentro de la carpeta, escrito como se escriben aquí.
#[must_use]
pub fn ruta_vale(ruta: &str) -> bool {
    let trozo = |t: &str| {
        !matches!(t, "" | "." | "..") && t.len() <= 255 && !t.contains(|c: char| c.is_control())
    };
    ruta.len() <= LARGO
        && ruta.split('/').count() <= HONDO
        && ruta.split('/').all(trozo)
        && ruta.nfc().eq(ruta.chars())
}

/// Un enlace solo pasa si lleva a otra cosa de la misma carpeta.
#[must_use]
pub fn enlace_vale(ruta: &str, a: &str) -> bool {
    if a.is_empty() || a.len() > LARGO || a.starts_with('/') || a.contains('\0') {
        return false;
    }
    let mut hondo = ruta.split('/').count().saturating_sub(1);
    for trozo in a.split('/') {
        match trozo {
            "" | "." => {}
            ".." if hondo == 0 => return false,
            ".." => hondo -= 1,
            _ => hondo += 1,
        }
    }
    true
}

/// Lo que cada Mac tiene suyo o está a medio llegar no pasa.
#[must_use]
pub fn se_pasa(ruta: &str) -> bool {
    const SUYOS: [&str; 8] = [
        ".DS_Store",
        ".localized",
        "Icon\r",
        ".Trashes",
        ".Spotlight-V100",
        ".fseventsd",
        ".TemporaryItems",
        ".DocumentRevisions-V100",
    ];
    const A_MEDIAS: [&str; 5] = ["crdownload", "part", "partial", "download", "aria2"];
    ruta.split('/').all(|t| {
        let extension = t.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
        !SUYOS.contains(&t)
            && !t.starts_with("._")
            && !t.starts_with("~$")
            && !t.starts_with(disco::DE_PASO)
            && !extension.is_some_and(|e| A_MEDIAS.contains(&e.as_str()))
    })
}

/// Qué hacer aquí con lo que cuenta otro.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paso {
    /// Aquí se sabe eso y más, o le toca al otro.
    Nada,
    /// Hay lo mismo: solo se apunta que los dos lo saben.
    Apuntar,
    /// Se pone lo suyo en el sitio de lo de aquí, que él ya conocía.
    Poner,
    /// Los dos lo han cambiado: lo de aquí se queda al lado con otro nombre y se pone lo suyo.
    Apartar,
}

fn viene_de(una: &Entrada, otra: &Entrada) -> bool {
    una.antes.is_some() && una.antes.as_deref() == otra.cosa.suma()
}

/// Los dos Mac llegan a lo mismo sin preguntarse, lo mire antes el que lo mire: solo actúa el que cede el nombre, y hasta
/// que no lo ha guardado aparte no dice que conoce lo del otro.
#[must_use]
pub fn decidir(mia: Option<&Entrada>, suya: &Entrada) -> Paso {
    let Some(mia) = mia else {
        return match suya.cosa {
            Cosa::Nada => Paso::Apuntar,
            _ => Paso::Poner,
        };
    };
    let igual = mia.cosa == suya.cosa;
    match mia.version.frente_a(&suya.version) {
        Some(Ordering::Greater) => return Paso::Nada,
        Some(Ordering::Equal) if igual => return Paso::Nada,
        Some(Ordering::Less) if !igual => return Paso::Poner,
        _ if igual => return Paso::Apuntar,
        _ => {}
    }
    match (&mia.cosa, &suya.cosa) {
        // Haberlo cambiado manda sobre haberlo quitado.
        (Cosa::Nada, _) => Paso::Poner,
        (_, Cosa::Nada) => Paso::Nada,
        // Lo que tiene cosas dentro no se aparta.
        (Cosa::Carpeta, _) => Paso::Nada,
        (_, Cosa::Carpeta) => Paso::Apartar,
        // Quien escribió encima de lo que tiene el otro ya lo conocía. Si lo dicen los dos, ninguno.
        _ if viene_de(suya, mia) && !viene_de(mia, suya) => Paso::Poner,
        _ if viene_de(mia, suya) && !viene_de(suya, mia) => Paso::Nada,
        _ => {
            let orden = |e: &Entrada| (e.fecha, e.cosa.suma().map(str::to_owned));
            let queda = orden(mia).cmp(&orden(suya));
            // La misma fecha y lo mismo dentro, pero uno se ejecuta y el otro no.
            let queda =
                queda.then_with(|| format!("{:?}", mia.cosa).cmp(&format!("{:?}", suya.cosa)));
            if queda == Ordering::Greater {
                Paso::Nada
            } else {
                Paso::Apartar
            }
        }
    }
}

/// Quitar tantas cosas de una vez puede ser que en el otro Mac se haya vaciado la carpeta sin querer.
#[must_use]
pub fn son_muchos(se_quitan: usize, hay: usize) -> bool {
    se_quitan > MUCHOS && se_quitan * 2 > hay
}

#[cfg(test)]
mod pruebas;
