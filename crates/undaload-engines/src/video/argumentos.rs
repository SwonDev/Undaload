use super::*;

/// Identificador estable de un vídeo con una calidad.
#[must_use]
pub fn id_para(url: &str, calidad: Calidad) -> String {
    id_con(url, calidad, &Opciones::default())
}

/// Como [`id_para`], con lo demás que se haya elegido.
#[must_use]
pub fn id_con(url: &str, calidad: Calidad, opciones: &Opciones) -> String {
    // El salto de línea no cabe en una dirección: dos parejas distintas no dan lo mismo.
    // De qué página salía un manifiesto no lo hace otro.
    let suelto = Manifiesto::leer(url).map(|m| m.url);
    let mut pedido = format!(
        "{}\n{}",
        calidad.clave(),
        crate::credenciales::sin_credenciales(suelto.as_deref().unwrap_or(url.trim()))
    );
    let elegido = opciones.huella();
    if !elegido.is_empty() {
        pedido.push('\n');
        pedido.push_str(&elegido);
    }
    format!("video:{}", &sha256_bytes(pedido.as_bytes())[..16])
}

/// Qué formatos pedir y en qué se guardan. Los elegidos al leer la página van delante; si ya no están, lo
/// más parecido.
fn formatos(calidad: Calidad, ligero: bool, elegidos: Option<&str>, envase: Envase) -> Vec<String> {
    let con = |respaldo: &str| match elegidos {
        Some(elegidos) => format!("{elegidos}/{respaldo}"),
        None => respaldo.to_owned(),
    };
    let fijos = |args: &[&str]| args.iter().map(|a| (*a).to_owned()).collect::<Vec<_>>();
    let alto = match calidad {
        Calidad::Mejor => "res".to_owned(),
        Calidad::Hasta(alto) => format!("res:{alto}"),
        Calidad::SoloAudio | Calidad::Mp3 => {
            // Sin pista suelta se saca de un vídeo, y para eso no hace falta el más grande.
            let mut args = fijos(&["-f", &con("ba[ext=m4a]/ba/b[height<=?720]/b"), "-x"]);
            args.extend(if calidad == Calidad::Mp3 {
                fijos(&[
                    "--audio-format",
                    "mp3",
                    "--audio-quality",
                    &format!("{KBPS_MP3}K"),
                ])
            } else {
                // Tal como está: convertirlo solo le quitaría.
                fijos(&["--audio-format", "best"])
            });
            return args;
        }
    };
    // De fábrica, H.264 y AAC, que abre cualquier reproductor del Mac.
    let orden = if ligero {
        format!("{alto},fps,vcodec:av01,channels:2,+size,+br")
    } else {
        format!("{alto},vcodec:h264,acodec:aac,channels:2")
    };
    let mut args = fijos(&["-f", &con("bv*+ba/b"), "-S", &orden]);
    if envase == Envase::ElQueQuepa {
        args.extend(fijos(&["--merge-output-format", "mp4/mkv"]));
        // En los demás no caben los subtítulos y la carátula.
        args.extend(fijos(&["--remux-video", "webm>mkv/flv>mkv"]));
    } else {
        args.extend(fijos(&["--merge-output-format", "mp4"]));
        args.extend(fijos(&["--remux-video", "webm>mp4/mkv>mp4/flv>mp4"]));
    }
    if envase == Envase::Mp4Hevc {
        // El último es para el que ya viene en un solo MP4, al que no se le hace nada más.
        for paso in ["Merger", "VideoRemuxer", "FixupM3u8", "Metadata"] {
            let etiqueta = format!("{paso}+ffmpeg_o:-tag:v hvc1");
            args.extend(fijos(&["--postprocessor-args", &etiqueta]));
        }
    }
    args
}

/// Argumentos de una descarga, sin rutas ni dirección.
pub(super) fn argumentos_bajar(entrada: &Entrada, limite: Option<u64>) -> Vec<OsString> {
    let (calidad, tope) = (entrada.calidad, entrada.tope);
    let plan = entrada.plan.as_ref();
    let directo = entrada.opciones.directo;
    // Un directo desde el principio, `yt-dlp` solo sabe pararlo bien si va de uno en uno. Y el límite lo aplica a
    // cada trozo: con varios a la vez se lo saltaría.
    let trozos_a_la_vez = if directo.is_some() || limite.is_some() {
        "1"
    } else if entrada.por_tor {
        "2"
    } else {
        TROZOS_A_LA_VEZ
    };
    // `|null` deja un JSON válido cuando falta el dato.
    let antes = format!(
        "before_dl:{LINEA_ANTES}{}{}{}",
        concat!(
            r#"{"pistas":%(requested_formats.:.{format_id,filesize,filesize_approx}|null)j,"#,
            r#""formato":%(format_id|null)j,"bytes":%(filesize|null)j,"#,
            r#""aprox":%(filesize_approx|null)j,"drm":%(_has_drm|null)j,"#,
            r#""directo":%(is_live|null)j,"#,
        ),
        super::entero::ANUNCIO,
        "}",
    );
    let progreso = format!(
        "download:{LINEA_PROGRESO}{}",
        concat!(
            r#"{"f":%(info.format_id|null)j,"b":%(progress.downloaded_bytes|null)j,"#,
            r#""t":%(progress.total_bytes|null)j,"e":%(progress.total_bytes_estimate|null)j,"#,
            r#""v":%(progress.speed|null)j}"#
        )
    );
    let mut argumentos: Vec<OsString> = [
        "--no-playlist",
        "--newline",
        "--color",
        "no_color",
        "--progress",
        "--progress-delta",
        "0.5",
        "--progress-template",
        &progreso,
        "--progress-template",
        &format!("postprocess:{LINEA_PROCESO}%(progress.status|null)j"),
        "--print",
        &antes,
        "--print",
        &format!("after_move:{LINEA_TERMINADO}%(filepath)j"),
        "--no-simulate",
        "--no-mtime",
        // Si falta un trozo es mejor fallar que dar por bueno un vídeo con saltos.
        "--abort-on-unavailable-fragments",
        "--concurrent-fragments",
        trozos_a_la_vez,
        "--socket-timeout",
        if entrada.por_tor { "60" } else { "20" },
        // Al que pide calma se le vuelve a pedir cada vez más tarde, y no diez veces seguidas.
        "--retry-sleep",
        "http:exp=0.5:8",
        "--retry-sleep",
        "fragment:exp=0.5:8",
        "--trim-filenames",
        "180",
        "-o",
        "%(title).150B [%(id)s].%(ext)s",
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    let elegidos = plan.and_then(|p| p.formatos.as_deref());
    // Con tope no se baja el elegido, sino lo que quepa en él.
    let envase = plan
        .filter(|_| tope.is_none())
        .map(|p| p.envase)
        .unwrap_or_default();
    argumentos.extend(
        formatos(calidad, entrada.opciones.ligero, elegidos, envase)
            .into_iter()
            .chain(
                plan.map(|p| p.argumentos(calidad, entrada.opciones.trozo.is_some()))
                    .unwrap_or_default(),
            )
            .chain(entrada.opciones.trozo.iter().flat_map(Trozo::argumentos))
            .map(OsString::from),
    );
    if directo.is_some_and(|d| d.desde_el_principio) {
        argumentos.push("--live-from-start".into());
    }
    if entrada.opciones.partir {
        argumentos.extend(
            [
                "--split-chapters",
                "-o",
                "chapter:%(section_number)02d - %(section_title).120B.%(ext)s",
            ]
            .map(OsString::from),
        );
    }
    if let Some(tope) = tope {
        // El último `-f` manda: lo que anuncie que no pasa del tope y, si no hay, hasta 720p.
        argumentos.push("-f".into());
        argumentos.push(
            format!(
                "bv*[filesize_approx<?{tope}]+ba/b[filesize_approx<?{tope}]/bv*[height<=?720]+ba/b"
            )
            .into(),
        );
    }
    if let Some(limite) = limite {
        argumentos.push("--limit-rate".into());
        argumentos.push(limite.to_string().into());
    }
    argumentos
}

pub(super) fn con_prefijo(prefijo: &str, ruta: &Path) -> OsString {
    let mut texto = OsString::from(prefijo);
    texto.push(ruta);
    texto
}

/// JSON que sigue a un prefijo propio, si la línea lo lleva.
pub(super) fn con_datos(linea: &str, prefijo: &str) -> Option<Value> {
    serde_json::from_str(linea.strip_prefix(prefijo)?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn con_un_limite_puesto_los_trozos_van_de_uno_en_uno() {
        let lleva = |limite, que: &str| {
            let entrada = Entrada::nueva(
                "video:1".into(),
                "https://v.example/1",
                Calidad::default(),
                PathBuf::new(),
            );
            argumentos_bajar(&entrada, limite)
                .windows(2)
                .find(|par| par[0] == que)
                .map(|par| par[1].to_string_lossy().into_owned())
        };
        assert_eq!(
            lleva(None, "--concurrent-fragments").as_deref(),
            Some(TROZOS_A_LA_VEZ)
        );
        assert_eq!(lleva(Some(9), "--limit-rate").as_deref(), Some("9"));
        assert_eq!(
            lleva(Some(9), "--concurrent-fragments").as_deref(),
            Some("1")
        );
    }

    #[test]
    fn con_tope_se_pide_lo_que_cabe_y_se_corta_lo_que_se_pasa() {
        let tiene_formato = |tope| {
            let entrada = Entrada {
                tope,
                ..Entrada::nueva(
                    "video:1".into(),
                    "https://v.example/1",
                    Calidad::default(),
                    PathBuf::new(),
                )
            };
            let args = argumentos_bajar(&entrada, None);
            let formatos: Vec<_> = args
                .windows(2)
                .filter(|par| par[0] == "-f")
                .map(|par| par[1].to_string_lossy().into_owned())
                .collect();
            formatos.last().cloned().unwrap_or_default()
        };
        assert_eq!(tiene_formato(None), "bv*+ba/b");
        let con_tope = tiene_formato(Some(1000));
        assert!(con_tope.contains("filesize_approx<?1000"), "{con_tope}");
        assert!(con_tope.ends_with("bv*[height<=?720]+ba/b"), "{con_tope}");

        let mut avance = Avance::default();
        avance.anotar(&json!({"f": "1", "b": 900}));
        assert!(revisar_tope(&avance, Some(1000)).is_ok());
        assert!(revisar_tope(&avance, None).is_ok());
        // Sin tamaño anunciado, cuenta lo que ya ha llegado.
        avance.anotar(&json!({"f": "1", "b": 1001}));
        assert_eq!(
            revisar_tope(&avance, Some(1000)).unwrap_err().texto,
            FALLO_TOPE
        );
    }

    fn como_texto(entrada: &Entrada) -> Vec<String> {
        argumentos_bajar(entrada, None)
            .into_iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    fn valor<'a>(args: &'a [String], de: &str) -> Option<&'a str> {
        let i = args.iter().rposition(|a| a == de)?;
        args.get(i + 1).map(String::as_str)
    }

    #[test]
    fn se_pide_lo_elegido_y_a_falta_de_eso_lo_mas_parecido() {
        let mut entrada = Entrada::nueva(
            "video:1".into(),
            "https://v.example/1",
            Calidad::P720,
            PathBuf::new(),
        );
        entrada.plan = Some(Plan {
            formatos: Some("298+140".into()),
            subtitulos: vec![Subtitulo {
                codigo: "es".into(),
                origen: Origen::Automaticos,
            }],
            envase: Envase::ElQueQuepa,
            faltan: Vec::new(),
            adornos: true,
            sin_patrocinios: true,
            patrocinios_fallidos: false,
            peso: None,
            capitulos: Vec::new(),
        });
        let args = como_texto(&entrada);
        assert_eq!(
            valor(&args, "--sponsorblock-remove"),
            Some("sponsor,selfpromo,interaction")
        );
        assert!(args.iter().any(|a| a == "--embed-subs"));
        assert_eq!(valor(&args, "-f"), Some("298+140/bv*+ba/b"));
        assert_eq!(valor(&args, "--merge-output-format"), Some("mp4/mkv"));
        assert_eq!(valor(&args, "--sub-langs"), Some("es"));
        assert_eq!(valor(&args, "--concurrent-fragments"), Some("4"));
        assert!(args.iter().any(|a| a == "--embed-metadata"));
        assert!(valor(&args, "-S").is_some_and(|s| s.starts_with("res:720,vcodec:h264")));

        // Lo que abre el Mac va a un MP4, y el HEVC, con su etiqueta. Si no se puede, como los demás.
        entrada.plan.as_mut().expect("plan").envase = Envase::Mp4Hevc;
        let args = como_texto(&entrada);
        assert_eq!(valor(&args, "--merge-output-format"), Some("mp4"));
        assert!(args.iter().any(|a| a == "Merger+ffmpeg_o:-tag:v hvc1"));
        let plan = entrada.plan.as_mut().expect("plan");
        assert_eq!(Plan::desde_json(&plan.a_json()).as_ref(), Some(&*plan));
        assert!(plan.quitar(&Culpa::Remate) && plan.adornos);
        assert_eq!(plan.envase, Envase::ElQueQuepa);

        entrada.calidad = Calidad::Mp3;
        let args = como_texto(&entrada);
        assert_eq!(valor(&args, "--audio-format"), Some("mp3"));
        assert_eq!(valor(&args, "--sub-langs"), None, "en un MP3 no caben");
        entrada.calidad = Calidad::SoloAudio;
        assert_eq!(valor(&como_texto(&entrada), "--audio-format"), Some("best"));
    }

    #[test]
    fn un_trozo_unos_capitulos_y_un_directo_se_piden_como_toca() {
        let mut entrada = Entrada::nueva(
            "video:1".into(),
            "https://v.example/1",
            Calidad::P720,
            PathBuf::new(),
        );
        let ficha = Ficha {
            subtitulos: vec![Subtitulo {
                codigo: "es".into(),
                origen: Origen::Autor,
            }],
            idiomas: vec!["es".into()],
            ..Ficha::default()
        };
        entrada.opciones.trozo = Some(Trozo {
            desde: 10,
            hasta: Some(25),
        });
        entrada.plan = Some(Plan::nuevo(&ficha, Calidad::P720, &entrada.opciones, true));
        let args = como_texto(&entrada);
        assert_eq!(valor(&args, "--download-sections"), Some("*10-25"));
        // Los subtítulos se recortan aparte.
        assert!(args.iter().any(|a| a == "--write-subs"));
        assert!(!args.iter().any(|a| a == "--embed-subs"));
        assert_eq!(valor(&args, "--sponsorblock-remove"), None);

        entrada.opciones = Opciones {
            partir: true,
            ..Opciones::default()
        };
        assert!(como_texto(&entrada).iter().any(|a| a == "--split-chapters"));

        entrada.opciones = Opciones {
            directo: Some(Directo {
                desde_el_principio: true,
                cuando: 1,
            }),
            ..Opciones::default()
        };
        let args = como_texto(&entrada);
        assert!(args.iter().any(|a| a == "--live-from-start"));
        assert_eq!(valor(&args, "--concurrent-fragments"), Some("1"));
    }
}
