//! cua-driver, con el que el asistente lee y pulsa en la ventana de otra app. Solo se instala si la persona lo
//! enciende. Lo publica y firma Cua AI; aquí no se le deja red, ni para comprobar que arranca.
//!
//! Cada versión va en su carpeta y no se usa hasta haberla visto funcionar: si la nueva no vale, sigue la de antes.

use undaload_sistema::caja::{Caja, Permisos};

use super::*;

/// La que trae la app.
pub(super) const VERSION: &str = "0.88.0";
/// Lo que la app necesita leer de ella, y el programa que hay dentro.
const PAQUETE: &str = "CuaDriver.app";
const PROGRAMA: &str = "CuaDriver.app/Contents/MacOS/cua-driver";
const CONTESTAR: Duration = Duration::from_secs(30);
const NO_SIRVE: &str = "esta versión no sirve para manejar otras apps";
/// Lo que se usa de él: cada herramienta, con lo que se le pide. Son las mismas de `politica.yaml`.
const USAMOS: [(&str, &[&str]); 8] = [
    ("list_windows", &["pid", "on_screen_only"]),
    (
        "get_window_state",
        &[
            "pid",
            "window_id",
            "include_screenshot",
            "max_elements",
            "tree_format",
            "timeout_ms",
        ],
    ),
    ("click", &["element_token", "count"]),
    ("set_value", &["element_token", "value"]),
    ("scroll", &["element_token", "direction", "amount"]),
    ("type_text", &["element_token", "pid", "window_id", "text"]),
    (
        "press_key",
        &["element_token", "pid", "window_id", "key", "modifiers"],
    ),
    ("invoke_menu", &["pid", "window_id", "path"]),
];

/// Con qué se maneja otra app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HerramientasManos {
    /// El programa.
    pub programa: PathBuf,
    /// Su paquete: lo único suyo que tiene que poder leer.
    pub paquete: PathBuf,
}

pub(super) fn oficial(procesador: Arquitectura) -> ArtefactoOficial {
    let (arquitectura, bytes, sha256) = if procesador.es_arm64() {
        (
            "arm64",
            10_708_888,
            "6411e781dc6ca0f25d23bc390610c2813b2fbd092f3fa565f815a659618caec0",
        )
    } else {
        (
            "x86_64",
            11_713_522,
            "245880a378b6994fc452dc735bb279d93679fa73d8334d50b2111c15e665a7df",
        )
    };
    ArtefactoOficial {
        nombre: "manos.zip".to_owned(),
        url: format!(
            "https://github.com/trycua/cua/releases/download/cua-driver-rs-v{VERSION}/\
             cua-driver-rs-{VERSION}-darwin-{arquitectura}-cli.tar.gz"
        ),
        bytes,
        sha256: sha256.to_owned(),
        licencia: "MIT (binario externo)".to_owned(),
        verificar_firma_pkg: false,
    }
}

/// Lo que hay que descargar para que el asistente maneje otras apps, en bytes. Se pregunta al pintar: no lanza nada.
#[must_use]
pub fn bytes_de_manos() -> u64 {
    oficial(Arquitectura::actual()).bytes
}

/// Los números de una versión, si lo es.
fn numeros(version: &str) -> Option<Vec<u32>> {
    version.split('.').map(|p| p.parse().ok()).collect()
}

/// Las que hay instaladas, la más nueva primero.
fn instaladas(carpeta: &Path) -> Vec<String> {
    let mut hay: Vec<(Vec<u32>, String)> = std::fs::read_dir(carpeta)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().join(PROGRAMA).is_file())
        .filter_map(|e| {
            let nombre = e.file_name().into_string().ok()?;
            Some((numeros(&nombre)?, nombre))
        })
        .collect();
    hay.sort_unstable_by(|a, b| b.cmp(a));
    hay.into_iter().map(|(_, nombre)| nombre).collect()
}

/// Quita las versiones que no estén en `quedan` y las posteriores a la que se usa, que es la más nueva que haya.
pub(super) fn dejar_solo(carpeta: &Path, la_que_se_usa: &str, quedan: &[Option<&str>]) {
    for otra in instaladas(carpeta) {
        let gana = undaload_piezas::es_mayor(&otra, la_que_se_usa);
        if gana || !quedan.contains(&Some(otra.as_str())) {
            let _ = std::fs::remove_dir_all(carpeta.join(otra));
        }
    }
}

/// Le pregunta algo sin dejarle red, ni ver lo de la persona, ni escribir fuera de `suya`.
async fn preguntar(programa: &Path, suya: &Path, que: &[&str]) -> Result<String> {
    let paquete = programa.ancestors().nth(3).ok_or("falta su paquete")?;
    let mut orden = Caja {
        programa,
        lee: Some(paquete),
        escribe: Some(suya),
        puerto: None,
    }
    .orden_con(&Permisos::default())?;
    orden
        .args(que)
        .env("HOME", suya)
        .env("CUA_HOME", suya)
        .env("CUA_DRIVER_RS_HOME", suya)
        .env("CUA_DRIVER_RS_UPDATE_CHECK", "0")
        .env("CUA_DRIVER_RS_TELEMETRY_ENABLED", "0")
        .env("CUA_TELEMETRY", "0")
        .env("DO_NOT_TRACK", "1")
        .stdin(std::process::Stdio::null());
    let salida = Command::from(orden).kill_on_drop(true).output();
    let salida = tokio::time::timeout(CONTESTAR, salida)
        .await
        .map_err(|_| "no contesta")??;
    if !salida.status.success() {
        return Err(crate::fallos::ajeno(
            "no arranca",
            String::from_utf8_lossy(&salida.stderr).trim(),
        ));
    }
    Ok(String::from_utf8_lossy(&salida.stdout).into_owned())
}

async fn dice_ser(programa: &Path, suya: &Path) -> Result<String> {
    let dicho = preguntar(programa, suya, &["--version"]).await?;
    let version = dicho.trim().strip_prefix("cua-driver ");
    Ok(version.ok_or(NO_SIRVE)?.to_owned())
}

/// ¿Sigue teniendo lo que se usa de él? Saca versión casi a diario y cambia nombres: una que ya no lo tenga no se pone.
async fn tiene_lo_nuestro(programa: &Path, suya: &Path) -> Result<()> {
    let miradas = USAMOS.map(|(cual, pide)| async move {
        let dicho = preguntar(programa, suya, &["describe", cual]).await?;
        let esquema = dicho
            .split_once("input_schema:")
            .and_then(|(_, e)| serde_json::from_str::<serde_json::Value>(e.trim()).ok())
            .ok_or(NO_SIRVE)?;
        match pide.iter().find(|p| esquema["properties"][**p].is_null()) {
            // Cuál es le sirve a quien la mantiene, no a la persona: va al diario.
            Some(falta) => Err(crate::fallos::ajeno(
                NO_SIRVE,
                format_args!("cua-driver: {cual} sin {falta}"),
            )),
            None => Ok(()),
        }
    });
    for mirada in futures_util::future::join_all(miradas).await {
        let hecha: Result<()> = mirada;
        hecha?;
    }
    Ok(())
}

impl GestorComponentes {
    /// Subcarpeta de lo que maneja otras apps.
    #[must_use]
    pub fn carpeta_manos(&self) -> PathBuf {
        self.carpeta().join("manos")
    }

    pub(super) fn detectar_manos(&self) -> Option<InfoComponente> {
        let carpeta = self.carpeta_manos();
        let version = instaladas(&carpeta).into_iter().next()?;
        let suyo = detectar_propio(Componente::Manos, carpeta.join(&version).join(PROGRAMA))?;
        Some(InfoComponente {
            version: Some(version),
            ..suyo
        })
    }

    /// Dónde está lo que maneja otras apps, si está instalado.
    #[must_use]
    pub fn herramientas_de_manos(&self) -> Option<HerramientasManos> {
        let programa = self.detectar_manos()?.ruta;
        Some(HerramientasManos {
            paquete: programa.ancestors().nth(3)?.to_owned(),
            programa,
        })
    }

    /// Lo deja listo, instalándolo si falta. Si la versión nueva no vale, se queda la que ya iba.
    ///
    /// # Errors
    /// Si no se puede bajar o comprobar y no había ninguna.
    pub async fn asegurar_manos(
        &self,
        avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
    ) -> Result<HerramientasManos> {
        let hecho = self.asegurar(&[Componente::Manos], avisar).await;
        match (hecho, self.detectar_manos()) {
            (Ok(()), Some(_)) => {}
            // La de antes, si sigue yendo.
            (Err(e), Some(antes)) if self.va(&antes).await.is_ok() => {
                undaload_sistema::diario::anotar("componentes", &e);
                self.marcar(Componente::Manos, EstadoComponente::Listo, avisar);
            }
            (Err(e), _) => return Err(e),
            (Ok(()), None) => return Err("no se ha instalado".into()),
        }
        self.herramientas_de_manos()
            .ok_or_else(|| "no se ha instalado".into())
    }

    /// Lo quita del disco.
    ///
    /// # Errors
    /// Si no se puede borrar.
    pub async fn quitar_manos(&self) -> Result<()> {
        let _unico = self.video.lock().await;
        self.olvidar(Componente::Manos);
        match tokio::fs::remove_dir_all(self.carpeta_manos()).await {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }

    /// ¿Arranca, y es la que dice su carpeta?
    async fn va(&self, info: &InfoComponente) -> Result<()> {
        let suya = self.carpeta_manos().join("prueba");
        tokio::fs::create_dir_all(&suya).await?;
        let hecho = async {
            if info.version.as_deref() != Some(dice_ser(&info.ruta, &suya).await?.as_str()) {
                return Err("es otra versión".into());
            }
            tiene_lo_nuestro(&info.ruta, &suya).await
        };
        let hecho = hecho.await;
        let _ = tokio::fs::remove_dir_all(&suya).await;
        hecho
    }

    pub(super) async fn instalar_manos(
        &self,
        avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
    ) -> Result<InfoComponente> {
        let dir = self.carpeta_manos();
        let procesador = self.sistema_actual().arquitectura;
        let suyo = self.artefacto(Componente::Manos, || oficial(procesador));
        tokio::fs::create_dir_all(&dir).await?;
        limpiar_restos_en(&dir, &suyo.nombre);
        let descargado = dir.join(&suyo.nombre);
        descargar_con_sha256(&suyo, &descargado, Componente::Manos, self, avisar).await?;
        let armando = dir.join("extraido-tmp");
        tokio::fs::create_dir_all(&armando).await?;
        let puesto = self.poner_manos(&suyo, &descargado, &armando).await;
        let _ = tokio::fs::remove_file(&descargado).await;
        let _ = tokio::fs::remove_dir_all(&armando).await;
        puesto?;
        self.detectar_manos()
            .ok_or_else(|| "no se ha instalado".into())
    }

    /// Lo comprueba fuera de su sitio y, si va, pasa a ser el que se usa.
    async fn poner_manos(
        &self,
        suyo: &ArtefactoOficial,
        descargado: &Path,
        armando: &Path,
    ) -> Result<()> {
        let salida = Command::new("/usr/bin/tar")
            .args(["-x", "--strip-components", "1", "-f"])
            .arg(descargado)
            .arg("-C")
            .arg(armando)
            .kill_on_drop(true)
            .output()
            .await?;
        if !salida.status.success() {
            return Err(crate::fallos::ajeno(
                "No se pudo descomprimir lo que maneja otras apps",
                String::from_utf8_lossy(&salida.stderr).trim(),
            ));
        }
        // Lo oficial va firmado por su autor; en pruebas se sirve otra cosa desde este equipo.
        if suyo.url.starts_with("https://") {
            let equipo = Pieza::CuaDriver.equipo().unwrap_or_default();
            verificar_equipo(&armando.join(PAQUETE), equipo).await?;
        }
        let version = self
            .elegida(Pieza::CuaDriver)
            .map_or_else(|| VERSION.to_owned(), |e| e.version);
        let nueva = InfoComponente {
            version: Some(version.clone()),
            ..detectar_propio(Componente::Manos, armando.join(PROGRAMA))
                .ok_or("el archivo descargado no trae el programa")?
        };
        self.va(&nueva).await?;
        let carpeta = self.carpeta_manos();
        let destino = carpeta.join(&version);
        if destino.exists() {
            tokio::fs::remove_dir_all(&destino).await?;
        }
        tokio::fs::rename(armando, &destino).await?;
        dejar_solo(&carpeta, &version, &[Some(&version)]);
        Ok(())
    }

    pub(super) async fn comprobar_manos(&self) -> Result<()> {
        let info = self.detectar_manos().ok_or("no está instalado")?;
        self.va(&info).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_usa_la_mas_nueva_y_lo_que_no_es_una_version_no_cuenta() {
        let dir = std::env::temp_dir().join(format!("undaload-manos-comp-{}", std::process::id()));
        for nombre in ["0.9.0", "0.85.0", "extraido-tmp", "prueba"] {
            let programa = dir.join(nombre).join(PROGRAMA);
            std::fs::create_dir_all(programa.parent().expect("carpeta")).expect("carpeta");
            std::fs::write(programa, "").expect("programa");
        }
        // A medias: sin su programa no es ninguna.
        std::fs::create_dir_all(dir.join("0.90.0")).expect("carpeta");
        assert_eq!(instaladas(&dir), ["0.85.0", "0.9.0"]);
        std::fs::remove_dir_all(dir).expect("limpio");
    }

    #[tokio::test]
    async fn uno_que_no_dice_su_version_no_se_instala_y_el_de_antes_se_queda() {
        let dir = std::env::temp_dir().join(format!("undaload-manos-malo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let origen = dir.join("origen/paquete");
        let programa = origen.join(PROGRAMA);
        std::fs::create_dir_all(programa.parent().expect("carpeta")).expect("carpeta");
        std::fs::copy("/bin/echo", &programa).expect("programa");
        let paquete = dir.join("paquete.tgz");
        let hecho = std::process::Command::new("/usr/bin/tar")
            .arg("-czf")
            .arg(&paquete)
            .arg("-C")
            .arg(dir.join("origen"))
            .arg("paquete")
            .status();
        assert!(hecho.is_ok_and(|s| s.success()));
        let gestor = GestorComponentes::nuevo(dir.join("datos"))
            .solo_en_carpeta(true)
            .con_artefacto(
                Componente::Manos,
                pruebas::artefacto_local(std::fs::read(&paquete).expect("paquete")),
            );
        let antes = gestor.carpeta_manos().join("0.1.0").join(PROGRAMA);
        std::fs::create_dir_all(antes.parent().expect("carpeta")).expect("carpeta");
        std::fs::copy("/bin/echo", &antes).expect("programa");
        assert!(gestor.asegurar_manos(&|_, _| {}).await.is_err());
        assert_eq!(instaladas(&gestor.carpeta_manos()), ["0.1.0"]);
        let quedan = std::fs::read_dir(gestor.carpeta_manos()).expect("carpeta");
        assert_eq!(quedan.count(), 1, "sin restos de la descarga");
        gestor.quitar_manos().await.expect("se quita");
        assert!(gestor.detectar_manos().is_none());
        std::fs::remove_dir_all(dir).expect("limpio");
    }

    /// El de verdad: se baja, se comprueba su firma y contesta dentro de la caja. No mira ni toca nada del Mac.
    #[tokio::test]
    #[ignore = "descarga 12 MB de su autor"]
    async fn el_oficial_se_instala_y_contesta_encerrado() {
        let dir =
            std::env::temp_dir().join(format!("undaload-manos-oficial-{}", std::process::id()));
        let gestor = GestorComponentes::nuevo(&dir).solo_en_carpeta(true);
        let con = gestor.asegurar_manos(&|_, _| {}).await.expect("se instala");
        assert!(
            con.programa
                .starts_with(gestor.carpeta_manos().join(VERSION))
        );
        assert!(gestor.comprobar(Componente::Manos).await.is_ok());
        std::fs::remove_dir_all(dir).expect("limpio");
    }
}
