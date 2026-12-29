//! Lo que una fuente cuenta de una obra antes de descargarla: lo que ha escrito su autor, su índice, sus versiones, lo que
//! se puede oír, qué opina la gente. Cada una da lo que tiene; lo que no da se queda vacío, y en la ficha no sale.
//!
//! Solo funciones puras: qué se pide y cómo se lee. Todo lo que llega es de fuera: nada se ejecuta y los enlaces son
//! siempre a su propia casa.

pub mod archive;
pub mod gutenberg;
pub mod otras;
pub mod repositorio;

use crate::explorar::Escrito;
use crate::fichas::detalle::Detalle;

/// Un texto y qué es.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Que {
    /// De qué va, en pocas líneas.
    DeQueVa,
    /// Lo que cuenta quien lo publica.
    Cuenta,
}

impl Que {
    /// Con qué se guarda entre los textos de una ficha.
    #[must_use]
    pub fn clave(self) -> &'static str {
        match self {
            Self::DeQueVa => "de-que-va",
            Self::Cuenta => "cuenta",
        }
    }
}

/// Una parte de un libro y los capítulos que tiene. Sin nombre si el libro no tiene partes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parte {
    pub titulo: String,
    pub capitulos: Vec<String>,
}

/// Una versión publicada.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Publicada {
    pub nombre: String,
    /// En segundos Unix.
    pub fecha: Option<i64>,
    /// Lo que ocupa lo que sirve en un Mac, si publica algo para él.
    pub tamano: Option<u64>,
    pub novedades: Escrito,
    /// Es de prueba.
    pub de_prueba: bool,
}

/// Algo que se oye o se ve sin descargarlo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pista {
    pub titulo: String,
    pub segundos: Option<u32>,
    pub url: String,
}

/// Lo que opina alguien.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resena {
    pub quien: String,
    /// De una a cinco.
    pub nota: Option<u8>,
    pub titulo: String,
    pub texto: String,
    pub fecha: Option<i64>,
}

/// Todo lo que se ha averiguado de una obra.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PorDentro {
    pub textos: Vec<(Que, Escrito)>,
    /// El resumen lo ha escrito un programa, y su fuente lo dice.
    pub resumen_de_programa: bool,
    pub indice: Vec<Parte>,
    /// El índice solo trae números, y sus títulos están en el resto del libro.
    pub faltan_titulos: bool,
    /// Cómo empieza, en texto corriente y con sus párrafos separados por un renglón en blanco.
    pub comienzo: String,
    pub versiones: Vec<Publicada>,
    pub imagenes: Vec<String>,
    pub pistas: Vec<Pista>,
    /// Los archivos que trae y lo que ocupan.
    pub archivos: Vec<(String, Option<u64>)>,
    pub etiquetas: Vec<String>,
    pub resenas: Vec<Resena>,
    /// La nota media, de una a cinco, y cuánta gente ha votado.
    pub nota: Option<(f32, usize)>,
    /// Quién sale, y de qué hace si se sabe.
    pub reparto: Vec<(String, Option<String>)>,
    /// De dónde sale lo que se cuenta, si no es de quien da el resultado: su nombre y su página.
    pub segun: Vec<(String, String)>,
    /// Con qué permiso se publica, si lo dice su ficha y no lo decía la búsqueda.
    pub licencia: Option<String>,
    /// Veces que se ha descargado en un mes.
    pub al_mes: Option<u64>,
    /// Lo demás que dice, con su nombre.
    pub datos: Vec<(&'static str, String)>,
}

impl PorDentro {
    /// Cuántos capítulos hay en el índice.
    #[must_use]
    pub fn capitulos(&self) -> usize {
        self.indice.iter().map(|p| p.capitulos.len()).sum()
    }
}

/// Lo que dicen de una obra las fichas públicas.
#[must_use]
pub fn de_una_obra(d: &Detalle) -> PorDentro {
    let mut p = PorDentro {
        reparto: d
            .reparto
            .iter()
            .map(|q| (q.nombre.clone(), q.papel.clone()))
            .collect(),
        segun: d
            .fuentes
            .iter()
            .filter(|f| f.url.starts_with("https://"))
            .map(|f| (f.nombre.clone(), f.url.clone()))
            .collect(),
        ..PorDentro::default()
    };
    p.licencia.clone_from(&d.licencia);
    // En inglés, si en español no lo cuenta nadie: la ficha ofrece traducirlo.
    let cuenta = if d.sinopsis.is_empty() {
        &d.en_ingles
    } else {
        &d.sinopsis
    };
    if !cuenta.is_empty() {
        p.textos.push((Que::DeQueVa, Escrito::de_markdown(cuenta)));
    }
    let mut dato = |nombre: &'static str, valor: String| {
        if !valor.is_empty() {
            p.datos.push((nombre, valor));
        }
    };
    dato("Qué es", d.que_es.clone());
    dato("Año", d.año.map_or_else(String::new, |a| a.to_string()));
    dato("Autor", d.autores.join(", "));
    dato("La dirige", d.direccion.join(", "));
    dato("Quién la publica", d.publica.join(", "));
    dato("Dónde funciona", d.plataformas.join(", "));
    dato(
        "Idioma original",
        d.idioma_original.clone().unwrap_or_default(),
    );
    dato("Saga", d.saga.clone().unwrap_or_default());
    dato("Géneros", d.generos.join(", "));
    dato(
        "Duración",
        d.minutos.map_or_else(String::new, |m| format!("{m} min")),
    );
    dato(
        "Valoración",
        d.nota
            .map_or_else(String::new, |n| format!("{n:.1}").replace('.', ",") + "/10"),
    );
    p
}

/// Un texto corto de fuera, en una línea.
fn llano(texto: &str, letras: usize) -> String {
    let texto = crate::explorar::sin_html(texto, letras);
    texto.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Lo escrito TODO EN MAYÚSCULAS, como una frase.
fn sin_gritar(texto: &str) -> String {
    let letras = texto.chars().filter(|c| c.is_alphabetic());
    if texto.chars().count() < 4 || letras.clone().any(char::is_lowercase) || letras.count() == 0 {
        return texto.to_owned();
    }
    let bajas = texto.to_lowercase();
    let mut resto = bajas.chars();
    resto
        .next()
        .map_or_else(String::new, |c| c.to_uppercase().chain(resto).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_que_va_en_mayusculas_se_lee_como_una_frase() {
        assert_eq!(sin_gritar("PARTE PRIMERA"), "Parte primera");
        assert_eq!(sin_gritar("Marianela"), "Marianela");
        assert_eq!(sin_gritar("XII"), "XII");
    }
}
