//! La ola que se lleva lo borrado, calculada de verdad: decenas de miles de gotas con su presión, que se levantan,
//! se vuelcan, rompen contra lo que hay que llevarse, chocan con el borde de la ventana y se escurren.
//!
//! Lo que sale es una tira de fotogramas en una rejilla de puntos ([`Obra`]). Se calcula en otro hilo y por
//! delante de lo que se ve; como queda guardada, puede ir también hacia atrás cuando se deshace.

#[cfg(test)]
use undaload_encierro as _;

pub mod festejos;
pub mod fuegos;
mod gotas;
pub mod reyes;

use std::sync::{Mutex, PoisonError};

use gotas::{Gotas, suave};

/// Fotogramas por segundo de la tira.
pub const POR_SEGUNDO: f32 = 60.0;
/// Los que tiene.
pub const CUADROS: usize = 100;
/// Los del final, en los que se apaga lo que quede.
const APAGA: usize = 14;
/// Pasos de cálculo por fotograma.
const PASOS: usize = 2;
/// Lo que corre el agua respecto a su propio reloj: a su paso, borrar se haría largo.
const CORRE: f32 = 1.22;
/// Lo que vale en [`Obra::con_mojado`] un punto al que aún no ha llegado el agua.
pub const SECO: u8 = u8::MAX;

/// Lo que hay que saber para calcularla. Todo en puntos de la ventana.
#[derive(Clone, Debug, PartialEq)]
pub struct Pedido {
    pub ventana: [f32; 2],
    /// Lado de cada punto del dibujo.
    pub lado: f32,
    /// Lo que se va a llevar: `x`, `y`, ancho y alto.
    pub filas: Vec<[f32; 4]>,
}

impl Pedido {
    /// Cuántos puntos tiene el dibujo, a lo ancho y a lo alto.
    #[must_use]
    pub fn rejilla(&self) -> [usize; 2] {
        self.ventana
            .map(|v| (v / self.lado).ceil().max(1.0) as usize)
    }

    /// Uno sin nada.
    #[must_use]
    pub fn vacio(&self) -> Lienzo {
        let [ancho, alto] = self.rejilla();
        [0, 0, 0, u8::MAX].repeat(ancho * alto)
    }

    /// Lo que mide un «alto» del agua: en una ventana estrecha y larga, una ola de todo el alto no cabría.
    fn alto(&self) -> f32 {
        self.ventana[1].min(1.35 * self.ventana[0]).max(1.0)
    }
}

/// Un fotograma suelto, como imagen: por cada punto, cuánta agua se ve, cuánta espuma, cuánto de lo que arrastra y un
/// 255.
pub type Lienzo = Vec<u8>;

/// Un fotograma guardado: lo mismo en dos bytes, desde el primer punto en el que hay algo.
struct Cuadro {
    desde: usize,
    puntos: Vec<[u8; 2]>,
}

impl Cuadro {
    fn de(lienzo: &[u8]) -> Self {
        let puntos = lienzo.as_chunks::<4>().0;
        let hay = |p: &[u8; 4]| p[0] > 0 || p[2] > 0;
        let desde = puntos.iter().position(hay).unwrap_or(puntos.len());
        let hasta = puntos.iter().rposition(hay).map_or(desde, |n| n + 1);
        let junto = |p: &[u8; 4]| [p[0], p[1] & 0xf0 | p[2] >> 4];
        Self {
            desde,
            puntos: puntos[desde..hasta].iter().map(junto).collect(),
        }
    }

    /// Se suma a lo que ya haya en `lienzo`: de dos aguas se ve la que más.
    fn volcar(&self, lienzo: &mut [u8], fuerza: f32) {
        let suyos = lienzo.as_chunks_mut::<4>().0.iter_mut().skip(self.desde);
        for (p, [agua, junto]) in suyos.zip(&self.puntos) {
            let con = |v: u8| (f32::from(v) * fuerza) as u8;
            p[0] = p[0].max(con(*agua));
            p[1] = p[1].max(con((junto >> 4) * 17));
            p[2] = p[2].max(con((junto & 15) * 17));
        }
    }
}

/// La tira, mientras se calcula y después.
pub struct Obra {
    pedido: Pedido,
    /// En qué fotograma le llega el agua a cada punto.
    mojado: Mutex<Vec<u8>>,
    cuadros: Mutex<Vec<Cuadro>>,
}

impl Obra {
    #[must_use]
    pub fn nueva(pedido: Pedido) -> Self {
        let [ancho, alto] = pedido.rejilla();
        Self {
            pedido,
            mojado: Mutex::new(vec![SECO; ancho * alto]),
            cuadros: Mutex::new(Vec::with_capacity(CUADROS)),
        }
    }

    #[must_use]
    pub fn rejilla(&self) -> [usize; 2] {
        self.pedido.rejilla()
    }

    /// Cuántos fotogramas hay ya.
    #[must_use]
    pub fn hechos(&self) -> usize {
        self.cuadros
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    /// Suma a `lienzo` el fotograma `n`, o el último que haya.
    pub fn volcar(&self, n: usize, lienzo: &mut [u8], fuerza: f32) {
        let cuadros = self.cuadros.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(cual) = cuadros.get(n).or(cuadros.last()) {
            cual.volcar(lienzo, fuerza);
        }
    }

    #[must_use]
    pub fn pedido(&self) -> &Pedido {
        &self.pedido
    }

    /// En qué fotograma le llega el agua a cada punto, o [`SECO`].
    pub fn con_mojado<R>(&self, ver: impl FnOnce(&[u8]) -> R) -> R {
        ver(&self.mojado.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// La calcula entera. `sigue` se pregunta antes de cada fotograma: si ya nadie la quiere, se deja.
    pub fn calcular(&self, sigue: impl Fn() -> bool) {
        let mut taller = Taller::nuevo(&self.pedido);
        for n in 0..CUADROS {
            if !sigue() {
                return;
            }
            let cuadro = {
                taller.mover();
                let mut mojado = self.mojado.lock().unwrap_or_else(PoisonError::into_inner);
                taller.dibujar(n, &mut mojado)
            };
            self.cuadros
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(Cuadro::de(&cuadro));
        }
    }
}

/// La lámina de agua antes de que llegue la ola: sube del suelo y corre hacia la izquierda. `sube` va de 0 a 1.
#[must_use]
pub fn retirada(pedido: &Pedido, segundos: f32, sube: f32) -> Lienzo {
    let [ancho, alto] = pedido.rejilla();
    let unidad = pedido.alto();
    let mut cuadro = vec![0; ancho * alto * 4];
    for x in 0..ancho {
        let qx = (x as f32 + 0.5) * pedido.lado / unidad;
        let nivel = gotas::lamina(qx, 5.0 * segundos) * sube;
        let desde = pedido.ventana[1] - nivel * unidad;
        for y in 0..alto {
            let o = (y * ancho + x) * 4;
            cuadro[o + 3] = u8::MAX;
            let hondo = ((y as f32 + 0.5) * pedido.lado - desde) / unidad;
            if hondo <= 0.0 {
                continue;
            }
            let veta = 0.5 + 0.5 * (38.0 * 0.3 * (qx + 0.55 * segundos)).cos();
            let [luz, espuma] = iluminar(hondo * unidad / pedido.lado, veta, 0.3, 0.0);
            cuadro[o] = a_byte(luz);
            cuadro[o + 1] = a_byte(espuma);
        }
    }
    cuadro
}

/// Cuánto se ve el agua y cuánta espuma, a `hondo` puntos de la superficie. La luz entra por arriba: el filo brilla, lo
/// delgado se transparenta y lo hondo se apaga. Donde corre, brilla más.
fn iluminar(hondo: f32, veta: f32, deprisa: f32, espuma: f32) -> [f32; 2] {
    let filo = (-hondo / 1.3).exp();
    let clara = (-hondo / 16.0).exp();
    let corre = suave(0.5, 3.0, deprisa);
    let luz = 0.30 + 0.30 * clara + 0.16 * corre + 0.16 * (veta - 0.5) + 0.40 * filo;
    [luz + 0.40 * espuma, espuma.max(0.62 * filo)]
}

fn a_byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0) as u8
}

/// Lo que cae en un punto del dibujo.
#[derive(Clone, Copy, Default)]
struct Punto {
    hay: f32,
    veta: f32,
    deprisa: f32,
    espuma: f32,
}

impl Punto {
    fn sumar(&mut self, otro: Self, w: f32) {
        self.hay += w * otro.hay;
        self.veta += w * otro.veta;
        self.deprisa += w * otro.deprisa;
        self.espuma += w * otro.espuma;
    }
}

/// Lo que hace falta para sacar fotogramas uno detrás de otro.
struct Taller {
    gotas: Gotas,
    puntos: Vec<Punto>,
    lisos: Vec<Punto>,
    /// A cuántos puntos está cada uno de la superficie.
    hondo: Vec<f32>,
    ancho: usize,
    alto: usize,
    /// Puntos del dibujo por alto de agua, y dónde empieza la primera fila.
    escala: f32,
    arriba: f32,
}

impl Taller {
    fn nuevo(pedido: &Pedido) -> Self {
        let [ancho, alto] = pedido.rejilla();
        let unidad = pedido.alto();
        let arriba = pedido.ventana[1] / unidad - 1.0;
        let filas: Vec<[f32; 4]> = pedido
            .filas
            .iter()
            .map(|[x, y, w, h]| [x / unidad, y / unidad - arriba, w / unidad, h / unidad])
            .collect();
        Self {
            gotas: Gotas::nueva(pedido.ventana[0] / unidad, &filas),
            puntos: vec![Punto::default(); ancho * alto],
            lisos: vec![Punto::default(); ancho * alto],
            hondo: vec![0.0; ancho * alto],
            ancho,
            alto,
            escala: unidad / pedido.lado,
            arriba,
        }
    }

    fn mover(&mut self) {
        for _ in 0..PASOS {
            self.gotas.mover(CORRE / (POR_SEGUNDO * PASOS as f32));
        }
    }

    /// A qué punto del dibujo va algo que está ahí, si se ve.
    fn donde(&self, x: f32, y: f32) -> Option<usize> {
        let (x, y) = (x.floor(), y.floor());
        let dentro = x >= 0.0 && y >= 0.0 && x < self.ancho as f32 && y < self.alto as f32;
        dentro.then(|| y as usize * self.ancho + x as usize)
    }

    fn salpicar(&mut self) {
        self.puntos.fill(Punto::default());
        for i in 0..self.gotas.todas.len() {
            let g = self.gotas.todas[i];
            let x = g.x * self.escala - 0.5;
            let y = (g.y + self.arriba) * self.escala - 0.5;
            let (fx, fy) = (x - x.floor(), y - y.floor());
            let suyo = Punto {
                hay: 1.0,
                // La fase, algo distinta en cada una: hilos de agua, no rayas.
                veta: 0.5 + 0.5 * (34.0 * g.veta + 1.6 * g.chispa).cos(),
                deprisa: g.deprisa(),
                espuma: g.espuma * (0.82 + 0.26 * g.chispa),
            };
            for (i, j, w) in [
                (0.0, 0.0, (1.0 - fx) * (1.0 - fy)),
                (1.0, 0.0, fx * (1.0 - fy)),
                (0.0, 1.0, (1.0 - fx) * fy),
                (1.0, 1.0, fx * fy),
            ] {
                if let Some(k) = self.donde(x + i, y + j) {
                    self.puntos[k].sumar(suyo, w);
                }
            }
        }
    }

    /// Cada punto con los de al lado, para que no se note dónde cae cada gota.
    fn alisar(&mut self) {
        const AL_LADO: f32 = 0.7;
        const SUYO: f32 = 1.6;
        let ancho = self.ancho;
        let juntar = |de: &[Punto], k: usize, antes: Option<usize>, despues: Option<usize>| {
            let mut p = Punto::default();
            p.sumar(de[k], SUYO);
            for otro in [antes, despues].into_iter().flatten() {
                p.sumar(de[otro], AL_LADO);
            }
            p
        };
        for k in 0..self.puntos.len() {
            let x = k % ancho;
            let (antes, despues) = (x > 0, x + 1 < ancho);
            self.lisos[k] = juntar(
                &self.puntos,
                k,
                antes.then(|| k - 1),
                despues.then_some(k + 1),
            );
        }
        for k in 0..self.puntos.len() {
            let despues = k + ancho < self.puntos.len();
            self.puntos[k] = juntar(
                &self.lisos,
                k,
                k.checked_sub(ancho),
                despues.then_some(k + ancho),
            );
        }
    }

    /// Un hueco pequeño en medio del agua es agua en la que no ha caído ninguna gota: se llena con lo de alrededor.
    fn cerrar(&mut self) {
        const LEJOS: usize = 2;
        const CASI_TODAS: usize = 15;
        self.lisos.copy_from_slice(&self.puntos);
        for k in 0..self.puntos.len() {
            if self.puntos[k].hay >= HAY {
                continue;
            }
            let (x, y) = (k % self.ancho, k / self.ancho);
            let mut cerca = Punto::default();
            let mut con_agua = 0;
            for j in y.saturating_sub(LEJOS)..(y + LEJOS + 1).min(self.alto) {
                for i in x.saturating_sub(LEJOS)..(x + LEJOS + 1).min(self.ancho) {
                    let p = self.puntos[j * self.ancho + i];
                    con_agua += usize::from(p.hay >= HAY);
                    cerca.sumar(p, 1.0);
                }
            }
            if con_agua >= CASI_TODAS {
                let mut lleno = Punto::default();
                lleno.sumar(cerca, 1.0 / con_agua as f32);
                self.lisos[k] = lleno;
            }
        }
        std::mem::swap(&mut self.puntos, &mut self.lisos);
    }

    /// A cuántos puntos está cada uno del aire más cercano: dos pasadas, de ida y de vuelta. Lo de fuera de la ventana no
    /// es aire.
    fn ahondar(&mut self) {
        const LADO: f32 = 1.0;
        const ESQUINA: f32 = 1.4;
        let (ancho, total) = (self.ancho, self.puntos.len());
        for (d, p) in self.hondo.iter_mut().zip(&self.puntos) {
            *d = if p.hay < HAY { 0.0 } else { 1e3 };
        }
        for k in 0..total {
            let mut d = self.hondo[k];
            let x = k % ancho;
            if x > 0 {
                d = d.min(self.hondo[k - 1] + LADO);
            }
            if k >= ancho {
                d = d.min(self.hondo[k - ancho] + LADO);
                if x > 0 {
                    d = d.min(self.hondo[k - ancho - 1] + ESQUINA);
                }
                if x + 1 < ancho {
                    d = d.min(self.hondo[k - ancho + 1] + ESQUINA);
                }
            }
            self.hondo[k] = d;
        }
        for k in (0..total).rev() {
            let mut d = self.hondo[k];
            let x = k % ancho;
            if x + 1 < ancho {
                d = d.min(self.hondo[k + 1] + LADO);
            }
            if k + ancho < total {
                d = d.min(self.hondo[k + ancho] + LADO);
                if x + 1 < ancho {
                    d = d.min(self.hondo[k + ancho + 1] + ESQUINA);
                }
                if x > 0 {
                    d = d.min(self.hondo[k + ancho - 1] + ESQUINA);
                }
            }
            self.hondo[k] = d;
        }
    }

    fn dibujar(&mut self, n: usize, mojado: &mut [u8]) -> Lienzo {
        self.salpicar();
        self.alisar();
        self.cerrar();
        self.ahondar();
        let queda = 1.0 - suave((CUADROS - APAGA) as f32, (CUADROS - 1) as f32, n as f32);
        let mut cuadro = vec![0; self.puntos.len() * 4];
        for (k, p) in self.puntos.iter().enumerate() {
            cuadro[k * 4 + 3] = u8::MAX;
            if self.hondo[k] == 0.0 {
                continue;
            }
            let hay = p.hay;
            if hay > 4.0 && mojado[k] == SECO {
                mojado[k] = n as u8;
            }
            let lleno = queda * (hay / LLENO).min(1.0).sqrt();
            let [luz, espuma] = iluminar(
                self.hondo[k] - 1.0,
                p.veta / hay,
                p.deprisa / hay,
                (p.espuma / hay).min(1.0),
            );
            cuadro[k * 4] = a_byte(lleno * luz);
            cuadro[k * 4 + 1] = a_byte(lleno * espuma);
        }
        for r in self.gotas.restos.iter().filter(|r| r.suelto) {
            let y = (r.y + self.arriba) * self.escala;
            if let Some(k) = self.donde(r.x * self.escala, y) {
                cuadro[k * 4 + 2] = a_byte(queda * (0.5 + 0.5 * r.tono));
            }
        }
        cuadro
    }
}

/// Lo que pesa un punto en el que se ve agua, y el que está lleno, después de alisar.
const HAY: f32 = 1.2;
const LLENO: f32 = 4.5;

#[cfg(test)]
mod tests {
    use super::*;

    fn pedido(ventana: [f32; 2]) -> Pedido {
        let [w, h] = ventana;
        Pedido {
            ventana,
            lado: 5.0,
            filas: (0..5)
                .map(|i| [0.3 * w, h * (0.15 + 0.15 * i as f32), 0.3 * w, 40.0])
                .collect(),
        }
    }

    fn hecha(ventana: [f32; 2]) -> Obra {
        let obra = Obra::nueva(pedido(ventana));
        obra.calcular(|| true);
        obra
    }

    fn puntos(obra: &Obra, n: usize) -> Vec<[u8; 4]> {
        let mut lienzo = obra.pedido().vacio();
        obra.volcar(n, &mut lienzo, 1.0);
        lienzo.as_chunks::<4>().0.to_vec()
    }

    /// Cuántos puntos con agua, por columnas de izquierda a derecha.
    fn columnas(obra: &Obra, n: usize) -> Vec<usize> {
        let [ancho, _] = obra.rejilla();
        let mut suyas = vec![0; ancho];
        for (k, p) in puntos(obra, n).iter().enumerate() {
            suyas[k % ancho] += usize::from(p[0] > 30);
        }
        suyas
    }

    /// En cualquier ventana: entra por la izquierda, moja lo que se lleva antes de los tres cuartos, y al final no
    /// queda ni un punto.
    #[test]
    fn cruza_moja_y_se_va_en_cualquier_ventana() {
        for ventana in [
            [1512.0, 866.0],
            [1120.0, 740.0],
            [390.0, 780.0],
            [2560.0, 1080.0],
        ] {
            let obra = hecha(ventana);
            assert_eq!(obra.hechos(), CUADROS);
            let [ancho, alto] = obra.rejilla();
            let llega = |n| {
                columnas(&obra, n)[ancho - 3..]
                    .iter()
                    .any(|c| *c > alto / 4)
            };
            assert!(
                (15..CUADROS / 2).any(llega),
                "{ventana:?}: no llega al otro lado"
            );
            let al_final: usize = columnas(&obra, CUADROS - 1).iter().sum();
            assert_eq!(al_final, 0, "{ventana:?}");
            let suyos = pedido(ventana).filas;
            obra.con_mojado(|m| {
                for [x, y, w, h] in suyos {
                    let k = ((y + h / 2.0) / 5.0) as usize * ancho + ((x + w / 2.0) / 5.0) as usize;
                    assert!(usize::from(m[k]) < CUADROS * 3 / 4, "{ventana:?}: {}", m[k]);
                }
            });
        }
    }

    /// Se lleva trozos de lo que había, y no sale ninguno antes de que llegue el agua.
    #[test]
    fn los_trozos_se_sueltan_cuando_llega_el_agua() {
        let obra = hecha([1120.0, 740.0]);
        let trozos = |n| puntos(&obra, n).iter().filter(|p| p[2] > 0).count();
        assert_eq!(trozos(3), 0);
        assert!(trozos(50) > 200, "{}", trozos(50));
        assert_eq!(trozos(CUADROS - 1), 0);
    }

    /// La misma en cada pasada, y si nadie la quiere se deja a medias.
    #[test]
    fn es_siempre_la_misma_y_se_puede_dejar() {
        let (a, b) = (hecha([600.0, 400.0]), hecha([600.0, 400.0]));
        assert_eq!(puntos(&a, 60), puntos(&b, 60));
        let obra = Obra::nueva(pedido([600.0, 400.0]));
        obra.calcular(|| obra.hechos() < 10);
        assert_eq!(obra.hechos(), 10);
    }

    #[test]
    fn la_lamina_solo_esta_al_pie_y_sin_subir_no_se_ve() {
        let p = pedido([1120.0, 740.0]);
        let [ancho, alto] = p.rejilla();
        let agua = |c: &[u8], filas: std::ops::Range<usize>| {
            let suyas = &c[filas.start * ancho * 4..filas.end * ancho * 4];
            suyas.as_chunks::<4>().0.iter().filter(|p| p[0] > 0).count()
        };
        let c = retirada(&p, 0.4, 1.0);
        assert!(agua(&c, alto - 5..alto) > ancho * 4);
        assert_eq!(agua(&c, 0..alto * 4 / 5), 0);
        assert_eq!(agua(&retirada(&p, 0.4, 0.0), 0..alto), 0);
    }
}
