use super::*;

const INCOMPLETO: &str = "el antivirus ha llegado incompleto: vuelve a instalarlo";

pub(super) async fn instalar_payload_clamav(
    expandido: &Path,
    destino: &Path,
) -> Result<(PathBuf, PathBuf)> {
    let mut clamscan_src = None;
    let mut freshclam_src = None;
    let mut lib_dir_src = None;
    let mut certs_dir_src = None;
    buscar_archivos_clamav(
        expandido,
        &mut clamscan_src,
        &mut freshclam_src,
        &mut lib_dir_src,
        &mut certs_dir_src,
    );
    let scan = clamscan_src.ok_or(INCOMPLETO)?;
    let fresh = freshclam_src.ok_or(INCOMPLETO)?;

    let bin_dest = destino.join("bin");
    let lib_dest = destino.join("lib");
    let certs_dest = destino.join("etc").join("certs");
    tokio::fs::create_dir_all(&bin_dest).await?;
    tokio::fs::create_dir_all(&lib_dest).await?;

    if let Some(lib_src) = lib_dir_src {
        copiar_directorio_recursivo(&lib_src, &lib_dest).await?;
    }
    if let Some(certs_src) = certs_dir_src {
        copiar_directorio_recursivo(&certs_src, &certs_dest).await?;
    }
    // Reescribimos `LC_RPATH` en Rust puro (sin `install_name_tool` ni `otool`, que son señuelos
    // de Xcode/CLT en un Mac normal) y re-firmamos ad-hoc con `/usr/bin/codesign` (de serie).
    // Esto es necesario porque Cisco-Talos firma ClamAV con Hardened Runtime, que hace que macOS
    // ignore `DYLD_LIBRARY_PATH` / `DYLD_FALLBACK_LIBRARY_PATH`.
    if let Ok(entradas) = std::fs::read_dir(&lib_dest) {
        for entrada in entradas.flatten() {
            let p = entrada.path();
            if p.extension().and_then(|e| e.to_str()) == Some("dylib") && p.is_file() {
                let _ = reescribir_rpath_y_firmar(&p, "@loader_path").await?;
            }
        }
    }
    // Los programas, al final y ya enteros: con ellos en su sitio se da el antivirus por instalado.
    let aparte = destino.join("bin-nuevo");
    let _ = tokio::fs::remove_dir_all(&aparte).await;
    let puestos = async {
        tokio::fs::create_dir_all(&aparte).await?;
        let mut puestos = Vec::with_capacity(2);
        for (origen, nombre) in [(&fresh, "freshclam"), (&scan, "clamscan")] {
            let nuevo = aparte.join(nombre);
            tokio::fs::copy(origen, &nuevo).await?;
            asegurar_ejecutable(&nuevo)?;
            reescribir_rpath_y_firmar(&nuevo, "@executable_path/../lib").await?;
            puestos.push((nuevo, bin_dest.join(nombre)));
        }
        for (nuevo, suyo) in &puestos {
            tokio::fs::rename(nuevo, suyo).await?;
        }
        Result::Ok(())
    }
    .await;
    let _ = tokio::fs::remove_dir_all(&aparte).await;
    puestos?;
    Ok((bin_dest.join("clamscan"), bin_dest.join("freshclam")))
}

pub(super) const RPATH_CLAMAV_ORIGEN: &str = "/usr/local/clamav/lib";
pub(super) const MH_MAGIC_64: u32 = 0xFEED_FACF;
pub(super) const FAT_MAGIC: u32 = 0xCAFE_BABE;
pub(super) const LC_RPATH: u32 = 0x8000_001C;

pub(super) async fn reescribir_rpath_y_firmar(binario: &Path, nuevo_rpath: &str) -> Result<bool> {
    let mut bytes = tokio::fs::read(binario).await?;
    let cambio = reescribir_rpath_macho(&mut bytes, RPATH_CLAMAV_ORIGEN, nuevo_rpath)?;
    if !cambio {
        return Ok(false);
    }
    tokio::fs::write(binario, &bytes).await?;
    let salida = Command::new("/usr/bin/codesign")
        .args(["--force", "--sign", "-"])
        .arg(binario)
        .kill_on_drop(true)
        .output()
        .await?;
    if !salida.status.success() {
        let err = String::from_utf8_lossy(&salida.stderr);
        return Err(crate::fallos::ajeno(
            "macOS no dejó firmar una herramienta descargada",
            format_args!("{}: {}", binario.display(), err.trim()),
        ));
    }
    Ok(true)
}

/// Reescribe in-place las entradas `LC_RPATH` que coincidan con `viejo` por `nuevo` en un binario
/// Mach-O de 64 bits (delgado o universal/fat) sin mover offsets ni secciones.
pub(super) fn reescribir_rpath_macho(bytes: &mut [u8], viejo: &str, nuevo: &str) -> Result<bool> {
    if bytes.len() < 8 {
        return Ok(false);
    }
    let magic_be = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    if magic_be == FAT_MAGIC {
        let nfat = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
        if nfat > 32 || 8 + nfat.saturating_mul(20) > bytes.len() {
            return Ok(false);
        }
        let mut slices = Vec::with_capacity(nfat);
        for i in 0..nfat {
            let base = 8 + i * 20;
            let off = u32::from_be_bytes([
                bytes[base + 8],
                bytes[base + 9],
                bytes[base + 10],
                bytes[base + 11],
            ]) as usize;
            let size = u32::from_be_bytes([
                bytes[base + 12],
                bytes[base + 13],
                bytes[base + 14],
                bytes[base + 15],
            ]) as usize;
            if let Some(fin) = off.checked_add(size)
                && fin <= bytes.len()
            {
                slices.push((off, fin));
            }
        }
        let mut cambio = false;
        for (off, fin) in slices {
            if reescribir_rpath_thin64(&mut bytes[off..fin], viejo, nuevo)? {
                cambio = true;
            }
        }
        return Ok(cambio);
    }
    reescribir_rpath_thin64(bytes, viejo, nuevo)
}

pub(super) fn reescribir_rpath_thin64(slice: &mut [u8], viejo: &str, nuevo: &str) -> Result<bool> {
    if slice.len() < 32 {
        return Ok(false);
    }
    let magic = u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]);
    if magic != MH_MAGIC_64 {
        return Ok(false);
    }
    let ncmds = u32::from_le_bytes([slice[16], slice[17], slice[18], slice[19]]) as usize;
    let sizeofcmds = u32::from_le_bytes([slice[20], slice[21], slice[22], slice[23]]) as usize;
    let fin_cmds = 32usize.saturating_add(sizeofcmds).min(slice.len());
    let mut pos = 32usize;
    let mut cambio = false;

    for _ in 0..ncmds {
        if pos + 8 > fin_cmds {
            break;
        }
        let cmd = u32::from_le_bytes([slice[pos], slice[pos + 1], slice[pos + 2], slice[pos + 3]]);
        let cmdsize = u32::from_le_bytes([
            slice[pos + 4],
            slice[pos + 5],
            slice[pos + 6],
            slice[pos + 7],
        ]) as usize;
        if cmdsize < 8 || pos + cmdsize > fin_cmds {
            break;
        }
        if cmd == LC_RPATH && cmdsize >= 12 {
            let str_off = u32::from_le_bytes([
                slice[pos + 8],
                slice[pos + 9],
                slice[pos + 10],
                slice[pos + 11],
            ]) as usize;
            if str_off >= 12 && str_off < cmdsize {
                let region = &mut slice[pos + str_off..pos + cmdsize];
                let fin_str = region.iter().position(|&b| b == 0).unwrap_or(region.len());
                let actual = std::str::from_utf8(&region[..fin_str]).unwrap_or_default();
                if actual == viejo {
                    let nb = nuevo.as_bytes();
                    if nb.len() + 1 > region.len() {
                        return Err(format!(
                            "el nuevo LC_RPATH '{nuevo}' ({} B) no cabe en el hueco de {} B",
                            nb.len() + 1,
                            region.len()
                        )
                        .into());
                    }
                    region.fill(0);
                    region[..nb.len()].copy_from_slice(nb);
                    cambio = true;
                }
            }
        }
        pos += cmdsize;
    }
    Ok(cambio)
}

pub(super) fn buscar_archivos_clamav(
    raiz: &Path,
    clamscan: &mut Option<PathBuf>,
    freshclam: &mut Option<PathBuf>,
    lib_dir: &mut Option<PathBuf>,
    certs_dir: &mut Option<PathBuf>,
) {
    let Ok(entradas) = std::fs::read_dir(raiz) else {
        return;
    };
    for entrada in entradas.flatten() {
        let p = entrada.path();
        let nombre = entrada.file_name();
        if p.is_dir() {
            if nombre == "certs"
                && certs_dir.is_none()
                && p.read_dir().ok().is_some_and(|mut it| {
                    it.any(|e| {
                        e.ok().is_some_and(|f| {
                            let n = f.file_name().to_string_lossy().into_owned();
                            n.ends_with(".crt") || n.ends_with(".pem")
                        })
                    })
                })
            {
                *certs_dir = Some(p.clone());
            }
            if nombre == "lib"
                && lib_dir.is_none()
                && p.read_dir().ok().is_some_and(|mut it| {
                    it.any(|e| {
                        e.ok()
                            .is_some_and(|f| f.file_name().to_string_lossy().contains("libclamav"))
                    })
                })
            {
                *lib_dir = Some(p.clone());
            }
            buscar_archivos_clamav(&p, clamscan, freshclam, lib_dir, certs_dir);
        } else if p.is_file() {
            if nombre == "clamscan" && clamscan.is_none() {
                *clamscan = Some(p);
            } else if nombre == "freshclam" && freshclam.is_none() {
                *freshclam = Some(p);
            }
        }
    }
}

impl GestorComponentes {
    /// 7-Zip, si está instalado con el antivirus de la app o en el sistema.
    #[must_use]
    pub fn ruta_7zz(&self) -> Option<PathBuf> {
        let propio = self.carpeta_7zz().join("7zz");
        if propio.is_file() {
            return Some(propio);
        }
        (!self.solo_carpeta)
            .then(|| firmas::buscar_binario("7zz"))
            .flatten()
            // El de Homebrew es un guion que lanza otro, y en la caja no se puede lanzar nada.
            .filter(|ruta| crate::disfraz::es_programa(ruta))
    }

    /// ¿Está el oficial? Con el del sistema se va tirando, pero puede no saber abrir los RAR.
    pub(super) fn tiene_su_7zz(&self) -> bool {
        self.carpeta_7zz().join("7zz").is_file()
    }

    /// Deja listo lo que abre los comprimidos la primera vez que hace falta, aunque no se quiera el antivirus.
    /// Es un mega y se comprueba su huella.
    pub async fn preparar_7zz(&self) {
        if crate::abridor::siete_zip().is_none() {
            crate::abridor::usar_7zz(self.ruta_7zz());
        }
        if !self.tiene_su_7zz() {
            self.completar_antivirus().await;
        }
    }

    /// Aparte del antivirus: si aquel es el del sistema, este se instala igual.
    pub(super) fn carpeta_7zz(&self) -> PathBuf {
        self.carpeta().join("7zz")
    }

    /// Lo que va con el antivirus. Si no se puede, se dice en el diario y se vuelve a intentar.
    pub(super) async fn completar_antivirus(&self) {
        // En las pruebas el antivirus es de mentira y no se baja nada de Internet.
        if self.tiene_override(Componente::Antivirus) {
            return;
        }
        if let Err(e) = self.asegurar_7zz().await {
            undaload_sistema::diario::anotar("antivirus", format_args!("7-Zip: {e}"));
        }
    }

    /// Deja 7-Zip listo. El de Homebrew viene sin lo que abre los RAR: con ese solo, se instala el oficial. Sin él el antivirus sigue valiendo, y de lo que lleva una imagen de disco se dice que
    /// no se ha podido mirar: que falle no lo estropea.
    pub(super) async fn asegurar_7zz(&self) -> Result<()> {
        // El segundo se lo encuentra hecho: a la vez, uno vaciaba la carpeta en la que bajaba el otro.
        let _turno = self.turno_7zz.lock().await;
        if let Some(ruta) = self.ruta_7zz()
            && ejecutar_version(&ruta, &["i"])
                .await
                .is_ok_and(|s| sabe_abrir_rar(&s))
        {
            crate::abridor::usar_7zz(Some(ruta));
            return Ok(());
        }
        self.instalar_7zz().await?;
        crate::abridor::usar_7zz(self.ruta_7zz());
        Ok(())
    }

    /// Lo baja y lo deja en su carpeta, sin que nadie lo use todavía.
    pub(super) async fn instalar_7zz(&self) -> Result<()> {
        let de_la_app = seleccionar_7zz(self.sistema_actual());
        let artefacto = self
            .partes_de(Pieza::SieteZip, vec![de_la_app.clone()])
            .into_iter()
            .next()
            .unwrap_or(de_la_app);
        let dir = self.carpeta_7zz();
        let _ = tokio::fs::remove_dir_all(&dir).await;
        tokio::fs::create_dir_all(&dir).await?;
        let paquete = dir.join(&artefacto.nombre);
        // Su avance no se cuenta: es un mega dentro de lo del antivirus.
        descargar_con_sha256(
            &artefacto,
            &paquete,
            Componente::Antivirus,
            self,
            &|_, _| {},
        )
        .await?;
        let salida = Command::new("/usr/bin/tar")
            .arg("-xf")
            .arg(&paquete)
            .arg("-C")
            .arg(&dir)
            .args(["7zz", "License.txt"])
            .kill_on_drop(true)
            .output()
            .await?;
        if !salida.status.success() {
            return Err(crate::fallos::al_sacar(
                "No se pudo descomprimir 7-Zip",
                &salida.stderr,
                &paquete,
            ));
        }
        let _ = tokio::fs::remove_file(&paquete).await;
        let ruta = dir.join("7zz");
        asegurar_ejecutable(&ruta)?;
        let dice = ejecutar_version(&ruta, &["i"]).await?;
        if !sabe_abrir_rar(&dice) {
            return Err("7-Zip no arranca".into());
        }
        self.apuntar_instalada(Pieza::SieteZip);
        Ok(())
    }
}

/// ¿Trae, entre lo que sabe descomprimir, lo de los RAR? `dice` es lo que cuenta `7zz i`.
pub(super) fn sabe_abrir_rar(dice: &str) -> bool {
    dice.contains("7-Zip")
        && dice
            .lines()
            .any(|l| l.split_whitespace().next_back() == Some("Rar5"))
}
