//! Lo que quiere decir cada sujeto, para los títulos que el léxico no entiende: quien tenga un modelo de
//! significado los compara y elige.

use std::sync::LazyLock;

use crate::sujetos;

/// Un sujeto y lo que quiere decir.
#[derive(Clone, Copy, Debug)]
pub struct Significado {
    /// Por el que se le conoce.
    pub sujeto: &'static str,
    /// Todos los que dicen lo mismo, separados por «|»: cada obra se queda con uno.
    cuales: &'static str,
    pub que: &'static str,
    /// Lo que se parece a un título cualquiera. Lo mide `scripts/significados.py`.
    pub corriente: f32,
}

impl Significado {
    /// El que le toca a una obra.
    pub(crate) fn para(&self, semilla: u64) -> &'static str {
        let hay = self.cuales.split('|').count() as u64;
        let cual = (semilla >> 17) % hay.max(1);
        self.cuales
            .split('|')
            .nth(cual as usize)
            .unwrap_or(self.sujeto)
    }
}

/// Lo que tiene que pasar de lo corriente para darlo por bueno: con menos, el título se queda en su oleaje, que es
/// peor un dibujo equivocado que uno neutro. Y la ventaja sobre el segundo: con menos, salen los dos.
const BASTA: f32 = 0.085;
const VENTAJA: f32 = 0.012;

static SIGNIFICADOS: LazyLock<Vec<Significado>> = LazyLock::new(|| {
    leer(include_str!("../datos/significados.txt")).expect("se comprueban en las pruebas")
});

fn leer(texto: &'static str) -> Result<Vec<Significado>, String> {
    texto
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let mal = || format!("no se entiende «{l}»");
            let (quien, que) = l.split_once(": ").ok_or_else(mal)?;
            let (cuales, corriente) = quien.split_once(' ').ok_or_else(mal)?;
            if cuales.split('|').any(|s| sujetos::conocido(s).is_none()) {
                return Err(mal());
            }
            Ok(Significado {
                sujeto: cuales.split('|').next().unwrap_or(cuales),
                cuales,
                que,
                corriente: corriente.parse().map_err(|_| mal())?,
            })
        })
        .collect()
}

/// Todos los que hay.
pub fn significados() -> &'static [Significado] {
    &SIGNIFICADOS
}

/// Lo que se elige con lo que se parece un título a los significados: quién sale y, si el segundo está igual de
/// cerca, quién le acompaña. `pasa` es lo que pasa de lo corriente y `ventaja`, lo que le saca al segundo.
#[must_use]
pub fn elegir(
    [primero, segundo]: [usize; 2],
    pasa: f32,
    ventaja: f32,
) -> Option<(&'static str, Option<&'static str>)> {
    let de = |i: usize| Some(significados().get(i)?.sujeto);
    if pasa < BASTA {
        return None;
    }
    let otro = de(segundo).filter(|_| ventaja < VENTAJA);
    Some((de(primero)?, otro))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn si_dos_estan_igual_de_cerca_salen_los_dos() {
        let [a, b] = [0, 1].map(|i| significados()[i].sujeto);
        assert_eq!(elegir([0, 1], 0.2, 0.1), Some((a, None)));
        assert_eq!(elegir([0, 1], 0.2, 0.001), Some((a, Some(b))));
        assert_eq!(elegir([0, 1], 0.01, 0.001), None);
    }

    #[test]
    fn los_significados_se_leen_y_no_se_repiten() {
        let hay = leer(include_str!("../datos/significados.txt")).unwrap();
        assert!(hay.len() > 100);
        for (i, s) in hay.iter().enumerate() {
            assert!((0.0..1.0).contains(&s.corriente), "{s:?}");
            assert!(
                hay[..i].iter().all(|o| o.sujeto != s.sujeto),
                "{s:?} está dos veces"
            );
        }
        assert!(leer("faro: sin medir").is_err());
    }
}
