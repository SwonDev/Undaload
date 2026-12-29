use super::*;

/// Gestor único y clonable de componentes de Undaload.
#[derive(Clone)]
pub struct GestorComponentes {
    pub(super) carpeta: PathBuf,
    pub(super) solo_carpeta: bool,
    pub(super) estados: Arc<Mutex<HashMap<Componente, EstadoComponente>>>,
    /// Las que no se han podido traer, y cuántas veces.
    pub(super) fallos: Arc<Mutex<HashMap<Componente, u32>>>,
    /// Las que están puestas y no van.
    pub(super) tropiezos: Arc<tropiezos::Tropiezos>,
    /// Lo que se recuerda para saber si algo se ha estropeado con la app abierta.
    pub(super) vigia: Arc<super::vigilar::Vigia>,
    /// Los que no se preparan solos porque la persona no los usa.
    pub(super) sobran: Arc<Mutex<HashSet<Componente>>>,
    pub(super) artefactos: Arc<Mutex<HashMap<Componente, ArtefactoOficial>>>,
    pub(super) entorno: ComprobadorEntorno,
    pub(super) sistema: Option<SistemaMac>,
    pub(super) sem_preparacion: Arc<tokio::sync::Mutex<()>>,
    /// Cuántas veces ha vuelto Internet.
    pub(super) vueltas_de_la_red: Arc<tokio::sync::watch::Sender<u64>>,
    /// Evita dos instalaciones de vídeo a la vez y guarda cuándo se miró si hay otro yt-dlp.
    pub(super) video: Arc<tokio::sync::Mutex<Option<Instant>>>,
    pub(super) publicaciones_ytdlp: String,
    /// Lo que macOS revisa al cargarse: la libmpv y los módulos de yt-dlp.
    pub(super) revision_mpv: Arc<Revision>,
    /// Turno para hacer la copia cargable de mpv.
    pub(super) copia_mpv: Arc<tokio::sync::Mutex<()>>,
    pub(super) revision_ytdlp: Arc<Revision>,
    /// Turno para poner 7-Zip: lo piden el antivirus y lo que abre comprimidos, y los dos por su lado.
    pub(super) turno_7zz: Arc<tokio::sync::Mutex<()>>,
    pub(super) salida: Salida,
    /// Cómo sale la lista de virus con la búsqueda privada encendida.
    pub(super) en_privado: crate::firmas::EnPrivado,
    /// Qué versión hay de cada pieza y cuál había antes.
    pub(super) estante: Estante,
    /// Las que se montan aparte para probarlas: aquí no se elige.
    pub(super) fijas: Arc<HashMap<Pieza, Entrega>>,
    pub(super) lista: Option<Arc<OrigenLista>>,
    pub(super) red_medida: Arc<AtomicBool>,
    pub(super) cuidado: Arc<al_dia::Cuidado>,
    /// Quién hace de la web de cada autor.
    #[cfg(test)]
    pub(super) espejo: Option<String>,
}

impl GestorComponentes {
    /// Crea un gestor cuya raíz de datos propios es `carpeta`.
    #[must_use]
    pub fn nuevo(carpeta: impl Into<PathBuf>) -> Self {
        let carpeta = carpeta.into();
        Self {
            estante: Estante::en(&carpeta),
            fijas: Arc::default(),
            lista: None,
            red_medida: Arc::default(),
            cuidado: Arc::default(),
            #[cfg(test)]
            espejo: None,
            carpeta,
            solo_carpeta: false,
            estados: Arc::new(Mutex::new(HashMap::new())),
            fallos: Arc::new(Mutex::new(HashMap::new())),
            tropiezos: Arc::default(),
            vigia: Arc::default(),
            sobran: Arc::default(),
            artefactos: Arc::new(Mutex::new(HashMap::new())),
            entorno: Arc::new(leer_condiciones_entorno),
            sistema: None,
            sem_preparacion: Arc::new(tokio::sync::Mutex::new(())),
            vueltas_de_la_red: Arc::default(),
            video: Arc::new(tokio::sync::Mutex::new(None)),
            publicaciones_ytdlp: YTDLP_PUBLICACIONES.to_string(),
            revision_mpv: Arc::default(),
            copia_mpv: Arc::default(),
            revision_ytdlp: Arc::default(),
            turno_7zz: Arc::default(),
            salida: Salida::default(),
            en_privado: crate::firmas::EnPrivado::default(),
        }
    }

    /// Fija la versión de macOS y arquitectura usadas para elegir paquetes (útil en pruebas).
    #[must_use]
    pub fn con_sistema(mut self, sistema: SistemaMac) -> Self {
        self.sistema = Some(sistema);
        self
    }

    pub(super) fn sistema_actual(&self) -> SistemaMac {
        self.sistema.unwrap_or_else(sistema_por_defecto)
    }

    pub(super) fn tiene_override(&self, componente: Componente) -> bool {
        self.artefactos
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains_key(&componente)
    }

    pub(super) fn incompatible(&self, componente: Componente) -> Option<String> {
        if self.tiene_override(componente) {
            return None;
        }
        motivo_incompatible(componente, self.sistema_actual())
    }

    /// Por dónde se bajan las piezas.
    #[must_use]
    pub fn con_salida(mut self, salida: Salida) -> Self {
        self.salida = salida;
        self
    }

    /// Si es `true`, ignora instalaciones del sistema (`/Applications`, Homebrew, `PATH`) y
    /// trabaja exclusivamente dentro de `carpeta`.
    #[must_use]
    pub fn solo_en_carpeta(mut self, solo: bool) -> Self {
        self.solo_carpeta = solo;
        self
    }

    /// Sobrescribe el artefacto oficial de un componente (útil en pruebas con servidor local).
    #[cfg(test)]
    #[must_use]
    pub fn con_artefacto(self, componente: Componente, artefacto: ArtefactoOficial) -> Self {
        self.artefactos
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(componente, artefacto);
        self
    }

    /// No pregunta si hay una versión nueva de `yt-dlp`: ahí no contesta nadie.
    #[cfg(test)]
    #[must_use]
    pub fn sin_mirar_versiones(mut self) -> Self {
        self.publicaciones_ytdlp = "http://127.0.0.1:9".to_owned();
        self
    }

    /// ¿Es la red de ahora de datos limitados o cara?
    #[must_use]
    pub fn con_red_limitada(&self) -> bool {
        self.red_medida.load(std::sync::atomic::Ordering::Acquire)
    }

    /// Deja de preparar solo un componente que la persona no quiere usar, o vuelve a hacerlo. Lo que
    /// ya esté instalado se queda.
    pub fn prescindir(&self, componente: Componente, prescindir: bool) {
        let mut sobran = self.sobran.lock().unwrap_or_else(PoisonError::into_inner);
        if prescindir {
            sobran.insert(componente);
        } else {
            sobran.remove(&componente);
        }
    }

    /// ¿Se ha dicho que este no hace falta?
    pub(crate) fn sobra(&self, componente: Componente) -> bool {
        self.sobran
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&componente)
    }

    /// Sustituye la detección de batería y red medida (útil en pruebas).
    #[cfg(test)]
    #[must_use]
    pub fn con_comprobador_entorno(
        mut self,
        f: impl Fn() -> CondicionesEntorno + Send + Sync + 'static,
    ) -> Self {
        self.entorno = Arc::new(f);
        self
    }

    /// Si el antivirus no es compatible en este Mac, devuelve el motivo en español para no esperar
    /// ni reintentar al analizar descargas.
    #[must_use]
    pub fn motivo_sin_antivirus(&self) -> Option<String> {
        if let EstadoComponente::NoCompatible { motivo } = self.estado(Componente::Antivirus) {
            return Some(motivo);
        }
        if let EstadoComponente::NoCompatible { motivo } = self.estado(Componente::Firmas) {
            return Some(motivo);
        }
        self.incompatible(Componente::Antivirus)
    }

    /// Carpeta base de componentes gestionados.
    #[must_use]
    pub fn carpeta(&self) -> &Path {
        &self.carpeta
    }

    /// Subcarpeta dedicada al bundle propio de aMule.
    #[must_use]
    pub fn carpeta_amule(&self) -> PathBuf {
        self.carpeta.join("amule")
    }

    /// Subcarpeta dedicada a ClamAV (`clamscan`, `freshclam` y sus bibliotecas).
    #[must_use]
    pub fn carpeta_antivirus(&self) -> PathBuf {
        self.carpeta.join("antivirus")
    }

    /// Subcarpeta dedicada a la base propia de firmas ClamAV.
    #[must_use]
    pub fn carpeta_firmas(&self) -> PathBuf {
        self.carpeta.join("firmas")
    }

    /// Firmas de malware con el antivirus que haya ahora mismo: el propio en cuanto se instala.
    #[must_use]
    pub fn firmas(&self) -> Firmas {
        let (clamscan, freshclam) = self
            .detectar(Componente::Antivirus)
            .map_or((None, None), |av| (Some(av.ruta), av.ruta_aux));
        Firmas::con_binarios(self.carpeta_firmas(), clamscan, freshclam)
            .con_salida(self.salida.clone())
            .con_privado(self.en_privado.clone())
    }

    /// Con la búsqueda privada encendida, la lista de virus va por Tor mientras él pueda; sin nada, se ha apagado.
    pub fn en_privado(
        &self,
        con: Option<(crate::por_tor::Tor, undaload_sources::red_privada::Relevo)>,
    ) {
        self.en_privado.poner(con);
    }

    /// ¿Ha dicho ClamAV hace poco que no admite a quien llega por Tor?
    #[must_use]
    pub fn lista_sin_tor(&self) -> bool {
        crate::firmas::no_admite_tor(&self.carpeta_firmas())
    }

    /// mpv listo para cargarlo como biblioteca y verlo dentro de la ventana, si se pudo preparar.
    #[must_use]
    pub fn biblioteca_mpv(&self) -> Option<PathBuf> {
        incrustable::biblioteca(&self.carpeta_incrustado())
    }

    /// Hay un mpv de la app del que sacar la libmpv, esté ya hecha o no.
    #[must_use]
    pub fn se_puede_incrustar(&self) -> bool {
        self.detectar_reproductor().is_some_and(|i| !i.del_sistema)
    }

    /// Deja la libmpv hecha y revisada por macOS, y vuelve en el acto si ya lo estaba. Si la app se
    /// cerró antes de acabarla, la acaba. `avance` dice cuánto lleva, de 0 a 1, cuando tarda.
    ///
    /// # Errors
    /// Si con el mpv que hay no se puede hacer, o [`crate::SinRespuesta`] si macOS no acaba de revisarla.
    pub async fn preparar_incrustado(
        &self,
        avance: &(dyn Fn(f32) + Send + Sync),
    ) -> Result<PathBuf> {
        if self.biblioteca_mpv().is_none() {
            // Hacerla, o esperar a quien la esté haciendo, lleva unos segundos.
            avance(0.0);
        }
        let hecha = {
            // De una en una: dos a la vez se pisarían la copia a medias.
            let _turno = self.copia_mpv.lock().await;
            match self.biblioteca_mpv() {
                Some(hecha) => hecha,
                None => self.hacer_incrustado().await?,
            }
        };
        self.revision_mpv
            .esperar(&self.carpeta_incrustado(), avance)
            .await?;
        Ok(hecha)
    }

    /// Como [`Self::preparar_incrustado`], rehaciendo la copia si es de otro mpv.
    pub(super) async fn renovar_incrustado(
        &self,
        avance: &(dyn Fn(f32) + Send + Sync),
    ) -> Result<PathBuf> {
        {
            let _turno = self.copia_mpv.lock().await;
            self.hacer_incrustado().await?;
        }
        self.preparar_incrustado(avance).await
    }

    async fn hacer_incrustado(&self) -> Result<PathBuf> {
        let mpv = self
            .detectar_reproductor()
            .filter(|i| !i.del_sistema)
            .ok_or("mpv no está instalado")?;
        incrustable::asegurar(&mpv.ruta, &self.carpeta_incrustado()).await
    }

    pub(super) fn carpeta_incrustado(&self) -> PathBuf {
        self.carpeta_reproductor().join("incrustado")
    }

    /// Subcarpeta dedicada al reproductor `mpv`.
    #[must_use]
    pub fn carpeta_reproductor(&self) -> PathBuf {
        self.carpeta.join("reproductor")
    }

    /// Subcarpeta de yt-dlp: una carpeta por versión y el archivo que dice cuál se usa.
    #[must_use]
    pub fn carpeta_extractor(&self) -> PathBuf {
        self.carpeta.join("yt-dlp")
    }

    /// Subcarpeta de Deno.
    #[must_use]
    pub fn carpeta_javascript(&self) -> PathBuf {
        self.carpeta.join("deno")
    }

    /// Subcarpeta de ffmpeg.
    #[must_use]
    pub fn carpeta_conversor(&self) -> PathBuf {
        self.carpeta.join("ffmpeg")
    }

    /// Estado actual conocido de un componente.
    #[must_use]
    pub fn estado(&self, componente: Componente) -> EstadoComponente {
        self.estados
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&componente)
            .cloned()
            .unwrap_or_else(|| EstadoComponente::Esperando {
                por_que: "pendiente de comprobar".to_string(),
            })
    }

    /// Copia de los estados de todos los componentes.
    #[must_use]
    pub fn estados(&self) -> HashMap<Componente, EstadoComponente> {
        self.estados
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Ruta al ejecutable `mpv` si está disponible (propio o del sistema).
    #[must_use]
    pub fn ruta_mpv(&self) -> Option<PathBuf> {
        self.detectar(Componente::Reproductor).map(|i| i.ruta)
    }

    /// Detecta si el componente existe en la carpeta propia o (si se permite) en el sistema.
    #[must_use]
    pub fn detectar(&self, componente: Componente) -> Option<InfoComponente> {
        match componente {
            Componente::Amule => self.detectar_amule(),
            Componente::Antivirus => self.detectar_antivirus(),
            Componente::Firmas => self.detectar_firmas(),
            Componente::Reproductor => self.detectar_reproductor(),
            Componente::Extractor => self.detectar_extractor(),
            Componente::Javascript => {
                detectar_propio(componente, self.carpeta_javascript().join("deno"))
            }
            Componente::Conversor => {
                detectar_propio(componente, self.carpeta_conversor().join("ffmpeg"))
            }
            Componente::Medidor => {
                detectar_propio(componente, self.carpeta_conversor().join("ffprobe"))
            }
            Componente::Galerias => self.detectar_galerias(),
            Componente::Manos => self.detectar_manos(),
            Componente::Ojos => {
                detectar_propio(componente, self.carpeta_ojos().join(ojos::PROGRAMA))
            }
            Componente::Apuntes => {
                detectar_propio(componente, self.carpeta_apuntes().join(apuntes::PROGRAMA))
            }
            Componente::I2p => self.detectar_i2pd(),
        }
    }

    // --- auxiliares de detección y estado ---
    /// Lo que se baja de un componente: lo de la versión elegida, o lo que se haya puesto en su lugar.
    pub(super) fn artefacto(
        &self,
        componente: Componente,
        oficial: impl FnOnce() -> ArtefactoOficial,
    ) -> ArtefactoOficial {
        let puesto = self
            .artefactos
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&componente)
            .cloned();
        if let Some(puesto) = puesto {
            return puesto;
        }
        let oficial = oficial();
        let Some(pieza) = Self::pieza_de(componente) else {
            return oficial;
        };
        // ffprobe es la segunda parte de ffmpeg.
        let cual = usize::from(componente == Componente::Medidor);
        self.partes_de(pieza, vec![oficial.clone()])
            .into_iter()
            .nth(cual)
            .unwrap_or(oficial)
    }

    /// Como [`Self::marcar`], contándoselo a quien vigila.
    pub(super) fn marcar_y_contar(&self, componente: Componente, estado: EstadoComponente) {
        self.marcar(componente, estado, &|c, e| self.contar(c, e));
    }

    pub(super) fn detectar_extractor(&self) -> Option<InfoComponente> {
        let dir = self.carpeta_extractor();
        let version = std::fs::read_to_string(dir.join(YTDLP_PUNTERO)).ok()?;
        let version = version.trim();
        if !es_version_ytdlp(version) {
            return None;
        }
        let ruta = dir.join(version).join("yt-dlp_macos");
        Some(InfoComponente {
            version: Some(version.to_string()),
            ..detectar_propio(Componente::Extractor, ruta)?
        })
    }

    pub(super) fn detectar_amule(&self) -> Option<InfoComponente> {
        let dir = self.carpeta_amule();
        if let Some((amuled, amuleapi)) = amuled::ruta_binarios_propios(&dir) {
            return Some(InfoComponente {
                componente: Componente::Amule,
                ruta: amuled,
                ruta_aux: Some(amuleapi),
                del_sistema: false,
                version: None,
            });
        }
        if !self.solo_carpeta {
            let sys_d = Path::new("/Applications/aMule.app/Contents/MacOS/amuled");
            let sys_api = Path::new("/Applications/aMule.app/Contents/MacOS/amuleapi");
            if sys_d.is_file() && sys_api.is_file() {
                return Some(InfoComponente {
                    componente: Componente::Amule,
                    ruta: sys_d.to_path_buf(),
                    ruta_aux: Some(sys_api.to_path_buf()),
                    del_sistema: true,
                    version: None,
                });
            }
        }
        None
    }

    pub(super) fn detectar_antivirus(&self) -> Option<InfoComponente> {
        let dir = self.carpeta_antivirus();
        let propio_scan = dir.join("bin").join("clamscan");
        let propio_fresh = dir.join("bin").join("freshclam");
        if propio_scan.is_file() && propio_fresh.is_file() {
            return Some(InfoComponente {
                componente: Componente::Antivirus,
                ruta: propio_scan,
                ruta_aux: Some(propio_fresh),
                del_sistema: false,
                version: None,
            });
        }
        if !self.solo_carpeta
            && let (Some(scan), Some(fresh)) = (
                firmas::buscar_binario("clamscan"),
                firmas::buscar_binario("freshclam"),
            )
        {
            return Some(InfoComponente {
                componente: Componente::Antivirus,
                ruta: scan,
                ruta_aux: Some(fresh),
                del_sistema: true,
                version: None,
            });
        }
        None
    }

    pub(super) fn detectar_firmas(&self) -> Option<InfoComponente> {
        let dir = self.carpeta_firmas();
        let av = self.detectar_antivirus()?;
        let f = Firmas::con_binarios(&dir, Some(av.ruta), av.ruta_aux);
        f.tiene_base().then_some(InfoComponente {
            componente: Componente::Firmas,
            ruta: dir,
            ruta_aux: None,
            del_sistema: false,
            version: None,
        })
    }

    pub(super) fn detectar_reproductor(&self) -> Option<InfoComponente> {
        let dir = self.carpeta_reproductor();
        for candidato in [
            dir.join("mpv.app/Contents/MacOS/mpv"),
            dir.join("mpv"),
            dir.join("bin/mpv"),
        ] {
            if candidato.is_file() {
                return Some(InfoComponente {
                    componente: Componente::Reproductor,
                    ruta: candidato,
                    ruta_aux: None,
                    del_sistema: false,
                    version: None,
                });
            }
        }
        if !self.solo_carpeta {
            for candidato in [
                PathBuf::from("/Applications/mpv.app/Contents/MacOS/mpv"),
                PathBuf::from("/opt/homebrew/bin/mpv"),
                PathBuf::from("/usr/local/bin/mpv"),
            ] {
                if candidato.is_file() {
                    return Some(InfoComponente {
                        componente: Componente::Reproductor,
                        ruta: candidato,
                        ruta_aux: None,
                        del_sistema: true,
                        version: None,
                    });
                }
            }
        }
        None
    }

    pub(super) fn marcar(
        &self,
        componente: Componente,
        estado: EstadoComponente,
        avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
    ) {
        self.anotar_para_vigilar(componente, &estado);
        self.estados
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(componente, estado.clone());
        avisar(componente, estado);
    }

    /// Como si nunca se hubiera instalado.
    pub(super) fn olvidar(&self, componente: Componente) {
        self.limpiar_fallos(componente);
        self.estados
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&componente);
    }

    pub(super) fn limpiar_fallos(&self, componente: Componente) {
        self.fallos
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&componente);
        self.olvidar_tropiezo(componente);
    }

    /// Borra las carpetas `<componente>.rota-<fecha>`: no funcionan y no las usa nadie. Solo actúa dentro de `self.carpeta` y
    /// nunca sigue enlaces simbólicos.
    pub(super) fn limpiar_copias_rotas(&self, componente: Componente) {
        let Some(prefijo) = prefijo_carpeta(componente) else {
            return;
        };
        let Ok(raiz_canon) = std::fs::canonicalize(&self.carpeta) else {
            return;
        };
        let Ok(entradas) = std::fs::read_dir(&raiz_canon) else {
            return;
        };
        let patron = format!("{prefijo}.rota-");
        for entrada in entradas.flatten() {
            let nombre = entrada.file_name().to_string_lossy().into_owned();
            let Some(ts_str) = nombre.strip_prefix(&patron) else {
                continue;
            };
            if ts_str.parse::<u64>().is_err() {
                continue;
            }
            let ruta = entrada.path();
            let Ok(meta) = std::fs::symlink_metadata(&ruta) else {
                continue;
            };
            if meta.file_type().is_symlink() || !meta.is_dir() {
                continue;
            }
            // Doble comprobación de que el padre directo es exactamente `raiz_canon`.
            if ruta.parent() != Some(raiz_canon.as_path()) {
                continue;
            }
            let _ = std::fs::remove_dir_all(&ruta);
        }
    }

    pub(super) fn registrar_fallo(&self, componente: Componente) -> Duration {
        let mut mapa = self.fallos.lock().unwrap_or_else(PoisonError::into_inner);
        let cuenta = mapa.entry(componente).or_insert(0);
        let factor = 1u32.checked_shl((*cuenta).min(10)).unwrap_or(1024);
        *cuenta = cuenta.saturating_add(1);
        REINTENTO_BASE.saturating_mul(factor).min(REINTENTO_MAX)
    }
}
