//! Los días grandes se celebran, una vez y sin estorbar, con Undine mirándolo. En Año Nuevo el mar suelta cohetes de
//! gotas, el último forma el número del año y todo cae al agua (`undaload-agua::fuegos`). La noche de Reyes, donde se
//! celebra, sale una estrella y pasan los tres (`undaload-agua::reyes`). Aquí se decide cuándo.
//!
//! Se apunta el año, no la hora: ni al abrir otra vez, ni al cambiar de zona horaria se repite. Espera a la portada, y si
//! ese día no se llega a ver, se deja pasar.

use std::cell::Cell;
use std::time::Duration;

use rune::{Live, Pixels, Tx};
use undaload_agua::festejos::{self, Cual, Festejo};
use undaload_agua::fuegos::{self, Cielo, Fuegos};
use undaload_agua::reyes::{self, Reyes};
use undaload_sistema::calendario;
use undaload_sistema::celebradas::{self, Estacion, Fiesta as Celebrada};

use crate::state::State;
use crate::vista::undine::fiesta::Fiesta;

/// Lado de un punto: el del mar.
pub(crate) const PUNTO: f32 = 3.5;
/// Segundos sin escribir para que pueda empezar.
const SIN_ESCRIBIR: f64 = 1.2;
/// Lo que se deja ver la portada antes de empezar.
const ANTES: f64 = 0.8;
/// Cada cuánto se mira si ya es el día.
const CADA: f64 = 1.0;
/// Segundos que tarda en apartarse.
const APARTARSE: f32 = 0.15;
/// Con calma, el número se funde, se queda y se va.
const FUNDE: f32 = 0.6;
const SE_LEE: f32 = 2.6;

/// Dónde está cada cosa en la ventana, según la última vista.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Sitios {
    pub ventana: [f32; 2],
    pub panel: Option<[f32; 4]>,
    pub cristal: Option<[f32; 4]>,
    pub ella: Option<[f32; 4]>,
    /// Lo que se lee en medio: las gotas pasan por detrás sin mezclarse con sus letras.
    pub letrero: Option<[f32; 4]>,
    /// A qué altura de la ventana va el agua.
    pub mar: f32,
}

/// Desde qué hora empieza la noche de Reyes, la de Navidad y la de San Juan.
const YA_VIENEN: u32 = 18;
textos! {
    /// Dónde los Reyes son costumbre viva y general: salen solos. El nombre, para elegirlo en Ajustes.
    pub(crate) const CON_REYES: [(&str, &str); 8] = [
        ("ES", t!("España")),
        ("AD", t!("Andorra")),
        ("AR", t!("Argentina")),
        ("MX", t!("México")),
        ("PY", t!("Paraguay")),
        ("PR", t!("Puerto Rico")),
        ("DO", t!("República Dominicana")),
        ("UY", t!("Uruguay")),
    ];
}
/// Dónde quedan pocos que los esperen: no salen solos, y Undine los ofrece.
const SE_OFRECEN: [&str; 6] = ["CL", "CO", "CU", "GQ", "PE", "VE"];

/// Los Reyes, según de dónde sean las fiestas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LosReyes {
    Vienen,
    SeOfrecen,
    No,
}

/// Lo que se celebra, con su año.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dia {
    AnoNuevo(u32),
    /// La noche del 5 y el día 6 son lo mismo: se ve una vez. `vispera`, si aún no han llegado.
    Reyes {
        anio: u32,
        vispera: bool,
    },
    /// Navidad, desde la Nochebuena; Año Nuevo lunar, la noche de San Juan y el cumpleaños de la persona.
    Festejo {
        cual: Cual,
        anio: u32,
        vispera: bool,
    },
}

impl Dia {
    fn clave(self) -> String {
        match self {
            Self::AnoNuevo(anio) => format!("ano-nuevo-{anio}"),
            Self::Reyes { anio, .. } => format!("reyes-{anio}"),
            Self::Festejo { cual, anio, .. } => {
                let cual = match cual {
                    Cual::Nieve => "navidad",
                    Cual::Farolillos => "ano-nuevo-lunar",
                    Cual::Hogueras => "san-juan",
                    Cual::Tarta => "cumple",
                };
                format!("{cual}-{anio}")
            }
        }
    }

    /// Lo que dice Undine.
    fn felicita(self) -> String {
        match self {
            Self::AnoNuevo(anio) => tf!("¡Feliz {anio}!"),
            Self::Reyes { vispera: true, .. } => t!("¡Ya vienen!").to_owned(),
            Self::Reyes { .. } => t!("¿Has mirado los zapatos?").to_owned(),
            Self::Festejo { cual, vispera, .. } => match cual {
                Cual::Nieve if vispera => t!("¡Feliz Nochebuena!"),
                Cual::Nieve => t!("¡Feliz Navidad!"),
                Cual::Farolillos => t!("¡Feliz Año Nuevo Lunar!"),
                Cual::Hogueras => t!("¡Noche de San Juan! ¿Saltamos olas?"),
                Cual::Tarta => t!("¡Feliz cumpleaños!"),
            }
            .to_owned(),
        }
    }
}

/// Por dónde va lo que se ve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Momento {
    Fuegos(fuegos::Momento),
    Reyes(reyes::Momento),
    Festejo(festejos::Momento),
}

/// Lo que se ve en el cielo.
enum Efecto {
    Fuegos(Fuegos),
    Reyes(Reyes),
    Festejo(Festejo),
}

impl Efecto {
    fn nuevo(cielo: Cielo, dia: Dia, quieto: bool) -> Self {
        match dia {
            Dia::AnoNuevo(anio) if quieto => Self::Fuegos(Fuegos::ya_formado(cielo, anio)),
            Dia::AnoNuevo(anio) => Self::Fuegos(Fuegos::nuevos(cielo, anio)),
            Dia::Reyes { .. } if quieto => Self::Reyes(Reyes::ya_puestos(cielo)),
            Dia::Reyes { .. } => Self::Reyes(Reyes::nuevos(cielo)),
            Dia::Festejo { cual, .. } => Self::Festejo(Festejo::nuevo(cielo, cual)),
        }
    }

    fn avanzar(&mut self, dt: f32) -> bool {
        match self {
            Self::Fuegos(f) => f.avanzar(dt),
            Self::Reyes(r) => r.avanzar(dt),
            Self::Festejo(f) => f.avanzar(dt),
        }
    }

    fn momento(&self) -> Momento {
        match self {
            Self::Fuegos(f) => Momento::Fuegos(f.momento()),
            Self::Reyes(r) => Momento::Reyes(r.momento()),
            Self::Festejo(f) => Momento::Festejo(f.momento()),
        }
    }

    /// Los puntos de ahora, con los que hay a lo ancho y a lo alto.
    fn imagen(&self) -> ([usize; 2], Vec<u8>) {
        match self {
            Self::Fuegos(f) => (f.celdas(), f.imagen()),
            Self::Reyes(r) => (r.celdas(), r.imagen()),
            Self::Festejo(f) => (f.celdas(), f.imagen()),
        }
    }

    /// Hacia dónde se mira, y las gotas que le han caído cerca.
    fn mira(&mut self) -> (Option<[f32; 2]>, usize) {
        match self {
            Self::Fuegos(f) => (f.mira(), f.cerca()),
            Self::Reyes(r) => (r.mira(), 0),
            Self::Festejo(f) => (f.mira(), 0),
        }
    }
}

impl Momento {
    /// Cuándo se felicita: con el número formado, y cuando ya se les ve venir.
    fn felicita(self) -> bool {
        matches!(
            self,
            Self::Fuegos(fuegos::Momento::Numero | fuegos::Momento::Llueve)
                | Self::Reyes(
                    reyes::Momento::Pasan | reyes::Momento::SePara | reyes::Momento::Estalla
                )
                | Self::Festejo(festejos::Momento::Culmina | festejos::Momento::Cae)
        )
    }
}

struct EnCurso {
    dia: Dia,
    efecto: Option<Efecto>,
    quieto: bool,
    /// Lo que lleva, y la hora del fotograma anterior.
    t: f32,
    antes: Option<f64>,
    /// Lo que queda al apartarse, de 1 a 0.
    fuerza: f32,
    apartando: bool,
    felicitado: bool,
}

pub struct Celebra {
    curso: Option<EnCurso>,
    /// Undine, en el sitio de la ola de la portada. Se queda hasta que se deja la portada.
    pub(crate) ella: Option<Box<Fiesta>>,
    pub(crate) sitios: Cell<Sitios>,
    /// Los puntos de ahora mismo.
    pub(crate) puntos: Pixels,
    pub(crate) ve: Live<f32>,
    /// Cuándo se ve la portada sin nada delante desde, y cuándo se miró el día por última vez.
    desde: Option<f64>,
    mirado: f64,
    escrito: Option<f64>,
    tecla: bool,
    /// Se ha pedido verlo otra vez.
    otra: bool,
    /// El día que se da por hoy: para las escenas y las pruebas.
    pub(crate) hoy: Option<(i64, u32, u32)>,
    pub(crate) hora: Option<u32>,
    /// El país de este Mac. Se pregunta una vez.
    pub(crate) pais: Option<String>,
    preguntado: bool,
}

impl Default for Celebra {
    fn default() -> Self {
        Self {
            curso: None,
            ella: None,
            sitios: Cell::default(),
            puntos: Pixels::new(),
            ve: Live::new(0.0),
            desde: None,
            mirado: f64::NEG_INFINITY,
            escrito: None,
            tecla: false,
            otra: false,
            hoy: None,
            hora: None,
            pais: None,
            preguntado: false,
        }
    }
}

impl Celebra {
    /// ¿Hay algo que pintar?
    pub(crate) fn se_ve(&self) -> bool {
        self.curso.as_ref().is_some_and(|c| c.efecto.is_some())
    }

    /// La persona ha tocado algo: se aparta.
    pub(crate) fn tocar(&mut self) {
        if let Some(c) = &mut self.curso {
            c.apartando = true;
        }
    }

    pub(crate) fn teclear(&mut self) {
        self.tecla = true;
        self.tocar();
    }

    /// Verlo otra vez, si no se está viendo ya.
    pub(crate) fn repetir(&mut self) {
        self.otra = self.curso.is_none();
    }

    fn hoy(&self) -> (i64, u32, u32) {
        self.hoy
            .unwrap_or_else(|| crate::formato::fecha_de_aqui(crate::consultor::ahora()))
    }

    pub(crate) fn hora(&self) -> u32 {
        self.hora.unwrap_or_else(crate::formato::hora_del_dia)
    }
}

/// El día grande que es hoy en alguna parte, o para la persona. Su cumpleaños, antes que ninguno.
fn senalado(s: &State) -> Option<Dia> {
    let c = &s.celebra;
    let (anio, mes, dia) = c.hoy();
    let anio = u32::try_from(anio).ok()?;
    let de_noche = c.hora() >= YA_VIENEN;
    let festejo = |cual, vispera| Dia::Festejo {
        cual,
        anio,
        vispera,
    };
    let hoy = dia_de_hoy(s);
    if es_su_cumple(s, hoy) {
        return Some(festejo(Cual::Tarta, false));
    }
    match (mes, dia) {
        (1, 1) => return Some(Dia::AnoNuevo(anio)),
        (1, 5) if de_noche => {
            return Some(Dia::Reyes {
                anio,
                vispera: true,
            });
        }
        (1, 6) => {
            return Some(Dia::Reyes {
                anio,
                vispera: false,
            });
        }
        _ => {}
    }
    match fiesta(s, hoy)? {
        Celebrada::Nochebuena if de_noche => Some(festejo(Cual::Nieve, true)),
        Celebrada::Navidad => Some(festejo(Cual::Nieve, false)),
        Celebrada::AñoNuevoLunar => Some(festejo(Cual::Farolillos, false)),
        Celebrada::SanJuan if de_noche => Some(festejo(Cual::Hogueras, false)),
        _ => None,
    }
}

/// Cómo se llama ese país, si se puede elegir.
pub(crate) fn nombre_del_pais(pais: &str) -> Option<&'static str> {
    let cual = CON_REYES.iter().find(|(suyo, _)| *suyo == pais);
    cual.map(|(_, nombre)| *nombre)
}

/// Al revés: el país que se llama así.
pub(crate) fn pais_de_nombre(nombre: &str) -> Option<&'static str> {
    let pide = crate::formato::llano(nombre);
    let cual = CON_REYES
        .iter()
        .find(|(_, suyo)| crate::formato::llano(suyo) == pide.trim());
    cual.map(|(pais, _)| *pais)
}

/// ¿Se puede guardar? Vacío es el de este Mac.
pub(crate) fn se_puede_elegir(pais: &str) -> bool {
    pais.is_empty() || CON_REYES.iter().any(|(suyo, _)| *suyo == pais)
}

/// El país de sus fiestas: el que ha elegido, o el de este Mac.
fn su_pais(s: &State) -> Option<&str> {
    let elegido = Some(s.preferencias.fiestas_de.as_str()).filter(|p| !p.is_empty());
    elegido.or(s.celebra.pais.as_deref())
}

/// ¿Es hoy un día de luto o de memoria en el país de sus fiestas? No se celebra nada ni se gastan bromas.
pub(crate) fn se_calla_hoy(s: &State) -> bool {
    su_pais(s).is_some_and(|p| undaload_sistema::fiestas::se_calla(p, dia_de_hoy(s)))
}

/// Hoy, contado desde 1970.
pub(crate) fn dia_de_hoy(s: &State) -> i64 {
    let (anio, mes, dia) = s.celebra.hoy();
    calendario::dias(anio, mes, dia)
}

/// Lo que se celebra ese día en el país de sus fiestas, si la persona quiere. Sin saber cuál es, las de España: la app se
/// escribe aquí.
pub(crate) fn fiesta(s: &State, dia: i64) -> Option<Celebrada> {
    let p = &s.preferencias;
    celebradas::de(su_pais(s).unwrap_or("ES"), dia)
        .filter(|f| !p.sin_celebrar && (f.grande() || !p.solo_las_grandes))
}

/// La estación, donde está el Mac y no de donde sean las fiestas.
pub(crate) fn estacion(s: &State, dia: i64) -> Option<Estacion> {
    celebradas::estacion(s.celebra.pais.as_deref().unwrap_or("ES"), dia)
}

/// ¿Es el cumpleaños que ha dicho la persona? El 29 de febrero se celebra el 28 los años que no lo hay.
pub(crate) fn es_su_cumple(s: &State, dia: i64) -> bool {
    let (anio, mes, numero) = calendario::fecha(dia);
    let bisiesto = calendario::dias(anio, 3, 1) - calendario::dias(anio, 2, 28) == 2;
    match cumple(&s.preferencias.cumple) {
        Some((2, 29)) if !bisiesto => (mes, numero) == (2, 28),
        suyo => suyo == Some((mes, numero)),
    }
}

/// «03-14», si es un día que existe.
pub(crate) fn cumple(texto: &str) -> Option<(u32, u32)> {
    let (mes, dia) = texto.split_once('-')?;
    let (mes, dia) = (mes.parse().ok()?, dia.parse().ok()?);
    // Un año bisiesto: el 29 de febrero vale.
    let hay = (1..=12).contains(&mes)
        && (1..=31).contains(&dia)
        && calendario::fecha(calendario::dias(2028, mes, dia)) == (2028, mes, dia);
    hay.then_some((mes, dia))
}

/// De dónde son las fiestas: el país que se ha elegido, o el de este Mac.
fn los_reyes(s: &State) -> LosReyes {
    match su_pais(s) {
        Some(p) if CON_REYES.iter().any(|(suyo, _)| *suyo == p) => LosReyes::Vienen,
        Some(p) if SE_OFRECEN.contains(&p) => LosReyes::SeOfrecen,
        _ => LosReyes::No,
    }
}

/// Lo que se celebra hoy, si hay algo. `pedido`, si lo pide la persona: entonces también lo que no sale solo.
fn toca(s: &State, pedido: bool) -> Option<Dia> {
    let hay = senalado(s).filter(|_| !se_calla_hoy(s));
    hay.filter(|dia| match dia {
        Dia::AnoNuevo(_) | Dia::Festejo { .. } => true,
        Dia::Reyes { .. } => match los_reyes(s) {
            LosReyes::Vienen => true,
            LosReyes::SeOfrecen => pedido,
            LosReyes::No => false,
        },
    })
}

/// Lo que se celebra hoy, si ya se ha visto. Undine se acuerda.
pub(crate) fn visto_hoy(s: &State) -> Option<Dia> {
    toca(s, true).filter(|dia| s.momentos.ya(&dia.clave()))
}

/// ¿Se celebró algo ayer, y se vio?
pub(crate) fn visto_ayer(s: &State) -> bool {
    let (anio, mes, dia) = s.celebra.hoy();
    let Ok(anio) = u32::try_from(anio) else {
        return false;
    };
    let ayer = match (mes, dia) {
        (1, 2) => Dia::AnoNuevo(anio),
        (1, 7) => Dia::Reyes {
            anio,
            vispera: false,
        },
        (12, 26) => Dia::Festejo {
            cual: Cual::Nieve,
            anio,
            vispera: false,
        },
        _ => return false,
    };
    s.momentos.ya(&ayer.clave())
}

/// ¿Está este Mac en España? Sin saberlo, sí: la app se escribe aquí.
pub(crate) fn en_espana(s: &State) -> bool {
    s.celebra.pais.as_deref().is_none_or(|p| p == "ES")
}

/// Lo de hoy no sale solo, y aún no se ha visto: Undine lo ofrece.
pub(crate) fn se_ofrece_hoy(s: &State) -> bool {
    !s.preferencias.sin_celebrar
        && toca(s, false).is_none()
        && toca(s, true).is_some_and(|dia| !s.momentos.ya(&dia.clave()))
}

/// Al abrir la app: de qué país es este Mac.
fn preguntar_el_pais(c: &mut Celebra) {
    if !std::mem::replace(&mut c.preguntado, true) && c.pais.is_none() {
        c.pais = crate::idioma::pais_del_mac();
    }
}

/// ¿Se ve la portada, sin nada delante?
pub(crate) fn cabe(s: &State) -> bool {
    crate::vista::en_portada(s)
        && !crate::vista::tapada(s)
        && s.dialogo.is_none()
        && !s.menus.hay()
        && !s.arrastrando
        && !s.tranquilo
        && s.percances.is_empty()
        && s.flotante.is_none()
        && s.consulta.text.is_empty()
}

/// Avanza hasta `ahora`. Dice si hay que volver a montar la pantalla.
pub(crate) fn avanzar(s: &mut State, ahora: f64, visible: bool, tx: &mut Tx) -> bool {
    preguntar_el_pais(&mut s.celebra);
    if std::mem::take(&mut s.celebra.tecla) {
        s.celebra.escrito = Some(ahora);
    }
    if s.celebra.curso.is_some() {
        return seguir(s, ahora, visible, tx);
    }
    let portada = crate::vista::en_portada(s) && !crate::vista::tapada(s);
    if !portada || !visible {
        s.celebra.desde = None;
        // La ola de la marca vuelve a su sitio en cuanto se sale.
        return !portada && s.celebra.ella.take().is_some();
    }
    let quieto = s.oceano.quieto.get();
    if let Some(ella) = &mut s.celebra.ella
        && ella.avanzar(ahora, quieto, None)
    {
        tx.wake_after(Duration::ZERO);
    }
    // Ya se ha metido en el mar: la portada vuelve a ser la de siempre.
    if s.celebra.ella.as_ref().is_some_and(|e| e.se_ha_ido()) {
        s.celebra.ella = None;
        s.ola.renacer();
        return true;
    }
    if !cabe(s) {
        s.celebra.desde = None;
        return false;
    }
    let desde = *s.celebra.desde.get_or_insert(ahora);
    if std::mem::take(&mut s.celebra.otra) {
        let dia = toca(s, true).filter(|d| !(quieto && matches!(d, Dia::Festejo { .. })));
        return dia.is_some_and(|dia| empezar(s, dia, tx));
    }
    // Estas no tienen versión quieta: con «Reducir movimiento», ninguna.
    let sin_moverse = |dia: &Dia| quieto && matches!(dia, Dia::Festejo { .. });
    if ahora - s.celebra.mirado < CADA || s.preferencias.sin_celebrar {
        return false;
    }
    s.celebra.mirado = ahora;
    let Some(dia) = toca(s, false).filter(|d| !sin_moverse(d)) else {
        return false;
    };
    if s.momentos.ya(&dia.clave()) {
        return false;
    }
    let escribe = s
        .celebra
        .escrito
        .map_or(0.0, |t| SIN_ESCRIBIR - (ahora - t));
    let falta = escribe.max(ANTES - (ahora - desde));
    if falta > 0.0 {
        s.celebra.mirado = f64::NEG_INFINITY;
        tx.wake_after(Duration::from_secs_f64(falta));
        return false;
    }
    empezar(s, dia, tx)
}

fn empezar(s: &mut State, dia: Dia, tx: &mut Tx) -> bool {
    // Se apunta al empezar: si se cierra a medias, tampoco se repite.
    s.momentos.apuntar_ya(&dia.clave());
    crate::sonidos::pedir(s, undaload_voz::Sonido::Logro);
    s.celebra.curso = Some(EnCurso {
        dia,
        efecto: None,
        quieto: s.oceano.quieto.get(),
        t: 0.0,
        antes: None,
        fuerza: 1.0,
        apartando: false,
        felicitado: false,
    });
    if s.celebra.ella.is_none() {
        s.celebra.ella = Some(Box::new(Fiesta::de(dia)));
    }
    s.celebra.ve.set(0.0);
    tx.wake_after(Duration::ZERO);
    true
}

fn cielo(sitios: &Sitios, dia: Dia) -> Option<Cielo> {
    /// Lo que pisan los camellos y la tarta, desde el pie del panel: a la altura del agua los taparía el buscador.
    const SUELO: f32 = 56.0;
    let panel @ [_, y, _, h] = sitios.panel?;
    Some(Cielo {
        ventana: sitios.ventana,
        panel,
        mar: match dia {
            Dia::AnoNuevo(_) => sitios.mar,
            _ => sitios.mar.max(y + h - SUELO),
        },
        cristal: sitios.cristal,
        ella: sitios.ella,
        lado: PUNTO,
    })
}

fn seguir(s: &mut State, ahora: f64, visible: bool, tx: &mut Tx) -> bool {
    let sigue_ahi = cabe(s);
    let c = &mut s.celebra;
    let Some(curso) = &mut c.curso else {
        return false;
    };
    let dt = curso
        .antes
        .replace(ahora)
        .map_or(0.0, |antes| (ahora - antes).clamp(0.0, 0.05)) as f32;
    curso.apartando |= !sigue_ahi;
    let mut nuevos = false;
    if curso.efecto.is_none() {
        // Hasta que ella está puesta no se sabe dónde va cada cosa.
        let puesta = c.sitios.get().ella.is_some() || curso.t > 0.3;
        if let Some(cielo) = cielo(&c.sitios.get(), curso.dia).filter(|_| puesta) {
            curso.efecto = Some(Efecto::nuevo(cielo, curso.dia, curso.quieto));
            curso.t = 0.0;
            nuevos = true;
        }
    }
    curso.t += dt;
    if curso.apartando {
        curso.fuerza -= dt / APARTARSE;
    }
    let mut acaba = !visible || curso.fuerza <= 0.0;
    let mut escena = None;
    if let Some(efecto) = &mut curso.efecto {
        if curso.quieto {
            let (entra, sale) = (curso.t / FUNDE, (2.0 * FUNDE + SE_LEE - curso.t) / FUNDE);
            c.ve.set(entra.min(sale).clamp(0.0, 1.0) * curso.fuerza.max(0.0));
            acaba |= sale <= 0.0;
        } else {
            acaba |= !efecto.avanzar(dt);
            c.ve.set(curso.fuerza.max(0.0));
        }
        if nuevos || !curso.quieto {
            let ([ancho, alto], mut puntos) = efecto.imagen();
            // Con esta fila sabe el sombreador si la tarjeta le cambia los números.
            puntos.extend([128, 128, 128, u8::MAX].repeat(ancho));
            c.puntos.set(ancho as u32, alto as u32 + 1, puntos);
        }
        let (mira, cerca) = efecto.mira();
        escena = Some((efecto.momento(), mira, cerca));
    }
    let felicita = escena.is_some_and(|(m, ..)| m.felicita());
    // A quien escribe o pulsa se le quita todo de delante, también ella.
    let fuera = curso.apartando && matches!(curso.dia, Dia::Festejo { .. });
    if fuera && let Some(ella) = &mut c.ella {
        ella.irse();
    }
    // Quien no quiere verlo también se lleva la felicitación.
    if (felicita || acaba && !fuera) && !curso.felicitado {
        curso.felicitado = true;
        let dice = curso.dia.felicita();
        if let Some(ella) = &mut c.ella {
            ella.felicitar(&dice);
        }
        s.anuncios.push(dice);
    }
    let quieto = s.oceano.quieto.get();
    if let Some(ella) = &mut s.celebra.ella {
        ella.avanzar(ahora, quieto, escena);
    }
    if acaba {
        s.celebra.curso = None;
        s.celebra.ve.set(0.0);
        s.celebra.puntos = Pixels::new();
    }
    tx.wake_after(Duration::ZERO);
    // Lo que dice también se monta.
    nuevos || acaba || felicita && s.celebra.ella.as_mut().is_some_and(|e| e.recien_dicho())
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::escenas::ESCENAS;
    use crate::state::{Dialogo, Pantalla};
    use rune::{App, Env, Runtime};

    /// La portada, el primer día del año.
    fn portada(quieto: bool) -> Runtime<State> {
        let preparar = ESCENAS.iter().find(|(n, _)| *n == "ano-nuevo");
        let mut rt = App::new(crate::app_spec_aislada())
            .headless_runtime((1280.0, 800.0), Env::new(true, 1.0));
        rt.set_system_reduced_motion(quieto);
        (preparar.expect("está").1)(&mut rt.state);
        rt
    }

    /// Pasa el tiempo hasta que `basta`, o `segundos`. Dice si ha llegado.
    fn hasta(rt: &mut Runtime<State>, segundos: f32, basta: impl Fn(&State) -> bool) -> bool {
        for _ in 0..(segundos * 60.0) as usize {
            rt.frame(1.0 / 60.0);
            if basta(&rt.state) {
                return true;
            }
        }
        false
    }

    fn en_marcha(s: &State) -> bool {
        s.celebra.se_ve()
    }

    #[test]
    fn se_celebra_una_vez_y_se_puede_repetir() {
        let mut rt = portada(false);
        assert!(hasta(&mut rt, 3.0, en_marcha), "no empieza");
        assert!(hasta(&mut rt, 12.0, |s| !en_marcha(s)), "no acaba");
        assert!(
            rt.state.celebra.ella.is_some(),
            "ella se queda en la portada"
        );
        assert!(visto_hoy(&rt.state).is_some());
        assert!(!hasta(&mut rt, 4.0, en_marcha), "se repite sola");
        rt.update(|s, _| s.celebra.repetir());
        assert!(hasta(&mut rt, 2.0, en_marcha), "no se puede ver otra vez");
    }

    #[test]
    fn al_salir_de_la_portada_vuelve_la_ola() {
        let mut rt = portada(false);
        assert!(hasta(&mut rt, 3.0, en_marcha));
        rt.update(|s, _| s.ir_a(Pantalla::Descargas));
        assert!(
            hasta(&mut rt, 0.5, |s| !en_marcha(s)),
            "sigue sin verse nadie"
        );
        assert!(hasta(&mut rt, 0.5, |s| s.celebra.ella.is_none()));
    }

    #[test]
    fn espera_a_que_no_haya_nada_delante_y_solo_ese_dia() {
        let mut rt = portada(false);
        rt.state.dialogo = Some(Dialogo::Ayuda);
        assert!(!hasta(&mut rt, 3.0, en_marcha), "encima de un cuadro");
        rt.update(|s, _| s.dialogo = None);
        assert!(hasta(&mut rt, 3.0, en_marcha));

        for (que, cambia) in [
            (
                "otro día",
                (|s| s.celebra.hoy = Some((2027, 1, 2))) as fn(&mut State),
            ),
            ("en modo tranquilo", |s| s.tranquilo = true),
            ("sin quererlo", |s| s.preferencias.sin_celebrar = true),
            ("en otra sección", |s| s.ir_a(Pantalla::Ajustes)),
        ] {
            let mut rt = portada(false);
            cambia(&mut rt.state);
            assert!(!hasta(&mut rt, 3.0, en_marcha), "{que}");
        }
    }

    #[test]
    fn con_una_tecla_se_aparta_y_felicita_igual() {
        let mut rt = portada(false);
        assert!(hasta(&mut rt, 3.0, en_marcha));
        rt.update(|s, _| s.celebra.teclear());
        assert!(hasta(&mut rt, 0.4, |s| !en_marcha(s)), "tarda en apartarse");
        assert!(
            rt.state
                .celebra
                .ella
                .as_ref()
                .is_some_and(|e| e.dice().is_some())
        );
    }

    /// Con «Reducir movimiento» no hay fuegos: el número se funde, y la imagen no cambia.
    #[test]
    fn con_calma_solo_se_funde_el_numero() {
        let mut rt = portada(true);
        assert!(hasta(&mut rt, 3.0, en_marcha));
        let curso = rt.state.celebra.curso.as_ref().expect("en marcha");
        let efecto = curso.efecto.as_ref().expect("puestos");
        assert_eq!(efecto.momento(), Momento::Fuegos(fuegos::Momento::Numero));
        let (_, antes) = efecto.imagen();
        assert!(hasta(&mut rt, 2.0, |s| s.celebra.ve.get() >= 1.0));
        let curso = rt.state.celebra.curso.as_ref().expect("en marcha");
        assert_eq!(curso.efecto.as_ref().expect("puestos").imagen().1, antes);
        assert!(hasta(&mut rt, 5.0, |s| !en_marcha(s)));
    }

    /// La noche del 5 en un Mac de ese país.
    fn vispera(pais: &str) -> Runtime<State> {
        let mut rt = portada(false);
        rt.state.celebra.hoy = Some((2027, 1, 5));
        rt.state.celebra.hora = Some(20);
        rt.state.celebra.pais = Some(pais.to_owned());
        rt
    }

    #[test]
    fn los_reyes_pasan_una_vez_entre_la_noche_del_5_y_el_6() {
        let mut rt = vispera("ES");
        rt.state.celebra.hora = Some(17);
        assert!(!hasta(&mut rt, 2.5, en_marcha), "aún no es de noche");
        rt.state.celebra.hora = Some(18);
        assert!(hasta(&mut rt, 3.0, en_marcha), "no salen");
        let dice = |s: &State| {
            s.celebra
                .ella
                .as_ref()
                .and_then(|e| e.dice().map(str::to_owned))
        };
        assert!(hasta(&mut rt, 5.0, |s| dice(s).as_deref() == Some("¡Ya vienen!")));
        assert!(hasta(&mut rt, 12.0, |s| !en_marcha(s)), "no acaban");
        rt.state.celebra.hoy = Some((2027, 1, 6));
        assert!(!hasta(&mut rt, 3.0, en_marcha), "se repite el 6");
        rt.update(|s, _| s.celebra.repetir());
        assert!(hasta(&mut rt, 2.0, en_marcha), "no se pueden ver otra vez");
    }

    #[test]
    fn quien_abre_el_6_por_la_manana_los_ve_enteros() {
        let mut rt = vispera("MX");
        rt.state.celebra.hoy = Some((2027, 1, 6));
        rt.state.celebra.hora = Some(8);
        assert!(hasta(&mut rt, 3.0, en_marcha));
        let empieza = |s: &State| {
            let curso = s.celebra.curso.as_ref().and_then(|c| c.efecto.as_ref());
            curso.is_some_and(|e| e.momento() == Momento::Reyes(reyes::Momento::Sube))
        };
        assert!(empieza(&rt.state), "empieza por el principio");
        assert!(!hasta(&mut rt, 9.0, |s| !en_marcha(s)), "se corta");
    }

    /// Cada fiesta con lo suyo, una vez, y donde se celebra.
    #[test]
    fn las_demas_fiestas_salen_donde_son_y_una_vez() {
        for (pais, hoy, hora, dice) in [
            ("GB", (2027, 12, 25), 9, Some("¡Feliz Navidad!")),
            ("ES", (2027, 12, 24), 20, Some("¡Feliz Nochebuena!")),
            ("ES", (2027, 12, 24), 12, None),
            ("SA", (2027, 12, 25), 9, None),
            ("CN", (2027, 2, 6), 9, Some("¡Feliz Año Nuevo Lunar!")),
            ("ES", (2027, 2, 6), 9, None),
            (
                "ES",
                (2027, 6, 23),
                21,
                Some("¡Noche de San Juan! ¿Saltamos olas?"),
            ),
            ("US", (2027, 6, 23), 21, None),
        ] {
            let mut rt = vispera(pais);
            (rt.state.celebra.hoy, rt.state.celebra.hora) = (Some(hoy), Some(hora));
            let sale = hasta(&mut rt, 2.5, en_marcha);
            assert_eq!(sale, dice.is_some(), "{pais} {hoy:?}");
            let Some(dice) = dice else {
                continue;
            };
            assert!(hasta(&mut rt, 12.0, |s| {
                let ella = s.celebra.ella.as_ref();
                ella.and_then(|e| e.dice()) == Some(dice)
            }));
            assert!(hasta(&mut rt, 12.0, |s| !en_marcha(s)), "{pais}: no acaba");
            // Se despide y se mete en el mar: la portada queda como estaba.
            assert!(hasta(&mut rt, 12.0, |s| s.celebra.ella.is_none()), "{pais}");
            assert!(!hasta(&mut rt, 2.5, en_marcha), "{pais}: se repite");
        }
    }

    /// Con «Reducir movimiento», ninguna; y en cuanto se escribe, se va todo, ella también.
    #[test]
    fn las_demas_no_salen_en_calma_y_se_van_al_escribir() {
        let navidad = |quieto| {
            let mut rt = portada(quieto);
            rt.state.celebra.hoy = Some((2027, 12, 25));
            rt.state.celebra.hora = Some(9);
            rt.state.celebra.pais = Some("GB".to_owned());
            rt
        };
        assert!(!hasta(&mut navidad(true), 3.0, en_marcha));
        let mut rt = navidad(false);
        assert!(hasta(&mut rt, 3.0, en_marcha));
        assert!(!hasta(&mut rt, 2.0, |s| !en_marcha(s)));
        rt.update(|s, _| s.celebra.teclear());
        assert!(hasta(&mut rt, 0.4, |s| !en_marcha(s)), "tarda en apartarse");
        assert!(hasta(&mut rt, 1.5, |s| s.celebra.ella.is_none()));
    }

    #[test]
    fn el_cumpleanos_se_celebra_si_se_ha_dicho() {
        for (cumple, sale) in [("03-14", true), ("03-15", false), ("", false)] {
            let mut rt = vispera("JP");
            rt.state.celebra.hoy = Some((2027, 3, 14));
            cumple.clone_into(&mut rt.state.preferencias.cumple);
            assert_eq!(hasta(&mut rt, 2.5, en_marcha), sale, "{cumple}");
        }
        // El 29 de febrero, los años que no lo hay, el 28.
        let mut s = State::default();
        "02-29".clone_into(&mut s.preferencias.cumple);
        let es = |s: &State, anio, dia| es_su_cumple(s, calendario::dias(anio, 2, dia));
        assert!(es(&s, 2027, 28) && !es(&s, 2028, 28) && es(&s, 2028, 29));
        assert_eq!((cumple("02-31"), cumple("2-3")), (None, Some((2, 3))));
    }

    #[test]
    fn cada_pais_celebra_lo_suyo_y_se_puede_elegir_otro() {
        for (pais, salen, se_ofrecen) in [
            ("AR", true, false),
            ("VE", false, true),
            ("IT", false, false),
            ("JP", false, false),
        ] {
            let mut rt = vispera(pais);
            assert_eq!(hasta(&mut rt, 2.5, en_marcha), salen, "{pais}");
            assert_eq!(se_ofrece_hoy(&rt.state), se_ofrecen, "{pais}");
            if se_ofrecen {
                rt.update(|s, _| s.celebra.repetir());
                assert!(hasta(&mut rt, 2.0, en_marcha), "{pais}, si se piden");
            }
        }
        // Vive fuera y los celebra.
        let mut rt = vispera("JP");
        rt.state.preferencias.fiestas_de = "ES".to_owned();
        assert!(hasta(&mut rt, 2.5, en_marcha));
    }
}
