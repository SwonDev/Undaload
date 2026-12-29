//! Los juegos de Windows que consta que alguien ha probado con Mast, y cómo de lejos llegaron. De los demás no se dice
//! nada: que no estén no quiere decir que no vayan.

use std::sync::OnceLock;

const TABLA: &str = include_str!("probados.txt");

/// Hasta dónde llegó.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Llego {
    /// Una persona lo ha jugado.
    Va,
    /// Se abre y pinta. Nadie lo ha jugado.
    Empieza,
    No,
    /// Solo a solas y sin conexión, sin su protección contra trampas.
    SinConexion,
    /// Su protección no puede cargar aquí.
    Proteccion,
}

/// Quién lo dice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quien {
    /// Los autores de Mast.
    Mast,
    /// Nosotros.
    Aqui,
}

/// Lo que consta de uno.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Probado {
    pub titulo: &'static str,
    pub llego: Llego,
    /// La memoria que pide, en gigabytes.
    pub memoria: Option<u32>,
    pub quien: Quien,
}

fn todos() -> &'static [(String, Probado)] {
    static TODOS: OnceLock<Vec<(String, Probado)>> = OnceLock::new();
    TODOS.get_or_init(|| {
        TABLA
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(|l| {
                leer(l).unwrap_or_else(|| panic!("una línea de probados.txt no se entiende: {l}"))
            })
            .collect()
    })
}

fn leer(linea: &'static str) -> Option<(String, Probado)> {
    let mut partes = linea.split(';').map(str::trim);
    let titulo = partes.next()?;
    let llego = match partes.next()? {
        "va" => Llego::Va,
        "empieza" => Llego::Empieza,
        "no" => Llego::No,
        "sin-conexion" => Llego::SinConexion,
        "proteccion" => Llego::Proteccion,
        _ => return None,
    };
    let memoria = match partes.next()? {
        "" => None,
        n => Some(n.parse().ok()?),
    };
    let quien = match partes.next()? {
        "mast" => Quien::Mast,
        "aqui" => Quien::Aqui,
        _ => return None,
    };
    let suyo = Probado {
        titulo,
        llego,
        memoria,
        quien,
    };
    Some((llano(titulo), suyo))
}

/// Un título sin lo que cambia de una web a otra. «DOOM» a secas y «DOOM Eternal» siguen siendo dos.
pub(super) fn llano(titulo: &str) -> String {
    titulo
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            'á' | 'à' | 'ä' => Some('a'),
            'é' | 'è' | 'ë' => Some('e'),
            'í' | 'ì' | 'ï' => Some('i'),
            'ó' | 'ò' | 'ö' => Some('o'),
            'ú' | 'ù' | 'ü' => Some('u'),
            c if c.is_alphanumeric() => Some(c),
            '\'' | '’' | '™' | '®' | '.' => None,
            _ => Some(' '),
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Lo que consta de un juego con ese título, entero.
#[must_use]
pub fn de(titulo: &str) -> Option<Probado> {
    let buscado = llano(titulo);
    todos().iter().find(|(t, _)| *t == buscado).map(|(_, p)| *p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_se_dice_del_mismo_juego() {
        assert_eq!(
            de("Subnautica 2").map(|p| (p.llego, p.memoria)),
            Some((Llego::Va, Some(12)))
        );
        assert_eq!(de("mirrors edge™").map(|p| p.titulo), Some("Mirror's Edge"));
        assert_eq!(de("God of War: Ragnarok").map(|p| p.llego), Some(Llego::Va));
        assert_eq!(de("Portal with RTX").map(|p| p.llego), Some(Llego::No));
        for otro in ["Subnautica", "DOOM", "Portal", "Mirror's Edge Catalyst", ""] {
            assert_eq!(de(otro), None, "{otro}");
        }
        // De lo nuestro no se dice que vaya: se ha visto abierto, y ya.
        assert!(
            todos()
                .iter()
                .all(|(_, p)| p.quien == Quien::Mast || p.llego == Llego::Empieza)
        );
    }
}
