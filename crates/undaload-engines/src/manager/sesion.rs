//! La sesión de torrents, que se abre la primera vez que hace falta.

use std::sync::PoisonError;

use tokio_util::sync::CancellationToken;

use super::EngineManager;
use super::invisible::Puente;
use crate::Result;
use crate::rqbit::RqbitEngine;

impl EngineManager {
    /// Puerto TCP real en el que escucha librqbit, si la sesión ya arrancó.
    #[must_use]
    pub fn puerto_escucha(&self) -> Option<u16> {
        self.rqbit_actual()?.puerto_escucha()
    }

    pub(super) fn rqbit_actual(&self) -> Option<RqbitEngine> {
        self.inner.rqbit_cache.try_read().ok()?.clone()
    }

    /// Sesión librqbit: se construye bajo demanda y puede reconstruirse tras una reparación.
    pub(super) async fn rqbit(&self) -> Result<RqbitEngine> {
        if let Some(motor) = self.inner.rqbit_cache.read().await.clone() {
            return Ok(motor);
        }
        let _init = self.inner.rqbit_init.lock().await;
        if let Some(motor) = self.inner.rqbit_cache.read().await.clone() {
            return Ok(motor);
        }
        self.despertar_torrents();
        let motor = self.crear_rqbit().await?;
        self.restaurar_prioridades_en(&motor).await;
        *self.inner.rqbit_cache.write().await = Some(motor.clone());
        Ok(motor)
    }

    /// Aplica ya la red elegida (`None` = cualquiera) y pone en marcha lo que esperaba por ella.
    ///
    /// # Errors
    /// Si la sesión de torrents no puede arrancar por esa red.
    pub async fn elegir_red(&self, interfaz: Option<String>) -> Result<()> {
        self.fijar_red(interfaz, None);
        self.aplicar_red().await
    }

    /// La red por la que se descarga desde ahora. Lo que esté bajando o subiendo por otra se corta aquí
    /// mismo, sin esperar a nadie; [`Self::aplicar_red`] lo pone en marcha por la nueva. `propia` es por donde va lo
    /// que no son torrents, si no es por la misma. Dice si cambia algo para los torrents.
    pub fn fijar_red(&self, interfaz: Option<String>, propia: Option<String>) -> bool {
        let (interfaz, propia) = (
            interfaz.filter(|i| !i.trim().is_empty()),
            propia.filter(|i| !i.trim().is_empty()),
        );
        self.inner.apuntes_router.vetar(interfaz.is_some());
        let otra_propia = {
            let mut suya = self
                .inner
                .por_app
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            std::mem::replace(&mut *suya, propia.clone()) != propia
        };
        let cambian = {
            let mut red = self
                .inner
                .rqbit_red
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            std::mem::replace(&mut red.interfaz, interfaz.clone()) != interfaz
        };
        if !cambian && !otra_propia {
            return false;
        }
        // Puede llamar la interfaz, que no está dentro del motor asíncrono.
        let ejecutor = self.ejecutor();
        let _dentro = ejecutor.as_ref().map(tokio::runtime::Handle::enter);
        self.atar_lo_que_no_es_torrent();
        if cambian
            && let Some(motor) = self.rqbit_actual()
            && ejecutor.is_some()
        {
            motor.cortar();
        }
        // También lo que se esté abriendo y aún no conste en ningún sitio.
        std::mem::take(
            &mut *self
                .inner
                .corte_de_red
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        )
        .cancel();
        cambian
    }

    /// Ha vuelto la salida: lo que esperaba por ella se reintenta ya.
    pub fn hay_red(&self) {
        if let Some(directas) = self.directas_instancia() {
            directas.hay_red();
        }
    }

    /// eD2k no sabe ir por una VPN ni por un proxy: con cualquiera de los dos se apaga. Los torrents no lo notan.
    pub async fn aplicar_salida_propia(&self) {
        if self.salida_de_la_app().is_some() {
            self.apagar_amule_ya().await;
        }
    }

    /// Pone en marcha lo que toca por la red de [`Self::fijar_red`]. eD2k no puede ir solo por una VPN:
    /// con ella se apaga.
    ///
    /// # Errors
    /// Si la sesión de torrents no puede arrancar por esa red.
    pub async fn aplicar_red(&self) -> Result<()> {
        self.aplicar_salida_propia().await;
        // A media vuelta de sesión, la revisión tomaría el puerto propio por ocupado y lo cambiaría.
        let _turno = self.inner.reparacion.lock().await;
        self.reiniciar_rqbit().await
    }

    /// Lo que dé `tarea`, que habla con eD2k por la red de siempre: con una VPN no se empieza, y si se elige
    /// a mitad se deja en el acto.
    pub(super) async fn sin_vpn<T>(&self, tarea: impl Future<Output = Result<T>>) -> Result<T> {
        const NO: &str =
            "eD2k no puede ir solo por la VPN o el proxy elegidos, así que queda apagado";
        // Antes que la red: si cambia entre las dos cosas, ya consta en el corte.
        let corte = self.corte_de_red();
        if self.salida_de_la_app().is_some() {
            return Err(NO.into());
        }
        tokio::select! {
            biased;
            () = corte.cancelled() => Err(NO.into()),
            hecho = tarea => hecho,
        }
    }

    /// Lo que corta lo que se abra ahora si después se elige otra red.
    pub(super) fn corte_de_red(&self) -> CancellationToken {
        self.inner
            .corte_de_red
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Construye la sesión sin publicarla. Con el cerrojo de inicio cogido.
    pub(super) async fn crear_rqbit(&self) -> Result<RqbitEngine> {
        let (Some(carpeta), Some(sesion)) = (&*self.inner.rqbit_carpeta, &self.inner.rqbit_sesion)
        else {
            return Err(crate::manager::SIN_CARPETAS.into());
        };
        loop {
            self.exigir_salida()?;
            // Antes que la red: si cambia entre las dos cosas, se vuelve a empezar.
            let corte = self.corte_de_red();
            let mut red = self
                .inner
                .rqbit_red
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            // Ni el descubrimiento en casa ni la DHT, que puede llevar a la dirección de un aparato de casa, ni un puerto
            // abierto, por el que preguntaría el cortafuegos: los rastreadores bastan para saber cuánta gente hay y mirar qué
            // trae un torrent.
            if self.red_por_estrenar() {
                red.solo_rastreadores = true;
                red.sin_escuchar = true;
            }
            let blocklist_url = self.bloqueo_para_la_sesion().await;
            let invisible = self.abrir_i2p(&red, &corte).await?;
            red.puente = invisible.as_ref().map(Puente::puerto);
            self.renovar_publicos_en_segundo_plano();
            self.deshacer_a_medias(sesion).await;
            self.preparar_publicos(sesion);
            let abierta = RqbitEngine::persistente_hasta(
                carpeta,
                sesion,
                red,
                blocklist_url,
                corte.clone(),
                Some(self.lo_que_no_se_toca()),
            )
            .await;
            let motor = match abierta {
                Ok(motor) => motor,
                Err(_) if corte.is_cancelled() => continue,
                Err(e) => return Err(e),
            };
            let cuotas = self.cuotas();
            motor.limites(cuotas.torrents.bajada, cuotas.torrents.subida);
            self.acabar_de_quitar(&motor).await;
            self.acabar_altas(&motor).await;
            self.reponer_perdidos(&motor, sesion).await;
            self.aplicar_ajustes(&motor).await;
            if !corte.is_cancelled() {
                self.guardar_i2p(invisible);
                return Ok(motor);
            }
            motor.session().stop().await;
        }
    }
}
