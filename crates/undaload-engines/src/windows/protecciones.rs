//! Protecciones contra trampas que van dentro del núcleo de Windows. Aquí no lo hay, así que no cargan: se dice antes
//! de instalar nada. No se saltan ni se finge que están.

use std::path::Path;

use super::mast::Regla;
use super::que_es::{archivos, extension};

/// Lo que se puede esperar de un juego por su protección.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Proteccion {
    /// No trae ninguna que se conozca.
    Ninguna,
    /// No puede ser: cuál es, si se sabe.
    Imposible(Option<&'static str>),
    /// Solo a solas y sin conexión, sin su protección, y porque la persona lo elija.
    SoloSinConexion,
}

/// Con qué archivos viene cada una, en minúsculas.
const CONOCIDAS: [(&str, &[&str]); 9] = [
    (
        "Easy Anti-Cheat",
        &[
            "easyanticheat.exe",
            "easyanticheat_setup.exe",
            "easyanticheat_eos_setup.exe",
            "easyanticheat.sys",
            "start_protected_game.exe",
        ],
    ),
    (
        "BattlEye",
        &["beservice.exe", "beservice_x64.exe", "bedaisy.sys"],
    ),
    ("Vanguard", &["vgk.sys", "vgc.exe"]),
    (
        "nProtect GameGuard",
        &["gameguard.des", "gamemon.des", "gamemon64.des"],
    ),
    ("XIGNCODE3", &["x3.xem", "xigncode.xem", "xhunter1.sys"]),
    ("Ricochet", &["randgrid.sys"]),
    (
        "Anti-Cheat Expert",
        &["ace-base.sys", "ace-boot.sys", "sguard64.exe"],
    ),
    (
        "EA Javelin",
        &[
            "eaanticheat.gameservicelauncher.exe",
            "eaanticheat.installer.exe",
        ],
    ),
    (
        "mhyprot",
        &["mhyprot2.sys", "mhyprot3.sys", "hoyokprotect.sys"],
    ),
];

/// La regla del motor que habla de este juego.
#[must_use]
pub fn regla<'a>(carpeta: &Path, titulo: &str, reglas: &'a [Regla]) -> Option<&'a Regla> {
    let nombres = nombres(carpeta);
    reglas.iter().find(|r| r.es_de(&nombres, titulo))
}

fn nombres(carpeta: &Path) -> Vec<String> {
    archivos(carpeta, 8)
        .iter()
        .filter_map(|r| Some(r.file_name()?.to_string_lossy().to_lowercase()))
        .collect()
}

/// Lo que dicen los archivos de un juego y las reglas del motor. Las reglas mandan: alguien lo ha probado.
#[must_use]
pub fn mirar(carpeta: &Path, titulo: &str, reglas: &[Regla]) -> Proteccion {
    let nombres = nombres(carpeta);
    let hallada = CONOCIDAS
        .iter()
        .find(|(_, suyos)| nombres.iter().any(|n| suyos.contains(&n.as_str())))
        .map(|(cual, _)| *cual);
    let suya = reglas.iter().find(|r| r.es_de(&nombres, titulo));
    match suya {
        Some(r) if r.proteccion => Proteccion::Imposible(hallada),
        Some(r) if r.sin_conexion => Proteccion::SoloSinConexion,
        _ => match hallada {
            Some(cual) => Proteccion::Imposible(Some(cual)),
            // Un controlador al lado de un juego es una de estas, aunque no se conozca su nombre.
            None if archivos(carpeta, 8)
                .iter()
                .any(|r| extension(r) == "sys" && es_controlador(r)) =>
            {
                Proteccion::Imposible(None)
            }
            None => Proteccion::Ninguna,
        },
    }
}

fn es_controlador(ruta: &Path) -> bool {
    use super::pe::{Clase, Ejecutable, leer};
    matches!(leer(ruta), Some(Ejecutable::Pe(c)) if c.clase == Clase::Controlador)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::windows::pe::de_mentira;

    fn con(nombre: &str, que: &[(&str, &[u8])]) -> std::path::PathBuf {
        let b =
            std::env::temp_dir().join(format!("undaload-protege-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        for (ruta, datos) in que {
            let r = b.join(ruta);
            std::fs::create_dir_all(r.parent().expect("padre")).expect("carpeta");
            std::fs::write(r, datos).expect("escribir");
        }
        b
    }

    fn regla(nombre: &str, programa: &str, sin_conexion: bool) -> Regla {
        Regla {
            nombre: nombre.into(),
            programas: vec![programa.into()],
            sin_conexion,
            proteccion: !sin_conexion,
            ..Regla::default()
        }
    }

    #[test]
    fn lo_que_necesita_el_nucleo_se_dice_antes() {
        let b = con(
            "eac",
            &[
                ("faro.exe", b"x"),
                ("EasyAntiCheat/EasyAntiCheat_EOS_Setup.exe", b"x"),
            ],
        );
        assert_eq!(
            mirar(&b, "Faro", &[]),
            Proteccion::Imposible(Some("Easy Anti-Cheat"))
        );
        // Alguien ha visto que ese juego va a solas: es otra cosa, y la elige la persona.
        let solo = [regla("Faro", "start_protected_game.exe", true)];
        assert_eq!(mirar(&b, "FARO", &solo), Proteccion::SoloSinConexion);
        let no = [regla("Otro", "faro.exe", false)];
        assert_eq!(
            mirar(&b, "", &no),
            Proteccion::Imposible(Some("Easy Anti-Cheat"))
        );
        let _ = std::fs::remove_dir_all(b);
    }

    #[test]
    fn un_controlador_sin_nombre_conocido_tambien() {
        let b = con(
            "sys",
            &[("faro.exe", b"x"), ("raro.sys", &de_mentira(0x8664, 1))],
        );
        assert_eq!(mirar(&b, "Faro", &[]), Proteccion::Imposible(None));
        let _ = std::fs::remove_dir_all(b);
        // Un archivo de datos con esa extensión no lo es.
        let b = con("datos", &[("faro.exe", b"x"), ("mapa.sys", b"datos")]);
        assert_eq!(mirar(&b, "Faro", &[]), Proteccion::Ninguna);
        let _ = std::fs::remove_dir_all(b);
    }
}
