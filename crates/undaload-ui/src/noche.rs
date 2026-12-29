//! «Esta noche»: con un gesto, algo queda bajando para poder verlo a una hora. De todas las copias se elige la
//! mejor que llega a tiempo con lo que de verdad baja esta conexión, y si ninguna llega se dice al pedirla.
//! Cuando se puede ver, se avisa una vez. Nunca se abre nada solo.
//!
//! La cuenta sale de lo medido aquí: lo más que se ha sostenido cada día y a cuánto han ido las descargas de cada
//! clase. Sin nada medido no se promete ninguna hora.

use std::collections::{BTreeMap, HashMap};

use rune::Tx;
use serde::{Deserialize, Serialize};
use undaload_engines::{EngineKind, EstadoDescarga, Transferencia};

use crate::avisos_del_mac::{self, AvisoDelMac, Destino};
use crate::descarga::{self, Acceso, Situacion, Turno};
use crate::eleccion::{self, Criterio};
use crate::errores::{Aviso, Lleva, Sujeto};
use crate::formato;
use crate::reglas;
use crate::runtime::{self, Orden};
use crate::seguidos;
use crate::seguimiento;
use crate::state::{Dialogo, Resultado, State, Tono};

/// La hora de fábrica, y las que se ofrecen.
pub const HORA: u8 = 21;
pub const HORAS: [u8; 5] = [19, 20, 21, 22, 23];

const MINUTO: i64 = 60;
const HORA_ENTERA: i64 = 60 * MINUTO;
const DIA: i64 = 24 * HORA_ENTERA;
/// Pedida cuando ya es la hora, llega a tiempo lo que esté en este rato.
const CUANTO_ANTES: i64 = HORA_ENTERA;
/// Más allá no se echan cuentas.
const HASTA: i64 = 3 * DIA;
/// Lo que se perdona al decir que no llega.
const CORTESIA: i64 = 15 * MINUTO;
/// Lo que se espera antes de fiarse de lo que dice su motor.
const ASENTARSE: i64 = 3 * MINUTO;
/// Pasado este rato, una cita ya no es de esta noche.
const CADUCA: i64 = 12 * HORA_ENTERA;
/// Días de los que se recuerda a cuánto bajó la conexión, y descargas de cada clase.
const DIAS: usize = 14;
const POR_CLASE: usize = 8;
/// Muestras seguidas que hacen una velocidad sostenida: la lista llega más o menos una vez por segundo.
const SOSTENIDA: usize = 30;

/// Lo que se recuerda de las noches.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Noche {
    /// A qué hora se quiere tener listo.
    pub hora: u8,
    pub citas: Vec<Cita>,
    pub medidas: Medidas,
}

impl Default for Noche {
    fn default() -> Self {
        Self {
            hora: HORA,
            citas: Vec::new(),
            medidas: Medidas::default(),
        }
    }
}

/// Algo que se quiere ver una noche.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cita {
    /// Con qué se pidió.
    pub clave: String,
    /// Su descarga, desde que el motor la acepta.
    #[serde(default)]
    pub id: Option<String>,
    pub titulo: String,
    /// Para cuándo, en segundos Unix.
    pub para: i64,
    pub pedida: i64,
    /// Ya se ha dicho que se puede ver.
    #[serde(default)]
    pub avisada: bool,
    /// Ya se ha dicho que no llega.
    #[serde(default)]
    pub tarde: bool,
    /// Es para adultos: no se dice su nombre en ningún aviso.
    #[serde(default)]
    pub adulta: bool,
}

/// A cuánto baja esta conexión, medido aquí.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Medidas {
    /// Lo más que se ha sostenido cada día, en bytes por segundo.
    pub dias: Vec<(i64, u64)>,
    /// La media de las últimas descargas de cada clase.
    pub clases: BTreeMap<String, Vec<u64>>,
}

/// Lo que se está midiendo, sin guardar todavía.
#[derive(Clone, Debug, Default)]
pub struct Medidor {
    /// Desde cuándo baja cada una y cuánto llevaba.
    desde: HashMap<String, (i64, u64)>,
    /// La clase de cada una, si se supo al pedirla.
    clases: HashMap<String, &'static str>,
}

/// De qué depende lo deprisa que baja algo: de quién lo da.
fn clase_de(r: &Resultado) -> &'static str {
    if r.hit.video.is_some() {
        return "video";
    }
    if r.hit.source == undaload_sources::SourceKind::Ed2k {
        return "ed2k";
    }
    let directa = r.hit.magnet.is_none() && r.hit.torrent_url.is_none() && r.hit.infohash.is_none();
    if directa {
        return "directa";
    }
    match r.hit.seeders {
        Some(50..) => "rapida",
        Some(5..) => "normal",
        _ => "lenta",
    }
}

/// La parte de la conexión que se da por buena para una clase de la que aún no se ha bajado nada. Por debajo de
/// lo habitual: es mejor llegar antes que prometer de más.
fn parte(clase: &str) -> u64 {
    match clase {
        "rapida" | "directa" | "video" => 50,
        "normal" => 25,
        _ => 5,
    }
}

fn mediana(valores: impl Iterator<Item = u64>) -> Option<u64> {
    let mut v: Vec<u64> = valores.collect();
    v.sort_unstable();
    v.get(v.len() / 2).copied()
}

impl Medidas {
    fn conexion(&self) -> Option<u64> {
        mediana(self.dias.iter().map(|(_, bps)| *bps))
    }

    /// A cuánto se espera que baje algo de `clase`. Nada si no se ha medido nada.
    fn de(&self, clase: &str) -> Option<u64> {
        let suya = self.clases.get(clase).map(|v| v.iter().copied());
        suya.and_then(mediana)
            .or_else(|| Some(self.conexion()? * parte(clase) / 100))
            .filter(|v| *v > 0)
    }
}

/// Con qué se echa la cuenta de cuándo llega algo.
#[derive(Clone, Copy, Debug)]
struct Ritmo {
    /// Lo que bajaría sola.
    suya: u64,
    /// Lo que da la conexión entera.
    conexion: u64,
    /// Cuántas más están bajando, y lo que les falta.
    otras: u64,
    de_las_otras: u64,
}

/// Lo que tarda el análisis, largo: hasta entonces no se puede ver.
fn analisis(bytes: u64) -> i64 {
    /// De un vídeo mayor solo se mira la cabecera.
    const ENTERO: u64 = 2_000_000_000;
    const POR_SEGUNDO: u64 = 25_000_000;
    MINUTO + i64::try_from(bytes.min(ENTERO) / POR_SEGUNDO).unwrap_or(0)
}

/// Cuándo se podría ver algo de `bytes` pedido en `ahora`, minuto a minuto: lo que baja a la vez se reparte la
/// conexión, y a cada hora vale el límite que haya. Nada si pasa de [`HASTA`].
fn llegada(r: Ritmo, bytes: u64, ahora: i64, limite: impl Fn(i64) -> Option<u64>) -> Option<i64> {
    let (mut falta, mut otras) = (bytes as f64, r.de_las_otras as f64);
    let mut t = ahora;
    while falta > 0.0 {
        if t - ahora > HASTA {
            return None;
        }
        let tope = limite(t).unwrap_or(u64::MAX).min(r.conexion) as f64;
        let comparten = if otras > 0.0 { r.otras as f64 } else { 0.0 };
        let mia = (tope / (comparten + 1.0)).min(r.suya as f64);
        falta -= mia * MINUTO as f64;
        otras -= (tope - mia).max(0.0) * MINUTO as f64;
        t += MINUTO;
    }
    // Un poco más de lo que sale: una descarga nunca va igual de principio a fin.
    Some(t + (t - ahora) / 10 + analisis(bytes))
}

/// El límite de bajada que habrá en ese momento, en bytes por segundo.
fn limite_en(s: &State, t: i64) -> Option<u64> {
    let p = &s.preferencias;
    let puesto = (p.bajada_kib > 0).then(|| u64::from(p.bajada_kib) * 1024);
    let tranquilo = s.tope_tranquilo.map(|t| u64::from(t.get()));
    let tranquilo = tranquilo.filter(|_| s.tranquilo && !s.por_horario);
    let de_horario = p.franja_lenta().filter(|h| {
        let (hora, minuto) = hora_y_minuto(t);
        // A mediodía es el mismo día aquí que en Greenwich. El primer día de la cuenta fue jueves.
        let mediodia = en_punto(t, 12);
        let dia = (mediodia.div_euclid(24 * HORA_ENTERA) + 3).rem_euclid(7);
        h.activo_en(dia as u8, (hora * 60 + minuto) as u16)
    });
    let de_horario = de_horario
        .and_then(|h| h.bajada)
        .map(|b| u64::from(b.get()));
    [puesto, tranquilo, de_horario].into_iter().flatten().min()
}

fn hora_y_minuto(unix: i64) -> (i64, i64) {
    let (_, hora) = formato::dia_y_hora(unix);
    let (h, m) = hora.split_once(':').unwrap_or(("0", "0"));
    (h.parse().unwrap_or(0), m.parse().unwrap_or(0))
}

/// Las `hora` en punto de hoy. En un cambio de hora puede bailar una: la noche en que pasa es de madrugada.
fn en_punto(ahora: i64, hora: u8) -> i64 {
    let (h, m) = hora_y_minuto(ahora);
    let inicio = ahora - h * HORA_ENTERA - m * MINUTO - ahora.rem_euclid(MINUTO);
    inicio + i64::from(hora) * HORA_ENTERA
}

/// Para cuándo es «esta noche»: a la hora elegida o, si ya ha pasado, cuanto antes. De madrugada sigue siendo la
/// de antes.
fn para_cuando(ahora: i64, hora: u8) -> i64 {
    const AMANECE: i64 = 6;
    let en_punto = en_punto(ahora, hora);
    if hora_y_minuto(ahora).0 < AMANECE || ahora + 5 * MINUTO > en_punto {
        return ahora + CUANTO_ANTES;
    }
    en_punto
}

/// «19:40», o «mañana a las 3:10». De cinco en cinco minutos: más fino sería mentir.
pub fn sobre_las(t: i64, ahora: i64) -> String {
    const REDONDEO: i64 = 5 * MINUTO;
    let t = (t + REDONDEO - 1).div_euclid(REDONDEO) * REDONDEO;
    let ((dia, hora), (hoy, _)) = (formato::dia_y_hora(t), formato::dia_y_hora(ahora));
    if dia == hoy {
        return tf!("las {hora}");
    }
    let manana = formato::dia_y_hora(ahora + DIA).0;
    if dia == manana {
        tf!("las {hora} de mañana")
    } else {
        tf!("las {hora} del {}", formato::dia(t))
    }
}

/// Lo que se puede prometer de algo.
#[derive(Clone, Debug)]
pub enum Pronostico {
    /// Esta copia llega, y sobre cuándo. `pedida` dice que es la que se señaló.
    Llega {
        copia: Box<Resultado>,
        cuando: i64,
        pedida: bool,
    },
    /// Ninguna llega: la que antes, y cuándo. Nada si ni en días.
    Tarde {
        copia: Box<Resultado>,
        cuando: Option<i64>,
    },
    /// Aún no se ha medido la conexión, o no se sabe lo que ocupa.
    SinMedir(Box<Resultado>),
    /// No hay ninguna que se pueda bajar.
    Ninguna,
}

/// Si se señala una obra vale cualquiera de sus copias; si se señala una copia, se quiere esa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Senalada {
    Obra,
    Copia,
}

fn copias_de(s: &State, r: &Resultado) -> Vec<Resultado> {
    let clave = r.clave();
    let suya = s.grupos.iter().find(|g| {
        let suyas = g.copias.iter().filter_map(|i| s.resultados.get(*i));
        !g.son_fotos() && suyas.into_iter().any(|c| c.clave() == clave)
    });
    let mut copias: Vec<Resultado> = suya
        .into_iter()
        .flat_map(|g| g.copias.iter().filter_map(|i| s.resultados.get(*i)))
        // De lo que lleva un aviso, que se lea antes.
        .filter(|c| c.aviso.is_none() || c.clave() == clave)
        .cloned()
        .collect();
    if copias.is_empty() {
        copias.push(r.clone());
    }
    copias
}

/// ¿Se puede dejar para esta noche? Solo lo que se ve o se oye. De lo que nadie ha clasificado lo dice su
/// extensión.
pub fn se_ofrece(r: &Resultado) -> bool {
    use undaload_sources::Category;
    let se_ve = match r.hit.category {
        Category::Movies | Category::Tv | Category::Anime | Category::Music | Category::Adult => {
            true
        }
        _ => {
            r.hit.video.is_some()
                || crate::reproduccion::Clase::de(std::path::Path::new(&r.hit.title)).is_some()
        }
    };
    se_ve
        && r.descargable()
        && r.proyecto.is_none()
        && r.partida().is_none()
        && !r.es_rehecho()
        && r.juego.is_none()
}

fn ritmo(s: &State, r: &Resultado) -> Option<Ritmo> {
    let m = &s.preferencias.noche.medidas;
    let suya = m.de(clase_de(r))?;
    let bajan = s
        .transferencias
        .iter()
        .filter(|t| t.estado == EstadoDescarga::Descargando && t.velocidad.is_some_and(|v| v > 0));
    let falta = |t: &Transferencia| {
        let parte = 1.0 - (t.progreso / 100.0).clamp(0.0, 1.0);
        (t.tamano.unwrap_or(0) as f64 * parte) as u64
    };
    Some(Ritmo {
        suya,
        conexion: m.conexion().unwrap_or(suya).max(suya),
        otras: bajan.clone().count() as u64,
        de_las_otras: bajan.map(falta).sum(),
    })
}

/// Qué se puede prometer de `r` para `para`.
fn pronostico(s: &State, r: &Resultado, senalada: Senalada, ahora: i64, para: i64) -> Pronostico {
    let mut criterio: Criterio = seguidos::abrir(&s.entorno.seguidos).criterio.clone();
    criterio.libre = crate::sitio::libre(s, None);
    let serie = seguimiento::serie_de(r);
    // Lo más que se quiere de lo que baja solo no quita de verlo esta noche: solo cuenta el idioma.
    if let Some(serie) = serie {
        let suyo = reglas::criterio_de(&s.preferencias.reglas.todas, serie, &criterio);
        criterio.idioma = suyo.idioma;
    }
    let copias = copias_de(s, r);
    let cuando = |c: &Resultado| {
        let bytes = c.hit.size?;
        Some(llegada(ritmo(s, c)?, bytes, ahora, |t| limite_en(s, t)))
    };
    // La que se tomaría sin mirar la hora.
    let mejor = match senalada {
        Senalada::Copia => Some(r),
        Senalada::Obra => eleccion::elegir(&copias, &criterio),
    };
    let Some(mejor) = mejor else {
        return Pronostico::Ninguna;
    };
    let Some(suya) = cuando(mejor) else {
        return Pronostico::SinMedir(Box::new(mejor.clone()));
    };
    if let Some(cuando) = suya.filter(|t| *t <= para) {
        return Pronostico::Llega {
            copia: Box::new(mejor.clone()),
            cuando,
            pedida: true,
        };
    }
    let a_tiempo: Vec<Resultado> = copias
        .iter()
        .filter(|c| cuando(c).flatten().is_some_and(|t| t <= para))
        .cloned()
        .collect();
    if let Some(otra) = eleccion::elegir(&a_tiempo, &criterio)
        && let Some(Some(cuando)) = cuando(otra)
    {
        return Pronostico::Llega {
            copia: Box::new(otra.clone()),
            cuando,
            pedida: false,
        };
    }
    // Ninguna: la que antes de las que se pueden bajar.
    let primera = copias
        .iter()
        .filter(|c| eleccion::sirve(c, &criterio))
        .filter_map(|c| Some((cuando(c)??, c)))
        .min_by_key(|(t, _)| *t);
    match primera {
        Some((t, c)) => Pronostico::Tarde {
            copia: Box::new(c.clone()),
            cuando: Some(t),
        },
        None => Pronostico::Tarde {
            copia: Box::new(mejor.clone()),
            cuando: None,
        },
    }
}

/// Lo que se le dice a quien va a pulsar el botón. Nada si no hay nada que prometer.
pub fn promesa(s: &State, r: &Resultado) -> Option<String> {
    let ahora = crate::consultor::ahora();
    let para = para_cuando(ahora, s.preferencias.noche.hora);
    match pronostico(s, r, Senalada::Copia, ahora, para) {
        Pronostico::Llega {
            cuando,
            pedida: true,
            ..
        } => Some(tf!("Lista sobre {}", sobre_las(cuando, ahora))),
        Pronostico::Llega { .. } => Some(tf!(
            "Esta no llega a {}; hay otra que sí",
            sobre_las(para, ahora)
        )),
        Pronostico::Tarde {
            cuando: Some(t), ..
        } => Some(tf!("No antes de {}", sobre_las(t, ahora))),
        Pronostico::Tarde { cuando: None, .. } | Pronostico::SinMedir(_) | Pronostico::Ninguna => {
            None
        }
    }
}

/// Lo que se pregunta cuando lo pedido no llega.
#[derive(Clone, Debug)]
pub struct Duda {
    /// La que se señaló o, de una obra, la mejor.
    pub pedida: Resultado,
    /// La que se propone: la que llega o, si no hay, la que antes.
    pub propuesta: Resultado,
    pub cuando: Option<i64>,
    /// Cuándo estaría la que se señaló, si se sabe.
    pub cuando_la_pedida: Option<i64>,
    /// La propuesta llega a tiempo.
    pub llega: bool,
    pub para: i64,
}

/// Deja algo para esta noche.
pub fn pedir(s: &mut State, r: &Resultado, senalada: Senalada) {
    let ahora = crate::consultor::ahora();
    let para = para_cuando(ahora, s.preferencias.noche.hora);
    // Si ya se tiene, o ya baja, no se baja otra: se le da prisa.
    let tenida = match senalada {
        Senalada::Obra => copias_de(s, r).iter().find_map(|c| s.descarga_de(c)),
        Senalada::Copia => s.descarga_de(r),
    };
    if let Some(f) = tenida {
        apuntar_descarga(s, &f.id);
        return;
    }
    match pronostico(s, r, senalada, ahora, para) {
        Pronostico::Llega {
            copia,
            cuando,
            pedida: true,
        } => {
            let dicho = tf!("Lista sobre {}", sobre_las(cuando, ahora));
            bajar(s, &copia, para, dicho);
        }
        Pronostico::Llega {
            copia,
            cuando,
            pedida: false,
        } => match senalada {
            // Se quería ver, no una copia en concreto: se baja la que llega y se dice cuál.
            Senalada::Obra => {
                let como = crate::obra::como_viene(&copia);
                let como = como.first().map_or_else(String::new, |c| format!(" ({c})"));
                let dicho = tf!(
                    "Lista sobre {}: es la mejor que llega{como}",
                    sobre_las(cuando, ahora)
                );
                bajar(s, &copia, para, dicho);
            }
            Senalada::Copia => preguntar(s, r, *copia, Some(cuando), true, para),
        },
        Pronostico::Tarde { copia, cuando } => preguntar(s, r, *copia, cuando, false, para),
        Pronostico::SinMedir(copia) => bajar(
            s,
            &copia,
            para,
            t!("Aún no se sabe a cuánto baja tu conexión: si no llega, te lo digo").to_owned(),
        ),
        Pronostico::Ninguna => s.avisar(
            Tono::Mal(Sujeto::llamado(crate::obra::de_resultado(r))),
            t!("De esto no hay ahora ninguna copia que se pueda descargar"),
        ),
    }
}

fn preguntar(
    s: &mut State,
    pedida: &Resultado,
    propuesta: Resultado,
    cuando: Option<i64>,
    llega: bool,
    para: i64,
) {
    let ahora = crate::consultor::ahora();
    let cuando_la_pedida = pedida
        .hit
        .size
        .zip(ritmo(s, pedida))
        .and_then(|(bytes, r)| llegada(r, bytes, ahora, |t| limite_en(s, t)));
    s.abrir(Dialogo::Noche(Box::new(Duda {
        cuando_la_pedida,
        pedida: pedida.clone(),
        propuesta,
        cuando,
        llega,
        para,
    })));
}

/// Se acepta la propuesta o, con `la_pedida`, se quiere la otra aunque tarde.
pub fn responder(s: &mut State, la_pedida: bool) {
    let Some(Dialogo::Noche(duda)) = s.dialogo.take() else {
        return;
    };
    let copia = if la_pedida {
        duda.pedida
    } else {
        duda.propuesta
    };
    let dicho = match duda.cuando.filter(|_| !la_pedida) {
        Some(t) => tf!("Lista sobre {}", sobre_las(t, crate::consultor::ahora())),
        None => t!("Te aviso en cuanto se pueda ver").to_owned(),
    };
    bajar(s, &copia, duda.para, dicho);
}

fn bajar(s: &mut State, r: &Resultado, para: i64, dicho: String) {
    let clave = r.clave();
    let adulta = r.hit.category == undaload_sources::Category::Adult;
    let cita = Cita {
        titulo: crate::obra::de_resultado(r),
        id: None,
        para,
        pedida: crate::consultor::ahora(),
        avisada: false,
        tarde: false,
        adulta: adulta || s.es_de_busqueda_de_adultos(&clave) || s.sale_entre_los_de_adultos(r),
        clave,
    };
    s.noche.clases.insert(cita.clave.clone(), clase_de(r));
    poner(s, cita);
    runtime::descargar(s, r);
    // Si no cabe o falta algo, hay un cuadro delante que lo explica.
    if s.dialogo.is_none() {
        s.avisar(Tono::Bien, dicho);
    }
}

fn poner(s: &mut State, cita: Cita) {
    runtime::preferir(s, |p| {
        p.noche.citas.retain(|c| c.clave != cita.clave);
        p.noche.citas.push(cita);
    });
}

/// Deja para esta noche algo que ya está en Descargas: pasa la primera y se avisa cuando se pueda ver.
pub fn apuntar_descarga(s: &mut State, id: &str) {
    let Some(f) = s.fila_por_id(id) else { return };
    let lista = f.terminada() && descarga::acceso(s, &f) == Acceso::Libre;
    let ahora = crate::consultor::ahora();
    let cita = Cita {
        clave: id.to_owned(),
        id: Some(id.to_owned()),
        titulo: f.titulo(),
        para: para_cuando(ahora, s.preferencias.noche.hora),
        pedida: ahora,
        avisada: lista,
        tarde: false,
        adulta: crate::continuar::es_adulta(
            s,
            id,
            std::path::Path::new(f.ruta.as_deref().unwrap_or(&f.nombre)),
        ),
    };
    poner(s, cita);
    if lista {
        s.avisar(Tono::Bien, t!("Ya la tienes: se puede ver"));
        return;
    }
    match descarga::situacion(s, &f) {
        // Con hora de llegada no puede esperar a la hora de bajar.
        Situacion::EnCola(Turno::OtraHora) => runtime::ordenar(s, Orden::Seguir, id),
        Situacion::EnCola(_) => runtime::ordenar(s, Orden::Primera, id),
        Situacion::EnPausa => runtime::ordenar(s, Orden::Seguir, id),
        _ => {}
    }
    s.avisar(Tono::Bien, t!("Apuntada para esta noche"));
}

/// ¿Está apuntada?
pub fn es_de_esta_noche(s: &State, id: &str) -> bool {
    let citas = s.preferencias.noche.citas.iter();
    citas.into_iter().any(|c| c.id.as_deref() == Some(id))
}

/// La quita de la lista. Su descarga sigue.
pub fn quitar(s: &mut State, clave: &str) {
    runtime::preferir(s, |p| p.noche.citas.retain(|c| c.clave != clave));
}

/// Cambia la hora, también de lo que ya está apuntado para luego.
pub fn cambiar_hora(s: &mut State, hora: u8) {
    let ahora = crate::consultor::ahora();
    let para = para_cuando(ahora, hora);
    runtime::preferir(s, |p| {
        p.noche.hora = hora;
        for c in p.noche.citas.iter_mut().filter(|c| c.para > ahora) {
            (c.para, c.tarde) = (para, false);
        }
    });
}

/// Cómo va una cita.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Marcha {
    /// Se puede ver.
    Lista,
    /// Está entera, y el análisis no la da por buena del todo.
    ConCuidado,
    /// Está entera y se está mirando.
    Comprobando,
    Llega(i64),
    Tarde(i64),
    /// Aún no se sabe cuándo.
    Esperando,
    /// No va a llegar así: por qué.
    Parada(String),
}

pub fn marcha(s: &State, c: &Cita, ahora: i64) -> Marcha {
    let Some(f) = c.id.as_deref().and_then(|id| s.fila_por_id(id)) else {
        let alta = s.altas.get(&c.clave).and_then(|a| a.fallo.clone());
        return alta.map_or(Marcha::Esperando, Marcha::Parada);
    };
    if f.terminada() {
        return match descarga::acceso(s, &f) {
            Acceso::Libre => Marcha::Lista,
            Acceso::ConCuidado => Marcha::ConCuidado,
            Acceso::No if crate::reproduccion::con_malware(s, &f.id) => {
                Marcha::Parada(t!("Tenía malware y se ha apartado").to_owned())
            }
            Acceso::No => Marcha::Comprobando,
        };
    }
    match descarga::situacion(s, &f) {
        Situacion::Parada(motivo) => Marcha::Parada(motivo),
        Situacion::EnPausa => Marcha::Parada(t!("Está en pausa").to_owned()),
        Situacion::Ed2kApagado => Marcha::Parada(t!("eD2k está apagado").to_owned()),
        Situacion::Bajando => match f.restante.and_then(|r| i64::try_from(r).ok()) {
            Some(resto) if resto < HASTA => {
                let t = ahora + resto + analisis(f.tamano.unwrap_or(0));
                if t > c.para + CORTESIA {
                    Marcha::Tarde(t)
                } else {
                    Marcha::Llega(t)
                }
            }
            _ => Marcha::Esperando,
        },
        _ => Marcha::Esperando,
    }
}

/// Lo que se dice de ella.
pub fn frase(m: &Marcha, c: &Cita, ahora: i64) -> String {
    match m {
        Marcha::Lista => t!("Lista para ver").to_owned(),
        Marcha::ConCuidado => t!("Ha llegado, pero no se ha podido comprobar entera").to_owned(),
        Marcha::Comprobando => t!("Ha llegado: buscando malware").to_owned(),
        Marcha::Llega(t) => tf!("Llega sobre {}", sobre_las(*t, ahora)),
        Marcha::Tarde(t) => tf!(
            "No llega a {}: sobre {}",
            sobre_las(c.para, ahora),
            sobre_las(*t, ahora)
        ),
        Marcha::Esperando => t!("Buscando a quien la comparta").to_owned(),
        Marcha::Parada(motivo) => motivo.clone(),
    }
}

/// Las que se enseñan. Lo de adultos lo ha dejado aquí la persona, y tiene que poder quitarlo.
pub fn a_la_vista(s: &State) -> Vec<Cita> {
    let citas = s.preferencias.noche.citas.iter();
    citas
        .filter(|c| crate::candado::se_ensena(s, || c.adulta))
        .cloned()
        .collect()
}

/// El motor ha aceptado lo que se pidió con `clave`.
pub(crate) fn al_entrar(s: &mut State, clave: &str, id: &str) {
    if let Some(clase) = s.noche.clases.remove(clave) {
        s.noche.clases.insert(id.to_owned(), clase);
    }
    let suya = |c: &&mut Cita| c.clave == clave;
    if s.preferencias.noche.citas.iter().any(|c| c.clave == clave) {
        runtime::preferir(s, |p| {
            if let Some(c) = p.noche.citas.iter_mut().find(suya) {
                c.id = Some(id.to_owned());
            }
        });
        let suya = s.entorno.motores().store().obtener(id).ok().flatten();
        if suya.is_some_and(|d| d.estado == EstadoDescarga::EnCola) {
            let orden = if s.fuera_de_hora {
                Orden::Seguir
            } else {
                Orden::Primera
            };
            runtime::seguir_en_silencio(s, orden, id);
        }
    }
}

/// ¿Se ha pedido con esa clave para esta noche? Entonces ya se ha dicho cuándo estará, que es lo que importa.
pub(crate) fn es_de_una_cita(s: &State, clave: &str) -> bool {
    s.preferencias.noche.citas.iter().any(|c| c.clave == clave)
}

/// Apunta de qué clase es algo que se pide por el camino de siempre: también enseña a cuánto se baja.
pub(crate) fn al_pedir(s: &mut State, r: &Resultado) {
    s.noche.clases.insert(r.clave(), clase_de(r));
}

/// Llega la lista de los motores: se mide, se retira lo que ya no es de esta noche y se dice si algo no llega.
pub(crate) fn al_listar(s: &mut State) {
    let ahora = crate::consultor::ahora();
    medir(s, ahora);
    // Al abrir la app la primera lista puede llegar vacía: no es que se hayan quitado.
    let sin_lista = s.registro.is_empty() && s.transferencias.is_empty();
    if s.preferencias.noche.citas.is_empty() || sin_lista {
        return;
    }
    let sigue = |c: &Cita| {
        if ahora > c.para + CADUCA {
            return false;
        }
        match &c.id {
            Some(id) => {
                let vista = c.avisada && s.por_donde_iba.keys().any(|(d, _)| d == id);
                !vista && (s.fila_por_id(id).is_some() || ahora - c.pedida < MINUTO)
            }
            None => {
                let en_un_cuadro = s.cuadros().any(|d| matches!(d, Dialogo::NoCabe { .. }));
                s.altas.contains_key(&c.clave) || en_un_cuadro || ahora - c.pedida < MINUTO
            }
        }
    };
    let quedan: Vec<Cita> = s
        .preferencias
        .noche
        .citas
        .iter()
        .filter(|c| sigue(c))
        .cloned()
        .collect();
    if quedan.len() != s.preferencias.noche.citas.len() {
        runtime::preferir(s, |p| p.noche.citas = quedan);
    }
    let tardan: Vec<(Cita, i64)> = s
        .preferencias
        .noche
        .citas
        .iter()
        .filter(|c| !c.tarde && !c.avisada && ahora - c.pedida > ASENTARSE)
        .filter_map(|c| match marcha(s, c, ahora) {
            Marcha::Tarde(t) => Some((c.clone(), t)),
            _ => None,
        })
        .collect();
    for (c, t) in tardan {
        runtime::preferir(s, |p| {
            for suya in p.noche.citas.iter_mut().filter(|s| s.clave == c.clave) {
                suya.tarde = true;
            }
        });
        let dicho = frase(&Marcha::Tarde(t), &c, ahora);
        let destino = c.id.clone().map_or(Destino::Descargas, Destino::Descarga);
        let aviso = AvisoDelMac::nuevo(&c.clave, &dicho, &fuera(s, &c), destino);
        crate::sistema::avisar(s.permiso_avisos, &aviso);
        s.avisar(
            Tono::Mal(Sujeto::descarga_o(
                s,
                c.id.as_deref().unwrap_or_default(),
                nombre(&c),
            )),
            dicho,
        );
    }
}

/// Cómo se nombra en un aviso, que puede ver cualquiera que pase.
fn nombre(c: &Cita) -> &str {
    if c.adulta {
        t!("Lo que pediste para esta noche")
    } else {
        &c.titulo
    }
}

/// Lo mismo en un aviso del Mac, donde tampoco se nombra lo pedido en privado.
fn fuera(s: &State, c: &Cita) -> String {
    if crate::fuera::se_calla(s, || c.adulta) {
        nombre(c).to_owned()
    } else {
        avisos_del_mac::discreto(s, c.id.as_deref().unwrap_or(&c.clave), &c.titulo)
    }
}

/// El análisis ha terminado: si es de esta noche y se puede ver, se dice, una vez.
pub(crate) fn al_analizar(s: &mut State, id: &str) {
    let citas = s.preferencias.noche.citas.iter();
    let Some(c) = citas
        .into_iter()
        .find(|c| c.id.as_deref() == Some(id) && !c.avisada)
        .cloned()
    else {
        return;
    };
    let m = marcha(s, &c, crate::consultor::ahora());
    let (titulo, tono) = match m {
        Marcha::Lista => (t!("Ya se puede ver"), Tono::Bien),
        Marcha::ConCuidado => (
            t!("Ha llegado, pero no se ha podido comprobar entera"),
            Tono::Mal(Sujeto::descarga(id)),
        ),
        _ => return,
    };
    runtime::preferir(s, |p| {
        for suya in p.noche.citas.iter_mut().filter(|s| s.clave == c.clave) {
            suya.avisada = true;
        }
    });
    let mut aviso = avisos_del_mac::de_descarga(s, id, titulo, nombre(&c));
    if c.adulta {
        fuera(s, &c).clone_into(&mut aviso.cuerpo);
        aviso.imagen = None;
    }
    crate::sistema::avisar(s.permiso_avisos, &aviso);
    s.poner_aviso(Aviso {
        texto: titulo.to_owned(),
        detalle: if tono.malo() {
            String::new()
        } else {
            nombre(&c).to_owned()
        },
        hasta: None,
        lleva: (!tono.malo()).then_some(Lleva::VerLaDeEstaNoche),
        tono,
    });
}

/// Abre la última que se ha dicho que está lista.
pub fn ver_la_lista(s: &mut State, tx: &mut Tx) {
    let citas = s.preferencias.noche.citas.iter().rev();
    let lista = citas.into_iter().find(|c| c.avisada);
    if let Some(id) = lista.and_then(|c| c.id.clone()) {
        crate::entregar::hacer(s, &id, descarga::Que::Ver, tx);
    }
}

/// Aprende de lo que baja: lo más que se sostiene cada día, y la media de cada descarga que acaba.
fn medir(s: &mut State, ahora: i64) {
    let mut acabadas = Vec::new();
    for t in &s.transferencias {
        let bajado = t
            .tamano
            .map(|total| (total as f64 * (t.progreso / 100.0).clamp(0.0, 1.0)) as u64);
        let Some(bajado) = bajado.filter(|_| !t.comprobando) else {
            continue;
        };
        if t.estado == EstadoDescarga::Descargando && !t.terminada() {
            s.noche
                .desde
                .entry(t.infohash.clone())
                .or_insert((ahora, bajado));
        } else if let Some((desde, tenia)) = s.noche.desde.remove(&t.infohash)
            && t.terminada()
        {
            /// Con menos no se sabe a cuánto iba.
            const RATO: i64 = 20;
            const BASTANTE: u64 = 20_000_000;
            let (tardo, entro) = (ahora - desde, bajado.saturating_sub(tenia));
            if tardo >= RATO && entro >= BASTANTE {
                let clase = s.noche.clases.get(&t.infohash).copied();
                let clase = clase.unwrap_or(match t.motor {
                    EngineKind::Directa => "directa",
                    EngineKind::Video => "video",
                    EngineKind::Amule => "ed2k",
                    // De un torrent pegado no se sabe cuánta gente había.
                    EngineKind::Rqbit => "normal",
                });
                acabadas.push((clase, entro / tardo.unsigned_abs()));
            }
        }
    }
    let ultimas = s.velocidades.iter().rev().take(SOSTENIDA);
    let sostenida = if s.velocidades.len() >= SOSTENIDA {
        (ultimas.map(|v| f64::from(*v)).sum::<f64>() / SOSTENIDA as f64) as u64
    } else {
        0
    };
    let hoy = ahora.div_euclid(DIA);
    let m = &s.preferencias.noche.medidas;
    let de_hoy = m
        .dias
        .iter()
        .find(|(d, _)| *d == hoy)
        .map_or(0, |(_, v)| *v);
    // Con un límite puesto lo que se ve es el límite. Y un poco más no merece escribir en el disco.
    let limitada = limite_en(s, ahora).is_some();
    let mejora = !limitada && sostenida > 0 && sostenida > de_hoy + de_hoy / 10;
    if acabadas.is_empty() && !mejora {
        return;
    }
    runtime::preferir(s, |p| {
        let m = &mut p.noche.medidas;
        if mejora {
            m.dias.retain(|(d, _)| *d != hoy);
            m.dias.push((hoy, sostenida));
            let sobran = m.dias.len().saturating_sub(DIAS);
            m.dias.drain(..sobran);
        }
        for (clase, bps) in acabadas {
            let suyas = m.clases.entry(clase.to_owned()).or_default();
            suyas.push(bps);
            let sobran = suyas.len().saturating_sub(POR_CLASE);
            suyas.drain(..sobran);
        }
    });
}

#[cfg(test)]
mod tests;
