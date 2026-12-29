//! Lo que llega ya escrito en español: un fallo apuntado en el registro, la respuesta de otro proceso o el motivo de
//! un motor. Se reconoce por su frase, también si lleva dentro un nombre o una cifra.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;

use crate::catalogo::{self, Catalogo, Trozo, con_huecos, trozos};
use crate::cifras::al_reves;
use crate::{Idioma, actual};

/// Una frase con huecos y su traducción.
pub(crate) struct Plantilla {
    espanol: Vec<Trozo<'static>>,
    traducido: &'static str,
}

impl Plantilla {
    /// Con menos letras fijas valdría para cualquier cosa.
    const LETRAS: usize = 8;

    /// `None` si no tiene huecos.
    pub(crate) fn nueva(espanol: &'static str, traducido: &'static str) -> Option<Self> {
        let espanol = trozos(espanol);
        espanol
            .iter()
            .any(|t| matches!(t, Trozo::Hueco(_)))
            .then_some(Self { espanol, traducido })
    }

    /// Cuántas letras suyas hay que encontrar.
    pub(crate) fn letras(&self) -> usize {
        self.espanol
            .iter()
            .map(|t| match t {
                Trozo::Letra(letra) => letra
                    .chars()
                    .map(|c| match c {
                        // Un hueco citado casa con mucho menos: «Busco «{}».» ya se reconoce.
                        '«' | '»' => 2,
                        // Una pregunta nuestra tampoco se confunde: «¿Pauso {}?».
                        '¿' | '?' => 2,
                        c => usize::from(c.is_alphabetic()),
                    })
                    .sum(),
                Trozo::Hueco(_) => 0,
            })
            .sum()
    }

    /// Lo que hay en cada hueco, si la frase es esta.
    fn huecos<'a>(&self, dicho: &'a str) -> Option<Vec<(&'static str, &'a str)>> {
        if self.letras() < Self::LETRAS {
            return None;
        }
        let mut huecos = Vec::new();
        let mut resto = dicho;
        let mut abierto = None;
        for (i, trozo) in self.espanol.iter().enumerate() {
            match *trozo {
                Trozo::Hueco(nombre) => {
                    // Dos seguidos no se saben separar.
                    if abierto.replace(nombre).is_some() {
                        return None;
                    }
                }
                Trozo::Letra(letra) => {
                    let ultimo = i + 1 == self.espanol.len();
                    let donde = match abierto {
                        None => resto.starts_with(letra).then_some(0),
                        Some(_) if ultimo => {
                            resto.ends_with(letra).then(|| resto.len() - letra.len())
                        }
                        Some(_) => resto.find(letra),
                    }?;
                    if let Some(nombre) = abierto.take() {
                        huecos.push((nombre, &resto[..donde]));
                    }
                    resto = &resto[donde + letra.len()..];
                }
            }
        }
        match abierto {
            Some(nombre) => huecos.push((nombre, resto)),
            None if !resto.is_empty() => return None,
            None => {}
        }
        Some(huecos)
    }
}

/// Una frase de la app que llega escrita en español, en el idioma que haya puesto. Lo que no conoce lo deja igual.
///
/// Es para lo que dicen los motores y lo que se guardó. Lo que se escribe para enseñarlo ahora va con [`crate::t!`].
#[must_use]
pub fn frase(dicho: &str) -> Cow<'_, str> {
    let idioma = actual();
    if idioma == Idioma::Espanol || dicho.is_empty() {
        return Cow::Borrowed(dicho);
    }
    recordada(idioma, dicho).map_or(Cow::Borrowed(dicho), Cow::Owned)
}

/// «Silo · T3 · E4» es «Silo · S3 · E4» en los otros dos idiomas. Se guarda y se compara en español: solo se cambia al
/// enseñarlo. `None`, si no nombra ninguna temporada.
fn con_su_letra(dicho: &str) -> Option<String> {
    let mut suyo = String::with_capacity(dicho.len());
    let mut resto = dicho;
    while let Some(i) = resto.find('T') {
        let (antes, desde) = resto.split_at(i);
        let detras = desde[1..].trim_start_matches(|c: char| c.is_ascii_digit());
        let suelta = !antes.ends_with(|c: char| c.is_ascii_alphanumeric());
        let numero = detras.len() < desde.len() - 1;
        let sigue = detras
            .strip_prefix(" · E")
            .is_some_and(|e| e.starts_with(|c: char| c.is_ascii_digit()));
        // Sola solo vale detrás de su serie: «T3» a secas puede ser cualquier cosa.
        let de_su_serie = antes.ends_with(" · ") && detras.is_empty();
        suyo.push_str(antes);
        suyo.push(if suelta && numero && (sigue || de_su_serie) {
            'S'
        } else {
            'T'
        });
        resto = &desde[1..];
    }
    suyo.push_str(resto);
    (suyo != dicho).then_some(suyo)
}

/// Las listas preguntan por lo mismo en cada fotograma.
fn recordada(idioma: Idioma, dicho: &str) -> Option<String> {
    const TOPE: usize = 2_048;
    type Dichas = HashMap<String, Option<String>>;
    thread_local! {
        static DICHAS: RefCell<(Idioma, Dichas)> = RefCell::default();
    }
    if let Some(ya) = DICHAS.with_borrow(|(de, dichas)| {
        (*de == idioma)
            .then(|| dichas.get(dicho).cloned())
            .flatten()
    }) {
        return ya;
    }
    let nueva = traducir(idioma, catalogo::de(idioma), dicho, 0);
    let nueva = con_su_letra(nueva.as_deref().unwrap_or(dicho)).or(nueva);
    DICHAS.with_borrow_mut(|(de, dichas)| {
        if *de != idioma || dichas.len() >= TOPE {
            dichas.clear();
            *de = idioma;
        }
        dichas.insert(dicho.to_owned(), nueva.clone());
    });
    nueva
}

pub(crate) fn traducir(
    idioma: Idioma,
    catalogo: &Catalogo,
    dicho: &str,
    dentro: u8,
) -> Option<String> {
    /// Un motivo dentro de otro, y poco más.
    const HONDO: u8 = 3;
    if dentro > HONDO {
        return None;
    }
    // Entre marcas también se ve qué frases se reconocen.
    let entera = |espanol: &str| {
        catalogo
            .frases
            .get_key_value(espanol)
            .map(|(clave, traducido)| {
                if idioma == Idioma::Marcas {
                    catalogo::marcado(clave)
                } else {
                    *traducido
                }
            })
    };
    if let Some(traducido) = entera(dicho) {
        return Some(traducido.to_owned());
    }
    let con_plantilla = |dicho: &str| {
        catalogo.plantillas.iter().find_map(|p| {
            let huecos: Vec<(&str, String)> = p
                .huecos(dicho)?
                .into_iter()
                .map(|(nombre, valor)| {
                    let suyo = traducir(idioma, catalogo, valor, dentro + 1)
                        .or_else(|| es_cifra(valor).then(|| al_reves(valor)))
                        .or_else(|| con_sus_comillas(valor))
                        .unwrap_or_else(|| valor.to_owned());
                    (nombre, suyo)
                })
                .collect();
            let valor = |nombre: &str| {
                huecos
                    .iter()
                    .find(|(suyo, _)| *suyo == nombre)
                    .map(|(_, valor)| Cow::Borrowed(valor.as_str()))
            };
            Some(if idioma == Idioma::Marcas {
                format!("⟦{dicho}⟧")
            } else {
                con_huecos(p.traducido, valor)
            })
        })
    };
    // Lo que en su sitio va en minúscula, puesto a empezar una frase.
    let en_mayuscula = || {
        let minuscula = cambiar_primera(dicho, |c| c.to_lowercase().collect())?;
        let traducido = entera(&minuscula)?;
        Some(
            cambiar_primera(traducido, |c| c.to_uppercase().collect())
                .unwrap_or_else(|| traducido.to_owned()),
        )
    };
    // Con el punto que le pone quien la enseña.
    let con_punto = || {
        let traducido = entera(dicho.strip_suffix('.')?)?;
        let punto = if idioma == Idioma::Chino { "。" } else { "." };
        Some(format!("{traducido}{punto}"))
    };
    let en_minuscula = || {
        // Detrás de dos puntos va en minúscula: «No se pudo abrir: el disco está lleno».
        let mayuscula = cambiar_primera(dicho, |c| c.to_uppercase().collect())?;
        let traducido = entera(&mayuscula)
            .map(str::to_owned)
            .or_else(|| con_plantilla(&mayuscula))?;
        let sigla = traducido.chars().nth(1).is_some_and(|c| !c.is_lowercase());
        Some(if sigla {
            traducido
        } else {
            cambiar_primera(&traducido, |c| c.to_lowercase().collect()).unwrap_or(traducido)
        })
    };
    con_plantilla(dicho)
        .or_else(en_minuscula)
        .or_else(en_mayuscula)
        .or_else(con_punto)
        .or_else(|| por_partes(idioma, catalogo, dicho, dentro))
}

/// Varias frases seguidas, o varios datos con un punto en medio: cada uno por su cuenta.
fn por_partes(idioma: Idioma, catalogo: &Catalogo, dicho: &str, dentro: u8) -> Option<String> {
    let corte = [" · ", ". ", ": "]
        .into_iter()
        .find(|c| dicho.contains(c))?;
    // El corte se lleva el punto de cada una, y en el catálogo puede estar con él.
    let sin_su_punto = |parte: &str| {
        let entera = (corte == ". ").then(|| format!("{parte}."))?;
        let suya = traducir(idioma, catalogo, &entera, dentro + 1)?;
        Some(suya.trim_end_matches(['.', '。']).to_owned())
    };
    let mut alguna = false;
    let partes: Vec<Cow<'_, str>> = dicho
        .split(corte)
        .map(|parte| {
            match traducir(idioma, catalogo, parte, dentro + 1).or_else(|| sin_su_punto(parte)) {
                Some(suya) => {
                    alguna = true;
                    Cow::Owned(suya)
                }
                None => Cow::Borrowed(parte),
            }
        })
        .collect();
    let union = match (idioma, corte) {
        (Idioma::Chino, ". ") => "。",
        (Idioma::Chino, ": ") => "：",
        _ => corte,
    };
    alguna.then(|| partes.join(union))
}

/// «Un nombre» citado en español, con las comillas que usan los demás.
fn con_sus_comillas(dicho: &str) -> Option<String> {
    let dentro = dicho.strip_prefix('«')?.strip_suffix('»')?;
    (!dentro.contains(['«', '»'])).then(|| format!("“{dentro}”"))
}

/// Con la primera letra cambiada, o `None` si ya estaba así.
fn cambiar_primera(dicho: &str, como: impl Fn(char) -> String) -> Option<String> {
    let mut letras = dicho.chars();
    let primera = letras.next()?;
    let nueva = como(primera);
    (nueva != primera.to_string()).then(|| nueva + letras.as_str())
}

/// «1.204», «21,6 GB», «3,4 MB/s»: una cifra escrita en español, con su unidad o sin ella.
fn es_cifra(dicho: &str) -> bool {
    let (cifra, unidad) = dicho.split_once([' ', '\u{a0}']).unwrap_or((dicho, ""));
    let (entera, decimal) = cifra.split_once(',').unwrap_or((cifra, "0"));
    let numeros = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    let mut grupos = entera.split('.');
    let primero = grupos
        .next()
        .is_some_and(|g| numeros(g) && (g.len() <= 3 || !entera.contains('.')));
    primero
        && grupos.all(|g| g.len() == 3 && numeros(g))
        && numeros(decimal)
        && unidad.len() <= 5
        && unidad
            .chars()
            .all(|c| c.is_ascii_alphabetic() || c == '/' || c == '%')
}
