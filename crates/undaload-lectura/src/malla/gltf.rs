//! glTF 2.0, suelto o en un GLB. Lleva una escena de nudos, cada uno con su sitio; las texturas no se pintan.

use draco_core::DecodeLimits;
use draco_core::mesh_decoder::MeshDecoder;
use serde_json::Value;

use super::Malla;
use crate::{Falla, Res};

const MAX_NUDOS: usize = 100_000;
/// Puntos de una pieza comprimida.
const MAX_DRACO: u64 = 20_000_000;

pub(super) type M4 = [f32; 16];

pub(super) const IGUAL: M4 = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

pub(super) fn por(a: &M4, b: &M4) -> M4 {
    std::array::from_fn(|i| (0..4).map(|k| a[k * 4 + i % 4] * b[i / 4 * 4 + k]).sum())
}

pub(super) fn mover(m: &M4, p: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| m[i] * p[0] + m[4 + i] * p[1] + m[8 + i] * p[2] + m[12 + i])
}

pub(super) fn binario(b: &[u8]) -> Res<Malla> {
    let u32_en = |i: usize| -> Option<usize> {
        Some(u32::from_le_bytes(b.get(i..i.checked_add(4)?)?.try_into().ok()?) as usize)
    };
    let (mut i, mut texto, mut datos) = (12, None, None);
    while let (Some(mide), Some(tipo)) = (u32_en(i), b.get(i + 4..i + 8)) {
        let suyo = b
            .get(i + 8..(i + 8).saturating_add(mide))
            .ok_or(Falla::Danado)?;
        match tipo {
            b"JSON" if texto.is_none() => texto = Some(String::from_utf8_lossy(suyo)),
            b"BIN\0" if datos.is_none() => datos = Some(suyo),
            _ => {}
        }
        i += 8 + mide;
    }
    de_texto(&texto.ok_or(Falla::Danado)?, datos, None)
}

pub(crate) fn base64(texto: &str) -> Option<Vec<u8>> {
    let mut sale = Vec::with_capacity(texto.len() / 4 * 3);
    let (mut junto, mut bits) = (0_u32, 0);
    for b in texto.bytes() {
        let n = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            b if b.is_ascii_whitespace() => continue,
            _ => return None,
        };
        junto = junto << 6 | u32::from(n);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            sale.push((junto >> bits) as u8);
        }
    }
    Some(sale)
}

fn indice(v: &Value, cual: &str) -> Option<usize> {
    usize::try_from(v.get(cual)?.as_u64()?).ok()
}

struct Escena<'a> {
    todo: &'a Value,
    bytes: Vec<Option<std::borrow::Cow<'a, [u8]>>>,
    faltan: bool,
}

impl Escena<'_> {
    fn de(&self, lista: &str, cual: usize) -> Option<&Value> {
        self.todo.get(lista)?.get(cual)
    }

    /// Los números de un «accessor», de `ancho` en `ancho`.
    fn numeros(&self, cual: usize, ancho: usize) -> Option<Vec<f32>> {
        let a = self.de("accessors", cual)?;
        // Con meshopt los datos van comprimidos y aquí no hay nada. Los de Draco los saca `con_draco`.
        let vista = self.de("bufferViews", indice(a, "bufferView")?)?;
        let datos = self.bytes.get(indice(vista, "buffer")?)?.as_ref()?;
        let tipo = a.get("componentType")?.as_u64()?;
        let mide = match tipo {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            5125 | 5126 => 4,
            _ => return None,
        };
        let cuantos = indice(a, "count")?;
        let desde = indice(vista, "byteOffset")
            .unwrap_or(0)
            .checked_add(indice(a, "byteOffset").unwrap_or(0))?;
        let paso = indice(vista, "byteStride").unwrap_or(mide * ancho);
        // Antes de reservar nada, que quepa de verdad.
        let hasta = cuantos
            .checked_sub(1)?
            .checked_mul(paso)?
            .checked_add(desde)?
            .checked_add(mide * ancho)?;
        if hasta > datos.len() || paso == 0 {
            return None;
        }
        let normal = a.get("normalized").and_then(Value::as_bool) == Some(true);
        let mut sale = Vec::with_capacity(cuantos * ancho);
        for n in 0..cuantos {
            for e in 0..ancho {
                let i = desde + n * paso + e * mide;
                let b = &datos[i..i + mide];
                let (v, tope) = match tipo {
                    5120 => (f32::from(b[0] as i8), 127.0),
                    5121 => (f32::from(b[0]), 255.0),
                    5122 => (f32::from(i16::from_le_bytes([b[0], b[1]])), 32_767.0),
                    5123 => (f32::from(u16::from_le_bytes([b[0], b[1]])), 65_535.0),
                    // Un índice mayor que esto no cabe en los límites de la malla.
                    5125 => (u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32, 1.0),
                    _ => (f32::from_le_bytes([b[0], b[1], b[2], b[3]]), 1.0),
                };
                sale.push(if normal { v / tope } else { v });
            }
        }
        Some(sale)
    }

    fn color(&self, primitiva: &Value) -> Option<[u8; 3]> {
        let material = self.de("materials", indice(primitiva, "material")?)?;
        let base = material
            .get("pbrMetallicRoughness")?
            .get("baseColorFactor")?;
        // El archivo lo guarda en luz, y la pantalla lo quiere en tono.
        let tono = |i: usize| {
            let c = base.get(i)?.as_f64()?.clamp(0.0, 1.0);
            Some((c.powf(1.0 / 2.2) * 255.0) as u8)
        };
        Some([tono(0)?, tono(1)?, tono(2)?])
    }

    /// Los puntos y los triángulos de una pieza comprimida con Draco. Nada si no lo está, o si no se entiende.
    fn con_draco(&self, p: &Value) -> Option<(Vec<f32>, Vec<u32>)> {
        let suya = p.get("extensions")?.get("KHR_draco_mesh_compression")?;
        let vista = self.de("bufferViews", indice(suya, "bufferView")?)?;
        let datos = self.bytes.get(indice(vista, "buffer")?)?.as_ref()?;
        let desde = indice(vista, "byteOffset").unwrap_or(0);
        let bytes = datos.get(desde..desde.checked_add(indice(vista, "byteLength")?)?)?;
        let puntos = u32::try_from(indice(suya.get("attributes")?, "POSITION")?).ok()?;
        // Unos cientos de bytes pueden decir que son millones de puntos.
        let limites = DecodeLimits::default()
            .with_max_points(MAX_DRACO)
            .with_max_faces(MAX_DRACO * 2)
            .with_max_decoded_bytes(512 << 20);
        let malla = MeshDecoder::new().decode_bytes(bytes, limites).ok()?;
        let suyos = malla
            .attribute_by_unique_id(puntos)?
            .read_f32s(malla.num_points(), 3);
        let caras = malla.faces().iter().flatten().map(|p| p.0).collect();
        (!suyos.is_empty()).then_some((suyos, caras))
    }

    fn primitiva(&mut self, m: &mut Malla, p: &Value, donde: &M4) -> Res<()> {
        if let Some((puntos, caras)) = self.con_draco(p) {
            let base = m.puntos.len() as u32;
            for v in puntos.as_chunks::<3>().0 {
                m.punto(mover(donde, *v))?;
            }
            let color = self.color(p);
            for c in caras.as_chunks::<3>().0 {
                m.cara(c.map(|n| base.saturating_add(n)), color)?;
            }
            return Ok(());
        }
        let puntos = p
            .get("attributes")
            .and_then(|a| indice(a, "POSITION"))
            .and_then(|a| self.numeros(a, 3));
        let Some(puntos) = puntos else {
            self.faltan = true;
            return Ok(());
        };
        let base = m.puntos.len() as u32;
        for v in puntos.as_chunks::<3>().0 {
            m.punto(mover(donde, *v))?;
        }
        let orden: Vec<u32> = match p.get("indices") {
            Some(_) => {
                let Some(n) = indice(p, "indices").and_then(|a| self.numeros(a, 1)) else {
                    self.faltan = true;
                    return Ok(());
                };
                n.into_iter()
                    .map(|n| base.saturating_add(n as u32))
                    .collect()
            }
            None => (base..m.puntos.len() as u32).collect(),
        };
        let color = self.color(p);
        match p.get("mode").and_then(Value::as_u64).unwrap_or(4) {
            4 => {
                for c in orden.as_chunks::<3>().0 {
                    m.cara(*c, color)?;
                }
            }
            5 => {
                for c in orden.windows(3) {
                    m.cara([c[0], c[1], c[2]], color)?;
                }
            }
            6 => m.poligono(&orden, color)?,
            _ => {}
        }
        Ok(())
    }
}

/// Dónde pone un nudo lo suyo: con una matriz, o con lo que se mueve, gira y crece.
fn sitio(nudo: &Value) -> M4 {
    let lista = |cual: &str, n: usize| -> Option<Vec<f32>> {
        let v = nudo.get(cual)?.as_array()?;
        let v: Vec<f32> = v.iter().filter_map(|n| Some(n.as_f64()? as f32)).collect();
        (v.len() == n).then_some(v)
    };
    if let Some(m) = lista("matrix", 16).and_then(|m| M4::try_from(m).ok()) {
        return m;
    }
    let mut t = IGUAL;
    if let Some(v) = lista("translation", 3) {
        t[12..15].copy_from_slice(&v);
    }
    if let Some(q) = lista("rotation", 4) {
        let [x, y, z, w] = [q[0], q[1], q[2], q[3]];
        let giro = [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y + z * w),
            2.0 * (x * z - y * w),
            0.0,
            2.0 * (x * y - z * w),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z + x * w),
            0.0,
            2.0 * (x * z + y * w),
            2.0 * (y * z - x * w),
            1.0 - 2.0 * (x * x + y * y),
            0.0,
            0.0,
            0.0,
            0.0,
            1.0,
        ];
        t = por(&t, &giro);
    }
    if let Some(v) = lista("scale", 3) {
        let mut crece = IGUAL;
        (crece[0], crece[5], crece[10]) = (v[0], v[1], v[2]);
        t = por(&t, &crece);
    }
    t
}

/// ¿Es ese archivo el que nombra una dirección? Solo cuenta lo último: la carpeta en la que esté da igual.
fn se_llama(uri: &str, nombre: &str) -> bool {
    let ultimo = uri.rsplit('/').next().unwrap_or_default();
    ultimo.replace("%20", " ").eq_ignore_ascii_case(nombre)
}

pub(super) fn de_texto(
    texto: &str,
    datos: Option<&[u8]>,
    vecino: Option<(&str, &[u8])>,
) -> Res<Malla> {
    let todo: Value =
        serde_json::from_str(texto.trim_end_matches(['\0', ' '])).map_err(|_| Falla::Danado)?;
    let nada = Vec::new();
    let lista = |cual: &str| todo.get(cual).and_then(Value::as_array).unwrap_or(&nada);
    let mut fuera = false;
    let bytes = lista("buffers")
        .iter()
        .enumerate()
        .map(|(i, b)| match b.get("uri").and_then(Value::as_str) {
            None if i == 0 => datos.map(std::borrow::Cow::Borrowed),
            None => None,
            Some(uri) => {
                let dentro = uri
                    .strip_prefix("data:")
                    .and_then(|d| base64(d.split_once(";base64,")?.1));
                let al_lado = vecino.filter(|v| se_llama(uri, v.0));
                fuera |= dentro.is_none() && al_lado.is_none();
                dentro
                    .map(std::borrow::Cow::Owned)
                    .or(al_lado.map(|v| std::borrow::Cow::Borrowed(v.1)))
            }
        })
        .collect();
    let mut e = Escena {
        todo: &todo,
        bytes,
        faltan: false,
    };
    let mut m = Malla::nueva(t!("Escena glTF"));
    let raices = todo
        .get("scenes")
        .and_then(|s| s.get(indice(&todo, "scene").unwrap_or(0)))
        .and_then(|s| s.get("nodes"))
        .and_then(Value::as_array)
        .unwrap_or(&nada);
    let mut pendientes: Vec<(usize, M4, u32)> = raices
        .iter()
        .filter_map(|n| Some((usize::try_from(n.as_u64()?).ok()?, IGUAL, 0)))
        .collect();
    // Sin escena, todas sus mallas donde están.
    let sueltas = pendientes.is_empty();
    let mut vistos = 0;
    while let Some((cual, donde, hondo)) = pendientes.pop() {
        vistos += 1;
        if vistos > MAX_NUDOS || hondo > 256 {
            return Err(Falla::Danado);
        }
        let Some(nudo) = lista("nodes").get(cual) else {
            continue;
        };
        let suyo = por(&donde, &sitio(nudo));
        if let Some(malla) = indice(nudo, "mesh").and_then(|n| lista("meshes").get(n)) {
            for p in malla
                .get("primitives")
                .and_then(Value::as_array)
                .unwrap_or(&nada)
            {
                e.primitiva(&mut m, p, &suyo)?;
            }
        }
        for h in nudo
            .get("children")
            .and_then(Value::as_array)
            .unwrap_or(&nada)
        {
            if let Some(n) = h.as_u64().and_then(|n| usize::try_from(n).ok()) {
                pendientes.push((n, suyo, hondo + 1));
            }
        }
    }
    if sueltas {
        for malla in lista("meshes") {
            for p in malla
                .get("primitives")
                .and_then(Value::as_array)
                .unwrap_or(&nada)
            {
                e.primitiva(&mut m, p, &IGUAL)?;
            }
        }
    }
    if fuera {
        m.reparos
            .push(t!("parte de la escena va en otro archivo, a su lado").to_owned());
    } else if e.faltan {
        m.reparos
            .push(t!("parte de la escena va comprimida y no se ve").to_owned());
    }
    if !lista("textures").is_empty() {
        m.reparos.push(t!("se ve sin sus texturas").to_owned());
    }
    m.unidad = Some("m");
    if m.puntos.is_empty() && fuera {
        return Err(Falla::FaltaOtro);
    }
    if m.puntos.is_empty() && e.faltan {
        // Las dos formas de comprimir que hay acaban así: `KHR_draco_mesh_compression`, `EXT_meshopt_compression`.
        let comprimida = lista("extensionsRequired")
            .iter()
            .filter_map(Value::as_str)
            .any(|x| x.ends_with("_compression"));
        return Err(if comprimida {
            Falla::SinSoporte
        } else {
            Falla::NoEs
        });
    }
    m.acabar(false)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn lo_que_mueve_un_nudo_se_suma() {
        let nudo: Value = serde_json::from_str(
            r#"{"translation":[1,2,3],"rotation":[0,0,0.70710678,0.70710678],"scale":[2,2,2]}"#,
        )
        .expect("json");
        let p = mover(&sitio(&nudo), [1.0, 0.0, 0.0]);
        for (a, b) in p.iter().zip([1.0, 4.0, 3.0]) {
            assert!((a - b).abs() < 1e-5, "{p:?}");
        }
        assert_eq!(base64("aG9sYQ==").as_deref(), Some(&b"hola"[..]));
    }
}
