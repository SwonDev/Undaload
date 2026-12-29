//! Descarga en paralelo por rangos (`Accept-Ranges: bytes`), reanudación y coherencia entre partes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use reqwest::StatusCode;
use serde_json::{Value, json};

use super::red::{Clientes, error_http_transitorio};
use super::relevo::{OTRO_ARCHIVO, motivo_perdido, rechazo};
use super::respuesta::{
    MetadatosRespuesta, consta_que_es_igual, enlace_perdido, es_otra_version,
    es_pagina_y_no_archivo, validadores_coherentes,
};
use super::ritmo::Ritmo;
use super::rutas::ruta_parcial_de;
use super::{
    Directas, ErrorIntento, MAX_PARTES, TIMEOUT_LECTURA, bloquear, error_io_directa,
    serializar_estado, servidor_de,
};
use crate::linea::Linea;
use crate::salud::se_arregla_esperando;

/// Tamaño del búfer en memoria por parte antes de volcar con `write_at`.
const BUF_PARTE_BYTES: usize = 256 * 1024;

/// Rango inclusivo `[inicio, fin]` y progreso sincronizado de una parte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ParteDirecta {
    pub(super) indice: usize,
    pub(super) inicio: u64,
    pub(super) fin: u64,
    pub(super) descargado: u64,
    pub(super) terminada: bool,
}

impl ParteDirecta {
    pub(super) fn longitud(&self) -> u64 {
        self.fin.saturating_sub(self.inicio).saturating_add(1)
    }

    pub(super) fn siguiente_byte(&self) -> u64 {
        self.inicio.saturating_add(self.descargado)
    }

    pub(super) fn a_json(&self) -> Value {
        json!({
            "indice": self.indice,
            "inicio": self.inicio,
            "fin": self.fin,
            "descargado": self.descargado,
            "terminada": self.terminada,
        })
    }

    pub(super) fn desde_json(v: &Value) -> Option<Self> {
        let indice = v.get("indice")?.as_u64()? as usize;
        let inicio = v.get("inicio")?.as_u64()?;
        let fin = v.get("fin")?.as_u64()?;
        let descargado = v.get("descargado")?.as_u64()?;
        let terminada = v.get("terminada").and_then(Value::as_bool).unwrap_or(false);
        if inicio > fin {
            return None;
        }
        let len = fin.saturating_sub(inicio).saturating_add(1);
        if descargado > len {
            return None;
        }
        Some(Self {
            indice,
            inicio,
            fin,
            descargado,
            terminada: terminada && descargado == len,
        })
    }
}

/// Resultado interno de intentar bajar por partes: o termina, o cae a conexión única.
pub(super) enum ResultadoPartes {
    Completa,
    VolverASimple(String),
    /// El servidor contesta 403 a cualquier trozo, por pequeño que sea. No dice nada del archivo
    /// entero, que se puede pedir sin rangos.
    SinTrozos,
}

/// Trozos que se prueban cuando el servidor contesta 403 a uno mayor. Algunos no admiten más de unos
/// megas de una vez, y el enlace vale (aria2 #1627).
pub(super) const TROZO_MINIMO: u64 = 1 << 20;
const TROZOS_MENORES: [u64; 3] = [16 << 20, 4 << 20, TROZO_MINIMO];

/// Lo mínimo que se le quita a otra conexión: por menos no compensa abrir una petición.
const REPARTO_MINIMO: u64 = 256 * 1024;

/// Lo que cuesta empezar otra petición, a ojo: si a quien baja le queda menos que esto, se le deja.
const ARRANQUE: f64 = 0.3;

/// Cada cuánto se cuenta cómo va, y cada cuánto se apunta en el disco. Esperar al disco cuesta, y más
/// si se hace a cada momento: si la app desaparece se vuelve a bajar, como mucho, lo último.
const RITMO: Duration = Duration::from_millis(200);
pub(super) const APUNTAR_CADA: Duration = Duration::from_secs(2);

/// Cada cuánto se mira si conviene abrir más conexiones.
const LATIDO: Duration = Duration::from_millis(50);

/// Conexiones a las que se llega con un servidor, entre todo lo que se baje de él, si con más se baja más
/// deprisa.
const CONEXIONES_TOPE: usize = 16;
/// Lo que tiene que mejorar para seguir abriendo.
const MEJORA: f64 = 1.15;

/// Parámetros de una descarga dividida en partes.
#[derive(Clone)]
pub(super) struct ContextoPartes<'a> {
    pub(super) id: &'a str,
    pub(super) url_archivo: &'a str,
    pub(super) carpeta: &'a Path,
    pub(super) ruta_final: PathBuf,
    pub(super) total: u64,
    pub(super) partes_iniciales: Vec<ParteDirecta>,
    pub(super) etag_ref: Option<String>,
    pub(super) lm_ref: Option<String>,
    pub(super) motivo_html: &'a str,
    /// Se pueden abrir más conexiones si ayudan. No en un alojamiento, que las cuenta.
    pub(super) crecer: bool,
    /// Otras direcciones del mismo archivo.
    pub(super) espejos: Vec<String>,
}

/// Una de las direcciones de las que se baja.
struct Fuente {
    url: String,
    /// No sirve: no contesta, no da trozos o no consta que tenga lo mismo.
    descartada: AtomicBool,
}

/// Quién baja cada parte.
struct Trabajo {
    /// Hasta dónde ha leído, que va por delante de lo escrito.
    leido: u64,
    desde: Instant,
    leido_al_empezar: u64,
}

impl Trabajo {
    /// Bytes por segundo de esta petición, si ya dice algo.
    fn velocidad(&self) -> Option<f64> {
        let segundos = self.desde.elapsed().as_secs_f64();
        (segundos >= ARRANQUE).then(|| (self.leido - self.leido_al_empezar) as f64 / segundos)
    }
}

/// Las partes y quién lleva cada una. Aquí se reparten: quien acaba ayuda a quien va más atrasado.
struct Reparto {
    partes: Vec<ParteDirecta>,
    trabajos: HashMap<usize, Trabajo>,
    /// Alguien que lo está viendo espera por la que empieza aquí.
    urge: Option<u64>,
}

impl Reparto {
    /// Una parte para quien no tiene; `None` si no queda nada que merezca la pena.
    fn tomar(&mut self, mia: Option<f64>) -> Option<ParteDirecta> {
        let urge = self.urge;
        let libre = self
            .partes
            .iter()
            .filter(|p| !p.terminada && !self.trabajos.contains_key(&p.indice))
            .min_by_key(|p| (Some(p.siguiente_byte()) != urge, p.inicio))
            .cloned();
        let parte = match libre {
            Some(parte) => parte,
            None => self.partir(mia)?,
        };
        let leido = parte.siguiente_byte();
        self.trabajos.insert(
            parte.indice,
            Trabajo {
                leido,
                desde: Instant::now(),
                leido_al_empezar: leido,
            },
        );
        Some(parte)
    }

    /// Le quita el final a la que más va a tardar, para que las dos acaben a la vez. `mia` es la
    /// velocidad de quien viene a ayudar.
    fn partir(&mut self, mia: Option<f64>) -> Option<ParteDirecta> {
        let (indice, falta, suya) = self
            .partes
            .iter()
            .filter_map(|p| {
                let t = self.trabajos.get(&p.indice)?;
                let falta = (p.fin + 1).saturating_sub(t.leido);
                Some((p.indice, falta, t.velocidad()))
            })
            .max_by(|a, b| {
                let tarda = |(_, falta, v): &(usize, u64, Option<f64>)| {
                    *falta as f64 / v.unwrap_or(f64::INFINITY).max(1.0)
                };
                tarda(a).total_cmp(&tarda(b)).then(a.1.cmp(&b.1))
            })?;
        if suya.is_some_and(|v| falta as f64 / v.max(1.0) < ARRANQUE * 2.0) {
            return None;
        }
        // Sin saber cómo va cada una, por la mitad.
        let suyo = match (suya, mia) {
            (Some(suya), Some(mia)) if suya + mia > 0.0 => suya / (suya + mia),
            _ => 0.5,
        };
        if falta < REPARTO_MINIMO * 2 {
            return None;
        }
        let se_queda = ((falta as f64 * suyo) as u64).clamp(REPARTO_MINIMO, falta - REPARTO_MINIMO);
        let nuevo = self.partes.iter().map(|p| p.indice).max()? + 1;
        let leido = self.trabajos.get(&indice)?.leido;
        let victima = self.partes.iter_mut().find(|p| p.indice == indice)?;
        let corte = leido + se_queda;
        let parte = ParteDirecta {
            indice: nuevo,
            inicio: corte,
            fin: victima.fin,
            descargado: 0,
            terminada: false,
        };
        victima.fin = corte - 1;
        self.partes.push(parte.clone());
        self.partes.sort_by_key(|p| p.inicio);
        Some(parte)
    }

    /// Alguien espera por ese byte. Si nadie lo va a dar pronto, corta por ahí para que otro empiece justo en él.
    /// Dice si hace falta quien lo baje.
    fn adelantar(&mut self, byte: u64) -> bool {
        /// Lo que se deja que le falte por leer a quien ya va hacia él.
        const CERCA: u64 = 1 << 20;
        let Some(p) = self
            .partes
            .iter_mut()
            .find(|p| p.inicio <= byte && byte <= p.fin && !p.terminada)
        else {
            return false;
        };
        let va_por = self
            .trabajos
            .get(&p.indice)
            .map_or(p.siguiente_byte(), |t| t.leido);
        let con_quien = self.trabajos.contains_key(&p.indice);
        if byte < va_por || con_quien && byte - va_por < CERCA {
            // Ya está leído y a punto de escribirse, o en camino.
            return false;
        }
        if byte == p.siguiente_byte() {
            self.urge = Some(byte);
            return !con_quien;
        }
        let nuevo = ParteDirecta {
            indice: 0,
            inicio: byte,
            fin: p.fin,
            descargado: 0,
            terminada: false,
        };
        p.fin = byte - 1;
        let indice = self.partes.iter().map(|p| p.indice).max().unwrap_or(0) + 1;
        self.partes.push(ParteDirecta { indice, ..nuevo });
        self.partes.sort_by_key(|p| p.inicio);
        self.urge = Some(byte);
        true
    }

    /// Han llegado `n` bytes a esa parte; dice cuántos son suyos, que otro puede haberse quedado con
    /// el resto.
    fn leido(&mut self, indice: usize, n: u64) -> u64 {
        let fin = self.parte(indice).map_or(0, |p| p.fin + 1);
        let Some(t) = self.trabajos.get_mut(&indice) else {
            return 0;
        };
        let suyos = n.min(fin.saturating_sub(t.leido));
        t.leido += suyos;
        suyos
    }

    fn escrito(&mut self, indice: usize, n: u64) {
        if let Some(p) = self.partes.iter_mut().find(|p| p.indice == indice) {
            p.descargado += n;
            p.terminada = p.descargado >= p.longitud();
        }
    }

    fn parte(&self, indice: usize) -> Option<&ParteDirecta> {
        self.partes.iter().find(|p| p.indice == indice)
    }

    fn descargado(&self) -> u64 {
        self.partes.iter().map(|p| p.descargado).sum()
    }
}

/// Estado compartido entre las tareas de un mismo archivo descargado por partes.
struct EstadoPartes {
    id: String,
    /// La primera es la principal: las demás tienen que dar lo mismo que ella.
    fuentes: Vec<Fuente>,
    /// Hay una huella con la que comprobarlo todo al final.
    con_huella: bool,
    carpeta: PathBuf,
    total_esperado: u64,
    etag_ref: Option<String>,
    lm_ref: Option<String>,
    nombre: String,
    motivo_html: String,
    /// Se reanuda: hay algo que perder si se vuelve a empezar.
    con_algo_bajado: bool,
    archivo: Arc<std::fs::File>,
    reparto: Mutex<Reparto>,
    /// Lo más que se pide de una vez.
    trozo: AtomicU64,
    bytes_sesion: AtomicU64,
    /// Lo que ha tardado en contestar la última petición, en milisegundos.
    respuesta_ms: AtomicU64,
    ritmo: Mutex<Ritmo>,
}

/// Cómo acaba quien baja partes.
enum Fin {
    /// Ya no queda nada para él.
    SinTrabajo,
    /// Se le ha cortado; lo suyo queda para otro. `servia`: había llegado a bajar algo.
    Fallo { error: ErrorIntento, servia: bool },
    /// Hay que dejar las partes.
    Dejarlo(ResultadoPartes),
}

pub(super) fn dividir_en_partes(total: u64, max_partes: usize) -> Vec<ParteDirecta> {
    let n = (max_partes.max(1) as u64).min(total);
    let base = total / n;
    let resto = total % n;
    let mut partes = Vec::with_capacity(n as usize);
    let mut inicio = 0u64;
    for i in 0..n {
        let len = base + u64::from(i < resto);
        let fin = inicio + len - 1;
        partes.push(ParteDirecta {
            indice: i as usize,
            inicio,
            fin,
            descargado: 0,
            terminada: false,
        });
        inicio = fin + 1;
    }
    partes
}

pub(super) fn validar_partes_cargadas(
    arr: &[Value],
    tamano: Option<u64>,
) -> Option<Vec<ParteDirecta>> {
    let total = tamano?;
    if arr.is_empty() || total == 0 {
        return None;
    }
    let mut partes: Vec<ParteDirecta> = arr
        .iter()
        .map(ParteDirecta::desde_json)
        .collect::<Option<_>>()?;
    partes.sort_by_key(|p| p.inicio);
    let mut esperado = 0u64;
    for p in &partes {
        if p.inicio != esperado || p.fin >= total {
            return None;
        }
        esperado = p.fin.saturating_add(1);
    }
    (esperado == total).then_some(partes)
}

fn escribir_en(archivo: &std::fs::File, datos: &[u8], mut offset: u64) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileExt;
        let mut resto = datos;
        while !resto.is_empty() {
            let n = archivo.write_at(resto, offset)?;
            if n == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::WriteZero,
                    "no se ha podido guardar un trozo entero",
                ));
            }
            resto = &resto[n..];
            offset = offset.saturating_add(n as u64);
        }
        Ok(())
    }
    #[cfg(not(unix))]
    {
        let _ = (archivo, datos, offset);
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "escritura por partes no disponible en esta plataforma",
        ))
    }
}

impl Directas {
    /// `primera` es la respuesta con la que se supo lo que medía: trae el archivo desde el principio, y
    /// aprovecharla ahorra abrir otra conexión para lo mismo.
    pub(super) async fn descargar_por_partes(
        &self,
        ctx: ContextoPartes<'_>,
        primera: Option<reqwest::Response>,
    ) -> std::result::Result<ResultadoPartes, ErrorIntento> {
        let ruta_parcial = ruta_parcial_de(&ctx.ruta_final);
        let archivo_std = match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&ruta_parcial)
        {
            Ok(f) => f,
            Err(e) => {
                let err = error_io_directa(&e, ctx.carpeta);
                if matches!(err, ErrorIntento::EnEspera { .. }) {
                    return Err(err);
                }
                return Ok(ResultadoPartes::VolverASimple(format!(
                    "no se pudo abrir lo que ya había llegado: {}",
                    crate::fallos::causa(&e)
                )));
            }
        };
        let partes: Vec<ParteDirecta> = ctx
            .partes_iniciales
            .into_iter()
            .map(|mut p| {
                p.terminada = p.descargado >= p.longitud();
                p
            })
            .collect();
        let compartido = Arc::new(EstadoPartes {
            id: ctx.id.to_owned(),
            fuentes: std::iter::once(ctx.url_archivo.to_owned())
                .chain(ctx.espejos)
                .map(|url| Fuente {
                    url,
                    descartada: AtomicBool::new(false),
                })
                .collect(),
            con_huella: bloquear(&self.inner.estado)
                .entradas
                .iter()
                .any(|e| e.id == ctx.id && e.huella_publicada.is_some()),
            carpeta: ctx.carpeta.to_path_buf(),
            total_esperado: ctx.total,
            etag_ref: ctx.etag_ref,
            lm_ref: ctx.lm_ref,
            nombre: ctx
                .ruta_final
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            motivo_html: ctx.motivo_html.to_owned(),
            con_algo_bajado: partes.iter().any(|p| p.descargado > 0),
            archivo: Arc::new(archivo_std),
            reparto: Mutex::new(Reparto {
                partes,
                trabajos: HashMap::new(),
                urge: None,
            }),
            trozo: AtomicU64::new(u64::MAX),
            bytes_sesion: AtomicU64::new(0),
            respuesta_ms: AtomicU64::new(0),
            ritmo: Mutex::new(Ritmo::desde(Instant::now())),
        });

        let fallo = self.repartir(&compartido, ctx.crecer, primera).await;

        // Sincroniza lo escrito antes de actualizar directas.json para que el progreso guardado
        // nunca supere lo que ya está en disco.
        let (partes_fin, total_desc) = {
            let reparto = bloquear(&compartido.reparto);
            (reparto.partes.clone(), reparto.descargado())
        };
        let archivo_sync = Arc::clone(&compartido.archivo);
        let sync_res = tokio::task::spawn_blocking(move || archivo_sync.sync_all())
            .await
            .map_err(|e| ErrorIntento::NoRecuperable(crate::fallos::frase(&e)))?;
        if let Err(e) = sync_res {
            return Err(error_io_directa(&e, ctx.carpeta));
        }
        {
            let mut st = bloquear(&self.inner.estado);
            if let Some(e) = st.entradas.iter_mut().find(|e| e.id == ctx.id) {
                e.partes = partes_fin;
                e.descargado = total_desc;
            }
            self.apuntar(&serializar_estado(&st));
        }

        if let Some(fallo) = fallo {
            return fallo;
        }
        if total_desc != ctx.total {
            return Err(ErrorIntento::Transitorio {
                motivo: format!(
                    "la descarga se ha cortado antes de acabar ({total_desc} de {} bytes)",
                    ctx.total
                ),
                espera_sugerida: None,
            });
        }
        let tamano_en_disco = tokio::fs::metadata(&ruta_parcial)
            .await
            .map(|m| m.len())
            .unwrap_or(0);
        if tamano_en_disco != ctx.total {
            return Ok(ResultadoPartes::VolverASimple(
                "lo que ya había llegado no mide lo que debería".to_owned(),
            ));
        }
        drop(compartido);
        self.finalizar_descarga(
            ctx.id,
            ctx.carpeta,
            ctx.ruta_final,
            ruta_parcial,
            total_desc,
        )
        .await?;
        Ok(ResultadoPartes::Completa)
    }

    /// Pone a trabajar las conexiones y cuenta cómo va. Acaba cuando no queda nada que bajar o nadie
    /// que lo baje.
    async fn repartir(
        &self,
        compartido: &Arc<EstadoPartes>,
        crecer: bool,
        primera: Option<reqwest::Response>,
    ) -> Option<std::result::Result<ResultadoPartes, ErrorIntento>> {
        let mut tareas = tokio::task::JoinSet::new();
        // Se coge aquí para que la del principio sea la suya.
        let empezada = primera.and_then(|cuerpo| {
            let parte = bloquear(&compartido.reparto).tomar(None)?;
            let largo = compartido.total_esperado;
            Some((parte, Respuesta { cuerpo, largo }))
        });
        let ya = usize::from(empezada.is_some());
        if empezada.is_some() {
            let (gestor, estado) = (self.clone(), Arc::clone(compartido));
            tareas.spawn(async move { gestor.bajar_partes(estado, 0, empezada).await });
        }
        // Cada una, a la siguiente dirección.
        let mut turno = ya;
        let mut otra = |tareas: &mut tokio::task::JoinSet<Fin>| {
            let (gestor, estado) = (self.clone(), Arc::clone(compartido));
            let fuente = turno % estado.fuentes.len();
            turno += 1;
            tareas.spawn(async move { gestor.bajar_partes(estado, fuente, None).await });
        };
        for _ in ya..self.conexiones_al_empezar() {
            otra(&mut tareas);
        }
        let mut crecida = (crecer && !self.por_tor).then(Crecida::default);
        let mut reloj = tokio::time::interval(LATIDO);
        reloj.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut contado = Instant::now();
        let mut apuntado = Instant::now();
        let mut ultimo_error = None;
        loop {
            let fin = tokio::select! {
                fin = tareas.join_next() => fin,
                _ = reloj.tick() => {
                    if !self.sigue_activa(&compartido.id) {
                        return Some(Err(ErrorIntento::NoRecuperable(
                            "descarga pausada".to_owned(),
                        )));
                    }
                    if let Some(byte) = self.por_quien_espera(&compartido.id)
                        && bloquear(&compartido.reparto).adelantar(byte)
                    {
                        otra(&mut tareas);
                    }
                    if contado.elapsed() >= RITMO {
                        self.contar(compartido);
                        contado = Instant::now();
                    }
                    if apuntado.elapsed() >= APUNTAR_CADA {
                        self.apuntar_partes(compartido).await;
                        apuntado = Instant::now();
                    }
                    let bajado = compartido.bytes_sesion.load(Ordering::Relaxed);
                    let limitada = self.limite_de(&compartido.id).is_some()
                        || bloquear(&self.inner.estado).limite_bajada.is_some()
                        || self.inner.linea.get().is_some_and(Linea::frena);
                    let respuesta =
                        Duration::from_millis(compartido.respuesta_ms.load(Ordering::Relaxed));
                    if let Some(c) = &mut crecida
                        && !limitada
                        && c.conviene(bajado, respuesta, Instant::now())
                    {
                        // Las que haya, otras tantas.
                        let caben = self.conexiones_para(&compartido.id);
                        for _ in tareas.len()..(tareas.len() * 2).min(caben) {
                            otra(&mut tareas);
                        }
                    }
                    continue;
                }
            };
            match fin {
                None => break,
                Some(Ok(Fin::SinTrabajo)) => {}
                Some(Ok(Fin::Dejarlo(resultado))) => return Some(Ok(resultado)),
                Some(Ok(Fin::Fallo { error, servia })) => {
                    let pasajero = matches!(
                        error,
                        ErrorIntento::Transitorio { .. } | ErrorIntento::FalloEspejo(_)
                    );
                    if !pasajero {
                        return Some(Err(error));
                    }
                    // Mientras otras sigan, lo suyo lo recogen ellas. Si iba bien, se vuelve a abrir;
                    // si el servidor no la quiso, sobra.
                    if servia && !tareas.is_empty() {
                        otra(&mut tareas);
                    } else {
                        // No admite más.
                        crecida = None;
                    }
                    ultimo_error = Some(error);
                }
                Some(Err(e)) if e.is_cancelled() => {}
                Some(Err(e)) => {
                    return Some(Err(ErrorIntento::Transitorio {
                        motivo: format!("La descarga se ha cortado: {}", crate::fallos::causa(&e)),
                        espera_sugerida: None,
                    }));
                }
            }
        }
        let falta = bloquear(&compartido.reparto)
            .partes
            .iter()
            .any(|p| !p.terminada);
        ultimo_error.filter(|_| falta).map(Err)
    }

    /// ¿La está viendo alguien ahora?
    pub(crate) fn se_esta_viendo(&self, id: &str) -> bool {
        self.por_quien_espera(id).is_some()
    }

    /// El byte por el que espera quien la está viendo, si aún lo espera.
    fn por_quien_espera(&self, id: &str) -> Option<u64> {
        /// Quien espera lo repite muchas más veces por segundo.
        const VIGENTE: Duration = Duration::from_secs(1);
        let mirando = bloquear(&self.inner.mirando);
        let (byte, cuando) = *mirando.get(id)?;
        (cuando.elapsed() < VIGENTE).then_some(byte)
    }

    fn conexiones_al_empezar(&self) -> usize {
        if self.por_tor {
            crate::por_tor::PARTES
        } else {
            MAX_PARTES
        }
    }

    /// Las conexiones que le tocan a una descarga: el tope de su servidor, a partes iguales con las demás
    /// que se bajen de él.
    fn conexiones_para(&self, id: &str) -> usize {
        let st = bloquear(&self.inner.estado);
        let Some(yo) = st.entradas.iter().find(|e| e.id == id) else {
            return 0;
        };
        let servidor = servidor_de(&yo.url);
        let suyas = st
            .entradas
            .iter()
            .filter(|e| st.activas.contains(&e.id) && servidor_de(&e.url) == servidor)
            .count();
        CONEXIONES_TOPE / suyas.max(1)
    }

    /// Lo que se ve en la lista. No toca el disco.
    fn contar(&self, compartido: &EstadoPartes) {
        let (partes, descargado) = {
            let reparto = bloquear(&compartido.reparto);
            (reparto.partes.clone(), reparto.descargado())
        };
        let bajado = compartido.bytes_sesion.load(Ordering::Relaxed);
        let velocidad = bloquear(&compartido.ritmo).anotar(bajado, Instant::now());
        let mut st = bloquear(&self.inner.estado);
        if let Some(e) = st.entradas.iter_mut().find(|e| e.id == compartido.id) {
            e.partes = partes;
            e.descargado = descargado;
            e.velocidad = Some(velocidad);
            e.restante = compartido
                .total_esperado
                .saturating_sub(descargado)
                .checked_div(velocidad);
        }
    }

    /// Guarda por dónde va, cuando el disco ya lo tiene. Mientras, las partes siguen bajando.
    async fn apuntar_partes(&self, compartido: &EstadoPartes) {
        // Lo que se escriba a partir de ahora no cuenta: puede no estar aún en el disco.
        let partes = bloquear(&compartido.reparto).partes.clone();
        let archivo = Arc::clone(&compartido.archivo);
        let en_el_disco = tokio::task::spawn_blocking(move || archivo.sync_data()).await;
        if !matches!(en_el_disco, Ok(Ok(()))) {
            return;
        }
        let mut st = bloquear(&self.inner.estado);
        let Some(i) = st.entradas.iter().position(|e| e.id == compartido.id) else {
            return;
        };
        let descargado = partes.iter().map(|p| p.descargado).sum();
        // Solo para guardarlo: en la lista se queda lo último.
        let visto = std::mem::replace(&mut st.entradas[i].partes, partes);
        let contado = std::mem::replace(&mut st.entradas[i].descargado, descargado);
        let lista = serializar_estado(&st);
        st.entradas[i].partes = visto;
        st.entradas[i].descargado = contado;
        self.apuntar(&lista);
    }

    /// Una conexión: baja partes mientras haya.
    async fn bajar_partes(
        &self,
        compartido: Arc<EstadoPartes>,
        mut fuente: usize,
        mut empezada: Option<(ParteDirecta, Respuesta)>,
    ) -> Fin {
        let clientes = Clientes::de_una_parte();
        let mut mia = None;
        let mut servia = false;
        loop {
            let (parte, respuesta) = match empezada.take() {
                Some((parte, respuesta)) => (parte, Some(respuesta)),
                None => match bloquear(&compartido.reparto).tomar(mia) {
                    Some(parte) => (parte, None),
                    None => return Fin::SinTrabajo,
                },
            };
            let indice = parte.indice;
            let empezado = match respuesta {
                Some(respuesta) => self.guardar_trozo(&compartido, indice, respuesta).await,
                None => Ok(()),
            };
            let fin = match empezado {
                Ok(()) => {
                    self.bajar_una_parte(&compartido, parte, &mut fuente, &clientes)
                        .await
                }
                Err(error) => Err(error),
            };
            let trabajo = bloquear(&compartido.reparto).trabajos.remove(&indice);
            if let Some(t) = trabajo {
                servia |= t.leido > t.leido_al_empezar;
                mia = t.velocidad().or(mia);
            }
            match fin {
                Ok(None) => {}
                Ok(Some(resultado)) => return Fin::Dejarlo(resultado),
                Err(error) => return Fin::Fallo { error, servia },
            }
        }
    }

    /// Baja una parte entera, en tantas peticiones como haga falta. `Some` si hay que dejar las partes.
    async fn bajar_una_parte(
        &self,
        compartido: &EstadoPartes,
        parte: ParteDirecta,
        fuente: &mut usize,
        clientes: &Clientes,
    ) -> std::result::Result<Option<ResultadoPartes>, ErrorIntento> {
        loop {
            // Otra conexión puede haberse quedado con su final.
            let Some(actual) = bloquear(&compartido.reparto).parte(parte.indice).cloned() else {
                return Ok(None);
            };
            if actual.terminada || actual.descargado >= actual.longitud() {
                return Ok(None);
            }
            let desde = actual.siguiente_byte();
            let trozo = compartido.trozo.load(Ordering::Relaxed);
            let hasta = actual.fin.min(desde.saturating_add(trozo - 1));
            // De una descartada se vuelve a la principal, que es la que dice cómo acaba esto.
            if compartido.fuentes[*fuente]
                .descartada
                .load(Ordering::Relaxed)
            {
                *fuente = 0;
            }
            if *fuente != 0 {
                let url = &compartido.fuentes[*fuente].url;
                let bajado = match self
                    .pedir_a_un_espejo(compartido, url, desde, hasta, clientes)
                    .await
                {
                    Some(resp) => self.guardar_trozo(compartido, parte.indice, resp).await,
                    None => Err(ErrorIntento::FalloEspejo("no da lo mismo".to_owned())),
                };
                match bajado {
                    Ok(()) => {}
                    Err(ErrorIntento::Transitorio { .. } | ErrorIntento::FalloEspejo(_)) => {
                        // Un corte a medias lo tiene cualquiera: se le vuelve a pedir una vez.
                        let ahora = bloquear(&compartido.reparto).parte(parte.indice).cloned();
                        if ahora.is_some_and(|p| p.descargado > actual.descargado) {
                            continue;
                        }
                        compartido.fuentes[*fuente]
                            .descartada
                            .store(true, Ordering::Relaxed);
                    }
                    Err(otro) => return Err(otro),
                }
                continue;
            }
            match self.pedir_trozo(compartido, desde, hasta, clientes).await? {
                Trozo::Respuesta(resp) => {
                    self.guardar_trozo(compartido, parte.indice, resp).await?;
                }
                Trozo::Dejarlo(resultado) => return Ok(Some(resultado)),
                Trozo::Prohibido => {
                    let pedido = hasta - desde + 1;
                    let Some(menor) = TROZOS_MENORES.into_iter().find(|t| *t < pedido) else {
                        return Ok(Some(ResultadoPartes::SinTrozos));
                    };
                    compartido.trozo.fetch_min(menor, Ordering::Relaxed);
                }
            }
        }
    }

    /// Pide `[desde, hasta]` a otra dirección. Nada si no lo da o no consta que sea lo mismo: con una huella
    /// que comprobar al final basta el tamaño, y sin ella tiene que decir la misma versión que la principal.
    async fn pedir_a_un_espejo(
        &self,
        compartido: &EstadoPartes,
        url: &str,
        desde: u64,
        hasta: u64,
        clientes: &Clientes,
    ) -> Option<Respuesta> {
        let resp = self
            .abrir_con(clientes, url, desde, Some(hasta), None, None)
            .await
            .ok()?;
        let meta = MetadatosRespuesta::desde(&resp);
        let rango = meta.content_range?;
        let igual = compartido.con_huella
            || consta_que_es_igual(
                compartido.etag_ref.as_deref(),
                compartido.lm_ref.as_deref(),
                &meta,
            );
        let es = resp.status() == StatusCode::PARTIAL_CONTENT
            && rango.inicio == desde
            && rango.fin <= hasta
            && rango.total == compartido.total_esperado
            && igual;
        es.then_some(Respuesta {
            cuerpo: resp,
            largo: rango.fin - rango.inicio + 1,
        })
    }

    /// Pide `[desde, hasta]` y comprueba que lo que llega es eso y del mismo archivo.
    async fn pedir_trozo(
        &self,
        compartido: &EstadoPartes,
        desde: u64,
        hasta: u64,
        clientes: &Clientes,
    ) -> std::result::Result<Trozo, ErrorIntento> {
        let simple = |motivo: &str| {
            Ok(Trozo::Dejarlo(ResultadoPartes::VolverASimple(
                motivo.to_owned(),
            )))
        };
        let pedida = Instant::now();
        let resp = self
            .abrir_con(
                clientes,
                &compartido.fuentes[0].url,
                desde,
                Some(hasta),
                compartido.etag_ref.as_deref(),
                compartido.lm_ref.as_deref(),
            )
            .await?;
        compartido
            .respuesta_ms
            .store(pedida.elapsed().as_millis() as u64, Ordering::Relaxed);
        let status = resp.status();
        if se_arregla_esperando(status.as_u16()) {
            return Err(error_http_transitorio(&resp));
        }
        if status == StatusCode::FORBIDDEN {
            return Ok(Trozo::Prohibido);
        }
        if enlace_perdido(status) {
            return Err(ErrorIntento::Perdido(motivo_perdido(status)));
        }
        let meta = MetadatosRespuesta::desde(&resp);
        if es_pagina_y_no_archivo(&meta, &compartido.nombre, true) {
            return Err(ErrorIntento::Perdido(compartido.motivo_html.clone()));
        }
        // Con otro tamaño no es que ignore los rangos: es que ahí hay ahora otro archivo.
        if compartido.con_algo_bajado
            && matches!(status, StatusCode::OK | StatusCode::PARTIAL_CONTENT)
            && meta.total_estimado != Some(compartido.total_esperado)
            && (status == StatusCode::OK || meta.content_range.is_some())
        {
            return Err(ErrorIntento::Perdido(OTRO_ARCHIVO.to_owned()));
        }
        if status == StatusCode::OK {
            return simple("el servidor no deja descargar por trozos");
        }
        if status == StatusCode::RANGE_NOT_SATISFIABLE {
            return simple("el servidor no da el trozo que falta");
        }
        if status != StatusCode::PARTIAL_CONTENT {
            return Err(ErrorIntento::FalloEspejo(rechazo(status)));
        }
        let Some(rango) = meta.content_range else {
            return simple("el servidor no dice qué trozo manda");
        };
        if rango.inicio != desde || rango.fin > hasta || rango.total != compartido.total_esperado {
            return simple("el servidor ha mandado un trozo que no era");
        }
        if !validadores_coherentes(
            compartido.etag_ref.as_deref(),
            compartido.lm_ref.as_deref(),
            meta.etag.as_deref(),
            meta.last_modified.as_deref(),
        ) {
            return simple("el archivo ha cambiado en el servidor a mitad de la descarga");
        }
        Ok(Trozo::Respuesta(Respuesta {
            cuerpo: resp,
            largo: rango.fin - rango.inicio + 1,
        }))
    }

    /// Escribe lo que llega de una petición, hasta donde siga siendo suyo.
    async fn guardar_trozo(
        &self,
        compartido: &EstadoPartes,
        indice: usize,
        respuesta: Respuesta,
    ) -> std::result::Result<(), ErrorIntento> {
        let Respuesta { mut cuerpo, largo } = respuesta;
        let mut leidos = 0_u64;
        let mut bufer = Vec::with_capacity(BUF_PARTE_BYTES);
        let mut volcado = Instant::now();
        let mut red = Duration::ZERO;
        let mut fin = Ok(());
        loop {
            let pedido = Instant::now();
            let lectura = tokio::time::timeout(TIMEOUT_LECTURA, cuerpo.chunk()).await;
            red += pedido.elapsed();
            let trozo = match lectura {
                Ok(Ok(Some(trozo))) => trozo,
                Ok(Ok(None)) => break,
                Ok(Err(e)) => {
                    fin = Err(ErrorIntento::Transitorio {
                        motivo: format!(
                            "un trozo no ha llegado bien: {}",
                            crate::fallos::causa(&e)
                        ),
                        espera_sugerida: None,
                    });
                    break;
                }
                Err(_) => {
                    fin = Err(ErrorIntento::Transitorio {
                        motivo: "un trozo ha dejado de llegar".to_owned(),
                        espera_sugerida: None,
                    });
                    break;
                }
            };
            if !self.sigue_activa(&compartido.id) {
                fin = Err(ErrorIntento::NoRecuperable("descarga pausada".to_owned()));
                break;
            }
            leidos += trozo.len() as u64;
            if leidos > largo {
                fin = Err(ErrorIntento::Transitorio {
                    motivo: "el servidor mandó más de lo que había anunciado".to_owned(),
                    espera_sugerida: None,
                });
                break;
            }
            let suyos = bloquear(&compartido.reparto).leido(indice, trozo.len() as u64);
            bufer.extend_from_slice(&trozo[..suyos as usize]);
            compartido.bytes_sesion.fetch_add(suyos, Ordering::Relaxed);
            let sobra = suyos < trozo.len() as u64;
            if bufer.len() >= BUF_PARTE_BYTES || volcado.elapsed() >= RITMO || sobra {
                let lleno = std::mem::replace(&mut bufer, Vec::with_capacity(BUF_PARTE_BYTES));
                let empieza = Instant::now();
                self.volcar(compartido, indice, lleno).await?;
                volcado = Instant::now();
                self.anotar_escritura(&compartido.id, std::mem::take(&mut red), volcado - empieza);
            }
            if sobra {
                // Lo demás ya lo baja otra.
                return Ok(());
            }
            self.aplicar_limite_velocidad(&compartido.id, suyos).await;
        }
        self.volcar(compartido, indice, bufer).await?;
        fin?;
        if leidos < largo {
            return Err(ErrorIntento::Transitorio {
                motivo: format!("un trozo ha llegado a medias ({leidos} de {largo} bytes)"),
                espera_sugerida: None,
            });
        }
        Ok(())
    }

    async fn volcar(
        &self,
        compartido: &EstadoPartes,
        indice: usize,
        datos: Vec<u8>,
    ) -> std::result::Result<(), ErrorIntento> {
        if datos.is_empty() {
            return Ok(());
        }
        let Some(donde) = bloquear(&compartido.reparto)
            .parte(indice)
            .map(ParteDirecta::siguiente_byte)
        else {
            return Ok(());
        };
        let archivo = Arc::clone(&compartido.archivo);
        let cuantos = datos.len() as u64;
        tokio::task::spawn_blocking(move || escribir_en(&archivo, &datos, donde))
            .await
            .map_err(|e| ErrorIntento::NoRecuperable(crate::fallos::frase(&e)))?
            .map_err(|e| error_io_directa(&e, &compartido.carpeta))?;
        bloquear(&compartido.reparto).escrito(indice, cuantos);
        Ok(())
    }

    /// Sigue una descarga a medias con un servidor que no da trozos: pide el archivo entero, compara lo
    /// que ya se tenía y escribe lo que falta. Al terminar se ha visto entero, así que no puede quedar
    /// mezclado; si algo no coincide, lo de antes sigue como estaba.
    pub(super) async fn completar_entero(
        &self,
        ctx: ContextoPartes<'_>,
    ) -> std::result::Result<(), ErrorIntento> {
        let otro = || ErrorIntento::Perdido(OTRO_ARCHIVO.to_owned());
        let mut resp = self
            .abrir_respuesta_segura(ctx.url_archivo, 0, None, None, None)
            .await?;
        let status = resp.status();
        if se_arregla_esperando(status.as_u16()) {
            return Err(error_http_transitorio(&resp));
        }
        if enlace_perdido(status) {
            return Err(ErrorIntento::Perdido(motivo_perdido(status)));
        }
        let meta = MetadatosRespuesta::desde(&resp);
        let nombre = ctx
            .ruta_final
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if es_pagina_y_no_archivo(&meta, &nombre, true) {
            return Err(ErrorIntento::Perdido(ctx.motivo_html.to_owned()));
        }
        if status != StatusCode::OK
            || meta.total_estimado != Some(ctx.total)
            || es_otra_version(ctx.etag_ref.as_deref(), ctx.lm_ref.as_deref(), &meta)
        {
            return Err(otro());
        }
        let ruta_parcial = ruta_parcial_de(&ctx.ruta_final);
        let archivo = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&ruta_parcial)
            .map_err(|e| error_io_directa(&e, ctx.carpeta))?;
        let archivo = Arc::new(archivo);
        let bajado: u64 = ctx.partes_iniciales.iter().map(|p| p.descargado).sum();
        let regiones: Arc<Vec<(u64, u64)>> = Arc::new(
            ctx.partes_iniciales
                .iter()
                .filter(|p| p.descargado > 0)
                .map(|p| (p.inicio, p.siguiente_byte()))
                .collect(),
        );
        let (mut pos, mut nuevos) = (0_u64, 0_u64);
        let mut contado = Instant::now();
        let mut bufer = Vec::with_capacity(BUF_PARTE_BYTES);
        loop {
            let trozo = tokio::time::timeout(TIMEOUT_LECTURA, resp.chunk())
                .await
                .map_err(|_| ErrorIntento::Transitorio {
                    motivo: "la conexión dejó de responder".to_owned(),
                    espera_sugerida: None,
                })?
                .map_err(|e| ErrorIntento::Transitorio {
                    motivo: format!("error leyendo la descarga: {}", crate::fallos::causa(&e)),
                    espera_sugerida: None,
                })?;
            if !self.sigue_activa(ctx.id) {
                return Err(ErrorIntento::NoRecuperable("descarga pausada".to_owned()));
            }
            let acaba = trozo.is_none();
            if let Some(trozo) = trozo {
                bufer.extend_from_slice(&trozo);
                self.aplicar_limite_velocidad(ctx.id, trozo.len() as u64)
                    .await;
            }
            if bufer.len() >= BUF_PARTE_BYTES || acaba {
                if pos + bufer.len() as u64 > ctx.total {
                    return Err(otro());
                }
                let datos = std::mem::replace(&mut bufer, Vec::with_capacity(BUF_PARTE_BYTES));
                let (donde, cuantos) = (pos, datos.len() as u64);
                let (archivo, regiones) = (Arc::clone(&archivo), Arc::clone(&regiones));
                let escritos = tokio::task::spawn_blocking(move || {
                    comparar_y_escribir(&archivo, &datos, donde, &regiones)
                })
                .await
                .map_err(|e| ErrorIntento::NoRecuperable(crate::fallos::frase(&e)))?
                .map_err(|e| error_io_directa(&e, ctx.carpeta))?
                .ok_or_else(otro)?;
                pos += cuantos;
                nuevos += escritos;
            }
            if contado.elapsed() >= RITMO || acaba {
                let mut st = bloquear(&self.inner.estado);
                if let Some(e) = st.entradas.iter_mut().find(|e| e.id == ctx.id) {
                    e.descargado = bajado + nuevos;
                }
                contado = Instant::now();
            }
            if acaba {
                break;
            }
        }
        if pos < ctx.total {
            return Err(ErrorIntento::Transitorio {
                motivo: format!(
                    "la descarga se ha cortado antes de acabar ({pos} de {} bytes)",
                    ctx.total
                ),
                espera_sugerida: None,
            });
        }
        tokio::task::spawn_blocking(move || archivo.sync_all())
            .await
            .map_err(|e| ErrorIntento::NoRecuperable(crate::fallos::frase(&e)))?
            .map_err(|e| error_io_directa(&e, ctx.carpeta))?;
        self.finalizar_descarga(ctx.id, ctx.carpeta, ctx.ruta_final, ruta_parcial, ctx.total)
            .await
    }
}

/// Lo que da una petición por un trozo.
enum Trozo {
    Respuesta(Respuesta),
    /// 403 a este trozo: puede ser por su tamaño.
    Prohibido,
    Dejarlo(ResultadoPartes),
}

struct Respuesta {
    cuerpo: reqwest::Response,
    largo: u64,
}

/// Decide si se abren más conexiones: solo mientras cada vez que se abren se baje bastante más.
#[derive(Default)]
struct Crecida {
    desde: Option<(Instant, u64)>,
    antes: Option<f64>,
    basta: bool,
}

impl Crecida {
    /// Lo que se mide cada vez: varias idas y vueltas, que es lo que tarda una conexión en ir a lo suyo.
    fn medida(respuesta: Duration) -> Duration {
        (respuesta * 4).clamp(Duration::from_millis(100), Duration::from_millis(1_500))
    }

    fn conviene(&mut self, bajado: u64, respuesta: Duration, ahora: Instant) -> bool {
        if self.basta || bajado == 0 {
            return false;
        }
        let Some((inicio, al_empezar)) = self.desde else {
            self.desde = Some((ahora, bajado));
            return false;
        };
        let pasado = ahora.duration_since(inicio);
        if pasado < Self::medida(respuesta) {
            return false;
        }
        let ritmo = (bajado - al_empezar) as f64 / pasado.as_secs_f64();
        // La siguiente medida empieza en la próxima vuelta, con las nuevas ya abiertas.
        self.desde = None;
        self.basta = self.antes.is_some_and(|antes| ritmo < antes * MEJORA);
        self.antes = Some(ritmo);
        !self.basta
    }
}

/// Compara `datos`, que empiezan en `donde`, con lo que ya había en `regiones` y escribe lo demás.
/// Devuelve cuánto ha escrito; `None` si algo no coincide, y entonces no escribe nada.
fn comparar_y_escribir(
    archivo: &std::fs::File,
    datos: &[u8],
    donde: u64,
    regiones: &[(u64, u64)],
) -> std::io::Result<Option<u64>> {
    use std::os::unix::fs::FileExt;
    let hasta = donde + datos.len() as u64;
    let suyo = |a: u64, b: u64| &datos[(a - donde) as usize..(b - donde) as usize];
    let mut pos = donde;
    let mut huecos = Vec::new();
    for &(a, b) in regiones {
        let (a, b) = (a.max(donde), b.min(hasta));
        if a >= b {
            continue;
        }
        let mut habia = vec![0; (b - a) as usize];
        archivo.read_exact_at(&mut habia, a)?;
        if habia != suyo(a, b) {
            return Ok(None);
        }
        if pos < a {
            huecos.push((pos, a));
        }
        pos = b;
    }
    if pos < hasta {
        huecos.push((pos, hasta));
    }
    let mut escritos = 0;
    for (a, b) in huecos {
        escribir_en(archivo, suyo(a, b), a)?;
        escritos += b - a;
    }
    Ok(Some(escritos))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reparto(fin: u64) -> Reparto {
        Reparto {
            partes: dividir_en_partes(fin, 1),
            trabajos: HashMap::new(),
            urge: None,
        }
    }

    /// Las partes siguen cubriendo el archivo entero, sin huecos ni solapes.
    fn seguidas(r: &Reparto, total: u64) {
        let json: Vec<Value> = r.partes.iter().map(ParteDirecta::a_json).collect();
        assert!(
            validar_partes_cargadas(&json, Some(total)).is_some(),
            "{:?}",
            r.partes
        );
    }

    #[test]
    fn quien_llega_se_lleva_el_final_de_la_que_mas_va_a_tardar() {
        let total = 100 << 20;
        let mut r = reparto(total);
        let lenta = r.tomar(None).expect("la única");
        // Sin saber cómo va ninguna, la mitad.
        let otra = r.tomar(None).expect("se parte");
        assert_eq!(otra.inicio, total / 2);
        seguidas(&r, total);
        // La primera va a 1 MB/s y la otra ya está acabando: quien viene a 9 MB/s se lleva nueve décimas.
        let hace = |s| Instant::now() - Duration::from_secs(s);
        for (indice, leido) in [(lenta.indice, 1 << 20), (otra.indice, 49 << 20)] {
            assert_eq!(r.leido(indice, leido), leido);
            r.trabajos.get_mut(&indice).expect("trabaja").desde = hace(1);
        }
        let ayuda = r.tomar(Some(f64::from(9 << 20))).expect("ayuda");
        assert!(ayuda.fin < otra.inicio, "de la lenta");
        let quedaba = (total / 2 - (1 << 20)) as f64;
        let parte = ayuda.longitud() as f64 / quedaba;
        assert!((0.89..0.91).contains(&parte), "{parte}");
        seguidas(&r, total);
        // A la lenta ya no le vale lo que lea de más.
        let le_queda = ayuda.inicio - (1 << 20);
        assert_eq!(r.leido(lenta.indice, le_queda + 500), le_queda);
        // Lo que está a punto de acabar no se parte.
        r.trabajos.remove(&ayuda.indice);
        r.escrito(ayuda.indice, ayuda.longitud());
        assert_eq!(r.tomar(Some(1e6)), None);
    }

    #[test]
    fn lo_que_ya_estaba_se_compara_y_solo_se_escribe_lo_que_falta() {
        use std::os::unix::fs::FileExt;
        let ruta = dir_temporal("comparar").join("a");
        std::fs::write(&ruta, b"0123......abcd..").expect("escribir");
        let archivo = std::fs::File::options()
            .read(true)
            .write(true)
            .open(&ruta)
            .expect("abrir");
        let regiones = [(0, 4), (10, 14)];
        let leer = || std::fs::read(&ruta).expect("leer");
        assert_eq!(
            comparar_y_escribir(&archivo, b"23456789a", 2, &regiones).expect("disco"),
            Some(6)
        );
        assert_eq!(leer(), b"0123456789abcd..");
        // Si algo no es igual, ni una letra.
        assert_eq!(
            comparar_y_escribir(&archivo, b"9XXXEF", 9, &regiones).expect("disco"),
            None
        );
        assert_eq!(leer(), b"0123456789abcd..");
        let mut uno = [0];
        archivo.read_exact_at(&mut uno, 15).expect("leer");
        assert_eq!(&uno, b".");
    }

    #[test]
    fn se_abren_mas_conexiones_solo_mientras_compense() {
        let inicio = Instant::now();
        let ms = |n| inicio + Duration::from_millis(n);
        let cerca = Duration::from_millis(50);
        let mut c = Crecida::default();
        assert!(!c.conviene(0, cerca, ms(0)), "aún no ha llegado nada");
        assert!(!c.conviene(1_000, cerca, ms(100)), "empieza a medir");
        assert!(!c.conviene(6_000, cerca, ms(200)), "es pronto");
        assert!(
            c.conviene(11_000, cerca, ms(300)),
            "la primera vez se prueba"
        );
        assert!(!c.conviene(16_000, cerca, ms(400)));
        assert!(c.conviene(36_000, cerca, ms(600)), "va al doble");
        assert!(!c.conviene(46_000, cerca, ms(700)));
        assert!(!c.conviene(67_000, cerca, ms(900)), "no ha servido");
        assert!(!c.conviene(100_000, cerca, ms(1_000)));
        assert!(!c.conviene(900_000, cerca, ms(2_000)), "y no se repite");
        // Lejos se tarda más en saber si ha servido.
        let mut c = Crecida::default();
        assert!(!c.conviene(1, Duration::from_millis(200), ms(0)));
        assert!(!c.conviene(9_000, Duration::from_millis(200), ms(700)));
        assert!(c.conviene(9_000, Duration::from_millis(200), ms(800)));
    }
    use crate::directa::pruebas::{dir_temporal, esperar_estado, leer_peticion_http};
    use crate::directa::red::PoliticaRed;
    use crate::directa::{ARCHIVO_ESTADO, Directas, MAX_PARTES, id_para_url};
    use crate::engine::EstadoDescarga;
    use crate::hash::sha256_bytes;
    use tokio::io::AsyncWriteExt;
    use tokio::net::TcpListener;

    #[test]
    fn dividir_y_validar_partes_cubre_todos_los_bytes() {
        let partes = dividir_en_partes(10, 4);
        assert_eq!(partes.len(), 4);
        assert_eq!(partes[0].inicio, 0);
        assert_eq!(partes[3].fin, 9);
        let serializadas: Vec<Value> = partes.iter().map(ParteDirecta::a_json).collect();
        assert!(validar_partes_cargadas(&serializadas, Some(10)).is_some());
        assert!(validar_partes_cargadas(&serializadas, Some(11)).is_none());
    }

    #[tokio::test]
    async fn descarga_por_partes_con_cuatro_conexiones_y_huella() {
        let total = 4096usize;
        let payload: Vec<u8> = (0..total).map(|i| (i * 31 % 251) as u8).collect();
        let expected_sha = sha256_bytes(&payload);
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let payload_srv = Arc::new(payload.clone());
        let peticiones_rango = Arc::new(AtomicU64::new(0));
        let pr = Arc::clone(&peticiones_rango);
        let srv = tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let data = Arc::clone(&payload_srv);
                let pr_c = Arc::clone(&pr);
                tokio::spawn(async move {
                    let req = leer_peticion_http(&mut sock).await;
                    let range_hdr = req.lines().find_map(|l| {
                        let (k, v) = l.split_once(':')?;
                        k.eq_ignore_ascii_case("range").then(|| v.trim().to_owned())
                    });
                    if let Some(r) = range_hdr
                        && let Some(spec) = r.strip_prefix("bytes=")
                        && let Some((a, b)) = spec.split_once('-')
                    {
                        pr_c.fetch_add(1, Ordering::SeqCst);
                        let ini: usize = a.parse().unwrap_or(0);
                        let fin: usize = b.parse().unwrap_or(data.len() - 1).min(data.len() - 1);
                        let slice = &data[ini..=fin];
                        let cab = format!(
                            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {ini}-{fin}/{}\r\n\
                             Content-Length: {}\r\nETag: \"partes-v1\"\r\nAccept-Ranges: bytes\r\n\
                             Connection: close\r\n\r\n",
                            data.len(),
                            slice.len()
                        );
                        let _ = sock.write_all(cab.as_bytes()).await;
                        let _ = sock.write_all(slice).await;
                    } else {
                        let cab = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nETag: \"partes-v1\"\r\n\
                             Accept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                            data.len()
                        );
                        let _ = sock.write_all(cab.as_bytes()).await;
                        let _ = sock.write_all(&data).await;
                    }
                });
            }
        });
        let (estado, destino) = (dir_temporal("partes4"), dir_temporal("partes4-dest"));
        let d = Directas::con_politica(&estado, PoliticaRed::PRUEBAS_LOCAL.con_umbral_partes(1024));
        let id = d
            .agregar_con_huella(
                &format!("http://127.0.0.1:{port}/grande.bin"),
                Some("grande.bin"),
                destino.clone(),
                Some(&expected_sha),
            )
            .expect("agregar");
        let t = esperar_estado(&d, &id, EstadoDescarga::Completada).await;
        assert_eq!(std::fs::read(t.ruta.expect("ruta")).expect("leer"), payload);
        // La primera ya la traía la petición con la que se supo lo que medía.
        let pedidas = peticiones_rango.load(Ordering::SeqCst);
        assert_eq!(pedidas, MAX_PARTES as u64 - 1);
        srv.abort();
        let _ = std::fs::remove_dir_all(&estado);
        let _ = std::fs::remove_dir_all(&destino);
    }

    #[tokio::test]
    async fn reanudacion_por_partes_tras_reiniciar_conserva_terminadas() {
        let total = 1000usize;
        let payload: Vec<u8> = (0..total).map(|i| (i % 256) as u8).collect();
        let rangos_pedidos = Arc::new(Mutex::new(Vec::<String>::new()));
        let rp = Arc::clone(&rangos_pedidos);
        let payload_srv = Arc::new(payload.clone());
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let srv = tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let req = leer_peticion_http(&mut sock).await;
                let range_hdr = req.lines().find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    k.eq_ignore_ascii_case("range").then(|| v.trim().to_owned())
                });
                if let Some(r) = range_hdr
                    && let Some(spec) = r.strip_prefix("bytes=")
                    && let Some((a, b)) = spec.split_once('-')
                {
                    bloquear(&rp).push(format!("{a}-{b}"));
                    let ini: usize = a.parse().unwrap_or(0);
                    let fin: usize = b.parse().unwrap_or(payload_srv.len() - 1);
                    let slice = &payload_srv[ini..=fin];
                    let cab = format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {ini}-{fin}/{}\r\n\
                         Content-Length: {}\r\nETag: \"v1\"\r\nConnection: close\r\n\r\n",
                        payload_srv.len(),
                        slice.len()
                    );
                    let _ = sock.write_all(cab.as_bytes()).await;
                    let _ = sock.write_all(slice).await;
                }
            }
        });
        let (estado, destino) = (dir_temporal("respartes"), dir_temporal("respartes-dest"));
        let ruta_final = destino.join("p.bin");
        let parcial = ruta_parcial_de(&ruta_final);
        let mut disco = vec![0u8; total];
        disco[0..250].copy_from_slice(&payload[0..250]);
        disco[250..350].copy_from_slice(&payload[250..350]);
        disco[500..750].copy_from_slice(&payload[500..750]);
        std::fs::write(&parcial, &disco).expect("parcial");
        let url = format!("http://127.0.0.1:{port}/p.bin");
        let id = id_para_url(&url);
        let json_prev = json!({
            "version": 1,
            "descargas": [{
                "id": id,
                "url": url,
                "nombre_solicitado": "p.bin",
                "nombre": "p.bin",
                "carpeta": destino.to_string_lossy(),
                "ruta_final": ruta_final.to_string_lossy(),
                "estado": "descargando",
                "tamano": total,
                "descargado": 600,
                "etag": "\"v1\"",
                "partes": [
                    {"indice": 0, "inicio": 0, "fin": 249, "descargado": 250, "terminada": true},
                    {"indice": 1, "inicio": 250, "fin": 499, "descargado": 100, "terminada": false},
                    {"indice": 2, "inicio": 500, "fin": 749, "descargado": 250, "terminada": true},
                    {"indice": 3, "inicio": 750, "fin": 999, "descargado": 0, "terminada": false}
                ]
            }]
        });
        crate::guardado::guardar(
            &estado.join(ARCHIVO_ESTADO),
            &serde_json::to_vec(&json_prev).expect("json"),
        )
        .expect("guardar");

        let d = Directas::con_politica(&estado, PoliticaRed::PRUEBAS_LOCAL.con_umbral_partes(512));
        esperar_estado(&d, &id, EstadoDescarga::Completada).await;
        assert_eq!(std::fs::read(&ruta_final).expect("leer"), payload);
        let mut pedidos = bloquear(&rangos_pedidos).clone();
        pedidos.sort();
        assert_eq!(pedidos, vec!["350-499", "750-999"]);
        srv.abort();
        let _ = std::fs::remove_dir_all(&estado);
        let _ = std::fs::remove_dir_all(&destino);
    }

    #[tokio::test]
    async fn si_etag_cambia_entre_partes_vuelve_a_una_conexion() {
        let total = 2048usize;
        let payload: Vec<u8> = (0..total).map(|i| ((i + 7) % 251) as u8).collect();
        let payload_srv = Arc::new(payload.clone());
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let srv = tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let data = Arc::clone(&payload_srv);
                tokio::spawn(async move {
                    let req = leer_peticion_http(&mut sock).await;
                    let range_hdr = req.lines().find_map(|l| {
                        let (k, v) = l.split_once(':')?;
                        k.eq_ignore_ascii_case("range").then(|| v.trim().to_owned())
                    });
                    if let Some(r) = range_hdr
                        && let Some(spec) = r.strip_prefix("bytes=")
                        && let Some((a, b)) = spec.split_once('-')
                    {
                        let ini: usize = a.parse().unwrap_or(0);
                        let fin: usize = b.parse().unwrap_or(data.len() - 1).min(data.len() - 1);
                        let slice = &data[ini..=fin];
                        let etag = if ini == 0 { "\"v1\"" } else { "\"v2\"" };
                        let cab = format!(
                            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {ini}-{fin}/{}\r\n\
                             Content-Length: {}\r\nETag: {etag}\r\nAccept-Ranges: bytes\r\n\
                             Connection: close\r\n\r\n",
                            data.len(),
                            slice.len()
                        );
                        let _ = sock.write_all(cab.as_bytes()).await;
                        let _ = sock.write_all(slice).await;
                    } else {
                        let cab = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nETag: \"v1\"\r\n\
                             Accept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                            data.len()
                        );
                        let _ = sock.write_all(cab.as_bytes()).await;
                        let _ = sock.write_all(&data).await;
                    }
                });
            }
        });
        let (estado, destino) = (dir_temporal("etagmut"), dir_temporal("etagmut-dest"));
        let d = Directas::con_politica(&estado, PoliticaRed::PRUEBAS_LOCAL.con_umbral_partes(1024));
        let id = d
            .agregar(
                &format!("http://127.0.0.1:{port}/f.bin"),
                Some("f.bin"),
                destino.clone(),
            )
            .expect("agregar");
        let t = esperar_estado(&d, &id, EstadoDescarga::Completada).await;
        assert_eq!(std::fs::read(t.ruta.expect("ruta")).expect("leer"), payload);
        srv.abort();
        let _ = std::fs::remove_dir_all(&estado);
        let _ = std::fs::remove_dir_all(&destino);
    }

    #[tokio::test]
    async fn si_content_range_no_cuadra_vuelve_a_una_conexion() {
        let total = 2048usize;
        let payload: Vec<u8> = (0..total).map(|i| ((i * 13) % 251) as u8).collect();
        let payload_srv = Arc::new(payload.clone());
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let srv = tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let data = Arc::clone(&payload_srv);
                tokio::spawn(async move {
                    let req = leer_peticion_http(&mut sock).await;
                    let es_rango = req.lines().any(|l| {
                        l.split_once(':')
                            .is_some_and(|(k, _)| k.eq_ignore_ascii_case("range"))
                    });
                    if es_rango {
                        let _ = sock
                            .write_all(
                                b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-99/99999\r\n\
                                  Content-Length: 100\r\nETag: \"v1\"\r\nConnection: close\r\n\r\n",
                            )
                            .await;
                    } else {
                        let cab = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nETag: \"v1\"\r\n\
                             Accept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                            data.len()
                        );
                        let _ = sock.write_all(cab.as_bytes()).await;
                        let _ = sock.write_all(&data).await;
                    }
                });
            }
        });
        let (estado, destino) = (dir_temporal("crbad"), dir_temporal("crbad-dest"));
        let d = Directas::con_politica(&estado, PoliticaRed::PRUEBAS_LOCAL.con_umbral_partes(1024));
        let id = d
            .agregar(
                &format!("http://127.0.0.1:{port}/cr.bin"),
                Some("cr.bin"),
                destino.clone(),
            )
            .expect("agregar");
        let t = esperar_estado(&d, &id, EstadoDescarga::Completada).await;
        assert_eq!(std::fs::read(t.ruta.expect("ruta")).expect("leer"), payload);
        srv.abort();
        let _ = std::fs::remove_dir_all(&estado);
        let _ = std::fs::remove_dir_all(&destino);
    }

    #[tokio::test]
    async fn al_volver_a_una_conexion_un_206_no_pedido_se_rechaza() {
        let total = 2048usize;
        let payload: Vec<u8> = (0..total).map(|i| (i % 251) as u8).collect();
        let sin_rango_vistos = Arc::new(AtomicU64::new(0));
        let srv_vistos = Arc::clone(&sin_rango_vistos);
        let payload_srv = Arc::new(payload);
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let srv = tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let data = Arc::clone(&payload_srv);
                let vistos = Arc::clone(&srv_vistos);
                tokio::spawn(async move {
                    let req = leer_peticion_http(&mut sock).await;
                    let es_rango = req.lines().any(|l| {
                        l.split_once(':')
                            .is_some_and(|(k, _)| k.eq_ignore_ascii_case("range"))
                    });
                    if es_rango {
                        // Fuerza VolverASimple.
                        let _ = sock
                            .write_all(
                                b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-99/99999\r\n\
                                  Content-Length: 100\r\nETag: \"v1\"\r\nConnection: close\r\n\r\n",
                            )
                            .await;
                    } else if vistos.fetch_add(1, Ordering::SeqCst) == 0 {
                        // Primera petición: anuncia rangos y 200 OK.
                        let cab = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nETag: \"v1\"\r\n\
                             Accept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                            data.len()
                        );
                        let _ = sock.write_all(cab.as_bytes()).await;
                        let _ = sock.write_all(&data).await;
                    } else {
                        // Reapertura desde cero: devuelve un 206 que no empieza en 0.
                        let _ = sock
                            .write_all(
                                b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 10-99/2048\r\n\
                                  Content-Length: 90\r\nConnection: close\r\n\r\n",
                            )
                            .await;
                    }
                });
            }
        });
        let (estado, destino) = (dir_temporal("bad206"), dir_temporal("bad206-dest"));
        let d = Directas::con_politica(&estado, PoliticaRed::PRUEBAS_LOCAL.con_umbral_partes(1024));
        let id = d
            .agregar(
                &format!("http://127.0.0.1:{port}/bad206.bin"),
                Some("bad206.bin"),
                destino.clone(),
            )
            .expect("agregar");
        esperar_estado(&d, &id, EstadoDescarga::Error).await;
        assert!(!destino.join("bad206.bin").exists());
        srv.abort();
        let _ = std::fs::remove_dir_all(&estado);
        let _ = std::fs::remove_dir_all(&destino);
    }
}
