//! Lo que una versión le deja dicho a la siguiente, en `arranque.json`.
//!
//! Lo leen y lo escriben versiones distintas: los nombres y lo que significan no pueden cambiar. Lo que
//! esta versión no conozca se conserva.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use undaload_sistema::procesos;

use crate::vigia;

use crate::anotar;

/// Cómo se ha hecho el cambio.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Via {
    /// Al cerrar la app. La próxima vez que se abra será la nueva.
    AlCerrar,
    /// La app se ha cerrado para abrirse ya puesta al día.
    Reabriendo,
}

/// Un cambio de versión entregado.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Entrega {
    pub(crate) de: String,
    pub(crate) a: String,
    pub(crate) via: Via,
    /// Huella del paquete, para no volver a instalar el mismo si falla.
    #[serde(default)]
    pub(crate) huella: String,
    /// El proceso que lo pone, mientras no se sepa que ha acabado.
    #[serde(default)]
    pub(crate) quien: u32,
    /// Cuándo empezó ese proceso. Las versiones de antes no lo apuntaban, y entonces es cero.
    #[serde(default)]
    pub(crate) desde: u64,
    /// Ya se ha vuelto a pedir al abrir la app.
    #[serde(default)]
    pub(crate) retomada: bool,
}

impl Entrega {
    /// ¿Sigue ahí quien lo iba a poner?
    pub(crate) fn hay_quien(&self) -> bool {
        // El número solo no basta: si el Mac se apagó a medias, tras reiniciar puede ser de cualquier otro.
        procesos::empezo(self.quien).is_some_and(|d| self.desde == 0 || self.desde == d)
            && procesos::orden_de(self.quien).is_some_and(|o| vigia::es_quien_la_pone(&o))
    }
}

/// Un primer arranque que aún no se ha dado por bueno.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Estreno {
    pub(crate) version: String,
    pub(crate) intentos: u32,
    /// Ya se ha visto algo.
    #[serde(default)]
    pub(crate) visto: bool,
    /// Se ha cerrado bien antes de darse por bueno.
    #[serde(default)]
    pub(crate) cerrado: bool,
}

/// Una versión que no ha podido quedarse.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vuelta {
    /// La que no arrancó.
    pub de: String,
    /// La que ha vuelto.
    pub a: String,
    /// Si la nueva llegó a abrirse; si no, no se tocó nada.
    pub abierta: bool,
}

/// Un paquete que no ha pasado el ensayo en este Mac. Sin recordarlo se bajaría entero cada vez que se abre la app.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Descartada {
    pub(crate) version: String,
    /// Huella del paquete.
    pub(crate) huella: String,
    /// El macOS que pide, si ha sido por eso.
    #[serde(default)]
    pub(crate) pide: Option<String>,
    /// El macOS con el que se ensayó: con otro puede ir.
    #[serde(default)]
    macos: String,
    /// Cuándo, en segundos desde 1970.
    #[serde(default)]
    cuando: u64,
}

/// Un paquete bueno que macOS no ha dejado poner. Sin contarlo se bajaría entero en cada apertura, para nada.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Fallida {
    pub(crate) version: String,
    pub(crate) huella: String,
    /// Cuántas veces seguidas.
    pub(crate) veces: u32,
    /// Cuándo la última, en segundos desde 1970.
    pub(crate) cuando: u64,
}

/// Con dos seguidas ya no es mala suerte: se deja descansar un día.
const SEGUIDAS: u32 = 2;
const DESCANSA: u64 = 24 * 60 * 60;

impl Fallida {
    /// La que sigue a `antes`, si es el mismo paquete.
    pub(crate) fn otra_vez(antes: Option<Self>, version: &str, huella: &str) -> Self {
        let veces = antes.filter(|a| a.huella == huella).map_or(0, |a| a.veces);
        Self {
            version: version.to_owned(),
            huella: huella.to_owned(),
            veces: veces.saturating_add(1),
            cuando: segundos(),
        }
    }

    /// ¿Hay que dejarla descansar?
    pub(crate) fn descansa(&self) -> bool {
        self.veces >= SEGUIDAS && segundos().abs_diff(self.cuando) < DESCANSA
    }
}

/// Un cambio de paquete en un disco que no lo hace de un paso. Está apuntado mientras dura: si se corta, con esto se
/// acaba al abrir la que haya quedado.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Mudanza {
    /// Donde va la app.
    pub(crate) sitio: PathBuf,
    /// Donde espera la de antes, entera y a la vista, hasta que está la nueva.
    pub(crate) aparte: PathBuf,
}

/// Lo que se recuerda: si falló por algo de este Mac, puede haberse arreglado.
const SE_RECUERDA: u64 = 7 * 24 * 60 * 60;

impl Descartada {
    pub(crate) fn ahora(version: &str, huella: &str, pide: Option<String>) -> Self {
        Self {
            version: version.to_owned(),
            huella: huella.to_owned(),
            pide,
            macos: crate::mac::version_del_mac(),
            cuando: segundos(),
        }
    }

    /// ¿Sigue contando? Con otro macOS, o pasados unos días, se le da otra oportunidad.
    pub(crate) fn vale(&self) -> bool {
        self.macos == crate::mac::version_del_mac()
            && segundos().abs_diff(self.cuando) < SE_RECUERDA
    }
}

fn segundos() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Registro {
    /// Última versión que ha arrancado bien.
    pub(crate) confirmada: Option<String>,
    pub(crate) entrega: Option<Entrega>,
    pub(crate) estreno: Option<Estreno>,
    /// Pendiente de contar a la persona.
    pub(crate) vuelta: Option<Vuelta>,
    /// La ventana estaba cerrada: tiene que seguir cerrada.
    pub(crate) sin_ventana: bool,
    /// Requisito de firma de la última que arrancó: con él recuerda macOS lo que se le permite.
    pub(crate) firma: Option<String>,
    /// Versión cuyas novedades ya se han visto.
    pub(crate) novedades: Option<String>,
    /// La última que no pasó el ensayo.
    pub(crate) descartada: Option<Descartada>,
    /// La última que no se ha podido poner.
    pub(crate) fallida: Option<Fallida>,
    pub(crate) mudanza: Option<Mudanza>,
    /// Este arranque lo ha pedido uno que se encontró la app cambiada por debajo. Dos veces seguidas, no.
    pub(crate) relevo: bool,
    #[serde(flatten)]
    pub(crate) otras: serde_json::Map<String, serde_json::Value>,
}

/// En la app apuntan a la vez la interfaz y algún hilo suyo: sin turno, uno pisaría lo del otro. Entre procesos no hace
/// falta, porque quien escribe tiene los datos.
static TURNO: Mutex<()> = Mutex::new(());

impl Registro {
    /// El de la carpeta; vacío si no hay o no se entiende, y entonces consta en el diario.
    pub(crate) fn leer(carpeta: &Path) -> Self {
        Self::abrir(carpeta).unwrap_or_else(|e| {
            anotar(format_args!("no se entiende lo apuntado: {e}"));
            Self::default()
        })
    }

    /// El de la carpeta; vacío solo si no hay.
    ///
    /// # Errors
    /// Si está y no se puede leer o no se entiende.
    pub(crate) fn abrir(carpeta: &Path) -> std::io::Result<Self> {
        match std::fs::read(ruta(carpeta)) {
            Ok(datos) => Ok(serde_json::from_slice(&datos)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }

    pub(crate) fn guardar(&self, carpeta: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(carpeta)?;
        crate::copia::escribir_entero(&ruta(carpeta), &serde_json::to_vec_pretty(self)?)
    }

    /// Guarda lo que ya hay, para saber si se puede.
    pub(crate) fn repasar(carpeta: &Path) -> std::io::Result<()> {
        let _turno = TURNO.lock().unwrap_or_else(PoisonError::into_inner);
        Self::leer(carpeta).guardar(carpeta)
    }

    /// Lee, cambia y guarda.
    pub(crate) fn cambiar(carpeta: &Path, como: impl FnOnce(&mut Self)) -> std::io::Result<()> {
        let _turno = TURNO.lock().unwrap_or_else(PoisonError::into_inner);
        let mut registro = Self::leer(carpeta);
        let antes = registro.clone();
        como(&mut registro);
        if registro == antes {
            return Ok(());
        }
        registro.guardar(carpeta)
    }
}

fn ruta(carpeta: &Path) -> PathBuf {
    carpeta.join("arranque.json")
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// `se_ve` escribe desde su hilo mientras la interfaz apunta otra cosa, y el archivo provisional se llama igual para los
    /// dos.
    #[test]
    fn dos_hilos_apuntando_no_pierden_lo_del_otro() {
        let t = crate::pruebas::temporal("registro-a-la-vez");
        let (mut fallos, mut perdidos) = (0, 0);
        for n in 0..200 {
            Registro::default().guardar(&t).expect("limpio");
            let a_la_vez = std::sync::Barrier::new(2);
            let hechos = std::thread::scope(|s| {
                let uno = s.spawn(|| {
                    a_la_vez.wait();
                    Registro::cambiar(&t, |r| r.novedades = Some(format!("0.{n}.0")))
                });
                let dos = s.spawn(|| {
                    a_la_vez.wait();
                    Registro::cambiar(&t, |r| r.relevo = true)
                });
                [uno, dos].map(|h| h.join().expect("hilo"))
            });
            fallos += hechos.iter().filter(|h| h.is_err()).count();
            let r = Registro::leer(&t);
            perdidos += usize::from(r.novedades.is_none() || !r.relevo);
        }
        let _ = std::fs::remove_dir_all(t);
        assert_eq!(
            (fallos, perdidos),
            (0, 0),
            "de 200: sin escribir y con algo perdido"
        );
    }
}
