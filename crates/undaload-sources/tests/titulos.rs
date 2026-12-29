//! Colección de títulos reales y raros: lo que se lee de cada uno y lo que no se debe leer.

use undaload_encierro as _;

use undaload_sources::idioma::Idioma;
use undaload_sources::publicacion::{Audio, Codec, Edicion, Hdr, Numero, Origen, Subtitulos, leer};

fn ep(temporada: u32, desde: u32, hasta: u32) -> Numero {
    Numero::Episodios {
        temporada,
        desde,
        hasta,
    }
}

#[test]
fn lo_que_parece_numeracion_y_no_lo_es() {
    for titulo in [
        "Blade Runner 2049 (2017) 2160p",
        "1917 (2019) 1080p",
        "Apollo 13 1995 BluRay x264",
        "Ocean's 11 - 12 - 13 Pack 1080p",
        "Metropolis 1927 1080p 1x264",
        "Sintel.2010.1080p.mkv",
        "Grateful Dead - 1977-05 FLAC",
        "Ubuntu 26.04.1 desktop amd64",
    ] {
        assert_eq!(leer(titulo, false).numero, None, "{titulo}");
    }
}

#[test]
fn las_etiquetas_se_leen_despues_del_nombre() {
    let l = leer(
        "Dune.Part.Two.2024.IMAX.2160p.WEB-DL.DDP5.1.Atmos.DV.HDR.H.265-FLUX",
        false,
    );
    assert_eq!(l.ediciones, [Edicion::Imax]);
    assert_eq!(l.origen, Some(Origen::WebDl));
    assert_eq!(l.codec, Some(Codec::H265));
    assert_eq!(l.hdr, Some(Hdr::DolbyVisionConHdr));
    assert_eq!(l.audio, Some(Audio::Atmos));
    assert_eq!(l.lineas, Some(2160));

    let l = leer(
        "El Señor de los Anillos (2001) Versión Extendida [BDRemux 1080p][DTS-HD Castellano]",
        false,
    );
    assert_eq!(l.ediciones, [Edicion::Extendida]);
    assert_eq!(l.origen, Some(Origen::Remux));
    assert_eq!(l.audio, Some(Audio::SinPerdidas));
    assert_eq!(l.idioma, Idioma::Castellano);

    let l = leer(
        "Blade Runner 1982 The Final Cut Remastered 1080p BluRay x264",
        false,
    );
    assert_eq!(l.ediciones, [Edicion::Final, Edicion::Remasterizada]);

    for (titulo, edicion) in [
        ("Alien (1979) Montaje del Director 1080p", Edicion::Director),
        ("Alien 1979 Directors Cut 720p", Edicion::Director),
        ("Akira 1988 Sin Censura DVDRip", Edicion::SinCensura),
    ] {
        assert_eq!(leer(titulo, false).ediciones, [edicion], "{titulo}");
    }

    for (titulo, origen) in [
        ("Nosferatu (2024) 1080p HDCAM", Origen::Camara),
        ("Nosferatu 2024 720p TS Latino", Origen::Telesync),
        ("Nosferatu.2024.DVDScr.XviD", Origen::Screener),
        ("Silo S02E05 HDTV x264", Origen::Tv),
        ("Sintel 2010 WEBRip", Origen::WebRip),
    ] {
        assert_eq!(leer(titulo, false).origen, Some(origen), "{titulo}");
    }
    assert_eq!(leer("Silo S02E05 PROPER 1080p", false).revision, 1);
    assert_eq!(leer("Silo S02E05 REPACK2 1080p", false).revision, 2);
    assert_eq!(leer("[Grupo] Frieren - 05v2 (1080p)", false).revision, 1);
}

#[test]
fn las_palabras_del_nombre_no_son_etiquetas() {
    for titulo in [
        "The Extended Family",
        "IMAX Hubble",
        "A Proper Man",
        "Proper Manors S01E01",
        "Cam (2018)",
        "TS Eliot Collected Poems",
        "The Final Cut",
        "Dual",
    ] {
        let l = leer(titulo, false);
        assert_eq!(
            (l.ediciones.len(), l.origen, l.revision),
            (0, None, 0),
            "{titulo}"
        );
    }
}

#[test]
fn el_espanol_de_aqui_y_el_de_alli_y_sus_subtitulos() {
    for (titulo, idioma, subtitulos) in [
        ("Silo S02E05 1080p Castellano", Idioma::Castellano, None),
        ("Silo S02E05 1080p Latino", Idioma::Latino, None),
        (
            "Silo S02E05 1080p VOSE",
            Idioma::Vose,
            Some(Subtitulos::Español),
        ),
        (
            "Silo S02E05 1080p Subs Latino",
            Idioma::Latino,
            Some(Subtitulos::Latino),
        ),
        ("Silo S02E05 1080p", Idioma::NoDice, None),
    ] {
        let l = leer(titulo, false);
        assert_eq!((l.idioma, l.subtitulos), (idioma, subtitulos), "{titulo}");
    }
}

#[test]
fn las_claves_distinguen_episodios_paquetes_fechas_y_absolutos() {
    assert_eq!(ep(2, 5, 5).clave(), "s02e05");
    assert_eq!(ep(1, 1, 3).clave(), "s01e01-e03");
    assert!(!ep(1, 1, 3).uno_solo());
    assert_eq!(
        Numero::Fecha {
            año: 2026,
            mes: 3,
            dia: 4
        }
        .clave(),
        "2026-03-04"
    );
    assert_eq!(
        Numero::Absoluto {
            desde: 29,
            hasta: 29
        }
        .clave(),
        "#29"
    );
}

#[test]
fn se_sabe_si_es_una_parte_o_la_serie_entera() {
    use undaload_sources::publicacion::{dice_completa, dice_parte, dice_serie_entera};
    let batch = "[EMBER] One Punch Man (2025) (Season 3 | Part 01) [1080p] (Batch)";
    assert_eq!((dice_parte(batch), dice_completa(batch)), (Some(1), true));
    assert_eq!(dice_parte("Silo S02 1080p"), None);
    assert!(dice_serie_entera("Naruto TODAS LAS TEMPORADAS 100% latino"));
    assert!(dice_serie_entera(
        "Shingeki no Kyojin (Complete Series + OVAs)"
    ));
    assert!(!dice_serie_entera("Silo Temporada 2 Completa"));
}

#[test]
fn el_cine_mudo_tiene_año_y_el_tamaño_de_la_pantalla_no_lo_es() {
    let año = |t: &str| undaload_sources::publicacion::leer(t, false).año;
    assert_eq!(
        año("Metropolis (1927) Restored 1080p BluRay x265"),
        Some(1927)
    );
    assert_eq!(año("Nosferatu.1922.720p.BluRay"), Some(1922));
    assert_eq!(
        año("El gabinete del doctor Caligari (1920) 1080p"),
        Some(1920)
    );
    assert_eq!(año("[HYSUB] One Punch Man [11][1920*1080]"), None);
    assert_eq!(año("1917 2160p WEB-DL"), None);
}
