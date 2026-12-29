//! VRML y X3D: los mundos en tres dimensiones de la web de los noventa, en texto o en XML. Se leen sus caras, sus
//! líneas, sus colores y dónde va cada cosa. De lo que se queda fuera se avisa.

use std::collections::HashMap;

use super::gltf::{IGUAL, M4, mover, por};
use super::{MAX_CARAS, Malla, V3, cruz, largo, menos, punto, uno};
use crate::html::{Pieza, Piezas, atributo};
use crate::{Falla, Res};

const MAX_HONDO: usize = 256;
/// Lo que se vuelve a leer de lo que se repite, en letras. Con una pieza que repite otra que repite otra, un archivo de
/// nada daría para años.
const MAX_REPETIDO: usize = 200_000_000;

/// Lo que hay en un sitio de la escena.
#[derive(Clone)]
struct Estado {
    donde: M4,
    color: Option<[u8; 3]>,
    /// El de su luz propia: es el de las líneas, que no tienen caras que iluminar.
    brillo: Option<[u8; 3]>,
}

const DE_FUERA: Estado = Estado {
    donde: IGUAL,
    color: None,
    brillo: None,
};

/// Lo que se dice de una pieza. Cada clase usa lo suyo.
#[derive(Default)]
struct Medidas {
    puntos: Vec<f32>,
    /// Qué puntos van juntos. Cada cara o cada línea acaba en un -1.
    orden: Vec<f32>,
    /// Cuántos puntos lleva cada línea, si van seguidos.
    cuantos: Vec<f32>,
    mide: Vec<f32>,
    /// Lo que mide de alto, o las alturas de un relieve.
    altos: Vec<f32>,
    /// Un relieve: puntos a lo ancho y a lo largo, y lo que hay de uno a otro.
    malla: [f32; 2],
    paso: [Option<f32>; 2],
    /// Una extrusión: su corte, por dónde va, y cómo crece y gira por el camino.
    corte: Vec<f32>,
    espina: Vec<f32>,
    crece: Vec<f32>,
    gira: Vec<f32>,
    /// Sin la tapa del principio, o sin la del final.
    abierta: [bool; 2],
}

/// ¿Es algo que se ve?
fn es_figura(clase: &str) -> bool {
    matches!(
        clase,
        "indexedfaceset"
            | "indexedtriangleset"
            | "triangleset"
            | "indexedlineset"
            | "lineset"
            | "pointset"
            | "elevationgrid"
            | "extrusion"
            | "box"
            | "cube"
            | "sphere"
            | "cone"
            | "cylinder"
    )
}

/// ¿Es algo que se vería, y aquí no?
fn se_queda_fuera(clase: &str) -> bool {
    matches!(clase, "text" | "asciitext" | "inline" | "wwwinline")
}

fn numeros(t: &str) -> Vec<f32> {
    t.split(|c: char| c.is_whitespace() || c == ',')
        .filter(|n| !n.is_empty())
        .map_while(|n| n.parse().ok())
        .collect()
}

fn terna(n: &[f32]) -> Option<V3> {
    n.get(..3).map(|n| [n[0], n[1], n[2]])
}

/// Llevar, girar alrededor de un eje y crecer, las dos cosas desde `centro`.
fn sitio(lleva: &[f32], gira: &[f32], crece: &[f32], centro: &[f32]) -> M4 {
    let mut m = IGUAL;
    let centro = terna(centro).unwrap_or_default();
    let lleva = terna(lleva).unwrap_or_default();
    m[12..15].copy_from_slice(&[0, 1, 2].map(|i| lleva[i] + centro[i]));
    if let [x, y, z, a] = gira[..] {
        let l = (x * x + y * y + z * z).sqrt();
        if l > 0.0 {
            let ([x, y, z], (s, c)) = ([x / l, y / l, z / l], a.sin_cos());
            let k = 1.0 - c;
            let g = [
                c + x * x * k,
                y * x * k + z * s,
                z * x * k - y * s,
                0.0,
                x * y * k - z * s,
                c + y * y * k,
                z * y * k + x * s,
                0.0,
                x * z * k + y * s,
                y * z * k - x * s,
                c + z * z * k,
                0.0,
                0.0,
                0.0,
                0.0,
                1.0,
            ];
            m = por(&m, &g);
        }
    }
    if let Some([x, y, z]) = terna(crece) {
        let mut e = IGUAL;
        (e[0], e[5], e[10]) = (x, y, z);
        m = por(&m, &e);
    }
    let mut vuelta = IGUAL;
    vuelta[12..15].copy_from_slice(&centro.map(|n| -n));
    por(&m, &vuelta)
}

fn tono(c: V3) -> [u8; 3] {
    c.map(|n| (n.clamp(0.0, 1.0) * 255.0) as u8)
}

/// Lo que va saliendo de una escena.
struct Escena {
    m: Malla,
    lineas: Vec<([V3; 2], Option<[u8; 3]>)>,
    /// Puntos que no son de ninguna cara.
    sueltos: Vec<V3>,
    falta: bool,
    repetido: usize,
}

impl Escena {
    fn nueva(formato: &'static str) -> Self {
        Self {
            m: Malla::nueva(formato),
            lineas: Vec::new(),
            sueltos: Vec::new(),
            falta: false,
            repetido: 0,
        }
    }

    /// Apunta lo que se va a volver a leer.
    fn repite(&mut self, letras: usize) -> Res<()> {
        self.repetido = self.repetido.saturating_add(letras);
        if self.repetido > MAX_REPETIDO {
            return Err(Falla::Demasiado);
        }
        Ok(())
    }

    /// Pone una figura, con su clase en minúsculas.
    fn poner(&mut self, clase: &str, x: &Medidas, e: &Estado) -> Res<()> {
        let e = &Estado {
            color: e.color.or(e.brillo.filter(|b| *b != [0; 3])),
            ..e.clone()
        };
        match clase {
            "indexedfaceset" => caras(&mut self.m, &x.puntos, &x.orden, e),
            "indexedtriangleset" => caras(&mut self.m, &x.puntos, &de_tres_en_tres(&x.orden), e),
            "triangleset" => {
                let seguidos: Vec<f32> = (0..x.puntos.len() / 3).map(|i| i as f32).collect();
                caras(&mut self.m, &x.puntos, &de_tres_en_tres(&seguidos), e)
            }
            "indexedlineset" | "lineset" => self.lineas(x, e),
            "pointset" => {
                let suyos = x.puntos.as_chunks::<3>().0;
                if self.sueltos.len() + suyos.len() > MAX_CARAS {
                    return Err(Falla::Demasiado);
                }
                self.sueltos
                    .extend(suyos.iter().map(|p| mover(&e.donde, *p)));
                Ok(())
            }
            "elevationgrid" => relieve(&mut self.m, x, e),
            "extrusion" => extrusion(&mut self.m, x, e),
            _ => {
                let alto = x.altos.first().copied().unwrap_or(2.0);
                figura(&mut self.m, clase, &x.mide, alto, e)
            }
        }
    }

    fn lineas(&mut self, x: &Medidas, e: &Estado) -> Res<()> {
        let color = e.brillo.filter(|b| *b != [0; 3]).or(e.color);
        let puntos = x.puntos.as_chunks::<3>().0;
        let mut desde = 0_usize;
        let mut seguidos = Vec::new();
        for n in &x.cuantos {
            let hasta = desde.saturating_add(*n as usize).min(puntos.len());
            seguidos.extend((desde..hasta).map(|i| i as f32).chain([-1.0]));
            desde = hasta;
        }
        let orden = if x.orden.is_empty() {
            &seguidos
        } else {
            &x.orden
        };
        for par in orden.windows(2) {
            let en = |i: f32| (i >= 0.0).then(|| puntos.get(i as usize)).flatten();
            let (Some(a), Some(b)) = (en(par[0]), en(par[1])) else {
                continue;
            };
            // Cada una acaba siendo seis caras.
            if self.lineas.len() >= MAX_CARAS / 6 {
                return Err(Falla::Demasiado);
            }
            self.lineas
                .push(([mover(&e.donde, *a), mover(&e.donde, *b)], color));
        }
        Ok(())
    }

    /// Una línea no tiene grueso, y no se vería: se hace un hilo de tres lados, fino para lo que mide la escena.
    fn hilar(&mut self) -> Res<()> {
        let lineas = std::mem::take(&mut self.lineas);
        let mut caja = [[f32::MAX; 3], [f32::MIN; 3]];
        let extremos = lineas.iter().flat_map(|(l, _)| l);
        for p in self.m.puntos.iter().chain(extremos) {
            if p.iter().all(|n| n.is_finite()) {
                caja[0] = [0, 1, 2].map(|i| caja[0][i].min(p[i]));
                caja[1] = [0, 1, 2].map(|i| caja[1][i].max(p[i]));
            }
        }
        let grueso = largo(menos(caja[1], caja[0])) * 0.0015;
        for ([a, b], color) in lineas {
            let va = uno(menos(b, a));
            if largo(va) < 0.5 {
                continue;
            }
            let otro = if va[0].abs() < 0.6 {
                [1.0, 0.0, 0.0]
            } else {
                [0.0, 1.0, 0.0]
            };
            let u = uno(cruz(va, otro));
            let v = cruz(va, u);
            let base = self.m.puntos.len() as u32;
            for p in [a, b] {
                for i in 0..3 {
                    let (s, c) = (std::f32::consts::TAU * i as f32 / 3.0).sin_cos();
                    let p = [0, 1, 2].map(|k| p[k] + (u[k] * c + v[k] * s) * grueso);
                    self.m.punto(p)?;
                }
            }
            for i in 0..3 {
                let j = (i + 1) % 3;
                let lados = [i, j, j + 3, i + 3].map(|n| base + n);
                self.m.poligono(&lados, color)?;
            }
        }
        Ok(())
    }

    fn acabar(mut self) -> Res<Malla> {
        self.hilar()?;
        if self.m.caras.is_empty() {
            self.m.puntos = std::mem::take(&mut self.sueltos);
        }
        if self.falta {
            self.m
                .reparos
                .push(t!("trae textos o piezas de otros archivos, que no se ven").to_owned());
        }
        self.m.acabar(false)
    }
}

fn de_tres_en_tres(orden: &[f32]) -> Vec<f32> {
    orden
        .chunks(3)
        .flat_map(|t| t.iter().copied().chain([-1.0]))
        .collect()
}

fn caras(m: &mut Malla, puntos: &[f32], orden: &[f32], e: &Estado) -> Res<()> {
    let base = m.puntos.len() as u32;
    for p in puntos.as_chunks::<3>().0 {
        m.punto(mover(&e.donde, *p))?;
    }
    let mut lados = Vec::new();
    for i in orden.iter().chain(&[-1.0]) {
        if *i >= 0.0 {
            lados.push(base.saturating_add(*i as u32));
            continue;
        }
        if lados.len() >= 3 {
            m.poligono(&lados, e.color)?;
        }
        lados.clear();
    }
    Ok(())
}

/// Las caras que hay entre cada fila de puntos y la siguiente.
fn tela(m: &mut Malla, base: u32, ancho: usize, filas: usize, e: &Estado) -> Res<()> {
    let ancho = ancho as u32;
    for f in 1..filas as u32 {
        for c in 1..ancho {
            let d = base + f * ancho + c;
            m.poligono(&[d - ancho - 1, d - 1, d, d - ancho], e.color)?;
        }
    }
    Ok(())
}

/// Un relieve: una cuadrícula con la altura de cada punto.
fn relieve(m: &mut Malla, x: &Medidas, e: &Estado) -> Res<()> {
    let [ancho, filas] = x.malla.map(|n| n as usize);
    let hay = ancho.checked_mul(filas).and_then(|n| x.altos.get(..n));
    let Some(altos) = hay.filter(|_| ancho > 1 && filas > 1) else {
        return Ok(());
    };
    let base = m.puntos.len() as u32;
    let paso = x.paso.map(|p| p.unwrap_or(1.0));
    for (i, alto) in altos.iter().enumerate() {
        let p = [
            (i % ancho) as f32 * paso[0],
            *alto,
            (i / ancho) as f32 * paso[1],
        ];
        m.punto(mover(&e.donde, p))?;
    }
    tela(m, base, ancho, filas, e)
}

/// Un corte que se lleva por un camino, y crece y gira según va.
fn extrusion(m: &mut Malla, x: &Medidas, e: &Estado) -> Res<()> {
    let mut corte = x.corte.as_chunks::<2>().0;
    if corte.len() < 2 {
        corte = &[
            [1.0, 1.0],
            [1.0, -1.0],
            [-1.0, -1.0],
            [-1.0, 1.0],
            [1.0, 1.0],
        ];
    }
    let mut espina = x.espina.as_chunks::<3>().0;
    if espina.len() < 2 {
        espina = &[[0.0; 3], [0.0, 1.0, 0.0]];
    }
    let n = espina.len();
    let cerrada = n > 2 && espina[0] == espina[n - 1];
    // Hacia dónde va al llegar a cada punto y al salir de él.
    let llega = |i: usize| match i {
        0 if cerrada => uno(menos(espina[0], espina[n - 2])),
        0 => [0.0; 3],
        _ => uno(menos(espina[i], espina[i - 1])),
    };
    let sale = |i: usize| match i + 1 {
        s if s < n => uno(menos(espina[s], espina[i])),
        _ if cerrada => uno(menos(espina[1], espina[0])),
        _ => [0.0; 3],
    };
    // En cada curva, perpendicular a ella. Por lo recto sigue como venía.
    let dobla = |i: usize| {
        let z = cruz(llega(i), sale(i));
        (largo(z) > 1e-3).then(|| uno(z))
    };
    let mut y = (0..n).map(sale).find(|d| largo(*d) > 0.5);
    let mut z = (0..n).find_map(dobla).unwrap_or_else(|| {
        // Todo recto: lo que haya que inclinarse para ir hacia allí, y nada más.
        let [dx, dy, dz] = y.unwrap_or([0.0, 1.0, 0.0]);
        let k = 1.0 + dy;
        if k < 1e-6 {
            [0.0, 0.0, 1.0]
        } else {
            [-dx * dz / k, -dz, dy + dx * dx / k]
        }
    });
    let de = |todos: &[f32], cada: usize, i: usize| -> Vec<f32> {
        let mut cual = todos.chunks_exact(cada);
        let ultimo = cual.len().saturating_sub(1);
        cual.nth(i.min(ultimo)).unwrap_or_default().to_vec()
    };
    let base = m.puntos.len() as u32;
    for (i, centro) in espina.iter().enumerate() {
        let (a, b) = (llega(i), sale(i));
        let hacia = uno([0, 1, 2].map(|k| a[k] + b[k]));
        if largo(hacia) > 0.5 {
            y = Some(hacia);
        }
        if let Some(suya) = dobla(i) {
            // Sin darse la vuelta de una curva a la siguiente.
            z = if punto(suya, z) < 0.0 {
                suya.map(|n| -n)
            } else {
                suya
            };
        }
        let y = y.unwrap_or([0.0, 1.0, 0.0]);
        let lado = cruz(y, z);
        let gira = sitio(&[], &de(&x.gira, 4, i), &[], &[]);
        let crece = de(&x.crece, 2, i);
        let (cx, cz) = match crece[..] {
            [x, z] => (x, z),
            _ => (1.0, 1.0),
        };
        for c in corte {
            let p = mover(&gira, [c[0] * cx, 0.0, c[1] * cz]);
            let p = [0, 1, 2].map(|k| centro[k] + lado[k] * p[0] + y[k] * p[1] + z[k] * p[2]);
            m.punto(mover(&e.donde, p))?;
        }
    }
    tela(m, base, corte.len(), n, e)?;
    if cerrada {
        return Ok(());
    }
    let repite = corte.len() > 2 && corte[0] == corte[corte.len() - 1];
    let vuelta = (corte.len() - usize::from(repite)) as u32;
    for (abierta, fila) in x.abierta.into_iter().zip([0, n - 1]) {
        let desde = base + (fila * corte.len()) as u32;
        if !abierta && vuelta > 2 {
            let tapa: Vec<u32> = (desde..desde + vuelta).collect();
            m.poligono(&tapa, e.color)?;
        }
    }
    Ok(())
}

/// Las figuras que no traen puntos: se dicen por su medida.
fn figura(m: &mut Malla, cual: &str, mide: &[f32], alto: f32, e: &Estado) -> Res<()> {
    const VUELTA: usize = 24;
    let base = m.puntos.len() as u32;
    let mut punto = |p: V3| m.punto(mover(&e.donde, p));
    let radio = mide.first().copied().unwrap_or(1.0);
    let mut caras: Vec<Vec<u32>> = Vec::new();
    match cual {
        "box" | "cube" => {
            let [x, y, z] = terna(mide).unwrap_or([2.0; 3]).map(|n| n / 2.0);
            for i in 0..8 {
                let s = |bit: u8, n: f32| if i >> bit & 1 == 0 { -n } else { n };
                punto([s(0, x), s(1, y), s(2, z)])?;
            }
            caras = [
                [0, 2, 3, 1],
                [4, 5, 7, 6],
                [0, 1, 5, 4],
                [2, 6, 7, 3],
                [0, 4, 6, 2],
                [1, 3, 7, 5],
            ]
            .map(|c| c.to_vec())
            .to_vec();
        }
        _ => {
            // De arriba abajo, en anillos: una esfera, un cono o un cilindro.
            let anillos: Vec<(f32, f32)> = match cual {
                "sphere" => (0..=12)
                    .map(|i| {
                        let (s, c) = (std::f32::consts::PI * i as f32 / 12.0).sin_cos();
                        (radio * s, radio * c)
                    })
                    .collect(),
                "cone" => vec![(0.0, alto / 2.0), (radio, -alto / 2.0), (0.0, -alto / 2.0)],
                _ => {
                    let h = alto / 2.0;
                    vec![(0.0, h), (radio, h), (radio, -h), (0.0, -h)]
                }
            };
            for (r, y) in &anillos {
                for v in 0..VUELTA {
                    let (s, c) = (std::f32::consts::TAU * v as f32 / VUELTA as f32).sin_cos();
                    punto([r * s, *y, r * c])?;
                }
            }
            let n = VUELTA as u32;
            for a in 0..anillos.len() as u32 - 1 {
                for v in 0..n {
                    let w = (v + 1) % n;
                    caras.push(vec![a * n + v, (a + 1) * n + v, (a + 1) * n + w, a * n + w]);
                }
            }
        }
    }
    for c in caras {
        let c: Vec<u32> = c.into_iter().map(|v| base + v).collect();
        m.poligono(&c, e.color)?;
    }
    Ok(())
}

/// Lo que se usa más de una vez: por dónde se va, dónde acaba lo que se está repitiendo y a dónde se vuelve.
struct Repaso {
    va: usize,
    fin: usize,
    vuelve: Vec<(usize, usize)>,
}

impl Repaso {
    fn nuevo(cuantos: usize) -> Self {
        Self {
            va: 0,
            fin: cuantos,
            vuelve: Vec::new(),
        }
    }

    /// El siguiente. Nada si se ha acabado.
    fn sigue(&mut self) -> Option<usize> {
        while self.va >= self.fin {
            (self.va, self.fin) = self.vuelve.pop()?;
        }
        self.va += 1;
        Some(self.va - 1)
    }

    /// Repite lo que va de un sitio a otro, y sigue por donde iba.
    fn repetir(&mut self, (desde, hasta): (usize, usize)) -> Res<()> {
        if self.vuelve.len() >= MAX_HONDO {
            return Err(Falla::Danado);
        }
        self.vuelve.push((self.va, self.fin));
        (self.va, self.fin) = (desde, hasta);
        Ok(())
    }
}

pub(super) fn x3d(texto: &str) -> Res<Malla> {
    let mut o = Escena::nueva("Escena X3D");
    let piezas: Vec<Pieza<'_>> = Piezas::de(texto)
        .filter(|p| matches!(p, Pieza::Abre { .. } | Pieza::Cierra(_)))
        .collect();
    // Lo que tiene nombre, de dónde a dónde va.
    let mut con_nombre = HashMap::new();
    let mut abiertas = Vec::new();
    for (i, p) in piezas.iter().enumerate() {
        match p {
            Pieza::Abre {
                nombre,
                atributos,
                sola,
            } => {
                let suyo = atributo(atributos, "DEF");
                if !sola {
                    abiertas.push((i, nombre, suyo));
                } else if let Some(suyo) = suyo {
                    con_nombre.insert(suyo, (i, i + 1));
                }
            }
            Pieza::Cierra(nombre) => {
                if let Some((desde, _, suyo)) = abiertas.pop_if(|a| a.1 == nombre)
                    && let Some(suyo) = suyo
                {
                    con_nombre.insert(suyo, (desde, i + 1));
                }
            }
            _ => {}
        }
    }
    let mut pila = vec![DE_FUERA];
    let mut figura: Option<Medidas> = None;
    let mut por_donde = Repaso::nuevo(piezas.len());
    while let Some(i) = por_donde.sigue() {
        match &piezas[i] {
            Pieza::Abre {
                nombre,
                atributos,
                sola,
            } => {
                if !por_donde.vuelve.is_empty() {
                    o.repite(64 + atributos.len())?;
                }
                let cierra =
                    |i: usize| matches!(piezas.get(i), Some(Pieza::Cierra(n)) if n == nombre);
                if let Some(otra) = atributo(atributos, "USE")
                    && (*sola || cierra(i + 1))
                {
                    if !sola {
                        por_donde.va += 1;
                    }
                    if let Some(suyo) = con_nombre.get(&otra) {
                        por_donde.repetir(*suyo)?;
                    }
                    continue;
                }
                if pila.len() > MAX_HONDO {
                    return Err(Falla::Danado);
                }
                let de = |cual: &str| numeros(&atributo(atributos, cual).unwrap_or_default());
                let uno = |cual: &str| de(cual).first().copied();
                let no = |cual: &str| {
                    atributo(atributos, cual).is_some_and(|v| v.eq_ignore_ascii_case("false"))
                };
                let actual = pila.last().cloned().ok_or(Falla::Danado)?;
                match &**nombre {
                    "transform" if !sola => {
                        let suyo = sitio(
                            &de("translation"),
                            &de("rotation"),
                            &de("scale"),
                            &de("center"),
                        );
                        pila.push(Estado {
                            donde: por(&actual.donde, &suyo),
                            ..actual
                        });
                    }
                    "shape" if !sola => pila.push(Estado {
                        donde: actual.donde,
                        ..DE_FUERA
                    }),
                    "material" => {
                        if let Some(e) = pila.last_mut() {
                            e.color = terna(&de("diffuseColor")).map(tono).or(e.color);
                            e.brillo = terna(&de("emissiveColor")).map(tono).or(e.brillo);
                        }
                    }
                    "coordinate" => {
                        if let Some(f) = &mut figura {
                            f.puntos = de("point");
                        }
                    }
                    clase if es_figura(clase) => {
                        let o_bien = |a: Vec<f32>, b: &str| if a.is_empty() { de(b) } else { a };
                        let suya = Medidas {
                            puntos: Vec::new(),
                            orden: o_bien(de("coordIndex"), "index"),
                            cuantos: de("vertexCount"),
                            mide: o_bien(o_bien(de("size"), "radius"), "bottomRadius"),
                            altos: de("height"),
                            malla: ["xDimension", "zDimension"].map(|n| uno(n).unwrap_or(0.0)),
                            paso: ["xSpacing", "zSpacing"].map(uno),
                            corte: de("crossSection"),
                            espina: de("spine"),
                            crece: de("scale"),
                            gira: de("orientation"),
                            abierta: ["beginCap", "endCap"].map(no),
                        };
                        if *sola {
                            o.poner(clase, &suya, &actual)?;
                        } else {
                            figura = Some(suya);
                        }
                    }
                    clase => o.falta |= se_queda_fuera(clase),
                }
            }
            Pieza::Cierra(nombre) => match &**nombre {
                "transform" | "shape" if pila.len() > 1 => {
                    pila.pop();
                }
                clase if es_figura(clase) => {
                    if let (Some(f), Some(e)) = (figura.take(), pila.last()) {
                        o.poner(clase, &f, e)?;
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
    o.acabar()
}

/// Palabras y corchetes, sin las notas ni lo que va entre comillas.
fn palabras(texto: &str) -> Vec<&str> {
    let mut sale = Vec::new();
    let mut desde = None;
    let (mut nota, mut comillas, mut escapa) = (false, false, false);
    for (i, c) in texto.char_indices() {
        if nota {
            nota = c != '\n' && c != '\r';
            continue;
        }
        if comillas {
            comillas = c != '"' || escapa;
            escapa = c == '\\' && !escapa;
            continue;
        }
        let suelta = matches!(c, '{' | '}' | '[' | ']');
        let separa = suelta || matches!(c, ',' | '#' | '"') || c.is_whitespace();
        if !separa {
            desde = desde.or(Some(i));
            continue;
        }
        if let Some(d) = desde.take() {
            sale.push(&texto[d..i]);
        }
        if suelta {
            sale.push(&texto[i..=i]);
        }
        (nota, comillas) = (c == '#', c == '"');
    }
    sale.extend(desde.map(|d| &texto[d..]));
    sale
}

/// Un nudo de VRML a medio leer.
struct Nudo<'a> {
    /// En minúsculas.
    clase: String,
    e: Estado,
    lleva: Vec<f32>,
    centro: Vec<f32>,
    x: Medidas,
    /// Ya se sabe dónde va lo que lleva dentro.
    visto: bool,
    /// Cómo se llama, y dónde empieza.
    nombre: Option<(&'a str, usize)>,
}

impl<'a> Nudo<'a> {
    fn nuevo(clase: String, e: Estado, nombre: Option<(&'a str, usize)>) -> Self {
        Self {
            clase,
            e,
            lleva: Vec::new(),
            centro: Vec::new(),
            x: Medidas::default(),
            visto: false,
            nombre,
        }
    }

    /// ¿Lo que se diga aquí dentro es de este, y no de uno de más arriba?
    fn es_de_este(&self) -> bool {
        matches!(self.clase.as_str(), "shape" | "separator")
    }
}

pub(super) fn vrml(texto: &str) -> Res<Malla> {
    let mut o = Escena::nueva(t!("Escena VRML"));
    let palabras = palabras(texto);
    // Los números que siguen, vayan entre corchetes o no.
    let lista = |va: &mut usize| {
        if palabras.get(*va) == Some(&"[") {
            *va += 1;
        }
        let n: Vec<f32> = palabras[(*va).min(palabras.len())..]
            .iter()
            .map_while(|p| p.parse().ok())
            .collect();
        *va += n.len();
        if palabras.get(*va) == Some(&"]") {
            *va += 1;
        }
        n
    };
    let mut con_nombre: HashMap<&str, (usize, usize)> = HashMap::new();
    let mut pila = vec![Nudo::nuevo(String::new(), DE_FUERA, None)];
    let mut por_donde = Repaso::nuevo(palabras.len());
    while let Some(i) = por_donde.sigue() {
        let va = &mut por_donde.va;
        let Some(n) = pila.last_mut() else { break };
        match palabras[i] {
            "translation" => n.lleva = lista(va),
            "rotation" | "orientation" => n.x.gira = lista(va),
            "scale" | "scaleFactor" => n.x.crece = lista(va),
            "center" => n.centro = lista(va),
            "size" | "radius" | "bottomRadius" => n.x.mide = lista(va),
            "height" => n.x.altos = lista(va),
            "xDimension" => n.x.malla[0] = lista(va).first().copied().unwrap_or(0.0),
            "zDimension" => n.x.malla[1] = lista(va).first().copied().unwrap_or(0.0),
            "xSpacing" => n.x.paso[0] = lista(va).first().copied(),
            "zSpacing" => n.x.paso[1] = lista(va).first().copied(),
            "crossSection" => n.x.corte = lista(va),
            "spine" => n.x.espina = lista(va),
            "beginCap" => n.x.abierta[0] = palabras.get(*va) == Some(&"FALSE"),
            "endCap" => n.x.abierta[1] = palabras.get(*va) == Some(&"FALSE"),
            cual @ ("diffuseColor" | "emissiveColor") => {
                let c = terna(&lista(va)).map(tono);
                // El color va en un nudo dentro de otro: es del que los tiene a los dos.
                for n in pila.iter_mut().rev() {
                    if cual == "diffuseColor" {
                        n.e.color = c;
                    } else {
                        n.e.brillo = c;
                    }
                    if n.es_de_este() {
                        break;
                    }
                }
            }
            "point" => {
                let suyos = lista(va);
                for n in pila.iter_mut().rev() {
                    if es_figura(&n.clase) || matches!(n.clase.as_str(), "separator" | "") {
                        n.x.puntos = suyos;
                        break;
                    }
                }
            }
            "coordIndex" => n.x.orden = lista(va),
            "USE" => {
                let suyo = palabras.get(*va).and_then(|n| con_nombre.get(n));
                *va += 1;
                if let Some(suyo) = suyo {
                    o.repite(64 + (suyo.1 - suyo.0) * 8)?;
                    por_donde.repetir(*suyo)?;
                }
            }
            "{" => {
                if pila.len() > MAX_HONDO {
                    return Err(Falla::Danado);
                }
                // Antes de entrar se sabe ya dónde está lo de dentro.
                let Some(padre) = pila.last_mut() else { break };
                if padre.clase == "transform" && !padre.visto {
                    padre.visto = true;
                    let suyo = sitio(&padre.lleva, &padre.x.gira, &padre.x.crece, &padre.centro);
                    padre.e.donde = por(&padre.e.donde, &suyo);
                }
                let mut e = padre.e.clone();
                let antes = |n: usize| i.checked_sub(n).map(|i| palabras[i]);
                let clase = antes(1).unwrap_or_default().to_ascii_lowercase();
                if clase == "shape" {
                    (e.color, e.brillo) = (None, None);
                }
                o.falta |= se_queda_fuera(&clase);
                let nombre = antes(2).filter(|_| antes(3) == Some("DEF"));
                pila.push(Nudo::nuevo(clase, e, nombre.map(|n| (n, i - 1))));
            }
            "}" => {
                let Some(mut n) = pila.pop() else {
                    break;
                };
                if pila.is_empty() {
                    // Cierra uno que no se abrió.
                    pila.push(n);
                    continue;
                }
                if let Some((nombre, desde)) = n.nombre {
                    con_nombre.insert(nombre, (desde, i + 1));
                }
                if !es_figura(&n.clase) {
                    continue;
                }
                // El color y los puntos pueden haber llegado al padre después de abrirse este.
                if let Some(padre) = pila.iter().rev().find(|p| p.es_de_este()) {
                    n.e.color = n.e.color.or(padre.e.color);
                    n.e.brillo = n.e.brillo.or(padre.e.brillo);
                    if n.x.puntos.is_empty() {
                        n.x.puntos.clone_from(&padre.x.puntos);
                    }
                }
                o.poner(&n.clase, &n.x, &n.e)?;
            }
            _ => {}
        }
    }
    o.acabar()
}
