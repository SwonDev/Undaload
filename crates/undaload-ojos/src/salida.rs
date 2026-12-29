//! Lo que una página quiere mandar después de haber escrito en ella: qué lleva, y si se entiende entero.
//!
//! No se busca solo lo escrito, que se puede disfrazar. Se mira al revés: cada valor tiene que ser algo que se ha escrito o
//! algo que la página ya tenía antes. Lo que no se explique así cuenta como que no se ha podido leer.

use std::collections::HashSet;

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD_NO_PAD, URL_SAFE_NO_PAD};
use serde_json::Value;
use url::form_urlencoded;

use crate::red::Pide;

/// Una petición que está parada.
#[derive(Clone, PartialEq, Eq)]
pub struct Salida {
    /// La reconoce a ella, con esos bytes. Si la página la cambia, es otra.
    pub numero: u64,
    pub metodo: String,
    /// A qué web va de verdad.
    pub sitio: String,
    pub direccion: String,
    /// Todo lo que lleva, con el nombre que le da la página: en la dirección, en el cuerpo, en sus cabeceras y en sus galletas.
    pub datos: Vec<(String, String)>,
    /// Se ha podido leer y explicar entero.
    pub entera: bool,
    /// Sale de algo que se acaba de tocar.
    pub del_toque: bool,
}

// Lleva lo que ha escrito la persona: no puede acabar en un registro por escribirla con `{:?}`.
impl std::fmt::Debug for Salida {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Salida")
            .field("numero", &self.numero)
            .field("metodo", &self.metodo)
            .field("entera", &self.entera)
            .field("del_toque", &self.del_toque)
            .finish_non_exhaustive()
    }
}

/// Las que pone el propio navegador en cualquier petición.
const CORRIENTES: [&str; 14] = [
    "accept",
    "accept-language",
    "cache-control",
    "content-type",
    "cookie",
    "origin",
    "pragma",
    "priority",
    "purpose",
    "referer",
    "sec-gpc",
    "upgrade-insecure-requests",
    "user-agent",
    "x-requested-with",
];

/// Lo que se ha escrito en esta sesión que es de la persona, y lo que la página tenía antes.
#[derive(Default)]
pub(crate) struct Escrito {
    textos: Vec<String>,
    /// Los archivos que se han puesto en ella, con su nombre.
    archivos: Vec<(String, Vec<u8>)>,
    /// Cómo estaban hechas las páginas, en llano.
    conocido: String,
    /// Las galletas que ha puesto un servidor, y no un guion.
    galletas: HashSet<String>,
}

impl Escrito {
    /// ¿Hay algo suyo escrito? Desde entonces no sale nada sin explicar, hasta que se cierre.
    pub fn hay(&self) -> bool {
        !self.textos.is_empty()
    }

    pub fn cuantos(&self) -> usize {
        self.textos.len()
    }

    pub fn apuntar(&mut self, texto: &str) {
        self.textos.push(llano(texto));
    }

    pub fn apuntar_archivo(&mut self, nombre: &str, que: &[u8]) {
        self.apuntar(nombre);
        self.archivos.push((nombre.to_owned(), que.to_vec()));
    }

    /// Lo que hay en una página. Lo de después de escribir solo cuenta si viene de un servidor.
    pub fn conocer(&mut self, html: &str) {
        const MAX: usize = 24 * 1024 * 1024;
        if self.conocido.len() + html.len() < MAX {
            self.conocido.push('\n');
            self.conocido.push_str(&llano(html));
        }
    }

    pub fn de_un_servidor(&mut self, galleta: &str) {
        let suya = galleta.split(';').next().unwrap_or_default().trim();
        self.galletas.insert(suya.to_owned());
    }

    /// Los números de los textos que lleva esa petición a la vista, también en base64.
    pub fn lleva(&self, pide: &Pide) -> Vec<usize> {
        let mut todo = descifrar(pide.url.as_str());
        for (n, v) in &pide.cabeceras {
            todo.push('\n');
            todo.push_str(n);
            todo.push_str(&descifrar(v));
        }
        if let Some(cuerpo) = &pide.cuerpo {
            todo.push('\n');
            todo.push_str(&descifrar(&String::from_utf8_lossy(cuerpo)));
        }
        let mut dentro = llano(&todo);
        let trozos = todo.split(|c: char| !(c.is_ascii_alphanumeric() || "+/-_".contains(c)));
        for t in trozos.filter(|t| t.len() >= 4) {
            let abierto = STANDARD_NO_PAD
                .decode(t)
                .or_else(|_| URL_SAFE_NO_PAD.decode(t));
            if let Some(t) = abierto.ok().and_then(|b| String::from_utf8(b).ok()) {
                dentro.push('\n');
                dentro.push_str(&llano(&t));
            }
        }
        let esta = |t: &String| !t.is_empty() && dentro.contains(t.as_str());
        (0..self.textos.len())
            .filter(|i| esta(&self.textos[*i]))
            .collect()
    }

    /// Todo lo que lleva, y si se explica entero.
    pub fn leer(&self, pide: &Pide) -> (Vec<(String, String)>, bool) {
        let mut datos: Vec<(String, String)> = pide
            .url
            .query_pairs()
            .map(|(n, v)| (n.into_owned(), v.into_owned()))
            .collect();
        let mut entera = true;
        if let Some(cuerpo) = &pide.cuerpo {
            match self.del_cuerpo(pide.dice("content-type").unwrap_or_default(), cuerpo) {
                Some(suyos) => datos.extend(suyos),
                None => entera = false,
            }
        } else if !["GET", "HEAD", "OPTIONS"].contains(&pide.metodo.as_str()) {
            // Puede ir en un flujo, que no se ve y no se distingue de nada.
            entera = false;
        }
        for (n, v) in &pide.cabeceras {
            if !CORRIENTES.contains(&n.to_ascii_lowercase().as_str()) {
                datos.push((n.clone(), v.clone()));
            }
        }
        let galletas = pide.dice("cookie").unwrap_or_default();
        for g in galletas.split("; ").filter(|g| !g.is_empty()) {
            if !self.galletas.contains(g) {
                let (n, v) = g.split_once('=').unwrap_or((g, ""));
                datos.push((n.to_owned(), v.to_owned()));
            }
        }
        entera &= datos
            .iter()
            .all(|(n, v)| self.se_explica(v) && self.nombre_corriente(n));
        // Un dato también cabe en la ruta y en el nombre del servidor.
        let suya = pide.url.host_str().unwrap_or_default();
        let ruta = pide.url.path();
        let conocida = ruta == "/" || self.conocido.contains(&llano(ruta));
        if !conocida || !self.lleva(&solo_la_ruta(pide)).is_empty() {
            datos.push((suya.to_owned(), format!("{suya}{ruta}")));
            entera &=
                self.nombre_corriente(suya) && self.ruta_con_lo_escrito(&llano(&descifrar(ruta)));
        }
        (datos, entera)
    }

    /// Los campos de un cuerpo. Nada si no se entiende: comprimido, cifrado o con un archivo que no se ha puesto.
    fn del_cuerpo(&self, clase: &str, cuerpo: &[u8]) -> Option<Vec<(String, String)>> {
        let clase_llana = clase.to_ascii_lowercase();
        if clase_llana.starts_with("multipart/form-data") {
            let (_, corte) = clase.split_once("boundary=")?;
            return self.de_trozos(cuerpo, corte.trim_matches('"'));
        }
        let texto = std::str::from_utf8(cuerpo).ok()?;
        if let Ok(json) = serde_json::from_str::<Value>(texto) {
            let mut datos = Vec::new();
            de_json("", &json, &mut datos, 0)?;
            return Some(datos);
        }
        if texto.chars().any(|c| c.is_control() && !c.is_whitespace()) {
            return None;
        }
        // Un formulario en texto corriente: un campo en cada renglón.
        if clase_llana.starts_with("text/plain") {
            let campos: Option<Vec<_>> = texto.lines().map(|l| l.split_once('=')).collect();
            if let Some(campos) = campos.filter(|c| !c.is_empty()) {
                let suyos = campos.into_iter();
                return Some(suyos.map(|(n, v)| (n.to_owned(), v.to_owned())).collect());
            }
        }
        let de_formulario = clase_llana.starts_with("application/x-www-form-urlencoded")
            || texto.contains('=') && !texto.contains(char::is_whitespace);
        Some(if de_formulario {
            form_urlencoded::parse(texto.as_bytes())
                .map(|(n, v)| (n.into_owned(), v.into_owned()))
                .collect()
        } else {
            vec![(String::new(), texto.to_owned())]
        })
    }

    /// Un formulario por trozos. De un archivo se dice su nombre, si es byte a byte el que se puso; si es otro, no se lee.
    fn de_trozos(&self, cuerpo: &[u8], corte: &str) -> Option<Vec<(String, String)>> {
        let mut datos = Vec::new();
        let separa = format!("\r\n--{corte}");
        // El primero va sin salto delante.
        let mut resto = cuerpo.strip_prefix(format!("--{corte}").as_bytes())?;
        while let Some(trozo) = resto.strip_prefix(b"\r\n") {
            let (cabeceras, valor) = partir(trozo, b"\r\n\r\n")?;
            let (valor, sigue) = partir(valor, separa.as_bytes())?;
            resto = sigue;
            let cabeceras = std::str::from_utf8(cabeceras).ok()?;
            let nombre = cabeceras.split_once("name=\"")?.1.split_once('"')?.0;
            let de_archivo = cabeceras.contains("filename=\"") && !valor.is_empty();
            let valor = if de_archivo {
                self.archivos
                    .iter()
                    .find(|(_, que)| que == valor)?
                    .0
                    .clone()
            } else {
                String::from_utf8(valor.to_vec()).ok()?
            };
            datos.push((nombre.to_owned(), valor));
        }
        resto.starts_with(b"--").then_some(datos)
    }

    /// ¿Es de lo escrito, o estaba ya en la página?
    fn se_explica(&self, valor: &str) -> bool {
        let mut resto = llano(valor);
        let mut largos: Vec<&String> = self.textos.iter().filter(|t| !t.is_empty()).collect();
        largos.sort_by_key(|t| std::cmp::Reverse(t.len()));
        for t in largos {
            resto = resto.replace(t.as_str(), " ");
        }
        let resto = resto.trim();
        // Entre comillas: así están los valores de una página y los de sus datos. Suelto, cualquier letra está en algún sitio.
        sin_nada(resto) || self.conocido.contains(&format!("\"{resto}\""))
    }

    /// ¿Es una ruta de la página con lo escrito puesto en su hueco, como «/datos.» y «csv»? Entonces se puede enseñar entera.
    fn ruta_con_lo_escrito(&self, ruta: &str) -> bool {
        /// Más corto, un trozo suelto está en cualquier página.
        const TROZO: usize = 3;
        let mut trozos = vec![ruta];
        for t in self.textos.iter().filter(|t| t.len() >= TROZO) {
            trozos = trozos.iter().flat_map(|r| r.split(t.as_str())).collect();
        }
        let de_la_pagina = |t: &&str| {
            t.chars().all(|c| c.is_ascii_punctuation())
                || t.len() >= TROZO && self.conocido.contains(*t)
        };
        trozos.len() > 1 && trozos.iter().all(de_la_pagina)
    }

    /// Un nombre también puede llevar algo dentro.
    fn nombre_corriente(&self, nombre: &str) -> bool {
        let nombre = llano(nombre);
        let suyo = |t: &String| t.chars().count() > 2 && nombre.contains(t.as_str());
        nombre.len() <= 80 && !self.textos.iter().any(suyo)
    }
}

fn solo_la_ruta(pide: &Pide) -> Pide {
    let mut url = pide.url.clone();
    url.set_query(None);
    Pide {
        url,
        metodo: String::new(),
        cabeceras: Vec::new(),
        cuerpo: None,
        principal: false,
    }
}

/// Lo que no dice nada: vacío, sí, no, o un número de dos cifras.
fn sin_nada(v: &str) -> bool {
    let corto = v.len() <= 2 && v.bytes().all(|b| b.is_ascii_digit());
    let signos = v
        .chars()
        .all(|c| c.is_ascii_punctuation() || c.is_whitespace());
    corto
        || signos && v.len() <= 8
        || ["on", "off", "true", "false", "null", "undefined"].contains(&v)
}

/// En minúsculas, sin tildes y con los espacios sencillos.
fn llano(texto: &str) -> String {
    let texto = texto
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&");
    let mut sale = String::with_capacity(texto.len());
    let mut espacio = false;
    for c in texto.chars().flat_map(char::to_lowercase) {
        if c.is_whitespace() {
            espacio = !sale.is_empty();
            continue;
        }
        if std::mem::take(&mut espacio) {
            sale.push(' ');
        }
        match c {
            'á' | 'à' | 'ä' | 'â' | 'ã' | 'å' => sale.push('a'),
            'é' | 'è' | 'ë' | 'ê' => sale.push('e'),
            'í' | 'ì' | 'ï' | 'î' => sale.push('i'),
            'ó' | 'ò' | 'ö' | 'ô' | 'õ' => sale.push('o'),
            'ú' | 'ù' | 'ü' | 'û' => sale.push('u'),
            'ñ' => sale.push('n'),
            'ç' => sale.push('c'),
            // Las tildes sueltas, que se pegan a la letra de antes.
            '\u{300}'..='\u{36f}' => {}
            otra => sale.push(otra),
        }
    }
    sale
}

/// Con los «%20» y los «+» en su sitio.
fn descifrar(texto: &str) -> String {
    let de = format!("x={}", texto.replace('&', "%26"));
    form_urlencoded::parse(de.as_bytes())
        .next()
        .map(|(_, v)| v.into_owned())
        .unwrap_or_default()
}

fn de_json(
    donde: &str,
    valor: &Value,
    datos: &mut Vec<(String, String)>,
    hondo: usize,
) -> Option<()> {
    const MAX: usize = 400;
    if hondo > 12 || datos.len() > MAX {
        return None;
    }
    let en = |n: &str| {
        if donde.is_empty() {
            n.to_owned()
        } else {
            format!("{donde}.{n}")
        }
    };
    match valor {
        Value::Object(o) => {
            for (n, v) in o {
                de_json(&en(n), v, datos, hondo + 1)?;
            }
        }
        Value::Array(a) => {
            for (i, v) in a.iter().enumerate() {
                de_json(&en(&(i + 1).to_string()), v, datos, hondo + 1)?;
            }
        }
        Value::String(t) => datos.push((donde.to_owned(), t.clone())),
        otro => datos.push((donde.to_owned(), otro.to_string())),
    }
    Some(())
}

fn partir<'a>(de: &'a [u8], por: &[u8]) -> Option<(&'a [u8], &'a [u8])> {
    let i = de.windows(por.len()).position(|v| v == por)?;
    Some((&de[..i], &de[i + por.len()..]))
}

#[cfg(test)]
mod tests {
    use url::Url;

    use super::*;

    fn pide(metodo: &str, url: &str, clase: &str, cuerpo: Option<&[u8]>) -> Pide {
        Pide {
            url: Url::parse(url).expect("dirección"),
            metodo: metodo.to_owned(),
            cabeceras: vec![("Content-Type".to_owned(), clase.to_owned())],
            cuerpo: cuerpo.map(<[u8]>::to_vec),
            principal: false,
        }
    }

    fn con_ana() -> Escrito {
        let mut e = Escrito::default();
        e.conocer(
            r#"<form action="/contacto"><input type=hidden name="t" value="k8Zq&amp;9"><option value="consulta"><a href="/guia">"#,
        );
        e.apuntar("Ana Ruíz");
        e.apuntar("ana@correo.example");
        e
    }

    const FORMULARIO: &str = "application/x-www-form-urlencoded";

    #[test]
    fn un_envio_corriente_se_lee_entero_en_cualquiera_de_sus_formas() {
        let e = con_ana();
        let en_trozos =
            "--x\r\nContent-Disposition: form-data; name=\"n\"\r\n\r\nAna Ruíz\r\n--x--\r\n";
        for (clase, cuerpo) in [
            (
                FORMULARIO,
                "n=Ana+Ru%C3%ADz&c=ana%40correo.example&t=k8Zq%269&a=consulta&si=on",
            ),
            (
                "application/json",
                r#"{"n":"Ana Ruíz","otros":{"c":"ana@correo.example"},"v":2}"#,
            ),
            ("multipart/form-data; boundary=x", en_trozos),
            ("text/plain", "n=ANA RUIZ"),
        ] {
            let suya = pide(
                "POST",
                "https://web.example/contacto",
                clase,
                Some(cuerpo.as_bytes()),
            );
            let (datos, entera) = e.leer(&suya);
            assert!(entera, "{clase}: {datos:?}");
            assert!(
                datos
                    .iter()
                    .any(|(_, v)| v.to_lowercase().contains("ana ru")),
                "{datos:?}"
            );
        }
    }

    #[test]
    fn lo_que_no_se_explica_no_se_da_por_leido() {
        let e = con_ana();
        let en = "https://web.example/contacto";
        for (que, suya) in [
            ("disfrazado", pide("POST", en, FORMULARIO, Some(b"n=Ana+Ruiz&x=nzn_ehvm"))),
            ("en base64", pide("POST", en, FORMULARIO, Some(b"x=QW5hIFJ1w616"))),
            ("comprimido", pide("POST", en, "text/plain", Some(&[0x1f, 0x8b, 8, 0, 0]))),
            ("en un flujo", pide("POST", en, "", None)),
            ("con un archivo", pide("POST", en, "multipart/form-data; boundary=x",
                Some(b"--x\r\nContent-Disposition: form-data; name=\"f\"; filename=\"a.txt\"\r\n\r\nhola\r\n--x--\r\n"))),
            ("en la dirección", pide("GET", "https://web.example/contacto?p=nzn", "", None)),
            ("en la ruta", pide("GET", "https://web.example/i/nzn.png", "", None)),
            ("en el nombre de un campo", pide("POST", en, FORMULARIO, Some(b"ana@correo.example=1"))),
        ] {
            assert!(!e.leer(&suya).1, "{que}");
        }
        let mut cabecera = pide("GET", "https://web.example/guia", "", None);
        cabecera
            .cabeceras
            .push(("X-Sesion".to_owned(), "nzn".to_owned()));
        assert_eq!(
            e.leer(&cabecera),
            (vec![("X-Sesion".to_owned(), "nzn".to_owned())], false)
        );
    }

    #[test]
    fn una_ruta_hecha_con_lo_elegido_se_ensena_entera() {
        let mut e = Escrito::default();
        e.conocer(r#"<button onclick="location='/datos-2025.'+f.value"><a href="/ab">"#);
        e.apuntar("CSV");
        let va = |ruta: &str| {
            e.leer(&pide(
                "GET",
                &format!("https://web.example{ruta}"),
                "",
                None,
            ))
        };
        let suya = (
            "web.example".to_owned(),
            "web.example/datos-2025.csv".to_owned(),
        );
        assert_eq!(va("/datos-2025.csv"), (vec![suya], true));
        // Con algo más que no estaba, o sin nada de lo elegido, no se sabe qué lleva.
        for no in ["/datos-2025.csv/nzn", "/datos-2026.csv", "/datos-2025.nzn"] {
            assert!(!va(no).1, "{no}");
        }
    }

    #[test]
    fn de_un_archivo_solo_se_da_por_leido_el_que_se_puso() {
        let mut e = con_ana();
        e.apuntar_archivo("informe.pdf", &[0xff, 0, b'\r', b'\n', 7]);
        let con = |que: &[u8]| {
            let mut cuerpo = b"--x\r\nContent-Disposition: form-data; name=\"n\"\r\n\r\nAna Ruiz\r\n--x\r\nContent-Disposition: form-data; name=\"f\"; filename=\"informe.pdf\"\r\nContent-Type: application/pdf\r\n\r\n".to_vec();
            cuerpo.extend(que);
            cuerpo.extend(b"\r\n--x--\r\n");
            e.leer(&pide(
                "POST",
                "https://web.example/contacto",
                "multipart/form-data; boundary=x",
                Some(&cuerpo),
            ))
        };
        let (datos, entera) = con(&[0xff, 0, b'\r', b'\n', 7]);
        assert!(entera, "{datos:?}");
        assert_eq!(datos[1], ("f".to_owned(), "informe.pdf".to_owned()));
        assert!(!con(&[0xff, 0, b'\r', b'\n', 8]).1);
    }

    #[test]
    fn las_galletas_de_un_guion_se_ensenan_y_las_del_servidor_no() {
        let mut e = con_ana();
        e.de_un_servidor("s=abc123; Path=/; HttpOnly");
        let mut suya = pide("GET", "https://web.example/guia", "", None);
        suya.cabeceras.push((
            "Cookie".to_owned(),
            "s=abc123; q=ana@correo.example".to_owned(),
        ));
        assert_eq!(
            e.leer(&suya).0,
            [("q".to_owned(), "ana@correo.example".to_owned())]
        );
    }

    #[test]
    fn se_encuentra_lo_escrito_aunque_vaya_cifrado_a_medias() {
        let e = con_ana();
        for (url, van) in [
            ("https://a.example/?q=ANA%20RUIZ", vec![0]),
            ("https://a.example/?q=QW5hIFJ1w616", vec![0]),
            ("https://a.example/i/ana%40correo.example.png", vec![1]),
            ("https://a.example/?q=otra+cosa", vec![]),
        ] {
            assert_eq!(e.lleva(&pide("GET", url, "", None)), van, "{url}");
        }
    }

    #[test]
    fn lo_escrito_no_acaba_en_un_registro() {
        let suya = Salida {
            numero: 1,
            metodo: "POST".to_owned(),
            sitio: "web.example".to_owned(),
            direccion: "https://web.example/?n=ana".to_owned(),
            datos: vec![("n".to_owned(), "ana".to_owned())],
            entera: true,
            del_toque: true,
        };
        assert!(!format!("{suya:?}").contains("ana"));
    }
}
