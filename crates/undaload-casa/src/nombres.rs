//! Los nombres que vienen de fuera: de aparatos, de archivos y de carpetas.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use undaload_engines::directa::sanear_nombre;
use undaload_sistema::letras::no_ocupa;
use unicode_normalization::UnicodeNormalization as _;

/// Carpetas dentro de carpetas que se admiten. Más hondo solo va quien quiere molestar.
const HONDO: usize = 24;
/// Lo que admite macOS en una ruta es 1.024, y delante va la carpeta de la persona.
const LARGO: usize = 700;

/// Para ponerlo entre etiquetas o en un atributo. Lo que XML no admite se quita: un título de fuera no puede romper
/// lo que se manda ni meter en ello otra entrada.
pub(crate) fn para_xml(texto: &str) -> String {
    let mut sale = String::with_capacity(texto.len());
    for c in texto.chars() {
        match c {
            '&' => sale.push_str("&amp;"),
            '<' => sale.push_str("&lt;"),
            '>' => sale.push_str("&gt;"),
            '"' => sale.push_str("&quot;"),
            '\u{fffe}' | '\u{ffff}' => {}
            c if c.is_control() => sale.push(' '),
            c => sale.push(c),
        }
    }
    sale
}

/// Un texto de otro para enseñarlo: en una línea, sin caracteres que no se ven ni que lo den la vuelta, y sin
/// pasarse de largo.
#[must_use]
pub fn limpio(texto: &str, largo: usize) -> String {
    let visibles = texto
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !c.is_control() && !no_ocupa(*c));
    let junto: String = visibles.take(largo * 4).collect();
    let mut dicho = String::new();
    for palabra in junto.split_whitespace() {
        if !dicho.is_empty() {
            dicho.push(' ');
        }
        dicho.push_str(palabra);
    }
    if dicho.chars().count() > largo {
        dicho = dicho.chars().take(largo.saturating_sub(1)).collect();
        dicho.push('…');
    }
    dicho
}

/// Da a cada archivo su sitio dentro de la carpeta de un envío. Nada sale de ella, y no hay dos en el mismo.
#[derive(Debug, Default)]
pub(crate) struct Sitios {
    archivos: HashSet<String>,
    carpetas: HashSet<String>,
    /// Con qué número va el siguiente que se llame igual.
    repetidos: HashMap<String, usize>,
}

impl Sitios {
    /// Conserva las carpetas de dentro. Nada si está más hondo o es más largo de lo que se admite, o
    /// si es de lo que no se recibe.
    pub fn dar(&mut self, crudo: &str) -> Option<PathBuf> {
        if crudo.len() > 4 * LARGO || undaload_engines::veto::alguno([crudo]) {
            return None;
        }
        let trozos: Vec<String> = crudo
            .split(['/', '\\'])
            .filter(|t| !matches!(t.trim(), "" | "." | ".."))
            .map(|t| sanear_nombre(&t.nfc().collect::<String>()))
            .collect();
        let (nombre, carpetas) = trozos.split_last()?;
        if carpetas.len() > HONDO || trozos.iter().map(|t| t.len() + 1).sum::<usize>() > LARGO {
            return None;
        }
        let mut dentro = PathBuf::new();
        for carpeta in carpetas {
            // Donde ya hay un archivo no cabe una carpeta con su nombre.
            dentro = self.libre(&dentro, carpeta, Clase::Carpeta);
            self.carpetas.insert(clave(&dentro));
        }
        let ruta = self.libre(&dentro, nombre, Clase::Archivo);
        self.archivos.insert(clave(&ruta));
        Some(ruta)
    }

    /// Como [`dar`](Self::dar), para lo que ya es de este Mac y tiene que salir sí o sí: si la ruta no se admite por larga o
    /// por honda, se queda en su primera carpeta, sin las de en medio.
    pub fn dar_siempre(&mut self, crudo: &str) -> PathBuf {
        if let Some(ruta) = self.dar(crudo) {
            return ruta;
        }
        let corta = crudo.split_once('/').and_then(|(carpeta, resto)| {
            let nombre = resto.rsplit('/').next()?;
            self.dar(&format!("{carpeta}/{nombre}"))
        });
        corta.unwrap_or_else(|| {
            let ruta = self.libre(std::path::Path::new(""), "archivo", Clase::Archivo);
            self.archivos.insert(clave(&ruta));
            ruta
        })
    }

    fn libre(&mut self, dentro: &std::path::Path, nombre: &str, clase: Clase) -> PathBuf {
        let primera = dentro.join(nombre);
        let cual = clave(&primera);
        let cogido = |s: &Self, cual: &str| {
            s.archivos.contains(cual) || clase == Clase::Archivo && s.carpetas.contains(cual)
        };
        if !cogido(self, &cual) {
            return primera;
        }
        let (base, extension) = match nombre.rsplit_once('.') {
            Some((b, e)) if clase == Clase::Archivo && !b.is_empty() => (b, format!(".{e}")),
            _ => (nombre, String::new()),
        };
        let mut n = self.repetidos.get(&cual).copied().unwrap_or(2);
        let ruta = loop {
            let otra = dentro.join(format!("{base}-{n}{extension}"));
            n += 1;
            if !cogido(self, &clave(&otra)) {
                break otra;
            }
        };
        if clase == Clase::Archivo {
            self.repetidos.insert(cual, n);
        }
        ruta
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Clase {
    Archivo,
    Carpeta,
}

/// Para el disco del Mac, dos nombres que solo cambian en mayúsculas son el mismo.
fn clave(ruta: &std::path::Path) -> String {
    ruta.to_string_lossy().to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Component, Path};

    #[test]
    fn ningun_nombre_sale_de_la_carpeta() {
        let largo = "a".repeat(400);
        for malo in [
            "../../etc/passwd",
            "/etc/passwd",
            "..\\..\\Windows\\system32\\x.dll",
            "a/../../../b",
            "~/.ssh/authorized_keys",
            "....//....//x",
            "\0/\0",
            "C:\\x",
            " .. / .. /x",
            "\u{202e}gpj.exe",
            ".bashrc",
            largo.as_str(),
        ] {
            let ruta = Sitios::default().dar(malo).unwrap();
            assert!(
                ruta.components().all(|c| matches!(c, Component::Normal(_))),
                "{malo:?} → {ruta:?}"
            );
            for trozo in &ruta {
                let t = trozo.to_string_lossy();
                assert!(!t.starts_with('.') && t.len() <= 200, "{malo:?} → {t}");
                assert!(!t.contains(['\0', '\u{202e}']));
            }
        }
        for nada in ["", "/", "../..", ". / ."] {
            assert_eq!(Sitios::default().dar(nada), None, "{nada:?}");
        }
        assert_eq!(Sitios::default().dar(&"a/".repeat(60)), None);
        assert_eq!(Sitios::default().dar(&"x".repeat(1 << 20)), None);
    }

    #[test]
    fn las_carpetas_se_conservan_y_los_repetidos_no_se_pisan() {
        let mut s = Sitios::default();
        let mut dar = |n: &str| s.dar(n).unwrap().to_string_lossy().into_owned();
        assert_eq!(dar("Fotos/2026/una.jpg"), "Fotos/2026/una.jpg");
        assert_eq!(dar("Fotos/2026/UNA.jpg"), "Fotos/2026/UNA-2.jpg");
        assert_eq!(dar("Fotos/2026/una.jpg"), "Fotos/2026/una-3.jpg");
        // «é» suelta y «é» en dos piezas son el mismo nombre en el disco.
        assert_eq!(dar("caf\u{e9}"), "café");
        assert_eq!(dar("cafe\u{301}"), "café-2");
        // Un archivo donde ya hay una carpeta, y al revés.
        assert_eq!(dar("Fotos"), "Fotos-2");
        assert_eq!(dar("café/x"), "café-3/x");
        assert_eq!(dar("café/y"), "café-3/y");
    }

    #[test]
    fn lo_que_no_cabe_se_acorta_y_se_numera() {
        let mut s = Sitios::default();
        let mut dar = |n: &str| s.dar_siempre(n).to_string_lossy().into_owned();
        let larga = |c: &str| format!("Viaje/{}/día.bin", vec![c.repeat(100); 8].join("/"));
        assert_eq!(dar("Viaje/día.bin"), "Viaje/día.bin");
        assert_eq!(dar(&larga("a")), "Viaje/día-2.bin");
        assert_eq!(dar(&larga("b")), "Viaje/día-3.bin");
        let honda = format!("Viaje/{}DÍA.bin", "a/".repeat(HONDO));
        assert_eq!(dar(&honda), "Viaje/DÍA-4.bin");
        // Los nombres más largos que admite el disco.
        let mucho = format!("{}/{}.txt", "ñ".repeat(255), "漢".repeat(251));
        assert!(dar(&format!("{mucho}/{mucho}")).len() <= LARGO);
        assert_eq!(dar(""), "archivo");
        assert_eq!(dar("/"), "archivo-2");
    }

    #[test]
    fn diez_mil_iguales_no_tardan() {
        let mut s = Sitios::default();
        let antes = std::time::Instant::now();
        for _ in 0..10_000 {
            s.dar("a.txt").unwrap();
        }
        assert!(antes.elapsed().as_secs() < 5);
        assert!(s.archivos.contains(&clave(Path::new("a-10000.txt"))));
    }

    #[test]
    fn el_nombre_de_un_aparato_se_ensena_sin_trampas() {
        assert_eq!(limpio("  iPhone\n de\t Ana ", 40), "iPhone de Ana");
        assert_eq!(limpio("a\u{202e}b\u{200b}c\0", 40), "abc");
        assert_eq!(limpio(&"ñ".repeat(100), 10), format!("{}…", "ñ".repeat(9)));
        assert_eq!(limpio("\u{200b}", 10), "");
    }
}
