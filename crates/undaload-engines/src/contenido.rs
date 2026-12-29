//! Qué lleva dentro un comprimido, sin descomprimirlo, y sacar de él un solo archivo para mirarlo.
//!
//! Lo abre [`crate::abridor`], como al analizarlo y al descomprimirlo.

use std::ffi::OsStr;
use std::fs::File;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::Result;
use crate::abridor::{Abridor, PARADO};
use crate::cuarentena::Cuarentena;
use crate::descomprimir::{Oculta, sin_extension};
use crate::escaneo_local::LimitesExtraccion;
use crate::manager::poner;
use crate::presupuesto::{DE_LA_APP, ESPERA};

/// Lo que se saca para mirarlo es una copia de usar y tirar: más grande no se enseña desde aquí.
const MAX_SUELTO: u64 = 512 << 20;
const TIEMPO: Duration = Duration::from_secs(60);
/// Lo que se saca para quedárselo puede ser grande.
const TIEMPO_DE_VERDAD: Duration = Duration::from_secs(15 * 60);

/// Algo que va dentro de un comprimido.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entrada {
    /// Su ruta dentro, como la escribió quien lo hizo.
    pub nombre: String,
    /// Bytes sin comprimir.
    pub tamano: u64,
    /// Es una carpeta.
    pub carpeta: bool,
}

impl Entrada {
    /// Lee una línea de `tar -tv --numeric-owner`: permisos, enlaces, dueño, grupo, tamaño, fecha en tres
    /// partes y, hasta el final, el nombre, que puede llevar espacios.
    pub(crate) fn de_tar(linea: &str) -> Option<Self> {
        let carpeta = match linea.as_bytes().first()? {
            b'-' => false,
            b'd' => true,
            _ => return None,
        };
        let mut resto = linea;
        let mut campo = || {
            let desde = resto.trim_start();
            let fin = desde.find(' ')?;
            let (campo, despues) = desde.split_at(fin);
            resto = despues;
            Some(campo)
        };
        let campos: [&str; 8] = [
            campo()?,
            campo()?,
            campo()?,
            campo()?,
            campo()?,
            campo()?,
            campo()?,
            campo()?,
        ];
        let nombre = resto.strip_prefix(' ')?.trim_start_matches("./");
        let nombre = nombre.trim_end_matches('/');
        (!nombre.is_empty()).then(|| Self {
            nombre: nombre.to_owned(),
            tamano: campos[4].parse().unwrap_or_default(),
            carpeta,
        })
    }
}

/// Lista lo que hay en `archivo`, en su orden. Los enlaces y lo que no es un archivo no cuentan.
///
/// # Errors
/// Si no se puede abrir, está dañado o pasa de los límites.
pub fn mirar(archivo: &Path) -> Result<Vec<Entrada>> {
    let limites = LimitesExtraccion {
        tiempo_max: TIEMPO,
        // Solo se lee el índice: lo que ocupe fuera da igual.
        max_bytes: u64::MAX,
        ..LimitesExtraccion::para(archivo)
    };
    let hay: Vec<Entrada> = con_abridor(archivo, |a| a.listar(limites))?;
    crate::veto::admitir(hay.iter().map(|e| e.nombre.as_str()))?;
    Ok(hay)
}

/// Prueba una contraseña con `archivo`. Si lo abre, se recuerda en esta sesión para él, para sus demás trozos
/// y para lo que venga después con la misma.
///
/// # Errors
/// Si no lo abre, o no lleva ninguna.
pub fn probar_clave(archivo: &Path, clave: &crate::claves::Clave) -> Result<()> {
    Ok(con_abridor(archivo, |a| a.probar(clave))?)
}

fn con_abridor<T>(
    archivo: &Path,
    que: impl FnOnce(&Abridor<'_>) -> std::result::Result<T, String>,
) -> std::result::Result<T, String> {
    let siete_zip = crate::abridor::siete_zip();
    Abridor::nuevo(archivo, siete_zip.as_deref())
        .and_then(|a| que(&a))
        .map_err(|m| crate::abridor::para_la_persona(&m))
}

/// Saca `nombre` a una carpeta de `trabajo`, marcado como descargado y sin permiso de ejecución. Quien lo
/// pide borra la carpeta cuando deja de hacer falta.
///
/// # Errors
/// Si no está, no se puede sacar o es demasiado grande.
pub fn sacar(archivo: &Path, nombre: &str, trabajo: &Path) -> Result<PathBuf> {
    sacar_hasta(archivo, nombre, trabajo, (MAX_SUELTO, TIEMPO), &|| true)
}

/// Un archivo que se deja de escribir en cuanto se pide.
struct Vigilado<'a>(File, &'a dyn Fn() -> bool);

impl Write for Vigilado<'_> {
    fn write(&mut self, que: &[u8]) -> std::io::Result<usize> {
        if (self.1)() {
            self.0.write(que)
        } else {
            Err(std::io::Error::other(PARADO))
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

fn sacar_hasta(
    archivo: &Path,
    nombre: &str,
    trabajo: &Path,
    (max_bytes, tiempo_max): (u64, Duration),
    sigue: &dyn Fn() -> bool,
) -> Result<PathBuf> {
    let suyo = Path::new(nombre)
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.starts_with('.'))
        .ok_or("no tiene un nombre que se pueda enseñar")?;
    std::fs::create_dir_all(trabajo)?;
    let destino = trabajo.join(suyo);
    let abierto = File::options()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&destino)?;
    let limites = LimitesExtraccion {
        tiempo_max,
        max_bytes,
        ..LimitesExtraccion::por_defecto()
    };
    let mut hacia = Vigilado(abierto, sigue);
    let fin = con_abridor(archivo, |a| a.sacar_uno(nombre, &mut hacia, limites))
        .map_err(Into::into)
        .and_then(|_| Cuarentena::nueva(trabajo).marcar(&destino));
    if let Err(e) = fin {
        let _ = std::fs::remove_file(&destino);
        return Err(e);
    }
    Ok(destino)
}

/// Saca solo `elegidos` a `destino`, sin pisar nada. Uno va suelto; varios, en una carpeta con el nombre del
/// comprimido y dentro cada uno en la suya. `sigue` se mira a menudo: si dice que no, se para.
///
/// # Errors
/// Si alguno no se puede sacar, no caben o se deja a medias: entonces no queda nada.
pub fn sacar_elegidos(
    archivo: &Path,
    elegidos: &[Entrada],
    destino: &Path,
    sigue: impl Fn() -> bool,
) -> Result<PathBuf> {
    let ocupan = elegidos
        .iter()
        .fold(0_u64, |suma, e| suma.saturating_add(e.tamano));
    let margen = LimitesExtraccion::por_defecto().margen_disco;
    // Se aparta el sitio antes de escribir, contando lo que otros tengan a medias.
    let sitio = DE_LA_APP.por_turno(ESPERA, || Ok(DE_LA_APP.reservar(destino, ocupan, margen)?))?;
    // Ninguno puede sacar más de lo que dice el índice: sería una bomba.
    let mut quedan = ocupan;
    let instante = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let oculta = Oculta(destino.join(format!(".undaload-sacar-{}-{instante}", std::process::id())));
    let nombre = sin_extension(archivo).unwrap_or_else(|| "Sacado".to_owned());
    let dentro = oculta.0.join(&nombre);
    let mut ultimo = None;
    for e in elegidos {
        if !sigue() {
            return Err(PARADO.into());
        }
        // Solo nombres de carpeta: ni «..» ni una ruta desde la raíz salen de la suya.
        let carpeta: PathBuf = Path::new(&e.nombre)
            .parent()
            .into_iter()
            .flat_map(Path::components)
            .filter(|c| matches!(c, Component::Normal(_)))
            .collect();
        let sacado = sacar_hasta(
            archivo,
            &e.nombre,
            &dentro.join(carpeta),
            (quedan, TIEMPO_DE_VERDAD),
            &sigue,
        )?;
        quedan = quedan.saturating_sub(sacado.symlink_metadata()?.len());
        sitio.cubrir(destino, ocupan - quedan)?;
        ultimo = Some(sacado);
    }
    let ultimo = ultimo.ok_or("no hay nada elegido")?;
    if !sigue() {
        return Err(PARADO.into());
    }
    let (que, como) = match elegidos {
        [_] => (ultimo.as_path(), ultimo.file_name().unwrap_or_default()),
        _ => (dentro.as_path(), OsStr::new(&nombre)),
    };
    Ok(poner(que, Path::new(como), destino)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_ve_lo_de_dentro_y_se_saca_uno_sin_descomprimir() {
        let b = std::env::temp_dir().join(format!("undaload-contenido-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        std::fs::create_dir_all(b.join("Número 1")).unwrap();
        std::fs::write(b.join("Número 1/01 [a].jpg"), "portada").unwrap();
        std::fs::write(b.join("Número 1/02.jpg"), "dos").unwrap();
        for nombre in ["a.zip", "a.cbz", "a.tar.gz"] {
            let fin = std::process::Command::new("tar")
                .args(["-a", "-c", "-f"])
                .arg(b.join("hecho.tmp").with_file_name(if nombre == "a.cbz" {
                    "otro.zip"
                } else {
                    nombre
                }))
                .arg("Número 1")
                .current_dir(&b)
                .status()
                .unwrap();
            assert!(fin.success());
            if nombre == "a.cbz" {
                std::fs::rename(b.join("otro.zip"), b.join(nombre)).unwrap();
            }
            let hay = mirar(&b.join(nombre)).unwrap();
            // macOS escribe las tildes por separado: se compara el final.
            let de = |fin: &str| hay.iter().find(|e| e.nombre.ends_with(fin)).cloned();
            assert!(de("mero 1").unwrap().carpeta, "{nombre}: {hay:?}");
            let portada = de("mero 1/01 [a].jpg").unwrap();
            assert_eq!(portada.tamano, 7, "{nombre}");
            let trabajo = b.join(format!("trabajo-{nombre}"));
            let sacado = sacar(&b.join(nombre), &portada.nombre, &trabajo).unwrap();
            assert_eq!(std::fs::read_to_string(&sacado).unwrap(), "portada");
            assert!(sacar(&b.join(nombre), "no está.jpg", &trabajo).is_err());
            assert_eq!(std::fs::read_dir(&trabajo).unwrap().count(), 1);
        }
        let mut hay: Vec<Entrada> = mirar(&b.join("a.zip"))
            .unwrap()
            .into_iter()
            .filter(|e| !e.carpeta)
            .collect();
        hay.sort_by(|a, b| a.nombre.cmp(&b.nombre));
        let fuera = b.join("fuera");
        std::fs::create_dir_all(&fuera).unwrap();
        // Uno va suelto y no pisa al que ya hay; varios van en su carpeta, cada uno en la suya.
        for esperado in ["01 [a].jpg", "01 [a](0).jpg"] {
            let uno = sacar_elegidos(&b.join("a.zip"), &hay[..1], &fuera, || true).unwrap();
            assert_eq!(uno, fuera.join(esperado));
        }
        let todos = sacar_elegidos(&b.join("a.zip"), &hay, &fuera, || true).unwrap();
        assert_eq!(todos, fuera.join("a"));
        assert_eq!(crate::descomprimir::comprimidos(&todos).len(), 0);
        let suya = std::fs::read_dir(&todos).unwrap().next().unwrap().unwrap();
        assert_eq!(std::fs::read_dir(suya.path()).unwrap().count(), 2);
        // Dejado a medias, no queda nada.
        // También si se para con el único que hay ya empezado.
        for (cuantos, tope) in [(2, 1), (2, 3), (1, 1), (1, 2)] {
            let veces = std::cell::Cell::new(0);
            let sigue = || {
                veces.set(veces.get() + 1);
                veces.get() <= tope
            };
            assert!(sacar_elegidos(&b.join("a.zip"), &hay[..cuantos], &fuera, sigue).is_err());
        }
        assert_eq!(std::fs::read_dir(&fuera).unwrap().count(), 3);
        // Un nombre que quiere salirse no sale.
        let malo = Entrada {
            nombre: "../../Número 1/02.jpg".into(),
            tamano: 3,
            carpeta: false,
        };
        assert!(sacar_elegidos(&b.join("a.zip"), &[malo], &fuera, || true).is_err());
        std::fs::write(b.join("roto.zip"), "no es un zip").unwrap();
        assert!(mirar(&b.join("roto.zip")).is_err());
        std::fs::remove_dir_all(&b).unwrap();
    }
}
