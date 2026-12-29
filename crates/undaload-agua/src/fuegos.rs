//! Los fuegos de Año Nuevo, hechos de agua: el mar se hincha, suelta cohetes de gotas que estallan en puntos, y el
//! último forma el número del año antes de caer como lluvia. Aquí se calculan; lo que sale es una imagen de un punto por
//! celda, con cuánto hay en cada una y de qué parte del amanecer es.
//!
//! No depende del reloj ni de la suerte: a la misma ventana y al mismo segundo, el mismo dibujo.

use std::f32::consts::{PI, TAU};

/// Pasos por segundo del cálculo: la velocidad es la misma a 60 que a 120 fotogramas.
pub(crate) const PASO: f32 = 1.0 / 120.0;
/// Lo que tarda un cohete en llegar arriba.
const SUBE: f32 = 0.74;
/// Lo que tarda en apagarse la estela que deja una gota.
const ESTELA: f32 = 0.12;
/// Cuándo sale el último, el del número. Antes el cielo se queda vacío un latido.
const ULTIMO: f32 = 4.0;
/// Cuándo se empieza a quedar vacío.
const SILENCIO: f32 = 3.5;
/// Lo que tardan sus gotas en ponerse en su sitio, y lo que se quedan.
const FORMA: f32 = 0.60;
const QUEDA: f32 = 1.0;
/// Lo que dura todo.
pub const DURA: f32 = 8.4;
/// Lo más denso que cabe en la imagen.
pub const TOPE: f32 = 1.6;

/// Dónde pasa, en puntos de la ventana: `x`, `y`, ancho y alto.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cielo {
    pub ventana: [f32; 2],
    /// Lo que tiene el mar al pie.
    pub panel: [f32; 4],
    /// A qué altura va el agua.
    pub mar: f32,
    /// El cristal que hay delante: las gotas que caen dan en su borde de arriba y resbalan.
    pub cristal: Option<[f32; 4]>,
    /// Quien lo mira.
    pub ella: Option<[f32; 4]>,
    /// Lado de un punto.
    pub lado: f32,
}

/// Por dónde va.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Momento {
    /// Sube el primero.
    Empieza,
    /// Acaba de estallar el primero.
    Primero,
    Estallan,
    /// El cielo se ha quedado vacío.
    Silencio,
    /// Sube el último.
    Ultimo,
    /// Se lee el año.
    Numero,
    /// El número cae al mar.
    Llueve,
    /// Solo queda el mar.
    Calma,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Clase {
    Crisantemo,
    Anillo,
    Palma,
    Sauce,
    Numero,
}

#[derive(Clone, Copy, Debug)]
struct Cohete {
    /// Cuándo sale, de dónde y adónde.
    sale: f32,
    de: f32,
    a: [f32; 2],
    abre: f32,
    clase: Clase,
    tono: f32,
    estallado: bool,
}

#[derive(Clone, Copy, Debug)]
struct Gota {
    en: [f32; 2],
    va: [f32; 2],
    tono: f32,
    vive: f32,
    dura: f32,
    azar: f32,
    /// Veces que ha dado en el cristal.
    toca: u8,
    clase: Clase,
    /// Las del número: de dónde salen y su sitio.
    de: [f32; 2],
    sitio: [f32; 2],
}

/// Una gota que acaba de dar en el agua.
#[derive(Clone, Copy, Debug)]
struct Corona {
    en: [f32; 2],
    tono: f32,
    lleva: f32,
}

/// Una cuenta que siempre da lo mismo, entre 0 y 1.
pub(crate) struct Suerte(pub(crate) u32);

impl Suerte {
    pub(crate) fn otra(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1 << 24) as f32
    }

    pub(crate) fn entre(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.otra()
    }
}

fn frenar(u: f32) -> f32 {
    1.0 - (1.0 - u.clamp(0.0, 1.0)).powf(2.4)
}

/// Los fuegos en marcha.
pub struct Fuegos {
    cielo: Cielo,
    /// El año que sale.
    anio: u32,
    t: f32,
    /// Lo que falta para el próximo paso.
    resto: f32,
    celdas: [usize; 2],
    cohetes: Vec<Cohete>,
    gotas: Vec<Gota>,
    coronas: Vec<Corona>,
    /// Lo que dejan las gotas al pasar: cuánto y de qué tono, ya multiplicado.
    estela: Vec<[f32; 2]>,
    /// Gotas que han caído junto a ella desde la última vez que se preguntó.
    cerca: usize,
    /// Lo último que ha pasado, y dónde.
    mira: Option<[f32; 2]>,
    suerte: Suerte,
}

impl Fuegos {
    #[must_use]
    pub fn nuevos(cielo: Cielo, anio: u32) -> Self {
        let lado = cielo.lado.max(1.0);
        let celdas = cielo
            .ventana
            .map(|v| (v / lado).ceil().clamp(1.0, 2048.0) as usize);
        Self {
            cielo: Cielo { lado, ..cielo },
            anio,
            t: 0.0,
            resto: 0.0,
            celdas,
            cohetes: programa(&cielo),
            gotas: Vec::new(),
            coronas: Vec::new(),
            estela: vec![[0.0; 2]; celdas[0] * celdas[1]],
            cerca: 0,
            mira: None,
            suerte: Suerte(0x2f6e_2b1d ^ anio),
        }
    }

    /// Solo el número, ya puesto y quieto: para quien no quiere movimiento.
    #[must_use]
    pub fn ya_formado(cielo: Cielo, anio: u32) -> Self {
        let mut f = Self::nuevos(cielo, anio);
        f.cohetes.clear();
        f.t = ULTIMO + SUBE + FORMA;
        f.formar(f.numero());
        for g in &mut f.gotas {
            (g.en, g.vive) = (g.sitio, FORMA);
        }
        f
    }

    /// Cuántos puntos tiene la imagen, a lo ancho y a lo alto.
    #[must_use]
    pub fn celdas(&self) -> [usize; 2] {
        self.celdas
    }

    #[must_use]
    pub fn segundo(&self) -> f32 {
        self.t
    }

    /// Hacia dónde se mira ahora, en la ventana.
    #[must_use]
    pub fn mira(&self) -> Option<[f32; 2]> {
        self.mira
    }

    /// Las gotas que han caído junto a ella desde la última vez.
    pub fn cerca(&mut self) -> usize {
        std::mem::take(&mut self.cerca)
    }

    /// El centro del número.
    #[must_use]
    pub fn numero(&self) -> [f32; 2] {
        centro_del_numero(&self.cielo)
    }

    #[must_use]
    pub fn momento(&self) -> Momento {
        let primero = self.cohetes.first().map_or(0.0, |c| c.sale) + SUBE;
        let estalla = ULTIMO + SUBE;
        match self.t {
            t if t < primero => Momento::Empieza,
            t if t < primero + 0.5 => Momento::Primero,
            t if t < SILENCIO => Momento::Estallan,
            t if t < ULTIMO => Momento::Silencio,
            t if t < estalla => Momento::Ultimo,
            t if t < estalla + FORMA + QUEDA => Momento::Numero,
            t if t < DURA - 1.0 => Momento::Llueve,
            _ => Momento::Calma,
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

    fn paso(&mut self) {
        let apaga = (-PASO / ESTELA).exp();
        for e in &mut self.estela {
            // Lo que ya no se ve se quita: así una celda vacía no cuesta nada al pintarla.
            let queda = e[0] * apaga;
            *e = if queda < 0.004 {
                [0.0; 2]
            } else {
                [queda, e[1] * apaga]
            };
        }
        let t = self.t;
        for i in 0..self.cohetes.len() {
            let c = self.cohetes[i];
            let u = (t - c.sale) / SUBE;
            if !(0.0..1.0).contains(&u) {
                if u >= 1.0 && !c.estallado {
                    self.cohetes[i].estallado = true;
                    self.estallar(c);
                }
                continue;
            }
            let (antes, en) = (self.va_por(&c, u - PASO / SUBE), self.va_por(&c, u));
            self.mira = Some(en);
            self.dejar(antes, en, c.tono, 1.0);
            // Chispas de agua que se le caen.
            let suelta = [
                en[0] + self.suerte.entre(-6.0, 6.0),
                en[1] + self.suerte.entre(10.0, 44.0),
            ];
            self.poner(suelta, c.tono, 0.34 * (1.0 - u));
        }
        let mut gotas = std::mem::take(&mut self.gotas);
        gotas.retain_mut(|g| self.mover(g));
        self.gotas = gotas;
        for c in &mut self.coronas {
            c.lleva += PASO / 0.32;
        }
        self.coronas.retain(|c| c.lleva < 1.0);
    }

    /// Dónde va un cohete.
    fn va_por(&self, c: &Cohete, u: f32) -> [f32; 2] {
        let e = frenar(u);
        let y = self.ola(c.de);
        // Sube casi a plomo y se vence al final: así pasa por un lado de quien lo mira.
        [
            c.de + (c.a[0] - c.de) * e.powf(2.2) + 3.0 * (u * 26.0 + c.de).sin() * (1.0 - u),
            y + (c.a[1] - y) * e,
        ]
    }

    /// La altura del agua en `x`.
    fn ola(&self, x: f32) -> f32 {
        self.cielo.mar
            + 6.0 * (x / 95.0 - self.t * 1.3).sin()
            + 3.0 * (x / 41.0 + self.t * 2.1).sin()
    }

    fn estallar(&mut self, c: Cohete) {
        self.mira = Some(c.a);
        if c.clase == Clase::Numero {
            self.formar(c.a);
            return;
        }
        let cuantas = match c.clase {
            Clase::Crisantemo => 1.5,
            Clase::Anillo => 0.95,
            Clase::Palma => 0.5,
            Clase::Sauce => 1.1,
            Clase::Numero => 0.0,
        } * c.abre;
        let n = (cuantas as usize).max(12);
        for i in 0..n {
            let parte = i as f32 / n as f32;
            let s = &mut self.suerte;
            let (angulo, fuerza, dura) = match c.clase {
                Clase::Crisantemo => {
                    // Una esfera vista de lado: más llena por el borde.
                    let z = s.entre(-1.0, 1.0);
                    (TAU * s.otra(), (1.0 - z * z).sqrt(), s.entre(0.9, 1.7))
                }
                Clase::Anillo => {
                    let dentro = i % 3 == 2;
                    let r = if dentro { 0.52 } else { 1.0 };
                    (TAU * parte * 3.0, r, s.entre(1.1, 1.4))
                }
                Clase::Palma => {
                    let rama = (parte * 12.0).floor() / 12.0;
                    let r = 0.62 + 0.38 * (parte * 12.0).fract();
                    (TAU * rama + 0.13, r, s.entre(1.3, 1.8))
                }
                Clase::Sauce | Clase::Numero => (
                    TAU * s.otra(),
                    s.otra().powf(0.6).max(0.3),
                    s.entre(1.1, 1.75),
                ),
            };
            let (seno, coseno) = angulo.sin_cos();
            let azar = s.otra();
            let v = fuerza * c.abre * FRENA;
            self.gotas.push(Gota {
                en: c.a,
                va: [coseno * v, seno * v * 0.97],
                tono: (c.tono + 0.10 * coseno).clamp(0.0, 1.0),
                vive: 0.0,
                dura,
                azar,
                toca: 0,
                clase: c.clase,
                de: c.a,
                sitio: c.a,
            });
        }
    }

    /// Las gotas del último no se van: cada una tiene su sitio en el número.
    fn formar(&mut self, de: [f32; 2]) {
        for (sitio, tono) in puntos_del_numero(&self.cielo, self.anio) {
            let azar = self.suerte.otra();
            self.gotas.push(Gota {
                en: de,
                va: [0.0; 2],
                tono,
                vive: 0.0,
                dura: f32::INFINITY,
                azar,
                toca: 0,
                clase: Clase::Numero,
                de,
                sitio,
            });
        }
    }

    /// Mueve una gota. Devuelve si sigue.
    fn mover(&mut self, g: &mut Gota) -> bool {
        g.vive += PASO;
        let antes = g.en;
        let mut cae = g.vive > 0.5;
        if g.clase == Clase::Numero {
            // Se suelta de lado a lado, como si lo barriera una ola.
            let suelta = FORMA + QUEDA + 0.55 * g.tono + 0.45 * g.azar;
            if g.vive < suelta {
                let u = (g.vive / (FORMA * (0.55 + 0.45 * g.azar))).min(1.0);
                let e = 1.0 - (1.0 - u).powi(3);
                let (s, c) = (g.azar * 97.0).sin_cos();
                // Va en arco, cada una por el suyo.
                let arco = (PI * e).sin() * 34.0 * (0.4 + g.azar);
                g.en = [
                    g.de[0] + (g.sitio[0] - g.de[0]) * e + c * arco,
                    g.de[1] + (g.sitio[1] - g.de[1]) * e + s * arco,
                ];
                if u < 1.0 {
                    self.dejar(antes, g.en, g.tono, 0.6);
                }
                return true;
            }
            cae = true;
            g.va[0] += ((g.azar * 13.0).fract() - 0.4) * 170.0 * PASO;
            g.va[1] += (520.0 + 380.0 * (g.azar * 7.0).fract()) * PASO;
        } else {
            // Sale disparada y se frena; después cuelga y cae.
            let roce = (-(FRENA * (-g.vive * 1.5).exp() + 0.7) * PASO).exp();
            let peso = match g.clase {
                Clase::Sauce => 210.0,
                Clase::Palma => 190.0,
                Clase::Anillo => 70.0,
                _ => 130.0,
            };
            g.va = [g.va[0] * roce, g.va[1] * roce + peso * PASO];
        }
        g.en = [g.en[0] + g.va[0] * PASO, g.en[1] + g.va[1] * PASO];
        if cae {
            self.dar_en_el_cristal(g, antes);
        }
        if let Some([x, y, w, h]) = self.cielo.ella
            && cae
            && antes[1] < y + h * 0.45
            && g.en[1] >= y + h * 0.45
            && g.en[0] > x - w * 0.1
            && g.en[0] < x + w * 1.1
        {
            self.cerca += 1;
        }
        let ola = self.ola(g.en[0]);
        if g.en[1] >= ola && g.va[1] > 0.0 && self.sobre_el_mar(g.en[0]) {
            // Una de cada pocas: todas a la vez harían una raya.
            if self.coronas.len() < 160 {
                self.coronas.push(Corona {
                    en: [g.en[0], ola],
                    tono: g.tono,
                    lleva: 0.0,
                });
            }
            return false;
        }
        let queda = self.fuerza(g);
        // La lluvia son gotas, no chorros.
        let deja = if g.clase == Clase::Numero { 0.20 } else { 0.62 };
        self.dejar(antes, g.en, g.tono, deja * queda);
        g.vive < g.dura && g.en[1] < self.cielo.ventana[1]
    }

    /// Las que caen sobre el cristal botan un poco y resbalan hacia el lado que tienen más cerca.
    fn dar_en_el_cristal(&self, g: &mut Gota, antes: [f32; 2]) {
        let Some([x, y, w, _]) = self.cielo.cristal else {
            return;
        };
        let borde = y - 1.5;
        let encima = g.en[0] > x && g.en[0] < x + w;
        if !encima || antes[1] > borde + 0.5 || g.en[1] < borde || g.va[1] <= 0.0 {
            return;
        }
        let lado = if g.en[0] < x + w * 0.5 { -1.0 } else { 1.0 };
        g.en[1] = borde;
        g.toca = g.toca.saturating_add(1);
        if g.toca <= 2 {
            g.va = [
                g.va[0] * 0.5 + lado * (30.0 + 70.0 * g.azar),
                -g.va[1] * (0.34 - 0.12 * f32::from(g.toca)),
            ];
        } else {
            g.va = [g.va[0] + lado * 260.0 * PASO, 0.0];
        }
        // Resbalando también se seca.
        g.dura = g.dura.min(g.vive + 0.45 + 0.5 * g.azar);
    }

    fn sobre_el_mar(&self, x: f32) -> bool {
        let [izquierda, _, ancho, _] = self.cielo.panel;
        x >= izquierda && x <= izquierda + ancho
    }

    /// Cuánto brilla ahora, de 0 a 1 y pico.
    fn fuerza(&self, g: &Gota) -> f32 {
        if g.clase == Clase::Numero {
            if g.vive > FORMA + QUEDA {
                return ((g.dura - g.vive) / 0.4).clamp(0.0, 1.0);
            }
            // Una luz lo recorre de lado a lado.
            let x = (g.sitio[0] - self.cielo.panel[0]) / self.cielo.panel[2].max(1.0);
            return 0.98 + 0.30 * (g.vive * 7.0 - x * 11.0).sin();
        }
        let queda = (1.0 - g.vive / g.dura).clamp(0.0, 1.0).powf(0.8);
        if g.vive > 0.45 * g.dura {
            // Al final titila, como el agua al sol.
            return queda * (0.70 + 0.30 * (g.vive * 34.0 + g.azar * 40.0).sin());
        }
        queda
    }

    /// La estela de lo que ha ido de `a` a `b`: cuanto más corre, más larga.
    fn dejar(&mut self, a: [f32; 2], b: [f32; 2], tono: f32, fuerza: f32) {
        let largo = (b[0] - a[0]).hypot(b[1] - a[1]) / self.cielo.lado;
        self.poner(b, tono, fuerza * (0.06 + largo.min(1.6) * 0.80));
    }

    fn poner(&mut self, en: [f32; 2], tono: f32, fuerza: f32) {
        manchar(
            &mut self.estela,
            self.celdas,
            self.cielo.lado,
            en,
            (tono, fuerza),
            FINA,
        );
    }

    /// La imagen de ahora: rojo, cuánto hay; verde, de qué parte del amanecer; el azul no dice nada.
    #[must_use]
    pub fn imagen(&self) -> Vec<u8> {
        let mut todo = self.estela.clone();
        let (celdas, lado) = (self.celdas, self.cielo.lado);
        for g in &self.gotas {
            // Las del número van apretadas; las sueltas llenan más, o de lejos no se verían.
            let numero = g.clase == Clase::Numero;
            let (llena, ancha) = if numero { (1.15, FINA) } else { (1.7, 0.72) };
            manchar(
                &mut todo,
                celdas,
                lado,
                g.en,
                (g.tono, llena * self.fuerza(g)),
                ancha,
            );
        }
        for c in &self.cohetes {
            let u = (self.t - c.sale) / SUBE;
            if (0.0..1.0).contains(&u) {
                manchar(
                    &mut todo,
                    celdas,
                    lado,
                    self.va_por(c, u),
                    (c.tono, 1.5),
                    FINA,
                );
            }
            self.hinchar(&mut todo, c, u);
        }
        for c in &self.coronas {
            let (alza, fuerza) = ((PI * c.lleva).sin(), 0.8 * (1.0 - c.lleva));
            for l in [-1.0_f32, 0.0, 1.0] {
                let en = [
                    c.en[0] + l * (3.0 + 9.0 * c.lleva),
                    c.en[1] - 10.0 * alza * (1.3 - 0.5 * l.abs()),
                ];
                manchar(&mut todo, celdas, lado, en, (c.tono, fuerza), FINA);
            }
        }
        // Lo que quede al final se funde con el mar.
        let queda = ((DURA - self.t) / 0.5).clamp(0.0, 1.0);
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

    /// El mar se levanta justo antes de soltar cada cohete, y vuelve.
    fn hinchar(&self, todo: &mut [[f32; 2]], c: &Cohete, u: f32) {
        let sube = (-((u - 0.02) / 0.24).powi(2)).exp();
        if sube < 0.03 {
            return;
        }
        let lado = self.cielo.lado;
        let mut x = c.de - 120.0;
        while x < c.de + 120.0 {
            let lejos = (x - c.de) / 34.0;
            let loma = (-lejos * lejos).exp();
            let borde = (-((x - c.de) / 60.0).powi(2)).exp();
            for j in 0..4 {
                let j = j as f32;
                let y = self.ola(x) - 46.0 * sube * loma * (1.0 - 0.2 * j) + 7.0 * j;
                let fuerza = (0.95 - 0.2 * j) * sube * borde;
                manchar(todo, self.celdas, lado, [x, y], (c.tono, fuerza), FINA);
            }
            x += lado;
        }
    }
}

/// Lo que se frena al estallar: sale a esa velocidad y llega a su sitio en menos de medio segundo.
const FRENA: f32 = 4.4;

/// Lo deprisa que se apaga una mancha hacia los lados: la de siempre ocupa una celda.
const FINA: f32 = 1.35;

/// Deja una mancha de una celda de ancho, repartida entre las de alrededor: al moverse no salta de una a otra.
pub(crate) fn manchar(
    en: &mut [[f32; 2]],
    [ancho, alto]: [usize; 2],
    lado: f32,
    [x, y]: [f32; 2],
    (tono, fuerza): (f32, f32),
    cae: f32,
) {
    let (cx, cy) = (x / lado - 0.5, y / lado - 0.5);
    let (ix, iy) = (cx.round(), cy.round());
    for dy in [-1.0_f32, 0.0, 1.0] {
        for dx in [-1.0_f32, 0.0, 1.0] {
            let (px, py) = (ix + dx, iy + dy);
            if px < 0.0 || py < 0.0 || px >= ancho as f32 || py >= alto as f32 {
                continue;
            }
            let lejos = (px - cx).powi(2) + (py - cy).powi(2);
            let cuanto = fuerza * (-lejos * cae).exp();
            if cuanto > 0.02 {
                let e = &mut en[py as usize * ancho + px as usize];
                *e = [e[0] + cuanto, e[1] + cuanto * tono];
            }
        }
    }
}

/// Los cohetes, repartidos por el sitio que hay: en una ventana estrecha salen menos y abren menos.
fn programa(cielo: &Cielo) -> Vec<Cohete> {
    /// Cuándo sale, de dónde, adónde, cuánto abre, cómo es y su tono. Lo de sitio, en partes del panel.
    type Uno = (f32, f32, [f32; 2], f32, Clase, f32);
    const ANCHO: [Uno; 7] = [
        (0.22, 0.26, [0.22, 0.24], 0.215, Clase::Crisantemo, 0.10),
        (0.72, 0.80, [0.82, 0.22], 0.190, Clase::Anillo, 0.66),
        (0.98, 0.35, [0.43, 0.14], 0.205, Clase::Palma, 0.42),
        (1.24, 0.09, [-0.03, 0.42], 0.150, Clase::Crisantemo, 0.24),
        (1.46, 0.95, [0.95, 0.46], 0.135, Clase::Anillo, 0.95),
        (1.68, 0.64, [0.70, 0.21], 0.225, Clase::Sauce, 0.78),
        (1.84, 0.36, [0.15, 0.20], 0.185, Clase::Sauce, 0.30),
    ];
    const ESTRECHO: [Uno; 5] = [
        (0.22, 0.16, [0.26, 0.20], 0.36, Clase::Crisantemo, 0.10),
        (0.80, 0.86, [0.76, 0.26], 0.32, Clase::Anillo, 0.70),
        (1.16, 0.12, [0.46, 0.12], 0.34, Clase::Palma, 0.44),
        (1.50, 0.07, [0.14, 0.36], 0.26, Clase::Crisantemo, 0.26),
        (1.80, 0.90, [0.72, 0.18], 0.36, Clase::Sauce, 0.84),
    ];
    let [x, y, w, _] = cielo.panel;
    let alto = (cielo.mar - y).max(1.0);
    let cuales: &[Uno] = if w < 620.0 { &ESTRECHO } else { &ANCHO };
    // En una ventana enorme no llegan a taparlo todo.
    let abre = w.min(1500.0);
    let mut van: Vec<Cohete> = cuales
        .iter()
        .map(|(sale, de, [ax, ay], r, clase, tono)| Cohete {
            sale: *sale,
            de: x + w * de,
            a: [x + w * ax, y + alto * ay],
            abre: abre * r,
            clase: *clase,
            tono: *tono,
            estallado: false,
        })
        .collect();
    let numero = centro_del_numero(cielo);
    van.push(Cohete {
        sale: ULTIMO,
        de: x + w * if w < 620.0 { 0.92 } else { 0.74 },
        a: numero,
        abre: 0.0,
        clase: Clase::Numero,
        tono: 0.5,
        estallado: false,
    });
    van
}

/// Lo que mide el número: su ancho, y su alto.
fn medida_del_numero(cielo: &Cielo) -> [f32; 2] {
    let [_, y, w, _] = cielo.panel;
    let hasta = cielo
        .ella
        .or(cielo.cristal)
        .map_or(cielo.mar, |[_, y, ..]| y);
    let libre = (hasta - y - 2.0 * AIRE).max(60.0);
    let alto = libre.min(190.0).min(w * 0.24);
    [alto * CIFRA * 4.0 - alto * (CIFRA - 0.66), alto]
}

/// Lo que ocupa una cifra con su hueco, por cada punto de alto.
const CIFRA: f32 = 0.90;
/// Lo que se deja alrededor del número.
const AIRE: f32 = 14.0;

fn centro_del_numero(cielo: &Cielo) -> [f32; 2] {
    let [x, y, w, _] = cielo.panel;
    let hasta = cielo
        .ella
        .or(cielo.cristal)
        .map_or(cielo.mar, |[_, y, ..]| y);
    let [_, alto] = medida_del_numero(cielo);
    [
        x + w * 0.5,
        (hasta - AIRE - alto * 0.5).max(y + alto * 0.5 + 8.0),
    ]
}

/// Cada cifra, a trazos, en una caja de 0,66 de ancho por 1 de alto.
fn trazos(cifra: u32) -> Vec<Vec<[f32; 2]>> {
    let arco = |cx: f32, cy: f32, rx: f32, ry: f32, de: f32, a: f32| -> Vec<[f32; 2]> {
        (0..=48)
            .map(|i| {
                let (s, c) = (de + (a - de) * i as f32 / 48.0).to_radians().sin_cos();
                [cx + rx * c, cy + ry * s]
            })
            .collect()
    };
    match cifra {
        0 => vec![arco(0.33, 0.5, 0.29, 0.48, 0.0, 360.0)],
        1 => vec![vec![[0.14, 0.20], [0.38, 0.02], [0.38, 0.98]]],
        2 => {
            let mut t = arco(0.33, 0.30, 0.28, 0.28, 190.0, 385.0);
            t.extend([[0.04, 0.98], [0.64, 0.98]]);
            vec![t]
        }
        3 => vec![
            arco(0.31, 0.26, 0.26, 0.24, 200.0, 450.0),
            arco(0.31, 0.73, 0.30, 0.25, 270.0, 520.0),
        ],
        4 => vec![vec![[0.50, 0.98], [0.50, 0.02], [0.03, 0.70], [0.65, 0.70]]],
        5 => {
            let mut t = vec![[0.58, 0.02], [0.13, 0.02], [0.09, 0.45]];
            t.extend(arco(0.31, 0.68, 0.31, 0.30, 225.0, 500.0));
            vec![t]
        }
        6 => vec![
            arco(0.33, 0.68, 0.29, 0.30, 0.0, 360.0),
            vec![[0.05, 0.64], [0.14, 0.30], [0.48, 0.02]],
        ],
        7 => vec![vec![[0.03, 0.02], [0.63, 0.02], [0.24, 0.98]]],
        8 => vec![
            arco(0.33, 0.25, 0.24, 0.23, 0.0, 360.0),
            arco(0.33, 0.73, 0.29, 0.25, 0.0, 360.0),
        ],
        _ => vec![
            arco(0.33, 0.32, 0.29, 0.30, 0.0, 360.0),
            vec![[0.61, 0.36], [0.52, 0.70], [0.18, 0.98]],
        ],
    }
}

/// Los puntos del número, uno por celda y dos de grueso, con su tono: el amanecer lo cruza de lado a lado.
fn puntos_del_numero(cielo: &Cielo, anio: u32) -> Vec<([f32; 2], f32)> {
    let ([ancho, alto], [cx, cy], lado) = (
        medida_del_numero(cielo),
        centro_del_numero(cielo),
        cielo.lado,
    );
    let grueso = if alto > 120.0 { 2 } else { 1 };
    let mut celdas = std::collections::BTreeSet::new();
    let cifras = anio.to_string();
    // Un año de otra cantidad de cifras también queda en medio.
    let empieza = cx - ancho * cifras.len() as f32 / 8.0;
    for (i, cifra) in cifras.chars().filter_map(|c| c.to_digit(10)).enumerate() {
        let x0 = empieza + alto * CIFRA * i as f32;
        for trazo in trazos(cifra) {
            for par in trazo.windows(2) {
                let (a, b) = (par[0], par[1]);
                let largo = (b[0] - a[0]).hypot(b[1] - a[1]) * alto;
                let n = (largo / lado * 2.5).ceil().max(1.0) as usize;
                for k in 0..=n {
                    let u = k as f32 / n as f32;
                    let x = x0 + (a[0] + (b[0] - a[0]) * u) * alto;
                    let y = cy - alto * 0.5 + (a[1] + (b[1] - a[1]) * u) * alto;
                    let (ix, iy) = ((x / lado).floor() as i32, (y / lado).floor() as i32);
                    for dy in 0..grueso {
                        for dx in 0..grueso {
                            celdas.insert((ix + dx, iy + dy));
                        }
                    }
                }
            }
        }
    }
    celdas
        .into_iter()
        .map(|(ix, iy)| {
            let en = [(ix as f32 + 0.5) * lado, (iy as f32 + 0.5) * lado];
            (en, ((en[0] - empieza) / ancho).clamp(0.0, 1.0))
        })
        .collect()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn cielo(ancho: f32) -> Cielo {
        let lateral = if ancho > 700.0 { 232.0 } else { 0.0 };
        let panel = [lateral, 56.0, ancho - lateral - 8.0, 736.0];
        let medio = panel[0] + panel[2] * 0.5;
        let cabe = (panel[2] - 40.0).min(820.0);
        Cielo {
            ventana: [ancho, 800.0],
            panel,
            mar: 620.0,
            cristal: Some([medio - cabe * 0.5, 483.0, cabe, 102.0]),
            ella: Some([medio - 86.0, 272.0, 172.0, 150.0]),
            lado: 3.5,
        }
    }

    fn a(cielo: Cielo, segundo: f32) -> Fuegos {
        let mut f = Fuegos::nuevos(cielo, 2027);
        f.avanzar(0.0);
        while f.segundo() < segundo {
            f.avanzar(1.0 / 60.0);
        }
        f
    }

    fn encendidos(f: &Fuegos) -> usize {
        f.imagen()
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[0] > 60)
            .count()
    }

    #[test]
    fn empieza_y_acaba_sin_nada_en_el_cielo() {
        for ancho in [1280.0, 390.0] {
            assert_eq!(
                encendidos(&Fuegos::nuevos(cielo(ancho), 2027)),
                0,
                "{ancho}"
            );
            assert!(
                encendidos(&a(cielo(ancho), 1.6)) > 300,
                "{ancho}: no se ven"
            );
            let mut ultimo = a(cielo(ancho), DURA - 0.03);
            assert!(
                encendidos(&ultimo) < 12,
                "{ancho}: queda {}",
                encendidos(&ultimo)
            );
            assert!(!ultimo.avanzar(0.2));
        }
    }

    #[test]
    fn antes_del_numero_hay_un_latido_de_silencio() {
        let mut f = a(cielo(1280.0), ULTIMO - 0.12);
        assert_eq!(f.momento(), Momento::Silencio);
        let en_silencio = encendidos(&f);
        while f.momento() != Momento::Numero {
            f.avanzar(1.0 / 60.0);
        }
        f.avanzar(0.25);
        f.avanzar(0.25);
        f.avanzar(0.2);
        assert!(
            en_silencio * 8 < encendidos(&f),
            "{en_silencio} y {}",
            encendidos(&f)
        );
    }

    #[test]
    fn a_60_y_a_120_fotogramas_es_lo_mismo() {
        let mut uno = Fuegos::nuevos(cielo(1280.0), 2027);
        let mut otro = Fuegos::nuevos(cielo(1280.0), 2027);
        for _ in 0..180 {
            uno.avanzar(2.0 * PASO);
            otro.avanzar(PASO);
            otro.avanzar(PASO);
        }
        assert_eq!(uno.imagen(), otro.imagen());
    }

    /// El número cabe entre lo de arriba y ella, y cada año sale el suyo.
    #[test]
    fn el_numero_cabe_y_cada_anio_es_el_suyo() {
        for ancho in [2560.0, 1280.0, 900.0, 390.0] {
            let c = cielo(ancho);
            for anio in [2027, 2031, 2048, 2069] {
                let puntos = puntos_del_numero(&c, anio);
                assert!(puntos.len() > 120, "{ancho} {anio}");
                let [x, y, w, _] = c.panel;
                let hasta = c.ella.expect("está")[1];
                assert!(
                    puntos
                        .iter()
                        .all(|([px, py], _)| *px > x && *px < x + w && *py > y && *py < hasta),
                    "{ancho} {anio}: se sale"
                );
            }
        }
        let c = cielo(1280.0);
        assert_ne!(puntos_del_numero(&c, 2027), puntos_del_numero(&c, 2028));
    }

    /// Nada atraviesa el borde de arriba del cristal al caer: bota o resbala hasta salirse por un lado.
    #[test]
    fn lo_que_cae_no_entra_en_el_cristal_por_arriba() {
        let c = cielo(1280.0);
        let [x, y, w, _] = c.cristal.expect("está");
        let mut f = Fuegos::nuevos(c, 2027);
        let mut toques = 0;
        while f.avanzar(PASO) {
            for g in f.gotas.iter().filter(|g| g.toca > 0) {
                toques += 1;
                let encima = g.en[0] > x + 1.0 && g.en[0] < x + w - 1.0;
                assert!(!encima || g.en[1] <= y, "a {}: {:?}", f.segundo(), g.en);
            }
        }
        assert!(toques > 100, "nadie da en el cristal");
    }

    #[test]
    fn alguna_gota_cae_junto_a_ella() {
        let mut f = a(cielo(1280.0), DURA - 0.1);
        assert!(f.cerca() > 0);
        assert_eq!(f.cerca(), 0, "ya se ha dicho");
    }
}
