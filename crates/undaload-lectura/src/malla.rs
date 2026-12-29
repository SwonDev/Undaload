//! Piezas y escenas en tres dimensiones: STL, OBJ, PLY, glTF, VRM, 3MF, 3DS, COLLADA, OFF, FBX, Blender, MagicaVoxel,
//! VRML, X3D, PMX y LightWave. De todas sale lo mismo,
//! triángulos con su color, y de ahí una vista desde donde se pida. No se ejecuta nada ni se buscan los archivos
//! a los que llaman: de lo que falta se avisa.

mod blend;
mod fbx;
mod gltf;
pub(crate) use gltf::base64;
mod juego;
mod mundo;
mod pintar;
mod vox;
mod xml;

use crate::paquete::Paquete;
use crate::{Falla, Fuente, Res};

pub use pintar::{Mirada3d, pintar};

/// Vértices y triángulos que se admiten: una escultura escaneada cabe, y pintarla sigue siendo cosa de un momento.
const MAX_VERTICES: usize = 12_000_000;
const MAX_CARAS: usize = 8_000_000;
const MAX_MALLA: u64 = 1 << 30;

type V3 = [f32; 3];

/// Lo que hay que pintar.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Malla {
    /// Qué es: «Pieza STL».
    pub formato: &'static str,
    puntos: Vec<V3>,
    caras: Vec<[u32; 3]>,
    /// El color de cada cara, si lo trae alguna.
    colores: Vec<[u8; 3]>,
    /// Lo que mide, en sus unidades.
    pub mide: V3,
    /// En qué se mide, si lo dice.
    pub unidad: Option<&'static str>,
    /// Lo que se ha dejado fuera.
    pub reparos: Vec<String>,
    centro: V3,
    radio: f32,
    /// Hacia dónde mira cada cara, de largo uno.
    normales: Vec<V3>,
    /// Lo mismo en cada esquina de cada cara, para que lo curvo no se vea a facetas. Vacío si son demasiadas.
    esquinas: Vec<[V3; 3]>,
}

const GRIS: [u8; 3] = [176, 184, 190];

impl Malla {
    fn nueva(formato: &'static str) -> Self {
        Self {
            formato,
            ..Self::default()
        }
    }

    /// Cuántos triángulos tiene.
    #[must_use]
    pub fn triangulos(&self) -> usize {
        self.caras.len()
    }

    /// Cuántos puntos sueltos tiene, si es una nube sin caras.
    #[must_use]
    pub fn vertices(&self) -> usize {
        self.puntos.len()
    }

    fn punto(&mut self, p: V3) -> Res<()> {
        if self.puntos.len() >= MAX_VERTICES {
            return Err(Falla::Demasiado);
        }
        self.puntos.push(p);
        Ok(())
    }

    fn cara(&mut self, c: [u32; 3], color: Option<[u8; 3]>) -> Res<()> {
        if self.caras.len() >= MAX_CARAS {
            return Err(Falla::Demasiado);
        }
        if let Some(color) = color {
            self.colores.resize(self.caras.len(), GRIS);
            self.colores.push(color);
        } else if !self.colores.is_empty() {
            self.colores.push(GRIS);
        }
        self.caras.push(c);
        Ok(())
    }

    /// Una cara de varios lados, en abanico.
    fn poligono(&mut self, lados: &[u32], color: Option<[u8; 3]>) -> Res<()> {
        for par in lados.windows(2).skip(1) {
            self.cara([lados[0], par[0], par[1]], color)?;
        }
        Ok(())
    }

    /// Quita lo que no se puede pintar y mide lo que queda.
    fn acabar(mut self, z_arriba: bool) -> Res<Self> {
        if z_arriba {
            for p in &mut self.puntos {
                *p = [p[0], p[2], -p[1]];
            }
        }
        let vale: Vec<bool> = self
            .puntos
            .iter()
            .map(|p| p.iter().all(|n| n.is_finite() && n.abs() < 1e15))
            .collect();
        let con_color = !self.colores.is_empty();
        let mut colores = Vec::new();
        let mut caras = Vec::with_capacity(self.caras.len());
        for (i, c) in self.caras.iter().enumerate() {
            if c.iter().all(|v| vale.get(*v as usize) == Some(&true)) {
                caras.push(*c);
                if con_color {
                    colores.push(self.colores.get(i).copied().unwrap_or(GRIS));
                }
            }
        }
        (self.caras, self.colores) = (caras, colores);
        for (p, vale) in self.puntos.iter_mut().zip(&vale) {
            if !vale {
                *p = [0.0; 3];
            }
        }
        if self.puntos.is_empty() {
            return Err(Falla::Vacio);
        }
        let mut caja = [[f32::MAX; 3], [f32::MIN; 3]];
        let mut sumar = |p: &V3| {
            for i in 0..3 {
                caja[0][i] = caja[0][i].min(p[i]);
                caja[1][i] = caja[1][i].max(p[i]);
            }
        };
        if self.caras.is_empty() {
            self.puntos.iter().for_each(&mut sumar);
        } else {
            // Un vértice que no usa nadie no cuenta: descentraría la pieza.
            for c in &self.caras {
                c.iter().for_each(|v| sumar(&self.puntos[*v as usize]));
            }
        }
        for i in 0..3 {
            self.centro[i] = (caja[0][i] + caja[1][i]) / 2.0;
            self.mide[i] = caja[1][i] - caja[0][i];
        }
        self.radio = largo(self.mide) / 2.0;
        if !self.radio.is_finite() || self.radio <= 0.0 {
            return Err(Falla::Vacio);
        }
        self.normales = self
            .caras
            .iter()
            .map(|c| {
                let [a, b, d] = c.map(|v| self.puntos[v as usize]);
                uno(cruz(menos(b, a), menos(d, a)))
            })
            .collect();
        self.suavizar();
        if z_arriba {
            self.mide = [self.mide[0], self.mide[2], self.mide[1]];
        }
        Ok(self)
    }
}

impl Malla {
    /// Junta las caras que se tocan con poco ángulo; las aristas de verdad se quedan como están.
    fn suavizar(&mut self) {
        /// Con más, un triángulo ya ocupa menos que un punto de la pantalla.
        const MAX: usize = 2_000_000;
        /// Coseno del ángulo a partir del cual es una arista.
        const ARISTA: f32 = 0.7;
        if self.caras.len() > MAX {
            return;
        }
        // Un STL repite cada vértice en cada cara: se juntan los que están en el mismo sitio.
        let mut sitios: std::collections::HashMap<[u32; 3], u32> = std::collections::HashMap::new();
        let de: Vec<u32> = self
            .puntos
            .iter()
            .map(|p| {
                let van = sitios.len() as u32;
                *sitios.entry(p.map(|n| (n + 0.0).to_bits())).or_insert(van)
            })
            .collect();
        // Qué caras tocan cada sitio, seguidas en una sola lista.
        let mut empieza = vec![0_u32; sitios.len() + 1];
        drop(sitios);
        for c in &self.caras {
            c.iter()
                .for_each(|v| empieza[de[*v as usize] as usize + 1] += 1);
        }
        for i in 1..empieza.len() {
            empieza[i] += empieza[i - 1];
        }
        let mut llenas = empieza.clone();
        let mut tocan = vec![0_u32; self.caras.len() * 3];
        for (i, c) in self.caras.iter().enumerate() {
            for v in c {
                let s = &mut llenas[de[*v as usize] as usize];
                tocan[*s as usize] = i as u32;
                *s += 1;
            }
        }
        /// De un vértice al que llegan miles de caras, como la punta de un abanico, bastan unas cuantas.
        const MAX_VECINAS: usize = 64;
        self.esquinas = self
            .caras
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let suya = self.normales[i];
                c.map(|v| {
                    let s = de[v as usize] as usize;
                    let vecinas = &tocan[empieza[s] as usize..empieza[s + 1] as usize];
                    let mut suma = suya;
                    for n in vecinas.iter().take(MAX_VECINAS) {
                        let n = self.normales[*n as usize];
                        // Muchas piezas traen caras del revés: cuenta el plano, no el lado.
                        let k = punto(n, suya);
                        if k.abs() > ARISTA {
                            suma = [0, 1, 2].map(|e| suma[e] + n[e] * k.signum());
                        }
                    }
                    uno(suma)
                })
            })
            .collect();
    }
}

fn menos(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cruz(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn punto(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn largo(a: V3) -> f32 {
    punto(a, a).sqrt()
}

fn uno(a: V3) -> V3 {
    let l = largo(a);
    if l > 0.0 { a.map(|n| n / l) } else { [0.0; 3] }
}

/// ¿Es una malla? Por lo que lleva dentro; lo que es texto corriente o un ZIP se mira por su extensión.
#[must_use]
pub fn lo_es(cabeza: &[u8], tamano: u64, nombre: &str) -> bool {
    let extension = crate::extension(nombre);
    let texto = String::from_utf8_lossy(&cabeza[..cabeza.len().min(1024)]);
    let empieza = |que: &str| texto.trim_start().starts_with(que);
    cabeza.starts_with(b"glTF")
        || cabeza.starts_with(b"ply\n")
        || cabeza.starts_with(b"ply\r")
        || es_stl_binario(cabeza, tamano)
        || extension == "stl" && cabeza.len() > 84 && !crate::texto::parece(cabeza)
        || empieza("solid") && texto.contains("facet")
        || (cabeza.starts_with(b"MM") && extension == "3ds")
        || (cabeza.starts_with(b"PK") && extension == "3mf")
        || texto.contains("<COLLADA")
        || extension == "obj" && crate::texto::parece(cabeza) && parece_obj(&texto)
        || extension == "gltf" && empieza("{")
        || extension == "off" && empieza("OFF")
        || fbx::lo_es(cabeza)
        || blend::lo_es(cabeza, &extension)
        || cabeza.starts_with(b"VOX ") && cabeza.get(8..12) == Some(b"MAIN")
        || cabeza.starts_with(b"PMX ")
        || cabeza.starts_with(b"FORM") && matches!(cabeza.get(8..12), Some(b"LWOB" | b"LWO2"))
        || empieza("#VRML V")
        || texto.contains("<X3D")
}

fn parece_obj(texto: &str) -> bool {
    texto.lines().any(|l| {
        ["v ", "vn ", "vt ", "f ", "o ", "g ", "mtllib "]
            .iter()
            .any(|e| l.trim_start().starts_with(e))
    })
}

/// Un STL binario mide justo lo que dicen sus caras; de uno cortado, menos.
fn es_stl_binario(cabeza: &[u8], tamano: u64) -> bool {
    let Some(n) = cabeza.get(80..84) else {
        return false;
    };
    let n = u64::from(u32::from_le_bytes([n[0], n[1], n[2], n[3]]));
    n > 0 && tamano == 84 + n * 50
}

/// Lee una malla. `vecino` es otro archivo que estaba a su lado y su nombre: los puntos de un glTF o los colores de un
/// OBJ.
///
/// # Errors
/// Si no lo es, está dañada, pasa de los límites o no trae nada que pintar.
pub fn leer(
    fuente: &mut dyn Fuente,
    nombre: &str,
    vecino: Option<(&str, &[u8])>,
) -> Result<Malla, Falla> {
    let tamano = fuente.seek(std::io::SeekFrom::End(0))?;
    fuente.rewind()?;
    let extension = crate::extension(nombre);
    let mut marca = [0; 4];
    fuente.read_exact(&mut marca)?;
    fuente.rewind()?;
    if marca.starts_with(b"PK") {
        let mut p = Paquete::abrir(fuente)?;
        return xml::de_3mf(&mut p);
    }
    let b = crate::entero(fuente, tamano, MAX_MALLA)?;
    if b.starts_with(b"glTF") {
        return gltf::binario(&b);
    }
    if b.starts_with(b"ply") {
        return ply(&b);
    }
    if b.starts_with(b"MM") && extension == "3ds" {
        return tresds(&b);
    }
    if blend::lo_es(&b, &extension) {
        return blend::leer(b);
    }
    if fbx::lo_es(&b) {
        return fbx::leer(&b);
    }
    match &b[..4] {
        b"VOX " => return vox::leer(&b),
        b"PMX " => return juego::pmx(&b),
        b"FORM" => return juego::lwo(&b),
        _ => {}
    }
    if es_stl_binario(&b, tamano)
        || (extension == "stl" && !crate::texto::parece(&b[..b.len().min(512)]))
    {
        return stl_binario(&b);
    }
    let texto = crate::texto::descifrar_marcado(&b);
    drop(b);
    if texto.contains("<COLLADA") {
        xml::collada(&texto)
    } else if texto.trim_start().starts_with("#VRML") {
        mundo::vrml(&texto)
    } else if texto.contains("<X3D") {
        mundo::x3d(&texto)
    } else if extension == "gltf" {
        gltf::de_texto(&texto, None, vecino)
    } else if texto.trim_start().starts_with("solid") {
        stl_de_texto(&texto)
    } else if texto.trim_start().starts_with("OFF") {
        off(&texto)
    } else if parece_obj(&texto) {
        obj(&texto, vecino.map(|v| v.1))
    } else {
        Err(Falla::NoEs)
    }
}

fn f32_en(b: &[u8], i: usize) -> Option<f32> {
    Some(f32::from_le_bytes(
        b.get(i..i.checked_add(4)?)?.try_into().ok()?,
    ))
}

fn u16_en(b: &[u8], i: usize) -> Option<usize> {
    let s = b.get(i..i.checked_add(2)?)?;
    Some(usize::from(s[0]) | usize::from(s[1]) << 8)
}

fn stl_binario(b: &[u8]) -> Res<Malla> {
    let mut m = Malla::nueva(t!("Pieza STL"));
    let datos = b.get(84..).ok_or(Falla::Danado)?;
    let dichas = u32::from_le_bytes([b[80], b[81], b[82], b[83]]) as usize;
    // Sin marca ni cuenta que cuadre, lo que decide es si sus números son los de una pieza.
    let con_sentido = datos.as_chunks::<50>().0.iter().take(64).all(|t| {
        (0..12)
            .all(|n| f32_en(t, n * 4).is_some_and(|v| v == 0.0 || (1e-12..1e7).contains(&v.abs())))
    });
    if !con_sentido {
        return Err(Falla::NoEs);
    }
    for t in datos.as_chunks::<50>().0.iter().take(dichas) {
        let base = m.puntos.len() as u32;
        for v in 0..3 {
            let n = |e: usize| f32_en(t, 12 + v * 12 + e * 4).unwrap_or(f32::NAN);
            m.punto([n(0), n(1), n(2)])?;
        }
        // El color de Magics y de SolidView: cinco bits por cada uno.
        let c = u16_en(t, 48).unwrap_or(0);
        let cinco = |de: u32| ((c >> de & 31) * 255 / 31) as u8;
        let color = (c & 0x8000 != 0).then(|| [cinco(10), cinco(5), cinco(0)]);
        m.cara([base, base + 1, base + 2], color)?;
    }
    if datos.len() / 50 < dichas {
        m.reparos
            .push(t!("está cortada: se ve la parte que ha llegado").to_owned());
    }
    m.unidad = Some("mm");
    m.acabar(true)
}

fn stl_de_texto(texto: &str) -> Res<Malla> {
    let mut m = Malla::nueva(t!("Pieza STL"));
    for l in texto.lines() {
        let l = l.trim_start();
        if let Some(resto) = l.strip_prefix("vertex") {
            m.punto(tres(resto).ok_or(Falla::Danado)?)?;
        } else if l.starts_with("endfacet") {
            let n = m.puntos.len() as u32;
            if n >= 3 && n.is_multiple_of(3) {
                m.cara([n - 3, n - 2, n - 1], None)?;
            }
        }
    }
    m.unidad = Some("mm");
    m.acabar(true)
}

/// Los tres primeros números de una línea.
fn tres(linea: &str) -> Option<V3> {
    let mut n = linea.split_whitespace().map(|n| n.parse::<f32>().ok());
    Some([n.next()??, n.next()??, n.next()??])
}

fn off(texto: &str) -> Res<Malla> {
    let mut m = Malla::nueva(t!("Objeto OFF"));
    let mut lineas = texto
        .lines()
        .map(|l| l.split('#').next().unwrap_or_default().trim())
        .filter(|l| !l.is_empty());
    let primera = lineas.next().ok_or(Falla::Danado)?;
    let cuentas = match primera.trim_start_matches("OFF").trim() {
        "" => lineas.next().ok_or(Falla::Danado)?,
        suyas => suyas,
    };
    let mut n = cuentas.split_whitespace().map(str::parse::<usize>);
    let (Some(Ok(vertices)), Some(Ok(caras))) = (n.next(), n.next()) else {
        return Err(Falla::Danado);
    };
    for l in lineas.by_ref().take(vertices.min(MAX_VERTICES)) {
        m.punto(tres(l).ok_or(Falla::Danado)?)?;
    }
    for l in lineas.take(caras) {
        let mut n = l.split_whitespace().map_while(|n| n.parse::<u32>().ok());
        let lados = n.next().unwrap_or(0).min(4096) as usize;
        let suyos: Vec<u32> = n.take(lados).collect();
        if suyos.len() >= 3 {
            m.poligono(&suyos, None)?;
        }
    }
    m.acabar(false)
}

/// Los colores de un OBJ, que van en otro archivo: cada material con el suyo.
fn mtl(b: &[u8]) -> std::collections::HashMap<String, [u8; 3]> {
    let texto = String::from_utf8_lossy(b);
    let (mut suyos, mut actual) = (std::collections::HashMap::new(), String::new());
    for l in texto.lines().take(1_000_000) {
        let l = l.trim();
        if let Some(n) = l.strip_prefix("newmtl ") {
            n.trim().clone_into(&mut actual);
        } else if let Some(c) = l.strip_prefix("Kd ").and_then(tres) {
            let c = c.map(|n| (n.clamp(0.0, 1.0) * 255.0) as u8);
            suyos.insert(actual.clone(), c);
        }
    }
    suyos
}

fn obj(texto: &str, vecino: Option<&[u8]>) -> Res<Malla> {
    let mut m = Malla::nueva(t!("Objeto OBJ"));
    let materiales = vecino.map(mtl).unwrap_or_default();
    let mut color = None;
    let mut faltan = false;
    let mut lados = Vec::new();
    for l in texto.lines() {
        let l = l.trim_start();
        if let Some(resto) = l.strip_prefix("v ") {
            m.punto(tres(resto).ok_or(Falla::Danado)?)?;
        } else if let Some(resto) = l.strip_prefix("f ") {
            lados.clear();
            for trozo in resto.split_whitespace().take(4096) {
                let n: i64 = trozo
                    .split('/')
                    .next()
                    .and_then(|n| n.parse().ok())
                    .unwrap_or(0);
                // Los negativos cuentan hacia atrás desde el último.
                let cual = if n < 0 {
                    m.puntos.len() as i64 + n
                } else {
                    n - 1
                };
                lados.push(u32::try_from(cual).unwrap_or(u32::MAX));
            }
            m.poligono(&lados, color)?;
        } else if let Some(n) = l.strip_prefix("usemtl ") {
            color = materiales.get(n.trim()).copied();
        } else if l.starts_with("mtllib ") {
            faltan = true;
        }
    }
    if faltan {
        let falta = if materiales.is_empty() {
            t!("sus colores y texturas van en otro archivo")
        } else {
            t!("se ve sin sus texturas")
        };
        m.reparos.push(falta.to_owned());
    }
    m.acabar(false)
}

/// Un campo de un PLY: su nombre, cómo se escribe y, si es una lista, cómo se cuenta.
struct Campo {
    nombre: String,
    tipo: String,
    cuenta: Option<String>,
}

fn mide_ply(tipo: &str) -> Option<usize> {
    Some(match tipo {
        "char" | "uchar" | "int8" | "uint8" => 1,
        "short" | "ushort" | "int16" | "uint16" => 2,
        "int" | "uint" | "float" | "int32" | "uint32" | "float32" => 4,
        "double" | "float64" => 8,
        _ => return None,
    })
}

/// De dónde salen los números de un PLY: de sus bytes o de sus palabras.
enum Numeros<'a> {
    Bytes(&'a [u8], bool),
    Palabras(std::str::SplitAsciiWhitespace<'a>),
}

impl Numeros<'_> {
    fn uno(&mut self, tipo: &str) -> Option<f64> {
        match self {
            Self::Palabras(p) => p.next()?.parse().ok(),
            Self::Bytes(b, al_reves) => {
                let (suyo, resto) = b.split_at_checked(mide_ply(tipo)?)?;
                *b = resto;
                let mut o = [0; 8];
                let n = suyo.len();
                o[..n].copy_from_slice(suyo);
                if *al_reves {
                    o[..n].reverse();
                }
                Some(match tipo {
                    "char" | "int8" => f64::from(o[0] as i8),
                    "uchar" | "uint8" => f64::from(o[0]),
                    "short" | "int16" => f64::from(i16::from_le_bytes([o[0], o[1]])),
                    "ushort" | "uint16" => f64::from(u16::from_le_bytes([o[0], o[1]])),
                    "int" | "int32" => f64::from(i32::from_le_bytes([o[0], o[1], o[2], o[3]])),
                    "uint" | "uint32" => f64::from(u32::from_le_bytes([o[0], o[1], o[2], o[3]])),
                    "float" | "float32" => f64::from(f32::from_le_bytes([o[0], o[1], o[2], o[3]])),
                    _ => f64::from_le_bytes(o),
                })
            }
        }
    }
}

fn ply(b: &[u8]) -> Res<Malla> {
    const FIN: &[u8] = b"end_header";
    let fin = b
        .windows(FIN.len())
        .take(64 << 10)
        .position(|v| v == FIN)
        .ok_or(Falla::Danado)?;
    let cabeza = String::from_utf8_lossy(&b[..fin]);
    let salto = b[fin..]
        .iter()
        .position(|b| *b == b'\n')
        .ok_or(Falla::Danado)?;
    let datos = &b[fin + salto + 1..];
    let mut elementos: Vec<(String, usize, Vec<Campo>)> = Vec::new();
    let mut como = "";
    for l in cabeza.lines() {
        let p: Vec<&str> = l.split_whitespace().collect();
        match p[..] {
            ["format", cual, ..] => {
                como = match cual {
                    "ascii" => "ascii",
                    "binary_little_endian" => "le",
                    "binary_big_endian" => "be",
                    _ => return Err(Falla::Danado),
                }
            }
            ["element", nombre, n] => elementos.push((
                nombre.to_owned(),
                n.parse().map_err(|_| Falla::Danado)?,
                Vec::new(),
            )),
            ["property", "list", cuenta, tipo, nombre] => {
                elementos.last_mut().ok_or(Falla::Danado)?.2.push(Campo {
                    nombre: nombre.to_owned(),
                    tipo: tipo.to_owned(),
                    cuenta: Some(cuenta.to_owned()),
                });
            }
            ["property", tipo, nombre] => {
                elementos.last_mut().ok_or(Falla::Danado)?.2.push(Campo {
                    nombre: nombre.to_owned(),
                    tipo: tipo.to_owned(),
                    cuenta: None,
                });
            }
            _ => {}
        }
    }
    let palabras;
    let mut n = match como {
        "ascii" => {
            palabras = String::from_utf8_lossy(datos);
            Numeros::Palabras(palabras.split_ascii_whitespace())
        }
        "le" => Numeros::Bytes(datos, false),
        "be" => Numeros::Bytes(datos, true),
        _ => return Err(Falla::Danado),
    };
    let mut m = Malla::nueva(t!("Objeto PLY"));
    let mut de_vertice: Vec<[u8; 3]> = Vec::new();
    'todo: for (nombre, cuantos, campos) in &elementos {
        if campos.is_empty() {
            continue;
        }
        for _ in 0..*cuantos {
            let (mut p, mut c, mut lados) = ([f32::NAN; 3], None, Vec::new());
            for campo in campos {
                if let Some(cuenta) = &campo.cuenta {
                    let Some(largo) = n.uno(cuenta) else {
                        break 'todo;
                    };
                    let suya = nombre == "face" && campo.nombre.starts_with("vertex_ind");
                    for _ in 0..largo.clamp(0.0, 65_535.0) as u32 {
                        let Some(v) = n.uno(&campo.tipo) else {
                            break 'todo;
                        };
                        if suya {
                            lados.push(v as u32);
                        }
                    }
                    continue;
                }
                let Some(v) = n.uno(&campo.tipo) else {
                    break 'todo;
                };
                // Un color va de cero a 255, o de cero a uno si es un decimal.
                let tono = if campo.tipo.starts_with(['f', 'd']) {
                    (v * 255.0) as u8
                } else {
                    v as u8
                };
                match campo.nombre.as_str() {
                    "x" => p[0] = v as f32,
                    "y" => p[1] = v as f32,
                    "z" => p[2] = v as f32,
                    "red" | "r" => c.get_or_insert(GRIS)[0] = tono,
                    "green" | "g" => c.get_or_insert(GRIS)[1] = tono,
                    "blue" | "b" => c.get_or_insert(GRIS)[2] = tono,
                    _ => {}
                }
            }
            if nombre == "vertex" {
                m.punto(p)?;
                de_vertice.extend(c);
            } else if nombre == "face" && lados.len() >= 3 {
                let suyo = c.or_else(|| de_vertice.get(lados[0] as usize).copied());
                m.poligono(&lados, suyo)?;
            }
        }
    }
    let dichos: usize = elementos
        .iter()
        .filter(|e| e.0 == "vertex")
        .map(|e| e.1)
        .sum();
    if m.puntos.len() < dichos {
        m.reparos
            .push(t!("está cortado: se ve la parte que ha llegado").to_owned());
    }
    // Una nube de puntos lleva el color en cada uno.
    if m.caras.is_empty() && de_vertice.len() == m.puntos.len() {
        m.colores = de_vertice;
        let colores = std::mem::take(&mut m.colores);
        let mut m = m.acabar(false)?;
        m.colores = colores;
        return Ok(m);
    }
    m.acabar(false)
}

/// Un 3DS: bloques dentro de bloques, cada uno con su número y lo que mide.
fn tresds(b: &[u8]) -> Res<Malla> {
    let mut m = Malla::nueva(t!("Objeto 3DS"));
    let mut pendientes = vec![(0, b.len(), 0_u32)];
    let mut mirados = 0;
    while let Some((mut i, fin, mut base)) = pendientes.pop() {
        while i + 6 <= fin {
            mirados += 1;
            if mirados > 1_000_000 {
                return Err(Falla::Danado);
            }
            let (Some(cual), Some(bajo), Some(alto)) =
                (u16_en(b, i), u16_en(b, i + 2), u16_en(b, i + 4))
            else {
                break;
            };
            let mide = bajo | alto << 16;
            if mide < 6 {
                break;
            }
            let acaba = (i + mide).min(fin);
            match cual {
                0x4D4D | 0x3D3D | 0x4100 => pendientes.push((i + 6, acaba, m.puntos.len() as u32)),
                // Delante lleva su nombre.
                0x4000 => {
                    let nombre = b[i + 6..acaba].iter().position(|b| *b == 0).unwrap_or(0);
                    pendientes.push((i + 7 + nombre, acaba, m.puntos.len() as u32));
                }
                0x4110 => {
                    base = m.puntos.len() as u32;
                    for v in 0..u16_en(b, i + 6).unwrap_or(0) {
                        let n = |e: usize| f32_en(b, i + 8 + v * 12 + e * 4);
                        let (Some(x), Some(y), Some(z)) = (n(0), n(1), n(2)) else {
                            break;
                        };
                        m.punto([x, y, z])?;
                    }
                }
                0x4120 => {
                    for v in 0..u16_en(b, i + 6).unwrap_or(0) {
                        let n = |e: usize| Some(base + u16_en(b, i + 8 + v * 8 + e * 2)? as u32);
                        let (Some(x), Some(y), Some(z)) = (n(0), n(1), n(2)) else {
                            break;
                        };
                        m.cara([x, y, z], None)?;
                    }
                }
                _ => {}
            }
            i = acaba;
        }
    }
    m.acabar(true)
}

#[cfg(test)]
mod pruebas;
