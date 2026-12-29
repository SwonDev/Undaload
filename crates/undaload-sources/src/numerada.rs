//! Lo que pone delante de cada nombre quien ordena su colección: «027 - [Fuera del UCM] Spider-Man (2002).mkv». Dice
//! con cuáles va y en qué puesto, y no es parte del título.

/// Un nombre con su puesto y su colección delante.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Numerada<'a> {
    pub puesto: u32,
    /// Con cuáles va: «Fuera del UCM».
    pub coleccion: &'a str,
    /// El nombre, ya sin lo de delante.
    pub nombre: &'a str,
}

/// Lee uno. Solo con todo lo que lo hace inconfundible: el número, un guion, la colección entre corchetes y, detrás, un
/// nombre con su año entre paréntesis. «300 (2006)», «[Grupo] Serie - 05» o «01 - [1080p] Algo» no lo son.
#[must_use]
pub fn leer(nombre: &str) -> Option<Numerada<'_>> {
    let nombre = nombre.trim_start();
    let cifras = nombre.bytes().take_while(u8::is_ascii_digit).count();
    if !(1..=4).contains(&cifras) {
        return None;
    }
    let (puesto, resto) = nombre.split_at(cifras);
    let resto = resto.trim_start();
    let resto = resto.strip_prefix(['-', '–', '—', '.', '_'])?.trim_start();
    let (coleccion, titulo) = resto.strip_prefix('[')?.split_once(']')?;
    let (coleccion, titulo) = (coleccion.trim(), titulo.trim_start_matches([' ', '-', '_']));
    let vale = coleccion.chars().any(char::is_alphabetic)
        && !es_etiqueta(coleccion)
        && titulo.starts_with(char::is_alphanumeric)
        && con_año(titulo);
    vale.then_some(Numerada {
        puesto: puesto.parse().ok()?,
        coleccion,
        nombre: titulo,
    })
}

/// El nombre, sin el puesto ni la colección si los lleva.
#[must_use]
pub fn sin_ella(nombre: &str) -> &str {
    leer(nombre).map_or(nombre, |n| n.nombre)
}

/// ¿Va su año entre paréntesis detrás de algo?
fn con_año(titulo: &str) -> bool {
    titulo.split('(').skip(1).any(|trozo| {
        let Some((año, _)) = trozo.split_once(')') else {
            return false;
        };
        año.len() == 4
            && (año.starts_with("19") || año.starts_with("20"))
            && año.bytes().all(|b| b.is_ascii_digit())
    })
}

/// Calidad, idioma o de dónde sale: eso no junta unas películas con otras.
fn es_etiqueta(texto: &str) -> bool {
    const DE_UNA_COPIA: [&str; 22] = [
        "4k",
        "uhd",
        "hd",
        "hdr",
        "bluray",
        "blu-ray",
        "bdrip",
        "brrip",
        "dvdrip",
        "webrip",
        "web-dl",
        "web",
        "hdtv",
        "remux",
        "x264",
        "x265",
        "h264",
        "h265",
        "hevc",
        "esp",
        "castellano",
        "vose",
    ];
    let llano = texto.to_lowercase();
    let mut palabras = llano.split_whitespace();
    let tecnica = |p: &str| {
        let lineas = p.trim_end_matches(['p', 'i']);
        DE_UNA_COPIA.contains(&p)
            || lineas.len() < p.len()
                && lineas.len() >= 3
                && lineas.bytes().all(|b| b.is_ascii_digit())
    };
    palabras.all(tecnica) || llano.contains("www.") || llano.contains(".com") || llano.contains('@')
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    /// Los nombres de una colección de verdad, uno por línea.
    const DE_VERDAD: &str = include_str!("numerada/nombres.txt");

    #[test]
    fn una_coleccion_de_verdad_sale_con_su_titulo_su_ano_y_su_puesto() {
        let mut colecciones = std::collections::BTreeMap::<&str, Vec<u32>>::new();
        for (i, nombre) in DE_VERDAD.lines().enumerate() {
            let en = "/yo/Documents/aMule Downloads/Películas";
            let suya = crate::archivo::leer(&Path::new(en).join(nombre)).expect(nombre);
            assert!(suya.publica && suya.parte.is_none(), "{nombre}");
            let año = suya.año.expect(nombre);
            assert!((1989..=2026).contains(&año), "{nombre}: {año}");
            // Lo mismo se lee para buscar, para Descargas y para el reproductor.
            let leida = crate::obra::leer(nombre, crate::Category::Movies);
            assert_eq!(leida.titulo, suya.titulo, "{nombre}");
            assert!(!suya.titulo.contains(['[', ']']), "{}", suya.titulo);
            let Some(n) = leer(nombre) else {
                assert_eq!(suya.titulo, "El motin (Mutiny)");
                continue;
            };
            assert_eq!(n.puesto as usize, i + 1, "{nombre}");
            assert!(!suya.titulo.starts_with(|c: char| c.is_ascii_digit()));
            colecciones.entry(n.coleccion).or_default().push(n.puesto);
        }
        let cuantas = colecciones.iter().map(|(c, p)| (*c, p.len()));
        assert_eq!(
            cuantas.collect::<Vec<_>>(),
            [("Fuera del UCM", 37), ("UCM", 38)]
        );
    }

    #[test]
    fn los_dificiles_se_leen_enteros() {
        for (nombre, titulo, año) in [
            (
                "012 - [UCM] Guardianes de la Galaxia Vol. 2 (2017).mkv",
                "Guardianes de la Galaxia Vol. 2",
                2017,
            ),
            (
                "019 - [UCM] Doctor Strange (Doctor Extraño) (2016).mkv",
                "Doctor Strange (Doctor Extraño)",
                2016,
            ),
            (
                "044 - [Fuera del UCM] Lobezno inmortal (2013) - Versión extendida.mkv",
                "Lobezno inmortal",
                2013,
            ),
            (
                "067 - [Fuera del UCM] The Punisher (El castigador) (2004).mkv",
                "The Punisher (El castigador)",
                2004,
            ),
            ("7. [Clásicos] Metrópolis (1927).avi", "Metrópolis", 1927),
        ] {
            let suya = crate::archivo::leer(Path::new(nombre)).expect(nombre);
            assert_eq!((suya.titulo.as_str(), suya.año), (titulo, Some(año)));
        }
    }
}
