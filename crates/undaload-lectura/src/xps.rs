//! XPS y OpenXPS, el «PDF» de Windows: un ZIP con cada página dibujada en XML. Aquí se pasa a un PDF, con sus letras, sus
//! trazos y sus imágenes, y así se busca, se copia y se anota como en los demás. No se pide nada de fuera.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::io::Write as _;
use std::rc::Rc;
use std::time::{Duration, Instant};

use crate::arbol::{self, IGUAL, Matriz, Nodo, junta, numeros};
use crate::html::{Pieza, Piezas, atributo};
use crate::letra::Letra;
use crate::paquete::{Paquete, junto_a};
use crate::{Falla, Fuente, Res};

const MAX_PAGINAS: usize = 5000;
/// Lo que ocupan las órdenes de todas las páginas, sin comprimir.
const MAX_ORDENES: usize = 512 << 20;
/// Lo que ocupa el PDF.
const MAX_PDF: usize = 1 << 30;
const PLAZO: Duration = Duration::from_secs(40);
/// Display P3, como lo dice un PDF.
const P3: &str = "[/CalRGB<</WhitePoint[.9505 1 1.089]/Gamma[2.2 2.2 2.2]\
                  /Matrix[.48657 .22897 0 .26567 .69174 .04511 .19822 .07929 1.04394]>>]";
/// Las veces que se repite un dibujo que hace de azulejo.
const MAX_AZULEJOS: f64 = 2000.0;

/// Una imagen sin comprimir, en Display P3: de cada punto, sus tres colores en una lista y lo opaco que es en otra.
pub struct Puntos {
    pub ancho: u32,
    pub alto: u32,
    pub color: Vec<u8>,
    /// Nada, si es toda opaca.
    pub opaco: Option<Vec<u8>>,
}

/// Quien abre las imágenes que un PDF no lleva tal cual.
pub type Fotos<'a> = &'a mut dyn FnMut(&[u8]) -> Option<Puntos>;

/// ¿Acaba como uno?
#[must_use]
pub fn se_llama(nombre: &str) -> bool {
    let extension = crate::extension(nombre);
    matches!(extension.as_str(), "xps" | "oxps")
}

/// ¿Es uno? Por fuera es un ZIP cualquiera.
#[must_use]
pub fn lo_es(fuente: &mut dyn Fuente) -> bool {
    Paquete::abrir(fuente).is_ok_and(|mut p| principio(&mut p).is_some())
}

/// El documento, ya en PDF.
///
/// # Errors
/// Si no lo es, está dañado, no trae páginas o, con [`Falla::Demasiado`], pasa de los topes.
pub fn a_pdf(fuente: &mut dyn Fuente, fotos: Fotos<'_>) -> Res<Vec<u8>> {
    let mut p = Paquete::abrir(fuente)?;
    let principio = principio(&mut p).ok_or(Falla::NoEs)?;
    let paginas = paginas(&mut p, &principio)?;
    if paginas.is_empty() {
        return Err(Falla::Vacio);
    }
    let taller = Taller {
        p,
        fotos,
        pdf: Pdf::default(),
        letras: HashMap::new(),
        imagenes: HashMap::new(),
        opacos: BTreeMap::new(),
        ordenes: 0,
        acaba: Instant::now() + PLAZO,
    };
    taller.todo(&paginas)
}

/// Dónde empieza el documento, según la primera relación del paquete.
fn principio(p: &mut Paquete<'_>) -> Option<String> {
    let relaciones = p.texto("_rels/.rels").ok()?;
    let suya = Piezas::de(&relaciones).find_map(|pieza| match pieza {
        Pieza::Abre { atributos, .. }
            if atributo(atributos, "Type").is_some_and(|t| t.ends_with("/fixedrepresentation")) =>
        {
            atributo(atributos, "Target")
        }
        _ => None,
    });
    suya.map(|s| junto_a("", &s))
}

/// Una pieza entera. Las hay partidas en trozos, para poder imprimirlas mientras llegan.
fn parte(p: &mut Paquete<'_>, nombre: &str) -> Res<Vec<u8>> {
    if p.tiene(nombre) {
        return p.leer(nombre, crate::paquete::MAX_PIEZA);
    }
    let mut todo = Vec::new();
    for i in 0..10_000 {
        let ultimo = format!("{nombre}/[{i}].last.piece");
        let acaba = p.tiene(&ultimo);
        let cual = if acaba {
            ultimo
        } else {
            format!("{nombre}/[{i}].piece")
        };
        todo.extend(p.leer(&cual, crate::paquete::MAX_PIEZA)?);
        if acaba {
            return Ok(todo);
        }
    }
    Err(Falla::Danado)
}

fn marcado(p: &mut Paquete<'_>, nombre: &str) -> Res<String> {
    Ok(crate::texto::descifrar_marcado(&parte(p, nombre)?))
}

fn paginas(p: &mut Paquete<'_>, principio: &str) -> Res<Vec<String>> {
    let citas = |marcado: &str, cual: &str| -> Vec<String> {
        Piezas::de(marcado)
            .filter_map(|pieza| match pieza {
                Pieza::Abre {
                    nombre, atributos, ..
                } if nombre == cual => atributo(atributos, "Source"),
                _ => None,
            })
            .collect()
    };
    let mut todas = Vec::new();
    for documento in citas(&marcado(p, principio)?, "documentreference") {
        let documento = junto_a(principio, &documento);
        for pagina in citas(&marcado(p, &documento)?, "pagecontent") {
            if todas.len() >= MAX_PAGINAS {
                return Err(Falla::Demasiado);
            }
            todas.push(junto_a(&documento, &pagina));
        }
    }
    Ok(todas)
}

// ---------------------------------------------------------------------------------------------- el marcado

/// Lo que va en una etiqueta aparte: `<Path.Fill>` es el `Fill` de `<Path>`.
fn suyo<'b, 'a>(n: &'b Nodo<'a>, cual: &str) -> Option<&'b Nodo<'a>> {
    n.hijos
        .iter()
        .find(|h| {
            h.nombre
                .strip_prefix(&*n.nombre)
                .is_some_and(|r| r.strip_prefix('.') == Some(cual))
        })?
        .hijos
        .first()
}

fn matriz(t: &str) -> Option<Matriz> {
    numeros(t).try_into().ok()
}

fn poner(o: &mut String, que: &[f64], orden: &str) {
    for n in que {
        // Sin los ceros de la derecha: hay páginas con cientos de miles de números.
        let t = format!("{n:.4}");
        let t = t.trim_end_matches('0').trim_end_matches('.');
        o.push_str(if t.is_empty() || t == "-0" { "0" } else { t });
        o.push(' ');
    }
    o.push_str(orden);
    o.push('\n');
}

// ------------------------------------------------------------------------------------------------ trazos

/// Un trazo en las órdenes de un PDF, y si se rellena por la regla de pares.
#[derive(Default)]
pub(crate) struct Trazo {
    ordenes: String,
    pares: bool,
    /// Lo que ocupa: x, y, x, y.
    pub(crate) caja: Option<[f64; 4]>,
}

impl Trazo {
    fn punto(&mut self, p: [f64; 2]) {
        let c = self.caja.get_or_insert([p[0], p[1], p[0], p[1]]);
        *c = [
            c[0].min(p[0]),
            c[1].min(p[1]),
            c[2].max(p[0]),
            c[3].max(p[1]),
        ];
    }

    pub(crate) fn mover(&mut self, p: [f64; 2]) {
        self.punto(p);
        poner(&mut self.ordenes, &p, "m");
    }

    pub(crate) fn recta(&mut self, p: [f64; 2]) {
        self.punto(p);
        poner(&mut self.ordenes, &p, "l");
    }

    pub(crate) fn curva(&mut self, a: [f64; 2], b: [f64; 2], c: [f64; 2]) {
        for p in [a, b, c] {
            self.punto(p);
        }
        poner(
            &mut self.ordenes,
            &[a[0], a[1], b[0], b[1], c[0], c[1]],
            "c",
        );
    }

    /// Con un solo punto de tiro, que en un PDF son dos.
    pub(crate) fn cuadratica(&mut self, desde: [f64; 2], tira: [f64; 2], hasta: [f64; 2]) {
        let entre = |a: [f64; 2]| {
            [
                a[0] + (tira[0] - a[0]) * 2.0 / 3.0,
                a[1] + (tira[1] - a[1]) * 2.0 / 3.0,
            ]
        };
        self.curva(entre(desde), entre(hasta), hasta);
    }

    /// Un arco de elipse, en trozos de un cuarto de vuelta como mucho.
    fn arco(
        &mut self,
        de: [f64; 2],
        radio: [f64; 2],
        gira: f64,
        largo: bool,
        reloj: bool,
        a: [f64; 2],
    ) {
        let (mut rx, mut ry) = (radio[0].abs(), radio[1].abs());
        if rx < 1e-6 || ry < 1e-6 || de == a {
            return self.recta(a);
        }
        let (sen, cos) = gira.to_radians().sin_cos();
        let (dx, dy) = ((de[0] - a[0]) / 2.0, (de[1] - a[1]) / 2.0);
        let (x, y) = (cos * dx + sen * dy, cos * dy - sen * dx);
        let cabe = (x / rx).powi(2) + (y / ry).powi(2);
        if cabe > 1.0 {
            rx *= cabe.sqrt();
            ry *= cabe.sqrt();
        }
        let abajo = (rx * y).powi(2) + (ry * x).powi(2);
        let k = (((rx * ry).powi(2) - abajo) / abajo).max(0.0).sqrt();
        let k = if largo == reloj { -k } else { k };
        let (cx, cy) = (k * rx * y / ry, -k * ry * x / rx);
        let centro = [
            cos * cx - sen * cy + f64::midpoint(de[0], a[0]),
            sen * cx + cos * cy + f64::midpoint(de[1], a[1]),
        ];
        let empieza = ((y - cy) / ry).atan2((x - cx) / rx);
        let mut barre = ((-y - cy) / ry).atan2((-x - cx) / rx) - empieza;
        let vuelta = std::f64::consts::TAU;
        if reloj && barre < 0.0 {
            barre += vuelta;
        } else if !reloj && barre > 0.0 {
            barre -= vuelta;
        }
        let trozos = (barre.abs() / std::f64::consts::FRAC_PI_2)
            .ceil()
            .clamp(1.0, 4.0);
        let paso = barre / trozos;
        let tira = 4.0 / 3.0 * (paso / 4.0).tan();
        let en = |t: f64, s: f64| {
            let (st, ct) = t.sin_cos();
            let (x, y) = (rx * (ct - s * st), ry * (st + s * ct));
            [centro[0] + cos * x - sen * y, centro[1] + sen * x + cos * y]
        };
        let mut t = empieza;
        for i in 0..trozos as usize {
            let sigue = t + paso;
            let fin = if i + 1 == trozos as usize {
                a
            } else {
                en(sigue, 0.0)
            };
            self.curva(en(t, tira), en(sigue, -tira), fin);
            t = sigue;
        }
    }

    /// ¿Le falta cerrarse?
    pub(crate) fn abierto(&self) -> bool {
        !self.ordenes.is_empty() && !self.ordenes.ends_with("h\n")
    }

    pub(crate) fn cerrar(&mut self) {
        self.ordenes.push_str("h\n");
    }

    /// El que va escrito en letras: «M 0,0 L 10,0 A 5,5 0 0 1 …».
    fn de_letras(t: &str) -> Self {
        let mut s = Self::default();
        s.seguir(t);
        s
    }

    /// Añade uno escrito en letras.
    pub(crate) fn seguir(&mut self, t: &str) {
        let s = self;
        s.pares = true;
        let mut resto = t.trim();
        if let Some(r) = resto.strip_prefix(['F', 'f']) {
            let r = r.trim_start();
            s.pares = !r.starts_with('1');
            resto = r.get(1..).unwrap_or("");
        }
        let (mut va, mut empieza, mut tira) = ([0.0; 2], [0.0; 2], None);
        while let Some(i) = resto.find(|c: char| c.is_ascii_alphabetic() && !matches!(c, 'e' | 'E'))
        {
            let orden = resto.as_bytes()[i];
            resto = &resto[i + 1..];
            let fin = resto
                .find(|c: char| c.is_ascii_alphabetic() && !matches!(c, 'e' | 'E'))
                .unwrap_or(resto.len());
            let n = pegados(&resto[..fin]);
            let relativa = orden.is_ascii_lowercase();
            let lleva = match orden.to_ascii_uppercase() {
                b'M' | b'L' => 2,
                b'H' | b'V' => 1,
                b'C' => 6,
                b'Q' | b'S' => 4,
                b'A' => 7,
                b'Z' => {
                    s.cerrar();
                    (va, tira) = (empieza, None);
                    continue;
                }
                _ => break,
            };
            for (i, n) in n.chunks_exact(lleva).enumerate() {
                let suma = |x: f64, y: f64| {
                    if relativa {
                        [va[0] + x, va[1] + y]
                    } else {
                        [x, y]
                    }
                };
                let mut otra_tira = None;
                let hasta = match orden.to_ascii_uppercase() {
                    b'M' if i == 0 => {
                        let p = suma(n[0], n[1]);
                        s.mover(p);
                        empieza = p;
                        p
                    }
                    b'H' => [if relativa { va[0] + n[0] } else { n[0] }, va[1]],
                    b'V' => [va[0], if relativa { va[1] + n[0] } else { n[0] }],
                    b'C' => {
                        let b = suma(n[2], n[3]);
                        let c = suma(n[4], n[5]);
                        s.curva(suma(n[0], n[1]), b, c);
                        otra_tira = Some(b);
                        c
                    }
                    b'S' => {
                        let t: [f64; 2] = tira.unwrap_or(va);
                        let (b, c) = (suma(n[0], n[1]), suma(n[2], n[3]));
                        s.curva([va[0] * 2.0 - t[0], va[1] * 2.0 - t[1]], b, c);
                        otra_tira = Some(b);
                        c
                    }
                    b'Q' => {
                        let c = suma(n[2], n[3]);
                        s.cuadratica(va, suma(n[0], n[1]), c);
                        c
                    }
                    b'A' => {
                        let c = suma(n[5], n[6]);
                        s.arco(va, [n[0], n[1]], n[2], n[3] != 0.0, n[4] != 0.0, c);
                        c
                    }
                    _ => suma(n[0], n[1]),
                };
                if matches!(orden.to_ascii_uppercase(), b'L' | b'H' | b'V')
                    || orden.eq_ignore_ascii_case(&b'M') && i > 0
                {
                    s.recta(hasta);
                }
                (va, tira) = (hasta, otra_tira);
            }
        }
    }

    /// Como lo quiere un SVG, llevado a otro sitio.
    pub(crate) fn en_svg(&self, m: Matriz) -> String {
        let mut s = String::new();
        for linea in self.ordenes.lines() {
            let puntos = numeros(linea);
            let orden = match linea.as_bytes().last() {
                Some(b'm') => 'M',
                Some(b'l') => 'L',
                Some(b'c') => 'C',
                _ => 'Z',
            };
            s.push(orden);
            for (i, [x, y]) in puntos.as_chunks::<2>().0.iter().enumerate() {
                if i > 0 {
                    s.push(' ');
                }
                let _ = write!(
                    s,
                    "{} {}",
                    crate::dibujos::n(x * m[0] + y * m[2] + m[4]),
                    crate::dibujos::n(x * m[1] + y * m[3] + m[5])
                );
            }
        }
        s
    }

    /// El que va en etiquetas: `<PathGeometry>`.
    fn de_nodo(n: &Nodo<'_>) -> (Self, Matriz) {
        let mut s = n
            .dice("Figures")
            .map(|t| Self::de_letras(&t))
            .unwrap_or_default();
        s.pares = n.dice("FillRule").is_none_or(|r| r != "NonZero");
        for figura in n.hijos.iter().filter(|h| h.nombre == "pathfigure") {
            let par = |t: Option<String>| -> Vec<[f64; 2]> {
                numeros(&t.unwrap_or_default()).as_chunks().0.to_vec()
            };
            let mut va = par(figura.dice("StartPoint"))
                .first()
                .copied()
                .unwrap_or_default();
            s.mover(va);
            for h in &figura.hijos {
                let puntos = par(h.dice("Points"));
                match &*h.nombre {
                    "polylinesegment" => puntos.iter().for_each(|p| s.recta(*p)),
                    "polybeziersegment" => {
                        for c in puntos.as_chunks::<3>().0 {
                            s.curva(c[0], c[1], c[2]);
                        }
                    }
                    "polyquadraticbeziersegment" => {
                        for c in puntos.as_chunks::<2>().0 {
                            s.cuadratica(va, c[0], c[1]);
                            va = c[1];
                        }
                    }
                    "arcsegment" => {
                        let hasta = par(h.dice("Point")).first().copied().unwrap_or(va);
                        let radio = par(h.dice("Size")).first().copied().unwrap_or_default();
                        let si =
                            |cual, vale| h.dice(cual).is_some_and(|v| v.eq_ignore_ascii_case(vale));
                        let gira = h.numero("RotationAngle").unwrap_or(0.0);
                        s.arco(
                            va,
                            radio,
                            gira,
                            si("IsLargeArc", "true"),
                            si("SweepDirection", "Clockwise"),
                            hasta,
                        );
                        va = hasta;
                    }
                    _ => {}
                }
                va = puntos.last().copied().unwrap_or(va);
            }
            if figura
                .dice("IsClosed")
                .is_some_and(|v| v.eq_ignore_ascii_case("true"))
            {
                s.cerrar();
            }
        }
        let m = n.dice("Transform").and_then(|t| matriz(&t));
        (s, m.or_else(|| transforma(n)).unwrap_or(IGUAL))
    }
}

/// Los números de un trazo, que a veces van sin separar: «10-5.5.5».
fn pegados(t: &str) -> Vec<f64> {
    let b = t.as_bytes();
    let (mut n, mut i) = (Vec::new(), 0);
    while i < b.len() {
        let desde = i;
        if matches!(b[i], b'+' | b'-') {
            i += 1;
        }
        let mut punto = false;
        while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.' && !punto) {
            punto |= b[i] == b'.';
            i += 1;
        }
        if i > desde && i < b.len() && matches!(b[i], b'e' | b'E') {
            i += 1;
            if i < b.len() && matches!(b[i], b'+' | b'-') {
                i += 1;
            }
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
        }
        match t.get(desde..i).and_then(|t| t.parse::<f64>().ok()) {
            Some(x) if x.is_finite() => n.push(x.clamp(-1e7, 1e7)),
            _ => i = i.max(desde + 1),
        }
    }
    n
}

/// `<X.RenderTransform><MatrixTransform Matrix="…"/></X.RenderTransform>`, o el `X.Transform` de un pincel.
fn transforma(n: &Nodo<'_>) -> Option<Matriz> {
    let suyo = suyo(n, "rendertransform").or_else(|| suyo(n, "transform"))?;
    matriz(&suyo.dice("Matrix")?)
}

// ---------------------------------------------------------------------------------------------- colores

/// Rojo, verde, azul y lo opaco que es, de cero a uno.
fn color(t: &str) -> Option<[f64; 4]> {
    let t = t.trim();
    if let Some(r) = t.strip_prefix("sc#") {
        // Los de esta clase van en luz, y los de un PDF, como se ven.
        let ve = |n: f64| {
            let n = n.clamp(0.0, 1.0);
            if n <= 0.003_130_8 {
                n * 12.92
            } else {
                1.055 * n.powf(1.0 / 2.4) - 0.055
            }
        };
        return match numeros(r)[..] {
            [r, g, b] => Some([ve(r), ve(g), ve(b), 1.0]),
            [a, r, g, b] => Some([ve(r), ve(g), ve(b), a.clamp(0.0, 1.0)]),
            _ => None,
        };
    }
    if let Some(r) = t.strip_prefix("ContextColor ") {
        // Con el perfil de una impresora. Sin él, lo más parecido.
        let n = numeros(r.trim_start().split_once(' ')?.1);
        let n: Vec<f64> = n.into_iter().map(|n| n.clamp(0.0, 1.0)).collect();
        return match n[..] {
            [a, gris] => Some([gris, gris, gris, a]),
            [a, r, g, b] => Some([r, g, b, a]),
            [a, c, m, y, k, ..] => {
                let ve = |n: f64| (1.0 - n) * (1.0 - k);
                Some([ve(c), ve(m), ve(y), a])
            }
            _ => None,
        };
    }
    let h = t.strip_prefix('#')?;
    let n = u32::from_str_radix(h, 16).ok()?;
    let en = |i: u32| f64::from(n >> i & 0xff) / 255.0;
    match h.len() {
        6 => Some([en(16), en(8), en(0), 1.0]),
        8 => Some([en(16), en(8), en(0), en(24)]),
        _ => None,
    }
}

// ------------------------------------------------------------------------------------------------ el PDF

/// Los objetos de un PDF, según se hacen.
#[derive(Default)]
struct Pdf {
    objetos: Vec<Vec<u8>>,
    ocupa: usize,
}

impl Pdf {
    /// Guarda el sitio de uno que se escribe después.
    fn hueco(&mut self) -> usize {
        self.objetos.push(Vec::new());
        self.objetos.len()
    }

    fn escribir(&mut self, cual: usize, que: Vec<u8>) {
        self.ocupa += que.len();
        self.objetos[cual - 1] = que;
    }

    fn objeto(&mut self, que: impl Into<Vec<u8>>) -> usize {
        let cual = self.hueco();
        self.escribir(cual, que.into());
        cual
    }

    fn chorro(&mut self, dice: &str, datos: &[u8]) -> usize {
        let mut que = format!("<<{dice}/Length {}>>\nstream\n", datos.len()).into_bytes();
        que.extend(datos);
        que.extend(b"\nendstream");
        self.objeto(que)
    }

    fn comprimido(&mut self, dice: &str, datos: &[u8]) -> Res<usize> {
        let mut c = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        c.write_all(datos)?;
        Ok(self.chorro(&format!("{dice}/Filter/FlateDecode"), &c.finish()?))
    }

    fn acabar(self, raiz: usize, suyos: usize) -> Vec<u8> {
        let mut b = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
        let mut sitios = Vec::with_capacity(self.objetos.len());
        for (i, o) in self.objetos.iter().enumerate() {
            sitios.push(b.len());
            b.extend(format!("{} 0 obj\n", i + 1).bytes());
            b.extend(o);
            b.extend(b"\nendobj\n");
        }
        let tabla = b.len();
        b.extend(format!("xref\n0 {}\n0000000000 65535 f \n", sitios.len() + 1).bytes());
        for s in &sitios {
            b.extend(format!("{s:010} 00000 n \n").bytes());
        }
        let n = sitios.len() + 1;
        b.extend(
            format!("trailer\n<</Size {n}/Root {raiz} 0 R/Info {suyos} 0 R>>\nstartxref\n{tabla}\n%%EOF\n").bytes(),
        );
        b
    }
}

/// Un texto del documento, para sus datos.
fn cadena(t: &str) -> String {
    let mut s = "<FEFF".to_owned();
    for u in t.encode_utf16() {
        let _ = write!(s, "{u:04X}");
    }
    s.push('>');
    s
}

// ------------------------------------------------------------------------------------------- las páginas

/// Una letra del documento, con lo que se ha usado de ella.
struct Tipo {
    objeto: usize,
    letra: Letra,
    /// Qué dice cada dibujo que se ha usado.
    dice: BTreeMap<u16, String>,
}

struct Taller<'a, 'b> {
    p: Paquete<'a>,
    fotos: Fotos<'b>,
    pdf: Pdf,
    letras: HashMap<String, Option<usize>>,
    imagenes: HashMap<String, Option<(usize, [f64; 2])>>,
    /// Lo opaco, en milésimas, y su objeto.
    opacos: BTreeMap<u16, usize>,
    ordenes: usize,
    acaba: Instant,
}

/// Una página que se está escribiendo.
struct Hoja<'n> {
    o: String,
    donde: String,
    /// Lo que usa, por clase y nombre.
    usa: BTreeMap<(&'static str, String), usize>,
    /// Lo que se define una vez y se cita: `{StaticResource b0}`.
    recursos: Vec<Rc<HashMap<String, &'n Nodo<'n>>>>,
    tipos: BTreeMap<usize, Tipo>,
}

impl<'n> Hoja<'n> {
    fn citado(&self, valor: &str) -> Option<&'n Nodo<'n>> {
        let clave = valor
            .trim()
            .strip_prefix("{StaticResource")?
            .trim()
            .trim_end_matches('}')
            .trim();
        self.recursos
            .iter()
            .rev()
            .find_map(|r| r.get(clave).copied())
    }

    /// Lo que se pone en un atributo, citado, o en su etiqueta.
    fn uno(&self, n: &'n Nodo<'n>, atributo: &str, etiqueta: &str) -> Option<&'n Nodo<'n>> {
        n.dice(atributo)
            .and_then(|v| self.citado(&v))
            .or_else(|| suyo(n, etiqueta))
    }

    fn transforma(&self, n: &'n Nodo<'n>) -> Option<Matriz> {
        let dicho = n.dice("RenderTransform");
        dicho
            .as_deref()
            .and_then(|t| matriz(t).or_else(|| matriz(&self.citado(t)?.dice("Matrix")?)))
            .or_else(|| transforma(n))
    }

    fn trazo(&self, n: &'n Nodo<'n>, atributo: &str, etiqueta: &str) -> Option<Trazo> {
        if let Some(t) = n
            .dice(atributo)
            .filter(|t| !t.trim_start().starts_with('{'))
        {
            return Some(Trazo::de_letras(&t));
        }
        let (mut t, m) = Trazo::de_nodo(self.uno(n, atributo, etiqueta)?);
        if m != IGUAL {
            // Solo mueve el trazo, no el grueso de su raya.
            t = movido(&t, m);
        }
        Some(t)
    }
}

/// El mismo trazo en otro sitio.
fn movido(t: &Trazo, m: Matriz) -> Trazo {
    let mut s = Trazo {
        pares: t.pares,
        ..Trazo::default()
    };
    for linea in t.ordenes.lines() {
        let n: Vec<[f64; 2]> = numeros(linea)
            .as_chunks()
            .0
            .iter()
            .map(|[x, y]| [x * m[0] + y * m[2] + m[4], x * m[1] + y * m[3] + m[5]])
            .collect();
        match n[..] {
            [p] if linea.ends_with('m') => s.mover(p),
            [p] => s.recta(p),
            [a, b, c] => s.curva(a, b, c),
            _ => s.cerrar(),
        }
    }
    s
}

impl Taller<'_, '_> {
    fn todo(mut self, paginas: &[String]) -> Res<Vec<u8>> {
        let catalogo = self.pdf.hueco();
        let hojas = self.pdf.hueco();
        let mut suyas = Vec::new();
        let mut tipos: BTreeMap<usize, Tipo> = BTreeMap::new();
        for nombre in paginas {
            // Una página que falta o que no se entiende no se lleva a las demás.
            let marcado = match marcado(&mut self.p, nombre) {
                Ok(m) => m,
                Err(Falla::Demasiado) => return Err(Falla::Demasiado),
                Err(_) => continue,
            };
            let raiz = match arbol::leer(&marcado, false) {
                Ok(r) => r,
                Err(Falla::Demasiado) => return Err(Falla::Demasiado),
                Err(_) => continue,
            };
            let (pagina, suyos) = self.pagina(&raiz, nombre, hojas, std::mem::take(&mut tipos))?;
            tipos = suyos;
            suyas.push(pagina);
            if self.pdf.ocupa > MAX_PDF {
                return Err(Falla::Demasiado);
            }
        }
        if suyas.is_empty() {
            return Err(Falla::Danado);
        }
        for tipo in tipos.into_values() {
            self.acabar_letra(tipo)?;
        }
        let citas: String = suyas.iter().map(|n| format!("{n} 0 R ")).collect();
        let cuantas = suyas.len();
        self.pdf.escribir(
            hojas,
            format!("<</Type/Pages/Count {cuantas}/Kids[{citas}]>>").into(),
        );
        self.pdf.escribir(
            catalogo,
            format!("<</Type/Catalog/Pages {hojas} 0 R>>").into(),
        );
        let suyos = self.datos();
        let suyos = self.pdf.objeto(suyos);
        Ok(self.pdf.acabar(catalogo, suyos))
    }

    /// El título y quién lo hizo.
    fn datos(&mut self) -> String {
        let marcado = self.p.texto("docProps/core.xml").unwrap_or_default();
        let (mut que, mut dentro) = (String::new(), None);
        for pieza in Piezas::de(&marcado) {
            match pieza {
                Pieza::Abre { nombre, .. } => {
                    dentro = match &*nombre {
                        "title" => Some("Title"),
                        "creator" => Some("Author"),
                        _ => None,
                    };
                }
                Pieza::Letras(t) => {
                    if let Some(cual) = dentro.take().filter(|_| !t.trim().is_empty()) {
                        let mut dicho = String::new();
                        crate::entidades::poner(t, &mut dicho);
                        let corto: String = dicho.trim().chars().take(500).collect();
                        let _ = write!(que, "/{cual} {}", cadena(&corto));
                    }
                }
                _ => {}
            }
        }
        format!("<<{que}>>")
    }

    fn pagina<'n>(
        &mut self,
        raiz: &'n Nodo<'n>,
        nombre: &str,
        padre: usize,
        tipos: BTreeMap<usize, Tipo>,
    ) -> Res<(usize, BTreeMap<usize, Tipo>)> {
        let mide = |cual| raiz.numero(cual).unwrap_or(800.0).clamp(1.0, 19_200.0);
        let (ancho, alto) = (mide("Width"), mide("Height"));
        let mut h = Hoja {
            o: String::new(),
            donde: nombre.to_owned(),
            usa: BTreeMap::new(),
            recursos: Vec::new(),
            tipos,
        };
        // Mide en noventa y seis partes de pulgada y hacia abajo; un PDF, en setenta y dos y hacia arriba.
        poner(&mut h.o, &[0.75, 0.0, 0.0, -0.75, 0.0, alto * 0.75], "cm");
        self.dentro(&mut h, raiz, 1.0, 0)?;
        self.ordenes += h.o.len();
        if self.ordenes > MAX_ORDENES {
            return Err(Falla::Demasiado);
        }
        let dibujo = self.pdf.comprimido("", h.o.as_bytes())?;
        let mut usa = String::new();
        for clase in ["Font", "XObject", "ExtGState", "Shading"] {
            let suyos: String = h
                .usa
                .iter()
                .filter(|((c, _), _)| *c == clase)
                .map(|((_, n), o)| format!("/{n} {o} 0 R"))
                .collect();
            if !suyos.is_empty() {
                let _ = write!(usa, "/{clase}<<{suyos}>>");
            }
        }
        let caja = format!("0 0 {:.3} {:.3}", ancho * 0.75, alto * 0.75);
        let objeto = self.pdf.objeto(format!(
            "<</Type/Page/Parent {padre} 0 R/MediaBox[{caja}]/Contents {dibujo} 0 R/Resources<<{usa}>>>>"
        ));
        Ok((objeto, h.tipos))
    }

    /// Lo que va dentro de una página o de un grupo.
    fn dentro<'n>(
        &mut self,
        h: &mut Hoja<'n>,
        n: &'n Nodo<'n>,
        opaco: f64,
        hondo: usize,
    ) -> Res<()> {
        let suyos = n
            .hijos
            .iter()
            .find(|x| x.nombre.ends_with(".resources"))
            .and_then(|r| r.hijos.first());
        if let Some(diccionario) = suyos {
            let r = diccionario
                .hijos
                .iter()
                .filter_map(|r| Some((r.dice("Key")?, r)))
                .collect();
            h.recursos.push(Rc::new(r));
        }
        for hijo in &n.hijos {
            if Instant::now() > self.acaba || h.o.len() > MAX_ORDENES {
                return Err(Falla::Demasiado);
            }
            let que = &*hijo.nombre;
            if !matches!(que, "canvas" | "path" | "glyphs") {
                continue;
            }
            let opaco = opaco * hijo.numero("Opacity").unwrap_or(1.0).clamp(0.0, 1.0);
            if opaco <= 0.0 {
                continue;
            }
            h.o.push_str("q\n");
            if let Some(m) = h.transforma(hijo) {
                poner(&mut h.o, &m, "cm");
            }
            if let Some(t) = h.trazo(hijo, "Clip", "clip") {
                // Un recorte vacío no deja ver nada.
                let suyo = if t.ordenes.is_empty() {
                    "0 0 0 0 re\n"
                } else {
                    &t.ordenes
                };
                let _ = writeln!(h.o, "{suyo}{} n", if t.pares { "W*" } else { "W" });
            }
            match que {
                "canvas" => self.dentro(h, hijo, opaco, hondo + 1)?,
                "path" => self.trazo(h, hijo, opaco, hondo)?,
                _ => self.letras(h, hijo, opaco, hondo)?,
            }
            h.o.push_str("Q\n");
        }
        if suyos.is_some() {
            h.recursos.pop();
        }
        Ok(())
    }

    fn trazo<'n>(
        &mut self,
        h: &mut Hoja<'n>,
        n: &'n Nodo<'n>,
        opaco: f64,
        hondo: usize,
    ) -> Res<()> {
        let Some(t) = h.trazo(n, "Data", "data").filter(|t| !t.ordenes.is_empty()) else {
            return Ok(());
        };
        let caja = t.caja.unwrap_or_default();
        self.con_pincel(h, n, ["Fill", "fill"], opaco, hondo, caja, &|o, llano| {
            let como = match (llano, t.pares) {
                (true, true) => "f*",
                (true, false) => "f",
                (false, true) => "W* n",
                (false, false) => "W n",
            };
            let _ = writeln!(o, "{}{como}", t.ordenes);
        })?;
        // La raya, de un color. De las que llevan un dibujo, el primero que tenga.
        let Some(c) = h.pincel_llano(n, "Stroke", "stroke") else {
            return Ok(());
        };
        let grueso = n.numero("StrokeThickness").unwrap_or(1.0).abs();
        h.o.push_str("q\n");
        self.poner_opaco(h, c[3] * opaco);
        poner(&mut h.o, &c[..3], "RG");
        poner(&mut h.o, &[grueso], "w");
        let acaba = |cual: Option<String>| match cual.as_deref() {
            Some("Round") => 1.0,
            Some("Square") => 2.0,
            _ => 0.0,
        };
        poner(&mut h.o, &[acaba(n.dice("StrokeStartLineCap"))], "J");
        let une = match n.dice("StrokeLineJoin").as_deref() {
            Some("Round") => 1.0,
            Some("Bevel") => 2.0,
            _ => 0.0,
        };
        poner(&mut h.o, &[une], "j");
        let punta = n.numero("StrokeMiterLimit").unwrap_or(10.0).max(1.0);
        poner(&mut h.o, &[punta], "M");
        let rayas: Vec<f64> = numeros(&n.dice("StrokeDashArray").unwrap_or_default())
            .into_iter()
            .take(32)
            .map(|r| r.max(0.0) * grueso)
            .collect();
        if rayas.iter().sum::<f64>() > 0.01 {
            h.o.push('[');
            poner(&mut h.o, &rayas, "]");
            h.o.pop();
            poner(
                &mut h.o,
                &[n.numero("StrokeDashOffset").unwrap_or(0.0) * grueso],
                "d",
            );
        }
        let _ = write!(h.o, "{}S\nQ\n", t.ordenes);
        Ok(())
    }

    fn poner_opaco(&mut self, h: &mut Hoja<'_>, cuanto: f64) {
        let milesimas = (cuanto.clamp(0.0, 1.0) * 1000.0).round() as u16;
        if milesimas == 1000 {
            return;
        }
        let pdf = &mut self.pdf;
        let objeto = *self.opacos.entry(milesimas).or_insert_with(|| {
            let n = f64::from(milesimas) / 1000.0;
            pdf.objeto(format!("<</ca {n}/CA {n}>>"))
        });
        let _ = writeln!(h.o, "/O{milesimas} gs");
        h.usa.insert(("ExtGState", format!("O{milesimas}")), objeto);
    }

    /// Pinta algo con su pincel. `forma` lo escribe: con `true`, relleno de un color; si no, para recortar por él.
    #[expect(
        clippy::too_many_arguments,
        reason = "es lo que hace falta para pintar"
    )]
    fn con_pincel<'n>(
        &mut self,
        h: &mut Hoja<'n>,
        n: &'n Nodo<'n>,
        cual: [&str; 2],
        opaco: f64,
        hondo: usize,
        caja: [f64; 4],
        forma: &dyn Fn(&mut String, bool),
    ) -> Res<()> {
        if let Some(c) = h.pincel_de_color(n, cual[0], cual[1]) {
            h.o.push_str("q\n");
            self.poner_opaco(h, c[3] * opaco);
            poner(&mut h.o, &c[..3], "rg");
            forma(&mut h.o, true);
            h.o.push_str("Q\n");
            return Ok(());
        }
        let Some(pincel) = h.uno(n, cual[0], cual[1]) else {
            return Ok(());
        };
        let opaco = opaco * pincel.numero("Opacity").unwrap_or(1.0).clamp(0.0, 1.0);
        h.o.push_str("q\n");
        forma(&mut h.o, false);
        match &*pincel.nombre {
            "imagebrush" | "visualbrush" => self.azulejos(h, pincel, opaco, hondo, caja)?,
            "lineargradientbrush" | "radialgradientbrush" => {
                self.degradado(h, pincel, opaco);
            }
            _ => {}
        }
        h.o.push_str("Q\n");
        Ok(())
    }

    fn degradado(&mut self, h: &mut Hoja<'_>, n: &Nodo<'_>, opaco: f64) {
        let etiqueta = format!("{}.gradientstops", n.nombre);
        let mut paradas: Vec<(f64, [f64; 4])> = n
            .hijos
            .iter()
            .filter(|x| x.nombre == etiqueta)
            .flat_map(|x| &x.hijos)
            .take(256)
            .filter_map(|p| {
                Some((
                    p.numero("Offset")?.clamp(0.0, 1.0),
                    color(&p.dice("Color")?)?,
                ))
            })
            .collect();
        paradas.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (Some(primera), Some(ultima)) = (paradas.first().copied(), paradas.last().copied())
        else {
            return;
        };
        paradas.insert(0, (0.0, primera.1));
        paradas.push((1.0, ultima.1));
        let par = |cual| <[f64; 2]>::try_from(numeros(&n.dice(cual)?)).ok();
        let (clase, donde) = if n.nombre.starts_with("linear") {
            let (Some(a), Some(b)) = (par("StartPoint"), par("EndPoint")) else {
                return;
            };
            (2, vec![a[0], a[1], b[0], b[1]])
        } else {
            let (Some(c), Some(rx), Some(ry)) =
                (par("Center"), n.numero("RadiusX"), n.numero("RadiusY"))
            else {
                return;
            };
            if rx.abs() < 1e-6 || ry.abs() < 1e-6 {
                return;
            }
            let o = par("GradientOrigin").unwrap_or(c);
            // Un PDF los hace redondos: se aplasta el papel.
            poner(
                &mut h.o,
                &[1.0, 0.0, 0.0, ry / rx, 0.0, c[1] * (1.0 - ry / rx)],
                "cm",
            );
            let oy = c[1] + (o[1] - c[1]) * rx / ry;
            (3, vec![o[0], oy, 0.0, c[0], c[1], rx.abs()])
        };
        if let Some(m) = n
            .dice("Transform")
            .and_then(|t| matriz(&t))
            .or_else(|| transforma(n))
        {
            poner(&mut h.o, &m, "cm");
        }
        let tres = |c: &[f64; 4]| format!("{:.4} {:.4} {:.4}", c[0], c[1], c[2]);
        let entre: String = paradas
            .windows(2)
            .map(|p| {
                format!(
                    "<</FunctionType 2/Domain[0 1]/N 1/C0[{}]/C1[{}]>>",
                    tres(&p[0].1),
                    tres(&p[1].1)
                )
            })
            .collect();
        let cortes: String = paradas[1..paradas.len() - 1]
            .iter()
            .map(|p| format!("{:.5} ", p.0))
            .collect();
        let van = "0 1 ".repeat(paradas.len() - 1);
        let mut puntos = String::new();
        poner(&mut puntos, &donde, "");
        let objeto = self.pdf.objeto(format!(
            "<</ShadingType {clase}/ColorSpace/DeviceRGB/Coords[{}]/Extend[true true]/Function<</FunctionType 3/Domain[0 1]\
             /Functions[{entre}]/Bounds[{cortes}]/Encode[{van}]>>>>",
            puntos.trim()
        ));
        // Lo opaco de cada parada no cabe en un PDF sin una máscara: se pone el de en medio.
        let medio = paradas.iter().map(|p| p.1[3]).sum::<f64>() / paradas.len() as f64;
        self.poner_opaco(h, medio * opaco);
        let _ = writeln!(h.o, "/S{objeto} sh");
        h.usa.insert(("Shading", format!("S{objeto}")), objeto);
    }

    /// Una imagen o un dibujo que rellena, una vez o repetido.
    fn azulejos<'n>(
        &mut self,
        h: &mut Hoja<'n>,
        n: &'n Nodo<'n>,
        opaco: f64,
        hondo: usize,
        caja: [f64; 4],
    ) -> Res<()> {
        let cuatro = |cual| <[f64; 4]>::try_from(numeros(&n.dice(cual)?)).ok();
        let (Some(ve), Some(va)) = (cuatro("Viewbox"), cuatro("Viewport")) else {
            return Ok(());
        };
        if ve[2] <= 0.0 || ve[3] <= 0.0 || va[2] <= 0.0 || va[3] <= 0.0 {
            return Ok(());
        }
        let imagen = if n.nombre == "imagebrush" {
            let Some(suya) = n
                .dice("ImageSource")
                .and_then(|c| self.imagen(&h.donde, &c))
            else {
                return Ok(());
            };
            Some(suya)
        } else {
            None
        };
        let m = n
            .dice("Transform")
            .and_then(|t| matriz(&t).or_else(|| matriz(&h.citado(&t)?.dice("Matrix")?)))
            .or_else(|| transforma(n))
            .unwrap_or(IGUAL);
        // De lo que se ve de ella a donde se pone.
        let (kx, ky) = (va[2] / ve[2], va[3] / ve[3]);
        let pone = [kx, 0.0, 0.0, ky, va[0] - ve[0] * kx, va[1] - ve[1] * ky];
        let repite = n.dice("TileMode").is_some_and(|t| t != "None");
        let (mut desde, mut hasta) = ([0.0; 2], [0.0; 2]);
        if repite && let Some(vuelve) = al_reves(m) {
            // Las esquinas de lo que se rellena, en el papel del azulejo.
            for (x, y) in [
                (caja[0], caja[1]),
                (caja[2], caja[1]),
                (caja[0], caja[3]),
                (caja[2], caja[3]),
            ] {
                let suyo = [
                    x * vuelve[0] + y * vuelve[2] + vuelve[4],
                    x * vuelve[1] + y * vuelve[3] + vuelve[5],
                ];
                for i in 0..2 {
                    let k = ((suyo[i] - va[i]) / va[i + 2]).floor();
                    desde[i] = k.min(desde[i]);
                    hasta[i] = k.max(hasta[i]);
                }
            }
            if (hasta[0] - desde[0] + 1.0) * (hasta[1] - desde[1] + 1.0) > MAX_AZULEJOS {
                (desde, hasta) = ([0.0; 2], [0.0; 2]);
            }
        }
        if m != IGUAL {
            poner(&mut h.o, &m, "cm");
        }
        let (mut i, mut j) = (desde[0], desde[1]);
        while j <= hasta[1] {
            h.o.push_str("q\n");
            let corre = [1.0, 0.0, 0.0, 1.0, i * va[2], j * va[3]];
            poner(&mut h.o, &junta(pone, corre), "cm");
            poner(&mut h.o, &ve, "re");
            h.o.push_str("W n\n");
            match imagen {
                Some((objeto, [ancho, alto])) => {
                    self.poner_opaco(h, opaco);
                    poner(&mut h.o, &[ancho, 0.0, 0.0, -alto, 0.0, alto], "cm");
                    let _ = writeln!(h.o, "/I{objeto} Do");
                    h.usa.insert(("XObject", format!("I{objeto}")), objeto);
                }
                None if hondo < 8 => {
                    if let Some(suyo) = n
                        .hijos
                        .iter()
                        .find(|x| x.nombre == "visualbrush.visual")
                        .or_else(|| h.citado(&n.dice("Visual")?))
                    {
                        self.dentro(h, suyo, opaco, hondo + 1)?;
                    }
                }
                None => {}
            }
            h.o.push_str("Q\n");
            i += 1.0;
            if i > hasta[0] {
                (i, j) = (desde[0], j + 1.0);
            }
        }
        Ok(())
    }

    /// Una imagen del paquete, ya en el PDF, y lo que mide en noventa y seis partes de pulgada.
    fn imagen(&mut self, quien: &str, cita: &str) -> Option<(usize, [f64; 2])> {
        // «{ColorConvertedBitmap imagen perfil}»: con sus colores tal cual.
        let cita = cita
            .trim()
            .strip_prefix("{ColorConvertedBitmap")
            .map_or(cita.trim(), |r| r.split_whitespace().next().unwrap_or(""));
        let ruta = junto_a(quien, cita);
        if let Some(ya) = self.imagenes.get(&ruta) {
            return *ya;
        }
        let suya = parte(&mut self.p, &ruta).ok().and_then(|b| self.meter(&b));
        self.imagenes.insert(ruta, suya);
        suya
    }

    fn meter(&mut self, b: &[u8]) -> Option<(usize, [f64; 2])> {
        if let Some(j) = de_jpeg(b) {
            let espacio = if j.colores == 1 {
                "DeviceGray"
            } else {
                "DeviceRGB"
            };
            let objeto = self.pdf.chorro(
                &format!(
                    "/Type/XObject/Subtype/Image/Width {}/Height {}/ColorSpace/{espacio}/BitsPerComponent 8/Filter/DCTDecode",
                    j.ancho, j.alto
                ),
                b,
            );
            return Some((objeto, en_puntos(j.ancho, j.alto, j.densidad)));
        }
        let m = (self.fotos)(b)?;
        let cuantos = m.ancho as usize * m.alto as usize;
        if cuantos == 0 || m.color.len() != cuantos * 3 {
            return None;
        }
        let medida = format!(
            "/Type/XObject/Subtype/Image/Width {}/Height {}/BitsPerComponent 8",
            m.ancho, m.alto
        );
        let opaco = match m.opaco.filter(|o| o.len() == cuantos) {
            Some(o) => {
                let suyo = self
                    .pdf
                    .comprimido(&format!("{medida}/ColorSpace/DeviceGray"), &o)
                    .ok()?;
                format!("/SMask {suyo} 0 R")
            }
            None => String::new(),
        };
        let objeto = self
            .pdf
            .comprimido(&format!("{medida}/ColorSpace{P3}{opaco}"), &m.color)
            .ok()?;
        Some((objeto, en_puntos(m.ancho, m.alto, densidad_de_png(b))))
    }

    // ------------------------------------------------------------------------------------------ las letras

    fn letras<'n>(
        &mut self,
        h: &mut Hoja<'n>,
        n: &'n Nodo<'n>,
        opaco: f64,
        hondo: usize,
    ) -> Res<()> {
        let (Some(cita), Some(cuerpo)) = (n.dice("FontUri"), n.numero("FontRenderingEmSize"))
        else {
            return Ok(());
        };
        let Some(objeto) = self.letra(h, &cita) else {
            return Ok(());
        };
        let Some(tipo) = h.tipos.get_mut(&objeto) else {
            return Ok(());
        };
        let escrito = n.dice("UnicodeString").unwrap_or_default();
        let escrito = escrito.strip_prefix("{}").unwrap_or(&escrito);
        let como = n.dice("Indices").unwrap_or_default();
        let van = tipo.colocar(escrito, &como);
        let x = n.numero("OriginX").unwrap_or(0.0);
        let y = n.numero("OriginY").unwrap_or(0.0);
        let al_reves = n.numero("BidiLevel").unwrap_or(0.0) as i64 % 2 == 1;
        let finge = n.dice("StyleSimulations").unwrap_or_default();
        let inclina = if finge.contains("Italic") { 0.36 } else { 0.0 };
        let ancho = &tipo.letra;
        let mut dibuja = String::new();
        let (mut corre, mut abierto) = (0.0, false);
        // Lo que falta por correr desde el último dibujo, en milésimas del cuerpo.
        let mut debe = 0.0;
        for g in &van {
            let suyo = ancho.ancho(g.cual);
            let avanza = g.avanza.unwrap_or(suyo);
            let donde = if al_reves { -corre - avanza } else { corre } + g.corre[0];
            let suelto = al_reves || g.corre != [0.0; 2];
            if suelto || !abierto {
                if abierto {
                    dibuja.push_str("]TJ\n");
                }
                let px = x + donde / 1000.0 * cuerpo;
                let py = y - g.corre[1] / 1000.0 * cuerpo;
                poner(&mut dibuja, &[1.0, 0.0, inclina, -1.0, px, py], "Tm");
                dibuja.push('[');
                abierto = true;
            } else if f64::abs(debe) > 0.05 {
                let _ = write!(dibuja, "{:.1}", -debe);
            }
            let _ = write!(dibuja, "<{:04X}>", g.cual);
            debe = avanza - suyo;
            if suelto {
                dibuja.push_str("]TJ\n");
                abierto = false;
            }
            corre += avanza;
        }
        if abierto {
            dibuja.push_str("]TJ\n");
        }
        if van.is_empty() {
            return Ok(());
        }
        h.usa.insert(("Font", format!("L{objeto}")), objeto);
        let largo = corre / 1000.0 * cuerpo;
        let caja = if al_reves {
            [x - largo, y - cuerpo, x, y + cuerpo]
        } else {
            [x, y - cuerpo, x + largo, y + cuerpo]
        };
        let negrita = finge.contains("Bold");
        self.con_pincel(h, n, ["Fill", "fill"], opaco, hondo, caja, &|o, llano| {
            o.push_str("BT\n");
            let _ = write!(o, "/L{objeto} ");
            poner(o, &[cuerpo], "Tf");
            if !llano {
                o.push_str("7 Tr\n");
            } else if negrita {
                // Con una raya del mismo color alrededor.
                poner(o, &[cuerpo * 0.025], "w");
                o.push_str("2 Tr\n");
            }
            o.push_str(&dibuja);
            o.push_str("ET\n");
        })
    }

    fn letra(&mut self, h: &mut Hoja<'_>, cita: &str) -> Option<usize> {
        let ruta = junto_a(&h.donde, cita);
        let cara = cita
            .rsplit_once('#')
            .and_then(|(_, n)| n.parse().ok())
            .unwrap_or(0_usize);
        let clave = format!("{ruta}#{cara}");
        if let Some(ya) = self.letras.get(&clave) {
            return *ya;
        }
        let suya = parte(&mut self.p, &ruta)
            .ok()
            .map(|b| sin_ofuscar(b, &ruta))
            .and_then(|b| Letra::leer(b, cara));
        let objeto = suya.map(|letra| {
            let objeto = self.pdf.hueco();
            h.tipos.insert(
                objeto,
                Tipo {
                    objeto,
                    letra,
                    dice: BTreeMap::new(),
                },
            );
            objeto
        });
        self.letras.insert(clave, objeto);
        objeto
    }

    fn acabar_letra(&mut self, t: Tipo) -> Res<()> {
        if t.dice.is_empty() {
            self.pdf.escribir(t.objeto, b"null".to_vec());
            return Ok(());
        }
        let nombre = format!("XPS+Letra{}", t.objeto);
        let archivo = if t.letra.de_postscript() {
            let suya = self.pdf.comprimido("/Subtype/OpenType", t.letra.bytes())?;
            format!("/FontFile3 {suya} 0 R")
        } else {
            let mide = t.letra.bytes().len();
            let suya = self
                .pdf
                .comprimido(&format!("/Length1 {mide}"), t.letra.bytes())?;
            format!("/FontFile2 {suya} 0 R")
        };
        let ficha = self.pdf.objeto(format!(
            "<</Type/FontDescriptor/FontName/{nombre}/Flags 4/FontBBox[-1000 -400 2000 1100]/ItalicAngle 0/Ascent 900/Descent -250\
             /CapHeight 700/StemV 80{archivo}>>"
        ));
        let anchos: String = t
            .dice
            .keys()
            .map(|g| format!("{g}[{:.1}]", t.letra.ancho(*g)))
            .collect();
        let (clase, a_dibujo) = if t.letra.de_postscript() {
            ("CIDFontType0", "")
        } else {
            ("CIDFontType2", "/CIDToGIDMap/Identity")
        };
        let suya = self.pdf.objeto(format!(
            "<</Type/Font/Subtype/{clase}/BaseFont/{nombre}/CIDSystemInfo<</Registry(Adobe)/Ordering(Identity)/Supplement 0>>\
             /FontDescriptor {ficha} 0 R/DW 1000/W[{anchos}]{a_dibujo}>>"
        ));
        let mut dice = "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CMapType 2 def\n/CMapName /X def\n\
                        1 begincodespacerange\n<0000><FFFF>\nendcodespacerange\n"
            .to_owned();
        let todos: Vec<_> = t.dice.iter().filter(|(_, d)| !d.is_empty()).collect();
        for trozo in todos.chunks(100) {
            let _ = writeln!(dice, "{} beginbfchar", trozo.len());
            for (g, d) in trozo {
                let _ = write!(dice, "<{g:04X}><");
                for u in d.encode_utf16().take(32) {
                    let _ = write!(dice, "{u:04X}");
                }
                dice.push_str(">\n");
            }
            dice.push_str("endbfchar\n");
        }
        dice.push_str("endcmap\nend\nend\n");
        let dice = self.pdf.comprimido("", dice.as_bytes())?;
        self.pdf.escribir(
            t.objeto,
            format!(
                "<</Type/Font/Subtype/Type0/BaseFont/{nombre}/Encoding/Identity-H/DescendantFonts[{suya} 0 R]/ToUnicode {dice} 0 R>>"
            )
            .into(),
        );
        Ok(())
    }
}

impl<'n> Hoja<'n> {
    /// El color, si el pincel es de uno solo.
    fn pincel_de_color(&self, n: &'n Nodo<'n>, atributo: &str, etiqueta: &str) -> Option<[f64; 4]> {
        if let Some(c) = n.dice(atributo).and_then(|v| color(&v)) {
            return Some(c);
        }
        let pincel = self.uno(n, atributo, etiqueta)?;
        if pincel.nombre != "solidcolorbrush" {
            return None;
        }
        let mut c = color(&pincel.dice("Color")?)?;
        c[3] *= pincel.numero("Opacity").unwrap_or(1.0).clamp(0.0, 1.0);
        Some(c)
    }

    /// Un color para lo que solo puede llevar uno: de un degradado, el primero.
    fn pincel_llano(&self, n: &'n Nodo<'n>, atributo: &str, etiqueta: &str) -> Option<[f64; 4]> {
        self.pincel_de_color(n, atributo, etiqueta).or_else(|| {
            let paradas = self.uno(n, atributo, etiqueta)?.hijos.first()?;
            color(&paradas.hijos.first()?.dice("Color")?)
        })
    }
}

fn al_reves(m: Matriz) -> Option<Matriz> {
    let d = m[0] * m[3] - m[1] * m[2];
    (d.abs() > 1e-9).then(|| {
        [
            m[3] / d,
            -m[1] / d,
            -m[2] / d,
            m[0] / d,
            (m[2] * m[5] - m[3] * m[4]) / d,
            (m[1] * m[4] - m[0] * m[5]) / d,
        ]
    })
}

/// Un dibujo de una letra en su renglón. Lo que mide va en milésimas del cuerpo.
struct Puesto {
    cual: u16,
    avanza: Option<f64>,
    corre: [f64; 2],
}

impl Tipo {
    /// Qué dibujos van y dónde. `como` los dice uno a uno, «(2:1)36,55.2,0,3;…», y lo que no diga sale del texto.
    fn colocar(&mut self, escrito: &str, como: &str) -> Vec<Puesto> {
        const TOPE: usize = 100_000;
        let letras: Vec<u16> = escrito.encode_utf16().take(TOPE).collect();
        let mut van = Vec::new();
        let (mut i, mut quedan) = (0, 0_usize);
        let mut dichos = como.split(';').take(TOPE);
        while van.len() < TOPE {
            let dicho = dichos.next();
            if i >= letras.len() && quedan == 0 && dicho.is_none_or(|d| d.trim().is_empty()) {
                break;
            }
            let mut dicho = dicho.unwrap_or("").trim();
            // Varias letras en un dibujo, o varios dibujos para una letra.
            let mut suyas = String::new();
            if let Some((grupo, resto)) = dicho.strip_prefix('(').and_then(|d| d.split_once(')')) {
                dicho = resto.trim();
                let (de, a) = grupo.split_once(':').unwrap_or((grupo, "1"));
                let de = de.trim().parse::<usize>().unwrap_or(1).clamp(1, 64);
                quedan = a.trim().parse::<usize>().unwrap_or(1).clamp(1, 64);
                let hasta = (i + de).min(letras.len());
                suyas = String::from_utf16_lossy(&letras[i.min(hasta)..hasta]);
                i = hasta;
            } else if quedan == 0 {
                // Un emoji son dos.
                let de =
                    usize::from(letras.get(i).is_some_and(|u| (0xD800..0xDC00).contains(u))) + 1;
                let hasta = (i + de).min(letras.len());
                suyas = String::from_utf16_lossy(&letras[i.min(hasta)..hasta]);
                (i, quedan) = (hasta, 1);
            }
            quedan = quedan.saturating_sub(1);
            let mut n = dicho.split(',').map(|n| n.trim().parse::<f64>().ok());
            let cual = n.next().flatten().map(|n| n.clamp(0.0, 65_535.0) as u16);
            let cual = cual.unwrap_or_else(|| {
                let c = suyas.chars().next().unwrap_or(' ');
                self.letra.dibujo(c)
            });
            let mide = |n: Option<Option<f64>>| {
                n.flatten()
                    .filter(|n| n.is_finite())
                    .map(|n| n.clamp(-1e5, 1e5) * 10.0)
            };
            let avanza = mide(n.next());
            let corre = [mide(n.next()).unwrap_or(0.0), mide(n.next()).unwrap_or(0.0)];
            self.dice.entry(cual).or_insert(suyas);
            van.push(Puesto {
                cual,
                avanza,
                corre,
            });
        }
        van
    }
}

/// Las letras van revueltas con el nombre de su archivo, para que no se copien sueltas.
fn sin_ofuscar(mut b: Vec<u8>, ruta: &str) -> Vec<u8> {
    let nombre = ruta.rsplit('/').next().unwrap_or(ruta);
    let (nombre, clase) = nombre.rsplit_once('.').unwrap_or((nombre, ""));
    let cifras: Vec<u8> = nombre.bytes().filter(u8::is_ascii_hexdigit).collect();
    if !clase.eq_ignore_ascii_case("odttf") || cifras.len() != 32 {
        return b;
    }
    let clave: Vec<u8> = cifras
        .as_chunks::<2>()
        .0
        .iter()
        .rev()
        .filter_map(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok())
        .collect();
    for (b, k) in b.iter_mut().take(32).zip(clave.iter().cycle()) {
        *b ^= k;
    }
    b
}

// ------------------------------------------------------------------------------------------ las imágenes

struct Jpeg {
    ancho: u32,
    alto: u32,
    colores: u8,
    densidad: [f64; 2],
}

/// Lo que dice la cabecera de un JPEG que un PDF puede llevar tal cual.
fn de_jpeg(b: &[u8]) -> Option<Jpeg> {
    let mut i = b.starts_with(&[0xFF, 0xD8]).then_some(2)?;
    let mut densidad = [96.0; 2];
    loop {
        let [0xFF, marca, a, c] = *b.get(i..i + 4)? else {
            return None;
        };
        let mide = usize::from(a) << 8 | usize::from(c);
        let d = b.get(i + 4..i + 2 + mide)?;
        let dos = |i: usize| Some(u32::from(*d.get(i)?) << 8 | u32::from(*d.get(i + 1)?));
        match marca {
            0xE0 if d.starts_with(b"JFIF\0") => {
                let k = match d.get(7) {
                    Some(1) => 1.0,
                    Some(2) => 2.54,
                    _ => 0.0,
                };
                let suya = [f64::from(dos(8)?) * k, f64::from(dos(10)?) * k];
                if suya[0] > 1.0 && suya[1] > 1.0 {
                    densidad = suya;
                }
            }
            0xC0..=0xC2 => {
                let colores = *d.get(5)?;
                // Los de cuatro colores de Photoshop van al revés: que los abra macOS.
                return (*d.first()? == 8 && matches!(colores, 1 | 3)).then_some(Jpeg {
                    alto: dos(1)?,
                    ancho: dos(3)?,
                    colores,
                    densidad,
                });
            }
            0xDA | 0xD9 => return None,
            _ => {}
        }
        i += 2 + mide;
    }
}

fn densidad_de_png(b: &[u8]) -> [f64; 2] {
    let suya = || {
        let i = b
            .get(..4096.min(b.len()))?
            .windows(4)
            .position(|v| v == b"pHYs")?;
        let n = |j: usize| {
            Some(f64::from(u32::from_be_bytes(
                b.get(i + j..i + j + 4)?.try_into().ok()?,
            )))
        };
        (*b.get(i + 12)? == 1).then_some([n(4)? * 0.0254, n(8)? * 0.0254])
    };
    suya()
        .filter(|d| d[0] > 1.0 && d[1] > 1.0)
        .unwrap_or([96.0; 2])
}

fn en_puntos(ancho: u32, alto: u32, densidad: [f64; 2]) -> [f64; 2] {
    [
        f64::from(ancho) * 96.0 / densidad[0],
        f64::from(alto) * 96.0 / densidad[1],
    ]
}

#[cfg(test)]
mod pruebas {
    use std::io::{Cursor, Read as _};

    use super::*;

    const RAIZ: &str = r#"<Relationships><Relationship Type="http://schemas.microsoft.com/xps/2005/06/fixedrepresentation" Target="/F.fdseq"/></Relationships>"#;
    const LETRA: &str = "/Resources/00112233-4455-6677-8899-AABBCCDDEEFF.odttf";

    fn paquete(cosas: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (nombre, datos) in cosas {
            z.start_file(*nombre, zip::write::SimpleFileOptions::default())
                .expect("sitio");
            z.write_all(datos).expect("escribir");
        }
        z.finish().expect("cerrar").into_inner()
    }

    /// Un XPS con esas páginas y una letra del Mac revuelta como manda el formato.
    fn xps(paginas: &[&str]) -> Vec<u8> {
        let letra =
            std::fs::read("/System/Library/Fonts/Supplemental/Georgia.ttf").expect("Georgia");
        let letra = sin_ofuscar(letra, LETRA);
        let citas: String = (0..paginas.len())
            .map(|i| format!(r#"<PageContent Source="Pages/{i}.fpage"/>"#))
            .collect();
        let documento = format!("<FixedDocument>{citas}</FixedDocument>");
        let nombres: Vec<String> = (0..paginas.len())
            .map(|i| format!("Documents/1/Pages/{i}.fpage"))
            .collect();
        let mut cosas: Vec<(&str, &[u8])> = vec![
            ("_rels/.rels", RAIZ.as_bytes()),
            (
                "F.fdseq",
                br#"<FixedDocumentSequence><DocumentReference Source="/Documents/1/F.fdoc"/></FixedDocumentSequence>"#,
            ),
            ("Documents/1/F.fdoc", documento.as_bytes()),
            (LETRA.trim_start_matches('/'), &letra),
            (
                "docProps/core.xml",
                "<p><dc:title>Año &amp; mar</dc:title><dc:creator>Ana</dc:creator></p>".as_bytes(),
            ),
        ];
        for (n, p) in nombres.iter().zip(paginas) {
            cosas.push((n, p.as_bytes()));
        }
        paquete(&cosas)
    }

    fn pasa(b: &[u8]) -> Res<Vec<u8>> {
        a_pdf(&mut Cursor::new(b), &mut |_| None)
    }

    /// Lo que va en cada chorro comprimido del PDF, ya suelto.
    fn chorros(pdf: &[u8]) -> Vec<String> {
        let busca = |b: &[u8], que: &[u8]| b.windows(que.len()).position(|v| v == que);
        let (mut b, mut todos) = (pdf, Vec::new());
        while let Some(i) = busca(b, b"\nstream\n") {
            b = &b[i + 8..];
            let fin = busca(b, b"\nendstream").expect("se cierra");
            let mut suelto = Vec::new();
            if flate2::read::ZlibDecoder::new(&b[..fin])
                .read_to_end(&mut suelto)
                .is_ok()
            {
                todos.push(String::from_utf8_lossy(&suelto).into_owned());
            }
            b = &b[fin..];
        }
        todos
    }

    #[test]
    fn un_xps_sale_en_un_pdf_con_sus_letras_y_sus_trazos() {
        let pagina = format!(
            r##"<FixedPage Width="800" Height="600"><FixedPage.Resources><ResourceDictionary><SolidColorBrush x:Key="b0" Color="#80FF0000"/></ResourceDictionary></FixedPage.Resources>
            <Canvas RenderTransform="2,0,0,2,0,0" Clip="M 0,0 L 400,0 400,300 0,300 Z"><Path Data="F1 M10-5.5.5L20,20z" Fill="{{StaticResource b0}}"/></Canvas>
            <Path Stroke="#FF0000FF" StrokeThickness="3" StrokeDashArray="1 2"><Path.Data><PathGeometry><PathFigure StartPoint="0,0"><ArcSegment Point="10,10" Size="10,10" SweepDirection="Clockwise"/></PathFigure></PathGeometry></Path.Data></Path>
            <Glyphs Fill="#FF000000" FontUri="{LETRA}" FontRenderingEmSize="20" OriginX="50" OriginY="100" UnicodeString="Año fin" Indices=";,60;;;(2:1)70"/>
            <Glyphs Fill="#FF000000" FontUri="{LETRA}" FontRenderingEmSize="20" OriginX="50" OriginY="200" BidiLevel="1" UnicodeString="ab"/></FixedPage>"##
        );
        let b = xps(&[&pagina, "<FixedPage Width=\"100\" Height=\"200\"/>"]);
        assert!(lo_es(&mut Cursor::new(&b)));
        let pdf = pasa(&b).expect("se pasa");
        let llano = String::from_utf8_lossy(&pdf);
        assert!(pdf.starts_with(b"%PDF-1.7") && pdf.ends_with(b"%%EOF\n"));
        assert!(llano.contains("/Count 2/") && llano.contains("[0 0 600.000 450.000]"));
        assert!(llano.contains("/Title <FEFF004100F1006F002000260020006D00610072>"));
        let todos = chorros(&pdf);
        let dibujo = todos.iter().find(|t| t.contains("BT")).expect("la página");
        // El papel al derecho, el grupo al doble, el color citado con su transparencia y las rayas de la línea.
        for que in [
            "0.75 0 0 -0.75 0 450 cm\n",
            "2 0 0 2 0 0 cm\n",
            "/O502 gs\n1 0 0 rg\n",
            "10 -5.5 m\n",
            "[3 6 ]0 d\n",
            " c\n",
            "1 0 0 -1 50 100 Tm\n",
        ] {
            assert!(dibujo.contains(que), "falta {que:?} en {dibujo}");
        }
        // Al revés, cada una empieza donde acaba: la primera ya va a la izquierda del punto.
        assert!(!dibujo.contains("1 0 0 -1 50 200 Tm"));
        let dice = todos
            .iter()
            .find(|t| t.contains("beginbfchar"))
            .expect("lo que dicen");
        for (que, letra) in [("00F1", "ñ"), ("00660069", "fi junta"), ("006E", "n")] {
            assert!(
                dice.contains(&format!("><{que}>")),
                "falta la {letra}: {dice}"
            );
        }
        assert!(
            todos
                .iter()
                .any(|t| t.contains("Georgia") || t.len() > 100_000),
            "la letra va dentro"
        );
    }

    #[test]
    fn los_arcos_llegan_a_donde_dicen() {
        for (letras, punto) in [
            ("M 0,0 A 5,5 0 0 1 10,0", [5.0, -5.0]),
            ("M 0,0 A 5,5 0 0 0 10,0", [5.0, 5.0]),
        ] {
            let t = Trazo::de_letras(letras);
            let caja = t.caja.expect("algo");
            assert!(t.ordenes.trim_end().ends_with("10 0 c"), "{}", t.ordenes);
            // El de medio, arriba o abajo según hacia dónde gira.
            assert!(
                caja[1] <= punto[1] + 0.01 && caja[3] >= punto[1] - 0.01,
                "{caja:?}"
            );
        }
        assert_eq!(pegados("10-5.5.5,1e2"), [10.0, -5.5, 0.5, 100.0]);
        // Lo que no es un número no cuelga ni llega al PDF.
        assert!(
            !Trazo::de_letras("M NaN,1 L 1e999,4 Z X 3")
                .ordenes
                .contains("NaN")
        );
    }

    /// Hechos para hinchar, para no acabar o para llevarse un archivo.
    #[test]
    fn los_xps_danados_o_hechos_para_hacer_dano_se_paran() {
        let empieza = Instant::now();
        let hondo = format!("<FixedPage>{}", "<Canvas>".repeat(100_000));
        assert_eq!(pasa(&xps(&[&hondo])), Err(Falla::Demasiado));
        // Un dibujo que se pinta a sí mismo, y un azulejo de nada en una página enorme.
        let vueltas = r##"<FixedPage Width="9e9" Height="1"><FixedPage.Resources><ResourceDictionary><VisualBrush x:Key="b" Viewbox="0,0,1,1" Viewport="0,0,0.001,0.001" TileMode="Tile" Visual="{StaticResource c}"/><Canvas x:Key="c"><Path Data="M 0,0 L 9e9,9e9 0,5 Z" Fill="{StaticResource b}"/><Path Data="M 0,0 L 9,9 0,5 Z" Fill="{StaticResource b}"/></Canvas></ResourceDictionary></FixedPage.Resources><Path Data="M 0,0 L 9e9,9e9 0,5 Z" Fill="{StaticResource b}"/></FixedPage>"##;
        assert!(pasa(&xps(&[vueltas])).is_ok());
        // Lo de fuera del paquete no existe.
        let fuera = r##"<FixedPage Width="9" Height="9"><Glyphs FontUri="file:///System/Library/Fonts/Supplemental/Georgia.ttf" FontRenderingEmSize="9" UnicodeString="a"/><Glyphs FontUri="../../../../../System/Library/Fonts/Supplemental/Georgia.ttf" FontRenderingEmSize="9" UnicodeString="a"/><Path Data="M0,0L9,9Z"><Path.Fill><ImageBrush ImageSource="http://127.0.0.1/a.png" Viewbox="0,0,1,1" Viewport="0,0,1,1"/></Path.Fill></Path></FixedPage>"##;
        let pdf = pasa(&xps(&[fuera])).expect("se ve lo demás");
        assert!(!String::from_utf8_lossy(&pdf).contains("FontFile"));
        assert_eq!(pasa(&paquete(&[("a", b"b")])), Err(Falla::NoEs));
        assert!(!lo_es(&mut Cursor::new(paquete(&[("a", b"b")]))));
        assert_eq!(
            pasa(&paquete(&[("_rels/.rels", RAIZ.as_bytes())])),
            Err(Falla::Danado)
        );
        // Cortado y con bytes cambiados por cualquier sitio.
        let bueno = xps(&[
            "<FixedPage Width=\"10\" Height=\"10\"><Path Data=\"M0,0L5,5\" Stroke=\"#000000\"/></FixedPage>",
        ]);
        for i in 0..200 {
            let mut b = bueno.clone();
            let n = b.len();
            b[(i * 7919) % n] ^= 0x5A;
            let _ = pasa(&b);
            let _ = pasa(&bueno[..n * i / 200]);
        }
        let mut letra =
            std::fs::read("/System/Library/Fonts/Supplemental/Georgia.ttf").expect("Georgia");
        letra.truncate(40_000);
        for i in 0..2_000 {
            let mut b = letra.clone();
            b[i * 3 % 1_200] = 0xFF;
            if let Some(l) = Letra::leer(b, i) {
                let _ = (l.ancho(i as u16), l.dibujo('ñ'), l.dibujo('漢'));
            }
        }
        assert!(
            empieza.elapsed() < Duration::from_secs(40),
            "{:?}",
            empieza.elapsed()
        );
    }

    #[test]
    fn una_pagina_partida_en_trozos_se_junta() {
        let b = paquete(&[
            ("_rels/.rels", RAIZ.as_bytes()),
            ("F.fdseq/[0].piece", b"<FixedDocumentSequence><DocumentRef"),
            ("F.fdseq/[1].last.piece", b"erence Source=\"D.fdoc\"/></FixedDocumentSequence>"),
            ("D.fdoc", b"<FixedDocument><PageContent Source=\"P.fpage\"/><PageContent Source=\"falta.fpage\"/></FixedDocument>"),
            ("P.fpage", b"<FixedPage Width=\"96\" Height=\"96\"/>"),
        ]);
        let pdf = pasa(&b).expect("se junta");
        assert!(
            String::from_utf8_lossy(&pdf).contains("/Count 1/"),
            "la que falta no se lleva a la otra"
        );
    }
}
