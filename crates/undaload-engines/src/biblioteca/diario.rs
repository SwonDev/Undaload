//! Lo que se ha hecho con los archivos, para deshacerlo. Se apunta antes de tocar nada: si la app se cierra
//! a mitad, al abrir otra vez se vuelve atrás.

use std::collections::HashSet;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::Result;
use crate::engine::EstadoDescarga;
use crate::manager::copia::TorrentGuardado;
use crate::store::{Descarga, motor_a_str, motor_de_str};

/// Un cambio hecho con uno o varios archivos.
#[derive(Clone, Debug, PartialEq)]
pub struct Apunte {
    pub id: i64,
    /// Segundos Unix.
    pub cuando: i64,
    /// Cómo se cuenta: «Mover 3 archivos a Cine».
    pub titulo: String,
    pub pasos: Vec<Paso>,
    pub estado: Estado,
}

/// En qué quedó.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Estado {
    /// Apuntado y sin acabar: si está así al abrir, se cortó.
    AMedias,
    Hecho,
    Deshecho,
}

impl Apunte {
    /// De dónde a dónde ha vuelto cada uno de los que se movieron, al deshacerlo.
    #[must_use]
    pub fn vueltas(&self) -> Vec<(PathBuf, PathBuf)> {
        let mueven = self.pasos.iter().rev().filter(|p| p.mueve());
        mueven.map(|p| (p.a.clone(), p.de.clone())).collect()
    }
}

impl Estado {
    pub(crate) fn clave(self) -> &'static str {
        match self {
            Self::AMedias => "a-medias",
            Self::Hecho => "hecho",
            Self::Deshecho => "deshecho",
        }
    }
}

/// Lo que se ha hecho con uno.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Paso {
    /// Dónde estaba, o de dónde salió la copia.
    pub de: PathBuf,
    /// Dónde está ahora.
    pub a: PathBuf,
    pub como: Como,
    /// Cómo es lo que quedó en `a`: si ha cambiado, no es lo que se hizo y no se toca.
    pub senas: Option<Senas>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Como {
    /// Se movió o cambió de nombre.
    Movido,
    /// Es una copia; el original sigue en su sitio.
    Copia,
    /// La carpeta `a` la creó la app para esto.
    Carpeta,
    /// Lo movió o le cambió el nombre el motor que lo comparte: se deshace por él.
    PorSuMotor {
        infohash: String,
        /// Es un archivo suelto de un torrent, por su ruta dentro.
        dentro: Option<PathBuf>,
    },
    /// Está en la Papelera.
    Papelera {
        /// Con qué vuelve a compartirse, si era un torrent.
        torrent: Option<Box<TorrentGuardado>>,
        /// Cómo constaba en la lista, si era una descarga terminada de otro motor. Los apuntes de antes no lo llevan.
        #[serde(default)]
        ficha: Option<Box<DeLista>>,
        /// El infohash de un torrent que aún bajaba: al volver, sigue.
        #[serde(default)]
        seguia: Option<String>,
        /// Ya no está allí, y no lo ha devuelto la app. Se queda por lo que lleva de los que iban con él.
        #[serde(default)]
        ida: bool,
        /// Se ha pedido borrarlo para siempre: si falta, no se lo ha llevado nadie.
        #[serde(default)]
        borrandose: bool,
    },
}

/// Una descarga terminada, para volver a ponerla en la lista.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeLista {
    pub infohash: String,
    pub nombre: String,
    pub motor: String,
    pub tamano: Option<u64>,
    pub ruta: Option<String>,
}

impl From<Descarga> for DeLista {
    fn from(d: Descarga) -> Self {
        Self {
            infohash: d.infohash,
            nombre: d.nombre,
            motor: motor_a_str(d.motor).to_owned(),
            tamano: d.tamano,
            ruta: d.ruta,
        }
    }
}

impl From<DeLista> for Descarga {
    fn from(d: DeLista) -> Self {
        Self {
            infohash: d.infohash,
            nombre: d.nombre,
            motor: motor_de_str(&d.motor),
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: d.tamano,
            ruta: d.ruta,
        }
    }
}

/// Con qué se reconoce un archivo que se ha dejado en un sitio.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Senas {
    pub inodo: u64,
    pub tamano: u64,
    pub modificado: i64,
    pub carpeta: bool,
}

impl Senas {
    /// Las de lo que hay en una ruta; nada si no hay nada.
    #[must_use]
    pub fn de(ruta: &Path) -> Option<Self> {
        let m = ruta.symlink_metadata().ok()?;
        Some(Self {
            inodo: m.ino(),
            tamano: if m.is_dir() { 0 } else { m.len() },
            modificado: if m.is_dir() { 0 } else { m.mtime() },
            carpeta: m.is_dir(),
        })
    }

    /// ¿Es una copia de lo que tiene esas otras? De una carpeta no se sabe. Hay discos que guardan la hora de
    /// dos en dos segundos.
    fn es_copia_de(&self, otras: &Self) -> bool {
        !self.carpeta
            && !otras.carpeta
            && self.inodo != otras.inodo
            && self.tamano == otras.tamano
            && self.modificado.abs_diff(otras.modificado) <= 2
    }
}

/// Las dos carpetas sin lo último que tengan igual: de «/Volumes/Cine/Series» y «/Volumes/Películas/Series», los discos.
fn sin_lo_comun<'a>(mut una: &'a Path, mut otra: &'a Path) -> (&'a Path, &'a Path) {
    while let (Some(a), Some(b)) = (una.parent(), otra.parent())
        && una.file_name() == otra.file_name()
    {
        (una, otra) = (a, b);
    }
    (una, otra)
}

/// El disco de una ruta, o de lo que quede de ella.
fn disco(ruta: &Path) -> Option<u64> {
    ruta.ancestors()
        .find_map(|r| r.symlink_metadata().ok())
        .map(|m| m.dev())
}

impl Paso {
    /// Uno recién hecho, con las señas de lo que ha quedado.
    pub(crate) fn hecho(de: PathBuf, a: PathBuf, como: Como) -> Self {
        let senas = Senas::de(&a);
        Self { de, a, como, senas }
    }

    /// Lo que se hizo en `vieja`, si esa carpeta es ahora `nueva`. Dice si cambia algo.
    pub(crate) fn pasar_a(&mut self, vieja: &Path, nueva: &Path, menos: &HashSet<String>) -> bool {
        if matches!(&self.como, Como::PorSuMotor { infohash, .. } if menos.contains(infohash)) {
            return false;
        }
        let antes = self.clone();
        let en = |r: &Path, de: &Path, a: &Path| Some(a.join(r.strip_prefix(de).ok()?));
        let en_ella = |r: &mut PathBuf| {
            if let Some(ahora) = en(r, vieja, nueva) {
                *r = ahora;
            }
        };
        en_ella(&mut self.de);
        if let Como::Papelera { torrent, ficha, .. } = &mut self.como {
            // La Papelera es del disco, y no de la carpeta. Si es otro disco, lo tirado se quedó en el de antes.
            let (disco, otro) = sin_lo_comun(vieja, nueva);
            if let Some(a) = en(&antes.a, disco, otro)
                && self.senas.is_some()
                && Senas::de(&a) == self.senas
            {
                self.a = a;
            }
            if let Some(t) = torrent {
                let mut carpeta = PathBuf::from(&t.carpeta);
                en_ella(&mut carpeta);
                t.carpeta = carpeta.to_string_lossy().into_owned();
            }
            if let Some(ruta) = ficha.as_mut().and_then(|f| f.ruta.as_mut()) {
                let mut suya = PathBuf::from(&*ruta);
                en_ella(&mut suya);
                *ruta = suya.to_string_lossy().into_owned();
            }
        } else {
            en_ella(&mut self.a);
            // En otro disco es una copia: con las señas de antes parecería que ha cambiado.
            if let Some((suyas, hay)) = self.senas.zip(Senas::de(&self.a))
                && self.a != antes.a
                && (hay.es_copia_de(&suyas) || hay.carpeta && suyas.carpeta)
            {
                self.senas = Some(hay);
            }
        }
        *self != antes
    }

    /// ¿Sigue en `a` lo mismo que se dejó?
    pub(crate) fn sigue(&self) -> bool {
        self.senas.is_some() && Senas::de(&self.a) == self.senas
    }

    /// Lo que se tiró vuelve a estar en su sitio, y no lo ha devuelto la app: desde el Finder, o la app se cerró a la mitad.
    pub(crate) fn ha_vuelto(&self) -> bool {
        self.senas.is_some() && Senas::de(&self.de) == self.senas
    }

    /// Cambia algo de sitio, sin dejar nada en el de antes.
    pub(crate) fn mueve(&self) -> bool {
        matches!(self.como, Como::Movido | Como::PorSuMotor { .. })
    }

    /// ¿Va de un disco a otro? Entonces lo que hay en `a` es una copia.
    pub(crate) fn entre_discos(&self) -> bool {
        disco(&self.de) != disco(&self.a)
    }

    /// Lo que hay en el sitio de antes es lo mismo que se dejó en `a`, y sobra uno.
    pub(crate) fn sobra_la_copia(&self) -> bool {
        self.como == Como::Movido
            && self
                .senas
                .zip(Senas::de(&self.de))
                .is_some_and(|(puesta, original)| puesta.es_copia_de(&original))
    }

    /// El mismo archivo con otras mayúsculas: para el disco, los dos sitios son uno.
    fn solo_cambian_las_mayusculas(&self) -> bool {
        self.de.parent() == self.a.parent()
            && nombre(&self.de).to_lowercase() == nombre(&self.a).to_lowercase()
            && Senas::de(&self.de).is_some_and(|s| Some(s.inodo) == self.senas.map(|s| s.inodo))
    }

    /// ¿Queda algo en su sitio de antes?
    pub(crate) fn sigue_el_original(&self) -> bool {
        self.de.symlink_metadata().is_ok() && !self.solo_cambian_las_mayusculas()
    }

    /// Este paso con el sitio en el que acabó de verdad, si se dio. De uno que solo consta que se iba a dar, las
    /// señas son las del original: entre discos lo que queda es una copia, y si el nombre estaba cogido, lleva
    /// otro.
    pub(crate) fn donde_quedo(&self) -> Option<Self> {
        let suyas = self.senas?;
        if self.sigue() {
            return Some(self.clone());
        }
        if !self.mueve() || self.de.symlink_metadata().is_ok() {
            return None;
        }
        let en = |a: PathBuf, senas| Self {
            a,
            senas: Some(senas),
            ..self.clone()
        };
        if self.entre_discos() {
            let hay = Senas::de(&self.a).filter(|h| h.es_copia_de(&suyas))?;
            return Some(en(self.a.clone(), hay));
        }
        let hay = std::fs::read_dir(self.a.parent()?).ok()?;
        hay.flatten()
            .map(|e| e.path())
            .find(|r| Senas::de(r) == Some(suyas))
            .map(|r| en(r, suyas))
    }

    /// Deshace uno que no pasa por ningún motor.
    ///
    /// # Errors
    /// Si ya no es lo que se dejó, su sitio de antes está cogido o el disco no deja. Entonces se queda como
    /// está.
    pub(crate) fn deshacer(&self) -> Result<super::Apartado> {
        if self.como == Como::Carpeta {
            // Si tiene algo que no es suyo, se queda, y con ello cómo la tenía puesta en el Finder.
            let ajustes = std::ffi::OsStr::new(".DS_Store");
            let vacia = std::fs::read_dir(&self.a)
                .is_ok_and(|mut hay| hay.all(|e| e.is_ok_and(|e| e.file_name() == ajustes)));
            if vacia {
                let _ = std::fs::remove_file(self.a.join(ajustes));
                let _ = std::fs::remove_dir(&self.a);
            }
            return Ok(super::Apartado::default());
        }
        if !self.sigue() {
            return Err(self.ya_no_es());
        }
        if self.como == Como::Copia {
            // Es una copia que hizo la app y nadie ha tocado: el original sigue.
            return if self.senas.is_some_and(|s| s.carpeta) {
                // De una carpeta no se sabe si alguien ha guardado algo dentro: a la Papelera, no se borra.
                crate::salud::tirar(&self.a)?;
                Ok(super::Apartado::default())
            } else {
                std::fs::remove_file(&self.a)?;
                Ok(super::Apartado::default())
            };
        }
        if self.sigue_el_original() {
            return Err(format!("en su sitio de antes ya hay otro «{}»", nombre(&self.de)).into());
        }
        let carpeta = self.de.parent().ok_or("no tiene carpeta")?;
        std::fs::create_dir_all(carpeta)?;
        if self.solo_cambian_las_mayusculas() {
            std::fs::rename(&self.a, &self.de)?;
            return Ok(super::Apartado::default());
        }
        let (_, copiada) = super::llevar_todo(&self.a, carpeta, &nombre(&self.de))?;
        if copiada {
            return super::retirar(&self.a);
        }
        Ok(super::Apartado::default())
    }

    fn ya_no_es(&self) -> Box<dyn std::error::Error + Send + Sync> {
        if self.a.symlink_metadata().is_err() {
            format!("«{}» ya no está donde se dejó", nombre(&self.a)).into()
        } else {
            format!("«{}» ha cambiado desde entonces", nombre(&self.a)).into()
        }
    }
}

pub(crate) fn nombre(ruta: &Path) -> String {
    ruta.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
