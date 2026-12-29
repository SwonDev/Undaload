//! «¿Qué veo hoy?»: pocas, con su porqué y listas para verlas.

use super::*;
use crate::hoy::{self, Rato};

fn propuestas(rt: &Runtime<State>) -> usize {
    let hay = rt.elements();
    hay.iter()
        .filter_map(|e| e.key.as_deref()?.strip_prefix("propuesta-"))
        .count()
}

#[test]
fn se_proponen_pocas_y_se_dice_por_que() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("que-veo", ancho);
        assert_eq!(propuestas(&rt), 3, "{ancho}");
        assert!(se_lee(&rt, "Quedan 23 min"));
        assert!(
            se_lee(
                &rt,
                "Ciencia ficción, como «Metropolis (1927)», que te gustó"
            ),
            "{:?}",
            textos(&rt)
        );
        // Con media hora no cabe una película de hora y media.
        rt.update(|s, _| hoy::con_rato(s, Rato::Media));
        asentar(&mut rt);
        assert_eq!(propuestas(&rt), 2, "lo que queda y el corto");
        rt.click("ver-propuesta-0");
        asentar(&mut rt);
        assert!(rt.state.dialogo.is_none());
    }
}

/// Lo que ya se ha visto no se propone, y sin nada que ver hay por dónde seguir.
#[test]
fn sin_nada_que_proponer_se_dice_y_se_puede_buscar() {
    let mut rt = escena("que-veo-nada", 1120.0);
    assert_eq!(propuestas(&rt), 0);
    assert!(se_lee(&rt, "Nada de lo que tienes cabe en ese rato"));
    rt.click("buscar-algo");
    asentar(&mut rt);
    assert_eq!(rt.state.pantalla, Pantalla::Buscar);
}

/// El botón solo está donde se está eligiendo qué ver.
#[test]
fn esta_donde_se_elige_que_ver() {
    let mut rt = escena("biblioteca-rejilla", 1120.0);
    let hay = |rt: &Runtime<State>| con_clave(rt, "que-veo").is_some();
    rt.update(|s, _| {
        crate::biblioteca::ir(
            s,
            crate::biblioteca::Sitio::Clase(crate::biblioteca::Clase::Musica),
        )
    });
    asentar(&mut rt);
    assert!(!hay(&rt));
    rt.update(|s, _| {
        crate::biblioteca::ir(
            s,
            crate::biblioteca::Sitio::Clase(crate::biblioteca::Clase::Peliculas),
        )
    });
    asentar(&mut rt);
    assert!(hay(&rt));
}
