//! Lo de Microsoft que piden muchos juegos y no traen. Se instala una vez, en una plantilla, y cada juego se lleva un
//! clon. Las direcciones y las huellas son las de su publicación, y además lo firma Microsoft.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::lugar::Lugar;
use super::que_es::{Hecho, Instalador, archivos, extension};
use super::{Como, Firmante, Marcha, Motor};
use crate::Result;
use crate::componentes::{self, ArtefactoOficial};
use crate::salida::Salida;
use undaload_sistema::caja_windows::Pantalla;

/// Uno de los paquetes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Componente {
    /// Visual C++ de 2015 a 2022, de 64 y de 32 bits.
    VisualCpp,
    /// Las bibliotecas de DirectX de junio de 2010.
    DirectX,
    /// .NET para escritorio, de esa versión.
    Net(u8),
}

/// Lo que se baja.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Paquete {
    pub url: &'static str,
    pub nombre: &'static str,
    pub sha256: &'static str,
    pub bytes: u64,
}

const VISUAL_CPP: [Paquete; 2] = [
    Paquete {
        url: "https://download.visualstudio.microsoft.com/download/pr/ced55bd0-7b56-4221-832d-ba87f2f40e8c/CC0FF0EB1DC3F5188AE6300FAEF32BF5BEEBA4BDD6E8E445A9184072096B713B/VC_redist.x64.exe",
        nombre: "VC_redist.x64.exe",
        sha256: "cc0ff0eb1dc3f5188ae6300faef32bf5beeba4bdd6e8e445a9184072096b713b",
        bytes: 25_635_768,
    },
    Paquete {
        url: "https://download.visualstudio.microsoft.com/download/pr/ced55bd0-7b56-4221-832d-ba87f2f40e8c/0C09F2611660441084CE0DF425C51C11E147E6447963C3690F97E0B25C55ED64/VC_redist.x86.exe",
        nombre: "VC_redist.x86.exe",
        sha256: "0c09f2611660441084ce0df425c51c11e147e6447963c3690f97e0b25c55ed64",
        bytes: 13_953_392,
    },
];
const DIRECTX: [Paquete; 1] = [Paquete {
    url: "https://download.microsoft.com/download/8/4/A/84A35BF1-DAFE-4AE8-82AF-AD2AE20B6B14/directx_Jun2010_redist.exe",
    nombre: "directx_Jun2010_redist.exe",
    sha256: "053f76dcbb28802e23341b6a787e3b0791c0fa5c8d4d011b1044172dbf89c73b",
    bytes: 100_275_120,
}];
const NET_6: [Paquete; 1] = [Paquete {
    url: "https://builds.dotnet.microsoft.com/dotnet/WindowsDesktop/6.0.36/windowsdesktop-runtime-6.0.36-win-x64.exe",
    nombre: "windowsdesktop-runtime-6.0.36-win-x64.exe",
    sha256: "0d20debb26fc8b2bc84f25fbd9d4596a6364af8517ebf012e8b871127b798941",
    bytes: 57_380_656,
}];
const NET_8: [Paquete; 1] = [Paquete {
    url: "https://builds.dotnet.microsoft.com/dotnet/WindowsDesktop/8.0.34/windowsdesktop-runtime-8.0.34-win-x64.exe",
    nombre: "windowsdesktop-runtime-8.0.34-win-x64.exe",
    sha256: "37aa8a02acc1973ddd7e3de993a02007ccef26b48fa35b09d087fa8ab4602795",
    bytes: 58_431_296,
}];
const NET_9: [Paquete; 1] = [Paquete {
    url: "https://builds.dotnet.microsoft.com/dotnet/WindowsDesktop/9.0.23/windowsdesktop-runtime-9.0.23-win-x64.exe",
    nombre: "windowsdesktop-runtime-9.0.23-win-x64.exe",
    sha256: "eefb60bd0f3fb33c0787074cebc0467ffba32bcb01088613121649fc3bdb4a27",
    bytes: 60_732_976,
}];
const NET_10: [Paquete; 1] = [Paquete {
    url: "https://builds.dotnet.microsoft.com/dotnet/WindowsDesktop/10.0.16/windowsdesktop-runtime-10.0.16-win-x64.exe",
    nombre: "windowsdesktop-runtime-10.0.16-win-x64.exe",
    sha256: "cb64d47d25e65b95d9a33acacabc8742bf432db2cc687e0642765566fc3a3fd3",
    bytes: 60_025_416,
}];

/// Lo que hay que añadir al nombre de una biblioteca para saber de quién es.
const DE_VISUAL_CPP: [&str; 6] = ["msvcp", "vcruntime", "concrt", "vcomp", "mfc", "msvcr14"];
const DE_DIRECTX: [&str; 6] = [
    "d3dx9_",
    "d3dx10",
    "d3dx11",
    "d3dcompiler_4",
    "xactengine",
    "x3daudio",
];

impl Componente {
    /// Cómo se llama para la persona.
    #[must_use]
    pub fn nombre(self) -> String {
        match self {
            Self::VisualCpp => "Visual C++".to_owned(),
            Self::DirectX => "DirectX".to_owned(),
            Self::Net(v) => format!(".NET {v}"),
        }
    }

    /// Lo que hay que bajar; vacío si de esa versión no se sabe.
    #[must_use]
    pub fn paquetes(self) -> &'static [Paquete] {
        match self {
            Self::VisualCpp => &VISUAL_CPP,
            Self::DirectX => &DIRECTX,
            Self::Net(6) => &NET_6,
            Self::Net(8) => &NET_8,
            Self::Net(9) => &NET_9,
            Self::Net(10) => &NET_10,
            Self::Net(_) => &[],
        }
    }

    /// Lo que ocupa bajarlo.
    #[must_use]
    pub fn bytes(self) -> u64 {
        self.paquetes().iter().map(|p| p.bytes).sum()
    }

    /// El que trae una biblioteca, por su nombre.
    #[must_use]
    pub fn de_biblioteca(nombre: &str) -> Option<Self> {
        let suyo = nombre.to_lowercase();
        let de = |lista: &[&str]| lista.iter().any(|p| suyo.starts_with(p));
        // Las anteriores a 2015 vienen en otros paquetes, que estos no traen.
        let antigua = ["80", "90", "100", "110", "120"]
            .iter()
            .any(|v| suyo.trim_end_matches(".dll").ends_with(v));
        if de(&DE_VISUAL_CPP) && !antigua {
            Some(Self::VisualCpp)
        } else if de(&DE_DIRECTX) {
            Some(Self::DirectX)
        } else {
            None
        }
    }

    /// ¿Está puesto en ese lugar? Se mira lo que deja, no lo que dijo su instalador.
    #[must_use]
    pub fn puesto(self, en: &Lugar) -> bool {
        let comun = en.comun();
        match self {
            Self::VisualCpp => ["System32", "SysWOW64"].iter().all(|c| {
                super::lugar::del_mac(&comun, &format!(r"C:\Windows\{c}\msvcp140.dll")).is_some()
            }),
            Self::DirectX => {
                super::lugar::del_mac(&comun, r"C:\Windows\System32\d3dx9_43.dll").is_some()
            }
            Self::Net(v) => std::fs::read_dir(
                comun.join("Program Files/dotnet/shared/Microsoft.WindowsDesktop.App"),
            )
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| {
                e.file_name()
                    .to_string_lossy()
                    .split('.')
                    .next()
                    .is_some_and(|n| n == v.to_string())
            }),
        }
    }
}

/// El .NET que pide un juego: lo dice un archivo suyo, `juego.runtimeconfig.json`.
#[must_use]
pub fn net_que_pide(programa: &Path) -> Option<Componente> {
    let suyo = programa.with_extension("runtimeconfig.json");
    if suyo.metadata().ok()?.len() > 1 << 20 {
        return None;
    }
    let dicho: serde_json::Value = serde_json::from_slice(&std::fs::read(suyo).ok()?).ok()?;
    let opciones = dicho.get("runtimeOptions")?;
    // Los que lo llevan dentro lo dicen con otro nombre.
    let version = opciones
        .get("framework")
        .or_else(|| opciones.get("frameworks")?.get(0))?
        .get("version")?
        .as_str()?;
    version.split('.').next()?.parse().ok().map(Componente::Net)
}

/// Baja un paquete en `carpeta` y comprueba su huella. Si ya estaba, no lo vuelve a bajar; si se quedó a medias, sigue.
///
/// # Errors
/// Si no se puede bajar, y entonces se guarda lo que haya llegado; o si no es el publicado, y no queda nada.
pub async fn bajar(paquete: &Paquete, carpeta: &Path, salida: &Salida) -> Result<PathBuf> {
    let destino = carpeta.join(paquete.nombre);
    let pide = ArtefactoOficial {
        nombre: paquete.nombre.to_owned(),
        url: paquete.url.to_owned(),
        bytes: paquete.bytes,
        sha256: paquete.sha256.to_owned(),
        licencia: "de Microsoft".to_owned(),
        verificar_firma_pkg: false,
    };
    componentes::bajar(&pide, &destino, salida, &|_| {}).await?;
    Ok(destino)
}

/// Lo que cuesta un paquete como mucho.
const TOPE: Duration = Duration::from_secs(240);

/// Instala un componente en la plantilla, encerrado y sin pantalla. `bajados` son sus paquetes, en orden.
///
/// # Errors
/// Si alguno no lo firma Microsoft o al acabar no está lo que tenía que dejar.
pub fn instalar(
    motor: &dyn Motor,
    donde: &Path,
    plantilla: &Lugar,
    cual: Componente,
    bajados: &[PathBuf],
) -> Result<()> {
    plantilla.crear()?;
    // Fuera de cualquier disco: así el motor lo pone en lo común y no en el de uno.
    let sitio = plantilla.raiz().join("paquetes");
    let _ = std::fs::remove_dir_all(&sitio);
    let fin = (|| {
        for bajado in bajados {
            Lugar::traer(bajado, &sitio)?;
            let suyo = sitio.join(bajado.file_name().ok_or("No tiene nombre")?);
            let firma = motor.comprobar(donde, &suyo)?.firmante;
            if !matches!(&firma, Firmante::De(q) if q == "Microsoft Corporation" || q == ".NET") {
                return Err("Lo descargado no lo firma Microsoft: no se instala".into());
            }
            if cual == Componente::DirectX {
                directx(motor, donde, plantilla, &suyo, &sitio)?;
            } else {
                correr(
                    motor,
                    donde,
                    plantilla,
                    suyo,
                    &["/install", "/quiet", "/norestart"],
                )?;
            }
        }
        if cual.puesto(plantilla) {
            apuntar_puesto(plantilla, cual);
            Ok(())
        } else {
            Err(format!("{} no ha quedado instalado", cual.nombre()).into())
        }
    })();
    let _ = std::fs::remove_dir_all(&sitio);
    fin
}

/// Lo que se ha puesto en la plantilla, para rehacerla si se estropea.
const PUESTOS: &str = "puestos.json";

/// Lo que debería haber en la plantilla.
#[must_use]
pub fn puestos(plantilla: &Lugar) -> Vec<Componente> {
    std::fs::read(plantilla.ajustes().join(PUESTOS))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn apuntar_puesto(plantilla: &Lugar, cual: Componente) {
    let mut todos = puestos(plantilla);
    if !todos.contains(&cual) {
        todos.push(cual);
    }
    if let Ok(dicho) = serde_json::to_vec(&todos) {
        let _ = std::fs::write(plantilla.ajustes().join(PUESTOS), dicho);
    }
}

/// Rehace la plantilla desde cero con lo que tenía. Los juegos no se tocan: cada uno lleva su copia. Si algo falla,
/// se queda la que había.
///
/// # Errors
/// Si no se puede bajar o instalar algo.
pub fn rehacer(
    motor: &dyn Motor,
    donde: &Path,
    plantilla: &Lugar,
    bajar: &dyn Fn(&Paquete) -> std::result::Result<PathBuf, String>,
) -> Result<()> {
    let todos = puestos(plantilla);
    if todos.is_empty() {
        return Ok(());
    }
    let aparte = plantilla.raiz().with_file_name(".plantilla-anterior");
    let _ = std::fs::remove_dir_all(&aparte);
    std::fs::rename(plantilla.raiz(), &aparte)?;
    let fin = todos.into_iter().try_for_each(|c| {
        let bajados = c
            .paquetes()
            .iter()
            .map(bajar)
            .collect::<std::result::Result<Vec<_>, String>>()?;
        instalar(motor, donde, plantilla, c, &bajados)
    });
    if fin.is_err() {
        let _ = std::fs::remove_dir_all(plantilla.raiz());
        std::fs::rename(&aparte, plantilla.raiz())?;
    } else {
        let _ = std::fs::remove_dir_all(&aparte);
    }
    fin
}

/// DirectX viene en un archivo que solo se abre: lo que instala está dentro.
fn directx(
    motor: &dyn Motor,
    donde: &Path,
    plantilla: &Lugar,
    paquete: &Path,
    sitio: &Path,
) -> Result<()> {
    correr(
        motor,
        donde,
        plantilla,
        paquete.to_owned(),
        &["/Q", "/C", r"/T:C:\directx"],
    )?;
    let dentro = archivos(&plantilla.contenedores(), 4)
        .into_iter()
        .find(|r| extension(r) == "exe" && super::que_es::nombre(r) == "dxsetup")
        .ok_or("DirectX no se ha podido abrir")?;
    let carpeta = dentro.parent().ok_or("DirectX no se ha podido abrir")?;
    let fuera = sitio.join("directx");
    std::fs::rename(carpeta, &fuera)?;
    let suyo = fuera.join(dentro.file_name().unwrap_or_default());
    correr(motor, donde, plantilla, suyo, &["/silent"])
}

/// Espera a que acabe. Los hay que se quedan sin salir con todo puesto: por eso manda lo que dejan.
fn correr(
    motor: &dyn Motor,
    donde: &Path,
    plantilla: &Lugar,
    ruta: PathBuf,
    argumentos: &[&str],
) -> Result<()> {
    let cual = Instalador {
        ruta,
        hecho: Hecho::Otro,
    };
    let como = Como {
        pantalla: Pantalla::Cerrada,
        argumentos: argumentos.iter().map(|a| (*a).to_owned()).collect(),
        ..Como::default()
    };
    let mut marcha: Marcha = motor.instalar(donde, plantilla, &cual, &como)?;
    while marcha.desde.elapsed() < TOPE {
        if motor.verificar(plantilla, &mut marcha).salida.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    motor.parar(&mut marcha);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::componentes::pruebas::servidor_con_range;

    #[test]
    fn se_sabe_de_que_paquete_es_cada_biblioteca() {
        for (dll, de) in [
            ("MSVCP140.dll", Some(Componente::VisualCpp)),
            ("vcruntime140_1.dll", Some(Componente::VisualCpp)),
            ("d3dx9_43.dll", Some(Componente::DirectX)),
            ("D3DCOMPILER_43.dll", Some(Componente::DirectX)),
            ("msvcp120.dll", None),
            ("msvcp90.dll", None),
            ("faro.dll", None),
        ] {
            assert_eq!(Componente::de_biblioteca(dll), de, "{dll}");
        }
    }

    #[test]
    fn el_net_lo_dice_el_juego() {
        let b = std::env::temp_dir().join(format!("undaload-net-{}", std::process::id()));
        std::fs::create_dir_all(&b).expect("carpeta");
        let exe = b.join("faro.exe");
        assert_eq!(net_que_pide(&exe), None);
        let con = |texto: &str| {
            std::fs::write(b.join("faro.runtimeconfig.json"), texto).expect("escribir");
            net_que_pide(&exe)
        };
        let uno = r#"{"runtimeOptions":{"framework":{"name":"Microsoft.WindowsDesktop.App","version":"8.0.0"}}}"#;
        assert_eq!(con(uno), Some(Componente::Net(8)));
        let varios = r#"{"runtimeOptions":{"frameworks":[{"name":"a","version":"6.0.1"},{"name":"b","version":"6.0.1"}]}}"#;
        assert_eq!(con(varios), Some(Componente::Net(6)));
        // Lo lleva dentro: no hace falta ponerlo.
        assert_eq!(
            con(r#"{"runtimeOptions":{"includedFrameworks":[{"name":"a","version":"8.0.1"}]}}"#),
            None
        );
        assert_eq!(con("roto"), None);
        let _ = std::fs::remove_dir_all(b);
    }

    #[test]
    fn todo_lo_que_se_baja_es_de_microsoft_y_con_huella() {
        let todos = [Componente::VisualCpp, Componente::DirectX]
            .into_iter()
            .chain([6, 8, 9, 10].map(Componente::Net));
        for p in todos.flat_map(|c| c.paquetes()) {
            let servidor = p.url.split('/').nth(2).expect("servidor");
            assert!(
                p.url.starts_with("https://") && servidor.ends_with(".microsoft.com"),
                "{}",
                p.url
            );
            assert!(p.sha256.len() == 64 && p.bytes > 0 && p.url.ends_with(p.nombre));
        }
        assert!(Componente::Net(7).paquetes().is_empty());
    }
    #[tokio::test]
    async fn si_se_corta_sigue_por_donde_iba() {
        let b = std::env::temp_dir().join(format!("undaload-comun-{}", std::process::id()));
        let datos: Vec<u8> = (0..60_000_u32).map(|n| (n % 251) as u8).collect();
        let (url, llamadas) = servidor_con_range(datos.clone(), None);
        let paquete = Paquete {
            url: url.leak(),
            nombre: "faro.exe",
            sha256: crate::hash::sha256_bytes(&datos).leak(),
            bytes: datos.len() as u64,
        };
        // Lo que dejó la vez anterior, con la app cerrada a mitad.
        std::fs::create_dir_all(&b).expect("carpeta");
        std::fs::write(b.join("faro.exe.parcial"), &datos[..25_000]).expect("a medias");
        let puesto = bajar(&paquete, &b, &Salida::default())
            .await
            .expect("sigue");
        assert_eq!(std::fs::read(&puesto).expect("leer"), datos);
        let veces = || llamadas.load(std::sync::atomic::Ordering::SeqCst);
        assert_eq!((veces(), b.join("faro.exe.parcial").exists()), (1, false));
        bajar(&paquete, &b, &Salida::default())
            .await
            .expect("ya estaba");
        assert_eq!(veces(), 1, "lo que ya está no se vuelve a pedir");
        let _ = std::fs::remove_dir_all(b);
    }
}
