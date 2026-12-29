//! De la dirección de una búsqueda hecha, la de cualquier otra.

use reqwest::Url;

use crate::net::url_es_local;

/// Donde van las palabras, y cómo se unen si son varias.
const MARCAS: [(&str, &str); 4] = [
    ("{palabras}", "%20"),
    ("{palabras+}", "+"),
    ("{palabras-}", "-"),
    ("{palabras_}", "_"),
];
/// Más largas no las admite casi nadie.
const MAX_DIRECCION: usize = 1_000;
const MAX_PALABRAS: usize = 120;
const MAX_CUERPO: usize = 4_000;

/// Lo que se le pide a una web.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pregunta {
    pub url: String,
    /// Los campos de un formulario que se envía, ya codificados. Sin ellos, es una dirección normal.
    pub cuerpo: Option<String>,
}

impl Pregunta {
    /// Ir a una dirección.
    #[must_use]
    pub fn a(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            cuerpo: None,
        }
    }
}

/// La dirección de un buscador, con el hueco de las palabras. El hueco puede ir en lo que se envía.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plantilla {
    url: String,
    cuerpo: Option<String>,
}

impl Plantilla {
    /// Una guardada. Puede venir de otro Mac, así que pasa por lo mismo que una nueva.
    ///
    /// # Errors
    /// Con el motivo.
    pub fn nueva(texto: &str) -> Result<Self, String> {
        Self::con_cuerpo(texto, None)
    }

    /// Como [`Self::nueva`], de un formulario que se envía si lleva `cuerpo`.
    ///
    /// # Errors
    /// Con el motivo.
    pub fn con_cuerpo(texto: &str, cuerpo: Option<&str>) -> Result<Self, String> {
        let suya = Self {
            url: texto.trim().to_owned(),
            cuerpo: cuerpo.map(str::to_owned),
        };
        let tiene = |t: &str| MARCAS.iter().any(|(m, _)| t.contains(m));
        if !tiene(suya.cuerpo.as_deref().unwrap_or(&suya.url)) {
            return Err("Esa dirección no dice dónde van las palabras".to_owned());
        }
        if suya.cuerpo.as_ref().is_some_and(|c| c.len() > MAX_CUERPO) {
            return Err("Ese formulario es demasiado largo".to_owned());
        }
        admitida(&suya.para("x"))?;
        // En el servidor no: cada búsqueda iría a uno distinto.
        let servidor = |t: &str| {
            Url::parse(&suya.para(t))
                .ok()?
                .host_str()
                .map(str::to_owned)
        };
        if servidor("uno") != servidor("dos") {
            return Err("Las palabras no pueden ir en el nombre del servidor".to_owned());
        }
        Ok(suya)
    }

    /// Una dirección que siempre es la misma: contesta con todo lo que tiene y se elige aquí.
    ///
    /// # Errors
    /// Con el motivo.
    pub fn fija(texto: &str) -> Result<Self, String> {
        let url = texto.trim().to_owned();
        admitida(&url)?;
        Ok(Self { url, cuerpo: None })
    }

    /// Busca `palabra` en la dirección de una búsqueda ya hecha y pone ahí el hueco.
    ///
    /// # Errors
    /// Con lo que falla, para la persona.
    pub fn deducir(direccion: &str, palabra: &str) -> Result<Self, String> {
        let direccion = direccion.trim();
        let palabra = palabra.split_whitespace().collect::<Vec<_>>().join(" ");
        if palabra.is_empty() {
            return Err("Escribe qué palabra buscaste".to_owned());
        }
        let url = admitida(direccion)?;
        let entera = url.as_str();
        let (antes, detras) = entera
            .split_once('#')
            .map_or((entera, None), |(a, d)| (a, Some(d)));
        // Desde la ruta: en el servidor no se toca.
        let desde = antes.find("://").map_or(0, |i| i + 3);
        let desde = antes[desde..].find('/').map_or(antes.len(), |i| desde + i);
        let (servidor, resto) = antes.split_at(desde);
        let (ruta, consulta) = resto
            .split_once('?')
            .map_or((resto, None), |(r, c)| (r, Some(c)));
        let igual = |trozo: &str| huecos(trozo, &palabra, true);
        let dentro = |trozo: &str| huecos(trozo, &palabra, false);
        // Primero lo que es justo la palabra; si no, donde esté. La consulta va antes que la ruta.
        for buscar in [&igual as &dyn Fn(&str) -> Option<String>, &dentro] {
            if let Some(consulta) = consulta {
                let (mut hay, mut nueva) = (false, Vec::new());
                for par in consulta.split('&') {
                    let (clave, valor) = par.split_once('=').unwrap_or(("", par));
                    match buscar(valor) {
                        Some(con_hueco) => {
                            hay = true;
                            nueva.push(if par.contains('=') {
                                format!("{clave}={con_hueco}")
                            } else {
                                con_hueco
                            });
                        }
                        None => nueva.push(par.to_owned()),
                    }
                }
                if hay {
                    return Self::nueva(&format!("{servidor}{ruta}?{}", nueva.join("&")));
                }
            }
            let trozos: Vec<&str> = ruta.split('/').collect();
            // El último: en «/buscar/libros/faros», «faros».
            if let Some((i, con_hueco)) = trozos
                .iter()
                .enumerate()
                .rev()
                .find_map(|(i, t)| Some((i, buscar(t)?)))
            {
                let mut nuevos: Vec<String> = trozos.iter().map(|t| (*t).to_owned()).collect();
                nuevos[i] = con_hueco;
                let consulta = consulta.map(|c| format!("?{c}")).unwrap_or_default();
                return Self::nueva(&format!("{servidor}{}{consulta}", nuevos.join("/")));
            }
        }
        let suelta = |t: &str| dentro(t).is_some();
        Err(if detras.is_some_and(suelta) {
            "Esa web busca dentro de la propia página, sin pedir nada con la palabra: no se le puede preguntar desde aquí".to_owned()
        } else if servidor.to_lowercase().contains(&palabra.to_lowercase()) {
            "La palabra solo está en el nombre de la web. Busca otra distinta y pega esa dirección"
                .to_owned()
        } else {
            format!(
                "«{palabra}» no está en esa dirección. Copia la de la página de resultados, tal como queda después de buscar"
            )
        })
    }

    /// La dirección que busca `texto`.
    #[must_use]
    pub fn para(&self, texto: &str) -> String {
        rellenar(&self.url, texto)
    }

    /// Lo que hay que pedir para buscar `texto`.
    #[must_use]
    pub fn pregunta(&self, texto: &str) -> Pregunta {
        Pregunta {
            url: self.para(texto),
            cuerpo: self.cuerpo.as_deref().map(|c| rellenar(c, texto)),
        }
    }
    /// Como se guarda y se enseña.
    #[must_use]
    pub fn texto(&self) -> &str {
        &self.url
    }

    /// Lo que se envía, si se envía algo.
    #[must_use]
    pub fn cuerpo(&self) -> Option<&str> {
        self.cuerpo.as_deref()
    }

    /// «https://ejemplo.org», para saber a quién se pregunta.
    #[must_use]
    pub fn servidor(&self) -> String {
        Url::parse(&self.para("x"))
            .map_or_else(|_| String::new(), |u| u.origin().ascii_serialization())
    }
}

/// Pone las palabras en los huecos de `molde`.
fn rellenar(molde: &str, texto: &str) -> String {
    let mut palabras = String::new();
    for palabra in texto.split_whitespace() {
        if palabras.len() + palabra.len() >= MAX_PALABRAS && !palabras.is_empty() {
            break;
        }
        palabras.push_str(palabra);
        palabras.push(' ');
    }
    let palabras: Vec<String> = palabras
        .split_whitespace()
        .map(crate::magnet::encode_component)
        .collect();
    MARCAS.iter().fold(molde.to_owned(), |url, (marca, union)| {
        url.replace(marca, &palabras.join(union))
    })
}

/// Una dirección a la que se puede preguntar: cifrada, de Internet y sin nada de la persona dentro.
pub(super) fn admitida(direccion: &str) -> Result<Url, String> {
    if direccion.len() > MAX_DIRECCION {
        return Err("Esa dirección es demasiado larga".to_owned());
    }
    let url = Url::parse(direccion).map_err(|_| {
        "Eso no es una dirección: copia entera la que empieza por https://".to_owned()
    })?;
    if url.scheme() != "https" {
        return Err(
            "Tiene que empezar por https://: sin cifrar, cualquiera vería lo que buscas".to_owned(),
        );
    }
    if url.host_str().is_none() || url_es_local(url.as_str()) {
        return Err("Tiene que ser una web de Internet, no algo de tu red. Para Jackett o Prowlarr está «Añadir un buscador»".to_owned());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("Esa dirección lleva un usuario y una contraseña: quítalos".to_owned());
    }
    if let Some((clave, _)) = url.query_pairs().find(|(c, v)| !v.is_empty() && secreta(c)) {
        return Err(format!(
            "Esa dirección lleva dentro una clave o tu sesión («{clave}»). Quítala y prueba, o usa otra web: aquí solo valen las que buscan sin entrar"
        ));
    }
    Ok(url)
}

/// ¿Se llama ese campo como los que llevan una clave o una sesión?
#[must_use]
pub fn secreta(clave: &str) -> bool {
    // «author» no es de los de entrar.
    let clave = clave
        .to_ascii_lowercase()
        .replace("authoriz", "auth")
        .replace("authoris", "auth")
        .replace("author", "");
    [
        "token", "passkey", "apikey", "api_key", "password", "secret", "sessid", "session", "auth",
        "csrf", "nonce",
    ]
    .iter()
    .any(|s| clave.contains(s))
        || ["key", "sid", "sig", "pass"].contains(&clave.as_str())
}

/// `trozo` con el hueco en lugar de `palabra`, si está: entero o dentro.
fn huecos(trozo: &str, palabra: &str, entero: bool) -> Option<String> {
    let varias = palabra.contains(' ');
    for (marca, union) in MARCAS {
        let decodificado = |t: &str| {
            String::from_utf8(crate::magnet::sin_porcentajes(t))
                .ok()
                .map(|t| t.to_lowercase())
        };
        let buscada = palabra
            .to_lowercase()
            .replace(' ', if union == "%20" { " " } else { union });
        if entero {
            if decodificado(trozo).as_deref() == Some(&*buscada) {
                // Con una sola no se sabe cómo une varias: como las une casi todo el mundo.
                return Some(if varias { marca } else { MARCAS[0].0 }.to_owned());
            }
            continue;
        }
        // Por letras de lo que hay escrito, para cortar por donde toca aunque lleve tildes codificadas.
        let cortes: Vec<usize> = trozo
            .char_indices()
            .map(|(i, _)| i)
            .chain([trozo.len()])
            .collect();
        for (n, desde) in cortes.iter().enumerate() {
            for hasta in &cortes[n + 1..] {
                let medio = &trozo[*desde..*hasta];
                if medio.len() > buscada.len() * 3 {
                    break;
                }
                if decodificado(medio).as_deref() == Some(&*buscada) {
                    let marca = if varias { marca } else { MARCAS[0].0 };
                    return Some(format!("{}{marca}{}", &trozo[..*desde], &trozo[*hasta..]));
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_deduce_de_una_busqueda_hecha() {
        for (direccion, palabra, plantilla, para_dos) in [
            (
                "https://a.org/buscar?q=faros&orden=fecha",
                "faros",
                "https://a.org/buscar?q={palabras}&orden=fecha",
                "https://a.org/buscar?q=dos%20mares&orden=fecha",
            ),
            (
                "https://a.org/?s=Faros",
                "faros",
                "https://a.org/?s={palabras}",
                "https://a.org/?s=dos%20mares",
            ),
            (
                "https://a.org/b?q=los+faros",
                "los faros",
                "https://a.org/b?q={palabras+}",
                "https://a.org/b?q=dos+mares",
            ),
            (
                "https://a.org/b?q=los%20faros&oq=los%20faros",
                "los  faros",
                "https://a.org/b?q={palabras}&oq={palabras}",
                "https://a.org/b?q=dos%20mares&oq=dos%20mares",
            ),
            (
                "https://a.org/etiqueta/los-faros/",
                "los faros",
                "https://a.org/etiqueta/{palabras-}/",
                "https://a.org/etiqueta/dos-mares/",
            ),
            (
                "https://a.org/faros/buscar/faros",
                "faros",
                "https://a.org/faros/buscar/{palabras}",
                "https://a.org/faros/buscar/dos%20mares",
            ),
            (
                "https://a.org/b?q=canci%C3%B3n",
                "canción",
                "https://a.org/b?q={palabras}",
                "https://a.org/b?q=dos%20mares",
            ),
            (
                "https://a.org/b?consulta=titulo%3Acanci%C3%B3n&x=1",
                "Canción",
                "https://a.org/b?consulta=titulo%3A{palabras}&x=1",
                "https://a.org/b?consulta=titulo%3Ados%20mares&x=1",
            ),
            (
                "https://faros.org/b?faros",
                "faros",
                "https://faros.org/b?{palabras}",
                "https://faros.org/b?dos%20mares",
            ),
        ] {
            let p = Plantilla::deducir(direccion, palabra).expect(direccion);
            assert_eq!(p.texto(), plantilla);
            assert_eq!(p.para(" dos  mares "), para_dos);
            assert_eq!(
                Plantilla::nueva(p.texto()),
                Ok(p),
                "se guarda y se lee igual"
            );
        }
        let p = Plantilla::deducir("https://a.org/b?q=x1x", "x1x").expect("vale");
        assert_eq!(
            p.para("a&b=c #d/../e"),
            "https://a.org/b?q=a%26b%3Dc%20%23d%2F..%2Fe",
            "no se sale de su hueco"
        );
        assert!(p.para(&"palabra ".repeat(100)).len() < 200);
        assert_eq!(p.servidor(), "https://a.org");
    }

    #[test]
    fn lo_que_no_vale_dice_por_que() {
        for (direccion, palabra, dice) in [
            ("hola", "a", "no es una dirección"),
            ("http://a.org/?q=faros", "faros", "https://"),
            ("https://192.168.1.1/?q=faros", "faros", "Internet"),
            ("https://localhost/?q=faros", "faros", "Internet"),
            ("https://ana:clave@a.org/?q=faros", "faros", "contraseña"),
            ("https://a.org/?q=faros&apikey=123", "faros", "apikey"),
            ("https://a.org/?q=faros&PHPSESSID=123", "faros", "sesión"),
            (
                "https://a.org/#/buscar/faros",
                "faros",
                "dentro de la propia página",
            ),
            ("https://faros.org/", "faros", "nombre de la web"),
            (
                "https://a.org/?q=mares",
                "faros",
                "no está en esa dirección",
            ),
            ("https://a.org/?q=mares", "  ", "qué palabra"),
        ] {
            let error = Plantilla::deducir(direccion, palabra).expect_err(direccion);
            assert!(error.contains(dice), "{direccion}: {error}");
        }
        for mala in [
            "https://a.org/",
            "https://{palabras}.org/",
            "http://a.org/{palabras}",
            "https://10.0.0.1/{palabras}",
            "https://a.org@{palabras}/",
        ] {
            assert!(Plantilla::nueva(mala).is_err(), "{mala}");
        }
    }
}
