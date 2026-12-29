//! Engram, donde Undine apunta lo que sirve otro día. Se instala la primera vez que hay algo que apuntar. Aquí solo se trae y se
//! comprueba, encerrado y sin red; cómo se usa está en [`crate::apuntes`].

use super::*;

/// La que trae la app.
pub(super) const VERSION: &str = "3.9.0";
pub(super) const PROGRAMA: &str = "engram";

/// El de este Mac. Pide macOS 12 (`otool -l`), menos que la app.
#[must_use]
pub(super) fn oficial(arquitectura: Arquitectura) -> ArtefactoOficial {
    let (procesador, bytes, sha256) = if arquitectura.es_arm64() {
        (
            "arm64",
            8_270_830,
            "15a48f57596e7b31d409c7e0f4a73e442ee88eee18bb8b16eae26a5c6dd15ee0",
        )
    } else {
        (
            "amd64",
            8_784_398,
            "ac3e29c2f44c7d3304b4cad306ec41876373b3cd2298941fc1cb9b7b82a18e2d",
        )
    };
    ArtefactoOficial {
        nombre: "apuntes.zip".to_owned(),
        url: format!(
            "https://github.com/Gentleman-Programming/engram/releases/download/v{VERSION}/\
             engram_{VERSION}_darwin_{procesador}.tar.gz"
        ),
        bytes,
        sha256: sha256.to_owned(),
        licencia: "MIT (binario externo)".to_owned(),
        verificar_firma_pkg: false,
    }
}

impl GestorComponentes {
    /// Subcarpeta del programa. Lo apuntado no está aquí: esta se cambia entera con cada versión.
    #[must_use]
    pub fn carpeta_apuntes(&self) -> PathBuf {
        self.carpeta().join("apuntes")
    }

    /// Lo deja listo, instalándolo si falta.
    ///
    /// # Errors
    /// Si no se puede bajar o comprobar.
    pub async fn asegurar_apuntes(
        &self,
        avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
    ) -> Result<PathBuf> {
        self.asegurar(&[Componente::Apuntes], avisar).await?;
        self.detectar(Componente::Apuntes)
            .map(|info| info.ruta)
            .ok_or_else(|| "no se ha instalado".into())
    }

    pub(super) async fn instalar_apuntes(
        &self,
        avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
    ) -> Result<InfoComponente> {
        let procesador = self.sistema_actual().arquitectura;
        let suyo = self.artefacto(Componente::Apuntes, || oficial(procesador));
        let dir = self.carpeta_apuntes();
        tokio::fs::create_dir_all(&dir).await?;
        limpiar_restos_en(&dir, &suyo.nombre);
        let paquete = dir.join(&suyo.nombre);
        descargar_con_sha256(&suyo, &paquete, Componente::Apuntes, self, avisar).await?;
        let nuevo = dir.join("extraido-tmp");
        tokio::fs::create_dir_all(&nuevo).await?;
        let puesto = async {
            // Del paquete solo se saca el programa.
            let salida = Command::new("/usr/bin/tar")
                .arg("-xf")
                .arg(&paquete)
                .arg("-C")
                .arg(&nuevo)
                .arg(PROGRAMA)
                .kill_on_drop(true)
                .output()
                .await?;
            if !salida.status.success() {
                return Err(crate::fallos::ajeno(
                    "No se pudo descomprimir donde Undine apunta",
                    String::from_utf8_lossy(&salida.stderr).trim(),
                ));
            }
            let sacado = nuevo.join(PROGRAMA);
            asegurar_ejecutable(&sacado)?;
            tokio::fs::rename(&sacado, dir.join(PROGRAMA)).await?;
            Result::Ok(())
        }
        .await;
        let _ = tokio::fs::remove_dir_all(&nuevo).await;
        let _ = tokio::fs::remove_file(&paquete).await;
        puesto?;
        self.detectar(Componente::Apuntes)
            .ok_or_else(|| "no se ha instalado".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hay_para_los_dos_procesadores_y_sale_de_su_sitio() {
        for a in [Arquitectura::Arm64, Arquitectura::X86_64] {
            let suyo = oficial(a);
            assert!(Pieza::Engram.admite(&suyo.url), "{}", suyo.url);
            assert_eq!(suyo.sha256.len(), 64);
        }
    }
}
