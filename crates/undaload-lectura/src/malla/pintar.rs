//! Pinta una malla desde donde se mire. Sin tarjeta gráfica: lo que viene de fuera no llega a sus controladores.

use super::{GRIS, Malla, V3, punto, uno};

/// Desde dónde se mira y a qué tamaño.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Mirada3d {
    /// Vuelta alrededor, en radianes.
    pub giro: f32,
    /// Hacia arriba o hacia abajo, en radianes.
    pub alza: f32,
    /// Cuánto se acerca: con uno cabe entera.
    pub cerca: f32,
    /// Lo que se ha corrido, en partes de lo que se ve.
    pub corre: [f32; 2],
    /// Píxeles de ancho.
    pub ancho: u32,
    /// Píxeles de alto.
    pub alto: u32,
    /// Solo sus aristas.
    pub alambre: bool,
    /// Con los bordes suaves. Cuesta cuatro veces más: es para cuando ya no se mueve.
    #[serde(default)]
    pub fina: bool,
}

impl Mirada3d {
    /// Lo que no es un número o se sale de lo razonable no se pinta.
    #[must_use]
    pub fn se_entiende(&self) -> bool {
        let bien = |n: f32, tope: f32| n.is_finite() && n.abs() <= tope;
        bien(self.giro, 1e6)
            && bien(self.alza, 1e6)
            && self.cerca.is_finite()
            && (0.01..=1000.0).contains(&self.cerca)
            && self.corre.iter().all(|n| bien(*n, 1000.0))
    }
}

/// Un vértice ya en la pantalla: dónde cae y lo cerca que está.
#[derive(Clone, Copy, Default)]
struct Puesto {
    x: f32,
    y: f32,
    z: f32,
}

/// Pinta en `puntos`: azul, verde, rojo y opacidad, por filas de `ancho`. Lo que no es la pieza queda transparente.
/// `seguir` dice si aún hace falta.
pub fn pintar(m: &Malla, v: &Mirada3d, puntos: &mut [u8], seguir: &dyn Fn() -> bool) -> bool {
    /// Con más puntos, la grande ocuparía demasiado, y tan pequeños ya no se nota.
    const MAX_FINA: usize = 9_000_000;
    let (ancho, alto) = (v.ancho as usize, v.alto as usize);
    // Una nube de puntos o unas aristas no tienen bordes que suavizar.
    if !v.fina || v.alambre || m.caras.is_empty() || ancho * alto > MAX_FINA {
        return trazar(m, v, puntos, seguir);
    }
    let doble = Mirada3d {
        ancho: v.ancho * 2,
        alto: v.alto * 2,
        ..*v
    };
    let mut grande = vec![0; ancho * alto * 16];
    if puntos.len() < ancho * alto * 4 || !trazar(m, &doble, &mut grande, seguir) {
        return false;
    }
    // Cada punto es la media de sus cuatro. Donde alguno no es de la pieza, se transparenta en su parte.
    let fila = ancho * 8;
    for (y, sale) in puntos.chunks_exact_mut(ancho * 4).take(alto).enumerate() {
        let (una, otra) = grande[y * 2 * fila..(y * 2 + 2) * fila].split_at(fila);
        for (x, p) in sale.iter_mut().enumerate() {
            let i = x / 4 * 8 + x % 4;
            let suma: u16 = [una[i], una[i + 4], otra[i], otra[i + 4]]
                .map(u16::from)
                .iter()
                .sum();
            *p = ((suma + 2) / 4) as u8;
        }
    }
    true
}

fn trazar(m: &Malla, v: &Mirada3d, puntos: &mut [u8], seguir: &dyn Fn() -> bool) -> bool {
    let (ancho, alto) = (v.ancho as usize, v.alto as usize);
    if ancho == 0 || alto == 0 || puntos.len() < ancho * alto * 4 {
        return false;
    }
    puntos.fill(0);
    let (sg, cg) = v.giro.sin_cos();
    let (sa, ca) = v.alza.sin_cos();
    // Los tres ejes de quien mira.
    let derecha: V3 = [cg, 0.0, -sg];
    let arriba: V3 = [-sg * sa, ca, -cg * sa];
    let hacia: V3 = [sg * ca, sa, cg * ca];
    let lado = ancho.min(alto) as f32;
    // Con perspectiva suave: se mira desde cuatro veces lo que mide.
    let lejos = 4.0;
    let escala = lado * 0.4 * v.cerca * lejos;
    let (cx, cy) = (
        ancho as f32 * (0.5 + v.corre[0]),
        alto as f32 * (0.5 + v.corre[1]),
    );
    let poner = |p: V3| {
        let p = [0, 1, 2].map(|i| (p[i] - m.centro[i]) / m.radio);
        let z = punto(p, hacia);
        let d = (lejos - z).max(0.05);
        Puesto {
            x: cx + punto(p, derecha) * escala / d,
            y: cy - punto(p, arriba) * escala / d,
            z: 1.0 / d,
        }
    };
    let manos = manos(m);
    let mut puestos = vec![Puesto::default(); m.puntos.len()];
    let cada = m.puntos.len().div_ceil(manos).max(1);
    std::thread::scope(|s| {
        for (salen, entran) in puestos.chunks_mut(cada).zip(m.puntos.chunks(cada)) {
            let poner = &poner;
            s.spawn(move || {
                for (sale, entra) in salen.iter_mut().zip(entran) {
                    *sale = poner(*entra);
                }
            });
        }
    });
    if !seguir() {
        return false;
    }
    let mut fondo = vec![0.0_f32; ancho * alto];
    if m.caras.is_empty() {
        // Con pocos puntos, gordos; con millones, de uno en uno.
        let grueso =
            (lado / (m.puntos.len() as f32).sqrt() * 0.35).clamp(1.0, lado / 90.0) as isize;
        for (i, p) in puestos.iter().enumerate() {
            let color = m.colores.get(i).copied().unwrap_or(GRIS);
            let luz = (0.45 + (p.z - 1.0 / (lejos + 1.0)) * 5.0).clamp(0.35, 1.0);
            for dy in 0..grueso {
                for dx in 0..grueso {
                    let (x, y) = (p.x as isize + dx, p.y as isize + dy);
                    if (0..ancho as isize).contains(&x) && (0..alto as isize).contains(&y) {
                        let n = y as usize * ancho + x as usize;
                        if p.z > fondo[n] {
                            fondo[n] = p.z;
                            manchar(puntos, n, color, luz);
                        }
                    }
                }
            }
        }
        return true;
    }
    // La luz va con quien mira, de arriba a la izquierda, y un relleno por el otro lado.
    let dirigir = |x: f32, y: f32, z: f32| {
        uno([0, 1, 2].map(|i| derecha[i] * x + arriba[i] * y + hacia[i] * z))
    };
    let (principal, relleno) = (dirigir(-0.45, 0.65, 0.75), dirigir(0.8, -0.1, 0.35));
    let medio = uno([0, 1, 2].map(|i| principal[i] + hacia[i]));
    let una_franja = |puntos: &mut [u8], fondo: &mut [f32], arriba: usize| {
        let franja = Franja {
            ancho,
            arriba,
            abajo: arriba + fondo.len() / ancho,
        };
        for (i, c) in m.caras.iter().enumerate() {
            let [a, b, d] = c.map(|n| puestos[n as usize]);
            if !franja.toca([a, b, d]) {
                continue;
            }
            // Muchas piezas traen caras vueltas del revés: se ven por los dos lados.
            let lado = if punto(m.normales[i], hacia) < 0.0 {
                -1.0
            } else {
                1.0
            };
            let luz = |n: V3| {
                let n = n.map(|e| e * lado);
                0.26 + 0.62 * punto(n, principal).max(0.0)
                    + 0.2 * punto(n, relleno).max(0.0)
                    + 0.16 * punto(n, medio).max(0.0).powi(24)
            };
            let luces = match m.esquinas.get(i) {
                Some(e) => e.map(luz),
                None => [luz(m.normales[i]); 3],
            };
            let color = m.colores.get(i).copied().unwrap_or(GRIS);
            if v.alambre {
                for (p, q) in [(a, b), (b, d), (d, a)] {
                    arista(puntos, fondo, &franja, p, q, color);
                }
            } else {
                triangulo(puntos, fondo, &franja, [a, b, d], color, luces);
            }
        }
    };
    // Cada mano pinta su franja y no toca la de otra: no hay nada que repartirse.
    let filas = alto.div_ceil(manos);
    std::thread::scope(|s| {
        let trozos = puntos[..ancho * alto * 4]
            .chunks_mut(filas * ancho * 4)
            .zip(fondo.chunks_mut(filas * ancho));
        for (n, (puntos, fondo)) in trozos.enumerate() {
            let una_franja = &una_franja;
            s.spawn(move || una_franja(puntos, fondo, n * filas));
        }
    });
    seguir()
}

/// Cuántos hilos: repartir una pieza pequeña cuesta más que pintarla.
fn manos(m: &Malla) -> usize {
    const MAX: usize = 6;
    if m.caras.len() + m.puntos.len() < 60_000 {
        return 1;
    }
    std::thread::available_parallelism().map_or(1, |n| n.get().clamp(1, MAX))
}

/// Las filas de la lámina que le tocan a uno.
struct Franja {
    ancho: usize,
    arriba: usize,
    abajo: usize,
}

impl Franja {
    fn toca(&self, p: [Puesto; 3]) -> bool {
        let (arriba, abajo) = (self.arriba as f32, self.abajo as f32);
        p.iter().any(|p| p.y >= arriba - 1.0) && p.iter().any(|p| p.y <= abajo + 1.0)
    }
}

fn manchar(puntos: &mut [u8], n: usize, color: [u8; 3], luz: f32) {
    let tono = |c: u8| (f32::from(c) * luz).min(255.0) as u8;
    puntos[n * 4..n * 4 + 4].copy_from_slice(&[
        tono(color[2]),
        tono(color[1]),
        tono(color[0]),
        255,
    ]);
}

fn triangulo(
    puntos: &mut [u8],
    fondo: &mut [f32],
    franja: &Franja,
    [a, b, c]: [Puesto; 3],
    color: [u8; 3],
    luces: [f32; 3],
) {
    let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    if !area.is_finite() || area == 0.0 {
        return;
    }
    let menor = |f: fn(&Puesto) -> f32| f(&a).min(f(&b)).min(f(&c)).floor().max(0.0) as usize;
    let mayor = |f: fn(&Puesto) -> f32, tope: usize| {
        (f(&a).max(f(&b)).max(f(&c)).ceil().max(0.0) as usize).min(tope)
    };
    let ancho = franja.ancho;
    let (x0, y0) = (menor(|p| p.x), menor(|p| p.y).max(franja.arriba));
    let (x1, y1) = (mayor(|p| p.x, ancho), mayor(|p| p.y, franja.abajo));
    if x0 >= x1 {
        return;
    }
    let inversa = 1.0 / area;
    // Cuánto cambia cada peso al ir un punto a la derecha.
    let (pa, pb) = ((b.y - c.y) * inversa, (c.y - a.y) * inversa);
    let baja = pa * a.z + pb * b.z - (pa + pb) * c.z;
    for y in y0..y1 {
        let (px, py) = (x0 as f32 + 0.5, y as f32 + 0.5);
        let mut u = ((b.x - px) * (c.y - py) - (b.y - py) * (c.x - px)) * inversa;
        let mut v = ((c.x - px) * (a.y - py) - (c.y - py) * (a.x - px)) * inversa;
        let mut z = u * a.z + v * b.z + (1.0 - u - v) * c.z;
        let fila = (y - franja.arriba) * ancho;
        let empieza = fila + x0;
        let lejos = &mut fondo[empieza..fila + x1];
        for (n, lejos) in (empieza..).zip(lejos) {
            if u >= 0.0 && v >= 0.0 && u + v <= 1.0 && z > *lejos {
                *lejos = z;
                let luz = u * luces[0] + v * luces[1] + (1.0 - u - v) * luces[2];
                manchar(puntos, n, color, luz);
            }
            u += pa;
            v += pb;
            z += baja;
        }
    }
}

fn arista(
    puntos: &mut [u8],
    fondo: &mut [f32],
    franja: &Franja,
    a: Puesto,
    b: Puesto,
    color: [u8; 3],
) {
    let pasos = (b.x - a.x).abs().max((b.y - a.y).abs()).ceil();
    // Una arista que se sale tanto de la vista no se sigue punto a punto.
    if !pasos.is_finite() || pasos > 20_000.0 {
        return;
    }
    for n in 0..=pasos as u32 {
        let t = n as f32 / pasos.max(1.0);
        let (x, y) = (a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
        let suya = y >= franja.arriba as f32 && y < franja.abajo as f32;
        if suya && x >= 0.0 && (x as usize) < franja.ancho {
            let i = (y as usize - franja.arriba) * franja.ancho + x as usize;
            let z = a.z + (b.z - a.z) * t;
            if z > fondo[i] {
                fondo[i] = z;
                manchar(puntos, i, color, (0.4 + (z - 0.2) * 5.0).clamp(0.3, 1.0));
            }
        }
    }
}
