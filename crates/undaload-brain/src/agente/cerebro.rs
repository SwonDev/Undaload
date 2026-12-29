//! Con quién se habla: el modelo, con herramientas y según escribe.

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::a_su_manera;
use super::grupos::Grupos;
use super::orden::{Ademas, herramientas};
use super::web::HERRAMIENTAS_DE_PAGINA;
use crate::client::{ChatClient, ChatError};

/// Tokens que puede escribir de una vez, contando lo que razona. Es sitio de sobra: solo corta al que se ha perdido.
const MAX_TOKENS: u32 = 16_384;
/// Los que se le piden cuando solo tiene que leer.
const SOLO_LEER: u32 = 1;
/// Con menos no se sabe a qué ritmo escribe.
const SE_MIDE: u32 = 60;
/// Las veces que se le deja volver a intentarlo si se pierde pensando. Nunca con la misma petición: daría la misma vuelta.
const OTRAS_VECES: u8 = 2;

/// Algo que ha pedido el modelo, tal como lo ha escrito.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Llamada {
    /// Con esto casa su respuesta.
    pub id: String,
    /// Herramienta.
    pub nombre: String,
    /// Argumentos, en JSON y sin entender.
    pub argumentos: String,
}

/// Un trozo de la conversación con el modelo.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Dicho {
    /// Lo ha escrito la persona.
    Persona(String),
    /// Lo cuenta la app: la situación, un resumen, lo que ha pasado.
    App(String),
    /// Lo que ha razonado antes de decir lo siguiente. Se le devuelve con ello, para que no empiece de cero en cada vuelta: la plantilla de
    /// cada modelo decide qué conserva.
    Pensado(String),
    /// Lo ha dicho el asistente.
    Asistente {
        /// Texto.
        texto: String,
        /// Lo que ha pedido.
        llamadas: Vec<Llamada>,
    },
    /// Lo que ha contestado una herramienta.
    Vuelta {
        /// De qué llamada.
        id: String,
        /// Qué.
        texto: String,
    },
}

impl Dicho {
    /// Letras que ocupa, con lo que pide.
    #[must_use]
    pub fn largo(&self) -> usize {
        match self {
            Self::Persona(t) | Self::App(t) | Self::Pensado(t) | Self::Vuelta { texto: t, .. } => {
                t.len()
            }
            Self::Asistente { texto, llamadas } => {
                let pedidas = llamadas.iter().map(|l| l.nombre.len() + l.argumentos.len());
                texto.len() + pedidas.sum::<usize>()
            }
        }
    }

    fn en_json(&self) -> Value {
        match self {
            Self::Persona(texto) => json!({"role": "user", "content": texto}),
            // La plantilla del modelo solo admite un mensaje de sistema, y al principio.
            Self::App(texto) => json!({"role": "user", "content": format!("[De la app] {texto}")}),
            Self::Pensado(texto) => json!({"role": "assistant", "reasoning_content": texto}),
            Self::Asistente { texto, llamadas } if llamadas.is_empty() => {
                json!({"role": "assistant", "content": texto})
            }
            Self::Asistente { texto, llamadas } => {
                let pedidas: Vec<Value> = llamadas
                    .iter()
                    .map(|l| {
                        json!({"id": l.id, "type": "function",
                            "function": {"name": l.nombre, "arguments": l.argumentos}})
                    })
                    .collect();
                json!({"role": "assistant", "content": texto, "tool_calls": pedidas})
            }
            Self::Vuelta { id, texto } => {
                json!({"role": "tool", "tool_call_id": id, "content": texto})
            }
        }
    }
}

/// Lo que contesta el modelo.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Contesta {
    /// Texto.
    pub texto: String,
    /// Lo que ha razonado antes.
    pub pensado: String,
    /// Lo que pide que se haga.
    pub llamadas: Vec<Llamada>,
    /// Se quedó sin sitio a mitad.
    pub a_medias: bool,
    /// Cuántos tokens tenía la conversación, si el servidor lo cuenta.
    pub leidos: Option<u32>,
    /// A cuántos tokens por segundo la ha escrito, si es larga y el servidor los cuenta.
    pub por_segundo: Option<u32>,
}

/// Si puede pedir cosas o solo escribir.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Con {
    /// Las herramientas de la app y, si las hay, las de más.
    Herramientas(Ademas),
    /// Solo las de manejar una página.
    Pagina,
    /// Las pocas del camino único.
    Undine,
    /// Las del camino directo. Las órdenes van tal cual.
    Directo(Grupos),
    /// Buscar en internet y leer, y nada más: las de un ayudante.
    Lee,
    /// Nada: lo que escriba solo se lee.
    Nada,
}

/// Quien piensa.
pub trait Cerebro: Send + Sync {
    /// Contesta a la conversación. `escribe` recibe el texto según sale.
    fn contestar(
        &self,
        sistema: &str,
        conversacion: &[Dicho],
        con: Con,
        escribe: &(dyn Fn(&str) + Send + Sync),
    ) -> impl Future<Output = Result<Contesta, ChatError>> + Send;

    /// Lo mismo, diciendo cada cosa que pide en cuanto la ha escrito entera, sin esperar a las demás. Quien no lo sepa hacer las da
    /// todas al acabar.
    fn contestar_pidiendo(
        &self,
        sistema: &str,
        conversacion: &[Dicho],
        con: Con,
        pide: &(dyn Fn(&Llamada) + Send + Sync),
    ) -> impl Future<Output = Result<Contesta, ChatError>> + Send {
        async move {
            let contesta = self.contestar(sistema, conversacion, con, &|_| {}).await?;
            contesta.llamadas.iter().for_each(pide);
            Ok(contesta)
        }
    }

    /// Las dos cosas: el texto según sale, y cada cosa que pide en cuanto está entera.
    fn contestar_diciendo_y_pidiendo(
        &self,
        sistema: &str,
        conversacion: &[Dicho],
        con: Con,
        escribe: &(dyn Fn(&str) + Send + Sync),
        pide: &(dyn Fn(&Llamada) + Send + Sync),
    ) -> impl Future<Output = Result<Contesta, ChatError>> + Send {
        async move {
            let contesta = self.contestar(sistema, conversacion, con, escribe).await?;
            contesta.llamadas.iter().for_each(pide);
            Ok(contesta)
        }
    }

    /// Que lea ya la conversación y no conteste: lo que se le diga después no tendrá que esperar a que la lea. Quien no lo sepa hacer no
    /// hace nada.
    fn leer(
        &self,
        _sistema: &str,
        _conversacion: &[Dicho],
        _con: Con,
    ) -> impl Future<Output = Result<Contesta, ChatError>> + Send {
        async { Ok(Contesta::default()) }
    }
}

/// El modelo de este Mac.
#[derive(Clone)]
pub struct Modelo {
    /// Por dónde se le habla.
    pub cliente: ChatClient,
    /// Cómo se llama.
    pub nombre: String,
    /// Cuánto razona, si lo ha elegido la persona. Si no, lo de su ficha.
    pub razona: Option<String>,
}

impl Cerebro for Modelo {
    async fn contestar(
        &self,
        sistema: &str,
        conversacion: &[Dicho],
        con: Con,
        escribe: &(dyn Fn(&str) + Send + Sync),
    ) -> Result<Contesta, ChatError> {
        self.oir(sistema, conversacion, con, MAX_TOKENS, escribe, &|_| {})
            .await
    }

    async fn contestar_pidiendo(
        &self,
        sistema: &str,
        conversacion: &[Dicho],
        con: Con,
        pide: &(dyn Fn(&Llamada) + Send + Sync),
    ) -> Result<Contesta, ChatError> {
        self.oir(sistema, conversacion, con, MAX_TOKENS, &|_| {}, pide)
            .await
    }

    async fn contestar_diciendo_y_pidiendo(
        &self,
        sistema: &str,
        conversacion: &[Dicho],
        con: Con,
        escribe: &(dyn Fn(&str) + Send + Sync),
        pide: &(dyn Fn(&Llamada) + Send + Sync),
    ) -> Result<Contesta, ChatError> {
        self.oir(sistema, conversacion, con, MAX_TOKENS, escribe, pide)
            .await
    }

    async fn leer(
        &self,
        sistema: &str,
        conversacion: &[Dicho],
        con: Con,
    ) -> Result<Contesta, ChatError> {
        self.oir(sistema, conversacion, con, SOLO_LEER, &|_| {}, &|_| {})
            .await
    }
}

impl Modelo {
    async fn oir(
        &self,
        sistema: &str,
        conversacion: &[Dicho],
        con: Con,
        tope: u32,
        escribe: &(dyn Fn(&str) + Send + Sync),
        pide: &(dyn Fn(&Llamada) + Send + Sync),
    ) -> Result<Contesta, ChatError> {
        let pedido = conversacion.iter().rev().find_map(|d| match d {
            Dicho::Persona(texto) => Some(super::lector::lo_que_pregunta(texto)),
            _ => None,
        });
        let sistema = if matches!(con, Con::Directo(_)) {
            sistema.into()
        } else {
            crate::lengua::ordenes(sistema, pedido.unwrap_or_default())
        };
        let mut mensajes = vec![json!({"role": "system", "content": sistema})];
        mensajes.extend(en_mensajes(conversacion));
        let mut cuerpo = json!({
            "model": self.nombre,
            "messages": mensajes,
            "stream": true,
            "max_tokens": tope,
        });
        a_su_manera::poner(&mut cuerpo, &self.nombre, self.razona.as_deref());
        if matches!(con, Con::Directo(_)) {
            cuerpo["stream_options"] = json!({"include_usage": true});
        }
        match con {
            Con::Herramientas(ademas) => cuerpo["tools"] = herramientas(ademas),
            Con::Pagina => cuerpo["tools"] = HERRAMIENTAS_DE_PAGINA.clone(),
            Con::Undine => cuerpo["tools"] = super::undine::herramientas(),
            Con::Directo(grupos) => cuerpo["tools"] = super::directo::herramientas(grupos),
            Con::Lee => cuerpo["tools"] = super::directo::para_leer(),
            Con::Nada => {}
        }
        let mut util = String::new();
        for vez in 0..=OTRAS_VECES {
            let otra;
            let pide_esto = if vez == 0 {
                &cuerpo
            } else {
                otra = de_otra_manera(&cuerpo, vez, &util);
                &otra
            };
            let mut juntando = Juntando::default();
            self.cliente
                .segun_llega(pide_esto, |suceso| {
                    if let Some(nuevo) = juntando.sumar(suceso) {
                        escribe(&nuevo);
                    }
                    juntando.enteras().iter().for_each(pide);
                    juntando.perdido.is_none()
                })
                .await?;
            if tope == SOLO_LEER || !juntando.solo_ha_pensado() {
                return Ok(juntando.acabar());
            }
            if util.is_empty() {
                util = juntando.lo_util().to_owned();
            }
        }
        Err(ChatError::Decode(
            "se ha quedado dando vueltas a lo mismo, sin contestar".to_owned(),
        ))
    }
}

/// Lo mismo, después de haberse perdido: con lo que había sacado en claro, y sin que pueda salir igual. A la segunda, que actúe ya.
fn de_otra_manera(cuerpo: &Value, vez: u8, util: &str) -> Value {
    /// Letras de lo que pensó: lo último es donde iba.
    const CABEN: usize = 3_000;
    let mut otro = cuerpo.clone();
    let sobran = util.chars().count().saturating_sub(CABEN);
    let util: String = util.chars().skip(sobran).collect();
    let dice = if vez == 1 {
        format!(
            "You were thinking about this and began to go round in circles, so the app has stopped you. This is what you had worked out until then:\n<<<\n{util}\n>>>\nDo not go over it again: what is still not clear, leave it out or say that you do not know it. Go on from there and take the next step now, with a tool or with your answer."
        )
    } else {
        format!(
            "You have gone round in circles twice with this. What you had worked out:\n<<<\n{util}\n>>>\nDecide now with what you know: call the one tool that takes the next step or, if something is missing, ask them for it in one sentence."
        )
    };
    if let Some(mensajes) = otro["messages"].as_array_mut() {
        mensajes.push(Dicho::App(dice).en_json());
    }
    let temperatura = cuerpo["temperature"].as_f64().unwrap_or(0.7);
    otro["temperature"] = json!((temperatura + 0.2 * f64::from(vez)).min(1.2));
    let semilla = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(u32::from(vez), |d| d.subsec_nanos());
    otro["seed"] = json!(semilla);
    // Ya ha pensado de sobra: sin tope, seguía dándole vueltas. Lo entiende Splash; a quien no, le da igual.
    otro["thinking_token_budget"] = json!(if vez < OTRAS_VECES { 512 } else { 256 });
    otro
}

/// ¿Está dando vueltas a lo mismo? Da hasta dónde sirve lo que ha escrito. El mismo trozo tres veces seguidas, una frase cinco veces en poco
/// rato, o muchísimo más de lo que hace falta para nada.
fn donde_se_pierde(texto: &str) -> Option<usize> {
    const TROZO: usize = 1_200;
    const POCO: usize = 150;
    const SEGUIDAS: usize = 3;
    const FRASE: usize = 24;
    const VECES: usize = 5;
    const HACE_POCO: usize = 8_000;
    const DEMASIADO: usize = 32_000;
    let entero = |n: usize| (0..=n).rev().find(|n| texto.is_char_boundary(*n));
    let b = texto.as_bytes();
    for trozo in 1..=TROZO.min(b.len() / SEGUIDAS) {
        let largo = POCO.max(trozo * SEGUIDAS);
        let Some(mut desde) = b.len().checked_sub(largo) else {
            break;
        };
        if b[desde..b.len() - trozo] != b[desde + trozo..] {
            continue;
        }
        while desde > 0 && b[desde - 1] == b[desde - 1 + trozo] {
            desde -= 1;
        }
        return entero(desde + trozo);
    }
    let desde = entero(b.len().saturating_sub(HACE_POCO))?;
    let frases = texto[desde..].split_inclusive(['.', '\n', '?', '!', '。', '？', '！']);
    let frases: Vec<&str> = frases.collect();
    // La última puede estar a medias.
    if let Some((_, enteras)) = frases.split_last()
        && let Some(ultima) = enteras.iter().rfind(|f| f.trim().len() >= FRASE)
    {
        let mut va = desde;
        let mut salen = Vec::new();
        for f in enteras {
            va += f.len();
            if f.trim() == ultima.trim() {
                salen.push(va);
            }
        }
        if salen.len() >= VECES {
            return salen.first().copied();
        }
    }
    (b.len() > DEMASIADO).then_some(b.len())
}

/// La conversación, como la pide el servidor: lo razonado va dentro de lo que dijo después.
fn en_mensajes(conversacion: &[Dicho]) -> Vec<Value> {
    let mut mensajes = Vec::with_capacity(conversacion.len());
    let mut pensado = None;
    for d in conversacion {
        if let Dicho::Pensado(t) = d {
            pensado = Some(t);
            continue;
        }
        let mut suyo = d.en_json();
        // Si al resumir se ha quedado sin lo que venía detrás, no es de nadie.
        if let (Some(t), Dicho::Asistente { .. }) = (pensado.take(), d) {
            suyo["reasoning_content"] = json!(t);
        }
        mensajes.push(suyo);
    }
    mensajes
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Perdido {
    Pensando(usize),
    Hablando(usize),
}

/// Lo que va llegando a trozos.
#[derive(Default)]
struct Juntando {
    contesta: Contesta,
    llamadas: BTreeMap<u64, Llamada>,
    /// Las que ya se han dado por enteras.
    dadas: BTreeSet<u64>,
    /// Hasta qué letra se ha mirado si da vueltas a lo mismo, al pensar y al hablar.
    mirado: (usize, usize),
    /// Las da: hasta dónde sirve lo que iba pensando, o lo que iba diciendo.
    perdido: Option<Perdido>,
    /// Desde que empezó a escribir hasta lo último que ha escrito.
    escribe: Option<(Instant, Instant)>,
}

impl Juntando {
    fn sumar(&mut self, suceso: &Value) -> Option<String> {
        if let Some(n) = suceso["usage"]["prompt_tokens"].as_u64() {
            self.contesta.leidos = u32::try_from(n).ok();
        }
        if let Some(n) = suceso["usage"]["completion_tokens"].as_u64() {
            self.contesta.por_segundo = self.ritmo(u32::try_from(n).unwrap_or(u32::MAX));
        }
        let eleccion = &suceso["choices"][0];
        if eleccion["finish_reason"] == "length" {
            self.contesta.a_medias = true;
        }
        let d = &eleccion["delta"];
        // Mientras lee, alguno va mandando trozos vacíos.
        let algo = ["content", "reasoning_content", "reasoning"];
        if d["tool_calls"].is_array()
            || algo
                .iter()
                .any(|k| d[*k].as_str().is_some_and(|t| !t.is_empty()))
        {
            let ahora = Instant::now();
            self.escribe.get_or_insert((ahora, ahora)).1 = ahora;
        }
        for l in d["tool_calls"].as_array().into_iter().flatten() {
            let una = self
                .llamadas
                .entry(l["index"].as_u64().unwrap_or(0))
                .or_insert_with(|| Llamada {
                    id: String::new(),
                    nombre: String::new(),
                    argumentos: String::new(),
                });
            let texto = |v: &Value| v.as_str().unwrap_or_default().to_owned();
            una.id += &texto(&l["id"]);
            una.nombre += &texto(&l["function"]["name"]);
            una.argumentos += &texto(&l["function"]["arguments"]);
        }
        // Cada servidor lo llama de una manera, y alguno lo manda con las dos.
        let piensa = [&d["reasoning_content"], &d["reasoning"]];
        let piensa = piensa
            .into_iter()
            .find_map(|v| v.as_str().filter(|t| !t.is_empty()));
        /// Cada cuánto se mira.
        const CADA: usize = 200;
        self.contesta.pensado += piensa.unwrap_or_default();
        if self.contesta.pensado.len() >= self.mirado.0 + CADA {
            self.mirado.0 = self.contesta.pensado.len();
            self.perdido = donde_se_pierde(&self.contesta.pensado).map(Perdido::Pensando);
        }
        let nuevo = d["content"].as_str().filter(|t| !t.is_empty())?;
        self.contesta.texto += nuevo;
        if self.contesta.texto.len() >= self.mirado.1 + CADA {
            self.mirado.1 = self.contesta.texto.len();
            self.perdido = donde_se_pierde(&self.contesta.texto).map(Perdido::Hablando);
        }
        Some(nuevo.to_owned())
    }

    /// A cuántos por segundo ha escrito esos.
    fn ritmo(&self, escritos: u32) -> Option<u32> {
        let (desde, hasta) = self.escribe.filter(|_| escritos >= SE_MIDE)?;
        let tarda = (hasta - desde).as_secs_f64();
        // De un golpe no es escribir: el servidor la tenía guardada.
        (tarda > 0.1).then(|| (f64::from(escritos) / tarda) as u32)
    }

    /// Las que acaban de quedar enteras: ya se entienden, aunque el modelo siga con otra.
    fn enteras(&mut self) -> Vec<Llamada> {
        let entera = |l: &Llamada| {
            !l.nombre.is_empty()
                && serde_json::from_str::<Value>(&l.argumentos).is_ok_and(|v| v.is_object())
        };
        let nuevas: Vec<(u64, Llamada)> = self
            .llamadas
            .iter()
            .filter(|(n, l)| !self.dadas.contains(n) && entera(l))
            .map(|(n, l)| (*n, l.clone()))
            .collect();
        self.dadas.extend(nuevas.iter().map(|(n, _)| *n));
        nuevas.into_iter().map(|(_, l)| l).collect()
    }

    /// Se ha perdido, o se ha quedado sin sitio, antes de decir una palabra o de pedir nada entero. Callarse habiendo acabado sí es una
    /// respuesta.
    fn solo_ha_pensado(&self) -> bool {
        let nada = self.contesta.texto.trim().is_empty() && self.dadas.is_empty();
        (self.contesta.a_medias || self.perdido.is_some()) && nada
    }

    /// Lo que iba pensando, hasta que empezó a dar vueltas.
    fn lo_util(&self) -> &str {
        let hasta = match self.perdido {
            Some(Perdido::Pensando(n)) => n,
            _ => self.contesta.pensado.len(),
        };
        self.contesta.pensado.get(..hasta).unwrap_or_default()
    }

    fn acabar(self) -> Contesta {
        let mut contesta = self.contesta;
        match self.perdido {
            Some(Perdido::Pensando(n)) => contesta.pensado.truncate(n),
            Some(Perdido::Hablando(n)) => contesta.texto.truncate(n),
            None => {}
        }
        // Los identificadores los pone la app: dos iguales, o vacíos, dejarían una respuesta sin dueño.
        let dadas = self.dadas;
        // Si se le ha cortado, la que estaba escribiendo está a medias.
        let cortada = self.perdido.is_some();
        let suyas = self.llamadas.into_iter();
        let suyas = suyas.filter(|(n, _)| !cortada || dadas.contains(n));
        contesta.llamadas = suyas.map(|(_, l)| l).collect();
        contesta
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_sabe_a_que_ritmo_escribe_si_ha_escrito_bastante() {
        let mut j = Juntando::default();
        let hace = Instant::now();
        j.escribe = Some((hace, hace + std::time::Duration::from_secs(4)));
        assert_eq!(j.ritmo(100), Some(25));
        assert_eq!(j.ritmo(12), None, "con tan poco no se sabe");
        j.escribe = Some((hace, hace));
        assert_eq!(j.ritmo(900), None, "llegó de un golpe");
        j.sumar(&json!({"choices": [], "usage": {"prompt_tokens": 7, "completion_tokens": 900}}));
        assert_eq!((j.contesta.leidos, j.contesta.por_segundo), (Some(7), None));
    }

    #[test]
    fn una_llamada_que_llega_a_trozos_se_junta_y_el_texto_se_va_diciendo() {
        let mut j = Juntando::default();
        let trozo = |d: Value| json!({"choices": [{"index": 0, "delta": d}]});
        assert_eq!(
            j.sumar(&trozo(json!({"content": "Miro"}))).as_deref(),
            Some("Miro")
        );
        for (n, a) in [("bus", ""), ("car", "{\"texto\":"), ("", "\"faro\"}")] {
            let t = json!({"tool_calls": [{"index": 0, "function": {"name": n, "arguments": a}}]});
            assert_eq!(j.sumar(&trozo(t)), None);
        }
        let otra = json!({"tool_calls": [{"index": 1, "function": {"name": "espacio"}}]});
        j.sumar(&trozo(otra));
        let c = j.acabar();
        assert_eq!(c.texto, "Miro");
        assert_eq!(c.llamadas.len(), 2);
        assert_eq!(c.llamadas[0].nombre, "buscar");
        assert_eq!(c.llamadas[0].argumentos, r#"{"texto":"faro"}"#);
        assert!(!c.a_medias);
    }

    /// Contesta a cada petición con lo siguiente de la lista, y da lo que se le había pedido en cada una.
    async fn preguntar(contesta: Vec<Value>) -> (Result<Contesta, ChatError>, Vec<Value>) {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let escucha = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("puerto");
        let url = format!("http://{}/v1", escucha.local_addr().expect("dirección"));
        let sirve = tokio::spawn(async move {
            let mut sitios = Vec::new();
            for suceso in contesta {
                let Ok(Ok((mut hilo, _))) =
                    tokio::time::timeout(std::time::Duration::from_secs(3), escucha.accept()).await
                else {
                    break;
                };
                let mut leido = Vec::new();
                let pide: Value = loop {
                    let mut trozo = [0; 4096];
                    let n = hilo.read(&mut trozo).await.expect("se lee");
                    leido.extend_from_slice(&trozo[..n]);
                    let texto = String::from_utf8_lossy(&leido).into_owned();
                    let cuerpo = texto.split_once("\r\n\r\n").map(|(_, c)| c.to_owned());
                    if let Some(v) = cuerpo.and_then(|c| serde_json::from_str(&c).ok()) {
                        break v;
                    }
                    assert!(n > 0, "se ha cortado");
                };
                sitios.push(pide);
                let dice = format!("data: {suceso}\n\ndata: [DONE]\n\n");
                let dice = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{dice}",
                    dice.len()
                );
                hilo.write_all(dice.as_bytes()).await.expect("se escribe");
            }
            sitios
        });
        let modelo = Modelo {
            cliente: ChatClient::new().with_base(&url),
            nombre: "m".to_owned(),
            razona: None,
        };
        let dichos = [Dicho::Persona("hola".to_owned())];
        let sale = modelo.contestar("s", &dichos, Con::Nada, &|_| {}).await;
        (sale, sirve.await.expect("acaba"))
    }

    fn piensa(que: &str, fin: Option<&str>) -> Value {
        json!({"choices": [{"delta": {"reasoning_content": que}, "finish_reason": fin}]})
    }

    fn dice(que: &str) -> Value {
        json!({"choices": [{"delta": {"content": que}, "finish_reason": "stop"}]})
    }

    #[tokio::test]
    async fn gastarlo_todo_en_pensar_no_es_contestar() {
        let sin_sitio = || piensa("Dejo la BUENA.", Some("length"));
        let (sale, pedidas) = preguntar(vec![sin_sitio(), dice("Hola.")]).await;
        assert_eq!(sale.expect("contesta").texto, "Hola.");
        assert_eq!(pedidas.len(), 2);
        let ultimo = |p: &Value| {
            let m = p["messages"].as_array().and_then(|m| m.last()).cloned();
            m.unwrap_or_default()["content"]
                .as_str()
                .unwrap_or_default()
                .to_owned()
        };
        assert_eq!(ultimo(&pedidas[0]), "hola");
        assert!(
            ultimo(&pedidas[1]).contains("Dejo la BUENA."),
            "sigue desde ahí"
        );
        assert!(pedidas[1]["seed"].is_u64() && pedidas[0].get("seed").is_none());
        // Si ni así dice nada, es un fallo, y se cuenta como tal: no lo intenta para siempre.
        let (sale, pedidas) = preguntar(vec![sin_sitio(), sin_sitio(), sin_sitio()]).await;
        assert!(sale.is_err());
        assert_eq!(pedidas.len(), 3);
        assert!(pedidas[2]["temperature"].as_f64() > pedidas[1]["temperature"].as_f64());
        // Callarse sí vale, también después de pensarlo: a veces no hay nada que decir.
        let (sale, pedidas) = preguntar(vec![piensa("nada", Some("stop")), dice("De más.")]).await;
        assert!(sale.is_ok_and(|c| c.texto.is_empty()) && pedidas.len() == 1);
    }

    /// Con «quita las repetidas, pero deja BUENA» escribió 16.384 veces lo mismo, y la app le volvió a pedir lo mismo.
    #[tokio::test]
    async fn si_da_vueltas_se_corta_y_sigue_desde_lo_que_servia() {
        let vuelta = "Espera, b5 es la BUENA, así que se queda b5 y se van b2 y b3. ";
        let perdido = format!("Hay dos grupos. {}", vuelta.repeat(40));
        // Sin decir que ha acabado: es la app quien corta.
        let (sale, pedidas) = preguntar(vec![piensa(&perdido, None), dice("Hecho.")]).await;
        assert_eq!(sale.expect("contesta").texto, "Hecho.");
        let otra = pedidas[1]["messages"].to_string();
        assert_eq!(
            otra.matches("se queda b5").count(),
            1,
            "sin las vueltas: {otra}"
        );
        assert!(otra.contains("Hay dos grupos."));
        let tope = |n: usize| pedidas[n]["thinking_token_budget"].as_u64();
        assert_eq!((tope(0), tope(1)), (None, Some(512)));
    }

    #[test]
    fn dar_vueltas_no_es_pensar_mucho() {
        let vuelta = "Vuelvo a mirar los grupos y a ver cuál se queda. ";
        assert!(donde_se_pierde(&vuelta.repeat(2)).is_none());
        assert!(donde_se_pierde(&vuelta.repeat(4)).is_some());
        assert!(donde_se_pierde(&"b2, ".repeat(60)).is_some());
        // Una frase que vuelve una y otra vez, con algo distinto en medio.
        let a_ratos: String = (0..6)
            .map(|n| {
                format!(
                    "Pero la persona quiere la BUENA. Miro la {n}, que mide {}. ",
                    n * 7
                )
            })
            .collect();
        let sirve = donde_se_pierde(&a_ratos).expect("da vueltas");
        assert_eq!(a_ratos[..sirve].matches("quiere la BUENA").count(), 1);
        // Pensar largo y tendido, sin repetirse, no lo es.
        let largo: String = (0..300)
            .map(|n| {
                format!(
                    "El paso {n} es distinto del anterior, porque {} no es {}. ",
                    n * 3,
                    n + 1
                )
            })
            .collect();
        assert!(donde_se_pierde(&largo).is_none(), "{}", largo.len());
        for texto in ["", "a", "ñ", "¿Qué?", "是的。是的。"] {
            assert!(donde_se_pierde(texto).is_none(), "{texto}");
        }
    }

    #[test]
    fn cada_una_se_da_en_cuanto_esta_entera_y_una_vez() {
        let mut j = Juntando::default();
        let trozo = |n: u64, nombre: &str, a: &str| {
            let t =
                json!({"tool_calls": [{"index": n, "function": {"name": nombre, "arguments": a}}]});
            json!({"choices": [{"index": 0, "delta": t}]})
        };
        j.sumar(&trozo(0, "buscar", "{\"titulo\":"));
        assert!(j.enteras().is_empty());
        j.sumar(&trozo(0, "", "\"It\"}"));
        assert_eq!(j.enteras().len(), 1);
        assert!(j.enteras().is_empty(), "una vez");
        j.sumar(&trozo(1, "buscar", "{\"titulo\":\"Ted\"}"));
        assert_eq!(j.enteras()[0].argumentos, "{\"titulo\":\"Ted\"}");
    }

    #[test]
    fn lo_razonado_vuelve_con_lo_que_dijo_despues() {
        let mut j = Juntando::default();
        for d in [
            json!({"reasoning_content": "Busco "}),
            json!({"reasoning_content": "It."}),
            json!({"content": "Voy."}),
        ] {
            j.sumar(&json!({"choices": [{"index": 0, "delta": d}]}));
        }
        let c = j.acabar();
        assert_eq!(
            (c.pensado.as_str(), c.texto.as_str()),
            ("Busco It.", "Voy.")
        );
        let dichos = [
            Dicho::Persona("It".into()),
            Dicho::Pensado(c.pensado),
            Dicho::Asistente {
                texto: c.texto,
                llamadas: Vec::new(),
            },
            Dicho::Pensado("sin dueño".into()),
            Dicho::Persona("otra".into()),
        ];
        let m = en_mensajes(&dichos);
        assert_eq!(m.len(), 3);
        assert_eq!(m[1]["reasoning_content"], "Busco It.");
        assert_eq!(m[1]["content"], "Voy.");
        assert!(m[2].get("reasoning_content").is_none());
    }

    #[test]
    fn lo_que_dice_la_app_no_pasa_por_la_persona() {
        let app = Dicho::App("Hay 3 descargas.".into()).en_json();
        assert!(
            app["content"]
                .as_str()
                .is_some_and(|t| t.starts_with("[De la app]"))
        );
        let vuelta = Dicho::Vuelta {
            id: "1".into(),
            texto: "x".into(),
        }
        .en_json();
        assert_eq!(vuelta["role"], "tool");
    }
}
