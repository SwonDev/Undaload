//! El motor del asistente también se pone al día solo. Antes de usar una versión nueva carga con ella el modelo que
//! haya y le hace una pregunta, así que espera a que nadie lo esté usando y a que quepa.

use undaload_brain::eleccion::Motor;
use undaload_brain::instalador::MODELO;
use undaload_brain::motores::{self, Taller};
use undaload_engines::piezas::{EstadoPieza, Hecho, Pieza, Situacion};

use super::*;

/// Lo que tiene que llevar el asistente sin usarse para probar otro motor.
const SIN_USAR: Duration = Duration::from_secs(10 * 60);
/// Por debajo de esto, un modelo nuevo va más despacio que el de antes. Lo demás es lo que cambia de una prueba a otra.
const IGUAL_DE_RAPIDO: f64 = 0.8;

impl Propio {
    fn taller(&self) -> Option<Taller<'_>> {
        let motor = eleccion::motor(self.equipo()).ok()?;
        Some(self.lugares.taller(motor))
    }

    /// Cómo está el motor; nada donde lo sirve el del índice.
    #[must_use]
    pub fn pieza(&self) -> Option<EstadoPieza> {
        let taller = self.taller().filter(|t| t.motor == Motor::Splash)?;
        let puesto = taller.puesto();
        let situacion = if self.ocupado.load(Ordering::Acquire) {
            Situacion::Preparando
        } else if puesto.is_none() {
            Situacion::SinInstalar
        } else {
            match taller.pendiente() {
                Some((nueva, _)) => Situacion::HayNueva(nueva.version),
                None => Situacion::AlDia,
            }
        };
        Some(EstadoPieza {
            pieza: Pieza::Splash,
            version: puesto.map(|(v, _)| v),
            anterior: taller.anterior().map(|(v, _)| v),
            apartada: taller.apartada(),
            situacion,
        })
    }

    /// Pone el motor al día si hay otro mejor, sin quitarle el sitio a nadie.
    ///
    /// # Errors
    /// Si no se puede bajar o no contesta. Sigue el de antes.
    pub async fn poner_al_dia(&self) -> Result<Hecho, String> {
        let (Some(taller), Some(lista)) = (self.taller(), self.vigente()) else {
            return Ok(Hecho::YaEstaba);
        };
        taller.reconocer();
        taller.confirmar();
        let (Some((nueva, _)), Some((de, _))) = (taller.pendiente(), taller.puesto()) else {
            return Ok(Hecho::YaEstaba);
        };
        let hace_poco = abrir(&self.usado).is_some_and(|u| u.elapsed() < SIN_USAR);
        if hace_poco || self.vivo().await || self.otro_cargado().await {
            return Ok(Hecho::EnUso(nueva.version));
        }
        let estimado = eleccion::estimar(self.equipo(), &lista.ajuste);
        let cabe = || arranque(self.mac.memoria(self.equipo().ram_gib), &estimado);
        let sin_sitio =
            || Hecho::Espera(t!("esperando a que haya memoria libre para probarla").to_owned());
        if cabe() != Arranque::Adelante {
            return Ok(sin_sitio());
        }
        let armada = taller
            .armar(&nueva, &self.red)
            .await
            .map_err(|e| e.mensaje())?;
        // Quien pregunte ahora espera a que acabe la prueba: dos modelos a la vez no caben.
        let mut servidor = self.servidor.lock().await;
        if servidor.as_mut().is_some_and(|s| s.vivo()) {
            return Ok(Hecho::EnUso(nueva.version));
        }
        if cabe() != Arranque::Adelante {
            return Ok(sin_sitio());
        }
        let _ocupado = Ocupado::nuevo(&self.ocupado);
        let prueba = Instalacion {
            motor: armada.clone(),
            ..lista
        };
        match self.va_igual_de_bien(&prueba).await {
            Ok(()) => {}
            Err(Fallo::SinMemoria | Fallo::Puerto) => return Ok(sin_sitio()),
            Err(fallo) => {
                taller.descartar(&nueva);
                return Err(fallo.mensaje());
            }
        }
        taller
            .estrenar(&nueva, &armada)
            .map_err(|e| undaload_sistema::diario::del_disco(e.kind()).to_owned())?;
        Ok(Hecho::Cambiada {
            de,
            a: nueva.version,
        })
    }

    /// Cómo están el modelo y su borrador, si los ha bajado la app: los de la persona no se tocan.
    #[must_use]
    pub fn piezas_del_modelo(&self) -> Vec<EstadoPieza> {
        let Some(lista) = self.vigente() else {
            return Vec::new();
        };
        let calidad = lista.ajuste.calidad;
        let estado = |pieza| {
            let version = self.lugares.version_puesta(pieza, calidad)?;
            let situacion = if self.ocupado.load(Ordering::Acquire) {
                Situacion::Preparando
            } else {
                match self.lugares.revision_pendiente(pieza, calidad) {
                    Some(nueva) => Situacion::HayNueva(nueva.version),
                    None => Situacion::AlDia,
                }
            };
            Some(EstadoPieza {
                pieza,
                version: Some(version),
                anterior: self.lugares.revision_anterior(pieza),
                apartada: None,
                situacion,
            })
        };
        let con_borrador = lista.borrador.is_some().then_some(Pieza::Dflash2);
        std::iter::once(Pieza::Qwen4)
            .chain(con_borrador)
            .filter_map(estado)
            .collect()
    }

    /// Pone al día el modelo o su borrador. Se baja sin molestar; se cambia si contesta, usa una herramienta y no va más despacio.
    ///
    /// # Errors
    /// Si no se puede bajar o no vale aquí. Sigue el de antes.
    pub async fn poner_al_dia_el_modelo(&self, pieza: Pieza) -> Result<Hecho, String> {
        let Some(lista) = self.vigente() else {
            return Ok(Hecho::YaEstaba);
        };
        if pieza == Pieza::Dflash2 && lista.borrador.is_none() {
            return Ok(Hecho::YaEstaba);
        }
        let calidad = lista.ajuste.calidad;
        self.lugares.confirmar_revision(pieza, calidad);
        let Some(nueva) = self.lugares.revision_pendiente(pieza, calidad) else {
            return Ok(Hecho::YaEstaba);
        };
        let de = self.lugares.version_puesta(pieza, calidad);
        if instalador::impedimento(&self.lugares, nueva.bytes()).is_some() {
            return Ok(Hecho::Espera(
                t!("esperando a que haya sitio en el disco").to_owned(),
            ));
        }
        let carpeta = self
            .lugares
            .armar_revision(&nueva, &self.red)
            .await
            .map_err(|e| e.mensaje())?;
        let hace_poco = abrir(&self.usado).is_some_and(|u| u.elapsed() < SIN_USAR);
        if hace_poco || self.vivo().await || self.otro_cargado().await {
            return Ok(Hecho::EnUso(nueva.version));
        }
        // Quien pregunte ahora espera a que acabe la prueba: dos modelos a la vez no caben.
        let mut servidor = self.servidor.lock().await;
        if servidor.as_mut().is_some_and(|s| s.vivo()) {
            return Ok(Hecho::EnUso(nueva.version));
        }
        let estimado = eleccion::estimar(self.equipo(), &lista.ajuste);
        let sin_sitio =
            || Hecho::Espera(t!("esperando a que haya memoria libre para probarla").to_owned());
        if arranque(self.mac.memoria(self.equipo().ram_gib), &estimado) != Arranque::Adelante {
            return Ok(sin_sitio());
        }
        let _ocupado = Ocupado::nuevo(&self.ocupado);
        let prueba = if pieza == Pieza::Dflash2 {
            Instalacion {
                borrador: Some(carpeta),
                ..lista
            }
        } else {
            let nombre = calidad.datos().trozos.first().map(|t| &t.archivo);
            Instalacion {
                pesos: carpeta.join(nombre.map_or("", String::as_str)),
                ..lista
            }
        };
        match self.va_igual_de_bien(&prueba).await {
            Ok(()) => {}
            Err(Fallo::SinMemoria | Fallo::Puerto) => return Ok(sin_sitio()),
            Err(fallo) => {
                self.lugares.descartar_revision(pieza, &nueva);
                return Err(fallo.mensaje());
            }
        }
        self.lugares
            .estrenar_revision(pieza, &nueva)
            .map_err(|e| undaload_sistema::diario::del_disco(e.kind()).to_owned())?;
        Ok(Hecho::Cambiada {
            de: de.unwrap_or_default(),
            a: nueva.version,
        })
    }

    async fn va_igual_de_bien(&self, prueba: &Instalacion) -> Result<(), Fallo> {
        let propia = &self.lugares.propia;
        let suyo = self
            .mac
            .arrancar(prueba, self.equipo(), propia, EnDisco::DePaso)
            .await?;
        self.mac
            .probar(suyo.base(), suyo.clave())
            .await
            .map_err(Fallo::Motor)?;
        let sigla = &prueba.ajuste.calidad.datos().sigla;
        let antes = abrir(&self.recuerdo).velocidades.get(sigla).copied();
        match antes.zip(suyo.velocidad()) {
            Some((antes, ahora)) if ahora < antes * IGUAL_DE_RAPIDO => Err(Fallo::Motor(
                t!("la versión nueva va más despacio en este Mac").to_owned(),
            )),
            _ => Ok(()),
        }
    }

    /// Vuelve al modelo o al borrador de antes, mientras siga guardado.
    ///
    /// # Errors
    /// Si no hay ninguno.
    pub async fn volver_del_modelo(&self, pieza: Pieza) -> Result<String, String> {
        self.soltar().await;
        self.lugares
            .volver_de_revision(pieza)
            .map_err(|_| tf!("no hay ninguna versión anterior de {}", pieza.nombre()))
    }

    /// Vuelve a bajar lo que no sea lo publicado, si no contesta. Lo de la persona no se toca.
    ///
    /// # Errors
    /// Si no se ha podido.
    pub async fn reparar_el_modelo(&self) -> Result<(), String> {
        if self.comprobar_pieza().await.is_ok() {
            return Ok(());
        }
        if let Some(lista) = self.vigente() {
            self.soltar().await;
            let danados = self.mac.danados(&self.lugares, lista.ajuste).await;
            self.lugares.quitar_danados(danados);
        }
        self.instalar(|_| {}).await?;
        self.comprobar_pieza().await
    }

    /// Carga el modelo con ese motor, le pregunta algo y lo suelta.
    async fn contesta(&self, con: &Instalacion) -> Result<(), Fallo> {
        let propia = &self.lugares.propia;
        let suyo = self
            .mac
            .arrancar(con, self.equipo(), propia, EnDisco::DePaso)
            .await?;
        motores::contesta(suyo.base(), suyo.clave(), MODELO)
            .await
            .map_err(Fallo::Motor)
    }

    /// Comprueba que el motor contesta.
    ///
    /// # Errors
    /// Si no está instalado o no contesta.
    pub async fn comprobar_pieza(&self) -> Result<(), String> {
        let sin_instalar = || t!("Undine aún no está instalada.").to_owned();
        let lista = self.vigente().ok_or_else(sin_instalar)?;
        let mut servidor = self.servidor.lock().await;
        // Si está en marcha, es que contesta.
        if servidor.as_mut().is_some_and(|s| s.vivo()) {
            return Ok(());
        }
        self.contesta(&lista).await.map_err(|e| e.mensaje())
    }

    /// Vuelve a instalar el motor si no contesta. Los modelos no se tocan.
    ///
    /// # Errors
    /// Si no se ha podido.
    pub async fn reparar_pieza(&self) -> Result<(), String> {
        match self.comprobar_pieza().await {
            Ok(()) => return Ok(()),
            Err(motivo) if self.taller().is_none() => return Err(motivo),
            Err(_) => {}
        }
        if let Some((_, carpeta)) = self.taller().and_then(|t| t.puesto()) {
            self.soltar().await;
            tokio::fs::remove_dir_all(carpeta)
                .await
                .map_err(|e| undaload_sistema::diario::del_disco(e.kind()).to_owned())?;
        }
        self.instalar(|_| {}).await?;
        self.comprobar_pieza().await
    }

    /// Vuelve al motor de antes.
    ///
    /// # Errors
    /// Si no hay ninguno guardado.
    pub async fn volver_a_la_anterior(&self) -> Result<String, String> {
        self.soltar().await;
        self.motor_de_antes().ok_or_else(|| {
            tf!(
                "no hay ninguna versión anterior de {}",
                Pieza::Splash.nombre()
            )
        })
    }

    fn motor_de_antes(&self) -> Option<String> {
        self.taller()?.volver().ok()
    }

    /// El motor no arranca y se acaba de cambiar: vuelve el de antes. Dice si ha podido ser.
    pub(super) fn deshacer_estreno(&self) -> bool {
        let el_motor =
            || self.taller().is_some_and(|t| t.a_prueba()) && self.motor_de_antes().is_some();
        let vuelve = |pieza| {
            self.lugares.revision_a_prueba(pieza) && self.lugares.volver_de_revision(pieza).is_ok()
        };
        el_motor() || vuelve(Pieza::Dflash2) || vuelve(Pieza::Qwen4) || self.volver_a_la_de_antes()
    }
}
