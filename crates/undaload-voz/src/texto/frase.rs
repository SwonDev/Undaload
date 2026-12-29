//! De un texto a su primera frase, palabra a palabra. Sirve para los tres idiomas.

use crate::{Final, Frase, Leida, Pausa};

/// Con menos sílabas que estas, una frase no se queda sola: «¡Hola!» sigue con lo que venga.
pub(crate) const CORTA: usize = 3;

/// Lo que corta un signo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Corte {
    /// Acaba la frase.
    Fin(Final),
    /// Se coge aire.
    Coma,
}

/// Qué corta ese signo, según lo que lleve detrás. El punto de «1.080» o de «peli.mkv» no acaba nada.
pub(crate) fn corte(c: char, detras: Option<char>) -> Option<Corte> {
    Some(match c {
        '?' | '？' => Corte::Fin(Final::Pregunta),
        '!' | '！' => Corte::Fin(Final::Exclama),
        '…' => Corte::Fin(Final::Sigue),
        '.' if detras == Some('.') => Corte::Fin(Final::Sigue),
        '.' if detras.is_none_or(|s| !s.is_alphanumeric()) => Corte::Fin(Final::Cuenta),
        '。' | '\n' => Corte::Fin(Final::Cuenta),
        ',' | ';' | ':' | '(' | ')' | '—' | '–' | '，' | '；' | '：' | '、' | '（' | '）' => {
            Corte::Coma
        }
        _ => return None,
    })
}

/// Recorre el texto hasta donde acaba la primera frase. `cifras` son los nombres del 0 al 9 y `palabra` saca las
/// sílabas de una en minúsculas.
pub(crate) fn primera_frase(
    texto: &str,
    cifras: &[&str; 10],
    palabra: fn(&str) -> Vec<Leida>,
) -> Option<Frase> {
    let mut silabas: Vec<Leida> = Vec::new();
    let mut letras = String::new();
    let mut acaba = Final::Cuenta;
    let mut signos = texto.char_indices().peekable();
    // Dónde empieza la palabra que se está leyendo, y dónde acaba cada sílaba.
    let (mut empieza, mut hasta) = (0, Vec::new());
    let cerrar = |letras: &mut String,
                  silabas: &mut Vec<Leida>,
                  hasta: &mut Vec<usize>,
                  escrita: &str,
                  empieza: usize| {
        let nuevas = palabra(letras);
        letras.clear();
        hasta.extend(repartir(escrita, nuevas.len()).map(|n| empieza + n));
        silabas.extend(nuevas);
        if let Some(ultima) = silabas.last_mut()
            && ultima.despues == Pausa::Ninguna
        {
            ultima.despues = Pausa::Palabra;
        }
    };
    while let Some((i, c)) = signos.next() {
        let sigue = i + c.len_utf8();
        // El apóstrofo es parte de la palabra: «don't».
        if c.is_alphabetic() || (matches!(c, '\'' | '’') && !letras.is_empty()) {
            if letras.is_empty() {
                empieza = i;
            }
            letras.extend(c.to_lowercase());
            acaba = Final::Cuenta;
            continue;
        }
        if !letras.is_empty() {
            cerrar(
                &mut letras,
                &mut silabas,
                &mut hasta,
                &texto[empieza..i],
                empieza,
            );
        }
        if let Some(cifra) = c.to_digit(10) {
            // Las cifras se leen una a una: es un parloteo, y «12» suena a dos palabras cortas.
            letras.push_str(cifras[cifra as usize]);
            cerrar(&mut letras, &mut silabas, &mut hasta, &texto[i..sigue], i);
            acaba = Final::Cuenta;
            continue;
        }
        // El signo pegado a una palabra sale con ella.
        if !c.is_whitespace()
            && let Some(ultima) = hasta.last_mut().filter(|h| **h == i)
        {
            *ultima = sigue;
        }
        let llevo = silabas.len();
        let Some(ultima) = silabas.last_mut() else {
            continue;
        };
        match corte(c, signos.peek().map(|&(_, c)| c)) {
            Some(Corte::Fin(fin)) => {
                acaba = fin;
                if llevo >= CORTA {
                    break;
                }
                ultima.despues = Pausa::Coma;
            }
            Some(Corte::Coma) => {
                // Si no viene nada más, se queda en el aire. Cerrar un paréntesis no deja nada a medias.
                if !matches!(c, ')' | '）') {
                    acaba = Final::Sigue;
                }
                ultima.despues = Pausa::Coma;
            }
            None => {}
        }
    }
    if !letras.is_empty() {
        cerrar(
            &mut letras,
            &mut silabas,
            &mut hasta,
            &texto[empieza..],
            empieza,
        );
    }
    silabas.last_mut()?.despues = Pausa::Palabra;
    Some(Frase {
        silabas,
        hasta,
        acaba,
    })
}

/// Dónde acaba cada sílaba dentro de su palabra, a partes iguales: por letras, que es como salen.
pub(super) fn repartir(escrita: &str, cuantas: usize) -> impl Iterator<Item = usize> {
    let letras = escrita.chars().count();
    (1..=cuantas).map(move |n| {
        let hasta = letras * n / cuantas;
        escrita
            .char_indices()
            .nth(hasta)
            .map_or(escrita.len(), |(i, _)| i)
    })
}
