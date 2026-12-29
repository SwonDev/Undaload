//! Gestión de la base propia de firmas de ClamAV para Undaload.
//!
//! Mantiene una carpeta independiente con `freshclam` (generando su propio `freshclam.conf` con
//! `--config-file` y `--datadir`, espejo oficial `database.clamav.net`), sin tocar `/opt/homebrew`
//! ni el directorio personal del usuario.
//!
//! - Descarga la base la primera vez y la refresca si tiene más de 24 horas.
//! - Lo que se queda a medias se guarda y se sigue por ahí: `paso`.
//! - Si el servidor pide esperar, no se le vuelve a llamar hasta entonces, tampoco al abrir la app otra vez: `espera`.
//! - No bloquea el análisis en curso cuando se invoca [`Firmas::asegurar_en_segundo_plano`].
//! - Garantiza que nunca corran dos descargas a la vez y mata `freshclam` si agota el tiempo.
//! - Busca `clamscan` y `freshclam` en `/opt/homebrew/bin`, `/usr/local/bin`,
//!   `/usr/local/clamav/bin` y `PATH` (una app abierta desde el Finder no hereda el `PATH` de la
//!   terminal).
//! - Con una VPN elegida sale por ella, y no pregunta nada al DNS del sistema: `freshclam` no sabe hacer ninguna de
//!   las dos cosas solo.

use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use tokio::sync::watch;
use undaload_sistema::caja::{Caja, Permisos};
use undaload_sources::net::ReqwestTransport;
use undaload_sources::red_privada::Relevo;

use crate::directa::PoliticaRed;
use crate::por_tor::{Ahora, Tor};
use crate::salida::Salida;
use crate::tunel;

mod espera;
mod paso;
#[cfg(test)]
mod pruebas;

use paso::Paso;

/// Rutas típicas donde macOS instala ClamAV (Homebrew Apple Silicon, Intel, instalador oficial).
const RUTAS_BINARIOS: &[&str] = &[
    "/opt/homebrew/bin",
    "/usr/local/bin",
    "/usr/local/clamav/bin",
];

/// Antigüedad máxima de las firmas antes de refrescarlas (24 horas).
pub(crate) const EDAD_MAX_FIRMAS: u64 = 24 * 60 * 60;

/// Lo que puede ir adelantada una fecha sin que se dude de ella.
const MARGEN_RELOJ: u64 = 60 * 60;

/// Cada cuánto se admite volver a bajar la base entera por estar dañada: son cientos de megas, y el servidor
/// deja de contestar a quien insiste.
const ENTRE_BASES: u64 = 6 * 60 * 60;

/// Sello de la última vez que `freshclam` acabó bien, aunque no hubiera nada nuevo.
const COMPROBADA: &str = "comprobada";
/// Sello de la última vez que se rehízo entera.
const REHECHA: &str = "rehecha";
/// Con qué antivirus y qué lista se vio por última vez que analiza.
const PROBADA: &str = "probada";
/// Dónde espera la dañada mientras se baja otra.
const APARTADA: &str = "apartada";
/// Sello de que el servidor no quiso que se le pidiera por el paso: un tiempo se le pide sin él.
const SIN_PASO: &str = "sin-paso";
const DURA_SIN_PASO: u64 = 30 * 24 * 60 * 60;

/// Sello de la última vez que se probó a renovar.
const INTENTADA: &str = "intentada";
/// Lo que se deja entre dos pruebas que nadie ha pedido: con la lista vieja se probaría con cada archivo analizado.
const ENTRE_INTENTOS: u64 = 5 * 60;

/// Lo que se espera a saber por dónde se va, con la búsqueda privada encendida. Da para entrar en Tor o para avisar de que no.
const ESPERA_A_TOR: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 90 });

/// Lo que puede estar `freshclam` sin que llegue nada.
const TIEMPO_MAX_DESCARGA: Duration = Duration::from_secs(10 * 60);

/// Lo que espera el intermediario a que contesten los nombres.
const PLAZO_NOMBRES: Duration = Duration::from_secs(10);

/// Espejo oficial de ClamAV.
const ESPEJO_CLAMAV: &str = "https://database.clamav.net";

/// Estado de la base propia de firmas de ClamAV.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EstadoFirmas {
    /// No se encontró `clamscan` o `freshclam` en las rutas conocidas ni en `PATH`.
    SinClamav,
    /// Hay una descarga o actualización de firmas en curso.
    Descargando,
    /// Base propia presente y vigente (`fecha` en segundos desde época UNIX).
    AlDia { fecha: u64 },
    /// El servidor ha pedido que no se le llame hasta entonces (segundos desde época UNIX).
    Espera {
        /// Hasta cuándo.
        hasta: u64,
    },
    /// Falló la descarga o la comprobación de la base propia.
    Fallo(String),
}

/// Con qué se renueva la lista con la búsqueda privada encendida, y quien decide qué se hace si Tor no puede. La comparten
/// todas las [`Firmas`] de un mismo gestor.
#[derive(Clone, Default)]
pub struct EnPrivado(Arc<watch::Sender<ConTor>>);

type ConTor = Option<(Tor, Relevo)>;

impl EnPrivado {
    /// Al encenderla o apagarla, lo que se estuviera descargando de la otra manera se corta.
    pub fn poner(&self, con: ConTor) {
        self.0.send_if_modified(|puesto| {
            let cambia = puesto.is_some() != con.is_some();
            if cambia {
                *puesto = con;
            }
            cambia
        });
    }
}

/// Espera a que se sepa por dónde va: Tor puede estar entrando, o estarse avisando de que no puede.
fn por_donde(tor: &Tor, privado: &watch::Receiver<ConTor>) -> Ahora {
    let desde = Instant::now();
    loop {
        let ahora = tor.ahora();
        let ya_no = desde.elapsed() >= ESPERA_A_TOR || privado.has_changed().unwrap_or(true);
        if ya_no || !matches!(ahora, Ahora::No(_)) {
            return ahora;
        }
        thread::sleep(Duration::from_millis(250));
    }
}

/// ¿Ha dicho ClamAV hace poco que no admite a quien llega por Tor?
pub(crate) fn no_admite_tor(carpeta: &Path) -> bool {
    espera::por_tor(carpeta).is_some()
}

struct Interno {
    carpeta: PathBuf,
    clamscan_bin: Option<PathBuf>,
    freshclam_bin: Option<PathBuf>,
    tiempo_max: Duration,
    en_curso: AtomicBool,
    estado: Mutex<EstadoFirmas>,
    salida: Salida,
    en_privado: EnPrivado,
    espejo: String,
    #[cfg(test)]
    espejo_de_tor: Option<String>,
}

/// Gestor clonable de la base propia de firmas ClamAV de la app.
#[derive(Clone)]
pub struct Firmas(Arc<Interno>);

/// El intermediario por el que sale `freshclam` con una VPN elegida cuando no va por el [`Paso`]. Al soltarlo se corta.
struct PorLaVpn {
    tunel: tunel::Tunel,
    _motor: tokio::runtime::Runtime,
}

impl PorLaVpn {
    fn abrir(interfaz: String) -> std::io::Result<Self> {
        // Se llama desde hilos que esperan al programa: el intermediario tiene que andar en otro.
        let motor = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("undaload-firmas")
            .enable_all()
            .build()?;
        let nombres =
            ReqwestTransport::new(PLAZO_NOMBRES, None).with_interface(Some(interfaz.clone()));
        let tunel = motor.block_on(tunel::abrir(
            Arc::new(nombres),
            PoliticaRed::PRODUCCION,
            Arc::new(tunel::Paso::nuevo(true)),
            Some(interfaz),
        ))?;
        Ok(Self {
            tunel,
            _motor: motor,
        })
    }
}

impl Firmas {
    /// Crea un gestor para la base propia en `carpeta`, detectando `clamscan` y `freshclam` en
    /// rutas conocidas de macOS y `PATH`.
    #[must_use]
    pub fn nueva(carpeta: impl Into<PathBuf>) -> Self {
        Self::con_binarios(
            carpeta,
            buscar_binario("clamscan"),
            buscar_binario("freshclam"),
        )
    }

    /// Variante con rutas explícitas de binarios (útil en pruebas unitarias).
    #[must_use]
    pub fn con_binarios(
        carpeta: impl Into<PathBuf>,
        clamscan_bin: Option<PathBuf>,
        freshclam_bin: Option<PathBuf>,
    ) -> Self {
        let carpeta = ruta_absoluta(&carpeta.into());
        let estado = if clamscan_bin.is_none() || freshclam_bin.is_none() {
            EstadoFirmas::SinClamav
        } else if let Some(fecha) = fecha_base(&carpeta) {
            EstadoFirmas::AlDia { fecha }
        } else {
            EstadoFirmas::Fallo("aún no está la lista de virus".to_string())
        };
        Self(Arc::new(Interno {
            carpeta,
            clamscan_bin,
            freshclam_bin,
            tiempo_max: TIEMPO_MAX_DESCARGA,
            en_curso: AtomicBool::new(false),
            estado: Mutex::new(estado),
            salida: Salida::default(),
            en_privado: EnPrivado::default(),
            espejo: ESPEJO_CLAMAV.to_owned(),
            #[cfg(test)]
            espejo_de_tor: None,
        }))
    }

    /// Por dónde se bajan.
    #[must_use]
    pub fn con_salida(self, salida: Salida) -> Self {
        self.rehecho(|i| i.salida = salida)
    }

    /// A quién se le pide.
    fn origen(&self, por_tor: bool) -> &str {
        #[cfg(test)]
        if por_tor && let Some(suyo) = &self.0.espejo_de_tor {
            return suyo;
        }
        let _ = por_tor;
        &self.0.espejo
    }

    /// Quién hace del servidor de ClamAV para quien llega por Tor.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn con_espejo_de_tor(self, espejo: impl Into<String>) -> Self {
        self.rehecho(|i| i.espejo_de_tor = Some(espejo.into()))
    }

    /// Cómo se bajan con la búsqueda privada encendida.
    #[must_use]
    pub fn con_privado(self, en_privado: EnPrivado) -> Self {
        self.rehecho(|i| i.en_privado = en_privado)
    }

    /// Quién hace del servidor de ClamAV.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn con_espejo(self, espejo: impl Into<String>) -> Self {
        self.rehecho(|i| i.espejo = espejo.into())
    }

    /// Configura cuánto puede estar `freshclam` sin que llegue nada.
    #[cfg(test)]
    #[must_use]
    pub fn con_tiempo_max(self, tiempo_max: Duration) -> Self {
        self.rehecho(|i| i.tiempo_max = tiempo_max)
    }

    fn rehecho(self, cambio: impl FnOnce(&mut Interno)) -> Self {
        let mut interno = Interno {
            carpeta: self.0.carpeta.clone(),
            clamscan_bin: self.0.clamscan_bin.clone(),
            freshclam_bin: self.0.freshclam_bin.clone(),
            tiempo_max: self.0.tiempo_max,
            en_curso: AtomicBool::new(self.0.en_curso.load(Ordering::Acquire)),
            estado: Mutex::new(self.estado()),
            salida: self.0.salida.clone(),
            en_privado: self.0.en_privado.clone(),
            espejo: self.0.espejo.clone(),
            #[cfg(test)]
            espejo_de_tor: self.0.espejo_de_tor.clone(),
        };
        cambio(&mut interno);
        Self(Arc::new(interno))
    }

    /// Carpeta donde se guarda la base propia (`--database=<carpeta>`).
    #[must_use]
    pub fn carpeta(&self) -> &Path {
        &self.0.carpeta
    }

    /// Ruta detectada de `clamscan`, si existe.
    #[must_use]
    pub fn clamscan_bin(&self) -> Option<&Path> {
        self.0.clamscan_bin.as_deref()
    }

    /// Estado actual de la base propia.
    #[must_use]
    pub fn estado(&self) -> EstadoFirmas {
        if self.0.clamscan_bin.is_none() || self.0.freshclam_bin.is_none() {
            return EstadoFirmas::SinClamav;
        }
        if self.0.en_curso.load(Ordering::Acquire) {
            return EstadoFirmas::Descargando;
        }
        self.0
            .estado
            .lock()
            .map(|e| e.clone())
            .unwrap_or_else(|e| e.into_inner().clone())
    }

    /// `true` si la carpeta contiene actualmente una base ClamAV utilizable (`main` + `daily`).
    #[must_use]
    pub fn tiene_base(&self) -> bool {
        fecha_base(&self.0.carpeta).is_some()
    }

    /// De cuándo son, en segundos Unix; nada si no hay.
    #[must_use]
    pub fn fecha(&self) -> Option<u64> {
        fecha_base(&self.0.carpeta)
    }

    /// `true` si falta la base o tiene más de 24 horas.
    #[must_use]
    pub fn necesita_actualizacion(&self) -> bool {
        match fecha_base(&self.0.carpeta) {
            None => true,
            Some(fecha) => ahora_secs().saturating_sub(fecha) >= EDAD_MAX_FIRMAS,
        }
    }

    /// Cuándo llegó a este Mac la que hay, en segundos Unix; nada si tiene más de un día. Que `freshclam` compruebe que no hay
    /// otra no la cambia.
    #[must_use]
    pub fn llegada(&self) -> Option<u64> {
        let vale = self.tiene_base() && !self.necesita_actualizacion();
        vale.then(|| llegada(&self.0.carpeta)).flatten()
    }

    /// Qué antivirus y qué lista son estos. Para verlos trabajar hay que cargar la lista entera, que ocupa más de un giga:
    /// mientras no cambien, con una vez basta.
    pub(crate) fn huella_de_la_prueba(&self) -> Option<String> {
        use std::os::unix::fs::MetadataExt as _;
        let programa = self.0.clamscan_bin.as_deref()?.canonicalize().ok()?;
        let suyo = fs::metadata(&programa).ok()?;
        let mut lineas = Vec::new();
        for entrada in fs::read_dir(&self.0.carpeta).ok()? {
            let ruta = entrada.ok()?.path();
            if es_de_la_base(&ruta) {
                let m = fs::metadata(&ruta).ok()?;
                lineas.push(format!(
                    "{} {} {} {}.{} {}.{}",
                    ruta.file_name()?.to_string_lossy(),
                    m.ino(),
                    m.len(),
                    m.mtime(),
                    m.mtime_nsec(),
                    m.ctime(),
                    m.ctime_nsec()
                ));
            }
        }
        lineas.sort();
        // Del programa no se mira cuándo se le cambió el permiso: se le pone otra vez aunque ya lo tenga.
        lineas.push(format!(
            "{} {} {} {}.{}",
            programa.display(),
            suyo.ino(),
            suyo.len(),
            suyo.mtime(),
            suyo.mtime_nsec()
        ));
        lineas.push(env!("CARGO_PKG_VERSION").to_owned());
        Some(lineas.join("\n"))
    }

    /// ¿Ya se vio que analiza con esto mismo?
    pub(crate) fn ya_probada(&self, huella: &str) -> bool {
        fs::read_to_string(self.0.carpeta.join(PROBADA)).is_ok_and(|antes| antes == huella)
    }

    /// Ha analizado bien. Si no se puede apuntar, se vuelve a probar la próxima vez.
    pub(crate) fn dar_por_probada(&self, huella: &str) {
        let _ = fs::write(self.0.carpeta.join(PROBADA), huella);
    }

    /// El antivirus ha fallado al analizar: lo que se vio ya no vale.
    pub(crate) fn olvidar_la_prueba(&self) {
        let _ = fs::remove_file(self.0.carpeta.join(PROBADA));
    }

    /// Renueva la que hay si tiene más de un día, y dice si ha llegado otra. Es lo que se hace solo cada unas horas: si no hay
    /// ninguna, de eso se encarga quien la instala, y lo que se acaba de probar no se repite.
    pub fn renovar_si_toca(&self) -> bool {
        let toca = self.tiene_base()
            && self.necesita_actualizacion()
            && !hace_menos(&self.0.carpeta.join(INTENTADA), ENTRE_INTENTOS);
        if !toca {
            return false;
        }
        let antes = llegada(&self.0.carpeta);
        self.actualizar_bloqueante();
        llegada(&self.0.carpeta) != antes
    }

    /// Lanza la descarga/actualización de firmas en segundo plano si hace falta y no hay otra en
    /// curso. No bloquea el hilo actual. Devuelve `true` si arrancó una nueva descarga.
    pub fn asegurar_en_segundo_plano(&self) -> bool {
        if self.0.clamscan_bin.is_none() || self.0.freshclam_bin.is_none() {
            self.fijar_estado(EstadoFirmas::SinClamav);
            return false;
        }
        if !self.necesita_actualizacion() {
            if let Some(fecha) = fecha_base(&self.0.carpeta) {
                self.fijar_estado(EstadoFirmas::AlDia { fecha });
            }
            return false;
        }
        if let Some(hasta) = espera::leer(&self.0.carpeta) {
            self.fijar_estado(EstadoFirmas::Espera { hasta });
            return false;
        }
        if hace_menos(&self.0.carpeta.join(INTENTADA), ENTRE_INTENTOS) {
            return false;
        }
        if self
            .0
            .en_curso
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return false;
        }
        self.fijar_estado(EstadoFirmas::Descargando);
        let clon = self.clone();
        let spawned = thread::Builder::new()
            .name("undaload-freshclam".to_string())
            .spawn(move || {
                let _guarda = GuardaDescarga(&clon.0.en_curso);
                let nuevo = clon.ejecutar_freshclam();
                clon.fijar_estado(nuevo);
            });
        if let Err(error) = spawned {
            self.0.en_curso.store(false, Ordering::Release);
            self.fijar_estado(EstadoFirmas::Fallo(format!(
                "no se pudo iniciar el hilo de firmas: {}",
                crate::fallos::causa(&error)
            )));
            return false;
        }
        true
    }

    /// Ejecuta la actualización de forma síncrona (útil en pruebas en vivo y CLI). Si ya hay una
    /// descarga activa, devuelve [`EstadoFirmas::Descargando`] sin lanzar otra.
    pub fn actualizar_bloqueante(&self) -> EstadoFirmas {
        if self.0.clamscan_bin.is_none() || self.0.freshclam_bin.is_none() {
            self.fijar_estado(EstadoFirmas::SinClamav);
            return EstadoFirmas::SinClamav;
        }
        if !self.necesita_actualizacion()
            && let Some(fecha) = fecha_base(&self.0.carpeta)
        {
            let ok = EstadoFirmas::AlDia { fecha };
            self.fijar_estado(ok.clone());
            return ok;
        }
        if self
            .0
            .en_curso
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return EstadoFirmas::Descargando;
        }
        self.fijar_estado(EstadoFirmas::Descargando);
        let _guarda = GuardaDescarga(&self.0.en_curso);
        let nuevo = self.ejecutar_freshclam();
        self.fijar_estado(nuevo.clone());
        nuevo
    }

    /// Aparta la base, que está entera por fuera pero el antivirus no la puede usar, y baja otra. Si no se
    /// puede, vuelve la que había.
    ///
    /// `freshclam` no lo arregla solo: mira la versión que dice la cabecera y, si es la última, no baja nada.
    pub fn rehacer_bloqueante(&self) -> EstadoFirmas {
        let carpeta = &self.0.carpeta;
        // Se va a bajar otra entera: si no se puede ahora, se queda la que hay.
        if let Some(hasta) = espera::leer(carpeta) {
            let espera = EstadoFirmas::Espera { hasta };
            self.fijar_estado(espera.clone());
            return espera;
        }
        if hace_menos(&carpeta.join(REHECHA), ENTRE_BASES) {
            let fallo = EstadoFirmas::Fallo(
                "la lista de virus está dañada y la última que se descargó también".to_owned(),
            );
            self.fijar_estado(fallo.clone());
            return fallo;
        }
        let apartada = carpeta.join(APARTADA);
        let _ = fs::remove_dir_all(&apartada);
        if let Err(e) = fs::create_dir_all(&apartada) {
            return EstadoFirmas::Fallo(format!(
                "no se pudo apartar la lista dañada: {}",
                crate::fallos::causa(&e)
            ));
        }
        mover_base(carpeta, &apartada);
        let _ = fs::remove_file(carpeta.join(COMPROBADA));
        let nuevo = self.actualizar_bloqueante();
        if matches!(nuevo, EstadoFirmas::AlDia { .. }) {
            let _ = fs::write(carpeta.join(REHECHA), b"");
        } else if !self.tiene_base() {
            mover_base(&apartada, carpeta);
        }
        let _ = fs::remove_dir_all(&apartada);
        nuevo
    }

    fn fijar_estado(&self, estado: EstadoFirmas) {
        if let Ok(mut guard) = self.0.estado.lock() {
            *guard = estado;
        } else {
            *self.0.estado.lock().unwrap_or_else(|e| e.into_inner()) = estado;
        }
    }

    fn ejecutar_freshclam(&self) -> EstadoFirmas {
        let Some(freshclam) = self.0.freshclam_bin.as_deref() else {
            return EstadoFirmas::SinClamav;
        };
        // El preparador de componentes y el análisis tienen cada uno su `Firmas` sobre la misma
        // carpeta, y dos `freshclam` a la vez se pisan: espera el segundo, y casi siempre se
        // encuentra el trabajo hecho.
        static TURNOS: Mutex<BTreeMap<PathBuf, Arc<Mutex<()>>>> = Mutex::new(BTreeMap::new());
        let turno = TURNOS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(self.0.carpeta.clone())
            .or_default()
            .clone();
        let _turno = turno.lock().unwrap_or_else(|e| e.into_inner());
        if !self.necesita_actualizacion()
            && let Some(fecha) = fecha_base(&self.0.carpeta)
        {
            return EstadoFirmas::AlDia { fecha };
        }
        if let Err(error) = fs::create_dir_all(&self.0.carpeta) {
            return EstadoFirmas::Fallo(format!(
                "no se pudo crear la carpeta de la lista de virus: {}",
                crate::fallos::causa(&error)
            ));
        }
        if let Some(hasta) = espera::leer(&self.0.carpeta) {
            return EstadoFirmas::Espera { hasta };
        }
        let _ = fs::write(self.0.carpeta.join(INTENTADA), b"");
        let mut privado = self.0.en_privado.0.subscribe();
        let con_tor = privado.borrow_and_update().clone();
        if let Some((tor, relevo)) = con_tor {
            match por_donde(&tor, &privado) {
                Ahora::PorTor => {
                    let mut rechazado = espera::por_tor(&self.0.carpeta);
                    if rechazado.is_none() {
                        let hecho = self.pedirla(freshclam, Some(tor), &privado);
                        rechazado = espera::por_tor(&self.0.carpeta);
                        if rechazado.is_none() {
                            return hecho;
                        }
                    }
                    // No lo admite: por la conexión normal, o a esperar si es lo que se ha elegido.
                    if let Some(hasta) = rechazado.filter(|_| !relevo.sigue_si_falla()) {
                        return EstadoFirmas::Espera { hasta };
                    }
                }
                // No puede, y ya se ha avisado.
                Ahora::Normal => {}
                Ahora::No(motivo) => {
                    // No se ha pedido nada: en cuanto se pueda, se prueba.
                    let _ = fs::remove_file(self.0.carpeta.join(INTENTADA));
                    return EstadoFirmas::Fallo(motivo.to_owned());
                }
            }
        }
        self.pedirla(freshclam, None, &privado)
    }

    /// Se la pide a ClamAV con `freshclam`: por Tor o, sin él, por la conexión de la persona.
    fn pedirla(
        &self,
        freshclam: &Path,
        tor: Option<Tor>,
        privado: &watch::Receiver<ConTor>,
    ) -> EstadoFirmas {
        let por_tor = tor.is_some();
        quitar_temporales(&self.0.carpeta);
        let config_path = self.0.carpeta.join("freshclam.conf");
        let log_path = self.0.carpeta.join("freshclam.log");
        let certs_dir = freshclam
            .parent()
            .and_then(Path::parent)
            .map(|raiz| raiz.join("etc").join("certs"))
            .filter(|dir| dir.is_dir());
        let interfaz = self.0.salida.interfaz();
        // Sin el paso, `freshclam` saldría por la conexión de siempre.
        let por_el_paso = por_tor || !hace_menos(&self.0.carpeta.join(SIN_PASO), DURA_SIN_PASO);
        let paso = match por_el_paso
            .then(|| {
                let salida = self.0.salida.clone();
                Paso::abrir(self.origen(por_tor), &self.0.carpeta, salida, tor)
            })
            .transpose()
        {
            Ok(paso) => paso,
            Err(error) => {
                return EstadoFirmas::Fallo(format!(
                    "no se pudo preparar la descarga de la lista de virus: {}",
                    crate::fallos::causa(&error)
                ));
            }
        };
        let vpn = match interfaz
            .clone()
            .filter(|_| paso.is_none())
            .map(PorLaVpn::abrir)
            .transpose()
        {
            Ok(vpn) => vpn,
            Err(error) => {
                return EstadoFirmas::Fallo(format!(
                    "no se pudo preparar la salida por la VPN: {}",
                    crate::fallos::causa(&error)
                ));
            }
        };
        let espejo = paso
            .as_ref()
            .map_or_else(|| self.0.espejo.clone(), Paso::direccion);
        let mut config = format!(
            "DatabaseDirectory {}\n\
DatabaseMirror {espejo}\n\
UpdateLogFile {}\n\
LogTime yes\n\
ConnectTimeout 30\n\
ReceiveTimeout 120\n",
            self.0.carpeta.display(),
            log_path.display()
        );
        if let Some(ref certs) = certs_dir {
            config.push_str(&format!("CVDCertsDirectory {}\n", certs.display()));
        }
        if let Some(vpn) = &vpn {
            config.push_str(&format!(
                "HTTPProxyServer 127.0.0.1\nHTTPProxyPort {}\nHTTPProxyUsername {}\nHTTPProxyPassword {}\n",
                vpn.tunel.puerto(),
                tunel::USUARIO,
                vpn.tunel.clave(),
            ));
        }
        // Lleva la clave de por dónde sale: solo la lee la persona.
        let escrita = crate::amuled::escribir_privado(&config_path, config.as_bytes());
        if let Err(error) = escrita {
            return EstadoFirmas::Fallo(format!(
                "no se pudo guardar lo que necesita el antivirus para renovar su lista: {}",
                crate::fallos::causa(&error)
            ));
        }

        let inicio = Instant::now();
        // La versión que hay la pregunta por DNS al sistema, que lo contaría fuera de la VPN o de Tor.
        let sin_dns = interfaz.is_some() || por_tor;
        let puertos: Vec<u16> = (paso.iter().map(Paso::puerto))
            .chain(vpn.iter().map(|v| v.tunel.puerto()))
            .collect();
        let mut comando = match encerrado(freshclam, &self.0.carpeta, &puertos, !sin_dns) {
            Ok(comando) => comando,
            Err(error) => {
                return EstadoFirmas::Fallo(format!(
                    "el antivirus no ha podido ponerse a renovar su lista: {}",
                    crate::fallos::causa(&error)
                ));
            }
        };
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            // Grupo propio para poder matar también a posibles procesos hijos si expira el tiempo.
            comando.process_group(0);
        }
        comando
            .arg(format!("--config-file={}", config_path.display()))
            .arg(format!("--datadir={}", self.0.carpeta.display()));
        if let Some(ref certs) = certs_dir {
            comando.arg(format!("--cvdcertsdir={}", certs.display()));
            // libclamav lee CVD_CERTS_DIR al autoprobar las bases recién descargadas.
            comando.env("CVD_CERTS_DIR", certs);
        }
        // El paso está en este Mac: no hay intermediario que valga.
        comando.env("no_proxy", "127.0.0.1");
        if sin_dns {
            comando.arg("--no-dns");
        }
        let mut child = match comando
            .arg("--stdout")
            .arg("--no-warnings")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
        {
            Ok(child) => child,
            Err(error) => {
                return EstadoFirmas::Fallo(format!(
                    "el antivirus no ha podido ponerse a renovar su lista: {}",
                    crate::fallos::causa(&error)
                ));
            }
        };

        let _testigo = crate::procesos::Testigo::de(child.id(), true);
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let out_handle = thread::spawn(move || leer_acotado(stdout, 8192));
        let err_handle = thread::spawn(move || leer_acotado(stderr, 8192));

        let resultado = loop {
            // Con una línea lenta tarda lo que tarde, mientras siga llegando.
            let movido = paso.as_ref().map_or(inicio, |p| p.movido().max(inicio));
            if movido.elapsed() >= self.0.tiempo_max {
                matar_grupo_o_proceso(&mut child);
                break Err("la lista de virus tarda demasiado en llegar".to_string());
            }
            if self.0.salida.interfaz() != interfaz || privado.has_changed().unwrap_or(false) {
                matar_grupo_o_proceso(&mut child);
                break Err(
                    "se ha elegido otra red mientras se renovaba la lista de virus".to_string(),
                );
            }
            match child.try_wait() {
                Ok(Some(status)) => break Ok(status),
                Ok(None) => thread::sleep(Duration::from_millis(50)),
                Err(error) => {
                    matar_grupo_o_proceso(&mut child);
                    break Err(format!(
                        "el antivirus ha fallado al renovar su lista: {}",
                        crate::fallos::causa(&error)
                    ));
                }
            }
        };

        let out_txt = out_handle.join().unwrap_or_default();
        let err_txt = err_handle.join().unwrap_or_default();

        if resultado.is_ok() {
            paso::quitar_enteras(&self.0.carpeta);
        }
        quitar_temporales(&self.0.carpeta);
        if paso.as_ref().is_some_and(Paso::rechazado) {
            let _ = fs::write(self.0.carpeta.join(SIN_PASO), b"");
        }
        // Mientras dura la espera, `freshclam` acaba «bien» sin haber mirado nada.
        if let Some(hasta) = espera::leer(&self.0.carpeta)
            && self.necesita_actualizacion()
        {
            return EstadoFirmas::Espera { hasta };
        }

        match resultado {
            Ok(status) if status.success() => {
                if !self.tiene_base() {
                    return EstadoFirmas::Fallo(
                        "el antivirus no ha dejado su lista de virus en su sitio".to_string(),
                    );
                }
                let _ = fs::write(self.0.carpeta.join(COMPROBADA), b"");
                EstadoFirmas::AlDia {
                    fecha: self.fecha().unwrap_or_else(ahora_secs),
                }
            }
            Ok(status) => {
                let detalle = if !err_txt.trim().is_empty() {
                    err_txt.trim()
                } else {
                    out_txt.trim()
                };
                // Lo que cuenta freshclam viene en inglés: se queda en el diario.
                undaload_sistema::diario::anotar(
                    "firmas",
                    format_args!("freshclam salió con código {:?}: {detalle}", status.code()),
                );
                EstadoFirmas::Fallo(match paso.as_ref().and_then(Paso::fallo) {
                    Some(motivo) => format!("no ha llegado la lista de virus: {motivo}"),
                    None => "el antivirus no ha podido renovar su lista de virus".to_string(),
                })
            }
            Err(motivo) => EstadoFirmas::Fallo(motivo),
        }
    }

    /// Hasta cuándo ha pedido el servidor que no se le llame, si aún no ha pasado y hace falta llamarle.
    #[must_use]
    pub fn en_espera(&self) -> Option<u64> {
        espera::leer(&self.0.carpeta).filter(|_| self.necesita_actualizacion())
    }

    /// Lo que se le dice a la persona mientras el servidor pide esperar: hasta cuándo, y con qué se analiza.
    #[must_use]
    pub fn dicho_en_espera(&self, hasta: u64) -> String {
        let espera = hasta_cuando(ahora_secs(), hasta);
        match self.fecha() {
            Some(f) => tf!(
                "{espera}. Mientras, se analiza con la lista del {}",
                en_hora_local(f).0
            ),
            None => tf!("{espera}. Hasta entonces no hay lista de virus, y nada se da por limpio"),
        }
    }
}

/// `ClamAV pide esperar hasta las 11:06`, con el día si no es hoy.
fn hasta_cuando(ahora: u64, hasta: u64) -> String {
    // Un minuto entero de más: a esa hora en punto aún no ha pasado.
    let (dia, hora) = en_hora_local(hasta + 60);
    if dia == en_hora_local(ahora).0 {
        tf!("ClamAV pide esperar hasta las {hora}")
    } else {
        tf!("ClamAV pide esperar hasta el {dia} a las {hora}")
    }
}

/// El día y la hora de este Mac en ese momento: «26 dic» y «11:06».
pub(crate) fn en_hora_local(unix: u64) -> (String, String) {
    let unix = i64::try_from(unix).unwrap_or(i64::MAX);
    // SAFETY: `libc::tm` son enteros y un puntero que `localtime_r` rellena; a cero es un valor válido.
    let mut t: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: los dos punteros son de variables locales que viven durante la llamada.
    unsafe { libc::localtime_r(&raw const unix, &raw mut t) };
    let mes = usize::try_from(t.tm_mon + 1).unwrap_or(1);
    (
        undaload_idioma::dia(mes, t.tm_mday.into()),
        format!("{}:{:02}", t.tm_hour, t.tm_min),
    )
}

/// ¿Se escribió hace menos de `segundos`? Con una fecha que aún no ha llegado no se sabe.
fn hace_menos(sello: &Path, segundos: u64) -> bool {
    let ahora = ahora_secs();
    fecha_de(sello).is_some_and(|f| f <= ahora + MARGEN_RELOJ && ahora.saturating_sub(f) < segundos)
}

/// Lo que deja `freshclam` si se le corta: hasta cien megas cada vez, y no lo vuelve a usar.
fn quitar_temporales(carpeta: &Path) {
    for entrada in fs::read_dir(carpeta).into_iter().flatten().flatten() {
        let suyo = entrada.file_name().to_string_lossy().starts_with("tmp.");
        if suyo && entrada.file_type().is_ok_and(|t| t.is_dir()) {
            let _ = fs::remove_dir_all(entrada.path());
        }
    }
}

struct GuardaDescarga<'a>(&'a AtomicBool);

impl Drop for GuardaDescarga<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Busca `nombre` en `/opt/homebrew/bin`, `/usr/local/bin`, `/usr/local/clamav/bin` y `PATH`.
#[must_use]
pub fn buscar_binario(nombre: &str) -> Option<PathBuf> {
    for dir in RUTAS_BINARIOS {
        let candidato = Path::new(dir).join(nombre);
        if candidato.is_file() {
            return Some(candidato);
        }
    }
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidato = dir.join(nombre);
        if candidato.is_file() {
            return Some(candidato);
        }
    }
    None
}

fn matar_grupo_o_proceso(child: &mut std::process::Child) {
    #[cfg(unix)]
    {
        let pgid = format!("-{}", child.id());
        let _ = Command::new("/bin/kill").args(["-KILL", &pgid]).status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// `freshclam` interpreta lo que llega de Internet: solo escribe en la carpeta de la lista, y de este Mac solo llega a `puertos`.
/// `fuera`, si además pregunta por DNS o va sin intermediario.
fn encerrado(
    freshclam: &Path,
    carpeta: &Path,
    puertos: &[u16],
    fuera: bool,
) -> std::io::Result<Command> {
    let entorno = entorno_clamav(freshclam);
    // Uno de mentira es un guion y lanza otros programas: solo lo hay en las pruebas.
    if cfg!(test) && fs::read(freshclam)?.starts_with(b"#!") {
        let mut comando = Command::new(freshclam);
        comando.envs(entorno.iter().map(|(n, v)| (*n, v)));
        return Ok(comando);
    }
    let raiz = freshclam.parent().and_then(Path::parent);
    let lee: Vec<&Path> = raiz.filter(|_| !entorno.is_empty()).into_iter().collect();
    let entorno: Vec<(&str, &Path)> = entorno.iter().map(|(n, v)| (*n, v.as_path())).collect();
    Caja {
        programa: freshclam,
        lee: None,
        escribe: Some(carpeta),
        puerto: None,
    }
    .orden_con(&Permisos {
        lee: &lee,
        entorno: &entorno,
        internet: fuera,
        de_este_mac: puertos,
        // Prueba lo descargado en una copia suya.
        lanza: &[freshclam],
        ..Permisos::default()
    })
}

/// Lo que necesita un ClamAV instalado en la carpeta de la app para encontrar sus bibliotecas y sus
/// certificados. Vacío si es el del sistema.
pub(crate) fn entorno_clamav(binario: &Path) -> Vec<(&'static str, PathBuf)> {
    let Some(raiz) = binario.parent().and_then(Path::parent) else {
        return Vec::new();
    };
    let (bibliotecas, certificados) = (raiz.join("lib"), raiz.join("etc").join("certs"));
    let mut entorno = Vec::new();
    if bibliotecas.is_dir() {
        entorno.push(("DYLD_LIBRARY_PATH", bibliotecas.clone()));
        entorno.push(("DYLD_FALLBACK_LIBRARY_PATH", bibliotecas));
    }
    if certificados.is_dir() {
        entorno.push(("CVD_CERTS_DIR", certificados));
    }
    entorno
}

/// Cuándo se puso en su sitio lo último de la base. No vale la fecha del archivo, que puede ser la que da el servidor: es la de
/// su último cambio en este disco.
fn llegada(carpeta: &Path) -> Option<u64> {
    use std::os::unix::fs::MetadataExt as _;
    let de_la_base = |e: &fs::DirEntry| {
        let ruta = e.path();
        ruta.extension().is_some_and(|x| x == "cvd" || x == "cld")
    };
    fs::read_dir(carpeta)
        .ok()?
        .flatten()
        .filter(de_la_base)
        .filter_map(|e| u64::try_from(e.metadata().ok()?.ctime()).ok())
        .max()
}

/// Fecha UNIX de la base si existen tanto `main.(cvd|cld)` como `daily.(cvd|cld)` no vacíos.
fn fecha_base(carpeta: &Path) -> Option<u64> {
    let main = archivo_base_mtime(carpeta, "main")?;
    let daily = archivo_base_mtime(carpeta, "daily")?;
    // `main.cvd` apenas cambia en meses y `freshclam` conserva el `Last-Modified` del servidor: también
    // cuenta la última vez que se comprobó que no había otra. Lo que lleva una fecha que aún no ha llegado
    // se escribió con el reloj mal puesto y no dice nada: si valiera, no se renovaría nunca.
    let ahora = ahora_secs();
    // `freshclam.dat` no cuenta: lo escribe también cuando el servidor no le da nada.
    [Some(main), Some(daily), fecha_de(&carpeta.join(COMPROBADA))]
        .into_iter()
        .flatten()
        .filter(|fecha| *fecha <= ahora + MARGEN_RELOJ)
        .max()
        .or(Some(ahora.saturating_sub(EDAD_MAX_FIRMAS)))
}

fn fecha_de(ruta: &Path) -> Option<u64> {
    let modificado = fs::metadata(ruta).ok()?.modified().ok()?;
    Some(modificado.duration_since(UNIX_EPOCH).ok()?.as_secs())
}

/// ¿Es de lo que baja `freshclam`?
fn es_de_la_base(ruta: &Path) -> bool {
    ruta.extension()
        .is_some_and(|e| ["cvd", "cld", "cud", "sign"].iter().any(|s| e == *s))
}

fn mover_base(de: &Path, a: &Path) {
    for entrada in fs::read_dir(de).into_iter().flatten().flatten() {
        let ruta = entrada.path();
        if es_de_la_base(&ruta) {
            let _ = fs::rename(&ruta, a.join(entrada.file_name()));
        }
    }
}

fn archivo_base_mtime(carpeta: &Path, nombre: &str) -> Option<u64> {
    ["cld", "cvd"].into_iter().find_map(|ext| {
        let ruta = carpeta.join(format!("{nombre}.{ext}"));
        let meta = fs::metadata(&ruta).ok()?;
        (meta.is_file() && meta.len() > 0).then(|| fecha_de(&ruta))?
    })
}

fn leer_acotado<R: Read>(lector: Option<R>, limite: u64) -> String {
    let mut texto = String::new();
    if let Some(r) = lector {
        let _ = r.take(limite).read_to_string(&mut texto);
    }
    texto
}

fn ahora_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Devuelve una ruta absoluta para evitar que nombres que empiezan por `-` se interpreten como
/// opciones o fallen en `--file-list`.
pub(crate) fn ruta_absoluta(ruta: &Path) -> PathBuf {
    if ruta.is_absolute() {
        ruta.to_path_buf()
    } else if let Ok(actual) = std::env::current_dir() {
        actual.join(ruta)
    } else {
        ruta.to_path_buf()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn crear_script(ruta: &Path, cuerpo: &str) {
        fs::write(ruta, cuerpo).expect("script");
        fs::set_permissions(ruta, fs::Permissions::from_mode(0o755)).expect("chmod");
    }

    fn temp_dir(nombre: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("undaload-firmas-{nombre}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("mkdir");
        dir
    }

    #[test]
    fn sin_binarios_devuelve_sin_clamav() {
        let base = temp_dir("sin-bin");
        let firmas = Firmas::con_binarios(&base, None, None);
        assert_eq!(firmas.estado(), EstadoFirmas::SinClamav);
        assert!(!firmas.asegurar_en_segundo_plano());
        assert_eq!(firmas.actualizar_bloqueante(), EstadoFirmas::SinClamav);
        fs::remove_dir_all(&base).expect("teardown");
    }

    #[test]
    fn descarga_genera_config_propia_y_evita_dos_descargas_a_la_vez() {
        let base = temp_dir("descarga");
        let db = base.join("db");
        let bin_dir = base.join("bin");
        fs::create_dir_all(&bin_dir).expect("bin");
        let contador = base.join("llamadas");
        let fake_clam = bin_dir.join("clamscan");
        let fake_fresh = bin_dir.join("freshclam");
        crear_script(&fake_clam, "#!/bin/sh\nexit 0\n");
        crear_script(
            &fake_fresh,
            &format!(
                "#!/bin/sh\n\
echo call >> '{contador}'\n\
sleep 0.25\n\
datadir=\"\"\n\
for arg in \"$@\"; do\n\
  case \"$arg\" in\n\
    --datadir=*) datadir=\"${{arg#--datadir=}}\" ;;\n\
  esac\n\
done\n\
echo main > \"$datadir/main.cvd\"\n\
echo daily > \"$datadir/daily.cvd\"\n\
exit 0\n",
                contador = contador.display()
            ),
        );

        let firmas = Firmas::con_binarios(&db, Some(fake_clam), Some(fake_fresh));
        assert!(firmas.necesita_actualizacion());
        assert!(firmas.asegurar_en_segundo_plano());
        assert_eq!(firmas.estado(), EstadoFirmas::Descargando);
        // Segunda llamada concurrente no lanza otro freshclam.
        assert!(!firmas.asegurar_en_segundo_plano());
        assert_eq!(firmas.actualizar_bloqueante(), EstadoFirmas::Descargando);

        let inicio = Instant::now();
        while firmas.estado() == EstadoFirmas::Descargando
            && inicio.elapsed() < Duration::from_secs(5)
        {
            thread::sleep(Duration::from_millis(20));
        }
        assert!(matches!(firmas.estado(), EstadoFirmas::AlDia { .. }));
        assert!(firmas.tiene_base());
        assert!(!firmas.necesita_actualizacion());
        let llamadas = fs::read_to_string(&contador).expect("contador");
        assert_eq!(llamadas.lines().count(), 1);
        let conf = fs::read_to_string(db.join("freshclam.conf")).expect("conf");
        // Por el paso de este Mac, que es quien se lo pide a ClamAV.
        assert!(conf.contains("DatabaseMirror http://127.0.0.1:"), "{conf}");
        assert_eq!(ESPEJO_CLAMAV, "https://database.clamav.net");
        assert!(conf.contains(&format!("DatabaseDirectory {}", db.display())));
        fs::remove_dir_all(&base).expect("teardown");
    }

    #[test]
    fn freshclam_agotado_por_tiempo_pasa_a_fallo() {
        let base = temp_dir("timeout");
        let db = base.join("db");
        let bin_dir = base.join("bin");
        fs::create_dir_all(&bin_dir).expect("bin");
        let fake_clam = bin_dir.join("clamscan");
        let fake_fresh = bin_dir.join("freshclam");
        crear_script(&fake_clam, "#!/bin/sh\nexit 0\n");
        crear_script(&fake_fresh, "#!/bin/sh\nsleep 5\nexit 0\n");

        let firmas = Firmas::con_binarios(&db, Some(fake_clam), Some(fake_fresh))
            .con_tiempo_max(Duration::from_millis(150));
        let inicio = Instant::now();
        let estado = firmas.actualizar_bloqueante();
        assert!(inicio.elapsed() < Duration::from_secs(2));
        assert!(matches!(estado, EstadoFirmas::Fallo(m) if m.contains("tarda demasiado")));
        fs::remove_dir_all(&base).expect("teardown");
    }

    #[test]
    fn buscar_binario_encuentra_en_path() {
        let encontrado = buscar_binario("sh");
        assert!(encontrado.is_some());
        assert!(buscar_binario("undaload-binario-que-no-existe-xyz").is_none());
    }

    #[test]
    fn fecha_base_usa_daily_y_no_main_viejo() {
        let base = temp_dir("fecha-main-viejo");
        let db = base.join("db");
        fs::create_dir_all(&db).expect("db");
        fs::write(db.join("main.cvd"), b"main").expect("main");
        fs::write(db.join("daily.cvd"), b"daily").expect("daily");
        // Simulamos un `main.cvd` con mtime antiguo (10 días atrás): la base sigue vigente
        // porque `daily.cvd` es reciente.
        let viejo = SystemTime::now() - Duration::from_secs(10 * 24 * 60 * 60);
        fs::File::options()
            .write(true)
            .open(db.join("main.cvd"))
            .expect("abrir main")
            .set_modified(viejo)
            .expect("set_modified");
        let bin_dir = base.join("bin");
        fs::create_dir_all(&bin_dir).expect("bin");
        let f_scan = bin_dir.join("clamscan");
        let f_fresh = bin_dir.join("freshclam");
        crear_script(&f_scan, "#!/bin/sh\nexit 0\n");
        crear_script(&f_fresh, "#!/bin/sh\nexit 0\n");
        let firmas = Firmas::con_binarios(&db, Some(f_scan), Some(f_fresh));
        assert!(firmas.tiene_base());
        assert!(!firmas.necesita_actualizacion());
        fs::remove_dir_all(&base).expect("teardown");
    }

    /// Un `freshclam` de mentira: como el de verdad, si la cabecera dice que es la última no baja nada.
    fn freshclam_que_se_fia(base: &Path) -> Firmas {
        let bin = base.join("bin");
        fs::create_dir_all(&bin).expect("bin");
        crear_script(&bin.join("clamscan"), "#!/bin/sh\nexit 0\n");
        crear_script(
            &bin.join("freshclam"),
            "#!/bin/sh\nfor a; do case \"$a\" in --datadir=*) d=${a#*=};; esac; done\n\
             echo x >> \"$d/llamadas\"\n[ -e \"$d/sin-red\" ] && exit 1\n\
             for n in main daily; do [ -s \"$d/$n.cvd\" ] || echo nueva > \"$d/$n.cvd\"; done\n",
        );
        let db = base.join("db");
        fs::create_dir_all(&db).expect("db");
        Firmas::con_binarios(db, Some(bin.join("clamscan")), Some(bin.join("freshclam")))
    }

    #[test]
    fn una_base_danada_se_cambia_por_otra_y_sin_red_vuelve_la_que_habia() {
        let base = temp_dir("danada");
        let firmas = freshclam_que_se_fia(&base);
        let db = base.join("db");
        let daily = || fs::read_to_string(db.join("daily.cvd")).expect("daily");
        for n in ["main", "daily"] {
            fs::write(db.join(format!("{n}.cvd")), "rota").expect("base");
        }
        // Es de hoy: ni se pregunta.
        assert!(matches!(
            firmas.actualizar_bloqueante(),
            EstadoFirmas::AlDia { .. }
        ));
        assert_eq!(daily(), "rota");

        fs::write(db.join("sin-red"), "").expect("sin red");
        assert!(matches!(
            firmas.rehacer_bloqueante(),
            EstadoFirmas::Fallo(_)
        ));
        assert_eq!(daily(), "rota", "mejor esa que ninguna");
        assert!(!db.join(APARTADA).exists());

        fs::remove_file(db.join("sin-red")).expect("con red");
        assert!(matches!(
            firmas.rehacer_bloqueante(),
            EstadoFirmas::AlDia { .. }
        ));
        assert_eq!(daily(), "nueva\n");
        // Si la nueva tampoco vale, no se baja otra vez enseguida.
        let antes = fs::read_to_string(db.join("llamadas")).expect("llamadas");
        assert!(matches!(
            firmas.rehacer_bloqueante(),
            EstadoFirmas::Fallo(_)
        ));
        assert_eq!(
            fs::read_to_string(db.join("llamadas")).expect("llamadas"),
            antes
        );
        fs::remove_dir_all(&base).expect("teardown");
    }

    /// Una lista preparada para romper a `freshclam` no se lleva nada: ni lo de la persona, ni lo que atiende en este Mac.
    #[test]
    fn freshclam_solo_llega_a_lo_suyo() {
        let base = temp_dir("encerrado");
        let db = base.join("db");
        fs::create_dir_all(&db).expect("db");
        for suyo in [db.join("a"), base.join("personal")] {
            fs::write(suyo, "a").expect("a");
        }
        let tomas = [(); 2].map(|()| std::net::TcpListener::bind("127.0.0.1:0").expect("puerto"));
        let [suyo, otro] = tomas
            .each_ref()
            .map(|t| t.local_addr().expect("dirección").port());
        for fuera in [false, true] {
            let va = |programa: &str, argumentos: &[&str]| {
                encerrado(Path::new(programa), &db, &[suyo], fuera)
                    .expect("caja")
                    .args(argumentos)
                    .output()
                    .expect("arranca")
                    .status
                    .success()
            };
            let en = |que: PathBuf| que.display().to_string();
            let (dentro, personal) = (en(db.join("a")), en(base.join("personal")));
            assert!(va("/bin/cat", &[&dentro]) && !va("/bin/cat", &[&personal]));
            assert!(va("/bin/cp", &[&dentro, &en(db.join("b"))]));
            assert!(!va("/bin/cp", &[&dentro, &en(base.join("b"))]));
            let llega = |p: u16| {
                va(
                    "/usr/bin/nc",
                    &["-z", "-w", "2", "127.0.0.1", &p.to_string()],
                )
            };
            assert!(llega(suyo) && !llega(otro), "{fuera}");
            assert!(!va("/usr/bin/env", &["/usr/bin/true"]));
            // Nada de lo que lleve la app en su entorno.
            assert!(!va("/usr/bin/printenv", &["PATH"]));
        }
        fs::remove_dir_all(&base).expect("limpio");
    }

    /// Con una VPN elegida `freshclam` no pregunta nada por DNS, y lo que pide sale por ella o no sale. Vale igual por el
    /// paso que, si el servidor no lo quiso, por el intermediario.
    #[test]
    fn con_una_vpn_las_firmas_se_bajan_por_ella_o_no_se_bajan() {
        for (interfaz, sin_paso) in [
            (None, false),
            (Some("utun-que-no-existe".to_owned()), false),
            (None, true),
            (Some("utun-que-no-existe".to_owned()), true),
        ] {
            let base = temp_dir(&format!("por-la-vpn-{sin_paso}"));
            let (db, bin) = (base.join("db"), base.join("bin"));
            fs::create_dir_all(&bin).expect("bin");
            fs::create_dir_all(&db).expect("db");
            if sin_paso {
                fs::write(db.join(SIN_PASO), "").expect("sello");
            }
            let (clam, fresh) = (bin.join("clamscan"), bin.join("freshclam"));
            crear_script(&clam, "#!/bin/sh\nexit 0\n");
            // Apunta lo que recibe y, de quien le abra la puerta, lo que contesta.
            crear_script(
                &fresh,
                &format!(
                    "#!/bin/sh\necho \"$@\" > {0}/orden\n\
                     proxy=$(sed -n 's/^HTTPProxyPort //p' {1}/freshclam.conf)\n\
                     paso=$(sed -n 's/^DatabaseMirror http:..127.0.0.1://p' {1}/freshclam.conf)\n\
                     quien=$(sed -n 's/^HTTPProxyUsername //p' {1}/freshclam.conf)\n\
                     clave=$(sed -n 's/^HTTPProxyPassword //p' {1}/freshclam.conf)\n\
                     [ -n \"$clave\" ] || clave=\"${{paso#*/}}\"\n\
                     puerto=\"${{paso%%/*}}\"; echo \"$clave\" > {0}/clave\n\
                     /usr/bin/stat -f %Lp {1}/freshclam.conf > {0}/permisos\n\
                     dicho=$(printf %s \"$quien:$clave\" | /usr/bin/base64)\n\
                     [ -z \"$puerto\" ] || printf 'GET /main.cvd HTTP/1.1\\r\\n\\r\\n' \
                     | /usr/bin/nc -w 5 127.0.0.1 \"$puerto\" > {0}/sin-clave\n\
                     if [ -n \"$proxy\" ]; then \
                     printf \"CONNECT 1.1.1.1:443 HTTP/1.1\\r\\nProxy-Authorization: Basic $dicho\\r\\n\\r\\n\" \
                     | /usr/bin/nc -w 5 127.0.0.1 \"$proxy\" > {0}/dice\n\
                     elif [ -n \"$paso\" ] && grep -q no-dns {0}/orden; then \
                     printf \"GET /$clave/main.cvd HTTP/1.1\\r\\n\\r\\n\" \
                     | /usr/bin/nc -w 5 127.0.0.1 \"$puerto\" > {0}/dice; fi\n\
                     echo x > {1}/main.cvd; echo x > {1}/daily.cvd\n",
                    base.display(),
                    db.display()
                ),
            );
            let firmas = Firmas::con_binarios(&db, Some(clam), Some(fresh))
                .con_salida(Salida::por(interfaz.clone()));
            let estado = firmas.actualizar_bloqueante();
            assert!(matches!(estado, EstadoFirmas::AlDia { .. }), "{estado:?}");
            let orden = fs::read_to_string(base.join("orden")).expect("orden");
            let conf = fs::read_to_string(db.join("freshclam.conf")).expect("conf");
            let dice = fs::read_to_string(base.join("dice")).ok();
            assert_eq!(orden.contains("--no-dns"), interfaz.is_some(), "{orden}");
            assert_eq!(
                conf.contains("HTTPProxyPort"),
                sin_paso && interfaz.is_some(),
                "{conf}"
            );
            assert_eq!(conf.contains("DatabaseMirror https://database"), sin_paso);
            // Por donde sale, sale con una clave: va en el archivo, que solo lee la persona, y no en los argumentos.
            let apunte = |que: &str| fs::read_to_string(base.join(que)).ok();
            assert_eq!(apunte("permisos").as_deref(), Some("600\n"));
            let clave = apunte("clave").unwrap_or_default().trim().to_owned();
            assert_eq!(clave.is_empty(), sin_paso && interfaz.is_none());
            assert!(clave.is_empty() || !orden.contains(&clave), "{orden}");
            let sin_clave = apunte("sin-clave").map(|d| d.starts_with("HTTP/1.1 404"));
            assert_eq!(sin_clave, (!sin_paso).then_some(true));
            // La interfaz no está: no se prueba por otra.
            assert_eq!(
                dice.map(|d| d.starts_with("HTTP/1.1 502")),
                interfaz.map(|_| true)
            );
            fs::remove_dir_all(&base).expect("teardown");
        }
    }

    #[test]
    fn al_elegir_otra_red_se_deja_de_bajar_por_la_de_antes() {
        let base = temp_dir("otra-red");
        let bin = base.join("bin");
        fs::create_dir_all(&bin).expect("bin");
        let (clam, fresh) = (bin.join("clamscan"), bin.join("freshclam"));
        crear_script(&clam, "#!/bin/sh\nexit 0\n");
        crear_script(&fresh, "#!/bin/sh\nsleep 60\n");
        let salida = Salida::default();
        let firmas = Firmas::con_binarios(base.join("db"), Some(clam), Some(fresh))
            .con_salida(salida.clone());
        let hilo = thread::spawn(move || firmas.actualizar_bloqueante());
        thread::sleep(Duration::from_millis(300));
        let desde = Instant::now();
        salida.elegir(Some("utun9".to_owned()));
        let estado = hilo.join().expect("hilo");
        assert!(matches!(estado, EstadoFirmas::Fallo(_)), "{estado:?}");
        assert!(desde.elapsed() < Duration::from_secs(10));
        fs::remove_dir_all(&base).expect("teardown");
    }

    #[test]
    fn con_el_reloj_cambiado_las_firmas_se_siguen_renovando() {
        let base = temp_dir("reloj");
        let firmas = freshclam_que_se_fia(&base);
        let db = base.join("db");
        let dentro_de_un_ano = SystemTime::now() + Duration::from_secs(365 * 86_400);
        for n in ["main.cvd", "daily.cvd", "freshclam.dat", COMPROBADA] {
            let archivo = fs::File::create(db.join(n)).expect("base");
            fs::write(db.join(n), "x").expect("base");
            archivo.set_modified(dentro_de_un_ano).expect("fecha");
        }
        assert!(firmas.tiene_base() && firmas.necesita_actualizacion());
        // No había nada nuevo y los archivos siguen con su fecha: aun así, consta que se ha mirado.
        assert!(matches!(
            firmas.actualizar_bloqueante(),
            EstadoFirmas::AlDia { .. }
        ));
        assert!(!firmas.necesita_actualizacion());
        fs::remove_dir_all(&base).expect("teardown");
    }

    #[test]
    #[ignore = "descarga real de firmas de ClamAV desde database.clamav.net (>200 MiB)"]
    fn en_vivo_descarga_y_detecta_eicar() {
        let base = temp_dir("en-vivo-eicar");
        let db = base.join("db");
        // Con `UNDALOAD_INTERFAZ` se bajan por ella, como con una VPN elegida.
        let salida = Salida::por(std::env::var("UNDALOAD_INTERFAZ").ok());
        let firmas = Firmas::nueva(&db).con_salida(salida);
        let estado = firmas.actualizar_bloqueante();
        println!("estado firmas: {estado:?}");
        assert!(
            matches!(estado, EstadoFirmas::AlDia { .. }),
            "falló la descarga real: {estado:?}"
        );

        // Cadena de prueba EICAR construida en memoria por trozos.
        let trozos = [
            "X5O!P%", "@AP[4\\", "PZX54(", "P^)7CC", ")7}$EI", "CAR-ST", "ANDARD", "-ANTIV",
            "IRUS-T", "EST-FI", "LE!$H+", "H*",
        ];
        let eicar: Vec<u8> = trozos.concat().into_bytes();
        let archivo_eicar = base.join("muestra.com");
        let archivo_limpio = base.join("nota.txt");
        fs::write(&archivo_eicar, &eicar).expect("write eicar");
        fs::write(
            &archivo_limpio,
            b"texto normal de prueba sin nada peligroso\n",
        )
        .expect("write limpio");

        let escaneo = crate::escaneo_local::EscaneoLocal::nuevo().con_firmas(&firmas);
        let rep_eicar = escaneo.escanear(&archivo_eicar).expect("scan eicar");
        println!(
            "eicar -> detecta={:?} motores={:?} parcial={} notas={:?}",
            rep_eicar.detecta, rep_eicar.motores, rep_eicar.parcial, rep_eicar.notas
        );
        let rep_limpio = escaneo.escanear(&archivo_limpio).expect("scan limpio");
        println!(
            "limpio -> detecta={:?} motores={:?} parcial={} notas={:?}",
            rep_limpio.detecta, rep_limpio.motores, rep_limpio.parcial, rep_limpio.notas
        );

        let _ = fs::remove_dir_all(&base);
        assert!(!rep_eicar.parcial);
        assert!(
            rep_eicar
                .detecta
                .iter()
                .any(|d| d.to_ascii_lowercase().contains("eicar"))
        );
        assert!(!rep_limpio.parcial);
        assert!(rep_limpio.detecta.is_empty());
        assert!(rep_limpio.motores.contains(&"clamscan".to_string()));
        assert!(rep_limpio.motores.contains(&"yara".to_string()));
    }
}
