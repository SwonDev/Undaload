//! Las piezas que son una app en Aplicaciones, como `ScummVM`. Solo se cambian las que instaló Undaload y mientras
//! están cerradas. No hay versión escrita en la app: la dice la lista.

use undaload_piezas::{EstadoPieza, Hecho, Situacion};

use super::al_dia::{EnCurso, HOLGURA, Pide, RESERVA, anotar, en_uso_ahora, quitar, usada};
use super::*;

/// La versión que declara una app.
async fn version_de(app: &Path) -> Option<String> {
    let salida = Command::new("/usr/bin/plutil")
        .args(["-extract", "CFBundleShortVersionString", "raw", "-o", "-"])
        .arg(app.join("Contents/Info.plist"))
        .kill_on_drop(true)
        .output()
        .await
        .ok()?;
    let dice = String::from_utf8_lossy(&salida.stdout);
    salida
        .status
        .success()
        .then(|| dice.trim().to_owned())
        .filter(|v| undaload_piezas::numeros(v).is_some())
}

/// Está entera, la firma quien tiene que firmarla y arranca. Pedirle la versión no abre ninguna ventana.
async fn vale(pieza: Pieza, app: &Path) -> Result<()> {
    if let Some(equipo) = pieza.equipo() {
        verificar_equipo(app, equipo).await?;
    }
    let nombre = app.file_stem().unwrap_or_default().to_ascii_lowercase();
    let programa = app.join("Contents/MacOS").join(nombre);
    let dice = ejecutar_version(&programa, &["--version"]).await?;
    if muestras::version_en(&dice).is_some() {
        Ok(())
    } else {
        Err(tf!("{} no ha pasado la prueba", pieza.nombre()).into())
    }
}

impl GestorComponentes {
    /// Cómo está una app que instaló Undaload.
    #[must_use]
    pub fn estado_de_app(&self, pieza: Pieza, app: &Path) -> EstadoPieza {
        let puesta = self.estante.puesta(pieza).filter(|_| app.is_dir());
        let preparando = self
            .cuidado
            .en_curso
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&pieza);
        let situacion = if preparando {
            Situacion::Preparando
        } else if puesta.is_none() {
            Situacion::SinInstalar
        } else {
            match self.estante.pendiente(pieza, self.sistema_actual(), None) {
                Some((nueva, _)) => Situacion::HayNueva(nueva.version),
                None => Situacion::AlDia,
            }
        };
        EstadoPieza {
            pieza,
            anterior: puesta
                .as_ref()
                .and_then(|p| p.anterior.clone())
                .filter(|_| self.estante.sitio_anterior(app).is_dir()),
            apartada: self.estante.apartada(pieza).filter(|_| puesta.is_some()),
            version: puesta.map(|p| p.version),
            situacion,
        }
    }

    /// Pone al día una app que instaló Undaload, si hay otra mejor y está cerrada.
    ///
    /// # Errors
    /// Si no se puede bajar, no la firma su autor, no arranca o el disco no deja. Sigue la de antes.
    pub async fn poner_al_dia_app(&self, pieza: Pieza, app: &Path, pide: Pide) -> Result<Hecho> {
        let _turno = self.cuidado.turno.lock().await;
        // La persona puede haberla cambiado por su cuenta.
        if let Some(version) = version_de(app).await
            && self
                .estante
                .puesta(pieza)
                .is_none_or(|p| p.version != version)
        {
            self.estante.apuntar(pieza, &version, "")?;
        }
        if let Some(puesta) = self.estante.puesta(pieza).filter(|p| p.estreno) {
            if vale(pieza, app).await.is_err() && !usada(app).await {
                let a = self.estante.volver(pieza, app)?;
                return Ok(Hecho::Cambiada {
                    de: puesta.version,
                    a,
                });
            }
            if undaload_piezas::ahora().abs_diff(puesta.cambiada) >= 60 * 60 {
                self.estante.confirmar(pieza)?;
            }
        }
        let pendiente = self.estante.pendiente(pieza, self.sistema_actual(), None);
        let Some((nueva, _)) = pendiente.filter(|_| app.is_dir()) else {
            return Ok(Hecho::YaEstaba);
        };
        if pide == Pide::LaApp
            && let Some(por_que) = self.motivo_de_espera()
        {
            return Ok(Hecho::Espera(por_que));
        }
        let _en_curso = EnCurso::nueva(&self.cuidado, pieza);
        let nombre = app
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("esa app no tiene nombre")?;
        let armada = self.armar_app(pieza, nombre, &nueva).await?;
        let taller = self.carpeta().join("piezas-nuevas").join(pieza.id());
        if let Err(e) = vale(pieza, &armada).await {
            self.estante.vetar(pieza, &nueva.version)?;
            quitar(&taller).await?;
            return Err(e);
        }
        if usada(app).await {
            return Ok(Hecho::EnUso(nueva.version));
        }
        let de = self
            .estante
            .puesta(pieza)
            .map(|p| p.version)
            .unwrap_or_default();
        self.estante
            .estrenar(pieza, app, &armada, &nueva.version, &nueva.huella())?;
        if let Err(e) = vale(pieza, app).await {
            self.estante.volver(pieza, app)?;
            return Err(e);
        }
        quitar(&taller).await?;
        anotar(&format_args!("{}: de {de} a {}", pieza.id(), nueva.version));
        Ok(Hecho::Cambiada {
            de,
            a: nueva.version,
        })
    }

    /// La baja y la saca de su imagen, a un lado.
    async fn armar_app(&self, pieza: Pieza, nombre: &str, nueva: &Entrega) -> Result<PathBuf> {
        let [parte] = nueva.partes.as_slice() else {
            return Err("esa versión no trae un paquete".into());
        };
        let taller = self.carpeta().join("piezas-nuevas").join(pieza.id());
        tokio::fs::create_dir_all(&taller).await?;
        let hacen_falta = parte.bytes.saturating_mul(HOLGURA).saturating_add(RESERVA);
        if crate::salud::espacio_libre_bytes(&taller).is_some_and(|l| l < hacen_falta) {
            let que = pieza.nombre();
            return Err(tf!("no hay sitio en el disco para la versión nueva de {que}").into());
        }
        // Con su versión en el nombre: lo que quedó a medias de otra no se continúa.
        let paquete = ArtefactoOficial {
            nombre: format!("{}.dmg", nueva.version),
            url: parte.url.clone(),
            bytes: parte.bytes,
            sha256: parte.sha256.clone(),
            licencia: String::new(),
            verificar_firma_pkg: false,
        };
        let dmg = taller.join(&paquete.nombre);
        bajar(&paquete, &dmg, &self.salida, &|_| {}).await?;
        amuled::sacar_de_dmg(&dmg, nombre, &taller).await?;
        Ok(taller.join(nombre))
    }

    /// Lo mismo que se le hace antes de ponerla, sin ponerla. Da su programa.
    pub(super) async fn ensayar_app(&self, nueva: &Entrega) -> Result<PathBuf> {
        let app = self.armar_app(Pieza::Scummvm, "ScummVM.app", nueva).await?;
        vale(Pieza::Scummvm, &app).await?;
        Ok(app.join("Contents/MacOS/scummvm"))
    }

    /// Comprueba que una app está entera y arranca.
    ///
    /// # Errors
    /// Si no.
    pub async fn comprobar_app(&self, pieza: Pieza, app: &Path) -> Result<()> {
        vale(pieza, app).await
    }

    /// Vuelve a la app de antes.
    ///
    /// # Errors
    /// Si está abierta, no hay ninguna guardada o el disco no deja.
    pub async fn volver_app(&self, pieza: Pieza, app: &Path) -> Result<String> {
        let _turno = self.cuidado.turno.lock().await;
        if usada(app).await {
            return Err(en_uso_ahora(pieza));
        }
        Ok(self.estante.volver(pieza, app)?)
    }
}
