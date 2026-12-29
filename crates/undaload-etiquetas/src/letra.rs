//! Letras: el texto tal cual o con tiempos (LRC), que es como siguen a la canción.

use serde::{Deserialize, Serialize};

/// Versos de una letra: por encima no es una canción.
const MAX_VERSOS: usize = 5_000;
/// Letras que tiene un verso.
const MAX_VERSO: usize = 500;

/// Una línea.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Verso {
    /// Segundo en el que se canta, si se sabe.
    pub desde: Option<f64>,
    /// Lo que dice. Vacío, es un hueco sin voz.
    pub texto: String,
}

/// Una letra entera, en orden.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Letra(pub Vec<Verso>);

impl Letra {
    /// La lee, con tiempos o sin ellos. Si alguno los lleva, los que no se dejan fuera: son títulos y créditos.
    #[must_use]
    pub fn leer(texto: &str) -> Self {
        let mut versos = Vec::new();
        let mut sueltos = Vec::new();
        let mut desfase = 0.0;
        for linea in texto.lines() {
            if versos.len() + sueltos.len() >= MAX_VERSOS {
                break;
            }
            let linea = linea.trim_start_matches('\u{feff}').trim();
            let mut resto = linea;
            let mut tiempos = Vec::new();
            while let Some((dentro, detras)) =
                resto.strip_prefix('[').and_then(|r| r.split_once(']'))
            {
                if let Some(t) = tiempo(dentro) {
                    // Un verso que se repite lleva todos sus tiempos delante.
                    if tiempos.len() < 64 {
                        tiempos.push(t);
                    }
                } else if let Some(ms) = dentro.strip_prefix("offset:") {
                    let ms: f64 = ms.trim().parse().unwrap_or(0.0);
                    desfase = if ms.is_finite() { ms / 1000.0 } else { 0.0 };
                } else if !es_dato(dentro) {
                    // «[Estribillo]» es parte de la letra.
                    break;
                }
                resto = detras.trim_start();
            }
            let dicho = sin_palabras(resto);
            if tiempos.is_empty() {
                // Una línea que era solo un dato no es un verso en blanco.
                if resto.len() == linea.len() || !dicho.is_empty() {
                    sueltos.push(Verso {
                        desde: None,
                        texto: dicho,
                    });
                }
                continue;
            }
            versos.extend(tiempos.into_iter().map(|t| Verso {
                desde: Some(t),
                texto: dicho.clone(),
            }));
        }
        if versos.is_empty() {
            let lleno = |v: &Verso| !v.texto.is_empty();
            let fin = sueltos.iter().rposition(lleno).map_or(0, |i| i + 1);
            sueltos.truncate(fin);
            let principio = sueltos.iter().position(lleno).unwrap_or(0);
            sueltos.drain(..principio);
            return Self(sueltos);
        }
        versos.truncate(MAX_VERSOS);
        for v in &mut versos {
            // En positivo, la letra sale antes.
            v.desde = v.desde.map(|t| (t - desfase).max(0.0));
        }
        versos.sort_by(|a, b| a.desde.unwrap_or(0.0).total_cmp(&b.desde.unwrap_or(0.0)));
        Self(versos)
    }

    /// Sigue a la canción.
    #[must_use]
    pub fn con_tiempos(&self) -> bool {
        self.0.iter().any(|v| v.desde.is_some())
    }

    /// El verso que se canta en ese segundo.
    #[must_use]
    pub fn en(&self, segundo: f64) -> Option<usize> {
        if !self.con_tiempos() {
            return None;
        }
        self.0
            .partition_point(|v| v.desde.is_some_and(|d| d <= segundo))
            .checked_sub(1)
    }

    /// Cuándo cambia el verso, después de ese segundo.
    #[must_use]
    pub fn cambia(&self, segundo: f64) -> Option<f64> {
        self.0.iter().filter_map(|v| v.desde).find(|d| *d > segundo)
    }

    /// El texto sin caracteres raros y sin pasar de `tope`, con sus saltos de línea. Nada si queda vacío.
    #[must_use]
    pub fn acotar(texto: &str, tope: usize) -> Option<String> {
        let claro: String = texto
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .chars()
            .filter(|c| *c == '\n' || !c.is_control())
            .take(tope)
            .collect();
        let claro = claro.trim();
        (!claro.is_empty()).then(|| claro.to_owned())
    }
}

/// «03:12.48», «3:12» o «1:03:12.5».
fn tiempo(texto: &str) -> Option<f64> {
    let mut segundos = 0.0;
    let partes: Vec<&str> = texto.trim().split(':').collect();
    if !(2..=4).contains(&partes.len()) {
        return None;
    }
    // «mm:ss:cc», que también se ve.
    let centesimas =
        partes.len() == 4 || (partes.len() == 3 && partes[2].len() == 2 && partes[0].len() == 2);
    let (enteras, sueltas) = if centesimas {
        partes.split_at(partes.len() - 1)
    } else {
        (&partes[..], &partes[..0])
    };
    for parte in enteras {
        if parte.is_empty() || !parte.chars().all(|c| c.is_ascii_digit() || c == '.') {
            return None;
        }
        segundos = segundos * 60.0 + parte.parse::<f64>().ok()?;
    }
    if let Some(c) = sueltas.first() {
        segundos += c.parse::<f64>().ok()? / 100.0;
    }
    (segundos.is_finite() && segundos < 360_000.0).then_some(segundos)
}

/// «ar:», «ti:», «length:»: lo que un LRC dice de sí mismo.
fn es_dato(dentro: &str) -> bool {
    const DATOS: [&str; 10] = [
        "ar", "ti", "al", "au", "by", "re", "ve", "length", "la", "tool",
    ];
    dentro
        .split_once(':')
        .is_some_and(|(clave, _)| DATOS.contains(&clave.trim().to_ascii_lowercase().as_str()))
}

/// Quita los tiempos de cada palabra, «<00:12.30>», que aquí no se usan.
fn sin_palabras(texto: &str) -> String {
    let mut limpio = String::new();
    let mut resto = texto;
    while let Some((antes, detras)) = resto.split_once('<') {
        limpio.push_str(antes);
        match detras.split_once('>') {
            Some((dentro, sigue)) if tiempo(dentro).is_some() => resto = sigue,
            _ => {
                limpio.push('<');
                resto = detras;
            }
        }
    }
    limpio.push_str(resto);
    crate::limpio(&limpio, MAX_VERSO).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sigue_a_la_cancion_y_se_salta_los_datos() {
        let l = Letra::leer(
            "\u{feff}[ar:Nadie]\n[offset:+500]\n[00:10.00][00:30.5]Se repite\n[00:20]<00:20.1>Con <00:21.0>palabras\n[00:25.00]\nsin tiempo\n",
        );
        assert!(l.con_tiempos());
        let hay: Vec<_> =
            l.0.iter()
                .map(|v| (v.desde.expect("tiempo"), v.texto.as_str()))
                .collect();
        assert_eq!(
            hay,
            [
                (9.5, "Se repite"),
                (19.5, "Con palabras"),
                (24.5, ""),
                (30.0, "Se repite")
            ]
        );
        assert_eq!((l.en(0.0), l.en(9.5), l.en(1e9)), (None, Some(0), Some(3)));
        assert_eq!((l.cambia(9.5), l.cambia(30.0)), (Some(19.5), None));
    }

    #[test]
    fn sin_tiempos_se_lee_entera_con_sus_estrofas() {
        let l = Letra::leer("\n\n[Estribillo]\nUno\n\nDos < tres\n\n");
        let hay: Vec<_> = l.0.iter().map(|v| v.texto.as_str()).collect();
        assert_eq!(hay, ["[Estribillo]", "Uno", "", "Dos < tres"]);
        assert!(!l.con_tiempos() && l.en(3.0).is_none());
        assert_eq!(Letra::leer("[ti:Solo datos]\n[al:x]"), Letra::default());
    }

    #[test]
    fn los_tiempos_se_entienden_escritos_de_varias_formas() {
        assert_eq!(tiempo("03:12.48"), Some(192.48));
        assert_eq!(tiempo("01:02:50"), Some(62.5), "centésimas tras dos puntos");
        assert_eq!(tiempo("1:03:12.5"), Some(3792.5));
        for mala in ["", "12", "a:b", "99999999999:00", "1::2", "-1:00"] {
            assert_eq!(tiempo(mala), None, "{mala}");
        }
    }

    #[test]
    fn una_letra_enorme_se_corta() {
        let l = Letra::leer(&"[00:01.00]x\n".repeat(MAX_VERSOS * 2));
        assert_eq!(l.0.len(), MAX_VERSOS);
        let l = Letra::leer(&format!("{}hola", "[00:01.00]".repeat(100_000)));
        assert!(l.0.len() <= 64);
        assert_eq!(Letra::acotar("a\r\nb\u{7}c", 3).as_deref(), Some("a\nb"));
    }
}
