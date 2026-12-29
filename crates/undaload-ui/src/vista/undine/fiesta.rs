//! Undine en los días grandes: sale del agua en la portada, con su gorro, y vive lo que pasa. Con los fuegos mira hacia
//! cada cohete, el primero la sobresalta, se ríe si le llueve encima, levanta los brazos con el número y saluda al final.
//! La noche de Reyes lleva corona, sigue la estrella, saluda a los tres y se queda con un regalo.

use undaload_agua::festejos::Cual;
use undaload_agua::{festejos, fuegos, reyes};

use crate::celebra::{Dia, Momento};

use super::*;

/// Lo que le dura la risa.
const RISA: f32 = 0.7;
/// Entre una risa y otra, y las gotas que hacen falta: una suelta no hace gracia, un chaparrón sí.
const DESCANSA: f32 = 2.2;
const CHAPARRON: f32 = 5.0;
/// Lo que saluda antes de quedarse contenta.
const SALUDA: f32 = 3.2;

/// Lo que se ve en el cielo: por dónde va, hacia dónde mirar y cuántas gotas le han caído cerca.
pub(crate) type Escena = (Momento, Option<[f32; 2]>, usize);

pub struct Fiesta {
    u: Undine,
    /// Lo que le queda de risa; por debajo de cero, lo que hace que se le pasó. Y las gotas que le van cayendo.
    risa: f32,
    mojada: f32,
    /// Lo que lleva saludando.
    saluda: f32,
    dicho_montado: bool,
    /// Lo que lleva en la cabeza, y con qué se queda al final.
    gorro: Adorno,
    regalo: bool,
    /// Al acabar se mete en el mar: la portada vuelve a ser la de siempre. En Año Nuevo y en Reyes se queda ese día.
    de_paso: bool,
    se_va: bool,
    /// Por dónde iba lo que se ve, y lo que lleva así.
    paso: Option<(Momento, f32)>,
}

impl Fiesta {
    pub(crate) fn de(dia: Dia) -> Self {
        let regalo = matches!(dia, Dia::Reyes { .. });
        let gorro = match dia {
            Dia::Reyes { .. } => Adorno::Corona,
            Dia::Festejo { cual, .. } => match cual {
                Cual::Nieve => Adorno::Navidad,
                Cual::Farolillos => Adorno::Farolillo,
                Cual::Hogueras => Adorno::Laurel,
                Cual::Tarta => Adorno::Fiesta,
            },
            Dia::AnoNuevo(_) => Adorno::Fiesta,
        };
        let mut u = Undine {
            sale: 0.0,
            ..Undine::default()
        };
        u.manda = Some(con(gorro, Emocion::Contenta.aire().pose, 0.0));
        u.vestir_ya();
        u.sale = 0.0;
        Self {
            u,
            risa: -DESCANSA,
            mojada: 0.0,
            saluda: 0.0,
            dicho_montado: true,
            gorro,
            regalo,
            de_paso: matches!(dia, Dia::Festejo { .. }),
            se_va: false,
            paso: None,
        }
    }
}

/// Lleva siempre lo mismo puesto: si cambiara, se lo quitaría y se lo volvería a poner a cada gesto.
fn con(gorro: Adorno, pose: Pose, bota: f32) -> Aire {
    Aire {
        pose: Pose { gota: 0.0, ..pose },
        ojos: Ojos::Suyos,
        adorno: gorro,
        bota,
        tiembla: 0.0,
    }
}

impl Fiesta {
    /// Cómo tiene que estar.
    fn toca(&self, escena: Option<Escena>, mira: Option<[f32; 2]>) -> Aire {
        let contenta = Emocion::Contenta.aire().pose;
        let con_gorro = |pose: Pose, bota: f32| con(self.gorro, pose, bota);
        let Some((momento, ..)) = escena else {
            if self.regalo {
                // El suyo, en las manos.
                return con(Adorno::Bulto, Emocion::Atrapa.aire().pose, 0.0);
            }
            // Saluda con la mano, y después se queda por allí.
            if self.saluda < SALUDA {
                let [sube, baja] = [Emocion::Saludo.aire().pose, Emocion::Saludo.otros()[0]];
                let alta = (self.saluda * 5.2).sin() > 0.0;
                return con_gorro(if alta { sube } else { baja }, 0.45);
            }
            return con_gorro(contenta, 0.0);
        };
        // Hacia donde pasa algo, con la cara y con los ojos.
        let hacia = |pose: Pose| {
            let Some([dx, dy]) = mira else {
                return pose;
            };
            Pose {
                mira: [1.1 * dx, 1.1 * dy],
                vuelve: 0.85 * dx,
                cabeza: 0.10 * dx,
                ..pose
            }
        };
        if self.risa > 0.0 {
            // Con los ojos apretados de reír.
            let baila = if (self.risa * 9.0).sin() > 0.0 {
                0.12
            } else {
                -0.10
            };
            return con_gorro(
                Pose {
                    cabeza: baila,
                    parpado: 0.08,
                    ..Emocion::Risa.aire().pose
                },
                1.0,
            );
        }
        let momento = match momento {
            Momento::Fuegos(m) => m,
            Momento::Reyes(m) => return self.con_los_reyes(m, hacia),
            Momento::Festejo(m) => {
                let agita = 0.07 * (self.u.lleva * 11.0).sin();
                let (pose, bota) = match m {
                    festejos::Momento::Empieza => (
                        hacia(Pose {
                            cejas: 0.8,
                            sonrie: 0.5,
                            abre: 0.3,
                            ..Pose::QUIETA
                        }),
                        0.0,
                    ),
                    festejos::Momento::Pasa => (
                        hacia(Pose {
                            abre: 0.6,
                            ..contenta
                        }),
                        0.2,
                    ),
                    // Los dos brazos arriba, y los agita.
                    festejos::Momento::Culmina => (
                        Pose {
                            izquierdo: [-0.56, 0.44, -0.78, -0.20 + agita],
                            derecho: [0.56, 0.44, 0.78, -0.20 - agita],
                            ..Emocion::Fiesta.aire().pose
                        },
                        0.9,
                    ),
                    festejos::Momento::Cae => (hacia(contenta), 0.25),
                    festejos::Momento::Calma => (Emocion::Saludo.aire().pose, 0.45),
                };
                return con_gorro(pose, bota);
            }
        };
        match momento {
            fuegos::Momento::Empieza | fuegos::Momento::Ultimo => con_gorro(
                hacia(Pose {
                    cejas: 0.7,
                    sonrie: 0.4,
                    abre: 0.3,
                    ..Pose::QUIETA
                }),
                0.0,
            ),
            fuegos::Momento::Primero => Aire {
                tiembla: 0.35,
                ..con_gorro(Emocion::Sorpresa.aire().pose, 0.5)
            },
            fuegos::Momento::Estallan => con_gorro(
                hacia(Pose {
                    abre: 0.7,
                    ..contenta
                }),
                0.25,
            ),
            // ¿Ya está? Busca a un lado y a otro.
            fuegos::Momento::Silencio => {
                let lado = if (self.u.lleva * 4.4).sin() > 0.0 {
                    0.8
                } else {
                    -0.8
                };
                con_gorro(
                    Pose {
                        mira: [lado, -0.3],
                        vuelve: 0.6 * lado,
                        cejas: 0.5,
                        sonrie: 0.1,
                        ..Pose::QUIETA
                    },
                    0.0,
                )
            }
            fuegos::Momento::Numero => {
                // Los dos brazos arriba, y los agita.
                let agita = 0.07 * (self.u.lleva * 11.0).sin();
                con_gorro(
                    Pose {
                        mira: [0.0, -0.9],
                        izquierdo: [-0.56, 0.44, -0.78, -0.20 + agita],
                        derecho: [0.56, 0.44, 0.78, -0.20 - agita],
                        ..Emocion::Fiesta.aire().pose
                    },
                    0.9,
                )
            }
            fuegos::Momento::Llueve => con_gorro(hacia(contenta), 0.3),
            fuegos::Momento::Calma => con_gorro(Emocion::Saludo.aire().pose, 0.45),
        }
    }

    fn con_los_reyes(&self, momento: reyes::Momento, hacia: impl Fn(Pose) -> Pose) -> Aire {
        let contenta = Emocion::Contenta.aire().pose;
        let lleva = self.paso.map_or(0.0, |(_, lleva)| lleva);
        let con_gorro = |pose: Pose, bota: f32| con(self.gorro, pose, bota);
        // Las manos juntas delante del pecho: ya vienen.
        let ilusionada = Pose {
            cejas: 1.0,
            sonrie: 0.9,
            abre: 0.4,
            izquierdo: [-0.30, 0.66, -0.055, 0.56],
            derecho: [0.30, 0.66, 0.055, 0.56],
            ..contenta
        };
        match momento {
            reyes::Momento::Sube => con_gorro(
                hacia(Pose {
                    cejas: 0.8,
                    sonrie: 0.5,
                    abre: 0.3,
                    ..Pose::QUIETA
                }),
                0.0,
            ),
            reyes::Momento::Pasan => {
                // Saluda sin perderlos de vista.
                let alta = (lleva * 5.2).sin() > 0.0;
                let mano = if alta { -0.14 } else { 0.02 };
                let derecho = [0.62, 0.36, 0.80 - 0.10 * f32::from(alta), mano];
                con_gorro(
                    hacia(Pose {
                        derecho,
                        ..ilusionada
                    }),
                    0.2,
                )
            }
            reyes::Momento::SePara => con_gorro(hacia(ilusionada), 0.0),
            // Con el resplandor se tapa los ojos, y asoma.
            reyes::Momento::Estalla if lleva < 0.7 => con_gorro(
                Pose {
                    parpado: 0.05,
                    sonrie: 1.0,
                    izquierdo: [-0.44, 0.44, -0.20, 0.08],
                    derecho: [0.44, 0.44, 0.20, 0.08],
                    ..contenta
                },
                0.0,
            ),
            reyes::Momento::Estalla => con_gorro(
                Pose {
                    mira: [0.0, -0.9],
                    abre: 0.9,
                    izquierdo: [-0.56, 0.44, -0.78, -0.14],
                    derecho: [0.56, 0.44, 0.78, -0.14],
                    ..contenta
                },
                0.6,
            ),
            reyes::Momento::Calma => con_gorro(contenta, 0.0),
        }
    }

    pub(crate) fn felicitar(&mut self, texto: &str) {
        self.u.decir(texto, None, Ritmo::de(Emocion::Fiesta));
        self.dicho_montado = false;
    }

    /// Que se meta en el mar ya, sin despedirse.
    pub(crate) fn irse(&mut self) {
        self.se_va = true;
        self.u.dicho = None;
    }

    pub(crate) fn se_ha_ido(&self) -> bool {
        self.se_va && self.u.sale <= 0.0
    }

    #[cfg(test)]
    pub(crate) fn dice(&self) -> Option<&str> {
        self.u.dicho.as_ref().map(|d| d.texto.as_str())
    }

    /// Acaba de decir algo y aún no se ha montado.
    pub(crate) fn recien_dicho(&mut self) -> bool {
        !std::mem::replace(&mut self.dicho_montado, true)
    }

    /// Avanza hasta `ahora`. Dice si hace falta otro fotograma.
    pub(crate) fn avanzar(&mut self, ahora: f64, quieto: bool, escena: Option<Escena>) -> bool {
        let u = &mut self.u;
        let dt = u
            .antes
            .replace(ahora)
            .map_or(0.0, |antes| (ahora - antes).clamp(0.0, 0.05)) as f32;
        if quieto && self.de_paso {
            (self.se_va, self.u.sale) = (true, 0.0);
            return true;
        }
        let u = &mut self.u;
        if quieto {
            // Con su mejor cara, y sin moverse.
            if u.sale < 1.0 {
                u.sale = 1.0;
                u.manda = Some(if self.regalo {
                    con(Adorno::Bulto, Emocion::Atrapa.aire().pose, 0.0)
                } else {
                    con(self.gorro, Emocion::Fiesta.aire().pose, 0.0)
                });
                u.vestir_ya();
                u.dibujar();
            }
            if let Some(d) = &mut u.dicho {
                d.quieto();
                if !d.esperar(dt) {
                    u.dicho = None;
                }
            }
            return u.dicho.is_some();
        }
        u.tiempo.set((u.tiempo.get() + dt) % VUELTA);
        u.lleva += dt;
        self.se_va |=
            self.de_paso && escena.is_none() && self.saluda > SALUDA && self.u.dicho.is_none();
        let u = &mut self.u;
        u.sale = if self.se_va {
            (u.sale - dt / HUNDE).max(0.0)
        } else {
            (u.sale + dt / SALE).min(1.0)
        };
        self.risa = (self.risa - dt).max(-DESCANSA);
        self.mojada = (self.mojada - 8.0 * dt).max(0.0);
        self.paso = escena.map(|(momento, ..)| match self.paso {
            Some((antes, lleva)) if antes == momento => (momento, lleva + dt),
            _ => (momento, 0.0),
        });
        match escena {
            Some((momento, _, gotas)) => {
                self.saluda = 0.0;
                self.mojada += gotas as f32;
                // Con el susto, el silencio o el número no está para risas.
                let puede = matches!(
                    momento,
                    Momento::Fuegos(fuegos::Momento::Estallan | fuegos::Momento::Llueve)
                );
                if puede && self.mojada >= CHAPARRON && self.risa <= -DESCANSA {
                    (self.risa, self.mojada) = (RISA, 0.0);
                }
            }
            None => self.saluda += dt,
        }
        let mira = escena.and_then(|(_, mira, _)| mira).zip(self.u.sitio.get());
        let mira = mira.map(|([px, py], [x, y])| {
            let (dx, dy) = (px - x, py - y);
            let lejos = dx.hypot(dy).max(120.0);
            [dx / lejos, dy / lejos]
        });
        let aire = self.toca(escena, mira);
        let u = &mut self.u;
        u.manda = Some(aire);
        u.vestir(dt);
        u.mover(dt);
        u.parpadear(dt);
        if u.dicho.as_mut().is_some_and(|d| !d.avanzar(dt)) {
            u.dicho = None;
        }
        if let Some(p) = &mut *u.pizarra.borrow_mut()
            && ahora - p.cuando >= DIBUJO
        {
            p.cuando = ahora;
            u.dibujar_en(p);
        }
        // Cuando ya ha saludado se queda a la vista, y no gasta.
        escena.is_some() || self.saluda < SALUDA + 1.0 || self.u.dicho.is_some() || self.de_paso
    }
}

/// Ella en la portada, en el sitio de la ola: `ancho` y `alto` son los que tenía la ola, y no cambian. Ella es más alta y
/// sobresale por arriba.
pub(crate) fn en_la_portada(s: &State, l: &Lienzo, [ancho, alto]: [f32; 2]) -> Option<El> {
    const CRECE: f32 = 1.42;
    let f = s.celebra.ella.as_deref()?;
    let encuadre = Encuadre::Entera;
    let suyo = (alto * CRECE).round();
    let mide = encuadre.ancho(suyo);
    f.u.poner(encuadre, suyo, encuadre.lado(suyo));
    if let Some([x, y, w, h]) = s.celebra.sitios.get().ella {
        f.u.sitio.set(Some([x + w * 0.54, y + h * 0.41]));
    }
    let figura = el()
        .key("undine-de-fiesta")
        .size(mide, suyo)
        .role("button")
        .label(t!("Undine"))
        .description_static(if f.regalo {
            t!("Tócala y vuelven a pasar los Reyes")
        } else {
            t!("Tócala y vuelven los fuegos")
        })
        .cursor(Cursor::Pointer)
        .radius(suyo * 0.2)
        .on_press(|s: &mut State, tx: &mut Tx| {
            s.celebra.repetir();
            tx.request_poll();
        });
    let figura = pintada(l, figura, &f.u.puntos, f.u.ajustes(encuadre, suyo));
    // En estrecho no cabe al lado sin salirse: se le arrima.
    let al_lado = mide * if l.compacto { 0.74 } else { 0.92 };
    let dice = bocadillo(&f.u, l, 220.0).map(|globo| {
        row()
            .absolute(al_lado, suyo * 0.06)
            .key("sitio-felicita")
            .child(globo)
    });
    Some(
        el().key("undine-en-la-portada").size(ancho, alto).child(
            el().absolute(((ancho - mide) * 0.5).round(), alto - suyo)
                .size(mide, suyo)
                .child(figura)
                .children(dice),
        ),
    )
}
