//! La música en la ventana: lo que flota no tapa nada, y todo se puede hacer con el teclado.

use rune::{App, Env, Key, KeyEvent, Mods, Runtime};

use super::{ALTO, ESCENAS, asentar, con_clave, donde, escena, seguir};
use crate::musica::Panel;
use crate::state::State;

/// Como [`escena`], con las teclas que manda la app de verdad.
fn con_teclas(nombre: &str) -> Runtime<State> {
    let app = crate::con_ganchos(App::new(crate::app_spec_aislada()));
    let mut rt = app.headless_runtime((1120.0, ALTO), Env::new(true, 1.0));
    let preparar = ESCENAS.iter().find(|(n, _)| *n == nombre).expect("escena");
    preparar.1(&mut rt.state);
    seguir(&mut rt);
    rt
}

fn pulsar(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    seguir(rt);
}

fn dentro(rt: &Runtime<State>, clave: &str, de: &str) -> bool {
    let ([x, y, w, h], [ax, ay, aw, ah]) = (donde(rt, clave), donde(rt, de));
    x >= ax - 1.0 && y >= ay - 1.0 && x + w <= ax + aw + 1.0 && y + h <= ay + ah + 1.0
}

/// Ningún mando se sale de su tarjeta, ni la tarjeta tapa lo que suena: en estrecho, en una ventana baja y ampliada al
/// doble, con cada letra y en los tres idiomas.
#[test]
fn los_mandos_de_una_ventana_pequena_caben_en_su_tarjeta() {
    use crate::apariencia::Letra;
    use undaload_idioma::Idioma;
    let mut mal = Vec::new();
    for idioma in Idioma::TODOS {
        undaload_idioma::con(idioma, || {
            for (nombre, tarjeta) in [
                ("musica-entera", "controles"),
                ("musica-libro", "controles"),
                ("visor-imagen", "pie-visor"),
            ] {
                for ventana in [(390.0, 780.0), (390.0, 420.0), (560.0, 370.0)] {
                    for letra in Letra::TODAS {
                        let mut rt = escena(nombre, ventana.0);
                        rt.set_viewport(ventana, 1.0);
                        rt.state.apariencia.letra = letra;
                        asentar(&mut rt);
                        let donde_es = format!("{nombre} {idioma:?} {ventana:?} {letra:?}");
                        let [mut x, y, mut w, _] = donde(&rt, tarjeta);
                        if tarjeta == "pie-visor" {
                            // Va de lado a lado, y la cápsula deja diez puntos a cada uno.
                            (x, w) = (x + 10.0, w - 20.0);
                        }
                        for e in rt.elements() {
                            let mando = matches!(e.role, "button" | "radio" | "slider");
                            let suyo = e.path.contains(&format!("/{tarjeta}/"))
                                && !e.path.contains("minis");
                            let [ex, _, ew, _] = e.rect;
                            if mando && suyo && (ex < x - 0.5 || ex + ew > x + w + 0.5) {
                                mal.push(format!("{donde_es}: {:?} en {:?}", e.label, e.rect));
                            }
                        }
                        if nombre == "musica-entera" {
                            let [_, arriba, _, alto] = donde(&rt, "caratula-grande");
                            if arriba + alto > y + 0.5 {
                                mal.push(format!("{donde_es}: la carátula queda tapada"));
                            }
                        }
                    }
                }
            }
        });
    }
    assert!(mal.is_empty(), "{}\n{}", mal.len(), mal.join("\n"));
}

#[test]
fn la_ultima_cancion_no_queda_debajo_de_la_barra() {
    for ancho in [390.0, 1120.0] {
        let mut rt = escena("musica-canciones", ancho);
        let [_, arriba, _, _] = donde(&rt, "barra-musica");
        let [x, y, w, h] = donde(&rt, "canciones");
        // De una vez hasta el final, y el rebote se acaba solo.
        rt.wheel(x + w / 2.0, y + h / 2.0, -100_000.0);
        for i in 1..6 {
            rt.frame(f64::from(i));
            rt.settle_all();
        }
        let ultima = rt
            .elements()
            .into_iter()
            .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("cancion-")))
            .map(|e| e.rect[1] + e.rect[3])
            .fold(0.0, f32::max);
        assert!(
            ultima > 0.0 && ultima <= arriba,
            "a {ancho}: la última acaba en {ultima} y la barra empieza en {arriba}"
        );
    }
}

#[test]
fn en_estrecho_se_ve_la_pestana_en_la_que_se_esta() {
    let mut rt = escena("musica-libros", 390.0);
    seguir(&mut rt);
    assert!(dentro(&rt, "ficha-Audiolibros", "pestanas-musica"));
}

#[test]
fn en_estrecho_ninguna_seccion_queda_debajo_de_los_botones_de_la_ventana() {
    let rt = escena("musica", 390.0);
    let [x, ..] = donde(&rt, "seccion-Buscar");
    assert!(x >= 92.0, "empieza en {x}");
    let [otra, _, ancho, _] = donde(&rt, "seccion-mas");
    assert!(otra + ancho <= 390.0);
}

#[test]
fn los_capitulos_se_abren_por_el_que_suena() {
    let mut rt = escena("musica-libro", 1120.0);
    seguir(&mut rt);
    let (i, _) = crate::musica::capitulo(&rt.state).expect("va por uno");
    assert!(i > 5, "la escena va por el medio");
    assert!(dentro(&rt, &format!("capitulo-{i}"), "capitulos"));
}

#[test]
fn la_cola_se_ordena_y_se_vacia_sin_raton() {
    let mut rt = con_teclas("musica-entera-cola");
    let titulos = |rt: &Runtime<State>| -> Vec<u64> {
        rt.state.musica.cola.temas().iter().map(|t| t.n).collect()
    };
    let antes = titulos(&rt);
    let puesto = rt.state.musica.cola.puesto() + 1;
    let clave = format!("en-cola-{}", antes[puesto]);
    rt.update(move |_, tx| tx.focus_in(clave, "ir-a-esta", true));
    seguir(&mut rt);
    let con_alt = Mods {
        alt: true,
        ..Mods::default()
    };
    pulsar(&mut rt, Key::Down, con_alt);
    let ahora = titulos(&rt);
    assert_eq!(
        (ahora[puesto], ahora[puesto + 1]),
        (antes[puesto + 1], antes[puesto])
    );
    pulsar(&mut rt, Key::Backspace, Mods::default());
    assert!(!titulos(&rt).contains(&antes[puesto]));
}

#[test]
fn las_teclas_de_la_musica_hacen_lo_que_dice_la_ayuda() {
    let mut rt = con_teclas("musica-entera");
    let letra = |rt: &mut Runtime<State>, t: &str| pulsar(rt, Key::Text(t.into()), Mods::default());
    letra(&mut rt, "q");
    assert_eq!(rt.state.musica.panel, Panel::Cola);
    assert!(con_clave(&rt, "cola-grande").is_some());
    letra(&mut rt, "y");
    assert_eq!(rt.state.musica.panel, Panel::Letra);
    letra(&mut rt, "u");
    assert!(rt.state.musica.cola.aleatorio);
    pulsar(&mut rt, Key::Escape, Mods::default());
    assert!(
        !rt.state.musica.a_la_vista() && rt.state.musica.hay(),
        "sigue abajo"
    );
    // Aquí no hay archivos: la siguiente falla, y con esta cuenta se queda en ella en vez de seguir saltando.
    let mut rt = con_teclas("musica-entera");
    let antes = rt.state.musica.cola.puesto();
    crate::reproduccion::al_borde_de_rendirse(&mut rt.state);
    letra(&mut rt, "n");
    assert_eq!(rt.state.musica.cola.puesto(), antes + 1);
}

/// La letra crece con la ventana y no pisa los mandos ni se sale de su columna, tampoco con la letra mayor.
#[test]
fn la_letra_de_la_cancion_crece_y_no_tapa_los_mandos() {
    use crate::apariencia::Letra;
    let mut altos = Vec::new();
    for ventana in [(1120.0, 740.0), (1512.0, 950.0), (900.0, 560.0)] {
        for letra in Letra::TODAS {
            let app = App::new(crate::app_spec_aislada());
            let mut rt = app.headless_runtime(ventana, Env::new(true, 1.0));
            let preparar = ESCENAS.iter().find(|(n, _)| *n == "musica-entera");
            preparar.expect("escena").1(&mut rt.state);
            rt.state.apariencia.letra = letra;
            asentar(&mut rt);
            let (columna, mandos) = (donde(&rt, "letra"), donde(&rt, "controles"));
            assert!(
                columna[1] + columna[3] <= mandos[1] + 1.0,
                "{ventana:?} {letra:?}: {columna:?} pisa {mandos:?}"
            );
            let verso = rt.state.musica.letra.verso.expect("suena un verso");
            let suyo = donde(&rt, &format!("verso-{verso}"));
            assert!(
                suyo[0] >= columna[0] - 1.0 && suyo[0] + suyo[2] <= columna[0] + columna[2] + 1.0,
                "{ventana:?} {letra:?}: el verso se sale"
            );
            if letra == Letra::default() {
                altos.push(suyo[3]);
            }
        }
    }
    assert!(altos[1] > altos[0], "a más ventana, más letra: {altos:?}");
}

/// A pantalla entera, la carátula y la letra van en el centro de la ventana, como los mandos de debajo. A 1512 quedaban 85
/// puntos a la izquierda.
#[test]
fn a_pantalla_entera_todo_va_al_centro() {
    for ancho in [1512.0, 1120.0] {
        let rt = escena("musica-entera", ancho);
        let (quien, al_lado) = (donde(&rt, "musica-quien"), donde(&rt, "musica-al-lado"));
        let centro = (quien[0] + al_lado[0] + al_lado[2]) / 2.0;
        assert!((centro - ancho / 2.0).abs() < 1.0, "a {ancho}: {centro}");
    }
}

#[test]
fn en_la_musica_buscar_busca_en_ella() {
    let mut rt = con_teclas("musica");
    let con_cmd = Mods {
        cmd: true,
        ..Mods::default()
    };
    pulsar(&mut rt, Key::Command('f'), con_cmd);
    let foco = rt.elements().into_iter().find(|e| e.focused);
    let foco = foco.map(|e| (e.path, rt.state.pantalla));
    assert!(
        foco.as_ref()
            .is_some_and(|(p, _)| p.contains("filtro-musica")),
        "{foco:?}"
    );
}

/// En los pódcast hay un solo campo, y es el que busca fuera.
#[test]
fn en_los_podcast_buscar_va_a_su_campo_y_no_hay_otro() {
    let mut rt = con_teclas("musica-podcast");
    assert!(rt.find("filtro-musica").is_none());
    let con_cmd = Mods {
        cmd: true,
        ..Mods::default()
    };
    pulsar(&mut rt, Key::Command('f'), con_cmd);
    let foco = rt.elements().into_iter().find(|e| e.focused);
    assert!(foco.is_some_and(|e| e.path.contains("podcast-nuevo")));
    // Dentro de uno, la cabecera de la casa: se vuelve con su flecha.
    let mut rt = con_teclas("musica-podcast-abierto");
    assert!(rt.find("pestanas-musica").is_none() && rt.find("escuchar-lo-ultimo").is_some());
    rt.click("volver-de-dentro");
    rt.frame(0.02);
    assert!(rt.state.musica.podcast.abierto.is_none() && rt.find("podcast-nuevo").is_some());
}

/// En Géneros se cambia a décadas, se entra en una y al volver sigue por décadas.
#[test]
fn en_generos_se_mira_tambien_por_decada() {
    let mut rt = escena("musica-generos", 1120.0);
    assert!(rt.find("ficha-Compositores").is_none(), "ninguna lo dice");
    rt.click("ficha-Décadas");
    asentar(&mut rt);
    let primera = rt.state.musica.indice.decadas[0].nombre.clone();
    rt.click(&format!("grupo-{primera}"));
    asentar(&mut rt);
    let abierta = crate::musica::Abierta::Decada(primera);
    assert_eq!(rt.state.musica.vista.abierta.as_ref(), Some(&abierta));
    assert!(!crate::musica::listas::canciones_de(&rt.state, &abierta).is_empty());
    rt.update(|s, _| crate::musica::listas::volver(s));
    asentar(&mut rt);
    assert!(rt.find("lista-decadas").is_some());
}

/// Se teclea un nombre y se va a él en discos, artistas y canciones, como en la Biblioteca. El espacio de en medio es del
/// nombre: no pone nada a sonar.
#[test]
fn en_la_musica_se_teclea_un_nombre_y_se_va_a_el() {
    use crate::musica::listas::{self, Pestana};
    let foco = |rt: &Runtime<State>| {
        let suyo = rt.elements().into_iter().find(|e| e.focused);
        suyo.and_then(|e| e.accessible_name).unwrap_or_default()
    };
    for (pestana, escrito, nombre) in [
        (Pestana::Discos, "suite b", "Suite Bergamasque"),
        (Pestana::Artistas, "frederic c", "Frédéric Chopin"),
        (Pestana::Canciones, "passe", "Passepied"),
    ] {
        let mut rt = escena("musica-canciones", 1120.0);
        rt.update(move |s, _| {
            crate::musica::cerrar(s);
            crate::biblioteca::soltar(s);
            listas::mirar(s, pestana);
        });
        asentar(&mut rt);
        for letra in escrito.chars() {
            crate::biblioteca::sin_pausa(&mut rt.state);
            pulsar(&mut rt, Key::Text(letra.to_string()), Mods::default());
            rt.frame(0.02);
        }
        asentar(&mut rt);
        assert!(foco(&rt).starts_with(nombre), "{escrito}: {}", foco(&rt));
        assert!(!crate::musica::sonando(&rt.state), "{escrito}: suena algo");
        assert!(
            rt.state.musica.vista.abierta.is_none(),
            "{escrito}: se abre"
        );
    }
}

#[test]
fn el_menu_de_dormir_se_recorre_con_el_teclado() {
    let mut rt = con_teclas("musica-entera-dormir");
    rt.try_focus_by_role("menuitem", "Quitar el temporizador")
        .unwrap_or_else(|e| panic!("{e}"));
    pulsar(&mut rt, Key::Enter, Mods::default());
    assert!(rt.state.musica.dormir.is_none());
}

/// En un disco de un solo artista, sus canciones no lo repiten: lo dice la cabecera. En «Canciones», sí.
#[test]
fn en_un_disco_el_artista_se_dice_una_vez() {
    let veces = |nombre: &str, ancho: f32, artista: &str| {
        let filas = escena(nombre, ancho).elements().into_iter();
        filas
            .filter(|e| e.path.contains("/elegir-cancion/") && e.text.as_deref() == Some(artista))
            .count()
    };
    assert_eq!(veces("musica-disco", 1120.0, "Claude Debussy"), 0);
    assert_eq!(veces("musica-disco", 390.0, "Claude Debussy"), 0);
    assert!(
        veces("musica-canciones", 390.0, "Antonio Vivaldi") > 1,
        "fuera de su disco hace falta"
    );
}

#[test]
fn dos_discos_vecinos_no_llevan_el_mismo_dibujo() {
    let rt = escena("musica", 1120.0);
    let hay = &rt.state.musica.indice.albumes;
    assert!(hay.len() > 5);
    let escena_de = |a: &crate::musica::indice::Album| {
        let obra = undaload_estampas::Obra {
            genero: Some(&a.genero),
            autor: Some(&a.artista),
            ..crate::estampas::obra(undaload_sources::Category::Music, &a.titulo)
        };
        let e = undaload_estampas::entender(&obra).escena;
        (e.sujeto, e.companero, e.lugar, e.hora)
    };
    for (i, a) in hay.iter().enumerate() {
        let cerca = &hay[i.saturating_sub(4)..i];
        assert!(
            cerca.iter().all(|otro| escena_de(otro) != escena_de(a)),
            "{}",
            a.titulo
        );
    }
}

#[test]
fn en_estrecho_se_sale_de_la_musica_a_los_demas_apartados() {
    let mut rt = escena("musica", 390.0);
    assert!(crate::musica::en_su_seccion(&rt.state));
    rt.click_by_role("button", "Ir a Todo");
    seguir(&mut rt);
    assert!(!crate::musica::en_su_seccion(&rt.state));
}

#[test]
fn hay_un_solo_favorito_y_se_deshace_como_los_demas() {
    let mut rt = escena("musica", 1120.0);
    let ruta = rt.state.musica.fichas[0].pieza.ruta.clone();
    let id = rt.state.musica.fichas[0].pieza.id;
    let como = |rt: &Runtime<State>| {
        let en_musica = rt.state.musica.fichas[0].oida.favorita;
        let en_biblioteca = rt.state.biblioteca.ficha(id).expect("está").e.favorito;
        assert_eq!(en_musica, en_biblioteca);
        en_musica
    };
    let antes = como(&rt);
    rt.update(move |s, _| crate::musica::alternar_favorita(s, &ruta));
    assert_eq!(como(&rt), !antes);
    rt.update(|s, _| crate::biblioteca::acciones::deshacer(s));
    assert_eq!(como(&rt), antes);
}

/// Una canción elegida abre su ficha, que sigue a la que se elija; sin ficha, sale la barra, y cada cosa vale.
#[test]
fn una_cancion_elegida_sirve_como_en_la_biblioteca() {
    use super::biblioteca::{clic, hay, pasar, sitio_de};
    use crate::musica::listas;
    let mut rt = escena("musica-canciones", 1512.0);
    rt.update(|s, _| {
        crate::biblioteca::soltar(s);
    });
    super::seguir(&mut rt);
    let van = listas::las_que_se_listan(&rt.state);
    let fila = |p: usize| listas::clave_de_fila(p, van[p]);
    let id = |rt: &Runtime<State>, p: usize| rt.state.musica.fichas[van[p]].pieza.id;
    let abierta = |rt: &Runtime<State>| rt.state.biblioteca.abierta.clone();

    let aqui = sitio_de(&rt, &fila(1));
    clic(&mut rt, aqui);
    assert_eq!(rt.state.musica.vista.elegidas.len(), 1);
    pasar(&mut rt, 0.8);
    assert!(hay(&rt, "ficha-biblioteca") && !hay(&rt, "barra-elegidas"));
    assert_eq!(abierta(&rt), Some(format!("e:{}", id(&rt, 1))));
    let suyo = &rt.state.musica.indice.dicho[van[1]].titulo;
    let principal = con_clave(&rt, "ficha-principal").expect("su botón");
    let dicho = principal.label.as_deref().unwrap_or_default();
    assert!(
        dicho.ends_with(suyo.as_str()),
        "la ficha se llama como la fila, y no como el archivo: {dicho}"
    );
    pulsar(&mut rt, Key::Down, Mods::default());
    assert_eq!(
        abierta(&rt),
        Some(format!("e:{}", id(&rt, 2))),
        "con las flechas"
    );

    rt.click("ver-ficha");
    pasar(&mut rt, 0.8);
    assert!(!hay(&rt, "ficha-biblioteca") && hay(&rt, "barra-elegidas"));
    let favorita = |rt: &Runtime<State>| rt.state.musica.fichas[van[2]].oida.favorita;
    let antes = favorita(&rt);
    rt.click("barra-favorito");
    rt.frame(0.02);
    assert_ne!(favorita(&rt), antes, "el corazón de la fila también cambia");
    rt.click("barra-mas");
    rt.frame(0.05);
    let menu = rt.popup_menu().expect("más opciones");
    let hay_cola = crate::menus::elegibles(menu);
    assert!(
        hay_cola.iter().any(|x| x == "Añadir al final de la cola"),
        "{hay_cola:?}"
    );
    rt.resolve_popup(None).expect("se cierra");
    pasar(&mut rt, 0.3);
    rt.click("barra-soltar");
    pasar(&mut rt, 0.5);
    assert!(rt.state.musica.vista.elegidas.is_empty() && !hay(&rt, "barra-elegidas"));

    // Con ⌘A, todas; y dos clics la ponen a sonar, como siempre.
    pulsar(
        &mut rt,
        Key::Command('a'),
        Mods {
            cmd: true,
            ..Mods::default()
        },
    );
    assert_eq!(rt.state.biblioteca.elegidos().len(), van.len());
    // Las de la escena no están en el disco. Si da tiempo a saberlo se pasa a la siguiente, y aquí se mira cuál se ha pedido.
    crate::reproduccion::al_borde_de_rendirse(&mut rt.state);
    let (x, y) = sitio_de(&rt, &fila(0));
    clic(&mut rt, (x, y));
    clic(&mut rt, (x, y));
    let suena = rt.state.musica.cola.actual().map(|t| t.pieza.id);
    assert_eq!(suena, Some(id(&rt, 0)));
}

/// El corazón de un disco pone en Favoritos todas las suyas, y las quita.
#[test]
fn el_corazon_de_un_disco_vale_para_todas_las_suyas() {
    let mut rt = escena("musica", 1120.0);
    let suyas = rt.state.musica.indice.albumes[0].canciones.clone();
    let cuantas = |rt: &Runtime<State>| {
        let fichas = &rt.state.musica.fichas;
        suyas.iter().filter(|i| fichas[**i].oida.favorita).count()
    };
    if cuantas(&rt) == suyas.len() {
        let todas = suyas.clone();
        rt.update(move |s, _| crate::musica::alternar_favoritas(s, &todas));
    }
    for esperadas in [suyas.len(), 0] {
        let todas = suyas.clone();
        rt.update(move |s, _| crate::musica::alternar_favoritas(s, &todas));
        assert_eq!(cuantas(&rt), esperadas);
    }
    // El corazón sale al señalar su disco.
    let disco = rt.elements().into_iter().find(|e| {
        let clave = e.key.as_deref().unwrap_or_default();
        clave.starts_with("disco-")
    });
    let [x, y, ancho, _] = disco.expect("hay discos").rect;
    rt.pointer_move(x + ancho / 2.0, y + 20.0);
    asentar(&mut rt);
    let elementos = rt.elements();
    assert!(
        elementos
            .iter()
            .any(|e| e.key.as_deref() == Some("gustar-disco"))
    );
}

/// En Música todo empieza en la misma línea: la carátula de un disco, los números de sus canciones, los nombres de los
/// artistas y los títulos de las columnas. La lista de un disco iba centrada debajo de una cabecera a la izquierda.
#[test]
fn en_la_musica_todo_empieza_en_la_misma_linea() {
    for ancho in [1512.0, 1120.0, 390.0] {
        let izquierda = |nombre: &str, clave: &str| {
            let rt = escena(nombre, ancho);
            let elementos = rt.elements();
            let suyo = elementos
                .iter()
                .find(|e| e.key.as_deref().is_some_and(|k| k.starts_with(clave)))
                .unwrap_or_else(|| panic!("{nombre}: no está «{clave}»"));
            suyo.rect[0]
        };
        let cabecera = izquierda("musica-disco", "de-que-va");
        // Las filas se salen lo que mide su fondo a los lados.
        for (nombre, clave) in [
            ("musica-disco", "cancion-0"),
            ("musica-canciones", "cancion-0"),
            ("musica-artistas", "grupo-"),
            ("musica-generos", "grupo-"),
            ("musica-decadas", "grupo-"),
            ("musica-podcast", "seguido-"),
        ] {
            let suya = izquierda(nombre, clave) + 10.0;
            assert!(
                (suya - cabecera).abs() < 1.0,
                "{nombre} a {ancho}: {suya} y {cabecera}"
            );
        }
    }
}
