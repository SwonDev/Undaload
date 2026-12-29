//! Lo que nadie comparte, cuando el Mac se queda sin red, la recupera o despierta. Aquí no se duerme ningún Mac ni se toca
//! ningún wifi: a la app se le dan los mismos avisos que da macOS, y la red se le corta solo a este proceso.

use std::time::{Duration, Instant};

use rune::{NetworkKind, NetworkStatus, PowerEvent};
use undaload_encierro::cortar;
use undaload_engines::manager::EngineManager;
use undaload_engines::rqbit::OpcionesRed;
use undaload_engines::store::Store;

use super::{Persona, casa, escribir, recorrido};
use crate::state::State;

/// Sin aviso, la segunda vuelta empieza a los treinta segundos de la primera.
const ANTES_DE_QUE_TOQUE: Duration = Duration::from_secs(18);

/// Alguien que comparte un archivo suyo en este Mac. Devuelve también su enlace.
fn alguien(hilos: &tokio::runtime::Runtime, nombre: &str) -> (EngineManager, String) {
    let suya = casa().join(format!("de {nombre}"));
    let archivo = suya.join(format!("{nombre}.txt"));
    escribir(&archivo, nombre.repeat(20_000).as_bytes());
    let gestor = EngineManager::nueva(Store::en_memoria().expect("base"))
        .con_rqbit_persistente(&suya, &suya.join("sesion"))
        .con_opciones_red(OpcionesRed {
            pares_de_este_mac: true,
            ..OpcionesRed::default()
        });
    let enlace = hilos.block_on(async {
        let c = gestor.compartir(&archivo, Default::default()).await;
        let puerto = gestor.puerto_escucha().expect("escucha");
        format!("{}&x.pe=127.0.0.1:{puerto}", c.expect("compartir").magnet)
    });
    (gestor, enlace)
}

/// Ha preguntado, no ha encontrado a nadie y está esperando a que le toque otra vez.
fn espera(s: &State) -> bool {
    s.altas.len() == 1
        && s.altas
            .values()
            .all(|a| a.busca.0.cuenta().vuelve_en.is_some())
}

/// Entra por el aviso, y no porque le haya tocado.
#[track_caller]
fn entra_ya(p: &mut Persona, que: &str, nombre: &str) {
    let empieza = Instant::now();
    p.hasta(que, |s| {
        s.altas.is_empty() && s.filas().iter().any(|f| f.nombre.contains(nombre))
    });
    let tarda = empieza.elapsed();
    println!("TARDA: {que}, {tarda:.1?}");
    assert!(tarda < ANTES_DE_QUE_TOQUE, "{que}: {tarda:.1?}");
}

fn red(hay: bool) -> NetworkStatus {
    let cual = if hay {
        NetworkKind::Wifi
    } else {
        NetworkKind::Offline
    };
    NetworkStatus::new(hay, false, false, cual)
}

recorrido!(
    /// Se pide sin red, y al volver se busca en el acto.
    al_volver_la_red_se_busca_ya,
    || {
        let hilos = tokio::runtime::Runtime::new().expect("hilos");
        let (_ella, enlace) = alguien(&hilos, "faro");
        let mut p = Persona::abre();
        cortar(true);
        p.rt.set_network_status(red(false));
        p.baja(&enlace);
        p.hasta("no encuentra a nadie y espera", espera);
        assert!(p.s().sin_red);
        p.sin_que("entra sin red", |s| s.altas.is_empty());
        cortar(false);
        p.rt.set_network_status(red(true));
        entra_ya(&mut p, "vuelve la red", "faro");
    }
);

recorrido!(
    /// El Mac duerme con ella a medias, y al despertar no espera a que le toque.
    al_despertar_se_busca_ya,
    || {
        let hilos = tokio::runtime::Runtime::new().expect("hilos");
        let (_ella, enlace) = alguien(&hilos, "barca");
        let mut p = Persona::abre();
        cortar(true);
        p.baja(&enlace);
        p.hasta("no encuentra a nadie y espera", espera);
        let energia = crate::red::al_cambiar_la_energia;
        p.rt.update(|s, tx| energia(s, PowerEvent::WillSleep, tx));
        p.sin_que("entra dormido", |s| s.altas.is_empty());
        cortar(false);
        p.rt.update(|s, tx| energia(s, PowerEvent::DidWake { user: true }, tx));
        entra_ya(&mut p, "despierta", "barca");
    }
);

recorrido!(
    /// Se cierra la app sin red y con ella a medias: al abrirla con red, entra.
    cerrada_sin_red_entra_al_volver_a_abrir,
    || {
        let hilos = tokio::runtime::Runtime::new().expect("hilos");
        let (_ella, enlace) = alguien(&hilos, "ancla");
        let mut p = Persona::abre();
        cortar(true);
        p.rt.set_network_status(red(false));
        p.baja(&enlace);
        p.hasta("no encuentra a nadie y espera", espera);
        p.cierra();
        cortar(false);
        let mut p = Persona::abre();
        entra_ya(&mut p, "se abre con red", "ancla");
    }
);
