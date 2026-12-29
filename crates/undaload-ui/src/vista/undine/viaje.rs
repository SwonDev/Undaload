//! El viaje de Undine entre su sitio grande y el pequeño: se tira de cabeza, baja a brazadas y al llegar remonta y se
//! pone de pie. Aquí no se dibuja nada suyo: se dice dónde está, hacia dónde mira y qué deja en el agua.

use std::f32::consts::{PI, TAU};

use super::trazo::{Camara, P, Trazo, suave};

/// De dónde a dónde va, en unidades de la rejilla del viaje, y a qué tamaño sale y llega.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viaje {
    pub de: P,
    pub a: P,
    pub sale: f32,
    pub llega: f32,
    /// Lo que iba girada, si ya venía nadando: da la vuelta desde ahí, sin ponerse de pie.
    pub viene: Option<f32>,
}

/// Brazadas de un viaje, y cuánto manda cada una en la velocidad: empuja y se deja llevar.
const BRAZADAS: f32 = 3.0;
const EMPUJE: f32 = 0.62;
/// Lo que tarda en salir: antes de tirarse coge impulso.
const SALIDA: f32 = 0.10;
/// El sitio de la figura que se toma por centro.
const CENTRO: P = [0.0, 0.2];

fn en_medio_giro(a: f32) -> f32 {
    (a + PI).rem_euclid(TAU) - PI
}

impl Viaje {
    /// El camino: sale hacia donde apunta la cabeza, que de pie es hacia arriba, se vuelca y llega remontando desde
    /// abajo, para acabar otra vez de pie.
    fn camino(&self) -> [P; 4] {
        let (dx, dy) = (self.a[0] - self.de[0], self.a[1] - self.de[1]);
        let largo = dx.hypot(dy);
        let lado = if dx > 0.25 * largo { 1.0 } else { -1.0 };
        // Subiendo ya va hacia arriba: ni se vuelca ni tiene que remontar.
        let baja = suave(-0.5, 0.5, dy / largo.max(1e-3));
        let de = match self.viene {
            Some(giro) => {
                let tira = 0.34 * largo;
                [
                    self.de[0] + tira * giro.sin(),
                    self.de[1] - tira * giro.cos(),
                ]
            }
            None => [
                self.de[0] + lado * (0.10 + 0.16 * baja) * largo,
                self.de[1] - (0.30 * largo).clamp(0.3, 1.15),
            ],
        };
        let a = [
            self.a[0] - lado * (0.06 + 0.12 * baja) * largo,
            self.a[1] + ((0.30 + 0.08 * baja) * largo).clamp(0.3, 1.25),
        ];
        [self.de, de, a, self.a]
    }

    /// Lo andado, sin las brazadas: de 0 a 1.
    fn andado(&self, u: f32) -> f32 {
        if self.viene.is_some() {
            // Ya venía con impulso: no se para a cogerlo.
            1.0 - (1.0 - u.clamp(0.0, 1.0)).powi(2)
        } else {
            suave(SALIDA, 1.0, u)
        }
    }

    /// Por dónde va la brazada, en radianes: en cada vuelta entera, lo más fuerte del empujón.
    pub fn brazada(&self, u: f32) -> f32 {
        TAU * BRAZADAS * self.andado(u)
    }

    /// Lo andado a brazadas: corre al empujar y se frena al deslizarse, sin volver nunca atrás.
    fn avance(&self, u: f32) -> f32 {
        self.andado(u) + EMPUJE * self.brazada(u).sin() / (TAU * BRAZADAS)
    }

    fn sitio(&self, u: f32) -> P {
        let (s, [a, b, c, d]) = (self.avance(u), self.camino());
        let r = 1.0 - s;
        let mut p = [0, 1].map(|i| {
            r * r * r * a[i] + 3.0 * r * r * s * b[i] + 3.0 * r * s * s * c[i] + s * s * s * d[i]
        });
        if self.viene.is_none() {
            // Coge impulso.
            p[1] += 0.10 * self.sale * (suave(0.0, 1.0, u / SALIDA * 0.6) * suave(0.22, 0.06, u));
        }
        // Al llegar se pasa un poco y se asienta.
        p[1] -= 0.09 * self.llega * suave(0.80, 0.91, u) * suave(1.0, 0.92, u);
        p
    }

    /// Hacia dónde va la cabeza: 0, arriba.
    fn rumbo(&self, u: f32) -> f32 {
        let (s, [a, b, c, d]) = (self.avance(u), self.camino());
        let r = 1.0 - s;
        let v = [0, 1]
            .map(|i| r * r * (b[i] - a[i]) + 2.0 * r * s * (c[i] - b[i]) + s * s * (d[i] - c[i]));
        let an = v[0].atan2(-v[1]);
        let nada = self.nada(u);
        // Por el lado por el que se vuelca: así no pasa de golpe de un lado al otro.
        let an = if self.a[0] - self.de[0] <= 0.0 && an > 0.6 * PI {
            an - TAU
        } else {
            an
        };
        an * nada
    }

    /// Hacia dónde va, con lo que pesa: un cuerpo no gira de golpe, y empieza a volverse un poco antes.
    fn se_vuelve(&self, u: f32) -> f32 {
        let ahora = self.rumbo(u);
        let hondo = 0.075_f32.min(u).min(1.0 - u);
        let lejos: f32 = [-1.0, -0.66, -0.33, 0.33, 0.66, 1.0]
            .iter()
            .map(|k| en_medio_giro(self.rumbo(u + k * hondo) - ahora))
            .sum();
        ahora + lejos / 7.0
    }

    /// Cómo se la ve en ese momento, de 0 a 1.
    pub fn camara(&self, u: f32) -> Camara {
        let e = suave(0.0, 1.0, self.avance(u));
        let (nada, brazada) = (self.nada(u), self.brazada(u));
        Camara {
            en: self.sitio(u),
            centro: CENTRO,
            tamano: self.sale + (self.llega - self.sale) * e,
            // La cabeza cabecea con cada empujón.
            giro: self.se_vuelve(u) + 0.10 * nada * (brazada + 0.6).sin(),
            vuelta: 1.0 - nada * (0.16 + 0.08 * (brazada * 0.5).sin()),
            cerca: 1.0 - 0.08 * nada,
        }
    }

    /// A dónde mira: antes de tirarse, a donde va; nadando, por delante de la cabeza.
    pub fn mira(&self, u: f32) -> P {
        let (dx, dy) = (self.a[0] - self.de[0], self.a[1] - self.de[1]);
        let largo = dx.hypot(dy).max(1e-3);
        let nada = self.nada(u);
        let antes = (1.0 - nada) * suave(0.30, 0.02, u);
        [antes * dx / largo, antes * dy / largo - 0.7 * nada]
    }

    /// Lo que las piernas van por detrás de la cabeza: siguen por donde ella iba hace un momento.
    pub fn dobla(&self, u: f32, hace: f32) -> f32 {
        let antes = (u - hace).max(0.0);
        en_medio_giro(self.se_vuelve(antes) - self.se_vuelve(u)).clamp(-1.1, 1.1)
    }

    /// La esquina de arriba y la de abajo de todo lo que recorre, con ella y su estela dentro.
    pub fn ocupa(&self) -> (P, P) {
        let (mut min, mut max) = ([f32::MAX; 2], [f32::MIN; 2]);
        for i in 0..=48 {
            let c = self.camara(i as f32 / 48.0);
            for eje in 0..2 {
                min[eje] = min[eje].min(c.en[eje] - 1.95 * c.tamano);
                max[eje] = max[eje].max(c.en[eje] + 1.95 * c.tamano);
            }
        }
        (min, max)
    }

    /// Cuánto nada: al salir y al llegar se pone de pie.
    pub fn nada(&self, u: f32) -> f32 {
        let sale = if self.viene.is_some() {
            1.0
        } else {
            suave(0.03, 0.22, u)
        };
        sale * suave(0.985, 0.80, u)
    }

    /// Las burbujas y las crestas que deja por donde ha pasado.
    pub fn estela(&self, z: &mut Trazo, u: f32, t: f32) {
        z.mirar_desde(Camara::QUIETA);
        let vive = suave(0.02, 0.14, u) * suave(1.0, 0.86, u);
        for lado in [-1.0, 1.0] {
            // Sale de las puntas del vestido, donde estaban hace un momento, y se va abriendo.
            let camino: Vec<P> = (0..14)
                .map(|i| {
                    let i = i as f32;
                    let antes = (u - 0.016 - i * 0.013).max(0.0);
                    let abre = lado * (0.13 + 0.018 * i + 0.04 * (t * 6.0 - i * 0.9).sin());
                    self.camara(antes).lleva([abre, 1.52])
                })
                .collect();
            z.linea(&camino, 0.75 * vive * self.camara(u).cerca, 0.8, true);
        }
        for i in 0..26 {
            // Cada una nace donde estaba ella, sube y se deshace.
            let i = i as f32;
            let nace = (i + 0.5) / 26.0;
            let edad = u - nace;
            if !(0.0..0.34).contains(&edad) {
                continue;
            }
            let c = self.camara(nace);
            let azar = |k: f32| ((i * 12.9898 + k * 78.233).sin() * 43_758.547).fract();
            let r = (0.030 + 0.045 * azar(1.0).abs()) * c.tamano * (1.0 - edad / 0.34);
            // Salen de la cara y de las manos, con cada empujón.
            let [x, y] = c.lleva([0.0, 0.1]);
            let [x, y] = [
                x + 0.55 * azar(2.0) * c.tamano + 0.03 * (t * 5.0 + i).sin(),
                y + 0.45 * azar(3.0) * c.tamano - 1.5 * edad,
            ];
            z.mancha([x, y], [r, r], 1.1 * c.cerca);
            z.mancha([x + 0.15 * r, y + 0.15 * r], [r * 0.62, r * 0.62], 0.10);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BAJA: Viaje = Viaje {
        de: [6.0, 1.5],
        a: [1.5, 4.5],
        sale: 1.0,
        llega: 0.48,
        viene: None,
    };
    const SUBE: Viaje = Viaje {
        de: BAJA.a,
        a: BAJA.de,
        sale: 0.48,
        llega: 1.0,
        viene: None,
    };
    const RECTO: Viaje = Viaje {
        a: [5.9, 5.0],
        ..BAJA
    };

    fn pasos(v: &Viaje) -> Vec<(f32, Camara)> {
        (0..=240)
            .map(|i| (i as f32 / 240.0, v.camara(i as f32 / 240.0)))
            .collect()
    }

    #[test]
    fn sale_y_llega_de_frente_derecha_y_a_su_tamano() {
        for v in [BAJA, SUBE, RECTO] {
            for (u, sitio, tamano) in [(0.0, v.de, v.sale), (1.0, v.a, v.llega)] {
                let c = v.camara(u);
                assert!(
                    (c.en[0] - sitio[0]).hypot(c.en[1] - sitio[1]) < 1e-3,
                    "{u}: {:?}",
                    c.en
                );
                assert!(
                    (c.tamano - tamano).abs() < 1e-3 && c.giro.abs() < 1e-3,
                    "{u}: {c:?}"
                );
                assert!(
                    c.vuelta > 0.99 && c.cerca > 0.99 && v.nada(u) < 1e-3,
                    "{u}: {c:?}"
                );
            }
        }
    }

    /// La cabeza va delante: apunta a donde se mueve, y al bajar, hacia abajo.
    #[test]
    fn va_de_cabeza_y_no_da_saltos() {
        for v in [BAJA, SUBE, RECTO] {
            let todos = pasos(&v);
            for par in todos.windows(2) {
                let ((u, a), (_, b)) = (par[0], par[1]);
                let (dx, dy) = (b.en[0] - a.en[0], b.en[1] - a.en[1]);
                let paso = dx.hypot(dy);
                assert!(paso < 0.12, "{u}: {paso}");
                assert!(
                    en_medio_giro(b.giro - a.giro).abs() < 0.16,
                    "{u}: {} {}",
                    a.giro,
                    b.giro
                );
                if v.nada(u) > 0.98 && paso > 0.004 {
                    let hacia = dx.atan2(-dy);
                    assert!(
                        en_medio_giro(hacia - a.giro).abs() < 0.5,
                        "{u}: va hacia {hacia} y mira hacia {}",
                        a.giro
                    );
                }
            }
            let cae = todos.iter().filter(|(_, c)| c.giro.cos() < -0.5).count();
            assert_eq!(cae > 70, v.a[1] > v.de[1], "de cabeza, {cae} de 240");
        }
        let (min, max) = BAJA.ocupa();
        assert!(
            min[0] < BAJA.a[0] && max[0] > BAJA.de[0] && min[1] < BAJA.de[1] && max[1] > BAJA.a[1]
        );
    }

    /// Corre con cada brazada y se desliza entre una y otra, sin ir nunca hacia atrás.
    #[test]
    fn avanza_a_brazadas() {
        let anda: Vec<f32> = (0..=240).map(|i| BAJA.avance(i as f32 / 240.0)).collect();
        assert!(anda.windows(2).all(|p| p[1] >= p[0] - 1e-5));
        let corre: Vec<f32> = anda.windows(2).map(|p| p[1] - p[0]).collect();
        let empujones = corre
            .windows(3)
            .filter(|p| p[1] > p[0] && p[1] >= p[2] && p[1] > 0.004)
            .count();
        assert!((2..=4).contains(&empujones), "{empujones}");
    }

    /// Si cambia de idea nadando, gira desde como estaba.
    #[test]
    fn se_da_la_vuelta_desde_como_iba() {
        let antes = BAJA.camara(0.5);
        let v = Viaje {
            de: antes.en,
            sale: antes.tamano,
            viene: Some(antes.giro),
            ..SUBE
        };
        let luego = v.camara(0.0);
        assert!((luego.en[0] - antes.en[0]).hypot(luego.en[1] - antes.en[1]) < 1e-3);
        assert!(en_medio_giro(luego.giro - antes.giro).abs() < 0.12);
        assert!(v.camara(1.0).giro.abs() < 1e-3);
    }
}
