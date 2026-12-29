//! Reordenación semántica autónoma con **EmbeddingGemma 2** (`ggml-org/embeddinggemma-2-GGUF`,
//! Apache-2.0) servido localmente por `llama-server` oficial de `ggml-org/llama.cpp` para macOS
//! arm64, sin depender de servicios externos en el puerto 8737.
//!
//! Reutiliza de [`crate::instalador`] la descarga con reanudación y SHA-256 fijado (`bajar`), el
//! vigilante que cierra el subproceso si la app muere (`vigilada`), la generación de clave por
//! entorno y la lectura de espacio libre (`libre_en`). No requiere Python, Homebrew ni Xcode:
//! `llama-server` resuelve sus `.dylib` mediante `@rpath` y `DYLD_LIBRARY_PATH` propio.
//!
//! La app gestiona su propio `llama-server`, que admite directamente el GGUF
//! `embeddinggemma-2-Q8_0.gguf` (solo texto, 295,5 MiB).
//!
//! # Prefijos de tarea oficiales (`google/embeddinggemma-2`)
//!
//! - Consulta (`SearchQuery`): `task: search result | query: {consulta}`
//! - Documento (`Document`): `title: none | text: {titulo}`

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use tokio::process::Child;
use undaload_piezas::{EstadoPieza, Estante, Hecho, Pieza as Programa, Situacion};

use serde::Deserialize;

use crate::eleccion::Motor;
use crate::instalador::{self, Pieza, Red};
use crate::motores::{self, Taller};
use crate::servidor;

/// Respuesta de `POST /v1/embeddings` (forma OpenAI).
#[derive(Deserialize)]
struct RespuestaEmbeddings {
    #[serde(default)]
    data: Vec<Vector>,
}

#[derive(Deserialize)]
struct Vector {
    embedding: Vec<f32>,
    #[serde(default)]
    index: usize,
}

/// Cosine similarity of two equal-length vectors (`0.0` when either is empty).
fn coseno(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() {
        return 0.0;
    }
    let mut dot = 0.0f64;
    let mut norm_a = 0.0f64;
    let mut norm_b = 0.0f64;
    for (x, y) in a.iter().zip(b.iter()) {
        dot += f64::from(*x) * f64::from(*y);
        norm_a += f64::from(*x) * f64::from(*x);
        norm_b += f64::from(*y) * f64::from(*y);
    }
    if norm_a <= 0.0 || norm_b <= 0.0 {
        return 0.0;
    }
    (dot / (norm_a * norm_b).sqrt()) as f32
}

/// Revisión fijada de `ggml-org/embeddinggemma-2-GGUF` (licencia Apache-2.0).
pub const MODELO_REVISION: &str = "6ea3e3a309d12a4779cfda98b8c19800d2d5da71";
/// Archivo GGUF de solo texto cuantizado en Q8_0 (< 1 GB: 309 855 456 bytes).
pub const MODELO_ARCHIVO: &str = "embeddinggemma-2-Q8_0.gguf";
/// Tamaño exacto del modelo `embeddinggemma-2-Q8_0.gguf`.
pub const MODELO_BYTES: u64 = 309_855_456;
/// SHA-256 fijado del modelo `embeddinggemma-2-Q8_0.gguf`.
pub const MODELO_SHA256: &str = "2188ac1deca4b77dffefd603c2776a9d76d9d74ec01841392982ebb840b09135";

use undaload_sistema::registro::Registro;
use undaload_sistema::{SistemaMac, VersionMac};

/// Versión mínima de macOS que exige `llama-server` en `llama-b13583-bin-macos-arm64.tar.gz`
/// (`otool -l`: `LC_BUILD_VERSION minos 13.3`).
pub const MIN_LLAMA_SERVER: VersionMac = VersionMac::nueva(13, 3, 0);

/// Nombre lógico con el que se identifica el modelo en el servidor local.
pub const MODELO_NOMBRE: &str = "embeddinggemma-2";

/// Tamaño de lote por petición a `/v1/embeddings`.
const TAMANO_LOTE: usize = 16;

/// Tiempo máximo permitido para una llamada completa a [`Significado::afinidad`] (5 s).
pub const TIMEOUT_AFINIDAD: Duration = Duration::from_secs(5);
/// Tiempo máximo para un lote de embeddings en indexación de fondo (30 s).
const TIMEOUT_LOTE_FONDO: Duration = Duration::from_secs(30);

/// Tiempo sin uso tras el cual se apaga `llama-server`: parado ocupa unos 190 MB y despierta al Mac más de cien veces por
/// segundo. Volver a tenerlo cuesta uno o dos segundos.
pub const ESPERA_INACTIVIDAD: Duration = Duration::from_secs(60);

/// Plazo máximo para que `llama-server` responda en `/health`.
const ESPERA_ARRANQUE: Duration = Duration::from_secs(90);

/// Capacidad máxima de la caché LRU de vectores de títulos.
const MAX_CACHE_LRU: usize = 2048;

/// Reserva mínima de disco libre adicional antes de descargar (256 MiB).
const RESERVA_DISCO: u64 = 256 * 1024 * 1024;

/// Estado observable de la preparación y ejecución del motor semántico.
#[derive(Clone, Debug, PartialEq)]
pub enum EstadoSignificado {
    /// Falta descargar o aún no se ha preparado el motor/modelo.
    Falta,
    /// Descargando, extrayendo o arrancando (`0.0..=1.0`).
    Preparando(f32),
    /// Motor listo para calcular afinidades semánticas.
    Listo,
    /// Este Mac (versión de macOS o arquitectura) no admite el motor oficial.
    NoCompatible(String),
    /// Error legible en español.
    Fallo(String),
}

/// Servicio externo alternativo (p. ej., Splash ya arrancado por la app con `/v1/embeddings`).
#[derive(Clone, Debug)]
struct ServicioExterno {
    base_url: String,
    clave: Option<String>,
}

/// Proceso `llama-server` activo y sus credenciales efímeras de sesión.
struct ProcesoLocal {
    proceso: Child,
    base_url: String,
    clave: String,
    ultimo_uso: Instant,
    registro: Registro,
}

impl ProcesoLocal {
    fn vivo(&mut self) -> bool {
        matches!(self.proceso.try_wait(), Ok(None))
    }

    fn detener(&mut self) {
        servidor::que_acabe(&self.proceso);
    }
}

impl Drop for ProcesoLocal {
    fn drop(&mut self) {
        self.detener();
    }
}

/// Caché LRU en memoria de embeddings ya normalizados para títulos de resultados.
struct CacheLru {
    capacidad: usize,
    mapa: HashMap<String, Vec<f32>>,
    orden: VecDeque<String>,
}

impl CacheLru {
    fn nueva(capacidad: usize) -> Self {
        Self {
            capacidad: capacidad.max(1),
            mapa: HashMap::new(),
            orden: VecDeque::new(),
        }
    }

    fn obtener(&mut self, clave: &str) -> Option<Vec<f32>> {
        let vec = self.mapa.get(clave)?.clone();
        if let Some(pos) = self.orden.iter().position(|k| k == clave) {
            self.orden.remove(pos);
        }
        self.orden.push_back(clave.to_owned());
        Some(vec)
    }

    fn insertar(&mut self, clave: String, vector: Vec<f32>) {
        if self.mapa.contains_key(&clave) {
            if let Some(pos) = self.orden.iter().position(|k| k == &clave) {
                self.orden.remove(pos);
            }
            self.orden.push_back(clave.clone());
            self.mapa.insert(clave, vector);
            return;
        }
        if self.mapa.len() >= self.capacidad
            && let Some(mas_vieja) = self.orden.pop_front()
        {
            self.mapa.remove(&mas_vieja);
        }
        self.orden.push_back(clave.clone());
        self.mapa.insert(clave, vector);
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.mapa.len()
    }
}

struct SignificadoInner {
    carpeta: PathBuf,
    estado: Mutex<EstadoSignificado>,
    proceso: Mutex<Option<ProcesoLocal>>,
    externo: Mutex<Option<ServicioExterno>>,
    sistema: Mutex<Option<SistemaMac>>,
    cache: Mutex<CacheLru>,
    /// Los vectores de los significados de las miniaturas.
    significados: Mutex<Option<Arc<Vec<Vec<f32>>>>>,
    cerrojo_preparar: tokio::sync::Mutex<()>,
    /// Para hablar con el servidor de este Mac.
    http: reqwest::Client,
    /// Para bajar lo que falte.
    red: Red,
    ultimo_uso: Mutex<Instant>,
    vigia_gen: Mutex<(bool, u64)>,
    /// Cuántos han pedido que no arranque.
    apartado: AtomicU32,
    /// Qué versión de `llama-server` se usa.
    estante: OnceLock<Estante>,
}

impl std::fmt::Debug for SignificadoInner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Significado")
    }
}

/// Motor autónomo de reordenación por significado basado en EmbeddingGemma 2.
#[derive(Clone)]
pub struct Significado {
    inner: Arc<SignificadoInner>,
}

/// A qué significado se acerca más un título.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cercano {
    /// El que más y el siguiente.
    pub cuales: [usize; 2],
    /// Cuánto pasa el primero de lo que se parece a un título cualquiera.
    pub pasa: f32,
    /// Lo que le saca al segundo.
    pub ventaja: f32,
}

const APARTADO: &str = "ahora la memoria es para el modelo de Undine";

/// Mientras viva, el servidor de significado no arranca.
#[derive(Debug)]
pub struct Apartado(Arc<SignificadoInner>);

impl Drop for Apartado {
    fn drop(&mut self) {
        self.0.apartado.fetch_sub(1, Ordering::AcqRel);
    }
}

impl Significado {
    /// Crea un gestor que almacenará el modelo y `llama-server` dentro de `carpeta`.
    /// No descarga ni arranca nada hasta llamar a [`Self::preparar`] o [`Self::afinidad`]. Lo que baje va por `red`.
    #[must_use]
    pub fn nuevo(carpeta: PathBuf, red: Red) -> Self {
        let http = reqwest::Client::builder()
            .timeout(TIMEOUT_AFINIDAD)
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            inner: Arc::new(SignificadoInner {
                carpeta,
                estado: Mutex::new(EstadoSignificado::Falta),
                proceso: Mutex::new(None),
                externo: Mutex::new(None),
                sistema: Mutex::new(None),
                cache: Mutex::new(CacheLru::nueva(MAX_CACHE_LRU)),
                significados: Mutex::new(None),
                cerrojo_preparar: tokio::sync::Mutex::new(()),
                http,
                red,
                ultimo_uso: Mutex::new(Instant::now()),
                vigia_gen: Mutex::new((false, 0)),
                apartado: AtomicU32::new(0),
                estante: OnceLock::new(),
            }),
        }
    }

    /// Con el registro de versiones de la app.
    #[must_use]
    pub fn con_estante(self, estante: Estante) -> Self {
        let _ = self.inner.estante.set(estante);
        self
    }

    fn taller(&self) -> Taller<'_> {
        Taller {
            motor: Motor::Llama,
            carpeta: &self.inner.carpeta,
            estante: self.inner.estante.get(),
        }
    }

    /// Cómo está `llama-server`.
    #[must_use]
    pub fn pieza(&self) -> EstadoPieza {
        let taller = self.taller();
        let puesto = taller.puesto();
        let situacion = match self.estado() {
            EstadoSignificado::NoCompatible(m) => Situacion::NoCompatible(m),
            EstadoSignificado::Fallo(m) => Situacion::Averiada(m),
            _ if puesto.is_none() => Situacion::SinInstalar,
            _ => match taller.pendiente() {
                Some((nueva, _)) => Situacion::HayNueva(nueva.version),
                None => Situacion::AlDia,
            },
        };
        EstadoPieza {
            pieza: Programa::Llama,
            version: puesto.map(|(v, _)| v),
            anterior: taller.anterior().map(|(v, _)| v),
            apartada: taller.apartada(),
            situacion,
        }
    }

    /// Pone `llama-server` al día si hay otro mejor. El que esté en marcha acaba lo suyo: el nuevo arranca la próxima
    /// vez.
    ///
    /// # Errors
    /// Si no se puede bajar o no contesta. Sigue el de antes.
    pub async fn poner_al_dia(&self) -> Result<Hecho, String> {
        let _guard = self.inner.cerrojo_preparar.lock().await;
        let taller = self.taller();
        taller.reconocer();
        taller.confirmar();
        let pesos = ruta_pesos(&self.inner.carpeta);
        let (Some((nueva, _)), Some((de, _)), true) =
            (taller.pendiente(), taller.puesto(), pesos.is_file())
        else {
            return Ok(Hecho::YaEstaba);
        };
        if self.apartado() {
            return Ok(Hecho::Espera(APARTADO.to_owned()));
        }
        let armada = taller
            .armar(&nueva, &self.inner.red)
            .await
            .map_err(|e| e.mensaje())?;
        // Dos veces antes de darlo por malo: con el Mac muy cargado puede no llegar a tiempo.
        if let Err(motivo) = self.contesta_con(&armada, &pesos).await
            && self.contesta_con(&armada, &pesos).await.is_err()
        {
            taller.descartar(&nueva);
            return Err(motivo);
        }
        taller
            .estrenar(&nueva, &armada)
            .map_err(|e| undaload_sistema::diario::del_disco(e.kind()).to_owned())?;
        Ok(Hecho::Cambiada {
            de,
            a: nueva.version,
        })
    }

    /// Arranca ese `llama-server` aparte y le pide un significado.
    async fn contesta_con(&self, motor: &Path, pesos: &Path) -> Result<(), String> {
        let suyo = arrancar_llama_server(&self.inner.carpeta, motor, pesos).await?;
        let pregunta = [formatear_consulta("una ola")];
        let vector = self
            .pedir_lote(&suyo.base_url, Some(&suyo.clave), &pregunta)
            .await?;
        if vector.first().is_some_and(|v| v.iter().any(|x| *x != 0.0)) {
            Ok(())
        } else {
            Err("el motor del índice no ha contestado nada".to_owned())
        }
    }

    /// Comprueba que `llama-server` contesta.
    ///
    /// # Errors
    /// Si no está instalado o no contesta.
    pub async fn comprobar_pieza(&self) -> Result<(), String> {
        let (_, motor) = self
            .taller()
            .puesto()
            .ok_or_else(|| "el motor del índice no está instalado".to_owned())?;
        self.contesta_con(&motor, &ruta_pesos(&self.inner.carpeta))
            .await
    }

    /// Lo vuelve a instalar si no contesta.
    ///
    /// # Errors
    /// Si no se ha podido.
    pub async fn reparar_pieza(&self) -> Result<(), String> {
        if self.comprobar_pieza().await.is_ok() {
            return Ok(());
        }
        self.apagar();
        if let Some((_, motor)) = self.taller().puesto() {
            tokio::fs::remove_dir_all(motor)
                .await
                .map_err(|e| undaload_sistema::diario::del_disco(e.kind()).to_owned())?;
        }
        self.preparar(|_| {}).await
    }

    /// Vuelve al `llama-server` de antes.
    ///
    /// # Errors
    /// Si no hay ninguno guardado.
    pub async fn volver_a_la_anterior(&self) -> Result<String, String> {
        let _guard = self.inner.cerrojo_preparar.lock().await;
        self.apagar();
        self.taller().volver().map_err(|e| e.to_string())
    }

    /// Comprueba si un Mac con `sistema` puede ejecutar el `llama-server` fijado.
    #[must_use]
    pub fn motivo_incompatible(sistema: SistemaMac) -> Option<String> {
        if !sistema.arquitectura.es_arm64() {
            return Some(
                "la búsqueda por significado necesita un Mac con Apple Silicon.".to_owned(),
            );
        }
        if !sistema.admite(MIN_LLAMA_SERVER, true) {
            return Some(format!(
                "la búsqueda por significado necesita macOS {MIN_LLAMA_SERVER} o posterior (este Mac tiene macOS {}).",
                sistema.version
            ));
        }
        None
    }

    #[cfg(test)]
    fn con_sistema(&self, sistema: SistemaMac) {
        *bloquear(&self.inner.sistema) = Some(sistema);
    }

    /// Configura un servicio compatible con `/v1/embeddings` ya levantado (p. ej., Splash).
    /// Si se establece, [`Self::preparar`] comprobará ese servicio en lugar de lanzar
    /// `llama-server` propio.
    #[cfg(test)]
    fn usar_servicio(&self, base_url: impl Into<String>, clave: Option<String>) {
        *bloquear(&self.inner.externo) = Some(ServicioExterno {
            base_url: base_url.into(),
            clave,
        });
        *bloquear(&self.inner.estado) = EstadoSignificado::Falta;
    }

    /// Estado actual del servicio semántico.
    #[must_use]
    pub fn estado(&self) -> EstadoSignificado {
        bloquear(&self.inner.estado).clone()
    }

    /// `true` si el binario y el modelo ya están en disco (o hay un servicio externo), sin descargar ni arrancar nada.
    #[must_use]
    pub fn instalado(&self) -> bool {
        if bloquear(&self.inner.externo).is_some() {
            return true;
        }
        self.taller().puesto().is_some()
            && instalador::tamano(&ruta_pesos(&self.inner.carpeta)) == MODELO_BYTES
    }

    /// Lo que se descarga para tenerlo y lo que ocupa ya puesto, en bytes; nada de lo que ya está, y nada si en este Mac no
    /// funciona. Sin `suyo`, con lo que trae escrito la app.
    #[must_use]
    pub fn del_estreno(suyo: Option<&Self>) -> [u64; 2] {
        /// Lo que ocupa el motor puesto, por cada cien de su paquete. Medido el 27 de diciembre de 2026.
        const CRECE: u64 = 260;
        let puesto_a_mano = suyo.and_then(|s| *bloquear(&s.inner.sistema));
        let sistema = puesto_a_mano.or_else(SistemaMac::detectar);
        if suyo.is_some_and(Self::instalado)
            || sistema.is_some_and(|s| Self::motivo_incompatible(s).is_some())
        {
            return [0, 0];
        }
        let motor = suyo.map_or_else(
            || motores::de_fabrica(Motor::Llama),
            |s| s.taller().elegida(),
        );
        let motor = motor.bytes();
        [motor + MODELO_BYTES, motor * CRECE / 100 + MODELO_BYTES]
    }

    /// ¿Se le ha pedido que no arranque, porque la memoria hace falta para otra cosa?
    #[must_use]
    pub fn apartado(&self) -> bool {
        self.inner.apartado.load(Ordering::Acquire) > 0
    }

    /// `true` si el servidor local ya está vivo y listo para responder sin volver a arrancarlo.
    #[must_use]
    pub fn en_marcha(&self) -> bool {
        bloquear(&self.inner.externo).is_some() || self.proceso_vivo()
    }

    /// Calcula el embedding normalizado de una consulta (sin bajar el modelo si no está instalado).
    ///
    /// # Errors
    /// Si el modelo no está instalado, se agota el tiempo o el servidor falla.
    pub async fn vector_consulta(&self, consulta: &str) -> Result<Vec<f32>, String> {
        let consulta_limpia = consulta.trim();
        if consulta_limpia.is_empty() {
            return Ok(Vec::new());
        }
        if !self.instalado() {
            return Err("el modelo de significado no está instalado todavía".to_owned());
        }
        let (base_url, clave) = self.asegurar_en_marcha().await?;
        self.marcar_uso();
        let operacion = async {
            let mut vec = self
                .pedir_lote(
                    &base_url,
                    clave.as_deref(),
                    &[formatear_consulta(consulta_limpia)],
                )
                .await?
                .into_iter()
                .next()
                .ok_or_else(|| "el orden por significado no ha entendido la búsqueda".to_owned())?;
            normalizar_l2(&mut vec);
            self.marcar_uso();
            Ok(vec)
        };
        tokio::time::timeout(TIMEOUT_AFINIDAD, operacion)
            .await
            .map_err(|_| "el orden por significado ha tardado demasiado".to_owned())?
    }

    /// Calcula embeddings normalizados para trozos de documentos sin contaminar la caché LRU de títulos.
    /// Nunca descarga el modelo si no está instalado, y comprueba `corte` antes de cada lote.
    ///
    /// # Errors
    /// Si se cancela (`corte`), falta el modelo o el servidor falla.
    pub async fn vectores_documentos(
        &self,
        textos: &[String],
        corte: &AtomicBool,
    ) -> Result<Vec<Vec<f32>>, String> {
        if textos.is_empty() {
            return Ok(Vec::new());
        }
        if corte.load(Ordering::Relaxed) {
            return Err("cancelado".to_owned());
        }
        if !self.instalado() {
            return Err("el modelo de significado no está instalado todavía".to_owned());
        }
        let (base_url, clave) = self.asegurar_en_marcha().await?;
        self.marcar_uso();
        let mut salida = Vec::with_capacity(textos.len());
        for lote in textos.chunks(TAMANO_LOTE) {
            if corte.load(Ordering::Relaxed) {
                return Err("cancelado".to_owned());
            }
            if self.inner.apartado.load(Ordering::Acquire) > 0 {
                return Err(APARTADO.to_owned());
            }
            let formateados: Vec<String> = lote.iter().map(|t| formatear_documento(t)).collect();
            let respuesta = tokio::time::timeout(
                TIMEOUT_LOTE_FONDO,
                self.pedir_lote(&base_url, clave.as_deref(), &formateados),
            )
            .await
            .map_err(|_| "el orden por significado ha tardado demasiado".to_owned())??;
            if respuesta.len() != lote.len() {
                return Err(format!(
                    "el orden por significado ha dado {} de {} trozos",
                    respuesta.len(),
                    lote.len()
                ));
            }
            for mut vec in respuesta {
                normalizar_l2(&mut vec);
                salida.push(vec);
            }
            self.marcar_uso();
        }
        Ok(salida)
    }

    /// Instala lo que falte y no pone nada en marcha: el servidor arranca cuando alguien lo necesita.
    ///
    /// # Errors
    /// Si este Mac no puede con él, no cabe o no se ha podido bajar.
    pub async fn instalar(
        &self,
        avisar: impl Fn(EstadoSignificado) + Send + Sync,
    ) -> Result<(), String> {
        let _guard = self.inner.cerrojo_preparar.lock().await;
        if bloquear(&self.inner.externo).is_none() {
            self.poner_lo_que_falte(&avisar).await?;
        }
        self.actualizar_estado(EstadoSignificado::Listo, &avisar);
        Ok(())
    }

    /// Va a hacer falta enseguida: que vaya arrancando. Sin instalar no hace nada.
    pub async fn adelantar(&self) {
        // Si no arranca, ya lo ha apuntado él.
        if self.instalado() && self.asegurar_en_marcha().await.is_ok() {
            self.marcar_uso();
        }
    }

    /// Instala (si falta), arranca y comprueba el servicio de embeddings de forma idempotente.
    pub async fn preparar(
        &self,
        avisar: impl Fn(EstadoSignificado) + Send + Sync,
    ) -> Result<(), String> {
        let _guard = self.inner.cerrojo_preparar.lock().await;
        if self.inner.apartado.load(Ordering::Acquire) > 0 {
            return Err(APARTADO.to_owned());
        }

        // Opción secundaria: servicio externo (p. ej. Splash) si está configurado.
        let externo = bloquear(&self.inner.externo).clone();
        if let Some(ext) = externo {
            self.actualizar_estado(EstadoSignificado::Preparando(0.5), &avisar);
            if self.comprobar_externo(&ext).await {
                self.actualizar_estado(EstadoSignificado::Listo, &avisar);
                return Ok(());
            }
            let msg = "el servidor que ordena por significado no contesta".to_owned();
            self.actualizar_estado(EstadoSignificado::Fallo(msg.clone()), &avisar);
            return Err(msg);
        }

        // Si ya está vivo y listo, no se repite nada.
        if self.proceso_vivo() && self.estado() == EstadoSignificado::Listo {
            self.marcar_uso();
            avisar(EstadoSignificado::Listo);
            return Ok(());
        }

        self.poner_lo_que_falte(&avisar).await?;
        let taller = self.taller();
        let pesos = ruta_pesos(&self.inner.carpeta);
        let en_su_sitio = || {
            let puesto = taller.puesto().map(|(_, carpeta)| carpeta);
            puesto.ok_or_else(|| "falta el motor del índice".to_owned())
        };

        // Arrancar llama-server en puerto libre 127.0.0.1 con clave por entorno y vigilante.
        self.actualizar_estado(EstadoSignificado::Preparando(0.90), &avisar);
        let arrancar =
            async || arrancar_llama_server(&self.inner.carpeta, &en_su_sitio()?, &pesos).await;
        let mut arrancado = arrancar().await;
        // Recién cambiado y no arranca: vuelve el de antes.
        if arrancado.is_err() && taller.a_prueba() && taller.volver().is_ok() {
            arrancado = arrancar().await;
        }
        let proc = arrancado.map_err(|e| self.registrar_fallo(e, &avisar))?;

        // Han pedido sitio mientras arrancaba: al soltarlo se apaga.
        if self.inner.apartado.load(Ordering::Acquire) > 0 {
            return Err(APARTADO.to_owned());
        }
        *bloquear(&self.inner.proceso) = Some(proc);
        self.marcar_uso();
        self.iniciar_vigia_inactividad();
        self.actualizar_estado(EstadoSignificado::Listo, &avisar);
        Ok(())
    }

    /// Baja y deja en su sitio el servidor y el modelo, si falta alguno. Va con `cerrojo_preparar` cogido.
    async fn poner_lo_que_falte(
        &self,
        avisar: &(impl Fn(EstadoSignificado) + Send + Sync),
    ) -> Result<(), String> {
        // El binario fijado de llama.cpp solo está disponible para Apple Silicon y macOS >= 13.3.
        let sistema = (*bloquear(&self.inner.sistema)).or_else(SistemaMac::detectar);
        if let Some(motivo) = sistema.and_then(Self::motivo_incompatible) {
            self.actualizar_estado(EstadoSignificado::NoCompatible(motivo.clone()), avisar);
            return Err(motivo);
        }

        // 1. Descargar las piezas que falten (reanudables y verificadas por SHA-256).
        let taller = self.taller();
        let elegida = taller.elegida();
        let del_motor =
            motores::paquete(&elegida).map_err(|e| self.registrar_fallo(e.mensaje(), avisar))?;
        let pesos = ruta_pesos(&self.inner.carpeta);
        let paquete = self.inner.carpeta.join(&del_motor.destino);

        let falta_motor = taller.puesto().is_none();
        let falta_modelo = instalador::tamano(&pesos) != MODELO_BYTES;

        let mut piezas = Vec::new();
        if falta_motor {
            piezas.push(del_motor);
        }
        if falta_modelo {
            piezas.push(pieza_modelo());
        }

        if !piezas.is_empty() {
            self.actualizar_estado(EstadoSignificado::Preparando(0.0), avisar);
            let total: u64 = piezas.iter().map(|p| p.bytes).sum();
            let en_disco: u64 = piezas
                .iter()
                .map(|p| {
                    let dst = self.inner.carpeta.join(&p.destino);
                    instalador::tamano(&dst).max(instalador::tamano(&instalador::parcial(&dst)))
                })
                .sum();
            let falta_bytes = total.saturating_sub(en_disco);
            if let Some(libre) = instalador::libre_en(&self.inner.carpeta)
                && libre < falta_bytes.saturating_add(RESERVA_DISCO)
            {
                let msg = format!(
                    "no cabe el orden por significado: faltan {} MB en el disco",
                    (falta_bytes
                        .saturating_add(RESERVA_DISCO)
                        .saturating_sub(libre))
                    .div_ceil(1024 * 1024)
                );
                self.actualizar_estado(EstadoSignificado::Fallo(msg.clone()), avisar);
                return Err(msg);
            }

            let mut hechos_prev = 0u64;
            for pieza in &piezas {
                let dst = self.inner.carpeta.join(&pieza.destino);
                let total_f = total.max(1) as f32;
                let res = instalador::bajar(&self.inner.red, pieza, &dst, |bytes| {
                    let frac = ((hechos_prev + bytes) as f32 / total_f).clamp(0.0, 1.0);
                    // La descarga ocupa el tramo 0.0..=0.80 del progreso.
                    self.actualizar_estado(EstadoSignificado::Preparando(frac * 0.80), avisar);
                })
                .await;
                if let Err(err) = res {
                    return Err(self.registrar_fallo(err.mensaje(), avisar));
                }
                hechos_prev += pieza.bytes;
            }
        }

        // 2. Extraer llama-server si aún no está extraído.
        if falta_motor {
            self.actualizar_estado(EstadoSignificado::Preparando(0.85), avisar);
            let aparte = self.inner.carpeta.join("extrayendo-llama");
            let puesto = async {
                let (motor, version) = (Motor::Llama, &elegida.version);
                let armado = motores::desplegar(&paquete, &aparte, motor, version).await?;
                let nombre = armado.file_name().unwrap_or_default();
                tokio::fs::rename(&armado, self.inner.carpeta.join(nombre)).await?;
                Ok::<_, instalador::Fallo>(())
            };
            let puesto = puesto.await;
            let _ = tokio::fs::remove_dir_all(&aparte).await;
            puesto.map_err(|e| self.registrar_fallo(e.mensaje(), avisar))?;
            taller.apuntar_instalada(&elegida);
            let _ = tokio::fs::remove_file(&paquete).await;
        }
        Ok(())
    }

    /// Calcula la similitud coseno normalizada entre `consulta` y cada elemento de `titulos`.
    ///
    /// - Aplica los prefijos de tarea oficiales de EmbeddingGemma 2.
    /// - Reutiliza vectores ya vistos en la caché LRU en memoria.
    /// - Si el proceso se apagó por inactividad, lo vuelve a arrancar antes de consultar.
    /// - La llamada de embeddings está acotada a [`TIMEOUT_AFINIDAD`] (5 s).
    pub async fn afinidad(&self, consulta: &str, titulos: &[String]) -> Result<Vec<f32>, String> {
        if titulos.is_empty() {
            return Ok(Vec::new());
        }
        let consulta_limpia = consulta.trim();
        if consulta_limpia.is_empty() {
            return Ok(vec![0.0; titulos.len()]);
        }

        // Arranca automáticamente si no estaba corriendo o se apagó por inactividad.
        let (base_url, clave) = self.asegurar_en_marcha().await?;
        self.marcar_uso();

        let operacion = async {
            let clave_query = formatear_consulta(consulta_limpia);
            let mut vec_query = self
                .pedir_lote(&base_url, clave.as_deref(), &[clave_query])
                .await?
                .into_iter()
                .next()
                .ok_or_else(|| "el orden por significado no ha entendido la búsqueda".to_owned())?;
            normalizar_l2(&mut vec_query);

            let vectores_docs = self
                .vectores_de(&base_url, clave.as_deref(), titulos)
                .await?;

            let afinidades: Vec<f32> = vectores_docs
                .into_iter()
                .map(|ov| ov.map_or(0.0, |v| coseno(&vec_query, &v)))
                .collect();
            self.marcar_uso();
            Ok(afinidades)
        };

        tokio::time::timeout(TIMEOUT_AFINIDAD, operacion)
            .await
            .map_err(|_| "el orden por significado ha tardado demasiado".to_owned())?
    }

    /// Los vectores de unos títulos, ya normalizados: los vistos salen de la caché y los demás se piden.
    async fn vectores_de(
        &self,
        base_url: &str,
        clave: Option<&str>,
        titulos: &[String],
    ) -> Result<Vec<Option<Vec<f32>>>, String> {
        let mut vectores_docs: Vec<Option<Vec<f32>>> = vec![None; titulos.len()];
        let mut pendientes: Vec<(usize, String)> = Vec::new();
        let mut vistos_lote: HashMap<String, Vec<usize>> = HashMap::new();

        {
            let mut cache = bloquear(&self.inner.cache);
            for (i, titulo) in titulos.iter().enumerate() {
                let doc = formatear_documento(titulo);
                if let Some(cached) = cache.obtener(&doc) {
                    vectores_docs[i] = Some(cached);
                } else if let Some(indices) = vistos_lote.get_mut(&doc) {
                    indices.push(i);
                } else {
                    vistos_lote.insert(doc.clone(), vec![i]);
                    pendientes.push((i, doc));
                }
            }
        }

        if !pendientes.is_empty() {
            for chunk in pendientes.chunks(TAMANO_LOTE) {
                let textos: Vec<String> = chunk.iter().map(|(_, d)| d.clone()).collect();
                let respuesta = self.pedir_lote(base_url, clave, &textos).await?;
                if respuesta.len() != textos.len() {
                    return Err(format!(
                        "el orden por significado ha dado {} de {} títulos",
                        respuesta.len(),
                        textos.len()
                    ));
                }
                let mut cache = bloquear(&self.inner.cache);
                for ((_, doc), mut vec) in chunk.iter().zip(respuesta) {
                    normalizar_l2(&mut vec);
                    cache.insertar(doc.clone(), vec.clone());
                    if let Some(indices) = vistos_lote.get(doc) {
                        for &idx in indices {
                            vectores_docs[idx] = Some(vec.clone());
                        }
                    }
                }
            }
        }
        Ok(vectores_docs)
    }

    /// A cuál de unos significados se acerca más cada título. De cada significado se da lo que se parece a un
    /// título cualquiera, y lo que cuenta es cuánto lo pasa.
    ///
    /// # Errors
    ///
    /// Si el servicio no está o no contesta a tiempo.
    pub async fn mas_cercano(
        &self,
        significados: &[(&str, f32)],
        titulos: &[String],
    ) -> Result<Vec<Option<Cercano>>, String> {
        if titulos.is_empty() || significados.len() < 2 {
            return Ok(vec![None; titulos.len()]);
        }
        let (base_url, clave) = self.asegurar_en_marcha().await?;
        self.marcar_uso();
        let operacion = async {
            // Siempre son los mismos: se piden una vez.
            let guardados = bloquear(&self.inner.significados).clone();
            let suyos = match guardados.filter(|s| s.len() == significados.len()) {
                Some(suyos) => suyos,
                None => {
                    let mut suyos = Vec::with_capacity(significados.len());
                    for lote in significados.chunks(TAMANO_LOTE) {
                        let textos: Vec<String> = lote
                            .iter()
                            .map(|(que, _)| formatear_consulta(que))
                            .collect();
                        suyos.extend(
                            self.pedir_lote(&base_url, clave.as_deref(), &textos)
                                .await?,
                        );
                    }
                    if suyos.len() != significados.len() {
                        return Err("el servidor no devolvió todos los significados".to_owned());
                    }
                    suyos.iter_mut().for_each(|v| normalizar_l2(v));
                    let suyos = Arc::new(suyos);
                    *bloquear(&self.inner.significados) = Some(Arc::clone(&suyos));
                    suyos
                }
            };
            let titulos = self
                .vectores_de(&base_url, clave.as_deref(), titulos)
                .await?;
            self.marcar_uso();
            Ok(titulos
                .into_iter()
                .map(|t| {
                    let t = t?;
                    let (mut mejor, mut segundo) = ((0, f32::MIN), (0, f32::MIN));
                    for (i, (s, (_, corriente))) in suyos.iter().zip(significados).enumerate() {
                        let pasa = coseno(s, &t) - corriente;
                        if pasa > mejor.1 {
                            segundo = mejor;
                            mejor = (i, pasa);
                        } else if pasa > segundo.1 {
                            segundo = (i, pasa);
                        }
                    }
                    Some(Cercano {
                        cuales: [mejor.0, segundo.0],
                        pasa: mejor.1,
                        ventaja: mejor.1 - segundo.1,
                    })
                })
                .collect())
        };
        tokio::time::timeout(TIMEOUT_AFINIDAD, operacion)
            .await
            .map_err(|_| "el orden por significado ha tardado demasiado".to_owned())?
    }

    /// Apaga el subproceso `llama-server` si está en marcha, conservando los archivos instalados. Dice si lo estaba.
    pub fn apagar(&self) -> bool {
        let proceso = bloquear(&self.inner.proceso).take();
        let habia = proceso.is_some();
        if let Some(mut proc) = proceso {
            proc.detener();
        }
        *bloquear(&self.inner.estado) = EstadoSignificado::Falta;
        let mut vigia = bloquear(&self.inner.vigia_gen);
        vigia.0 = false;
        vigia.1 = vigia.1.wrapping_add(1);
        habia
    }

    /// Lo apaga y espera a que suelte la memoria: quien va a cargar otro modelo la mira en ese momento. Mientras viva lo que
    /// devuelve no vuelve a arrancar.
    pub async fn apartar(&self) -> Apartado {
        /// El vigilante le da quince segundos a su hijo; lo normal es menos de uno.
        const PLAZO: Duration = Duration::from_secs(5);
        self.inner.apartado.fetch_add(1, Ordering::AcqRel);
        let apartado = Apartado(Arc::clone(&self.inner));
        let proceso = bloquear(&self.inner.proceso).take();
        if let Some(mut p) = proceso {
            p.detener();
            let _ = tokio::time::timeout(PLAZO, p.proceso.wait()).await;
            *bloquear(&self.inner.estado) = EstadoSignificado::Falta;
        }
        let mut vigia = bloquear(&self.inner.vigia_gen);
        vigia.0 = false;
        vigia.1 = vigia.1.wrapping_add(1);
        apartado
    }

    /// PID del proceso vigilante/servidor activo, si existe (útil para medir memoria en pruebas).
    #[cfg(test)]
    fn pid_activo(&self) -> Option<u32> {
        bloquear(&self.inner.proceso)
            .as_ref()
            .and_then(|p| p.proceso.id())
    }

    async fn asegurar_en_marcha(&self) -> Result<(String, Option<String>), String> {
        if let Some(ext) = bloquear(&self.inner.externo).clone() {
            return Ok((ext.base_url, ext.clave));
        }
        if self.inner.apartado.load(Ordering::Acquire) > 0 {
            return Err(APARTADO.to_owned());
        }
        {
            let mut guard = bloquear(&self.inner.proceso);
            if let Some(p) = guard.as_mut()
                && p.vivo()
            {
                p.ultimo_uso = Instant::now();
                return Ok((p.base_url.clone(), Some(p.clave.clone())));
            }
        }
        self.preparar(|_| {}).await?;
        let guard = bloquear(&self.inner.proceso);
        let Some(p) = guard.as_ref() else {
            return Err("el orden por significado no ha llegado a arrancar".to_owned());
        };
        Ok((p.base_url.clone(), Some(p.clave.clone())))
    }

    async fn pedir_lote(
        &self,
        base_url: &str,
        clave: Option<&str>,
        textos: &[String],
    ) -> Result<Vec<Vec<f32>>, String> {
        let url = format!("{}/v1/embeddings", base_url.trim_end_matches('/'));
        let cuerpo = serde_json::json!({
            "model": MODELO_NOMBRE,
            "input": textos,
        });
        let mut req = self.inner.http.post(&url).json(&cuerpo);
        if let Some(k) = clave {
            req = req.bearer_auth(k);
        }
        let resp = req.send().await.map_err(|e| {
            format!(
                "no se pudo hablar con el orden por significado: {}",
                e.without_url()
            )
        })?;
        if !resp.status().is_success() {
            return Err(format!(
                "el orden por significado ha contestado con un error {}",
                resp.status().as_u16()
            ));
        }
        let mut parsed: RespuestaEmbeddings = resp.json().await.map_err(|e| {
            format!("el orden por significado ha contestado algo que no se entiende: {e}")
        })?;
        // Preserva el orden original aunque el servidor devuelva índices desordenados.
        parsed.data.sort_by_key(|d| d.index);
        Ok(parsed.data.into_iter().map(|d| d.embedding).collect())
    }

    async fn comprobar_externo(&self, ext: &ServicioExterno) -> bool {
        let url = format!("{}/v1/embeddings", ext.base_url.trim_end_matches('/'));
        let mut req = self.inner.http.post(&url).json(&serde_json::json!({
            "model": MODELO_NOMBRE,
            "input": [formatear_consulta("prueba")],
        }));
        if let Some(k) = ext.clave.as_deref() {
            req = req.bearer_auth(k);
        }
        req.send().await.is_ok_and(|r| r.status().is_success())
    }

    fn proceso_vivo(&self) -> bool {
        let mut guard = bloquear(&self.inner.proceso);
        match guard.as_mut() {
            Some(p) => p.vivo(),
            None => false,
        }
    }

    fn marcar_uso(&self) {
        let ahora = Instant::now();
        *bloquear(&self.inner.ultimo_uso) = ahora;
        if let Some(p) = bloquear(&self.inner.proceso).as_mut() {
            p.ultimo_uso = ahora;
        }
    }

    fn iniciar_vigia_inactividad(&self) {
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let generacion = {
            let mut actual = bloquear(&self.inner.vigia_gen);
            if actual.0 {
                return;
            }
            actual.0 = true;
            actual.1 = actual.1.wrapping_add(1);
            actual.1
        };

        let clon = self.clone();
        handle.spawn(async move {
            loop {
                // Se despierta una vez, cuando toque apagarlo.
                let usado = *bloquear(&clon.inner.ultimo_uso);
                tokio::time::sleep_until((usado + ESPERA_INACTIVIDAD).into()).await;
                {
                    let actual = bloquear(&clon.inner.vigia_gen);
                    if !actual.0 || actual.1 != generacion {
                        break;
                    }
                }
                let inactivo = *bloquear(&clon.inner.ultimo_uso) == usado;
                if inactivo {
                    let habia = bloquear(&clon.inner.proceso).take();
                    if let Some(mut p) = habia {
                        p.detener();
                        *bloquear(&clon.inner.estado) = EstadoSignificado::Falta;
                    }
                    let mut actual = bloquear(&clon.inner.vigia_gen);
                    if actual.1 == generacion {
                        actual.0 = false;
                    }
                    break;
                }
            }
        });
    }

    fn actualizar_estado(
        &self,
        nuevo: EstadoSignificado,
        avisar: &(impl Fn(EstadoSignificado) + Send + Sync),
    ) {
        *bloquear(&self.inner.estado) = nuevo.clone();
        avisar(nuevo);
    }

    fn registrar_fallo(
        &self,
        motivo: String,
        avisar: &(impl Fn(EstadoSignificado) + Send + Sync),
    ) -> String {
        undaload_sistema::diario::anotar("significado", &motivo);
        self.actualizar_estado(EstadoSignificado::Fallo(motivo.clone()), avisar);
        motivo
    }
}

/// Prefijo oficial de consulta para EmbeddingGemma 2 (`SearchQuery`).
#[must_use]
pub fn formatear_consulta(consulta: &str) -> String {
    format!("task: search result | query: {}", consulta.trim())
}

/// Prefijo oficial de documento para EmbeddingGemma 2 (`Document`).
#[must_use]
pub fn formatear_documento(titulo: &str) -> String {
    format!("title: none | text: {}", titulo.trim())
}

/// Normalización L2 en sitio (si la norma es cero, deja el vector intacto).
pub fn normalizar_l2(vector: &mut [f32]) {
    let suma: f64 = vector.iter().map(|&x| f64::from(x) * f64::from(x)).sum();
    let norma = suma.sqrt();
    if norma <= 0.0 || !norma.is_finite() {
        return;
    }
    let inv = (1.0 / norma) as f32;
    for x in vector {
        *x *= inv;
    }
}

fn pieza_modelo() -> Pieza {
    Pieza {
        destino: PathBuf::from(MODELO_ARCHIVO),
        url: format!(
            "https://huggingface.co/ggml-org/embeddinggemma-2-GGUF/resolve/{MODELO_REVISION}/{MODELO_ARCHIVO}"
        ),
        espejos: Vec::new(),
        tambien: &[],
        bytes: MODELO_BYTES,
        sha256: MODELO_SHA256.into(),
    }
}

/// Pide un significado a ese `llama-server` con el modelo que haya en `pesos`, que solo se lee.
pub(crate) async fn ensayar(trabajo: &Path, motor: &Path, pesos: &Path) -> Result<(), String> {
    let modelo = ruta_pesos(pesos);
    if !modelo.is_file() {
        return Err("en este Mac no está el modelo del índice para probarlo".to_owned());
    }
    let red = Red::nueva(|c| Ok((c.build()?, Box::pin(std::future::pending()))));
    Significado::nuevo(trabajo.to_owned(), red)
        .contesta_con(motor, &modelo)
        .await
}

fn ruta_pesos(carpeta: &Path) -> PathBuf {
    carpeta.join(MODELO_ARCHIVO)
}

async fn arrancar_llama_server(
    carpeta: &Path,
    motor_dir: &Path,
    pesos: &Path,
) -> Result<ProcesoLocal, String> {
    tokio::fs::create_dir_all(carpeta)
        .await
        .map_err(|e| format!("carpeta de significado: {e}"))?;
    let suyo = servidor::en_un_puerto(async |puerto| {
        let puerto = puerto.map_err(|e| format!("no se pudo reservar puerto local: {e}"))?;
        arrancar_en(carpeta, motor_dir, pesos, puerto).await
    });
    suyo.await?.ok_or_else(|| {
        format!(
            "el orden por significado no contesta: {}",
            servidor::PUERTO_AJENO
        )
    })
}

/// Nada, si otro programa se ha quedado con ese puerto.
async fn arrancar_en(
    carpeta: &Path,
    motor_dir: &Path,
    pesos: &Path,
    puerto: u16,
) -> Result<Option<ProcesoLocal>, String> {
    let clave = servidor::clave_nueva()
        .await
        .map_err(|e| format!("no se pudo generar la clave: {e}"))?;

    let (registro, salida) = Registro::nuevo(&carpeta.join("llama-server.log"))
        .map_err(|e| format!("no se pudo crear log de llama-server: {e}"))?;
    let salida_err = salida
        .try_clone()
        .map_err(|e| format!("no se pudo clonar log: {e}"))?;

    // Recibe títulos que escriben otros: va encerrado, como los demás.
    let mut orden = servidor::caja_llama(motor_dir, &[pesos], puerto)
        .map_err(|e| format!("no se pudo encerrar llama-server: {e}"))?;
    orden
        .args(["--embeddings", "--pooling", "mean", "-m"])
        .arg(pesos)
        .args(["--alias", MODELO_NOMBRE, "--host", "127.0.0.1"])
        .args(["--port", &puerto.to_string()])
        .args(["--ctx-size", "2048", "--batch-size", "512"])
        .args(["--ubatch-size", "512", "--parallel", "1", "--no-webui"])
        // Solo errores: al rechazar una petición mal hecha apunta un trozo de lo que se buscaba.
        .args(["--log-verbosity", "1"]);
    let proceso = servidor::vigilada(&orden)
        .env("LLAMA_API_KEY", &clave)
        .stdout(salida)
        .stderr(salida_err)
        .spawn()
        .map_err(|e| format!("no se pudo arrancar el orden por significado: {e}"))?;

    // Desde ya con dueño: si se cancela la espera o tarda demasiado, al soltarlo se apaga con TERM.
    // Matar al vigilante dejaría suelto al servidor.
    let mut propio = ProcesoLocal {
        proceso,
        base_url: format!("http://127.0.0.1:{puerto}"),
        clave,
        ultimo_uso: Instant::now(),
        registro,
    };
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(2))
        .build()
        .map_err(|e| format!("cliente HTTP de espera: {e}"))?;
    let limite = tokio::time::Instant::now() + ESPERA_ARRANQUE;

    loop {
        if let Some(status) = propio
            .proceso
            .try_wait()
            .map_err(|e| format!("comprobando llama-server: {e}"))?
        {
            let texto = propio.registro.ultimo();
            if servidor::sin_puerto(puerto, &texto) {
                return Ok(None);
            }
            return Err(servidor::ultima_linea(&texto).unwrap_or_else(|| {
                format!("el orden por significado se ha cerrado al arrancar ({status})")
            }));
        }
        let Ok(suyo) = servidor::atiende_el_nuestro(puerto, &propio.proceso).await else {
            return Ok(None);
        };
        let listo = suyo
            && http
                .get(format!("{}/health", propio.base_url))
                .send()
                .await
                .is_ok_and(|r| r.status().is_success());
        if listo {
            propio.ultimo_uso = Instant::now();
            return Ok(Some(propio));
        }
        if tokio::time::Instant::now() > limite {
            return Err("el orden por significado tarda demasiado en arrancar".to_owned());
        }
        // Con el modelo en la memoria del disco tarda un segundo: alguien está esperando sus resultados.
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn bloquear<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    match m.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn coseno_cubre_identicos_ortogonales_opuestos_y_cero() {
        assert!((coseno(&[1.0, 0.0], &[1.0, 0.0]) - 1.0).abs() < 1e-6);
        assert!((coseno(&[1.0, 0.0], &[0.0, 1.0])).abs() < 1e-6);
        assert!((coseno(&[1.0, 0.0], &[-1.0, 0.0]) + 1.0).abs() < 1e-6);
        assert!((coseno(&[1.0, 1.0], &[1.0, 1.0]) - 1.0).abs() < 1e-6);
        assert_eq!(coseno(&[], &[1.0]), 0.0, "vectores vacíos → 0");
        assert_eq!(coseno(&[1.0], &[1.0, 2.0]), 0.0, "longitudes distintas → 0");
    }

    #[test]
    fn prefijos_oficiales_embeddinggemma_2() {
        assert_eq!(
            formatear_consulta("película muda de vampiros"),
            "task: search result | query: película muda de vampiros"
        );
        assert_eq!(
            formatear_documento("Nosferatu (1922) 1080p"),
            "title: none | text: Nosferatu (1922) 1080p"
        );
    }

    #[test]
    fn normalizacion_l2_y_cache_lru() {
        let mut v = vec![3.0_f32, 4.0];
        normalizar_l2(&mut v);
        assert!((v[0] - 0.6).abs() < 1e-6);
        assert!((v[1] - 0.8).abs() < 1e-6);

        let mut cero = vec![0.0_f32, 0.0];
        normalizar_l2(&mut cero);
        assert_eq!(cero, vec![0.0, 0.0]);

        let mut cache = CacheLru::nueva(2);
        cache.insertar("a".into(), vec![1.0]);
        cache.insertar("b".into(), vec![2.0]);
        assert_eq!(cache.obtener("a"), Some(vec![1.0]));
        cache.insertar("c".into(), vec![3.0]);
        assert_eq!(cache.len(), 2);
        assert!(cache.obtener("b").is_none(), "b debe expulsarse por LRU");
        assert!(cache.obtener("a").is_some());
    }

    #[tokio::test]
    async fn afinidad_en_lotes_clave_bearer_y_cache_lru_sin_red() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let llamadas = Arc::new(AtomicUsize::new(0));
        let auth_ok = Arc::new(AtomicUsize::new(0));
        let ll = Arc::clone(&llamadas);
        let ao = Arc::clone(&auth_ok);

        let srv = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                ll.fetch_add(1, Ordering::SeqCst);
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                let mut content_len = 0usize;
                loop {
                    let n = sock.read(&mut tmp).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let cab = String::from_utf8_lossy(&buf[..pos]);
                        if cab
                            .to_ascii_lowercase()
                            .contains("authorization: bearer secreta123")
                        {
                            ao.fetch_add(1, Ordering::SeqCst);
                        }
                        for line in cab.lines() {
                            if let Some(v) =
                                line.to_ascii_lowercase().strip_prefix("content-length:")
                            {
                                content_len = v.trim().parse().unwrap_or(0);
                            }
                        }
                        let body_start = pos + 4;
                        if buf.len() >= body_start + content_len {
                            break;
                        }
                    }
                }
                let body_bytes = buf
                    .windows(4)
                    .position(|w| w == b"\r\n\r\n")
                    .map(|p| &buf[p + 4..])
                    .unwrap_or(&[]);
                let req: serde_json::Value =
                    serde_json::from_slice(body_bytes).unwrap_or(serde_json::json!({}));
                let inputs = req["input"].as_array().cloned().unwrap_or_default();
                let data: Vec<serde_json::Value> = inputs
                    .iter()
                    .enumerate()
                    .map(|(i, val)| {
                        let t = val.as_str().unwrap_or("").to_lowercase();
                        let emb = if t.contains("vampir") || t.contains("nosferatu") {
                            vec![1.0, 0.0, 0.0]
                        } else {
                            vec![0.0, 1.0, 0.0]
                        };
                        serde_json::json!({ "object": "embedding", "index": i, "embedding": emb })
                    })
                    .collect();
                let resp_body =
                    serde_json::to_vec(&serde_json::json!({ "object": "list", "data": data }))
                        .expect("json");
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    resp_body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
                let _ = sock.write_all(&resp_body).await;
            }
        });

        let sig = Significado::nuevo(
            std::env::temp_dir().join("undaload-sig-mock"),
            Red::de_pruebas(),
        );
        sig.usar_servicio(
            format!("http://127.0.0.1:{port}"),
            Some("secreta123".into()),
        );
        let titulos = vec![
            "Nosferatu (1922) 1080p".to_owned(),
            "Fast & Furious 9".to_owned(),
        ];
        let scores1 = sig
            .afinidad("película muda de vampiros", &titulos)
            .await
            .expect("afinidad 1");
        assert!(scores1[0] > scores1[1], "{scores1:?}");
        assert_eq!(
            llamadas.load(Ordering::SeqCst),
            2,
            "1 query + 1 lote de docs"
        );
        assert_eq!(auth_ok.load(Ordering::SeqCst), 2, "Bearer enviado en todas");

        // Segunda llamada con los mismos títulos: la caché LRU evita pedir los documentos otra vez.
        let scores2 = sig
            .afinidad("película muda de vampiros", &titulos)
            .await
            .expect("afinidad 2");
        assert_eq!(scores1, scores2);
        assert_eq!(
            llamadas.load(Ordering::SeqCst),
            3,
            "solo debe pedir la query"
        );

        // De cuál se acerca más cada título. Los significados se piden una vez, y los títulos ya se tienen.
        for _ in 0..2 {
            let cerca = sig
                .mas_cercano(&[("coches", 0.2), ("vampiros", 0.1)], &titulos)
                .await
                .expect("más cercano");
            let cuales: Vec<[usize; 2]> = cerca.iter().flatten().map(|c| c.cuales).collect();
            assert_eq!(cuales, [[1, 0], [0, 1]]);
            let Cercano { pasa, ventaja, .. } = cerca[0].expect("Nosferatu tiene vector");
            assert!(
                (pasa - 0.9).abs() < 1e-3,
                "lo corriente se descuenta: {pasa}"
            );
            assert!((ventaja - 1.1).abs() < 1e-3, "{ventaja}");
        }
        assert_eq!(
            llamadas.load(Ordering::SeqCst),
            4,
            "una más, la de los significados"
        );

        srv.abort();
    }

    /// Prueba en vivo de calidad y velocidad con `llama-server` (`b13583`) y
    /// `embeddinggemma-2-Q8_0.gguf` reales, usando `PATH=/usr/bin:/bin`.
    #[tokio::test]
    #[ignore]
    async fn en_vivo_calidad_memoria_y_velocidad_60_titulos() {
        let dir = std::env::temp_dir().join("undaload-significado-vivo");
        let sig = Significado::nuevo(dir.clone(), Red::de_pruebas());
        let t_prep = Instant::now();
        sig.preparar(|ev| {
            if !matches!(ev, EstadoSignificado::Preparando(p) if p > 0.0 && p < 0.8) {
                println!("[Significado] {ev:?}");
            }
        })
        .await
        .expect("preparar significado");
        println!(
            "Preparación completada en {:.2}s",
            t_prep.elapsed().as_secs_f32()
        );

        // Mide memoria RSS real de llama-server (hijo del vigilante).
        if let Some(pid) = sig.pid_activo()
            && let Ok(out) = std::process::Command::new("/bin/ps")
                .args(["-axo", "pid=,ppid=,rss=,comm="])
                .output()
        {
            let pid_s = pid.to_string();
            let lineas: Vec<String> = String::from_utf8_lossy(&out.stdout)
                .lines()
                .filter(|l| {
                    let cols: Vec<&str> = l.split_whitespace().collect();
                    cols.first() == Some(&pid_s.as_str())
                        || cols.get(1) == Some(&pid_s.as_str())
                        || l.contains("llama-server")
                })
                .map(str::to_owned)
                .collect();
            println!(
                "Memoria procesos (pid, ppid, rss KiB, comm):\n{}",
                lineas.join("\n")
            );
        }

        let mut titulos: Vec<String> = vec![
            "Nosferatu (1922) Restored 1080p BluRay".to_owned(),
            "Fast & Furious 10 2023 2160p HDR".to_owned(),
            "Don Quijote de la Mancha - Miguel de Cervantes EPUB".to_owned(),
            "Minecraft Java Edition v1.21.4".to_owned(),
        ];
        for i in 0..56 {
            titulos.push(format!(
                "Release.Generico.S0{}E{:02}.1080p.WEB-DL.x264-GRP{}",
                (i % 5) + 1,
                (i % 24) + 1,
                i
            ));
        }
        assert_eq!(titulos.len(), 60);

        let t_frio = Instant::now();
        let a_vamp = sig
            .afinidad("película muda de vampiros", &titulos)
            .await
            .expect("vampiros");
        let ms_frio = t_frio.elapsed().as_millis();

        let t_caliente = Instant::now();
        let a_vamp2 = sig
            .afinidad("película muda de vampiros", &titulos)
            .await
            .expect("vampiros caliente");
        let ms_caliente = t_caliente.elapsed().as_millis();

        let a_quij = sig
            .afinidad("el libro del hidalgo de la Mancha", &titulos)
            .await
            .expect("quijote");
        let a_mine = sig
            .afinidad("juego de construir con bloques", &titulos)
            .await
            .expect("minecraft");

        println!(
            "Vampiros: Nosferatu={:.4} vs Fast&Furious={:.4} | frío={ms_frio} ms | caliente={ms_caliente} ms",
            a_vamp[0], a_vamp[1]
        );
        println!(
            "Quijote:  Don Quijote={:.4} vs Fast&Furious={:.4} vs Ruido[4]={:.4}",
            a_quij[2], a_quij[1], a_quij[4]
        );
        println!(
            "Bloques:  Minecraft={:.4} vs Nosferatu={:.4} vs Ruido[4]={:.4}",
            a_mine[3], a_mine[0], a_mine[4]
        );

        assert!(
            a_vamp[0] > a_vamp[1],
            "Nosferatu debe superar a Fast & Furious"
        );
        assert!(a_vamp2[0] > a_vamp2[1]);
        assert!(
            a_quij[2] > a_quij[1] && a_quij[2] > a_quij[4],
            "Don Quijote debe ganar"
        );
        assert!(
            a_mine[3] > a_mine[0] && a_mine[3] > a_mine[4],
            "Minecraft debe ganar"
        );
        assert!(
            ms_caliente < 1000,
            "en caliente debe bajar de 1 s: {ms_caliente} ms"
        );

        // Verifica que llama-server también arranca bajo PATH=/usr/bin:/bin.
        sig.apagar();
        let (_, motor) = sig.taller().puesto().expect("instalado");
        let ver = std::process::Command::new(motor.join("llama-server"))
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", "/tmp")
            .env("DYLD_LIBRARY_PATH", &motor)
            .arg("--version")
            .output()
            .expect("llama-server --version con PATH mínimo");
        assert!(
            ver.status.success(),
            "falló con PATH=/usr/bin:/bin: {ver:?}"
        );
    }

    #[tokio::test]
    async fn vectores_documentos_no_descarga_si_falta_y_respeta_corte_y_lru() {
        let dir =
            std::env::temp_dir().join(format!("undaload-sig-sin-modelo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let sig = Significado::nuevo(dir.clone(), Red::de_pruebas());
        assert!(!sig.instalado());
        assert!(!sig.en_marcha());
        assert!(sig.vector_consulta("eclipses").await.is_err());
        let corte = AtomicBool::new(false);
        assert!(
            sig.vectores_documentos(&["hola mundo".into()], &corte)
                .await
                .is_err()
        );
        assert!(!dir.exists(), "no debe crear carpeta ni bajar el modelo");

        // Con servicio simulado: no contamina la caché LRU de títulos y respeta `corte`.
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let srv = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                let mut content_len = 0usize;
                loop {
                    let n = sock.read(&mut tmp).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let cab = String::from_utf8_lossy(&buf[..pos]);
                        for line in cab.lines() {
                            if let Some(v) =
                                line.to_ascii_lowercase().strip_prefix("content-length:")
                            {
                                content_len = v.trim().parse().unwrap_or(0);
                            }
                        }
                        if buf.len() >= pos + 4 + content_len {
                            break;
                        }
                    }
                }
                let body_bytes = buf
                    .windows(4)
                    .position(|w| w == b"\r\n\r\n")
                    .map(|p| &buf[p + 4..])
                    .unwrap_or(&[]);
                let req: serde_json::Value =
                    serde_json::from_slice(body_bytes).unwrap_or(serde_json::json!({}));
                let inputs = req["input"].as_array().cloned().unwrap_or_default();
                let data: Vec<serde_json::Value> = inputs
                    .iter()
                    .enumerate()
                    .map(|(i, _)| {
                        serde_json::json!({ "object": "embedding", "index": i, "embedding": [3.0, 4.0] })
                    })
                    .collect();
                let resp_body =
                    serde_json::to_vec(&serde_json::json!({ "object": "list", "data": data }))
                        .expect("json");
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    resp_body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
                let _ = sock.write_all(&resp_body).await;
            }
        });
        sig.usar_servicio(format!("http://127.0.0.1:{port}"), None);
        assert!(sig.instalado());
        assert!(sig.en_marcha());
        let antes = bloquear(&sig.inner.cache).len();
        let docs: Vec<String> = (0..20).map(|i| format!("trozo de prueba {i}")).collect();
        let vecs = sig.vectores_documentos(&docs, &corte).await.expect("vecs");
        assert_eq!(vecs.len(), 20);
        assert!((vecs[0][0] - 0.6).abs() < 1e-6);
        assert_eq!(
            bloquear(&sig.inner.cache).len(),
            antes,
            "no debe contaminar la caché LRU de títulos"
        );
        corte.store(true, Ordering::Relaxed);
        assert_eq!(
            sig.vectores_documentos(&docs, &corte).await.unwrap_err(),
            "cancelado"
        );
        srv.abort();
    }

    /// Encendido y sin que nadie buscara era casi todo lo que gastaba la app escondida.
    #[tokio::test]
    async fn al_abrir_la_app_se_mira_que_este_puesto_y_no_arranca() {
        let dir = std::env::temp_dir().join(format!("undaload-sig-puesto-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let motor = dir.join("llama-b13583");
        std::fs::create_dir_all(&motor).expect("carpeta");
        std::fs::write(motor.join("llama-server"), b"#!/bin/sh\n").expect("servidor");
        let pesos = std::fs::File::create(ruta_pesos(&dir)).expect("modelo");
        pesos.set_len(MODELO_BYTES).expect("con su tamaño");
        let sig = Significado::nuevo(dir.clone(), Red::de_pruebas());
        sig.con_sistema(SistemaMac::nuevo(
            VersionMac::nueva(27, 2, 1),
            undaload_sistema::Arquitectura::Arm64,
        ));
        assert!(sig.instalado());
        let dicho = Mutex::new(Vec::new());
        sig.instalar(|estado| bloquear(&dicho).push(estado))
            .await
            .expect("no falta nada");
        assert_eq!(*bloquear(&dicho), [EstadoSignificado::Listo]);
        assert!(!sig.en_marcha());
        assert!(
            !dir.join("llama-server.log").exists(),
            "ni se ha intentado arrancar"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn significado_no_descarga_en_intel_ni_antes_de_macos_13_3() {
        use undaload_sistema::Arquitectura;
        for (v, arq, debe_rechazar) in [
            ((13, 0, 0), Arquitectura::Arm64, true),
            ((13, 2, 9), Arquitectura::Arm64, true),
            ((13, 3, 0), Arquitectura::Arm64, false),
            ((14, 0, 0), Arquitectura::Arm64, false),
            ((15, 0, 0), Arquitectura::Arm64, false),
            ((26, 4, 0), Arquitectura::Arm64, false),
            ((27, 2, 1), Arquitectura::Arm64, false),
            ((13, 0, 0), Arquitectura::X86_64, true),
            ((14, 8, 0), Arquitectura::X86_64, true),
            ((15, 0, 0), Arquitectura::X86_64, true),
            ((26, 4, 0), Arquitectura::X86_64, true),
            ((27, 2, 1), Arquitectura::X86_64, true),
        ] {
            let sistema = SistemaMac::nuevo(VersionMac::nueva(v.0, v.1, v.2), arq);
            assert_eq!(
                Significado::motivo_incompatible(sistema).is_some(),
                debe_rechazar,
                "fallo para {v:?} {arq:?}"
            );
            if debe_rechazar {
                let dir = std::env::temp_dir().join(format!(
                    "undaload-sig-incomp-{}-{}-{}-{}",
                    std::process::id(),
                    v.0,
                    v.1,
                    arq.nombre().replace(' ', "_")
                ));
                let _ = std::fs::remove_dir_all(&dir);
                let sig = Significado::nuevo(dir.clone(), Red::de_pruebas());
                sig.con_sistema(sistema);
                let res = sig.preparar(|_| {}).await;
                assert!(res.is_err());
                assert!(matches!(sig.estado(), EstadoSignificado::NoCompatible(_)));
                assert!(
                    !dir.exists(),
                    "no debía crear carpeta ni descargar para {v:?} {arq:?}"
                );
            }
        }
    }
}
