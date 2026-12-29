//! Servidores de herramientas (MCP) que añade la persona. Cualquiera puede escribir uno, así que se trata como
//! algo de fuera: lo que dice de sus herramientas y lo que contestan deja la conversación marcada, y cada uso
//! se pregunta enseñando qué se le manda, diga el servidor lo que diga de sí mismo.
//!
//! Los de una dirección salen por donde salga la app: con una VPN elegida, solo por ella; con la búsqueda
//! privada no se usan, porque irían fuera de Tor. Los que son un programa corren en la caja de arena: leen su
//! carpeta, escriben en otra aparte y no salen a Internet.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use rmcp::model::CallToolRequestParams;
use rmcp::service::RunningService;
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::transport::async_rw::AsyncRwTransport;
use rmcp::transport::common::client_side_sse::NeverRetry;
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use rmcp::{RoleClient, ServiceExt as _};
use rune::credentials::Credentials;
use rune::{TextEdit, Tx};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use undaload_brain::acciones::para_ensenar;
use undaload_engines::fallos::{Diciendo as _, HaFallado as _};
use undaload_engines::salida::{Cambio, Salida, es_de_este_mac};
use undaload_sistema::caja::{Caja, Permisos};

use crate::errores::Sujeto;
use crate::runtime::{Evento, LLAVERO, preferir};
use crate::state::{Dialogo, State, Tono};

/// Lo que se espera a que un servidor arranque o conteste.
const ARRANCAR: Duration = Duration::from_secs(20);
const CONTESTAR: Duration = Duration::from_secs(60);
/// Letras que se le enseñan al modelo de una respuesta o de la lista de herramientas.
const MAX_TEXTO: usize = 10_000;
/// Lo más que se le admite en un mensaje. De ahí se usan [`MAX_TEXTO`] letras.
const MAX_MENSAJE: usize = 1 << 20;
/// Páginas de herramientas que se le leen: uno estropeado puede decir siempre que hay otra.
const MAX_PAGINAS: usize = 4;
/// Lo que se puede deshacer quitar uno, igual que una fuente. Después se borran su clave y lo que haya escrito.
const SE_DESHACE: Duration = Duration::from_secs(5 * 60);
/// De aquí no se sigue contando lo que ha escrito.
const CONTADOS: usize = 10_000;
/// Servidores que se pueden tener.
const MAXIMO: usize = 12;

/// Dónde está un servidor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Donde {
    /// En esta dirección.
    Direccion(String),
    /// Es este programa, con estos argumentos.
    Programa(PathBuf, Vec<String>),
}

/// Uno que ha añadido la persona. Su clave, si la tiene, va en el Llavero.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Servidor {
    /// Con esto se le reconoce, aunque cambie de nombre.
    pub id: String,
    /// Cómo lo llama la persona.
    pub nombre: String,
    /// Dónde está.
    pub donde: Donde,
    /// Se puede usar.
    pub encendido: bool,
}

impl Servidor {
    /// Adónde va lo que se le manda, para enseñarlo.
    pub fn destino(&self) -> String {
        match &self.donde {
            Donde::Direccion(direccion) => direccion.clone(),
            Donde::Programa(programa, argumentos) => {
                let partes = std::iter::once(programa.display().to_string());
                let todo: Vec<String> = partes.chain(argumentos.iter().cloned()).collect();
                tf!("{} (en este Mac)", todo.join(" "))
            }
        }
    }

    fn cuenta(&self) -> String {
        cuenta(&self.id)
    }
}

/// Dónde va su clave en el Llavero.
fn cuenta(id: &str) -> String {
    format!("mcp-{id}")
}

/// Lo que se escribe para añadir uno.
#[derive(Clone, Debug, PartialEq)]
pub struct Formulario {
    /// Cómo se llamará.
    pub nombre: TextEdit,
    /// Dirección, o el programa con sus argumentos.
    pub donde: TextEdit,
    /// Su clave, si pide una.
    pub clave: TextEdit,
    /// Se está probando.
    pub probando: bool,
    /// Por qué no.
    pub fallo: Option<String>,
}

impl Default for Formulario {
    fn default() -> Self {
        Self {
            nombre: TextEdit::new(""),
            donde: TextEdit::new(""),
            clave: TextEdit::new("").secure(),
            probando: false,
            fallo: None,
        }
    }
}

/// Entiende lo escrito: una dirección cifrada (o de este Mac), o la ruta de un programa.
///
/// # Errors
/// Qué está mal, para la persona.
fn entender(escrito: &str) -> Result<Donde, String> {
    let escrito = escrito.trim();
    if escrito.contains("://") {
        let url = reqwest::Url::parse(escrito).ok();
        let cuenta = |u: &reqwest::Url| !u.username().is_empty() || u.password().is_some();
        if url.as_ref().is_some_and(cuenta) {
            return Err(t!(
                "Pon la dirección sin usuario ni contraseña: la clave va en su casilla."
            )
            .into());
        }
        if es_de_este_mac(escrito) || url.is_some_and(|u| u.scheme() == "https") {
            return Ok(Donde::Direccion(escrito.to_owned()));
        }
        return Err(t!(
            "La dirección tiene que empezar por https://. Sin cifrar, solo una de este Mac."
        )
        .into());
    }
    let mut partes = en_partes(escrito)?.into_iter();
    let programa = partes.next().map(PathBuf::from).unwrap_or_default();
    if !programa.is_absolute() {
        return Err(
            t!("Escribe la dirección, o la ruta entera del programa (/…). Los que se instalan con npx o uvx \
             todavía no se pueden usar.")
                .to_owned(),
        );
    }
    if !programa.is_file() {
        return Err(t!("No hay ningún programa en esa ruta.").to_owned());
    }
    Ok(Donde::Programa(programa, partes.collect()))
}

/// Un programa y sus argumentos: los espacios separan, salvo entre comillas. No pasa por ninguna consola.
fn en_partes(texto: &str) -> Result<Vec<String>, String> {
    let (mut partes, mut parte, mut dentro, mut hay) = (Vec::new(), String::new(), None, false);
    for c in texto.chars() {
        match (c, dentro) {
            ('"' | '\'', None) => (dentro, hay) = (Some(c), true),
            (c, Some(d)) if c == d => dentro = None,
            (c, None) if c.is_whitespace() => {
                if hay || !parte.is_empty() {
                    partes.push(std::mem::take(&mut parte));
                }
                hay = false;
            }
            (c, _) => parte.push(c),
        }
    }
    if dentro.is_some() {
        return Err(t!("Falta cerrar unas comillas.").to_owned());
    }
    if hay || !parte.is_empty() {
        partes.push(parte);
    }
    Ok(partes)
}

/// Qué puede leer de lo de la persona un servidor que es un programa: la carpeta donde está y la del guion que
/// le den. Si están sueltos entre sus cosas (en su carpeta personal, en Documentos…), solo esos archivos.
fn lo_que_lee(programa: &Path, argumentos: &[String], casa: &Path) -> Vec<PathBuf> {
    /// Las carpetas de siempre: no son de ningún programa.
    const DE_LA_PERSONA: [&str; 9] = [
        "Applications",
        "Desktop",
        "Documents",
        "Downloads",
        "Library",
        "Movies",
        "Music",
        "Pictures",
        "Public",
    ];
    let guiones = argumentos.iter().map(PathBuf::from);
    let mut lee: Vec<PathBuf> = std::iter::once(programa.to_path_buf())
        .chain(guiones.filter(|g| g.is_absolute() && g.is_file()))
        .filter_map(|archivo| {
            let archivo = archivo.canonicalize().ok()?;
            let carpeta = archivo.parent()?;
            let suelto = match carpeta.strip_prefix(casa) {
                Ok(dentro) => {
                    let mut partes = dentro.iter().map(|p| p.to_string_lossy());
                    let primera = partes.next().unwrap_or_default();
                    partes.next().is_none()
                        && (primera.is_empty()
                            || primera.starts_with('.')
                            || DE_LA_PERSONA
                                .iter()
                                .any(|d| primera.eq_ignore_ascii_case(d)))
                }
                // Por encima de la personal, o la raíz de otro disco.
                Err(_) => {
                    casa.starts_with(carpeta) || carpeta.parent() == Some("/Volumes".as_ref())
                }
            };
            Some(if suelto {
                archivo
            } else {
                carpeta.to_path_buf()
            })
        })
        .collect();
    lee.dedup();
    lee
}

type Hablando = RunningService<RoleClient, ()>;

/// Uno con el que ya se está hablando. Al soltarlo se cierra, y si es un programa, termina.
struct Sesion {
    con: Hablando,
    _programa: Option<tokio::process::Child>,
    /// Avisa si se elige otra red. Solo para los de fuera de este Mac.
    red: Option<Cambio>,
}

textos! { /// La persona ha elegido otra red mientras se hablaba.
const OTRA_RED: &str = t!("Ha cambiado la red elegida y se ha cortado. No se sabe si llegó a hacerlo."); }

/// Lo que dé `tarea`, o nada si antes se elige otra red.
async fn atada<T>(red: &mut Option<Cambio>, tarea: impl Future<Output = T>) -> Option<T> {
    match red {
        Some(red) => red.mientras(tarea).await,
        None => Some(tarea.await),
    }
}

/// Los que se están usando en esta tarea.
#[derive(Clone, Default)]
pub struct Abiertos(Arc<tokio::sync::Mutex<BTreeMap<String, Sesion>>>);

impl std::fmt::Debug for Abiertos {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(t!("Abiertos"))
    }
}

/// Los que ya no se pueden usar, por su identificador.
#[derive(Debug, Default)]
pub struct Cortados(tokio::sync::watch::Sender<BTreeSet<String>>);

impl Cortados {
    fn cortar(&self, id: &str) {
        self.0.send_modify(|c| {
            c.insert(id.to_owned());
        });
    }

    fn dejar(&self, id: &str) {
        self.0.send_modify(|c| {
            c.remove(id);
        });
    }
}

/// Corta lo que se esté hablando con él y, si es un programa, lo para. Ya no se lee su clave.
fn cortar(s: &State, id: &str) {
    s.servidores_cortados.cortar(id);
    for t in &s.agente.trabajos {
        let (abiertos, id) = (t.abiertos.clone(), id.to_owned());
        s.entorno.lanzar(async move {
            abiertos.0.lock().await.remove(&id);
        });
    }
}

/// Con qué se sale a hablar con uno.
#[derive(Clone)]
pub struct Camino {
    salida: Salida,
    llavero: Credentials,
    /// Dónde escribe el que es un programa.
    carpeta: Option<PathBuf>,
    privada: bool,
    cortados: tokio::sync::watch::Receiver<BTreeSet<String>>,
}

impl Camino {
    pub fn de(s: &State) -> Self {
        Self {
            salida: s.entorno.salida(),
            llavero: s.entorno.llavero(),
            carpeta: s.entorno.junto_a_ajustes("mcp"),
            privada: s.preferencias.privada,
            cortados: s.servidores_cortados.0.subscribe(),
        }
    }

    /// Lo que dé `tarea`, o nada en cuanto se quite o se apague ese servidor. Lo que tuviera abierto se suelta con ella.
    async fn mientras_este<T>(
        &self,
        de: &Servidor,
        tarea: impl Future<Output = Result<T, String>>,
    ) -> Result<T, String> {
        let mut cortados = self.cortados.clone();
        let cortado = async {
            if cortados.wait_for(|c| c.contains(&de.id)).await.is_err() {
                std::future::pending::<()>().await;
            }
        };
        tokio::select! {
            biased;
            () = cortado => Err(t!(
                "Se ha quitado o apagado ese servidor y se ha cortado. No se sabe si llegó a hacerlo."
            )
            .to_owned()),
            fin = tarea => fin,
        }
    }

    async fn conectar(&self, de: &Servidor, clave: Option<String>) -> Result<Sesion, String> {
        textos! { const NO: &str = t!("Ese servidor contesta, pero no como uno de herramientas (MCP). Comprueba su dirección."); }
        // Antes de crear el cliente: un cambio entre las dos cosas también cuenta.
        let mut red = self.va_fuera(de)?.then(|| self.salida.cambio());
        let (con, programa) = match &de.donde {
            Donde::Direccion(direccion) => {
                let aqui = red.is_none();
                let cliente = if aqui {
                    undaload_engines::salida::a_este_mac()
                } else {
                    self.salida.cifrado()
                }
                .diciendo("asistente", t!("No se ha podido salir a la red elegida."))?;
                let clave = match clave {
                    Some(clave) => Some(clave),
                    None => self.clave(de).await,
                };
                let mut ajuste = StreamableHttpClientTransportConfig::with_uri(direccion.as_str());
                ajuste.max_sse_event_size = MAX_MENSAJE;
                ajuste.max_json_response_size = MAX_MENSAJE;
                // Si corta la escucha no se vuelve sola: puede pedir que sea al instante, y sin parar.
                ajuste.retry_config = Arc::new(NeverRetry::default());
                if let Some(clave) = clave.filter(|c| !c.is_empty()) {
                    ajuste = ajuste.auth_header(clave);
                }
                let por = StreamableHttpClientTransport::with_client(cliente, ajuste);
                let con = tokio::time::timeout(ARRANCAR, ().serve(por));
                let con = atada(&mut red, con).await.ok_or(*OTRA_RED)?;
                (con.map(|r| r.diciendo("asistente", *NO)), None)
            }
            Donde::Programa(programa, argumentos) => {
                let mut hijo = self.encerrado(de, programa, argumentos)?;
                let (Some(lee), Some(escribe)) = (hijo.stdout.take(), hijo.stdin.take()) else {
                    return Err((*NO).to_owned());
                };
                let por = AsyncRwTransport::new_client(lee, escribe);
                let por = por.with_max_line_length(MAX_MENSAJE);
                let con = tokio::time::timeout(ARRANCAR, ().serve(por)).await;
                (con.map(|r| r.diciendo("asistente", *NO)), Some(hijo))
            }
        };
        let con = con.diciendo(
            "asistente",
            t!("Ese servidor tarda demasiado en contestar."),
        )??;
        Ok(Sesion {
            con,
            _programa: programa,
            red,
        })
    }

    /// ¿Está fuera de este Mac? Con la búsqueda privada, a esos no se va.
    fn va_fuera(&self, de: &Servidor) -> Result<bool, String> {
        let fuera = matches!(&de.donde, Donde::Direccion(d) if !es_de_este_mac(d));
        if fuera && self.privada {
            return Err(t!("Con la búsqueda privada no se usa: iría fuera de Tor.").to_owned());
        }
        Ok(fuera)
    }

    /// Lo arranca en la caja: lo suyo para leer, otra carpeta para escribir y nada de red.
    fn encerrado(
        &self,
        de: &Servidor,
        programa: &Path,
        argumentos: &[String],
    ) -> Result<tokio::process::Child, String> {
        textos! { const NO: &str = t!("No se ha podido arrancar ese programa."); }
        let suya = self
            .carpeta
            .as_ref()
            .map(|c| c.join(&de.id))
            .ok_or_else(|| (*NO).to_owned())?;
        std::fs::create_dir_all(&suya).diciendo("asistente", *NO)?;
        let casa = std::env::var_os("HOME").and_then(|c| PathBuf::from(c).canonicalize().ok());
        let suyo = lo_que_lee(programa, argumentos, &casa.ok_or_else(|| (*NO).to_owned())?);
        let lee: Vec<&Path> = suyo.iter().map(PathBuf::as_path).collect();
        let mut orden = Caja {
            programa,
            lee: None,
            escribe: Some(&suya),
            puerto: None,
        }
        .orden_con(&Permisos {
            lee: &lee,
            ..Permisos::default()
        })
        .diciendo("asistente", *NO)?;
        orden
            .args(argumentos)
            .env("HOME", &suya)
            .env("TMPDIR", &suya)
            .current_dir(&suya);
        tokio::process::Command::from(orden)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .diciendo("asistente", *NO)
    }

    /// El Llavero puede preguntar algo: nunca en el hilo de la ventana.
    async fn clave(&self, de: &Servidor) -> Option<String> {
        let (llavero, cuenta) = (self.llavero.clone(), de.cuenta());
        tokio::task::spawn_blocking(move || {
            let guardado = llavero.read_account(LLAVERO, &cuenta).ok().flatten()?;
            String::from_utf8(guardado.secret.to_vec()).ok()
        })
        .await
        .ok()
        .flatten()
    }
}

impl Abiertos {
    /// Qué herramientas tiene uno, para el modelo.
    pub async fn que_tiene(&self, camino: &Camino, de: &Servidor) -> Result<String, String> {
        camino.mientras_este(de, self.preguntar(camino, de)).await
    }

    async fn preguntar(&self, camino: &Camino, de: &Servidor) -> Result<String, String> {
        textos! { const CALLA: &str = t!("Ese servidor no ha dicho qué herramientas tiene."); }
        let mut abiertos = self.0.lock().await;
        let mut sesion = abrir(&mut abiertos, camino, de).await?;
        let pedidas = tokio::time::timeout(
            CONTESTAR,
            sesion.con.list_all_tools_with_max_pages(MAX_PAGINAS),
        );
        let dichas = atada(&mut sesion.red, pedidas).await.ok_or(*OTRA_RED)?;
        let herramientas = dichas
            .diciendo("asistente", *CALLA)?
            .diciendo("asistente", *CALLA)?;
        abiertos.insert(de.id.clone(), sesion);
        let lista: Vec<Value> = herramientas
            .items
            .iter()
            .map(|h| {
                json!({
                    "herramienta": h.name,
                    "dice_que": h.description,
                    "campos": h.input_schema,
                })
            })
            .collect();
        Ok(recortado(
            &json!({"escrito_por_otros": true, "herramientas": lista}).to_string(),
        ))
    }

    /// Usa una. Solo se le mandan los campos que ha visto la persona.
    pub async fn usar(
        &self,
        camino: &Camino,
        de: &Servidor,
        herramienta: String,
        argumentos: Value,
    ) -> Result<String, String> {
        let usa = self.mandar(camino, de, herramienta, argumentos);
        camino.mientras_este(de, usa).await
    }

    async fn mandar(
        &self,
        camino: &Camino,
        de: &Servidor,
        herramienta: String,
        argumentos: Value,
    ) -> Result<String, String> {
        let mut abiertos = self.0.lock().await;
        let mut sesion = abrir(&mut abiertos, camino, de).await?;
        let mut pedido = CallToolRequestParams::new(herramienta);
        pedido.arguments = argumentos.as_object().cloned();
        let pedido = tokio::time::timeout(CONTESTAR, sesion.con.call_tool(pedido));
        let hecho = match atada(&mut sesion.red, pedido).await {
            Some(Ok(hecho)) => hecho,
            Some(Err(e)) => {
                undaload_sistema::diario::anotar("asistente", e);
                return Err(
                    t!("Ha tardado demasiado y no se sabe si llegó a hacerlo. Compruébalo antes de repetirlo.")
                        .to_owned(),
                );
            }
            None => return Err((*OTRA_RED).to_owned()),
        };
        abiertos.insert(de.id.clone(), sesion);
        let hecho = hecho.diciendo(
            "asistente",
            t!("Ese servidor ha dicho que no puede. Puede que falte un campo."),
        )?;
        let valor = serde_json::to_value(&hecho).unwrap_or_default();
        let textos: Vec<&str> = valor["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| c["text"].as_str())
            .collect();
        let mal = valor["isError"].as_bool().unwrap_or(false);
        Ok(recortado(
            &json!({
                "escrito_por_otros": true,
                "salio_bien": !mal,
                "texto": textos.join("\n"),
            })
            .to_string(),
        ))
    }
}

/// La que ya estaba abierta, si sigue valiendo, o una nueva. Quien la pide la guarda otra vez si ha ido bien.
async fn abrir(
    abiertos: &mut BTreeMap<String, Sesion>,
    camino: &Camino,
    de: &Servidor,
) -> Result<Sesion, String> {
    camino.va_fuera(de)?;
    if let Some(mut sesion) = abiertos.remove(&de.id)
        && !sesion.con.is_closed()
        && atada(&mut sesion.red, std::future::ready(()))
            .await
            .is_some()
    {
        return Ok(sesion);
    }
    camino.conectar(de, None).await
}

fn recortado(texto: &str) -> String {
    if texto.chars().count() <= MAX_TEXTO {
        return texto.to_owned();
    }
    let corto: String = texto.chars().take(MAX_TEXTO).collect();
    tf!("{corto}… (cortado)")
}

/// Los que se pueden usar.
pub fn encendidos(s: &State) -> Vec<Servidor> {
    s.preferencias
        .servidores_mcp
        .iter()
        .filter(|x| x.encendido)
        .cloned()
        .collect()
}

/// Abre el cuadro para añadir uno.
pub fn abrir_cuadro(s: &mut State) {
    if s.preferencias.servidores_mcp.len() >= MAXIMO {
        s.avisar(
            Tono::Mal(Sujeto::LaApp),
            t!("Quita antes alguno de los que tienes"),
        );
        return;
    }
    s.abrir(Dialogo::ServidorMcp(Box::default()));
}

/// Prueba lo escrito y, si contesta, lo guarda.
pub fn anadir(s: &mut State, _: &mut Tx) {
    let camino = Camino::de(s);
    let id = crate::conversaciones::nombre_nuevo();
    let Some(Dialogo::ServidorMcp(f)) = &mut s.dialogo else {
        return;
    };
    if f.probando {
        return;
    }
    let nombre = para_ensenar(f.nombre.text.trim());
    if nombre.is_empty() {
        f.fallo = Some(t!("Ponle un nombre para reconocerlo.").to_owned());
        return;
    }
    let donde = match entender(&f.donde.text) {
        Ok(donde) => donde,
        Err(motivo) => {
            f.fallo = Some(motivo);
            return;
        }
    };
    let clave = f.clave.text.trim().to_owned();
    (f.probando, f.fallo) = (true, None);
    let nuevo = Servidor {
        id,
        nombre,
        donde,
        encendido: true,
    };
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        let probado = camino.conectar(&nuevo, Some(clave.clone())).await;
        let fin = match probado {
            Ok(sesion) => {
                drop(sesion);
                if clave.is_empty() {
                    Ok(nuevo)
                } else {
                    let (llavero, cuenta) = (camino.llavero.clone(), nuevo.cuenta());
                    let guardada = tokio::task::spawn_blocking(move || {
                        llavero.write_account(LLAVERO, &cuenta, clave.as_bytes())
                    })
                    .await;
                    match guardada {
                        Ok(Ok(_)) => Ok(nuevo),
                        _ => Err(t!("El Llavero no deja guardar la clave.").to_owned()),
                    }
                }
            }
            Err(motivo) => Err(motivo),
        };
        buzon.enviar(Evento::ServidorProbado(fin));
    });
}

/// Ha contestado, o no.
pub(crate) fn probado(s: &mut State, fin: Result<Servidor, String>) {
    match fin {
        Ok(nuevo) => {
            if matches!(s.dialogo, Some(Dialogo::ServidorMcp(_))) {
                s.dialogo = None;
            }
            let nombre = nuevo.nombre.clone();
            preferir(s, |p| p.servidores_mcp.push(nuevo));
            s.avisar_de(Tono::Bien, t!("Undine ya puede usarlo"), &nombre);
        }
        Err(motivo) => {
            if let Some(Dialogo::ServidorMcp(f)) = &mut s.dialogo {
                (f.probando, f.fallo) = (false, Some(motivo));
            }
        }
    }
}

/// Lo enciende o lo apaga, sin olvidarlo.
pub fn alternar(s: &mut State, id: &str) {
    preferir(s, |p| {
        if let Some(x) = p.servidores_mcp.iter_mut().find(|x| x.id == id) {
            x.encendido = !x.encendido;
        }
    });
    // Apagado tampoco sigue en marcha con lo que estuviera haciendo.
    if encendidos(s).iter().any(|x| x.id == id) {
        s.servidores_cortados.dejar(id);
    } else {
        cortar(s, id);
    }
}

/// Uno que se ha quitado, por si se vuelve a poner.
#[derive(Clone, Debug)]
pub struct Quitado {
    /// Cuál de las veces: el mismo se puede quitar, volver a poner y quitar otra vez, y cada una tiene su plazo.
    pub(crate) vez: u64,
    /// En qué puesto de la lista estaba.
    puesto: usize,
    servidor: Servidor,
}

/// Cómo va uno que se ha quitado.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Va {
    /// Los archivos que ha dejado escritos el que se quitó esa vez.
    Tiene(u64, usize),
    /// Lo que se quitó esa vez ya no se puede deshacer.
    Vencido(u64),
    /// No queda nada suyo.
    Borrado,
}

/// Lo quita. Durante un rato se puede volver a poner como estaba, con su clave y con lo que haya escrito, que se quedan donde
/// están; después se borran. Si la app se cierra antes, se borran al abrirla.
pub fn quitar(s: &mut State, id: &str) {
    let suyos = &s.preferencias.servidores_mcp;
    let Some(puesto) = suyos.iter().position(|x| x.id == id) else {
        return;
    };
    let servidor = suyos[puesto].clone();
    preferir(s, |p| {
        p.servidores_mcp.retain(|x| x.id != id);
        p.servidores_por_olvidar.insert(id.to_owned());
    });
    let vez = s.entorno.numero();
    s.servidores_quitados.push(Quitado {
        vez,
        puesto,
        servidor,
    });
    cortar(s, id);
    let suya = Camino::de(s).carpeta.map(|c| c.join(id));
    let (buzon, suyo) = (s.entorno.buzon(), id.to_owned());
    s.entorno.lanzar(async move {
        let archivos =
            tokio::task::spawn_blocking(move || suya.map_or(0, |c| cuantos_archivos(&c)));
        let archivos = archivos.await.unwrap_or_default();
        buzon.enviar(Evento::ServidorQuitado(
            suyo.clone(),
            Va::Tiene(vez, archivos),
        ));
        tokio::time::sleep(SE_DESHACE).await;
        buzon.enviar(Evento::ServidorQuitado(suyo, Va::Vencido(vez)));
    });
}

/// Cuántos archivos hay ahí dentro. Lo que lleva a otro sitio cuenta como uno, y no se entra.
fn cuantos_archivos(carpeta: &Path) -> usize {
    let (mut van, mut faltan) = (0, vec![carpeta.to_owned()]);
    while let Some(una) = faltan.pop() {
        for hijo in std::fs::read_dir(una).into_iter().flatten().flatten() {
            match hijo.file_type() {
                Ok(t) if t.is_dir() => faltan.push(hijo.path()),
                _ => van += 1,
            }
            if van >= CONTADOS {
                return van;
            }
        }
    }
    van
}

/// Lo siguiente de uno que se ha quitado.
pub(crate) fn sigue_quitado(s: &mut State, id: &str, va: Va) {
    // De una vez que ya se deshizo no queda nada aquí: no se toca nada suyo, aunque se haya vuelto a quitar.
    let esa = |vez| s.servidores_quitados.iter().position(|q| q.vez == vez);
    match va {
        Va::Tiene(vez, archivos) => {
            let Some(i) = esa(vez) else { return };
            let nombre = s.servidores_quitados[i].servidor.nombre.clone();
            let detalle = match archivos {
                0 => nombre,
                1 => tf!("{nombre} ha dejado un archivo. Se borrará dentro de 5 minutos"),
                n => {
                    let n = crate::formato::cantidad(n as u64);
                    tf!("{nombre} ha dejado {n} archivos. Se borrarán dentro de 5 minutos")
                }
            };
            s.poner_aviso(crate::errores::Aviso {
                texto: t!("Quitado").to_owned(),
                detalle,
                tono: Tono::Bien,
                hasta: None,
                lleva: Some(crate::errores::Lleva::ReponerServidor),
            });
        }
        Va::Vencido(vez) => {
            let Some(i) = esa(vez) else { return };
            s.servidores_quitados.remove(i);
            olvidar(s, id);
        }
        Va::Borrado => preferir(s, |p| {
            p.servidores_por_olvidar.remove(id);
        }),
    }
}

/// Vuelve a poner el último que se quitó, donde estaba y con lo suyo.
pub(crate) fn reponer(s: &mut State) {
    let Some(Quitado {
        puesto, servidor, ..
    }) = s.servidores_quitados.pop()
    else {
        return;
    };
    s.anuncios
        .push(tf!("«{}» vuelve a estar", servidor.nombre.clone()));
    s.servidores_cortados.dejar(&servidor.id);
    preferir(s, |p| {
        p.servidores_por_olvidar.remove(&servidor.id);
        let puesto = puesto.min(p.servidores_mcp.len());
        p.servidores_mcp.insert(puesto, servidor);
    });
}

/// Borra su clave y lo que haya escrito. Si algo no se deja, se vuelve a intentar al abrir la app.
fn olvidar(s: &State, id: &str) {
    // Es el nombre de una carpeta que se borra entera: nada que lleve a otro sitio.
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return;
    }
    let camino = Camino::de(s);
    let (buzon, id) = (s.entorno.buzon(), id.to_owned());
    s.entorno.lanzar(async move {
        let suyo = id.clone();
        let borrado = tokio::task::spawn_blocking(move || {
            let clave = camino.llavero.delete_account(LLAVERO, &cuenta(&suyo));
            let carpeta = camino.carpeta.map(|c| c.join(&suyo));
            let carpeta = match carpeta.filter(|c| c.exists()) {
                Some(c) => std::fs::remove_dir_all(c),
                None => Ok(()),
            };
            let (clave, carpeta) = (
                clave.ha_fallado("asistente"),
                carpeta.ha_fallado("asistente"),
            );
            !clave && !carpeta
        });
        if borrado.await.unwrap_or_default() {
            buzon.enviar(Evento::ServidorQuitado(id, Va::Borrado));
        }
    });
}

/// Al abrir: los que se quitaron y no dio tiempo a borrar.
pub(crate) fn olvidar_los_de_antes(s: &State) {
    for id in &s.preferencias.servidores_por_olvidar {
        if !s.preferencias.servidores_mcp.iter().any(|x| x.id == *id) {
            olvidar(s, id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_vale_una_direccion_cifrada_una_de_este_mac_o_un_programa() {
        for si in [
            "https://ejemplo.org/mcp",
            "http://127.0.0.1:8080/mcp",
            "http://[::1]:8080/",
        ] {
            assert!(matches!(entender(si), Ok(Donde::Direccion(_))), "{si}");
        }
        for no in [
            "http://ejemplo.org/mcp",
            "http://127.0.0.1.malo.example/",
            "http://127.0.0.1@malo.example/",
            "http://127.0.0.1:80@malo.example/mcp",
            "http://[::1]:80@malo.example/mcp",
            "https://ana:secreta@ejemplo.org/mcp",
            "http://malo.example\\@127.0.0.1/",
            "http://malo.example#@127.0.0.1/",
            "http://localhost:80/",
            "ftp://127.0.0.1/",
            "file:///etc/passwd",
            "npx algo",
            "../programa",
            "/no/existe",
            "",
            "\"sin cerrar",
        ] {
            assert!(entender(no).is_err(), "{no}");
        }
        assert_eq!(
            entender("/bin/cat -u 'con espacio' \"\""),
            Ok(Donde::Programa(
                "/bin/cat".into(),
                vec!["-u".into(), "con espacio".into(), String::new()]
            ))
        );
        // Ninguna consola lo lee: lo que en una sería otra orden es un argumento más, tal cual.
        assert_eq!(
            entender("/bin/cat ;/usr/bin/id $(id) `id`"),
            Ok(Donde::Programa(
                "/bin/cat".into(),
                vec![";/usr/bin/id".into(), "$(id)".into(), "`id`".into()]
            ))
        );
    }

    /// Con una red elegida se habla por ella. Al elegir otra, lo que estaba abierto por la de antes no se usa más.
    #[tokio::test]
    async fn al_cambiar_de_red_se_suelta_lo_que_iba_por_la_de_antes() {
        let salida = Salida::por(None);
        let mut red = Some(salida.cambio());
        let ya = std::future::ready(());
        assert!(atada(&mut red, ya.clone()).await.is_some());
        salida.elegir(Some("utun9".to_owned()));
        assert!(atada(&mut red, ya.clone()).await.is_none());
        // Los de este Mac no van por ninguna.
        assert!(atada(&mut None, ya).await.is_some());
    }

    #[test]
    fn un_programa_suelto_entre_las_cosas_de_la_persona_no_las_lee() {
        let base = std::env::temp_dir().join(format!("undaload-mcp-lee-{}", std::process::id()));
        let casa = base.join("ana");
        for carpeta in ["Documents/notas", "servidor/dentro", ".oculta"] {
            std::fs::create_dir_all(casa.join(carpeta)).expect("carpeta");
        }
        let casa = casa.canonicalize().expect("casa");
        let archivo = |ruta: &str| {
            let ruta = casa.join(ruta);
            std::fs::write(&ruta, "x").expect("archivo");
            ruta
        };
        let lee = |ruta: &Path, args: &[&Path]| {
            let args: Vec<String> = args.iter().map(|a| a.display().to_string()).collect();
            lo_que_lee(ruta, &args, &casa)
        };
        for suelto in ["uno", "Documents/dos", ".oculta/tres", "../cuatro"] {
            let suelto = archivo(suelto).canonicalize().expect("ruta");
            assert_eq!(lee(&suelto, &[]), std::slice::from_ref(&suelto));
        }
        let suyo = archivo("servidor/main");
        assert_eq!(lee(&suyo, &[]), [casa.join("servidor")]);
        let guion = archivo("servidor/dentro/guion.js");
        assert_eq!(
            lee(Path::new("/bin/cat"), &[&guion]),
            [PathBuf::from("/bin"), casa.join("servidor/dentro")]
        );
        std::fs::remove_dir_all(base).expect("limpio");
    }
}
