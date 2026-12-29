use undaload_navega::dicho::{Aviso as Dice, Orden};
use undaload_navega::router::Encargo;

use super::*;
use crate::claves::{Guardada, Para as DeQuien};
use crate::state::{Dialogo, Puertos};

const IP: Ipv4Addr = Ipv4Addr::new(10, 255, 77, 1);
const MAC: Ipv4Addr = Ipv4Addr::new(10, 255, 77, 50);
const TORRENT: Puerto = Puerto {
    puerto: 51413,
    tcp: true,
    udp: true,
};
const ED2K: Puerto = Puerto {
    puerto: 4662,
    tcp: true,
    udp: false,
};

/// En casa, con un router que no deja que las apps abran puertos.
fn en_casa(con_clave: bool) -> State {
    let mut s = State::default();
    s.router_solo.de_prueba = Some((IP, "casa".to_owned()));
    if con_clave {
        s.preferencias.claves = vec![Guardada {
            id: "r".to_owned(),
            para: DeQuien::Router {
                ip: IP,
                huella: "casa".to_owned(),
            },
        }];
        s.preferencias.entra_en_el_router = vec!["casa".to_owned()];
    }
    s
}

/// La app acaba de saber cómo están los puertos.
fn llega(s: &mut State, puertos: Puertos, ella: bool) {
    runtime::aplicar(s, Evento::Puertos(puertos, ella));
}

/// A qué ha entrado en el router, si ha entrado.
fn entra(s: &mut State) -> Option<Encargo> {
    let mut ordenes = s.navegador.del_callado.take()?;
    match ordenes.try_recv() {
        Ok(Orden::Router(encargo, como)) => {
            assert!(como.encargado && como.con_clave, "{como:?}");
            puente::en_su_red(s, "casa");
            Some(*encargo)
        }
        otra => panic!("lo primero es a qué va: {otra:?}"),
    }
}

/// Pone las dos reglas y las comprueba desde fuera.
fn pone_y_comprueba(s: &mut State, despues: Puertos) {
    for p in [TORRENT, ED2K] {
        puente::dice_el_callado(s, Dice::RouterGuarda(p));
    }
    puente::dice_el_callado(s, Dice::RouterPuesto);
    assert!(s.comprobando_puertos, "se mira desde fuera");
    llega(s, despues, true);
}

fn abiertos() -> Puertos {
    Puertos {
        bien: true,
        id_alta: Some(true),
        ..puente::sin_abrir()
    }
}

fn aviso(s: &mut State) -> (String, Option<Lleva>) {
    let a = s.aviso.take().expect("se dice");
    s.avisos_detras.clear();
    (a.texto, a.lleva)
}

/// De principio a fin sin una pregunta: entra, pone las reglas, comprueba y lo cuenta, con cómo deshacerlo. Y no se repite.
#[test]
fn con_la_clave_guardada_los_abre_sin_preguntar_y_lo_cuenta_al_acabar() {
    let mut s = en_casa(true);
    llega(&mut s, puente::sin_abrir(), false);
    let encargo = entra(&mut s).expect("entra sola");
    assert_eq!((encargo.ip, encargo.mac), (IP, MAC));
    assert_eq!(encargo.puertos, [TORRENT, ED2K]);
    assert!(encargo.sobran.is_empty());
    assert!(
        s.aviso.is_none() && s.dialogo.is_none(),
        "no se pone delante"
    );
    pone_y_comprueba(&mut s, abiertos());
    let (dice, lleva) = aviso(&mut s);
    assert_eq!(
        dice,
        "He abierto 4662 y 51413 en tu router. Ya te encuentran desde fuera"
    );
    assert_eq!(lleva, Some(Lleva::DeshacerPuertos));
    assert!(!dentro(&s) && !puente::hay_callado(&s), "ha salido");
    assert_eq!(s.preferencias.reglas_del_router.len(), 2);
    // Al abrir la app otro día el router sigue sin dejar que se los pidan, y ya están: no se entra a nada.
    for _ in 0..3 {
        llega(&mut s, puente::sin_abrir(), false);
    }
    assert!(entra(&mut s).is_none() && s.aviso.is_none());
}

/// La clave la guardó para otra cosa: entrar solo es otra decisión. Se dice una vez qué haría, y con un sí basta para siempre.
#[test]
fn con_la_clave_de_antes_no_entra_hasta_que_ella_lo_deja() {
    let mut s = en_casa(true);
    s.preferencias.entra_en_el_router.clear();
    llega(&mut s, puente::sin_abrir(), false);
    assert!(entra(&mut s).is_none(), "nadie se lo ha dejado");
    let (dice, lleva) = aviso(&mut s);
    assert!(dice.contains("Solo toca las reglas que pone"), "{dice}");
    assert_eq!(lleva, Some(Lleva::EntrarEnElRouter));
    llega(&mut s, puente::sin_abrir(), false);
    assert!(entra(&mut s).is_none() && s.aviso.is_none(), "una vez");
    // «Comprobar» tampoco es dejarle entrar: se le vuelve a ofrecer.
    llega(&mut s, puente::sin_abrir(), true);
    assert!(entra(&mut s).is_none());
    assert!(
        s.avisos_detras.is_empty(),
        "un aviso solo, y con su remedio"
    );
    assert_eq!(aviso(&mut s).1, Some(Lleva::EntrarEnElRouter));
    con_clave(&mut s);
    entra(&mut s).expect("ha dicho que sí");
    pone_y_comprueba(&mut s, abiertos());
    s.aviso = None;
    // Y desde ahí, sola: cambia el puerto y no se le pregunta.
    let mut otro = puente::sin_abrir();
    for r in otro.guia.iter_mut().flat_map(|g| &mut g.reglas) {
        r.puerto = if r.puerto == 51413 { 36940 } else { r.puerto };
    }
    llega(&mut s, otro, false);
    assert!(entra(&mut s).is_some());
    // En otro router, otro sí.
    let mut s = en_casa(true);
    s.preferencias.entra_en_el_router = vec!["la del pueblo".to_owned()];
    llega(&mut s, puente::sin_abrir(), false);
    assert!(entra(&mut s).is_none());
}

/// Que las reglas estén no es que lleguen: sin que conste, no se dice.
#[test]
fn sin_que_conste_no_se_dice_que_le_encuentran() {
    let mut s = en_casa(true);
    llega(&mut s, puente::sin_abrir(), false);
    entra(&mut s).expect("entra");
    pone_y_comprueba(&mut s, puente::sin_abrir());
    let (dice, _) = aviso(&mut s);
    assert!(dice.ends_with("Aún no ha entrado nadie"), "{dice}");
}

/// Sin clave no se pone un cuadro delante de quien no ha pedido nada: se dice, una vez en cada router.
#[test]
fn sin_clave_se_dice_una_vez_y_se_pone_cuando_ella_quiera() {
    let mut s = en_casa(false);
    llega(&mut s, puente::sin_abrir(), false);
    let (dice, lleva) = aviso(&mut s);
    assert!(dice.contains("Con su clave"), "{dice}");
    assert_eq!(lleva, Some(Lleva::ClaveDelRouter));
    assert!(s.dialogo.is_none());
    llega(&mut s, puente::sin_abrir(), false);
    assert!(s.aviso.is_none(), "una vez");
    // En otro router, otra.
    s.router_solo.de_prueba = Some((IP, "la del pueblo".to_owned()));
    llega(&mut s, puente::sin_abrir(), false);
    assert!(s.aviso.take().is_some());
    // Si lo pide ella, el cuadro sale en el momento.
    llega(&mut s, puente::sin_abrir(), true);
    assert!(espera_la_clave(&s) && entra(&mut s).is_none());
    assert!(!en_marcha(&s));
}

/// Un router puede cerrarse un rato si se insiste con una clave mala.
#[test]
fn tras_un_rechazo_no_se_insiste_hasta_que_haya_otra_clave() {
    let mut s = en_casa(true);
    llega(&mut s, puente::sin_abrir(), false);
    entra(&mut s).expect("entra");
    puente::dice_el_callado(&mut s, Dice::RouterParado(Parado::Clave));
    let (dice, lleva) = aviso(&mut s);
    assert!(dice.contains("No la pruebo más"), "{dice}");
    assert_eq!(lleva, Some(Lleva::ClaveDelRouter));
    for _ in 0..5 {
        llega(&mut s, puente::sin_abrir(), false);
    }
    assert!(entra(&mut s).is_none() && s.aviso.is_none());
    con_clave(&mut s);
    assert!(entra(&mut s).is_some(), "con otra, sí");
}

/// En esa lista solo ella sabe cuál es este Mac: la página la espera donde está, y al elegirlo sigue sola.
#[test]
fn si_hay_que_elegir_este_mac_la_espera_y_despues_sigue() {
    let mut s = en_casa(true);
    llega(&mut s, puente::sin_abrir(), false);
    entra(&mut s).expect("entra");
    puente::dice_el_callado(&mut s, Dice::RouterParado(Parado::Elegir));
    assert_eq!(aviso(&mut s).1, Some(Lleva::ElegirEnElRouter));
    assert!(puente::hay_callado(&s) && le_toca_elegir(&s), "sigue ahí");
    assert!(!en_marcha(&s), "a Undine no se le hace esperar");
    pone_y_comprueba(&mut s, abiertos());
    assert!(aviso(&mut s).0.starts_with("He abierto 4662 y 51413"));
    assert!(!puente::hay_callado(&s));
    // Si no la elige, se deja, y no se le dice otra vez.
    let mut s = en_casa(true);
    llega(&mut s, puente::sin_abrir(), false);
    entra(&mut s).expect("entra");
    puente::dice_el_callado(&mut s, Dice::RouterParado(Parado::Elegir));
    s.aviso = None;
    let vez = s.router_solo.vez;
    tarda(&mut s, vez - 1);
    assert!(le_toca_elegir(&s), "el plazo de antes ya no cuenta");
    tarda(&mut s, vez);
    assert!(!puente::hay_callado(&s) && s.aviso.is_none());
}

/// Ni la clave ni el usuario acaban en el diario, en los ajustes o en lo que se escribe al depurar.
#[test]
fn la_clave_no_se_escribe_en_ningun_sitio() {
    const CLAVE: &str = "Pez-Azul-7731";
    let mut s = en_casa(false);
    llega(&mut s, puente::sin_abrir(), true);
    let Some(Dialogo::Clave(c)) = &mut s.dialogo else {
        panic!("sin cuadro");
    };
    c.usuario = rune::TextEdit::new("ana-la-del-router");
    c.clave = rune::TextEdit::new(CLAVE).secure();
    crate::claves::alternar_recordar(&mut s);
    crate::claves::guardar(&mut s);
    let mut ordenes = s.navegador.del_callado.take().expect("entra");
    puente::en_su_red(&mut s, "casa");
    puente::dice_el_callado(&mut s, Dice::PideClaveRouter);
    let mut dada = false;
    while let Ok(orden) = ordenes.try_recv() {
        let escrita = format!("{orden:?}");
        assert!(
            !escrita.contains(CLAVE) && !escrita.contains("ana-la"),
            "{escrita}"
        );
        dada |= matches!(&orden, Orden::ClaveRouter(Some(c)) if c.clave == CLAVE);
    }
    assert!(dada, "a su página sí llega");
    puente::dice_el_callado(&mut s, Dice::RouterParado(Parado::Clave));
    assert!(!s.claves.hay_dicha(), "la de una vez se olvida");
    let visto = [
        serde_json::to_string(&s.preferencias).expect("ajustes"),
        format!("{:?} {:?} {:?}", s.router_solo, s.aviso, s.mensajes),
        s.puertos
            .as_ref()
            .map(Puertos::para_modelo)
            .unwrap_or_default(),
        crate::claves::para_el_modelo(&s)
            .unwrap_or_default()
            .to_owned(),
    ];
    for v in visto {
        assert!(!v.contains(CLAVE) && !v.contains("ana-la"), "{v}");
    }
}

/// Lo que puede ser del momento se vuelve a intentar, cada vez más tarde; lo que no va a cambiar, no.
#[test]
fn un_intento_por_cada_cambio_y_con_espera() {
    for (por, vuelve) in [
        (Parado::NoAbre, true),
        (Parado::SinGuardar, true),
        (Parado::Perdida, false),
        (Parado::Pregunta, false),
    ] {
        let mut s = en_casa(true);
        llega(&mut s, puente::sin_abrir(), false);
        entra(&mut s).expect("entra");
        puente::dice_el_callado(&mut s, Dice::RouterParado(por.clone()));
        assert_eq!(aviso(&mut s).1, Some(Lleva::Puertos), "{por:?}");
        llega(&mut s, puente::sin_abrir(), false);
        assert!(entra(&mut s).is_none(), "{por:?}: seguido, no");
        let ultimo = s.router_solo.ultimo.as_mut().expect("se recuerda");
        assert_eq!(ultimo.desde.is_some(), vuelve, "{por:?}");
        if vuelve {
            // Ha pasado el rato.
            ultimo.desde = Some(Instant::now());
            llega(&mut s, puente::sin_abrir(), false);
            entra(&mut s).expect("otra vez");
            puente::dice_el_callado(&mut s, Dice::RouterParado(por.clone()));
            assert!(s.aviso.is_none(), "{por:?}: lo mismo no se dice dos veces");
        }
        // Con otro puerto ya es otra cosa.
        let mut otro = puente::sin_abrir();
        if let Some(g) = &mut otro.guia {
            for r in &mut g.reglas {
                r.puerto = if r.puerto == 51413 { 36940 } else { r.puerto };
            }
        }
        llega(&mut s, otro, false);
        assert!(entra(&mut s).is_some(), "{por:?}: ha cambiado");
    }
}

/// Es lo que más pasa: el router le da a este Mac otra dirección. Se quita la regla de antes, que es suya, y se pone hacia la
/// de ahora.
#[test]
fn si_este_mac_cambia_de_direccion_las_reglas_van_detras() {
    use undaload_engines::manager::{Causa, Mudanza};
    let mut s = en_casa(true);
    llega(&mut s, puente::sin_abrir(), false);
    entra(&mut s).expect("entra");
    pone_y_comprueba(&mut s, abiertos());
    let ahora = Ipv4Addr::new(10, 255, 77, 61);
    let mudado = |causa| {
        let mut p = puente::sin_abrir();
        if let Some(g) = &mut p.guia {
            g.mac = Some(ahora.into());
        }
        p.mudanza = Some(Mudanza {
            antes: Some(MAC),
            ahora,
            causa,
        });
        p
    };
    llega(
        &mut s,
        mudado(Causa::OtraDireccion { intruso: None }),
        false,
    );
    let encargo = entra(&mut s).expect("entra sola");
    assert_eq!(encargo.mac, ahora);
    let sobran: Vec<_> = encargo.sobran.iter().map(|x| (x.mac, x.puerto)).collect();
    assert_eq!(sobran, [(MAC, TORRENT), (MAC, ED2K)]);
    for sobra in encargo.sobran {
        puente::dice_el_callado(&mut s, Dice::RouterQuita(sobra));
    }
    assert!(s.preferencias.reglas_del_router.is_empty(), "ya no están");
    // En otra red de la casa, o con otro aparato repartiendo direcciones, tocar este router no arregla nada.
    let intruso = Some(Ipv4Addr::new(10, 255, 77, 9));
    for causa in [
        Causa::OtraRed { en_casa: true },
        Causa::OtraDireccion { intruso },
    ] {
        let mut s = en_casa(true);
        llega(&mut s, mudado(causa), false);
        assert!(entra(&mut s).is_none());
    }
}

/// «Deshacer» y apagar el ajuste es lo mismo: se quitan las que puso la app, y solo esas.
#[test]
fn apagarlo_quita_tambien_las_de_la_pagina() {
    let mut s = en_casa(true);
    llega(&mut s, puente::sin_abrir(), false);
    entra(&mut s).expect("entra");
    pone_y_comprueba(&mut s, abiertos());
    let de_otra_red = ReglaPuesta {
        router: IP,
        huella: "la del pueblo".to_owned(),
        mac: MAC,
        puerto: 6881,
        tcp: true,
        udp: true,
    };
    s.preferencias.reglas_del_router.push(de_otra_red.clone());
    s.aviso = None;
    deshacer(&mut s);
    assert!(!s.preferencias.abrir_puerto);
    let encargo = entra(&mut s).expect("entra a quitarlas");
    assert!(encargo.puertos.is_empty() && quitando(&s));
    assert_eq!(encargo.sobran.len(), 2, "la de otra red, no");
    for sobra in encargo.sobran {
        puente::dice_el_callado(&mut s, Dice::RouterQuita(sobra));
    }
    puente::dice_el_callado(&mut s, Dice::RouterPuesto);
    assert!(
        !s.comprobando_puertos,
        "no se vuelve a pedir nada al router"
    );
    assert_eq!(aviso(&mut s).0, "He quitado 4662 y 51413 de tu router");
    assert_eq!(s.preferencias.reglas_del_router, [de_otra_red]);
    // Con el ajuste apagado no se vuelve a entrar.
    llega(&mut s, puente::sin_abrir(), false);
    assert!(entra(&mut s).is_none());
}

/// Si no sale en la lista puede estar en otro sitio: no se da por quitada.
#[test]
fn lo_que_no_se_ve_quitado_no_se_da_por_quitado() {
    let mut s = en_casa(true);
    llega(&mut s, puente::sin_abrir(), false);
    entra(&mut s).expect("entra");
    pone_y_comprueba(&mut s, abiertos());
    s.aviso = None;
    deshacer(&mut s);
    let encargo = entra(&mut s).expect("entra");
    puente::dice_el_callado(&mut s, Dice::RouterQuita(encargo.sobran[0]));
    puente::dice_el_callado(&mut s, Dice::RouterPuesto);
    let (dice, _) = aviso(&mut s);
    assert!(
        dice.contains("No encuentro") && dice.contains("4662"),
        "{dice}"
    );
    assert_eq!(s.preferencias.reglas_del_router.len(), 1);
}

/// Más allá del router no arregla nada entrar en él. Se dice por qué, una vez.
#[test]
fn si_el_operador_comparte_la_direccion_no_se_entra() {
    for (delante, dice) in [
        (Delante::IpCompartida, "Tu operador comparte"),
        (Delante::OtroRouter, "Hay dos routers seguidos"),
    ] {
        let mut s = en_casa(true);
        let p = || Puertos {
            guia: None,
            delante: Some(delante),
            ..puente::sin_abrir()
        };
        llega(&mut s, p(), false);
        assert!(entra(&mut s).is_none());
        assert!(aviso(&mut s).0.starts_with(dice));
        llega(&mut s, p(), false);
        assert!(s.aviso.is_none(), "una vez");
    }
}

/// Con la búsqueda privada no se llega al router, y con el ajuste apagado no se le pide nada.
#[test]
fn hay_cuando_no_se_entra() {
    let no: [fn(&mut State); 4] = [
        |s| s.preferencias.privada = true,
        |s| s.preferencias.abrir_puerto = false,
        // En otra red, esa dirección es otro aparato.
        |s| s.router_solo.de_prueba = Some((Ipv4Addr::new(10, 1, 1, 1), "bar".to_owned())),
        // Para usar la clave hace falta su dedo.
        |s| s.preferencias.claves_con_touch = true,
    ];
    for (i, cambia) in no.into_iter().enumerate() {
        let mut s = en_casa(true);
        cambia(&mut s);
        llega(&mut s, puente::sin_abrir(), false);
        assert!(entra(&mut s).is_none(), "{i}");
    }
}

/// La persona está en la página del router: dos a la vez se estorbarían.
#[test]
fn si_ella_esta_en_el_router_no_se_entra() {
    let mut s = en_casa(true);
    s.puertos = Some(puente::sin_abrir());
    let _ordenes = puente::de_mentira(&mut s, undaload_navega::dicho::Por::Normal);
    puente::abrir_router(&mut s);
    assert!(puente::va_ella_por_el_router(&s));
    llega(&mut s, puente::sin_abrir(), false);
    assert!(entra(&mut s).is_none());
}

/// Del que no se enseña solo se atiende lo del router: ni enlaces, ni archivos.
#[test]
fn del_que_no_se_ensena_solo_se_atiende_lo_del_router() {
    let mut s = en_casa(true);
    llega(&mut s, puente::sin_abrir(), false);
    entra(&mut s).expect("entra");
    puente::dice_el_callado(
        &mut s,
        Dice::Bajar(vec!["https://a.example/x.zip".to_owned()]),
    );
    assert!(s.dialogo.is_none() && s.aviso.is_none());
}

/// Ocupado por otro aparato: su regla no se toca, y los de eD2k no los elige la app.
#[test]
fn lo_de_otro_aparato_no_se_quita() {
    let mut s = en_casa(true);
    llega(&mut s, puente::sin_abrir(), false);
    entra(&mut s).expect("entra");
    puente::dice_el_callado(&mut s, Dice::RouterParado(Parado::Ocupado(ED2K)));
    let (dice, lleva) = aviso(&mut s);
    assert_eq!(dice, "El puerto 4662 ya lo usa otro aparato de tu casa");
    assert_eq!(lleva, Some(Lleva::Puertos));
}

/// El de torrents lo tiene otro aparato: se usa otro, sin preguntar y sin tocar la regla ajena. Lo que se cuenta y lo que se
/// recuerda es el nuevo.
#[test]
fn si_un_puerto_es_de_otro_aparato_sigue_con_otro() {
    let mut s = en_casa(true);
    llega(&mut s, puente::sin_abrir(), false);
    let mut ordenes = s.navegador.del_callado.take().expect("entra");
    puente::en_su_red(&mut s, "casa");
    assert!(matches!(ordenes.try_recv(), Ok(Orden::Router(..))));
    puente::cambia_de_puerto(&mut s, 51413, 36940);
    let Ok(Orden::RouterPuertos(Ok(puertos))) = ordenes.try_recv() else {
        panic!("se le dice al que está dentro");
    };
    let nuevo = Puerto {
        puerto: 36940,
        ..TORRENT
    };
    assert_eq!(puertos, [nuevo, ED2K]);
    for p in [nuevo, ED2K] {
        puente::dice_el_callado(&mut s, Dice::RouterGuarda(p));
    }
    puente::dice_el_callado(&mut s, Dice::RouterPuesto);
    llega(&mut s, abiertos(), true);
    assert_eq!(
        aviso(&mut s).0,
        "He abierto 4662 y 36940 en tu router. Ya te encuentran desde fuera"
    );
    let suyos: Vec<u16> = s
        .preferencias
        .reglas_del_router
        .iter()
        .map(|r| r.puerto)
        .collect();
    assert_eq!(suyos, [36940, 4662]);
}

#[test]
fn los_numeros_se_dicen_juntos_y_por_orden() {
    assert_eq!(numeros(&[TORRENT, ED2K, TORRENT]), "4662 y 51413");
    assert_eq!(numeros(&[ED2K]), "4662");
}

/// El cuadro en el que se pide solo dura lo que tarda en ponerla.
#[test]
fn desde_el_aviso_se_pone_la_clave() {
    let mut s = en_casa(false);
    llega(&mut s, puente::sin_abrir(), false);
    poner_la_clave(&mut s);
    let Some(Dialogo::Clave(c)) = &s.dialogo else {
        panic!("sin cuadro");
    };
    assert!(c.ahora && c.router && c.recordar);
}
