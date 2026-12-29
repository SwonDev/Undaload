use undaload_piezas::Parte;

use super::*;

/// La instalación acaba con la revisión de macOS: es su último trozo.
fn en_revision(cuanto: f32) -> EstadoComponente {
    EstadoComponente::Preparando {
        que: "esperando a que macOS lo revise".to_string(),
        progreso: 0.9 + 0.1 * cuanto,
    }
}

/// El servidor ha pedido que no se le llame en un rato: volver a probar antes no sirve, y lo alarga.
#[derive(Debug)]
struct Pausa {
    queda: Duration,
    dicho: String,
}

impl Pausa {
    fn nueva(firmas: &Firmas, hasta: u64) -> Self {
        Self {
            // Un minuto más, que los relojes no van iguales.
            queda: Duration::from_secs(hasta.saturating_sub(ahora_unix()) + 60),
            dicho: firmas.dicho_en_espera(hasta),
        }
    }
}

impl std::fmt::Display for Pausa {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.dicho)
    }
}

impl std::error::Error for Pausa {}

/// Por qué no se ha podido arreglar una pieza.
enum SinArreglo {
    /// No ha llegado: sin red, sin sitio, o el servidor no contesta. Se prueba pronto.
    NoLlega(Box<dyn std::error::Error + Send + Sync>),
    /// Está puesta y no va. Probar enseguida daría lo mismo.
    NoVa(Box<dyn std::error::Error + Send + Sync>),
}

impl GestorComponentes {
    /// Instala el componente exclusivamente dentro de la carpeta propia de Undaload.
    pub async fn instalar(
        &self,
        componente: Componente,
        avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
    ) -> Result<InfoComponente> {
        let info = self.traer(componente, avisar).await?;
        if !info.del_sistema
            && let Some(pieza) = Self::pieza_de(componente)
        {
            self.apuntar_instalada(pieza);
        }
        Ok(info)
    }

    /// Recuerda qué versión se acaba de instalar.
    pub(super) fn apuntar_instalada(&self, pieza: Pieza) {
        let hecho = self
            .elegida(pieza)
            .map(|e| self.estante.apuntar(pieza, &e.version, &e.huella()));
        if let Some(Err(e)) = hecho {
            undaload_sistema::diario::anotar("piezas", e);
        }
    }

    async fn traer(
        &self,
        componente: Componente,
        avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
    ) -> Result<InfoComponente> {
        self.marcar(
            componente,
            EstadoComponente::Preparando {
                que: format!("instalando {}", componente.nombre()),
                progreso: 0.05,
            },
            avisar,
        );
        match componente {
            Componente::Amule => {
                let carpeta = self.carpeta_amule();
                let paquete = self
                    .elegida(Pieza::Amule)
                    .and_then(|e| e.partes.into_iter().next())
                    .unwrap_or_else(amuled::dmg_de_fabrica);
                let (amuled, amuleapi) = amuled::asegurar_binarios_amule(
                    &carpeta,
                    self.solo_carpeta,
                    &paquete,
                    &self.salida,
                    |av| {
                        let (que, progreso) = match av {
                            AvanceAmule::Buscando => ("buscando aMule".to_string(), 0.05),
                            AvanceAmule::Descargando { hechos, total } => (
                                "descargando aMule".to_string(),
                                if total > 0 {
                                    hechos as f32 / total as f32 * 0.75
                                } else {
                                    0.1
                                },
                            ),
                            AvanceAmule::Comprobando => {
                                ("comprobando lo descargado".to_string(), 0.8)
                            }
                            AvanceAmule::Instalando => ("instalando aMule".to_string(), 0.9),
                            AvanceAmule::Preparando => ("configurando aMule".to_string(), 0.95),
                            AvanceAmule::Arrancando => ("arrancando aMule".to_string(), 0.98),
                            AvanceAmule::Listo => ("aMule listo".to_string(), 1.0),
                        };
                        self.marcar(
                            Componente::Amule,
                            EstadoComponente::Preparando { que, progreso },
                            avisar,
                        );
                    },
                )
                .await?;
                let del_sistema = !amuled.starts_with(&carpeta);
                Ok(InfoComponente {
                    componente: Componente::Amule,
                    ruta: amuled,
                    ruta_aux: Some(amuleapi),
                    del_sistema,
                    version: None,
                })
            }
            Componente::Antivirus => self.instalar_clamav(avisar).await,
            Componente::Firmas => self.instalar_o_actualizar_firmas(avisar).await,
            Componente::Reproductor => self.instalar_mpv(avisar).await,
            Componente::Extractor => {
                let artefacto = self.artefacto(componente, artefacto_ytdlp_oficial);
                let version = self
                    .elegida(Pieza::YtDlp)
                    .map_or_else(|| YTDLP_VERSION.to_owned(), |e| e.version);
                self.instalar_ytdlp(&version, &artefacto, avisar).await
            }
            Componente::Javascript => {
                let artefacto =
                    self.artefacto(componente, || seleccionar_deno(self.sistema_actual()));
                let dir = self.carpeta_javascript();
                self.instalar_binario(componente, &artefacto, &dir, "deno", avisar)
                    .await
            }
            Componente::Conversor => {
                let artefacto =
                    self.artefacto(componente, || seleccionar_ffmpeg(self.sistema_actual()));
                let dir = self.carpeta_conversor();
                self.instalar_binario(componente, &artefacto, &dir, "ffmpeg", avisar)
                    .await
            }
            Componente::Medidor => {
                let artefacto =
                    self.artefacto(componente, || seleccionar_ffprobe(self.sistema_actual()));
                let dir = self.carpeta_conversor();
                self.instalar_binario(componente, &artefacto, &dir, "ffprobe", avisar)
                    .await
            }
            Componente::Galerias => self.instalar_galerias(avisar).await,
            Componente::Manos => self.instalar_manos(avisar).await,
            Componente::Ojos => self.instalar_ojos(avisar).await,
            Componente::Apuntes => self.instalar_apuntes(avisar).await,
            Componente::I2p => self.instalar_i2pd(avisar).await,
        }
    }

    /// Genera o corrige la configuración propia del componente dentro de la carpeta de la app.
    pub async fn configurar(&self, componente: Componente) -> Result<()> {
        match componente {
            Componente::Amule => {
                tokio::fs::create_dir_all(self.carpeta_amule().join("config")).await?;
                Ok(())
            }
            Componente::Antivirus => {
                let dir = self.carpeta_antivirus();
                tokio::fs::create_dir_all(dir.join("etc")).await?;
                let conf = dir.join("etc").join("freshclam.conf");
                let certs = dir.join("etc").join("certs");
                let mut contenido = format!(
                    "DatabaseDirectory {}\nDatabaseMirror database.clamav.net\n",
                    self.carpeta_firmas().display()
                );
                if certs.is_dir() {
                    contenido.push_str(&format!("CVDCertsDirectory {}\n", certs.display()));
                }
                tokio::fs::write(&conf, contenido).await?;
                // Las bibliotecas dinámicas de ClamAV se cargan vía DYLD_LIBRARY_PATH /
                // DYLD_FALLBACK_LIBRARY_PATH al ejecutar `clamscan`/`freshclam`, conservando la
                // firma original de Cisco-Talos sin tocar el Mach-O ni usar herramientas Xcode/CLT.
                Ok(())
            }
            Componente::Firmas => {
                let dir = self.carpeta_firmas();
                tokio::fs::create_dir_all(&dir).await?;
                let conf = dir.join("freshclam.conf");
                let certs = self.carpeta_antivirus().join("etc").join("certs");
                let mut contenido = format!(
                    "DatabaseDirectory {}\nDatabaseMirror database.clamav.net\nUpdateLogFile {}\nMaxAttempts 2\n",
                    dir.display(),
                    dir.join("freshclam.log").display()
                );
                if certs.is_dir() {
                    contenido.push_str(&format!("CVDCertsDirectory {}\n", certs.display()));
                }
                tokio::fs::write(&conf, contenido).await?;
                Ok(())
            }
            Componente::Reproductor => {
                let dir = self.carpeta_reproductor();
                tokio::fs::create_dir_all(&dir).await?;
                Ok(())
            }
            // Se les pasa todo por argumentos en cada uso.
            Componente::Extractor
            | Componente::Javascript
            | Componente::Conversor
            | Componente::Medidor
            | Componente::Galerias
            | Componente::Manos
            | Componente::Ojos
            | Componente::Apuntes
            | Componente::I2p => Ok(()),
        }
    }

    /// Comprueba que el componente **funciona de verdad** (ejecuta su binario o valida su base).
    pub async fn comprobar(&self, componente: Componente) -> Result<()> {
        self.comprobar_y_contar(componente, None).await
    }

    /// Como [`Self::comprobar`]. Si macOS tiene que revisarlo por primera vez, dice cuánto lleva: quien
    /// lo pide marca después cómo ha quedado.
    async fn comprobar_y_contar(
        &self,
        componente: Componente,
        avisar: Option<&(dyn Fn(Componente, EstadoComponente) + Send + Sync)>,
    ) -> Result<()> {
        let revisando = |cuanto: f32| {
            if let Some(avisar) = avisar {
                self.marcar(componente, en_revision(cuanto), avisar);
            }
        };
        match componente {
            Componente::Amule => {
                let info = self
                    .detectar_amule()
                    .ok_or("aMule no está instalado ni disponible en el sistema")?;
                // `amuled --version` sale con código 255 tras imprimir la versión en macOS.
                let salida = ejecutar_version_tolerante(&info.ruta, &["--version"]).await?;
                if !salida.contains("aMule") && !salida.contains("3.") {
                    return Err(format!("salida inesperada de amuled --version: {salida}").into());
                }
                if let Some(ref api) = info.ruta_aux
                    && !api.is_file()
                {
                    return Err("a aMule le falta una pieza".into());
                }
                Ok(())
            }
            Componente::Antivirus => {
                let info = self
                    .detectar_antivirus()
                    .ok_or("ClamAV no está instalado ni disponible en el sistema")?;
                let salida = ejecutar_version(&info.ruta, &["--version"]).await?;
                if !salida.to_ascii_lowercase().contains("clamav") {
                    return Err(format!("salida inesperada de clamscan --version: {salida}").into());
                }
                if let Some(ref fresh) = info.ruta_aux {
                    let s_fresh = if info.del_sistema {
                        ejecutar_version(fresh, &["--version"]).await?
                    } else {
                        let conf = self.carpeta_antivirus().join("etc").join("freshclam.conf");
                        let conf_arg = format!("--config-file={}", conf.display());
                        ejecutar_version(fresh, &[&conf_arg, "--version"]).await?
                    };
                    if !s_fresh.to_ascii_lowercase().contains("clamav") {
                        return Err(
                            format!("salida inesperada de freshclam --version: {s_fresh}").into(),
                        );
                    }
                } else {
                    return Err(
                        "al antivirus instalado le falta una parte: vuelve a instalarlo".into(),
                    );
                }
                Ok(())
            }
            Componente::Firmas => {
                let av = self
                    .detectar_antivirus()
                    .ok_or("hace falta el antivirus para comprobar su lista de virus")?;
                let dir = self.carpeta_firmas();
                let gest = Firmas::con_binarios(&dir, Some(av.ruta.clone()), av.ruta_aux.clone());
                if !gest.tiene_base() {
                    return Err("aún no está la lista de virus".into());
                }
                if gest.necesita_actualizacion() {
                    return Err("la lista de virus tiene más de un día".into());
                }
                let huella = gest.huella_de_la_prueba();
                if huella.as_deref().is_some_and(|h| gest.ya_probada(h)) {
                    return Ok(());
                }
                // Prueba real: escanea un archivo inocuo con la base propia.
                let mesa = muestras::Mesa::nueva()?;
                tokio::fs::write(mesa.0.join("prueba.txt"), b"undaload-salud").await?;
                let mut argumentos = vec![
                    "--no-summary".to_owned(),
                    format!("--database={}", dir.display()),
                ];
                let certs = self.carpeta_antivirus().join("etc").join("certs");
                if certs.is_dir() {
                    argumentos.push(format!("--cvdcertsdir={}", certs.display()));
                }
                argumentos.push("prueba.txt".to_owned());
                let lee: Vec<&Path> = std::iter::once(dir.as_path())
                    .chain(certs.is_dir().then_some(certs.as_path()))
                    .collect();
                let salida = muestras::encerrado(&av.ruta, &mesa.0, &lee, argumentos).await?;
                if salida.status.code() != Some(0) {
                    let err = String::from_utf8_lossy(&salida.stderr);
                    return Err(crate::fallos::ajeno(
                        "El antivirus no ha podido usar su lista de virus",
                        err,
                    ));
                }
                if let Some(huella) = huella {
                    gest.dar_por_probada(&huella);
                }
                Ok(())
            }
            Componente::Reproductor => {
                let info = self
                    .detectar_reproductor()
                    .ok_or("mpv no está instalado ni disponible en el sistema")?;
                let salida = ejecutar_version(&info.ruta, &["--version"]).await?;
                if !salida.to_ascii_lowercase().contains("mpv") {
                    return Err(format!("salida inesperada de mpv --version: {salida}").into());
                }
                // La copia que se ve dentro de la ventana sale de este mismo mpv, sin red. Si no se
                // puede hacer, el reproductor sigue valiendo: se abre en su propia ventana.
                if !info.del_sistema {
                    // Y revisada antes de darlo por listo: si no, esperaría quien pulse «Ver» el primero.
                    let _ = self.renovar_incrustado(&revisando).await;
                }
                Ok(())
            }
            Componente::Extractor => {
                let info = self
                    .detectar_extractor()
                    .ok_or("yt-dlp no está instalado")?;
                if let Some(carpeta) = info.ruta.parent() {
                    self.revision_ytdlp.esperar(carpeta, &revisando).await?;
                }
                let salida = version_ytdlp(&info.ruta).await?;
                if info.version.as_deref() != Some(salida.as_str()) {
                    return Err(format!("yt-dlp dice ser la versión {salida}").into());
                }
                Ok(())
            }
            Componente::Galerias => self.comprobar_galerias().await,
            Componente::Manos => self.comprobar_manos().await,
            Componente::Ojos => self.probar(Pieza::BloodBrowser).await,
            Componente::Apuntes => self.probar(Pieza::Engram).await,
            Componente::I2p => self.probar(Pieza::I2pd).await,
            Componente::Javascript | Componente::Conversor | Componente::Medidor => {
                let info = self
                    .detectar(componente)
                    .ok_or_else(|| format!("falta {}", componente.nombre()))?;
                let (argumento, esperado) = match componente {
                    Componente::Javascript => ("--version", "deno"),
                    Componente::Medidor => ("-version", "ffprobe version"),
                    _ => ("-version", "ffmpeg version"),
                };
                let salida = ejecutar_version(&info.ruta, &[argumento]).await?;
                if !salida.contains(esperado) {
                    return Err(format!(
                        "salida inesperada de {}: {}",
                        componente.nombre(),
                        salida.trim()
                    )
                    .into());
                }
                Ok(())
            }
        }
    }

    /// Actualiza el componente (para firmas lanza `freshclam`; para el resto reinstala si falta
    /// o falla la comprobación).
    pub async fn actualizar(
        &self,
        componente: Componente,
        avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
    ) -> Result<()> {
        if componente == Componente::Firmas {
            self.instalar_o_actualizar_firmas(avisar).await?;
            return self.comprobar(Componente::Firmas).await;
        }
        if self
            .comprobar_y_contar(componente, Some(avisar))
            .await
            .is_ok()
        {
            self.limpiar_copias_rotas(componente);
            self.marcar(componente, EstadoComponente::Listo, avisar);
            return Ok(());
        }
        self.instalar(componente, avisar).await?;
        self.configurar(componente).await?;
        self.comprobar_y_contar(componente, Some(avisar)).await?;
        self.limpiar_fallos(componente);
        self.limpiar_copias_rotas(componente);
        self.marcar(componente, EstadoComponente::Listo, avisar);
        Ok(())
    }

    /// Comprueba el componente; intenta reconfigurar y, si sigue roto, lo reinstala desde cero. Si no lo
    /// consigue, queda apuntado con su motivo y cuándo se volverá a intentar.
    pub async fn reparar(
        &self,
        componente: Componente,
        avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
    ) -> Result<()> {
        let (error, no_va) = match self.intentar_reparar(componente, avisar).await {
            Ok(()) => return Ok(()),
            Err(SinArreglo::NoLlega(error)) => (error, false),
            Err(SinArreglo::NoVa(error)) => (error, true),
        };
        let reintento_en = match error.downcast_ref::<Pausa>() {
            Some(pausa) => pausa.queda,
            None if no_va => self.ha_tropezado(componente),
            None => self.registrar_fallo(componente),
        };
        self.marcar(
            componente,
            EstadoComponente::Fallo {
                motivo: crate::fallos::frase(error.as_ref()),
                reintento_en,
            },
            avisar,
        );
        Err(error)
    }

    async fn intentar_reparar(
        &self,
        componente: Componente,
        avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
    ) -> std::result::Result<(), SinArreglo> {
        for ya_configurado in [false, true] {
            let Err(error) = self.comprobar_y_contar(componente, Some(avisar)).await else {
                self.limpiar_fallos(componente);
                self.limpiar_copias_rotas(componente);
                self.marcar(componente, EstadoComponente::Listo, avisar);
                return Ok(());
            };
            // No se sabe si está bien o mal: ni se da por rota ni se descarga otra vez.
            if NoArranca::es(error.as_ref()) {
                return Err(SinArreglo::NoVa(error));
            }
            if ya_configurado && self.es_la_rehecha(componente) {
                return Err(SinArreglo::NoVa(error));
            }
            if !ya_configurado {
                let _ = self.configurar(componente).await;
            }
        }
        self.rehacer_o_por_que(componente, avisar).await
    }

    /// Aparta lo que hay y lo instala desde cero. Si no se puede, sirve la versión que se guardó al cambiar.
    pub(super) async fn rehacer(
        &self,
        componente: Componente,
        avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
    ) -> Result<()> {
        match self.rehacer_o_por_que(componente, avisar).await {
            Ok(()) => Ok(()),
            Err(SinArreglo::NoLlega(e) | SinArreglo::NoVa(e)) => Err(e),
        }
    }

    async fn rehacer_o_por_que(
        &self,
        componente: Componente,
        avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
    ) -> std::result::Result<(), SinArreglo> {
        // Solo se aparta si había un componente local realmente instalado: así no quedan `.rota-*` vacíos.
        let subcarpeta = match componente {
            // Lo demás de su carpeta es quién es la persona en la red y lo que tiene a medio bajar.
            Componente::Amule => self.sitio(Pieza::Amule),
            Componente::Antivirus => self.carpeta_antivirus(),
            Componente::Firmas => self.carpeta_firmas(),
            Componente::Reproductor => self.carpeta_reproductor(),
            // Solo la versión que falla: la de antes está al lado.
            Componente::Extractor => self
                .carpeta_extractor()
                .join(self.version_extractor().unwrap_or_default()),
            Componente::Javascript => self.carpeta_javascript(),
            Componente::Conversor => self.carpeta_conversor(),
            // Comparte carpeta: se cambia el archivo y nada más.
            Componente::Medidor => self.carpeta_conversor().join("ffprobe"),
            Componente::Galerias => self.sitio(Pieza::GalleryDl),
            Componente::Manos => self.carpeta_manos(),
            Componente::Ojos => self.carpeta_ojos(),
            Componente::Apuntes => self.carpeta_apuntes(),
            Componente::I2p => self.carpeta_i2pd(),
        };
        let instalado_local = self
            .detectar(componente)
            .is_some_and(|info| !info.del_sistema);
        // Las manos guardan cada versión en su carpeta: apartarla entera se llevaría la que aún va.
        let se_aparta = !matches!(
            componente,
            Componente::Firmas | Componente::Medidor | Componente::Manos
        );
        let comparte = matches!(
            componente,
            Componente::Amule | Componente::Extractor | Componente::Galerias
        );
        let mut apartada = None;
        if se_aparta && comparte && instalado_local {
            // No funciona y se vuelve a bajar: guardarla no sirve de nada.
            let _ = tokio::fs::remove_dir_all(&subcarpeta).await;
        } else if se_aparta && instalado_local && subcarpeta.exists() {
            let respaldo = subcarpeta.with_extension(format!("rota-{}", ahora_unix()));
            if tokio::fs::rename(&subcarpeta, &respaldo).await.is_ok() {
                // Lo que ya estuviera a medio descargar sigue por donde iba.
                let _ = tokio::fs::create_dir_all(&subcarpeta).await;
                pasar_lo_descargado(&respaldo, &subcarpeta);
                apartada = Some(respaldo);
            }
        }
        let traida = self.instalar(componente, avisar).await;
        if let Some(rota) = apartada {
            if traida.is_ok() {
                let _ = tokio::fs::remove_dir_all(&rota).await;
            } else {
                // Sin otra que poner, vuelve a su sitio: nunca queda una guardada aparte.
                pasar_lo_descargado(&subcarpeta, &rota);
                let _ = tokio::fs::remove_dir_all(&subcarpeta).await;
                let _ = tokio::fs::rename(&rota, &subcarpeta).await;
            }
        }
        if let Err(e) = traida {
            if self.reponer_la_anterior(componente).await {
                self.limpiar_fallos(componente);
                self.marcar(componente, EstadoComponente::Listo, avisar);
                return Ok(());
            }
            return Err(SinArreglo::NoLlega(e));
        }
        self.configurar(componente)
            .await
            .map_err(SinArreglo::NoLlega)?;
        let mut comprobado = self.comprobar_y_contar(componente, Some(avisar)).await;
        if let Err(e) = &comprobado
            && componente == Componente::Firmas
            && !NoArranca::es(e.as_ref())
            && self.comprobar(Componente::Antivirus).await.is_ok()
        {
            // El antivirus va y sus firmas están al día, pero no las puede leer: están dañadas.
            self.rehacer_firmas(avisar)
                .await
                .map_err(SinArreglo::NoLlega)?;
            comprobado = self.comprobar_y_contar(componente, Some(avisar)).await;
        }
        if let Err(e) = comprobado {
            // Recién puesta, con su huella comprobada, y no va: descargarla otra vez daría lo mismo.
            self.apuntar_rehecha(componente);
            return Err(SinArreglo::NoVa(e));
        }
        self.limpiar_fallos(componente);
        self.limpiar_copias_rotas(componente);
        self.marcar(componente, EstadoComponente::Listo, avisar);
        Ok(())
    }

    /// Prepara todos los componentes que falten, uno detrás de otro y con prioridad baja.
    ///
    /// Respeta poca batería y red de uso medido dejando los componentes en
    /// [`EstadoComponente::Esperando`]. Nunca bloquea búsquedas ni descargas si se lanza en
    /// una tarea de Tokio en segundo plano.
    pub async fn preparar_todo(
        &self,
        avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
    ) {
        let _unico = self.sem_preparacion.lock().await;
        if let Some(por_que) = self.motivo_de_espera() {
            for comp in Componente::TODOS {
                if self.comprobar(comp).await.is_ok() {
                    self.marcar(comp, EstadoComponente::Listo, avisar);
                } else if !self.sobra(comp) {
                    self.marcar(
                        comp,
                        EstadoComponente::Esperando {
                            por_que: por_que.clone(),
                        },
                        avisar,
                    );
                }
            }
            return;
        }

        for comp in Componente::TODOS {
            let Err(fallo) = self.comprobar_y_contar(comp, Some(avisar)).await else {
                self.limpiar_fallos(comp);
                self.marcar(comp, EstadoComponente::Listo, avisar);
                if comp == Componente::Antivirus {
                    self.completar_antivirus().await;
                }
                continue;
            };
            if self.sobra(comp) {
                continue;
            }
            if let Some(motivo) = self.incompatible(comp) {
                self.marcar(comp, EstadoComponente::NoCompatible { motivo }, avisar);
                continue;
            }
            // Lo que falla es el antivirus, y ya está dicho: su lista no tiene nada que arreglar.
            if comp == Componente::Firmas && self.detectar_antivirus().is_none() {
                let por_que = super::vigilar::AL_ANTIVIRUS.to_owned();
                self.marcar(comp, EstadoComponente::Esperando { por_que }, avisar);
                continue;
            }
            // Ya se intentó, quizá con la app abierta otra vez: hasta que le toque, basta con haber mirado si ya va.
            if let Some(queda) = self.espera_su_turno(comp) {
                self.marcar(
                    comp,
                    EstadoComponente::Fallo {
                        motivo: crate::fallos::frase(fallo.as_ref()),
                        reintento_en: queda,
                    },
                    avisar,
                );
                continue;
            }
            // Si no se puede, queda apuntado y se sigue con los demás.
            if self.reparar(comp, avisar).await.is_ok() && comp == Componente::Antivirus {
                self.completar_antivirus().await;
            }
        }
    }

    /// Trae lo que falte de [`Componente::DE_FONDO`], de uno en uno: lo que se pida mientras se cuela en medio. Lo que ya
    /// está se comprueba al usarlo. Dice si queda algo por traer.
    pub(super) async fn adelantar(
        &self,
        avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
    ) -> bool {
        let mut falta = false;
        for componente in Componente::DE_FONDO {
            if self.sobra(componente) || self.incompatible(componente).is_some() {
                continue;
            }
            if self.detectar(componente).is_some() {
                avisar(componente, EstadoComponente::Listo);
                continue;
            }
            // Está puesta y no va: descargarla otra vez ahora daría lo mismo.
            if self.espera_su_turno(componente).is_some() {
                continue;
            }
            let justo = crate::salud::espacio_libre_bytes(&self.carpeta);
            if self.motivo_de_espera().is_some() || justo.is_some_and(|l| l < LIBRE_DE_FONDO) {
                return true;
            }
            falta |= self.asegurar(&[componente], avisar).await.is_err();
        }
        falta
    }

    /// Vuelve Internet, o se cambia a otra red: lo que se quedó a medias sigue ya, sin esperar a su hora.
    pub fn ha_vuelto_la_red(&self) {
        self.vueltas_de_la_red
            .send_modify(|n| *n = n.wrapping_add(1));
    }

    /// Cambia cada vez que vuelve Internet: para quien trae algo por su cuenta y no quiere esperar a su hora.
    #[must_use]
    pub fn vueltas_de_la_red(&self) -> tokio::sync::watch::Receiver<u64> {
        self.vueltas_de_la_red.subscribe()
    }

    /// Espera a la próxima vuelta: a su hora o, si queda algo por traer, a que vuelva Internet.
    pub(super) async fn hasta_que_toque(
        &self,
        falta: bool,
        red: &mut tokio::sync::watch::Receiver<u64>,
    ) {
        let mut espera = espera_siguiente(&self.estados());
        if falta {
            espera = espera.min(REINTENTO_MAX);
        }
        let hora = tokio::time::sleep(espera);
        tokio::pin!(hora);
        loop {
            tokio::select! {
                () = &mut hora => return,
                _ = red.changed() => {}
            }
            let a_medias = Componente::TODOS.into_iter().any(|c| {
                let estado = self.estado(c);
                !self.sobra(c)
                    && matches!(
                        estado,
                        EstadoComponente::Fallo { .. } | EstadoComponente::Esperando { .. }
                    )
            });
            if falta || a_medias {
                // Con otra red se empieza a contar de nuevo.
                self.fallos
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clear();
                return;
            }
        }
    }

    /// Lanza la comprobación inicial y otra cada 24 h en segundo plano.
    #[must_use]
    pub fn iniciar_vigilancia_diaria(
        &self,
        avisar: impl Fn(Componente, EstadoComponente) + Send + Sync + 'static,
    ) -> tokio::task::JoinHandle<()> {
        let gestor = self.clone();
        let avisar = Arc::new(avisar);
        gestor.vigia.avisar_a(avisar.clone());
        tokio::spawn(async move {
            // Las que dejaban guardadas las versiones de antes, de 62 MB cada una.
            let suyo = gestor.clone();
            let limpiar = move || suyo.limpiar_copias_rotas(Componente::Antivirus);
            let _ = tokio::task::spawn_blocking(limpiar).await;
            let mut red = gestor.vueltas_de_la_red();
            loop {
                gestor.preparar_todo(&*avisar).await;
                let falta = gestor.adelantar(&*avisar).await;
                gestor.hasta_que_toque(falta, &mut red).await;
            }
        })
    }

    /// Deja listo el conversor, instalándolo si falta, y dice dónde está.
    ///
    /// # Errors
    /// Si no se puede bajar, comprobar o ejecutar.
    pub async fn asegurar_conversor(
        &self,
        avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
    ) -> Result<PathBuf> {
        self.asegurar(&[Componente::Conversor], avisar).await?;
        self.detectar(Componente::Conversor)
            .map(|info| info.ruta)
            .ok_or_else(|| "falta ffmpeg".into())
    }

    /// Instala o repara lo que falte de `cuales`. De uno en uno: si dos coinciden, el segundo espera
    /// a que termine la instalación del primero.
    pub(super) async fn asegurar(
        &self,
        cuales: &[Componente],
        avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
    ) -> Result<()> {
        self.mirar_pronto();
        let _unico = self.video.lock().await;
        for &componente in cuales {
            // Una vez comprobado en esta sesión basta con que siga en su sitio.
            if self.estado(componente) == EstadoComponente::Listo
                && self.detectar(componente).is_some()
            {
                continue;
            }
            if let Some(motivo) = self.incompatible(componente) {
                self.marcar(
                    componente,
                    EstadoComponente::NoCompatible {
                        motivo: motivo.clone(),
                    },
                    avisar,
                );
                return Err(motivo.into());
            }
            if let Err(error) = self.reparar(componente, avisar).await {
                let motivo = crate::fallos::frase(error.as_ref());
                return Err(
                    format!("no se pudo preparar {}: {motivo}", componente.nombre()).into(),
                );
            }
        }
        Ok(())
    }

    /// Deja listo lo necesario para bajar vídeos, instalando o reparando lo que falte.
    ///
    /// No se instalan hasta que se pide un vídeo; ffmpeg, también al enviar algo a la tele.
    ///
    /// # Errors
    /// Si algún componente no se puede bajar, comprobar o ejecutar.
    pub async fn asegurar_video(
        &self,
        avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
    ) -> Result<HerramientasVideo> {
        self.asegurar(&Componente::VIDEO, avisar).await?;
        let ruta = |componente| {
            self.detectar(componente)
                .map(|info| info.ruta)
                .ok_or_else(|| format!("falta {}", Componente::nombre(componente)))
        };
        Ok(HerramientasVideo {
            ytdlp: ruta(Componente::Extractor)?,
            deno: ruta(Componente::Javascript)?,
            ffmpeg: ruta(Componente::Conversor)?,
            ffprobe: ruta(Componente::Medidor)?,
        })
    }

    /// Versión de yt-dlp en uso.
    #[must_use]
    pub fn version_extractor(&self) -> Option<String> {
        self.detectar_extractor().and_then(|info| info.version)
    }

    /// Cambia yt-dlp por la última versión estable, si hay una más nueva que `fallida`.
    ///
    /// Se llama cuando una extracción falla porque la página ha cambiado. Solo acepta un paquete cuya
    /// huella figure en el `SHA2-256SUMS` de esa versión, firmado con la clave de yt-dlp, y que al
    /// ejecutarse diga ser esa versión. La anterior se conserva. Devuelve `true` si ahora se usa una
    /// versión distinta de `fallida`.
    ///
    /// # Errors
    /// Si no se puede consultar, bajar o comprobar la versión nueva; la actual sigue en uso.
    pub async fn renovar_extractor(
        &self,
        fallida: &str,
        avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
    ) -> Result<bool> {
        let mut consultada = self.video.lock().await;
        // Otro vídeo puede haberla cambiado mientras este esperaba.
        if self.version_extractor().is_some_and(|v| v != fallida) {
            return Ok(true);
        }
        if consultada.is_some_and(|cuando| cuando.elapsed() < YTDLP_ENTRE_CONSULTAS) {
            return Ok(false);
        }

        let publicada = self.publicada_por_su_autor(fallida).await?;
        *consultada = Some(Instant::now());
        let Some(nueva) = publicada else {
            return Ok(false);
        };
        let [parte] = nueva.partes.as_slice() else {
            return Ok(false);
        };
        let artefacto = ArtefactoOficial {
            nombre: YTDLP_PAQUETE.to_string(),
            url: parte.url.clone(),
            bytes: parte.bytes,
            sha256: parte.sha256.clone(),
            ..artefacto_ytdlp_oficial()
        };
        let hecho = self
            .instalar_ytdlp(&nueva.version, &artefacto, avisar)
            .await;
        // Si la nueva no vale, la anterior sigue en su sitio y funcionando.
        self.marcar(Componente::Extractor, EstadoComponente::Listo, avisar);
        hecho?;
        self.estante
            .apuntar_cambio(Pieza::YtDlp, &nueva.version, &nueva.huella())?;
        Ok(true)
    }

    /// La última que ha publicado el autor de yt-dlp, si es posterior a `actual`, vale aquí y la firma él.
    pub(super) async fn publicada_por_su_autor(&self, actual: &str) -> Result<Option<Entrega>> {
        let base = &self.publicaciones_ytdlp;
        let http = cliente_publicaciones(base, &self.salida)?;
        let Some(ultima) = ultima_version_ytdlp(&http, base).await? else {
            return Err("no se pudo saber cuál es la última versión de yt-dlp".into());
        };
        if !es_version_mayor(&ultima, actual) || self.estante.no_vale(Pieza::YtDlp, &ultima) {
            return Ok(None);
        }
        let de_la_ultima = async |archivo: &str| {
            let url = format!("{base}/download/{ultima}/{archivo}");
            descargar_corto(&http, &url, YTDLP_MAX_HUELLAS).await
        };
        let sumas = de_la_ultima("SHA2-256SUMS").await?;
        let firma = de_la_ultima("SHA2-256SUMS.sig").await?;
        firma_pgp::verificar_ytdlp(&sumas, &firma)?;
        let sha256 = huella_en_sumas(&String::from_utf8_lossy(&sumas), YTDLP_PAQUETE)
            .ok_or("la publicación de yt-dlp no trae el paquete para macOS")?;
        Ok(Some(Entrega {
            procesador: None,
            macos: None,
            partes: vec![Parte {
                url: format!("{base}/download/{ultima}/{YTDLP_PAQUETE}"),
                // El tamaño no se publica; la huella firmada ya fija el contenido.
                bytes: 0,
                sha256,
            }],
            version: ultima,
        }))
    }

    /// Desde ahora se usa esa versión de yt-dlp, que ya está en su carpeta.
    pub(super) async fn usar_ytdlp(&self, version: &str) -> Result<()> {
        let dir = self.carpeta_extractor();
        let nuevo = dir.join("actual.tmp");
        tokio::fs::write(&nuevo, version).await?;
        tokio::fs::rename(&nuevo, dir.join(YTDLP_PUNTERO)).await?;
        Ok(())
    }

    /// Baja un `.zip`, comprueba su huella y lo extrae en una carpeta temporal dentro de `dir`.
    pub(super) async fn bajar_y_extraer(
        &self,
        componente: Componente,
        artefacto: &ArtefactoOficial,
        dir: &Path,
        avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
    ) -> Result<PathBuf> {
        tokio::fs::create_dir_all(dir).await?;
        limpiar_restos_en(dir, &artefacto.nombre);
        let zip = dir.join(&artefacto.nombre);
        descargar_con_sha256(artefacto, &zip, componente, self, avisar).await?;
        self.marcar(
            componente,
            EstadoComponente::Preparando {
                que: format!("instalando {}", componente.nombre()),
                progreso: 0.9,
            },
            avisar,
        );
        let extraido = dir.join("extraido-tmp");
        let _ = tokio::fs::remove_dir_all(&extraido).await;
        tokio::fs::create_dir_all(&extraido).await?;
        let salida = Command::new("/usr/bin/ditto")
            .args(["-x", "-k"])
            .arg(&zip)
            .arg(&extraido)
            .kill_on_drop(true)
            .output()
            .await?;
        if !salida.status.success() {
            // El paquete se queda: ya se ha visto que es el bueno, y así no hay que bajarlo otra vez.
            let _ = tokio::fs::remove_dir_all(&extraido).await;
            return Err(crate::fallos::al_sacar(
                &format!("No se pudo descomprimir {}", componente.nombre()),
                &salida.stderr,
                &zip,
            ));
        }
        let _ = tokio::fs::remove_file(&zip).await;
        Ok(extraido)
    }

    /// Instala un componente que es un solo ejecutable dentro de un `.zip`.
    pub(super) async fn instalar_binario(
        &self,
        componente: Componente,
        artefacto: &ArtefactoOficial,
        dir: &Path,
        nombre: &str,
        avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
    ) -> Result<InfoComponente> {
        let extraido = self
            .bajar_y_extraer(componente, artefacto, dir, avisar)
            .await?;
        let destino = dir.join(nombre);
        let puesto = async {
            let origen = extraido.join(nombre);
            if !origen.is_file() {
                return Err(format!("el archivo descargado no contiene {nombre}").into());
            }
            // Lo oficial va firmado por su autor; en pruebas se sirve otra cosa desde este equipo.
            let equipo = match componente {
                Componente::Javascript => Pieza::Deno.equipo(),
                Componente::Conversor | Componente::Medidor => Pieza::Ffmpeg.equipo(),
                _ => None,
            };
            if let Some(equipo) = equipo.filter(|_| artefacto.url.starts_with("https://")) {
                verificar_equipo(&origen, equipo).await?;
            }
            asegurar_ejecutable(&origen)?;
            tokio::fs::rename(&origen, &destino).await?;
            Result::Ok(())
        }
        .await;
        let _ = tokio::fs::remove_dir_all(&extraido).await;
        puesto?;
        detectar_propio(componente, destino)
            .ok_or_else(|| format!("no se pudo instalar {nombre}").into())
    }

    /// Instala una versión de yt-dlp en su propia carpeta y, si funciona, pasa a usarla.
    pub(super) async fn instalar_ytdlp(
        &self,
        version: &str,
        artefacto: &ArtefactoOficial,
        avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
    ) -> Result<InfoComponente> {
        let dir = self.carpeta_extractor();
        let previa = self.version_extractor();
        let extraido = self
            .bajar_y_extraer(Componente::Extractor, artefacto, &dir, avisar)
            .await?;
        let destino = dir.join(version);
        let puesto = async {
            let binario = extraido.join("yt-dlp_macos");
            if !binario.is_file() {
                return Err("el archivo descargado no contiene yt-dlp".into());
            }
            asegurar_ejecutable(&binario)?;
            let revisando = |cuanto: f32| {
                self.marcar(Componente::Extractor, en_revision(cuanto), avisar);
            };
            self.revision_ytdlp.esperar(&extraido, &revisando).await?;
            // Las huellas firmadas no dicen de qué versión son: una antigua no puede pasar por nueva.
            let real = version_ytdlp(&binario).await?;
            if real != version {
                return Err(format!("se esperaba yt-dlp {version} y es {real}").into());
            }
            let _ = tokio::fs::remove_dir_all(&destino).await;
            tokio::fs::rename(&extraido, &destino).await?;
            self.usar_ytdlp(version).await
        }
        .await;
        let _ = tokio::fs::remove_dir_all(&extraido).await;
        puesto?;
        retirar_versiones(&dir, &[Some(version), previa.as_deref()]);
        self.detectar_extractor()
            .ok_or_else(|| "no se pudo instalar yt-dlp".into())
    }

    pub(super) async fn instalar_clamav(
        &self,
        avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
    ) -> Result<InfoComponente> {
        let artefacto = match seleccionar_clamav(self.sistema_actual()) {
            Ok(de_la_app) => self.artefacto(Componente::Antivirus, || de_la_app),
            // En las pruebas se pone otra cosa en su lugar.
            Err(_) if self.tiene_override(Componente::Antivirus) => {
                self.artefacto(Componente::Antivirus, artefacto_clamav_oficial)
            }
            Err(e) => return Err(e.into()),
        };

        let dir = self.carpeta_antivirus();
        tokio::fs::create_dir_all(&dir).await?;
        limpiar_restos_en(&dir, &artefacto.nombre);
        let destino_pkg = dir.join(&artefacto.nombre);
        descargar_con_sha256(
            &artefacto,
            &destino_pkg,
            Componente::Antivirus,
            self,
            avisar,
        )
        .await?;

        if artefacto.verificar_firma_pkg {
            self.marcar(
                Componente::Antivirus,
                EstadoComponente::Preparando {
                    que: "comprobando quién firma el antivirus".to_string(),
                    progreso: 0.82,
                },
                avisar,
            );
            let equipo = Pieza::Clamav.equipo().unwrap_or_default();
            verificar_firma_pkg(&destino_pkg, equipo).await?;
        }

        self.marcar(
            Componente::Antivirus,
            EstadoComponente::Preparando {
                que: "poniendo el antivirus en su sitio".to_string(),
                progreso: 0.88,
            },
            avisar,
        );
        let expandido = dir.join("pkg-expandido");
        let _ = tokio::fs::remove_dir_all(&expandido).await;
        let salida = Command::new("/usr/sbin/pkgutil")
            .arg("--expand-full")
            .arg(&destino_pkg)
            .arg(&expandido)
            .kill_on_drop(true)
            .output()
            .await?;
        if !salida.status.success() {
            let _ = tokio::fs::remove_dir_all(&expandido).await;
            return Err(crate::fallos::al_sacar(
                "No se pudo descomprimir el antivirus",
                &salida.stderr,
                &destino_pkg,
            ));
        }

        let copia = instalar_payload_clamav(&expandido, &dir).await;
        let _ = tokio::fs::remove_dir_all(&expandido).await;
        let (clamscan, freshclam) = copia?;
        let _ = tokio::fs::remove_file(&destino_pkg).await;

        self.configurar(Componente::Antivirus).await?;
        Ok(InfoComponente {
            componente: Componente::Antivirus,
            ruta: clamscan,
            ruta_aux: Some(freshclam),
            del_sistema: false,
            version: None,
        })
    }

    pub(super) async fn instalar_mpv(
        &self,
        avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
    ) -> Result<InfoComponente> {
        let artefacto = match seleccionar_mpv(self.sistema_actual()) {
            Ok(de_la_app) => self.artefacto(Componente::Reproductor, || de_la_app),
            // En las pruebas se pone otra cosa en su lugar.
            Err(_) if self.tiene_override(Componente::Reproductor) => {
                self.artefacto(Componente::Reproductor, artefacto_mpv_oficial)
            }
            Err(e) => return Err(e.into()),
        };

        let dir = self.carpeta_reproductor();
        tokio::fs::create_dir_all(&dir).await?;
        limpiar_restos_en(&dir, &artefacto.nombre);
        let destino_zip = dir.join(&artefacto.nombre);
        descargar_con_sha256(
            &artefacto,
            &destino_zip,
            Componente::Reproductor,
            self,
            avisar,
        )
        .await?;

        self.marcar(
            Componente::Reproductor,
            EstadoComponente::Preparando {
                que: "poniendo el reproductor en su sitio".to_string(),
                progreso: 0.9,
            },
            avisar,
        );
        let extraido = dir.join("extraido-tmp");
        let _ = tokio::fs::remove_dir_all(&extraido).await;
        tokio::fs::create_dir_all(&extraido).await?;
        let salida = Command::new("/usr/bin/ditto")
            .args(["-x", "-k"])
            .arg(&destino_zip)
            .arg(&extraido)
            .kill_on_drop(true)
            .output()
            .await?;
        if !salida.status.success() {
            let _ = tokio::fs::remove_dir_all(&extraido).await;
            return Err(crate::fallos::al_sacar(
                "No se pudo descomprimir el reproductor",
                &salida.stderr,
                &destino_zip,
            ));
        }

        let res = promover_mpv_extraido(&extraido, &dir).await;
        let _ = tokio::fs::remove_dir_all(&extraido).await;
        let binario = res?;
        let _ = tokio::fs::remove_file(&destino_zip).await;

        Ok(InfoComponente {
            componente: Componente::Reproductor,
            ruta: binario,
            ruta_aux: None,
            del_sistema: false,
            version: None,
        })
    }

    pub(super) async fn instalar_o_actualizar_firmas(
        &self,
        avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
    ) -> Result<InfoComponente> {
        self.detectar_antivirus()
            .ok_or("sin el antivirus no se puede renovar la lista de virus")?;
        let dir = self.carpeta_firmas();
        tokio::fs::create_dir_all(&dir).await?;
        let gest = self.firmas();
        if let Some(hasta) = gest.en_espera() {
            return Err(Pausa::nueva(&gest, hasta).into());
        }
        self.marcar(
            Componente::Firmas,
            EstadoComponente::Preparando {
                que: "descargando la lista de virus".to_string(),
                progreso: 0.3,
            },
            avisar,
        );
        self.con_firmas_nuevas(dir, move || gest.actualizar_bloqueante())
            .await
    }

    async fn rehacer_firmas(
        &self,
        avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
    ) -> Result<InfoComponente> {
        self.marcar(
            Componente::Firmas,
            EstadoComponente::Preparando {
                que: "cambiando la lista de virus, que estaba dañada".to_string(),
                progreso: 0.3,
            },
            avisar,
        );
        let gest = self.firmas();
        self.con_firmas_nuevas(self.carpeta_firmas(), move || gest.rehacer_bloqueante())
            .await
    }

    async fn con_firmas_nuevas(
        &self,
        dir: PathBuf,
        bajar: impl FnOnce() -> EstadoFirmas + Send + 'static,
    ) -> Result<InfoComponente> {
        let estado = tokio::task::spawn_blocking(bajar).await.map_err(|e| {
            format!(
                "no se pudo renovar la lista de virus: {}",
                crate::fallos::causa(&e)
            )
        })?;
        match estado {
            EstadoFirmas::AlDia { .. } => Ok(InfoComponente {
                componente: Componente::Firmas,
                ruta: dir,
                ruta_aux: None,
                del_sistema: false,
                version: None,
            }),
            EstadoFirmas::SinClamav => Err("el antivirus no está instalado".into()),
            EstadoFirmas::Descargando => Err("la lista de virus ya se está renovando".into()),
            EstadoFirmas::Espera { hasta } => Err(Pausa::nueva(&self.firmas(), hasta).into()),
            EstadoFirmas::Fallo(msg) => Err(msg.into()),
        }
    }
}
