//! Las fuentes de material, tesis, sistemas y Android, con respuestas grabadas y recortadas. Las
//! pruebas en vivo (`#[ignore]`) preguntan por contenido libre.

use undaload_encierro as _;

use std::sync::Arc;
use std::time::Duration;

use undaload_sources::adaptadores::{self, abiertas, polyhaven, sistemas};
use undaload_sources::android;
use undaload_sources::category::{Category, Recurso};
use undaload_sources::health::HealthBoard;
use undaload_sources::hit::SearchHit;
use undaload_sources::net::client::SourceClientConfig;
use undaload_sources::net::{
    Cache, DohResolver, HttpTransport as _, PacerConfig, Request, ReqwestTransport, RetryPolicy,
    Singleflight, SnapshotStore, SourceClient,
};
use undaload_sources::procedencia::{Uso, uso};
use undaload_sources::source::SourceKind;

fn clase(hit: &SearchHit) -> Option<Recurso> {
    Recurso::de(hit.category_code.as_deref())
}

#[test]
fn ambientcg_baja_la_de_2k_y_solo_de_su_casa() {
    let cuerpo = include_str!("fixtures/ambientcg-v3-wood.json");
    let hits = adaptadores::parsear(SourceKind::AmbientCg, cuerpo, "wood").expect("se entiende");
    let titulos: Vec<&str> = hits.iter().map(|h| h.title.as_str()).collect();
    assert_eq!(titulos, ["Wood 099 · 2K-JPG", "Wood 098 · 2K-JPG"]);
    let madera = &hits[0];
    assert_eq!(madera.category, Category::Recursos);
    assert_eq!(clase(madera), Some(Recurso::Textura));
    assert_eq!(madera.size, Some(7_562_357));
    assert_eq!(madera.procedencia.licencia.as_deref(), Some("CC0-1.0"));
    assert!(madera.procedencia.miniatura.is_some());
    assert_eq!(clase(&hits[1]), Some(Recurso::Textura));
    for hit in &hits {
        assert!(
            hit.descarga_directa
                .as_deref()
                .is_some_and(|url| url.starts_with("https://ambientcg.com/get?file="))
        );
        assert_eq!(hit.procedencia.licencia.as_deref(), Some("CC0-1.0"));
    }
    assert_eq!(hits[1].size, Some(16_844_071));
}

#[test]
fn polyhaven_filtra_su_catalogo_y_dice_de_donde_sale() {
    let cuerpo = include_str!("fixtures/polyhaven_assets.json");
    let buscar = |texto: &str| {
        adaptadores::parsear(SourceKind::PolyHaven, cuerpo, texto).expect("se entiende")
    };
    let pared = buscar("brick wall");
    assert_eq!(pared.len(), 1);
    assert_eq!(
        pared[0].procedencia.autor.as_deref(),
        Some("Autora de Ejemplo en Poly Haven")
    );
    assert_eq!(clase(&pared[0]), Some(Recurso::Textura));
    // Por sus etiquetas, y sin autores se dice la casa.
    let amanecer = buscar("sunset");
    assert_eq!(amanecer[0].title, "Dawn Field");
    assert_eq!(amanecer[0].procedencia.autor.as_deref(), Some("Poly Haven"));
    assert!(buscar("marble").is_empty());
    assert_eq!(
        polyhaven::ruta_de_archivos("https://polyhaven.com/a/dawn_field").as_deref(),
        Some("/files/dawn_field")
    );
    assert_eq!(
        polyhaven::ruta_de_archivos("https://polyhaven.com/a/../x"),
        None
    );
}

#[test]
fn polyhaven_da_el_panorama_o_el_modelo_entero() {
    let panorama = polyhaven::archivos(include_str!("fixtures/polyhaven_hdri.json"));
    assert_eq!(panorama.len(), 1);
    assert_eq!(panorama[0].ruta, "dawn_field_2k.hdr");
    assert_eq!(panorama[0].huella.as_ref().map(String::len), Some(32));

    let cuerpo = include_str!("fixtures/polyhaven_modelo.json");
    let mut rutas: Vec<String> = polyhaven::archivos(cuerpo)
        .into_iter()
        .map(|a| a.ruta)
        .collect();
    // El principal va delante; el orden de lo que incluye no importa.
    assert_eq!(rutas.first().map(String::as_str), Some("armchair_2k.gltf"));
    rutas.sort_unstable();
    assert_eq!(
        rutas,
        [
            "armchair.bin",
            "armchair_2k.gltf",
            "textures/armchair_diff_2k.jpg"
        ]
    );
    // Un archivo que se saldría de su carpeta, o de otro servidor, deja el modelo sin ofrecer.
    for malo in [
        cuerpo.replace("\"armchair.bin\":", "\"../armchair.bin\":"),
        cuerpo.replace("\"armchair.bin\":", "\"/etc/armchair.bin\":"),
        cuerpo.replace(
            "https://dl.polyhaven.org/file/ph-assets/Models/gltf/4k",
            "https://otro.example.org",
        ),
    ] {
        assert!(polyhaven::archivos(&malo).is_empty());
    }
}

#[test]
fn smithsonian_junta_los_archivos_de_cada_objeto() {
    let cuerpo = include_str!("fixtures/smithsonian.json");
    let hits = adaptadores::parsear(SourceKind::Smithsonian, cuerpo, "x").expect("se entiende");
    let vistos: Vec<(&str, &str)> = hits
        .iter()
        .map(|h| {
            (
                h.title.as_str(),
                h.descarga_directa.as_deref().expect("descarga"),
            )
        })
        .collect();
    assert_eq!(
        vistos,
        [
            (
                "Mammoth skull · escaneo 3D GLB",
                "https://3d-api.si.edu/content/document/3d_package:aaa/mamut-medium.glb"
            ),
            (
                "Crab · escaneo 3D USDZ",
                "https://3d-api.si.edu/content/document/3d_package:bbb/crab.usdz"
            ),
        ]
    );
}

#[test]
fn modrinth_dice_juego_version_cargador_y_licencia_y_solo_abre() {
    let cuerpo = include_str!("fixtures/modrinth.json");
    let hits = adaptadores::parsear(SourceKind::Modrinth, cuerpo, "sodium").expect("se entiende");
    assert_eq!(
        hits[0].title,
        "Sodium · Mod de Minecraft 26.4 · Fabric, NeoForge"
    );
    assert!(hits.iter().all(|h| h.descarga_directa.is_none()
        && h.torrent_url.is_none()
        && h.source_url.is_some()));
    assert_eq!(uso(hits[0].procedencia.licencia.as_deref()), Uso::Otra);
    assert_eq!(uso(hits[1].procedencia.licencia.as_deref()), Uso::Reservado);
}

#[test]
fn openaire_descarga_solo_el_pdf_con_licencia() {
    let cuerpo = include_str!("fixtures/openaire.json");
    let hits = adaptadores::parsear(SourceKind::OpenAire, cuerpo, "x").expect("se entiende");
    assert_eq!(hits[0].title, "Migración y asilo en el sur (2025)");
    assert_eq!(
        hits[0].descarga_directa.as_deref(),
        Some("https://repositorio.example.org/tesis.pdf")
    );
    assert_eq!(
        hits[0].procedencia.doi.as_deref(),
        Some("10.5281/zenodo.1234")
    );
    assert_eq!(
        hits[0].procedencia.autor.as_deref(),
        Some("Pérez, Ana; Gómez, Luis")
    );
    assert_eq!(hits[1].title, "Solo ficha");
    assert_eq!(hits[1].descarga_directa, None);
    assert_eq!(hits[1].procedencia.licencia, None);
}

#[test]
fn mutopia_da_la_partitura_y_el_midi_con_su_licencia() {
    let cuerpo = include_str!("fixtures/mutopia.html");
    let hits = adaptadores::parsear(SourceKind::Mutopia, cuerpo, "elise").expect("se entiende");
    let titulos: Vec<&str> = hits.iter().map(|h| h.title.as_str()).collect();
    assert_eq!(
        titulos,
        [
            "Für Elise — L. V. Beethoven (1770–1827) (Piano) · Partitura PDF",
            "Für Elise — L. V. Beethoven (1770–1827) (Piano) · MIDI"
        ]
    );
    assert_eq!(
        hits[0].procedencia.licencia.as_deref(),
        Some("Public Domain")
    );
    assert_eq!(
        hits[0].source_url.as_deref(),
        Some("https://www.mutopiaproject.org/cgibin/piece-info.cgi?id=931")
    );
    assert!(adaptadores::parsear(SourceKind::Mutopia, "<html>error</html>", "x").is_err());
    let ruta = adaptadores::rutas(SourceKind::Mutopia, "Für Elise", None).remove(0);
    assert_eq!(ruta, "/cgibin/make-table.cgi?searchingfor=Fur%20Elise");
}

fn distribucion(nombre: &str) -> &'static sistemas::Distribucion {
    sistemas::DISTRIBUCIONES
        .iter()
        .find(|d| d.nombre == nombre)
        .expect("está")
}

#[test]
fn los_bsd_y_haiku_solo_se_preguntan_a_quien_los_nombra() {
    let nombres = |texto: &str| -> Vec<&str> {
        sistemas::a_preguntar(texto, Some(Category::Programas))
            .iter()
            .map(|d| d.nombre)
            .collect()
    };
    assert!(!nombres("editor").iter().any(|n| n.ends_with("BSD")));
    assert_eq!(nombres("haiku"), ["Haiku"]);
    assert_eq!(nombres("bsd"), ["FreeBSD", "OpenBSD", "NetBSD"]);
}

#[test]
fn cada_sistema_descubre_su_version_vigente() {
    let freebsd = r#"<a href="https://www.FreeBSD.org/releases/15.2R/signatures/">
        <a href="https://www.FreeBSD.org/releases/15.1R/signatures/">
        <a href="https://www.FreeBSD.org/releases/14.5R/signatures/">"#;
    let rutas = sistemas::siguientes(distribucion("FreeBSD"), "/releases/", freebsd);
    assert_eq!(rutas.len(), 4);
    assert!(rutas[0].ends_with("CHECKSUM.SHA256-FreeBSD-15.2-RELEASE-amd64.asc"));
    assert!(rutas[2].contains("14.5R"));
    let carpetas = r#"<a href="7.9/">7.9/</a><a href="8.0/">8.0/</a><a href="OpenSSH/">x</a>"#;
    assert_eq!(
        sistemas::siguientes(distribucion("OpenBSD"), "/pub/OpenBSD/", carpetas)[0],
        "/pub/OpenBSD/8.0/amd64/SHA256"
    );
    assert_eq!(
        sistemas::siguientes(distribucion("NetBSD"), "/pub/NetBSD/images/", carpetas),
        ["/pub/NetBSD/images/8.0/SHA512"]
    );
    let haiku = r#"<a href="r1beta5/">x</a><a href="r1beta6/">x</a><a href="r1alpha4/">x</a>"#;
    assert!(
        sistemas::siguientes(distribucion("Haiku"), "/pub/haiku/", haiku)[0]
            .contains("r1beta6-x86_64")
    );
}

#[test]
fn las_imagenes_llevan_su_huella_y_bajan_de_un_sitio_que_admite_programas() {
    let suma = "a".repeat(64);
    let larga = "b".repeat(128);
    let caso = |nombre: &str, ruta: &str, cuerpo: String, texto: &str| {
        sistemas::parse(distribucion(nombre), ruta, &cuerpo, texto).expect("se entiende")
    };
    let freebsd = caso(
        "FreeBSD",
        "/releases/15.2R/checksums/CHECKSUM.SHA256-FreeBSD-15.2-RELEASE-amd64.asc",
        format!(
            "Hash: SHA512\nSHA256 (FreeBSD-15.2-RELEASE-amd64-disc1.iso) = {suma}\n\
             SHA256 (FreeBSD-15.2-RELEASE-amd64-disc1.iso.xz) = {suma}\n\
             SHA256 (../fuera.iso) = {suma}\n"
        ),
        "freebsd",
    );
    assert_eq!(freebsd.len(), 1);
    assert_eq!(
        freebsd[0].descarga_directa.as_deref(),
        Some(
            "https://ftp.lysator.liu.se/pub/FreeBSD/releases/ISO-IMAGES/15.2/FreeBSD-15.2-RELEASE-amd64-disc1.iso"
        )
    );
    assert_eq!(
        freebsd[0].procedencia.huella.as_deref(),
        Some(suma.as_str())
    );

    let openbsd = caso(
        "OpenBSD",
        "/pub/OpenBSD/8.0/amd64/SHA256",
        format!("SHA256 (install80.iso) = {suma}\nSHA256 (base80.tgz) = {suma}\n"),
        "openbsd",
    );
    assert_eq!(openbsd.len(), 1);
    assert_eq!(openbsd[0].title, "OpenBSD 8.0 amd64 · install80.iso");

    let netbsd = caso(
        "NetBSD",
        "/pub/NetBSD/images/11.1/SHA512",
        format!(
            "SHA512 (NetBSD-11.1-amd64.iso) = {larga}\nSHA512 (NetBSD-11.1-vax.iso) = {larga}\n"
        ),
        "netbsd",
    );
    assert_eq!(netbsd.len(), 1);
    assert!(
        netbsd[0]
            .descarga_directa
            .as_deref()
            .is_some_and(|u| u.starts_with("https://mirrors.mit.edu/NetBSD/images/11.1/"))
    );

    let haiku = caso(
        "Haiku",
        "/pub/haiku/r1beta6/haiku-r1beta6-x86_64-anyboot.iso.sha256",
        format!("SHA256 (haiku-r1beta6-x86_64-anyboot.iso) = {suma}\n"),
        "haiku",
    );
    assert_eq!(
        haiku[0].descarga_directa.as_deref(),
        Some("https://ftp.osuosl.org/pub/haiku/r1beta6/haiku-r1beta6-x86_64-anyboot.iso")
    );
}

/// El índice de prueba, firmado con una clave creada para esto y ya borrada.
const HUELLA_DE_PRUEBA: &str = "f5d814c16e8fb88faf06988c3b9be7067235e0cec2d495226da6ced5c41c5a1d";
const ENTRADA: &[u8] = include_bytes!("fixtures/android_entry.jar");
const INDICE: &[u8] = include_bytes!("fixtures/android_index.json");
/// Poco después de la fecha del índice de prueba.
const AHORA: i64 = 1_798_000_000;

fn de_prueba() -> android::Repositorio {
    let mut repositorio = *android::repositorio(SourceKind::Fdroid).expect("f-droid");
    repositorio.certificado = HUELLA_DE_PRUEBA;
    repositorio
}

#[test]
fn el_indice_de_android_solo_se_lee_si_la_cadena_de_firma_cuadra() {
    let repositorio = de_prueba();
    let indice = android::indice(ENTRADA, &repositorio, AHORA).expect("firmado");
    assert_eq!(indice.name, "/index-v2.json");

    // Otra clave: la de F-Droid de verdad no firmó esto.
    let real = android::repositorio(SourceKind::Fdroid).expect("f-droid");
    assert!(android::indice(ENTRADA, real, AHORA).is_err());
    // La entrada cambiada después de firmar.
    let alterada = include_bytes!("fixtures/android_entry_alterada.jar");
    assert!(android::indice(alterada, &repositorio, AHORA).is_err());
    // Un índice viejo, aunque bien firmado.
    assert!(android::indice(ENTRADA, &repositorio, AHORA + 90 * 86_400).is_err());
    // Y un índice que no es el firmado.
    let mut cambiado = INDICE.to_vec();
    cambiado.push(b' ');
    assert!(android::aplicaciones(&cambiado, &indice, &repositorio).is_err());
    assert!(android::indice(b"no es un jar", &repositorio, AHORA).is_err());
}

#[test]
fn cada_aplicacion_trae_su_version_estable_y_la_huella_de_su_apk() {
    let repositorio = de_prueba();
    let indice = android::indice(ENTRADA, &repositorio, AHORA).expect("firmado");
    let apps = android::aplicaciones(INDICE, &indice, &repositorio).expect("índice");
    let hits = android::buscar(&apps, "lector", &repositorio);
    // La de ruta tramposa y la que no publica huella no se ofrecen.
    assert_eq!(hits.len(), 1);
    let lector = &hits[0];
    assert_eq!(lector.title, "Lector 2.0 — Lee libros sin conexión");
    assert_eq!(lector.category, Category::Android);
    assert_eq!(
        lector.descarga_directa.as_deref(),
        Some("https://f-droid.org/repo/org.ejemplo.lector_7.apk")
    );
    assert_eq!(lector.procedencia.huella, Some("1".repeat(64)));
    assert_eq!(lector.procedencia.licencia.as_deref(), Some("GPL-3.0-only"));
    assert_eq!(
        lector.procedencia.autor.as_deref(),
        Some("Equipo de Ejemplo")
    );
    assert!(android::buscar(&apps, "calculadora", &repositorio).is_empty());
}

#[test]
fn lo_de_android_y_el_material_no_se_cuelan_en_otras_categorias() {
    let cubre = adaptadores::cubre;
    for fuente in [SourceKind::Fdroid, SourceKind::IzzyOnDroid] {
        assert!(cubre(fuente, Some(Category::Android)));
        for otra in [None, Some(Category::Programas), Some(Category::Games)] {
            assert!(!cubre(fuente, otra), "{fuente:?} {otra:?}");
        }
    }
    for fuente in [
        SourceKind::AmbientCg,
        SourceKind::PolyHaven,
        SourceKind::Smithsonian,
        SourceKind::Modrinth,
        SourceKind::Mutopia,
    ] {
        assert!(cubre(fuente, Some(Category::Recursos)));
        assert!(!cubre(fuente, None), "{fuente:?}");
    }
    assert!(cubre(SourceKind::OpenAire, Some(Category::Otros)));
    assert!(!cubre(SourceKind::OpenAire, None));
}

/// El cliente de la app, con su identificación, contra los servidores de verdad.
fn cliente_real(fuente: SourceKind, base: &str) -> SourceClient {
    let transport = Arc::new(ReqwestTransport::new(Duration::from_secs(120), None));
    SourceClient::new(SourceClientConfig {
        kind: fuente,
        transport,
        chain: vec![base.to_owned()],
        ua: undaload_sources::AGENTE.to_owned(),
        policy: RetryPolicy::one_shot(),
        pacer: PacerConfig::default(),
        cache: Arc::new(Cache::new()),
        singleflight: Arc::new(Singleflight::new()),
        health: Arc::new(HealthBoard::new()),
        doh: DohResolver::new(),
        snapshots: Arc::new(SnapshotStore::new()),
        jitter_seed: 1,
    })
}

async fn pedir(cliente: &SourceClient, ruta: &str) -> String {
    let r = cliente.get(ruta).await.expect("contesta");
    assert!(r.ok(), "{ruta}: {}", r.status);
    r.body_text()
}

#[tokio::test]
#[ignore = "usa la red"]
async fn en_vivo_cada_fuente_de_material_y_de_tesis_contesta_lo_que_se_espera() {
    for (fuente, consulta) in [
        (SourceKind::AmbientCg, "wood"),
        (SourceKind::PolyHaven, "brick wall"),
        (SourceKind::Smithsonian, "mammoth"),
        (SourceKind::Modrinth, "sodium"),
        (SourceKind::OpenAire, "migracion"),
        (SourceKind::Mutopia, "bach"),
    ] {
        let base = adaptadores::bases(fuente).expect("base")[0];
        let cliente = cliente_real(fuente, base);
        let ruta = adaptadores::rutas(fuente, consulta, None).remove(0);
        let cuerpo = pedir(&cliente, &ruta).await;
        let hits = adaptadores::parsear(fuente, &cuerpo, consulta).expect("se entiende");
        let primero = hits.first().expect("trae algo");
        println!(
            "{} «{consulta}»: {} · {} · {:?} · {}",
            fuente.label(),
            hits.len(),
            primero.title,
            primero.procedencia.licencia,
            primero
                .descarga_directa
                .as_deref()
                .or(primero.source_url.as_deref())
                .unwrap_or("-")
        );
        if fuente == SourceKind::PolyHaven {
            let pagina = primero.source_url.as_deref().expect("página");
            let ruta = polyhaven::ruta_de_archivos(pagina).expect("ruta");
            let archivos = polyhaven::archivos(&pedir(&cliente, &ruta).await);
            println!(
                "   {} archivos, el primero {}",
                archivos.len(),
                archivos[0].url
            );
        }
    }
}

#[tokio::test]
#[ignore = "usa la red"]
async fn en_vivo_los_indices_de_android_pasan_la_firma_y_la_huella() {
    let ahora = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("reloj")
        .as_secs() as i64;
    for repositorio in &android::REPOSITORIOS {
        let cliente = cliente_real(repositorio.fuente, repositorio.base)
            .with_max_response_bytes(android::TOPE_INDICE);
        let bytes = async |ruta: &str| {
            let url = format!("{}{}{ruta}", repositorio.base, repositorio.ruta);
            let r = cliente.obtener_publico(&url).await.expect("contesta");
            assert_eq!(r.status, 200, "{url}");
            r.body
        };
        let indice = android::indice(&bytes("/entry.jar").await, repositorio, ahora)
            .expect("firmado por su repositorio");
        let apps = android::aplicaciones(&bytes(&indice.name).await, &indice, repositorio)
            .expect("el índice es el firmado");
        let hits = android::buscar(&apps, "keepass", repositorio);
        println!(
            "{}: {} aplicaciones; «keepass» {} · {:?}",
            repositorio.fuente.label(),
            apps.len(),
            hits.len(),
            hits.first().map(|h| (&h.title, &h.descarga_directa))
        );
        assert!(apps.len() > 500);
    }
}

#[tokio::test]
#[ignore = "usa la red"]
async fn en_vivo_cada_sistema_da_su_imagen_con_huella() {
    for nombre in ["FreeBSD", "OpenBSD", "NetBSD", "Haiku"] {
        let d = distribucion(nombre);
        let cliente = cliente_real(SourceKind::Sistemas, d.base);
        let mut pendientes: Vec<String> = d.rutas.iter().map(|r| (*r).to_owned()).collect();
        let mut hits = Vec::new();
        while let Some(ruta) = pendientes.pop() {
            let cuerpo = pedir(&cliente, &ruta).await;
            let mas = sistemas::siguientes(d, &ruta, &cuerpo);
            if mas.is_empty() {
                hits.extend(
                    sistemas::parse(d, &ruta, &cuerpo, &nombre.to_lowercase())
                        .expect("se entiende"),
                );
            }
            pendientes.extend(mas);
        }
        assert!(!hits.is_empty(), "{nombre}");
        // La primera imagen está donde dice.
        let url = hits[0].descarga_directa.clone().expect("descarga");
        let transporte = ReqwestTransport::new(Duration::from_secs(60), None);
        let cabeza = transporte
            .get(
                Request::get(
                    url.clone(),
                    vec![("Range".to_owned(), "bytes=0-0".to_owned())],
                )
                .with_max_response_bytes(1024),
            )
            .await
            .expect("contesta");
        println!(
            "{nombre}: {} imágenes; {url} -> {}",
            hits.len(),
            cabeza.status
        );
        assert!(matches!(cabeza.status, 200 | 206), "{url}");
    }
}

// ---------------------------------------------------------------------------
// Fuentes con permiso
// ---------------------------------------------------------------------------

fn leer_nueva(fuente: SourceKind, cuerpo: &str, texto: &str) -> Vec<SearchHit> {
    let hits = adaptadores::parsear(fuente, cuerpo, texto).expect("se entiende");
    assert!(hits.iter().all(|h| h.source == fuente));
    assert!(adaptadores::parsear(fuente, "<html>", texto).is_err());
    hits
}

#[test]
fn imslp_da_la_obra_con_su_autor_y_no_sus_otros_nombres() {
    let cuerpo = include_str!("fixtures/imslp_bach.json");
    let hits = leer_nueva(SourceKind::Imslp, cuerpo, "bach cello");
    // De las tres, la primera es otro nombre de la segunda.
    assert_eq!(
        hits[0].title,
        "6 Cello Suites, BWV 1007-1012 — Johann Sebastian Bach"
    );
    assert_eq!(clase(&hits[0]), Some(Recurso::Partitura));
    assert_eq!(
        hits[0].source_url.as_deref(),
        Some(
            "https://imslp.org/wiki/6_Cello_Suites%2C_BWV_1007-1012_%28Bach%2C_Johann_Sebastian%29"
        )
    );
    // Se bajan en su web, y la licencia es de cada edición.
    assert!(hits.iter().all(|h| h.descarga_directa.is_none()));
    assert!(hits.iter().all(|h| h.procedencia.licencia.is_none()));
}

#[test]
fn del_mit_se_abre_el_curso_con_su_licencia_y_quien_lo_da() {
    let cuerpo = include_str!("fixtures/mit_calculus.json");
    let hits = leer_nueva(SourceKind::MitOcw, cuerpo, "calculus");
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].title, "Multivariable Calculus · curso del MIT");
    assert_eq!(hits[0].category, Category::Libros);
    assert_eq!(
        hits[0].procedencia.autor.as_deref(),
        Some("Prof. Denis Auroux")
    );
    assert_eq!(
        hits[0].procedencia.licencia.as_deref(),
        Some("CC BY-NC-SA 4.0")
    );
    assert!(hits[0].procedencia.miniatura.is_some());
}

#[test]
fn incompetech_se_busca_por_nombre_o_por_instrumento_y_siempre_con_licencia() {
    let cuerpo = include_str!("fixtures/incompetech.json");
    let hits = leer_nueva(SourceKind::Incompetech, cuerpo, "lute recorder");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].title, "Kevin MacLeod - The Britons");
    assert_eq!(
        hits[0].descarga_directa.as_deref(),
        Some("https://incompetech.com/music/royalty-free/mp3-royaltyfree/The%20Britons.mp3")
    );
    assert_eq!(hits[0].procedencia.licencia.as_deref(), Some("CC BY"));
    let sin_permiso = cuerpo.replace("creativecommons.org", "ejemplo.org");
    assert!(leer_nueva(SourceKind::Incompetech, &sin_permiso, "").is_empty());
}

#[test]
fn de_una_tipografia_variable_no_se_bajan_tambien_las_sueltas() {
    let catalogo = include_str!("fixtures/googlefonts_catalogo.json");
    let hits = leer_nueva(SourceKind::GoogleFonts, catalogo, "open sans");
    assert_eq!(hits.len(), 1);
    assert_eq!(clase(&hits[0]), Some(Recurso::Tipografia));
    let pagina = hits[0].source_url.as_deref().expect("página");
    assert_eq!(
        abiertas::ruta_de_tipografia(pagina).as_deref(),
        Some("/download/list?family=Open%20Sans")
    );
    for mala in [
        "https://ejemplo.org/x",
        "https://fonts.google.com/specimen/a&b",
    ] {
        assert_eq!(abiertas::ruta_de_tipografia(mala), None);
    }

    let manifiesto = include_str!("fixtures/googlefonts_open_sans.json");
    let archivos = abiertas::archivos_de_tipografia(manifiesto);
    assert_eq!(archivos.len(), 2, "la recta y la cursiva");
    assert!(archivos.iter().all(|a| a.ruta.contains("VariableFont")));
    // Sin variable, todas las sueltas; y de otro servidor o con otra ruta, ninguna.
    let solo_sueltas = manifiesto.replace("OpenSans-", "static/OpenSans-");
    assert_eq!(abiertas::archivos_de_tipografia(&solo_sueltas).len(), 4);
    let de_otro = manifiesto.replace("fonts.gstatic.com", "ejemplo.org");
    assert!(abiertas::archivos_de_tipografia(&de_otro).is_empty());
    let tramposa = manifiesto.replace("OpenSans-", "../OpenSans-");
    assert!(
        abiertas::archivos_de_tipografia(&tramposa)
            .iter()
            .all(|a| !a.ruta.contains('/'))
    );
}

#[test]
fn openclipart_baja_el_dibujo_y_sabe_por_donde_seguir() {
    let cuerpo = include_str!("fixtures/openclipart_cat.json");
    let hits = leer_nueva(SourceKind::Openclipart, cuerpo, "cat");
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].title, "Bad cat · dibujo SVG");
    assert_eq!(
        hits[0].descarga_directa.as_deref(),
        Some("https://openclipart.org/download/332257")
    );
    assert_eq!(hits[0].procedencia.licencia.as_deref(), Some("CC0-1.0"));
    assert_eq!(hits[0].procedencia.autor.as_deref(), Some("tohuk_bad_cat"));
    let primera = adaptadores::rutas(SourceKind::Openclipart, "cat", None).remove(0);
    let seguir = |cuerpo: &str| {
        let recuento = adaptadores::contar(SourceKind::Openclipart, &primera, cuerpo)?;
        adaptadores::siguiente(SourceKind::Openclipart, &primera, None, 2, &recuento)
    };
    assert_eq!(
        seguir(cuerpo).as_deref(),
        Some("/search/feed.json?mode=search&query=cat&offset=32")
    );
    assert_eq!(
        seguir(&cuerpo.replace("\"has_more\": true", "\"has_more\": false")),
        None
    );
}

#[test]
fn de_un_mapa_grande_se_abre_su_pagina_y_de_los_demas_se_baja_el_paquete() {
    let indice = include_str!("fixtures/geofabrik_indice.json");
    let andorra = leer_nueva(SourceKind::Geofabrik, indice, "andorra");
    assert_eq!(andorra.len(), 1);
    assert_eq!(clase(&andorra[0]), Some(Recurso::Mapa));
    assert_eq!(
        andorra[0].descarga_directa.as_deref(),
        Some("https://download.geofabrik.de/europe/andorra/andorra-latest-free.gpkg.zip")
    );
    let spain = leer_nueva(SourceKind::Geofabrik, indice, "spain");
    assert_eq!(spain[0].descarga_directa, None);
    assert_eq!(
        spain[0].source_url.as_deref(),
        Some("https://download.geofabrik.de/europe/spain/")
    );
}
