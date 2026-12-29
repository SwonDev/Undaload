//! Los lectores de tinta que se conectan con un cable y salen como un disco: los Kobo y los Kindle de antes de 2024.
//! Los Kindle posteriores no se montan (usan MTP) y macOS no los enseña: con esos solo puede la app de Amazon.
//!
//! A cada uno se le da el libro en algo que abra. Un EPUB copiado por cable no lo abre ningún Kindle.

use std::ffi::{CStr, OsStr};
use std::fs::File;
use std::io::Write as _;
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};

use crate::Result;
use crate::libros;
use crate::salud::{self, CausaFallo};
use crate::taller::{Envase, Lanzador};

/// De quién es.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Marca {
    Kindle,
    Kobo,
}

impl Marca {
    #[must_use]
    pub fn nombre(self) -> &'static str {
        match self {
            Self::Kindle => "Kindle",
            Self::Kobo => "Kobo",
        }
    }
}

/// Uno conectado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Aparato {
    pub marca: Marca,
    /// Dónde se ha montado.
    pub raiz: PathBuf,
}

/// Cómo se le da un libro.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Como {
    /// Tal cual: lo abre.
    Tal,
    /// En otro formato.
    Pasado(Envase),
}

/// Lo que ha quedado en él.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dado {
    Copiado(PathBuf),
    /// Ya lo tenía, igual.
    YaEstaba,
}

/// Los conectados ahora. Solo mira en los discos de este Mac con formato de memoria USB: preguntar a uno de red que no
/// contesta dejaría esperando.
#[must_use]
pub fn conectados() -> Vec<Aparato> {
    montados().iter().filter_map(|r| reconocer(r)).collect()
}

fn montados() -> Vec<PathBuf> {
    // SAFETY: con la lista nula solo cuenta.
    let cuantos = unsafe { libc::getfsstat(std::ptr::null_mut(), 0, libc::MNT_NOWAIT) };
    let Ok(cuantos) = usize::try_from(cuantos) else {
        return Vec::new();
    };
    // SAFETY: `statfs` son números y texto: a ceros vale.
    let mut hay: Vec<libc::statfs> = vec![unsafe { std::mem::zeroed() }; cuantos + 4];
    let ocupan = std::mem::size_of_val(&hay[..]) as libc::c_int;
    // SAFETY: la lista mide lo que se dice, y el sistema devuelve cuántos ha escrito.
    let escritos = unsafe { libc::getfsstat(hay.as_mut_ptr(), ocupan, libc::MNT_NOWAIT) };
    hay.truncate(usize::try_from(escritos).unwrap_or(0));
    hay.iter()
        .filter(|f| f.f_flags & libc::MNT_LOCAL as u32 != 0)
        .filter(|f| matches!(texto(&f.f_fstypename), b"msdos" | b"exfat"))
        .map(|f| PathBuf::from(OsStr::from_bytes(texto(&f.f_mntonname))))
        .collect()
}

/// Lo escrito en un hueco de tamaño fijo, hasta su cero.
fn texto(hueco: &[libc::c_char]) -> &[u8] {
    if !hueco.contains(&0) {
        return &[];
    }
    // SAFETY: hay un cero dentro del hueco.
    unsafe { CStr::from_ptr(hueco.as_ptr()) }.to_bytes()
}

/// Qué lector es, por las carpetas que trae de fábrica.
#[must_use]
pub fn reconocer(raiz: &Path) -> Option<Aparato> {
    let hay = |nombre: &str| {
        raiz.join(nombre)
            .symlink_metadata()
            .is_ok_and(|m| m.is_dir())
    };
    let marca = if hay(".kobo") {
        Marca::Kobo
    } else if hay("documents") && hay("system") {
        Marca::Kindle
    } else {
        return None;
    };
    Some(Aparato {
        marca,
        raiz: raiz.to_owned(),
    })
}

/// Cómo hay que darle ese archivo. Nada si no es un libro que se pueda leer en él.
#[must_use]
pub fn como(marca: Marca, ruta: &Path) -> Option<Como> {
    let suya = libros::extension(ruta);
    Some(match (marca, suya.as_str()) {
        (_, "pdf" | "txt")
        | (Marca::Kindle, "mobi" | "prc" | "azw" | "azw3" | "kfx")
        | (Marca::Kobo, "kepub.epub" | "cbz" | "cbr") => Como::Tal,
        (Marca::Kindle, "epub" | "kepub.epub" | "fb2" | "fbz") => Como::Pasado(Envase::Mobi),
        (Marca::Kobo, "epub" | "mobi" | "prc" | "azw" | "azw3" | "fb2" | "fbz") => {
            Como::Pasado(Envase::Kepub)
        }
        _ => return None,
    })
}

/// Le copia un libro, que en él se llamará `titulo`. Aparece cuando está entero y no pisa nada.
///
/// # Errors
/// Si se ha desconectado, no cabe o el libro no se puede pasar a lo que abre.
pub async fn dar(aparato: &Aparato, ruta: &Path, titulo: &str, lanzador: Lanzador) -> Result<Dado> {
    let como = como(aparato.marca, ruta).ok_or("no es un libro que se lea en él")?;
    if reconocer(&aparato.raiz).as_ref() != Some(aparato) {
        return Err(format!("el {} ya no está conectado", aparato.marca.nombre()).into());
    }
    let carpeta = match aparato.marca {
        Marca::Kindle => aparato.raiz.join("documents"),
        Marca::Kobo => aparato.raiz.clone(),
    };
    let extension = match como {
        Como::Tal => libros::extension(ruta),
        Como::Pasado(en) => en.extension().to_owned(),
    };
    let trabajo = DePaso::nuevo(&carpeta)?;
    let nuevo = File::create_new(&trabajo.0)?;
    match como {
        Como::Pasado(en) => libros::escribir_en(ruta, en, lanzador, nuevo).await?,
        Como::Tal => {
            let (de, donde) = (crate::dentro::abrir_suelto(ruta)?, carpeta.clone());
            tokio::task::spawn_blocking(move || copiar(de, nuevo, &donde)).await??;
        }
    }
    // Una barra es parte del título, y no una carpeta.
    let base = crate::directa::sanear_nombre(&titulo.replace(['/', '\\'], " "));
    let mide = trabajo.0.metadata()?.len();
    for n in 1..1000 {
        let suyo = if n == 1 {
            format!("{base}.{extension}")
        } else {
            format!("{base} {n}.{extension}")
        };
        let final_ = carpeta.join(&suyo);
        if let Ok(ya) = final_.symlink_metadata() {
            if ya.is_file() && ya.len() == mide {
                return Ok(Dado::YaEstaba);
            }
            continue;
        }
        let puesto = crate::biblioteca::mover_a_libre(&trabajo.0, &carpeta, &suyo)?;
        sin_sombra(&puesto);
        return Ok(Dado::Copiado(puesto));
    }
    Err("ya hay demasiados que se llaman así".into())
}

fn copiar(mut de: File, mut a: File, carpeta: &Path) -> Result<()> {
    let mide = de.metadata()?.len();
    if salud::espacio_libre_bytes(carpeta).is_some_and(|libre| libre < mide) {
        return Err(CausaFallo::DiscoLleno.mensaje_puntual(Some(mide)).into());
    }
    std::io::copy(&mut de, &mut a)
        .and_then(|_| a.flush())
        .and_then(|()| a.sync_all())
        .map_err(|e| crate::fallos::causa(&e).into())
}

/// El archivo en el que se prepara, que se va con lo que quede.
struct DePaso(PathBuf);

impl DePaso {
    fn nuevo(carpeta: &Path) -> Result<Self> {
        Ok(Self(crate::de_paso::sitio(carpeta, "libro", "")?))
    }
}

impl Drop for DePaso {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        sin_sombra(&self.0);
    }
}

/// En estos discos macOS guarda aparte, en «._nombre», lo que el formato no sabe guardar; el lector lo enseñaría como
/// otro libro, roto. Es de un archivo que se acaba de crear: no puede ser de nadie más.
fn sin_sombra(ruta: &Path) {
    if let Some(nombre) = ruta.file_name() {
        let mut suya = std::ffi::OsString::from("._");
        suya.push(nombre);
        let _ = std::fs::remove_file(ruta.with_file_name(suya));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Banco(PathBuf);

    impl Banco {
        fn nuevo(que: &str) -> Self {
            let base =
                std::env::temp_dir().join(format!("undaload-tinta-{que}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&base);
            for d in [
                "Kindle/documents",
                "Kindle/system",
                "KOBOeReader/.kobo",
                "Fotos/DCIM",
            ] {
                std::fs::create_dir_all(base.join(d)).unwrap();
            }
            Self(base)
        }

        fn aparato(&self, cual: &str) -> Option<Aparato> {
            reconocer(&self.0.join(cual))
        }
    }

    impl Drop for Banco {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn nadie() -> Lanzador {
        Lanzador {
            programa: "/usr/bin/false".into(),
        }
    }

    #[test]
    fn se_reconocen_por_lo_que_traen_y_una_memoria_cualquiera_no_lo_es() {
        let b = Banco::nuevo("mirar");
        let marca = |cual| b.aparato(cual).map(|a| a.marca);
        assert_eq!(marca("Kindle"), Some(Marca::Kindle));
        assert_eq!(marca("KOBOeReader"), Some(Marca::Kobo));
        assert_eq!((marca("Fotos"), marca("No está")), (None, None));
        // Lo de verdad no se puede saber aquí, pero preguntarlo no falla.
        assert!(conectados().iter().all(|a| a.raiz.is_absolute()));
    }

    #[test]
    fn a_cada_uno_lo_que_abre() {
        let de = |m, r: &str| como(m, Path::new(r));
        assert_eq!(
            de(Marca::Kindle, "a.epub"),
            Some(Como::Pasado(Envase::Mobi))
        );
        assert_eq!(de(Marca::Kindle, "a.AZW3"), Some(Como::Tal));
        assert_eq!(de(Marca::Kobo, "a.epub"), Some(Como::Pasado(Envase::Kepub)));
        assert_eq!(de(Marca::Kobo, "a.kepub.epub"), Some(Como::Tal));
        assert_eq!(de(Marca::Kobo, "a.azw3"), Some(Como::Pasado(Envase::Kepub)));
        assert_eq!(de(Marca::Kindle, "a.pdf"), Some(Como::Tal));
        assert_eq!(de(Marca::Kindle, "a.mkv"), None);
    }

    #[tokio::test]
    async fn llega_entero_una_vez_y_no_pisa_a_otro() {
        let b = Banco::nuevo("dar");
        let kindle = b.aparato("Kindle").unwrap();
        let libro = b.0.join("pg2000.azw3");
        std::fs::write(&libro, "el libro").unwrap();
        let dar = || dar(&kindle, &libro, "El faro: ¿qué? ", nadie());
        let suyo = kindle.raiz.join("documents/El faro ¿qué.azw3");
        assert_eq!(dar().await.unwrap(), Dado::Copiado(suyo.clone()));
        assert_eq!(std::fs::read(&suyo).unwrap(), b"el libro");
        assert_eq!(dar().await.unwrap(), Dado::YaEstaba);
        // Otra edición, que se llama igual.
        std::fs::write(&suyo, "otro que ya estaba").unwrap();
        let otro = kindle.raiz.join("documents/El faro ¿qué 2.azw3");
        assert_eq!(dar().await.unwrap(), Dado::Copiado(otro));
        assert_eq!(std::fs::read(&suyo).unwrap(), b"otro que ya estaba");
        let quedan = std::fs::read_dir(kindle.raiz.join("documents")).unwrap();
        assert_eq!(quedan.count(), 2, "ni restos ni sombras");
    }

    #[tokio::test]
    async fn si_no_se_puede_pasar_o_se_desconecta_se_dice_y_no_queda_nada() {
        let b = Banco::nuevo("mal");
        let kobo = b.aparato("KOBOeReader").unwrap();
        let libro = b.0.join("faro.epub");
        std::fs::write(&libro, "roto").unwrap();
        assert!(dar(&kobo, &libro, "Faro", nadie()).await.is_err());
        assert_eq!(std::fs::read_dir(&kobo.raiz).unwrap().count(), 1);
        std::fs::remove_dir_all(&kobo.raiz).unwrap();
        let e = dar(&kobo, &libro, "Faro", nadie()).await.unwrap_err();
        assert_eq!(e.to_string(), "el Kobo ya no está conectado");
    }
}
