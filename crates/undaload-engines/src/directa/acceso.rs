//! El usuario y la contraseña que pide un servidor para dar sus archivos, como en RFC 7617.
//!
//! Solo se le enseñan a quien los pidió —mismo esquema, mismo nombre y mismo puerto—, y solo después de que los
//! pida: al servidor al que redirija no le llegan. Viven en la memoria; en `directas.json` queda quién los pide y
//! nunca cuáles son.

use std::collections::HashMap;
use std::sync::{Arc, PoisonError, RwLock};

use base64::Engine as _;
use reqwest::Url;
use reqwest::header::{HeaderMap, HeaderValue, WWW_AUTHENTICATE};
use serde_json::{Value, json};

/// Lo más que mide cada uno: más largo es que se ha pegado otra cosa.
const LARGO_MAXIMO: usize = 512;

/// Un usuario con su contraseña. No se puede imprimir.
#[derive(Clone, PartialEq, Eq)]
pub struct Credencial {
    usuario: String,
    clave: String,
}

impl Credencial {
    /// Lo que ha escrito la persona. La contraseña, tal cual: los espacios pueden ser suyos.
    ///
    /// # Errors
    /// Con lo que hay que decirle si así no se pueden mandar.
    pub fn nueva(usuario: &str, clave: &str) -> Result<Self, &'static str> {
        let usuario = usuario.trim();
        if usuario.is_empty() {
            return Err(t!("Falta el usuario"));
        }
        // Los dos puntos separan el usuario de la contraseña: dentro de él no caben.
        let raro = |t: &str| t.len() > LARGO_MAXIMO || t.chars().any(char::is_control);
        if usuario.contains(':') || raro(usuario) || raro(clave) {
            return Err(t!("Eso no puede ser un usuario y su contraseña"));
        }
        Ok(Self {
            usuario: usuario.to_owned(),
            clave: clave.to_owned(),
        })
    }

    /// Lo guardado con [`Self::para_guardar`].
    #[must_use]
    pub fn de_guardada(texto: &str) -> Option<Self> {
        let (usuario, clave) = texto.split_once(':')?;
        Self::nueva(usuario, clave).ok()
    }

    /// Para el Llavero, y para ningún otro sitio.
    #[must_use]
    pub fn para_guardar(&self) -> String {
        format!("{}:{}", self.usuario, self.clave)
    }

    pub(super) fn por_separado(self) -> (String, String) {
        (self.usuario, self.clave)
    }

    /// Con qué usuario se entra.
    #[must_use]
    pub fn usuario(&self) -> &str {
        &self.usuario
    }

    /// Marcada para que nadie la escriba en un registro.
    fn cabecera(&self) -> Option<HeaderValue> {
        let junto = base64::engine::general_purpose::STANDARD.encode(self.para_guardar());
        let mut valor = HeaderValue::from_str(&format!("Basic {junto}")).ok()?;
        valor.set_sensitive(true);
        Some(valor)
    }
}

impl std::fmt::Debug for Credencial {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Credencial(…)")
    }
}

/// Un servidor que pide usuario y contraseña.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Puerta {
    /// Quién los pide: `https://archivos.example`, con su puerto si no es el de siempre.
    pub origen: String,
    /// Qué ha pasado con los que se tenían.
    pub que: Pega,
}

/// Por qué no se ha entrado.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pega {
    /// No se tenía ninguno.
    Faltan,
    /// No reconoce los que se le han dado.
    NoValen,
    /// Con la búsqueda privada no se usa ninguno.
    Callada,
}

impl Pega {
    const TODAS: [(&'static str, Self); 3] = [
        ("faltan", Self::Faltan),
        ("no-valen", Self::NoValen),
        ("callada", Self::Callada),
    ];
}

impl Puerta {
    /// El nombre del servidor, para decirlo.
    #[must_use]
    pub fn servidor(&self) -> &str {
        servidor_de(&self.origen)
    }

    /// ¿Se verían por el camino?
    #[must_use]
    pub fn en_claro(&self) -> bool {
        super::va_en_claro(&self.origen)
    }

    /// Dicho a la persona.
    #[must_use]
    pub fn frase(&self) -> String {
        let servidor = self.servidor();
        // Se apunta con la descarga: en español, como lo demás que se guarda.
        match self.que {
            Pega::Faltan => format!("Pide usuario y contraseña: {servidor}"),
            Pega::NoValen => format!("No reconoce ese usuario y contraseña: {servidor}"),
            Pega::Callada => format!(
                "Pide usuario y contraseña, y con la búsqueda privada no se usan: {servidor}"
            ),
        }
    }

    pub(super) fn a_json(&self) -> Value {
        let que = Pega::TODAS.iter().find(|(_, q)| *q == self.que);
        json!({ "origen": self.origen, "que": que.map(|(clave, _)| clave) })
    }

    pub(super) fn desde_json(v: &Value) -> Option<Self> {
        let que = v.get("que")?.as_str()?;
        // Se escribe en la pantalla y en el Llavero: que sea un origen y nada más.
        let origen = origen_de(&Url::parse(v.get("origen")?.as_str()?).ok()?)?;
        Some(Self {
            origen,
            que: Pega::TODAS.iter().find(|(clave, _)| *clave == que)?.1,
        })
    }
}

/// Cómo se llama el servidor de un origen, con su puerto si no es el de siempre.
#[must_use]
pub fn servidor_de(origen: &str) -> &str {
    origen.split_once("://").map_or(origen, |(_, resto)| resto)
}

pub(super) fn origen_de(url: &Url) -> Option<String> {
    if DE_ARCHIVOS_CIFRADOS.contains(&url.scheme()) {
        // El de estas no lo sabe decir quien lee la dirección.
        let puerto = url.port().map(|p| format!(":{p}")).unwrap_or_default();
        let servidor = url.host_str().filter(|h| !h.is_empty())?;
        let servidor = servidor.to_ascii_lowercase();
        return Some(format!("{}://{servidor}{puerto}", url.scheme()));
    }
    let origen = url.origin();
    origen.is_tuple().then(|| origen.ascii_serialization())
}

/// Van cifradas y no son webs.
pub(super) const DE_ARCHIVOS_CIFRADOS: [&str; 2] = ["ftps", "sftp"];

/// El puerto al que se va.
pub(super) fn puerto_de(url: &Url) -> Option<u16> {
    url.port_or_known_default().or(match url.scheme() {
        "ftps" => Some(21),
        "sftp" => Some(22),
        _ => None,
    })
}

/// ¿Se entra con usuario y contraseña? Es lo único que se sabe contestar: a otras maneras de pedirlo, no.
fn se_entra_asi(cabeceras: &HeaderMap) -> bool {
    cabeceras
        .get_all(WWW_AUTHENTICATE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .filter_map(|reto| reto.split_ascii_whitespace().next())
        .any(|esquema| esquema.eq_ignore_ascii_case("basic"))
}

/// Las que se conocen, por su origen. Todas las copias son la misma.
#[derive(Clone, Default)]
pub struct Accesos(
    Arc<RwLock<HashMap<String, Credencial>>>,
    /// Las sesiones de las webs en las que se ha entrado, como cabecera y también por su origen.
    Arc<RwLock<HashMap<String, HeaderValue>>>,
    /// Los servidores que ha escrito la persona y que no son webs cifradas de Internet, con su puerto, y si están en su red o
    /// en su Mac. A los demás de ahí no se va.
    Arc<RwLock<HashMap<String, bool>>>,
);

impl std::fmt::Debug for Accesos {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let suyas = self.0.read().unwrap_or_else(PoisonError::into_inner);
        f.debug_set().entries(suyas.keys()).finish()
    }
}

impl Accesos {
    /// Las pone para un origen, en lugar de las que hubiera.
    pub fn poner(&self, origen: &str, suya: Credencial) {
        self.0
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(origen.to_owned(), suya);
    }

    /// Las olvida.
    pub fn quitar(&self, origen: &str) {
        self.0
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(origen);
    }

    /// Con esta sesión se piden los archivos de ese origen, y de ninguno más. Nada la quita.
    pub fn poner_sesion(&self, origen: &str, galletas: Option<&str>) {
        let mut todas = self.1.write().unwrap_or_else(PoisonError::into_inner);
        let valor = galletas.and_then(|g| HeaderValue::from_str(g).ok());
        match valor {
            Some(mut valor) => {
                valor.set_sensitive(true);
                todas.insert(origen.to_owned(), valor);
            }
            None => {
                todas.remove(origen);
            }
        }
    }

    /// La persona ha escrito esta dirección para bajar de ella: `en_casa` si está en su red o en su Mac.
    pub fn poner_servidor(&self, origen: &str, en_casa: bool) {
        let mut suyos = self.2.write().unwrap_or_else(PoisonError::into_inner);
        suyos.insert(origen.to_owned(), en_casa);
    }

    pub fn quitar_servidor(&self, origen: &str) {
        let mut suyos = self.2.write().unwrap_or_else(PoisonError::into_inner);
        suyos.remove(origen);
    }

    /// Las carpetas de este Mac.
    pub(super) fn carpetas(&self) -> Vec<String> {
        let suyos = self.2.read().unwrap_or_else(PoisonError::into_inner);
        let de_aqui = suyos.keys().filter(|o| o.starts_with("file:///"));
        de_aqui.cloned().collect()
    }

    /// ¿La ha escrito ella? Y si es así, si está en su casa.
    pub(super) fn escrito(&self, url: &str) -> Option<bool> {
        let suyos = self.2.read().unwrap_or_else(PoisonError::into_inner);
        if suyos.is_empty() {
            return None;
        }
        let origen = origen_de(&Url::parse(url).ok()?)?;
        suyos.get(&origen).copied()
    }

    pub(super) fn en_casa(&self, url: &str) -> bool {
        self.escrito(url) == Some(true)
    }

    /// Lo mismo, cuando ya solo se tienen el nombre y el puerto.
    pub(super) fn es_de_casa(&self, servidor: &str, puerto: u16) -> bool {
        let suyos = self.2.read().unwrap_or_else(PoisonError::into_inner);
        let de_casa = suyos.iter().filter(|(_, casa)| **casa);
        de_casa.filter_map(|(o, _)| Url::parse(o).ok()).any(|u| {
            let suyo = u.host_str().unwrap_or_default();
            suyo.trim_matches(['[', ']']) == servidor.trim_matches(['[', ']'])
                && puerto_de(&u) == Some(puerto)
        })
    }

    pub(super) fn sesion_para(&self, url: &Url) -> Option<HeaderValue> {
        let todas = self.1.read().unwrap_or_else(PoisonError::into_inner);
        todas.get(&origen_de(url)?).cloned()
    }

    /// ¿Se tienen las de ese origen?
    #[must_use]
    pub fn hay(&self, origen: &str) -> bool {
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .contains_key(origen)
    }

    pub(super) fn para(&self, url: &Url) -> Option<Credencial> {
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&origen_de(url)?)
            .cloned()
    }

    /// Ya no valen: con ellas las demás de ese servidor fallarían una detrás de otra, y hay quien bloquea por eso.
    /// Las que se hayan puesto mientras tanto se quedan.
    fn rechazar(&self, origen: &str, suya: &Credencial) {
        let mut todas = self.0.write().unwrap_or_else(PoisonError::into_inner);
        if todas.get(origen) == Some(suya) {
            todas.remove(origen);
        }
    }

    /// Lo que pide el servidor al contestar que no, si pide esto. `con` es con lo que se le ha preguntado.
    pub(super) fn lo_que_pide(
        &self,
        resp: &reqwest::Response,
        url: &Url,
        con: Option<&Credencial>,
        callada: bool,
    ) -> Option<Puerta> {
        if resp.status() != reqwest::StatusCode::UNAUTHORIZED || !se_entra_asi(resp.headers()) {
            return None;
        }
        let origen = origen_de(url)?;
        let en_la_direccion = !url.username().is_empty() || url.password().is_some();
        let que = if let Some(suya) = con {
            self.rechazar(&origen, suya);
            Pega::NoValen
        } else if en_la_direccion {
            Pega::NoValen
        } else if callada {
            Pega::Callada
        } else {
            Pega::Faltan
        };
        Some(Puerta { origen, que })
    }
}

/// Una petición con ellas, a la misma dirección sin las que llevara dentro.
pub(super) fn con_credencial(url: &Url, suya: &Credencial) -> Option<(Url, HeaderValue)> {
    let mut url = url.clone();
    url.set_username("").ok()?;
    url.set_password(None).ok()?;
    Some((url, suya.cabecera()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_escrito_se_manda_como_pide_el_estandar_y_no_se_imprime() {
        let suya = Credencial::nueva(" Aladdin ", "open sesame").unwrap();
        let cabecera = suya.cabecera().unwrap();
        // El ejemplo de RFC 7617.
        assert_eq!(cabecera.as_bytes(), b"Basic QWxhZGRpbjpvcGVuIHNlc2FtZQ==");
        assert!(cabecera.is_sensitive());
        assert!(!format!("{suya:?}").contains("sesame"));
        let accesos = Accesos::default();
        accesos.poner("https://a.example", suya.clone());
        assert!(!format!("{accesos:?}").contains("Aladdin"));
        // La contraseña puede llevar dos puntos; el usuario, no.
        let rara = Credencial::nueva("ana", " a:b ñ ").unwrap();
        assert_eq!(Credencial::de_guardada(&rara.para_guardar()), Some(rara));
        for (usuario, clave) in [("", "x"), ("a:b", "x"), ("a", "x\r\ny"), ("a\n", "\u{7}")] {
            assert!(Credencial::nueva(usuario, clave).is_err(), "{usuario:?}");
        }
        assert!(Credencial::nueva("a", &"x".repeat(LARGO_MAXIMO + 1)).is_err());
    }

    #[test]
    fn solo_son_para_el_mismo_origen() {
        let accesos = Accesos::default();
        let suya = Credencial::nueva("ana", "x").unwrap();
        accesos.poner("https://a.example", suya.clone());
        let para = |u: &str| accesos.para(&Url::parse(u).unwrap());
        assert_eq!(para("https://a.example:443/x"), Some(suya));
        for otra in [
            "http://a.example/x",
            "https://a.example:8443/x",
            "https://b.a.example/x",
            "https://a.example.org/x",
            "https://a.example@b.example/x",
        ] {
            assert_eq!(para(otra), None, "{otra}");
        }
    }

    #[test]
    fn una_sesion_es_de_un_origen_y_no_se_imprime() {
        let accesos = Accesos::default();
        accesos.poner_sesion("https://a.example", Some("sid=secreto"));
        let para = |u: &str| accesos.sesion_para(&Url::parse(u).unwrap());
        assert!(para("https://a.example/x").is_some_and(|v| v.is_sensitive()));
        for otra in [
            "http://a.example/x",
            "https://b.a.example/x",
            "https://a.example:8443/x",
        ] {
            assert_eq!(para(otra), None, "{otra}");
        }
        assert!(!format!("{accesos:?}").contains("secreto"));
        accesos.poner_sesion("https://a.example", None);
        assert_eq!(para("https://a.example/x"), None);
    }

    #[test]
    fn se_reconoce_quien_pide_usuario_y_contrasena() {
        let pide = |varios: &[&'static str]| {
            let mut h = HeaderMap::new();
            for v in varios {
                h.append(WWW_AUTHENTICATE, HeaderValue::from_static(v));
            }
            se_entra_asi(&h)
        };
        assert!(pide(&["Basic realm=\"Fotos\""]));
        assert!(pide(&["Digest realm=\"a\", nonce=\"b\"", "basic"]));
        assert!(pide(&["Negotiate, Basic realm=\"x\""]));
        for no in [
            "Bearer realm=\"Basic\"",
            "Digest realm=\"a\", qop=\"auth\"",
            "",
        ] {
            assert!(!pide(&[no]), "{no}");
        }
        assert!(!pide(&[]));
    }

    #[test]
    fn quien_los_pide_se_guarda_sin_ellos() {
        for (_, que) in Pega::TODAS {
            let puerta = Puerta {
                origen: "https://a.example:8443".into(),
                que,
            };
            assert_eq!(Puerta::desde_json(&puerta.a_json()), Some(puerta.clone()));
            assert!(puerta.frase().contains("a.example:8443"));
        }
        let con = json!({"origen": "https://ana:secreta@a.example/x?y=1", "que": "faltan"});
        assert_eq!(
            Puerta::desde_json(&con).unwrap().origen,
            "https://a.example"
        );
        for malo in [
            json!({"origen": "file:///etc/passwd", "que": "faltan"}),
            json!({"origen": "https://a.example", "que": "otra"}),
            json!("https://a.example"),
        ] {
            assert_eq!(Puerta::desde_json(&malo), None);
        }
    }
}
