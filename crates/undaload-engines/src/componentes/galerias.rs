//! gallery-dl, que lee las galerías de imágenes de algunas webs. No se publica para macOS: se arma aquí con un
//! Python suelto y las seis bibliotecas que usa, cada pieza con su huella fijada. Nada de esto toca el Python
//! que haya en el Mac.

use super::*;

/// La que trae la app. Su publicación no lleva firma: solo la cambia nuestra lista.
pub(super) const VERSION: &str = "1.32.23";
/// Donde queda armada.
pub(super) const ARMADA: &str = "actual";
/// Lo que dice de qué versión es.
const MARCA: &str = "version";

/// Con qué se lee una galería.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HerramientasGalerias {
    /// El Python que la ejecuta.
    pub python: PathBuf,
    /// Todo lo suyo: lo único que tiene que poder leer.
    pub carpeta: PathBuf,
}

impl HerramientasGalerias {
    /// Lo que va delante de los argumentos de gallery-dl.
    #[must_use]
    pub fn arranque(&self) -> [std::ffi::OsString; 5] {
        // Aislado: ni variables, ni bibliotecas de la persona, ni la carpeta en la que se esté.
        [
            "-I".into(),
            "-B".into(),
            "-c".into(),
            "import sys; sys.path.insert(0, sys.argv.pop(1)); import gallery_dl; sys.exit(gallery_dl.main())"
                .into(),
            self.carpeta.join("lib").into(),
        ]
    }
}

fn python(sistema: SistemaMac) -> ArtefactoOficial {
    let (arquitectura, bytes, sha256) = if sistema.arquitectura.es_arm64() {
        (
            "aarch64",
            24_151_264,
            "31560ea435133f1f81691492e56a84471e618ce242a835eb87e24c79c57c993c",
        )
    } else {
        (
            "x86_64",
            24_054_998,
            "9e108fdb39f20ebcd1e618c3ece8d34e9b98731429e5f81729c867e94604b191",
        )
    };
    ArtefactoOficial {
        nombre: "python.zip".to_owned(),
        url: format!(
            "https://github.com/astral-sh/python-build-standalone/releases/download/20261215/\
             cpython-3.14.11%2B20261215-{arquitectura}-apple-darwin-install_only_stripped.tar.gz"
        ),
        bytes,
        sha256: sha256.to_owned(),
        licencia: "PSF-2.0 (binario externo)".to_owned(),
        verificar_firma_pkg: false,
    }
}

/// gallery-dl y lo que necesita, tal como lo publican sus autores en PyPI.
fn bibliotecas() -> [ArtefactoOficial; 6] {
    [
        (
            "c4/df/eff64daee42cf54a4227942410e36123fd9f1facca3b9b21dbc3508fafd5/gallery_dl-1.32.23",
            970_340,
            "f21e8e5f821e631f5c0e4a38fb33603ce5c00a7cb7ff16866327296133eeac8c",
            "GPL-2.0-only",
        ),
        (
            "a0/f4/c67b0b3f1b9245e8d266f0f112c500d50e5b4e83cb6f3b71b6528104182a/requests-2.34.2",
            73_075,
            "2a0d60c172f83ac6ab31e4554906c0f3b3588d37b5cb939b1c061f4907e278e0",
            "Apache-2.0",
        ),
        (
            "2a/6c/4df62db7d535c9b55abf7dfc92f86f15234eb82f7f45ce9ffc2be9f70743/urllib3-2.8.1",
            137_362,
            "12e17a1ecf5a4b92c85b50e43c624b039033bf0ffadb98f77cd8e53fa57b0435",
            "MIT",
        ),
        (
            "30/a7/caf58945e4b58d65a2e1600a58874c054186ed409c4ea39de423a0862dcb/idna-3.22",
            70_668,
            "31a31af1332d71003834bba75d6ace36b5c68932a27e803d745d3fb0e78988e4",
            "BSD-3-Clause",
        ),
        (
            "6d/39/5eec3296860b94ac20bb8ed807725b88f6adfab3f343df592afd975f5f86/certifi-2026.11.20",
            127_913,
            "7422df25243767b9877031a2248cb14d09ddac9beee846f4cef3d5c9191d488f",
            "MPL-2.0",
        ),
        (
            "d2/0d/07ab8eb9b7015274353eac2add4067bde1ab1b51912bbae505392905eedd/charset_normalizer-3.5.3",
            68_878,
            "96e268b0cbda016ac519513294fcd17032264085b600abaac58b93049477e132",
            "MIT",
        ),
    ]
    .map(|(ruta, bytes, sha256, licencia)| ArtefactoOficial {
        nombre: format!("{}.zip", ruta.rsplit('/').next().unwrap_or(ruta)),
        url: format!("https://files.pythonhosted.org/packages/{ruta}-py3-none-any.whl"),
        bytes,
        sha256: sha256.to_owned(),
        licencia: licencia.to_owned(),
        verificar_firma_pkg: false,
    })
}

/// Las piezas para el Mac actual, con gallery-dl la primera.
#[must_use]
pub fn piezas_de_galerias() -> Vec<ArtefactoOficial> {
    piezas_para(sistema_por_defecto())
}

/// Las bibliotecas y, al final, el Python: el orden que espera [`GestorComponentes::instalar_galerias`].
pub(super) fn piezas_para(sistema: SistemaMac) -> Vec<ArtefactoOficial> {
    bibliotecas().into_iter().chain([python(sistema)]).collect()
}

/// Lo que hay que descargar para leer galerías, en bytes.
#[must_use]
pub fn bytes_de_galerias() -> u64 {
    piezas_de_galerias().iter().map(|p| p.bytes).sum()
}

/// La versión que hay armada en esa carpeta.
fn armada_en(carpeta: &Path) -> Option<InfoComponente> {
    let version = std::fs::read_to_string(carpeta.join(MARCA)).ok()?;
    Some(InfoComponente {
        version: Some(version),
        ..detectar_propio(Componente::Galerias, carpeta.join("python/bin/python3.14"))?
    })
}

impl GestorComponentes {
    /// Subcarpeta de gallery-dl.
    #[must_use]
    pub fn carpeta_galerias(&self) -> PathBuf {
        self.carpeta().join("gallery-dl")
    }

    pub(super) fn detectar_galerias(&self) -> Option<InfoComponente> {
        armada_en(&self.carpeta_galerias().join(ARMADA))
    }

    /// Deja listo lo que lee galerías, instalándolo si falta.
    ///
    /// # Errors
    /// Si alguna pieza no se puede bajar o comprobar, o si juntas no funcionan.
    pub async fn asegurar_galerias(
        &self,
        avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
    ) -> Result<HerramientasGalerias> {
        self.asegurar(&[Componente::Galerias], avisar).await?;
        self.herramientas_de_galerias()
            .ok_or_else(|| "falta gallery-dl".into())
    }

    pub(super) fn herramientas_de_galerias(&self) -> Option<HerramientasGalerias> {
        Some(HerramientasGalerias {
            python: self.detectar_galerias()?.ruta,
            carpeta: self.carpeta_galerias().join(ARMADA),
        })
    }

    pub(super) async fn instalar_galerias(
        &self,
        avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
    ) -> Result<InfoComponente> {
        let dir = self.carpeta_galerias();
        // En las pruebas, el paquete que se pone en su lugar lo trae todo.
        let mut sueltas = if self.tiene_override(Componente::Galerias) {
            vec![self.artefacto(Componente::Galerias, || python(self.sistema_actual()))]
        } else {
            self.partes_de(Pieza::GalleryDl, piezas_para(self.sistema_actual()))
        };
        let suyo = sueltas.pop().ok_or("no se sabe qué hay que instalar")?;
        let version = self
            .elegida(Pieza::GalleryDl)
            .map_or_else(|| VERSION.to_owned(), |e| e.version);
        let armando = dir.join("extraido-tmp");
        let _ = tokio::fs::remove_dir_all(&armando).await;
        let lib = armando.join("lib");
        tokio::fs::create_dir_all(&lib).await?;
        let hecho = async {
            for (pieza, donde) in sueltas.iter().map(|p| (p, &lib)).chain([(&suyo, &armando)]) {
                let paquete = dir.join(&pieza.nombre);
                descargar_con_sha256(pieza, &paquete, Componente::Galerias, self, avisar).await?;
                // El `tar` de macOS también abre los `.zip`, que es lo que son las bibliotecas.
                let salida = Command::new("/usr/bin/tar")
                    .arg("-xf")
                    .arg(&paquete)
                    .arg("-C")
                    .arg(donde)
                    .kill_on_drop(true)
                    .output()
                    .await?;
                let _ = tokio::fs::remove_file(&paquete).await;
                if !salida.status.success() {
                    return Err(crate::fallos::ajeno(
                        "No se pudo descomprimir gallery-dl",
                        String::from_utf8_lossy(&salida.stderr).trim(),
                    ));
                }
            }
            tokio::fs::write(armando.join(MARCA), &version).await?;
            let armada = dir.join(ARMADA);
            let _ = tokio::fs::remove_dir_all(&armada).await;
            tokio::fs::rename(&armando, &armada).await?;
            Result::Ok(())
        }
        .await;
        let _ = tokio::fs::remove_dir_all(&armando).await;
        hecho?;
        self.detectar_galerias()
            .ok_or_else(|| "no se pudo instalar gallery-dl".into())
    }

    pub(super) async fn comprobar_galerias(&self) -> Result<()> {
        let con = self
            .herramientas_de_galerias()
            .ok_or("gallery-dl no está instalado")?;
        let mesa = muestras::Mesa::nueva()?;
        let argumentos = con.arranque().into_iter().chain(["--version".into()]);
        let salida = muestras::encerrado_con(&con, &mesa.0, argumentos).await?;
        let dicho = String::from_utf8_lossy(&salida.stdout);
        let version = self.detectar_galerias().and_then(|i| i.version);
        if version.as_deref() != Some(dicho.trim()) {
            return Err(crate::fallos::ajeno(
                "gallery-dl no funciona",
                String::from_utf8_lossy(&salida.stderr).trim(),
            ));
        }
        Ok(())
    }
}
