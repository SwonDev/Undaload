use super::*;

/// Qué tiene que hacer una descarga en marcha.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Orden {
    Seguir,
    /// Volver a lanzar el proceso, que retoma donde iba, con la velocidad que toque ahora.
    Relanzar,
    Parar,
}

/// Una descarga con una tarea a su cargo.
pub(super) struct Activa {
    pub(super) orden: watch::Sender<Orden>,
    /// Límite con el que se lanzó el proceso, en bytes por segundo.
    pub(super) limite: Option<u64>,
    /// Cuándo se lanzó; `None` si todavía no hay proceso.
    pub(super) desde: Option<Instant>,
}

#[derive(Default)]
pub(super) struct Estado {
    pub(super) entradas: Vec<Entrada>,
    /// Las que guardó otra versión y esta no entiende.
    ajenas: Vec<Value>,
    pub(super) activas: HashMap<String, Activa>,
    limite: Option<NonZeroU32>,
    /// Los que van a la vez, si se ha elegido.
    a_la_vez: Option<usize>,
    pub(super) interfaz: Option<String>,
    vigilando_espera: bool,
    /// La app se cierra: nada se pone en marcha.
    cerrando: bool,
}

impl Estado {
    pub(super) fn entrada(&mut self, id: &str) -> Option<&mut Entrada> {
        self.entradas.iter_mut().find(|e| e.id == id)
    }

    /// Lo que toca a una descarga en marcha: su parte del límite de todas o el suyo, si es menor.
    pub(super) fn limite_de(&self, id: &str) -> Option<u64> {
        let parte = self
            .limite
            .map(|total| (u64::from(total.get()) / self.activas.len().max(1) as u64).max(1));
        let suyo = self.entradas.iter().find(|e| e.id == id);
        let suyo = suyo.and_then(|e| e.limite).map(|l| u64::from(l.get()));
        parte.into_iter().chain(suyo).min()
    }
}

pub(super) type Avisador = Arc<dyn Fn(Componente, EstadoComponente) + Send + Sync>;

pub(super) struct Interior {
    pub(super) datos: PathBuf,
    pub(super) politica: PoliticaRed,
    pub(super) componentes: GestorComponentes,
    pub(super) resolutor: Arc<ReqwestTransport>,
    /// Por dónde salen los programas a Internet; se abre con el primer uso.
    pub(super) tunel: tokio::sync::OnceCell<crate::tunel::Tunel>,
    /// Lo que deja pasar.
    pub(super) paso: Arc<crate::tunel::Paso>,
    /// Lo mismo para los que nacieron por Tor: con qué se sale, su paso y lo que deja pasar.
    pub(super) tor: Mutex<Option<Tor>>,
    pub(super) tunel_de_tor: tokio::sync::OnceCell<crate::tunel::Tunel>,
    pub(super) paso_de_tor: Arc<crate::tunel::Paso>,
    pub(super) analisis: Semaphore,
    /// La calma que ha pedido cada web de la que se ve algo.
    pub(super) sitios: super::lejos::Sitios,
    /// Los tramos patrocinados se quitan.
    pub(super) sin_patrocinios: AtomicBool,
    entre_relanzados: Duration,
    /// Lo que se deja antes de repetir lo que una web ha rechazado.
    pub(super) entre_intentos: Duration,
    pub(super) estado: Mutex<Estado>,
    pub(super) avisar: Mutex<Avisador>,
    /// Las de la persona en las webs donde ha entrado.
    pub(super) cuentas: Mutex<Cuentas>,
    /// Un alta cada vez: entre elegir el nombre y apuntarla no puede colarse otra con el mismo.
    altas: Mutex<()>,
    /// La última vez no se pudo escribir la lista.
    pendiente: AtomicBool,
}

/// Gestor clonable de vídeos, con estado compartido y guardado en disco.
#[derive(Clone)]
pub struct Videos {
    pub(super) interior: Arc<Interior>,
    /// Lo que se añada con este espera parado.
    parada: bool,
    /// Lo que se mire, se añada o se baje con este va por Tor: ver [`crate::por_tor`].
    pub(super) por_tor: bool,
}

/// Vuelve a lanzar el que está en marcha, que sigue por donde iba.
fn relanzar(estado: &Estado, id: &str) {
    if let Some(activa) = estado.activas.get(id) {
        activa.orden.send_if_modified(|orden| {
            let cambia = *orden == Orden::Seguir;
            if cambia {
                *orden = Orden::Relanzar;
            }
            cambia
        });
    }
}

/// Cómo acabó un proceso de descarga.
pub(super) enum Fin {
    Terminado(PathBuf),
    Relanzar,
    Parado,
    /// Una grabación que se ha parado o cortado: hay que montar lo que haya.
    Grabado,
}

impl Videos {
    /// Crea el gestor con su estado en `datos` y los programas que administra `componentes`. Lo que
    /// quedó a medias la última vez se retoma solo, salvo que haya una `interfaz` de VPN elegida.
    #[must_use]
    pub fn nuevo(datos: &Path, componentes: GestorComponentes, interfaz: Option<String>) -> Self {
        Self::con_politica(
            datos,
            componentes,
            interfaz,
            PoliticaRed::de_la_app(),
            ENTRE_RELANZADOS,
        )
    }

    pub(super) fn con_politica(
        datos: &Path,
        componentes: GestorComponentes,
        interfaz: Option<String>,
        politica: PoliticaRed,
        entre_relanzados: Duration,
    ) -> Self {
        let (mut entradas, ajenas) = leer_lista(&datos.join(ARCHIVO_ESTADO), Entrada::desde_json);
        for entrada in &mut entradas {
            if let Some(grupo) = entrada.proceso.take()
                && es_nuestro(grupo)
            {
                senal(grupo, "-KILL");
            }
        }
        let interfaz = limpiar_interfaz(interfaz);
        // Lo que quedó de algo que se estaba viendo cuando la app se cerró de golpe.
        let _ = std::fs::remove_dir_all(datos.join(super::ver::CARPETA_VIENDO));
        let _ = std::fs::remove_dir_all(carpeta_de_cuentas(datos));
        let videos = Self {
            parada: false,
            por_tor: false,
            interior: Arc::new(Interior {
                datos: datos.to_path_buf(),
                politica,
                componentes,
                resolutor: Arc::new(ReqwestTransport::new(Duration::from_secs(20), None)),
                tunel: tokio::sync::OnceCell::new(),
                paso: Arc::new(crate::tunel::Paso::nuevo(interfaz.is_none())),
                tor: Mutex::default(),
                tunel_de_tor: tokio::sync::OnceCell::new(),
                paso_de_tor: Arc::new(crate::tunel::Paso::nuevo(true)),
                analisis: Semaphore::new(MAX_CONCURRENTES),
                sitios: super::lejos::Sitios::default(),
                sin_patrocinios: AtomicBool::new(false),
                entre_relanzados,
                entre_intentos: entre_relanzados / 10,
                estado: Mutex::new(Estado {
                    entradas,
                    ajenas,
                    interfaz,
                    ..Estado::default()
                }),
                avisar: Mutex::new(Arc::new(|_, _| {})),
                cuentas: Mutex::new(Cuentas::default()),
                altas: Mutex::new(()),
                pendiente: AtomicBool::new(false),
            }),
        };
        videos.despachar();
        videos
    }

    /// Recibe el avance de la instalación de `yt-dlp`, Deno y ffmpeg, que empieza con el primer vídeo.
    pub fn al_preparar(
        &self,
        avisar: impl Fn(Componente, EstadoComponente) + Send + Sync + 'static,
    ) {
        *bloquear(&self.interior.avisar) = Arc::new(avisar);
    }

    /// ¿Está ya instalado todo lo que hace falta para leer páginas y bajar vídeos?
    #[must_use]
    pub fn listo(&self) -> bool {
        Componente::VIDEO
            .iter()
            .all(|c| self.interior.componentes.detectar(*c).is_some())
    }

    /// Dice si a los vídeos que se bajen desde ahora se les quitan los tramos patrocinados, con lo que ha
    /// marcado la gente en SponsorBlock.
    pub fn quitar_patrocinios(&self, quitar: bool) {
        self.interior
            .sin_patrocinios
            .store(quitar, Ordering::Relaxed);
    }

    /// De qué página es una descarga.
    #[must_use]
    pub fn pagina(&self, id: &str) -> Option<String> {
        bloquear(&self.interior.estado)
            .entrada(id)
            .map(|e| e.url.clone())
    }

    /// ¿Es la grabación de una emisión?
    #[must_use]
    pub fn es_grabacion(&self, id: &str) -> bool {
        bloquear(&self.interior.estado)
            .entrada(id)
            .is_some_and(|e| e.opciones.directo.is_some())
    }

    /// ¿Se puede parar y seguir luego por donde iba? Ni lo que se graba, ni un trozo suelto, que se corta según
    /// llega, ni lo que ya está bajado y se está uniendo.
    pub(crate) fn sabe_esperar(&self, id: &str) -> bool {
        bloquear(&self.interior.estado)
            .entrada(id)
            .is_some_and(|e| {
                e.opciones.directo.is_none()
                    && e.opciones.trozo.is_none()
                    && matches!(e.fase, Some(Fase::Mirando | Fase::Bajando))
            })
    }

    /// Lo que falta por descargar de lo que hace falta para vídeos, en bytes.
    #[must_use]
    pub fn por_instalar(&self) -> u64 {
        let componentes = &self.interior.componentes;
        crate::componentes::bytes_de_video(|c| componentes.detectar(c).is_some())
    }

    /// Lee una dirección y dice si es un vídeo o una lista. Una dirección de vídeo dentro de una lista
    /// cuenta como el vídeo.
    ///
    /// # Errors
    /// Con un texto para la persona si la dirección no se admite o el vídeo no se puede bajar.
    pub async fn mirar(&self, url: &str) -> Result<Contenido> {
        self.mirar_seguido(url, |_| true).await
    }

    /// Encola un vídeo y devuelve su identificador, `"video:<16 hex>"`. El mismo vídeo con la misma
    /// calidad es siempre la misma descarga.
    ///
    /// `titulo` es el nombre que se enseña hasta que se sepa el del archivo.
    ///
    /// # Errors
    /// Si la dirección no se admite o hay una VPN elegida.
    #[cfg(test)]
    pub fn agregar(
        &self,
        url: &str,
        titulo: Option<&str>,
        calidad: Calidad,
        carpeta: PathBuf,
    ) -> Result<String> {
        self.agregar_con_nombre(url, titulo, calidad, &Opciones::default(), carpeta, None)
    }

    /// Como `agregar`, con lo demás que se haya elegido y el nombre que tendrá el archivo, sin extensión.
    ///
    /// # Errors
    /// Los mismos.
    pub fn agregar_con_nombre(
        &self,
        url: &str,
        titulo: Option<&str>,
        calidad: Calidad,
        opciones: &Opciones,
        carpeta: PathBuf,
        nombre: Option<&str>,
    ) -> Result<String> {
        let nombre = nombre.or(titulo);
        self.encolar(url, nombre, calidad, opciones, carpeta, None)
    }

    /// Encola lo elegido en una búsqueda: hasta 1080p, o 720p si así no pasa de
    /// [`TOPE_PUBLICACION`], y nunca más que eso.
    ///
    /// # Errors
    /// Los mismos.
    pub fn agregar_publicacion(
        &self,
        url: &str,
        titulo: Option<&str>,
        carpeta: PathBuf,
        nombre: Option<&str>,
    ) -> Result<String> {
        let tope = Some(TOPE_PUBLICACION);
        let normal = Opciones::default();
        let nombre = nombre.or(titulo);
        self.encolar(url, nombre, Calidad::default(), &normal, carpeta, tope)
    }

    /// Hasta que se suelta, nadie más da de alta un vídeo.
    pub(crate) fn turno_de_altas(&self) -> std::sync::MutexGuard<'_, ()> {
        bloquear(&self.interior.altas)
    }

    /// ¿Se puede pedir esa dirección?
    pub(super) fn admitir(&self, url: &str) -> Result<()> {
        validar_y_parsear_url(url, self.interior.politica.con_http())?;
        Ok(())
    }

    fn encolar(
        &self,
        url: &str,
        nombre: Option<&str>,
        calidad: Calidad,
        opciones: &Opciones,
        carpeta: PathBuf,
        tope: Option<u64>,
    ) -> Result<String> {
        // Lo que se enseña al pedirlo es lo que queda, diga lo que diga después la página.
        let nombre_pedido = nombre.filter(|n| !n.trim().is_empty()).map(nombre_de_obra);
        let url = url.trim();
        self.comprobar_vpn().map_err(|f| f.texto)?;
        self.admitir(url)?;
        crate::veto::admitir_enlace(url, nombre)?;
        let id = id_con(url, calidad, opciones);
        {
            let mut estado = bloquear(&self.interior.estado);
            if let Some(ya) = estado.entrada(&id) {
                // Pedido también en privado: desde ahora, por Tor.
                let pasa = self.por_tor && !ya.por_tor && ya.estado != EstadoDescarga::Completada;
                if pasa {
                    ya.por_tor = true;
                    relanzar(&estado, &id);
                    self.apuntar(&estado);
                }
                return Ok(id);
            }
            let mut nueva = Entrada::nueva(id.clone(), url, calidad, carpeta);
            if let Some(nombre) = &nombre_pedido {
                nueva.nombre.clone_from(nombre);
            }
            nueva.nombre_pedido = nombre_pedido;
            nueva.opciones = opciones.clone();
            nueva.tope = tope;
            nueva.por_tor = self.por_tor;
            if self.parada {
                nueva.estado = EstadoDescarga::Pausada;
            }
            estado.entradas.push(nueva);
            // Con el estado cogido: si no se puede guardar, nadie llega a verla.
            if let Err(e) = self.guardar(&estado) {
                estado.entradas.retain(|e| e.id != id);
                return Err(e);
            }
        }
        self.despachar();
        Ok(id)
    }

    /// Instantánea de todas las descargas de vídeo.
    #[must_use]
    pub fn transferencias(&self) -> Vec<Transferencia> {
        // La app crea el gestor antes de tener dónde lanzar tareas: lo pendiente arranca aquí.
        self.despachar();
        if self.interior.pendiente.load(Ordering::Relaxed) {
            self.apuntar(&bloquear(&self.interior.estado));
        }
        bloquear(&self.interior.estado)
            .entradas
            .iter()
            .map(Entrada::a_transferencia)
            .collect()
    }

    /// Qué está haciendo una descarga en curso.
    #[must_use]
    pub fn fase(&self, id: &str) -> Option<Fase> {
        bloquear(&self.interior.estado).entrada(id)?.fase
    }

    /// Lo que lleva dentro un vídeo terminado además de la imagen y el sonido.
    #[must_use]
    pub fn dentro(&self, id: &str) -> Option<Dentro> {
        let mut estado = bloquear(&self.interior.estado);
        let entrada = estado
            .entrada(id)
            .filter(|e| e.estado == EstadoDescarga::Completada)?;
        Some(entrada.plan.as_ref()?.dentro())
    }

    /// Por qué falló una descarga, dicho para la persona.
    #[must_use]
    pub fn fallo(&self, id: &str) -> Option<String> {
        bloquear(&self.interior.estado).entrada(id)?.fallo.clone()
    }

    /// La página de uno que ha fallado y no sigue solo.
    #[must_use]
    pub(crate) fn pagina_del_fallo(&self, id: &str) -> Option<String> {
        let mut estado = bloquear(&self.interior.estado);
        let e = estado.entrada(id)?;
        (e.fallo.is_some() && e.espera_auto.is_none()).then(|| e.url.clone())
    }

    /// Causa de entorno por la que `id` está esperando a recuperarse sola.
    #[must_use]
    pub fn causa(&self, id: &str) -> Option<CausaFallo> {
        bloquear(&self.interior.estado).entrada(id)?.espera_auto
    }

    /// Ha vuelto la red: lo que esperaba por ella se reintenta ya, sin agotar su espera.
    pub fn hay_red(&self) {
        for e in &mut bloquear(&self.interior.estado).entradas {
            if e.espera_auto.is_some_and(CausaFallo::es_de_red) {
                e.proximo_reintento = None;
            }
        }
        self.reanudar_en_espera();
    }

    /// Reencola los vídeos en espera cuya condición ya se haya recuperado.
    pub fn reanudar_en_espera(&self) -> usize {
        let ahora = Instant::now();
        let cuantas = {
            let mut estado = bloquear(&self.interior.estado);
            let con_vpn = estado.interfaz.is_some();
            let mut n = 0usize;
            for e in &mut estado.entradas {
                if e.estado != EstadoDescarga::Error || con_vpn && !e.por_tor {
                    continue;
                }
                let Some(causa) = e.espera_auto else {
                    continue;
                };
                if !condicion_recuperada(causa, &e.carpeta, None, 0) {
                    continue;
                }
                if causa.es_de_red() && e.proximo_reintento.is_some_and(|t| ahora < t) {
                    continue;
                }
                e.estado = EstadoDescarga::EnCola;
                e.velocidad = None;
                e.restante = None;
                e.fase = None;
                e.proximo_reintento = None;
                n += 1;
            }
            if n > 0 {
                self.apuntar(&estado);
            }
            n
        };
        if cuantas > 0 {
            self.despachar();
        }
        cuantas
    }

    /// Detiene temporalmente los vídeos que escriben en el mismo volumen que `raiz` por falta de
    /// espacio, conservando lo bajado en `.undaload-video` y dejándolos listos para seguir solos.
    pub fn pausar_por_disco(&self, raiz: &Path) -> usize {
        let vol_raiz = volumen_de(raiz);
        let mut estado = bloquear(&self.interior.estado);
        let motivo = CausaFallo::DiscoLleno.mensaje_usuario(Some(raiz));
        let mut ids = Vec::new();
        for e in &mut estado.entradas {
            if !matches!(
                e.estado,
                EstadoDescarga::Descargando | EstadoDescarga::EnCola
            ) {
                continue;
            }
            let mismo_disco = match &vol_raiz {
                Some(v) => volumen_de(&e.carpeta).as_ref() == Some(v),
                None => e.carpeta.starts_with(raiz) || volumen_de(&e.carpeta).is_none(),
            };
            if !mismo_disco {
                continue;
            }
            e.estado = EstadoDescarga::Error;
            e.fallo = Some(motivo.clone());
            e.espera_auto = Some(CausaFallo::DiscoLleno);
            e.proximo_reintento = Some(Instant::now() + Duration::from_secs(5));
            e.velocidad = None;
            e.restante = None;
            e.fase = None;
            ids.push(e.id.clone());
        }
        for id in &ids {
            parar_activa(&estado, id);
        }
        if !ids.is_empty() {
            self.apuntar(&estado);
        }
        ids.len()
    }

    /// Pausa una descarga conservando lo bajado.
    ///
    /// # Errors
    /// Si no se puede guardar. Se para igualmente.
    pub fn pausar(&self, id: &str) -> Result<()> {
        let guardada = {
            let mut estado = bloquear(&self.interior.estado);
            let Some(entrada) = estado.entrada(id).filter(|e| {
                matches!(
                    e.estado,
                    EstadoDescarga::Descargando | EstadoDescarga::EnCola
                )
            }) else {
                return Ok(());
            };
            let graba = entrada.opciones.directo.is_some();
            if graba && estado.activas.contains_key(id) {
                // No queda en pausa: se cierra y se guarda lo grabado.
                parar_activa(&estado, id);
                return Ok(());
            }
            if let Some(entrada) = estado.entrada(id) {
                entrada.detener(EstadoDescarga::Pausada, None);
            }
            parar_activa(&estado, id);
            self.guardar(&estado)
        };
        self.despachar();
        guardada
    }

    /// Retoma una descarga pausada o fallida donde se quedó.
    ///
    /// # Errors
    /// Si hay una VPN elegida o no se puede guardar; en lo segundo, sigue igualmente.
    pub fn retomar(&self, id: &str) -> Result<()> {
        self.para(id).comprobar_vpn().map_err(|f| f.texto)?;
        let guardada = {
            let mut estado = bloquear(&self.interior.estado);
            let parada = |e: &Entrada| {
                e.id == id && matches!(e.estado, EstadoDescarga::Pausada | EstadoDescarga::Error)
            };
            let Some(i) = estado.entradas.iter().position(parada) else {
                return Ok(());
            };
            // Detrás de las que ya esperan: el turno es el de llegada a la cola, no el de alta.
            let mut entrada = estado.entradas.remove(i);
            entrada.detener(EstadoDescarga::EnCola, None);
            estado.entradas.push(entrada);
            self.guardar(&estado)
        };
        self.despachar();
        guardada
    }

    /// Baja otra vez uno terminado cuyo archivo ya no está.
    ///
    /// # Errors
    /// Si no ha terminado, hay una VPN elegida o no se puede guardar.
    pub fn repetir(&self, id: &str) -> Result<()> {
        self.para(id).comprobar_vpn().map_err(|f| f.texto)?;
        {
            let mut estado = bloquear(&self.interior.estado);
            let entrada = estado
                .entrada(id)
                .filter(|e| e.estado == EstadoDescarga::Completada)
                .ok_or("esa descarga aún no ha terminado")?;
            entrada.estado = EstadoDescarga::Pausada;
            entrada.progreso = 0.0;
            entrada.ruta_final = None;
        }
        self.retomar(id)
    }

    /// Quita una descarga de la lista. Lo que esté a medias va a la Papelera, y el archivo terminado
    /// también si `borrar_archivos`. Devuelve lo que se ha movido.
    ///
    /// # Errors
    /// Si algo no se puede mover a la Papelera o la lista no se puede guardar. La descarga sigue
    /// entonces en la lista: en pausa si se movió algo y, si no, como estaba.
    pub async fn quitar(&self, id: &str, borrar_archivos: bool) -> Result<Vec<PathBuf>> {
        let activa = bloquear(&self.interior.estado)
            .entrada(id)
            .is_some_and(|e| {
                matches!(
                    e.estado,
                    EstadoDescarga::Descargando | EstadoDescarga::EnCola
                )
            });
        // Si no se guarda aquí, se ve un poco más abajo.
        let _ = self.pausar(id);
        // Nada se mueve hasta que el proceso haya soltado sus archivos.
        while bloquear(&self.interior.estado).activas.contains_key(id) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        // Que conste parada antes de tocar sus archivos: si no, al reabrir los volvería a bajar.
        let parada = self.guardar(&bloquear(&self.interior.estado));
        if let Err(e) = parada {
            if activa {
                // Sigue como estaba, que es como sigue guardada.
                let _ = self.retomar(id);
            }
            return Err(e);
        }
        let Some(entrada) = bloquear(&self.interior.estado).entrada(id).cloned() else {
            return Ok(Vec::new());
        };
        let mut rutas = vec![entrada.trabajo()];
        if borrar_archivos {
            rutas.extend(entrada.ruta_final.clone());
        } else if volumen_ausente(&entrada.carpeta).is_some() {
            // Se quita de la lista aunque lo que hubiera a medias siga en ese disco.
            rutas.clear();
        }
        let movidas = mover_a_papelera(&rutas, &entrada.carpeta).inspect_err(|e| {
            if activa && !se_movio_algo(e.as_ref()) {
                let _ = self.retomar(id);
            }
        })?;
        retirar_trabajo_vacio(&entrada.carpeta);
        let mut estado = bloquear(&self.interior.estado);
        if let Some(i) = estado.entradas.iter().position(|e| e.id == id) {
            let quitada = estado.entradas.remove(i);
            if let Err(e) = self.guardar_con(&estado, Disco::EnOrden) {
                estado.entradas.insert(i, quitada);
                return Err(sigue_en_la_lista(e, &movidas));
            }
        }
        Ok(movidas)
    }

    /// Para uno y borra lo que llevara bajado, sin pasar por la Papelera.
    pub(crate) async fn borrar_lo_que_lleva(&self, id: &str) {
        let trabajo = bloquear(&self.interior.estado)
            .entrada(id)
            .map(|e| e.trabajo());
        let _ = self.pausar(id);
        while bloquear(&self.interior.estado).activas.contains_key(id) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        if let Some(trabajo) = trabajo {
            let _ = std::fs::remove_dir_all(trabajo);
        }
    }

    /// Cambia el nombre del archivo de un vídeo terminado, sin pisar otro. Devuelve dónde queda.
    ///
    /// # Errors
    /// Si no ha terminado, su archivo ya no está o el disco no deja.
    pub fn renombrar(&self, id: &str, nombre: &str) -> Result<PathBuf> {
        let mut estado = bloquear(&self.interior.estado);
        let entrada = estado
            .entrada(id)
            .filter(|e| e.estado == EstadoDescarga::Completada)
            .ok_or("esa descarga aún no ha terminado")?;
        let antes = entrada.ruta_final.clone().ok_or("no tiene archivo")?;
        let ruta = crate::directa::cambiar_nombre(&antes, nombre)?;
        let nuevo = ruta
            .file_stem()
            .map_or_else(|| nombre.to_owned(), |n| n.to_string_lossy().into_owned());
        let anterior = std::mem::replace(&mut entrada.nombre, nuevo);
        entrada.ruta_final = Some(ruta.clone());
        if let Err(e) = self.guardar(&estado) {
            // Sin apuntarlo se perdería de vista al reabrir: vuelve a llamarse como antes.
            if std::fs::rename(&ruta, &antes).is_ok()
                && let Some(entrada) = estado.entrada(id)
            {
                entrada.nombre = anterior;
                entrada.ruta_final = Some(antes);
            }
            return Err(e);
        }
        Ok(ruta)
    }

    /// El archivo de un vídeo terminado está ahora en `ruta`: lo ha movido la app.
    ///
    /// # Errors
    /// Si no ha terminado o no se puede guardar. Entonces consta donde estaba.
    pub(crate) fn situar(&self, id: &str, ruta: &Path) -> Result<()> {
        let mut estado = bloquear(&self.interior.estado);
        let i = estado
            .entradas
            .iter()
            .position(|e| e.id == id && e.estado == EstadoDescarga::Completada)
            .ok_or("ese vídeo aún no ha terminado")?;
        let antes = estado.entradas[i].clone();
        if let Some(carpeta) = ruta.parent() {
            estado.entradas[i].carpeta = carpeta.to_path_buf();
        }
        estado.entradas[i].ruta_final = Some(ruta.to_path_buf());
        self.guardar(&estado).inspect_err(|_| {
            estado.entradas[i] = antes;
        })
    }

    /// Fija el límite total de bajada, en bytes por segundo. Se reparte entre los vídeos en marcha.
    ///
    /// `yt-dlp` solo admite el límite al arrancar: si cambia bastante, el proceso se vuelve a lanzar y
    /// retoma donde iba, como mucho cada medio minuto, o cada cinco si es para ir más despacio que un
    /// límite ya puesto.
    pub fn limites(&self, bajada: Option<NonZeroU32>) {
        let mut estado = bloquear(&self.interior.estado);
        estado.limite = bajada;
        for (id, activa) in &estado.activas {
            let deseado = estado.limite_de(id);
            let baja = activa
                .limite
                .zip(deseado)
                .is_some_and(|(actual, deseado)| deseado < actual);
            let espera = self.interior.entre_relanzados * if baja { ESPERA_AL_BAJAR } else { 1 };
            let a_tiempo = activa.desde.is_some_and(|d| d.elapsed() >= espera);
            // Uniendo ya no se baja nada, y habría que empezar la unión de nuevo.
            let bajando = estado
                .entradas
                .iter()
                .any(|e| e.id == *id && e.fase == Some(Fase::Bajando));
            if a_tiempo && bajando && cambia_bastante(activa.limite, deseado) {
                activa.orden.send_if_modified(|orden| {
                    let cambia = *orden == Orden::Seguir;
                    if cambia {
                        *orden = Orden::Relanzar;
                    }
                    cambia
                });
            }
        }
    }

    /// El mismo gestor, con el que lo que se añade espera parado hasta que se retome.
    pub(crate) fn que_no_empiece(&self, si: bool) -> Self {
        Self {
            parada: si,
            ..self.clone()
        }
    }

    /// Cuántos bajan a la vez; sin decirlo, los que convienen.
    pub(crate) fn a_la_vez(&self, cuantos: Option<usize>) {
        bloquear(&self.interior.estado).a_la_vez = cuantos;
        self.despachar();
    }

    /// Lo que puede bajar como mucho uno de ellos, si se le ha puesto límite.
    #[must_use]
    pub fn limite_de(&self, id: &str) -> Option<NonZeroU32> {
        bloquear(&self.interior.estado).entrada(id)?.limite
    }

    /// Pone límite a uno solo, y se recuerda. `yt-dlp` solo lo admite al arrancar: si baja, se vuelve a
    /// lanzar y sigue donde iba.
    ///
    /// # Errors
    /// Si no está o no se puede guardar.
    pub fn limitar(&self, id: &str, bajada: Option<NonZeroU32>) -> Result<()> {
        let mut estado = bloquear(&self.interior.estado);
        let entrada = estado.entrada(id).ok_or("ese vídeo ya no está")?;
        entrada.limite = bajada;
        let bajando = entrada.fase == Some(Fase::Bajando);
        let deseado = estado.limite_de(id);
        if let Some(activa) = estado.activas.get(id)
            && bajando
            && activa.limite != deseado
        {
            relanzar(&estado, id);
        }
        self.guardar(&estado)
    }

    /// Con quien mira que no se llene la línea. Solo cuenta el primero.
    pub(crate) fn con_linea(&self, linea: crate::linea::Linea) {
        self.interior.paso.con_linea(linea.clone());
        self.interior.paso_de_tor.con_linea(linea);
    }

    /// Lo que pueden bajar entre todos ahora mismo, en bytes por segundo. Se cumple al momento y sin
    /// volver a lanzar nada: es la parte que les toca de [`Self::limites`] cuando bajan otras cosas.
    pub fn parte(&self, bajada: Option<NonZeroU32>) {
        self.interior.paso.limitar(bajada);
        self.interior.paso_de_tor.limitar(bajada);
    }

    /// Dice si hay una interfaz de VPN elegida. Con ella se corta en el acto lo que esté en marcha; al
    /// quitarla sigue solo lo que se paró por eso.
    pub fn con_interfaz(&self, interfaz: Option<String>) {
        let mut estado = bloquear(&self.interior.estado);
        estado.interfaz = limpiar_interfaz(interfaz);
        self.interior.paso.abrir(estado.interfaz.is_none());
        if estado.interfaz.is_none() {
            let mut siguen = false;
            for e in &mut estado.entradas {
                let por_eso = |f: &String| AVISO_VPN_EMPIEZA.iter().any(|e| f.starts_with(e));
                if e.estado == EstadoDescarga::Error && e.fallo.as_ref().is_some_and(por_eso) {
                    e.detener(EstadoDescarga::EnCola, None);
                    siguen = true;
                }
            }
            if siguen {
                self.apuntar(&estado);
            }
            drop(estado);
            self.despachar();
            return;
        }
        let en_marcha: Vec<String> = estado.activas.keys().cloned().collect();
        for id in en_marcha {
            // Lo que nació por Tor no sale por este paso.
            if estado.entrada(&id).is_some_and(|e| e.por_tor) {
                continue;
            }
            if let Some(entrada) = estado
                .entrada(&id)
                .filter(|e| e.estado == EstadoDescarga::Descargando)
            {
                entrada.detener(EstadoDescarga::Error, Some(AVISO_VPN.to_owned()));
            }
            parar_activa(&estado, &id);
        }
        self.apuntar(&estado);
    }

    /// El mismo gestor, con el que lo que se mira, se añade o se baja va por Tor.
    #[must_use]
    pub fn por_tor(&self, si: bool) -> Self {
        Self {
            por_tor: si,
            ..self.clone()
        }
    }

    /// El que le toca a ese vídeo: si nació por Tor, por Tor.
    fn para(&self, id: &str) -> Self {
        self.por_tor(self.nacio_por_tor(id))
    }

    /// Desde ahora, por la conexión de la persona.
    pub(crate) fn pasar_a_la_normal(&self, id: &str) -> Result<()> {
        let mut estado = bloquear(&self.interior.estado);
        let Some(e) = estado
            .entrada(id)
            .filter(|e| e.por_tor && e.estado != EstadoDescarga::Completada)
        else {
            return Ok(());
        };
        e.por_tor = false;
        if e.estado == EstadoDescarga::Error && e.espera_auto.is_some_and(CausaFallo::es_de_red) {
            e.detener(EstadoDescarga::EnCola, None);
        }
        relanzar(&estado, id);
        let fin = self.guardar(&estado);
        drop(estado);
        self.despachar();
        fin
    }

    /// ¿Nació por Tor?
    #[must_use]
    pub fn nacio_por_tor(&self, id: &str) -> bool {
        bloquear(&self.interior.estado)
            .entrada(id)
            .is_some_and(|e| e.por_tor)
    }

    /// Los que nacieron así y no han acabado.
    pub(crate) fn las_que_van_por_tor(&self) -> Vec<String> {
        let estado = bloquear(&self.interior.estado);
        let suyos = estado.entradas.iter();
        let suyos = suyos.filter(|e| e.por_tor && e.estado != EstadoDescarga::Completada);
        suyos.map(|e| e.id.clone()).collect()
    }

    pub(crate) fn con_tor(&self, tor: Tor) {
        *bloquear(&self.interior.tor) = Some(tor);
    }

    /// Lo mismo que hacen las directas: ver [`crate::directa::Directas::tor_va`].
    pub(crate) fn tor_va(&self, ahora: Ahora, vuelve: bool) {
        let va = !matches!(ahora, Ahora::No(_));
        self.interior.paso_de_tor.abrir(va);
        if !va {
            return;
        }
        let mut estado = bloquear(&self.interior.estado);
        for e in estado.entradas.iter_mut().filter(|e| e.por_tor) {
            if e.estado == EstadoDescarga::Error && e.espera_auto.is_some_and(CausaFallo::es_de_red)
            {
                e.detener(EstadoDescarga::EnCola, None);
            }
        }
        if vuelve {
            let suyos: Vec<String> = estado
                .entradas
                .iter()
                // Una emisión no se puede volver a empezar: lo que no se graba se pierde.
                .filter(|e| {
                    e.por_tor && e.fase == Some(Fase::Bajando) && e.opciones.directo.is_none()
                })
                .map(|e| e.id.clone())
                .collect();
            for id in suyos {
                relanzar(&estado, &id);
            }
        }
        self.apuntar(&estado);
        drop(estado);
        self.despachar();
    }

    /// La app se cierra: cada proceso deja lo bajado listo para seguir y su vídeo vuelve a la cola,
    /// que es desde donde se retoma al abrir.
    pub async fn cerrar(&self) {
        {
            let mut estado = bloquear(&self.interior.estado);
            estado.cerrando = true;
            for e in &mut estado.entradas {
                if e.estado == EstadoDescarga::Descargando {
                    e.detener(EstadoDescarga::EnCola, None);
                }
            }
            for activa in estado.activas.values() {
                activa.orden.send_replace(Orden::Parar);
            }
            self.apuntar(&estado);
        }
        while !bloquear(&self.interior.estado).activas.is_empty() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// Guarda la lista, con el estado cogido.
    ///
    /// # Errors
    /// Si no se puede escribir. Queda pendiente para la siguiente vuelta.
    pub(super) fn guardar(&self, estado: &Estado) -> Result<()> {
        self.guardar_con(estado, Disco::Consta)
    }

    /// `disco` es lo que se le espera: con [`Disco::EnOrden`] un corte de luz puede dejar la lista como estaba justo
    /// antes, y es diez veces más rápido.
    fn guardar_con(&self, estado: &Estado, disco: Disco) -> Result<()> {
        let datos = escribir_lista(estado.entradas.iter().map(Entrada::a_json), &estado.ajenas);
        let escrita = con_anterior(&self.interior.datos.join(ARCHIVO_ESTADO), &datos, disco);
        self.interior
            .pendiente
            .store(escrita.is_err(), Ordering::Relaxed);
        escrita.map_err(|e| lista_sin_guardar(&e))
    }

    /// Guarda lo que cambia solo. No hay nadie esperando la respuesta: si falla, se repite en la
    /// siguiente vuelta.
    pub(super) fn apuntar(&self, estado: &Estado) {
        let _ = self.guardar(estado);
    }

    /// Pone en marcha lo que espera turno mientras haya hueco.
    pub(super) fn despachar(&self) {
        let Ok(ejecutor) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let hay_cuentas = bloquear(&self.interior.cuentas).leidas;
        let proxima = {
            let mut guardia = bloquear(&self.interior.estado);
            let estado = &mut *guardia;
            let mut cambios = false;
            let parado =
                estado.cerrando || estado.interfaz.as_deref() == Some(crate::rqbit::RED_POR_ELEGIR);
            let caben = estado
                .a_la_vez
                .map_or(MAX_CONCURRENTES, |n| n.min(MAX_ELEGIDOS));
            // Una emisión no espera turno ni se lo quita a nadie: dura horas y lo que no se graba se pierde.
            let mut ocupados = estado
                .entradas
                .iter()
                .filter(|e| e.opciones.directo.is_none() && estado.activas.contains_key(&e.id))
                .count();
            loop {
                if parado {
                    break;
                }
                // Una recién pausada y retomada espera a que su proceso anterior termine de cerrarse.
                let Some(entrada) = estado.entradas.iter_mut().find(|e| {
                    e.estado == EstadoDescarga::EnCola
                        && !estado.activas.contains_key(&e.id)
                        // Antes de saber qué cuentas hay, fallaría por no tener la suya.
                        && (hay_cuentas || !e.con_cuenta)
                        && (ocupados < caben || e.opciones.directo.is_some())
                }) else {
                    break;
                };
                entrada.estado = EstadoDescarga::Descargando;
                entrada.fallo = None;
                ocupados += usize::from(entrada.opciones.directo.is_none());
                let (id, por_tor) = (entrada.id.clone(), entrada.por_tor);
                let (orden, recibe) = watch::channel(Orden::Seguir);
                estado.activas.insert(
                    id.clone(),
                    Activa {
                        orden,
                        limite: None,
                        desde: None,
                    },
                );
                cambios = true;
                // Lo dice el vídeo, y no el asa con la que se ha despertado a quien reparte.
                let videos = self.por_tor(por_tor);
                ejecutor.spawn(async move { videos.atender(&id, recibe).await });
            }
            if cambios {
                self.apuntar(estado);
            }
            if !estado.vigilando_espera {
                let proximo = estado
                    .entradas
                    .iter()
                    .filter(|e| e.estado == EstadoDescarga::Error && e.espera_auto.is_some())
                    .filter_map(|e| e.proximo_reintento)
                    .min();
                if proximo.is_some() {
                    estado.vigilando_espera = true;
                }
                proximo
            } else {
                None
            }
        };
        if let Some(hasta) = proxima {
            let videos = self.clone();
            ejecutor.spawn(async move {
                let espera = hasta.saturating_duration_since(Instant::now());
                if !espera.is_zero() {
                    tokio::time::sleep(espera).await;
                }
                bloquear(&videos.interior.estado).vigilando_espera = false;
                if videos.reanudar_en_espera() == 0 {
                    // Si aún no volvió la condición, reprograma la próxima comprobación.
                    let ahora = Instant::now();
                    let mut st = bloquear(&videos.interior.estado);
                    let mut reprogramado = false;
                    for e in &mut st.entradas {
                        if e.estado == EstadoDescarga::Error
                            && e.espera_auto.is_some()
                            && e.proximo_reintento.is_none_or(|t| ahora >= t)
                        {
                            e.reintentos_espera = e.reintentos_espera.saturating_add(1);
                            e.proximo_reintento =
                                Some(ahora + espera_reintento(e.espera_auto, e.reintentos_espera));
                            reprogramado = true;
                        }
                    }
                    drop(st);
                    if reprogramado {
                        videos.despachar();
                    }
                }
            });
        }
    }

    /// Lleva una descarga hasta que termina, falla o se para.
    pub(super) async fn atender(&self, id: &str, mut orden: watch::Receiver<Orden>) {
        let resultado = self.bajar(id, &mut orden).await;
        {
            let mut estado = bloquear(&self.interior.estado);
            estado.activas.remove(id);
            let mut partida = Vec::new();
            if let Some(entrada) = estado.entrada(id) {
                entrada.proceso = None;
                match resultado {
                    Ok(Some(puestos)) if puestos.len() > 1 => {
                        partida = entrada.capitulos(&puestos);
                    }
                    Ok(Some(puestos)) => {
                        let Some((ruta, tamano)) = puestos.into_iter().next() else {
                            return;
                        };
                        entrada.detener(EstadoDescarga::Completada, None);
                        entrada.progreso = 100.0;
                        entrada.tamano = Some(tamano);
                        if let Some(nombre) = ruta.file_stem() {
                            entrada.nombre = nombre.to_string_lossy().into_owned();
                        }
                        entrada.ruta_final = Some(ruta);
                    }
                    // Quien la paró ya dejó puesto su estado.
                    Ok(None) => {
                        entrada.fase = None;
                        // Una grabación parada antes de que llegara nada.
                        if entrada.estado == EstadoDescarga::Descargando {
                            entrada.detener(EstadoDescarga::Pausada, None);
                        }
                    }
                    Err(fallo) => {
                        if entrada.estado == EstadoDescarga::Descargando {
                            let causa = fallo.causa;
                            entrada.estado = EstadoDescarga::Error;
                            entrada.fallo = Some(fallo.texto);
                            entrada.velocidad = None;
                            entrada.restante = None;
                            entrada.fase = None;
                            entrada.espera_auto = causa;
                            if causa.is_some() {
                                entrada.reintentos_espera =
                                    entrada.reintentos_espera.saturating_add(1);
                                entrada.proximo_reintento = Some(
                                    Instant::now()
                                        + espera_reintento(causa, entrada.reintentos_espera),
                                );
                            } else {
                                entrada.proximo_reintento = None;
                                entrada.reintentos_espera = 0;
                            }
                        }
                    }
                }
            }
            // Cada capítulo pasa a ser una más, en el sitio de la que se pidió.
            if let Some(i) = estado.entradas.iter().position(|e| e.id == id)
                && !partida.is_empty()
            {
                let nuevas: Vec<String> = partida.iter().map(|e| e.id.clone()).collect();
                estado.entradas.splice(i..=i, partida);
                let mut vistas = std::collections::HashSet::new();
                // Al repetirlo, las de antes con el mismo identificador sobran.
                estado
                    .entradas
                    .retain(|e| !nuevas.contains(&e.id) || vistas.insert(e.id.clone()));
            }
            self.apuntar(&estado);
        }
        self.despachar();
    }

    pub(super) fn fijar_fase(&self, id: &str, fase: Fase) {
        if let Some(entrada) = bloquear(&self.interior.estado).entrada(id) {
            entrada.fase = Some(fase);
            entrada.velocidad = None;
            entrada.restante = None;
        }
    }

    pub(super) fn anotar(&self, id: &str, avance: &Avance, velocidad: Option<u64>, fase: Fase) {
        let mut estado = bloquear(&self.interior.estado);
        let Some(entrada) = estado.entrada(id) else {
            return;
        };
        let (bajado, total) = (avance.bajado(), avance.total());
        entrada.fase = Some(fase);
        entrada.velocidad = velocidad;
        if matches!(fase, Fase::Grabando(_)) {
            // Lo que lleva: lo que falte no lo sabe nadie.
            entrada.tamano = Some(bajado);
            entrada.restante = None;
            return;
        }
        entrada.restante = total
            .zip(velocidad)
            .and_then(|(t, v)| t.saturating_sub(bajado).checked_div(v));
        if let Some(total) = total {
            entrada.tamano = Some(total);
            // El 100 % se reserva para cuando el archivo está en su sitio.
            let parte = (bajado as f64 / total as f64 * 100.0).clamp(0.0, 99.0);
            entrada.progreso = entrada.progreso.max(parte);
        }
    }
}
