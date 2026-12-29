//! Lo que se va a oír, sílaba a sílaba y con los tiempos de la voz: para que la letra y la boca vayan con ella.

use crate::canto::{Nota, entonar};
use crate::{Animo, Frase, Idioma, Pausa, perla};

/// Una sílaba de lo que se dice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Silaba {
    /// El octeto del texto donde acaba, con el signo que lleve pegado.
    pub hasta: usize,
    /// Cuándo empieza, en segundos desde que empieza a sonar el trozo.
    pub cuando: f32,
    pub dura: f32,
    /// Qué boca pone: a, e, i, o, u.
    pub vocal: char,
    /// Lleva el acento de su palabra.
    pub fuerte: bool,
    /// Detrás se coge aire.
    pub respira: bool,
    /// Es la última.
    pub acaba: bool,
}

/// Lo que se oye de ese texto si se dice con ese ánimo y esa semilla, sin pasar de esos segundos.
#[must_use]
pub fn guion(texto: &str, idioma: Idioma, animo: Animo, semilla: u64, tope: f32) -> Vec<Silaba> {
    Frase::leer(texto, idioma).map_or_else(Vec::new, |frase| {
        let notas = entonar(&frase, &perla::CARACTER, animo, semilla, tope);
        de_las_notas(&frase, &notas, idioma)
    })
}

pub(crate) fn de_las_notas(frase: &Frase, notas: &[Nota], idioma: Idioma) -> Vec<Silaba> {
    let ultima = notas.len().saturating_sub(1);
    let silabas = notas.iter().zip(&frase.hasta).enumerate();
    silabas
        .map(|(i, (nota, &hasta))| Silaba {
            hasta,
            cuando: nota.cuando,
            dura: nota.dura,
            vocal: vocal(nota.silaba.nucleo, idioma),
            fuerte: nota.silaba.fuerte,
            respira: nota.silaba.despues == Pausa::Coma,
            acaba: i == ultima,
        })
        .collect()
}

/// La vocal que se ve en la boca. De un diptongo, la que manda.
fn vocal(nucleo: &str, idioma: Idioma) -> char {
    if idioma == Idioma::Ingles {
        return match nucleo {
            "iy" | "ih" => 'i',
            "eh" | "ey" | "er" => 'e',
            "ao" | "ow" | "oy" => 'o',
            "uw" => 'u',
            _ => 'a',
        };
    }
    let de = |cuales: &str| nucleo.chars().rfind(|c| cuales.contains(*c));
    match de("a").or_else(|| de("eo")).or_else(|| de("iuv")) {
        Some('v') => 'u',
        Some(c) => c,
        None => 'e',
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TOPE;

    fn leido(texto: &str, idioma: Idioma) -> Vec<(String, char)> {
        let mut desde = 0;
        guion(texto, idioma, Animo::Contenta, 3, TOPE)
            .iter()
            .map(|s| {
                let trozo = texto[desde..s.hasta].to_owned();
                desde = s.hasta;
                (trozo, s.vocal)
            })
            .collect()
    }

    fn junto(leido: &[(String, char)]) -> (String, String) {
        let letras: Vec<&str> = leido.iter().map(|(t, _)| t.as_str()).collect();
        (letras.join("|"), leido.iter().map(|(_, v)| *v).collect())
    }

    #[test]
    fn cada_silaba_sabe_donde_acaba_y_que_boca_pone() {
        for (texto, idioma, letras, bocas) in [
            (
                "¿La quieres ver? Dime.",
                Idioma::Espanol,
                "¿La| qui|eres| ver?",
                "aeee",
            ),
            ("Hay 2 copias.", Idioma::Espanol, "Hay| 2| cop|ias.", "aooa"),
            ("I found it.", Idioma::Ingles, "I| found| it.", "aai"),
            ("找到了三个。", Idioma::Chino, "找|到|了|三|个。", "aaeae"),
            (
                "Undine 找到了。",
                Idioma::Chino,
                "Un|di|ne| 找|到|了。",
                "uieaae",
            ),
        ] {
            let (l, b) = junto(&leido(texto, idioma));
            assert_eq!((l.as_str(), b.as_str()), (letras, bocas));
        }
    }

    #[test]
    fn va_en_orden_y_acaba_dentro_del_tope() {
        let texto = "He encontrado tres copias, y la mejor es la que más gente comparte de todas las que hay hoy.";
        for tope in [1.2, TOPE] {
            let g = guion(texto, Idioma::Espanol, Animo::Contenta, 9, tope);
            assert!(
                g.windows(2).all(|p| {
                    p[0].cuando < p[1].cuando && p[0].hasta <= p[1].hasta && !p[0].acaba
                })
            );
            let ultima = g.last().expect("algo dice");
            assert!(ultima.acaba && ultima.cuando + ultima.dura <= tope + 0.05);
            assert!(texto.is_char_boundary(ultima.hasta));
        }
        assert!(guion("…", Idioma::Espanol, Animo::Contenta, 9, TOPE).is_empty());
    }
}
