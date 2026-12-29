//! Lo que la persona ha comprado en itch.io: cómo se entra con su cuenta, su lista y los archivos de cada
//! cosa, por la API que itch.io da a otros programas (<https://itch.io/docs/api/oauth>).
//!
//! Se entra en su web, en el navegador: aquí no se escribe ninguna contraseña. Vuelve un código de un solo
//! uso que sin el secreto de [`Entrada`] no vale nada, y se cambia por una [`Clave`] con permiso para ver
//! lo comprado y bajarlo. No sirve para comprar, pagar ni borrar.
//!
//! Lo que falta en lo que contesta se queda sin decir: aquí no se adivina.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest as _, Sha256};

use crate::abierto::{fecha, limpio};
use crate::cuentas::Clave;
use crate::net::Request;

/// Lo justo: quién es, qué ha comprado y bajarlo.
const PERMISOS: [&str; 3] = ["profile:me", "profile:owned", "game:view:uploads"];
/// Cuántas compras se piden de una vez. Es lo más que admite.
const POR_PAGINA: usize = 500;
/// Páginas que se leen como mucho: cien mil compras.
pub const PAGINAS: usize = 200;
/// Archivos de una misma cosa que se miran como mucho.
const ARCHIVOS: usize = 200;
/// A dónde vuelve el navegador.
const VUELTA: &str = "/callback";

/// Dónde contesta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Servidor {
    api: String,
}

impl Default for Servidor {
    fn default() -> Self {
        Self {
            api: "https://api.itch.io".to_owned(),
        }
    }
}

impl Servidor {
    /// Uno de este equipo, para probarlo sin salir a Internet.
    #[doc(hidden)]
    #[must_use]
    pub fn de_ensayo(puerto: u16) -> Self {
        Self {
            api: format!("http://127.0.0.1:{puerto}"),
        }
    }

    /// Las compras, por páginas desde la 1.
    #[must_use]
    pub fn comprado(&self, clave: &Clave, pagina: usize) -> Request {
        self.pedir(
            &format!("/profile/owned-keys?page={pagina}&per_page={POR_PAGINA}"),
            clave,
        )
    }

    /// Los archivos de una compra.
    #[must_use]
    pub fn archivos(&self, clave: &Clave, compra: &Compra) -> Request {
        self.pedir(
            &format!(
                "/games/{}/uploads?download_key_id={}",
                compra.juego, compra.llave
            ),
            clave,
        )
    }

    /// De quién es la cuenta.
    #[must_use]
    pub fn perfil(&self, clave: &Clave) -> Request {
        self.pedir("/profile", clave)
    }

    /// Cambia el código que ha traído el navegador por la clave.
    #[must_use]
    pub fn canje(
        &self,
        cliente: &str,
        entrada: &Entrada,
        vuelta: &Vuelta,
        codigo: &str,
    ) -> Request {
        self.formulario(
            "/oauth/token",
            &[
                ("grant_type", "authorization_code"),
                ("code", codigo),
                ("code_verifier", entrada.secreto.as_str()),
                ("redirect_uri", vuelta.0.as_str()),
                ("client_id", cliente),
            ],
        )
    }

    /// Anula la clave en itch.io: no caduca, y borrarla solo de este Mac la dejaría valiendo.
    #[must_use]
    pub fn anular(&self, cliente: &str, clave: &Clave) -> Request {
        self.formulario(
            "/oauth/revoke",
            &[("token", clave.en_claro()), ("client_id", cliente)],
        )
    }

    /// La dirección de un archivo. Detrás lleva qué versión es: no se le manda a nadie, y hace que otra
    /// versión sea otra descarga.
    #[must_use]
    pub fn descarga(&self, compra: &Compra, archivo: &Archivo) -> String {
        format!(
            "{}/uploads/{}/download?download_key_id={}#{}",
            self.api,
            archivo.id,
            compra.llave,
            archivo.version.sello()
        )
    }

    fn pedir(&self, ruta: &str, clave: &Clave) -> Request {
        Request::get(
            format!("{}{ruta}", self.api),
            vec![
                (
                    "Authorization".to_owned(),
                    format!("Bearer {}", clave.en_claro()),
                ),
                ("Accept".to_owned(), "application/json".to_owned()),
            ],
        )
        .sin_cache()
    }

    fn formulario(&self, ruta: &str, campos: &[(&str, &str)]) -> Request {
        Request::post(
            format!("{}{ruta}", self.api),
            en_formulario(campos),
            vec![(
                "Content-Type".to_owned(),
                "application/x-www-form-urlencoded".to_owned(),
            )],
        )
    }
}

fn en_formulario(campos: &[(&str, &str)]) -> String {
    let mut url = Url::parse("https://itch.io/").expect("es fija");
    url.query_pairs_mut().extend_pairs(campos);
    url.query().unwrap_or_default().to_owned()
}

/// A dónde vuelve el navegador al acabar: un puerto de este Mac.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Vuelta(String);

impl Vuelta {
    /// El puerto en el que se está escuchando.
    #[must_use]
    pub fn al_puerto(puerto: u16) -> Self {
        Self(format!("http://127.0.0.1:{puerto}{VUELTA}"))
    }

    /// La dirección, sin lo que trae detrás.
    #[must_use]
    pub fn donde(&self) -> &str {
        &self.0
    }
}

/// Una vez que se entra. No se puede imprimir: con lo que lleva dentro, el código del navegador ya vale.
#[derive(Clone)]
pub struct Entrada {
    secreto: String,
    senal: String,
}

impl std::fmt::Debug for Entrada {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Entrada(…)")
    }
}

/// Lo que trae el navegador al volver.
#[derive(Clone, PartialEq, Eq)]
pub enum Traido {
    /// La persona ha dicho que sí, y el código.
    Codigo(String),
    /// Ha dicho que no.
    No,
}

impl std::fmt::Debug for Traido {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Codigo(_) => "Codigo(…)",
            Self::No => "No",
        })
    }
}

impl Entrada {
    /// Una nueva, con sus dos secretos al azar.
    #[must_use]
    pub fn nueva() -> Self {
        let azar = || {
            let mut azar = [0_u8; 32];
            // SAFETY: se escriben justo los bytes que tiene.
            unsafe { libc::arc4random_buf(azar.as_mut_ptr().cast(), azar.len()) };
            URL_SAFE_NO_PAD.encode(azar)
        };
        Self {
            secreto: azar(),
            senal: azar(),
        }
    }

    /// La página de itch.io en la que la persona entra y dice que sí.
    #[must_use]
    pub fn pagina(&self, cliente: &str, vuelta: &Vuelta) -> String {
        let reto = URL_SAFE_NO_PAD.encode(Sha256::digest(self.secreto.as_bytes()));
        let permisos = PERMISOS.join(" ");
        let campos = en_formulario(&[
            ("client_id", cliente),
            ("scope", permisos.as_str()),
            ("redirect_uri", vuelta.0.as_str()),
            ("response_type", "code"),
            ("code_challenge", reto.as_str()),
            ("code_challenge_method", "S256"),
            ("state", self.senal.as_str()),
        ]);
        format!("https://itch.io/user/oauth?{campos}")
    }

    /// Lo que dice la primera línea de lo que pide el navegador al volver. Nada si no es la vuelta de esta
    /// entrada: a un puerto de este Mac puede llamar cualquier página.
    #[must_use]
    pub fn leer(&self, primera_linea: &str) -> Option<Traido> {
        let mut partes = primera_linea.split_whitespace();
        let (metodo, ruta) = (partes.next()?, partes.next()?);
        let url = Url::parse("http://127.0.0.1").ok()?.join(ruta).ok()?;
        if metodo != "GET" || url.path() != VUELTA || !ruta.starts_with('/') {
            return None;
        }
        let campo = |cual: &str| {
            url.query_pairs()
                .find(|(nombre, _)| nombre == cual)
                .map(|(_, valor)| valor.into_owned())
        };
        if campo("state")? != self.senal {
            return None;
        }
        if campo("error").is_some() {
            return Some(Traido::No);
        }
        campo("code").filter(|c| !c.is_empty()).map(Traido::Codigo)
    }
}

/// La clave que da a cambio del código.
///
/// # Errors
/// Con lo que hay que decirle a la persona si no la da o le faltan permisos.
pub fn leer_canje(estado: u16, cuerpo: &str) -> Result<Clave, String> {
    if estado != 200 {
        return Err(match estado {
            429 | 500.. => t!("itch.io no contesta ahora mismo. Prueba dentro de un rato"),
            _ => t!("itch.io no ha aceptado la entrada. Vuelve a intentarlo"),
        }
        .to_owned());
    }
    let v: Value = serde_json::from_str(cuerpo).map_err(|_| raro())?;
    let clave = v["access_token"].as_str().ok_or_else(raro)?;
    let dados: Vec<&str> = v["scope"]
        .as_str()
        .unwrap_or_default()
        .split_whitespace()
        .collect();
    // Un permiso da también los que cuelgan de él: «profile» trae «profile:owned».
    let hay = |p: &str| {
        dados
            .iter()
            .any(|d| p == *d || p.strip_prefix(d).is_some_and(|r| r.starts_with(':')))
    };
    if !PERMISOS.iter().all(|p| hay(p)) {
        return Err(
            t!("itch.io no ha dado permiso para ver tus compras y descargarlas").to_owned(),
        );
    }
    Clave::nueva(clave).map_err(|_| raro())
}

/// Cómo se llama quien ha entrado.
///
/// # Errors
/// Si no lo dice.
pub fn leer_perfil(estado: u16, cuerpo: &str) -> Result<String, Fallo> {
    let v = leer(estado, cuerpo)?;
    let u = &v["user"];
    u["display_name"]
        .as_str()
        .filter(|n| !n.trim().is_empty())
        .or_else(|| u["username"].as_str())
        .map(nombre)
        .filter(|n| !n.is_empty())
        .ok_or(Fallo::Raro)
}

/// Por qué no se ha podido leer algo de la cuenta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fallo {
    /// La clave ya no vale: se ha quitado el permiso en itch.io.
    Fuera,
    /// Pide esperar.
    Espera,
    /// Eso ya no está, o no con esta cuenta.
    NoEsta,
    /// No contesta.
    Caido,
    /// Contesta algo que no se entiende.
    Raro,
}

impl Fallo {
    /// Dicho a la persona.
    #[must_use]
    pub fn frase(self) -> String {
        match self {
            Self::Fuera => t!("itch.io ya no acepta tu sesión: entra otra vez").to_owned(),
            Self::Espera => t!("itch.io pide esperar un poco").to_owned(),
            Self::NoEsta => t!("itch.io ya no lo da con tu cuenta").to_owned(),
            Self::Caido => t!("itch.io no contesta ahora mismo").to_owned(),
            Self::Raro => raro(),
        }
    }
}

fn raro() -> String {
    t!("itch.io ha contestado algo que no se entiende").to_owned()
}

fn leer(estado: u16, cuerpo: &str) -> Result<Value, Fallo> {
    match estado {
        200 => {}
        401 => return Err(Fallo::Fuera),
        429 => return Err(Fallo::Espera),
        400..=499 => return Err(Fallo::NoEsta),
        _ => return Err(Fallo::Caido),
    }
    let v: Value = serde_json::from_str(cuerpo).map_err(|_| Fallo::Raro)?;
    // Contesta 200 también a lo que no puede dar.
    if v["errors"].as_array().is_some_and(|e| !e.is_empty()) {
        return Err(Fallo::NoEsta);
    }
    Ok(v)
}

/// Para qué sistema es.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Para {
    /// macOS.
    Mac,
    /// Windows.
    Windows,
    /// Linux.
    Linux,
    /// Android.
    Android,
}

impl Para {
    /// Todos, el de aquí delante.
    pub const TODOS: [Self; 4] = [Self::Mac, Self::Windows, Self::Linux, Self::Android];

    /// Cómo se llama.
    #[must_use]
    pub fn nombre(self) -> &'static str {
        match self {
            Self::Mac => "Mac",
            Self::Windows => "Windows",
            Self::Linux => "Linux",
            Self::Android => "Android",
        }
    }

    /// Cómo lo llama itch.io.
    fn suyo(self) -> &'static str {
        match self {
            Self::Mac => "osx",
            Self::Windows => "windows",
            Self::Linux => "linux",
            Self::Android => "android",
        }
    }

    /// Los que dice un juego o un archivo, que itch.io cuenta de dos maneras.
    fn de(v: &Value) -> Vec<Self> {
        let rasgos = v["traits"].as_array();
        let es = |p: Self| {
            let suyo = p.suyo();
            let si = |v: &Value| !matches!(v, Value::Null | Value::Bool(false));
            si(&v["platforms"][suyo])
                || rasgos.is_some_and(|r| {
                    r.iter()
                        .filter_map(Value::as_str)
                        .any(|r| r.strip_prefix("p_") == Some(suyo))
                })
        };
        Self::TODOS.into_iter().filter(|p| es(*p)).collect()
    }
}

/// Algo que la persona ha comprado, reclamado o recibido.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Compra {
    /// Con qué se baja: el número de su clave de descarga. Solo vale con su cuenta.
    pub llave: u64,
    /// Número del juego.
    pub juego: u64,
    /// Título.
    pub titulo: String,
    /// Quién lo hace.
    pub autor: String,
    /// Su página, `https://`.
    pub web: String,
    /// Su portada.
    pub caratula: Option<String>,
    /// Es un juego; si no, música, un libro, material…
    pub es_juego: bool,
    /// Para qué sistemas dice su autor que es.
    pub para: Vec<Para>,
    /// Cuándo se compró, en segundos Unix.
    pub cuando: Option<i64>,
}

/// Una página de compras. Vacía es que ya no hay más: pueden venir menos de las pedidas y quedar otras.
///
/// # Errors
/// Si no las da.
pub fn leer_comprado(estado: u16, cuerpo: &str) -> Result<Option<Vec<Compra>>, Fallo> {
    let v = leer(estado, cuerpo)?;
    // Sin nada que dar, en su lugar puede venir un objeto vacío.
    let Some(llaves) = v["owned_keys"].as_array().filter(|l| !l.is_empty()) else {
        return match &v["owned_keys"] {
            Value::Array(_) | Value::Object(_) => Ok(None),
            _ => Err(Fallo::Raro),
        };
    };
    Ok(Some(llaves.iter().filter_map(compra).collect()))
}

fn compra(v: &Value) -> Option<Compra> {
    let j = &v["game"];
    let titulo = Some(nombre(j["title"].as_str()?)).filter(|t| !t.is_empty())?;
    Some(Compra {
        llave: v["id"].as_u64()?,
        juego: v["game_id"].as_u64().or_else(|| j["id"].as_u64())?,
        titulo,
        autor: j["user"]["display_name"]
            .as_str()
            .or_else(|| j["user"]["username"].as_str())
            .map(nombre)
            .unwrap_or_default(),
        web: j["url"].as_str().and_then(su_web).unwrap_or_default(),
        caratula: j["cover_url"]
            .as_str()
            .filter(|u| crate::caratulas::admitida(u))
            .map(str::to_owned),
        es_juego: j["classification"].as_str().is_none_or(|c| c == "game"),
        para: Para::de(j),
        cuando: v["created_at"].as_str().and_then(fecha),
    })
}

/// Un nombre que ha escrito cualquiera: sin saltos ni letras que den la vuelta al texto.
fn nombre(texto: &str) -> String {
    limpio(&crate::texto::al_derecho(texto)).trim().to_owned()
}

/// Lo más que mide el nombre de un archivo, en bytes: macOS admite 255, y el motor añade algo al bajarlo.
const LARGO_DE_NOMBRE: usize = 200;

/// El nombre de un archivo. Uno largo se corta por el medio: la extensión dice qué es y cómo se abre.
fn nombre_de_archivo(texto: &str) -> Option<String> {
    let limpio: String = crate::texto::al_derecho(texto)
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| {
            if matches!(c, '/' | ':' | '\\') {
                '-'
            } else {
                c
            }
        })
        .collect();
    let limpio = limpio.trim().trim_start_matches('.');
    if limpio.is_empty() {
        return None;
    }
    if limpio.len() <= LARGO_DE_NOMBRE {
        return Some(limpio.to_owned());
    }
    let (tallo, extension) = match limpio.rsplit_once('.') {
        Some((tallo, ext)) if !ext.is_empty() && ext.len() <= 12 => (tallo, format!(".{ext}")),
        _ => (limpio, String::new()),
    };
    let cabe = tallo.floor_char_boundary(LARGO_DE_NOMBRE - extension.len());
    Some(format!("{}{extension}", tallo[..cabe].trim_end()))
}

/// La página de un juego, si es de itch.io.
fn su_web(url: &str) -> Option<String> {
    let mut url = Url::parse(url).ok()?;
    let suya = url
        .host_str()
        .is_some_and(|h| h == "itch.io" || h.ends_with(".itch.io"));
    if !suya || !url.username().is_empty() || url.password().is_some() || url.port().is_some() {
        return None;
    }
    if url.scheme() == "http" {
        url.set_scheme("https").ok()?;
    }
    (url.scheme() == "https").then(|| url.into())
}

/// Las compras sin repetir, lo último delante. De un juego que se tiene dos veces —comprado y en un
/// lote— se queda la clave más nueva.
#[must_use]
pub fn sin_repetir(compras: Vec<Compra>) -> Vec<Compra> {
    let mut vistos = std::collections::HashSet::new();
    let mut compras = compras;
    compras.sort_by_key(|c| std::cmp::Reverse((c.cuando, c.llave)));
    compras.retain(|c| vistos.insert(c.juego));
    compras
}

/// Qué es un archivo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tipo {
    /// Lo que se ha comprado.
    Principal,
    /// La banda sonora, un libro, los gráficos…: lo que lo acompaña.
    Extra,
}

/// Qué versión de un archivo es.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Version {
    /// Subida con la herramienta de itch.io, que las numera.
    Numerada {
        /// Número único.
        id: u64,
        /// El que le toca en su canal.
        numero: u64,
        /// Cómo la llama su autor.
        dicha: Option<String>,
    },
    /// Subida desde la web: solo se sabe cuándo se tocó y cuánto mide.
    Suelta {
        /// Segundos Unix.
        cuando: Option<i64>,
        /// Bytes.
        tamano: Option<u64>,
    },
}

impl Version {
    /// Lo que la distingue de otra del mismo archivo.
    #[must_use]
    pub fn sello(&self) -> String {
        match self {
            Self::Numerada { id, .. } => format!("v{id}"),
            Self::Suelta { cuando, tamano } => format!(
                "f{}-{}",
                cuando.unwrap_or_default(),
                tamano.unwrap_or_default()
            ),
        }
    }

    /// ¿Es otra que la guardada? De una subida desde la web, la fecha cambia también si su autor solo le
    /// cambia el nombre: con el mismo tamaño no se da por nueva.
    #[must_use]
    pub fn es_otra(&self, guardada: &Self) -> bool {
        match (self, guardada) {
            (Self::Numerada { id, .. }, Self::Numerada { id: antes, .. }) => id != antes,
            (Self::Suelta { tamano, .. }, Self::Suelta { tamano: antes, .. }) => tamano != antes,
            _ => true,
        }
    }

    /// Dicha a la persona, si la dice alguien: «1.2.3», «n.º 14». De una suelta, nada: solo hay fecha.
    #[must_use]
    pub fn dicha(&self) -> Option<String> {
        match self {
            Self::Numerada { dicha: Some(d), .. } => Some(d.clone()),
            Self::Numerada { numero, .. } => Some(tf!("n.º {numero}")),
            Self::Suelta { .. } => None,
        }
    }

    /// Cuándo se subió, si es lo único que se sabe.
    #[must_use]
    pub fn cuando(&self) -> Option<i64> {
        match self {
            Self::Numerada { .. } => None,
            Self::Suelta { cuando, .. } => *cuando,
        }
    }
}

/// Un archivo de una compra.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Archivo {
    /// Número.
    pub id: u64,
    /// Cómo se llama en el disco.
    pub nombre: String,
    /// Cómo lo llama su autor.
    pub titulo: Option<String>,
    /// Bytes.
    pub tamano: Option<u64>,
    /// Para qué sistemas.
    pub para: Vec<Para>,
    /// Qué es.
    pub tipo: Tipo,
    /// Es una demo.
    pub demo: bool,
    /// Está en otra web: no se baja desde aquí.
    pub fuera: bool,
    /// Qué versión.
    pub version: Version,
}

impl Archivo {
    /// ¿Se puede guardar?
    #[must_use]
    pub fn se_baja(&self) -> bool {
        !self.fuera
    }

    /// ¿Es de alguno de esos sistemas? Lo que no dice ninguno —un libro, música— vale para todos.
    #[must_use]
    pub fn sirve_en(&self, sistemas: &[Para]) -> bool {
        self.para.is_empty() || self.para.iter().any(|p| sistemas.contains(p))
    }
}

/// Los archivos de una compra, lo de este Mac delante.
///
/// # Errors
/// Si no los da.
pub fn leer_archivos(estado: u16, cuerpo: &str) -> Result<Vec<Archivo>, Fallo> {
    let v = leer(estado, cuerpo)?;
    let lista = match &v["uploads"] {
        Value::Array(lista) => lista.as_slice(),
        // Sin ninguno puede venir un objeto vacío.
        Value::Object(o) if o.is_empty() => &[],
        _ => return Err(Fallo::Raro),
    };
    let mut archivos: Vec<Archivo> = lista.iter().take(ARCHIVOS).filter_map(archivo).collect();
    archivos.sort_by_key(|a| {
        (
            a.tipo == Tipo::Extra,
            a.demo,
            a.para.iter().min().copied().map_or(4, |p| p as u8),
        )
    });
    Ok(archivos)
}

fn archivo(v: &Value) -> Option<Archivo> {
    // Lo que se juega en la propia página no es un archivo que guardar.
    let tipo = match v["type"].as_str().unwrap_or("default") {
        "default" => Tipo::Principal,
        "html" | "flash" | "unity" | "java" => return None,
        _ => Tipo::Extra,
    };
    if v["preorder"].as_bool() == Some(true) {
        return None;
    }
    let tamano = v["size"].as_u64().filter(|t| *t > 0);
    let cuando = ["updated_at", "created_at"]
        .into_iter()
        .find_map(|c| v[c].as_str())
        .and_then(fecha);
    let b = &v["build"];
    let version = match b["id"].as_u64().or_else(|| v["build_id"].as_u64()) {
        Some(id) => Version::Numerada {
            id,
            numero: b["version"].as_u64().unwrap_or_default(),
            dicha: b["user_version"]
                .as_str()
                .map(nombre)
                .filter(|d| !d.is_empty()),
        },
        None => Version::Suelta { cuando, tamano },
    };
    Some(Archivo {
        id: v["id"].as_u64()?,
        nombre: nombre_de_archivo(v["filename"].as_str()?)?,
        titulo: v["display_name"]
            .as_str()
            .map(nombre)
            .filter(|t| !t.is_empty()),
        tamano,
        para: Para::de(v),
        tipo,
        demo: v["demo"].as_bool() == Some(true)
            || v["traits"]
                .as_array()
                .is_some_and(|r| r.iter().any(|r| r == "demo")),
        fuera: v["storage"].as_str() == Some("external"),
        version,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clave() -> Clave {
        Clave::nueva("muysecreta").expect("clave")
    }

    fn campos(texto: &str) -> std::collections::HashMap<String, String> {
        Url::parse(&format!("https://x.example/?{texto}"))
            .expect("campos")
            .query_pairs()
            .into_owned()
            .collect()
    }

    #[test]
    fn se_entra_en_su_web_sin_mandar_el_secreto() {
        let (entrada, vuelta) = (Entrada::nueva(), Vuelta::al_puerto(34_567));
        let pagina = entrada.pagina("undaload", &vuelta);
        assert!(
            pagina.starts_with("https://itch.io/user/oauth?"),
            "{pagina}"
        );
        assert!(!pagina.contains(&entrada.secreto));
        let c = campos(pagina.split_once('?').expect("campos").1);
        assert_eq!(c["scope"], "profile:me profile:owned game:view:uploads");
        assert_eq!(c["redirect_uri"], "http://127.0.0.1:34567/callback");
        assert_eq!(
            (&*c["response_type"], &*c["code_challenge_method"]),
            ("code", "S256")
        );
        let canje = Servidor::default().canje("undaload", &entrada, &vuelta, "abc");
        let cuerpo = campos(canje.cuerpo.as_deref().expect("cuerpo"));
        // Lo que se mandó antes sale de lo que se manda ahora: así sabe que es el mismo programa.
        let reto = URL_SAFE_NO_PAD.encode(Sha256::digest(cuerpo["code_verifier"].as_bytes()));
        assert_eq!(c["code_challenge"], reto);
        assert!((43..=128).contains(&cuerpo["code_verifier"].len()));
        assert_eq!(cuerpo["redirect_uri"], c["redirect_uri"]);
        assert_eq!(canje.url, "https://api.itch.io/oauth/token");
        assert_eq!(canje.header("authorization"), None);
        assert_ne!(Entrada::nueva().secreto, entrada.secreto);
    }

    /// El ejemplo de la norma (RFC 7636, apéndice B).
    #[test]
    fn el_reto_es_el_de_la_norma() {
        let entrada = Entrada {
            secreto: "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk".to_owned(),
            senal: "s".to_owned(),
        };
        let pagina = entrada.pagina("c", &Vuelta::al_puerto(1));
        assert!(pagina.contains("E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"));
    }

    #[test]
    fn solo_vale_la_vuelta_de_esta_entrada() {
        let e = Entrada {
            secreto: "x".to_owned(),
            senal: "mia".to_owned(),
        };
        assert_eq!(
            e.leer("GET /callback?code=abc&state=mia HTTP/1.1"),
            Some(Traido::Codigo("abc".to_owned()))
        );
        assert_eq!(
            e.leer("GET /callback?error=access_denied&state=mia HTTP/1.1"),
            Some(Traido::No)
        );
        for ajena in [
            "GET /callback?code=abc&state=otra HTTP/1.1",
            "GET /callback?code=abc HTTP/1.1",
            "GET /callback?state=mia HTTP/1.1",
            "GET /callback?error=access_denied HTTP/1.1",
            "POST /callback?code=abc&state=mia HTTP/1.1",
            "GET /favicon.ico HTTP/1.1",
            "GET http://otra.example/callback?code=abc&state=mia HTTP/1.1",
            "",
        ] {
            assert_eq!(e.leer(ajena), None, "{ajena}");
        }
    }

    #[test]
    fn nada_de_lo_secreto_se_imprime() {
        let e = Entrada::nueva();
        let dicho = format!("{e:?} {:?}", Traido::Codigo("abc".to_owned()));
        assert!(!dicho.contains(&e.secreto) && !dicho.contains(&e.senal) && !dicho.contains("abc"));
    }

    #[test]
    fn sin_todos_los_permisos_no_se_entra() {
        let con = |scope: &str| {
            leer_canje(
                200,
                &format!(r#"{{"access_token":"abc","token_type":"bearer","scope":"{scope}"}}"#),
            )
        };
        assert_eq!(
            con("profile:me profile:owned game:view:uploads").map(|c| c.en_claro().to_owned()),
            Ok("abc".to_owned())
        );
        assert!(con("profile game:view:uploads").is_ok());
        assert!(con("profile:me profile:owned").is_err());
        assert!(con("profile:own game:view:uploads profile:me").is_err());
        assert!(leer_canje(400, r#"{"error":"invalid_grant"}"#).is_err());
        assert!(leer_canje(200, "<html>").is_err());
    }

    /// El ejemplo de su documentación, del 26-dic-2026.
    const PAGINA: &str = r#"{"page":1,"per_page":50,"owned_keys":[{"id":35859665,"game_id":341190,
      "purchase_id":3923754,"downloads":6,"created_at":"2022-03-10T23:46:36Z","updated_at":"2022-03-10T23:46:36Z",
      "game":{"id":341190,"title":"Pikuniku","url":"https://devolverdigital.itch.io/pikuniku",
      "cover_url":"https://img.itch.zone/aW1nLzE2OTA3NTIuanBn/315x250%23c/Ihj7Wa.jpg","type":"default",
      "classification":"game","min_price":1299,"traits":["p_windows","p_linux","p_osx","can_be_bought"],
      "user":{"id":46531,"username":"DevolverDigital","display_name":"Devolver Digital"}}}]}"#;

    #[test]
    fn se_lee_lo_comprado() {
        let compras = leer_comprado(200, PAGINA).unwrap().unwrap();
        let [c] = compras.as_slice() else {
            panic!("{compras:?}")
        };
        assert_eq!((c.llave, c.juego), (35_859_665, 341_190));
        assert_eq!((&*c.titulo, &*c.autor), ("Pikuniku", "Devolver Digital"));
        assert_eq!(c.para, [Para::Mac, Para::Windows, Para::Linux]);
        assert!(c.es_juego && c.caratula.is_some() && c.cuando.is_some());
        for vacia in [r#"{"owned_keys":[]}"#, r#"{"owned_keys":{}}"#] {
            assert_eq!(leer_comprado(200, vacia), Ok(None));
        }
        assert_eq!(leer_comprado(401, ""), Err(Fallo::Fuera));
        assert_eq!(leer_comprado(200, "{}"), Err(Fallo::Raro));
        assert_eq!(leer_comprado(503, "<html>"), Err(Fallo::Caido));
        assert_eq!(
            leer_comprado(200, r#"{"errors":["invalid key"]}"#),
            Err(Fallo::NoEsta)
        );
    }

    #[test]
    fn lo_que_escribe_su_autor_no_cuela_direcciones_ni_letras_raras() {
        let malo = PAGINA
            .replace(
                "https://devolverdigital.itch.io/pikuniku",
                "https://itch.io.example.org/x",
            )
            .replace("https://img.itch.zone/", "http://192.168.1.1/")
            .replace("Pikuniku", "Piku\\u202egpj\\nniku");
        let c = leer_comprado(200, &malo).unwrap().unwrap().remove(0);
        assert_eq!((&*c.web, c.caratula.as_deref()), ("", None));
        assert_eq!(c.titulo, "Pikugpjniku");
        assert_eq!(
            su_web("http://leafo.itch.io/x-moon").as_deref(),
            Some("https://leafo.itch.io/x-moon")
        );
        assert_eq!(su_web("file:///etc/passwd"), None);
    }

    #[test]
    fn de_lo_que_se_tiene_dos_veces_queda_uno() {
        let una = leer_comprado(200, PAGINA).unwrap().unwrap().remove(0);
        let otra = Compra {
            llave: 99_999_999,
            cuando: una.cuando.map(|c| c + 10),
            ..una.clone()
        };
        let quedan = sin_repetir(vec![una, otra]);
        assert_eq!(
            quedan.iter().map(|c| c.llave).collect::<Vec<_>>(),
            [99_999_999]
        );
    }

    const ARCHIVOS_DE_UNO: &str = r#"{"uploads":[
      {"id":3,"filename":"musica.zip","type":"soundtrack","size":30,"storage":"hosted","platforms":{}},
      {"id":2,"filename":"juego-win.zip","type":"default","size":20,"storage":"build","build_id":77,
       "build":{"id":77,"version":14,"user_version":null},"platforms":{"windows":"all"}},
      {"id":1,"filename":"juego-mac.zip","display_name":"Para Mac","type":"default","size":10,"storage":"build",
       "build":{"id":78,"version":15,"user_version":"1.2.3"},"platforms":{"osx":"all"}},
      {"id":4,"filename":"viejo.exe","type":"default","size":5,"storage":"hosted","traits":["p_windows","demo"],
       "updated_at":"2024-01-02T03:04:05Z"},
      {"id":5,"filename":"index.html","type":"html","size":5},
      {"id":6,"filename":"fuera","type":"default","storage":"external","platforms":{"linux":"all"}}]}"#;

    #[test]
    fn los_archivos_van_con_lo_de_este_mac_delante() {
        let a = leer_archivos(200, ARCHIVOS_DE_UNO).unwrap();
        assert_eq!(a.iter().map(|a| a.id).collect::<Vec<_>>(), [1, 2, 6, 4, 3]);
        assert_eq!(a[0].version.dicha().as_deref(), Some("1.2.3"));
        assert_eq!(a[1].version.dicha().as_deref(), Some("n.º 14"));
        assert!(!a[2].se_baja() && a[0].se_baja());
        assert!(a[3].demo && a[3].version.cuando().is_some());
        assert_eq!(a[4].tipo, Tipo::Extra);
        assert!(a[4].sirve_en(&[Para::Mac]) && !a[1].sirve_en(&[Para::Mac]));
        assert_eq!(leer_archivos(200, r#"{"uploads":{}}"#), Ok(Vec::new()));
        assert_eq!(leer_archivos(404, "{}"), Err(Fallo::NoEsta));
    }

    #[test]
    fn un_nombre_largo_no_pierde_la_extension() {
        let largo = format!("{}.dmg", "ñandú-".repeat(60));
        let corto = nombre_de_archivo(&largo).expect("nombre");
        assert!(
            corto.len() <= LARGO_DE_NOMBRE && corto.ends_with(".dmg"),
            "{corto}"
        );
        let de = |n: &str| nombre_de_archivo(n);
        assert_eq!(de("../../etc/x.zip").as_deref(), Some("-..-etc-x.zip"));
        assert_eq!(de(".oculto").as_deref(), Some("oculto"));
        assert_eq!(de("a\u{202e}gmd.exe").as_deref(), Some("agmd.exe"));
        assert_eq!(de(" .. "), None);
        let entero = format!("{}.zip", "a".repeat(120));
        assert_eq!(de(&entero), Some(entero));
    }

    #[test]
    fn se_sabe_cuando_hay_otra_version() {
        let numerada = |id| Version::Numerada {
            id,
            numero: 1,
            dicha: None,
        };
        let suelta = |cuando, tamano| Version::Suelta {
            cuando: Some(cuando),
            tamano: Some(tamano),
        };
        assert!(numerada(2).es_otra(&numerada(1)) && !numerada(1).es_otra(&numerada(1)));
        assert!(
            !suelta(9, 5).es_otra(&suelta(1, 5)),
            "solo le han cambiado el nombre"
        );
        assert!(suelta(9, 6).es_otra(&suelta(1, 5)));
        assert!(numerada(1).es_otra(&suelta(1, 5)));
    }

    #[test]
    fn la_clave_va_en_la_cabecera_y_nunca_en_la_direccion() {
        let s = Servidor::default();
        let c = leer_comprado(200, PAGINA).unwrap().unwrap().remove(0);
        let a = leer_archivos(200, ARCHIVOS_DE_UNO).unwrap().remove(0);
        for p in [
            s.comprado(&clave(), 1),
            s.archivos(&clave(), &c),
            s.perfil(&clave()),
        ] {
            assert!(!p.url.contains("secreta") && !p.cacheable, "{}", p.url);
            assert_eq!(p.header("authorization"), Some("Bearer muysecreta"));
        }
        assert_eq!(
            s.descarga(&c, &a),
            "https://api.itch.io/uploads/1/download?download_key_id=35859665#v78"
        );
    }

    #[test]
    fn se_sabe_quien_ha_entrado() {
        let de = |c: &str| leer_perfil(200, c);
        assert_eq!(
            de(r#"{"user":{"username":"ola","display_name":"Ola Marina"}}"#).as_deref(),
            Ok("Ola Marina")
        );
        assert_eq!(
            de(r#"{"user":{"username":"ola","display_name":""}}"#).as_deref(),
            Ok("ola")
        );
        assert_eq!(de("{}"), Err(Fallo::Raro));
    }
}
