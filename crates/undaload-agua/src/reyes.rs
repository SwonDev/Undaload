//! La noche de Reyes, hecha de agua: una estrella sale del mar y cruza el cielo, tres camellos se levantan del agua y
//! pasan por delante de las olas, cada rey deja un regalo encima del buscador, y al final la estrella se para, estalla y
//! vuelve a caer al mar. Lo que sale es una imagen como la de [`crate::fuegos`].
//!
//! No depende del reloj ni de la suerte: a la misma ventana y al mismo segundo, el mismo dibujo.

use std::f32::consts::{PI, TAU};

use crate::fuegos::{Cielo, PASO, Suerte, TOPE, manchar};

/// Lo que dura todo.
pub const DURA: f32 = 10.4;
/// Cuándo sale la estrella y cuándo llega arriba.
const SALE: f32 = 0.25;
const ARRIBA: f32 = 2.1;
/// Cuándo se levantan los camellos, y cuándo empiezan a meterse en el mar.
const PASAN: f32 = 1.5;
const SE_METEN: f32 = 6.9;
/// Cuándo sale el primer regalo, cada cuánto los demás, y lo que tardan en llegar.
const LANZA: f32 = 3.6;
const ENTRE: f32 = 0.62;
const VUELA: f32 = 0.85;
/// La estrella estalla, y después se abren los regalos.
const ESTALLA: f32 = 7.7;
const SE_ABREN: f32 = 8.2;
/// Lo que tarda en apagarse lo que deja una gota al pasar.
const ESTELA: f32 = 0.42;
/// Lo deprisa que se apaga una mancha hacia los lados: una gota, y la cabeza de la estrella.
const GOTA: f32 = 2.0;
const GORDA: f32 = 0.45;
/// De qué parte del amanecer es cada rey, con su camello y su regalo. La estrella y los lazos, del rojo.
const TONOS: [f32; 3] = [0.36, 0.62, 0.95];
const LAZO: f32 = 0.03;

/// Por dónde va.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Momento {
    /// La estrella sube.
    Sube,
    /// Pasan los tres.
    Pasan,
    /// La estrella se para encima.
    SePara,
    /// Estalla y se abren los regalos.
    Estalla,
    /// Solo queda el mar.
    Calma,
}

#[derive(Clone, Copy, Debug)]
struct Gota {
    en: [f32; 2],
    va: [f32; 2],
    tono: f32,
    vive: f32,
    dura: f32,
    peso: f32,
}

/// Una estrella pequeña del fondo.
#[derive(Clone, Copy, Debug)]
struct Astro {
    en: [f32; 2],
    azar: f32,
    talla: f32,
}

/// Una pieza del dibujo: de un punto a otro, con un grosor en cada extremo. En alturas de camello, desde el suelo.
type Hueso = ([f32; 2], [f32; 2], f32, f32);

/// La noche en marcha.
pub struct Reyes {
    cielo: Cielo,
    t: f32,
    resto: f32,
    celdas: [usize; 2],
    estela: Vec<[f32; 2]>,
    gotas: Vec<Gota>,
    astros: Vec<Astro>,
    suerte: Suerte,
    estallada: bool,
    abiertos: [bool; 3],
}

fn suave(a: f32, b: f32, x: f32) -> f32 {
    let v = ((x - a) / (b - a)).clamp(0.0, 1.0);
    v * v * (3.0 - 2.0 * v)
}

/// Lo lejos que queda `p` del borde de una pieza: por dentro, menos que cero.
fn lejos(p: [f32; 2], (a, b, ra, rb): Hueso) -> f32 {
    let (v, w) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
    let largo = v[0] * v[0] + v[1] * v[1];
    let u = if largo > 0.0 {
        ((w[0] * v[0] + w[1] * v[1]) / largo).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (w[0] - v[0] * u).hypot(w[1] - v[1] * u) - (ra + (rb - ra) * u)
}

impl Reyes {
    #[must_use]
    pub fn nuevos(cielo: Cielo) -> Self {
        let lado = cielo.lado.max(1.0);
        let celdas = cielo
            .ventana
            .map(|v| (v / lado).ceil().clamp(1.0, 2048.0) as usize);
        let cielo = Cielo { lado, ..cielo };
        let mut suerte = Suerte(0x51ab_07e5);
        Self {
            astros: del_fondo(&cielo, &mut suerte),
            cielo,
            t: 0.0,
            resto: 0.0,
            celdas,
            estela: vec![[0.0; 2]; celdas[0] * celdas[1]],
            gotas: Vec::new(),
            suerte,
            estallada: false,
            abiertos: [false; 3],
        }
    }

    /// Los tres, la estrella y los regalos, ya en su sitio y quietos: para quien no quiere movimiento.
    #[must_use]
    pub fn ya_puestos(cielo: Cielo) -> Self {
        let mut r = Self::nuevos(cielo);
        r.t = LANZA + 2.0 * ENTRE + VUELA + 0.9;
        r
    }

    /// Cuántos puntos tiene la imagen, a lo ancho y a lo alto.
    #[must_use]
    pub fn celdas(&self) -> [usize; 2] {
        self.celdas
    }

    #[must_use]
    pub fn momento(&self) -> Momento {
        match self.t {
            t if t < PASAN + 0.6 => Momento::Sube,
            t if t < SE_METEN => Momento::Pasan,
            t if t < ESTALLA => Momento::SePara,
            t if t < DURA - 1.2 => Momento::Estalla,
            _ => Momento::Calma,
        }
    }

    /// Hacia dónde se mira ahora, en la ventana: a la estrella, y a cada rey cuando lanza lo suyo.
    #[must_use]
    pub fn mira(&self) -> Option<[f32; 2]> {
        match self.momento() {
            Momento::Pasan => {
                let k = ((self.t - LANZA + 0.4) / ENTRE).clamp(0.0, 2.0) as usize;
                let (x, _) = self.rey(k);
                Some(match self.regalo(k) {
                    Some(en) if self.t < LANZA + 2.0 * ENTRE + VUELA => en,
                    _ => [x, self.ola(x) - self.talla()],
                })
            }
            Momento::Calma => None,
            _ => Some(self.estrella(self.t)),
        }
    }

    /// Pasa `dt`. Devuelve si queda algo por ver.
    pub fn avanzar(&mut self, dt: f32) -> bool {
        self.resto += dt.clamp(0.0, 0.25);
        while self.resto >= PASO {
            self.resto -= PASO;
            self.t += PASO;
            self.paso();
        }
        self.t < DURA
    }

    /// La altura del agua en `x`.
    fn ola(&self, x: f32) -> f32 {
        self.cielo.mar
            + 6.0 * (x / 95.0 - self.t * 1.3).sin()
            + 3.0 * (x / 41.0 + self.t * 2.1).sin()
    }

    /// No caben los tres a la vez: pasan de uno en uno.
    fn estrecho(&self) -> bool {
        self.cielo.panel[2] < 640.0
    }

    /// Lo que mide un camello hasta la joroba. Cabe entre el buscador y el agua.
    fn talla(&self) -> f32 {
        let hay = self
            .cielo
            .cristal
            .map_or(150.0, |[_, y, _, h]| self.cielo.mar - y - h);
        let ancho = if self.estrecho() {
            72.0
        } else {
            self.cielo.panel[2] * 0.115
        };
        (hay * 0.60).min(ancho).clamp(38.0, 92.0)
    }

    /// Lo que mide un regalo, del centro al borde.
    fn talla_del_regalo(&self) -> f32 {
        (self.talla() * 0.20).clamp(12.0, 17.5)
    }

    /// Hasta dónde sube la estrella.
    fn guia(&self) -> [f32; 2] {
        let [x, y, w, _] = self.cielo.panel;
        let suelo = self.cielo.ella.map_or(y + 200.0, |e| e[1]);
        [x + w * 0.80, y + ((suelo - y) * 0.42).max(56.0)]
    }

    /// Dónde se para: encima de quien mira.
    fn parada(&self) -> [f32; 2] {
        let [x, _, w, _] = self.cielo.panel;
        let centro = self.cielo.ella.map_or(x + w * 0.5, |e| e[0] + e[2] * 0.5);
        [centro, self.guia()[1] + 18.0]
    }

    fn estrella(&self, t: f32) -> [f32; 2] {
        let [x, _, w, _] = self.cielo.panel;
        let arriba = self.guia();
        if t > SE_METEN - 0.2 {
            let (hasta, e) = (self.parada(), suave(SE_METEN - 0.2, ESTALLA - 0.15, t));
            return [
                arriba[0] + (hasta[0] - arriba[0]) * e,
                arriba[1] + (hasta[1] - arriba[1]) * e + 26.0 * (PI * e).sin(),
            ];
        }
        let u = ((t - SALE) / (ARRIBA - SALE)).clamp(0.0, 1.0);
        let e = 1.0 - (1.0 - u).powf(2.2);
        let de = [x + w * 0.16, self.cielo.mar];
        [
            de[0] + (arriba[0] - de[0]) * e.powf(1.25),
            de[1] + (arriba[1] - de[1]) * e - 46.0 * (PI * e).sin(),
        ]
    }

    /// A cuánto andan, en puntos por segundo.
    fn prisa(&self) -> f32 {
        let (w, u) = (self.cielo.panel[2], self.talla());
        if self.estrecho() {
            return (0.76 * w + 3.1 * u) / (SE_METEN + 0.3 - PASAN);
        }
        ((w * 0.80 - 3.9 * u) / (SE_METEN + 0.9 - PASAN)).clamp(18.0, 1.35 * u)
    }

    /// Dónde va un rey, y cuánto ha salido del agua, de 0 a 1.
    fn rey(&self, k: usize) -> (f32, f32) {
        let [x, _, w, _] = self.cielo.panel;
        let (u, v, k) = (self.talla(), self.prisa(), k as f32);
        if self.estrecho() {
            let t = self.t - PASAN - 1.55 * u * k / v;
            let cruza = 0.76 * w / v;
            let fuera = suave(0.0, 0.7, t) * (1.0 - suave(cruza - 0.3, cruza + 0.4, t));
            return (x + 0.10 * w + v * t, fuera);
        }
        let t = self.t - PASAN;
        let fuera = suave(0.0, 0.9, t - 0.22 * k)
            * (1.0 - suave(SE_METEN, SE_METEN + 0.8, self.t - 0.16 * k));
        (x + w * 0.11 + (2.0 - k) * 1.95 * u + v * t, fuera)
    }

    /// Dónde está su regalo, si lo ha lanzado y no se ha abierto.
    fn regalo(&self, k: usize) -> Option<[f32; 2]> {
        let u = (self.t - LANZA - ENTRE * k as f32) / VUELA;
        if u < 0.0 || self.abiertos[k] {
            return None;
        }
        let [x, y, w, _] = self.cielo.cristal?;
        let sitio = [
            x + w * [0.80, 0.24, 0.68][k],
            y - self.talla_del_regalo() - 1.0,
        ];
        if u >= 1.0 {
            // Bota un poco al caer.
            let b = (u - 1.0) * VUELA * 5.2;
            let bota = 13.0 * (b * PI * 0.5).sin().abs() * (-b * 0.9).exp();
            return Some([sitio[0], sitio[1] - bota]);
        }
        let (rx, _) = self.rey(k);
        let de = [rx + 0.22 * self.talla(), self.ola(rx) - 1.12 * self.talla()];
        Some([
            de[0] + (sitio[0] - de[0]) * u,
            de[1] + (sitio[1] - de[1]) * u - 4.0 * 95.0 * u * (1.0 - u),
        ])
    }

    fn paso(&mut self) {
        let apaga = (-PASO / ESTELA).exp();
        for e in &mut self.estela {
            let queda = e[0] * apaga;
            *e = if queda < 0.004 {
                [0.0; 2]
            } else {
                [queda, e[1] * apaga]
            };
        }
        if (SALE..ARRIBA).contains(&self.t) {
            self.soltar_cola();
        }
        if self.t > ESTALLA && !self.estallada {
            self.estallada = true;
            self.estallar();
        }
        for k in 0..3 {
            if self.t > SE_ABREN + 0.16 * k as f32
                && let Some(en) = self.regalo(k)
            {
                self.abiertos[k] = true;
                self.abrir(en, TONOS[k]);
            }
        }
        let mut gotas = std::mem::take(&mut self.gotas);
        gotas.retain_mut(|g| self.mover(g));
        self.gotas = gotas;
        for i in 0..self.gotas.len() {
            let g = self.gotas[i];
            self.dejar(g.en, g.tono, 0.05 * (1.0 - g.vive / g.dura), GOTA);
        }
        for k in 0..3 {
            self.chorrear(k);
        }
    }

    /// Lo que se le cae a la estrella mientras sube.
    fn soltar_cola(&mut self) {
        let (en, antes) = (self.estrella(self.t), self.estrella(self.t - PASO));
        let va = [(en[0] - antes[0]) / PASO, (en[1] - antes[1]) / PASO];
        for _ in 0..2 {
            let s = &mut self.suerte;
            self.gotas.push(Gota {
                en: [en[0] + s.entre(-5.0, 5.0), en[1] + s.entre(-5.0, 5.0)],
                va: [
                    s.entre(-24.0, 24.0) - 0.10 * va[0],
                    s.entre(-24.0, 24.0) - 0.06 * va[1],
                ],
                tono: 0.02 + 0.30 * s.otra(),
                vive: 0.0,
                dura: s.entre(0.5, 1.25),
                peso: 26.0,
            });
        }
        let corre = (va[0].hypot(va[1]) / 900.0).min(1.0);
        self.dejar(en, LAZO, 0.2 + 0.55 * corre, GORDA);
    }

    /// Se abre con su forma, las cuatro puntas de la cruz por delante, y después llueve por toda la ventana.
    fn estallar(&mut self) {
        let (en, w) = (self.parada(), self.cielo.panel[2]);
        let fuerza = (w * 2.1).clamp(620.0, 2300.0);
        let chata = (620.0 / fuerza).powf(0.45);
        let cuantas = (w * 0.85).clamp(330.0, 900.0) as usize;
        for i in 0..cuantas {
            let s = &mut self.suerte;
            let a = TAU * i as f32 / cuantas as f32 + s.entre(-0.07, 0.07);
            let punta = (2.0 * a).cos().abs().powi(9) + 0.42 * (2.0 * a).sin().abs().powi(9);
            let f = (0.30 + 0.90 * punta) * s.otra().powf(0.40) * fuerza;
            let azar = s.otra();
            self.gotas.push(Gota {
                en,
                va: [a.cos() * f, a.sin() * f * chata],
                tono: (0.02 + 0.42 * azar * azar + 0.45 * f / 2300.0).min(1.0),
                vive: 0.0,
                dura: s.entre(1.3, 2.5),
                peso: s.entre(150.0, 330.0),
            });
        }
    }

    fn abrir(&mut self, en: [f32; 2], tono: f32) {
        let r = self.talla_del_regalo();
        for _ in 0..46 {
            let s = &mut self.suerte;
            let (a, f) = (s.entre(-PI * 0.86, -PI * 0.14), s.entre(120.0, 330.0));
            self.gotas.push(Gota {
                en: [en[0] + s.entre(-r, r) * 0.7, en[1] - r * 0.4],
                va: [a.cos() * f * 0.7, a.sin() * f],
                tono: tono + s.entre(-0.06, 0.05),
                vive: 0.0,
                dura: s.entre(0.8, 1.5),
                peso: 420.0,
            });
        }
    }

    /// Al salir del mar y al meterse, salpican.
    fn chorrear(&mut self, k: usize) {
        let (x, fuera) = self.rey(k);
        if !(0.02..0.96).contains(&fuera) || self.suerte.otra() > 0.5 {
            return;
        }
        let x = x + self.suerte.entre(-0.55, 0.55) * self.talla();
        let y = self.ola(x) - 2.0;
        let s = &mut self.suerte;
        self.gotas.push(Gota {
            en: [x, y],
            va: [s.entre(-60.0, 60.0), s.entre(-190.0, -70.0)],
            tono: TONOS[k],
            vive: 0.0,
            dura: 0.6,
            peso: 520.0,
        });
    }

    /// Mueve una gota. Devuelve si sigue.
    fn mover(&self, g: &mut Gota) -> bool {
        g.vive += PASO;
        let roce = (-(2.6 * (-g.vive * 1.5).exp() + 0.5) * PASO).exp();
        g.va = [g.va[0] * roce, g.va[1] * roce + g.peso * PASO];
        let antes = g.en;
        g.en = [g.en[0] + g.va[0] * PASO, g.en[1] + g.va[1] * PASO];
        // Las que caen sobre el cristal botan y resbalan hacia el lado que tienen más cerca.
        if let Some([x, y, w, _]) = self.cielo.cristal {
            let encima = g.en[0] > x && g.en[0] < x + w;
            if encima && antes[1] <= y - 1.0 && g.en[1] > y - 1.5 && g.va[1] > 0.0 {
                let lado = if g.en[0] < x + w * 0.5 { -30.0 } else { 30.0 };
                g.en[1] = y - 1.5;
                g.va = [g.va[0] + lado, -g.va[1] * 0.3];
            }
        }
        g.vive < g.dura && g.en[1] < self.cielo.mar + 5.0
    }

    fn dejar(&mut self, en: [f32; 2], tono: f32, fuerza: f32, cae: f32) {
        let tono = tono.clamp(0.0, 1.0);
        manchar(
            &mut self.estela,
            self.celdas,
            self.cielo.lado,
            en,
            (tono, fuerza),
            cae,
        );
    }

    /// La imagen de ahora: rojo, cuánto hay; verde, de qué parte del amanecer; el azul no dice nada.
    #[must_use]
    pub fn imagen(&self) -> Vec<u8> {
        let mut todo = self.estela.clone();
        let (celdas, lado, t) = (self.celdas, self.cielo.lado, self.t);
        self.fondo(&mut todo);
        if t > SALE && !self.estallada {
            let nace = suave(0.0, 0.3, t - SALE);
            let llega = 0.62 + 0.38 * suave(ARRIBA - 0.3, ARRIBA + 0.3, t);
            let crece = 1.0 + 0.5 * suave(ESTALLA - 0.35, ESTALLA, t);
            self.lucero(&mut todo, self.estrella(t), nace * llega * crece);
        }
        for g in &self.gotas {
            let queda = (1.0 - g.vive / g.dura).max(0.0).powf(0.8);
            let tono = g.tono.clamp(0.0, 1.0);
            manchar(&mut todo, celdas, lado, g.en, (tono, 1.5 * queda), GOTA);
        }
        for k in (0..3).rev() {
            self.pintar_rey(&mut todo, k);
        }
        for (k, tono) in TONOS.into_iter().enumerate() {
            if let Some(en) = self.regalo(k) {
                self.pintar_regalo(&mut todo, en, tono);
            }
        }
        // Lo que quede al final se funde con el mar.
        let queda = ((DURA - t) / 0.5).clamp(0.0, 1.0);
        let mut imagen = Vec::with_capacity(todo.len() * 4);
        for [cuanto, tono] in todo {
            if cuanto <= 0.01 {
                imagen.extend([0, 0, 0, u8::MAX]);
                continue;
            }
            let de_byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            imagen.extend([
                de_byte(cuanto * queda / TOPE),
                de_byte(tono / cuanto),
                0,
                u8::MAX,
            ]);
        }
        imagen
    }

    /// Las estrellas del fondo se encienden al paso de la grande.
    fn fondo(&self, todo: &mut [[f32; 2]]) {
        let ([x, _, w, _], t) = (self.cielo.panel, self.t);
        let se_van = 1.0 - suave(DURA - 1.6, DURA - 0.7, t);
        for a in &self.astros {
            let sale = SALE + 0.4 + 1.7 * (a.en[0] - x) / w + 0.5 * a.azar;
            let titila = 0.55 + 0.45 * (t * (1.5 + 2.0 * a.talla) + a.azar * 40.0).sin();
            let fuerza = 1.3 * suave(0.0, 0.5, t - sale) * se_van * titila;
            let cae = match a.talla {
                r if r > 0.86 => 1.1,
                r if r > 0.6 => 2.6,
                _ => 4.8,
            };
            let que = (0.30 + 0.6 * a.azar, fuerza);
            manchar(todo, self.celdas, self.cielo.lado, a.en, que, cae);
        }
    }

    /// Las celdas que hay en una caja de la ventana, con el centro de cada una.
    fn celdas_de(&self, [x0, y0, x1, y1]: [f32; 4]) -> impl Iterator<Item = (usize, [f32; 2])> {
        let ([ancho, alto], lado) = (self.celdas, self.cielo.lado);
        let en = |v: f32, tope: usize| ((v / lado).max(0.0) as usize).min(tope);
        let columnas = en(x0, ancho)..en(x1 + lado, ancho);
        (en(y0, alto)..en(y1 + lado, alto)).flat_map(move |fila| {
            columnas.clone().map(move |columna| {
                let centro = [columna as f32 + 0.5, fila as f32 + 0.5].map(|v| v * lado);
                (fila * ancho + columna, centro)
            })
        })
    }

    /// La estrella: ocho puntas, las cuatro de la cruz más largas.
    fn lucero(&self, todo: &mut [[f32; 2]], [x, y]: [f32; 2], fuerza: f32) {
        let late = 1.0 + 0.10 * (self.t * 5.0).sin();
        let r = (self.cielo.panel[2] * 0.055).clamp(30.0, 54.0) * fuerza * late;
        let m = r * 1.7;
        for (i, [px, py]) in self.celdas_de([x - m, y - m, x + m, y + m]) {
            let (d, a) = ((px - x).hypot(py - y), (py - y).atan2(px - x));
            let punta = |giro: f32, largo: f32, fina: f32| {
                let eje = ((a + giro) / (PI * 0.5)).round() * PI * 0.5 - giro;
                let (al, aparte) = (d * (a - eje).cos(), (d * (a - eje).sin()).abs());
                if al >= largo {
                    return 0.0;
                }
                (1.0 - aparte / (fina * (1.0 - al / largo).max(0.02))).clamp(0.0, 1.0)
            };
            let hay = (1.7 * (1.0 - d / (r * 0.34)))
                .max(1.6 * punta(0.0, r * 1.5, r * 0.20))
                .max(1.25 * punta(PI * 0.25, r * 0.80, r * 0.17))
                .min(TOPE);
            if hay > 0.02 && hay > todo[i][0] {
                let tono = 0.02 + 0.22 * (d / (r * 1.4)).min(1.0);
                todo[i] = [hay, hay * tono];
            }
        }
    }

    /// El camello, la manta y el rey, cada uno por encima del anterior y con su borde. Lo que está bajo el agua no se ve.
    fn pintar_rey(&self, todo: &mut [[f32; 2]], k: usize) {
        let (x, fuera) = self.rey(k);
        if fuera <= 0.01 {
            return;
        }
        let (u, tono) = (self.talla(), TONOS[k]);
        let (atras, delante) = (self.ola(x - 0.3 * u), self.ola(x + 0.3 * u));
        let suelo = (atras + delante) * 0.5 + 4.0 + (1.0 - fuera) * 1.95 * u;
        let cuesta = (delante - atras) / u;
        let anda = self.t * TAU * self.prisa() / (0.80 * u) + k as f32 * 1.7;
        let (camello, manta, rey) = (camello(anda, k), manta(anda), rey(anda, k));
        let caja = [
            x - 0.95 * u,
            suelo - 1.95 * u,
            x + 0.95 * u,
            suelo + 0.2 * u,
        ];
        let celda = self.cielo.lado / u;
        for (i, [px, py]) in self.celdas_de(caja) {
            if py > self.ola(px) - 1.0 {
                continue;
            }
            let q = [(px - x) / u, (suelo + cuesta * (px - x) - py) / u];
            // En celdas: por debajo de cero, dentro.
            let d =
                |piezas: &[Hueso]| piezas.iter().map(|p| lejos(q, *p)).fold(9.0, f32::min) / celda;
            let (dc, dm, dr) = (d(&camello), d(&manta), d(&rey));
            let con_borde = |d: f32, lleno: f32| {
                let borde = (1.0 - ((d + 0.35) / 0.85).abs()).max(0.0);
                if d < -1.05 {
                    lleno
                } else {
                    lleno + (1.42 - lleno) * borde
                }
            };
            let que = if dr < 0.5 {
                Some((con_borde(dr, 0.62), tono - 0.05))
            } else if dr < 1.3 {
                // Un hueco alrededor: se separa de lo que tiene detrás.
                Some((0.0, tono))
            } else if dm < 0.4 && dc < 2.0 {
                let ribete = dm > -0.6;
                Some((if ribete { 1.35 } else { 0.42 }, tono - 0.16))
            } else if dc < 0.5 {
                Some((con_borde(dc, 0.34), tono))
            } else if dc < 1.4 {
                Some((0.0, tono))
            } else {
                None
            };
            if let Some((hay, tono)) = que {
                todo[i] = [hay, hay * tono.clamp(0.0, 1.0)];
            }
        }
    }

    /// Una caja con su tapa y su lazo, celda a celda.
    fn pintar_regalo(&self, todo: &mut [[f32; 2]], en: [f32; 2], tono: f32) {
        let ([ancho, alto], lado) = (self.celdas, self.cielo.lado);
        let m = (self.talla_del_regalo() / lado).round() as i32;
        let centro = en.map(|v| (v / lado) as i32);
        for dy in -m - 2..=m {
            for dx in -m..=m {
                let (x, y, a) = (centro[0] + dx, centro[1] + dy, dx.abs());
                if x < 0 || y < 0 || x >= ancho as i32 || y >= alto as i32 {
                    continue;
                }
                let lazo = matches!((dy + m, a), (0, 0 | 1) | (-1, 1 | 3) | (-2, 2));
                let canto = a == m || dy == m || dy == 1 - m || dy == 2 - m;
                let que = match (lazo, dy > -m) {
                    (true, _) => (1.45, LAZO),
                    (_, false) => continue,
                    _ if a == 0 => (1.45, LAZO),
                    _ if canto => (1.45, tono),
                    _ => (0.30, tono),
                };
                todo[y as usize * ancho + x as usize] = [que.0, que.0 * que.1];
            }
        }
    }
}

/// Dónde van las del fondo: por encima del buscador, y no delante de ella ni de lo que se lee debajo.
fn del_fondo(cielo: &Cielo, suerte: &mut Suerte) -> Vec<Astro> {
    let [x, y, w, _] = cielo.panel;
    let hasta = cielo.cristal.map_or(cielo.mar - 120.0, |c| c[1]) - 24.0;
    let cuantas = (w * (hasta - y).max(0.0) / 3600.0) as usize;
    let mut van = Vec::with_capacity(cuantas);
    for _ in 0..cuantas * 4 {
        if van.len() >= cuantas {
            break;
        }
        let en = [
            suerte.entre(x + 14.0, x + w - 14.0),
            suerte.entre(y + 12.0, hasta),
        ];
        let junto_a_ella = cielo.ella.is_some_and(|[ex, ey, ew, eh]| {
            (ex - 30.0..ex + ew + 30.0).contains(&en[0])
                && (ey - 20.0..ey + eh + 90.0).contains(&en[1])
        });
        if !junto_a_ella {
            van.push(Astro {
                en,
                azar: suerte.otra(),
                talla: suerte.otra(),
            });
        }
    }
    van
}

/// Lo que sube y baja al andar.
fn bote(anda: f32) -> f32 {
    0.018 * (2.0 * anda).sin()
}

fn camello(anda: f32, k: usize) -> Vec<Hueso> {
    let b = bote(anda);
    let c = 0.035 * (anda + 0.6).sin();
    // Cada uno lleva el cuello a su manera.
    let erguido = [0.0, 0.05, -0.05][k];
    let (hx, hy) = (0.555 - erguido * 0.6 + c * 0.3, 0.98 + erguido + b + c);
    let mut van: Vec<Hueso> = vec![
        ([-0.27, 0.66 + b], [0.20, 0.66 + b], 0.165, 0.150),
        ([-0.05, 0.78 + b], [-0.05, 0.80 + b], 0.14, 0.12),
        ([0.24, 0.62 + b], [0.45, 0.64 + b], 0.11, 0.080),
        ([0.45, 0.64 + b], [hx, hy], 0.080, 0.056),
        ([hx, hy + 0.035], [hx + 0.18, hy - 0.015], 0.062, 0.043),
        (
            [hx - 0.025, hy + 0.08],
            [hx - 0.045, hy + 0.135],
            0.022,
            0.012,
        ),
        (
            [-0.42, 0.70 + b],
            [-0.50, 0.46 + 0.03 * anda.sin()],
            0.022,
            0.030,
        ),
    ];
    // Anda como los camellos: las dos patas del mismo lado a la vez.
    for (cadera, f) in [(-0.30, 0.0), (0.17, 0.35), (-0.24, PI), (0.23, PI + 0.35)] {
        let (s, alza) = ((anda + f).sin(), 0.10 * (anda + f).cos().max(0.0));
        let pie = cadera + 0.20 * s;
        let rodilla = [cadera + 0.10 * s + 0.03 + 0.25 * alza, 0.31 + 0.5 * alza];
        van.push(([cadera, 0.60 + b], rodilla, 0.070, 0.042));
        van.push((rodilla, [pie, alza + 0.03], 0.040, 0.030));
        van.push((
            [pie - 0.01, alza + 0.022],
            [pie + 0.045, alza + 0.022],
            0.026,
            0.024,
        ));
    }
    if k == 1 {
        // El segundo lleva los fardos.
        van.push(([-0.36, 0.86 + b], [-0.30, 0.90 + b], 0.095, 0.085));
    }
    van
}

fn manta(anda: f32) -> [Hueso; 3] {
    let b = bote(anda);
    [
        ([-0.17, 0.80 + b], [-0.19, 0.56 + b], 0.05, 0.05),
        ([-0.06, 0.82 + b], [-0.06, 0.55 + b], 0.07, 0.07),
        ([0.05, 0.80 + b], [0.07, 0.56 + b], 0.05, 0.05),
    ]
}

/// Se conocen por la silueta: el primero, corona alta y barba larga; el segundo, turbante con pluma y una capa que vuela;
/// el tercero, derecho, con un farol en lo alto de un palo.
fn rey(anda: f32, k: usize) -> Vec<Hueso> {
    let y = 0.90 + bote(anda);
    let vuela = 0.03 * (anda * 0.5).sin();
    let mut van: Vec<Hueso> = vec![
        ([-0.04, y], [-0.03, y + 0.27], 0.120, 0.080),
        ([-0.02, y + 0.43], [-0.02, y + 0.44], 0.082, 0.080),
        // La pierna, por delante de la manta.
        ([-0.02, y - 0.02], [0.09, y - 0.22], 0.060, 0.040),
    ];
    let t = y + 0.50;
    match k {
        0 => {
            for x in [-0.095, -0.02, 0.055] {
                let abre = (x + 0.02) * 0.40;
                van.push(([x, t - 0.01], [x + abre, t + 0.15], 0.030, 0.008));
            }
            van.push(([-0.10, t], [0.06, t], 0.030, 0.030));
            // La barba y la capa, que le cae recta.
            van.push(([0.05, y + 0.39], [0.115, y + 0.15], 0.066, 0.020));
            van.push(([-0.10, y + 0.26], [-0.20, y - 0.10], 0.060, 0.095));
            van.push(([0.0, y + 0.20], [0.16, y + 0.10], 0.036, 0.030));
        }
        1 => {
            van.push(([-0.10, t + 0.03], [0.06, t + 0.04], 0.080, 0.070));
            van.push(([-0.03, t + 0.10], [-0.01, t + 0.12], 0.055, 0.045));
            // La pluma se dobla con el aire.
            van.push(([0.02, t + 0.14], [-0.05 - vuela, t + 0.27], 0.018, 0.026));
            van.push((
                [-0.05 - vuela, t + 0.27],
                [-0.13 - vuela, t + 0.28],
                0.026,
                0.008,
            ));
            van.push((
                [-0.09, y + 0.27],
                [-0.40 - vuela, y + 0.10 + vuela],
                0.060,
                0.090,
            ));
            van.push((
                [-0.40 - vuela, y + 0.10 + vuela],
                [-0.66 - vuela, y + 0.16 - vuela],
                0.090,
                0.030,
            ));
            van.push(([0.0, y + 0.22], [0.16, y + 0.18], 0.036, 0.030));
        }
        _ => {
            // Un gorro bajo y redondo, y el farol delante, abriendo camino.
            van.push(([-0.075, t + 0.005], [0.035, t + 0.005], 0.050, 0.050));
            van.push(([-0.02, t + 0.055], [-0.02, t + 0.075], 0.020, 0.012));
            van.push((
                [-0.09, y + 0.27],
                [-0.26 - vuela, y - 0.04 + vuela],
                0.060,
                0.110,
            ));
            van.push(([0.0, y + 0.22], [0.23, y + 0.20], 0.036, 0.030));
            let punta = [0.29 + vuela * 0.5, y + 0.74];
            van.push(([0.22, y - 0.02], punta, 0.016, 0.014));
            van.push((punta, [punta[0] + 0.09, punta[1] + 0.01], 0.014, 0.012));
            let cuelga = [punta[0] + 0.10 + vuela * 0.6, punta[1] - 0.11];
            van.push((cuelga, [cuelga[0], cuelga[1] - 0.05], 0.052, 0.052));
        }
    }
    van
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn cielo(ancho: f32) -> Cielo {
        let panel = if ancho > 700.0 { 232.0 } else { 0.0 };
        let w = ancho - panel - 8.0;
        Cielo {
            ventana: [ancho, 800.0],
            panel: [panel, 56.0, w, 736.0],
            mar: 736.0,
            cristal: Some([panel + w * 0.1, 483.0, w * 0.8, 102.0]),
            ella: Some([panel + w * 0.42, 272.0, 172.0, 150.0]),
            lado: 3.5,
        }
    }

    fn a(ancho: f32, segundo: f32) -> Reyes {
        let mut r = Reyes::nuevos(cielo(ancho));
        while r.t < segundo {
            r.avanzar(1.0 / 60.0);
        }
        r
    }

    /// Las celdas encendidas entre dos alturas de la ventana.
    fn encendidas(r: &Reyes, de: f32, hasta: f32) -> usize {
        let ancho = r.celdas()[0];
        let filas = (de / 3.5) as usize..(hasta / 3.5) as usize;
        let imagen = r.imagen();
        filas
            .flat_map(|y| (0..ancho).map(move |x| (y * ancho + x) * 4))
            .filter(|i| imagen[*i] > 40)
            .count()
    }

    #[test]
    fn empieza_y_acaba_sin_nada_en_el_cielo() {
        for ancho in [1280.0, 390.0] {
            assert_eq!(encendidas(&a(ancho, 0.0), 0.0, 800.0), 0);
            let mut r = a(ancho, DURA - 0.02);
            assert!(encendidas(&r, 0.0, 800.0) < 20, "{ancho}");
            r.avanzar(0.05);
            assert!(!r.avanzar(0.0));
        }
    }

    /// Entre el buscador y el agua, sin taparlo ni salirse del panel.
    #[test]
    fn los_tres_pasan_por_debajo_del_buscador() {
        for ancho in [1280.0, 390.0, 2200.0] {
            let c = cielo(ancho);
            let mut vistos = [false; 3];
            let mut r = Reyes::nuevos(c);
            while r.avanzar(0.1) {
                for (k, visto) in vistos.iter_mut().enumerate() {
                    let (x, fuera) = r.rey(k);
                    *visto |= fuera > 0.99;
                    let u = r.talla();
                    if fuera > 0.05 {
                        assert!(
                            x - u > c.panel[0] - 0.4 * u,
                            "{ancho}: se sale por la izquierda"
                        );
                        assert!(
                            x + 0.7 * u < c.panel[0] + c.panel[2] + 0.4 * u,
                            "{ancho}: por la derecha"
                        );
                    }
                }
            }
            assert_eq!(vistos, [true; 3], "{ancho}: falta alguno");
        }
    }

    #[test]
    fn los_regalos_se_quedan_encima_del_buscador_y_se_abren() {
        for ancho in [1280.0, 390.0] {
            let r = a(ancho, 6.6);
            let [x, y, w, _] = r.cielo.cristal.expect("hay");
            for k in 0..3 {
                let en = r.regalo(k).expect("ha llegado");
                assert!(en[1] < y && en[1] > y - 40.0, "{en:?}");
                assert!(en[0] > x && en[0] < x + w, "{en:?}");
            }
            let r = a(ancho, 8.8);
            assert!((0..3).all(|k| r.regalo(k).is_none()));
        }
    }

    #[test]
    fn a_60_y_a_120_fotogramas_es_lo_mismo() {
        let (mut uno, mut otro) = (Reyes::nuevos(cielo(1280.0)), Reyes::nuevos(cielo(1280.0)));
        for _ in 0..240 {
            uno.avanzar(1.0 / 60.0);
            otro.avanzar(1.0 / 120.0);
            otro.avanzar(1.0 / 120.0);
        }
        assert!((uno.t - otro.t).abs() < 0.01);
        assert_eq!(uno.momento(), otro.momento());
    }

    #[test]
    fn quietos_se_ven_los_tres_con_sus_regalos() {
        let r = Reyes::ya_puestos(cielo(1280.0));
        assert!((0..3).all(|k| r.rey(k).1 > 0.99 && r.regalo(k).is_some()));
        assert!(encendidas(&r, 590.0, 740.0) > 400, "no se ven");
    }
}
