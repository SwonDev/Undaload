//! De lo que no se lee, lo que se sabe: torrents, modelos de IA, tipos de letra y música escrita. Solo se
//! miran las cabeceras, aunque el archivo ocupe decenas de gigas.

use std::io::{Read as _, SeekFrom};

use serde::{Deserialize, Serialize};

use undaload_idioma::con_su_coma;

use crate::html::{Pieza, Piezas};
use crate::modelo::una_linea;
use crate::{Falla, Fuente, Res, datos, entidades};

const MAX_LISTA: usize = 20_000;
const MAX_LARGO: usize = 400;

/// Un dato de una ficha.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dato {
    /// Qué es.
    pub nombre: String,
    /// Cuánto o cuál.
    pub valor: String,
}

/// Lo que se sabe de un archivo sin abrirlo del todo.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ficha {
    /// Qué es: «Torrent», «Modelo de IA (GGUF)».
    pub tipo: String,
    /// Cómo se llama por dentro.
    pub titulo: Option<String>,
    /// Lo que hay que saber.
    pub datos: Vec<Dato>,
    /// Cómo se llama la lista de abajo: «Archivos», «Capas».
    pub de_la_lista: String,
    /// Lo que trae, con su medida.
    pub lista: Vec<Dato>,
    /// Es un tipo de letra: se puede enseñar una muestra.
    pub letra: bool,
}

impl Ficha {
    pub(crate) fn nueva(tipo: &str) -> Self {
        Self {
            tipo: tipo.to_owned(),
            ..Self::default()
        }
    }

    /// Añade algo que hay que saber, si no está vacío.
    pub fn dato(&mut self, nombre: &str, valor: impl Into<String>) {
        let valor = recortado(&valor.into());
        if !valor.is_empty() {
            self.datos.push(Dato {
                nombre: nombre.to_owned(),
                valor,
            });
        }
    }

    pub(crate) fn en_lista(&mut self, nombre: String, valor: String) {
        if self.lista.len() < MAX_LISTA {
            self.lista.push(Dato { nombre, valor });
        }
    }
}

/// En una línea, sin letras de control y sin pasarse de largo.
pub(crate) fn recortado(texto: &str) -> String {
    let limpio: String = una_linea(texto)
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    if limpio.chars().count() <= MAX_LARGO {
        return limpio;
    }
    limpio.chars().take(MAX_LARGO).chain(['…']).collect()
}

/// «1.234.567».
pub(crate) fn miles(n: u64) -> String {
    let cifras = n.to_string();
    let mut sale = String::new();
    for (i, c) in cifras.chars().enumerate() {
        if i > 0 && (cifras.len() - i).is_multiple_of(3) {
            sale.push(',');
        }
        sale.push(c);
    }
    con_su_coma(&sale)
}

/// En unidades de mil, como las cuenta macOS.
pub(crate) fn peso(n: u64) -> String {
    const UNIDADES: [&str; 5] = ["bytes", "KB", "MB", "GB", "TB"];
    let (mut valor, mut unidad) = (n as f64, 0);
    while valor >= 1000.0 && unidad + 1 < UNIDADES.len() {
        valor /= 1000.0;
        unidad += 1;
    }
    if unidad == 0 {
        return tf!("{n} bytes");
    }
    format!(
        "{} {}",
        con_su_coma(&format!("{valor:.1}")),
        UNIDADES[unidad]
    )
}

/// La ficha de lo que sea, si es de los que se conocen por su cabecera.
pub(crate) fn leer(
    fuente: &mut dyn Fuente,
    cabeza: &[u8],
    tamano: u64,
    extension: &str,
) -> Res<Option<Ficha>> {
    let ficha = if cabeza.starts_with(b"GGUF") {
        gguf(fuente, tamano)?
    } else if extension == "safetensors" {
        safetensors(fuente, tamano)?
    } else if crate::mapa::fit::lo_es(cabeza) {
        crate::mapa::fit::ficha(&principio(fuente, 256 << 20)?)?
    } else if cabeza.starts_with(b"MThd") {
        midi(&principio(fuente, 32 << 20)?)?
    } else if es_letra(cabeza) {
        letra(&principio(fuente, 128 << 20)?)?
    } else if extension == "torrent" || (cabeza.starts_with(b"d") && tiene(cabeza, b":announce")) {
        torrent(&principio(fuente, 64 << 20)?)?
    } else {
        return Ok(None);
    };
    Ok(Some(ficha))
}

fn tiene(donde: &[u8], que: &[u8]) -> bool {
    donde.windows(que.len()).any(|v| v == que)
}

fn principio(fuente: &mut dyn Fuente, tope: u64) -> Res<Vec<u8>> {
    let mut todo = Vec::new();
    fuente.take(tope).read_to_end(&mut todo)?;
    Ok(todo)
}

// ——— Torrents

enum Ben<'a> {
    Numero(i64),
    Bytes(&'a [u8]),
    Lista(Vec<Ben<'a>>),
    Objeto(Vec<(&'a [u8], Ben<'a>)>),
}

struct Bencode<'a> {
    b: &'a [u8],
    i: usize,
    quedan: usize,
}

impl<'a> Bencode<'a> {
    fn hasta(&mut self, fin: u8) -> Option<&'a str> {
        let largo = self
            .b
            .get(self.i..)?
            .iter()
            .take(24)
            .position(|b| *b == fin)?;
        let dicho = std::str::from_utf8(&self.b[self.i..self.i + largo]).ok()?;
        self.i += largo + 1;
        Some(dicho)
    }

    fn cadena(&mut self) -> Option<&'a [u8]> {
        let largo: usize = self.hasta(b':')?.parse().ok()?;
        let dicho = self.b.get(self.i..self.i.checked_add(largo)?)?;
        self.i += largo;
        Some(dicho)
    }

    fn valor(&mut self, hondo: usize) -> Option<Ben<'a>> {
        self.quedan = self.quedan.checked_sub(1)?;
        if hondo > 32 {
            return None;
        }
        let b = *self.b.get(self.i)?;
        if b.is_ascii_digit() {
            return Some(Ben::Bytes(self.cadena()?));
        }
        self.i += 1;
        match b {
            b'i' => Some(Ben::Numero(self.hasta(b'e')?.parse().ok()?)),
            b'l' => {
                let mut cosas = Vec::new();
                while *self.b.get(self.i)? != b'e' {
                    cosas.push(self.valor(hondo + 1)?);
                }
                self.i += 1;
                Some(Ben::Lista(cosas))
            }
            b'd' => {
                let mut pares = Vec::new();
                while *self.b.get(self.i)? != b'e' {
                    let clave = self.cadena()?;
                    pares.push((clave, self.valor(hondo + 1)?));
                }
                self.i += 1;
                Some(Ben::Objeto(pares))
            }
            _ => None,
        }
    }
}

impl<'a> Ben<'a> {
    fn de(&self, clave: &str) -> Option<&Ben<'a>> {
        match self {
            Self::Objeto(pares) => pares
                .iter()
                .find(|(k, _)| *k == clave.as_bytes())
                .map(|(_, v)| v),
            _ => None,
        }
    }

    fn texto(&self) -> Option<String> {
        match self {
            Self::Bytes(b) => Some(String::from_utf8_lossy(b).into_owned()),
            _ => None,
        }
    }

    fn numero(&self) -> Option<u64> {
        match self {
            Self::Numero(n) => u64::try_from(*n).ok(),
            _ => None,
        }
    }

    fn lista(&self) -> &[Ben<'a>] {
        match self {
            Self::Lista(l) => l,
            _ => &[],
        }
    }
}

fn torrent(b: &[u8]) -> Res<Ficha> {
    let mut lector = Bencode {
        b,
        i: 0,
        quedan: 2_000_000,
    };
    let todo = lector.valor(0).ok_or(Falla::Danado)?;
    let info = todo.de("info").ok_or(Falla::Danado)?;
    let mut f = Ficha::nueva(t!("Torrent"));
    f.titulo = info
        .de("name.utf-8")
        .or_else(|| info.de("name"))
        .and_then(Ben::texto)
        .map(|t| recortado(&t));
    f.de_la_lista = t!("Archivos").to_owned();
    let mut suma = 0_u64;
    let archivos = info.de("files").map(Ben::lista).unwrap_or_default();
    for a in archivos {
        // El relleno entre archivos no es de nadie.
        if a.de("attr")
            .and_then(Ben::texto)
            .is_some_and(|x| x.contains('p'))
        {
            continue;
        }
        let mide = a.de("length").and_then(Ben::numero).unwrap_or(0);
        let ruta = a.de("path.utf-8").or_else(|| a.de("path"));
        let partes: Vec<String> = ruta
            .map(Ben::lista)
            .unwrap_or_default()
            .iter()
            .filter_map(Ben::texto)
            .collect();
        suma = suma.saturating_add(mide);
        f.en_lista(recortado(&partes.join("/")), peso(mide));
    }
    if archivos.is_empty() {
        suma = info.de("length").and_then(Ben::numero).unwrap_or(0);
        if suma == 0 {
            suma = arbol(info.de("file tree"), "", &mut f, 0);
        }
        if f.lista.is_empty() {
            f.en_lista(f.titulo.clone().unwrap_or_default(), peso(suma));
        }
    }
    f.dato(t!("Tamaño"), peso(suma));
    f.dato(t!("Archivos"), miles(f.lista.len() as u64));
    if let Some(n) = info.de("piece length").and_then(Ben::numero) {
        f.dato(t!("Trozos de"), peso(n));
    }
    f.dato(
        t!("Privado"),
        if info.de("private").and_then(Ben::numero) == Some(1) {
            t!("Sí: solo lo reparte su rastreador")
        } else {
            t!("No")
        },
    );
    if let Some(dicho) = todo.de("comment").and_then(Ben::texto) {
        f.dato(t!("Comentario"), dicho);
    }
    if let Some(dicho) = todo.de("created by").and_then(Ben::texto) {
        f.dato(t!("Hecho con"), dicho);
    }
    let mut rastreadores: Vec<String> = todo
        .de("announce-list")
        .map(Ben::lista)
        .unwrap_or_default()
        .iter()
        .flat_map(|g| g.lista().iter().filter_map(Ben::texto))
        .collect();
    if rastreadores.is_empty() {
        rastreadores.extend(todo.de("announce").and_then(Ben::texto));
    }
    match rastreadores.len() {
        0 => f.dato(t!("Rastreadores"), t!("Ninguno: se busca por la red DHT")),
        1 => f.dato(t!("Rastreador"), rastreadores.swap_remove(0)),
        n => f.dato(
            t!("Rastreadores"),
            tf!("{n}, el primero {}", rastreadores[0]),
        ),
    }
    Ok(f)
}

/// Los archivos de un torrent de la versión 2, que van en árbol.
fn arbol(rama: Option<&Ben<'_>>, ruta: &str, f: &mut Ficha, hondo: usize) -> u64 {
    let Some(Ben::Objeto(pares)) = rama.filter(|_| hondo < 32) else {
        return 0;
    };
    let mut suma = 0_u64;
    for (nombre, dentro) in pares {
        if nombre.is_empty() {
            let mide = dentro.de("length").and_then(Ben::numero).unwrap_or(0);
            f.en_lista(recortado(ruta), peso(mide));
            suma = suma.saturating_add(mide);
        } else {
            let nombre = String::from_utf8_lossy(nombre);
            let ruta = if ruta.is_empty() {
                nombre.into_owned()
            } else {
                format!("{ruta}/{nombre}")
            };
            suma = suma.saturating_add(arbol(Some(dentro), &ruta, f, hondo + 1));
        }
    }
    suma
}

// ——— Modelos de IA

struct Bajo<'a> {
    fuente: &'a mut dyn Fuente,
    leido: u64,
}

impl Bajo<'_> {
    /// Lo más que se lee de una cabecera: las palabras de un modelo ocupan unos megas.
    const TOPE: u64 = 256 << 20;

    fn bytes(&mut self, cuantos: u64) -> Res<Vec<u8>> {
        self.leido = self.leido.checked_add(cuantos).ok_or(Falla::Danado)?;
        if self.leido > Self::TOPE {
            return Err(Falla::Demasiado);
        }
        let mut b = Vec::new();
        let n = (&mut *self.fuente).take(cuantos).read_to_end(&mut b)?;
        if n as u64 == cuantos {
            Ok(b)
        } else {
            Err(Falla::Danado)
        }
    }

    fn u32(&mut self) -> Res<u32> {
        let b = self.bytes(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn u64(&mut self) -> Res<u64> {
        let b = self.bytes(8)?;
        b.try_into()
            .map(u64::from_le_bytes)
            .map_err(|_| Falla::Danado)
    }

    fn cadena(&mut self) -> Res<String> {
        let largo = self.u64()?;
        if largo > 64 << 20 {
            return Err(Falla::Danado);
        }
        Ok(String::from_utf8_lossy(&self.bytes(largo)?).into_owned())
    }

    /// Un valor de la cabecera de un GGUF. De las listas solo queda cuántas cosas traen.
    fn valor(&mut self, tipo: u32) -> Res<String> {
        Ok(match tipo {
            0 => self.bytes(1)?[0].to_string(),
            1 => (self.bytes(1)?[0] as i8).to_string(),
            2 | 3 => {
                let b = self.bytes(2)?;
                let n = u16::from_le_bytes([b[0], b[1]]);
                if tipo == 2 {
                    n.to_string()
                } else {
                    (n as i16).to_string()
                }
            }
            4 => self.u32()?.to_string(),
            5 => (self.u32()? as i32).to_string(),
            6 => f32::from_bits(self.u32()?).to_string(),
            7 => if self.bytes(1)?[0] != 0 {
                t!("sí")
            } else {
                "no"
            }
            .to_owned(),
            8 => self.cadena()?,
            9 => {
                let (suyo, cuantas) = (self.u32()?, self.u64()?);
                let ancho = match suyo {
                    0 | 1 | 7 => 1,
                    2 | 3 => 2,
                    4..=6 => 4,
                    10..=12 => 8,
                    8 => {
                        for _ in 0..cuantas {
                            let largo = self.u64()?;
                            self.saltar(largo)?;
                        }
                        0
                    }
                    _ => return Err(Falla::Danado),
                };
                self.saltar(cuantas.checked_mul(ancho).ok_or(Falla::Danado)?)?;
                tf!("{} valores", miles(cuantas))
            }
            10 => self.u64()?.to_string(),
            11 => (self.u64()? as i64).to_string(),
            12 => f64::from_bits(self.u64()?).to_string(),
            _ => return Err(Falla::Danado),
        })
    }

    fn saltar(&mut self, cuantos: u64) -> Res<()> {
        self.leido = self.leido.checked_add(cuantos).ok_or(Falla::Danado)?;
        if self.leido > Self::TOPE {
            return Err(Falla::Demasiado);
        }
        self.fuente
            .seek(SeekFrom::Current(cuantos as i64))
            .map(|_| ())
            .map_err(|_| Falla::Danado)
    }
}

const CUANTIZADO: &[(u32, &str)] = &[
    (0, "F32"),
    (1, "F16"),
    (2, "Q4_0"),
    (3, "Q4_1"),
    (6, "Q5_0"),
    (7, "Q5_1"),
    (8, "Q8_0"),
    (10, "Q2_K"),
    (11, "Q3_K"),
    (12, "Q4_K"),
    (13, "Q5_K"),
    (14, "Q6_K"),
    (16, "IQ2_XXS"),
    (17, "IQ2_XS"),
    (18, "IQ3_XXS"),
    (19, "IQ1_S"),
    (20, "IQ4_NL"),
    (21, "IQ3_S"),
    (22, "IQ3_M"),
    (23, "IQ4_XS"),
    (30, "BF16"),
    (34, "TQ1_0"),
    (35, "TQ2_0"),
    (39, "MXFP4"),
];

fn gguf(fuente: &mut dyn Fuente, tamano: u64) -> Res<Ficha> {
    let mut b = Bajo { fuente, leido: 0 };
    b.bytes(4)?;
    let version = b.u32()?;
    if !(2..=16).contains(&version) {
        return Err(Falla::Danado);
    }
    let (tensores, valores) = (b.u64()?, b.u64()?);
    if tensores > 1_000_000 || valores > 100_000 {
        return Err(Falla::Danado);
    }
    let mut f = Ficha::nueva(t!("Modelo de IA (GGUF)"));
    let mut sabe = std::collections::HashMap::new();
    for _ in 0..valores {
        let clave = b.cadena()?;
        let tipo = b.u32()?;
        let valor = b.valor(tipo)?;
        sabe.insert(clave, valor);
    }
    f.de_la_lista = t!("Capas").to_owned();
    let (mut parametros, mut por_tipo) = (0_u64, std::collections::BTreeMap::<u32, u64>::new());
    for _ in 0..tensores {
        let nombre = b.cadena()?;
        let dimensiones = b.u32()?;
        if dimensiones > 8 {
            return Err(Falla::Danado);
        }
        let mut medidas = Vec::new();
        for _ in 0..dimensiones {
            medidas.push(b.u64()?);
        }
        let tipo = b.u32()?;
        b.u64()?;
        let cuantos = medidas.iter().fold(1_u64, |a, m| a.saturating_mul(*m));
        parametros = parametros.saturating_add(cuantos);
        *por_tipo.entry(tipo).or_default() += cuantos;
        let medidas: Vec<String> = medidas.iter().map(u64::to_string).collect();
        f.en_lista(
            recortado(&nombre),
            format!("{} · {}", medidas.join(" × "), de_tipo(tipo)),
        );
    }
    let dicho = |clave: &str| sabe.get(clave).cloned().unwrap_or_default();
    let suya = dicho("general.architecture");
    let de_la_suya = |que: &str| dicho(&format!("{suya}.{que}"));
    f.titulo = sabe.get("general.name").map(|t| recortado(t));
    f.dato(t!("Tamaño"), peso(tamano));
    f.dato(t!("Familia"), suya.as_str());
    f.dato(t!("Parámetros"), parametros_de(parametros));
    if let Some((tipo, _)) = por_tipo.iter().max_by_key(|(_, n)| **n) {
        f.dato(t!("Precisión"), de_tipo(*tipo));
    }
    for (nombre, que) in [
        (t!("Contexto"), "context_length"),
        (t!("Bloques"), "block_count"),
        (t!("Ancho"), "embedding_length"),
        (t!("Expertos"), "expert_count"),
        (t!("Expertos a la vez"), "expert_used_count"),
    ] {
        let valor = de_la_suya(que);
        let valor = valor.parse().map_or(valor, miles);
        f.dato(nombre, valor);
    }
    f.dato(t!("Palabras"), dicho("tokenizer.ggml.tokens"));
    f.dato(t!("Autor"), dicho("general.author"));
    f.dato(t!("Organización"), dicho("general.organization"));
    f.dato(t!("Licencia, según él"), dicho("general.license"));
    f.dato(t!("Hecho a partir de"), dicho("general.base_model.0.name"));
    f.dato(
        t!("Plantilla de conversación"),
        if sabe.contains_key("tokenizer.chat_template") {
            t!("Sí")
        } else {
            t!("No")
        },
    );
    f.dato(t!("Versión del formato"), version.to_string());
    Ok(f)
}

fn de_tipo(tipo: u32) -> String {
    CUANTIZADO
        .iter()
        .find(|(t, _)| *t == tipo)
        .map_or_else(|| format!("tipo {tipo}"), |(_, n)| (*n).to_owned())
}

/// «7.300 millones».
fn parametros_de(n: u64) -> String {
    match n {
        0..1_000_000 => miles(n),
        n => tf!("{} millones", miles(n / 1_000_000)),
    }
}

fn safetensors(fuente: &mut dyn Fuente, tamano: u64) -> Res<Ficha> {
    let mut b = Bajo { fuente, leido: 0 };
    let largo = b.u64()?;
    if largo > tamano.saturating_sub(8) || largo > 64 << 20 {
        return Err(Falla::Danado);
    }
    let cabecera = String::from_utf8(b.bytes(largo)?).map_err(|_| Falla::Danado)?;
    let json = datos::json(&cabecera, false).ok_or(Falla::Danado)?;
    let mut f = Ficha::nueva(t!("Modelo de IA (safetensors)"));
    f.de_la_lista = t!("Capas").to_owned();
    f.dato(t!("Tamaño"), peso(tamano));
    let (mut parametros, mut capas) = (0_u64, 0_u64);
    let mut tipos = std::collections::BTreeMap::<String, u64>::new();
    let mut i = 1;
    while let Some(nudo) = json.nudos.get(i) {
        let suyos = &json.nudos[i + 1..=i + nudo.debajo as usize];
        let nombre = nudo.clave.clone().unwrap_or_default();
        i += nudo.debajo as usize + 1;
        if nombre == "__metadata__" {
            for dato in suyos.iter().take(40) {
                if let (Some(clave), crate::Valor::Texto(valor)) = (&dato.clave, &dato.valor) {
                    f.dato(&recortado(clave), valor.as_str());
                }
            }
            continue;
        }
        let (mut tipo, mut medidas, mut en_medidas) = (String::new(), Vec::new(), false);
        for dato in suyos {
            if let Some(clave) = &dato.clave {
                en_medidas = clave == "shape";
                if clave == "dtype"
                    && let crate::Valor::Texto(t) = &dato.valor
                {
                    tipo = recortado(t);
                }
            } else if en_medidas && let crate::Valor::Numero(n) = &dato.valor {
                medidas.push(n.parse::<u64>().unwrap_or(0));
            }
        }
        let cuantos = medidas.iter().fold(1_u64, |a, m| a.saturating_mul(*m));
        parametros = parametros.saturating_add(cuantos);
        capas += 1;
        *tipos.entry(tipo.clone()).or_default() += cuantos;
        let medidas: Vec<String> = medidas.iter().map(u64::to_string).collect();
        f.en_lista(
            recortado(&nombre),
            format!("{} · {tipo}", medidas.join(" × ")),
        );
    }
    f.dato(t!("Parámetros"), parametros_de(parametros));
    if let Some((tipo, _)) = tipos.iter().max_by_key(|(_, n)| **n) {
        f.dato(t!("Precisión"), tipo.as_str());
    }
    f.dato(t!("Capas"), miles(capas));
    Ok(f)
}

// ——— Tipos de letra

fn es_letra(b: &[u8]) -> bool {
    b.starts_with(&[0, 1, 0, 0]) && b.get(4) == Some(&0)
        || [&b"OTTO"[..], b"true", b"ttcf", b"wOFF", b"wOF2"]
            .iter()
            .any(|m| b.starts_with(m))
}

fn u16_de(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_be_bytes(
        b.get(i..i.checked_add(2)?)?.try_into().ok()?,
    ))
}

fn u32_de(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_be_bytes(
        b.get(i..i.checked_add(4)?)?.try_into().ok()?,
    ))
}

fn letra(b: &[u8]) -> Res<Ficha> {
    let mut f = Ficha::nueva(t!("Tipo de letra"));
    f.letra = true;
    f.dato(t!("Tamaño"), peso(b.len() as u64));
    if b.starts_with(b"wOF") {
        f.dato(
            t!("Formato"),
            if b[3] == b'2' {
                t!("WOFF2, para la web")
            } else {
                t!("WOFF, para la web")
            },
        );
        return Ok(f);
    }
    let coleccion = b.starts_with(b"ttcf");
    let desde = if coleccion {
        f.dato(
            t!("Letras que trae"),
            u32_de(b, 8).ok_or(Falla::Danado)?.to_string(),
        );
        u32_de(b, 12).ok_or(Falla::Danado)? as usize
    } else {
        0
    };
    let tablas = usize::from(u16_de(b, desde + 4).ok_or(Falla::Danado)?);
    let tabla = |cual: &[u8; 4]| {
        (0..tablas).find_map(|t| {
            let i = desde + 12 + t * 16;
            if b.get(i..i + 4)? != cual {
                return None;
            }
            let (donde, largo) = (u32_de(b, i + 8)? as usize, u32_de(b, i + 12)? as usize);
            b.get(donde..donde.checked_add(largo)?)
        })
    };
    let nombres = tabla(b"name").map(nombres).unwrap_or_default();
    let dicho = |n: u16| nombres.get(&n).cloned().unwrap_or_default();
    let familia = if dicho(16).is_empty() {
        dicho(1)
    } else {
        dicho(16)
    };
    let estilo = if dicho(17).is_empty() {
        dicho(2)
    } else {
        dicho(17)
    };
    f.titulo = Some(una_linea(&format!("{familia} {estilo}"))).filter(|t| !t.is_empty());
    f.dato(t!("Familia"), familia);
    f.dato(t!("Estilo"), estilo);
    f.dato(
        t!("Formato"),
        if b.get(desde..desde + 4) == Some(b"OTTO") {
            t!("OpenType (PostScript)")
        } else {
            "TrueType"
        },
    );
    if let Some(n) = tabla(b"maxp").and_then(|t| u16_de(t, 4)) {
        f.dato(t!("Dibujos"; "de una letra"), miles(u64::from(n)));
    }
    if let Some(n) = tabla(b"OS/2").and_then(|t| u16_de(t, 4)) {
        f.dato(t!("Grosor"), n.to_string());
    }
    f.dato(
        t!("Cambia de forma"),
        if tabla(b"fvar").is_some() {
            t!("Sí: es variable")
        } else {
            ""
        },
    );
    for (nombre, cual) in [
        (t!("Versión"), 5),
        (t!("Diseño"), 9),
        (t!("Fabricante"), 8),
        (t!("Derechos"), 0),
        (t!("Licencia, según ella"), 13),
        (t!("Web"), 11),
    ] {
        f.dato(nombre, dicho(cual));
    }
    Ok(f)
}

/// Los nombres de una letra; de cada uno, en español si está, y si no, en inglés.
fn nombres(t: &[u8]) -> std::collections::HashMap<u16, String> {
    let mut hay = std::collections::HashMap::<u16, (u8, String)>::new();
    let (Some(cuantos), Some(textos)) = (u16_de(t, 2), u16_de(t, 4)) else {
        return std::collections::HashMap::new();
    };
    for n in 0..usize::from(cuantos) {
        let i = 6 + n * 12;
        let campo = |k: usize| u16_de(t, i + k * 2);
        let (Some(sitio), Some(lengua), Some(cual), Some(largo), Some(donde)) =
            (campo(0), campo(2), campo(3), campo(4), campo(5))
        else {
            break;
        };
        let desde = usize::from(textos) + usize::from(donde);
        let Some(b) = t.get(desde..desde + usize::from(largo)) else {
            continue;
        };
        let (gusta, dicho) = if sitio == 1 {
            (
                1,
                encoding_rs::MACINTOSH
                    .decode_without_bom_handling(b)
                    .0
                    .into_owned(),
            )
        } else {
            let gusta = match lengua & 0x3ff {
                0x0a => 4,
                0x09 => 3,
                _ => 2,
            };
            (
                gusta,
                encoding_rs::UTF_16BE
                    .decode_without_bom_handling(b)
                    .0
                    .into_owned(),
            )
        };
        let suyo = hay.entry(cual).or_insert((0, String::new()));
        if gusta > suyo.0 && !dicho.trim().is_empty() {
            *suyo = (gusta, recortado(&dicho));
        }
    }
    hay.into_iter().map(|(k, (_, v))| (k, v)).collect()
}

// ——— Música escrita

/// Los instrumentos de General MIDI, por familias de ocho.
const FAMILIAS: [&str; 16] = [
    "Piano",
    "Percusión afinada",
    "Órgano",
    "Guitarra",
    "Bajo",
    "Cuerda",
    "Conjunto",
    "Metal",
    "Lengüeta",
    "Flauta",
    "Sintetizador solista",
    "Sintetizador de fondo",
    "Efectos de sintetizador",
    "Del mundo",
    "Percusión",
    "Efectos",
];

fn midi(b: &[u8]) -> Res<Ficha> {
    let (tipo, pistas, division) = (
        u16_de(b, 8).ok_or(Falla::Danado)?,
        u16_de(b, 10).ok_or(Falla::Danado)?,
        u16_de(b, 12).ok_or(Falla::Danado)?,
    );
    let mut f = Ficha::nueva(t!("Música MIDI"));
    f.de_la_lista = t!("Pistas").to_owned();
    let mut i = 8 + u32_de(b, 4).ok_or(Falla::Danado)? as usize;
    let mut tempos: Vec<(u64, u32)> = Vec::new();
    let (mut ultimo, mut notas, mut compas) = (0_u64, 0_u64, None);
    for n in 0..pistas {
        if b.get(i..i.saturating_add(4)) != Some(b"MTrk") {
            break;
        }
        let largo = u32_de(b, i + 4).ok_or(Falla::Danado)? as usize;
        let fin = (i + 8).saturating_add(largo).min(b.len());
        let p = pista(&b[i + 8..fin], &mut tempos, &mut compas);
        i = fin;
        ultimo = ultimo.max(p.dura);
        notas += p.notas;
        if tipo == 1 && n == 0 && f.titulo.is_none() {
            f.titulo.clone_from(&p.nombre);
        }
        if p.notas > 0 {
            let suena = match p.familia {
                _ if p.percusion => t!("Batería"),
                Some(familia) => FAMILIAS[usize::from(familia / 8) % 16],
                None => FAMILIAS[0],
            };
            f.en_lista(
                p.nombre.unwrap_or_else(|| tf!("Pista {}", n + 1)),
                match p.notas {
                    1 => tf!("{suena} · 1 nota"),
                    n => tf!("{suena} · {} notas", miles(n)),
                },
            );
        }
    }
    if division & 0x8000 == 0 && division > 0 {
        // Entre un cambio de velocidad y el siguiente, cada negra dura lo que dice el primero.
        tempos.sort_unstable();
        let (mut micros, mut desde, mut negra) = (0.0, 0, 500_000);
        for (cuando, suya) in tempos.iter().copied().chain([(ultimo, 0)]) {
            let hasta = cuando.min(ultimo);
            micros += hasta.saturating_sub(desde) as f64 * f64::from(negra) / f64::from(division);
            (desde, negra) = (hasta, suya);
        }
        let segundos = (micros / 1e6) as u64;
        f.dato(
            t!("Dura"),
            format!("{}:{:02}", segundos / 60, segundos % 60),
        );
        let negra = tempos.first().map_or(500_000, |t| t.1).max(1);
        f.dato(
            t!("Velocidad"),
            tf!("{} negras por minuto", 60_000_000 / negra),
        );
    }
    if let Some((arriba, abajo)) = compas {
        f.dato(t!("Compás"), format!("{arriba}/{abajo}"));
    }
    f.dato(t!("Notas"; "de música"), miles(notas));
    f.dato(t!("Pistas que suenan"), f.lista.len().to_string());
    Ok(f)
}

#[derive(Default)]
struct Pista {
    nombre: Option<String>,
    dura: u64,
    notas: u64,
    familia: Option<u8>,
    percusion: bool,
}

fn pista(b: &[u8], tempos: &mut Vec<(u64, u32)>, compas: &mut Option<(u8, u32)>) -> Pista {
    let mut p = Pista::default();
    let mut i = 0;
    let mut corrido = 0_u8;
    let largo = |i: &mut usize| {
        let mut n = 0_u32;
        for _ in 0..4 {
            let b = *b.get(*i)?;
            *i += 1;
            n = (n << 7) | u32::from(b & 0x7f);
            if b < 0x80 {
                break;
            }
        }
        Some(n)
    };
    while let Some(pasa) = largo(&mut i) {
        p.dura = p.dura.saturating_add(u64::from(pasa));
        let Some(orden) = b.get(i).copied() else {
            break;
        };
        let orden = if orden >= 0x80 {
            i += 1;
            orden
        } else {
            corrido
        };
        match orden {
            0xff => {
                let Some(que) = b.get(i).copied() else { break };
                i += 1;
                let Some(n) = largo(&mut i) else { break };
                let Some(datos) = b.get(i..i.saturating_add(n as usize)) else {
                    break;
                };
                i += n as usize;
                match (que, datos) {
                    (3, d) if p.nombre.is_none() => {
                        let dicho = recortado(&crate::texto::descifrar(d).0);
                        p.nombre = Some(dicho).filter(|d| !d.is_empty());
                    }
                    (0x51, [a, b, c]) if tempos.len() < 10_000 => {
                        tempos.push((p.dura, u32::from_be_bytes([0, *a, *b, *c])));
                    }
                    (0x58, [arriba, abajo, ..]) if *abajo < 8 => {
                        compas.get_or_insert((*arriba, 1 << abajo));
                    }
                    (0x2f, _) => break,
                    _ => {}
                }
            }
            0xf0 | 0xf7 => {
                let Some(n) = largo(&mut i) else { break };
                i = i.saturating_add(n as usize);
            }
            0x80..=0xef => {
                corrido = orden;
                let canal = orden & 0xf;
                match orden >> 4 {
                    9 if b.get(i + 1).is_some_and(|fuerza| *fuerza > 0) => {
                        p.notas += 1;
                        p.percusion |= canal == 9;
                    }
                    0xc => {
                        if let Some(cual) = b.get(i) {
                            p.familia.get_or_insert(*cual);
                        }
                    }
                    _ => {}
                }
                i += if matches!(orden >> 4, 0xc | 0xd) {
                    1
                } else {
                    2
                };
            }
            _ => break,
        }
    }
    p
}

/// MusicXML: de quién es, qué toca cada cual y cuántos compases.
pub(crate) fn partitura(contenido: &str) -> Option<Ficha> {
    let cabeza = &contenido[..contenido.floor_char_boundary(4096)];
    if !cabeza.contains("<score-partwise") && !cabeza.contains("<score-timewise") {
        return None;
    }
    let mut f = Ficha::nueva(t!("Partitura (MusicXML)"));
    f.de_la_lista = t!("Instrumentos").to_owned();
    let mut texto = String::new();
    let (mut compases, mut notas, mut partes) = (0_u64, 0_u64, 0);
    for pieza in Piezas::de(contenido) {
        match pieza {
            Pieza::Abre { nombre, .. } => {
                texto.clear();
                match &*nombre {
                    "part" => partes += 1,
                    // Los compases son los mismos para todos: se cuentan en el primero.
                    "measure" if partes <= 1 => compases += 1,
                    "pitch" => notas += 1,
                    _ => {}
                }
            }
            Pieza::Letras(t) => entidades::poner(t, &mut texto),
            Pieza::Tal(t) => texto.push_str(t),
            Pieza::Cierra(nombre) => {
                match &*nombre {
                    "work-title" | "movement-title" if f.titulo.is_none() => {
                        f.titulo = Some(recortado(&texto)).filter(|t| !t.is_empty());
                    }
                    "creator" => f.dato(t!("Autor"), texto.as_str()),
                    "part-name" => f.en_lista(recortado(&texto), String::new()),
                    "software" => f.dato(t!("Hecha con"), texto.as_str()),
                    "rights" => f.dato(t!("Derechos"), texto.as_str()),
                    _ => {}
                }
                texto.clear();
            }
        }
    }
    f.dato(t!("Compases"), miles(compases));
    f.dato(t!("Notas"; "de música"), miles(notas));
    Some(f)
}
