//! De quién es cada resultado y qué permite, venga de la fuente que venga, y su recibo de descarga.

use undaload_engines::recibo::Recibo;
use undaload_sources::juego::Permiso;
use undaload_sources::procedencia::{Procedencia, Uso, uso};
use undaload_sources::secreto::sin_clave;

use crate::errores::Sujeto;
use crate::runtime::Evento;
use crate::state::{Resultado, State};

/// Lo que consta de un resultado. Los proyectos de código, las publicaciones de las plataformas y los
/// juegos ya traen su autor o su permiso en su ficha: aquí se leen con los mismos nombres.
#[must_use]
pub fn de(r: &Resultado) -> Procedencia {
    let mut p = r.hit.procedencia.clone();
    if p.autor.is_none() {
        p.autor = r
            .proyecto
            .as_ref()
            .map(|p| p.autor.clone())
            .or_else(|| r.hit.video.as_ref().and_then(|v| v.autor.clone()))
            .filter(|a| !a.is_empty());
    }
    if p.licencia.is_none() {
        p.licencia = r
            .proyecto
            .as_ref()
            .and_then(|p| p.licencia.clone())
            .or_else(|| match &r.juego.as_ref()?.permiso {
                Permiso::Dado(cual) => Some(cual.clone()),
                _ => None,
            });
    }
    p
}

/// Qué deja hacer. Un juego con permiso dicho con palabras («cedido por sus autores») lo tiene aunque
/// no sea el nombre de una licencia.
#[must_use]
pub fn permiso(r: &Resultado) -> Uso {
    let leido = uso(de(r).licencia.as_deref());
    let cedido = r
        .juego
        .as_ref()
        .is_some_and(|j| matches!(j.permiso, Permiso::Dado(_)));
    if leido == Uso::Otra && cedido {
        Uso::Libre
    } else {
        leido
    }
}

/// Convierte identificadores SPDX y textos técnicos en una etiqueta legible en español.
#[must_use]
pub fn licencia_legible(licencia: &str) -> String {
    let limpia = licencia.trim();
    match limpia.to_ascii_lowercase().as_str() {
        "cc0-1.0" | "cc0" | "public domain" | "public-domain" => t!("Dominio público").to_owned(),
        // Con estas palabras lo dice la ficha de cada libro de Gutenberg.
        "public domain in the usa." => t!("Dominio público en Estados Unidos").to_owned(),
        "copyrighted. read the copyright notice inside this book for details." => {
            t!("Con derechos de autor; sus condiciones van dentro del libro").to_owned()
        }
        "licenseref-all-rights-reserved" | "all-rights-reserved" | "all rights reserved" => {
            t!("Todos los derechos reservados").to_owned()
        }
        "gpl-3.0-only" | "gpl-3.0" => t!("GPL 3 (libre)").to_owned(),
        "gpl-3.0-or-later" => t!("GPL 3 o posterior (libre)").to_owned(),
        "gpl-2.0-only" | "gpl-2.0" => t!("GPL 2 (libre)").to_owned(),
        "gpl-2.0-or-later" => t!("GPL 2 o posterior (libre)").to_owned(),
        "agpl-3.0-only" | "agpl-3.0" => t!("AGPL 3 (libre)").to_owned(),
        "agpl-3.0-or-later" => t!("AGPL 3 o posterior (libre)").to_owned(),
        "lgpl-3.0-only" | "lgpl-3.0" => t!("LGPL 3 (libre)").to_owned(),
        "lgpl-2.1-only" | "lgpl-2.1" => t!("LGPL 2.1 (libre)").to_owned(),
        "apache-2.0" => t!("Apache 2.0 (libre)").to_owned(),
        "mit" => t!("MIT (libre)").to_owned(),
        "bsd-2-clause" | "bsd-3-clause" => t!("BSD (libre)").to_owned(),
        "mpl-2.0" => t!("MPL 2.0 (libre)").to_owned(),
        _ => limpia.to_owned(),
    }
}

/// Lo que se dice del permiso: con palabras propias si no es una licencia con nombre.
#[must_use]
pub fn frase(r: &Resultado) -> &'static str {
    match &r.juego {
        Some(j)
            if matches!(j.permiso, Permiso::Dado(_))
                && uso(de(r).licencia.as_deref()) == Uso::Otra =>
        {
            t!("Cedido por sus autores")
        }
        _ => permiso(r).frase(),
    }
}

/// El recibo que se apuntará al entrar la descarga.
pub(crate) fn recibo(r: &Resultado) -> Option<Recibo> {
    let p = de(r);
    Some(Recibo {
        titulo: r.hit.title.clone(),
        fuente: r.hit.source.label().to_owned(),
        permiso: frase(r).to_owned(),
        autor: p.autor,
        licencia: p.licencia,
        // Lo que no hace falta guardar no se guarda: algunas llevan dentro la clave de la persona.
        pagina: r.hit.source_url.as_deref().and_then(sin_clave),
        archivo: r
            .hit
            .descarga_directa
            .as_deref()
            .or(r.hit.torrent_url.as_deref())
            .and_then(sin_clave),
        fecha: crate::consultor::ahora(),
        huella_publicada: p.huella,
        ..Recibo::default()
    })
}

/// Guarda el recibo de la descarga que acaba de entrar y, si ya había terminado, lo escribe.
pub(crate) fn apuntar(s: &mut State, id: &str, recibo: &Recibo) {
    let (motores, id, recibo) = (s.entorno.motores(), id.to_owned(), recibo.clone());
    s.entorno.en_fila_y(
        move || {
            // Uno de varios archivos ya se apuntó al pedirlos, con todos ellos.
            let ya_esta = motores.store().recibo(&id).is_ok_and(|r| r.is_some());
            let fin = if ya_esta {
                Ok(())
            } else {
                motores.store().guardar_recibo(&id, &recibo)
            };
            (id, fin.map_err(undaload_engines::fallos::en_frase))
        },
        |s, (id, fin)| match fin {
            Ok(()) => completar(s, &id),
            Err(motivo) => s.avisar(
                crate::state::Tono::Mal(Sujeto::descarga(&id)),
                tf!("No se ha podido guardar el recibo: {motivo}"),
            ),
        },
    );
}

/// Calcula las huellas de lo terminado y deja el recibo a su lado, fuera del hilo de la interfaz.
pub(crate) fn completar(s: &State, id: &str) {
    let (motores, id) = (s.entorno.motores.clone(), id.to_owned());
    let buzon = s.entorno.buzon();
    let a_medias = s.entorno.a_medias();
    s.entorno.runtime.spawn(async move {
        let _a_medias = a_medias;
        if let Err(error) = motores.al_dia_el_recibo(&id).await
            // Se ha borrado mientras: no hay archivo al lado del que dejarlo, y no es un fallo.
            && motores.store().obtener(&id).is_ok_and(|d| d.is_some())
        {
            buzon.enviar(Evento::Recibo(Err(tf!(
                "No se ha podido escribir el recibo: {}",
                undaload_engines::fallos::en_frase(error)
            ))));
        }
    });
}

/// Copia el recibo de una descarga, completándolo antes si hace falta.
pub(crate) fn copiar(s: &mut State, id: &str) {
    let (motores, id) = (s.entorno.motores.clone(), id.to_owned());
    let buzon = s.entorno.buzon();
    let pulso = s.entorno.pulso.clone();
    s.entorno.runtime.spawn(async move {
        let fin = match motores.al_dia_el_recibo(&id).await {
            Ok(Some(recibo)) => Ok(recibo.texto()),
            Ok(None) => Err(t!("Esta descarga no tiene recibo").to_owned()),
            Err(error) => Err(undaload_engines::fallos::en_frase(error)),
        };
        buzon.enviar(Evento::Recibo(fin));
        pulso.notify_one();
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use undaload_sources::category::Category;

    #[test]
    fn traduce_licencias_spdx_a_espanol() {
        assert_eq!(licencia_legible("CC0-1.0"), "Dominio público");
        assert_eq!(licencia_legible("Public Domain"), "Dominio público");
        assert_eq!(licencia_legible("GPL-3.0-only"), "GPL 3 (libre)");
        assert_eq!(
            licencia_legible("LicenseRef-All-Rights-Reserved"),
            "Todos los derechos reservados"
        );
        assert_eq!(licencia_legible("Apache-2.0"), "Apache 2.0 (libre)");
        assert_eq!(licencia_legible("MIT"), "MIT (libre)");
    }

    /// Un indexador como Jackett pone la clave de la persona en el enlace y en la dirección del torrent.
    #[test]
    fn de_un_resultado_no_sale_la_clave_de_un_sitio_privado() {
        use undaload_sources::SourceKind;
        let clave = "0a1b2c3d4e5f60718293a4b5c6d7e8f9";
        let huella = "536a1a49b03b7c2cd3310bcf9dc1307ac8e32c8c";
        let privado = format!("tr=https%3A%2F%2Ft.ejemplo.org%2F{clave}%2Fannounce");
        let publico = "tr=udp%3A%2F%2Fpublico.ejemplo.org%3A80";
        let mut r = crate::escenas::resultado("Obra", SourceKind::Torznab, Category::Movies, 1, 1);
        r.hit.magnet = Some(format!("magnet:?xt=urn:btih:{huella}&{privado}&{publico}"));
        r.hit.torrent_url = Some(format!(
            "http://127.0.0.1:9117/dl/t/?jackett_apikey={clave}"
        ));
        r.hit.source_url = Some("https://t.ejemplo.org/obra/12".to_owned());
        let limpio = Some(format!("magnet:?xt=urn:btih:{huella}&{publico}"));
        assert_eq!(r.enlace_para_compartir(), limpio);
        assert_eq!(r.direccion_para_compartir(), limpio);
        // Solo con el suyo no se da: queda su página.
        r.hit.magnet = Some(format!("magnet:?xt=urn:btih:{huella}&{privado}"));
        assert_eq!(r.enlace_para_compartir(), None);
        let pagina = Some("https://t.ejemplo.org/obra/12");
        assert_eq!(r.direccion_para_compartir().as_deref(), pagina);
        let recibo = recibo(&r).expect("recibo");
        assert_eq!(recibo.pagina.as_deref(), pagina);
        assert_eq!(
            recibo.archivo.as_deref(),
            Some("http://127.0.0.1:9117/dl/t/")
        );
        // Si la fuente dice que es privado, basta con eso.
        r.hit.magnet = Some(format!("magnet:?xt=urn:btih:{huella}&{publico}"));
        r.hit.private = true;
        assert_eq!(r.enlace_para_compartir(), None);
    }
}
