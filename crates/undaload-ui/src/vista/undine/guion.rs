//! Lo que hace Undine cuando ayuda a encontrar: se asoma si una búsqueda no da nada, y si le piden que busque webs, coge
//! aire, bucea mientras dura el trabajo y sube con una botella por cada tanda que vale. Aquí está el guion y lo que se
//! dibuja de más; quien la enseña es `gesto`. Solo sabe en qué punto está el trabajo, no qué trabajo es.

use std::f32::consts::{PI, TAU};

use super::adornos::Adorno;
use super::figura::{self, HONDO, MAR_AL_PECHO, Momento, Pose};
use super::trazo::{Forma, P, Trazo, suave};

/// En qué punto está lo que se le ha pedido.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Gesto {
    /// Una búsqueda no ha dado nada: se asoma y se ofrece.
    #[default]
    Asoma,
    /// La primera vez que se ven.
    Saluda,
    /// Ha preguntado y espera la respuesta.
    Ofrece,
    /// La persona marca lo que le gusta.
    Elige,
    /// Está buscando y aún no vale ninguna.
    Busca,
    /// Está buscando, y ya valen tantas.
    Trae(u8),
    /// En pausa, o parada por la persona.
    Espera,
    /// Ha terminado, con algo.
    Acaba,
    /// Ha terminado, sin nada.
    Nada,
    /// Se vuelve al agua, como salió.
    Vuelve,
}

impl Gesto {
    fn trabaja(self) -> bool {
        matches!(self, Self::Busca | Self::Trae(_))
    }

    /// ¿Es seguir con lo mismo?
    fn sigue(self, antes: Self) -> bool {
        self == antes || self.trabaja() && antes.trabaja()
    }
}

/// Metida del todo: ni la bola del pelo se ve bajo el agua.
const DENTRO: f32 = -0.32;
/// Las veces que sube como mucho: las botellas son un gesto, no la cuenta.
const SUBIDAS: usize = 5;
/// Dónde queda flotando cada botella.
const SITIOS: [P; SUBIDAS] = [
    [1.02, 0.50],
    [-1.30, 0.50],
    [1.42, 0.52],
    [-1.00, 0.56],
    [1.23, 0.62],
];
/// Lo que tarda en coger aire, lo que bucea como poco antes de subir, y lo que está arriba con la botella.
const AIRE: f32 = 0.45;
const BUCEA: f32 = 1.3;
const ARRIBA: f32 = 1.2;
/// Entre una burbuja y otra, lo que tarda en llegar arriba y lo que dura al reventar.
const CADA: f32 = 0.13;
const SUBE: f32 = 0.60;
const REVIENTA: f32 = 0.30;
/// Lo que tarda en saludar, desde el mar en calma.
const SALUDO: f32 = 4.2;
/// Lo que tarda en hundirse al irse, y hasta que tampoco queda agua.
const HUNDE: f32 = 0.32;
const IDA: f32 = 0.44;

/// Un sitio al que va, y lo que tarda.
#[derive(Clone, Copy)]
struct Altura {
    de: f32,
    a: f32,
    va: f32,
    dura: f32,
}

impl Altura {
    fn ahora(self) -> f32 {
        self.de + (self.a - self.de) * suave(0.0, 1.0, self.va / self.dura)
    }

    /// Desde donde esté: se le puede cambiar de idea a medias.
    fn ir(&mut self, a: f32, dura: f32) {
        if self.a != a {
            *self = Self {
                de: self.ahora(),
                a,
                va: 0.0,
                dura,
            };
        }
    }
}

struct Burbuja {
    nace: P,
    radio: f32,
    va: f32,
    giro: f32,
}

/// El guion: qué toca ahora y por dónde va.
pub(super) struct Guion {
    gesto: Gesto,
    /// Lo que lleva con este gesto, y el tiempo de todo.
    lleva: f32,
    t: f32,
    altura: Altura,
    /// Lo que lleva buceando y cuánto se ve el rastro.
    bajo: f32,
    rastro: f32,
    falta: f32,
    /// Lo que lleva abajo desde la última vez que subió.
    hundida: f32,
    burbujas: Vec<Burbuja>,
    nacidas: u32,
    /// Lo que lleva cada botella desde que se empezó a sacar.
    botellas: Vec<f32>,
    /// Las de la vez anterior, que se van al fondo, y lo que llevan.
    viejas: (usize, f32),
    /// Las que valían la última vez que subió, y lo que lleva de esta subida.
    valian: u8,
    sube: Option<f32>,
}

impl Guion {
    pub(super) fn nuevo(gesto: Gesto) -> Self {
        // En el primer encuentro y al asomarse sale del agua; en lo demás, ya estaba.
        let desde = match gesto {
            Gesto::Saluda | Gesto::Asoma => DENTRO,
            _ => 1.0,
        };
        Self {
            gesto,
            lleva: 0.0,
            t: 0.0,
            altura: Altura {
                de: desde,
                a: desde,
                va: 1.0,
                dura: 1.0,
            },
            bajo: 0.0,
            rastro: 0.0,
            falta: 0.0,
            hundida: 0.0,
            burbujas: Vec::new(),
            nacidas: 0,
            botellas: Vec::new(),
            viejas: (0, 0.0),
            valian: 0,
            sube: None,
        }
    }

    /// Empieza bajo el agua: acaba de meterse en otra pantalla.
    pub(super) fn hundida(mut self) -> Self {
        (self.altura.de, self.altura.a) = (DENTRO, DENTRO);
        self
    }

    /// ¿Se ha ido del todo?
    pub(super) fn ida(&self) -> bool {
        self.gesto == Gesto::Vuelve && self.lleva >= IDA
    }

    /// Cuánto se ve de todo: al irse, cuando ya está dentro, se retira también el agua.
    pub(super) fn queda(&self) -> f32 {
        if self.gesto == Gesto::Vuelve {
            1.0 - suave(HUNDE - 0.04, IDA, self.lleva)
        } else {
            1.0
        }
    }

    /// ¿Ha dicho ya hola?
    pub(super) fn saludado(&self) -> bool {
        self.gesto != Gesto::Saluda || self.lleva >= SALUDO
    }

    /// ¿Ha salido ya a decirlo?
    pub(super) fn saludando(&self) -> bool {
        self.gesto != Gesto::Saluda || self.lleva >= 2.7
    }

    fn cambiar(&mut self, gesto: Gesto) {
        if !gesto.sigue(self.gesto) {
            // Una pausa no es empezar otra vez.
            if gesto.trabaja() && self.gesto != Gesto::Espera {
                self.viejas = (self.botellas.len(), 0.0);
                self.botellas.clear();
                self.valian = 0;
            }
            (self.lleva, self.hundida) = (0.0, 0.0);
            self.sube = None;
        }
        self.gesto = gesto;
    }

    /// Con «Reducir movimiento»: ya como acaba, sin pasar por el camino.
    pub(super) fn de_golpe(&mut self, gesto: Gesto) {
        self.cambiar(gesto);
        self.lleva = f32::MAX;
        self.altura = Altura {
            de: 1.0,
            a: 1.0,
            va: 1.0,
            dura: 1.0,
        };
        (self.rastro, self.sube) = (0.0, None);
        self.burbujas.clear();
        if let Gesto::Trae(valen) = gesto {
            self.valian = valen;
        }
        self.viejas = (0, f32::MAX);
        let tiene = usize::from(self.valian).min(SUBIDAS);
        self.botellas = vec![f32::MAX; tiene.max(self.botellas.len())];
    }

    /// Avanza. Dice si hace falta otro fotograma.
    pub(super) fn avanzar(&mut self, dt: f32, gesto: Gesto) -> bool {
        self.cambiar(gesto);
        self.lleva += dt;
        self.t += dt;
        self.altura.va += dt;
        self.viejas.1 += dt;
        for b in &mut self.botellas {
            *b += dt;
        }
        match self.gesto {
            Gesto::Asoma if self.lleva < 2.3 => self.altura.ir(0.5, 0.8),
            Gesto::Saluda if self.lleva < 1.1 => {}
            Gesto::Saluda if self.lleva < 2.7 => self.altura.ir(0.48, 0.7),
            Gesto::Busca | Gesto::Trae(_) => self.trabajar(dt),
            Gesto::Vuelve => self.altura.ir(DENTRO, HUNDE),
            Gesto::Acaba if self.botellas.is_empty() => {
                // Ha acabado antes de que le diera tiempo a subir.
                self.botellas.push(0.0);
                self.altura.ir(1.0, 0.6);
            }
            _ => self.altura.ir(1.0, 0.7),
        }
        self.bucear(dt);
        let quieta = match self.gesto {
            Gesto::Busca | Gesto::Trae(_) => false,
            Gesto::Saluda => self.lleva > SALUDO + 1.0,
            Gesto::Vuelve => self.ida(),
            _ => self.lleva > 5.0,
        };
        !quieta || !self.burbujas.is_empty()
    }

    fn trabajar(&mut self, dt: f32) {
        if let Some(va) = &mut self.sube {
            *va += dt;
            if *va < ARRIBA {
                self.altura.ir(1.0, 0.55);
            } else {
                self.sube = None;
            }
            return;
        }
        if self.lleva > AIRE {
            self.altura.ir(DENTRO, 0.75);
        }
        let Gesto::Trae(valen) = self.gesto else {
            return;
        };
        if valen > self.valian && self.hundida > BUCEA && self.botellas.len() < SUBIDAS {
            self.valian = valen;
            self.botellas.push(0.0);
            (self.sube, self.hundida) = (Some(0.0), 0.0);
        }
    }

    fn bucear(&mut self, dt: f32) {
        let abajo = self.gesto.trabaja() && self.sube.is_none() && self.altura.ahora() < -0.1;
        if abajo && self.rastro <= 0.0 {
            (self.bajo, self.falta) = (0.0, 0.0);
        }
        let hacia = if abajo { dt } else { -dt };
        self.rastro = (self.rastro + hacia / 0.25).clamp(0.0, 1.0);
        if self.rastro > 0.0 {
            self.bajo += dt;
        }
        if abajo {
            self.hundida += dt;
            self.falta -= dt;
            if self.falta <= 0.0 {
                self.falta += CADA;
                self.soltar(por_donde(self.bajo));
            }
        }
        // Antes de la primera vez que se la ve, tres burbujas dicen que hay alguien.
        if self.gesto == Gesto::Saluda && self.nacidas < 3 {
            let cuando = 0.25 + 0.28 * self.nacidas as f32;
            if self.lleva >= cuando {
                self.soltar([[0.10, 1.25], [-0.06, 1.25], [0.16, 1.25]][self.nacidas as usize]);
            }
        }
        for b in &mut self.burbujas {
            b.va += dt;
        }
        self.burbujas.retain(|b| b.va < SUBE + REVIENTA);
    }

    fn soltar(&mut self, nace: P) {
        let k = self.nacidas;
        self.burbujas.push(Burbuja {
            nace,
            radio: 0.034 + 0.034 * ((k * 7 % 5) as f32 / 4.0),
            va: 0.0,
            giro: k as f32,
        });
        self.nacidas += 1;
    }

    /// Cómo tiene que estar, y con qué.
    pub(super) fn toca(&self) -> (Pose, Adorno) {
        const Q: Pose = Pose {
            gota: 0.0,
            ..Pose::QUIETA
        };
        let calla = Pose {
            sonrie: 0.1,
            cejas: 0.6,
            ..Q
        };
        let contenta = Pose {
            cejas: 0.9,
            sonrie: 1.0,
            abre: 0.7,
            ..Q
        };
        let con_lupa = Pose {
            mira: [0.0, 0.1],
            cabeza: 0.12,
            cejas: 0.9,
            sonrie: 0.9,
            abre: 0.6,
            derecho: [0.54, 0.58, 0.70, 0.20],
            izquierdo: [-0.50, 0.66, -0.74, 0.52],
            ..Q
        };
        let hacia = |lado: f32| Pose {
            mira: [lado, 0.0],
            vuelve: 0.8 * lado,
            cabeza: 0.06 * lado,
            ..calla
        };
        // Los brazos abiertos, a ver qué le dicen.
        let ofrece = Pose {
            cabeza: 0.10,
            abre: 0.5,
            izquierdo: [-0.52, 0.66, -0.78, 0.50],
            derecho: [0.52, 0.66, 0.78, 0.50],
            ..contenta
        };
        let sin_nada = |p: Pose| (p, Adorno::Nada);
        let v = self.lleva;
        match self.gesto {
            Gesto::Asoma if v < 0.8 => sin_nada(Pose {
                mira: [0.0, -0.2],
                ..calla
            }),
            Gesto::Asoma if v < 1.5 => sin_nada(hacia(-1.0)),
            Gesto::Asoma if v < 2.4 => sin_nada(hacia(1.0)),
            Gesto::Asoma => (con_lupa, Adorno::Lupa),
            Gesto::Saluda if v < 2.0 => sin_nada(hacia(-0.9)),
            Gesto::Saluda if v < 2.4 => sin_nada(hacia(0.9)),
            // La ha visto.
            Gesto::Saluda if v < 2.9 => sin_nada(Pose {
                mira: [0.0, 0.1],
                cejas: 1.0,
                ..calla
            }),
            Gesto::Saluda if v < SALUDO => (
                Pose {
                    derecho: [0.62, 0.36, 0.78, -0.14],
                    ..contenta
                },
                Adorno::Saluda,
            ),
            Gesto::Saluda | Gesto::Ofrece => sin_nada(ofrece),
            Gesto::Vuelve => sin_nada(contenta),
            Gesto::Elige => sin_nada(Pose {
                mira: [0.0, 0.9],
                cabeza: 0.06,
                ..contenta
            }),
            // Sin movimiento no bucea: busca con la lupa.
            Gesto::Busca | Gesto::Trae(_) if self.lleva == f32::MAX => (con_lupa, Adorno::Lupa),
            Gesto::Busca | Gesto::Trae(_) => sin_nada(self.trabajando(contenta)),
            Gesto::Espera => sin_nada(Pose {
                sonrie: 0.4,
                cejas: 0.3,
                ..Q
            }),
            Gesto::Acaba if self.botellas.last().is_some_and(|b| *b < ARRIBA) => {
                sin_nada(self.levanta(contenta))
            }
            Gesto::Acaba => sin_nada(Pose {
                cabeza: 0.08,
                ..contenta
            }),
            Gesto::Nada if v < 2.2 => {
                // Se escurre la punta del pelo, tranquila.
                let e = 0.05 * (v * 9.0).sin() * suave(0.9, 1.1, v) * (1.0 - suave(1.9, 2.1, v));
                sin_nada(Pose {
                    cabeza: 0.16,
                    vuelve: 0.4,
                    mira: [0.8, 0.5],
                    sonrie: 0.35,
                    cejas: 0.3,
                    parpado: 0.75,
                    izquierdo: [-0.10, 0.70, 0.56 - e, 0.50],
                    derecho: [0.66, 0.44, 0.74 + e, 0.36],
                    ..Q
                })
            }
            Gesto::Nada => (con_lupa, Adorno::Lupa),
        }
    }

    fn trabajando(&self, contenta: Pose) -> Pose {
        if self.sube.is_some()
            || self.rastro > 0.0 && self.botellas.last().is_some_and(|b| *b < 0.3)
        {
            return self.levanta(contenta);
        }
        // Coge aire.
        Pose {
            abre: 0.0,
            sonrie: -0.1,
            cejas: 0.8,
            parpado: 0.15,
            izquierdo: [-0.42, 0.62, -0.16, 0.44],
            derecho: [0.42, 0.62, 0.16, 0.44],
            ..contenta
        }
    }

    /// Con la botella en alto, cada vez en una mano.
    fn levanta(&self, contenta: Pose) -> Pose {
        let alza = Pose {
            cejas: 1.0,
            abre: 1.0,
            mira: [0.35, -0.8],
            izquierdo: [-0.44, 0.68, -0.62, 0.52],
            derecho: [0.56, 0.40, 0.70, -0.12],
            ..contenta
        };
        if self.botellas.len() % 2 == 1 {
            return alza;
        }
        Pose {
            mira: [-0.35, -0.8],
            izquierdo: [-0.60, 0.40, -0.78, -0.10],
            derecho: [0.44, 0.68, 0.62, 0.52],
            ..alza
        }
    }

    /// La dibuja con lo suyo: el rastro bajo el agua, las burbujas, las gotas y las botellas.
    pub(super) fn dibujar(&self, z: &mut Trazo, pose: &Pose, m: &Momento) {
        let sale = self.altura.ahora();
        let m = Momento {
            t: self.t,
            mar: MAR_AL_PECHO,
            sale,
            lomo: [por_donde(self.bajo)[0], 0.115 * self.rastro],
            ..*m
        };
        figura::dibujar(z, pose, &m);
        // Lo que se hunde se pierde bajo el agua: si no, su pelo asomaría junto a lo que haya escrito debajo.
        z.apagar(1.0, 1.2, 1.0 - suave(0.45, 0.85, sale));
        z.apagar(1.22, 1.29, ((1.0 - sale) * 20.0).min(1.0));
        self.estela(z);
        for b in &self.burbujas {
            burbuja(z, b);
        }
        if self.gesto == Gesto::Nada {
            for k in 0..9 {
                let v = (self.lleva - 1.0 - k as f32 * 0.11) / 0.45;
                if (0.0..1.0).contains(&v) {
                    let x = 0.72 + 0.03 * ((k * 5 % 4) as f32 - 1.5);
                    z.mancha([x, 0.48 + 0.24 * v * v], [0.016, 0.024], 1.5);
                }
            }
        }
        let hondo = 1.1 * suave(0.0, 0.7, self.viejas.1);
        if hondo < 1.1 {
            for [x, y] in SITIOS.into_iter().take(self.viejas.0) {
                botella(z, [x, y + hondo], 0.30 * x.signum(), 0.78, self.t);
            }
        }
        for (k, va) in self.botellas.iter().enumerate() {
            // De la mano al agua, con un salto corto; y ahí se queda flotando.
            let lado = if k % 2 == 0 { 1.0 } else { -1.0 };
            let v = suave(0.95, 1.45, *va);
            let hunde = if v > 0.0 {
                0.0
            } else {
                (1.0 - sale).powi(2) * HONDO
            };
            let mece = self.t * 1.6 + k as f32 * 2.1;
            let (a, b) = ([0.76 * lado, -0.30 + hunde], SITIOS[k]);
            let en = [
                a[0] + (b[0] + 0.02 * mece.cos() - a[0]) * v,
                a[1] + (b[1] + 0.03 * mece.sin() - a[1]) * v * v - 0.25 * v * (1.0 - v),
            ];
            let giro = 0.30 * lado + 0.12 * mece.cos() * v;
            botella(z, en, giro, 1.0 - 0.22 * v, self.t);
        }
    }

    /// Su pelo, estirado detrás de ella mientras bucea.
    fn estela(&self, z: &mut Trazo) {
        if self.rastro <= 0.01 {
            return;
        }
        for (k, abre) in [-1.0f32, 0.0, 1.0].into_iter().enumerate() {
            let hebra: Vec<P> = (0..22)
                .map(|j| j as f32 * 0.036)
                .take_while(|atras| *atras <= self.bajo)
                .map(|atras| {
                    let [x, y] = por_donde(self.bajo - atras);
                    let s = suave(0.0, 0.40, atras);
                    let onda = (atras * 17.0 - self.bajo * 9.0 + k as f32).sin();
                    [x, y + abre * 0.105 * s + 0.032 * s * onda]
                })
                .collect();
            if hebra.len() > 2 {
                z.linea(&hebra, 1.35 * self.rastro, 0.62, true);
            }
        }
        z.mancha(por_donde(self.bajo), [0.040, 0.034], 1.3 * self.rastro);
    }
}

/// Por dónde va a los `u` segundos de haberse metido: de lado a lado, subiendo y bajando.
fn por_donde(u: f32) -> P {
    [0.80 * (u * 1.9).sin(), 1.13 + 0.09 * (u * 3.1).cos()]
}

fn trazo(cuerpo: f32, cresta: f32) -> Forma {
    Forma {
        cuerpo,
        cresta,
        ancho: 1.1,
        sombra: 0.45,
        aire: 1.0,
    }
}

/// Sube desde donde nació y revienta en cuanto llega arriba.
fn burbuja(z: &mut Trazo, b: &Burbuja) {
    let arriba = MAR_AL_PECHO - 0.03;
    let v = b.va / SUBE;
    let x = b.nace[0] + 0.05 * (v * 7.0 + b.giro).sin();
    if v < 1.0 {
        let (y, r) = (
            b.nace[1] + (arriba - b.nace[1]) * v,
            b.radio * (0.7 + 0.4 * v),
        );
        let borde: Vec<P> = (0..14)
            .map(|i| {
                let a = i as f32 / 14.0 * TAU;
                [x + r * a.cos(), y + r * a.sin()]
            })
            .collect();
        let vidrio = Forma {
            cuerpo: 0.06,
            cresta: 1.3,
            ancho: 0.8,
            sombra: 0.5,
            aire: 0.4,
        };
        z.forma(&borde, vidrio, |_| 1.0);
        z.mancha([x - r * 0.35, y - r * 0.35], [r * 0.22, r * 0.16], 1.2);
        return;
    }
    let q = (b.va - SUBE) / REVIENTA;
    for j in 0..5 {
        let a = -PI + 0.39 + j as f32 * 0.59;
        let d = b.radio + 0.11 * q;
        let gota = [x + d * a.cos(), arriba + 1.1 * d * a.sin() + 0.05 * q * q];
        z.mancha(gota, [0.014, 0.014], 1.5 * (1.0 - q));
    }
}

/// Una botella con un mensaje dentro, inclinada `giro` y de tamaño `r`.
fn botella(z: &mut Trazo, [x, y]: P, giro: f32, r: f32, t: f32) {
    let (s, c) = giro.sin_cos();
    let en = |[a, b]: P| [x + (a * c - b * s) * r, y + (a * s + b * c) * r];
    let todos = |puntos: &[P]| puntos.iter().map(|q| en(*q)).collect::<Vec<_>>();
    const VIDRIO: [P; 11] = [
        [-0.15, 0.24],
        [-0.17, 0.02],
        [-0.13, -0.10],
        [-0.055, -0.17],
        [-0.055, -0.30],
        [0.055, -0.30],
        [0.055, -0.17],
        [0.13, -0.10],
        [0.17, 0.02],
        [0.15, 0.24],
        [0.0, 0.27],
    ];
    const CORCHO: [P; 4] = [
        [-0.045, -0.30],
        [-0.05, -0.39],
        [0.05, -0.39],
        [0.045, -0.30],
    ];
    const MENSAJE: [P; 6] = [
        [-0.075, 0.17],
        [-0.085, -0.06],
        [0.0, -0.09],
        [0.085, -0.06],
        [0.075, 0.17],
        [0.0, 0.20],
    ];
    z.forma(&todos(&VIDRIO), trazo(0.16, 1.5), |_| 1.0);
    z.forma(&todos(&CORCHO), trazo(0.95, 1.2), |_| 1.0);
    z.forma(&todos(&MENSAJE), trazo(0.70, 1.1), |_| 1.0);
    // La cinta del mensaje.
    z.linea(
        &todos(&[[-0.08, 0.05], [0.0, 0.075], [0.08, 0.05]]),
        1.5,
        0.6,
        false,
    );
    let brilla = 0.6 + 0.4 * (t * 5.0).sin();
    for k in 0..4 {
        let a = PI * 0.5 * k as f32 + 0.4;
        let chispa = en([0.30 * a.cos(), 0.05 + 0.38 * a.sin()]);
        z.mancha(chispa, [0.018 * r, 0.018 * r], 1.3 * brilla);
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Pasa `segundos` haciendo `gesto`. Dice si al final sigue moviéndose.
    fn pasa(g: &mut Guion, gesto: Gesto, segundos: f32) -> bool {
        (0..(segundos * 60.0) as usize).fold(true, |_, _| g.avanzar(1.0 / 60.0, gesto))
    }

    #[test]
    fn sube_una_vez_por_tanda_y_cinco_como_mucho() {
        let mut g = Guion::nuevo(Gesto::Ofrece);
        pasa(&mut g, Gesto::Busca, 3.0);
        assert!(
            g.botellas.is_empty() && g.rastro > 0.9,
            "tendría que bucear"
        );
        // Tres de golpe suben juntas.
        pasa(&mut g, Gesto::Trae(3), 4.0);
        assert_eq!(g.botellas.len(), 1);
        for valen in 4..30 {
            pasa(&mut g, Gesto::Trae(valen), 4.0);
        }
        assert_eq!(g.botellas.len(), SUBIDAS);
        assert!(!pasa(&mut g, Gesto::Acaba, 6.0), "en reposo no gasta");
        assert_eq!(g.altura.ahora(), 1.0);
    }

    #[test]
    fn acabar_o_parar_a_medias_no_la_deja_abajo_ni_salta() {
        for corte in [0.1, 0.6, 0.9, 1.3, 2.4] {
            for fin in [Gesto::Espera, Gesto::Nada, Gesto::Acaba] {
                let mut g = Guion::nuevo(Gesto::Ofrece);
                pasa(&mut g, Gesto::Busca, corte);
                let antes = g.altura.ahora();
                g.avanzar(1.0 / 60.0, fin);
                assert!(
                    (g.altura.ahora() - antes).abs() < 0.08,
                    "salta: {corte} {fin:?}"
                );
                assert!(!pasa(&mut g, fin, 6.0), "no para: {corte} {fin:?}");
                assert_eq!(g.altura.ahora(), 1.0, "{corte} {fin:?}");
                assert_eq!(g.botellas.len(), usize::from(fin == Gesto::Acaba));
            }
        }
    }

    #[test]
    fn una_pausa_conserva_las_botellas_y_empezar_otra_vez_no() {
        let mut g = Guion::nuevo(Gesto::Ofrece);
        pasa(&mut g, Gesto::Busca, 3.0);
        pasa(&mut g, Gesto::Trae(2), 3.0);
        pasa(&mut g, Gesto::Espera, 2.0);
        pasa(&mut g, Gesto::Trae(2), 1.0);
        assert_eq!(g.botellas.len(), 1);
        pasa(&mut g, Gesto::Acaba, 2.0);
        pasa(&mut g, Gesto::Busca, 1.0);
        assert!(g.botellas.is_empty());
    }

    #[test]
    fn al_irse_se_hunde_y_no_deja_agua() {
        for antes in [0.3, 2.0, 5.0] {
            let mut g = Guion::nuevo(Gesto::Saluda);
            pasa(&mut g, Gesto::Saluda, antes);
            g.avanzar(1.0 / 60.0, Gesto::Vuelve);
            assert!(!g.ida() && g.queda() == 1.0);
            pasa(&mut g, Gesto::Vuelve, HUNDE);
            // El agua no se retira hasta que ella está dentro.
            assert!(g.altura.ahora() <= DENTRO + 0.01, "{antes}");
            pasa(&mut g, Gesto::Vuelve, IDA - HUNDE + 0.02);
            assert!(g.ida() && g.queda() == 0.0, "{antes}");
        }
        let mut g = Guion::nuevo(Gesto::Elige).hundida();
        assert_eq!(g.altura.ahora(), DENTRO);
        pasa(&mut g, Gesto::Elige, 1.0);
        assert!(g.altura.ahora() > 0.999);
    }

    /// Ni al salir ni al irse queda nada suyo por debajo de donde llega cuando está fuera.
    #[test]
    fn lo_hundido_no_llega_a_lo_de_debajo() {
        const LADO: f32 = 0.0224;
        let mut z = Trazo::nuevo(150, 113, LADO, [-1.66, -1.02]);
        let mut hasta = |g: &Guion| {
            g.dibujar(&mut z, &g.toca().0, &Momento::QUIETO);
            z.deshacer_bordes();
            let (ancho, alto, puntos) = z.imagen();
            let fila = ancho as usize * 4;
            // La última no es dibujo.
            let filas = puntos.chunks(fila).take(alto as usize - 1);
            let visto = |f: &[u8]| f.chunks(4).any(|p| p[0] > 26);
            filas
                .enumerate()
                .rfind(|(_, f)| visto(f))
                .map_or(0, |(y, _)| y)
        };
        let mut g = Guion::nuevo(Gesto::Ofrece);
        let fuera = hasta(&g);
        for _ in 0..30 {
            g.avanzar(1.0 / 60.0, Gesto::Vuelve);
            let llega = hasta(&g);
            assert!(llega <= fuera, "{:.2}: {llega} de {fuera}", g.lleva);
        }
        let mut g = Guion::nuevo(Gesto::Saluda);
        for _ in 0..300 {
            g.avanzar(1.0 / 60.0, Gesto::Saluda);
            let llega = hasta(&g);
            assert!(llega <= fuera, "{:.2}: {llega} de {fuera}", g.lleva);
        }
    }

    #[test]
    fn sin_movimiento_esta_ya_como_acaba() {
        let mut g = Guion::nuevo(Gesto::Saluda);
        assert!(!g.saludado());
        g.de_golpe(Gesto::Trae(3));
        assert_eq!((g.altura.ahora(), g.botellas.len()), (1.0, 3));
        assert_eq!(g.toca().1, Adorno::Lupa);
        g.de_golpe(Gesto::Acaba);
        assert_eq!(g.botellas.len(), 3);
    }
}
