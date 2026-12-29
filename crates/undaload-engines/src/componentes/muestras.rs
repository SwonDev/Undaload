//! Una pieza nueva no se usa hasta haberla visto trabajar: convierte, abre, descomprime, detecta. Cada una lo hace
//! encerrada, sin red y con una muestra que va con la app: todavía no hay motivo para fiarse de ella.

use std::process::Output;

use undaload_piezas::{Pieza, numeros};
use undaload_sistema::caja::{Caja, Permisos};

use super::*;

/// Un segundo de vídeo con sonido, H.264 y AAC, hecho para esto.
const VIDEO: &[u8] = include_bytes!("../../recursos/muestra.mp4");
/// Lo más que tarda una muestra. La primera vez macOS revisa cada archivo de código: con el Mac muy cargado, la de mpv
/// ha llegado a 71 segundos.
const PACIENCIA: Duration = Duration::from_secs(300);
/// Lo que se le da a guardar y a buscar.
const TEXTO: &str = "Una ola, otra ola y la misma agua.\n";

/// Una carpeta para lo que escriba la muestra, que se borra al acabar.
pub(super) struct Mesa(pub(super) PathBuf);

impl Mesa {
    pub(super) fn nueva() -> Result<Self> {
        static CUAL: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let cual = CUAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let ruta =
            std::env::temp_dir().join(format!("undaload-muestra-{}-{cual}", std::process::id()));
        std::fs::create_dir_all(&ruta)?;
        Ok(Self(ruta.canonicalize()?))
    }
}

impl Drop for Mesa {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// La carpeta en la que está todo lo de un programa: es lo único de la persona que puede leer.
fn raiz(programa: &Path) -> &Path {
    let dentro_de_app = programa.ancestors().find(|a| undaload_sistema::es_app(a));
    let padre = programa.parent().unwrap_or(programa);
    dentro_de_app
        // `bin/clamscan` y `python/bin/python3.14` tienen sus bibliotecas al lado de `bin`.
        .or_else(|| {
            padre
                .file_name()
                .is_some_and(|n| n == "bin")
                .then(|| padre.parent())
                .flatten()
        })
        .unwrap_or(padre)
}

/// En las pruebas los programas son guiones, y a quien los interpreta también hay que dejarle. En la app, a nadie.
pub(crate) fn interpretes() -> Vec<&'static Path> {
    let suyos = [
        "/bin/sh",
        "/bin/bash",
        "/bin/sleep",
        "/usr/bin/grep",
        "/usr/bin/perl",
    ];
    let hacen_falta = if cfg!(test) { &suyos[..] } else { &[] };
    hacen_falta.iter().map(|p| Path::new(*p)).collect()
}

/// Lo ejecuta encerrado: solo lee lo suyo, `lee` y `mesa`, solo escribe en `mesa` y no tiene red.
pub(super) async fn encerrado<I, S>(
    programa: &Path,
    mesa: &Path,
    lee: &[&Path],
    argumentos: I,
) -> Result<Output>
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    let programa = programa.canonicalize()?;
    let entorno = firmas::entorno_clamav(&programa);
    let entorno: Vec<(&str, &Path)> = entorno.iter().map(|(n, r)| (*n, r.as_path())).collect();
    let mut orden = Caja {
        programa: &programa,
        lee: Some(raiz(&programa)),
        escribe: Some(mesa),
        puerto: None,
    }
    .orden_con(&Permisos {
        entorno: &entorno,
        lee,
        lanza: &interpretes(),
        de_fondo: true,
        ..Permisos::default()
    })?;
    orden
        .args(argumentos)
        .current_dir(mesa)
        .env("HOME", mesa)
        .env("TMPDIR", mesa)
        .stdin(std::process::Stdio::null());
    let salida = Command::from(orden).kill_on_drop(true).output();
    let salida = tokio::time::timeout(PACIENCIA, salida)
        .await
        .map_err(|_| "no contesta")??;
    NoArranca::mirar(&programa, salida)
}

/// Lo que ha dicho, si ha acabado bien.
fn dicho(que: &str, salida: &Output) -> Result<String> {
    if salida.status.success() {
        return Ok(String::from_utf8_lossy(&salida.stdout).into_owned());
    }
    let errores = String::from_utf8_lossy(&salida.stderr);
    let cola: String = errores
        .chars()
        .skip(errores.chars().count().saturating_sub(300))
        .collect();
    Err(crate::fallos::ajeno(
        &tf!("{que} no ha pasado la prueba"),
        format_args!("{que} ({}): {}", salida.status, cola.trim()),
    ))
}

fn exigir(que: &str, bien: bool) -> Result<()> {
    if bien {
        Ok(())
    } else {
        Err(tf!("{que} no ha pasado la prueba").into())
    }
}

/// El número de versión que hay en lo que dice un programa: `mpv v0.42.0 Copyright…` es `0.42.0`.
pub(super) fn version_en(texto: &str) -> Option<String> {
    texto
        .split_whitespace()
        .map(|p| p.strip_prefix('v').unwrap_or(p))
        .map(|p| {
            let fin = p
                .find(|c: char| !c.is_ascii_digit() && c != '.')
                .unwrap_or(p.len());
            p[..fin].trim_end_matches('.')
        })
        .find(|p| p.contains('.') && numeros(p).is_some())
        .map(str::to_owned)
}

impl GestorComponentes {
    pub(super) fn programa(&self, pieza: Pieza) -> Result<PathBuf> {
        let ruta = match pieza {
            Pieza::SieteZip => self.ruta_7zz(),
            _ => Self::componentes_de(pieza)
                .first()
                .and_then(|c| self.detectar(*c))
                .map(|i| i.ruta),
        };
        ruta.ok_or_else(|| tf!("falta {}", pieza.nombre()).into())
    }

    /// La versión que dice tener la que hay puesta.
    pub(super) async fn preguntar_version(&self, pieza: Pieza) -> Option<String> {
        if let Some(version) = Self::componentes_de(pieza)
            .first()
            .and_then(|c| self.detectar(*c))
            .and_then(|i| i.version)
        {
            return Some(version);
        }
        let programa = self.programa(pieza).ok()?;
        let argumento = match pieza {
            Pieza::Ffmpeg => "-version",
            Pieza::SieteZip => "i",
            _ => "--version",
        };
        let mesa = Mesa::nueva().ok()?;
        // aMule sale con 255 después de decirla.
        let salida = encerrado(&programa, &mesa.0, &[], [argumento]).await.ok()?;
        version_en(&String::from_utf8_lossy(&salida.stdout))
            .or_else(|| version_en(&String::from_utf8_lossy(&salida.stderr)))
    }

    /// La hace trabajar con una muestra.
    ///
    /// # Errors
    /// Si no arranca o no hace lo que tiene que hacer.
    pub async fn probar(&self, pieza: Pieza) -> Result<()> {
        let mesa = Mesa::nueva()?;
        let mesa = mesa.0.as_path();
        let programa = self.programa(pieza)?;
        let que = pieza.nombre();
        match pieza {
            Pieza::Mpv => {
                std::fs::write(mesa.join("muestra.mp4"), VIDEO)?;
                let salida = encerrado(
                    &programa,
                    mesa,
                    &[],
                    [
                        "--no-config",
                        "--load-scripts=no",
                        "--ytdl=no",
                        "--access-references=no",
                        "--load-unsafe-playlists=no",
                        "--vo=null",
                        "--ao=null",
                        "--untimed",
                        "--frames=3",
                        "--term-playing-msg=tamaño=${width}x${height}",
                        "muestra.mp4",
                    ],
                )
                .await?;
                exigir(que, dicho(que, &salida)?.contains("tamaño=64x48"))
            }
            Pieza::Ffmpeg => {
                std::fs::write(mesa.join("muestra.mp4"), VIDEO)?;
                #[rustfmt::skip]
                let convertir = [
                    "-nostdin", "-v", "error", "-y", "-protocol_whitelist", "file", "-i", "muestra.mp4",
                    "-vf", "scale=32:24", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "hecho.mp4",
                ];
                dicho(que, &encerrado(&programa, mesa, &[], convertir).await?)?;
                let ffprobe = self
                    .detectar(Componente::Medidor)
                    .ok_or_else(|| tf!("falta {}", Componente::Medidor.nombre()))?;
                #[rustfmt::skip]
                let medir = [
                    "-v", "error", "-show_entries", "stream=codec_name,width", "-of", "csv=p=0", "hecho.mp4",
                ];
                let mide = dicho(
                    "ffprobe",
                    &encerrado(&ffprobe.ruta, mesa, &[], medir).await?,
                )?;
                exigir(que, mide.contains("h264,32") && mide.contains("aac"))
            }
            Pieza::SieteZip => {
                std::fs::write(mesa.join("ola.txt"), TEXTO)?;
                let hacer = ["a", "-bd", "ola.7z", "ola.txt"];
                dicho(que, &encerrado(&programa, mesa, &[], hacer).await?)?;
                let sacar = ["e", "-so", "-bd", "ola.7z"];
                let sale = dicho(que, &encerrado(&programa, mesa, &[], sacar).await?)?;
                let sabe = dicho(que, &encerrado(&programa, mesa, &[], ["i"]).await?)?;
                exigir(que, sale == TEXTO && clamav::sabe_abrir_rar(&sabe))
            }
            Pieza::Deno => {
                let guion = "console.log([3, 1, 2].sort().map((n) => n * 7).join(\"-\"));\n";
                std::fs::write(mesa.join("muestra.js"), guion)?;
                #[rustfmt::skip]
                let correr = [
                    "run", "--quiet", "--no-prompt", "--no-config", "--no-lock", "--no-remote", "--no-npm",
                    "muestra.js",
                ];
                let sale = dicho(que, &encerrado(&programa, mesa, &[], correr).await?)?;
                exigir(que, sale.trim() == "7-14-21")
            }
            Pieza::Clamav => {
                // Una lista de virus de una línea que solo conoce la muestra.
                let huella = crate::hash::hexadecimal(&Sha256::digest(TEXTO));
                let firma = format!("{huella}:{}:Undaload.Muestra:73\n", TEXTO.len());
                std::fs::write(mesa.join("muestra.hsb"), firma)?;
                std::fs::write(mesa.join("mala.txt"), TEXTO)?;
                std::fs::write(mesa.join("buena.txt"), "Nada que ver.\n")?;
                let mirar = async |cual: &'static str| {
                    let argumentos = ["--no-summary", "--database=muestra.hsb", cual];
                    let salida = encerrado(&programa, mesa, &[], argumentos).await?;
                    Result::Ok(salida.status.code())
                };
                let (mala, buena) = (mirar("mala.txt").await?, mirar("buena.txt").await?);
                exigir(que, mala == Some(1) && buena == Some(0))
            }
            Pieza::YtDlp => {
                let argumentos = ["--ignore-config", "--no-plugin-dirs", "--list-extractors"];
                let sabe = dicho(que, &encerrado(&programa, mesa, &[], argumentos).await?)?;
                exigir(que, sabe.lines().any(|l| l == "youtube"))
            }
            Pieza::GalleryDl => {
                let con = self
                    .herramientas_de_galerias()
                    .ok_or_else(|| tf!("falta {}", pieza.nombre()))?;
                let argumentos = con
                    .arranque()
                    .into_iter()
                    .chain(["--config-ignore".into(), "--list-modules".into()]);
                let sabe = dicho(que, &encerrado_con(&con, mesa, argumentos).await?)?;
                exigir(que, sabe.lines().any(|l| l.trim() == "flickr"))
            }
            Pieza::Amule => {
                let info = self
                    .detectar_amule()
                    .ok_or_else(|| tf!("falta {}", pieza.nombre()))?;
                for programa in std::iter::once(&info.ruta).chain(&info.ruta_aux) {
                    let salida = encerrado(programa, mesa, &[], ["--version"]).await?;
                    let dice = [salida.stdout, salida.stderr].concat();
                    let dice = String::from_utf8_lossy(&dice).to_lowercase();
                    exigir(que, dice.contains("amule") && version_en(&dice).is_some())?;
                }
                Ok(())
            }
            // Pregunta su versión encerrado: manejar algo exige el permiso de la persona.
            Pieza::CuaDriver => self.comprobar_manos().await,
            Pieza::BloodBrowser => {
                // Sin mirar cómo queda la página: para colocarla cargaría todas las letras del Mac.
                let muestra = "<p>ola</p><script>document.body.append('y agua')</script>";
                #[rustfmt::skip]
                let leer = [
                    "eval", "--html", muestra, "--script", "document.body.lastChild.data", "https://muestra.invalid/",
                ];
                let sale = dicho(que, &encerrado(&programa, mesa, &[], leer).await?)?;
                exigir(que, sale.contains("y agua"))
            }
            Pieza::Engram => {
                let sale = dicho(que, &encerrado(&programa, mesa, &[], ["version"]).await?)?;
                exigir(que, sale.contains("engram") && version_en(&sale).is_some())
            }
            // Atiende en su puente, encerrado y con la salida cerrada.
            Pieza::I2pd => crate::i2p::muestra(&programa, mesa).await,
            Pieza::Splash | Pieza::Llama | Pieza::Scummvm | Pieza::Qwen4 | Pieza::Dflash2 => {
                Err(tf!("{que} no se prueba aquí").into())
            }
        }
    }
}

/// gallery-dl no es un programa, sino un Python con sus bibliotecas, que están en otra carpeta.
pub(super) async fn encerrado_con(
    con: &HerramientasGalerias,
    mesa: &Path,
    argumentos: impl Iterator<Item = std::ffi::OsString>,
) -> Result<Output> {
    let python = con.python.canonicalize()?;
    let mut orden = Caja {
        programa: &python,
        lee: Some(&con.carpeta),
        escribe: Some(mesa),
        puerto: None,
    }
    .orden_con(&Permisos {
        lanza: &interpretes(),
        de_fondo: true,
        ..Permisos::default()
    })?;
    orden
        .args(argumentos)
        .env("HOME", mesa)
        .stdin(std::process::Stdio::null());
    let salida = Command::from(orden).kill_on_drop(true).output();
    let salida = tokio::time::timeout(PACIENCIA, salida)
        .await
        .map_err(|_| "no contesta")??;
    NoArranca::mirar(&python, salida)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Con «.APP» se quedaba en `MacOS`, y la caja no dejaba leer sus bibliotecas.
    #[test]
    fn de_una_app_se_lee_entera_se_escriba_como_se_escriba() {
        for (programa, suya) in [
            ("/A/mpv.app/Contents/MacOS/mpv", "/A/mpv.app"),
            ("/A/MPV.APP/Contents/MacOS/mpv", "/A/MPV.APP"),
            ("/A/antivirus/bin/clamscan", "/A/antivirus"),
            ("/A/ffmpeg/ffprobe", "/A/ffmpeg"),
        ] {
            assert_eq!(raiz(Path::new(programa)), Path::new(suya));
        }
    }
}
