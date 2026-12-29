//! Hacer un comprimido: ZIP o 7z, con contraseña y en trozos si se quiere. RAR no: solo puede hacerlo el
//! programa de quien lo inventó.
//!
//! Lo hace 7-Zip encerrado. Sin él queda el ZIP de siempre, con el programa de macOS.

use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use undaload_sistema::caja::{Caja, Permisos};

use crate::Result;
use crate::abridor::{Marcha, PARADO, quejas};
use crate::claves::Clave;

/// Lo que solo le sirve a macOS, y en otro sistema estorba.
const DE_MACOS: [&str; 3] = [".DS_Store", "._*", "__MACOSX"];
/// Con menos saldrían miles de trozos.
const TROZO_MINIMO: u64 = 1 << 20;

/// De qué clase se hace.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Clase {
    /// Lo abre cualquiera sin instalar nada.
    #[default]
    Zip,
    /// Ocupa menos.
    SieteZ,
}

impl Clase {
    #[must_use]
    pub fn extension(self) -> &'static str {
        match self {
            Self::Zip => "zip",
            Self::SieteZ => "7z",
        }
    }
}

/// Cómo se quiere.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Receta {
    pub clase: Clase,
    pub clave: Option<Clave>,
    /// Lo que mide cada trozo como mucho. Si cabe en uno, sale entero.
    pub trozo: Option<u64>,
}

impl Receta {
    /// ¿Hace falta 7-Zip para hacerlo así?
    #[must_use]
    pub fn pide_7zz(&self) -> bool {
        self.clase != Clase::Zip || self.clave.is_some() || self.trozo.is_some()
    }

    /// Por qué no se puede hacer así, si no se puede.
    #[must_use]
    pub fn por_que_no(&self) -> Option<&'static str> {
        /// Lo que admite el cifrado de los ZIP.
        const LARGO_EN_ZIP: usize = 99;
        let clave = self.clave.as_ref().filter(|_| self.clase == Clase::Zip)?;
        let suya = clave.en_claro();
        // Cada programa las escribe a su manera, y en otro no se abriría.
        (!suya.is_ascii() || suya.len() > LARGO_EN_ZIP).then_some(
            "en un ZIP la contraseña no puede llevar tildes ni eñes, ni pasar de 99 letras: cámbiala o hazlo en 7z",
        )
    }
}

/// Mete lo que hay en `dentro` en un comprimido llamado `nombre`, sin extensión, en `salida`, que está vacía.
/// Da los archivos que salen: uno, o sus trozos por orden.
///
/// # Errors
/// Si falta 7-Zip y hace falta, no cabe o se le pide que lo deje.
pub(crate) fn crear(
    dentro: &Path,
    salida: &Path,
    nombre: &str,
    receta: &Receta,
    marcha: &Marcha,
) -> Result<Vec<PathBuf>> {
    if let Some(no) = receta.por_que_no() {
        return Err(no.into());
    }
    let hecho = salida.join(format!("{nombre}.{}", receta.clase.extension()));
    match crate::abridor::siete_zip() {
        Some(programa) => con_7zz(&programa, dentro, &hecho, receta, marcha)?,
        None if receta.pide_7zz() => {
            return Err(
                "para eso hace falta 7-Zip, que se instala con el antivirus: así solo puede hacerse un ZIP \
                 sin contraseña y entero"
                    .into(),
            );
        }
        None => con_ditto(dentro, &hecho, marcha)?,
    }
    let mut salen: Vec<PathBuf> = std::fs::read_dir(salida)?
        .flatten()
        .map(|e| e.path())
        .collect();
    salen.sort();
    if let [unico] = &*salen
        && *unico != hecho
    {
        // Ha cabido en un trozo: no está partido.
        std::fs::rename(unico, &hecho)?;
        return Ok(vec![hecho]);
    }
    if salen.is_empty() {
        return Err("no se ha podido comprimir".into());
    }
    Ok(salen)
}

fn con_7zz(
    programa: &Path,
    dentro: &Path,
    hecho: &Path,
    receta: &Receta,
    marcha: &Marcha,
) -> Result<()> {
    let salida = hecho.parent().ok_or("no tiene carpeta")?;
    let mut orden = Caja {
        programa,
        lee: Some(dentro),
        escribe: Some(salida),
        puerto: None,
    }
    .orden_con(&Permisos::default())?;
    orden
        .current_dir(dentro.canonicalize()?)
        // El avance sale por aquí. Los enlaces se guardan como enlaces: no se sale por ellos.
        .args(["a", "-y", "-bso0", "-bsp1", "-snl", "-mx=5"])
        .arg(format!("-t{}", receta.clase.extension()));
    for sobra in DE_MACOS {
        orden.arg(format!("-xr!{sobra}"));
    }
    match receta.clase {
        // Sin esto los nombres con tildes salen mal en Windows.
        Clase::Zip => orden.arg("-mcu=on"),
        Clase::SieteZ => orden.arg("-ms=on"),
    };
    if receta.clave.is_some() {
        // La pide dos veces por su entrada: en los argumentos la vería cualquiera.
        orden.arg("-p").arg(match receta.clase {
            Clase::Zip => "-mem=AES256",
            // Sin la contraseña tampoco se ve qué lleva.
            Clase::SieteZ => "-mhe=on",
        });
    }
    if let Some(trozo) = receta.trozo {
        orden.arg(format!("-v{}b", trozo.max(TROZO_MINIMO)));
    }
    let mut hijo = orden
        .arg("--")
        .arg(
            salida
                .canonicalize()?
                .join(hecho.file_name().unwrap_or_default()),
        )
        .arg(".")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let (Some(clave), Some(mut entrada)) = (&receta.clave, hijo.stdin.take()) {
        let suya = clave.en_claro();
        let _ = entrada.write_all(format!("{suya}\n{suya}\n").as_bytes());
    }
    let dice = quejas(hijo.stderr.take());
    let avance = hijo.stdout.take();
    marcha.esperar(100);
    let fin = thread::scope(|hilos| {
        hilos.spawn(|| {
            let Some(mut avance) = avance else { return };
            let (mut trozo, mut cifras) = ([0; 256], 0_u64);
            while let Ok(n @ 1..) = avance.read(&mut trozo) {
                for b in &trozo[..n] {
                    match b {
                        b'0'..=b'9' => cifras = cifras.saturating_mul(10) + u64::from(b - b'0'),
                        b'%' => marcha.va_por(std::mem::take(&mut cifras).min(100)),
                        _ => cifras = 0,
                    }
                }
            }
        });
        esperar(&mut hijo, marcha)
    })?;
    if fin.success() {
        marcha.va_por(100);
        return Ok(());
    }
    let dice = dice.join().unwrap_or_default();
    undaload_sistema::diario::anotar("comprimir", dice.trim());
    Err(no_ha_salido(&dice).into())
}

fn no_ha_salido(dice: &str) -> &'static str {
    let bajo = dice.to_lowercase();
    if bajo.contains("space left") || bajo.contains("not enough space") {
        "no cabe en el disco"
    } else {
        "no se ha podido comprimir: puede que algo haya cambiado mientras tanto"
    }
}

/// El ZIP de macOS, sin lo que solo entiende macOS.
fn con_ditto(dentro: &Path, hecho: &Path, marcha: &Marcha) -> Result<()> {
    quitar_lo_de_macos(dentro)?;
    let mut hijo = Command::new("/usr/bin/ditto")
        .args(["-c", "-k", "--norsrc", "--noextattr", "--noqtn", "--noacl"])
        .args([dentro, hecho])
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    if esperar(&mut hijo, marcha)?.success() {
        Ok(())
    } else {
        Err("no se ha podido comprimir: puede que no quepa en el disco".into())
    }
}

fn quitar_lo_de_macos(carpeta: &Path) -> std::io::Result<()> {
    for e in std::fs::read_dir(carpeta)?.flatten() {
        let (ruta, nombre) = (e.path(), e.file_name());
        let nombre = nombre.to_string_lossy();
        if e.file_type()?.is_dir() {
            if nombre == "__MACOSX" {
                std::fs::remove_dir_all(ruta)?;
            } else {
                quitar_lo_de_macos(&ruta)?;
            }
        } else if nombre == ".DS_Store" || nombre.starts_with("._") {
            std::fs::remove_file(ruta)?;
        }
    }
    Ok(())
}

fn esperar(hijo: &mut std::process::Child, marcha: &Marcha) -> Result<std::process::ExitStatus> {
    let mut quieto = false;
    loop {
        if marcha.parada() {
            let _ = hijo.kill();
            let _ = hijo.wait();
            return Err(PARADO.into());
        }
        if marcha.en_pausa() != quieto {
            quieto = !quieto;
            let cual = if quieto { libc::SIGSTOP } else { libc::SIGCONT };
            crate::escaneo_local::senal(hijo, cual);
        }
        if let Some(fin) = hijo.try_wait()? {
            return Ok(fin);
        }
        thread::sleep(Duration::from_millis(40));
    }
}
