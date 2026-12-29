//! Listas y canales, enteros. `yt-dlp` va diciendo los vídeos según los encuentra, así que los primeros se
//! enseñan en un segundo y los demás siguen llegando mientras se eligen.

use super::*;

/// Elementos que se leen de una lista. Ninguna web decente pasa de aquí, y una mala no puede llenar la memoria.
pub const MAX_LISTA: usize = 10_000;
/// Cuánto se espera a que llegue el siguiente.
const ESPERA_SIGUIENTE: Duration = Duration::from_secs(60);
/// Cada cuánto se entrega lo que va llegando, para no repintar por cada uno.
const RITMO: Duration = Duration::from_millis(250);
/// Un vídeo suelto trae todos sus formatos en una línea: ronda 1 MiB.
const MAX_LINEA: u64 = MAX_ANALISIS;

/// Lo que se quiere bajar de una lista.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PedidoVideo {
    /// Dirección de su página.
    pub url: String,
    /// Con qué nombre se guarda, sin extensión.
    pub nombre: String,
    /// La extensión, si ya se sabe.
    pub extension: Option<String>,
}

/// Un elemento de una lista tal como lo da `yt-dlp`, con lo que dice de la lista.
fn leer_elemento(e: &Value) -> Option<ElementoLista> {
    let titulo = texto(&e["title"]);
    Some(ElementoLista {
        url: direccion_web(&e["url"]).or_else(|| direccion_web(&e["webpage_url"]))?,
        cerrado: matches!(
            titulo.as_deref(),
            Some("[Private video]" | "[Deleted video]")
        ) || matches!(
            e["availability"].as_str(),
            Some("private" | "premium_only" | "subscriber_only" | "needs_auth")
        ),
        extension: None,
        tamano: None,
        sha256: None,
        titulo: titulo.unwrap_or_else(|| "Vídeo".to_owned()),
        duracion: duracion(e),
        miniatura: direccion_web(&e["thumbnail"]).or_else(|| {
            // De menor a mayor: la última es la más grande.
            direccion_web(&e["thumbnails"].as_array()?.last()?["url"])
        }),
        seccion: texto(&e["playlist_title"]),
    })
}

fn leer_cabecera(e: &Value, url: &str) -> Lista {
    let id = e["playlist_id"].as_str().unwrap_or_default();
    let canal = e["playlist_channel_id"].as_str() == Some(id) && !id.is_empty()
        || id.starts_with("UC")
        || id.starts_with('@');
    let titulo = texto(&e["playlist_title"]).unwrap_or_else(|| "Lista".to_owned());
    let autor = texto(&e["playlist_channel"]).or_else(|| texto(&e["playlist_uploader"]));
    Lista {
        url: url.to_owned(),
        // YouTube llama a la de un canal «Blender - Videos».
        titulo: match &autor {
            Some(autor) if canal && titulo.starts_with(autor.as_str()) => autor.clone(),
            _ => titulo,
        },
        autor,
        total: numero(&e["playlist_count"]),
        canal,
        completa: false,
        elementos: Vec::new(),
        imagenes: false,
        archivos_directos: false,
    }
}

/// Junta lo que va llegando.
pub(super) struct Recogida<'a, F> {
    url: &'a str,
    pub(super) lista: Option<Lista>,
    /// Los que aún no se han entregado.
    nuevos: Vec<ElementoLista>,
    vistos: std::collections::HashSet<String>,
    entregado: Instant,
    llega: F,
}

impl<'a, F: FnMut(Contenido) -> bool> Recogida<'a, F> {
    pub(super) fn nueva(url: &'a str, llega: F) -> Self {
        Self {
            url,
            lista: None,
            nuevos: Vec::new(),
            vistos: std::collections::HashSet::new(),
            entregado: Instant::now(),
            llega,
        }
    }

    /// Pone la cabecera, si aún no la hay.
    pub(super) fn empezar(&mut self, cabecera: impl FnOnce() -> Lista) {
        self.lista.get_or_insert_with(cabecera);
    }

    /// Falso si ya no le interesa a nadie.
    fn anadir(&mut self, e: &Value) -> bool {
        let url = self.url;
        self.empezar(|| leer_cabecera(e, url));
        leer_elemento(e).is_none_or(|elemento| self.sumar(elemento))
    }

    /// Suma uno, que solo entra una vez. Falso si ya no le interesa a nadie.
    pub(super) fn sumar(&mut self, elemento: ElementoLista) -> bool {
        let Some(lista) = &self.lista else {
            return true;
        };
        let suyo = format!("{} {}", lista.titulo, elemento.titulo);
        if crate::veto::admitir_enlace(&elemento.url, Some(&suyo)).is_err() {
            return true;
        }
        if self.vistos.insert(elemento.url.clone()) {
            self.nuevos.push(elemento);
        }
        let primera = lista.elementos.is_empty() && self.nuevos.len() == 1;
        if primera || self.entregado.elapsed() >= RITMO {
            return self.entregar();
        }
        true
    }

    pub(super) fn entregar(&mut self) -> bool {
        self.entregado = Instant::now();
        let Some(lista) = &mut self.lista else {
            return true;
        };
        if self.nuevos.is_empty() {
            return true;
        }
        let tanda = Lista {
            elementos: self.nuevos.clone(),
            ..lista_vacia(lista)
        };
        lista.elementos.append(&mut self.nuevos);
        (self.llega)(Contenido::Lista(tanda))
    }
}

fn lista_vacia(l: &Lista) -> Lista {
    Lista {
        url: l.url.clone(),
        titulo: l.titulo.clone(),
        autor: l.autor.clone(),
        total: l.total,
        canal: l.canal,
        completa: l.completa,
        elementos: Vec::new(),
        imagenes: l.imagenes,
        archivos_directos: l.archivos_directos,
    }
}

impl Videos {
    /// Como [`Self::mirar`], entregando lo que trae una lista según se sabe: cada tanda lleva solo los
    /// vídeos nuevos. Si `llega` contesta que no, se deja de leer. Devuelve el conjunto.
    ///
    /// # Errors
    /// Los de [`Self::mirar`]. Si una lista se corta a medias vale lo leído, sin darla por completa.
    pub async fn mirar_seguido(
        &self,
        url: &str,
        llega: impl FnMut(Contenido) -> bool + Send,
    ) -> Result<Contenido> {
        self.mirar_hasta(url, MAX_LISTA, llega).await
    }

    /// Los primeros vídeos de una lista o un canal, hasta `cuantos`. No instala nada.
    ///
    /// # Errors
    /// Los de [`Self::mirar`], si falta lo de vídeo o si no es una lista.
    pub async fn primeros(&self, url: &str, cuantos: usize) -> Result<Vec<ElementoLista>> {
        if !self.listo() {
            return Err("Aún no está instalado lo de vídeo".into());
        }
        match self.mirar_hasta(url, cuantos, |_| true).await? {
            Contenido::Lista(lista) => Ok(lista.elementos),
            Contenido::Video(_) => Err("Ya no es una lista".into()),
        }
    }

    async fn mirar_hasta(
        &self,
        url: &str,
        cuantos: usize,
        mut llega: impl FnMut(Contenido) -> bool + Send,
    ) -> Result<Contenido> {
        let url = url.trim();
        let hecho = async {
            self.comprobar_direccion(url).await?;
            let herramientas = self.preparar().await?;
            let mut leido = self
                .leer_seguido(&herramientas, url, cuantos, &mut llega, None)
                .await;
            if let Err(fallo) = &leido
                && fallo.pide_cuenta()
            {
                let cuenta = self.prestar_por(fallo.clone(), url)?;
                leido = self
                    .leer_seguido(&herramientas, url, cuantos, &mut llega, Some(&cuenta))
                    .await
                    .map_err(Fallo::con_cuenta);
            }
            match leido {
                Err(fallo) if fallo.por_empezar => {
                    let ficha = self.leer_pagina(&herramientas, url, None).await?;
                    Ok(Contenido::Video(ficha))
                }
                Err(_) if self.comprobar_vpn().is_err() => Err(Fallo::definitivo(AVISO_VPN)),
                Err(fallo) if fallo.se_repite() => {
                    self.si_sigue_ahi(fallo, url).await?;
                    let otra_vez = self
                        .leer_seguido(&herramientas, url, cuantos, &mut llega, None)
                        .await;
                    match otra_vez {
                        Err(fallo) if fallo.rotura => {
                            let Some(nuevas) = self.renovar().await else {
                                return Err(fallo);
                            };
                            self.leer_seguido(&nuevas, url, cuantos, &mut llega, None)
                                .await
                        }
                        otro => otro,
                    }
                }
                otro => otro,
            }
        };
        let leido = hecho.await.map_err(Fallo::para_ahora)?;
        if let Contenido::Lista(lista) = &leido {
            crate::veto::admitir([lista.titulo.as_str()])?;
        }
        Ok(leido)
    }

    async fn leer_seguido(
        &self,
        herramientas: &HerramientasVideo,
        url: &str,
        cuantos: usize,
        llega: &mut (impl FnMut(Contenido) -> bool + Send),
        cuenta: Option<&Prestada>,
    ) -> std::result::Result<Contenido, Fallo> {
        let _turno = self
            .interior
            .analisis
            .acquire()
            .await
            .map_err(|_| Fallo::definitivo("La tarea se ha interrumpido"))?;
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
        comando
            .args(["--skip-download", "--no-playlist"])
            .args(["--flat-playlist", "--lazy-playlist"])
            .args(["--playlist-items", &format!("1:{cuantos}")])
            .args(["--socket-timeout", "20", "-j"]);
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
        let errores = tokio::spawn(ultimas_lineas(errores));
        let mut salida = BufReader::new(salida);
        let mut recogida = Recogida::nueva(url, llega);
        let mut linea = Vec::new();
        loop {
            linea.clear();
            // Lo primero puede tardar: hay que leer la página.
            let plazo = if recogida.lista.is_some() {
                ESPERA_SIGUIENTE
            } else {
                ESPERA_ANALISIS
            };
            let mut tramo = (&mut salida).take(MAX_LINEA);
            let leido = tokio::time::timeout(plazo, tramo.read_until(b'\n', &mut linea)).await;
            let Ok(leido) = leido else {
                proceso.parar().await;
                recogida.entregar();
                return recogida.lista.map(Contenido::Lista).ok_or_else(|| {
                    Fallo::definitivo("La página tarda demasiado en contestar; prueba más tarde")
                });
            };
            if leido.map_err(interno)? == 0 {
                break;
            }
            let Ok(datos) = serde_json::from_slice::<Value>(&linea) else {
                continue;
            };
            if recogida.lista.is_none() && datos["_type"].as_str().is_none_or(|t| t == "video") {
                let mut contenido =
                    leer_contenido(&datos, url, undaload_sistema::idiomas::preferidos());
                if let Ok(Contenido::Video(ficha)) = &mut contenido {
                    ficha.con_cuenta = cuenta.is_some();
                }
                proceso.parar().await;
                return contenido;
            }
            if !recogida.anadir(&datos) {
                proceso.parar().await;
                return Err(Fallo::definitivo("Se ha dejado de mirar"));
            }
        }
        recogida.entregar();
        let bien = proceso.esperar().await.map_err(interno)?.success();
        let errores = errores.await.unwrap_or_default();
        match recogida.lista {
            Some(mut lista) => {
                lista.completa = bien;
                Ok(Contenido::Lista(lista))
            }
            None if bien => Err(Fallo::definitivo("Esa lista está vacía")),
            None => Err(explicar(&errores)),
        }
    }

    /// Encola de una vez varios vídeos de una lista en `carpeta`. Devuelve el identificador de cada uno, por
    /// orden, o por qué no.
    ///
    /// # Errors
    /// Si hay una VPN elegida o la lista no se puede guardar: entonces no entra ninguno.
    pub(crate) fn encolar_lote(
        &self,
        pedidos: &[PedidoVideo],
        calidad: Calidad,
        opciones: &Opciones,
        carpeta: &Path,
        en_pausa: bool,
    ) -> Result<Vec<Result<String>>> {
        self.comprobar_vpn().map_err(|f| f.texto)?;
        let mut hechos = Vec::with_capacity(pedidos.len());
        {
            let mut estado = bloquear(&self.interior.estado);
            let habia = estado.entradas.len();
            let mut ya: std::collections::HashSet<String> =
                estado.entradas.iter().map(|e| e.id.clone()).collect();
            for pedido in pedidos {
                let url = pedido.url.trim();
                let admitido = self
                    .admitir(url)
                    .and_then(|()| crate::veto::admitir_enlace(url, Some(&pedido.nombre)));
                if let Err(e) = admitido {
                    hechos.push(Err(e));
                    continue;
                }
                let id = id_con(url, calidad, opciones);
                if ya.insert(id.clone()) {
                    let mut nueva = Entrada::nueva(id.clone(), url, calidad, carpeta.to_path_buf());
                    nueva.nombre.clone_from(&pedido.nombre);
                    nueva.nombre_pedido = Some(pedido.nombre.clone());
                    nueva.opciones = opciones.clone();
                    nueva.por_tor = self.por_tor;
                    if en_pausa {
                        nueva.estado = EstadoDescarga::Pausada;
                    }
                    estado.entradas.push(nueva);
                }
                hechos.push(Ok(id));
            }
            if estado.entradas.len() > habia
                && let Err(e) = self.guardar(&estado)
            {
                estado.entradas.truncate(habia);
                return Err(e);
            }
        }
        self.despachar();
        Ok(hechos)
    }
}

/// Unos vídeos elegidos de una lista, para bajarlos juntos a su carpeta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeLista {
    /// Su puesto en la lista, desde uno, y cuál es.
    pub elegidos: Vec<(usize, ElementoLista)>,
    /// Cuántos tiene la lista.
    pub total: usize,
    /// El puesto va delante del nombre: el orden cuenta.
    pub numerar: bool,
}

impl DeLista {
    /// # Errors
    /// Si no se admite ninguno.
    pub(crate) fn admitir(&self) -> Result<()> {
        let vale = |e: &ElementoLista| crate::veto::admitir_enlace(&e.url, Some(&e.titulo)).is_ok();
        if !self.elegidos.is_empty() && !self.elegidos.iter().any(|(_, e)| vale(e)) {
            return Err(crate::veto::NO.into());
        }
        Ok(())
    }

    /// Con qué nombre queda cada uno, nunca dos con el mismo. Los que ya están en su carpeta, según `esta`,
    /// no se piden otra vez: se devuelve cuántos son. Los que no se admiten se quedan fuera sin más.
    pub(crate) fn pedidos(&self, esta: impl Fn(&str) -> bool) -> (Vec<PedidoVideo>, usize) {
        let cifras = self.total.max(1).to_string().len().max(2);
        let mut usados = std::collections::HashSet::new();
        let (mut pedidos, mut ya) = (Vec::with_capacity(self.elegidos.len()), 0);
        for (puesto, e) in &self.elegidos {
            if crate::veto::admitir_enlace(&e.url, Some(&e.titulo)).is_err() {
                continue;
            }
            let titulo = if self.numerar {
                format!("{puesto:0cifras$} - {}", e.titulo)
            } else {
                e.titulo.clone()
            };
            if esta(&nombre_de_obra(&titulo)) {
                ya += 1;
                continue;
            }
            let nombre = nombres::sin_repetir(&titulo, |n| usados.contains(&n.to_lowercase()));
            usados.insert(nombre.to_lowercase());
            pedidos.push(PedidoVideo {
                url: e.url.clone(),
                nombre,
                extension: e.extension.clone(),
            });
        }
        (pedidos, ya)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn elemento(titulo: &str) -> ElementoLista {
        ElementoLista {
            url: format!("https://v.example/{titulo}"),
            titulo: titulo.to_owned(),
            ..ElementoLista::default()
        }
    }

    #[test]
    fn la_lista_queda_numerada_y_sin_dos_nombres_iguales() {
        let nombres = |numerar, total, tiene: &str| {
            let lista = DeLista {
                elegidos: vec![(1, elemento("Intro")), (12, elemento("intro"))],
                total,
                numerar,
            };
            let (pedidos, ya) = lista.pedidos(|n| n == tiene);
            let nombres: Vec<String> = pedidos.into_iter().map(|p| p.nombre).collect();
            (nombres, ya)
        };
        let dos = |a: &str, b: &str| vec![a.to_owned(), b.to_owned()];
        assert_eq!(nombres(true, 43, ""), (dos("01 - Intro", "12 - intro"), 0));
        assert_eq!(
            nombres(true, 1200, ""),
            (dos("0001 - Intro", "0012 - intro"), 0)
        );
        assert_eq!(nombres(false, 43, ""), (dos("Intro", "intro-2"), 0));
        // Al pedir otra vez la lista, lo que ya está en su carpeta no se repite.
        assert_eq!(
            nombres(true, 43, "01 - Intro"),
            (vec!["12 - intro".to_owned()], 1)
        );
    }

    #[test]
    fn un_canal_se_reconoce_y_se_llama_como_quien_lo_lleva() {
        let canal = leer_cabecera(
            &json!({"playlist_id": "UCSMOQeBJ2RAnuFungnQOxLg", "playlist_title": "Blender - Videos",
                    "playlist_channel": "Blender", "playlist_channel_id": "UCSMOQeBJ2RAnuFungnQOxLg"}),
            "https://www.youtube.com/@BlenderOfficial",
        );
        assert!(canal.canal && canal.titulo == "Blender");
        let lista = leer_cabecera(
            &json!({"playlist_id": "PLa1", "playlist_title": "Fundamentals", "playlist_count": 43,
                    "playlist_channel": "Blender", "playlist_channel_id": "UCS"}),
            "https://www.youtube.com/playlist?list=PLa1",
        );
        assert!(!lista.canal && lista.titulo == "Fundamentals");
        assert_eq!(lista.total, Some(43));
    }

    #[test]
    fn de_lo_que_llega_no_se_repite_ni_se_cuela_nada() {
        let mut tandas = 0;
        let mut recogida = Recogida {
            url: "https://v.example/l",
            lista: None,
            nuevos: Vec::new(),
            vistos: std::collections::HashSet::new(),
            entregado: Instant::now(),
            llega: |c: Contenido| {
                tandas += usize::from(matches!(c, Contenido::Lista(l) if !l.elementos.is_empty()));
                true
            },
        };
        for (url, titulo) in [
            ("https://v.example/1", "Uno"),
            ("https://v.example/1", "Uno otra vez"),
            ("file:///etc/passwd", "Malo"),
            ("https://v.example/2", "[Private video]"),
        ] {
            assert!(recogida.anadir(&json!({"_type": "url", "url": url, "title": titulo})));
        }
        assert!(recogida.entregar());
        let lista = recogida.lista.take().expect("lista");
        assert_eq!(lista.elementos.len(), 2);
        assert!(!lista.elementos[0].cerrado && lista.elementos[1].cerrado);
        drop(recogida);
        assert_eq!(tandas, 2, "el primero enseguida y el resto juntos");
    }
}
