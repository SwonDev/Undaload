//! i2pd, el router de I2P. Lo compila Undaload con `scripts/i2pd.sh`: el de su autor para Mac es solo de Intel y va sin
//! firmar. Se instala cuando la persona enciende I2P y no antes. Cómo se usa está en [`crate::i2p`].

use super::*;

/// La que trae la app.
pub(super) const VERSION: &str = "3.0.0.1";
/// El programa, dentro de su carpeta. A su lado van los certificados con los que comprueba quién le presenta la red.
const PROGRAMA: &str = "i2pd";
/// De qué versión es y de dónde sale.
const DICE: &str = "LEEME.txt";
pub(crate) const CERTIFICADOS: &str = "certificados";

pub(super) fn oficial(procesador: Arquitectura) -> ArtefactoOficial {
    let (arquitectura, bytes, sha256) = if procesador.es_arm64() {
        (
            "arm64",
            4_089_275,
            "826c2c98c7ca1b11ca0f336e1c96df4d3c9f39821c489af96fd16a235ca12dfb",
        )
    } else {
        (
            "x86_64",
            4_072_325,
            "d7458cf12a9bc1a6a408505ef0dde8379feb68a4ddb5bfc2d3782e717e013af0",
        )
    };
    ArtefactoOficial {
        nombre: "i2pd.zip".to_owned(),
        url: format!(
            "https://github.com/SwonDev/Undaload/releases/download/i2pd-{VERSION}/\
             i2pd-{VERSION}-macos-{arquitectura}.tar.gz"
        ),
        bytes,
        sha256: sha256.to_owned(),
        licencia: "BSD-3-Clause (binario externo)".to_owned(),
        verificar_firma_pkg: false,
    }
}

impl GestorComponentes {
    /// Subcarpeta del router de I2P. Lo que él va apuntando de la red está en otra.
    #[must_use]
    pub fn carpeta_i2pd(&self) -> PathBuf {
        self.carpeta().join("i2pd")
    }

    pub(super) fn detectar_i2pd(&self) -> Option<InfoComponente> {
        let carpeta = self.carpeta_i2pd();
        let suyo = detectar_propio(Componente::I2p, carpeta.join(PROGRAMA))
            .filter(|_| carpeta.join(CERTIFICADOS).is_dir())?;
        // La del paquete: el programa dice la suya recortada, y no cuenta con qué se ha compilado.
        let version = std::fs::read_to_string(carpeta.join(DICE))
            .ok()
            .and_then(|dice| muestras::version_en(dice.lines().next()?));
        Some(InfoComponente { version, ..suyo })
    }

    /// Lo deja listo, instalándolo si falta. Antes pone la versión nueva, si estaba esperando a que nadie lo usara.
    ///
    /// # Errors
    /// Si no se puede bajar o comprobar.
    pub(crate) async fn asegurar_i2pd(&self) -> Result<PathBuf> {
        self.estrenar_la_lista(Pieza::I2pd).await;
        self.asegurar(&[Componente::I2p], &|c, e| self.contar(c, e))
            .await?;
        self.detectar_i2pd()
            .map(|info| info.ruta)
            .ok_or_else(|| "no se ha instalado".into())
    }

    /// Lo borra, con lo que sabía de la red.
    pub(crate) async fn quitar_i2pd(&self) -> Result<()> {
        let _unico = self.video.lock().await;
        self.olvidar(Componente::I2p);
        for carpeta in [self.carpeta_i2pd(), crate::i2p::carpeta_de(self)] {
            match tokio::fs::remove_dir_all(carpeta).await {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
        }
        Ok(())
    }

    pub(super) async fn instalar_i2pd(
        &self,
        avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
    ) -> Result<InfoComponente> {
        let procesador = self.sistema_actual().arquitectura;
        let suyo = self.artefacto(Componente::I2p, || oficial(procesador));
        let dir = self.carpeta_i2pd();
        tokio::fs::create_dir_all(&dir).await?;
        limpiar_restos_en(&dir, &suyo.nombre);
        let (paquete, nuevo) = (dir.join(&suyo.nombre), dir.join("extraido-tmp"));
        descargar_con_sha256(&suyo, &paquete, Componente::I2p, self, avisar).await?;
        tokio::fs::create_dir_all(&nuevo).await?;
        let puesto = sacar(&paquete, &nuevo, &dir).await;
        let _ = tokio::fs::remove_dir_all(&nuevo).await;
        let _ = tokio::fs::remove_file(&paquete).await;
        puesto?;
        self.detectar_i2pd()
            .ok_or_else(|| "no se ha instalado".into())
    }
}

/// Lo abre aparte y lo pone en su sitio, el programa lo último: sin él no se da por instalado.
async fn sacar(paquete: &Path, nuevo: &Path, dir: &Path) -> Result<()> {
    let salida = Command::new("/usr/bin/tar")
        .args(["-x", "--strip-components", "1", "-f"])
        .arg(paquete)
        .arg("-C")
        .arg(nuevo)
        .kill_on_drop(true)
        .output()
        .await?;
    if !salida.status.success() {
        return Err(crate::fallos::ajeno(
            "No se pudo descomprimir el router de I2P",
            String::from_utf8_lossy(&salida.stderr).trim(),
        ));
    }
    asegurar_ejecutable(&nuevo.join(PROGRAMA))?;
    for carpeta in [CERTIFICADOS, "licencias"] {
        let _ = tokio::fs::remove_dir_all(dir.join(carpeta)).await;
        tokio::fs::rename(nuevo.join(carpeta), dir.join(carpeta)).await?;
    }
    tokio::fs::rename(nuevo.join(DICE), dir.join(DICE)).await?;
    tokio::fs::rename(nuevo.join(PROGRAMA), dir.join(PROGRAMA)).await?;
    Ok(())
}
