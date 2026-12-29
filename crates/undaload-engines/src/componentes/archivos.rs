use super::*;

pub(super) async fn copiar_directorio_recursivo(origen: &Path, destino: &Path) -> Result<()> {
    tokio::fs::create_dir_all(destino).await?;
    let mut entradas = tokio::fs::read_dir(origen).await?;
    while let Some(entrada) = entradas.next_entry().await? {
        let nombre = entrada.file_name();
        // Omitimos la librería estática `libclamav_rust.a` (~471 MiB, solo desarrollo).
        if nombre == "libclamav_rust.a" {
            continue;
        }
        let tipo = entrada.file_type().await?;
        let desde = entrada.path();
        let hacia = destino.join(nombre);
        if tipo.is_symlink() {
            #[cfg(unix)]
            {
                let blanco = tokio::fs::read_link(&desde).await?;
                let _ = tokio::fs::remove_file(&hacia).await;
                std::os::unix::fs::symlink(blanco, &hacia)?;
            }
        } else if tipo.is_dir() {
            Box::pin(copiar_directorio_recursivo(&desde, &hacia)).await?;
        } else if tipo.is_file() {
            // Sobre un enlace se escribiría en lo que señala.
            let _ = tokio::fs::remove_file(&hacia).await;
            tokio::fs::copy(&desde, &hacia).await?;
        }
    }
    Ok(())
}

pub(super) async fn promover_mpv_extraido(extraido: &Path, destino: &Path) -> Result<PathBuf> {
    // Los artefactos oficiales de mpv-player/mpv empaquetan `mpv.tar.gz` dentro del `.zip`.
    if let Some(tar_gz) =
        buscar_por_extension(extraido, "tar.gz").or_else(|| buscar_por_extension(extraido, "tgz"))
    {
        let sub = extraido.join("tar-extraido");
        tokio::fs::create_dir_all(&sub).await?;
        let st = Command::new("/usr/bin/tar")
            .arg("-xzf")
            .arg(&tar_gz)
            .arg("-C")
            .arg(&sub)
            .kill_on_drop(true)
            .output()
            .await?;
        if !st.status.success() {
            let err = String::from_utf8_lossy(&st.stderr);
            return Err(crate::fallos::ajeno(
                "No se pudo descomprimir la descarga",
                format_args!("{}: {}", tar_gz.display(), err.trim()),
            ));
        }
    }
    let app_src = buscar_por_nombre(extraido, "mpv.app", true);
    if let Some(app) = app_src {
        let app_dest = destino.join("mpv.app");
        let _ = tokio::fs::remove_dir_all(&app_dest).await;
        tokio::fs::rename(&app, &app_dest).await?;
        let bin = app_dest.join("Contents/MacOS/mpv");
        asegurar_ejecutable(&bin)?;
        return Ok(bin);
    }
    let bin_src = buscar_por_nombre(extraido, "mpv", false)
        .ok_or("el archivo descargado no contiene mpv.app ni el binario mpv")?;
    let bin_dest = destino.join("mpv");
    let _ = tokio::fs::remove_file(&bin_dest).await;
    tokio::fs::copy(&bin_src, &bin_dest).await?;
    asegurar_ejecutable(&bin_dest)?;
    Ok(bin_dest)
}

pub(super) fn buscar_por_extension(raiz: &Path, sufijo: &str) -> Option<PathBuf> {
    let entradas = std::fs::read_dir(raiz).ok()?;
    for entrada in entradas.flatten() {
        let p = entrada.path();
        let nombre = entrada.file_name().to_string_lossy().into_owned();
        if p.is_file() && nombre.ends_with(sufijo) {
            return Some(p);
        }
        if p.is_dir()
            && let Some(encontrado) = buscar_por_extension(&p, sufijo)
        {
            return Some(encontrado);
        }
    }
    None
}

pub(super) fn buscar_por_nombre(raiz: &Path, nombre: &str, carpeta: bool) -> Option<PathBuf> {
    let entradas = std::fs::read_dir(raiz).ok()?;
    for entrada in entradas.flatten() {
        let p = entrada.path();
        if entrada.file_name() == nombre && p.is_dir() == carpeta {
            return Some(p);
        }
        if p.is_dir()
            && let Some(encontrado) = buscar_por_nombre(&p, nombre, carpeta)
        {
            return Some(encontrado);
        }
    }
    None
}

/// Pasa de una carpeta a otra lo descargado o a medio descargar, para no pedirlo otra vez.
pub(super) fn pasar_lo_descargado(de: &Path, a: &Path) {
    for entrada in std::fs::read_dir(de).into_iter().flatten().flatten() {
        let nombre = entrada.file_name();
        let dicho = nombre.to_string_lossy();
        let es_paquete = [".zip", ".pkg", ".parcial"]
            .iter()
            .any(|f| dicho.ends_with(f));
        if es_paquete && entrada.file_type().is_ok_and(|t| t.is_file()) {
            let _ = std::fs::rename(entrada.path(), a.join(&nombre));
        }
    }
}

/// Retira carpetas temporales y descargas de otro paquete que quedaron de una interrupción.
/// Conserva `conservar` y `conservar.parcial` para poder reanudar la descarga en curso.
pub(super) fn limpiar_restos_en(dir: &Path, conservar: &str) {
    let Ok(entradas) = std::fs::read_dir(dir) else {
        return;
    };
    let conservar_parcial = format!("{conservar}.parcial");
    for entrada in entradas.flatten() {
        let nombre = entrada.file_name().to_string_lossy().into_owned();
        let ruta = entrada.path();
        if nombre == "pkg-expandido" || nombre == "extraido-tmp" {
            let _ = std::fs::remove_dir_all(&ruta);
            continue;
        }
        if nombre == "actual.tmp" {
            let _ = std::fs::remove_file(&ruta);
            continue;
        }
        let es_paquete =
            nombre.ends_with(".zip") || nombre.ends_with(".pkg") || nombre.ends_with(".parcial");
        if es_paquete && nombre != conservar && nombre != conservar_parcial && ruta.is_file() {
            let _ = std::fs::remove_file(&ruta);
        }
    }
}

pub(super) fn prefijo_carpeta(componente: Componente) -> Option<&'static str> {
    match componente {
        Componente::Antivirus => Some("antivirus"),
        Componente::Reproductor => Some("reproductor"),
        Componente::Extractor => Some("yt-dlp"),
        Componente::Javascript => Some("deno"),
        Componente::Conversor => Some("ffmpeg"),
        Componente::Galerias => Some("gallery-dl"),
        Componente::Ojos => Some("ojos"),
        Componente::Apuntes => Some("apuntes"),
        Componente::I2p => Some("i2pd"),
        // La de `ffprobe` es la de `ffmpeg`, y la de las manos no se aparta. De aMule se apartaba la carpeta entera,
        // con lo que la persona tenía a medio bajar: si quedó alguna, no se borra.
        Componente::Amule | Componente::Firmas | Componente::Medidor | Componente::Manos => None,
    }
}
