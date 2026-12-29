//! Prepara el mpv que instala la app para verlo dentro de la ventana.
//!
//! El ejecutable oficial de mpv exporta la API de libmpv, pero macOS no deja cargar un ejecutable
//! como biblioteca y sus dependencias se buscan junto al programa que las carga. Aquí se saca una
//! copia aparte, en la carpeta de datos de la persona, con tres cambios en las cabeceras Mach-O: el
//! tipo pasa a ser cargable, la página cero encoge y las rutas parten de la propia biblioteca. El
//! código no se toca, no se redistribuye nada y el mpv original queda intacto.

use std::path::{Path, PathBuf};

use tokio::process::Command;

use crate::Result;

const MAGIA_64: u32 = 0xfeed_facf;
const CABECERA: usize = 32;
const TIPO_EJECUTABLE: u32 = 2;
const TIPO_CARGABLE: u32 = 8;
const SEGMENTO_64: u32 = 0x19;
/// Órdenes que nombran una biblioteca: la propia, las normales, las débiles, las reexportadas, las
/// perezosas y las ascendentes.
const BIBLIOTECAS: [u32; 6] = [0xd, 0xc, 0x8000_0018, 0x8000_001f, 0x20, 0x8000_0023];
const JUNTO_AL_PROGRAMA: &[u8] = b"@executable_path/lib/";
/// Lo que se deja de la página cero, que en un ejecutable ocupa 4 GB.
const PAGINA_CERO: u64 = 0x4000;
/// Cambia si cambia lo que se hace aquí, para rehacer las copias antiguas.
const VERSION: &str = "2";
const BIBLIOTECA: &str = "libmpv.so";
const ORIGEN: &str = "origen";
/// Quien le da Vulkan a la tarjeta gráfica del Mac. mpv.app lo trae aparte, porque nadie lo enlaza: se busca al ir a
/// usarlo, y lo que dice dónde está es una ficha.
const METAL: &str = "libMoltenVK.dylib";
const FICHA_VULKAN: &str = "vulkan.json";

/// La biblioteca lista para cargar en `carpeta`, si está y es de las que se hacen ahora.
#[must_use]
pub fn biblioteca(carpeta: &Path) -> Option<PathBuf> {
    let ruta = carpeta.join(BIBLIOTECA);
    let de_ahora = std::fs::read_to_string(carpeta.join(ORIGEN))
        .is_ok_and(|o| o.split(' ').next() == Some(VERSION));
    (de_ahora && ruta.is_file()).then_some(ruta)
}

/// Deja en `carpeta` la copia cargable de `mpv`, que tiene que ser el de un `mpv.app` completo. Si
/// ya está hecha con ese mismo mpv, no hace nada.
///
/// # Errors
/// Si el mpv no tiene la forma esperada o no se puede escribir o firmar la copia.
pub async fn asegurar(mpv: &Path, carpeta: &Path) -> Result<PathBuf> {
    let (programa, bibliotecas) = {
        let mpv = mpv.to_path_buf();
        tokio::task::spawn_blocking(move || leer(&mpv)).await??
    };
    let origen = format!("{VERSION} {}", crate::hash::sha256_bytes(&programa));
    let hecha = tokio::fs::read_to_string(carpeta.join(ORIGEN)).await;
    if hecha.is_ok_and(|h| h == origen)
        && let Some(lista) = biblioteca(carpeta)
    {
        return Ok(lista);
    }
    let nueva = carpeta.with_extension("nueva");
    let _ = tokio::fs::remove_dir_all(&nueva).await;
    let hecho = {
        let nueva = nueva.clone();
        tokio::task::spawn_blocking(move || escribir(programa, &bibliotecas, &nueva)).await?
    };
    let fin = match hecho {
        Ok(archivos) => firmar(&archivos).await,
        Err(e) => Err(e),
    };
    if let Err(e) = fin {
        let _ = tokio::fs::remove_dir_all(&nueva).await;
        return Err(e);
    }
    tokio::fs::write(nueva.join(ORIGEN), origen).await?;
    let _ = tokio::fs::remove_dir_all(carpeta).await;
    tokio::fs::rename(&nueva, carpeta).await?;
    biblioteca(carpeta).ok_or_else(|| "la copia de mpv no quedó en su sitio".into())
}

/// El programa y las rutas de sus bibliotecas.
fn leer(mpv: &Path) -> Result<(Vec<u8>, Vec<PathBuf>)> {
    let lib = mpv.with_file_name("lib");
    let mut bibliotecas: Vec<PathBuf> = std::fs::read_dir(&lib)
        .map_err(|e| {
            format!(
                "este mpv no trae sus bibliotecas al lado: {}",
                crate::fallos::causa(&e)
            )
        })?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "dylib") && p.is_file())
        .collect();
    // Sin él, mpv va igual y solo pierde lo que se pinta con Vulkan.
    let metal = mpv
        .ancestors()
        .nth(2)
        .map(|c| c.join("Frameworks").join(METAL))
        .filter(|m| m.is_file());
    bibliotecas.extend(metal);
    bibliotecas.sort();
    Ok((std::fs::read(mpv)?, bibliotecas))
}

fn escribir(programa: Vec<u8>, bibliotecas: &[PathBuf], destino: &Path) -> Result<Vec<PathBuf>> {
    let lib = destino.join("lib");
    std::fs::create_dir_all(&lib)?;
    let mut archivos = Vec::with_capacity(bibliotecas.len() + 1);
    for ruta in bibliotecas {
        let nombre = ruta.file_name().ok_or("biblioteca sin nombre")?;
        let copia = lib.join(nombre);
        std::fs::write(&copia, reubicar(std::fs::read(ruta)?, b"@loader_path/")?)?;
        archivos.push(copia);
    }
    if lib.join(METAL).is_file() {
        let ficha = serde_json::json!({
            "file_format_version": "1.0.0",
            "ICD": {
                "library_path": format!("./lib/{METAL}"),
                "api_version": "1.4.0",
                "is_portability_driver": true,
            },
        });
        std::fs::write(destino.join(FICHA_VULKAN), ficha.to_string())?;
    }
    let copia = destino.join(BIBLIOTECA);
    std::fs::write(
        &copia,
        hacer_cargable(reubicar(programa, b"@loader_path/lib/")?)?,
    )?;
    archivos.push(copia);
    Ok(archivos)
}

/// Al cambiar las cabeceras la firma deja de valer, y macOS no carga código sin firma.
async fn firmar(archivos: &[PathBuf]) -> Result<()> {
    let salida = Command::new("/usr/bin/codesign")
        .args(["--force", "--sign", "-", "--"])
        .args(archivos)
        .kill_on_drop(true)
        .output()
        .await?;
    if !salida.status.success() {
        let error = String::from_utf8_lossy(&salida.stderr);
        return Err(crate::fallos::ajeno(
            "No se pudo preparar el reproductor",
            error.trim(),
        ));
    }
    Ok(())
}

fn u32_en(datos: &[u8], en: usize) -> Result<u32> {
    let trozo = en
        .checked_add(4)
        .and_then(|fin| datos.get(en..fin))
        .ok_or("La biblioteca del reproductor está incompleta")?;
    Ok(u32::from_le_bytes(trozo.try_into()?))
}

/// Dónde empieza y cuánto ocupa cada orden de carga, con su tipo. Todo cae dentro de `datos`.
fn ordenes(datos: &[u8]) -> Result<Vec<(u32, usize, usize)>> {
    if u32_en(datos, 0)? != MAGIA_64 {
        return Err("no es un Mach-O de 64 bits".into());
    }
    let cuantas = u32_en(datos, 16)?;
    let mut en = CABECERA;
    let mut lista = Vec::new();
    for _ in 0..cuantas {
        let (tipo, largo) = (u32_en(datos, en)?, u32_en(datos, en + 4)? as usize);
        let fin = en
            .checked_add(largo)
            .ok_or("La biblioteca del reproductor está incompleta")?;
        if largo < 8 || fin > datos.len() {
            return Err("orden de carga con un tamaño imposible".into());
        }
        lista.push((tipo, en, largo));
        en = fin;
    }
    Ok(lista)
}

/// Cambia `@executable_path/lib/` por `prefijo`, que no puede ser más largo: la ruta ocupa el mismo
/// hueco y lo que sobra se rellena con ceros.
fn reubicar(mut datos: Vec<u8>, prefijo: &[u8]) -> Result<Vec<u8>> {
    debug_assert!(prefijo.len() <= JUNTO_AL_PROGRAMA.len());
    for (tipo, en, largo) in ordenes(&datos)? {
        if !BIBLIOTECAS.contains(&tipo) {
            continue;
        }
        let desde = u32_en(&datos, en + 8)? as usize;
        if desde >= largo {
            return Err("nombre de biblioteca fuera de su orden".into());
        }
        let hueco = &mut datos[en + desde..en + largo];
        let fin = hueco.iter().position(|b| *b == 0).unwrap_or(hueco.len());
        if let Some(nombre) = hueco[..fin].strip_prefix(JUNTO_AL_PROGRAMA) {
            let nueva = [prefijo, nombre].concat();
            hueco.fill(0);
            hueco[..nueva.len()].copy_from_slice(&nueva);
        }
    }
    Ok(datos)
}

fn hacer_cargable(mut datos: Vec<u8>) -> Result<Vec<u8>> {
    if u32_en(&datos, 12)? != TIPO_EJECUTABLE {
        return Err("este mpv no es un ejecutable normal".into());
    }
    let (_, cero, _) = ordenes(&datos)?
        .into_iter()
        .find(|(tipo, en, largo)| {
            *tipo == SEGMENTO_64
                && *largo >= 72
                && datos[en + 8..en + 24].starts_with(b"__PAGEZERO\0")
        })
        .ok_or("este mpv no tiene página cero")?;
    let ocupa = u64::from_le_bytes(datos[cero + 32..cero + 40].try_into()?);
    if ocupa < PAGINA_CERO {
        return Err("la página cero de este mpv es demasiado pequeña".into());
    }
    // Sigue acabando donde empieza el código: así no queda un agujero entre segmentos.
    datos[cero + 24..cero + 32].copy_from_slice(&(ocupa - PAGINA_CERO).to_le_bytes());
    datos[cero + 32..cero + 40].copy_from_slice(&PAGINA_CERO.to_le_bytes());
    datos[12..16].copy_from_slice(&TIPO_CARGABLE.to_le_bytes());
    Ok(datos)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un Mach-O mínimo: página cero y una biblioteca.
    fn macho(biblioteca: &str) -> Vec<u8> {
        let mut d = Vec::new();
        for n in [MAGIA_64, 0, 0, TIPO_EJECUTABLE, 2, 0, 0, 0, SEGMENTO_64, 72] {
            d.extend(n.to_le_bytes());
        }
        d.extend(b"__PAGEZERO\0\0\0\0\0\0");
        d.extend(0_u64.to_le_bytes());
        d.extend(0x1_0000_0000_u64.to_le_bytes());
        d.extend([0; 32]);
        let largo = 24 + biblioteca.len().next_multiple_of(8) + 8;
        d.extend(0xc_u32.to_le_bytes());
        d.extend((largo as u32).to_le_bytes());
        d.extend(24_u32.to_le_bytes());
        d.extend([0; 12]);
        d.extend(biblioteca.as_bytes());
        d.resize(CABECERA + 72 + largo, 0);
        d
    }

    #[test]
    fn las_bibliotecas_se_buscan_junto_a_la_copia() {
        let antes = macho("@executable_path/lib/libass.9.dylib");
        let despues = reubicar(antes.clone(), b"@loader_path/lib/").expect("reubica");
        assert_eq!(antes.len(), despues.len());
        let texto = String::from_utf8_lossy(&despues).into_owned();
        assert!(texto.contains("@loader_path/lib/libass.9.dylib\0"));
        assert!(!texto.contains("@executable_path"));
        let del_sistema = macho("/usr/lib/libSystem.B.dylib");
        assert_eq!(
            reubicar(del_sistema.clone(), b"@loader_path/").expect("no toca"),
            del_sistema
        );
    }

    #[test]
    fn el_ejecutable_pasa_a_ser_cargable() {
        let d = hacer_cargable(macho("/usr/lib/a.dylib")).expect("convierte");
        assert_eq!(u32_en(&d, 12).expect("tipo"), TIPO_CARGABLE);
        let en = CABECERA;
        let donde = u64::from_le_bytes(d[en + 24..en + 32].try_into().expect("8"));
        let ocupa = u64::from_le_bytes(d[en + 32..en + 40].try_into().expect("8"));
        assert_eq!((donde + ocupa, ocupa), (0x1_0000_0000, PAGINA_CERO));
        assert!(hacer_cargable(d).is_err(), "ya no es un ejecutable");
    }

    #[test]
    fn un_archivo_roto_da_error_y_no_un_fallo() {
        let bueno = macho("@executable_path/lib/libass.9.dylib");
        for corte in 0..bueno.len() {
            assert!(reubicar(bueno[..corte].to_vec(), b"@loader_path/").is_err());
        }
        let mut mentiroso = bueno;
        mentiroso[CABECERA + 4..CABECERA + 8].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(ordenes(&mentiroso).is_err());
        assert!(reubicar(b"#!/bin/sh\necho mpv\n".to_vec(), b"@loader_path/").is_err());
    }
}
