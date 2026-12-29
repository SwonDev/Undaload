//! Lo que se le puede cambiar a un torrent propio (cuándo deja de compartirse, límites,
//! rastreadores, carpeta, comprobación) y lo que se trae de otros programas.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use super::EngineManager;
use super::mudandose::lo_suyo;
use crate::Result;
use crate::abridor::Marcha;
use crate::bencode;
use crate::engine::{EngineKind, EstadoDescarga};
use crate::fallos::HaFallado as _;
use crate::importar::{Candidato, Descartado, Examen};
use crate::rastreadores;
use crate::rqbit::{AMedias, Apuntes, LimitesTorrent, Quedan, RqbitEngine, Vuelta};
use crate::salida::Salida;
use crate::store::{AjustesTorrent, AltaEntera, Descarga, ReglaCompartir, Store};

/// Cada cuánto se reintenta una lista pública que no se pudo bajar.
const REINTENTAR_LISTA: Duration = Duration::from_secs(60 * 60);

/// Qué ha pasado al traer los torrents de otro programa.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Importacion {
    pub anadidos: usize,
    pub ya_estaban: usize,
    pub fallidos: Vec<Descartado>,
}

/// Los nombres de un torrent.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NombresTorrent {
    /// Cada archivo, con su número, donde está ahora dentro de su carpeta.
    pub actuales: Vec<(usize, PathBuf)>,
    /// Como venía en el `.torrent`.
    pub originales: Vec<(usize, PathBuf)>,
    /// Su carpeta propia, si tiene: cómo se llama y cómo venía.
    pub carpeta: Option<(String, String)>,
}

/// Los cambios de un torrent, apuntados en la base.
pub(super) struct EnLaBase<'a>(pub(super) &'a Store, pub(super) &'a str);

impl Apuntes for EnLaBase<'_> {
    fn empezar(&self, vuelta: &Vuelta) -> Result<()> {
        self.0
            .empezar_cambio(self.1, &serde_json::to_string(vuelta)?)
    }
    fn terminar(&self, quedan: &Quedan) -> Result<()> {
        self.0.terminar_cambio(self.1, quedan)
    }
    fn olvidar(&self) -> Result<()> {
        self.0.olvidar_cambio(self.1)
    }
}

impl EngineManager {
    /// Activa o desactiva los rastreadores públicos desde el arranque.
    #[must_use]
    pub fn con_rastreadores_publicos(self, activos: bool) -> Self {
        *self
            .inner
            .rastreadores_publicos
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = activos;
        self
    }

    pub(super) fn publicos_activos(&self) -> bool {
        *self
            .inner
            .rastreadores_publicos
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Cambia el ajuste en marcha. Al apagarlo se quitan de los torrents los que puso la app.
    pub async fn fijar_rastreadores_publicos(&self, activos: bool) -> Result<()> {
        *self
            .inner
            .rastreadores_publicos
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = activos;
        let motor = self.rqbit_actual();
        if activos {
            if let Some(motor) = &motor {
                motor.fijar_publicos(self.publicos_vigentes());
            }
            self.renovar_publicos_en_segundo_plano();
            return Ok(());
        }
        let Some(motor) = motor else {
            // Sin motor no hay nada en marcha: se limpian al arrancarlo.
            return Ok(());
        };
        motor.fijar_publicos(Vec::new());
        let mut fallo = None;
        for (infohash, ajustes) in self.inner.store.todos_ajustes()? {
            if ajustes.publicos.is_empty() {
                continue;
            }
            // El fallo de uno no deja a los demás con los suyos; retirarlos otra vez no hace nada.
            let retirado = motor
                .retirar_rastreadores(&infohash, &ajustes.publicos)
                .await
                .and_then(|()| self.inner.store.guardar_publicos(&infohash, &[]));
            if let Err(error) = retirado {
                fallo = Some(error);
            }
        }
        fallo.map_or(Ok(()), Err)
    }

    fn ruta_publicos(&self) -> Option<PathBuf> {
        self.inner
            .rqbit_sesion
            .as_ref()
            .or(self.inner.rqbit_carpeta.as_ref())
            .map(|base| base.join("rastreadores.txt"))
    }

    /// La lista que toca usar: ninguna si está apagado o hay una VPN elegida (con ella la sesión no
    /// contacta con rastreadores, que obligarían a preguntar nombres fuera del túnel).
    pub(super) fn publicos_vigentes(&self) -> Vec<String> {
        if !self.publicos_activos() || self.interfaz_vpn().is_some() {
            return Vec::new();
        }
        self.ruta_publicos()
            .map(|ruta| rastreadores::guardada(&ruta))
            .unwrap_or_default()
    }

    /// Baja la lista si tiene más de un día, sin hacer esperar a nadie.
    pub(super) fn renovar_publicos_en_segundo_plano(&self) {
        // Al desarrollar no se usan: ver `aislada` en la sesión.
        if !self.publicos_activos()
            || self.interfaz_vpn().is_some()
            || crate::rqbit::solo_en_este_mac()
            || self.en_espera()
        {
            return;
        }
        let Some(ruta) = self.ruta_publicos() else {
            return;
        };
        let Ok(rt) = tokio::runtime::Handle::try_current() else {
            return;
        };
        if !rastreadores::caducada(&ruta) {
            return;
        }
        {
            let mut intento = self
                .inner
                .publicos_intento
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if intento.is_some_and(|t| t.elapsed() < REINTENTAR_LISTA) {
                return;
            }
            *intento = Some(Instant::now());
        }
        let gestor = self.clone();
        // Antes que la red: si cambia entre las dos cosas, ya consta en el corte.
        let corte = self.corte_de_red();
        let salida = Salida::por(self.salida_de_la_app());
        rt.spawn(async move {
            let renovar = rastreadores::renovar(&ruta, rastreadores::FUENTE, &salida);
            if corte
                .run_until_cancelled(renovar)
                .await
                .is_some_and(|hecho| hecho.is_ok())
                && let Some(motor) = gestor.rqbit_actual()
            {
                motor.fijar_publicos(gestor.publicos_vigentes());
            }
        });
    }

    /// Antes de abrir la sesión, pone o quita los públicos en los `.torrent` que ella guarda: así no
    /// hay que volver a dar de alta nada.
    pub(super) fn preparar_publicos(&self, sesion: &Path) {
        if self.interfaz_vpn().is_some() {
            return;
        }
        let lista = self.publicos_vigentes();
        let activos = self.publicos_activos();
        let por_i2p = self
            .inner
            .rqbit_red
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .i2p;
        let Ok(entradas) = std::fs::read_dir(sesion) else {
            return;
        };
        for ruta in entradas.flatten().map(|e| e.path()) {
            if ruta.extension().is_none_or(|e| e != "torrent") {
                continue;
            }
            let Some(infohash) = ruta
                .file_stem()
                .and_then(|s| s.to_str())
                .filter(|s| s.len() == 40)
            else {
                continue;
            };
            let Ok((puestos, quitados)) = self
                .inner
                .store
                .ajustes_torrent(infohash)
                .map(|a| (a.publicos, a.quitados))
            else {
                continue;
            };
            // Lo que ya los lleva no se toca; lo que la persona comparte suyo, tampoco.
            let pendiente = if activos && !puestos.is_empty() {
                // A uno que va solo por I2P se los pudo poner una versión anterior.
                por_i2p
            } else if activos {
                !lista.is_empty()
                    && !self
                        .inner
                        .store
                        .es_compartido_propio(infohash)
                        .unwrap_or(true)
            } else {
                !puestos.is_empty()
            };
            if !pendiente {
                continue;
            }
            let Ok(bytes) = std::fs::read(&ruta) else {
                continue;
            };
            let Ok(mut actuales) = bencode::rastreadores(&bytes) else {
                continue;
            };
            let mut nuevos: Vec<String> = Vec::new();
            let suyos: Vec<String> = actuales
                .iter()
                .filter(|url| !puestos.contains(url))
                .cloned()
                .collect();
            let solo_i2p = rastreadores::solo_i2p(&suyos);
            if activos && (solo_i2p == puestos.is_empty()) {
                // Ya está como tiene que estar.
                continue;
            }
            if activos && !solo_i2p {
                if bencode::es_privado(&bytes) {
                    continue;
                }
                nuevos.extend(
                    lista
                        .iter()
                        .filter(|p| !actuales.contains(p) && !quitados.contains(p))
                        .cloned(),
                );
                if nuevos.is_empty() {
                    continue;
                }
                actuales.extend(nuevos.iter().cloned());
            } else {
                actuales = suyos;
            }
            let Ok(reescrito) = bencode::con_rastreadores(&bytes, &actuales) else {
                continue;
            };
            if crate::guardado::guardar(&ruta, &reescrito).is_ok()
                && self
                    .inner
                    .store
                    .guardar_publicos(infohash, &nuevos)
                    .is_err()
            {
                // Sin apuntarlos no se sabría quitarlos: se deja como estaba. Si tampoco se puede,
                // no hay más que hacer hasta la siguiente apertura.
                let _ = crate::guardado::guardar(&ruta, &bytes);
            }
        }
    }

    /// Lo que librqbit no recuerda entre arranques: la lista pública, el nombre y los límites de
    /// cada torrent, y las semillas web de los magnets que se añadieron con librqbit 9.1.0.
    pub(super) async fn aplicar_ajustes(&self, motor: &RqbitEngine) {
        motor.fijar_publicos(self.publicos_vigentes());
        self.aplicar_a_fondo(motor);
        for torrent in motor.listar() {
            self.anotar_v2(motor, &torrent.infohash);
        }
        for (infohash, ajustes) in self.inner.store.todos_ajustes().unwrap_or_default() {
            if let Some(nombre) = &ajustes.nombre {
                motor.recordar_nombre(&infohash, nombre);
            }
            motor.recordar_renombres(&infohash, ajustes.renombres);
            if ajustes.en_orden {
                // Solo falla si ya no está en la sesión.
                let _ = motor.en_orden(&infohash, true);
            }
            if ajustes.limites != LimitesTorrent::default() {
                // Solo falla si ya no está en la sesión; lo apuntado sigue para cuando vuelva.
                let _ = motor.limitar(&infohash, ajustes.limites);
            }
        }
        for (infohash, urls) in self.inner.store.webseeds().unwrap_or_default() {
            // Sin ellas baja igual de los pares, y se repite en la siguiente apertura.
            let _ = motor.sumar_semillas_web(&infohash, &urls).await;
        }
    }

    fn anotar_v2(&self, motor: &RqbitEngine, infohash: &str) {
        if let Some(v2) = motor.v2_de(infohash) {
            // Se vuelve a apuntar en cada apertura.
            let _ = self.inner.store.guardar_v2(infohash, &v2);
        }
    }

    /// Magnet con el que se vuelve a encontrar un torrent guardado.
    pub(super) fn magnet_de(&self, infohash: &str) -> String {
        let v2 = self.inner.store.v2_de(infohash).ok().flatten();
        // El de uno solo v2 es el suyo recortado.
        let v1 = v2.as_ref().is_none_or(|v2| !v2.starts_with(infohash));
        crate::compartir::construir_magnet(v1.then_some(infohash), v2.as_deref(), None, &[])
    }

    /// Apunta lo que se sabe de un torrent recién añadido.
    pub(super) fn anotar_alta(&self, motor: &RqbitEngine, infohash: &str) {
        self.anotar_v2(motor, infohash);
        let puestos = motor.publicos_anadidos(infohash);
        if !puestos.is_empty() {
            // Sin apuntarlos se quedan en ese torrent aunque se apague la lista; la descarga no
            // cambia, y el alta ya está hecha.
            let _ = self.inner.store.guardar_publicos(infohash, &puestos);
        }
        self.renovar_publicos_en_segundo_plano();
    }

    /// El motor propio, si la descarga es suya.
    pub(super) async fn propio(&self, infohash: &str) -> Result<RqbitEngine> {
        if self.motor_de(infohash).await? != EngineKind::Rqbit {
            return Err("solo se puede con los torrents de Undaload".into());
        }
        self.rqbit().await
    }

    /// Volver a dar de alta quita el torrent un instante y la cola lo daría por desaparecido: se
    /// saca y se devuelve a su sitio.
    pub(super) async fn sin_perder_turno<F, Fut, T>(&self, infohash: &str, operacion: F) -> T
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = T>,
    {
        let turno = {
            let mut cola = self
                .inner
                .cola
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let turno = cola.orden.iter().position(|h| h == infohash);
            if let Some(i) = turno {
                cola.orden.remove(i);
            }
            turno
        };
        let hecho = operacion().await;
        if let Some(i) = turno {
            let mut cola = self
                .inner
                .cola
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let i = i.min(cola.orden.len());
            cola.orden.insert(i, infohash.to_string());
        }
        hecho
    }

    /// Lo cambiado en un torrent.
    pub fn ajustes_torrent(&self, infohash: &str) -> Result<AjustesTorrent> {
        self.inner.store.ajustes_torrent(infohash)
    }

    /// Cambia cuándo deja de compartirse. Lo que ya estaba parado sigue parado hasta retomarlo.
    pub async fn fijar_regla(&self, infohash: &str, regla: ReglaCompartir) -> Result<()> {
        self.inner.store.guardar_regla(infohash, regla)?;
        self.inner.pausados_por_ratio.lock().await.remove(infohash);
        Ok(())
    }

    /// Los límites que tiene ella sola, sin esperar a nada: si su motor está arrancando, los guardados.
    #[must_use]
    pub fn limites_puestos(&self, motor: EngineKind, infohash: &str) -> LimitesTorrent {
        let solo_bajada = |bajada| LimitesTorrent {
            bajada,
            subida: None,
        };
        match motor {
            EngineKind::Rqbit => match self.rqbit_actual() {
                Some(motor) => motor.limites_de(infohash),
                None => self
                    .ajustes_torrent(infohash)
                    .map(|a| a.limites)
                    .unwrap_or_default(),
            },
            EngineKind::Directa => {
                let directas = self.directas_instancia();
                solo_bajada(directas.and_then(|d| d.limite_de(infohash)))
            }
            EngineKind::Video => {
                let videos = self.videos_instancia();
                solo_bajada(videos.and_then(|v| v.limite_de(infohash)))
            }
            // eD2k no los admite por archivo.
            EngineKind::Amule => LimitesTorrent::default(),
        }
    }

    /// Cambia solo los límites que se dan y deja el otro como estaba. `Some(None)` lo quita.
    ///
    /// # Errors
    /// Los de [`Self::fijar_limites`], y pedir el de subida de algo que no se comparte.
    pub async fn cambiar_limites(
        &self,
        infohash: &str,
        bajada: Option<Option<std::num::NonZeroU32>>,
        subida: Option<Option<std::num::NonZeroU32>>,
    ) -> Result<()> {
        let motor = self.motor_de(infohash).await?;
        if subida.flatten().is_some() && matches!(motor, EngineKind::Directa | EngineKind::Video) {
            return Err("eso no se comparte: solo tiene límite de descarga".into());
        }
        let puestos = self.limites_puestos(motor, infohash);
        let limites = LimitesTorrent {
            bajada: bajada.unwrap_or(puestos.bajada),
            subida: subida.unwrap_or(puestos.subida),
        };
        self.fijar_limites(infohash, limites).await
    }

    /// Pone límites de velocidad a una descarga. De webs y vídeos solo cuenta el de bajada: no se suben.
    ///
    /// # Errors
    /// Si es de eD2k, que no los admite por archivo, o no se puede guardar.
    pub async fn fijar_limites(&self, infohash: &str, limites: LimitesTorrent) -> Result<()> {
        match self.motor_de(infohash).await? {
            EngineKind::Rqbit => {}
            EngineKind::Directa => {
                let directas = self
                    .directas_instancia()
                    .ok_or("descargas directas no configuradas")?;
                return directas.limitar(infohash, limites.bajada);
            }
            EngineKind::Video => {
                return self
                    .videos_configurados()?
                    .limitar(infohash, limites.bajada);
            }
            EngineKind::Amule => {
                return Err("eD2k no admite un límite para cada descarga: vale el de todas".into());
            }
        }
        let motor = self.propio(infohash).await?;
        self.inner.store.guardar_limites(infohash, limites)?;
        motor.limitar(infohash, limites)
    }

    /// El motor propio, si a lo de dentro de `infohash` se le puede cambiar el nombre.
    async fn renombrable(&self, infohash: &str) -> Result<RqbitEngine> {
        let motor = self.propio(infohash).await?;
        if self.inner.store.es_compartido_propio(infohash)? {
            return Err("es algo tuyo que compartes: sus archivos se quedan como están".into());
        }
        Ok(motor)
    }

    /// Llama de otra forma a archivos y carpetas de un torrent, y a la suya si se da `carpeta` (ver
    /// [`RqbitEngine::renombrar`]). La huella y lo que se comparte no cambian, y no se vuelve a bajar
    /// nada.
    ///
    /// # Errors
    /// Si un nombre no vale o ya está cogido, o si no se puede cambiar o guardar. Entonces no cambia
    /// ninguno.
    pub async fn renombrar_en_torrent(
        &self,
        infohash: &str,
        cambios: &[(PathBuf, String)],
        carpeta: Option<&str>,
    ) -> Result<()> {
        let motor = self.renombrable(infohash).await?;
        let _cambio = self.inner.cambio.lock().await;
        let apuntes = EnLaBase(&self.inner.store, infohash);
        let _mudandose = self.empieza_una_mudanza();
        let antes = lo_suyo(&motor, infohash);
        self.sin_perder_turno(infohash, || {
            motor.renombrar(infohash, cambios, carpeta, &apuntes)
        })
        .await?;
        self.que_lo_sigan(antes, lo_suyo(&motor, infohash));
        Ok(())
    }

    /// Cómo se llama lo de un torrent y cómo venía, para cambiarlo.
    ///
    /// # Errors
    /// Si es algo que la persona comparte suyo, no es un torrent o aún no se sabe qué trae.
    pub async fn nombres_de(&self, infohash: &str) -> Result<NombresTorrent> {
        let motor = self.renombrable(infohash).await?;
        let carpeta = motor
            .carpeta_propia_de(infohash)
            .and_then(|c| c.file_name().map(|n| n.to_string_lossy().into_owned()));
        Ok(NombresTorrent {
            actuales: motor.archivos_de(infohash)?,
            originales: motor.originales_de(infohash)?,
            carpeta: carpeta.zip(motor.nombre_original(infohash)),
        })
    }

    /// Deshace los cambios de nombre o de carpeta que no llegaron al final porque la app se cerró. Con la
    /// sesión aún sin abrir.
    pub(super) async fn deshacer_a_medias(&self, sesion: &Path) {
        // Con uno en marcha hay que esperar a que acabe: lo apuntado es suyo.
        let _cambio = self.inner.cambio.lock().await;
        let store = &self.inner.store;
        for (infohash, texto) in store.cambios_a_medias().unwrap_or_default() {
            let Ok(AMedias::Cambio(vuelta)) = serde_json::from_str(&texto) else {
                continue;
            };
            let vuelto = vuelta.deshacer();
            if let Err(e) = vuelta.reponer(&infohash, sesion) {
                undaload_sistema::diario::anotar("torrents", e);
                continue;
            }
            // Si no se puede borrar o cambiar, vale lo de antes y la próxima vez se repite igual.
            let _ = if vuelto {
                store.olvidar_cambio(&infohash)
            } else {
                // Falta su disco: se vuelve a intentar al abrir otra vez, o al añadirlo de nuevo.
                serde_json::to_string(&AMedias::Cambio(vuelta.repuesta()))
                    .map_err(Into::into)
                    .and_then(|v| store.cambiar_apunte(&infohash, &v))
            };
        }
    }

    /// Antes de volver a añadir un torrent que se abrió sin su disco: devuelve a su sitio lo que un corte
    /// dejó con otros nombres. Si no, el motor crearía los de antes vacíos y los buenos se quedarían al lado,
    /// sin que nadie supiera de ellos.
    ///
    /// # Errors
    /// Si sigue sin poderse.
    pub(super) async fn recolocar(&self, infohash: &str) -> Result<()> {
        let _cambio = self.inner.cambio.lock().await;
        let store = &self.inner.store;
        let Some(texto) = store.a_medias(infohash)? else {
            return Ok(());
        };
        let Ok(AMedias::Cambio(vuelta)) = serde_json::from_str(&texto) else {
            return Ok(());
        };
        if !vuelta.deshacer() {
            return Err("no está el disco donde se guarda. Conéctalo y prueba otra vez".into());
        }
        store.olvidar_cambio(infohash)
    }

    /// Da al motor los torrents que tienen su ficha y no le llegaron porque la app se cerró. Los que no
    /// admita siguen a la vista y se intenta al abrir otra vez.
    pub(super) async fn acabar_altas(&self, motor: &RqbitEngine) {
        let store = &self.inner.store;
        for (infohash, texto) in store.cambios_a_medias().unwrap_or_default() {
            let Ok(AMedias::Alta { por_dar }) = serde_json::from_str(&texto) else {
                continue;
            };
            let acabada = async {
                let ficha = store.obtener(&infohash)?.ok_or("ya no está su ficha")?;
                let carpeta = PathBuf::from(ficha.ruta.ok_or("no dice dónde está")?);
                if motor.progreso_bytes(&infohash).is_none() {
                    let ajustes = store.ajustes_torrent(&infohash)?;
                    let elegidos = store.seleccion(&infohash)?;
                    let bytes = STANDARD.decode(por_dar)?;
                    self.dar_al_motor(motor, &infohash, bytes, &carpeta, &ajustes, elegidos)
                        .await?;
                }
                self.anotar_dado(motor, &infohash);
                Ok(())
            };
            let fin: Result<()> = acabada.await;
            if let Err(e) = fin {
                undaload_sistema::diario::anotar("torrents", e);
            }
        }
    }

    /// Comprueba de nuevo, pieza a pieza, los datos del disco; dice si está todo lo elegido.
    pub async fn comprobar_datos(&self, infohash: &str) -> Result<bool> {
        let motor = self.propio(infohash).await?;
        {
            let _cambio = self.inner.cambio.lock().await;
            let apuntes = EnLaBase(&self.inner.store, infohash);
            self.sin_perder_turno(infohash, || motor.comprobar_datos(infohash, &apuntes))
                .await?;
        }
        // Lo que se vuelva a bajar saldrá otra vez marcado como de Internet.
        self.inner.cuarentenados.lock().await.remove(infohash);
        let entero = motor.esperar_comprobacion(infohash).await;
        // Lo que no se toca se queda parado si no es igual: no es un fallo.
        if entero.is_err() && motor.no_coincide(infohash) {
            return Ok(false);
        }
        entero
    }

    /// Añade los rastreadores de `texto` (uno por línea); devuelve cuántos eran nuevos.
    pub async fn anadir_rastreadores(&self, infohash: &str, texto: &str) -> Result<usize> {
        if self.interfaz_vpn().is_some() {
            return Err(
                "Con una VPN elegida, o con los torrents por un proxy, no se añaden rastreadores"
                    .into(),
            );
        }
        let nuevos = rastreadores::leer(texto);
        if nuevos.is_empty() {
            return Err("ahí no hay ninguna dirección de rastreador (udp, http o https)".into());
        }
        let motor = self.propio(infohash).await?;
        // Si vuelve a poner uno que quitó, es que lo quiere.
        let mut quitados = self.inner.store.ajustes_torrent(infohash)?.quitados;
        let antes = quitados.len();
        quitados.retain(|q| !nuevos.contains(q));
        if quitados.len() < antes {
            self.inner.store.guardar_quitados(infohash, &quitados)?;
        }
        motor.anadir_rastreadores(infohash, &nuevos).await
    }

    /// Lleva lo de una descarga a otra carpeta, y si es un torrent sigue desde allí; devuelve dónde queda.
    ///
    /// # Errors
    /// Si es algo que la persona comparte suyo, es de eD2k, aún baja y no es un torrent, o no se puede
    /// mover.
    pub async fn mover_datos(&self, infohash: &str, destino: &Path) -> Result<PathBuf> {
        self.mover_datos_con(infohash, destino, None).await
    }

    /// Como [`Self::mover_datos`], y mientras se copia a otro disco `marcha` dice cuánto va y deja parar.
    ///
    /// # Errors
    /// Lo mismo, y si se le pide que pare: todo sigue donde estaba.
    pub async fn mover_datos_con(
        &self,
        infohash: &str,
        destino: &Path,
        marcha: Option<Arc<Marcha>>,
    ) -> Result<PathBuf> {
        let _mudandose = self.empieza_una_mudanza();
        if let Some(d) = self.inner.store.obtener(infohash)?
            && matches!(d.motor, EngineKind::Directa | EngineKind::Video)
        {
            let ruta = PathBuf::from(d.ruta.as_deref().ok_or("no se sabe dónde está")?);
            let padre = ruta.parent().ok_or("no se sabe dónde está")?;
            if padre.canonicalize().ok() == destino.canonicalize().ok() {
                return Err("ya está en esa carpeta".into());
            }
            self.mudar_una(&d, padre, destino, marcha).await?;
            return Ok(destino.to_owned());
        }
        let motor = self.propio(infohash).await?;
        if self.inner.store.es_compartido_propio(infohash)? {
            return Err("es algo tuyo que compartes: se queda donde lo tienes".into());
        }
        let _cambio = self.inner.cambio.lock().await;
        let apuntes = EnLaBase(&self.inner.store, infohash);
        let antes = lo_suyo(&motor, infohash);
        let queda = self
            .sin_perder_turno(infohash, || {
                motor.mover(infohash, destino, &apuntes, marcha)
            })
            .await?;
        self.que_lo_sigan(antes, lo_suyo(&motor, infohash));
        Ok(queda)
    }

    /// Añade lo de `examen` apuntando a sus datos, sin tocar nada del otro programa. Todo entra en
    /// pausa y se comprueba; lo que allí estaba activo y aquí sale entero se retoma solo, salvo que
    /// el otro programa siga abierto.
    pub async fn importar(&self, examen: &Examen) -> Result<Importacion> {
        let motor = self.rqbit().await?;
        let mut hecho = Importacion::default();
        for candidato in &examen.candidatos {
            let infohash = &candidato.infohash;
            if self.ya_en_la_lista(infohash) || motor.progreso_bytes(infohash).is_some() {
                hecho.ya_estaban += 1;
                continue;
            }
            match self.importar_uno(&motor, candidato).await {
                Ok(()) => hecho.anadidos += 1,
                Err(error) => {
                    hecho.fallidos.push(Descartado {
                        nombre: candidato.nombre.clone(),
                        motivo: crate::fallos::frase(error.as_ref()),
                    });
                    continue;
                }
            }
            if candidato.completo && candidato.en_marcha && !examen.abierto {
                let (gestor, motor, infohash) = (self.clone(), motor.clone(), infohash.clone());
                tokio::spawn(async move {
                    if motor.esperar_comprobacion(&infohash).await.ok() == Some(true) {
                        // Nadie espera la respuesta: si no arranca, queda en pausa a la vista.
                        let _ = gestor.retomar(&infohash).await;
                    }
                });
            }
        }
        Ok(hecho)
    }

    async fn importar_uno(&self, motor: &RqbitEngine, candidato: &Candidato) -> Result<()> {
        let bytes = candidato.bytes()?;
        let infohash = &candidato.infohash;
        let ficha = Descarga {
            infohash: infohash.clone(),
            nombre: candidato.nombre.clone(),
            motor: EngineKind::Rqbit,
            estado: EstadoDescarga::Pausada,
            progreso: 0.0,
            tamano: Some(candidato.tamano),
            ruta: Some(candidato.carpeta.to_string_lossy().into_owned()),
        };
        let ajustes = AjustesTorrent {
            subido: candidato.subido,
            ..AjustesTorrent::default()
        };
        // Lo que ya hay en disco no es algo que se baje ahora.
        self.dar_de_alta_sobre_datos(
            motor,
            bytes,
            &candidato.carpeta,
            AltaEntera {
                ficha: &ficha,
                ajustes: &ajustes,
                elegidos: candidato.elegidos.as_deref(),
                en_disco: Some(candidato.en_disco),
            },
        )
        .await
    }

    /// Da de alta en pausa un torrent cuyos datos están en `carpeta`, con todo lo suyo. Primero la base,
    /// de una vez: si no se puede guardar, el motor ni se entera.
    ///
    /// # Errors
    /// Si no se puede guardar o el motor no lo admite. No queda nada; si tampoco se puede borrar lo
    /// guardado, sigue a la vista y se puede repetir.
    pub(super) async fn dar_de_alta_sobre_datos(
        &self,
        motor: &RqbitEngine,
        bytes: Vec<u8>,
        carpeta: &Path,
        alta: AltaEntera<'_>,
    ) -> Result<()> {
        let infohash = &alta.ficha.infohash;
        let store = &self.inner.store;
        // Una que el motor perdió conserva lo suyo si tampoco entra ahora.
        let previa = match store.obtener(infohash)? {
            Some(ficha) => Some((
                ficha,
                store.ajustes_torrent(infohash)?,
                store.seleccion(infohash)?,
            )),
            None => None,
        };
        // Con el `.torrent` al lado de la ficha, un cierre antes de llegar al motor se acaba al abrir.
        store.alta_por_acabar(&alta, &serde_json::to_string(&AMedias::alta(&bytes))?)?;
        let elegidos = alta.elegidos.map(<[usize]>::to_vec);
        let admitido = self.dar_al_motor(motor, infohash, bytes, carpeta, alta.ajustes, elegidos);
        if let Err(error) = admitido.await {
            let dentro = motor.progreso_bytes(infohash).is_some();
            if !dentro || motor.quitar(infohash).await.is_ok() {
                motor.olvidar_nombres(infohash);
                let _ = store.deshacer_alta(infohash).ha_fallado("motor");
                if let Some((ficha, ajustes, elegidos)) = &previa {
                    let _ = store
                        .alta_entera(&AltaEntera {
                            ficha,
                            ajustes,
                            elegidos: elegidos.as_deref(),
                            en_disco: None,
                        })
                        .ha_fallado("motor");
                }
            }
            return Err(error);
        }
        self.anotar_dado(motor, infohash);
        Ok(())
    }

    /// Da de alta en el motor, en pausa, un torrent que ya tiene su ficha y sus datos en `carpeta`.
    async fn dar_al_motor(
        &self,
        motor: &RqbitEngine,
        infohash: &str,
        bytes: Vec<u8>,
        carpeta: &Path,
        ajustes: &AjustesTorrent,
        elegidos: Option<Vec<usize>>,
    ) -> Result<()> {
        if let Some(nombre) = &ajustes.nombre {
            motor.recordar_nombre(infohash, nombre);
        }
        motor.recordar_renombres(infohash, ajustes.renombres.clone());
        motor.agregar_sobre_datos(bytes, carpeta, elegidos).await?;
        if ajustes.limites != LimitesTorrent::default() {
            motor.limitar(infohash, ajustes.limites)?;
        }
        Ok(())
    }

    /// Apunta que el motor ya lo tiene y dónde: de uno de un solo archivo es el archivo, no su carpeta. Si
    /// no se puede ahora, se repite al abrir.
    fn anotar_dado(&self, motor: &RqbitEngine, infohash: &str) {
        self.anotar_alta(motor, infohash);
        let _ = self
            .inner
            .store
            .terminar_cambio(
                infohash,
                &Quedan {
                    ruta: motor.ruta(infohash),
                    ..Quedan::default()
                },
            )
            .ha_fallado("motor");
    }
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;

    use librqbit::{
        ListenerMode, ListenerOptions, SessionOptions, SessionPersistenceConfig, TorrentFormat,
    };

    use super::*;
    use crate::importar::ejemplo::{datos, texto, torrent, torrent_de};
    use crate::importar::{self, Programa};
    use crate::rqbit::{OpcionesRed, SinApuntes};

    const PUBLICO: &str = "udp://publico.ejemplo.org:80/announce";

    fn carpeta(nombre: &str) -> PathBuf {
        let c = std::env::temp_dir().join(format!(
            "undaload-por-torrent-{nombre}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&c);
        std::fs::create_dir_all(&c).expect("carpeta");
        std::fs::canonicalize(c).expect("canon")
    }

    /// Sesión sin DHT ni rastreadores que escucha solo en este equipo.
    fn opciones(sesion: Option<&Path>) -> SessionOptions {
        SessionOptions {
            listen: Some(ListenerOptions {
                mode: ListenerMode::TcpOnly,
                listen_addr: SocketAddr::from(([127, 0, 0, 1], 0)),
                enable_upnp_port_forwarding: false,
                ipv4_only: true,
                ..ListenerOptions::default()
            }),
            dht: None,
            disable_trackers: true,
            disable_local_service_discovery: true,
            ipv4_only: true,
            fastresume: sesion.is_some(),
            persistence: sesion.map(|s| SessionPersistenceConfig::Json {
                folder: Some(s.to_path_buf()),
            }),
            ..SessionOptions::default()
        }
    }

    async fn motor(raiz: &Path, sesion: bool) -> RqbitEngine {
        let carpeta_sesion = raiz.join("sesion");
        RqbitEngine::nueva_con_opciones(
            raiz.join("bajadas"),
            opciones(sesion.then_some(carpeta_sesion.as_path())),
        )
        .await
        .expect("motor")
    }

    async fn gestor(raiz: &Path, motor: &RqbitEngine) -> EngineManager {
        let gestor = EngineManager::nueva(Store::abrir(&raiz.join("undaload.db")).expect("store"))
            .con_rqbit_persistente(&raiz.join("bajadas"), &raiz.join("sesion"));
        *gestor.inner.rqbit_cache.write().await = Some(motor.clone());
        gestor
    }

    fn escribir(ruta: &Path, datos: &[u8]) {
        std::fs::create_dir_all(ruta.parent().expect("padre")).expect("carpetas");
        std::fs::write(ruta, datos).expect("escribir");
    }

    async fn comprobado(motor: &RqbitEngine, infohash: &str) -> bool {
        tokio::time::timeout(
            Duration::from_secs(30),
            motor.esperar_comprobacion(infohash),
        )
        .await
        .expect("a tiempo")
        .expect("comprobación")
    }

    const FORMATOS: [TorrentFormat; 3] =
        [TorrentFormat::V1, TorrentFormat::V2, TorrentFormat::Hybrid];

    /// Un torrent de dos archivos ya entero en `raiz/bajadas/Obra`.
    async fn entero(raiz: &Path, motor: &RqbitEngine, formato: TorrentFormat) -> String {
        let obra = raiz.join("bajadas/Obra");
        escribir(&obra.join("uno.bin"), &datos(70_000, 1));
        escribir(&obra.join("sub/dos.bin"), &datos(30_000, 2));
        let bytes = torrent_de(&obra, formato).await;
        let infohash = motor
            .agregar_bytes_en(bytes, Some(&obra), true, None)
            .await
            .expect("alta");
        assert!(comprobado(motor, &infohash).await);
        infohash
    }

    fn limites_de(motor: &RqbitEngine, infohash: &str) -> LimitesTorrent {
        let id = crate::rqbit::hash_o_id(infohash).expect("id");
        let puestos = motor.session().get(id).expect("torrent").ratelimits();
        LimitesTorrent {
            bajada: puestos.download_bps,
            subida: puestos.upload_bps,
        }
    }

    /// Las direcciones completas, que de `detalle` no salen.
    fn direcciones(motor: &RqbitEngine, infohash: &str) -> Vec<String> {
        let id = crate::rqbit::hash_o_id(infohash).expect("id");
        let mut todas: Vec<String> = motor
            .session()
            .get(id)
            .expect("sigue")
            .trackers()
            .iter()
            .map(ToString::to_string)
            .collect();
        todas.sort();
        todas
    }

    #[test]
    fn un_rastreador_publico_que_no_se_puede_apuntar_no_se_queda_puesto() {
        let raiz = carpeta("sin-apuntar");
        let sesion = raiz.join("sesion");
        let ruta = sesion.join(format!("{}.torrent", "ab".repeat(20)));
        let antes = torrent("libre", &[("libre", datos(10, 1))], true);
        escribir(&ruta, &antes);
        escribir(&sesion.join("rastreadores.txt"), PUBLICO.as_bytes());
        let gestor = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_rqbit_persistente(&raiz.join("descargas"), &sesion)
            .con_rastreadores_publicos(true);
        gestor.inner.store.sin_dejar("INSERT ON ajustes_torrent");
        gestor.preparar_publicos(&sesion);
        assert_eq!(std::fs::read(&ruta).expect("torrent"), antes);
        std::fs::remove_dir_all(raiz).expect("borrar");
    }

    #[tokio::test]
    async fn lo_privado_nunca_recibe_rastreadores_publicos() {
        let raiz = carpeta("privado");
        let motor = motor(&raiz, false).await;
        motor.fijar_publicos(vec![PUBLICO.into()]);

        let libre = torrent("libre", &[("libre", datos(10, 1))], true);
        let mut privado = torrent("privado", &[("privado", datos(10, 2))], true);
        // «private» dentro de info, con su único rastreador fuera.
        privado.truncate(privado.len() - 2);
        privado.extend(b"7:privatei1eee");
        let suyo = "http://privado.ejemplo.org/announce".to_string();
        let privado = bencode::con_rastreadores(&privado, std::slice::from_ref(&suyo))
            .expect("con rastreador");

        let libre = motor
            .agregar_bytes_en(libre, None, false, None)
            .await
            .expect("libre");
        let privado = motor
            .agregar_bytes_en(privado, None, false, None)
            .await
            .expect("privado");

        let detalle = motor.detalle(&libre).expect("detalle");
        assert_eq!(direcciones(&motor, &libre), [PUBLICO]);
        assert!(!detalle.privado);
        assert_eq!(motor.publicos_anadidos(&libre), [PUBLICO]);
        let detalle = motor.detalle(&privado).expect("detalle");
        assert_eq!(direcciones(&motor, &privado), [suyo]);
        assert!(detalle.privado);
        assert!(motor.publicos_anadidos(&privado).is_empty());
        let error = motor
            .anadir_rastreadores(&privado, &[PUBLICO.into()])
            .await
            .expect_err("privado");
        assert!(error.to_string().contains("privado"), "{error}");
        std::fs::remove_dir_all(raiz).expect("borrar");
    }

    /// Con uno de fuera, la sesión lo trata como a los demás y se anuncia con la dirección de verdad.
    #[tokio::test]
    async fn lo_que_va_solo_por_i2p_nunca_recibe_rastreadores_de_fuera() {
        let raiz = carpeta("solo-i2p");
        // Aquí no hay ningún router que conteste: da igual, se mira por dónde iría.
        let con_i2p = SessionOptions {
            i2p: Some(librqbit::i2p::I2pOptions::default()),
            ..opciones(None)
        };
        let motor = RqbitEngine::nueva_con_opciones(raiz.join("bajadas"), con_i2p)
            .await
            .expect("motor");
        motor.fijar_publicos(vec![PUBLICO.into()]);
        let suyo = "http://rastreador.i2p/announce".to_string();
        let bytes = bencode::con_rastreadores(
            &torrent("oculto", &[("oculto", datos(10, 3))], true),
            std::slice::from_ref(&suyo),
        )
        .expect("con rastreador");
        let id = motor
            .agregar_bytes_en(bytes.clone(), None, false, None)
            .await
            .expect("alta");
        assert_eq!(direcciones(&motor, &id), std::slice::from_ref(&suyo));
        assert!(
            motor
                .anadir_rastreadores(&id, &[PUBLICO.into()])
                .await
                .is_err()
        );
        assert_eq!(direcciones(&motor, &id), std::slice::from_ref(&suyo));
        let otro = "http://otro.i2p/announce".to_string();
        assert_eq!(
            motor
                .anadir_rastreadores(&id, std::slice::from_ref(&otro))
                .await
                .expect("otro de I2P"),
            1
        );

        // Y si se los puso una versión anterior, se le quitan al abrir.
        let sesion = raiz.join("sesion");
        let ruta = sesion.join(format!("{id}.torrent"));
        let manchado = bencode::con_rastreadores(&bytes, &[suyo.clone(), PUBLICO.into()])
            .expect("con los dos");
        escribir(&ruta, &manchado);
        escribir(&sesion.join("rastreadores.txt"), PUBLICO.as_bytes());
        let gestor = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_rqbit_persistente(&raiz.join("descargas"), &sesion)
            .con_rastreadores_publicos(true)
            .con_opciones_red(OpcionesRed {
                i2p: true,
                ..OpcionesRed::default()
            });
        gestor
            .inner
            .store
            .guardar_publicos(&id, &[PUBLICO.into()])
            .expect("apuntar");
        for _ in 0..2 {
            gestor.preparar_publicos(&sesion);
            let queda = std::fs::read(&ruta).expect("torrent");
            assert_eq!(
                bencode::rastreadores(&queda).expect("leer"),
                std::slice::from_ref(&suyo)
            );
        }
        motor.session().stop().await;

        // Con I2P apagado tampoco sale por la red normal: espera.
        let sin_i2p = RqbitEngine::nueva_con_opciones(raiz.join("otras"), opciones(None))
            .await
            .expect("motor");
        let id = sin_i2p
            .agregar_bytes_en(bytes, None, false, None)
            .await
            .expect("alta");
        let suya = sin_i2p
            .session()
            .get(crate::rqbit::hash_o_id(&id).expect("id"))
            .expect("está");
        assert_eq!(
            sin_i2p.session().peer_net_of(&suya),
            librqbit::i2p::PeerNet::I2pOnly
        );
        sin_i2p.session().stop().await;
        std::fs::remove_dir_all(raiz).expect("borrar");
    }

    #[tokio::test]
    async fn un_rastreador_anadido_sigue_tras_reiniciar_y_se_retira_al_apagar() {
        for formato in FORMATOS {
            let raiz = carpeta(&format!("rastreadores-{formato:?}"));
            let primero = motor(&raiz, true).await;
            let infohash = entero(&raiz, &primero, formato).await;
            let gestor_uno = gestor(&raiz, &primero).await;
            gestor_uno
                .inner
                .store
                .alta(&Descarga {
                    infohash: infohash.clone(),
                    nombre: "Obra".into(),
                    motor: EngineKind::Rqbit,
                    estado: EstadoDescarga::Completada,
                    progreso: 100.0,
                    tamano: Some(100_000),
                    ruta: None,
                })
                .expect("alta");
            primero.pausar(&infohash).await.expect("pausar");
            assert_eq!(
                gestor_uno
                    .anadir_rastreadores(&infohash, "udp://mio.ejemplo.org:80\nbasura")
                    .await
                    .expect("añadir"),
                1
            );
            assert!(
                primero
                    .session()
                    .get(crate::rqbit::hash_o_id(&infohash).expect("id"))
                    .expect("sigue")
                    .is_paused()
            );
            primero.session().stop().await;
            drop((gestor_uno, primero));

            // Con la lista pública encendida, se añade al abrir sin volver a dar de alta.
            escribir(&raiz.join("sesion/rastreadores.txt"), PUBLICO.as_bytes());
            let gestor_dos = gestor(&raiz, &motor(&raiz, false).await)
                .await
                .con_rastreadores_publicos(true);
            gestor_dos.preparar_publicos(&raiz.join("sesion"));
            let segundo = motor(&raiz, true).await;
            assert!(comprobado(&segundo, &infohash).await);
            assert_eq!(
                direcciones(&segundo, &infohash),
                ["udp://mio.ejemplo.org:80", PUBLICO]
            );
            *gestor_dos.inner.rqbit_cache.write().await = Some(segundo.clone());

            gestor_dos
                .fijar_rastreadores_publicos(false)
                .await
                .expect("apagar");
            assert!(comprobado(&segundo, &infohash).await);
            assert_eq!(
                direcciones(&segundo, &infohash),
                ["udp://mio.ejemplo.org:80"]
            );
            assert!(
                gestor_dos
                    .ajustes_torrent(&infohash)
                    .expect("ajustes")
                    .publicos
                    .is_empty()
            );
            segundo.session().stop().await;
            std::fs::remove_dir_all(raiz).expect("borrar");
        }
    }

    #[tokio::test]
    async fn comprobar_de_nuevo_detecta_un_byte_cambiado_y_conserva_la_pausa() {
        for formato in FORMATOS {
            let raiz = carpeta(&format!("comprobar-{formato:?}"));
            let motor = motor(&raiz, true).await;
            let infohash = entero(&raiz, &motor, formato).await;
            let uno = raiz.join("bajadas/Obra/uno.bin");
            for pausado in [false, true] {
                if pausado {
                    motor.pausar(&infohash).await.expect("pausar");
                }
                let mut roto = datos(70_000, 1);
                roto[100] ^= 1;
                std::fs::write(&uno, &roto).expect("romper");
                motor
                    .comprobar_datos(&infohash, &SinApuntes)
                    .await
                    .expect("comprobar");
                assert!(!comprobado(&motor, &infohash).await, "pausado: {pausado}");
                std::fs::write(&uno, datos(70_000, 1)).expect("arreglar");
                motor
                    .comprobar_datos(&infohash, &SinApuntes)
                    .await
                    .expect("comprobar");
                assert!(comprobado(&motor, &infohash).await);
                let handle = motor
                    .session()
                    .get(crate::rqbit::hash_o_id(&infohash).expect("id"))
                    .expect("sigue");
                assert_eq!(handle.is_paused(), pausado);
            }
            motor.session().stop().await;
            std::fs::remove_dir_all(raiz).expect("borrar");
        }
    }

    fn nombres(motor: &RqbitEngine, infohash: &str) -> Vec<String> {
        let mut todos: Vec<String> = motor
            .archivos_de(infohash)
            .expect("archivos")
            .into_iter()
            .map(|(_, r)| r.display().to_string())
            .collect();
        todos.sort();
        todos
    }

    /// Huella y diccionario `info`, que es lo que ven los demás.
    fn identidad(motor: &RqbitEngine, infohash: &str) -> (String, Vec<u8>) {
        let id = crate::rqbit::hash_o_id(infohash).expect("id");
        let handle = motor.session().get(id).expect("torrent");
        let info = handle
            .with_metadata(|m| m.info_bytes.to_vec())
            .expect("metadatos");
        (handle.info_hash().as_string(), info)
    }

    /// Un torrent entero de tres archivos en `bajadas/Obra`, con su ficha.
    async fn obra_entera(que: &str) -> (PathBuf, EngineManager, RqbitEngine, String) {
        let raiz = carpeta(que);
        let obra = raiz.join("bajadas/Obra");
        escribir(&obra.join("Temporada 1/e01.bin"), &datos(70_000, 1));
        escribir(&obra.join("Temporada 1/e02.bin"), &datos(30_000, 2));
        escribir(&obra.join("leeme.txt"), &datos(5_000, 3));
        let bytes = torrent_de(&obra, TorrentFormat::V1).await;
        let motor = motor(&raiz, true).await;
        let id = motor
            .agregar_bytes_en(bytes, Some(&obra), true, None)
            .await
            .expect("alta");
        assert!(comprobado(&motor, &id).await);
        let gestor = gestor(&raiz, &motor).await;
        gestor
            .store()
            .alta(&Descarga {
                infohash: id.clone(),
                nombre: "Obra".into(),
                motor: EngineKind::Rqbit,
                estado: EstadoDescarga::Completada,
                progreso: 100.0,
                tamano: Some(105_000),
                ruta: Some(obra.display().to_string()),
            })
            .expect("alta");
        (raiz, gestor, motor, id)
    }

    fn de_una_vez() -> [(PathBuf, String); 2] {
        [
            ("Temporada 1/e01.bin".into(), "Piloto".to_owned()),
            ("Temporada 1".into(), "T1".to_owned()),
        ]
    }

    async fn todo_como_estaba(raiz: &Path, m: &EngineManager, motor: &RqbitEngine, id: &str) {
        let obra = raiz.join("bajadas/Obra");
        assert_eq!(
            nombres(motor, id),
            ["Temporada 1/e01.bin", "Temporada 1/e02.bin", "leeme.txt"]
        );
        assert_eq!(
            std::fs::read(obra.join("Temporada 1/e01.bin")).expect("en su sitio"),
            datos(70_000, 1)
        );
        assert!(!obra.join("T1").exists() && !raiz.join("bajadas/Mi obra").exists());
        assert_eq!(motor.ruta(id).as_deref(), Some(obra.as_path()));
        assert!(comprobado(motor, id).await, "nada que bajar");
        let ficha = m.store().obtener(id).expect("leer").expect("ficha");
        assert_eq!(ficha.nombre, "Obra");
        assert_eq!(ficha.ruta.as_deref(), obra.to_str());
        assert!(
            m.store()
                .ajustes_torrent(id)
                .expect("ajustes")
                .renombres
                .is_empty()
        );
    }

    #[tokio::test]
    async fn si_la_carpeta_ya_existe_tampoco_cambia_lo_de_dentro() {
        let (raiz, m, motor, id) = obra_entera("raiz-ocupada").await;
        let ajena = raiz.join("bajadas/Ocupada");
        escribir(&ajena.join("mía.txt"), b"de la persona");
        m.renombrar_en_torrent(&id, &de_una_vez(), Some("Ocupada"))
            .await
            .expect_err("ocupada");
        todo_como_estaba(&raiz, &m, &motor, &id).await;
        assert_eq!(std::fs::read_dir(&ajena).expect("leer").count(), 1);
        motor.session().stop().await;
        std::fs::remove_dir_all(raiz).expect("borrar");
    }

    #[tokio::test]
    async fn si_no_se_pueden_guardar_los_nombres_vuelven_los_de_antes() {
        for que in ["INSERT ON ajustes_torrent", "UPDATE ON downloads"] {
            let (raiz, m, motor, id) = obra_entera(&format!("sin-base-{}", que.len())).await;
            m.store().sin_dejar(que);
            m.renombrar_en_torrent(&id, &de_una_vez(), Some("Mi obra"))
                .await
                .expect_err(que);
            todo_como_estaba(&raiz, &m, &motor, &id).await;
            m.store().dejar();
            m.renombrar_en_torrent(&id, &de_una_vez(), Some("Mi obra"))
                .await
                .expect("a la segunda");
            assert!(raiz.join("bajadas/Mi obra/T1/Piloto.bin").is_file());
            motor.session().stop().await;
            std::fs::remove_dir_all(raiz).expect("borrar");
        }
    }

    /// Apunta en la base como la app y se corta en el peor momento: todo movido y nada guardado.
    struct SeCorta<'a>(EnLaBase<'a>);

    impl Apuntes for SeCorta<'_> {
        fn empezar(&self, vuelta: &Vuelta) -> Result<()> {
            self.0.empezar(vuelta)
        }
        fn terminar(&self, _: &Quedan) -> Result<()> {
            panic!("se ha cerrado la app");
        }
        fn olvidar(&self) -> Result<()> {
            panic!("se ha cerrado la app");
        }
    }

    #[tokio::test]
    async fn si_la_app_se_cierra_a_mitad_al_abrirla_todo_esta_como_antes() {
        #[derive(Clone, Copy, Debug, PartialEq)]
        enum Corte {
            TrasMover,
            TrasElMotor,
            EntreQuitarYPoner,
            AlMoverDeCarpeta,
            AlComprobar,
        }
        for corte in [
            Corte::TrasMover,
            Corte::TrasElMotor,
            Corte::EntreQuitarYPoner,
            Corte::AlMoverDeCarpeta,
            Corte::AlComprobar,
        ] {
            let (raiz, m, motor, id) = obra_entera(&format!("corte-{corte:?}")).await;
            let (otro_motor, otro_id, store) = (motor.clone(), id.clone(), m.store().clone());
            let destino = raiz.join("otra carpeta");
            std::fs::create_dir_all(&destino).expect("destino");
            let sesion = raiz.join("sesion");
            let antes = std::fs::read(sesion.join("session.json")).expect("sesión");
            let cortado = tokio::spawn(async move {
                let apuntes = SeCorta(EnLaBase(&store, &otro_id));
                if corte == Corte::AlComprobar {
                    otro_motor.comprobar_datos(&otro_id, &apuntes).await
                } else if corte == Corte::AlMoverDeCarpeta {
                    otro_motor
                        .mover(&otro_id, &destino, &apuntes, None)
                        .await
                        .map(drop)
                } else {
                    otro_motor
                        .renombrar(&otro_id, &de_una_vez(), Some("Mi obra"), &apuntes)
                        .await
                }
            });
            assert!(cortado.await.is_err_and(|e| e.is_panic()));
            let movido = !raiz.join("bajadas/Obra/leeme.txt").exists();
            assert_eq!(movido, corte != Corte::AlComprobar);
            motor.session().stop().await;
            drop((m, motor));
            match corte {
                Corte::TrasMover => {
                    std::fs::write(sesion.join("session.json"), antes).expect("sesión");
                }
                Corte::EntreQuitarYPoner | Corte::AlComprobar => {
                    std::fs::write(sesion.join("session.json"), r#"{"torrents":{}}"#)
                        .expect("sesión");
                    std::fs::remove_file(sesion.join(format!("{id}.torrent"))).expect("quitar");
                }
                Corte::TrasElMotor | Corte::AlMoverDeCarpeta => {}
            }

            let m = EngineManager::nueva(Store::abrir(&raiz.join("undaload.db")).expect("store"))
                .con_rqbit_persistente(&raiz.join("bajadas"), &sesion)
                .con_opciones_red(OpcionesRed {
                    puerto: 0,
                    upnp: false,
                    interfaz: None,
                    ..OpcionesRed::default()
                });
            let motor = m.rqbit().await.expect("abre");
            todo_como_estaba(&raiz, &m, &motor, &id).await;
            assert!(m.store().cambios_a_medias().expect("leer").is_empty());
            // Y se puede cambiar después.
            m.renombrar_en_torrent(&id, &de_una_vez(), Some("Mi obra"))
                .await
                .expect("ahora sí");
            assert!(raiz.join("bajadas/Mi obra/T1/Piloto.bin").is_file());
            motor.session().stop().await;
            std::fs::remove_dir_all(raiz).expect("borrar");
        }
    }

    #[tokio::test]
    async fn elegir_y_limitar_sin_poder_guardarlo_no_cambia_nada() {
        let (raiz, m, motor, id) = obra_entera("elegir-sin-base").await;
        m.store().sin_dejar("INSERT ON selecciones");
        m.elegir_archivos(&id, &[0]).await.expect_err("sin base");
        m.store().dejar();
        assert_eq!(
            motor
                .seleccion_actual(&id)
                .expect("selección")
                .map(|s| s.len()),
            Some(3)
        );
        m.store().sin_dejar("INSERT ON prioridad_archivo");
        m.priorizar_archivos(&id, &[0]).await.expect_err("sin base");
        m.store().dejar();
        assert_eq!(
            motor
                .seleccion_actual(&id)
                .expect("selección")
                .map(|s| s.len()),
            Some(3)
        );
        // Con una ya puesta, otra que el motor no admite no la pierde ni la selección de antes.
        m.store()
            .guardar_prioridad_archivo(&id, &[1], Some(&[0, 1]))
            .expect("una");
        m.priorizar_archivos(&id, &[99])
            .await
            .expect_err("no existe");
        assert_eq!(
            m.store().prioridad_archivo(&id).expect("leer"),
            Some((vec![1], Some(vec![0, 1])))
        );
        m.elegir_archivos(&id, &[0, 2]).await.expect("ahora sí");
        assert_eq!(m.store().seleccion(&id).expect("leer"), Some(vec![0, 2]));
        motor.session().stop().await;
        std::fs::remove_dir_all(raiz).expect("borrar");
    }

    #[tokio::test]
    async fn si_el_disco_no_deja_a_mitad_vuelve_lo_ya_movido() {
        use std::os::unix::fs::PermissionsExt as _;
        let (raiz, m, motor, id) = obra_entera("sin-permiso").await;
        // Lo de dentro se puede mover; la carpeta de la descarga, no.
        let bajadas = raiz.join("bajadas");
        let permiso = |modo| {
            std::fs::set_permissions(&bajadas, std::fs::Permissions::from_mode(modo))
                .expect("chmod");
        };
        permiso(0o555);
        let fallo = m
            .renombrar_en_torrent(&id, &de_una_vez(), Some("Mi obra"))
            .await;
        permiso(0o755);
        fallo.expect_err("sin permiso");
        todo_como_estaba(&raiz, &m, &motor, &id).await;
        assert!(m.store().cambios_a_medias().expect("leer").is_empty());
        motor.session().stop().await;
        std::fs::remove_dir_all(raiz).expect("borrar");
    }

    #[tokio::test]
    async fn si_no_se_puede_guardar_donde_queda_no_se_mueve() {
        let (raiz, m, motor, id) = obra_entera("mover-sin-base").await;
        let destino = raiz.join("otra carpeta");
        std::fs::create_dir_all(&destino).expect("destino");
        m.store().sin_dejar("UPDATE ON downloads");
        m.mover_datos(&id, &destino).await.expect_err("sin guardar");
        todo_como_estaba(&raiz, &m, &motor, &id).await;
        m.store().dejar();
        let nueva = m.mover_datos(&id, &destino).await.expect("a la segunda");
        assert_eq!(nueva, destino.join("Obra"));
        let ficha = m.store().obtener(&id).expect("leer").expect("ficha");
        assert_eq!(ficha.ruta.as_deref(), nueva.to_str());
        motor.session().stop().await;
        std::fs::remove_dir_all(raiz).expect("borrar");
    }

    #[tokio::test]
    async fn renombrar_un_torrent_lo_cambia_de_verdad_y_no_deja_dos() {
        let (raiz, m, motor, id) = obra_entera("de-verdad").await;
        m.renombrar(&id, "Mi obra").await.expect("renombrar");
        assert!(raiz.join("bajadas/Mi obra/leeme.txt").is_file());
        assert!(!raiz.join("bajadas/Obra").exists(), "la de antes sigue");
        assert!(comprobado(&motor, &id).await, "se sigue compartiendo");
        motor.session().stop().await;
        std::fs::remove_dir_all(raiz).expect("borrar");
    }

    #[tokio::test]
    async fn renombrar_por_dentro_no_baja_nada_ni_cambia_lo_que_se_comparte() {
        const DENTRO: [&str; 3] = ["T1/Piloto.bin", "T1/e02.bin", "leeme.txt"];
        for formato in FORMATOS {
            let raiz = carpeta(&format!("renombrar-{formato:?}"));
            let obra = raiz.join("bajadas/Obra");
            escribir(&obra.join("Temporada 1/e01.bin"), &datos(70_000, 1));
            escribir(&obra.join("Temporada 1/e02.bin"), &datos(30_000, 2));
            escribir(&obra.join("leeme.txt"), &datos(5_000, 3));
            let bytes = torrent_de(&obra, formato).await;
            let primero = motor(&raiz, true).await;
            let id = primero
                .agregar_bytes_en(bytes.clone(), Some(&obra), true, None)
                .await
                .expect("alta");
            assert!(comprobado(&primero, &id).await);
            let antes = identidad(&primero, &id);
            let uno = gestor(&raiz, &primero).await;
            uno.inner
                .store
                .alta(&Descarga {
                    infohash: id.clone(),
                    nombre: "Obra".into(),
                    motor: EngineKind::Rqbit,
                    estado: EstadoDescarga::Completada,
                    progreso: 100.0,
                    tamano: Some(105_000),
                    ruta: Some(obra.display().to_string()),
                })
                .expect("alta");

            let de_una_vez = [
                ("Temporada 1/e01.bin".into(), "Piloto".to_owned()),
                ("Temporada 1".into(), "T1".to_owned()),
            ];
            uno.renombrar_en_torrent(&id, &de_una_vez, None)
                .await
                .expect("archivo y carpeta");
            uno.renombrar_en_torrent(&id, &[], Some("Mi obra"))
                .await
                .expect("su carpeta");
            let mia = raiz.join("bajadas/Mi obra");
            assert!(comprobado(&primero, &id).await, "nada que bajar");
            assert_eq!(nombres(&primero, &id), DENTRO);
            assert_eq!(
                std::fs::read(mia.join("T1/Piloto.bin")).expect("leer"),
                datos(70_000, 1)
            );
            assert!(!obra.exists());
            assert_eq!(identidad(&primero, &id), antes);
            let ficha = uno.inner.store.obtener(&id).expect("leer").expect("ficha");
            assert_eq!(ficha.ruta.as_deref(), Some(mia.to_str().expect("utf8")));
            assert_eq!(ficha.nombre, "Mi obra");

            // Otro lo baja de aquí y recibe los nombres de siempre.
            primero.retomar(&id).await.expect("compartir");
            let puerto = primero.session().listen_addr().expect("puerto").port();
            let ajeno = carpeta(&format!("renombrar-ajeno-{formato:?}"));
            let segundo = motor(&ajeno, false).await;
            let pares = Some(vec![SocketAddr::from(([127, 0, 0, 1], puerto))]);
            let suyo = segundo
                .agregar_bytes_en(bytes.clone(), Some(&ajeno.join("bajadas")), false, pares)
                .await
                .expect("alta del otro");
            let limite = Instant::now() + Duration::from_secs(30);
            while segundo
                .progreso_bytes(&suyo)
                .is_none_or(|(h, t)| h < t || t == 0)
            {
                assert!(Instant::now() < limite, "no le llega");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            assert_eq!(
                std::fs::read(ajeno.join("bajadas/Obra/Temporada 1/e01.bin")).expect("original"),
                datos(70_000, 1)
            );
            segundo.session().stop().await;

            // Reabrir en pausa.
            primero.pausar(&id).await.expect("pausar");
            primero.session().stop().await;
            drop((uno, primero));
            let despues = motor(&raiz, true).await;
            assert!(comprobado(&despues, &id).await, "tras reabrir");
            assert_eq!(nombres(&despues, &id), DENTRO);
            let dos = gestor(&raiz, &despues).await;

            assert!(dos.comprobar_datos(&id).await.expect("comprobar"));
            let destino = raiz.join("otro");
            std::fs::create_dir_all(&destino).expect("destino");
            let movida = dos.mover_datos(&id, &destino).await.expect("mover");
            assert!(comprobado(&despues, &id).await, "tras mover");
            assert!(movida.join("T1/Piloto.bin").is_file());

            // Quitar uno solo: los demás siguen con su nombre.
            let todos = despues.archivos_de(&id).expect("archivos");
            let sobra = todos
                .iter()
                .find(|(_, r)| r == Path::new("T1/e02.bin"))
                .expect("segundo episodio")
                .0;
            let quedan: Vec<usize> = todos
                .iter()
                .map(|(i, _)| *i)
                .filter(|i| *i != sobra)
                .collect();
            dos.elegir_archivos(&id, &quedan).await.expect("elegir");
            let _basura = crate::salud::basura::Basura::de(&movida.join("T1/e02.bin"));
            dos.quitar_archivo(&id, sobra).await.expect("quitar uno");
            assert!(comprobado(&despues, &id).await, "lo elegido sigue entero");
            assert_eq!(nombres(&despues, &id), DENTRO);
            assert_eq!(identidad(&despues, &id), antes);

            // Sin la sesión, con lo que la base recuerda se encuentra lo que hay.
            despues.session().stop().await;
            drop((dos, despues));
            std::fs::remove_dir_all(raiz.join("sesion")).expect("sin sesión");
            let limpio = motor(&raiz, true).await;
            let tres = gestor(&raiz, &limpio).await;
            tres.aplicar_ajustes(&limpio).await;
            limpio
                .agregar_bytes_en(bytes, Some(&movida), true, None)
                .await
                .expect("otra vez");
            limpio.esperar_comprobacion(&id).await.expect("comprobado");
            assert_eq!(nombres(&limpio, &id), DENTRO);
            limpio.session().stop().await;
            std::fs::remove_dir_all(raiz).expect("borrar");
            std::fs::remove_dir_all(ajeno).expect("borrar");
        }
    }

    #[tokio::test]
    async fn mover_lleva_solo_sus_archivos_y_no_pisa_nada() {
        for formato in FORMATOS {
            let raiz = carpeta(&format!("mover-{formato:?}"));
            let motor = motor(&raiz, true).await;
            let infohash = entero(&raiz, &motor, formato).await;
            let obra = raiz.join("bajadas/Obra");
            escribir(&obra.join("notas.txt"), b"mias");
            let destino = raiz.join("otro sitio");
            escribir(&destino.join("Obra/sub/dos.bin"), b"ocupado");

            let error = motor
                .mover(&infohash, &destino, &SinApuntes, None)
                .await
                .expect_err("ocupado");
            assert!(error.to_string().contains("ya hay un archivo"), "{error}");
            assert!(obra.join("uno.bin").is_file());

            std::fs::remove_file(destino.join("Obra/sub/dos.bin")).expect("liberar");
            // Una lista de piezas a la que le faltan: en el mismo disco se le cree, sin recalcular nada.
            let bitv = raiz.join(format!("sesion/{infohash}.bitv"));
            let piezas = std::fs::read(&bitv).expect("lista de piezas");
            std::fs::write(&bitv, vec![0; piezas.len()]).expect("vaciar");
            let nueva = motor
                .mover(&infohash, &destino, &SinApuntes, None)
                .await
                .expect("mover");
            assert_eq!(nueva, destino.join("Obra"));
            assert!(!comprobado(&motor, &infohash).await);
            motor
                .comprobar_datos(&infohash, &SinApuntes)
                .await
                .expect("comprobar");
            assert!(comprobado(&motor, &infohash).await);
            assert_eq!(
                std::fs::read(nueva.join("sub/dos.bin")).expect("leer"),
                datos(30_000, 2)
            );
            assert!(!obra.join("uno.bin").exists() && !obra.join("sub").exists());
            // Lo que no es del torrent se queda, y con ello su carpeta.
            assert_eq!(
                std::fs::read(obra.join("notas.txt")).expect("leer"),
                b"mias"
            );
            assert!(
                motor
                    .mover(&infohash, &destino, &SinApuntes, None)
                    .await
                    .is_err()
            );
            motor.session().stop().await;
            std::fs::remove_dir_all(raiz).expect("borrar");
        }
    }

    #[tokio::test]
    async fn el_limite_de_un_torrent_frena_y_se_quita_en_marcha() {
        for formato in FORMATOS {
            let raiz = carpeta(&format!("limite-{formato:?}"));
            let grande = raiz.join("emisor/bajadas/grande.bin");
            escribir(&grande, &datos(3_000_000, 7));
            let bytes = torrent_de(&grande, formato).await;
            let emisor = motor(&raiz.join("emisor"), true).await;
            let infohash = emisor
                .agregar_bytes_en(bytes.clone(), None, true, None)
                .await
                .expect("alta");
            assert!(comprobado(&emisor, &infohash).await);
            let subida = |bps| LimitesTorrent {
                bajada: None,
                subida: std::num::NonZeroU32::new(bps),
            };
            // Menos de un bloque del protocolo por segundo también vale.
            emisor.limitar(&infohash, subida(8_000)).expect("limitar");
            let puerto = emisor.session().listen_addr().expect("puerto").port();

            let receptor = motor(&raiz.join("receptor"), false).await;
            receptor
                .agregar_bytes_en(
                    bytes,
                    None,
                    false,
                    Some(vec![SocketAddr::from(([127, 0, 0, 1], puerto))]),
                )
                .await
                .expect("receptor");
            tokio::time::sleep(Duration::from_secs(3)).await;
            let (hecho, total) = receptor.progreso_bytes(&infohash).expect("progreso");
            assert!(hecho < total / 10, "{formato:?}: {hecho} de {total}");

            emisor.limitar(&infohash, subida(0)).expect("quitar");
            let id = crate::rqbit::hash_o_id(&infohash).expect("id");
            let handle = receptor.session().get(id).expect("handle");
            tokio::time::timeout(Duration::from_secs(30), handle.wait_until_completed())
                .await
                .expect("a tiempo")
                .expect("completo");
            receptor.session().stop().await;
            emisor.session().stop().await;
            std::fs::remove_dir_all(raiz).expect("borrar");
        }
    }

    #[tokio::test]
    async fn un_magnet_v2_se_guarda_con_su_identidad_y_se_reconoce() {
        for formato in [TorrentFormat::V2, TorrentFormat::Hybrid] {
            let raiz = carpeta(&format!("identidad-{formato:?}"));
            let emisor = motor(&raiz.join("emisor"), true).await;
            let suyo = entero(&raiz.join("emisor"), &emisor, formato).await;
            let v2 = emisor.v2_de(&suyo).expect("v2");
            let puerto = emisor.session().listen_addr().expect("puerto").port();
            let magnet = format!("magnet:?xt=urn:btmh:1220{v2}&dn=Obra&x.pe=127.0.0.1:{puerto}");

            let receptor = motor(&raiz, true).await;
            let gestor = gestor(&raiz, &receptor).await;
            let infohash = gestor.agregar(&magnet, None).await.expect("alta");
            assert_eq!(infohash, suyo);
            let store = &gestor.inner.store;
            assert_eq!(store.con_v2(&v2).expect("leer"), Some(suyo.clone()));
            assert_eq!(gestor.agregar(&magnet, None).await.expect("otra vez"), suyo);
            assert_eq!(store.listar().expect("lista").len(), 1);

            // Perdido su `.torrent`, se vuelve a pedir por lo que es, no por un v1 que no existe.
            let de_nuevo = gestor.magnet_de(&suyo);
            assert!(de_nuevo.contains(&format!("xt=urn:btmh:1220{v2}")));
            assert_eq!(
                de_nuevo.contains(&format!("xt=urn:btih:{suyo}")),
                formato == TorrentFormat::Hybrid
            );
            gestor.quitar(&suyo).await.expect("quitar");
            assert_eq!(gestor.inner.store.con_v2(&v2).expect("leer"), None);
            assert_eq!(
                gestor.magnet_de(&suyo),
                format!("magnet:?xt=urn:btih:{suyo}")
            );
            receptor.session().stop().await;
            emisor.session().stop().await;
            std::fs::remove_dir_all(raiz).expect("borrar");
        }
    }

    /// De un magnet v2 a su carpeta con otro nombre, y otra vez a ella cuando solo queda el magnet.
    #[tokio::test]
    async fn un_magnet_v2_se_mira_y_se_guarda_con_otro_nombre() {
        for formato in [TorrentFormat::V2, TorrentFormat::Hybrid] {
            let raiz = carpeta(&format!("mirado-{formato:?}"));
            let emisor = motor(&raiz.join("emisor"), true).await;
            let suyo = entero(&raiz.join("emisor"), &emisor, formato).await;
            let v2 = emisor.v2_de(&suyo).expect("v2");
            let puerto = emisor.session().listen_addr().expect("puerto").port();
            let magnet = format!("magnet:?xt=urn:btmh:1220{v2}&dn=Obra&x.pe=127.0.0.1:{puerto}");

            let receptor = motor(&raiz, true).await;
            let gestor = gestor(&raiz, &receptor).await;
            let mirado = gestor.mirar_magnet(&magnet).await.expect("se mira");
            assert_eq!(
                (mirado.infohash.as_str(), mirado.archivos, mirado.tamano),
                (suyo.as_str(), 2, 100_000)
            );
            assert!(receptor.listar().is_empty(), "mirar no añade");
            gestor
                .agregar_mirado(mirado, None, Some("Mía"))
                .await
                .expect("alta");
            let entera = async || {
                let id = crate::rqbit::hash_o_id(&suyo).expect("id");
                let handle = receptor.session().get(id).expect("handle");
                tokio::time::timeout(Duration::from_secs(30), handle.wait_until_completed())
                    .await
                    .expect("a tiempo")
                    .expect("completo");
            };
            entera().await;
            let suya = raiz.join("bajadas/Mía");
            let leer = |ruta: &str| std::fs::read(suya.join(ruta)).expect("leer");
            assert_eq!(leer("uno.bin"), datos(70_000, 1), "{formato:?}");
            assert_eq!(leer("sub/dos.bin"), datos(30_000, 2));
            let store = &gestor.inner.store;
            assert_eq!(store.con_v2(&v2).expect("leer"), Some(suyo.clone()));
            let nombre = store.ajustes_torrent(&suyo).expect("leer").nombre;
            assert_eq!(nombre.as_deref(), Some("Mía"));

            // Sin su `.torrent` ni sus datos: se pide por la red y vuelve a la misma carpeta.
            receptor.quitar(&suyo).await.expect("quitar");
            std::fs::remove_dir_all(&suya).expect("borrar");
            gestor.aplicar_ajustes(&receptor).await;
            receptor
                .agregar_magnet_con_pausa(&magnet, Some(&suya), true, false)
                .await
                .expect("vuelve");
            entera().await;
            assert_eq!(leer("uno.bin"), datos(70_000, 1));
            assert!(!suya.join("Obra").exists());
            receptor.session().stop().await;
            emisor.session().stop().await;
            std::fs::remove_dir_all(raiz).expect("borrar");
        }
    }

    #[tokio::test]
    async fn si_solo_falta_el_ultimo_trozo_se_dice_en_cualquier_formato() {
        for formato in FORMATOS {
            let raiz = carpeta(&format!("atasco-{formato:?}"));
            let motor = motor(&raiz, false).await;
            let gestor = gestor(&raiz, &motor).await;
            let grande = raiz.join("bajadas/grande.bin");
            let mut contenido = datos(200 * 16_384, 5);
            escribir(&grande, &contenido);
            let bytes = torrent_de(&grande, formato).await;
            contenido[199 * 16_384..].fill(0);
            escribir(&grande, &contenido);
            let infohash = motor
                .agregar_bytes_en(bytes, None, true, None)
                .await
                .expect("alta");
            assert!(!comprobado(&motor, &infohash).await);

            let ahora = Instant::now();
            for momento in [ahora, ahora + Duration::from_secs(700)] {
                assert_eq!(gestor.motivo_atasco(&infohash), None);
                gestor
                    .gestionar_cola_en(&mut motor.listar(), momento, Duration::from_secs(600))
                    .await;
            }
            assert_eq!(
                gestor.motivo_atasco(&infohash),
                Some(crate::salud::CausaFallo::AtascadoUltimoTrozo),
                "{formato:?}"
            );
            motor.session().stop().await;
            std::fs::remove_dir_all(raiz).expect("borrar");
        }
    }

    #[tokio::test]
    async fn la_regla_propia_se_cumple_con_lo_subido_en_otros_arranques() {
        for formato in FORMATOS {
            let raiz = carpeta(&format!("regla-{formato:?}"));
            let motor = motor(&raiz, false).await;
            let infohash = entero(&raiz, &motor, formato).await;
            let gestor_uno = gestor(&raiz, &motor).await;
            gestor_uno
                .fijar_regla(
                    &infohash,
                    ReglaCompartir::Propia {
                        ratio: Some(2.0),
                        tiempo: None,
                    },
                )
                .await
                .expect("regla");
            // Lo subido en un arranque anterior, con el contador del motor de nuevo a cero.
            gestor_uno
                .inner
                .store
                .alta_entera(&AltaEntera {
                    ficha: &Descarga {
                        infohash: infohash.clone(),
                        nombre: "Obra".into(),
                        motor: EngineKind::Rqbit,
                        estado: EstadoDescarga::Completada,
                        progreso: 100.0,
                        tamano: None,
                        ruta: None,
                    },
                    ajustes: &AjustesTorrent {
                        subido: 250_000,
                        ..gestor_uno.ajustes_torrent(&infohash).expect("ajustes")
                    },
                    elegidos: None,
                    en_disco: Some(100_000),
                })
                .expect("sembrar");
            drop(gestor_uno);

            let gestor_dos = gestor(&raiz, &motor).await;
            let mut fila = motor.listar().remove(0);
            fila.estado = EstadoDescarga::Completada;
            let mut fallos = Vec::new();

            gestor_dos
                .fijar_regla(&infohash, ReglaCompartir::Siempre)
                .await
                .expect("siempre");
            gestor_dos.limite_ratio(Some(0.1));
            let mut filas = [fila.clone()];
            gestor_dos
                .aplicar_limite_ratio(&mut filas, &mut fallos)
                .await;
            assert_eq!(filas[0].estado, EstadoDescarga::Completada);

            gestor_dos.limite_ratio(None);
            gestor_dos
                .fijar_regla(
                    &infohash,
                    ReglaCompartir::Propia {
                        ratio: Some(2.0),
                        tiempo: None,
                    },
                )
                .await
                .expect("propia");
            let mut filas = [fila];
            gestor_dos
                .aplicar_limite_ratio(&mut filas, &mut fallos)
                .await;
            assert_eq!(filas[0].estado, EstadoDescarga::Pausada);
            assert!(fallos.is_empty(), "{fallos:?}");
            std::fs::remove_dir_all(raiz).expect("borrar");
        }
    }

    #[tokio::test]
    async fn traer_de_qbittorrent_comparte_lo_entero_y_deja_en_pausa_lo_que_falla() {
        let raiz = carpeta("traer");
        let motor = motor(&raiz, true).await;
        let gestor = gestor(&raiz, &motor).await;
        let otro = raiz.join("qBittorrent");
        let suyas = raiz.join("suyas");
        let estado = format!(
            "d6:pausedi0e12:qBt-savePath{}14:total_uploadedi5000ee",
            texto(&suyas.to_string_lossy())
        );
        let (bueno, malo) = (datos(50_000, 3), datos(50_000, 4));
        for (clave, nombre, contenido) in [("a", "bueno.bin", &bueno), ("b", "malo.bin", &malo)] {
            escribir(
                &otro.join(format!("BT_backup/{clave}.torrent")),
                &torrent(nombre, &[(nombre, contenido.clone())], true),
            );
            escribir(
                &otro.join(format!("BT_backup/{clave}.fastresume")),
                estado.as_bytes(),
            );
        }
        escribir(&suyas.join("bueno.bin"), &bueno);
        // Mide lo que debe y no es lo que dice.
        let mut roto = malo.clone();
        roto[0] ^= 1;
        escribir(&suyas.join("malo.bin"), &roto);
        let estado_antes = std::fs::read(otro.join("BT_backup/a.fastresume")).expect("leer");

        let mut examen = importar::examinar(Programa::Qbittorrent, &otro);
        assert_eq!(examen.candidatos.len(), 2, "{:?}", examen.descartados);
        let hecho = gestor.importar(&examen).await.expect("importar");
        assert_eq!(
            (hecho.anadidos, hecho.ya_estaban),
            (2, 0),
            "{:?}",
            hecho.fallidos
        );

        let de = |nombre: &str| {
            examen
                .candidatos
                .iter()
                .find(|c| c.nombre == nombre)
                .expect("candidato")
                .infohash
                .clone()
        };
        let (bueno_h, malo_h) = (de("bueno.bin"), de("malo.bin"));
        assert!(comprobado(&motor, &bueno_h).await);
        assert!(!comprobado(&motor, &malo_h).await);
        let parado = |h: &str| {
            motor
                .session()
                .get(crate::rqbit::hash_o_id(h).expect("id"))
                .expect("handle")
                .is_paused()
        };
        for _ in 0..100 {
            if !parado(&bueno_h) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(!parado(&bueno_h), "lo entero y activo allí se comparte");
        assert!(parado(&malo_h), "lo que no coincide no se toca sin permiso");
        assert_eq!(std::fs::read(suyas.join("malo.bin")).expect("leer"), roto);
        assert_eq!(std::fs::read(suyas.join("bueno.bin")).expect("leer"), bueno);
        assert_eq!(
            std::fs::read(otro.join("BT_backup/a.fastresume")).expect("leer"),
            estado_antes
        );
        assert_eq!(
            gestor.ajustes_torrent(&bueno_h).expect("ajustes").subido,
            5000
        );
        let registro = gestor
            .inner
            .store
            .obtener(&bueno_h)
            .expect("leer")
            .expect("fila");
        assert_eq!(registro.ruta.as_deref(), suyas.join("bueno.bin").to_str());

        examen.abierto = true;
        let otra_vez = gestor.importar(&examen).await.expect("repetir");
        assert_eq!((otra_vez.anadidos, otra_vez.ya_estaban), (0, 2));
        motor.session().stop().await;
        std::fs::remove_dir_all(raiz).expect("borrar");
    }

    #[tokio::test]
    #[ignore = "usa la red: DHT, rastreadores públicos y la lista diaria; pide UNDALOAD_CON_DHT=1"]
    async fn en_vivo_un_torrent_libre_gana_rastreadores_publicos_y_gente() {
        const SINTEL: &str = "magnet:?xt=urn:btih:08ada5a7a6183aae1e09d831df6748d566095a10";
        let raiz = carpeta("vivo");
        let lista = rastreadores::renovar(
            &raiz.join("sesion/rastreadores.txt"),
            rastreadores::FUENTE,
            &Salida::default(),
        )
        .await
        .expect("lista");
        let gestor = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_rqbit_persistente(&raiz.join("bajadas"), &raiz.join("sesion"))
            .con_rastreadores_publicos(true);
        let infohash = tokio::time::timeout(Duration::from_secs(120), gestor.agregar(SINTEL, None))
            .await
            .expect("a tiempo")
            .expect("alta");
        let puestos = gestor.ajustes_torrent(&infohash).expect("ajustes").publicos;
        assert!(!puestos.is_empty() && puestos.iter().all(|p| lista.contains(p)));
        let mut pares = 0;
        for _ in 0..60 {
            tokio::time::sleep(Duration::from_secs(1)).await;
            pares = gestor
                .detalle(&infohash)
                .await
                .expect("detalle")
                .pares
                .len();
            if pares > 0 {
                break;
            }
        }
        println!("{} públicos añadidos, {pares} pares", puestos.len());
        assert!(pares > 0);
        gestor.quitar(&infohash).await.expect("quitar");
        std::fs::remove_dir_all(raiz).expect("borrar");
    }

    #[tokio::test]
    async fn el_limite_se_pone_sin_parar_nada_y_vuelve_al_reabrir() {
        for formato in FORMATOS {
            let raiz = carpeta(&format!("limite-guardado-{formato:?}"));
            let primero = motor(&raiz, true).await;
            let infohash = entero(&raiz, &primero, formato).await;
            let gestor_uno = gestor(&raiz, &primero).await;
            let limites = LimitesTorrent {
                bajada: std::num::NonZeroU32::new(9_000),
                subida: std::num::NonZeroU32::new(200_000),
            };
            gestor_uno
                .fijar_limites(&infohash, limites)
                .await
                .expect("limitar");
            assert_eq!(limites_de(&primero, &infohash), limites);
            assert_eq!(
                gestor_uno.limites_puestos(EngineKind::Rqbit, &infohash),
                limites
            );
            assert_eq!(primero.listar()[0].estado, EstadoDescarga::Completada);
            // Cambiar uno deja el otro, y con el motor aún sin arrancar se cuentan los guardados.
            gestor_uno
                .cambiar_limites(&infohash, Some(None), None)
                .await
                .expect("quitar el de bajada");
            let solo_sube = LimitesTorrent {
                bajada: None,
                ..limites
            };
            assert_eq!(limites_de(&primero, &infohash), solo_sube);
            let arrancando = EngineManager::nueva(gestor_uno.inner.store.clone());
            assert_eq!(
                arrancando.limites_puestos(EngineKind::Rqbit, &infohash),
                solo_sube
            );
            drop(arrancando);
            gestor_uno
                .cambiar_limites(&infohash, Some(limites.bajada), None)
                .await
                .expect("volver a ponerlo");
            assert_eq!(limites_de(&primero, &infohash), limites);
            primero.session().stop().await;
            drop((gestor_uno, primero));

            let segundo = motor(&raiz, true).await;
            assert_eq!(limites_de(&segundo, &infohash), LimitesTorrent::default());
            let gestor_dos = gestor(&raiz, &segundo).await;
            gestor_dos.aplicar_ajustes(&segundo).await;
            assert_eq!(limites_de(&segundo, &infohash), limites);
            assert!(comprobado(&segundo, &infohash).await);
            // Comprobar de nuevo obliga a darlo de alta otra vez: el límite sigue.
            assert!(
                gestor_dos
                    .comprobar_datos(&infohash)
                    .await
                    .expect("comprobar")
            );
            assert_eq!(limites_de(&segundo, &infohash), limites);
            segundo.session().stop().await;
            std::fs::remove_dir_all(raiz).expect("borrar");
        }
    }

    #[tokio::test]
    async fn comprobar_no_cuenta_como_bajado_lo_que_no_esta() {
        for formato in FORMATOS {
            let raiz = carpeta(&format!("estadisticas-{formato:?}"));
            let motor = motor(&raiz, true).await;
            let infohash = entero(&raiz, &motor, formato).await;
            let gestor = gestor(&raiz, &motor).await;
            let uno = raiz.join("bajadas/Obra/uno.bin");
            let mut roto = datos(70_000, 1);
            roto.iter_mut().skip(20_000).for_each(|b| *b = 0);
            std::fs::write(&uno, roto).expect("romper");
            motor.pausar(&infohash).await.expect("pausar");
            assert!(!gestor.comprobar_datos(&infohash).await.expect("comprobar"));
            let (hay, total) = motor.progreso_bytes(&infohash).expect("progreso");
            assert!(hay < total);
            gestor.muestrear_trafico(&[]).await;
            assert_eq!(gestor.inner.store.totales().expect("totales").bajado, hay);
            motor.session().stop().await;
            std::fs::remove_dir_all(raiz).expect("borrar");
        }
    }

    #[tokio::test]
    #[ignore = "monta una imagen de disco con hdiutil"]
    async fn en_vivo_mover_a_otro_disco_comprueba_la_copia_antes_de_borrar() {
        let raiz = carpeta("discos");
        let motor = motor(&raiz, true).await;
        let infohash = entero(&raiz, &motor, TorrentFormat::V1).await;
        let disco = crate::manager::pruebas::Disco::montar(&raiz);
        let obra = raiz.join("bajadas/Obra");

        // El original se ha estropeado sin que nadie lo sepa: la copia no pasa la comprobación.
        let mut roto = datos(70_000, 1);
        roto[100] ^= 1;
        std::fs::write(obra.join("uno.bin"), &roto).expect("romper");
        let error = motor
            .mover(&infohash, &disco.0, &SinApuntes, None)
            .await
            .expect_err("no coincide");
        assert!(error.to_string().contains("no coincide"), "{error}");
        assert_eq!(std::fs::read(obra.join("uno.bin")).expect("sigue"), roto);
        assert!(obra.join("sub/dos.bin").is_file());
        assert!(!disco.0.join("Obra/uno.bin").exists());

        // La vuelta atrás comprueba de nuevo lo que hay donde estaba.
        assert!(!comprobado(&motor, &infohash).await);
        std::fs::write(obra.join("uno.bin"), datos(70_000, 1)).expect("arreglar");
        motor
            .comprobar_datos(&infohash, &SinApuntes)
            .await
            .expect("comprobar");
        assert!(comprobado(&motor, &infohash).await);

        // Si se deja a la mitad, todo sigue donde estaba y en marcha.
        let marcha = Arc::new(Marcha::default());
        marcha.parar();
        let error = motor
            .mover(&infohash, &disco.0, &SinApuntes, Some(marcha))
            .await
            .expect_err("dejado");
        assert_eq!(error.to_string(), crate::restos::DEJADO);
        assert!(comprobado(&motor, &infohash).await);
        assert!(obra.join("uno.bin").is_file() && obra.join("sub/dos.bin").is_file());
        assert!(!disco.0.join("Obra").exists());

        let marcha = Arc::new(Marcha::default());
        let nueva = motor
            .mover(&infohash, &disco.0, &SinApuntes, Some(Arc::clone(&marcha)))
            .await
            .expect("mover");
        assert_eq!(marcha.parte(), Some(1.0));
        assert!(marcha.rematando(), "ya no se podía dejar");
        assert!(comprobado(&motor, &infohash).await);
        assert_eq!(
            std::fs::read(nueva.join("uno.bin")).expect("copiado"),
            datos(70_000, 1)
        );
        assert!(!obra.exists(), "los originales se retiran al final");
        motor.session().stop().await;
        drop(disco);
        std::fs::remove_dir_all(raiz).expect("borrar");
    }

    /// Una obra en un disco que se puede quitar, con sus nombres cambiados a medias, la app cerrada y el
    /// disco fuera. Devuelve la carpeta de la prueba y su identificador.
    async fn a_medias_y_sin_disco(que: &str) -> (PathBuf, String, crate::guardado::SoloLectura) {
        let (raiz, m, motor, id) = obra_entera(que).await;
        // Lo que se conecta y desconecta es `volumenes/disco`; sin él, ahí no se puede crear nada.
        let volumenes = raiz.join("volumenes");
        let disco = volumenes.join("disco");
        std::fs::create_dir_all(&disco).expect("disco");
        m.mover_datos(&id, &disco).await.expect("al disco");
        assert!(comprobado(&motor, &id).await);
        let (otro_motor, otro_id, store) = (motor.clone(), id.clone(), m.store().clone());
        let cortado = tokio::spawn(async move {
            let apuntes = SeCorta(EnLaBase(&store, &otro_id));
            otro_motor
                .renombrar(&otro_id, &de_una_vez(), Some("Mi obra"), &apuntes)
                .await
        });
        assert!(cortado.await.is_err_and(|e| e.is_panic()));
        assert!(disco.join("Mi obra/T1/Piloto.bin").is_file(), "ya movido");
        motor.session().stop().await;
        std::fs::rename(&disco, raiz.join("desconectado")).expect("desconectar");
        let cerrado = crate::guardado::SoloLectura::en(&volumenes);
        (raiz, id, cerrado)
    }

    fn reabrir(raiz: &Path) -> EngineManager {
        EngineManager::nueva(Store::abrir(&raiz.join("undaload.db")).expect("store"))
            .con_rqbit_persistente(&raiz.join("bajadas"), &raiz.join("sesion"))
            .con_opciones_red(OpcionesRed {
                puerto: 0,
                upnp: false,
                interfaz: None,
                ..OpcionesRed::default()
            })
    }

    fn conectar(raiz: &Path, cerrado: crate::guardado::SoloLectura) {
        drop(cerrado);
        std::fs::rename(raiz.join("desconectado"), raiz.join("volumenes/disco")).expect("conectar");
    }

    async fn recolocada(raiz: &Path, m: &EngineManager, motor: &RqbitEngine, id: &str) {
        let disco = raiz.join("volumenes/disco");
        assert!(!disco.join("Mi obra").exists(), "nada con el otro nombre");
        assert_eq!(
            std::fs::read(disco.join("Obra/Temporada 1/e01.bin")).expect("en su sitio"),
            datos(70_000, 1)
        );
        assert!(m.store().cambios_a_medias().expect("leer").is_empty());
        assert_eq!(
            nombres(motor, id),
            ["Temporada 1/e01.bin", "Temporada 1/e02.bin", "leeme.txt"]
        );
        assert!(comprobado(motor, id).await, "nada que bajar");
    }

    #[tokio::test]
    async fn sin_su_disco_y_con_otro_corte_no_se_pierde_como_estaba() {
        let (raiz, id, cerrado) = a_medias_y_sin_disco("sin-disco").await;
        // La base no deja cambiar el apunte: es lo que pasa si se cierra justo ahí o no queda sitio.
        for corte in ["INSERT ON cambios_a_medias", "UPDATE ON cambios_a_medias"] {
            let m = reabrir(&raiz);
            m.store().sin_dejar(corte);
            let motor = m.rqbit().await.expect("abre sin el disco");
            assert_eq!(
                m.store().cambios_a_medias().expect("leer").len(),
                1,
                "{corte}: sigue apuntado"
            );
            m.store().dejar();
            motor.session().stop().await;
        }
        conectar(&raiz, cerrado);
        let m = reabrir(&raiz);
        let motor = m.rqbit().await.expect("abre con el disco");
        recolocada(&raiz, &m, &motor, &id).await;
        motor.session().stop().await;
        std::fs::remove_dir_all(raiz).expect("borrar");
    }

    /// Sin su disco el motor no lo abre. Si la persona lo añade otra vez, se deshace antes el cambio: los de
    /// antes saldrían vacíos, y los buenos se quedarían fuera del torrent.
    #[tokio::test]
    async fn al_anadirlo_otra_vez_se_recoloca_y_sin_el_disco_se_dice() {
        let (raiz, id, cerrado) = a_medias_y_sin_disco("vuelve-disco").await;
        let bytes = std::fs::read(raiz.join(format!("sesion/{id}.torrent"))).expect("torrent");
        let obra = raiz.join("volumenes/disco/Obra");
        let m = reabrir(&raiz);
        let motor = m.rqbit().await.expect("abre sin el disco");
        let otra_vez = || crate::manager::TorrentMirado::leer(bytes.clone()).expect("se lee");
        let error = m
            .agregar_mirado(otra_vez(), Some(&obra), None)
            .await
            .expect_err("sin disco");
        assert!(error.to_string().contains("disco"), "{error}");
        conectar(&raiz, cerrado);
        m.agregar_mirado(otra_vez(), Some(&obra), None)
            .await
            .expect("con disco");
        recolocada(&raiz, &m, &motor, &id).await;
        motor.session().stop().await;
        std::fs::remove_dir_all(raiz).expect("borrar");
    }
}
