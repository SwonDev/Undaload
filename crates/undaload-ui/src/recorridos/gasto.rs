//! Lo que tarda en poderse escribir y lo que gasta por detrás la app entera, con lo suyo en marcha y sin ventana.
//!
//! ```sh
//! cargo test --release -p undaload-ui --lib recorridos::gasto -- --ignored --nocapture --test-threads 1
//! ```

use std::time::{Duration, Instant};

use undaload_engines::store::Descarga;
use undaload_engines::{EngineKind, EstadoDescarga};

use super::abrir_y_cerrar::en_la_base;
use super::{Persona, recorrido};
use crate::runtime::uso::Uso;

/// Las que ya acabaron otro día.
const HECHAS: usize = 500;

fn con_las_de_otro_dia() {
    en_la_base(|store| {
        for i in 0..HECHAS {
            // La mitad, carpetas: de ellas hay que saber qué traen.
            let suya = super::casa().join(format!("Suelta {i}"));
            let ruta = if i % 2 == 0 {
                std::fs::create_dir_all(&suya).expect("carpeta");
                std::fs::write(suya.join("Película.mkv"), b"x").expect("archivo");
                suya
            } else {
                suya.with_extension("mkv")
            };
            let hecha = Descarga {
                infohash: format!("{i:040x}"),
                nombre: format!("Suelta {i}"),
                motor: EngineKind::Directa,
                estado: EstadoDescarga::Completada,
                progreso: 100.0,
                tamano: Some(1_000),
                ruta: Some(ruta.display().to_string()),
            };
            store.alta(&hecha).expect("alta");
        }
    });
}

/// Lo que gasta el proceso en un rato en que solo trabaja lo de detrás. Con algo bajando pregunta a los motores cada
/// segundo y todo cambia: con `bajando` se le pide lo mismo sin tocar la red, que en `--release` no deja usar un
/// servidor de aquí.
fn rato(p: &Persona, que: &str, bajando: bool) {
    const SEGUNDOS: u32 = 20;
    let antes = Uso::ahora();
    for _ in 0..SEGUNDOS {
        if bajando {
            p.s().entorno.pulso.notify_one();
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    let gasto = Uso::ahora().desde(&antes, Duration::from_secs(SEGUNDOS.into()));
    println!("CONSUMO: {que}: {gasto}");
}

recorrido!(
    #[ignore = "mide, no comprueba"]
    arranque,
    || {
        con_las_de_otro_dia();
        for vez in ["en frío", "otra vez"] {
            let empieza = Instant::now();
            let antes = Uso::ahora();
            let mut p = Persona::abre();
            let abierta = empieza.elapsed();
            while p.s().consulta.text != "a" {
                p.rt.paste("a");
                p.mira();
                assert!(empieza.elapsed() < Duration::from_secs(20), "no escribe");
            }
            let lleva = empieza.elapsed();
            let gasto = Uso::ahora().desde(&antes, lleva);
            println!(
                "CONSUMO: arranque {vez}: abierta {abierta:.0?}, se puede escribir {lleva:.0?}; {gasto}"
            );
            p.cierra();
        }
    }
);

recorrido!(
    /// Lo que cuesta tener buscándose lo que no comparte nadie, entre una vuelta y otra: frente a no tener nada, que es
    /// con lo que hay que compararlo.
    #[ignore = "mide, no comprueba"]
    buscando_a_nadie,
    || {
        let mut p = Persona::abre();
        for _ in 0..150 {
            p.mira();
            std::thread::sleep(Duration::from_millis(100));
        }
        p.rt.click_by_role("textbox", "Buscar");
        p.rt.paste("M");
        // Con los torrents ya en marcha en las dos medidas: lo que se mide es la búsqueda.
        p.hasta("escucha", |s| s.entorno.motores.puerto_escucha().is_some());
        p.s().entorno.se_ve(false);
        std::thread::sleep(Duration::from_secs(8));
        rato(&p, "tapada, torrents en marcha y nada que buscar", false);
        p.s().entorno.se_ve(true);
        for i in 1..=3 {
            p.baja(&format!(
                "magnet:?xt=urn:btih:{i:040x}&dn=Nadie%20{i}&x.pe=127.0.0.1:9"
            ));
        }
        // Tras la segunda vuelta esperan un minuto: cabe la medida entera sin que toque ninguna.
        let quieta = |a: &crate::state::Alta| {
            let falta = a.busca.0.cuenta().vuelve_en;
            falta.is_some_and(|f| f > 35)
        };
        let limite = Instant::now() + Duration::from_secs(90);
        while !(p.s().altas.len() == 3 && p.s().altas.values().all(quieta)) {
            assert!(Instant::now() < limite, "no esperan: {:?}", p.s().altas);
            p.mira();
            std::thread::sleep(Duration::from_millis(100));
        }
        p.s().entorno.se_ve(false);
        std::thread::sleep(Duration::from_secs(8));
        rato(&p, "tapada, con tres que no comparte nadie", false);
    }
);

recorrido!(
    #[ignore = "mide, no comprueba"]
    por_detras,
    || {
        con_las_de_otro_dia();
        let mut p = Persona::abre();
        // Lo del arranque, que acabe.
        for _ in 0..150 {
            p.mira();
            std::thread::sleep(Duration::from_millis(100));
        }
        p.s().entorno.se_ve(false);
        std::thread::sleep(Duration::from_secs(8));
        rato(&p, "tapada u oculta, sin nada en marcha", false);
        rato(&p, "tapada u oculta, preguntando cada segundo", true);
    }
);
