//! Nada de lo que trae la app se queda para siempre: la versión de antes, lo que quedó a medias y lo que se apartó por roto se
//! borran solos. Solo se toca lo que ha puesto ella, por sitios escritos aquí.

use undaload_piezas::{Pieza, ahora};

use super::al_dia::{A_PRUEBA, anotar, quitar, usada};
use super::*;

impl GestorComponentes {
    /// Borra lo que ya no se va a usar. Con algo instalándose se deja para la siguiente vuelta.
    pub(super) async fn recoger(&self) {
        self.recoger_a(ahora()).await;
    }

    pub(super) async fn recoger_a(&self, ahora: u64) {
        let _turno = self.cuidado.turno.lock().await;
        let (Ok(_unico), Ok(_video)) = (self.sem_preparacion.try_lock(), self.video.try_lock())
        else {
            return;
        };
        for pieza in Self::PIEZAS {
            if let Err(e) = self.recoger_lo_de(pieza, ahora).await {
                anotar(&format_args!("{}: {e}", pieza.id()));
            }
        }
        for componente in Componente::TODOS
            .into_iter()
            .chain(Componente::DE_FONDO)
            .chain(Componente::VIDEO)
            .chain([Componente::Galerias])
        {
            // La que falta sigue por donde iba, y `ffprobe` llega a la carpeta de `ffmpeg`.
            let falta = self.detectar(componente).is_none()
                || componente == Componente::Conversor
                    && self.detectar(Componente::Medidor).is_none();
            if let Some(carpeta) = prefijo_carpeta(componente).filter(|_| !falta) {
                self.limpiar_copias_rotas(componente);
                limpiar_restos_en(&self.carpeta.join(carpeta), "");
            }
        }
    }

    /// La versión de antes, cuando la nueva lleva un día y trabaja, y lo que se bajó de una que ya no toca.
    async fn recoger_lo_de(&self, pieza: Pieza, ahora: u64) -> Result<()> {
        if self.pendiente(pieza).is_none() {
            quitar(&self.carpeta.join("piezas-nuevas").join(pieza.id())).await?;
        }
        let (sitio, puesta) = (
            self.sitio(pieza),
            self.estante.puesta(pieza).unwrap_or_default(),
        );
        if puesta.anterior.is_some()
            && (puesta.estreno
                || ahora.saturating_sub(puesta.cambiada) < A_PRUEBA
                || self.probar(pieza).await.is_err())
        {
            return Ok(());
        }
        let guardada = match &puesta.anterior {
            Some(anterior) if Self::guarda_cada_version(pieza) => sitio.join(anterior),
            // Sin apuntar ninguna, lo que haya ahí no es de nadie.
            _ => self.estante.sitio_anterior(&sitio),
        };
        if guardada.is_dir() {
            if usada(&guardada).await {
                return Ok(());
            }
            quitar(&guardada).await?;
        }
        Ok(self.estante.olvidar_anterior(pieza)?)
    }
}
