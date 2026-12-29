use super::*;
use crate::state::Dialogo;

/// Cada prueba, el suyo: los que son iguales comparten la salida, y quitar uno los quita todos.
fn suyo(puerto: u16, usuario: &str, torrents: bool) -> Proxy {
    Proxy {
        puerto,
        ..uno(usuario, torrents)
    }
}

fn uno(usuario: &str, torrents: bool) -> Proxy {
    Proxy {
        encendido: true,
        socks: true,
        servidor: "203.0.113.20".into(),
        puerto: 1080,
        usuario: usuario.into(),
        torrents,
    }
}

fn con(proxy: Proxy, interfaz: &str) -> Preferencias {
    Preferencias {
        proxy,
        interfaz: interfaz.into(),
        ..Preferencias::default()
    }
}

fn escrito(servidor: &str, puerto: &str, usuario: &str, clave: &str) -> Cuadro {
    Cuadro {
        socks: false,
        servidor: TextEdit::new(servidor),
        puerto: TextEdit::new(puerto),
        usuario: TextEdit::new(usuario),
        clave: TextEdit::new(clave),
        torrents: false,
        probando: false,
        fallo: None,
    }
}

/// La regla con todo lo que puede haber a la vez.
#[test]
fn por_donde_va_cada_cosa_con_proxy_y_con_vpn() {
    let clave = Clave::Leida("secreta".into());
    let apagado = Proxy {
        encendido: false,
        ..suyo(1081, "", true)
    };
    let s = salidas(&con(apagado.clone(), ""), &clave);
    assert_eq!((s.torrents.as_deref(), s.de_la_app()), (None, None));
    let s = salidas(&con(apagado, "utun4"), &clave);
    assert_eq!(s.torrents.as_deref(), Some("utun4"));
    assert_eq!(s.de_la_app().as_deref(), Some("utun4"));

    // Sin torrents: ellos, por donde fueran; lo demás, por él.
    for vpn in ["", "utun4"] {
        let s = salidas(&con(suyo(1081, "", false), vpn), &Clave::SinLeer);
        assert_eq!(s.torrents.as_deref().unwrap_or(""), vpn);
        assert!(red::lo_es(&s.de_la_app().expect("por él")));
        let con_ellos = salidas(&con(suyo(1081, "", true), vpn), &Clave::SinLeer);
        assert_eq!(con_ellos.torrents, con_ellos.propia);
        assert_eq!(con_ellos.propia, s.propia, "es la misma salida");
        red::quitar(&s.propia.expect("por él"));
    }
    // Pide cuenta y no se sabe la contraseña: nada, y nunca por la VPN sola.
    let s = salidas(&con(suyo(1081, "ana", true), "utun4"), &Clave::SinLeer);
    assert_eq!(s.torrents.as_deref(), Some(red::SIN_LISTO));
    assert_eq!(s.de_la_app().as_deref(), Some(red::SIN_LISTO));
    // Tras restaurar una copia no se sale hasta que la persona elija su red.
    let s = salidas(&con(suyo(1081, "", false), RED_POR_ELEGIR), &clave);
    assert_eq!(s.de_la_app().as_deref(), Some(RED_POR_ELEGIR));
}

#[test]
fn se_entiende_lo_que_pega_la_persona() {
    let nada = Proxy::default();
    for (pegado, puerto, socks, servidor, cuenta) in [
        (
            "proxy.ejemplo.com",
            "8080",
            false,
            "proxy.ejemplo.com",
            None,
        ),
        (
            "proxy.ejemplo.com:8080",
            "",
            false,
            "proxy.ejemplo.com",
            None,
        ),
        (
            "socks5://ana:se:creta@proxy.ejemplo.com:8080",
            "",
            true,
            "proxy.ejemplo.com",
            Some(("ana", "se:creta")),
        ),
        ("http://203.0.113.5:8080/", "", false, "203.0.113.5", None),
        ("[2001:db8::7]:8080", "", false, "[2001:db8::7]", None),
        ("2001:db8::7", "8080", false, "2001:db8::7", None),
    ] {
        let mut c = escrito(pegado, puerto, "", "");
        let (p, clave) = leer(&mut c, &nada, &Clave::SinLeer).expect(pegado);
        assert_eq!(
            (p.socks, p.servidor.as_str(), p.puerto),
            (socks, servidor, 8080),
            "{pegado}"
        );
        assert_eq!(
            (p.usuario.as_str(), clave.as_deref().unwrap_or("")),
            cuenta.unwrap_or(("", "")),
            "{pegado}"
        );
    }
    for (servidor, puerto, usuario, clave) in [
        ("", "1080", "", ""),
        ("dos palabras", "1080", "", ""),
        ("proxy.ejemplo.com", "", "", ""),
        ("proxy.ejemplo.com", "0", "", ""),
        ("proxy.ejemplo.com", "70000", "", ""),
        ("proxy.ejemplo.com", "1080", "", "sin usuario"),
        ("proxy.ejemplo.com", "1080", "ana", ""),
        ("proxy.ejemplo.com", "1080", "ana\r\nX: y", "a"),
    ] {
        let mut c = escrito(servidor, puerto, usuario, clave);
        assert!(
            leer(&mut c, &nada, &Clave::SinLeer).is_err(),
            "{servidor} {puerto} {usuario}"
        );
    }
}

/// La contraseña guardada es de ese servidor: si se escribe otro, no se le manda.
#[test]
fn la_contrasena_guardada_no_va_a_otro_servidor() {
    let antes = uno("ana", false);
    let guardada = Clave::Leida("secreta".into());
    let mut mismo = escrito("203.0.113.20", "1080", "ana", "");
    assert_eq!(
        leer(&mut mismo, &antes, &guardada)
            .expect("el mismo")
            .1
            .as_deref(),
        Some("secreta")
    );
    for (servidor, puerto, usuario) in [
        ("203.0.113.21", "1080", "ana"),
        ("203.0.113.20", "1081", "ana"),
        ("203.0.113.20", "1080", "eva"),
    ] {
        let mut otro = escrito(servidor, puerto, usuario, "");
        assert!(leer(&mut otro, &antes, &guardada).is_err());
    }
    let dicho = format!("{guardada:?}");
    assert!(!dicho.contains("secreta"));
}

fn probando(s: &mut State) {
    abrir(s);
    if let Some(Dialogo::Proxy(c)) = &mut s.dialogo {
        c.probando = true;
    }
}

fn ya_probado(nuevo: Proxy, clave: Option<&str>) -> Probado {
    let por = red::poner(nuevo.con(clave), None);
    Probado {
        nuevo,
        clave: clave.map(str::to_owned),
        por,
    }
}

/// Se pone, se apaga, se vuelve a encender y se quita: en cada paso, por dónde sale todo.
#[test]
fn se_pone_se_apaga_y_se_quita() {
    let mut s = State::default();
    let salida = |s: &State| s.entorno.salida.interfaz();
    probando(&mut s);
    let que = ya_probado(suyo(1082, "ana", true), Some("secreta"));
    let suya = que.por.clone();
    probado(&mut s, que, Ok(()));
    assert!(s.dialogo.is_none());
    assert_eq!(salida(&s).as_deref(), Some(&*suya));
    assert_eq!(
        s.entorno.motores().salida_de_la_app().as_deref(),
        Some(&*suya)
    );
    assert!(como_va(&s).contains("203.0.113.20:1082"), "{}", como_va(&s));
    let escrito = serde_json::to_string(&s.preferencias).expect("ajustes");
    assert!(
        !escrito.contains("secreta"),
        "la contraseña no va en los ajustes"
    );

    falla(&mut s, &suya, Some(Fallo::NoContesta));
    assert!(como_va(&s).starts_with("No sale nada: el proxy no contesta"));
    assert_eq!(
        salida(&s).as_deref(),
        Some(&*suya),
        "caído, sigue siendo la única salida"
    );
    falla(&mut s, &suya, None);
    assert!(!como_va(&s).starts_with("No sale nada"));
    falla(&mut s, "proxy-de-la-app-de-otro", Some(Fallo::NoContesta));
    assert_eq!(s.fallo_proxy, None, "lo de uno que ya no está no cuenta");

    alternar(&mut s);
    assert_eq!(salida(&s), None);
    assert!(red::mirar(&suya).is_none(), "lo que iba por él se corta");
    alternar(&mut s);
    assert!(
        salida(&s).is_some_and(|p| red::lo_es(&p)),
        "se acuerda de cuál es"
    );
    quitar(&mut s);
    assert_eq!((salida(&s), s.preferencias.proxy.hay()), (None, false));
}

/// Si no va, no se pone; y si se cerró el cuadro mientras se probaba, tampoco, ni cambia la contraseña.
#[test]
fn si_no_va_o_se_cierra_el_cuadro_no_cambia_nada() {
    let mut s = State::default();
    probando(&mut s);
    let que = ya_probado(suyo(1083, "", false), None);
    let suya = que.por.clone();
    probado(&mut s, que, Err("El proxy no contesta".into()));
    assert!(matches!(&s.dialogo, Some(Dialogo::Proxy(c)) if c.fallo.is_some() && !c.probando));
    assert_eq!(s.entorno.salida.interfaz(), None);
    assert!(red::mirar(&suya).is_none());

    s.dialogo = None;
    let que = ya_probado(suyo(1083, "ana", false), Some("secreta"));
    let suya = que.por.clone();
    probado(&mut s, que, Ok(()));
    assert!(!s.preferencias.proxy.hay() && s.entorno.clave_proxy == Clave::SinLeer);
    assert!(red::mirar(&suya).is_none());
}

/// Hasta que el Llavero no da la contraseña no sale nada, y en cuanto la da, por él.
#[test]
fn sin_la_contrasena_no_sale_nada() {
    let mut s = State::default();
    s.preferencias.proxy = suyo(1084, "ana", true);
    aplicar(&mut s);
    assert_eq!(s.entorno.salida.interfaz().as_deref(), Some(red::SIN_LISTO));
    assert!(como_va(&s).contains("Llavero"));
    clave_leida(&mut s, Some("secreta".into()));
    let por = s.entorno.salida.interfaz().expect("por él");
    assert!(red::lo_es(&por) && por != red::SIN_LISTO);
    quitar(&mut s);
}
