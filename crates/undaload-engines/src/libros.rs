//! Pasar un libro a otro formato. Lo lee y lo escribe el taller, encerrado; aquí se prepara el sitio y se pone en él
//! cuando está entero. El original no se toca.

use std::fs::File;
use std::path::{Path, PathBuf};

use crate::Result;
use crate::convertir::Trabajo;
use crate::salud::{self, CausaFallo, ESPACIO_MINIMO_BYTES};
use crate::taller::{self, Cancelador, Envase, Fallo, Lanzador, Limites, Taller};

/// Lo que se sabe pasar a EPUB.
const A_EPUB: [&str; 10] = [
    "pdf", "mobi", "prc", "azw", "azw3", "fb2", "fbz", "djvu", "htmlz", "txtz",
];

/// La extensión en minúsculas; de un KEPUB, «kepub.epub».
pub(crate) fn extension(ruta: &Path) -> String {
    let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
    let nombre = nombre.to_lowercase();
    if nombre.ends_with(".kepub.epub") {
        return "kepub.epub".to_owned();
    }
    crate::ordenar::extension(ruta)
}

/// ¿Se puede pasar a EPUB? Lo que ya lo es, no.
#[must_use]
pub fn se_pasa_a_epub(ruta: &Path) -> bool {
    A_EPUB.contains(&extension(ruta).as_str())
}

/// Deja en `donde` el mismo libro en otro formato, y dice con qué nombre. Si se suelta a medias, no queda nada.
///
/// # Errors
/// Si no es un libro que se lea aquí, tiene DRM, no trae texto o no cabe.
pub async fn pasar(ruta: &Path, donde: &Path, en: Envase, lanzador: Lanzador) -> Result<PathBuf> {
    let trabajo = Trabajo::nuevo(donde)?;
    let nombre = ruta.file_stem().unwrap_or_default().to_string_lossy();
    let hecho = trabajo.0.join("libro");
    escribir_en(ruta, en, lanzador, File::create_new(&hecho)?).await?;
    let nombre = format!("{nombre}.{}", en.extension());
    Ok(crate::biblioteca::mover_a_libre(&hecho, donde, &nombre)?)
}

/// Deja de hacerlo si quien lo pidió se va.
struct AlSoltar(Cancelador);

impl Drop for AlSoltar {
    fn drop(&mut self) {
        self.0.cancelar();
    }
}

/// Escribe el libro en `destino`, recién creado y vacío.
pub(crate) async fn escribir_en(
    ruta: &Path,
    en: Envase,
    lanzador: Lanzador,
    destino: File,
) -> Result<()> {
    let nombre = ruta
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let de_paginas = matches!(extension(ruta).as_str(), "pdf" | "djvu");
    if let Some(libre) = salud::espacio_libre_bytes(ruta)
        && libre < ESPACIO_MINIMO_BYTES
    {
        return Err(CausaFallo::DiscoLleno.mensaje_puntual(None).into());
    }
    let ruta = ruta.to_owned();
    let doc = tokio::task::spawn_blocking(move || {
        taller::abrir(&Taller::nuevo(lanzador, Limites::default()), &ruta)
            .map_err(crate::fallos::en_frase)
    })
    .await??;
    let espera = doc.pasar_libro(&nombre, en, destino);
    let _corta = AlSoltar(espera.cancelador());
    let hecho = tokio::task::spawn_blocking(move || espera.esperar()).await?;
    match hecho {
        Ok(_) => Ok(()),
        // Un escaneo se lee mirándolo: no hay letras que recolocar.
        Err(Fallo::Vacio) if de_paginas => {
            Err("sus páginas son fotos: no trae texto que pasar a un libro".into())
        }
        Err(e) => Err(e.to_string().into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_ofrece_lo_que_se_sabe_pasar_y_no_lo_que_ya_es() {
        for si in ["a.PDF", "a.mobi", "a.azw3", "a.b.fb2"] {
            assert!(se_pasa_a_epub(Path::new(si)), "{si}");
        }
        for no in ["a.epub", "a.kepub.epub", "a.txt", "a.cbz", "pdf"] {
            assert!(!se_pasa_a_epub(Path::new(no)), "{no}");
        }
        assert_eq!(extension(Path::new("/x/El Faro.KEPUB.epub")), "kepub.epub");
    }

    #[tokio::test]
    async fn si_no_sale_no_queda_nada() {
        let base = std::env::temp_dir().join(format!("undaload-libros-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        let ruta = base.join("faro.mobi");
        std::fs::write(&ruta, "no es un libro").unwrap();
        let nada = Lanzador {
            programa: "/usr/bin/false".into(),
        };
        assert!(pasar(&ruta, &base, Envase::Epub, nada).await.is_err());
        assert_eq!(std::fs::read_dir(&base).unwrap().count(), 1);
        std::fs::remove_dir_all(&base).unwrap();
    }
}
