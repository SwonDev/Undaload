//! Por qué va lenta cada una, y los servidores que piden usuario y contraseña.

use std::num::NonZeroU32;

use rune::TextEdit;
use undaload_engines::directa::{Pega, Puerta};
use undaload_engines::manager::Freno;
use undaload_engines::{EngineKind, EstadoDescarga, Transferencia};

use super::equipo;
use crate::lentitud::{Causa, de_muestra};
use crate::state::{Dialogo, Pantalla, State};

const ARCHIVOS: &str = "https://archivos.filmoteca.example";

fn una(id: &str, nombre: &str, motor: EngineKind, va: u64, pares: Option<u32>) -> Transferencia {
    Transferencia {
        infohash: id.into(),
        nombre: nombre.into(),
        progreso: 34.0,
        estado: EstadoDescarga::Descargando,
        tamano: Some(4_100_000_000),
        motor,
        velocidad: Some(va).filter(|v| *v > 0),
        restante: (va > 0).then(|| 2_700_000_000 / va),
        ruta: None,
        subida: None,
        subido: None,
        pares,
        comprobando: false,
    }
}

/// Una de cada, con la lista entera.
pub(super) fn lentas(s: &mut State) {
    use EngineKind::{Amule, Directa, Rqbit};
    equipo(s);
    s.pantalla = Pantalla::Descargas;
    s.preferencias.bajada_kib = 500;
    for (id, nombre, motor, va, pares, causa) in [
        (
            "l1",
            "Metropolis.1927.1080p.BluRay.mkv",
            Rqbit,
            480_000,
            Some(38),
            Causa::Limite,
        ),
        (
            "l2",
            "Nosferatu.1922.1080p.mkv",
            Rqbit,
            62_000,
            Some(2),
            Causa::PocaGente,
        ),
        (
            "l3",
            "El.gabinete.del.doctor.Caligari.1920.mkv",
            Rqbit,
            41_000,
            Some(3),
            Causa::SinPuertos,
        ),
        (
            "l4",
            "Haxan.1922.Criterion.mkv",
            Rqbit,
            38_000,
            Some(1),
            Causa::SinPuertosEnLaVpn,
        ),
        (
            "l5",
            "Viaje.a.la.Luna.1902.avi",
            Amule,
            0,
            Some(12),
            Causa::EnSuCola,
        ),
        (
            "directa:l6",
            "debian-14.1.0-amd64-DVD-1.iso",
            Directa,
            71_000,
            None,
            Causa::Fuente,
        ),
        (
            "directa:l7",
            "ubuntu-26.10-desktop-arm64.iso",
            Directa,
            9_400_000,
            None,
            Causa::Disco,
        ),
        (
            "directa:l8",
            "Sprite Fright.4k.mov",
            Directa,
            210_000,
            None,
            Causa::DejaSitio,
        ),
    ] {
        s.transferencias.push(una(id, nombre, motor, va, pares));
        de_muestra(s, id, causa);
    }
}

/// Con su ficha al lado: la frase entera va ahí.
pub(super) fn lenta(s: &mut State) {
    lentas(s);
    s.descarga_abierta = Some("l3".into());
}

pub(super) fn con_su_limite(s: &mut State) {
    lentas(s);
    s.preferencias.bajada_kib = 0;
    let suyo = Freno {
        limite: NonZeroU32::new(500 * 1024),
        disco: false,
    };
    s.lentitud.frenos.de.insert("l1".into(), suyo);
    de_muestra(s, "l1", Causa::SuLimite);
    s.descarga_abierta = Some("l1".into());
}

fn parada(s: &mut State, origen: &str, que: Pega) -> String {
    let id = "directa:p1".to_owned();
    equipo(s);
    s.pantalla = Pantalla::Descargas;
    s.transferencias.push(Transferencia {
        estado: EstadoDescarga::Error,
        progreso: 0.0,
        tamano: None,
        ..una(
            &id,
            "Copias de 1927 restauradas.zip",
            EngineKind::Directa,
            0,
            None,
        )
    });
    let puerta = Puerta {
        origen: origen.to_owned(),
        que,
    };
    s.motivos.insert(id.clone(), puerta.frase());
    s.en_la_puerta.insert(id.clone(), puerta);
    id
}

pub(super) fn pide_usuario(s: &mut State) {
    let id = parada(s, ARCHIVOS, Pega::Faltan);
    s.descarga_abierta = Some(id);
}

fn cuadro(s: &mut State, origen: &str, escrito: [&str; 2], probando: bool, fallo: Option<&str>) {
    let id = parada(s, origen, Pega::Faltan);
    crate::accesos::pedir(s, &id);
    if let Some(Dialogo::Acceso {
        usuario,
        clave,
        probando: suyo,
        fallo: no,
        ..
    }) = &mut s.dialogo
    {
        *usuario = TextEdit::new(escrito[0]);
        *clave = TextEdit::new(escrito[1]).secure();
        *suyo = probando;
        *no = fallo.map(str::to_owned);
    }
}

pub(super) fn acceso(s: &mut State) {
    cuadro(s, ARCHIVOS, ["", ""], false, None);
}

pub(super) fn acceso_probando(s: &mut State) {
    cuadro(s, ARCHIVOS, ["ana", "ola-tranquila"], true, None);
}

pub(super) fn acceso_mal(s: &mut State) {
    let no = "No los reconoce. Míralos y prueba otra vez";
    cuadro(s, ARCHIVOS, ["ana", "ola"], false, Some(no));
}

/// Un servidor de los que no cifran.
pub(super) fn acceso_en_claro(s: &mut State) {
    cuadro(
        s,
        "http://archivos.filmoteca.example:8080",
        ["ana", ""],
        false,
        None,
    );
}

/// Los que se han guardado, en Ajustes.
pub(super) fn accesos(s: &mut State) {
    super::explorar::cuentas(s);
    s.selectores.filtro = TextEdit::new("contraseña servidor");
    s.preferencias.accesos = [
        (ARCHIVOS.to_owned(), "ana".to_owned()),
        (
            "https://nas.universidad-de-la-laguna.example:8443".to_owned(),
            "maria.del.carmen@universidad.example".to_owned(),
        ),
    ]
    .into();
}
