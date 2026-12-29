//! La Biblioteca, mirada y desplazada.

use rune::{ElementInfo, Runtime};

use super::{ANCHOS, a_la_vista, asentar, con_clave, escena, se_lee, textos};
use crate::biblioteca::acciones::Cuadro;
use crate::state::{Dialogo, State};

/// Con la ventana baja no caben los tres sitios en los que sale lo buscado: se llega al último desplazándose.
#[test]
fn se_llega_al_ultimo_documento_en_el_que_sale_lo_buscado() {
    const ALTO: f32 = 360.0;
    let cabe = |rt: &Runtime<State>, trozo: &str| {
        rt.elements().iter().any(|e| {
            e.text.as_deref().is_some_and(|t| t.contains(trozo)) && e.rect[1] + e.rect[3] <= ALTO
        })
    };
    let mut rt = escena("biblioteca-por-dentro", 1120.0);
    rt.set_viewport((1120.0, ALTO), 1.0);
    asentar(&mut rt);
    assert!(cabe(&rt, "Don Quijote de la Mancha"));
    assert!(!cabe(&rt, "la voz…"), "con esta altura no cabe el último");
    rt.wheel(700.0, 260.0, -600.0);
    asentar(&mut rt);
    assert!(cabe(&rt, "la voz…"), "{:?}", textos(&rt));
}

/// Mientras se vuelve a calcular sin nada que enseñar aún, se ve lo que se ve al cargar, no un hueco en blanco.
#[test]
fn mientras_se_calcula_no_se_queda_en_blanco() {
    let mut rt = escena("biblioteca-rejilla", 1120.0);
    rt.state.biblioteca.a_medio_calcular();
    rt.frame(0.02);
    let huecos = rt.elements();
    let dentro = huecos
        .iter()
        .filter(|e| e.path.contains("/biblioteca-cuerpo/"));
    assert!(dentro.count() > 10, "se ven las portadas que van a llegar");
}

/// Por fecha, las fotos de una carpeta van una a una, y así se cuentan.
#[test]
fn las_fotos_por_fecha_se_cuentan_una_a_una() {
    let rt = escena("biblioteca-por-meses", 1120.0);
    assert!(se_lee(&rt, "12 fotos"), "{:?}", textos(&rt));
}

/// Un archivo de la Biblioteca se saca de la ventana cogiéndolo por el nombre, lo enseñe como lo enseñe.
#[test]
fn de_la_biblioteca_se_saca_por_el_nombre() {
    let base = std::env::temp_dir().join(format!("undaload-sacar-{}", std::process::id()));
    std::fs::create_dir_all(&base).expect("carpeta");
    let suyo = base.join("suyo.mkv");
    std::fs::write(&suyo, "algo").expect("archivo");
    for nombre in [
        "biblioteca-rejilla",
        "biblioteca-lista",
        "biblioteca-columnas",
        "biblioteca-serie",
    ] {
        let mut rt = escena(nombre, 1512.0);
        rt.update(|s, _| {
            crate::biblioteca::soltar(s);
        });
        asentar(&mut rt);
        let suelto = |e: &ElementInfo| {
            let id = e.key.as_deref()?.strip_prefix("e:")?.parse::<i64>().ok()?;
            (e.role == "option" && a_la_vista(e)).then_some(id)
        };
        let id = rt.elements().iter().find_map(suelto).expect(nombre);
        let ruta = suyo.clone();
        rt.update(move |s, _| {
            let mut fichas: Vec<_> = s.biblioteca.fichas.iter().map(|f| (**f).clone()).collect();
            let f = fichas.iter_mut().find(|f| f.e.id == id).expect("ficha");
            f.e.ruta = ruta;
            s.biblioteca.poner_fichas(std::sync::Arc::new(fichas));
        });
        asentar(&mut rt);
        let dentro = format!("/e:{id}/");
        let elementos = rt.elements();
        // El nombre es lo más ancho que se lee en su fila.
        let rotulo = elementos
            .iter()
            .filter(|e| e.path.contains(&dentro) && e.text.is_some())
            .max_by(|a, b| a.rect[2].total_cmp(&b.rect[2]))
            .unwrap_or_else(|| panic!("{nombre}: sin nombre"));
        let [x, y, w, h] = rotulo.rect;
        let (x, y) = (x + w.min(40.0) * 0.5, y + h * 0.5);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_move(x + 30.0, y + 6.0);
        let sale = rt.take_drag_out().map(|d| d.item.paths().to_vec());
        rt.pointer_up(x + 30.0, y + 6.0);
        assert_eq!(sale, Some(vec![suyo.clone()]), "{nombre}");
    }
    std::fs::remove_dir_all(&base).expect("borrar");
}

/// Las vistas y los sitios en los que se elige algo, Adultos y una colección incluidos.
const DONDE_SE_ELIGE: [&str; 6] = [
    "biblioteca-rejilla",
    "biblioteca-lista",
    "biblioteca-columnas",
    "biblioteca-suya-coleccion",
    "biblioteca-adultos",
    "biblioteca-serie",
];

/// Las que se pueden elegir y se ven enteras, en su orden.
fn elegibles(rt: &Runtime<State>) -> Vec<String> {
    let de_la_biblioteca = |k: &str| k.starts_with("e:") || k.starts_with("g:");
    rt.elements()
        .iter()
        .filter(|e| e.role == "option" && a_la_vista(e) && e.visible[3] >= e.rect[3] - 0.5)
        .filter_map(|e| e.key.clone())
        .filter(|k| de_la_biblioteca(k))
        .collect()
}

/// El punto de una portada o de una fila en el que no hay ningún botón.
pub(super) fn sitio_de(rt: &Runtime<State>, clave: &str) -> (f32, f32) {
    let [x, y, w, h] = super::donde(rt, clave);
    (x + w * 0.3, y + (h * 0.5).min(90.0))
}

pub(super) fn clic(rt: &mut Runtime<State>, (x, y): (f32, f32)) {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.02);
}

pub(super) fn pasar(rt: &mut Runtime<State>, segundos: f32) {
    for _ in 0..(segundos / 0.05).ceil() as usize {
        rt.frame(0.05);
    }
}

pub(super) fn hay(rt: &Runtime<State>, clave: &str) -> bool {
    super::con_clave(rt, clave).is_some()
}

fn con_todo_suelto(nombre: &str, ancho: f32) -> Runtime<State> {
    let mut rt = escena(nombre, ancho);
    rt.update(|s, _| {
        crate::biblioteca::soltar(s);
        s.biblioteca.abierta = None;
    });
    asentar(&mut rt);
    rt
}

/// Un clic elige una y saca su ficha, que sigue a la que se elija después, también con las flechas.
#[test]
fn una_elegida_abre_su_ficha_y_la_sigue() {
    use rune::{Key, KeyEvent};
    for nombre in DONDE_SE_ELIGE {
        let mut rt = con_todo_suelto(nombre, 1512.0);
        let primera = elegibles(&rt)[0].clone();
        let aqui = sitio_de(&rt, &primera);
        clic(&mut rt, aqui);
        assert_eq!(rt.state.biblioteca.elegidas.len(), 1, "{nombre}");
        pasar(&mut rt, 0.8);
        assert!(hay(&rt, "ficha-biblioteca"), "{nombre}: sin ficha");
        assert_eq!(rt.state.biblioteca.abierta.as_ref(), Some(&primera));
        assert!(!hay(&rt, "barra-elegidas"), "{nombre}: con la ficha sobra");
        let segunda = elegibles(&rt)[1].clone();
        let aqui = sitio_de(&rt, &segunda);
        clic(&mut rt, aqui);
        assert_eq!(
            rt.state.biblioteca.abierta.as_ref(),
            Some(&segunda),
            "{nombre}: no sigue al ratón"
        );
        rt.key(KeyEvent::from(Key::Up));
        rt.frame(0.02);
        assert_eq!(
            rt.state.biblioteca.abierta.as_ref(),
            Some(&primera),
            "{nombre}: no sigue a las flechas"
        );
    }
}

/// Quien cierra la ficha se queda sin ella, y lo de una se hace en la barra: no baila al ir de una a otra ni tapa nada.
#[test]
fn sin_ficha_una_elegida_saca_la_barra() {
    for nombre in DONDE_SE_ELIGE {
        let mut rt = con_todo_suelto(nombre, 1512.0);
        let primera = elegibles(&rt)[0].clone();
        let aqui = sitio_de(&rt, &primera);
        clic(&mut rt, aqui);
        pasar(&mut rt, 0.8);
        rt.click("ver-ficha");
        pasar(&mut rt, 0.8);
        assert!(!hay(&rt, "ficha-biblioteca"), "{nombre}: no se cierra");
        assert!(
            rt.state.preferencias.biblioteca.sin_ficha,
            "{nombre}: se olvida"
        );
        assert!(hay(&rt, "barra-elegidas"), "{nombre}: sin barra");
        // La última que se ve entera: la barra acorta la lista y no la tapa.
        let ultima = elegibles(&rt).pop().expect("alguna");
        let aqui = sitio_de(&rt, &ultima);
        clic(&mut rt, aqui);
        for _ in 0..16 {
            assert!(hay(&rt, "barra-elegidas"), "{nombre}: baila");
            rt.frame(0.05);
        }
        assert!(!hay(&rt, "ficha-biblioteca"), "{nombre}: vuelve sola");
        let (fila, barra) = (
            super::donde(&rt, &ultima),
            super::donde(&rt, "barra-elegidas"),
        );
        assert!(fila[1] + fila[3] <= barra[1] + 0.5, "{nombre}: la tapa");
        // Y con su tecla, otra vez.
        rt.key(rune::KeyEvent {
            key: rune::Key::Command('i'),
            mods: rune::Mods {
                cmd: true,
                ..rune::Mods::default()
            },
        });
        pasar(&mut rt, 0.8);
        assert!(
            hay(&rt, "ficha-biblioteca") && !hay(&rt, "barra-elegidas"),
            "{nombre}"
        );
        assert!(!rt.state.preferencias.biblioteca.sin_ficha);
    }
}

/// Escape, como siempre: primero quita la ficha y deja lo elegido, y otra vez lo suelta. Y no es cerrarla: vuelve.
#[test]
fn escape_quita_la_ficha_y_despues_suelta() {
    let mut rt = con_todo_suelto("biblioteca-rejilla", 1512.0);
    let primera = elegibles(&rt)[0].clone();
    let aqui = sitio_de(&rt, &primera);
    clic(&mut rt, aqui);
    pasar(&mut rt, 0.8);
    let escape = || rune::KeyEvent::from(rune::Key::Escape);
    rt.key(escape());
    pasar(&mut rt, 0.8);
    assert!(!hay(&rt, "ficha-biblioteca") && hay(&rt, "barra-elegidas"));
    assert_eq!(rt.state.biblioteca.elegidas.len(), 1);
    rt.key(escape());
    pasar(&mut rt, 0.8);
    assert!(rt.state.biblioteca.elegidas.is_empty() && !hay(&rt, "barra-elegidas"));
    let aqui = sitio_de(&rt, &primera);
    clic(&mut rt, aqui);
    pasar(&mut rt, 0.8);
    assert!(hay(&rt, "ficha-biblioteca"));
}

/// Cada cosa de la barra vale con una sola.
#[test]
fn con_una_sola_la_barra_hace_cada_cosa() {
    let mut rt = con_todo_suelto("biblioteca-suya-coleccion", 1512.0);
    rt.update(|s, _| crate::runtime::preferir(s, |p| p.biblioteca.sin_ficha = true));
    let suya = elegibles(&rt)[1].clone();
    let aqui = sitio_de(&rt, &suya);
    clic(&mut rt, aqui);
    pasar(&mut rt, 0.8);
    let id = rt.state.biblioteca.elegidos()[0];
    let favorito = |rt: &Runtime<State>| rt.state.biblioteca.ficha(id).expect("está").e.favorito;
    let antes = favorito(&rt);
    rt.click("barra-favorito");
    rt.frame(0.02);
    assert_ne!(favorito(&rt), antes, "favorito");
    for (boton, que) in [
        ("barra-mas", "más opciones"),
        ("barra-coleccion", "colección"),
    ] {
        rt.click(boton);
        rt.frame(0.05);
        let sale = rt.popup_menu().is_some() || rt.state.dialogo.is_some();
        assert!(sale, "{que}");
        if rt.popup_menu().is_some() {
            rt.resolve_popup(None).expect("se cierra");
        }
        rt.update(|s, _| s.dialogo = None);
        pasar(&mut rt, 0.3);
    }
    rt.click("barra-soltar");
    pasar(&mut rt, 0.5);
    assert!(rt.state.biblioteca.elegidas.is_empty() && !hay(&rt, "barra-elegidas"));
}

/// El menú del botón derecho sale en todas las vistas, sobre una ya elegida y sobre otra, y es de la que se ha pulsado.
#[test]
fn el_boton_derecho_saca_el_menu_de_la_que_se_pulsa() {
    for nombre in DONDE_SE_ELIGE {
        let mut rt = con_todo_suelto(nombre, 1512.0);
        let dos = elegibles(&rt)[..2].to_vec();
        let aqui = sitio_de(&rt, &dos[0]);
        clic(&mut rt, aqui);
        pasar(&mut rt, 0.8);
        for clave in &dos {
            let (x, y) = sitio_de(&rt, clave);
            rt.secondary_down(x, y);
            rt.secondary_up(x, y);
            rt.frame(0.03);
            assert!(rt.popup_menu().is_some(), "{nombre}: {clave} sin menú");
            assert_eq!(
                rt.state.biblioteca.elegidas.first(),
                Some(clave),
                "{nombre}"
            );
            rt.resolve_popup(None).expect("se cierra");
            pasar(&mut rt, 0.5);
        }
    }
}

/// Dos clics seguidos en la última de su fila entran en ella: la ficha y la barra esperan, y no se la llevan de debajo.
#[test]
fn dos_clics_seguidos_no_caen_en_otra_cosa() {
    for sin_ficha in [false, true] {
        let mut rt = con_todo_suelto("biblioteca-rejilla", 1265.0);
        rt.update(move |s, _| {
            crate::runtime::preferir(s, |p| p.biblioteca.sin_ficha = sin_ficha);
        });
        asentar(&mut rt);
        let grupo = "g:serie:caminandes";
        let (x, y) = sitio_de(&rt, grupo);
        for _ in 0..2 {
            clic(&mut rt, (x, y));
            pasar(&mut rt, 0.15);
        }
        pasar(&mut rt, 0.6);
        assert!(rt.state.biblioteca.dentro.is_some(), "no ha entrado");
    }
}

/// El corazón sale al señalar la portada y la pone o la quita de Favoritos sin elegirla.
#[test]
fn el_corazon_de_la_portada_vale_de_un_clic() {
    let mut rt = con_todo_suelto("biblioteca-rejilla", 1265.0);
    let (x, y) = sitio_de(&rt, "e:2");
    rt.pointer_move(x, y);
    pasar(&mut rt, 0.4);
    let suyo = |rt: &Runtime<State>| {
        let elementos = rt.elements();
        let e = elementos
            .iter()
            .find(|e| e.key.as_deref() == Some("gustar") && e.path.contains("/e:2/"))
            .expect("el corazón");
        let [x, y, w, h] = e.rect;
        (x + w / 2.0, y + h / 2.0)
    };
    let favorito = |rt: &Runtime<State>| rt.state.biblioteca.ficha(2).expect("está").e.favorito;
    for esperado in [true, false] {
        let aqui = suyo(&rt);
        clic(&mut rt, aqui);
        assert_eq!(favorito(&rt), esperado);
        assert!(rt.state.biblioteca.elegidas.is_empty(), "no la elige");
        pasar(&mut rt, 0.6);
    }
}

/// En estrecho no hay sitio al lado: sale la barra, y desde ella se va a la ficha y se vuelve sin que se dé por cerrada.
#[test]
fn en_estrecho_la_barra_lleva_a_la_ficha() {
    for nombre in ["biblioteca-rejilla", "biblioteca-lista"] {
        let mut rt = con_todo_suelto(nombre, 390.0);
        let primera = elegibles(&rt)[0].clone();
        let aqui = sitio_de(&rt, &primera);
        clic(&mut rt, aqui);
        pasar(&mut rt, 0.8);
        assert!(
            hay(&rt, "barra-elegidas") && !hay(&rt, "ficha-biblioteca"),
            "{nombre}"
        );
        rt.click("barra-ficha-suya");
        pasar(&mut rt, 0.6);
        assert!(hay(&rt, "ficha-biblioteca"), "{nombre}");
        rt.update(|s, _| crate::biblioteca::al_lado::cerrar(s));
        pasar(&mut rt, 0.6);
        assert!(hay(&rt, "barra-elegidas"), "{nombre}: al volver");
        assert!(!rt.state.preferencias.biblioteca.sin_ficha, "{nombre}");
    }
}

/// Con la letra al 150 %, en la rejilla nada pisa la fila de abajo, y en las cabeceras y la lista nada se corta.
#[test]
fn con_la_letra_grande_la_biblioteca_se_lee_entera() {
    for (nombre, ancho) in [
        ("biblioteca-rejilla", 1120.0),
        ("biblioteca-rejilla", 390.0),
        ("biblioteca-lista", 1120.0),
        ("musica-una-cancion", 1120.0),
    ] {
        let mut rt = escena(nombre, ancho);
        rt.set_system_text_scale(1.5);
        asentar(&mut rt);
        let hay: Vec<ElementInfo> = rt.elements().into_iter().filter(a_la_vista).collect();
        for e in hay.iter().filter(|e| e.text_cut) {
            let suyo = |donde: &str| e.path.contains(donde);
            let cabecera = suyo("cabecera") || e.role == "heading";
            assert!(!cabecera, "{nombre} a {ancho}: se corta {:?}", e.text);
            let fecha = e.text.as_deref().is_some_and(|t| t.contains(" dic "));
            assert!(!fecha, "{nombre} a {ancho}: se corta {:?}", e.text);
        }
        // Cada tarjeta, con todo lo que lleva dentro.
        let tarjeta = |e: &&ElementInfo| {
            let detras = e.path.split_once("/rejilla/");
            detras.is_some_and(|(_, suya)| !suya.contains('/'))
        };
        let tarjetas: Vec<&ElementInfo> = hay.iter().filter(tarjeta).collect();
        assert_eq!(tarjetas.is_empty(), nombre != "biblioteca-rejilla");
        for t in tarjetas {
            let abajo = t.rect[1] + t.rect[3];
            let dentro = format!("{}/", t.path);
            for e in hay
                .iter()
                .filter(|e| e.text.is_some() && e.path.starts_with(&dentro))
            {
                let suyo = e.rect[1] + e.rect[3];
                assert!(
                    suyo <= abajo + 1.0,
                    "{nombre} a {ancho}: {:?} se sale {}",
                    e.text,
                    suyo - abajo
                );
            }
        }
    }
}

/// «Conecta «Cine»», sobre una portada, crece con la letra como lo demás, y no se sale de ella.
#[test]
fn lo_que_pide_una_portada_crece_con_la_letra() {
    let alto = |letra: f32| {
        let mut rt = escena("biblioteca-pegas", 1120.0);
        rt.set_system_text_scale(letra);
        asentar(&mut rt);
        let hay = rt.elements().into_iter();
        let mut suyos = hay.filter(|e| e.path.contains("/rejilla/"));
        let e = suyos.find(|e| e.text.as_deref().is_some_and(|t| t.starts_with("Conecta")));
        e.expect("lo pide").rect[3]
    };
    let (normal, grande) = (alto(1.0), alto(1.5));
    assert!((grande / normal - 1.5).abs() < 0.1, "{normal} y {grande}");
}

/// Con la ficha al lado a 1120, la Biblioteca sigue diciendo cuántas cosas hay, enteras.
#[test]
fn con_la_ficha_al_lado_se_sigue_leyendo_cuantos_hay() {
    let rt = escena("biblioteca-ficha", 1120.0);
    for clave in ["titulo-biblioteca", "cuantos"] {
        let e = super::con_clave(&rt, clave).expect("está en la cabecera");
        assert!(!e.text_cut, "se corta {:?}", e.text);
    }
}

/// Dos decían «MKV» donde las demás decían lo que duran.
#[test]
fn de_una_pelicula_no_se_dice_en_que_formato_esta() {
    use crate::biblioteca::{self, Clase, Orden, Sitio};
    for orden in [Orden::Recientes, Orden::Tamano] {
        let mut rt = escena("biblioteca-para-ver", 1120.0);
        rt.update(move |s, _| {
            biblioteca::ir(s, Sitio::Clase(Clase::Peliculas));
            s.preferencias.biblioteca.orden = orden;
        });
        asentar(&mut rt);
        let elementos = rt.elements();
        let con_formato = |t: &str| t.contains("MKV") || t.contains("MP4");
        let mal = elementos
            .iter()
            .filter_map(|e| e.text.as_deref())
            .find(|t| con_formato(t));
        assert_eq!(mal, None);
    }
}

/// Para elegir qué ver, cada película dice lo que dura; mirando lo que ocupan, lo que ocupa.
#[test]
fn una_pelicula_dice_lo_que_dura() {
    use crate::biblioteca::{self, Clase, Orden, Sitio};
    for ancho in [1512.0, 1120.0, 390.0] {
        let mut rt = escena("biblioteca-para-ver", ancho);
        let entera = |rt: &Runtime<State>, dicho: &str| {
            let hay = rt.elements().into_iter().filter(a_la_vista);
            let mut dichos = hay.filter(|e| !e.text_cut).filter_map(|e| e.text);
            dichos.any(|t| t.replace('\u{a0}', " ") == dicho)
        };
        assert!(entera(&rt, "Película · 2 h 33 min"), "a {ancho}");
        rt.update(|s, _| biblioteca::ir(s, Sitio::Clase(Clase::Peliculas)));
        asentar(&mut rt);
        assert!(entera(&rt, "2 h 33 min · 8,4 GB"), "a {ancho}");
        rt.update(|s, _| s.preferencias.biblioteca.orden = Orden::Tamano);
        asentar(&mut rt);
        assert!(entera(&rt, "8,4 GB"), "a {ancho}");
    }
}

/// Lo que se ve mientras se abre está donde van a caer las portadas: al llegar no baja nada.
#[test]
fn al_abrirse_la_biblioteca_nada_salta() {
    for ancho in [1512.0, 1120.0, 390.0] {
        // La primera portada, y no lo que la envuelve ni el sitio de «Abriendo tu Biblioteca», que flota encima.
        let arriba = |rt: &Runtime<State>, donde: &str| {
            let hay = rt.elements().into_iter();
            let altos = hay.filter(|e| {
                e.path.contains(donde)
                    && !e.path.contains("/tarda")
                    && e.rect[3] > 100.0
                    && e.rect[2] < 300.0
            });
            altos.map(|e| e.rect[1]).fold(f32::MAX, f32::min)
        };
        let antes = arriba(&escena("biblioteca-leyendo", ancho), "/biblioteca-leyendo/");
        let despues = arriba(&escena("biblioteca-llena", ancho), "/rejilla/");
        assert!(
            (antes - despues).abs() < 2.0,
            "a {ancho}: {antes} y {despues}"
        );
    }
}

/// En estrecho, mientras se lee solo hay un apartado: mide lo suyo, y no todo el ancho.
#[test]
fn todo_no_se_estira_mientras_se_abre() {
    let ancho = |nombre: &str| {
        let rt = escena(nombre, 390.0);
        super::con_clave(&rt, "tira-sitio-todo").expect("está").rect[2]
    };
    assert_eq!(ancho("biblioteca-leyendo"), ancho("biblioteca-llena"));
}

/// Por columnas, ⌘A elige lo de la columna que se ve. Elegía toda la sección, y desde la barra se podía llevar a la
/// Papelera lo que no estaba a la vista.
#[test]
fn por_columnas_se_elige_solo_lo_que_se_ve() {
    let mut rt = con_todo_suelto("biblioteca-columnas", 1512.0);
    let suyos = crate::biblioteca::del_camino(&rt.state.biblioteca);
    let hay_mas = rt.state.biblioteca.cuentas.todo > suyos.len();
    assert!(
        hay_mas && !suyos.is_empty(),
        "la escena tiene más que esa columna"
    );
    rt.key(rune::KeyEvent {
        key: rune::Key::Command('a'),
        mods: rune::Mods {
            cmd: true,
            ..rune::Mods::default()
        },
    });
    pasar(&mut rt, 0.3);
    let (mut elegidos, mut esperados) = (rt.state.biblioteca.elegidos(), suyos);
    elegidos.sort_unstable();
    esperados.sort_unstable();
    assert_eq!(elegidos, esperados);
}

/// La cabecera de una colección dice lo que ocupa. La de una clase no: eso está en «Espacio».
#[test]
fn una_coleccion_dice_lo_que_ocupa() {
    let cuantos = |nombre: &str, ancho: f32| {
        let rt = escena(nombre, ancho);
        let suyo = super::con_clave(&rt, "cuantos").and_then(|e| e.text);
        suyo.expect("dice cuántos hay").replace('\u{a0}', " ")
    };
    for ancho in [1120.0, 390.0] {
        let dicho = cuantos("biblioteca-suya-coleccion", ancho);
        assert!(
            dicho.contains("elementos · ") && dicho.ends_with("GB"),
            "{dicho}"
        );
        assert_eq!(cuantos("biblioteca-rejilla", ancho), "24 elementos");
    }
}

#[test]
fn los_nombres_de_varias_se_ven_antes_de_cambiarlos() {
    for ancho in ANCHOS {
        let mut rt = escena("biblioteca-renombrar-varios", ancho);
        asentar(&mut rt);
        assert!(se_lee(&rt, "Caminandes 1x01"), "{:?}", textos(&rt));
        assert!(se_lee(&rt, "nombres"));
        rt.click("hueco-{nn}");
        asentar(&mut rt);
        let Some(Dialogo::Biblioteca(Cuadro::Nombres { patron, .. })) = &rt.state.dialogo else {
            panic!("se ha cerrado");
        };
        assert_eq!(patron.text, "{titulo} {t}x{ee}{nn}");

        let mut rt = escena("biblioteca-renombrar-mal", ancho);
        asentar(&mut rt);
        assert!(con_clave(&rt, "patron-no-vale").is_some());
        rt.click("aceptar-biblioteca");
        assert!(rt.state.dialogo.is_some());
    }
}

/// Si no ha llegado nada, el titular ya dice que es lo que viene de tus series.
#[test]
fn lo_que_viene_no_se_dice_dos_veces() {
    let mut rt = escena("semana", 1120.0);
    let por_salir = crate::biblioteca::semana::PorSalir {
        serie: "Caminandes".into(),
        clave: "caminandes".into(),
        temporada: 1,
        episodio: 5,
        dia: "2027-01-08".into(),
    };
    let semana = rt.state.biblioteca.semana.as_mut().expect("semana");
    semana.por_salir = vec![por_salir];
    let mut veces = |llegado, estrenos| {
        let semana = rt.state.biblioteca.semana.as_mut().expect("semana");
        (semana.llegado, semana.estrenos) = (llegado, estrenos);
        asentar(&mut rt);
        let dicho = textos(&rt);
        dicho
            .iter()
            .filter(|t| t.starts_with("Lo que viene"))
            .count()
    };
    assert_eq!(veces(0, 0), 1);
    assert_eq!(veces(3, 0), 1);
}
