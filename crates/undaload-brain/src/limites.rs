//! «Sube un poco el límite», «ponle menos», «que no pase de 2 megas». Lo entiende la app: el modelo no sabía cuál había
//! puesto, y a subirlo contestaba con quitarlo. Se dice siempre de cuánto a cuánto, y si no hay ninguno, que no lo hay.

use serde::Serialize;

use crate::acciones::{Accion, EnDescarga, Situacion, palabras};
use crate::assistant::{Decision, strip_accents};
use crate::client::{Message, MessageRole};

/// Los límites puestos, en KiB/s.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Limites {
    /// Al bajar.
    #[serde(rename = "limite_bajada_kib", skip_serializing_if = "Option::is_none")]
    pub bajada: Option<u32>,
    /// Al compartir.
    #[serde(rename = "limite_subida_kib", skip_serializing_if = "Option::is_none")]
    pub subida: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lado {
    Bajada,
    Subida,
}

impl Lado {
    fn de(self, l: Limites) -> Option<u32> {
        match self {
            Self::Bajada => l.bajada,
            Self::Subida => l.subida,
        }
    }

    fn dicho(self) -> &'static str {
        match self {
            Self::Bajada => "descarga",
            Self::Subida => "subida",
        }
    }
}

/// Cuánto se quiere.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Cuanto {
    /// Ese, en KiB/s.
    Justo(u32),
    /// Tanto más o menos, en KiB/s.
    Tanto(i64),
    /// Por tanto, en una cifra redonda.
    Por(f64),
    /// Por tanto, sin redondear: se ha dicho cuánto.
    Parte(f64),
    /// Dice una cantidad que no se entiende, o la que ya hay. Se pregunta: poner otra sería inventársela.
    NoSeSabe,
    /// Solo se pregunta cuál hay.
    Cual,
}

/// De qué límite se venía hablando.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tema {
    /// De ninguno.
    Otro,
    /// Del de una descarga, o del de todas, y de qué lado.
    De(Option<usize>, Option<Lado>),
    /// Del de una que ya no está en la lista.
    YaNoEsta,
}

/// Lo más que admiten los motores, en KiB/s: por dentro van en bytes, en 32 bits.
pub(crate) const MAYOR: u32 = u32::MAX / 1024;

/// Lo que se contesta cuando se seguía hablando de una que ya no está.
const DE_CUAL: &str = "Esa descarga ya no está en la lista. Dime a cuál le cambio el límite, o si es el de todas, y de \
                       cuánto.";

/// «2 MB/s», «1,25 MB/s», «500 KB/s».
pub(crate) fn velocidad(kib: u32) -> String {
    if kib < 1024 {
        return format!("{kib} KB/s");
    }
    let megas = format!("{:.2}", f64::from(kib) / 1024.0);
    let megas = megas.trim_end_matches('0').trim_end_matches('.');
    format!("{} MB/s", megas.replace('.', ","))
}

fn partes(texto: &str) -> Vec<String> {
    // El punto y la coma de «2,5» no parten el número.
    let letras: Vec<char> = strip_accents(&texto.to_lowercase()).chars().collect();
    let cifra = |i: Option<usize>| {
        i.and_then(|i| letras.get(i))
            .is_some_and(char::is_ascii_digit)
    };
    let mut limpio = String::new();
    for (i, c) in letras.iter().enumerate() {
        match c {
            ',' | '.' if cifra(i.checked_sub(1)) && cifra(Some(i + 1)) => limpio.push(*c),
            '%' => limpio.push_str(" % "),
            c if c.is_alphanumeric() => limpio.push(*c),
            _ => limpio.push(' '),
        }
    }
    // «2mb» son dos palabras.
    limpio
        .split_whitespace()
        .flat_map(|p| {
            let fin = p
                .find(|c: char| !c.is_ascii_digit() && !matches!(c, '.' | ','))
                .filter(|i| *i > 0);
            let (numero, unidad) = p.split_at(fin.unwrap_or(p.len()));
            [numero.to_owned(), unidad.to_owned()]
        })
        .filter(|p| !p.is_empty())
        .collect()
}

/// El número que dice. El punto delante de tres cifras separa los miles; la coma, solo `sin_partes`, donde un
/// decimal no tendría sentido: mil kilobytes se escriben «1.000 kb» y también «1,000 kb».
fn numero(dicho: &str, sin_partes: bool) -> Option<f64> {
    let suelto = match dicho {
        "un" | "una" | "uno" => 1.0,
        "medio" | "media" => 0.5,
        "dos" => 2.0,
        "tres" => 3.0,
        "cuatro" => 4.0,
        "cinco" => 5.0,
        "seis" => 6.0,
        "siete" => 7.0,
        "ocho" => 8.0,
        "nueve" => 9.0,
        "diez" => 10.0,
        "veinte" => 20.0,
        "treinta" => 30.0,
        "cincuenta" => 50.0,
        "cien" => 100.0,
        "quinientos" | "quinientas" => 500.0,
        "mil" => 1000.0,
        _ => {
            let miles = |separa: char| {
                let mut grupos = dicho.split(separa);
                let primero = grupos.next().unwrap_or_default();
                (1..=3).contains(&primero.len())
                    && !primero.starts_with('0')
                    && dicho.contains(separa)
                    && grupos.all(|g| g.len() == 3 && g.bytes().all(|c| c.is_ascii_digit()))
            };
            // Con los dos, el último es el de los decimales: «1.500,5».
            let junto = if let (Some(punto), Some(coma)) = (dicho.rfind('.'), dicho.rfind(',')) {
                let de_miles = if punto < coma { '.' } else { ',' };
                dicho.replace(de_miles, "").replace(',', ".")
            } else if miles('.') || sin_partes && miles(',') {
                dicho.replace(['.', ','], "")
            } else {
                dicho.replace(',', ".")
            };
            return junto.parse().ok();
        }
    };
    Some(suelto)
}

/// Una velocidad escrita, en KiB/s, y dónde empieza. Con dos, la que dice en cuánto queda: «de 2 megas a 3 megas».
fn escrita(partes: &[String]) -> Option<(u32, usize)> {
    let mut todas = partes.windows(2).enumerate().filter_map(|(i, v)| {
        let por = match v[1].as_str() {
            "mb" | "mbs" | "mib" | "mega" | "megas" | "megabyte" | "megabytes" | "m" => 1024.0,
            "kb" | "kbs" | "kib" | "k" | "ka" | "kas" | "kilobyte" | "kilobytes" => 1.0,
            _ => return None,
        };
        let mut cifra = numero(&v[0], por == 1.0)?;
        // «Un mega y medio».
        if partes.get(i + 2).is_some_and(|p| p == "y")
            && partes
                .get(i + 3)
                .is_some_and(|p| p == "medio" || p == "media")
        {
            cifra += 0.5;
        }
        let kib = cifra * por;
        (1.0..=f64::from(MAYOR))
            .contains(&kib)
            .then_some((kib.round() as u32, i))
    });
    let primera = todas.next()?;
    let queda = todas.find(|(_, i)| delante(partes, *i).is_some_and(|p| p == "a" || p == "hasta"));
    Some(queda.unwrap_or(primera))
}

fn delante(partes: &[String], i: usize) -> Option<&str> {
    i.checked_sub(1).map(|i| partes[i].as_str())
}

/// «Un 10 %», «al 50 por ciento», «un tercio»: qué parte es, y si es en lo que queda y no lo que se suma o se quita.
fn parte(partes: &[String]) -> Option<(f64, bool)> {
    partes.iter().enumerate().find_map(|(i, p)| {
        let sigue = |n: usize| partes.get(i + n).map(String::as_str);
        let (cuanta, antes) = match p.as_str() {
            "tercio" => (1.0 / 3.0, i.checked_sub(1)?),
            "cuarto" if delante(partes, i) == Some("un") => (0.25, i.checked_sub(1)?),
            _ if sigue(1) == Some("%")
                || sigue(1) == Some("por") && matches!(sigue(2), Some("ciento" | "cien")) =>
            {
                (numero(p, false)? / 100.0, i)
            }
            _ => return None,
        };
        // «Hasta un 50 %», «en el 50 %».
        let articulo = delante(partes, antes).filter(|p| *p == "un" || *p == "el");
        let queda = match delante(partes, antes - usize::from(articulo.is_some())) {
            Some("al" | "a" | "hasta") => true,
            Some("en") => articulo == Some("el"),
            _ => false,
        };
        Some((cuanta, queda))
    })
}

/// Una cifra que se da como meta y de la que no se sabe la unidad: «sube el límite a 3».
fn sin_unidad(partes: &[String]) -> bool {
    partes.windows(2).any(|v| {
        matches!(v[0].as_str(), "a" | "hasta" | "en")
            && v[1].starts_with(|c: char| c.is_ascii_digit())
    }) || partes.iter().any(|p| {
        matches!(
            p.as_str(),
            "mega" | "megas" | "mb" | "kb" | "gb" | "giga" | "gigas" | "%"
        )
    })
}

fn se_hablaba(antes: &[Message], cuantas: usize) -> Tema {
    let Some(ultimo) = antes.iter().rfind(|m| m.role == MessageRole::Assistant) else {
        return Tema::Otro;
    };
    let dicho = &ultimo.content;
    let de = |n: Option<usize>, lado| match n.and_then(|n| n.checked_sub(1)) {
        Some(n) if n < cuantas => Tema::De(Some(n), lado),
        _ => Tema::YaNoEsta,
    };
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(dicho) {
        if v["action"] != "limit" {
            return Tema::Otro;
        }
        let lado = match (v["down_kib"].is_null(), v["up_kib"].is_null()) {
            (false, true) => Some(Lado::Bajada),
            (true, false) => Some(Lado::Subida),
            _ => None,
        };
        return match v["item"].as_u64() {
            Some(n) => de(usize::try_from(n).ok(), lado),
            None => Tema::De(None, lado),
        };
    }
    if dicho == DE_CUAL || dicho == Decision::YA_NO {
        return Tema::YaNoEsta;
    }
    let lado = [Lado::Bajada, Lado::Subida].into_iter().find(|l| {
        let que = l.dicho();
        dicho.contains(&format!("límite de {que}"))
            // Así se decía antes, y puede estar en una conversación guardada.
            || *l == Lado::Bajada && dicho.contains("límite de bajada")
    });
    if lado.is_none() {
        return Tema::Otro;
    }
    if let Some((_, resto)) = dicho.split_once('#') {
        let cifras: String = resto.chars().take_while(char::is_ascii_digit).collect();
        return de(cifras.parse().ok(), lado);
    }
    // Sin número, o es el de todas o era el de una que ha salido de la lista.
    if dicho.contains(Decision::UNA_QUE_NO_ESTA) {
        Tema::YaNoEsta
    } else if dicho.contains("de todas") || dicho.contains("para todas") {
        Tema::De(None, lado)
    } else {
        Tema::Otro
    }
}

/// De qué lado es: el que se dice, el de lo que se venía hablando o el único que hay puesto. Nada si se dicen los dos.
fn que_lado(dichas: &[String], puestos: Limites, hablado: Option<Lado>) -> Option<Lado> {
    let dice = |cuales: &[&str]| dichas.iter().any(|p| cuales.contains(&p.as_str()));
    // «El límite de descarga» es el de bajada; en «el límite de la descarga» no se dice cuál.
    let bajada = dice(&["bajada"])
        || dichas
            .windows(2)
            .any(|v| v[0] == "de" && v[1] == "descarga");
    let subida = dice(&["subida", "compartir", "compartiendo"]);
    match (bajada, subida) {
        (true, true) => None,
        (_, true) => Some(Lado::Subida),
        (true, _) => Some(Lado::Bajada),
        _ => Some(
            hablado.unwrap_or(if puestos.bajada.is_none() && puestos.subida.is_some() {
                Lado::Subida
            } else {
                Lado::Bajada
            }),
        ),
    }
}

/// La descarga que nombra. Falla si encaja con varias.
fn nombrada(peticion: &str, situacion: &Situacion) -> Result<Option<usize>, ()> {
    const DE_MAS: &[&str] = &[
        "limite",
        "limites",
        "bajada",
        "subida",
        "descarga",
        "velocidad",
        "tope",
        "megas",
        "mega",
        "pase",
        "poco",
        "mas",
        "menos",
        "mitad",
        "doble",
        "que",
        "para",
        "por",
        "del",
        "los",
        "las",
        "una",
        "uno",
        "ponle",
        "pon",
        "sube",
        "baja",
        "todo",
        "todas",
    ];
    let dichas: Vec<String> = palabras(peticion)
        .into_iter()
        .filter(|p| !DE_MAS.contains(&p.as_str()) && !p.chars().all(|c| c.is_ascii_digit()))
        .collect();
    let parecido = |i: usize| {
        let d = &situacion.descargas[i];
        let titulo = d
            .obra
            .as_ref()
            .map(|o| o.titulo.as_str())
            .unwrap_or_default();
        let suyas = palabras(&format!("{} {titulo}", d.nombre));
        dichas.iter().filter(|p| suyas.contains(p)).count()
    };
    let mejor = (0..situacion.descargas.len()).map(parecido).max();
    let iguales: Vec<usize> = (0..situacion.descargas.len())
        .filter(|i| Some(parecido(*i)) == mejor)
        .collect();
    match (mejor, &iguales[..]) {
        (None | Some(0), _) => Ok(None),
        (_, [una]) => Ok(Some(*una)),
        _ => Err(()),
    }
}

/// Quita las cifras que son del nombre: el «4K» de «Sintel 4K» no son 4 KB/s.
fn sin_las_de_su_nombre(dichas: &mut Vec<String>, suyas: &[String]) {
    let mut i = 0;
    while i < dichas.len() {
        let par = suyas.windows(2).any(|v| dichas[i..].starts_with(v));
        if !dichas[i].starts_with(|c: char| c.is_ascii_digit()) || !suyas.contains(&dichas[i]) {
            i += 1;
        } else if par {
            dichas.drain(i..i + 2);
        } else if escrita(&dichas[i..(i + 2).min(dichas.len())]).is_none() {
            dichas.remove(i);
        } else {
            i += 1;
        }
    }
}

/// Lo que se quiere hacer con un límite de velocidad, si es de eso de lo que se habla.
pub(crate) fn entender(
    antes: &[Message],
    peticion: &str,
    situacion: &Situacion,
) -> Option<Decision> {
    let nombrada = nombrada(peticion, situacion).ok()?;
    let mut dichas = partes(peticion);
    if let Some(n) = nombrada {
        sin_las_de_su_nombre(&mut dichas, &partes(&situacion.descargas[n].nombre));
    }
    let dice = |cuales: &[&str]| dichas.iter().any(|p| cuales.contains(&p.as_str()));
    let seguidas = |a: &str, b: &str| dichas.windows(2).any(|v| v[0] == a && v[1] == b);
    // Lo de quitarlos ya se entendía, y lo que se busca es otra cosa.
    if dice(&[
        "quita",
        "quitale",
        "quitalo",
        "quitalos",
        "quitar",
        "elimina",
        "sin",
        "busca",
        "buscame",
        "bajame",
        "descargame",
        "horario",
        "noche",
    ]) {
        return None;
    }
    let lo_nombra = dice(&["limite", "limites", "tope", "topes"])
        || dice(&["velocidad"]) && dice(&["limita", "limitale", "maxima"]);
    let hablaba = se_hablaba(antes, situacion.descargas.len());
    let escrita = escrita(&dichas);
    let como_mucho =
        dice(&["pase", "pasen", "limita", "limitale", "limitalo"]) || seguidas("como", "mucho");
    let corta = dichas.len() <= 6;
    let sigue = hablaba != Tema::Otro && corta;
    if !lo_nombra && !sigue && !(como_mucho && escrita.is_some()) {
        return None;
    }

    let mas = dice(&[
        "mas",
        "sube",
        "subele",
        "subelo",
        "subir",
        "aumenta",
        "aumentalo",
        "amplia",
    ]);
    let menos = dice(&[
        "menos",
        "baja",
        "bajale",
        "bajalo",
        "bajar",
        "reduce",
        "reducelo",
        "disminuye",
    ]);
    let poco = dice(&["poco", "poquito", "pelin", "algo"]);
    // «Sube el límite» gana a «baja»: «sube el límite de lo que baja».
    let hacia = match (
        menos && !dice(&["sube", "subele", "aumenta", "amplia"]),
        mas,
    ) {
        // «Más despacio» es bajarlo, y «menos lenta», subirlo.
        _ if ["despacio", "lento", "lenta"]
            .iter()
            .any(|l| seguidas("mas", l)) =>
        {
            Some(false)
        }
        _ if ["lento", "lenta"].iter().any(|l| seguidas("menos", l)) => Some(true),
        (true, _) => Some(false),
        (_, true) => Some(true),
        _ => None,
    };
    let cuanto = match (escrita, hacia) {
        // «Sube el límite a 3 megas» es ese; «súbele 1 mega» y «súbele en 1 mega», uno más.
        (Some((kib, i)), Some(sube)) if !como_mucho => {
            let tanto = i64::from(kib) * if sube { 1 } else { -1 };
            match delante(&dichas, i) {
                Some("a" | "hasta") => Cuanto::Justo(kib),
                // «No más de 2 megas» es ese; «sube el límite de 2 megas» dice cuál hay, y no cuánto.
                Some("de") if matches!(delante(&dichas, i - 1), Some("mas" | "menos")) => {
                    Cuanto::Justo(kib)
                }
                Some("de") => Cuanto::NoSeSabe,
                // «Baja el límite y déjalo en 1 mega».
                Some("en")
                    if i.checked_sub(2).is_some_and(|i| {
                        ["dej", "pon", "qued"]
                            .iter()
                            .any(|v| dichas[i].starts_with(v))
                    }) =>
                {
                    Cuanto::Justo(kib)
                }
                _ => Cuanto::Tanto(tanto),
            }
        }
        (Some((kib, _)), _) => Cuanto::Justo(kib),
        (None, _) => match (parte(&dichas), hacia) {
            (Some((cuanta, true)), _) => Cuanto::Parte(cuanta),
            (Some((cuanta, false)), Some(true)) => Cuanto::Parte(1.0 + cuanta),
            (Some((cuanta, false)), Some(false)) => Cuanto::Parte(1.0 - cuanta),
            (Some(_), None) => Cuanto::NoSeSabe,
            (None, _) if dice(&["mitad"]) => Cuanto::Por(0.5),
            (None, _) if dice(&["doble"]) => Cuanto::Por(2.0),
            (None, _) if dice(&["triple"]) => Cuanto::Por(3.0),
            (None, Some(_)) if sin_unidad(&dichas) => Cuanto::NoSeSabe,
            (None, Some(false)) => Cuanto::Por(if poco { 0.8 } else { 2.0 / 3.0 }),
            (None, Some(true)) => Cuanto::Por(if poco { 1.25 } else { 1.5 }),
            (None, None) if lo_nombra && dice(&["que", "cual", "cuanto", "tiene", "hay"]) => {
                Cuanto::Cual
            }
            (None, None) => return None,
        },
    };

    let de_todas = dice(&["todo", "todas", "todos", "general"]);
    // «El de la segunda»: cuál es lo sabe el modelo, que tiene la lista.
    if nombrada.is_none() && dice(&["primera", "segunda", "tercera", "ultima"]) {
        return None;
    }
    let con_limite: Vec<usize> = (0..situacion.descargas.len())
        .filter(|i| situacion.descargas[*i].limites != Limites::default())
        .collect();
    let cual = match nombrada {
        Some(n) => Some(n),
        None if de_todas => None,
        None => match (hablaba, &con_limite[..]) {
            // Ni el de otra ni el de todas: nadie ha hablado de esos.
            (Tema::YaNoEsta, _) if lo_nombra || escrita.is_some() || dicho_por_la_app(antes) => {
                return Some(Decision::Reply(DE_CUAL.to_owned()));
            }
            (Tema::YaNoEsta, _) => return None,
            (Tema::De(de_antes, _), _) => de_antes,
            // Si solo hay uno puesto, se habla de ese.
            (Tema::Otro, [una]) if situacion.limites == Limites::default() => Some(*una),
            (Tema::Otro, _) => None,
        },
    };
    let puestos = cual.map_or(situacion.limites, |n| situacion.descargas[n].limites);
    let hablado = match hablaba {
        // Si ahora habla del de otra, el lado de antes no cuenta.
        Tema::De(de_antes, lado) if de_antes == cual || !lo_nombra => lado,
        _ => None,
    };
    let lado = que_lado(&dichas, puestos, hablado)?;
    Some(decidir(cual, lado, cuanto, puestos, situacion))
}

/// Lo último era un límite, y no cualquier otra cosa de una descarga que ya no está.
fn dicho_por_la_app(antes: &[Message]) -> bool {
    antes
        .iter()
        .rfind(|m| m.role == MessageRole::Assistant)
        .is_some_and(|m| m.content != Decision::YA_NO)
}

fn decidir(
    cual: Option<usize>,
    lado: Lado,
    cuanto: Cuanto,
    puestos: Limites,
    situacion: &Situacion,
) -> Decision {
    let hay = lado.de(puestos);
    let que = lado.dicho();
    let de = cual.map_or_else(|| "de todas".to_owned(), |n| format!("de #{}", n + 1));
    let preguntar = |hay: u32| {
        Decision::Reply(format!(
            "El límite de {que} {de} es de {}. ¿En cuánto lo dejo? Dímelo como «2 megas» o «500 KB».",
            velocidad(hay)
        ))
    };
    let cabe = |kib: f64| (f64::from(MENOR)..=f64::from(MAYOR)).contains(&kib);
    let nuevo = match (cuanto, hay) {
        (Cuanto::Justo(kib), _) => kib,
        (Cuanto::Cual, Some(hay)) => {
            return Decision::Reply(format!("El límite de {que} {de} es de {}.", velocidad(hay)));
        }
        (Cuanto::NoSeSabe, Some(hay)) => return preguntar(hay),
        // «Bájale 3 megas» con 2 puestos no es dejarla casi parada.
        (Cuanto::Tanto(kib), Some(hay)) => match f64::from(hay) + kib as f64 {
            queda if cabe(queda) => queda as u32,
            _ => return preguntar(hay),
        },
        (Cuanto::Parte(por), Some(hay)) => match f64::from(hay) * por {
            queda if cabe(queda) => queda.round() as u32,
            _ => return preguntar(hay),
        },
        (Cuanto::Por(por), Some(hay)) => redondo(hay, por).min(MAYOR),
        (_, None) => return Decision::Reply(sin_limite(cual, lado, situacion)),
    };
    let (bajada, subida) = match lado {
        Lado::Bajada => (Some(nuevo), None),
        Lado::Subida => (None, Some(nuevo)),
    };
    let accion = match cual {
        Some(n) => Accion::Descarga(n, EnDescarga::Limitar { bajada, subida }),
        None => Accion::Limitar { bajada, subida },
    };
    let frase = match hay {
        Some(hay) if hay == nuevo => {
            return Decision::Reply(format!(
                "El límite de {que} {de} ya es de {}.",
                velocidad(hay)
            ));
        }
        Some(hay) => {
            let verbo = if nuevo > hay { "Subo" } else { "Bajo" };
            format!(
                "¿{verbo} el límite de {que} {de} de {} a {}?",
                velocidad(hay),
                velocidad(nuevo)
            )
        }
        None => accion.frase(),
    };
    Decision::Act(accion, frase)
}

/// Lo menos que se deja, en KiB/s.
const MENOR: u32 = 10;

/// Ese límite por tanto, en una cifra que se pueda decir y que no sea la misma.
fn redondo(hay: u32, por: f64) -> u32 {
    let paso = match hay {
        0..=99 => 5,
        100..=1023 => 50,
        1024..=10_239 => 256,
        _ => 1024,
    };
    let crudo = f64::from(hay) * por;
    let nuevo = (crudo / f64::from(paso)).round() as u32 * paso;
    if nuevo == hay {
        return if por > 1.0 {
            hay + paso
        } else {
            hay.saturating_sub(paso).max(MENOR)
        };
    }
    nuevo.max(MENOR)
}

/// No hay ninguno que subir ni bajar: se dice, y cómo se pone.
fn sin_limite(cual: Option<usize>, lado: Lado, situacion: &Situacion) -> String {
    let que = lado.dicho();
    let general = lado.de(situacion.limites);
    match (cual, general) {
        (Some(n), Some(kib)) => format!(
            "#{} no tiene un límite de {que} propio: le toca el de todas, que es de {}. Dime si cambio ese o cuánto le \
             pongo a esta.",
            n + 1,
            velocidad(kib)
        ),
        (Some(n), None) => format!(
            "#{} no tiene límite de {que}: va a todo lo que puede. Si quieres ponerle uno, dime de cuánto, como «2 \
             megas».",
            n + 1
        ),
        (None, _) => format!(
            "Ahora no hay límite de {que} para todas. Si quieres poner uno, dime de cuánto, como «2 megas»."
        ),
    }
}

/// El modelo propone quitar los límites y la persona no ha dicho nada de quitar: se le dice lo que hay.
pub(crate) fn no_lo_ha_pedido(
    accion: &Accion,
    peticion: &str,
    situacion: &Situacion,
) -> Option<Decision> {
    const QUITAR: &[&str] = &[
        "quit", "elimin", "borr", "libre", "suelt", "fuera", "ilimitad",
    ];
    let cual = match accion {
        Accion::Limitar {
            bajada: None,
            subida: None,
        } => None,
        Accion::Descarga(
            n,
            EnDescarga::Limitar {
                bajada: None,
                subida: None,
            },
        ) => Some(*n),
        _ => return None,
    };
    let dichas = partes(peticion);
    // «A tope» y «al máximo» son sin límite; «tiene demasiado tope» y «la velocidad máxima», no.
    let a_tope = dichas.windows(2).any(|v| {
        matches!(v[0].as_str(), "a" | "al")
            && (v[1] == "tope" || v[1].starts_with("maxim") || v[1] == "toda")
    });
    let quita = a_tope
        || dichas
            .iter()
            .any(|p| p == "sin" || QUITAR.iter().any(|q| p.starts_with(q)));
    if quita {
        return None;
    }
    let puestos = cual.map_or(situacion.limites, |n| situacion.descargas[n].limites);
    let lado = que_lado(&dichas, puestos, None).unwrap_or(Lado::Bajada);
    let de = cual.map_or_else(|| "de todas".to_owned(), |n| format!("de #{}", n + 1));
    Some(Decision::Reply(match lado.de(puestos) {
        Some(kib) => format!(
            "El límite de {} {de} es de {}. ¿Cuánto le pongo?",
            lado.dicho(),
            velocidad(kib)
        ),
        None => sin_limite(cual, lado, situacion),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Dos descargas: la segunda, con 2 MB/s de bajada.
    fn situacion() -> Situacion {
        let mut s = Situacion::default();
        s.anotar("Metropolis (1927) 1080p", "bajando", 40.0);
        s.anotar("Sintel 4K", "bajando", 10.0)
            .expect("cabe")
            .limites = Limites {
            bajada: Some(2048),
            subida: None,
        };
        s
    }

    fn de(antes: &[Message], que: &str, s: &Situacion) -> String {
        match entender(antes, que, s) {
            Some(Decision::Act(accion, frase)) => format!("{frase} {accion:?}"),
            Some(Decision::Reply(dicho)) => dicho,
            otra => format!("{otra:?}"),
        }
    }

    #[test]
    fn se_sube_o_se_baja_el_que_hay_y_se_dice_de_cuanto_a_cuanto() {
        let s = situacion();
        for (que, dice, kib) in [
            (
                "sube un poco el límite de bajada de sintel",
                "¿Subo el límite de descarga de #2 de 2 MB/s a 2,5 MB/s?",
                2560,
            ),
            ("súbele el límite a sintel", "de 2 MB/s a 3 MB/s", 3072),
            (
                "baja a la mitad el límite de sintel",
                "¿Bajo el límite de descarga de #2 de 2 MB/s a 1 MB/s?",
                1024,
            ),
            ("baja un poco el límite de sintel", "a 1,5 MB/s", 1536),
            ("que sintel no pase de 1 mega", "de 2 MB/s a 1 MB/s", 1024),
            ("sube el límite de sintel a 3,5 megas", "a 3,5 MB/s", 3584),
            ("súbele 1 mega al límite de sintel", "a 3 MB/s", 3072),
            ("el doble de límite para sintel", "a 4 MB/s", 4096),
            // Solo hay uno puesto: se habla de ese.
            ("sube el límite", "de #2 de 2 MB/s a 3 MB/s", 3072),
        ] {
            let dicho = de(&[], que, &s);
            assert!(dicho.contains(dice), "{que}: {dicho}");
            let accion = format!("Descarga(1, Limitar {{ bajada: Some({kib}), subida: None }})");
            assert!(dicho.contains(&accion), "{que}: {dicho}");
        }
    }

    #[test]
    fn si_no_hay_limite_se_dice_y_no_se_quita_nada() {
        let mut s = situacion();
        let dicho = de(&[], "sube un poco el límite de bajada de metrópolis", &s);
        assert!(
            dicho.starts_with("#1 no tiene límite de descarga"),
            "{dicho}"
        );
        let dicho = de(&[], "sube el límite de subida de sintel", &s);
        assert!(dicho.starts_with("#2 no tiene límite de subida"), "{dicho}");
        s.limites.bajada = Some(5120);
        let dicho = de(&[], "baja el límite de metrópolis", &s);
        assert!(dicho.contains("el de todas, que es de 5 MB/s"), "{dicho}");
        let dicho = de(&[], "sube un poco el límite general", &s);
        assert!(dicho.contains("de todas de 5 MB/s a 6,25 MB/s?"), "{dicho}");
        assert_eq!(
            de(&[], "¿qué límite tiene sintel?", &s),
            "El límite de descarga de #2 es de 2 MB/s."
        );
        // Poner uno donde no lo hay.
        let dicho = de(&[], "que metrópolis no pase de 2 megas", &s);
        assert!(
            dicho.starts_with("¿Pongo un límite de 2 MB/s de bajada a #1?"),
            "{dicho}"
        );
        let dicho = de(&[], "que no pase de 500 kb", &Situacion::default());
        assert!(
            dicho.starts_with("¿Pongo un límite de 500 KB/s de bajada para todo?"),
            "{dicho}"
        );
        assert!(de(&[], "que sintel no pase de 2 megas", &s).contains("ya es de 2 MB/s"));
    }

    /// «Ponle menos» habla de lo último que se dijo.
    #[test]
    fn despues_de_hablar_de_un_limite_basta_con_ponle_menos() {
        let s = situacion();
        let antes = |dicho: &str| [Message::user("x"), Message::assistant(dicho)];
        let de_sintel =
            antes(r#"{"action": "limit", "item": 2, "down_kib": 2048, "up_kib": null}"#);
        for (que, dice) in [
            ("ponle menos", "a 1,25 MB/s"),
            ("un poco más", "a 2,5 MB/s"),
            ("baja a la mitad", "a 1 MB/s"),
            ("mejor 3 megas", "a 3 MB/s"),
            ("que no pase de 1 mega", "a 1 MB/s"),
        ] {
            let dicho = de(&de_sintel, que, &s);
            assert!(
                dicho.contains("de #2") && dicho.contains(dice),
                "{que}: {dicho}"
            );
        }
        let de_la_primera = antes("#1 no tiene límite de bajada: va a todo lo que puede.");
        let dicho = de(&de_la_primera, "ponle 2 megas", &s);
        assert!(
            dicho.starts_with("¿Pongo un límite de 2 MB/s de bajada a #1?"),
            "{dicho}"
        );
        // Sin venir de ahí, «ponle menos» puede ser cualquier cosa.
        assert!(entender(&[], "ponle menos", &s).is_none());
        assert!(entender(&antes("Hola."), "baja a la mitad", &s).is_none());
    }

    /// Con 2 MB/s puestos. Nunca otra cantidad que la dicha: la que no se entiende se pregunta.
    #[test]
    fn se_cambia_lo_que_se_ha_dicho_y_no_otra_cantidad() {
        let s = situacion();
        for (que, dice) in [
            ("súbele el límite en 1 mega a sintel", "a 3 MB/s"),
            ("bájale el límite en 500 kb a sintel", "a 1,51 MB/s"),
            ("súbele un mega al límite de sintel", "a 3 MB/s"),
            ("sube medio mega el límite de sintel", "a 2,5 MB/s"),
            ("sube el límite de sintel a un mega y medio", "a 1,5 MB/s"),
            ("baja el límite de sintel y déjalo en 1 mega", "a 1 MB/s"),
            ("sube el límite de sintel de 2 megas a 5 megas", "a 5 MB/s"),
            ("baja el límite un 10 % a sintel", "a 1,8 MB/s"),
            ("sube el límite de sintel un 20 por ciento", "a 2,4 MB/s"),
            ("baja el límite de sintel al 50%", "a 1 MB/s"),
            ("baja un cuarto el límite de sintel", "a 1,5 MB/s"),
            ("que sintel no pase de 1.000 kb", "a 1000 KB/s"),
            ("que sintel no pase de 1,000 kb", "a 1000 KB/s"),
            ("que sintel no pase de 1.500,5 kb", "a 1,47 MB/s"),
            ("que sintel no pase de 0.500 megas", "a 512 KB/s"),
            ("sube el límite de Sintel 4K", "a 3 MB/s"),
            (
                "baja el límite, que sintel vaya más despacio",
                "a 1,25 MB/s",
            ),
            // Dice el que hay, una cifra sin unidad, un imposible o más de lo que hay.
            ("baja el límite de 2 megas", "¿En cuánto lo dejo?"),
            ("sube el límite de sintel a 3", "¿En cuánto lo dejo?"),
            (
                "sube el límite de sintel a 9000 megas",
                "¿En cuánto lo dejo?",
            ),
            ("baja el límite de sintel un 100 %", "¿En cuánto lo dejo?"),
            ("bájale 3 megas al límite de sintel", "¿En cuánto lo dejo?"),
        ] {
            let dicho = de(&[], que, &s);
            assert!(dicho.contains(dice), "{que}: {dicho}");
        }
        // Más de lo que cabe en el motor no se promete.
        assert!(entender(&[], "que sintel no pase de 5000 megas", &s).is_none());
        // Encaja con las dos, o dice cuál por su sitio: no es el de todas.
        let mut dos = situacion();
        dos.anotar("Sintel 1080p", "bajando", 1.0).expect("cabe");
        for que in ["sube el límite de sintel", "sube el límite de la segunda"] {
            assert!(entender(&[], que, &dos).is_none(), "{que}");
        }
    }

    /// Se pregunta por la subida y se contesta «500 kb»: es de la subida.
    #[test]
    fn lo_que_se_contesta_es_del_lado_del_que_se_hablaba() {
        let mut s = situacion();
        s.limites.bajada = Some(2048);
        let antes = |dicho: String| [Message::user("x"), Message::assistant(dicho)];
        let pregunta = de(&[], "sube el límite de subida general", &s);
        assert!(pregunta.contains("límite de subida"), "{pregunta}");
        let dicho = de(&antes(pregunta), "500 kb", &s);
        assert!(
            dicho.starts_with("¿Pongo un límite de 500 KB/s de subida para todo?"),
            "{dicho}"
        );
        s.descargas[1].limites.subida = Some(1024);
        let propuesta = r#"{"action": "limit", "item": 2, "down_kib": null, "up_kib": 1024}"#;
        let dicho = de(&antes(propuesta.to_owned()), "mejor 3 megas", &s);
        assert!(dicho.contains("subida de #2 de 1 MB/s a 3 MB/s"), "{dicho}");
        // Si dice otro, ese.
        let dicho = de(&antes(propuesta.to_owned()), "y de bajada 3 megas", &s);
        assert!(
            dicho.contains("descarga de #2 de 2 MB/s a 3 MB/s"),
            "{dicho}"
        );
    }

    /// Se hablaba de una y ya no está: ni el de todas ni el de otra.
    #[test]
    fn si_la_descarga_ya_no_esta_no_se_cambia_el_de_todas() {
        let mut s = situacion();
        s.limites.bajada = Some(5120);
        let nadie = |_: usize| None;
        let limitar = Accion::Descarga(
            1,
            EnDescarga::Limitar {
                bajada: Some(2048),
                subida: None,
            },
        );
        for decidido in [
            Decision::Reply("El límite de descarga de #2 es de 2 MB/s.".to_owned()),
            Decision::Reply(sin_limite(Some(1), Lado::Bajada, &s)),
            Decision::Act(limitar, String::new()),
        ] {
            let antes = [
                Message::user("x"),
                Message::assistant(decidido.para_modelo(nadie)),
            ];
            for que in ["ponle 1 mega", "sube el límite", "que no pase de 1 mega"] {
                let dicho = de(&antes, que, &s);
                assert_eq!(dicho, DE_CUAL, "{decidido:?}, {que}");
            }
            let dicho = de(&antes, "sube el límite general a 6 megas", &s);
            assert!(dicho.contains("de todas de 5 MB/s a 6 MB/s"), "{dicho}");
        }
        // Y al contestar cuál, se sigue.
        let antes = [Message::user("x"), Message::assistant(DE_CUAL)];
        let dicho = de(&antes, "el de todas, 1 mega", &s);
        assert!(dicho.contains("de todas de 5 MB/s a 1 MB/s"), "{dicho}");
        let dicho = de(&antes, "sintel, 1 mega", &s);
        assert!(dicho.contains("de #2 de 2 MB/s a 1 MB/s"), "{dicho}");
        // Lo que se dijo de una que no está y no era su límite no convierte cualquier frase en uno.
        let antes = [Message::user("x"), Message::assistant(Decision::YA_NO)];
        assert!(entender(&antes, "ponme menos", &s).is_none());
    }

    #[test]
    fn lo_que_no_habla_de_un_limite_no_se_toca() {
        let s = situacion();
        for que in [
            "quita los límites de velocidad",
            "sintel sin límite",
            "busca una peli que no pase de 700 megas",
            "baja sintel",
            "sube el volumen",
            "¿por qué va tan lenta la de metrópolis?",
            "que no pase de 2 gigas",
            "En el límite (1997)",
            "Sin límites, la película",
        ] {
            assert!(entender(&[], que, &s).is_none(), "{que}");
        }
    }

    #[test]
    fn si_el_modelo_quita_lo_que_no_se_ha_pedido_quitar_no_se_propone() {
        let s = situacion();
        let quitar = |n| {
            Accion::Descarga(
                n,
                EnDescarga::Limitar {
                    bajada: None,
                    subida: None,
                },
            )
        };
        let Some(Decision::Reply(dicho)) =
            no_lo_ha_pedido(&quitar(1), "que vaya más ligera sintel", &s)
        else {
            panic!("se quitaría");
        };
        assert!(dicho.contains("de #2 es de 2 MB/s"), "{dicho}");
        // Un «tope» que no es «a tope» no pide quitar nada.
        for que in [
            "tiene demasiado tope sintel",
            "baja la velocidad máxima de sintel",
        ] {
            assert!(no_lo_ha_pedido(&quitar(1), que, &s).is_some(), "{que}");
        }
        // El que hay es el de subida: es ese el que se cuenta.
        let mut solo_sube = situacion();
        solo_sube.descargas[1].limites = Limites {
            bajada: None,
            subida: Some(2048),
        };
        let Some(Decision::Reply(dicho)) =
            no_lo_ha_pedido(&quitar(1), "tiene demasiado tope sintel", &solo_sube)
        else {
            panic!("se quitaría");
        };
        assert!(
            dicho.contains("límite de subida de #2 es de 2 MB/s"),
            "{dicho}"
        );
        for que in [
            "quítale el límite a sintel",
            "sintel al máximo",
            "deja sintel sin límite",
            "sintel a tope",
        ] {
            assert!(no_lo_ha_pedido(&quitar(1), que, &s).is_none(), "{que}");
        }
    }
}
