use super::descarga::FALLO_EMISION;
use super::*;
use crate::politica::TipoArchivo;
use crate::procesos::Testigo;

/// Última comprobación, con lo que `yt-dlp` está a punto de bajar.
pub(super) fn revisar_anuncio(
    datos: &Value,
    avance: &Avance,
    trabajo: &Path,
    copias: u64,
    grabar: bool,
) -> std::result::Result<(), Fallo> {
    if datos["drm"].as_bool() == Some(true) {
        return Err(Fallo::definitivo(FALLO_DRM));
    }
    if datos["directo"].as_bool() == Some(true) && !grabar {
        return Err(Fallo::definitivo(FALLO_EMISION));
    }
    // Al unir las pistas conviven con el archivo final, al meterle la carátula se escribe otra vez y sus
    // capítulos son otra copia más.
    if let (Some(total), Some(libre)) = (avance.total(), espacio_libre_bytes(trabajo)) {
        let necesario = total
            .saturating_mul(copias)
            .saturating_sub(ocupado(&trabajo.join("partes")));
        if necesario > libre {
            return Err(Fallo::reintentable(
                CausaFallo::DiscoLleno,
                CausaFallo::DiscoLleno.mensaje_usuario(Some(trabajo)),
            ));
        }
    }
    Ok(())
}

/// ¿Pasa de su tope lo que se anuncia o lo que ya ha llegado?
pub(super) fn revisar_tope(avance: &Avance, tope: Option<u64>) -> std::result::Result<(), Fallo> {
    let pesa = avance.total().unwrap_or(0).max(avance.bajado());
    match tope {
        Some(tope) if pesa > tope => Err(Fallo::definitivo(FALLO_TOPE)),
        _ => Ok(()),
    }
}

/// Bytes de los archivos de una carpeta, sin entrar en otras.
pub(super) fn ocupado(carpeta: &Path) -> u64 {
    std::fs::read_dir(carpeta)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.metadata().ok())
        .filter(std::fs::Metadata::is_file)
        .map(|m| m.len())
        .sum()
}

/// La extensión la dice la página. Con la de un atajo o un programa, al abrirlo como un vídeo se haría otra cosa.
pub(super) fn hace_otra_cosa(extension: &str) -> bool {
    TipoArchivo::de(Path::new(&format!("a.{extension}"))) == TipoArchivo::Instalador
}

/// Lo mismo, y tampoco una página, que se abriría en el navegador.
pub(super) fn no_es_un_video(extension: &str) -> bool {
    let de_pagina = ["htm", "html", "xhtml", "shtml", "svg"];
    hace_otra_cosa(extension) || de_pagina.iter().any(|e| e.eq_ignore_ascii_case(extension))
}

const NO_ES_UN_VIDEO: &str = "Lo que da esa página no es un vídeo ni un sonido";

/// Saca el archivo terminado de la carpeta de trabajo, ya con su marca de cuarentena.
pub(super) fn entregar(ruta: &Path, trabajo: &Path, entrada: &Entrada) -> Result<(PathBuf, u64)> {
    let carpeta = entrada.carpeta.as_path();
    // La ruta la escribe un proceso externo: solo vale un archivo de verdad dentro de su carpeta.
    let meta = std::fs::symlink_metadata(ruta)?;
    let dentro = ruta
        .canonicalize()?
        .starts_with(trabajo.join("listo").canonicalize()?);
    if !meta.is_file() || !dentro {
        return Err("yt-dlp ha dejado el archivo donde no debía".into());
    }
    // El que le puso `yt-dlp` lleva el código de la plataforma, para no confundir dos mientras bajan.
    let nombre = match &entrada.nombre_pedido {
        Some(pedido) => pedido.clone(),
        None => nombre_de_obra(&entrada.nombre),
    };
    // La extensión depende del formato que haya salido.
    let extension = ruta.extension().unwrap_or_default().to_string_lossy();
    if no_es_un_video(&extension) {
        return Err(NO_ES_UN_VIDEO.into());
    }
    let nombre = sanear_nombre(&format!("{nombre}.{extension}"));
    Cuarentena::nueva(carpeta).marcar(ruta)?;
    let destino = mover_sin_pisar(ruta, carpeta, &nombre)?;
    let _ = std::fs::remove_dir_all(trabajo);
    retirar_trabajo_vacio(carpeta);
    Ok((destino, meta.len()))
}

/// Quita la carpeta oculta si ya no la usa ninguna descarga.
pub(super) fn retirar_trabajo_vacio(carpeta: &Path) {
    let suyas = [CARPETA_TRABAJO];
    for suya in suyas {
        // `remove_dir` no borra una carpeta con contenido.
        let _ = std::fs::remove_dir(carpeta.join(suya));
    }
}

pub(super) fn parar_activa(estado: &Estado, id: &str) {
    if let Some(activa) = estado.activas.get(id) {
        activa.orden.send_replace(Orden::Parar);
    }
}

/// Espera a que haya que cortar el proceso y dice si es para volver a lanzarlo.
pub(super) async fn cambio(orden: &mut watch::Receiver<Orden>) -> bool {
    orden
        .wait_for(|o| *o != Orden::Seguir)
        .await
        .is_ok_and(|o| *o == Orden::Relanzar)
}

/// Espera a que se pida parar.
pub(super) async fn parada(orden: &mut watch::Receiver<Orden>) {
    let _ = orden.wait_for(|o| *o == Orden::Parar).await;
}

/// ¿Merece la pena volver a lanzar por este cambio de límite? Por debajo de una cuarta parte, no.
pub(super) fn cambia_bastante(actual: Option<u64>, deseado: Option<u64>) -> bool {
    match (actual, deseado) {
        (None, None) => false,
        (Some(a), Some(b)) => a.abs_diff(b) > a / 4,
        _ => true,
    }
}

pub(super) fn limpiar_interfaz(interfaz: Option<String>) -> Option<String> {
    interfaz.filter(|i| !i.trim().is_empty())
}

/// Un proceso con su propio grupo. Al soltarlo sin esperar, mata al grupo entero.
pub(super) struct Proceso {
    pub(super) hijo: Child,
    pub(super) grupo: u32,
    vivo: bool,
    /// Se lleva al grupo si la app muere sin poder hacerlo.
    _testigo: Option<Testigo>,
}

impl Proceso {
    pub(super) fn lanzar(comando: &mut Command) -> std::io::Result<Self> {
        Self::lanzar_con(comando, Stdio::null())
    }

    /// Como [`Self::lanzar`], leyendo de `entrada`.
    pub(super) fn lanzar_con(comando: &mut Command, entrada: Stdio) -> std::io::Result<Self> {
        let hijo = comando
            .stdin(entrada)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .kill_on_drop(true)
            .spawn()?;
        let grupo = hijo
            .id()
            .ok_or_else(|| std::io::Error::other("el proceso ya había terminado"))?;
        Ok(Self {
            hijo,
            grupo,
            vivo: true,
            _testigo: Testigo::de(grupo, true).ok(),
        })
    }

    pub(super) async fn esperar(&mut self) -> std::io::Result<ExitStatus> {
        let codigo = self.hijo.wait().await;
        self.vivo = codigo.is_err();
        codigo
    }

    /// Avisa solo al programa y no a los que ha lanzado, para que acabe él lo suyo.
    pub(super) fn avisar_al_primero(&self) {
        let _ = std::process::Command::new("/bin/kill")
            .args(["-INT", &self.grupo.to_string()])
            .stderr(Stdio::null())
            .status();
    }

    /// Pide que termine, que es como `yt-dlp` deja lo bajado listo para retomar, e insiste si no
    /// hace caso.
    pub(super) async fn parar(&mut self) {
        for (aviso, plazo) in [("-INT", 6), ("-TERM", 3), ("-KILL", 3)] {
            senal(self.grupo, aviso);
            if tokio::time::timeout(Duration::from_secs(plazo), self.esperar())
                .await
                .is_ok()
            {
                return;
            }
        }
    }
}

impl Drop for Proceso {
    fn drop(&mut self) {
        if self.vivo {
            senal(self.grupo, "-KILL");
        }
    }
}

pub(super) fn senal(grupo: u32, aviso: &str) {
    let _ = std::process::Command::new("/bin/kill")
        .args([aviso, &format!("-{grupo}")])
        .stderr(Stdio::null())
        .status();
}

/// ¿Sigue siendo `yt-dlp` el proceso que se apuntó? Su número puede ser ya de otro programa.
pub(super) fn es_nuestro(proceso: u32) -> bool {
    std::process::Command::new("/bin/ps")
        .args(["-o", "comm=", "-p", &proceso.to_string()])
        .output()
        .is_ok_and(|s| String::from_utf8_lossy(&s.stdout).contains("yt-dlp_macos"))
}

/// Lee hasta el final y se queda con las últimas líneas.
pub(super) async fn ultimas_lineas(origen: impl AsyncRead + Unpin) -> String {
    let mut lector = BufReader::new(origen);
    let mut ultimas = VecDeque::with_capacity(LINEAS_ERROR);
    let mut linea = Vec::new();
    // Una línea sin fin no se guarda: se parte.
    while (&mut lector)
        .take(MAX_LINEA_ERROR)
        .read_until(b'\n', &mut linea)
        .await
        .is_ok_and(|n| n > 0)
    {
        if ultimas.len() == LINEAS_ERROR {
            ultimas.pop_front();
        }
        ultimas.push_back(String::from_utf8_lossy(&linea).into_owned());
        linea.clear();
    }
    ultimas.into_iter().collect()
}
