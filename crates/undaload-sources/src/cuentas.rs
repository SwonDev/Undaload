//! Las cuentas que la persona conecta para bajar lo que un sitio no da a cualquiera: qué sitios hay, a
//! qué direcciones puede ir la clave de cada uno, y cómo se comprueba.
//!
//! La clave vive en el Llavero y, con la app abierta, en [`Cuentas`]. No se escribe en ningún otro
//! sitio: [`Clave`] no se puede imprimir ni guardar, y quien la pide solo la recibe para una dirección
//! de su propio dominio, por HTTPS. Al saltar a otro servidor se vuelve a preguntar, y ahí no la hay.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError, RwLock};

use reqwest::Url;
use serde_json::Value;

/// Lo más que mide una clave: una mucho más larga es que se ha pegado otra cosa.
const LARGO_MAXIMO: usize = 512;

/// Un sitio donde se puede tener cuenta.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Sitio {
    /// Hugging Face.
    HuggingFace,
    /// Civitai.
    Civitai,
    /// VirusTotal: otra opinión sobre un archivo.
    VirusTotal,
    /// itch.io: lo que la persona ha comprado. Su clave no se pega: se entra en su web.
    Itch,
}

impl Sitio {
    /// Todos, en el orden en que se enseñan.
    pub const TODOS: [Self; 4] = [
        Self::HuggingFace,
        Self::Civitai,
        Self::VirusTotal,
        Self::Itch,
    ];

    /// Los que tienen subtítulos.
    pub const DE_SUBTITULOS: [Self; 0] = [];

    /// Con qué nombre se guarda.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::HuggingFace => "huggingface",
            Self::Civitai => "civitai",

            Self::VirusTotal => "virustotal",
            Self::Itch => "itch",
        }
    }

    /// El que se guardó con ese nombre.
    #[must_use]
    pub fn de_id(id: &str) -> Option<Self> {
        Self::TODOS.into_iter().find(|s| s.id() == id)
    }

    /// Cómo se llama.
    #[must_use]
    pub fn nombre(self) -> &'static str {
        match self {
            Self::HuggingFace => "Hugging Face",
            Self::Civitai => "Civitai",

            Self::VirusTotal => "VirusTotal",
            Self::Itch => "itch.io",
        }
    }

    /// Con qué nombre está su clave en el Llavero.
    #[must_use]
    pub fn en_el_llavero(self) -> &'static str {
        match self {
            Self::HuggingFace => "cuenta-huggingface",
            Self::Civitai => "cuenta-civitai",

            Self::VirusTotal => "cuenta-virustotal",
            Self::Itch => "cuenta-itch",
        }
    }

    /// El único servidor al que puede ir su clave.
    fn servidor(self) -> &'static str {
        match self {
            Self::HuggingFace => "huggingface.co",
            Self::Civitai => "civitai.com",

            Self::VirusTotal => "www.virustotal.com",
            Self::Itch => "api.itch.io",
        }
    }

    /// La dirección de su web.
    #[must_use]
    pub fn origen(self) -> &'static str {
        match self {
            Self::HuggingFace => "https://huggingface.co",
            Self::Civitai => "https://civitai.com",

            Self::VirusTotal => "https://www.virustotal.com",
            Self::Itch => "https://itch.io",
        }
    }

    /// Dónde se crea la clave. Hugging Face deja elegidos los permisos en la propia dirección: solo leer
    /// los modelos con condiciones que la persona ya haya aceptado. Civitai no tiene permisos que elegir.
    #[must_use]
    pub fn pagina_para_crearla(self) -> &'static str {
        match self {
            Self::HuggingFace => {
                "https://huggingface.co/settings/tokens/new?tokenType=fineGrained&displayName=Undaload&canReadGatedRepos=true"
            }
            Self::Civitai => "https://civitai.com/user/account",

            Self::VirusTotal => "https://www.virustotal.com/gui/my-apikey",
            // Donde se ve y se quita el permiso que se le dio.
            Self::Itch => "https://itch.io/user/settings/api-keys",
        }
    }

    /// ¿Hay que presentarse siempre? Las condiciones de Civitai (§11.4) solo dejan usarlo desde otro
    /// programa con la cuenta de cada uno; a Hugging Face, lo público se le pide sin decir quién es.
    #[must_use]
    pub fn siempre_con_cuenta(self) -> bool {
        self != Self::HuggingFace
    }

    /// ¿Se usa también con la búsqueda privada? Solo Civitai: sin cuenta no contesta a nadie, y quien pone la suya es para
    /// usarla. Se le pregunta por donde vaya lo demás, por Tor o, si falla, por la normal; sabe de quién es, y se dice.
    #[must_use]
    pub fn tambien_en_privado(self) -> bool {
        self == Self::Civitai
    }

    /// Qué hacer en esa página, en dos pasos.
    #[must_use]
    pub fn pasos(self) -> [&'static str; 2] {
        match self {
            Self::HuggingFace => [
                "En la página que se abre, entra con tu cuenta y pulsa «Create token». El permiso justo ya va elegido: leer los modelos que tú hayas aceptado.",
                "Copia la clave, que empieza por «hf_», y pégala aquí.",
            ],
            Self::Civitai => [
                "En la página que se abre, entra con tu cuenta, baja hasta «API Keys» y pulsa «Add API key».",
                "Copia la clave que te enseña, que solo se ve una vez, y pégala aquí.",
            ],

            Self::VirusTotal => [
                "En la página que se abre, entra con tu cuenta, que es gratis.",
                "Copia tu «API Key» y pégala aquí.",
            ],
            Self::Itch => [
                "Se abre itch.io en tu navegador: entra con tu cuenta, si no lo habías hecho.",
                "Di que sí a los permisos que pide y vuelve aquí.",
            ],
        }
    }

    /// Se entra en su web, sin copiar ninguna clave.
    #[must_use]
    pub fn se_entra(self) -> bool {
        self == Self::Itch
    }

    /// Para qué sirve conectarla.
    #[must_use]
    pub fn para_que(self) -> &'static str {
        match self {
            Self::HuggingFace => "Para descargar modelos que piden aceptar sus condiciones",
            Self::Civitai => {
                "Para ver y descargar sus modelos: Civitai pide que cada uno use su cuenta"
            }

            Self::VirusTotal => "Para pedir otra opinión sobre un archivo a decenas de antivirus",
            Self::Itch => "Para ver lo que has comprado y guardarlo en tu disco",
        }
    }

    /// A qué dirección se pregunta de quién es la clave.
    #[must_use]
    pub fn comprobacion(self) -> &'static str {
        match self {
            Self::HuggingFace => "https://huggingface.co/api/whoami-v2",
            Self::Civitai => "https://civitai.com/api/v1/me",

            // La huella del archivo de prueba que usan todos los antivirus: no dice nada de la persona.
            Self::VirusTotal => {
                "https://www.virustotal.com/api/v3/files/275a021bbfb6489e54d471899f7db9d1663fc695ec2fe2a2c4538aabf651fd0f"
            }
            Self::Itch => "https://api.itch.io/profile",
        }
    }

    /// Esa pregunta, con la clave como la pide cada uno.
    #[must_use]
    pub fn pregunta(self, clave: &Clave) -> crate::net::Request {
        let url = self.comprobacion();
        match self {
            Self::HuggingFace | Self::Civitai | Self::Itch => crate::net::Request::get(
                url,
                vec![(
                    "Authorization".to_owned(),
                    format!("Bearer {}", clave.en_claro()),
                )],
            ),
            Self::VirusTotal => crate::net::Request::get(url, crate::opinion::cabeceras(clave)),
        }
    }

    /// Lo que contesta a esa pregunta.
    ///
    /// # Errors
    /// Con lo que hay que decirle a la persona si la clave no vale o el sitio no contesta como siempre.
    pub fn leer_cuenta(self, estado: u16, cuerpo: &str) -> Result<Cuenta, String> {
        match estado {
            200 => {}
            401 | 403 => {
                return Err(format!(
                    "{} no reconoce esa clave. Cópiala otra vez o crea una nueva",
                    self.nombre()
                ));
            }
            429 => {
                return Err(format!(
                    "{} pide esperar un poco antes de volver a preguntar",
                    self.nombre()
                ));
            }
            _ => return Err(format!("{} no contesta ahora mismo", self.nombre())),
        }
        let sin_nombre = self == Self::VirusTotal;
        if sin_nombre {
            return Ok(Cuenta {
                nombre: self.nombre().to_owned(),
                aviso: None,
            });
        }
        if self == Self::Itch {
            return crate::compras::leer_perfil(estado, cuerpo)
                .map(|nombre| Cuenta {
                    nombre,
                    aviso: None,
                })
                .map_err(crate::compras::Fallo::frase);
        }
        let raro = || format!("{} ha contestado algo que no se entiende", self.nombre());
        let v: Value = serde_json::from_str(cuerpo).map_err(|_| raro())?;
        let nombre = match self {
            Self::HuggingFace => &v["name"],
            _ => &v["username"],
        };
        let nombre = nombre
            .as_str()
            .map(crate::abierto::limpio)
            .filter(|n| !n.is_empty())
            .ok_or_else(raro)?;
        let permisos = &v["auth"]["accessToken"];
        let aviso = (self == Self::HuggingFace)
            .then(|| match permisos["role"].as_str() {
                Some("fineGrained")
                    if permisos["fineGrained"]["canReadGatedRepos"] == Value::Bool(false) =>
                {
                    Some("Esta clave no puede leer modelos con condiciones: crea otra desde aquí")
                }
                Some("write") => Some(
                    "Esta clave también puede cambiar tus modelos, y Undaload solo necesita leer: mejor crea una desde aquí",
                ),
                _ => None,
            })
            .flatten();
        Ok(Cuenta { nombre, aviso })
    }
}

/// De quién es una clave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cuenta {
    /// Nombre de usuario.
    pub nombre: String,
    /// Algo que conviene saber de esa clave.
    pub aviso: Option<&'static str>,
}

/// Una clave. No se puede imprimir ni guardar sin pedirlo expresamente.
#[derive(Clone, PartialEq, Eq)]
pub struct Clave(String);

impl Clave {
    /// La que se ha pegado, sin lo que suele venir pegado a ella.
    ///
    /// # Errors
    /// Si está vacía o no puede ser una clave.
    pub fn nueva(texto: &str) -> Result<Self, &'static str> {
        let limpia = texto.trim().trim_matches(['"', '\'', '`']).trim();
        let limpia = limpia.strip_prefix("Bearer ").unwrap_or(limpia).trim();
        if limpia.is_empty() {
            return Err("Falta pegar la clave");
        }
        // Una dirección, una frase o una línea de más.
        if limpia.len() > LARGO_MAXIMO
            || !limpia
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        {
            return Err("Eso no parece una clave: cópiala entera y sin nada más");
        }
        Ok(Self(limpia.to_owned()))
    }

    /// La clave en claro, para el Llavero y para la cabecera de una petición.
    #[must_use]
    pub fn en_claro(&self) -> &str {
        &self.0
    }

    /// La cabecera que la lleva, marcada para que nadie la escriba en un registro.
    #[must_use]
    pub fn cabecera(&self) -> Option<reqwest::header::HeaderValue> {
        let mut valor =
            reqwest::header::HeaderValue::from_str(&format!("Bearer {}", self.0)).ok()?;
        valor.set_sensitive(true);
        Some(valor)
    }
}

impl std::fmt::Debug for Clave {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Clave(…)")
    }
}

/// Por qué un sitio no da un archivo, cuando tiene que ver con la cuenta.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Que {
    /// Hace falta una cuenta y no hay ninguna conectada.
    SinCuenta,
    /// La clave ya no vale: ha caducado o se ha borrado.
    Caducada,
    /// La clave vale, pero no deja leer esto.
    SinPermiso,
    /// Hay que aceptar unas condiciones en su página.
    Condiciones,
    /// Están aceptadas y falta que el autor diga que sí.
    PorAprobar,
    /// Hay cuenta, pero con la búsqueda privada no se usa.
    Callada,
}

impl Que {
    const TODOS: [(&'static str, Self); 6] = [
        ("sin-cuenta", Self::SinCuenta),
        ("caducada", Self::Caducada),
        ("sin-permiso", Self::SinPermiso),
        ("condiciones", Self::Condiciones),
        ("por-aprobar", Self::PorAprobar),
        ("callada", Self::Callada),
    ];
}

/// Lo que falta para que un sitio dé un archivo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Falta {
    /// Quién lo pide.
    pub sitio: Sitio,
    /// Qué pide.
    pub que: Que,
}

impl Falta {
    /// Con qué se guarda.
    #[must_use]
    pub fn clave(self) -> String {
        let que = Que::TODOS
            .iter()
            .find(|(_, q)| *q == self.que)
            .map_or("", |(nombre, _)| nombre);
        format!("{}:{que}", self.sitio.id())
    }

    /// Lo guardado con [`Self::clave`].
    #[must_use]
    pub fn de_clave(texto: &str) -> Option<Self> {
        let (sitio, que) = texto.split_once(':')?;
        Some(Self {
            sitio: Sitio::de_id(sitio)?,
            que: Que::TODOS.iter().find(|(nombre, _)| *nombre == que)?.1,
        })
    }

    /// Dicho a la persona.
    #[must_use]
    pub fn frase(self) -> String {
        let sitio = self.sitio.nombre();
        match self.que {
            Que::SinCuenta => format!("{sitio} pide una cuenta para descargar esto"),
            Que::Caducada if self.sitio.se_entra() => {
                format!("{sitio} ya no acepta tu sesión: entra otra vez")
            }
            Que::Caducada => format!("Tu clave de {sitio} ya no vale: conecta la cuenta otra vez"),
            Que::SinPermiso => match self.sitio {
                Sitio::HuggingFace => {
                    "Tu clave de Hugging Face no deja leer modelos con condiciones: crea otra desde Cuentas"
                        .to_owned()
                }
                Sitio::Itch => {
                    "itch.io ya no da este archivo con tu cuenta: míralo en su página".to_owned()
                }
                _ => {
                    "Civitai no deja descargar esto con tu cuenta: puede ser de acceso anticipado o de pago"
                        .to_owned()
                }
            },
            Que::Condiciones => {
                format!("Hay que aceptar sus condiciones en {sitio}, con tu cuenta")
            }
            Que::PorAprobar => {
                "Ya lo has pedido: falta que su autor te dé permiso".to_owned()
            }
            Que::Callada => format!(
                "Con la búsqueda privada no se usa tu cuenta de {sitio}, y esto la pide"
            ),
        }
    }

    /// Lo que contesta un sitio a una petición, si es que falta algo de la cuenta. `con_clave`: la
    /// petición la llevaba.
    #[must_use]
    pub fn leer(
        sitio: Sitio,
        estado: u16,
        codigo: Option<&str>,
        mensaje: Option<&str>,
        con_clave: bool,
        callada: bool,
    ) -> Option<Self> {
        let que = match (sitio, estado) {
            (_, 401) if con_clave => Que::Caducada,
            (Sitio::HuggingFace, 401 | 403) if codigo == Some("GatedRepo") => {
                let dicho = mensaje.unwrap_or_default().to_ascii_lowercase();
                if !con_clave {
                    Que::SinCuenta
                } else if dicho.contains("fine-grained token") {
                    Que::SinPermiso
                } else if dicho.contains("awaiting a review") {
                    Que::PorAprobar
                } else {
                    Que::Condiciones
                }
            }
            (Sitio::HuggingFace, 403)
                if con_clave
                    && mensaje.is_some_and(|m| {
                        m.to_ascii_lowercase().contains("public gated repositories")
                    }) =>
            {
                Que::SinPermiso
            }
            (Sitio::Civitai, 401) => Que::SinCuenta,
            (Sitio::Civitai, 403) if con_clave => Que::SinPermiso,
            // De un juego que no es suyo o que han retirado dice 400, 403 o 404 según el caso.
            (Sitio::Itch, 400 | 403 | 404) if con_clave => Que::SinPermiso,
            _ => return None,
        };
        Some(Self {
            sitio,
            que: if que == Que::SinCuenta && callada && !sitio.tambien_en_privado() {
                Que::Callada
            } else {
                que
            },
        })
    }

    /// La página donde se arregla lo que pide `url`, si se arregla en una.
    #[must_use]
    pub fn pagina(self, url: &str) -> Option<String> {
        let direccion = Url::parse(url).ok()?;
        if direccion.scheme() != "https" || direccion.host_str() != Some(self.sitio.servidor()) {
            return None;
        }
        let mut tramos = direccion.path_segments()?;
        match self.sitio {
            Sitio::HuggingFace => {
                let (autor, nombre) = (tramos.next()?, tramos.next()?);
                Some(format!("https://huggingface.co/{autor}/{nombre}"))
            }
            Sitio::Civitai => {
                let version = tramos.next_back()?;
                version
                    .bytes()
                    .all(|b| b.is_ascii_digit())
                    .then(|| format!("https://civitai.com/model-versions/{version}"))
            }
            Sitio::VirusTotal | Sitio::Itch => None,
        }
    }
}

#[derive(Default)]
struct Dentro {
    claves: RwLock<HashMap<Sitio, Clave>>,
    /// Con la búsqueda privada, las cuentas se callan.
    callada: AtomicBool,
    /// Servidores de este equipo que hacen de sitio en las pruebas.
    ensayo: RwLock<Vec<(String, Sitio)>>,
}

/// Las claves de las cuentas conectadas. Todas las copias son la misma.
#[derive(Clone, Default)]
pub struct Cuentas(Arc<Dentro>);

impl std::fmt::Debug for Cuentas {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_set().entries(self.conectadas()).finish()
    }
}

impl Cuentas {
    /// Conecta una cuenta, o cambia su clave.
    pub fn poner(&self, sitio: Sitio, clave: Clave) {
        self.0
            .claves
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(sitio, clave);
    }

    /// Olvida la clave de un sitio, y la da por si hay que devolverla.
    pub fn quitar(&self, sitio: Sitio) -> Option<Clave> {
        self.0
            .claves
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&sitio)
    }

    /// Con la búsqueda privada no se usa ninguna, salvo las que dice [`Sitio::tambien_en_privado`].
    pub fn callar(&self, callada: bool) {
        self.0.callada.store(callada, Ordering::Release);
    }

    /// ¿Están calladas por la búsqueda privada?
    #[must_use]
    pub fn calladas(&self) -> bool {
        self.0.callada.load(Ordering::Acquire)
    }

    /// Los sitios que tienen cuenta.
    #[must_use]
    pub fn conectadas(&self) -> Vec<Sitio> {
        let claves = self.0.claves.read().unwrap_or_else(PoisonError::into_inner);
        Sitio::TODOS
            .into_iter()
            .filter(|s| claves.contains_key(s))
            .collect()
    }

    /// De qué sitio es esa dirección, si su servidor es exactamente el suyo, por HTTPS y en su puerto.
    #[must_use]
    pub fn sitio_de(&self, url: &Url) -> Option<Sitio> {
        let servidor = url.host_str()?;
        if !url.username().is_empty() || url.password().is_some() {
            return None;
        }
        if url.scheme() == "https" && url.port_or_known_default() == Some(443) {
            return Sitio::TODOS
                .into_iter()
                .find(|s| servidor.eq_ignore_ascii_case(s.servidor()));
        }
        let origen = format!("{servidor}:{}", url.port_or_known_default()?);
        self.0
            .ensayo
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|(de, _)| *de == origen)
            .map(|(_, sitio)| *sitio)
    }

    /// La clave que puede ir a esa dirección, si la hay y se puede usar.
    #[must_use]
    pub fn clave_para(&self, url: &Url) -> Option<Clave> {
        self.clave_de(self.sitio_de(url)?)
    }

    /// La clave de ese sitio, si la hay y se puede usar. Quien la pide sabe que solo va a su dirección.
    #[must_use]
    pub fn clave_de(&self, sitio: Sitio) -> Option<Clave> {
        if self.calladas() && !sitio.tambien_en_privado() {
            return None;
        }
        self.0
            .claves
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&sitio)
            .cloned()
    }

    /// Hace pasar a un servidor de este equipo por un sitio, para probarlo sin salir a Internet.
    #[doc(hidden)]
    pub fn ensayar(&self, sitio: Sitio, puerto: u16) {
        let origen = format!("127.0.0.1:{puerto}");
        let mut ensayo = self
            .0
            .ensayo
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        ensayo.retain(|(de, _)| *de != origen);
        ensayo.push((origen, sitio));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(texto: &str) -> Url {
        Url::parse(texto).expect("dirección")
    }

    fn con_las_dos() -> Cuentas {
        let cuentas = Cuentas::default();
        cuentas.poner(Sitio::HuggingFace, Clave::nueva("hf_secreta").unwrap());
        cuentas.poner(Sitio::Civitai, Clave::nueva("c1v1t41").unwrap());
        cuentas
    }

    #[test]
    fn la_clave_solo_es_para_su_dominio_y_por_https() {
        let cuentas = con_las_dos();
        let de = |u: &str| cuentas.clave_para(&url(u)).map(|c| c.en_claro().to_owned());
        assert_eq!(
            de("https://huggingface.co/a/b/resolve/main/x.gguf").as_deref(),
            Some("hf_secreta")
        );
        assert_eq!(
            de("https://civitai.com/api/download/models/1").as_deref(),
            Some("c1v1t41")
        );
        for ajena in [
            "http://huggingface.co/a/b",
            "https://huggingface.co:8443/a/b",
            "https://us.aws.cdn.hf.co/xet-bridge-us/x",
            "https://huggingface.co.example.org/a",
            "https://cdn.huggingface.co/a",
            "https://huggingface.co@example.org/a",
            "https://alguien:algo@huggingface.co/a",
            "https://b2.civitai.com/file/x",
            "https://image.civitai.com/x",
            "http://127.0.0.1:80/a",
        ] {
            assert_eq!(de(ajena), None, "{ajena}");
        }
    }

    #[test]
    fn con_la_busqueda_privada_no_hay_clave_para_nadie() {
        let cuentas = con_las_dos();
        cuentas.callar(true);
        assert!(
            cuentas
                .clave_para(&url("https://huggingface.co/a"))
                .is_none()
        );
        assert_eq!(cuentas.conectadas(), [Sitio::HuggingFace, Sitio::Civitai]);
        cuentas.callar(false);
        assert!(
            cuentas
                .clave_para(&url("https://huggingface.co/a"))
                .is_some()
        );
        cuentas.quitar(Sitio::HuggingFace);
        assert!(
            cuentas
                .clave_para(&url("https://huggingface.co/a"))
                .is_none()
        );
        assert_eq!(cuentas.conectadas(), [Sitio::Civitai]);
    }

    #[test]
    fn la_clave_no_se_imprime() {
        let cuentas = con_las_dos();
        let clave = Clave::nueva("hf_secreta").unwrap();
        let cabecera = clave.cabecera().unwrap();
        for dicho in [
            format!("{clave:?}"),
            format!("{cuentas:?}"),
            format!("{cabecera:?}"),
        ] {
            assert!(
                !dicho.contains("secreta") && !dicho.contains("c1v1"),
                "{dicho}"
            );
        }
        assert_eq!(cabecera.as_bytes(), b"Bearer hf_secreta");
    }

    #[test]
    fn se_acepta_lo_pegado_con_restos_y_no_otra_cosa() {
        for buena in [" hf_abc\n", "\"hf_abc\"", "Bearer hf_abc", "`hf_abc`"] {
            assert_eq!(Clave::nueva(buena).unwrap().en_claro(), "hf_abc", "{buena}");
        }
        for mala in [
            "",
            "   ",
            "https://huggingface.co/settings/tokens",
            "hf_abc def",
            "hf_abc\r\nX-Otra: 1",
            "clave-ñ",
        ] {
            assert!(Clave::nueva(mala).is_err(), "{mala}");
        }
        assert!(Clave::nueva(&"a".repeat(LARGO_MAXIMO + 1)).is_err());
    }

    #[test]
    fn se_sabe_de_quien_es_y_si_puede_de_mas_o_de_menos() {
        let hf = |permisos: &str| {
            Sitio::HuggingFace
                .leer_cuenta(
                    200,
                    &format!(
                        r#"{{"type":"user","name":"ola","auth":{{"type":"access_token","accessToken":{permisos}}}}}"#
                    ),
                )
                .unwrap()
        };
        let justa = hf(
            r#"{"role":"fineGrained","fineGrained":{"canReadGatedRepos":true,"global":[],"scoped":[]}}"#,
        );
        assert_eq!((justa.nombre.as_str(), justa.aviso), ("ola", None));
        let corta = hf(r#"{"role":"fineGrained","fineGrained":{"canReadGatedRepos":false}}"#);
        assert!(corta.aviso.unwrap().contains("condiciones"));
        assert!(hf(r#"{"role":"write"}"#).aviso.unwrap().contains("cambiar"));
        assert_eq!(hf(r#"{"role":"read"}"#).aviso, None);
        let civitai = Sitio::Civitai.leer_cuenta(200, r#"{"id":1,"username":"mar"}"#);
        assert_eq!(civitai.unwrap().nombre, "mar");
        for (estado, cuerpo) in [
            (401, r#"{"error":"Unauthorized"}"#),
            (200, "<html>"),
            (200, "{}"),
            (429, ""),
            (503, ""),
        ] {
            assert!(
                Sitio::Civitai.leer_cuenta(estado, cuerpo).is_err(),
                "{estado}"
            );
        }
    }

    #[test]
    fn se_distingue_lo_que_falta() {
        let leer = |sitio, estado, codigo, mensaje, con_clave| {
            Falta::leer(sitio, estado, codigo, mensaje, con_clave, false).map(|f| f.que)
        };
        let (hf, cv, g) = (Sitio::HuggingFace, Sitio::Civitai, Some("GatedRepo"));
        // Contestado de verdad el 23-dic-2026 sin clave y con una inventada.
        let sin = "Access to model meta-llama/Llama-3.2-1B is restricted. You must have access to it and be authenticated to access it. Please log in.";
        assert_eq!(leer(hf, 401, g, Some(sin), false), Some(Que::SinCuenta));
        assert_eq!(leer(hf, 401, g, Some(sin), true), Some(Que::Caducada));
        let lista = "Access to model x/y is restricted and you are not in the authorized list. Visit https://huggingface.co/x/y to ask for access.";
        assert_eq!(leer(hf, 403, g, Some(lista), true), Some(Que::Condiciones));
        let espera = "Your request to access model x/y is awaiting a review from the repo authors.";
        assert_eq!(leer(hf, 403, g, Some(espera), true), Some(Que::PorAprobar));
        let corta = "Please enable access to public gated repositories in your fine-grained token settings to view this repository.";
        assert_eq!(
            leer(hf, 403, None, Some(corta), true),
            Some(Que::SinPermiso)
        );
        assert_eq!(leer(hf, 403, g, Some(corta), true), Some(Que::SinPermiso));
        // Lo que no tiene que ver con la cuenta sigue siendo un enlace que no vale.
        assert_eq!(leer(hf, 401, Some("RepoNotFound"), None, false), None);
        assert_eq!(leer(hf, 404, None, None, true), None);
        assert_eq!(leer(cv, 401, None, None, false), Some(Que::SinCuenta));
        assert_eq!(leer(cv, 401, None, None, true), Some(Que::Caducada));
        assert_eq!(leer(cv, 403, None, None, true), Some(Que::SinPermiso));
        assert_eq!(leer(cv, 403, None, None, false), None);
        // Civitai se usa también en privado: si no la hay, es que falta.
        let suya = Falta::leer(cv, 401, None, None, false, true).unwrap();
        assert_eq!(suya.que, Que::SinCuenta);
        let callada = Falta::leer(hf, 401, g, None, false, true).unwrap();
        assert_eq!(callada.que, Que::Callada);
        assert!(callada.frase().contains("privada"));
    }

    #[test]
    fn lo_que_falta_se_guarda_y_lleva_a_su_pagina() {
        for sitio in Sitio::TODOS {
            for (_, que) in Que::TODOS {
                let falta = Falta { sitio, que };
                assert_eq!(Falta::de_clave(&falta.clave()), Some(falta));
                assert!(!falta.frase().is_empty());
            }
        }
        assert_eq!(Falta::de_clave("otro:sin-cuenta"), None);
        let pagina = |sitio, u: &str| {
            Falta {
                sitio,
                que: Que::Condiciones,
            }
            .pagina(u)
        };
        assert_eq!(
            pagina(
                Sitio::HuggingFace,
                "https://huggingface.co/meta-llama/Llama-3.2-1B/resolve/main/a.safetensors"
            )
            .as_deref(),
            Some("https://huggingface.co/meta-llama/Llama-3.2-1B")
        );
        assert_eq!(
            pagina(
                Sitio::Civitai,
                "https://civitai.com/api/download/models/2025370?type=Model"
            )
            .as_deref(),
            Some("https://civitai.com/model-versions/2025370")
        );
        assert_eq!(pagina(Sitio::HuggingFace, "https://example.org/a/b"), None);
    }
}
