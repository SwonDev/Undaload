//! Quedarse con parte de un vídeo: solo un tramo, o cada capítulo en su archivo.

use super::*;

/// Un tramo de un vídeo, en segundos.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trozo {
    /// Desde aquí.
    pub desde: u32,
    /// Hasta aquí; sin él, hasta el final.
    pub hasta: Option<u32>,
}

impl Trozo {
    /// Lo que dura, si el vídeo entero dura `total`.
    #[must_use]
    pub fn dura(&self, total: Option<Duration>) -> Option<u32> {
        let total = total.map(|t| u32::try_from(t.as_secs()).unwrap_or(u32::MAX));
        let fin = match (self.hasta, total) {
            (Some(hasta), Some(total)) => hasta.min(total),
            (Some(hasta), None) => hasta,
            (None, total) => total?,
        };
        fin.checked_sub(self.desde).filter(|d| *d > 0)
    }

    pub(super) fn desde_json(v: &Value) -> Option<Self> {
        let segundos = |v: &Value| v.as_u64().and_then(|s| u32::try_from(s).ok());
        Some(Self {
            desde: segundos(&v[0])?,
            hasta: segundos(&v[1]),
        })
    }

    pub(super) fn argumentos(&self) -> [String; 2] {
        let hasta = self.hasta.map_or("inf".to_owned(), |h| h.to_string());
        [
            "--download-sections".to_owned(),
            format!("*{}-{hasta}", self.desde),
        ]
    }
}

/// Lo que se añade al nombre de un trozo, para que no parezca el vídeo entero: « (1.05-2.30)».
#[must_use]
pub fn apellido(trozo: &Trozo) -> String {
    let reloj = |s: u32| match s / 3_600 {
        0 => format!("{}.{:02}", s / 60, s % 60),
        h => format!("{h}.{:02}.{:02}", s % 3_600 / 60, s % 60),
    };
    match trozo.hasta {
        Some(hasta) => format!(" ({}-{})", reloj(trozo.desde), reloj(hasta)),
        None => format!(" (desde {})", reloj(trozo.desde)),
    }
}

impl Videos {
    /// Pone a un trozo sus subtítulos: los de la página son los del vídeo entero, y hay que recortarlos con él.
    /// Devuelve el archivo con ellos dentro.
    pub(super) async fn subtitular_trozo(
        &self,
        ruta: &Path,
        trozo: &Trozo,
        plan: &Plan,
        trabajo: &Path,
        herramientas: &HerramientasVideo,
    ) -> std::result::Result<PathBuf, Fallo> {
        let base = ruta.with_extension("");
        let base = base.file_name().unwrap_or_default().to_string_lossy();
        let suyos: Vec<(PathBuf, &Subtitulo)> = plan
            .subtitulos
            .iter()
            .filter_map(|s| {
                ["srt", "vtt", "ttml", "ass"].iter().find_map(|extension| {
                    let archivo = trabajo
                        .join("listo")
                        .join(format!("{base}.{}.{extension}", s.codigo));
                    archivo.is_file().then_some((archivo, s))
                })
            })
            .collect();
        if suyos.is_empty() {
            return Err(Fallo::definitivo("No han llegado los subtítulos"));
        }
        let extension = ruta.extension().unwrap_or_default().to_string_lossy();
        let salida = trabajo
            .join("listo")
            .join(format!("con-subtitulos.{extension}"));
        let mut args: Vec<OsString> = vec!["-i".into(), ruta.into()];
        for (archivo, _) in &suyos {
            args.extend(["-ss".into(), trozo.desde.to_string().into()]);
            if let Some(hasta) = trozo.hasta {
                args.extend(["-to".into(), hasta.to_string().into()]);
            }
            args.extend(["-i".into(), archivo.into()]);
        }
        args.extend(["-map", "0:v", "-map", "0:a?"].map(OsString::from));
        for (i, (_, s)) in suyos.iter().enumerate() {
            args.extend(["-map".into(), format!("{}:s", i + 1).into()]);
            args.extend([
                format!("-metadata:s:s:{i}").into(),
                format!("language={}", raiz(&s.codigo)).into(),
            ]);
        }
        let de_texto = if extension == "mkv" {
            "srt"
        } else {
            "mov_text"
        };
        args.extend(["-c", "copy", "-c:s", de_texto, "-map_chapters", "0"].map(OsString::from));
        args.push((&salida).into());
        self.montar(herramientas, trabajo, &args).await?;
        Ok(salida)
    }

    /// Lanza `ffmpeg` o `ffprobe` encerrado en la carpeta de `trabajo` y sin red.
    pub(super) fn encerrado(
        &self,
        programa: &Path,
        trabajo: &Path,
        args: impl IntoIterator<Item = OsString>,
    ) -> std::io::Result<Proceso> {
        let caja = Caja {
            programa,
            lee: None,
            escribe: Some(trabajo),
            puerto: None,
        };
        let lanza = [];
        #[cfg(test)]
        let lanza = super::pruebas::con_interpretes(&lanza, self.interior.politica);
        let mut comando = Command::from(caja.orden_con(&Permisos {
            lanza: &lanza,
            ..Permisos::default()
        })?);
        Proceso::lanzar(comando.args(args))
    }

    /// Une o recorta lo ya bajado con `ffmpeg`, encerrado en la carpeta de `trabajo` y sin red.
    pub(super) async fn montar(
        &self,
        herramientas: &HerramientasVideo,
        trabajo: &Path,
        args: &[OsString],
    ) -> std::result::Result<(), Fallo> {
        let no_arranca = |e: &std::io::Error| {
            Fallo::definitivo(format!(
                "No se pudo usar ffmpeg: {}",
                crate::fallos::causa(e)
            ))
        };
        let siempre = ["-nostdin", "-hide_banner", "-v", "error", "-y"];
        let siempre = siempre.into_iter().chain(["-protocol_whitelist", "file"]);
        let args = siempre.map(OsString::from).chain(args.iter().cloned());
        let mut proceso = self
            .encerrado(&herramientas.ffmpeg, trabajo, args)
            .map_err(|e| no_arranca(&e))?;
        let errores = match proceso.hijo.stderr.take() {
            Some(errores) => ultimas_lineas(errores).await,
            None => String::new(),
        };
        let bien = proceso.esperar().await.map_err(|e| no_arranca(&e))?;
        if bien.success() {
            return Ok(());
        }
        undaload_sistema::diario::anotar("vídeos", &errores);
        let causa = CausaFallo::clasificar_texto(&errores, Some(trabajo));
        Err(if causa.es_de_disco() {
            Fallo::reintentable(causa, causa.mensaje_usuario(Some(trabajo)))
        } else {
            Fallo::definitivo("No se pudo montar el vídeo")
        })
    }
}

/// Saca de la carpeta de trabajo los capítulos, cada uno en su archivo, a una carpeta con el nombre del vídeo.
/// Devuelve dónde queda cada uno y lo que ocupa, por orden; ninguno si no estaba partido.
pub(super) fn entregar_capitulos(trabajo: &Path, entrada: &Entrada) -> Result<Vec<(PathBuf, u64)>> {
    let partido = trabajo.join(CAPITULOS);
    let mut suyos: Vec<PathBuf> = std::fs::read_dir(&partido)
        .into_iter()
        .flatten()
        .flatten()
        // Los nombres los escribe un proceso externo con lo que dice la página.
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.path())
        .filter(|r| !no_es_un_video(&r.extension().unwrap_or_default().to_string_lossy()))
        .collect();
    if suyos.is_empty() {
        return Ok(suyos.into_iter().map(|r| (r, 0)).collect());
    }
    suyos.sort();
    let cuarentena = Cuarentena::nueva(&entrada.carpeta);
    for ruta in &suyos {
        cuarentena.marcar(ruta)?;
    }
    let nombre = entrada
        .nombre_pedido
        .clone()
        .unwrap_or_else(|| nombre_de_obra(&entrada.nombre));
    let nombre = nombres::sin_repetir(&nombre, |n| {
        entrada.carpeta.join(n).symlink_metadata().is_ok()
    });
    let destino = entrada.carpeta.join(nombre);
    crear_carpeta_segura(&destino)?;
    let mut puestos = Vec::with_capacity(suyos.len());
    for ruta in suyos {
        let ocupa = ruta.metadata()?.len();
        let nombre = nombre_de_capitulo(&ruta.file_name().unwrap_or_default().to_string_lossy());
        puestos.push((mover_sin_pisar(&ruta, &destino, &nombre)?, ocupa));
    }
    let _ = std::fs::remove_dir_all(trabajo);
    retirar_trabajo_vacio(&entrada.carpeta);
    Ok(puestos)
}

/// El nombre de archivo de un capítulo. A los que no tienen título, `yt-dlp` les pone uno en inglés.
fn nombre_de_capitulo(suyo: &str) -> String {
    let (antes, extension) = suyo.rsplit_once('.').unwrap_or((suyo, ""));
    let limpio = match antes.split_once(" - ") {
        Some((numero, titulo)) if titulo.contains("Untitled Chapter") => {
            format!("{numero} - Sin título")
        }
        _ => nombre_de_obra(antes),
    };
    sanear_nombre(&format!("{limpio}.{extension}"))
}

impl Entrada {
    /// Lo que consta de un vídeo partido: cada capítulo es una descarga terminada más, con su archivo. Si el
    /// suyo se pierde se vuelve a bajar solo ese trozo.
    pub(super) fn capitulos(&self, puestos: &[(PathBuf, u64)]) -> Vec<Self> {
        let carpeta = |ruta: &Path| ruta.parent().unwrap_or(&self.carpeta).to_path_buf();
        puestos
            .iter()
            .enumerate()
            .map(|(i, (ruta, ocupa))| {
                let trozo = self.plan.as_ref().and_then(|p| p.capitulos.get(i).copied());
                let opciones = Opciones {
                    partir: false,
                    trozo,
                    ..self.opciones.clone()
                };
                let id = if i == 0 {
                    // La que se pidió es el primero.
                    self.id.clone()
                } else {
                    let huella = sha256_bytes(format!("{}\n{i}", self.id).as_bytes());
                    format!("video:{}", &huella[..16])
                };
                let mut suya = Self::nueva(id, &self.url, self.calidad, carpeta(ruta));
                let nombre = ruta
                    .file_stem()
                    .map_or_else(|| self.nombre.clone(), |n| n.to_string_lossy().into_owned());
                suya.nombre_pedido = Some(nombre.clone());
                suya.nombre = nombre;
                suya.plan = self.plan.clone();
                suya.comprobada = opciones.trozo.is_none();
                suya.opciones = opciones;
                suya.ruta_final = Some(ruta.clone());
                suya.estado = EstadoDescarga::Completada;
                suya.tamano = Some(*ocupa);
                suya.progreso = 100.0;
                suya
            })
            .collect()
    }
}

/// Donde deja `yt-dlp` los capítulos sueltos, dentro de la carpeta de trabajo.
pub(super) const CAPITULOS: &str = "capitulos";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_trozo_dice_lo_que_dura_y_como_se_llama() {
        let de = |desde, hasta| Trozo { desde, hasta };
        let total = Some(Duration::from_secs(100));
        assert_eq!(de(10, Some(25)).dura(total), Some(15));
        assert_eq!(de(90, Some(500)).dura(total), Some(10));
        assert_eq!(de(40, None).dura(total), Some(60));
        assert_eq!(de(40, None).dura(None), None);
        assert_eq!(de(30, Some(30)).dura(total), None);
        assert_eq!(de(65, Some(150)).argumentos()[1], "*65-150");
        assert_eq!(de(5, None).argumentos()[1], "*5-inf");
        assert_eq!(apellido(&de(65, Some(150))), " (1.05-2.30)");
        assert_eq!(apellido(&de(3_605, None)), " (desde 1.00.05)");
    }

    #[test]
    fn los_capitulos_salen_a_su_carpeta_y_no_pisan_otra() {
        let base = std::env::temp_dir().join(format!("undaload-capitulos-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let mut entrada = Entrada::nueva(
            "video:ab".into(),
            "https://v.example/1",
            Calidad::P720,
            base.clone(),
        );
        entrada.nombre_pedido = Some("Charla".into());
        let trabajo = entrada.trabajo();
        assert!(
            entregar_capitulos(&trabajo, &entrada)
                .expect("nada")
                .is_empty()
        );
        std::fs::create_dir_all(trabajo.join(CAPITULOS)).expect("carpeta");
        std::fs::create_dir_all(base.join("Charla")).expect("otra");
        for nombre in ["01 - ＜Untitled Chapter 1＞.mp4", "02 - ¿Dos？.mp4"] {
            std::fs::write(trabajo.join(CAPITULOS).join(nombre), "ab").expect("capítulo");
        }
        let puestos = entregar_capitulos(&trabajo, &entrada).expect("se entregan");
        let suya = base.join("Charla-2");
        assert_eq!(puestos[0], (suya.join("01 - Sin título.mp4"), 2));
        assert!(puestos[1].0.is_file() && !trabajo.exists());

        // Cada uno consta como una descarga, y la que se pidió es la primera.
        let mut plan = Plan::nuevo(
            &Ficha::default(),
            Calidad::P720,
            &Opciones::default(),
            false,
        );
        plan.capitulos = vec![
            Trozo {
                desde: 0,
                hasta: Some(8),
            },
            Trozo {
                desde: 8,
                hasta: None,
            },
        ];
        entrada.plan = Some(plan);
        entrada.opciones.partir = true;
        let suyos = entrada.capitulos(&puestos);
        assert_eq!(suyos[0].id, "video:ab");
        assert!(suyos[1].id != suyos[0].id && suyos[1].id.starts_with("video:"));
        assert_eq!(suyos[1].opciones.trozo.expect("trozo").desde, 8);
        assert!(!suyos[1].opciones.partir && suyos[1].carpeta == suya);
        let vuelta = Entrada::desde_json(&suyos[1].a_json()).expect("se guarda");
        assert_eq!(vuelta.ruta_final, suyos[1].ruta_final);
        let _ = std::fs::remove_dir_all(&base);
    }
}
