//! Quién pone la versión nueva: la app instalada, con su propio ejecutable. `rune-update` se lo encarga a la preparada, que
//! puede ser ya la de otro y se daría el visto bueno a sí misma. Todo lo demás lo sigue haciendo él.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use rune_update::feed::{ChannelSwitch, Feed};
use rune_update::machine::Target;
use rune_update::macos::{MacPlatform, receipt};
use rune_update::platform::{LastApplyFailure, Platform, Report};
use rune_update::store::ApplyFailureKind;

use crate::servicio::{Aprobada, la_buena, sin_tocar};
use crate::{Sitio, anotar, copia, vigia};

pub(crate) struct PoneLaInstalada {
    suya: MacPlatform,
    sitio: Sitio,
    aprobada: Aprobada,
    /// Lo preparado se ha tirado: hasta que se prepare otra no hay nada que poner.
    tirado: AtomicBool,
    fallo: Mutex<Option<LastApplyFailure>>,
}

impl PoneLaInstalada {
    pub(crate) fn nueva(suya: MacPlatform, sitio: Sitio, aprobada: Aprobada) -> Self {
        Self {
            suya,
            sitio,
            aprobada,
            tirado: AtomicBool::new(false),
            fallo: Mutex::new(None),
        }
    }

    /// Se la encarga a otro proceso de esta misma app, con la huella de lo que pasó el ensayo.
    fn encargar(&self, reabrir: bool) -> Result<(), String> {
        let orden = self
            .suya
            .build_handoff_args(reabrir, std::process::id())
            .and_then(|a| Ok((a, la_buena(&self.aprobada).ok_or("no ha pasado el ensayo")?)));
        let (a, buena) = orden?;
        if a.sha256 != buena.paquete || !sin_tocar(&self.sitio, &self.aprobada) {
            let motivo = "signature mismatch: lo preparado no es lo que pasó el ensayo";
            self.tirado.store(true, Ordering::Release);
            receipt::clear_staged_receipt(&self.sitio.carpeta);
            let _ = copia::borrar(&a.ready_dir);
            *self.fallo.lock().unwrap_or_else(PoisonError::into_inner) = Some(LastApplyFailure {
                version: a.version,
                digest: Some(a.sha256),
                kind: ApplyFailureKind::VerificationFailed,
                message: motivo.to_owned(),
            });
            return Err(motivo.to_owned());
        }
        vigia::mandar_poner(&a, &buena.firma).map_err(|e| e.to_string())
    }
}

impl Platform for PoneLaInstalada {
    fn version(&self) -> &str {
        self.suya.version()
    }

    fn check(&self) -> Result<Option<Target>, String> {
        self.suya.check()
    }

    fn stage(&self, report: Report<'_>) -> Result<(), String> {
        self.suya.stage(report)?;
        self.tirado.store(false, Ordering::Release);
        Ok(())
    }

    fn install(&self) -> Result<(), String> {
        self.encargar(true)
    }

    fn supports_install_on_quit(&self) -> bool {
        self.suya.supports_install_on_quit()
    }

    fn installs_on_quit(&self) -> bool {
        self.suya.installs_on_quit()
    }

    fn install_on_quit(&self) {
        if let Err(e) = self.encargar(false) {
            anotar(format_args!("no se instala al cerrar: {e}"));
        }
    }

    fn external(&self) -> bool {
        self.suya.external()
    }

    fn external_install(&self, url: &str) -> Result<(), String> {
        self.suya.external_install(url)
    }

    fn external_install_system(&self, url: &str) -> Result<(), String> {
        self.suya.external_install_system(url)
    }

    fn fallback_download_url(&self) -> Option<String> {
        self.suya.fallback_download_url()
    }

    fn has_staged(&self) -> bool {
        !self.tirado.load(Ordering::Acquire) && self.suya.has_staged()
    }

    fn take_last_error(&self) -> Option<String> {
        self.take_last_apply_failure().map(|f| f.message)
    }

    fn peek_last_apply_failure(&self) -> Option<LastApplyFailure> {
        let mio = self.fallo.lock().unwrap_or_else(PoisonError::into_inner);
        mio.clone().or_else(|| self.suya.peek_last_apply_failure())
    }

    fn clear_last_apply_failure(&self) {
        *self.fallo.lock().unwrap_or_else(PoisonError::into_inner) = None;
        self.suya.clear_last_apply_failure();
    }

    fn take_last_apply_failure(&self) -> Option<LastApplyFailure> {
        let ultimo = self.peek_last_apply_failure();
        self.clear_last_apply_failure();
        ultimo
    }

    fn pending_version_digest(&self) -> Option<(String, Option<String>)> {
        self.suya.pending_version_digest()
    }

    fn staged_digest(&self) -> Option<String> {
        self.suya.staged_digest()
    }

    fn is_install_intact(&self) -> bool {
        self.suya.is_install_intact()
    }

    fn stage_allows_external_fallback(&self) -> bool {
        self.suya.stage_allows_external_fallback()
    }

    fn cancel_in_flight(&self) {
        self.suya.cancel_in_flight();
    }

    fn resolve_feed_channel(
        &self,
        channel: &str,
        switch: ChannelSwitch,
        feed: Option<&Arc<dyn Feed>>,
    ) -> Option<Result<Arc<dyn Feed>, String>> {
        self.suya.resolve_feed_channel(channel, switch, feed)
    }

    fn set_feed_channel(
        &self,
        channel: &str,
        switch: ChannelSwitch,
        feed: Option<Arc<dyn Feed>>,
    ) -> Result<(), String> {
        self.suya.set_feed_channel(channel, switch, feed)
    }
}
