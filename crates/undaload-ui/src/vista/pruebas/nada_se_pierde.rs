//! Que nadie pierda nada ni se quede sin saber: a cuánto queda el modo tranquilo, en qué idioma está, dónde ha ido lo
//! borrado, si cabe lo que se mueve y si queda otra copia.

use std::sync::Arc;

use undaload_engines::descomprimir::Marcha;
use undaload_engines::manager::Parecido;

use super::*;
use crate::biblioteca::acciones::Cuadro;
use crate::biblioteca::{self, Noticia, Sitio, despejar, repetidos};
use crate::menus::{Sobre, sobre};
use crate::runtime::{self, Evento};

fn ofrece(s: &State, cual: &Sobre, nombre: &str) -> bool {
    let hoja = sobre::hoja(s, cual);
    hoja.grupos.iter().flatten().any(|l| l.nombre == nombre)
}

#[test]
fn el_modo_tranquilo_dice_como_se_para_todo_con_la_tecla_que_tenga() {
    let mut rt = escena("descargas", 1120.0);
    rt.update(|s, _| runtime::alternar_tranquilo(s));
    let dicho = |rt: &Runtime<State>| rt.state.aviso.as_ref().expect("se dice").detalle.clone();
    assert!(dicho(&rt).contains("128 KB/s"), "{}", dicho(&rt));
    assert!(
        dicho(&rt).ends_with("Para pararlo todo, ⌥⌘P"),
        "{}",
        dicho(&rt)
    );
    // Sin nada que parar no hace falta.
    let mut rt = escena("inicio", 1120.0);
    rt.state.transferencias.clear();
    rt.update(|s, _| runtime::alternar_tranquilo(s));
    assert!(!dicho(&rt).contains("Para pararlo"), "{}", dicho(&rt));
}

#[test]
fn en_espanol_es_lo_mismo_que_escribirlo_al_buscar() {
    let mut rt = escena("resultados", 1120.0);
    rt.update(|s, _| s.reordenar());
    seguir(&mut rt);
    let total = rt.state.resultados.len();
    rt.click("solo-en-espanol");
    seguir(&mut rt);
    let hay = &rt.state.resultados;
    assert!(
        !hay.is_empty() && hay.len() < total,
        "{} de {total}",
        hay.len()
    );
    assert!(hay.iter().all(|r| r.hit.idioma.incluye_espanol()));
    assert!(con_clave(&rt, "solo-en-espanol").is_some(), "consta arriba");
    assert!(!se_lee(&rt, "en español"), "y no otra vez en la cuenta");
    assert!(
        con_clave(&rt, "condiciones").is_some(),
        "y cómo ver los demás"
    );
    rt.click("solo-en-espanol");
    seguir(&mut rt);
    assert_eq!(rt.state.resultados.len(), total);
    // Sin nada en español no hay nada que elegir.
    rt.update(|s, _| {
        let b = s.busqueda.as_mut().expect("busca");
        for r in &mut b.brutos {
            r.hit.idioma = undaload_sources::idioma::Idioma::Ingles;
        }
        s.soltar_orden();
    });
    seguir(&mut rt);
    assert!(con_clave(&rt, "solo-en-espanol").is_none());
}

#[test]
fn a_la_papelera_se_va_desde_el_aviso_y_desde_el_fondo_de_descargas() {
    let mut rt = escena("biblioteca-deshacer", 1120.0);
    let aviso = Sobre::Aviso(Box::new(rt.state.aviso.clone().expect("aviso")));
    let fondo = Sobre::Fondo(Pantalla::Descargas);
    assert!(ofrece(&rt.state, &aviso, "Ver la Papelera"));
    assert!(ofrece(&rt.state, &fondo, "Ver la Papelera"));
    rt.click("aviso-papelera");
    seguir(&mut rt);
    assert_eq!(rt.state.biblioteca.sitio, Sitio::Papelera);
    assert!(rt.state.aviso.is_none());
    // Estando ya en ella no hay adónde ir.
    rt.update(|s, _| s.avisar_con_vuelta("3 archivos en la Papelera", String::new()));
    seguir(&mut rt);
    assert!(con_clave(&rt, "aviso-deshacer").is_some());
    assert!(con_clave(&rt, "aviso-papelera").is_none());

    // Lo que se puede deshacer sin haber pasado por ella no lleva allí.
    let mut rt = escena("biblioteca-deshacer", 1120.0);
    rt.update(|s, _| {
        biblioteca::acciones::apilar(s, biblioteca::acciones::Vuelta::Recientes(Vec::new()));
    });
    seguir(&mut rt);
    assert!(con_clave(&rt, "aviso-papelera").is_none());
    rt.state.biblioteca.papelera.clear();
    assert!(!ofrece(&rt.state, &fondo, "Ver la Papelera"), "vacía");
}

/// En el lateral, la Papelera está entre lo que no se desplaza: se ve siempre, también vacía, con la Biblioteca plegada o no,
/// y en una ventana baja las filas se juntan antes que salirse o taparse.
#[test]
fn la_papelera_esta_siempre_en_el_lateral() {
    for (medida, letra) in [
        ((1512.0, 900.0), 1.0),
        ((1120.0, 740.0), 1.6),
        ((1120.0, 420.0), 1.0),
        ((1120.0, 500.0), 1.6),
    ] {
        for (desplegada, llena) in [(true, true), (true, false), (false, true), (false, false)] {
            let app = App::new(crate::app_spec_aislada());
            let mut rt = app.headless_runtime(medida, Env::new(true, 1.0));
            let (_, preparar) = ESCENAS
                .iter()
                .find(|(n, _)| *n == "biblioteca-papelera")
                .expect("escena");
            preparar(&mut rt.state);
            rt.set_system_text_scale(letra);
            rt.update(|s, _| {
                s.preferencias.biblioteca.desplegada = desplegada;
                if !llena {
                    s.biblioteca.papelera.clear();
                }
                biblioteca::ir(s, Sitio::Todo);
            });
            seguir(&mut rt);
            let caso = format!("{medida:?}, letra {letra}, {desplegada}, {llena}");
            let filas = [
                "seccion-Descargas",
                "seccion-Biblioteca",
                "sitio-papelera",
                "seccion-Fuentes",
                "seccion-Ajustes",
                "equipo",
            ];
            let filas = filas.map(|clave| donde(&rt, clave));
            for par in filas.windows(2) {
                assert!(par[1][1] >= par[0][1] + par[0][3] - 0.5, "{caso}: {par:?}");
            }
            let [_, y, _, h] = filas[5];
            assert!(y + h <= medida.1, "{caso}: se sale, {}", y + h);
            let dicho = con_clave(&rt, "sitio-papelera").and_then(|e| e.label);
            let dicho = dicho.expect("se oye");
            assert_eq!(dicho, if llena { "Papelera, 3" } else { "Papelera" });
        }
    }
    let rt = escena("biblioteca-lista", 390.0);
    assert!(con_clave(&rt, "tira-sitio-papelera").is_some());
}

/// Desde Descargas, por la fila del lateral o, si no se ve, por su botón junto al de la carpeta, con cuántas cosas hay: uno
/// de los dos y no los dos. A la vuelta se está donde se estaba.
#[test]
fn a_la_papelera_se_va_desde_la_cabecera_de_descargas_y_se_vuelve() {
    for (ancho, abierto) in [
        (1512.0, true),
        (1120.0, true),
        (1120.0, false),
        (390.0, true),
    ] {
        let con_lateral = abierto && ancho > 390.0;
        let abrir = |nombre: &str| {
            let mut rt = escena(nombre, ancho);
            rt.state.lateral.set_open(abierto);
            asentar(&mut rt);
            rt
        };
        let mut rt = abrir("descargas");
        let boton = con_clave(&rt, "ver-papelera").is_some();
        assert_eq!(boton, !con_lateral, "{ancho} {abierto}");
        rt.click(if con_lateral {
            "sitio-papelera"
        } else {
            "ver-papelera"
        });
        seguir(&mut rt);
        assert_eq!(rt.state.pantalla, Pantalla::Biblioteca);
        assert!(se_lee(&rt, "No hay nada tirado desde aquí"), "{ancho}");
        rt.click("volver-a-descargas");
        seguir(&mut rt);
        assert_eq!(rt.state.pantalla, Pantalla::Descargas, "{ancho}");

        let rt = abrir("descargas-tiradas");
        assert_eq!(fuera_de_su_panel(&rt, ancho), Vec::<String>::new());
        if con_lateral {
            assert!(con_clave(&rt, "ver-papelera").is_none(), "{ancho}");
            continue;
        }
        // Las dos juntas y en el mismo renglón: la carpeta y la Papelera.
        let [carpeta, papelera] = ["abrir-carpeta", "ver-papelera"].map(|c| donde(&rt, c));
        let hueco = papelera[0] - carpeta[0] - carpeta[2];
        assert!((0.0..24.0).contains(&hueco), "{ancho}: {hueco}");
        assert!((papelera[1] + papelera[3] / 2.0 - carpeta[1] - carpeta[3] / 2.0).abs() < 1.0);
        let boton = con_clave(&rt, "ver-papelera").expect("está");
        assert_eq!(
            boton.label.as_deref(),
            Some("Ver la Papelera: 3 archivos"),
            "{ancho}"
        );
    }
}

/// Lo que su motor borra al quitarlo no va a la Papelera: se dice antes, con su nombre, y al acabar.
#[test]
fn lo_que_no_puede_ir_a_la_papelera_se_dice_antes_y_despues() {
    let mut rt = escena("quitar-varias", 1120.0);
    let nombre = |rt: &Runtime<State>| match &rt.state.dialogo {
        Some(Dialogo::QuitarVarias {
            la_que_se_borra, ..
        }) => la_que_se_borra.clone().expect("una sola"),
        _ => panic!("pregunta"),
    };
    let suyo = nombre(&rt);
    assert!(se_lee(
        &rt,
        &format!("{suyo} está a medias en eD2k: se borra y no se puede recuperar.")
    ));
    assert!(se_lee(&rt, "Las demás, a la Papelera") && !se_lee(&rt, "Mover a la Papelera"));
    // Si ninguna tiene nada que tirar, no se ofrece la Papelera.
    rt.update(|s, _| {
        if let Some(Dialogo::QuitarVarias {
            ids,
            propias,
            se_borran,
            la_que_se_borra,
            ..
        }) = &mut s.dialogo
        {
            (*propias, *se_borran, *la_que_se_borra) = (0, ids.len(), None);
        }
    });
    seguir(&mut rt);
    assert!(se_lee(&rt, "Quitar y borrar") && !se_lee(&rt, "a la Papelera"));

    let rt = escena("descargas-tiradas", 1120.0);
    let aviso = rt.state.aviso.as_ref().expect("se dice");
    assert_eq!(aviso.texto, "2 descargas en la Papelera");
    let borrada = "«Cómic.cbz» se ha borrado: estaba a medias en eD2k";
    assert_eq!(aviso.detalle, borrada);
    assert!(con_clave(&rt, "aviso-deshacer").is_some());
    assert!(con_clave(&rt, "aviso-papelera").is_some());
    // Sola, el aviso no nombra la Papelera ni ofrece deshacer.
    let mut s = State::default();
    s.biblioteca.se_borran = vec![("c".into(), "«Cómic.cbz»".into())];
    biblioteca::recibir(&mut s, Noticia::Tiradas(vec!["c".into()], Vec::new(), None));
    let aviso = s.aviso.as_ref().expect("se dice");
    assert_eq!((aviso.texto.as_str(), aviso.lleva), (borrada, None));
}

/// Lo que usa otra descarga se queda, y se dice. Y el aviso que ofrece deshacer dura el doble que los demás.
#[test]
fn lo_que_usa_otra_descarga_se_dice_y_deshacer_da_tiempo() {
    let mut s = State::default();
    let tiradas = |s: &mut State, apuntes| {
        biblioteca::recibir(s, Noticia::SeQuedan(1));
        biblioteca::recibir(s, Noticia::Tiradas(vec!["a".into()], apuntes, None));
        s.aviso.clone().expect("se dice")
    };
    let se_queda = "1 archivo se queda en su sitio: lo usa otra descarga";
    let aviso = tiradas(&mut s, Vec::new());
    assert_eq!((aviso.texto.as_str(), aviso.lleva), (se_queda, None));
    for (visto, dura) in [(aviso, 5.0), (tiradas(&mut s, vec![7]), 10.0)] {
        s.aviso = Some(visto);
        runtime::contar_aviso(&mut s, 0.0, true, false);
        assert!(
            !runtime::contar_aviso(&mut s, dura - 0.5, true, false),
            "{dura}"
        );
        assert!(
            runtime::contar_aviso(&mut s, dura + 0.5, true, false),
            "{dura}"
        );
    }
}

/// Que ya no esté lo que se tiró se dice una vez, sin nombrarlo, y no se achaca a la app: en la Papelera vacía, y con un
/// aviso donde no se lee. No ha salido bien nada. Y al vaciar desde aquí, cuánto se libera.
#[test]
fn la_papelera_vaciada_fuera_se_cuenta_y_vaciar_dice_cuanto_libera() {
    let rt = escena("papelera-vaciada-fuera", 1120.0);
    assert!(se_lee(&rt, "Había 3 archivos y ya no están"));
    assert_eq!(rt.state.aviso, None, "ya se lee en ella");

    let con_aviso = |rt: &Runtime<State>| {
        let aviso = rt.state.aviso.as_ref().expect("se dice");
        assert_eq!(
            aviso.texto,
            "3 archivos que tiraste ya no están en la Papelera"
        );
        assert!(aviso.detalle.starts_with("No los ha sacado Undaload"));
        assert_eq!(
            aviso.tono,
            crate::state::Tono::Ojo,
            "sin la marca de lo que sale bien"
        );
    };
    con_aviso(&escena("papelera-vaciada-en-buscar", 1120.0));
    // Si queda algo, la Papelera enseña lo que queda y no dice lo que falta.
    let mut rt = escena("biblioteca-papelera", 1120.0);
    biblioteca::recibir(&mut rt.state, Noticia::YaNoEstan(3));
    // Sin dejar pasar lo que dura un aviso.
    asentar(&mut rt);
    assert!(!se_lee(&rt, "Había 3 archivos y ya no están"));
    con_aviso(&rt);

    let mut rt = escena("biblioteca-papelera", 1120.0);
    rt.click("vaciar-papelera");
    seguir(&mut rt);
    assert!(se_lee(&rt, "¿Borrar para siempre?") && se_lee(&rt, "Esto no se puede deshacer"));
    assert!(se_lee(&rt, "3 archivos · se liberan "));
    rt.key(KeyEvent::from(Key::Escape));
    seguir(&mut rt);
    assert_eq!(
        rt.state.biblioteca.papelera.len(),
        3,
        "sin decir que sí, nada"
    );
}

#[test]
fn no_se_mueve_lo_que_no_cabe_y_se_dice_lo_que_se_cierra() {
    let rt = escena("mudar-carpeta-sin-sitio", 1120.0);
    assert!(con_clave(&rt, "moverlas-tambien").expect("está").disabled);
    assert!(!con_clave(&rt, "dejar-donde-estan").expect("está").disabled);
    assert!(se_lee(&rt, "Allí no caben"));

    let mut rt = escena("mudar-carpeta", 1120.0);
    assert!(!con_clave(&rt, "moverlas-tambien").expect("está").disabled);
    assert!(con_clave(&rt, "mudar-ojo").is_none());
    let dialogo = rt.state.dialogo.clone();
    let mut viendo = escena("reproductor", 1120.0);
    viendo.state.dialogo.clone_from(&dialogo);
    seguir(&mut viendo);
    assert!(se_lee(&viendo, "se cierra lo que estás viendo"));
    rt.state.dialogo = None;
}

/// Dentro del mismo disco mover no ocupa más, por poco sitio que quede.
#[test]
fn en_el_mismo_disco_cabe_siempre() {
    let s = escena("inicio", 1120.0).state;
    let aqui = std::env::temp_dir();
    assert_eq!(
        crate::sitio::no_cabe_lo_de(&s, &aqui, &aqui, u64::MAX),
        None
    );
}

#[test]
fn al_mover_se_ve_por_donde_va_y_se_deja_solo_mientras_se_puede() {
    let mut rt = escena("torrent-moviendo", 1120.0);
    assert!(se_lee(&rt, "Moviendo los datos · 42 %"));
    // Se repinta cuando cambia lo que se lee, y no más.
    rt.update(|s, _| {
        crate::comprimidos::latir(s);
        assert!(!crate::comprimidos::latir(s));
        s.moviendo["a1"].de_muestra(3, 6);
        assert!(crate::comprimidos::latir(s));
    });
    rt.click("dejar-de-mover");
    seguir(&mut rt);
    assert!(rt.state.moviendo["a1"].parada());
    assert!(con_clave(&rt, "dejar-de-mover").is_none());
    assert!(se_lee(&rt, "Dejándolo como estaba"));
    // Sin copiar nada, en el mismo disco, no hay cifra ni equis.
    rt.state
        .moviendo
        .insert("a1".into(), Arc::new(Marcha::default()));
    seguir(&mut rt);
    assert!(se_lee(&rt, "Moviendo los datos") && !se_lee(&rt, "Moviendo los datos ·"));
    assert!(con_clave(&rt, "dejar-de-mover").is_none());

    let rt = escena("mudando-carpeta", 1120.0);
    assert!(se_lee(&rt, "Moviendo la 3 de 23 · 42 %"));
}

#[test]
fn si_no_queda_ninguna_copia_se_dice_antes() {
    let mut rt = escena("despejar", 1120.0);
    rt.update(|s, _| despejar::alternar(s, &[1]));
    seguir(&mut rt);
    assert!(con_clave(&rt, "sin-copia").is_none(), "queda la otra");
    rt.update(|s, _| despejar::alternar(s, &[90]));
    seguir(&mut rt);
    assert!(se_lee(&rt, "No quedará ninguna copia de «"));
    assert!(hay_control_con(&rt, "que no libera sitio"));

    // Sin haber buscado repetidos basta con lo leído otra vez, y una que ya no está no es otra copia.
    let mut fichas: Vec<biblioteca::Ficha> = rt
        .state
        .biblioteca
        .fichas
        .iter()
        .map(|f| (**f).clone())
        .collect();
    fichas.truncate(3);
    let ids: Vec<i64> = fichas.iter().map(|f| f.e.id).collect();
    for f in &mut fichas {
        f.e.huella = Some("igual".into());
    }
    let con = |rt: &mut Runtime<State>, fichas: &[biblioteca::Ficha]| {
        rt.state.biblioteca.repetidos.paso = repetidos::Paso::Nada;
        rt.state.biblioteca.poner_fichas(Arc::new(fichas.to_vec()));
        repetidos::se_van_todas(&rt.state, &ids[..2].iter().copied().collect())
    };
    assert_eq!(con(&mut rt, &fichas), None, "queda la tercera");
    fichas[2].e.falta = true;
    assert!(con(&mut rt, &fichas).is_some());

    // Y quitándolas desde Descargas se dice lo mismo.
    fichas[0].e.descarga = Some("una".into());
    fichas[1].e.descarga = Some("otra".into());
    assert!(con(&mut rt, &fichas).is_some());
    let con_ellas = |d: &[&str]| repetidos::se_van_con(&rt.state, &d.iter().copied().collect());
    assert_eq!(con_ellas(&["una"]), None);
    assert!(con_ellas(&["una", "otra"]).is_some());
}

fn hay_control_con(rt: &Runtime<State>, trozo: &str) -> bool {
    let nombres = rt.elements().into_iter().filter_map(|e| e.accessible_name);
    nombres.into_iter().any(|n| n.contains(trozo))
}

/// Donde no hay nada, o algo ha fallado, hay un botón que lleva a hacer algo, y se ve cuál es.
#[test]
fn lo_vacio_y_lo_fallado_tienen_salida() {
    let mut rt = escena("conversaciones-vacia", 1120.0);
    rt.click("empezar-una");
    asentar(&mut rt);
    assert!(!rt.state.conversaciones.a_la_vista, "lleva a hablar");
    let mut rt = escena("traer-fallo", 1120.0);
    rt.click("traer-otra-vez");
    rt.frame(0.02);
    assert!(!se_lee(&rt, "el puerto está ocupado"), "lo vuelve a mirar");
    // En Descargas, el botón de buscar es el lleno: se distingue del de al lado.
    let rt = escena("descargas-vacias", 1120.0);
    let fondo = |clave: &str| con_clave(&rt, clave).expect("está").fill;
    assert_ne!(fondo("ir-a-buscar"), fondo("ir-a-traer"));
}

#[test]
fn una_carpeta_con_su_disco_fuera_se_puede_buscar_y_si_falta_algo_se_pregunta() {
    let mut rt = escena("biblioteca-pegas", 1120.0);
    assert!(se_lee(&rt, "Conecta «Cine»"));
    // Es lo único que se puede hacer con ella: va donde las demás tienen «Ver», y no en letra pequeña más abajo.
    let [izq, arriba, ancho, _] = donde(&rt, "buscar-carpeta");
    let [corazon, su_arriba, ..] = donde(&rt, "ficha-favorito");
    assert!(ancho > 200.0 && izq + ancho <= corazon && (arriba - su_arriba).abs() < 4.0);
    let llega = |rt: &mut Runtime<State>, estan, faltan| {
        let hay = Parecido {
            carpeta: "/Volumes/Películas".into(),
            estan,
            faltan,
        };
        let noticia = Noticia::Parecida("/Volumes/Cine".into(), Ok(hay));
        rt.update(|s, _| runtime::aplicar(s, Evento::Biblioteca(noticia)));
        // Mirarlo después no valdría: el aviso ya se habría ido.
        let dicho = rt.state.aviso.take().map(|a| a.texto);
        seguir(rt);
        dicho
    };
    let dicho = llega(&mut rt, 0, 9);
    assert!(rt.state.dialogo.is_none());
    assert!(dicho.is_some_and(|d| d.starts_with("No es la misma carpeta")));
    assert_eq!(llega(&mut rt, 7, 2), None);
    assert!(se_lee(&rt, "Están 7 de 9 archivos"));
    assert!(matches!(
        rt.state.dialogo,
        Some(Dialogo::Biblioteca(Cuadro::Faltan { .. }))
    ));
    // Con todo en su sitio no se pregunta nada.
    rt.state.dialogo = None;
    assert_eq!(llega(&mut rt, 9, 0), None);
    assert!(rt.state.dialogo.is_none());
}

/// Recién abierta la app no se sabe qué hay: no se dice que no haya nada hasta haberlo mirado.
#[test]
fn hasta_haber_mirado_no_se_dice_que_no_hay_nada() {
    for (nombre, leyendo, nada) in [
        (
            "descargas-leyendo",
            "Leyendo tus descargas",
            "Aquí verás lo que descargues",
        ),
        (
            "conversaciones-leyendo",
            "Leyendo tus conversaciones",
            "Todavía no hay ninguna",
        ),
    ] {
        for ancho in [1120.0, 390.0] {
            let mut rt = escena(nombre, ancho);
            assert!(
                se_lee(&rt, leyendo) && !se_lee(&rt, nada),
                "{nombre} a {ancho}"
            );
            rt.update(|s, _| {
                runtime::aplicar(s, Evento::Motores(Err("no se pudo leer".into())));
                runtime::aplicar(s, Evento::Conversaciones(Err("no se pudo leer".into())));
            });
            asentar(&mut rt);
            assert!(
                !se_lee(&rt, leyendo),
                "{nombre} a {ancho}: ya ha contestado"
            );
        }
    }
}

/// Los huecos de lo que va a llegar no dicen qué se espera: si se alarga, sale escrito encima, y no mueve nada.
#[test]
fn lo_que_tarda_dice_que_es() {
    for (nombre, dicho) in [
        ("biblioteca-leyendo", "Abriendo tu Biblioteca"),
        ("compras-cargando", "Leyendo tus compras"),
        ("explorar-cargando", "Preguntando qué modelos hay"),
    ] {
        for ancho in [1120.0, 390.0] {
            let rt = escena(nombre, ancho);
            let e = rt.elements().into_iter();
            let mut suyo =
                e.filter(|e| e.path.contains("/tarda/") && e.text.as_deref() == Some(dicho));
            let [x, y, w, h] = suyo
                .next()
                .unwrap_or_else(|| panic!("{nombre} no lo dice"))
                .rect;
            assert!(
                x > 0.0 && x + w < ancho && y + h < ALTO,
                "{nombre} a {ancho}: no se ve"
            );
        }
    }
}
