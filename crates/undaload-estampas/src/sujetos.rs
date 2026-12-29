//! Lo que puede protagonizar una escena. Los dibujos son nuestros y están en `datos/sujetos.txt`.

use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex, PoisonError};

use crate::mapa::medir;
use crate::trazo::Lapiz;

/// Lo que ocupa un dibujo en su lienzo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Medida {
    pub de: f32,
    pub a: f32,
    pub arriba: f32,
    /// Qué parte de lo que ocupa está llena, de 0 a 1.
    pub masa: f32,
}

/// De qué clase es un dibujo: el apartado de `sujetos.txt` en el que está.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Seccion {
    Animales,
    Criaturas,
    Vehiculos,
    Edificios,
    Objetos,
    Gente,
    Varios,
}

static SECCIONES: LazyLock<BTreeMap<&'static str, Seccion>> = LazyLock::new(|| {
    let mut de = Seccion::Varios;
    let mut hay = BTreeMap::new();
    for l in include_str!("../datos/sujetos.txt").lines() {
        if let Some(titulo) = l.strip_prefix("# --- ") {
            de = match titulo.split([' ', ',']).next() {
                Some("animales") => Seccion::Animales,
                Some("cuerpo") => Seccion::Criaturas,
                Some("vehículos") => Seccion::Vehiculos,
                Some("edificios") => Seccion::Edificios,
                Some("objetos") => Seccion::Objetos,
                Some("gente") => Seccion::Gente,
                _ => Seccion::Varios,
            };
        } else if let Some((nombre, _)) = l.split_once(": ") {
            hay.insert(nombre, de);
        }
    }
    hay
});

pub(crate) fn seccion(nombre: &str) -> Seccion {
    SECCIONES.get(nombre).copied().unwrap_or(Seccion::Varios)
}

/// Lo que ocupa uno. Se mide la primera vez y se recuerda.
pub(crate) fn medida(nombre: &str) -> Option<Medida> {
    static MEDIDAS: LazyLock<Mutex<BTreeMap<&'static str, Medida>>> = LazyLock::new(Mutex::default);
    let (nombre, svg) = SUJETOS.get_key_value(nombre)?;
    let mut medidas = MEDIDAS.lock().unwrap_or_else(PoisonError::into_inner);
    Some(*medidas.entry(nombre).or_insert_with(|| medir(svg)))
}

static SUJETOS: LazyLock<BTreeMap<&'static str, String>> = LazyLock::new(|| {
    leer(include_str!("../datos/sujetos.txt")).expect("los dibujos se comprueban en las pruebas")
});

fn leer(texto: &'static str) -> Result<BTreeMap<&'static str, String>, String> {
    let lineas = || {
        texto
            .lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(|l| l.split_once(": "))
    };
    let partes: Vec<(&str, &str)> = lineas().filter(|(n, _)| n.starts_with('@')).collect();
    lineas()
        .filter(|(n, _)| !n.starts_with('@'))
        .map(|(nombre, trazos)| {
            let mut trazos = trazos.to_owned();
            for (parte, suyos) in &partes {
                trazos = trazos.replace(parte, suyos);
            }
            let dibujo = Lapiz::leer(&trazos).map_err(|e| format!("{nombre}: {e}"))?;
            Ok((nombre, dibujo.svg().to_owned()))
        })
        .collect()
}

/// Los que van por el aire.
const VUELAN: &[&str] = &[
    "mariposa",
    "abeja",
    "paloma",
    "cuervo",
    "aguila",
    "murcielago",
    "estrella",
    "estrellas",
    "nave",
    "ovni",
    "avion",
    "avioneta",
    "globo",
    "corazon",
    "diamante",
    "pez",
    "nube",
    "luna",
    "sol",
    "cometa_papel",
    "rayo",
    "hoja",
];

pub(crate) fn vuela(nombre: &str) -> bool {
    VUELAN.contains(&nombre)
}

/// El dibujo de uno, en un lienzo de 100 de ancho con el suelo en y = 60.
pub(crate) fn dibujo(nombre: &str) -> Option<&'static str> {
    SUJETOS.get(nombre).map(String::as_str)
}

/// El nombre de uno tal como se guarda para siempre, si lo hay.
pub(crate) fn conocido(nombre: &str) -> Option<&'static str> {
    SUJETOS.get_key_value(nombre).map(|(n, _)| *n)
}

/// Todos, por orden.
pub fn todos() -> impl Iterator<Item = &'static str> {
    SUJETOS.keys().copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn todos_los_dibujos_se_leen_y_ninguno_se_repite() {
        let texto = include_str!("../datos/sujetos.txt");
        let hay = leer(texto).unwrap();
        let lineas = texto
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with(['#', '@']))
            .count();
        assert_eq!(hay.len(), lineas, "hay dos con el mismo nombre");
        assert!(leer("mal: A q 3").is_err());
    }
}
