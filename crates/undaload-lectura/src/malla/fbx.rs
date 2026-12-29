//! FBX, el formato con el que se reparten casi todos los recursos de juegos: en binario o en texto. Se leen las piezas,
//! dónde va cada una y su color; las animaciones y las texturas, no.

use std::collections::HashMap;
use std::io::Read as _;

use super::gltf::{IGUAL, M4, mover, por};
use super::{Malla, V3};
use crate::{Falla, Res, trozo};

const MARCA: &[u8] = b"Kaydara FBX Binary";
const MAX_HONDO: usize = 64;
const MAX_NUDOS: usize = 4_000_000;
/// Lo que puede ocupar una lista de números ya sin comprimir.
const MAX_LISTA: u64 = 512 << 20;

enum Dato {
    Entero(i64),
    Real(f64),
    Texto(String),
    Lista(Vec<f64>),
}

#[derive(Default)]
struct Nudo {
    nombre: String,
    datos: Vec<Dato>,
    hijos: Vec<Self>,
}

impl Nudo {
    fn hijo(&self, nombre: &str) -> Option<&Self> {
        self.hijos.iter().find(|h| h.nombre == nombre)
    }

    fn numero(&self, i: usize) -> Option<f64> {
        match self.datos.get(i)? {
            Dato::Entero(n) => Some(*n as f64),
            Dato::Real(n) => Some(*n),
            _ => None,
        }
    }

    fn id(&self, i: usize) -> Option<i64> {
        match self.datos.get(i)? {
            Dato::Entero(n) => Some(*n),
            Dato::Real(n) => Some(*n as i64),
            _ => None,
        }
    }

    fn texto(&self, i: usize) -> &str {
        match self.datos.get(i) {
            Some(Dato::Texto(t)) => t,
            _ => "",
        }
    }

    /// Los números de una lista, vaya en un dato o en muchos.
    fn lista(&self, nombre: &str) -> Vec<f64> {
        let Some(h) = self.hijo(nombre) else {
            return Vec::new();
        };
        if let Some(Dato::Lista(l)) = h.datos.first() {
            return l.clone();
        }
        (0..h.datos.len()).filter_map(|i| h.numero(i)).collect()
    }

    /// Una propiedad de tres números de las que van en «Properties70».
    fn terna(&self, cual: &str) -> Option<V3> {
        let todas = self.hijo("Properties70")?;
        let p = todas.hijos.iter().find(|p| p.texto(0) == cual)?;
        let de = |i| p.numero(i).map(|n| n as f32);
        Some([de(4)?, de(5)?, de(6)?])
    }
}

pub(super) fn lo_es(cabeza: &[u8]) -> bool {
    cabeza.starts_with(MARCA) || {
        let t = String::from_utf8_lossy(&cabeza[..cabeza.len().min(1024)]);
        t.trim_start().starts_with("; FBX ") || t.contains("FBXHeaderExtension:")
    }
}

pub(super) fn leer(b: &[u8]) -> Res<Malla> {
    let raiz = if b.starts_with(MARCA) {
        binario(b)?
    } else {
        de_texto(&String::from_utf8_lossy(b))?
    };
    escena(&raiz)
}

struct Lector<'a> {
    b: &'a [u8],
    va: usize,
    /// Desde la 7.5, las cuentas son de ocho bytes.
    ancho: bool,
    nudos: usize,
}

impl<'a> Lector<'a> {
    fn trozo(&mut self, n: usize) -> Res<&'a [u8]> {
        trozo(self.b, &mut self.va, n)
    }

    fn u32(&mut self) -> Res<usize> {
        let t = self.trozo(4)?;
        Ok(u32::from_le_bytes([t[0], t[1], t[2], t[3]]) as usize)
    }

    fn cuenta(&mut self) -> Res<usize> {
        let bajo = self.u32()?;
        if self.ancho {
            let alto = self.u32()?;
            return usize::try_from((alto as u64) << 32 | bajo as u64).map_err(|_| Falla::Danado);
        }
        Ok(bajo)
    }

    fn nudo(&mut self, hondo: usize) -> Res<Option<Nudo>> {
        let (fin, cuantos, _) = (self.cuenta()?, self.cuenta()?, self.cuenta()?);
        let mide = usize::from(self.trozo(1)?[0]);
        let nombre = String::from_utf8_lossy(self.trozo(mide)?).into_owned();
        if fin == 0 {
            return Ok(None);
        }
        self.nudos += 1;
        if hondo > MAX_HONDO || self.nudos > MAX_NUDOS || fin > self.b.len() {
            return Err(Falla::Danado);
        }
        let mut n = Nudo {
            nombre,
            ..Nudo::default()
        };
        for _ in 0..cuantos {
            let d = self.dato()?;
            n.datos.push(d);
        }
        while self.va < fin {
            match self.nudo(hondo + 1)? {
                Some(h) => n.hijos.push(h),
                None => break,
            }
        }
        self.va = fin.max(self.va);
        Ok(Some(n))
    }

    fn dato(&mut self) -> Res<Dato> {
        let tipo = self.trozo(1)?[0];
        let real = |t: &[u8]| t.try_into().map(f64::from_le_bytes).unwrap_or(0.0);
        Ok(match tipo {
            b'Y' => {
                let t = self.trozo(2)?;
                Dato::Entero(i64::from(i16::from_le_bytes([t[0], t[1]])))
            }
            b'C' | b'B' => Dato::Entero(i64::from(self.trozo(1)?[0])),
            b'I' => Dato::Entero(i64::from(self.u32()? as u32 as i32)),
            b'F' => Dato::Real(f64::from(f32::from_bits(self.u32()? as u32))),
            b'D' => Dato::Real(real(self.trozo(8)?)),
            b'L' => {
                let t = self.trozo(8)?;
                Dato::Entero(t.try_into().map(i64::from_le_bytes).unwrap_or(0))
            }
            b'S' | b'R' => {
                let n = self.u32()?;
                Dato::Texto(String::from_utf8_lossy(self.trozo(n)?).into_owned())
            }
            b'f' | b'd' | b'l' | b'i' | b'b' | b'c' => {
                let (cuantos, como, ocupa) = (self.u32()?, self.u32()?, self.u32()?);
                let mide = match tipo {
                    b'd' | b'l' => 8,
                    b'f' | b'i' => 4,
                    _ => 1,
                };
                let entero = cuantos as u64 * mide as u64;
                if entero > MAX_LISTA {
                    return Err(Falla::Demasiado);
                }
                let suelto;
                let t = if como == 0 {
                    self.trozo(entero as usize)?
                } else {
                    let mut sale = Vec::new();
                    flate2::read::ZlibDecoder::new(self.trozo(ocupa)?)
                        .take(entero)
                        .read_to_end(&mut sale)?;
                    suelto = sale;
                    &suelto
                };
                Dato::Lista(match tipo {
                    b'd' => t
                        .as_chunks::<8>()
                        .0
                        .iter()
                        .map(|x| f64::from_le_bytes(*x))
                        .collect(),
                    b'l' => t
                        .as_chunks::<8>()
                        .0
                        .iter()
                        .map(|x| i64::from_le_bytes(*x) as f64)
                        .collect(),
                    b'f' => t
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|x| f64::from(f32::from_le_bytes(*x)))
                        .collect(),
                    b'i' => t
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|x| f64::from(i32::from_le_bytes(*x)))
                        .collect(),
                    _ => t.iter().map(|x| f64::from(*x)).collect(),
                })
            }
            _ => return Err(Falla::Danado),
        })
    }
}

fn binario(b: &[u8]) -> Res<Nudo> {
    let version = b.get(23..27).ok_or(Falla::Danado)?;
    let version = u32::from_le_bytes([version[0], version[1], version[2], version[3]]);
    let mut l = Lector {
        b,
        va: 27,
        ancho: version >= 7500,
        nudos: 0,
    };
    let mut raiz = Nudo::default();
    while l.va + 13 < b.len() {
        match l.nudo(0) {
            Ok(Some(n)) => raiz.hijos.push(n),
            Ok(None) => break,
            // De uno cortado, lo que haya llegado.
            Err(Falla::Danado) if !raiz.hijos.is_empty() => break,
            Err(e) => return Err(e),
        }
    }
    Ok(raiz)
}

/// El de texto: «Nombre: datos, separados, por, comas {» y lo suyo dentro.
fn de_texto(t: &str) -> Res<Nudo> {
    let mut pila = vec![Nudo::default()];
    let mut nudos = 0;
    for linea in t.lines() {
        let l = linea.trim();
        if l.is_empty() || l.starts_with(';') {
            continue;
        }
        if l == "}" {
            if pila.len() > 1 {
                cerrar(&mut pila);
            }
            continue;
        }
        let abre = l.ends_with('{');
        let cuerpo = l.trim_end_matches('{').trim();
        // El nombre no lleva comillas ni comas: si las hay antes de los dos puntos, es que sigue la lista de antes.
        let partida = cuerpo
            .split_once(':')
            .filter(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_alphanumeric() || c == '_'));
        let Some((nombre, resto)) = partida else {
            if let Some(n) = pila.last_mut().and_then(|n| n.hijos.last_mut()) {
                sumar(n, cuerpo);
            }
            continue;
        };
        nudos += 1;
        if nudos > MAX_NUDOS || pila.len() > MAX_HONDO {
            return Err(Falla::Danado);
        }
        let mut n = Nudo {
            nombre: nombre.to_owned(),
            ..Nudo::default()
        };
        sumar(&mut n, resto);
        if abre {
            pila.push(n);
        } else if let Some(padre) = pila.last_mut() {
            // Las listas van en un nudo que se llama «a», dentro del suyo.
            padre.hijos.push(n);
        }
    }
    while pila.len() > 1 {
        cerrar(&mut pila);
    }
    pila.pop().ok_or(Falla::Danado)
}

fn cerrar(pila: &mut Vec<Nudo>) {
    let Some(mut n) = pila.pop() else { return };
    if n.hijos.len() == 1 && n.hijos[0].nombre == "a" {
        n.datos = std::mem::take(&mut n.hijos[0].datos);
        n.hijos.clear();
    }
    if let Some(p) = pila.last_mut() {
        p.hijos.push(n);
    }
}

fn sumar(n: &mut Nudo, texto: &str) {
    let mut resto = texto.trim();
    while !resto.is_empty() {
        let (uno, sigue) = if let Some(r) = resto.strip_prefix('"') {
            let (t, s) = r.split_once('"').unwrap_or((r, ""));
            (
                Some(Dato::Texto(t.to_owned())),
                s.trim_start().trim_start_matches(','),
            )
        } else {
            let (t, s) = resto.split_once(',').unwrap_or((resto, ""));
            let t = t.trim();
            let v = t
                .parse()
                .map(Dato::Entero)
                .or_else(|_| t.parse().map(Dato::Real))
                .ok()
                .or_else(|| {
                    (!t.is_empty() && !t.starts_with('*')).then(|| Dato::Texto(t.to_owned()))
                });
            (v, s)
        };
        n.datos.extend(uno);
        resto = sigue.trim_start();
    }
}

/// Giros en grados, primero el de X.
fn girar(g: V3) -> M4 {
    let [(sx, cx), (sy, cy), (sz, cz)] = g.map(|a| a.to_radians().sin_cos());
    let x = [
        1.0, 0.0, 0.0, 0.0, 0.0, cx, sx, 0.0, 0.0, -sx, cx, 0.0, 0.0, 0.0, 0.0, 1.0,
    ];
    let y = [
        cy, 0.0, -sy, 0.0, 0.0, 1.0, 0.0, 0.0, sy, 0.0, cy, 0.0, 0.0, 0.0, 0.0, 1.0,
    ];
    let z = [
        cz, sz, 0.0, 0.0, -sz, cz, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ];
    por(&z, &por(&y, &x))
}

fn llevar(p: V3) -> M4 {
    let mut m = IGUAL;
    m[12..15].copy_from_slice(&p);
    m
}

fn crecer(e: V3) -> M4 {
    let mut m = IGUAL;
    (m[0], m[5], m[10]) = (e[0], e[1], e[2]);
    m
}

/// Dónde pone un objeto lo suyo, sin contar con su padre.
fn sitio(n: &Nudo) -> M4 {
    let de = |cual| n.terna(cual);
    let cero = [0.0; 3];
    let mut m = llevar(de("Lcl Translation").unwrap_or(cero));
    m = por(&m, &llevar(de("RotationOffset").unwrap_or(cero)));
    let eje = de("RotationPivot").unwrap_or(cero);
    m = por(&m, &llevar(eje));
    m = por(&m, &girar(de("PreRotation").unwrap_or(cero)));
    m = por(&m, &girar(de("Lcl Rotation").unwrap_or(cero)));
    m = por(&m, &llevar(eje.map(|n| -n)));
    m = por(&m, &llevar(de("ScalingOffset").unwrap_or(cero)));
    let eje = de("ScalingPivot").unwrap_or(cero);
    m = por(&m, &llevar(eje));
    m = por(&m, &crecer(de("Lcl Scaling").unwrap_or([1.0; 3])));
    por(&m, &llevar(eje.map(|n| -n)))
}

/// Lo que solo mueve la pieza, y no lo que cuelga de ella.
fn sitio_propio(n: &Nudo) -> M4 {
    let m = llevar(n.terna("GeometricTranslation").unwrap_or_default());
    let m = por(&m, &girar(n.terna("GeometricRotation").unwrap_or_default()));
    por(&m, &crecer(n.terna("GeometricScaling").unwrap_or([1.0; 3])))
}

fn escena(raiz: &Nudo) -> Res<Malla> {
    let objetos = raiz.hijo("Objects").ok_or(Falla::Danado)?;
    let mut por_id: HashMap<i64, &Nudo> = HashMap::new();
    // En los de antes, cada cosa se llama por su nombre y no por un número.
    let mut por_nombre: HashMap<&str, i64> = HashMap::new();
    for (i, o) in objetos.hijos.iter().enumerate() {
        let id = o.id(0).unwrap_or_else(|| {
            let suyo = -(i as i64) - 1;
            por_nombre.insert(o.texto(0), suyo);
            suyo
        });
        por_id.insert(id, o);
    }
    let mut padres: HashMap<i64, i64> = HashMap::new();
    let mut hijos: HashMap<i64, Vec<i64>> = HashMap::new();
    for c in raiz
        .hijos
        .iter()
        .filter(|h| h.nombre == "Connections")
        .flat_map(|c| &c.hijos)
    {
        let extremo = |i: usize| c.id(i).or_else(|| por_nombre.get(c.texto(i)).copied());
        if let (Some(hijo), Some(padre)) = (extremo(1), extremo(2)) {
            if por_id.get(&padre).is_some_and(|p| p.nombre == "Model") {
                padres.insert(hijo, padre);
            }
            hijos.entry(padre).or_default().push(hijo);
        }
    }
    let mut m = Malla::nueva("Escena FBX");
    let donde = |mut id: i64| {
        let mut suyo = IGUAL;
        // Un padre que fuera su propio abuelo no acabaría nunca.
        for _ in 0..256 {
            let Some(o) = por_id.get(&id) else { break };
            suyo = por(&sitio(o), &suyo);
            let Some(p) = padres.get(&id) else { break };
            id = *p;
        }
        suyo
    };
    let mut con_textura = false;
    for (id, o) in &por_id {
        con_textura |= o.nombre == "Texture";
        if o.nombre != "Model" {
            continue;
        }
        let suyos = hijos.get(id).map_or(&[][..], Vec::as_slice);
        let colores: Vec<Option<[u8; 3]>> = suyos
            .iter()
            .filter_map(|h| por_id.get(h))
            .filter(|h| h.nombre == "Material")
            .map(|h| {
                let c = h.terna("DiffuseColor").or_else(|| h.terna("Diffuse"))?;
                Some(c.map(|n| (n.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8))
            })
            .collect();
        let piezas = suyos
            .iter()
            .filter_map(|h| por_id.get(h).copied())
            .filter(|h| h.nombre == "Geometry")
            // En los de antes de 2011, la pieza va dentro del objeto.
            .chain(o.hijo("Vertices").map(|_| *o));
        for g in piezas {
            let suyo = por(&donde(*id), &sitio_propio(o));
            pieza(&mut m, g, &suyo, &colores)?;
        }
    }
    if con_textura {
        m.reparos.push("se ve sin sus texturas".to_owned());
    }
    let ajustes = raiz
        .hijo("GlobalSettings")
        .and_then(|g| g.hijo("Properties70"));
    let ajuste = |cual: &str| {
        let p = ajustes?.hijos.iter().find(|p| p.texto(0) == cual)?;
        p.numero(4)
    };
    let z_arriba = ajuste("UpAxis") == Some(2.0);
    m.unidad = match ajuste("UnitScaleFactor") {
        Some(1.0) => Some("cm"),
        Some(100.0) => Some("m"),
        Some(0.1) => Some("mm"),
        _ => None,
    };
    m.acabar(z_arriba)
}

fn pieza(m: &mut Malla, g: &Nudo, donde: &M4, colores: &[Option<[u8; 3]>]) -> Res<()> {
    let base = m.puntos.len() as u32;
    let puntos = g.lista("Vertices");
    for p in puntos.as_chunks::<3>().0 {
        m.punto(mover(donde, p.map(|n| n as f32)))?;
    }
    let reparto = g
        .hijo("LayerElementMaterial")
        .map(|l| l.lista("Materials"))
        .unwrap_or_default();
    let (mut lados, mut cual) = (Vec::new(), 0);
    for i in g.lista("PolygonVertexIndex") {
        // El último de cada cara va en negativo.
        let i = i as i64;
        let v = if i < 0 { !i } else { i };
        lados.push(base.saturating_add(u32::try_from(v).unwrap_or(u32::MAX)));
        if i < 0 {
            let suyo = reparto
                .get(cual)
                .or(reparto.first())
                .map_or(0, |n| *n as usize);
            if lados.len() >= 3 {
                m.poligono(&lados, colores.get(suyo).copied().flatten())?;
            }
            lados.clear();
            cual += 1;
        }
    }
    Ok(())
}
