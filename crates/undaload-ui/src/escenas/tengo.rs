//! De «lo quiero» a «lo tengo abierto»: lo que se ve cuando algo ya ha llegado, según lo que sea.

use undaload_engines::apps::Puesta;
use undaload_engines::instalar::{Firma, Preparada};
use undaload_engines::programa::{App, Cosa, Mirado, Procesadores, Trae};
use undaload_engines::recibo::Recibo;
use undaload_engines::verificacion::Resumen;
use undaload_engines::{EngineKind, EstadoDescarga, Transferencia};
use undaload_sources::{Category, SourceKind};

use super::resultado;
use crate::programas::{Instalacion, visto};
use crate::reproduccion::Clase;
use crate::state::{Dialogo, Pantalla, Respuesta, State, Verificacion};
use crate::visor::Especie;

const MEGA: u64 = 1 << 20;

/// Un juego libre para Mac, como el que se bajó de FOSS Torrents.
fn faro(version: &str, firma: Firma, procesadores: Procesadores) -> Mirado {
    let cosa = |nombre: &str, ocupa| Cosa {
        nombre: nombre.into(),
        ocupa,
        carpeta: false,
    };
    Mirado {
        paquete: std::path::PathBuf::new(),
        suelta: false,
        trae: Trae::App(Box::new(App {
            nombre: "OpenTTD".into(),
            identificador: "org.openttd.openttd".into(),
            version: Some(version.into()),
            equipo: matches!(firma, Firma::Notarizada(_)).then(|| "8LQ6V9R2AB".to_owned()),
            firma: Some(firma),
            no_cuadra: false,
            procesadores: Some(procesadores),
            minimo: Some("11.0".into()),
            permisos: vec!["Los aparatos de tu red".into(), "El micrófono".into()],
            ocupa: 47 * MEGA,
        })),
        cosas: vec![
            cosa("Cambios.txt", 148_213),
            cosa("Léeme.txt", 41_870),
            cosa("Licencia.txt", 18_092),
        ],
        mas: 0,
        icono: Some(include_bytes!("../../../../macos/navegador/iconos/128.png").to_vec()),
    }
}

fn revisada() -> Firma {
    Firma::Notarizada("Owen Rudge".into())
}

const UNIVERSAL: Procesadores = Procesadores {
    apple: true,
    intel: true,
    antiguo: false,
};

/// Una terminada y limpia.
fn tengo(s: &mut State, id: &str, nombre: &str, motor: EngineKind, megas: u64) {
    s.transferencias.push(Transferencia {
        infohash: id.into(),
        nombre: nombre.into(),
        progreso: 100.0,
        estado: EstadoDescarga::Completada,
        tamano: Some(megas * MEGA),
        motor,
        velocidad: None,
        restante: None,
        ruta: Some(format!("/Users/ana/Downloads/Undaload/{nombre}").into()),
        subida: None,
        subido: None,
        pares: None,
        comprobando: false,
    });
    s.verificaciones.insert(
        id.into(),
        Verificacion::Hecha(Resumen {
            analizados: 1,
            ..Resumen::default()
        }),
    );
}

const DMG: &str = "openttd-16.0-macos-universal.dmg";

/// El resultado, ya bajado, con su ficha abierta.
fn ficha(s: &mut State, visto: Mirado, puesta: Option<Puesta>) {
    let mut suyo = resultado(
        "OpenTTD 16.0 - macOS (universal)",
        SourceKind::FossTorrents,
        Category::Games,
        0,
        0,
    );
    suyo.hit.seeders = None;
    suyo.hit.size = None;
    let otro = resultado(
        "OpenTTD 16.0 - Windows (64-bit)",
        SourceKind::FossTorrents,
        Category::Games,
        0,
        0,
    );
    super::con_busqueda(s, "OpenTTD", vec![suyo.clone(), otro], Respuesta::Lista(2));
    let id = suyo.hit.infohash.as_ref().map(ToString::to_string);
    let id = id.unwrap_or_default();
    s.bajados.insert(suyo.clave(), id.clone());
    s.abierto = Some(suyo);
    s.transferencias.clear();
    tengo(s, &id, DMG, EngineKind::Rqbit, 15);
    visto::de_muestra(s, &id, visto, puesta);
}

pub(super) fn ficha_instalar(s: &mut State) {
    ficha(s, faro("16.0", revisada(), UNIVERSAL), None);
}

/// En Aplicaciones hay una anterior.
pub(super) fn ficha_actualizar(s: &mut State) {
    ficha(s, faro("16.0", revisada(), UNIVERSAL), Some(puesta("15.3")));
}

pub(super) fn ficha_abrir(s: &mut State) {
    ficha(s, faro("16.0", revisada(), UNIVERSAL), Some(puesta("16.0")));
}

/// Pide un macOS que aún no existe: en cualquier Mac sale igual.
pub(super) fn ficha_no_va(s: &mut State) {
    ficha(s, no_va(), None);
}

fn no_va() -> Mirado {
    let mut visto = faro("16.0", revisada(), UNIVERSAL);
    if let Trae::App(app) = &mut visto.trae {
        app.minimo = Some("99.0".into());
    }
    visto
}

fn puesta(version: &str) -> Puesta {
    Puesta {
        ruta: "/Applications/OpenTTD.app".into(),
        version: Some(version.into()),
        equipo: Some("8LQ6V9R2AB".into()),
    }
}

/// Lo que trae la imagen de disco.
pub(super) fn paquete(s: &mut State) {
    abrir_paquete(s, faro("16.0", revisada(), UNIVERSAL), None);
}

pub(super) fn paquete_anonimo(s: &mut State) {
    abrir_paquete(
        s,
        faro("16.0", Firma::Anonima, UNIVERSAL),
        Some(Puesta {
            equipo: None,
            ..puesta("15.3")
        }),
    );
}

/// Una sin ninguna app: se ve lo que hay.
pub(super) fn paquete_sin_app(s: &mut State) {
    let mut visto = faro("16.0", revisada(), UNIVERSAL);
    (visto.trae, visto.icono) = (Trae::Nada, None);
    abrir_paquete(s, visto, None);
}

fn abrir_paquete(s: &mut State, visto: Mirado, puesta: Option<Puesta>) {
    super::equipo(s);
    s.pantalla = Pantalla::Descargas;
    s.transferencias.clear();
    tengo(s, "ttd", DMG, EngineKind::Rqbit, 15);
    visto::de_muestra(s, "ttd", visto, puesta);
    crate::visor::de_muestra_paquete(s, "ttd", DMG);
}

/// Sin firma y por torrent: qué le falta y de dónde ha salido.
pub(super) fn cuadro_por_torrent(s: &mut State) {
    super::equipo(s);
    s.pantalla = Pantalla::Descargas;
    s.transferencias.clear();
    tengo(s, "ttd", DMG, EngineKind::Rqbit, 15);
    visto::de_muestra(s, "ttd", faro("16.0", Firma::Anonima, UNIVERSAL), None);
    let recibo = Recibo {
        titulo: "OpenTTD 16.0 - macOS (universal)".into(),
        fuente: "FOSS Torrents".into(),
        coincide: Some(true),
        ..Recibo::default()
    };
    // Las escenas guardan en memoria.
    let _ = s.entorno.motores().store().guardar_recibo("ttd", &recibo);
    s.dialogo = Some(Dialogo::Instalar {
        id: "ttd".into(),
        nombre: DMG.into(),
        paso: Instalacion::Lista(Box::new(Preparada::de_muestra(
            "OpenTTD",
            "16.0",
            Firma::Anonima,
            None,
        ))),
    });
}

/// Una de cada clase, con lo que toca hacer con ella.
pub(super) fn de_cada_clase(s: &mut State) {
    use EngineKind::{Amule, Directa, Rqbit};
    super::equipo(s);
    s.pantalla = Pantalla::Descargas;
    s.transferencias.clear();
    tengo(s, "juego", DMG, Rqbit, 15);
    visto::de_muestra(s, "juego", faro("16.0", revisada(), UNIVERSAL), None);
    tengo(s, "novedad", "Supertuxkart-1.5-mac.dmg", Rqbit, 730);
    let mut kart = no_va();
    if let Trae::App(app) = &mut kart.trae {
        (app.nombre, app.identificador) = ("SuperTuxKart".into(), "net.supertuxkart".into());
    }
    visto::de_muestra(s, "novedad", kart, None);
    tengo(s, "libro", "Don Quijote de la Mancha.epub", Directa, 2);
    tengo(s, "disco", "Canon en re mayor (2009) [FLAC]", Rqbit, 312);
    s.para_ver.insert("disco".into(), Clase::Audio);
    tengo(s, "peli", "Metropolis (1927) 1080p", Rqbit, 6_100);
    s.para_ver.insert("peli".into(), Clase::Video);
    tengo(s, "modelo", "Qwen4-4B-Instruct-Q4_K_M.gguf", Directa, 2_500);
    visto::con_app_de_muestra(s, "gguf", Some("LM Studio"));
    tengo(s, "movil", "NewPipe_v0.29.2.apk", Directa, 12);
    tengo(s, "rom", "Faro de papel (2024) (Aftermarket).gba", Rqbit, 8);
    visto::con_app_de_muestra(s, "gba", Some("ares"));
    tengo(s, "nes", "Marea alta (Homebrew).nes", Directa, 1);
    tengo(s, "pieza", "Faro de piedra.glb", Directa, 18);
    tengo(s, "escena", "Puerto al amanecer.max", Directa, 210);
    tengo(s, "zip", "Rocas y acantilados.zip", Directa, 96);
    tengo(s, "clave", "Cartas del puerto.rar", Amule, 340);
    super::comprimidos::con_clave(s, "clave");
    tengo(s, "windows", "Openttd-16.0-windows-win64.exe", Amule, 9);
    s.visor.trae.insert("juego".into(), Especie::Programa);
}
