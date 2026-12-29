//! Agua en dos dimensiones (FLIP): las gotas llevan la velocidad, y una malla que se rehace en cada paso no deja que
//! se compriman. Se mide en «altos»: 1 es lo que mide de alto la zona, con el suelo en `y = 1`.

/// Celdas de la malla por alto.
const FINA: usize = 64;
/// Lo que hay a la izquierda de la vista, donde se levanta la ola, y por encima, donde salta.
const ATRAS: f32 = 2.4;
const ENCIMA: f32 = 0.75;
/// Vueltas que se dan para que el agua no se comprima, y cuánto se pasa de largo en cada una.
const VUELTAS: usize = 24;
const EMPUJON: f32 = 1.88;
/// Gotas por celda en reposo.
const REPOSO: f32 = 4.0;
/// Lo que conserva cada gota de su propio movimiento: con menos, el agua parece miel.
const VIVEZA: f32 = 0.97;
const GRAVEDAD: f32 = 2.5;

/// Las medidas de la ola antes de entrar, para una vista de `ancho` 1,5.
const ALTA: f32 = 1.42;
const LARGA: f32 = 1.9;
const EMPUJE: f32 = 1.42;
/// Cuánto más deprisa va la cresta que el pie: por eso se adelanta y cae.
const LABIO: f32 = 0.62;
/// Lo que mide la lámina que hay en el suelo y se retira hacia la ola.
pub(crate) const LAMINA: f32 = 0.075;
/// A qué velocidad se va el agua por el suelo.
const ESCURRE: f32 = 1.30;

#[derive(Clone, Copy)]
pub(crate) struct Gota {
    pub x: f32,
    pub y: f32,
    vx: f32,
    vy: f32,
    /// En qué capa del agua nació: así se ve cómo se enrollan.
    pub veta: f32,
    pub espuma: f32,
    /// Lo que brilla su espuma: ninguna es igual.
    pub chispa: f32,
}

/// Un trozo de lo que se lleva: quieto en su sitio hasta que le llega el agua.
#[derive(Clone, Copy)]
pub(crate) struct Resto {
    pub x: f32,
    pub y: f32,
    vx: f32,
    vy: f32,
    pub suelto: bool,
    pub tono: f32,
}

/// Una celda de una malla y lo que hay desde su esquina.
struct Sitio {
    x: usize,
    y: usize,
    fx: f32,
    fy: f32,
}

impl Sitio {
    /// Las cuatro celdas de alrededor y lo que pesa cada una.
    fn vecinas(&self, alto: usize) -> [(usize, f32); 4] {
        let k = self.x * alto + self.y;
        let (x, y) = (self.fx, self.fy);
        [
            (k, (1.0 - x) * (1.0 - y)),
            (k + alto, x * (1.0 - y)),
            (k + 1, (1.0 - x) * y),
            (k + alto + 1, x * y),
        ]
    }
}

/// Una componente de la velocidad, en su malla: cuánta, cuánta había antes de la presión y con cuántas gotas.
struct Corriente {
    v: Vec<f32>,
    antes: Vec<f32>,
    peso: Vec<f32>,
    /// Dónde cae en la celda: en el lado o en el centro.
    en: [f32; 2],
}

impl Corriente {
    fn nueva(celdas: usize, en: [f32; 2]) -> Self {
        Self {
            v: vec![0.0; celdas],
            antes: vec![0.0; celdas],
            peso: vec![0.0; celdas],
            en,
        }
    }

    fn vaciar(&mut self) {
        self.v.fill(0.0);
        self.peso.fill(0.0);
    }

    fn sumar(&mut self, sitio: &Sitio, alto: usize, valor: f32) {
        for (k, w) in sitio.vecinas(alto) {
            self.v[k] += w * valor;
            self.peso[k] += w;
        }
    }

    fn repartir(&mut self) {
        for (v, peso) in self.v.iter_mut().zip(&self.peso) {
            if *peso > 0.0 {
                *v /= peso;
            }
        }
    }

    /// La que hay en un sitio y la que había, solo con lo que tiene agua.
    fn leer(&self, sitio: &Sitio, alto: usize) -> [f32; 2] {
        let (mut ahora, mut antes, mut total) = (0.0, 0.0, 0.0);
        for (k, w) in sitio.vecinas(alto) {
            if self.peso[k] > 0.0 {
                ahora += w * self.v[k];
                antes += w * self.antes[k];
                total += w;
            }
        }
        if total > 0.0 {
            [ahora / total, antes / total]
        } else {
            [0.0; 2]
        }
    }
}

pub(crate) struct Gotas {
    pub todas: Vec<Gota>,
    pub restos: Vec<Resto>,
    ancho: f32,
    empuje: f32,
    dx: f32,
    nx: usize,
    ny: usize,
    /// La primera celda de debajo del suelo y la primera de detrás de la pared.
    suelo: usize,
    pared: usize,
    u: Corriente,
    v: Corriente,
    /// Cuántas gotas hay en cada celda.
    llena: Vec<f32>,
    moja: Vec<bool>,
    /// Donde hay algo que el agua se va a llevar, lo que le queda de resistencia.
    aguanta: Vec<f32>,
    mojadas: Vec<(usize, usize)>,
    t: f32,
    semilla: u32,
}

pub(crate) fn suave(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Lo que mide la lámina en `x`: no es un espejo.
pub(crate) fn lamina(x: f32, vaiven: f32) -> f32 {
    LAMINA * (1.0 + 0.25 * (9.0 * x + vaiven).sin() + 0.15 * (23.0 * x + 1.0 + 1.7 * vaiven).sin())
}

impl Gota {
    pub fn deprisa(&self) -> f32 {
        self.vx.hypot(self.vy)
    }
}

impl Gotas {
    /// La ola a punto de entrar por la izquierda de una vista de `ancho`. `filas`, lo que se va a llevar.
    pub fn nueva(ancho: f32, filas: &[[f32; 4]]) -> Self {
        let dx = 1.0 / FINA as f32;
        let nx = ((ATRAS + ancho) / dx).ceil() as usize + 2;
        let ny = ((1.0 + ENCIMA) / dx).ceil() as usize + 2;
        // Una hilera de más: así siempre hay vecinas.
        let celdas = (nx + 1) * ny + 1;
        let mut suya = Self {
            todas: Vec::new(),
            restos: Vec::new(),
            ancho,
            // Cruza en lo mismo una ventana ancha que una estrecha.
            empuje: EMPUJE * (ancho / 1.5).powf(0.8),
            dx,
            nx,
            ny,
            suelo: ((1.0 + ENCIMA) / dx) as usize + 1,
            pared: ((ATRAS + ancho) / dx) as usize + 1,
            u: Corriente::nueva(celdas, [0.0, 0.5]),
            v: Corriente::nueva(celdas, [0.5, 0.0]),
            llena: vec![0.0; celdas],
            moja: vec![false; celdas],
            aguanta: vec![0.0; celdas],
            mojadas: Vec::new(),
            t: 0.0,
            semilla: 7,
        };
        suya.levantar();
        suya.extender();
        suya.poner(filas);
        suya
    }

    fn azar(&mut self) -> f32 {
        self.semilla ^= self.semilla << 13;
        self.semilla ^= self.semilla >> 17;
        self.semilla ^= self.semilla << 5;
        self.semilla as f32 / u32::MAX as f32
    }

    /// Un lomo largo con la cara cóncava, que por arriba va más deprisa que por abajo.
    fn levantar(&mut self) {
        let paso = self.dx * 0.5;
        let columnas = ((ATRAS + 0.1) / paso) as usize;
        for i in 4..columnas {
            let x = i as f32 * paso - ATRAS;
            for j in 0..((ALTA + 0.02) / paso) as usize {
                let h = j as f32 * paso;
                let k = h / ALTA;
                let cara = -0.10 - 0.20 * (std::f32::consts::PI * k.powf(0.8)).sin() + 0.02 * k;
                let detras = cara - x;
                let techo = ALTA * (1.0 - 0.50 * suave(0.10, LARGA, detras))
                    - 0.10 * suave(0.12, 0.0, detras);
                if detras <= 0.0 || h >= techo {
                    continue;
                }
                let (a, b) = (self.azar() - 0.5, self.azar() - 0.5);
                let sube = 1.21 * self.empuje * suave(0.45, 0.0, detras) * (1.0 - k) * k;
                self.todas.push(Gota {
                    x: x + a * paso,
                    y: 1.0 - h + b * paso,
                    vx: self.empuje
                        * (0.72 + LABIO * k * k)
                        * (1.0 - 0.28 * suave(0.2, LARGA, detras)),
                    vy: -sube,
                    veta: detras * 1.3 + 0.55 * h,
                    espuma: 0.5 * suave(0.10, 0.0, techo - h),
                    chispa: 0.5 + a,
                });
            }
        }
    }

    /// La lámina del suelo, que ya va hacia la ola.
    fn extender(&mut self) {
        let paso = self.dx * 0.5;
        for i in 0..((self.ancho + 0.12) / paso) as usize {
            let x = i as f32 * paso - 0.12;
            for j in 0..(lamina(x, 0.0) / paso) as usize {
                let (a, b) = (self.azar() - 0.5, self.azar() - 0.5);
                self.todas.push(Gota {
                    x: x + a * paso,
                    y: 1.0 - (j as f32 + 0.25) * paso + b * paso,
                    vx: -0.55,
                    vy: 0.0,
                    veta: 0.3 * x,
                    espuma: 0.0,
                    chispa: 0.5 + a,
                });
            }
        }
    }

    /// Lo que se va a llevar: frena el agua mientras aguanta y después se va en trozos.
    fn poner(&mut self, filas: &[[f32; 4]]) {
        const TROZOS: usize = 2_600;
        const POR_ALTO: f32 = 3_600.0;
        let area: f32 = filas.iter().map(|f| f[2] * f[3]).sum();
        let cuantos = (area * POR_ALTO).min(TROZOS as f32) / area.max(1e-6);
        for &[x, y, w, h] in filas {
            for _ in 0..(w * h * cuantos) as usize {
                let (a, b, tono) = (self.azar(), self.azar(), self.azar());
                self.restos.push(Resto {
                    x: x + a * w,
                    y: y + b * h,
                    vx: 0.0,
                    vy: 0.0,
                    suelto: false,
                    tono,
                });
            }
            let (a, b) = (
                self.sitio(x, y, [0.5; 2]),
                self.sitio(x + w, y + h, [0.5; 2]),
            );
            for i in a.x..=b.x {
                self.aguanta[i * self.ny + a.y..=i * self.ny + b.y].fill(1.0);
            }
        }
    }

    fn sitio(&self, x: f32, y: f32, en: [f32; 2]) -> Sitio {
        let x = ((x + ATRAS) / self.dx - en[0] + 1.0).clamp(0.0, self.nx as f32 - 1.001);
        let y = ((y + ENCIMA) / self.dx - en[1] + 1.0).clamp(0.0, self.ny as f32 - 1.001);
        Sitio {
            x: x as usize,
            y: y as usize,
            fx: x.fract(),
            fy: y.fract(),
        }
    }

    fn a_la_malla(&mut self) {
        self.u.vaciar();
        self.v.vaciar();
        self.llena.fill(0.0);
        self.moja.fill(false);
        for i in 0..self.todas.len() {
            let g = self.todas[i];
            let (en_u, en_v) = (
                self.sitio(g.x, g.y, self.u.en),
                self.sitio(g.x, g.y, self.v.en),
            );
            self.u.sumar(&en_u, self.ny, g.vx);
            self.v.sumar(&en_v, self.ny, g.vy);
            let suya = self.sitio(g.x, g.y, [0.0; 2]);
            self.moja[suya.x * self.ny + suya.y] = true;
            for (k, w) in self.sitio(g.x, g.y, [0.5; 2]).vecinas(self.ny) {
                self.llena[k] += w;
            }
        }
        self.u.repartir();
        self.v.repartir();
    }

    /// Segundos que tarda en llegar al otro lado.
    fn cruza(&self) -> f32 {
        self.ancho / self.empuje
    }

    fn escurre(&self) -> f32 {
        ESCURRE * suave(0.66 * self.cruza(), 1.15 * self.cruza(), self.t)
    }

    /// Después de chocar, la pared se abre y el agua se va también por ahí.
    fn abierta(&self) -> bool {
        self.t > 1.22 * self.cruza()
    }

    fn bordes(&mut self) {
        let cruza = self.cruza();
        let fondo = self.escurre();
        let sale = 1.3 * ESCURRE * suave(1.22 * cruza, 1.6 * cruza, self.t);
        for x in 0..self.nx {
            self.v.v[x * self.ny + self.suelo..(x + 1) * self.ny].fill(fondo);
        }
        for x in self.pared..self.nx {
            self.u.v[x * self.ny..(x + 1) * self.ny].fill(sale);
        }
        for v in &mut self.u.v[self.ny..2 * self.ny] {
            *v = v.max(0.0);
        }
    }

    /// Reparte lo que entra y sale de cada celda hasta que cuadra.
    fn cuadrar(&mut self) {
        let ny = self.ny;
        self.mojadas.clear();
        for x in 1..self.pared.min(self.nx - 1) {
            for y in 1..self.suelo.min(ny - 1) {
                if self.moja[x * ny + y] {
                    self.mojadas.push((x, y));
                }
            }
        }
        let (u, v) = (&mut self.u.v, &mut self.v.v);
        for _ in 0..VUELTAS {
            for &(x, y) in &self.mojadas {
                let k = x * ny + y;
                let izquierda = f32::from(x > 1);
                let derecha = f32::from(x + 1 < self.pared);
                let abajo = f32::from(y + 1 < self.suelo);
                let sale = u[k + ny] - u[k] + v[k + 1] - v[k];
                // Donde se han amontonado, se separan.
                let sobra = (self.llena[k] - REPOSO).max(0.0);
                let presion = (5.4 * sobra * self.dx - sale) / (izquierda + derecha + 1.0 + abajo);
                let presion = presion * EMPUJON;
                u[k] -= izquierda * presion;
                u[k + ny] += derecha * presion;
                v[k] -= presion;
                v[k + 1] += abajo * presion;
            }
        }
    }

    pub fn mover(&mut self, dt: f32) {
        self.t += dt;
        for g in &mut self.todas {
            g.vy += GRAVEDAD * dt;
        }
        self.a_la_malla();
        self.bordes();
        self.u.antes.copy_from_slice(&self.u.v);
        self.v.antes.copy_from_slice(&self.v.v);
        self.cuadrar();
        self.llevar_las_gotas(dt);
        self.llevar_los_restos(dt);
    }

    fn llevar_las_gotas(&mut self, dt: f32) {
        let abierta = self.abierta();
        for i in 0..self.todas.len() {
            let g = self.todas[i];
            let [u, u0] = self.u.leer(&self.sitio(g.x, g.y, self.u.en), self.ny);
            let [v, v0] = self.v.leer(&self.sitio(g.x, g.y, self.v.en), self.ny);
            let vx = VIVEZA * (g.vx + u - u0) + (1.0 - VIVEZA) * u;
            let vy = VIVEZA * (g.vy + v - v0) + (1.0 - VIVEZA) * v;
            let suya = self.sitio(g.x, g.y, [0.5; 2]);
            let k = suya.x * self.ny + suya.y;
            let topa = f32::from(self.aguanta[k] > 0.0);
            self.aguanta[k] -= 0.012 * topa;
            let golpe = ((vx - g.vx).abs() + (vy - g.vy).abs()) / dt;
            let rompe =
                suave(9.0, 34.0, golpe) + 0.30 * suave(2.2, 0.8, self.llena[k]) + 0.9 * topa;
            let g = &mut self.todas[i];
            g.vx = vx * (1.0 - 0.10 * topa);
            g.vy = vy - 16.0 * topa * dt * (g.chispa - 0.35);
            g.x += vx * dt;
            g.y += vy * dt;
            g.espuma = (g.espuma + dt * (9.0 * rompe - 2.8 * g.espuma)).clamp(0.0, 1.0);
            let tope = self.ancho - 0.002;
            if g.x > tope && !abierta {
                g.x = tope;
                g.vx = g.vx.min(0.0);
            }
            if g.x < -ATRAS + self.dx {
                g.x = -ATRAS + self.dx;
                g.vx = g.vx.max(0.0);
            }
        }
        let (ancho, techo) = (self.ancho + 0.02, self.dx - ENCIMA);
        if self.escurre() > 0.0 {
            self.todas
                .retain(|g| g.y < 1.0 && g.x < ancho && g.y > techo);
            return;
        }
        self.todas.retain(|g| g.x < ancho && g.y > techo);
        for g in &mut self.todas {
            if g.y > 0.999 {
                g.y = 0.999;
                g.vy = g.vy.min(0.0);
            }
        }
    }

    fn llevar_los_restos(&mut self, dt: f32) {
        let abierta = self.abierta();
        for i in 0..self.restos.len() {
            let r = self.restos[i];
            let suya = self.sitio(r.x, r.y, [0.5; 2]);
            let hay = self.llena[suya.x * self.ny + suya.y];
            if !r.suelto && hay < 1.2 {
                continue;
            }
            let [u, _] = self.u.leer(&self.sitio(r.x, r.y, self.u.en), self.ny);
            let [v, _] = self.v.leer(&self.sitio(r.x, r.y, self.v.en), self.ny);
            let r = &mut self.restos[i];
            r.suelto = true;
            if hay > 0.8 {
                // Dentro del agua van con ella, y flotan. Los hay más pesados.
                let coge = 1.0 - (-dt * (9.0 + 14.0 * r.tono)).exp();
                r.vx += (u - r.vx) * coge;
                r.vy += (v - 0.10 - r.vy) * coge;
            } else {
                r.vy += GRAVEDAD * dt;
            }
            r.x += r.vx * dt;
            r.y += r.vy * dt;
            if r.x > self.ancho - 0.004 && !abierta {
                r.x = self.ancho - 0.004;
                r.vx = 0.0;
            }
        }
        let ancho = self.ancho;
        self.restos.retain(|r| r.y < 1.0 && r.x < ancho);
    }
}
