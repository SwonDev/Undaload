//! Piezas y escenas en tres dimensiones. Se giran con el ratón, el trackpad o las flechas. Las pinta el taller, que
//! manda una lámina por cada postura: la app no ve ni un vértice, y de la tarjeta gráfica no sabe nada quien hizo el
//! archivo.
//!
//! Mientras se mueve van a la mitad de puntos y de una en una; al parar, una nítida.

use std::f32::consts::{FRAC_PI_2, TAU};

use crate::idioma::text;
use rune::{Drag, El, Key, KeyEvent, MagnifyEvent, Phase, SurfaceFit, Tx, WheelEvent, el, row};
use rune_kit::{Button, ButtonVariant};
use undaload_engines::store::Marca;
use undaload_engines::taller::{DatosMalla, Documento, Mirada3d};

use super::lamina::Cuadro;
use super::{Noticia, Partes, Pase, Visor, avisar, con, mandos, sin_despertar};
use crate::state::State;
use crate::vista::{CABECERA, Lienzo, espera_de_visor, fallo_de_visor};
use crate::{formato, icons};

/// Media vuelta es arrastrar esto, en puntos.
const MEDIA_VUELTA: f32 = 420.0;
/// Lo que gira una flecha.
const PASO: f32 = TAU / 24.0;
/// Lo que se puede mover el puntero entre apretar y soltar para que siga siendo un toque.
const UN_TOQUE: f32 = 4.0;
/// No se pasa de mirarla desde justo encima o justo debajo: se daría la vuelta sola.
const TOPE: f32 = FRAC_PI_2 - 0.001;
const CERCA: [f32; 2] = [0.3, 40.0];
/// Cuánto se sube la pieza, en partes de lo que se ve.
const SOBRE_LOS_MANDOS: f32 = 0.015;
/// Desde dónde se enseña al abrir: un poco de lado y desde arriba.
const DE_ENTRADA: (f32, f32) = (0.6, 0.42);
/// Segundos sin moverse hasta que se pide la nítida.
const QUIETA: f64 = 0.12;
/// Cuánto le queda del impulso cada segundo, y por debajo de qué vueltas por segundo se para.
const ROCE: f32 = 0.02;
const PARADA: f32 = 0.05;
/// Lo que se mira de una vez, como mucho, en píxeles de lado.
const LADO: f32 = 4096.0;

/// Desde dónde se mira.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Postura {
    giro: f32,
    alza: f32,
    cerca: f32,
    corre: [f32; 2],
    alambre: bool,
}

impl Postura {
    const ENTRADA: Self = Self {
        giro: DE_ENTRADA.0,
        alza: DE_ENTRADA.1,
        cerca: 1.0,
        corre: [0.0; 2],
        alambre: false,
    };

    fn girar(&mut self, giro: f32, alza: f32) {
        self.giro = (self.giro + giro).rem_euclid(TAU);
        self.alza = (self.alza + alza).clamp(-TOPE, TOPE);
    }

    /// Se acerca dejando quieto lo que hay en `donde`, que va de menos medio a medio.
    fn acercar(&mut self, veces: f32, donde: [f32; 2]) {
        let antes = self.cerca;
        self.cerca = (antes * veces).clamp(CERCA[0], CERCA[1]);
        let k = self.cerca / antes;
        for (corre, d) in self.corre.iter_mut().zip(donde) {
            *corre = (d + (*corre - d) * k).clamp(-self.cerca, self.cerca);
        }
    }
}

pub(crate) struct Pieza {
    doc: Option<Documento>,
    datos: DatosMalla,
    va: Postura,
    /// Lo que se arrastró al soltar, en radianes por segundo.
    impulso: [f32; 2],
    /// Lo último que se arrastró y cuándo, para saber con qué impulso se suelta.
    ultimo: (f64, [f32; 2]),
    movida: f64,
    late: f64,
    mide: [f32; 2],
    /// Píxeles por punto de la pantalla en la que está.
    densidad: f32,
    cuadro: Option<Cuadro>,
    /// Lo que se ve, y si hay otra en camino.
    puesta: Option<Mirada3d>,
    en_camino: bool,
    fallo: Option<String>,
    pintor: Option<Pintor>,
}

impl std::fmt::Debug for Pieza {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Pieza({}, {:?})", self.datos.formato, self.va)
    }
}

/// Pinta sin pasar por el taller.
pub(crate) type Pintor = Box<dyn Fn(&Mirada3d) -> Cuadro + Send>;

struct Pintada(Mirada3d, Result<Cuadro, String>);

impl Pieza {
    pub fn nueva(doc: Option<Documento>, datos: DatosMalla) -> Self {
        Self {
            doc,
            datos,
            va: Postura::ENTRADA,
            impulso: [0.0; 2],
            ultimo: (0.0, [0.0; 2]),
            movida: f64::NEG_INFINITY,
            late: 0.0,
            mide: [0.0; 2],
            densidad: 1.0,
            cuadro: None,
            puesta: None,
            en_camino: false,
            fallo: None,
            pintor: None,
        }
    }

    /// Para las escenas, que no tienen taller: quien la pinta en su lugar.
    pub fn con_pintor(mut self, pintor: Pintor, alambre: bool) -> Self {
        self.pintor = Some(pintor);
        self.va.alambre = alambre;
        if alambre {
            self.va.girar(2.0 * PASO, 0.0);
        }
        self
    }

    fn mover(&mut self, hacer: impl FnOnce(&mut Postura)) {
        self.impulso = [0.0; 2];
        hacer(&mut self.va);
        self.movida = self.late;
    }

    fn poner(&mut self, giro: f32, alza: f32) {
        self.mover(|p| {
            *p = Postura {
                giro,
                alza,
                alambre: p.alambre,
                ..Postura::ENTRADA
            }
        });
    }

    /// Lo que habría que estar viendo ahora.
    fn quiere(&self, moviendose: bool) -> Option<Mirada3d> {
        let [w, h] = self.mide;
        if w < 1.0 || h < 1.0 {
            return None;
        }
        // Una de millones de caras, moviéndose, con menos puntos aún: que siga al dedo.
        let fina = if !moviendose {
            self.densidad
        } else if self.datos.triangulos > 1_000_000 {
            0.5
        } else {
            1.0
        };
        let fina = fina.min(LADO / w.max(h));
        Some(Mirada3d {
            giro: self.va.giro,
            alza: self.va.alza,
            cerca: self.va.cerca,
            // Un poco por encima del centro: abajo están los mandos.
            corre: [self.va.corre[0], self.va.corre[1] - SOBRE_LOS_MANDOS],
            ancho: ((w * fina) as u32).max(1),
            alto: ((h * fina) as u32).max(1),
            alambre: self.va.alambre,
            fina: !moviendose,
        })
    }

    fn pedir(&mut self, s: &mut State, ahora: f64, tx: &mut Tx) {
        if self.en_camino || self.fallo.is_some() {
            return;
        }
        let falta = QUIETA - (ahora - self.movida);
        // La primera, ya nítida: no hay ninguna a la que seguir.
        let moviendose = self.cuadro.is_some() && falta > 0.0;
        if moviendose {
            tx.wake_after(std::time::Duration::from_secs_f64(falta + 0.01));
        }
        let Some(quiere) = self.quiere(moviendose).filter(|q| self.puesta != Some(*q)) else {
            return;
        };
        if let Some(pintor) = &self.pintor {
            self.cuadro = Some(pintor(&quiere));
            self.puesta = Some(quiere);
            return;
        }
        let Some(doc) = &self.doc else { return };
        let espera = doc.pintar_malla(quiere);
        self.en_camino = true;
        avisar(s, move || {
            let hecha = espera
                .esperar()
                .map_err(|e| e.to_string())
                .and_then(|l| Cuadro::de(&l));
            Box::new(Pintada(quiere, hecha))
        });
    }

    /// Lo que mide, con sus unidades si las dice.
    fn medidas(&self) -> String {
        let n = |n: f32| {
            let corto = if n >= 100.0 {
                format!("{n:.0}")
            } else if n >= 1.0 {
                format!("{n:.1}")
            } else {
                format!("{n:.3}")
            };
            let corto = if corto.contains('.') {
                corto.trim_end_matches('0').trim_end_matches('.')
            } else {
                &corto
            };
            undaload_idioma::con_su_coma(corto)
        };
        let [a, b, c] = self.datos.mide;
        let unidad = self.datos.unidad.as_deref().unwrap_or_default();
        format!("{} × {} × {} {unidad}", n(a), n(b), n(c))
            .trim_end()
            .to_owned()
    }

    fn cuantos(&self) -> String {
        let (n, que) = match self.datos.triangulos {
            0 => (self.datos.puntos, t!("puntos")),
            1 => (1, t!("triángulo")),
            n => (n, t!("triángulos")),
        };
        format!("{} {que}", formato::cantidad(n))
    }

    /// Desde dónde se mira, para quien lo oye.
    fn desde(&self) -> String {
        let grados = |n: f32| n.to_degrees().round() as i32;
        let alza = match grados(self.va.alza) {
            0 => t!("a su altura").to_owned(),
            n if n > 0 => tf!("{n} grados desde arriba"),
            n => tf!("{} grados desde abajo", -n),
        };
        tf!(
            "Girada {} grados, vista {alza}, al {:.0} %",
            grados(self.va.giro) % 360,
            self.va.cerca * 100.0
        )
    }

    fn escenario(&self, s: &State, l: &Lienzo) -> El {
        let mut hoja = el()
            .key("pieza-3d")
            .w_full()
            .h_full()
            .role("img")
            .label(crate::idioma::dicho(tf!(
                "{} de {}, {}. {}. Se gira con las flechas o pulsando a un lado.",
                self.datos.formato,
                self.cuantos(),
                self.medidas(),
                self.desde()
            )))
            .on_layout_tx(|s: &mut State, [_, _, w, h]: [f32; 4], tx: &mut Tx| {
                sin_despertar::<Self>(s, tx, |v, _, _, tx| {
                    if v.mide != [w, h] {
                        v.mide = [w, h];
                        tx.request_poll();
                    }
                });
            })
            .on_wheel(|s: &mut State, ev: WheelEvent, tx: &mut Tx| {
                con::<Self>(s, tx, |v, _, _, _| {
                    let donde = v.donde(ev.x, ev.y);
                    v.mover(|p| p.acercar((ev.dy * -0.004).exp(), donde));
                });
                true
            })
            .on_magnify(|s: &mut State, ev: MagnifyEvent, tx: &mut Tx| {
                con::<Self>(s, tx, |v, _, _, _| {
                    let donde = v.donde(ev.x, ev.y);
                    v.mover(|p| p.acercar((1.0 + ev.delta).max(0.2), donde));
                });
                true
            })
            .on_drag(|s: &mut State, d: &mut Drag, tx: &mut Tx| {
                let [antes_x, antes_y] = d.data_xy();
                let paso = [d.dx - antes_x, d.dy - antes_y];
                let (fase, correr, dos) = (d.phase, d.press_mods().shift, d.clicks == 2);
                let un_toque = fase == Phase::Up
                    && d.clicks == 1
                    && d.dx.hypot(d.dy) <= UN_TOQUE
                    && !d.cancelled();
                let punto = [d.x, d.y];
                d.set_data_xy([d.dx, d.dy]);
                let quieto = s.oceano.quieto.get();
                con::<Self>(s, tx, |v, _, _, _| {
                    v.arrastrar(fase, paso, correr, dos, quieto);
                    if un_toque {
                        v.girar_hacia(punto);
                    }
                });
            });
        if let Some(c) = &self.cuadro {
            hoja = hoja.native_surface(c.superficie(), SurfaceFit::Fill);
        }
        let mut sala = el().w_full().h_full().fill(l.tk.pagina()).child(hoja);
        if let Some(no) = &self.fallo {
            sala = sala.child(
                el().absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .child(fallo_de_visor(s, l, &icons::grande::RECURSO, no)),
            );
        } else if self.cuadro.is_none() {
            sala = sala.child(el().absolute(0.0, 0.0).w_full().h_full().inert().child(
                espera_de_visor(s, l, &icons::grande::RECURSO, t!("Preparando la pieza")),
            ));
        }
        // Lo que no se ve se dice, sin tapar la pieza.
        if !self.datos.reparos.is_empty() {
            let dicho = formato::mayuscula(&self.datos.reparos.join("; "));
            sala = sala.child(
                row()
                    .pin(Some(20.0), Some(CABECERA + 14.0), Some(20.0), None)
                    .inert()
                    .child(
                        text(format!("{dicho}."))
                            .font(l.k.ty.ui)
                            .color(l.tk.tinta[1])
                            .wrap()
                            .max_w(420.0),
                    ),
            );
        }
        sala
    }

    /// De un punto de la ventana, dónde cae en lo que se ve: de menos medio a medio.
    fn donde(&self, x: f32, y: f32) -> [f32; 2] {
        let [w, h] = self.mide.map(|n| n.max(1.0));
        [x / w - 0.5, y / h - 0.5 + SOBRE_LOS_MANDOS]
    }

    /// Pulsar a un lado la gira un paso hacia él, como la flecha de ese lado: así no hace falta arrastrar.
    fn girar_hacia(&mut self, [x, y]: [f32; 2]) {
        /// En medio no se gira: es donde se pulsa sin querer.
        const EN_MEDIO: f32 = 1.0 / 6.0;
        let [w, h] = self.mide.map(|n| n.max(1.0));
        let (x, y) = (x / w - 0.5, y / h - 0.5);
        if x.abs().max(y.abs()) < EN_MEDIO {
            return;
        }
        if x.abs() >= y.abs() {
            self.mover(|p| p.girar(-PASO * x.signum(), 0.0));
        } else {
            self.mover(|p| p.girar(0.0, -PASO * y.signum()));
        }
    }

    fn arrastrar(&mut self, fase: Phase, paso: [f32; 2], correr: bool, dos: bool, quieto: bool) {
        match fase {
            Phase::Down => {
                self.impulso = [0.0; 2];
                self.ultimo = (self.late, [0.0; 2]);
                if dos {
                    self.mover(|p| {
                        *p = Postura {
                            alambre: p.alambre,
                            ..Postura::ENTRADA
                        }
                    });
                }
            }
            Phase::Move if correr => {
                let [w, h] = self.mide.map(|n| n.max(1.0));
                self.mover(|p| {
                    p.corre[0] += paso[0] / w;
                    p.corre[1] += paso[1] / h;
                });
            }
            Phase::Move => {
                let gira = paso.map(|n| n / MEDIA_VUELTA * TAU / 2.0);
                self.mover(|p| p.girar(-gira[0], gira[1]));
                let pasan = (self.late - self.ultimo.0).max(1.0 / 240.0) as f32;
                self.ultimo = (self.late, gira.map(|n| n / pasan));
            }
            Phase::Up => {
                // Soltarla en marcha la deja girando un poco; parada, se queda donde está.
                if !quieto && self.late - self.ultimo.0 < 0.08 {
                    self.impulso = self.ultimo.1.map(|n| n.clamp(-12.0, 12.0));
                }
            }
        }
    }

    fn capsula(&self, l: &Lienzo) -> El {
        let l = &l.en_vidrio();
        let texto =
            |dicho: &'static str, clave: &'static str, puesto: bool, hacer: fn(&mut Self)| {
                Button::new(crate::idioma::dicho(dicho))
                    .variant(if puesto {
                        ButtonVariant::Neutral
                    } else {
                        ButtonVariant::Ghost
                    })
                    .pressed(puesto)
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        con::<Self>(s, tx, |v, _, _, _| hacer(v));
                    })
                    .build(&l.k)
                    .key(clave)
            };
        let icono =
            |icono, dicho: &str, clave: &'static str, puesto: bool, hacer: fn(&mut Self)| {
                mandos::boton(icono, dicho)
                    .pressed(puesto)
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        con::<Self>(s, tx, |v, _, _, _| hacer(v));
                    })
                    .build(&l.k)
                    .key(clave)
            };
        let mira = |giro: f32, alza: f32| {
            (self.va.giro - giro).abs() < 1e-3 && (self.va.alza - alza).abs() < 2e-3
        };
        row()
            .gap(2.0)
            .items_center()
            .role("toolbar")
            .label(t!("Controles de la pieza"))
            .on_background_press(|_: &mut State| {})
            .child(texto(t!("Frente"), "pieza-frente", mira(0.0, 0.0), |v| {
                v.poner(0.0, 0.0)
            }))
            .child(texto(t!("Lado"), "pieza-lado", mira(FRAC_PI_2, 0.0), |v| {
                v.poner(FRAC_PI_2, 0.0);
            }))
            .child(texto(t!("Arriba"), "pieza-arriba", mira(0.0, TOPE), |v| {
                v.poner(0.0, TOPE);
            }))
            .child(icono(
                &icons::MENOS,
                t!("Alejar (−)"),
                "pieza-lejos",
                false,
                |v| {
                    v.mover(|p| p.acercar(1.0 / 1.3, [0.0; 2]));
                },
            ))
            .child(icono(
                &icons::MAS,
                t!("Acercar (+)"),
                "pieza-cerca",
                false,
                |v| {
                    v.mover(|p| p.acercar(1.3, [0.0; 2]));
                },
            ))
            .child(icono(
                &icons::DESHACER,
                t!("Como al principio (0)"),
                "pieza-entrada",
                false,
                |v| {
                    v.poner(DE_ENTRADA.0, DE_ENTRADA.1);
                },
            ))
            .children((self.datos.triangulos > 0).then(|| {
                icono(
                    &icons::REJILLA,
                    t!("Ver sus aristas (A)"),
                    "pieza-aristas",
                    self.va.alambre,
                    |v| {
                        v.mover(|p| p.alambre = !p.alambre);
                    },
                )
            }))
    }
}

impl Visor for Pieza {
    fn pintar(&self, s: &State, l: &Lienzo, _: &Pase) -> Partes {
        Partes {
            detalle: Some(format!("{} · {}", self.cuantos(), self.medidas())),
            acciones: vec![mandos::pantalla_completa(s, l)],
            capsula: self.fallo.is_none().then(|| self.capsula(l)),
            abraza: true,
            fijos: self.fallo.is_some(),
            ..Partes::de(self.escenario(s, l))
        }
    }

    fn agua(&self, _: &State) -> bool {
        self.fallo.is_some()
    }

    fn listo(&self) -> bool {
        self.fallo.is_some() || self.cuadro.is_some() && !self.en_camino
    }

    fn tecla(&mut self, _: &mut State, _: &mut Pase, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let hacer: fn(&mut Postura) = match &ev.key {
            Key::Left => |p| p.girar(PASO, 0.0),
            Key::Right => |p| p.girar(-PASO, 0.0),
            Key::Up => |p| p.girar(0.0, PASO),
            Key::Down => |p| p.girar(0.0, -PASO),
            Key::Text(t) if t == "+" || t == "=" => |p| p.acercar(1.3, [0.0; 2]),
            Key::Text(t) if t == "-" => |p| p.acercar(1.0 / 1.3, [0.0; 2]),
            Key::Text(t) if t == "0" => |p| {
                *p = Postura {
                    alambre: p.alambre,
                    ..Postura::ENTRADA
                }
            },
            Key::Text(t) if t.eq_ignore_ascii_case("a") => |p| p.alambre = !p.alambre,
            _ => return false,
        };
        self.mover(hacer);
        tx.request_poll();
        true
    }

    fn latir(&mut self, s: &mut State, _: &mut Pase, ahora: f64, tx: &mut Tx) -> bool {
        let pasan = ((ahora - self.late) as f32).clamp(0.0, 0.05);
        self.late = ahora;
        self.densidad = tx.scale();
        if self.impulso != [0.0; 2] {
            let [x, y] = self.impulso;
            self.va.girar(-x * pasan, y * pasan);
            self.impulso = self.impulso.map(|n| n * ROCE.powf(pasan));
            if x.hypot(y) < PARADA {
                self.impulso = [0.0; 2];
            }
            self.movida = ahora;
            tx.request_poll();
        }
        self.pedir(s, ahora, tx);
        false
    }

    fn recibir(&mut self, _: &mut State, _: &mut Pase, noticia: Noticia) {
        let Ok(p) = noticia.downcast::<Pintada>() else {
            return;
        };
        self.en_camino = false;
        self.puesta = Some(p.0);
        match p.1 {
            Ok(c) => self.cuadro = Some(c),
            // Si ya se ve una, vale más que un aviso: se vuelve a intentar al moverla.
            Err(e) if self.cuadro.is_none() => {
                self.fallo = Some(format!("{}.", formato::mayuscula(&e)));
            }
            Err(_) => {}
        }
    }

    fn marca(&self) -> Option<Marca> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acercarse_deja_quieto_lo_que_se_mira() {
        let mut p = Postura::ENTRADA;
        let donde = [0.25, -0.1];
        p.acercar(2.0, donde);
        // Lo que estaba en ese punto, a esa distancia del centro, sigue en él.
        assert!(
            (p.corre[0] + (0.25 - 0.0) * 2.0 - 0.25).abs() < 1e-6,
            "{p:?}"
        );
        p.acercar(1e9, [0.0; 2]);
        assert_eq!(p.cerca, CERCA[1]);
        p.girar(-1.0, 9.0);
        assert!((0.0..TAU).contains(&p.giro) && p.alza <= TOPE);
    }

    #[test]
    fn pulsar_a_un_lado_la_gira_como_su_flecha() {
        let datos = DatosMalla {
            formato: "Pieza STL".into(),
            triangulos: 12,
            puntos: 36,
            mide: [1.0; 3],
            unidad: None,
            reparos: Vec::new(),
        };
        let mut v = Pieza::nueva(None, datos);
        v.mide = [600.0, 400.0];
        let antes = v.va;
        v.girar_hacia([310.0, 210.0]);
        assert_eq!(v.va, antes, "en medio no se mueve");
        v.girar_hacia([590.0, 200.0]);
        let mut como = antes;
        como.girar(-PASO, 0.0);
        assert_eq!(v.va, como);
        v.girar_hacia([300.0, 10.0]);
        como.girar(0.0, PASO);
        assert_eq!(v.va, como);
    }

    #[test]
    fn dice_lo_que_mide_en_espanol() {
        let v = Pieza::nueva(
            None,
            DatosMalla {
                formato: "Pieza STL".into(),
                triangulos: 260,
                puntos: 780,
                mide: [20.0, 1234.5, 0.25],
                unidad: Some("mm".into()),
                reparos: Vec::new(),
            },
        );
        assert_eq!(v.medidas(), "20 × 1234 × 0,25 mm");
        assert_eq!(v.cuantos(), "260 triángulos");
    }
}
