use super::*;

/// Versión que dice tener un `yt-dlp`.
pub(super) async fn version_ytdlp(binario: &Path) -> Result<String> {
    let mesa = muestras::Mesa::nueva()?;
    let argumentos = ["--ignore-config", "--no-plugin-dirs", "--version"];
    let salida = muestras::encerrado(binario, &mesa.0, &[], argumentos).await?;
    if !salida.status.success() {
        let err = String::from_utf8_lossy(&salida.stderr);
        return Err(crate::fallos::ajeno(
            "La herramienta de vídeos no arranca",
            err.trim(),
        ));
    }
    Ok(String::from_utf8_lossy(&salida.stdout).trim().to_string())
}

/// ¿Es una versión de yt-dlp (`2026.12.12`, a veces con un cuarto número)? También acota lo que
/// puede acabar siendo el nombre de una carpeta.
pub(super) fn es_version_ytdlp(texto: &str) -> bool {
    let partes: Vec<&str> = texto.split('.').collect();
    (3..=4).contains(&partes.len())
        && partes
            .iter()
            .all(|p| (1..=6).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()))
}

/// Compara versiones por números: `2026.12.9` es anterior a `2026.12.12`.
pub(super) fn es_version_mayor(nueva: &str, actual: &str) -> bool {
    let numeros = |v: &str| -> Vec<u32> { v.split('.').filter_map(|p| p.parse().ok()).collect() };
    es_version_ytdlp(nueva) && numeros(nueva) > numeros(actual)
}

/// Cliente para las publicaciones de yt-dlp. No sigue redirecciones por su cuenta: la de «última
/// versión» es la respuesta que se busca.
pub(super) fn cliente_publicaciones(base: &str, salida: &Salida) -> Result<reqwest::Client> {
    let cliente = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(60))
        .user_agent("Undaload")
        .https_only(!crate::salida::es_de_este_mac(base))
        .redirect(reqwest::redirect::Policy::custom(|intento| {
            if intento.url().path().contains("/releases/tag/") || intento.previous().len() > 5 {
                intento.stop()
            } else {
                intento.follow()
            }
        }));
    Ok(salida.aplicar(cliente).build()?)
}

/// Última versión estable: GitHub redirige `latest` a su etiqueta.
pub(super) async fn ultima_version_ytdlp(
    http: &reqwest::Client,
    base: &str,
) -> Result<Option<String>> {
    let respuesta = http.get(format!("{base}/latest")).send().await?;
    Ok(respuesta
        .headers()
        .get(reqwest::header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|destino| destino.rsplit_once("/releases/tag/"))
        .map(|(_, etiqueta)| etiqueta.to_string())
        .filter(|etiqueta| es_version_ytdlp(etiqueta)))
}

/// Borra las carpetas de versiones de yt-dlp que no estén en `conservar`.
pub(super) fn retirar_versiones(dir: &Path, conservar: &[Option<&str>]) {
    let Ok(entradas) = std::fs::read_dir(dir) else {
        return;
    };
    for entrada in entradas.flatten() {
        let nombre = entrada.file_name().to_string_lossy().into_owned();
        if es_version_ytdlp(&nombre)
            && !conservar.contains(&Some(nombre.as_str()))
            && entrada.file_type().is_ok_and(|t| t.is_dir())
        {
            let _ = std::fs::remove_dir_all(entrada.path());
        }
    }
}

/// Cuánto falta para la próxima vuelta: lo que se prometió si algo falló, poco si se espera a tener
/// batería o red, y un día si todo está bien.
pub(super) fn espera_siguiente(estados: &HashMap<Componente, EstadoComponente>) -> Duration {
    // Lo de vídeo no se prepara aquí: si falló, se reintenta al pedir el siguiente.
    Componente::TODOS
        .iter()
        .filter_map(|c| estados.get(c))
        .filter_map(|e| match e {
            EstadoComponente::Fallo { reintento_en, .. } => Some(*reintento_en),
            EstadoComponente::Esperando { .. } => Some(ESPERA_CONDICIONES),
            _ => None,
        })
        .min()
        .unwrap_or(INTERVALO_DIARIO)
}
