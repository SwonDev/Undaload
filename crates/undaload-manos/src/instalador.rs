//! El Instalador de macOS: abrirlo con un paquete, reconocer su proceso y saber si lo instaló.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use core_foundation::base::{CFType, TCFType};
use core_foundation::data::CFData;
use core_foundation::dictionary::CFDictionary;
use core_foundation::propertylist::{create_with_data, kCFPropertyListImmutable};
use core_foundation::string::CFString;

use crate::guia::{Funcion, Vocabulario};
use crate::recibos::{Antes, Instalado};

/// Su identificador.
pub const PAQUETE: &str = "com.apple.installer";
const APP: &str = "/System/Library/CoreServices/Installer.app";
const PROGRAMA: &str = "/System/Library/CoreServices/Installer.app/Contents/MacOS/Installer";
const ARRANCA: Duration = Duration::from_secs(20);

/// De dónde salen los rótulos: el archivo de textos y la clave de cada uno.
const TEXTOS: [(&str, &str, Funcion); 8] = [
    ("Resources/Localizable", "CONTINUE", Funcion::Continuar),
    (
        "PlugIns/PackageSelection.bundle/Contents/Resources/Localizable",
        "CONTINUE_BUTTON_TITLE",
        Funcion::Continuar,
    ),
    (
        "PlugIns/PackageSelection.bundle/Contents/Resources/Localizable",
        "INSTALL_BUTTON_TITLE",
        Funcion::Instalar,
    ),
    ("Resources/Localizable", "Close", Funcion::Cerrar),
    (
        "PlugIns/Summary.bundle/Contents/Resources/Localizable",
        "CLOSE",
        Funcion::Cerrar,
    ),
    (
        "PlugIns/Summary.bundle/Contents/Resources/Localizable",
        "DiskSpaceEfficiencyKeepButton",
        Funcion::Conservar,
    ),
    (
        "PlugIns/License.bundle/Contents/Resources/Localizable",
        "Agree",
        Funcion::Licencia,
    ),
    (
        "PlugIns/License.bundle/Contents/Resources/Localizable",
        "Disagree",
        Funcion::Licencia,
    ),
];

/// Los rótulos de los botones en todos los idiomas de este macOS, leídos de los textos del propio
/// Instalador, que están en el volumen sellado del sistema.
pub fn vocabulario() -> Vocabulario {
    let mut v = Vocabulario::de_serie();
    for (archivo, clave, funcion) in TEXTOS {
        let ruta = format!("{APP}/Contents/{archivo}.loctable");
        for rotulo in textos(Path::new(&ruta), clave) {
            v.anadir(&rotulo, funcion);
        }
    }
    v
}

/// Lo que pone una clave en cada idioma de un archivo de textos.
fn textos(ruta: &Path, clave: &str) -> Vec<String> {
    let Ok(datos) = std::fs::read(ruta) else {
        return Vec::new();
    };
    let Some(idiomas) = leer(&datos).and_then(|l| l.downcast::<CFDictionary>()) else {
        return Vec::new();
    };
    let clave = CFString::new(clave);
    let (_, valores) = idiomas.get_keys_and_values();
    valores
        .into_iter()
        .filter_map(|v| {
            // SAFETY: son valores de un diccionario vivo; se retienen al envolverlos.
            let suyos = unsafe { CFType::wrap_under_get_rule(v) }.downcast::<CFDictionary>()?;
            texto_de(&suyos, &clave)
        })
        .collect()
}

pub(crate) fn texto_de(de: &CFDictionary, clave: &CFString) -> Option<String> {
    let valor = *de.find(clave.as_CFTypeRef())?;
    // SAFETY: es un valor de un diccionario vivo; se retiene al envolverlo.
    let valor = unsafe { CFType::wrap_under_get_rule(valor) }.downcast::<CFString>()?;
    Some(valor.to_string())
}

/// Una instalación abierta.
#[derive(Clone, Debug)]
pub struct Abierto {
    /// Su proceso.
    pub pid: i32,
    recibos: Antes,
}

/// Abre un paquete en un Instalador nuevo, `delante` si lo va a manejar la persona; si no, detrás: los
/// pasos se ven en Undaload. Bloquea hasta que arranca.
///
/// # Errors
/// Si no arranca.
pub fn abrir(paquete: &Path, delante: bool) -> Result<Abierto, String> {
    let antes = procesos();
    let recibos = Antes::de(paquete);
    let bien = Command::new("/usr/bin/open")
        .args(if delante {
            &["-n", "-a"][..]
        } else {
            &["-g", "-n", "-a"]
        })
        .arg(APP)
        .arg(paquete)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    let limite = Instant::now() + ARRANCA;
    while bien && Instant::now() < limite {
        // El programa del volumen sellado: ninguna otra app puede hacerse pasar por él.
        if let Some(pid) = procesos().into_iter().find(|p| !antes.contains(p)) {
            return Ok(Abierto { pid, recibos });
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Err("El Instalador de macOS no se ha abierto".to_owned())
}

impl Abierto {
    /// Si este paquete se ha instalado desde que se abrió, según los recibos de macOS.
    pub fn instalado(&self) -> Instalado {
        self.recibos.instalado()
    }

    /// Espera a que se cierre. Mientras siga abierto necesita su paquete.
    pub fn esperar_a_que_cierre(&self) {
        while procesos().contains(&self.pid) {
            std::thread::sleep(Duration::from_secs(2));
        }
    }
}

pub(crate) fn leer(datos: &[u8]) -> Option<CFType> {
    let datos = CFData::from_buffer(datos);
    let (lista, _) = create_with_data(datos, kCFPropertyListImmutable).ok()?;
    // SAFETY: es un objeto nuestro recién creado; el envoltorio lo libera.
    Some(unsafe { CFType::wrap_under_create_rule(lista) })
}

fn procesos() -> Vec<i32> {
    let Ok(salida) = Command::new("/bin/ps")
        .args(["-axo", "pid=,comm="])
        .output()
    else {
        return Vec::new();
    };
    String::from_utf8_lossy(&salida.stdout)
        .lines()
        .filter_map(|l| l.trim().split_once(' '))
        .filter(|(_, programa)| programa.trim() == PROGRAMA)
        .filter_map(|(pid, _)| pid.parse().ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guia::{Control, Guia, Papel, Paso, Vista};

    #[test]
    fn los_rotulos_salen_del_propio_instalador_en_todos_los_idiomas() {
        let v = vocabulario();
        assert!(v.len() > 60, "solo {}", v.len());
        let g = Guia::nueva(v);
        let con = |rotulo: &str| {
            g.decidir(&Vista {
                controles: vec![Control {
                    rotulo: rotulo.into(),
                    papel: Papel::Boton,
                    activo: true,
                }],
                ..Vista::default()
            })
        };
        for (rotulo, funcion) in [
            ("Continuar", Funcion::Continuar),
            ("Fortfahren", Funcion::Continuar),
            ("Instalar", Funcion::Instalar),
            ("Installer", Funcion::Instalar),
        ] {
            assert_eq!(con(rotulo), Paso::Pulsar(0, funcion), "{rotulo}");
        }
        for ajeno in ["Permitir", "Allow", "Reiniciar", "Move to Trash", "OK"] {
            assert_eq!(con(ajeno), Paso::NoSe, "{ajeno}");
        }
    }
}
