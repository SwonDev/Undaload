//! La marea: la firma visual de Undaload. Se dibuja en tramado ordenado y tiene inercia: toma
//! impulso al buscar o pensar, se calma sola y nunca se congela mientras se ve.

use std::cell::Cell;
use std::sync::LazyLock;
use std::time::Duration;

use rune::{Color, Easing, El, ElementShader, Live, LoopSpec, ShaderSpec, Shape};
use rune::{col, el};

use super::tinta::{Ajustes, con_tinta};
use super::{Lienzo, delfin};
use crate::delfin::Delfin;
use crate::theme::Tokens;

/// Los sombreadores del agua.
pub(crate) fn sombreadores() -> [&'static ShaderSpec; 2] {
    [&MAREA, &TRAMADO]
}

static MAREA: LazyLock<ShaderSpec> = LazyLock::new(|| ShaderSpec::new(include_str!("marea.wgsl")));
static TRAMADO: LazyLock<ShaderSpec> =
    LazyLock::new(|| ShaderSpec::new(include_str!("tramado.wgsl")));

/// Lado de cada punto del tramado.
pub(super) const PUNTO: f32 = 3.5;
/// A qué ritmo se dibuja lo que no para de moverse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cadencia {
    /// Al de la pantalla.
    Despierta,
    /// Sin foco, o si nadie toca nada durante un rato, basta con menos: el mar sigue vivo y la batería lo agradece.
    Tranquila,
    /// Otra ventana la tapa entera y, como mucho, se adivina a través de ella.
    TrasCristal,
}

impl Cadencia {
    /// Lo que se espera de un fotograma al siguiente.
    pub fn espera(self) -> Duration {
        match self {
            Self::Despierta => Duration::ZERO,
            Self::Tranquila => Duration::from_millis(33),
            Self::TrasCristal => Duration::from_millis(125),
        }
    }

    /// Los mismos, por segundo, como los pide Rune: con cero, los de la pantalla.
    fn por_segundo(self) -> f32 {
        match self {
            Self::Despierta => 0.0,
            Self::Tranquila => 30.0,
            Self::TrasCristal => 8.0,
        }
    }
}

/// Segundos sin que nadie toque nada hasta que el agua baja de cadencia.
const VIGILIA: f32 = 20.0;
/// Alto del agua en calma y con oleaje.
const CALMA: f32 = 300.0;
pub(super) const OLEAJE: f32 = 340.0;
const ORILLA: f32 = 190.0;
/// Lo que queda bajo los letreros de «Continuar viendo» con la ventana de siempre.
const REMANSO: f32 = 80.0;
/// Alto del agua cuando algo empieza a llenarse.
const RESACA: f32 = 90.0;

/// El movimiento del mar, en tiempo real: el sombreador lee el tiempo y la bravura sin que haya
/// que volver a construir la vista.
pub struct Oceano {
    /// Tiempo propio del agua: corre más deprisa cuanto más bravo está el mar.
    tiempo: Live<f32>,
    bravura: Live<f32>,
    /// Dónde toca el puntero el agua y con cuánta fuerza: x, y, estela.
    estela: Live<[f32; 4]>,
    toque: [f32; 3],
    ritmo: f32,
    antes: Option<f64>,
    /// «Reducir movimiento» está activo: el agua no avanza.
    pub quieto: Cell<bool>,
    /// Los sombreadores ya están compilados; la primera vez que se abre la app tardan un poco.
    pub listos: Cell<bool>,
    /// La ventana tiene el foco: sin él, el agua sigue a media cadencia.
    pub en_foco: Cell<bool>,
    /// Otra ventana la tapa entera y macOS la da por visible.
    pub tras_cristal: Cell<bool>,
    /// Cuándo fue la última vuelta.
    vuelta: Option<f64>,
    /// A qué ritmo iba cuando se montó la vista.
    montada: Cell<Cadencia>,
    /// El agua que cabe bajo los resultados, si son pocos, sin pasar por detrás de ninguno.
    pub orilla: Cell<Mar>,
    /// El agua que se ha pintado en el panel.
    pub puesta: Cell<Mar>,
    /// A qué altura va y a qué velocidad cambia; `None` hasta que se pinta por primera vez. Con la altura animada
    /// de Rune, dentro de una misma pantalla se quedaba donde estaba.
    altura: Cell<Option<[f32; 2]>>,
    /// Lo que le falta para llegar a su sitio.
    falta: Live<[f32; 2]>,
    antes_altura: Option<f64>,
    /// Segundos de reloj desde la última vez que alguien tocó el agua o cambió el mar. Corren aunque no haya agua: el
    /// haz del buscador también se calma.
    descanso: f32,
    antes_descanso: Option<f64>,
    mar: Option<Mar>,
    /// Por cuánto multiplica el tema lo bravo que está y lo deprisa que va.
    del_tema: (f32, f32),
    pide_el_tema: (f32, f32),
}

impl Default for Oceano {
    fn default() -> Self {
        Self {
            // Lejos de cero, donde todas las ondas coinciden.
            tiempo: Live::new(40.0),
            bravura: Live::new(1.0),
            estela: Live::new([0.0; 4]),
            toque: [0.0; 3],
            // La app se abre con una ola que rompe y se calma.
            ritmo: 3.0,
            antes: None,
            quieto: Cell::new(false),
            listos: Cell::new(false),
            en_foco: Cell::new(true),
            tras_cristal: Cell::new(false),
            vuelta: None,
            montada: Cell::new(Cadencia::Despierta),
            orilla: Cell::new(Mar::Bajamar),
            puesta: Cell::new(Mar::Bajamar),
            altura: Cell::new(None),
            falta: Live::new([0.0; 2]),
            antes_altura: None,
            descanso: 0.0,
            antes_descanso: None,
            mar: None,
            del_tema: (1.0, 1.0),
            pide_el_tema: (1.0, 1.0),
        }
    }
}

impl Oceano {
    /// ¿Merece la pena mover el agua a la cadencia de la pantalla?
    pub fn despierto(&self) -> bool {
        self.cadencia() == Cadencia::Despierta
    }

    pub fn cadencia(&self) -> Cadencia {
        if self.en_foco.get() && self.descanso < VIGILIA {
            Cadencia::Despierta
        } else {
            self.sin_prisa()
        }
    }

    /// La de lo que no necesita la de la pantalla.
    pub fn sin_prisa(&self) -> Cadencia {
        if self.tras_cristal.get() && !self.en_foco.get() {
            Cadencia::TrasCristal
        } else {
            Cadencia::Tranquila
        }
    }

    /// Se monta la vista: a qué ritmo va lo que se mueve en ella.
    pub fn montar(&self) -> Cadencia {
        self.montada.set(self.cadencia());
        self.cadencia()
    }

    /// Se ha despertado o calmado desde que se montó la vista: hay que volver a montarla.
    pub fn cambia_de_ritmo(&self) -> bool {
        self.montada.get() != self.cadencia()
    }

    /// Un empujón, como al entrar en una pantalla.
    pub fn impulsar(&mut self) {
        self.descanso = 0.0;
        self.ritmo = self.ritmo.max(2.0);
    }

    /// El puntero pasa por `x`, `y`, medidos desde donde empieza el agua: deja una estela tan
    /// viva como rápido se mueve.
    pub fn tocar(&mut self, x: f32, y: f32) {
        let recorrido = (x - self.toque[0]).hypot(y - self.toque[1]);
        self.descanso = 0.0;
        self.toque = [x, y, (self.toque[2] + recorrido.min(30.0) / 120.0).min(1.0)];
    }

    /// La vista la ha pintado así. Dice si tiene que subir o bajar hasta ahí: hay que pedir otra vuelta.
    pub fn poner(&self, mar: Mar) -> bool {
        self.puesta.set(mar);
        let [alto, prisa] = self.altura.get().unwrap_or([mar.nivel(), 0.0]);
        self.altura.set(Some([alto, prisa]));
        self.falta.set([0.0, mar.nivel() - alto]);
        alto != mar.nivel()
    }

    /// ¿Le queda aún por bajar hasta `mar`? Los últimos puntos no se notan.
    pub(crate) fn baja_hasta(&self, mar: Mar) -> bool {
        const NI_SE_NOTA: f32 = 6.0;
        let alto = self.altura.get().map_or(0.0, |[alto, _]| alto);
        !self.quieto.get() && alto - mar.nivel() > NI_SE_NOTA
    }

    #[cfg(test)]
    pub(crate) fn falta(&self) -> [f32; 2] {
        self.falta.get()
    }

    /// Sube o baja hasta donde toca, como un muelle sin rebote. Dice si sigue en ello.
    fn nivelar(&mut self, ahora: f64) -> bool {
        const FRECUENCIA: f32 = std::f32::consts::TAU / 0.9;
        let meta = self.puesta.get().nivel();
        let [alto, prisa] = self.altura.get().unwrap_or([meta, 0.0]);
        let lejos = alto - meta;
        if self.quieto.get() || lejos.abs() < 0.25 && prisa.abs() < 2.0 {
            self.antes_altura = None;
            if lejos != 0.0 || prisa != 0.0 {
                self.altura.set(Some([meta, 0.0]));
                self.falta.set([0.0; 2]);
            }
            return false;
        }
        let dt = self
            .antes_altura
            .replace(ahora)
            .map_or(0.0, |antes| (ahora - antes).clamp(0.0, 0.05)) as f32;
        let empuje = prisa + FRECUENCIA * lejos;
        let queda = (-FRECUENCIA * dt).exp();
        let nuevo = (lejos + empuje * dt) * queda;
        self.altura.set(Some([
            meta + nuevo,
            (prisa - FRECUENCIA * empuje * dt) * queda,
        ]));
        self.falta.set([0.0, -nuevo]);
        true
    }

    /// Los instantes por los que pasa lo que se mueve hasta llegar a `ahora`. Tras un cristal se dibuja menos, pero
    /// cada cosa da los pasos de siempre: de una vez avanza poco, para que un parón no se note como un salto.
    pub fn pasos(&mut self, ahora: f64) -> impl Iterator<Item = f64> + use<> {
        const PASO: f64 = 0.042;
        const COMO_MUCHO: f64 = 6.0;
        let van = self.vuelta.replace(ahora).map_or(0.0, |v| ahora - v);
        let cuantos = if self.sin_prisa() == Cadencia::TrasCristal {
            (van / PASO).ceil().clamp(1.0, COMO_MUCHO)
        } else {
            1.0
        };
        let cada = (van / cuantos).min(PASO);
        (0..cuantos as u32)
            .rev()
            .map(move |faltan| ahora - f64::from(faltan) * cada)
    }

    /// Lo que pide el tema puesto: olas y movimiento, respecto a lo de siempre. Llega poco a poco, como si cambiara el
    /// tiempo.
    pub fn segun_el_tema(&mut self, olas: f32, movimiento: f32) {
        self.pide_el_tema = (olas, movimiento);
    }

    /// Avanza hasta el instante `ahora`. `mar` es `None` si no hay agua a la vista. Devuelve si
    /// el agua sigue moviéndose y hace falta otro fotograma.
    #[must_use]
    pub fn avanzar(&mut self, ahora: f64, mar: Option<Mar>) -> bool {
        let nivelando = self.nivelar(ahora);
        self.descanso += self
            .antes_descanso
            .replace(ahora)
            .map_or(0.0, |antes| (ahora - antes).clamp(0.0, 1.0)) as f32;
        let meta = match mar {
            Some(Mar::Oleaje | Mar::Marejada) => 2.7,
            Some(Mar::Calma | Mar::Orilla | Mar::Remanso) => 0.9,
            Some(Mar::Llenando(_)) => 1.5,
            Some(Mar::Bajamar) | None => 0.0,
        };
        if self.quieto.get() || mar.is_none() || (meta == 0.0 && self.ritmo < 0.03) {
            self.antes = None;
            self.mar = mar;
            if mar.is_none() {
                self.ritmo = 0.0;
            }
            return nivelando;
        }
        let dt = self
            .antes
            .replace(ahora)
            .map_or(0.0, |antes| (ahora - antes).clamp(0.0, 0.05)) as f32;
        if mar != self.mar {
            self.mar = mar;
            self.descanso = 0.0;
        }
        // Buscando o pensando, el oleaje es lo que se mira.
        if matches!(mar, Some(Mar::Oleaje | Mar::Marejada)) {
            self.descanso = 0.0;
        }
        // Se embravece deprisa y se calma despacio.
        let viveza = if meta > self.ritmo { 2.6 } else { 0.8 };
        self.ritmo += (meta - self.ritmo) * (1.0 - (-viveza * dt).exp());
        // Con lo que ya hay es una suma de cero: los de serie salen exactos.
        let llega = 1.0 - (-2.6 * dt).exp();
        self.del_tema.0 += (self.pide_el_tema.0 - self.del_tema.0) * llega;
        self.del_tema.1 += (self.pide_el_tema.1 - self.del_tema.1) * llega;
        self.bravura
            .set((0.86 + 0.20 * (self.ritmo - 0.9).clamp(-0.5, 2.2)) * self.del_tema.0);
        self.toque[2] *= (-1.4 * dt).exp();
        let [x, y, fuerza] = self.toque;
        self.estela.set([x, y, fuerza, 0.0]);
        self.tiempo
            .set(self.tiempo.get() + self.ritmo * dt * self.del_tema.1);
        true
    }
}

/// Cómo está el mar al pie del panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mar {
    /// Respira: no hay nada en marcha.
    Calma,
    /// Sube y se embravece: se está buscando o el asistente piensa.
    Oleaje,
    /// Igual de brava, pero sin subir: el asistente trabaja y encima hay una conversación que leer.
    Marejada,
    /// Una lámina baja al pie, con contenido por encima.
    Orilla,
    /// Más baja que la orilla: hay letreros que leer casi hasta el pie.
    Remanso,
    /// Sube con lo que se está llenando, de 0 a 100.
    Llenando(u8),
    /// Se ha retirado: hay contenido que leer.
    Bajamar,
}

impl Mar {
    /// La misma, retirada: es lo que se ve cuando no ha contestado nadie.
    pub(super) fn en_bajamar(self) -> Self {
        match self {
            Self::Bajamar => Self::Bajamar,
            _ => Self::Remanso,
        }
    }

    /// Alto del agua, en puntos.
    pub fn nivel(self) -> f32 {
        match self {
            Self::Calma => CALMA,
            Self::Oleaje => OLEAJE,
            Self::Orilla => ORILLA,
            Self::Remanso | Self::Marejada => REMANSO,
            Self::Llenando(parte) => RESACA + (OLEAJE - RESACA) * f32::from(parte.min(100)) / 100.0,
            Self::Bajamar => 0.0,
        }
    }
}

/// La que cabe al pie de una lista corta, o ninguna.
pub(super) fn la_mas_alta(libre: f32) -> Mar {
    [Mar::Orilla, Mar::Remanso]
        .into_iter()
        .find(|mar| libre >= mar.nivel())
        .unwrap_or(Mar::Bajamar)
}

/// La más alta que cabe en lo que queda debajo de lo que se lee.
pub(super) fn la_que_cabe(libre: f32) -> Mar {
    /// Las crestas se quedan por debajo del nivel, y la más alta no cae en medio, donde va el mensaje.
    const CRESTA: f32 = 0.85;
    [Mar::Calma, Mar::Orilla, Mar::Remanso]
        .into_iter()
        .find(|mar| libre >= mar.nivel() * CRESTA)
        .unwrap_or(Mar::Bajamar)
}

/// Lo que queda debajo de un mensaje centrado en el panel ([`super::piezas::mensaje`]). `ocupa` es lo que le quitan lo
/// de encima y él mismo.
pub(super) fn bajo_el_mensaje(l: &Lienzo, ocupa: f32) -> Mar {
    let muelle = if l.muelle { super::marco::MUELLE } else { 0.0 };
    la_que_cabe((l.alto - l.flota - muelle) * 0.5 - l.k.text_size(ocupa))
}

/// La marea, pegada al pie de su contenedor y detrás del contenido.
pub(crate) fn marea(l: &Lienzo, oceano: &Oceano, mar: Mar) -> El {
    con_delfin(l, oceano, mar, None)
}

/// La misma, con el delfín si está saltando en ella.
pub(super) fn con_delfin(l: &Lienzo, oceano: &Oceano, mar: Mar, delfin: Option<&Delfin>) -> El {
    let nivel = mar.nivel();
    // La esquina del panel: el agua no puede salirse por ella.
    let esquina = if l.compacto { 0.0 } else { l.tk.r_panel };
    let ajustes = tintas(
        &l.tk.marea,
        Ajustes::new()
            .live_f32(&oceano.tiempo)
            .f32(PUNTO)
            .f32(if l.tk.dark { 0.95 } else { 0.88 })
            .live_f32(&oceano.bravura),
    )
    .live_vec4(&oceano.estela);
    let salto = delfin.and_then(|d| d.salto().map(|salto| (salto, &d.vivo)));
    let agua = el().absolute(0.0, 0.0).w_full().h(OLEAJE);
    let agua = match salto {
        Some((salto, vivo)) => agua.shader(delfin::con_el(ajustes.clone(), salto, vivo, 0.0)),
        None => con_tinta(agua, &MAREA, ajustes.clone(), None),
    };
    col()
        .key("marea")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .justify_end()
        .inert()
        .a11y_hidden()
        .clip_corners([0.0, 0.0, esquina, esquina])
        .children(
            salto.map(|(salto, vivo)| {
                delfin::cielo(ajustes, salto, vivo).live_offset(&oceano.falta)
            }),
        )
        .child(
            el().key("agua")
                .w_full()
                .h(nivel)
                .live_offset(&oceano.falta)
                // Su altura ya la lleva `falta`: si la animara también Rune, al bajar daría antes un salto hacia arriba.
                .instant_changes()
                .child(agua),
        )
}

/// La marea de verdad, en una pieza de `ancho` por `alto`.
pub(crate) fn cresta(l: &Lienzo, oceano: &Oceano, ancho: f32, alto: f32) -> El {
    /// Vista algo de lejos: en una pieza pequeña cabrían dos olas.
    const LEJOS: f32 = 1.7;
    let ajustes = tintas(
        &l.tk.marea,
        Ajustes::new()
            .live_f32(&oceano.tiempo)
            .f32(2.5)
            .f32(if l.tk.dark { 0.95 } else { 0.88 })
            .live_f32(&oceano.bravura),
    )
    .vec4([0.0; 4])
    .f32(LEJOS);
    let pieza = el()
        .absolute(0.0, 0.0)
        .size(ancho, alto)
        .inert()
        .a11y_hidden();
    con_tinta(pieza, &MAREA, ajustes, None)
}

/// La ola de un tema en pequeño y quieta, para elegirlo: el mismo sombreador, visto de lejos.
pub(crate) fn muestra(tk: &Tokens, ancho: f32, alto: f32) -> El {
    const INSTANTE: f32 = 47.0;
    const LEJOS: f32 = 3.4;
    let ajustes = tintas(
        &tk.marea,
        Ajustes::new().f32(INSTANTE).f32(2.0).f32(1.0).f32(1.15),
    )
    .vec4([0.0; 4])
    .f32(LEJOS);
    let pieza = el()
        .absolute(0.0, 0.0)
        .size(ancho, alto)
        .inert()
        .a11y_hidden();
    con_tinta(pieza, &MAREA, ajustes, None)
}

pub(super) fn tintas(cuales: &[Color; 4], ajustes: Ajustes) -> Ajustes {
    cuales.iter().fold(ajustes, |a, tinta| a.color(*tinta))
}

/// Pasa un dibujo a tramado con las tintas de la marea: su opacidad se vuelve densidad de
/// puntos, de `lado` puntos cada uno.
pub(crate) fn tramar(cuales: &[Color; 4], oceano: &Oceano, dibujo: El, lado: f32) -> El {
    let ajustes = tintas(
        cuales,
        Ajustes::new()
            .live_f32(&oceano.tiempo)
            .f32(lado)
            .f32(1.0)
            .f32(0.0),
    );
    // La clave cambia al terminar de compilar: así se repinta lo que no se mueve, que si no se
    // quedaría sin puntos hasta el siguiente cambio.
    dibujo
        .key(if oceano.listos.get() {
            "tramado"
        } else {
            "tramado-compilando"
        })
        .shader(
            ElementShader::new(&*TRAMADO)
                .uniforms(ajustes.de_rune())
                .hide_while_compiling(),
        )
}

/// Una ola pequeña que avanza: algo está en marcha y no se sabe cuánto falta. Siempre va junto a
/// un texto que dice qué es.
pub(crate) fn olita(l: &Lienzo) -> El {
    const ONDA: f32 = 14.0;
    const ANCHO: f32 = 28.0;
    const ALTO: f32 = 12.0;
    // Al paso del agua: si no, ella sola mantendría la ventana entera al ritmo de la pantalla.
    let pasos = l.cadencia.por_segundo();
    let tinta = l.tk.accent;
    let largo = ANCHO + ONDA;
    el().w(ANCHO)
        .h(ALTO)
        .clip_x()
        .mask_fade_x(0.25, 0.25)
        .a11y_hidden()
        .child(
            el().absolute(-ONDA, 0.0)
                .w(largo)
                .h(ALTO)
                .shape_with(move |[w, h], _| {
                    let filo: Vec<[f32; 2]> = (0..=(w as usize * 2))
                        .map(|i| {
                            let x = i as f32 / 2.0;
                            let a = std::f32::consts::TAU * x / ONDA;
                            [x, h / 2.0 - 2.6 * (a.cos() + 0.28 * (2.0 * a).cos())]
                        })
                        .collect();
                    Shape::new().stroke(filo, 1.75, tinta)
                })
                // Una onda exacta a ritmo constante: el bucle no tiene costura.
                .looping(
                    LoopSpec::slide(0.9, [0.0, 0.0], [ONDA / largo, 0.0])
                        .easing(Easing::Linear)
                        .fps(pasos),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Avanza `segundos` y devuelve si al final sigue pidiendo fotogramas.
    fn pasar(o: &mut Oceano, t: &mut f64, segundos: f64, mar: Option<Mar>) -> bool {
        let fin = *t + segundos;
        let mut sigue = false;
        while *t < fin {
            *t += 1.0 / 120.0;
            sigue = o.avanzar(*t, mar);
        }
        sigue
    }

    #[test]
    fn el_mar_respira_se_embravece_y_se_calma() {
        let (mut o, mut t) = (Oceano::default(), 0.0);
        assert!(pasar(&mut o, &mut t, 8.0, Some(Mar::Calma)));
        let calma = o.ritmo;
        assert!((0.85..1.1).contains(&calma), "en calma no se para: {calma}");
        pasar(&mut o, &mut t, 2.0, Some(Mar::Oleaje));
        assert!(o.ritmo > 2.5);
        pasar(&mut o, &mut t, 8.0, Some(Mar::Calma));
        assert!(o.ritmo < 1.1);
    }

    /// Tras una ventana de cristal se dibuja menos, no se mueve más despacio.
    #[test]
    fn tras_un_cristal_el_agua_llega_al_mismo_sitio() {
        let recorre = |tras_cristal: bool, cada: f64| {
            let mut o = Oceano::default();
            o.en_foco.set(false);
            o.tras_cristal.set(tras_cristal);
            let mut fotogramas = 0;
            for i in 0..=(20.0 / cada) as u32 {
                for paso in o.pasos(f64::from(i) * cada) {
                    let _ = o.avanzar(paso, Some(Mar::Calma));
                }
                fotogramas += 1;
            }
            (o.tiempo.get(), o.ritmo, fotogramas)
        };
        let (llega, ritmo, muchos) = recorre(false, 1.0 / 30.0);
        let (tambien, suyo, pocos) = recorre(true, 0.125);
        assert!((llega - tambien).abs() < 0.15, "{llega} y {tambien}");
        assert!((ritmo - suyo).abs() < 0.01, "{ritmo} y {suyo}");
        assert!(pocos * 3 < muchos);
    }

    #[test]
    fn tras_un_cristal_va_mas_despacio_hasta_que_se_quita() {
        let o = Oceano::default();
        o.en_foco.set(false);
        assert_eq!(o.montar(), Cadencia::Tranquila);
        o.tras_cristal.set(true);
        assert!(o.cambia_de_ritmo(), "la olita se monta otra vez a su paso");
        assert_eq!(o.montar(), Cadencia::TrasCristal);
        o.tras_cristal.set(false);
        assert_eq!(o.cadencia(), Cadencia::Tranquila);
        o.tras_cristal.set(true);
        o.en_foco.set(true);
        assert_eq!(o.cadencia(), Cadencia::Despierta, "con el foco manda él");
    }

    #[test]
    fn sin_agua_a_la_vista_no_pide_fotogramas() {
        let (mut o, mut t) = (Oceano::default(), 0.0);
        assert!(!pasar(&mut o, &mut t, 9.0, None));
        let parado = o.tiempo.get();
        assert!(pasar(&mut o, &mut t, 1.0, Some(Mar::Calma)));
        assert!(o.tiempo.get() > parado, "al volver, sigue");

        let parado = o.tiempo.get();
        o.quieto.set(true);
        assert!(!pasar(&mut o, &mut t, 1.0, Some(Mar::Oleaje)));
        assert_eq!(o.tiempo.get(), parado, "con movimiento reducido");
    }

    #[test]
    fn el_agua_descansa_si_nadie_la_toca() {
        let (mut o, mut t) = (Oceano::default(), 0.0);
        pasar(&mut o, &mut t, 5.0, Some(Mar::Calma));
        assert!(o.despierto());
        pasar(&mut o, &mut t, 20.0, Some(Mar::Calma));
        assert!(!o.despierto());
        o.tocar(10.0, 10.0);
        assert!(o.despierto());
        pasar(&mut o, &mut t, 40.0, Some(Mar::Oleaje));
        assert!(o.despierto(), "mientras busca no descansa");
        o.en_foco.set(false);
        assert!(!o.despierto());
    }

    #[test]
    fn volver_a_la_ventana_no_da_un_salto() {
        let (mut o, mut t) = (Oceano::default(), 0.0);
        pasar(&mut o, &mut t, 1.0, Some(Mar::Calma));
        let antes = o.tiempo.get();
        // Un minuto sin fotogramas, como al dormir el Mac.
        let _ = o.avanzar(t + 60.0, Some(Mar::Calma));
        assert!(o.tiempo.get() - antes < 0.2);
    }
}
