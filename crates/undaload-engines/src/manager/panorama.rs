//! La vista conjunta de todos los motores y lo que se hace en cada vuelta.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::PoisonError;
use std::time::{Duration, Instant};

use super::EngineManager;
use super::cola::UMBRAL_ATASCO;
use super::en_disco::EnDisco;
use super::llegada::CARPETA_ED2K;
use crate::Result;
use crate::amule::{DeEd2k, FaseEd2k};
use crate::engine::{EngineKind, EstadoDescarga, Transferencia};
use crate::estadisticas;
use crate::linea::Respiro;
use crate::salud::{self, CausaFallo};
use crate::store::Descarga;

/// Lo que se espera a que un programa local conteste.
const ESPERA_SONDEO: Duration = Duration::from_millis(1_500);

/// Instantánea conjunta de los motores disponibles.
#[derive(Clone, Debug, Default)]
pub struct Panorama {
    /// Motores que responden, por orden de preferencia.
    pub motores: Vec<EngineKind>,
    /// Transferencias de todos ellos.
    pub filas: Vec<Transferencia>,
    /// Motores que responden pero no pudieron dar su lista, con el motivo.
    pub fallos: Vec<(EngineKind, String)>,
    /// Las que esperan turno, en el orden en que empezarán.
    pub cola: Vec<String>,
    /// De ellas, las que cedieron su sitio porque apenas bajaban.
    pub cedieron: HashSet<String>,
    /// Los torrents terminados que esperan su turno para compartirse.
    pub esperan_turno: HashSet<String>,
    /// Lo que se hace para que los demás no se queden sin línea.
    pub respiro: Respiro,
    /// Los torrents que piden sus piezas de la primera a la última.
    pub en_orden: HashSet<String>,
    /// Lo que envía eD2k de lo que comparte la persona, que no tiene fila propia: bytes por segundo.
    pub subida_aparte: u64,
    /// Lo que aMule dice de cada una y no cabe en su fila.
    pub ed2k: HashMap<String, DeEd2k>,
    /// Aquellas cuyo archivo no está a la vista, y por qué.
    pub en_disco: HashMap<String, EnDisco>,
    /// Cuándo terminó cada una de las terminadas, en segundos Unix.
    pub terminaron: HashMap<String, i64>,
    /// Se ha parado y quitado algo que no se admite. No dice qué ni cuánto.
    pub se_ha_parado_algo: bool,
    /// Las de eD2k que se han dejado de compartir y no ha habido manera de que vuelvan. Cada una se da una vez.
    pub sin_compartir: Vec<String>,
}

impl EngineManager {
    /// Contadores acumulados de los torrents indicados, sin incluir otros torrents de la app.
    #[must_use]
    pub fn contadores_trafico_de(&self, hashes: &[String]) -> (u64, u64) {
        let Some(motor) = self.rqbit_actual() else {
            return (0, 0);
        };
        motor
            .contadores_trafico()
            .into_iter()
            .filter(|(hash, _, _)| {
                hashes
                    .iter()
                    .any(|propio| propio.eq_ignore_ascii_case(hash))
            })
            .fold((0_u64, 0_u64), |(bajada, subida), (_, bajo, subido)| {
                (bajada.saturating_add(bajo), subida.saturating_add(subido))
            })
    }

    /// Número de nodos DHT que el motor ve ahora, o cero si no hay DHT activa.
    #[must_use]
    pub fn nodos_dht(&self) -> u64 {
        self.rqbit_actual()
            .and_then(|motor| motor.session().get_dht().map(|dht| dht.stats()))
            .map_or(0, |stats| {
                u64::try_from(stats.routing_table_size)
                    .unwrap_or(u64::MAX)
                    .saturating_add(u64::try_from(stats.routing_table_size_v6).unwrap_or(u64::MAX))
            })
    }

    /// Estado de entrada de la red observado solo en los torrents indicados.
    #[must_use]
    pub fn estado_conexion_de(&self, hashes: &[String]) -> &'static str {
        let Some(motor) = self.rqbit_actual() else {
            return "disconnected";
        };
        let session = motor.session();
        if session.listen_addr().is_none() {
            return "disconnected";
        }
        let recibio_una = hashes.iter().any(|hash| {
            let Ok(id) = librqbit::api::TorrentIdOrHash::try_from(hash.as_str()) else {
                return false;
            };
            let Some(torrent) = session.get(id) else {
                return false;
            };
            let Some(live) = torrent.live() else {
                return false;
            };
            live.per_peer_stats_snapshot(Default::default())
                .peers
                .values()
                .any(|peer| peer.counters.incoming_tcp_connections > 0)
        });
        if recibio_una {
            "connected"
        } else {
            "firewalled"
        }
    }

    /// Serie histórica de tráfico entre `desde` y `hasta` agrupada por [`estadisticas::Paso`].
    pub fn estadisticas(
        &self,
        desde: i64,
        hasta: i64,
        paso: estadisticas::Paso,
    ) -> Result<Vec<estadisticas::Punto>> {
        self.inner.store.estadisticas(desde, hasta, paso)
    }

    /// Totales históricos acumulados (bajada, subida, ratio y terminadas).
    /// Sincroniza antes cualquier descarga ya completada en `librqbit` para que `terminadas`
    /// no aparezca a 0 si aún no se llamó a [`panorama`](Self::panorama).
    pub fn totales(&self) -> Result<estadisticas::Totales> {
        if let Some(motor) = self.rqbit_actual() {
            for fila in motor.listar() {
                if fila.estado == EstadoDescarga::Completada {
                    // Se repite en cada vuelta.
                    let _ = self.inner.store.marcar_completada(&fila.infohash);
                }
            }
        }
        self.inner.store.totales()
    }

    /// Motores que contestan ahora. eD2k corre en su propio proceso y puede no hacerlo.
    pub async fn disponibles(&self) -> Vec<EngineKind> {
        let ed2k = async {
            let cliente = self.amule_cliente().await.ok()?;
            cliente.ping().await.ok()
        };
        let ed2k = tokio::time::timeout(ESPERA_SONDEO, ed2k).await;
        [
            (EngineKind::Amule, matches!(ed2k, Ok(Some(true)))),
            (EngineKind::Rqbit, self.inner.rqbit_carpeta.is_some()),
            (EngineKind::Directa, self.directas_instancia().is_some()),
            (EngineKind::Video, self.videos_instancia().is_some()),
        ]
        .into_iter()
        .filter_map(|(motor, contesta)| contesta.then_some(motor))
        .collect()
    }

    /// Instantánea de todos los motores disponibles. Actualiza estadísticas, aplica horario,
    /// modo silencioso, límite de ratio y cola de descargas activas, y persiste el estado.
    pub async fn panorama(&self) -> Result<Panorama> {
        let motores = self.disponibles().await;
        let mut panorama = Panorama {
            motores,
            ..Panorama::default()
        };
        let mut ed2k_contesta = false;
        for motor in panorama.motores.clone() {
            match self.listar_de(motor).await {
                Ok(mut filas) => {
                    if motor == EngineKind::Amule {
                        ed2k_contesta = true;
                        panorama.subida_aparte = self.con_lo_que_comparte(&mut filas).await;
                    }
                    panorama.filas.extend(filas);
                }
                Err(error) => panorama
                    .fallos
                    .push((motor, crate::fallos::frase(error.as_ref()))),
            }
        }

        panorama.se_ha_parado_algo = self.apartar_vetadas(&mut panorama.filas).await;
        if !ed2k_contesta {
            self.aun_no_se_sabe_que_comparte();
        }
        // Antes que nada de lo que mira o abre archivos.
        self.situar_ed2k(&mut panorama.filas, ed2k_contesta)?;
        self.senalar_sin_sitio(&mut panorama.filas);

        // La lista pública de rastreadores se renueva a diario aunque la app no se cierre.
        self.renovar_publicos_en_segundo_plano();

        // Actualiza velocidad medida y aplica horario / modo silencioso.
        let vel_bajada: u64 = panorama
            .filas
            .iter()
            .filter_map(|f| f.velocidad)
            .fold(0u64, u64::saturating_add);
        let vel_subida: u64 = panorama
            .filas
            .iter()
            .filter_map(|f| f.subida)
            .fold(0u64, u64::saturating_add);
        self.repartir_limites(&panorama.filas, panorama.subida_aparte);
        self.cuidar_la_gente(&panorama.filas);
        self.actualizar_medida_velocidad(vel_bajada, vel_subida);

        // Registra tráfico por horas sin contar dos veces tras un reinicio.
        self.muestrear_trafico(&panorama.filas).await;

        // Registra las completadas ANTES de que aplicar_limite_ratio pueda pausarlas.
        let completas = panorama
            .filas
            .iter()
            .filter(|f| f.estado == EstadoDescarga::Completada)
            .map(|f| f.infohash.as_str());
        // Se repite en cada vuelta.
        let _ = self.inner.store.marcar_completadas(completas);

        // Límite de ratio.
        self.aplicar_limite_ratio(&mut panorama.filas, &mut panorama.fallos)
            .await;
        self.dar_turno_para_compartir(&mut panorama.filas, &mut panorama.fallos)
            .await;
        panorama.esperan_turno = self.esperan_para_compartirse();
        self.repasar_supersiembra(&panorama.filas);
        panorama.en_orden = self.inner.store.los_que_van_en_orden().unwrap_or_default();

        // Cola de descargas activas y cesión de hueco tras 10 min sin pares.
        let sin_pausar = self
            .gestionar_cola_en(&mut panorama.filas, Instant::now(), UMBRAL_ATASCO)
            .await;
        panorama.fallos.extend(sin_pausar);

        // Restaura la selección original cuando un archivo priorizado ya se completó.
        let a_trozos = self.a_trozos()?;
        self.revisar_prioridades().await;

        // Asegura com.apple.quarantine y ausencia de +x en toda descarga completada antes de analizar.
        self.asegurar_cuarentena_completadas(&panorama.filas).await;

        self.ensenar_lo_borrado(&mut panorama.filas);
        self.inner.store.sincronizar(&panorama.filas)?;
        self.apuntar_lo_entero(&panorama.filas, &a_trozos)?;
        panorama.cola = self.turnos();
        panorama.cedieron = self.las_que_cedieron();
        panorama.respiro = self.inner.linea.respiro();
        if ed2k_contesta {
            self.inner
                .de_ed2k
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone_into(&mut panorama.ed2k);
        }
        self.marcar_lo_que_esta_a_medias(&panorama.filas).await;
        self.mirar_lo_que_falta()?;
        panorama.en_disco = self.en_disco();
        panorama.en_disco.extend(self.lo_que_falta());
        let sin_nada = self.a_medias_sin_nada(&panorama.filas).into_iter();
        let sin_nada = sin_nada.map(|id| (id, super::EnDisco::Falta));
        panorama.en_disco.extend(sin_nada);
        panorama.sin_compartir = self.las_que_no_recoge();
        panorama.terminaron = self.inner.store.cuando_terminaron()?;
        Ok(panorama)
    }

    pub(super) async fn asegurar_cuarentena_completadas(&self, filas: &[Transferencia]) {
        for fila in filas {
            // También la que su límite acaba de dejar de compartir en esta misma vuelta.
            if !fila.terminada()
                || self
                    .inner
                    .cuarentenados
                    .lock()
                    .await
                    .contains(&fila.infohash)
            {
                continue;
            }
            // No tocar nunca archivos propios compartidos por la persona. Si no se puede saber, o el motor
            // la tiene antes de que conste de quién es, se mira en la siguiente vuelta.
            let store = &self.inner.store;
            if !matches!(store.obtener(&fila.infohash), Ok(Some(_)))
                || store.es_compartido_propio(&fila.infohash).unwrap_or(true)
            {
                continue;
            }
            {
                let mut hechos = self.inner.cuarentenados.lock().await;
                if hechos.contains(&fila.infohash) {
                    continue;
                }
                hechos.insert(fila.infohash.clone());
            }
            let ok = self.marcar_descarga_completada(fila).await;
            if !ok {
                self.inner.cuarentenados.lock().await.remove(&fila.infohash);
            }
        }
    }

    /// La de descargas, donde guarda lo que no pide otra.
    #[must_use]
    pub fn carpeta_general(&self) -> Option<PathBuf> {
        self.inner.rqbit_carpeta.clone().or_else(|| {
            self.inner
                .directas_carpeta
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        })
    }

    /// La que aMule comparte entera: en ella solo guarda él.
    pub(super) fn carpeta_de_ed2k(&self) -> Option<PathBuf> {
        Some(self.carpeta_general()?.join(CARPETA_ED2K))
    }

    /// Dónde deja aMule lo que termina: no lo dice, pero es su carpeta y su nombre.
    pub(super) fn archivo_de_ed2k(&self, nombre: &str) -> Option<PathBuf> {
        en_carpeta(&self.carpeta_de_ed2k()?, nombre)
    }

    /// Dónde puede estar una terminada: en la carpeta que se eligió, en la de eD2k si aquella no estaba, o
    /// en la general, que antes era la suya.
    pub(super) fn archivos_de_ed2k(
        &self,
        d: Option<&Descarga>,
        nombre: &str,
    ) -> Result<Vec<PathBuf>> {
        let pista = match d {
            Some(d) => self.inner.store.pista(&d.infohash)?.map(|(r, _)| r),
            None => None,
        };
        let guardada = d.and_then(|d| d.ruta.as_deref()).map(PathBuf::from);
        let en = |r: PathBuf| {
            if r.is_dir() {
                en_carpeta(&r, nombre)
            } else if r.ends_with(CARPETA_ED2K) && crate::salud::volumen_ausente(&r).is_none() {
                // La elegida, que no existe hasta que le llega algo.
                None
            } else {
                Some(r)
            }
        };
        let sitios = [
            guardada.and_then(en),
            pista.and_then(en),
            self.archivo_de_ed2k(nombre),
            self.carpeta_general().and_then(|g| en_carpeta(&g, nombre)),
        ];
        let mut todos: Vec<PathBuf> = Vec::new();
        for sitio in sitios.into_iter().flatten() {
            if !todos.contains(&sitio) {
                todos.push(sitio);
            }
        }
        Ok(todos)
    }

    async fn marcar_descarga_completada(&self, fila: &Transferencia) -> bool {
        let mut rutas = Vec::new();
        let mut raiz_base: Option<PathBuf> = None;
        match fila.motor {
            EngineKind::Rqbit => {
                if let Some(rq) = self.rqbit_actual()
                    && let Ok((salida, archivos)) = rq.rutas_archivos(&fila.infohash)
                {
                    raiz_base = Some(salida);
                    rutas = archivos;
                }
            }
            EngineKind::Amule => {
                // Mientras se comprueba cuál es el suyo, el que lo parece en su carpeta: ahí solo guarda aMule.
                let archivo = fila.ruta.clone().or_else(|| {
                    let ruta = self.archivo_de_ed2k(&fila.nombre)?;
                    ruta.is_file().then_some(ruta)
                });
                if let Some(ruta) = archivo {
                    raiz_base = self
                        .carpeta_general()
                        .filter(|c| ruta.starts_with(c))
                        .or_else(|| ruta.parent().map(Path::to_path_buf));
                    rutas.push(ruta);
                }
            }
            EngineKind::Directa | EngineKind::Video => {
                if let Some(ref ruta) = fila.ruta {
                    raiz_base = ruta.parent().map(Path::to_path_buf);
                    rutas.push(ruta.clone());
                }
            }
        }

        if rutas.is_empty() {
            return false;
        }
        let Some(raiz) = raiz_base else {
            return false;
        };
        let cuarentena = crate::cuarentena::Cuarentena::nueva(&raiz);
        let mut al_menos_uno = false;
        let mut todos_bien = true;
        let raiz_canon = std::fs::canonicalize(&raiz).ok();
        for ruta in rutas {
            let Ok(meta) = std::fs::symlink_metadata(&ruta) else {
                continue;
            };
            if !meta.file_type().is_file() {
                continue;
            }
            if let Some(ref rc) = raiz_canon
                && let Ok(archivo_canon) = std::fs::canonicalize(&ruta)
                && !archivo_canon.starts_with(rc)
            {
                todos_bien = false;
                continue;
            }
            al_menos_uno = true;
            if cuarentena.asegurar_si_falta(&ruta).is_err() {
                todos_bien = false;
            }
        }
        // Si aún no se sabe cuál es, se repite cuando se sepa.
        al_menos_uno && todos_bien && (fila.motor != EngineKind::Amule || fila.ruta.is_some())
    }

    pub(super) async fn muestrear_trafico(&self, filas: &[Transferencia]) {
        let ahora = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        if let Some(motor) = self.rqbit_actual() {
            let muestras = motor.contadores_trafico().into_iter();
            let muestras = muestras
                .map(|(hash, bajado, subido)| (format!("rqbit:{hash}"), bajado, Some(subido)));
            // Es una estadística: la siguiente muestra lleva el contador entero.
            let _ = self.inner.store.registrar_traficos(ahora, muestras);
        }
        let las_demas = filas.iter().filter(|f| f.motor != EngineKind::Rqbit);
        let muestras = las_demas.map(|fila| {
            let bajado = fila
                .tamano
                .map(|t| (fila.progreso.clamp(0.0, 100.0) / 100.0 * t as f64) as u64)
                .unwrap_or(0);
            (
                format!("{:?}:{}", fila.motor, fila.infohash),
                bajado,
                fila.subido,
            )
        });
        // Es una estadística: la siguiente muestra lleva el contador entero.
        let _ = self.inner.store.registrar_traficos(ahora, muestras);
    }

    /// Transferencias de todos los motores disponibles; error solo si no se pudo leer ninguno.
    pub async fn listar(&self) -> Result<Vec<Transferencia>> {
        let panorama = self.panorama().await?;
        match panorama.fallos.first() {
            Some((_, error)) if panorama.filas.is_empty() => Err(error.clone().into()),
            _ => Ok(panorama.filas),
        }
    }

    pub(super) async fn listar_de(&self, motor: EngineKind) -> Result<Vec<Transferencia>> {
        match motor {
            EngineKind::Rqbit if self.en_espera() => Ok(Vec::new()),
            EngineKind::Rqbit => Ok(self.rqbit().await?.listar()),
            EngineKind::Amule => {
                let leidas = self.amule_cliente().await?.listar_con_detalle().await?;
                let mut detalles = HashMap::new();
                let mut filas = Vec::with_capacity(leidas.len());
                for (fila, detalle) in leidas {
                    detalles.insert(fila.infohash.clone(), detalle);
                    filas.push(fila);
                }
                *self
                    .inner
                    .de_ed2k
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = detalles;
                Ok(filas)
            }
            EngineKind::Directa => {
                let Some(dir) = self.directas_instancia() else {
                    return Ok(Vec::new());
                };
                let mut filas = dir.transferencias();
                for f in &mut filas {
                    f.motor = EngineKind::Directa;
                }
                Ok(filas)
            }
            EngineKind::Video => Ok(self
                .videos_instancia()
                .map(|v| v.transferencias())
                .unwrap_or_default()),
        }
    }

    /// Lo último que dijo aMule de una descarga.
    fn de_ed2k(&self, id: &str) -> Option<DeEd2k> {
        self.inner
            .de_ed2k
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(id)
            .copied()
    }

    /// Suma a `filas` lo que aMule está enviando. Lo terminado sale de su lista de descargas al reabrirlo,
    /// pero se sigue compartiendo: vuelve como fila. Devuelve lo que sube de lo que no es de ninguna.
    async fn con_lo_que_comparte(&self, filas: &mut Vec<Transferencia>) -> u64 {
        let Ok(cliente) = self.amule_cliente().await else {
            return 0;
        };
        let ahora = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let mut aparte = 0;
        // Si no lo dice, en la vuelta siguiente.
        let Ok(lista) = cliente.compartidos().await else {
            self.aun_no_se_sabe_que_comparte();
            return 0;
        };
        self.recompartir_las_que_faltan(&lista, filas);
        for c in lista {
            if !c.incompleto && self.vetado_al_compartir(&c.hash, &c.nombre) {
                continue;
            }
            let i = filas.iter().position(|f| f.infohash == c.hash).or_else(|| {
                let d = self.inner.store.obtener(&c.hash).ok().flatten()?;
                if d.motor != EngineKind::Amule || c.incompleto {
                    return None;
                }
                filas.push(Transferencia {
                    infohash: d.infohash,
                    nombre: d.nombre,
                    progreso: 100.0,
                    estado: EstadoDescarga::Completada,
                    tamano: Some(c.tamano),
                    motor: EngineKind::Amule,
                    velocidad: None,
                    restante: None,
                    ruta: None,
                    subida: None,
                    subido: None,
                    pares: None,
                    comprobando: false,
                });
                Some(filas.len() - 1)
            });
            if let Some(i) = i {
                filas[i].subida = Some(c.velocidad_subida);
                filas[i].subido = Some(c.subido_total);
            } else {
                aparte += c.velocidad_subida;
                // Es una estadística: la siguiente muestra lleva el contador entero.
                let _ = self.inner.store.registrar_trafico(
                    ahora,
                    &format!("ed2k:{}", c.hash),
                    0,
                    Some(c.subido_total),
                );
            }
        }
        aparte
    }

    /// Por qué no podrá seguir una que está en pausa; nada si solo está parada.
    #[must_use]
    pub fn pega_en_pausa(&self, id: &str) -> Option<String> {
        let directas = self.directas_instancia()?;
        directas
            .le_falta_la_clave(id)
            .then(|| directas.fallo(id))
            .flatten()
    }

    /// Por qué falló o se detuvo una descarga de cualquier motor, dicho en una frase para la
    /// persona.
    #[must_use]
    pub fn motivo_fallo(&self, id: &str) -> Option<String> {
        if let Some(m) = self
            .motivo_de_lo_suyo(id)
            .or_else(|| self.motivo_de_tocarla(id))
        {
            return Some(m);
        }
        if let Some(m) = self
            .directas_instancia()
            .and_then(|d| d.fallo(id))
            .or_else(|| self.videos_instancia()?.fallo(id))
        {
            return Some(m);
        }
        if let Some(rq) = self.rqbit_actual()
            && let Some((_, motivo)) = rq.torrents_en_error().into_iter().find(|(h, _)| h == id)
        {
            return Some(motivo);
        }
        match self.de_ed2k(id).and_then(|d| d.fase) {
            Some(FaseEd2k::SinEspacio) => {
                return Some(CausaFallo::DiscoLleno.mensaje_usuario(None));
            }
            Some(FaseEd2k::Averiada) => {
                return Some(
                    "eD2k no puede leer o escribir lo que lleva descargado. Quítala y vuelve a pedirla"
                        .to_owned(),
                );
            }
            Some(FaseEd2k::SinDecir) => {
                return Some("eD2k la ha parado y no dice por qué. Prueba a continuar".to_owned());
            }
            _ => {}
        }
        if let Some(motivo) = self.motivo_sin_sitio(id) {
            return Some(motivo);
        }
        if let Some(causa) = self.motivo_atasco(id) {
            return Some(causa.mensaje_usuario(self.inner.rqbit_carpeta.as_deref()));
        }
        if let Ok(Some(d)) = self.inner.store.obtener(id)
            && d.estado == EstadoDescarga::Error
            && let Some(ref ruta) = d.ruta
            && let Err(causa) = salud::carpeta_escribible(Path::new(ruta))
        {
            return Some(causa.mensaje_usuario(Some(Path::new(ruta))));
        }
        None
    }

    /// De qué es el fallo de `id`, con tipo: de ello depende qué lo arregla. De lo que ningún motor clasifica
    /// se lee en `motivo`, lo que se ha dicho de ella.
    #[must_use]
    pub fn causa_fallo(&self, id: &str, motivo: &str) -> CausaFallo {
        let de_web = self.directas_instancia().and_then(|d| d.causa(id));
        let de_video = || self.videos_instancia()?.causa(id);
        let sin_sitio = || self.motivo_sin_sitio(id).map(|_| CausaFallo::DiscoLleno);
        de_web
            .or_else(de_video)
            .or_else(sin_sitio)
            .or_else(|| self.motivo_atasco(id))
            .unwrap_or_else(|| CausaFallo::clasificar_texto(motivo, None))
    }

    /// La página de una descarga de una web o de un vídeo que ha fallado por algo que aquí no se arregla: un
    /// captcha, un límite, varios archivos entre los que elegir.
    #[must_use]
    pub fn pagina_del_fallo(&self, id: &str) -> Option<String> {
        let de_web = self
            .directas_instancia()
            .and_then(|d| d.pagina_del_fallo(id));
        de_web.or_else(|| self.videos_instancia()?.pagina_del_fallo(id))
    }
}

/// `nombre` lo dice otro programa: que no salga de la carpeta.
pub(super) fn en_carpeta(carpeta: &Path, nombre: &str) -> Option<PathBuf> {
    let suelto = !matches!(nombre, "" | "." | "..") && !nombre.contains(['/', '\\']);
    suelto.then(|| carpeta.join(nombre))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compartir::OpcionesCompartir;
    use crate::manager::pruebas::{con_ed2k_en, leer_peticion};
    use crate::store::{Descarga, Store};
    use std::io::Write;
    use std::net::TcpListener;

    /// Huellas eD2k con la medida de verdad: otra más corta no vale en un enlace.
    const AA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const BB: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    /// Un aMule de mentira con una a medias, sin sitio, y tres compartidas: ella, una que ya no está en su
    /// lista de descargas y otra que comparte la persona.
    async fn con_amule(m: EngineManager) -> EngineManager {
        let listener = TcpListener::bind((crate::rqbit::anfitrion(), 0)).expect("bind");
        let puerto = listener.local_addr().expect("addr").port();
        std::thread::spawn(move || {
            for mut flujo in listener.incoming().flatten() {
                let Some(peticion) = leer_peticion(&mut flujo) else {
                    continue;
                };
                let comparte = |hash: &str, sube: u64, incompleto: bool| {
                    serde_json::json!({
                        "hash": hash, "name": "x", "size_bytes": 6, "incomplete": incompleto,
                        "uploaded_bytes_total": sube * 100, "upload_speed_bytes_per_second": sube,
                    })
                };
                let cuerpo = if peticion.contains("/api/v1/downloads") {
                    serde_json::json!({ "downloads": [{
                        "hash": AA, "name": "a.avi", "size_bytes": 6, "status": "insufficient_disk",
                        "sources": { "total": 312, "transferring": 3 },
                    }]})
                } else if peticion.contains("/api/v1/shared") {
                    serde_json::json!({ "shared": [
                        comparte(AA, 1, true), comparte(BB, 20, false), comparte("cc", 300, false),
                    ]})
                } else {
                    serde_json::json!({ "status": "ok", "ok": true })
                }
                .to_string();
                let _ = write!(
                    &mut flujo,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",
                    cuerpo.len()
                );
            }
        });
        con_ed2k_en(m, puerto).await
    }

    fn de_ed2k(id: &str, estado: EstadoDescarga) -> Descarga {
        Descarga {
            infohash: id.into(),
            nombre: format!("{id}.avi"),
            motor: EngineKind::Amule,
            estado,
            progreso: 50.0,
            tamano: Some(6),
            ruta: None,
        }
    }

    #[tokio::test]
    async fn lo_que_sube_ed2k_tambien_cuenta() {
        let m = con_amule(EngineManager::nueva(Store::en_memoria().expect("store"))).await;
        for d in [
            de_ed2k(AA, EstadoDescarga::Descargando),
            de_ed2k(BB, EstadoDescarga::Completada),
        ] {
            m.store().alta(&d).expect("alta");
        }
        for _ in 0..2 {
            let p = m.panorama().await.expect("panorama");
            let sube = |id: &str| p.filas.iter().find(|f| f.infohash == id).map(|f| f.subida);
            assert_eq!(sube(AA), Some(Some(1)));
            assert_eq!(sube(BB), Some(Some(20)), "terminada en otra sesión");
            assert_eq!((sube("cc"), p.subida_aparte), (None, 300));
            assert_eq!(p.ed2k[AA].enviando, Some(3));
        }
        assert_eq!(
            m.totales().expect("totales").subido,
            32_100,
            "una vez cada uno"
        );
        let causa = m.motivo_fallo(AA).expect("causa");
        assert!(salud::falta_sitio(&causa), "{causa}");
    }

    #[tokio::test]
    async fn pedir_otra_vez_una_de_ed2k_no_toca_su_ficha() {
        let m = con_amule(EngineManager::nueva(Store::en_memoria().expect("store"))).await;
        let archivo =
            std::env::temp_dir().join(format!("undaload-repetida-{}", std::process::id()));
        std::fs::write(&archivo, b"lo mio").expect("archivo");
        let terminada = Descarga {
            ruta: Some(archivo.display().to_string()),
            ..de_ed2k(BB, EstadoDescarga::Completada)
        };
        for d in [de_ed2k(AA, EstadoDescarga::Descargando), terminada] {
            m.store().alta(&d).expect("alta");
            let enlace = format!("ed2k://|file|otro nombre.avi|6|{}|/", d.infohash);
            assert_eq!(m.agregar(&enlace, None).await.expect("alta"), d.infohash);
            assert_eq!(m.store().obtener(&d.infohash).unwrap(), Some(d));
        }
        let _ = std::fs::remove_file(&archivo);
    }

    #[tokio::test]
    async fn el_fallo_de_un_motor_se_cuenta_y_no_oculta_los_demas() {
        // eD2k contesta, pero su lista no tiene la forma esperada.
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let puerto = listener.local_addr().expect("addr").port();
        std::thread::spawn(move || {
            for flujo in listener.incoming() {
                let Ok(mut flujo) = flujo else { continue };
                let Some(peticion) = leer_peticion(&mut flujo) else {
                    continue;
                };
                let cuerpo = if peticion.contains("/health") {
                    r#"{"ok":true}"#
                } else {
                    "roto"
                };
                let _ = write!(
                    &mut flujo,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",
                    cuerpo.len()
                );
            }
        });
        let base = std::env::temp_dir().join(format!("undaload-mgr-fallo-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("base");
        let manager = EngineManager::nueva(Store::en_memoria().expect("store")).con_directas(&base);
        let manager = con_ed2k_en(manager, puerto).await;
        let panorama = manager.panorama().await.expect("panorama");
        assert_eq!(panorama.motores, [EngineKind::Amule, EngineKind::Directa]);
        assert_eq!(panorama.fallos.len(), 1);
        assert_eq!(panorama.fallos[0].0, EngineKind::Amule);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn estadisticas_no_cuentan_dos_veces_tras_reinicio() {
        let store = Store::en_memoria().expect("store");
        let base_ts = 1_760_000_000_i64;
        let d1 = store
            .registrar_trafico(base_ts, "rqbit:abc", 1000, Some(200))
            .expect("d1");
        assert_eq!(d1, (1000, 200));
        // Mismo valor tras reinicio: delta 0.
        let d2 = store
            .registrar_trafico(base_ts + 60, "rqbit:abc", 1000, Some(200))
            .expect("d2");
        assert_eq!(d2, (0, 0));
        // Avance normal.
        let d3 = store
            .registrar_trafico(base_ts + 120, "rqbit:abc", 1500, Some(450))
            .expect("d3");
        assert_eq!(d3, (500, 250));
        // Se recomprueba desde cero: lo que ya estaba en disco no cuenta otra vez; lo subido sí.
        let d4 = store
            .registrar_trafico(base_ts + 180, "rqbit:abc", 300, Some(50))
            .expect("d4");
        assert_eq!(d4, (0, 50));

        // Día siguiente con tráfico para comprobar racha de 2 días seguidos.
        store
            .sumar_trafico(base_ts + 86_400, 200, 100)
            .expect("dia2");
        store
            .alta(&Descarga {
                infohash: "abc".to_string(),
                nombre: "Hecho".to_string(),
                motor: EngineKind::Rqbit,
                estado: EstadoDescarga::Completada,
                progreso: 100.0,
                tamano: Some(2000),
                ruta: None,
            })
            .expect("alta");

        let por_hora = store
            .estadisticas(base_ts, base_ts + 86_400, estadisticas::Paso::Hora)
            .expect("horas");
        assert_eq!(por_hora.len(), 2);
        assert_eq!(por_hora[0].bajado, 1500);
        assert_eq!(por_hora[0].subido, 500);

        let por_dia = store
            .estadisticas(base_ts, base_ts + 86_400, estadisticas::Paso::Dia)
            .expect("dias");
        assert_eq!(por_dia.len(), 2);

        let por_mes = store
            .estadisticas(base_ts, base_ts + 86_400, estadisticas::Paso::Mes)
            .expect("mes");
        assert_eq!(por_mes.len(), 1);
        assert_eq!(por_mes[0].bajado, 1700);

        let tot = store.totales().expect("totales");
        assert_eq!(tot.bajado, 1700);
        assert_eq!(tot.subido, 600);
        assert!((tot.ratio - 600.0 / 1700.0).abs() < 0.001);
        assert_eq!(tot.terminadas, 1);
    }

    /// Al compartir, el motor la tiene un instante antes de que conste de quién es.
    #[tokio::test]
    async fn lo_que_no_consta_de_quien_es_no_se_marca() {
        use std::os::unix::fs::PermissionsExt as _;
        let base =
            std::env::temp_dir().join(format!("undaload-mgr-sin-dueno-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("base");
        let guion = base.join("mio.sh");
        std::fs::write(&guion, "#!/bin/sh\n").expect("guion");
        std::fs::set_permissions(&guion, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        let manager = crate::manager::pruebas::gestor(&base);
        let opciones = OpcionesCompartir {
            nombre: None,
            trackers: vec![],
            privado: false,
            en_ed2k: false,
            ..OpcionesCompartir::default()
        };
        let suyo = manager
            .compartir(&guion, opciones)
            .await
            .expect("compartir");
        manager.store().quitar(&suyo.infohash).expect("sin ficha");
        let motor = manager.rqbit().await.expect("motor");
        let id = crate::rqbit::hash_o_id(&suyo.infohash).expect("id");
        let torrent = motor.session().get(id).expect("torrent");
        torrent.wait_until_completed().await.expect("completo");
        manager.panorama().await.expect("panorama");
        let modo = std::fs::metadata(&guion)
            .expect("guion")
            .permissions()
            .mode();
        assert_eq!(modo & 0o777, 0o755);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn totales_terminadas_cuenta_descarga_completada_en_rqbit() {
        let base = std::env::temp_dir().join(format!("undaload-mgr-term-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("base");

        let archivo = base.join("hecho.bin");
        std::fs::write(&archivo, vec![4u8; 32_768]).expect("archivo");
        let manager = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_rqbit_persistente(&base, &base.join(".sesion"));
        let comp = manager
            .compartir(
                &archivo,
                OpcionesCompartir {
                    nombre: None,
                    trackers: vec![],
                    privado: false,
                    en_ed2k: true,
                    ..OpcionesCompartir::default()
                },
            )
            .await
            .expect("compartir");
        let handle = manager
            .rqbit()
            .await
            .expect("rqbit")
            .session()
            .get(crate::rqbit::hash_o_id(&comp.infohash).expect("id"))
            .expect("handle");
        handle.wait_until_completed().await.expect("completado");

        // Lo que comparte la persona no lo ha bajado.
        assert_eq!(manager.totales().expect("totales").terminadas, 0);
        manager
            .store()
            .quitar_compartido_propio(&comp.infohash)
            .expect("como bajada");

        // Incluso antes de llamar a panorama(), totales().terminadas debe reflejarlo.
        assert_eq!(manager.totales().expect("totales").terminadas, 1);

        // Y si el límite de ratio pausa la fila en panorama(), sigue contando como terminada.
        manager.limite_ratio(Some(0.0));
        let _ = manager.panorama().await.expect("panorama");
        assert_eq!(manager.totales().expect("totales 2").terminadas, 1);

        let _ = std::fs::remove_dir_all(&base);
    }
}
