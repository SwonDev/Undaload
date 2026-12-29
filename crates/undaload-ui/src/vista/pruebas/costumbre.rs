//! Lo que espera encontrar quien viene de qBittorrent, JDownloader o Plex.

use super::*;

fn elegir(rt: &mut Runtime<State>, lista: &str, opcion: &str) {
    rt.click_by_role("combobox", lista);
    seguir(rt);
    rt.click_by_role("option", opcion);
    asentar(rt);
}

/// Ajustes con solo lo que lleva esa palabra: así está todo a la vista.
fn ajustes_de(palabra: &str, ancho: f32) -> Runtime<State> {
    let mut rt = escena("ajustes", ancho);
    rt.state.selectores.filtro = rune::TextEdit::new(palabra);
    asentar(&mut rt);
    rt
}

/// Lo que se lee de cualquier modo: a la vista o con un lector de pantalla.
fn dice_en_algun_sitio(rt: &Runtime<State>, que: &str) -> bool {
    rt.elements().iter().any(|e| {
        let lleva = |t: &Option<String>| t.as_deref().is_some_and(|t| t.contains(que));
        lleva(&e.text) || lleva(&e.label)
    })
}

/// Se comparte hasta el doble o hasta la semana, lo que llegue antes; quitar uno no se lleva el otro.
#[test]
fn se_deja_de_compartir_por_lo_primero_que_llegue() {
    let mut rt = ajustes_de("dejar de compartir", 1120.0);
    let puesto = |rt: &Runtime<State>| {
        let p = &rt.state.preferencias;
        (p.ratio, p.dias_compartiendo)
    };
    assert!(!hay_control(&rt, "O, si llega antes"), "con «Nunca» sobra");
    elegir(&mut rt, "Dejar de compartir", "Al subir el doble");
    assert_eq!(puesto(&rt), (2.0, 0));
    elegir(&mut rt, "O, si llega antes", "Una semana después");
    assert_eq!(puesto(&rt), (2.0, 7));
    elegir(
        &mut rt,
        "Dejar de compartir",
        "Al subir tanto como descargó",
    );
    assert_eq!(puesto(&rt), (1.0, 7), "cambiar uno no quita el otro");
    elegir(&mut rt, "O, si llega antes", "Nada más");
    assert_eq!(puesto(&rt), (1.0, 0));
    elegir(&mut rt, "Dejar de compartir", "Un día después");
    assert_eq!(puesto(&rt), (0.0, 1));
    elegir(&mut rt, "O, si llega antes", "Al subir el doble");
    assert_eq!(puesto(&rt), (2.0, 1));
    elegir(&mut rt, "Dejar de compartir", "Nunca");
    assert_eq!(puesto(&rt), (0.0, 0));
}

/// Lo guardado de antes, o lo que ha puesto Sonarr, se enseña como es aunque no sea de lo que se ofrece.
#[test]
fn lo_ya_puesto_se_lee_como_es() {
    let mut rt = ajustes_de("dejar de compartir", 1120.0);
    for (ratio, dias, dicho) in [
        (0.0, 7, "Una semana después"),
        (2.0, 0, "Al subir el doble"),
        (1.2, 4, "Al subir 1,2 veces lo descargado"),
        (1.2, 4, "4 días después"),
    ] {
        rt.state.preferencias.ratio = ratio;
        rt.state.preferencias.dias_compartiendo = dias;
        asentar(&mut rt);
        assert!(se_lee(&rt, dicho), "{ratio} y {dias}: {:?}", textos(&rt));
    }
}

/// Un torrent con su propia regla enseña las dos, y cambiar una deja la otra al segundo.
#[test]
fn la_regla_de_un_torrent_tambien_son_dos() {
    use undaload_engines::store::ReglaCompartir;
    let mut rt = escena("torrent-control", 1120.0);
    let poner = |rt: &mut Runtime<State>, regla| {
        if let Some(Ok(d)) = &mut rt.state.detalle {
            d.ajustes.as_mut().expect("es un torrent").regla = regla;
        }
        asentar(rt);
    };
    poner(&mut rt, ReglaCompartir::General);
    assert!(!hay_control(&rt, "O, si llega antes"));
    let tiempo = Some(std::time::Duration::from_secs(90 * 60));
    poner(
        &mut rt,
        ReglaCompartir::Propia {
            ratio: Some(2.0),
            tiempo,
        },
    );
    let leido = |rt: &Runtime<State>, que: &str| {
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref().is_some_and(|t| t.contains(que)))
    };
    assert!(leido(&rt, "Al subir el doble") && leido(&rt, "90 min después"));
}

/// A las horas lentas se elige ahí mismo a cuánto, y es lo que recibe el motor.
#[test]
fn la_descarga_lenta_va_a_lo_que_se_elija() {
    for ancho in [1120.0, 390.0] {
        let mut rt = ajustes_de("descarga lenta", ancho);
        assert!(
            !hay_control(&rt, "Descarga en esas horas"),
            "sin horario sobra"
        );
        elegir(&mut rt, "Horario de descarga lenta", "De 8:00 a 18:00");
        let franja = |rt: &Runtime<State>| {
            let suya = rt.state.preferencias.franja_lenta().expect("con horario");
            (suya.bajada.map(u32::from), suya.subida.map(u32::from))
        };
        assert_eq!(
            franja(&rt),
            (Some(1 << 20), Some(128 << 10)),
            "la de siempre"
        );
        elegir(&mut rt, "Descarga en esas horas", "5 MB/s");
        elegir(&mut rt, "Subida en esas horas", "2 MB/s");
        assert_eq!(franja(&rt), (Some(5 << 20), Some(2 << 20)));
    }
}

/// De cien pegados se quitan todos de una vez para quedarse con unos pocos.
#[test]
fn del_lote_se_quitan_todos_de_una_vez() {
    let mut rt = escena("lote", 1120.0);
    let van = |rt: &Runtime<State>| rt.state.lote.as_ref().map_or(0, crate::lote::Lote::van);
    let habia = van(&rt);
    // Los dos a la vista y en el mismo renglón: el que no cambiaría nada, apagado.
    let boton = |rt: &Runtime<State>, clave: &str| con_clave(rt, clave).expect("botón");
    let (todos, ninguno) = (boton(&rt, "todos-los-enlaces"), boton(&rt, "ningun-enlace"));
    assert!(todos.rect[0] < ninguno.rect[0] && (todos.rect[1] - ninguno.rect[1]).abs() < 1.0);
    assert!(todos.disabled && !ninguno.disabled);
    rt.click("ningun-enlace");
    asentar(&mut rt);
    assert_eq!(van(&rt), 0);
    assert!(boton(&rt, "ningun-enlace").disabled);
    assert!(se_lee(&rt, "Ninguno elegido") && !se_lee(&rt, "Nada nuevo"));
    crate::lote::alternar(&mut rt.state, 0);
    asentar(&mut rt);
    assert!(se_lee(&rt, "1 para descargar"));
    rt.click("todos-los-enlaces");
    asentar(&mut rt);
    assert_eq!(van(&rt), habia);
}

/// Con dos enlaces ya es una lista; del cortado se dice cuál es, también cuando solo hay uno bueno.
#[test]
fn de_lo_pegado_se_ve_cada_enlace_y_el_que_esta_cortado() {
    for (cual, varios) in [("enlaces-varios", true), ("enlaces-en-lineas", true)] {
        let rt = escena(cual, 1120.0);
        assert_eq!(rt.state.lote.is_some(), varios, "{cual}");
        assert!(con_clave(&rt, "enlaces-pegados").is_some(), "{cual}");
    }
    for ancho in [1120.0, 390.0] {
        let rt = escena("lote", ancho);
        assert!(con_clave(&rt, "cortados").is_some(), "a {ancho}");
        let rt = escena("enlace-y-cortado", ancho);
        assert!(rt.state.lote.is_none());
        assert!(con_clave(&rt, "cortados").is_some(), "a {ancho}");
    }
}

#[test]
fn pegar_uno_bueno_y_uno_cortado_no_se_calla_el_cortado() {
    let mut rt = escena("descargas", 1120.0);
    let bueno = "magnet:?xt=urn:btih:08ada5a7a6183aae1e09d831df6748d566095a10&dn=Sintel";
    let texto = format!("{bueno}\nmagnet:?xt=urn:btih:08ada5a7");
    rt.update(|s, _| crate::runtime::pegar(s, &texto));
    asentar(&mut rt);
    assert!(con_clave(&rt, "cortados").is_some());
    rt.update(|s, _| {
        s.dialogo = None;
        crate::runtime::pegar(s, bueno);
    });
    asentar(&mut rt);
    assert!(con_clave(&rt, "cortados").is_none());
}

/// La clave no se enseña ni la dice un lector de pantalla hasta que se pide, y al irse se vuelve a tapar.
#[test]
fn la_clave_de_los_programas_esta_tapada() {
    let mut rt = escena("ajustes-api-qb", 1120.0);
    let clave = rt.state.casa.api_clave.clone();
    assert!(!dice_en_algun_sitio(&rt, &clave));
    for donde in ["En este Mac", "En la red de casa"] {
        assert!(dice_en_algun_sitio(&rt, donde), "{donde}");
        let copiar = format!("Copiar la dirección {}", crate::formato::minuscula(donde));
        assert!(boton_con(&rt, &copiar), "{copiar}");
    }
    rt.click_by_role("button", "Ver la contraseña");
    asentar(&mut rt);
    assert!(dice_en_algun_sitio(&rt, &clave));
    rt.state.ir_a(Pantalla::Descargas);
    rt.state.ir_a(Pantalla::Ajustes);
    asentar(&mut rt);
    assert!(!dice_en_algun_sitio(&rt, &clave));
}

/// El nombre de cada archivo se lee entero, con su final, y con todos sus botones al lado.
#[test]
fn de_cada_archivo_se_lee_el_nombre_y_como_acaba() {
    for ancho in [1120.0, 390.0] {
        let rt = escena("descarga-archivos", ancho);
        let nombres: Vec<ElementInfo> = rt
            .elements()
            .into_iter()
            .filter(|e| a_la_vista(e) && e.text.as_deref().is_some_and(|t| t.ends_with(".mkv")))
            .collect();
        assert!(!nombres.is_empty(), "a {ancho}");
        for n in nombres {
            assert!(!n.text_cut, "a {ancho}: {:?}", n.text);
        }
    }
}

/// Comprobar los trozos está donde lo busca quien viene de otro cliente: en el menú de la descarga. De lo que no es
/// un torrent no hay trozos que comprobar.
#[test]
fn comprobar_los_trozos_esta_en_el_menu_del_torrent() {
    use crate::descarga::{self, Que};
    let rt = escena("descargas", 1120.0);
    let s = &rt.state;
    let mut torrents = 0;
    for f in s.filas() {
        let hay = descarga::ofrece(&descarga::opciones(s, &f), Que::Comprobar).is_some();
        torrents += usize::from(hay);
        assert!(!hay || f.motor == undaload_engines::EngineKind::Rqbit && f.viva);
    }
    assert!(torrents > 0);
}

/// Si no cabe, lo principal es hacer sitio, y allí queda esperando lo que no cabía.
#[test]
fn si_no_cabe_lo_principal_es_hacer_sitio() {
    let mut rt = escena("serie-seguida", 1120.0);
    assert!(con_clave(&rt, "descargar").is_none());
    let elementos = rt.elements();
    let veces = elementos.iter().filter(|e| {
        let suyo = e.label.as_deref().or(e.text.as_deref());
        es_control(e) && suyo.is_some_and(|l| l.starts_with("Hacer sitio"))
    });
    assert_eq!(veces.count(), 1, "una vez basta");
    rt.click("hacer-sitio-para-esta");
    asentar(&mut rt);
    let espera = rt.state.biblioteca.despejar.para.as_ref();
    assert_eq!(espera.expect("se queda esperando").tamano, 1_200_000_000);

    let mut rt = escena("serie-seguida", 1120.0);
    rt.state.disco = Some((485_000_000_000, 994_000_000_000));
    asentar(&mut rt);
    assert!(con_clave(&rt, "descargar").is_some());
}

/// La calidad y la carpeta de una serie, desde su ficha: la regla sale rellena, y la que ya hay se cambia en vez de
/// perder lo suyo.
#[test]
fn la_regla_de_una_serie_sale_ya_rellena() {
    use crate::reglas::{Cuando, Limite, Regla};
    let borrador = |rt: &Runtime<State>| match &rt.state.dialogo {
        Some(Dialogo::Regla(b)) => (**b).clone(),
        otro => panic!("no se abre: {otro:?}"),
    };
    let mut rt = escena("serie-seguida", 1120.0);
    let de_series = Regla {
        cuando: Cuando::Clase(crate::biblioteca::Clase::Series),
        carpeta: "/tmp/Series".into(),
        idioma: None,
        limite: Limite::default(),
    };
    rt.state.preferencias.reglas.todas = vec![de_series];
    asentar(&mut rt);
    let abrir = |rt: &mut Runtime<State>| {
        rt.click("regla-de-la-serie");
        asentar(rt);
    };
    abrir(&mut rt);
    let b = borrador(&rt);
    assert_eq!(b.regla.cuando, Cuando::Serie("Caminandes".to_owned()));
    assert_eq!(b.regla.carpeta, std::path::Path::new("/tmp/Series"));
    assert!(b.de.is_none());

    let suya = Regla {
        idioma: Some("es".to_owned()),
        limite: Limite {
            lineas: Some(1080),
            bytes: None,
        },
        ..b.regla
    };
    rt.state.dialogo = None;
    rt.state.preferencias.reglas.todas = vec![suya.clone()];
    asentar(&mut rt);
    abrir(&mut rt);
    let b = borrador(&rt);
    assert_eq!((b.regla, b.de), (suya.clone(), Some(suya)));
}
