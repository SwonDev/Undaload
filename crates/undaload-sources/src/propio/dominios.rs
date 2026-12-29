//! De quién es un dominio. Bajo «org.uk» o «github.io» registra cualquiera: lo dice la lista de publicsuffix.org, que es MPL-2.0 y va
//! entera; la rehace `scripts/dominios.py`. Va como datos y no como código, que ocuparía veinte veces más.

use std::io::Read as _;
use std::sync::LazyLock;

static COMPRIMIDA: &[u8] = include_bytes!("../../datos/dominios.txt.gz");

/// Se lee la primera vez que hace falta.
static LISTA: LazyLock<Lista> = LazyLock::new(Lista::leer);

struct Lista {
    /// Una regla por línea, por orden.
    texto: String,
    /// Dónde empieza cada una.
    lineas: Vec<u32>,
}

impl Lista {
    fn leer() -> Self {
        const TOPE: u64 = 1024 * 1024;
        let mut texto = String::new();
        // Va dentro de la app y una prueba la lee: no falla. Sin ella, cada dominio serían sus dos últimos nombres.
        if let Err(e) = flate2::read::GzDecoder::new(COMPRIMIDA)
            .take(TOPE)
            .read_to_string(&mut texto)
        {
            undaload_sistema::diario::anotar("fuentes", e);
        }
        let mut lineas = Vec::new();
        let mut aqui = 0;
        for linea in texto.split_inclusive('\n') {
            if !linea.starts_with('#') {
                // Caben de sobra: la lista no pasa de `TOPE`.
                lineas.push(aqui as u32);
            }
            aqui += linea.len();
        }
        Self { texto, lineas }
    }

    fn tiene(&self, regla: &str) -> bool {
        let linea = |i: u32| self.texto[i as usize..].lines().next().unwrap_or_default();
        self.lineas
            .binary_search_by(|i| linea(*i).cmp(regla))
            .is_ok()
    }
}

/// El dominio que registró alguien, dentro de ese nombre: de «catalogo.museo.org.uk», «museo.org.uk». Nada si él mismo es de los que se
/// reparten. En minúsculas y como va por la red.
pub(super) fn registrado(nombre: &str) -> Option<&str> {
    // Dónde empieza cada trozo, del nombre entero al último.
    let empiezan: Vec<usize> = std::iter::once(0)
        .chain(nombre.match_indices('.').map(|(i, _)| i + 1))
        .collect();
    let desde = |i: usize| empiezan.get(i).map(|e| &nombre[*e..]);
    // Manda la regla más larga. Una con «!» dice que ese, y no lo de debajo, ya es de alguien.
    for i in 0..empiezan.len() {
        let este = desde(i)?;
        if LISTA.tiene(&format!("!{este}")) {
            return Some(este);
        }
        let de_todos = LISTA.tiene(este)
            || desde(i + 1).is_some_and(|resto| LISTA.tiene(&format!("*.{resto}")));
        // El último se reparte siempre, esté o no en la lista.
        if de_todos || i + 1 == empiezan.len() {
            return desde(i.checked_sub(1)?).filter(|d| !d.starts_with('.'));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_dominio_es_de_quien_lo_registra() {
        assert!(LISTA.lineas.len() > 9_000);
        for (nombre, suyo) in [
            ("catalogo.museo.org.uk", Some("museo.org.uk")),
            ("museo.org", Some("museo.org")),
            ("www.a.github.io", Some("a.github.io")),
            ("github.io", None),
            ("org.uk", None),
            ("com", None),
            ("uno.dos.kyoto.jp", Some("dos.kyoto.jp")),
            // «*.ck» con su excepción.
            ("algo.ck", None),
            ("museo.algo.ck", Some("museo.algo.ck")),
            ("a.www.ck", Some("www.ck")),
            ("www.ck", Some("www.ck")),
            // Con letras de otro alfabeto, como va por la red: «公司.cn».
            ("a.xn--55qx5d.cn", Some("a.xn--55qx5d.cn")),
            // Terminaciones que no están.
            ("www.museo.prueba", Some("museo.prueba")),
            ("nas", None),
            ("", None),
            (".com", None),
        ] {
            assert_eq!(registrado(nombre), suyo, "{nombre}");
        }
    }

    /// Lo que se dice en Licencias es de cuándo es la que va dentro.
    #[test]
    fn se_dice_de_cuando_es() {
        let fecha = LISTA
            .texto
            .lines()
            .next()
            .and_then(|l| l.strip_prefix("# "));
        let licencias = include_str!("../../../../scripts/licencias.py");
        let suya = licencias
            .split_once("https://publicsuffix.org\"")
            .expect("consta")
            .0;
        let version = suya.rsplit_once("\"version\": \"").expect("versión").1;
        assert_eq!(version.split('"').next(), fecha);
    }
}
