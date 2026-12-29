//! El nombre de un archivo del que cada persona dice uno, y si esos nombres delatan un engaño.

use std::collections::{HashMap, HashSet};

use super::Tipo;

/// Nombres que se guardan de un archivo.
const MAXIMO: usize = 30;

/// Por qué no fiarse de un archivo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Aviso {
    /// Ya se bajó una vez y el análisis encontró un virus.
    Virus,
    /// Quienes lo tienen lo han marcado como falso.
    Falso,
    /// Se hace pasar por otra cosa: «película.avi.exe».
    Disfrazado,
    /// Se comparte con nombres de cosas que no tienen nada que ver.
    NombresDistintos,
}

/// Con qué nombres se comparte un archivo y cuánta gente usa cada uno.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Nombres(HashMap<String, u64>);

impl Nombres {
    /// Apunta un nombre. Dos servidores que dicen lo mismo no son el doble de gente.
    pub fn anotar(&mut self, nombre: &str, fuentes: u64) {
        // Uno que lo delata cuenta siempre, llegue cuando llegue.
        let cabe = self.0.len() < MAXIMO || crate::veto::alguno([nombre]);
        if !cabe && !self.0.contains_key(nombre) {
            return;
        }
        let veces = self.0.entry(nombre.to_owned()).or_default();
        *veces = (*veces).max(fuentes);
    }

    /// El que mejor dice qué es, y los demás del más usado al menos.
    #[must_use]
    pub fn elegir(&self, buscadas: &[String]) -> Option<(String, Vec<String>)> {
        let buscadas: Vec<String> = buscadas.iter().map(|p| llano(p)).collect();
        let mut todos: Vec<(&String, u64)> = self.0.iter().map(|(n, v)| (n, *v)).collect();
        // Por nombre lo último: que el mismo archivo no cambie de nombre de una vez a otra.
        todos.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        let mejor = todos
            .iter()
            .enumerate()
            .max_by_key(|(puesto, (nombre, _))| {
                (claridad(nombre, &buscadas), std::cmp::Reverse(*puesto))
            })?
            .0;
        let nombre = todos.remove(mejor).0.clone();
        Some((nombre, todos.into_iter().map(|(n, _)| n.clone()).collect()))
    }

    /// Lo que delatan los nombres y la nota (de 1, falso, a 5; 0 si nadie ha dicho nada).
    #[must_use]
    pub fn aviso(&self, nota: u8) -> Option<Aviso> {
        if nota == 1 {
            return Some(Aviso::Falso);
        }
        if self.0.keys().any(|n| disfrazado(n)) || self.clases_que_no_casan() {
            return Some(Aviso::Disfrazado);
        }
        self.sin_nada_en_comun().then_some(Aviso::NombresDistintos)
    }

    /// Unos dicen que es un vídeo y otros que un programa.
    fn clases_que_no_casan(&self) -> bool {
        let clases: HashSet<Tipo> = self.0.keys().filter_map(|n| Tipo::de_nombre(n)).collect();
        clases.contains(&Tipo::Programa)
            && [Tipo::Video, Tipo::Audio, Tipo::Imagen, Tipo::Documento]
                .iter()
                .any(|t| clases.contains(t))
    }

    /// Cuatro nombres o más y ninguna palabra que aparezca en más de un tercio. Con menos podrían ser el
    /// mismo título en varios idiomas.
    fn sin_nada_en_comun(&self) -> bool {
        let palabras: Vec<HashSet<String>> = self
            .0
            .keys()
            .map(|n| significativas(n))
            .filter(|p| !p.is_empty())
            .collect();
        if palabras.len() < 4 {
            return false;
        }
        let mut cuenta: HashMap<&String, usize> = HashMap::new();
        for palabra in palabras.iter().flatten() {
            *cuenta.entry(palabra).or_default() += 1;
        }
        cuenta
            .values()
            .max()
            .is_none_or(|m| m * 3 <= palabras.len())
    }
}

/// Cuánto dice un nombre: que lleve lo buscado, que se lea y que no sea un anuncio.
fn claridad(nombre: &str, buscadas: &[String]) -> i32 {
    let en_llano = llano(nombre);
    let llevadas = buscadas.iter().filter(|p| en_llano.contains(*p)).count();
    let letras = nombre.chars().count();
    // «EspaÃ±ol»: UTF-8 leído como si no lo fuera. O letras que ya se perdieron.
    let roto = nombre.contains('\u{fffd}')
        || nombre.contains('Ã')
        || nombre.chars().any(|c| ('\u{80}'..='\u{9f}').contains(&c));
    let anuncio = ["www.", ".com", ".net", ".org", "http"]
        .iter()
        .any(|a| en_llano.contains(a));
    let sin_extension = Tipo::de_nombre(nombre).is_none();
    i32::try_from(llevadas).unwrap_or(i32::MAX / 8) * 8
        - i32::from(roto) * 6
        - i32::from(anuncio) * 3
        - i32::from(sin_extension) * 3
        - i32::from(!(8..=140).contains(&letras)) * 2
}

/// Un programa con el nombre de otra cosa: dos extensiones, o la de verdad lejos, detrás de espacios.
fn disfrazado(nombre: &str) -> bool {
    if Tipo::de_nombre(nombre) != Some(Tipo::Programa) {
        return false;
    }
    let Some((sin, _)) = nombre.rsplit_once('.') else {
        return false;
    };
    let antes = sin.trim_end_matches([' ', '_']);
    matches!(
        Tipo::de_nombre(antes),
        Some(Tipo::Video | Tipo::Audio | Tipo::Imagen | Tipo::Documento)
    ) || sin.contains("     ")
}

fn llano(texto: &str) -> String {
    texto
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'á' => 'a',
            'é' => 'e',
            'í' => 'i',
            'ó' => 'o',
            'ú' | 'ü' => 'u',
            _ => c,
        })
        .collect()
}

/// Las palabras que dicen de qué va: ni la extensión, ni números, ni las de tres letras o menos. Solo su
/// principio, que «secret» y «secreto» son la misma en dos idiomas.
fn significativas(nombre: &str) -> HashSet<String> {
    let sin = nombre.rsplit_once('.').map_or(nombre, |(n, _)| n);
    llano(sin)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| p.chars().count() > 3 && p.chars().any(char::is_alphabetic))
        .map(|p| p.chars().take(5).collect())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn de(lista: &[(&str, u64)]) -> Nombres {
        let mut n = Nombres::default();
        for (nombre, fuentes) in lista {
            n.anotar(nombre, *fuentes);
        }
        n
    }

    #[test]
    fn se_queda_el_nombre_que_se_entiende() {
        let buscadas = ["jardín".to_owned()];
        let n = de(&[
            ("a1b2.avi", 90),
            ("El jardÃ\u{ad}n secreto.avi", 40),
            ("El jardin secreto (1993).avi", 12),
            ("El jardin secreto [www.anuncio.com].avi", 60),
        ]);
        let (nombre, otros) = n.elegir(&buscadas).expect("nombre");
        assert_eq!(nombre, "El jardin secreto (1993).avi");
        assert_eq!(otros[0], "a1b2.avi", "los demás, del más usado al menos");
        assert_eq!(otros.len(), 3);
        assert_eq!(Nombres::default().elegir(&buscadas), None);
    }

    #[test]
    fn los_nombres_delatan_los_engaños() {
        let normal = de(&[
            ("Sintel (2010) 720p.mkv", 5),
            ("sintel.mkv", 1),
            ("Blender - Sintel.mkv", 2),
        ]);
        assert_eq!(normal.aviso(0), None);
        assert_eq!(normal.aviso(1), Some(Aviso::Falso));
        assert_eq!(normal.aviso(5), None);
        for malo in ["Sintel.avi.exe", "Sintel.mp3   .scr", "Foto          .com"] {
            assert_eq!(de(&[(malo, 9)]).aviso(0), Some(Aviso::Disfrazado), "{malo}");
        }
        let mezcla = de(&[("Sintel.mkv", 5), ("Sintel.exe", 1)]);
        assert_eq!(mezcla.aviso(0), Some(Aviso::Disfrazado));
        assert_eq!(de(&[("Instalador 2.0.exe", 3)]).aviso(0), None);
        let otra_cosa = de(&[
            ("Concierto de Aranjuez.avi", 5),
            ("Partido completo.avi", 4),
            ("Curso cocina italiana.avi", 3),
            ("Dibujos animados.avi", 3),
        ]);
        assert_eq!(otra_cosa.aviso(0), Some(Aviso::NombresDistintos));
        // Un título traducido son dos nombres, no un engaño.
        let traducido = de(&[("The Secret Garden.avi", 3), ("El jardín secreto.avi", 3)]);
        assert_eq!(traducido.aviso(0), None);
    }

    #[test]
    fn mil_nombres_no_llenan_la_memoria() {
        let mut n = Nombres::default();
        for i in 0..1000 {
            n.anotar(&format!("nombre {i}.avi"), 1);
        }
        assert_eq!(n.0.len(), MAXIMO);
    }
}
