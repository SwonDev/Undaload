//! Las que van en XML: 3MF, que es un ZIP, y COLLADA.

use std::collections::HashMap;

use super::gltf::{mover, por};
use super::{Malla, V3};
use crate::html::{Pieza, Piezas, atributo};
use crate::paquete::{MAX_PIEZA, Paquete};
use crate::{Falla, Res};

const IGUAL: [f32; 16] = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

/// Un objeto de un 3MF: sus triángulos, o de qué otros está hecho.
#[derive(Default)]
struct Objeto {
    puntos: Vec<V3>,
    caras: Vec<[u32; 3]>,
    partes: Vec<(String, [f32; 16])>,
}

/// «1 0 0 0 1 0 0 0 1 0 0 0»: tres filas de giro y una de sitio.
fn matriz(atributos: &str) -> [f32; 16] {
    let n: Vec<f32> = atributo(atributos, "transform")
        .unwrap_or_default()
        .split_whitespace()
        .filter_map(|n| n.parse().ok())
        .collect();
    if n.len() != 12 {
        return IGUAL;
    }
    [
        n[0], n[1], n[2], 0.0, n[3], n[4], n[5], 0.0, n[6], n[7], n[8], 0.0, n[9], n[10], n[11],
        1.0,
    ]
}

pub(super) fn de_3mf(p: &mut Paquete<'_>) -> Res<Malla> {
    let modelos: Vec<String> = p
        .nombres()
        .filter(|n| n.to_ascii_lowercase().ends_with(".model"))
        .take(500)
        .map(str::to_owned)
        .collect();
    if modelos.is_empty() {
        return Err(Falla::NoEs);
    }
    let mut m = Malla::nueva(t!("Pieza 3MF"));
    m.unidad = Some("mm");
    // Un objeto se llama con su número dentro de su archivo.
    let mut objetos: HashMap<String, Objeto> = HashMap::new();
    let mut puestos: Vec<(String, [f32; 16])> = Vec::new();
    let mut van = 0_usize;
    for modelo in &modelos {
        let bytes = p.leer(modelo, MAX_PIEZA)?;
        let texto = crate::texto::descifrar_marcado(&bytes);
        let de = |id: &str, donde: Option<String>| {
            let donde = donde.unwrap_or_else(|| modelo.clone());
            format!("{}#{id}", donde.trim_start_matches('/').to_lowercase())
        };
        let mut actual = String::new();
        for pieza in Piezas::de(&texto) {
            let Pieza::Abre {
                nombre, atributos, ..
            } = pieza
            else {
                continue;
            };
            let n = |cual| atributo(atributos, cual).and_then(|n| n.trim().parse::<f32>().ok());
            let v = |cual| atributo(atributos, cual).and_then(|n| n.trim().parse::<u32>().ok());
            match &*nombre {
                "model" => {
                    m.unidad = match atributo(atributos, "unit").as_deref() {
                        Some("inch") => Some("pulgadas"),
                        Some("centimeter") => Some("cm"),
                        Some("meter") => Some("m"),
                        Some("foot") => Some("pies"),
                        Some("micron") => Some("µm"),
                        _ => m.unidad,
                    }
                }
                "object" => {
                    actual = de(&atributo(atributos, "id").unwrap_or_default(), None);
                    objetos.entry(actual.clone()).or_default();
                }
                "vertex" | "triangle" => {
                    van += 1;
                    if van > super::MAX_VERTICES + super::MAX_CARAS {
                        return Err(Falla::Demasiado);
                    }
                    let Some(o) = objetos.get_mut(&actual) else {
                        continue;
                    };
                    if &*nombre == "vertex" {
                        let suyo = [n("x"), n("y"), n("z")].map(|n| n.unwrap_or(f32::NAN));
                        o.puntos.push(suyo);
                    } else if let (Some(a), Some(b), Some(c)) = (v("v1"), v("v2"), v("v3")) {
                        o.caras.push([a, b, c]);
                    }
                }
                "component" | "item" => {
                    let id = atributo(atributos, "objectid").unwrap_or_default();
                    // En los de producción cada pieza va en su archivo.
                    let suyo =
                        atributo(atributos, "p:path").or_else(|| atributo(atributos, "path"));
                    let suyo = (de(&id, suyo), matriz(atributos));
                    if &*nombre == "item" {
                        puestos.push(suyo);
                    } else if let Some(o) = objetos.get_mut(&actual) {
                        o.partes.push(suyo);
                    }
                }
                _ => {}
            }
        }
    }
    if puestos.is_empty() {
        puestos = objetos.keys().map(|k| (k.clone(), IGUAL)).collect();
    }
    let mut pendientes: Vec<(String, [f32; 16], u32)> =
        puestos.into_iter().map(|(k, t)| (k, t, 0)).collect();
    let mut vistos = 0;
    while let Some((cual, donde, hondo)) = pendientes.pop() {
        vistos += 1;
        if vistos > 100_000 || hondo > 64 {
            return Err(Falla::Danado);
        }
        let Some(o) = objetos.get(&cual) else {
            continue;
        };
        let base = m.vertices() as u32;
        for p in &o.puntos {
            m.punto(mover(&donde, *p))?;
        }
        for c in &o.caras {
            m.cara(c.map(|v| base.saturating_add(v)), None)?;
        }
        for (parte, suyo) in &o.partes {
            pendientes.push((parte.clone(), por(&donde, suyo), hondo + 1));
        }
    }
    m.acabar(true)
}

/// COLLADA: las mallas, cada una donde se dibujó. Su sitio en la escena no se sigue.
pub(super) fn collada(texto: &str) -> Res<Malla> {
    let mut m = Malla::nueva(t!("Escena COLLADA"));
    let mut listas: HashMap<String, Vec<f32>> = HashMap::new();
    let (mut fuente, mut vertices) = (String::new(), (String::new(), String::new()));
    // De un grupo de caras: a qué lista llama, en qué puesto, y cuántos números van por vértice.
    let (mut posicion, mut ancho) = (None::<(String, usize)>, 1);
    let mut lados: Vec<usize> = Vec::new();
    let mut grupo = "";
    let mut letras = String::new();
    let mut z_arriba = false;
    for pieza in Piezas::de(texto) {
        match pieza {
            Pieza::Abre {
                nombre, atributos, ..
            } => {
                letras.clear();
                let de = |cual| atributo(atributos, cual).unwrap_or_default();
                match &*nombre {
                    "source" => fuente = de("id"),
                    "vertices" => vertices.0 = de("id"),
                    "triangles" => (grupo, posicion, ancho) = ("triangles", None, 1),
                    "polylist" => (grupo, posicion, ancho) = ("polylist", None, 1),
                    "polygons" => (grupo, posicion, ancho) = ("polygons", None, 1),
                    "input" => {
                        let suya = de("source").trim_start_matches('#').to_owned();
                        let puesto: usize = de("offset").parse().unwrap_or(0).min(64);
                        match de("semantic").as_str() {
                            "POSITION" => vertices.1 = suya,
                            "VERTEX" => posicion = Some((suya, puesto)),
                            _ => {}
                        }
                        ancho = ancho.max(puesto + 1);
                    }
                    _ => {}
                }
            }
            Pieza::Letras(t) | Pieza::Tal(t) => letras.push_str(t),
            Pieza::Cierra(nombre) => {
                match &*nombre {
                    "up_axis" => z_arriba = letras.trim() == "Z_UP",
                    "float_array" => {
                        let n = letras
                            .split_ascii_whitespace()
                            .map(|n| n.parse().unwrap_or(f32::NAN))
                            .collect();
                        listas.insert(fuente.clone(), n);
                    }
                    "vcount" => {
                        lados = letras
                            .split_ascii_whitespace()
                            .filter_map(|n| n.parse().ok())
                            .collect();
                    }
                    "p" if !grupo.is_empty() => {
                        let Some((cual, puesto)) = &posicion else {
                            continue;
                        };
                        let cual = if *cual == vertices.0 {
                            &vertices.1
                        } else {
                            cual
                        };
                        let Some(lista) = listas.get(cual) else {
                            continue;
                        };
                        let base = m.vertices() as u32;
                        for v in lista.as_chunks::<3>().0 {
                            m.punto(*v)?;
                        }
                        let orden: Vec<u32> = letras
                            .split_ascii_whitespace()
                            .skip(*puesto)
                            .step_by(ancho)
                            .filter_map(|n| Some(base.saturating_add(n.parse().ok()?)))
                            .collect();
                        match grupo {
                            "triangles" => {
                                for c in orden.as_chunks::<3>().0 {
                                    m.cara(*c, None)?;
                                }
                            }
                            "polylist" => {
                                let mut va = 0_usize;
                                for n in &lados {
                                    let Some(suyos) = orden.get(va..va.saturating_add(*n)) else {
                                        break;
                                    };
                                    if suyos.len() >= 3 {
                                        m.poligono(suyos, None)?;
                                    }
                                    va += n;
                                }
                            }
                            _ if orden.len() >= 3 => m.poligono(&orden, None)?,
                            _ => {}
                        }
                    }
                    _ => {}
                }
                letras.clear();
            }
        }
    }
    m.reparos
        .push(t!("cada pieza se ve donde se dibujó, sin su sitio en la escena").to_owned());
    m.acabar(z_arriba)
}
