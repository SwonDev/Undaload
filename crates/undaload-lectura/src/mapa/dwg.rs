//! Planos DWG, los de AutoCAD desde la versión 2000. Los descifra `opendwg`, y lo que lleva se dibuja como el de un DXF.

use std::collections::{HashMap, HashSet};

use opendwg::object::{Entity, EntityList, Insert, SplineForm, Text};
use opendwg::{Drawing, Error, Handle};

use super::dxf::{Bloque, Pieza, pintar};
use super::{Dibujo, MAX_PUNTOS};
use crate::{Falla, Res};

pub(super) fn lo_es(cabeza: &[u8]) -> bool {
    cabeza.starts_with(b"AC10")
        && cabeza
            .get(4..6)
            .is_some_and(|n| n.iter().all(u8::is_ascii_digit))
}

pub(super) fn leer(b: &[u8]) -> Res<Dibujo> {
    let d = Drawing::from_bytes(b).map_err(|e| match e {
        Error::Encrypted(_) => Falla::ConClave,
        // Las de antes del 2000 van de otra manera: de esas, su ficha y su vista previa.
        Error::UnsupportedVersion(_) => Falla::NoEs,
        _ => Falla::Danado,
    })?;
    let mut puntos = 0;
    let modelo = piezas(&d, d.model_space(), &mut puntos);
    // Solo los bloques que se usan: un plano puede traer una biblioteca entera.
    let mut bloques = HashMap::new();
    let mut vistos = HashSet::new();
    let mut pendientes: Vec<Handle> = usa(&d, d.model_space());
    while let Some(h) = pendientes.pop() {
        if !vistos.insert(h) || puntos > MAX_PUNTOS {
            continue;
        }
        let Some(r) = d.block_record(h) else { continue };
        pendientes.extend(usa(&d, h));
        let suyo = Bloque {
            base: (r.base_point[0], r.base_point[1]),
            piezas: piezas(&d, h, &mut puntos),
        };
        bloques.insert(clave(h), suyo);
    }
    Ok(pintar("Plano de AutoCAD", &modelo, &bloques))
}

/// Los bloques se llaman por su número: puede haber dos con el mismo nombre.
fn clave(h: Handle) -> String {
    format!("{:x}", h.0)
}

fn usa(d: &Drawing, donde: Handle) -> Vec<Handle> {
    d.entities_in(donde)
        .filter_map(|h| match d.entity(h)?.1 {
            Entity::Insert(i) => Some(i.block),
            Entity::MInsert(m) => Some(m.insert.block),
            Entity::Dimension(x) => Some(x.common.block),
            _ => None,
        })
        .collect()
}

fn suelta(tipo: &str, p: [f64; 3]) -> Pieza {
    Pieza {
        tipo: tipo.to_owned(),
        x: vec![p[0]],
        y: vec![p[1]],
        combas: vec![0.0],
        ..Pieza::default()
    }
}

fn hasta(mut p: Pieza, otro: [f64; 3]) -> Pieza {
    (p.x2, p.y2) = (Some(otro[0]), Some(otro[1]));
    p
}

fn seguida(
    tipo: &str,
    puntos: impl Iterator<Item = [f64; 2]>,
    combas: &[f64],
    cerrada: bool,
) -> Pieza {
    let (x, y): (Vec<f64>, Vec<f64>) = puntos.map(|p| (p[0], p[1])).unzip();
    let mut combas = combas.to_vec();
    combas.resize(x.len(), 0.0);
    Pieza {
        tipo: tipo.to_owned(),
        x,
        y,
        combas,
        marcas: i64::from(cerrada),
        ..Pieza::default()
    }
}

fn rotulo(t: &Text) -> Pieza {
    Pieza {
        texto: t.value.clone(),
        n40: t.height,
        n50: t.rotation.to_degrees(),
        del_reves: t.extrusion[2] < 0.0,
        ..suelta("TEXT", t.insertion)
    }
}

fn puesto(i: &Insert, a: [f64; 3]) -> Pieza {
    Pieza {
        nombre: clave(i.block),
        n41: i.scale[0],
        n42: i.scale[1],
        // Aquí los giros van en radianes, y en un DXF, en grados.
        n50: i.rotation.to_degrees(),
        del_reves: i.extrusion[2] < 0.0,
        ..suelta("INSERT", a)
    }
}

/// Lo que cuelga de otra cosa: los vértices de una polilínea o los rótulos de un bloque.
fn suyas<'a>(d: &'a Drawing, l: &'a EntityList) -> impl Iterator<Item = &'a Entity> {
    let lista: &[Handle] = match l {
        EntityList::Owned(l) => l,
        _ => &[],
    };
    lista.iter().filter_map(|h| Some(d.entity(*h)?.1))
}

fn piezas(d: &Drawing, donde: Handle, puntos: &mut usize) -> Vec<Pieza> {
    /// De una rejilla de bloques, los que se ponen.
    const MAX_REJILLA: i16 = 200;
    let mut sale = Vec::new();
    for h in d.entities_in(donde) {
        if *puntos > MAX_PUNTOS {
            break;
        }
        let Some((comun, e)) = d.entity(h) else {
            continue;
        };
        if comun.invisible {
            continue;
        }
        let antes = sale.len();
        match e {
            Entity::Line(l) => sale.push(hasta(suelta("LINE", l.start), l.end)),
            Entity::Circle(c) => sale.push(Pieza {
                n40: c.radius,
                del_reves: c.extrusion[2] < 0.0,
                ..suelta("CIRCLE", c.center)
            }),
            Entity::Arc(a) => sale.push(Pieza {
                n40: a.circle.radius,
                n50: a.start_angle.to_degrees(),
                n51: a.end_angle.to_degrees(),
                del_reves: a.circle.extrusion[2] < 0.0,
                ..suelta("ARC", a.circle.center)
            }),
            Entity::Ellipse(o) => sale.push(Pieza {
                n40: o.axis_ratio,
                n41: o.start_angle,
                n42: o.end_angle,
                ..hasta(suelta("ELLIPSE", o.center), o.major_axis)
            }),
            // Los de dentro de un bloque son marcas de quien lo hizo, como las de una cota.
            Entity::Point(p) if donde == d.model_space() => {
                sale.push(suelta("POINT", p.position));
            }
            Entity::Solid(s) => {
                // Sus dos últimas esquinas van cambiadas.
                let c = s.corners;
                sale.push(Pieza {
                    del_reves: s.extrusion[2] < 0.0,
                    ..seguida(
                        "LWPOLYLINE",
                        [c[0], c[1], c[3], c[2]].into_iter(),
                        &[],
                        true,
                    )
                });
            }
            Entity::Face3d(f) => {
                let c = f.corners.into_iter().map(|c| [c[0], c[1]]);
                sale.push(seguida("LWPOLYLINE", c, &[], true));
            }
            Entity::LwPolyline(p) => sale.push(Pieza {
                del_reves: p.extrusion[2] < 0.0,
                ..seguida(
                    "LWPOLYLINE",
                    p.points.iter().copied(),
                    &p.bulges,
                    p.flags & 0x200 != 0 || p.flags & 1 != 0,
                )
            }),
            Entity::Polyline2d(p) => {
                let v: Vec<_> = suyas(d, &p.vertices)
                    .filter_map(|v| match v {
                        // Los que solo gobiernan una curva no están en ella.
                        Entity::Vertex2d(v) if v.flags & 16 == 0 => {
                            Some(([v.point[0], v.point[1]], v.bulge))
                        }
                        _ => None,
                    })
                    .collect();
                let combas: Vec<f64> = v.iter().map(|v| v.1).collect();
                sale.push(Pieza {
                    del_reves: p.extrusion[2] < 0.0,
                    ..seguida(
                        "LWPOLYLINE",
                        v.iter().map(|v| v.0),
                        &combas,
                        p.flags & 1 != 0,
                    )
                });
            }
            Entity::Polyline3d(p) => {
                let v = suyas(d, &p.vertices).filter_map(|v| match v {
                    Entity::Vertex3d(v) => Some([v.point[0], v.point[1]]),
                    _ => None,
                });
                sale.push(seguida("LWPOLYLINE", v, &[], p.closed_flags & 1 != 0));
            }
            Entity::Spline(s) => {
                let (p, cerrada) = match &s.form {
                    SplineForm::Control(c) => (
                        curva(
                            usize::try_from(s.degree).unwrap_or(0),
                            &c.knots,
                            &c.points,
                            c.weights.as_deref(),
                        ),
                        c.closed,
                    ),
                    SplineForm::Fit(f) => (f.points.iter().map(|p| [p[0], p[1]]).collect(), false),
                };
                sale.push(seguida("LWPOLYLINE", p.into_iter(), &[], cerrada));
            }
            Entity::Text(t) => sale.push(rotulo(t)),
            Entity::MText(t) => sale.push(Pieza {
                texto: t.contents.clone(),
                n40: t.text_height,
                n50: t.x_axis_dir[1].atan2(t.x_axis_dir[0]).to_degrees(),
                ..suelta("MTEXT", t.insertion)
            }),
            Entity::Insert(i) => {
                sale.push(puesto(i, i.insertion));
                for a in suyas(d, &i.attribs) {
                    if let Entity::Attrib(a) = a
                        && a.flags & 1 == 0
                    {
                        sale.push(rotulo(&a.text));
                    }
                }
            }
            Entity::MInsert(m) => {
                let (s, c) = m.insert.rotation.sin_cos();
                for fila in 0..m.rows.clamp(1, MAX_REJILLA) {
                    for col in 0..m.columns.clamp(1, MAX_REJILLA) {
                        let (dx, dy) = (
                            f64::from(col) * m.column_spacing,
                            f64::from(fila) * m.row_spacing,
                        );
                        let i = m.insert.insertion;
                        sale.push(puesto(
                            &m.insert,
                            [i[0] + dx * c - dy * s, i[1] + dx * s + dy * c, i[2]],
                        ));
                    }
                }
            }
            // Una cota lleva su dibujo en un bloque, ya en su sitio.
            Entity::Dimension(x) => sale.push(Pieza {
                nombre: clave(x.common.block),
                ..suelta("DIMENSION", [0.0; 3])
            }),
            _ => {}
        }
        *puntos += sale[antes..].iter().map(|p| p.x.len()).sum::<usize>();
    }
    sale
}

/// Una curva dicha por sus nudos y los puntos que tiran de ella.
fn curva(grado: usize, nudos: &[f64], puntos: &[[f64; 3]], pesos: Option<&[f64]>) -> Vec<[f64; 2]> {
    /// Tramos entre un nudo y el siguiente.
    const TRAMOS: usize = 8;
    let n = puntos.len();
    if !(1..=10).contains(&grado) || n <= grado || nudos.len() < n + grado + 1 {
        return puntos.iter().map(|p| [p[0], p[1]]).collect();
    }
    let peso = |i: usize| {
        pesos
            .and_then(|p| p.get(i))
            .copied()
            .filter(|p| *p > 0.0)
            .unwrap_or(1.0)
    };
    let en = |k: usize, t: f64| {
        let mut d: Vec<[f64; 3]> = (0..=grado)
            .map(|j| {
                let i = j + k - grado;
                let w = peso(i);
                [puntos[i][0] * w, puntos[i][1] * w, w]
            })
            .collect();
        for r in 1..=grado {
            for j in (r..=grado).rev() {
                let i = j + k - grado;
                let mide = nudos[i + grado + 1 - r] - nudos[i];
                let a = if mide > 0.0 {
                    (t - nudos[i]) / mide
                } else {
                    0.0
                };
                d[j] = [0, 1, 2].map(|c| d[j - 1][c] * (1.0 - a) + d[j][c] * a);
            }
        }
        let [x, y, w] = d[grado];
        [x / w, y / w]
    };
    let mut sale = Vec::new();
    for k in grado..n {
        let (de, a) = (nudos[k], nudos[k + 1]);
        if a > de {
            sale.extend((0..TRAMOS).map(|i| en(k, de + (a - de) * i as f64 / TRAMOS as f64)));
        }
    }
    let ultimo = nudos[n];
    if let Some(k) = (grado..n).rev().find(|k| nudos[*k + 1] > nudos[*k]) {
        sale.push(en(k, ultimo));
    }
    sale
}
