//! De qué serie es un cómic y cuál es su número, por su nombre, y cuál le sigue.

use std::path::Path;

use undaload_sources::comic::{self, Cifra};

/// Lo que hace falta de un cómic para saber cuál va detrás.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Suyo {
    /// Con ella se recuerda cómo se lee: en minúsculas. Un anual lleva su propia cuenta.
    pub serie: String,
    tomo: Option<Cifra>,
    desde: Cifra,
    hasta: Cifra,
}

impl Suyo {
    /// El último que trae.
    pub fn numero(&self) -> u32 {
        self.hasta.entero()
    }
}

/// «Cuadernos de Marea 004 (2021) (Digital).cbz» es «cuadernos de marea», 4.
pub(super) fn de_nombre(nombre: &str) -> Option<Suyo> {
    let c = comic::leer(&Path::new(nombre).file_name()?.to_string_lossy());
    let desde = c.cual()?;
    let especial = c.especial.as_ref().map_or("", |(_, dicho)| dicho);
    let serie = format!("{} {especial}", c.serie.replace('-', " "));
    let serie: Vec<&str> = serie.split_whitespace().collect();
    (!c.serie.is_empty()).then(|| Suyo {
        serie: crate::formato::llano(&serie.join(" ")),
        tomo: c.tomo.filter(|_| c.numero.is_some()),
        desde,
        hasta: c.numero.map_or(desde, |n| n.hasta),
    })
}

/// De unos nombres, el que va justo después de ese.
pub(super) fn siguiente<'a, T>(
    este: &Suyo,
    hay: impl IntoIterator<Item = (T, &'a str)>,
) -> Option<T> {
    // Del 4 al 9 faltan cuatro: ese no es el siguiente.
    let tope = Cifra::entera(este.numero() + 1);
    hay.into_iter()
        .filter_map(|(que, nombre)| Some((que, de_nombre(nombre)?)))
        .filter(|(_, x)| x.serie == este.serie && x.desde > este.hasta && x.desde <= tope)
        // El de su mismo tomo; si no, el que sea: el capítulo 22 puede abrir el tomo siguiente.
        .min_by_key(|(_, x)| (x.tomo != este.tomo, x.desde))
        .map(|(que, _)| que)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_sabe_la_serie_y_el_numero() {
        let de = |n: &str| de_nombre(n).map(|s| (s.serie.clone(), s.numero()));
        let marea = "cuadernos de marea".to_owned();
        for nombre in [
            "Cuadernos de Marea 004 (2021) (Digital).cbz",
            "Cuadernos_de_Marea_#4.cbr",
            "Cuadernos de Marea - Tomo 4.cb7",
            "[Grupo] Cuadernos de Marea v04 [1080p].cbz",
            "Cuadernos.de.Marea.nº.4.cbt",
        ] {
            assert_eq!(de(nombre), Some((marea.clone(), 4)), "{nombre}");
        }
        assert_eq!(de("Ronin 47 05.cbz"), Some(("ronin 47".to_owned(), 5)));
        assert_eq!(
            de("[Marvel] Ultimate Spiderman 01 - Duende 1 y 2 [v2][Abr.2006][Panini][CRG].cbz"),
            Some(("ultimate spiderman".to_owned(), 1))
        );
        assert_eq!(de("Portada (2020).cbz"), None);
        assert_eq!(de("012.cbz"), None);
    }

    #[test]
    fn el_siguiente_es_el_siguiente() {
        let de = |este: &str, hay: &[&'static str]| {
            let este = de_nombre(este).expect("se lee");
            siguiente(&este, hay.iter().map(|n| (*n, *n)))
        };
        let hay = ["Faros 6.cbz", "Faros 5.cbz", "Mareas 5.cbz", "Faros 4.cbz"];
        assert_eq!(de("Faros 4.cbz", &hay), Some("Faros 5.cbz"));
        assert_eq!(de("Faros 6.cbz", &hay), None);
        // Falta el 3: no se salta del 2 al 4.
        assert_eq!(de("Faros 2.cbz", &hay), None);
        // Entre el 7 y el 8 puede haber medio, y un anual no va entre ellos.
        let hay = ["Faros 8.cbz", "Faros Annual 8.cbz", "Faros 7.5.cbz"];
        assert_eq!(de("Faros 7.cbz", &hay), Some("Faros 7.5.cbz"));
        assert_eq!(de("Faros 7.5.cbz", &hay), Some("Faros 8.cbz"));
        // De dos series que se llaman igual, la de su tomo; y un capítulo puede abrir el siguiente.
        let hay = ["Faros v1 #5.cbz", "Faros v2 #5.cbz"];
        assert_eq!(de("Faros v2 #4.cbz", &hay), Some("Faros v2 #5.cbz"));
        assert_eq!(
            de("Faros v04 c021.cbz", &["Faros v05 c022.cbz"]),
            Some("Faros v05 c022.cbz")
        );
        assert_eq!(
            de("Faros c001-006.cbz", &["Faros c007.cbz"]),
            Some("Faros c007.cbz")
        );
    }
}
