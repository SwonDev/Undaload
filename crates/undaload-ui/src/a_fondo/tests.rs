use super::*;
use crate::descarga::{self, Que};
use undaload_engines::detalle::Detalle;
use undaload_engines::{EngineKind, EstadoDescarga, Transferencia};

fn con(motor: EngineKind, estado: EstadoDescarga) -> State {
    State {
        transferencias: vec![Transferencia {
            infohash: "aa".into(),
            nombre: "Faena.mkv".into(),
            progreso: 20.0,
            estado,
            tamano: Some(90_000_000),
            motor,
            velocidad: None,
            restante: None,
            ruta: None,
            subida: None,
            subido: None,
            pares: None,
            comprobando: false,
        }],
        ..State::default()
    }
}

fn ofrece_orden(s: &State) -> Option<String> {
    let f = s.fila_por_id("aa").expect("está");
    let opciones = descarga::opciones(s, &f);
    let suya = opciones.into_iter().find(|o| o.que == Que::Orden);
    suya.map(|o| o.nombre)
}

#[test]
fn bajar_en_orden_solo_se_ofrece_en_un_torrent_que_baja_y_dice_como_volver() {
    use EngineKind::{Amule, Directa, Rqbit, Video};
    let mut s = con(Rqbit, EstadoDescarga::Descargando);
    assert_eq!(ofrece_orden(&s).as_deref(), Some("Descargar en orden"));
    s.en_orden.insert("aa".into());
    assert!(ofrece_orden(&s).is_some_and(|n| n.contains("como siempre")));
    for motor in [Amule, Directa, Video] {
        assert_eq!(ofrece_orden(&con(motor, EstadoDescarga::Descargando)), None);
    }
    let mut entera = con(Rqbit, EstadoDescarga::Completada);
    entera.transferencias[0].progreso = 100.0;
    assert_eq!(ofrece_orden(&entera), None);
}

#[test]
fn lo_que_no_se_baja_nunca_se_escribe_como_salga() {
    assert_eq!(
        leer_nunca(" .nfo, sample ,,.url\n.nfo"),
        [".nfo", "sample", ".url"]
    );
    assert!(leer_nunca(" , ").is_empty());
}

/// Cambiar la nota no borra el comentario, ni al revés: aMule los guarda juntos.
#[test]
fn la_nota_y_el_comentario_van_juntos() {
    let mut s = con(EngineKind::Amule, EstadoDescarga::Descargando);
    assert_eq!(lo_dicho(&s), (0, String::new()));
    s.detalle = Some(Ok(Detalle {
        mia: Some((4, "se oye bien".into())),
        ..Detalle::default()
    }));
    assert_eq!(lo_dicho(&s), (4, "se oye bien".to_owned()));
    pedir_comentario(&mut s, "aa");
    let Some(Dialogo::Comentario { texto, .. }) = &s.dialogo else {
        panic!("no pregunta");
    };
    assert_eq!(texto.text, "se oye bien");
}

#[test]
fn dejar_de_hablar_con_alguien_se_deshace_desde_el_aviso() {
    let mut s = con(EngineKind::Rqbit, EstadoDescarga::Descargando);
    no_hablar(&mut s, "203.0.113.9:51413");
    let aviso = s.aviso.as_ref().expect("se dice");
    assert_eq!(aviso.lleva, Some(Lleva::Hablar([203, 0, 113, 9].into())));
    no_hablar(&mut s, "nadie");
    assert!(
        s.avisos_detras
            .iter()
            .chain(&s.aviso)
            .any(|a| a.tono.malo())
    );
}

#[test]
fn las_carpetas_se_actualizan_vaya_bien_o_mal() {
    let mut s = State {
        compartiendo_carpeta: true,
        ..State::default()
    };
    carpetas(
        &mut s,
        vec!["/Users/ana/Discos".into()],
        Some(Err("no arranca".into())),
    );
    assert!(!s.compartiendo_carpeta && s.carpetas_ed2k.len() == 1);
}

#[test]
fn al_guardar_un_torrent_con_clave_se_avisa() {
    assert!(guardado_con(true).contains("no se lo des a nadie"));
    assert!(!guardado_con(false).contains("clave"));
}

/// Si con lo elegido no arrancan, Ajustes no se queda diciendo algo que no es, y se cuenta.
#[test]
fn si_la_red_no_se_puede_cambiar_ajustes_dice_la_que_hay() {
    let mut s = State::default();
    s.preferencias.puerto = 6_881;
    s.preferencias.conexiones_por_torrent = Some(100);
    s.preferencias.i2p = true;
    let hay = undaload_engines::manager::RedElegida {
        puerto: 51_413,
        conexiones_por_torrent: None,
        conexiones_totales: Some(500),
        i2p: false,
    };
    red_sin_cambiar(&mut s, hay, "por algo");
    let p = &s.preferencias;
    assert_eq!((p.puerto, p.i2p), (51_413, false));
    assert_eq!(
        (p.conexiones_por_torrent, p.conexiones_totales),
        (None, Some(500))
    );
    let aviso = s.aviso.as_ref().expect("se dice");
    assert!(aviso.tono.malo() && aviso.texto.contains("siguen como estaban"));
    // Si lo elegido es lo que hay puesto, no se toca: arrancarán con ello en cuanto puedan.
    s.aviso = None;
    red_sin_cambiar(&mut s, hay, "no hay VPN");
    assert!(s.aviso.as_ref().is_some_and(|a| a.texto == "no hay VPN"));
}
