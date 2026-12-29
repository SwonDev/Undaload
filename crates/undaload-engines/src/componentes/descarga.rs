use super::*;

/// Descarga lo de un componente y cuenta cuánto lleva.
pub async fn descargar_con_sha256(
    artefacto: &ArtefactoOficial,
    destino: &Path,
    componente: Componente,
    gestor: &GestorComponentes,
    avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
) -> Result<()> {
    let contar = |progreso: f32| {
        let que = format!("descargando {}", componente.nombre());
        let estado = EstadoComponente::Preparando { que, progreso };
        gestor.marcar(componente, estado, avisar);
    };
    bajar(artefacto, destino, &gestor.salida, &contar).await
}

/// Descarga un archivo con reanudación (`Range`), verificación SHA-256 y prioridad baja.
/// Permite HTTP solo hacia loopback (`127.0.0.1` / `[::1]`) para pruebas locales.
pub(crate) async fn bajar(
    artefacto: &ArtefactoOficial,
    destino: &Path,
    salida: &Salida,
    contar: &(dyn Fn(f32) + Send + Sync),
) -> Result<()> {
    let es_loopback = crate::salida::es_de_este_mac(&artefacto.url);
    if !es_loopback && !artefacto.url.starts_with("https://") {
        return Err(format!(
            "solo se descarga de su sitio oficial, y cifrado: {}",
            artefacto.url
        )
        .into());
    }
    if destino.is_file() && verificar_archivo_sha256(destino, &artefacto.sha256).await? {
        return Ok(());
    }
    if let Some(padre) = destino.parent() {
        tokio::fs::create_dir_all(padre).await?;
    }
    let abrir = || {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(20))
            .timeout(Duration::from_secs(10 * 60))
            .user_agent("Undaload")
            .https_only(!es_loopback)
            .redirect(crate::salida::saltos_publicos());
        // Antes de mirar cuál es: un cambio entre las dos cosas también cuenta.
        let red = salida.cambio();
        salida.aplicar(http).build().map(|http| (http, red))
    };
    let (mut http, mut red) = abrir()?;

    let parcial = PathBuf::from(format!("{}.parcial", destino.display()));
    let mut archivo = tokio::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&parcial)
        .await?;

    let mut suma = Sha256::new();
    let mut hechos = 0u64;
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = archivo.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        suma.update(&buf[..n]);
        hechos += n as u64;
    }
    if artefacto.bytes > 0 && hechos > artefacto.bytes {
        archivo.set_len(0).await?;
        archivo.rewind().await?;
        suma = Sha256::new();
        hechos = 0;
    }

    let mut intento = 0u32;
    // Un servidor que no para de mandar no llena el disco.
    let tope = if artefacto.bytes > 0 {
        artefacto.bytes
    } else {
        MAXIMO_SIN_TAMANO
    };
    let mut de_este = hechos;
    while artefacto.bytes == 0 || hechos < artefacto.bytes {
        // Con una conexión que se corta cada poco también se llega: solo cuentan los intentos que no traen nada.
        if hechos.saturating_sub(de_este) >= AVANZA {
            intento = 0;
        }
        de_este = hechos;
        let mut peticion = http.get(&artefacto.url);
        if hechos > 0 {
            peticion = peticion.header("Range", format!("bytes={hechos}-"));
        }
        let Some(respuesta) = red.mientras(peticion.send()).await else {
            (http, red) = abrir()?;
            continue;
        };
        let resp = match respuesta {
            Ok(r) => r,
            Err(err) => {
                intento += 1;
                if intento >= INTENTOS_DESCARGA {
                    return Err(no_llega(&crate::fallos::causa(&err)));
                }
                tokio::time::sleep(Duration::from_secs(1 << intento)).await;
                continue;
            }
        };
        if resp.status() == reqwest::StatusCode::RANGE_NOT_SATISFIABLE && hechos > 0 {
            break;
        }
        if !resp.status().is_success() {
            intento += 1;
            if intento >= INTENTOS_DESCARGA {
                return Err(no_llega(&format!(
                    "su servidor contesta con un error {}",
                    resp.status().as_u16()
                )));
            }
            tokio::time::sleep(Duration::from_secs(1 << intento)).await;
            continue;
        }
        // Si el servidor ignoró `Range` y respondió 200 OK desde cero, reiniciamos el parcial.
        if hechos > 0 && resp.status() == reqwest::StatusCode::OK {
            archivo.set_len(0).await?;
            archivo.rewind().await?;
            suma = Sha256::new();
            hechos = 0;
        }

        let total_est = artefacto
            .bytes
            .max(resp.content_length().unwrap_or(0) + hechos);
        let mut stream = resp;
        let mut error_tramo = None;
        let mut otra_red = false;
        loop {
            let trozo = tokio::time::timeout(Duration::from_secs(30), stream.chunk());
            let Some(trozo) = red.mientras(trozo).await else {
                otra_red = true;
                break;
            };
            match trozo {
                Ok(Ok(Some(trozo))) => {
                    if hechos + trozo.len() as u64 > tope {
                        drop(archivo);
                        let _ = tokio::fs::remove_file(&parcial).await;
                        return Err(
                            "lo descargado es mayor de lo publicado: se ha descartado".into()
                        );
                    }
                    archivo.write_all(&trozo).await?;
                    suma.update(&trozo);
                    hechos += trozo.len() as u64;
                    let progreso = if total_est > 0 {
                        (hechos as f32 / total_est as f32).clamp(0.0, 1.0) * 0.8
                    } else {
                        0.4
                    };
                    contar(progreso);
                }
                Ok(Ok(None)) => break,
                Ok(Err(err)) => {
                    undaload_sistema::diario::anotar("piezas", &err);
                    error_tramo = Some("se ha cortado la conexión");
                    break;
                }
                Err(_) => {
                    error_tramo = Some("su servidor ha dejado de mandar datos");
                    break;
                }
            }
        }
        if otra_red {
            // Sigue donde iba, por la que se acaba de elegir.
            drop(stream);
            (http, red) = abrir()?;
            continue;
        }
        if let Some(motivo) = error_tramo {
            intento += 1;
            if intento >= INTENTOS_DESCARGA {
                return Err(no_llega(motivo));
            }
            tokio::time::sleep(Duration::from_secs(1 << intento)).await;
            continue;
        }
        if artefacto.bytes == 0 {
            break;
        }
    }

    archivo.sync_all().await?;
    drop(archivo);

    let real = crate::hash::hexadecimal(&suma.finalize());
    if !real.eq_ignore_ascii_case(&artefacto.sha256) {
        let _ = tokio::fs::remove_file(&parcial).await;
        return Err(crate::fallos::ajeno(
            "lo descargado no es lo que publicó su autor: se ha descartado",
            format_args!(
                "{}: huella esperada {}, la suya {real}",
                artefacto.nombre, artefacto.sha256
            ),
        ));
    }
    tokio::fs::rename(&parcial, destino).await?;
    Ok(())
}

/// Qué pieza es ya se dice al lado; el nombre de su archivo no le sirve a nadie.
fn no_llega(motivo: &str) -> Box<dyn std::error::Error + Send + Sync> {
    format!("no se ha podido descargar: {motivo}").into()
}

pub(super) async fn verificar_archivo_sha256(ruta: &Path, esperado: &str) -> Result<bool> {
    let ruta = ruta.to_path_buf();
    let real = tokio::task::spawn_blocking(move || crate::hash::sha256_archivo(&ruta))
        .await
        .map_err(|e| {
            format!(
                "no se pudo comprobar lo descargado: {}",
                crate::fallos::causa(&e)
            )
        })??;
    Ok(real.eq_ignore_ascii_case(esperado))
}

/// Exige que lo firme ese equipo de desarrollador, con un certificado de Apple.
pub(super) async fn verificar_firma_pkg(ruta_pkg: &Path, equipo: &str) -> Result<()> {
    let salida = Command::new("/usr/sbin/pkgutil")
        .arg("--check-signature")
        .arg(ruta_pkg)
        .env("LC_ALL", "C")
        .kill_on_drop(true)
        .output()
        .await?;
    let texto = String::from_utf8_lossy(&salida.stdout);
    if !salida.status.success() || !lo_firma(&texto, equipo) {
        let err = String::from_utf8_lossy(&salida.stderr);
        return Err(crate::fallos::ajeno(
            "La firma del antivirus descargado no es válida",
            format_args!("{} {}", texto.trim(), err.trim()),
        ));
    }
    Ok(())
}

/// Lee lo que dice `pkgutil` de un paquete. Un certificado hecho en casa puede llevar cualquier nombre: solo cuenta
/// si Apple responde de él.
pub(super) fn lo_firma(dicho: &str, equipo: &str) -> bool {
    let de_apple = dicho.lines().any(|l| {
        l.trim() == "Status: signed by a developer certificate issued by Apple for distribution"
    });
    let suyo = dicho
        .lines()
        .find_map(|l| l.trim().strip_prefix("1. Developer ID Installer: "))
        .is_some_and(|nombre| nombre.ends_with(&format!("({equipo})")));
    de_apple && suyo
}

/// Descarga en memoria un archivo de como mucho `tope` bytes.
pub(super) async fn descargar_corto(
    http: &reqwest::Client,
    url: &str,
    tope: usize,
) -> Result<Vec<u8>> {
    let mut respuesta = http.get(url).send().await?.error_for_status()?;
    let mut datos = Vec::new();
    while let Some(trozo) = respuesta.chunk().await? {
        if datos.len() + trozo.len() > tope {
            return Err("el servidor manda más de lo que debería".into());
        }
        datos.extend_from_slice(&trozo);
    }
    Ok(datos)
}

/// Huella de `archivo` en una lista con el formato de `sha256sum`.
pub(super) fn huella_en_sumas(sumas: &str, archivo: &str) -> Option<String> {
    sumas.lines().find_map(|linea| {
        let (huella, nombre) = linea.split_once("  ")?;
        (nombre.trim() == archivo
            && huella.len() == 64
            && huella.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| huella.to_ascii_lowercase())
    })
}
