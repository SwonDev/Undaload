//! Qué se puede leer de lo que sirve una web, además de sus páginas: un PDF, un libro, un documento o una hoja. Lo dicen sus
//! cabeceras y su dirección; de leerlo se encarga el taller, encerrado.

/// Lo más que se trae de una web para leerlo.
pub const MAX_DE_WEB: usize = 64 << 20;

/// ¿Es algo que se lee como un documento? Lo dicen sus cabeceras y su dirección.
#[must_use]
pub fn es_de_leer(tipo: Option<&str>, disposicion: Option<&str>, direccion: &str) -> bool {
    let nombre = nombre_de(tipo, disposicion, direccion);
    nombre
        .rsplit_once('.')
        .is_some_and(|(_, e)| SE_LEEN.contains(&e))
}

/// Lo que se lee con sentido. Ni programas, ni imágenes, ni un comprimido con más cosas dentro.
const SE_LEEN: [&str; 38] = [
    "pdf", "ps", "eps", "xps", "oxps", "djvu", "epub", "mobi", "azw", "azw3", "fb2", "chm", "lit",
    "doc", "docx", "docm", "dotx", "odt", "ott", "fodt", "rtf", "wps", "wri", "hwp", "hwpx", "xls",
    "xlsx", "xlsm", "xlsb", "ods", "fods", "csv", "tsv", "pptx", "odp", "odg", "vsdx", "srt",
];

/// Cómo se llama lo que manda una web: lo dice ella, su dirección o, si ninguna da una extensión que se conozca, el tipo.
/// Es solo para saber cómo leerlo: no se usa como ruta.
#[must_use]
pub fn nombre_de(tipo: Option<&str>, disposicion: Option<&str>, direccion: &str) -> String {
    const TIPOS: [(&str, &str); 24] = [
        ("application/pdf", "pdf"),
        ("application/x-pdf", "pdf"),
        ("application/postscript", "ps"),
        ("application/oxps", "xps"),
        ("application/vnd.ms-xpsdocument", "xps"),
        ("image/vnd.djvu", "djvu"),
        ("application/epub+zip", "epub"),
        ("application/x-mobipocket-ebook", "mobi"),
        ("application/x-fictionbook+xml", "fb2"),
        ("application/msword", "doc"),
        (
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            "docx",
        ),
        ("application/vnd.oasis.opendocument.text", "odt"),
        ("application/rtf", "rtf"),
        ("text/rtf", "rtf"),
        ("application/x-hwp", "hwp"),
        ("application/vnd.ms-excel", "xls"),
        (
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            "xlsx",
        ),
        ("application/vnd.oasis.opendocument.spreadsheet", "ods"),
        ("text/csv", "csv"),
        ("text/tab-separated-values", "tsv"),
        (
            "application/vnd.openxmlformats-officedocument.presentationml.presentation",
            "pptx",
        ),
        ("application/vnd.oasis.opendocument.presentation", "odp"),
        ("application/vnd.oasis.opendocument.graphics", "odg"),
        ("application/x-subrip", "srt"),
    ];
    let limpio = |n: &str| -> String {
        let n = n.rsplit(['/', '\\']).next().unwrap_or_default();
        let n: String = n.chars().filter(|c| !c.is_control()).take(200).collect();
        n.trim().trim_matches('"').to_lowercase()
    };
    let conocido = |n: &String| {
        n.rsplit_once('.')
            .is_some_and(|(antes, e)| !antes.is_empty() && SE_LEEN.contains(&e))
    };
    let dicho = disposicion.and_then(|d| {
        let campo = |cual: &str| {
            d.split(';').find_map(|t| {
                let (n, v) = t.split_once('=')?;
                n.trim()
                    .eq_ignore_ascii_case(cual)
                    .then(|| v.trim().to_owned())
            })
        };
        // La que va con su codificación manda, si la hay: «UTF-8\'\'acta%20final.pdf».
        campo("filename*")
            .and_then(|v| v.rsplit_once('\'').map(|(_, n)| descifrada(n)))
            .or_else(|| campo("filename"))
    });
    let de_la_web = dicho.map(|n| limpio(&n)).filter(conocido);
    let de_la_ruta = || {
        let camino = direccion
            .split(['?', '#'])
            .next()?
            .split_once("://")?
            .1
            .split_once('/')?
            .1;
        Some(limpio(&descifrada(camino))).filter(conocido)
    };
    let del_tipo = || {
        let suyo = tipo?.split(';').next()?.trim().to_ascii_lowercase();
        let (_, extension) = TIPOS.iter().find(|(t, _)| *t == suyo)?;
        Some(format!("documento.{extension}"))
    };
    // Lo que se dice que es una página es una página, se llame como se llame.
    if tipo.is_some_and(|t| t.trim_start().to_ascii_lowercase().starts_with("text/html")) {
        return "pagina.html".to_owned();
    }
    del_tipo()
        .or(de_la_web)
        .or_else(de_la_ruta)
        .unwrap_or_default()
}

/// «acta%20final» es «acta final».
fn descifrada(t: &str) -> String {
    let b = t.as_bytes();
    let (mut sale, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        let suyo = (b[i] == b'%')
            .then(|| {
                t.get(i + 1..i + 3)
                    .and_then(|h| u8::from_str_radix(h, 16).ok())
            })
            .flatten();
        sale.push(suyo.unwrap_or(b[i]));
        i += if suyo.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&sale).into_owned()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn de_lo_que_sirve_una_web_se_sabe_si_se_lee_y_como() {
        let pdf = Some("application/pdf");
        let suelto = Some("application/octet-stream");
        for (tipo, disposicion, direccion, nombre) in [
            (pdf, None, "https://a.example/ver?id=3", "documento.pdf"),
            (
                Some("Application/PDF; charset=binary"),
                None,
                "https://a.example/",
                "documento.pdf",
            ),
            (
                suelto,
                None,
                "https://a.example/actas/Acta%20final.PDF?v=2",
                "acta final.pdf",
            ),
            (
                suelto,
                Some("attachment; filename=\"Ventas 2026.xlsx\""),
                "https://a.example/baja",
                "ventas 2026.xlsx",
            ),
            (
                suelto,
                Some("attachment; filename=x.bin; filename*=UTF-8''cr%C3%B3nica.docx"),
                "https://a.example/b",
                "crónica.docx",
            ),
            // No sirve de ruta: ni hacia arriba ni con carpetas.
            (
                suelto,
                Some("attachment; filename=\"../../casa/acta.pdf\""),
                "https://a.example/b",
                "acta.pdf",
            ),
            (None, None, "https://a.example/libro.epub#c2", "libro.epub"),
        ] {
            assert_eq!(nombre_de(tipo, disposicion, direccion), nombre);
            assert!(es_de_leer(tipo, disposicion, direccion), "{direccion}");
        }
        for (tipo, disposicion, direccion) in [
            (
                Some("text/html; charset=utf-8"),
                None,
                "https://a.example/acta.pdf",
            ),
            (
                suelto,
                Some("attachment; filename=instala.dmg"),
                "https://a.example/acta.pdf%2Finstala.dmg",
            ),
            (Some("application/zip"), None, "https://a.example/todo.zip"),
            (Some("image/png"), None, "https://a.example/foto"),
            (None, None, "https://a.example/.pdf"),
            (None, None, "https://pdf"),
        ] {
            assert!(!es_de_leer(tipo, disposicion, direccion), "{direccion}");
        }
    }
}
