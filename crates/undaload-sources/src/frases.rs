//! Cuando lo escrito es una frase normal («cómo tocar la guitarra», «fotos del espacio») y no el
//! nombre de algo. Ahí una palabra suelta en un título no basta: mejor pocas filas y buenas.

use crate::category::Category;
use crate::rank::{self, Cobertura};

/// Palabras que delatan una frase. «De», «del» o «con» no sirven: están en la mitad de los títulos.
const DE_FRASE: [&str; 3] = ["como", "sobre", "para"];

/// Relleno de una frase que en un título no hace falta que esté: nexos y lo que pide tamaño o
/// idioma, que de eso ya se ocupan los filtros.
const RELLENO: [&str; 12] = [
    "como",
    "sobre",
    "sin",
    "que",
    "menos",
    "mas",
    "gb",
    "mb",
    "gib",
    "castellano",
    "espanol",
    "latino",
];

/// «1080p», o el «8» de «8 GB». Un número sin unidad puede ser el título: «1984».
fn es_medida(palabra: &str, siguiente: Option<&String>) -> bool {
    let numero = |p: &str| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit());
    palabra.strip_suffix('p').is_some_and(numero)
        || numero(palabra) && siguiente.is_some_and(|s| ["gb", "mb", "gib"].contains(&s.as_str()))
}

/// «Aprender a tejer», «jugar a las cartas»: la preposición seguida de un verbo.
fn pide_hacer_algo(palabras: &[String]) -> bool {
    palabras
        .windows(3)
        .any(|t| t[1] == "a" && [&t[0], &t[2]].iter().all(|v| es_infinitivo(v)))
}

fn es_infinitivo(palabra: &str) -> bool {
    palabra.len() > 3 && ["ar", "er", "ir"].iter().any(|f| palabra.ends_with(f))
}

/// Palabras que dicen qué clase de cosa se quiere.
const TIPOS: [(&str, Option<Category>); 12] = [
    ("pelicula", Some(Category::Movies)),
    ("peliculas", Some(Category::Movies)),
    ("documental", Some(Category::Movies)),
    ("documentales", Some(Category::Movies)),
    ("videos", Some(Category::Movies)),
    ("musica", Some(Category::Music)),
    ("canciones", Some(Category::Music)),
    ("libro", Some(Category::Libros)),
    ("libros", Some(Category::Libros)),
    // No tienen categoría propia: solo dicen que la frase no es un título.
    ("foto", None),
    ("fotos", None),
    ("imagenes", None),
];

/// Lo que se exige a un resultado cuando se ha escrito una frase.
#[derive(Debug, PartialEq, Eq)]
pub struct Frase {
    /// Las palabras con contenido.
    contenido: Vec<String>,
    /// Las mismas sin la que dice el tipo, y ese tipo.
    sin_tipo: Vec<String>,
    tipo: Option<Category>,
}

/// La frase que hay en `texto`, o nada si parece un nombre.
#[must_use]
pub fn leer(texto: &str) -> Option<Frase> {
    let todas = rank::tokens(texto);
    let tipo_de = |p: &String| TIPOS.iter().find(|(t, _)| t == p).map(|(_, c)| *c);
    let empieza_por_tipo = todas.len() > 1 && todas.first().and_then(tipo_de).is_some();
    let con_nexos = todas.len() > 2 && todas.iter().any(|p| DE_FRASE.contains(&p.as_str()))
        || pide_hacer_algo(&todas);
    if !empieza_por_tipo && !con_nexos {
        return None;
    }
    let clave = rank::palabras_clave(texto);
    let contenido: Vec<String> = clave
        .iter()
        .enumerate()
        .filter(|(_, p)| {
            let siguiente = todas.iter().skip_while(|t| t != p).nth(1);
            !RELLENO.contains(&p.as_str()) && !es_medida(p, siguiente)
        })
        .map(|(_, p)| p.clone())
        .collect();
    if contenido.is_empty() {
        return None;
    }
    let tipo = contenido.iter().find_map(tipo_de).flatten();
    let sin_tipo = contenido
        .iter()
        .filter(|p| tipo_de(p).is_none())
        .cloned()
        .collect();
    Some(Frase {
        contenido,
        sin_tipo,
        tipo,
    })
}

impl Frase {
    /// Lo pedido sin la palabra que dice la clase, para preguntarlo también así: las fuentes no
    /// entienden «documental sobre el fondo del mar», y «fondo mar» entre los vídeos sí.
    #[must_use]
    pub fn sin_la_clase(&self) -> Option<(String, Category)> {
        self.tipo
            .filter(|_| self.sin_tipo.len() > 1 && self.sin_tipo != self.contenido)
            .map(|tipo| (self.sin_tipo.join(" "), tipo))
    }

    /// ¿Se enseña un resultado de esta categoría que dice `texto`? `otros` son las palabras de los
    /// otros nombres de la obra.
    #[must_use]
    pub fn admite(&self, categoria: Category, texto: &str, otros: &[Vec<String>]) -> bool {
        let lleva = |palabras: &Vec<String>| rank::cobertura(std::slice::from_ref(palabras), texto);
        // Más de la mitad de lo dicho; o es del tipo pedido y lleva todo lo demás.
        lleva(&self.contenido) <= Cobertura::Mayoria
            || otros.iter().any(|n| lleva(n) <= Cobertura::Mayoria)
            || self.tipo.is_some_and(|t| puede_ser(categoria, t))
                && !self.sin_tipo.is_empty()
                && lleva(&self.sin_tipo) == Cobertura::Toda
    }
}

/// ¿Puede ser de la clase pedida? Lo que su fuente no sabe clasificar no se descarta por eso.
fn puede_ser(categoria: Category, pedida: Category) -> bool {
    categoria == pedida
        || categoria == Category::Otros
        || pedida == Category::Movies && matches!(categoria, Category::Tv | Category::Anime)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn admite(frase: &str, categoria: Category, titulo: &str) -> bool {
        leer(frase).is_none_or(|f| f.admite(categoria, titulo, &[]))
    }

    #[test]
    fn una_palabra_suelta_no_responde_a_una_frase() {
        for (frase, titulo) in [
            (
                "cómo tocar la guitarra",
                "La Bella Luna - como tocar Ukulele",
            ),
            ("fotos del espacio", "Poemario del amor insólito"),
            (
                "películas antiguas de risa",
                "La biblioteca de las maravillas",
            ),
            ("documental sobre el fondo del mar", "Código de Comercio"),
            ("aprender a tejer", "Trabajo asalariado y capital"),
        ] {
            assert!(
                !admite(frase, Category::Libros, titulo),
                "{frase}: {titulo}"
            );
        }
        for (frase, categoria, titulo) in [
            (
                "cómo tocar la guitarra",
                Category::Libros,
                "Como tocar la guitarra bajo",
            ),
            (
                "aprender a tejer",
                Category::Libros,
                "Taller Para Aprender a Tejer",
            ),
            (
                "documental sobre el fondo del mar",
                Category::Movies,
                "El fondo del mar (1080p)",
            ),
            (
                "el libro de la selva",
                Category::Movies,
                "El libro de la selva",
            ),
            ("juego de tronos", Category::Tv, "Juego de Tronos S01"),
            ("película Dune", Category::Otros, "Dune 2021"),
            (
                "película Dune de menos de 8 GB en castellano",
                Category::Movies,
                "Dune 2021 1080p",
            ),
            (
                "música para estudiar",
                Category::Music,
                "Para estudiar y concentrarse",
            ),
        ] {
            assert!(admite(frase, categoria, titulo), "{frase}: {titulo}");
        }
    }

    #[test]
    fn a_las_fuentes_se_les_pregunta_tambien_sin_la_clase() {
        let con = |t: &str| leer(t).and_then(|f| f.sin_la_clase());
        assert_eq!(
            con("documental sobre el fondo del mar"),
            Some(("fondo mar".to_owned(), Category::Movies))
        );
        assert_eq!(con("fotos del espacio"), None);
        assert_eq!(con("cómo tocar la guitarra"), None);
    }

    #[test]
    fn un_numero_sin_unidad_puede_ser_el_titulo() {
        assert!(admite(
            "libros sobre 1984",
            Category::Libros,
            "1984 (Orwell)"
        ));
    }

    #[test]
    fn un_nombre_no_es_una_frase() {
        for nombre in [
            "sintel",
            "big buck bunny",
            "nosferatu 1922",
            "night of the living dead",
            "linux mint",
            "el laberinto del fauno",
            "cien años de soledad",
            "alicia en el país de las maravillas",
            "juego de tronos",
            "1984 de george orwell",
        ] {
            assert_eq!(leer(nombre), None, "{nombre}");
        }
    }
}
