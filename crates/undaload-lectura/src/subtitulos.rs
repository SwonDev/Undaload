//! Subtítulos: SRT, WebVTT, ASS, SSA, MicroDVD, MPL2, SubViewer, SBV, SAMI, TTML y los de YouTube (SRV3).

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::entidades;
use crate::epub::sin_etiquetas;
use crate::html::{Pieza, Piezas, atributo};

const MAX_FRASES: usize = 100_000;

/// Lo que se dice en un momento.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Frase {
    /// Cuándo sale, en milésimas.
    pub de: u64,
    /// Cuándo se quita.
    pub a: u64,
    /// Lo que pone, sin adornos.
    pub texto: String,
}

/// Los de un vídeo, por orden.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subtitulos {
    /// «SRT», «WebVTT», «ASS».
    pub formato: String,
    /// Las frases.
    pub frases: Vec<Frase>,
}

/// Nada si no hay ninguna frase que se entienda.
pub(crate) fn leer(contenido: &str) -> Option<Subtitulos> {
    let (mut formato, mut frases) = if contenido.starts_with("WEBVTT") {
        ("WebVTT", de_flechas(contenido))
    } else if contenido.contains("[Events]") {
        ("ASS", de_ass(contenido))
    } else if contenido.trim_start().starts_with('{') {
        ("MicroDVD", de_microdvd(contenido))
    } else if contenido
        .lines()
        .take(20)
        .any(|l| de_corchetes(l).is_some())
    {
        ("MPL2", de_mpl2(contenido))
    } else if contenido.trim_start().starts_with('<') {
        de_marcado(contenido)?
    } else {
        ("SRT", de_flechas(contenido))
    };
    if frases.is_empty() && formato == "SRT" {
        (formato, frases) = ("SubViewer", de_comas(contenido));
    }
    frases.retain(|f| !f.texto.is_empty());
    frases.sort_by_key(|f| (f.de, f.a));
    (!frases.is_empty()).then(|| Subtitulos {
        formato: formato.to_owned(),
        frases,
    })
}

/// Los mismos en SRT, que es lo que entiende cualquier reproductor. Nada si no son subtítulos.
#[must_use]
pub fn a_srt(contenido: &str) -> Option<String> {
    let hora = |n: u64| {
        let (s, ms) = (n / 1000, n % 1000);
        format!("{:02}:{:02}:{:02},{ms:03}", s / 3600, s / 60 % 60, s % 60)
    };
    let mut srt = String::new();
    for (i, f) in leer(contenido)?.frases.iter().enumerate() {
        // Un renglón vacío acabaría la frase.
        let texto: Vec<&str> = f.texto.lines().filter(|l| !l.trim().is_empty()).collect();
        let _ = write!(
            srt,
            "{}\n{} --> {}\n{}\n\n",
            i + 1,
            hora(f.de),
            hora(f.a),
            texto.join("\n")
        );
    }
    Some(srt)
}

/// «00:01:02,345», «1:02.34»: en milésimas.
fn momento(dicho: &str) -> Option<u64> {
    let dicho = dicho.trim();
    let (entero, decimas) = dicho.split_once([',', '.']).unwrap_or((dicho, "0"));
    let mut segundos = 0_u64;
    for parte in entero.split(':') {
        segundos = segundos
            .checked_mul(60)?
            .checked_add(parte.trim().parse().ok()?)?;
    }
    let decimas: String = decimas
        .chars()
        .take_while(char::is_ascii_digit)
        .chain("000".chars())
        .take(3)
        .collect();
    segundos
        .checked_mul(1000)?
        .checked_add(decimas.parse().ok()?)
}

fn de_flechas(contenido: &str) -> Vec<Frase> {
    let mut frases = Vec::new();
    let mut lineas = contenido.lines().peekable();
    while let Some(linea) = lineas.next() {
        let Some((de, resto)) = linea.split_once("-->") else {
            continue;
        };
        // Detrás de la hora puede decir dónde se coloca.
        let a = resto.split_whitespace().next().unwrap_or_default();
        let (Some(de), Some(a)) = (momento(de), momento(a)) else {
            continue;
        };
        let mut texto = String::new();
        while let Some(l) = lineas.next_if(|l| !l.trim().is_empty() && !l.contains("-->")) {
            if !texto.is_empty() {
                texto.push('\n');
            }
            texto.push_str(&sin_etiquetas(l));
        }
        frases.push(Frase { de, a, texto });
        if frases.len() >= MAX_FRASES {
            break;
        }
    }
    frases
}

fn de_ass(contenido: &str) -> Vec<Frase> {
    // El orden de los campos lo dice el propio archivo.
    let (mut inicio, mut fin, mut texto) = (1, 2, 9);
    let mut frases = Vec::new();
    let mut en_frases = false;
    for linea in contenido.lines() {
        if linea.starts_with('[') {
            en_frases = linea.trim() == "[Events]";
        } else if let Some(campos) = linea.strip_prefix("Format:").filter(|_| en_frases) {
            for (i, campo) in campos.split(',').enumerate() {
                match campo.trim() {
                    "Start" => inicio = i,
                    "End" => fin = i,
                    "Text" => texto = i,
                    _ => {}
                }
            }
        } else if let Some(resto) = linea.strip_prefix("Dialogue:").filter(|_| en_frases) {
            // En el texto también hay comas: es el último.
            let campos: Vec<&str> = resto.splitn(texto + 1, ',').collect();
            if let (Some(de), Some(a), Some(dicho)) = (
                campos.get(inicio).and_then(|m| momento(m)),
                campos.get(fin).and_then(|m| momento(m)),
                campos.get(texto),
            ) {
                frases.push(Frase {
                    de,
                    a,
                    texto: sin_llaves(dicho),
                });
            }
            if frases.len() >= MAX_FRASES {
                break;
            }
        }
    }
    frases
}

/// Quita las órdenes de ASS, «{\i1}», y pone sus saltos.
fn sin_llaves(dicho: &str) -> String {
    let mut limpio = String::new();
    let mut resto = dicho;
    while let Some(abre) = resto.find('{') {
        limpio.push_str(&resto[..abre]);
        resto = resto[abre..]
            .find('}')
            .map_or("", |c| &resto[abre + c + 1..]);
    }
    limpio.push_str(resto);
    limpio
        .replace("\\N", "\n")
        .replace("\\n", "\n")
        .replace("\\h", " ")
        .trim()
        .to_owned()
}

/// Va por fotogramas. Si no dice a cuántos, 23,976 por segundo, que es lo del cine.
fn de_microdvd(contenido: &str) -> Vec<Frase> {
    let mut por_segundo = 23.976_f64;
    let mut frases = Vec::new();
    for linea in contenido.lines().take(MAX_FRASES) {
        let Some((de, resto)) = linea.strip_prefix('{').and_then(|l| l.split_once("}{")) else {
            continue;
        };
        let Some((a, dicho)) = resto.split_once('}') else {
            continue;
        };
        let (Ok(de), Ok(a)) = (de.parse::<u32>(), a.parse::<u32>()) else {
            continue;
        };
        if de <= 1
            && let Ok(n) = dicho.trim().replace(',', ".").parse::<f64>()
            && (5.0..240.0).contains(&n)
        {
            por_segundo = n;
            continue;
        }
        let cuando = |n: u32| (f64::from(n) * 1000.0 / por_segundo) as u64;
        frases.push(Frase {
            de: cuando(de),
            a: cuando(a),
            texto: sin_llaves(dicho).replace('|', "\n"),
        });
    }
    frases
}

/// «[12][34]Hola»: de cuándo a cuándo, en décimas, y lo que dice. Sin final, hasta la siguiente.
fn de_corchetes(linea: &str) -> Option<(u64, Option<u64>, &str)> {
    let (de, resto) = linea.trim_start().strip_prefix('[')?.split_once("][")?;
    let (a, dicho) = resto.split_once(']')?;
    let a = if a.is_empty() {
        None
    } else {
        Some(a.parse::<u32>().ok()?)
    };
    Some((
        u64::from(de.parse::<u32>().ok()?) * 100,
        a.map(|a| u64::from(a) * 100),
        dicho,
    ))
}

fn de_mpl2(contenido: &str) -> Vec<Frase> {
    let suyas: Vec<_> = contenido
        .lines()
        .filter_map(de_corchetes)
        .take(MAX_FRASES)
        .collect();
    let mut frases = Vec::with_capacity(suyas.len());
    for (i, (de, a, dicho)) in suyas.iter().enumerate() {
        let a = a.or_else(|| suyas.get(i + 1).map(|s| s.0));
        // Cada renglón empieza con su letra: «/» cursiva, «\» negrita, «_» subrayada.
        let renglones: Vec<&str> = dicho
            .split('|')
            .map(|r| r.trim().trim_start_matches(['/', '\\', '_']))
            .collect();
        frases.push(Frase {
            de: *de,
            a: a.unwrap_or(de + SIN_FINAL),
            texto: renglones.join("\n").trim().to_owned(),
        });
    }
    frases
}

/// Lo que dura la última, si no dice cuándo acaba.
const SIN_FINAL: u64 = 4000;

/// «0:00:01.000,0:00:03.500» y lo que se dice, debajo: SubViewer y el SBV de YouTube.
fn de_comas(contenido: &str) -> Vec<Frase> {
    let horas = |l: &str| {
        let (de, a) = l.split_once(',')?;
        // Una lista de números con comas también se parte en dos.
        let lo_es = |h: &str| h.matches(':').count() == 2;
        (lo_es(de) && lo_es(a)).then_some((momento(de)?, momento(a)?))
    };
    let mut frases: Vec<Frase> = Vec::new();
    let mut abierta = false;
    for linea in contenido.lines() {
        if let Some((de, a)) = horas(linea.trim()) {
            if frases.len() >= MAX_FRASES {
                break;
            }
            frases.push(Frase {
                de,
                a,
                texto: String::new(),
            });
            abierta = true;
        } else if linea.trim().is_empty() {
            abierta = false;
        } else if let Some(f) = frases.last_mut().filter(|_| abierta) {
            if !f.texto.is_empty() {
                f.texto.push('\n');
            }
            f.texto.push_str(&linea.replace("[br]", "\n"));
        }
    }
    for f in &mut frases {
        f.texto = f.texto.trim().to_owned();
    }
    frases
}

/// Los que van en etiquetas. El `.smi` de RealPlayer también lo es, y no lleva ni una frase.
fn de_marcado(contenido: &str) -> Option<(&'static str, Vec<Frase>)> {
    for pieza in Piezas::de(contenido).take(200) {
        if let Pieza::Abre { nombre, .. } = pieza {
            match &*nombre {
                "sami" | "sync" => return Some(("SAMI", de_sami(contenido))),
                "tt" => return Some(("TTML", de_ttml(contenido))),
                "timedtext" | "transcript" => return Some(("YouTube", de_youtube(contenido))),
                _ => {}
            }
        }
    }
    None
}

/// Lo que se va diciendo, con los espacios de una web y no los del archivo.
fn decir(crudo: &str, donde: &mut String) {
    let mut texto = String::new();
    entidades::poner(crudo, &mut texto);
    for c in texto.chars() {
        if c.is_whitespace() {
            if !donde.is_empty() && !donde.ends_with([' ', '\n']) {
                donde.push(' ');
            }
        } else {
            donde.push(c);
        }
    }
}

fn otro_renglon(donde: &mut String) {
    donde.truncate(donde.trim_end().len());
    if !donde.is_empty() {
        donde.push('\n');
    }
}

/// Cada frase dura hasta la siguiente de su lengua, y una vacía la quita. De varias lenguas, la que más dice.
fn de_sami(contenido: &str) -> Vec<Frase> {
    let mut lenguas: Vec<(String, Vec<(u64, String)>)> = Vec::new();
    let mut cuando = None;
    let mut cual = None;
    for pieza in Piezas::de(contenido) {
        match pieza {
            Pieza::Abre {
                nombre, atributos, ..
            } => match &*nombre {
                "sync" => {
                    let dicho = atributo(atributos, "start");
                    cuando = dicho.and_then(|n| n.trim().parse::<u32>().ok());
                    cual = None;
                }
                "p" => {
                    let Some(ms) = cuando else { continue };
                    let clase = atributo(atributos, "class").unwrap_or_default();
                    // Quien habla va aparte, encima de lo que dice.
                    if atributo(atributos, "id").is_some_and(|i| i.eq_ignore_ascii_case("source")) {
                        cual = None;
                        continue;
                    }
                    let i = lenguas
                        .iter()
                        .position(|(c, _)| c.eq_ignore_ascii_case(&clase))
                        .unwrap_or_else(|| {
                            lenguas.push((clase, Vec::new()));
                            lenguas.len() - 1
                        });
                    if lenguas.len() > 64 || lenguas[i].1.len() >= MAX_FRASES {
                        break;
                    }
                    lenguas[i].1.push((u64::from(ms), String::new()));
                    cual = Some(i);
                }
                "br" => {
                    if let Some((_, t)) = cual.and_then(|i| lenguas[i].1.last_mut()) {
                        otro_renglon(t);
                    }
                }
                _ => {}
            },
            // Sin su punto y coma, y muy usado: la frase se quita.
            Pieza::Letras(t) if t.trim() == "&nbsp" => {}
            Pieza::Letras(t) | Pieza::Tal(t) => {
                if let Some((_, donde)) = cual.and_then(|i| lenguas[i].1.last_mut()) {
                    decir(t, donde);
                }
            }
            Pieza::Cierra(_) => {}
        }
    }
    let dicen = |v: &[(u64, String)]| v.iter().filter(|(_, t)| !t.trim().is_empty()).count();
    let mut suya = Vec::new();
    for (_, v) in lenguas {
        if dicen(&v) > dicen(&suya) {
            suya = v;
        }
    }
    suya.sort_by_key(|(de, _)| *de);
    let finales: Vec<u64> = suya
        .iter()
        .skip(1)
        .map(|(de, _)| *de)
        .chain(suya.last().map(|(de, _)| de + SIN_FINAL))
        .collect();
    suya.into_iter()
        .zip(finales)
        .map(|((de, t), a)| Frase {
            de,
            a,
            texto: t.trim().to_owned(),
        })
        .collect()
}

/// Cómo cuenta el tiempo un TTML.
struct Reloj {
    cuadros: f64,
    marcas: f64,
}

impl Reloj {
    /// «00:01:02.5», «00:01:02:12» con cuadros, «62.5s», «1500ms», «90t».
    fn leer(&self, dicho: &str) -> Option<u64> {
        let dicho = dicho.trim();
        if dicho.matches(':').count() == 3 {
            let (hasta, cuadros) = dicho.rsplit_once(':')?;
            let cuadros = cuadros.parse::<f64>().ok().filter(|n| n.is_finite())?;
            return momento(hasta)?.checked_add((cuadros.max(0.0) * 1000.0 / self.cuadros) as u64);
        }
        if dicho.contains(':') {
            return momento(dicho);
        }
        let corte = dicho.find(|c: char| c.is_ascii_alphabetic())?;
        let (n, unidad) = dicho.split_at(corte);
        let n = n
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite() && *n >= 0.0)?;
        let segundos = match unidad {
            "h" => n * 3600.0,
            "m" => n * 60.0,
            "s" => n,
            "ms" => n / 1000.0,
            "f" => n / self.cuadros,
            "t" => n / self.marcas,
            _ => return None,
        };
        Some((segundos * 1000.0).round() as u64)
    }
}

fn de_ttml(contenido: &str) -> Vec<Frase> {
    let mut reloj = Reloj {
        cuadros: 30.0,
        marcas: 1.0,
    };
    let mut frases: Vec<Frase> = Vec::new();
    let mut dentro = false;
    for pieza in Piezas::de(contenido) {
        match pieza {
            Pieza::Abre {
                nombre,
                atributos,
                sola,
            } => match &*nombre {
                "tt" => {
                    let numero = |cual: &str| {
                        let n = atributo(atributos, cual)?.trim().parse::<f64>().ok()?;
                        (n.is_finite() && n > 0.0).then_some(n)
                    };
                    reloj.cuadros = numero("frameRate").unwrap_or(reloj.cuadros);
                    if let Some(m) = atributo(atributos, "frameRateMultiplier") {
                        let mut n = m.split_whitespace().filter_map(|n| n.parse::<f64>().ok());
                        if let (Some(a), Some(b)) = (n.next(), n.next())
                            && a > 0.0
                            && b > 0.0
                        {
                            reloj.cuadros *= a / b;
                        }
                    }
                    reloj.marcas = numero("tickRate").unwrap_or(reloj.marcas);
                }
                "p" if !sola => {
                    let hora = |cual: &str| reloj.leer(&atributo(atributos, cual)?);
                    let Some(de) = hora("begin") else { continue };
                    let a = hora("end").or_else(|| de.checked_add(hora("dur")?));
                    if frases.len() >= MAX_FRASES {
                        break;
                    }
                    frases.push(Frase {
                        de,
                        a: a.unwrap_or(de + SIN_FINAL),
                        texto: String::new(),
                    });
                    dentro = true;
                }
                "br" if dentro => {
                    if let Some(f) = frases.last_mut() {
                        otro_renglon(&mut f.texto);
                    }
                }
                _ => {}
            },
            Pieza::Letras(t) | Pieza::Tal(t) if dentro => {
                if let Some(f) = frases.last_mut() {
                    decir(t, &mut f.texto);
                }
            }
            Pieza::Cierra(nombre) if nombre == "p" => dentro = false,
            _ => {}
        }
    }
    for f in &mut frases {
        f.texto = f.texto.trim().to_owned();
    }
    frases
}

/// «<p t="1200" d="3000">» en milésimas; en los antiguos, «<text start="1.2" dur="3">» en segundos.
fn de_youtube(contenido: &str) -> Vec<Frase> {
    let mut frases: Vec<Frase> = Vec::new();
    let mut dentro = false;
    for pieza in Piezas::de(contenido) {
        match pieza {
            Pieza::Abre {
                nombre, atributos, ..
            } if nombre == "p" || nombre == "text" => {
                let milesimas = |cual: &str, veces: f64| {
                    let n = atributo(atributos, cual)?.trim().parse::<f64>().ok()?;
                    (n.is_finite() && n >= 0.0).then_some((n * veces).round() as u64)
                };
                let (de, dura) = if nombre == "p" {
                    (milesimas("t", 1.0), milesimas("d", 1.0))
                } else {
                    (milesimas("start", 1000.0), milesimas("dur", 1000.0))
                };
                let Some(de) = de else { continue };
                if frases.len() >= MAX_FRASES {
                    break;
                }
                frases.push(Frase {
                    de,
                    a: de.saturating_add(dura.unwrap_or(SIN_FINAL)),
                    texto: String::new(),
                });
                dentro = true;
            }
            Pieza::Letras(t) | Pieza::Tal(t) if dentro => {
                if let Some(f) = frases.last_mut() {
                    // Aquí los saltos sí son renglones.
                    for (i, renglon) in t.split('\n').enumerate() {
                        if i > 0 {
                            otro_renglon(&mut f.texto);
                        }
                        decir(renglon, &mut f.texto);
                    }
                }
            }
            Pieza::Cierra(nombre) if nombre == "p" || nombre == "text" => dentro = false,
            _ => {}
        }
    }
    // Los automáticos se pisan: cada frase sigue en pantalla mientras empieza la siguiente.
    for i in 1..frases.len() {
        let siguiente = frases[i].de;
        let f = &mut frases[i - 1];
        if f.a > siguiente && siguiente > f.de {
            f.a = siguiente;
        }
    }
    for f in &mut frases {
        f.texto = f.texto.trim().to_owned();
    }
    frases
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn se_entienden_los_cuatro() {
        let srt =
            leer("1\n00:01:02,345 --> 00:01:04,000 X1:3\n<i>Hola</i> &amp; adiós\nya\n\n2\nmal\n")
                .expect("srt");
        assert_eq!(srt.frases.len(), 1);
        assert_eq!((srt.frases[0].de, srt.frases[0].a), (62_345, 64_000));
        assert_eq!(srt.frases[0].texto, "Hola & adiós\nya");
        let vtt = leer("WEBVTT\n\n00:02.5 --> 00:03.000 align:start\nUno\n").expect("vtt");
        assert_eq!(vtt.frases[0].de, 2500);
        let ass = leer(
            "[Script Info]\n[Events]\nFormat: Layer, Start, End, Style, Text\n\
             Dialogue: 0,0:00:01.50,0:00:02.00,Normal,{\\i1}Hola, tú\\Notra\n",
        )
        .expect("ass");
        assert_eq!(
            (ass.frases[0].de, ass.frases[0].texto.as_str()),
            (1500, "Hola, tú\notra")
        );
        let sub = leer("{1}{1}25.000\n{25}{50}{y:i}Hola|tú\n").expect("sub");
        assert_eq!(
            (sub.frases[0].de, sub.frases[0].texto.as_str()),
            (1000, "Hola\ntú")
        );
        assert!(leer("99999999999999:99:99,9 --> x\nHola").is_none());
        assert!(leer("nada").is_none());
    }

    /// De cada frase: cuándo empieza, cuándo acaba y qué dice.
    fn dichas(contenido: &str) -> (String, Vec<(u64, u64, String)>) {
        let s = leer(contenido).expect("se entiende");
        let frases = s.frases.into_iter().map(|f| (f.de, f.a, f.texto));
        (s.formato, frases.collect())
    }

    #[test]
    fn se_entienden_los_de_otros_programas() {
        let f = |de, a, t: &str| (de, a, t.to_owned());
        let (formato, hay) =
            dichas("[0][12]Foo|bar\n[41][] /en cursiva|\\negrita\n[84][128] hola\n");
        assert_eq!(formato, "MPL2");
        assert_eq!(
            hay,
            [
                f(0, 1200, "Foo\nbar"),
                f(4100, 8400, "en cursiva\nnegrita"),
                f(8400, 12_800, "hola"),
            ]
        );
        let (_, hay) = dichas(
            "[INFORMATION]\n[TITLE] x\n[COLF]&HFFFFFF,[SIZE]12\n00:01:00.10,00:02:00.20\nHola.\nMundo\n\n\
             00:02:00.30,00:03:00.40\n[br]uno[br]dos\n",
        );
        assert_eq!(hay[0], f(60_100, 120_200, "Hola.\nMundo"));
        assert_eq!(hay[1].2, "uno\ndos");
        let (_, hay) = dichas("0:00:01.000,0:00:02.500\nDe YouTube\n");
        assert_eq!(hay, [f(1000, 2500, "De YouTube")]);

        let (formato, hay) = dichas(
            "<SAMI><HEAD><STYLE TYPE=\"text/css\"><!-- P {x} .ES {Name:E;} --></STYLE></HEAD><BODY>\n\
             <SYNC Start=1000><P Class=ES ID=Source>Ana\n<P Class=ES>\n<br>Hola &amp;<br><i>adi&oacute;s</i>\n\
             <P Class=EN>Hi\n<SYNC Start=2500><P Class=ES>&nbsp;\n<SYNC Start=4000><P Class=ES>Otra</BODY></SAMI>",
        );
        assert_eq!(formato, "SAMI");
        assert_eq!(hay, [f(1000, 2500, "Hola &\nadiós"), f(4000, 8000, "Otra")]);

        let (formato, hay) = dichas(
            "<?xml version=\"1.0\"?><tt:tt xmlns:tt=\"http://www.w3.org/ns/ttml\" ttp:frameRate=\"25\" ttp:tickRate=\"1000\">\
             <tt:head/><tt:body><tt:div><tt:p begin=\"00:00:01:05\" end=\"2.5s\">Uno<tt:br/>\n  <tt:span>dos</tt:span></tt:p>\
             <tt:p begin=\"3000t\" dur=\"500ms\">Tres</tt:p></tt:div></tt:body></tt:tt>",
        );
        assert_eq!(formato, "TTML");
        assert_eq!(hay, [f(1200, 2500, "Uno\ndos"), f(3000, 3500, "Tres")]);

        let (_, hay) = dichas(
            "<timedtext format=\"3\"><body><p t=\"100\" d=\"4000\" w=\"1\"><s>Hola</s><s t=\"300\"> a todos</s></p>\
             <p t=\"1900\" d=\"10\" a=\"1\">\n</p><p t=\"2000\" d=\"1500\">Sigue\nasí</p></body></timedtext>",
        );
        assert_eq!(
            hay,
            [f(100, 1900, "Hola a todos"), f(2000, 3500, "Sigue\nasí")]
        );
        let (_, hay) = dichas(
            "<transcript><text start=\"1.5\" dur=\"2\">Es &amp;quot;eso&amp;quot;</text></transcript>",
        );
        assert_eq!((hay[0].0, hay[0].1), (1500, 3500));
        // El de RealPlayer se llama igual y es otra cosa.
        assert!(leer("<smil><body><par><text src=\"a.rt\"/>hola</par></body></smil>").is_none());
    }

    #[test]
    fn lo_que_sale_en_srt_se_vuelve_a_leer_igual() {
        let suyo = "[0][12]Foo|bar\n[36000][36010]Una hora\n";
        let srt = a_srt(suyo).expect("srt");
        assert!(
            srt.contains("\n01:00:00,000 --> 01:00:01,000\nUna hora\n"),
            "{srt}"
        );
        assert_eq!(
            leer(&srt).expect("srt").frases,
            leer(suyo).expect("mpl2").frases
        );
        assert_eq!(a_srt("una carta"), None);
    }
}
