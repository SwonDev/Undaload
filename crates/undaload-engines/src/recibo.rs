//! El recibo de una descarga: de dónde salió, de quién es, con qué licencia, cuándo y qué huella
//! tiene. Se guarda con la descarga y, al terminar, también como un texto junto al archivo.

use std::io::Read as _;
use std::os::macos::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::Result;
use crate::hash::{huella_archivo, sha256_archivo};

/// Como mucho se anotan las huellas de estos archivos de una carpeta.
const ARCHIVOS: usize = 200;
const TRAS_EL_NOMBRE: &str = ".recibo.txt";
/// Así empiezan, cada uno en la lengua que tuviera la app al escribirlo.
fn es_su_primera_linea(inicio: &[u8]) -> bool {
    undaload_idioma::Idioma::TODOS.iter().any(|idioma| {
        let suya = undaload_idioma::con(*idioma, || t!("Recibo de Undaload"));
        inicio.starts_with(suya.as_bytes())
    })
}

/// Lo que se sabe de una descarga al pedirla y lo que se calcula al terminar.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Recibo {
    /// Cómo se llamaba el resultado.
    pub titulo: String,
    /// El nombre con el que se enseñaba: el de su tarjeta. Es el que lleva en Descargas y en la Biblioteca.
    pub tarjeta: Option<String>,
    /// La fuente que lo ofrecía.
    pub fuente: String,
    /// Quién lo hizo, si se dice.
    pub autor: Option<String>,
    /// Con qué licencia, si se declara.
    pub licencia: Option<String>,
    /// Lo que esa licencia deja hacer, dicho a la persona.
    pub permiso: String,
    /// Su página en la fuente.
    pub pagina: Option<String>,
    /// De dónde se pidió el archivo.
    pub archivo: Option<String>,
    /// Cuándo se pidió, en segundos Unix.
    pub fecha: i64,
    /// La huella que publica quien lo reparte.
    pub huella_publicada: Option<String>,
    /// SHA-256 de cada archivo, calculado aquí.
    pub calculadas: Vec<Calculada>,
    /// ¿Coinciden las publicadas con las de los archivos? Nada si no se publica ninguna.
    pub coincide: Option<bool>,
    /// Los archivos de un recurso que son varios; vacío si es uno.
    pub piezas: Vec<Pieza>,
    /// La carpeta que los reúne.
    pub carpeta: Option<PathBuf>,
    /// Dónde se ha escrito el texto.
    pub escrito: Option<PathBuf>,
}

/// Uno de los archivos de un recurso que se baja en varios.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pieza {
    /// El identificador de su descarga.
    pub id: String,
    /// Dónde va, relativo a la carpeta.
    pub nombre: String,
    /// De dónde se pide.
    pub url: String,
    /// La huella que publica quien lo reparte.
    pub huella: String,
}

/// La huella de un archivo.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Calculada {
    /// Nombre relativo a la descarga.
    pub nombre: String,
    /// SHA-256 en hexadecimal.
    pub sha256: String,
}

/// Dónde va el texto de lo que hay en `ruta`: al lado, nunca dentro.
#[must_use]
pub fn al_lado(ruta: &Path) -> PathBuf {
    let mut nombre = ruta.file_name().unwrap_or_default().to_os_string();
    nombre.push(TRAS_EL_NOMBRE);
    ruta.with_file_name(nombre)
}

/// ¿Es uno de los que deja Undaload? Con lo suyo al lado basta su nombre; si se ha quedado solo, lo dice su primera línea.
#[must_use]
pub fn es_de_undaload(ruta: &Path) -> bool {
    let nombre = ruta.file_name().and_then(|n| n.to_str());
    let Some(suyo) = nombre.and_then(|n| n.strip_suffix(TRAS_EL_NOMBRE)) else {
        return false;
    };
    let empieza = || {
        let mut inicio = Vec::new();
        // Leer uno que esté en iCloud lo bajaría.
        let aqui = ruta
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.st_flags() & crate::biblioteca::SF_DATALESS == 0);
        aqui && std::fs::File::open(ruta)
            .and_then(|a| a.take(64).read_to_end(&mut inicio))
            .is_ok_and(|_| es_su_primera_linea(&inicio))
    };
    ruta.with_file_name(suyo).symlink_metadata().is_ok() || empieza()
}

/// `AAAA-MM-DD` de unos segundos Unix.
fn dia(segundos: i64) -> String {
    let (año, mes, dia) = undaload_sistema::calendario::fecha(segundos.div_euclid(86_400));
    format!("{año:04}-{mes:02}-{dia:02}")
}

fn algoritmo(huella: &str) -> &'static str {
    match huella.len() {
        32 => "MD5",
        128 => "SHA-512",
        _ => "SHA-256",
    }
}

impl Recibo {
    /// Calcula las huellas de lo que hay en `ruta`, un archivo o una carpeta, y las compara con las
    /// publicadas. De un recurso de varios archivos, `ruta` es su carpeta y solo cuentan los suyos.
    ///
    /// # Errors
    /// Si no se puede leer.
    pub fn calcular(&mut self, ruta: &Path) -> Result<()> {
        if !self.piezas.is_empty() {
            let mut coincide = true;
            self.calculadas = Vec::with_capacity(self.piezas.len());
            for pieza in &self.piezas {
                let archivo = ruta.join(&pieza.nombre);
                coincide &= huella_archivo(&archivo, &pieza.huella)? == pieza.huella;
                self.calculadas.push(Calculada {
                    nombre: pieza.nombre.clone(),
                    sha256: sha256_archivo(&archivo)?,
                });
            }
            self.coincide = Some(coincide);
            return Ok(());
        }
        let mut archivos = Vec::new();
        recorrer(ruta, &mut archivos)?;
        archivos.sort();
        let uno_solo = ruta.is_file();
        self.calculadas = archivos
            .iter()
            .take(ARCHIVOS)
            .map(|a| {
                let nombre = if uno_solo {
                    a.file_name().unwrap_or_default().to_string_lossy()
                } else {
                    a.strip_prefix(ruta).unwrap_or(a).to_string_lossy()
                };
                Ok(Calculada {
                    nombre: nombre.into_owned(),
                    sha256: sha256_archivo(a)?,
                })
            })
            .collect::<Result<_>>()?;
        self.coincide = match &self.huella_publicada {
            Some(publicada) if uno_solo => Some(huella_archivo(ruta, publicada)? == *publicada),
            _ => None,
        };
        Ok(())
    }

    /// El recibo tal como se copia y se escribe.
    #[must_use]
    pub fn texto(&self) -> String {
        let mut lineas = vec![
            t!("Recibo de Undaload").to_owned(),
            String::new(),
            tf!("Qué: {}", self.titulo),
            tf!(
                "Autor: {}",
                self.autor.as_deref().unwrap_or(t!("No consta"))
            ),
            tf!(
                "Licencia: {}",
                self.licencia
                    .as_deref()
                    .unwrap_or(t!("Sin licencia declarada"))
            ),
            tf!("Permiso: {}", self.permiso),
            tf!("Fuente: {}", self.fuente),
        ];
        // Se copia, se manda y se queda al lado de lo bajado: ninguna clave de la persona va en él.
        let sin_clave = undaload_sources::secreto::sin_clave;
        if let Some(pagina) = self.pagina.as_deref().and_then(sin_clave) {
            lineas.push(tf!("Página: {pagina}"));
        }
        if let Some(archivo) = self.archivo.as_deref().and_then(sin_clave) {
            lineas.push(tf!("Archivo pedido a: {archivo}"));
        }
        lineas.push(tf!("Fecha: {}", dia(self.fecha)));
        let dicho = match self.coincide {
            Some(true) => t!(" (coincide)"),
            Some(false) => t!(" (NO COINCIDE con el archivo)"),
            None => "",
        };
        match &self.huella_publicada {
            _ if !self.piezas.is_empty() => {
                let comprobadas = match self.coincide {
                    Some(true) => t!(", todas coinciden"),
                    Some(false) => t!(", ALGUNA NO COINCIDE"),
                    None => "",
                };
                lineas.push(tf!("Huellas publicadas{comprobadas}:"));
                lineas.extend(self.piezas.iter().flat_map(|p| {
                    [
                        format!("  {} {}  {}", algoritmo(&p.huella), p.huella, p.nombre),
                        tf!("    de {}", sin_clave(&p.url).unwrap_or_default()),
                    ]
                }));
            }
            Some(h) => lineas.push(tf!("Huella publicada, {}: {h}{dicho}", algoritmo(h))),
            None => lineas.push(t!("Huella publicada: ninguna").to_owned()),
        }
        match self.calculadas.as_slice() {
            [] => {
                lineas.push(t!("Huella calculada: aún no, la descarga no ha terminado").to_owned())
            }
            [uno] => lineas.push(tf!("Huella calculada, SHA-256: {}", uno.sha256)),
            varias => {
                lineas.push(t!("Huellas calculadas, SHA-256:").to_owned());
                lineas.extend(
                    varias
                        .iter()
                        .map(|c| format!("  {}  {}", c.sha256, c.nombre)),
                );
            }
        }
        lineas.push(String::new());
        lineas.join("\n")
    }
}

/// Los archivos de una descarga, sin seguir enlaces.
fn recorrer(ruta: &Path, salida: &mut Vec<PathBuf>) -> Result<()> {
    let datos = std::fs::symlink_metadata(ruta)?;
    if datos.is_file() {
        salida.push(ruta.to_path_buf());
    } else if datos.is_dir() {
        for entrada in std::fs::read_dir(ruta)? {
            if salida.len() > ARCHIVOS {
                break;
            }
            recorrer(&entrada?.path(), salida)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_recibo_calcula_compara_y_se_lee() {
        let carpeta = std::env::temp_dir().join(format!("undaload-recibo-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        let archivo = carpeta.join("a.txt");
        std::fs::write(&archivo, b"hola").expect("escribir");
        let mut recibo = Recibo {
            titulo: "A".to_owned(),
            fuente: "Prueba".to_owned(),
            permiso: "Sin licencia declarada".to_owned(),
            fecha: 1_798_000_000,
            // MD5 de «hola».
            huella_publicada: Some("4d186321c1a7f0f354b297e8914ab240".to_owned()),
            ..Recibo::default()
        };
        recibo.calcular(&archivo).expect("calcular");
        assert_eq!(recibo.coincide, Some(true));
        let texto = recibo.texto();
        for dicho in [
            "Licencia: Sin licencia declarada",
            "Autor: No consta",
            "Fecha: 2026-12-23",
            "MD5: 4d186321c1a7f0f354b297e8914ab240 (coincide)",
            "b221d9dbb083a7f33428d7c2a3c3198ae925614d70210e28716ccaa7cd4ddb79",
        ] {
            assert!(texto.contains(dicho), "{dicho}\n{texto}");
        }
        recibo.huella_publicada = Some("0".repeat(64));
        recibo.calcular(&archivo).expect("calcular");
        assert_eq!(recibo.coincide, Some(false));
        assert!(recibo.texto().contains("NO COINCIDE"));
        // De una carpeta, cada archivo con su nombre; el texto va fuera de ella.
        recibo.calcular(&carpeta).expect("calcular");
        assert_eq!(recibo.calculadas[0].nombre, "a.txt");
        assert_eq!(recibo.coincide, None);
        assert_eq!(al_lado(&carpeta).parent(), carpeta.parent());
        std::fs::remove_dir_all(&carpeta).expect("limpiar");
    }

    /// Con otra lengua puesta sale entero en ella, y se reconoce como nuestro aunque luego se cambie.
    #[test]
    fn el_recibo_habla_la_lengua_de_la_app() {
        use undaload_idioma::Idioma;
        for idioma in Idioma::TODOS {
            let texto = undaload_idioma::con(idioma, || Recibo::default().texto());
            assert!(es_su_primera_linea(texto.as_bytes()), "{texto}");
            for dicho in ["Autor: ", "Permiso: ", "Fuente: ", "Fecha: ", "Huella"] {
                assert_eq!(
                    texto.contains(dicho),
                    idioma == Idioma::Espanol,
                    "{dicho}\n{texto}"
                );
            }
        }
        assert!(!es_su_primera_linea(b"Otra cosa"));
    }

    /// Se copia, se manda y va al lado de lo bajado. Los que se guardaron antes con la clave dentro, tampoco la dicen.
    #[test]
    fn el_recibo_no_dice_la_clave_de_la_persona() {
        let clave = "0a1b2c3d4e5f60718293a4b5c6d7e8f9";
        let recibo = Recibo {
            pagina: Some("https://t.ejemplo.org/obra/12".to_owned()),
            archivo: Some(format!(
                "http://127.0.0.1:9117/dl/t/?jackett_apikey={clave}"
            )),
            piezas: vec![Pieza {
                id: "a".to_owned(),
                nombre: "a.bin".to_owned(),
                url: format!("https://t.ejemplo.org/download/{clave}/a.bin"),
                huella: "0".repeat(64),
            }],
            ..Recibo::default()
        };
        let texto = recibo.texto();
        assert!(!texto.contains(clave), "{texto}");
        for dicho in [
            "Página: https://t.ejemplo.org/obra/12",
            "Archivo pedido a: http://127.0.0.1:9117/dl/t/",
            "de https://t.ejemplo.org/download",
        ] {
            assert!(texto.contains(dicho), "{dicho}\n{texto}");
        }
    }

    /// Por esto se decide si un texto va con lo que se mueve o se tira: el de la persona no es de la app por llamarse parecido.
    #[test]
    fn un_texto_de_la_persona_no_es_un_recibo() {
        let c = std::env::temp_dir().join(format!("undaload-es-recibo-{}", std::process::id()));
        std::fs::create_dir_all(&c).expect("carpeta");
        let poner = |n: &str, que: &str| {
            std::fs::write(c.join(n), que).expect("escribir");
            c.join(n)
        };
        assert!(es_de_undaload(&poner(
            "solo.pdf.recibo.txt",
            &Recibo::default().texto()
        )));
        assert!(!es_de_undaload(&poner(
            "luz.recibo.txt",
            "Recibo de la luz"
        )));
        assert!(!es_de_undaload(&poner("notas.txt", "Recibo de Undaload")));
        assert!(!es_de_undaload(&c.join("no-esta.recibo.txt")));
        poner("faro.pdf", "x");
        assert!(es_de_undaload(&poner("faro.pdf.recibo.txt", "lo que sea")));
        let _ = std::fs::remove_dir_all(&c);
    }
}
