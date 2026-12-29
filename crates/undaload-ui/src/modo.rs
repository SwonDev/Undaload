//! Cómo se quiere una descarga, además de dónde: en pausa, solo unos archivos, con su huella o de una web que no
//! cifra. Va con ella hasta el motor y se guarda por si la app se cierra antes de que entre.

use serde::{Deserialize, Serialize};
use undaload_engines::manager::{EngineManager, TorrentMirado};

/// Lo que se ha pedido de una descarga. De serie, nada.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Modo {
    /// Se añade parada, hasta que se siga.
    pub en_pausa: bool,
    /// Las piezas se piden de la primera a la última.
    pub en_orden: bool,
    /// De un torrent, solo esos archivos, por su número; nada es todos.
    pub elegidos: Option<Vec<usize>>,
    /// La huella que tiene que tener, en hexadecimal.
    pub huella: Option<String>,
    /// Otros sitios de donde se puede bajar lo mismo.
    pub copias: Vec<String>,
    /// Se ha aceptado que vaya sin cifrar.
    pub en_claro: bool,
    /// Se pidió con la búsqueda privada puesta: una web o un vídeo se miran y se bajan por Tor. A un torrent no le hace nada.
    pub por_tor: bool,
    /// Se pidió así, y la persona ha dicho que vaya por su conexión.
    pub por_la_normal: bool,
}

impl Modo {
    /// El gestor con el que hay que mirarla y añadirla.
    pub fn motores(&self, motores: &EngineManager) -> EngineManager {
        motores
            .en_pausa(self.en_pausa)
            .en_claro(self.en_claro)
            .por_tor(self.por_tor)
            .por_la_normal(self.por_la_normal)
    }

    /// ¿Hay que saber qué trae el torrent antes de añadirlo?
    pub fn mira_dentro(&self, nunca: &[String]) -> bool {
        self.elegidos.is_some() || !nunca.is_empty()
    }

    /// Deja en un torrent ya mirado solo lo que se quiere.
    pub fn elegir(&self, mirado: &mut TorrentMirado, nunca: &[String]) {
        let quiere = |i: usize| self.elegidos.as_ref().is_none_or(|e| e.contains(&i));
        let suyos: Vec<usize> = mirado
            .contenido
            .iter()
            .filter(|(i, ruta)| {
                // Lo que se marca a mano manda sobre lo que no se quiere nunca.
                self.elegidos.is_some() && quiere(*i)
                    || self.elegidos.is_none() && !no_se_quiere(ruta, nunca)
            })
            .map(|(i, _)| *i)
            .collect();
        mirado.elegir(&suyos);
    }
}

/// ¿Es de los que no se bajan nunca? `*` vale por cualquier cosa, y sin él basta con que acabe así: «.nfo».
pub fn no_se_quiere(ruta: &std::path::Path, nunca: &[String]) -> bool {
    let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
    let nombre = crate::formato::llano(&nombre);
    nunca.iter().any(|p| {
        let p = crate::formato::llano(p.trim());
        if p.is_empty() {
            false
        } else if p.contains('*') {
            casa(&p, &nombre)
        } else {
            nombre.ends_with(&p)
        }
    })
}

/// ¿Casa `nombre` con un patrón con `*`?
fn casa(patron: &str, nombre: &str) -> bool {
    let trozos: Vec<&str> = patron.split('*').collect();
    let (Some(primero), Some(ultimo)) = (trozos.first(), trozos.last()) else {
        return false;
    };
    let Some(resto) = nombre.strip_prefix(primero) else {
        return false;
    };
    let mut resto = resto;
    for trozo in &trozos[1..trozos.len() - 1] {
        let Some(i) = resto.find(trozo) else {
            return false;
        };
        resto = &resto[i + trozo.len()..];
    }
    resto.ends_with(ultimo)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_que_no_se_quiere_nunca_se_reconoce_por_el_final_o_con_asteriscos() {
        let nunca = [
            ".nfo".to_owned(),
            "*sample*".to_owned(),
            "Léeme*.txt".to_owned(),
            " ".to_owned(),
        ];
        let no = |r: &str| no_se_quiere(std::path::Path::new(r), &nunca);
        for ruta in ["a/Peli.NFO", "Sample/peli-SAMPLE.mkv", "leeme ya.txt"] {
            assert!(no(ruta), "{ruta}");
        }
        for ruta in ["nfo.mkv", "sample/peli.mkv", "leeme.pdf", "a.txt"] {
            assert!(!no(ruta), "{ruta}");
        }
    }

    #[test]
    fn lo_guardado_por_otra_version_se_lee() {
        let leido: Modo = serde_json::from_str("{}").expect("vacío");
        assert_eq!(leido, Modo::default());
        let leido: Modo =
            serde_json::from_str(r#"{"en_pausa":true,"nuevo":1}"#).expect("con algo más");
        assert!(leido.en_pausa);
    }
}
