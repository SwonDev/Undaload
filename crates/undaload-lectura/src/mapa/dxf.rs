//! Planos DXF de texto: líneas, polilíneas con sus arcos, círculos, elipses, curvas, rótulos y bloques, que son
//! dibujos que se repiten.

use std::collections::HashMap;

use super::{Dibujo, MAX_PUNTOS, Punto};

/// Un bloque dentro de otro, y otro dentro de ese.
const MAX_HONDO: u8 = 12;
/// Bloques que se ponen en total: uno que se llame a sí mismo mil veces no acabaría.
const MAX_PUESTOS: usize = 50_000;

#[derive(Default)]
pub(super) struct Pieza {
    pub tipo: String,
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    /// Cuánto se comba cada lado de una polilínea.
    pub combas: Vec<f64>,
    pub x2: Option<f64>,
    pub y2: Option<f64>,
    pub n40: f64,
    pub n41: f64,
    pub n42: f64,
    pub n50: f64,
    pub n51: f64,
    pub marcas: i64,
    /// Está vista por detrás: la equis va del revés.
    pub del_reves: bool,
    pub texto: String,
    pub nombre: String,
}

#[derive(Default)]
pub(super) struct Bloque {
    pub base: (f64, f64),
    pub piezas: Vec<Pieza>,
}

/// Cómo se pone un bloque: `x' = a·x + c·y + e`, `y' = b·x + d·y + f`.
#[derive(Clone, Copy)]
struct Puesto([f64; 6]);

impl Puesto {
    const TAL: Self = Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    fn mover(&self, x: f64, y: f64) -> Punto {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f, None)
    }

    /// Primero `dentro` y luego este.
    fn tras(&self, dentro: &Self) -> Self {
        let [a, b, c, d, e, f] = self.0;
        let [g, h, i, j, k, l] = dentro.0;
        Self([
            a * g + c * h,
            b * g + d * h,
            a * i + c * j,
            b * i + d * j,
            a * k + c * l + e,
            b * k + d * l + f,
        ])
    }
}

const BINARIO: &[u8] = b"AutoCAD Binary DXF\r\n\x1a\0";

pub(super) fn es_binario(cabeza: &[u8]) -> bool {
    cabeza.starts_with(BINARIO)
}

/// Un DXF binario lleva lo mismo que uno de texto, con los números sin escribir. De uno cortado, lo que haya.
pub(super) fn de_binario(b: &[u8]) -> String {
    let mut sale = String::new();
    let mut va = BINARIO.len();
    // En los de antes, el código ocupa un solo byte.
    let corto = b.get(va + 1) != Some(&0);
    let mut trozo = |n: usize| {
        let t = b.get(va..va.checked_add(n)?)?;
        va += n;
        Some(t)
    };
    let mut uno = || -> Option<(u16, String)> {
        let codigo = match trozo(1)?[0] {
            255 if corto => {
                let t = trozo(2)?;
                u16::from_le_bytes([t[0], t[1]])
            }
            c if corto => u16::from(c),
            c => u16::from_le_bytes([c, trozo(1)?[0]]),
        };
        let valor = match codigo {
            10..=59 | 110..=149 | 210..=239 | 460..=469 | 1010..=1059 => {
                let t = trozo(8)?;
                f64::from_le_bytes(t.try_into().ok()?).to_string()
            }
            60..=79 | 170..=179 | 270..=289 | 370..=389 | 400..=409 | 1060..=1070 => {
                let t = trozo(2)?;
                i16::from_le_bytes([t[0], t[1]]).to_string()
            }
            90..=99 | 420..=429 | 440..=459 | 1071 => {
                let t = trozo(4)?;
                i32::from_le_bytes([t[0], t[1], t[2], t[3]]).to_string()
            }
            160..=169 => {
                let t = trozo(8)?;
                i64::from_le_bytes(t.try_into().ok()?).to_string()
            }
            290..=299 => trozo(1)?[0].to_string(),
            310..=319 | 1004 => {
                let n = usize::from(trozo(1)?[0]);
                trozo(n)?;
                String::new()
            }
            _ => {
                let mut t = Vec::new();
                loop {
                    match trozo(1)?[0] {
                        0 => break,
                        // Un salto de línea descuadraría todo lo de detrás.
                        b'\n' | b'\r' => t.push(b' '),
                        c => t.push(c),
                    }
                }
                String::from_utf8_lossy(&t).into_owned()
            }
        };
        Some((codigo, valor))
    };
    while let Some((codigo, valor)) = uno() {
        sale.push_str(&format!("{codigo}\n{valor}\n"));
    }
    sale
}

pub(super) fn leer(texto: &str) -> Dibujo {
    let mut lineas = texto.lines().map(str::trim);
    let mut seccion = "";
    let mut bloques: HashMap<String, Bloque> = HashMap::new();
    let mut sueltas: Vec<Pieza> = Vec::new();
    let mut bloque: Option<(String, Bloque)> = None;
    let mut p = Pieza::default();
    let mut numeros = 0;
    let mut acabar = |p: Pieza, seccion: &str, bloque: &mut Option<(String, Bloque)>| match (
        p.tipo.as_str(),
        bloque.as_mut(),
    ) {
        ("BLOCK", _) => {
            let base = (
                p.x.first().copied().unwrap_or(0.0),
                p.y.first().copied().unwrap_or(0.0),
            );
            let suyo = Bloque {
                base,
                piezas: Vec::new(),
            };
            *bloque = Some((p.nombre, suyo));
        }
        ("ENDBLK", _) => bloques.extend(bloque.take()),
        (_, Some((_, b))) if seccion == "BLOCKS" => b.piezas.push(p),
        _ if seccion == "ENTITIES" => sueltas.push(p),
        _ => {}
    };
    while let (Some(codigo), Some(valor)) = (lineas.next(), lineas.next()) {
        let Ok(codigo) = codigo.parse::<i32>() else {
            continue;
        };
        let n = || valor.parse::<f64>().unwrap_or(0.0);
        match codigo {
            0 => {
                acabar(std::mem::take(&mut p), seccion, &mut bloque);
                if valor == "ENDSEC" {
                    seccion = "";
                }
                p.tipo = valor.to_owned();
            }
            2 if p.tipo == "SECTION" => seccion = valor,
            2 => p.nombre = valor.to_owned(),
            1 | 3 => p.texto.push_str(valor),
            10 => {
                p.x.push(n());
                p.combas.resize(p.x.len(), 0.0);
                numeros += 1;
            }
            20 => p.y.push(n()),
            11 => p.x2 = Some(n()),
            21 => p.y2 = Some(n()),
            40 => p.n40 = n(),
            41 => p.n41 = n(),
            42 => {
                p.n42 = n();
                if let Some(ultima) = p.combas.last_mut() {
                    *ultima = p.n42;
                }
            }
            50 => p.n50 = n(),
            51 => p.n51 = n(),
            70 => p.marcas = valor.parse().unwrap_or(0),
            230 => p.del_reves = n() < 0.0,
            _ => {}
        }
        if numeros > MAX_PUNTOS {
            break;
        }
    }
    acabar(p, seccion, &mut bloque);
    pintar("Plano DXF", &sueltas, &bloques)
}

/// Pone cada pieza en su sitio, y las de cada bloque donde se use.
pub(super) fn pintar(
    que: &'static str,
    sueltas: &[Pieza],
    bloques: &HashMap<String, Bloque>,
) -> Dibujo {
    let mut d = Dibujo {
        que,
        ..Dibujo::default()
    };
    poner(&mut d, sueltas, bloques, Puesto::TAL, 0, &mut 0);
    d
}

fn poner(
    d: &mut Dibujo,
    piezas: &[Pieza],
    bloques: &HashMap<String, Bloque>,
    como: Puesto,
    hondo: u8,
    puestos: &mut usize,
) {
    let mut polilinea: Option<(Vec<Punto>, Vec<f64>, bool)> = None;
    for p in piezas {
        if d.puestos > MAX_PUNTOS || *puestos > MAX_PUESTOS {
            return;
        }
        let como = if p.del_reves {
            como.tras(&Puesto([-1.0, 0.0, 0.0, 1.0, 0.0, 0.0]))
        } else {
            como
        };
        let crudos: Vec<Punto> = p.x.iter().zip(&p.y).map(|(x, y)| (*x, *y, None)).collect();
        let primero = crudos.first().copied();
        let mover = |v: Vec<Punto>| v.into_iter().map(|p| como.mover(p.0, p.1)).collect();
        match (p.tipo.as_str(), primero) {
            ("LINE", Some(a)) => {
                if let (Some(x), Some(y)) = (p.x2, p.y2) {
                    // Las líneas dicen sus puntos en el mundo, sin darles la vuelta.
                    d.trazo(mover(vec![a, (x, y, None)]), false);
                }
            }
            ("LWPOLYLINE", _) => {
                let cerrada = p.marcas & 1 == 1;
                d.trazo(mover(combar(&crudos, &p.combas, cerrada)), cerrada);
            }
            ("SPLINE", _) => d.trazo(mover(crudos), p.marcas & 1 == 1),
            ("POLYLINE", _) => polilinea = Some((Vec::new(), Vec::new(), p.marcas & 1 == 1)),
            ("VERTEX", Some(a)) => {
                if let Some((suyos, combas, _)) = &mut polilinea {
                    suyos.push(a);
                    combas.push(p.n42);
                }
            }
            ("SEQEND", _) => {
                if let Some((suyos, combas, cerrada)) = polilinea.take() {
                    d.trazo(mover(combar(&suyos, &combas, cerrada)), cerrada);
                }
            }
            ("SOLID" | "3DFACE" | "TRACE", Some(a)) => {
                let otro = p.x2.zip(p.y2).map(|(x, y)| (x, y, None));
                d.trazo(
                    mover([Some(a), otro].into_iter().flatten().collect()),
                    false,
                );
            }
            ("CIRCLE" | "ARC", Some((x, y, _))) => {
                let entero = p.tipo == "CIRCLE";
                let (de, a) = if entero { (0.0, 360.0) } else { (p.n50, p.n51) };
                let a = if a <= de { a + 360.0 } else { a };
                d.trazo(
                    mover(arco((x, y), p.n40, de.to_radians(), a.to_radians())),
                    false,
                );
            }
            ("ELLIPSE", Some((x, y, _))) => {
                let (ex, ey) = (p.x2.unwrap_or(0.0), p.y2.unwrap_or(0.0));
                let (de, a) = if p.n42 > p.n41 {
                    (p.n41, p.n42)
                } else {
                    (0.0, std::f64::consts::TAU)
                };
                let suyos = (0..=96)
                    .map(|n| {
                        let t = de + (a - de) * f64::from(n) / 96.0;
                        let (c, s) = (t.cos(), t.sin() * p.n40);
                        (x + ex * c - ey * s, y + ey * c + ex * s, None)
                    })
                    .collect();
                d.trazo(mover(suyos), false);
            }
            ("POINT", Some(a)) => d.marca(como.mover(a.0, a.1), ""),
            ("TEXT" | "MTEXT" | "ATTRIB", Some(a)) => {
                // Las letras crecen y giran con el bloque en el que van.
                let [a0, b0, ..] = como.0;
                let giro = p.n50 + b0.atan2(a0).to_degrees();
                let alto = p.n40 * a0.hypot(b0);
                // Uno de varias líneas dice dónde empieza por arriba, y no dónde se apoya.
                let baja = if p.tipo == "MTEXT" { p.n40 } else { 0.0 };
                d.rotulo(
                    como.mover(a.0, a.1 - baja),
                    &sin_formato(&p.texto),
                    alto,
                    giro,
                );
            }
            // Una cota lleva su dibujo en un bloque, ya en su sitio.
            ("DIMENSION", _) if hondo < MAX_HONDO => {
                if let Some(b) = bloques.get(&p.nombre) {
                    *puestos += 1;
                    poner(d, &b.piezas, bloques, como, hondo + 1, puestos);
                }
            }
            ("INSERT", Some((x, y, _))) if hondo < MAX_HONDO => {
                let Some(b) = bloques.get(&p.nombre) else {
                    continue;
                };
                *puestos += 1;
                let escala = |n: f64| if n == 0.0 { 1.0 } else { n };
                let (sx, sy) = (escala(p.n41), escala(p.n42));
                let (s, c) = p.n50.to_radians().sin_cos();
                let suyo = Puesto([c * sx, s * sx, -s * sy, c * sy, x, y])
                    .tras(&Puesto([1.0, 0.0, 0.0, 1.0, -b.base.0, -b.base.1]));
                poner(d, &b.piezas, bloques, como.tras(&suyo), hondo + 1, puestos);
            }
            _ => {}
        }
    }
}

fn arco((x, y): (f64, f64), radio: f64, de: f64, a: f64) -> Vec<Punto> {
    (0..=72)
        .map(|n| {
            let t = de + (a - de) * f64::from(n) / 72.0;
            (x + radio * t.cos(), y + radio * t.sin(), None)
        })
        .collect()
}

/// Cambia por arcos los lados que se comban: la comba es la tangente de un cuarto del ángulo.
fn combar(puntos: &[Punto], combas: &[f64], cerrada: bool) -> Vec<Punto> {
    if combas.iter().all(|c| *c == 0.0) {
        return puntos.to_vec();
    }
    let mut sale = Vec::with_capacity(puntos.len() * 4);
    let lados = puntos.len().saturating_sub(usize::from(!cerrada));
    for (i, a) in puntos.iter().enumerate() {
        sale.push(*a);
        let comba = combas.get(i).copied().unwrap_or(0.0);
        if comba == 0.0 || i >= lados || !comba.is_finite() {
            continue;
        }
        let b = puntos[(i + 1) % puntos.len()];
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let angulo = 4.0 * comba.atan();
        // El centro está sobre la mediatriz, a la distancia que pide el ángulo.
        let k = (1.0 - comba * comba) / (4.0 * comba);
        let centro = ((a.0 + b.0) / 2.0 - dy * k, (a.1 + b.1) / 2.0 + dx * k);
        let empieza = (a.1 - centro.1).atan2(a.0 - centro.0);
        let radio = (a.0 - centro.0).hypot(a.1 - centro.1);
        sale.extend((1..16).map(|n| {
            let t = empieza + angulo * f64::from(n) / 16.0;
            (centro.0 + radio * t.cos(), centro.1 + radio * t.sin(), None)
        }));
    }
    sale
}

/// Un rótulo de AutoCAD sin sus órdenes de letra: «\fArial|b0;Planta\P» es «Planta».
fn sin_formato(texto: &str) -> String {
    let mut sale = String::new();
    let mut letras = texto.chars();
    while let Some(c) = letras.next() {
        match c {
            '\\' => match letras.next() {
                Some('P' | '~') => sale.push(' '),
                Some('f' | 'F' | 'H' | 'C' | 'W' | 'Q' | 'T' | 'A') => {
                    for c in letras.by_ref() {
                        if c == ';' {
                            break;
                        }
                    }
                }
                Some(c @ ('\\' | '{' | '}')) => sale.push(c),
                _ => {}
            },
            '{' | '}' => {}
            c => sale.push(c),
        }
    }
    sale
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn un_bloque_se_pone_donde_se_dice_y_no_se_llama_sin_fin() {
        let plano = "0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n2\nA\n10\n1\n20\n0\n0\nLINE\n10\n1\n20\n0\n11\n2\n21\n0\n0\nINSERT\n2\nA\n10\n0\n20\n0\n0\nENDBLK\n0\nENDSEC\n\
                     0\nSECTION\n2\nENTITIES\n0\nINSERT\n2\nA\n10\n10\n20\n5\n41\n2\n42\n2\n50\n90\n0\nENDSEC\n0\nEOF\n";
        let d = leer(plano);
        assert_eq!(d.trazos.len(), usize::from(MAX_HONDO));
        let p = &d.trazos[0].puntos;
        assert!(
            (p[0].0 - 10.0).abs() < 1e-9 && (p[0].1 - 5.0).abs() < 1e-9,
            "{p:?}"
        );
        assert!(
            (p[1].0 - 10.0).abs() < 1e-9 && (p[1].1 - 7.0).abs() < 1e-9,
            "{p:?}"
        );
    }

    #[test]
    fn un_lado_combado_es_un_arco() {
        let p = combar(&[(0.0, 0.0, None), (2.0, 0.0, None)], &[1.0, 0.0], false);
        assert_eq!(p.len(), 17);
        // Con comba uno es media vuelta: pasa por debajo del centro.
        assert!(
            (p[8].0 - 1.0).abs() < 1e-9 && (p[8].1 + 1.0).abs() < 1e-9,
            "{p:?}"
        );
    }
}
