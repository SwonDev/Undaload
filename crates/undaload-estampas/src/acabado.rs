//! El acabado de `vista/portadas.wgsl`, hecho en el procesador: para la página del móvil, para las láminas de
//! prueba y para medir cuánto se parecen dos miniaturas sin abrir una ventana. Si cambia el sombreador, cambia
//! esto.

use std::f32::consts::TAU;
use std::sync::Arc;

use crate::Mapa;

/// Ancho por alto del lienzo de quien sale.
const FORMA: f32 = 100.0 / 62.0;

/// Cómo se ve una miniatura.
#[derive(Clone, Copy, Debug)]
pub struct Aspecto {
    /// En puntos de pantalla.
    pub medidas: [f32; 2],
    pub oscuro: bool,
    pub con_titulo: bool,
    /// Las cuatro tintas de la marea y el fondo, en sRGB.
    pub tintas: [[f32; 3]; 4],
    pub fondo: [f32; 3],
    /// De qué tinta a qué tinta va.
    pub camino: [f32; 2],
}

fn paso(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mezcla(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn bayer8(x: u32, y: u32) -> f32 {
    let a = x ^ y;
    let v = ((a & 1) << 5)
        | ((y & 1) << 4)
        | (((a >> 1) & 1) << 3)
        | (((y >> 1) & 1) << 2)
        | (((a >> 2) & 1) << 1)
        | ((y >> 2) & 1);
    (v as f32 + 0.5) / 64.0
}

/// Lado de la celda en puntos, como en `portadas.rs`.
#[must_use]
pub fn lado(alto: f32) -> f32 {
    ((alto / 20.0).round() / 2.0).clamp(1.5, 4.0)
}

struct Punto {
    vivo: f32,
    fuerza: f32,
    espuma: f32,
    densidad: f32,
}

/// Por dónde va quien sale: dónde empieza y acaba en cada fila del mapa, de 0 a 1.
#[derive(Clone, Debug, PartialEq)]
pub struct Figura {
    filas: Arc<[Option<[f32; 2]>]>,
    ocupa: f32,
}

impl Figura {
    #[must_use]
    pub fn de(mapa: &Mapa) -> Self {
        /// Menos que esto no se ve.
        const SE_VE: u8 = 40;
        let ancho = mapa.ancho as usize;
        let filas = mapa.sujeto.chunks_exact(ancho.max(1)).map(|fila| {
            let de = fila.iter().position(|v| *v > SE_VE)?;
            let a = fila.iter().rposition(|v| *v > SE_VE)?;
            Some([de, a + 1].map(|x| x as f32 / ancho as f32))
        });
        Self {
            filas: filas.collect(),
            ocupa: mapa.ocupa,
        }
    }

    /// Cuántas celdas hay que correr el dibujo para que algo redondo, puesto en medio y con ese `radio`, no tape a quien
    /// sale: las menos que lo dejan libre con dos de aire, hacia el lado que menos haya que mover. Cero si no lo tapa, o
    /// si corrido no cabe entero.
    #[must_use]
    pub fn corrida(&self, semilla: u64, medidas: [f32; 2], radio: f32) -> f32 {
        const AIRE: f32 = 2.0;
        let suyas = self.a_la_vista(semilla, medidas);
        if !tapada(&suyas, medidas, radio) {
            return 0.0;
        }
        let ([ancho, _], celda) = (medidas, lado(medidas[1]));
        let (medio, libre) = (ancho * 0.5, radio + AIRE * celda);
        let filas = || {
            suyas
                .iter()
                .filter_map(|(y, x)| Some((a_esa_altura(libre, medidas, *y)?, x)))
        };
        let a_la_derecha = filas()
            .map(|(r, [de, _])| medio + r - de)
            .fold(0.0, f32::max);
        let a_la_izquierda = filas().map(|(r, [_, a])| a - medio + r).fold(0.0, f32::max);
        let de = suyas
            .iter()
            .map(|(_, [de, _])| *de)
            .fold(f32::MAX, f32::min);
        let a = suyas.iter().map(|(_, [_, a])| *a).fold(f32::MIN, f32::max);
        // En celdas enteras: los puntos son los mismos, en otro sitio.
        let celdas = |cuanto: f32| (cuanto / celda).ceil();
        [celdas(a_la_derecha), -celdas(a_la_izquierda)]
            .into_iter()
            .filter(|n| de + n * celda >= celda && a + n * celda <= ancho - celda)
            .min_by(|a, b| a.abs().total_cmp(&b.abs()))
            .unwrap_or(0.0)
    }

    /// Lo que se ve de quien sale en una portada: a qué altura y de dónde a dónde, en puntos de pantalla.
    fn a_la_vista(&self, semilla: u64, medidas: [f32; 2]) -> Vec<(f32, [f32; 2])> {
        let alto = medidas[1];
        let e = Encaje::de(self.ocupa, semilla, medidas, false);
        // Debajo de la primera ola no se ve.
        let agua = (e.suelo - 0.05) * alto;
        self.filas
            .iter()
            .enumerate()
            .filter_map(|(i, fila)| {
                let y = (i as f32 + 0.5) / self.filas.len() as f32;
                let y = (e.suelo + (y - 1.0) * e.grande) * alto;
                let x = fila.as_ref()?;
                let x = x.map(|x| (e.donde + (x - 0.5) * e.grande * FORMA) * alto);
                (y > 0.0 && y < agua).then_some((y, x))
            })
            .collect()
    }
}

/// Lo que mide a cada lado, a esa altura, algo redondo puesto en medio.
fn a_esa_altura(radio: f32, [_, alto]: [f32; 2], y: f32) -> Option<f32> {
    let lejos = y - alto * 0.5;
    (lejos.abs() < radio).then(|| (radio * radio - lejos * lejos).sqrt())
}

/// ¿Tapa a quien sale algo redondo puesto en medio?
fn tapada(suyas: &[(f32, [f32; 2])], medidas: [f32; 2], radio: f32) -> bool {
    let medio = medidas[0] * 0.5;
    suyas.iter().any(|(y, [de, a])| {
        a_esa_altura(radio, medidas, *y).is_some_and(|r| *de < medio + r && *a > medio - r)
    })
}

/// Dónde cae el mapa en una portada, en altos de portada.
struct Encaje {
    ancho: f32,
    suelo: f32,
    grande: f32,
    donde: f32,
    celda: f32,
    z: f32,
}

fn suerte(z: f32, n: f32) -> f32 {
    ((z * 91.7 + n * 47.3).sin() * 4375.85).rem_euclid(1.0)
}

impl Encaje {
    fn de(ocupa: f32, semilla: u64, [ancho, alto]: [f32; 2], con_titulo: bool) -> Self {
        let z = (semilla % 9973) as f32 / 9973.0;
        let (ancho, suelo) = (ancho / alto, if con_titulo { 0.72 } else { 0.86 });
        let grande = ((suelo - 0.08) * mezcla(0.90, 1.06, suerte(z, 1.0)))
            .min(1.16 * ancho / (ocupa * FORMA));
        let sobra = (ancho - grande * FORMA).max(0.0);
        let donde =
            ancho * 0.5 + (suerte(z, 2.0) - 0.5) * 0.30 * sobra + 0.27 * (ancho - 2.2).max(0.0);
        Self {
            ancho,
            suelo,
            grande,
            donde,
            celda: lado(alto),
            z,
        }
    }
}

struct Malla<'a> {
    mapa: &'a Mapa,
    ancho: f32,
    suelo: f32,
    grande: f32,
    donde: f32,
    celda: f32,
    z: f32,
}

impl Malla<'_> {
    fn suerte(&self, n: f32) -> f32 {
        suerte(self.z, n)
    }

    fn leer(plano: &[u8], ancho: usize, [de, filas]: [usize; 2], x: f32, y: f32) -> f32 {
        let (px, py) = (x - 0.5, y - 0.5);
        let (fx, fy) = (px - px.floor(), py - py.floor());
        let en = |x: f32, y: f32| {
            let x = x.clamp(0.0, ancho as f32 - 1.0) as usize;
            let y = y.clamp(0.0, filas as f32 - 1.0) as usize;
            f32::from(plano[(de + y) * ancho + x]) / 255.0
        };
        let (x, y) = (px.floor(), py.floor());
        mezcla(
            mezcla(en(x, y), en(x + 1.0, y), fx),
            mezcla(en(x, y + 1.0), en(x + 1.0, y + 1.0), fx),
            fy,
        )
    }

    fn motivo(&self, [mx, my]: [f32; 2]) -> f32 {
        if my <= 0.0 || my >= 1.0 {
            return 0.0;
        }
        let (ancho, alto) = (self.mapa.ancho as usize, self.mapa.alto as usize);
        let mut d = 0.0;
        if mx > 0.0 && mx < 1.0 {
            d = Self::leer(
                &self.mapa.sujeto,
                ancho,
                [0, alto],
                mx * ancho as f32,
                my * alto as f32,
            );
        }
        let fx = (mx + 1.5) * 0.5;
        if fx > 0.0 && fx < 2.0 {
            let mitad = usize::from(fx >= 1.0) * alto / 2;
            let x = fx.rem_euclid(1.0) * ancho as f32;
            d = d.max(Self::leer(
                &self.mapa.detras,
                ancho,
                [mitad, alto / 2],
                x,
                my * alto as f32 * 0.5,
            ));
        }
        d
    }

    fn punto(&self, cx: u32, cy: u32, alto: f32) -> Punto {
        let q = [
            (cx as f32 + 0.5) * self.celda / alto,
            (cy as f32 + 0.5) * self.celda / alto,
        ];
        let m = [
            (q[0] - self.donde) / (self.grande * FORMA) + 0.5,
            (q[1] - self.suelo) / self.grande + 1.0,
        ];
        let mut densidad = self.motivo(m);
        let horizonte = 0.16 * paso(0.35, self.suelo, q[1]);
        let astro = ((cx as f32 * 12.99 + cy as f32 * 78.23 + self.suerte(3.0) * 40.0).sin()
            * 43758.5)
            .rem_euclid(1.0);
        let estrella = if astro >= 0.9935 && q[1] <= 0.6 {
            0.42
        } else {
            0.0
        };
        densidad = densidad.max(horizonte).max(estrella);
        let mut espuma = 0.0;
        for i in 0..2 {
            let f = i as f32;
            let largo = mezcla(0.55, 0.95, self.suerte(4.0 + f));
            let fase = TAU * self.suerte(6.0 + f);
            let y = self.suelo - 0.05
                + 0.085 * f
                + 0.030 * (TAU * q[0] / largo + fase).cos()
                + 0.010 * (TAU * q[0] / (largo * 0.41) + 2.0 * fase).cos();
            let hondo = q[1] - y;
            let dentro = paso(-0.5 * self.celda / alto, 0.5 * self.celda / alto, hondo);
            let cresta = (-hondo.max(0.0) / 0.022).exp();
            densidad = mezcla(densidad, 0.24 + 0.14 * f + 0.62 * cresta, dentro);
            espuma = mezcla(espuma, cresta, dentro);
        }
        let vivo = densidad.min(1.0);
        let fuerza = paso(
            -0.06,
            0.24,
            vivo - 0.46 * bayer8(cx + (self.suerte(8.0) * 8.0) as u32, cy),
        );
        Punto {
            vivo,
            fuerza,
            espuma,
            densidad,
        }
    }
}

fn malla(mapa: &Mapa, semilla: u64, medidas: [f32; 2], con_titulo: bool) -> Malla<'_> {
    let e = Encaje::de(mapa.ocupa, semilla, medidas, con_titulo);
    Malla {
        mapa,
        ancho: e.ancho,
        suelo: e.suelo,
        grande: e.grande,
        donde: e.donde,
        celda: e.celda,
        z: e.z,
    }
}

/// Cuántos puntos hay en cada celda, de 0 a 1: lo que ve el ojo, sin color.
#[cfg(any(test, feature = "lamina"))]
#[must_use]
pub fn densidades(mapa: &Mapa, semilla: u64, medidas: [f32; 2]) -> Vec<f32> {
    let m = malla(mapa, semilla, medidas, false);
    let (columnas, filas) = (
        (medidas[0] / m.celda).ceil() as u32,
        (medidas[1] / m.celda).ceil() as u32,
    );
    (0..filas)
        .flat_map(|y| (0..columnas).map(move |x| (x, y)))
        .map(|(x, y)| {
            let p = m.punto(x, y, medidas[1]);
            if p.vivo < 0.03 { 0.0 } else { p.vivo }
        })
        .collect()
}

/// La miniatura entera en RGB, a tantos píxeles por punto.
#[must_use]
pub fn acabar(mapa: &Mapa, semilla: u64, a: &Aspecto, escala: f32) -> (u32, u32, Vec<u8>) {
    let m = malla(mapa, semilla, a.medidas, a.con_titulo);
    let alto = a.medidas[1];
    let (w, h) = ((a.medidas[0] * escala) as u32, (alto * escala) as u32);
    let amanecer = |t: f32| -> [f32; 3] {
        let x = t.clamp(0.0, 3.0);
        let i = (x as usize).min(2);
        std::array::from_fn(|k| mezcla(a.tintas[i][k], a.tintas[i + 1][k], x - i as f32))
    };
    let agua = if a.oscuro { 0.20 } else { 0.13 };
    let giro = mezcla(0.15, 0.55, m.suerte(9.0));
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for py in 0..h {
        for px in 0..w {
            let (x, y) = ((px as f32 + 0.5) / escala, (py as f32 + 0.5) / escala);
            let en_diagonal = (x / a.medidas[0] * 0.5 + y / alto * 0.5).clamp(0.0, 1.0);
            let lejos = amanecer(mezcla(a.camino[0], a.camino[1], en_diagonal));
            let mut color: [f32; 3] = std::array::from_fn(|k| mezcla(a.fondo[k], lejos[k], agua));
            let p = m.punto((x / m.celda) as u32, (y / m.celda) as u32, alto);
            if p.vivo >= 0.03 && p.fuerza > 0.003 {
                let radio =
                    (m.celda * 0.47 * (0.34 + 0.66 * p.vivo) * p.fuerza.sqrt()).min(0.5 * m.celda);
                let d = ((x / m.celda).fract() - 0.5).hypot((y / m.celda).fract() - 0.5) * m.celda;
                let filo = 0.5 / escala;
                let tapa = paso(0.0, filo, radio) * (1.0 - paso(radio - filo, radio + filo, d));
                let (qx, qy) = (x / alto, y / alto);
                let t = paso(0.0, 1.0, qx / m.ancho * (1.0 - giro) + qy * giro);
                let tinta = amanecer(mezcla(a.camino[0], a.camino[1], t));
                let blanco = if a.oscuro { 0.34 } else { 0.0 }
                    * (0.5 * p.espuma + 0.5 * paso(0.8, 1.0, p.densidad)).clamp(0.0, 1.0);
                let apaga = if a.con_titulo {
                    1.0 - 0.74 * paso(m.suelo - 0.16, m.suelo + 0.08, qy)
                } else {
                    1.0
                };
                let alfa = (0.52 + 0.48 * p.vivo) * tapa * apaga;
                for k in 0..3 {
                    color[k] = mezcla(color[k], mezcla(tinta[k], 1.0, blanco), alfa);
                }
            }
            rgb.extend(color.map(|c| (c * 255.0).round() as u8));
        }
    }
    (w, h, rgb)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Clase, Detalle, Obra, entender, semilla, sujetos};

    const RADIO: f32 = 18.75;

    /// Una figura que va de `de` a `a` en todo el alto.
    fn recta(de: f32, a: f32) -> Figura {
        Figura {
            filas: vec![Some([de, a]); 124].into(),
            ocupa: 1.0,
        }
    }

    fn en_puntos(f: &Figura, medidas: [f32; 2], x: f32) -> f32 {
        let e = Encaje::de(f.ocupa, 7, medidas, false);
        (e.donde + (x - 0.5) * e.grande * FORMA) * medidas[1]
    }

    #[test]
    fn se_corre_lo_justo_y_solo_si_la_tapan_y_cabe() {
        let medidas = [144.0, 81.0];
        let celda = lado(medidas[1]);
        // A un lado, sin tocarla: se queda.
        assert_eq!(recta(0.05, 0.10).corrida(7, medidas, RADIO), 0.0);
        for (de, a) in [(0.36, 0.52), (0.48, 0.64)] {
            let f = recta(de, a);
            let n = f.corrida(7, medidas, RADIO) * celda;
            assert_ne!(n, 0.0, "{de}");
            let [x0, x1] = [de, a].map(|x| en_puntos(&f, medidas, x) + n);
            let aire = if n > 0.0 {
                x0 - (72.0 + RADIO)
            } else {
                72.0 - RADIO - x1
            };
            // Dos puntos de aire, y no más de tres.
            assert!((1.9..=3.1).contains(&(aire / celda)), "{de}: {aire}");
            assert!(x0 >= celda && x1 <= medidas[0] - celda, "{de}: entera");
        }
        // Hacia donde menos haya que mover.
        assert!(recta(0.36, 0.52).corrida(7, medidas, RADIO) < 0.0);
        assert!(recta(0.48, 0.64).corrida(7, medidas, RADIO) > 0.0);
        // Tan ancha que no cabe a ningún lado: como estaba.
        assert_eq!(recta(0.1, 0.9).corrida(7, medidas, RADIO), 0.0);
    }

    /// Cuántos dibujos se corren en Añadir. Sirve también para contarlos: `--nocapture`.
    #[test]
    fn cada_dibujo_se_corre_o_se_queda_y_nunca_se_sale() {
        for (medidas, detalle) in [
            ([144.0, 81.0], Detalle::Todo),
            ([104.0, 58.5], Detalle::Poco),
        ] {
            let (mut corren, mut libres, mut no_caben) = (0, 0, 0);
            for nombre in sujetos() {
                let obra = Obra {
                    titulo: nombre,
                    clase: Clase::Pelicula,
                    genero: None,
                    autor: None,
                    variacion: 0,
                    ambiente: false,
                };
                let mut escena = entender(&obra).escena;
                nombre.clone_into(&mut escena.sujeto);
                escena.companero = None;
                escena.cuantos = 1;
                let f = Figura::de(&Mapa::de(&escena, detalle));
                let suya = semilla(nombre);
                let n = f.corrida(suya, medidas, RADIO);
                if n != 0.0 {
                    corren += 1;
                    assert!(
                        n.abs() * lado(medidas[1]) < medidas[0] / 2.0,
                        "{nombre}: {n}"
                    );
                } else if tapada(&f.a_la_vista(suya, medidas), medidas, RADIO) {
                    no_caben += 1;
                } else {
                    libres += 1;
                }
            }
            println!("{medidas:?}: se corren {corren}, ya libres {libres}, no caben {no_caben}");
            assert!(corren > 0 && libres + no_caben > 0);
        }
    }
}
