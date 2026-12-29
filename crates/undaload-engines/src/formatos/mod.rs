//! Qué es cada archivo, con palabras: por su extensión y, si no la tiene o miente, por lo que lleva dentro.
//!
//! Los datos están en `tabla.txt` y `programas.txt`. De todo se dice qué es, si abrirlo tiene riesgo, con qué
//! se abre y qué se puede hacer con ello: ninguna descarga acaba en «no se puede abrir».

use std::collections::HashMap;
use std::path::Path;
use std::sync::LazyLock;

mod dentro;
pub mod finder;

pub use dentro::{por_dentro, zip_sin_final};

/// A qué se parece, para saber con qué se ve.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Familia {
    Video,
    Musica,
    Imagen,
    Comic,
    Libro,
    Documento,
    Comprimido,
    /// Al abrirlo puede ejecutar código.
    Programa,
    Modelo,
    /// La app no lo enseña.
    Otro,
}

/// Lo que pasa al abrirlo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AlAbrir {
    /// Nada: solo se lee.
    Lee,
    /// Ejecuta código.
    Ejecuta,
    /// Puede llevar macros.
    Macros,
    /// Cambia algo en el Mac: añade contactos, ajustes o una conexión.
    Ajustes,
    /// Lleva claves de la persona.
    Secreto,
}

impl AlAbrir {
    /// Para la persona.
    #[must_use]
    pub fn dicho(self) -> &'static str {
        match self {
            Self::Lee => "Abrirlo no ejecuta nada",
            Self::Ejecuta => "Abrirlo es ejecutar un programa",
            Self::Macros => "Puede llevar macros, que son programas",
            Self::Ajustes => "Al abrirlo cambia o añade algo en tu Mac",
            Self::Secreto => "Lleva claves",
        }
    }

    /// Qué hacer con eso, si hay que hacer algo.
    #[must_use]
    pub fn consejo(self) -> Option<&'static str> {
        match self {
            Self::Lee => None,
            Self::Ejecuta => Some("Hazlo solo si te fías de quien lo hizo"),
            Self::Macros => Some("Ábrelo con ellas apagadas"),
            Self::Ajustes => Some("Mira de quién viene antes de aceptarlo"),
            Self::Secreto => Some("No lo compartas"),
        }
    }
}

/// Para qué se hizo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sistema {
    Todos,
    Mac,
    Windows,
    Linux,
    Android,
    Ios,
    Consola,
}

impl Sistema {
    /// Cómo se llama, si lo que hay es de otro sistema y no sirve en este Mac.
    #[must_use]
    pub fn ajeno(self) -> Option<&'static str> {
        match self {
            Self::Windows => Some("Windows"),
            Self::Linux => Some("Linux"),
            Self::Android => Some("Android"),
            Self::Ios => Some("iPhone"),
            Self::Todos | Self::Mac | Self::Consola => None,
        }
    }
}

/// Un programa libre o gratuito que abre algo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Programa {
    pub nombre: &'static str,
    /// Para qué sirve.
    pub para: &'static str,
    /// Homebrew publica su huella: se puede instalar desde aquí, comprobado.
    pub con_huella: bool,
    pub pagina: &'static str,
}

/// Quién lo convierte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quien {
    /// La propia app.
    Aqui,
    /// El primero de sus programas.
    Programa,
}

/// Lo que se sabe de una clase de archivos.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Formato {
    pub familia: Familia,
    /// Qué es: «Foto en bruto de una cámara».
    pub que: &'static str,
    pub al_abrir: AlAbrir,
    pub sistema: Sistema,
    pub programas: Vec<Programa>,
    /// A qué se puede pasar, y quién lo hace.
    pub se_pasa_a: Option<(Quien, &'static str)>,
    /// Lo que conviene saber además.
    pub nota: Option<&'static str>,
}

/// Lo siguiente que se puede hacer con algo. Siempre hay uno.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Paso {
    /// Verlo aquí.
    Verlo,
    /// Descomprimirlo.
    Descomprimir,
    /// Buscar e instalar lo que lo abre, con la huella comprobada.
    Instalar(Programa),
    /// Ir a la página del programa que lo abre.
    IrAPor(Programa),
    /// Buscar lo mismo hecho para Mac.
    BuscarParaMac,
    /// Lo que dice su nota: no hay nada que instalar.
    Leer(&'static str),
    /// Abrirlo con lo que macOS tenga.
    ConMacos,
}

impl Formato {
    /// Lo primero que conviene hacer.
    #[must_use]
    pub fn siguiente(&self) -> Paso {
        if self.familia == Familia::Programa && self.sistema.ajeno().is_some() {
            return Paso::BuscarParaMac;
        }
        match self.familia {
            Familia::Comprimido => return Paso::Descomprimir,
            Familia::Programa | Familia::Modelo | Familia::Otro => {}
            _ => return Paso::Verlo,
        }
        match (self.programas.first(), self.nota) {
            (Some(p), _) if p.con_huella => Paso::Instalar(*p),
            (Some(p), _) => Paso::IrAPor(*p),
            (None, Some(nota)) => Paso::Leer(nota),
            (None, None) => Paso::ConMacos,
        }
    }
}

const TABLA: &str = include_str!("tabla.txt");
const PROGRAMAS: &str = include_str!("programas.txt");

fn lineas(texto: &'static str) -> impl Iterator<Item = Vec<&'static str>> {
    texto
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| l.split(';').map(str::trim).collect())
}

fn programas() -> HashMap<&'static str, Programa> {
    lineas(PROGRAMAS)
        .filter_map(|c| {
            let [clave, nombre, para, homebrew, pagina] = c[..] else {
                return None;
            };
            let suyo = Programa {
                nombre,
                para,
                con_huella: !homebrew.is_empty(),
                pagina,
            };
            Some((clave, suyo))
        })
        .collect()
}

/// Lo que dice una línea de la tabla, con sus extensiones.
fn formato(
    campos: &[&'static str],
    programas: &HashMap<&'static str, Programa>,
) -> Option<(Vec<&'static str>, Formato)> {
    let [
        extensiones,
        familia,
        que,
        al_abrir,
        sistema,
        suyos,
        pasa,
        nota,
    ] = campos[..]
    else {
        return None;
    };
    let familia = match familia {
        "video" => Familia::Video,
        "musica" => Familia::Musica,
        "imagen" => Familia::Imagen,
        "comic" => Familia::Comic,
        "libro" => Familia::Libro,
        "documento" => Familia::Documento,
        "comprimido" => Familia::Comprimido,
        "programa" => Familia::Programa,
        "modelo" => Familia::Modelo,
        "otro" => Familia::Otro,
        _ => return None,
    };
    let al_abrir = match al_abrir {
        "lee" => AlAbrir::Lee,
        "ejecuta" => AlAbrir::Ejecuta,
        "macros" => AlAbrir::Macros,
        "ajustes" => AlAbrir::Ajustes,
        "secreto" => AlAbrir::Secreto,
        _ => return None,
    };
    let sistema = match sistema {
        "todos" => Sistema::Todos,
        "mac" => Sistema::Mac,
        "windows" => Sistema::Windows,
        "linux" => Sistema::Linux,
        "android" => Sistema::Android,
        "ios" => Sistema::Ios,
        "consola" => Sistema::Consola,
        _ => return None,
    };
    let programas = suyos
        .split(',')
        .filter(|p| !p.is_empty())
        .map(|p| programas.get(p).copied())
        .collect::<Option<Vec<_>>>()?;
    let se_pasa_a = match pasa.split_once(':') {
        Some(("aquí", a)) => Some((Quien::Aqui, a)),
        Some(("con", a)) => Some((Quien::Programa, a)),
        Some(_) => return None,
        None if pasa.is_empty() => None,
        None => return None,
    };
    Some((
        extensiones.split_whitespace().collect(),
        Formato {
            familia,
            que,
            al_abrir,
            sistema,
            programas,
            se_pasa_a,
            nota: (!nota.is_empty()).then_some(nota),
        },
    ))
}

static TODOS: LazyLock<HashMap<&'static str, Formato>> = LazyLock::new(|| {
    let programas = programas();
    lineas(TABLA)
        .filter_map(|campos| formato(&campos, &programas))
        .flat_map(|(extensiones, suyo)| extensiones.into_iter().map(move |e| (e, suyo.clone())))
        .collect()
});

/// Lo que se sabe de una extensión, sin su punto.
#[must_use]
pub fn de_extension(extension: &str) -> Option<&'static Formato> {
    TODOS.get(extension.to_ascii_lowercase().as_str())
}

/// ¿Es de una de esas familias? Con la extensión sola, sin su punto.
#[must_use]
pub fn es(extension: &str, familias: &[Familia]) -> bool {
    de_extension(extension).is_some_and(|f| familias.contains(&f.familia))
}

/// Se mira, más que leerse: una pieza en tres dimensiones, un mapa o un plano.
#[must_use]
pub fn se_mira(extension: &str) -> bool {
    const SUYAS: [&str; 31] = [
        "stl", "3mf", "obj", "ply", "off", "dae", "usdz", "usd", "usda", "usdc", "abc", "glb",
        "gltf", "fbx", "vrm", "pmx", "x3d", "wrl", "lwo", "vox", "blend", "blend1", "dxf", "dwg",
        "gpx", "kml", "kmz", "tcx", "shp", "geojson", "key",
    ];
    SUYAS.iter().any(|s| extension.eq_ignore_ascii_case(s))
}

/// Lo que se sabe de un archivo por su nombre.
#[must_use]
pub fn de(ruta: &Path) -> Option<&'static Formato> {
    de_extension(ruta.extension()?.to_str()?)
}

/// Todas las extensiones que se conocen.
pub fn extensiones() -> impl Iterator<Item = &'static str> {
    TODOS.keys().copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_tabla_se_entiende_entera_y_no_repite_ninguna() {
        let programas = programas();
        assert_eq!(programas.len(), lineas(PROGRAMAS).count());
        let mut vistas = HashMap::new();
        for campos in lineas(TABLA) {
            let (extensiones, _) = formato(&campos, &programas)
                .unwrap_or_else(|| panic!("no se entiende: {campos:?}"));
            for e in extensiones {
                assert_eq!(e, e.to_lowercase());
                assert_eq!(vistas.insert(e, ()), None, "«{e}» está dos veces");
            }
        }
        assert!(vistas.len() >= 400, "solo hay {}", vistas.len());
        // Los que no abre nadie de la lista sobran.
        for clave in programas.keys() {
            assert!(
                lineas(TABLA).any(|c| c[5].split(',').any(|p| p == *clave)),
                "{clave} no abre nada"
            );
        }
        for p in programas.values() {
            assert!(p.pagina.starts_with("https://"), "{p:?}");
        }
    }

    #[test]
    fn ninguna_se_queda_sin_nombre_ni_sin_siguiente_paso() {
        for e in extensiones() {
            let f = de_extension(e).expect("está");
            assert!(f.que.chars().count() > 3, "{e}");
            assert!(f.que.chars().next().is_some_and(char::is_uppercase), "{e}");
            // De lo que no se ve aquí hay programa, o se dice qué hacer con ello.
            if f.familia == Familia::Otro {
                assert!(
                    !matches!(f.siguiente(), Paso::ConMacos) || f.al_abrir == AlAbrir::Ejecuta,
                    "{e}: {f:?}"
                );
            }
            if let Some((Quien::Programa, _)) = f.se_pasa_a {
                assert!(!f.programas.is_empty(), "{e}: ¿con qué se pasa?");
            }
        }
        let paso = |e| de_extension(e).expect("está").siguiente();
        assert_eq!(paso("exe"), Paso::BuscarParaMac);
        assert_eq!(paso("apk"), Paso::BuscarParaMac);
        assert_eq!(paso("rar"), Paso::Descomprimir);
        assert_eq!(paso("mkv"), Paso::Verlo);
        assert_eq!(paso("kra"), Paso::Verlo);
        assert_eq!(paso("dwg"), Paso::Verlo);
        assert!(matches!(paso("abr"), Paso::Instalar(p) if p.nombre == "Krita"));
        assert!(matches!(paso("dwf"), Paso::IrAPor(p) if p.nombre == "LibreCAD"));
        assert!(matches!(paso("crdownload"), Paso::Leer(_)));
    }

    /// La seguridad la pone la política, y la tabla no puede contar otra cosa.
    #[test]
    fn lo_que_se_dice_del_riesgo_cuadra_con_lo_que_se_analiza() {
        use crate::politica::TipoArchivo;
        let mal: Vec<String> = extensiones()
            .filter_map(|e| {
                let f = de_extension(e)?;
                // Un trozo se conoce también por de qué es. «.669», suelto, es una canción.
                let de = if f.familia == Familia::Comprimido {
                    "a.7z"
                } else {
                    "a"
                };
                let tipo = TipoArchivo::de(Path::new(&format!("{de}.{e}")));
                let cuadra = tipo.alto_riesgo() == (f.familia == Familia::Programa)
                    && tipo.scan_miembros() == (f.familia == Familia::Comprimido)
                    && !(tipo.alto_riesgo() && f.al_abrir == AlAbrir::Lee);
                (!cuadra).then(|| format!("{e}: {tipo:?} y {:?}", f.familia))
            })
            .collect();
        assert!(mal.is_empty(), "{mal:#?}");
    }
}
