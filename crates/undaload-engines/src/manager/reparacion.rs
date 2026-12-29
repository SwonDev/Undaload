//! Qué va mal y cómo se arregla solo.

use std::path::{Path, PathBuf};
use std::sync::PoisonError;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use super::EngineManager;
use super::altas::ESPERA_METADATOS;
use crate::Result;
use crate::componentes::Componente;
use crate::engine::{EngineKind, EstadoDescarga};
use crate::rqbit::{RqbitEngine, leer_torrent_seguro};
use crate::salud::{self, Arreglo, Averia, CausaFallo};
use crate::store::{Apertura, Descarga};

/// Espera base al relanzar un `amuled` caído (crece exponencialmente).
const BACKOFF_AMULED_BASE: Duration = Duration::from_secs(5);
/// Espera máxima al relanzar `amuled`.
const BACKOFF_AMULED_MAX: Duration = Duration::from_secs(300);
/// Lo que se espera una respuesta de `amuled`.
const ESPERA_AMULED: Duration = Duration::from_secs(8);
/// Espera tras no poder rehacer la base.
const ENTRE_RESCATES: Duration = Duration::from_secs(600);

/// Lo que se espera a que una sesión parada deje de escuchar.
const ESPERA_PUERTO: Duration = Duration::from_secs(3);

impl EngineManager {
    /// Diagnostica averías del gestor sin modificar nada.
    #[cfg(test)]
    pub async fn salud(&self) -> Vec<Averia> {
        self.inspeccionar_y_reparar(false).await
    }

    /// Diagnostica y repara automáticamente todas las averías detectadas.
    pub async fn reparar(&self) -> Vec<Averia> {
        // Quien llega segundo encuentra el arreglo hecho, no a medias.
        let _turno = self.inner.reparacion.lock().await;
        if self.exigir_abierta().is_err() {
            return Vec::new();
        }
        self.renovar_bloqueo_si_toca();
        self.inspeccionar_y_reparar(true).await
    }

    /// Como [`Self::reparar`] cuando lo pide la persona: lo que esperaba su turno se intenta ya.
    pub async fn reparar_ya(&self) -> Vec<Averia> {
        *self
            .inner
            .rescate_fallido
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
        self.inner
            .amule_backoff
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .proximo_intento = None;
        let gestor = self.gestor_de_componentes();
        if let Some(gestor) = gestor {
            gestor.arreglar_averiados(true).await;
        }
        self.reparar().await
    }

    pub(super) fn gestor_de_componentes(&self) -> Option<crate::componentes::GestorComponentes> {
        self.inner
            .componentes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// La de descargas, si ya se ha usado: que falte una que aún no se ha creado no es una avería.
    fn carpeta_por_revisar(&self) -> Option<std::path::PathBuf> {
        let suya = self.inner.rqbit_carpeta.clone();
        suya.filter(|_| !self.carpeta_por_estrenar())
    }

    /// ¿Está `amuled` en marcha y lleva un rato sin contestar? Si solo se mirase que existe, uno colgado
    /// pasaría por bueno para siempre.
    async fn amuled_colgado(&self) -> bool {
        let Some(cliente) = self.inner.amule_cliente.lock().await.clone() else {
            return false;
        };
        let contesta = tokio::time::timeout(ESPERA_AMULED, cliente.conexion())
            .await
            .is_ok_and(|r| r.is_ok());
        self.inner
            .amule_backoff
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .apuntar(contesta, Instant::now())
    }

    async fn inspeccionar_y_reparar(&self, arreglar: bool) -> Vec<Averia> {
        let mut averias = Vec::new();

        // 1. Base de datos SQLite corrupta.
        averias.extend(self.revisar_base(arreglar));
        if arreglar {
            self.registrar_lo_que_falte().await;
        }

        // 2. Volumen externo desconectado, carpeta de descargas borrada o de solo lectura.
        let mut destino_listo = true;
        if let Some(ref carpeta) = self.carpeta_por_revisar() {
            if let Some(nombre) = salud::volumen_ausente(carpeta) {
                destino_listo = false;
                averias.push(Averia {
                    que: CausaFallo::VolumenDesconectado.mensaje_usuario(Some(carpeta)),
                    arreglada: false,
                    accion: Some(Arreglo::EsperarVolumen(nombre)),
                });
            } else if !carpeta.exists() {
                let ok = if arreglar {
                    salud::crear_carpeta_segura(carpeta).is_ok()
                } else {
                    false
                };
                destino_listo = ok;
                averias.push(Averia {
                    que: if ok {
                        "La carpeta de descargas no estaba".to_owned()
                    } else {
                        CausaFallo::CarpetaAusente.mensaje_usuario(Some(carpeta))
                    },
                    arreglada: ok,
                    accion: Some(Arreglo::RecrearCarpetaDescargas),
                });
            } else if salud::carpeta_escribible(carpeta) == Err(CausaFallo::CarpetaSoloLectura) {
                destino_listo = false;
                averias.push(Averia {
                    que: CausaFallo::CarpetaSoloLectura.mensaje_usuario(Some(carpeta)),
                    arreglada: false,
                    accion: Some(Arreglo::RevisarPermisos(
                        carpeta.to_string_lossy().into_owned(),
                    )),
                });
            }
        }

        // 3. Sesión de librqbit dañada.
        if let Some(ref sesion) = self.inner.rqbit_sesion
            && let Some(motivo) = salud::sesion_rqbit_corrupta(sesion)
        {
            let mut ok = false;
            let mut motivo = motivo;
            if arreglar {
                match self.reconstruir_sesion_rqbit(sesion).await {
                    Ok(()) => ok = true,
                    Err(e) => motivo = format!("{motivo}; {}", crate::fallos::causa(&e)),
                }
            }
            averias.push(Averia {
                que: motivo,
                arreglada: ok,
                accion: Some(Arreglo::ReconstruirSesionRqbit),
            });
        }

        // La VPN se cortó y ha vuelto con otra dirección.
        if self.rqbit_actual().is_some_and(|m| m.interfaz_renovada()) {
            let ok = arreglar && self.reiniciar_rqbit().await.is_ok();
            averias.push(Averia {
                que: "La VPN ha cambiado de dirección y los torrents no la siguen".to_string(),
                arreglada: ok,
                accion: None,
            });
        }

        // Nadie contesta en el puerto que se tiene anunciado.
        if self.escucha_caida().await {
            let ok = arreglar && self.reiniciar_rqbit().await.is_ok();
            averias.push(Averia {
                que: "Los torrents han dejado de recibir conexiones".to_string(),
                arreglada: ok,
                accion: None,
            });
        }

        // 4. Puerto configurado ocupado.
        let puerto_conf = self
            .inner
            .rqbit_red
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .puerto;
        // Mientras se abre la sesión, el puerto lo ocupa ella.
        let abriendo = self.inner.rqbit_init.try_lock().is_err();
        // Mirarlo es escuchar en él un instante: hasta el primer torrent no se usa, y el cortafuegos preguntaría.
        if puerto_conf != 0 && !abriendo && !self.red_por_estrenar() {
            let propio = self.puerto_escucha();
            let ocupado_externo = propio != Some(puerto_conf)
                && std::net::TcpListener::bind((crate::rqbit::anfitrion(), puerto_conf)).is_err();
            if ocupado_externo {
                let mut ok = false;
                if arreglar {
                    self.inner
                        .rqbit_red
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .puerto = 0;
                    ok = self.reiniciar_rqbit().await.is_ok();
                }
                averias.push(Averia {
                    que: format!(
                        "Otro programa ha cogido el puerto {puerto_conf}, que usan los torrents"
                    ),
                    arreglada: ok,
                    accion: Some(Arreglo::CambiarPuerto),
                });
            }
        }

        // 5. Disco lleno (para lo que escribe en él) / espacio recuperado (lo retoma).
        averias.extend(self.revisar_sitio(arreglar).await);

        // 6. Proceso amuled propio muerto (relanza con espera creciente).
        let amuled_muerto = {
            let mut g = self.inner.amule_propio.lock().await;
            match g.as_mut() {
                Some(d) => !d.vivo(),
                None => false,
            }
        };
        let propio = self.inner.amule_propio.lock().await.is_some();
        let colgado = arreglar && propio && !amuled_muerto && self.amuled_colgado().await;
        if colgado && let Some(mut d) = self.inner.amule_propio.lock().await.take() {
            // A uno parado no le llega que se cierre: hay que insistir.
            d.detener_ya().await;
        }
        if amuled_muerto || colgado {
            let mut ok = false;
            if arreglar {
                let listo_reintentar = {
                    let b = self
                        .inner
                        .amule_backoff
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner);
                    b.proximo_intento.is_none_or(|t| Instant::now() >= t)
                };
                if listo_reintentar {
                    *self.inner.amule_cliente.lock().await = None;
                    *self.inner.amule_propio.lock().await = None;
                    match self.activar_amule(|_| {}).await {
                        Ok(()) => ok = true,
                        Err(_) => {
                            let mut b = self
                                .inner
                                .amule_backoff
                                .lock()
                                .unwrap_or_else(PoisonError::into_inner);
                            let mult = 1u32.checked_shl(b.intentos.min(6)).unwrap_or(64);
                            let espera = BACKOFF_AMULED_BASE
                                .saturating_mul(mult)
                                .min(BACKOFF_AMULED_MAX);
                            b.intentos = b.intentos.saturating_add(1);
                            b.proximo_intento = Some(Instant::now() + espera);
                        }
                    }
                }
            }
            averias.push(Averia {
                que: if colgado {
                    "eD2k ha dejado de contestar"
                } else {
                    "eD2k se ha parado"
                }
                .to_string(),
                arreglada: ok,
                accion: Some(Arreglo::RelanzarAmuled),
            });
        }

        // 7. Apartado por el aMule de la misma persona: vuelve en cuanto lo cierre.
        if self.inner.ed2k_espera.load(Ordering::Relaxed) {
            if let Some(otro) = self.el_mismo_abierto() {
                averias.push(Averia {
                    que: format!(
                        "eD2k espera a que cierres {otro}: en la red eres la misma persona"
                    ),
                    arreglada: false,
                    accion: None,
                });
            } else if arreglar {
                // Si no arranca, dentro de un minuto se intenta otra vez.
                let _ = self.activar_amule(|_| {}).await;
            }
        }

        // 8. Torrents en error (recomprobar piezas solo cuando el disco esté listo).
        if let Some(motor) = self.rqbit_actual() {
            for (hash, motivo) in motor.torrents_en_error() {
                // Lo de la persona no se arregla: si no coincide, es que lo ha cambiado. No es una avería.
                if self.inner.store.es_compartido_propio(&hash).unwrap_or(true) {
                    if arreglar && self.ha_vuelto_a_cambiar(&hash) {
                        // Si sigue sin ser el mismo, se queda como estaba.
                        let _ = motor.recomprobar(&hash).await;
                    }
                    continue;
                }
                // Ni lo que ha tocado la persona después de tenerlo entero.
                if self.respetar_lo_tocado(&motor, &hash, arreglar).await {
                    continue;
                }
                // Cada uno mira su disco: puede ir a otro que el de las descargas.
                let suya = motor.carpeta_de(&hash);
                let general = self.inner.rqbit_carpeta.as_deref();
                let en_la_general = suya
                    .as_deref()
                    .zip(general)
                    .is_none_or(|(suya, general)| suya.starts_with(general));
                let disco = suya.as_deref().and_then(salud::volumen_ausente);
                let listo = disco.is_none() && (destino_listo || !en_la_general);
                let ok = arreglar
                    && listo
                    && self.hay_sitio_para(&hash)
                    && motor.recomprobar(&hash).await.is_ok();
                averias.push(Averia {
                    que: motivo,
                    arreglada: ok,
                    accion: Some(match disco {
                        Some(disco) => Arreglo::EsperarVolumen(disco),
                        None => Arreglo::RecomprobarTorrent(hash),
                    }),
                });
            }
        }

        // 10. Descargas directas y vídeos en espera automática (disco, permisos, espacio o red).
        if arreglar {
            if let Some(dir) = self.directas_instancia() {
                dir.reanudar_en_espera();
            }
            if let Some(videos) = self.videos_instancia() {
                videos.reanudar_en_espera();
            }
        }

        // 9. Componentes gestionados: lo que falló y lo que ha dejado de ir con la app abierta.
        if let Some(gestor) = self.gestor_de_componentes() {
            for (componente, motivo) in gestor.averiados() {
                averias.push(Averia {
                    que: format!("No va {}: {motivo}", en_llano(componente)),
                    arreglada: false,
                    accion: Some(Arreglo::RepararComponente(componente)),
                });
            }
            if arreglar {
                // Volver a bajar uno puede llevar minutos: lo demás no espera, y la lista tampoco.
                tokio::spawn(async move { gestor.arreglar_averiados(false).await });
            }
        }

        averias
    }

    /// Aparta la lista dañada de la sesión y pone la de antes del último cambio, si esa se entiende.
    ///
    /// Ese cambio pudo ser quitar un torrent o uno de sus archivos: manda lo que diga el registro, que
    /// se escribe aparte. Con el registro también perdido vale la lista tal cual.
    fn volver_a_la_lista_anterior(&self, sesion: &Path) -> bool {
        let Ok(anterior) = std::fs::read(sesion.join(librqbit::SESSION_PREVIOUS)) else {
            return false;
        };
        let Ok(mut anterior) = serde_json::from_slice::<serde_json::Value>(&anterior) else {
            return false;
        };
        let Some(torrents) = anterior["torrents"].as_object_mut() else {
            return false;
        };
        let store = &self.inner.store;
        let registrados = store.listar().unwrap_or_default();
        if registrados.iter().any(|d| d.motor == EngineKind::Rqbit) {
            torrents.retain(|_, t| {
                let ficha = registrados
                    .iter()
                    .find(|d| t["info_hash"].as_str() == Some(&d.infohash));
                if let Some(d) = ficha {
                    if let Ok(elegidos) = store.seleccion(&d.infohash) {
                        t["only_files"] = elegidos.into();
                    }
                    t["is_paused"] = en_pausa(d).into();
                }
                ficha.is_some()
            });
        }
        let lista = sesion.join("session.json");
        // Sin `.json`: lo apartado no se vuelve a revisar.
        let aparte = salud::nombre_libre(&sesion.join("session"), APARTADA);
        std::fs::rename(&lista, aparte).is_ok()
            && crate::guardado::guardar(&lista, anterior.to_string().as_bytes()).is_ok()
    }

    /// Vuelve a dar de alta los torrents que están en el registro y no en la sesión, si queda su
    /// `.torrent`: aquí o en una sesión que se apartó y no se acabó de reconstruir.
    pub(super) async fn reponer_perdidos(&self, motor: &RqbitEngine, sesion: &Path) {
        let faltan: Vec<Descarga> = self
            .inner
            .store
            .listar()
            .unwrap_or_default()
            .into_iter()
            .filter(|d| d.motor == EngineKind::Rqbit && motor.progreso_bytes(&d.infohash).is_none())
            .collect();
        if faltan.is_empty() {
            return;
        }
        let mut carpetas = vec![sesion.to_path_buf()];
        carpetas.extend(sesiones_apartadas(sesion));
        for d in faltan {
            let elegidos = self.inner.store.seleccion(&d.infohash).ok().flatten();
            let destino = destino_de(&d);
            // Sin sus nombres se buscarían los archivos por los que trae el `.torrent`.
            if let Ok(ajustes) = self.inner.store.ajustes_torrent(&d.infohash) {
                if let Some(nombre) = &ajustes.nombre {
                    motor.recordar_nombre(&d.infohash, nombre);
                }
                motor.recordar_renombres(&d.infohash, ajustes.renombres);
            }
            for carpeta in &carpetas {
                let guardado = carpeta.join(format!("{}.torrent", d.infohash));
                let Ok(bytes) = leer_torrent_seguro(&guardado).await else {
                    continue;
                };
                let alta = motor.agregar_bytes_eligiendo(
                    bytes,
                    destino.as_deref(),
                    true,
                    None,
                    en_pausa(&d),
                    elegidos.clone(),
                );
                if alta.await.is_ok() {
                    break;
                }
            }
        }
    }

    /// Sin la lista de la sesión ni su ficha en el registro, de un torrent solo queda su archivo.
    /// Vuelve en pausa: no se sabe dónde estaba ni qué se había descartado de él.
    async fn reponer_sin_ficha(&self, motor: &RqbitEngine, sesion: &Path, apartada: Option<&Path>) {
        for carpeta in [Some(sesion), apartada].into_iter().flatten() {
            for entrada in std::fs::read_dir(carpeta).into_iter().flatten().flatten() {
                let ruta = entrada.path();
                let infohash = ruta.file_stem().and_then(|n| n.to_str()).unwrap_or("");
                if ruta.extension().is_none_or(|e| e != "torrent")
                    || motor.progreso_bytes(infohash).is_some()
                    || !matches!(self.inner.store.obtener(infohash), Ok(None))
                {
                    continue;
                }
                if let Ok(bytes) = leer_torrent_seguro(&ruta).await {
                    // Si no entra, sigue sin ficha y la siguiente reparación lo vuelve a intentar.
                    let _ = motor
                        .agregar_bytes_eligiendo(bytes, None, true, None, true, None)
                        .await;
                }
            }
        }
    }

    /// Lo que tienen los motores de la app y no está en el registro: pasa cuando la base se ha rehecho
    /// sin parte de lo suyo.
    async fn registrar_lo_que_falte(&self) {
        let mut motores = vec![EngineKind::Directa, EngineKind::Video];
        if self.rqbit_actual().is_some() {
            motores.push(EngineKind::Rqbit);
        }
        // En un aMule que no es de la app hay cosas de la persona.
        if self.inner.amule_propio.lock().await.is_some() {
            motores.push(EngineKind::Amule);
        }
        for motor in motores {
            for fila in self.listar_de(motor).await.unwrap_or_default() {
                let id = &fila.infohash;
                if !matches!(self.inner.store.obtener(id), Ok(None)) {
                    continue;
                }
                // Sin ficha, la siguiente reparación la vuelve a apuntar.
                let _ = self.inner.store.alta(&Descarga {
                    infohash: id.clone(),
                    nombre: fila.nombre.clone(),
                    motor,
                    estado: fila.estado,
                    progreso: fila.progreso,
                    tamano: fila.tamano,
                    ruta: fila.ruta.as_ref().map(|r| r.to_string_lossy().into_owned()),
                });
                // Si la estaban quitando ahora mismo, no se le devuelve la ficha.
                let sigue = self
                    .listar_de(motor)
                    .await
                    .is_ok_and(|f| f.iter().any(|f| f.infohash == *id));
                if !sigue {
                    // Una ficha de más se puede quitar a mano.
                    let _ = self.inner.store.quitar(id);
                }
            }
        }
    }

    /// Una base sana se copia una vez al día; una dañada se rehace.
    fn revisar_base(&self, arreglar: bool) -> Option<Averia> {
        let store = &self.inner.store;
        match store.dano() {
            Ok(None) => {
                if arreglar {
                    // Sin sitio para la copia sigue valiendo la de otro día.
                    let _ = store.copiar_si_toca();
                }
                return None;
            }
            Ok(Some(_)) => {}
            // No es un daño: rehacerla no lo arregla.
            Err(e) => {
                return Some(Averia {
                    que: format!(
                        "No se puede leer la lista de descargas: {}",
                        crate::fallos::causa(&e)
                    ),
                    arreglada: false,
                    accion: None,
                });
            }
        }
        let mut que = "Tu lista de descargas está dañada".to_owned();
        let mut arreglada = false;
        let mut intento = self
            .inner
            .rescate_fallido
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        // Cada intento copia la base entera: si acaba de fallar, se espera.
        if arreglar && intento.is_none_or(|t| t.elapsed() >= ENTRE_RESCATES) {
            match store.recuperar_base() {
                Ok(apertura) => {
                    arreglada = true;
                    *intento = None;
                    *self
                        .inner
                        .rescatada
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner) = apertura;
                }
                Err(e) => {
                    *intento = Some(Instant::now());
                    que = format!(
                        "{que} y no se ha podido arreglar, aunque no se ha perdido nada: {}",
                        crate::fallos::causa(&e)
                    );
                }
            }
        }
        Some(Averia {
            que,
            arreglada,
            accion: Some(Arreglo::RecuperarBaseDatos),
        })
    }

    /// Cómo quedó la base si se ha rehecho con la app abierta. Se dice una sola vez.
    #[must_use]
    pub fn base_rescatada(&self) -> Option<Apertura> {
        self.inner
            .rescatada
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    pub(super) async fn reconstruir_sesion_rqbit(&self, sesion: &Path) -> Result<()> {
        // Nadie puede abrir otra sesión mientras tanto, y la de antes se para antes de apartar su
        // carpeta: seguiría escribiendo en ella.
        let _init = self.inner.rqbit_init.lock().await;
        // Si no se va a poder abrir otra, no se toca la que hay.
        self.exigir_salida()?;
        self.parar_sesion().await;
        // Con la lista de antes del último cambio no hay que dar de alta nada: si le falta alguno, lo
        // repone `crear_rqbit`.
        let apartada = if self.volver_a_la_lista_anterior(sesion) {
            None
        } else {
            let respaldo = salud::nombre_libre(sesion, APARTADA);
            if sesion.exists() {
                std::fs::rename(sesion, &respaldo)?;
            }
            Some(respaldo)
        };
        let abrir = async {
            tokio::fs::create_dir_all(sesion).await?;
            self.crear_rqbit().await
        };
        let motor = match abrir.await {
            Ok(motor) => motor,
            Err(e) => {
                // Sin sesión nueva no se aparta la de antes: es lo único que queda de los torrents.
                if let Some(respaldo) = &apartada
                    && respaldo.exists()
                {
                    let _ = std::fs::remove_dir_all(sesion);
                    let _ = std::fs::rename(respaldo, sesion);
                }
                return Err(e);
            }
        };
        self.reponer_sin_ficha(&motor, sesion, apartada.as_deref())
            .await;
        // Los datos de cada uno siguen en la copia apartada; solo sin ellos hay que pedirlos a la red.
        let mut a_la_red = Vec::new();
        for d in self.inner.store.listar()? {
            if d.motor == EngineKind::Rqbit
                && d.infohash.len() == 40
                // Lo de la persona no se le pide a nadie: lo tiene ella.
                && !self.inner.store.es_compartido_propio(&d.infohash)?
                && motor.progreso_bytes(&d.infohash).is_none()
            {
                let elegidos = self.inner.store.seleccion(&d.infohash)?;
                a_la_red.push((destino_de(&d), en_pausa(&d), elegidos, d));
            }
        }
        self.restaurar_prioridades_en(&motor).await;
        self.aplicar_ajustes(&motor).await;
        *self.inner.rqbit_cache.write().await = Some(motor.clone());
        // Lo demás puede tardar minutos: la app ya puede trabajar con lo recuperado.
        drop(_init);
        let mut altas = tokio::task::JoinSet::new();
        for (destino, pausada, elegidos, d) in a_la_red {
            let motor = motor.clone();
            let enlace = self.magnet_de(&d.infohash);
            altas.spawn(async move {
                // Con algo descartado entra parada: que no baje lo que no se quería.
                let parada = pausada || elegidos.is_some();
                let alta = tokio::time::timeout(
                    ESPERA_METADATOS,
                    motor.agregar_magnet_con_pausa(&enlace, destino.as_deref(), true, parada),
                )
                .await;
                if !matches!(alta, Ok(Ok(_))) {
                    return Some(d.nombre);
                }
                if let Some(elegidos) = elegidos {
                    if motor.elegir_archivos(&d.infohash, &elegidos).await.is_err() {
                        return Some(d.nombre);
                    }
                    if !pausada && motor.retomar(&d.infohash).await.is_err() {
                        return Some(d.nombre);
                    }
                }
                None
            });
        }
        let perdidas: Vec<String> = altas.join_all().await.into_iter().flatten().collect();
        self.aplicar_ajustes(&motor).await;
        if !perdidas.is_empty() {
            return Err(format!("no se pudieron recuperar: {}", perdidas.join(", ")).into());
        }
        Ok(())
    }

    /// ¿Debería estar escuchando y no lo está? Atada a una VPN no se puede llamar desde aquí.
    async fn escucha_caida(&self) -> bool {
        if self.interfaz_vpn().is_some() {
            return false;
        }
        let Some(puerto) = self.puerto_escucha() else {
            return false;
        };
        let llamar = tokio::net::TcpStream::connect(("127.0.0.1", puerto));
        // Solo un rechazo lo demuestra: con el Mac muy cargado puede tardar en contestar.
        tokio::time::timeout(Duration::from_secs(1), llamar)
            .await
            .is_ok_and(|r| r.is_err_and(|e| e.kind() == std::io::ErrorKind::ConnectionRefused))
    }

    pub(super) async fn reiniciar_rqbit(&self) -> Result<()> {
        // Quien pregunte entretanto espera a la nueva en vez de abrir otra.
        let _init = self.inner.rqbit_init.lock().await;
        self.parar_sesion().await;
        if self.en_espera() {
            return Ok(());
        }
        let motor = self.crear_rqbit().await?;
        self.restaurar_prioridades_en(&motor).await;
        *self.inner.rqbit_cache.write().await = Some(motor);
        Ok(())
    }

    /// Para la sesión y espera a que suelte su puerto: la siguiente escucharía en otro. Con el
    /// cerrojo de inicio cogido.
    pub(super) async fn parar_sesion(&self) {
        self.guardar_i2p(None);
        let Some(motor) = self.inner.rqbit_cache.write().await.take() else {
            return;
        };
        self.buscar_otra_vez();
        let puerto = motor.puerto_escucha();
        motor.session().stop().await;
        drop(motor);
        let Some(puerto) = puerto else { return };
        let limite = Instant::now() + ESPERA_PUERTO;
        while Instant::now() < limite
            && std::net::TcpListener::bind((crate::rqbit::anfitrion(), puerto)).is_err()
        {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

/// Cómo se nombra un componente a quien no tiene por qué saber qué es ClamAV.
fn en_llano(componente: Componente) -> &'static str {
    match componente {
        Componente::Amule => "eD2k",
        Componente::Antivirus => "el antivirus",
        Componente::Firmas => "la lista de virus del antivirus",
        Componente::Reproductor => "el reproductor",
        Componente::Extractor | Componente::Javascript => "lo que descarga los vídeos",
        Componente::Conversor | Componente::Medidor => "lo que une y convierte los vídeos",
        Componente::Galerias => "lo que lee las galerías de imágenes",
        Componente::Manos => "lo que maneja otras apps",
        Componente::Ojos => "lo que lee webs para Undine",
        Componente::Apuntes => "donde Undine apunta lo que recuerda de ti",
        Componente::I2p => "el router de I2P",
    }
}

/// Cómo se llama la copia de una sesión que se aparta: `sesion.danada-1797935748`.
const APARTADA: &str = "danada";

/// Las sesiones que se apartaron por dañadas, la última primero.
fn sesiones_apartadas(sesion: &Path) -> Vec<PathBuf> {
    let (Some(padre), Some(nombre)) = (sesion.parent(), sesion.file_name()) else {
        return Vec::new();
    };
    let inicio = format!("{}.{APARTADA}-", nombre.to_string_lossy());
    let mut apartadas: Vec<PathBuf> = std::fs::read_dir(padre)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(&inicio))
        .map(|e| e.path())
        .collect();
    apartadas.sort();
    apartadas.reverse();
    apartadas
}

/// De un solo archivo se guarda el archivo; al motor se le da su carpeta.
fn destino_de(d: &Descarga) -> Option<PathBuf> {
    let ruta = d.ruta.as_deref().map(PathBuf::from)?;
    if ruta.is_file() {
        ruta.parent().map(Path::to_path_buf)
    } else {
        Some(ruta)
    }
}

fn en_pausa(d: &Descarga) -> bool {
    matches!(d.estado, EstadoDescarga::Pausada | EstadoDescarga::EnCola)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compartir::OpcionesCompartir;
    use crate::manager::pruebas::gestor;
    use crate::rqbit::OpcionesRed;
    use crate::store::Store;

    #[tokio::test]
    async fn salud_y_reparar_arreglan_carpeta_sesion_y_sqlite() {
        let base = std::env::temp_dir().join(format!("undaload-mgr-salud-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let descargas = base.join("descargas");
        let sesion = base.join("sesion");
        std::fs::create_dir_all(&sesion).expect("sesion");
        // No creamos `descargas` para simular carpeta borrada.
        std::fs::write(sesion.join("estado.json"), b"{corrupto").expect("json roto");

        let db_path = base.join("undaload.sqlite");
        let store = Store::abrir(&db_path).expect("abrir");
        let manager = EngineManager::nueva(store).con_rqbit_persistente(&descargas, &sesion);

        let detectadas = manager.salud().await;
        assert!(
            detectadas
                .iter()
                .any(|a| a.accion == Some(Arreglo::RecrearCarpetaDescargas) && !a.arreglada)
        );
        assert!(
            detectadas
                .iter()
                .any(|a| a.accion == Some(Arreglo::ReconstruirSesionRqbit) && !a.arreglada)
        );

        let reparadas = manager.reparar().await;
        assert!(descargas.is_dir());
        assert!(
            reparadas
                .iter()
                .any(|a| a.accion == Some(Arreglo::RecrearCarpetaDescargas) && a.arreglada)
        );
        assert!(
            reparadas
                .iter()
                .any(|a| a.accion == Some(Arreglo::ReconstruirSesionRqbit) && a.arreglada)
        );
        assert!(salud::sesion_rqbit_corrupta(&sesion).is_none());

        let _ = std::fs::remove_dir_all(&base);
    }

    /// Que otro programa la tenga cogida no es que esté dañada: rehacerla sería peor.
    #[tokio::test(flavor = "multi_thread")]
    async fn una_base_cogida_por_otro_no_se_rehace_y_vuelve_sola() {
        let base = std::env::temp_dir().join(format!("undaload-mgr-cogida-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("base");
        let db = base.join("undaload.db");
        let manager = EngineManager::nueva(Store::abrir(&db).expect("abrir"));
        let otro = rusqlite::Connection::open(&db).expect("otro");
        otro.execute_batch("BEGIN EXCLUSIVE").expect("la coge");
        let averias = manager.reparar().await;
        assert!(averias.len() == 1 && !averias[0].arreglada, "{averias:?}");
        assert_eq!(averias[0].accion, None);
        assert!(manager.base_rescatada().is_none());
        otro.execute_batch("ROLLBACK").expect("la suelta");
        assert_eq!(manager.reparar().await, []);
        drop(otro);
        let copias = std::fs::read_dir(&base).expect("leer").flatten();
        let danadas = copias.filter(|e| e.file_name().to_string_lossy().contains("danada"));
        assert_eq!(danadas.count(), 0);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_amuled_se_le_da_por_colgado_tras_varios_silencios_y_no_por_uno() {
        use crate::manager::BackoffAmuled;
        let empieza = Instant::now();
        let a_los = |s: u64| empieza + Duration::from_secs(s);
        let mut b = BackoffAmuled::default();
        // Muchas preguntas seguidas en un rato corto es que el Mac va cargado.
        assert!((0..9).all(|i| !b.apuntar(false, a_los(i))));
        assert!(b.apuntar(false, a_los(61)));
        // En cuanto contesta se empieza de cero.
        assert!(!b.apuntar(true, a_los(62)));
        assert!(!b.apuntar(false, a_los(200)));
        assert!(!b.apuntar(false, a_los(261)), "van dos");
        assert!(b.apuntar(false, a_los(262)));
    }

    /// Con el `amuled` de verdad, en una carpeta aparte: se le congela y tiene que relevarse solo.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "en vivo: arranca amuled y tarda más de un minuto"]
    async fn en_vivo_un_amuled_congelado_se_cambia_por_otro() {
        let base = std::env::temp_dir().join(format!("undaload-congelado-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("base");
        let base = base.canonicalize().expect("base");
        let manager = gestor(&base.join("descargas")).con_amule_propio(&base.join("amule"));
        manager.activar_amule(|_| {}).await.expect("arranca");
        let config = base.join("amule/config");
        let suyos = || -> Vec<u32> {
            let salida = std::process::Command::new("/usr/bin/pgrep")
                .arg("-f")
                .arg(format!("MacOS/amuled -c {}", config.display()))
                .output()
                .expect("pgrep");
            String::from_utf8_lossy(&salida.stdout)
                .lines()
                .filter_map(|l| l.parse().ok())
                .collect()
        };
        let antes = suyos();
        assert!(!antes.is_empty());
        let de_amuled = |averias: Vec<Averia>| {
            averias
                .into_iter()
                .find(|a| a.accion == Some(Arreglo::RelanzarAmuled))
        };
        assert_eq!(de_amuled(manager.reparar().await), None, "va bien");
        for pid in &antes {
            let _ = std::process::Command::new("/bin/kill")
                .args(["-STOP", &pid.to_string()])
                .status();
        }
        let congelado = Instant::now();
        let averia = loop {
            if let Some(averia) = de_amuled(manager.reparar().await) {
                break averia;
            }
            assert!(congelado.elapsed() < Duration::from_secs(150), "no se nota");
            tokio::time::sleep(Duration::from_secs(10)).await;
        };
        println!("relevado en {:?}: {averia:?}", congelado.elapsed());
        assert!(averia.arreglada, "{averia:?}");
        let despues = suyos();
        assert!(!despues.is_empty() && despues.iter().all(|p| !antes.contains(p)));
        assert_eq!(de_amuled(manager.reparar().await), None);
        manager.cerrar_procesos().await;
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn toda_averia_ofrece_algo_y_se_entiende() {
        let de = |accion| {
            Averia {
                que: String::new(),
                arreglada: false,
                accion,
            }
            .remedio()
        };
        use crate::salud::Remedio;
        assert_eq!(de(None), Remedio::Arreglar);
        assert_eq!(de(Some(Arreglo::RecuperarBaseDatos)), Remedio::Arreglar);
        assert_eq!(de(Some(Arreglo::PausarPorDiscoLleno)), Remedio::HacerSitio);
        assert_eq!(
            de(Some(Arreglo::EsperarVolumen("Fotos".to_owned()))),
            Remedio::OtraCarpeta
        );
        assert_eq!(
            de(Some(Arreglo::RevisarPermisos("/a".to_owned()))),
            Remedio::VerCarpeta("/a".into())
        );
        for c in Componente::TODOS.into_iter().chain(Componente::VIDEO) {
            let dicho = en_llano(c).to_lowercase();
            for jerga in ["clamav", "mpv", "yt-dlp", "deno", "ffmpeg", "amuled"] {
                assert!(!dicho.contains(jerga), "{dicho}");
            }
        }
    }

    #[tokio::test]
    async fn una_base_danada_en_marcha_se_rehace_y_se_dice_una_vez() {
        let base = std::env::temp_dir().join(format!("undaload-mgr-dbcor-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("base");
        let db = base.join("undaload.db");
        let store = Store::abrir(&db).expect("abrir");
        // Muchas, para que el daño caiga en ellas y no en lo que hace falta para abrirla.
        for i in 0..3_000 {
            store
                .elegir(&format!("{i:040x}"), &[1, i])
                .expect("selección");
        }
        drop(store);
        let mut bytes = std::fs::read(&db).expect("leer");
        let mitad = bytes.len() / 4096 / 2 * 4096;
        bytes[mitad..mitad + 4096].fill(0xAA);
        std::fs::write(&db, &bytes).expect("dañar");
        let manager = EngineManager::nueva(Store::abrir(&db).expect("abrir"));

        let averias = manager.salud().await;
        assert!(averias.len() == 1 && !averias[0].arreglada, "{averias:?}");
        assert_eq!(std::fs::read(&db).expect("leer"), bytes, "mirar no cambia");
        let averias = manager.reparar().await;
        assert!(averias.len() == 1 && averias[0].arreglada, "{averias:?}");
        let Some(Apertura::Reparada(rescate)) = manager.base_rescatada() else {
            panic!("no se dice");
        };
        assert_eq!(
            std::fs::read(rescate.copia.expect("copia")).expect("leer"),
            bytes
        );
        assert!(rescate.filas > 500);
        assert!(manager.base_rescatada().is_none());
        assert!(manager.reparar().await.is_empty());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Con la sesión dañada, los torrents vuelven de la copia apartada, sin red y sin moverlos.
    #[tokio::test]
    async fn una_sesion_danada_se_recupera_de_sus_propios_torrents() {
        let base = std::env::temp_dir().join(format!("undaload-mgr-recup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (bajadas, sesion) = (base.join("bajadas"), base.join("sesion"));
        let pack = bajadas.join("Series/Temporada 1");
        std::fs::create_dir_all(&pack).expect("pack");
        std::fs::create_dir_all(&sesion).expect("sesion");
        for n in 1..=2 {
            std::fs::write(pack.join(format!("e{n}.mkv")), vec![n; 40_000]).expect("capítulo");
        }
        let origen = pack.clone();
        let generado = tokio::task::spawn_blocking(move || {
            crate::compartir::construir_torrent(&origen, &OpcionesCompartir::default())
        })
        .await
        .expect("join")
        .expect("construir");
        let hash = generado.infohash.clone();
        std::fs::write(sesion.join(format!("{hash}.torrent")), &generado.bytes).expect("torrent");
        std::fs::write(sesion.join("session.json"), "{roto").expect("json");
        let store = Store::en_memoria().expect("store");
        store
            .alta(&Descarga {
                infohash: hash.clone(),
                nombre: "Temporada 1".to_string(),
                motor: EngineKind::Rqbit,
                estado: EstadoDescarga::Pausada,
                progreso: 100.0,
                tamano: Some(80_000),
                ruta: Some(pack.to_string_lossy().into_owned()),
            })
            .expect("alta");
        store.elegir(&hash, &[1]).expect("selección");
        let manager = EngineManager::nueva(store).con_rqbit_persistente(&bajadas, &sesion);
        manager
            .reconstruir_sesion_rqbit(&sesion)
            .await
            .expect("reconstruir");
        let (salida, _) = manager
            .rqbit()
            .await
            .expect("motor")
            .rutas_archivos(&hash)
            .expect("vuelve a estar");
        assert_eq!(salida, pack);
        let elegidos = manager
            .rqbit()
            .await
            .expect("motor")
            .seleccion_actual(&hash)
            .expect("selección");
        assert_eq!(elegidos, Some(vec![1]), "lo descartado sigue descartado");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Una carpeta con dos torrents enteros en `bajadas` y dados de alta con su sesión en `sesion`.
    async fn con_dos_torrents(nombre: &str) -> (PathBuf, PathBuf, Vec<String>) {
        let base =
            std::env::temp_dir().join(format!("undaload-mgr-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let otro_sitio = base.join("otro sitio é");
        let manager = gestor(&base.join("bajadas"));
        let sesion = manager.inner.rqbit_sesion.clone().expect("sesión");
        let mut ids = Vec::new();
        for n in 0..2 {
            let obra = otro_sitio.join(format!("Obra {n}"));
            std::fs::create_dir_all(&obra).expect("obra");
            for parte in 0..2 {
                std::fs::write(obra.join(format!("p{parte}.mkv")), vec![n; 40_000]).expect("parte");
            }
            let origen = obra.clone();
            let generado = tokio::task::spawn_blocking(move || {
                crate::compartir::construir_torrent(&origen, &OpcionesCompartir::default())
            })
            .await
            .expect("join")
            .expect("construir");
            let torrent = base.join(format!("{n}.torrent"));
            std::fs::write(&torrent, &generado.bytes).expect("torrent");
            let id = manager
                .agregar_archivo_en(&torrent, Some(&otro_sitio))
                .await
                .expect("alta");
            ids.push(id);
        }
        manager.rqbit().await.expect("motor").session().stop().await;
        (base, sesion, ids)
    }

    fn reabierto(base: &Path, sesion: &Path, store: Store) -> EngineManager {
        EngineManager::nueva(store).con_rqbit_persistente(&base.join("bajadas"), sesion)
    }

    /// Sin nada legible en la base, los torrents de la sesión vuelven al registro.
    #[tokio::test]
    async fn con_la_base_de_cero_los_torrents_de_la_sesion_se_registran() {
        let (base, sesion, ids) = con_dos_torrents("decero").await;
        let manager = reabierto(&base, &sesion, Store::en_memoria().expect("store"));
        manager.rqbit().await.expect("motor");
        manager.reparar().await;
        for (n, id) in ids.iter().enumerate() {
            let ficha = manager.store().obtener(id).expect("leer").expect("ficha");
            assert_eq!(ficha.nombre, format!("Obra {n}"));
            assert!(ficha.ruta.expect("ruta").contains("otro sitio"));
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Con la lista de la sesión rota vale la de antes, que sabe dónde está cada uno; lo que se añadió
    /// después vuelve por su ficha.
    #[tokio::test]
    async fn una_lista_rota_se_cambia_por_la_anterior() {
        for vacia in [false, true] {
            let (base, sesion, ids) = con_dos_torrents("anterior").await;
            let lista = sesion.join("session.json");
            assert!(sesion.join(librqbit::SESSION_PREVIOUS).exists());
            std::fs::write(&lista, if vacia { "" } else { "{\"torrents\":{\"0\":{" })
                .expect("rota");
            let manager = reabierto(&base, &sesion, Store::en_memoria().expect("store"));
            let averias = manager.reparar().await;
            assert!(
                averias
                    .iter()
                    .any(|a| a.accion == Some(Arreglo::ReconstruirSesionRqbit) && a.arreglada),
                "{averias:?}"
            );
            let motor = manager.rqbit().await.expect("motor");
            for id in &ids {
                assert!(motor.progreso_bytes(id).is_some(), "falta {id}");
            }
            let (salida, _) = motor.rutas_archivos(&ids[0]).expect("rutas");
            assert!(salida.starts_with(base.join("otro sitio é")), "{salida:?}");
            assert!(manager.reparar().await.is_empty(), "una vez basta");
            assert_eq!(manager.store().listar().expect("listar").len(), 2);
            motor.session().stop().await;
            let _ = std::fs::remove_dir_all(&base);
        }
    }

    async fn abierto(manager: &EngineManager, ids: &[String]) -> u16 {
        let motor = manager.rqbit().await.expect("motor");
        for id in ids {
            assert!(motor.progreso_bytes(id).is_some(), "falta {id}");
        }
        motor.puerto_escucha().expect("escucha")
    }

    /// Rehacer la sesión mientras vuelve la red y otros preguntan por los torrents: una sola sesión
    /// cada vez, y la nueva en el puerto que ya está abierto en el router.
    #[tokio::test(flavor = "multi_thread")]
    async fn al_rehacer_la_sesion_se_conserva_el_puerto_y_nunca_hay_dos() {
        for con_lista in [true, false] {
            let (base, sesion, ids) = con_dos_torrents("mismopuerto").await;
            let puerto = std::net::TcpListener::bind((crate::rqbit::anfitrion(), 0))
                .and_then(|l| l.local_addr())
                .expect("puerto libre")
                .port();
            let manager = reabierto(&base, &sesion, Store::en_memoria().expect("store"))
                .con_opciones_red(OpcionesRed {
                    puerto,
                    ..OpcionesRed::default()
                });
            assert_eq!(abierto(&manager, &ids).await, puerto);
            manager.reparar().await;
            let vieja = manager.rqbit().await.expect("motor").session().clone();
            std::fs::write(sesion.join("session.json"), "{roto").expect("rota");
            if !con_lista {
                std::fs::remove_file(sesion.join(librqbit::SESSION_PREVIOUS)).expect("anterior");
            }
            let preguntar = async {
                for _ in 0..40 {
                    // Quien pregunta espera a la nueva: nunca abre otra ni se queda sin respuesta.
                    let motor = manager.rqbit().await.expect("siempre hay una");
                    assert_eq!(motor.puerto_escucha(), Some(puerto));
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            };
            let (averias, (), ()) = tokio::join!(manager.reparar(), manager.red_nueva(), preguntar);
            assert!(
                averias.iter().all(|a| a.arreglada),
                "{con_lista}: {averias:?}"
            );
            assert_eq!(abierto(&manager, &ids).await, puerto, "{con_lista}");
            let nueva = manager.rqbit().await.expect("motor").session().clone();
            assert!(!std::sync::Arc::ptr_eq(&vieja, &nueva), "es otra");
            assert!(
                vieja.cancellation_token().is_cancelled(),
                "la vieja, parada"
            );
            // Como mucho queda una copia apartada: no se ha rehecho dos veces.
            assert!(sesiones_apartadas(&sesion).len() <= 1);
            nueva.stop().await;
            let _ = std::fs::remove_dir_all(&base);
        }
    }

    /// Al cerrar no se aparta ni se abre ninguna sesión, y lo que pille a medias se termina al volver.
    #[tokio::test(flavor = "multi_thread")]
    async fn al_cerrar_no_se_rehace_la_sesion() {
        let (base, sesion, ids) = con_dos_torrents("cerrando").await;
        std::fs::remove_file(sesion.join(librqbit::SESSION_PREVIOUS)).expect("anterior");
        std::fs::write(sesion.join("session.json"), "{roto").expect("rota");
        let store = Store::abrir(&base.join("undaload.db")).expect("store");
        let manager = reabierto(&base, &sesion, store.clone());
        manager.cerrar().await;
        assert!(manager.reparar().await.is_empty());
        assert!(manager.reconstruir_sesion_rqbit(&sesion).await.is_err());
        assert!(manager.elegir_red(None).await.is_err());
        assert!(sesiones_apartadas(&sesion).is_empty() && manager.puerto_escucha().is_none());

        // Se cierra justo mientras se rehace, cada vez un poco más tarde.
        for tras in [0, 5, 20, 80] {
            let manager = reabierto(&base, &sesion, store.clone());
            let cerrar = async {
                tokio::time::sleep(Duration::from_millis(tras)).await;
                manager.cerrar().await;
            };
            tokio::join!(manager.reparar(), cerrar);
            assert!(manager.puerto_escucha().is_none(), "no queda nada abierto");
        }
        let manager = reabierto(&base, &sesion, store);
        manager.reparar().await;
        abierto(&manager, &ids).await;
        manager.reparar().await;
        assert_eq!(manager.store().listar().expect("listar").len(), 2);
        manager.cerrar().await;
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Con muchos torrents y la lista escribiéndose, el cierre cabe en lo que le deja la app, y al
    /// volver están todos sin tener que reparar nada.
    #[tokio::test(flavor = "multi_thread")]
    async fn con_muchos_torrents_el_cierre_cabe_en_su_tiempo() {
        const CUANTOS: usize = 60;
        let base = std::env::temp_dir().join(format!("undaload-cierre-60-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let sesion = base.join("sesion");
        std::fs::create_dir_all(&sesion).expect("sesión");
        std::fs::create_dir_all(base.join("bajadas")).expect("bajadas");
        let store = Store::abrir(&base.join("undaload.db")).expect("store");
        let manager = reabierto(&base, &sesion, store.clone());
        let mut ids = Vec::new();
        for n in 0..CUANTOS {
            let archivo = base.join(format!("{n}.bin"));
            std::fs::write(&archivo, vec![n as u8 + 1; 20_000]).expect("archivo");
            let suyo = manager.compartir(&archivo, OpcionesCompartir::default());
            ids.push(suyo.await.expect("compartir").infohash);
        }
        // Un corte anterior dejó la lista y la de antes en el mismo archivo.
        let anterior = sesion.join(librqbit::SESSION_PREVIOUS);
        std::fs::remove_file(&anterior).expect("anterior");
        std::fs::hard_link(sesion.join("session.json"), &anterior).expect("enlace");

        // La persona acaba de pausar varios: cada uno reescribe la lista mientras se cierra.
        let pausas: Vec<_> = ids[..20]
            .iter()
            .map(|id| {
                let (manager, id) = (manager.clone(), id.clone());
                tokio::spawn(async move { manager.pausar(&id).await.is_ok() })
            })
            .collect();
        let antes = std::time::Instant::now();
        tokio::time::timeout(Duration::from_millis(2_300), manager.cerrar())
            .await
            .expect("cabe");
        println!("{CUANTOS} torrents: cerrado en {:?}", antes.elapsed());
        for pausa in pausas {
            let _ = pausa.await;
        }
        drop(manager);

        let manager = reabierto(&base, &sesion, store);
        abierto(&manager, &ids).await;
        let averias = manager.reparar().await;
        assert!(averias.is_empty(), "{averias:?}");
        assert_eq!(manager.store().listar().expect("listar").len(), CUANTOS);
        let temporal = |e: &std::fs::DirEntry| e.file_name().to_string_lossy().ends_with(".tmp");
        let sueltos = std::fs::read_dir(&sesion).expect("sesión").flatten();
        assert_eq!(sueltos.filter(temporal).count(), 0);
        manager.cerrar().await;
        let _ = std::fs::remove_dir_all(&base);
    }

    /// La lista anterior es de antes de quitar uno: no vuelve.
    #[tokio::test]
    async fn la_lista_anterior_no_devuelve_lo_que_se_quito() {
        let (base, sesion, ids) = con_dos_torrents("quitado").await;
        let manager = reabierto(&base, &sesion, Store::en_memoria().expect("store"));
        manager.rqbit().await.expect("motor");
        manager.reparar().await;
        manager.quitar(&ids[1]).await.expect("quitar");
        let previa = std::fs::read_to_string(sesion.join(librqbit::SESSION_PREVIOUS));
        assert!(
            previa.expect("previa").contains(&ids[1]),
            "la de antes lo tiene"
        );
        std::fs::write(sesion.join("session.json"), "{roto").expect("rota");
        manager.reparar().await;
        abierto(&manager, &ids[..1]).await;
        let motor = manager.rqbit().await.expect("motor");
        assert!(motor.progreso_bytes(&ids[1]).is_none());
        manager.cerrar().await;
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Lo peor: ni base, ni lista, ni la de antes. Quedan los `.torrent`.
    #[tokio::test]
    async fn sin_base_ni_lista_vuelven_en_pausa_de_sus_archivos() {
        let (base, sesion, ids) = con_dos_torrents("solotorrent").await;
        std::fs::write(sesion.join("session.json"), "{roto").expect("rota");
        std::fs::remove_file(sesion.join(librqbit::SESSION_PREVIOUS)).expect("anterior");
        let manager = reabierto(&base, &sesion, Store::en_memoria().expect("store"));
        manager.reparar().await;
        // Al reparar otra vez, y ya con la sesión abierta, entran en el registro.
        manager.reparar().await;
        for id in &ids {
            let ficha = manager.store().obtener(id).expect("leer").expect("ficha");
            assert_eq!(ficha.estado, EstadoDescarga::Pausada);
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn si_no_se_puede_abrir_otra_sesion_se_conserva_la_que_habia() {
        let (base, sesion, ids) = con_dos_torrents("noabre").await;
        std::fs::write(sesion.join("session.json"), "{roto").expect("rota");
        std::fs::remove_file(sesion.join(librqbit::SESSION_PREVIOUS)).expect("anterior");
        let manager = reabierto(&base, &sesion, Store::en_memoria().expect("store"))
            .con_opciones_red(OpcionesRed {
                interfaz: Some("noexiste99".into()),
                ..OpcionesRed::default()
            });
        assert!(manager.reconstruir_sesion_rqbit(&sesion).await.is_err());
        for id in &ids {
            assert!(sesion.join(format!("{id}.torrent")).exists());
        }
        assert!(sesiones_apartadas(&sesion).is_empty());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Si la app se cerró a mitad de reconstruir, lo que faltaba está en la sesión apartada.
    #[tokio::test]
    async fn una_reconstruccion_cortada_se_termina_al_volver() {
        let (base, sesion, ids) = con_dos_torrents("cortada").await;
        let store = Store::en_memoria().expect("store");
        for id in &ids {
            store
                .alta(&Descarga {
                    infohash: id.clone(),
                    nombre: "Obra".into(),
                    motor: EngineKind::Rqbit,
                    estado: EstadoDescarga::Pausada,
                    progreso: 100.0,
                    tamano: None,
                    ruta: Some(base.join("otro sitio é").to_string_lossy().into_owned()),
                })
                .expect("alta");
        }
        std::fs::rename(&sesion, salud::nombre_libre(&sesion, APARTADA)).expect("apartar");
        let manager = reabierto(&base, &sesion, store);
        let motor = manager.rqbit().await.expect("motor");
        for id in &ids {
            assert!(motor.progreso_bytes(id).is_some());
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn salud_y_reparar_no_recrean_volumen_externo_ausente() {
        let base = std::env::temp_dir().join(format!("undaload-mgr-vol-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("base");
        let ausente = PathBuf::from("/Volumes/UndaloadAusenteMgr99/Descargas");
        let sesion = base.join("sesion");
        let manager = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_rqbit_persistente(&ausente, &sesion);

        let averias = manager.reparar().await;
        assert!(
            averias.iter().any(|a| {
                matches!(&a.accion, Some(Arreglo::EsperarVolumen(n)) if n == "UndaloadAusenteMgr99")
                    && !a.arreglada
            }),
            "debe esperar el volumen sin marcarlo arreglado: {averias:?}"
        );
        assert!(!Path::new("/Volumes/UndaloadAusenteMgr99").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Con un disco de verdad, de una imagen: se lo llevan a mitad y vuelve. Lo que ya había se comprueba, no se da por
    /// bueno, y mientras no está no se escribe en otro sitio.
    #[tokio::test(flavor = "multi_thread")]
    async fn si_se_llevan_su_disco_a_mitad_un_torrent_espera_y_acaba_entero() {
        use crate::engine::EstadoDescarga as E;
        use crate::rqbit::{LimitesTorrent, RqbitEngine};
        let quien = std::process::id();
        let base = std::env::temp_dir().join(format!("undaload-mgr-se-va-{quien}"));
        let _ = std::fs::remove_dir_all(&base);
        let suya = base.join("de otro");
        std::fs::create_dir_all(&suya).expect("carpeta");
        let origen = suya.join("obra.bin");
        let datos: Vec<u8> = (0..3_000_000_u32)
            .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
            .collect();
        std::fs::write(&origen, &datos).expect("origen");
        let v1 = librqbit::TorrentFormat::V1;
        let torrent = crate::importar::ejemplo::torrent_de(&origen, v1).await;
        let opciones = crate::manager::pruebas::opciones_local_aislada();
        let emisor = RqbitEngine::nueva_con_opciones(&suya, opciones)
            .await
            .expect("quien comparte");
        let hash = emisor
            .agregar_bytes_en(torrent.clone(), Some(&suya), true, None)
            .await
            .expect("compartir");
        let a = |bytes: u32| LimitesTorrent {
            bajada: None,
            subida: std::num::NonZeroU32::new(bytes),
        };
        emisor.limitar(&hash, a(400_000)).expect("despacio");

        let nombre = format!("Undaload se va {quien}");
        let punto = Path::new("/Volumes").join(&nombre);
        let imagen = base.join("disco.sparseimage");
        let disco = |orden: &[&str], sobre: &Path| {
            let hecho = std::process::Command::new("/usr/bin/hdiutil")
                .args(orden)
                .arg(sobre)
                .output()
                .expect("hdiutil");
            assert!(hecho.status.success(), "{orden:?}: {hecho:?}");
        };
        // Con menos de lo que la app guarda libre no seguiría. Ocupa solo lo que se escribe.
        let crear = [
            "create", "-type", "SPARSE", "-size", "4g", "-fs", "HFS+", "-volname", &nombre,
        ];
        disco(&crear, &imagen);
        disco(&["attach", "-nobrowse"], &imagen);
        let destino = punto.join("Cine");

        let app = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_rqbit_persistente(&base.join("bajadas"), &base.join("sesion"));
        let motor = app.rqbit().await.expect("motor");
        let puerto = emisor.puerto_escucha().expect("puerto");
        let par = std::net::SocketAddr::from(([127, 0, 0, 1], puerto));
        motor
            .agregar_bytes_en(torrent, Some(&destino), false, Some(vec![par]))
            .await
            .expect("alta");
        let fila = || motor.listar().into_iter().next().expect("en la lista");
        let hasta = async |que: &str, listo: &dyn Fn() -> bool| {
            let limite = Instant::now() + Duration::from_secs(40);
            while !listo() {
                let motivos = motor.torrents_en_error();
                assert!(Instant::now() < limite, "{que}: {:?} {motivos:?}", fila());
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        hasta("empezar", &|| fila().progreso > 10.0).await;
        assert!(fila().progreso < 100.0, "aún le falta");

        disco(&["detach", "-force"], &punto);
        hasta("pararse", &|| fila().estado == E::Error).await;
        for _ in 0..2 {
            let averias = app.reparar().await;
            let suya = averias
                .iter()
                .find(|a| matches!(&a.accion, Some(Arreglo::EsperarVolumen(d)) if *d == nombre));
            let suya = suya.unwrap_or_else(|| panic!("no lo dice: {averias:?}"));
            assert!(!suya.arreglada && suya.que.contains(&nombre), "{suya:?}");
        }
        assert_eq!(fila().estado, E::Error, "sin su disco no sigue");
        assert!(!punto.exists(), "ni se crea en el de este Mac");

        disco(&["attach", "-nobrowse"], &imagen);
        emisor.limitar(&hash, a(0)).expect("sin límite");
        let averias = app.reparar().await;
        assert!(averias.iter().all(|a| a.arreglada), "{averias:?}");
        hasta("acabar al volver", &|| fila().estado == E::Completada).await;
        let bajado = std::fs::read(destino.join("obra.bin")).expect("bajado");
        assert!(bajado == datos, "entero y sin nada de más");
        app.cerrar().await;
        emisor.session().stop().await;
        disco(&["detach", "-force"], &punto);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Mientras se para la sesión de antes la app sigue preguntando. La nueva no puede abrirse hasta
    /// que aquella suelte el puerto: escucharía en otro, y el del router dejaría de servir.
    #[tokio::test(flavor = "multi_thread")]
    async fn al_reiniciar_la_sesion_se_conserva_el_puerto_y_nunca_hay_dos() {
        let base = std::env::temp_dir().join(format!("undaload-mgr-dos-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("base");
        let puerto = std::net::TcpListener::bind(("127.0.0.1", 0))
            .and_then(|l| l.local_addr())
            .expect("puerto libre")
            .port();
        let manager = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_opciones_red(crate::rqbit::OpcionesRed {
                puerto,
                ..Default::default()
            })
            .con_rqbit_persistente(&base.join("bajadas"), &base.join("sesion"));
        for _ in 0..5 {
            let antes = manager.rqbit().await.expect("la de antes");
            assert_eq!(antes.puerto_escucha(), Some(puerto));
            let preguntas: Vec<_> = (0..8)
                .map(|_| {
                    let (manager, antes) = (manager.clone(), antes.clone());
                    tokio::spawn(async move {
                        for _ in 0..200 {
                            let suya = manager.rqbit().await.expect("sesión");
                            let nueva = !std::sync::Arc::ptr_eq(suya.session(), antes.session());
                            let parada = antes.session().cancellation_token().is_cancelled();
                            assert!(parada || !nueva, "hay dos en marcha");
                            tokio::task::yield_now().await;
                        }
                    })
                })
                .collect();
            manager.reiniciar_rqbit().await.expect("reiniciar");
            for p in preguntas {
                p.await.expect("pregunta");
            }
        }
        assert_eq!(manager.puerto_escucha(), Some(puerto));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn si_se_cae_la_escucha_vuelve_en_el_mismo_puerto_con_sus_torrents() {
        let base = std::env::temp_dir().join(format!("undaload-mgr-caida-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("base");
        let manager = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_rqbit_persistente(&base.join("bajadas"), &base.join("sesion"));
        let (_otro, _, magnet) = crate::manager::pruebas::quien_comparte(&base).await;
        manager.agregar(&magnet, None).await.expect("agregar");
        let antes = manager.rqbit().await.expect("motor");
        let puerto = antes.puerto_escucha().expect("puerto");
        manager.inner.rqbit_red.lock().expect("red").puerto = puerto;
        let de_escucha = |averias: &[Averia]| {
            let suya = |a: &&Averia| a.que.contains("recibir conexiones");
            averias.iter().find(suya).map(|a| a.arreglada)
        };
        assert_eq!(de_escucha(&manager.reparar().await), None, "va bien");
        let misma = manager.rqbit().await.expect("motor");
        assert!(std::sync::Arc::ptr_eq(misma.session(), antes.session()));

        // Cambiar de red con todo en marcha no abre otra sesión.
        manager.red_nueva().await;
        let misma = manager.rqbit().await.expect("motor");
        assert!(std::sync::Arc::ptr_eq(misma.session(), antes.session()));

        antes.session().cancellation_token().cancel();
        let limite = Instant::now() + Duration::from_secs(10);
        while de_escucha(&manager.salud().await).is_none() {
            assert!(Instant::now() < limite, "sigue contestando");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        // A la vez que la revisión de cada minuto: la arregla uno y el otro lo encuentra hecho.
        let (_, una, otra) =
            tokio::join!(manager.red_nueva(), manager.reparar(), manager.reparar());
        assert!(de_escucha(&una).is_none() || de_escucha(&otra).is_none());
        assert_eq!(manager.inner.rqbit_red.lock().expect("red").puerto, puerto);
        assert_eq!(manager.puerto_escucha(), Some(puerto));
        assert_eq!(manager.rqbit().await.expect("motor").listar().len(), 1);
        assert_eq!(de_escucha(&manager.salud().await), None);
        let _ = std::fs::remove_dir_all(&base);
    }
}
