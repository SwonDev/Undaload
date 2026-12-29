//! Una invitación: lo que hay que tener para entrar en una carpeta. Es un enlace corto que cabe en un QR.

use std::fmt;
use std::str::FromStr;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest as _, Sha256};

/// Por dónde empieza el enlace.
pub const ESQUEMA: &str = "undaload:carpeta/";

const VERSION: u8 = 1;
const LARGO: usize = 1 + 32 + 32 + 4;

/// Bytes que no se enseñan ni al depurar.
#[derive(Clone, PartialEq, Eq)]
pub struct Secreto(pub [u8; 32]);

impl Secreto {
    /// Uno nuevo.
    #[must_use]
    pub fn al_azar() -> Self {
        use rand::Rng as _;
        let mut b = [0; 32];
        rand::rng().fill_bytes(&mut b);
        Self(b)
    }

    /// Otro que sale de este y no deja volver atrás.
    fn derivar(&self, para: &str) -> [u8; 32] {
        let mut h = Sha256::new();
        h.update(b"undaload carpeta privada v1\0");
        h.update(para.as_bytes());
        h.update([0]);
        h.update(self.0);
        h.finalize().into()
    }
}

impl fmt::Debug for Secreto {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secreto(…)")
    }
}

/// Lo que lleva el enlace.
#[derive(Clone, PartialEq, Eq)]
pub struct Invitacion {
    /// La clave pública del servicio cebolla: su dirección.
    pub servicio: [u8; 32],
    semilla: Secreto,
}

impl fmt::Debug for Invitacion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Invitacion(…)")
    }
}

impl Invitacion {
    #[must_use]
    pub fn nueva(servicio: [u8; 32], semilla: Secreto) -> Self {
        Self { servicio, semilla }
    }

    /// Con qué se descifra dónde está el servicio: la autorización de cliente de Tor.
    #[must_use]
    pub fn clave_de_tor(&self) -> Secreto {
        clave_de_tor(&self.semilla)
    }

    /// Lo que se enseña al entrar y en cada conexión.
    #[must_use]
    pub fn ficha(&self) -> Ficha {
        Ficha(self.semilla.derivar("ficha"))
    }

    /// El enlace. Quien lo tenga entra: no va al diario ni a ningún aviso.
    #[must_use]
    pub fn enlace(&self) -> String {
        let mut b = Vec::with_capacity(LARGO);
        b.push(VERSION);
        b.extend(self.servicio);
        b.extend(self.semilla.0);
        let suma = comprobacion(&b);
        b.extend(suma);
        format!("{ESQUEMA}{}", URL_SAFE_NO_PAD.encode(b))
    }

    /// Con qué se reconoce la misma invitación sin guardar el enlace.
    #[must_use]
    pub fn senal(&self) -> String {
        let b = self.semilla.derivar("señal");
        URL_SAFE_NO_PAD.encode(&b[..12])
    }
}

/// La de una semilla, para quien comparte.
#[must_use]
pub fn clave_de_tor(semilla: &Secreto) -> Secreto {
    Secreto(semilla.derivar("tor"))
}

fn comprobacion(b: &[u8]) -> [u8; 4] {
    let suma = Sha256::digest(b);
    [suma[0], suma[1], suma[2], suma[3]]
}

/// Por qué no vale un enlace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnlaceMalo {
    /// No es una invitación.
    NoLoEs,
    /// Le falta un trozo o se ha escrito mal.
    Incompleto,
    /// Es de una versión de Undaload más nueva.
    MasNuevo,
}

impl fmt::Display for EnlaceMalo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoLoEs => "no es una invitación de Undaload",
            Self::Incompleto => "a la invitación le falta un trozo: cópiala entera",
            Self::MasNuevo => "la invitación es de una versión más nueva de Undaload",
        })
    }
}

impl std::error::Error for EnlaceMalo {}

/// ¿Parece una invitación?, para saber a quién dársela.
#[must_use]
pub fn lo_parece(texto: &str) -> bool {
    quitar_esquema(texto.trim()).is_some()
}

fn quitar_esquema(texto: &str) -> Option<&str> {
    // Hay programas que escriben `undaload://` al hacerlo pulsable.
    [ESQUEMA, "undaload://carpeta/"].iter().find_map(|e| {
        let principio = texto.get(..e.len())?;
        principio.eq_ignore_ascii_case(e).then(|| &texto[e.len()..])
    })
}

impl FromStr for Invitacion {
    type Err = EnlaceMalo;

    fn from_str(texto: &str) -> Result<Self, EnlaceMalo> {
        let resto = quitar_esquema(texto.trim()).ok_or(EnlaceMalo::NoLoEs)?;
        if resto.len() > 256 {
            return Err(EnlaceMalo::Incompleto);
        }
        // Un correo puede haberlo partido en dos líneas.
        let junto: String = resto
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .trim_end_matches('/')
            .to_owned();
        let b = URL_SAFE_NO_PAD
            .decode(junto)
            .map_err(|_| EnlaceMalo::Incompleto)?;
        match b.first() {
            Some(&VERSION) => {}
            Some(v) if *v > VERSION => return Err(EnlaceMalo::MasNuevo),
            _ => return Err(EnlaceMalo::Incompleto),
        }
        if b.len() != LARGO || comprobacion(&b[..LARGO - 4]) != b[LARGO - 4..] {
            return Err(EnlaceMalo::Incompleto);
        }
        let trozo = |desde: usize| -> [u8; 32] {
            let mut t = [0; 32];
            t.copy_from_slice(&b[desde..desde + 32]);
            t
        };
        Ok(Self {
            servicio: trozo(1),
            semilla: Secreto(trozo(33)),
        })
    }
}

/// Lo que demuestra que se tiene la invitación.
#[derive(Clone, PartialEq, Eq)]
pub struct Ficha(pub(crate) [u8; 32]);

impl fmt::Debug for Ficha {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Ficha(…)")
    }
}

/// La suma de una [`Ficha`]: con esto se comprueba, y no sirve para entrar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Sello([u8; 32]);

impl From<&Ficha> for Sello {
    fn from(ficha: &Ficha) -> Self {
        Self(Sha256::digest(ficha.0).into())
    }
}

/// Quién la usa: un número al azar que hace quien recibe y que solo sirve para reconocerlo en la suya.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Quien(pub [u8; 16]);

impl Quien {
    /// Uno nuevo.
    #[must_use]
    pub fn al_azar() -> Self {
        use rand::Rng as _;
        let mut b = [0; 16];
        rand::rng().fill_bytes(&mut b);
        Self(b)
    }
}

/// Cuántas veces vale una invitación.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Usos {
    /// Las que se quiera, mientras no caduque.
    #[default]
    Muchos,
    /// Una: es del primero que empieza a bajar y se acaba cuando se lo ha llevado. Si ya es de alguien, dice de quién.
    Uno(Option<Quien>),
}

/// Una invitación, para quien comparte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invitado {
    pub id: i64,
    pub usos: Usos,
    /// Hasta cuándo vale, en segundos de Unix.
    pub caduca: Option<u64>,
    pub semilla: Secreto,
    /// Bytes que ya se llevó con ella antes de abrir la app esta vez.
    pub llevaba: u64,
}

impl Invitado {
    #[must_use]
    pub fn vigente(&self) -> bool {
        self.caduca.is_none_or(|c| ahora() < c)
    }

    pub(crate) fn sello(&self) -> Sello {
        Sello::from(&Ficha(self.semilla.derivar("ficha")))
    }
}

/// Segundos de Unix.
#[must_use]
pub fn ahora() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn una() -> Invitacion {
        Invitacion::nueva([7; 32], Secreto([9; 32]))
    }

    #[test]
    fn el_enlace_va_y_vuelve() {
        let enlace = una().enlace();
        assert!(enlace.len() < 120, "{}", enlace.len());
        assert_eq!(enlace.parse(), Ok(una()));
        let partido = format!("  {}\n {}/ ", &enlace[..60], &enlace[60..]);
        assert_eq!(partido.parse(), Ok(una()));
        let pulsable = enlace.replace("undaload:", "UNDALOAD://");
        assert_eq!(pulsable.parse(), Ok(una()));
        assert!(lo_parece(&pulsable) && !lo_parece("https://undaload.example"));
    }

    #[test]
    fn uno_cortado_o_cambiado_no_vale() {
        let enlace = una().enlace();
        for n in ESQUEMA.len()..enlace.len() {
            assert!(enlace[..n].parse::<Invitacion>().is_err(), "{n}");
        }
        let mut otro: Vec<char> = enlace.chars().collect();
        otro[40] = if otro[40] == 'A' { 'B' } else { 'A' };
        let otro: String = otro.into_iter().collect();
        assert_eq!(otro.parse::<Invitacion>(), Err(EnlaceMalo::Incompleto));
        assert_eq!("magnet:?x".parse::<Invitacion>(), Err(EnlaceMalo::NoLoEs));
        let mut nuevo = vec![9u8; LARGO];
        nuevo[0] = 2;
        let nuevo = format!("{ESQUEMA}{}", URL_SAFE_NO_PAD.encode(nuevo));
        assert_eq!(nuevo.parse::<Invitacion>(), Err(EnlaceMalo::MasNuevo));
    }

    #[test]
    fn nada_secreto_se_escribe_al_depurar() {
        let i = una();
        let invitado = Invitado {
            id: 1,
            usos: Usos::Muchos,
            caduca: None,
            semilla: Secreto([9; 32]),
            llevaba: 0,
        };
        let dicho = format!("{i:?} {:?} {:?} {invitado:?}", i.ficha(), i.clave_de_tor());
        assert!(!dicho.contains('9') && !dicho.contains('7'), "{dicho}");
        assert_ne!(i.ficha().0, i.clave_de_tor().0, "cada cosa con la suya");
        assert_eq!(invitado.sello(), Sello::from(&i.ficha()));
    }
}
