use super::*;

pub(super) type ComprobadorEntorno = Arc<dyn Fn() -> CondicionesEntorno + Send + Sync>;

/// Estado de alimentación del Mac para tareas de fondo que no corren prisa.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Energia {
    /// Conectado a la corriente (o sin batería, como un Mac de escritorio).
    pub enchufado: bool,
    /// Carga de la batería, si la hay (`0..=100`).
    pub porcentaje: Option<u32>,
}

impl Energia {
    /// ¿Hay energía suficiente para indexar de fondo sin molestar?
    #[must_use]
    pub const fn permite_fondo(self) -> bool {
        self.enchufado || matches!(self.porcentaje, Some(p) if p >= 50)
    }
}

/// Lee el estado actual de alimentación con `/usr/bin/pmset -g batt`.
#[must_use]
pub fn leer_energia() -> Energia {
    if let Ok(salida) = std::process::Command::new("/usr/bin/pmset")
        .args(["-g", "batt"])
        .output()
        && salida.status.success()
    {
        return parsear_energia(&String::from_utf8_lossy(&salida.stdout));
    }
    // Sin información fiable, no lanzamos trabajo pesado de fondo.
    Energia::default()
}

pub(super) fn parsear_energia(texto: &str) -> Energia {
    let porcentaje = parsear_porcentaje_bateria(texto);
    let en_bateria = texto.contains("Battery Power");
    let en_corriente = texto.contains("AC Power");
    let enchufado = en_corriente || (!en_bateria && porcentaje.is_none());
    Energia {
        enchufado,
        porcentaje,
    }
}

/// Lee si el Mac tiene poca batería (descargando y ≤ 20 %). La red de uso medido se consulta
/// con `NWPathMonitor` cuando la UI la inyecta vía [`GestorComponentes::con_comprobador_entorno`].
#[must_use]
pub fn leer_condiciones_entorno() -> CondicionesEntorno {
    let energia = leer_energia();
    let bateria_baja = !energia.enchufado && matches!(energia.porcentaje, Some(p) if p <= 20);
    CondicionesEntorno {
        bateria_baja,
        red_medida: false,
    }
}

pub(super) fn parsear_porcentaje_bateria(texto: &str) -> Option<u32> {
    for token in texto.split_whitespace() {
        if let Some(num) = token.trim_end_matches(';').strip_suffix('%')
            && let Ok(pct) = num.parse::<u32>()
        {
            return Some(pct);
        }
    }
    None
}

pub(super) fn ahora_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Un componente que solo se usa si está en la carpeta de la app.
pub(super) fn detectar_propio(componente: Componente, ruta: PathBuf) -> Option<InfoComponente> {
    ruta.is_file().then_some(InfoComponente {
        componente,
        ruta,
        ruta_aux: None,
        del_sistema: false,
        version: None,
    })
}

/// Exige que `binario` esté firmado con un certificado de Apple del equipo dado.
pub(super) async fn verificar_equipo(binario: &Path, equipo: &str) -> Result<()> {
    let salida = Command::new("/usr/bin/codesign")
        .args(["--verify", "--strict"])
        .arg(format!(
            "-R=anchor apple generic and certificate leaf[subject.OU] = \"{equipo}\""
        ))
        .arg(binario)
        .kill_on_drop(true)
        .output()
        .await?;
    if salida.status.success() {
        return Ok(());
    }
    Err(format!(
        "la firma de {} no es la de su autor",
        binario
            .file_name()
            .map(|n| n.to_string_lossy())
            .unwrap_or_default()
    )
    .into())
}
