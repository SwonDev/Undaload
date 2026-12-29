//! Direcciones que llevan un usuario y una contraseña: `ftp://ana:secreto@servidor/archivo`.
//!
//! Sirven mientras la app está abierta. Nada de lo que se escribe en el disco las lleva: ni la lista de descargas,
//! ni los recibos, ni lo que espera a entrar.

use std::borrow::Cow;
use std::path::Path;

use serde_json::Value;

const ESQUEMAS: [&str; 5] = ["http", "https", "ftp", "ftps", "sftp"];

/// El texto con sus direcciones sin usuario ni contraseña. Un usuario solo también se va: hay sitios en los que es
/// la clave.
#[must_use]
pub fn sin_credenciales(texto: &str) -> Cow<'_, str> {
    let mut limpio = String::new();
    let mut hecho = 0;
    for (i, _) in texto.match_indices("://") {
        let esquema = texto[..i]
            .rsplit(|c: char| !c.is_ascii_alphanumeric())
            .next()
            .unwrap_or_default();
        if i < hecho || !ESQUEMAS.iter().any(|e| esquema.eq_ignore_ascii_case(e)) {
            continue;
        }
        // Al leer una dirección, las barras de más se saltan.
        let desde = i + 3;
        let desde =
            desde + texto[desde..].len() - texto[desde..].trim_start_matches(['/', '\\']).len();
        let fin = texto[desde..]
            .find(|c: char| matches!(c, '/' | '\\' | '?' | '#') || c.is_whitespace())
            .map_or(texto.len(), |n| desde + n);
        if let Some(arroba) = texto[desde..fin].rfind('@') {
            limpio.push_str(&texto[hecho..desde]);
            hecho = desde + arroba + 1;
        }
    }
    if hecho == 0 {
        return Cow::Borrowed(texto);
    }
    limpio.push_str(&texto[hecho..]);
    Cow::Owned(limpio)
}

/// ¿Lleva usuario o contraseña?
#[must_use]
pub fn lleva(url: &str) -> bool {
    matches!(sin_credenciales(url), Cow::Owned(_))
}

/// Se las quita a todos los textos de un valor. Dice si había alguna.
pub fn limpiar(v: &mut Value) -> bool {
    match v {
        Value::String(texto) => {
            let Cow::Owned(limpio) = sin_credenciales(texto) else {
                return false;
            };
            *texto = limpio;
            true
        }
        Value::Array(varios) => varios.iter_mut().fold(false, |ya, v| limpiar(v) | ya),
        Value::Object(campos) => campos.values_mut().fold(false, |ya, v| limpiar(v) | ya),
        _ => false,
    }
}

/// Limpia lo que dejó escrito una versión que sí las guardaba: el archivo y su copia de antes.
pub fn purgar(ruta: &Path) {
    for ruta in [ruta.to_owned(), crate::guardado::anterior(ruta)] {
        let Ok(datos) = std::fs::read(&ruta) else {
            continue;
        };
        let Ok(mut v) = serde_json::from_slice::<Value>(&datos) else {
            continue;
        };
        if limpiar(&mut v)
            && let Err(e) = crate::guardado::guardar(&ruta, format!("{v:#}").as_bytes())
        {
            undaload_sistema::diario::anotar("credenciales", e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_van_las_credenciales_y_se_queda_lo_demas() {
        for (con, sin) in [
            ("ftp://ana:secreto@f.example/a.iso", "ftp://f.example/a.iso"),
            ("sftp://ana:secreto@f.example/a", "sftp://f.example/a"),
            ("ftps://ana@f.example/a", "ftps://f.example/a"),
            (
                "https://ana:secreto@w.example:8443/a?x=1#y",
                "https://w.example:8443/a?x=1#y",
            ),
            ("HTTPS://token@w.example", "HTTPS://w.example"),
            // Con una arroba en la contraseña, y con barras de más.
            ("http://ana:se@cre@to@w.example/a", "http://w.example/a"),
            ("ftp:////ana:secreto@f.example/a", "ftp:////f.example/a"),
            (
                "falló ftp://a:b@c.example/d y https://e:f@g.example",
                "falló ftp://c.example/d y https://g.example",
            ),
        ] {
            assert_eq!(sin_credenciales(con), sin);
            assert!(lleva(con));
        }
        for igual in [
            "https://video.example/@canal/algo",
            "https://w.example/a?correo=ana@b.example",
            "ed2k://|file|una@cosa.mkv|10|0123456789abcdef0123456789abcdef|/",
            "ana@b.example",
            "",
        ] {
            assert_eq!(sin_credenciales(igual), igual);
            assert!(!lleva(igual));
        }
    }

    #[test]
    fn lo_guardado_por_otra_version_se_limpia_tambien_en_su_copia() {
        let base =
            std::env::temp_dir().join(format!("undaload-credenciales-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("carpeta");
        let ruta = base.join("lista.json");
        let copia = crate::guardado::anterior(&ruta);
        for r in [&ruta, &copia] {
            let lista = r#"{"descargas":[{"url":"ftp://ana:secreto@f.example/a","espejos":["http://b:secreto@g.example/a"]}]}"#;
            std::fs::write(r, lista).expect("lista");
        }
        purgar(&ruta);
        for r in [&ruta, &copia] {
            let hay = std::fs::read_to_string(r).expect("sigue");
            assert!(
                !hay.contains("secreto") && hay.contains("ftp://f.example/a"),
                "{hay}"
            );
        }
        let _ = std::fs::remove_dir_all(base);
    }
}
