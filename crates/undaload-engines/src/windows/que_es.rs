//! Qué se ha bajado: un programa suelto, un instalador, un comprimido o un disco. Lo dice lo que lleva dentro, no solo
//! su nombre.

use std::fs::File;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use super::pe::{self, Clase, Ejecutable};
use crate::descomprimir;

/// Con qué está hecho un instalador: de eso depende cómo se le pide que no pregunte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hecho {
    /// Nullsoft.
    Nsis,
    /// Inno Setup, el de GOG y muchos otros.
    Inno,
    /// Un paquete de Windows Installer.
    Msi,
    /// Otro: lo sigue la persona.
    Otro,
}

impl Hecho {
    /// Lo que hay que decirle para que no pregunte; nada si no se sabe.
    #[must_use]
    pub fn callado(self) -> Option<&'static [&'static str]> {
        match self {
            Self::Nsis => Some(&["/S"]),
            Self::Inno => Some(&[
                "/VERYSILENT",
                "/SUPPRESSMSGBOXES",
                "/NORESTART",
                "/NOCANCEL",
                "/SP-",
            ]),
            Self::Msi => Some(&["/qn"]),
            Self::Otro => None,
        }
    }
}

/// Un instalador, y con qué está hecho.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instalador {
    pub ruta: PathBuf,
    pub hecho: Hecho,
}

/// Lo que resulta ser algo bajado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QueEs {
    /// Un programa que se abre tal cual. Se lleva con todo lo que tenga en su carpeta.
    Programa(PathBuf),
    Instalador(Instalador),
    /// Un comprimido, entero o por partes: por cuál se empieza.
    Comprimido(PathBuf),
    /// Un disco.
    Disco(PathBuf),
    /// Una carpeta que ya trae el juego.
    Carpeta(PathBuf),
    /// No es de Windows, o no se sabe abrir.
    Nada,
    /// Es de Windows y no puede ser.
    Imposible(Imposible),
}

/// Lo que no puede ser por lo que es.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Imposible {
    /// De Windows de 16 bits o de DOS.
    DeAntes,
    /// Un controlador.
    Controlador,
}

/// Lo que se lee de un ejecutable para saber con qué está hecho: el aviso va al principio.
const SE_LEE: u64 = 4 << 20;
/// Nombres de lo que instala.
const DE_INSTALAR: [&str; 4] = ["setup", "install", "instala", "installer"];
/// Lo que se mira en una carpeta sin entrar más.
pub(super) const TOPE: usize = 20_000;

/// Mira lo bajado. No abre comprimidos ni discos.
#[must_use]
pub fn mirar(ruta: &Path) -> QueEs {
    let Ok(datos) = ruta.symlink_metadata() else {
        return QueEs::Nada;
    };
    if datos.is_dir() {
        return carpeta(ruta);
    }
    if !datos.is_file() {
        return QueEs::Nada;
    }
    match extension(ruta).as_str() {
        "msi" => QueEs::Instalador(Instalador {
            ruta: ruta.to_owned(),
            hecho: Hecho::Msi,
        }),
        "exe" => ejecutable(ruta),
        "iso" => QueEs::Disco(ruta.to_owned()),
        _ if descomprimir::es_comprimido(ruta) => QueEs::Comprimido(ruta.to_owned()),
        _ => QueEs::Nada,
    }
}

/// ¿Trae algo de Windows que se pueda abrir? De un comprimido o un disco se lee solo su lista.
#[must_use]
pub fn es_de_windows(ruta: &Path) -> bool {
    match mirar(ruta) {
        QueEs::Programa(_) | QueEs::Instalador(_) | QueEs::Carpeta(_) | QueEs::Imposible(_) => true,
        QueEs::Comprimido(r) | QueEs::Disco(r) => crate::contenido::mirar(&r).is_ok_and(|hay| {
            lo_dice_su_lista(hay.iter().filter(|e| !e.carpeta).map(|e| e.nombre.as_str()))
        }),
        QueEs::Nada => false,
    }
}

fn lo_dice_su_lista<'a>(nombres: impl Iterator<Item = &'a str>) -> bool {
    let (mut windows, mut otro) = (false, false);
    for n in nombres {
        let n = n.to_lowercase().replace('\\', "/");
        let fin = |f: &str| n.ends_with(f);
        // Hay programas de Mac y de Linux que llevan dentro alguno de Windows, y el propio Windows es un sistema.
        otro |= n.contains(".app/contents/")
            || fin("sources/install.wim")
            || fin("sources/install.esd")
            || n.contains("casper/")
            || n.contains("isolinux/");
        windows |= fin(".exe") || fin(".msi") || fin(".iso");
    }
    windows && !otro
}

fn ejecutable(ruta: &Path) -> QueEs {
    match pe::leer(ruta) {
        None => QueEs::Nada,
        Some(Ejecutable::DeAntes) => QueEs::Imposible(Imposible::DeAntes),
        Some(Ejecutable::Pe(c)) if c.clase == Clase::Controlador => {
            QueEs::Imposible(Imposible::Controlador)
        }
        Some(Ejecutable::Pe(c)) if c.biblioteca => QueEs::Nada,
        Some(Ejecutable::Pe(_)) => match de_instalar(ruta) {
            Some(hecho) => QueEs::Instalador(Instalador {
                ruta: ruta.to_owned(),
                hecho,
            }),
            None => QueEs::Programa(ruta.to_owned()),
        },
    }
}

/// Con qué está hecho, si es un instalador.
fn de_instalar(ruta: &Path) -> Option<Hecho> {
    let mut principio = Vec::new();
    File::open(ruta)
        .and_then(|a| a.take(SE_LEE).read_to_end(&mut principio))
        .ok()?;
    let lleva = |que: &[u8]| principio.windows(que.len()).any(|v| v == que);
    if lleva(b"Nullsoft.NSIS") || lleva(b"NullsoftInst") {
        return Some(Hecho::Nsis);
    }
    if lleva(b"Inno Setup") || lleva(b"JR.Inno.Setup") {
        return Some(Hecho::Inno);
    }
    let nombre = nombre(ruta);
    DE_INSTALAR
        .iter()
        .any(|p| nombre.contains(p))
        .then_some(Hecho::Otro)
}

/// Lo que trae una carpeta bajada: un instalador, un comprimido, un disco o el juego.
fn carpeta(ruta: &Path) -> QueEs {
    let archivos = archivos(ruta, 6);
    let arriba: Vec<&PathBuf> = archivos
        .iter()
        .filter(|a| a.parent() == Some(ruta))
        .collect();
    let instaladores: Vec<Instalador> = arriba
        .iter()
        .filter(|a| ["exe", "msi"].contains(&extension(a).as_str()))
        .filter_map(|a| match mirar(a) {
            QueEs::Instalador(i) => Some(i),
            _ => None,
        })
        .collect();
    let programas = super::elegir::candidatos(ruta, "").len();
    // Los juegos ya instalados traen a veces lo de Microsoft al lado: eso no instala el juego.
    if let Some(i) = instaladores
        .iter()
        .filter(|i| !es_de_apoyo(&nombre(&i.ruta)))
        .max_by_key(|i| i.ruta.metadata().map_or(0, |m| m.len()))
        && (programas == 0 || instaladores.len() == 1 && programas <= 1)
    {
        return QueEs::Instalador(i.clone());
    }
    if programas > 0 {
        return QueEs::Carpeta(ruta.to_owned());
    }
    if let Some(disco) = arriba.iter().find(|a| extension(a) == "iso") {
        return QueEs::Disco((*disco).clone());
    }
    match descomprimir::comprimidos(ruta).into_iter().next() {
        Some(c) => QueEs::Comprimido(c),
        None => QueEs::Nada,
    }
}

/// ¿Es de lo que acompaña a los juegos y no es el juego?
pub(super) fn es_de_apoyo(nombre: &str) -> bool {
    const DE_APOYO: [&str; 26] = [
        "unins",
        "redist",
        "vcredist",
        "vc_red",
        "dxsetup",
        "dxwebsetup",
        "directx",
        "oalinst",
        "physx",
        "dotnet",
        "windowsdesktop-runtime",
        "crash",
        "report",
        "bugsplat",
        "updater",
        "autoupdate",
        "notification_helper",
        "cefprocess",
        "subprocess",
        "helper",
        "easyanticheat",
        "beservice",
        "server",
        "editor",
        "benchmark",
        "console",
    ];
    DE_APOYO.iter().any(|p| nombre.contains(p))
}

pub(super) fn extension(ruta: &Path) -> String {
    ruta.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// El nombre, sin su extensión y en minúsculas.
pub(super) fn nombre(ruta: &Path) -> String {
    ruta.file_stem()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// Los archivos que hay dentro, sin seguir enlaces.
pub(super) fn archivos(raiz: &Path, hondo: usize) -> Vec<PathBuf> {
    let mut hallados = Vec::new();
    let mut por_mirar = vec![(raiz.to_owned(), 0)];
    while let Some((carpeta, nivel)) = por_mirar.pop() {
        for e in std::fs::read_dir(carpeta).into_iter().flatten().flatten() {
            let Ok(tipo) = e.file_type() else { continue };
            if tipo.is_dir() && nivel < hondo {
                por_mirar.push((e.path(), nivel + 1));
            } else if tipo.is_file() {
                hallados.push(e.path());
            }
            if hallados.len() >= TOPE {
                return hallados;
            }
        }
    }
    hallados.sort();
    hallados
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::windows::pe::de_mentira;

    struct Base(PathBuf);

    impl Base {
        fn nueva(nombre: &str) -> Self {
            let b = std::env::temp_dir()
                .join(format!("undaload-que-es-{nombre}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&b);
            std::fs::create_dir_all(&b).expect("carpeta");
            Self(b)
        }

        fn con(&self, ruta: &str, datos: &[u8]) -> PathBuf {
            let r = self.0.join(ruta);
            std::fs::create_dir_all(r.parent().expect("padre")).expect("carpeta");
            std::fs::write(&r, datos).expect("escribir");
            r
        }
    }

    impl Drop for Base {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn con_marca(marca: &[u8]) -> Vec<u8> {
        [de_mentira(0x014c, 2), marca.to_vec()].concat()
    }

    #[test]
    fn un_archivo_suelto() {
        let b = Base::nueva("suelto");
        let juego = b.con("juego.exe", &de_mentira(0x8664, 2));
        assert_eq!(mirar(&juego), QueEs::Programa(juego.clone()));
        for (n, datos, hecho) in [
            ("a.exe", con_marca(b"Nullsoft.NSIS.exehead"), Hecho::Nsis),
            ("b.exe", con_marca(b"Inno Setup Setup Data"), Hecho::Inno),
            ("Juego-Setup.exe", de_mentira(0x014c, 2), Hecho::Otro),
            ("c.msi", vec![1], Hecho::Msi),
        ] {
            let ruta = b.con(n, &datos);
            let es = QueEs::Instalador(Instalador {
                ruta: ruta.clone(),
                hecho,
            });
            assert_eq!(mirar(&ruta), es, "{n}");
        }
        let disco = b.con("juego.iso", b"x");
        assert_eq!(mirar(&disco), QueEs::Disco(disco.clone()));
        let zip = b.con("juego.zip", b"PK");
        assert_eq!(mirar(&zip), QueEs::Comprimido(zip.clone()));
        assert_eq!(mirar(&b.con("leeme.txt", b"instalame")), QueEs::Nada);
        // Que se llame como un programa no lo hace uno.
        assert_eq!(mirar(&b.con("falso.exe", b"hola")), QueEs::Nada);
    }

    #[test]
    fn por_su_lista_se_sabe_si_es_de_windows() {
        let de = |n: &[&str]| lo_dice_su_lista(n.iter().copied());
        assert!(de(&["juego/juego.exe", "juego/datos.pak"]) && de(&["JUEGO.ISO", "juego.nfo"]));
        assert!(!de(&["Juego.app/Contents/MacOS/juego", "extra/abre.exe"]));
        assert!(
            !de(&["setup.exe", "sources/install.wim"]),
            "es Windows entero"
        );
        assert!(!de(&["leeme.txt"]));
    }

    #[test]
    fn lo_que_no_puede_ser_se_dice() {
        let b = Base::nueva("imposible");
        let sys = b.con("driver.exe", &de_mentira(0x8664, 1));
        assert_eq!(mirar(&sys), QueEs::Imposible(Imposible::Controlador));
        let mut viejo = de_mentira(0x014c, 2);
        viejo[0x80..0x84].copy_from_slice(b"NE\0\0");
        assert_eq!(
            mirar(&b.con("viejo.exe", &viejo)),
            QueEs::Imposible(Imposible::DeAntes)
        );
    }

    #[test]
    fn una_carpeta_con_el_juego_no_se_confunde_con_lo_que_lleva_al_lado() {
        let b = Base::nueva("carpeta");
        b.con("juego/juego.exe", &de_mentira(0x8664, 2));
        b.con("juego/_Redist/vc_redist.x64.exe", &de_mentira(0x014c, 2));
        b.con("juego/vcredist_setup.exe", &de_mentira(0x014c, 2));
        let suya = b.0.join("juego");
        assert_eq!(mirar(&suya), QueEs::Carpeta(suya.clone()));

        let gog = b.con("gog/setup_juego_1.0.exe", &con_marca(b"Inno Setup"));
        b.con("gog/setup_juego_1.0-1.bin", &[0; 64]);
        assert!(matches!(mirar(&b.0.join("gog")), QueEs::Instalador(i) if i.ruta == gog));

        let iso = b.con("disco/juego.iso", b"x");
        b.con("disco/juego.nfo", b"abre crack.exe");
        assert_eq!(mirar(&b.0.join("disco")), QueEs::Disco(iso));
        b.con("partes/j.part2.rar", b"x");
        let primera = b.con("partes/j.part1.rar", b"x");
        assert_eq!(mirar(&b.0.join("partes")), QueEs::Comprimido(primera));
        b.con("fotos/a.jpg", b"x");
        assert_eq!(mirar(&b.0.join("fotos")), QueEs::Nada);
    }
}
