use std::sync::Mutex;

use super::*;

fn seg(n: u64) -> Duration {
    Duration::from_secs(n)
}

/// Un estado sin nada en marcha, y lo que se le ha pedido hacer al Mac.
fn con(que: AlAcabar) -> (State, Arc<Mutex<Vec<AlAcabar>>>) {
    let pedido = Arc::new(Mutex::new(Vec::new()));
    let apunta = pedido.clone();
    let mut s = State {
        poder: Arc::new(move |que| {
            apunta.lock().expect("pedido").push(que);
            Ok(())
        }),
        ..State::default()
    };
    elegir(&mut s, que);
    (s, pedido)
}

const NADA: Marcha = Marcha {
    bajan: 0,
    se_comparten: 3,
    se_comprueban: 0,
    se_analizan: 0,
    trabaja: false,
    asistente: false,
    musica: false,
    tele: false,
    video: false,
};

#[test]
fn avisa_un_minuto_y_se_olvida_antes_de_hacerlo() {
    for que in [AlAcabar::Dormir, AlAcabar::Apagar] {
        let (mut s, pedido) = con(que);
        let ya = Instant::now();
        let pasa = |s: &mut State, m: Marcha, n: u64| latir(s, m, ya + seg(n), &mut Tx::default());
        let bajando = Marcha { bajan: 1, ..NADA };
        pasa(&mut s, bajando, 0);
        pasa(&mut s, NADA, 1_000);
        assert!(s.dialogo.is_none(), "puede estar entre una cosa y otra");
        pasa(&mut s, NADA, 1_021);
        assert!(matches!(s.dialogo, Some(Dialogo::PorApagar)));
        assert_eq!(quedan(&s, ya + seg(1_041)), Some(40));
        pasa(&mut s, NADA, 1_080);
        assert!(pedido.lock().expect("pedido").is_empty(), "aún no");
        assert!(!pasa(&mut s, NADA, 1_082));
        assert_eq!(*pedido.lock().expect("pedido"), [que]);
        assert_eq!(s.bandeja.al_acabar, AlAcabar::Nada);
        assert!(s.dialogo.is_none());
        // Al despertar no vuelve a pasar.
        pasa(&mut s, NADA, 9_000);
        pasa(&mut s, NADA, 9_999);
        assert_eq!(pedido.lock().expect("pedido").len(), 1);
    }
}

#[test]
fn se_para_con_un_boton_y_espera_a_lo_que_empiece_despues() {
    let (mut s, pedido) = con(AlAcabar::Apagar);
    let ya = Instant::now();
    let mut tx = Tx::default();
    latir(&mut s, NADA, ya, &mut tx);
    latir(&mut s, NADA, ya + seg(21), &mut tx);
    assert!(s.dialogo.is_some());
    // Empieza otra a mitad del aviso: se quita, se espera a ella y se avisa otra vez.
    latir(&mut s, Marcha { bajan: 1, ..NADA }, ya + seg(50), &mut tx);
    assert!(s.dialogo.is_none());
    assert_eq!(s.bandeja.al_acabar, AlAcabar::Apagar);
    latir(&mut s, NADA, ya + seg(200), &mut tx);
    latir(&mut s, NADA, ya + seg(221), &mut tx);
    assert_eq!(quedan(&s, ya + seg(221)), Some(60), "un minuto entero");
    elegir(&mut s, AlAcabar::Nada);
    assert!(s.dialogo.is_none());
    latir(&mut s, NADA, ya + seg(900), &mut tx);
    latir(&mut s, NADA, ya + seg(999), &mut tx);
    assert!(pedido.lock().expect("pedido").is_empty());
}

/// Quien está escribiendo no se queda sin lo escrito ni sin Mac.
#[test]
fn a_quien_escribe_no_se_le_apaga() {
    let (mut s, pedido) = con(AlAcabar::Dormir);
    s.dialogo = Some(Dialogo::Anadir {
        texto: rune::TextEdit::new("https://ejemplo.org/algo.zip"),
        carpeta: None,
    });
    let ya = Instant::now();
    for n in [0, 21, 60, 120, 400] {
        latir(&mut s, NADA, ya + seg(n), &mut Tx::default());
    }
    assert!(pedido.lock().expect("pedido").is_empty());
    assert!(matches!(s.dialogo, Some(Dialogo::Anadir { .. })));
}

/// Sin la app de verdad detrás no hay con qué apagar nada.
#[test]
fn de_serie_no_se_puede_apagar() {
    assert!((State::default().poder)(AlAcabar::Apagar).is_err());
}
