//! Cuántos modelos y ejemplos de Civitai se apartan, y por qué. Solo números: ni nombres, ni direcciones, ni nada de lo
//! que decían. Sirve para saber, con el tiempo, si el filtro quita de más.
//!
//! Lo ya mirado se reconoce por un resumen que solo está en memoria: ver tres veces el mismo modelo cuenta una.

use std::collections::{BTreeMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Mutex, PoisonError};

/// Por qué se aparta algo. Se apunta el primero: «descripción» es que no lo decía nada más.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Motivo {
    DeMenores,
    DeAlguien,
    Bloqueado,
    /// Su nombre, sus etiquetas o las palabras con las que se usa.
    Nombre,
    Descripcion,
    SinClasificar,
    /// Lo que se le pidió a la imagen.
    Peticion,
    /// Lo que se le pidió que evitara.
    Evitar,
}

impl Motivo {
    fn id(self) -> &'static str {
        match self {
            Self::DeMenores => "de-menores",
            Self::DeAlguien => "de-alguien",
            Self::Bloqueado => "bloqueado",
            Self::Nombre => "nombre",
            Self::Descripcion => "descripcion",
            Self::SinClasificar => "sin-clasificar",
            Self::Peticion => "peticion",
            Self::Evitar => "evitar",
        }
    }
}

/// De qué es la cuenta.
#[derive(Clone, Copy, Debug, Hash)]
pub(super) enum Que {
    Modelo,
    Ejemplo,
}

#[derive(Default)]
struct Cuenta {
    ya: HashSet<u64>,
    /// Lo que aún no se ha llevado nadie.
    nuevo: BTreeMap<String, u64>,
}

impl Cuenta {
    /// Más que de sobra para una sesión: pasado, se empieza de cero en vez de crecer.
    const RECUERDA: usize = 50_000;

    fn apuntar(&mut self, que: Que, cual: &str, motivo: Option<Motivo>) {
        let de = match que {
            Que::Modelo => "modelos",
            Que::Ejemplo => "ejemplos",
        };
        if self.ya.len() >= Self::RECUERDA {
            self.ya.clear();
        }
        // En la lista un ejemplo llega sin lo que se le pidió, y con su ficha, con ello: el motivo puede venir después.
        for id in ["mirados"].into_iter().chain(motivo.map(Motivo::id)) {
            let mut resumen = DefaultHasher::new();
            (que, cual, id).hash(&mut resumen);
            if self.ya.insert(resumen.finish()) {
                *self.nuevo.entry(format!("{de}/{id}")).or_default() += 1;
            }
        }
    }
}

static CUENTA: Mutex<Option<Cuenta>> = Mutex::new(None);

pub(super) fn apuntar(que: Que, cual: &str, motivo: Option<Motivo>) {
    let mut cuenta = CUENTA.lock().unwrap_or_else(PoisonError::into_inner);
    cuenta
        .get_or_insert_with(Cuenta::default)
        .apuntar(que, cual, motivo);
}

/// Lo contado desde la última vez, para sumarlo a lo guardado. Las claves son «modelos/…» y «ejemplos/…».
#[must_use]
pub fn recoger() -> BTreeMap<String, u64> {
    let mut cuenta = CUENTA.lock().unwrap_or_else(PoisonError::into_inner);
    cuenta
        .as_mut()
        .map(|c| std::mem::take(&mut c.nuevo))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_cuenta_una_vez_cada_cosa_y_no_queda_nada_de_ella() {
        let mut c = Cuenta::default();
        c.apuntar(Que::Ejemplo, "otro", None);
        for _ in 0..3 {
            c.apuntar(Que::Modelo, "faro-secreto", Some(Motivo::Descripcion));
            c.apuntar(Que::Modelo, "otro", None);
            c.apuntar(Que::Ejemplo, "otro", Some(Motivo::Evitar));
        }
        let dice: Vec<(&str, u64)> = c.nuevo.iter().map(|(k, n)| (k.as_str(), *n)).collect();
        assert_eq!(
            dice,
            [
                ("ejemplos/evitar", 1),
                ("ejemplos/mirados", 1),
                ("modelos/descripcion", 1),
                ("modelos/mirados", 2),
            ]
        );
    }
}
