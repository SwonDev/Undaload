//! El trazo del mar para dibujar una figura: formas que tapan lo de detrás, con una cresta de puntos en el filo y
//! un relleno que se apaga. Sale una rejilla con lo que lleva cada punto; pintarla es cosa de `undine.wgsl`.

/// Un sitio de la figura, en unidades suyas.
pub type P = [f32; 2];

/// Distancia, en puntos de la rejilla, a la que ya no se nota el filo.
const LEJOS: f32 = 5.0;
/// Lo largo que puede ser un trozo recto de una curva, en puntos: con más se notaría.
const RECTO: f32 = 1.5;

/// Cómo se dibuja una forma. Las medidas, en puntos de la rejilla.
#[derive(Clone, Copy, Debug)]
pub struct Forma {
    /// Densidad del relleno.
    pub cuerpo: f32,
    /// Fuerza de la cresta, y cuánto tarda en apagarse hacia dentro.
    pub cresta: f32,
    pub ancho: f32,
    /// Lo que queda de cresta en el filo que no mira a la luz.
    pub sombra: f32,
    /// Hueco que deja alrededor, para despegarse de lo de detrás.
    pub aire: f32,
}

/// Desde dónde se la mira: dónde queda, a qué tamaño, cuánto se inclina y hacia qué lado se vuelve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camara {
    /// A dónde va el sitio de la figura que se toma por centro.
    pub en: P,
    pub centro: P,
    pub tamano: f32,
    pub giro: f32,
    /// Coseno de lo que se ha vuelto sobre sí misma: 1, de frente; -1, de espaldas.
    pub vuelta: f32,
    /// Lo que se ve: lejos, el agua se la come.
    pub cerca: f32,
}

impl Camara {
    pub const QUIETA: Self = Self {
        en: [0.0, 0.0],
        centro: [0.0, 0.0],
        tamano: 1.0,
        giro: 0.0,
        vuelta: 1.0,
        cerca: 1.0,
    };

    /// A dónde va a parar un punto de la figura.
    pub fn lleva(&self, [x, y]: P) -> P {
        // De canto no desaparece: sigue teniendo cuerpo.
        let ancho = self.vuelta.signum() * self.vuelta.abs().max(0.46);
        let (x, y) = ((x - self.centro[0]) * ancho, y - self.centro[1]);
        let (s, c) = self.giro.sin_cos();
        [
            self.en[0] + (x * c - y * s) * self.tamano,
            self.en[1] + (x * s + y * c) * self.tamano,
        ]
    }

    /// De espaldas no se le ve la cara.
    pub fn de_espaldas(&self) -> bool {
        self.vuelta < 0.0
    }
}

/// La rejilla: densidad y espuma de cada punto.
pub struct Trazo {
    pub columnas: usize,
    pub filas: usize,
    /// Lado de un punto y esquina de arriba a la izquierda, en unidades de la figura.
    lado: f32,
    origen: P,
    /// Cómo se pone la figura antes de pasarla a puntos.
    camara: Camara,
    puntos: Vec<[f32; 2]>,
    /// De trabajo: el camino hasta el filo más cercano, y su largo al cuadrado.
    dx: Vec<f32>,
    dy: Vec<f32>,
    lejos: Vec<f32>,
    sitios: Vec<P>,
    cruces: Vec<f32>,
    curva: Vec<P>,
}

pub fn suave(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Una curva que pasa por todos los puntos, en trozos rectos tan largos como se pueda sin que se note.
fn por(puntos: &[P], cerrada: bool, sale: &mut Vec<P>) {
    sale.clear();
    let n = puntos.len();
    // `mas` va un punto por delante, para no contar por debajo de cero.
    let de = |i: usize, mas: usize| {
        puntos[if cerrada {
            (i + mas + n - 1) % n
        } else {
            (i + mas).saturating_sub(1).min(n - 1)
        }]
    };
    for i in 0..if cerrada { n } else { n - 1 } {
        let [a, b, c, d] = [de(i, 0), de(i, 1), de(i, 2), de(i, 3)];
        let largo = (c[0] - b[0]).hypot(c[1] - b[1]);
        let tramos = (largo / RECTO).ceil().clamp(1.0, 12.0) as usize;
        for k in 0..tramos {
            let t = k as f32 / tramos as f32;
            sale.push([0, 1].map(|j| {
                0.5 * (2.0 * b[j]
                    + (c[j] - a[j]) * t
                    + (2.0 * a[j] - 5.0 * b[j] + 4.0 * c[j] - d[j]) * t * t
                    + (3.0 * b[j] - a[j] - 3.0 * c[j] + d[j]) * t * t * t)
            }));
        }
    }
    if !cerrada {
        sale.extend(puntos.last());
    }
}

/// Los puntos de una fila que se miran a la vez.
const BLOQUE: usize = 8;

/// Un trozo recto de curva: dónde empieza, hacia dónde va y uno partido por su largo al cuadrado.
struct Trozo {
    a: P,
    e: P,
    uno: f32,
}

impl Trozo {
    /// Se queda con el camino hasta este trozo en los puntos de la fila que lo tengan más cerca que lo de antes.
    /// `primero` es el sitio del primero de ellos.
    #[inline]
    fn acercar(&self, primero: P, dx: &mut [f32], dy: &mut [f32], lejos: &mut [f32]) {
        let (bx, rx) = dx.as_chunks_mut::<BLOQUE>();
        let (by, ry) = dy.as_chunks_mut::<BLOQUE>();
        let (bl, rl) = lejos.as_chunks_mut::<BLOQUE>();
        let van = bx.len() * BLOQUE;
        for (k, ((dx, dy), lejos)) in bx.iter_mut().zip(by).zip(bl).enumerate() {
            for i in 0..BLOQUE {
                self.uno_mas(
                    primero,
                    k * BLOQUE + i,
                    &mut dx[i],
                    &mut dy[i],
                    &mut lejos[i],
                );
            }
        }
        // Solo si la rejilla es más estrecha que un bloque.
        for (i, ((dx, dy), lejos)) in rx.iter_mut().zip(ry).zip(rl).enumerate() {
            self.uno_mas(primero, van + i, dx, dy, lejos);
        }
    }

    /// Sin raíces ni saltos: así el compilador hace varios puntos a la vez.
    #[inline(always)]
    fn uno_mas(&self, [x, y]: P, i: usize, dx: &mut f32, dy: &mut f32, lejos: &mut f32) {
        let (a, e) = (self.a, self.e);
        let (wx, wy) = (x + i as f32 - a[0], y - a[1]);
        let h = ((wx * e[0] + wy * e[1]) * self.uno).clamp(0.0, 1.0);
        let (px, py) = (wx - e[0] * h, wy - e[1] * h);
        let l = px * px + py * py;
        let gana = l < *lejos;
        *dx = if gana { px } else { *dx };
        *dy = if gana { py } else { *dy };
        *lejos = if gana { l } else { *lejos };
    }
}

impl Trazo {
    pub fn nuevo(columnas: usize, filas: usize, lado: f32, origen: P) -> Self {
        Self {
            columnas,
            filas,
            lado,
            origen,
            camara: Camara::QUIETA,
            puntos: vec![[0.0; 2]; columnas * filas],
            dx: vec![0.0; columnas * filas],
            dy: vec![0.0; columnas * filas],
            lejos: vec![0.0; columnas * filas],
            sitios: Vec::new(),
            cruces: Vec::new(),
            curva: Vec::new(),
        }
    }

    pub fn limpiar(&mut self) {
        self.puntos.fill([0.0; 2]);
    }

    pub fn mirar_desde(&mut self, camara: Camara) {
        self.camara = camara;
    }

    /// De unidades de la figura a puntos de la rejilla.
    fn en(&self, p: P) -> P {
        let p = self.camara.lleva(p);
        [
            (p[0] - self.origen[0]) / self.lado,
            (p[1] - self.origen[1]) / self.lado,
        ]
    }

    /// Las columnas y filas que toca una caja, con `margen` alrededor.
    fn caja(&self, min: P, max: P, margen: f32) -> [usize; 4] {
        let tope = |x: f32, n: usize| x.clamp(0.0, n as f32) as usize;
        [
            tope(min[0] - margen, self.columnas),
            tope(max[0] + margen + 1.0, self.columnas),
            tope(min[1] - margen, self.filas),
            tope(max[1] + margen + 1.0, self.filas),
        ]
    }

    /// Deja en `cerca` la distancia a la curva de lo que está a menos de `alcance`, y devuelve lo que ocupa.
    fn medir(&mut self, puntos: &[P], cerrada: bool, alcance: f32) -> [usize; 4] {
        let mut curva = std::mem::take(&mut self.curva);
        self.sitios.clear();
        for p in puntos {
            let p = self.en(*p);
            self.sitios.push(p);
        }
        por(&self.sitios, cerrada, &mut curva);
        let (min, max) = curva
            .iter()
            .fold(([f32::MAX; 2], [f32::MIN; 2]), |(a, b), p| {
                (
                    [a[0].min(p[0]), a[1].min(p[1])],
                    [b[0].max(p[0]), b[1].max(p[1])],
                )
            });
        let toda = self.caja(min, max, alcance);
        for y in toda[2]..toda[3] {
            self.lejos[y * self.columnas + toda[0]..y * self.columnas + toda[1]]
                .fill(alcance * alcance);
        }
        let n = curva.len();
        for i in 0..if cerrada { n } else { n - 1 } {
            let (a, b) = (curva[i], curva[(i + 1) % n]);
            let e = [b[0] - a[0], b[1] - a[1]];
            let largo = (e[0] * e[0] + e[1] * e[1]).max(1e-9);
            let [x0, x1, y0, y1] = self.caja(
                [a[0].min(b[0]), a[1].min(b[1])],
                [a[0].max(b[0]), a[1].max(b[1])],
                alcance,
            );
            let trozo = Trozo {
                a,
                e,
                uno: 1.0 / largo,
            };
            // A esa altura solo llega hasta ahí: el resto de la fila está más lejos que `alcance` y no puede ganar.
            let (izquierda, derecha) = (a[0].min(b[0]), a[0].max(b[0]));
            let (arriba, abajo) = (a[1].min(b[1]), a[1].max(b[1]));
            for y in y0..y1 {
                let alto = y as f32 + 0.5;
                let falta = (arriba - alto).max(alto - abajo).max(0.0);
                let cabe = (alcance * alcance - falta * falta).max(0.0).sqrt() + 1.0;
                let de = ((izquierda - cabe).max(0.0) as usize).max(x0);
                let hasta = ((derecha + cabe + 1.0).max(0.0) as usize).min(x1);
                if de >= hasta {
                    continue;
                }
                // En bloques enteros, aunque se pase por los lados: lo que sobra tampoco gana.
                let largo = (hasta - de).next_multiple_of(BLOQUE);
                let de = de.min(self.columnas.saturating_sub(largo));
                let fila =
                    y * self.columnas + de..y * self.columnas + (de + largo).min(self.columnas);
                trozo.acercar(
                    [de as f32 + 0.5, alto],
                    &mut self.dx[fila.clone()],
                    &mut self.dy[fila.clone()],
                    &mut self.lejos[fila],
                );
            }
        }
        self.curva = curva;
        toda
    }

    /// Una forma cerrada, que tapa lo que tenga detrás. `queda` dice cuánto se ve en cada sitio.
    pub fn forma(&mut self, puntos: &[P], f: Forma, queda: impl Fn(P) -> f32) {
        let [x0, x1, y0, y1] = self.medir(puntos, true, LEJOS);
        let fondo = f.cuerpo * (0.55 + 0.45 * (-LEJOS / 11.0).exp())
            + f.cresta * f.sombra * (-(LEJOS - 0.44) / f.ancho).exp();
        for y in y0..y1 {
            // Por dónde cruza esta fila la curva: entre un cruce y el siguiente se está dentro.
            let alto = y as f32 + 0.5;
            self.cruces.clear();
            let n = self.curva.len();
            for i in 0..n {
                let (a, b) = (self.curva[i], self.curva[(i + 1) % n]);
                if (a[1] > alto) != (b[1] > alto) {
                    self.cruces
                        .push(a[0] + (alto - a[1]) * (b[0] - a[0]) / (b[1] - a[1]));
                }
            }
            self.cruces.sort_by(f32::total_cmp);
            let mut pasados = 0;
            for x in x0..x1 {
                let aqui = x as f32 + 0.5;
                while pasados < self.cruces.len() && self.cruces[pasados] <= aqui {
                    pasados += 1;
                }
                let dentro = pasados % 2 == 1;
                let i = y * self.columnas + x;
                let (d, l) = ([self.dx[i], self.dy[i]], self.lejos[i].sqrt());
                if !dentro && l > f.aire + 1.0 {
                    continue;
                }
                let hondo = if dentro { l } else { -l };
                let signo = if dentro { -1.0 } else { 1.0 };
                let p = [
                    self.origen[0] + aqui * self.lado,
                    self.origen[1] + alto * self.lado,
                ];
                let queda = queda(p);
                let tapa = suave(-0.5, 0.5, hondo) * queda;
                let punto = &mut self.puntos[i];
                if f.aire > 0.0 {
                    let deja = 1.0 - suave(-f.aire - 1.0, -f.aire, hondo) * queda;
                    *punto = punto.map(|k| k * deja);
                }
                if l >= LEJOS {
                    // Lejos del filo todo es relleno.
                    *punto = [
                        punto[0] + (fondo - punto[0]) * queda,
                        punto[1] * (1.0 - queda),
                    ];
                    continue;
                }
                let bajo = hondo.max(0.0);
                let mira = d.map(|k| k / l.max(1e-4) * signo);
                // La luz viene de arriba a la izquierda, como en el mar.
                let luz = (0.15 - 0.45 * mira[0] - 0.95 * mira[1]).clamp(0.0, 1.0);
                let cresta =
                    (-(bajo - 0.44).max(0.0) / f.ancho).exp() * (f.sombra + (1.0 - f.sombra) * luz);
                let cerca = self.camara.cerca;
                let cresta = cresta * cerca;
                let masa =
                    f.cuerpo * cerca * (0.55 + 0.45 * (-bajo / 11.0).exp()) + f.cresta * cresta;
                *punto = [
                    punto[0] + (masa - punto[0]) * tapa,
                    punto[1] + (cresta - punto[1]) * tapa,
                ];
            }
        }
    }

    /// Una cresta suelta: un mechón, una pestaña, la boca. Con `punta`, se afila en los extremos.
    pub fn linea(&mut self, puntos: &[P], fuerza: f32, ancho: f32, punta: bool) {
        if fuerza <= 0.02 {
            return;
        }
        let [x0, x1, y0, y1] = self.medir(puntos, false, 2.0 + 2.0 * ancho);
        let ultimo = self.curva.len() - 1;
        let (ini, fin) = (self.curva[0], self.curva[ultimo]);
        let largo = (ini[0] - fin[0]).hypot(ini[1] - fin[1]).max(1.0);
        for y in y0..y1 {
            for x in x0..x1 {
                let i = y * self.columnas + x;
                let l = (self.lejos[i].sqrt() - 0.24).max(0.0) / ancho;
                let mut f = fuerza * self.camara.cerca * (-l * l).exp();
                if punta {
                    let a = |p: P| (x as f32 + 0.5 - p[0]).hypot(y as f32 + 0.5 - p[1]) / largo;
                    f *= 0.35 + 0.65 * suave(0.0, 0.16, a(ini)) * suave(0.0, 0.24, a(fin));
                }
                let punto = &mut self.puntos[i];
                *punto = [punto[0].max(f), punto[1].max(f)];
            }
        }
    }

    /// Una mancha redonda de densidad `fuerza`; con cero, un hueco.
    pub fn mancha(&mut self, [cx, cy]: P, [rx, ry]: P, fuerza: f32) {
        if rx <= 0.0 || ry <= 0.0 {
            return;
        }
        let c = self.en([cx, cy]);
        let medida = self.camara.tamano / self.lado;
        let ancho = self.camara.vuelta.abs().max(0.46);
        let fuerza = fuerza * self.camara.cerca;
        let r = [rx * medida * ancho, ry * medida];
        let [x0, x1, y0, y1] =
            self.caja([c[0] - r[0], c[1] - r[1]], [c[0] + r[0], c[1] + r[1]], 1.0);
        for y in y0..y1 {
            for x in x0..x1 {
                let k = ((x as f32 + 0.5 - c[0]) / r[0]).hypot((y as f32 + 0.5 - c[1]) / r[1]);
                let m = suave(0.5, -0.5, (k - 1.0) * r[0].min(r[1]));
                let punto = &mut self.puntos[y * self.columnas + x];
                *punto = [
                    punto[0] + (fuerza - punto[0]) * m,
                    punto[1] + (fuerza.min(1.0) - punto[1]) * m,
                ];
            }
        }
    }

    /// Apaga lo dibujado hasta ahora según baja de `de` a `a`; con `cuanto` a 1, del todo.
    pub fn apagar(&mut self, de: f32, a: f32, cuanto: f32) {
        if cuanto <= 0.0 {
            return;
        }
        for (i, p) in self.puntos.iter_mut().enumerate() {
            let y = self.origen[1] + ((i / self.columnas) as f32 + 0.5) * self.lado;
            let queda = 1.0 - cuanto * suave(de, a, y);
            *p = p.map(|k| k * queda);
        }
    }

    /// Sin nada que la corte: se apaga hacia los lados y hacia abajo.
    pub fn deshacer_bordes(&mut self) {
        let (w, h) = (self.columnas as f32, self.filas as f32);
        for (i, p) in self.puntos.iter_mut().enumerate() {
            let (x, y) = (
                (i % self.columnas) as f32 + 0.5,
                (i / self.columnas) as f32 + 0.5,
            );
            let queda = suave(0.0, 0.10, x / w) * suave(1.0, 0.92, x / w) * suave(1.0, 0.92, y / h);
            *p = p.map(|k| k * queda);
        }
    }

    /// Lo dibujado, para `undine.wgsl`: en rojo, la densidad partida por [`TOPE`]; en verde, la espuma. Lleva una fila
    /// más, con un medio exacto, para que sepa si los números le llegan cambiados.
    pub fn imagen(&self) -> (u32, u32, Vec<u8>) {
        let byte = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
        let puntos = self
            .puntos
            .iter()
            .flat_map(|[d, e]| [byte(d / TOPE), byte(*e), 0, 255])
            .chain([128, 128, 128, 255].repeat(self.columnas))
            .collect();
        (self.columnas as u32, self.filas as u32 + 1, puntos)
    }
}

/// La densidad más alta que se guarda. Es la misma en `undine.wgsl`.
pub const TOPE: f32 = 1.4;

#[cfg(test)]
mod tests {
    use super::*;

    /// La cuenta sin atajos: cada punto de la caja contra cada trozo de la curva.
    fn sin_atajos(z: &Trazo, curva: &[P], cerrada: bool, alcance: f32) -> Vec<[u32; 3]> {
        let n = curva.len();
        let mut sale = vec![[0.0, 0.0, alcance * alcance]; z.columnas * z.filas];
        for i in 0..if cerrada { n } else { n - 1 } {
            let (a, b) = (curva[i], curva[(i + 1) % n]);
            let e = [b[0] - a[0], b[1] - a[1]];
            let uno = 1.0 / (e[0] * e[0] + e[1] * e[1]).max(1e-9);
            for (i, sale) in sale.iter_mut().enumerate() {
                let wx = (i % z.columnas) as f32 + 0.5 - a[0];
                let wy = (i / z.columnas) as f32 + 0.5 - a[1];
                let h = ((wx * e[0] + wy * e[1]) * uno).clamp(0.0, 1.0);
                let (px, py) = (wx - e[0] * h, wy - e[1] * h);
                let l = px * px + py * py;
                if l < sale[2] {
                    *sale = [px, py, l];
                }
            }
        }
        sale.into_iter().map(|p| p.map(f32::to_bits)).collect()
    }

    #[test]
    fn por_bloques_sale_lo_mismo_bit_a_bit() {
        let mut azar = 7_u32;
        let mut suerte = move |tope: f32| {
            azar = azar.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (azar >> 8) as f32 / (1_u32 << 24) as f32 * tope
        };
        for (columnas, filas) in [(61, 47), (64, 80), (5, 30)] {
            for vuelta in 0..40 {
                let mut z = Trazo::nuevo(columnas, filas, 1.0, [0.0; 2]);
                // Algunas se salen por los lados.
                let puntos: Vec<P> = (0..3 + vuelta % 7)
                    .map(|_| {
                        [
                            suerte(columnas as f32 * 1.4) - columnas as f32 * 0.2,
                            suerte(filas as f32 * 1.4) - filas as f32 * 0.2,
                        ]
                    })
                    .collect();
                let (cerrada, alcance) = (vuelta % 2 == 0, [LEJOS, 2.8][vuelta % 2]);
                let [x0, x1, y0, y1] = z.medir(&puntos, cerrada, alcance);
                let bien = sin_atajos(&z, &z.curva, cerrada, alcance);
                for y in y0..y1 {
                    for x in x0..x1 {
                        let i = y * columnas + x;
                        // Donde no llega ninguno, el camino no se mira.
                        let suyo = [z.dx[i], z.dy[i], z.lejos[i]].map(f32::to_bits);
                        assert_eq!(
                            suyo[2], bien[i][2],
                            "{columnas}×{filas}, {vuelta}: {x}, {y}"
                        );
                        if z.lejos[i] < alcance * alcance {
                            assert_eq!(suyo, bien[i], "{columnas}×{filas}, {vuelta}: {x}, {y}");
                        }
                    }
                }
            }
        }
    }
}
