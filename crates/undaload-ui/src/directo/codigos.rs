//! Cómo nombra el modelo cada fila y cada descarga. No son números: «la primera» es el primer renglón de lo último que se ha enseñado, y no
//! la fila con la que empezó la charla.

const LETRAS: [char; 16] = [
    'b', 'c', 'd', 'f', 'g', 'h', 'j', 'k', 'm', 'n', 'p', 'r', 's', 't', 'v', 'z',
];

/// La fila número `n`, desde uno: «kz». A partir de la 240, con una cifra detrás.
pub(crate) fn de_fila(n: usize) -> String {
    const HAY: usize = 16 * 15;
    let i = n.saturating_sub(1);
    let a = (i * 101 + 7) % HAY;
    let (una, otra) = (a / 15, a % 15);
    // Nunca dos iguales.
    let otra = if otra >= una { otra + 1 } else { otra };
    let vuelta = i / HAY;
    let cifra = if vuelta == 0 {
        String::new()
    } else {
        (vuelta + 1).to_string()
    };
    format!("{}{}{cifra}", LETRAS[una], LETRAS[otra])
}

/// La descarga número `n`, desde uno: con tres letras.
pub(crate) fn de_descarga(n: usize) -> String {
    let a = (n.saturating_sub(1) * 1_609 + 531) % 4_096;
    [a / 256, a / 16 % 16, a % 16]
        .map(|i| LETRAS[i])
        .iter()
        .collect()
}

/// Qué número tiene, de los `hay` que se han dado.
pub(crate) fn leer(escrito: &str, hay: usize, codigo: fn(usize) -> String) -> Option<usize> {
    let limpio = escrito.trim().trim_matches(['[', ']', '#']);
    (1..=hay).find(|n| limpio.eq_ignore_ascii_case(&codigo(*n)))
}

/// El renglón de una fila con su código en lugar de su número, y el puesto que tiene en lo que se enseña.
pub(crate) fn renglon(fila: &str, codigo: &str, puesto: Option<usize>) -> String {
    let resto = fila.split_once(" · ").map_or(fila, |(_, resto)| resto);
    let puesto = puesto.map(|n| format!("{n}. ")).unwrap_or_default();
    format!("{puesto}[{codigo}] {resto}")
}

/// Lo que ha dicho sin los códigos que se le hayan escapado: son para él. Solo se quitan los que se han dado.
pub(crate) fn sin_ellos(dice: &str, filas: usize, descargas: usize) -> String {
    let mut sale = String::with_capacity(dice.len());
    let mut resto = dice;
    while let Some((antes, dentro)) = resto.split_once('[') {
        sale.push_str(antes);
        let suyo = dentro.split_once(']').filter(|(c, _)| {
            let corto = (2..=4).contains(&c.len());
            corto
                && (leer(c, filas, de_fila).is_some() || leer(c, descargas, de_descarga).is_some())
        });
        if let Some((_, detras)) = suyo {
            // «la copia [pm] que…» se queda en «la copia que…», y no con dos espacios.
            if sale.ends_with(' ') || sale.is_empty() {
                resto = detras.strip_prefix(' ').unwrap_or(detras);
                if resto.starts_with(['.', ',', ';', ':', ')']) || resto.is_empty() {
                    sale.truncate(sale.trim_end_matches(' ').len());
                }
            } else {
                resto = detras;
            }
        } else {
            sale.push('[');
            resto = dentro;
        }
    }
    sale.push_str(resto);
    sale
}

#[cfg(test)]
mod pruebas {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn los_codigos_no_se_ensenan() {
        let (fila, baja) = (de_fila(3), de_descarga(1));
        let sin = |t: &str| sin_ellos(t, 5, 2);
        assert_eq!(
            sin(&format!("La copia [{fila}] que bajé.")),
            "La copia que bajé."
        );
        assert_eq!(sin(&format!("Es esta [{fila}].")), "Es esta.");
        assert_eq!(sin(&format!("[{baja}] va al 13 %")), "va al 13 %");
        for t in [
            "[sic] tal cual",
            "un [corchete",
            "vale [1] y [zzzz]",
            "",
            "这是[注]",
        ] {
            assert_eq!(sin(t), t);
        }
    }

    #[test]
    fn cada_una_tiene_el_suyo_y_se_vuelve_a_leer() {
        for codigo in [de_fila as fn(usize) -> String, de_descarga] {
            let todos: HashSet<String> = (1..=600).map(codigo).collect();
            assert_eq!(todos.len(), 600);
            for n in [1, 2, 239, 240, 241, 600] {
                assert_eq!(leer(&format!("[{}]", codigo(n)), 600, codigo), Some(n));
            }
        }
        assert_eq!(leer("la primera", 600, de_fila), None);
        assert_eq!(
            renglon("r3 · Up · 2009", "kz", Some(2)),
            "2. [kz] Up · 2009"
        );
    }
}
