//! Tests de integración de la capa de fuentes: fixtures de APIs reales grabadas y la
//! interfaz pública (rank, health, magnet, hash) a través de la API del crate.
//!
//! Fixtures grabadas el 20-dic-2026 contra los endpoints reales:
//! - `openface.co/api/v1/repos?q=flux&limit=3` — repos de modelos con manifiestos.

use undaload_encierro as _;

use serde_json::Value;
use undaload_sources::{category::Category, hash, hit, rank, source::SourceKind};

const OPENFACE: &str = include_str!("fixtures/openface_repos_flux.json");

fn json(text: &str) -> Value {
    serde_json::from_str(text).expect("fixture JSON válido")
}

fn hex40(value: &str) -> bool {
    value.len() == 40 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

fn hit(title: &str, source: SourceKind, category: Category) -> hit::SearchHit {
    hit::SearchHit {
        title: title.to_owned(),
        source,
        category,
        category_code: None,
        infohash: None,
        magnet: None,
        torrent_url: None,
        descarga_directa: None,
        idioma: undaload_sources::Idioma::NoDice,
        trackers: vec![],
        size: None,
        seeders: None,
        leechers: None,
        file_count: None,
        grabs: None,
        added: None,
        imdb_id: None,
        sha256s: vec![],
        quality: None,
        source_url: None,
        private: false,
        trusted: None,
        tambien_en: vec![],
        video: None,
        procedencia: Default::default(),
    }
}

// ---------------------------------------------------------------------------
// Fixtures de APIs reales
// ---------------------------------------------------------------------------

#[test]
fn fixture_openface_tiene_manifiestos_de_repos() {
    let root = json(OPENFACE);
    for key in [
        "items",
        "count",
        "total",
        "page",
        "limit",
        "total_pages",
        "offset",
        "facets",
    ] {
        assert!(
            root.get(key).is_some(),
            "openface: falta la clave raíz {key}"
        );
    }
    let items = root["items"].as_array().expect("items array");
    assert!(!items.is_empty(), "la búsqueda flux devuelve repos");

    for item in items {
        let m = &item["manifest"];
        assert_eq!(
            m["schema_version"].as_str().expect("schema_version"),
            "openface.manifest.v1"
        );
        let repo = m["repo_id"].as_str().expect("repo_id");
        assert!(
            repo.contains('/') && !repo.starts_with('/'),
            "repo_id org/nombre: {repo}"
        );
        assert_eq!(m["repo_type"].as_str().expect("repo_type"), "model");
        let revision = m["revision"].as_str().expect("revision");
        assert!(!revision.is_empty(), "revision no vacía");
        if revision.len() == 40 {
            assert!(hex40(revision), "revision de 40 caracteres es hex");
        }
        assert!(
            m["upstream_url"]
                .as_str()
                .expect("upstream_url")
                .starts_with("https://"),
            "upstream_url es https"
        );
        assert!(!m["license"].as_str().expect("license").is_empty());
        assert!(m["tier"].as_i64().expect("tier") >= 0);
        assert!(
            !m["tags"].as_array().expect("tags").is_empty(),
            "tags no vacío"
        );
    }
}

// ---------------------------------------------------------------------------
// Interfaz pública
// ---------------------------------------------------------------------------

#[test]
fn rank_score_usa_los_cuatro_componentes() {
    let now = 1_797_000_000;
    let mut perfect = hit(
        "The Witch (2021) 1080p",
        SourceKind::Torznab,
        Category::Movies,
    );
    perfect.seeders = Some(500);
    perfect.added = Some(now);

    let scored = rank::score(
        &perfect,
        "the witch",
        1.0,
        now,
        &rank::RankConfig::default(),
        None,
    );
    assert!(
        (scored.score.relevance - 1.0).abs() < 1e-9,
        "relevance cobertura total"
    );
    assert!((scored.score.swarm - 1.0).abs() < 1e-9, "swarm saturado");
    assert!(
        (scored.score.freshness - 1.0).abs() < 1e-9,
        "frescura recién subida"
    );
    assert!(
        (scored.score.total - 1.0).abs() < 1e-9,
        "0.5+0.3+0.1+0.1 = 1.0"
    );

    // Componentes sueltos.
    assert!((rank::relevance("the witch", "The Witch (2021) 1080p") - 1.0).abs() < 1e-9);
    assert!(
        rank::relevance("the witch", "Dune Part Two") < 0.5,
        "sin cobertura"
    );
    assert!((rank::swarm_health(Some(500), 500.0) - 1.0).abs() < 1e-9);
    assert!(rank::swarm_health(Some(0), 500.0).abs() < 1e-9);
    assert!((rank::freshness(Some(now), now, 90.0) - 1.0).abs() < 1e-9);
}

#[test]
fn hash_hex_base32_y_dispatch() {
    let hex = "536a1a49b03b7c2cd3310bcf9dc1307ac8e32c8c";
    let h = hash::InfoHash::from_hex(hex).unwrap();
    assert_eq!(h.to_hex(), hex);
    assert_eq!(hash::InfoHash::parse(hex), Some(h));

    // 32 «A» = 160 bits a cero → infohash nulo.
    let zero = hash::InfoHash::from_base32(&"A".repeat(32)).expect("base32");
    assert!(zero.is_zero());
    assert_eq!(zero.to_hex(), "0".repeat(40));
    assert_eq!(hash::InfoHash::parse(&"A".repeat(32)), Some(zero));

    // Longuras incorrectas → None.
    assert!(hash::InfoHash::parse("corto").is_none());
    assert!(hash::InfoHash::from_base32(&"A".repeat(31)).is_none());
}
