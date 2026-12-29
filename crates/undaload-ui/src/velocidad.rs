//! Un límite de velocidad escrito a mano, cuando ninguno de los que se ofrecen es el que se quiere.

use rune::TextEdit;

use crate::runtime;
use crate::state::{Dialogo, State};

/// Lo más que se admite, en KB/s: lo mismo que por el asistente.
const TOPE: u32 = 1_000_000;

/// De qué es el límite.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cual {
    Bajada,
    Subida,
    /// Los de las horas en que se va despacio.
    LentaBajada,
    LentaSubida,
    /// El de una descarga.
    De {
        id: String,
        bajada: bool,
    },
    /// La misma para cada una de estas.
    DeVarias(Vec<String>),
}

impl Cual {
    pub(crate) fn nombre(&self) -> &'static str {
        match self {
            Self::Bajada => t!("Límite de descarga"),
            Self::Subida => t!("Límite de subida"),
            Self::LentaBajada => t!("Límite de descarga en las horas lentas"),
            Self::LentaSubida => t!("Límite de subida en las horas lentas"),
            Self::DeVarias(_) => t!("Descarga máxima de cada una"),
            Self::De { bajada: true, .. } => t!("Descarga máxima"),
            Self::De { bajada: false, .. } => t!("Subida máxima"),
        }
    }

    /// Ir despacio sin límite no es ir despacio.
    pub(crate) fn admite_sin_limite(&self) -> bool {
        !matches!(self, Self::LentaBajada | Self::LentaSubida)
    }
}

/// Abre el cuadro para escribirlo, con el que haya puesto, en KB/s.
pub(crate) fn pedir(s: &mut State, cual: Cual, puesto: u32) {
    let escrito = if puesto == 0 {
        String::new()
    } else {
        crate::vista::ajustes::nombre_velocidad(puesto)
    };
    s.abrir(Dialogo::Velocidad {
        cual,
        texto: TextEdit::new(escrito),
    });
}

/// Pone lo escrito. Si no se entiende, el cuadro sigue abierto y ya dice cómo se escribe.
pub(crate) fn aceptar(s: &mut State) {
    let Some(Dialogo::Velocidad { cual, texto }) = &s.dialogo else {
        return;
    };
    let Some(kib) = leer(&texto.text, cual) else {
        return;
    };
    let cual = cual.clone();
    s.dialogo = None;
    poner(s, &cual, kib);
}

/// Deja ese límite, en KB/s; con cero, ninguno.
pub(crate) fn poner(s: &mut State, cual: &Cual, kib: u32) {
    match cual {
        Cual::Bajada => runtime::preferir(s, |p| p.bajada_kib = kib),
        Cual::Subida => runtime::preferir(s, |p| p.subida_kib = kib),
        Cual::LentaBajada => runtime::preferir(s, |p| p.lenta_bajada_kib = kib),
        Cual::LentaSubida => runtime::preferir(s, |p| p.lenta_subida_kib = kib),
        Cual::De { id, bajada } => {
            let (baja, sube) = if *bajada {
                (Some(kib), None)
            } else {
                (None, Some(kib))
            };
            crate::torrents::cambiar_limites(s, id, baja, sube);
            return;
        }
        Cual::DeVarias(ids) => {
            for id in ids {
                crate::torrents::cambiar_limites(s, id, Some(kib), None);
            }
            return;
        }
    }
    runtime::aplicar_limites(s);
}

/// Lo que dice `texto`, en KB/s: «3», «3 MB/s», «1,5 megas», «800 KB/s», «100 Mbps». A secas son megas. Nada escrito, o
/// cero, es sin límite, si lo admite. Nada si no se entiende.
pub(crate) fn leer(texto: &str, cual: &Cual) -> Option<u32> {
    let texto = texto.trim();
    let sin_limite = cual.admite_sin_limite().then_some(0);
    if texto.is_empty() {
        return sin_limite;
    }
    let fin = texto
        .find(|c: char| !c.is_ascii_digit() && !matches!(c, '.' | ','))
        .unwrap_or(texto.len());
    let (cifras, unidad) = (&texto[..fin], texto[fin..].trim());
    let baja = unidad.to_lowercase();
    // Las operadoras hablan de megabits: ocho hacen un megabyte.
    let bits = baja.ends_with("ps") || baja.contains("bit") || unidad.starts_with("Mb");
    let por: f64 = match baja.chars().next() {
        None | Some('m') => 1024.0,
        Some('k') => 1.0,
        Some('g') => 1024.0 * 1024.0,
        Some(_) => return None,
    };
    // «1.500 KB/s» son mil quinientos; «1.500 MB/s», uno y medio.
    let de_miles = por == 1.0
        && cifras
            .split_once(['.', ','])
            .is_some_and(|(_, d)| d.len() == 3);
    let cifras = if de_miles {
        cifras.replace(['.', ','], "")
    } else {
        cifras.replace(',', ".")
    };
    let valor: f64 = cifras.parse().ok()?;
    if valor == 0.0 {
        return sin_limite;
    }
    let kib = (valor * por / if bits { 8.0 } else { 1.0 }).round();
    // Menos de uno sería cero, que es lo contrario: sin límite.
    (1.0..=f64::from(TOPE)).contains(&kib).then_some(kib as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_entiende_como_lo_escriba_cada_cual() {
        let lee = |t: &str| leer(t, &Cual::Bajada);
        for (escrito, kib) in [
            ("3", 3072),
            ("3 MB/s", 3072),
            ("1,5 mb", 1536),
            ("1.5MB/s", 1536),
            ("1.500 KB/s", 1500),
            ("800 kb/s", 800),
            ("100 Mbps", 12_800),
            ("100 Mb/s", 12_800),
            ("2 megas", 2048),
            ("", 0),
            ("0", 0),
        ] {
            assert_eq!(lee(escrito), Some(kib), "{escrito}");
        }
        for no in [
            "mucho",
            "3 patatas",
            "1.2.3",
            "-4",
            "0,0001 KB/s",
            "9999 GB/s",
            ",",
        ] {
            assert_eq!(lee(no), None, "{no}");
        }
        assert_eq!(leer("", &Cual::LentaBajada), None, "ahí hace falta uno");
        assert_eq!(leer("0", &Cual::LentaSubida), None);
    }

    #[test]
    fn el_que_se_ensena_se_vuelve_a_leer_igual() {
        for kib in [128, 800, 1024, 1536, 3072, 12_800, 51_200] {
            let escrito = crate::vista::ajustes::nombre_velocidad(kib);
            assert_eq!(leer(&escrito, &Cual::Subida), Some(kib), "{escrito}");
        }
    }

    #[test]
    fn lo_escrito_se_queda_puesto_y_lo_que_no_se_entiende_no_cierra_el_cuadro() {
        let mut s = State::default();
        pedir(&mut s, Cual::Bajada, 0);
        let escribir = |s: &mut State, t: &str| {
            let Some(Dialogo::Velocidad { texto, .. }) = &mut s.dialogo else {
                panic!("sin cuadro");
            };
            *texto = TextEdit::new(t);
        };
        escribir(&mut s, "mucho");
        aceptar(&mut s);
        assert!(s.dialogo.is_some());
        escribir(&mut s, "3,5 MB/s");
        aceptar(&mut s);
        assert!(s.dialogo.is_none());
        assert_eq!(s.preferencias.bajada_kib, 3584);
    }
}
