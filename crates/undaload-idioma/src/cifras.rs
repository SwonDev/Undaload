//! Lo que cambia de un idioma a otro al escribir cifras y listas.

use crate::{Idioma, actual};

/// Una cifra escrita a la inglesa («1,204.5»), con la coma y el punto de este idioma: «1.204,5» en español.
#[must_use]
pub fn con_su_coma(cifra: &str) -> String {
    if actual() == Idioma::Espanol {
        al_reves(cifra)
    } else {
        cifra.to_owned()
    }
}

/// Cambia comas por puntos y puntos por comas.
pub(crate) fn al_reves(cifra: &str) -> String {
    cifra
        .chars()
        .map(|c| match c {
            '.' => ',',
            ',' => '.',
            otro => otro,
        })
        .collect()
}

/// Un texto que no ha escrito la app, con los tamaños y las velocidades como los escribe ella: «4,6 GB» en español y «4.6 GB» en lo
/// demás. Solo si llevan su unidad: «macOS 15.2» y «Blender 4.6» se quedan como están.
#[must_use]
pub fn con_sus_medidas(texto: &str) -> String {
    let coma = matches!(actual(), Idioma::Espanol | Idioma::Marcas);
    medidas_con(texto, if coma { ',' } else { '.' })
}

fn medidas_con(texto: &str, separa: char) -> String {
    const UNIDADES: [&str; 13] = [
        "KB",
        "kB",
        "MB",
        "GB",
        "TB",
        "KiB",
        "MiB",
        "GiB",
        "TiB",
        "megas",
        "gigas",
        "teras",
        "gigabytes",
    ];
    let es_medida = |i: usize| {
        let (antes, despues) = (&texto[..i], &texto[i + 1..]);
        let entero = antes.trim_end_matches(|c: char| c.is_ascii_digit());
        // «1.2.3 GB» y «v4.6 GB» no son una cantidad.
        let suelto = entero.len() < antes.len()
            && !entero.ends_with(|c: char| c.is_alphanumeric() || matches!(c, '.' | ',' | '_'));
        let resto = despues.trim_start_matches(|c: char| c.is_ascii_digit());
        // Con tres cifras, el punto es el de los miles.
        let decimales = despues.len() - resto.len();
        let resto = resto
            .strip_prefix([' ', '\u{a0}', '\u{202f}'])
            .unwrap_or(resto);
        suelto
            && (1..=2).contains(&decimales)
            && UNIDADES.iter().any(|u| {
                resto
                    .strip_prefix(u)
                    .is_some_and(|sigue| !sigue.starts_with(|c: char| c.is_ascii_alphanumeric()))
            })
    };
    texto
        .char_indices()
        .map(|(i, c)| match c {
            '.' | ',' if es_medida(i) => separa,
            _ => c,
        })
        .collect()
}

/// «Uno, dos y tres». La `y` la elige quien llama, que en español a veces es «e».
#[must_use]
pub fn enumerar(cosas: &[&str], y: &str) -> String {
    let (coma, union) = match actual() {
        Idioma::Espanol | Idioma::Marcas => (", ", format!(" {y} ")),
        Idioma::Ingles => (", ", " and ".to_owned()),
        Idioma::Chino => ("、", "和".to_owned()),
    };
    match cosas {
        [] => String::new(),
        [una] => (*una).to_owned(),
        [varias @ .., ultima] => format!("{}{union}{ultima}", varias.join(coma)),
    }
}

const MESES: [&str; 12] = [
    "Enero",
    "Febrero",
    "Marzo",
    "Abril",
    "Mayo",
    "Junio",
    "Julio",
    "Agosto",
    "Septiembre",
    "Octubre",
    "Noviembre",
    "Diciembre",
];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// Un mes de una tabla, por su número. Fuera de 1 a 12, el primero o el último.
fn uno(meses: &[&'static str; 12], mes: usize) -> &'static str {
    meses[mes.clamp(1, 12) - 1]
}

/// «Marzo», «March», «3月».
#[must_use]
pub fn nombre_del_mes(mes: usize) -> String {
    match actual() {
        Idioma::Espanol | Idioma::Marcas => uno(&MESES, mes).to_owned(),
        Idioma::Ingles => uno(&MONTHS, mes).to_owned(),
        Idioma::Chino => format!("{mes}月"),
    }
}

/// «12 mar», «Mar 12», «3月12日». El mes va de 1 a 12.
#[must_use]
pub fn dia(mes: usize, dia: i64) -> String {
    match actual() {
        // Los dos se quedan en tres letras.
        Idioma::Espanol | Idioma::Marcas => {
            format!("{dia} {}", uno(&MESES, mes)[..3].to_lowercase())
        }
        Idioma::Ingles => format!("{} {dia}", &uno(&MONTHS, mes)[..3]),
        Idioma::Chino => format!("{mes}月{dia}日"),
    }
}

/// «12 mar 2026», «Mar 12, 2026», «2026/3/12».
#[must_use]
pub fn fecha(ano: i64, mes: usize, numero: i64) -> String {
    let dia = dia(mes, numero);
    match actual() {
        Idioma::Espanol | Idioma::Marcas => format!("{dia} {ano}"),
        Idioma::Ingles => format!("{dia}, {ano}"),
        // La corta de macOS: la larga no cabe en las columnas de fechas.
        Idioma::Chino => format!("{ano}/{mes}/{numero}"),
    }
}

/// «Marzo de 2026», «March 2026», «2026年3月».
#[must_use]
pub fn mes(ano: i64, mes: usize) -> String {
    match actual() {
        Idioma::Espanol | Idioma::Marcas => format!("{} de {ano}", uno(&MESES, mes)),
        Idioma::Ingles => format!("{} {ano}", uno(&MONTHS, mes)),
        Idioma::Chino => format!("{ano}年{mes}月"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_que_escribe_otro_lleva_la_coma_de_la_app() {
        for (dicho, en_espanol) in [
            (
                "Tienes cuatro, 12.6 GB en total.",
                "Tienes cuatro, 12,6 GB en total.",
            ),
            (
                "La mayor (4.6GB) y otra de 3.25 GB, a 1.5 MB/s.",
                "La mayor (4,6GB) y otra de 3,25 GB, a 1,5 MB/s.",
            ),
            ("Son 2,1 GB y 700 MB", "Son 2,1 GB y 700 MB"),
            ("Unos 4.6 gigas", "Unos 4,6 gigas"),
            ("Ocupa 1.200 MB", "Ocupa 1.200 MB"),
            ("Blender 4.6, con macOS 15.2", "Blender 4.6, con macOS 15.2"),
            (
                "faro-v4.6 GB, 1.2.3 GB, 4.6 GBA",
                "faro-v4.6 GB, 1.2.3 GB, 4.6 GBA",
            ),
            ("共 12.6 GB。", "共 12,6 GB。"),
            ("12.6 GB的", "12,6 GB的"),
            ("", ""),
        ] {
            assert_eq!(medidas_con(dicho, ','), en_espanol);
        }
        assert_eq!(
            medidas_con("It takes 4,6 GB, 1,200 MB", '.'),
            "It takes 4.6 GB, 1,200 MB"
        );
    }
}
