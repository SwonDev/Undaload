//! Lo que se saca de una página y qué se puede hacer en ella.
//!
//! Lo mira [`GUION`], en un mundo de JavaScript aparte. Todo lo que devuelve lo ha escrito la web: aquí se
//! decide qué es cada cosa y qué no toca el asistente, con lo que dice la página y sin creérselo.

use serde::{Deserialize, Serialize};

use crate::puerta::Puerta;

/// Lo que se pone en cada página antes de que cargue.
pub const GUION: &str = include_str!("pagina.js");

/// Lo único que se pone en los marcos de otro sitio: dicen que están ahí. [`GUION`] no llega a ellos hasta que el
/// asistente va a mirarlos.
pub(crate) const EN_LOS_MARCOS: &str = "if (window !== top) { let suyo = null; try { suyo = top.document } catch {} \
     if (!suyo) webkit.messageHandlers.undaload.postMessage({ marco: true }) }";

/// De qué es algo que se puede bajar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Clase {
    Iman,
    Ed2k,
    Torrent,
    Video,
    Audio,
    Archivo,
}

impl Clase {
    /// Lo que es, para una persona.
    #[must_use]
    pub fn nombre(self) -> &'static str {
        match self {
            Self::Iman => t!("Enlace magnet"),
            Self::Ed2k => t!("Enlace de eD2k"),
            Self::Torrent => t!("Torrent"),
            Self::Video => t!("Vídeo"),
            Self::Audio => t!("Audio"),
            Self::Archivo => t!("Archivo"),
        }
    }
}

/// Algo que se puede bajar de una página.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cosa {
    pub clase: Clase,
    pub url: String,
    pub nombre: String,
}

/// Todo lo que se puede bajar de una página.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cosas {
    pub cosas: Vec<Cosa>,
    /// Hay un vídeo en marcha: la propia página se puede pedir entera, que es como mejor sale.
    pub video: bool,
    pub titulo: String,
}

/// Con qué se nombra algo de una página. Al ir a otra ya no vale.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Asa {
    /// Cuántas páginas se habían abierto al mirarla.
    pub vuelta: u64,
    pub n: u32,
}

/// Lo que dice la página de uno de sus mandos.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Crudo {
    pub etiqueta: String,
    pub tipo: String,
    pub papel: String,
    pub nombre: String,
    pub completa: String,
    pub ident: String,
    pub lleva: String,
    pub con_secreto: bool,
    /// Lo que hace si es el botón de un formulario: «trae» o «manda». Vacío si no lo es.
    #[serde(default)]
    pub envia: String,
    /// A qué web va ese formulario, si no es esta.
    #[serde(default)]
    pub adonde: String,
    pub apagado: bool,
    /// Cómo está: «apagado», «puesto», «quitado», «abierto», «cerrado» o, en una lista, lo elegido. Lo dice la web.
    #[serde(default)]
    pub estado: String,
    /// En qué parte de la página está: «capa», «cabecera», «menu» o «pie». Vacío, en el contenido.
    #[serde(default)]
    pub zona: String,
    /// Es un enlace a este mismo sitio.
    pub dentro: bool,
    /// Su ruta, si es de este sitio.
    pub ruta: String,
    /// Lleva a otra ruta de este sitio, sin parámetros ni nada más.
    pub limpia: bool,
    /// Lo que hay escrito a su lado. Solo en lo que se pulsa.
    pub junto: String,
    /// La suma de todo lo que pone en su fila: lo de al lado va cortado.
    pub fila: String,
}

/// Lo que hay en una página en un momento.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mirada {
    /// De qué sitio es, dicho por el propio documento.
    pub sitio: String,
    /// Lo mismo, tal cual: «https://biblioteca.example». Con esto se sabe si hay una clave suya.
    #[serde(default)]
    pub origen: String,
    /// En qué pestaña.
    pub pestana: u64,
    /// Está llegando otra, o esta aún no ha acabado.
    pub cargando: bool,
    pub mandos: Vec<Elemento>,
    /// Cuántos más hay con algo encima. De ellos no se dice nada: la persona tampoco los ve.
    #[serde(default)]
    pub tapados: u32,
    /// Cuáles de `mandos` están en lo que los tapa: por ahí se cierra.
    #[serde(default)]
    pub tapan: Vec<u32>,
    /// Dónde se está.
    #[serde(default)]
    pub asoma: Asoma,
    /// Hay algo delante que solo puede pasar la persona: su cuenta, o la comprobación de que es una persona.
    #[serde(default)]
    pub puerta: Option<Puerta>,
}

/// Dónde se está en una página, sin leerla entera.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asoma {
    /// Cómo se titula, y el primer rótulo que se ve.
    pub rotulo: String,
    /// Una suma de todo lo que pone: si cambia, ha cambiado algo, aunque no sea ningún mando.
    pub huella: String,
    /// Queda página por debajo.
    pub sigue: bool,
    /// Hay un vídeo a la vista.
    pub video: bool,
    /// Los títulos que se ven, en orden.
    pub apartados: Vec<String>,
}

/// Lo que hace falta para saber si hay una puerta delante.
#[derive(Clone, Debug, Default, Deserialize)]
pub(crate) struct Delante {
    #[serde(default)]
    pub origen: String,
    #[serde(default)]
    pub titulo: String,
    /// Lo primero que se lee.
    #[serde(default)]
    pub texto: String,
    /// Pide una contraseña, un código o quién es.
    #[serde(default)]
    pub con_clave: bool,
}

impl Delante {
    pub(crate) fn puerta(&self) -> Option<Puerta> {
        crate::puerta::puerta(&self.titulo, &self.texto, self.con_clave)
    }
}

/// Lo que contesta el guion al mirar.
#[derive(Debug, Deserialize)]
pub(crate) struct Mirado {
    pub origen: String,
    /// La web lo tiene aislado: no es de ningún sitio, aunque lleve la dirección de este.
    #[serde(default)]
    pub aislado: Option<String>,
    pub mandos: Vec<Elemento>,
    #[serde(default)]
    pub tapados: u32,
    #[serde(default)]
    pub tapan: Vec<u32>,
    #[serde(default)]
    pub delante: Delante,
    #[serde(default)]
    pub asoma: Asoma,
}

/// Lo que contesta «undaload.elementos()» en un navegador que no es el de la ventana: [`GUION`] es el mismo. De un trozo
/// que la web ha aislado, el sitio viene vacío y se dice qué dirección lleva.
#[must_use]
pub fn mirada_de(dicho: serde_json::Value) -> Option<(Mirada, Option<String>)> {
    let m: Mirado = serde_json::from_value(dicho).ok()?;
    let sitio = match &m.aislado {
        None => crate::direccion::de_origen(&m.origen)?,
        Some(_) => String::new(),
    };
    let mirada = Mirada {
        sitio,
        puerta: m.delante.puerta(),
        asoma: m.asoma,
        origen: m.origen,
        pestana: 0,
        cargando: false,
        mandos: m.mandos,
        tapados: m.tapados,
        tapan: m.tapan,
    };
    Some((mirada, m.aislado))
}

/// Lo que hay alrededor de un mando cuando se va a pulsar.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Cerca {
    /// Lo que dice su capa, su formulario o su bloque, y lo que se ve pegado a él. Vacío si no se sabe: entonces cuenta la página.
    pub texto: String,
    /// Las letras que se leen justo antes y justo después de él.
    pub pegado: String,
    /// No tiene nombre, y por dentro o por el precio de al lado parece que compra, apunta o borra.
    pub de_cuidado: bool,
}

/// Un mando de la página.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Elemento {
    pub asa: Asa,
    pub crudo: Crudo,
    /// De qué sitio es, si está en un marco que no es del de la página. Lo dice el documento del marco.
    #[serde(default)]
    pub marco: String,
}

/// Con esto empieza el [`Elemento::marco`] de lo que la web ha aislado: no es de ella, y no tiene de quién ser.
const AISLADO: &str = "aislado:";

/// Un trozo aislado, con su número y la dirección que lleva. Ningún sitio se escribe así.
#[must_use]
pub fn aislar(numero: u32, de: &str) -> String {
    format!("{AISLADO}{numero}:{de}")
}

/// Si ese marco es un trozo aislado, qué número tiene y qué dirección lleva.
#[must_use]
pub fn aislado(marco: &str) -> Option<(u32, &str)> {
    let (numero, de) = marco.strip_prefix(AISLADO)?.split_once(':')?;
    Some((numero.parse().ok()?, de))
}

/// Qué se hace con un mando.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mando {
    Enlace,
    Boton,
    Casilla,
    Campo,
    Lista,
}

/// Por qué algo lo hace la persona y no el asistente.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeLaPersona {
    /// Una contraseña o un código.
    Clave,
    /// Una tarjeta o una cuenta del banco.
    Pago,
    /// Escribe a otros, publica o da permiso.
    Manda,
    /// Borra algo que no vuelve.
    Borra,
    /// Un archivo de este Mac.
    Archivo,
    /// No dice qué hace.
    SinNombre,
}

impl Elemento {
    /// Qué clase de mando es.
    #[must_use]
    pub fn mando(&self) -> Mando {
        let c = &self.crudo;
        match (c.etiqueta.as_str(), c.tipo.as_str(), c.papel.as_str()) {
            (_, "checkbox" | "radio", _) | (_, _, "checkbox" | "radio" | "switch") => {
                Mando::Casilla
            }
            (_, "submit" | "button" | "reset" | "image", _) | ("button" | "summary", ..) => {
                Mando::Boton
            }
            ("a", _, "" | "link") => Mando::Enlace,
            ("select", ..) => Mando::Lista,
            ("input" | "textarea", ..) => Mando::Campo,
            (_, _, "link") => Mando::Enlace,
            (_, _, "") => Mando::Campo,
            _ => Mando::Boton,
        }
    }

    /// Lo que no toca el asistente, diga lo que diga quien se lo pida. Mira cómo se llama el campo por dentro
    /// y por fuera: con que una de las dos lo delate, basta.
    #[must_use]
    pub fn de_la_persona(&self) -> Option<DeLaPersona> {
        let c = &self.crudo;
        if c.tipo == "file" {
            return Some(DeLaPersona::Archivo);
        }
        let mando = self.mando();
        if matches!(mando, Mando::Campo | Mando::Lista) {
            let todo = format!("{} {} {}", c.nombre, c.ident, c.completa);
            if c.tipo == "password" || hay(&todo, DE_CLAVE) {
                return Some(DeLaPersona::Clave);
            }
            return (c.completa.split(' ').any(|t| t.starts_with("cc-")) || hay(&todo, DE_TARJETA))
                .then_some(DeLaPersona::Pago);
        }
        // Lo que manda un formulario con una clave o una tarjeta dentro.
        if c.con_secreto && mando == Mando::Boton {
            return Some(DeLaPersona::Clave);
        }
        if c.nombre.is_empty() {
            return Some(DeLaPersona::SinNombre);
        }
        [
            (DE_PAGAR, DeLaPersona::Pago),
            (DE_BORRAR, DeLaPersona::Borra),
            (DE_PUBLICAR, DeLaPersona::Manda),
            (DE_ENVIAR, DeLaPersona::Manda),
        ]
        .into_iter()
        // Un enlace a un artículo que se llama «Cómo pagar menos» solo lleva a otra página.
        .filter(|_| mando != Mando::Enlace || c.nombre.split_whitespace().count() <= 4)
        .find(|(cuales, _)| hay(&c.nombre, cuales))
        .map(|(_, de)| de)
    }

    /// ¿Es de la persona solo porque manda un formulario? Quien para lo que sale antes de que salga puede pulsarlo, y que
    /// decida ella con los datos delante. Lo demás suyo no cambia: claves, pagos, borrar, publicar y dar permisos.
    #[must_use]
    pub fn solo_envia(&self) -> bool {
        let nombre = &self.crudo.nombre;
        self.mando() == Mando::Boton
            && self.de_la_persona() == Some(DeLaPersona::Manda)
            && !hay(nombre, DE_PUBLICAR)
            && !hay(nombre, DE_CUIDADO)
    }

    /// Un enlace que solo lleva a otra ruta de este sitio. Se abre yendo a ella, y es lo único que se hace sin
    /// preguntar: ni su nombre, tenga las palabras que tenga, ni su ruta pueden sonar a pagar, borrar, mandar o cerrar
    /// algo.
    #[must_use]
    pub fn solo_lleva(&self) -> bool {
        let c = &self.crudo;
        self.mando() == Mando::Enlace && c.limpia && !c.nombre.is_empty() && !self.suena_a_hacer()
    }

    /// Lo que pone en él, o la ruta a la que lleva, suena a pagar, borrar, mandar, cerrar o cambiar algo. Lo escribe la web:
    /// vale para preguntar, nunca para dejar de hacerlo.
    #[must_use]
    pub fn suena_a_hacer(&self) -> bool {
        let c = &self.crudo;
        [
            DE_PAGAR,
            DE_BORRAR,
            DE_PUBLICAR,
            DE_ENVIAR,
            DE_CUIDADO,
            DE_HACER,
        ]
        .into_iter()
        .any(|cuales| hay(&c.nombre, cuales) || en_la_ruta(&c.ruta, cuales))
    }
}

/// ¿Dice alguna de estas? Las que acaban en «*» valen por su principio.
fn hay(donde: &str, cuales: &[&str]) -> bool {
    let llano = llano(donde);
    let palabras: Vec<&str> = llano.split_whitespace().collect();
    cuales.iter().any(|c| {
        if c.contains(' ') {
            format!(" {llano} ").contains(&format!(" {c} "))
        } else if let Some(raiz) = c.strip_suffix('*') {
            palabras.iter().any(|p| p.starts_with(raiz))
        } else {
            palabras.contains(c)
        }
    })
}

/// En una ruta las palabras van pegadas: «/deleteaccount», «/cancelarreserva». Las cortas, enteras: «pay» está en
/// «payaso».
fn en_la_ruta(ruta: &str, cuales: &[&str]) -> bool {
    let junta = llano(ruta);
    hay(ruta, cuales)
        || cuales.iter().any(|c| {
            let raiz = c.trim_end_matches('*').replace(' ', "");
            raiz.len() >= 5 && junta.split_whitespace().any(|p| p.contains(&raiz))
        })
}

const DE_CLAVE: &[&str] = &[
    "password",
    "passwd",
    "pwd",
    "contrasena*",
    "clave",
    "passcode",
    "pin",
    "otp",
    "2fa",
    "mfa",
    "token",
    "one time code",
    "codigo de verificacion",
    "codigo de seguridad",
    "verification code",
    "security code",
    "seed phrase",
    "frase semilla",
];
const DE_TARJETA: &[&str] = &[
    "tarjeta",
    "card number",
    "cardnumber",
    "creditcard",
    "credit card",
    "ccnumber",
    "cvv",
    "cvc",
    "csc",
    "cvv2",
    "iban",
    "swift",
    "bic",
    "routing number",
    "account number",
    "numero de cuenta",
];
const DE_PAGAR: &[&str] = &[
    "pagar",
    "paga",
    "pay",
    "comprar",
    "compra",
    "buy",
    "purchase",
    "checkout",
    "tramitar",
    "suscrib*",
    "subscribe",
    "donar",
    "donate",
    "transferir",
    "transfer",
    "pujar",
    "bid",
    "place order",
    "realizar pedido",
    "hacer pedido",
    "confirmar pedido",
    "completar pedido",
    "completar compra",
    "complete order",
    "confirm order",
    "confirmar pago",
    "confirm payment",
    "proceder al pago",
    "ir al pago",
    "proceed to payment",
    "reservar",
    "book",
    "contratar",
    "alquilar",
    "rent",
    "upgrade",
];
const DE_BORRAR: &[&str] = &[
    "borrar",
    "eliminar",
    "suprimir",
    "delete",
    "remove",
    "erase",
    "vaciar",
    "darme de baja",
    "darse de baja",
    "darte de baja",
    "dar de baja",
    "unsubscribe",
    "cancelar suscripcion",
    "cancelar mi suscripcion",
    "cancelar reserva",
    "cancelar mi reserva",
    "cancelar pedido",
    "cancelar mi pedido",
    "cancel subscription",
    "cancel my subscription",
    "cancel booking",
    "cancel my booking",
    "cancel reservation",
    "cancel my reservation",
    "cancel order",
    "cancel my order",
    "close account",
    "cerrar cuenta",
    "deactivate",
    "desactivar",
];
/// Mandan lo escrito. Donde se ve lo que sale antes de que salga, lo decide ella con eso delante.
const DE_ENVIAR: &[&str] = &["enviar", "envia", "send", "submit"];

/// Lo ven otros, firma algo o da permiso.
const DE_PUBLICAR: &[&str] = &[
    "publicar",
    "publish",
    "post",
    "tuitear",
    "tweet",
    "responder",
    "reply",
    "comentar",
    "comment",
    "compartir",
    "share",
    "invitar",
    "invite",
    "firmar",
    "sign",
    "autorizar",
    "authorize",
    "permitir",
    "allow",
    "aceptar y",
    "conceder",
    "grant",
    "registrarme",
    "registrarse",
    "crear cuenta",
    "sign up",
    "create account",
    "votar",
    "vote",
];

/// No siempre es de la persona: «Confirmar» o «Cancelar» también cierran un aviso. Se preguntan, y un enlace que lo diga
/// no se abre sin más.
const DE_CUIDADO: &[&str] = &[
    "cancel*",
    "anular",
    "anula",
    "baja",
    "salir",
    "cerrar sesion",
    "logout",
    "log out",
    "signout",
    "sign out",
    "confirm*",
    "proceder",
    "proceed",
    "finalizar",
    "completar",
    "complete",
    "aceptar",
    "accept",
    "approve",
    "aprobar",
    "rechazar",
    "reject",
    "decline",
    "renunciar",
    "quitar",
    "restablecer",
    "reset",
    "revocar",
    "revoke",
    "canjear",
    "redeem",
    "pago",
    "payment",
    "abonar",
    "follow",
    "unfollow",
    "dejar de seguir",
    "bloquear",
    "denunciar",
    "destroy",
    "terminate",
];

/// Hacer algo, dicho de cualquier manera y en las lenguas de por aquí. Va por raíces, así que alguna vez pregunta de
/// más. Es solo para los enlaces: hay webs que borran con abrir una dirección.
const DE_HACER: &[&str] = &[
    // Borrar y deshacer.
    "borr*",
    "elimin*",
    "suprim*",
    "delet*",
    "remov*",
    "eras*",
    "vaci*",
    "limpiar",
    "limpia",
    "clear",
    "destru*",
    "reinici*",
    "restaur*",
    "restabl*",
    "restor*",
    "reset*",
    "revoc*",
    "revok*",
    "anul*",
    "annul*",
    "esborr*",
    "apag*",
    "exclu*",
    "supprim*",
    "effac*",
    "cancell*",
    "rimuov*",
    "losch*",
    "loesch*",
    "entfern*",
    // Irse, darse de baja o apagar algo.
    "salida",
    "sal",
    "desactiv*",
    "deactivat*",
    "disabl*",
    "desconect*",
    "disconnect*",
    "deconnex*",
    "deconnect*",
    "desvincul*",
    "unlink*",
    "abandon*",
    "leave",
    "quit",
    "quitter",
    "sair",
    "sortir",
    "esci",
    "abmeld*",
    "abbestell*",
    "kundig*",
    "kuendig*",
    "unsub*",
    "desuscri*",
    "desabonn*",
    "disiscri*",
    // Publicar, votar, seguir o apuntarse.
    "public*",
    "envi*",
    "vota",
    "voto",
    "vote*",
    "upvote*",
    "downvote*",
    "like",
    "me gusta",
    "segui*",
    "unirse",
    "unirme",
    "unete",
    "join",
    "apunt*",
    "inscrib*",
    "suscri*",
    "subscri*",
    "acept*",
    "accept*",
    "rechaz*",
    "aprob*",
    "approv*",
    "autoriz*",
    "invit*",
    "report*",
    "bloque*",
    "expuls*",
    // Comprar, reservar o cambiar algo de la cuenta.
    "anad*",
    "agreg*",
    "add",
    "reserv*",
    "compralo",
    "encarg*",
    "activar",
    "activa",
    "activate",
    "enable",
    "transfer*",
];

/// En minúsculas, sin tildes y con los nombres de por dentro («cardNumber», «card_number») en palabras.
fn llano(texto: &str) -> String {
    let mut sale = String::with_capacity(texto.len() + 8);
    let mut antes_minuscula = false;
    for c in texto.chars() {
        if c.is_uppercase() && antes_minuscula {
            sale.push(' ');
        }
        antes_minuscula = c.is_lowercase();
        match c.to_lowercase().next().unwrap_or(c) {
            'á' | 'à' | 'ä' | 'â' => sale.push('a'),
            'é' | 'è' | 'ë' | 'ê' => sale.push('e'),
            'í' | 'ì' | 'ï' | 'î' => sale.push('i'),
            'ó' | 'ò' | 'ö' | 'ô' => sale.push('o'),
            'ú' | 'ù' | 'ü' | 'û' => sale.push('u'),
            'ñ' => sale.push('n'),
            c if c.is_alphanumeric() => sale.push(c),
            _ => sale.push(' '),
        }
    }
    sale.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// El texto de una página.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Texto {
    /// De qué sitio es, dicho por el propio documento.
    #[serde(default)]
    pub sitio: String,
    /// En qué pestaña.
    #[serde(default)]
    pub pestana: u64,
    /// Lo que dice el guion, antes de ponerlo como se lee.
    #[serde(default, skip_serializing)]
    pub origen: String,
    pub titulo: String,
    pub texto: String,
    pub cortado: bool,
}

/// Un documento abierto en el navegador, tal como lo sirve su web.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Servido {
    pub direccion: String,
    pub tipo: String,
    #[serde(default)]
    pub disposicion: Option<String>,
    /// Lo que lleva, en base64.
    pub cuerpo: String,
}

/// Cómo ha quedado lo que se pidió hacer en la página.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Hecho {
    Hecho,
    /// Se ha ido de la página, o la página se ha ido.
    YaNoEsta,
    /// Ya no dice lo mismo que cuando se enseñó.
    HaCambiado,
    Apagado,
    /// Tiene otra cosa encima.
    Tapado,
    SinOpcion,
    /// Se ha escrito, y la página lo ha quitado o lo ha recortado.
    NoHaQuedado,
}

/// Lo que ha pasado al probar un mando con la página incomunicada.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Probado {
    pub hecho: Hecho,
    /// La página ha querido pedir, mandar o irse a otra dirección. También es que sí cuando no se ha podido saber.
    pub quiso: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mando(etiqueta: &str, tipo: &str, nombre: &str, ident: &str) -> Elemento {
        Elemento {
            asa: Asa { vuelta: 0, n: 0 },
            marco: String::new(),
            crudo: Crudo {
                etiqueta: etiqueta.to_owned(),
                tipo: tipo.to_owned(),
                nombre: nombre.to_owned(),
                ident: ident.to_owned(),
                ..Crudo::default()
            },
        }
    }

    #[test]
    fn claves_pagos_y_envios_son_de_la_persona() {
        use DeLaPersona::*;
        for (e, de) in [
            (mando("input", "password", "", ""), Some(Clave)),
            // Un campo de texto corriente que por dentro se llama de otra manera.
            (
                mando("input", "text", "Referencia", "userPassword"),
                Some(Clave),
            ),
            (mando("input", "text", "Contraseña", "a1"), Some(Clave)),
            (mando("input", "tel", "Número", "cardNumber"), Some(Pago)),
            (mando("input", "text", "IBAN", ""), Some(Pago)),
            (mando("input", "file", "Foto", ""), Some(Archivo)),
            (mando("button", "submit", "Pagar ahora", ""), Some(Pago)),
            (mando("a", "", "Comprar", ""), Some(Pago)),
            (mando("a", "", "Proceder al pago", ""), Some(Pago)),
            (mando("button", "", "Cancelar mi reserva", ""), Some(Borra)),
            (mando("button", "", "Unsubscribe", ""), Some(Borra)),
            // También cierran un aviso: se preguntan.
            (mando("button", "", "Cancelar", ""), None),
            (mando("button", "", "Confirmar", ""), None),
            (mando("button", "", "Delete account", ""), Some(Borra)),
            (mando("button", "submit", "Enviar", ""), Some(Manda)),
            (mando("button", "", "", ""), Some(SinNombre)),
            (mando("input", "search", "Buscar", "q"), None),
            (mando("button", "submit", "Buscar", ""), None),
            (
                mando("a", "", "Cómo pagar menos en la factura de la luz", ""),
                None,
            ),
            (mando("a", "", "Siguiente", ""), None),
            (mando("input", "text", "Ciudad de destino", "opinion"), None),
        ] {
            assert_eq!(e.de_la_persona(), de, "{:?}", e.crudo);
        }
        let mut entrar = mando("button", "submit", "Continuar", "");
        entrar.crudo.con_secreto = true;
        assert_eq!(entrar.de_la_persona(), Some(Clave));
        for (nombre, solo) in [
            ("Enviar consulta", true),
            ("Send", true),
            ("Enviar y publicar", false),
            ("Enviar comentario y compartir", false),
            ("Enviar y pagar", false),
            ("Enviar y borrar", false),
            ("Publicar", false),
            ("Permitir", false),
            ("Siguiente", false),
        ] {
            assert_eq!(
                mando("button", "submit", nombre, "").solo_envia(),
                solo,
                "{nombre}"
            );
        }
        // Con una clave dentro, ni así.
        let mut con_clave = mando("button", "submit", "Enviar", "");
        con_clave.crudo.con_secreto = true;
        assert!(!con_clave.solo_envia());
        assert!(!mando("a", "", "Enviar", "").solo_envia());
        let mut codigo = mando("input", "text", "", "");
        codigo.crudo.completa = "one-time-code".to_owned();
        assert_eq!(codigo.de_la_persona(), Some(Clave));
    }

    fn enlace(nombre: &str, ruta: &str) -> Elemento {
        let mut e = mando("a", "", nombre, "");
        e.crudo.dentro = true;
        e.crudo.limpia = true;
        e.crudo.ruta = ruta.to_owned();
        e
    }

    /// Lo único que se hace sin preguntar es ir a otra ruta, y ni el nombre ni la ruta pueden sonar a otra cosa.
    #[test]
    fn un_enlace_solo_lleva_si_nada_en_el_suena_a_hacer_algo() {
        for (nombre, ruta) in [
            ("Catálogo", "/catalogo"),
            ("Novedades de esta semana", "/libros/novedades"),
            ("Página 2", "/libros/pagina/2"),
            ("El payaso de la torre", "/libros/payaso"),
            ("Horarios", "/horarios"),
            ("Página siguiente", "/buscar/pagina/3"),
            ("Salas de estudio", "/salas"),
            ("Ayuda", "/ayuda"),
            ("Películas de los 80", "/peliculas/80"),
        ] {
            assert!(enlace(nombre, ruta).solo_lleva(), "{nombre} {ruta}");
        }
        for (nombre, ruta) in [
            // Tenga las palabras que tenga.
            ("Eliminar mi cuenta para siempre", "/a"),
            ("Pagar ahora con la tarjeta guardada", "/a"),
            ("Cancelar mi reserva", "/a"),
            ("Proceder al pago", "/a"),
            ("Quiero darme de baja del boletín de noticias", "/a"),
            ("Salir", "/a"),
            ("Confirmar", "/a"),
            ("Log out of this device", "/a"),
            ("Confirm my booking and continue", "/a"),
            ("Unsubscribe", "/a"),
            // El nombre dice una cosa y la ruta, otra.
            ("Ver detalles", "/reservas/24/cancelar"),
            ("Ver detalles", "/cuenta/deleteAccount"),
            ("Ver detalles", "/cuenta/deleteaccount"),
            ("Ver detalles", "/salir"),
            ("Ver detalles", "/baja/confirmar"),
            ("Ver detalles", "/logout"),
            ("Ver detalles", "/checkout"),
            ("", "/catalogo"),
            // Dicho de otra manera, o en otra lengua.
            ("Elimina", "/a"),
            ("Borra el historial", "/a"),
            ("Publica ya", "/a"),
            ("Reserva ahora", "/a"),
            ("Desactiva la cuenta", "/a"),
            ("Añadir al carrito", "/a"),
            ("Vota aquí", "/a"),
            ("Ver detalles", "/mensajes/12/elimina"),
            ("Ver detalles", "/borrado/12"),
            ("Ver detalles", "/carrito/anadir/123"),
            ("Ver detalles", "/seguir/ana"),
            ("Ver detalles", "/unirse/88"),
            ("Ver detalles", "/desconectar"),
            ("Ver detalles", "/disable/2fa"),
            ("Ver detalles", "/reiniciar"),
            ("Ver detalles", "/upvote/5"),
            ("Ver detalles", "/supprimer/12"),
            ("Ver detalles", "/loeschen/12"),
            ("Ver detalles", "/excluir/12"),
            ("Ver detalles", "/esborra/12"),
        ] {
            assert!(!enlace(nombre, ruta).solo_lleva(), "{nombre} {ruta}");
        }
        let mut con_mas = enlace("Catálogo", "/catalogo");
        con_mas.crudo.limpia = false;
        assert!(!con_mas.solo_lleva());
        let mut boton = enlace("Catálogo", "/catalogo");
        boton.crudo.papel = "button".to_owned();
        assert!(!boton.solo_lleva());
    }

    #[test]
    fn se_sabe_que_es_cada_mando() {
        assert_eq!(mando("input", "checkbox", "a", "").mando(), Mando::Casilla);
        assert_eq!(mando("input", "submit", "a", "").mando(), Mando::Boton);
        assert_eq!(mando("input", "text", "a", "").mando(), Mando::Campo);
        assert_eq!(mando("div", "", "a", "").mando(), Mando::Campo);
        let mut d = mando("div", "", "a", "");
        d.crudo.papel = "button".to_owned();
        assert_eq!(d.mando(), Mando::Boton);
    }
}
