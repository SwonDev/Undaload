//! Grabar lo que se está emitiendo: desde ahora o desde el principio, hasta que acabe o la persona lo pare. Lo
//! grabado no se pierde nunca: al parar, al cortarse la emisión o al cerrarse la app se monta con lo que haya.

use super::*;

/// Lo que se espera a que `yt-dlp` una lo que ha grabado desde el principio, que pueden ser horas.
pub(super) const ESPERA_MONTAJE: Duration = Duration::from_secs(10 * 60);
/// Y a que `ffmpeg` cierre lo que graba desde ahora.
pub(super) const ESPERA_CORTE: Duration = Duration::from_secs(12);
/// Cada cuánto se mira lo que ocupa lo que baja `ffmpeg`, que no lo va diciendo.
pub(super) const CADA_MIRADA: Duration = Duration::from_secs(1);
/// Cada cuánto se pregunta por una emisión que ya debería haber empezado.
const CADA_PREGUNTA: Duration = Duration::from_secs(30);
/// Lo que se adelanta uno a la hora anunciada.
const ANTELACION: i64 = 60;
/// YouTube solo guarda lo último de una emisión que no acaba.
const LO_QUE_GUARDA: i64 = 120 * 60 * 60;

/// Cómo se graba una emisión.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Directo {
    /// Desde que empezó, y no desde ahora.
    pub desde_el_principio: bool,
    /// Cuándo se pidió, en segundos Unix: dos grabaciones de lo mismo son dos archivos.
    pub cuando: i64,
}

/// Una emisión en marcha o por empezar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Emision {
    /// Cuándo empezó o empezará, en segundos Unix, si lo dice.
    pub empieza: Option<i64>,
    /// Aún no ha empezado.
    pub por_empezar: bool,
    /// Se puede grabar lo que ya ha pasado.
    pub desde_el_principio: bool,
}

/// Lee si algo se está emitiendo.
pub(super) fn leer_emision(datos: &Value, ahora: i64) -> Option<Emision> {
    let por_empezar = datos["live_status"].as_str() == Some("is_upcoming");
    let en_marcha = datos["is_live"].as_bool() == Some(true)
        || datos["live_status"].as_str() == Some("is_live");
    if !por_empezar && !en_marcha {
        return None;
    }
    let empieza = datos["release_timestamp"].as_i64();
    let suyo = matches!(
        datos["extractor_key"].as_str(),
        Some("Youtube" | "TwitchStream")
    );
    Some(Emision {
        empieza,
        por_empezar,
        desde_el_principio: suyo
            && !por_empezar
            && empieza.is_some_and(|e| ahora - e < LO_QUE_GUARDA),
    })
}

pub(super) fn ahora_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// ¿Lleva esta línea lo que dice `yt-dlp` de algo que aún no ha empezado?
pub(super) fn aun_no_empieza(errores: &str) -> bool {
    let minusculas = errores.to_lowercase();
    ["event will begin", "premieres in", "not currently live"]
        .iter()
        .any(|f| minusculas.contains(f))
}

/// Junta en su archivo los trozos que quedaron sueltos y devuelve cada pista grabada, por su nombre.
pub(super) fn juntar_pistas(partes: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut pistas: Vec<PathBuf> = Vec::new();
    let mut trozos: HashMap<PathBuf, Vec<(u64, PathBuf)>> = HashMap::new();
    let Ok(archivos) = std::fs::read_dir(partes) else {
        return Ok(pistas);
    };
    for archivo in archivos.flatten() {
        if !archivo.file_type()?.is_file() {
            continue;
        }
        let ruta = archivo.path();
        let nombre = archivo.file_name().to_string_lossy().into_owned();
        if let Some((pista, numero)) = nombre.rsplit_once("-Frag") {
            // El que estaba llegando acaba en `.part` y no vale.
            if let Ok(numero) = numero.parse() {
                let pista = partes.join(pista);
                trozos.entry(pista).or_default().push((numero, ruta));
            }
            continue;
        }
        let extension = Path::new(&nombre)
            .extension()
            .map(|e| e.to_string_lossy().into_owned())
            .unwrap_or_default();
        if ["part", "mp4", "mkv", "webm", "m4a", "ts"].contains(&extension.as_str()) {
            pistas.push(ruta);
        }
    }
    for (pista, mut suyos) in trozos {
        suyos.sort_unstable();
        let mut todo = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&pista)?;
        for (_, trozo) in suyos {
            std::io::copy(&mut std::fs::File::open(&trozo)?, &mut todo)?;
            // Ya está en su sitio: si esto se corta aquí, no se pone dos veces.
            std::fs::remove_file(&trozo)?;
        }
        if !pistas.contains(&pista) {
            pistas.push(pista);
        }
    }
    pistas.retain(|p| p.metadata().is_ok_and(|m| m.len() > 0));
    pistas.sort();
    Ok(pistas)
}

impl Videos {
    /// Monta lo que se haya grabado de una emisión. `None` si no dio tiempo a nada.
    pub(super) async fn montar_grabacion(
        &self,
        entrada: &Entrada,
        trabajo: &Path,
        herramientas: &HerramientasVideo,
    ) -> std::result::Result<Option<PathBuf>, Fallo> {
        self.fijar_fase(&entrada.id, Fase::Uniendo);
        let pistas = juntar_pistas(&trabajo.join("partes"))
            .map_err(|e| Fallo::desde_io(&e, &entrada.carpeta))?;
        let listo = trabajo.join("listo");
        if pistas.is_empty() {
            // Puede haberle dado tiempo a acabarlo sin llegar a decirlo.
            return juntar_pistas(&listo)
                .map(|hechas| hechas.into_iter().next())
                .map_err(|e| Fallo::desde_io(&e, &entrada.carpeta));
        }
        crear_carpeta_segura(&listo).map_err(|e| Fallo::desde_io(&e, &entrada.carpeta))?;
        let mut fallo = None;
        // En MP4 si cabe; si no, en MKV, donde cabe todo.
        for extension in ["mp4", "mkv"] {
            let salida = listo.join(format!("grabado.{extension}"));
            let mut args: Vec<OsString> = Vec::new();
            for pista in &pistas {
                args.extend(["-i".into(), pista.into()]);
            }
            for i in 0..pistas.len() {
                args.extend(["-map".into(), format!("{i}:v?").into()]);
                args.extend(["-map".into(), format!("{i}:a?").into()]);
            }
            args.extend(["-c", "copy", "-movflags", "+faststart"].map(OsString::from));
            args.extend([
                "-metadata".into(),
                format!("title={}", entrada.nombre).into(),
            ]);
            args.extend([
                "-metadata".into(),
                format!("comment={}", entrada.url).into(),
            ]);
            args.push((&salida).into());
            match self.montar(herramientas, trabajo, &args).await {
                Ok(()) => return Ok(Some(salida)),
                Err(e) => fallo = Some(e),
            }
            let _ = std::fs::remove_file(&salida);
        }
        Err(fallo.unwrap_or_else(|| Fallo::definitivo("No se pudo montar lo grabado")))
    }

    /// Espera a que empiece una emisión. `false` si se pidió parar antes.
    pub(super) async fn esperar_a_que_empiece(
        &self,
        id: &str,
        entrada: &Entrada,
        orden: &mut watch::Receiver<Orden>,
    ) -> std::result::Result<bool, Fallo> {
        loop {
            let ficha = tokio::select! {
                ficha = self.leer_video(&entrada.url, None) => ficha?,
                () = parada(orden) => return Ok(false),
            };
            let Some(emision) = ficha.emision.filter(|e| e.por_empezar) else {
                return Ok(true);
            };
            self.fijar_fase(id, Fase::Esperando(emision.empieza));
            let falta = emision
                .empieza
                .map_or(0, |e| e - ANTELACION - ahora_unix())
                .max(0);
            let falta = Duration::from_secs(falta.unsigned_abs()).max(CADA_PREGUNTA);
            // Con el Mac dormido el reloj de espera se para: no se duerme de un tirón.
            let hasta = std::time::SystemTime::now() + falta;
            while std::time::SystemTime::now() < hasta {
                tokio::select! {
                    () = tokio::time::sleep(CADA_PREGUNTA) => {}
                    () = parada(orden) => return Ok(false),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_sabe_si_se_emite_y_desde_cuando_se_puede_grabar() {
        let ahora = 1_798_000_000;
        let leer = |estado: &str, empezo: i64, web: &str| {
            leer_emision(
                &json!({"live_status": estado, "release_timestamp": empezo, "extractor_key": web}),
                ahora,
            )
        };
        let reciente = leer("is_live", ahora - 7_200, "Youtube").expect("en directo");
        assert!(reciente.desde_el_principio && !reciente.por_empezar);
        // La de la Estación Espacial lleva días: de su principio ya no queda nada.
        assert!(
            !leer("is_live", ahora - 600_000, "Youtube")
                .expect("sí")
                .desde_el_principio
        );
        assert!(
            !leer("is_live", ahora - 7_200, "Otra")
                .expect("sí")
                .desde_el_principio
        );
        let programada = leer("is_upcoming", ahora + 60, "Youtube").expect("programada");
        assert!(programada.por_empezar && !programada.desde_el_principio);
        assert_eq!(leer("was_live", ahora - 9_000, "Youtube"), None);
    }

    /// Como lo deja `yt-dlp` si se corta en seco: unos trozos ya pegados y otros sueltos.
    #[test]
    fn los_trozos_sueltos_se_pegan_por_orden_y_una_sola_vez() {
        let base = std::env::temp_dir().join(format!("undaload-trozos-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("base");
        for (nombre, texto) in [
            ("a.f140.mp4.part", "0"),
            ("a.f140.mp4.part-Frag10", "10"),
            ("a.f140.mp4.part-Frag9", "9"),
            ("a.f140.mp4.part-Frag11.part", "a medias"),
            ("a.f299.mp4.part-Frag1", "imagen"),
            ("a.f140.mp4.ytdl", "{}"),
            ("a.jpg", "carátula"),
            ("vacia.mp4.part", ""),
        ] {
            std::fs::write(base.join(nombre), texto).expect(nombre);
        }
        for _ in 0..2 {
            let pistas = juntar_pistas(&base).expect("pistas");
            let leidas: Vec<String> = pistas
                .iter()
                .map(|p| std::fs::read_to_string(p).expect("leer"))
                .collect();
            assert_eq!(leidas, ["0910", "imagen"]);
        }
        let _ = std::fs::remove_dir_all(&base);
    }
}
