//! La ficha de al lado, al cerrarse: se recoge hacia el borde por el que entró y la lista crece pegada a ella, las dos
//! con el mismo muelle. Lo de la lista va a su sitio sin volver a montarse, y si la ficha se abre otra vez a medias,
//! todo sigue desde donde está.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use rune::{Anim, Curve, Easing, Edge, El, Live, Spring, Transition, Tx};

use super::SALIR;
use crate::biblioteca::Reja;
use crate::reloj::Reloj;
use crate::state::{Pantalla, State};

/// Con lo que entra la ficha, y con lo que se va: un poco más vivo.
const VIENE: Spring = Spring::new(0.26, 0.0);
const SE_VA: Spring = Spring::new(0.2, 0.0);
/// Pasado esto ya no se nota que nada se mueva.
const DURA: f64 = 0.4;
/// Lo que tarda en fundirse con «Reducir movimiento».
const FUNDE: f64 = 0.07;

/// Qué le pasa a la lista en esta vista.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Paso {
    #[default]
    Quieta,
    /// Se recoloca de una vez: la ficha entra en un sitio ya vacío.
    DeGolpe,
    /// La ficha se va y la lista crece con ella.
    Crece,
    /// Se ha vuelto a abrir antes de acabar de irse: la lista mengua desde donde estaba.
    Mengua,
    /// Con «Reducir movimiento»: la ficha se funde y, cuando ya no se lee, se descubre lo que tapaba.
    Funde,
}

impl Paso {
    /// El muelle con el que van a la vez la ficha, la lista y lo que lleva dentro, si van.
    pub(super) fn muelle(self) -> Option<Spring> {
        match self {
            Self::Crece => Some(SE_VA),
            Self::Mengua => Some(VIENE),
            Self::Quieta | Self::DeGolpe | Self::Funde => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Como {
    en: Option<Pantalla>,
    hay: bool,
    paso: Paso,
    vistas: u8,
    /// Cuánto sitio tenía ya la lista al empezar: nada con la ficha entera, 1 sin ella.
    empezo: f32,
    /// Cuándo empezó. Hasta el fotograma siguiente no se sabe.
    desde: Option<f64>,
}

/// Cómo están puestas unas portadas y cuánto se ha bajado.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Puestas {
    caben: usize,
    reja: Reja,
    bajado: f32,
}

impl Puestas {
    /// Dónde se ve la `i`, desde la esquina de la lista.
    fn sitio(&self, i: usize) -> [f32; 2] {
        let caben = self.caben.max(1);
        [
            (i % caben) as f32 * self.reja.paso[0],
            (i / caben) as f32 * self.reja.paso[1] - self.bajado,
        ]
    }
}

/// La lista de portadas que se recoloca.
pub(super) struct Lista<'a> {
    pub lugar: &'a str,
    pub cuantas: usize,
    pub caben: usize,
    pub reja: Reja,
    /// El aire de encima de la primera fila y el de debajo de la última.
    pub aire: [f32; 2],
}

/// De dónde vienen las portadas y cuánto les falta, de 1 a nada.
#[derive(Clone, Copy, Debug)]
pub(super) struct Vuelo {
    antes: Puestas,
    ahora: Puestas,
    /// La fila que no cambia de altura: cuál era y cuál es.
    ancla: [usize; 2],
    falta: f32,
    como: Anim,
}

impl Vuelo {
    /// De dónde sale la `i`, y si ya se la veía ahí. Cada fila va entera, como una cinta: las que estaban en ella se
    /// corren lo mismo, y las que llegan siguen en la misma cinta, por el lado que toque. Si cada una fuera derecha a su
    /// sitio desde donde estaba, las que cambian de fila pasarían por encima de las demás.
    fn sale(&self, i: usize) -> ([f32; 2], bool) {
        let (antes, ahora) = (self.antes.caben.max(1), self.ahora.caben.max(1));
        // Filas por debajo de la que no se mueve.
        let baja = |i: usize, caben: usize, ancla: usize| (i / caben) as i64 - ancla as i64;
        let [era, es] = self.ancla;
        let suya = baja(i, ahora, es);
        let primera = i / ahora * ahora;
        let corre = (primera..primera + ahora)
            .find(|k| baja(*k, antes, era) == suya)
            .map(|k| (k % ahora) as i64 - (k % antes) as i64);
        let [ancho, alto] = self.antes.reja.paso;
        let columna = (i % ahora) as i64 - corre.unwrap_or(0);
        let en = [
            columna as f32 * ancho,
            (era as i64 + suya) as f32 * alto - self.antes.bajado,
        ];
        // Detrás de la ficha tampoco había nada que ver: esas asoman enteras.
        let estaba = baja(i, antes, era) == suya;
        (en, estaba || !(0..antes as i64).contains(&columna))
    }

    /// La portada `i`: un fotograma donde sale, y de ahí a su sitio.
    pub(super) fn lleva(&self, pieza: El, i: usize) -> El {
        /// Lo que se ve al empezar de la que ocupa el sitio de otra.
        const ASOMA: f32 = 0.3;
        let ([x0, y0], entera) = self.sale(i);
        let [x, y] = self.ahora.sitio(i);
        let medida = self.antes.reja.mide[0] / self.ahora.reja.mide[0].max(1.0);
        let pieza = if entera || self.falta <= 0.0 && self.como == Anim::INSTANT {
            pieza
        } else {
            pieza
                .opacity(1.0 - (1.0 - ASOMA) * self.falta.min(1.0))
                .opacity_motion(self.como)
        };
        pieza
            // Lo de dentro ya mide lo suyo: lo que cambia de tamaño es la portada entera.
            .motion(Spring::NONE)
            .origin(0.0, 0.0)
            .offset((x0 - x) * self.falta, (y0 - y) * self.falta)
            .offset_motion(self.como)
            .scale(1.0 + (medida - 1.0) * self.falta)
            .scale_motion(self.como)
    }
}

/// Lo que se recuerda de una vista a otra.
pub struct Recogida {
    como: Cell<Como>,
    /// Lo que ya se ha dicho en esta vista: se pregunta desde varios sitios.
    dicho: Cell<Option<Paso>>,
    /// La hora del último fotograma.
    ahora: Cell<f64>,
    /// La rejilla de la vista anterior, y en qué sitio.
    rejilla: Cell<Option<(u64, Puestas)>>,
    vuelo: Cell<Option<(Puestas, Puestas, [usize; 2])>>,
    /// Lo de dentro de la lista también corre con su borde: lo dice cada pantalla, en cada vista.
    corre_todo: Cell<bool>,
    /// Hasta dónde se ve la lista mientras la ficha se funde, de 0 a 1.
    cortina: Live<f32>,
    /// Cuánto se ha bajado la rejilla y lo que se ve de ella de alto.
    corre: Rc<Cell<[f32; 2]>>,
}

impl Default for Recogida {
    fn default() -> Self {
        Self {
            como: Cell::default(),
            dicho: Cell::default(),
            ahora: Cell::default(),
            rejilla: Cell::default(),
            vuelo: Cell::default(),
            corre_todo: Cell::default(),
            cortina: Live::new(1.0),
            corre: Rc::default(),
        }
    }
}

fn huella(lugar: &str, cuantas: usize) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    (lugar, cuantas).hash(&mut h);
    h.finish()
}

impl Recogida {
    /// La caja por la que se desliza una rejilla que lleva la ficha al lado.
    pub(super) fn sigue(&self, caja: El) -> El {
        let corre = Rc::clone(&self.corre);
        caja.chain_scroll_offset(move |p| corre.set([p.offset[1], p.viewport[1]]))
    }

    /// Empieza otra vista.
    pub(super) fn otra_vista(&self) {
        self.dicho.set(None);
        self.corre_todo.set(false);
    }

    /// En esta pantalla lo de cada fila es lo mismo con la ficha y sin ella: al crecer la lista, corre con su borde. Donde
    /// no, la lista está ya en su sitio y la ficha la va descubriendo.
    pub(super) fn que_corra(&self) {
        self.corre_todo.set(true);
    }

    /// Coloca la lista, que con la ficha mide `estrecha` de `ancho`.
    pub(super) fn coloca(&self, lista: El, estrecha: f32, ancho: f32) -> El {
        match self.paso() {
            Paso::Quieta => lista,
            Paso::DeGolpe => lista.instant_changes(),
            Paso::Funde => {
                if self.como.get().vistas == 0 {
                    self.cortina
                        .set((estrecha / ancho.max(1.0)).clamp(0.0, 1.0));
                }
                lista
                    .instant_changes()
                    .clip_x()
                    .origin(0.0, 0.5)
                    .live_w_frac(&self.cortina)
            }
            // Acaba donde empieza la ficha.
            Paso::Crece if self.corre_todo.get() && !self.con_vuelo() => {
                lista.clip_x().motion(SE_VA).animate_layout()
            }
            Paso::Crece => lista.clip_x().motion(SE_VA),
            Paso::Mengua => lista.clip_x().motion(VIENE),
        }
    }

    /// Lo de dentro de la lista, si no corre con ella.
    pub(super) fn por_dentro(&self, dentro: El) -> El {
        let corre = match self.paso() {
            Paso::Crece => self.corre_todo.get(),
            Paso::Mengua => self.con_vuelo(),
            _ => return dentro,
        };
        if corre {
            dentro
        } else {
            dentro.instant_changes()
        }
    }

    /// ¿Se está abriendo o cerrando? La medida de la cabecera llega un par de vistas después: hasta entonces vale lo
    /// mismo.
    pub(super) fn mirar(&self, en: Pantalla, hay: bool, quieto: bool) -> Paso {
        const VISTAS: u8 = 3;
        const PLAZO: f64 = 1.0;
        if let Some(dicho) = self.dicho.get() {
            return dicho;
        }
        let mut c = self.como.get();
        let pasado = c.desde.map_or(0.0, |d| self.ahora.get() - d);
        if c.hay != hay || c.en != Some(en) {
            let volando = c.paso.muelle().is_some() && pasado < DURA;
            let paso = match hay {
                _ if c.hay == hay => Paso::Quieta,
                // En otra pantalla la lista es otra: no viene de ningún sitio.
                _ if c.en != Some(en) => Paso::DeGolpe,
                false if quieto => Paso::Funde,
                _ if quieto => Paso::DeGolpe,
                false => Paso::Crece,
                true if volando => Paso::Mengua,
                true => Paso::DeGolpe,
            };
            c = Como {
                en: Some(en),
                hay,
                paso,
                vistas: 0,
                empezo: if volando {
                    self.sitio(&c, pasado)
                } else {
                    f32::from(!c.hay)
                },
                desde: None,
            };
        } else {
            c.vistas = c.vistas.saturating_add(1);
            let sigue = match c.paso {
                Paso::Crece | Paso::Mengua => pasado < DURA,
                Paso::Funde => pasado < 2.0 * FUNDE,
                Paso::DeGolpe => c.vistas <= VISTAS && pasado < PLAZO,
                Paso::Quieta => false,
            };
            if !sigue {
                c.paso = Paso::Quieta;
            }
        }
        self.como.set(c);
        self.dicho.set(Some(c.paso));
        c.paso
    }

    /// Lo que se ha dicho en esta vista, si se ha preguntado.
    pub(super) fn paso(&self) -> Paso {
        self.dicho.get().unwrap_or_default()
    }

    /// Cuánto sitio tiene la lista al cabo de `pasado`.
    fn sitio(&self, c: &Como, pasado: f64) -> f32 {
        let llega = f32::from(!c.hay);
        c.paso
            .muelle()
            .map_or(llega, |m| m.sample(c.empezo, 0.0, llega, pasado as f32).0)
    }

    /// ¿Van las portadas de un sitio a otro por su cuenta?
    pub(super) fn con_vuelo(&self) -> bool {
        self.vuelo.get().is_some()
    }

    /// Algo que solo cabe sin la ficha: entra cuando los de su fila ya han llegado a su sitio.
    pub(super) fn al_llegar(&self, pieza: El) -> El {
        if self.paso() == Paso::Crece {
            pieza.enter_delay(0.2)
        } else {
            pieza
        }
    }

    /// Lo que, aun donde todo corre, se monta de otra manera con la ficha y sin ella: cambia de una vez, o lo de antes y lo
    /// de ahora se leerían en el mismo sitio.
    pub(super) fn fija(&self, pieza: El) -> El {
        if self.paso().muelle().is_some() {
            pieza.instant_changes()
        } else {
            pieza
        }
    }

    /// Lo que cambia de una vez, salvo mientras la lista crece: entonces corre con los demás de su fila.
    pub(super) fn de_una_vez(&self, pieza: El) -> El {
        if self.paso().muelle().is_some() {
            pieza
        } else {
            pieza.instant_changes()
        }
    }

    /// Se acaba de pintar un cambio y falta la vista que lo echa a andar.
    pub(super) fn por_empezar(&self) -> bool {
        let c = self.como.get();
        c.desde.is_none() && (c.paso.muelle().is_some() || c.paso == Paso::Funde)
    }

    /// Cada fotograma. Dice si hay que volver a montar la vista: solo una vez, para que las portadas salgan de donde
    /// estaban.
    pub(crate) fn latir(&self, ahora: f64, tx: &mut Tx) -> bool {
        self.ahora.set(ahora);
        let mut c = self.como.get();
        if c.paso == Paso::Quieta {
            return false;
        }
        let empieza = c.desde.is_none();
        let desde = *c.desde.get_or_insert(ahora);
        self.como.set(c);
        if c.paso == Paso::Funde {
            // Ya no se lee: detrás estaba la lista.
            let falta = FUNDE - (ahora - desde);
            if falta <= 0.0 {
                self.cortina.set(1.0);
            } else {
                Reloj::Ficha.en(tx, Duration::from_secs_f64(falta));
            }
        }
        // Para saber por dónde va si se vuelve a abrir. No monta nada.
        if c.paso.muelle().is_some() && ahora - desde < DURA {
            Reloj::Ficha.en(tx, Duration::from_millis(16));
        }
        let vuelve = empieza && self.vuelo.get().is_some();
        if vuelve {
            // Nadie ha tocado nada en esta vuelta: sin decirlo, Rune las pondría en su sitio de golpe.
            tx.animated();
        }
        vuelve
    }

    /// Las portadas de una rejilla que se recoloca, si vienen de otro sitio. Hay que haber preguntado antes por el paso.
    pub(super) fn vuelo(&self, l: &Lista) -> Option<Vuelo> {
        let suya = huella(l.lugar, l.cuantas);
        let c = self.como.get();
        let aqui = |bajado| Puestas {
            caben: l.caben,
            reja: l.reja,
            bajado,
        };
        let [bajado, _] = self.corre.get();
        let antes = self.rejilla.replace(Some((suya, aqui(bajado))));
        if self.paso().muelle().is_none() {
            self.vuelo.set(None);
            return None;
        }
        if c.vistas == 0 {
            let antes = antes
                .filter(|(huella, p)| *huella == suya && p.reja != l.reja)
                .map(|(_, p)| Puestas { bajado, ..p });
            self.vuelo.set(antes.map(|p| {
                let (bajado, ancla) = self.donde_queda(&p, l);
                (p, aqui(bajado), ancla)
            }));
        }
        let (antes, ahora, ancla) = self.vuelo.get().filter(|(_, p, _)| p.reja == l.reja)?;
        let llega = f32::from(!c.hay);
        let (falta, como) = if c.desde.is_none() {
            ((llega - c.empezo).abs(), Anim::INSTANT)
        } else {
            (0.0, self.paso().muelle()?.into())
        };
        Some(Vuelo {
            antes,
            ahora,
            ancla,
            falta,
            como,
        })
    }

    /// Lo que quedará bajada la lista: Rune sujeta la primera fila que asoma, con lo suyo en la que le toque. Y esa fila,
    /// cuál era y cuál es.
    fn donde_queda(&self, antes: &Puestas, l: &Lista) -> (f32, [usize; 2]) {
        let [arriba, abajo] = l.aire;
        let [paso0, paso] = [antes.reja.paso[1], l.reja.paso[1]];
        let bajado = antes.bajado;
        if bajado <= 0.0 || paso0 <= 0.0 || paso <= 0.0 || l.caben == 0 {
            return (bajado.max(0.0), [0, 0]);
        }
        let asoma = ((bajado - arriba - antes.reja.mide[1]) / paso0).floor() + 1.0;
        let asoma = asoma.max(0.0);
        let ancla = [asoma as usize, asoma as usize * antes.caben / l.caben];
        let suya = ancla[1] as f32;
        let filas = l.cuantas.div_ceil(l.caben) as f32;
        let hueco = paso - l.reja.mide[1];
        let tope = arriba + filas * paso - hueco + abajo - self.corre.get()[1];
        let queda = (bajado + suya * paso - asoma * paso0).clamp(0.0, tope.max(0.0));
        (queda, ancla)
    }
}

/// La columna de la ficha: entra en su sitio desde un poco más allá y se va entera hacia el borde, sin apagarse, porque
/// la lista no pasa por debajo. Con «Reducir movimiento», solo se funde.
pub(super) fn entra_y_se_va(s: &State, columna: El) -> El {
    if s.oceano.quieto.get() {
        return columna
            .transition(Transition::opacity())
            .transition_motion(VIENE, Curve::tween(SALIR, Easing::EASE_IN));
    }
    let se_va = Transition::move_edge(Edge::Trailing).fade_last(0.01);
    let entra = if s.recogida.paso() == Paso::Mengua {
        // Vuelve por donde se iba, desde donde esté: con la entrada de siempre daría un salto.
        se_va
    } else {
        Transition::offset(14.0, 0.0).combined(Transition::opacity())
    };
    columna
        .transition(Transition::asymmetric(entra, se_va))
        .transition_motion(VIENE, SE_VA)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn puestas(caben: usize, paso: [f32; 2], bajado: f32) -> Puestas {
        Puestas {
            caben,
            reja: Reja {
                mide: [paso[0] - 18.0, paso[1] - 18.0],
                paso,
            },
            bajado,
        }
    }

    /// Salga de donde salga, ninguna portada empieza encima de otra, y las que ya estaban en su fila empiezan donde se
    /// las veía.
    #[test]
    fn ninguna_sale_de_encima_de_otra() {
        for (de, a) in [(3, 5), (5, 3), (4, 6), (3, 4), (2, 5)] {
            for fila in [0, 1, 7] {
                let (antes, ahora) = (
                    puestas(de, [222.0, 337.0], fila as f32 * 337.0),
                    puestas(a, [201.0, 311.0], (fila * de / a) as f32 * 311.0),
                );
                let v = Vuelo {
                    antes,
                    ahora,
                    ancla: [fila, fila * de / a],
                    falta: 1.0,
                    como: Anim::INSTANT,
                };
                let mut sitios = std::collections::HashSet::new();
                let mut quedan = 0;
                for i in 0..120 {
                    let ([x, y], entera) = v.sale(i);
                    assert!(
                        sitios.insert((x.round() as i64, y.round() as i64)),
                        "de {de} a {a}, fila {fila}: la {i} sale de encima de otra"
                    );
                    if [x, y] == antes.sitio(i) {
                        quedan += 1;
                        assert!(entera, "la {i} ya se veía ahí");
                    }
                }
                assert!(
                    quedan >= de.min(a).min(2),
                    "de {de} a {a}, fila {fila}: {quedan}"
                );
            }
        }
    }
}
