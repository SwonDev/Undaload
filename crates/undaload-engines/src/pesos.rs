//! Los modelos de IA por dentro, sin ejecutarlos: si son lo que dice su extensión y, los que guardan
//! órdenes de Python, qué piden.
//!
//! `safetensors` y `gguf` solo llevan números. Los `pt`, `pth`, `ckpt` y muchos `bin` son un *pickle*:
//! un programa pequeño que Python ejecuta al abrirlo. Aquí se lee orden por orden sin cumplir ninguna y
//! se apunta qué funciones llamaría. Las que hacen falta para montar un modelo se conocen; las que
//! ejecutan otras cosas, también. Con lo que no se conoce, o si no se entiende, no se da por limpio.

use std::collections::{BTreeSet, HashMap};
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use serde_json::Value;
use zip::unstable::read::ZipIterable;

/// Cabecera de `safetensors` más grande que se lee; la de un modelo enorme no llega a 20 MB.
const MAX_CABECERA: u64 = 64 * 1024 * 1024;
/// Lo más que se lee de un pickle: los números van aparte, así que son pequeños.
const MAX_PICKLE: u64 = 256 * 1024 * 1024;
/// Las partes que puede llevar dentro uno en ZIP: una por tabla de números, y los mayores no llegan a unos miles.
const MAX_PARTES: usize = 50_000;
/// Lo que pueden ocupar los nombres y los comentarios de todas.
const MAX_NOMBRES: usize = 32 * 1024 * 1024;
/// Los pickles que lleva seguidos el formato antiguo de `PyTorch`.
const SEGUIDOS: usize = 5;
/// Lo primero que lleva ese formato.
const MARCA_ANTIGUA: [u8; 10] = [0x6c, 0xfc, 0x9c, 0x46, 0xf9, 0x20, 0x6a, 0xa8, 0x50, 0x19];

/// Lo que se ha encontrado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Hallazgo {
    /// Es lo que dice ser y no pide nada raro.
    Bien,
    /// Al abrirlo ejecutaría otras cosas: con qué.
    Ejecuta(String),
    /// No se puede asegurar que no lo haga, y por qué.
    Dudoso(String),
}

/// Con qué nombre consta entre los motores que han mirado un archivo.
pub(crate) const MOTOR: &str = "pesos";

/// Mira un archivo de pesos, que por su nombre lleva esa extensión, en minúsculas. Los que no son de ninguno de estos formatos quedan para el resto del
/// análisis.
pub(crate) fn mirar(ruta: &Path, extension: &str) -> std::io::Result<Hallazgo> {
    let mut archivo = BufReader::new(File::open(ruta)?);
    let tamano = archivo.get_ref().metadata()?.len();
    let mut marca = [0u8; 8];
    let leidos = leer_lo_que_haya(&mut archivo, &mut marca)?;
    archivo.seek(SeekFrom::Start(0))?;
    let marca = &marca[..leidos];
    Ok(match extension {
        "safetensors" => match safetensors(&mut archivo, tamano) {
            Ok(()) => Hallazgo::Bien,
            Err(motivo) => Hallazgo::Dudoso(motivo.to_owned()),
        },
        "gguf" => {
            let version = marca.get(4..8).map_or(0, |v| {
                let v = [v[0], v[1], v[2], v[3]];
                u32::from_le_bytes(v).min(u32::from_be_bytes(v))
            });
            if marca.starts_with(b"GGUF") && (1..=16).contains(&version) {
                Hallazgo::Bien
            } else {
                Hallazgo::Dudoso("Por dentro no es un modelo GGUF".to_owned())
            }
        }
        "pt" | "pth" | "ckpt" => de_pytorch(archivo, marca, true),
        // Así se llaman también los pesos de otros programas y cosas que no son un modelo.
        "bin" => de_pytorch(archivo, marca, false),
        _ => Hallazgo::Bien,
    })
}

fn leer_lo_que_haya(de: &mut impl Read, en: &mut [u8]) -> std::io::Result<usize> {
    let mut hay = 0;
    while hay < en.len() {
        match de.read(&mut en[hay..])? {
            0 => break,
            n => hay += n,
        }
    }
    Ok(hay)
}

/// La cabecera dice dónde empieza y acaba cada tabla de números: tienen que cubrir el archivo justo.
fn safetensors(archivo: &mut impl Read, tamano: u64) -> std::result::Result<(), &'static str> {
    const NO_ES: &str = "Por dentro no es un modelo safetensors";
    const ROTO: &str = "Está incompleto o dañado: sus partes no cuadran con lo que mide";
    let mut largo = [0u8; 8];
    archivo.read_exact(&mut largo).map_err(|_| NO_ES)?;
    let largo = u64::from_le_bytes(largo);
    if !(2..=MAX_CABECERA).contains(&largo) || largo + 8 > tamano {
        return Err(NO_ES);
    }
    let mut cabecera = vec![0u8; usize::try_from(largo).map_err(|_| NO_ES)?];
    archivo.read_exact(&mut cabecera).map_err(|_| NO_ES)?;
    let cabecera: Value = serde_json::from_slice(&cabecera).map_err(|_| NO_ES)?;
    let mut tramos = Vec::new();
    for (nombre, tabla) in cabecera.as_object().ok_or(NO_ES)? {
        if nombre == "__metadata__" {
            continue;
        }
        let limite = |i: usize| tabla["data_offsets"][i].as_u64().ok_or(NO_ES);
        tramos.push((limite(0)?, limite(1)?));
    }
    tramos.sort_unstable();
    let mut hasta = 0;
    for (desde, fin) in tramos {
        if desde != hasta || fin < desde {
            return Err(ROTO);
        }
        hasta = fin;
    }
    if hasta == tamano - 8 - largo {
        Ok(())
    } else {
        Err(ROTO)
    }
}

/// `seguro`: por su nombre tiene que ser un modelo de `PyTorch`.
fn de_pytorch(archivo: BufReader<File>, marca: &[u8], seguro: bool) -> Hallazgo {
    if marca.starts_with(b"PK\x03\x04") {
        return en_zip(archivo, seguro);
    }
    let es_pickle = matches!(marca, [0x80, 2..=5, ..]);
    if !es_pickle && !seguro {
        return Hallazgo::Bien;
    }
    seguidos(archivo)
}

/// ¿Ocupan sus nombres más de lo que se va a tener en memoria? Cada uno puede medir 64 KB.
fn nombres_de_mas<R: Read + Seek>(partes: &mut ZipIterable<R>) -> bool {
    let Ok(todas) = partes.files() else {
        return false;
    };
    let mut ocupan = 0;
    todas.flatten().any(|p| {
        ocupan += p.name_raw().len() + p.comment().len();
        ocupan > MAX_NOMBRES
    })
}

/// El formato de ahora es un ZIP con un pickle dentro y los números al lado.
fn en_zip(mut archivo: BufReader<File>, seguro: bool) -> Hallazgo {
    let raro = |que: &str| Hallazgo::Dudoso(que.to_owned());
    // Se cuentan antes de abrirlo: `ZipArchive` carga el índice entero, y uno hecho a propósito ocupa gigas.
    if let Ok(mut partes) = ZipIterable::try_new(&mut archivo, zip::read::Config::default())
        && (partes.len() > MAX_PARTES || nombres_de_mas(&mut partes))
    {
        return raro("Lleva dentro demasiadas partes para ser un modelo");
    }
    let Ok(mut zip) = zip::ZipArchive::new(archivo) else {
        return raro("No se ha podido abrir para mirar lo que lleva dentro");
    };
    let mut nombres = BTreeSet::new();
    let mut pickles = Vec::new();
    for i in 0..zip.len() {
        let Ok(miembro) = zip.by_index_raw(i) else {
            return raro("No se ha podido abrir para mirar lo que lleva dentro");
        };
        let Ok(nombre) = miembro.name().map(|n| n.to_ascii_lowercase()) else {
            return raro("Lleva partes con un nombre que no se entiende");
        };
        if miembro.encrypted() {
            return raro("Lleva partes con contraseña, que no se pueden mirar");
        }
        if nombre.ends_with(".pkl") || nombre.ends_with(".pickle") {
            pickles.push(i);
        }
        // Dos con el mismo nombre: cada programa abriría uno.
        if !nombres.insert(nombre) {
            return raro("Lleva dos partes con el mismo nombre");
        }
    }
    if pickles.is_empty() {
        return if seguro {
            raro("Por dentro no es un modelo de PyTorch")
        } else {
            Hallazgo::Bien
        };
    }
    let mut peor = Hallazgo::Bien;
    for i in pickles {
        let Ok(miembro) = zip.by_index(i) else {
            return raro("No se ha podido abrir para mirar lo que lleva dentro");
        };
        let mut ordenes = Ordenes::nuevas(miembro);
        let este = match ordenes.leer() {
            Ok(pide) => juzgar(&pide),
            Err(NoSeEntiende) => raro("Lleva órdenes que no se entienden"),
        };
        peor = el_peor(peor, este);
    }
    peor
}

/// El formato antiguo son cinco pickles seguidos y después los números. Un pickle suelto es solo uno.
fn seguidos(archivo: impl Read) -> Hallazgo {
    let mut ordenes = Ordenes::nuevas(archivo);
    let mut peor = Hallazgo::Bien;
    for vuelta in 0..SEGUIDOS {
        match ordenes.leer() {
            Ok(pide) => peor = el_peor(peor, juzgar(&pide)),
            Err(NoSeEntiende) => {
                return el_peor(
                    peor,
                    Hallazgo::Dudoso(if vuelta == 0 {
                        "Por dentro no es un modelo de PyTorch".to_owned()
                    } else {
                        "Lleva órdenes que no se entienden".to_owned()
                    }),
                );
            }
        }
        if vuelta == 0 && !ordenes.antiguo {
            break;
        }
    }
    peor
}

fn el_peor(a: Hallazgo, b: Hallazgo) -> Hallazgo {
    let gravedad = |h: &Hallazgo| match h {
        Hallazgo::Bien => 0,
        Hallazgo::Dudoso(_) => 1,
        Hallazgo::Ejecuta(_) => 2,
    };
    if gravedad(&b) > gravedad(&a) { b } else { a }
}

/// Lo que pide un pickle: módulo y nombre. Sin nombre, no se ha podido saber cuál.
type Pedido = Option<(String, String)>;

fn juzgar(pide: &[Pedido]) -> Hallazgo {
    let mut peor = Hallazgo::Bien;
    for pedido in pide {
        let este = match pedido {
            None => Hallazgo::Dudoso("Esconde qué funciones usa al abrirse".to_owned()),
            Some((modulo, nombre)) if ejecuta(modulo, nombre) => {
                Hallazgo::Ejecuta(format!("{modulo}.{nombre}"))
            }
            Some((modulo, nombre)) if hace_falta(modulo, nombre) => Hallazgo::Bien,
            Some((modulo, nombre)) => {
                let corto: String = format!("{modulo}.{nombre}")
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(80)
                    .collect();
                Hallazgo::Dudoso(format!(
                    "Al abrirse usa {corto}, que no es de las que hacen falta"
                ))
            }
        };
        peor = el_peor(peor, este);
    }
    peor
}

/// Funciones con las que se ejecuta cualquier cosa. Ningún modelo las necesita.
fn ejecuta(modulo: &str, nombre: &str) -> bool {
    const MODULOS: [&str; 34] = [
        "os",
        "posix",
        "nt",
        "posixpath",
        "ntpath",
        "subprocess",
        "sys",
        "socket",
        "shutil",
        "runpy",
        "pty",
        "webbrowser",
        "importlib",
        "ctypes",
        "_ctypes",
        "pickle",
        "_pickle",
        "marshal",
        "requests",
        "urllib",
        "http",
        "httplib",
        "ftplib",
        "asyncio",
        "multiprocessing",
        "threading",
        "code",
        "codeop",
        "commands",
        "pip",
        "pdb",
        "bdb",
        "timeit",
        "cprofile",
    ];
    const SUELTAS: [&str; 16] = [
        "eval",
        "exec",
        "execfile",
        "compile",
        "__import__",
        "open",
        "getattr",
        "setattr",
        "delattr",
        "apply",
        "breakpoint",
        "input",
        "globals",
        "vars",
        "memoryview",
        "help",
    ];
    // «torch.serialization» y «os.system» también es una manera de pedirlo.
    let entero = format!("{modulo}.{nombre}").to_ascii_lowercase();
    let raiz = modulo.split('.').next().unwrap_or_default();
    let raiz = raiz.to_ascii_lowercase();
    let por_dentro = |m: &str| entero.split('.').skip(1).any(|t| t == m);
    MODULOS.contains(&raiz.as_str())
        || ["os", "subprocess", "sys", "importlib", "builtins"]
            .iter()
            .any(|m| por_dentro(m))
        || matches!(raiz.as_str(), "builtins" | "__builtin__")
            && SUELTAS.iter().any(|s| nombre.split('.').any(|n| n == *s))
        || raiz == "operator" && ["attrgetter", "methodcaller"].contains(&nombre)
        || entero.starts_with("torch.hub.")
}

/// Las que usa cualquier modelo para montar sus tablas de números.
fn hace_falta(modulo: &str, nombre: &str) -> bool {
    match modulo {
        "torch._utils" => nombre.starts_with("_rebuild_") && nombre.bytes().all(|b| b != b'.'),
        "torch" => {
            nombre.ends_with("Storage") && !nombre.contains('.')
                || [
                    "Size",
                    "device",
                    "Tensor",
                    "dtype",
                    "float16",
                    "float32",
                    "float64",
                    "bfloat16",
                    "float",
                    "half",
                    "double",
                    "int8",
                    "uint8",
                    "int16",
                    "int32",
                    "int64",
                    "bool",
                    "complex64",
                    "complex128",
                ]
                .contains(&nombre)
        }
        "torch.storage" => ["TypedStorage", "UntypedStorage"].contains(&nombre),
        "torch.nn.parameter" => nombre == "Parameter",
        "torch._tensor" => nombre == "_rebuild_from_type_v2",
        "torch.serialization" => nombre == "_get_layout",
        "collections" => ["OrderedDict", "defaultdict", "Counter"].contains(&nombre),
        "builtins" | "__builtin__" => [
            "set",
            "frozenset",
            "dict",
            "list",
            "tuple",
            "int",
            "float",
            "bool",
            "str",
            "bytes",
            "bytearray",
            "complex",
            "slice",
            "range",
            "object",
        ]
        .contains(&nombre),
        "numpy" => ["dtype", "ndarray"].contains(&nombre),
        "numpy.core.multiarray" | "numpy._core.multiarray" => {
            ["_reconstruct", "scalar"].contains(&nombre)
        }
        "numpy.core.numeric" | "numpy._core.numeric" => nombre == "_frombuffer",
        "_codecs" => nombre == "encode",
        // Va en los modelos de imagen de hace años: apunta en qué paso del entrenamiento se guardó.
        "pytorch_lightning.callbacks.model_checkpoint" => nombre == "ModelCheckpoint",
        _ => false,
    }
}

/// No es un pickle, está cortado o lleva algo que no existe.
#[derive(Debug)]
struct NoSeEntiende;

/// Lee las órdenes de un pickle sin cumplir ninguna.
struct Ordenes<R> {
    de: R,
    leido: u64,
    /// Es el formato antiguo de `PyTorch`: detrás van cuatro más.
    antiguo: bool,
}

impl<R: Read> Ordenes<R> {
    fn nuevas(de: R) -> Self {
        Self {
            de,
            leido: 0,
            antiguo: false,
        }
    }

    fn bytes<const N: usize>(&mut self) -> std::result::Result<[u8; N], NoSeEntiende> {
        let mut b = [0u8; N];
        self.gastar(N as u64)?;
        self.de.read_exact(&mut b).map_err(|_| NoSeEntiende)?;
        Ok(b)
    }

    fn gastar(&mut self, cuantos: u64) -> std::result::Result<(), NoSeEntiende> {
        self.leido = self.leido.saturating_add(cuantos);
        if self.leido > MAX_PICKLE {
            return Err(NoSeEntiende);
        }
        Ok(())
    }

    fn trozo(&mut self, largo: u64) -> std::result::Result<Vec<u8>, NoSeEntiende> {
        self.gastar(largo)?;
        let mut b = Vec::new();
        let hay = (&mut self.de)
            .take(largo)
            .read_to_end(&mut b)
            .map_err(|_| NoSeEntiende)?;
        if hay as u64 == largo {
            Ok(b)
        } else {
            Err(NoSeEntiende)
        }
    }

    fn linea(&mut self) -> std::result::Result<String, NoSeEntiende> {
        const MAX_LINEA: usize = 1024 * 1024;
        let mut b = Vec::new();
        loop {
            let [c] = self.bytes::<1>()?;
            if c == b'\n' {
                return Ok(String::from_utf8_lossy(&b).into_owned());
            }
            if b.len() == MAX_LINEA {
                return Err(NoSeEntiende);
            }
            b.push(c);
        }
    }

    fn texto(&mut self, largo: u64) -> std::result::Result<Option<String>, NoSeEntiende> {
        Ok(String::from_utf8(self.trozo(largo)?).ok())
    }

    /// Las funciones que pide el pickle que empieza aquí. Se queda justo detrás de su final.
    fn leer(&mut self) -> std::result::Result<Vec<Pedido>, NoSeEntiende> {
        let mut pide = Vec::new();
        // Los dos últimos textos apilados, si no se ha hecho nada más con ellos: es lo que toma
        // `STACK_GLOBAL`. Con cualquier otra orden por medio ya no se sabe cuáles son.
        let mut dos: [Option<String>; 2] = [None, None];
        let mut memoria: HashMap<u64, Option<String>> = HashMap::new();
        let apila = |dos: &mut [Option<String>; 2], nuevo: Option<String>| {
            dos.swap(0, 1);
            dos[1] = nuevo;
        };
        loop {
            let [orden] = self.bytes::<1>()?;
            match orden {
                b'.' => return Ok(pide),
                // Textos.
                0x8c => {
                    let [n] = self.bytes::<1>()?;
                    let t = self.texto(u64::from(n))?;
                    apila(&mut dos, t);
                }
                b'X' => {
                    let n = u32::from_le_bytes(self.bytes()?);
                    let t = self.texto(u64::from(n))?;
                    apila(&mut dos, t);
                }
                0x8d => {
                    let n = u64::from_le_bytes(self.bytes()?);
                    let t = self.texto(n)?;
                    apila(&mut dos, t);
                }
                b'U' => {
                    let [n] = self.bytes::<1>()?;
                    let t = self.texto(u64::from(n))?;
                    apila(&mut dos, t);
                }
                b'T' => {
                    let n = u32::from_le_bytes(self.bytes()?);
                    let t = self.texto(u64::from(n))?;
                    apila(&mut dos, t);
                }
                b'V' => {
                    let t = self.linea()?;
                    // Con escapes no es lo que se lee.
                    apila(&mut dos, (!t.contains('\\')).then_some(t));
                }
                b'S' => {
                    let t = self.linea()?;
                    let t = t.trim();
                    let llano = t
                        .strip_prefix(['\'', '"'])
                        .and_then(|t| t.strip_suffix(['\'', '"']))
                        .filter(|t| !t.contains('\\'));
                    apila(&mut dos, llano.map(str::to_owned));
                }
                // Guardar y traer de la memoria.
                b'q' => {
                    let [n] = self.bytes::<1>()?;
                    memoria.insert(u64::from(n), dos[1].clone());
                }
                b'r' => {
                    let n = u32::from_le_bytes(self.bytes()?);
                    memoria.insert(u64::from(n), dos[1].clone());
                }
                b'p' => {
                    let n = self.linea()?.trim().parse().map_err(|_| NoSeEntiende)?;
                    memoria.insert(n, dos[1].clone());
                }
                0x94 => {
                    memoria.insert(memoria.len() as u64, dos[1].clone());
                }
                b'h' => {
                    let [n] = self.bytes::<1>()?;
                    let t = memoria.get(&u64::from(n)).cloned().flatten();
                    apila(&mut dos, t);
                }
                b'j' => {
                    let n = u32::from_le_bytes(self.bytes()?);
                    let t = memoria.get(&u64::from(n)).cloned().flatten();
                    apila(&mut dos, t);
                }
                b'g' => {
                    let n: u64 = self.linea()?.trim().parse().map_err(|_| NoSeEntiende)?;
                    apila(&mut dos, memoria.get(&n).cloned().flatten());
                }
                // Lo que pide.
                b'c' | b'i' => {
                    let (modulo, nombre) = (self.linea()?, self.linea()?);
                    pide.push(Some((modulo, nombre)));
                    dos = [None, None];
                }
                0x93 => {
                    let [modulo, nombre] = std::mem::take(&mut dos);
                    pide.push(modulo.zip(nombre));
                }
                // Funciones por número, de un registro que está fuera del archivo.
                0x82 => {
                    self.bytes::<1>()?;
                    pide.push(None);
                    dos = [None, None];
                }
                0x83 => {
                    self.bytes::<2>()?;
                    pide.push(None);
                    dos = [None, None];
                }
                0x84 => {
                    self.bytes::<4>()?;
                    pide.push(None);
                    dos = [None, None];
                }
                // No apilan nada.
                0x80 => {
                    let [version] = self.bytes::<1>()?;
                    if version > 5 {
                        return Err(NoSeEntiende);
                    }
                }
                0x95 => {
                    self.bytes::<8>()?;
                }
                // Lo demás: se salta lo que lleve detrás.
                _ => {
                    self.saltar(orden)?;
                    dos = [None, None];
                }
            }
        }
    }

    fn saltar(&mut self, orden: u8) -> std::result::Result<(), NoSeEntiende> {
        match orden {
            // Números y listas de bytes.
            b'K' => self.bytes::<1>().map(drop),
            b'M' => self.bytes::<2>().map(drop),
            b'J' => self.bytes::<4>().map(drop),
            b'G' => self.bytes::<8>().map(drop),
            0x8a => {
                let [n] = self.bytes::<1>()?;
                let numero = self.trozo(u64::from(n))?;
                self.antiguo |= numero == MARCA_ANTIGUA;
                Ok(())
            }
            0x8b | b'B' => {
                let n = u32::from_le_bytes(self.bytes()?);
                self.trozo(u64::from(n)).map(drop)
            }
            b'C' => {
                let [n] = self.bytes::<1>()?;
                self.trozo(u64::from(n)).map(drop)
            }
            0x8e | 0x96 => {
                let n = u64::from_le_bytes(self.bytes()?);
                self.trozo(n).map(drop)
            }
            b'I' | b'L' | b'F' | b'P' => self.linea().map(drop),
            // Las que no llevan nada detrás.
            b'('
            | b'0'
            | b'1'
            | b'2'
            | b'N'
            | b'Q'
            | b'R'
            | b'a'
            | b'b'
            | b'd'
            | b'}'
            | b'e'
            | b'l'
            | b']'
            | b'o'
            | b's'
            | b't'
            | b')'
            | b'u'
            | 0x81
            | 0x85..=0x89
            | 0x8f..=0x92
            | 0x97
            | 0x98 => Ok(()),
            _ => Err(NoSeEntiende),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;
    use crate::directa::pruebas::dir_temporal;

    fn de(bytes: &[u8]) -> Hallazgo {
        seguidos(bytes)
    }

    fn en_archivo(nombre: &str, bytes: &[u8]) -> Hallazgo {
        let carpeta = dir_temporal("pesos");
        let ruta = carpeta.join(nombre);
        std::fs::write(&ruta, bytes).expect("escribir");
        let extension = nombre.rsplit('.').next().unwrap_or_default();
        let hallazgo = mirar(&ruta, extension).expect("mirar");
        let _ = std::fs::remove_dir_all(&carpeta);
        hallazgo
    }

    /// `torch.save` de una tabla, como la escribe `PyTorch` (protocolo 2).
    const TABLA: &[u8] = b"\x80\x02}q\x00X\x06\x00\x00\x00weightq\x01ctorch._utils\n_rebuild_tensor_v2\nq\x02((X\x07\x00\x00\x00storageq\x03ctorch\nFloatStorage\nq\x04X\x01\x00\x00\x000q\x05X\x03\x00\x00\x00cpuq\x06K\x04tq\x07QK\x00K\x02K\x02\x86q\x08K\x02K\x01\x86q\x09\x89ccollections\nOrderedDict\nq\x0a)Rq\x0btq\x0cRq\x0ds.";

    /// Una orden por `STACK_GLOBAL`, protocolo 4.
    fn por_la_pila(modulo: &str, nombre: &str, entre: &[u8]) -> Vec<u8> {
        let texto = |t: &str| [&[0x8c, t.len() as u8], t.as_bytes(), &[0x94]].concat();
        [
            &b"\x80\x04\x95\x00\x00\x00\x00\x00\x00\x00\x00"[..],
            &texto(modulo),
            &texto(nombre),
            entre,
            b"\x93\x94\x8c\x01x\x94\x85\x94R\x94.",
        ]
        .concat()
    }

    fn en_un_zip(miembros: &[(&str, &[u8])]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (nombre, datos) in miembros {
            zip.start_file(*nombre, zip::write::SimpleFileOptions::default())
                .expect("miembro");
            zip.write_all(datos).expect("datos");
        }
        zip.finish().expect("cerrar").into_inner()
    }

    #[test]
    fn un_modelo_corriente_pasa() {
        assert_eq!(de(TABLA), Hallazgo::Bien);
        let zip = en_un_zip(&[("modelo/data.pkl", TABLA), ("modelo/data/0", &[0; 16])]);
        for nombre in ["a.pt", "a.ckpt", "pytorch_model.bin"] {
            assert_eq!(en_archivo(nombre, &zip), Hallazgo::Bien, "{nombre}");
        }
        assert_eq!(
            de(&por_la_pila("collections", "OrderedDict", b"")),
            Hallazgo::Bien
        );
    }

    #[test]
    fn uno_con_demasiadas_partes_no_se_carga() {
        let nombres: Vec<String> = (0..=MAX_PARTES).map(|n| n.to_string()).collect();
        let miembros: Vec<(&str, &[u8])> = nombres.iter().map(|n| (n.as_str(), &b""[..])).collect();
        assert_eq!(
            en_archivo("muchas.pt", &en_un_zip(&miembros)),
            Hallazgo::Dudoso("Lleva dentro demasiadas partes para ser un modelo".into())
        );
        // Pocas, pero con nombres enormes.
        let nombres: Vec<String> = (0..600).map(|n| format!("{n:060000}")).collect();
        let miembros: Vec<(&str, &[u8])> = nombres.iter().map(|n| (n.as_str(), &b""[..])).collect();
        assert_eq!(
            en_archivo("largas.pt", &en_un_zip(&miembros)),
            Hallazgo::Dudoso("Lleva dentro demasiadas partes para ser un modelo".into())
        );
    }

    #[test]
    fn lo_que_ejecuta_otra_cosa_se_ve_sin_ejecutarlo() {
        let casos: [Vec<u8>; 9] = [
            b"cos\nsystem\n(S'id'\ntR.".to_vec(),
            b"\x80\x02cposix\nsystem\nX\x02\x00\x00\x00id\x85R.".to_vec(),
            b"(S'id'\nios\nsystem\n.".to_vec(),
            b"c__builtin__\neval\n(S'1'\ntR.".to_vec(),
            por_la_pila("os", "system", b""),
            por_la_pila("builtins", "exec", b""),
            por_la_pila("torch.serialization", "os.system", b""),
            por_la_pila("importlib", "import_module", b""),
            // Detrás de una tabla buena.
            [
                &TABLA[..TABLA.len() - 1],
                b"0csubprocess\nPopen\n(S'id'\ntR.",
            ]
            .concat(),
        ];
        for caso in casos {
            let zip = en_un_zip(&[("m/data.pkl", &caso)]);
            for hallazgo in [
                de(&caso),
                en_archivo("a.ckpt", &zip),
                en_archivo("a.bin", &zip),
            ] {
                assert!(matches!(hallazgo, Hallazgo::Ejecuta(_)), "{hallazgo:?}");
            }
        }
    }

    #[test]
    fn lo_que_se_esconde_o_no_se_conoce_no_es_limpio() {
        let casos: [Vec<u8>; 6] = [
            // Los textos no son los dos últimos: hay otra orden por medio.
            por_la_pila("collections", "OrderedDict", b"\x8c\x02os0"),
            por_la_pila("ultralytics.nn.tasks", "DetectionModel", b""),
            por_la_pila("torch.storage", "_load_from_bytes", b""),
            b"\x80\x02\x82\x01.".to_vec(),
            TABLA[..TABLA.len() - 1].to_vec(),
            b"\x80\x02\xff.".to_vec(),
        ];
        for caso in casos {
            assert!(matches!(de(&caso), Hallazgo::Dudoso(_)), "{:?}", de(&caso));
        }
        // Otra cosa con nombre de modelo.
        assert!(matches!(en_archivo("a.pt", b"hola"), Hallazgo::Dudoso(_)));
        assert!(matches!(
            en_archivo("a.ckpt", &en_un_zip(&[("leeme.txt", b"hola")])),
            Hallazgo::Dudoso(_)
        ));
        // Un `.bin` puede no ser un modelo.
        assert_eq!(en_archivo("a.bin", b"hola"), Hallazgo::Bien);
    }

    #[test]
    fn del_formato_antiguo_se_miran_los_cinco() {
        let marca = [&b"\x80\x02\x8a\x0a"[..], &MARCA_ANTIGUA, b"."].concat();
        let nada = &b"\x80\x02K\x01."[..];
        let malo = &b"cos\nsystem\n(S'id'\ntR."[..];
        let bueno = [&marca, nada, nada, TABLA, nada, &[0xff; 32][..]].concat();
        assert_eq!(en_archivo("a.pth", &bueno), Hallazgo::Bien);
        let con_trampa = [&marca, nada, nada, TABLA, malo, &[0xff; 32][..]].concat();
        assert!(matches!(
            en_archivo("a.pth", &con_trampa),
            Hallazgo::Ejecuta(_)
        ));
        let cortado = [&marca, nada, nada].concat();
        assert!(matches!(en_archivo("a.pth", &cortado), Hallazgo::Dudoso(_)));
    }

    #[test]
    fn safetensors_y_gguf_tienen_que_serlo() {
        let tabla = |fin: u64, datos: usize| {
            let cabecera = format!(
                r#"{{"__metadata__":{{"a":"b"}},"w":{{"dtype":"F32","shape":[4],"data_offsets":[0,{fin}]}}}}"#
            );
            [
                &(cabecera.len() as u64).to_le_bytes()[..],
                cabecera.as_bytes(),
                &vec![0; datos],
            ]
            .concat()
        };
        assert_eq!(en_archivo("a.safetensors", &tabla(16, 16)), Hallazgo::Bien);
        for malo in [
            tabla(16, 12),
            tabla(16, 99),
            TABLA.to_vec(),
            en_un_zip(&[("data.pkl", TABLA)]),
            u64::MAX.to_le_bytes().to_vec(),
            Vec::new(),
        ] {
            assert!(matches!(
                en_archivo("a.safetensors", &malo),
                Hallazgo::Dudoso(_)
            ));
        }
        assert_eq!(
            en_archivo("a.gguf", b"GGUF\x03\x00\x00\x00"),
            Hallazgo::Bien
        );
        assert!(matches!(en_archivo("a.gguf", TABLA), Hallazgo::Dudoso(_)));
    }
}
