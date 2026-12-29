//! Las fuentes de juegos, con respuestas grabadas. La lista de `ScummVM` es la de su web, recortada; las
//! demás son inventadas con su misma forma.

use undaload_encierro as _;

use undaload_sources::adaptadores::{self, tiendas};
use undaload_sources::hit::SearchHit;
use undaload_sources::juego::{Encaje, Juego, Permiso};
use undaload_sources::{Category, SourceKind, abierto, homebrew};

const ITCH: &str = include_str!("fixtures/itch_etiqueta.xml");
const ITCH_POPULARES: &str = include_str!("fixtures/itch_populares.xml");
const EPIC: &str = include_str!("fixtures/epic_regalos.json");
/// El 23 de diciembre de 2026 a las 03:00 UTC.
const AHORA: i64 = 1_797_994_800;

fn leer(kind: SourceKind, cuerpo: &str, texto: &str) -> Vec<(SearchHit, Juego)> {
    adaptadores::parsear_juegos(kind, cuerpo, texto)
        .expect("sabe de juegos")
        .expect("se entiende")
}

fn titulos(lista: &[(SearchHit, Juego)]) -> Vec<&str> {
    lista.iter().map(|(h, _)| h.title.as_str()).collect()
}

#[test]
fn itch_solo_da_lo_gratuito_para_mac_y_abre_la_ficha_del_autor() {
    let lista = leer(SourceKind::ItchIo, ITCH, "puzles");
    assert_eq!(
        titulos(&lista),
        ["El faro de la niebla", "Gato & astronauta's", "Foto rara"]
    );
    let (hit, juego) = &lista[0];
    assert_eq!(
        hit.source_url.as_deref(),
        Some("https://autora.itch.io/el-faro")
    );
    assert!(hit.descarga_directa.is_none() && hit.torrent_url.is_none() && hit.magnet.is_none());
    assert_eq!(juego.genero.as_deref(), Some("Puzles"));
    assert_eq!(juego.idioma.as_deref(), Some("Español"));
    assert_eq!(juego.encaje, Encaje::SegunSuAutor);
    assert_eq!(juego.temas, ["puzzle", "puzles"]);
    assert!(juego.caratula.is_some());
    // Una portada de otro servidor no se pide.
    assert_eq!(lista[2].1.caratula, None);
}

#[test]
fn itch_dice_de_dos_maneras_de_que_es_una_lista() {
    let con = ITCH.replace(
        "/games/free/genre-puzzle/lang-es/platform-osx",
        "/games/free/lang-es/platform-osx/tag-tower-defense",
    );
    let lista = leer(SourceKind::ItchIo, &con, "defensa de torres");
    assert_eq!(lista.len(), 3);
    assert_eq!(lista[0].1.temas, ["tower defense", "defensa de torres"]);
}

#[test]
fn en_las_listas_generales_de_itch_solo_vale_lo_que_se_llama_asi() {
    let lista = leer(SourceKind::ItchIo, ITCH_POPULARES, "faro niebla");
    assert_eq!(titulos(&lista), ["El faro de la niebla"]);
    assert_eq!(lista[0].1.idioma, None);
    assert!(leer(SourceKind::ItchIo, ITCH_POPULARES, "otra cosa").is_empty());
    let rutas = |texto| adaptadores::rutas(SourceKind::ItchIo, texto, Some(Category::Games));
    assert_eq!(
        rutas("Aventura gráfica")[1],
        "/games/free/platform-osx/tag-point-and-click.xml"
    );
    assert_eq!(
        rutas("a/../b?c")[1],
        "/games/free/platform-osx/tag-a-b-c.xml"
    );
    // Su `robots.txt` no admite el buscador.
    assert!(rutas("faro").iter().all(|r| !r.starts_with("/search")));
}

#[test]
fn internet_archive_solo_deja_bajar_lo_que_tiene_permiso_explicito() {
    let cuerpo = r#"{"response":{"docs":[
      {"identifier":"libre","title":"Libre","mediatype":"software","subject":"games","licenseurl":"https://creativecommons.org/publicdomain/zero/1.0/"},
      {"identifier":"gnu","title":"De la GNU","mediatype":"software","licenseurl":"http://www.gnu.org/licenses/gpl-3.0.html"},
      {"identifier":"callado","title":"Callado","mediatype":"software","subject":"games"},
      {"identifier":"dice","title":"Dice algo","mediatype":"software","rights":"Public domain, creo"},
      {"identifier":"raro","title":"Raro","mediatype":"software","licenseurl":"https://example.org/gnu.org/gpl"},
      {"identifier":"dos","title":"Dos","mediatype":"software","licenseurl":["https://creativecommons.org/licenses/by/4.0/","https://example.org/"]}
    ]}}"#;
    let lista = leer(SourceKind::InternetArchive, cuerpo, "x");
    let bajables: Vec<&str> = lista
        .iter()
        .filter(|(h, _)| h.torrent_url.is_some())
        .map(|(h, _)| h.title.as_str())
        .collect();
    assert_eq!(bajables, ["Libre", "De la GNU"]);
    for (hit, juego) in &lista {
        assert_eq!(
            hit.torrent_url.is_none(),
            juego.permiso == Permiso::SinComprobar,
            "{}",
            hit.title
        );
        assert!(hit.source_url.is_some());
    }
}

#[test]
fn internet_archive_pide_licencia_y_derechos_en_todas_las_categorias() {
    let ruta = |c| adaptadores::rutas(SourceKind::InternetArchive, "freedoom", c).remove(0);
    for categoria in std::iter::once(None).chain(Category::ALL.map(Some)) {
        let consulta = ruta(categoria);
        assert!(
            consulta.contains("licenseurl") && consulta.contains("rights"),
            "{categoria:?}"
        );
    }
}

#[test]
fn de_epic_solo_salen_los_juegos_completos_que_se_regalan_ahora() {
    let lista = tiendas::de_epic(EPIC, "", AHORA).expect("se entiende");
    assert_eq!(
        titulos(&lista),
        ["El faro de la niebla", "Sin ficha propia"]
    );
    let (hit, juego) = &lista[0];
    assert_eq!(
        hit.source_url.as_deref(),
        Some("https://store.epicgames.com/es-ES/p/el-faro-1a2b3c")
    );
    let regalo = juego.regalo.as_ref().expect("es un regalo");
    assert_eq!(regalo.hasta, 1_798_041_600);
    assert_eq!(juego.permiso, Permiso::EnSuTienda);
    assert_eq!(juego.encaje, Encaje::NoConsta);
    assert_eq!(
        lista[1].0.source_url.as_deref(),
        Some("https://store.epicgames.com/es-ES/free-games")
    );
    // Un minuto después de la hora ya no está.
    assert!(
        tiendas::de_epic(EPIC, "", regalo.hasta)
            .expect("se entiende")
            .iter()
            .all(|(h, _)| h.title != "El faro de la niebla")
    );
    assert_eq!(
        tiendas::de_epic(EPIC, "faro", AHORA)
            .expect("se entiende")
            .len(),
        1
    );
    assert!(tiendas::de_epic("<html>", "", AHORA).is_err());
}

#[test]
fn de_github_salen_juegos_con_licencia_y_no_emuladores() {
    let cuerpo = r#"{"items":[
      {"full_name":"a/faro","description":"A lighthouse puzzle game","topics":["game"],"stargazers_count":10,"license":{"spdx_id":"GPL-3.0"},"default_branch":"main"},
      {"full_name":"b/faro-sin-licencia","description":"A game","topics":["game"],"stargazers_count":900,"license":null},
      {"full_name":"c/otra-licencia","description":"A game","topics":["game"],"license":{"spdx_id":"NOASSERTION"}},
      {"full_name":"d/emulador","description":"Multi-system frontend","topics":["game","emulator"],"license":{"spdx_id":"MIT"}},
      {"full_name":"e/motor","description":"Free game engine for Mac","topics":["game"],"license":{"spdx_id":"MIT"}},
      {"full_name":"f/biblioteca","description":"Parse TOML files","topics":[],"license":{"spdx_id":"MIT"}}
    ]}"#;
    let ids = |forja, cuerpo| -> Vec<String> {
        abierto::parse_juegos(forja, cuerpo, "faro")
            .expect("se entiende")
            .into_iter()
            .map(|p| p.id)
            .collect()
    };
    assert_eq!(ids(SourceKind::GitHub, cuerpo), ["a/faro"]);
    let gitlab = r#"[{"id":7,"path_with_namespace":"grupo/faro","description":"A voxel RPG","topics":["game"],"star_count":3}]"#;
    assert_eq!(ids(SourceKind::GitLab, gitlab), ["7"]);
    assert_eq!(
        abierto::parse_licencia(r#"{"license":{"key":"gpl-3.0+"}}"#).as_deref(),
        Some("GPL-3.0+")
    );
    assert_eq!(
        abierto::parse_licencia(r#"{"license":{"key":"other"}}"#),
        None
    );
    assert_eq!(abierto::parse_licencia(r#"{"license":null}"#), None);
}

#[test]
fn homebrew_dice_si_vale_para_este_procesador_y_este_sistema() {
    let ficha = |rosetta: &str, sistemas: &str| {
        format!(
            r#"{{"token":"openttd","caveats_rosetta":{rosetta},"supported_platforms":[{sistemas}]}}"#
        )
    };
    let vale = r#""golden_gate","arm64_golden_gate""#;
    for (cuerpo, macos, esperado) in [
        (ficha("null", vale), Some(27), Encaje::Funciona),
        (ficha("true", vale), Some(27), Encaje::SegunSuAutor),
        (ficha("null", vale), Some(26), Encaje::No),
        (ficha("null", vale), Some(99), Encaje::SegunSuAutor),
        (ficha("null", vale), None, Encaje::SegunSuAutor),
        ("<html>".to_owned(), Some(27), Encaje::NoConsta),
    ] {
        assert_eq!(
            homebrew::encaje(&cuerpo, macos),
            esperado,
            "{cuerpo} {macos:?}"
        );
    }
    assert_eq!(
        homebrew::rutas_de_juegos("karts"),
        ["/api/cask/supertuxkart.json"]
    );
    assert!(homebrew::rutas_de_juegos("retoque fotográfico").is_empty());
    // En Programas no cambia nada.
    assert!(homebrew::rutas_busqueda("karts").is_empty());
    let motor = homebrew::motor_scummvm();
    assert_eq!(abierto::ruta_version(&motor), "/api/cask/scummvm-app.json");
}

#[test]
fn de_foss_torrents_se_sabe_para_que_sistema_es_cada_uno() {
    let feed = include_str!("fixtures/fosstorrents_feed.xml");
    let lista = leer(SourceKind::FossTorrents, feed, "");
    assert!(!lista.is_empty());
    for (hit, juego) in &lista {
        let titulo = hit.title.to_lowercase();
        let sistema = titulo.rsplit_once(" - ").map_or("", |(_, s)| s);
        if sistema.contains("windows") {
            assert_eq!(juego.encaje, Encaje::No, "{titulo}");
        }
        if sistema.contains("macos") {
            assert_eq!(juego.encaje, Encaje::SegunSuAutor, "{titulo}");
        }
    }
}
