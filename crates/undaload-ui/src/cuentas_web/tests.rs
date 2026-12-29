use rune::TextEdit;
use undaload_cuenta::Galleta;

use super::*;
use crate::paginas::Pagina;

const PIDE: &str = "Esa página pide entrar con una cuenta";

fn sesion() -> Sesion {
    let galleta = Galleta {
        dominio: ".video.example".into(),
        ruta: "/".into(),
        nombre: "sid".into(),
        valor: "secreto".into(),
        caduca: None,
        segura: true,
        solo_http: true,
    };
    Sesion::de("video.example", vec![galleta]).expect("sesión")
}

fn con_una_que_la_pide() -> State {
    let url = "https://www.video.example/1".to_owned();
    let mut s = State {
        dialogo: Some(Dialogo::Anadir {
            texto: TextEdit::new(url.clone()),
            carpeta: None,
        }),
        ..State::default()
    };
    s.pagina = Some(Pagina::nueva(url, Some(Err(PIDE.to_owned()))));
    s
}

fn poner_ventana(s: &mut State) -> oneshot::Receiver<()> {
    let (nueva, dejada) = Ventana::nueva();
    if let Some(Dialogo::CuentaWeb { ventana, .. }) = &mut s.dialogo {
        *ventana = Some(nueva);
    }
    dejada
}

#[test]
fn se_explica_antes_se_guarda_y_se_vuelve_a_lo_que_se_estaba_anadiendo() {
    let mut s = con_una_que_la_pide();
    desde_anadir(&mut s);
    assert!(
        matches!(&s.dialogo, Some(Dialogo::CuentaWeb { web, ventana: None, .. })
        if web == "video.example")
    );
    let mut ventana = poner_ventana(&mut s);
    let url = "https://www.video.example/1";

    // La respuesta de otra no cuenta.
    recibir(&mut s, "https://otra.example/1", Ok(Some(sesion())));
    assert!(s.preferencias.cuentas_web.is_empty());

    recibir(&mut s, url, Ok(Some(sesion())));
    assert!(s.preferencias.cuentas_web.contains("video.example"));
    assert!(ventana.try_recv().is_err());
    assert!(s.dialogo.is_none() && s.sacar_el_que_espera());
    assert!(
        matches!(&s.dialogo, Some(Dialogo::Anadir { texto, .. }) if texto.text == url),
        "vuelve con lo que había escrito"
    );
    let guardado = serde_json::to_string(&s.preferencias).expect("ajustes");
    assert!(!guardado.contains("secreto"));

    quitar(&mut s, "video.example");
    assert!(s.preferencias.cuentas_web.is_empty());
}

#[test]
fn cerrar_el_cuadro_cierra_la_ventana_y_no_se_guarda_nada() {
    let mut s = con_una_que_la_pide();
    desde_anadir(&mut s);
    let mut ventana = poner_ventana(&mut s);
    assert_eq!(ventana.try_recv(), Err(oneshot::error::TryRecvError::Empty));
    s.dialogo = None;
    assert_eq!(
        ventana.try_recv(),
        Err(oneshot::error::TryRecvError::Closed)
    );
    recibir(&mut s, "https://www.video.example/1", Ok(Some(sesion())));
    assert!(s.preferencias.cuentas_web.is_empty());
}

#[test]
fn si_no_se_llega_a_entrar_se_dice_y_se_puede_repetir() {
    let mut s = con_una_que_la_pide();
    desde_anadir(&mut s);
    for (fin, dicho) in [(Ok(None), None), (Err("no".to_owned()), Some("no"))] {
        let _ventana = poner_ventana(&mut s);
        recibir(&mut s, "https://www.video.example/1", fin);
        assert!(
            matches!(&s.dialogo, Some(Dialogo::CuentaWeb { ventana: None, fallo, .. })
            if fallo.as_deref() == dicho)
        );
    }
}

#[test]
fn en_privado_con_una_vpn_o_sin_cifrar_no_se_entra() {
    for (privada, interfaz, url) in [
        (true, "", "https://video.example/1"),
        (false, "utun4", "https://video.example/1"),
        (false, "", "http://video.example/1"),
    ] {
        let mut s = con_una_que_la_pide();
        s.preferencias.privada = privada;
        s.preferencias.interfaz = interfaz.to_owned();
        s.pagina = Some(Pagina::nueva(url.to_owned(), Some(Err(PIDE.to_owned()))));
        desde_anadir(&mut s);
        assert!(matches!(s.dialogo, Some(Dialogo::Anadir { .. })), "{url}");
    }
}

#[test]
fn se_dice_el_nombre_corto_de_la_web() {
    for (url, web) in [
        ("https://www.vimeo.com/1", Some("vimeo.com")),
        ("https://youtu.be/a", Some("youtube.com")),
        ("https://m.twitch.tv/a", Some("twitch.tv")),
        ("http://vimeo.com/1", None),
    ] {
        assert_eq!(web_de(url).as_deref(), web, "{url}");
    }
    assert!(es_de_google("youtube.com") && !es_de_google("noyoutube.com"));
}

#[test]
fn al_elegir_una_vpn_la_ventana_se_cierra_y_no_se_abre_otra() {
    let mut s = con_una_que_la_pide();
    desde_anadir(&mut s);
    let mut ventana = poner_ventana(&mut s);
    s.preferencias.interfaz = "utun4".to_owned();
    se_cierra(&mut s, &mut ventana);
}

/// Con un proxy, igual: esa ventana es de WebKit y saldría por fuera de él.
#[test]
fn al_poner_un_proxy_la_ventana_se_cierra_y_no_se_abre_otra() {
    let mut s = con_una_que_la_pide();
    s.preferencias.proxy.encendido = true;
    desde_anadir(&mut s);
    assert!(
        matches!(s.dialogo, Some(Dialogo::Anadir { .. })),
        "ni se ofrece"
    );
    s.preferencias.proxy.encendido = false;
    desde_anadir(&mut s);
    let mut ventana = poner_ventana(&mut s);
    s.preferencias.proxy.encendido = true;
    se_cierra(&mut s, &mut ventana);
}

fn se_cierra(s: &mut State, ventana: &mut oneshot::Receiver<()>) {
    al_cambiar_de_red(s);
    assert_eq!(
        ventana.try_recv(),
        Err(oneshot::error::TryRecvError::Closed)
    );
    entrar(s);
    assert!(
        matches!(&s.dialogo, Some(Dialogo::CuentaWeb { ventana: None, fallo: Some(f), .. })
        if f.contains("VPN o un proxy"))
    );
}
