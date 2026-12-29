//! Motor ED2K/aMule vía **amuleapi** (REST JSON sobre `:4713`, desde aMule 3.1.0/3.2.0).
//!
//! `amuleapi` se conecta a `amuled` como un cliente EC y expone `/api/v1/*` protegido con JWT HS256
//! (roles `admin` y `guest`). Todas las lecturas y mutaciones requieren token: este cliente
//! implementa login real (`POST /api/v1/auth/login?include_token=true`), renovación única ante un
//! `401` y freno local ante fallos repetidos (5 fallos en 60 s bloquean la IP 300 s en el
//! servidor).

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

use reqwest::StatusCode;
use serde_json::Value;
use tokio::sync::Mutex;

use undaload_sistema::puerto::{Atiende, quien_atiende};

use crate::Result;
use crate::detalle::{self, Archivo, Detalle, EnEd2k, Opinion, Par, Prioridad, Tramo};
use crate::ed2k::Tipo;
use crate::engine::{EngineKind, EstadoDescarga, Transferencia};

pub(crate) mod kad;

/// Lo que se dice cuando aMule contesta que no; el porqué queda en el diario.
const RECHAZO: &str = "aMule respondió con un error";
/// Lo que se le da para cerrar la búsqueda anterior.
const OTRA_IGUAL: Duration = Duration::from_millis(1_500);

/// Momentos en que se pide a Kad que pregunte a más gente. Admite cuatro ampliaciones y solo en la
/// primera mitad de sus 45 s.
const AMPLIAR_KAD: [Duration; 4] = [
    Duration::from_secs(6),
    Duration::from_secs(12),
    Duration::from_secs(18),
    Duration::from_secs(24),
];
/// Sin esto la API solo da los cien primeros de cualquier lista.
const TODO: &str = "limit=1000000000";
/// Cada cuánto se mira lo que ha llegado de una búsqueda.
const SONDEO_BUSQUEDA: Duration = Duration::from_millis(700);
/// Lo más que dura una búsqueda en el servidor y en Kad.
const ESPERA_SERVIDOR: Duration = Duration::from_secs(13);
const ESPERA_KAD: Duration = Duration::from_secs(46);
/// Kad deja de preguntar al llegar aquí, y ningún nodo da más de una vez: si se llega, hay más.
pub(crate) const TOPE_KAD: usize = 300;
/// Con el tope alcanzado, lo que se espera sin novedades antes de darla por hecha.
const CALMA_KAD: Duration = Duration::from_secs(2);
/// Ventana y umbral de fallos de login para evitar que amuleapi bloquee la IP.
const VENTANA_FALLOS: Duration = Duration::from_secs(60);
const MAX_FALLOS_LOGIN: usize = 5;
const BLOQUEO_LOGIN: Duration = Duration::from_secs(300);
/// Umbral de eD2k `user_id` para considerar ID alta (IPv4 pública empaquetada).
const UMBRAL_ID_ALTA: u64 = 16_777_216;

/// Estado compartido de autenticación JWT (se conserva al clonar el cliente).
struct EstadoAuth {
    token: Option<String>,
    clave: Option<String>,
    fallos_login: Vec<Instant>,
    bloqueado_hasta: Option<Instant>,
}

/// Cada cuánto se vuelve a preguntar a Kad qué se opina de un archivo.
const REPETIR_OPINIONES: Duration = Duration::from_secs(600);
/// Letras que se guardan de un nombre o comentario ajeno.
const MAX_TEXTO_AJENO: usize = 300;

/// Lo que se dice si en el puerto de aMule contesta otro.
pub(crate) const PUERTO_AJENO: &str =
    "Otro programa ha ocupado el puerto de eD2k en este Mac, así que Undaload no le habla";

/// Cliente `amuleapi` (REST JSON sobre `reqwest`).
#[derive(Clone)]
pub struct AmlueapiClient {
    base_url: String,
    /// El proceso del que tiene que descender quien conteste.
    padre: Option<u32>,
    http: reqwest::Client,
    auth: Arc<Mutex<EstadoAuth>>,
    /// Cuándo se preguntó a Kad qué se opina de cada archivo.
    preguntados: Arc<Mutex<HashMap<String, Instant>>>,
    /// Las búsquedas de Kad en marcha, que se comparten.
    kad: Arc<std::sync::Mutex<kad::Registro>>,
    /// Los límites que aceptó por última vez, en KiB por segundo, y cuándo.
    limites: Arc<std::sync::Mutex<Option<Limites>>>,
}

/// Los de bajada y subida, y cuándo los aceptó.
type Limites = ([u64; 2], Instant);

/// Enlace `ed2k://|file|…` parseado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ed2kLink {
    /// Hash MD4 de 32 hex (canonicalizado en minúsculas).
    pub hash: String,
    /// Nombre del archivo.
    pub nombre: String,
    /// Tamaño en bytes.
    pub tamano: u64,
}

/// Tipo de ID en la red eD2k.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Id {
    /// ID alta (conexiones entrantes TCP abiertas).
    Alta,
    /// ID baja (detrás de NAT/cortafuegos).
    Baja,
}

/// Estado de la red Kad.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kad {
    /// Kad desconectada.
    Desconectado,
    /// Kad conectando.
    Conectando,
    /// Kad conectada y accesible.
    Abierto,
    /// Kad conectada pero tras cortafuegos.
    Cortafuegos,
}

/// Resumen de conectividad de aMule (eD2k + Kad).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conexion {
    /// ID eD2k si está conectado a un servidor.
    pub ed2k: Option<Id>,
    /// Estado de Kad, si el servidor lo reporta.
    pub kad: Option<Kad>,
    /// Nombre del servidor eD2k conectado.
    pub servidor: Option<String>,
    /// Su dirección.
    pub servidor_ip: Option<Ipv4Addr>,
    /// IP pública observada (ignora `null` y `0.0.0.0`).
    pub ip_publica: Option<String>,
    /// Si a la gente de Kad le llegan conexiones aquí por TCP: otra opinión sobre el mismo puerto que
    /// comprueba el servidor.
    pub kad_llega: Option<bool>,
    /// Cuándo se entró en este servidor, para no confundir su respuesta con la de antes.
    pub desde: Option<i64>,
}

impl Conexion {
    /// ¿Ha entrado en la red, por un servidor o por Kad?
    #[must_use]
    pub fn dentro(&self) -> bool {
        self.ed2k.is_some() || matches!(self.kad, Some(Kad::Abierto | Kad::Cortafuegos))
    }
}

/// Un servidor eD2k de la lista.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Servidor {
    /// Identificador en esta sesión de aMule.
    pub id: u64,
    /// Nombre, o su dirección si no dice ninguno.
    pub nombre: String,
    /// `ip:puerto`.
    pub direccion: String,
    /// Gente conectada.
    pub usuarios: u64,
    /// Archivos que conoce.
    pub archivos: u64,
}

/// Cómo está la red eD2k y qué servidores hay, los de más gente primero.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RedEd2k {
    /// Conexión.
    pub conexion: Conexion,
    /// Servidores.
    pub servidores: Vec<Servidor>,
}

/// Qué hacer con la red eD2k.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OrdenEd2k {
    /// Conectar a este servidor.
    Conectar(u64),
    /// Quitarlo de la lista.
    Quitar(u64),
    /// Añadir uno por su dirección, o un enlace `ed2k://|server|…`.
    Anadir(String),
    /// Contrastar las listas de hoy y entrar en el que más convenga.
    Renovar,
}

/// Resultado de búsqueda en eD2k o Kad.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResultadoEd2k {
    /// Hash MD4 en minúsculas.
    pub hash: String,
    /// Nombre del archivo.
    pub nombre: String,
    /// Tamaño en bytes.
    pub tamano: u64,
    /// Gente que lo tiene; nada si no se sabe. Kad da archivos sin decir cuánta.
    pub fuentes: Option<u64>,
    /// Fuentes completas.
    pub completas: u64,
    /// Enlace `ed2k://|file|…` listo para descargar.
    pub enlace: String,
    /// Los demás nombres con los que se comparte, del más usado al menos.
    pub otros_nombres: Vec<String>,
    /// Por qué no fiarse, si hay motivo.
    pub aviso: Option<crate::ed2k::Aviso>,
}

/// Un archivo tal como lo cuenta aMule, antes de juntarlo con lo de los demás servidores.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Visto {
    pub(crate) hash: String,
    pub(crate) nombre: String,
    pub(crate) tamano: u64,
    pub(crate) fuentes: u64,
    pub(crate) completas: u64,
    /// De 1 (falso) a 5; 0, sin nota.
    pub(crate) nota: u8,
    /// Los demás, con la gente que usa cada uno.
    pub(crate) otros_nombres: Vec<(String, u64)>,
}

/// Dónde busca aMule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Donde {
    /// En el servidor al que está conectado.
    Servidor,
    /// En Kad.
    Kad,
}

/// Archivo compartido publicado por aMule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Compartido {
    /// Hash MD4 en minúsculas.
    pub hash: String,
    /// Nombre del archivo.
    pub nombre: String,
    /// Tamaño en bytes.
    pub tamano: u64,
    /// Bytes totales subidos.
    pub subido_total: u64,
    /// Velocidad de subida actual en bytes por segundo.
    pub velocidad_subida: u64,
    /// `true` si es una descarga todavía incompleta.
    pub incompleto: bool,
}

/// Borra una búsqueda al soltarla, también si se cancela: aMule guarda en disco las que no se borran, con
/// lo que se buscó y lo que salió.
struct Busqueda {
    cliente: AmlueapiClient,
    id: u64,
}

impl Drop for Busqueda {
    fn drop(&mut self) {
        let (cliente, id) = (self.cliente.clone(), self.id);
        if let Ok(asa) = tokio::runtime::Handle::try_current() {
            asa.spawn(async move { cliente.borrar_busqueda(id).await });
        }
    }
}

impl AmlueapiClient {
    /// Cliente sin credenciales configuradas.
    pub fn nueva(base_url: &str) -> Self {
        Self::crear(base_url, None, None)
    }

    /// Cliente con token JWT previo.
    #[cfg(test)]
    pub fn nueva_con_token(base_url: &str, token: impl Into<String>) -> Self {
        Self::crear(base_url, Some(token.into()), None)
    }

    /// Cliente con contraseña admin para login y renovación JWT automática ante `401`.
    pub fn nueva_con_clave(base_url: &str, clave: impl Into<String>) -> Self {
        Self::crear(base_url, None, Some(clave.into()))
    }

    /// Como [`Self::nueva_con_clave`], para el `amuleapi` que ha lanzado `padre`: a otro no se le da.
    pub(crate) fn del_nuestro(base_url: &str, clave: &str, padre: u32) -> Self {
        Self {
            padre: Some(padre),
            ..Self::nueva_con_clave(base_url, clave)
        }
    }

    fn crear(base_url: &str, token: Option<String>, clave: Option<String>) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            padre: None,
            base_url: base_url.trim_end_matches('/').to_string(),
            http,
            auth: Arc::new(Mutex::new(EstadoAuth {
                token,
                clave,
                fallos_login: Vec::new(),
                bloqueado_hasta: None,
            })),
            preguntados: Arc::default(),
            kad: Arc::default(),
            limites: Arc::default(),
        }
    }

    /// Liveness: `GET /api/v1/health` (200 = amuleapi sirviendo).
    pub async fn ping(&self) -> Result<bool> {
        match self.http.get(self.url("api/v1/health")).send().await {
            Ok(respuesta) => Ok(respuesta.status().as_u16() == 200),
            Err(_) => Ok(false),
        }
    }

    /// Autenticación explícita (`POST /api/v1/auth/login?include_token=true`).
    pub async fn login(&self) -> Result<()> {
        let clave = {
            let mut estado = self.auth.lock().await;
            let ahora = Instant::now();
            estado
                .fallos_login
                .retain(|t| ahora.duration_since(*t) < VENTANA_FALLOS);
            if let Some(hasta) = estado.bloqueado_hasta {
                if ahora < hasta {
                    let restante = hasta.duration_since(ahora).as_secs();
                    return Err(format!(
                        "La entrada a aMule está pausada {restante} s tras varios fallos"
                    )
                    .into());
                }
                estado.bloqueado_hasta = None;
            }
            if estado.fallos_login.len() >= MAX_FALLOS_LOGIN {
                estado.bloqueado_hasta = Some(ahora + BLOQUEO_LOGIN);
                return Err(
                    "aMule no ha dejado entrar varias veces seguidas: no se prueba más".into(),
                );
            }
            estado
                .clave
                .clone()
                .ok_or("aMule necesita una contraseña y no hay ninguna configurada")?
        };

        self.comprobar_quien_atiende().await?;
        let resp = self
            .http
            .post(self.url("api/v1/auth/login?include_token=true"))
            .json(&serde_json::json!({ "password": clave }))
            .send()
            .await;

        let resp = match resp {
            Ok(r) => r,
            Err(e) => {
                self.registrar_fallo_login(false).await;
                return Err(format!("no se pudo entrar en aMule: {}", e.without_url()).into());
            }
        };

        let codigo = resp.status();
        if codigo == StatusCode::TOO_MANY_REQUESTS {
            self.registrar_fallo_login(true).await;
            return Err("aMule ha bloqueado un rato los intentos de entrar (429)".into());
        }
        if !codigo.is_success() {
            self.registrar_fallo_login(false).await;
            return Err(format!("aMule no ha aceptado la contraseña ({})", codigo.as_u16()).into());
        }

        let cuerpo: Value = resp.json().await?;
        let token = cuerpo
            .get("token")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
            .ok_or("aMule no ha contestado como se esperaba")?
            .to_string();

        let mut estado = self.auth.lock().await;
        estado.token = Some(token);
        estado.fallos_login.clear();
        estado.bloqueado_hasta = None;
        Ok(())
    }

    /// La clave solo se le dice al `amuleapi` que ha lanzado la app: si se ha cerrado, en su puerto puede
    /// estar contestando cualquier otro programa.
    async fn comprobar_quien_atiende(&self) -> Result<()> {
        let Some(padre) = self.padre else {
            return Ok(());
        };
        let puerto = reqwest::Url::parse(&self.base_url)?
            .port()
            .ok_or("la dirección de aMule no dice su puerto")?;
        match tokio::task::spawn_blocking(move || quien_atiende(puerto, padre)).await? {
            Atiende::Suyo => Ok(()),
            Atiende::Nadie => Err("eD2k no está en marcha".into()),
            Atiende::Otro => Err(PUERTO_AJENO.into()),
        }
    }

    async fn registrar_fallo_login(&self, forzar_bloqueo: bool) {
        let mut estado = self.auth.lock().await;
        let ahora = Instant::now();
        estado
            .fallos_login
            .retain(|t| ahora.duration_since(*t) < VENTANA_FALLOS);
        estado.fallos_login.push(ahora);
        if forzar_bloqueo || estado.fallos_login.len() >= MAX_FALLOS_LOGIN {
            estado.bloqueado_hasta = Some(ahora + BLOQUEO_LOGIN);
        }
    }

    async fn token_actual(&self) -> Result<Option<String>> {
        let (token, tiene_clave) = {
            let estado = self.auth.lock().await;
            (estado.token.clone(), estado.clave.is_some())
        };
        if token.is_some() || !tiene_clave {
            return Ok(token);
        }
        self.login().await?;
        Ok(self.auth.lock().await.token.clone())
    }

    /// Descargas activas y completadas (`status=all`) como transferencias.
    pub async fn listar(&self) -> Result<Vec<Transferencia>> {
        let filas = self.listar_con_detalle().await?;
        Ok(filas.into_iter().map(|(fila, _)| fila).collect())
    }

    /// Lo mismo, con lo que aMule dice de cada una y no cabe en una transferencia.
    pub(crate) async fn listar_con_detalle(&self) -> Result<Vec<(Transferencia, DeEd2k)>> {
        let cuerpo = self
            .get_json(&format!("api/v1/downloads?status=all&{TODO}"))
            .await?;
        let filas = cuerpo
            .get("downloads")
            .and_then(Value::as_array)
            .ok_or("aMule no ha contestado como se esperaba")?;
        filas
            .iter()
            .map(|fila| {
                let tamano = fila.get("size_bytes").and_then(Value::as_u64);
                let completado = fila.get("completed_bytes").and_then(Value::as_u64);
                let velocidad = fila.get("speed_bytes_per_second").and_then(Value::as_u64);
                let restante = match (tamano, completado, velocidad) {
                    (Some(total), Some(hecho), Some(vel)) if vel > 0 && total >= hecho => {
                        Some((total - hecho) / vel)
                    }
                    _ => None,
                };
                let fuentes = |cuales: &str| {
                    let n = fila.get("sources")?.get(cuales)?.as_u64()?;
                    u32::try_from(n).ok()
                };
                let status = fila
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let detalle = DeEd2k {
                    fase: fase_de(status),
                    enviando: fuentes("transferring"),
                };
                let transferencia = Transferencia {
                    infohash: fila
                        .get("hash")
                        .and_then(Value::as_str)
                        .ok_or("aMule no ha contestado como se esperaba")?
                        .to_string(),
                    nombre: fila
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    progreso: fila
                        .get("progress")
                        .and_then(|progreso| progreso.get("percent"))
                        .and_then(Value::as_f64)
                        .unwrap_or_default(),
                    estado: estado_de(status),
                    tamano,
                    motor: EngineKind::Amule,
                    velocidad,
                    restante,
                    ruta: None,
                    subida: None,
                    subido: None,
                    pares: fuentes("total"),
                    comprobando: detalle.fase == Some(FaseEd2k::Comprobando),
                };
                Ok((transferencia, detalle))
            })
            .collect()
    }

    /// Estado de conectividad eD2k y Kad.
    pub async fn conexion(&self) -> Result<Conexion> {
        let status = self.get_json("api/v1/status").await?;
        let kad_detalle = self.get_json("api/v1/kad").await.ok();

        let ed2k_obj = status.get("ed2k");
        let ed2k = match ed2k_obj
            .and_then(|o| o.get("state"))
            .and_then(Value::as_str)
        {
            Some("connected") => {
                let high = ed2k_obj
                    .and_then(|o| o.get("high_id"))
                    .and_then(Value::as_bool);
                let user_id = ed2k_obj
                    .and_then(|o| o.get("user_id"))
                    .and_then(Value::as_u64);
                let es_alta =
                    high.unwrap_or_else(|| user_id.is_some_and(|id| id >= UMBRAL_ID_ALTA));
                Some(if es_alta { Id::Alta } else { Id::Baja })
            }
            _ => None,
        };

        let servidor = ed2k_obj
            .and_then(|o| o.get("server_name"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(String::from);

        let kad_obj = kad_detalle.as_ref().or_else(|| status.get("kad"));
        let kad_state = kad_obj
            .and_then(|o| o.get("state"))
            .and_then(Value::as_str)
            .or_else(|| {
                status
                    .get("kad")
                    .and_then(|o| o.get("state"))
                    .and_then(Value::as_str)
            });
        let fw_tcp = status
            .get("kad")
            .and_then(|o| o.get("firewalled_tcp"))
            .and_then(Value::as_bool)
            .or_else(|| {
                kad_detalle
                    .as_ref()
                    .and_then(|o| o.get("firewalled_tcp"))
                    .and_then(Value::as_bool)
            });
        let fw_udp = kad_detalle
            .as_ref()
            .and_then(|o| o.get("firewalled_udp"))
            .and_then(Value::as_bool);

        let kad = match kad_state {
            Some("connected") => Some(if fw_tcp == Some(true) || fw_udp == Some(true) {
                Kad::Cortafuegos
            } else {
                Kad::Abierto
            }),
            Some("connecting") => Some(Kad::Conectando),
            Some(_) => Some(Kad::Desconectado),
            None => None,
        };

        let limpiar_ip = |valor: Option<&Value>| {
            valor
                .and_then(Value::as_str)
                .filter(|ip| !ip.is_empty() && *ip != "0.0.0.0")
                .map(String::from)
        };
        let ip_publica = limpiar_ip(ed2k_obj.and_then(|o| o.get("public_ip")))
            .or_else(|| limpiar_ip(kad_detalle.as_ref().and_then(|o| o.get("public_ip"))));

        Ok(Conexion {
            ed2k,
            kad,
            servidor,
            servidor_ip: ed2k_obj
                .and_then(|o| o.get("server_ip"))
                .and_then(Value::as_str)
                .and_then(|ip| ip.parse().ok()),
            ip_publica,
            kad_llega: (kad_state == Some("connected"))
                .then_some(fw_tcp)
                .flatten()
                .map(|cerrado| !cerrado),
            desde: ed2k_obj
                .and_then(|o| o.get("connected_since_at"))
                .and_then(Value::as_i64),
        })
    }

    /// Conecta a la red indicada (`"ed2k"`, `"kad"` o `"both"`).
    pub async fn conectar(&self, red: &str) -> Result<()> {
        self.post_json(
            "api/v1/networks/connect",
            serde_json::json!({ "network": red }),
        )
        .await?;
        Ok(())
    }

    /// Deja la red indicada (`"ed2k"`, `"kad"` o `"both"`).
    pub async fn desconectar(&self, red: &str) -> Result<()> {
        self.post_json(
            "api/v1/networks/disconnect",
            serde_json::json!({ "network": red }),
        )
        .await?;
        Ok(())
    }

    /// Busca `texto` en el servidor conectado o en Kad y entrega lo que hay a cada mirada. Devuelve
    /// cuántos archivos distintos ha dado. Al soltar el futuro, la búsqueda se borra.
    ///
    /// # Errors
    /// Si aMule no la acepta: sin conexión, o con otra que empieza igual en marcha en Kad. De eso se ocupa
    /// [`Self::buscar_en_kad`].
    pub(crate) async fn buscar_en(
        &self,
        donde: Donde,
        texto: &str,
        tipo: Option<Tipo>,
        mut llega: impl FnMut(Vec<Visto>),
    ) -> Result<usize> {
        let mut pedido = serde_json::json!({
            "query": texto,
            "type": match donde {
                Donde::Servidor => "local",
                Donde::Kad => "kad",
            },
        });
        if let Some(tipo) = tipo {
            pedido["file_type"] = tipo.en_amule().into();
        }
        let aceptada = self.post_json("api/v1/search", pedido).await?;
        let id = aceptada
            .get("search_id")
            .and_then(Value::as_u64)
            .ok_or("aMule no ha contestado como se esperaba")?;
        let busqueda = Busqueda {
            cliente: self.clone(),
            id,
        };
        let inicio = tokio::time::Instant::now();
        let limite = inicio
            + match donde {
                Donde::Servidor => ESPERA_SERVIDOR,
                Donde::Kad => ESPERA_KAD,
            };
        let mut ampliaciones = AMPLIAR_KAD.iter().peekable();
        let (mut cuantos, mut novedad) = (0, inicio);
        loop {
            tokio::time::sleep(SONDEO_BUSQUEDA).await;
            let mut sigue = true;
            // No haber podido leerla no es que haya terminado.
            if let Ok(cuerpo) = self
                .get_json(&format!("api/v1/search/{id}/results?{TODO}"))
                .await
            {
                let vistos: Vec<Visto> = cuerpo
                    .get("results")
                    .and_then(Value::as_array)
                    .map(|filas| filas.iter().filter_map(parsear_resultado).collect())
                    .unwrap_or_default();
                if vistos.len() > cuantos {
                    (cuantos, novedad) = (vistos.len(), tokio::time::Instant::now());
                }
                sigue =
                    cuerpo.pointer("/progress/state").and_then(Value::as_str) == Some("running");
                llega(vistos);
            }
            let ahora = tokio::time::Instant::now();
            let llena = donde == Donde::Kad && cuantos >= TOPE_KAD;
            if !sigue || ahora >= limite || llena && ahora - novedad >= CALMA_KAD {
                break;
            }
            if donde == Donde::Kad
                && !llena
                && ampliaciones
                    .next_if(|cuando| ahora - inicio >= **cuando)
                    .is_some()
            {
                // Dice si aún podrá ampliarse otra vez; si no, no se insiste.
                let ruta = format!("api/v1/search/{id}/more");
                if self.post_json(&ruta, serde_json::json!({})).await.is_err() {
                    while ampliaciones.next().is_some() {}
                }
            }
        }
        drop(busqueda);
        Ok(cuantos)
    }

    async fn borrar_busqueda(&self, id: u64) {
        let _ = self
            .ejecutar_con_reintento(
                reqwest::Method::DELETE,
                &format!("api/v1/search/{id}"),
                None,
            )
            .await;
    }

    /// Lista los archivos compartidos publicados por aMule.
    pub async fn compartidos(&self) -> Result<Vec<Compartido>> {
        let cuerpo = self.get_json(&format!("api/v1/shared?{TODO}")).await?;
        let filas = cuerpo
            .get("shared")
            .and_then(Value::as_array)
            .ok_or("aMule no ha contestado como se esperaba")?;
        filas
            .iter()
            .map(|fila| {
                Ok(Compartido {
                    hash: fila
                        .get("hash")
                        .and_then(Value::as_str)
                        .ok_or("aMule no ha contestado como se esperaba")?
                        .to_ascii_lowercase(),
                    nombre: fila
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    tamano: fila.get("size_bytes").and_then(Value::as_u64).unwrap_or(0),
                    subido_total: fila
                        .get("uploaded_bytes_total")
                        .and_then(Value::as_u64)
                        .unwrap_or(0),
                    velocidad_subida: fila
                        .get("upload_speed_bytes_per_second")
                        .and_then(Value::as_u64)
                        .unwrap_or(0),
                    incompleto: fila
                        .get("incomplete")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                })
            })
            .collect()
    }

    /// Quién pide una que está entre lo compartido. Nada si no está.
    pub(crate) async fn quien_la_pide(&self, hash: &str) -> Result<Option<EnEd2k>> {
        let hash = hash.to_ascii_lowercase();
        let fila = match self.get_json(&format!("api/v1/shared/{hash}")).await {
            Ok(fila) => fila,
            Err(e) if crate::fallos::frase(e.as_ref()).contains("404") => return Ok(None),
            Err(e) => return Err(e),
        };
        let cuantos = |clave| fila.get(clave).and_then(Value::as_u64).unwrap_or(0);
        let gente = |n| u32::try_from(n).unwrap_or(u32::MAX);
        let enviando = cuantos("uploading_client_count");
        Ok(Some(EnEd2k::Compartida {
            pedida: cuantos("request_count_total"),
            enviando: gente(enviando),
            // En la cola cuenta también a los que ya se les envía.
            esperan: gente(cuantos("upload_queue_count").saturating_sub(enviando)),
        }))
    }

    /// Que aMule vuelva a mirar sus carpetas. Si no contesta, lo hará al arrancar.
    pub(crate) async fn recargar_compartidos(&self) {
        let _ = self
            .post_json("api/v1/shared_reload", serde_json::json!({}))
            .await;
    }

    /// Añade una carpeta a los directorios compartidos y recarga la lista.
    pub async fn compartir_carpeta(&self, ruta: &Path, recursivo: bool) -> Result<()> {
        let suya = ruta.to_path_buf();
        tokio::task::spawn_blocking(move || crate::veto::admitir_del_disco(&suya)).await??;
        self.post_json(
            "api/v1/share_directories",
            serde_json::json!({
                "path": ruta.to_string_lossy(),
                "recursive": recursivo,
            }),
        )
        .await?;
        self.recargar_compartidos().await;
        Ok(())
    }

    /// Cómo está la red y qué servidores hay.
    pub async fn red(&self) -> Result<RedEd2k> {
        let conexion = self.conexion().await?;
        let cuerpo = self.get_json(&format!("api/v1/servers?{TODO}")).await?;
        let mut servidores: Vec<Servidor> = cuerpo
            .get("servers")
            .and_then(Value::as_array)
            .ok_or("aMule no ha contestado como se esperaba")?
            .iter()
            .filter_map(|fila| {
                let numero = |clave: &str| fila.get(clave).and_then(Value::as_u64).unwrap_or(0);
                let texto = |clave: &str| {
                    fila.get(clave)
                        .and_then(Value::as_str)
                        .map(|t| t.chars().filter(|c| !c.is_control()).collect::<String>())
                        .unwrap_or_default()
                };
                let direccion = texto("address");
                let nombre = texto("name");
                Some(Servidor {
                    id: fila.get("ecid")?.as_u64()?,
                    nombre: if nombre.trim().is_empty() {
                        direccion.clone()
                    } else {
                        nombre
                    },
                    direccion,
                    usuarios: numero("user_count"),
                    archivos: numero("file_count"),
                })
            })
            .collect();
        servidores.sort_by_key(|s| std::cmp::Reverse(s.usuarios));
        Ok(RedEd2k {
            conexion,
            servidores,
        })
    }

    /// Entra en el servidor de esa dirección.
    pub(crate) async fn conectar_a(&self, direccion: SocketAddrV4) -> Result<()> {
        self.post_json(
            &format!("api/v1/servers/by-address/{direccion}/connect"),
            serde_json::json!({}),
        )
        .await?;
        Ok(())
    }

    /// Entra en el servidor con ese identificador.
    pub(crate) async fn conectar_al(&self, id: u64) -> Result<()> {
        self.post_json(
            &format!("api/v1/servers/{id}/connect"),
            serde_json::json!({}),
        )
        .await?;
        Ok(())
    }

    /// Que aMule vuelva a llamar a los servidores cada medio minuto cuando no contesta ninguno, o que no.
    pub(crate) async fn insistir(&self, si: bool) -> Result<()> {
        self.patch_json(
            "api/v1/preferences",
            serde_json::json!({ "connection": { "reconnect_on_connection_loss": si } }),
        )
        .await?;
        Ok(())
    }

    /// Cuándo se atiende una descarga frente a las demás.
    pub(crate) async fn priorizar(&self, hash: &str, prioridad: Prioridad) -> Result<()> {
        self.patch_json(
            &format!("api/v1/downloads/{}", hash.to_ascii_lowercase()),
            serde_json::json!({ "priority": prioridad.clave() }),
        )
        .await?;
        Ok(())
    }

    /// Lo que la persona dice de un archivo que comparte, aunque sea a trozos.
    pub(crate) async fn opinar(&self, hash: &str, nota: u8, comentario: &str) -> Result<()> {
        let hash = hash.to_ascii_lowercase();
        let dicho = serde_json::json!({ "my_comment": comentario, "my_rating": nota });
        // Lo terminado ya solo está entre lo compartido; lo que baja, entre lo compartido y lo que baja.
        self.patch_json(&format!("api/v1/shared/{hash}"), dicho)
            .await
            .map_err(|e| {
                let motivo = crate::fallos::frase(e.as_ref());
                if motivo.contains("404") || motivo.contains("409") {
                    return "Podrás decirlo cuando compartas algún trozo".into();
                }
                crate::fallos::ajeno("eD2k no ha guardado tu nota", motivo)
            })?;
        Ok(())
    }

    /// Que lo primero y lo último de cada archivo lleguen antes: con eso se empieza a ver un vídeo.
    pub(crate) async fn primero_lo_que_se_ve(&self) -> Result<()> {
        self.patch_json(
            "api/v1/preferences",
            serde_json::json!({ "files": { "prioritize_first_last_chunks": true } }),
        )
        .await?;
        Ok(())
    }

    /// Qué trozos de una descarga están ya comprobados y en qué archivo del disco.
    ///
    /// # Errors
    /// Si aMule no contesta o no dice dónde la guarda.
    pub(crate) async fn a_medias(&self, hash: &str) -> Result<AMedias> {
        let hash = hash.to_ascii_lowercase();
        let cuerpo = self.get_json(&format!("api/v1/downloads/{hash}")).await?;
        AMedias::leer(cuerpo.get("download").unwrap_or(&cuerpo))
            .ok_or_else(|| "aMule no dice dónde la está guardando".into())
    }

    /// Trae gente nueva de Kad por la que empezar.
    pub(crate) async fn renovar_nodos(&self, url: &str) -> Result<()> {
        self.post_json("api/v1/kad/update", serde_json::json!({ "url": url }))
            .await?;
        Ok(())
    }

    /// Quita un servidor de la lista de aMule.
    pub(crate) async fn quitar_servidor(&self, id: u64) -> Result<()> {
        self.ejecutar_con_reintento(
            reqwest::Method::DELETE,
            &format!("api/v1/servers/{id}"),
            None,
        )
        .await?;
        Ok(())
    }

    /// Añade un servidor a la lista de aMule.
    pub(crate) async fn anadir_servidor(&self, direccion: &str) -> Result<()> {
        self.post_json(
            "api/v1/servers",
            serde_json::json!({ "address": direccion }),
        )
        .await?;
        Ok(())
    }

    /// Quita una carpeta de los directorios compartidos y recarga la lista. Que ya no estuviera no es
    /// un fallo.
    pub async fn dejar_de_compartir_carpeta(&self, ruta: &Path) -> Result<()> {
        let codificada = crate::compartir::codificar_url(&ruta.to_string_lossy());
        let fin = self
            .ejecutar_con_reintento(
                reqwest::Method::DELETE,
                &format!("api/v1/share_directories?path={codificada}"),
                None,
            )
            .await;
        if let Err(e) = fin
            && !e.to_string().contains("404")
        {
            return Err(e);
        }
        self.recargar_compartidos().await;
        Ok(())
    }

    /// Detalle de una descarga eD2k con lo que devuelve `amuleapi` 3.2.0.
    ///
    /// Nunca devuelve error por campos ausentes: si algún dato no está, se deja vacío. Si
    /// `GET /api/v1/downloads/{hash}` no está disponible o falla, intenta localizar la descarga en
    /// `GET /api/v1/downloads?status=all`.
    pub async fn detalle(&self, hash: &str) -> Result<Detalle> {
        let hash_min = hash.to_ascii_lowercase();
        let fila = match self.get_json(&format!("api/v1/downloads/{hash_min}")).await {
            Ok(cuerpo) if !cuerpo.is_null() => cuerpo.get("download").cloned().unwrap_or(cuerpo),
            _ => self
                .get_json(&format!("api/v1/downloads?status=all&{TODO}"))
                .await
                .ok()
                .and_then(|cuerpo| {
                    cuerpo
                        .get("downloads")
                        .and_then(Value::as_array)
                        .and_then(|arr| {
                            arr.iter()
                                .find(|item| {
                                    item.get("hash")
                                        .and_then(Value::as_str)
                                        .is_some_and(|h| h.eq_ignore_ascii_case(&hash_min))
                                })
                                .cloned()
                        })
                })
                .unwrap_or(Value::Null),
        };

        let nombre = fila
            .get("name")
            .or_else(|| fila.get("file_name"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let tamano = fila
            .get("size_bytes")
            .or_else(|| fila.get("size"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let bajado = fila
            .get("completed_bytes")
            .or_else(|| fila.get("downloaded_bytes"))
            .and_then(Value::as_u64)
            .unwrap_or_else(|| {
                let pct = fila
                    .get("progress")
                    .and_then(|p| p.get("percent"))
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0);
                (pct.clamp(0.0, 100.0) / 100.0 * tamano as f64) as u64
            });
        let subido = fila
            .get("uploaded_bytes_total")
            .or_else(|| fila.get("uploaded_bytes"))
            .and_then(Value::as_u64);
        let ratio = match subido {
            Some(s) if bajado > 0 => Some(s as f64 / bajado as f64),
            _ => None,
        };

        let mut pares = extraer_pares_amule(&fila);
        if pares.is_empty()
            && let Ok(cuerpo) = self
                .get_json(&format!("api/v1/downloads/{hash_min}/clients?{TODO}"))
                .await
        {
            pares = extraer_pares_amule(&cuerpo);
        }
        // Lo terminado ya no está entre lo que baja: lo que se dijo de él, entre lo compartido.
        let mia = match mia(&fila) {
            None => self
                .get_json(&format!("api/v1/shared/{hash_min}"))
                .await
                .ok()
                .and_then(|c| mia(c.get("shared").unwrap_or(&c))),
            dicha => dicha,
        };
        let enlace = if !hash_min.is_empty() && (!nombre.is_empty() || tamano > 0) {
            construir_enlace_ed2k(&nombre, tamano, &hash_min)
        } else {
            String::new()
        };
        let archivos = if !nombre.is_empty() || tamano > 0 {
            vec![Archivo {
                indice: 0,
                ruta: std::path::PathBuf::from(&nombre),
                tamano,
                bajado,
                elegido: true,
                prioritario: false,
                recuperable: None,
            }]
        } else {
            Vec::new()
        };

        Ok(Detalle {
            archivos,
            pares,
            rastreadores: Vec::new(),
            magnet: enlace,
            ratio,
            tira: tira(&fila),
            prioridad: fila.get("priority").and_then(Value::as_str).and_then(|p| {
                let sola = fila.get("priority_auto").and_then(Value::as_bool);
                Prioridad::de(p, sola.unwrap_or_default())
            }),
            mia,
            ..Detalle::default()
        })
    }

    /// Con qué nombres se comparte un archivo y qué opinan de él, que es como se reconocen los
    /// falsos en esta red. Pregunta además a Kad, que tarda: lo que conteste sale en la siguiente
    /// llamada. Lo que no se pueda saber queda vacío.
    pub async fn que_dicen(&self, hash: &str) -> (Vec<(String, u64)>, Vec<Opinion>) {
        let hash = hash.to_ascii_lowercase();
        let toca = {
            let mut preguntados = self.preguntados.lock().await;
            preguntados.retain(|_, cuando| cuando.elapsed() < REPETIR_OPINIONES);
            let toca = !preguntados.contains_key(&hash);
            if toca {
                preguntados.insert(hash.clone(), Instant::now());
            }
            toca
        };
        let ruta = format!("api/v1/downloads/{hash}/comments");
        if toca {
            let _ = self.post_json(&ruta, serde_json::json!({})).await;
        }
        let limpio = |v: Option<&Value>| -> String {
            v.and_then(Value::as_str)
                .unwrap_or_default()
                .chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .take(MAX_TEXTO_AJENO)
                .collect::<String>()
                .trim()
                .to_owned()
        };
        let lista = |cuerpo: Result<Value>, campo: &str| -> Vec<Value> {
            cuerpo
                .ok()
                .and_then(|c| c.get(campo).and_then(Value::as_array).cloned())
                .unwrap_or_default()
        };
        let nombres = self
            .get_json(&format!("api/v1/downloads/{hash}/filenames"))
            .await;
        let mut nombres: Vec<(String, u64)> = lista(nombres, "filenames")
            .iter()
            .map(|n| {
                (
                    limpio(n.get("filename")),
                    n.get("source_count").and_then(Value::as_u64).unwrap_or(0),
                )
            })
            .filter(|(nombre, _)| !nombre.is_empty())
            .collect();
        nombres.sort_by_key(|(_, cuantos)| std::cmp::Reverse(*cuantos));
        let opiniones = lista(self.get_json(&ruta).await, "comments")
            .iter()
            .map(|c| Opinion {
                nota: c
                    .get("rating")
                    .and_then(Value::as_u64)
                    .and_then(|n| u8::try_from(n).ok())
                    .filter(|n| (1..=5).contains(n)),
                texto: limpio(c.get("comment")),
            })
            .filter(|o| o.nota.is_some() || !o.texto.is_empty())
            .collect();
        (nombres, opiniones)
    }

    /// La categoría de aMule que guarda en `carpeta`, que ya existe y va sin enlaces. Si no la hay, se crea.
    pub(crate) async fn categoria_en(&self, carpeta: &Path, nombre: &str) -> Result<u64> {
        if let Some(indice) = self.categoria_de(carpeta).await? {
            return Ok(indice);
        }
        self.post_json(
            "api/v1/categories",
            serde_json::json!({ "name": nombre, "save_path": carpeta.to_string_lossy() }),
        )
        .await?;
        // No contesta con el número, y tarda un momento en salir en la lista.
        for _ in 0..20 {
            if let Some(indice) = self.categoria_de(carpeta).await? {
                return Ok(indice);
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        Err("aMule no ha querido guardar en esa carpeta".into())
    }

    async fn categoria_de(&self, carpeta: &Path) -> Result<Option<u64>> {
        let todas = self.categorias().await?;
        Ok(todas
            .into_iter()
            .find(|(_, c)| c == carpeta)
            .map(|(n, _)| n))
    }

    /// Las categorías, por su número, con la carpeta en la que guarda cada una.
    pub(crate) async fn categorias(&self) -> Result<Vec<(u64, PathBuf)>> {
        let cuerpo = self.get_json(&format!("api/v1/categories?{TODO}")).await?;
        let todas = cuerpo
            .get("categories")
            .and_then(Value::as_array)
            .ok_or("aMule no ha contestado como se esperaba")?;
        let una = |c: &Value| {
            let carpeta = c.get("save_path")?.as_str()?;
            Some((c.get("index")?.as_u64()?, carpeta.into()))
        };
        Ok(todas.iter().filter_map(una).collect())
    }

    /// Alta de un enlace ed2k en la cola de transferencias. `categoria` dice dónde acaba: la 0, en la
    /// carpeta general.
    pub async fn agregar(&self, enlace: &str, categoria: u64) -> Result<Ed2kLink> {
        let link = Ed2kLink::parse(enlace)?;
        crate::veto::admitir_enlace(enlace, Some(&link.nombre))?;
        let cuerpo = self
            .post_json(
                "api/v1/downloads",
                serde_json::json!({ "links": [enlace], "category_index": categoria }),
            )
            .await?;
        let resultados = cuerpo
            .get("results")
            .and_then(Value::as_array)
            .ok_or("aMule no ha contestado como se esperaba")?;
        let primero = resultados
            .first()
            .ok_or("aMule no ha contestado como se esperaba")?;
        if primero.get("ok").and_then(Value::as_bool) == Some(false) {
            let mensaje = primero
                .get("error")
                .and_then(|error| error.get("message"))
                .and_then(Value::as_str)
                .unwrap_or("rechazado");
            return Err(crate::fallos::ajeno(
                "aMule no ha aceptado ese enlace",
                mensaje,
            ));
        }
        Ok(link)
    }

    /// Pausa una descarga (`action: pause`).
    pub async fn pausar(&self, hash: &str) -> Result<()> {
        self.accion(hash, "pause").await
    }

    /// Ajusta los límites globales de bajada y subida en `amuleapi` (`PATCH /api/v1/preferences`).
    ///
    /// Las unidades de aMule 3.2.0 son KiB/s (`0` = sin límite). Todo límite no nulo se redondea
    /// hacia arriba a al menos `1 KiB/s` para no desactivar el tope por accidente.
    pub async fn fijar_limites(
        &self,
        bajada: Option<std::num::NonZeroU32>,
        subida: Option<std::num::NonZeroU32>,
    ) -> Result<()> {
        let kib = [bajada, subida].map(crate::amuled::bps_a_kib_amule);
        let [down_kib, up_kib] = kib;
        self.patch_json(
            "api/v1/preferences",
            serde_json::json!({
                "connection": {
                    "max_download_kibibytes_per_second": down_kib,
                    "max_upload_kibibytes_per_second": up_kib,
                }
            }),
        )
        .await?;
        *self.limites.lock().unwrap_or_else(PoisonError::into_inner) = Some((kib, Instant::now()));
        Ok(())
    }

    /// Los mismos, para pedirlos en cada vuelta: si ya los tiene no se le dice nada. De vez en cuando sí, por si se ha
    /// vuelto a abrir.
    pub(crate) async fn mantener_limites(
        &self,
        bajada: Option<std::num::NonZeroU32>,
        subida: Option<std::num::NonZeroU32>,
    ) -> Result<()> {
        const REPASO: Duration = Duration::from_secs(60);
        let kib = [bajada, subida].map(crate::amuled::bps_a_kib_amule);
        let dichos = *self.limites.lock().unwrap_or_else(PoisonError::into_inner);
        if dichos.is_some_and(|(suyos, cuando)| suyos == kib && cuando.elapsed() < REPASO) {
            return Ok(());
        }
        self.fijar_limites(bajada, subida).await
    }

    /// Vuelve a leer `ipfilter.dat` (`POST /api/v1/ipfilter/reload`). Contesta al momento y sin cuerpo;
    /// aMule sigue con la lista anterior hasta tener lista la nueva.
    pub async fn recargar_filtro(&self) -> Result<()> {
        self.ejecutar_con_reintento(reqwest::Method::POST, "api/v1/ipfilter/reload", None)
            .await?;
        Ok(())
    }

    /// Reanuda una descarga (`action: resume`).
    pub async fn retomar(&self, hash: &str) -> Result<()> {
        self.accion(hash, "resume").await
    }

    /// Cancela una descarga activa y borra sus datos; una terminada solo sale de la lista.
    pub async fn quitar(&self, hash: &str) -> Result<()> {
        let mut reintento_hecho = false;
        loop {
            let token = self.token_actual().await?;
            let respuesta = self
                .http
                .delete(self.url(&format!("api/v1/downloads/{hash}")))
                .bearer_opt(&token)
                .send()
                .await?;
            let estado = respuesta.status();
            if estado == StatusCode::UNAUTHORIZED && !reintento_hecho && self.puede_renovar().await
            {
                reintento_hecho = true;
                self.invalidar_token().await;
                self.login().await?;
                continue;
            }
            if estado.as_u16() == 204 || estado.as_u16() == 200 {
                return Ok(());
            }
            if estado == StatusCode::CONFLICT {
                // Ya había terminado: se quita de la lista y el archivo se queda.
                self.post_json(
                    "api/v1/downloads_clear_completed",
                    serde_json::json!({ "hash": hash }),
                )
                .await?;
                return Ok(());
            }
            return Err(format!("aMule respondió con un error {}", estado.as_u16()).into());
        }
    }

    async fn accion(&self, hash: &str, accion: &str) -> Result<()> {
        self.patch_json(
            &format!("api/v1/downloads/{hash}"),
            serde_json::json!({ "action": accion }),
        )
        .await?;
        Ok(())
    }

    fn url(&self, ruta: &str) -> String {
        format!("{}/{}", self.base_url, ruta)
    }

    async fn puede_renovar(&self) -> bool {
        self.auth.lock().await.clave.is_some()
    }

    async fn invalidar_token(&self) {
        self.auth.lock().await.token = None;
    }

    async fn ejecutar_con_reintento(
        &self,
        metodo: reqwest::Method,
        ruta: &str,
        cuerpo: Option<&Value>,
    ) -> Result<Value> {
        let mut reintento_hecho = false;
        loop {
            let token = self.token_actual().await?;
            let mut peticion = self
                .http
                .request(metodo.clone(), self.url(ruta))
                .bearer_opt(&token);
            if let Some(json) = cuerpo {
                peticion = peticion.json(json);
            }
            let respuesta = peticion.send().await?;
            if respuesta.status() == StatusCode::UNAUTHORIZED
                && !reintento_hecho
                && self.puede_renovar().await
            {
                reintento_hecho = true;
                self.invalidar_token().await;
                self.login().await?;
                continue;
            }
            return leer_json(respuesta).await;
        }
    }

    async fn get_json(&self, ruta: &str) -> Result<Value> {
        self.ejecutar_con_reintento(reqwest::Method::GET, ruta, None)
            .await
    }

    async fn post_json(&self, ruta: &str, cuerpo: Value) -> Result<Value> {
        self.ejecutar_con_reintento(reqwest::Method::POST, ruta, Some(&cuerpo))
            .await
    }

    async fn patch_json(&self, ruta: &str, cuerpo: Value) -> Result<Value> {
        self.ejecutar_con_reintento(reqwest::Method::PATCH, ruta, Some(&cuerpo))
            .await
    }
}

/// Lo que la persona ha dicho de un archivo.
fn mia(fila: &Value) -> Option<(u8, String)> {
    let nota = fila.get("my_rating").and_then(Value::as_u64)?;
    let dicho = fila.get("my_comment").and_then(Value::as_str);
    Some((nota.min(5) as u8, dicho.unwrap_or_default().to_owned()))
}

/// Qué trozos hay y cuántos de los demás tienen cada uno.
fn tira(fila: &Value) -> Vec<Tramo> {
    let Some(partes) = fila.pointer("/progress/parts").and_then(Value::as_array) else {
        return Vec::new();
    };
    detalle::resumir(partes.len(), |i| {
        let esta = partes[i].get("state").and_then(Value::as_str) == Some("complete");
        let tienen = partes[i].get("sources").and_then(Value::as_u64);
        (
            f32::from(u8::from(esta)),
            tienen.map(|n| u32::try_from(n).unwrap_or(u32::MAX)),
        )
    })
}

/// Lo que mide cada trozo de eD2k. Se comprueban enteros, y hasta entonces no se sabe si valen.
const TROZO: u64 = 9_728_000;

/// Una descarga de aMule tal como está en el disco.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AMedias {
    pub(crate) ruta: std::path::PathBuf,
    pub(crate) nombre: String,
    pub(crate) tamano: u64,
    trozos: Vec<bool>,
}

impl AMedias {
    fn leer(fila: &Value) -> Option<Self> {
        let texto = |campo: &str| fila.get(campo).and_then(Value::as_str);
        let nombre = texto("name")?;
        let tamano = fila.get("size_bytes").and_then(Value::as_u64)?;
        // Al terminar deja de haber un `.part`, y está con su nombre en su carpeta.
        let parcial = texto("part_file_name");
        let archivo = parcial.unwrap_or(nombre);
        let suelto = Path::new(archivo).file_name()?;
        if suelto != archivo || parcial.is_some_and(|p| !p.ends_with(".part")) {
            return None;
        }
        let suelto = suelto.to_owned();
        let trozos = match (parcial, fila.pointer("/progress/parts")) {
            (None, _) => vec![true; usize::try_from(tamano.div_ceil(TROZO)).ok()?],
            (Some(_), partes) => partes?
                .as_array()?
                .iter()
                .map(|p| p.get("state").and_then(Value::as_str) == Some("complete"))
                .collect(),
        };
        let carpeta = Path::new(texto("directory")?);
        carpeta.is_absolute().then(|| Self {
            ruta: carpeta.join(suelto),
            nombre: nombre.to_owned(),
            tamano,
            trozos,
        })
    }

    /// Hasta qué byte se puede leer sin saltos desde `desde`.
    pub(crate) fn hasta(&self, desde: u64) -> u64 {
        let primero = desde / TROZO;
        let seguidos = usize::try_from(primero)
            .ok()
            .and_then(|n| self.trozos.get(n..))
            .map_or(0, |t| t.iter().take_while(|t| **t).count());
        if seguidos == 0 {
            return desde;
        }
        ((primero + seguidos as u64) * TROZO).min(self.tamano)
    }
}

/// Construye un enlace `ed2k://|file|nombre|tamaño|HASH|/` canónico.
pub(crate) fn construir_enlace_ed2k(nombre: &str, tamano: u64, hash: &str) -> String {
    let nombre_enlace = nombre.replace('%', "%25").replace('|', "%7C");
    let hash_mayus = hash.to_ascii_uppercase();
    format!("ed2k://|file|{nombre_enlace}|{tamano}|{hash_mayus}|/")
}

/// `ip:puerto` de lo que alguien pega: la dirección tal cual o un enlace `ed2k://|server|ip|puerto|/`.
/// Solo direcciones públicas: un servidor eD2k no está en la red de casa.
pub fn direccion_de_servidor(texto: &str) -> Option<String> {
    let texto = texto.trim();
    let (ip, puerto) = match texto.strip_prefix("ed2k://|server|") {
        Some(resto) => {
            let mut partes = resto.split('|');
            (partes.next()?, partes.next()?)
        }
        None => texto.rsplit_once(':')?,
    };
    let ip: std::net::Ipv4Addr = ip.trim().parse().ok()?;
    let puerto: u16 = puerto.trim().parse().ok().filter(|p| *p > 0)?;
    let publica = !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_multicast()
        || ip.is_broadcast());
    publica.then(|| format!("{ip}:{puerto}"))
}

fn extraer_pares_amule(fila: &Value) -> Vec<Par> {
    let candidatas = fila
        .get("clients")
        .and_then(Value::as_array)
        .or_else(|| fila.get("peers").and_then(Value::as_array))
        .or_else(|| fila.get("sources").and_then(Value::as_array))
        .or_else(|| {
            fila.get("sources")
                .and_then(|s| s.get("clients").or_else(|| s.get("list")))
                .and_then(Value::as_array)
        });
    let Some(lista) = candidatas else {
        return Vec::new();
    };
    lista
        .iter()
        .filter_map(|item| {
            let direccion = item
                .get("address")
                .and_then(Value::as_str)
                .map(String::from)
                .or_else(|| {
                    let ip = item.get("ip").and_then(Value::as_str)?;
                    match item.get("port").and_then(Value::as_u64) {
                        Some(puerto) => Some(format!("{ip}:{puerto}")),
                        None => Some(ip.to_string()),
                    }
                })
                .or_else(|| {
                    item.get("user_name")
                        .and_then(Value::as_str)
                        .map(String::from)
                })
                .or_else(|| item.get("name").and_then(Value::as_str).map(String::from))
                .filter(|d| !d.is_empty())?;
            let cliente = item
                .get("client_software")
                .or_else(|| item.get("software"))
                .or_else(|| item.get("client"))
                .or_else(|| item.get("user_name"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(String::from);
            let bajada = item
                .get("download_speed_bytes_per_second")
                .and_then(Value::as_u64);
            let subida = item
                .get("upload_speed_bytes_per_second")
                .and_then(Value::as_u64);
            let progreso = item
                .get("part_progress_percent")
                .or_else(|| item.get("progress"))
                .and_then(|v| {
                    v.as_f64()
                        .or_else(|| v.get("percent").and_then(Value::as_f64))
                })
                .map(|p| {
                    let norm = if p > 1.0 { p / 100.0 } else { p };
                    norm.clamp(0.0, 1.0)
                });
            Some(Par {
                direccion,
                cliente,
                bajada,
                subida,
                // aMule da la velocidad, no lo que lleva.
                bajado: None,
                subido: None,
                progreso,
                presentado: false,
            })
        })
        .collect()
}

fn parsear_resultado(fila: &Value) -> Option<Visto> {
    let numero = |ruta: &str| fila.pointer(ruta).and_then(Value::as_u64).unwrap_or(0);
    let limpio = |t: &str| -> String {
        t.chars()
            .filter(|c| !c.is_control())
            .take(MAX_TEXTO_AJENO)
            .collect()
    };
    let hash = fila.get("hash")?.as_str()?.to_ascii_lowercase();
    let nombre = limpio(fila.get("name").and_then(Value::as_str).unwrap_or_default());
    if hash.is_empty() || nombre.trim().is_empty() {
        return None;
    }
    Some(Visto {
        hash,
        nombre,
        tamano: numero("/size_bytes"),
        fuentes: numero("/sources/total"),
        completas: numero("/sources/complete"),
        nota: u8::try_from(numero("/rating")).unwrap_or(0).min(5),
        otros_nombres: fila
            .get("alternate_names")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|n| {
                let gente = n.pointer("/sources/total").and_then(Value::as_u64);
                Some((limpio(n.get("name")?.as_str()?), gente.unwrap_or(0)))
            })
            .collect(),
    })
}

/// aMule manda algunos mensajes codificados dos veces: «bÃºsqueda».
fn enderezar(texto: &str) -> String {
    let bytes: Option<Vec<u8>> = texto.chars().map(|c| u8::try_from(c).ok()).collect();
    bytes
        .and_then(|b| String::from_utf8(b).ok())
        .unwrap_or_else(|| texto.to_owned())
}

/// Lee el cuerpo JSON: 2xx → cuerpo; si no, el error, que viene en `{"error":{"code","message"}}`.
async fn leer_json(respuesta: reqwest::Response) -> Result<Value> {
    let exito = respuesta.status().is_success();
    let estado = respuesta.status().as_u16();
    let texto = respuesta.text().await?;
    if exito && texto.trim().is_empty() {
        return Ok(Value::Null);
    }
    let cuerpo: Value = serde_json::from_str(&texto).unwrap_or(Value::Null);
    if exito {
        return Ok(cuerpo);
    }
    // Que no tenga algo es una respuesta: quien pregunta sabe qué hacer, y puede preguntar cada poco.
    if estado == StatusCode::NOT_FOUND.as_u16() {
        return Err(format!("{RECHAZO} {estado}").into());
    }
    let motivo = motivo_del_fallo(&cuerpo);
    if kad::es_ocupada(&motivo) {
        return Err(kad::OCUPADA.into());
    }
    Err(crate::fallos::ajeno(&format!("{RECHAZO} {estado}"), motivo))
}

fn motivo_del_fallo(cuerpo: &Value) -> String {
    let dice = |clave: &str| cuerpo.get("error")?.get(clave)?.as_str();
    format!(
        "[{}] {}",
        dice("code").unwrap_or("error"),
        dice("message").map_or_else(|| "sin mensaje".to_owned(), enderezar)
    )
}

trait BearerOpt {
    fn bearer_opt(self, token: &Option<String>) -> Self;
}

impl BearerOpt for reqwest::RequestBuilder {
    fn bearer_opt(self, token: &Option<String>) -> Self {
        match token {
            Some(token) => self.header("Authorization", format!("Bearer {token}")),
            None => self,
        }
    }
}

/// Lo que aMule dice de una descarga, además de lo que dicen los demás motores.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct DeEd2k {
    /// Qué hace cuando no está bajando, o qué le pasa.
    pub fase: Option<FaseEd2k>,
    /// Cuántos la están enviando ahora. Los demás que la tienen aún no.
    pub enviando: Option<u32>,
}

/// Lo que hace aMule con una descarga cuando no la está bajando.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FaseEd2k {
    /// Repasa lo que ya tiene en el disco.
    Comprobando,
    /// Le hace sitio en el disco.
    HaciendoSitio,
    /// La lleva a su carpeta.
    Terminando,
    /// Se ha parado porque el disco está lleno.
    SinEspacio,
    /// No puede leer o escribir sus partes.
    Averiada,
    /// Se ha parado y no dice por qué.
    SinDecir,
}

fn fase_de(status: &str) -> Option<FaseEd2k> {
    match status {
        // «waiting» es esperar turno para comprobarse, no esperar a que alguien la envíe.
        "hashing" | "waiting" => Some(FaseEd2k::Comprobando),
        "allocating" => Some(FaseEd2k::HaciendoSitio),
        "completing" => Some(FaseEd2k::Terminando),
        "insufficient_disk" => Some(FaseEd2k::SinEspacio),
        "erroneous" => Some(FaseEd2k::Averiada),
        "downloading" | "paused" | "stopped" | "completed" => None,
        _ => Some(FaseEd2k::SinDecir),
    }
}

fn estado_de(status: &str) -> EstadoDescarga {
    match status {
        "downloading" | "waiting" | "hashing" | "allocating" | "completing" => {
            EstadoDescarga::Descargando
        }
        "paused" | "stopped" => EstadoDescarga::Pausada,
        "completed" => EstadoDescarga::Completada,
        "erroneous" | "insufficient_disk" | "unknown" => EstadoDescarga::Error,
        _ => EstadoDescarga::Error,
    }
}

impl Ed2kLink {
    /// Parsea `ed2k://|file|nombre|tamaño|HASH|/` (nombre, tamaño y hash MD4).
    pub fn parse(enlace: &str) -> Result<Self> {
        let resto = enlace
            .strip_prefix("ed2k://")
            .ok_or("enlace ed2k no empieza con ed2k://")?;
        let mut partes = resto.split('|');
        let _cabecera = partes.next();
        let tipo = partes.next().ok_or("Ese enlace eD2k está incompleto")?;
        if tipo != "file" {
            return Err(format!(
                "Ese enlace eD2k es de «{tipo}»: solo se pueden descargar archivos"
            )
            .into());
        }
        let nombre = partes
            .next()
            .ok_or("Ese enlace eD2k no dice el nombre del archivo")?;
        let tamano = partes
            .next()
            .and_then(|texto| texto.parse::<u64>().ok())
            .ok_or("Ese enlace eD2k no dice cuánto pesa el archivo")?;
        let hash = partes
            .next()
            .ok_or("Ese enlace eD2k está incompleto")?
            .to_ascii_lowercase();
        if hash.len() != 32 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Ese enlace eD2k está incompleto".into());
        }
        // El nombre viene codificado, y una barra escrita así no abre otra carpeta.
        let nombre = undaload_sources::magnet::decodificar(nombre).replace(['/', '\0'], "_");
        Ok(Self {
            hash,
            nombre,
            tamano,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Mutex as StdMutex;

    /// Servidor de pruebas con respuestas HTTP `(status, body)`.
    struct Stub {
        puerto: u16,
        pendientes: Arc<StdMutex<std::collections::VecDeque<(u16, String)>>>,
        peticiones: Arc<StdMutex<Vec<String>>>,
    }

    fn iniciar_con_estados(pendientes: Vec<(u16, &str)>) -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let puerto = listener.local_addr().expect("addr").port();
        let stub = Stub {
            puerto,
            pendientes: Arc::new(StdMutex::new(
                pendientes
                    .into_iter()
                    .map(|(s, b)| (s, b.to_string()))
                    .collect(),
            )),
            peticiones: Arc::new(StdMutex::new(Vec::new())),
        };
        let col = stub.pendientes.clone();
        let pedidos = stub.peticiones.clone();
        std::thread::spawn(move || {
            for flujo in listener.incoming() {
                let mut flujo = match flujo {
                    Ok(flujo) => flujo,
                    Err(_) => continue,
                };
                let Some(texto) = leer_peticion(&mut flujo) else {
                    continue;
                };
                pedidos.lock().expect("lock").push(texto);
                let mut col = col.lock().expect("lock");
                if let Some((status, cuerpo)) = col.pop_front() {
                    let razon = match status {
                        200 => "OK",
                        202 => "Accepted",
                        204 => "No Content",
                        401 => "Unauthorized",
                        _ => "Error",
                    };
                    let _ = write!(
                        &mut flujo,
                        "HTTP/1.1 {status} {razon}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",
                        cuerpo.len()
                    );
                } else {
                    let _ = write!(
                        &mut flujo,
                        "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    );
                }
                let _ = flujo.flush();
            }
        });
        stub
    }

    fn iniciar(pendientes: Vec<&str>) -> Stub {
        iniciar_con_estados(pendientes.into_iter().map(|b| (200, b)).collect())
    }

    fn peticion(stub: &Stub, indice: usize) -> String {
        stub.peticiones.lock().expect("lock")[indice].clone()
    }

    fn leer_peticion(flujo: &mut std::net::TcpStream) -> Option<String> {
        let mut buffer = Vec::new();
        let mut trozo = [0u8; 4096];
        loop {
            let leidos = flujo.read(&mut trozo).unwrap_or(0);
            if leidos == 0 {
                if buffer.is_empty() {
                    return None;
                }
                break;
            }
            buffer.extend_from_slice(&trozo[..leidos]);
            let Some(fin) = buffer.windows(4).position(|v| v == b"\r\n\r\n") else {
                continue;
            };
            match content_length(&buffer[..fin]) {
                Some(long) if buffer.len() >= fin + 4 + long => break,
                None => break,
                _ => continue,
            }
        }
        Some(String::from_utf8_lossy(&buffer).into_owned())
    }

    fn content_length(cabeceras: &[u8]) -> Option<usize> {
        let texto = String::from_utf8_lossy(cabeceras);
        for linea in texto.lines() {
            if let Some((nombre, valor)) = linea.split_once(':')
                && nombre.trim().eq_ignore_ascii_case("content-length")
            {
                return valor.trim().parse().ok();
            }
        }
        None
    }

    const LISTADO: &str = r#"{
        "downloads": [
            {
                "hash": "8b54a3c20fae9e4b9f7e0c2c8c01b6b1",
                "name": "ubuntu-26.04-desktop-amd64.iso",
                "size_bytes": 3825205248,
                "completed_bytes": 1142000000,
                "speed_bytes_per_second": 2500000,
                "status": "downloading",
                "sources": { "total": 14, "transferring": 3 },
                "progress": { "percent": 29.85 }
            },
            {
                "hash": "0a1b2c3d4e5f60718293a4b5c6d7e8f9",
                "name": "archivo-completo.bin",
                "size_bytes": 1024,
                "completed_bytes": 1024,
                "speed_bytes_per_second": 0,
                "status": "completed",
                "progress": { "percent": 100 }
            }
        ]
    }"#;

    #[tokio::test]
    async fn listar_mapea_velocidad_y_restante() {
        let stub = iniciar(vec![LISTADO]);
        let cliente = AmlueapiClient::nueva(&format!("http://127.0.0.1:{}", stub.puerto));
        let lista = cliente.listar().await.expect("listar");
        assert_eq!(lista.len(), 2);
        assert_eq!(lista[0].velocidad, Some(2_500_000));
        assert_eq!(lista[0].pares, Some(14));
        assert_eq!(lista[0].subida, None);
        assert_eq!(lista[0].subido, None);
        assert_eq!(
            lista[0].restante,
            Some((3_825_205_248 - 1_142_000_000) / 2_500_000)
        );
        assert_eq!(lista[1].estado, EstadoDescarga::Completada);
        assert_eq!(lista[1].restante, None);
    }

    #[tokio::test]
    async fn login_y_renovacion_unica_ante_401() {
        let stub = iniciar_con_estados(vec![
            (200, r#"{"token":"tok-1","role":"admin"}"#),
            (401, r#"{"code":"unauthorized","message":"expired"}"#),
            (200, r#"{"token":"tok-2","role":"admin"}"#),
            (200, LISTADO),
        ]);
        let cliente = AmlueapiClient::nueva_con_clave(
            &format!("http://127.0.0.1:{}", stub.puerto),
            "clave-secreta",
        );
        let lista = cliente.listar().await.expect("listar tras renovar");
        assert_eq!(lista.len(), 2);
        assert!(peticion(&stub, 0).contains("POST /api/v1/auth/login?include_token=true"));
        assert!(peticion(&stub, 1).contains("Bearer tok-1"));
        assert!(peticion(&stub, 2).contains("POST /api/v1/auth/login?include_token=true"));
        assert!(peticion(&stub, 3).contains("Bearer tok-2"));
    }

    #[tokio::test]
    async fn segundo_401_no_reintenta_en_bucle() {
        let stub = iniciar_con_estados(vec![
            (200, r#"{"token":"tok-1"}"#),
            (401, r#"{"code":"unauthorized","message":"bad"}"#),
            (200, r#"{"token":"tok-2"}"#),
            (401, r#"{"code":"unauthorized","message":"still bad"}"#),
        ]);
        let cliente =
            AmlueapiClient::nueva_con_clave(&format!("http://127.0.0.1:{}", stub.puerto), "pw");
        let err = cliente
            .listar()
            .await
            .expect_err("debe fallar tras 1 renovación");
        assert!(err.to_string().contains("401"));
        assert_eq!(stub.peticiones.lock().expect("lock").len(), 4);
    }

    #[tokio::test]
    async fn cinco_fallos_de_login_bloquean_localmente() {
        let stub = iniciar_con_estados(vec![
            (401, r#"{"code":"bad_creds"}"#),
            (401, r#"{"code":"bad_creds"}"#),
            (401, r#"{"code":"bad_creds"}"#),
            (401, r#"{"code":"bad_creds"}"#),
            (401, r#"{"code":"bad_creds"}"#),
        ]);
        let cliente =
            AmlueapiClient::nueva_con_clave(&format!("http://127.0.0.1:{}", stub.puerto), "mal");
        for _ in 0..5 {
            assert!(cliente.login().await.is_err());
        }
        // El sexto intento no debe ni contactar con el servidor.
        let err = cliente.login().await.expect_err("bloqueado");
        assert!(err.to_string().contains("pausada"));
        assert_eq!(stub.peticiones.lock().expect("lock").len(), 5);
    }

    #[tokio::test]
    async fn conexion_distingue_id_baja_y_alta() {
        let stub = iniciar(vec![
            r#"{"ed2k":{"state":"connected","high_id":false,"user_id":1234,"public_ip":null,"server_name":"S1"},"kad":{"state":"connected","firewalled_tcp":true}}"#,
            r#"{"state":"connected","firewalled_tcp":true,"firewalled_udp":true,"public_ip":"0.0.0.0"}"#,
            r#"{"ed2k":{"state":"connected","high_id":true,"user_id":1234567890,"public_ip":"203.0.113.5","server_name":"S1"},"kad":{"state":"connected","firewalled_tcp":false}}"#,
            r#"{"state":"connected","firewalled_tcp":false,"firewalled_udp":false,"public_ip":"203.0.113.5"}"#,
        ]);
        let cliente = AmlueapiClient::nueva(&format!("http://127.0.0.1:{}", stub.puerto));
        let baja = cliente.conexion().await.expect("baja");
        assert_eq!(baja.ed2k, Some(Id::Baja));
        assert_eq!(baja.kad, Some(Kad::Cortafuegos));
        assert_eq!(baja.ip_publica, None);

        let alta = cliente.conexion().await.expect("alta");
        assert_eq!(alta.ed2k, Some(Id::Alta));
        assert_eq!(alta.kad, Some(Kad::Abierto));
        assert_eq!(alta.ip_publica.as_deref(), Some("203.0.113.5"));
    }

    #[test]
    fn los_mensajes_de_amule_se_leen_con_sus_tildes() {
        assert_eq!(enderezar("la bÃºsqueda ya estÃ¡"), "la búsqueda ya está");
        assert_eq!(enderezar("la búsqueda ya está"), "la búsqueda ya está");
        assert_eq!(enderezar("sin más — «así»"), "sin más — «así»");
    }

    #[tokio::test]
    async fn repetir_una_busqueda_en_kad_espera_a_que_se_cierre_la_anterior() {
        const NO: &str = r#"{"error":{"code":"amuled_rejected","message":"ya estÃ¡"}}"#;
        let stub = iniciar_con_estados(vec![
            (409, NO),
            (409, NO),
            (202, r#"{"search_id":7,"state":"running"}"#),
            (200, r#"{"results":[],"progress":{"state":"finished"}}"#),
            (204, ""),
        ]);
        let cliente =
            AmlueapiClient::nueva_con_token(&format!("http://127.0.0.1:{}", stub.puerto), "tok");
        let suya = kad::Forma {
            palabra: "belle".into(),
            texto: "belle".into(),
        };
        let cuantos = cliente
            .buscar_en_kad(&[suya], None, |_| {})
            .await
            .expect("a la tercera");
        assert_eq!(cuantos, 0);
    }

    #[tokio::test]
    async fn buscar_entrega_lo_que_llega_y_borra_la_busqueda_al_terminar() {
        let stub = iniciar_con_estados(vec![
            (202, r#"{"search_id":7,"state":"running"}"#),
            (
                200,
                r#"{"results":[{"hash":"AABB","name":"ubuntu.iso","size_bytes":100,"sources":{"total":10,"complete":5}}],"progress":{"state":"running"}}"#,
            ),
            (
                200,
                r#"{"results":[{"hash":"aabb","name":"ubuntu.iso","size_bytes":100,"rating":1,"sources":{"total":20,"complete":8},"alternate_names":[{"name":"Ubuntu 24.iso","sources":{"total":3}}]},{"hash":"ccdd","name":"debian.iso","size_bytes":200,"sources":{"total":3,"complete":1}},{"hash":"ee","name":""}],"progress":{"state":"finished"}}"#,
            ),
            (204, ""),
        ]);
        let cliente =
            AmlueapiClient::nueva_con_token(&format!("http://127.0.0.1:{}", stub.puerto), "tok");
        let mut vistas = Vec::new();
        let cuantos = cliente
            .buscar_en(Donde::Kad, "ubuntu", Some(Tipo::Disco), |v| vistas.push(v))
            .await
            .expect("buscar");
        assert_eq!((cuantos, vistas.len(), vistas[0].len()), (2, 2, 1));
        let ubuntu = &vistas[1][0];
        assert_eq!(
            (ubuntu.hash.as_str(), ubuntu.fuentes, ubuntu.nota),
            ("aabb", 20, 1)
        );
        assert_eq!(ubuntu.otros_nombres, [("Ubuntu 24.iso".to_owned(), 3)]);
        let pedida = peticion(&stub, 0);
        assert!(
            pedida.contains(r#""type":"kad""#) && pedida.contains(r#""file_type":"disc_image""#)
        );
        // Se borra aparte, sin hacer esperar.
        for _ in 0..50 {
            if stub.peticiones.lock().expect("lock").len() == 4 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(peticion(&stub, 3).contains("DELETE /api/v1/search/7"));
    }

    #[tokio::test]
    async fn a_un_ajeno_en_el_puerto_no_se_le_da_la_clave() {
        let stub = iniciar(vec![r#"{"token":"t"}"#]);
        let url = format!("http://127.0.0.1:{}", stub.puerto);
        let mut hijo = std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .expect("hijo");
        let ajeno = AmlueapiClient::del_nuestro(&url, "secreta", hijo.id());
        let error = ajeno.login().await.expect_err("no es el nuestro");
        assert_eq!(error.to_string(), PUERTO_AJENO);
        assert!(ajeno.conectar("ed2k").await.is_err());
        assert!(
            stub.peticiones.lock().expect("lock").is_empty(),
            "ni la clave ni nada"
        );
        hijo.kill().expect("se cierra");
        hijo.wait().expect("acaba");
        let nuestro = AmlueapiClient::del_nuestro(&url, "secreta", std::process::id());
        nuestro.login().await.expect("el que ha lanzado la app");
        assert!(peticion(&stub, 0).contains("secreta"));
    }

    #[test]
    fn el_motivo_de_un_fallo_de_amule_no_se_pierde() {
        let cuerpo =
            serde_json::json!({"error": {"code": "bad_request", "message": "no es de Kad"}});
        assert_eq!(motivo_del_fallo(&cuerpo), "[bad_request] no es de Kad");
        assert_eq!(motivo_del_fallo(&Value::Null), "[error] sin mensaje");
    }

    #[tokio::test]
    async fn agregar_envia_links_y_lee_results() {
        let aceptado = r#"{"results":[{"id":"ed2k://|file|a|100|A1B2C3D4E5F60718293A4B5C6D7E8F90|/","ok":true}]}"#;
        let stub = iniciar(vec![aceptado]);
        let cliente = AmlueapiClient::nueva_con_token(
            &format!("http://127.0.0.1:{}", stub.puerto),
            "jwt-prueba",
        );
        let enlace = "ed2k://|file|a.iso|100|A1B2C3D4E5F60718293A4B5C6D7E8F90|/";
        let link = cliente.agregar(enlace, 3).await.expect("agregar");
        assert_eq!(link.hash, "a1b2c3d4e5f60718293a4b5c6d7e8f90");
        assert!(peticion(&stub, 0).contains(r#""category_index":3"#));
        assert!(peticion(&stub, 0).contains("Bearer jwt-prueba"));
    }

    #[tokio::test]
    async fn cada_carpeta_tiene_su_categoria_y_se_crea_una_vez() {
        const SIN: &str = r#"{"categories":[{"index":0,"name":"Default","save_path":"/c"}]}"#;
        const CON: &str = r#"{"categories":[{"index":0,"name":"Default","save_path":"/c"},{"index":1,"name":"Otros","save_path":"/c/Otros/eD2k"}]}"#;
        let stub = iniciar_con_estados(vec![
            (200, SIN),
            (202, ""),
            (200, SIN),
            (200, CON),
            (200, CON),
        ]);
        let cliente = AmlueapiClient::nueva(&format!("http://127.0.0.1:{}", stub.puerto));
        let en = Path::new("/c/Otros/eD2k");
        for _ in 0..2 {
            assert_eq!(
                cliente.categoria_en(en, "Otros").await.expect("categoría"),
                1
            );
        }
        assert!(peticion(&stub, 1).contains(r#""save_path":"/c/Otros/eD2k""#));
        assert!(
            peticion(&stub, 4).starts_with("GET"),
            "la segunda vez ya está"
        );
    }

    #[tokio::test]
    async fn compartidos_y_compartir_carpeta() {
        let stub = iniciar_con_estados(vec![
            (
                200,
                r#"{"shared":[{"hash":"AA11","name":"guia.pdf","size_bytes":4096,"uploaded_bytes_total":8192,"upload_speed_bytes_per_second":1200,"incomplete":false}]}"#,
            ),
            (200, r#"{"path":"/tmp/compartir"}"#),
            (202, r#"{"message":"ok"}"#),
        ]);
        let cliente = AmlueapiClient::nueva(&format!("http://127.0.0.1:{}", stub.puerto));
        let lista = cliente.compartidos().await.expect("compartidos");
        assert_eq!(lista.len(), 1);
        assert_eq!(lista[0].hash, "aa11");
        assert_eq!(lista[0].subido_total, 8192);
        assert_eq!(lista[0].velocidad_subida, 1200);
        cliente
            .compartir_carpeta(Path::new("/tmp/compartir"), true)
            .await
            .expect("compartir");
        assert!(peticion(&stub, 1).contains("POST /api/v1/share_directories"));
    }

    #[tokio::test]
    async fn parse_ed2k_y_estados() {
        let link = Ed2kLink::parse(
            "ed2k://|file|ubuntu.iso|3825205248|8B54A3C20FAE9E4B9F7E0C2C8C01B6B1|/",
        )
        .expect("parse");
        assert_eq!(link.hash, "8b54a3c20fae9e4b9f7e0c2c8c01b6b1");
        assert!(Ed2kLink::parse("ed2k://|server|1.2.3.4|4661|/").is_err());
        // Con tildes, escritas tal cual o codificadas, y descodificadas una sola vez.
        let de = |nombre: &str, hash: &str| {
            Ed2kLink::parse(&format!("ed2k://|file|{nombre}|7|{hash}|/")).map(|l| l.nombre)
        };
        let hash = "8b54a3c20fae9e4b9f7e0c2c8c01b6b1";
        for (viene, queda) in [
            ("Però.avi", "Però.avi"),
            ("Per%C3%B2%20uno.avi", "Però uno.avi"),
            ("cien%2525.avi", "cien%25.avi"),
            ("..%2F..%2Ffuera.avi", ".._.._fuera.avi"),
        ] {
            assert_eq!(de(viene, hash).expect(viene), queda);
        }
        for corto in ["", "8b54a3c2", "no-es-una-huella-aunque-mida-32-"] {
            assert!(de("a.avi", corto).is_err(), "{corto}");
        }
        assert_eq!(estado_de("stopped"), EstadoDescarga::Pausada);
        assert_eq!(estado_de("erroneous"), EstadoDescarga::Error);
    }

    /// Los once estados de la referencia de `amuleapi`: ni comprobar es esperar a quien comparta, ni un
    /// error se queda sin causa.
    #[test]
    fn cada_estado_de_amule_dice_que_hace_o_que_le_pasa() {
        for (status, fase, estado) in [
            ("downloading", None, EstadoDescarga::Descargando),
            (
                "waiting",
                Some(FaseEd2k::Comprobando),
                EstadoDescarga::Descargando,
            ),
            (
                "hashing",
                Some(FaseEd2k::Comprobando),
                EstadoDescarga::Descargando,
            ),
            (
                "allocating",
                Some(FaseEd2k::HaciendoSitio),
                EstadoDescarga::Descargando,
            ),
            (
                "completing",
                Some(FaseEd2k::Terminando),
                EstadoDescarga::Descargando,
            ),
            ("paused", None, EstadoDescarga::Pausada),
            ("stopped", None, EstadoDescarga::Pausada),
            ("completed", None, EstadoDescarga::Completada),
            ("erroneous", Some(FaseEd2k::Averiada), EstadoDescarga::Error),
            (
                "insufficient_disk",
                Some(FaseEd2k::SinEspacio),
                EstadoDescarga::Error,
            ),
            ("unknown", Some(FaseEd2k::SinDecir), EstadoDescarga::Error),
        ] {
            assert_eq!(
                (fase_de(status), estado_de(status)),
                (fase, estado),
                "{status}"
            );
        }
    }

    #[tokio::test]
    async fn recoge_lo_que_dice_la_gente_y_pregunta_a_kad_una_vez() {
        let stub = iniciar_con_estados(vec![
            (202, ""),
            (
                200,
                r#"{"filenames":[{"filename":"otro.avi","source_count":2},{"filename":"sintel.mkv","source_count":7}]}"#,
            ),
            (
                200,
                r#"{"comments":[
                    {"username":"a","rating":1,"comment":"es\nfalso"},
                    {"username":"b","rating":-1,"comment":"va bien"},
                    {"username":"c","rating":0,"comment":""}
                ]}"#,
            ),
            // La segunda vez ya no se pregunta a Kad.
            (200, r#"{"filenames":[]}"#),
            (404, r#"{"code":"not_found"}"#),
        ]);
        let cliente = AmlueapiClient::nueva(&format!("http://127.0.0.1:{}", stub.puerto));
        let (nombres, opiniones) = cliente.que_dicen("8B54A3C20FAE9E4B9F7E0C2C8C01B6B1").await;
        assert_eq!(nombres[0], ("sintel.mkv".to_owned(), 7));
        assert_eq!(
            opiniones,
            [
                Opinion {
                    nota: Some(1),
                    texto: "es falso".into()
                },
                Opinion {
                    nota: None,
                    texto: "va bien".into()
                },
            ]
        );
        let (nombres, opiniones) = cliente.que_dicen("8b54a3c20fae9e4b9f7e0c2c8c01b6b1").await;
        assert!(nombres.is_empty() && opiniones.is_empty());
    }

    #[tokio::test]
    async fn detalle_con_fuentes_y_respaldo_sin_errores() {
        let stub = iniciar_con_estados(vec![
            (
                200,
                r#"{
                    "hash": "8b54a3c20fae9e4b9f7e0c2c8c01b6b1",
                    "name": "sintel.mkv",
                    "size_bytes": 1000,
                    "completed_bytes": 400,
                    "uploaded_bytes_total": 200,
                    "priority": "normal",
                    "priority_auto": true,
                    "my_rating": 4,
                    "my_comment": "va bien",
                    "progress": {"parts": [{"state": "complete", "sources": 3}, {"state": "pending", "sources": 0}]}
                }"#,
            ),
            (
                200,
                r#"{"clients": [
                    {"ip": "203.0.113.10", "port": 4662, "software": "amule", "role": "downloading_from", "download_speed_bytes_per_second": 300, "upload_speed_bytes_per_second": 100, "part_progress_percent": 75.0}
                ]}"#,
            ),
            (404, r#"{"code":"not_found","message":"no detail"}"#),
            (200, LISTADO),
            (404, r#"{"code":"not_found"}"#),
            // Lo que se dijo de lo que ya no baja se pregunta entre lo compartido.
            (200, r#"{"my_rating": 5, "my_comment": ""}"#),
            (404, r#"{"code":"not_found"}"#),
            (200, r#"{"downloads":[]}"#),
            (404, r#"{"code":"not_found"}"#),
            (404, r#"{"code":"not_found"}"#),
        ]);
        let cliente = AmlueapiClient::nueva(&format!("http://127.0.0.1:{}", stub.puerto));

        let det = cliente
            .detalle("8B54A3C20FAE9E4B9F7E0C2C8C01B6B1")
            .await
            .expect("detalle");
        assert_eq!(det.archivos.len(), 1);
        assert_eq!(det.archivos[0].ruta, Path::new("sintel.mkv"));
        assert_eq!(det.archivos[0].tamano, 1000);
        assert_eq!(det.archivos[0].bajado, 400);
        assert!(!det.archivos[0].prioritario);
        assert_eq!(
            det.magnet,
            "ed2k://|file|sintel.mkv|1000|8B54A3C20FAE9E4B9F7E0C2C8C01B6B1|/"
        );
        assert_eq!(det.pares.len(), 1);
        assert_eq!(det.pares[0].direccion, "203.0.113.10:4662");
        assert_eq!(det.pares[0].cliente.as_deref(), Some("amule"));
        assert_eq!(det.pares[0].bajada, Some(300));
        assert_eq!(det.pares[0].progreso, Some(0.75));
        assert_eq!(det.ratio, Some(0.5));
        assert_eq!(det.prioridad, Some(Prioridad::Automatica));
        assert_eq!(det.mia, Some((4, "va bien".to_owned())));
        let tramo = |hay, tienen| Tramo { hay, tienen };
        assert_eq!(det.tira, [tramo(1.0, None), tramo(0.0, Some(0))]);

        // Respaldo a listado si /{hash} devuelve 404.
        let det2 = cliente
            .detalle("8b54a3c20fae9e4b9f7e0c2c8c01b6b1")
            .await
            .expect("detalle respaldo");
        assert_eq!(det2.archivos.len(), 1);
        assert_eq!(det2.archivos[0].tamano, 3_825_205_248);
        assert_eq!(det2.archivos[0].bajado, 1_142_000_000);
        assert!(det2.pares.is_empty());
        assert_eq!(det2.mia, Some((5, String::new())));

        // Si no existe en ninguno, devuelve detalle vacío sin error.
        let vacio = cliente
            .detalle("ffffffffffffffffffffffffffffffff")
            .await
            .expect("vacio");
        assert!(vacio.archivos.is_empty());
        assert!(vacio.pares.is_empty());
        assert!(vacio.magnet.is_empty());
    }

    #[test]
    fn reconoce_la_direccion_de_un_servidor() {
        let de = |t| direccion_de_servidor(t);
        assert_eq!(
            de(" 203.0.113.5:4242 ").as_deref(),
            Some("203.0.113.5:4242")
        );
        assert_eq!(
            de("ed2k://|server|203.0.113.5|4242|/").as_deref(),
            Some("203.0.113.5:4242")
        );
        for mal in [
            "",
            "hola",
            "203.0.113.5",
            "203.0.113.5:0",
            "192.168.1.1:4242",
            "127.0.0.1:80",
        ] {
            assert_eq!(de(mal), None, "{mal}");
        }
    }

    #[tokio::test]
    async fn red_lee_servidores_y_los_ordena_por_gente() {
        let stub = iniciar(vec![
            r#"{"ed2k":{"state":"connected","high_id":true,"user_id":99999999,"public_ip":"203.0.113.9","server_name":"Grande"},"kad":{"state":"connected","firewalled_tcp":false}}"#,
            r#"{"state":"connected"}"#,
            r#"{"servers":[{"ecid":1,"name":"","address":"203.0.113.5:4242","user_count":10,"file_count":5},{"ecid":2,"name":"Grande","address":"203.0.113.6:4242","user_count":900,"file_count":70}]}"#,
        ]);
        let cliente = AmlueapiClient::nueva(&format!("http://127.0.0.1:{}", stub.puerto));
        let red = cliente.red().await.expect("red");
        assert_eq!(red.conexion.ed2k, Some(Id::Alta));
        assert_eq!(red.servidores[0].nombre, "Grande");
        assert_eq!(red.servidores[1].nombre, "203.0.113.5:4242");
    }

    #[tokio::test]
    async fn dejar_de_compartir_carpeta_llama_delete_y_reload() {
        let stub = iniciar_con_estados(vec![(204, ""), (202, r#"{"message":"ok"}"#)]);
        let cliente = AmlueapiClient::nueva(&format!("http://127.0.0.1:{}", stub.puerto));
        cliente
            .dejar_de_compartir_carpeta(Path::new("/tmp/compartidos/abc"))
            .await
            .expect("dejar de compartir");
        assert!(
            peticion(&stub, 0)
                .contains("DELETE /api/v1/share_directories?path=%2Ftmp%2Fcompartidos%2Fabc")
        );
        assert!(peticion(&stub, 1).contains("POST /api/v1/shared_reload"));
    }
}
