//! Los mensajes de los servidores eD2k: estado y búsqueda, por UDP y, por Tor, entrando en ellos. Todo lo que se lee viene de
//! desconocidos: nada se reserva por lo que diga un mensaje, solo por lo que ocupa.

use std::collections::HashSet;

pub(super) const EDONKEY: u8 = 0xE3;
/// Lo mismo, comprimido.
pub(super) const COMPRIMIDO: u8 = 0xD4;
pub(super) const PEDIR_ESTADO: u8 = 0x96;
const ESTADO: u8 = 0x97;
const RESULTADO: u8 = 0x99;
const PEDIR_GENTE: u8 = 0x94;
const GENTE: u8 = 0x9B;
/// Las tres formas de preguntar, de la más nueva a la más antigua. Cada servidor entiende las suyas.
pub(super) const BUSQUEDAS: [u8; 3] = [0x90, 0x92, 0x98];

const NOMBRE: u8 = 0x01;
const TAMANO: u8 = 0x02;
const TIPO: u8 = 0x03;
const FUENTES: u8 = 0x15;
const COMPLETAS: u8 = 0x30;
const TAMANO_ALTO: u8 = 0x3A;
const NOTA: u8 = 0xF7;

/// Lo que cabe en la red: 256 GiB.
const TAMANO_MAXIMO: u64 = 256 << 30;
/// Palabras que se mandan. Con más, los servidores no contestan.
const MAX_PALABRAS: usize = 10;
const MAX_LETRAS: usize = 200;

/// Clase de archivo, con el nombre que le da la red.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tipo {
    /// Música y voz.
    Audio,
    /// Vídeo.
    Video,
    /// Imágenes.
    Imagen,
    /// Libros y documentos.
    Documento,
    /// Programas.
    Programa,
    /// Comprimidos.
    Comprimido,
    /// Imágenes de disco.
    Disco,
}

impl Tipo {
    /// Todas.
    pub const TODOS: [Self; 7] = [
        Self::Video,
        Self::Audio,
        Self::Documento,
        Self::Comprimido,
        Self::Programa,
        Self::Imagen,
        Self::Disco,
    ];

    fn en_la_red(self) -> &'static str {
        match self {
            Self::Audio => "Audio",
            Self::Video => "Video",
            Self::Imagen => "Image",
            Self::Documento => "Doc",
            Self::Programa => "Pro",
            Self::Comprimido => "Arc",
            Self::Disco => "Iso",
        }
    }

    /// Como lo llama `amuleapi`.
    pub(crate) fn en_amule(self) -> &'static str {
        match self {
            Self::Audio => "audio",
            Self::Video => "video",
            Self::Imagen => "picture",
            Self::Documento => "text",
            Self::Programa => "program",
            Self::Comprimido => "archive",
            Self::Disco => "disc_image",
        }
    }

    /// El de un archivo por su extensión, si se conoce.
    #[must_use]
    pub fn de_nombre(nombre: &str) -> Option<Self> {
        let (_, extension) = nombre.rsplit_once('.')?;
        Some(match extension.to_ascii_lowercase().as_str() {
            "avi" | "mkv" | "mp4" | "mpg" | "mpeg" | "m4v" | "wmv" | "mov" | "ogm" | "flv"
            | "divx" | "webm" | "ts" | "m2ts" | "vob" | "3gp" | "asf" | "rm" | "rmvb" => {
                Self::Video
            }
            "mp3" | "flac" | "ogg" | "m4a" | "wav" | "ape" | "wma" | "opus" | "aac" | "mid" => {
                Self::Audio
            }
            "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "tif" | "tiff" | "psd" => {
                Self::Imagen
            }
            "epub" | "pdf" | "mobi" | "azw" | "azw3" | "fb2" | "djvu" | "lit" | "doc" | "docx"
            | "odt" | "rtf" | "txt" | "chm" | "ps" => Self::Documento,
            "exe" | "msi" | "com" | "bat" | "scr" | "pif" | "vbs" | "cmd" | "apk" | "deb"
            | "rpm" | "pkg" => Self::Programa,
            "zip" | "rar" | "7z" | "ace" | "gz" | "tar" | "bz2" | "xz" | "cbr" | "cbz" | "jar" => {
                Self::Comprimido
            }
            "iso" | "bin" | "cue" | "nrg" | "img" | "mdf" | "mds" | "ccd" | "dmg" => Self::Disco,
            _ => return None,
        })
    }
}

/// Lo que se busca: palabras que tienen que estar y palabras que no.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pregunta {
    con: Vec<String>,
    sin: Vec<String>,
}

impl Pregunta {
    /// Lee lo que escribió la persona. `-palabra` la excluye. Los signos que la red usa para otra cosa
    /// (comillas, paréntesis) sobran: con unas comillas sin cerrar, aMule ni siquiera busca.
    #[must_use]
    pub fn leer(texto: &str) -> Option<Self> {
        let (mut con, mut sin) = (Vec::new(), Vec::new());
        let mut letras = 0;
        for trozo in texto.split_whitespace() {
            let (lista, trozo) = match trozo.strip_prefix('-') {
                Some(resto) => (&mut sin, resto),
                None => (&mut con, trozo),
            };
            let limpia: String = trozo
                .chars()
                .filter(|c| !c.is_control() && !matches!(c, '"' | '(' | ')' | '<' | '>'))
                .collect();
            let limpia = limpia.trim_matches(|c: char| !c.is_alphanumeric());
            // Los operadores de aMule, escritos como palabras, romperían la pregunta.
            if limpia.is_empty() || ["AND", "OR", "NOT"].contains(&limpia) {
                continue;
            }
            letras += limpia.len();
            if letras > MAX_LETRAS {
                break;
            }
            lista.push(limpia.to_owned());
        }
        con.truncate(MAX_PALABRAS);
        sin.truncate(MAX_PALABRAS - con.len());
        (!con.is_empty()).then_some(Self { con, sin })
    }

    /// Las palabras que se piden.
    #[must_use]
    pub fn palabras(&self) -> &[String] {
        &self.con
    }

    /// La misma sin tildes, si las tenía: en Kad «canción» y «cancion» son palabras distintas.
    #[must_use]
    pub fn sin_tildes(&self) -> Option<Self> {
        let llana = |lista: &[String]| lista.iter().map(|p| quitar_tildes(p)).collect::<Vec<_>>();
        let otra = Self {
            con: llana(&self.con),
            sin: llana(&self.sin),
        };
        (otra != *self).then_some(otra)
    }

    /// Las palabras por las que Kad puede guardar un archivo: partidas como las parte la red y de al
    /// menos tres letras, la más larga primero. Es la que usa aMule: la menos corriente.
    pub(crate) fn claves_de_kad(&self) -> Vec<String> {
        const SEPARAN: &str = "()[]{}<>,._-!?:;\\/\"";
        let mut claves: Vec<String> = Vec::new();
        for palabra in self
            .con
            .iter()
            .flat_map(|p| p.split(|c| SEPARAN.contains(c)))
        {
            let clave = palabra.to_lowercase();
            if clave.len() >= 3 && !claves.contains(&clave) {
                claves.push(clave);
            }
        }
        claves.sort_by_key(|c| std::cmp::Reverse(c.chars().count()));
        claves
    }

    /// Como la escribe aMule. Kad guarda cada archivo bajo cada una de sus palabras y aMule pregunta
    /// solo por una: la primera, o la más larga si no va entre comillas. Con `clave` se le dice cuál.
    pub(crate) fn para_amule(&self, clave: Option<&str>) -> String {
        let es_clave = |p: &str| clave.is_some_and(|c| p.to_lowercase() == c);
        let mut palabras: Vec<&String> = self.con.iter().collect();
        palabras.sort_by_key(|p| !es_clave(p));
        let mut texto = palabras
            .into_iter()
            .map(|p| match clave {
                Some(_) if !es_clave(p) => format!("\"{p}\""),
                _ => p.clone(),
            })
            .collect::<Vec<_>>()
            .join(" ");
        for palabra in &self.sin {
            texto.push_str(&format!(" NOT {palabra}"));
        }
        texto
    }

    /// La pregunta tal como viaja: un árbol en orden previo.
    pub(super) fn cuerpo(&self, tipo: Option<Tipo>) -> Vec<u8> {
        const Y: [u8; 2] = [0x00, 0x00];
        const NO: [u8; 2] = [0x00, 0x02];
        let mut salida = Vec::new();
        for _ in &self.sin {
            salida.extend(NO);
        }
        if tipo.is_some() {
            salida.extend(Y);
        }
        for _ in 1..self.con.len() {
            salida.extend(Y);
        }
        for palabra in &self.con {
            poner_palabra(&mut salida, palabra);
        }
        if let Some(tipo) = tipo {
            salida.push(0x02);
            poner_texto(&mut salida, tipo.en_la_red());
            salida.extend([0x01, 0x00, TIPO]);
        }
        for palabra in &self.sin {
            poner_palabra(&mut salida, palabra);
        }
        salida
    }

    /// El mensaje UDP completo.
    pub(super) fn mensaje(&self, orden: u8, tipo: Option<Tipo>) -> Vec<u8> {
        let mut salida = vec![EDONKEY, orden];
        if orden == 0x90 {
            // Una etiqueta: entiendo archivos grandes y etiquetas nuevas.
            salida.extend([1, 0, 0, 0, 0x89, 0x0E, 0x01]);
        }
        salida.extend(self.cuerpo(tipo));
        salida
    }
}

pub(super) fn poner_texto(salida: &mut Vec<u8>, texto: &str) {
    let largo = u16::try_from(texto.len()).unwrap_or(u16::MAX);
    salida.extend(largo.to_le_bytes());
    salida.extend(&texto.as_bytes()[..usize::from(largo)]);
}

fn poner_palabra(salida: &mut Vec<u8>, palabra: &str) {
    salida.push(0x01);
    poner_texto(salida, palabra);
}

/// Quita tildes y diéresis; la eñe se queda, que es otra letra.
fn quitar_tildes(palabra: &str) -> String {
    palabra
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'Á' | 'À' | 'Ä' | 'Â' => 'A',
            'É' | 'È' | 'Ë' | 'Ê' => 'E',
            'Í' | 'Ì' | 'Ï' | 'Î' => 'I',
            'Ó' | 'Ò' | 'Ö' | 'Ô' => 'O',
            'Ú' | 'Ù' | 'Ü' | 'Û' => 'U',
            _ => c,
        })
        .collect()
}

/// Recorre unos bytes sin pasarse nunca del final.
#[derive(Clone)]
pub(super) struct Lector<'a> {
    datos: &'a [u8],
    pub(super) por: usize,
}

impl<'a> Lector<'a> {
    pub(super) fn nuevo(datos: &'a [u8]) -> Self {
        Self { datos, por: 0 }
    }

    pub(super) fn trozo(&mut self, n: usize) -> Option<&'a [u8]> {
        let fin = self.por.checked_add(n)?;
        let trozo = self.datos.get(self.por..fin)?;
        self.por = fin;
        Some(trozo)
    }

    fn fijo<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.trozo(N)?.try_into().ok()
    }

    pub(super) fn u8(&mut self) -> Option<u8> {
        Some(self.trozo(1)?[0])
    }

    pub(super) fn u16(&mut self) -> Option<u16> {
        self.fijo().map(u16::from_le_bytes)
    }

    pub(super) fn u32(&mut self) -> Option<u32> {
        self.fijo().map(u32::from_le_bytes)
    }

    fn u64(&mut self) -> Option<u64> {
        self.fijo().map(u64::from_le_bytes)
    }

    fn quedan(&self) -> bool {
        self.por < self.datos.len()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Valor {
    Numero(u64),
    Texto(String),
    Otro,
}

/// Una etiqueta: su clave, si es de las de un byte, y lo que vale.
pub(super) fn etiqueta(l: &mut Lector<'_>) -> Option<(Option<u8>, Valor)> {
    let mut clase = l.u8()?;
    let clave = if clase & 0x80 != 0 {
        clase &= 0x7F;
        Some(l.u8()?)
    } else {
        let largo = usize::from(l.u16()?);
        let nombre = l.trozo(largo)?;
        (largo == 1).then(|| nombre[0])
    };
    let texto = |b: &[u8]| Valor::Texto(String::from_utf8_lossy(b).into_owned());
    let valor = match clase {
        0x01 => l.trozo(16).map(|_| Valor::Otro)?,
        0x02 => {
            let largo = usize::from(l.u16()?);
            texto(l.trozo(largo)?)
        }
        0x03 => Valor::Numero(l.u32()?.into()),
        0x04 => l.trozo(4).map(|_| Valor::Otro)?,
        0x05 => l.trozo(1).map(|_| Valor::Otro)?,
        0x06 => {
            let largo = usize::from(l.u16()?);
            l.trozo(largo / 8 + 1).map(|_| Valor::Otro)?
        }
        0x07 => {
            let largo = usize::try_from(l.u32()?).ok()?;
            l.trozo(largo).map(|_| Valor::Otro)?
        }
        0x08 => Valor::Numero(l.u16()?.into()),
        0x09 => Valor::Numero(l.u8()?.into()),
        0x0A => {
            let largo = usize::from(l.u8()?);
            l.trozo(largo).map(|_| Valor::Otro)?
        }
        0x0B => Valor::Numero(l.u64()?),
        0x11..=0x26 => texto(l.trozo(usize::from(clase - 0x10))?),
        _ => return None,
    };
    Some((clave, valor))
}

/// Un archivo tal como lo da un servidor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Fila {
    pub(super) hash: String,
    pub(super) nombre: String,
    pub(super) tamano: u64,
    pub(super) fuentes: u64,
    pub(super) completas: u64,
    /// De 1 (falso) a 5 (excelente); 0, sin nota.
    pub(super) nota: u8,
}

/// Los archivos de un mensaje: trae uno o varios seguidos. Lo que no se entiende corta la lectura y
/// deja lo leído hasta ahí.
pub(super) fn leer_resultados(mensaje: &[u8]) -> Vec<Fila> {
    let mut l = Lector::nuevo(mensaje);
    let mut filas = Vec::new();
    while l.quedan() {
        match leer_fila(&mut l) {
            Some(Some(fila)) => filas.push(fila),
            Some(None) => {}
            None => break,
        }
    }
    filas
}

fn leer_fila(l: &mut Lector<'_>) -> Option<Option<Fila>> {
    if l.trozo(2)? != [EDONKEY, RESULTADO] {
        return None;
    }
    leer_archivo(l)
}

/// La contestación de un servidor a quien ha entrado en él: los archivos y si le quedan más.
pub(super) fn leer_lista(cuerpo: &[u8]) -> Option<(Vec<Fila>, bool)> {
    let mut l = Lector::nuevo(cuerpo);
    let mut filas = Vec::new();
    for _ in 0..l.u32()? {
        match leer_archivo(&mut l) {
            Some(fila) => filas.extend(fila),
            // Lo que no se entiende corta la lectura: vale lo leído.
            None => return Some((filas, false)),
        }
    }
    let quedan = l.u8() == Some(1);
    Some((filas, quedan))
}

/// Uno, con lo suyo. Nada si no se entiende, y sin fila si no dice qué es.
fn leer_archivo(l: &mut Lector<'_>) -> Option<Option<Fila>> {
    let hash = crate::hash::hexadecimal(l.trozo(16)?);
    // Quién lo tiene: solo una de las fuentes, y ya la buscará aMule.
    l.trozo(6)?;
    let cuantas = l.u32()?;
    let (mut nombre, mut bajo, mut alto) = (String::new(), 0_u64, 0_u64);
    let (mut fuentes, mut completas, mut nota) = (0, 0, 0_u8);
    for _ in 0..cuantas {
        match etiqueta(l)? {
            (Some(NOMBRE), Valor::Texto(t)) => nombre = t,
            (Some(TAMANO), Valor::Numero(n)) => bajo = n,
            (Some(TAMANO_ALTO), Valor::Numero(n)) => alto = n,
            (Some(FUENTES), Valor::Numero(n)) => fuentes = n,
            (Some(COMPLETAS), Valor::Numero(n)) => completas = n,
            // Cada punto vale 51: con los cuatro bits bajos basta para saber cuántos son.
            (Some(NOTA), Valor::Numero(n)) => nota = ((n & 0x0F) / 3).min(5) as u8,
            _ => {}
        }
    }
    let nombre: String = nombre
        .trim_start_matches('\u{feff}')
        .chars()
        .filter(|c| !c.is_control())
        .take(300)
        .collect();
    let tamano = alto.min(u64::from(u32::MAX)) << 32 | bajo;
    let vale = !nombre.trim().is_empty() && (1..=TAMANO_MAXIMO).contains(&tamano);
    Some(vale.then_some(Fila {
        hash,
        nombre,
        tamano,
        fuentes: fuentes.min(100_000),
        completas: completas.min(100_000),
        nota,
    }))
}

/// Archivos por los que se pregunta de una vez. Con más, el mensaje no cabe en lo que admiten.
pub(crate) const POR_MENSAJE: usize = 20;

/// «¿Quién tiene estos archivos?». `None` si algún hash no lo es.
pub(super) fn pedir_gente(archivos: &[(String, u64)]) -> Option<Vec<u8>> {
    let mut salida = vec![EDONKEY, PEDIR_GENTE];
    for (hash, tamano) in archivos {
        if hash.len() != 32 {
            return None;
        }
        for i in (0..32).step_by(2) {
            salida.push(u8::from_str_radix(hash.get(i..i + 2)?, 16).ok()?);
        }
        match u32::try_from(*tamano) {
            Ok(corto) => salida.extend(corto.to_le_bytes()),
            // Un cero y luego el tamaño entero: es de más de 4 GB.
            Err(_) => {
                salida.extend(0_u32.to_le_bytes());
                salida.extend(tamano.to_le_bytes());
            }
        }
    }
    Some(salida)
}

/// Cuánta gente tiene cada archivo, según un servidor. De sus direcciones no se guarda nada.
pub(super) fn leer_gente(mensaje: &[u8]) -> Vec<(String, u64)> {
    let mut l = Lector::nuevo(mensaje);
    let mut salen = Vec::new();
    while l.quedan() {
        let Some(uno) = leer_uno(&mut l) else { break };
        salen.push(uno);
    }
    salen
}

fn leer_uno(l: &mut Lector<'_>) -> Option<(String, u64)> {
    if l.trozo(2)? != [EDONKEY, GENTE] {
        return None;
    }
    let hash = crate::hash::hexadecimal(l.trozo(16)?);
    let cuantos = l.u8()?;
    l.trozo(usize::from(cuantos) * 6)?;
    Some((hash, cuantos.into()))
}

/// Lo que un servidor dice de sí.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Estado {
    /// Gente conectada.
    pub usuarios: u32,
    /// Archivos que conoce.
    pub archivos: u32,
    /// Gente que admite; cero, no lo dice.
    pub maximo: u32,
    /// Archivos que apunta de cada persona; cero, no lo dice.
    pub limite: u32,
    /// Lo que tardó en contestar.
    pub ms: u32,
}

pub(super) fn pedir_estado(reto: u32) -> Vec<u8> {
    let mut salida = vec![EDONKEY, PEDIR_ESTADO];
    salida.extend(reto.to_le_bytes());
    salida
}

/// La contestación al estado. Devuelve el reto: sin el nuestro, no la manda quien se preguntó.
pub(super) fn leer_estado(mensaje: &[u8], reto: u32) -> Option<Estado> {
    let mut l = Lector::nuevo(mensaje);
    if l.trozo(2)? != [EDONKEY, ESTADO] || l.u32()? != reto {
        return None;
    }
    let (usuarios, archivos) = (l.u32()?, l.u32()?);
    Some(Estado {
        usuarios,
        archivos,
        maximo: l.u32().unwrap_or(0),
        limite: l.u32().unwrap_or(0),
        ms: 0,
    })
}

/// ¿Ha llegado un servidor a lo más que da de una vez? Cada uno corta en su número (10, 20, 30, 50,
/// 100…), y uno que lo roza también puede tener más.
pub(super) fn a_tope(distintos: &HashSet<String>) -> bool {
    let n = distintos.len();
    n >= 10 && (n.is_multiple_of(10) || n >= 28)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    fn poner_numero(salida: &mut Vec<u8>, clave: u8, n: u32) {
        salida.extend([0x83, clave]);
        salida.extend(n.to_le_bytes());
    }

    /// Una fila como la manda un servidor.
    pub(in crate::ed2k) fn fila(hash: u8, nombre: &str, tamano: u64, fuentes: u32) -> Vec<u8> {
        let mut m = vec![EDONKEY, RESULTADO];
        m.extend([hash; 16]);
        m.extend([1, 2, 3, 4, 5, 6]);
        m.extend(4_u32.to_le_bytes());
        m.extend([0x82, NOMBRE]);
        poner_texto(&mut m, nombre);
        poner_numero(&mut m, TAMANO, tamano as u32);
        poner_numero(&mut m, TAMANO_ALTO, (tamano >> 32) as u32);
        poner_numero(&mut m, FUENTES, fuentes);
        m
    }

    #[test]
    fn la_pregunta_viaja_como_la_entienden_los_servidores() {
        let p = Pregunta::leer("big buck -trailer").expect("pregunta");
        assert_eq!(
            p.cuerpo(Some(Tipo::Video)),
            [
                &[0, 2, 0, 0, 0, 0][..],
                &[1, 3, 0],
                b"big",
                &[1, 4, 0],
                b"buck",
                &[2, 5, 0],
                b"Video",
                &[1, 0, 3],
                &[1, 7, 0],
                b"trailer",
            ]
            .concat()
        );
        let m = Pregunta::leer("ubuntu").expect("una").mensaje(0x92, None);
        assert_eq!(m, [&[0xE3, 0x92, 1, 6, 0][..], b"ubuntu"].concat());
    }

    #[test]
    fn lo_que_se_escribe_no_rompe_la_pregunta() {
        let leida = |t: &str| Pregunta::leer(t).map(|p| p.para_amule(None));
        assert_eq!(
            leida("  «Sintel\" (2010) OR ").as_deref(),
            Some("Sintel 2010")
        );
        assert_eq!(
            leida("ubuntu -server").as_deref(),
            Some("ubuntu NOT server")
        );
        assert_eq!(leida("\"()- -"), None);
        assert_eq!(leida("-solo"), None);
        let larga = "palabra ".repeat(60);
        assert!(Pregunta::leer(&larga).expect("larga").con.len() <= MAX_PALABRAS);
    }

    #[test]
    fn kad_se_pregunta_por_cada_palabra() {
        let p = Pregunta::leer("Ubuntu Desktop 24.04 de").expect("pregunta");
        assert_eq!(p.claves_de_kad(), ["desktop", "ubuntu"]);
        assert_eq!(p.para_amule(None), "Ubuntu Desktop 24.04 de");
        assert_eq!(
            p.para_amule(Some("desktop")),
            "Desktop \"Ubuntu\" \"24.04\" \"de\""
        );
        let tilde = Pregunta::leer("canción española").expect("tilde");
        assert_eq!(
            tilde.sin_tildes().expect("otra").para_amule(None),
            "cancion española"
        );
        assert!(p.sin_tildes().is_none());
    }

    #[test]
    fn lee_varios_archivos_de_un_mensaje_y_los_de_mas_de_4_gb() {
        let mut m = fila(0xAA, "Ubuntu 24.04.iso", 6 << 30, 12);
        m.extend(fila(0xBB, "\u{feff}otro\n.mkv", 7, 1));
        m.extend(fila(0xCC, "", 7, 1));
        let filas = leer_resultados(&m);
        assert_eq!(filas.len(), 2, "sin nombre no vale");
        assert_eq!(filas[0].hash, "aa".repeat(16));
        assert_eq!((filas[0].tamano, filas[0].fuentes), (6 << 30, 12));
        assert_eq!(filas[1].nombre, "otro.mkv");
    }

    #[test]
    fn un_mensaje_roto_no_se_lleva_lo_leido_ni_pide_memoria() {
        let buena = fila(0xAA, "a.iso", 5, 1);
        for corte in 0..buena.len() {
            assert!(leer_resultados(&buena[..corte]).is_empty());
        }
        let mut m = buena.clone();
        m.extend(&buena[..20]);
        assert_eq!(leer_resultados(&m).len(), 1);
        // Dice que trae cuatro mil millones de etiquetas y no trae ninguna.
        let mut mentira = buena[..24].to_vec();
        mentira.extend(u32::MAX.to_le_bytes());
        assert!(leer_resultados(&mentira).is_empty());
    }

    #[test]
    fn se_pregunta_y_se_lee_cuanta_gente_tiene_un_archivo() {
        let (a, b) = ("aa".repeat(16), "bb".repeat(16));
        let m = pedir_gente(&[(a.clone(), 5), (b.clone(), 6 << 30)]).expect("mensaje");
        assert_eq!(m.len(), 2 + 20 + 28);
        assert_eq!(m[18..22], [5, 0, 0, 0]);
        assert_eq!(m[38..42], [0; 4]);
        assert_eq!(pedir_gente(&[("ñ".repeat(16), 5)]), None);
        assert_eq!(pedir_gente(&[("aa".into(), 5)]), None);

        let mut r = [&[EDONKEY, GENTE][..], &[0xAA; 16], &[2], &[7; 12]].concat();
        r.extend([&[EDONKEY, GENTE][..], &[0xBB; 16], &[0]].concat());
        assert_eq!(leer_gente(&r), [(a.clone(), 2), (b, 0)]);
        // Dice que son más de los que caben.
        r.truncate(25);
        assert!(leer_gente(&r).is_empty());
    }

    #[test]
    fn el_estado_solo_vale_con_nuestro_reto() {
        let mut m = vec![EDONKEY, ESTADO];
        for n in [7_u32, 100, 2000, 300, 40, 50] {
            m.extend(n.to_le_bytes());
        }
        let e = leer_estado(&m, 7).expect("estado");
        assert_eq!(
            (e.usuarios, e.archivos, e.maximo, e.limite),
            (100, 2000, 300, 40)
        );
        assert_eq!(leer_estado(&m, 8), None);
        assert!(leer_estado(&m[..14], 7).is_some(), "los antiguos dan menos");
        assert_eq!(leer_estado(&m[..12], 7), None);
    }
}
