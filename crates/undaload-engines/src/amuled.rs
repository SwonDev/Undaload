//! Instalación y gobierno de un `amuled` propio y aislado para Undaload.
//!
//! Nunca toca `~/Library/Application Support/aMule` ni modifica `/Applications/aMule.app`.
//! - Si `/Applications/aMule.app` ya es versión ≥ 3.2.0 e incluye `amuleapi`, reutiliza sus
//!   binarios con una carpeta de configuración propia (`-c`).
//! - Si no, descarga el DMG oficial 3.2.0 fijado por SHA-256 (con reanudación), lo monta en
//!   un punto temporal con `hdiutil attach -nobrowse -readonly`, copia `aMule.app` a la carpeta
//!   de la app y desmonta siempre (incluso si ocurre un error).
//! - Genera `amule.conf` mínimo, puertos aleatorios libres recordados (TCP, UDP, TCP+3, EC y
//!   API), contraseña EC en MD5 (`0600`) y contraseña admin de `amuleapi` enviada por `stdin`.
//! - Deja `server.met` comprobado y ordenado (`ed2k::servidores`) y precarga `nodes.dat` por HTTPS.
//! - Ata la vida del proceso a la de la app con el mismo vigilante `/bin/sh` de `instalador.rs`.

use std::net::{IpAddr, Ipv4Addr, TcpListener, UdpSocket};
use std::num::NonZeroU32;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use md5::{Digest as _, Md5};
use serde_json::Value;
use sha2::Sha256;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::process::{Child, Command};

use crate::Result;
use crate::amule::{AmlueapiClient, PUERTO_AJENO};
use crate::direccion::Sitio;
use crate::ed2k::servidores::{self, Sondeado};
use crate::salida::Salida;
use undaload_piezas::Parte;
use undaload_sistema::caja::{Caja, Permisos};
use undaload_sistema::puerto::{Atiende, quien_atiende};
use undaload_sistema::registro::Registro;

/// Versión mínima de aMule exigida (3.2.0 corrige los fallos de 3.0.0 e incluye `amuleapi`).
const VERSION_MINIMA: (u32, u32, u32) = (3, 2, 0);
/// Versión de aMule que se instala con esta app.
pub(crate) const VERSION_DE_FABRICA: &str = "3.2.0";

/// El DMG universal oficial de esa versión.
pub(crate) fn dmg_de_fabrica() -> Parte {
    Parte {
        url: format!(
            "https://github.com/amule-org/amule/releases/download/{VERSION_DE_FABRICA}/aMule-{VERSION_DE_FABRICA}-macOS-universal2.dmg"
        ),
        bytes: 60_376_309,
        sha256: "788e5873a5bc884bc0650d20da676a0b17b8b5eab0c8c5c13db44d5f2c888231".to_owned(),
    }
}

/// Gente de Kad por la que empezar, renovada a diario.
pub(crate) const URL_NODES_DAT: &str = "https://upd.emule-security.org/nodes.dat";

/// Puertos reservados de fábrica por un aMule ajeno del usuario (se evitan siempre).
const PUERTOS_EVITADOS: [u16; 5] = [4662, 4672, 4665, 4712, 4713];

/// Tiempo sin recibir datos antes de dar por cortada la descarga y reanudar.
const ESPERA_DATOS: Duration = Duration::from_secs(30);
const INTENTOS_DESCARGA: u32 = 6;
/// Lo más que puede ocupar una lista de nodos.
const MAXIMO_LISTA: usize = 4 * 1024 * 1024;
/// Los contactos de Kad que se admiten de una lista. La de eMule Security trae unos 150.
const MAX_NODOS_KAD: usize = 5_000;
/// Lo que ocupa cada contacto en un `nodes.dat` de la versión 2, y lo que va delante de todos.
const NODO_KAD: usize = 34;
const CABECERA_KAD: usize = 12;
/// Tiempo máximo esperando a que `amuled` y `amuleapi` estén listos.
const ESPERA_ARRANQUE: Duration = Duration::from_secs(60);
/// Y a que `amuleapi` apunte su clave. Es escribir un archivo; el resto es lo que tarde macOS en abrirlo la primera vez.
const ESPERA_CLAVE: Duration = Duration::from_secs(30);
/// Tiempo máximo esperando a que `amuled` guarde su estado al recibir TERM. Más que los quince
/// segundos del vigilante, que es quien lo corta: si se le mata antes a él, `amuled` queda suelto.
const ESPERA_APAGADO: Duration = Duration::from_secs(20);
/// Lo que se le deja cuando no puede seguir ni un segundo por la red de antes.
const APAGADO_YA: Duration = Duration::from_millis(700);

/// Mismo vigilante `/bin/sh` que `crates/undaload-brain/src/instalador.rs`: si la app muere,
/// `amuled` recibe TERM y guarda su estado antes de salir.
const VIGILANTE: &str = r#"
hijo=
parar=
trap '[ -n "$parar" ] && kill -KILL "$hijo" 2>/dev/null; parar=1; [ -n "$hijo" ] && kill -TERM "$hijo" 2>/dev/null' TERM INT HUP
"$@" &
hijo=$!
[ -n "$parar" ] && kill -TERM "$hijo" 2>/dev/null
while [ -z "$parar" ] && kill -0 "$UNDALOAD_PID" 2>/dev/null && kill -0 "$hijo" 2>/dev/null; do
  sleep 1 &
  wait $!
done
kill $! 2>/dev/null
kill -TERM "$hijo" 2>/dev/null
n=0
while kill -0 "$hijo" 2>/dev/null && [ $n -lt 150 ]; do
  sleep 0.1
  n=$((n + 1))
done
kill -KILL "$hijo" 2>/dev/null
wait "$hijo"
"#;

/// Progreso al instalar o arrancar el aMule propio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AvanceAmule {
    /// Comprobando si ya existe una instalación válida.
    Buscando,
    /// Descargando el DMG oficial.
    Descargando {
        /// Bytes en disco.
        hechos: u64,
        /// Tamaño total del DMG.
        total: u64,
    },
    /// Verificando el SHA-256.
    Comprobando,
    /// Montando el DMG y copiando `aMule.app`.
    Instalando,
    /// Preparando configuración, puertos, contraseñas y listas.
    Preparando,
    /// Arrancando `amuled` y esperando a `amuleapi`.
    Arrancando,
    /// Listo para aceptar peticiones.
    Listo,
}

/// Puertos persistidos del aMule propio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PuertosAmule {
    /// Puerto TCP de escucha (clientes y callback del servidor).
    pub tcp: u16,
    /// Puerto UDP de escucha (Kad y extensión eMule).
    pub udp: u16,
    /// Puerto UDP de servidor (`tcp + 3`, búsqueda global).
    pub tcp_mas_3: u16,
    /// Puerto EC local (`127.0.0.1`).
    pub ec: u16,
    /// Puerto HTTP de `amuleapi` local (`127.0.0.1`).
    pub api: u16,
}

/// Rutas de los dos binarios dentro de un bundle `aMule.app`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Binarios {
    amuled: PathBuf,
    amuleapi: PathBuf,
}

/// Opciones opcionales de red y velocidad para el `amuled` propio.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpcionesAmule {
    /// Donde la persona puede elegir carpetas sin que haya que reiniciar aMule para darle permiso.
    pub elegibles: Option<PathBuf>,
    /// Interfaz de red a la que debe atarse `amuled` (p. ej. una VPN `utun4`).
    /// Si se indica y no existe o no tiene IP, `amuled` no arranca.
    pub interfaz: Option<String>,
    /// Límite de bajada en bytes/s (`None` = sin límite → `MaxDownload=0`).
    pub limite_bajada: Option<NonZeroU32>,
    /// Límite de subida en bytes/s (`None` = sin límite → `MaxUpload=0`).
    pub limite_subida: Option<NonZeroU32>,
}

/// Proceso `amuled` propio gestionado por la app.
pub struct Amuled {
    proceso: Child,
    url_api: String,
    clave_api: String,
    puertos: PuertosAmule,
    carpeta_config: PathBuf,
    interfaz_atada: Option<String>,
    vigilante_interfaz: Option<tokio::task::JoinHandle<()>>,
    ejecutable: PathBuf,
    servidores: Vec<Sondeado>,
    /// Dónde le deja escribir su caja. Se decide al arrancarlo: un disco que se conecta después no está.
    escribe: Vec<PathBuf>,
    registro: Registro,
}

impl std::fmt::Debug for Amuled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Nunca imprimir la clave en registros o Debug.
        f.debug_struct("Amuled")
            .field("url_api", &self.url_api)
            .field("puertos", &self.puertos)
            .field("carpeta_config", &self.carpeta_config)
            .finish_non_exhaustive()
    }
}

impl Amuled {
    /// Instala (si hace falta) y arranca `amuled` aplicando límites de velocidad y enlace
    /// obligatorio a la interfaz de red/VPN indicada en `opciones`.
    pub async fn instalar_y_arrancar_con_opciones(
        carpeta: &Path,
        descargas: &Path,
        solo_carpeta: bool,
        opciones: OpcionesAmule,
        vetada: impl Fn(Ipv4Addr) -> bool,
        avisar: impl Fn(AvanceAmule),
    ) -> Result<Self> {
        // Comprobación estricta antes de tocar disco o lanzar nada: sin la IP de la interfaz
        // elegida, nos negamos a arrancar `amuled` para evitar fugas fuera de la VPN.
        let (interfaz_atada, ip_atada) = match opciones.interfaz.as_deref() {
            Some(nombre) => {
                let ip = resolver_ip_interfaz(nombre)?;
                (Some(nombre.to_string()), Some(ip))
            }
            None => (None, None),
        };

        avisar(AvanceAmule::Buscando);
        tokio::fs::create_dir_all(carpeta).await?;
        let carpeta_config = carpeta.join("config");
        let carpeta_temp = carpeta.join("temp");
        let carpeta_compartidos = carpeta.join("compartidos");
        let carpeta_logs = carpeta.join("logs");
        tokio::fs::create_dir_all(&carpeta_config).await?;
        tokio::fs::create_dir_all(&carpeta_temp).await?;
        tokio::fs::create_dir_all(&carpeta_compartidos).await?;
        tokio::fs::create_dir_all(descargas).await?;
        tokio::fs::create_dir_all(&carpeta_logs).await?;

        let red = Salida::por(interfaz_atada.clone());
        let binarios =
            asegurar_binarios(carpeta, solo_carpeta, &dmg_de_fabrica(), &red, &avisar).await?;

        avisar(AvanceAmule::Preparando);
        // Antes de escribir nada: al salir, el anterior vuelve a guardar su configuración y su lista.
        relevar_anterior(&binarios.amuled, &carpeta_config).await;
        let propios = cargar_o_elegir_puertos(&carpeta_config).await?;
        let puertos = con_heredados(libres_hoy(propios).await?, &carpeta_config);
        let clave_ec = generar_clave_aleatoria().await?;
        let clave_ec_md5 = md5_hex(clave_ec.as_bytes());
        let conf_ruta = carpeta_config.join("amule.conf");
        escribir_amule_conf(&conf_ruta, puertos, descargas, &carpeta_temp, &clave_ec_md5)?;
        permitir_carpeta(&carpeta_config, &carpeta_compartidos)?;
        permitir_carpeta(
            &carpeta_config,
            opciones.elegibles.as_deref().unwrap_or(descargas),
        )?;
        aplicar_limites_conf(&conf_ruta, opciones.limite_bajada, opciones.limite_subida)?;
        if let (Some(interfaz), Some(ip)) = (interfaz_atada.as_deref(), ip_atada) {
            aplicar_interfaz_conf(&conf_ruta, interfaz, ip)?;
        }

        // Contraseña admin aleatoria de amuleapi: siempre por stdin, nunca en argv ni logs.
        let clave_api = generar_clave_aleatoria().await?;
        fijar_clave_amuleapi(&binarios.amuleapi, &carpeta_config, &clave_api).await?;

        avisar(AvanceAmule::Arrancando);
        // Aquí guarda aMule lo que se busca y lo que sale, de una vez para otra. La app ya recuerda lo
        // que la persona quiere que recuerde.
        let _ = tokio::fs::remove_file(carpeta_config.join("StoredSearches.met")).await;
        // Sin red se arranca con lo que haya.
        let nodos = carpeta_config.join("nodes.dat");
        let (servidores, _) = tokio::join!(
            servidores::poner_al_dia(&carpeta_config, false, vetada),
            precargar_lista(&nodos, URL_NODES_DAT, &red),
        );
        let servidores = servidores.unwrap_or_default().servidores;
        let (registro, salida) = Registro::nuevo(&carpeta_logs.join("amuled.log"))?;
        // Las que la persona ha elegido fuera de la de descargas. La de un disco que hoy no está, no: la
        // crearía en el de este Mac. A la que no está todavía porque no le ha llegado nada, el permiso se le da ahora
        // o no se le da: la caja quiere que exista, y luego se quita si sigue vacía.
        let puede = |c: &Path| {
            c.is_dir()
                || crate::salud::volumen_ausente(c).is_none() && std::fs::create_dir(c).is_ok()
        };
        let elegidas: Vec<PathBuf> = carpetas_permitidas(&carpeta_config)
            .into_iter()
            .filter(|c| *c != sin_enlaces(&carpeta_compartidos) && puede(c))
            .collect();
        let mias: Vec<PathBuf> = carpetas_mias(&carpeta_config)
            .into_iter()
            .filter(|c| c.is_dir())
            .collect();
        let lee: Vec<&Path> = std::iter::once(carpeta_compartidos.as_path())
            .chain(mias.iter().map(PathBuf::as_path))
            .collect();
        let escribe: Vec<&Path> = [&carpeta_config, &carpeta_temp, descargas]
            .into_iter()
            .chain(elegidas.iter().map(PathBuf::as_path))
            .collect();
        let amuled = encerrado(
            &binarios.amuled,
            &[&binarios.amuleapi],
            &lee,
            &escribe,
            // Por ellos se hablan los dos.
            &[puertos.ec, puertos.api],
        )?;
        let escribe: Vec<PathBuf> = escribe.into_iter().map(sin_enlaces).collect();
        let proceso = Command::new("/bin/sh")
            .args(["-c", VIGILANTE, "amuled"])
            .arg(amuled.get_program())
            .args(amuled.get_args())
            .arg("-c")
            .arg(&carpeta_config)
            .env_clear()
            .envs(
                amuled
                    .get_envs()
                    .filter_map(|(clave, valor)| Some((clave, valor?))),
            )
            // Sin una donde pueda escribir, aMule 3.2.0 se cae en cuanto le falla una descarga suya.
            .env("TMPDIR", &carpeta_config)
            .env("UNDALOAD_PID", std::process::id().to_string())
            .stdin(Stdio::null())
            .stdout(salida.try_clone()?)
            .stderr(salida)
            .spawn()?;

        // Desde ya con dueño: si se cancela la espera, al soltarlo se apaga.
        let mut propio = Self {
            proceso,
            url_api: format!("http://127.0.0.1:{}", puertos.api),
            clave_api,
            puertos,
            carpeta_config,
            interfaz_atada,
            vigilante_interfaz: None,
            ejecutable: binarios.amuled.clone(),
            servidores,
            escribe,
            registro,
        };
        let api = puertos.api;
        if let Err(err) = esperar_listo(&mut propio.proceso, api, &propio.registro).await {
            propio.detener().await;
            return Err(err);
        }

        let atada = (propio.interfaz_atada.clone(), ip_atada, propio.proceso.id());
        propio.vigilante_interfaz = match atada {
            (Some(interfaz), Some(ip_esperada), Some(pid)) => Some(tokio::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    let actual = resolver_ip_interfaz(&interfaz).ok();
                    if actual != Some(ip_esperada) {
                        let _ = std::process::Command::new("/bin/kill")
                            .args(["-TERM", &pid.to_string()])
                            .status();
                        break;
                    }
                }
            })),
            _ => None,
        };

        avisar(AvanceAmule::Listo);
        Ok(propio)
    }

    /// Con quién hablar para mandarle.
    ///
    /// # Errors
    /// Si ya se ha cerrado.
    pub(crate) fn cliente(&self) -> Result<AmlueapiClient> {
        let padre = self.proceso.id().ok_or("eD2k se ha cerrado")?;
        Ok(AmlueapiClient::del_nuestro(
            &self.url_api,
            &self.clave_api,
            padre,
        ))
    }

    /// URL base de `amuleapi` (`http://127.0.0.1:<puerto>`).
    #[must_use]
    pub fn url_api(&self) -> &str {
        &self.url_api
    }

    /// Puertos utilizados por esta instancia.
    #[must_use]
    pub fn puertos(&self) -> PuertosAmule {
        self.puertos
    }

    /// El `amuled` que se está usando, que es a quien macOS da o no permiso.
    #[must_use]
    pub fn ejecutable(&self) -> &Path {
        &self.ejecutable
    }

    /// ¿Puede guardar en esa carpeta, tal como está en marcha?
    pub(crate) fn llega_a(&self, carpeta: &Path) -> bool {
        esta_en(&self.escribe, carpeta)
    }

    /// Los servidores comprobados al arrancar, de mejor a peor.
    pub(crate) fn servidores(&self) -> &[Sondeado] {
        &self.servidores
    }

    /// ¿Sigue vivo el proceso vigilante de `amuled`?
    pub fn vivo(&mut self) -> bool {
        matches!(self.proceso.try_wait(), Ok(None))
    }

    /// Apaga `amuled` enviando `TERM` y esperando a que guarde su estado.
    pub async fn detener(&mut self) {
        if let Some(t) = self.vigilante_interfaz.take() {
            t.abort();
        }
        if !detener_proceso(&mut self.proceso, ESPERA_APAGADO).await {
            let _ = self.proceso.kill().await;
            let _ = self.proceso.wait().await;
        }
    }

    /// Como [`Self::detener`], sin darle más que un momento: lo que mande o reciba mientras tanto va por
    /// una red que la persona acaba de descartar. Lo ya bajado está en el disco.
    pub async fn detener_ya(&mut self) {
        if let Some(t) = self.vigilante_interfaz.take() {
            t.abort();
        }
        if detener_proceso(&mut self.proceso, APAGADO_YA).await {
            return;
        }
        // El segundo aviso ya no espera: `VIGILANTE` lo mata.
        self.detener().await;
    }
}

impl Drop for Amuled {
    fn drop(&mut self) {
        if let Some(t) = self.vigilante_interfaz.take() {
            t.abort();
        }
        if let Some(pid) = self.proceso.id() {
            let _ = std::process::Command::new("/bin/kill")
                .args(["-TERM", &pid.to_string()])
                .status();
        }
    }
}

/// Pide que acabe y espera. Dice si ha acabado.
async fn detener_proceso(proceso: &mut Child, plazo: Duration) -> bool {
    if let Some(pid) = proceso.id() {
        let _ = std::process::Command::new("/bin/kill")
            .args(["-TERM", &pid.to_string()])
            .status();
    }
    let limite = tokio::time::Instant::now() + plazo;
    loop {
        match proceso.try_wait() {
            Ok(Some(_)) | Err(_) => return true,
            Ok(None) => {}
        }
        if tokio::time::Instant::now() >= limite {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn esperar_listo(proceso: &mut Child, api: u16, registro: &Registro) -> Result<()> {
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(2))
        .build()?;
    let limite = tokio::time::Instant::now() + ESPERA_ARRANQUE;
    let salud_url = format!("http://127.0.0.1:{api}/api/v1/health");
    loop {
        if let Some(estado) = proceso.try_wait()? {
            let texto = registro.ultimo();
            // Lo que escribe aMule está en inglés y no dice qué hacer: se queda en su registro.
            let motivo = if texto.contains("bring to the front") {
                "Ya hay otra copia de aMule de Undaload en marcha".to_owned()
            } else {
                format!("eD2k se cerró al arrancar ({estado})")
            };
            return Err(motivo.into());
        }
        if let Ok(resp) = http.get(&salud_url).send().await
            && resp.status().is_success()
            && let Ok(cuerpo) = resp.json::<serde_json::Value>().await
            && cuerpo
                .get("ec_connected")
                .and_then(serde_json::Value::as_bool)
                == Some(true)
            && let Some(padre) = proceso.id()
        {
            // Que contesten no basta: otro programa puede haber cogido el puerto antes que él.
            match tokio::task::spawn_blocking(move || quien_atiende(api, padre)).await? {
                Atiende::Suyo => return Ok(()),
                Atiende::Nadie => {}
                Atiende::Otro => return Err(PUERTO_AJENO.into()),
            }
        }
        if tokio::time::Instant::now() >= limite {
            return Err("eD2k tarda demasiado en arrancar".into());
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
}

/// Al reabrir la app enseguida, el `amuled` de la sesión anterior puede estar aún guardando su
/// estado, y dos no comparten carpeta. Se le deja terminar y, si no acaba, se le pide que salga.
/// Solo mira el que usa esta misma carpeta, que es de la app: nunca el aMule de la persona.
async fn relevar_anterior(amuled: &Path, config: &Path) {
    let orden = orden_de_amuled(amuled, config);
    let ahora = tokio::time::Instant::now();
    let mitad = ahora + Duration::from_secs(3);
    let limite = mitad + ESPERA_APAGADO;
    let mut avisado = false;
    while let Some(pid) = pid_con_orden(&orden).await {
        let ahora = tokio::time::Instant::now();
        if ahora >= limite {
            let _ = Command::new("/bin/kill")
                .args(["-KILL", &pid.to_string()])
                .status()
                .await;
            tokio::time::sleep(Duration::from_millis(500)).await;
            return;
        }
        if ahora >= mitad && !avisado {
            avisado = true;
            let _ = Command::new("/bin/kill")
                .args(["-TERM", &pid.to_string()])
                .status()
                .await;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

/// `amuled` y `amuleapi` hablan con desconocidos: usan la red, pero de la persona solo ven la
/// carpeta de descargas y las suyas, y de este Mac, sus `puertos`.
fn encerrado(
    programa: &Path,
    lanza: &[&Path],
    lee: &[&Path],
    escribe: &[&Path],
    puertos: &[u16],
) -> Result<std::process::Command> {
    // En `aMule.app` están sus bibliotecas y sus textos: `Contents/MacOS/amuled`.
    let app = programa.ancestors().nth(3);
    let lee: Vec<&Path> = lee.iter().copied().chain(app).collect();
    Ok(Caja {
        programa,
        lee: None,
        escribe: None,
        puerto: None,
    }
    .orden_con(&Permisos {
        lee: &lee,
        escribe,
        lanza,
        internet: true,
        de_este_mac: puertos,
        ..Permisos::default()
    })?)
}

fn orden_de_amuled(amuled: &Path, config: &Path) -> String {
    // En la caja se arranca por su ruta sin enlaces.
    let amuled = amuled.canonicalize().unwrap_or_else(|_| amuled.into());
    format!("{} -c {}", amuled.display(), config.display())
}

async fn pid_con_orden(orden: &str) -> Option<u32> {
    let salida = Command::new("/bin/ps")
        .args(["-axo", "pid=,command="])
        .kill_on_drop(true)
        .output()
        .await
        .ok()?;
    pid_en_listado(&String::from_utf8_lossy(&salida.stdout), orden)
}

fn pid_en_listado(listado: &str, orden: &str) -> Option<u32> {
    listado.lines().find_map(|linea| {
        let (pid, lo_demas) = linea.trim_start().split_once(' ')?;
        (lo_demas.trim() == orden).then(|| pid.parse().ok())?
    })
}

fn binarios_en_app(app: &Path) -> Option<Binarios> {
    let amuled = app.join("Contents/MacOS/amuled");
    let amuleapi = app.join("Contents/MacOS/amuleapi");
    (amuled.is_file() && amuleapi.is_file()).then_some(Binarios { amuled, amuleapi })
}

fn buscar_binarios_propios(carpeta: &Path) -> Option<Binarios> {
    binarios_en_app(&carpeta.join("aMule.app"))
}

/// Devuelve las rutas de `(amuled, amuleapi)` si hay un bundle propio válido en `carpeta`.
#[must_use]
pub fn ruta_binarios_propios(carpeta: &Path) -> Option<(PathBuf, PathBuf)> {
    buscar_binarios_propios(carpeta).map(|b| (b.amuled, b.amuleapi))
}

/// Garantiza que los binarios de `amuled` y `amuleapi` existan en `carpeta` (descargando el DMG
/// que diga `paquete`, con su SHA-256, si hace falta). Si `solo_carpeta` es `false`, aprovecha
/// `/Applications/aMule.app` (≥ 3.2.0) en solo lectura. Lo que baje va por `salida`.
pub async fn asegurar_binarios_amule(
    carpeta: &Path,
    solo_carpeta: bool,
    paquete: &Parte,
    salida: &Salida,
    avisar: impl Fn(AvanceAmule),
) -> Result<(PathBuf, PathBuf)> {
    tokio::fs::create_dir_all(carpeta).await?;
    let binarios = asegurar_binarios(carpeta, solo_carpeta, paquete, salida, &avisar).await?;
    Ok((binarios.amuled, binarios.amuleapi))
}

/// Parsea la versión `X.Y.Z` desde `amuled --version`.
fn parsear_version(salida: &str) -> Option<(u32, u32, u32)> {
    for token in salida.split_whitespace() {
        let limpio = token.trim_matches(|c: char| !c.is_ascii_digit() && c != '.');
        let mut partes = limpio.split('.');
        if let (Some(a), Some(b), Some(c)) = (partes.next(), partes.next(), partes.next())
            && let (Ok(may), Ok(men), Ok(par)) =
                (a.parse::<u32>(), b.parse::<u32>(), c.parse::<u32>())
        {
            return Some((may, men, par));
        }
    }
    None
}

async fn version_de(amuled: &Path) -> Option<(u32, u32, u32)> {
    let salida = Command::new(amuled)
        .arg("--version")
        .kill_on_drop(true)
        .output()
        .await
        .ok()?;
    let texto = format!(
        "{}\n{}",
        String::from_utf8_lossy(&salida.stdout),
        String::from_utf8_lossy(&salida.stderr)
    );
    parsear_version(&texto)
}

async fn buscar_en_aplicaciones() -> Option<Binarios> {
    let binarios = binarios_en_app(Path::new("/Applications/aMule.app"))?;
    let ver = version_de(&binarios.amuled).await?;
    (ver >= VERSION_MINIMA).then_some(binarios)
}

async fn asegurar_binarios(
    carpeta: &Path,
    solo_carpeta: bool,
    paquete: &Parte,
    salida: &Salida,
    avisar: &impl Fn(AvanceAmule),
) -> Result<Binarios> {
    let propia = carpeta.join("aMule.app");
    if let Some(binarios) = buscar_binarios_propios(carpeta) {
        fuera_del_dock(&propia).await;
        return Ok(binarios);
    }
    if !solo_carpeta && let Some(binarios) = buscar_en_aplicaciones().await {
        return Ok(binarios);
    }

    let dmg = carpeta.join("aMule-macOS-universal2.dmg");
    descargar_dmg(paquete, &dmg, salida, avisar).await?;
    avisar(AvanceAmule::Instalando);
    let resultado = sacar_de_dmg(&dmg, "aMule.app", carpeta).await;
    if resultado.is_ok() {
        let _ = tokio::fs::remove_file(&dmg).await;
    }
    resultado?;
    fuera_del_dock(&propia).await;

    buscar_binarios_propios(carpeta)
        .ok_or_else(|| "la instalación de aMule quedó incompleta".into())
}

/// macOS da de alta como app, con su icono en el Dock, todo programa que corre desde un paquete, y
/// `amuled` y `amuleapi` no tienen ventana. Se declara en el `Info.plist` de nuestra copia y se
/// vuelve a sellar el paquete; sus ejecutables no cambian, así que siguen siendo los mismos para el
/// cortafuegos, en la misma ruta. Si algo falla, solo se quedan los iconos.
async fn fuera_del_dock(app: &Path) {
    let plist = app.join("Contents/Info.plist");
    let plutil = async |orden: &[&str]| {
        Command::new("/usr/bin/plutil")
            .args(orden)
            .arg(&plist)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .status()
            .await
            .is_ok_and(|estado| estado.success())
    };
    // Falla si ya lo dice, que es lo normal a partir de la segunda vez.
    if !plutil(&["-insert", "LSUIElement", "-bool", "true"]).await {
        return;
    }
    let _ = Command::new("/usr/bin/codesign")
        .args(["--force", "--sign", "-"])
        .arg(app)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .status()
        .await;
}

fn parcial(destino: &Path) -> PathBuf {
    let mut nombre = destino.as_os_str().to_owned();
    nombre.push(".parcial");
    PathBuf::from(nombre)
}

fn tamano(ruta: &Path) -> u64 {
    std::fs::metadata(ruta).map_or(0, |m| m.len())
}

async fn descargar_dmg(
    paquete: &Parte,
    destino: &Path,
    salida: &Salida,
    avisar: &impl Fn(AvanceAmule),
) -> Result<()> {
    if tamano(destino) == paquete.bytes && verificar_sha256(destino, &paquete.sha256).await? {
        return Ok(());
    }
    if let Some(padre) = destino.parent() {
        tokio::fs::create_dir_all(padre).await?;
    }
    let ruta_parcial = parcial(destino);
    let mut archivo = tokio::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&ruta_parcial)
        .await?;

    let mut suma = Sha256::new();
    let mut hechos = 0_u64;
    let mut bufer = vec![0_u8; 1 << 20];
    loop {
        let n = archivo.read(&mut bufer).await?;
        if n == 0 {
            break;
        }
        suma.update(&bufer[..n]);
        hechos += n as u64;
    }
    if hechos > paquete.bytes {
        archivo.set_len(0).await?;
        archivo.rewind().await?;
        suma = Sha256::new();
        hechos = 0;
    }
    avisar(AvanceAmule::Descargando {
        hechos,
        total: paquete.bytes,
    });

    let mut intento = 0_u32;
    while hechos < paquete.bytes {
        let antes = hechos;
        match descargar_tramo(
            paquete,
            salida,
            &mut archivo,
            &mut suma,
            &mut hechos,
            avisar,
        )
        .await
        {
            Ok(()) => {}
            Err(err) => {
                // Solo cuentan los que no traen nada: con una conexión que se corta cada poco también se llega.
                if hechos.saturating_sub(antes) >= crate::componentes::AVANZA {
                    intento = 0;
                }
                intento += 1;
                if intento >= INTENTOS_DESCARGA {
                    return Err(err);
                }
                tokio::time::sleep(Duration::from_secs(1 << intento)).await;
            }
        }
    }

    avisar(AvanceAmule::Comprobando);
    archivo.sync_all().await?;
    drop(archivo);
    if crate::hash::hexadecimal(&suma.finalize()) != paquete.sha256 {
        let _ = tokio::fs::remove_file(&ruta_parcial).await;
        return Err("aMule no ha llegado como lo publicó su autor: se ha descartado".into());
    }
    tokio::fs::rename(&ruta_parcial, destino).await?;
    Ok(())
}

/// Pide lo que falta. Si se elige otra red lo deja sin fallar: lo que quede se pide por la nueva.
async fn descargar_tramo(
    paquete: &Parte,
    salida: &Salida,
    archivo: &mut tokio::fs::File,
    suma: &mut Sha256,
    hechos: &mut u64,
    avisar: &impl Fn(AvanceAmule),
) -> Result<()> {
    let (http, mut red) = salida.abrir(
        reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(20))
            .user_agent("Undaload")
            .https_only(true),
    )?;
    let mut peticion = http.get(&paquete.url);
    if *hechos > 0 {
        peticion = peticion.header("Range", format!("bytes={hechos}-"));
    }
    let pedir = tokio::time::timeout(ESPERA_DATOS, peticion.send());
    let Some(respuesta) = red.mientras(pedir).await else {
        return Ok(());
    };
    let mut respuesta = respuesta
        .map_err(|_| "el servidor de descarga de aMule no responde")?
        .map_err(|e| e.without_url())?
        .error_for_status()
        .map_err(|e| e.without_url())?;
    if *hechos > 0 && respuesta.status() != reqwest::StatusCode::PARTIAL_CONTENT {
        archivo.set_len(0).await?;
        archivo.rewind().await?;
        *suma = Sha256::new();
        *hechos = 0;
    }
    loop {
        let traer = tokio::time::timeout(ESPERA_DATOS, respuesta.chunk());
        let Some(trozo) = red.mientras(traer).await else {
            archivo.flush().await?;
            return Ok(());
        };
        let trozo = trozo
            .map_err(|_| "la descarga de aMule se quedó parada")?
            .map_err(|e| e.without_url())?;
        let Some(trozo) = trozo else { break };
        if *hechos + trozo.len() as u64 > paquete.bytes {
            return Err(
                "aMule ha llegado más grande de lo que se publicó: se ha descartado".into(),
            );
        }
        archivo.write_all(&trozo).await?;
        suma.update(&trozo);
        *hechos += trozo.len() as u64;
        avisar(AvanceAmule::Descargando {
            hechos: *hechos,
            total: paquete.bytes,
        });
    }
    archivo.flush().await?;
    if *hechos < paquete.bytes {
        return Err("la descarga de aMule se cortó antes de terminar".into());
    }
    Ok(())
}

async fn verificar_sha256(ruta: &Path, esperado: &str) -> Result<bool> {
    let ruta = ruta.to_path_buf();
    let real = tokio::task::spawn_blocking(move || crate::hash::sha256_archivo(&ruta))
        .await
        .map_err(|e| format!("no se pudo comprobar aMule: {}", crate::fallos::causa(&e)))??;
    Ok(real == esperado)
}

/// Guarda de desmontaje automático para que un DMG nunca quede montado ni siquiera ante error.
struct GuardiaMontaje {
    punto: PathBuf,
    desmontado: bool,
}

impl GuardiaMontaje {
    /// Lo intenta por las buenas, por las malas y otra vez al rato: Spotlight puede estar mirándolo. Si ni así, lo dice en
    /// el diario y se vuelve a probar al soltarlo; lo que quede lo retira la siguiente instalación.
    fn desmontar(&mut self) {
        if self.desmontado {
            return;
        }
        for (orden, antes) in [
            (&["detach", "-quiet"][..], Duration::ZERO),
            (&["detach", "-force", "-quiet"], Duration::ZERO),
            (&["detach", "-force", "-quiet"], Duration::from_millis(700)),
        ] {
            std::thread::sleep(antes);
            let _ = std::process::Command::new("/usr/bin/hdiutil")
                .args(orden)
                .arg(&self.punto)
                .status();
            // Montada no se puede quitar: que ya no esté es la prueba de que ha salido.
            let _ = std::fs::remove_dir(&self.punto);
            self.desmontado = !self.punto.exists();
            if self.desmontado {
                return;
            }
        }
        undaload_sistema::diario::anotar("amule", "la imagen de aMule sigue montada");
    }
}

impl Drop for GuardiaMontaje {
    fn drop(&mut self) {
        self.desmontar();
    }
}

/// Retira carpetas `montaje-*` que pudieron quedar de una instalación interrumpida.
fn limpiar_montajes_antiguos(carpeta: &Path) {
    let Ok(entradas) = std::fs::read_dir(carpeta) else {
        return;
    };
    for entrada in entradas.flatten() {
        let ruta = entrada.path();
        let es_montaje = ruta
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("montaje-"));
        if !es_montaje || !ruta.is_dir() {
            continue;
        }
        let _ = std::process::Command::new("/usr/bin/hdiutil")
            .args(["detach", "-force", "-quiet"])
            .arg(&ruta)
            .status();
        let _ = std::fs::remove_dir(&ruta);
    }
}

/// Saca una app de una imagen de disco y la deja en `carpeta`. La imagen se monta sin que se vea y se desmonta
/// siempre.
pub(crate) async fn sacar_de_dmg(dmg: &Path, app: &str, carpeta: &Path) -> Result<()> {
    limpiar_montajes_antiguos(carpeta);
    let sufijo = generar_clave_aleatoria().await?;
    let punto = carpeta.join(format!("montaje-{}", &sufijo[..12]));
    tokio::fs::create_dir_all(&punto).await?;

    let salida = Command::new("/usr/bin/hdiutil")
        .args(["attach", "-nobrowse", "-readonly", "-quiet", "-mountpoint"])
        .arg(&punto)
        .arg(dmg)
        .kill_on_drop(true)
        .output()
        .await?;
    if !salida.status.success() {
        let _ = tokio::fs::remove_dir(&punto).await;
        return Err(crate::fallos::ajeno(
            &format!("no se pudo abrir la imagen de {app}"),
            String::from_utf8_lossy(&salida.stderr).trim(),
        ));
    }

    let mut guardia = GuardiaMontaje {
        punto: punto.clone(),
        desmontado: false,
    };

    let origen = punto.join(app);
    if !origen.is_dir() {
        guardia.desmontar();
        return Err(format!("la imagen no contiene {app}").into());
    }

    let tmp_app = carpeta.join(format!("{app}.tmp"));
    if tmp_app.exists() {
        tokio::fs::remove_dir_all(&tmp_app).await?;
    }
    let copia = Command::new("/usr/bin/ditto")
        .arg(&origen)
        .arg(&tmp_app)
        .kill_on_drop(true)
        .output()
        .await?;
    guardia.desmontar();

    if !copia.status.success() {
        let _ = tokio::fs::remove_dir_all(&tmp_app).await;
        return Err(crate::fallos::al_sacar(
            &format!("no se pudo copiar {app}"),
            &copia.stderr,
            dmg,
        ));
    }

    let destino = carpeta.join(app);
    // Puede ser un enlace a uno que ya no está. Se quita el enlace, no lo que haya al otro lado.
    if destino.symlink_metadata().is_ok() {
        tokio::fs::remove_dir_all(&destino).await?;
    }
    tokio::fs::rename(&tmp_app, &destino).await?;
    Ok(())
}

async fn generar_clave_aleatoria() -> Result<String> {
    let mut azar = [0_u8; 16];
    let mut fuente = tokio::fs::File::open("/dev/urandom").await?;
    fuente.read_exact(&mut azar).await?;
    Ok(crate::hash::hexadecimal(&azar))
}

fn md5_hex(datos: &[u8]) -> String {
    crate::hash::hexadecimal(&Md5::digest(datos))
}

fn es_puerto_prohibido(puerto: u16) -> bool {
    PUERTOS_EVITADOS.contains(&puerto)
}

fn puerto_tcp_libre(ip: &str, puerto: u16) -> bool {
    !es_puerto_prohibido(puerto) && TcpListener::bind((ip, puerto)).is_ok()
}

fn puerto_udp_libre(ip: &str, puerto: u16) -> bool {
    !es_puerto_prohibido(puerto) && UdpSocket::bind((ip, puerto)).is_ok()
}

/// Elige un juego de 5 puertos libres evitando los de fábrica de aMule.
pub(crate) async fn elegir_puertos_libres() -> Result<PuertosAmule> {
    let mut semilla_bytes = [0_u8; 4];
    let mut fuente = tokio::fs::File::open("/dev/urandom").await?;
    fuente.read_exact(&mut semilla_bytes).await?;
    let mut estado = u32::from_le_bytes(semilla_bytes);
    let mut siguiente = || -> u16 {
        // LCG sencillo para explorar el rango 20000..=60000.
        estado = estado.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        20_000 + (estado % 40_000) as u16
    };

    let mut tcp = None;
    for _ in 0..500 {
        let cand = siguiente();
        let Some(mas3) = cand.checked_add(3) else {
            continue;
        };
        if puerto_tcp_libre(crate::rqbit::anfitrion(), cand)
            && puerto_udp_libre(crate::rqbit::anfitrion(), mas3)
        {
            tcp = Some(cand);
            break;
        }
    }
    let tcp = tcp.ok_or("no se encontró un puerto TCP/TCP+3 libre para aMule")?;
    let tcp_mas_3 = tcp + 3;

    let mut udp = None;
    for _ in 0..500 {
        let cand = siguiente();
        if cand != tcp && cand != tcp_mas_3 && puerto_udp_libre(crate::rqbit::anfitrion(), cand) {
            udp = Some(cand);
            break;
        }
    }
    let udp = udp.ok_or("no se encontró un puerto UDP libre para aMule")?;

    let mut usados = [tcp, udp, tcp_mas_3, 0, 0];
    let ec = elegir_puerto_local_libre(&mut siguiente, &usados)?;
    usados[3] = ec;
    let api = elegir_puerto_local_libre(&mut siguiente, &usados)?;

    Ok(PuertosAmule {
        tcp,
        udp,
        tcp_mas_3,
        ec,
        api,
    })
}

/// Los guardados, menos los que hoy tiene otro programa: esos se cambian solo por esta vez, que la
/// persona puede haber abierto los suyos en el router.
async fn libres_hoy(guardados: PuertosAmule) -> Result<PuertosAmule> {
    libres_hoy_si(guardados, puerto_tcp_libre, puerto_udp_libre).await
}

async fn libres_hoy_si(
    guardados: PuertosAmule,
    tcp_libre: impl Fn(&'static str, u16) -> bool,
    udp_libre: impl Fn(&'static str, u16) -> bool,
) -> Result<PuertosAmule> {
    let fuera = crate::rqbit::anfitrion();
    let p = guardados;
    let tcp = tcp_libre(fuera, p.tcp) && udp_libre(fuera, p.tcp_mas_3);
    let udp = udp_libre(fuera, p.udp);
    let ec = tcp_libre("127.0.0.1", p.ec);
    let api = tcp_libre("127.0.0.1", p.api);
    if tcp && udp && ec && api {
        return Ok(p);
    }
    let otros = elegir_puertos_libres().await?;
    let elegir = |vale, suyo, otro| if vale { suyo } else { otro };
    Ok(PuertosAmule {
        tcp: elegir(tcp, p.tcp, otros.tcp),
        tcp_mas_3: elegir(tcp, p.tcp_mas_3, otros.tcp_mas_3),
        udp: elegir(udp, p.udp, otros.udp),
        ec: elegir(ec, p.ec, otros.ec),
        api: elegir(api, p.api, otros.api),
    })
}

fn elegir_puerto_local_libre(siguiente: &mut impl FnMut() -> u16, usados: &[u16]) -> Result<u16> {
    for _ in 0..500 {
        let cand = siguiente();
        if !usados.contains(&cand) && puerto_tcp_libre("127.0.0.1", cand) {
            return Ok(cand);
        }
    }
    TcpListener::bind(("127.0.0.1", 0))
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .map_err(|e| {
            format!(
                "no se encontró puerto local libre: {}",
                crate::fallos::causa(&e)
            )
            .into()
        })
}

/// Puertos del aMule que la persona ya tenía. Si están redirigidos en su router, con ellos hay ID alta
/// sin tocar nada.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Heredados {
    /// Puerto TCP; el UDP de servidores es este más tres.
    pub tcp: u16,
    /// Puerto UDP.
    pub udp: u16,
    /// Con ellos hubo ID alta. Si no, no se vuelve a intentar hasta que cambien. Solo se descartan
    /// con el cortafuegos de macOS ya abierto: antes de eso ningún puerto habría servido.
    pub vale: bool,
    /// El router y la dirección del Mac con los que se comprobó. Un «no» de otra red no dice nada.
    pub sitio: Option<Sitio>,
}

const HEREDADOS: &str = "heredados.json";

/// Dónde guarda aMule su configuración en macOS.
pub(crate) fn conf_del_otro_amule() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .map(|casa| PathBuf::from(casa).join("Library/Application Support/aMule/amule.conf"))
}

/// Dónde guarda lo que baja el aMule que la persona tenga instalado aparte, si lo tiene. Se lee de su configuración: de
/// la carpeta no se mira nada.
#[must_use]
pub fn carpeta_del_otro_amule() -> Option<PathBuf> {
    let conf = std::fs::read_to_string(conf_del_otro_amule()?).ok()?;
    entrada_en_conf(&conf)
}

fn entrada_en_conf(texto: &str) -> Option<PathBuf> {
    let valor = texto
        .lines()
        .find_map(|l| l.trim().strip_prefix("IncomingDir="))?;
    Some(PathBuf::from(valor.trim())).filter(|r| r.is_absolute())
}

/// Los puertos que dice una configuración de aMule. Solo se miran esas dos claves de su sección: el
/// archivo lleva también contraseñas.
pub(crate) fn puertos_en_conf(texto: &str) -> Option<(u16, u16)> {
    let (mut tcp, mut udp) = (None, None);
    let mut en_emule = false;
    for linea in texto.lines().map(str::trim) {
        if linea.starts_with('[') {
            en_emule = linea.eq_ignore_ascii_case("[eMule]");
        } else if en_emule && let Some((clave, valor)) = linea.split_once('=') {
            match clave.trim() {
                "Port" => tcp = valor.trim().parse::<u16>().ok(),
                "UDPPort" => udp = valor.trim().parse::<u16>().ok(),
                _ => {}
            }
        }
    }
    let (tcp, udp) = (tcp?, udp?);
    (tcp >= 1024 && udp >= 1024 && tcp <= u16::MAX - 3 && udp != tcp + 3).then_some((tcp, udp))
}

/// ¿Nadie los usa ahora? Con el otro aMule abierto son suyos, también si aún no los ha cogido.
pub(crate) fn heredables(tcp: u16, udp: u16) -> bool {
    if otro_amule_abierto() {
        return false;
    }
    let ip = crate::rqbit::anfitrion();
    TcpListener::bind((ip, tcp)).is_ok()
        && UdpSocket::bind((ip, udp)).is_ok()
        && UdpSocket::bind((ip, tcp + 3)).is_ok()
}

pub(crate) fn leer_heredados(carpeta_config: &Path) -> Option<Heredados> {
    let texto = std::fs::read_to_string(carpeta_config.join(HEREDADOS)).ok()?;
    let v: Value = serde_json::from_str(&texto).ok()?;
    let puerto = |clave: &str| {
        v.get(clave)
            .and_then(Value::as_u64)
            .and_then(|p| u16::try_from(p).ok())
    };
    let vale = v.get("vale")?.as_bool()?;
    let sitio = v
        .get("sitio")
        .and_then(|s| serde_json::from_value(s.clone()).ok());
    // Los descartes antiguos no miraban el permiso de macOS ni decían en qué red: no cuentan.
    if !vale && (sitio.is_none() || v.get("con_permiso").and_then(Value::as_bool) != Some(true)) {
        return None;
    }
    Some(Heredados {
        tcp: puerto("tcp").filter(|p| *p <= u16::MAX - 3)?,
        udp: puerto("udp")?,
        vale,
        sitio,
    })
}

/// Como si no se hubieran probado.
pub(crate) fn olvidar_heredados(carpeta_config: &Path) -> Result<()> {
    match std::fs::remove_file(carpeta_config.join(HEREDADOS)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

pub(crate) fn guardar_heredados(carpeta_config: &Path, h: &Heredados) -> Result<()> {
    escribir_privado(
        &carpeta_config.join(HEREDADOS),
        serde_json::json!({
            "tcp": h.tcp,
            "udp": h.udp,
            "vale": h.vale,
            "con_permiso": true,
            "sitio": h.sitio,
        })
        .to_string()
        .as_bytes(),
    )
}

/// ¿Está abierto el aMule de la persona? El de la app se llama igual, pero es `amuled`.
pub(crate) fn otro_amule_abierto() -> bool {
    std::process::Command::new("/bin/ps")
        .args(["-axo", "comm="])
        .output()
        .is_ok_and(|s| otro_amule_en(&String::from_utf8_lossy(&s.stdout)))
}

fn otro_amule_en(listado: &str) -> bool {
    listado.lines().any(|l| {
        let programa = l.trim().rsplit('/').next().unwrap_or_default();
        programa.eq_ignore_ascii_case("amule")
    })
}

/// Los puertos de este arranque: los heredados si valen y están libres; si no, los propios.
fn con_heredados(propios: PuertosAmule, carpeta_config: &Path) -> PuertosAmule {
    con_heredados_si(propios, carpeta_config, heredables)
}

fn con_heredados_si(
    propios: PuertosAmule,
    carpeta_config: &Path,
    disponibles: impl FnOnce(u16, u16) -> bool,
) -> PuertosAmule {
    match leer_heredados(carpeta_config) {
        Some(h) if h.vale && disponibles(h.tcp, h.udp) => PuertosAmule {
            tcp: h.tcp,
            udp: h.udp,
            tcp_mas_3: h.tcp + 3,
            ..propios
        },
        _ => propios,
    }
}

pub(crate) async fn cargar_o_elegir_puertos(carpeta_config: &Path) -> Result<PuertosAmule> {
    let ruta = carpeta_config.join("puertos.json");
    if let Ok(texto) = std::fs::read_to_string(&ruta)
        && let Ok(valor) = serde_json::from_str::<Value>(&texto)
        && let (Some(tcp), Some(udp), Some(tcp_mas_3), Some(ec), Some(api)) = (
            valor
                .get("tcp")
                .and_then(Value::as_u64)
                .and_then(|v| u16::try_from(v).ok()),
            valor
                .get("udp")
                .and_then(Value::as_u64)
                .and_then(|v| u16::try_from(v).ok()),
            valor
                .get("tcp_mas_3")
                .and_then(Value::as_u64)
                .and_then(|v| u16::try_from(v).ok()),
            valor
                .get("ec")
                .and_then(Value::as_u64)
                .and_then(|v| u16::try_from(v).ok()),
            valor
                .get("api")
                .and_then(Value::as_u64)
                .and_then(|v| u16::try_from(v).ok()),
        )
        && tcp_mas_3 == tcp.saturating_add(3)
        && !es_puerto_prohibido(tcp)
        && !es_puerto_prohibido(udp)
    {
        return Ok(PuertosAmule {
            tcp,
            udp,
            tcp_mas_3,
            ec,
            api,
        });
    }
    let puertos = elegir_puertos_libres().await?;
    guardar_puertos(carpeta_config, puertos)?;
    Ok(puertos)
}

/// Los de los próximos arranques.
pub(crate) fn guardar_puertos(carpeta_config: &Path, puertos: PuertosAmule) -> Result<()> {
    let json = serde_json::to_string_pretty(&serde_json::json!({
        "tcp": puertos.tcp,
        "udp": puertos.udp,
        "tcp_mas_3": puertos.tcp_mas_3,
        "ec": puertos.ec,
        "api": puertos.api,
    }))?;
    escribir_privado(&carpeta_config.join("puertos.json"), json.as_bytes())
}

/// Resuelve la dirección IPv4 activa de una interfaz de red en macOS mediante `ifconfig`.
/// Falla con un error claro en español si la interfaz no existe, está caída o carece de IP.
pub fn resolver_ip_interfaz(interfaz: &str) -> Result<IpAddr> {
    if interfaz.trim().is_empty() {
        return Err("el nombre de la interfaz de red no puede estar vacío".into());
    }
    let salida = std::process::Command::new("/sbin/ifconfig")
        .arg(interfaz)
        .output()
        .map_err(|e| {
            format!(
                "no se pudo mirar la red «{interfaz}»: {}",
                crate::fallos::causa(&e)
            )
        })?;
    if !salida.status.success() {
        return Err(format!(
            "la red «{interfaz}» no está, y eD2k no arranca para no salir por otra"
        )
        .into());
    }
    let texto = String::from_utf8_lossy(&salida.stdout);
    parsear_ip_ifconfig(&texto).ok_or_else(|| {
        format!("la red «{interfaz}» no tiene dirección, y eD2k no arranca para no salir por otra")
            .into()
    })
}

fn parsear_ip_ifconfig(salida: &str) -> Option<IpAddr> {
    for linea in salida.lines() {
        let limpia = linea.trim();
        if let Some(resto) = limpia.strip_prefix("inet ")
            && let Some(token) = resto.split_whitespace().next()
            && let Ok(ip) = token.parse::<IpAddr>()
        {
            return Some(ip);
        }
    }
    None
}

/// Convierte un límite de velocidad en bytes/s a KiB/s (formato de `amule.conf` en aMule 3.2.0).
/// `None` se representa como `0` (sin límite).
#[must_use]
pub fn bps_a_kib_amule(limite: Option<NonZeroU32>) -> u64 {
    limite.map_or(0, |v| u64::from(v.get()).div_ceil(1024).max(1))
}

/// Actualiza `[eMule]/MaxDownload` y `[eMule]/MaxUpload` en `amule.conf` preservando `0600`. Si ya están así no lo
/// escribe: con algo bajando se pide cada segundo, y cada vez se esperaba al disco.
pub fn aplicar_limites_conf(
    ruta_conf: &Path,
    bajada: Option<NonZeroU32>,
    subida: Option<NonZeroU32>,
) -> Result<()> {
    let antes = std::fs::read_to_string(ruta_conf).ok();
    let mut texto = antes.clone().unwrap_or_default();
    let max_down = bps_a_kib_amule(bajada).to_string();
    let max_up = bps_a_kib_amule(subida).to_string();
    establecer_clave_ini(&mut texto, "eMule", "MaxDownload", &max_down);
    establecer_clave_ini(&mut texto, "eMule", "MaxUpload", &max_up);
    if antes.as_ref() == Some(&texto) {
        // aMule lo vuelve a escribir cuando quiere, y lleva claves.
        if std::fs::metadata(ruta_conf)?.permissions().mode() & 0o777 != 0o600 {
            std::fs::set_permissions(ruta_conf, std::fs::Permissions::from_mode(0o600))?;
        }
        return Ok(());
    }
    if let Some(padre) = ruta_conf.parent() {
        std::fs::create_dir_all(padre)?;
    }
    escribir_privado(ruta_conf, texto.as_bytes())
}

/// Escribe `[eMule]/Address` y `[eMule]/NetworkInterface` en `amule.conf` preservando `0600`.
pub fn aplicar_interfaz_conf(ruta_conf: &Path, interfaz: &str, ip: IpAddr) -> Result<()> {
    let mut texto = std::fs::read_to_string(ruta_conf).unwrap_or_default();
    let ip_s = ip.to_string();
    establecer_clave_ini(&mut texto, "eMule", "Address", &ip_s);
    establecer_clave_ini(&mut texto, "eMule", "NetworkInterface", interfaz);
    if let Some(padre) = ruta_conf.parent() {
        std::fs::create_dir_all(padre)?;
    }
    escribir_privado(ruta_conf, texto.as_bytes())
}

/// Donde aMule deja que la app le diga que guarde o comparta. Lo lee al arrancar.
const PERMITIDAS: &str = "allowed-remote-dirs.dat";

/// Las que la persona comparte tal como las tiene: aMule las lee y no puede escribir en ellas.
pub(crate) const MIAS: &str = "carpetas-mias.dat";

/// Las carpetas de la persona que se comparten en eD2k.
pub(crate) fn carpetas_mias(config: &Path) -> Vec<PathBuf> {
    leer_carpetas(&config.join(MIAS))
}

/// Apunta cuáles son.
///
/// # Errors
/// Si no se puede guardar o alguna tiene un nombre que no cabe en una línea.
pub(crate) fn guardar_carpetas_mias(config: &Path, carpetas: &[PathBuf]) -> Result<()> {
    let mut texto = String::new();
    for c in carpetas {
        let nombre = c.to_str().filter(|n| !n.contains('\n'));
        texto += nombre.ok_or("el nombre de esa carpeta tiene algo que aMule no entiende")?;
        texto.push('\n');
    }
    escribir_privado(&config.join(MIAS), texto.as_bytes())
}

pub(crate) fn carpetas_permitidas(config: &Path) -> Vec<PathBuf> {
    let mias = carpetas_mias(config);
    let mut todas = leer_carpetas(&config.join(PERMITIDAS));
    todas.retain(|c| !mias.contains(c));
    todas
}

fn leer_carpetas(lista: &Path) -> Vec<PathBuf> {
    let texto = std::fs::read_to_string(lista).unwrap_or_default();
    let lineas = texto.lines().map(str::trim).filter(|l| !l.is_empty());
    lineas.map(PathBuf::from).collect()
}

/// aMule guarda las rutas sin enlaces.
pub(crate) fn sin_enlaces(ruta: &Path) -> PathBuf {
    ruta.canonicalize().unwrap_or_else(|_| ruta.to_owned())
}

fn esta_en(carpetas: &[PathBuf], cual: &Path) -> bool {
    let cual = sin_enlaces(cual);
    carpetas.iter().any(|c| cual.starts_with(c))
}

/// Deja que aMule use `carpeta` y lo que lleve dentro. Dice si es nueva: entonces hay que reiniciarlo.
///
/// # Errors
/// Si no se puede apuntar.
pub(crate) fn permitir_carpeta(config: &Path, carpeta: &Path) -> Result<bool> {
    let carpeta = sin_enlaces(carpeta);
    let mut todas = carpetas_permitidas(config);
    if todas.iter().any(|c| carpeta.starts_with(c)) {
        return Ok(false);
    }
    todas.push(carpeta);
    let texto: String = todas.iter().map(|c| format!("{}\n", c.display())).collect();
    escribir_privado(&config.join(PERMITIDAS), texto.as_bytes())?;
    Ok(true)
}

/// Genera o actualiza las claves mínimas de `amule.conf` con permisos `0600`.
fn escribir_amule_conf(
    ruta: &Path,
    puertos: PuertosAmule,
    incoming: &Path,
    temp: &Path,
    clave_ec_md5: &str,
) -> Result<()> {
    let existente = std::fs::read_to_string(ruta).unwrap_or_default();
    let mut texto = if existente.trim().is_empty() {
        String::new()
    } else {
        existente
    };

    let incoming_s = incoming.to_string_lossy();
    let temp_s = temp.to_string_lossy();
    let tcp_s = puertos.tcp.to_string();
    let udp_s = puertos.udp.to_string();
    let ec_s = puertos.ec.to_string();
    let api_s = puertos.api.to_string();

    let ajustes = [
        ("eMule", "Port", tcp_s.as_str()),
        ("eMule", "UDPPort", udp_s.as_str()),
        ("eMule", "ConnectToED2K", "1"),
        ("eMule", "ConnectToKad", "1"),
        ("eMule", "Autoconnect", "1"),
        ("eMule", "IncomingDir", incoming_s.as_ref()),
        ("eMule", "TempDir", temp_s.as_ref()),
        ("eMule", "UPnPEnabled", "0"),
        // Preguntaría en GitHub si hay versión nueva y se bajaría cada mes una base de países: de lo primero se ocupa la app, y lo
        // segundo no lo usa nadie.
        ("eMule", "NewVersionCheck", "0"),
        ("eMule", "GeoIPEnabled", "0"),
        ("eMule", "GeoIPAutoUpdate", "0"),
        // De uno en uno y por orden: con dos a la vez se queda el que antes contesta, no el mejor.
        ("eMule", "SafeServerConnect", "1"),
        // Con ID baja, aMule prueba otros tres por su cuenta y deja la conexión en el aire 15 s cada
        // vez. De eso se ocupa la app, que además sabe lo que dice Kad.
        ("eMule", "SmartIdCheck", "0"),
        // La app lo apaga mientras la red filtra, y aMule lo recuerda.
        ("eMule", "Reconnect", "1"),
        // Los servidores solo salen de las listas comprobadas: los que anuncian otros traen falsos.
        ("eMule", "AddServerListFromServer", "0"),
        ("eMule", "AddServerListFromClient", "0"),
        // Su vigilancia de carpetas puede dejarlo colgado al arrancar en macOS, y no hace falta: la
        // app le dice cuándo hay algo nuevo que compartir.
        ("eMule", "AutoRescanSharedDirs", "0"),
        // La lista de bloqueo la pone y la renueva la app; vacía, no filtra nada.
        ("eMule", "FilterLevel", "127"),
        ("eMule", "IPFilterAutoLoad", "0"),
        ("ExternalConnect", "IpFilterClients", "1"),
        ("ExternalConnect", "IpFilterServers", "1"),
        ("ExternalConnect", "AcceptExternalConnections", "1"),
        ("ExternalConnect", "ECAddress", "127.0.0.1"),
        ("ExternalConnect", "ECPort", ec_s.as_str()),
        ("ExternalConnect", "ECPassword", clave_ec_md5),
        ("ExternalConnect", "UPnPECEnabled", "0"),
        ("AmuleApi", "Enabled", "1"),
        ("AmuleApi", "BindAddress", "127.0.0.1"),
        ("AmuleApi", "HttpPort", api_s.as_str()),
    ];

    for (seccion, clave, valor) in ajustes {
        establecer_clave_ini(&mut texto, seccion, clave, valor);
    }

    escribir_privado(ruta, texto.as_bytes())
}

/// Fija `clave=valor` dentro de `[seccion]` preservando el resto del archivo INI.
fn establecer_clave_ini(texto: &mut String, seccion: &str, clave: &str, valor: &str) {
    let cabecera = format!("[{seccion}]");
    let mut lineas: Vec<String> = texto.lines().map(String::from).collect();
    let inicio_sec = lineas.iter().position(|l| l.trim() == cabecera);

    if let Some(inicio) = inicio_sec {
        let fin = lineas[inicio + 1..]
            .iter()
            .position(|l| l.trim_start().starts_with('['))
            .map_or(lineas.len(), |offset| inicio + 1 + offset);
        let prefijo = format!("{clave}=");
        if let Some(pos) = lineas[inicio + 1..fin]
            .iter()
            .position(|l| l.trim_start().starts_with(&prefijo))
        {
            lineas[inicio + 1 + pos] = format!("{clave}={valor}");
        } else {
            lineas.insert(fin, format!("{clave}={valor}"));
        }
    } else {
        if !lineas.is_empty() && !lineas.last().is_some_and(|l| l.is_empty()) {
            lineas.push(String::new());
        }
        lineas.push(cabecera);
        lineas.push(format!("{clave}={valor}"));
    }

    *texto = lineas.join("\n");
    texto.push('\n');
}

/// Escribe un archivo con permisos `0600` (solo legible y escribible por el usuario).
pub(crate) fn escribir_privado(ruta: &Path, datos: &[u8]) -> Result<()> {
    let tmp = ruta.with_extension("tmp");
    {
        use std::io::Write as _;
        let mut archivo = std::fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(&tmp)?;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
        archivo.write_all(datos)?;
        archivo.sync_all()?;
    }
    std::fs::rename(&tmp, ruta)?;
    std::fs::set_permissions(ruta, std::fs::Permissions::from_mode(0o600))?;
    Ok(())
}

/// Baja los nodos de Kad por HTTPS si no hay ninguno que sirva. Los que ya había solo se cambian por otros
/// buenos: sin red, se quedan.
async fn precargar_lista(destino: &Path, url: &str, salida: &Salida) -> Result<()> {
    if (1..=MAXIMO_LISTA as u64).contains(&tamano(destino))
        && nodos_que_sirven(&tokio::fs::read(destino).await?).is_some()
    {
        return Ok(());
    }
    let (http, _) = salida.abrir(
        reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .user_agent("Undaload")
            .https_only(true),
    )?;
    let mut respuesta = http.get(url).send().await?.error_for_status()?;
    let mut bytes = Vec::new();
    while let Some(trozo) = respuesta.chunk().await? {
        if bytes.len() + trozo.len() > MAXIMO_LISTA {
            return Err("lista demasiado grande".into());
        }
        bytes.extend_from_slice(&trozo);
    }
    let Some(nodos) = nodos_que_sirven(&bytes) else {
        return Err("la lista de nodos de Kad no se entiende o no trae ninguno".into());
    };
    let tmp = destino.with_extension("tmp");
    tokio::fs::write(&tmp, &nodos).await?;
    tokio::fs::rename(&tmp, destino).await?;
    Ok(())
}

/// El mismo `nodes.dat`, solo con los contactos de Internet a los que se puede preguntar. Nada si no es de
/// la versión 2, que es la que escribe aMule, si está a medias o si no queda ninguno.
fn nodos_que_sirven(datos: &[u8]) -> Option<Vec<u8>> {
    let numero = |desde: usize| {
        let trozo = datos.get(desde..desde + 4)?;
        Some(u32::from_le_bytes(trozo.try_into().ok()?))
    };
    let cuantos = usize::try_from(numero(8)?).ok()?;
    if numero(0)? != 0
        || numero(4)? != 2
        || cuantos > MAX_NODOS_KAD
        || datos.len() != CABECERA_KAD + cuantos * NODO_KAD
    {
        return None;
    }
    let sirve = |nodo: &[u8; NODO_KAD]| {
        // La IP va al revés; detrás, el puerto UDP, el TCP y la versión de Kad. Con la 1 ya no se habla.
        let ip = Ipv4Addr::new(nodo[19], nodo[18], nodo[17], nodo[16]);
        nodo[..16].iter().any(|b| *b != 0)
            && !undaload_sources::net::ip_es_local(IpAddr::V4(ip))
            && nodo[20..22] != [0, 0]
            && nodo[24] > 1
    };
    let (nodos, _) = datos[CABECERA_KAD..].as_chunks::<NODO_KAD>();
    let buenos: Vec<_> = nodos.iter().copied().filter(sirve).collect();
    if buenos.is_empty() {
        return None;
    }
    let mut salida = datos[..8].to_vec();
    salida.extend(u32::try_from(buenos.len()).ok()?.to_le_bytes());
    salida.extend(buenos.as_flattened());
    Some(salida)
}

/// Fija la contraseña admin de `amuleapi` pasándola únicamente por `stdin`.
async fn fijar_clave_amuleapi(
    amuleapi: &Path,
    carpeta_config: &Path,
    clave_api: &str,
) -> Result<()> {
    let mut orden = Command::from(encerrado(amuleapi, &[], &[], &[carpeta_config], &[])?);
    orden
        .arg("--config-dir")
        .arg(carpeta_config)
        .arg("--set-admin-pass-stdin");
    darle_la_clave(orden, clave_api, ESPERA_CLAVE).await?;
    let archivo_pw = carpeta_config.join("amuleapi-passwords");
    if archivo_pw.is_file() {
        let _ = std::fs::set_permissions(&archivo_pw, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

/// Se la escribe y espera a que acabe, con tope: si se queda colgado se cierra, y aMule no se queda arrancando para siempre.
async fn darle_la_clave(mut orden: Command, clave_api: &str, plazo: Duration) -> Result<()> {
    let mut hijo = orden
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let hacer = async {
        if let Some(mut stdin) = hijo.stdin.take() {
            stdin.write_all(clave_api.as_bytes()).await?;
            stdin.write_all(b"\n").await?;
            stdin.flush().await?;
        }
        hijo.wait_with_output().await
    };
    let Ok(salida) = tokio::time::timeout(plazo, hacer).await else {
        let cuanto = format!("amuleapi: {} s", plazo.as_secs());
        return Err(crate::fallos::ajeno(
            "aMule no contesta al prepararlo. Vuelve a probar en un momento",
            cuanto,
        ));
    };
    let salida = salida?;
    if !salida.status.success() {
        let stderr = String::from_utf8_lossy(&salida.stderr);
        return Err(crate::fallos::ajeno(
            "No se pudo configurar aMule",
            stderr.trim(),
        ));
    }
    Ok(())
}

/// Como [`Amuled::instalar_y_arrancar_con_opciones`], sin red: ni se conecta, ni macOS le deja salir de este Mac o
/// escuchar para otros.
#[cfg(test)]
pub(crate) async fn sin_red(app: &Path, carpeta: &Path, descargas: &Path) -> Result<Amuled> {
    const SOLO_AQUI: &str = r#"(version 1)(allow default)(deny network*)
        (allow network* (local ip "localhost:*"))(allow network* (remote ip "localhost:*"))
        (allow network* (local unix))(allow network* (remote unix))"#;
    let binarios = binarios_en_app(app).ok_or("ahí no está aMule 3.2")?;
    let config = carpeta.join("config");
    for c in ["config", "temp", "logs"] {
        std::fs::create_dir_all(carpeta.join(c))?;
    }
    let puertos = elegir_puertos_libres().await?;
    let clave_ec = md5_hex(generar_clave_aleatoria().await?.as_bytes());
    let conf = config.join("amule.conf");
    escribir_amule_conf(&conf, puertos, descargas, &carpeta.join("temp"), &clave_ec)?;
    let mut texto = std::fs::read_to_string(&conf)?;
    for clave in ["ConnectToED2K", "ConnectToKad", "Autoconnect", "Reconnect"] {
        establecer_clave_ini(&mut texto, "eMule", clave, "0");
    }
    establecer_clave_ini(&mut texto, "eMule", "Address", "127.0.0.1");
    std::fs::write(&conf, texto)?;
    let clave_api = generar_clave_aleatoria().await?;
    fijar_clave_amuleapi(&binarios.amuleapi, &config, &clave_api).await?;
    let (registro, salida) = Registro::nuevo(&carpeta.join("logs/amuled.log"))?;
    let proceso = Command::new("/usr/bin/sandbox-exec")
        .args(["-p", SOLO_AQUI])
        .arg(&binarios.amuled)
        .arg("-c")
        .arg(&config)
        .stdin(Stdio::null())
        .stdout(salida.try_clone()?)
        .stderr(salida)
        .spawn()?;
    let mut propio = Amuled {
        proceso,
        url_api: format!("http://127.0.0.1:{}", puertos.api),
        clave_api,
        puertos,
        carpeta_config: config,
        interfaz_atada: None,
        vigilante_interfaz: None,
        ejecutable: binarios.amuled,
        servidores: Vec::new(),
        escribe: vec![sin_enlaces(carpeta)],
        registro,
    };
    if let Err(e) = esperar_listo(&mut propio.proceso, puertos.api, &propio.registro).await {
        propio.detener().await;
        return Err(e);
    }
    Ok(propio)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Con alguien leyendo dentro no sale por las buenas. Y si no llegó a montarse, se quita la carpeta y ya está.
    #[test]
    fn la_imagen_montada_sale_aunque_la_esten_mirando() {
        let base = std::env::temp_dir().join(format!("undaload-montaje-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (dentro, punto) = (base.join("dentro"), base.join("montaje-prueba"));
        for carpeta in [&dentro, &punto] {
            std::fs::create_dir_all(carpeta).expect("carpeta");
        }
        std::fs::write(dentro.join("algo"), "algo").expect("archivo");
        let imagen = base.join("prueba.dmg");
        let hdiutil = |orden: &[&str], ruta: &[&Path]| {
            let hecho = std::process::Command::new("/usr/bin/hdiutil")
                .args(orden)
                .args(ruta)
                .status();
            assert!(hecho.expect("hdiutil").success(), "{orden:?}");
        };
        hdiutil(&["create", "-quiet", "-srcfolder"], &[&dentro, &imagen]);
        hdiutil(
            &["attach", "-nobrowse", "-readonly", "-quiet", "-mountpoint"],
            &[&punto, &imagen],
        );
        let mirando = std::fs::File::open(punto.join("algo")).expect("montada");
        let mut guardia = GuardiaMontaje {
            punto: punto.clone(),
            desmontado: false,
        };
        guardia.desmontar();
        assert!(guardia.desmontado && !punto.exists());
        drop(mirando);
        std::fs::create_dir(&punto).expect("sin montar");
        drop(GuardiaMontaje {
            punto: punto.clone(),
            desmontado: false,
        });
        assert!(!punto.exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Un `nodes.dat` con esos contactos: IP, puerto UDP y versión de Kad.
    fn nodes_dat(nodos: &[([u8; 4], u16, u8)]) -> Vec<u8> {
        let mut datos = vec![0; 4];
        datos.extend(2_u32.to_le_bytes());
        datos.extend(u32::try_from(nodos.len()).expect("pocos").to_le_bytes());
        for ([a, b, c, d], udp, version) in nodos {
            datos.extend(1..=16_u8);
            datos.extend([d, c, b, a]);
            datos.extend(udp.to_le_bytes());
            datos.extend(4662_u16.to_le_bytes());
            datos.push(*version);
            datos.extend([0; 9]);
        }
        datos
    }

    const NODO: ([u8; 4], u16, u8) = ([176, 123, 5, 89], 4672, 8);

    #[test]
    fn de_los_nodos_de_kad_se_quedan_los_que_sirven() {
        let bueno = nodes_dat(&[NODO]);
        assert_eq!(nodos_que_sirven(&bueno).as_ref(), Some(&bueno));
        let mezcla = nodes_dat(&[
            ([192, 168, 0, 1], 4672, 8),
            NODO,
            (NODO.0, 0, 8),
            (NODO.0, 4672, 1),
        ]);
        assert_eq!(
            nodos_que_sirven(&mezcla),
            Some(bueno.clone()),
            "uno malo no tira los demás"
        );

        let mut otra_version = bueno.clone();
        otra_version[4] = 1;
        let mut dice_mas = bueno.clone();
        dice_mas[8] = 2;
        for mala in [
            &otra_version[..],
            &dice_mas,
            &bueno[..bueno.len() - 1],
            &nodes_dat(&[]),
            &nodes_dat(&[([10, 0, 0, 1], 4672, 8)]),
            b"<!DOCTYPE html>",
            b"",
        ] {
            assert_eq!(nodos_que_sirven(mala), None);
        }
    }

    /// Lo que guarda aMule vale más que nada: si no se puede bajar otra lista, no se toca.
    #[tokio::test]
    async fn sin_red_los_nodos_que_habia_se_quedan() {
        let carpeta = std::env::temp_dir().join(format!("undaload-nodos-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).expect("hay sitio");
        let destino = carpeta.join("nodes.dat");
        // No es HTTPS: se rechaza antes de salir.
        let sin_salida = "http://127.0.0.1:9/nodes.dat";
        let salida = Salida::default();
        std::fs::write(&destino, nodes_dat(&[NODO])).expect("se escribe");
        precargar_lista(&destino, sin_salida, &salida)
            .await
            .expect("ya hay nodos: no se pide nada");
        std::fs::write(&destino, b"de otra version").expect("se escribe");
        assert!(
            precargar_lista(&destino, sin_salida, &salida)
                .await
                .is_err()
        );
        assert_eq!(std::fs::read(&destino).expect("sigue"), b"de otra version");
        std::fs::remove_dir_all(&carpeta).expect("se quita");
    }

    #[tokio::test]
    async fn el_paquete_se_declara_sin_icono_sin_tocar_sus_programas() {
        let base = std::env::temp_dir().join(format!("undaload-dock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let app = base.join("aMule.app");
        let programas = app.join("Contents/MacOS");
        std::fs::create_dir_all(&programas).expect("paquete");
        for nombre in ["aMule", "amuled"] {
            std::fs::copy("/usr/bin/true", programas.join(nombre)).expect("programa");
        }
        std::fs::write(
            app.join("Contents/Info.plist"),
            r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict>
            <key>CFBundleExecutable</key><string>aMule</string>
            <key>CFBundleIdentifier</key><string>es.undaload.prueba</string></dict></plist>"#,
        )
        .expect("plist");
        let daemon = std::fs::read(programas.join("amuled")).expect("leer");

        // La segunda vez no cambia nada.
        fuera_del_dock(&app).await;
        fuera_del_dock(&app).await;

        let salida = |programa: &str, orden: &[&str], ruta: &Path| {
            std::process::Command::new(programa)
                .args(orden)
                .arg(ruta)
                .output()
                .expect(programa)
        };
        let dicho = salida(
            "/usr/bin/plutil",
            &["-extract", "LSUIElement", "raw", "-o", "-"],
            &app.join("Contents/Info.plist"),
        );
        assert_eq!(String::from_utf8_lossy(&dicho.stdout).trim(), "true");
        let sello = salida("/usr/bin/codesign", &["--verify", "--strict"], &app);
        assert!(sello.status.success(), "{sello:?}");
        assert_eq!(
            std::fs::read(programas.join("amuled")).expect("leer"),
            daemon,
            "el cortafuegos lo sigue reconociendo"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn el_vigilante_no_deja_suelto_a_su_hijo_aunque_lo_paren_al_nacer() {
        // Un tiempo que no usa nadie más, para reconocerlos.
        let marca = format!(
            "{}.{}",
            7_000 + std::process::id() % 1_000,
            std::process::id()
        );
        for espera in 0..25 {
            let mut vigilante = std::process::Command::new("/bin/sh")
                .args(["-c", VIGILANTE, "prueba", "/bin/sleep", &marca])
                .env("UNDALOAD_PID", std::process::id().to_string())
                .spawn()
                .expect("vigilante");
            std::thread::sleep(Duration::from_millis(espera));
            let _ = std::process::Command::new("/bin/kill")
                .args(["-TERM", &vigilante.id().to_string()])
                .status();
            vigilante.wait().expect("fin");
        }
        let vivos = std::process::Command::new("/bin/ps")
            .args(["-ax", "-o", "command"])
            .output()
            .expect("ps");
        let vivos = String::from_utf8_lossy(&vivos.stdout).into_owned();
        assert!(
            !vivos.lines().any(|l| l == format!("/bin/sleep {marca}")),
            "quedó alguno suelto"
        );
    }

    /// Al elegir una VPN no puede seguir ni un segundo: aunque no haga caso, a la segunda se le mata.
    #[tokio::test]
    async fn apagarlo_ya_no_espera_a_uno_que_no_hace_caso() {
        let marca = format!(
            "{}.{}",
            8_000 + std::process::id() % 1_000,
            std::process::id()
        );
        // Con `exec`, quien no hace caso es un solo proceso: matarlo no deja nada suelto detrás.
        let sordo = format!("trap '' TERM; exec /bin/sleep {marca}");
        let proceso = Command::new("/bin/sh")
            .args(["-c", VIGILANTE, "prueba", "/bin/sh", "-c", &sordo])
            .env("UNDALOAD_PID", std::process::id().to_string())
            .kill_on_drop(true)
            .spawn()
            .expect("vigilante");
        let carpeta = std::env::temp_dir();
        let ruta = carpeta.join(format!("undaload-amuled-{}.log", std::process::id()));
        let (registro, _) = Registro::nuevo(&ruta).expect("registro");
        let mut propio = Amuled {
            registro,
            proceso,
            url_api: String::new(),
            clave_api: String::new(),
            puertos: PuertosAmule {
                tcp: 1,
                udp: 1,
                tcp_mas_3: 1,
                ec: 1,
                api: 1,
            },
            carpeta_config: carpeta.clone(),
            escribe: Vec::new(),
            interfaz_atada: None,
            vigilante_interfaz: None,
            ejecutable: carpeta,
            servidores: Vec::new(),
        };
        tokio::time::sleep(Duration::from_millis(300)).await;
        let antes = std::time::Instant::now();
        propio.detener_ya().await;
        let _ = std::fs::remove_file(ruta);
        println!("{:?}", antes.elapsed());
        assert!(
            antes.elapsed() < Duration::from_secs(3),
            "{:?}",
            antes.elapsed()
        );
        let orden = format!("/bin/sleep {marca}");
        let vive = || {
            let vivos = std::process::Command::new("/bin/ps")
                .args(["-axo", "command="])
                .output()
                .expect("ps");
            String::from_utf8_lossy(&vivos.stdout)
                .lines()
                .any(|l| l == orden)
        };
        for _ in 0..50 {
            if !vive() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let _ = std::process::Command::new("/usr/bin/pkill")
            .args(["-f", &orden])
            .status();
        panic!("sigue vivo después de apagarlo");
    }

    #[test]
    fn solo_se_releva_al_amuled_de_esta_carpeta() {
        let orden = orden_de_amuled(
            Path::new("/Datos de la app/amuled"),
            Path::new("/Datos de la app/config"),
        );
        let listado = "  10 /Applications/aMule.app/Contents/MacOS/amuled\n\
                       \u{20} 11 /Datos de la app/amuled -c /Datos de la app/config-otra\n\
                       \u{20} 12 /bin/sh -c x amuled /Datos de la app/amuled -c /Datos de la app/config\n\
                       99813 /Datos de la app/amuled -c /Datos de la app/config\n";
        assert_eq!(pid_en_listado(listado, &orden), Some(99813));
        assert_eq!(pid_en_listado("  10 /otra/cosa\n", &orden), None);
    }

    #[test]
    fn parsea_version_amuled() {
        assert_eq!(
            parsear_version(
                "aMuleD 3.0.0 compiled with wxBase(OSX Cocoa) v3.3.2 and Boost 1.90 (OS: macOS)"
            ),
            Some((3, 0, 0))
        );
        assert_eq!(parsear_version("aMuleD 3.2.0 (OS: macOS)"), Some((3, 2, 0)));
        assert_eq!(parsear_version("sin versión"), None);
    }

    #[test]
    fn de_la_configuracion_del_otro_amule_se_saca_su_carpeta() {
        let conf = "[eMule]\nPort=4662\nIncomingDir=/Users/ana/Documents/aMule Downloads\n";
        let suya = PathBuf::from("/Users/ana/Documents/aMule Downloads");
        assert_eq!(entrada_en_conf(conf), Some(suya));
        assert_eq!(entrada_en_conf("IncomingDir=relativa"), None);
        assert_eq!(entrada_en_conf("Port=1"), None);
    }

    #[test]
    fn genera_amule_conf_y_permisos_0600() {
        let dir = std::env::temp_dir().join(format!("undaload-amuled-conf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let conf = dir.join("amule.conf");
        let puertos = PuertosAmule {
            tcp: 24662,
            udp: 24672,
            tcp_mas_3: 24665,
            ec: 24712,
            api: 24713,
        };
        let md5 = md5_hex(b"prueba");
        assert_eq!(md5, "c893bad68927b457dbed39460e6afd62");

        escribir_amule_conf(
            &conf,
            puertos,
            Path::new("/tmp/in"),
            Path::new("/tmp/tmp"),
            &md5,
        )
        .expect("escribir");
        let texto = std::fs::read_to_string(&conf).unwrap();
        assert!(texto.contains("Port=24662"));
        assert!(texto.contains("UDPPort=24672"));
        assert!(texto.contains("UPnPEnabled=0"));
        assert!(texto.contains("AutoRescanSharedDirs=0"));
        for suya in ["NewVersionCheck=0", "GeoIPEnabled=0", "GeoIPAutoUpdate=0"] {
            assert!(texto.contains(suya), "{suya}");
        }
        assert!(texto.contains("AcceptExternalConnections=1"));
        assert!(texto.contains("ECAddress=127.0.0.1"));
        assert!(texto.contains(&format!("ECPassword={md5}")));
        assert!(texto.contains("Enabled=1"));
        assert!(texto.contains("BindAddress=127.0.0.1"));
        assert!(texto.contains("HttpPort=24713"));

        let modo = std::fs::metadata(&conf).unwrap().permissions().mode() & 0o777;
        assert_eq!(modo, 0o600);

        // Actualización idempotente conserva claves ajenas.
        std::fs::write(&conf, format!("{texto}Nick=Undaload\n")).unwrap();
        escribir_amule_conf(
            &conf,
            puertos,
            Path::new("/tmp/in2"),
            Path::new("/tmp/tmp"),
            &md5,
        )
        .expect("actualizar");
        let texto2 = std::fs::read_to_string(&conf).unwrap();
        assert!(texto2.contains("IncomingDir=/tmp/in2"));
        assert!(!texto2.contains("IncomingDir=/tmp/in\n"));
        assert!(texto2.contains("Nick=Undaload"));
        let de = |c: &str| {
            let c = dir.join(c);
            std::fs::create_dir_all(&c).expect("carpeta");
            c
        };
        assert!(permitir_carpeta(&dir, &de("compartidos")).expect("nueva"));
        assert!(permitir_carpeta(&dir, &de("bajadas")).expect("nueva"));
        assert!(!permitir_carpeta(&dir, &de("bajadas/Otros/eD2k")).expect("dentro"));
        assert!(!permitir_carpeta(&dir, &de("compartidos")).expect("ya estaba"));
        // Que empiece igual no es estar dentro.
        assert!(permitir_carpeta(&dir, &de("bajadas de antes")).expect("otra"));
        assert_eq!(carpetas_permitidas(&dir).len(), 3);
        // La de un disco que no estaba al arrancar consta, y aun así no llega a ella.
        let al_arrancar = [sin_enlaces(&de("bajadas"))];
        assert!(esta_en(&al_arrancar, &de("bajadas/Otros/eD2k")));
        assert!(!esta_en(&al_arrancar, &de("bajadas de antes")));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hereda_los_puertos_del_otro_amule_solo_si_estan_libres() {
        let conf = "[eMule]\nNick=x\nPort=4662\nUDPPort=4672\n[ExternalConnect]\nECPassword=no\n\
                    [WebServer]\nPort=4711\n";
        assert_eq!(puertos_en_conf(conf), Some((4662, 4672)));
        assert_eq!(puertos_en_conf("[WebServer]\nPort=4711\nUDPPort=1"), None);
        assert_eq!(puertos_en_conf("[eMule]\nPort=0\nUDPPort=4672"), None);

        let dir = std::env::temp_dir().join(format!("undaload-heredados-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let propios = PuertosAmule {
            tcp: 30_001,
            udp: 30_002,
            tcp_mas_3: 30_004,
            ec: 30_005,
            api: 30_006,
        };
        assert_eq!(con_heredados(propios, &dir), propios);
        // Un puerto que tiene otro: como si el otro aMule estuviera abierto.
        let ocupado_tcp = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let tcp = ocupado_tcp.local_addr().unwrap().port().min(u16::MAX - 3);
        let ocupado_udp = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
        let udp = ocupado_udp.local_addr().unwrap().port();
        assert!(!heredables(ocupado_tcp.local_addr().unwrap().port(), udp));
        let h = Heredados {
            tcp,
            udp,
            vale: true,
            sitio: Some(Sitio {
                router: "192.168.1.1".parse().unwrap(),
                tarjeta: Some("0:1:2:3:4:5".into()),
                mac: "192.168.1.23".parse().unwrap(),
                propia: None,
                puerto: Some("Wi-Fi".into()),
            }),
        };
        guardar_heredados(&dir, &h).unwrap();
        assert_eq!(leer_heredados(&dir), Some(h.clone()));
        assert_eq!(con_heredados_si(propios, &dir, |_, _| false), propios);
        let con = con_heredados_si(propios, &dir, |t, u| t == tcp && u == udp);
        assert_eq!((con.tcp, con.udp, con.api), (tcp, udp, propios.api));
        assert_eq!(con.tcp_mas_3, tcp + 3);
        drop(ocupado_tcp);
        drop(ocupado_udp);
        guardar_heredados(&dir, &Heredados { vale: false, ..h }).unwrap();
        assert_eq!(con_heredados(propios, &dir), propios);
        assert!(leer_heredados(&dir).is_some_and(|h| !h.vale));
        // Un descarte hecho sin mirar el permiso de macOS se olvida, para volver a probar.
        std::fs::write(
            dir.join(HEREDADOS),
            r#"{"tcp":4662,"udp":4672,"vale":false}"#,
        )
        .unwrap();
        assert!(leer_heredados(&dir).is_none());
        // Los que valían antes de apuntar dónde siguen valiendo.
        std::fs::write(
            dir.join(HEREDADOS),
            r#"{"tcp":4662,"udp":4672,"vale":true,"con_permiso":true}"#,
        )
        .unwrap();
        assert!(leer_heredados(&dir).is_some_and(|h| h.vale && h.sitio.is_none()));
        olvidar_heredados(&dir).unwrap();
        olvidar_heredados(&dir).unwrap();
        assert!(!dir.join(HEREDADOS).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn lo_que_hoy_ocupa_otro_programa_se_cambia_por_hoy() {
        let guardados = elegir_puertos_libres().await.expect("puertos");
        // Qué está libre lo dice la prueba: otras a la vez podrían coger esos puertos.
        let todos = libres_hoy_si(guardados, |_, _| true, |_, _| true).await;
        assert_eq!(todos.expect("libres"), guardados);
        let hoy = libres_hoy_si(guardados, |_, p| p != guardados.api, |_, _| true)
            .await
            .expect("otros");
        assert_ne!(hoy.api, guardados.api);
        assert_eq!(
            (hoy.tcp, hoy.udp, hoy.ec),
            (guardados.tcp, guardados.udp, guardados.ec)
        );
    }

    #[tokio::test]
    async fn que_conteste_otro_en_el_puerto_no_es_que_amule_este_listo() {
        let ajeno = TcpListener::bind(("127.0.0.1", 0)).expect("puerto");
        let puerto = ajeno.local_addr().expect("puerto").port();
        std::thread::spawn(move || {
            use std::io::{Read as _, Write as _};
            for flujo in ajeno.incoming() {
                let Ok(mut flujo) = flujo else { continue };
                let _ = flujo.read(&mut [0_u8; 1024]);
                let cuerpo = r#"{"ec_connected":true}"#;
                let _ = write!(
                    flujo,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{cuerpo}",
                    cuerpo.len()
                );
            }
        });
        let mut nuestro = Command::new("/bin/sleep")
            .arg("30")
            .kill_on_drop(true)
            .spawn()
            .expect("proceso");
        let ruta = std::env::temp_dir().join(format!("undaload-ajeno-{}.log", std::process::id()));
        let (registro, _) = Registro::nuevo(&ruta).expect("registro");
        let error = esperar_listo(&mut nuestro, puerto, &registro)
            .await
            .expect_err("no es el nuestro");
        let _ = std::fs::remove_file(ruta);
        assert_eq!(error.to_string(), PUERTO_AJENO);
    }

    #[test]
    fn distingue_el_amule_de_la_persona_del_de_la_app() {
        let app = "/casa/x/Library/Application Support/Undaload/amule/aMule.app/Contents/MacOS";
        assert!(!otro_amule_en(&format!(
            "{app}/amuled\n{app}/amuleapi\n/bin/zsh\n"
        )));
        assert!(otro_amule_en(
            "/bin/zsh\n/Applications/aMule.app/Contents/MacOS/aMule\n"
        ));
        assert!(otro_amule_en("  /opt/homebrew/bin/amule"));
    }

    #[tokio::test]
    async fn elige_puertos_libres_sin_colisionar_con_fabrica() {
        let dir =
            std::env::temp_dir().join(format!("undaload-amuled-puertos-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p1 = cargar_o_elegir_puertos(&dir).await.expect("elegir");
        assert_eq!(p1.tcp_mas_3, p1.tcp + 3);
        assert!(!PUERTOS_EVITADOS.contains(&p1.tcp));
        assert!(!PUERTOS_EVITADOS.contains(&p1.udp));
        assert!(!PUERTOS_EVITADOS.contains(&p1.ec));
        assert!(!PUERTOS_EVITADOS.contains(&p1.api));
        // Segunda llamada devuelve exactamente los mismos puertos recordados.
        let p2 = cargar_o_elegir_puertos(&dir).await.expect("reutilizar");
        assert_eq!(p1, p2);
        let modo = std::fs::metadata(dir.join("puertos.json"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(modo, 0o600);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn limites_y_interfaz_en_amule_conf_y_ifconfig() {
        use std::os::unix::fs::MetadataExt as _;
        let dir = std::env::temp_dir().join(format!("undaload-amuled-vpn-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let conf = dir.join("amule.conf");

        assert_eq!(bps_a_kib_amule(None), 0);
        assert_eq!(bps_a_kib_amule(NonZeroU32::new(1)), 1);
        assert_eq!(bps_a_kib_amule(NonZeroU32::new(2048)), 2);

        aplicar_limites_conf(&conf, NonZeroU32::new(512 * 1024), NonZeroU32::new(1000))
            .expect("limites");
        let ip: IpAddr = "10.8.0.2".parse().unwrap();
        aplicar_interfaz_conf(&conf, "utun4", ip).expect("interfaz");
        let texto = std::fs::read_to_string(&conf).unwrap();
        assert!(texto.contains("MaxDownload=512"));
        assert!(texto.contains("MaxUpload=1"));
        assert!(texto.contains("Address=10.8.0.2"));
        assert!(texto.contains("NetworkInterface=utun4"));

        // Otra vez lo mismo no lo escribe, pero si alguien lo ha abierto a los demás, lo cierra.
        let escrito = || std::fs::metadata(&conf).unwrap();
        aplicar_limites_conf(&conf, NonZeroU32::new(512 * 1024), NonZeroU32::new(1000)).unwrap();
        let antes = escrito();
        std::fs::set_permissions(&conf, std::fs::Permissions::from_mode(0o644)).unwrap();
        aplicar_limites_conf(&conf, NonZeroU32::new(512 * 1024), NonZeroU32::new(1000)).unwrap();
        assert_eq!(escrito().ino(), antes.ino(), "es el mismo archivo");
        assert_eq!(escrito().permissions().mode() & 0o777, 0o600);

        // Reemplaza por sin límite (0).
        aplicar_limites_conf(&conf, None, None).expect("sin limite");
        let texto2 = std::fs::read_to_string(&conf).unwrap();
        assert!(texto2.contains("MaxDownload=0"));
        assert!(texto2.contains("MaxUpload=0"));

        let muestra = "utun4: flags=8051<UP,POINTOPOINT,RUNNING,MULTICAST> mtu 1500\n\tinet 10.8.0.2 --> 10.8.0.1 netmask 0xffffffff\n";
        assert_eq!(parsear_ip_ifconfig(muestra), Some(ip));
        assert_eq!(
            resolver_ip_interfaz("lo0").ok(),
            Some("127.0.0.1".parse().unwrap())
        );
        assert!(resolver_ip_interfaz("interfaz_inexistente_undaload99").is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn amuled_se_niega_a_arrancar_si_interfaz_vpn_no_existe() {
        let dir =
            std::env::temp_dir().join(format!("undaload-amuled-novpn-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let err = Amuled::instalar_y_arrancar_con_opciones(
            &dir,
            &dir.join("descargas"),
            true,
            OpcionesAmule {
                elegibles: None,
                interfaz: Some("interfaz_inexistente_undaload99".to_string()),
                limite_bajada: None,
                limite_subida: None,
            },
            |_| false,
            |_| {},
        )
        .await
        .expect_err("debe negarse a arrancar sin interfaz");
        assert!(
            err.to_string().contains("interfaz_inexistente_undaload99"),
            "error inesperado: {err}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn de_la_configuracion_del_otro_amule_solo_sale_una_carpeta_entera() {
        let de = entrada_en_conf;
        assert_eq!(
            de("[eMule]\nTempDir=/a\n IncomingDir=/Users/x/Mis cosas \nECPassword=z"),
            Some("/Users/x/Mis cosas".into())
        );
        for no in [
            "",
            "IncomingDir=",
            "IncomingDir=Incoming",
            "#IncomingDir=/a",
            "OtroIncomingDir=/a",
        ] {
            assert_eq!(de(no), None, "{no}");
        }
    }

    /// Se esperaba sin tope: con `amuleapi` colgado, eD2k se quedaba arrancando sin decir nada.
    #[tokio::test]
    async fn si_no_acaba_de_poner_la_clave_se_cierra_y_se_dice() {
        let colgado = |que: &str| {
            let mut orden = Command::new("/bin/sh");
            orden.args(["-c", que]);
            orden
        };
        let plazo = Duration::from_millis(400);
        let desde = std::time::Instant::now();
        let fin = darle_la_clave(colgado("exec /bin/sleep 60"), "clave", plazo).await;
        let motivo = fin.expect_err("se ha dado por bueno").to_string();
        assert!(motivo.contains("no contesta"), "{motivo}");
        assert!(!motivo.contains("clave\n") && desde.elapsed() < Duration::from_secs(10));
        // Uno que ni siquiera lee lo que se le escribe tampoco lo para.
        let larga = "x".repeat(1 << 20);
        let fin = darle_la_clave(colgado("exec /bin/sleep 60"), &larga, plazo).await;
        assert!(fin.is_err());
        // Y el que va bien, y el que dice que no, como siempre.
        let bien = colgado("read clave; [ \"$clave\" = buena ]");
        let largo = Duration::from_secs(20);
        assert!(darle_la_clave(bien, "buena", largo).await.is_ok());
        let mal = colgado("read clave; echo roto >&2; exit 3");
        let motivo = darle_la_clave(mal, "x", largo).await.expect_err("falla");
        assert_eq!(motivo.to_string(), "No se pudo configurar aMule");
    }
}
