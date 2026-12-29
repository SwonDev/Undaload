//! Buscar un programa desde este Mac: lo que va aquí delante, lo de Windows dicho y una sola recomendada. Los nombres
//! son los que dieron las fuentes con «OpenTTD».

use undaload_sources::category::Category;
use undaload_sources::source::SourceKind;

use super::{con_busqueda, resultado};
use crate::state::{Respuesta, Resultado, State};

/// Título, fuente, clase, megas y cuántos lo comparten.
type Hoja = (&'static str, SourceKind, Category, u64, Option<u64>);

fn copia(i: usize, (titulo, fuente, clase, megas, gente): Hoja) -> Resultado {
    let mut r = resultado(titulo, fuente, clase, 0, gente.unwrap_or_default());
    r.hit.seeders = gente;
    r.hit.size = (megas > 0).then_some(megas * 1_000_000);
    match fuente {
        // Ni lo de eD2k ni lo de FOSS Torrents trae huella de torrent.
        SourceKind::Ed2k => {
            r.hit.infohash = None;
            r.hit.added = None;
            r.hit.magnet = Some(format!("ed2k://|file|{titulo}|{megas}|{i:032X}|/"));
        }
        SourceKind::FossTorrents => {
            (r.hit.infohash, r.hit.magnet) = (None, None);
            r.hit.torrent_url = Some(format!("https://ejemplo.org/{i}.torrent"));
            r.hit.added = Some(1_797_638_400);
        }
        _ => {}
    }
    r
}

fn openttd() -> Vec<Resultado> {
    use Category::{Games, Otros, Programas};
    use SourceKind::{Ed2k, FossTorrents};
    const GENERAL: SourceKind = SourceKind::TERCERA_DE_MUESTRA;
    [
        ("openttd-15.3-windows-win64.exe", Ed2k, Programas, 9, None),
        (
            "openttd-15.3-windows-arm64.exe",
            Ed2k,
            Programas,
            8,
            Some(9),
        ),
        ("OpenTTD v14.1", GENERAL, Games, 55, Some(11)),
        (
            "OpenTTD (FR) 0.41 (2005)(David Llewellyn-Jones et al).zip",
            Ed2k,
            Otros,
            2,
            Some(3),
        ),
        (
            "openttd-1.9.2-windows-win64.exe",
            Ed2k,
            Programas,
            5,
            Some(1),
        ),
        (
            "openttd-15.3-windows-win32.exe",
            Ed2k,
            Programas,
            8,
            Some(0),
        ),
        (
            "openttd-15.0-beta3-windows-win64.exe",
            Ed2k,
            Programas,
            9,
            Some(3),
        ),
        (
            "openttd-15.3-macos-universal.dmg",
            Ed2k,
            Programas,
            14,
            Some(16),
        ),
        (
            "openttd-13.4-linux-generic-amd64.tar.xz",
            Ed2k,
            Otros,
            14,
            Some(2),
        ),
        (
            "OpenTTD 16.0 - Generic (amd64)",
            FossTorrents,
            Games,
            0,
            None,
        ),
        ("OpenTTD 16.0 - macOS (amd64)", FossTorrents, Games, 0, None),
        (
            "OpenTTD 16.0 - Installer (arm64)",
            FossTorrents,
            Games,
            0,
            None,
        ),
        (
            "OpenTTD 16.0 - Installer (win64)",
            FossTorrents,
            Games,
            0,
            None,
        ),
        (
            "OpenTTD 16.0 - Source Code (amd64)",
            FossTorrents,
            Games,
            0,
            None,
        ),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, hoja)| copia(i, hoja))
    .collect()
}

pub(super) fn lista(s: &mut State) {
    con_busqueda(s, "openttd", openttd(), Respuesta::Lista(14));
}

/// Las copias de esa obra, a la vista: las de la primera ya salen abiertas, y pedirlo otra vez las plegaría.
pub(super) fn con_sus_copias(s: &mut State, obra: &str) {
    if !s.obras_abiertas.contains(obra) {
        s.alternar_obra(obra);
    }
}

/// Con las copias de la primera a la vista.
pub(super) fn abierta(s: &mut State) {
    lista(s);
    if let Some(primera) = s.grupos.first().map(|g| g.clave.clone()) {
        con_sus_copias(s, &primera);
    }
}

fn mirar(s: &mut State, titulo: &str) {
    s.abierto = s.resultados.iter().find(|r| r.hit.title == titulo).cloned();
}

/// La ficha de la recomendada.
pub(super) fn ficha(s: &mut State) {
    lista(s);
    mirar(s, "OpenTTD 16.0 - macOS (amd64)");
}

/// La de una versión para Intel, que la hay también para el procesador de este Mac.
pub(super) fn ficha_de_intel(s: &mut State) {
    let de = |titulo| {
        (
            titulo,
            SourceKind::FossTorrents,
            Category::Programas,
            0,
            None,
        )
    };
    let copias = [
        "Audacity 4.0.2 - macOS (x86_64)",
        "Audacity 4.0.2 - macOS (arm64)",
        "Audacity 4.0.2 - Windows (win64)",
    ];
    let copias = copias.into_iter().enumerate().map(|(i, t)| copia(i, de(t)));
    con_busqueda(s, "audacity", copias.collect(), Respuesta::Lista(3));
    if let Some(primera) = s.grupos.first().map(|g| g.clave.clone()) {
        con_sus_copias(s, &primera);
    }
    mirar(s, "Audacity 4.0.2 - macOS (x86_64)");
}

/// De una película se recomienda la que más gente comparte: el motivo más largo, con la ficha abierta.
pub(super) fn pelicula_recomendada(s: &mut State) {
    let copias = [
        "Sintel (2010) 1080p BluRay x264",
        "Sintel (2010) 1080p WEB-DL x264",
    ];
    let copias = copias.into_iter().zip([90, 4]).enumerate();
    let copias = copias.map(|(i, (t, gente))| {
        let hoja = (
            t,
            SourceKind::DE_MUESTRA,
            Category::Movies,
            2_100,
            Some(gente),
        );
        copia(i, hoja)
    });
    con_busqueda(s, "sintel", copias.collect(), Respuesta::Lista(2));
    mirar(s, "Sintel (2010) 1080p BluRay x264");
}

/// La de un ejecutable de Windows que ha subido cualquiera.
pub(super) fn ficha_de_windows(s: &mut State) {
    lista(s);
    mirar(s, "openttd-15.3-windows-win64.exe");
}

/// Solo lo hay para Windows: se recomienda igual, y se dice cómo se usaría aquí.
pub(super) fn solo_de_windows(s: &mut State) {
    let copias = [
        (
            "Faro Editor 4.2 - Installer (win64)",
            SourceKind::FossTorrents,
            Category::Programas,
            0,
            None,
        ),
        (
            "Faro Editor 4.2 - Portable (win64)",
            SourceKind::FossTorrents,
            Category::Programas,
            0,
            None,
        ),
        (
            "Faro.Editor.4.1.x64.exe",
            SourceKind::Ed2k,
            Category::Programas,
            40,
            Some(22),
        ),
        (
            "Faro Editor 3.0 + crack",
            SourceKind::OTRA_DE_MUESTRA,
            Category::Programas,
            60,
            Some(310),
        ),
    ];
    let copias = copias.into_iter().enumerate().map(|(i, h)| copia(i, h));
    con_busqueda(s, "faro editor", copias.collect(), Respuesta::Lista(4));
}

/// Con su ficha abierta, que es cuando menos sitio tiene la fila.
pub(super) fn solo_de_windows_abierta(s: &mut State) {
    solo_de_windows(s);
    mirar(s, "Faro Editor 4.2 - Installer (win64)");
}

/// Lo mismo que la lista, por obra.
pub(super) fn por_obra(s: &mut State) {
    lista(s);
    s.preferencias.por_obra = true;
}
