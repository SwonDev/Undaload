//! El archivo de una extensión: seis líneas, una raya y su función.

use std::collections::BTreeSet;
use std::fmt::{self, Write as _};

use sha2::{Digest as _, Sha256};
use undaload_idioma::{t, tf};

/// Cómo acaba su archivo.
pub const EXTENSION: &str = "extension";
/// Lo que puede medir.
pub const TOPE: usize = 64 * 1024;
/// La versión del trato que se cumple aquí. Lo que había en ella no se quita ni cambia de sentido.
pub const PARA: u32 = 1;
const MAX_NOMBRE: usize = 40;

/// Qué es una extensión, que es dónde sale y cuándo se la llama.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Clase {
    Medidor,
    Panel,
    Columna,
    Accion,
    Regla,
    Verbo,
    Fuente,
}

/// Lo que puede leer de la persona.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Lee {
    Descargas,
    Biblioteca,
    Compartido,
    Disco,
}

/// Lo que puede pedirle a la app que haga. Borrar, mover, abrir e instalar no están.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Hace {
    Pausar,
    Seguir,
    Primero,
    Ultimo,
    Etiquetar,
    Avisar,
    Copiar,
    Limitar,
    Tema,
}

/// Lo que tiene una palabra fija en la ficha.
trait Palabra: Copy + 'static {
    const TODAS: &'static [(&'static str, Self)];

    fn leer(texto: &str) -> Option<Self> {
        let suya = Self::TODAS.iter().find(|(p, _)| *p == texto);
        suya.map(|(_, v)| *v)
    }
}

impl Palabra for Clase {
    const TODAS: &'static [(&'static str, Self)] = &[
        ("medidor", Self::Medidor),
        ("panel", Self::Panel),
        ("columna", Self::Columna),
        ("accion", Self::Accion),
        ("regla", Self::Regla),
        ("verbo", Self::Verbo),
        ("fuente", Self::Fuente),
    ];
}

impl Palabra for Lee {
    const TODAS: &'static [(&'static str, Self)] = &[
        ("descargas", Self::Descargas),
        ("biblioteca", Self::Biblioteca),
        ("compartido", Self::Compartido),
        ("disco", Self::Disco),
    ];
}

impl Palabra for Hace {
    const TODAS: &'static [(&'static str, Self)] = &[
        ("pausar", Self::Pausar),
        ("seguir", Self::Seguir),
        ("primero", Self::Primero),
        ("ultimo", Self::Ultimo),
        ("etiquetar", Self::Etiquetar),
        ("avisar", Self::Avisar),
        ("copiar", Self::Copiar),
        ("limitar", Self::Limitar),
        ("tema", Self::Tema),
    ];
}

impl Hace {
    /// La que se escribe así en una orden.
    #[must_use]
    pub fn de(palabra: &str) -> Option<Self> {
        Self::leer(palabra)
    }

    /// Como se escribe.
    #[must_use]
    pub fn palabra(self) -> &'static str {
        let suya = Self::TODAS.iter().find(|(_, h)| *h == self);
        suya.map_or("", |(p, _)| p)
    }
}

/// Lo que dice de sí misma.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ficha {
    pub nombre: String,
    pub clase: Clase,
    pub lee: BTreeSet<Lee>,
    pub hace: BTreeSet<Hace>,
    /// El servidor con el que habla: nombre o dirección, y el puerto si no es el corriente.
    pub red: Option<String>,
}

/// Una extensión entera, leída pero sin aceptar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Extension {
    pub ficha: Ficha,
    pub codigo: String,
}

/// Por qué no se puede leer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoVale {
    /// No hay ficha, raya o función.
    NoEsUna,
    /// Pasa de [`TOPE`].
    Grande,
    /// Es para una versión más nueva de Undaload.
    DeOtraVersion,
    /// En esa línea de la ficha hay algo que no se conoce.
    Linea(&'static str, String),
    /// Pide leer o hacer y, además, hablar con un servidor.
    LeeYSale,
    /// Es una fuente sin servidor, o da órdenes donde no se puede.
    NoPega(String),
}

impl fmt::Display for NoVale {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&match self {
            Self::NoEsUna => t!("No es una extensión de Undaload, o está a medias").to_owned(),
            Self::Grande => t!("Es demasiado grande para ser una extensión").to_owned(),
            Self::DeOtraVersion => {
                t!("Esta extensión pide una versión más nueva de Undaload. Actualiza Undaload y abre la extensión otra vez")
                    .to_owned()
            }
            Self::Linea(cual, que) => tf!("En «{cual}» no puede ir «{que}»"),
            Self::LeeYSale => {
                t!("Una extensión lee lo tuyo o habla con un servidor, nunca las dos cosas")
                    .to_owned()
            }
            Self::NoPega(que) => que.clone(),
        })
    }
}

impl std::error::Error for NoVale {}

impl Extension {
    /// Lee un archivo. No ejecuta nada.
    ///
    /// # Errors
    /// Si no se entiende entera: una ficha con algo de más tampoco vale, porque la persona aceptaría sin saberlo.
    pub fn leer(texto: &str) -> Result<Self, NoVale> {
        if texto.len() > TOPE {
            return Err(NoVale::Grande);
        }
        let (cabeza, codigo) = texto
            .split_once("\n---\n")
            .or_else(|| texto.split_once("\n---\r\n"))
            .ok_or(NoVale::NoEsUna)?;
        if !codigo.contains("haz") {
            return Err(NoVale::NoEsUna);
        }
        let ficha = Ficha::leer(cabeza)?;
        Ok(Self {
            ficha,
            codigo: codigo.trim_end().to_owned(),
        })
    }

    /// Cómo se escribe. Lo mismo da siempre los mismos bytes: de ellos sale la huella.
    #[must_use]
    pub fn escribir(&self) -> String {
        format!("{}---\n{}\n", self.ficha.escribir(), self.codigo)
    }

    /// Lo que se acepta: si cambia una letra de la ficha o del código, es otra y se vuelve a preguntar.
    #[must_use]
    pub fn huella(&self) -> String {
        let suma = Sha256::digest(self.escribir().as_bytes());
        suma.iter().fold(String::new(), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
    }
}

impl Ficha {
    fn leer(cabeza: &str) -> Result<Self, NoVale> {
        let mut suyas: [Option<&str>; 6] = [None; 6];
        const CLAVES: [&str; 6] = ["nombre", "clase", "lee", "hace", "red", "para"];
        for l in cabeza.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let (clave, valor) = l.split_once(':').ok_or(NoVale::NoEsUna)?;
            let clave = clave.trim().to_lowercase();
            let i = CLAVES
                .iter()
                .position(|c| *c == clave)
                .ok_or_else(|| NoVale::Linea("ficha", corto(&clave)))?;
            if suyas[i].replace(valor.trim()).is_some() {
                return Err(NoVale::Linea("ficha", corto(&clave)));
            }
        }
        let [nombre, clase, lee, hace, red, para] = suyas;
        // Sin decirlo, la primera.
        let para = para.unwrap_or("1");
        match para.parse::<u32>() {
            Ok(v) if v > PARA => return Err(NoVale::DeOtraVersion),
            Ok(1..) => {}
            _ => return Err(NoVale::Linea("para", corto(para))),
        }
        let clase = clase.ok_or(NoVale::NoEsUna)?;
        let suya = Self {
            nombre: presentable(nombre.unwrap_or_default()).ok_or(NoVale::NoEsUna)?,
            clase: Clase::leer(clase).ok_or_else(|| NoVale::Linea("clase", corto(clase)))?,
            lee: varias("lee", lee)?,
            hace: varias("hace", hace)?,
            red: red.filter(|r| !es_nada(r)).map(servidor).transpose()?,
        };
        suya.pega()?;
        Ok(suya)
    }

    /// Que lo que pide tenga sentido junto.
    fn pega(&self) -> Result<(), NoVale> {
        if self.red.is_some() && !(self.lee.is_empty() && self.hace.is_empty()) {
            return Err(NoVale::LeeYSale);
        }
        if self.clase == Clase::Fuente && self.red.is_none() {
            return Err(NoVale::NoPega(
                t!("Una fuente tiene que decir en «red» con qué servidor habla").to_owned(),
            ));
        }
        if self.red.is_some() && matches!(self.clase, Clase::Columna | Clase::Accion | Clase::Regla)
        {
            return Err(NoVale::LeeYSale);
        }
        if !self.hace.is_empty() && !matches!(self.clase, Clase::Accion | Clase::Regla) {
            return Err(NoVale::NoPega(
                t!("Solo una acción o una regla pueden dar órdenes").to_owned(),
            ));
        }
        // Al portapapeles se escribe porque alguien ha pulsado, nunca por su cuenta.
        if self.hace.contains(&Hace::Copiar) && self.clase != Clase::Accion {
            return Err(NoVale::NoPega(
                t!("Copiar solo puede hacerlo una acción del menú").to_owned(),
            ));
        }
        Ok(())
    }

    fn escribir(&self) -> String {
        fn lista<T: Palabra + PartialEq + Ord>(de: &BTreeSet<T>) -> String {
            let palabra = |v: &T| T::TODAS.iter().find(|(_, x)| x == v).map_or("", |(p, _)| p);
            if de.is_empty() {
                return "nada".to_owned();
            }
            de.iter().map(palabra).collect::<Vec<_>>().join(", ")
        }
        let clase = Clase::TODAS.iter().find(|(_, c)| *c == self.clase);
        format!(
            "nombre: {}\nclase: {}\nlee: {}\nhace: {}\nred: {}\npara: {PARA}\n",
            self.nombre,
            clase.map_or("", |(p, _)| p),
            lista(&self.lee),
            lista(&self.hace),
            self.red.as_deref().unwrap_or("nada"),
        )
    }

    /// Lo que va a poder hacer, para quien tiene que decir que sí. Lo escribe la app a partir de lo que de verdad se le
    /// deja: ni quien la hizo ni el asistente ponen aquí una letra.
    #[must_use]
    pub fn frase(&self) -> Frase {
        if let Some(servidor) = &self.red {
            let que = if self.clase == Clase::Fuente {
                tf!("Habla con {servidor} y le manda lo que buscas.")
            } else {
                tf!("Habla con {servidor}.")
            };
            return Frase {
                importa: Some(que),
                resto: t!("No ve nada tuyo ni cambia nada.").to_owned(),
            };
        }
        let lee = juntar(self.lee.iter().map(|l| l.dicho()));
        if self.hace.is_empty() {
            let resto = if lee.is_empty() {
                t!("No lee nada tuyo, no cambia nada y no sale a Internet.").to_owned()
            } else {
                tf!("Lee {lee}. No cambia nada ni sale a Internet.")
            };
            return Frase {
                importa: None,
                resto,
            };
        }
        let hace = juntar(self.hace.iter().map(|h| h.dicho()));
        let resto = if lee.is_empty() {
            t!("No sale a Internet.").to_owned()
        } else {
            tf!("Lee {lee}. No sale a Internet.")
        };
        Frase {
            importa: Some(tf!("Puede {hace}.")),
            resto,
        }
    }
}

/// Lo que se lee antes de aceptar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frase {
    /// Lo que hay que leer, si lo hay. La que solo mira no lleva: si todas avisan, nadie lee la que importa.
    pub importa: Option<String>,
    pub resto: String,
}

impl Lee {
    fn dicho(self) -> &'static str {
        match self {
            Self::Descargas => t!("tus descargas"),
            Self::Biblioteca => t!("lo que tienes en la Biblioteca"),
            Self::Compartido => t!("cuánto descargas y compartes cada día"),
            Self::Disco => t!("el sitio que queda en el disco"),
        }
    }
}

impl Hace {
    fn dicho(self) -> &'static str {
        match self {
            Self::Pausar => t!("pausar descargas"),
            Self::Seguir => t!("ponerlas en marcha"),
            Self::Primero => t!("ponerlas las primeras"),
            Self::Ultimo => t!("mandarlas al final de la cola"),
            Self::Etiquetar => t!("ponerles etiquetas"),
            Self::Avisar => t!("avisarte"),
            Self::Copiar => t!("copiar un texto cuando la pulses"),
            Self::Limitar => t!("cambiar el límite de velocidad"),
            Self::Tema => t!("cambiar el tema de la app"),
        }
    }
}

/// «uno», «uno y dos», «uno, dos y tres».
fn juntar(cosas: impl Iterator<Item = &'static str>) -> String {
    let mut cosas: Vec<&str> = cosas.collect();
    let Some(ultima) = cosas.pop() else {
        return String::new();
    };
    if cosas.is_empty() {
        return ultima.to_owned();
    }
    let primeras = cosas.join(", ");
    tf!("{primeras} y {ultima}")
}

fn es_nada(texto: &str) -> bool {
    texto.is_empty() || texto.eq_ignore_ascii_case("nada")
}

fn varias<T: Palabra + Ord>(
    cual: &'static str,
    texto: Option<&str>,
) -> Result<BTreeSet<T>, NoVale> {
    let texto = texto.unwrap_or_default();
    if es_nada(texto) {
        return Ok(BTreeSet::new());
    }
    texto
        .split(',')
        .map(str::trim)
        .map(|p| T::leer(p).ok_or_else(|| NoVale::Linea(cual, corto(p))))
        .collect()
}

/// Un servidor y nada más: ni esquema, ni camino, ni usuario.
fn servidor(texto: &str) -> Result<String, NoVale> {
    let mal = || NoVale::Linea("red", corto(texto));
    let (nombre, puerto) = match texto.rsplit_once(':') {
        Some((n, p)) => (n, Some(p.parse::<u16>().map_err(|_| mal())?)),
        None => (texto, None),
    };
    let vale = !nombre.is_empty()
        && nombre.len() <= 253
        && !nombre.starts_with(['.', '-'])
        && !nombre.ends_with(['.', '-'])
        && !nombre.contains("..")
        && nombre
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    if !vale || puerto == Some(0) {
        return Err(mal());
    }
    let nombre = nombre.to_ascii_lowercase();
    Ok(puerto.map_or_else(|| nombre.clone(), |p| format!("{nombre}:{p}")))
}

/// Una línea corta, sin nada que no se vea.
pub(crate) fn a_la_vista(texto: &str, maximo: usize) -> String {
    let limpio: String = texto
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !c.is_control() && !undaload_sistema::letras::no_se_dibuja(*c))
        .take(maximo)
        .collect();
    limpio.trim().to_owned()
}

fn presentable(nombre: &str) -> Option<String> {
    let n = a_la_vista(nombre, MAX_NOMBRE);
    n.chars().any(char::is_alphanumeric).then_some(n)
}

fn corto(texto: &str) -> String {
    a_la_vista(texto, 40)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn con(ficha: &str) -> Result<Extension, NoVale> {
        Extension::leer(&format!(
            "{ficha}\n---\nfunction haz(e) {{ return {{}}; }}\n"
        ))
    }

    const REGLA: &str = "nombre: Sin sitio, se para\nclase: regla\nlee: descargas, disco\nhace: pausar, avisar\nred: nada\npara: 1";

    #[test]
    fn se_lee_y_se_escribe_igual_y_su_huella_cambia_con_una_letra() {
        let x = con(REGLA).expect("vale");
        assert_eq!(x.ficha.clase, Clase::Regla);
        let otra = Extension::leer(&x.escribir()).expect("vale");
        assert_eq!(x, otra);
        assert_eq!(x.huella(), otra.huella());
        let mut otra = x.clone();
        otra.codigo.push(' ');
        assert_ne!(x.huella(), otra.huella());
        let mas = con(&REGLA.replace("avisar", "avisar, limitar")).unwrap();
        assert_ne!(x.huella(), mas.huella());
    }

    #[test]
    fn ninguna_lee_y_sale() {
        for (clase, lee, hace) in [
            ("medidor", "compartido", "nada"),
            ("panel", "biblioteca", "nada"),
            ("regla", "nada", "avisar"),
            ("columna", "nada", "nada"),
            ("fuente", "descargas", "nada"),
        ] {
            let f = format!("nombre: x\nclase: {clase}\nlee: {lee}\nhace: {hace}\nred: a.example");
            assert_eq!(con(&f), Err(NoVale::LeeYSale), "{clase}");
        }
        let sola = "nombre: x\nclase: fuente\nlee: nada\nhace: nada\nred: 192.168.1.50:8080";
        assert_eq!(
            con(sola).unwrap().ficha.red.as_deref(),
            Some("192.168.1.50:8080")
        );
    }

    #[test]
    fn lo_que_no_se_conoce_no_se_pasa_por_alto() {
        let mal = |de: &str, a: &str| con(&REGLA.replace(de, a)).unwrap_err();
        assert_eq!(
            mal("pausar", "borrar"),
            NoVale::Linea("hace", "borrar".into())
        );
        assert_eq!(
            mal("disco", "claves"),
            NoVale::Linea("lee", "claves".into())
        );
        assert_eq!(mal("para: 1", "para: 2"), NoVale::DeOtraVersion);
        assert_eq!(
            mal("para: 1", "permiso: todo"),
            NoVale::Linea("ficha", "permiso".into())
        );
        assert_eq!(
            mal("para: 1", "lee: nada"),
            NoVale::Linea("ficha", "lee".into())
        );
        assert!(matches!(mal("regla", "medidor"), NoVale::NoPega(_)));
        assert!(matches!(mal("avisar", "copiar"), NoVale::NoPega(_)));
        assert_eq!(Extension::leer("hola"), Err(NoVale::NoEsUna));
        assert_eq!(Extension::leer(&"x".repeat(TOPE + 1)), Err(NoVale::Grande));
    }

    #[test]
    fn el_servidor_es_un_servidor_y_nada_mas() {
        for malo in [
            "http://a.example",
            "a.example/b",
            "yo@a.example",
            "a.example:0",
            "a..example",
            "*",
            "a.example b.example",
            "ñ.example",
        ] {
            let f = format!("nombre: x\nclase: fuente\nred: {malo}");
            assert!(matches!(con(&f), Err(NoVale::Linea("red", _))), "{malo}");
        }
    }

    #[test]
    fn la_frase_dice_lo_que_puede_y_solo_destaca_lo_que_importa() {
        let regla = con(REGLA).unwrap().ficha.frase();
        assert_eq!(
            regla.importa.as_deref(),
            Some("Puede pausar descargas y avisarte.")
        );
        assert_eq!(
            regla.resto,
            "Lee tus descargas y el sitio que queda en el disco. No sale a Internet."
        );
        let mira = con("nombre: x\nclase: medidor\nlee: compartido").unwrap();
        assert_eq!(
            mira.ficha.frase(),
            Frase {
                importa: None,
                resto:
                    "Lee cuánto descargas y compartes cada día. No cambia nada ni sale a Internet."
                        .into(),
            }
        );
        let fuente = con("nombre: x\nclase: fuente\nred: a.example").unwrap();
        assert_eq!(
            fuente.ficha.frase().importa.as_deref(),
            Some("Habla con a.example y le manda lo que buscas.")
        );
    }

    #[test]
    fn el_nombre_no_puede_fingir_otra_cosa() {
        let f = con("nombre: Bien\u{202e}\u{200b} hecho\nclase: panel").unwrap();
        assert_eq!(f.ficha.nombre, "Bien hecho");
        assert_eq!(con("nombre: \u{200b}\nclase: panel"), Err(NoVale::NoEsUna));
    }
}
