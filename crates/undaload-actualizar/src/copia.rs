//! Copia de la base y los ajustes, hecha antes de que una versión nueva los toque.
//!
//! En APFS copiar un archivo no ocupa sitio ni tiempo: comparte los bloques hasta que uno de los dos
//! cambia.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::Datos;

/// Lo que hay en la copia. Se escribe lo último: sin él, la copia está a medias y no vale.
const LISTA: &str = "lista.json";
/// Al volver interesa saber qué pasó: este no vuelve atrás.
const DIARIO: &str = "diario.txt";
/// Lo que SQLite deja junto a la base. Con otra base delante, la estropearían.
const DE_LA_BASE: [&str; 3] = ["-journal", "-wal", "-shm"];

#[derive(Serialize, Deserialize)]
struct Lista {
    archivos: Vec<PathBuf>,
    /// La versión que se estrenaba al hacerla. Las copias de antes no lo dicen.
    #[serde(default)]
    para: Option<String>,
}

/// Guarda en `copia` lo que diga `datos`. Con una copia entera ya hecha no la toca: es la buena, y lo
/// de ahora ya puede haberlo cambiado la versión nueva. `para` es la que se estrena.
///
/// # Errors
/// Si algo no se puede copiar; no queda nada a medias.
pub(crate) fn guardar(datos: &Datos, copia: &Path, para: &str) -> io::Result<()> {
    if leer(copia).is_some() {
        return Ok(());
    }
    borrar(copia)?;
    let hacer = || {
        fs::create_dir_all(copia)?;
        let archivos = enumerar(datos)?;
        for archivo in &archivos {
            copiar(
                &datos.carpeta.join(archivo),
                &copia.join("datos").join(archivo),
            )?;
        }
        let lista = Lista {
            archivos,
            para: Some(para.to_owned()),
        };
        escribir_entero(&copia.join(LISTA), &serde_json::to_vec(&lista)?)
    };
    hacer().inspect_err(|_| {
        let _ = borrar(copia);
    })
}

/// Qué versión se estrenaba al hacer la copia, si la hay entera y lo dice.
pub(crate) fn para(copia: &Path) -> Option<String> {
    leer(copia)?.para
}

/// Devuelve a su sitio lo copiado. Se puede repetir: si se corta la luz a mitad, se vuelve a empezar.
/// Lo que no estaba en la copia se queda.
///
/// # Errors
/// Si algo no se puede escribir.
pub(crate) fn reponer(datos: &Datos, copia: &Path) -> io::Result<bool> {
    let Some(lista) = leer(copia) else {
        return Ok(false);
    };
    for resto in DE_LA_BASE {
        let resto = PathBuf::from(format!("{}{resto}", datos.base));
        if !lista.archivos.contains(&resto) {
            quitar(&datos.carpeta.join(resto))?;
        }
    }
    for archivo in &lista.archivos {
        let destino = datos.carpeta.join(archivo);
        let mut nombre = destino.file_name().unwrap_or_default().to_owned();
        nombre.push(".repuesto");
        let provisional = destino.with_file_name(nombre);
        copiar(&copia.join("datos").join(archivo), &provisional)?;
        fs::rename(provisional, destino)?;
    }
    // Una sola vez: en macOS vacía la memoria del disco entero, y con miles de torrents se notaría.
    fs::File::open(copia.join(LISTA))?.sync_all()?;
    Ok(true)
}

/// Se asegura de que todo lo de `carpeta` está escrito de verdad en el disco.
pub(crate) fn al_disco(carpeta: &Path) -> io::Result<()> {
    for entrada in fs::read_dir(carpeta)? {
        let entrada = entrada?;
        let tipo = entrada.file_type()?;
        if tipo.is_dir() {
            al_disco(&entrada.path())?;
        } else if tipo.is_file() {
            fs::File::open(entrada.path())?.sync_all()?;
        }
    }
    fs::File::open(carpeta)?.sync_all()
}

/// Borra la copia, si la hay.
pub(crate) fn borrar(copia: &Path) -> io::Result<()> {
    match fs::remove_dir_all(copia) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn leer(copia: &Path) -> Option<Lista> {
    let lista: Lista = serde_json::from_slice(&fs::read(copia.join(LISTA)).ok()?).ok()?;
    // La escribe la propia app, pero de aquí salen rutas en las que se va a escribir.
    let dentro = |ruta: &PathBuf| {
        ruta.components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
    };
    lista.archivos.iter().all(dentro).then_some(lista)
}

fn enumerar(datos: &Datos) -> io::Result<Vec<PathBuf>> {
    let mut archivos = Vec::new();
    let entradas = match fs::read_dir(&datos.carpeta) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(archivos),
        entradas => entradas?,
    };
    for entrada in entradas {
        let entrada = entrada?;
        let nombre = PathBuf::from(entrada.file_name());
        if entrada.file_type()?.is_file() && nombre != Path::new(DIARIO) {
            archivos.push(nombre);
        }
    }
    for carpeta in &datos.con_estado {
        recorrer(&datos.carpeta, Path::new(carpeta), &mut archivos)?;
    }
    Ok(archivos)
}

fn recorrer(raiz: &Path, carpeta: &Path, archivos: &mut Vec<PathBuf>) -> io::Result<()> {
    let entradas = match fs::read_dir(raiz.join(carpeta)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        entradas => entradas?,
    };
    for entrada in entradas {
        let entrada = entrada?;
        let ruta = carpeta.join(entrada.file_name());
        let tipo = entrada.file_type()?;
        if tipo.is_dir() {
            recorrer(raiz, &ruta, archivos)?;
        } else if tipo.is_file() {
            archivos.push(ruta);
        }
    }
    Ok(())
}

fn copiar(de: &Path, a: &Path) -> io::Result<()> {
    if let Some(padre) = a.parent() {
        fs::create_dir_all(padre)?;
    }
    quitar(a)?;
    fs::copy(de, a).map(drop)
}

fn quitar(archivo: &Path) -> io::Result<()> {
    match fs::remove_file(archivo) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Escribe `archivo` de una vez: o está el de antes o el nuevo, nunca medio.
pub(crate) fn escribir_entero(archivo: &Path, contenido: &[u8]) -> io::Result<()> {
    use io::Write;
    let provisional = archivo.with_extension(format!("{}.nuevo", std::process::id()));
    let escribir = || {
        let mut f = fs::File::create(&provisional)?;
        f.write_all(contenido)?;
        f.sync_all()?;
        fs::rename(&provisional, archivo)
    };
    escribir().inspect_err(|_| {
        let _ = fs::remove_file(&provisional);
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::pruebas::temporal;

    fn datos(raiz: &Path) -> Datos {
        Datos {
            carpeta: raiz.join("datos"),
            base: "undaload.db".to_owned(),
            con_estado: vec!["sesion".to_owned()],
        }
    }

    #[test]
    fn vuelve_todo_a_como_estaba_y_lo_ajeno_no_se_toca() {
        let t = temporal("copia");
        let (d, copia) = (datos(&t), t.join("copia"));
        let en = |n: &str| d.carpeta.join(n);
        fs::create_dir_all(en("sesion")).expect("carpetas");
        fs::create_dir_all(en("modelos")).expect("carpetas");
        for (n, v) in [
            ("undaload.db", "base 1"),
            ("ajustes.json", "{1}"),
            ("sesion/a.bitv", "bits 1"),
            ("modelos/grande", "pesa"),
            ("diario.txt", "ayer"),
        ] {
            fs::write(en(n), v).expect("dato");
        }
        guardar(&d, &copia, "0.2.0").expect("copia");
        assert!(!copia.join("datos/modelos").exists());
        // La versión nueva lo cambia todo y deja algo suyo.
        fs::write(en("undaload.db"), "base 2").expect("dato");
        fs::write(en("undaload.db-wal"), "cambios de la 2").expect("dato");
        fs::write(en("sesion/a.bitv"), "bits 2").expect("dato");
        fs::write(en("nuevo.json"), "de la 2").expect("dato");
        fs::write(en("diario.txt"), "hoy").expect("dato");
        fs::remove_file(en("ajustes.json")).expect("dato");
        // Repetirla después no puede cambiar lo que se guardó.
        guardar(&d, &copia, "0.2.0").expect("repetida");
        for _ in 0..2 {
            assert!(reponer(&d, &copia).expect("reponer"));
            let leer = |n: &str| fs::read_to_string(en(n)).unwrap_or_default();
            assert_eq!(leer("undaload.db"), "base 1");
            assert!(!en("undaload.db-wal").exists());
            assert_eq!(leer("sesion/a.bitv"), "bits 1");
            assert_eq!(leer("ajustes.json"), "{1}");
            assert_eq!(leer("nuevo.json"), "de la 2");
            assert_eq!(leer("diario.txt"), "hoy");
        }
        let _ = fs::remove_dir_all(t);
    }

    /// Va antes del primer fotograma.
    #[test]
    fn con_miles_de_torrents_no_se_nota() {
        let t = temporal("muchos");
        let (d, copia) = (datos(&t), t.join("copia"));
        fs::create_dir_all(d.carpeta.join("sesion")).expect("carpeta");
        for i in 0..2_000 {
            fs::write(
                d.carpeta.join(format!("sesion/{i}.torrent")),
                vec![7; 20_000],
            )
            .expect("dato");
        }
        let desde = std::time::Instant::now();
        guardar(&d, &copia, "0.2.0").expect("copia");
        let guardada = desde.elapsed();
        assert!(reponer(&d, &copia).expect("reponer"));
        println!(
            "guardar {guardada:?}, reponer {:?}",
            desde.elapsed() - guardada
        );
        assert!(guardada.as_secs() < 5, "{guardada:?}");
        let _ = fs::remove_dir_all(t);
    }

    #[test]
    fn una_copia_a_medias_o_con_rutas_de_fuera_no_vale() {
        let t = temporal("a-medias");
        let (d, copia) = (datos(&t), t.join("copia"));
        fs::create_dir_all(&d.carpeta).expect("carpeta");
        fs::create_dir_all(copia.join("datos")).expect("carpeta");
        fs::write(copia.join("datos/undaload.db"), "a medias").expect("dato");
        assert!(!reponer(&d, &copia).expect("sin lista"));
        for ruta in ["../fuera", "/etc/hosts"] {
            let lista = format!(r#"{{"archivos":["{ruta}"]}}"#);
            fs::write(copia.join(LISTA), lista).expect("lista");
            assert!(!reponer(&d, &copia).expect("lista mala"), "{ruta}");
        }
        fs::write(d.carpeta.join("undaload.db"), "buena").expect("dato");
        guardar(&d, &copia, "0.2.0").expect("se rehace");
        let guardada = fs::read_to_string(copia.join("datos/undaload.db"));
        assert_eq!(guardada.ok().as_deref(), Some("buena"));
        let _ = fs::remove_dir_all(t);
    }
}
