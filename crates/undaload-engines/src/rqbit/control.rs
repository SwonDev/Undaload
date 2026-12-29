use std::time::Instant;

use super::*;

/// Lo que puede llevar sin usarse un archivo de un disco de fuera antes de cerrarlo: entre una vez y dos.
const QUIETO: Duration = Duration::from_secs(30);
static MIRADO: Mutex<Option<Instant>> = Mutex::new(None);

/// ¿Está en un disco que se puede expulsar? Los del Mac se quedan como están.
fn de_fuera(ruta: &Path) -> bool {
    ruta.starts_with("/Volumes")
}

/// Cierra lo de los discos de fuera que nadie está usando: con un archivo abierto, macOS no deja expulsarlos.
fn soltar_lo_quieto() {
    let mut mirado = candado(&MIRADO);
    if mirado.is_some_and(|m| m.elapsed() < QUIETO) {
        return;
    }
    *mirado = Some(Instant::now());
    librqbit::storage::filesystem::close_idle_files(de_fuera, false);
}

impl RqbitEngine {
    /// Torrents en la sesión con progreso, velocidades, subido, pares y estado.
    pub fn listar(&self) -> Vec<Transferencia> {
        soltar_lo_quieto();
        let nombres = candado(&self.nombres).clone();
        self.session.with_torrents(|iteracion| {
            iteracion
                .map(|(_id, handle)| {
                    let stats = estadisticas(handle);
                    let infohash = handle.info_hash().as_string();
                    let estado = estado_de(&stats);
                    Transferencia {
                        nombre: nombres
                            .get(&infohash)
                            .cloned()
                            .or_else(|| handle.name())
                            .unwrap_or_default(),
                        infohash,
                        progreso: progreso_de(&stats),
                        estado,
                        tamano: (stats.total_bytes > 0).then_some(stats.total_bytes),
                        motor: EngineKind::Rqbit,
                        // El motor da la media de los últimos segundos: al acabar seguiría diciendo la de antes.
                        velocidad: stats
                            .live
                            .as_ref()
                            .filter(|_| estado == EstadoDescarga::Descargando)
                            .map(|vivo| vivo.download_speed.as_bytes()),
                        restante: segundos_restantes(&stats),
                        ruta: ruta_de(handle),
                        subida: stats.live.as_ref().map(|vivo| vivo.upload_speed.as_bytes()),
                        subido: Some(stats.uploaded_bytes),
                        pares: stats
                            .live
                            .as_ref()
                            .map(|vivo| vivo.snapshot.peer_stats.live),
                        comprobando: matches!(stats.state, TorrentStatsState::Initializing { .. }),
                    }
                })
                .collect()
        })
    }

    /// Pasa por los archivos que se bajan de cada torrent que ya sabe qué trae: su número, su ruta y
    /// lo que ocupan. No pregunta cuánto llevan, que es lo que cuesta en [`Self::detalle`].
    pub fn recorrer_archivos(
        &self,
        mut visita: impl FnMut(&str, &mut dyn Iterator<Item = (usize, &Path, u64)>),
    ) {
        let prioridades = candado(&self.prioridades_archivo).clone();
        let torrents: Vec<_> = self
            .session
            .with_torrents(|todos| todos.map(|(_, handle)| handle.clone()).collect());
        for handle in torrents {
            let infohash = handle.info_hash().as_string();
            let elegidos: Option<HashSet<usize>> = match prioridades.get(&infohash) {
                Some(p) => p.previa.clone(),
                None => handle.only_files(),
            }
            .map(|lista| lista.into_iter().collect());
            // Un magnet recién añadido aún no los tiene.
            let _ = handle.with_metadata(|meta| {
                let mut archivos = meta
                    .file_infos
                    .iter()
                    .enumerate()
                    .filter(|(i, fi)| {
                        !fi.attrs.padding && elegidos.as_ref().is_none_or(|e| e.contains(i))
                    })
                    .map(|(i, fi)| (i, fi.relative_filename.as_path(), fi.len));
                visita(&infohash, &mut archivos);
            });
        }
    }

    /// Detalle completo de un torrent: archivos, pares conectados, trackers, magnet y ratio.
    pub fn detalle(&self, infohash: &str) -> Result<Detalle> {
        let id = hash_o_id(infohash)?;
        let handle = self.session.get(id).ok_or("ese torrent ya no está")?;
        let hash_canon = handle.info_hash().as_string();
        let prioridad = self
            .prioridades_archivo
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&hash_canon)
            .cloned();
        let stats = estadisticas(&handle);
        let elegidos = handle.only_files();
        let mapa = super::un_archivo::Mapa::de(&handle);
        let archivos = handle
            .with_metadata(|meta| {
                meta.file_infos
                    .iter()
                    .enumerate()
                    .filter(|(_, fi)| !fi.attrs.padding)
                    .map(|(indice, fi)| {
                        let prioritario = prioridad
                            .as_ref()
                            .is_some_and(|p| p.indices.contains(&indice));
                        let elegido = match &prioridad {
                            Some(p) => &p.previa,
                            None => &elegidos,
                        }
                        .as_ref()
                        .is_none_or(|lista| lista.contains(&indice));
                        Archivo {
                            indice,
                            ruta: fi.relative_filename.clone(),
                            tamano: fi.len,
                            bajado: stats.file_progress.get(indice).copied().unwrap_or(0),
                            elegido,
                            prioritario,
                            recuperable: mapa.as_ref().and_then(|m| m.libera(indice)),
                        }
                    })
                    .collect::<Vec<_>>()
            })
            .o_falla("todavía no se sabe qué trae el torrent")?;

        let mut pares: Vec<Par> = handle
            .live()
            .map(|vivo| {
                let snap = vivo.per_peer_stats_snapshot(PeerStatsFilter::default());
                snap.peers
                    .into_iter()
                    .map(|(direccion, p)| Par {
                        direccion,
                        cliente: p.client_name,
                        bajada: None,
                        subida: None,
                        bajado: Some(p.counters.fetched_bytes),
                        subido: Some(p.counters.uploaded_bytes),
                        progreso: p.progress.map(f64::from),
                        presentado: p.introduced,
                    })
                    .collect()
            })
            .unwrap_or_default();
        pares.sort_by(|a, b| a.direccion.cmp(&b.direccion));
        let totales = pares.iter().map(|p| {
            let suyos = [p.bajado, p.subido].map(Option::unwrap_or_default);
            (p.direccion.as_str(), suyos)
        });
        let van = super::candado(&self.ritmos).de(&hash_canon, totales, std::time::Instant::now());
        for (p, va) in pares.iter_mut().zip(van) {
            [p.bajada, p.subida] = va.map_or([None; 2], |va| va.map(Some));
        }

        let mut trackers: Vec<String> = handle.trackers().iter().map(ToString::to_string).collect();
        trackers.sort();

        let nombre = handle.name();
        let v2 = handle.info_hash_v2();
        let v1 = (v2.is_none() || handle.alt_info_hash().is_some()).then_some(hash_canon);
        let privado = handle
            .with_metadata(|meta| meta.info.info().private)
            .unwrap_or(false);
        let magnet = if privado {
            String::new()
        } else {
            compartir::construir_magnet(
                v1.as_deref(),
                v2.map(|h| h.as_string()).as_deref(),
                nombre.as_deref(),
                &trackers,
            )
        };
        let ratio = (stats.progress_bytes > 0)
            .then_some(stats.uploaded_bytes as f64 / stats.progress_bytes as f64);

        let comprobando = (matches!(stats.state, TorrentStatsState::Initializing { .. })
            && stats.total_bytes > 0)
            .then_some(stats.progress_bytes as f64 / stats.total_bytes as f64 * 100.0);

        let callado = handle.is_paused().then_some(EstadoRastreador::EnPausa);
        let estados = handle.tracker_statuses();
        let avisos = estados.iter().map(|e| Aviso {
            url: &e.url,
            error: e.error.as_deref(),
            contesto: e.last_ok.is_some(),
            ultimo_intento: e.last_attempt,
        });

        Ok(Detalle {
            archivos,
            pares,
            rastreadores: detalle::rastreadores(avisos, callado),
            magnet,
            ratio,
            privado,
            tira: tira(&handle),
            comprobando,
            carpeta: Some(handle.output_folder().to_path_buf()),
            ..Detalle::default()
        })
    }

    /// Cambia los archivos seleccionados para descargar de un torrent.
    pub async fn elegir_archivos(&self, infohash: &str, indices: &[usize]) -> Result<()> {
        if indices.is_empty() {
            return Err("elige al menos un archivo".into());
        }
        let id = hash_o_id(infohash)?;
        let handle = self.session.get(id).ok_or("ese torrent ya no está")?;
        let max_archivos = handle
            .with_metadata(|meta| meta.file_infos.len())
            .o_falla("todavía no se sabe qué trae el torrent")?;
        let mut conjunto = HashSet::with_capacity(indices.len());
        for &indice in indices {
            if indice >= max_archivos {
                return Err(format!("ese torrent no tiene ese archivo: {indice}").into());
            }
            conjunto.insert(indice);
        }
        self.session
            .update_only_files(&handle, &conjunto)
            .await
            .o_falla("No se pudo cambiar la selección de archivos")?;
        self.ensenar_elegidos(&handle).await;
        let hash_canon = handle.info_hash().as_string();
        self.prioridades_archivo
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&hash_canon);
        Ok(())
    }

    /// Selección actual de archivos (`None` = todos seleccionados).
    pub fn seleccion_actual(&self, infohash: &str) -> Result<Option<Vec<usize>>> {
        let id = hash_o_id(infohash)?;
        let handle = self.session.get(id).ok_or("ese torrent ya no está")?;
        Ok(handle.only_files().map(|lista| {
            let mut v = lista;
            v.sort_unstable();
            v.dedup();
            v
        }))
    }

    /// Prioriza temporalmente unos archivos limitando `only_files` a ellos.
    ///
    /// Devuelve `Ok(false)` si ya estaban completos (en ese caso restaura o conserva
    /// `seleccion_previa` sin activar la prioridad).
    pub async fn aplicar_prioridad_archivo(
        &self,
        infohash: &str,
        indices: &[usize],
        seleccion_previa: Option<Vec<usize>>,
    ) -> Result<bool> {
        if indices.is_empty() {
            return Err("falta el archivo que va primero".into());
        }
        let id = hash_o_id(infohash)?;
        let handle = self.session.get(id).ok_or("ese torrent ya no está")?;
        let hash_canon = handle.info_hash().as_string();
        let tamanos = handle
            .with_metadata(|meta| {
                indices
                    .iter()
                    .map(|indice| {
                        let fi = meta
                            .file_infos
                            .get(*indice)
                            .ok_or_else(|| format!("ese torrent no tiene ese archivo: {indice}"))?;
                        if fi.attrs.padding {
                            return Err("el índice corresponde a un archivo de relleno".to_string());
                        }
                        Ok(fi.len)
                    })
                    .collect::<std::result::Result<Vec<u64>, String>>()
            })
            .map_err(|_| "todavía no se sabe qué trae el torrent")??;
        let stats = handle.stats();
        let completos = indices
            .iter()
            .zip(&tamanos)
            .all(|(i, t)| stats.file_progress.get(*i).copied().unwrap_or(0) >= *t);
        if completos && !matches!(stats.state, TorrentStatsState::Initializing { .. }) {
            restaurar_seleccion_en_sesion(&self.session, &handle, seleccion_previa.as_deref())
                .await
                .o_falla("No se pudo cambiar la prioridad de los archivos")?;
            self.prioridades_archivo
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .remove(&hash_canon);
            return Ok(false);
        }
        let solo: HashSet<usize> = indices.iter().copied().collect();
        let pendiente = match self.session.update_only_files(&handle, &solo).await {
            Ok(()) => false,
            Err(err)
                if err
                    .to_string()
                    .to_ascii_lowercase()
                    .contains("initializing") =>
            {
                true
            }
            Err(err) => {
                return Err(crate::fallos::ajeno(
                    "No se pudo cambiar la prioridad de los archivos",
                    format_args!("{err:#}"),
                ));
            }
        };
        self.prioridades_archivo
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(
                hash_canon,
                PrioridadArchivoEstado {
                    indices: indices.to_vec(),
                    previa: seleccion_previa,
                    pendiente,
                },
            );
        Ok(true)
    }

    /// Quita la prioridad de archivo y restaura la selección anterior.
    pub async fn quitar_prioridad_archivo(
        &self,
        infohash: &str,
        seleccion_previa_respaldo: Option<Vec<usize>>,
    ) -> Result<()> {
        let id = hash_o_id(infohash)?;
        let handle = self.session.get(id).ok_or("ese torrent ya no está")?;
        let hash_canon = handle.info_hash().as_string();
        let previa = self
            .prioridades_archivo
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&hash_canon)
            .map(|p| p.previa)
            .unwrap_or(seleccion_previa_respaldo);
        match restaurar_seleccion_en_sesion(&self.session, &handle, previa.as_deref()).await {
            Ok(()) => Ok(()),
            Err(err)
                if err
                    .to_string()
                    .to_ascii_lowercase()
                    .contains("initializing") =>
            {
                Ok(())
            }
            Err(err) => Err(crate::fallos::ajeno(
                "No se pudo cambiar la selección de archivos",
                err,
            )),
        }
    }

    /// Comprueba si el archivo priorizado de `infohash` ya se completó (o si estaba pendiente de
    /// aplicarse porque el torrent seguía inicializándose) y restaura la selección anterior al
    /// terminar. Devuelve `true` si se completó y restauró.
    pub async fn restaurar_prioridad_si_completa(&self, infohash: &str) -> Result<bool> {
        let id = hash_o_id(infohash)?;
        let handle = match self.session.get(id) {
            Some(h) => h,
            None => return Ok(false),
        };
        let hash_canon = handle.info_hash().as_string();
        let entrada = self
            .prioridades_archivo
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&hash_canon)
            .cloned();
        let Some(estado) = entrada else {
            return Ok(false);
        };
        let stats = handle.stats();
        let tamanos = match handle.with_metadata(|meta| {
            estado
                .indices
                .iter()
                .map(|i| meta.file_infos.get(*i).map(|fi| fi.len))
                .collect::<Option<Vec<u64>>>()
        }) {
            Ok(Some(t)) => t,
            Ok(None) => {
                // El índice ya no existe en los metadatos: limpiamos y restauramos.
                self.prioridades_archivo
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .remove(&hash_canon);
                restaurar_seleccion_en_sesion(&self.session, &handle, estado.previa.as_deref())
                    .await
                    .o_falla("No se pudo cambiar la prioridad de los archivos")?;
                return Ok(true);
            }
            Err(_) => return Ok(false),
        };
        let faltan = estado
            .indices
            .iter()
            .zip(&tamanos)
            .any(|(i, t)| stats.file_progress.get(*i).copied().unwrap_or(0) < *t);
        if faltan {
            if estado.pendiente && !matches!(stats.state, TorrentStatsState::Initializing { .. }) {
                let solo: HashSet<usize> = estado.indices.iter().copied().collect();
                if self.session.update_only_files(&handle, &solo).await.is_ok()
                    && let Some(actual) = self
                        .prioridades_archivo
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .get_mut(&hash_canon)
                {
                    actual.pendiente = false;
                }
            }
            return Ok(false);
        }
        if matches!(stats.state, TorrentStatsState::Initializing { .. }) {
            return Ok(false);
        }
        restaurar_seleccion_en_sesion(&self.session, &handle, estado.previa.as_deref())
            .await
            .o_falla("No se pudo recuperar la selección de archivos")?;
        self.prioridades_archivo
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&hash_canon);
        Ok(true)
    }

    /// Un archivo del torrent, para servirlo aunque aún esté bajando.
    pub(crate) fn fuente(&self, infohash: &str, indice: usize) -> Result<Fuente> {
        let id = hash_o_id(infohash)?;
        let handle = self.session.get(id).ok_or("ese torrent ya no está")?;
        let salida = handle.output_folder().to_path_buf();
        let (nombre, tamano, ruta) = handle
            .with_metadata(|meta| {
                let fi = meta
                    .file_infos
                    .get(indice)
                    .ok_or_else(|| format!("ese torrent no tiene ese archivo: {indice}"))?;
                if fi.attrs.padding {
                    return Err("el índice corresponde a un archivo de relleno".to_string());
                }
                let base = fi
                    .relative_filename
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("archivo")
                    .to_string();
                Ok((base, fi.len, salida.join(&fi.relative_filename)))
            })
            .map_err(|_| "todavía no se sabe qué trae el torrent")??;
        Ok(Fuente::torrent(
            self.session.clone(),
            id,
            indice,
            tamano,
            ruta,
            nombre,
        ))
    }

    /// Pausa un torrent (idempotente si ya está pausado).
    pub async fn pausar(&self, infohash: &str) -> Result<()> {
        let id = hash_o_id(infohash)?;
        let handle = self.session.get(id).ok_or("ese torrent ya no está")?;
        if handle.is_paused() {
            return Ok(());
        }
        self.session
            .pause(&handle)
            .await
            .o_falla("No se pudo pausar el torrent")?;
        // Quien pausa puede querer llevarse el disco ya. Los de otros se vuelven a abrir solos.
        librqbit::storage::filesystem::close_idle_files(de_fuera, true);
        Ok(())
    }

    /// Retoma un torrent pausado (idempotente si ya estaba en marcha).
    pub async fn retomar(&self, infohash: &str) -> Result<()> {
        let id = hash_o_id(infohash)?;
        let handle = self.session.get(id).ok_or("ese torrent ya no está")?;
        if !handle.is_paused() {
            return Ok(());
        }
        self.session
            .unpause(&handle)
            .await
            .o_falla("No se pudo continuar el torrent")?;
        Ok(())
    }

    /// Contadores acumulados `(infohash, bytes_bajados, bytes_subidos)` de todos los torrents.
    #[must_use]
    pub fn contadores_trafico(&self) -> Vec<(String, u64, u64)> {
        self.session.with_torrents(|iteracion| {
            iteracion
                .filter_map(|(_id, handle)| {
                    let stats = estadisticas(handle);
                    // Mientras comprueba, «progreso» son los bytes mirados, estén o no.
                    if matches!(stats.state, TorrentStatsState::Initializing { .. }) {
                        return None;
                    }
                    Some((
                        handle.info_hash().as_string(),
                        stats.progress_bytes,
                        stats.uploaded_bytes,
                    ))
                })
                .collect()
        })
    }

    /// Torrents actualmente en estado de error con `(infohash, motivo)`.
    #[must_use]
    pub fn torrents_en_error(&self) -> Vec<(String, String)> {
        self.session.with_torrents(|iteracion| {
            iteracion
                .filter_map(|(_id, handle)| {
                    let stats = handle.stats();
                    if matches!(stats.state, TorrentStatsState::Error) {
                        let crudo = stats
                            .error
                            .unwrap_or_else(|| "error desconocido".to_string());
                        let causa = crate::salud::CausaFallo::clasificar_texto(
                            &crudo,
                            Some(handle.output_folder()),
                        );
                        let motivo = if causa == crate::salud::CausaFallo::Otro {
                            crudo
                        } else {
                            causa.mensaje_usuario(Some(handle.output_folder()))
                        };
                        Some((handle.info_hash().as_string(), motivo))
                    } else {
                        None
                    }
                })
                .collect()
        })
    }

    /// Se presenta otra vez a los rastreadores sin esperar a su turno, que puede ser de media hora: la
    /// dirección con la que nos conocen puede no ser ya la nuestra.
    pub fn anunciar(&self) {
        // La DHT también: con la red de antes, sus nodos no contestan hasta que le toque mirarlo.
        if let Some(dht) = self.session.get_dht() {
            dht.wake();
        }
        self.session.with_torrents(|torrents| {
            for (_, torrent) in torrents.filter(|(_, t)| !t.is_paused()) {
                torrent.reannounce();
            }
        });
    }

    /// Vuelve a comprobar un torrent en error o pausado reiniciando su verificación de piezas.
    pub async fn recomprobar(&self, infohash: &str) -> Result<()> {
        let id = hash_o_id(infohash)?;
        let handle = self.session.get(id).ok_or("ese torrent ya no está")?;
        self.session
            .unpause(&handle)
            .await
            .o_falla("No se pudo continuar el torrent")?;
        Ok(())
    }

    /// ¿Se paró porque lo que hay en el disco no es lo del torrent? Es lo que hace en vez de bajarlo encima.
    #[must_use]
    pub(crate) fn no_coincide(&self, infohash: &str) -> bool {
        self.torrent(infohash).is_ok_and(|handle| {
            let error = handle.stats().error;
            error.is_some_and(|e| e.contains("The files do not match the torrent"))
        })
    }

    /// ¿Abrió sus archivos solo para leerlos?
    #[must_use]
    pub(crate) fn solo_lee(&self, infohash: &str) -> bool {
        self.torrent(infohash).is_ok_and(|h| h.only_reads())
    }

    /// Los archivos elegidos de un torrent y lo que tiene que medir cada uno.
    #[must_use]
    pub(crate) fn elegidos_y_medidas(&self, infohash: &str) -> Vec<(PathBuf, u64)> {
        let Ok(handle) = self.torrent(infohash) else {
            return Vec::new();
        };
        let (carpeta, elegidos) = (handle.output_folder(), handle.only_files());
        handle
            .with_metadata(|meta| {
                meta.file_infos
                    .iter()
                    .enumerate()
                    .filter(|(i, fi)| {
                        !fi.attrs.padding && elegidos.as_ref().is_none_or(|e| e.contains(i))
                    })
                    .map(|(_, fi)| (carpeta.join(&fi.relative_filename), fi.len))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Lo da de alta otra vez, en marcha, leyendo entero lo que haya.
    pub(crate) async fn empezar_otra_vez(
        &self,
        infohash: &str,
        apuntes: &dyn Apuntes,
    ) -> Result<()> {
        self.comprobar_con(infohash, apuntes, Some(false)).await
    }

    /// Dónde guarda un torrent lo que baja.
    #[must_use]
    pub fn carpeta_de(&self, infohash: &str) -> Option<PathBuf> {
        let handle = self.session.get(hash_o_id(infohash).ok()?)?;
        Some(handle.output_folder().to_path_buf())
    }

    /// Devuelve `(carpeta_salida, rutas_descargadas)` que pertenecen exclusivamente a `infohash`.
    /// Nunca devuelve la carpeta base de descargas como objetivo a borrar.
    pub fn rutas_archivos(&self, infohash: &str) -> Result<(PathBuf, Vec<PathBuf>)> {
        let id = hash_o_id(infohash)?;
        let handle = self.session.get(id).ok_or("ese torrent ya no está")?;
        let carpeta_salida = handle.output_folder().to_path_buf();
        let rutas = handle
            .with_metadata(|meta| {
                meta.file_infos
                    .iter()
                    .filter(|fi| !fi.attrs.padding)
                    .map(|fi| carpeta_salida.join(&fi.relative_filename))
                    .collect::<Vec<_>>()
            })
            .o_falla("todavía no se sabe qué trae el torrent")?;
        Ok((carpeta_salida, rutas))
    }

    /// De esas rutas, las que baja o comparte también otro torrent. Los de `aparte` no cuentan: se van a la vez.
    pub(crate) fn tambien_de_otro(
        &self,
        infohash: &str,
        rutas: &[PathBuf],
        aparte: &HashSet<String>,
    ) -> HashSet<PathBuf> {
        let suyas: HashSet<&PathBuf> = rutas.iter().collect();
        let otros: Vec<_> = self.session.with_torrents(|todos| {
            todos
                .map(|(_, handle)| handle.clone())
                .filter(|h| {
                    let id = h.info_hash().as_string();
                    id != infohash && !aparte.contains(&id)
                })
                .collect()
        });
        let mut compartidas = HashSet::new();
        for handle in otros {
            let salida = handle.output_folder().to_path_buf();
            let elegidos = handle.only_files();
            // De uno que aún no sabe qué trae no hay nada en el disco.
            let _ = handle.with_metadata(|meta| {
                let archivos = meta.file_infos.iter().enumerate();
                let quiere = |i: &usize| elegidos.as_ref().is_none_or(|e| e.contains(i));
                compartidas.extend(
                    archivos
                        .filter(|(i, fi)| !fi.attrs.padding && quiere(i))
                        .map(|(_, fi)| salida.join(&fi.relative_filename))
                        .filter(|ruta| suyas.contains(ruta)),
                );
            });
        }
        compartidas
    }

    /// ¿Es de un sitio privado? Mientras no se sabe qué trae, no consta.
    pub fn es_privado(&self, infohash: &str) -> bool {
        let handle = hash_o_id(infohash).ok().and_then(|id| self.session.get(id));
        handle.is_some_and(|h| {
            h.with_metadata(|meta| meta.info.info().private)
                .unwrap_or(false)
        })
    }

    /// Dónde está, o estará, uno de sus archivos.
    pub fn donde_esta(&self, infohash: &str, indice: usize) -> Option<PathBuf> {
        let handle = self.session.get(hash_o_id(infohash).ok()?)?;
        let salida = handle.output_folder().to_path_buf();
        handle
            .with_metadata(|meta| {
                let fi = meta.file_infos.get(indice)?;
                (!fi.attrs.padding).then(|| salida.join(&fi.relative_filename))
            })
            .ok()?
    }

    /// El número del archivo que está, o estará, en esa ruta. Nada si no es de los suyos.
    pub fn puesto_de(&self, infohash: &str, ruta: &Path) -> Option<usize> {
        let handle = self.session.get(hash_o_id(infohash).ok()?)?;
        let suya = ruta.strip_prefix(handle.output_folder()).ok()?;
        handle
            .with_metadata(|meta| {
                meta.file_infos
                    .iter()
                    // El relleno de los v2 e híbridos también lleva número, entre archivo y archivo.
                    .position(|fi| !fi.attrs.padding && fi.relative_filename == suya)
            })
            .ok()?
    }

    /// ¿Se tienen las piezas de esa parte de un archivo, de 0 a 1? Nada si el torrent no es de aquí.
    ///
    /// El segundo de un vídeo no dice en qué byte está, solo por dónde: se exige un margen a cada lado.
    pub fn hay_en(&self, infohash: &str, indice: usize, parte: f64) -> Option<bool> {
        /// Cuánto puede desviarse el byte del segundo, en partes del archivo.
        const DESVIO: f64 = 0.01;
        let handle = self.session.get(hash_o_id(infohash).ok()?)?;
        let (piezas, _) = handle.have_pieces().ok()?;
        let tramo = handle
            .with_metadata(|meta| {
                let fi = meta.file_infos.get(indice)?;
                let pieza = u64::from(meta.lengths().default_piece_length()).max(1);
                let en = |parte: f64| {
                    let byte = (fi.len as f64 * parte.clamp(0.0, 1.0)) as u64;
                    fi.offset_in_torrent + byte.min(fi.len.saturating_sub(1))
                };
                Some(en(parte - DESVIO) / pieza..=en(parte + DESVIO) / pieza)
            })
            .ok()??;
        Some(tramo.into_iter().all(|n| {
            let n = n as usize;
            piezas
                .get(n / 8)
                .is_some_and(|b| b & (0x80 >> (n % 8)) != 0)
        }))
    }

    /// La carpeta que es solo de este torrent: la que se crea con su nombre para sus varios
    /// archivos. `None` si sus datos están sueltos en una carpeta que comparte con otras cosas.
    pub fn carpeta_exclusiva(&self, infohash: &str) -> Option<PathBuf> {
        let handle = self.session.get(hash_o_id(infohash).ok()?)?;
        let salida = handle.output_folder().to_path_buf();
        let archivos: Vec<PathBuf> = handle
            .with_metadata(|meta| {
                let suyos = meta.file_infos.iter().filter(|f| !f.attrs.padding);
                suyos.map(|f| f.relative_filename.clone()).collect()
            })
            .ok()?;
        let varios = archivos.len() > 1;
        // Con nombre propio, tiene que ser justo ese.
        let suya = match self.nombre_puesto(infohash) {
            Some(puesto) => salida.file_name().is_some_and(|n| *n == *puesto),
            None => {
                let nombre = handle.name()?;
                lleva_el_nombre(&salida, &nombre)
                    || es_su_carpeta(&salida, &nombre) && !con_algo_ajeno(&salida, &archivos)
            }
        };
        (varios && suya).then_some(salida)
    }

    /// Abre uno o dos `FileStream` de librqbit para pedir antes el principio y el final del
    /// archivo (útil para reproducción en orden de vídeos MP4/MKV mientras bajan).
    pub async fn prioridad_inicio(&self, infohash: &str, indice: usize) -> Result<()> {
        let id = hash_o_id(infohash)?;
        let clave = clave_prioridad(id);
        let handle = self.session.get(id).ok_or("ese torrent ya no está")?;
        let tamano = handle
            .with_metadata(|meta| {
                let fi = meta
                    .file_infos
                    .get(indice)
                    .ok_or_else(|| format!("ese torrent no tiene ese archivo: {indice}"))?;
                if fi.attrs.padding {
                    return Err("el índice corresponde a un archivo de relleno".to_string());
                }
                Ok(fi.len)
            })
            .map_err(|_| "todavía no se sabe qué trae el torrent")??;

        // Soltamos primero flujos previos de este archivo para no retener permisos de sobra.
        self.limpiar_prioridad(infohash, indice);

        let mut flujos: Vec<Box<dyn std::any::Any + Send + Sync>> = Vec::with_capacity(2);
        let inicio = handle
            .clone()
            .stream(indice)
            .await
            .o_falla("No se pudo abrir el archivo para verlo")?;
        flujos.push(Box::new(inicio));

        if tamano > VENTANA_STREAM_CABECERA {
            let mut cola = handle
                .stream(indice)
                .await
                .o_falla("No se pudo abrir el archivo para verlo")?;
            let pos_cola = tamano.saturating_sub(VENTANA_STREAM_COLA);
            cola.seek(SeekFrom::Start(pos_cola)).await?;
            flujos.push(Box::new(cola));
        }

        self.prioridades
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert((clave, indice), flujos);
        Ok(())
    }

    /// Libera los `FileStream` de priorización abiertos para `(infohash, indice)`.
    pub fn limpiar_prioridad(&self, infohash: &str, indice: usize) {
        if let Ok(id) = hash_o_id(infohash) {
            let clave = clave_prioridad(id);
            self.prioridades
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .remove(&(clave, indice));
        }
    }

    /// Número de flujos de priorización actualmente abiertos (útil para diagnósticos y pruebas).
    #[must_use]
    #[cfg(test)]
    pub fn flujos_prioritarios_activos(&self) -> usize {
        self.prioridades
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .values()
            .map(Vec::len)
            .sum()
    }

    /// Bytes bajados y totales de lo elegido.
    #[must_use]
    pub fn progreso_bytes(&self, infohash: &str) -> Option<(u64, u64)> {
        let stats = estadisticas(self.session.get(hash_o_id(infohash).ok()?)?.as_ref());
        Some((stats.progress_bytes, stats.total_bytes))
    }

    /// Añade semillas web a un torrent de la sesión que no las trajera ya.
    pub async fn sumar_semillas_web(&self, infohash: &str, urls: &[String]) -> Result<()> {
        let Some(handle) = self.session.get(hash_o_id(infohash)?) else {
            return Ok(());
        };
        let mut semillas = handle.web_seeds();
        let antes = semillas.len();
        for url in urls.iter().filter_map(|u| reqwest::Url::parse(u).ok()) {
            if !semillas.iter().any(|s| misma_semilla(s, &url)) {
                semillas.push(url);
            }
        }
        if semillas.len() > antes {
            let textos = |urls: Vec<reqwest::Url>| urls.into_iter().map(String::from).collect();
            self.session
                .update_web_seeds(&handle, textos(semillas), textos(handle.http_seeds()))
                .await
                .o_falla("No se pudieron cambiar las semillas web")?;
        }
        Ok(())
    }

    /// Quita un torrent de la sesión (conserva los archivos descargados).
    pub async fn quitar(&self, infohash: &str) -> Result<()> {
        let id = hash_o_id(infohash)?;
        let clave = clave_prioridad(id);
        self.prioridades
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .retain(|(clave_id, _), _| clave_id != &clave);
        if let Some(handle) = self.session.get(id) {
            let hash_canon = handle.info_hash().as_string();
            self.prioridades_archivo
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .remove(&hash_canon);
            candado(&self.nombres).remove(&hash_canon);
            candado(&self.renombres).remove(&hash_canon);
            candado(&self.anadidos).remove(&hash_canon);
        }
        self.session
            .delete(id, false)
            .await
            .o_falla("No se pudo quitar el torrent")?;
        Ok(())
    }

    /// Cambia qué rastreadores públicos se añaden a lo que entre desde ahora (vacía = ninguno).
    pub fn fijar_publicos(&self, lista: Vec<String>) {
        *candado(&self.publicos) = lista;
    }

    /// Los públicos que se han añadido a este torrent desde que arrancó el motor.
    #[must_use]
    pub fn publicos_anadidos(&self, infohash: &str) -> Vec<String> {
        candado(&self.anadidos)
            .get(infohash)
            .cloned()
            .unwrap_or_default()
    }

    pub(super) fn con_publicos(&self, bytes: Vec<u8>, infohash: &str) -> Vec<u8> {
        let publicos = candado(&self.publicos).clone();
        if publicos.is_empty() || bencode::es_privado(&bytes) {
            return bytes;
        }
        let Ok(mut lista) = bencode::rastreadores(&bytes) else {
            return bytes;
        };
        if crate::rastreadores::solo_i2p(&lista) {
            return bytes;
        }
        let nuevos: Vec<String> = publicos
            .into_iter()
            .filter(|p| !lista.contains(p))
            .collect();
        if nuevos.is_empty() {
            return bytes;
        }
        lista.extend(nuevos.iter().cloned());
        match bencode::con_rastreadores(&bytes, &lista) {
            Ok(reescrito) => {
                candado(&self.anadidos).insert(infohash.to_string(), nuevos);
                reescrito
            }
            Err(_) => bytes,
        }
    }

    /// Dónde está un torrent: su archivo, o su carpeta si trae varios.
    #[must_use]
    pub fn ruta(&self, infohash: &str) -> Option<PathBuf> {
        ruta_de(self.torrent(infohash).ok()?.as_ref())
    }

    /// Nombre que la persona le ha puesto a la carpeta de un torrent: es el que se enseña, y con él
    /// se la reconoce al recuperarlo. Lo que se comparte sigue llamándose igual para los demás.
    pub fn recordar_nombre(&self, infohash: &str, nombre: &str) {
        candado(&self.nombres).insert(infohash.to_owned(), nombre.to_owned());
    }

    /// Olvida los nombres recordados para un alta que no ha llegado a entrar.
    pub(crate) fn olvidar_nombres(&self, infohash: &str) {
        candado(&self.nombres).remove(infohash);
        candado(&self.renombres).remove(infohash);
    }

    /// El que tiene puesto, si no es el suyo.
    #[must_use]
    pub fn nombre_puesto(&self, infohash: &str) -> Option<String> {
        candado(&self.nombres).get(infohash).cloned()
    }

    /// Infohash v2 entero de un torrent de la sesión, si es v2 o híbrido.
    #[must_use]
    pub fn v2_de(&self, infohash: &str) -> Option<String> {
        let v2 = self.torrent(infohash).ok()?.info_hash_v2()?;
        Some(v2.as_string())
    }

    /// Pide las piezas de la primera a la última, con el final de cada archivo por delante: un vídeo no se
    /// puede abrir sin él. La sesión no lo guarda para el siguiente arranque.
    pub(crate) fn en_orden(&self, infohash: &str, si: bool) -> Result<()> {
        self.torrent(infohash)?.set_piece_order(PieceOrder {
            sequential: si,
            first_last: si,
        });
        Ok(())
    }

    /// A cuántos se envía a la vez; sin tope, a todos los que pidan. Con él tampoco se sale a buscar a quién
    /// enviar lo ya terminado.
    pub(crate) fn repartir(&self, puestos: Option<usize>) {
        self.session.set_peer_rules(PeerRulesConfig {
            upload_slots: puestos,
            seeding_outgoing: puestos.is_none(),
            ..PeerRulesConfig::default()
        });
    }

    /// No habla con esas direcciones, y sí con las que ya no estén entre ellas.
    pub(crate) fn no_hablar_con(&self, vetados: &std::collections::HashSet<std::net::IpAddr>) {
        self.session.set_banned(vetados.iter().copied());
    }

    /// Da a cada uno una parte distinta si `si` y nadie de los conectados lo tiene entero.
    pub(crate) fn supersembrar(&self, infohash: &str, si: impl FnOnce() -> bool) {
        let Ok(handle) = self.torrent(infohash) else {
            return;
        };
        let otra_copia = || {
            handle.live().is_some_and(|vivo| {
                let gente = vivo.per_peer_stats_snapshot(PeerStatsFilter::default());
                gente
                    .peers
                    .values()
                    .any(|p| p.progress.is_some_and(|p| p >= 1.0))
            })
        };
        let toca = si() && !otra_copia();
        if handle.super_seeding() != toca {
            handle.set_super_seeding(toca);
        }
    }

    /// Pregunta ya a sus rastreadores.
    pub(crate) fn preguntar_ya(&self, infohash: &str) -> Result<()> {
        let handle = self.torrent(infohash)?;
        if handle.live().is_none() {
            return Err("está parado: al seguir preguntará solo".into());
        }
        handle.reannounce();
        Ok(())
    }

    /// Sus rastreadores, y si es privado.
    pub(crate) fn rastreadores_de(&self, infohash: &str) -> Result<(Vec<String>, bool)> {
        let handle = self.torrent(infohash)?;
        let privado = handle
            .with_metadata(|m| m.info.info().private)
            .unwrap_or(false);
        let suyos = handle.trackers().into_iter().map(String::from).collect();
        Ok((suyos, privado))
    }

    /// Pone límites a un torrent en marcha. La sesión no los guarda para el siguiente arranque.
    pub fn limitar(&self, infohash: &str, limites: LimitesTorrent) -> Result<()> {
        self.torrent(infohash)?.set_ratelimits(LimitsConfig {
            upload_bps: limites.subida,
            download_bps: limites.bajada,
        });
        Ok(())
    }

    pub(super) fn torrent(&self, infohash: &str) -> Result<Arc<ManagedTorrent>> {
        self.session
            .get(hash_o_id(infohash)?)
            .ok_or_else(|| "ese torrent ya no está".into())
    }

    /// Quita un torrent y lo vuelve a dar de alta con `cambios`. Es la única forma que da librqbit
    /// de cambiarlo de carpeta y de repetir la comprobación del disco.
    pub(super) async fn readmitir(&self, infohash: &str, cambios: Cambios) -> Result<()> {
        let _turno = self.readmision.lock().await;
        self.readmitir_con_turno(infohash, cambios, || ()).await
    }

    /// Como [`Self::readmitir`], para quien ya tiene cogido el turno. Si no lo admite, `antes_de_volver`
    /// devuelve los archivos a su sitio y después se da de alta como estaba: al revés, el motor crearía
    /// otros vacíos donde tienen que volver.
    pub(super) async fn readmitir_con_turno(
        &self,
        infohash: &str,
        cambios: Cambios,
        antes_de_volver: impl FnOnce() + Send,
    ) -> Result<()> {
        let handle = self.torrent(infohash)?;
        let id = TorrentIdOrHash::Hash(handle.info_hash());
        let bytes = bytes_con_sus_rastreadores(&handle)?;
        let carpeta = handle.output_folder().to_path_buf();
        let pausado = handle.is_paused();
        let puestos = self.renombres_de(infohash);
        let alta = |carpeta: &Path, pausado: bool, renombres: &Renombres| {
            let textos = |urls: Vec<reqwest::Url>| urls.into_iter().map(String::from).collect();
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(AddTorrentOptions {
                only_files: handle.only_files(),
                ratelimits: handle.ratelimits(),
                piece_order: handle.piece_order(),
                super_seeding: handle.super_seeding(),
                web_seeds: Some(textos(handle.web_seeds())),
                name_rules: handle
                    .with_metadata(|m| m.info.name_rules())
                    .o_falla("Todavía no se sabe qué trae el torrent")?,
                renames: renombres.clone(),
                ..opciones_sobre_datos(carpeta, pausado)?
            })
        };
        let nueva = alta(
            cambios.carpeta.as_deref().unwrap_or(&carpeta),
            cambios.pausado.unwrap_or(pausado),
            cambios.renombres.as_ref().unwrap_or(&puestos),
        )?;
        let como_estaba = alta(&carpeta, pausado, &puestos)?;

        let clave = clave_prioridad(id);
        candado(&self.prioridades).retain(|(otra, _), _| *otra != clave);
        if cambios.comprobar_todo {
            self.session
                .delete(id, false)
                .await
                .o_falla("No se pudo quitar el torrent")?;
        } else {
            // Con la lista de piezas completas, librqbit comprueba solo una muestra.
            self.session
                .forget_keep_fastresume(id)
                .await
                .o_falla("No se pudo preparar el torrent para moverlo")?;
        }
        if let Err(error) = self
            .session
            .add_torrent(AddTorrent::from_bytes(bytes.clone()), Some(nueva))
            .await
        {
            antes_de_volver();
            self.session
                .add_torrent(AddTorrent::from_bytes(bytes.clone()), Some(como_estaba))
                .await
                .map_err(|otro| {
                    format!(
                        "{}; además no se pudo dejar como estaba: {otro}",
                        crate::fallos::causa(&error)
                    )
                })?;
            return Err(crate::fallos::ajeno(
                "No se pudo mover el torrent",
                format_args!("{error:#}"),
            ));
        }
        Ok(())
    }

    /// Alta de un torrent cuyos datos ya están exactamente en `carpeta`, en pausa: librqbit los
    /// comprueba igual y no transfiere nada hasta que se retome.
    pub async fn agregar_sobre_datos(
        &self,
        bytes: Vec<u8>,
        carpeta: &Path,
        elegidos: Option<Vec<usize>>,
    ) -> Result<String> {
        let infohash = librqbit::torrent_from_bytes(&bytes)
            .map_err(|e| {
                format!(
                    "el archivo .torrent no es válido: {}",
                    crate::fallos::causa(&e)
                )
            })?
            .info_hash
            .as_string();
        if self.session.get(hash_o_id(&infohash)?).is_some() {
            return Err("ese torrent ya está en Undaload".into());
        }
        let opciones = AddTorrentOptions {
            only_files: elegidos,
            ..opciones_sobre_datos(carpeta, true)?
        };
        self.dar_de_alta(&infohash, bytes, opciones).await
    }

    /// Espera a que termine la comprobación del disco y dice si está todo lo elegido.
    pub async fn esperar_comprobacion(&self, infohash: &str) -> Result<bool> {
        let id = hash_o_id(infohash)?;
        let handle = self.session.get(id).ok_or("ese torrent ya no está")?;
        handle
            .wait_until_initialized()
            .await
            .o_falla("No se pudo comprobar el torrent")?;
        Ok(handle.stats().finished)
    }

    /// Comprueba de nuevo, pieza a pieza, lo que hay en el disco.
    ///
    /// # Errors
    /// Si ya se está comprobando, no se puede apuntar o el motor no lo admite otra vez.
    pub async fn comprobar_datos(&self, infohash: &str, apuntes: &dyn Apuntes) -> Result<()> {
        self.comprobar_con(infohash, apuntes, None).await
    }

    async fn comprobar_con(
        &self,
        infohash: &str,
        apuntes: &dyn Apuntes,
        pausado: Option<bool>,
    ) -> Result<()> {
        let _turno = self.readmision.lock().await;
        self.exigir_comprobado(infohash)?;
        // Un instante no está en la sesión ni queda su `.torrent`: si la app se cierra justo ahí, vuelve
        // de lo apuntado.
        apuntes.empezar(&self.apuntar_como_esta(infohash, Vec::new())?)?;
        let cambios = Cambios {
            comprobar_todo: true,
            pausado,
            ..Cambios::default()
        };
        let fin = self.readmitir_con_turno(infohash, cambios, || ()).await;
        if self.torrent(infohash).is_ok() {
            // Si no se borra, al abrir se repone como ya está.
            let _ = apuntes.olvidar();
        }
        fin
    }

    pub(crate) fn exigir_comprobado(&self, infohash: &str) -> Result<()> {
        let handle = self
            .session
            .get(hash_o_id(infohash)?)
            .ok_or("ese torrent ya no está")?;
        if matches!(handle.stats().state, TorrentStatsState::Initializing { .. }) {
            return Err("se están comprobando los datos; espera a que termine".into());
        }
        Ok(())
    }

    /// Añade rastreadores a un torrent no privado; devuelve cuántos eran nuevos.
    pub async fn anadir_rastreadores(&self, infohash: &str, nuevos: &[String]) -> Result<usize> {
        let handle = self.torrent(infohash)?;
        if handle
            .with_metadata(|m| m.info.info().private)
            .o_falla("Todavía no se sabe qué trae el torrent")?
        {
            return Err("un torrent privado solo usa su propio rastreador".into());
        }
        let mut lista = handle.trackers();
        if self.session.peer_net_of(&handle) == librqbit::i2p::PeerNet::I2pOnly
            && !crate::rastreadores::solo_i2p(nuevos)
        {
            return Err(
                "este torrent va solo por I2P: con un rastreador de fuera se vería tu dirección"
                    .into(),
            );
        }
        let antes = lista.len();
        for url in nuevos.iter().filter_map(|u| reqwest::Url::parse(u).ok()) {
            if !lista.contains(&url) {
                lista.push(url);
            }
        }
        let cuantos = lista.len() - antes;
        if cuantos > 0 {
            self.cambiar_rastreadores(&handle, lista).await?;
        }
        Ok(cuantos)
    }

    /// Quita de un torrent los rastreadores de `sobran` que tenga.
    pub async fn retirar_rastreadores(&self, infohash: &str, sobran: &[String]) -> Result<()> {
        let handle = self.torrent(infohash)?;
        let sobran: Vec<reqwest::Url> = sobran
            .iter()
            .filter_map(|u| reqwest::Url::parse(u).ok())
            .collect();
        let mut lista = handle.trackers();
        let antes = lista.len();
        lista.retain(|url| !sobran.contains(url));
        if lista.len() < antes {
            self.cambiar_rastreadores(&handle, lista).await?;
        }
        candado(&self.anadidos).remove(infohash);
        Ok(())
    }

    pub(super) async fn cambiar_rastreadores(
        &self,
        handle: &Arc<ManagedTorrent>,
        lista: Vec<reqwest::Url>,
    ) -> Result<()> {
        self.session
            .update_trackers(handle, lista)
            .await
            .o_falla("No se pudo cambiar la lista de rastreadores")?;
        self.anunciar_al_arrancar(handle);
        // Al reabrir, la sesión lee los rastreadores del `.torrent` que guardó al darlo de alta.
        if let Some(sesion) = &self.sesion {
            let ruta = sesion.join(format!("{}.torrent", handle.info_hash().as_string()));
            let bytes = bytes_con_sus_rastreadores(handle)?;
            tokio::task::spawn_blocking(move || crate::guardado::guardar(&ruta, &bytes)).await??;
        }
        Ok(())
    }

    /// Mientras un torrent arranca, librqbit guarda la lista nueva pero sigue anunciándose a la de
    /// antes: en cuanto está en marcha se vuelve a aplicar.
    fn anunciar_al_arrancar(&self, handle: &Arc<ManagedTorrent>) {
        if handle.live().is_some() || handle.is_paused() {
            return;
        }
        let (sesion, handle) = (Arc::clone(&self.session), Arc::clone(handle));
        tokio::spawn(async move {
            if handle.wait_until_initialized().await.is_err() || handle.is_paused() {
                return;
            }
            // Si entretanto se ha quitado, reanudarlo lo devolvería a la vida.
            let sigue = sesion
                .get(handle.id().into())
                .is_some_and(|otro| Arc::ptr_eq(&otro, &handle));
            if sigue {
                let _ = sesion.update_trackers(&handle, handle.trackers()).await;
            }
        });
    }

    /// La persona ha llevado los archivos a otro sitio y dice dónde: sigue desde allí. Vale esa carpeta o la suya
    /// dentro de ella. Tienen que estar todos y ser los suyos: se comprueban antes de darlo por bueno. De uno que no llegó
    /// a estar entero (`entera`) basta con que valga algo de lo que hay, y sigue bajando el resto.
    ///
    /// # Errors
    /// Si no están, no son o no se puede apuntar. Entonces todo sigue como estaba, y ahí no se ha escrito nada.
    pub async fn usar_carpeta(
        &self,
        infohash: &str,
        elegida: &Path,
        entera: bool,
        esperar: bool,
        apuntes: &dyn Apuntes,
    ) -> Result<PathBuf> {
        let _turno = self.readmision.lock().await;
        if esperar {
            // Con el turno cogido no empieza otra. Si la que hay sale mal, aquí se comprueba de nuevo.
            let _ = self.esperar_comprobacion(infohash).await;
        }
        self.exigir_comprobado(infohash)?;
        if !elegida.is_absolute() || !elegida.is_dir() {
            return Err("esa carpeta no existe".into());
        }
        let elegida = std::fs::canonicalize(elegida)?;
        let handle = self.torrent(infohash)?;
        let vieja = handle.output_folder().to_path_buf();
        let miden: Vec<(PathBuf, u64)> = self
            .elegidos_y_medidas(infohash)
            .into_iter()
            .filter_map(|(ruta, mide)| Some((ruta.strip_prefix(&vieja).ok()?.to_owned(), mide)))
            .collect();
        let estan = |carpeta: &Path| {
            let esta = |(relativa, mide): &&(PathBuf, u64)| {
                let hay = carpeta.join(relativa).symlink_metadata();
                hay.is_ok_and(|m| m.is_file() && (m.len() == *mide || !entera && m.len() < *mide))
            };
            miden.iter().filter(esta).count()
        };
        let suya = vieja.file_name().map(|nombre| elegida.join(nombre));
        let (cuantos, nueva) = std::iter::once(elegida)
            .chain(suya)
            .map(|c| (estan(&c), c))
            .max_by_key(|(cuantos, _)| *cuantos)
            .ok_or("esa carpeta no existe")?;
        if cuantos == 0 {
            return Err("en esa carpeta no están sus archivos".into());
        }
        if cuantos < miden.len() {
            return Err(format!(
                "en esa carpeta faltan {} de sus {} archivos",
                miden.len() - cuantos,
                miden.len()
            )
            .into());
        }
        // Uno que se paró porque no los encontraba no lo paró nadie.
        let estaba_parado = handle.is_paused() && !self.no_coincide(infohash);
        drop(handle);
        let vuelta = self.apuntar_como_esta(infohash, Vec::new())?;
        apuntes.empezar(&vuelta)?;
        let fin = async {
            let cambios = Cambios {
                carpeta: Some(nueva.clone()),
                // Hasta saber que son los suyos no se comparte ni se escribe nada.
                pausado: Some(true),
                comprobar_todo: true,
                ..Cambios::default()
            };
            self.readmitir_con_turno(infohash, cambios, || ()).await?;
            let esta_todo = self.esperar_comprobacion(infohash).await?;
            let hay_algo = || {
                self.progreso_bytes(infohash)
                    .is_some_and(|(van, _)| van > 0)
            };
            if !esta_todo && (entera || !hay_algo()) {
                return Err("lo que hay en esa carpeta no es lo de este torrent".into());
            }
            apuntes.terminar(&Quedan {
                ruta: self.ruta(infohash),
                ..Quedan::default()
            })
        }
        .await;
        if let Err(error) = fin {
            // Parado: donde estaba no hay nada, y en marcha lo bajaría otra vez sin que nadie lo haya pedido.
            return Err(self.volver(infohash, &vuelta, true, apuntes, error).await);
        }
        if !estaba_parado {
            self.retomar(infohash).await?;
        }
        Ok(nueva)
    }

    /// Lleva los datos de un torrent a `destino` y sigue desde allí. Solo mueve los archivos del
    /// torrent y no pisa nada. Entre discos distintos copia, comprueba la copia entera y después
    /// retira los originales. Devuelve la carpeta donde quedan. Con `marcha` se sabe cuánto lleva copiado y se
    /// puede dejar mientras copia.
    ///
    /// # Errors
    /// Si no cabe, en el destino hay algo con sus nombres o no se puede mover o apuntar. Entonces todo
    /// sigue donde estaba.
    pub async fn mover(
        &self,
        infohash: &str,
        destino: &Path,
        apuntes: &dyn Apuntes,
        marcha: Option<Arc<Marcha>>,
    ) -> Result<PathBuf> {
        let _turno = self.readmision.lock().await;
        self.exigir_comprobado(infohash)?;
        if !destino.is_absolute() || !destino.is_dir() {
            return Err("esa carpeta no existe".into());
        }
        let destino = std::fs::canonicalize(destino)?;
        let (vieja, rutas) = self.rutas_archivos(infohash)?;
        let relativas: Vec<PathBuf> = rutas
            .iter()
            .filter_map(|r| r.strip_prefix(&vieja).ok().map(Path::to_path_buf))
            .collect();
        let vieja_canon = std::fs::canonicalize(&vieja).unwrap_or_else(|_| vieja.clone());
        let base =
            std::fs::canonicalize(&self.carpeta_base).unwrap_or_else(|_| self.carpeta_base.clone());
        let id = hash_o_id(infohash)?;
        let handle = self.session.get(id).ok_or("ese torrent ya no está")?;
        // Uno de varios archivos va siempre en su propia carpeta.
        let nueva = if relativas.len() > 1 {
            let propia = match vieja_canon.file_name() {
                Some(nombre) if vieja_canon != base => nombre.to_string_lossy().into_owned(),
                _ => sanitizar_nombre_carpeta(&handle.name().unwrap_or_default()),
            };
            destino.join(propia)
        } else {
            destino.clone()
        };
        if nueva == vieja_canon {
            return Err("los datos ya están en esa carpeta".into());
        }
        if relativas.len() > 1 && vieja_canon != base && nueva.starts_with(&vieja_canon) {
            return Err("no se puede mover una carpeta dentro de sí misma".into());
        }
        for relativa in &relativas {
            if nueva.join(relativa).symlink_metadata().is_ok() {
                return Err(format!(
                    "en esa carpeta ya hay un archivo llamado «{}»",
                    relativa.display()
                )
                .into());
            }
        }
        let mismo_disco = mismo_dispositivo(&vieja_canon, &destino);
        if !mismo_disco {
            let hace_falta: u64 = rutas
                .iter()
                .filter_map(|r| r.metadata().ok())
                .map(|m| m.len())
                .sum();
            if crate::salud::espacio_libre_bytes(&destino).is_some_and(|libre| libre < hace_falta) {
                return Err("no hay sitio suficiente en el disco de destino".into());
            }
            if let Some(marcha) = &marcha {
                let suyos = rutas.iter().filter_map(|r| r.symlink_metadata().ok());
                let bytes = suyos
                    .filter(std::fs::Metadata::is_file)
                    .map(|m| por_copiar(&m))
                    .sum();
                marcha.empezar(bytes);
            }
        }
        let estaba_parado = handle.is_paused();
        let antes = estadisticas(&handle).progress_bytes;
        let pares = relativas
            .iter()
            .map(|r| (vieja.join(r), nueva.join(r)))
            // Lo que aún no se ha bajado no existe; un enlace simbólico no es nuestro.
            .filter(|(de, _)| de.symlink_metadata().is_ok_and(|m| m.is_file()))
            .collect();
        let vuelta = self.apuntar_como_esta(infohash, pares)?;
        apuntes.empezar(&vuelta)?;
        let traslado = Traslado {
            de: vieja.clone(),
            a: nueva.clone(),
            relativas,
        };
        let mut movidos = Vec::new();
        // Una de la persona, aunque esté vacía, no se quita.
        let hay_que_hacerla = nueva.symlink_metadata().is_err();
        let fin = async {
            if !estaba_parado {
                self.session
                    .pause(&handle)
                    .await
                    .o_falla("No se pudo pausar el torrent")?;
            }
            let para_mover = traslado.clone();
            let suya = marcha.clone();
            movidos = tokio::task::spawn_blocking(move || para_mover.llevar(suya.as_deref()))
                .await
                .map_err(|e| format!("no se pudo mover: {}", crate::fallos::causa(&e)))??;
            let hay_copias = movidos.iter().any(|m| m.copiado);
            // Desde aquí el torrent ya va con lo nuevo.
            if hay_copias && marcha.is_some_and(|m| !m.rematar()) {
                return Err(DEJADO.into());
            }
            let cambios = Cambios {
                carpeta: Some(nueva.clone()),
                // Con copias de por medio no se transfiere nada hasta haberlas comprobado.
                pausado: Some(hay_copias || estaba_parado),
                comprobar_todo: hay_copias,
                ..Cambios::default()
            };
            self.readmitir_con_turno(infohash, cambios, || traslado.deshacer(&movidos))
                .await?;
            if hay_copias {
                let comprobada = self.esperar_comprobacion(infohash).await.is_ok();
                let despues = self.progreso_bytes(infohash).map_or(0, |(hecho, _)| hecho);
                if !comprobada || despues < antes {
                    return Err(
                        "la copia no coincide con el original; todo sigue donde estaba".into(),
                    );
                }
            }
            apuntes.terminar(&Quedan {
                ruta: self.ruta(infohash),
                ..Quedan::default()
            })?;
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(hay_copias)
        }
        .await;
        let hay_copias = match fin {
            Ok(hay_copias) => hay_copias,
            Err(error) => {
                let error = self
                    .volver(infohash, &vuelta, estaba_parado, apuntes, error)
                    .await;
                // Los que se movieron ya han vuelto; las copias sobran.
                traslado.deshacer(&movidos);
                if hay_que_hacerla {
                    let _ = std::fs::remove_dir(&nueva);
                }
                return Err(error);
            }
        };
        traslado.limpiar(&movidos, &base);
        if hay_copias && !estaba_parado {
            self.retomar(infohash).await?;
        }
        Ok(nueva)
    }

    pub(super) fn preparar_destino(&self, destino: Option<&Path>) -> Result<PathBuf> {
        let base = destino.unwrap_or(&self.carpeta_base).to_path_buf();
        crate::salud::crear_carpeta_segura(&base).map_err(|e| {
            let causa = crate::salud::CausaFallo::clasificar_io(&e, Some(&base));
            if causa == crate::salud::CausaFallo::Otro {
                format!(
                    "no se pudo crear la carpeta de destino {}: {}",
                    base.display(),
                    crate::fallos::causa(&e)
                )
            } else {
                causa.mensaje_usuario(Some(&base))
            }
        })?;
        Ok(base)
    }
}

/// Qué piezas hay y cuántos de los conectados tienen cada una.
fn tira(handle: &ManagedTorrent) -> Vec<Tramo> {
    let Ok((piezas, total)) = handle.have_pieces() else {
        return Vec::new();
    };
    let gente = handle.live().map(|vivo| vivo.piece_availability());
    detalle::resumir(total as usize, |i| {
        let esta = piezas
            .get(i / 8)
            .is_some_and(|b| b & (0x80 >> (i % 8)) != 0);
        let tienen = gente.as_ref().and_then(|g| g.get(i).copied());
        (f32::from(u8::from(esta)), tienen)
    })
}
