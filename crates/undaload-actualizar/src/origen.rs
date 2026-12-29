//! De dónde salen las versiones y a quién se cree. La confianza está en las claves que lleva la app: el
//! sitio solo guarda archivos, y si alguien lo asalta no puede colar nada.

/// Repositorio de GitHub donde se publican las versiones, como `cuenta/repositorio`. Es el único sitio
/// donde se dice. Vacío, la app no busca versiones nuevas y lo cuenta en Ajustes.
pub const REPOSITORIO: &str = "SwonDev/Undaload";

/// Identificador de la app. Va dentro de lo firmado: la versión de otra app no vale.
pub const APLICACION: &str = "es.undaload.app";
/// Qué se publica. También va firmado: con las mismas claves, la de otra copia no vale.
pub const PIEZA: &str = "app";
/// Lo que tiene que decir de sí mismo el paquete, en `UndaloadCopia` de su `Info.plist`. La publicada no dice nada.
pub const MARCA: Option<&str> = None;
/// Canal único.
pub const CANAL: &str = "stable";
/// Nombre del manifiesto en cada publicación.
pub const MANIFIESTO: &str = "undaload.json";

const CLAVES: &str = include_str!("claves.txt");

/// Un sitio del que se aceptan versiones.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origen {
    /// Dirección del manifiesto de la última versión.
    pub manifiesto: String,
    /// Por donde tiene que empezar la dirección de cualquier paquete.
    pub paquetes: String,
    /// Claves públicas que valen.
    pub claves: Vec<[u8; 32]>,
    /// Identificador que tiene que llevar la app.
    pub aplicacion: String,
}

impl Origen {
    /// El de las versiones publicadas; nada si aún no se ha dicho dónde salen o con qué se firman.
    #[must_use]
    pub fn oficial() -> Option<Self> {
        Self::de(REPOSITORIO, CLAVES)
    }

    fn de(repositorio: &str, claves: &str) -> Option<Self> {
        let claves = leer_claves(claves)?;
        let (cuenta, nombre) = repositorio.split_once('/')?;
        let vale = |s: &str| {
            !s.is_empty()
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        };
        (vale(cuenta) && vale(nombre) && !claves.is_empty()).then(|| {
            let sitio = format!("https://github.com/{repositorio}/releases");
            Self {
                manifiesto: format!("{sitio}/latest/download/{MANIFIESTO}"),
                paquetes: format!("{sitio}/download/"),
                claves,
                aplicacion: APLICACION.to_owned(),
            }
        })
    }

    /// Dirección del paquete `archivo` de `version`.
    #[must_use]
    pub fn paquete(&self, version: &str, archivo: &str) -> String {
        format!("{}v{version}/{archivo}", self.paquetes)
    }
}

/// Las claves de un texto con una por línea. Con una mal escrita no vale ninguna: es preferible no
/// actualizarse a creer que hay dos claves cuando hay una.
#[must_use]
pub fn leer_claves(texto: &str) -> Option<Vec<[u8; 32]>> {
    texto
        .lines()
        .map(str::trim)
        .filter(|linea| !linea.is_empty() && !linea.starts_with('#'))
        .map(de_hexadecimal)
        .collect()
}

fn de_hexadecimal(texto: &str) -> Option<[u8; 32]> {
    let mut clave = [0; 32];
    if texto.len() != 64 || !texto.is_ascii() {
        return None;
    }
    for (i, byte) in clave.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&texto[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(clave)
}

/// Lugar de `version` en la serie: con esto una versión anterior nunca pasa por nueva, sin tener que
/// recordar nada. Solo admite `mayor.menor.parche`, con menos de mil en los dos últimos.
#[must_use]
pub fn secuencia(version: &str) -> Option<u64> {
    let mut partes = version.split('.').map(|p| {
        let limpio = !p.is_empty()
            && p.len() <= 6
            && p.bytes().all(|b| b.is_ascii_digit())
            && (p == "0" || !p.starts_with('0'));
        limpio.then(|| p.parse::<u64>().ok()).flatten()
    });
    let (mayor, menor, parche) = (partes.next()??, partes.next()??, partes.next()??);
    (partes.next().is_none() && menor < 1_000 && parche < 1_000)
        .then_some(mayor * 1_000_000 + menor * 1_000 + parche)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const CLAVE: &str = "aa00000000000000000000000000000000000000000000000000000000000001";

    #[test]
    fn sin_repositorio_o_sin_clave_no_hay_origen() {
        assert!(Origen::de("", CLAVE).is_none());
        assert!(Origen::de("cuenta/undaload", "# nada\n").is_none());
        assert!(Origen::de("cuenta/caza mar", CLAVE).is_none());
        assert!(Origen::de("cuenta/../otro", CLAVE).is_none());
        let origen = Origen::de("cuenta/undaload", CLAVE).expect("origen");
        assert_eq!(
            origen.paquete("1.2.3", "Undaload.tar.zst"),
            "https://github.com/cuenta/undaload/releases/download/v1.2.3/Undaload.tar.zst"
        );
    }

    #[test]
    fn una_clave_mal_escrita_las_invalida_todas() {
        assert_eq!(leer_claves(CLAVE).map(|c| c.len()), Some(1));
        assert_eq!(leer_claves(&format!("{CLAVE}\n{}", &CLAVE[1..])), None);
        assert_eq!(leer_claves(&format!("{CLAVE}\n{}zz", &CLAVE[2..])), None);
    }

    /// Lo que hay en el repositorio tiene que poder leerse siempre.
    #[test]
    fn las_claves_que_lleva_la_app_se_entienden() {
        let suyas = leer_claves(CLAVES).expect("se entienden");
        // Con una sola, si se pierde, nadie volvería a ponerse al día.
        assert!(suyas.len() >= 2, "hay {}", suyas.len());
        assert_ne!(suyas[0], suyas[1]);
    }

    #[test]
    fn las_versiones_van_en_orden() {
        let orden = ["0.1.0", "0.1.1", "0.2.0", "0.10.0", "1.0.0", "1.0.12"].map(secuencia);
        assert!(orden.iter().all(Option::is_some));
        assert!(orden.is_sorted());
        for mala in [
            "1",
            "1.2",
            "1.2.3.4",
            "1.2.x",
            "1.02.3",
            "1.1000.0",
            "1.2.3-beta",
            "",
            "-1.0.0",
        ] {
            assert_eq!(secuencia(mala), None, "{mala}");
        }
    }
}
