//! Las demás celebraciones, hechas de agua como los fuegos y los Reyes: la nieve de Navidad, los farolillos y el dragón del
//! Año Nuevo lunar, las hogueras de San Juan y la tarta de un cumpleaños. Todas nacen del mar y acaban siendo mar. Lo que
//! sale es una imagen como la de [`crate::fuegos`].
//!
//! No depende del reloj ni de la suerte: a la misma ventana y al mismo segundo, el mismo dibujo.

use std::f32::consts::{PI, TAU};

use crate::fuegos::{Cielo, PASO, Suerte, TOPE, manchar};

/// Lo que tarda en apagarse lo que deja una gota al pasar.
const ESTELA: f32 = 0.30;
/// Lo deprisa que se apaga una mancha hacia los lados.
const GOTA: f32 = 2.0;
const GORDA: f32 = 0.55;
/// De aquí en adelante no cabe todo a la vez.
const ESTRECHO: f32 = 640.0;

/// Lo que ocupa el cuerpo del dragón de su camino.
const LARGO: f32 = 0.42;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cual {
    /// Navidad: el mar se evapora, vuelve en copos y cuaja.
    Nieve,
    /// Año Nuevo lunar: suben los farolillos y pasa un dragón detrás de su perla.
    Farolillos,
    /// San Juan: tres hogueras en el agua, y quien las salta.
    Hogueras,
    /// Un cumpleaños: la tarta y los globos.
    Tarta,
}

/// Por dónde va.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Momento {
    /// Algo sale del mar.
    Empieza,
    /// Lo que se viene a ver.
    Pasa,
    /// Lo mejor, y cuando se felicita.
    Culmina,
    /// Vuelve al mar.
    Cae,
    Calma,
}

impl Cual {
    /// Cuándo empieza cada momento, y cuándo acaba todo.
    const fn tiempos(self) -> [f32; 5] {
        match self {
            Self::Nieve => [1.2, 5.2, 8.0, 9.6, 10.4],
            Self::Farolillos => [2.2, 7.4, 8.9, 10.2, 11.0],
            Self::Hogueras => [1.6, 6.4, 8.0, 9.6, 10.4],
            Self::Tarta => [1.9, 5.2, 6.6, 8.6, 9.4],
        }
    }

    /// Lo que dura.
    #[must_use]
    pub const fn dura(self) -> f32 {
        self.tiempos()[4]
    }
}

#[derive(Clone, Copy, Debug)]
struct Gota {
    en: [f32; 2],
    va: [f32; 2],
    tono: f32,
    vive: f32,
    dura: f32,
    peso: f32,
    /// Lo gorda que se ve.
    cae: f32,
}

/// Un copo: cuándo empieza a caer y desde dónde, lo deprisa que va y lo que mide. Los pequeños son un punto. De una
/// estrella, `prisa` es a qué altura está.
#[derive(Clone, Copy, Debug)]
struct Copo {
    sale: f32,
    x: f32,
    prisa: f32,
    talla: f32,
    azar: f32,
    /// Ya ha cuajado.
    puesto: bool,
}

/// Lo que sube del mar y se queda flotando: un farolillo o un globo.
#[derive(Clone, Copy, Debug)]
struct Flota {
    sale: f32,
    de: f32,
    a: [f32; 2],
    tono: f32,
    talla: f32,
    azar: f32,
    /// Cuándo revienta, si revienta.
    estalla: f32,
    estallado: bool,
}

/// Una celebración en marcha.
pub struct Festejo {
    cual: Cual,
    cielo: Cielo,
    t: f32,
    resto: f32,
    celdas: [usize; 2],
    estela: Vec<[f32; 2]>,
    gotas: Vec<Gota>,
    copos: Vec<Copo>,
    flotan: Vec<Flota>,
    /// Lo que ha cuajado encima del cristal y en la cresta del agua, por columnas de la imagen y en puntos.
    cuaja: [Vec<f32>; 2],
    suerte: Suerte,
    culminado: bool,
}

fn suave(a: f32, b: f32, x: f32) -> f32 {
    let v = ((x - a) / (b - a)).clamp(0.0, 1.0);
    v * v * (3.0 - 2.0 * v)
}

/// Sale pasándose un poco, y vuelve a su sitio.
fn salta(a: f32, b: f32, x: f32) -> f32 {
    let v = ((x - a) / (b - a)).clamp(0.0, 1.0) - 1.0;
    1.0 + v * v * (2.7 * v + 1.7)
}

/// Lo lejos que queda `p` de un trozo recto, con un grosor en cada extremo. Por dentro, menos que cero.
fn trozo(p: [f32; 2], a: [f32; 2], b: [f32; 2], ra: f32, rb: f32) -> f32 {
    let (v, w) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
    let largo = v[0] * v[0] + v[1] * v[1];
    let u = if largo > 0.0 {
        ((w[0] * v[0] + w[1] * v[1]) / largo).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (w[0] - v[0] * u).hypot(w[1] - v[1] * u) - (ra + (rb - ra) * u)
}

/// Con el filo encendido y el interior a medias, como lo demás que sale del mar. `d`, en celdas.
fn con_borde(d: f32, lleno: f32) -> f32 {
    let borde = (1.0 - ((d + 0.35) / 0.85).abs()).max(0.0);
    if d > 0.5 {
        0.0
    } else {
        lleno + (1.45 - lleno) * borde
    }
}

/// El filo de la cresta del dragón: por dentro lleva más aire.
fn diente_de_fuera(alto: f32, r: f32, diente: f32, lado: f32) -> bool {
    alto > r + diente - 1.2 * lado
}

impl Festejo {
    #[must_use]
    pub fn nuevo(cielo: Cielo, cual: Cual) -> Self {
        let lado = cielo.lado.max(1.0);
        let celdas = cielo
            .ventana
            .map(|v| (v / lado).ceil().clamp(1.0, 2048.0) as usize);
        let cielo = Cielo { lado, ..cielo };
        let mut suerte = Suerte(0x2f6b_91d3);
        let (copos, flotan) = match cual {
            Cual::Nieve => (copos(&cielo, &mut suerte), vec![]),
            Cual::Farolillos => (vec![], flotan(&cielo, &mut suerte, false)),
            Cual::Tarta => (vec![], flotan(&cielo, &mut suerte, true)),
            Cual::Hogueras => (astros(&cielo, &mut suerte), vec![]),
        };
        Self {
            cual,
            cielo,
            t: 0.0,
            resto: 0.0,
            celdas,
            estela: vec![[0.0; 2]; celdas[0] * celdas[1]],
            gotas: Vec::new(),
            copos,
            flotan,
            cuaja: [vec![0.0; celdas[0]], vec![0.0; celdas[0]]],
            suerte,
            culminado: false,
        }
    }

    /// Cuántos puntos tiene la imagen, a lo ancho y a lo alto.
    #[must_use]
    pub fn celdas(&self) -> [usize; 2] {
        self.celdas
    }

    #[must_use]
    pub fn momento(&self) -> Momento {
        let [pasa, culmina, cae, calma, _] = self.cual.tiempos();
        match self.t {
            t if t < pasa => Momento::Empieza,
            t if t < culmina => Momento::Pasa,
            t if t < cae => Momento::Culmina,
            t if t < calma => Momento::Cae,
            _ => Momento::Calma,
        }
    }

    /// Hacia dónde se mira ahora, en la ventana.
    #[must_use]
    pub fn mira(&self) -> Option<[f32; 2]> {
        let [x, y, w, _] = self.cielo.panel;
        match (self.cual, self.momento()) {
            (_, Momento::Calma) => None,
            (Cual::Farolillos, Momento::Pasa) => Some(self.camino(self.cabeza())),
            (Cual::Farolillos, _) => Some([x + w * 0.5, y + 60.0]),
            // Sigue un copo, y luego otro.
            (Cual::Nieve, Momento::Empieza | Momento::Pasa) => {
                let u = (self.t / 2.4).fract();
                let lado = if ((self.t / 2.4) as u32).is_multiple_of(2) {
                    0.72
                } else {
                    0.24
                };
                Some([x + w * lado, y + 40.0 + u * (self.cielo.mar - y) * 0.6])
            }
            (Cual::Nieve, _) => Some(self.sitio_del_muneco()),
            (Cual::Hogueras, Momento::Pasa) => {
                let k = self.quien_salta().map_or(1, |(k, _)| k);
                Some([self.hoguera(k), self.cielo.mar - self.talla()])
            }
            (Cual::Hogueras, _) => Some([x + w * 0.5, self.cielo.mar]),
            (Cual::Tarta, _) => Some([x + w * 0.5, self.cielo.mar - self.talla()]),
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
        self.t < self.cual.dura()
    }

    fn estrecho(&self) -> bool {
        self.cielo.panel[2] < ESTRECHO
    }

    /// La altura del agua en `x`.
    fn ola(&self, x: f32) -> f32 {
        self.cielo.mar
            + 6.0 * (x / 95.0 - self.t * 1.3).sin()
            + 3.0 * (x / 41.0 + self.t * 2.1).sin()
    }

    /// Lo que cabe de alto entre el buscador y el agua.
    fn talla(&self) -> f32 {
        let hay = self
            .cielo
            .cristal
            .map_or(150.0, |[_, y, _, h]| self.cielo.mar - y - h);
        (hay * 0.86).clamp(64.0, 128.0)
    }

    /// El tono que le toca a un sitio: el del amanecer que cruza el mar de lado a lado.
    fn amanecer(&self, x: f32) -> f32 {
        let [px, _, w, _] = self.cielo.panel;
        ((x - px) / w).clamp(0.0, 1.0)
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
        match self.cual {
            Cual::Nieve => self.nevar(),
            Cual::Farolillos => self.volar(),
            Cual::Hogueras => self.arder(),
            Cual::Tarta => self.soplar(),
        }
        let mut gotas = std::mem::take(&mut self.gotas);
        gotas.retain_mut(|g| self.mover(g));
        self.gotas = gotas;
        for i in 0..self.gotas.len() {
            let g = self.gotas[i];
            self.dejar(g.en, g.tono, 0.05 * (1.0 - g.vive / g.dura), g.cae);
        }
    }

    /// Mueve una gota. Devuelve si sigue.
    fn mover(&self, g: &mut Gota) -> bool {
        g.vive += PASO;
        let roce = (-(2.2 * (-g.vive * 1.5).exp() + 0.5) * PASO).exp();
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
        let que = (tono.clamp(0.0, 1.0), fuerza);
        manchar(&mut self.estela, self.celdas, self.cielo.lado, en, que, cae);
    }

    /// Un puñado de gotas que salen de un sitio hacia todas partes.
    fn reventar(&mut self, en: [f32; 2], cuantas: usize, fuerza: f32, tono: f32, vario: f32) {
        for i in 0..cuantas {
            let s = &mut self.suerte;
            let a = TAU * i as f32 / cuantas as f32 + s.entre(-0.12, 0.12);
            let f = fuerza * s.otra().powf(0.45);
            self.gotas.push(Gota {
                en,
                va: [a.cos() * f, a.sin() * f],
                tono: tono + s.entre(-vario, vario),
                vive: 0.0,
                dura: s.entre(0.9, 1.9),
                peso: s.entre(170.0, 330.0),
                cae: GOTA,
            });
        }
    }

    // ---- La nieve

    /// Lo que sube al evaporarse, los copos que caen y lo que cuajan.
    fn nevar(&mut self) {
        let [x, _, w, _] = self.cielo.panel;
        if (0.15..1.0).contains(&self.t) {
            for _ in 0..2 {
                let en = self.suerte.entre(x + 8.0, x + w - 8.0);
                let sale = self.ola(en) - 3.0;
                let tono = self.amanecer(en);
                let s = &mut self.suerte;
                self.gotas.push(Gota {
                    en: [en, sale],
                    va: [s.entre(-12.0, 12.0), s.entre(-430.0, -230.0)],
                    tono,
                    vive: 0.0,
                    dura: s.entre(1.0, 1.7),
                    peso: 40.0,
                    cae: 3.2,
                });
            }
        }
        let [_, _, cae, ..] = self.cual.tiempos();
        let (lado, celdas) = (self.cielo.lado, self.celdas[0]);
        for i in 0..self.copos.len() {
            let c = self.copos[i];
            if c.puesto || self.t < c.sale {
                continue;
            }
            let [cx, cy] = self.copo(&c);
            let encima = self
                .cielo
                .cristal
                .filter(|[x, _, w, _]| (*x + 6.0..*x + *w - 6.0).contains(&cx));
            let [px, _, pw, _] = self.cielo.panel;
            if !(px + 2.0..px + pw - 2.0).contains(&cx) {
                self.copos[i].puesto = cy > self.cielo.mar;
                continue;
            }
            let columna = ((cx / lado) as usize).min(celdas - 1);
            let suelo = encima.map_or_else(
                || self.ola(cx) - self.cuaja[1][columna],
                |[_, y, ..]| y - self.cuaja[0][columna],
            );
            if cy < suelo {
                continue;
            }
            self.copos[i].puesto = true;
            // Cuaja repartida: lo que cae en un sitio se extiende un poco.
            let (ancho, sube) = (3 + (c.talla / lado) as usize, 1.5 + 0.16 * c.talla);
            let suya = &mut self.cuaja[usize::from(encima.is_none())];
            let desde = columna.saturating_sub(ancho);
            for (j, alto) in suya.iter_mut().enumerate().skip(desde).take(2 * ancho + 1) {
                let lejos = (j as f32 - columna as f32) / ancho as f32;
                *alto = (*alto + sube * (1.0 - lejos * lejos).max(0.0)).min(13.0);
            }
        }
        if self.t > cae {
            // Se derrite: gotea y vuelve al mar.
            let encima = self.cielo.cristal;
            for (cual, suyos) in self.cuaja.iter_mut().enumerate() {
                for (j, alto) in suyos.iter_mut().enumerate() {
                    if *alto <= 0.0 {
                        continue;
                    }
                    *alto = (*alto - 11.0 * PASO).max(0.0);
                    if cual == 0
                        && self.suerte.otra() < 0.0016
                        && let Some([_, y, ..]) = encima
                    {
                        let x = (j as f32 + 0.5) * lado;
                        let s = &mut self.suerte;
                        self.gotas.push(Gota {
                            en: [x, y - 3.0],
                            va: [s.entre(-50.0, 50.0), s.entre(-90.0, -30.0)],
                            tono: 0.5 + 0.5 * s.otra(),
                            vive: 0.0,
                            dura: 1.4,
                            peso: 420.0,
                            cae: GOTA,
                        });
                    }
                }
            }
        }
    }

    /// Lo que pasa por delante de ella, por detrás: no se le ponen puntos en la cara.
    fn tapa_a_quien_mira(&self, [x, y]: [f32; 2], r: f32) -> bool {
        self.cielo.ella.is_some_and(|[ex, ey, ew, eh]| {
            (ex - r..ex + ew + r).contains(&x) && (ey - r..ey + eh).contains(&y)
        })
    }

    /// Dónde va un copo.
    fn copo(&self, c: &Copo) -> [f32; 2] {
        let lleva = self.t - c.sale;
        let mece = 10.0 + 0.7 * c.talla;
        [
            c.x + mece * (lleva * (0.8 + 0.5 * c.azar) + c.azar * TAU).sin(),
            self.cielo.panel[1] - c.talla + c.prisa * lleva,
        ]
    }

    /// Encima del buscador, donde no hay nada que leer.
    fn sitio_del_muneco(&self) -> [f32; 2] {
        let [x, y, w, _] = self.cielo.panel;
        match self.cielo.cristal {
            Some([cx, cy, cw, _]) => [cx + cw * 0.83, cy],
            None => [x + w * 0.83, y + 240.0],
        }
    }

    fn pintar_nieve(&self, todo: &mut [[f32; 2]]) {
        let lado = self.cielo.lado;
        for c in &self.copos {
            if c.puesto || self.t < c.sale {
                continue;
            }
            let en = self.copo(c);
            if self.tapa_a_quien_mira(en, c.talla) {
                continue;
            }
            let tono = self.amanecer(en[0]);
            if c.talla < 6.0 {
                let gorda = if c.talla > 3.0 { 0.9 } else { 2.6 };
                manchar(todo, self.celdas, lado, en, (tono, 1.35), gorda);
            } else {
                let giro = (self.t - c.sale) * (0.35 + 0.4 * c.azar) + c.azar * TAU;
                self.cristalito(todo, en, c.talla, giro, tono);
            }
        }
        // Lo cuajado: denso, con la cresta encendida.
        for (cual, suyos) in self.cuaja.iter().enumerate() {
            for (j, alto) in suyos.iter().enumerate().filter(|(_, a)| **a > 0.6) {
                let x = (j as f32 + 0.5) * lado;
                let suelo = match self.cielo.cristal {
                    Some([_, y, ..]) if cual == 0 => y,
                    _ => self.ola(x) + 1.0,
                };
                let tono = self.amanecer(x);
                let (de, a) = (((suelo - alto) / lado).round(), (suelo / lado).round());
                for fila in de as i32..a as i32 {
                    let hay = if fila == de as i32 { 1.5 } else { 0.92 };
                    self.poner(todo, j as i32, fila, hay, tono);
                }
            }
        }
        self.pintar_muneco(todo);
    }

    /// Un cristal de seis puntas, con sus ramas.
    fn cristalito(&self, todo: &mut [[f32; 2]], [x, y]: [f32; 2], r: f32, giro: f32, tono: f32) {
        let fina = self.cielo.lado * 0.66;
        for (i, [px, py]) in self.celdas_de([x - r, y - r, x + r, y + r]) {
            let (dx, dy) = (px - x, py - y);
            let (d, a) = (dx.hypot(dy), dy.atan2(dx) - giro);
            if d > r {
                continue;
            }
            // Todo se dobla sobre un brazo.
            let a = (a / (PI / 3.0) - (a / (PI / 3.0)).round()) * (PI / 3.0);
            let (al, aparte) = (d * a.cos(), (d * a.sin()).abs());
            let mut lejos = aparte;
            for (donde, largo) in [(0.42, 0.30), (0.68, 0.22)] {
                // Las ramas salen a sesenta grados.
                let q = [al - donde * r, aparte];
                let u = (q[0] * 0.5 + q[1] * 0.866).clamp(0.0, largo * r);
                lejos = lejos.min((q[0] - u * 0.5).hypot(q[1] - u * 0.866));
            }
            let hay = 1.5 * (1.0 - lejos / fina).clamp(0.0, 1.0);
            if hay > todo[i][0] {
                todo[i] = [hay, hay * tono];
            }
        }
    }

    /// El muñeco que se hace solo con lo que ha cuajado: dos bolas, sombrero, zanahoria y brazos.
    fn pintar_muneco(&self, todo: &mut [[f32; 2]]) {
        let [_, culmina, cae, ..] = self.cual.tiempos();
        let k = salta(culmina - 0.6, culmina + 0.3, self.t)
            * (1.0 - suave(cae + 0.1, cae + 1.2, self.t));
        if k <= 0.02 {
            return;
        }
        let [x, suelo] = self.sitio_del_muneco();
        let u = if self.estrecho() { 40.0 } else { 56.0 };
        let caja = [x - u * 1.1, suelo - 2.2 * u, x + u * 1.1, suelo];
        let celda = self.cielo.lado / u;
        let ladea = 0.05 * (self.t * 2.6).sin();
        for (i, [px, py]) in self.celdas_de(caja) {
            let alto = (suelo - py) / (u * k);
            let q = [(px - x) / (u * (0.6 + 0.4 * k)) - ladea * alto, alto];
            let bola = |c: [f32; 2], r: f32| (q[0] - c[0]).hypot(q[1] - c[1]) - r;
            let d = |v: f32| v / celda;
            let ala = trozo(q, [-0.40, 1.50], [0.40, 1.50], 0.045, 0.045);
            let copa = trozo(q, [0.0, 1.56], [0.0, 1.74], 0.235, 0.215);
            let (cabeza, cuerpo) = (bola([0.0, 1.16], 0.36), bola([0.0, 0.46], 0.50));
            let nariz = trozo(q, [0.03, 1.12], [0.34, 1.08], 0.055, 0.01);
            let brazos = trozo(q, [-0.45, 0.62], [-0.92, 0.95], 0.03, 0.02).min(trozo(
                q,
                [0.45, 0.62],
                [0.90, 0.98 + 0.12 * (self.t * 7.0).sin()],
                0.03,
                0.02,
            ));
            let ojos = bola([-0.12, 1.24], 0.035).min(bola([0.13, 1.24], 0.035));
            let botones = bola([0.0, 0.64], 0.03).min(bola([0.0, 0.42], 0.03));
            let que = if d(nariz) < 0.4 {
                (1.5, 0.02)
            } else if d(ala.min(copa)) < 0.5 {
                (1.5, 0.98)
            } else if d(ojos.min(botones)) < 0.35 {
                (0.0, 0.5)
            } else if d(cabeza) < 0.5 {
                (con_borde(d(cabeza), 0.55), 0.62)
            } else if d(cabeza) < 1.2 {
                (0.0, 0.5)
            } else if d(cuerpo) < 0.5 {
                (con_borde(d(cuerpo), 0.55), 0.55)
            } else if d(brazos) < 0.4 {
                (1.35, 0.30)
            } else {
                continue;
            };
            todo[i] = [que.0, que.0 * que.1];
        }
    }

    // ---- Los farolillos y el dragón

    /// Por dónde va la cabeza del dragón en su camino: pasa de 1 porque el cuerpo tiene que acabar de meterse.
    fn cabeza(&self) -> f32 {
        let [pasa, culmina, ..] = self.cual.tiempos();
        (self.t - pasa) / (culmina - pasa) * (1.0 + LARGO)
    }

    /// El camino del dragón: sale del mar por la izquierda, sube, da la vuelta por encima de ella y se mete por la derecha.
    fn camino(&self, u: f32) -> [f32; 2] {
        const PASA_POR: [[f32; 2]; 9] = [
            [0.02, 1.10],
            [0.08, 0.62],
            [0.22, 0.22],
            [0.42, 0.10],
            [0.60, 0.20],
            [0.74, 0.40],
            [0.88, 0.30],
            [0.95, 0.62],
            [0.99, 1.15],
        ];
        let [x, y, w, _] = self.cielo.panel;
        let v = u.clamp(0.0, 1.0) * (PASA_POR.len() - 1) as f32;
        let i = (v as usize).min(PASA_POR.len() - 2);
        let s = v - i as f32;
        let de =
            |k: isize| PASA_POR[(i as isize + k).clamp(0, PASA_POR.len() as isize - 1) as usize];
        let [a, b, c, d] = [de(-1), de(0), de(1), de(2)];
        let curva = |j: usize| {
            0.5 * (2.0 * b[j]
                + (c[j] - a[j]) * s
                + (2.0 * a[j] - 5.0 * b[j] + 4.0 * c[j] - d[j]) * s * s
                + (3.0 * b[j] - a[j] - 3.0 * c[j] + d[j]) * s * s * s)
        };
        // Ondea al nadar por el aire.
        let ondea = 9.0 * (u * 26.0 - self.t * 3.0).sin();
        [
            x + w * curva(0),
            y + (self.cielo.mar - y) * curva(1) + ondea,
        ]
    }

    /// Lo que mide de ancho el cuerpo del dragón.
    fn grueso(&self) -> f32 {
        if self.estrecho() { 11.0 } else { 17.0 }
    }

    /// Dónde está la perla que persigue.
    fn perla(&self) -> [f32; 2] {
        let [_, culmina, ..] = self.cual.tiempos();
        let [cx, _] = self.centro();
        let arriba = [cx, self.cielo.panel[1] + 70.0];
        // Al final se le escapa y se queda encima de quien mira.
        let u = self.cabeza() + 0.075;
        let suya = self.camino(u.clamp(0.0, 0.80));
        let e = suave(culmina - 1.9, culmina - 0.2, self.t);
        [0, 1].map(|i| suya[i] + (arriba[i] - suya[i]) * e)
    }

    /// El centro de lo que se mira.
    fn centro(&self) -> [f32; 2] {
        let [x, y, w, _] = self.cielo.panel;
        let ella = self.cielo.ella;
        ella.map_or([x + w * 0.5, y + 180.0], |[ex, ey, ew, eh]| {
            [ex + ew * 0.5, ey + eh * 0.5]
        })
    }

    fn volar(&mut self) {
        let [_, culmina, cae, ..] = self.cual.tiempos();
        let (en, antes) = (self.perla(), self.cabeza());
        if (0.0..1.0).contains(&antes) && self.suerte.otra() < 0.4 {
            let s = &mut self.suerte;
            self.gotas.push(Gota {
                en: [en[0] + s.entre(-4.0, 4.0), en[1] + s.entre(-4.0, 4.0)],
                va: [s.entre(-30.0, 30.0), s.entre(-30.0, 30.0)],
                tono: 0.05 + 0.2 * s.otra(),
                vive: 0.0,
                dura: s.entre(0.4, 0.9),
                peso: 40.0,
                cae: GOTA,
            });
        }
        if self.t > culmina + 0.45 && !self.culminado {
            self.culminado = true;
            let fuerza = (self.cielo.panel[2] * 0.95).clamp(320.0, 980.0);
            self.reventar(en, 420, fuerza, 0.12, 0.12);
            self.reventar(en, 160, fuerza * 0.5, 0.75, 0.2);
        }
        // Al soltarse los farolillos, cada uno deja caer unas chispas.
        if self.t > cae && self.suerte.otra() < 0.10 {
            let k = (self.suerte.otra() * self.flotan.len() as f32) as usize;
            if let Some(f) = self.flotan.get(k).copied() {
                let en = self.flotante(&f);
                self.reventar(en, 5, 60.0, f.tono, 0.05);
            }
        }
    }

    /// Dónde está un farolillo o un globo.
    fn flotante(&self, f: &Flota) -> [f32; 2] {
        let lleva = self.t - f.sale;
        let u = (lleva / 2.6).clamp(0.0, 1.0);
        let e = 1.0 - (1.0 - u).powf(2.2);
        let de = [f.de, self.cielo.mar + 2.0 * f.talla];
        let mece = [
            7.0 * (lleva * 0.9 + f.azar * TAU).sin(),
            4.0 * (lleva * 1.3 + f.azar * 9.0).sin(),
        ];
        let [_, _, cae, ..] = self.cual.tiempos();
        // Al acabar, los farolillos siguen subiendo.
        let sueltos = if self.cual == Cual::Farolillos {
            suave(0.0, 1.8, self.t - cae - 0.35 * f.azar) * (self.cielo.mar * 0.8)
        } else {
            0.0
        };
        [
            de[0] + (f.a[0] - de[0]) * e + mece[0],
            de[1] + (f.a[1] - de[1]) * e + mece[1] - sueltos,
        ]
    }

    /// Un farolillo: más ancho que alto, con sus costillas, el gancho del que cuelga y el fleco suelto debajo.
    fn pintar_farolillo(&self, todo: &mut [[f32; 2]], f: &Flota) {
        /// La mitad de lo que mide a lo ancho y a lo alto.
        const MIDE: [f32; 2] = [1.36, 0.84];
        let [x, y] = self.flotante(f);
        let r = f.talla;
        let ladea = 0.10 * ((self.t - f.sale) * 0.9 + f.azar * TAU).cos();
        let late = 0.34 + 0.12 * (self.t * 5.0 + f.azar * 30.0).sin();
        let celda = self.cielo.lado / r;
        for (i, [px, py]) in self.celdas_de([x - 1.7 * r, y - 1.8 * r, x + 1.7 * r, y + 2.3 * r]) {
            if py > self.ola(px) - 1.0 {
                continue;
            }
            let q = [(px - x) / r + ladea * (py - y) / r, (py - y) / r];
            let cuerpo = ((q[0] / MIDE[0]).hypot(q[1] / MIDE[1]) - 1.0) * MIDE[1] / celda;
            let tapas = (q[0].abs() - 0.52).max((q[1].abs() - 0.92).abs() - 0.07) / celda;
            let gancho = trozo(q, [0.0, -1.02], [0.0, -1.36], 0.0, 0.0)
                .min(((q[0] - 0.14).hypot(q[1] + 1.42) - 0.16).abs())
                / celda;
            // Tres hilos, con un hueco entre ellos y el cuerpo.
            let hebra = (q[0] - 0.32 * (q[0] / 0.32).round().clamp(-1.0, 1.0)).abs();
            let fleco = hebra.max(1.34 - q[1]).max(q[1] - 2.05) / celda;
            let que = if tapas < 0.5 {
                (1.4, 0.36)
            } else if cuerpo < 0.5 {
                // Las costillas se juntan hacia los lados: es redondo.
                let medio = (1.0 - (q[1] / MIDE[1]).powi(2)).max(0.05).sqrt();
                let redondo = (q[0] / (MIDE[0] * medio)).clamp(-1.0, 1.0).asin();
                let costilla = (redondo * 1.6 - (redondo * 1.6).round()).abs();
                let raya = costilla * MIDE[0] * medio / 1.6 < 0.5 * celda;
                (con_borde(cuerpo, if raya { 1.25 } else { late }), f.tono)
            } else if gancho < 0.45 || fleco < 0.5 {
                (1.2, 0.36)
            } else {
                continue;
            };
            todo[i] = [que.0, que.0 * que.1];
        }
    }

    /// El dragón, de la cola a la cabeza: cada tramo tapa al de detrás.
    fn pintar_dragon(&self, todo: &mut [[f32; 2]]) {
        const TRAMOS: usize = 260;
        let cabeza = self.cabeza();
        if !(0.0..1.0 + LARGO).contains(&cabeza) {
            return;
        }
        let (g, lado) = (self.grueso(), self.cielo.lado);
        let ancho =
            |s: f32| g * (0.30 + 0.70 * suave(0.0, 0.42, s)) * (1.0 - 0.18 * suave(0.8, 1.0, s));
        for k in 0..TRAMOS {
            // De 0, la punta de la cola, a 1, el cuello.
            let s = k as f32 / (TRAMOS - 1) as f32;
            let u = cabeza - LARGO * (1.0 - s);
            if !(0.0..=1.0).contains(&u) {
                continue;
            }
            let (en, luego) = (self.camino(u), self.camino((u + 0.004).min(1.0)));
            let va = [luego[0] - en[0], luego[1] - en[1]];
            let largo = va[0].hypot(va[1]).max(0.001);
            let (dx, dy) = (va[0] / largo, va[1] / largo);
            // Arriba es el lomo, vaya hacia donde vaya.
            let lomo = if dx >= 0.0 { [dy, -dx] } else { [-dy, dx] };
            let r = ancho(s);
            let tono = 0.52 + 0.44 * s;
            let m = r * 2.0;
            let escama = k % 12 < 6;
            for (i, [px, py]) in self.celdas_de([en[0] - m, en[1] - m, en[0] + m, en[1] + m]) {
                if py > self.ola(px) - 1.0 {
                    continue;
                }
                let q = [px - en[0], py - en[1]];
                let (al, alto) = (q[0] * dx + q[1] * dy, q[0] * lomo[0] + q[1] * lomo[1]);
                if al.abs() > 5.0 {
                    continue;
                }
                let d = (alto.abs() - r) / lado;
                // La cresta, en dientes.
                let diente = r * (0.95 - 0.75 * ((k % 15) as f32 / 14.0));
                let que = if alto > r && alto < r + diente && s > 0.06 {
                    (
                        if diente_de_fuera(alto, r, diente, lado) {
                            1.35
                        } else {
                            0.42
                        },
                        0.06,
                    )
                } else if d < 0.5 {
                    let panza = alto < -0.42 * r;
                    let lleno = match (panza, escama) {
                        (true, _) => 0.10,
                        (_, true) => 0.55,
                        _ => 0.22,
                    };
                    (con_borde(d, lleno), if panza { 0.36 } else { tono })
                } else {
                    continue;
                };
                todo[i] = [que.0, que.0 * que.1];
            }
        }
        if (0.0..=1.0).contains(&cabeza) {
            self.pintar_cabeza(todo, cabeza);
        }
    }

    /// La cabeza: el morro, la quijada que abre y cierra, los cuernos, la melena y los bigotes.
    fn pintar_cabeza(&self, todo: &mut [[f32; 2]], u: f32) {
        let (en, antes) = (self.camino(u), self.camino((u - 0.012).max(0.0)));
        let va = [en[0] - antes[0], en[1] - antes[1]];
        let largo = va[0].hypot(va[1]).max(0.001);
        let (dx, dy) = (va[0] / largo, va[1] / largo);
        let lomo = if dx >= 0.0 { [dy, -dx] } else { [-dy, dx] };
        let g = self.grueso() * 1.55;
        let m = g * 3.4;
        let celda = self.cielo.lado / g;
        let abre = 0.22 + 0.16 * (self.t * 6.0).sin();
        let ondea = 0.25 * (self.t * 7.0).sin();
        for (i, [px, py]) in self.celdas_de([en[0] - m, en[1] - m, en[0] + m, en[1] + m]) {
            if py > self.ola(px) - 1.0 {
                continue;
            }
            let p = [px - en[0], py - en[1]];
            let q = [
                (p[0] * dx + p[1] * dy) / g,
                (p[0] * lomo[0] + p[1] * lomo[1]) / g,
            ];
            let t = |a: [f32; 2], b: [f32; 2], ra: f32, rb: f32| trozo(q, a, b, ra, rb) / celda;
            let craneo = t([0.0, 0.15], [0.75, 0.22], 0.80, 0.62);
            let morro = t([0.8, 0.12], [1.85, 0.14], 0.46, 0.34);
            let nariz = t([1.85, 0.36], [1.92, 0.44], 0.20, 0.16);
            let quijada = t([0.5, -0.45], [1.55, -0.42 - abre], 0.26, 0.17);
            let cuernos = t([0.15, 0.85], [-0.75, 1.70], 0.15, 0.05)
                .min(t([-0.30, 1.28], [-0.95, 1.30], 0.09, 0.04))
                .min(t([0.55, 0.80], [0.05, 1.75], 0.13, 0.05));
            let melena = t([-0.4, 0.7], [-1.7, 1.0 + ondea], 0.34, 0.05)
                .min(t([-0.5, 0.1], [-1.9, 0.1 - ondea], 0.36, 0.05))
                .min(t([-0.3, -0.5], [-1.5, -0.95 + ondea], 0.32, 0.05));
            let bigotes = t([1.75, 0.05], [2.4, -0.55 + ondea], 0.05, 0.04).min(t(
                [2.4, -0.55 + ondea],
                [1.9, -1.3 - ondea],
                0.04,
                0.03,
            ));
            let ojo = (q[0] - 0.62).hypot(q[1] - 0.42) / celda;
            let r = 0.21 / celda;
            let que = if ojo < r * 0.55 {
                (0.0, 0.0)
            } else if ojo < r + 0.5 {
                (1.6, 0.04)
            } else if cuernos < 0.4 {
                (1.5, 0.30)
            } else if morro.min(craneo).min(nariz) < 0.5 {
                (con_borde(morro.min(craneo).min(nariz), 0.32), 0.97)
            } else if quijada < 0.5 {
                (con_borde(quijada, 0.32), 0.90)
            } else if bigotes < 0.35 {
                (1.3, 0.30)
            } else if melena < 0.5 {
                (con_borde(melena, 0.30), 0.08)
            } else if morro.min(craneo).min(quijada) < 1.3 {
                (0.0, 0.0)
            } else {
                continue;
            };
            todo[i] = [que.0, que.0 * que.1];
        }
    }

    fn pintar_perla(&self, todo: &mut [[f32; 2]]) {
        let [pasa, culmina, ..] = self.cual.tiempos();
        if self.culminado || self.t < pasa {
            return;
        }
        let en = self.perla();
        let crece = 1.0 + 0.7 * suave(culmina - 0.3, culmina + 0.45, self.t);
        let r = 0.60 * self.grueso() * crece * suave(0.0, 0.3, self.t - pasa);
        let m = r * 2.6;
        for (i, [px, py]) in self.celdas_de([en[0] - m, en[1] - m, en[0] + m, en[1] + m]) {
            let d = (px - en[0]).hypot(py - en[1]) / r.max(0.1);
            // El resplandor, en anillos que laten.
            let halo =
                0.55 * (1.0 - (d - 1.0) / 1.6) * (0.6 + 0.4 * (d * 5.0 - self.t * 9.0).sin());
            let hay = if d < 1.0 { 1.6 } else { halo };
            if hay > todo[i][0] && py < self.ola(px) - 1.0 {
                todo[i] = [hay, hay * 0.03];
            }
        }
    }

    // ---- Las hogueras

    /// Dónde está cada hoguera. En una ventana estrecha solo cabe una.
    fn hoguera(&self, k: usize) -> f32 {
        let [x, _, w, _] = self.cielo.panel;
        if self.estrecho() {
            return x + w * 0.5;
        }
        x + w * [0.20, 0.50, 0.80][k.min(2)]
    }

    fn cuantas_hogueras(&self) -> usize {
        if self.estrecho() { 1 } else { 3 }
    }

    /// Lo que mide: deja sitio encima para quien la salta, sin que lo tape el buscador.
    fn talla_de_la_hoguera(&self) -> f32 {
        0.54 * self.talla()
    }

    /// Cuánto arde: se enciende una detrás de otra, y las apaga la misma ola.
    fn arde(&self, k: usize) -> f32 {
        let [_, _, cae, ..] = self.cual.tiempos();
        let k = k as f32;
        suave(0.7 + 0.28 * k, 1.8 + 0.28 * k, self.t)
            * (1.0 - suave(cae + 0.22 * k, cae + 0.35 + 0.22 * k, self.t))
    }

    /// Quién está saltando, y por dónde va del salto.
    fn quien_salta(&self) -> Option<(usize, f32)> {
        const DURA: f32 = 1.35;
        let [pasa, ..] = self.cual.tiempos();
        let lleva = self.t - pasa - 0.5;
        let k = (lleva / DURA).floor();
        (0.0..3.0).contains(&k).then(|| {
            let cual = if self.estrecho() { 0 } else { k as usize };
            (cual, lleva / DURA - k)
        })
    }

    fn arder(&mut self) {
        let [_, culmina, cae, ..] = self.cual.tiempos();
        let talla = self.talla();
        for k in 0..self.cuantas_hogueras() {
            let arde = self.arde(k);
            let x = self.hoguera(k);
            let suelo = self.ola(x);
            if arde > 0.05 && self.suerte.otra() < 0.30 * arde {
                // Las chispas suben hasta el cielo.
                let s = &mut self.suerte;
                self.gotas.push(Gota {
                    en: [
                        x + s.entre(-0.22, 0.22) * talla,
                        suelo - s.entre(0.35, 0.80) * talla,
                    ],
                    va: [s.entre(-46.0, 46.0), s.entre(-420.0, -160.0)],
                    tono: 0.02 + 0.24 * s.otra() * s.otra(),
                    vive: 0.0,
                    dura: s.entre(1.4, 3.6),
                    peso: -165.0,
                    cae: 2.8,
                });
            }
            let apaga = self.t - cae - 0.22 * k as f32;
            if (0.0..0.5).contains(&apaga) {
                // La ola las apaga: vapor y gotas.
                for _ in 0..3 {
                    let s = &mut self.suerte;
                    self.gotas.push(Gota {
                        en: [
                            x + s.entre(-0.35, 0.35) * talla,
                            suelo - s.entre(0.0, 0.5) * talla,
                        ],
                        va: [s.entre(-120.0, 120.0), s.entre(-360.0, -90.0)],
                        tono: 0.60 + 0.38 * s.otra(),
                        vive: 0.0,
                        dura: s.entre(0.7, 1.5),
                        peso: 330.0,
                        cae: GOTA,
                    });
                }
            }
        }
        if self.t > culmina && !self.culminado {
            // Las tres a la vez: el salto más alto de la noche.
            self.culminado = true;
            for k in 0..self.cuantas_hogueras() {
                let x = self.hoguera(k);
                let en = [x, self.ola(x) - 0.75 * talla];
                self.reventar(en, 170, 540.0, 0.12, 0.12);
            }
        }
    }

    /// Las llamas, lengua a lengua, y los troncos.
    fn pintar_hoguera(&self, todo: &mut [[f32; 2]], k: usize) {
        let [_, culmina, ..] = self.cual.tiempos();
        let (arde, x, u) = (self.arde(k), self.hoguera(k), self.talla_de_la_hoguera());
        let nace = salta(0.2 + 0.28 * k as f32, 0.9 + 0.28 * k as f32, self.t);
        let hundida = suave(8.5, 9.3, self.t);
        let fuera = nace * (1.0 - hundida);
        if fuera <= 0.02 {
            return;
        }
        let suelo = self.ola(x) + 3.0 + (1.0 - fuera) * 0.5 * u;
        let celda = self.cielo.lado / u;
        let viva = 1.0
            + 0.75
                * suave(culmina - 0.2, culmina + 0.1, self.t)
                * (1.0 - suave(culmina + 0.4, culmina + 1.2, self.t));
        for (i, [px, py]) in self.celdas_de([x - 0.6 * u, suelo - 1.9 * u, x + 0.6 * u, suelo]) {
            if py > self.ola(px) + 2.0 {
                continue;
            }
            let q = [(px - x) / u, (suelo - py) / u];
            let tronco = [(-0.36, 0.30), (0.36, -0.30), (-0.16, 0.14), (0.18, -0.12)]
                .map(|(de, a): (f32, f32)| trozo(q, [de, 0.0], [a * 0.4, 0.36], 0.042, 0.034))
                .into_iter()
                .fold(9.0, f32::min)
                / celda;
            if tronco < 0.5 {
                let hay = con_borde(tronco, 0.4);
                todo[i] = [hay, hay * 0.52];
                continue;
            }
            // Cada lengua sube, se afina y se dobla a su aire.
            let mut calor = 0.0_f32;
            for j in 0..5 {
                let f = j as f32;
                let alto = arde
                    * viva
                    * ([0.70, 0.92, 0.80, 0.55, 0.62][j]
                        + 0.12 * (self.t * (6.1 + f) + f * 2.1 + k as f32).sin());
                let base = [-0.06, 0.03, 0.12, -0.20, 0.23][j];
                let v = (q[1] - 0.10) / alto.max(0.01);
                if !(0.0..1.0).contains(&v) {
                    continue;
                }
                let dobla = 0.09 * v * (self.t * 7.3 - v * 5.0 + f * 1.7 + k as f32).sin();
                let ancho =
                    0.155 * (1.0 - v).powf(0.75) * (0.55 + 1.6 * v * (1.0 - v) + 0.45 * (1.0 - v));
                calor = calor
                    .max(1.0 - (q[0] - base * (1.0 - 0.5 * v) - dobla).abs() / ancho.max(0.004));
            }
            if calor > 0.0 {
                // Por fuera, rojas; por dentro, claras.
                let hay = if calor < 0.32 {
                    1.5
                } else {
                    0.55 + 0.6 * calor
                };
                let tono = 0.01 + 0.17 * (calor - 0.32).max(0.0);
                todo[i] = [hay, hay * tono];
            }
        }
    }

    /// Quien salta: corre, encoge las piernas encima del fuego y cae al otro lado.
    fn pintar_salto(&self, todo: &mut [[f32; 2]]) {
        let Some((k, v)) = self.quien_salta() else {
            return;
        };
        let (x, u) = (self.hoguera(k), self.talla());
        // Uno hacia cada lado.
        let hacia = if k == 1 { -1.0 } else { 1.0 };
        let a = 0.46 * u;
        let s = (v - 0.5) * 2.0;
        let vuela = (1.0 - s * s).max(0.0);
        // `en` es la cadera.
        let en = [
            x + hacia * s * 0.92 * u,
            self.ola(x) - 0.12 * u - vuela * 0.40 * u,
        ];
        if !(0.05..0.95).contains(&v) {
            return;
        }
        let celda = self.cielo.lado / a;
        // Corre, abre las piernas en el aire y las recoge por encima del fuego.
        let abre = suave(0.10, 0.70, vuela);
        let zancada = (1.0 - abre) * (self.t * 15.0).sin();
        let mezcla = |suelo: [f32; 2], aire: [f32; 2]| {
            [0, 1].map(|i| suelo[i] + (aire[i] - suelo[i]) * abre)
        };
        let rodillas = [
            mezcla([0.20 + 0.10 * zancada, -0.20], [0.36, 0.02]),
            mezcla([-0.16 - 0.10 * zancada, -0.22], [-0.34, -0.04]),
        ];
        let pies = [
            mezcla([0.12 + 0.24 * zancada, -0.48], [0.72, -0.06]),
            mezcla([-0.26 - 0.24 * zancada, -0.46], [-0.70, 0.06]),
        ];
        let caja = [
            en[0] - 1.1 * a,
            en[1] - 1.2 * a,
            en[0] + 1.1 * a,
            en[1] + 0.8 * a,
        ];
        for (i, [px, py]) in self.celdas_de(caja) {
            if py > self.ola(px) - 1.0 {
                continue;
            }
            let q = [hacia * (px - en[0]) / a, (en[1] - py) / a];
            let t = |a: [f32; 2], b: [f32; 2], r: f32| trozo(q, a, b, r, r) / celda;
            let cabeza = ((q[0] - 0.13).hypot(q[1] - 0.78) - 0.165) / celda;
            let tronco = t([0.05, 0.44], [0.0, 0.10], 0.085);
            // De un punto de grueso, y separados del cuerpo: así se cuentan los brazos y las piernas.
            let brazos = t([0.12, 0.46], [0.38, 0.40], 0.0)
                .min(t([0.38, 0.40], [0.58, 0.66], 0.0))
                .min(t([-0.02, 0.46], [-0.28, 0.38], 0.0))
                .min(t([-0.28, 0.38], [-0.52, 0.60], 0.0));
            let piernas = t([0.05, 0.06], rodillas[0], 0.02)
                .min(t(rodillas[0], pies[0], 0.0))
                .min(t([-0.04, 0.06], rodillas[1], 0.02))
                .min(t(rodillas[1], pies[1], 0.0));
            let que = if cabeza < 0.5 {
                (con_borde(cabeza, 0.75), 0.92)
            } else if cabeza < 1.1 {
                (0.0, 0.92)
            } else if tronco < 0.5 {
                (1.35, 0.92)
            } else if brazos.min(piernas) < 0.56 {
                (1.35, 0.80)
            } else {
                continue;
            };
            todo[i] = [que.0, que.0 * que.1];
        }
    }

    /// La luna de esa noche: sale del mar por la derecha, llena, y se queda arriba. Las estrellas se encienden a su paso.
    fn pintar_luna(&self, todo: &mut [[f32; 2]]) {
        let [x, y, w, _] = self.cielo.panel;
        let [_, _, cae, ..] = self.cual.tiempos();
        let se_van = 1.0 - suave(cae + 0.5, cae + 1.7, self.t);
        for a in &self.copos {
            let titila = 0.6 + 0.4 * (self.t * (1.5 + a.talla) + a.azar * 40.0).sin();
            let fuerza = 1.3 * suave(0.0, 0.6, self.t - a.sale) * se_van * titila;
            let que = (0.35 + 0.6 * a.azar, fuerza);
            let en = [a.x, a.prisa];
            manchar(
                todo,
                self.celdas,
                self.cielo.lado,
                en,
                que,
                4.6 - 3.0 * a.talla,
            );
        }
        let r = if self.estrecho() { 30.0 } else { 46.0 };
        let arriba = [x + w * 0.80, y + r + 34.0];
        let sube = suave(0.3, 2.9, self.t) * (1.0 - suave(cae + 0.2, cae + 1.9, self.t));
        let en = [
            arriba[0] + (1.0 - sube) * 0.07 * w,
            arriba[1] + (1.0 - sube) * (self.cielo.mar + 1.5 * r - arriba[1]),
        ];
        for (i, [px, py]) in self.celdas_de([en[0] - r, en[1] - r, en[0] + r, en[1] + r]) {
            if py > self.ola(px) - 1.0 {
                continue;
            }
            let q = [(px - en[0]) / r, (py - en[1]) / r];
            let d = (q[0].hypot(q[1]) - 1.0) * r / self.cielo.lado;
            if d > 0.5 {
                continue;
            }
            let mar = [
                [-0.30, -0.28, 0.30],
                [0.26, -0.02, 0.22],
                [-0.10, 0.42, 0.26],
                [0.42, 0.46, 0.13],
            ]
            .iter()
            .any(|[a, b, r]| (q[0] - a).hypot(q[1] - b) < *r);
            let hay = con_borde(d, if mar { 0.40 } else { 0.95 });
            todo[i] = [hay, hay * (0.70 + 0.14 * q[0])];
        }
    }

    // ---- La tarta

    /// Lo que mide la tarta: con las llamas, cabe entera entre el buscador y el agua.
    fn talla_de_la_tarta(&self) -> f32 {
        0.80 * self.talla()
    }

    /// Cuánto ha salido la tarta del agua.
    fn tarta(&self) -> f32 {
        let [_, _, cae, ..] = self.cual.tiempos();
        salta(0.2, 1.3, self.t) * (1.0 - suave(cae + 0.5, cae + 1.4, self.t))
    }

    fn soplar(&mut self) {
        let [_, culmina, ..] = self.cual.tiempos();
        for i in 0..self.flotan.len() {
            let f = self.flotan[i];
            if !f.estallado && self.t > f.estalla {
                self.flotan[i].estallado = true;
                let en = self.flotante(&f);
                self.reventar(en, 62, 330.0, f.tono, 0.06);
            }
        }
        let [x, w] = [self.cielo.panel[0], self.cielo.panel[2]];
        let centro = x + w * 0.5;
        if self.t > culmina && !self.culminado {
            self.culminado = true;
            // Se apagan las velas: un hilo de humo de cada una, y confeti desde los dos lados del buscador.
            let [cx, cy, cw, _] = self.cielo.cristal.unwrap_or([x, self.cielo.mar, w, 0.0]);
            let sube = (cy - self.cielo.panel[1]).clamp(260.0, 460.0) * 2.7;
            for i in 0..260 {
                let s = &mut self.suerte;
                let lado = if i % 2 == 0 { 1.0 } else { -1.0 };
                let f = sube * s.entre(0.45, 1.0);
                let abre = s.entre(0.02, 0.62);
                self.gotas.push(Gota {
                    en: [cx + cw * (0.5 - lado * 0.47), cy - 4.0],
                    va: [lado * f * abre, -f],
                    tono: (i % 5) as f32 / 4.0,
                    vive: 0.0,
                    dura: s.entre(1.6, 3.0),
                    peso: 300.0,
                    cae: GORDA + 1.4 * s.otra(),
                });
            }
        }
        if (culmina..culmina + 0.9).contains(&self.t) && self.suerte.otra() < 0.5 {
            let k = (self.suerte.otra() * 5.0).floor() - 2.0;
            let u = self.talla_de_la_tarta();
            let s = &mut self.suerte;
            self.gotas.push(Gota {
                en: [centro + k * 0.17 * u, self.cielo.mar - 0.98 * u],
                va: [s.entre(-14.0, 14.0), s.entre(-90.0, -50.0)],
                tono: 0.5,
                vive: 0.0,
                dura: 1.1,
                peso: -20.0,
                cae: 3.4,
            });
        }
    }

    fn pintar_tarta(&self, todo: &mut [[f32; 2]]) {
        let fuera = self.tarta();
        if fuera <= 0.02 {
            return;
        }
        let [_, culmina, ..] = self.cual.tiempos();
        let [px0, _, w, _] = self.cielo.panel;
        let (x, u) = (px0 + w * 0.5, self.talla_de_la_tarta());
        let suelo = self.ola(x) + 5.0 + (1.0 - fuera) * 1.2 * u;
        let celda = self.cielo.lado / u;
        for (i, [px, py]) in self.celdas_de([x - 0.95 * u, suelo - 1.35 * u, x + 0.95 * u, suelo]) {
            if py > self.ola(px) + 1.0 {
                continue;
            }
            let q = [(px - x) / u, (suelo - py) / u];
            let piso = |mitad: f32, de: f32, a: f32| {
                ((q[0].abs() - mitad).max(de - q[1]).max(q[1] - a)) / celda
            };
            // El glaseado cuelga en ondas.
            let cuelga = |a: f32, paso: f32| q[1] > a - 0.085 - 0.035 * (q[0] * paso).cos();
            let (abajo, arriba) = (piso(0.74, 0.0, 0.40), piso(0.50, 0.40, 0.74));
            let que = if abajo < 0.5 {
                let hay = if cuelga(0.40, 25.0) { 0.70 } else { 0.20 };
                let guinda = (q[1] - 0.14).abs() < 0.035 && (q[0] * 6.0).fract().abs() < 0.3;
                (
                    con_borde(abajo, if guinda { 1.4 } else { hay }),
                    if cuelga(0.40, 25.0) || guinda {
                        0.05
                    } else {
                        0.60
                    },
                )
            } else if arriba < 0.5 {
                let hay = if cuelga(0.74, 31.0) { 0.70 } else { 0.20 };
                (
                    con_borde(arriba, hay),
                    if cuelga(0.74, 31.0) { 0.05 } else { 0.38 },
                )
            } else {
                // Cinco velas, con su llama.
                let k = (q[0] / 0.17).round().clamp(-2.0, 2.0);
                let vx = q[0] - k * 0.17;
                let vela = (vx.abs() - 0.026).max(0.74 - q[1]).max(q[1] - 0.98) / celda;
                let baila = 0.018 * (self.t * 11.0 + k * 1.9).sin();
                let prende = suave(0.0, 0.25, self.t - 1.4 - 0.16 * (k + 2.0))
                    * (1.0 - suave(0.0, 0.12, self.t - culmina));
                let sube = (q[1] - 1.01) / (0.19 * prende).max(0.001);
                let llama = (0.0..1.0).contains(&sube)
                    && (vx - baila * sube).abs() < 0.058 * (PI * (0.18 + 0.82 * sube)).sin();
                if vela < 0.5 {
                    (1.4, 0.70 + 0.12 * k)
                } else if prende > 0.05 && llama {
                    (1.6, 0.02 + 0.26 * (1.0 - sube))
                } else {
                    continue;
                }
            };
            todo[i] = [que.0, que.0 * que.1.clamp(0.0, 1.0)];
        }
    }

    /// Un globo, con su brillo, su nudo y su hilo.
    fn pintar_globo(&self, todo: &mut [[f32; 2]], f: &Flota) {
        if f.estallado {
            return;
        }
        let [x, y] = self.flotante(f);
        let r = f.talla;
        for (i, [px, py]) in self.celdas_de([x - 1.2 * r, y - 1.4 * r, x + 1.2 * r, y + 3.9 * r]) {
            if py > self.ola(px) - 1.0 {
                continue;
            }
            let q = [(px - x) / r, (py - y) / r];
            let celda = self.cielo.lado / r;
            // Más estrecho por abajo.
            let ancho = 1.0 - 0.20 * suave(0.0, 1.2, q[1]);
            let cuerpo = ((q[0] / ancho).hypot(q[1] / 1.18) - 1.0) / celda;
            let nudo = ((q[0].abs() - 0.5 * (q[1] - 1.16))
                .max(1.16 - q[1])
                .max(q[1] - 1.42))
                / celda;
            let hilo = 0.16 * (q[1] * 2.2 - self.t * 2.4 + f.azar * 9.0).sin();
            let que = if cuerpo < 0.5 {
                let brillo = (q[0] + 0.38).hypot((q[1] + 0.48) * 0.8) < 0.22;
                (con_borde(cuerpo, if brillo { 1.4 } else { 0.28 }), f.tono)
            } else if nudo < 0.4 {
                (1.4, f.tono)
            } else if (1.4..3.8).contains(&q[1]) && (q[0] - hilo).abs() / celda < 0.5 {
                (0.72, f.tono)
            } else {
                continue;
            };
            todo[i] = [que.0, que.0 * que.1];
        }
    }

    // ---- La imagen

    fn poner(&self, todo: &mut [[f32; 2]], x: i32, y: i32, hay: f32, tono: f32) {
        let [ancho, alto] = self.celdas;
        if x >= 0 && y >= 0 && (x as usize) < ancho && (y as usize) < alto {
            todo[y as usize * ancho + x as usize] = [hay, hay * tono];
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

    /// La imagen de ahora: rojo, cuánto hay; verde, de qué parte del amanecer; el azul no dice nada.
    #[must_use]
    pub fn imagen(&self) -> Vec<u8> {
        let mut todo = self.estela.clone();
        for g in &self.gotas {
            // Las chispas de la hoguera de en medio le subirían por la cara.
            if self.cual == Cual::Hogueras && self.tapa_a_quien_mira(g.en, 0.0) {
                continue;
            }
            let queda = (1.0 - g.vive / g.dura).max(0.0).powf(0.8);
            let que = (g.tono.clamp(0.0, 1.0), 1.5 * queda);
            manchar(&mut todo, self.celdas, self.cielo.lado, g.en, que, g.cae);
        }
        match self.cual {
            Cual::Nieve => self.pintar_nieve(&mut todo),
            Cual::Farolillos => {
                for f in &self.flotan {
                    self.pintar_farolillo(&mut todo, f);
                }
                self.pintar_dragon(&mut todo);
                self.pintar_perla(&mut todo);
            }
            Cual::Hogueras => {
                self.pintar_luna(&mut todo);
                for k in 0..self.cuantas_hogueras() {
                    self.pintar_hoguera(&mut todo, k);
                }
                self.pintar_salto(&mut todo);
            }
            Cual::Tarta => {
                for f in &self.flotan {
                    self.pintar_globo(&mut todo, f);
                }
                self.pintar_tarta(&mut todo);
            }
        }
        // Lo que quede al final se funde con el mar.
        let queda = ((self.cual.dura() - self.t) / 0.5).clamp(0.0, 1.0);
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
}

/// Muchos copos pequeños y unos pocos cristales grandes, repartidos por lo ancho. No se amontonan delante de ella.
fn copos(cielo: &Cielo, suerte: &mut Suerte) -> Vec<Copo> {
    let [x, _, w, _] = cielo.panel;
    let (muchos, grandes) = ((w / 3.2) as usize, (w / 74.0).max(5.0) as usize);
    let uno = |i: usize, de: usize, suerte: &mut Suerte, grande: bool| Copo {
        sale: suerte.entre(0.5, 4.7),
        x: x + w * (i as f32 + suerte.otra()) / de as f32,
        prisa: if grande {
            suerte.entre(74.0, 112.0)
        } else {
            suerte.entre(100.0, 190.0)
        },
        talla: if grande {
            suerte.entre(19.0, 31.0)
        } else {
            1.0 + 3.6 * suerte.otra()
        },
        azar: suerte.otra(),
        puesto: false,
    };
    let mut van: Vec<Copo> = (0..muchos).map(|i| uno(i, muchos, suerte, false)).collect();
    van.extend((0..grandes).map(|i| uno(i, grandes, suerte, true)));
    van
}

/// Las estrellas de San Juan, con lo mismo que un copo: cuándo se enciende, dónde y lo grande que es.
fn astros(cielo: &Cielo, suerte: &mut Suerte) -> Vec<Copo> {
    let [x, y, w, _] = cielo.panel;
    let hasta = cielo.cristal.map_or(cielo.mar - 120.0, |c| c[1]) - 24.0;
    let cuantas = (w * (hasta - y).max(0.0) / 5_200.0) as usize;
    let junto_a_ella = |a: f32, b: f32| {
        cielo.ella.is_some_and(|[ex, ey, ew, eh]| {
            (ex - 30.0..ex + ew + 30.0).contains(&a) && (ey - 20.0..ey + eh + 90.0).contains(&b)
        })
    };
    (0..cuantas)
        .map(|_| Copo {
            sale: suerte.entre(1.2, 4.2),
            x: suerte.entre(x + 14.0, x + w - 14.0),
            prisa: suerte.entre(y + 12.0, hasta),
            talla: suerte.otra(),
            azar: suerte.otra(),
            puesto: false,
        })
        .filter(|a| !junto_a_ella(a.x, a.prisa))
        .collect()
}

/// Farolillos o globos: dónde acaba cada uno, sin tapar a quien mira ni lo que se lee.
fn flotan(cielo: &Cielo, suerte: &mut Suerte, globos: bool) -> Vec<Flota> {
    /// En partes del panel, y del alto que hay hasta el buscador.
    const ANCHO: [[f32; 2]; 9] = [
        [0.08, 0.30],
        [0.17, 0.62],
        [0.27, 0.20],
        [0.33, 0.50],
        [0.50, 0.12],
        [0.67, 0.46],
        [0.75, 0.18],
        [0.84, 0.58],
        [0.93, 0.28],
    ];
    const CORTO: [[f32; 2]; 5] = [
        [0.12, 0.34],
        [0.28, 0.12],
        [0.52, 0.06],
        [0.76, 0.14],
        [0.90, 0.38],
    ];
    let [x, y, w, _] = cielo.panel;
    let suelo = cielo.cristal.map_or(cielo.mar - 200.0, |c| c[1]);
    let estrecho = w < ESTRECHO;
    let sitios = if estrecho { &CORTO[..] } else { &ANCHO[..] };
    let tonos = |i: usize| {
        if globos {
            (i * 5 % 9) as f32 / 8.0
        } else {
            [0.02, 0.06, 0.10][i % 3]
        }
    };
    let vuelta = [4, 1, 7, 3, 8, 0, 6, 2, 5];
    sitios
        .iter()
        .enumerate()
        .map(|(i, [a, b])| Flota {
            sale: 0.25 + 0.24 * (vuelta[i] % sitios.len()) as f32,
            de: x + w * a + suerte.entre(-40.0, 40.0),
            a: [x + w * a, y + 24.0 + (suelo - y - 60.0) * b],
            tono: tonos(i),
            talla: suerte.entre(17.0, 22.0) * if estrecho { 0.82 } else { 1.0 },
            azar: suerte.otra(),
            estalla: 6.0 + 0.24 * vuelta[i] as f32,
            estallado: false,
        })
        .collect()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const TODOS: [Cual; 4] = [Cual::Nieve, Cual::Farolillos, Cual::Hogueras, Cual::Tarta];

    fn cielo(estrecho: bool) -> Cielo {
        if estrecho {
            Cielo {
                ventana: [390.0, 780.0],
                panel: [0.0, 56.0, 390.0, 724.0],
                mar: 724.0,
                cristal: Some([20.0, 440.0, 350.0, 150.0]),
                ella: Some([126.0, 230.0, 138.0, 120.0]),
                lado: 3.5,
            }
        } else {
            Cielo {
                ventana: [1280.0, 800.0],
                panel: [232.0, 56.0, 1040.0, 736.0],
                mar: 736.0,
                cristal: Some([341.0, 483.0, 820.0, 102.0]),
                ella: Some([666.0, 272.0, 172.0, 150.0]),
                lado: 3.5,
            }
        }
    }

    fn encendidos(imagen: &[u8]) -> usize {
        imagen.chunks(4).filter(|p| p[0] > 40).count()
    }

    #[test]
    fn cada_una_empieza_se_ve_y_acaba_en_nada() {
        for cual in TODOS {
            for estrecho in [false, true] {
                let mut f = Festejo::nuevo(cielo(estrecho), cual);
                assert_eq!(encendidos(&f.imagen()), 0, "{cual:?}");
                let (mut momentos, mut mas) = (vec![], 0);
                let mut n = 0;
                while f.avanzar(1.0 / 30.0) {
                    n += 1;
                    if momentos.last() != Some(&f.momento()) {
                        momentos.push(f.momento());
                    }
                    if n % 10 == 0 {
                        mas = mas.max(encendidos(&f.imagen()));
                    }
                }
                let todos = [
                    Momento::Empieza,
                    Momento::Pasa,
                    Momento::Culmina,
                    Momento::Cae,
                    Momento::Calma,
                ];
                assert_eq!(momentos, todos, "{cual:?}");
                assert!(mas > if estrecho { 350 } else { 900 }, "{cual:?}: {mas}");
                assert_eq!(encendidos(&f.imagen()), 0, "{cual:?} deja algo");
            }
        }
    }

    /// A 60 y a 120 por segundo es lo mismo, y dos veces seguidas, también.
    #[test]
    fn da_igual_a_cuantos_fotogramas() {
        for cual in TODOS {
            let hasta = |por_segundo: usize| {
                let mut f = Festejo::nuevo(cielo(false), cual);
                for _ in 0..por_segundo * 5 {
                    f.avanzar(1.0 / por_segundo as f32);
                }
                f.imagen()
            };
            let (uno, otro) = (hasta(60), hasta(60));
            assert_eq!(uno, otro, "{cual:?}");
            let distintos = uno.iter().zip(hasta(120)).filter(|(a, b)| *a != b).count();
            assert!(distintos < uno.len() / 50, "{cual:?}: {distintos}");
        }
    }

    /// Quien salta no se mete detrás del buscador, y a la tarta se le ven las cinco velas encendidas.
    #[test]
    fn lo_que_pasa_en_el_agua_cabe_por_debajo_del_buscador() {
        for estrecho in [false, true] {
            let c = cielo(estrecho);
            let [_, y, _, h] = c.cristal.expect("está");
            let borde = ((y + h) / c.lado).ceil() as usize;
            // En las filas que quedan justo debajo, nada: ni la cabeza ni las llamas.
            let toca = |f: &Festejo, pintar: &dyn Fn(&Festejo, &mut [[f32; 2]])| {
                let mut todo = vec![[0.0; 2]; f.celdas[0] * f.celdas[1]];
                pintar(f, &mut todo);
                let filas = todo.chunks(f.celdas[0]).take(borde + 1);
                filas.flatten().any(|p| p[0] > 0.0)
            };
            let mut f = Festejo::nuevo(c, Cual::Hogueras);
            while f.avanzar(1.0 / 60.0) {
                assert!(
                    !toca(&f, &|f, todo| f.pintar_salto(todo)),
                    "el salto, a los {} s",
                    f.t
                );
            }
            let mut f = Festejo::nuevo(c, Cual::Tarta);
            while f.avanzar(1.0 / 60.0) {
                assert!(
                    !toca(&f, &|f, todo| f.pintar_tarta(todo)),
                    "a los {} s",
                    f.t
                );
            }
        }
    }
}
