//! Donde Splash aparta lo que no le cabe en la memoria: de esos números se puede sacar lo que se dijo.
//!
//! Va en un disco cifrado (AES de 256 bits) con una llave nueva en cada arranque, que no se apunta en ningún sitio, ni en
//! el Llavero. En cuanto está montado se borra su archivo, así que sigue sirviendo mientras el motor esté en marcha y al
//! acabar no queda nada que abrir, tampoco si se cae la app, se mata el motor o se va la luz.

use std::io::{Error, Result};
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::process::Command;

use undaload_sistema::diario;

use crate::instalador::{hexadecimal, libre_en};

const HDIUTIL: &str = "/usr/bin/hdiutil";
/// Donde se monta, dentro de la carpeta del asistente.
const PUNTO: &str = "aparte";
/// Lo que tarda es menos de dos segundos. Más es que macOS no contesta.
const PLAZO: Duration = Duration::from_secs(30);
/// Lo que se espera a que lo suelte el motor anterior.
const SUELTA: Duration = Duration::from_secs(20);
/// Lo que tiene que quedar libre en el disco de la persona después de llenarlo.
const HOLGURA_GIB: u64 = 10;
/// Lo que ocupa cada token en el disco: 672 KiB cada 32, con la conversación en `bf16`.
const KIB_POR_TOKEN: u32 = 21;

/// Un disco cifrado ya montado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Cofre {
    /// Dónde está.
    pub(crate) punto: PathBuf,
    /// Lo que puede escribir el motor en él, en GiB.
    pub(crate) cupo: u32,
}

/// Con ese contexto, en GiB: una conversación entera y sitio para otras.
fn cupo(contexto: u32) -> u32 {
    let una = contexto.saturating_mul(KIB_POR_TOKEN);
    2 + una.saturating_add(una / 4).div_ceil(1 << 20)
}

impl Cofre {
    /// Monta uno nuevo en la carpeta del asistente. Si el motor anterior aún no ha soltado el suyo, lo espera.
    ///
    /// # Errors
    /// Si no hay sitio o macOS no puede.
    pub(crate) async fn nuevo(carpeta: &Path, contexto: u32) -> Result<Self> {
        let cupo = cupo(contexto);
        // Además de los datos va el índice del propio disco, y lo que se escribe antes de borrar lo viejo.
        let gib = cupo + 2;
        std::fs::create_dir_all(carpeta)?;
        let punto = carpeta.join(PUNTO);
        desmontar(&punto).await?;
        let libre = libre_en(carpeta).unwrap_or(0) >> 30;
        if libre < u64::from(gib) + HOLGURA_GIB {
            return Err(Error::other("no hay sitio en el disco"));
        }
        std::fs::create_dir_all(&punto)?;
        let imagen = carpeta.join(format!("{PUNTO}.sparseimage"));
        quitar(&imagen)?;
        let mut azar = [0_u8; 32];
        let mut fuente = tokio::fs::File::open("/dev/urandom").await?;
        fuente.read_exact(&mut azar).await?;
        let llave = hexadecimal(&azar).into_bytes();
        let fin = montar(&imagen, &punto, gib, &llave).await;
        // Montado sigue sirviendo aunque ya no tenga nombre.
        quitar(&imagen)?;
        fin?;
        // macOS lo monta con los permisos de fábrica: que no lo vea otra cuenta del Mac.
        std::fs::set_permissions(&punto, std::fs::Permissions::from_mode(0o700))?;
        Ok(Self { punto, cupo })
    }
}

async fn montar(imagen: &Path, punto: &Path, gib: u32, llave: &[u8]) -> Result<()> {
    let tamano = format!("{gib}g");
    let crear = "create -quiet -type SPARSE -fs APFS -encryption AES-256 -stdinpass -volname";
    let crear: Vec<&str> = crear.split(' ').chain([PUNTO, "-size", &tamano]).collect();
    hdiutil(&crear, &[imagen], llave).await?;
    let poner = "attach -quiet -nobrowse -noautofsck -owners on -stdinpass -mountpoint";
    let poner: Vec<&str> = poner.split(' ').collect();
    hdiutil(&poner, &[punto, imagen], llave).await?;
    if montado(punto) {
        return Ok(());
    }
    Err(Error::other("macOS dice que lo ha montado y no está"))
}

/// Lo desmonta el vigilante del motor al acabar este. Aquí se espera a que lo haga y, si no pudo, se hace.
async fn desmontar(punto: &Path) -> Result<()> {
    let empezo = Instant::now();
    while montado(punto) {
        let tarde = empezo.elapsed() > SUELTA;
        let como: &[&str] = if tarde {
            &["detach", "-quiet", "-force"]
        } else {
            &["detach", "-quiet"]
        };
        if let Err(e) = hdiutil(como, &[punto], b"").await {
            if tarde && montado(punto) {
                return Err(e);
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    }
    Ok(())
}

/// Quita el que dejó montado la app si se cerró mal o antes de que macOS acabara de soltarlo. Solo con el motor parado.
pub async fn recoger(carpeta: &Path) {
    if let Err(e) = desmontar(&carpeta.join(PUNTO)).await {
        diario::anotar("asistente", format!("su disco sigue montado: {e}"));
    }
}

/// Lo desmonta sin esperar al motor: la app se cierra y ya no queda ninguno. Si macOS no contesta en ese plazo la app se
/// cierra igual: él lo sigue intentando, y si no puede, lo hace [`recoger`] la próxima vez.
pub fn desmontar_ya(carpeta: &Path, plazo: Duration) {
    let punto = carpeta.join(PUNTO);
    let fin = a_tiempo(plazo, move || {
        !montado(&punto)
            || std::process::Command::new(HDIUTIL)
                .args(["detach", "-quiet", "-force"])
                .arg(&punto)
                .stdin(Stdio::null())
                .status()
                .is_ok_and(|f| f.success())
    });
    if fin != Some(true) {
        diario::anotar("asistente", "su disco sigue montado al cerrar");
    }
}

/// Lo que diga, si lo dice a tiempo. En otro hilo: ni mirar un disco que no contesta puede parar a quien espera.
fn a_tiempo<T: Send + 'static>(
    plazo: Duration,
    que: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (dice, oye) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = dice.send(que());
    });
    oye.recv_timeout(plazo).ok()
}

/// Con la clave siempre por la entrada, aunque sea ninguna: si no, macOS se la pide a la persona en una ventana.
async fn hdiutil(orden: &[&str], rutas: &[&Path], llave: &[u8]) -> Result<()> {
    let mut hijo = Command::new(HDIUTIL)
        .args(orden)
        .args(rutas)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    if let Some(mut entrada) = hijo.stdin.take() {
        // Si ya ha terminado, el motivo lo dice al salir.
        let _ = entrada.write_all(llave).await;
    }
    let salida = tokio::time::timeout(PLAZO, hijo.wait_with_output())
        .await
        .map_err(|_| Error::other("macOS no contesta"))??;
    if salida.status.success() {
        return Ok(());
    }
    let dicho = String::from_utf8_lossy(&salida.stderr);
    Err(Error::other(
        dicho.lines().last().unwrap_or("hdiutil").to_owned(),
    ))
}

/// ¿Hay otro disco puesto en esa carpeta?
fn montado(punto: &Path) -> bool {
    let en = |ruta: &Path| ruta.symlink_metadata().map(|m| m.dev());
    match (en(punto), punto.parent().map(en)) {
        (Ok(suyo), Some(Ok(fuera))) => suyo != fuera,
        _ => false,
    }
}

fn quitar(ruta: &Path) -> Result<()> {
    match std::fs::remove_file(ruta) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRASE: &str = "una frase que solo se le ha dicho al asistente";

    struct Carpeta(PathBuf);

    impl Carpeta {
        fn nueva(nombre: &str) -> Self {
            let raiz = std::env::temp_dir()
                .join(format!("undaload-cofre-{nombre}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&raiz);
            std::fs::create_dir_all(&raiz).expect("carpeta");
            Self(raiz.canonicalize().expect("raíz"))
        }

        fn hay(&self) -> Vec<String> {
            let nombres = std::fs::read_dir(&self.0).expect("carpeta").flatten();
            nombres
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        }
    }

    impl Drop for Carpeta {
        fn drop(&mut self) {
            desmontar_ya(&self.0, PLAZO);
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[tokio::test]
    async fn sirve_mientras_esta_montado_y_despues_no_queda_nada() {
        let c = Carpeta::nueva("rato");
        let cofre = Cofre::nuevo(&c.0, 32_768).await.expect("se monta");
        assert_eq!(cofre.punto.metadata().expect("punto").mode() & 0o777, 0o700);
        // Desde el primer momento no hay archivo que abrir, aunque se vaya la luz.
        assert_eq!(c.hay(), [PUNTO]);
        std::fs::write(cofre.punto.join("kv"), FRASE.repeat(50_000)).expect("escribe");
        let vuelto = std::fs::read_to_string(cofre.punto.join("kv")).expect("lee");
        assert!(vuelto.starts_with(FRASE));
        desmontar(&cofre.punto).await.expect("suelta");
        assert_eq!(c.hay(), [PUNTO]);
        assert_eq!(std::fs::read_dir(&cofre.punto).expect("punto").count(), 0);
    }

    /// Si la app se cayó y lo dejó montado, el siguiente arranque no lo hereda.
    #[tokio::test]
    async fn cada_arranque_empieza_uno_vacio() {
        let c = Carpeta::nueva("otro");
        let cofre = Cofre::nuevo(&c.0, 32_768).await.expect("se monta");
        std::fs::write(cofre.punto.join("kv"), FRASE).expect("escribe");
        let otro = Cofre::nuevo(&c.0, 131_072).await.expect("se monta otro");
        assert_eq!(otro.punto, cofre.punto);
        assert!(!otro.punto.join("kv").exists(), "es el de antes");
    }

    /// Cerrar la app no puede depender de que macOS conteste.
    #[test]
    fn un_disco_que_no_contesta_no_hace_esperar_mas_de_su_plazo() {
        let empezo = Instant::now();
        let nunca = a_tiempo(Duration::from_millis(50), || {
            std::thread::sleep(Duration::from_secs(60));
        });
        assert_eq!(nunca, None);
        assert!(empezo.elapsed() < Duration::from_secs(10));
        assert_eq!(a_tiempo(PLAZO, || 7), Some(7));
    }

    #[tokio::test]
    async fn lo_que_quedo_montado_se_recoge_al_abrir() {
        let c = Carpeta::nueva("recoge");
        let cofre = Cofre::nuevo(&c.0, 32_768).await.expect("se monta");
        std::fs::write(cofre.punto.join("kv"), FRASE).expect("escribe");
        recoger(&c.0).await;
        assert!(!montado(&cofre.punto) && !cofre.punto.join("kv").exists());
        // Sin nada montado, o sin haberlo usado nunca, no pasa nada.
        recoger(&c.0).await;
        recoger(&c.0.join("no-esta")).await;
    }

    #[test]
    fn cabe_una_conversacion_entera_y_no_se_come_el_disco() {
        assert_eq!([32, 128, 256].map(|k| cupo(k * 1024)), [3, 6, 9]);
    }
}
