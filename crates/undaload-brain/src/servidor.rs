//! El motor en marcha: Splash o `llama-server`, dentro de la caja de arena, atendiendo solo a este Mac
//! y con una clave que cambia cada vez. Se apaga al soltarlo o al cerrarse la app.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tokio::io::AsyncReadExt;
use tokio::process::{Child, Command};

use undaload_sistema::caja::{Caja, Permisos};
use undaload_sistema::diario;
use undaload_sistema::puerto::{Atiende, quien_atiende};
use undaload_sistema::registro::Registro;

use crate::assistant::MachineFacts;
use crate::cofre::Cofre;
use crate::eleccion::{self, Ajuste, Calidad, Motor};
use crate::instalador::{Fallo, Instalacion, MODELO, hexadecimal, interprete, lanzador, sin_red};
use crate::memoria::Falta;

/// Preparar los pesos la primera vez puede llevar varios minutos.
const ESPERA_ARRANQUE: Duration = Duration::from_secs(900);
/// Con menos tokens la velocidad que apunta el motor no dice nada.
const TOKENS_PARA_MEDIR: u32 = 20;

/// Ata la vida del motor a la de la app: si la app desaparece, aunque sea de golpe, el motor termina y
/// devuelve la memoria. Con `UNDALOAD_PUNTO`, al acabar desmonta también su disco cifrado.
/// Si a él lo matan, lo releva otro que hace lo mismo: nadie más sabe que el modelo sigue cargado.
const VIGILANTE: &str = r#"
hijo=
parar=
trap 'parar=1; [ -n "$hijo" ] && kill -TERM "$hijo" 2>/dev/null' TERM INT HUP
acaba() {
  kill -TERM "$hijo" 2>/dev/null
  n=0
  while kill -0 "$hijo" 2>/dev/null && [ $n -lt 150 ]; do
    sleep 0.1
    n=$((n + 1))
  done
  kill -KILL "$hijo" 2>/dev/null
}
suelta() {
  [ -n "$UNDALOAD_PUNTO" ] || return
  /usr/bin/hdiutil detach -quiet "$UNDALOAD_PUNTO" </dev/null || {
    sleep 1
    /usr/bin/hdiutil detach -quiet -force "$UNDALOAD_PUNTO" </dev/null
  }
}
"$@" &
hijo=$!
(
  trap 'kill $! 2>/dev/null; exit' TERM
  # Muerto y sin recoger por la app, `kill -0` diría que sigue ahí.
  while case "$(ps -o stat= -p $$)" in '' | Z*) false ;; esac; do
    sleep 3 &
    wait $!
  done
  acaba
  suelta
) &
relevo=$!
[ -n "$parar" ] && kill -TERM "$hijo" 2>/dev/null
while [ -z "$parar" ] && kill -0 "$UNDALOAD_PID" 2>/dev/null && kill -0 "$hijo" 2>/dev/null; do
  sleep 1 &
  espera=$!
  wait $espera
done
kill $espera 2>/dev/null
acaba
wait "$hijo"
fin=$?
suelta
kill -TERM $relevo 2>/dev/null
wait $relevo
exit $fin
"#;

/// La misma orden, vigilada: se cierra sola si la app desaparece. Solo ve el entorno de la orden.
pub(crate) fn vigilada(orden: &std::process::Command) -> Command {
    let mut vigilante = Command::new("/bin/sh");
    vigilante
        .args(["-c", VIGILANTE, "undaload-motor"])
        .arg(orden.get_program())
        .args(orden.get_args())
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .envs(orden.get_envs().filter_map(|(k, v)| Some((k, v?))))
        .env("UNDALOAD_PID", std::process::id().to_string())
        .current_dir("/")
        .stdin(Stdio::null());
    vigilante
}

/// Un puerto libre de este Mac. Hasta que el motor lo ocupe se lo puede quedar otro: antes de decirle
/// nada a quien conteste, [`atiende_el_nuestro`].
pub(crate) fn puerto_libre() -> std::io::Result<u16> {
    Ok(std::net::TcpListener::bind(("127.0.0.1", 0))?
        .local_addr()?
        .port())
}

/// Con cuántos puertos se prueba.
const PUERTOS: usize = 3;

/// Arranca algo en un puerto libre. `arranca` no da nada si otro programa se lo ha quedado antes: entonces, con otro.
pub(crate) async fn en_un_puerto<T, E, F>(
    arranca: impl Fn(std::io::Result<u16>) -> F,
) -> Result<Option<T>, E>
where
    F: Future<Output = Result<Option<T>, E>>,
{
    for _ in 0..PUERTOS {
        if let Some(suyo) = arranca(puerto_libre()).await? {
            return Ok(Some(suyo));
        }
        diario::anotar("asistente", "otro programa se ha quedado con el puerto");
    }
    Ok(None)
}

/// ¿Se ha cerrado porque su puerto ya era de otro? `texto` es lo que dejó escrito.
pub(crate) fn sin_puerto(puerto: u16, texto: &str) -> bool {
    let texto = texto.to_lowercase();
    ["address already in use", "couldn't bind"]
        .iter()
        .any(|d| texto.contains(d))
        || std::net::TcpListener::bind(("127.0.0.1", puerto)).is_err()
}

/// ¿Está ya el motor en su puerto? `vigilante` es el proceso que lo lanzó. No hay que creer a quien
/// conteste sin mirarlo: se le mandarían la clave y lo que escribe la persona.
///
/// # Errors
/// Si en el puerto hay otro programa.
pub(crate) async fn atiende_el_nuestro(
    puerto: u16,
    vigilante: &Child,
) -> Result<bool, &'static str> {
    let Some(pid) = vigilante.id() else {
        return Ok(false);
    };
    match tokio::task::spawn_blocking(move || quien_atiende(puerto, pid)).await {
        Ok(Atiende::Suyo) => Ok(true),
        Ok(Atiende::Nadie) => Ok(false),
        Ok(Atiende::Otro) | Err(_) => Err(PUERTO_AJENO),
    }
}

/// Otro programa contesta en el puerto que era para el motor.
pub(crate) const PUERTO_AJENO: &str =
    "otro programa de este Mac se ha puesto en su lugar; vuelve a intentarlo";

/// Una clave nueva. Impide que otra app o una página web usen el modelo; va por el entorno porque los
/// argumentos de un proceso los puede leer cualquiera.
pub(crate) async fn clave_nueva() -> std::io::Result<String> {
    let mut azar = [0_u8; 24];
    let mut fuente = tokio::fs::File::open("/dev/urandom").await?;
    fuente.read_exact(&mut azar).await?;
    Ok(hexadecimal(&azar))
}

/// `llama-server` encerrado: lee sus bibliotecas y los pesos, y atiende en su puerto.
pub(crate) fn caja_llama(
    motor: &Path,
    pesos: &[&Path],
    puerto: u16,
) -> std::io::Result<std::process::Command> {
    let lee: Vec<&Path> = pesos.iter().copied().chain([motor]).collect();
    Caja {
        programa: &motor.join("llama-server"),
        lee: None,
        escribe: None,
        puerto: None,
    }
    .orden_con(&Permisos {
        lee: &lee,
        atiende: Some(puerto),
        entorno: &[("DYLD_LIBRARY_PATH", motor)],
        ..Permisos::default()
    })
}

/// Qué puede dejar Splash en el disco de lo que lee.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnDisco {
    /// Lo que no le quepa en la memoria, cifrado y solo mientras está en marcha.
    DePaso,
    /// Nada: la persona está en privado.
    Nada,
}

/// Las carpetas de trabajo de Splash. Lleva las suyas para no ver ni tocar las de la persona.
struct Trabajo {
    casa: PathBuf,
    datos: PathBuf,
    temporal: PathBuf,
}

impl Trabajo {
    /// Lo que aparta va a la carpeta temporal: con cofre, es la suya. Sin él no aparta nada.
    fn en(propia: &Path, cofre: Option<&Cofre>) -> std::io::Result<Self> {
        let trabajo = Self {
            casa: propia.join("casa"),
            datos: propia.join("splash"),
            temporal: match cofre {
                Some(cofre) => cofre.punto.join("temporal"),
                None => propia.join("temporal"),
            },
        };
        for carpeta in [&trabajo.casa, &trabajo.datos, &trabajo.temporal] {
            std::fs::create_dir_all(carpeta)?;
        }
        Ok(trabajo)
    }
}

/// Splash encerrado: su Python, que arranca el motor de verdad, y nada más.
fn caja_splash(
    i: &Instalacion,
    pesos: &[&Path],
    trabajo: &Trabajo,
    puerto: u16,
) -> std::io::Result<std::process::Command> {
    let python = interprete(&i.motor);
    let motor = i.motor.join("engine/splash");
    let lee: Vec<&Path> = pesos
        .iter()
        .copied()
        .chain([i.motor.as_path()])
        .chain(i.borrador.as_deref())
        .collect();
    Caja {
        programa: &python,
        lee: None,
        escribe: None,
        puerto: None,
    }
    .orden_con(&Permisos {
        lee: &lee,
        escribe: &[&trabajo.casa, &trabajo.datos, &trabajo.temporal],
        lanza: &[&python, &motor],
        atiende: Some(puerto),
        ..Permisos::default()
    })
}

/// Los archivos de los pesos y su carpeta. En la caché de Hugging Face son enlaces a otro sitio.
fn archivos(pesos: &Path) -> Vec<PathBuf> {
    let mut todos: Vec<PathBuf> = pesos.parent().map(Path::to_path_buf).into_iter().collect();
    todos.push(pesos.to_path_buf());
    let segundo = pesos
        .to_string_lossy()
        .replace("-00001-of-00002", "-00002-of-00002");
    todos.push(PathBuf::from(segundo));
    todos.dedup();
    todos
}

/// Los argumentos de Splash: los de la calibración, con el tope y el contexto de este Mac.
///
/// Sin `cofre` no escribe nada en el disco: en claro no puede ir.
fn argumentos_splash(
    i: &Instalacion,
    memoria: u32,
    puerto: u16,
    cofre: Option<&Cofre>,
) -> Vec<String> {
    let mut a = vec![
        "-sB".to_owned(),
        lanzador(&i.motor).display().to_string(),
        "serve".to_owned(),
    ];
    let mut con = |nombre: &str, valor: String| a.extend([nombre.to_owned(), valor]);
    con("--model", format!("local/{MODELO}"));
    con("--model-dir", i.pesos.display().to_string());
    if let Some(borrador) = &i.borrador {
        con("--draft-model", borrador.display().to_string());
    }
    con("--served-model-name", MODELO.to_owned());
    con("--host", "127.0.0.1".to_owned());
    con("--port", puerto.to_string());
    let contexto = match cofre {
        Some(_) => i.ajuste.contexto,
        None => eleccion::sin_disco(&i.ajuste, memoria),
    };
    con("--max-context", contexto.to_string());
    con("--max-memory", format!("{memoria}M"));
    for (nombre, valor) in [
        ("--max-concurrent-requests", "1"),
        ("--ple-memory", "128M"),
        ("--weights", "original"),
        ("--kv-format", "bf16"),
        // Desde la 1.9.2 redondea más al leer en algunas calidades: así contesta como cuando se midió.
        ("--activations", "bf16"),
        ("--cached-states", "exact"),
        ("--idle-release", "10m"),
        // Leer entera una conversación de 256K lleva diez minutos en un M3.
        ("--request-timeout", "30m"),
    ] {
        con(nombre, valor.to_owned());
    }
    a.extend([
        "--max-cache-disk".to_owned(),
        cofre.map_or("0".to_owned(), |c| format!("{}G", c.cupo)),
    ]);
    a.extend(
        [
            "--announce-served-name",
            "--offline",
            "--language-only",
            "--no-webui",
        ]
        .map(str::to_owned),
    );
    a
}

/// Los argumentos de `llama-server`: los de la calibración, con menos puntos de control.
fn argumentos_llama(i: &Instalacion, a_trozos: Option<u32>, puerto: u16) -> Vec<String> {
    let (pesos, puerto) = (i.pesos.display().to_string(), puerto.to_string());
    let contexto = i.ajuste.contexto.to_string();
    // El pequeño no trae con qué adelantar palabras, y con tandas mayores lee antes las órdenes de Undine.
    let (tanda, adelanta): ([&str; 4], &[&str]) = if i.ajuste.calidad == Calidad::PEQUENA {
        (["-b", "512", "-ub", "512"], &[])
    } else {
        (
            ["-b", "256", "-ub", "128"],
            &["--spec-type", "draft-mtp", "--spec-draft-n-max", "1"],
        )
    };
    let comunes = [
        "-m",
        &pesos,
        "--alias",
        MODELO,
        "--host",
        "127.0.0.1",
        "--port",
        &puerto,
        "-c",
        &contexto,
        "--jinja",
        "-ngl",
        "99",
        "-fa",
        "on",
        "-np",
        "1",
        "-ctk",
        "q8_0",
        "-ctv",
        "q8_0",
        "--load-mode",
        "mmap",
        "--lazy-mode",
        "on",
        "--cache-ram",
        "0",
        "--ctx-checkpoints",
        "4",
        "--sleep-idle-seconds",
        "600",
        "--no-webui",
    ];
    // Los expertos que no caben se quedan en el disco. Con tandas grandes lee del disco menos veces.
    let cache = a_trozos.unwrap_or_default().to_string();
    let (tanda, expertos): ([&str; 4], &[&str]) = if a_trozos.is_some() {
        (
            ["-b", "4096", "-ub", "4096"],
            &[
                "--cpu-moe",
                "--no-repack",
                "--moe-cache-cpu-share",
                "0",
                "--moe-cache-mib",
                &cache,
            ],
        )
    } else {
        (tanda, &[])
    };
    let todos = comunes.iter().chain(&tanda).chain(adelanta).chain(expertos);
    todos.map(|a| (*a).to_owned()).collect()
}

/// El motor en marcha.
#[derive(Debug)]
pub struct Servidor {
    proceso: Child,
    puerto: u16,
    base: String,
    clave: String,
    ajuste: Ajuste,
    en_disco: EnDisco,
    registro: Registro,
}

impl Servidor {
    /// Arranca el motor en un puerto libre de este equipo y espera a que esté listo.
    ///
    /// # Errors
    /// Si falta algo en el disco o el motor se cierra antes de terminar de cargar.
    pub async fn arrancar(
        instalacion: &Instalacion,
        equipo: &MachineFacts,
        propia: &Path,
        en_disco: EnDisco,
    ) -> Result<Self, Fallo> {
        let suyo = en_un_puerto(async |puerto| {
            match Self::en(instalacion, equipo, propia, en_disco, puerto?).await {
                Err(Fallo::Puerto) => Ok(None),
                fin => fin.map(Some),
            }
        });
        suyo.await?.ok_or(Fallo::Puerto)
    }

    async fn en(
        instalacion: &Instalacion,
        equipo: &MachineFacts,
        propia: &Path,
        en_disco: EnDisco,
        puerto: u16,
    ) -> Result<Self, Fallo> {
        tokio::fs::create_dir_all(propia).await?;
        let clave = clave_nueva().await?;
        let ajuste = instalacion.ajuste;
        let pesos = archivos(&instalacion.pesos);
        let pesos: Vec<&Path> = pesos
            .iter()
            .map(PathBuf::as_path)
            .filter(|p| p.exists())
            .collect();
        let mut proceso = match ajuste.motor {
            Motor::Splash => {
                let cofre = match en_disco {
                    EnDisco::Nada => None,
                    EnDisco::DePaso => Cofre::nuevo(propia, ajuste.contexto)
                        .await
                        .inspect_err(|e| diario::anotar("asistente", e))
                        .ok(),
                };
                let cofre = cofre.as_ref();
                let trabajo = Trabajo::en(propia, cofre)?;
                let memoria = eleccion::estimar(equipo, &ajuste).memoria;
                let mut orden = caja_splash(instalacion, &pesos, &trabajo, puerto)?;
                orden.args(argumentos_splash(instalacion, memoria, puerto, cofre));
                let mut proceso = vigilada(&orden);
                proceso
                    .env("HOME", &trabajo.casa)
                    .env("TMPDIR", &trabajo.temporal)
                    .env("SPLASH_DATA_DIR", &trabajo.datos)
                    .env("SPLASH_API_KEY", &clave)
                    .env("HF_HUB_OFFLINE", "1");
                if let Some(cofre) = cofre {
                    proceso.env("UNDALOAD_PUNTO", &cofre.punto);
                }
                proceso
            }
            Motor::Llama => {
                let mut orden = caja_llama(&instalacion.motor, &pesos, puerto)?;
                let a_trozos = eleccion::a_trozos(equipo, &ajuste);
                orden.args(argumentos_llama(instalacion, a_trozos, puerto));
                let mut proceso = vigilada(&orden);
                if a_trozos.is_some() {
                    // Sin pasar por la caché de macOS, que ya va justa.
                    proceso.env("LLAMA_MOE_CACHE_DIRECT_IO", "1");
                }
                proceso.env("LLAMA_API_KEY", &clave);
                proceso
            }
        };
        let (registro, salida) = Registro::nuevo(&propia.join("motor.log"))?;
        proceso.stdout(salida.try_clone()?).stderr(salida);
        // Desde ya con dueño: si se cancela la espera o falla, al soltarlo se apaga.
        let mut propio = Self {
            proceso: proceso.spawn()?,
            puerto,
            base: format!("http://127.0.0.1:{puerto}"),
            clave,
            ajuste,
            en_disco,
            registro,
        };
        propio.esperar().await?;
        Ok(propio)
    }

    async fn esperar(&mut self) -> Result<(), Fallo> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(2))
            .build()
            .map_err(sin_red)?;
        let listo = match self.ajuste.motor {
            Motor::Splash => format!("{}/ready", self.base),
            Motor::Llama => format!("{}/health", self.base),
        };
        let limite = tokio::time::Instant::now() + ESPERA_ARRANQUE;
        loop {
            if let Some(estado) = self.proceso.try_wait()? {
                let texto = self.registro.ultimo();
                // Lo último que escribió el motor está en inglés: al diario.
                diario::anotar("asistente", ultima_linea(&texto).unwrap_or_default());
                diario::anotar("asistente", estado);
                if Falta::leer(&texto).is_some() {
                    return Err(Fallo::SinMemoria);
                }
                if sin_puerto(self.puerto, &texto) {
                    return Err(Fallo::Puerto);
                }
                return Err(Fallo::Motor(
                    "se cerró antes de terminar de cargar".to_owned(),
                ));
            }
            let suyo = atiende_el_nuestro(self.puerto, &self.proceso)
                .await
                .map_err(|_| Fallo::Puerto)?;
            if suyo
                && http
                    .get(&listo)
                    .send()
                    .await
                    .is_ok_and(|r| r.status().is_success())
            {
                return Ok(());
            }
            if tokio::time::Instant::now() > limite {
                return Err(Fallo::Motor("tardó demasiado en cargar".to_owned()));
            }
            tokio::time::sleep(Duration::from_millis(400)).await;
        }
    }

    /// Dirección, sin `/v1`.
    pub fn base(&self) -> &str {
        &self.base
    }

    /// Clave de acceso de esta sesión.
    pub fn clave(&self) -> &str {
        &self.clave
    }

    /// Con qué se está sirviendo.
    pub fn ajuste(&self) -> Ajuste {
        self.ajuste
    }

    /// Si puede dejar algo de lo que lee en el disco. `llama-server` no lo hace nunca.
    pub fn en_disco(&self) -> EnDisco {
        match self.ajuste.motor {
            Motor::Splash => self.en_disco,
            Motor::Llama => EnDisco::Nada,
        }
    }

    /// Lo que puede tardar en decidir algo sin que haya que darlo por perdido. Incluye volver a poner los
    /// pesos en la memoria tras un rato parado, que `llama-server` hace al recibir la pregunta.
    pub fn limite(&self) -> Duration {
        match self.ajuste.motor {
            Motor::Splash => Duration::from_secs(30),
            Motor::Llama => Duration::from_secs(120),
        }
    }

    /// ¿Sigue en marcha?
    pub fn vivo(&mut self) -> bool {
        matches!(self.proceso.try_wait(), Ok(None))
    }

    /// Tokens por segundo de la última respuesta larga, según el propio motor.
    pub fn velocidad(&self) -> Option<f64> {
        velocidad_en(&self.registro.ultimo())
    }
}

impl Drop for Servidor {
    fn drop(&mut self) {
        que_acabe(&self.proceso);
    }
}

/// TERM y no KILL: Splash tiene que cerrar su proceso de Metal.
pub(crate) fn que_acabe(proceso: &Child) {
    if let Some(pid) = proceso.id() {
        let _ = std::process::Command::new("/bin/kill")
            .args(["-TERM", &pid.to_string()])
            .status();
    }
}

/// La velocidad de la última respuesta larga que apuntó el motor.
///
/// Splash: «Done · request 1 · … · output 128 · TTFT 0.2s · 93.4 tok/s · …».
/// `llama-server`: «eval time = 1704.98 ms / 128 tokens (13.43 ms per token, 74.49 tokens per second)».
fn velocidad_en(registro: &str) -> Option<f64> {
    let antes = |linea: &str, marca: &str| -> Option<f64> {
        let (previo, _) = linea.split_once(marca)?;
        previo.split_whitespace().next_back()?.parse().ok()
    };
    registro.lines().rev().find_map(|linea| {
        let (tokens, velocidad) = if linea.contains("Done · request") {
            let (_, resto) = linea.split_once("· output ")?;
            let tokens = resto.split_whitespace().next()?.replace(',', "");
            (tokens.parse().ok()?, antes(linea, " tok/s")?)
        } else if linea.contains(" eval time =") && !linea.contains("prompt eval") {
            (
                antes(linea, " tokens (")?,
                antes(linea, " tokens per second")?,
            )
        } else {
            return None;
        };
        (tokens >= f64::from(TOKENS_PARA_MEDIR)).then_some(velocidad)
    })
}

pub(crate) fn ultima_linea(texto: &str) -> Option<String> {
    let linea = texto.lines().rev().find(|l| !l.trim().is_empty())?;
    Some(linea.trim().chars().take(240).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// llama.cpp trae `ggml-rpc-server`, que deja leer y escribir en la memoria a quien le hable y no tiene arreglo. No se
    /// arranca, el nuestro no se conecta a ninguno, y encerrado tampoco podría hacer ninguna de las dos cosas.
    #[test]
    fn llama_ni_abre_ni_usa_el_servicio_remoto() {
        let motor = std::env::temp_dir().join(format!("undaload-llama-{}", std::process::id()));
        std::fs::create_dir_all(&motor).expect("carpeta");
        std::fs::write(motor.join("llama-server"), "").expect("programa");
        let instalacion = Instalacion {
            ajuste: Ajuste {
                motor: Motor::Llama,
                calidad: crate::eleccion::Calidad::todas().next().expect("alguna"),
                contexto: 8_192,
                recorte: 0,
            },
            motor: motor.clone(),
            pesos: motor.join("pesos.gguf"),
            borrador: None,
        };
        let mut orden = caja_llama(&motor, &[], 4_321).expect("caja");
        orden.args(argumentos_llama(&instalacion, Some(4_096), 4_321));
        let dicho: Vec<_> = orden.get_args().map(|a| a.to_string_lossy()).collect();
        assert!(!dicho.iter().any(|a| a.contains("rpc")), "{dicho:?}");
        let reglas = dicho.iter().find(|a| a.contains("(version 1)"));
        let reglas = reglas.expect("reglas");
        assert!(reglas.contains("(deny network*)") && reglas.contains("(deny process-exec*)"));
        assert!(!reglas.contains("network-outbound") && !reglas.contains("(allow network*)"));
        assert!(!reglas.contains("(allow process-fork)") && !reglas.contains("LANZA"));
        let _ = std::fs::remove_dir_all(&motor);
    }

    #[test]
    fn sin_cofre_splash_no_escribe_en_el_disco() {
        let i = Instalacion {
            ajuste: Ajuste {
                motor: Motor::Splash,
                calidad: crate::eleccion::Calidad::todas().next().expect("alguna"),
                contexto: 32_768,
                recorte: 0,
            },
            motor: "/motor".into(),
            pesos: "/pesos.gguf".into(),
            borrador: None,
        };
        let cofre = Cofre {
            punto: "/aparte".into(),
            cupo: 3,
        };
        for (cofre, tope) in [(None, "0"), (Some(&cofre), "3G")] {
            let a = argumentos_splash(&i, 2048, 1, cofre);
            let donde = a.iter().position(|x| x == "--max-cache-disk");
            assert_eq!(a[donde.expect("va") + 1], tope);
            // Con eso guardaría las palabras, y seguirían ahí con el motor apagado.
            assert!(!a.iter().any(|x| x == "--persistent-cache"));
        }
    }

    fn ruta_de_ensayo(que: &str) -> PathBuf {
        std::env::temp_dir().join(format!("undaload-motor-{que}-{}", std::process::id()))
    }

    /// Un registro que se recorta enseguida, con algo ya escrito.
    fn de_ensayo(que: &str, dicho: &str) -> (Registro, std::fs::File) {
        use std::io::Write as _;
        let cada = Duration::from_millis(5);
        let (registro, mut salida) =
            Registro::con(&ruta_de_ensayo(que), 64 * 1024, cada).expect("registro");
        salida.write_all(dicho.as_bytes()).expect("escribe");
        (registro, salida)
    }

    /// Lo que se apunta entre un recorte y otro se sigue leyendo.
    #[test]
    fn la_velocidad_se_lee_tambien_despues_de_recortar() {
        use std::io::Write as _;
        let (registro, mut salida) = de_ensayo("velocidad", "");
        let ruta = ruta_de_ensayo("velocidad");
        let mide = || std::fs::metadata(&ruta).expect("está").len();
        for va in [93.4, 41.2] {
            let ruido = "WARN algo que se repite\n".repeat(4_000);
            salida.write_all(ruido.as_bytes()).expect("escribe");
            let hecho = format!("Done · request 1 · output 128 · TTFT 0.2s · {va} tok/s · 2.4\n");
            salida.write_all(hecho.as_bytes()).expect("escribe");
            let limite = std::time::Instant::now() + Duration::from_secs(10);
            while mide() > 64 * 1024 && std::time::Instant::now() < limite {
                std::thread::sleep(Duration::from_millis(5));
            }
            // Por si está a mitad.
            std::thread::sleep(Duration::from_millis(100));
            assert!(mide() <= 64 * 1024, "ocupa {}", mide());
            // Escrita a mitad de un recorte se pierde, como cualquier otra: entonces vale la siguiente.
            salida.write_all(hecho.as_bytes()).expect("escribe");
            assert_eq!(velocidad_en(&registro.ultimo()), Some(va));
        }
        std::fs::remove_file(ruta).expect("limpio");
    }

    #[test]
    fn la_velocidad_sale_de_lo_que_apunta_el_motor() {
        let splash = "10:31:03 Done · request 1 · input 42 · cached 0 · output 128 · TTFT 0.2s · \
                      93.4 tok/s · 2.4 tok/cycle\n\
                      10:31:06 Done · request 2 · input 7,950 · cached 0 · output 10 · TTFT 3.5s · \
                      91.9 tok/s · 3.0 tok/cycle\n";
        assert_eq!(velocidad_en(splash), Some(93.4), "la corta no cuenta");
        let llama = "I slot print_timing: id  0 | task 0 | prompt eval time =     416.78 ms /    42 \
                     tokens (    9.92 ms per token,   100.77 tokens per second)\n\
                     I slot print_timing: id  0 | task 0 |        eval time =    1704.98 ms /   128 \
                     tokens (   13.43 ms per token,    74.49 tokens per second)\n";
        assert_eq!(velocidad_en(llama), Some(74.49));
        assert_eq!(velocidad_en("nada"), None);
    }

    #[tokio::test]
    async fn se_reconoce_al_motor_bajo_su_vigilante_y_en_su_caja() {
        // Las otras pruebas también piden puertos: si una se queda con este, con otro.
        let proceso = en_un_puerto(async |puerto| {
            let puerto = puerto.expect("puerto");
            let mut orden = Caja {
                programa: Path::new("/usr/bin/nc"),
                lee: None,
                escribe: None,
                puerto: None,
            }
            .orden_con(&Permisos {
                atiende: Some(puerto),
                ..Permisos::default()
            })
            .expect("caja");
            orden.args(["-l", "-k", "127.0.0.1", &puerto.to_string()]);
            let proceso = vigilada(&orden).spawn().expect("arranca");
            let limite = tokio::time::Instant::now() + Duration::from_secs(20);
            loop {
                match atiende_el_nuestro(puerto, &proceso).await {
                    Ok(true) => return Ok::<_, std::io::Error>(Some(proceso)),
                    Ok(false) => {}
                    Err(_) => return Ok(None),
                }
                assert!(tokio::time::Instant::now() < limite, "no atiende");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        });
        let mut proceso = proceso.await.expect("puertos").expect("se le reconoce");
        let pid = proceso.id().expect("vivo").to_string();
        std::process::Command::new("/bin/kill")
            .args(["-TERM", &pid])
            .status()
            .expect("kill");
        proceso.wait().await.expect("acaba");
    }

    /// Contesta que está listo en un puerto que no es del motor.
    #[tokio::test]
    async fn no_se_le_cree_a_quien_no_es_el_motor() {
        use tokio::io::AsyncWriteExt as _;
        let escucha = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("puerto");
        let puerto = escucha.local_addr().expect("puerto").port();
        tokio::spawn(async move {
            while let Ok((mut c, _)) = escucha.accept().await {
                let _ = c
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
                    )
                    .await;
            }
        });
        let mut orden = std::process::Command::new("/bin/sleep");
        orden.arg("30");
        let mut servidor = Servidor {
            proceso: vigilada(&orden).spawn().expect("arranca"),
            puerto,
            base: format!("http://127.0.0.1:{puerto}"),
            clave: "secreta".into(),
            ajuste: Ajuste {
                motor: Motor::Llama,
                calidad: crate::eleccion::Calidad::todas().next().expect("alguna"),
                contexto: 4096,
                recorte: 0,
            },
            en_disco: EnDisco::DePaso,
            registro: de_ensayo("al-otro", "").0,
        };
        let fallo = servidor.esperar().await.expect_err("se ha creído al otro");
        let _ = std::fs::remove_file(ruta_de_ensayo("al-otro"));
        assert!(matches!(fallo, Fallo::Puerto), "{fallo:?}");
        assert!(fallo.mensaje().contains("otro programa"));
    }

    /// Entre elegirlo y ocuparlo se lo puede quedar otro: se prueba con más, y no siempre.
    #[tokio::test]
    async fn si_otro_se_queda_el_puerto_se_prueba_con_otro() {
        for (robados, sale) in [(0, true), (2, true), (PUERTOS, false)] {
            let vistos = std::sync::Mutex::new(Vec::new());
            let fin = en_un_puerto(async |puerto| {
                let puerto = puerto?;
                let mut vistos = vistos.lock().expect("vistos");
                vistos.push(puerto);
                Ok::<_, std::io::Error>((vistos.len() > robados).then_some(puerto))
            });
            let fin = fin.await.expect("hay puertos");
            assert_eq!(fin.is_some(), sale, "{robados}");
            let vistos = vistos.into_inner().expect("vistos");
            assert_eq!(vistos.len(), (robados + 1).min(PUERTOS));
        }
    }

    /// El motor de verdad se cierra solo si no puede ocuparlo: no es que el modelo esté mal ni que no quepa.
    #[tokio::test]
    async fn cerrarse_por_el_puerto_no_es_un_fallo_del_modelo() {
        let ocupado = std::net::TcpListener::bind("127.0.0.1:0").expect("puerto");
        let puerto = ocupado.local_addr().expect("puerto").port();
        assert!(sin_puerto(puerto, ""));
        drop(ocupado);
        // Las pruebas de al lado lanzan programas, y cada uno lo tiene abierto un instante antes de empezar.
        let queda_libre = (0..100).any(|_| {
            std::thread::sleep(Duration::from_millis(20));
            !sin_puerto(puerto, "model has a missing tensor")
        });
        assert!(queda_libre);
        for dicho in [
            "[Errno 48] error while attempting to bind on address ('127.0.0.1', 1): Address already in use",
            "start: couldn't bind HTTP server socket, hostname: 127.0.0.1, port: 1",
        ] {
            assert!(sin_puerto(puerto, dicho), "{dicho}");
        }
    }

    /// Lo que dice Splash al no caber es de memoria, y no «se cerró».
    #[tokio::test]
    async fn si_el_motor_dice_que_no_le_cabe_se_sabe() {
        for (dicho, es) in [
            (
                "not enough free memory to start (2.1 GiB): close other applications",
                true,
            ),
            ("model has a missing tensor", false),
        ] {
            let como = format!("no-cabe-{es}");
            let mut servidor = Servidor {
                proceso: vigilada(&std::process::Command::new("/usr/bin/false"))
                    .spawn()
                    .expect("arranca"),
                puerto: puerto_libre().expect("puerto"),
                base: "http://127.0.0.1:1".into(),
                clave: "x".into(),
                ajuste: Ajuste {
                    motor: Motor::Splash,
                    calidad: crate::eleccion::Calidad::todas().next().expect("alguna"),
                    contexto: 4096,
                    recorte: 0,
                },
                en_disco: EnDisco::DePaso,
                registro: de_ensayo(&como, dicho).0,
            };
            let fallo = servidor.esperar().await.expect_err("se ha cerrado");
            let _ = std::fs::remove_file(ruta_de_ensayo(&como));
            assert_eq!(matches!(fallo, Fallo::SinMemoria), es, "{dicho}: {fallo:?}");
        }
    }

    /// El disco se suelta cuando acaba el motor, también si la app se cae y no puede hacerlo ella.
    #[tokio::test]
    async fn al_acabar_el_motor_se_desmonta_su_disco() {
        let raiz = std::env::temp_dir().join(format!("undaload-punto-{}", std::process::id()));
        std::fs::create_dir_all(&raiz).expect("carpeta");
        let cofre = Cofre::nuevo(&raiz, 32_768).await.expect("se monta");
        std::fs::write(cofre.punto.join("x"), "x").expect("escribe");
        let mut orden = std::process::Command::new("/bin/sleep");
        orden.arg("0.3");
        let mut proceso = vigilada(&orden)
            .env("UNDALOAD_PUNTO", &cofre.punto)
            .spawn()
            .expect("arranca");
        assert!(proceso.wait().await.expect("acaba").success());
        let queda = cofre.punto.join("x").exists();
        crate::cofre::desmontar_ya(&raiz, Duration::from_secs(30));
        let _ = std::fs::remove_dir_all(&raiz);
        assert!(!queda, "sigue montado");
    }

    /// El motor no se queda cargado si desaparece la app, ni si matan solo a quien lo vigila.
    #[tokio::test]
    async fn el_motor_se_cierra_aunque_maten_a_la_app_o_al_vigilante() {
        let vive = |que: &str| {
            let hay = std::process::Command::new("/usr/bin/pgrep")
                .args(["-f", &format!("^/bin/sleep {que}")])
                .output()
                .expect("pgrep");
            !hay.stdout.is_empty()
        };
        for (dura, matan_la_app) in [("61.4151", true), ("61.4152", false)] {
            let mut app = Command::new("/bin/sleep")
                .arg("300")
                .kill_on_drop(true)
                .spawn()
                .expect("app");
            let mut orden = std::process::Command::new("/bin/sleep");
            orden.arg(dura);
            let mut vigilante = vigilada(&orden)
                .env("UNDALOAD_PID", app.id().expect("viva").to_string())
                .spawn()
                .expect("arranca");
            let limite = tokio::time::Instant::now() + Duration::from_secs(20);
            while !vive(dura) {
                assert!(tokio::time::Instant::now() < limite, "no arranca");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            if matan_la_app {
                app.kill().await.expect("kill");
            } else {
                vigilante.kill().await.expect("kill");
            }
            while vive(dura) {
                assert!(
                    tokio::time::Instant::now() < limite,
                    "sigue, con la app muerta: {matan_la_app}"
                );
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    }

    #[tokio::test]
    async fn el_vigilante_apaga_lo_que_vigila() {
        let mut orden = std::process::Command::new("/bin/sleep");
        orden.arg("31.4159");
        let mut proceso = vigilada(&orden).spawn().expect("arranca");
        tokio::time::sleep(Duration::from_millis(300)).await;
        let pid = proceso.id().expect("vivo").to_string();
        std::process::Command::new("/bin/kill")
            .args(["-TERM", &pid])
            .status()
            .expect("kill");
        tokio::time::timeout(Duration::from_secs(5), proceso.wait())
            .await
            .expect("termina")
            .expect("estado");
        let queda = std::process::Command::new("/usr/bin/pgrep")
            .args(["-f", "sleep 31.4159"])
            .status()
            .expect("pgrep");
        assert!(!queda.success());
    }

    /// Splash de verdad, encerrado y sin cargar el modelo: con 2 GB de tope lee la cabecera, hace sus
    /// cuentas y se niega. Hasta ahí ya ha usado su Python, su motor, la GPU, los pesos y sus carpetas.
    #[tokio::test]
    #[ignore = "usa Splash y los pesos de este Mac"]
    async fn en_vivo_splash_funciona_encerrado() {
        use crate::instalador::{Eleccion, Lugares};
        let base =
            std::env::temp_dir().join(format!("undaload-caja-splash-{}", std::process::id()));
        let mut lugares = Lugares::del_usuario(&base);
        // Con `UNDALOAD_MOTOR`, el Splash de esa carpeta y no el de este Mac.
        if let Some(motor) = std::env::var_os("UNDALOAD_MOTOR") {
            lugares.splash = vec![motor.into()];
        }
        let equipo = MachineFacts::probe();
        let lista = lugares
            .instalada(&equipo, Eleccion::default())
            .expect("Splash y pesos en disco");
        assert_eq!(lista.ajuste.motor, Motor::Splash);
        println!("{}", lista.motor.display());
        let trabajo = Trabajo::en(&lugares.propia, None).unwrap();
        let puerto = puerto_libre().unwrap();
        let pesos = archivos(&lista.pesos);
        let pesos: Vec<&Path> = pesos
            .iter()
            .map(PathBuf::as_path)
            .filter(|p| p.exists())
            .collect();
        let mut orden = caja_splash(&lista, &pesos, &trabajo, puerto).unwrap();
        orden.args(argumentos_splash(&lista, 2048, puerto, None));
        let salida = vigilada(&orden)
            .env("HOME", &trabajo.casa)
            .env("TMPDIR", &trabajo.temporal)
            .env("SPLASH_DATA_DIR", &trabajo.datos)
            .env("SPLASH_API_KEY", "prueba")
            .env("HF_HUB_OFFLINE", "1")
            .output()
            .await
            .unwrap();
        let dicho = String::from_utf8_lossy(&salida.stdout).into_owned()
            + &String::from_utf8_lossy(&salida.stderr);
        println!("{dicho}");
        let _ = std::fs::remove_dir_all(&base);
        assert!(!dicho.to_lowercase().contains("not permitted"), "{dicho}");
        assert!(!dicho.contains("Weights loaded"), "no se carga nada");
        assert!(dicho.to_lowercase().contains("memory"), "{dicho}");
    }

    /// Con el modelo de verdad: aparta en su disco cifrado, y al morir de golpe no queda ni el disco ni nada con nombre.
    #[tokio::test]
    #[ignore = "carga el modelo"]
    async fn en_vivo_lo_que_aparta_va_cifrado_y_se_va_con_el() {
        use crate::agente::bucle::SISTEMA;
        use crate::agente::cerebro::{Cerebro as _, Con, Dicho, Modelo};
        use crate::instalador::{Eleccion, Lugares};
        let base = std::env::temp_dir().join(format!("undaload-aparta-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("carpeta");
        let base = base.canonicalize().expect("base");
        let mut lugares = Lugares::del_usuario(&base);
        if let Some(motor) = std::env::var_os("UNDALOAD_MOTOR") {
            lugares.splash = vec![motor.into()];
        }
        let equipo = MachineFacts::probe();
        let entera = lugares
            .instalada(&equipo, Eleccion::default())
            .expect("Splash y pesos en disco");
        // Con lo que ocupa cuando sustituye a un gestor: entera no deja sitio para nada más en un Mac de 24 GB.
        let ajuste = eleccion::con_tope(&equipo, &entera.ajuste, 10.0 * 1024.0).expect("cabe");
        let lista = lugares.con_ajuste(ajuste).expect("instalada");
        let punto = lugares.propia.join("aparte");
        // Entera pide unos 12 GB libres. Con `UNDALOAD_VUELTA` va en dos veces: «disco» o «privado».
        let vuelta = std::env::var("UNDALOAD_VUELTA").unwrap_or_default();
        let toca = |cual: &str| vuelta.is_empty() || vuelta == cual;
        let vueltas = [(EnDisco::DePaso, "disco"), (EnDisco::Nada, "privado")];
        for (en_disco, _) in vueltas.into_iter().filter(|(_, cual)| toca(cual)) {
            let inicio = std::time::Instant::now();
            let mut suyo = Servidor::arrancar(&lista, &equipo, &lugares.propia, en_disco)
                .await
                .expect("arranca");
            println!("{en_disco:?}: carga {:.1?}", inicio.elapsed());
            let modelo = Modelo {
                cliente: crate::client::ChatClient::de(&crate::AssistantConfig {
                    chat_url: format!("{}/v1", suyo.base()),
                    chat_key: Some(suyo.clave().to_owned()),
                    limite: Duration::from_secs(120),
                    ..crate::AssistantConfig::default()
                }),
                nombre: MODELO.to_owned(),
                razona: None,
            };
            // Varias distintas y largas: la memoria no llega para todas.
            for n in 0..5 {
                let relleno: String = (0..1_200)
                    .map(|i| format!("Línea {n}-{i}: zanahoria {}. ", i * 7919 % 1009))
                    .collect();
                let pide = [Dicho::Persona(format!("{relleno}\n¿De qué va esto?"))];
                let inicio = std::time::Instant::now();
                modelo
                    .contestar(SISTEMA, &pide, Con::Nada, &|_| {})
                    .await
                    .expect("contesta");
                println!("  {n}: {:.1?}", inicio.elapsed());
            }
            let ocupa = std::process::Command::new("/bin/df")
                .args(["-m"])
                .arg(&punto)
                .output()
                .expect("df");
            println!("{}", String::from_utf8_lossy(&ocupa.stdout));
            let montado = punto.join("temporal").exists();
            assert_eq!(montado, en_disco == EnDisco::DePaso);
            // El motor, de golpe; el vigilante sigue y recoge.
            let motores = std::process::Command::new("/usr/bin/pkill")
                .args(["-KILL", "-f", &format!("serve-native {}", base.display())])
                .status()
                .expect("pkill");
            assert!(motores.success());
            que_acabe(&suyo.proceso);
            suyo.proceso.wait().await.expect("acaba");
            assert!(!punto.join("temporal").exists(), "sigue montado");
            drop(suyo);
        }
        let quedan = std::process::Command::new("/usr/bin/grep")
            .args(["-rl", "zanahoria"])
            .arg(&base)
            .output()
            .expect("grep");
        let quedan = String::from_utf8_lossy(&quedan.stdout).into_owned();
        crate::cofre::desmontar_ya(&lugares.propia, Duration::from_secs(30));
        let _ = std::fs::remove_dir_all(&base);
        assert_eq!(quedan, "", "se lee lo dicho");
    }
}
