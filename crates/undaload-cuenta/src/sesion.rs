//! La sesión de una web: sus galletas y solo las suyas.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Una galleta tal como la dejó la web.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Galleta {
    /// A qué servidor se manda; con un punto delante, también a los que cuelgan de él.
    pub dominio: String,
    pub ruta: String,
    pub nombre: String,
    pub valor: String,
    /// Cuándo caduca, en segundos Unix; sin fecha, al acabar la sesión.
    pub caduca: Option<i64>,
    /// Solo por una conexión cifrada.
    pub segura: bool,
    /// La web no deja que la lean sus propios guiones.
    pub solo_http: bool,
}

// Con el valor se entra en la cuenta: no puede acabar en un registro por escribirla con `{:?}`.
impl fmt::Debug for Galleta {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Galleta")
            .field("dominio", &self.dominio)
            .finish_non_exhaustive()
    }
}

/// Lo que hace falta para que una web reconozca a la persona.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sesion {
    /// De qué web es: «vimeo.com».
    pub sitio: String,
    /// Sus galletas.
    pub galletas: Vec<Galleta>,
}

/// Más no las usa ninguna web, y va a un archivo que lee otro programa.
const MAX_GALLETAS: usize = 300;

impl Sesion {
    /// De todas las que han dejado las webs por las que se ha pasado al entrar, las de `servidor`. Ninguna
    /// sesión si no hay ninguna.
    #[must_use]
    pub fn de(servidor: &str, todas: Vec<Galleta>) -> Option<Self> {
        let servidor = servidor.to_ascii_lowercase();
        let suelto = |g: &Galleta| g.dominio.trim_start_matches('.').to_ascii_lowercase();
        // El navegador no admite galletas para «.com» o «.co.uk»: la más corta que le toca al servidor dice
        // hasta dónde llega el sitio.
        let sitio = todas
            .iter()
            .map(suelto)
            .filter(|d| d.contains('.') || *d == servidor)
            .filter(|d| cuelga(&servidor, d))
            .min_by_key(String::len)?;
        let galletas: Vec<Galleta> = todas
            .into_iter()
            .filter(|g| cuelga(&suelto(g), &sitio) && g.es_limpia())
            .take(MAX_GALLETAS)
            .collect();
        (!galletas.is_empty()).then_some(Self { sitio, galletas })
    }

    /// ¿Vale para esa dirección? Solo cifrada: por una sin cifrar la vería cualquiera de la red.
    #[must_use]
    pub fn vale_para(&self, url: &str) -> bool {
        va_cifrada(url) && servidor_de(url).is_some_and(|servidor| cuelga(&servidor, &self.sitio))
    }

    /// Lo que se le manda a `servidor` para que reconozca a la persona. `ahora`, en segundos Unix: las caducadas no van.
    #[must_use]
    pub fn cabecera_para(&self, servidor: &str, ahora: i64) -> Option<String> {
        let servidor = servidor.to_ascii_lowercase();
        let va = |g: &&Galleta| {
            // Sin el punto delante es solo de ese servidor.
            let suya = match g.dominio.to_ascii_lowercase().strip_prefix('.') {
                Some(sitio) => cuelga(&servidor, sitio),
                None => g.dominio.eq_ignore_ascii_case(&servidor),
            };
            // Un punto y coma dentro añadiría otra.
            suya && g.es_limpia()
                && !g.nombre.contains([';', '='])
                && !g.valor.contains(';')
                && g.caduca.is_none_or(|c| c > ahora)
        };
        let todas: Vec<String> = self
            .galletas
            .iter()
            .filter(va)
            .map(|g| format!("{}={}", g.nombre, g.valor))
            .collect();
        (!todas.is_empty()).then(|| todas.join("; "))
    }

    /// El archivo de galletas de toda la vida, el de Netscape, que es el que lee `yt-dlp`.
    #[must_use]
    pub fn a_netscape(&self) -> String {
        let mut texto = String::from("# Netscape HTTP Cookie File\n");
        let si = |b: bool| if b { "TRUE" } else { "FALSE" };
        for g in self.galletas.iter().filter(|g| g.es_limpia()) {
            let marca = if g.solo_http { "#HttpOnly_" } else { "" };
            texto.push_str(&format!(
                "{marca}{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                g.dominio,
                si(g.dominio.starts_with('.')),
                g.ruta,
                si(g.segura),
                g.caduca.unwrap_or(0),
                g.nombre,
                g.valor
            ));
        }
        texto
    }

    /// La misma sesión con lo que haya cambiado la web al usarla: algunas la renuevan cada vez. Nada si el
    /// archivo no tiene ninguna.
    #[must_use]
    pub fn renovada(&self, netscape: &str) -> Option<Self> {
        let galletas: Vec<Galleta> = netscape.lines().filter_map(leer_linea).collect();
        Self::de(&self.sitio, galletas)
    }
}

fn leer_linea(linea: &str) -> Option<Galleta> {
    let (solo_http, linea) = match linea.strip_prefix("#HttpOnly_") {
        Some(resto) => (true, resto),
        None if linea.starts_with('#') => return None,
        None => (false, linea),
    };
    let campos: Vec<&str> = linea.split('\t').collect();
    let [dominio, _, ruta, segura, caduca, nombre, valor] = campos[..] else {
        return None;
    };
    Some(Galleta {
        dominio: dominio.to_owned(),
        ruta: ruta.to_owned(),
        nombre: nombre.to_owned(),
        valor: valor.to_owned(),
        caduca: caduca.parse().ok().filter(|c| *c > 0),
        segura: segura == "TRUE",
        solo_http,
    })
}

impl Galleta {
    /// Ningún campo puede partir su renglón del archivo ni añadir otro.
    fn es_limpia(&self) -> bool {
        !self.dominio.is_empty()
            && [&self.dominio, &self.ruta, &self.nombre, &self.valor]
                .iter()
                .all(|c| !c.contains(char::is_control))
            && !self.dominio.starts_with('#')
    }
}

/// ¿Es `servidor` ese sitio o algo suyo?
fn cuelga(servidor: &str, sitio: &str) -> bool {
    servidor == sitio
        || servidor
            .strip_suffix(sitio)
            .is_some_and(|antes| antes.ends_with('.'))
}

/// Direcciones cortas y nombres de antes de algunas webs.
const CORTAS: [(&str, &str); 4] = [
    ("youtu.be", "www.youtube.com"),
    ("dai.ly", "www.dailymotion.com"),
    ("fb.watch", "www.facebook.com"),
    ("twitter.com", "x.com"),
];

/// De todas, las que el navegador mandaría a ese origen, y ninguna más.
#[must_use]
pub fn las_de(origen: &str, todas: Vec<Galleta>) -> Vec<Galleta> {
    let Some(servidor) = servidor_tal_cual(origen) else {
        return Vec::new();
    };
    let cifrada = va_cifrada(origen);
    let suya = |g: &Galleta| {
        let dominio = g.dominio.to_ascii_lowercase();
        let vale = match dominio.strip_prefix('.') {
            Some(sitio) => !sitio.is_empty() && cuelga(&servidor, sitio),
            None => dominio == servidor,
        };
        vale && (cifrada || !g.segura) && g.es_limpia()
    };
    todas.into_iter().filter(suya).take(MAX_GALLETAS).collect()
}

/// ¿Va cifrada esa dirección, la escriban como la escriban?
#[must_use]
pub fn va_cifrada(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| u.scheme() == "https")
}

/// El servidor al que pertenece la sesión de una dirección web, en minúsculas.
#[must_use]
pub fn servidor_de(url: &str) -> Option<String> {
    let servidor = servidor_tal_cual(url)?;
    // Las direcciones cortas llevan a la web de siempre, y es ella la que tiene la sesión.
    let suya = CORTAS
        .iter()
        .find(|(corta, _)| *corta == servidor.trim_start_matches("www."))
        .map(|(_, web)| (*web).to_owned());
    Some(suya.unwrap_or(servidor))
}

/// El servidor que dice la dirección, sea o no una corta.
pub(crate) fn servidor_tal_cual(url: &str) -> Option<String> {
    // La lee el mismo que luego la abre: «HTTPS://» o una barra al revés no pueden querer decir otra cosa aquí.
    let leida = url::Url::parse(url).ok()?;
    if !matches!(leida.scheme(), "https" | "http") {
        return None;
    }
    leida.host_str().map(str::to_ascii_lowercase)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn galleta(dominio: &str, nombre: &str) -> Galleta {
        Galleta {
            dominio: dominio.to_owned(),
            ruta: "/".to_owned(),
            nombre: nombre.to_owned(),
            valor: "secreto".to_owned(),
            caduca: Some(1_800_000_000),
            segura: true,
            solo_http: nombre == "sid",
        }
    }

    #[test]
    fn a_un_servidor_solo_le_van_las_suyas_y_las_que_valen() {
        let una = |dominio: &str, nombre: &str, valor: &str, caduca| Galleta {
            dominio: dominio.into(),
            ruta: "/".into(),
            nombre: nombre.into(),
            valor: valor.into(),
            caduca,
            segura: true,
            solo_http: true,
        };
        let sesion = Sesion {
            sitio: "a.example".into(),
            galletas: vec![
                una(".a.example", "sid", "1", None),
                una("www.a.example", "solo", "2", Some(200)),
                una(".a.example", "vieja", "3", Some(50)),
                una(".a.example", "mala", "4; otra=5", None),
                una("x.a.example", "de_otro", "6", None),
            ],
        };
        assert_eq!(
            sesion.cabecera_para("www.a.example", 100).as_deref(),
            Some("sid=1; solo=2")
        );
        assert_eq!(
            sesion.cabecera_para("a.example", 100).as_deref(),
            Some("sid=1")
        );
        assert_eq!(sesion.cabecera_para("noa.example", 100), None);
    }

    #[test]
    fn solo_se_queda_lo_del_sitio_aunque_se_entre_por_otro() {
        // Se entra en Vimeo con Google: lo de Google no se guarda.
        let sesion = Sesion::de(
            "player.vimeo.com",
            vec![
                galleta(".google.com", "sid"),
                galleta("accounts.google.com", "x"),
                galleta(".vimeo.com", "sid"),
                galleta("api.vimeo.com", "y"),
                galleta("novimeo.com", "z"),
            ],
        )
        .expect("hay sesión");
        assert_eq!(sesion.sitio, "vimeo.com");
        let de: Vec<&str> = sesion.galletas.iter().map(|g| g.dominio.as_str()).collect();
        assert_eq!(de, [".vimeo.com", "api.vimeo.com"]);
        for (url, vale) in [
            ("https://vimeo.com/1", true),
            ("https://player.vimeo.com/1", true),
            ("HTTPS://Vimeo.com/1", true),
            ("https:\\\\vimeo.com\\@malo.example/1", true),
            ("http://vimeo.com/1", false),
            ("HTTP://vimeo.com/1", false),
            ("httpss://vimeo.com/1", false),
            ("ftp://vimeo.com/1", false),
            ("vimeo.com/1", false),
            ("https://malo.example\\@vimeo.com/1", false),
            ("https://vimeo.com./1", false),
            ("https://novimeo.com/1", false),
            ("https://vimeo.com.example/1", false),
            ("https://vimeo.com@malo.example/1", false),
        ] {
            assert_eq!(sesion.vale_para(url), vale, "{url}");
        }
        let corta = Sesion::de("www.youtube.com", vec![galleta(".youtube.com", "sid")]);
        assert!(corta.is_some_and(|s| s.vale_para("https://youtu.be/abc")));
        assert_eq!(
            Sesion::de("vimeo.com", vec![galleta(".google.com", "a")]),
            None
        );
    }

    #[test]
    fn a_una_fuente_solo_va_lo_que_se_mandaria_a_su_origen() {
        let todas = || {
            vec![
                galleta(".fuente.example", "todo"),
                galleta("www.fuente.example", "www"),
                galleta("foro.fuente.example", "foro"),
                galleta(".google.com", "sid"),
                galleta(".", "rara"),
                galleta(".example.org", "otra"),
            ]
        };
        let van = |origen: &str| -> Vec<String> {
            let suyas = las_de(origen, todas());
            suyas.into_iter().map(|g| g.nombre).collect()
        };
        assert_eq!(van("https://www.fuente.example"), ["todo", "www"]);
        assert_eq!(van("HTTPS://Fuente.example:8443"), ["todo"]);
        // Sin cifrar no van las que piden ir cifradas.
        assert!(van("http://www.fuente.example").is_empty());
        assert!(van("https://otrafuente.example").is_empty() && van("fuente.example").is_empty());
    }

    #[test]
    fn el_archivo_va_y_vuelve_y_nadie_mete_un_renglon() {
        let mut mala = galleta(".vimeo.com", "mala");
        mala.valor = "a\n.google.com\tTRUE\t/\tTRUE\t0\tsid\tx".to_owned();
        let sesion =
            Sesion::de("vimeo.com", vec![galleta(".vimeo.com", "sid"), mala]).expect("una");
        assert_eq!(sesion.galletas.len(), 1);
        let archivo = sesion.a_netscape();
        assert!(archivo.contains("#HttpOnly_.vimeo.com\tTRUE\t/\tTRUE\t1800000000\tsid\tsecreto"));
        assert_eq!(sesion.renovada(&archivo), Some(sesion.clone()));
        // Lo que añada otra web por el camino no entra.
        let con_otra = format!("{archivo}.otra.example\tTRUE\t/\tTRUE\t0\ta\tb\n");
        assert_eq!(sesion.renovada(&con_otra), Some(sesion.clone()));
        assert!(!format!("{sesion:?}").contains("secreto"));
    }
}
