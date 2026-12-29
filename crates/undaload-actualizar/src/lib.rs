//! Undaload se pone al día sola.
//!
//! `rune-update` mira, comprueba la firma, baja y cambia el paquete. Aquí está lo que le falta:
//!
//! - [`Origen`]: el sitio y las claves. La confianza sale de una firma Ed25519 y no de Apple ni de quien
//!   aloja los archivos.
//! - [`preparar`]: copia la base y los ajustes antes de que una versión nueva los toque y vigila su
//!   primer arranque. Si no sale bien, vuelven la app y los datos de antes, y se dice.
//! - [`Actualizador`]: cuándo se baja, se ensaya y se instala sin estorbar.
//!
//! Lo que depende de macOS está en `mac.rs`; lo demás vale para otros sistemas.

#![forbid(unsafe_code)]

#[cfg(test)]
use undaload_encierro as _;

pub mod ajena;
mod arranque;
mod copia;
mod fuente;
mod mac;
mod novedades;
mod origen;
mod puesta;
mod registro;
mod servicio;
mod vigia;

pub use arranque::{Comienzo, la_quieren_ver, no_esperar_mas, preparar, se_esta_poniendo};
pub use fuente::aceptaria;
pub use mac::{Estorbo, abrir_al_terminar, otra_mas_nueva, pasar_a_aplicaciones};
pub use novedades::{Novedad, POR_VERSION, notas, novedades_de};
pub use origen::{
    APLICACION, CANAL, MANIFIESTO, MARCA, Origen, PIEZA, REPOSITORIO, leer_claves, secuencia,
};
pub use registro::{Via, Vuelta};
pub use rune_update::transport::{HttpRequest, HttpResponse, Transport, TransportError};
pub use servicio::{
    Actualizador, Ajustes, CopiarDatos, Despertador, Estado, Fallo, Libre, POR_LA_FECHA,
    PedirCierre, ensayo_pedido,
};
pub use undaload_sistema::unico::Cerrojo;
pub use vigia::atender;

use std::path::{Path, PathBuf};
use std::time::Duration;

/// Lo que se guarda antes de estrenar una versión: los archivos sueltos de la carpeta y las que digan
/// por dónde iba algo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Datos {
    /// Carpeta de datos de la app.
    pub carpeta: PathBuf,
    /// Nombre de la base.
    pub base: String,
    /// Subcarpetas que también se guardan enteras.
    pub con_estado: Vec<String>,
}

/// Cómo se reabre la app después de reponer la de antes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reabrir {
    /// Como si la abriera la persona: los permisos son de la app y no de quien la lanza.
    Sistema,
    /// Lanzando su ejecutable, para probar sin tocar lo que macOS sabe de las apps instaladas.
    Directo,
}

/// Dónde está cada cosa de la app en marcha.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sitio {
    /// Su versión.
    pub version: String,
    /// El `.app`; nada si se ha lanzado suelta, al desarrollar.
    pub app: Option<PathBuf>,
    /// El ejecutable dentro del `.app`.
    pub ejecutable: PathBuf,
    /// Carpeta de trabajo de las actualizaciones.
    pub carpeta: PathBuf,
    /// Lo que hay que guardar.
    pub datos: Datos,
    /// Cómo se reabre.
    pub reabrir: Reabrir,
    /// Lo que puede tardar una versión nueva en darse por buena. Abrir una base grande lleva segundos, no
    /// minutos.
    pub paciencia: Duration,
    /// La cuenta del Mac de quien la usa.
    pub cuenta: u32,
}

/// Carpeta de trabajo de las actualizaciones, dentro de la de datos.
const CARPETA: &str = "actualizaciones";
/// Nombre con el que se crean carpetas junto a la app cuando está en otro disco.
const NOMBRE: &str = "undaload";

fn anotar(que: impl std::fmt::Display) {
    undaload_sistema::diario::anotar("actualizar", que);
}

impl Sitio {
    /// El de este proceso.
    #[must_use]
    pub fn de_este_proceso(version: &str, datos: Datos) -> Self {
        let exe = std::env::current_exe().and_then(|e| e.canonicalize()).ok();
        let app = exe.as_deref().and_then(mac::paquete_de);
        let ejecutable = exe
            .zip(app.as_deref())
            .and_then(|(exe, app)| exe.strip_prefix(app).ok().map(Path::to_path_buf))
            .unwrap_or_default();
        Self {
            version: version.to_owned(),
            app,
            ejecutable,
            carpeta: datos.carpeta.join(CARPETA),
            datos,
            reabrir: Reabrir::Sistema,
            paciencia: Duration::from_secs(90),
            cuenta: mac::esta_cuenta(),
        }
    }

    /// Copia de la app en marcha, por si hay que volver a ella. Está en el mismo disco que la app: el
    /// cambio es un solo paso, o se hace o no se hace.
    fn anterior(&self, app: &Path) -> PathBuf {
        mac::cerca_de(app, &self.carpeta).join(mac::ANTERIOR)
    }

    fn copia(&self) -> PathBuf {
        self.carpeta.join("datos-de-antes")
    }
}

#[cfg(test)]
mod pruebas {
    use std::path::{Path, PathBuf};

    use undaload_sistema::unico::{Cerrojo, Toma, tomar};

    /// Los datos de `carpeta`, que nadie más tiene.
    pub(crate) fn cerrojo(carpeta: &Path) -> Cerrojo {
        match tomar(carpeta, None).expect("tomar") {
            Toma::Mia(cerrojo) => cerrojo,
            Toma::DeOtra(otra) => panic!("los tiene {otra:?}"),
        }
    }

    /// Una carpeta propia y vacía.
    pub(crate) fn temporal(nombre: &str) -> PathBuf {
        let ruta = std::env::temp_dir().join(format!(
            "undaload-actualizar-{nombre}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&ruta);
        std::fs::create_dir_all(&ruta).expect("carpeta temporal");
        ruta
    }
}
