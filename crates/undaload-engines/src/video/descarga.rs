use super::*;

/// La ficha del vídeo, en su carpeta de trabajo.
const FICHA: &str = "ficha.json";

/// Lo que se dice de un directo que nadie ha pedido grabar.
pub(super) const FALLO_EMISION: &str =
    "Está en directo: pega su dirección en «Añadir» para grabarlo";

/// Lleva lo terminado a su sitio, sea un archivo o sus capítulos.
fn entregar_o_decir(
    ruta: &Path,
    trabajo: &Path,
    entrada: &Entrada,
) -> std::result::Result<Vec<(PathBuf, u64)>, Fallo> {
    let hecho = match entrada.opciones.partir {
        true => entregar_capitulos(trabajo, entrada),
        false => Ok(Vec::new()),
    };
    let hecho = hecho.and_then(|partido| {
        if partido.is_empty() {
            // También si no tenía capítulos que separar.
            entregar(ruta, trabajo, entrada).map(|entero| vec![entero])
        } else {
            Ok(partido)
        }
    });
    hecho.map_err(|e| {
        let causa = CausaFallo::clasificar_texto(&e.to_string(), Some(&entrada.carpeta));
        if causa.es_reintentable_solo() {
            Fallo::reintentable(causa, causa.mensaje_usuario(Some(&entrada.carpeta)))
        } else {
            Fallo::definitivo(crate::fallos::frase(e.as_ref()))
        }
    })
}

/// ¿Sirve todavía la ficha guardada?
fn ficha_fresca(ruta: &Path) -> bool {
    std::fs::metadata(ruta)
        .and_then(|m| m.modified())
        .is_ok_and(|cuando| cuando.elapsed().is_ok_and(|edad| edad < FICHA_FRESCA))
}

/// La quita; dice si estaba.
fn quitar_ficha(trabajo: &Path) -> bool {
    std::fs::remove_file(trabajo.join(FICHA)).is_ok()
}

impl Videos {
    /// Lee la ficha de un vídeo.
    ///
    /// # Errors
    /// Como [`Self::mirar`], y también si la dirección es de una lista.
    pub async fn analizar(&self, url: &str) -> Result<Ficha> {
        match self.mirar(url).await? {
            Contenido::Video(ficha) => Ok(ficha),
            Contenido::Lista(_) => Err(ES_LISTA.into()),
        }
    }

    /// Lee la ficha de un vídeo, y la deja en `guardar` para bajarlo sin volver a leer su página.
    pub(super) async fn leer_video(
        &self,
        url: &str,
        guardar: Option<&Path>,
    ) -> std::result::Result<Ficha, Fallo> {
        let url = url.trim();
        self.comprobar_direccion(url).await?;
        let herramientas = self.preparar().await?;
        match self.leer_pagina(&herramientas, url, guardar).await {
            // Cortada a medias por elegir una VPN: el fallo no es de la página.
            Err(_) if self.comprobar_vpn().is_err() => Err(Fallo::definitivo(AVISO_VPN)),
            Err(fallo) if fallo.se_repite() => {
                self.si_sigue_ahi(fallo, url).await?;
                match self.leer_pagina(&herramientas, url, guardar).await {
                    Err(fallo) if fallo.rotura => {
                        let Some(nuevas) = self.renovar().await else {
                            return Err(fallo);
                        };
                        self.leer_pagina(&nuevas, url, guardar).await
                    }
                    otro => otro,
                }
            }
            otro => otro,
        }
    }

    /// Antes de volver a intentar lo que no se ha podido leer: mira la página una vez y espera un poco. Si el vídeo
    /// está retirado, eso es lo que ha pasado, y no hay nada que repetir.
    pub(super) async fn si_sigue_ahi(
        &self,
        fallo: Fallo,
        url: &str,
    ) -> std::result::Result<(), Fallo> {
        if fallo.sin_datos
            && let Some(pagina) = self.pagina_tal_cual(url).await
            && esta_retirado(&pagina)
        {
            return Err(Fallo::definitivo(YA_NO_ESTA));
        }
        tokio::time::sleep(self.interior.entre_intentos).await;
        Ok(())
    }

    /// Lo que contesta esa página, sin seguir saltos y sin ninguna cuenta. Nada si no se puede pedir.
    async fn pagina_tal_cual(&self, url: &str) -> Option<String> {
        self.comprobar_direccion(url).await.ok()?;
        let pedido = Request::get(url, Vec::new())
            .sin_cache()
            .with_max_response_bytes(MAX_PAGINA);
        let contesta = self.pedir_suelta(pedido).await;
        contesta.ok().map(|r| r.body_text())
    }

    /// Los archivos que quedan: uno, o uno por capítulo. `Ok(None)` si se paró a petición.
    pub(super) async fn bajar(
        &self,
        id: &str,
        orden: &mut watch::Receiver<Orden>,
    ) -> std::result::Result<Option<Vec<(PathBuf, u64)>>, Fallo> {
        let Some(entrada) = bloquear(&self.interior.estado).entrada(id).cloned() else {
            return Ok(None);
        };
        self.fijar_fase(id, Fase::Preparando);
        let grabar = entrada.opciones.directo.is_some();
        if grabar {
            let trabajo = entrada.trabajo();
            // Se cortó al cerrarse la app: lo grabado es lo que hay, y lo de después ya es otra cosa.
            if trabajo.join("partes").is_dir() {
                let herramientas = self.preparar().await?;
                if let Some(ruta) = self
                    .montar_grabacion(&entrada, &trabajo, &herramientas)
                    .await?
                {
                    return entregar_o_decir(&ruta, &trabajo, &entrada).map(Some);
                }
            }
            self.preparar().await?;
            if !self.esperar_a_que_empiece(id, &entrada, orden).await? {
                return Ok(None);
            }
        }
        let previo = async {
            self.comprobar_direccion(&entrada.url).await?;
            let herramientas = self.preparar().await?;
            if !entrada.comprobada {
                self.fijar_fase(id, Fase::Mirando);
                self.comprobar_video(id, &entrada).await?;
            }
            std::result::Result::<_, Fallo>::Ok(herramientas)
        };
        let mut herramientas = tokio::select! {
            hecho = previo => hecho?,
            () = parada(orden) => return Ok(None),
        };

        let trabajo = entrada.trabajo();
        crear_carpeta_segura(&trabajo).map_err(|e| Fallo::desde_io(&e, &entrada.carpeta))?;
        if let Err(causa) = carpeta_escribible(&entrada.carpeta) {
            return Err(Fallo::reintentable(
                causa,
                causa.mensaje_usuario(Some(&entrada.carpeta)),
            ));
        }
        let (mut renovado, mut repetido) = (false, false);
        // Si `yt-dlp` no ha sabido unir los trozos, los une `ffmpeg`.
        let mut con_ffmpeg = None;
        // Si una pista de las que anuncia no está, a la segunda se mira cada una antes de elegirla.
        let mut mirarlas = false;
        loop {
            // Lo que se decide al leer la página, y lo que se deja fuera porque falla.
            let Some(entrada) = bloquear(&self.interior.estado).entrada(id).cloned() else {
                return Ok(None);
            };
            match self
                .lanzar(
                    &entrada,
                    &trabajo,
                    &herramientas,
                    con_ffmpeg,
                    mirarlas,
                    orden,
                )
                .await
            {
                Ok(Fin::Terminado(ruta)) => {
                    let ruta = self
                        .rematar_trozo(id, ruta, &entrada, &trabajo, &herramientas)
                        .await;
                    return entregar_o_decir(&ruta, &trabajo, &entrada).map(Some);
                }
                Ok(Fin::Grabado) => {
                    let Some(ruta) = self
                        .montar_grabacion(&entrada, &trabajo, &herramientas)
                        .await?
                    else {
                        // Parada antes de que llegara nada: no hay qué guardar.
                        return if *orden.borrow() == Orden::Parar {
                            Ok(None)
                        } else {
                            Err(Fallo::definitivo(
                                "La emisión se ha cortado sin grabar nada",
                            ))
                        };
                    };
                    return entregar_o_decir(&ruta, &trabajo, &entrada).map(Some);
                }
                Ok(Fin::Relanzar) => {
                    // Si mientras tanto se pidió parar, esa orden no se pisa.
                    if let Some(activa) = bloquear(&self.interior.estado).activas.get(id) {
                        activa.orden.send_if_modified(|o| {
                            let cambia = *o == Orden::Relanzar;
                            if cambia {
                                *o = Orden::Seguir;
                            }
                            cambia
                        });
                    }
                    if *orden.borrow_and_update() == Orden::Parar {
                        return Ok(None);
                    }
                }
                Ok(Fin::Parado) => return Ok(None),
                Err(fallo) if con_ffmpeg.is_none() && fallo.con_ffmpeg.is_some() => {
                    con_ffmpeg = fallo.con_ffmpeg;
                    // Lo que ha salido no vale, y encima de ello no se sigue.
                    for hecho in ["partes", "listo"] {
                        match std::fs::remove_dir_all(trabajo.join(hecho)) {
                            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                                return Err(Fallo::desde_io(&e, &entrada.carpeta));
                            }
                            _ => {}
                        }
                    }
                }
                Err(fallo) if self.quitar_lo_que_falla(id, &fallo) => {}
                // Pudo caducar lo que se leyó antes: se lee de nuevo.
                Err(fallo) if fallo.suyo && quitar_ficha(&trabajo) => mirarlas = true,
                // La página se leía sin ella y el vídeo no se deja bajar.
                Err(fallo) if fallo.pide_cuenta() && !entrada.con_cuenta => {
                    drop(self.prestar_por(fallo, &entrada.url)?);
                    let mut estado = bloquear(&self.interior.estado);
                    if let Some(entrada) = estado.entrada(id) {
                        entrada.con_cuenta = true;
                    }
                    self.apuntar(&estado);
                }
                Err(fallo) if fallo.se_repite() && !repetido => {
                    // Algunas webs rechazan una petición suelta y dejan pasar la siguiente.
                    repetido = true;
                    tokio::select! {
                        sigue = self.si_sigue_ahi(fallo, &entrada.url) => sigue?,
                        () = parada(orden) => return Ok(None),
                    }
                }
                Err(fallo) if fallo.rotura && !renovado => {
                    renovado = true;
                    let nuevas = tokio::select! {
                        nuevas = self.renovar() => nuevas,
                        () = parada(orden) => return Ok(None),
                    };
                    herramientas = nuevas.ok_or(fallo)?;
                }
                Err(fallo) => return Err(fallo),
            }
        }
    }

    /// A un trozo con subtítulos se los pone recortados. Si no se puede, va sin ellos y consta.
    async fn rematar_trozo(
        &self,
        id: &str,
        ruta: PathBuf,
        entrada: &Entrada,
        trabajo: &Path,
        herramientas: &HerramientasVideo,
    ) -> PathBuf {
        let (Some(trozo), Some(plan)) = (&entrada.opciones.trozo, &entrada.plan) else {
            return ruta;
        };
        if plan.subtitulos.is_empty() || entrada.calidad.es_audio() {
            return ruta;
        }
        self.fijar_fase(id, Fase::Uniendo);
        match self
            .subtitular_trozo(&ruta, trozo, plan, trabajo, herramientas)
            .await
        {
            Ok(con_ellos) => con_ellos,
            Err(_) => {
                let mut estado = bloquear(&self.interior.estado);
                if let Some(plan) = estado.entrada(id).and_then(|e| e.plan.as_mut()) {
                    let mut suyos = std::mem::take(&mut plan.subtitulos);
                    plan.faltan.append(&mut suyos);
                }
                self.apuntar(&estado);
                ruta
            }
        }
    }

    /// ¿Ha fallado algo de lo que va dentro y no el vídeo? Se deja fuera y se sigue sin ello.
    fn quitar_lo_que_falla(&self, id: &str, fallo: &Fallo) -> bool {
        let Some(culpa) = &fallo.culpa else {
            return false;
        };
        let mut estado = bloquear(&self.interior.estado);
        let quitado = estado
            .entrada(id)
            .and_then(|e| e.plan.as_mut())
            .is_some_and(|plan| plan.quitar(culpa));
        if quitado {
            self.apuntar(&estado);
        }
        quitado
    }

    /// Comprueba que un vídeo se puede bajar, y apunta su título y lo que se va a bajar de él.
    pub(super) async fn comprobar_video(
        &self,
        id: &str,
        entrada: &Entrada,
    ) -> std::result::Result<(), Fallo> {
        let trabajo = entrada.trabajo();
        // Si no se puede crear, lo dirá quien baja, con su motivo.
        let guardar = crear_carpeta_segura(&trabajo)
            .is_ok()
            .then(|| trabajo.join(FICHA));
        let ficha = self.leer_video(&entrada.url, guardar.as_deref()).await?;
        let grabar = entrada.opciones.directo.is_some();
        if ficha.emision.is_some() && !grabar {
            return Err(Fallo::definitivo(FALLO_EMISION));
        }
        // Acabó mientras esperaba: ya es un vídeo como otro cualquiera.
        let opciones = Opciones {
            directo: entrada.opciones.directo.filter(|_| ficha.emision.is_some()),
            ..entrada.opciones.clone()
        };
        let sin_patrocinios = self.interior.sin_patrocinios.load(Ordering::Relaxed);
        let _turno = self.turno_de_altas();
        // Pedido sin saber cómo se llamaba: se decide ahora.
        let sin_nombre = bloquear(&self.interior.estado)
            .entrada(id)
            .filter(|e| e.nombre_pedido.is_none())
            .map(|e| e.carpeta.clone());
        let nombre = sin_nombre.map(|carpeta| self.nombre_que_queda(&ficha.titulo, &carpeta));
        let mut estado = bloquear(&self.interior.estado);
        if let Some(entrada) = estado.entrada(id) {
            entrada.comprobada = true;
            entrada.con_cuenta = ficha.con_cuenta;
            entrada.plan = Some(Plan::nuevo(
                &ficha,
                entrada.calidad,
                &opciones,
                sin_patrocinios,
            ));
            entrada.opciones = opciones;
            if let Some(nombre) = nombre {
                entrada.nombre.clone_from(&nombre);
                entrada.nombre_pedido = Some(nombre);
            }
        }
        self.apuntar(&estado);
        Ok(())
    }

    /// Lanza `yt-dlp` y lo sigue hasta que acaba.
    pub(super) async fn lanzar(
        &self,
        entrada: &Entrada,
        trabajo: &Path,
        herramientas: &HerramientasVideo,
        con_ffmpeg: Option<Duration>,
        mirarlas: bool,
        orden: &mut watch::Receiver<Orden>,
    ) -> std::result::Result<Fin, Fallo> {
        let id = entrada.id.as_str();
        // Se quitó, o se encendió la búsqueda privada, después de pedirlo: lo dice como la primera vez.
        let cuenta = match entrada.con_cuenta {
            true => Some(self.prestar_por(Fallo::de_cuenta(), &entrada.url)?),
            false => None,
        };
        let limite = bloquear(&self.interior.estado).limite_de(id);
        let mut comando = self
            .comando(herramientas, Some(trabajo), cuenta.as_ref())
            .await
            .map_err(|e| Fallo::definitivo(crate::fallos::frase(e.as_ref())))?;
        comando
            .args(argumentos_bajar(entrada, limite))
            .arg("--ffmpeg-location")
            .arg(&herramientas.ffmpeg)
            .arg("-P")
            .arg(con_prefijo("home:", &trabajo.join("listo")))
            .arg("-P")
            .arg(con_prefijo("temp:", &trabajo.join("partes")))
            .arg("-P")
            .arg(con_prefijo("chapter:", &trabajo.join(CAPITULOS)));
        let directo = entrada.opciones.directo;
        // Los trozos los baja `ffmpeg`, que no sabe de pistas troceadas, y lo de una emisión caduca enseguida.
        let entero = directo.is_none() && entrada.opciones.trozo.is_none();
        if entero {
            comando.args(YOUTUBE_A_TROZOS);
        }
        if con_ffmpeg.is_some() {
            comando.args(["--downloader", "m3u8:ffmpeg"]);
        }
        if mirarlas {
            comando.arg("--check-formats");
        }
        // Lo que baja `ffmpeg` no se va diciendo: se mira lo que ocupa.
        let lo_dice = entero && con_ffmpeg.is_none();
        let ficha = trabajo.join(FICHA);
        // El sonido suelto se convierte y los capítulos se cortan: eso ya va hecho cuando se uniría.
        let en_partes = if entero && !entrada.calidad.es_audio() && !entrada.opciones.partir {
            partes::de_la_ficha(&ficha, trabajo)
        } else {
            Vec::new()
        };
        if !en_partes.is_empty() {
            comando.arg("--keep-fragments");
        }
        if entero && ficha_fresca(&ficha) {
            con_procedencia(&mut comando, &entrada.url);
            comando.arg("--load-info-json").arg(&ficha);
        } else {
            quitar_ficha(trabajo);
            con_direccion(&mut comando, &entrada.url);
        }
        let mut proceso = Proceso::lanzar(&mut comando).map_err(|e| {
            Fallo::definitivo(format!(
                "No se pudo arrancar yt-dlp: {}",
                crate::fallos::causa(&e)
            ))
        })?;
        if let Some(cuenta) = &cuenta {
            cuenta.la_usa(&proceso);
        }
        {
            let mut estado = bloquear(&self.interior.estado);
            if let Some(activa) = estado.activas.get_mut(id) {
                activa.limite = limite;
                activa.desde = Some(Instant::now());
            }
            if let Some(entrada) = estado.entrada(id) {
                entrada.proceso = Some(proceso.grupo);
                entrada.fase = Some(Fase::Mirando);
            }
            self.apuntar(&estado);
        }

        let salida = proceso.hijo.stdout.take();
        let errores = proceso.hijo.stderr.take();
        let (Some(salida), Some(errores)) = (salida, errores) else {
            return Err(Fallo::definitivo("yt-dlp no deja leer su salida"));
        };
        let errores = tokio::spawn(ultimas_lineas(errores));
        let mut lineas = BufReader::new(salida).lines();
        // Hasta que se anuncia el vídeo, lo que baja son los subtítulos y la carátula.
        let mut avance: Option<Avance> = None;
        let adornado = entrada.plan.as_ref().is_some_and(|p| p.adornos);
        let mut terminado = None;
        let (mut trozos, mut pistas) = (None, Vec::new());
        let empieza = ahora_unix();
        let fase = if directo.is_some() {
            Fase::Grabando(empieza)
        } else {
            Fase::Bajando
        };
        let mut mirada = tokio::time::interval(CADA_MIRADA);
        let mut bajado_antes = 0;
        // Una grabación que se para tiene que cerrar su archivo: hasta cuándo se le espera.
        let mut cerrando: Option<tokio::time::Instant> = None;
        loop {
            tokio::select! {
                () = async {
                    match cerrando {
                        Some(hasta) => tokio::time::sleep_until(hasta).await,
                        None => std::future::pending().await,
                    }
                } => {
                    proceso.parar().await;
                    break;
                }
                _ = mirada.tick(), if !lo_dice && avance.is_some() && cerrando.is_none() => {
                    let bajado = ocupado(&trabajo.join("partes"));
                    let total = entrada.plan.as_ref().and_then(|p| p.peso).filter(|_| directo.is_none());
                    let medido = Avance::medido(bajado, total);
                    let velocidad = bajado.saturating_sub(bajado_antes) / CADA_MIRADA.as_secs();
                    bajado_antes = bajado;
                    if espacio_libre_bytes(trabajo).is_some_and(|libre| libre < ESPACIO_MINIMO_BYTES) {
                        proceso.parar().await;
                        if directo.is_some() {
                            // Lo grabado hasta aquí se guarda; más no cabe.
                            break;
                        }
                        return Err(Fallo::reintentable(
                            CausaFallo::DiscoLleno,
                            CausaFallo::DiscoLleno.mensaje_usuario(Some(&entrada.carpeta)),
                        ));
                    }
                    self.anotar(id, &medido, Some(velocidad), fase);
                }
                linea = lineas.next_line() => {
                    let Ok(Some(linea)) = linea else { break };
                    if let Some(datos) = con_datos(&linea, LINEA_ANTES) {
                        let anunciado = Avance::anunciar(&datos);
                        let copias = if entrada.opciones.partir {
                            3
                        } else if anunciado.pistas.len() > 1 || adornado {
                            2
                        } else {
                            1
                        };
                        // Los trozos se quedan hasta que se unen.
                        let copias = copias + u64::from(!en_partes.is_empty());
                        let revisado = revisar_anuncio(&datos, &anunciado, trabajo, copias, directo.is_some())
                            .and_then(|()| revisar_tope(&anunciado, entrada.tope));
                        if let Err(fallo) = revisado {
                            proceso.parar().await;
                            return Err(fallo);
                        }
                        trozos = PorTrozos::anunciado(&datos).filter(|_| entero);
                        if lo_dice {
                            self.anotar(id, &anunciado, None, fase);
                        } else {
                            self.fijar_fase(id, fase);
                        }
                        pistas = anunciado.pistas.iter().map(|p| p.formato.clone()).collect();
                        avance = Some(anunciado);
                    } else if let Some((datos, avance)) = con_datos(&linea, LINEA_PROGRESO)
                        .zip(avance.as_mut())
                        .filter(|_| lo_dice)
                    {
                        avance.anotar(&datos);
                        // Mucho vídeo por trozos no anuncia lo que pesa: se ve sobre la marcha.
                        if let Err(fallo) = revisar_tope(avance, entrada.tope) {
                            proceso.parar().await;
                            return Err(fallo);
                        }
                        self.anotar(id, avance, numero(&datos["v"]), Fase::Bajando);
                    } else if avance.is_some() && con_datos(&linea, LINEA_PROCESO).is_some() {
                        self.fijar_fase(id, Fase::Uniendo);
                    } else if let Some(ruta) = con_datos(&linea, LINEA_TERMINADO) {
                        terminado = ruta.as_str().map(PathBuf::from);
                    }
                }
                relanzar = cambio(orden), if cerrando.is_none() => {
                    if let Some(directo) = directo {
                        self.fijar_fase(id, Fase::Uniendo);
                        // Desde el principio lo une él, si se le avisa a él y no a quien baja. Desde ahora
                        // graba `ffmpeg`, y hay que pararlo a él. Unas veces lo entrega y otras no.
                        let plazo = if directo.desde_el_principio {
                            proceso.avisar_al_primero();
                            ESPERA_MONTAJE
                        } else {
                            senal(proceso.grupo, "-INT");
                            ESPERA_CORTE
                        };
                        cerrando = Some(tokio::time::Instant::now() + plazo);
                        continue;
                    }
                    proceso.parar().await;
                    return Ok(if relanzar { Fin::Relanzar } else { Fin::Parado });
                }
            }
        }
        let acabado = proceso.esperar().await;
        let errores = errores.await.unwrap_or_default();
        match (acabado, terminado) {
            (Ok(codigo), Some(ruta)) if codigo.success() => {
                if !en_partes.is_empty() {
                    self.fijar_fase(id, Fase::Uniendo);
                    self.unir_partes(&ruta, &pistas, &en_partes, entrada, trabajo, herramientas)
                        .await?;
                }
                if let Some(trozos) = &trozos {
                    self.comprobar_entero(
                        &ruta,
                        trozos,
                        entrada,
                        trabajo,
                        herramientas,
                        con_ffmpeg,
                    )
                    .await?;
                }
                Ok(Fin::Terminado(ruta))
            }
            // Parada o cortada, lo que cuenta es lo que haya en el disco.
            _ if directo.is_some() && avance.is_some() => Ok(Fin::Grabado),
            _ => {
                let fallo = explicar_en(&errores, Some(&entrada.carpeta));
                Err(if cuenta.is_some() {
                    fallo.con_cuenta()
                } else {
                    fallo
                })
            }
        }
    }

    /// Pide algo suelto, sin seguir saltos, por donde vaya lo demás.
    pub(super) async fn pedir_suelta(
        &self,
        pedido: Request,
    ) -> std::result::Result<Response, TransportError> {
        if !self.por_tor {
            return self.interior.resolutor.get_no_redirect(pedido).await;
        }
        let otro = |e: String| TransportError::Other(e);
        let abierto = self.tunel().await;
        let tunel = abierto.map_err(|e| otro(crate::fallos::causa(&e)))?;
        let hecho = crate::por_tor::pedir(&tunel, &pedido);
        tokio::time::timeout(crate::por_tor::PLAZO * 2, hecho)
            .await
            .unwrap_or_else(|_| Err(otro("no contesta a tiempo".to_owned())))
    }

    /// Lo que nació por Tor no sale por donde ha elegido la persona para lo demás, y no le estorba que lo haya elegido.
    pub(super) fn comprobar_vpn(&self) -> std::result::Result<(), Fallo> {
        if self.por_tor {
            return Ok(());
        }
        if bloquear(&self.interior.estado).interfaz.is_some() {
            return Err(Fallo::definitivo(AVISO_VPN));
        }
        Ok(())
    }

    /// Solo direcciones públicas y sin VPN. Se mira antes de lanzar nada.
    pub(super) async fn comprobar_direccion(&self, url: &str) -> std::result::Result<(), Fallo> {
        self.comprobar_vpn()?;
        let politica = self.interior.politica;
        if self.por_tor {
            validar_y_parsear_url(url, politica.por_tor()).map_err(Fallo::definitivo)?;
            // Por Tor no se pregunta el nombre: a dónde lleva lo mira el paso, y a la red de casa no llega.
            let falta = crate::por_tor::falta(bloquear(&self.interior.tor).as_ref());
            return falta.map_or(Ok(()), |f| {
                Err(Fallo::reintentable(CausaFallo::RedCaida, f))
            });
        }
        let (servidor, puerto, _) =
            validar_y_parsear_url(url, politica.con_http()).map_err(Fallo::definitivo)?;
        if politica.es_servidor_de_pruebas(&servidor) {
            return Ok(());
        }
        self.interior
            .resolutor
            .resolver_y_verificar_publico(&servidor, puerto)
            .await
            .map(|_| ())
            .map_err(|e| {
                let msg = e.to_string();
                if msg.contains("local") || msg.contains("privada") {
                    Fallo::definitivo("Esa dirección es de una red local o privada".to_owned())
                } else {
                    Fallo::de_red(&format!("no se encuentra el servidor «{servidor}»: {msg}"))
                }
            })
    }

    /// Instala lo que falte. Sigue en segundo plano aunque quien lo pidió deje de esperar.
    pub(super) async fn preparar(&self) -> std::result::Result<HerramientasVideo, Fallo> {
        let componentes = self.interior.componentes.clone();
        let avisar = bloquear(&self.interior.avisar).clone();
        tokio::spawn(async move { componentes.asegurar_video(&*avisar).await })
            .await
            .map_err(|e| Fallo::definitivo(crate::fallos::frase(&e)))?
            .map_err(|e| Fallo::definitivo(crate::fallos::frase(e.as_ref())))
    }

    /// Cambia `yt-dlp` por una versión más nueva; `None` si no la hay o no se pudo.
    pub(super) async fn renovar(&self) -> Option<HerramientasVideo> {
        let componentes = self.interior.componentes.clone();
        let avisar = bloquear(&self.interior.avisar).clone();
        let actual = componentes.version_extractor()?;
        let renovado =
            tokio::spawn(async move { componentes.renovar_extractor(&actual, &*avisar).await })
                .await
                .ok()?
                .ok()?;
        if !renovado {
            return None;
        }
        self.preparar().await.ok()
    }

    pub(super) async fn leer_pagina(
        &self,
        herramientas: &HerramientasVideo,
        url: &str,
        guardar: Option<&Path>,
    ) -> std::result::Result<Ficha, Fallo> {
        let suelto = ["--no-playlist"];
        let mut cuenta = None;
        let mut leido = self.leer_json(herramientas, url, &suelto, None).await;
        if let Err(fallo) = &leido
            && fallo.pide_cuenta()
        {
            let suya = cuenta.insert(self.prestar_por(fallo.clone(), url)?);
            leido = self
                .leer_json(herramientas, url, &suelto, Some(suya))
                .await
                .map_err(Fallo::con_cuenta);
        }
        let mut datos = match leido {
            // De lo que está programado solo cuenta cuándo empieza si se le pide así.
            Err(fallo) if fallo.por_empezar => {
                let args = ["--no-playlist", "--ignore-no-formats-error"];
                self.leer_json(herramientas, url, &args, cuenta.as_ref())
                    .await?
            }
            otro => otro?,
        };
        self.sin_variables(&mut datos, url).await?;
        let Contenido::Video(mut ficha) =
            leer_contenido(&datos, url, undaload_sistema::idiomas::preferidos())?
        else {
            return Err(Fallo::definitivo(ES_LISTA));
        };
        ficha.con_cuenta = cuenta.is_some();
        // Leída con la cuenta lleva dentro la sesión, y esa no se deja en el disco.
        if let Some(ruta) = guardar.filter(|_| cuenta.is_none()) {
            // Solo ahorra tiempo: sin ella se vuelve a leer la página.
            let _ = std::fs::write(ruta, datos.to_string());
        }
        Ok(ficha)
    }

    /// Lo que `yt-dlp` cuenta de una dirección o de una búsqueda, sin bajar nada.
    pub(super) async fn leer_json(
        &self,
        herramientas: &HerramientasVideo,
        url: &str,
        modo: &[&str],
        cuenta: Option<&Prestada>,
    ) -> std::result::Result<Value, Fallo> {
        let modo: Vec<&str> = YOUTUBE_A_TROZOS.iter().chain(modo).copied().collect();
        self.leer_con(herramientas, url, &modo, cuenta).await
    }

    /// Lo que cuenta de una publicación para verla sin bajarla, con esos formatos ya elegidos.
    pub(super) async fn leer_lo_que_se_ve(
        &self,
        herramientas: &HerramientasVideo,
        url: &str,
        formato: &str,
        cuenta: Option<&Prestada>,
    ) -> std::result::Result<Value, Fallo> {
        let modo = ["--no-playlist", "-f", formato, "-S", super::ver::ORDEN];
        self.leer_con(herramientas, url, &modo, cuenta).await
    }

    async fn leer_con(
        &self,
        herramientas: &HerramientasVideo,
        url: &str,
        modo: &[&str],
        cuenta: Option<&Prestada>,
    ) -> std::result::Result<Value, Fallo> {
        let _turno = self
            .interior
            .analisis
            .acquire()
            .await
            .map_err(|_| Fallo::definitivo("La tarea se ha interrumpido".to_owned()))?;
        let interno = |e: std::io::Error| {
            Fallo::definitivo(format!(
                "No se pudo usar yt-dlp: {}",
                crate::fallos::causa(&e)
            ))
        };
        let mut comando = self
            .comando(herramientas, None, cuenta)
            .await
            .map_err(|e| Fallo::definitivo(crate::fallos::frase(e.as_ref())))?;
        // `--flat-playlist` evita leer uno a uno los vídeos de un canal; a un vídeo suelto no le
        // afecta.
        comando
            .args(["--skip-download", "--flat-playlist"])
            .args(modo)
            .args(["--playlist-items", &format!("1:{MAX_BUSQUEDA}")])
            .args(["--socket-timeout", "20", "-J"]);
        con_direccion(&mut comando, url);
        let mut proceso = Proceso::lanzar(&mut comando).map_err(interno)?;
        if let Some(cuenta) = cuenta {
            cuenta.la_usa(&proceso);
        }
        let (Some(salida), Some(errores)) =
            (proceso.hijo.stdout.take(), proceso.hijo.stderr.take())
        else {
            return Err(Fallo::definitivo("yt-dlp no deja leer su salida"));
        };
        let mut datos = Vec::new();
        let mut salida = salida.take(MAX_ANALISIS);
        let leido = tokio::time::timeout(ESPERA_ANALISIS, async {
            tokio::join!(salida.read_to_end(&mut datos), ultimas_lineas(errores))
        })
        .await;
        let Ok((leido, errores)) = leido else {
            proceso.parar().await;
            return Err(Fallo::definitivo(
                "La página tarda demasiado en contestar; prueba más tarde",
            ));
        };
        leido.map_err(interno)?;
        let codigo = proceso.esperar().await.map_err(interno)?;
        if !codigo.success() {
            return Err(explicar(&errores));
        }
        serde_json::from_slice(&datos)
            .map_err(|_| Fallo::definitivo("La página ha contestado algo que no se entiende"))
    }

    /// Por dónde sale a la red lo que se lanza.
    pub(super) async fn tunel(&self) -> std::io::Result<crate::tunel::Tunel> {
        if self.por_tor {
            let tor = bloquear(&self.interior.tor).clone();
            let tor = tor.ok_or(std::io::ErrorKind::NetworkUnreachable)?;
            let abre = || crate::tunel::abrir_por_tor(tor, self.interior.paso_de_tor.clone());
            let abierto = self.interior.tunel_de_tor.get_or_try_init(abre);
            return abierto.await.cloned();
        }
        let abierto = self.interior.tunel.get_or_try_init(|| {
            crate::tunel::abrir(
                self.interior.resolutor.clone(),
                self.interior.politica,
                self.interior.paso.clone(),
                // Con una VPN elegida los vídeos se paran: el paso está cerrado.
                None,
            )
        });
        abierto.await.cloned()
    }

    /// `yt-dlp` con lo que lleva siempre: entorno limpio, sin configuración ajena y con Deno. Los
    /// tres corren código y vídeo de la página: no ven más que lo suyo y la carpeta de `trabajo`, y
    /// no salen a la red si no es por el túnel, que solo lleva a direcciones públicas.
    pub(super) async fn comando(
        &self,
        herramientas: &HerramientasVideo,
        trabajo: Option<&Path>,
        cuenta: Option<&Prestada>,
    ) -> Result<Command> {
        let datos = &self.interior.datos;
        let tunel = self.tunel().await?;
        std::fs::create_dir_all(datos)?;
        // En un archivo y no en sus argumentos: lleva la clave del túnel.
        let paso = datos.join(if self.por_tor {
            "paso-de-tor.conf"
        } else {
            "paso.conf"
        });
        tunel.apuntar(&paso, |por| format!("--proxy {por}\n"))?;
        let escribe: Vec<&Path> = std::iter::once(datos.as_path())
            .chain(trabajo)
            .chain(cuenta.map(Prestada::carpeta))
            .collect();
        // Sus bibliotecas van a su lado.
        let suyo: Vec<&Path> = herramientas.ytdlp.parent().into_iter().collect();
        let lanza = [
            herramientas.deno.as_path(),
            &herramientas.ffmpeg,
            &herramientas.ffprobe,
        ];
        #[cfg(test)]
        let lanza = super::pruebas::con_interpretes(&lanza, self.interior.politica);
        let mut comando = Command::from(
            Caja {
                programa: &herramientas.ytdlp,
                lee: None,
                escribe: None,
                puerto: Some(tunel.puerto()),
            }
            .orden_con(&Permisos {
                lee: &suyo,
                escribe: &escribe,
                lanza: &lanza,
                ..Permisos::default()
            })?,
        );
        comando.env("PATH", "/usr/bin:/bin");
        for (variable, carpeta) in [
            ("HOME", "inicio"),
            ("TMPDIR", "temporal"),
            ("XDG_CACHE_HOME", "cache"),
            ("DENO_DIR", "cache/deno"),
        ] {
            let carpeta = datos.join(carpeta);
            std::fs::create_dir_all(&carpeta)?;
            comando.env(variable, carpeta);
        }
        comando
            .env("DENO_NO_UPDATE_CHECK", "1")
            // `ffmpeg` no trae en quién confiar: los certificados, los de macOS.
            .env("SSL_CERT_FILE", "/etc/ssl/cert.pem")
            .current_dir(datos)
            .args(["--ignore-config", "--no-plugin-dirs", "--no-update"])
            .args(["--no-exec", "--no-remote-components"])
            .args(["--use-extractors", "default,-generic"])
            // Sin esto finge estar en otro país cuando un vídeo está bloqueado en el de la persona.
            .args(["--xff", "never"])
            .arg("--config-locations")
            .arg(&paso)
            .arg("--cache-dir")
            .arg(datos.join("ytdlp-cache"))
            .args(["--no-js-runtimes", "--js-runtimes"])
            .arg(con_prefijo("deno:", &herramientas.deno));
        if let Some(cuenta) = cuenta {
            comando.arg("--cookies").arg(cuenta.archivo());
        }
        Ok(comando)
    }
}
