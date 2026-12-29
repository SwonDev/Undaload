//! Libros y Podcasts, los de macOS. Lo suyo está en carpetas que macOS guarda: al abrirlas pregunta a la persona, y si
//! dice que no, no se abren.

use std::path::{Path, PathBuf};

use super::base::Copia;
use super::vistos::DESDE_2001;
use super::{
    App, DeUna, Libro, MAXIMO, Oido, PorLibro, Programa, Subrayado, Tinta, limpio, renglon,
};
use crate::Result;

/// La base que empieza así en una carpeta. Nada si la carpeta no está; un fallo, si macOS no deja mirarla.
fn base_en(carpeta: &Path, empieza: &str) -> Result<Option<PathBuf>> {
    let dentro = match std::fs::read_dir(carpeta) {
        Ok(dentro) => dentro,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            return Err(t!("macOS no deja verlo sin tu permiso").into());
        }
        Err(e) => return Err(e.into()),
    };
    let suyas = dentro.flatten().map(|e| e.path()).filter(|r| {
        let nombre = r.file_name().unwrap_or_default().to_string_lossy();
        nombre.starts_with(empieza) && nombre.ends_with(".sqlite")
    });
    Ok(suyas.max())
}

/// Segundos Unix de una fecha de macOS.
fn cuando(fecha: Option<f64>) -> i64 {
    fecha
        .filter(|f| *f > 0.0)
        .map_or(0, |f| f as i64 + DESDE_2001)
}

pub(super) fn libros(casa: &Path) -> Result<DeUna> {
    let suya = casa.join("Library/Containers/com.apple.iBooksX/Data/Documents");
    let mut sale = DeUna::nueva(App::Libros);
    let Some(biblioteca) = base_en(&suya.join("BKLibrary"), "BKLibrary")? else {
        return Ok(sale);
    };
    let mut hay = PorLibro::default();
    let base = Copia::de(&biblioteca)?;
    let mut consulta = base.db.prepare(
        "SELECT ZASSETID, ZTITLE, ZAUTHOR, ZREADINGPROGRESS
         FROM ZBKLIBRARYASSET WHERE ZASSETID IS NOT NULL LIMIT ?1",
    )?;
    let filas = consulta.query_map([MAXIMO as i64], |f| {
        Ok((
            f.get::<_, String>(0)?,
            f.get::<_, Option<String>>(1)?.unwrap_or_default(),
            f.get::<_, Option<String>>(2)?.unwrap_or_default(),
            f.get::<_, Option<f64>>(3)?,
        ))
    })?;
    for fila in filas {
        let (id, titulo, autor, parte) = fila?;
        hay.de(&id, || Libro {
            titulo: renglon(&titulo),
            autor: renglon(&autor),
            parte: parte.filter(|p| *p > 0.0).map(|p| p as f32),
            ..Libro::default()
        });
    }
    if let Some(notas) = base_en(&suya.join("AEAnnotation"), "AEAnnotation")? {
        let base = Copia::de(&notas)?;
        // El marcador de por dónde se va también está ahí, sin nada seleccionado.
        let mut consulta = base.db.prepare(
            "SELECT ZANNOTATIONASSETID, ZANNOTATIONSELECTEDTEXT, ZANNOTATIONNOTE, ZANNOTATIONSTYLE,
                    ZANNOTATIONCREATIONDATE
             FROM ZAEANNOTATION
             WHERE COALESCE(ZANNOTATIONDELETED, 0) = 0 AND ZANNOTATIONASSETID IS NOT NULL
               AND TRIM(COALESCE(ZANNOTATIONSELECTEDTEXT, '')) <> ''
             ORDER BY ZANNOTATIONASSETID, ZPLLOCATIONRANGESTART, Z_PK LIMIT ?1",
        )?;
        let filas = consulta.query_map([MAXIMO as i64], |f| {
            Ok((
                f.get::<_, String>(0)?,
                f.get::<_, String>(1)?,
                f.get::<_, Option<String>>(2)?.unwrap_or_default(),
                f.get::<_, Option<i64>>(3)?,
                f.get::<_, Option<f64>>(4)?,
            ))
        })?;
        for fila in filas {
            let (id, dice, nota, color, fecha) = fila?;
            // Uno que ya no está en Libros no dice cómo se llama: no se podría poner en ninguno.
            hay.de(&id, Libro::default).subrayados.push(Subrayado {
                dice: limpio(&dice),
                nota: limpio(&nota),
                tinta: match color {
                    Some(1) => Tinta::Verde,
                    Some(2) => Tinta::Azul,
                    Some(4) => Tinta::Rojo,
                    Some(5) => Tinta::Morado,
                    _ => Tinta::Amarillo,
                },
                cuando: cuando(fecha),
            });
        }
    }
    sale.libros = hay.acabar();
    Ok(sale)
}

pub(super) fn podcasts(casa: &Path) -> Result<DeUna> {
    let suya = casa.join("Library/Group Containers/243LU875E5.groups.com.apple.podcasts/Documents");
    let mut sale = DeUna::nueva(App::Podcasts);
    let Some(ruta) = base_en(&suya, "MTLibrary")? else {
        return Ok(sale);
    };
    let base = Copia::de(&ruta)?;
    let columnas = base.columnas("ZMTPODCAST")?;
    // Las de antes no las tienen: si un programa se muda, la buena es la nueva; y de los que Podcasts sigue sin que se
    // lo hayan pedido no hay nada que traer.
    let canal = if columnas.contains("ZUPDATEDFEEDURL") {
        "COALESCE(ZUPDATEDFEEDURL, ZFEEDURL)"
    } else {
        "ZFEEDURL"
    };
    let pedido = if columnas.contains("ZISIMPLICITLYFOLLOWED") {
        "AND COALESCE(ZISIMPLICITLYFOLLOWED, 0) = 0"
    } else {
        ""
    };
    let mut consulta = base.db.prepare(&format!(
        "SELECT ZTITLE, ZAUTHOR, {canal}, ZIMAGEURL FROM ZMTPODCAST
         WHERE ZSUBSCRIBED = 1 {pedido} ORDER BY ZTITLE COLLATE NOCASE LIMIT ?1"
    ))?;
    let filas = consulta.query_map([MAXIMO as i64], |f| {
        Ok((
            f.get::<_, Option<String>>(0)?.unwrap_or_default(),
            f.get::<_, Option<String>>(1)?,
            f.get::<_, Option<String>>(2)?.unwrap_or_default(),
            f.get::<_, Option<String>>(3)?,
        ))
    })?;
    for fila in filas {
        let (titulo, autor, canal, imagen) = fila?;
        sale.programas
            .extend(programa(&titulo, autor.as_deref(), &canal, imagen));
    }
    let mut consulta = base.db.prepare(
        "SELECT ZTITLE, ZENCLOSUREURL, ZPLAYHEAD, ZDURATION, ZLASTDATEPLAYED FROM ZMTEPISODE
         WHERE ZPLAYSTATE = 1 AND ZPLAYHEAD > 0 AND ZENCLOSUREURL IS NOT NULL
         ORDER BY ZLASTDATEPLAYED DESC LIMIT ?1",
    )?;
    let filas = consulta.query_map([MAXIMO as i64], |f| {
        Ok(Oido {
            titulo: renglon(&f.get::<_, Option<String>>(0)?.unwrap_or_default()),
            url: f.get(1)?,
            segundo: f.get(2)?,
            duracion: f.get::<_, Option<f64>>(3)?.filter(|d| *d > 0.0),
            cuando: cuando(f.get(4)?),
        })
    })?;
    for fila in filas {
        let oido = fila?;
        if undaload_sources::net::client::es_url_http(&oido.url) && !oido.titulo.is_empty() {
            sale.oidos.push(oido);
        }
    }
    Ok(sale)
}

/// Un programa, si su canal es una dirección de Internet.
pub(super) fn programa(
    titulo: &str,
    autor: Option<&str>,
    canal: &str,
    imagen: Option<String>,
) -> Option<Programa> {
    use undaload_sources::net::client::es_url_http;
    let canal = canal.trim();
    let titulo = renglon(titulo);
    es_url_http(canal).then(|| Programa {
        titulo: if titulo.is_empty() {
            canal.to_owned()
        } else {
            titulo
        },
        autor: autor.map(renglon).filter(|a| !a.is_empty()),
        imagen: imagen.filter(|i| es_url_http(i)),
        canal: canal.to_owned(),
    })
}
