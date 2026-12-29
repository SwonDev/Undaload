//! La música que no va grabada sino escrita: la de las consolas y los ordenadores antiguos, que es un programa para su
//! chip de sonido; los módulos, que llevan sus propios instrumentos, y el MIDI, que es una partitura.
//!
//! Aquí no se abre ni se guarda nada. Quien llama es el taller, un proceso encerrado, y lo que suena sale como un FLAC
//! con sus etiquetas. Todo lo que entra es hostil: se emula con topes de memoria y de tiempo, y un programa que no
//! acaba nunca se corta.

#![forbid(unsafe_code)]

#[cfg(test)]
use undaload_encierro as _;

mod adpcm;
mod arm;
mod atari;
mod ay;
mod bytes;
mod chips;
mod dbm;
mod ds;
mod flac;
mod fm;
mod gameboy;
mod gba;
mod hvl;
mod m68;
mod midi;
mod modulo;
mod ncsf;
mod nds;
mod nsf;
mod octamed;
mod pce;
mod portatil;
mod psf;
mod psx;
mod ptm;
mod scsp;
mod sid;
mod sndh;
mod spc;
mod spu;
mod ssf;
mod st;
mod vgm;
mod z80;

use std::fmt;
use std::io::{Seek, Write};

use serde::{Deserialize, Serialize};

use flac::Flac;

pub use midi::{Partitura, Suceso};
pub use psf::Vecinos;

/// Lo más grande que se mira: un módulo con todos sus instrumentos.
pub const MAX_ARCHIVO: u64 = 64 << 20;
/// Las que no dicen cuánto duran suenan esto, y luego se apagan.
const SIN_DURACION: f64 = 150.0;
const APAGARSE: f64 = 8.0;
/// Una pista que diga durar más se corta aquí.
pub const MAX_SEGUNDOS: f64 = 20.0 * 60.0;
/// Callada este rato, ha acabado.
const CALLADA: f64 = 4.0;
/// Si en este rato no ha sonado nada, no va a sonar.
const MUDA: f64 = 30.0;
const TANDA: usize = flac::BLOQUE;

/// Por qué no suena.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Falla {
    /// No es nada que se toque aquí.
    NoEs,
    /// Está dañado o incompleto.
    Danado,
    /// Pasa de los límites, o ya no hacía falta.
    Demasiado,
    /// No suena nada.
    Vacio,
    /// Es para un chip que no se sabe imitar.
    SinChip,
    /// Le hace falta otro archivo, que no está a su lado.
    FaltaVecino,
}

impl fmt::Display for Falla {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoEs => "no es música que se pueda tocar aquí",
            Self::Danado => "está dañado o incompleto",
            Self::Demasiado => "es demasiado largo",
            Self::Vacio => "no suena nada",
            Self::SinChip => "es para un chip de sonido que aquí no se imita",
            Self::FaltaVecino => "le falta el archivo de los sonidos, que va aparte",
        })
    }
}

impl std::error::Error for Falla {}

impl From<std::io::Error> for Falla {
    fn from(_: std::io::Error) -> Self {
        Self::Danado
    }
}

pub(crate) type Res<T> = Result<T, Falla>;

/// Una de las piezas que lleva un archivo.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Pista {
    /// Cómo se llama, si lo dice.
    pub titulo: String,
    /// Lo que dura sin contar cómo se apaga, si lo dice.
    pub segundos: Option<f64>,
    /// Lo que tarda en apagarse. Sin él, si dura lo que dice, acaba en seco.
    pub fundido: Option<f64>,
}

/// Lo que dice de sí un archivo de música.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Cartel {
    /// Para qué se hizo: «Música de NES».
    pub formato: String,
    /// El juego o el disco. En los de una sola pista, la pista es suya.
    pub album: String,
    pub autor: String,
    pub derechos: String,
    pub pistas: Vec<Pista>,
    /// Por cuál se empieza.
    pub primera: usize,
    /// La letra de un karaoke, con sus tiempos.
    pub letra: String,
    /// El archivo donde lleva los sonidos, si no van con él.
    pub aparte: String,
    /// Lo que no va a sonar.
    pub reparos: Vec<String>,
}

/// Qué clase de música es.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clase {
    Nsf,
    Spc,
    Gbs,
    Vgm,
    Sid,
    Ay,
    Kss,
    Sap,
    Hes,
    Ym,
    Psf,
    Modulo,
    Hively,
    Octamed,
    Sndh,
    /// La toca el taller, con los instrumentos del Mac.
    Midi,
}

/// Algo que va soltando sonido.
pub trait Maquina {
    /// Muestras por segundo.
    fn ritmo(&self) -> u32;
    /// Llena `sale` con lo siguiente.
    fn llenar(&mut self, sale: &mut [[i16; 2]]);
    /// Ya no queda nada por sonar.
    fn acabada(&self) -> bool {
        false
    }
}

/// Las extensiones de lo que se toca aquí.
pub const EXTENSIONES: [&str; 53] = [
    "nsf", "nsfe", "spc", "gbs", "vgm", "vgz", "sid", "psid", "ay", "kss", "sap", "hes", "ym",
    "psf", "minipsf", "psf1", "mod", "nst", "wow", "m15", "xm", "s3m", "it", "mptm", "stm", "mtm",
    "okt", "okta", "669", "umx", "med", "mmd0", "mmd1", "mmd2", "mmd3", "ahx", "hvl", "dbm", "ptm",
    "sndh", "ssf", "minissf", "gsf", "minigsf", "2sf", "mini2sf", "ncsf", "minincsf", "mid",
    "midi", "kar", "rmi", "smf",
];

fn extension(nombre: &str) -> String {
    nombre
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default()
}

/// Lo que es, por cómo empieza y, si eso no lo dice, por su nombre. `cabeza` ha de traer los primeros 4096 bytes, si
/// los hay.
#[must_use]
pub fn que_es(cabeza: &[u8], nombre: &str) -> Option<Clase> {
    let e = extension(nombre);
    let e = e.as_str();
    if cabeza.starts_with(b"NESM\x1a") || cabeza.starts_with(b"NSFE") {
        Some(Clase::Nsf)
    } else if cabeza.starts_with(b"SNES-SPC700 Sound File Data") {
        Some(Clase::Spc)
    } else if cabeza.starts_with(b"GBS\x01") {
        Some(Clase::Gbs)
    } else if cabeza.starts_with(b"Vgm ") || cabeza.starts_with(b"\x1f\x8b") && e == "vgz" {
        Some(Clase::Vgm)
    } else if cabeza.starts_with(b"PSID") || cabeza.starts_with(b"RSID") {
        Some(Clase::Sid)
    } else if cabeza.starts_with(b"ZXAYEMUL") {
        Some(Clase::Ay)
    } else if cabeza.starts_with(b"KSCC") || cabeza.starts_with(b"KSSX") {
        Some(Clase::Kss)
    } else if cabeza.starts_with(b"SAP\r\n") || cabeza.starts_with(b"SAP\n") {
        Some(Clase::Sap)
    } else if cabeza.starts_with(b"HESM") {
        Some(Clase::Hes)
    } else if psf::lo_es(cabeza) {
        Some(Clase::Psf)
    } else if st::lo_es(cabeza) && (e == "ym" || cabeza.starts_with(b"YM")) {
        Some(Clase::Ym)
    } else if cabeza.starts_with(b"MThd")
        || cabeza.starts_with(b"RIFF") && cabeza.get(8..12) == Some(b"RMID")
    {
        Some(Clase::Midi)
    } else if sndh::lo_es(cabeza, e) {
        Some(Clase::Sndh)
    } else if hvl::lo_es(cabeza) {
        Some(Clase::Hively)
    } else if octamed::lo_es(cabeza) {
        Some(Clase::Octamed)
    } else if modulo::lo_es(cabeza, e) {
        Some(Clase::Modulo)
    } else {
        None
    }
}

/// ¿Es de los que se tocan aquí, por su extensión?
#[must_use]
pub fn lo_parece(nombre: &str) -> bool {
    let e = extension(nombre);
    !e.is_empty() && EXTENSIONES.contains(&e.as_str())
}

/// Lo que dice de sí, sin tocarlo.
///
/// # Errors
/// Si no es música de la que se toca aquí o está dañada.
pub fn mirar(b: &[u8], nombre: &str) -> Result<Cartel, Falla> {
    let clase = que_es(&b[..b.len().min(4096)], nombre).ok_or(Falla::NoEs)?;
    let mut c = match clase {
        Clase::Nsf => nsf::cartel(b)?,
        Clase::Spc => spc::cartel(b)?,
        Clase::Gbs => gameboy::cartel(b)?,
        Clase::Vgm => vgm::cartel(b)?,
        Clase::Sid => sid::cartel(b)?,
        Clase::Ay => z80::cartel_ay(b)?,
        Clase::Kss => z80::cartel_kss(b)?,
        Clase::Sap => atari::cartel(b)?,
        Clase::Hes => pce::cartel(b)?,
        Clase::Ym => st::cartel(b)?,
        Clase::Psf => psf::cartel(b)?,
        Clase::Modulo => modulo::cartel(b)?,
        Clase::Hively => hvl::cartel(b)?,
        Clase::Octamed => octamed::cartel(b)?,
        Clase::Sndh => sndh::cartel(b)?,
        Clase::Midi => Partitura::leer(b)?.cartel(),
    };
    if c.pistas.is_empty() {
        return Err(Falla::Vacio);
    }
    c.primera = c.primera.min(c.pistas.len() - 1);
    Ok(c)
}

/// Toca la pista `cual` y la escribe en `donde` como un FLAC con sus etiquetas. Dice cuántos segundos dura. `vecinos` son
/// los archivos de los sonidos, con su nombre, en los que los llevan aparte.
///
/// # Errors
/// Si no es de los que se tocan aquí, no suena nada, no se puede escribir o `seguir` dice que ya no hace falta.
pub fn tocar<D: Write + Seek>(
    b: &[u8],
    nombre: &str,
    vecinos: Vecinos<'_>,
    cual: usize,
    donde: D,
    seguir: &dyn Fn() -> bool,
) -> Result<f64, Falla> {
    let cartel = mirar(b, nombre)?;
    if cual >= cartel.pistas.len() {
        return Err(Falla::NoEs);
    }
    let clase = que_es(&b[..b.len().min(4096)], nombre).ok_or(Falla::NoEs)?;
    let mut maquina: Box<dyn Maquina + '_> = match clase {
        Clase::Nsf => nsf::maquina(b, cual)?,
        Clase::Spc => spc::maquina(b)?,
        Clase::Gbs => gameboy::maquina(b, cual)?,
        Clase::Vgm => vgm::maquina(b)?,
        Clase::Sid => sid::maquina(b, cual)?,
        Clase::Ay => z80::maquina_ay(b, cual)?,
        Clase::Kss => z80::maquina_kss(b, cual)?,
        Clase::Sap => atari::maquina(b, cual)?,
        Clase::Hes => pce::maquina(b, cual)?,
        Clase::Ym => st::maquina(b)?,
        Clase::Psf => psf::maquina(b, vecinos)?,
        Clase::Sndh => sndh::maquina(b, cual)?,
        Clase::Modulo => {
            let suyas = etiquetas(&cartel, cual);
            return modulo::con_maquina(b, |m| entera(m, &suyas, donde, seguir));
        }
        // Estas dicen ellas cuándo acaban.
        Clase::Hively => {
            let suyas = etiquetas(&cartel, cual);
            return entera(&mut *hvl::maquina(b, cual)?, &suyas, donde, seguir);
        }
        Clase::Octamed => {
            let suyas = etiquetas(&cartel, cual);
            return entera(&mut *octamed::maquina(b, cual)?, &suyas, donde, seguir);
        }
        Clase::Midi => return Err(Falla::NoEs),
    };
    grabar(&mut *maquina, &cartel, cual, donde, seguir)
}

/// Las etiquetas de una pista, para que el reproductor diga qué suena.
fn etiquetas(c: &Cartel, cual: usize) -> Vec<(&'static str, String)> {
    let mut e = Vec::new();
    let mut poner = |clave, valor: &str| {
        if !valor.is_empty() {
            e.push((clave, valor.to_owned()));
        }
    };
    let titulo = c.pistas.get(cual).map_or("", |p| &p.titulo);
    let varias = c.pistas.len() > 1;
    if titulo.is_empty() && varias {
        poner("TITLE", &format!("Pista {}", cual + 1));
    } else {
        poner("TITLE", titulo);
    }
    poner("ALBUM", &c.album);
    poner("ARTIST", &c.autor);
    poner("COPYRIGHT", &c.derechos);
    poner("GENRE", &c.formato);
    poner("LYRICS", &c.letra);
    if varias {
        poner("TRACKNUMBER", &(cual + 1).to_string());
        poner("TRACKTOTAL", &c.pistas.len().to_string());
    }
    e
}

/// Lo que suena en una tanda se mueve poco o nada: silencio, aunque no esté en el cero.
fn callado(tanda: &[[i16; 2]]) -> bool {
    (0..2).all(|lado| {
        let (min, max) = tanda.iter().fold((i16::MAX, i16::MIN), |(a, b), t| {
            (a.min(t[lado]), b.max(t[lado]))
        });
        i32::from(max) - i32::from(min) <= 12
    })
}

/// Toca de principio a fin lo que dice él mismo cuándo acaba.
fn entera<D: Write + Seek>(
    maquina: &mut dyn Maquina,
    etiquetas: &[(&'static str, String)],
    donde: D,
    seguir: &dyn Fn() -> bool,
) -> Result<f64, Falla> {
    let ritmo = maquina.ritmo();
    let mut sale = Flac::nuevo(donde, ritmo, etiquetas)?;
    let tope = (MAX_SEGUNDOS * f64::from(ritmo)) as usize;
    let mut tanda = vec![[0_i16; 2]; TANDA];
    let (mut van, mut suena) = (0, false);
    while van < tope && !maquina.acabada() {
        if !seguir() {
            return Err(Falla::Demasiado);
        }
        maquina.llenar(&mut tanda);
        suena |= tanda.iter().flatten().any(|v| v.unsigned_abs() > 32);
        sale.poner(&tanda)?;
        van += TANDA;
    }
    if !suena {
        return Err(Falla::Vacio);
    }
    Ok(sale.acabar()? as f64 / f64::from(ritmo))
}

/// Deja sonar la máquina hasta que acaba y lo escribe en `donde`, con lo que dice el cartel de esa pista. Dice cuántos
/// segundos dura.
///
/// # Errors
/// Si no suena nada, no se puede escribir o `seguir` dice que ya no hace falta.
pub fn grabar<D: Write + Seek>(
    maquina: &mut dyn Maquina,
    cartel: &Cartel,
    cual: usize,
    donde: D,
    seguir: &dyn Fn() -> bool,
) -> Result<f64, Falla> {
    let pista = cartel.pistas.get(cual).ok_or(Falla::NoEs)?;
    let ritmo = maquina.ritmo();
    let en = |segundos: f64| (segundos * f64::from(ritmo)) as u64;
    let dicha = pista.segundos.filter(|s| *s > 0.0);
    let entera = en(dicha.unwrap_or(SIN_DURACION).min(MAX_SEGUNDOS));
    let fundido = en(match (pista.fundido, dicha) {
        (Some(f), _) => f.clamp(0.0, 60.0),
        (None, Some(_)) => 0.0,
        (None, None) => APAGARSE,
    });
    let fin = entera + fundido;
    let mut sale = Flac::nuevo(donde, ritmo, &etiquetas(cartel, cual))?;
    let mut tanda = vec![[0_i16; 2]; TANDA];
    // El silencio se guarda hasta saber si es una pausa o el final.
    let mut callados = 0_u64;
    let (mut van, mut suena) = (0_u64, false);
    while van < fin && !maquina.acabada() {
        if !seguir() {
            return Err(Falla::Demasiado);
        }
        let caben = TANDA.min((fin - van) as usize);
        let tanda = &mut tanda[..caben];
        maquina.llenar(tanda);
        if van + caben as u64 > entera {
            for (i, t) in tanda.iter_mut().enumerate() {
                let queda = fin - van - i as u64;
                if queda < fundido {
                    // Al cuadrado: el oído lo oye bajar por igual.
                    let g = queda as f64 / fundido as f64;
                    *t = t.map(|v| (f64::from(v) * g * g) as i16);
                }
            }
        }
        van += caben as u64;
        if callado(tanda) {
            callados += caben as u64;
            if !suena && callados > en(MUDA) {
                return Err(Falla::Vacio);
            }
            if suena && callados > en(CALLADA) && dicha.is_none() {
                break;
            }
            continue;
        }
        // Lo que tarda en arrancar no se guarda; las pausas de dentro, sí.
        if suena {
            sale.callar(callados)?;
        }
        (suena, callados) = (true, 0);
        sale.poner(tanda)?;
    }
    if !suena {
        return Err(Falla::Vacio);
    }
    Ok(sale.acabar()? as f64 / f64::from(ritmo))
}
