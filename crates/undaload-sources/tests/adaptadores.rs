//! Pruebas de los adaptadores de fuentes: fixtures reales recortadas a 3-5 elementos
//! (grabaciones del 21-dic-2026 con `curl -s -A 'ZoneBittorrent/1.0'`), cuerpo vacío, cuerpo
//! corrupto (Err o vacío, sin pánico) y un valor concreto comprobado por fuente.
//!
//! Fixtures:
//!
//! Fixtures nuevas (grabaciones del 21-dic-2026 con `curl -sS -A 'undaload-sources/0.1'`):
//! - `internet_archive_witch.json` — 5 docs de `archive.org/advancedsearch.php?q=witch`.
//! - `academictorrents_rss.xml` — 4 items de `academictorrents.com/rss.xml`.
//!
//! Fixtures del 22-dic-2026, recortadas a los campos que se leen:
//! - `peertube_busqueda.json` y `peertube_ficha.json` — `sepiasearch.org` y la ficha de su instancia.
//! - `wikisource_quijote.json` — búsqueda de `es.wikisource.org`.
//! - `fosstorrents_feed.xml` — 3 items de `fosstorrents.com/feed/torrents.xml`.
//! - `zenodo_datos.json` — un registro de un archivo, otro de varios y uno cerrado (retocado).
//! - `nasa_busqueda.json` y `nasa_coleccion.json` — `images-api.nasa.gov` y un `collection.json`.
//! - `huggingface_busqueda.json` y `huggingface_arbol.json` — dos modelos de una búsqueda y los
//!   archivos de uno en `huggingface.co/api`.
//! - `homebrew_cask_vlc.json` — la ficha de VLC en `formulae.brew.sh/api/cask`.
//! - `kiwix_catalogo.xml` — 4 entradas de `opds.library.kiwix.org/catalog/v2/entries`, sin iconos.
//! - `sistemas_*` — Fedora (RSS), Debian (`SHA256SUMS`), Ubuntu (índice y listado), Arch (JSON) y
//!   openSUSE (listado de Leap).

use undaload_encierro as _;

use undaload_sources::adaptadores::{self, sistemas};
use undaload_sources::{abierto, category::Category, hit::SearchHit, homebrew, source::SourceKind};

const IA: &str = include_str!("fixtures/internet_archive_witch.json");
const ACADEMIC: &str = include_str!("fixtures/academictorrents_rss.xml");
const KIWIX: &str = include_str!("fixtures/kiwix_catalogo.xml");

/// Las fuentes sin adaptador en este módulo: las del consultor, Torznab, que es configurable, y las que no se pueden consultar.
const SIN_ADAPTADOR: [SourceKind; 2] = [SourceKind::Openface, SourceKind::Torznab];

// ---------------------------------------------------------------------------
// API pública: bases, cobertura, rutas y dispatch
// ---------------------------------------------------------------------------

#[test]
fn parsear_sin_adaptador_da_err() {
    for kind in SIN_ADAPTADOR {
        let err = adaptadores::parsear(kind, "cuerpo", "witch").expect_err("sin adaptador");
        assert!(err.contains("sin adaptador"), "{err}");
    }
}

// ---------------------------------------------------------------------------
// Otra fuente
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Otra fuente
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Otra fuente
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Otra fuente
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Otra fuente
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Otra fuente
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Otra fuente
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Internet Archive
// ---------------------------------------------------------------------------

#[test]
fn internet_archive_normal_rutas_vacio_y_danado() {
    assert!(adaptadores::cubre(SourceKind::InternetArchive, None));
    assert!(adaptadores::cubre(
        SourceKind::InternetArchive,
        Some(Category::Music)
    ));
    assert!(adaptadores::cubre(
        SourceKind::InternetArchive,
        Some(Category::Movies)
    ));
    assert!(adaptadores::cubre(
        SourceKind::InternetArchive,
        Some(Category::Otros)
    ));
    assert!(!adaptadores::cubre(
        SourceKind::InternetArchive,
        Some(Category::Adult)
    ));
    assert!(
        adaptadores::rutas(SourceKind::InternetArchive, "jazz", Some(Category::Music))[0]
            .contains("collection%3Aetree")
    );

    let hits = adaptadores::parsear(SourceKind::InternetArchive, IA, "witch").expect("ia");
    assert_eq!(hits.len(), 5);
    let h = &hits[0];
    assert_eq!(h.source, SourceKind::InternetArchive);
    assert_eq!(h.category, Category::Music);
    assert_eq!(h.infohash, None);
    assert_eq!(h.magnet, None);
    assert_eq!(
        h.torrent_url.as_deref(),
        Some(
            "https://archive.org/download/0njogs0wvqv3dwuqupekkaq6wky5vixjtu19n4gc/0njogs0wvqv3dwuqupekkaq6wky5vixjtu19n4gc_archive.torrent"
        )
    );
    assert_eq!(h.size, Some(185_370_798));
    assert_eq!(h.grabs, Some(14));
    assert!(h.added.is_some());

    let vacio = adaptadores::parsear(
        SourceKind::InternetArchive,
        r#"{"response":{"docs":[]}}"#,
        "x",
    )
    .expect("vacio");
    assert!(vacio.is_empty());
    assert!(adaptadores::parsear(SourceKind::InternetArchive, "mal", "x").is_err());
    assert!(adaptadores::parsear(SourceKind::InternetArchive, "{}", "x").is_err());
}

// ---------------------------------------------------------------------------
// Otra fuente
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Otra fuente
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Otra fuente
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Academic Torrents
// ---------------------------------------------------------------------------

#[test]
fn academic_torrents_filtra_en_local_vacio_y_danado() {
    assert!(adaptadores::cubre(
        SourceKind::AcademicTorrents,
        Some(Category::Modelos)
    ));
    assert!(adaptadores::cubre(
        SourceKind::AcademicTorrents,
        Some(Category::Otros)
    ));
    assert_eq!(
        adaptadores::rutas(SourceKind::AcademicTorrents, "wiki", None),
        vec!["/database.xml"]
    );

    let todos = adaptadores::parsear(SourceKind::AcademicTorrents, ACADEMIC, "").expect("todos");
    assert_eq!(todos.len(), 4);
    assert_eq!(
        todos[0].infohash.unwrap().to_hex(),
        "fa3349794e68f8fb431d9589988c4fb826a54918"
    );
    assert_eq!(todos[0].size, Some(27_131_096_080));
    let filtrado =
        adaptadores::parsear(SourceKind::AcademicTorrents, ACADEMIC, "multistream index")
            .expect("filtrado");
    assert_eq!(
        filtrado.len(),
        2,
        "ambos elementos mencionan multistream e index en título o descripción"
    );
    let curso =
        adaptadores::parsear(SourceKind::AcademicTorrents, ACADEMIC, "mit 6.080").expect("curso");
    assert_eq!(curso.len(), 1);
    assert!(curso[0].title.contains("MIT 6.080"));
    let nada =
        adaptadores::parsear(SourceKind::AcademicTorrents, ACADEMIC, "zzznoexiste").expect("nada");
    assert!(nada.is_empty());

    let vacio = r#"<?xml version="1.0"?><rss><channel><title>AT</title></channel></rss>"#;
    assert!(
        adaptadores::parsear(SourceKind::AcademicTorrents, vacio, "")
            .expect("vacio")
            .is_empty()
    );
    assert!(adaptadores::parsear(SourceKind::AcademicTorrents, "basura", "").is_err());
    let todos = adaptadores::parsear(SourceKind::AcademicTorrents, ACADEMIC, "").expect("catálogo");
    assert!(todos.iter().all(|h| {
        let huella = h.infohash.expect("con huella").to_hex();
        h.torrent_url.as_deref()
            == Some(format!("https://academictorrents.com/download/{huella}.torrent").as_str())
    }));
}

// ---------------------------------------------------------------------------
// Otra fuente
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Otra fuente
// ---------------------------------------------------------------------------

#[test]
fn internet_archive_escapa_operadores_lucene() {
    let ruta = &adaptadores::rutas(
        SourceKind::InternetArchive,
        "alien: covenant (2017) AND NOT trailer",
        Some(Category::Movies),
    )[0];
    let dec = undaload_sources::magnet::decode_component(ruta);
    // Todas las palabras, sin las de relleno, y los operadores del texto como palabras.
    for palabra in [r"alien\:", "covenant", r"\(2017\)", "not", "trailer"] {
        let grupo = format!("(title:{palabra} OR creator:{palabra} OR subject:{palabra})");
        assert!(dec.contains(&grupo), "{grupo} en {dec}");
    }
    assert!(dec.contains("mediatype:movies"), "{dec}");
}

// ---------------------------------------------------------------------------
// Nuevas fuentes abiertas en español / dominio público
// ---------------------------------------------------------------------------

#[test]
fn gutenberg_se_busca_en_su_catalogo_y_no_en_su_web() {
    let ruta = adaptadores::rutas(SourceKind::Gutenberg, "quijote", Some(Category::Libros));
    // Lo que su `robots.txt` no deja.
    assert!(!ruta[0].contains("/ebooks/search"), "{ruta:?}");
    let catalogo = "2000\t1999-12-01\tes\tDon Quijote\tMiguel de Cervantes Saavedra\n";
    let pagina = adaptadores::gutenberg::buscar(catalogo, &ruta[0]);
    let hits = adaptadores::parsear(SourceKind::Gutenberg, &pagina, "quijote").expect("gutenberg");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].category, Category::Libros);
    assert_eq!(hits[0].idioma, undaload_sources::Idioma::Castellano);
    assert_eq!(
        hits[0].descarga_directa.as_deref(),
        Some("https://www.gutenberg.org/ebooks/2000.epub3.images")
    );
    assert!(adaptadores::parsear(SourceKind::Gutenberg, "mal", "x").is_err());
}

#[test]
fn librivox_espanol_via_archive_org() {
    let json = r#"{
      "response": {
        "docs": [{
          "identifier": "don_quijote_2_1001_librivox",
          "title": "Don Quijote, Volume 2",
          "language": "spa",
          "downloads": 380823,
          "item_size": 4066114013,
          "publicdate": "2010-01-23T02:13:45Z"
        }]
      }
    }"#;
    let hits = adaptadores::parsear(SourceKind::LibriVox, json, "quijote").expect("librivox");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].category, Category::Libros);
    assert_eq!(hits[0].idioma, undaload_sources::Idioma::Castellano);
    assert_eq!(
        hits[0].torrent_url.as_deref(),
        Some(
            "https://archive.org/download/don_quijote_2_1001_librivox/don_quijote_2_1001_librivox_archive.torrent"
        )
    );
    let ruta = &adaptadores::rutas(SourceKind::LibriVox, "quijote", Some(Category::Libros))[0];
    let dec = undaload_sources::magnet::decode_component(ruta);
    assert!(
        dec.contains("collection:librivoxaudio AND language:spa"),
        "{dec}"
    );
    assert!(adaptadores::parsear(SourceKind::LibriVox, "{}", "x").is_err());
}

#[test]
fn openlibrary_filtra_publicos_con_ia_y_espanol() {
    let json = r#"{
      "docs": [
        {"title": "No publico", "ebook_access": "no_ebook", "key": "/works/OL1W", "language": ["spa"]},
        {
          "title": "Don Quijote de la Mancha",
          "author_name": ["Miguel de Cervantes Saavedra"],
          "ebook_access": "public",
          "ia": ["elingeniosohidal00cervrs"],
          "key": "/works/OL503666W",
          "language": ["spa"]
        }
      ],
      "ejemplares": {"elingeniosohidal00cervrs": {"language": "spa"}}
    }"#;
    let hits = adaptadores::parsear(SourceKind::OpenLibrary, json, "quijote").expect("openlibrary");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].category, Category::Libros);
    assert_eq!(hits[0].idioma, undaload_sources::Idioma::Castellano);
    assert_eq!(
        hits[0].torrent_url.as_deref(),
        Some(
            "https://archive.org/download/elingeniosohidal00cervrs/elingeniosohidal00cervrs_archive.torrent"
        )
    );
}

#[test]
fn wikimedia_commons_video_solo_https() {
    let json = r#"{
      "query": {
        "pages": {
          "1": {
            "title": "File:Ejemplo_Castellano.webm",
            "imageinfo": [{
              "url": "https://upload.wikimedia.org/wikipedia/commons/a/ab/Ejemplo_Castellano.webm",
              "descriptionurl": "https://commons.wikimedia.org/wiki/File:Ejemplo_Castellano.webm",
              "size": 9006874,
              "mime": "video/webm"
            }]
          },
          "2": {
            "title": "File:Inseguro.webm",
            "imageinfo": [{
              "url": "http://upload.wikimedia.org/inseguro.webm",
              "size": 100,
              "mime": "video/webm"
            }]
          }
        }
      }
    }"#;
    let hits = adaptadores::parsear(SourceKind::WikimediaCommons, json, "ejemplo").expect("wm");
    assert_eq!(hits.len(), 1, "solo URL https válida");
    assert_eq!(hits[0].category, Category::Movies);
    assert_eq!(hits[0].idioma, undaload_sources::Idioma::Castellano);
    assert!(
        hits[0]
            .descarga_directa
            .as_deref()
            .unwrap()
            .starts_with("https://")
    );
}

#[test]
fn linuxtracker_lee_su_buscador_y_sabe_si_hay_mas() {
    let pagina = include_str!("fixtures/linuxtracker_ubuntu.html");
    let hits = adaptadores::parsear(SourceKind::LinuxTracker, pagina, "ubuntu").expect("página");
    assert_eq!(hits.len(), 2);
    let ultima = &hits[1];
    assert_eq!(ultima.title, "ubuntu-26.10-desktop-amd64.iso");
    assert_eq!(ultima.category, Category::Programas);
    assert_eq!(ultima.category_code.as_deref(), Some("Ubuntu"));
    assert_eq!(
        ultima.infohash.unwrap().to_hex(),
        "def7006974f228ca39c44c806a0fb839a0469c97"
    );
    assert_eq!(
        ultima.torrent_url.as_deref(),
        Some(
            "https://rss.linuxtracker.org/download/def7006974f228ca39c44c806a0fb839a0469c97.torrent"
        )
    );
    assert_eq!(ultima.size, Some(6_657_199_308));
    assert_eq!(ultima.added, Some(1_792_022_400));
    assert_eq!((ultima.seeders, ultima.leechers), (Some(799), Some(80)));
    assert_eq!(hits[0].seeders, Some(9));

    let primera = "/torrents/?q=ubuntu";
    let recuento = adaptadores::contar(SourceKind::LinuxTracker, primera, pagina).expect("cuenta");
    assert_eq!((recuento.filas, recuento.total), (2, Some(175)));
    assert_eq!(
        adaptadores::siguiente(SourceKind::LinuxTracker, primera, None, 2, &recuento).as_deref(),
        Some("/torrents/?q=ubuntu&page=2")
    );
}

#[test]
fn que_linuxtracker_no_tenga_nada_no_es_que_este_rota() {
    let leer = |pagina| adaptadores::parsear(SourceKind::LinuxTracker, pagina, "x");
    assert!(
        leer(r#"<div class="empty-state"><strong>…</strong></div>"#)
            .unwrap()
            .is_empty()
    );
    assert!(leer("<html>otra cosa</html>").is_err());
}

// ---------------------------------------------------------------------------
// PeerTube, Wikisource, FOSS Torrents, Zenodo y NASA
// ---------------------------------------------------------------------------

const PEERTUBE: &str = include_str!("fixtures/peertube_busqueda.json");
const PEERTUBE_FICHA: &str = include_str!("fixtures/peertube_ficha.json");
const WIKISOURCE: &str = include_str!("fixtures/wikisource_quijote.json");
const FOSSTORRENTS: &str = include_str!("fixtures/fosstorrents_feed.xml");
const ZENODO: &str = include_str!("fixtures/zenodo_datos.json");
const NASA: &str = include_str!("fixtures/nasa_busqueda.json");
const NASA_COLECCION: &str = include_str!("fixtures/nasa_coleccion.json");

const NUEVAS: [SourceKind; 5] = [
    SourceKind::PeerTube,
    SourceKind::Wikisource,
    SourceKind::FossTorrents,
    SourceKind::Zenodo,
    SourceKind::Nasa,
];

#[test]
fn las_nuevas_no_se_rompen_con_cuerpos_vacios_o_corruptos() {
    for kind in NUEVAS {
        for cuerpo in ["", "{", "<html></html>", "\u{0}"] {
            let salida = adaptadores::parsear(kind, cuerpo, "x");
            assert!(salida.is_err(), "{kind:?} con {cuerpo:?}: {salida:?}");
        }
    }
}

#[test]
fn las_nuevas_solo_cubren_las_categorias_que_devuelven() {
    let casos: [(SourceKind, &str, &str); 5] = [
        (SourceKind::PeerTube, PEERTUBE, ""),
        (SourceKind::Wikisource, WIKISOURCE, ""),
        (SourceKind::FossTorrents, FOSSTORRENTS, ""),
        (SourceKind::Zenodo, ZENODO, ""),
        (SourceKind::Nasa, NASA, ""),
    ];
    for (kind, cuerpo, texto) in casos {
        let hits = adaptadores::parsear(kind, cuerpo, texto).expect("fixture");
        assert!(!hits.is_empty(), "{kind:?}");
        for categoria in Category::ALL {
            if (kind, categoria) == (SourceKind::Nasa, Category::Recursos) {
                // Sus fotos van en otra búsqueda, con su propia muestra.
                continue;
            }
            // Cubrir una categoría sin devolver nada de ella deja la fuente muda; devolverla sin
            // cubrirla la pierde.
            assert_eq!(
                adaptadores::cubre(kind, Some(categoria)),
                hits.iter().any(|h| h.category == categoria),
                "{kind:?} {categoria:?}"
            );
        }
        assert!(adaptadores::cubre(kind, None));
        for h in &hits {
            assert_eq!(h.source, kind);
            assert!(!h.title.is_empty());
            assert_eq!(h.infohash, None);
        }
    }
}

#[test]
fn peertube_busca_y_saca_los_enlaces_de_la_ficha() {
    use adaptadores::EnlacePeerTube;
    assert_eq!(
        adaptadores::rutas(SourceKind::PeerTube, "big buck", None),
        ["/api/v1/search/videos?search=big%20buck&count=30&nsfw=false"]
    );
    let hits = adaptadores::parsear(SourceKind::PeerTube, PEERTUBE, "").expect("peertube");
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].title, "Historia del Capitalismo");
    assert_eq!(hits[0].idioma, undaload_sources::Idioma::Castellano);
    // Al buscar no hay archivo: se pide al descargar.
    assert_eq!(hits[0].torrent_url, None);
    assert_eq!(hits[0].descarga_directa, None);
    let pagina = hits[0].source_url.as_deref().expect("página");
    assert_eq!(
        adaptadores::url_ficha(pagina).as_deref(),
        Some("https://video.anartist.org/api/v1/videos/2ea82d34-825a-423b-be22-4c4a535af69d")
    );
    for mala in [
        "http://video.anartist.org/videos/watch/2ea82d34-825a-423b-be22-4c4a535af69d",
        "https://u@video.anartist.org/videos/watch/2ea82d34-825a-423b-be22-4c4a535af69d",
        "https://video.anartist.org:8443/videos/watch/2ea82d34-825a-423b-be22-4c4a535af69d",
        "https://localhost/videos/watch/2ea82d34-825a-423b-be22-4c4a535af69d",
        "https://video.anartist.org/videos/watch/../../config",
    ] {
        assert_eq!(adaptadores::url_ficha(mala), None, "{mala}");
    }

    let enlaces = adaptadores::enlaces_de_ficha(PEERTUBE_FICHA).expect("ficha");
    assert_eq!(
        enlaces[..2],
        [
            EnlacePeerTube::Directa(
                "https://video.anartist.org/download/streaming-playlists/hls/videos/2ea82d34-825a-423b-be22-4c4a535af69d-1080-fragmented.mp4"
                    .to_owned()
            ),
            EnlacePeerTube::Torrent(
                "https://video.anartist.org/download/torrents/d557f002-0e2f-4d55-8410-9ac5ca06d499-1080-hls.torrent"
                    .to_owned()
            ),
        ]
    );
    assert!(matches!(&enlaces[2], EnlacePeerTube::Magnet(m) if m.contains("urn:btih:c34b349b")));

    let cerrado = PEERTUBE_FICHA.replace("\"downloadEnabled\": true", "\"downloadEnabled\": false");
    assert_eq!(
        adaptadores::enlaces_de_ficha(&cerrado),
        Err("Su autor no permite descargarlo".to_owned())
    );
    assert!(adaptadores::enlaces_de_ficha("{}").is_err());
    assert!(adaptadores::enlaces_de_ficha("no").is_err());
    // Un enlace sin cifrar no se ofrece.
    let sin_cifrar =
        r#"{"files":[{"resolution":{"id":720},"fileDownloadUrl":"http://x.org/v.mp4"}]}"#;
    assert!(adaptadores::enlaces_de_ficha(sin_cifrar).is_err());
    // Por encima de 1080 solo si no hay menos.
    let grandes = r#"{"files":[
        {"resolution":{"id":2160},"fileDownloadUrl":"https://x.org/2160.mp4"},
        {"resolution":{"id":0},"fileDownloadUrl":"https://x.org/audio.mp4"},
        {"resolution":{"id":1440},"fileDownloadUrl":"https://x.org/1440.mp4"}]}"#;
    assert_eq!(
        adaptadores::enlaces_de_ficha(grandes),
        Ok(vec![EnlacePeerTube::Directa(
            "https://x.org/1440.mp4".to_owned()
        )])
    );
}

#[test]
fn peertube_no_baja_un_video_sin_su_sonido() {
    use adaptadores::EnlacePeerTube;
    // Con una copia completa se elige esa, aunque haya otra mayor sin sonido.
    let mezcla = r#"{"files":[
        {"resolution":{"id":1080},"hasAudio":false,"hasVideo":true,"fileDownloadUrl":"https://x.org/mudo.mp4"},
        {"resolution":{"id":480},"hasAudio":true,"hasVideo":true,"fileDownloadUrl":"https://x.org/480.mp4"}]}"#;
    assert_eq!(
        adaptadores::enlaces_de_ficha(mezcla),
        Ok(vec![EnlacePeerTube::Directa(
            "https://x.org/480.mp4".to_owned()
        )])
    );
    let partido = r#"{"files":[
        {"resolution":{"id":1080},"hasAudio":false,"hasVideo":true,"fileDownloadUrl":"https://x.org/v.mp4"},
        {"resolution":{"id":0},"hasAudio":true,"hasVideo":false,"fileDownloadUrl":"https://x.org/a.mp4"}]}"#;
    assert!(adaptadores::enlaces_de_ficha(partido).is_err());
    // Si el vídeo es mudo de origen, se baja.
    let mudo = r#"{"files":[{"resolution":{"id":720},"hasAudio":false,"hasVideo":true,"fileDownloadUrl":"https://x.org/v.mp4"}]}"#;
    assert!(adaptadores::enlaces_de_ficha(mudo).is_ok());
}

#[test]
fn wikisource_da_la_pagina_del_libro_y_no_la_de_sus_capitulos() {
    let hits = adaptadores::parsear(SourceKind::Wikisource, WIKISOURCE, "").expect("wikisource");
    assert_eq!(hits.len(), 2, "la subpágina se descarta");
    assert_eq!(hits[0].title, "Don Quijote de la Mancha");
    assert_eq!(
        hits[0].source_url.as_deref(),
        Some("https://es.wikisource.org/wiki/Don_Quijote_de_la_Mancha")
    );
    // El EPUB lo pide la persona desde esa página: su servidor no quiere programas.
    assert!(hits[0].descarga_directa.is_none());
    let saturada = r#"{"error":{"info":"Search is currently too busy. Please try again later."}}"#;
    let error = adaptadores::parsear(SourceKind::Wikisource, saturada, "").expect_err("saturada");
    assert!(error.contains("too busy"), "{error}");
}

#[test]
fn fosstorrents_filtra_en_local_y_distingue_juegos() {
    assert_eq!(
        adaptadores::rutas(SourceKind::FossTorrents, "blender", None),
        ["/feed/torrents.xml"]
    );
    assert_eq!(
        adaptadores::ttl_feed(SourceKind::FossTorrents),
        Some(std::time::Duration::from_secs(24 * 60 * 60))
    );
    let todos = adaptadores::parsear(SourceKind::FossTorrents, FOSSTORRENTS, "").expect("feed");
    assert_eq!(todos.len(), 3);
    assert_eq!(todos[0].category, Category::Games);
    assert_eq!(todos[1].category, Category::Programas);
    let blender =
        adaptadores::parsear(SourceKind::FossTorrents, FOSSTORRENTS, "blender").expect("feed");
    assert_eq!(blender.len(), 1);
    assert_eq!(
        blender[0].torrent_url.as_deref(),
        Some("https://fosstorrents.com/direct-files/blender-5.2.6-windows-x64.msi.torrent")
    );
    // El `guid` de 64 cifras no es un infohash: no se puede construir un magnet con él.
    let mut hit = blender[0].clone();
    hit.ensure_magnet();
    assert_eq!(hit.magnet, None);
}

#[test]
fn zenodo_enlaza_los_archivos_abiertos_con_su_licencia() {
    let hits = adaptadores::parsear(SourceKind::Zenodo, ZENODO, "").expect("zenodo");
    // Un archivo, los tres mayores de cinco, y nada del registro cerrado.
    assert_eq!(hits.len(), 4);
    assert!(hits[0].title.ends_with("· cc-zero"), "{}", hits[0].title);
    assert_eq!(hits[0].size, Some(12_646));
    assert_eq!(hits[0].category_code.as_deref(), Some("cc-zero"));
    assert!(hits[0].descarga_directa.as_deref().is_some_and(|u| {
        u.starts_with("https://zenodo.org/records/20674/files/2010_Cuba")
            && u.ends_with(".sav?download=1")
    }));
    assert_eq!(hits[1].size, Some(70_815_780));
    assert!(
        hits[1].title.contains(".glb · cc-by-nc-sa-4.0"),
        "{}",
        hits[1].title
    );
    assert_eq!(
        adaptadores::rutas(SourceKind::Zenodo, "apollo (11)", None),
        ["/api/records?q=apollo%20AND%20%5C%2811%5C%29&type=dataset&size=25"]
    );
}

#[test]
fn nasa_saca_el_video_original_de_su_coleccion() {
    let hits = adaptadores::parsear(SourceKind::Nasa, NASA, "").expect("nasa");
    assert_eq!(hits.len(), 2);
    let pagina = hits[0].source_url.as_deref().expect("página");
    assert_eq!(
        adaptadores::url_coleccion(pagina).as_deref(),
        Some(
            "https://images-assets.nasa.gov/video/NDTV000908_Apollo_Digest_Series_Spacecraft%20for%20Apollo/collection.json"
        )
    );
    assert_eq!(
        adaptadores::url_coleccion("https://images.nasa.gov/details/a/b"),
        None
    );
    assert_eq!(
        adaptadores::url_coleccion("https://otro.example/details/a"),
        None
    );
    let video = adaptadores::video_de_coleccion(NASA_COLECCION).expect("vídeo");
    assert_eq!(
        video,
        "https://images-assets.nasa.gov/video/NDTV000908_Apollo_Digest_Series_Spacecraft%20for%20Apollo/NDTV000908_Apollo_Digest_Series_Spacecraft%20for%20Apollo~orig.mp4"
    );
    // Sin original, la mayor copia; lo de otro servidor no se baja.
    assert_eq!(
        adaptadores::video_de_coleccion(
            r#"["http://images-assets.nasa.gov/video/a/a~preview.mp4","http://images-assets.nasa.gov/video/a/a~large.mp4"]"#
        )
        .as_deref(),
        Some("https://images-assets.nasa.gov/video/a/a~large.mp4")
    );
    for malo in [
        "[]",
        "{}",
        r#"["http://otro.example/a~orig.mp4"]"#,
        r#"["http://images-assets.nasa.gov.otro.example/a~orig.mp4"]"#,
    ] {
        assert_eq!(adaptadores::video_de_coleccion(malo), None, "{malo}");
    }
}

// ---------------------------------------------------------------------------
// Arreglos
// ---------------------------------------------------------------------------

#[test]
fn internet_archive_busca_tambien_audio() {
    for categoria in [None, Some(Category::Music)] {
        let ruta = adaptadores::rutas(SourceKind::InternetArchive, "quijote", categoria);
        let consulta = undaload_sources::magnet::decode_component(&ruta[0]);
        assert!(consulta.contains("mediatype:audio"), "{consulta}");
    }
}

#[test]
fn openlibrary_pide_solo_lo_publico() {
    let ruta = adaptadores::rutas(SourceKind::OpenLibrary, "quijote", None);
    assert!(
        ruta[0].starts_with("/search.json?q=quijote%20ebook_access%3Apublic&language=spa"),
        "{ruta:?}"
    );
}

#[test]
fn commons_distingue_el_ogg_de_video_del_de_audio() {
    let json = r#"{"query":{"pages":{
        "1":{"title":"File:Peli.ogv","imageinfo":[{"url":"https://upload.wikimedia.org/a.ogv","mime":"application/ogg","mediatype":"VIDEO"}]},
        "2":{"title":"File:Disco.ogg","imageinfo":[{"url":"https://upload.wikimedia.org/b.ogg","mime":"application/ogg","mediatype":"AUDIO"}]}
    }}}"#;
    let hits = adaptadores::parsear(SourceKind::WikimediaCommons, json, "").expect("commons");
    let mut vistos: Vec<_> = hits
        .iter()
        .map(|h| (h.title.as_str(), h.category))
        .collect();
    vistos.sort_by_key(|(titulo, _)| *titulo);
    assert_eq!(
        vistos,
        [
            ("Disco.ogg", Category::Music),
            ("Peli.ogv", Category::Movies)
        ]
    );
}

#[test]
fn commons_pide_audio_al_buscar_musica_y_video_en_lo_demas() {
    let consulta = |categoria| {
        let ruta = adaptadores::rutas(SourceKind::WikimediaCommons, "beethoven", categoria);
        undaload_sources::magnet::decode_component(&ruta[0])
    };
    assert!(consulta(Some(Category::Music)).contains("filetype:audio beethoven"));
    for categoria in [None, Some(Category::Movies), Some(Category::Otros)] {
        assert!(consulta(categoria).contains("filetype:video beethoven"));
    }
    assert!(consulta(None).contains("mediatype"));
    assert!(adaptadores::cubre(
        SourceKind::WikimediaCommons,
        Some(Category::Music)
    ));
}

#[test]
fn kiwix_busca_en_su_catalogo_y_da_el_torrent() {
    let buscar =
        |texto| adaptadores::parsear(SourceKind::Kiwix, KIWIX, texto).expect("catálogo entendido");
    let hits = buscar("wikipedia");
    // Primero en español, luego en inglés y después lo demás, venga como venga.
    assert_eq!(
        hits.iter().map(|h| h.title.as_str()).collect::<Vec<_>>(),
        [
            "Wikipedia Médica (completa)",
            "Wikipedia Médica (sin imágenes)",
            "Wikipedia 100 (completa)",
            "Wikipédia (completa, fra)",
        ]
    );
    let medica = &hits[0];
    assert_eq!(medica.category, Category::Libros);
    assert_eq!(medica.idioma, undaload_sources::Idioma::Castellano);
    assert_eq!(medica.category_code.as_deref(), Some("ZIM · se lee aquí"));
    assert_eq!(
        medica.torrent_url.as_deref(),
        Some(
            "https://lb.download.kiwix.org/zim/wikipedia/wikipedia_es_medicine_maxi_2026-10.zim.torrent"
        )
    );
    assert_eq!(
        medica.source_url.as_deref(),
        Some("https://browse.library.kiwix.org/content/wikipedia_es_medicine_maxi_2026-10")
    );
    assert_eq!(medica.size, Some(468_835_328));
    assert!(medica.added.is_some());

    // Todas las palabras, sin mirar tildes; una suelta que solo esté en el resumen no basta.
    assert_eq!(buscar("wikipedia medica").len(), 2);
    assert!(buscar("enciclopedia").is_empty());
    assert!(buscar("wikipedia quijote").is_empty());
    assert!(buscar("").is_empty());
}

#[test]
fn kiwix_no_sigue_direcciones_ajenas_ni_traga_basura() {
    for adjunto in [
        "https://otro.example/zim/a.zim.meta4",
        "https://lb.download.kiwix.org/zim/../a.zim.meta4",
        "https://lb.download.kiwix.org/zim/a.zim?x=.meta4",
        "https://lb.download.kiwix.org/zim/a.exe",
    ] {
        let feed = format!(
            "<feed><entry><title>Ejemplo</title><link rel=\"http://opds-spec.org/acquisition/open-access\" href=\"{adjunto}\"/></entry></feed>"
        );
        // Si no se entiende ninguno, ha cambiado: decir que no hay nada lo escondería.
        let error = adaptadores::parsear(SourceKind::Kiwix, &feed, "ejemplo").expect_err(adjunto);
        assert!(error.contains("ha cambiado"), "{error}");
    }
    // Desde diciembre de 2026 enlaza el archivo; antes, su `.meta4`.
    let hoy = KIWIX.replace(".zim.meta4", ".zim");
    assert_ne!(hoy, KIWIX);
    assert_eq!(
        adaptadores::parsear(SourceKind::Kiwix, &hoy, "wikipedia").expect("de hoy"),
        adaptadores::parsear(SourceKind::Kiwix, KIWIX, "wikipedia").expect("de antes")
    );
    assert!(adaptadores::parsear(SourceKind::Kiwix, "<html>no</html>", "x").is_err());
    assert!(adaptadores::parsear(SourceKind::Kiwix, "", "x").is_err());
    assert_eq!(
        adaptadores::rutas(SourceKind::Kiwix, "lo que sea", None),
        ["/catalog/v2/entries?count=-1"]
    );
}

#[test]
fn linuxtracker_pregunta_a_su_buscador() {
    assert_eq!(
        adaptadores::rutas(SourceKind::LinuxTracker, "linux mint", None),
        ["/torrents/?q=linux%20mint"]
    );
}

fn distribucion(nombre: &str) -> &'static sistemas::Distribucion {
    sistemas::DISTRIBUCIONES
        .iter()
        .find(|d| d.nombre == nombre)
        .expect("distribución")
}

fn torrents(nombre: &str, grabacion: &str, texto: &str) -> Vec<SearchHit> {
    let d = distribucion(nombre);
    let ruta = match nombre {
        "Ubuntu" => "/26.10/",
        _ => d.rutas[0],
    };
    sistemas::parse(d, ruta, grabacion, texto).expect("se entiende")
}

#[test]
fn cada_distribucion_da_sus_torrents_oficiales() {
    let casos = [
        (
            "Fedora",
            include_str!("fixtures/sistemas_fedora.xml"),
            "workstation 44",
            "https://torrent.fedoraproject.org/torrents/Fedora-Workstation-Live-x86_64-44.torrent",
        ),
        (
            "Debian",
            include_str!("fixtures/sistemas_debian_sumas.txt"),
            "debian dvd",
            "https://cdimage.debian.org/debian-cd/current/amd64/bt-cd/debian-13.8.0-amd64-DVD-1.iso.torrent",
        ),
        (
            "Ubuntu",
            include_str!("fixtures/sistemas_ubuntu_lista.html"),
            "ubuntu desktop",
            "https://releases.ubuntu.com/26.10/ubuntu-26.10-desktop-amd64.iso.torrent",
        ),
        (
            "Arch Linux",
            include_str!("fixtures/sistemas_arch.json"),
            "arch linux",
            "https://archlinux.org/releng/releases/2026.12.01/torrent/",
        ),
        (
            "openSUSE",
            include_str!("fixtures/sistemas_opensuse.html"),
            "opensuse",
            "https://download.opensuse.org/distribution/openSUSE-stable/offline/Leap-16.1-offline-installer-x86_64.install.iso.torrent",
        ),
    ];
    for (nombre, grabacion, texto, esperado) in casos {
        let hits = torrents(nombre, grabacion, texto);
        let urls: Vec<&str> = hits
            .iter()
            .filter_map(|h| h.torrent_url.as_deref())
            .collect();
        assert_eq!(urls, [esperado], "{nombre}");
        assert_eq!(hits[0].source, SourceKind::Sistemas);
        assert_eq!(hits[0].category, Category::Programas);
        assert!(
            torrents(nombre, grabacion, "big buck bunny").is_empty(),
            "{nombre}"
        );
        assert!(torrents(nombre, grabacion, " ").is_empty(), "{nombre}");
    }
}

#[test]
fn sistemas_no_sigue_enlaces_ajenos_ni_nombres_raros() {
    let listado = "aa  ../../etc/x.iso.torrent\nbb  https://malo.example/y.iso.torrent\ncc  .oculto.torrent\n";
    assert!(torrents("Debian", listado, "debian").is_empty());
    let rss = "<rss><channel><item><title>Fedora falsa</title>\
               <link>https://malo.example/f.torrent</link></item></channel></rss>";
    assert!(torrents("Fedora", rss, "fedora").is_empty());
    let arch = r#"{"releases":[{"available":true,"version":"1","release_date":"2026-01-01","torrent_url":"//malo.example/a"}]}"#;
    assert!(torrents("Arch Linux", arch, "arch").is_empty());
    for nombre in ["Fedora", "Arch Linux"] {
        let d = distribucion(nombre);
        assert!(
            sistemas::parse(d, d.rutas[0], "<<<", "linux").is_err(),
            "{nombre}"
        );
    }
}

#[test]
fn ubuntu_mira_la_version_mas_nueva_y_la_ultima_de_soporte_largo() {
    let indice = include_str!("fixtures/sistemas_ubuntu_indice.html");
    let d = distribucion("Ubuntu");
    assert_eq!(sistemas::siguientes(d, "/", indice), ["/26.10/", "/26.04/"]);
    assert!(sistemas::siguientes(d, "/26.10/", indice).is_empty());
    assert!(sistemas::siguientes(distribucion("Debian"), "/", indice).is_empty());
}

#[test]
fn hugging_face_solo_ofrece_modelos_libres_y_sin_formulario() {
    let grabado = include_str!("fixtures/huggingface_busqueda.json");
    let proyectos = abierto::parse_busqueda(SourceKind::HuggingFace, grabado).unwrap();
    assert_eq!(proyectos.len(), 2);
    assert!(
        proyectos
            .iter()
            .all(|p| p.licencia.as_deref() == Some("apache-2.0"))
    );

    let sha = "a".repeat(40);
    let modelo = |gated: &str, licencia: &str| {
        format!(r#"{{"id":"a/b","gated":{gated},"sha":"{sha}","tags":["license:{licencia}"]}}"#)
    };
    let lista = format!(
        "[{},{},{},{},{}]",
        modelo("\"auto\"", "mit"),
        modelo("\"manual\"", "mit"),
        modelo("false", "llama3.3"),
        modelo("false", "other"),
        r#"{"id":"../b","gated":false,"sha":"x","tags":["license:mit"]}"#,
    );
    assert!(
        abierto::parse_busqueda(SourceKind::HuggingFace, &lista)
            .unwrap()
            .is_empty()
    );
    assert!(
        abierto::parse_busqueda(SourceKind::HuggingFace, "[]")
            .unwrap()
            .is_empty()
    );
    assert!(abierto::parse_busqueda(SourceKind::HuggingFace, "<html>").is_err());
}

#[test]
fn un_modelo_se_baja_fijado_a_su_revision_y_con_su_huella() {
    let grabado = include_str!("fixtures/huggingface_busqueda.json");
    let p = abierto::parse_busqueda(SourceKind::HuggingFace, grabado)
        .unwrap()
        .into_iter()
        .find(|p| p.nombre == "SmolLM2-135M-Instruct-GGUF")
        .unwrap();
    assert!(abierto::ruta_version(&p).ends_with(&format!("/tree/{}?recursive=true", p.rama)));
    let arbol = include_str!("fixtures/huggingface_arbol.json");
    let version = abierto::parse_version(&p, arbol).unwrap().unwrap();
    // Solo los pesos, que son los que llevan SHA-256.
    assert!(version.archivos.iter().all(|a| a.nombre.ends_with(".gguf")));
    assert!(
        version
            .archivos
            .iter()
            .all(|a| a.sha256.as_deref().is_some_and(|h| h.len() == 64))
    );
    let elegido = abierto::para_este_mac(&p, &version).unwrap();
    assert_eq!(elegido.nombre, "SmolLM2-135M-Instruct-Q4_K_M.gguf");
    assert_eq!(version.archivos[0], *elegido, "el recomendado va primero");
    assert!(elegido.url.contains(&format!("/resolve/{}/", p.rama)));
    assert!(abierto::codigo_fuente(&p, Some(&version)).is_none());

    let hostil = format!(
        r#"[{{"path":"../x.gguf","lfs":{{"oid":"{}"}}}},{{"path":"y.gguf","oid":"abc"}}]"#,
        "b".repeat(64)
    );
    assert_eq!(abierto::parse_version(&p, &hostil).unwrap(), None);
}

#[test]
fn de_un_modelo_troceado_o_con_varios_iguales_elige_la_persona() {
    let p = abierto::parse_busqueda(
        SourceKind::HuggingFace,
        include_str!("fixtures/huggingface_busqueda.json"),
    )
    .unwrap()
    .remove(0);
    let arbol = |rutas: &[&str]| {
        let entradas: Vec<String> = rutas
            .iter()
            .map(|r| format!(r#"{{"path":"{r}","lfs":{{"oid":"{}"}}}}"#, "c".repeat(64)))
            .collect();
        abierto::parse_version(&p, &format!("[{}]", entradas.join(",")))
            .unwrap()
            .unwrap()
    };
    let elegido =
        |rutas: &[&str]| abierto::para_este_mac(&p, &arbol(rutas)).map(|a| a.nombre.clone());
    assert_eq!(
        elegido(&["m-00001-of-00002.gguf", "mmproj-Q4_K_M.gguf"]),
        None
    );
    assert_eq!(elegido(&["a.safetensors", "b.safetensors"]), None);
    // El de la raíz antes que el de una carpeta.
    assert_eq!(
        elegido(&["otro/m-Q4_K_M.gguf", "m-Q4_K_M.gguf"]).as_deref(),
        Some("m-Q4_K_M.gguf")
    );
}

#[test]
fn homebrew_solo_busca_en_su_lista_de_programas_libres() {
    assert_eq!(homebrew::rutas_busqueda("vlc"), ["/api/cask/vlc.json"]);
    // Sin tildes también.
    assert_eq!(
        homebrew::rutas_busqueda("mensajeria privada"),
        ["/api/cask/signal.json"]
    );
    assert!(homebrew::rutas_busqueda("photoshop").is_empty());
    assert!(homebrew::rutas_busqueda("  ").is_empty());

    let ficha = include_str!("fixtures/homebrew_cask_vlc.json");
    let p = abierto::parse_busqueda(SourceKind::Homebrew, ficha)
        .unwrap()
        .remove(0);
    assert_eq!(
        (p.nombre.as_str(), p.licencia.as_deref()),
        ("VLC", Some("GPL-2.0"))
    );
    assert_eq!(abierto::ruta_version(&p), "/api/cask/vlc.json");
    assert!(abierto::codigo_fuente(&p, None).is_none());
    let version = abierto::parse_version(&p, ficha).unwrap().unwrap();
    assert_eq!(version.etiqueta, "3.0.24");
    let adjunto = abierto::para_este_mac(&p, &version).unwrap();
    assert_eq!(adjunto.nombre, "vlc-3.0.24-arm64.dmg");
    assert!(adjunto.sha256.is_some());

    // Sin huella, retirado, por http, con otro formato o de fuera de la lista, nada.
    for malo in [
        ficha.replace("\"sha256\": \"", "\"sha256\": \"no_check"),
        ficha.replace("\"deprecated\": false", "\"deprecated\": true"),
        ficha.replace("\"disabled\": false", "\"disabled\": true"),
        ficha.replace("https://get", "http://get"),
        ficha.replace("arm64.dmg", "arm64.pkg"),
        ficha.replace("\"token\": \"vlc\"", "\"token\": \"otro\""),
    ] {
        assert_ne!(malo, ficha);
        assert!(
            abierto::parse_busqueda(SourceKind::Homebrew, &malo)
                .unwrap()
                .is_empty(),
            "{malo}"
        );
    }
    assert!(abierto::parse_busqueda(SourceKind::Homebrew, "{}").is_err());
}

#[test]
fn las_fuentes_de_catalogo_no_meten_ruido_en_una_busqueda_general() {
    for kind in [SourceKind::HuggingFace, SourceKind::Homebrew] {
        assert!(!adaptadores::cubre(kind, None), "{kind:?}");
    }
    assert!(adaptadores::cubre(
        SourceKind::HuggingFace,
        Some(Category::Modelos)
    ));
    assert!(adaptadores::cubre(
        SourceKind::Homebrew,
        Some(Category::Programas)
    ));
    assert!(adaptadores::cubre(SourceKind::Sistemas, None));
    assert!(!adaptadores::cubre(
        SourceKind::Sistemas,
        Some(Category::Movies)
    ));
}

#[test]
fn una_busqueda_cualquiera_no_molesta_a_las_distribuciones() {
    let preguntadas = |texto: &str, categoria| -> Vec<&str> {
        sistemas::a_preguntar(texto, categoria)
            .iter()
            .map(|d| d.nombre)
            .collect()
    };
    for texto in ["big buck bunny", "ali", "live", "server", ""] {
        assert!(preguntadas(texto, None).is_empty(), "{texto}");
    }
    assert_eq!(preguntadas("debian netinst", None), ["Debian"]);
    assert_eq!(preguntadas("tumbleweed", None), ["openSUSE"]);
    assert_eq!(preguntadas("kali linux", None), ["Kali Linux"]);
    // Ubuntu tiene dos servidores: el de ARM va aparte.
    assert_eq!(preguntadas("linux", None).len(), 7);
    assert_eq!(preguntadas("blender", Some(Category::Programas)).len(), 7);
    // Solo palabras enteras: «ali» no es Kali.
    let lista = "aa  kali-linux-2026.3-live-amd64.iso.torrent\n";
    let d = distribucion("Kali Linux");
    assert!(
        sistemas::parse(d, d.rutas[0], lista, "ali")
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        sistemas::parse(d, d.rutas[0], lista, "kali live")
            .unwrap()
            .len(),
        1
    );
}

// Plataformas de vídeo y audio. Los cuerpos son sintéticos, con la forma que daba cada una el
// 22-dic-2026.
