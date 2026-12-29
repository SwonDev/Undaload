//! La identidad, la transparencia, el tamaño del texto y la densidad elegidas, y el paso de unas
//! identidades a otras.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;

use crate::mis_temas::MisTemas;
use crate::temas::suyo::{Mandos, TemaSuyo};
use crate::temas::{Identidad, Paleta};
use crate::theme::Aspecto;
use crate::transparencia::DE_SERIE;

/// Segundos que tarda en cambiar el tema.
const DURA: f32 = 0.5;

/// Cuánto sitio se da a cada fila.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Densidad {
    Comoda,
    #[default]
    Normal,
    Compacta,
}

impl Densidad {
    pub const TODAS: [Self; 3] = [Self::Comoda, Self::Normal, Self::Compacta];

    pub fn id(self) -> &'static str {
        match self {
            Self::Comoda => "comoda",
            Self::Normal => "normal",
            Self::Compacta => "compacta",
        }
    }

    pub fn nombre(self) -> &'static str {
        match self {
            Self::Comoda => t!("Cómoda"),
            Self::Normal => t!("Normal"),
            Self::Compacta => t!("Compacta"),
        }
    }

    pub fn de_id(id: &str) -> Option<Self> {
        Self::TODAS.into_iter().find(|d| d.id() == id)
    }

    /// Lo que mide una fila respecto a la normal. En la más prieta aún caben sus dos renglones.
    pub fn factor(self) -> f32 {
        match self {
            Self::Comoda => 1.16,
            Self::Normal => 1.0,
            Self::Compacta => 0.84,
        }
    }
}

/// El mar que se mueve y lo que se transparenta. De serie se hace caso a «Reducir movimiento» y «Reducir
/// transparencia» de macOS; quien los tenga puestos por otra app puede querer aquí el agua viva, y al revés.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Efectos {
    #[default]
    ComoElMac,
    Siempre,
    Nunca,
}

impl Efectos {
    pub const TODOS: [Self; 3] = [Self::ComoElMac, Self::Siempre, Self::Nunca];

    pub fn id(self) -> &'static str {
        match self {
            Self::ComoElMac => "mac",
            Self::Siempre => "siempre",
            Self::Nunca => "nunca",
        }
    }

    pub fn nombre(self) -> &'static str {
        match self {
            Self::ComoElMac => t!("Como el Mac"),
            Self::Siempre => t!("Siempre"),
            Self::Nunca => t!("Nunca"),
        }
    }

    pub fn de_id(id: &str) -> Option<Self> {
        Self::TODOS.into_iter().find(|e| e.id() == id)
    }

    /// Lo que se hace si macOS pide, o no pide, reducirlo.
    pub fn reduce(self, el_mac: bool) -> bool {
        match self {
            Self::ComoElMac => el_mac,
            Self::Siempre => false,
            Self::Nunca => true,
        }
    }
}

/// El tamaño del texto, siempre a partir del que se use en macOS.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Letra {
    Menor,
    #[default]
    ComoEnElMac,
    Mayor,
    MuyGrande,
}

impl Letra {
    pub const TODAS: [Self; 4] = [Self::Menor, Self::ComoEnElMac, Self::Mayor, Self::MuyGrande];

    pub fn id(self) -> &'static str {
        match self {
            Self::Menor => "menor",
            Self::ComoEnElMac => "mac",
            Self::Mayor => "mayor",
            Self::MuyGrande => "muy-grande",
        }
    }

    pub fn nombre(self) -> &'static str {
        match self {
            Self::Menor => t!("Menor"),
            Self::ComoEnElMac => t!("Del Mac"),
            Self::Mayor => t!("Mayor"),
            Self::MuyGrande => t!("Máximo"),
        }
    }

    pub fn de_id(id: &str) -> Option<Self> {
        Self::TODAS.into_iter().find(|l| l.id() == id)
    }

    fn factor(self) -> f32 {
        match self {
            Self::Menor => 0.92,
            Self::ComoEnElMac => 1.0,
            Self::Mayor => 1.15,
            Self::MuyGrande => 1.3,
        }
    }
}

/// Hasta dónde encoge y crece el texto entre lo que pide macOS y lo elegido aquí: más allá, en la
/// ventana más estrecha no cabrían los controles.
const LETRA: (f32, f32) = (0.92, 1.5);

/// Cuánto se amplía todo, en tantos por ciento: letra, iconos, controles y márgenes a la vez, como la página en un
/// navegador. El texto llega así al doble sin que se le quede pequeño lo que lo rodea.
pub const AMPLIACIONES: [u16; 5] = [100, 125, 150, 175, 200];

/// Lo menos que tiene que caber en la ventana de la app, en los puntos de la vista: con menos no entran los controles.
pub const LO_JUSTO: (f32, f32) = (390.0, 350.0);

/// Lo que se amplía de verdad en una ventana de ese tamaño en la que tiene que caber `justo`.
pub fn cabe(ampliacion: u16, (ancho, alto): (f32, f32), justo: (f32, f32)) -> f32 {
    // Sin medir aún es infinita, y no estorba.
    let tope = (ancho / justo.0).min(alto / justo.1);
    let tope = if tope.is_nan() { 1.0 } else { tope.max(1.0) };
    (f32::from(ampliacion) / 100.0).clamp(1.0, tope)
}

/// El tema que se lleva: uno de la app o uno de la persona.
#[derive(Clone, Debug, PartialEq)]
pub enum Cual {
    DeSerie(Identidad),
    Suyo(Arc<TemaSuyo>),
}

impl Default for Cual {
    fn default() -> Self {
        Self::DeSerie(Identidad::default())
    }
}

impl From<Identidad> for Cual {
    fn from(i: Identidad) -> Self {
        Self::DeSerie(i)
    }
}

impl Cual {
    pub fn nombre(&self) -> &str {
        match self {
            Self::DeSerie(i) => i.nombre(),
            Self::Suyo(t) => &t.nombre,
        }
    }

    pub fn paleta(&self, oscuro: bool) -> Paleta {
        match self {
            Self::DeSerie(i) => i.paleta(oscuro),
            Self::Suyo(t) => t.paleta(oscuro),
        }
    }

    pub fn mandos(&self) -> Mandos {
        match self {
            Self::DeSerie(_) => Mandos::DE_SERIE,
            Self::Suyo(t) => t.mandos,
        }
    }
}

/// Lo elegido y, mientras cambia, de dónde viene.
#[derive(Debug)]
pub struct Apariencia {
    puesta: Cual,
    /// La transparencia que eligió la persona. Un tema suyo puede traer otra.
    nivel: f32,
    pub densidad: Densidad,
    pub letra: Letra,
    pub efectos: Efectos,
    /// Una de [`AMPLIACIONES`].
    pub ampliacion: u16,
    /// Lo que mide la ventana, sin ampliar. Lo apunta la vista.
    ventana: Cell<(f32, f32)>,
    /// Cuántas veces su tamaño se pinta cada ventana, por su clave; la de la app no tiene.
    puestas: RefCell<HashMap<Option<String>, f32>>,
    /// macOS pide reducir el movimiento o la transparencia. Lo apunta la vista.
    pub el_mac_reduce: Cell<bool>,
    /// Cuántas veces el tamaño de fábrica mide el texto en macOS. Lo apunta la vista.
    del_mac: Cell<f32>,
    cambio: Option<Cambio>,
}

#[derive(Debug)]
struct Cambio {
    /// Los colores de partida, en claro y en oscuro.
    desde: [Paleta; 2],
    empezo: Option<f64>,
    avance: f32,
}

impl Default for Apariencia {
    fn default() -> Self {
        Self::nueva(Identidad::default(), DE_SERIE)
    }
}

impl Apariencia {
    /// Sin transición, como al arrancar.
    pub fn nueva(puesta: impl Into<Cual>, nivel: f32) -> Self {
        Self {
            puesta: puesta.into(),
            nivel: if nivel.is_finite() {
                nivel.clamp(0.0, 1.0)
            } else {
                DE_SERIE
            },
            densidad: Densidad::default(),
            letra: Letra::default(),
            efectos: Efectos::default(),
            ampliacion: AMPLIACIONES[0],
            ventana: Cell::new((f32::INFINITY, f32::INFINITY)),
            puestas: RefCell::default(),
            el_mac_reduce: Cell::new(false),
            del_mac: Cell::new(1.0),
            cambio: None,
        }
    }

    /// Lo guardado, sin transición. Lo que no se entienda, o el tema suyo que ya no esté, vale lo de serie.
    pub fn de(p: &crate::preferencias::Preferencias, suyos: &MisTemas) -> Self {
        let mut suya = Self::nueva(
            suyos.de_id(&p.identidad).unwrap_or_default(),
            p.transparencia,
        )
        .con(
            Densidad::de_id(&p.densidad).unwrap_or_default(),
            Letra::de_id(&p.letra).unwrap_or_default(),
            Efectos::de_id(&p.efectos).unwrap_or_default(),
        );
        if AMPLIACIONES.contains(&p.ampliacion) {
            suya.ampliacion = p.ampliacion;
        }
        suya
    }

    /// Con esa densidad, ese tamaño de texto y esos efectos.
    #[must_use]
    pub fn con(mut self, densidad: Densidad, letra: Letra, efectos: Efectos) -> Self {
        self.densidad = densidad;
        self.letra = letra;
        self.efectos = efectos;
        self
    }

    /// El tema puesto.
    pub fn cual(&self) -> &Cual {
        &self.puesta
    }

    /// ¿Es ese, de los de serie?
    pub fn es(&self, identidad: Identidad) -> bool {
        self.puesta == Cual::DeSerie(identidad)
    }

    /// Lo que cambia el tema además del color.
    pub fn mandos(&self) -> Mandos {
        self.puesta.mandos()
    }

    /// De 0, sutil, a 1, muy transparente.
    pub fn nivel(&self) -> f32 {
        self.mandos().transparencia.unwrap_or(self.nivel)
    }

    /// Pasa a otra identidad. Si ya se estaba cambiando, sigue desde donde se ve.
    pub fn poner(&mut self, puesta: impl Into<Cual>) {
        let puesta = puesta.into();
        if puesta == self.puesta {
            return;
        }
        let desde = [false, true].map(|oscuro| self.paleta(oscuro));
        self.puesta = puesta;
        self.cambio = Some(Cambio {
            desde,
            empezo: None,
            avance: 0.0,
        });
    }

    /// Pasa a lo guardado sin reiniciar, como al traer los ajustes de otro Mac.
    pub fn traer(&mut self, p: &crate::preferencias::Preferencias, suyos: &MisTemas) {
        let nueva = Self::de(p, suyos);
        self.poner(nueva.puesta);
        self.nivel = nueva.nivel;
        self.densidad = nueva.densidad;
        self.letra = nueva.letra;
        self.efectos = nueva.efectos;
        self.ampliacion = nueva.ampliacion;
    }

    /// Cambia cuánto se transparenta, al momento. Con un tema suyo que trae la suya, es la del tema.
    pub fn transparentar(&mut self, nivel: f32) {
        let nivel = if nivel.is_finite() {
            nivel.clamp(0.0, 1.0)
        } else {
            DE_SERIE
        };
        match &mut self.puesta {
            Cual::Suyo(t) if t.mandos.transparencia.is_some() => {
                Arc::make_mut(t).mandos.transparencia = Some(nivel);
            }
            _ => self.nivel = nivel,
        }
    }

    /// El tamaño que se usa en macOS, que puede cambiar con la app abierta.
    pub fn en_el_mac(&self, escala: f32) {
        self.del_mac.set(escala);
    }

    /// Cuántas veces su tamaño se pinta todo en una ventana así, que se apunta para saber qué más cabe.
    pub fn ampliar(&self, ventana: (f32, f32)) -> f32 {
        self.ventana.set(ventana);
        cabe(self.ampliacion, ventana, LO_JUSTO)
    }

    /// Cuántas veces su tamaño sale una ventana que mide lo que haga falta, como el panel de la barra. Con la letra ya
    /// mayor crece menos: el doble entre las dos cosas, que más no cabría en la pantalla.
    pub fn suelta(&self) -> f32 {
        (f32::from(self.ampliacion) / 100.0)
            .min(2.0 / self.escala())
            .max(1.0)
    }

    pub fn apuntar(&self, ventana: Option<&str>, veces: f32) {
        self.puestas
            .borrow_mut()
            .insert(ventana.map(str::to_owned), veces);
    }

    /// Cuántas veces su tamaño se pinta esa ventana: lo que va de sus puntos a los de la pantalla.
    pub fn puesta(&self, ventana: Option<&str>) -> f32 {
        let puestas = self.puestas.borrow();
        puestas
            .get(&ventana.map(str::to_owned))
            .copied()
            .unwrap_or(1.0)
    }

    /// Lo que se ve ampliado ahora, en tantos por ciento. En una ventana pequeña puede ser menos que lo elegido.
    pub fn ampliado(&self) -> u16 {
        (cabe(self.ampliacion, self.ventana.get(), LO_JUSTO) * 100.0).round() as u16
    }

    /// La siguiente ampliación, o la de antes, desde lo que se ve. Nada si ya no hay otra o no cabe.
    pub fn otra_ampliacion(&self, mas: bool) -> Option<u16> {
        let ahora = self.ampliado();
        if mas {
            AMPLIACIONES
                .into_iter()
                .find(|a| *a > ahora)
                .filter(|a| (cabe(*a, self.ventana.get(), LO_JUSTO) * 100.0).round() as u16 > ahora)
        } else {
            AMPLIACIONES.into_iter().rev().find(|a| *a < ahora)
        }
    }

    /// Cuántas veces el de siempre mide el texto.
    pub fn escala(&self) -> f32 {
        let escala = self.del_mac.get() * self.letra.factor();
        if escala.is_finite() {
            escala.clamp(LETRA.0, LETRA.1)
        } else {
            1.0
        }
    }

    /// Avanza la transición hasta `ahora`; con `quieto` termina ya. Devuelve si algo ha cambiado.
    #[must_use]
    pub fn avanzar(&mut self, ahora: f64, quieto: bool) -> bool {
        let Some(c) = &mut self.cambio else {
            return false;
        };
        let empezo = *c.empezo.get_or_insert(ahora);
        let t = ((ahora - empezo) as f32 / DURA).clamp(0.0, 1.0);
        c.avance = t * t * (3.0 - 2.0 * t);
        if t >= 1.0 || quieto {
            self.cambio = None;
        }
        true
    }

    /// ¿Está cambiando de tema?
    pub fn cambia(&self) -> bool {
        self.cambio.is_some()
    }

    fn paleta(&self, oscuro: bool) -> Paleta {
        let meta = self.puesta.paleta(oscuro);
        match &self.cambio {
            Some(c) => c.desde[usize::from(oscuro)].hacia(&meta, c.avance),
            None => meta,
        }
    }

    /// Lo que se ve ahora mismo.
    pub fn aspecto(&self, oscuro: bool, activa: bool) -> Aspecto {
        let mandos = self.mandos();
        Aspecto {
            paleta: self.paleta(oscuro),
            nivel: self.nivel(),
            activa,
            escala: self.escala(),
            esquinas: mandos.esquinas,
            letra: mandos.letra,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cambiar_de_tema_es_un_paso_continuo_que_termina() {
        let mut a = Apariencia::default();
        let antes = a.aspecto(true, true);
        a.poner(Identidad::Coral);
        assert_eq!(a.aspecto(true, true), antes, "empieza donde estaba");
        assert!(a.avanzar(10.0, false) && a.cambia());
        assert!(a.avanzar(10.25, false));
        let medio = a.aspecto(true, true).paleta;
        assert_ne!(medio, antes.paleta);
        // A medias se elige otro: no salta.
        a.poner(Identidad::Abisal);
        assert_eq!(a.aspecto(true, true).paleta, medio);
        assert!(a.avanzar(11.0, false) && a.avanzar(12.0, false));
        assert_eq!(a.aspecto(true, true).paleta, Identidad::Abisal.paleta(true));
        assert!(!a.cambia() && !a.avanzar(13.0, false), "en reposo no gasta");
    }

    #[test]
    fn el_texto_sigue_al_del_mac_y_no_se_sale_de_lo_que_cabe() {
        let mut a = Apariencia::default();
        assert_eq!(a.aspecto(true, true).escala, 1.0);
        a.en_el_mac(1.2);
        assert_eq!(a.escala(), 1.2);
        a.letra = Letra::Mayor;
        assert!((a.escala() - 1.38).abs() < 0.001, "a partir del suyo");
        a.en_el_mac(3.0);
        assert_eq!(a.escala(), LETRA.1);
        a.en_el_mac(f32::NAN);
        assert_eq!(a.escala(), 1.0);
        for l in Letra::TODAS {
            assert_eq!(Letra::de_id(l.id()), Some(l));
        }
        for d in Densidad::TODAS {
            assert_eq!(Densidad::de_id(d.id()), Some(d));
        }
    }

    #[test]
    fn todo_se_amplia_al_doble_y_no_mas_de_lo_que_cabe() {
        let a = Apariencia {
            ampliacion: 200,
            ..Apariencia::default()
        };
        assert_eq!(a.ampliar((1120.0, 740.0)), 2.0, "la ventana de serie");
        assert_eq!((a.ampliado(), a.otra_ampliacion(true)), (200, None));
        assert_eq!(a.otra_ampliacion(false), Some(175));
        // Al estrecharla se queda en lo que cabe, y desde ahí se sigue.
        assert_eq!(a.ampliar((585.0, 740.0)), 1.5);
        assert_eq!((a.ampliado(), a.otra_ampliacion(true)), (150, None));
        assert_eq!(a.otra_ampliacion(false), Some(125));
        assert_eq!(a.ampliar((390.0, 420.0)), 1.0);
        assert_eq!(
            (a.otra_ampliacion(true), a.otra_ampliacion(false)),
            (None, None)
        );
        assert_eq!(a.ampliar((f32::NAN, 0.0)), 1.0);
        // Antes de pintar no se sabe lo que mide, y se ofrece igual.
        assert_eq!(Apariencia::default().otra_ampliacion(true), Some(125));
        // Con la letra al máximo, lo que va suelto no pasa del doble.
        let mut a = a;
        assert_eq!(a.suelta(), 2.0);
        a.letra = Letra::MuyGrande;
        assert!((a.suelta() * a.escala() - 2.0).abs() < 0.001);
        // Lo guardado que no se entienda vale lo de serie.
        let p = crate::preferencias::Preferencias {
            ampliacion: 9000,
            ..Default::default()
        };
        assert_eq!(Apariencia::de(&p, &MisTemas::default()).ampliacion, 100);
    }

    #[test]
    fn con_movimiento_reducido_cambia_de_golpe() {
        let mut a = Apariencia::default();
        a.poner(Identidad::Grafito);
        assert!(a.avanzar(1.0, true) && !a.cambia());
        a.transparentar(7.0);
        assert_eq!(a.nivel(), 1.0);
        a.transparentar(f32::NAN);
        assert_eq!(a.nivel(), DE_SERIE);
    }
}
