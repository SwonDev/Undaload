use super::mega::FalloDescifrado;
use super::relevo::{Cotejo, NO_ERA, NO_SIGUE, OTRO_ARCHIVO, motivo_perdido, rechazo, recortar};
use super::respuesta::{consta_que_es_igual, hay_que_abrirla, if_range_fuerte};
use super::ritmo::Ritmo;
use super::*;

/// Lo que dice una que espera a que ande el proxy de la persona.
pub(crate) fn espera_a_su_proxy(dicho: &str) -> String {
    format!("No hay conexión: {dicho}. Seguirá sola cuando se pueda.")
}

/// Por qué se deja de intentar una descarga.
pub(super) struct Parada {
    motivo: String,
    /// Lo que tiene que volver para seguir sola.
    espera: Option<CausaFallo>,
    /// Su enlace ya no vale.
    perdido: bool,
    /// El sitio pide algo de la cuenta.
    cuenta: Option<Falta>,
    /// Su servidor pide usuario y contraseña.
    puerta: Option<Puerta>,
    /// Le toca a otra: vuelve a la cola.
    cede: bool,
    /// Si el alojamiento marcó un límite, conservar su espera incluso tras cerrar la app.
    reintentar_despues: Option<Duration>,
}

impl Parada {
    fn por(motivo: String) -> Self {
        Self {
            motivo,
            espera: None,
            perdido: false,
            cuenta: None,
            puerta: None,
            cede: false,
            reintentar_despues: None,
        }
    }
}

/// La hora de este Mac dentro de `espera`. Un minuto de más: a esa hora en punto aún no ha pasado.
pub(super) fn hora_dentro_de(espera: Duration) -> String {
    let ahora = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    crate::firmas::en_hora_local(ahora + espera.as_secs() + 60).1
}

impl Directas {
    pub(super) async fn ejecutar_descarga(&self, id: &str) {
        let resultado = self.descargar_con_reintentos(id).await;
        self.olvidar_escritura(id);
        let sin_novedad = resultado.as_ref().map_or_else(|p| p.cede, |()| true);
        // De la que falla no: puede volver a intentarse, y sin su clave no serviría de nada.
        let borrar_clave = resultado.is_ok();
        {
            let mut st = bloquear(&self.inner.estado);
            let cortada = st.cortada(id);
            if !cortada {
                st.activas.remove(id);
                st.tareas.remove(id);
            }
            if resultado.is_err() && self.inner.cerrando.load(Ordering::Acquire) {
                // No ha fallado: sigue al abrir la app, desde lo que ya está apuntado.
                self.apuntar(&serializar_estado(&st));
                return;
            }
            if let Some(entrada) = st.entradas.iter_mut().find(|e| e.id == id) {
                match resultado {
                    Ok(()) => {
                        entrada.estado = EstadoDescarga::Completada;
                        entrada.velocidad = None;
                        entrada.restante = None;
                        entrada.fallo = None;
                        entrada.espera_auto = None;
                        entrada.espera_del_sitio = false;
                        entrada.reintentar_despues = None;
                        entrada.proximo_reintento = None;
                        entrada.reintentos_espera = 0;
                        entrada.perdido = false;
                        entrada.cuenta = None;
                        entrada.puerta = None;
                        entrada.relevado = None;
                        if let Some(total) = entrada.tamano {
                            entrada.descargado = total;
                        }
                    }
                    Err(Parada {
                        motivo,
                        espera,
                        perdido,
                        cuenta,
                        puerta,
                        cede,
                        reintentar_despues,
                    }) => {
                        // Si está bajando, es la que ha venido detrás.
                        let suya = entrada.estado == EstadoDescarga::Descargando && !cortada;
                        if suya && cede {
                            entrada.estado = EstadoDescarga::EnCola;
                            entrada.velocidad = None;
                            entrada.restante = None;
                        } else if suya {
                            entrada.estado = EstadoDescarga::Error;
                            entrada.velocidad = None;
                            entrada.restante = None;
                            entrada.fallo = Some(motivo);
                            entrada.espera_auto = espera;
                            entrada.espera_del_sitio = reintentar_despues.is_some();
                            entrada.perdido = perdido;
                            entrada.cuenta = cuenta;
                            entrada.puerta = puerta;
                            if espera.is_some() || reintentar_despues.is_some() {
                                entrada.reintentos_espera =
                                    entrada.reintentos_espera.saturating_add(1);
                                let demora = reintentar_despues.unwrap_or_else(|| {
                                    espera_reintento(espera, entrada.reintentos_espera)
                                });
                                entrada.reintentar_despues =
                                    reintentar_despues.map(|d| d.as_secs());
                                entrada.proximo_reintento = Some(Instant::now() + demora);
                            } else {
                                entrada.proximo_reintento = None;
                                entrada.reintentos_espera = 0;
                                entrada.reintentar_despues = None;
                            }
                        }
                    }
                }
            }
        }
        let lista = serializar_estado(&bloquear(&self.inner.estado));
        if borrar_clave {
            if self.guardar(&lista).is_ok() {
                let gestor = self.clone();
                let id = id.to_owned();
                let _ = tokio::task::spawn_blocking(move || {
                    let _turno = bloquear(&gestor.inner.turno_almacen_mega);
                    let _ = gestor.limpiar_clave_mega(&id);
                })
                .await;
            } else {
                self.apuntar_pronto();
            }
        } else if sin_novedad {
            self.apuntar_pronto();
        } else {
            // Por qué se ha parado se guarda ya: son pocas, y al volver a abrir hay que saberlo.
            self.apuntar(&lista);
        }
        self.inner.despertar.notify_one();
    }

    pub(super) async fn descargar_con_reintentos(
        &self,
        id: &str,
    ) -> std::result::Result<(), Parada> {
        self.fijar_clave_mega(id);
        let mut intento = 0u32;
        let mut renovado_con = None;
        let mut repetida = false;
        loop {
            match self.intentar_descarga(id).await {
                Ok(()) => return Ok(()),
                Err(ErrorIntento::EnEspera { causa, motivo }) => {
                    return Err(Parada {
                        espera: Some(causa),
                        ..Parada::por(motivo)
                    });
                }
                Err(ErrorIntento::Cuenta(falta)) => {
                    return Err(Parada {
                        cuenta: Some(falta),
                        ..Parada::por(falta.frase())
                    });
                }
                Err(ErrorIntento::Puerta(puerta)) => {
                    return Err(Parada {
                        puerta: Some(puerta.clone()),
                        ..Parada::por(puerta.frase())
                    });
                }
                Err(ErrorIntento::Cuota { motivo, espera }) => {
                    return Err(Parada {
                        espera: None,
                        reintentar_despues: Some(espera),
                        ..Parada::por(motivo)
                    });
                }
                Err(ErrorIntento::Perdido(motivo)) => {
                    // Se pide otro una vez, y otra más solo si con el anterior bajó algo.
                    let bajado = self.bajado(id);
                    let motivo = if renovado_con == Some(bajado) {
                        motivo
                    } else {
                        renovado_con = Some(bajado);
                        match self.renovar_enlace(id).await {
                            Ok(true) => {
                                intento = 0;
                                continue;
                            }
                            Ok(false) => motivo,
                            Err(motivo) => motivo,
                        }
                    };
                    return Err(Parada {
                        perdido: true,
                        ..Parada::por(motivo)
                    });
                }
                Err(ErrorIntento::Cede) => {
                    return Err(Parada {
                        cede: true,
                        ..Parada::por(ErrorIntento::Cede.into_motivo())
                    });
                }
                // Pudo llegar mal por el camino: se repite entera una vez, y si vuelve a salir otra cosa se dice.
                Err(ErrorIntento::HuellaDistinta(motivo)) if !repetida && self.sigue_activa(id) => {
                    undaload_sistema::diario::anotar(
                        "directas",
                        &format!("{motivo}; se repite una vez"),
                    );
                    repetida = true;
                    intento = 0;
                }
                Err(
                    ErrorIntento::FalloEspejo(motivo)
                    | ErrorIntento::HuellaDistinta(motivo)
                    | ErrorIntento::NoRecuperable(motivo),
                ) => return Err(Parada::por(motivo)),
                Err(ErrorIntento::Transitorio {
                    motivo,
                    espera_sugerida,
                }) => {
                    if !self.sigue_activa(id) {
                        return Err(Parada::por(motivo));
                    }
                    // Si pide un rato largo, repetir antes sería no hacerle caso.
                    let pide_mucho = espera_sugerida.is_some_and(|e| e > BACKOFF_ESPERA_MAX);
                    if intento >= MAX_REINTENTOS || pide_mucho {
                        // Tras los reintentos rápidos, espera a que vuelvan la red o el servidor sin rendirse
                        // ni perder lo bajado, y dice cuál de los dos es.
                        let (causa, dicho) = self.por_quien_espera_red(&motivo);
                        // Poco se cumple entre reintento y reintento; una pausa larga se apunta.
                        let larga = |d: &Duration| *d > BACKOFF_ESPERA_MAX;
                        let pedida = espera_sugerida
                            .filter(larga)
                            .map(|d| d.min(ESPERA_PEDIDA_MAX));
                        // Si es el servidor quien pide la pausa, se dice hasta qué hora.
                        let hasta = pedida
                            .filter(|_| causa == CausaFallo::Servidor)
                            .and_then(|d| Percance::de(&motivo).sigue_sola_a(&hora_dentro_de(d)));
                        return Err(Parada {
                            espera: Some(causa),
                            reintentar_despues: pedida,
                            ..Parada::por(hasta.unwrap_or(dicho))
                        });
                    }
                    let exp = 1u32 << intento.min(5);
                    let espera = BACKOFF_BASE
                        .saturating_mul(exp)
                        .max(espera_sugerida.unwrap_or(Duration::ZERO))
                        .min(BACKOFF_ESPERA_MAX);
                    intento += 1;
                    tokio::time::sleep(espera).await;
                    if !self.sigue_activa(id) {
                        return Err(Parada::por("descarga pausada".to_owned()));
                    }
                }
            }
        }
    }

    /// A qué espera una que no ha podido seguir por `motivo`, y cómo se dice: al proxy de la persona, a la red o al
    /// servidor.
    fn por_quien_espera_red(&self, motivo: &str) -> (CausaFallo, String) {
        if self.por_tor {
            let tor = bloquear(&self.inner.tor).clone();
            if let Some(falta) = crate::por_tor::falta(tor.as_ref()) {
                return (CausaFallo::RedCaida, falta);
            }
            let pega = Percance::de(motivo);
            return (pega.causa(), pega.sigue_sola_de(motivo));
        }
        let suyo = self
            .interfaz()
            .and_then(|p| undaload_sources::net::proxy::fallo(&p));
        if let Some(f) = suyo {
            return (CausaFallo::RedCaida, espera_a_su_proxy(f.dicho()));
        }
        let pega = Percance::de(motivo);
        (pega.causa(), pega.sigue_sola_de(motivo))
    }

    pub(super) fn sigue_activa(&self, id: &str) -> bool {
        if self.inner.cerrando.load(Ordering::Acquire) {
            return false;
        }
        let st = bloquear(&self.inner.estado);
        st.entradas
            .iter()
            .any(|e| e.id == id && e.estado == EstadoDescarga::Descargando)
    }

    pub(super) async fn intentar_descarga(
        &self,
        id: &str,
    ) -> std::result::Result<(), ErrorIntento> {
        if let Some(espera) = self.espera_a_tor() {
            return Err(espera);
        }
        let (
            url_inicial,
            espejos_guardados,
            nombre_solicitado,
            carpeta,
            mut ruta_final_actual,
            mut etag_actual,
            mut lm_actual,
            mut tamano_actual,
            mut partes_actual,
            relevado,
        ) = {
            let st = bloquear(&self.inner.estado);
            let Some(e) = st.entradas.iter().find(|e| e.id == id) else {
                return Err(ErrorIntento::NoRecuperable(
                    "la descarga ya no existe".to_owned(),
                ));
            };
            (
                e.url.clone(),
                e.espejos.clone(),
                e.nombre_solicitado.clone(),
                e.carpeta.clone(),
                e.ruta_final.clone(),
                e.etag.clone(),
                e.last_modified.clone(),
                e.tamano,
                e.partes.clone(),
                e.relevado.is_some(),
            )
        };

        crear_carpeta_segura(&carpeta).map_err(|e| error_io_directa(&e, &carpeta))?;
        if let Err(causa) = carpeta_escribible(&carpeta) {
            return Err(ErrorIntento::EnEspera {
                causa,
                motivo: causa.mensaje_usuario(Some(&carpeta)),
            });
        }

        let resuelto = if enlaces::reconocer(&url_inicial).is_some() {
            Some(self.resolver_enlace_para_descargar(&url_inicial).await?)
        } else {
            None
        };

        let mut candidatos: Vec<String> = Vec::new();
        let principal = resuelto
            .as_ref()
            .map_or(url_inicial.as_str(), |r| r.url.as_str());
        candidatos.push(principal.to_owned());
        if let Some(r) = &resuelto {
            for espejo in &r.espejos {
                if validar_y_parsear_url(espejo, self.politica_para(espejo)).is_ok()
                    && !candidatos.contains(espejo)
                {
                    candidatos.push(espejo.clone());
                }
            }
        }
        for espejo in &espejos_guardados {
            if validar_y_parsear_url(espejo, self.politica_para(espejo)).is_ok()
                && !candidatos.contains(espejo)
            {
                candidatos.push(espejo.clone());
            }
        }

        let mut ultimo_error: Option<ErrorIntento> = None;
        let mut forzar_desde_cero = false;
        for (idx_espejo, url_archivo) in candidatos.iter().enumerate() {
            if !self.sigue_activa(id) {
                return Err(ErrorIntento::NoRecuperable("descarga pausada".to_owned()));
            }
            let es_ultimo = idx_espejo + 1 == candidatos.len();
            let ctx = IntentoArchivo {
                id,
                url_inicial: &url_inicial,
                url_archivo,
                resuelto: resuelto.as_ref(),
                nombre_solicitado: nombre_solicitado.as_deref(),
                carpeta: &carpeta,
                ruta_final_prev: ruta_final_actual.clone(),
                etag_prev: etag_actual.clone(),
                lm_prev: lm_actual.clone(),
                tamano_prev: tamano_actual,
                partes_prev: if forzar_desde_cero {
                    Vec::new()
                } else {
                    partes_actual.clone()
                },
                es_espejo_alternativo: idx_espejo > 0,
                // Si lo que se bajó no era, una de ellas miente: de una en una se sabe cuál.
                otras: if forzar_desde_cero {
                    Vec::new()
                } else {
                    let otra = |c: &&String| *c != url_archivo && !de_archivos(c);
                    candidatos.iter().filter(otra).cloned().collect()
                },
                relevado,
            };
            match self.descargar_desde_url(ctx).await {
                Ok(()) => return Ok(()),
                Err(ErrorIntento::NoRecuperable(motivo)) => {
                    return Err(ErrorIntento::NoRecuperable(motivo));
                }
                Err(ErrorIntento::EnEspera { causa, motivo }) => {
                    return Err(ErrorIntento::EnEspera { causa, motivo });
                }
                Err(ErrorIntento::HuellaDistinta(motivo)) => {
                    // La huella manda: descartamos parcial y validadores antes de probar otro espejo.
                    forzar_desde_cero = true;
                    etag_actual = None;
                    lm_actual = None;
                    tamano_actual = None;
                    partes_actual.clear();
                    ruta_final_actual = None;
                    ultimo_error = Some(ErrorIntento::HuellaDistinta(motivo));
                    if es_ultimo {
                        break;
                    }
                }
                Err(e) => {
                    if !self.sigue_activa(id) {
                        return Err(ErrorIntento::NoRecuperable("descarga pausada".to_owned()));
                    }
                    // Que uno ya no valga no dice nada de los demás: manda lo que se puede repetir.
                    ultimo_error = Some(match (ultimo_error, e) {
                        (
                            Some(
                                previo @ (ErrorIntento::Transitorio { .. }
                                | ErrorIntento::Cuota { .. }
                                | ErrorIntento::Cede
                                | ErrorIntento::HuellaDistinta(_)),
                            ),
                            ErrorIntento::Perdido(_),
                        )
                        | (Some(previo @ ErrorIntento::Perdido(_)), ErrorIntento::FalloEspejo(_))
                        // Lo que falta lo puede poner la persona.
                        | (
                            Some(previo @ ErrorIntento::Puerta(_)),
                            ErrorIntento::Perdido(_) | ErrorIntento::FalloEspejo(_),
                        ) => previo,
                        (_, nuevo) => nuevo,
                    });
                    if !es_ultimo {
                        let st = bloquear(&self.inner.estado);
                        if let Some(ent) = st.entradas.iter().find(|e| e.id == id) {
                            ruta_final_actual = ent.ruta_final.clone();
                            etag_actual = ent.etag.clone();
                            lm_actual = ent.last_modified.clone();
                            tamano_actual = ent.tamano;
                            partes_actual = ent.partes.clone();
                        }
                    }
                }
            }
        }
        Err(ultimo_error.unwrap_or_else(|| {
            ErrorIntento::FalloEspejo("no se pudo descargar el archivo".to_owned())
        }))
    }

    pub(super) async fn descargar_desde_url(
        &self,
        ctx: IntentoArchivo<'_>,
    ) -> std::result::Result<(), ErrorIntento> {
        if ftp::es_ftp(ctx.url_archivo) {
            return self.bajar_por_ftp(ctx).await;
        }
        if sftp::es_sftp(ctx.url_archivo) {
            return self.bajar_por_sftp(ctx).await;
        }
        if carpeta::es_de_carpeta(ctx.url_archivo) {
            return self.traer_de_carpeta(ctx).await;
        }
        let IntentoArchivo {
            id,
            url_inicial,
            url_archivo,
            resuelto,
            nombre_solicitado,
            carpeta,
            ruta_final_prev,
            etag_prev,
            lm_prev,
            tamano_prev,
            mut partes_prev,
            es_espejo_alternativo,
            otras,
            relevado,
        } = ctx;
        let motivo_html = resuelto.map_or_else(
            || "El enlace ya no vale: da una página en lugar del archivo".to_owned(),
            |r| {
                format!(
                    "{} ha dado una página en lugar del archivo: puede que el enlace no exista, pida una cuenta o haya llegado a su límite",
                    r.alojamiento.nombre()
                )
            },
        );

        let nombre_previsto = {
            let st = bloquear(&self.inner.estado);
            st.entradas
                .iter()
                .find(|e| e.id == id)
                .map(|e| e.nombre.clone())
                .unwrap_or_default()
        };
        let consta_archivo =
            resuelto.is_some() || tamano_prev.is_some() || etag_prev.is_some() || lm_prev.is_some();
        let es_pagina =
            |m: &MetadatosRespuesta| es_pagina_y_no_archivo(m, &nombre_previsto, consta_archivo);
        let no_sigue = || ErrorIntento::Perdido(NO_SIGUE.to_owned());

        // Reanudación por partes si ya teníamos partes persistidas y el parcial mide el tamaño esperado.
        if !partes_prev.is_empty()
            && let (Some(ruta_final), Some(total)) = (&ruta_final_prev, tamano_prev)
            && total > 0
            && total <= MAX_TAMANO_BYTES
        {
            let ruta_parcial = ruta_parcial_de(ruta_final);
            let len_en_disco = tokio::fs::metadata(&ruta_parcial)
                .await
                .map(|m| m.len())
                .unwrap_or(0);
            if len_en_disco == total {
                let resultado = self
                    .por_partes_o_entero(
                        ContextoPartes {
                            id,
                            url_archivo,
                            carpeta,
                            ruta_final: ruta_final.clone(),
                            total,
                            partes_iniciales: partes_prev.clone(),
                            etag_ref: etag_prev.clone(),
                            lm_ref: lm_prev.clone(),
                            motivo_html: &motivo_html,
                            crecer: resuelto.is_none(),
                            espejos: otras.clone(),
                        },
                        None,
                    )
                    .await?;
                match resultado {
                    ResultadoPartes::Completa => return Ok(()),
                    _ if relevado => return Err(no_sigue()),
                    _ => {
                        // Con su tamaño y sin partes parecería entero: si no se quita, no se olvidan.
                        quitar_si_esta(&ruta_parcial)
                            .await
                            .map_err(|e| error_io_directa(&e, carpeta))?;
                        self.limpiar_partes(id);
                        partes_prev.clear();
                    }
                }
            } else if relevado && len_en_disco > 0 {
                return Err(no_sigue());
            } else {
                // Bajado por partes tiene huecos: no vale como lo que se baja de seguido.
                quitar_si_esta(&ruta_parcial)
                    .await
                    .map_err(|e| error_io_directa(&e, carpeta))?;
                self.limpiar_partes(id);
                partes_prev.clear();
            }
        }

        let mut offset = match ruta_final_prev.as_ref().map(|r| ruta_parcial_de(r)) {
            Some(p) if p.is_file() && partes_prev.is_empty() => {
                tokio::fs::metadata(&p).await.map(|m| m.len()).unwrap_or(0)
            }
            _ => 0,
        };
        if es_espejo_alternativo && offset > 0 && etag_prev.is_none() && lm_prev.is_none() {
            offset = 0;
        }
        let relevado = relevado && offset > 0;
        // Se cortó con todo bajado y sin llegar a guardarlo con su nombre.
        if relevado
            && tamano_prev == Some(offset)
            && let Some(ruta_final) = &ruta_final_prev
        {
            return self
                .finalizar_descarga(
                    id,
                    carpeta,
                    ruta_final.clone(),
                    ruta_parcial_de(ruta_final),
                    offset,
                )
                .await;
        }

        // Con una huella publicada, lo dice ella al acabar.
        let con_huella = self.con_huella(id);
        let mut cotejado = false;
        let mut reiniciar_si_416 = true;
        let (mut resp, mut meta) = loop {
            let pedida = Instant::now();
            let r = self
                .abrir_respuesta_segura(
                    url_archivo,
                    offset,
                    None,
                    etag_prev.as_deref(),
                    lm_prev.as_deref(),
                )
                .await?;
            bloquear(&self.inner.servidores).contesta(
                servidor_de(url_inicial),
                pedida.elapsed(),
                Instant::now(),
            );
            let status = r.status();
            let m = MetadatosRespuesta::desde(&r);
            // Puede que lo que no admita sea continuar, o un trozo tan grande.
            if status == StatusCode::FORBIDDEN
                && offset > 0
                && let (Some(ruta_final), Some(total)) = (&ruta_final_prev, tamano_prev)
                && offset < total
            {
                return self
                    .continuar_a_trozos(ContextoPartes {
                        id,
                        url_archivo,
                        carpeta,
                        ruta_final: ruta_final.clone(),
                        total,
                        partes_iniciales: vec![
                            ParteDirecta {
                                indice: 0,
                                inicio: 0,
                                fin: offset - 1,
                                descargado: offset,
                                terminada: true,
                            },
                            ParteDirecta {
                                indice: 1,
                                inicio: offset,
                                fin: total - 1,
                                descargado: 0,
                                terminada: false,
                            },
                        ],
                        etag_ref: etag_prev.clone(),
                        lm_ref: lm_prev.clone(),
                        motivo_html: &motivo_html,
                        crecer: false,
                        espejos: Vec::new(),
                    })
                    .await;
            }
            if enlace_perdido(status) {
                return Err(ErrorIntento::Perdido(motivo_perdido(status)));
            }
            if status.is_success() && es_pagina(&m) {
                return Err(ErrorIntento::Perdido(motivo_html));
            }
            if relevado
                && (status == StatusCode::RANGE_NOT_SATISFIABLE
                    || status.is_success()
                        && !(status == StatusCode::PARTIAL_CONTENT
                            && m.content_range.is_some_and(|rg| {
                                rg.inicio == offset && Some(rg.total) == tamano_prev
                            })
                            && validadores_coherentes(
                                etag_prev.as_deref(),
                                lm_prev.as_deref(),
                                m.etag.as_deref(),
                                m.last_modified.as_deref(),
                            )))
            {
                return Err(no_sigue());
            }
            // Con otro tamaño, lo que hay ahora en esa dirección no es lo que se estaba bajando.
            if offset > 0
                && !es_espejo_alternativo
                && status.is_success()
                && tamano_prev.is_some()
                && m.total_estimado != tamano_prev
                && (status == StatusCode::OK || m.content_range.is_some())
            {
                return Err(ErrorIntento::Perdido(OTRO_ARCHIVO.to_owned()));
            }
            if status == StatusCode::RANGE_NOT_SATISFIABLE && offset > 0 && reiniciar_si_416 {
                reiniciar_si_416 = false;
                offset = 0;
                if let Some(parcial) = ruta_final_prev.as_ref().map(|p| ruta_parcial_de(p)) {
                    let _ = tokio::fs::remove_file(parcial).await;
                }
                continue;
            }
            if status == StatusCode::PARTIAL_CONTENT
                && m.content_range.is_none_or(|rg| rg.inicio != offset)
            {
                if !reiniciar_si_416 || offset == 0 {
                    return Err(ErrorIntento::FalloEspejo(
                        "el servidor no deja continuar la descarga".to_owned(),
                    ));
                }
                reiniciar_si_416 = false;
                offset = 0;
                continue;
            }
            // Da lo que falta sin decir de qué versión es.
            if status == StatusCode::PARTIAL_CONTENT && offset > 0 && !con_huella {
                let total = m.content_range.map_or(0, |rg| rg.total);
                let dice = consta_que_es_igual(etag_prev.as_deref(), lm_prev.as_deref(), &m)
                    || es_otra_version(etag_prev.as_deref(), lm_prev.as_deref(), &m);
                if !cotejado && !dice {
                    cotejado = true;
                    // Algunos no admiten dos conexiones a la vez.
                    drop(r);
                    let bajado = [(0, offset)];
                    let suyo = self.cotejar(id, url_archivo, &bajado, total);
                    if suyo.await? != Cotejo::Igual {
                        if relevado {
                            return Err(no_sigue());
                        }
                        offset = 0;
                    }
                    continue;
                }
            }
            break (r, m);
        };

        let status = resp.status();
        // Lo que se sabe es del servidor de la dirección pedida, no del que acaba dando el archivo.
        if resp.version() == reqwest::Version::HTTP_2
            && servidor_de(resp.url().as_str()) == servidor_de(url_inicial)
        {
            bloquear(&self.inner.servidores).van_juntas(servidor_de(url_inicial), Instant::now());
        }
        if se_arregla_esperando(status.as_u16()) {
            let error = error_http_transitorio(&resp);
            if matches!(status.as_u16(), 429 | 503) && self.van_demasiadas(id, &error) {
                return Err(ErrorIntento::Cede);
            }
            return Err(error);
        }
        if offset == 0 && !respuesta_completa_valida(status, &meta) {
            return Err(ErrorIntento::FalloEspejo(rechazo(status)));
        }
        if !matches!(status, StatusCode::OK | StatusCode::PARTIAL_CONTENT) {
            return Err(ErrorIntento::FalloEspejo(rechazo(status)));
        }

        let mut reanudando = status == StatusCode::PARTIAL_CONTENT && offset > 0;
        if reanudando {
            let otro_espejo = es_espejo_alternativo
                && !(validadores_coherentes(
                    etag_prev.as_deref(),
                    lm_prev.as_deref(),
                    meta.etag.as_deref(),
                    meta.last_modified.as_deref(),
                ) && (tamano_prev.is_none() || tamano_prev == meta.total_estimado));
            // Con `If-Range` tendría que haber contestado con el archivo entero, y no todos hacen caso.
            if otro_espejo || es_otra_version(etag_prev.as_deref(), lm_prev.as_deref(), &meta) {
                reanudando = false;
                offset = 0;
                (resp, meta) = self
                    .reabrir_desde_cero(url_archivo, &es_pagina, &motivo_html)
                    .await?;
            }
        }
        if !reanudando {
            offset = 0;
        }

        let mut total_estimado = meta.total_estimado;
        if let Some(total) = total_estimado
            && total > MAX_TAMANO_BYTES
        {
            return Err(ErrorIntento::NoRecuperable(demasiado_grande()));
        }
        lo_admite(carpeta, total_estimado)?;

        // Lo de MEGA se descifra en otro archivo antes de quitar lo bajado: hace falta sitio para los dos.
        let otro_tanto = match mega::direccion_publica(url_inicial) {
            Some(_) => total_estimado.unwrap_or(0),
            None => 0,
        };
        let faltante = total_estimado
            .map(|total| total.saturating_sub(offset).saturating_add(otro_tanto))
            .or(meta.content_length);
        if let Some(necesario) = faltante
            && let Some(libre) = espacio_libre_bytes(carpeta)
            && necesario > libre
        {
            if let Some(e) = bloquear(&self.inner.estado)
                .entradas
                .iter_mut()
                .find(|e| e.id == id)
            {
                e.tamano = total_estimado.or(e.tamano);
            }
            self.apuntar_pronto();
            return Err(ErrorIntento::EnEspera {
                causa: CausaFallo::DiscoLleno,
                motivo: CausaFallo::DiscoLleno.mensaje_usuario(Some(carpeta)),
            });
        }

        let url_final = resp.url().as_str().to_owned();
        // Se pidiera con el nombre que se pidiera, aquí se sabe cómo lo llama quien lo da.
        let de_verdad = [
            resuelto.and_then(|r| r.nombre.as_deref()),
            meta.nombre_disposicion.as_deref(),
        ];
        crate::veto::admitir_enlace(&url_final, None)
            .and_then(|()| crate::veto::admitir(de_verdad.into_iter().flatten()))
            .map_err(|e| ErrorIntento::NoRecuperable(crate::fallos::frase(e.as_ref())))?;
        let ruta_final = match ruta_final_prev {
            Some(existente) if reanudando => existente,
            Some(existente) if !existente.exists() => existente,
            _ => {
                let base = nombre_solicitado
                    .map(sanear_nombre)
                    .or_else(|| resuelto?.nombre.as_deref().map(sanear_nombre))
                    .or_else(|| meta.nombre_disposicion.as_deref().map(sanear_nombre))
                    .or_else(|| nombre_desde_url(&url_final).map(|n| sanear_nombre(&n)))
                    .or_else(|| nombre_desde_url(url_inicial).map(|n| sanear_nombre(&n)))
                    .unwrap_or_else(|| "descarga".to_owned());
                reservar_ruta(carpeta, &base).map_err(|e| error_io_directa(&e, carpeta))?
            }
        };
        let nombre_final = ruta_final
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "descarga".to_owned());
        let ruta_parcial = ruta_parcial_de(&ruta_final);
        let comprimida = hay_que_abrirla(&meta, &nombre_final);
        if meta.comprimida.is_some() && comprimida.is_none() {
            return Err(ErrorIntento::FalloEspejo(
                "El servidor lo manda comprimido de una forma que Undaload no abre. Descárgalo con el navegador".to_owned(),
            ));
        }

        {
            let mut st = bloquear(&self.inner.estado);
            if let Some(e) = st.entradas.iter_mut().find(|e| e.id == id) {
                e.comprimida = comprimida == Some(true);
                e.nombre = nombre_final;
                e.ruta_final = Some(ruta_final.clone());
                e.tamano = total_estimado;
                e.descargado = offset;
                e.continua = meta.acepta_rangos || status == StatusCode::PARTIAL_CONTENT;
                e.huella_publicada = e
                    .huella_publicada
                    .take()
                    .or_else(|| resuelto.and_then(|r| r.sha256.clone()));
                // La del almacén es la de lo que da ahora: al empezar de cero, la de esta respuesta.
                if offset == 0 && !e.huella_pedida && meta.huella.is_some() {
                    e.huella_publicada.clone_from(&meta.huella);
                }
                e.etag = meta.etag.clone().or_else(|| e.etag.clone());
                e.last_modified = meta
                    .last_modified
                    .clone()
                    .or_else(|| e.last_modified.clone());
                if !reanudando {
                    e.relevado = None;
                    e.partes.clear();
                }
            }
        }
        self.apuntar_pronto();
        if self.sobra_una_grande(id) {
            return Err(ErrorIntento::Cede);
        }
        // Ya se sabe lo que mide: si es pequeña, puede caber otra.
        self.inner.despertar.notify_one();

        // En exFAT no hay archivos dispersos: preasignar con `set_len` rellena ceros y puede
        // bloquear o llenar el disco antes de bajar nada.
        if !reanudando
            && resp.status() == StatusCode::OK
            && meta.acepta_rangos
            && !es_exfat(carpeta)
            && let Some(total) = total_estimado
            && total >= self.inner.politica.umbral_partes
            && total >= MAX_PARTES as u64
        {
            let partes = dividir_en_partes(total, MAX_PARTES);
            if partes.len() > 1 {
                let ruta_pre = ruta_parcial.clone();
                let ok_preasignar = tokio::task::spawn_blocking(move || -> std::io::Result<()> {
                    let f = std::fs::OpenOptions::new()
                        .create(true)
                        .write(true)
                        .truncate(true)
                        .open(&ruta_pre)?;
                    f.set_len(total)?;
                    f.sync_all()?;
                    Ok(())
                })
                .await
                .map_err(|e| ErrorIntento::NoRecuperable(crate::fallos::frase(&e)))?;

                if ok_preasignar.is_ok() {
                    {
                        let mut st = bloquear(&self.inner.estado);
                        if let Some(e) = st.entradas.iter_mut().find(|e| e.id == id) {
                            e.partes = partes.clone();
                            e.descargado = 0;
                        }
                        self.apuntar(&serializar_estado(&st));
                    }
                    let resultado = self
                        .por_partes_o_entero(
                            ContextoPartes {
                                id,
                                url_archivo,
                                carpeta,
                                ruta_final: ruta_final.clone(),
                                total,
                                partes_iniciales: partes,
                                etag_ref: meta.etag.clone(),
                                lm_ref: meta.last_modified.clone(),
                                motivo_html: &motivo_html,
                                crecer: resuelto.is_none(),
                                espejos: otras,
                            },
                            Some(resp),
                        )
                        .await?;
                    match resultado {
                        ResultadoPartes::Completa => return Ok(()),
                        ResultadoPartes::VolverASimple(_) | ResultadoPartes::SinTrozos => {
                            let _ = tokio::fs::remove_file(&ruta_parcial).await;
                            self.limpiar_partes(id);
                            offset = 0;
                            (resp, meta) = self
                                .reabrir_desde_cero(url_archivo, &es_pagina, &motivo_html)
                                .await?;
                            total_estimado = meta.total_estimado;
                            let mut st = bloquear(&self.inner.estado);
                            if let Some(e) = st.entradas.iter_mut().find(|e| e.id == id) {
                                e.etag = meta.etag;
                                e.last_modified = meta.last_modified;
                                e.tamano = total_estimado;
                            }
                        }
                    }
                }
            }
        }

        let mut archivo = if reanudando {
            tokio::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&ruta_parcial)
                .await
        } else {
            tokio::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&ruta_parcial)
                .await
        }
        .map_err(|e| error_io_directa(&e, carpeta))?;

        let mut descargado = offset;
        let mut ritmo = Ritmo::desde(Instant::now());
        let mut bytes_sesion = 0u64;
        let mut ultimo_reporte = Instant::now();
        let mut ultimo_apunte = Instant::now();

        let (mut red, mut disco) = (Duration::ZERO, Duration::ZERO);
        loop {
            let pedido = Instant::now();
            let lectura = tokio::time::timeout(TIMEOUT_LECTURA, resp.chunk())
                .await
                .map_err(|_| ErrorIntento::Transitorio {
                    motivo: "la conexión dejó de responder".to_owned(),
                    espera_sugerida: None,
                })?
                .map_err(|e| ErrorIntento::Transitorio {
                    motivo: format!("error leyendo la descarga: {}", crate::fallos::causa(&e)),
                    espera_sugerida: None,
                })?;
            let Some(trozo) = lectura else {
                break;
            };
            if !self.sigue_activa(id) {
                let _ = archivo.flush().await;
                return Err(ErrorIntento::NoRecuperable("descarga pausada".to_owned()));
            }
            let nuevo_total = descargado.saturating_add(trozo.len() as u64);
            if relevado && total_estimado.is_some_and(|total| nuevo_total > total) {
                // Manda de más: no hace falta escribirlo para saberlo.
                descargado = nuevo_total;
                break;
            }
            if nuevo_total > MAX_TAMANO_BYTES {
                let _ = archivo.flush().await;
                let _ = tokio::fs::remove_file(&ruta_parcial).await;
                return Err(ErrorIntento::NoRecuperable(demasiado_grande()));
            }
            let llegado = Instant::now();
            red += llegado - pedido;
            archivo
                .write_all(&trozo)
                .await
                .map_err(|e| error_io_directa(&e, carpeta))?;
            disco += llegado.elapsed();
            descargado = nuevo_total;
            bloquear(&self.inner.servidores).bajado(
                servidor_de(url_inicial),
                trozo.len() as u64,
                Instant::now(),
            );
            bytes_sesion = bytes_sesion.saturating_add(trozo.len() as u64);

            self.aplicar_limite_velocidad(id, trozo.len() as u64).await;

            if ultimo_reporte.elapsed() >= Duration::from_millis(200) {
                self.anotar_escritura(id, std::mem::take(&mut red), std::mem::take(&mut disco));
                let vel = ritmo.anotar(bytes_sesion, Instant::now());
                let rest =
                    total_estimado.and_then(|t| t.saturating_sub(descargado).checked_div(vel));
                if let Some(e) = bloquear(&self.inner.estado)
                    .entradas
                    .iter_mut()
                    .find(|e| e.id == id)
                {
                    e.descargado = descargado;
                    e.velocidad = Some(vel);
                    e.restante = rest;
                }
                ultimo_reporte = Instant::now();
                // Al volver se sigue desde lo que mida el archivo: esto es para que se vea.
                if ultimo_apunte.elapsed() >= APUNTAR_CADA {
                    self.apuntar_pronto();
                    ultimo_apunte = Instant::now();
                }
            }
        }

        archivo
            .flush()
            .await
            .map_err(|e| error_io_directa(&e, carpeta))?;
        let archivo = archivo.into_std().await;
        let lista = self.inner.ruta_estado.clone();
        tokio::task::spawn_blocking(move || asentar(&archivo, &lista))
            .await
            .map_err(|e| ErrorIntento::NoRecuperable(crate::fallos::frase(&e)))?
            .map_err(|e| error_io_directa(&e, carpeta))?;

        if let Some(total) = total_estimado
            && descargado < total
        {
            return Err(ErrorIntento::Transitorio {
                motivo: format!(
                    "la descarga se ha cortado antes de acabar ({descargado} de {total} bytes)"
                ),
                espera_sugerida: None,
            });
        }
        if total_estimado.is_some_and(|total| descargado > total) {
            let _ = if relevado {
                recortar(&ruta_parcial, offset).await
            } else {
                tokio::fs::remove_file(&ruta_parcial).await
            };
            return Err(ErrorIntento::Transitorio {
                motivo: "el servidor mandó más de lo que había anunciado".to_owned(),
                espera_sugerida: None,
            });
        }

        self.finalizar_descarga(id, carpeta, ruta_final, ruta_parcial, descargado)
            .await
    }

    /// El servidor ha rechazado esta. ¿Es porque hay otras suyas en marcha? Si es así se le piden menos.
    fn van_demasiadas(&self, id: &str, error: &ErrorIntento) -> bool {
        let ErrorIntento::Transitorio {
            espera_sugerida, ..
        } = error
        else {
            return false;
        };
        let st = bloquear(&self.inner.estado);
        let Some(yo) = st.entradas.iter().find(|e| e.id == id) else {
            return false;
        };
        let servidor = servidor_de(&yo.url);
        let otras = st
            .entradas
            .iter()
            .filter(|e| e.id != id && st.activas.contains(&e.id) && servidor_de(&e.url) == servidor)
            .count();
        if otras == 0 {
            if let Some(espera) = espera_sugerida {
                bloquear(&self.inner.servidores).calla(servidor, *espera, Instant::now());
            }
            return false;
        }
        bloquear(&self.inner.servidores).rechaza(servidor, otras, *espera_sugerida, Instant::now());
        true
    }

    /// Apunta cómo es lo que da su servidor. Cierto si parecía pequeña, no lo es y ya van bastantes
    /// grandes: ahora que se sabe, espera su turno con ellas.
    fn sobra_una_grande(&self, id: &str) -> bool {
        let st = bloquear(&self.inner.estado);
        let mut servidores = bloquear(&self.inner.servidores);
        let Some(yo) = st.entradas.iter().find(|e| e.id == id) else {
            return false;
        };
        let pequena = yo.tamano.is_some_and(|t| t < UMBRAL_PARTES_BYTES);
        let otras = st
            .entradas
            .iter()
            .filter(|e| e.id != id && st.activas.contains(&e.id) && !es_pequena(e, &servidores))
            .count();
        servidores.mide(servidor_de(&yo.url), pequena, Instant::now());
        yo.tamano.is_some() && !pequena && otras >= st.grandes.unwrap_or(MAX_CONCURRENTES)
    }

    /// Baja por partes y, si el servidor no da trozos, sigue con el archivo entero sin perder lo que ya
    /// se tuviera. Sin nada que perder, que lo pida quien llama.
    async fn por_partes_o_entero(
        &self,
        ctx: ContextoPartes<'_>,
        primera: Option<reqwest::Response>,
    ) -> std::result::Result<ResultadoPartes, ErrorIntento> {
        let regiones: Vec<(u64, u64)> = ctx
            .partes_iniciales
            .iter()
            .filter(|p| p.descargado > 0)
            .map(|p| (p.inicio, p.siguiente_byte()))
            .collect();
        // Nada dice qué versión es la de ahora: se compara lo bajado antes de añadirle nada.
        if !regiones.is_empty()
            && if_range_fuerte(ctx.etag_ref.as_deref(), ctx.lm_ref.as_deref()).is_none()
            && !self.con_huella(ctx.id)
        {
            let cotejo = self.cotejar(ctx.id, ctx.url_archivo, &regiones, ctx.total);
            match cotejo.await? {
                Cotejo::Igual => {}
                Cotejo::Otra => {
                    let motivo = "lo que había descargado es de otra versión";
                    undaload_sistema::diario::anotar("directas", motivo);
                    return Ok(ResultadoPartes::VolverASimple(motivo.to_owned()));
                }
                Cotejo::NoSeSabe => {
                    self.completar_entero(ctx).await?;
                    return Ok(ResultadoPartes::Completa);
                }
            }
        }
        let resultado = self.descargar_por_partes(ctx.clone(), primera).await?;
        if let ResultadoPartes::VolverASimple(motivo) = &resultado {
            undaload_sistema::diario::anotar("directas", motivo);
        }
        if !matches!(resultado, ResultadoPartes::SinTrozos) {
            return Ok(resultado);
        }
        let partes = bloquear(&self.inner.estado)
            .entradas
            .iter()
            .find(|e| e.id == ctx.id)
            .map(|e| e.partes.clone())
            .unwrap_or_default();
        if partes.iter().all(|p| p.descargado == 0) {
            return Ok(resultado);
        }
        self.completar_entero(ContextoPartes {
            partes_iniciales: partes,
            ..ctx
        })
        .await?;
        Ok(ResultadoPartes::Completa)
    }

    fn con_huella(&self, id: &str) -> bool {
        let st = bloquear(&self.inner.estado);
        let mut suyas = st.entradas.iter().filter(|e| e.id == id);
        suyas.any(|e| e.huella_publicada.is_some())
    }

    /// ¿Contesta con un trozo pequeño de lo que falta?
    async fn da_trozos(&self, ctx: &ContextoPartes<'_>) -> std::result::Result<bool, ErrorIntento> {
        let Some(falta) = ctx.partes_iniciales.iter().find(|p| !p.terminada) else {
            return Ok(false);
        };
        let desde = falta.siguiente_byte();
        let respuesta = self
            .abrir_respuesta_segura(
                ctx.url_archivo,
                desde,
                Some(falta.fin.min(desde + TROZO_MINIMO - 1)),
                ctx.etag_ref.as_deref(),
                ctx.lm_ref.as_deref(),
            )
            .await?;
        Ok(respuesta.status() == StatusCode::PARTIAL_CONTENT)
    }

    /// Una descarga seguida que el servidor no deja continuar de una vez: el resto se pide a trozos.
    async fn continuar_a_trozos(
        &self,
        ctx: ContextoPartes<'_>,
    ) -> std::result::Result<(), ErrorIntento> {
        // Alargar el archivo rellena de ceros un disco exFAT. Y si tampoco da un trozo pequeño, lo más
        // probable es que el enlace ya no valga: lo bajado no se toca hasta saber que sí.
        if es_exfat(ctx.carpeta) || !self.da_trozos(&ctx).await? {
            return self.completar_entero(ctx).await;
        }
        // Primero consta que es por partes: un archivo ya alargado y sin ellas parecería entero.
        {
            let mut st = bloquear(&self.inner.estado);
            if let Some(e) = st.entradas.iter_mut().find(|e| e.id == ctx.id) {
                e.partes.clone_from(&ctx.partes_iniciales);
            }
            self.guardar(&serializar_estado(&st))
                .map_err(|e| ErrorIntento::NoRecuperable(crate::fallos::frase(e.as_ref())))?;
        }
        let (ruta, total) = (ruta_parcial_de(&ctx.ruta_final), ctx.total);
        tokio::task::spawn_blocking(move || {
            std::fs::OpenOptions::new()
                .write(true)
                .open(ruta)?
                .set_len(total)
        })
        .await
        .map_err(|e| ErrorIntento::NoRecuperable(crate::fallos::frase(&e)))?
        .map_err(|e| error_io_directa(&e, ctx.carpeta))?;
        match self.por_partes_o_entero(ctx, None).await? {
            ResultadoPartes::Completa => Ok(()),
            _ => Err(ErrorIntento::Perdido(OTRO_ARCHIVO.to_owned())),
        }
    }

    pub(super) async fn finalizar_descarga(
        &self,
        id: &str,
        carpeta: &Path,
        ruta_final: PathBuf,
        ruta_parcial: PathBuf,
        descargado: u64,
    ) -> std::result::Result<(), ErrorIntento> {
        let descifrado = match self.clave_mega_para_id(id)? {
            Some(clave) => Some(
                self.descifrar_lo_de_mega(id, carpeta, &ruta_parcial, clave, descargado)
                    .await?,
            ),
            None => None,
        };
        let descargado = if descifrado.is_none() {
            self.descomprimir_lo_que_haga_falta(id, carpeta, &ruta_parcial, descargado)
                .await?
        } else {
            descargado
        };
        let ruta_de_salida = descifrado.as_ref().map_or_else(
            || ruta_parcial.clone(),
            |temporal| temporal.ruta().to_path_buf(),
        );
        let esperada = {
            let st = bloquear(&self.inner.estado);
            st.entradas
                .iter()
                .find(|e| e.id == id)
                .and_then(|e| e.huella_publicada.clone())
        };
        if let Some(esperada) = esperada {
            let (ruta, publicada) = (ruta_de_salida.clone(), esperada.clone());
            let leida = tokio::task::spawn_blocking(move || huella(&ruta, &publicada))
                .await
                .map_err(|e| ErrorIntento::NoRecuperable(crate::fallos::frase(&e)))?
                .map_err(|e| match e.downcast_ref::<std::io::Error>() {
                    Some(io) => error_io_directa(io, carpeta),
                    None => ErrorIntento::NoRecuperable(crate::fallos::frase(e.as_ref())),
                })?;
            if leida != esperada {
                if descifrado.is_none() && self.volver_a_lo_anterior(id, &ruta_parcial).await {
                    return Err(ErrorIntento::Perdido(NO_ERA.to_owned()));
                }
                let _ = tokio::fs::remove_file(&ruta_parcial).await;
                self.limpiar_partes(id);
                return Err(ErrorIntento::HuellaDistinta(
                    "el archivo no es el que publicó su autor, así que se ha descartado".to_owned(),
                ));
            }
        }

        let carpeta_cp = carpeta.to_path_buf();
        let ruta_final = {
            let origen = ruta_de_salida.clone();
            tokio::task::spawn_blocking(move || match mover_a_libre(&origen, &ruta_final) {
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    let nombre = ruta_final
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    mover_sin_pisar(&origen, &carpeta_cp, &nombre)
                }
                fin => fin.map(|()| ruta_final),
            })
            .await
            .map_err(|e| ErrorIntento::NoRecuperable(crate::fallos::frase(&e)))?
            .map_err(|e| error_io_directa(&e, carpeta))?
        };
        if descifrado.is_some() {
            let _ = quitar_si_esta(&ruta_parcial).await;
        }

        if let Err(e) = Cuarentena::nueva(carpeta).marcar(&ruta_final) {
            let causa = CausaFallo::clasificar_texto(&e.to_string(), Some(carpeta));
            if causa.es_reintentable_solo() {
                return Err(ErrorIntento::EnEspera {
                    causa,
                    motivo: causa.mensaje_usuario(Some(carpeta)),
                });
            }
            return Err(ErrorIntento::NoRecuperable(format!(
                "no se pudo marcar en cuarentena {}: {}",
                ruta_final.display(),
                crate::fallos::causa(&e)
            )));
        }

        let mut st = bloquear(&self.inner.estado);
        if let Some(e) = st.entradas.iter_mut().find(|e| e.id == id) {
            e.descargado = descargado;
            if e.tamano.is_none() || std::mem::take(&mut e.comprimida) {
                e.tamano = Some(descargado);
            }
            if let Some(nombre) = ruta_final.file_name() {
                e.nombre = nombre.to_string_lossy().into_owned();
            }
            e.ruta_final = Some(ruta_final);
            e.partes.clear();
        }
        drop(st);
        Ok(())
    }

    /// Deja como es lo que el servidor ha mandado comprimido sin que se le pida. Guardarlo tal cual sería dar por bueno un
    /// archivo que no se abre. Devuelve lo que mide.
    async fn descomprimir_lo_que_haga_falta(
        &self,
        id: &str,
        carpeta: &Path,
        ruta_parcial: &Path,
        medido: u64,
    ) -> std::result::Result<u64, ErrorIntento> {
        let toca = bloquear(&self.inner.estado)
            .entradas
            .iter()
            .any(|e| e.id == id && e.comprimida);
        if !toca {
            return Ok(medido);
        }
        let (suya, libre) = (ruta_parcial.to_path_buf(), espacio_libre_bytes(carpeta));
        let hecho = tokio::task::spawn_blocking(move || abrir_gzip(&suya, libre))
            .await
            .map_err(|e| ErrorIntento::NoRecuperable(crate::fallos::frase(&e)))?;
        match hecho {
            Ok(mide) => Ok(mide.unwrap_or(medido)),
            Err(e) if e.kind() == std::io::ErrorKind::StorageFull => Err(ErrorIntento::EnEspera {
                causa: CausaFallo::DiscoLleno,
                motivo: CausaFallo::DiscoLleno.mensaje_usuario(Some(carpeta)),
            }),
            Err(e) if e.raw_os_error().is_some() => Err(error_io_directa(&e, carpeta)),
            Err(_) => {
                let _ = quitar_si_esta(ruta_parcial).await;
                self.limpiar_partes(id);
                Err(ErrorIntento::FalloEspejo(
                    "Lo que ha mandado el servidor está dañado, así que se ha descartado"
                        .to_owned(),
                ))
            }
        }
    }

    async fn descifrar_lo_de_mega(
        &self,
        id: &str,
        carpeta: &Path,
        ruta_parcial: &Path,
        clave: ClaveMega,
        tamano: u64,
    ) -> std::result::Result<mega::DescifradoTemporal, ErrorIntento> {
        let (gestor, suya, origen) = (self.clone(), id.to_owned(), ruta_parcial.to_path_buf());
        let hecho = tokio::task::spawn_blocking(move || {
            mega::descifrar_temporal(&origen, &clave, tamano, || gestor.sigue_activa(&suya))
        })
        .await
        .map_err(|e| ErrorIntento::NoRecuperable(crate::fallos::frase(&e)))?;
        match hecho {
            Ok(descifrado) => Ok(descifrado),
            Err(FalloDescifrado::NoCuadra) => {
                quitar_si_esta(ruta_parcial)
                    .await
                    .map_err(|e| error_io_directa(&e, carpeta))?;
                self.limpiar_partes(id);
                Err(ErrorIntento::HuellaDistinta(
                    "lo que ha llegado de MEGA no es lo que se subió, así que se ha descartado"
                        .to_owned(),
                ))
            }
            Err(FalloDescifrado::Parada) => {
                Err(ErrorIntento::NoRecuperable("descarga pausada".to_owned()))
            }
            Err(FalloDescifrado::Clave) => {
                Err(ErrorIntento::FalloEspejo(FALLO_CLAVE_MEGA.to_owned()))
            }
            Err(FalloDescifrado::Disco(e)) => Err(error_io_directa(&e, carpeta)),
        }
    }

    pub(super) fn limpiar_partes(&self, id: &str) {
        let mut st = bloquear(&self.inner.estado);
        if let Some(e) = st.entradas.iter_mut().find(|e| e.id == id) {
            e.partes.clear();
            e.descargado = 0;
        }
        self.apuntar(&serializar_estado(&st));
    }

    pub(super) async fn resolver_enlace(
        &self,
        url: &str,
    ) -> std::result::Result<Resuelto, ErrorIntento> {
        if let Some(resuelto) = self.resolver_enlace_mega(url).await {
            return resuelto;
        }
        enlaces::resolver(url, |pregunta| self.preguntar_api(pregunta))
            .await
            .map_err(|fallo| match fallo {
                FalloEnlace::Definitivo(motivo) => ErrorIntento::FalloEspejo(motivo),
                FalloEnlace::Perdido(motivo) => ErrorIntento::Perdido(motivo),
                FalloEnlace::Cuenta(falta) => ErrorIntento::Cuenta(falta),
                FalloEnlace::Pasajero(motivo) => ErrorIntento::Transitorio {
                    motivo,
                    espera_sugerida: None,
                },
            })
    }

    /// Aplica la confirmación de Google solo después de que la persona acepta la ficha.
    pub(super) async fn resolver_enlace_para_descargar(
        &self,
        url: &str,
    ) -> std::result::Result<Resuelto, ErrorIntento> {
        let mut resuelto = self.resolver_enlace(url).await?;
        if resuelto.alojamiento == enlaces::Alojamiento::GoogleDrive {
            let mut directa = Url::parse(&resuelto.url).map_err(|_| {
                ErrorIntento::FalloEspejo("la dirección de Google Drive no es válida".to_owned())
            })?;
            if directa.scheme() != "https"
                || directa.host_str() != Some("drive.usercontent.google.com")
                || directa.path() != "/download"
            {
                return Err(ErrorIntento::FalloEspejo(
                    "Google Drive devolvió una dirección de descarga no válida".to_owned(),
                ));
            }
            directa.query_pairs_mut().append_pair("confirm", "t");
            resuelto.url = directa.into();
        }
        Ok(resuelto)
    }
}

async fn quitar_si_esta(ruta: &Path) -> std::io::Result<()> {
    match tokio::fs::remove_file(ruta).await {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Descomprime un gzip en su sitio y dice lo que mide; nada, si no lo era y ya está como es.
fn abrir_gzip(ruta: &Path, libre: Option<u64>) -> std::io::Result<Option<u64>> {
    use std::io::{BufReader, Read, Write};
    let mut origen = BufReader::with_capacity(1 << 18, std::fs::File::open(ruta)?);
    let mut marca = [0; 2];
    if origen.read_exact(&mut marca).is_err() || marca != [0x1f, 0x8b] {
        return Ok(None);
    }
    let origen = BufReader::with_capacity(1 << 18, std::fs::File::open(ruta)?);
    // Ni una bomba llena el disco: se deja siempre sitio para lo demás.
    let tope = libre.map_or(MAX_TAMANO_BYTES, |l| {
        l.saturating_sub(ESPACIO_MINIMO_BYTES).min(MAX_TAMANO_BYTES)
    });
    let mut abierto = flate2::read::MultiGzDecoder::new(origen).take(tope + 1);
    let mut nombre = ruta.as_os_str().to_owned();
    nombre.push(".abierto");
    let nueva = PathBuf::from(nombre);
    let mut copiar = || {
        let mut destino = std::fs::File::create(&nueva)?;
        let mide = std::io::copy(&mut abierto, &mut destino)?;
        if mide > tope {
            return Err(std::io::ErrorKind::StorageFull.into());
        }
        destino.flush()?;
        destino.sync_all()?;
        std::fs::rename(&nueva, ruta)?;
        Ok(Some(mide))
    };
    let hecho = copiar();
    if hecho.is_err() {
        let _ = std::fs::remove_file(&nueva);
    }
    hecho
}
