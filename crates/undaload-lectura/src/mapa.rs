//! Rutas, puntos y contornos (GPX, KML, KMZ, GeoJSON, TCX, Shapefile) y planos DXF, dibujados sobre papel liso. Lo que
//! sale es un SVG hecho aquí con números y textos ya limpios: del archivo no pasa ni una etiqueta. No hay mapa de
//! fondo, porque habría que pedirlo a Internet.

mod dwg;
mod dxf;
pub(crate) mod fit;

use std::fmt::Write as _;
use std::io::Read;

use undaload_idioma::con_su_coma;

use crate::entidades;
use crate::fichas::{miles, recortado};
use crate::html::{Pieza, Piezas, atributo};
use crate::paquete::{MAX_PIEZA, Paquete};
use crate::{Falla, Fuente, Res};

const MAX_PUNTOS: usize = 2_000_000;
const MAX_TRAZOS: usize = 200_000;
const MAX_MARCAS: usize = 5_000;
/// Puntos que se llegan a dibujar: más no se distinguen.
const MAX_DIBUJADOS: usize = 120_000;
const MAX_ROTULOS: usize = 60;
/// Lo que mide el papel, y lo que se deja alrededor. Arriba y abajo hay sitio de sobra: el visor pone encima su
/// cabecera y sus mandos, y nada de lo escrito puede quedar debajo.
const ANCHO: f64 = 1600.0;
const ALTO: f64 = 1100.0;
const MARGEN: f64 = 90.0;
const ARRIBA: f64 = 236.0;
const ABAJO: f64 = 210.0;
const PERFIL: f64 = 190.0;

/// Un punto: este, norte y, si lo dice, altura.
type Punto = (f64, f64, Option<f64>);

#[derive(Default)]
struct Trazo {
    puntos: Vec<Punto>,
    cerrado: bool,
}

/// Letras de un rótulo que se escriben.
const MAX_ESCRITO: usize = 80;

/// Algo escrito en un plano.
struct Rotulo {
    donde: Punto,
    texto: String,
    /// Lo que miden sus letras, en las medidas del plano, y cuánto van giradas, en grados. Con cero, no lo dice.
    alto: f64,
    giro: f64,
}

/// Lo que hay que dibujar.
#[derive(Default)]
struct Dibujo {
    que: &'static str,
    titulo: Option<String>,
    trazos: Vec<Trazo>,
    marcas: Vec<(Punto, String)>,
    /// Lo que hay escrito en un plano: va sin punto.
    rotulos: Vec<Rotulo>,
    /// Son longitudes y latitudes, y no medidas de un plano.
    en_la_tierra: bool,
    puestos: usize,
}

impl Dibujo {
    fn nuevo(que: &'static str) -> Self {
        Self {
            que,
            en_la_tierra: true,
            ..Self::default()
        }
    }

    /// Un recorrido, y no un mapa con cosas.
    fn es_ruta(&self) -> bool {
        matches!(self.que, "Ruta GPX" | "Actividad deportiva")
    }

    fn cabe(&self, p: &Punto) -> bool {
        let en = |v: f64, tope: f64| v.is_finite() && v.abs() <= tope;
        if self.en_la_tierra {
            en(p.0, 180.0) && en(p.1, 90.0)
        } else {
            en(p.0, 1e12) && en(p.1, 1e12)
        }
    }

    fn trazo(&mut self, puntos: Vec<Punto>, cerrado: bool) {
        let puntos: Vec<Punto> = puntos.into_iter().filter(|p| self.cabe(p)).collect();
        self.puestos += puntos.len();
        if puntos.len() > 1 && self.trazos.len() < MAX_TRAZOS && self.puestos <= MAX_PUNTOS {
            self.trazos.push(Trazo { puntos, cerrado });
        }
    }

    fn rotulo(&mut self, p: Punto, texto: &str, alto: f64, giro: f64) {
        let texto = recortado(texto);
        if self.cabe(&p) && !texto.is_empty() && self.rotulos.len() < MAX_MARCAS {
            self.rotulos.push(Rotulo {
                donde: p,
                texto,
                alto,
                giro,
            });
        }
    }

    /// Lo que cruza el meridiano 180 va de 179 a -179, y puesto tal cual daría la vuelta al mundo por el otro lado. Si
    /// así queda más junto, lo del oeste se pone detrás de lo del este.
    fn por_el_camino_corto(&mut self) {
        if !self.en_la_tierra {
            return;
        }
        let mide = |suyos: &mut dyn Iterator<Item = f64>| {
            let (de, a) = suyos.fold((f64::MAX, f64::MIN), |(de, a), x| (de.min(x), a.max(x)));
            a - de
        };
        let detras = |x: f64| if x < 0.0 { x + 360.0 } else { x };
        let todos: Vec<f64> = self.puntos().map(|p| p.0).collect();
        let (tal_cual, dada) = (
            mide(&mut todos.iter().copied()),
            mide(&mut todos.iter().map(|x| detras(*x))),
        );
        // Un mapa del mundo entero se queda como está.
        if tal_cual <= 180.0 || dada > 180.0 {
            return;
        }
        let trazos = self.trazos.iter_mut().flat_map(|t| &mut t.puntos);
        let marcas = self.marcas.iter_mut().map(|m| &mut m.0);
        let rotulos = self.rotulos.iter_mut().map(|r| &mut r.donde);
        for p in trazos.chain(marcas).chain(rotulos) {
            p.0 = detras(p.0);
        }
    }

    fn puntos(&self) -> impl Iterator<Item = &Punto> {
        self.trazos
            .iter()
            .flat_map(|t| &t.puntos)
            .chain(self.marcas.iter().map(|m| &m.0))
            .chain(self.rotulos.iter().map(|r| &r.donde))
    }

    fn marca(&mut self, p: Punto, nombre: &str) {
        if self.cabe(&p) && self.marcas.len() < MAX_MARCAS {
            self.marcas.push((p, recortado(nombre)));
        }
    }
}

/// ¿Es de los que se dibujan? Por lo que lleva dentro; `nombre` solo ayuda con lo que no se distingue de otro.
pub(crate) fn lo_es(cabeza: &[u8], nombre: &str) -> bool {
    if cabeza.starts_with(b"\0\0\x27\x0a")
        || dwg::lo_es(cabeza)
        || dxf::es_binario(cabeza)
        || fit::lo_es(cabeza)
    {
        return true;
    }
    let texto = String::from_utf8_lossy(&cabeza[..cabeza.len().min(4096)]);
    let hay = |que: &str| texto.contains(que);
    let marcado = texto
        .trim_start_matches('\u{feff}')
        .trim_start()
        .starts_with('<');
    marcado && (hay("<gpx") || hay("<kml") || hay("<TrainingCenterDatabase"))
        || texto.trim_start().starts_with('{')
            && (hay("\"FeatureCollection\"") || hay("\"Feature\"") || nombre.ends_with(".geojson"))
        || es_dxf(&texto)
}

fn es_dxf(texto: &str) -> bool {
    let mut lineas = texto.lines().map(str::trim);
    let (mut uno, mut dos) = (lineas.next(), lineas.next());
    // Un 999 delante es un comentario.
    while uno == Some("999") {
        (uno, dos) = (lineas.next(), lineas.next());
    }
    uno == Some("0") && dos == Some("SECTION")
}

/// El dibujo, como un SVG.
///
/// # Errors
/// Si no es nada de esto, está dañado o no trae ni un punto.
pub fn dibujar(fuente: &mut dyn Fuente, nombre: &str) -> Result<String, Falla> {
    let tamano = fuente.seek(std::io::SeekFrom::End(0))?;
    fuente.rewind()?;
    // Por aquí pasa casi todo lo que se abre: con el principio se sabe si es un mapa, y solo entonces se lee entero.
    let nombre = nombre.to_lowercase();
    let mut cabeza = Vec::new();
    Read::take(&mut *fuente, 4096).read_to_end(&mut cabeza)?;
    fuente.rewind()?;
    let comprimido = cabeza.starts_with(b"PK\x03\x04") && nombre.ends_with(".kmz");
    if !comprimido && !lo_es(&cabeza, &nombre) {
        return Err(Falla::NoEs);
    }
    let b = if comprimido {
        let mut p = Paquete::abrir(fuente)?;
        let cual = p
            .nombres()
            .find(|n| n.to_ascii_lowercase().ends_with(".kml"))
            .map(str::to_owned)
            .ok_or(Falla::NoEs)?;
        p.leer(&cual, MAX_PIEZA)?
    } else {
        crate::entero(fuente, tamano, 256 << 20)?
    };
    if !lo_es(&b, &nombre) {
        return Err(Falla::NoEs);
    }
    let mut dibujo = if fit::lo_es(&b) {
        fit::leer(&b)?
    } else if dwg::lo_es(&b) {
        dwg::leer(&b)?
    } else if dxf::es_binario(&b) {
        dxf::leer(&dxf::de_binario(&b))
    } else if b.starts_with(b"\0\0\x27\x0a") {
        shapefile(&b)?
    } else {
        let texto = crate::texto::descifrar_marcado(&b);
        if es_dxf(&texto) {
            dxf::leer(&texto)
        } else if texto
            .trim_start_matches('\u{feff}')
            .trim_start()
            .starts_with('{')
        {
            geojson(&texto)?
        } else {
            de_marcado(&texto)
        }
    };
    if dibujo.trazos.is_empty() && dibujo.marcas.is_empty() && dibujo.rotulos.is_empty() {
        return Err(Falla::Vacio);
    }
    dibujo.por_el_camino_corto();
    Ok(en_papel(&dibujo))
}

/// GPX, KML y TCX: los tres son XML con puntos.
fn de_marcado(marcado: &str) -> Dibujo {
    let que = if marcado.contains("<gpx") {
        t!("Ruta GPX")
    } else if marcado.contains("<kml") {
        t!("Mapa KML")
    } else {
        t!("Actividad deportiva")
    };
    let mut d = Dibujo::nuevo(que);
    let mut linea: Vec<Punto> = Vec::new();
    let mut punto: Option<Punto> = None;
    let mut nombre = String::new();
    let mut texto = String::new();
    let mut anillo = false;
    for pieza in Piezas::de(marcado) {
        match pieza {
            Pieza::Abre {
                nombre: etiqueta,
                atributos,
                sola,
            } => {
                texto.clear();
                match &*etiqueta {
                    "wpt" | "trkpt" | "rtept" => {
                        let n = |cual| atributo(atributos, cual)?.trim().parse::<f64>().ok();
                        punto = n("lon").zip(n("lat")).map(|(x, y)| (x, y, None));
                        if sola {
                            linea.extend(punto.take());
                        }
                        if &*etiqueta == "wpt" {
                            nombre.clear();
                        }
                    }
                    "trackpoint" => punto = Some((f64::NAN, f64::NAN, None)),
                    "placemark" => nombre.clear(),
                    "linearring" => anillo = true,
                    _ => {}
                }
            }
            Pieza::Letras(t) => texto.push_str(&entidades::sin(t)),
            Pieza::Tal(t) => texto.push_str(t),
            Pieza::Cierra(etiqueta) => {
                let dicho = texto.trim();
                match &*etiqueta {
                    "name" => {
                        nombre = dicho.to_owned();
                        if d.titulo.is_none() && punto.is_none() && !dicho.is_empty() {
                            d.titulo = Some(recortado(dicho));
                        }
                    }
                    "ele" | "altitudemeters" => {
                        if let Some(p) = &mut punto {
                            p.2 = dicho.parse().ok().filter(|n: &f64| n.is_finite());
                        }
                    }
                    "latitudedegrees" => {
                        if let (Some(p), Ok(n)) = (&mut punto, dicho.parse()) {
                            p.1 = n;
                        }
                    }
                    "longitudedegrees" => {
                        if let (Some(p), Ok(n)) = (&mut punto, dicho.parse()) {
                            p.0 = n;
                        }
                    }
                    "wpt" => {
                        if let Some(p) = punto.take() {
                            d.marca(p, &nombre);
                        }
                    }
                    "trkpt" | "rtept" | "trackpoint" => linea.extend(punto.take()),
                    "trkseg" | "rte" | "track" => d.trazo(std::mem::take(&mut linea), false),
                    "coordinates" => {
                        let suyos: Vec<Punto> =
                            dicho.split_whitespace().filter_map(de_comas).collect();
                        match suyos[..] {
                            [solo] => d.marca(solo, &nombre),
                            _ => d.trazo(suyos, anillo),
                        }
                    }
                    // Los recorridos con hora de KML.
                    "coord" => {
                        let mut n = dicho.split_whitespace().map(str::parse::<f64>);
                        if let (Some(Ok(x)), Some(Ok(y))) = (n.next(), n.next()) {
                            linea.push((x, y, n.next().and_then(Result::ok)));
                        }
                    }
                    "linearring" => anillo = false,
                    _ => {}
                }
                texto.clear();
            }
        }
        if d.puestos + linea.len() > MAX_PUNTOS {
            break;
        }
    }
    d.trazo(linea, false);
    d
}

/// «-8.9,42.7,12»: longitud, latitud y altura.
fn de_comas(trozo: &str) -> Option<Punto> {
    let mut n = trozo.split(',').map(|n| n.trim().parse::<f64>().ok());
    Some((n.next()??, n.next()??, n.next().flatten()))
}

fn geojson(texto: &str) -> Res<Dibujo> {
    use serde_json::Value;
    let todo: Value = serde_json::from_str(texto).map_err(|_| Falla::Danado)?;
    let mut d = Dibujo::nuevo(t!("Mapa GeoJSON"));
    d.titulo = todo
        .get("name")
        .and_then(Value::as_str)
        .map(recortado)
        .filter(|t| !t.is_empty());
    fn punto(v: &Value) -> Option<Punto> {
        let v = v.as_array()?;
        Some((
            v.first()?.as_f64()?,
            v.get(1)?.as_f64()?,
            v.get(2).and_then(Value::as_f64),
        ))
    }
    fn linea(v: &Value) -> Vec<Punto> {
        v.as_array()
            .into_iter()
            .flatten()
            .filter_map(punto)
            .collect()
    }
    let nada = Vec::new();
    let mut pendientes: Vec<(&Value, String)> = vec![(&todo, String::new())];
    let mut miradas = 0;
    while let Some((v, nombre)) = pendientes.pop() {
        miradas += 1;
        if miradas > MAX_PUNTOS {
            break;
        }
        let lista = |cual: &str| v.get(cual).and_then(Value::as_array).unwrap_or(&nada);
        let c = v.get("coordinates").unwrap_or(&Value::Null);
        let partes = c.as_array().unwrap_or(&nada);
        match v.get("type").and_then(Value::as_str) {
            Some("FeatureCollection") => {
                pendientes.extend(lista("features").iter().rev().map(|f| (f, String::new())))
            }
            Some("Feature") => {
                let suyo = v.get("properties").and_then(|p| {
                    ["name", "nombre", "NAME", "title"]
                        .iter()
                        .find_map(|n| p.get(n)?.as_str())
                });
                if let Some(g) = v.get("geometry") {
                    pendientes.push((g, suyo.unwrap_or_default().to_owned()));
                }
            }
            Some("GeometryCollection") => {
                pendientes.extend(lista("geometries").iter().map(|g| (g, nombre.clone())));
            }
            Some("Point") => {
                if let Some(p) = punto(c) {
                    d.marca(p, &nombre);
                }
            }
            Some("MultiPoint") => linea(c).into_iter().for_each(|p| d.marca(p, &nombre)),
            Some("LineString") => d.trazo(linea(c), false),
            Some("MultiLineString") => partes.iter().for_each(|l| d.trazo(linea(l), false)),
            Some("Polygon") => partes.iter().for_each(|l| d.trazo(linea(l), true)),
            Some("MultiPolygon") => partes
                .iter()
                .filter_map(Value::as_array)
                .flatten()
                .for_each(|l| d.trazo(linea(l), true)),
            _ => {}
        }
    }
    Ok(d)
}

/// Los contornos de un Shapefile (`.shp`). Sus datos van en el `.dbf` de al lado.
fn shapefile(b: &[u8]) -> Res<Dibujo> {
    let entero = |i: usize| -> Option<i32> {
        Some(i32::from_le_bytes(
            b.get(i..i.checked_add(4)?)?.try_into().ok()?,
        ))
    };
    let real = |i: usize| -> Option<f64> {
        Some(f64::from_le_bytes(
            b.get(i..i.checked_add(8)?)?.try_into().ok()?,
        ))
    };
    let mut d = Dibujo::nuevo(t!("Contornos de un mapa"));
    // Con las esquinas fuera de la Tierra, va en metros.
    let esquinas: Vec<f64> = (0..4).filter_map(|n| real(36 + n * 8)).collect();
    if esquinas.len() < 4 {
        return Err(Falla::Danado);
    }
    d.en_la_tierra = esquinas[0].abs() <= 180.5
        && esquinas[2].abs() <= 180.5
        && esquinas[1].abs() <= 90.5
        && esquinas[3].abs() <= 90.5;
    let mut i = 100;
    while let Some(largo) = b.get(i + 4..i + 8) {
        let largo = u32::from_be_bytes([largo[0], largo[1], largo[2], largo[3]]) as usize * 2;
        let base = i + 8;
        let mut leer = || -> Option<()> {
            match entero(base)? % 10 {
                1 => d.marca((real(base + 4)?, real(base + 12)?, None), ""),
                tipo @ (3 | 5) => {
                    let partes = usize::try_from(entero(base + 36)?).ok()?;
                    let puntos = usize::try_from(entero(base + 40)?).ok()?;
                    if puntos.checked_mul(16)? > largo || partes.checked_mul(4)? > largo {
                        return None;
                    }
                    let desde = base + 44 + partes * 4;
                    for n in 0..partes {
                        let de = usize::try_from(entero(base + 44 + n * 4)?).ok()?;
                        let a = if n + 1 < partes {
                            usize::try_from(entero(base + 48 + n * 4)?).ok()?
                        } else {
                            puntos
                        };
                        let suyos = (de..a.min(puntos))
                            .filter_map(|p| {
                                Some((real(desde + p * 16)?, real(desde + p * 16 + 8)?, None))
                            })
                            .collect();
                        d.trazo(suyos, tipo == 5);
                    }
                }
                8 => {
                    let puntos = usize::try_from(entero(base + 36)?).ok()?;
                    for p in 0..puntos.min(MAX_MARCAS) {
                        d.marca(
                            (real(base + 40 + p * 16)?, real(base + 48 + p * 16)?, None),
                            "",
                        );
                    }
                }
                _ => {}
            }
            Some(())
        };
        // De un registro roto se pasa al siguiente.
        let _ = leer();
        i = base + largo;
        if largo == 0 || d.puestos > MAX_PUNTOS {
            break;
        }
    }
    Ok(d)
}

/// Metros entre dos puntos de la Tierra.
fn metros(a: &Punto, b: &Punto) -> f64 {
    let (la, lb) = (a.1.to_radians(), b.1.to_radians());
    let (dy, dx) = ((lb - la) / 2.0, (b.0 - a.0).to_radians() / 2.0);
    let h = dy.sin().powi(2) + la.cos() * lb.cos() * dx.sin().powi(2);
    2.0 * 6_371_000.0 * h.clamp(0.0, 1.0).sqrt().asin()
}

/// La medida redonda más grande que no pasa de `tope`: 1, 2 o 5 y sus ceros.
fn redondo(tope: f64) -> f64 {
    let base = 10_f64.powf(tope.max(1e-12).log10().floor());
    [5.0, 2.0, 1.0]
        .iter()
        .map(|n| n * base)
        .find(|n| *n <= tope)
        .unwrap_or(base)
}

fn largo(metros: f64) -> String {
    if metros >= 1000.0 {
        let km = metros / 1000.0;
        if km >= 100.0 {
            format!("{} km", miles(km.round() as u64))
        } else {
            let km = format!("{km:.1}");
            format!("{} km", con_su_coma(km.trim_end_matches(".0")))
        }
    } else {
        format!("{} m", metros.round())
    }
}

fn grados(v: f64, positivo: &str, negativo: &str) -> String {
    let lado = if v < 0.0 { negativo } else { positivo };
    format!("{}° {lado}", con_su_coma(&format!("{:.4}", v.abs())))
}

/// Un texto que no puede ser otra cosa dentro del SVG.
fn seguro(texto: &str) -> String {
    texto
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn en_papel(d: &Dibujo) -> String {
    let junta = |caja: [f64; 4], p: &Punto| {
        [
            caja[0].min(p.0),
            caja[1].min(p.1),
            caja[2].max(p.0),
            caja[3].max(p.1),
        ]
    };
    let suya = d
        .puntos()
        .fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], junta);
    // Lo escrito también ocupa: media altura por letra, más o menos.
    let caja = d
        .rotulos
        .iter()
        .filter(|r| r.alto.is_finite() && r.giro.is_finite())
        .map(|r| {
            let largo = r.alto.abs() * 0.7 * r.texto.chars().take(MAX_ESCRITO).count() as f64;
            let (s, c) = r.giro.to_radians().sin_cos();
            (r.donde.0 + largo * c, r.donde.1 + largo * s, None)
        })
        .filter(|p| p.0.is_finite() && p.1.is_finite())
        .fold(suya, |caja, p| junta(caja, &p));
    // En la Tierra, un grado hacia el este mide menos cuanto más al norte.
    let medio = (caja[1] + caja[3]) / 2.0;
    let aprieta = if d.en_la_tierra {
        medio.to_radians().cos().max(0.05)
    } else {
        1.0
    };
    let alturas: Vec<(f64, f64)> = perfil(d);
    let alto_del_mapa = ALTO - ARRIBA - ABAJO - if alturas.is_empty() { 0.0 } else { PERFIL };
    let ancho_del_mapa = ANCHO - MARGEN * 2.0;
    let (mide_x, mide_y) = (
        ((caja[2] - caja[0]) * aprieta).max(1e-9),
        (caja[3] - caja[1]).max(1e-9),
    );
    let solo_uno = mide_x < 1e-8 && mide_y < 1e-8;
    let escala = if solo_uno {
        1.0
    } else {
        (ancho_del_mapa / mide_x).min(alto_del_mapa / mide_y)
    };
    let (cx, cy) = ((caja[0] + caja[2]) / 2.0, (caja[1] + caja[3]) / 2.0);
    let en = |p: &Punto| {
        (
            ANCHO / 2.0 + (p.0 - cx) * aprieta * escala,
            ARRIBA + alto_del_mapa / 2.0 - (p.1 - cy) * escala,
        )
    };
    let mut s = String::with_capacity(1 << 16);
    let _ = write!(
        s,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{ANCHO}\" height=\"{ALTO}\" viewBox=\"0 0 {ANCHO} {ALTO}\" font-family=\"Helvetica\">\
         <rect width=\"{ANCHO}\" height=\"{ALTO}\" fill=\"#f4f1ea\"/>"
    );
    cuadricula(&mut s, alto_del_mapa);
    // Con demasiados puntos se salta alguno: a esta escala caen en el mismo sitio.
    let paso = (d.puestos / MAX_DIBUJADOS).max(1);
    for t in &d.trazos {
        let relleno = if t.cerrado {
            "#2f6f8f\" fill-opacity=\"0.14"
        } else {
            "none"
        };
        let _ = write!(
            s,
            "<path fill=\"{relleno}\" stroke=\"#1f5f80\" stroke-width=\"{}\" stroke-linejoin=\"round\" stroke-linecap=\"round\" d=\"",
            if d.trazos.len() > 400 { 1.0 } else { 3.0 }
        );
        let ultimo = t.puntos.len() - 1;
        for (i, p) in t.puntos.iter().enumerate() {
            if i % paso == 0 || i == ultimo {
                let (x, y) = en(p);
                let _ = write!(s, "{}{x:.1} {y:.1}", if i == 0 { 'M' } else { 'L' });
            }
        }
        s.push_str(if t.cerrado { "Z\"/>" } else { "\"/>" });
    }
    puntas(&mut s, d, &en);
    let mut puestos: Vec<(f64, f64, f64)> = Vec::new();
    for (p, nombre) in &d.marcas {
        let (x, y) = en(p);
        let _ = write!(
            s,
            "<circle cx=\"{x:.1}\" cy=\"{y:.1}\" r=\"6\" fill=\"#c2452d\" stroke=\"#f4f1ea\" stroke-width=\"2\"/>"
        );
        let corto: String = nombre.chars().take(40).collect();
        // Unos encima de otros no se lee ninguno: se queda el primero.
        let mide = corto.chars().count() as f64 * 16.0;
        let pisa = |(a, b, m): &(f64, f64, f64)| x < a + m && *a < x + mide && (y - b).abs() < 32.0;
        if puestos.len() < MAX_ROTULOS && !corto.is_empty() && !puestos.iter().any(pisa) {
            puestos.push((x, y, mide));
            let _ = write!(
                s,
                "<text x=\"{:.1}\" y=\"{:.1}\" font-size=\"32\" fill=\"#23302f\">{}</text>",
                x + 11.0,
                y + 10.0,
                seguro(&corto)
            );
        }
    }
    for r in &d.rotulos {
        let (x, y) = en(&r.donde);
        let sin_medida = if d.rotulos.len() > 80 { 11.0 } else { 22.0 };
        let alto = r.alto.abs() * escala;
        // Lo que saldría como una mota no se escribe: al acercarse tampoco se leería.
        let alto = match alto {
            a if a <= 0.0 || !a.is_finite() => sin_medida,
            a if a < 1.5 => continue,
            a => a.clamp(3.0, 90.0) * 1.35,
        };
        let giro = if r.giro.is_finite() && r.giro != 0.0 {
            format!(" transform=\"rotate({:.1} {x:.1} {y:.1})\"", -r.giro)
        } else {
            String::new()
        };
        let _ = write!(
            s,
            "<text x=\"{x:.1}\" y=\"{y:.1}\" font-size=\"{alto:.1}\"{giro} fill=\"#23302f\">{}</text>",
            seguro(&r.texto.chars().take(MAX_ESCRITO).collect::<String>())
        );
    }
    cabecera(&mut s, d, &suya);
    if !alturas.is_empty() {
        dibujar_perfil(&mut s, &alturas);
    }
    if d.en_la_tierra && !solo_uno {
        // Un grado de norte a sur son 111,2 kilómetros.
        let por_metro = escala / 111_195.0;
        let mide = redondo(260.0 / por_metro);
        let (x, y) = (ANCHO - MARGEN, ARRIBA + alto_del_mapa + 34.0);
        let _ = write!(
            s,
            "<path d=\"M{:.1} {y}L{x} {y}\" stroke=\"#23302f\" stroke-width=\"3\"/><text x=\"{x}\" y=\"{}\" font-size=\"32\" text-anchor=\"end\" fill=\"#23302f\">{}</text>",
            x - mide * por_metro,
            y - 10.0,
            largo(mide)
        );
    }
    s.push_str("</svg>");
    s
}

fn cuadricula(s: &mut String, alto: f64) {
    s.push_str("<g stroke=\"#23302f\" stroke-opacity=\"0.08\">");
    for n in 0..=10 {
        let x = MARGEN + (ANCHO - MARGEN * 2.0) * f64::from(n) / 10.0;
        let _ = write!(s, "<path d=\"M{x:.0} {ARRIBA}V{:.0}\"/>", ARRIBA + alto);
    }
    let filas = (alto / 142.0).round().max(1.0) as u32;
    for n in 0..=filas {
        let y = ARRIBA + alto * f64::from(n) / f64::from(filas);
        let _ = write!(s, "<path d=\"M{MARGEN} {y:.0}H{:.0}\"/>", ANCHO - MARGEN);
    }
    s.push_str("</g>");
}

/// Dónde empieza y dónde acaba una ruta.
fn puntas(s: &mut String, d: &Dibujo, en: &dyn Fn(&Punto) -> (f64, f64)) {
    if !d.es_ruta() {
        return;
    }
    let (Some(a), Some(z)) = (
        d.trazos.first().and_then(|t| t.puntos.first()),
        d.trazos.last().and_then(|t| t.puntos.last()),
    ) else {
        return;
    };
    for (p, color) in [(a, "#2f8f5b"), (z, "#23302f")] {
        let (x, y) = en(p);
        let _ = write!(
            s,
            "<circle cx=\"{x:.1}\" cy=\"{y:.1}\" r=\"10\" fill=\"{color}\" stroke=\"#f4f1ea\" stroke-width=\"3\"/>"
        );
    }
}

fn cabecera(s: &mut String, d: &Dibujo, caja: &[f64; 4]) {
    let titulo: String = d
        .titulo
        .as_deref()
        .unwrap_or(d.que)
        .chars()
        .take(70)
        .collect();
    let mut dichos = Vec::new();
    if d.titulo.is_some() {
        dichos.push(d.que.to_owned());
    }
    if d.en_la_tierra {
        let suma: f64 = d
            .trazos
            .iter()
            .filter(|t| !t.cerrado)
            .flat_map(|t| t.puntos.windows(2))
            .map(|p| metros(&p[0], &p[1]))
            .sum();
        if suma > 0.0 && d.es_ruta() {
            dichos.push(largo(suma));
        }
        let sube: f64 = d
            .trazos
            .iter()
            .flat_map(|t| t.puntos.windows(2))
            .filter_map(|p| Some(p[1].2? - p[0].2?))
            .filter(|n| *n > 0.0)
            .sum();
        if sube >= 1.0 && d.es_ruta() {
            dichos.push(tf!("{} m de subida", miles(sube.round() as u64)));
        }
    }
    let mut contar = |n: usize, uno: &str, varios: &str| match n {
        0 => {}
        1 => dichos.push(format!("1 {uno}")),
        n => dichos.push(format!("{} {varios}", miles(n as u64))),
    };
    if !d.en_la_tierra || d.trazos.len() > 1 {
        contar(d.trazos.len(), "trazo", "trazos");
    }
    contar(d.marcas.len(), t!("punto señalado"), t!("puntos señalados"));
    if d.en_la_tierra {
        // Pasado el 180, vuelve a contar desde el oeste.
        let largo = (caja[0] + caja[2]) / 2.0;
        let largo = if largo > 180.0 { largo - 360.0 } else { largo };
        dichos.push(format!(
            "{}, {}",
            grados((caja[1] + caja[3]) / 2.0, "N", "S"),
            grados(largo, "E", "O")
        ));
    }
    let _ = write!(
        s,
        "<text x=\"{MARGEN}\" y=\"158\" font-size=\"52\" font-weight=\"bold\" fill=\"#23302f\">{}</text>\
         <text x=\"{MARGEN}\" y=\"206\" font-size=\"36\" fill=\"#23302f\" fill-opacity=\"0.72\">{}</text>",
        seguro(&titulo),
        seguro(&dichos.join("  ·  "))
    );
}

/// La altura según se avanza: metros recorridos y metros de alto.
fn perfil(d: &Dibujo) -> Vec<(f64, f64)> {
    // En un mapa con muchas cosas sueltas no hay un camino del que contar las cuestas.
    if !d.es_ruta() {
        return Vec::new();
    }
    let mut va = 0.0;
    let mut hay = Vec::new();
    for t in d.trazos.iter().filter(|t| !t.cerrado) {
        let mut antes: Option<&Punto> = None;
        for p in &t.puntos {
            va += antes.map_or(0.0, |a| metros(a, p));
            antes = Some(p);
            hay.extend(p.2.map(|alto| (va, alto)));
        }
    }
    let (menos, mas) = hay
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.1), b.max(p.1)));
    if hay.len() < 3 || va < 1.0 || mas - menos < 1.0 {
        return Vec::new();
    }
    let paso = hay.len().div_ceil(1500);
    hay.into_iter().step_by(paso).collect()
}

fn dibujar_perfil(s: &mut String, alturas: &[(f64, f64)]) {
    let total = alturas.last().map_or(1.0, |p| p.0).max(1.0);
    let (menos, mas) = alturas
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.1), b.max(p.1)));
    let (suelo, techo) = (ALTO - ABAJO + 20.0, ALTO - ABAJO + 20.0 - 110.0);
    let en = |p: &(f64, f64)| {
        (
            MARGEN + (ANCHO - MARGEN * 2.0) * p.0 / total,
            suelo - (suelo - techo) * (p.1 - menos) / (mas - menos),
        )
    };
    let mut linea = String::new();
    for p in alturas {
        let (x, y) = en(p);
        let _ = write!(linea, "L{x:.1} {y:.1}");
    }
    let (x0, x1) = (MARGEN, ANCHO - MARGEN);
    let _ = write!(
        s,
        "<path fill=\"#1f5f80\" fill-opacity=\"0.16\" d=\"M{x0} {suelo}{linea}L{x1} {suelo}Z\"/>\
         <path fill=\"none\" stroke=\"#1f5f80\" stroke-width=\"2\" d=\"M{}\"/>\
         <text x=\"{x0}\" y=\"{}\" font-size=\"28\" fill=\"#23302f\" fill-opacity=\"0.72\">{} m</text>\
         <text x=\"{x0}\" y=\"{}\" font-size=\"28\" fill=\"#23302f\" fill-opacity=\"0.72\">{} m</text>",
        linea.trim_start_matches('L'),
        techo - 8.0,
        mas.round(),
        suelo + 28.0,
        menos.round()
    );
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::io::{Cursor, Seek, SeekFrom};

    fn de(texto: &str, nombre: &str) -> Res<String> {
        dibujar(&mut Cursor::new(texto.as_bytes().to_vec()), nombre)
    }

    /// Cuenta lo que se lee de él.
    struct Contado(Cursor<Vec<u8>>, usize);

    impl Read for Contado {
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            let n = self.0.read(b)?;
            self.1 += n;
            Ok(n)
        }
    }

    impl Seek for Contado {
        fn seek(&mut self, a: SeekFrom) -> std::io::Result<u64> {
            self.0.seek(a)
        }
    }

    /// De las Fiyi a Samoa se pasa del 180 al -180: son cien kilómetros, y no la vuelta al mundo.
    #[test]
    fn lo_que_cruza_el_meridiano_180_va_por_el_camino_corto() {
        let ruta = |puntos: &[(f64, f64)]| {
            let mut d = Dibujo::nuevo("Ruta GPX");
            d.trazo(puntos.iter().map(|p| (p.0, p.1, None)).collect(), false);
            d.marca((puntos[0].0, puntos[0].1, None), "Salida");
            d.por_el_camino_corto();
            d.puntos().map(|p| p.0).collect::<Vec<_>>()
        };
        assert_eq!(
            ruta(&[(179.5, -17.0), (-179.5, -16.0)]),
            [179.5, 180.5, 179.5]
        );
        // Lo que no lo cruza y un mapa del mundo entero se quedan como están.
        assert_eq!(ruta(&[(-9.0, 42.0), (3.0, 41.0)]), [-9.0, 3.0, -9.0]);
        let mundo = [(-170.0, 0.0), (-60.0, 0.0), (10.0, 0.0), (170.0, 0.0)];
        assert_eq!(ruta(&mundo), [-170.0, -60.0, 10.0, 170.0, -170.0]);
        let gpx = "<gpx><trk><trkseg><trkpt lat=\"-17\" lon=\"179.9\"/><trkpt lat=\"-17\" lon=\"-179.7\"/></trkseg></trk></gpx>";
        let svg = de(gpx, "a.gpx").expect("se dibuja");
        assert!(
            svg.contains("179,9000° O"),
            "el centro, desde el oeste: {svg}"
        );
    }

    #[test]
    fn dos_nombres_en_el_mismo_sitio_no_se_pisan() {
        let punto = |nombre: &str, sitio: &str| {
            format!(
                "<Placemark><name>{nombre}</name><Point><coordinates>{sitio}</coordinates></Point></Placemark>"
            )
        };
        let kml = format!(
            "<kml><Document>{}{}{}</Document></kml>",
            punto("Faro", "-9.0,42.0"),
            punto("Encima", "-9.0,42.0"),
            punto("Lejos", "-8.0,43.0")
        );
        let svg = dibujar(&mut Cursor::new(kml.into_bytes()), "a.kml").expect("se dibuja");
        assert!(svg.contains(">Faro<") && svg.contains(">Lejos<") && !svg.contains(">Encima<"));
        assert_eq!(svg.matches("<circle").count(), 3);
    }

    #[test]
    fn de_lo_que_no_es_un_mapa_solo_se_lee_el_principio() {
        for (b, nombre) in [
            (vec![7; 3 << 20], "foto.dng"),
            (b"una nota\n".repeat(400_000), "notas.txt"),
            ([&b"PK\x03\x04"[..], &[0; 1 << 20]].concat(), "comic.cbz"),
        ] {
            let mut f = Contado(Cursor::new(b), 0);
            assert_eq!(dibujar(&mut f, nombre), Err(Falla::NoEs), "{nombre}");
            assert!(f.1 <= 8192, "{nombre}: {}", f.1);
        }
    }

    #[test]
    fn una_ruta_dice_lo_que_mide_y_lo_que_sube() {
        let s = de(
            "<?xml version=\"1.0\"?><gpx version=\"1.1\"><trk><name>Monte &lt;Louro&gt;</name><trkseg>\
             <trkpt lat=\"42.75\" lon=\"-9.08\"><ele>10</ele></trkpt><trkpt lat=\"42.76\" lon=\"-9.08\"><ele>110</ele></trkpt>\
             <trkpt lat=\"42.77\" lon=\"-9.08\"><ele>60</ele></trkpt></trkseg></trk></gpx>",
            "a.gpx",
        )
        .expect("se dibuja");
        assert!(s.contains("Monte &lt;Louro&gt;"), "{s}");
        assert!(s.contains("2,2 km") && s.contains("100 m de subida"), "{s}");
    }

    #[test]
    fn de_un_mapa_no_pasa_ni_una_etiqueta_suya() {
        let s = de(
            r#"{"type":"FeatureCollection","features":[{"type":"Feature","properties":{"name":"<image href='http://x'/>"},"geometry":{"type":"Point","coordinates":[-9,42]}},
               {"type":"Feature","properties":{},"geometry":{"type":"Polygon","coordinates":[[[0,0],[1,0],[1,1],[0,0]]]}}]}"#,
            "a.geojson",
        )
        .expect("se dibuja");
        assert!(!s.contains("<image") && s.contains("&lt;image"), "{s}");
        assert_eq!(s.matches("<path fill=\"#2f6f8f").count(), 1);
        assert_eq!(
            de(r#"{"type":"FeatureCollection","features":[]}"#, "a.geojson"),
            Err(Falla::Vacio)
        );
        assert_eq!(de("{\"a\":1}", "a.json"), Err(Falla::NoEs));
    }

    #[test]
    fn un_plano_se_dibuja_con_sus_rotulos() {
        let s = de(
            "0\nSECTION\n2\nENTITIES\n0\nLINE\n10\n0\n20\n0\n11\n5\n21\n5\n0\nCIRCLE\n10\n2\n20\n2\n40\n1\n0\nMTEXT\n10\n1\n20\n1\n1\n\\fArial|b0;Planta\n0\nENDSEC\n0\nEOF\n",
            "a.dxf",
        )
        .expect("se dibuja");
        assert!(s.contains("2 trazos") && s.contains(">Planta<"), "{s}");
    }

    #[test]
    fn lo_que_no_es_un_numero_no_se_dibuja() {
        let s = de(
            "<kml><Placemark><Point><coordinates>nan,inf</coordinates></Point></Placemark></kml>",
            "a.kml",
        );
        assert_eq!(s, Err(Falla::Vacio));
        assert_eq!(redondo(730.0), 500.0);
    }
}
