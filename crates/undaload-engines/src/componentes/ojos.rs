//! Blood Browser, con el que el asistente lee webs sin enseñarlas. Se instala la primera vez que hace falta. Aquí solo se
//! trae y se comprueba, encerrado y sin red; cómo se usa está en `undaload-ojos`.

use super::*;

/// La que trae la app.
pub(super) const VERSION: &str = "0.1.12";
pub(super) const PROGRAMA: &str = "blood-browser";
/// Dentro de su carpeta personal, que es la que se le dice.
const DONDE_LAS_BUSCA: &str = "Library/Fonts";
/// `otool -l` del suyo: `minos 15.0`.
const MIN_MACOS: VersionMac = VersionMac::nueva(15, 0, 0);

/// Las letras con las que coloca y pinta una página en cualquier escritura. Las del Mac no se le dan: las carga todas, y son
/// medio giga de memoria. Con estas siete megas pasa de 8 a 28.
const DE_GOOGLE: &str =
    "https://raw.githubusercontent.com/google/fonts/d50d12f162efc7bde4ce60f64b03949c56c9f317/ofl";
const LETRAS: [(&str, &str, u64, &str); 5] = [
    (
        "NotoSans.ttf",
        "notosans/NotoSans%5Bwdth,wght%5D.ttf",
        2_049_096,
        "bfb7bb691513f12e734dc346c03a03f784912432d7e3fa8e56efcf906fe86b3d",
    ),
    (
        "NotoSansArabic.ttf",
        "notosansarabic/NotoSansArabic%5Bwdth,wght%5D.ttf",
        844_676,
        "63111b5b2e074dd48cc67692e0a2726d86ee94c1c37fe8598257b7b4e87e869e",
    ),
    (
        "NotoSansHebrew.ttf",
        "notosanshebrew/NotoSansHebrew%5Bwdth,wght%5D.ttf",
        112_640,
        "7ef36a2c3593758cdb622e1bdef4f84523e92fbc3ccc667438dd80ff54c2de88",
    ),
    (
        "NotoSansDevanagari.ttf",
        "notosansdevanagari/NotoSansDevanagari%5Bwdth,wght%5D.ttf",
        641_944,
        "14ec4af41f27482216d1c2229f417ff9b1425e1babb014e57d1d40d03229853e",
    ),
    // Chino, japonés y coreano.
    (
        "DroidSansFallback.ttf",
        "https://raw.githubusercontent.com/aosp-mirror/platform_frameworks_base/adba66b5d89fd8382c4f6b90d772942d86d5afbf/data/fonts/DroidSansFallback.ttf",
        3_640_264,
        "730b5a43df486ddfca711cdf54a87836ca0913e2930f7e52d646beeb8efc5dc8",
    ),
];

/// El de este Mac. Su autor solo lo publica para los de Apple.
///
/// # Errors
/// Si no hay ninguno que funcione en él.
pub(super) fn seleccionar(sistema: SistemaMac) -> std::result::Result<ArtefactoOficial, String> {
    if !sistema.arquitectura.es_arm64() || !sistema.admite(MIN_MACOS, false) {
        return Err(tf!(
            "Lo que lee webs necesita un Mac con procesador de Apple y macOS {MIN_MACOS} o posterior."
        ));
    }
    Ok(ArtefactoOficial {
        nombre: "ojos.zip".to_owned(),
        url: format!(
            "https://github.com/context-dot-dev/blood-browser/releases/download/v{VERSION}/blood-browser-macos-arm64.gz"
        ),
        bytes: 12_935_967,
        sha256: "e8fdd3185fa9eb95e19add2e6353cba49a078b5eebcf002f58f352f638d185bd".to_owned(),
        licencia: "MIT (binario externo)".to_owned(),
        verificar_firma_pkg: false,
    })
}

impl GestorComponentes {
    /// Subcarpeta de lo que lee webs.
    #[must_use]
    pub fn carpeta_ojos(&self) -> PathBuf {
        self.carpeta().join("ojos")
    }

    /// El programa, si está instalado y se ha visto trabajar desde que se abrió la app.
    #[must_use]
    pub fn ojos_listos(&self) -> Option<PathBuf> {
        (self.estado(Componente::Ojos) == EstadoComponente::Listo)
            .then(|| self.detectar(Componente::Ojos))
            .flatten()
            .map(|info| info.ruta)
    }

    /// La carpeta con sus letras, puesta como la espera, si están todas.
    #[must_use]
    pub fn letras_de_los_ojos(&self) -> Option<PathBuf> {
        let casa = self.carpeta_ojos().join("letras");
        let en = casa.join(DONDE_LAS_BUSCA);
        let estan = |(nombre, _, mide, _): &(&str, &str, u64, &str)| {
            std::fs::metadata(en.join(nombre)).is_ok_and(|m| m.len() == *mide)
        };
        LETRAS.iter().all(estan).then_some(casa)
    }

    /// Lo que se descarga de letras, en bytes.
    pub(super) fn bytes_de_letras() -> u64 {
        LETRAS.iter().map(|(_, _, bytes, _)| bytes).sum()
    }

    /// Las trae si faltan. Sin ellas también lee: solo coloca y pinta peor lo que no es latino.
    async fn traer_letras(&self) -> Result<()> {
        let en = self.carpeta_ojos().join("letras").join(DONDE_LAS_BUSCA);
        for (nombre, de, bytes, sha256) in LETRAS {
            let suya = ArtefactoOficial {
                nombre: nombre.to_owned(),
                url: if de.starts_with("https://") {
                    de.to_owned()
                } else {
                    format!("{DE_GOOGLE}/{de}")
                },
                bytes,
                sha256: sha256.to_owned(),
                licencia: "OFL-1.1 y Apache-2.0".to_owned(),
                verificar_firma_pkg: false,
            };
            super::descarga::bajar(&suya, &en.join(nombre), &self.salida, &|_| {}).await?;
        }
        Ok(())
    }

    /// Lo deja listo, instalándolo si falta.
    ///
    /// # Errors
    /// Si no hay para este Mac, o no se puede bajar o comprobar.
    pub async fn asegurar_ojos(
        &self,
        avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
    ) -> Result<PathBuf> {
        self.asegurar(&[Componente::Ojos], avisar).await?;
        self.ojos_listos()
            .ok_or_else(|| "no se ha instalado".into())
    }

    pub(super) async fn instalar_ojos(
        &self,
        avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
    ) -> Result<InfoComponente> {
        let oficial = seleccionar(self.sistema_actual())?;
        let suyo = self.artefacto(Componente::Ojos, || oficial);
        let dir = self.carpeta_ojos();
        tokio::fs::create_dir_all(&dir).await?;
        limpiar_restos_en(&dir, &suyo.nombre);
        let paquete = dir.join(&suyo.nombre);
        descargar_con_sha256(&suyo, &paquete, Componente::Ojos, self, avisar).await?;
        let nuevo = dir.join("extraido-tmp");
        let _ = tokio::fs::remove_dir_all(&nuevo).await;
        tokio::fs::create_dir_all(&nuevo).await?;
        let (de, a) = (paquete.clone(), nuevo.join(PROGRAMA));
        let puesto = async {
            let sacado = a.clone();
            tokio::task::spawn_blocking(move || sacar(&de, &sacado)).await??;
            asegurar_ejecutable(&a)?;
            tokio::fs::rename(&a, dir.join(PROGRAMA)).await?;
            Result::Ok(())
        }
        .await;
        let _ = tokio::fs::remove_dir_all(&nuevo).await;
        let _ = tokio::fs::remove_file(&paquete).await;
        puesto?;
        // De la de una prueba no hay letras que traer.
        if !crate::salida::es_de_este_mac(&suyo.url)
            && let Err(e) = self.traer_letras().await
        {
            undaload_sistema::diario::anotar("ojos", format_args!("sin letras: {e}"));
        }
        self.detectar(Componente::Ojos)
            .ok_or_else(|| "no se ha instalado".into())
    }
}

/// Viene comprimido él solo. La huella ya dice que es el bueno; el tope es por si algún día no lo fuera.
fn sacar(de: &Path, a: &Path) -> std::io::Result<()> {
    use std::io::Read as _;
    const MAX: u64 = 256 * 1024 * 1024;
    let abierto = flate2::read::GzDecoder::new(std::fs::File::open(de)?);
    let mut destino = std::fs::File::create(a)?;
    let escritos = std::io::copy(&mut abierto.take(MAX), &mut destino)?;
    if escritos == MAX {
        return Err(std::io::ErrorKind::FileTooLarge.into());
    }
    destino.sync_all()
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::*;

    fn comprimido(guion: &str) -> Vec<u8> {
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(guion.as_bytes()).expect("comprime");
        gz.finish().expect("acaba")
    }

    fn gestor(caso: &str, guion: &str) -> (PathBuf, GestorComponentes) {
        let dir = std::env::temp_dir().join(format!("undaload-ojos-{caso}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mac = SistemaMac::nuevo(VersionMac::nueva(27, 0, 0), Arquitectura::Arm64);
        let gestor = GestorComponentes::nuevo(&dir)
            .solo_en_carpeta(true)
            .con_sistema(mac)
            .con_artefacto(
                Componente::Ojos,
                pruebas::artefacto_local(comprimido(guion)),
            );
        (dir, gestor)
    }

    #[tokio::test]
    async fn se_instala_si_trabaja_y_si_no_no_se_usa() {
        let (dir, bueno) = gestor("bien", "#!/bin/sh\necho 'y agua'\n");
        assert!(bueno.ojos_listos().is_none(), "aún no se ha pedido");
        let ruta = bueno.asegurar_ojos(&|_, _| {}).await.expect("se instala");
        assert_eq!(ruta, dir.join("ojos").join(PROGRAMA));
        let quedan = std::fs::read_dir(dir.join("ojos")).expect("carpeta");
        assert_eq!(quedan.count(), 1, "sin restos de la descarga");
        std::fs::remove_dir_all(dir).expect("limpio");

        let (dir, malo) = gestor("mal", "#!/bin/sh\necho nada\n");
        assert!(malo.asegurar_ojos(&|_, _| {}).await.is_err());
        assert!(malo.ojos_listos().is_none());
        std::fs::remove_dir_all(dir).expect("limpio");
    }

    #[test]
    fn solo_hay_para_los_de_apple() {
        let mac = |v, a| SistemaMac::nuevo(VersionMac::nueva(v, 0, 0), a);
        assert!(seleccionar(mac(15, Arquitectura::Arm64)).is_ok());
        assert!(seleccionar(mac(14, Arquitectura::Arm64)).is_err());
        assert!(seleccionar(mac(27, Arquitectura::X86_64)).is_err());
        let suyo = seleccionar(mac(27, Arquitectura::Arm64)).expect("hay");
        assert!(Pieza::BloodBrowser.admite(&suyo.url));
    }

    /// El de verdad: se baja, se comprueba su huella y lee una página dentro de la caja.
    #[tokio::test]
    #[ignore = "descarga 20 MB de sus autores"]
    async fn el_oficial_se_instala_y_lee_encerrado() {
        let dir =
            std::env::temp_dir().join(format!("undaload-ojos-oficial-{}", std::process::id()));
        let gestor = GestorComponentes::nuevo(&dir).solo_en_carpeta(true);
        gestor.asegurar_ojos(&|_, _| {}).await.expect("se instala");
        let version = gestor.preguntar_version(Pieza::BloodBrowser).await;
        assert_eq!(version.as_deref(), Some(VERSION));
        assert!(gestor.letras_de_los_ojos().is_some());
        std::fs::remove_dir_all(dir).expect("limpio");
    }
}
