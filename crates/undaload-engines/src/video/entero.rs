//! Lo que se baja por trozos se mide al acabar: `yt-dlp` los pega uno detrás de otro y da por bueno lo que salga,
//! aunque el servidor haya mandado de más, de menos o cifrado con otra clave.

use super::*;

/// Lo que se añade a `before_dl` para saber de qué listas sale cada pista.
pub(super) const ANUNCIO: &str = concat!(
    r#""una":%(.{protocol,url,format_index})j,"trozos":%(fragments.:.duration|null)j,"#,
    r#""varias":%(requested_formats.:.{protocol,url,format_index}|null)j,"#,
    r#""suyos":%(requested_formats.:.fragments.:.duration|null)j"#
);
/// Lo que puede sobrar o faltar sin que pase nada: las listas redondean lo que dura cada trozo.
const HOLGURA: f64 = 0.1;
/// Anuncios que `yt-dlp` se salta: la lista dura más que el vídeo.
const SALTADOS: [&str; 3] = ["#ANVATO-SEGMENT-INFO", "#UPLYNK-SEGMENT", "#EXT-X-GAP"];
pub(super) const SIN_COMPROBAR: &str = "No se ha podido comprobar que el vídeo esté entero";
pub(super) const DANADO: &str = "El vídeo ha llegado dañado o a medias";
pub(super) const CAMBIA: &str =
    "Este vídeo cambia de formato a mitad y no se puede guardar en un solo archivo";

/// Lo que se va a bajar por trozos.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct PorTrozos {
    /// Las listas HLS que dicen lo que dura.
    listas: Vec<String>,
    /// Lo que suman los trozos que da DASH, y lo que mide el mayor: el último puede quedarse corto.
    suman: Option<(f64, f64)>,
}

impl PorTrozos {
    pub(super) fn anunciado(datos: &Value) -> Option<Self> {
        let varias = datos["varias"].as_array().filter(|v| !v.is_empty());
        let (pistas, trozos) = match varias {
            Some(varias) => (varias.iter().collect::<Vec<_>>(), &datos["suyos"]),
            None => (vec![&datos["una"]], &datos["trozos"]),
        };
        let son = |de: &str| {
            pistas
                .iter()
                .all(|p| p["protocol"].as_str().is_some_and(|p| p.starts_with(de)))
        };
        if son("m3u8") {
            // De una lista con varios vídeos seguidos solo se baja uno.
            let entera = pistas.iter().all(|p| p["format_index"].is_null());
            let listas = pistas.iter().filter(|_| entera);
            return Some(Self {
                listas: listas
                    .filter_map(|p| p["url"].as_str().map(str::to_owned))
                    .collect(),
                suman: None,
            });
        }
        if !son("http_dash_segments") {
            return None;
        }
        let trozos: Vec<f64> = trozos
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_f64)
            .collect();
        let suma = trozos.iter().sum::<f64>() / pistas.len() as f64;
        let mayor = trozos.iter().copied().fold(0.0, f64::max);
        Some(Self {
            listas: Vec::new(),
            suman: (suma > 0.0).then_some((suma, mayor)),
        })
    }
}

/// Lo que dura una lista, si es de trozos, está entera y se baja toda.
fn dura(texto: &str) -> Option<f64> {
    if !texto.contains("#EXT-X-ENDLIST") || SALTADOS.iter().any(|s| texto.contains(s)) {
        return None;
    }
    let suma = texto
        .lines()
        .filter_map(|l| l.trim().strip_prefix("#EXTINF:"))
        .map(|l| l.split(',').next().unwrap_or(l).trim().parse::<f64>())
        .sum::<std::result::Result<f64, _>>()
        .ok()?;
    (suma.is_finite() && suma > 0.0).then_some(suma)
}

/// Lo que duran entre todas las partes de un DASH. Nada si es una sola, sigue en marcha o alguna no lo dice.
fn duran_sus_partes(texto: &str) -> Option<f64> {
    if texto.contains("type=\"dynamic\"") {
        return None;
    }
    let partes: Vec<f64> = texto
        .split("<Period")
        .skip(1)
        .filter(|p| p.starts_with(|c: char| c.is_whitespace() || c == '>'))
        .map(|p| {
            let suya = p.split('>').next()?.split("duration=\"").nth(1)?;
            segundos(suya.split('"').next()?)
        })
        .collect::<Option<_>>()?;
    (partes.len() > 1).then(|| partes.iter().sum())
}

/// `PT1H2M3.5S`, en segundos.
fn segundos(dicho: &str) -> Option<f64> {
    let mut resto = dicho.strip_prefix("PT")?;
    let mut suma = 0.0;
    for (letra, cada) in [('H', 3_600.0), ('M', 60.0), ('S', 1.0)] {
        if let Some((cuantos, sigue)) = resto.split_once(letra) {
            suma += cuantos.parse::<f64>().ok().filter(|n| n.is_finite())? * cada;
            resto = sigue;
        }
    }
    resto.is_empty().then_some(suma)
}

/// «Duration: 00:01:02.50, start…», en segundos.
fn dura_segun_ffmpeg(dicho: &str) -> Option<f64> {
    let suyo = dicho.split("Duration: ").nth(1)?.split(',').next()?;
    suyo.trim().split(':').try_fold(0.0, |suma, parte| {
        let parte = parte.parse::<f64>().ok().filter(|n| n.is_finite())?;
        Some(suma * 60.0 + parte)
    })
}

/// ¿Mide lo que tenía que medir?
fn cuadra(mide: f64, espera: f64, holgura: f64) -> bool {
    let holgura = espera.mul_add(HOLGURA, holgura + 0.5);
    (mide - espera).abs() <= holgura
}

/// Cómo ha salido el archivo, mirado con `ffprobe`.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Medido {
    /// No se ha podido mirar: no se acusa a nadie.
    NoSeSabe,
    /// Dentro no hay nada que se pueda ver ni oír.
    NoSeLee,
    Dura(f64),
}

impl Videos {
    /// Comprueba que lo que ha salido de unir los trozos está entero. Si no, dice si merece otra vez con `ffmpeg`, que
    /// sigue la lista en vez de pegar lo que llegue. `antes` es lo que midió la primera vez, si esta es la segunda.
    pub(super) async fn comprobar_entero(
        &self,
        ruta: &Path,
        trozos: &PorTrozos,
        entrada: &Entrada,
        trabajo: &Path,
        herramientas: &HerramientasVideo,
        antes: Option<Duration>,
    ) -> std::result::Result<(), Fallo> {
        let medido = match self.medir(ruta, trabajo, herramientas).await {
            Medido::NoSeSabe => self.medir_con_ffmpeg(ruta, trabajo, herramientas).await,
            medido => medido,
        };
        let mide = match medido {
            // Darlo por bueno sin mirarlo es dar por bueno uno cortado. Con herramientas nuevas se vuelve a intentar.
            Medido::NoSeSabe => {
                return Err(Fallo {
                    rotura: true,
                    ..Fallo::definitivo(SIN_COMPROBAR)
                });
            }
            Medido::NoSeLee => None,
            Medido::Dura(mide) => Some(mide),
        };
        // Sin los anuncios de quien lo hizo dura menos, y está bien.
        let recortado = entrada.plan.as_ref().is_some_and(|p| p.sin_patrocinios);
        let espera = match trozos.suman {
            _ if recortado || mide.is_none() => None,
            Some(suman) => Some(suman),
            None => self.lo_que_duran(trozos, entrada).await.map(|d| (d, 0.0)),
        };
        let bien = mide.is_some_and(|mide| {
            espera.is_none_or(|(espera, holgura)| cuadra(mide, espera, holgura))
        });
        // Con la imagen y el sonido de otro formato en cada parte, `yt-dlp` elige una, y esa sí cuadra.
        if bien
            && let Some(mide) = mide
            && let Some(todas) = self.lo_que_duran_sus_partes(entrada).await
            && mide < todas
            && !cuadra(mide, todas, 0.0)
        {
            return Err(Fallo::definitivo(CAMBIA));
        }
        let Some(antes) = antes else {
            return match bien {
                true => Ok(()),
                false if trozos.listas.is_empty() => Err(Fallo::definitivo(DANADO)),
                false => Err(Fallo {
                    con_ffmpeg: Some(Duration::from_secs_f64(mide.unwrap_or_default())),
                    ..Fallo::definitivo(DANADO)
                }),
            };
        };
        // Si las dos maneras dan lo mismo y se ve entero, la que se equivoca es la lista.
        let igual = mide.is_some_and(|mide| cuadra(mide, antes.as_secs_f64(), 0.0));
        if !bien && !igual {
            return Err(Fallo::definitivo(DANADO));
        }
        self.se_ve_entero(ruta, trabajo, herramientas)
            .await
            .map_err(|()| Fallo::definitivo(if antes.is_zero() { CAMBIA } else { DANADO }))
    }

    /// Solo de un `.mpd` suelto: los de las webs que conoce `yt-dlp` no se vuelven a pedir.
    async fn lo_que_duran_sus_partes(&self, entrada: &Entrada) -> Option<f64> {
        let suelto = Manifiesto::leer(&entrada.url).filter(|m| !m.es_hls())?;
        let (texto, _) = self
            .leer_lista(&suelto.url, suelto.pagina.as_deref())
            .await
            .ok()?;
        duran_sus_partes(&texto)
    }

    /// Lo que dura la más larga de sus listas. Nada si alguna no se deja leer o no lo dice.
    async fn lo_que_duran(&self, trozos: &PorTrozos, entrada: &Entrada) -> Option<f64> {
        let pagina = Manifiesto::leer(&entrada.url).and_then(|m| m.pagina);
        let mut mayor: Option<f64> = None;
        for lista in &trozos.listas {
            let (texto, _) = self.leer_lista(lista, pagina.as_deref()).await.ok()?;
            mayor = Some(dura(&texto)?.max(mayor.unwrap_or_default()));
        }
        mayor
    }

    /// Lo que dice `ffprobe` del archivo. Si no lo dice, por qué.
    async fn preguntar(
        &self,
        ruta: &Path,
        trabajo: &Path,
        herramientas: &HerramientasVideo,
    ) -> std::result::Result<Value, Medido> {
        let args = [
            "-v",
            "error",
            "-of",
            "json",
            "-show_entries",
            "format=duration:stream=codec_type,duration:stream_disposition=attached_pic",
        ]
        .map(OsString::from);
        let Ok(mut proceso) = self.encerrado(
            &herramientas.ffprobe,
            trabajo,
            args.into_iter().chain([ruta.into()]),
        ) else {
            return Err(Medido::NoSeSabe);
        };
        let mut dice = String::new();
        if let Some(salida) = proceso.hijo.stdout.take()
            && salida
                .take(64 * 1024)
                .read_to_string(&mut dice)
                .await
                .is_err()
        {
            return Err(Medido::NoSeSabe);
        }
        match proceso.esperar().await {
            Ok(codigo) if codigo.success() => {}
            // Lo ha abierto y no lo entiende. Si no es eso lo que ha pasado, no se sabe.
            Ok(codigo) if codigo.code() == Some(1) => return Err(Medido::NoSeLee),
            _ => return Err(Medido::NoSeSabe),
        }
        serde_json::from_str(&dice).map_err(|_| Medido::NoSeSabe)
    }

    async fn medir(&self, ruta: &Path, trabajo: &Path, herramientas: &HerramientasVideo) -> Medido {
        let dice = match self.preguntar(ruta, trabajo, herramientas).await {
            Ok(dice) => dice,
            Err(medido) => return medido,
        };
        let tiene = |v: &Value| {
            v.as_array().is_some_and(|v| {
                v.iter()
                    .any(|p| matches!(p["codec_type"].as_str(), Some("video" | "audio")))
            })
        };
        if !tiene(&dice["streams"]) {
            return Medido::NoSeLee;
        }
        dice["format"]["duration"]
            .as_str()
            .and_then(|d| d.parse().ok())
            .filter(|d: &f64| d.is_finite() && *d >= 0.0)
            .map_or(Medido::NoSeSabe, Medido::Dura)
    }

    /// Lo que dice `ffmpeg` al abrirlo, si `ffprobe` no contesta. Sin nada que hacer con él, lo cuenta y se va con un error.
    async fn medir_con_ffmpeg(
        &self,
        ruta: &Path,
        trabajo: &Path,
        herramientas: &HerramientasVideo,
    ) -> Medido {
        let mut args: Vec<OsString> = ["-nostdin", "-hide_banner", "-protocol_whitelist", "file"]
            .map(OsString::from)
            .to_vec();
        args.extend(["-i".into(), ruta.into()]);
        let Ok(mut proceso) = self.encerrado(&herramientas.ffmpeg, trabajo, args) else {
            return Medido::NoSeSabe;
        };
        let dicho = match proceso.hijo.stderr.take() {
            Some(dicho) => ultimas_lineas(dicho).await,
            None => String::new(),
        };
        let _ = proceso.esperar().await;
        dura_segun_ffmpeg(&dicho).map_or(Medido::NoSeSabe, Medido::Dura)
    }

    /// ¿Llegan la imagen y el sonido hasta `dura`, y se ven enteros? El archivo dura lo que la más larga de sus pistas, y
    /// así no se nota que a la otra le falta un pedazo.
    pub(super) async fn llegan_al_final(
        &self,
        ruta: &Path,
        dura: f64,
        trabajo: &Path,
        herramientas: &HerramientasVideo,
    ) -> bool {
        let dice = match self.preguntar(ruta, trabajo, herramientas).await {
            Ok(dice) => dice,
            // Lo que dura lo mide luego `ffmpeg`; aquí queda ver que no se rompe por el camino.
            Err(Medido::NoSeSabe) => Value::Null,
            Err(_) => return false,
        };
        let suyas = dice["streams"].as_array().into_iter().flatten();
        let llegan = suyas
            .filter(|p| {
                matches!(p["codec_type"].as_str(), Some("video" | "audio"))
                    && p["disposition"]["attached_pic"].as_u64() != Some(1)
            })
            // Un MKV no dice lo que dura cada una.
            .filter_map(|p| p["duration"].as_str()?.parse::<f64>().ok())
            .all(|mide| cuadra(mide, dura, 0.0));
        llegan && self.se_ve_entero(ruta, trabajo, herramientas).await.is_ok()
    }

    /// Lo pasa entero sin guardarlo. Tarda, y por eso solo se hace con lo que ya ha dado problemas.
    async fn se_ve_entero(
        &self,
        ruta: &Path,
        trabajo: &Path,
        herramientas: &HerramientasVideo,
    ) -> std::result::Result<(), ()> {
        let mut args: Vec<OsString> = ["-nostdin", "-hide_banner", "-v", "error"]
            .map(OsString::from)
            .to_vec();
        args.extend(["-protocol_whitelist", "file", "-i"].map(OsString::from));
        args.push(ruta.into());
        args.extend(["-map", "0:v?", "-map", "0:a?", "-f", "null", "-"].map(OsString::from));
        let Ok(mut proceso) = self.encerrado(&herramientas.ffmpeg, trabajo, args) else {
            return Err(());
        };
        let errores = match proceso.hijo.stderr.take() {
            Some(errores) => ultimas_lineas(errores).await,
            None => String::new(),
        };
        let bien = proceso.esperar().await.is_ok_and(|c| c.success());
        if bien && errores.trim().is_empty() {
            return Ok(());
        }
        undaload_sistema::diario::anotar("vídeos", &errores);
        Err(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_sabe_de_que_listas_sale_y_lo_que_suman_sus_trozos() {
        let una = json!({"una": {"protocol": "m3u8_native", "url": "https://v.example/l.m3u8"}, "trozos": [], "varias": [], "suyos": []});
        assert_eq!(
            PorTrozos::anunciado(&una).expect("va por trozos").listas,
            ["https://v.example/l.m3u8"]
        );
        let dash = json!({"una": {"protocol": "http_dash_segments+http_dash_segments"}, "trozos": [],
            "varias": [{"protocol": "http_dash_segments"}, {"protocol": "http_dash_segments"}], "suyos": [2.0, 2.0, 2.0, 2.0]});
        let dash = PorTrozos::anunciado(&dash).expect("va por trozos");
        assert_eq!(dash.suman, Some((4.0, 2.0)));
        // Los de YouTube no dicen lo que dura cada uno, y un archivo suelto no va por trozos.
        let youtube = json!({"una": {"protocol": "http_dash_segments"}, "trozos": []});
        assert_eq!(PorTrozos::anunciado(&youtube).expect("va").suman, None);
        for suelto in [
            json!({"una": {"protocol": "https"}}),
            json!({"formato": "v"}),
        ] {
            assert_eq!(PorTrozos::anunciado(&suelto), None);
        }
    }

    #[test]
    fn lo_que_dura_una_lista_se_suma_si_se_baja_toda() {
        let lista = "#EXTM3U\n#EXTINF:2.0,\na.ts\n#EXTINF:1.5,Título\nb.ts\n#EXT-X-ENDLIST\n";
        assert_eq!(dura(lista), Some(3.5));
        for otra in [
            lista.replace("#EXT-X-ENDLIST", ""),
            lista.replace("a.ts", "#UPLYNK-SEGMENT:1,ad\na.ts"),
            lista.replace("2.0", "nada"),
            "#EXTM3U\n#EXT-X-ENDLIST".to_owned(),
        ] {
            assert_eq!(dura(&otra), None, "{otra}");
        }
    }

    #[test]
    fn ffmpeg_tambien_dice_lo_que_dura() {
        let dice = "Input #0, mov, from 'v.mp4':\n  Duration: 01:02:03.50, start: 0.000000, bitrate: 97 kb/s\n";
        assert_eq!(dura_segun_ffmpeg(dice), Some(3_723.5));
        for nada in ["", "  Duration: N/A, start: 0", "moov atom not found"] {
            assert_eq!(dura_segun_ffmpeg(nada), None, "{nada}");
        }
    }

    #[test]
    fn de_un_dash_se_suma_lo_que_duran_sus_partes() {
        let dos = r#"<MPD type="static" mediaPresentationDuration="PT10S"><Period id="0" start="PT0S" duration="PT1M4.5S"><AdaptationSet/></Period>
            <Period start="PT6S" duration="PT1H"></Period></MPD>"#;
        assert_eq!(duran_sus_partes(dos), Some(3_664.5));
        for otra in [
            dos.replace("static", "dynamic"),
            dos.replace(r#" duration="PT1H""#, ""),
            dos.replace("PT1H", "P1D"),
            r#"<MPD><Period duration="PT4S"></Period></MPD>"#.to_owned(),
        ] {
            assert_eq!(duran_sus_partes(&otra), None, "{otra}");
        }
    }

    #[test]
    fn se_perdona_el_redondeo_y_no_lo_que_falta_ni_lo_que_sobra() {
        for (mide, espera, holgura, bien) in [
            (8.0, 8.0, 0.0, true),
            (3_610.0, 3_600.0, 0.0, true),
            // Trozos de 9,6 segundos que la lista redondea a 10.
            (960.0, 1_000.0, 0.0, true),
            // El último de DASH, casi vacío.
            (18.2, 24.0, 6.0, true),
            (32.0, 8.0, 0.0, false),
            (6.1, 8.0, 0.0, false),
            (1_800.0, 3_600.0, 6.0, false),
        ] {
            assert_eq!(cuadra(mide, espera, holgura), bien, "{mide} de {espera}");
        }
    }
}
