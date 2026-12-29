use super::*;
use crate::componentes::ArtefactoOficial;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};

pub(super) mod saltos;

/// Líneas reales de `yt-dlp` 2026.12.12 bajando dos pistas y uniéndolas.
const DOS_PISTAS: &str = r#"CZA {"pistas":[{"format_id": "v", "filesize": 19791637}, {"format_id": "a", "filesize": 323763}],"formato":"v+a","bytes":null,"aprox":null,"drm":null,"directo":null}
CZP {"f":"v","b":1024,"t":19791637,"e":null,"v":null}
CZP {"f":"v","b":12581888,"t":19791637,"e":null,"v":9362527.927762777}
CZP {"f":"v","b":19791637,"t":19791637,"e":null,"v":9327538.172776472}
CZP {"f":"a","b":1024,"t":323763,"e":null,"v":null}
CZP {"f":"a","b":323763,"t":323763,"e":null,"v":8931599.881294396}"#;

#[test]
fn el_nombre_elegido_se_recuerda_y_se_queda_con_la_extension_que_salga() {
    let base = std::env::temp_dir().join(format!("undaload-video-nom-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let entrada = Entrada::desde_json(&json!({
        "id": "video:ab", "url": "https://a.example/v", "calidad": Calidad::Mejor.clave(),
        "nombre": "Mi clip", "nombre_pedido": "Mi clip", "carpeta": base, "estado": "en_cola",
    }))
    .expect("se lee");
    let vuelta = Entrada::desde_json(&entrada.a_json()).expect("vuelve");
    assert_eq!(vuelta.nombre_pedido.as_deref(), Some("Mi clip"));
    std::fs::create_dir_all(&base).expect("base");
    std::fs::write(base.join("Mi clip.webm"), "de antes").expect("otro");
    let trabajo = vuelta.trabajo();
    let listo = trabajo.join("listo");
    std::fs::create_dir_all(&listo).expect("listo");
    let bajado = listo.join("Un título larguísimo [ab].webm");
    std::fs::write(&bajado, "vídeo").expect("bajado");
    let (ruta, _) = entregar(&bajado, &trabajo, &vuelta).expect("se entrega");
    assert_eq!(ruta, base.join("Mi clip-2.webm"), "no pisa el que había");
    assert_eq!(
        std::fs::read_to_string(base.join("Mi clip.webm")).expect("leer"),
        "de antes"
    );
    let _ = std::fs::remove_dir_all(&base);
}

/// Lo que se promete al añadirlo es lo que queda, en la fila y en el disco. El código va por dentro.
#[test]
fn ni_el_codigo_ni_los_signos_raros_llegan_al_nombre() {
    let base = std::env::temp_dir().join(format!("undaload-video-cod-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let leer = |nombre: &str, estado: &str| {
        Entrada::desde_json(&json!({
            "id": "video:ab", "url": "https://www.youtube.com/watch?v=SkVqJ1SGeL0",
            "calidad": Calidad::Mejor.clave(), "nombre": nombre, "carpeta": base, "estado": estado,
        }))
        .expect("se lee")
    };
    let raro = "Caminandes 3： Llamigos [SkVqJ1SGeL0].mp4";
    // Uno ya bajado, que se apuntó con el nombre de su archivo.
    assert_eq!(leer(raro, "completada").nombre, "Caminandes 3 - Llamigos");
    // Unos corchetes que no son el código son del título.
    assert_eq!(
        leer("Clip [en directo].mp4", "completada").nombre,
        "Clip [en directo].mp4"
    );

    let entrada = leer("Caminandes 3: Llamigos", "en_cola");
    let trabajo = entrada.trabajo();
    std::fs::create_dir_all(trabajo.join("listo")).expect("listo");
    let bajado = trabajo.join("listo").join(raro);
    std::fs::write(&bajado, "vídeo").expect("bajado");
    let (ruta, _) = entregar(&bajado, &trabajo, &entrada).expect("se entrega");
    assert_eq!(ruta, base.join("Caminandes 3 - Llamigos.mp4"));
    let _ = std::fs::remove_dir_all(&base);
}

/// CVE-2025-6435, CVE-2025-6426 y CVE-2025-4086: ni un atajo, ni un programa, ni un nombre partido en dos líneas para que
/// no se vea en qué acaba. Lo que llega no se puede ejecutar y lleva su marca.
#[test]
fn lo_que_no_es_un_video_no_llega_como_si_lo_fuera() {
    use std::os::unix::fs::PermissionsExt as _;
    let base = std::env::temp_dir().join(format!("undaload-video-otro-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("carpeta");
    let mut entrada = Entrada::nueva(
        "video:ab".to_owned(),
        "https://v.example/1",
        Calidad::Mejor,
        base.clone(),
    );
    entrada.nombre = "Faro.webloc\n\u{202e}4pm.command\u{2028}".to_owned();
    let dejar = |nombre: &str| {
        let trabajo = entrada.trabajo();
        std::fs::create_dir_all(trabajo.join("listo")).expect("listo");
        let bajado = trabajo.join("listo").join(nombre);
        std::fs::write(&bajado, "#!/bin/sh\n").expect("bajado");
        std::fs::set_permissions(&bajado, std::fs::Permissions::from_mode(0o755)).expect("modo");
        entregar(&bajado, &trabajo, &entrada)
    };
    for no in [
        "a.webloc",
        "a.URL",
        "a.command",
        "a.terminal",
        "a.pkg",
        "a.html",
        "a.svg",
    ] {
        assert!(dejar(no).is_err(), "{no}");
        let hay = std::fs::read_dir(&base).expect("carpeta").flatten();
        let visibles = hay.filter(|e| !e.file_name().to_string_lossy().starts_with('.'));
        assert_eq!(visibles.count(), 0, "{no}");
        let _ = std::fs::remove_dir_all(entrada.trabajo());
    }
    let (ruta, _) = dejar("a.mp4").expect("es un vídeo");
    let nombre = ruta.file_name().expect("nombre").to_string_lossy();
    assert!(nombre.ends_with(".mp4"), "{nombre}");
    assert!(
        !nombre.contains(|c: char| c.is_control() || matches!(c, '\u{202e}' | '\u{2028}')),
        "{nombre:?}"
    );
    let modo = ruta.metadata().expect("está").permissions().mode();
    assert_eq!(modo & 0o111, 0, "no se ejecuta");
    assert!(crate::biblioteca::marcado(&ruta), "lleva su marca");
    let _ = std::fs::remove_dir_all(&base);
}

/// CVE-2024-2613: lo que escribe un programa no ocupa memoria sin fin, aunque no acabe nunca la línea.
#[tokio::test]
async fn una_queja_sin_fin_no_llena_la_memoria() {
    let sin_fin = tokio::io::repeat(b'x').take(64 << 20);
    let dicho = ultimas_lineas(sin_fin).await;
    assert!(dicho.len() <= LINEAS_ERROR * 64 * 1024, "{}", dicho.len());
    let normal = ultimas_lineas(&b"uno\ndos\n"[..]).await;
    assert_eq!(normal, "uno\ndos\n");
}

/// CVE-2025-6514 y CVE-2025-68144: la dirección es un dato, y nunca una opción del programa que la abre.
#[test]
fn una_direccion_no_se_toma_por_una_opcion() {
    for mala in [
        "--exec=touch /tmp/x",
        "-o/tmp/x",
        "https://v.example/$(id);x",
        "https://v.example/v.m3u8 --exec x",
    ] {
        let mut orden = Command::new("yt-dlp");
        con_direccion(&mut orden, mala);
        let args: Vec<_> = orden
            .as_std()
            .get_args()
            .map(|a| a.to_string_lossy())
            .collect();
        assert_eq!(args[args.len() - 2], "--", "{args:?}");
        assert!(
            args[..args.len() - 2].iter().all(|a| !a.contains("exec")),
            "{args:?}"
        );
    }
}

#[test]
fn el_avance_suma_las_dos_pistas() {
    let mut avance = Avance::default();
    let mut vistos = Vec::new();
    for linea in DOS_PISTAS.lines() {
        if let Some(datos) = con_datos(linea, LINEA_ANTES) {
            avance = Avance::anunciar(&datos);
        } else if let Some(datos) = con_datos(linea, LINEA_PROGRESO) {
            avance.anotar(&datos);
        }
        assert_eq!(avance.total(), Some(20_115_400));
        vistos.push(avance.bajado());
    }
    assert_eq!(
        vistos,
        [0, 1024, 12_581_888, 19_791_637, 19_792_661, 20_115_400]
    );
}

#[test]
fn al_retomar_en_el_audio_el_video_cuenta_entero() {
    // Con el vídeo ya bajado, `yt-dlp` no vuelve a decir nada de él.
    let mut lineas = DOS_PISTAS.lines();
    let anuncio = con_datos(lineas.next().expect("anuncio"), LINEA_ANTES).expect("json");
    let mut avance = Avance::anunciar(&anuncio);
    avance.anotar(&con_datos(lineas.nth(3).expect("audio"), LINEA_PROGRESO).expect("json"));
    assert_eq!(avance.bajado(), 19_791_637 + 1024);
}

#[test]
fn sin_tamanos_exactos_vale_la_estimacion() {
    let mut avance = Avance::anunciar(
        &json!({"pistas": null, "formato": "hls", "bytes": null, "aprox": 1000.7}),
    );
    assert_eq!(avance.total(), Some(1000));
    avance.anotar(&json!({"f": "hls", "b": 300, "t": null, "e": 1200.2, "v": 10.5}));
    assert_eq!((avance.bajado(), avance.total()), (300, Some(1200)));
}

/// Con cada código que puede contestar una web, lo que se dice al bajar y si sigue solo. Una prueba por código.
mod cada_codigo {
    use super::*;

    /// Como lo escribe `yt-dlp`, con las palabras del código.
    fn responde(codigo: u16, palabras: &str, dice: &str, sigue: bool) {
        let suyo = format!("HTTP Error {codigo}: {palabras}");
        for linea in [
            format!(
                "ERROR: [x] 1: Unable to download webpage: {suyo} (caused by <HTTPError {codigo}: {palabras}>)"
            ),
            format!("ERROR: unable to download video data: {suyo}"),
        ] {
            let fallo = explicar(&linea);
            assert_eq!(fallo.texto, dice, "{linea}");
            assert_eq!(
                fallo.causa,
                sigue.then_some(CausaFallo::Servidor),
                "{linea}"
            );
            assert_eq!(crate::salud::sigue_sola(&fallo.texto), sigue, "{linea}");
            // Pedido en el momento, no se promete que siga.
            let ahora = fallo.para_ahora();
            assert!(!crate::salud::sigue_sola(&ahora), "{ahora}");
            assert!(!crate::salud::sin_conexion(&ahora), "{ahora}");
        }
    }

    macro_rules! codigos {
        ($($prueba:ident: $codigo:literal, $palabras:literal, $dice:literal, $sigue:literal;)*) => {$(
            #[test]
            fn $prueba() {
                responde($codigo, $palabras, $dice, $sigue);
            }
        )*};
    }

    codigos! {
        el_400: 400, "Bad Request", "La página ha contestado con un error 400", false;
        el_401: 401, "Unauthorized", "Esa página pide entrar con una cuenta", false;
        el_403: 403, "Forbidden", "La página no deja descargar este vídeo (error 403)", false;
        el_404: 404, "Not Found", "Ya no existe: se ha borrado", false;
        el_408: 408, "Request Timeout", "El servidor falla ahora (error 408); seguirá sola en cuanto pueda.", true;
        el_410: 410, "Gone", "Ya no existe: se ha borrado", false;
        el_429: 429, "Too Many Requests", "El servidor pide ir más despacio; seguirá sola dentro de un rato.", true;
        el_451: 451, "Unavailable For Legal Reasons", "Su web no puede darlo por motivos legales", false;
        el_500: 500, "Internal Server Error", "El servidor falla ahora (error 500); seguirá sola en cuanto pueda.", true;
        el_501: 501, "Not Implemented", "La página ha contestado con un error 501", false;
        el_502: 502, "Bad Gateway", "El servidor falla ahora (error 502); seguirá sola en cuanto pueda.", true;
        el_503: 503, "Service Unavailable", "El servidor falla ahora (error 503); seguirá sola en cuanto pueda.", true;
        el_504: 504, "Gateway Timeout", "El servidor falla ahora (error 504); seguirá sola en cuanto pueda.", true;
        el_522: 522, "Connection Timed Out", "El servidor falla ahora (error 522); seguirá sola en cuanto pueda.", true;
    }
}

fn ficha_de(datos: &Value) -> Ficha {
    match leer_contenido(datos, "https://v.example/1", &["es".to_owned()]) {
        Ok(Contenido::Video(ficha)) => ficha,
        otro => panic!("se esperaba una ficha: {otro:?}"),
    }
}

#[test]
fn la_ficha_trae_lo_que_hay_de_verdad() {
    let ficha = ficha_de(&json!({
        "_type": "video", "title": "Un\nvídeo", "channel": "Blender", "duration": 634.5,
        "thumbnail": "https://i.example/1.jpg", "webpage_url": "https://v.example/1",
        "language": "en", "chapters": [{"title": "Uno", "start_time": 0, "end_time": 8.5},
                     {"title": "Dos", "start_time": 8.5}],
        "subtitles": {"es": [{"ext": "vtt", "url": "https://v.example/es"}]},
        "formats": [
            {"format_id": "s", "height": 180, "width": 320, "vcodec": "none", "acodec": "none"},
            {"format_id": "a", "vcodec": "none", "acodec": "mp4a.40.2"},
            {"format_id": "1", "height": 1080, "width": 1920, "vcodec": "avc1"},
            {"format_id": "2", "height": 1080, "width": 1920, "vcodec": "vp9"},
            {"format_id": "3", "height": 1280, "width": 720, "vcodec": "avc1", "acodec": "mp4a"},
        ],
    }));
    assert_eq!(ficha.titulo, "Un vídeo");
    assert_eq!(ficha.autor.as_deref(), Some("Blender"));
    assert_eq!(ficha.duracion, Some(Duration::from_millis(634_500)));
    assert_eq!((ficha.capitulos.len(), ficha.subtitulos.len()), (2, 1));
    assert_eq!(ficha.emision, None);
    // La mejor ya es 1080p: ofrecer las dos sería lo mismo dos veces.
    assert_eq!(
        ficha.calidades(),
        [
            Calidad::Mejor,
            Calidad::P720,
            Calidad::SoloAudio,
            Calidad::Mp3
        ]
    );

    let podcast = ficha_de(
        &json!({"title": "x", "formats": [{"format_id": "a", "vcodec": "none", "acodec": "mp3"}]}),
    );
    assert_eq!(podcast.calidades(), [Calidad::SoloAudio, Calidad::Mp3]);
    let directo = ficha_de(&json!({"title": "x", "is_live": true, "formats": []}));
    assert!(directo.emision.is_some());
}

#[test]
fn con_drm_no_hay_ficha() {
    let datos = json!({
        "title": "x", "_has_drm": true, "formats": [{"height": 720, "vcodec": "avc1"}],
    });
    let fallo = leer_contenido(&datos, "https://v.example/1", &[]).expect_err("DRM");
    assert!(fallo.texto.contains("DRM") && !fallo.rotura);
}

/// `yt-dlp` de mentira: imita sus líneas, sus archivos a medias y su respuesta a las señales.
/// Cada proceso deja su límite de velocidad en `arranques`.
const YTDLP: &str = r#"#!/bin/sh
for a in "$@"; do
  case "$a" in
    --version) echo VERSION; exit 0;;
    home:*) home="${a#home:}";;
    temp:*) temp="${a#temp:}";;
    -J|-j) analiza=1;;
    --load-info-json) ficha=1;;
    --write-subs) subtitulos=1;;
    --embed-thumbnail) adornos=1;;
    m3u8:ffmpeg) sigue_la_lista=1;;
    --keep-fragments) guarda_los_trozos=1;;
    --check-formats) las_mira=1;;
  esac
  [ "$previo" = "--limit-rate" ] && limite="$a"
  [ "$previo" = "--load-info-json" ] && leida="$a"
  [ "$previo" = "--cookies" ] && galletas="$a"
  previo="$a"; url="$a"
done
if [ -n "$leida" ]; then
  read -r linea < "$leida" || :
  url="${linea##*\"webpage_url\":\"}"; url="${url%%\"*}"
fi
[ "$PATH" = "/usr/bin:/bin" ] || { echo "ERROR: entorno sucio" >&2; exit 1; }
[ -z "$CARGO_MANIFEST_DIR" ] || { echo "ERROR: entorno sucio" >&2; exit 1; }
if [ -n "$galletas" ]; then
  echo "$url" >> "$HOME/con-cuenta"
  while read -r linea; do case "$linea" in *vale*) dentro=1;; esac; done < "$galletas"
  # La web renueva la sesión al usarla.
  [ -n "$dentro" ] && printf '#HttpOnly_127.0.0.1\tFALSE\t/\tTRUE\t0\tsid\tvale-otra\n' > "$galletas"
fi
pide=""
case "$url" in */con-cuenta|*/con-cuenta/lento) [ -n "$dentro" ] || pide=1;; */al-bajar) [ -n "$dentro$analiza" ] || pide=1;; esac
[ -z "$pide" ] || { echo "ERROR: [v] 1: You need to log in to watch this. Use --cookies" >&2; exit 1; }
case "$url" in */sin-datos/*)
  echo "$url" >> "$HOME/lecturas"
  if [ -f "$HOME/otra-vez" ] && [ -f "$HOME/ya-leida" ]; then :; else
    echo x > "$HOME/ya-leida"; echo "ERROR: [Ejemplo] 1: Unable to extract hash; please report this issue" >&2; exit 1
  fi;;
esac
if [ -n "$analiza" ]; then
  case "$url" in
    */a-trozos/partes|*/a-trozos/codecs)
      echo '{"webpage_url":"'"$url"'","title":"Mi vídeo","formats":[{"format_id":"v","height":720,"vcodec":"avc1","protocol":"http_dash_segments","fragments":[{"path":"i"},{"path":"1","duration":4},{"path":"j"},{"path":"2","duration":4}]}]}';;
    */drm) echo '{"title":"x","_has_drm":true,"formats":[{"height":720,"vcodec":"avc1"}]}';;
    */privado) echo "ERROR: [v] 1: Private video" >&2; exit 1;;
    */ver/*) echo "$url" >> "$HOME/leidas-para-ver"
      while read -r linea; do echo "$linea"; done < "$HOME/ver.json";;
    */lista) n=0; while [ "$n" -lt 120 ]; do n=$((n+1))
      echo "{\"_type\":\"url\",\"url\":\"https://v.example/$n\",\"title\":\"V$n\",\"playlist_id\":\"PL1\",\"playlist_title\":\"Curso\",\"playlist_count\":120}"
      done;;
    */vacia) ;;
    */subtitulado|*/subtitulado/*) echo '{"webpage_url":"'"$url"'","title":"Mi vídeo","formats":[{"format_id":"v","height":720,"vcodec":"avc1"}],"subtitles":{"es":[{"ext":"vtt"}],"en":[{"ext":"vtt"}]}}';;
    */emision) if [ -f "$HOME/emitido" ]; then echo '{"webpage_url":"'"$url"'","title":"Charla","formats":[{"format_id":"v","height":720,"vcodec":"avc1"}]}'
      else echo '{"webpage_url":"'"$url"'","title":"Charla","is_live":true,"live_status":"is_live","formats":[{"format_id":"v","height":720,"vcodec":"avc1","acodec":"mp4a"}]}'; fi;;
    */directo) echo '{"title":"x","is_live":true,"formats":[]}';;
    *) echo '{"webpage_url":"'"$url"'","title":"Mi vídeo","formats":[{"height":720,"vcodec":"avc1"}]}';;
  esac
  exit 0
fi
echo "limite=$limite" >> "$HOME/arranques"
case "$url" in */emision) if [ ! -f "$HOME/emitido" ]; then
  /bin/mkdir -p "$home" "$temp"
  [ -f "$HOME/sin-nada" ] || echo grabado > "$temp/Charla [1].mp4.part"
  echo 'CZA {"formato":"v","directo":true}'
  trap 'echo "ERROR: ffmpeg exited with code 255" >&2; exit 1' INT TERM
  while [ ! -f "$HOME/se-corta" ]; do /bin/sleep 0.1; done
  echo "ERROR: ffmpeg exited with code 1" >&2; exit 1
fi;; esac
echo "ficha=$ficha subtitulos=$subtitulos adornos=$adornos" >> "$HOME/pedidos"
# Los subtítulos se bajan antes de anunciar el vídeo.
[ -n "$subtitulos" ] && echo 'CZP {"f":null,"b":9000,"t":9000}'
if [ -n "$subtitulos" ] && [ -f "$HOME/sin-subtitulos" ]; then
  echo "ERROR: Unable to download video subtitles for 'es': HTTP Error 429: Too Many Requests" >&2; exit 1
fi
if [ -n "$adornos" ] && [ -f "$HOME/sin-adornos" ]; then
  echo "ERROR: Postprocessing: Conversion failed!" >&2; exit 1
fi
/bin/mkdir -p "$home" "$temp"
parte="$temp/v.mp4.part"
echo 'CZA {"pistas":[{"format_id":"v","filesize":1000},{"format_id":"a","filesize":100}]}'
case "$url" in */a-trozos/*)
  que="${url##*/}"; lista='{"protocol":"m3u8_native","url":"'"$url"'"}'
  [ "$que$las_mira" = sin-pista ] && { echo "ERROR: unable to download video data: HTTP Error 404: Not Found" >&2; exit 1; }
  [ "$que$sigue_la_lista" = mapas ] && { echo "ERROR: Initialization fragment found after media fragments, unable to download" >&2; exit 1; }
  if [ "$que" = partes ]; then
    echo 'CZA {"formato":"v","una":{"protocol":"http_dash_segments"},"trozos":[4,4]}'
    [ -n "$guarda_los_trozos" ] && for n in 1 2 3 4; do echo "$n" > "$temp/v.mp4.part-Frag$n"; done
    que=periodos
  elif [ "$que" = codecs ]; then
    echo 'CZA {"pistas":[{"format_id":"otra"},{"format_id":"v"}],"varias":[{"protocol":"http_dash_segments"}],"suyos":[4,4,4]}'
  elif [ "$que" = periodos ]; then echo 'CZA {"varias":[{"protocol":"http_dash_segments"}],"suyos":[2,2,2,2]}'
  else echo 'CZA {"una":'"$lista"',"varias":[]}'; fi
  case "$que$sigue_la_lista" in repetidos1|mapas1) que=enteros;; esac
  echo "$que" > "$home/v.mp4"; echo "CZT \"$home/v.mp4\""; exit 0;;
esac
trap 'exit 130' INT TERM
n=0; [ -f "$parte" ] && read -r n < "$parte"
while [ "$n" -lt 10 ]; do
  n=$((n+1)); echo "$n" > "$parte"
  echo "CZP {\"f\":\"v\",\"b\":${n}00,\"t\":1000,\"v\":500.5}"
  # La de la cuenta se corta a medias: que no le dé tiempo a acabar ni con el Mac cargado.
  case "$url" in */con-cuenta/lento) /bin/sleep 3;; */lento) /bin/sleep 0.2;; esac
done
echo 'CZP {"f":"a","b":100,"t":100,"v":500}'
echo 'CZU "started"'
echo contenido > "$home/Mi vídeo [1].mp4"
/bin/rm -f "$parte"
echo "CZT \"$home/Mi vídeo [1].mp4\""
"#;

/// Al montar, su último argumento es el archivo que hace. Al pasarlo entero, se queja de lo que está cortado.
const FFMPEG: &str = r#"#!/bin/sh
lee=""; for a in "$@"; do [ "$s" = -i ] && lee="$a"; s="$a"; done
if [ -n "$lee" ] && [ "$s" = "$lee" ]; then
  read -r que < "$lee"; [ "$que" = sin-ffprobe ] && echo "  Duration: 00:00:08.00, start: 0.0" >&2; exit 1
fi
case "$s" in
  /*) echo montado > "$s";;
  -) read -r que < "$lee"; [ "$que" = cortados ] && echo "Invalid level prefix" >&2; exit 0;;
  *) echo ffmpeg version 9;;
esac
"#;

/// Mide según lo que ponga en el archivo.
const FFPROBE: &str = r#"#!/bin/sh
for a in "$@"; do s="$a"; done
[ -f "$s" ] || { echo ffprobe version 9; exit 0; }
read -r que < "$s"
case "$que" in
  basura) echo "moov atom not found" >&2; echo '{}'; exit 1;;
  sin-ffprobe|sin-nadie) exit 9;;
  repetidos) dura=32.0;;
  cortados) dura=6.1;;
  periodos|redondos) dura=4.0;;
  *) dura=8.0;;
esac
echo '{"streams":[{"codec_type":"video"}],"format":{"duration":"'"$dura"'"}}'
"#;

/// Los programas de mentira son guiones: además de lo de siempre, necesitan su intérprete.
pub(super) fn con_interpretes<'a>(lanza: &[&'a Path], politica: PoliticaRed) -> Vec<&'a Path> {
    let mut lanza = lanza.to_vec();
    if politica == PoliticaRed::PRUEBAS_LOCAL {
        lanza.extend(
            [
                "/bin/sh",
                "/bin/bash",
                "/bin/mkdir",
                "/bin/sleep",
                "/bin/rm",
            ]
            .map(Path::new),
        );
    }
    lanza
}

struct Banco {
    dir: PathBuf,
    componentes: GestorComponentes,
}

impl Banco {
    fn nuevo(etiqueta: &str) -> Self {
        // Con un espacio, como «Application Support».
        let dir =
            std::env::temp_dir().join(format!("undaload video {etiqueta} {}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Descargas")).expect("carpeta");
        let mut componentes = GestorComponentes::nuevo(dir.join("datos")).sin_mirar_versiones();
        let version = crate::componentes::artefacto_ytdlp_oficial();
        let version = version.url.rsplit('/').nth(1).expect("versión").to_owned();
        for (componente, nombre, guion) in [
            (
                Componente::Extractor,
                "yt-dlp_macos",
                YTDLP.replace("VERSION", &version),
            ),
            (
                Componente::Javascript,
                "deno",
                "#!/bin/sh\necho deno 2\n".to_owned(),
            ),
            (Componente::Conversor, "ffmpeg", FFMPEG.to_owned()),
            (Componente::Medidor, "ffprobe", FFPROBE.to_owned()),
        ] {
            let origen = dir.join("origen").join(nombre);
            std::fs::create_dir_all(&origen).expect("origen");
            std::fs::write(origen.join(nombre), guion).expect("guion");
            let zip = dir.join(format!("{nombre}.zip"));
            let hecho = std::process::Command::new("/usr/bin/ditto")
                .args(["-c", "-k"])
                .arg(&origen)
                .arg(&zip)
                .status()
                .expect("ditto");
            assert!(hecho.success());
            let datos = std::fs::read(&zip).expect("zip");
            componentes = componentes.con_artefacto(
                componente,
                ArtefactoOficial {
                    nombre: format!("{nombre}.zip"),
                    bytes: datos.len() as u64,
                    sha256: crate::hash::hexadecimal(&Sha256::digest(&datos)),
                    url: servir(datos),
                    licencia: String::new(),
                    verificar_firma_pkg: false,
                },
            );
        }
        Self { dir, componentes }
    }

    fn videos(&self) -> Videos {
        Videos::con_politica(
            &self.dir.join("video"),
            self.componentes.clone(),
            None,
            PoliticaRed::PRUEBAS_LOCAL,
            Duration::from_millis(300),
        )
    }

    fn descargas(&self) -> PathBuf {
        self.dir.join("Descargas")
    }

    fn arranques(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.join("video/inicio/arranques"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

impl Drop for Banco {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Sirve siempre el mismo archivo.
fn servir(datos: Vec<u8>) -> String {
    let escucha = std::net::TcpListener::bind("127.0.0.1:0").expect("puerto");
    let direccion = escucha.local_addr().expect("dirección");
    std::thread::spawn(move || {
        for conexion in escucha.incoming() {
            let Ok(mut conexion) = conexion else { return };
            let _ = conexion.read(&mut [0; 4096]);
            let cabecera = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                datos.len()
            );
            let _ = conexion.write_all(cabecera.as_bytes());
            let _ = conexion.write_all(&datos);
        }
    });
    format!("http://{direccion}/a.zip")
}

/// Una web de mentira que da vídeos: qué hay en cada camino, si deja pedirlo por trozos, y lo que se le ha pedido.
struct WebDeVideos {
    donde: String,
    pedido: Pedido,
}

/// Cada camino que se ha pedido, y con qué rango.
type Pedido = Arc<Mutex<Vec<(String, Option<String>)>>>;

/// Lo que contesta.
enum Da {
    PorTrozos(Vec<u8>),
    DeCorrido(Vec<u8>),
    Lleva(String),
    No(u16),
}

impl WebDeVideos {
    fn nueva(da: impl Fn(&str) -> Da + Send + Sync + 'static) -> Self {
        let escucha = std::net::TcpListener::bind("127.0.0.1:0").expect("puerto");
        let donde = format!("http://{}", escucha.local_addr().expect("dirección"));
        let pedido = Pedido::default();
        let (apunta, da) = (pedido.clone(), Arc::new(da));
        std::thread::spawn(move || {
            for conexion in escucha.incoming() {
                let Ok(conexion) = conexion else { return };
                let (apunta, da) = (apunta.clone(), da.clone());
                std::thread::spawn(move || Self::contestar(conexion, &apunta, &*da));
            }
        });
        Self { donde, pedido }
    }

    fn contestar(
        mut conexion: std::net::TcpStream,
        apunta: &Mutex<Vec<(String, Option<String>)>>,
        da: &(dyn Fn(&str) -> Da + Send + Sync),
    ) {
        let (mut leido, mut trozo) = (Vec::new(), [0; 4096]);
        while !leido.windows(4).any(|v| v == b"\r\n\r\n") {
            match conexion.read(&mut trozo) {
                Ok(n) if n > 0 => leido.extend_from_slice(&trozo[..n]),
                _ => return,
            }
        }
        let texto = String::from_utf8_lossy(&leido).into_owned();
        let camino = texto.split(' ').nth(1).unwrap_or_default().to_owned();
        let rango = texto.lines().find_map(|l| {
            let (nombre, valor) = l.split_once(':')?;
            nombre
                .eq_ignore_ascii_case("range")
                .then(|| valor.trim().to_owned())
        });
        bloquear(apunta).push((camino.clone(), rango.clone()));
        let (cabecera, cuerpo) = match da(&camino) {
            Da::No(estado) => (format!("{estado} No\r\n"), Vec::new()),
            Da::Lleva(a) => (format!("302 Found\r\nLocation: {a}\r\n"), Vec::new()),
            Da::DeCorrido(datos) => ("200 OK\r\n".to_owned(), datos),
            Da::PorTrozos(datos) => {
                let total = datos.len() as u64;
                match rango.and_then(|r| crate::emision::parsear_rango(&r, total)) {
                    Some((desde, hasta)) => (
                        format!(
                            "206 Partial Content\r\nContent-Range: bytes {desde}-{}/{total}\r\n",
                            hasta - 1
                        ),
                        datos[desde as usize..hasta as usize].to_vec(),
                    ),
                    None => ("200 OK\r\n".to_owned(), datos),
                }
            }
        };
        let cabecera = format!(
            "HTTP/1.1 {cabecera}Content-Length: {}\r\nConnection: close\r\n\r\n",
            cuerpo.len()
        );
        let _ = conexion.write_all(cabecera.as_bytes());
        let _ = conexion.write_all(&cuerpo);
    }

    fn rangos_de(&self, camino: &str) -> Vec<String> {
        bloquear(&self.pedido)
            .iter()
            .filter(|(c, _)| c == camino)
            .map(|(_, r)| r.clone().unwrap_or_else(|| "entero".to_owned()))
            .collect()
    }
}

fn algo(mide: usize) -> Vec<u8> {
    (0..mide)
        .map(|n| (n % 251) as u8 ^ (n >> 12) as u8)
        .collect()
}

impl Banco {
    /// Lo que contará `yt-dlp` de una publicación.
    fn dira(&self, ficha: &Value) {
        let casa = self.dir.join("video/inicio");
        std::fs::create_dir_all(&casa).expect("su carpeta");
        std::fs::write(casa.join("ver.json"), format!("{ficha}\n")).expect("la ficha");
    }

    fn lecturas(&self) -> usize {
        let hay = std::fs::read_to_string(self.dir.join("video/inicio/leidas-para-ver"));
        hay.unwrap_or_default().lines().count()
    }
}

/// Un reproductor que pide a la emisora de este Mac.
struct Reproduce {
    emisor: crate::emision::Emisor,
    emision: crate::emision::Emision,
}

impl Reproduce {
    async fn nuevo(servida: &Servida) -> Self {
        let emisor = crate::emision::Emisor::default();
        let fuente = crate::emision::Fuente::de_una_web(servida);
        let emision = emisor.emitir(fuente, || {}).await.expect("se sirve");
        Self { emisor, emision }
    }

    async fn lee(&self, desde: usize, cuantos: usize) -> Vec<u8> {
        let _sigue = &self.emisor;
        let r = reqwest::Client::new()
            .get(self.emision.url())
            .header("Range", format!("bytes={desde}-{}", desde + cuantos - 1))
            .send()
            .await
            .expect("contesta");
        assert_eq!(r.status().as_u16(), 206);
        r.bytes().await.expect("llega entero").to_vec()
    }

    /// Lo que hay con otro nombre en su misma dirección.
    async fn parte(&self, nombre: &str) -> Vec<u8> {
        let (base, _) = self.emision.url().rsplit_once('/').expect("nombre");
        let r = reqwest::get(format!("{base}/{nombre}"))
            .await
            .expect("contesta");
        assert_eq!(r.status().as_u16(), 200, "{nombre}");
        r.bytes().await.expect("llega entero").to_vec()
    }
}

fn de_un_archivo(url: &str) -> Value {
    json!({
        "title": "Paseo", "duration": 600.5, "format_id": "18", "ext": "mp4", "protocol": "https", "url": url,
        "http_headers": {"User-Agent": "uno", "Range": "bytes=9-9"}, "formats": [{"format_id": "18"}],
    })
}

/// Antes solo se podía ir a lo que ya había llegado, y si el resultado no lo decía, ni se sabía cuánto duraba. El
/// reproductor lee primero el índice, que puede ir al final, y después el sitio al que se salta.
#[tokio::test]
async fn de_una_web_se_ve_cualquier_punto_sin_traer_lo_de_antes() {
    let banco = Banco::nuevo("ver-rangos");
    let datos = algo(30_000_000);
    let suyo = datos.clone();
    let web = WebDeVideos::nueva(move |camino| match camino {
        "/lleva" => Da::Lleva("/v.mp4".to_owned()),
        "/v.mp4" => Da::PorTrozos(suyo.clone()),
        _ => Da::No(404),
    });
    banco.dira(&de_un_archivo(&format!("{}/lleva", web.donde)));
    let videos = banco.videos();
    let visto = videos.ver("http://127.0.0.1:9/ver/1").await.expect("se ve");
    assert!(visto.a_cualquier_segundo() && !visto.es_lista());
    assert_eq!(visto.dura(), Some(600.5));
    let (imagen, sonido) = visto.servida().expect("de su web");
    assert!(sonido.is_none());
    let r = Reproduce::nuevo(imagen).await;
    for (desde, cuantos) in [
        (0, 1_000),
        (29_999_000, 1_000),
        (20_000_000, 500_000),
        (4_000_000, 70_000),
    ] {
        assert!(
            r.lee(desde, cuantos).await == datos[desde..desde + cuantos],
            "{desde}"
        );
    }
    assert_eq!(banco.lecturas(), 1, "la página se lee una vez");
    let rangos = web.rangos_de("/v.mp4");
    assert!(
        rangos.iter().any(|r| r.starts_with("bytes=20000000-")),
        "{rangos:?}"
    );
    assert!(
        !rangos.iter().any(|r| r == "entero" || r == "bytes=9-9"),
        "{rangos:?}"
    );
    assert_eq!(web.rangos_de("/lleva").len(), 1, "el salto no se repite");
}

#[tokio::test]
async fn con_el_sonido_aparte_se_sirven_los_dos() {
    let banco = Banco::nuevo("ver-aparte");
    let (imagen, sonido) = (algo(400_000), algo(90_000));
    let (i, s) = (imagen.clone(), sonido.clone());
    let web = WebDeVideos::nueva(move |camino| match camino {
        "/i" => Da::PorTrozos(i.clone()),
        "/s" => Da::PorTrozos(s.clone()),
        _ => Da::No(404),
    });
    let mut ficha = de_un_archivo("x");
    ficha["requested_formats"] = json!([
        {"ext": "mp4", "protocol": "https", "url": format!("{}/i", web.donde)},
        {"ext": "m4a", "protocol": "https", "url": format!("{}/s", web.donde)},
    ]);
    banco.dira(&ficha);
    let visto = banco
        .videos()
        .ver("http://127.0.0.1:9/ver/1")
        .await
        .expect("se ve");
    let (i, s) = visto.servida().expect("de su web");
    assert!(Reproduce::nuevo(i).await.lee(300_000, 5_000).await == imagen[300_000..305_000]);
    let s = Reproduce::nuevo(s.expect("aparte")).await;
    assert!(s.lee(80_000, 5_000).await == sonido[80_000..85_000]);
}

#[tokio::test]
async fn si_la_direccion_caduca_a_mitad_se_pide_otra_y_se_sigue_por_el_mismo_byte() {
    let banco = Banco::nuevo("ver-caduca");
    let datos = algo(12_000_000);
    let caducada = Arc::new(AtomicBool::new(false));
    let (suyo, ya) = (datos.clone(), caducada.clone());
    let web = WebDeVideos::nueva(move |camino| match camino {
        "/v?clave=1" if ya.load(Ordering::SeqCst) => Da::No(403),
        "/v?clave=1" | "/v?clave=2" => Da::PorTrozos(suyo.clone()),
        _ => Da::No(404),
    });
    banco.dira(&de_un_archivo(&format!("{}/v?clave=1", web.donde)));
    let visto = banco
        .videos()
        .ver("http://127.0.0.1:9/ver/1")
        .await
        .expect("se ve");
    let r = Reproduce::nuevo(visto.servida().expect("de su web").0).await;
    assert!(r.lee(0, 9_000).await == datos[..9_000]);
    banco.dira(&de_un_archivo(&format!("{}/v?clave=2", web.donde)));
    caducada.store(true, Ordering::SeqCst);
    assert!(r.lee(8_000_000, 9_000).await == datos[8_000_000..8_009_000]);
    assert!(r.lee(1_000_000, 9_000).await == datos[1_000_000..1_009_000]);
    assert_eq!(banco.lecturas(), 2, "una vez más, y no por cada salto");
}

#[tokio::test]
async fn una_lista_se_sirve_entera_con_sus_trozos() {
    let banco = Banco::nuevo("ver-lista");
    let datos = algo(50_000);
    let suyo = datos.clone();
    let web = WebDeVideos::nueva(move |camino| {
        match camino {
        "/l/v.m3u8" => Da::DeCorrido(
            b"#EXTM3U\n#EXT-X-TARGETDURATION:6\n#EXT-X-MAP:URI=\"../d.mp4\",BYTERANGE=\"1000@0\"\n#EXTINF:6,\n#EXT-X-BYTERANGE:30000@1000\n../d.mp4\n#EXTINF:4,\nsuelto.m4s\n#EXT-X-ENDLIST\n"
                .to_vec(),
        ),
        "/d.mp4" => Da::PorTrozos(suyo.clone()),
        "/l/suelto.m4s" => Da::DeCorrido(b"suelto".to_vec()),
        _ => Da::No(404),
    }
    });
    let mut ficha = de_un_archivo(&format!("{}/l/v.m3u8", web.donde));
    ficha["protocol"] = "m3u8_native".into();
    ficha["duration"] = Value::Null;
    banco.dira(&ficha);
    let videos = banco.videos();
    let visto = videos.ver("http://127.0.0.1:9/ver/1").await.expect("se ve");
    assert!(visto.a_cualquier_segundo() && visto.es_lista());
    assert_eq!(
        visto.dura(),
        Some(10.0),
        "si su página no lo dice, lo dice la lista"
    );
    let r = Reproduce::nuevo(visto.servida().expect("de su web").0).await;
    let lista = String::from_utf8(r.parte("lista.m3u8").await).expect("texto");
    assert!(
        !lista.contains("127.0.0.1") && lista.contains("#EXTINF:4,\nt3.m4s\n"),
        "{lista}"
    );
    assert!(r.parte("t1.mp4").await == datos[..1_000]);
    assert!(r.parte("t2.m4s").await == datos[1_000..31_000]);
    assert_eq!(r.parte("t3.m4s").await, b"suelto");
    // La misma, pegada suelta.
    let suelta = videos.ver(&format!("{}/l/v.m3u8", web.donde)).await;
    assert_eq!(suelta.expect("se ve").dura(), Some(10.0));
    assert_eq!(
        banco.lecturas(),
        1,
        "de una lista suelta no hay página que leer"
    );
}

/// Sin rangos no se puede saltar: sigue por el camino de siempre, que no deja de ver nada. Y un salto no lleva a la red
/// de casa.
#[tokio::test]
async fn lo_que_no_se_deja_pedir_por_trozos_va_por_el_camino_de_siempre() {
    let banco = Banco::nuevo("ver-corrido");
    let web = WebDeVideos::nueva(move |camino| match camino {
        "/corrido" => Da::DeCorrido(algo(5_000)),
        "/a-casa" => Da::Lleva("http://10.0.0.1/v.mp4".to_owned()),
        _ => Da::No(404),
    });
    let videos = banco.videos();
    let herramientas = videos.preparar().await.expect("programas");
    for camino in ["/corrido", "/a-casa"] {
        let mut ficha = de_un_archivo(&format!("{}{camino}", web.donde));
        banco.dira(&ficha);
        let url = "http://127.0.0.1:9/ver/1";
        let directa = videos
            .por_donde_se_quiera(&herramientas, &mut ficha, url, None)
            .await;
        assert!(directa.expect("se admite").is_none(), "{camino}");
        assert!(
            !super::ver::se_puede_por_tramos(&ficha),
            "leerlo otra vez hasta ahí no gana nada"
        );
    }
    let de_lista = json!({"duration": 60, "protocol": "m3u8_native"});
    assert!(super::ver::se_puede_por_tramos(&de_lista));
    let viva = json!({"duration": 60, "protocol": "m3u8_native", "is_live": true});
    assert!(!super::ver::se_puede_por_tramos(&viva));
    // Lo protegido no se ve de ninguna forma.
    let mut ficha = de_un_archivo("https://v.example/v");
    ficha["_has_drm"] = true.into();
    let no = videos.por_donde_se_quiera(&herramientas, &mut ficha, "https://v.example", None);
    assert!(no.await.is_err_and(|f| f.texto.contains("DRM")));
}

async fn esperar(
    videos: &Videos,
    id: &str,
    que: &str,
    cumple: impl Fn(&Transferencia) -> bool,
) -> Transferencia {
    for _ in 0..2_400 {
        if let Some(t) = videos
            .transferencias()
            .into_iter()
            .find(|t| t.infohash == id && cumple(t))
        {
            return t;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!(
        "no llegó a «{que}»: {:?} {:?}",
        videos.fallo(id),
        videos.transferencias()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn baja_entrega_en_cuarentena_y_no_deja_restos() {
    let banco = Banco::nuevo("entero");
    let videos = banco.videos();
    // Un archivo con el mismo nombre no se pisa.
    std::fs::write(banco.descargas().join("Mi vídeo.mp4"), "de antes").expect("previo");
    let id = videos
        .agregar("http://127.0.0.1/v", None, Calidad::P720, banco.descargas())
        .expect("agregar");
    assert_eq!(
        videos
            .agregar("http://127.0.0.1/v", None, Calidad::P720, banco.descargas())
            .expect("repetida"),
        id
    );
    let t = esperar(&videos, &id, "completada", |t| {
        t.estado == EstadoDescarga::Completada
    })
    .await;
    assert_eq!(t.motor, EngineKind::Video);
    assert_eq!(t.nombre, "Mi vídeo-2");
    let ruta = t.ruta.expect("ruta");
    assert_eq!(
        std::fs::read_to_string(&ruta).expect("archivo"),
        "contenido\n"
    );
    let marca = std::process::Command::new("xattr")
        .args(["-p", "com.apple.quarantine"])
        .arg(&ruta)
        .output()
        .expect("xattr");
    assert!(marca.status.success(), "lleva la marca de cuarentena");
    assert!(!banco.descargas().join(CARPETA_TRABAJO).exists());
    assert_eq!(videos.transferencias().len(), 1);
}

/// `yt-dlp` pega los trozos y lo da por bueno: se mide, y si no cuadra con su lista lo une `ffmpeg`. Lo que tampoco
/// así sale entero no se entrega.
#[tokio::test(flavor = "multi_thread")]
async fn lo_que_llega_por_trozos_se_mide_antes_de_darlo_por_bueno() {
    let banco = Banco::nuevo("a trozos");
    let videos = banco.videos();
    let lista = "#EXTM3U\n#EXTINF:4.0,\n0.ts\n#EXTINF:4.0,\n1.ts\n#EXT-X-ENDLIST\n";
    let servidor = servir(lista.into());
    let servidor = servidor.trim_end_matches("a.zip");
    for (que, veces, fallo) in [
        ("enteros", 1, None),
        // El servidor manda el archivo entero en cada trozo.
        ("repetidos", 2, None),
        // Cambia de cabecera a mitad.
        ("mapas", 2, None),
        // La pista que tocaba no está: se elige otra que sí.
        ("sin-pista", 2, None),
        // La lista dice una cosa y las dos maneras dan otra, que se ve bien: manda el vídeo.
        ("redondos", 2, None),
        ("cortados", 2, Some(entero::DANADO)),
        // Descifrado con una clave que no era.
        ("basura", 2, Some(entero::DANADO)),
        // DASH con dos periodos: `yt-dlp` solo saca uno, y se unen después sin bajarlos otra vez.
        ("partes", 1, None),
        // La imagen cambia de códec con la parte, y no cabe en un solo archivo.
        ("codecs", 1, Some(entero::CAMBIA)),
        // `ffprobe` no contesta: lo mide `ffmpeg`. Si tampoco puede, se intenta con herramientas nuevas y no se da por bueno.
        ("sin-ffprobe", 1, None),
        ("sin-nadie", 2, Some(entero::SIN_COMPROBAR)),
        // Sin saber dónde cambia no se pueden unir.
        ("periodos", 1, Some(entero::DANADO)),
    ] {
        let antes = banco.arranques().len();
        let id = videos
            .agregar(
                &format!("{servidor}a-trozos/{que}"),
                None,
                Calidad::P720,
                banco.descargas(),
            )
            .expect("agregar");
        let t = esperar(&videos, &id, que, |t| {
            matches!(t.estado, EstadoDescarga::Completada | EstadoDescarga::Error)
        })
        .await;
        assert_eq!(videos.fallo(&id).as_deref(), fallo, "{que}");
        assert_eq!(t.ruta.is_some_and(|r| r.exists()), fallo.is_none(), "{que}");
        assert_eq!(banco.arranques().len() - antes, veces, "{que}");
    }
}

/// Lo que se enseña al pedirlo es lo que queda, aunque la página diga después otra cosa, ya haya uno igual
/// o se pidan dos a la vez con el mismo título.
#[tokio::test(flavor = "multi_thread")]
async fn el_nombre_prometido_al_pedirlo_es_el_del_archivo() {
    let banco = Banco::nuevo("prometido");
    let videos = banco.videos();
    let carpeta = banco.descargas();
    std::fs::write(carpeta.join("Caminandes 3 - Llamigos.webm"), "de antes").expect("previo");
    let mut pedidos = Vec::new();
    for url in ["http://127.0.0.1/lento", "http://127.0.0.1/w"] {
        let nombre = videos.nombre_que_queda("Caminandes 3: Llamigos", &carpeta);
        let id = videos
            .agregar_publicacion(
                url,
                Some("Caminandes 3: Llamigos"),
                carpeta.clone(),
                Some(&nombre),
            )
            .expect("agregar");
        pedidos.push((id, nombre));
    }
    assert_eq!(pedidos[0].1, "Caminandes 3 - Llamigos-2");
    assert_eq!(pedidos[1].1, "Caminandes 3 - Llamigos-3");
    for (id, nombre) in &pedidos {
        let t = esperar(&videos, id, "completada", |t| {
            assert_eq!(&t.nombre, nombre, "no cambia por el camino");
            t.estado == EstadoDescarga::Completada
        })
        .await;
        let ruta = t.ruta.expect("ruta");
        assert_eq!(ruta.file_stem().expect("nombre"), nombre.as_str());
    }
    // Y al volver a abrir la app.
    drop(videos);
    let videos = banco.videos();
    for (id, nombre) in &pedidos {
        let t = esperar(&videos, id, "sigue", |_| true).await;
        assert_eq!(&t.nombre, nombre);
    }
}

/// Lo que se anuncia de un resultado es lo que queda: también si hay que cortarlo, y si es un archivo suelto cuyo servidor
/// lo llama de otra forma.
#[test]
fn el_nombre_anunciado_de_un_resultado_es_el_del_archivo() {
    let nada = std::env::temp_dir().join("undaload-no-existe");
    let justo = |n: usize| format!("{} ñ", "a".repeat(n));
    for titulo in [
        "Caminandes 3: Llamigos",
        &justo(190),
        &justo(194),
        &justo(400),
    ] {
        let queda = nombre_libre(titulo, &nada, &[]);
        assert_eq!(nombre_anunciado(titulo), queda, "{titulo}");
    }
    let nasa = "https://images-assets.nasa.gov/video/KSC-1/KSC-1~orig.mp4";
    assert_eq!(
        nombre_de_archivo("Apollo 11: Launch", nasa).as_deref(),
        Some("Apollo 11 - Launch.mp4")
    );
    for sin_ella in [
        "https://a.example/ver?v=1",
        "https://a.example/v.php",
        "nada",
    ] {
        assert_eq!(nombre_de_archivo("Apollo 11", sin_ella), None);
    }
}

#[test]
fn un_titulo_larguisimo_tambien_cabe_con_su_numero_y_su_extension() {
    let dir = std::env::temp_dir().join(format!("undaload-video-largo-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("carpeta");
    let titulo = "ñ".repeat(300);
    let primero = nombre_libre(&titulo, &dir, &[]);
    std::fs::write(dir.join(format!("{primero}.webm")), "a").expect("previo");
    let segundo = nombre_libre(&titulo, &dir, &[]);
    let tercero = nombre_libre(&titulo, &dir, &[segundo.to_lowercase()]);
    assert!(segundo.ends_with("-2") && tercero.ends_with("-3"));
    for nombre in [primero, segundo, tercero] {
        let archivo = format!("{nombre}.webm");
        assert_eq!(sanear_nombre(&archivo), archivo, "el disco no lo recorta");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn a_mano() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("motor")
}

#[test]
fn quitar_un_video_en_marcha_sin_poder_guardarlo_falla_y_no_lo_pierde() {
    let banco = Banco::nuevo("quitar-en-marcha");
    let videos = banco.videos();
    let id = videos
        .agregar(
            "http://127.0.0.1/a",
            None,
            Calidad::Mejor,
            banco.descargas(),
        )
        .expect("agregar");
    let datos = videos.interior.datos.clone();
    let _cerrada = crate::guardado::SoloLectura::en(&datos);
    assert!(a_mano().block_on(videos.quitar(&id, false)).is_err());
    assert_eq!(videos.transferencias().len(), 1);
    assert_eq!(banco.videos().transferencias().len(), 1);
}

#[test]
fn quitar_un_video_con_archivos_sin_poder_guardarlo_lo_dice_y_se_puede_repetir() {
    let banco = Banco::nuevo("quitar-terminado");
    let videos = banco.videos();
    let id = videos
        .agregar(
            "http://127.0.0.1/b",
            None,
            Calidad::Mejor,
            banco.descargas(),
        )
        .expect("agregar");
    std::fs::create_dir_all(banco.descargas()).expect("descargas");
    let archivo = banco.descargas().join("b.mp4");
    std::fs::write(&archivo, b"datos").expect("archivo");
    let _basura = crate::salud::basura::Basura::de(&banco.descargas());
    {
        let mut estado = bloquear(&videos.interior.estado);
        estado.entradas[0].ruta_final = Some(archivo.clone());
        estado.entradas[0].estado = EstadoDescarga::Completada;
        videos.guardar(&estado).expect("guardar");
    }
    let datos = videos.interior.datos.clone();
    let cerrada = crate::guardado::SoloLectura::en(&datos);
    let fallo = a_mano()
        .block_on(videos.quitar(&id, true))
        .expect_err("no se ha guardado");
    assert!(fallo.to_string().contains("Papelera"), "{fallo}");
    assert!(!archivo.exists());
    let reabierta = banco.videos();
    assert_eq!(
        reabierta.transferencias().len(),
        1,
        "se puede volver a quitar"
    );
    drop(cerrada);
    a_mano()
        .block_on(reabierta.quitar(&id, true))
        .expect("a la segunda");
    assert!(banco.videos().transferencias().is_empty());
}

#[test]
fn sin_poder_guardar_no_se_da_de_alta_un_video_y_la_pausa_se_guarda_luego() {
    let banco = Banco::nuevo("sin-guardar");
    let videos = banco.videos();
    let alta = |url| videos.agregar(url, None, Calidad::Mejor, banco.descargas());
    let id = alta("http://127.0.0.1/c").expect("agregar");
    let datos = videos.interior.datos.clone();
    let cerrada = crate::guardado::SoloLectura::en(&datos);
    assert!(alta("http://127.0.0.1/d").is_err());
    assert!(videos.pausar(&id).is_err());
    let filas = videos.transferencias();
    assert_eq!(filas.len(), 1);
    assert_eq!(filas[0].estado, EstadoDescarga::Pausada, "se para igual");
    drop(cerrada);
    let _ = videos.transferencias();
    assert_eq!(
        banco.videos().transferencias()[0].estado,
        EstadoDescarga::Pausada
    );
}

/// Los subtítulos que la página niega y la carátula que no se deja poner no cuestan el vídeo: baja sin ellos,
/// y consta.
#[tokio::test(flavor = "multi_thread")]
async fn lo_que_va_dentro_nunca_tumba_el_video() {
    for (estorbo, faltan, sin_adornos) in [
        (None, 0, false),
        (Some("sin-subtitulos"), 1, false),
        (Some("sin-adornos"), 0, true),
    ] {
        let banco = Banco::nuevo(&format!("dentro-{}", estorbo.unwrap_or("nada")));
        let casa = banco.dir.join("video/inicio");
        std::fs::create_dir_all(&casa).expect("casa");
        if let Some(estorbo) = estorbo {
            std::fs::write(casa.join(estorbo), "").expect("estorbo");
        }
        let videos = banco.videos();
        let opciones = Opciones {
            subtitulos: Subtitulos::Estos(vec!["es".into()]),
            ..Opciones::default()
        };
        let id = videos
            .agregar_con_nombre(
                "https://127.0.0.1/subtitulado",
                Some("Mi vídeo"),
                Calidad::P720,
                &opciones,
                banco.descargas(),
                None,
            )
            .expect("alta");
        let t = esperar(&videos, &id, "completada", |t| {
            t.estado == EstadoDescarga::Completada
        })
        .await;
        assert!(t.ruta.expect("ruta").is_file());
        let dentro = videos.dentro(&id).expect("consta");
        assert_eq!(dentro.faltan.len(), faltan, "{estorbo:?}");
        assert_eq!(dentro.subtitulos.len(), 1 - faltan, "{estorbo:?}");
        assert_eq!(dentro.sin_adornos, sin_adornos, "{estorbo:?}");
        let pedidos = std::fs::read_to_string(casa.join("pedidos")).expect("pedidos");
        assert_eq!(pedidos.lines().count(), 1 + usize::from(estorbo.is_some()));
        // La página se lee una sola vez, también al repetir.
        assert!(
            pedidos.lines().all(|l| l.starts_with("ficha=1")),
            "{pedidos}"
        );
    }
}

fn cuenta_de_prueba(valor: &str) -> undaload_cuenta::Sesion {
    let galleta = undaload_cuenta::Galleta {
        dominio: "127.0.0.1".into(),
        ruta: "/".into(),
        nombre: "sid".into(),
        valor: valor.into(),
        caduca: None,
        segura: true,
        solo_http: true,
    };
    undaload_cuenta::Sesion::de("127.0.0.1", vec![galleta]).expect("sesión")
}

/// La cuenta solo se usa si la web la pide, se aprende lo que renueva y no queda en ningún archivo.
#[tokio::test(flavor = "multi_thread")]
async fn con_la_cuenta_se_baja_lo_que_la_pide_y_no_deja_rastro() {
    let banco = Banco::nuevo("cuenta");
    let videos = banco.videos();
    videos.cuentas_leidas();
    let (bajar, casa) = (banco.descargas(), banco.dir.join("video/inicio"));
    let pedido = |que: &str| format!("https://127.0.0.1/{que}");
    let fallo = videos.mirar(&pedido("con-cuenta")).await.expect_err("sin");
    assert!(pide_cuenta(&fallo.to_string()), "{fallo}");

    let renovadas = Arc::new(Mutex::new(Vec::new()));
    let anotar = renovadas.clone();
    videos.al_renovar_cuenta(move |s| bloquear(&anotar).push(s));
    // Caducada: se dice, y se puede volver a entrar.
    videos.poner_cuenta(cuenta_de_prueba("vieja"));
    let fallo = videos.mirar(&pedido("con-cuenta")).await.expect_err("mal");
    assert!(fallo.to_string().contains("caducado"), "{fallo}");
    assert!(pide_cuenta(&fallo.to_string()));

    videos.poner_cuenta(cuenta_de_prueba("vale"));
    let _ = std::fs::remove_file(casa.join("con-cuenta"));
    let normal = videos.analizar(&pedido("normal")).await.expect("normal");
    assert!(!normal.con_cuenta && !casa.join("con-cuenta").exists());
    let ficha = videos.analizar(&pedido("con-cuenta")).await.expect("con");
    assert!(ficha.con_cuenta);
    assert_eq!(
        *bloquear(&renovadas),
        [cuenta_de_prueba("vale-otra")],
        "se guarda la que ha dejado la web"
    );

    // Una la pide al leerla y otra al bajarla.
    for que in ["con-cuenta", "al-bajar"] {
        let id = videos
            .agregar(&pedido(que), None, Calidad::P720, bajar.clone())
            .expect("alta");
        esperar(&videos, &id, "completada", |t| {
            t.estado == EstadoDescarga::Completada
        })
        .await;
    }
    let en_carpeta = |ruta: &Path| std::fs::read_dir(ruta).map_or(0, Iterator::count);
    assert_eq!(en_carpeta(&carpeta_de_cuentas(&banco.dir.join("video"))), 0);
    let guardado = std::fs::read_to_string(banco.dir.join("video/videos.json")).expect("lista");
    assert!(!guardado.contains("vale-otra"));

    // Al reabrir la app, la que la necesita espera a que se lean las cuentas en vez de fallar.
    let id = videos
        .agregar(
            &pedido("con-cuenta/lento"),
            None,
            Calidad::P720,
            bajar.clone(),
        )
        .expect("alta");
    esperar(&videos, &id, "bajando con ella", |t| t.progreso > 0.0).await;
    videos.cerrar().await;
    drop(videos);
    let videos = banco.videos();
    for _ in 0..8 {
        let t = videos
            .transferencias()
            .into_iter()
            .find(|t| t.infohash == id);
        assert_eq!(t.map(|t| t.estado), Some(EstadoDescarga::EnCola));
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    videos.poner_cuenta(cuenta_de_prueba("vale"));
    videos.cuentas_leidas();
    esperar(&videos, &id, "bajando otra vez", |t| {
        t.estado == EstadoDescarga::Descargando && videos.fase(&id) == Some(Fase::Bajando)
    })
    .await;

    // Quitarla corta lo que la está usando, y en el disco no queda nada.
    videos.quitar_cuenta("127.0.0.1");
    assert_eq!(en_carpeta(&carpeta_de_cuentas(&banco.dir.join("video"))), 0);
    esperar(&videos, &id, "parada", |t| {
        t.estado == EstadoDescarga::Error
    })
    .await;
    assert!(videos.fallo(&id).is_some_and(|f| pide_cuenta(&f)));
    videos.poner_cuenta(cuenta_de_prueba("vale"));

    // Callada o quitada, no se usa.
    videos.callar_cuentas(true);
    assert!(videos.mirar(&pedido("con-cuenta")).await.is_err());
    videos.callar_cuentas(false);
    assert!(videos.mirar(&pedido("con-cuenta")).await.is_ok());
    videos.quitar_cuenta("127.0.0.1");
    assert!(videos.mirar(&pedido("con-cuenta")).await.is_err());
}

/// El avance de los subtítulos, que bajan antes, no cuenta como el del vídeo: dejaría la barra al final.
#[tokio::test(flavor = "multi_thread")]
async fn los_subtitulos_no_mueven_la_barra() {
    let banco = Banco::nuevo("barra");
    std::fs::create_dir_all(banco.dir.join("video/inicio")).expect("casa");
    let videos = banco.videos();
    let id = videos
        .agregar(
            "https://127.0.0.1/subtitulado/lento",
            None,
            Calidad::P720,
            banco.descargas(),
        )
        .expect("alta");
    let t = esperar(&videos, &id, "bajando", |t| t.progreso > 0.0).await;
    assert!(t.progreso < 60.0, "{}", t.progreso);
    videos.quitar(&id, true).await.expect("quitar");
}

fn grabar(videos: &Videos, banco: &Banco) -> String {
    let opciones = Opciones {
        directo: Some(Directo {
            desde_el_principio: false,
            cuando: 1,
        }),
        ..Opciones::default()
    };
    videos
        .agregar_con_nombre(
            "https://127.0.0.1/emision",
            Some("Charla"),
            Calidad::P720,
            &opciones,
            banco.descargas(),
            None,
        )
        .expect("alta")
}

/// Parar una grabación, que se corte la emisión o que se cierre la app: siempre queda lo grabado.
#[tokio::test(flavor = "multi_thread")]
async fn lo_grabado_de_un_directo_no_se_pierde() {
    for como in ["parar", "corte", "cierre"] {
        let banco = Banco::nuevo(&format!("directo-{como}"));
        let casa = banco.dir.join("video/inicio");
        std::fs::create_dir_all(&casa).expect("casa");
        let videos = banco.videos();
        let id = grabar(&videos, &banco);
        let grabando = |t: &Transferencia| t.tamano.is_some_and(|b| b > 0);
        let t = esperar(&videos, &id, "grabando", grabando).await;
        assert_eq!(t.estado, EstadoDescarga::Descargando);
        assert!(matches!(videos.fase(&id), Some(Fase::Grabando(_))));
        assert!(videos.es_grabacion(&id));
        match como {
            "parar" => videos.pausar(&id).expect("parar"),
            "corte" => std::fs::write(casa.join("se-corta"), "").expect("corte"),
            _ => videos.cerrar().await,
        }
        let t = esperar(&videos, &id, "guardada", |t| {
            t.estado == EstadoDescarga::Completada
        })
        .await;
        let ruta = t.ruta.expect("ruta");
        assert_eq!(ruta, banco.descargas().join("Charla.mp4"), "{como}");
        assert_eq!(std::fs::read_to_string(&ruta).expect("leer"), "montado\n");
        assert!(!banco.descargas().join(CARPETA_TRABAJO).exists());
    }
}

/// La app se cayó grabando: al abrirla se guarda lo que había en vez de empezar otra grabación.
#[tokio::test(flavor = "multi_thread")]
async fn lo_que_se_grababa_al_caerse_la_app_se_guarda_al_abrirla() {
    let banco = Banco::nuevo("directo-caida");
    let mut entrada = Entrada::nueva(
        "video:ca1da".into(),
        "https://127.0.0.1/emision",
        Calidad::P720,
        banco.descargas(),
    );
    entrada.nombre_pedido = Some("Charla".into());
    entrada.estado = EstadoDescarga::Descargando;
    entrada.opciones.directo = Some(Directo::default());
    let partes = entrada.trabajo().join("partes");
    std::fs::create_dir_all(&partes).expect("partes");
    std::fs::write(partes.join("a.mp4.part"), "grabado").expect("parte");
    std::fs::create_dir_all(banco.dir.join("video")).expect("datos");
    std::fs::write(
        banco.dir.join("video").join(ARCHIVO_ESTADO),
        escribir_lista(std::iter::once(entrada.a_json()), &[]),
    )
    .expect("lista");
    let videos = banco.videos();
    let t = esperar(&videos, "video:ca1da", "guardada", |t| {
        t.estado == EstadoDescarga::Completada
    })
    .await;
    assert!(t.ruta.expect("ruta").ends_with("Charla.mp4"));
    assert!(banco.arranques().is_empty(), "no se graba otra vez");
}

#[tokio::test(flavor = "multi_thread")]
async fn un_directo_sin_nada_grabado_o_sin_pedirlo_no_deja_un_archivo_vacio() {
    let banco = Banco::nuevo("directo-nada");
    let casa = banco.dir.join("video/inicio");
    std::fs::create_dir_all(&casa).expect("casa");
    for estorbo in ["sin-nada", "se-corta"] {
        std::fs::write(casa.join(estorbo), "").expect("estorbo");
    }
    let videos = banco.videos();
    let id = grabar(&videos, &banco);
    esperar(&videos, &id, "fallo", |t| t.estado == EstadoDescarga::Error).await;
    assert!(
        videos
            .fallo(&id)
            .expect("motivo")
            .contains("sin grabar nada")
    );
    // Sin haber pedido grabarlo, se dice cómo.
    let id = videos
        .agregar(
            "https://127.0.0.1/emision",
            None,
            Calidad::P720,
            banco.descargas(),
        )
        .expect("alta");
    esperar(&videos, &id, "fallo", |t| t.estado == EstadoDescarga::Error).await;
    assert!(videos.fallo(&id).expect("motivo").contains("en directo"));
}

/// Acabó antes de empezar a grabarla: se baja como un vídeo normal.
#[tokio::test(flavor = "multi_thread")]
async fn una_emision_que_ya_ha_acabado_se_baja_entera() {
    let banco = Banco::nuevo("directo-acabado");
    let casa = banco.dir.join("video/inicio");
    std::fs::create_dir_all(&casa).expect("casa");
    std::fs::write(casa.join("emitido"), "").expect("ya");
    let videos = banco.videos();
    let id = grabar(&videos, &banco);
    let t = esperar(&videos, &id, "completada", |t| {
        t.estado == EstadoDescarga::Completada
    })
    .await;
    assert!(!videos.es_grabacion(&id));
    let leido = std::fs::read_to_string(t.ruta.expect("ruta")).expect("leer");
    assert_eq!(leido, "contenido\n");
}

/// Dos vídeos bajando ocupan los dos turnos; una emisión empieza igual, porque no espera.
#[tokio::test(flavor = "multi_thread")]
async fn un_directo_no_espera_turno() {
    let banco = Banco::nuevo("directo-turno");
    let videos = banco.videos();
    for n in 0..3 {
        videos
            .agregar(
                &format!("https://127.0.0.1/{n}/lento"),
                None,
                Calidad::P720,
                banco.descargas(),
            )
            .expect("alta");
    }
    let id = grabar(&videos, &banco);
    esperar(&videos, &id, "grabando", |t| {
        t.estado == EstadoDescarga::Descargando && t.tamano.is_some()
    })
    .await;
    videos.cerrar().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn una_lista_llega_entera_y_por_tandas() {
    let banco = Banco::nuevo("lista");
    let videos = banco.videos();
    let vistos = Arc::new(Mutex::new(Vec::new()));
    let apunta = vistos.clone();
    let Contenido::Lista(lista) = videos
        .mirar_seguido("https://127.0.0.1/lista", move |c| {
            if let Contenido::Lista(l) = c {
                bloquear(&apunta).push(l.elementos.len());
            }
            true
        })
        .await
        .expect("lista")
    else {
        panic!("se esperaba una lista");
    };
    assert_eq!((lista.elementos.len(), lista.total), (120, Some(120)));
    assert!(lista.completa && !lista.canal && lista.titulo == "Curso");
    let tandas = bloquear(&vistos).clone();
    assert_eq!(tandas[0], 1, "el primero se enseña enseguida");
    assert_eq!(tandas.iter().sum::<usize>(), 120);

    let vacia = videos.mirar("https://127.0.0.1/vacia").await;
    assert!(vacia.unwrap_err().to_string().contains("vacía"));
    // Si nadie la quiere ya, se deja de leer.
    let dejada = videos.mirar_seguido("https://127.0.0.1/lista", |_| false);
    assert!(dejada.await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn un_lote_entra_de_una_vez_y_no_repite() {
    let banco = Banco::nuevo("lote");
    let videos = banco.videos();
    let pedido = |n: u32| PedidoVideo {
        url: format!("https://127.0.0.1/{n}"),
        nombre: format!("{n:02} - V{n}"),
        extension: None,
    };
    let malo = PedidoVideo {
        url: "ftp://127.0.0.1/x".into(),
        nombre: "x".into(),
        extension: None,
    };
    let carpeta = banco.descargas().join("Curso");
    let (calidad, normal) = (Calidad::P720, Opciones::default());
    let hechos = videos
        .encolar_lote(
            &[pedido(1), pedido(2), malo, pedido(1)],
            calidad,
            &normal,
            &carpeta,
            false,
        )
        .expect("lote");
    assert!(hechos[2].is_err());
    assert_eq!(hechos[0].as_ref().ok(), hechos[3].as_ref().ok());
    assert_eq!(videos.transferencias().len(), 2);
    for hecho in hechos.iter().take(2) {
        let id = hecho.as_ref().expect("entró");
        esperar(&videos, id, "completada", |t| {
            t.estado == EstadoDescarga::Completada
        })
        .await;
    }
    assert!(carpeta.join("01 - V1.mp4").is_file());
    assert!(carpeta.join("02 - V2.mp4").is_file());
}

/// gallery-dl de mentira: dos imágenes, una repetida, un vídeo de otra web y un corte al final.
const GALLERY_DL: &str = r#"#!/bin/sh
for a in "$@"; do u="$a"; done
[ "$u" = "--version" ] && { echo 1.32.23; exit 0; }
[ -z "$CARGO_MANIFEST_DIR" ] || exit 1
echo "$@" > "$HOME/pedido"
case "$u" in
  */vacia) echo '[2,{"page":"Category:Faros"}]'; exit 0;;
  */falta) echo '[-1,{"error":"NotFoundError","message":"no"}]'; exit 0;;
esac
echo '[2,{"page":"Category:Faros"}]'
echo '[3,"https://127.0.0.1/a.png",{"title":"Faro","extension":"png"}]'
echo '[3,"https://127.0.0.1/a.png",{"title":"Faro","extension":"png"}]'
echo '[3,"ytdl:https://127.0.0.1/v",{}]'
echo '[3,"https://127.0.0.1/b.jpg",{"title":"Faro","extension":"jpg"}]'
echo '[-1,{"error":"HttpError","message":"429"}]'
"#;

#[tokio::test(flavor = "multi_thread")]
async fn una_galeria_se_lee_encerrada_y_dice_si_se_ha_cortado() {
    let mut banco = Banco::nuevo("galeria");
    let origen = banco.dir.join("origen-galeria/python/bin");
    std::fs::create_dir_all(&origen).expect("origen");
    let programa = origen.join("python3.14");
    std::fs::write(&programa, GALLERY_DL).expect("guion");
    let hecho = std::process::Command::new("/bin/chmod")
        .arg("755")
        .arg(&programa)
        .status();
    assert!(hecho.is_ok_and(|s| s.success()));
    let paquete = banco.dir.join("galeria.zip");
    let hecho = std::process::Command::new("/usr/bin/tar")
        .arg("-czf")
        .arg(&paquete)
        .arg("-C")
        .arg(banco.dir.join("origen-galeria"))
        .arg("python")
        .status();
    assert!(hecho.is_ok_and(|s| s.success()));
    let datos = std::fs::read(&paquete).expect("paquete");
    banco.componentes = banco.componentes.clone().con_artefacto(
        Componente::Galerias,
        ArtefactoOficial {
            nombre: "galeria.zip".into(),
            bytes: datos.len() as u64,
            sha256: crate::hash::hexadecimal(&Sha256::digest(&datos)),
            url: servir(datos),
            licencia: String::new(),
            verificar_firma_pkg: false,
        },
    );
    let videos = banco.videos();
    assert!(!videos.lee_galerias());
    let con = {
        let componentes = banco.componentes.clone();
        componentes.asegurar_galerias(&|_, _| {}).await
    }
    .expect("se instala");
    assert!(videos.lee_galerias());

    let leer = async |que: &str| {
        let mut llegan = 0;
        let mut llega = |c: Contenido| {
            if let Contenido::Lista(l) = c {
                llegan += l.elementos.len();
            }
            true
        };
        let url = format!("https://127.0.0.1/{que}");
        let fin = videos
            .leer_galeria(&con, &url, "wikimedia", &mut llega)
            .await;
        (fin.map_err(|f| f.texto), llegan)
    };
    let (lista, llegan) = leer("faros").await;
    let lista = lista.expect("se lee").expect("hay");
    assert_eq!((lista.titulo.as_str(), llegan), ("Faros", 2));
    assert!(lista.imagenes && !lista.completa, "se cortó al final");
    let pedido = std::fs::read_to_string(banco.dir.join("video/galerias/pedido")).expect("pedido");
    assert!(
        pedido.contains(r#"extractor.modules=["wikimedia"]"#),
        "{pedido}"
    );
    assert!(pedido.contains("--config-ignore") && pedido.contains("paso.json"));

    assert_eq!(leer("vacia").await.0, Ok(None), "puede ser un vídeo");
    let falta = leer("falta").await.0.expect_err("no está");
    assert!(falta.contains("ya no existe"), "{falta}");
}

/// Con las piezas de verdad y tres webs. Baja una imagen de cada una.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "descarga gallery-dl y necesita Internet"]
async fn en_vivo_galerias() {
    let dir = std::env::temp_dir().join(format!("undaload-galerias-{}", std::process::id()));
    let componentes = GestorComponentes::nuevo(dir.join("datos"));
    let videos = Videos::nuevo(&dir.join("video"), componentes, None);
    let motores =
        crate::manager::EngineManager::nueva(crate::store::Store::en_memoria().expect("base"))
            .con_directas(&dir.join("directas"));
    for url in [
        "https://commons.wikimedia.org/wiki/Category:Featured_pictures_of_lighthouses",
        "https://www.artstation.com/beeple",
        "https://www.wikiart.org/en/claude-monet",
        "https://mastodon.social/@Gargron/media",
        "https://imgur.com/a/TcBmP",
        "https://www.pinterest.com/nasa/earth/",
        "https://bsky.app/profile/bsky.app/media",
        "https://www.flickr.com/photos/nasahqphoto/",
    ] {
        let desde = Instant::now();
        let mut vistas = 0;
        let mut primera = None;
        let mut tomada = None;
        let fin = videos
            .mirar_galeria(url, |c| {
                if let Contenido::Lista(l) = c {
                    vistas += l.elementos.len();
                    primera.get_or_insert_with(|| desde.elapsed());
                    tomada.get_or_insert(l);
                }
                vistas < 60
            })
            .await;
        let lista = tomada.unwrap_or_else(|| panic!("{url}: {fin:?}"));
        println!(
            "   la primera, en pequeño: {:?}",
            lista.elementos[0].miniatura
        );
        println!(
            "{url}: «{}», {vistas} imágenes, la primera a los {primera:?}",
            lista.titulo
        );
        let pedida = DeLista {
            elegidos: vec![(1, lista.elementos[0].clone())],
            total: vistas,
            numerar: false,
        };
        let carpeta = dir.join("Descargas").join(&lista.titulo);
        let alta = motores.agregar_imagenes(&pedida, &carpeta).expect("alta");
        let id = alta.ids.first().expect("una").clone();
        let mut bajada = None;
        for _ in 0..240 {
            let t = motores
                .directas_instancia()
                .expect("directas")
                .transferencias();
            let t = t.into_iter().find(|t| t.infohash == id).expect("está");
            if matches!(t.estado, EstadoDescarga::Completada | EstadoDescarga::Error) {
                bajada = Some(t);
                break;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        let t = bajada.expect("acaba");
        println!("   {:?} {:?} {:?}", t.estado, t.tamano, t.nombre);
        assert_eq!(
            t.estado,
            EstadoDescarga::Completada,
            "{url}: {:?}",
            motores.motivo_fallo(&id)
        );
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn pausa_reinicia_la_app_y_retoma_donde_iba() {
    let banco = Banco::nuevo("pausa");
    let videos = banco.videos();
    let id = videos
        .agregar(
            "http://127.0.0.1/lento",
            None,
            Calidad::Mejor,
            banco.descargas(),
        )
        .expect("agregar");
    let t = esperar(&videos, &id, "bajando", |t| t.progreso > 20.0).await;
    assert_eq!(t.tamano, Some(1100), "suma vídeo y audio");
    assert!(t.velocidad.is_some());
    videos.pausar(&id).expect("pausar");
    while !bloquear(&videos.interior.estado).activas.is_empty() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let pausada = esperar(&videos, &id, "pausada", |t| {
        t.estado == EstadoDescarga::Pausada
    })
    .await;
    assert!(pausada.progreso > 20.0 && pausada.velocidad.is_none());

    // Otra sesión de la app: sigue pausada, con su avance, hasta que se retoma.
    let otra = banco.videos();
    let t = esperar(&otra, &id, "cargada", |_| true).await;
    assert_eq!(t.estado, EstadoDescarga::Pausada);
    assert!(t.progreso > 20.0);
    otra.retomar(&id).expect("retomar");
    esperar(&otra, &id, "completada", |t| {
        t.estado == EstadoDescarga::Completada
    })
    .await;
    assert_eq!(banco.arranques().len(), 2);
}

/// Una página que contesta bien pero no trae el vídeo: si dice que está retirado, eso se cuenta y no se repite. Si no lo
/// dice, se prueba otra vez, y no se inventa por qué falla.
#[tokio::test(flavor = "multi_thread")]
async fn un_video_retirado_se_dice_y_no_se_vuelve_a_pedir() {
    const RETIRADO: &str = include_str!("../../tests/fixtures/video-retirado.html");
    const CON_SU_EDAD: &str = include_str!("../../tests/fixtures/video-con-comprobacion.html");
    assert!(esta_retirado(RETIRADO));
    assert!(!esta_retirado(CON_SU_EDAD));

    let banco = Banco::nuevo("retirado");
    let videos = banco.videos();
    let casa = banco.dir.join("video/inicio");
    let lecturas = || {
        let leidas = std::fs::read_to_string(casa.join("lecturas")).unwrap_or_default();
        let _ = std::fs::remove_file(casa.join("lecturas"));
        leidas.lines().count()
    };
    let pagina = |que: &str| servir(que.as_bytes().to_vec()).replace("a.zip", "sin-datos/1");

    let retirado = pagina(RETIRADO);
    let fallo = videos.mirar(&retirado).await.expect_err("retirado");
    assert_eq!(fallo.to_string(), YA_NO_ESTA);
    assert_eq!(lecturas(), 1, "no se repite");
    let baja = |url: &str| {
        videos
            .agregar(url, None, Calidad::Mejor, banco.descargas())
            .expect("agregar")
    };
    let id = baja(&retirado);
    esperar(&videos, &id, "error", |t| t.estado == EstadoDescarga::Error).await;
    assert!(videos.fallo(&id).is_some_and(|f| ya_no_esta(&f)));
    assert_eq!(lecturas(), 1, "tampoco al bajarlo");

    let otra = pagina(CON_SU_EDAD);
    let fallo = videos.mirar(&otra).await.expect_err("sin datos");
    assert_eq!(fallo.to_string(), "No se pudo leer el vídeo");
    assert_eq!(lecturas(), 2, "una más, y ya está");

    // La segunda va.
    let _ = std::fs::remove_file(casa.join("ya-leida"));
    std::fs::write(casa.join("otra-vez"), "").expect("marca");
    let id = baja(&otra);
    esperar(&videos, &id, "acabar", |t| {
        t.estado == EstadoDescarga::Completada
    })
    .await;
}

/// Lo que se guardó echándole la culpa a la página ya no lo dice.
#[test]
fn lo_guardado_no_sigue_culpando_a_la_pagina() {
    for (guardado, dicho) in [
        (
            "No se pudo leer el vídeo: puede que la página haya cambiado",
            "No se pudo leer el vídeo",
        ),
        (YA_NO_ESTA, YA_NO_ESTA),
    ] {
        let entrada = Entrada::desde_json(&json!({
            "id": "video:ab", "url": "https://a.example/v", "calidad": Calidad::Mejor.clave(),
            "nombre": "Mi clip", "carpeta": "/tmp", "estado": "error", "fallo": guardado,
        }))
        .expect("se lee");
        assert_eq!(entrada.fallo.as_deref(), Some(dicho));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn lo_que_no_se_puede_bajar_falla_antes_de_descargar_nada() {
    let banco = Banco::nuevo("rechazo");
    let videos = banco.videos();
    for (pagina, dice) in [
        ("drm", "DRM"),
        ("privado", "privado"),
        ("directo", "directo"),
    ] {
        let id = videos
            .agregar(
                &format!("http://127.0.0.1/{pagina}"),
                None,
                Calidad::Mejor,
                banco.descargas(),
            )
            .expect("agregar");
        esperar(&videos, &id, "error", |t| t.estado == EstadoDescarga::Error).await;
        let fallo = videos.fallo(&id).expect("motivo");
        assert!(fallo.contains(dice), "{pagina}: {fallo}");
    }
    assert!(banco.arranques().is_empty(), "no se lanzó ninguna descarga");
}

#[tokio::test]
async fn direcciones_locales_y_vpn_se_rechazan_sin_instalar_ni_lanzar() {
    let dir = std::env::temp_dir().join(format!("undaload-video-local-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let componentes = GestorComponentes::nuevo(dir.join("datos"));
    let videos = Videos::nuevo(&dir.join("video"), componentes.clone(), None);
    for url in [
        "http://127.0.0.1/v",
        "https://192.168.1.1/v",
        "http://[::1]/v",
        "https://mac.local/v",
        "http://169.254.169.254/latest",
        "file:///etc/passwd",
        "ftp://ejemplo.org/v",
        "--exec=algo",
    ] {
        assert!(videos.mirar(url).await.is_err(), "{url}");
        assert!(
            videos
                .agregar(url, None, Calidad::Mejor, dir.clone())
                .is_err(),
            "{url}"
        );
    }
    videos.con_interfaz(Some("utun9".to_owned()));
    let publica = "https://www.youtube.com/watch?v=x";
    for error in [
        videos.mirar(publica).await.expect_err("mirar").to_string(),
        videos
            .agregar(publica, None, Calidad::Mejor, dir.clone())
            .expect_err("agregar")
            .to_string(),
    ] {
        assert!(error.contains("VPN"), "{error}");
    }
    assert!(videos.transferencias().is_empty());
    assert!(!componentes.carpeta().exists(), "no se instaló nada");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Elegir una VPN para los vídeos y lo dice; al quitarla siguen solos.
#[tokio::test(flavor = "multi_thread")]
async fn lo_que_para_una_vpn_sigue_al_quitarla() {
    para_y_sigue("vpn", "utun9").await;
}

/// Y un proxy, igual: `yt-dlp` preguntaría los nombres por fuera de él.
#[tokio::test(flavor = "multi_thread")]
async fn lo_que_para_un_proxy_sigue_al_quitarlo() {
    para_y_sigue("proxy", POR_PROXY).await;
}

const POR_PROXY: &str = "proxy-de-la-app-de-prueba";

/// Con un proxy no se mira una página, ni una galería, ni se busca. Aquí las piezas están y
/// funcionan: sin él sí se puede.
#[tokio::test(flavor = "multi_thread")]
async fn con_un_proxy_no_se_pregunta_a_ninguna_pagina() {
    let banco = Banco::nuevo("puertas");
    let videos = banco.videos();
    let url = "http://127.0.0.1/lento";
    assert!(videos.mirar(url).await.is_ok(), "sin proxy, sí");
    videos.con_interfaz(Some(POR_PROXY.to_owned()));
    for (que, fin) in [
        ("mirar", videos.mirar(url).await.map(drop)),
        (
            "galería",
            videos
                .mirar_galeria("https://commons.wikimedia.org/wiki/Category:Faros", |_| {
                    true
                })
                .await
                .map(drop),
        ),
        (
            "bajar",
            videos
                .agregar(url, None, Calidad::Mejor, banco.descargas())
                .map(drop),
        ),
    ] {
        let motivo = fin.expect_err(que).to_string();
        assert!(motivo.contains("proxy"), "{que}: {motivo}");
    }
    assert!(videos.transferencias().is_empty());
}

async fn para_y_sigue(banco: &str, por: &str) {
    let banco = Banco::nuevo(banco);
    let videos = banco.videos();
    let id = videos
        .agregar(
            "http://127.0.0.1/lento",
            None,
            Calidad::Mejor,
            banco.descargas(),
        )
        .expect("agregar");
    esperar(&videos, &id, "bajando", |t| {
        t.estado == EstadoDescarga::Descargando && t.progreso > 0.0
    })
    .await;
    videos.con_interfaz(Some(por.to_owned()));
    let parada = videos.transferencias().remove(0);
    assert_eq!(parada.estado, EstadoDescarga::Error);
    assert!(videos.fallo(&id).expect("motivo").contains("VPN"));
    videos.con_interfaz(None);
    esperar(&videos, &id, "terminada", |t| {
        t.estado == EstadoDescarga::Completada
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn dos_a_la_vez_el_limite_se_reparte_y_cambia_en_marcha() {
    let banco = Banco::nuevo("limite");
    let videos = banco.videos();
    videos.limites(NonZeroU32::new(1000));
    let ids: Vec<String> = [Calidad::Mejor, Calidad::P1080, Calidad::P720]
        .into_iter()
        .map(|calidad| {
            videos
                .agregar("http://127.0.0.1/lento", None, calidad, banco.descargas())
                .expect("agregar")
        })
        .collect();
    let estados: Vec<EstadoDescarga> = videos.transferencias().iter().map(|t| t.estado).collect();
    assert_eq!(
        estados,
        [
            EstadoDescarga::Descargando,
            EstadoDescarga::Descargando,
            EstadoDescarga::EnCola
        ]
    );
    esperar(&videos, &ids[0], "bajando", |t| t.progreso > 5.0).await;
    esperar(&videos, &ids[1], "bajando", |t| t.progreso > 5.0).await;
    assert_eq!(banco.arranques(), ["limite=500", "limite=500"]);
    tokio::time::sleep(Duration::from_millis(350)).await;
    videos.limites(NonZeroU32::new(1100));
    videos.limites(NonZeroU32::new(600));
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(
        banco.arranques().len(),
        2,
        "ni un cambio pequeño ni bajar un límite recién puesto relanzan"
    );
    videos.limites(None);
    for id in &ids {
        esperar(&videos, id, "completada", |t| {
            t.estado == EstadoDescarga::Completada
        })
        .await;
    }
    assert_eq!(
        banco.arranques(),
        ["limite=500", "limite=500", "limite=", "limite=", "limite="]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn quitar_a_medias_para_el_proceso_y_lleva_los_restos_a_la_papelera() {
    let banco = Banco::nuevo("quitar");
    let videos = banco.videos();
    let id = videos
        .agregar(
            "http://127.0.0.1/lento",
            None,
            Calidad::Mejor,
            banco.descargas(),
        )
        .expect("agregar");
    esperar(&videos, &id, "bajando", |t| t.progreso > 5.0).await;
    let grupo = bloquear(&videos.interior.estado)
        .entrada(&id)
        .and_then(|e| e.proceso)
        .expect("proceso");
    let _basura = crate::salud::basura::Basura::de(&banco.descargas());
    let movidas = videos.quitar(&id, false).await.expect("quitar");
    assert_eq!(movidas.len(), 1);
    assert!(videos.transferencias().is_empty());
    assert!(!banco.descargas().join(CARPETA_TRABAJO).exists());
    let vivo = std::process::Command::new("/bin/ps")
        .args(["-p", &grupo.to_string()])
        .output()
        .expect("ps");
    assert!(!vivo.status.success(), "el proceso ha terminado");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "prueba en vivo: instala los programas y baja Caminandes 3, de Blender, de YouTube"]
async fn en_vivo_analiza_y_baja_un_video_libre() {
    const URL: &str = "https://www.youtube.com/watch?v=SkVqJ1SGeL0";
    let dir = std::env::temp_dir().join(format!("undaload video vivo {}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let descargas = dir.join("Descargas");
    std::fs::create_dir_all(&descargas).expect("carpeta");
    let videos = Videos::nuevo(
        &dir.join("video"),
        GestorComponentes::nuevo(dir.join("datos")),
        None,
    );
    videos.al_preparar(|componente, estado| {
        if !matches!(estado, EstadoComponente::Preparando { .. }) {
            println!("{componente:?}: {estado:?}");
        }
    });
    let ficha = videos.analizar(URL).await.expect("ficha");
    println!("{ficha:?}\n{:?}", ficha.calidades());
    assert!(ficha.titulo.contains("Caminandes 3"));
    let prometido = nombre_de_obra(&ficha.titulo);
    let id = videos
        .agregar(
            &ficha.url,
            Some(&ficha.titulo),
            if std::env::var_os("UNDALOAD_CON_IMAGEN").is_some() {
                Calidad::P720
            } else {
                Calidad::SoloAudio
            },
            descargas,
        )
        .expect("agregar");
    // Se corta a mitad y se retoma, para probar con el programa de verdad.
    videos.limites(NonZeroU32::new(1_500_000));
    let mut pausada = false;
    let fin = loop {
        let t = videos.transferencias().remove(0);
        if !pausada && t.progreso > 10.0 {
            videos.pausar(&id).expect("pausar");
            pausada = true;
            println!("pausada al {:.1} % de {:?}", t.progreso, t.tamano);
            tokio::time::sleep(Duration::from_secs(3)).await;
            videos.limites(None);
            videos.retomar(&id).expect("retomar");
        }
        if matches!(t.estado, EstadoDescarga::Completada | EstadoDescarga::Error) {
            break t;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    };
    println!("{fin:?} {:?}", videos.fallo(&id));
    assert_eq!(fin.estado, EstadoDescarga::Completada);
    assert!(pausada, "dio tiempo a pausar");
    let ruta = fin.ruta.expect("ruta");
    assert!(ruta.is_file());
    // Lo que se enseña al añadirlo, sin el código ni signos raros.
    assert_eq!(fin.nombre, prometido);
    assert_eq!(ruta.file_stem().expect("nombre"), prometido.as_str());
    assert!(!prometido.contains('[') && !prometido.contains('：'));
    if std::env::var_os("UNDALOAD_CONSERVAR").is_none() {
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn explicar_en_clasifica_disco_volumen_y_permisos_sin_rotura() {
    let ext = Path::new("/Volumes/Respaldo/Videos");
    let casos = [
        (
            "ERROR: [Errno 5] Input/output error",
            None,
            CausaFallo::VolumenDesconectado,
        ),
        (
            "ERROR: [Errno 6] Device not configured",
            None,
            CausaFallo::VolumenDesconectado,
        ),
        (
            "ERROR: [Errno 30] Read-only file system",
            Some(ext),
            CausaFallo::VolumenDesconectado,
        ),
        (
            "ERROR: [Errno 30] Read-only file system",
            None,
            CausaFallo::CarpetaSoloLectura,
        ),
        (
            "ERROR: [Errno 13] Permission denied",
            None,
            CausaFallo::CarpetaSoloLectura,
        ),
        (
            "ERROR: [Errno 28] No space left on device",
            None,
            CausaFallo::DiscoLleno,
        ),
        (
            "ERROR: unable to download: connection reset by peer",
            None,
            CausaFallo::Servidor,
        ),
    ];
    for (err, ruta, esperada) in casos {
        let fallo = explicar_en(err, ruta);
        assert_eq!(fallo.causa, Some(esperada), "{err}");
        assert!(!fallo.rotura, "{err} no debe intentar renovar yt-dlp");
        assert!(
            fallo.texto.contains("seguirá") || fallo.texto.contains("Ajustes"),
            "{}",
            fallo.texto
        );
    }
}

#[test]
fn videos_json_corrupto_se_respalda_y_espera_auto_se_persiste() {
    let dir = std::env::temp_dir().join(format!("undaload-video-res-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let estado = dir.join("video");
    let destino = dir.join("descargas");
    std::fs::create_dir_all(&estado).expect("estado");
    std::fs::create_dir_all(&destino).expect("destino");

    let json_ruta = estado.join(ARCHIVO_ESTADO);
    std::fs::write(&json_ruta, b"{roto").expect("roto");
    let (entradas, _) = leer_lista(&json_ruta, Entrada::desde_json);
    assert!(entradas.is_empty());
    assert!(!json_ruta.exists());
    let respaldos = std::fs::read_dir(&estado)
        .expect("leer")
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains("corrupto"))
        .count();
    assert_eq!(respaldos, 1);

    let contenido = json!({
        "version": 1,
        "descargas": [{
            "id": "video:0123456789abcdef",
            "url": "https://example.com/v",
            "calidad": "1080",
            "nombre": "Ejemplo",
            "carpeta": destino.to_string_lossy(),
            "ruta_final": null,
            "estado": "error",
            "tamano": 1000,
            "progreso": 33.0,
            "fallo": "No hay permiso",
            "esperando": "carpeta_solo_lectura",
            "comprobada": true,
            "proceso": null
        }]
    });
    std::fs::write(&json_ruta, serde_json::to_vec(&contenido).expect("json")).expect("write");
    let componentes = GestorComponentes::nuevo(dir.join("datos"));
    let videos = Videos::nuevo(&estado, componentes, None);
    assert_eq!(
        videos.causa("video:0123456789abcdef"),
        Some(CausaFallo::CarpetaSoloLectura)
    );
    assert_eq!(videos.reanudar_en_espera(), 1);
    let t = videos.transferencias().remove(0);
    assert!(matches!(
        t.estado,
        EstadoDescarga::EnCola | EstadoDescarga::Descargando
    ));

    // El que espera a la red tiene su turno; si se sabe que ha vuelto, no hay que agotarlo.
    let sin_red = contenido
        .to_string()
        .replace("carpeta_solo_lectura", "red_caida");
    std::fs::write(&json_ruta, sin_red).expect("write");
    let videos = Videos::nuevo(&estado, GestorComponentes::nuevo(dir.join("datos")), None);
    assert_eq!(videos.reanudar_en_espera(), 0);
    videos.hay_red();
    assert_ne!(videos.transferencias()[0].estado, EstadoDescarga::Error);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn renombrar_un_video_sin_poder_guardarlo_deja_el_nombre_de_antes() {
    let banco = Banco::nuevo("renombrar-sin-guardar");
    let videos = banco.videos();
    let id = videos
        .agregar(
            "http://127.0.0.1/c",
            None,
            Calidad::Mejor,
            banco.descargas(),
        )
        .expect("agregar");
    std::fs::create_dir_all(banco.descargas()).expect("descargas");
    let archivo = banco.descargas().join("c.mp4");
    std::fs::write(&archivo, b"datos").expect("archivo");
    {
        let mut estado = bloquear(&videos.interior.estado);
        estado.entradas[0].ruta_final = Some(archivo.clone());
        estado.entradas[0].estado = EstadoDescarga::Completada;
        videos.guardar(&estado).expect("guardar");
    }
    let cerrada = crate::guardado::SoloLectura::en(&videos.interior.datos.clone());
    videos
        .renombrar(&id, "otro")
        .expect_err("no se ha guardado");
    assert!(archivo.exists(), "sigue donde la lista dice");
    drop(cerrada);
    let nueva = videos.renombrar(&id, "otro").expect("a la segunda");
    assert!(nueva.exists() && !archivo.exists());
}

/// Lo que lleva dentro un archivo, según el `ffprobe` que instala la app.
fn por_dentro(datos: &Path, ruta: &Path) -> Value {
    let salida = std::process::Command::new(datos.join("ffmpeg/ffprobe"))
        .args([
            "-v",
            "error",
            "-of",
            "json",
            "-show_streams",
            "-show_chapters",
            "-show_format",
        ])
        .arg(ruta)
        .output()
        .expect("ffprobe");
    serde_json::from_slice(&salida.stdout).expect("json")
}

async fn hasta_acabar(videos: &Videos, id: &str) -> Transferencia {
    let desde = Instant::now();
    loop {
        let t = videos
            .transferencias()
            .into_iter()
            .find(|t| t.infohash == id)
            .expect("en la lista");
        if matches!(t.estado, EstadoDescarga::Completada | EstadoDescarga::Error) {
            println!(
                "{:?} en {:.1} s: {:?} {:?} {:?}",
                t.estado,
                desde.elapsed().as_secs_f64(),
                t.ruta,
                videos.dentro(id),
                videos.fallo(id)
            );
            return t;
        }
        let fase = videos.fase(id);
        assert!(desde.elapsed() < Duration::from_secs(60), "{fase:?} {t:?}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Con los programas de verdad, dentro de su caja y por el túnel. Los programas ya instalados se pueden dar
/// en `UNDALOAD_PRUEBA_DATOS`, para no bajarlos otra vez.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "prueba en vivo: lee un canal de Blender y baja vídeos cortos suyos"]
async fn en_vivo_calidades_extras_y_listas() {
    let dir = std::env::temp_dir().join(format!("undaload webs vivo {}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let descargas = dir.join("Descargas");
    std::fs::create_dir_all(&descargas).expect("carpeta");
    let datos =
        std::env::var_os("UNDALOAD_PRUEBA_DATOS").map_or_else(|| dir.join("datos"), PathBuf::from);
    let videos = Videos::nuevo(
        &dir.join("video"),
        GestorComponentes::nuevo(datos.clone()),
        None,
    );
    videos.preparar().await.expect("programas");

    // El canal entero, según llega.
    let (antes, primera) = (Instant::now(), Arc::new(Mutex::new(None)));
    let apunta = primera.clone();
    let Contenido::Lista(canal) = videos
        .mirar_seguido("https://www.youtube.com/@BlenderOfficial", move |_| {
            bloquear(&apunta).get_or_insert(antes.elapsed());
            true
        })
        .await
        .expect("canal")
    else {
        panic!("es un canal");
    };
    println!(
        "canal: {} vídeos en {:.1} s, el primero en {:.1} s",
        canal.elementos.len(),
        antes.elapsed().as_secs_f64(),
        bloquear(&primera).expect("alguno").as_secs_f64()
    );
    assert!(canal.canal && canal.completa && canal.elementos.len() > 1000);

    // Uno con subtítulos de su autor y capítulos: lo que se dice que pesa es lo que pesa.
    let url = "https://www.youtube.com/watch?v=MF1qEhBSfq4";
    let ficha = videos.analizar(url).await.expect("ficha");
    let opciones = Opciones {
        subtitulos: Subtitulos::Estos(vec!["en".into()]),
        ..Opciones::default()
    };
    let dicho = ficha.formatos.version(Calidad::P720, &opciones);
    let peso = dicho.and_then(|v| v.peso).expect("lo dice la página");
    let id = videos
        .agregar_con_nombre(url, None, Calidad::P720, &opciones, descargas.clone(), None)
        .expect("alta");
    let t = hasta_acabar(&videos, &id).await;
    let real = t.tamano.expect("tamaño");
    println!("dicho {peso:?}, real {real}");
    assert!(peso.exacto && real.abs_diff(peso.bytes) < peso.bytes / 10);
    let dentro = por_dentro(&datos, &t.ruta.expect("ruta"));
    let pistas = dentro["streams"].as_array().expect("pistas");
    let hay = |tipo: &str| pistas.iter().any(|p| p["codec_type"] == tipo);
    assert!(hay("subtitle") && hay("audio"));
    assert!(pistas.iter().any(|p| p["disposition"]["attached_pic"] == 1));
    assert!(dentro["chapters"].as_array().is_some_and(|c| c.len() > 1));
    assert_eq!(dentro["format"]["tags"]["artist"], "Blender");

    // Solo el sonido, tal cual y en MP3, con su carátula.
    for (calidad, extension) in [(Calidad::SoloAudio, "m4a"), (Calidad::Mp3, "mp3")] {
        let id = videos
            .agregar(url, None, calidad, descargas.clone())
            .expect("alta");
        let ruta = hasta_acabar(&videos, &id).await.ruta.expect("ruta");
        assert_eq!(ruta.extension().expect("extensión"), extension);
        let dentro = por_dentro(&datos, &ruta);
        let pistas = dentro["streams"].as_array().expect("pistas");
        assert!(pistas.iter().any(|p| p["disposition"]["attached_pic"] == 1));
    }

    // Unos subtítulos traducidos, que YouTube suele negar: el vídeo baja igual.
    let id = videos
        .agregar_con_nombre(
            "https://www.youtube.com/watch?v=SkVqJ1SGeL0",
            None,
            Calidad::Hasta(240),
            &Opciones {
                subtitulos: Subtitulos::Estos(vec!["es".into()]),
                ..Opciones::default()
            },
            descargas.clone(),
            None,
        )
        .expect("alta");
    assert_eq!(
        hasta_acabar(&videos, &id).await.estado,
        EstadoDescarga::Completada
    );
    videos.cerrar().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// Un trozo con sus subtítulos y un vídeo partido por capítulos, con los programas de verdad.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "prueba en vivo: baja un trozo y unos capítulos de Blender"]
async fn en_vivo_trozos_y_capitulos() {
    let dir = std::env::temp_dir().join(format!("undaload trozos vivo {}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let descargas = dir.join("Descargas");
    std::fs::create_dir_all(&descargas).expect("carpeta");
    let datos =
        std::env::var_os("UNDALOAD_PRUEBA_DATOS").map_or_else(|| dir.join("datos"), PathBuf::from);
    let videos = Videos::nuevo(
        &dir.join("video"),
        GestorComponentes::nuevo(datos.clone()),
        None,
    );
    videos.preparar().await.expect("programas");
    videos.quitar_patrocinios(true);
    let pedir = |url: &str, calidad, opciones: Opciones| {
        videos
            .agregar_con_nombre(url, None, calidad, &opciones, descargas.clone(), None)
            .expect("alta")
    };
    let segundos = |d: &Value| -> f64 {
        d["format"]["duration"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .expect("duración")
    };
    let corto = "https://www.youtube.com/watch?v=MF1qEhBSfq4";
    let subtitulos = Subtitulos::Estos(vec!["en".into()]);

    let trozo = pedir(
        corto,
        Calidad::Hasta(240),
        Opciones {
            trozo: Some(Trozo {
                desde: 10,
                hasta: Some(25),
            }),
            subtitulos: subtitulos.clone(),
            ..Opciones::default()
        },
    );
    let partido = pedir(
        corto,
        Calidad::Hasta(240),
        Opciones {
            partir: true,
            subtitulos,
            ..Opciones::default()
        },
    );
    let ruta = hasta_acabar(&videos, &trozo).await.ruta.expect("trozo");
    let dentro = por_dentro(&datos, &ruta);
    assert!(
        (segundos(&dentro) - 15.0).abs() < 4.0,
        "{}",
        segundos(&dentro)
    );
    let pistas = dentro["streams"].as_array().expect("pistas");
    assert!(pistas.iter().any(|p| p["codec_type"] == "subtitle"));

    let primero = hasta_acabar(&videos, &partido)
        .await
        .ruta
        .expect("capítulos");
    let carpeta = primero.parent().expect("carpeta");
    let suyos: Vec<Transferencia> = videos
        .transferencias()
        .into_iter()
        .filter(|t| t.ruta.as_deref().is_some_and(|r| r.starts_with(carpeta)))
        .filter(|t| t.infohash != trozo)
        .collect();
    println!("{:?}", suyos.iter().map(|t| &t.nombre).collect::<Vec<_>>());
    assert!(suyos.len() > 1 && suyos[0].nombre.starts_with("01 - "));
    assert!(suyos.iter().all(|t| t.estado == EstadoDescarga::Completada));

    videos.cerrar().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// La emisión de la Estación Espacial, desde ahora y parada a los pocos segundos.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "prueba en vivo: graba unos segundos de la NASA"]
async fn en_vivo_graba_un_directo_y_lo_para() {
    let dir = std::env::temp_dir().join(format!("undaload directo vivo {}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let descargas = dir.join("Descargas");
    std::fs::create_dir_all(&descargas).expect("carpeta");
    let datos =
        std::env::var_os("UNDALOAD_PRUEBA_DATOS").map_or_else(|| dir.join("datos"), PathBuf::from);
    let videos = Videos::nuevo(
        &dir.join("video"),
        GestorComponentes::nuevo(datos.clone()),
        None,
    );
    videos.preparar().await.expect("programas");
    let opciones = Opciones {
        directo: Some(Directo {
            desde_el_principio: false,
            cuando: 1,
        }),
        ..Opciones::default()
    };
    let url = "https://www.youtube.com/watch?v=-7rurBIgjgw";
    let directo = videos
        .agregar_con_nombre(url, None, Calidad::Hasta(360), &opciones, descargas, None)
        .expect("alta");
    let grabando = |t: &Transferencia| t.tamano.is_some_and(|b| b > 200_000);
    esperar(&videos, &directo, "grabando", grabando).await;
    tokio::time::sleep(Duration::from_secs(12)).await;
    println!("{:?}", videos.fase(&directo));
    videos.pausar(&directo).expect("parar");
    let ruta = hasta_acabar(&videos, &directo).await.ruta.expect("grabado");
    let dentro = por_dentro(&datos, &ruta);
    let segundos: f64 = dentro["format"]["duration"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .expect("duración");
    println!("grabados {segundos:.1} s");
    assert!(segundos > 8.0);
    videos.cerrar().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// Un `.m3u8` y un `.mpd` sueltos, de los que se publican para probar reproductores.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "prueba en vivo: baja en pequeño dos copias de Big Buck Bunny"]
async fn en_vivo_manifiestos_sueltos() {
    let dir = std::env::temp_dir().join(format!("undaload sueltos vivo {}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let descargas = dir.join("Descargas");
    std::fs::create_dir_all(&descargas).expect("carpeta");
    let datos =
        std::env::var_os("UNDALOAD_PRUEBA_DATOS").map_or_else(|| dir.join("datos"), PathBuf::from);
    let videos = Videos::nuevo(
        &dir.join("video"),
        GestorComponentes::nuevo(datos.clone()),
        None,
    );
    videos.preparar().await.expect("programas");
    let con_titulo = "https://test-streams.mux.dev/x36xhzz/x36xhzz.m3u8#undaload=%7B%22pagina%22%3A%22https%3A%2F%2Fexample.org%2F%22%2C%22titulo%22%3A%22El%20conejo%22%7D";
    for (url, titulo, calidad) in [
        (con_titulo, "El conejo", Calidad::Hasta(200)),
        (
            "https://dash.akamaized.net/akamai/bbb_30fps/bbb_30fps.mpd",
            "bbb_30fps",
            Calidad::Hasta(180),
        ),
    ] {
        let ficha = videos.analizar(url).await.expect("ficha");
        assert_eq!((ficha.titulo.as_str(), ficha.url.as_str()), (titulo, url));
        println!("{:?}", ficha.calidades());
        let id = videos
            .agregar(url, Some(&ficha.titulo), calidad, descargas.clone())
            .expect("alta");
        let ruta = hasta_acabar(&videos, &id).await.ruta.expect("ruta");
        let dentro = por_dentro(&datos, &ruta);
        let pistas = dentro["streams"].as_array().expect("pistas");
        for tipo in ["video", "audio"] {
            assert!(pistas.iter().any(|p| p["codec_type"] == tipo), "{tipo}");
        }
    }
    videos.cerrar().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// Los que aguardan dentro empiezan por el orden en que llegaron a la cola, y no por el de alta.
#[tokio::test(flavor = "multi_thread")]
async fn los_que_aguardan_empiezan_por_su_turno() {
    let banco = Banco::nuevo("turno");
    let videos = banco.videos();
    videos.a_la_vez(Some(1));
    let ids = [Calidad::Mejor, Calidad::P1080, Calidad::P720].map(|calidad| {
        videos
            .agregar("http://127.0.0.1/lento", None, calidad, banco.descargas())
            .expect("agregar")
    });
    for i in [1, 2] {
        videos.pausar(&ids[i]).expect("pausa");
    }
    for i in [2, 1] {
        videos.retomar(&ids[i]).expect("a la cola");
    }
    videos.pausar(&ids[0]).expect("pausa");
    esperar(&videos, &ids[2], "la suya", |t| {
        t.estado == EstadoDescarga::Descargando
    })
    .await;
    let otra = videos
        .transferencias()
        .into_iter()
        .find(|t| t.infohash == ids[1]);
    assert_eq!(otra.map(|t| t.estado), Some(EstadoDescarga::EnCola));
}

/// Con un certificado malo no se ve nada, se llegue como se llegue: en mayúsculas, por una redirección o en un trozo. Con
/// el ffmpeg de verdad y servidores de este Mac.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "necesita los programas en UNDALOAD_PRUEBA_DATOS"]
async fn de_un_certificado_malo_no_se_fia_por_ningun_camino() {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let datos = PathBuf::from(std::env::var_os("UNDALOAD_PRUEBA_DATOS").expect("los programas"));
    let dir = std::env::temp_dir().join(format!("undaload-certificado-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("carpeta");
    let videos = Videos::con_politica(
        &dir.join("video"),
        GestorComponentes::nuevo(datos),
        None,
        PoliticaRed::PRUEBAS_LOCAL,
        Duration::from_millis(50),
    );
    let programas = videos.preparar().await.expect("programas");
    let hacer = |programa: &Path, argumentos: &str| {
        let hecho = std::process::Command::new(programa)
            .args(argumentos.split(' '))
            .current_dir(&dir)
            .output()
            .expect("se lanza");
        assert!(hecho.status.success(), "{argumentos}");
    };
    hacer(
        &programas.ffmpeg,
        "-loglevel error -f lavfi -i testsrc=d=6:s=160x90:r=10 -c:v mpeg2video -f hls -hls_time 1 \
         -hls_list_size 0 a.m3u8",
    );
    let openssl = Path::new("/usr/bin/openssl");
    hacer(
        openssl,
        "req -x509 -newkey rsa:2048 -nodes -keyout k.pem -out c.pem -days 2 -subj /CN=127.0.0.1",
    );
    let libre = std::net::TcpListener::bind("127.0.0.1:0").expect("puerto");
    let malo = libre.local_addr().expect("puerto").port();
    drop(libre);
    let dicho = dir.join("dicho.txt");
    let salida = std::fs::File::create(&dicho).expect("salida");
    let mut servidor = std::process::Command::new(openssl)
        .args([
            "s_server", "-WWW", "-cert", "c.pem", "-key", "k.pem", "-accept",
        ])
        .arg(malo.to_string())
        .current_dir(&dir)
        .stdin(std::process::Stdio::null())
        .stdout(salida.try_clone().expect("salida"))
        .stderr(salida)
        .spawn()
        .expect("servidor");
    // Otro sin cifrar: da lo que hay y, en `/lleva/`, manda al del certificado malo.
    let escucha = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("web");
    let claro = escucha.local_addr().expect("puerto").port();
    let lista = std::fs::read_to_string(dir.join("a.m3u8")).expect("lista");
    let trozos = |por: String| -> String {
        let linea = |l: &str| {
            if l.starts_with('#') {
                format!("{l}\n")
            } else {
                format!("{por}{l}\n")
            }
        };
        lista.lines().map(linea).collect()
    };
    let guardar = |nombre: &str, texto| std::fs::write(dir.join(nombre), texto).expect("lista");
    guardar("trozos.m3u8", trozos(format!("https://127.0.0.1:{malo}/")));
    guardar(
        "salto.m3u8",
        trozos(format!("http://127.0.0.1:{claro}/lleva/")),
    );
    let raiz = dir.clone();
    tokio::spawn(async move {
        while let Ok((mut c, _)) = escucha.accept().await {
            let mut pide = vec![0; 8192];
            let n = c.read(&mut pide).await.unwrap_or(0);
            let pide = String::from_utf8_lossy(&pide[..n]).into_owned();
            let que = pide
                .split(' ')
                .nth(1)
                .unwrap_or("/")
                .trim_start_matches('/');
            let (cabeza, dato) = match que.strip_prefix("lleva/") {
                Some(resto) => (
                    format!("302 Found\r\nLocation: https://127.0.0.1:{malo}/{resto}"),
                    Vec::new(),
                ),
                None => (
                    "200 OK".to_owned(),
                    std::fs::read(raiz.join(que)).unwrap_or_default(),
                ),
            };
            let largo = dato.len();
            let cabeza = format!(
                "HTTP/1.1 {cabeza}\r\nContent-Length: {largo}\r\nConnection: close\r\n\r\n"
            );
            let _ = c.write_all(cabeza.as_bytes()).await;
            let _ = c.write_all(&dato).await;
        }
    });
    let mut antes = 0;
    for por in [
        format!("https://127.0.0.1:{malo}/a.m3u8"),
        format!("HTTPS://127.0.0.1:{malo}/a.m3u8"),
        format!("http://127.0.0.1:{claro}/lleva/a.m3u8"),
        format!("http://127.0.0.1:{claro}/trozos.m3u8"),
        format!("http://127.0.0.1:{claro}/salto.m3u8"),
    ] {
        assert!(videos.ver_suelta(&por).await.is_err(), "se ha visto: {por}");
        let oido = std::fs::read_to_string(&dicho).expect("dicho");
        assert!(!oido.contains("FILE:"), "le ha pedido algo: {por}\n{oido}");
        // Ha llegado hasta él y ha colgado al ver su certificado.
        let avisos = oido.matches("alert").count();
        assert!(avisos > antes, "no lo ha intentado: {por}\n{oido}");
        antes = avisos;
    }
    // Lo mismo sin cifrar, y en mayúsculas, sí se ve.
    let bueno = videos
        .ver_suelta(&format!("HTTP://127.0.0.1:{claro}/a.m3u8"))
        .await;
    let motivo = bueno.as_ref().err().map(ToString::to_string);
    let _ = servidor.kill();
    let _ = servidor.wait();
    assert!(bueno.is_ok(), "{motivo:?}");
    drop(bueno);
    videos.cerrar().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// Con los programas de verdad y encerrados: solo pueden salir por el paso, y el paso pide su clave. Todo en este Mac.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "necesita los programas en UNDALOAD_PRUEBA_DATOS"]
async fn los_programas_de_verdad_salen_por_el_paso_con_su_clave() {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let datos = PathBuf::from(std::env::var_os("UNDALOAD_PRUEBA_DATOS").expect("los programas"));
    let web = PathBuf::from(std::env::var_os("UNDALOAD_PRUEBA_WEB").expect("un a.m3u8"));
    let dir = std::env::temp_dir().join(format!("undaload paso {}", std::process::id()));
    let descargas = dir.join("Descargas");
    std::fs::create_dir_all(&descargas).expect("carpeta");
    let escucha = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("web");
    let puerto = escucha.local_addr().expect("puerto").port();
    let vistas = Arc::new(Mutex::new(Vec::new()));
    let apunta = vistas.clone();
    tokio::spawn(async move {
        while let Ok((mut c, _)) = escucha.accept().await {
            let (web, apunta) = (web.clone(), apunta.clone());
            tokio::spawn(async move {
                let mut pide = vec![0; 8192];
                let n = c.read(&mut pide).await.unwrap_or(0);
                let pide = String::from_utf8_lossy(&pide[..n]).into_owned();
                assert!(
                    !pide.to_lowercase().contains("proxy-"),
                    "la clave no sale: {pide}"
                );
                apunta.lock().expect("vistas").push(pide.to_lowercase());
                let que = pide
                    .split(' ')
                    .nth(1)
                    .unwrap_or("/")
                    .trim_start_matches('/');
                let (estado, dato) = match std::fs::read(web.join(que)) {
                    Ok(dato) => ("200 OK", dato),
                    Err(_) => ("404 Not Found", Vec::new()),
                };
                let cabeza = format!(
                    "HTTP/1.1 {estado}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    dato.len()
                );
                let _ = c.write_all(cabeza.as_bytes()).await;
                let _ = c.write_all(&dato).await;
            });
        }
    });
    let videos = Videos::con_politica(
        &dir.join("video"),
        GestorComponentes::nuevo(datos),
        None,
        PoliticaRed::PRUEBAS_LOCAL,
        Duration::from_millis(50),
    );
    let url = format!("http://127.0.0.1:{puerto}/a.m3u8");
    // `yt-dlp`, con lo suyo en un archivo que solo lee la persona.
    let mut orden = {
        let herramientas = videos.preparar().await.expect("programas");
        videos
            .comando(&herramientas, None, None)
            .await
            .expect("orden")
    };
    let clave = videos.tunel().await.expect("paso").clave().to_owned();
    let dicha = format!("{:?}", orden.as_std().get_args().collect::<Vec<_>>());
    assert!(
        !dicha.contains(&clave) && dicha.contains("paso.conf"),
        "{dicha}"
    );
    use std::os::unix::fs::PermissionsExt as _;
    let permisos = std::fs::metadata(dir.join("video/paso.conf")).expect("escrito");
    assert_eq!(permisos.permissions().mode() & 0o777, 0o600);
    orden.args(["--use-extractors", "generic", "-J", "--", &url]);
    let fin = orden.output().await.expect("yt-dlp");
    let quejas = String::from_utf8_lossy(&fin.stderr).into_owned();
    assert!(fin.status.success(), "yt-dlp: {quejas}");
    assert!(!quejas.contains(&clave));
    // Y `ffmpeg`, que la lleva en su entorno.
    let suena = videos.ver_suelta(&url).await;
    let motivo = suena.as_ref().err().map(ToString::to_string);
    assert!(suena.is_ok(), "ffmpeg: {motivo:?}");
    drop(suena);
    let agente = format!("user-agent: {}", undaload_sources::agente()).to_lowercase();
    let vistas = vistas.lock().expect("vistas").clone();
    let trozo = |p: &String| p.starts_with("get /a0.ts ") && p.contains(&agente);
    assert!(vistas.iter().any(trozo), "ffmpeg no sale: {vistas:#?}");
    videos.cerrar().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// Una emisión de verdad se abre, cifrada: la de muestra de Apple y una radio pública.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "prueba en vivo: ve unos segundos de dos emisiones"]
async fn en_vivo_se_ven_las_emisiones_por_su_lista() {
    let datos = PathBuf::from(std::env::var_os("UNDALOAD_PRUEBA_DATOS").expect("los programas"));
    let dir = std::env::temp_dir().join(format!("undaload emisiones {}", std::process::id()));
    let videos = Videos::nuevo(&dir.join("video"), GestorComponentes::nuevo(datos), None);
    for url in [
        "https://devstreaming-cdn.apple.com/videos/streaming/examples/img_bipbop_adv_example_fmp4/master.m3u8",
        "https://rtvelivestream.rtve.es/rtvesec/rne/rne_r1_main.m3u8",
    ] {
        let vista = videos.ver_suelta(url).await;
        let motivo = vista.as_ref().err().map(ToString::to_string);
        assert!(vista.is_ok(), "{url}: {motivo:?}");
    }
    videos.cerrar().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// Un vídeo del navegador con Tor puesto: los programas salen por su propio paso, que solo lleva a Tor, con pocos trozos a la
/// vez y sin cuentas; el nombre no se pregunta, y una VPN elegida para lo demás no lo para.
#[tokio::test(flavor = "multi_thread")]
async fn un_video_del_navegador_va_por_su_paso_y_no_pregunta_el_nombre() {
    use crate::por_tor::pruebas::de_mentira;
    use undaload_sources::red_privada::{EstadoTor, Via};
    let dir = std::env::temp_dir().join(format!("undaload-video-tor-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let videos = Videos::con_politica(
        &dir.join("video"),
        GestorComponentes::nuevo(dir.join("programas")),
        Some("utun4".to_owned()),
        PoliticaRed::PRUEBAS_LOCAL,
        Duration::from_millis(50),
    );
    let tor = de_mentira(1);
    videos.con_tor(tor.tor.clone());
    let suyo = videos.por_tor(true);
    const PAGINA: &str = "https://videos.example/faro";
    assert!(
        videos.comprobar_direccion(PAGINA).await.is_err(),
        "por la VPN no van"
    );
    // Preguntar el nombre lo cortaría el encierro de las pruebas, y acabaría en error.
    assert!(suyo.comprobar_direccion(PAGINA).await.is_ok());
    assert!(
        suyo.comprobar_direccion("http://videos.example/faro")
            .await
            .is_err()
    );
    let programa = dir.join("programas/yt-dlp");
    std::fs::create_dir_all(dir.join("programas")).expect("carpeta");
    std::fs::write(&programa, "").expect("programa");
    let herramientas = HerramientasVideo {
        ytdlp: programa.clone(),
        deno: programa.clone(),
        ffmpeg: programa.clone(),
        ffprobe: programa.clone(),
    };
    let orden = suyo
        .comando(&herramientas, None, None)
        .await
        .expect("orden");
    let dicha = format!("{:?}", orden.as_std().get_args().collect::<Vec<_>>());
    assert!(dicha.contains("paso-de-tor.conf"), "{dicha}");
    let paso = std::fs::read_to_string(dir.join("video/paso-de-tor.conf")).expect("escrito");
    let (de_tor, normal) = (
        suyo.tunel().await.expect("paso"),
        videos.tunel().await.expect("paso"),
    );
    assert_ne!(de_tor.puerto(), normal.puerto());
    assert!(
        paso.contains(&format!("127.0.0.1:{}", de_tor.puerto())),
        "{paso}"
    );
    // El suyo queda apuntado, y al volver a abrir la app sigue siendo por Tor. Sin él espera y lo dice.
    tor.estado.send_replace(EstadoTor::Apagada);
    let id = suyo
        .que_no_empiece(true)
        .agregar(PAGINA, Some("Faro"), Calidad::Mejor, dir.clone())
        .expect("alta");
    assert!(videos.nacio_por_tor(&id));
    let entrada = bloquear(&videos.interior.estado).entrada(&id).cloned();
    let entrada = Entrada::desde_json(&entrada.expect("está").a_json()).expect("vuelve");
    assert!(entrada.por_tor);
    let args = argumentos_bajar(&entrada, None);
    let args: Vec<_> = args.iter().map(|a| a.to_string_lossy()).collect();
    let trozos = args
        .iter()
        .position(|a| a == "--concurrent-fragments")
        .expect("lo lleva");
    assert_eq!(args[trozos + 1], "2");
    let falta = suyo.comprobar_direccion(PAGINA).await.expect_err("apagada");
    assert_eq!(falta.causa, Some(CausaFallo::RedCaida));
    assert!(
        falta.texto.contains("la búsqueda privada está apagada"),
        "{}",
        falta.texto
    );
    tor.estado.send_replace(EstadoTor::Lista);
    for (via, va) in [
        (Via::Avisando, false),
        (Via::Esperando, false),
        (Via::Normal, true),
    ] {
        tor.via.send_replace(via);
        assert_eq!(
            suyo.comprobar_direccion(PAGINA).await.is_ok(),
            va,
            "{via:?}"
        );
    }
    assert!(tor.pedidos().is_empty(), "mirar si se puede no pide nada");
    let _ = std::fs::remove_dir_all(&dir);
}
