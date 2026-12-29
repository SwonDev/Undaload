//! Lo que se nota nada más mirar: qué está elegido, qué ocupa sitio y qué se repite.

use rune::{ElementInfo, Runtime};

use super::{asentar, entero, escena, hay_control, textos};
use crate::apariencia::Letra;
use crate::biblioteca::Filtro;
use crate::state::{Puertos, State};

/// Al llegar los primeros resultados todo bajaba 29 puntos, y sus columnas se corrían 66: lo que se empezaba a leer
/// se movía.
#[test]
fn lo_que_se_espera_esta_donde_va_a_llegar() {
    for ancho in [390.0, 1120.0, 1512.0] {
        let espera = escena("buscando", ancho);
        let llega = escena("resultados", ancho);
        let dibujo = |rt: &Runtime<State>, fila: &str| {
            let suya = |e: &ElementInfo| e.path.split('/').any(|t| t.starts_with(fila));
            let suyas = rt.elements().into_iter().filter(|e| suya(e));
            // El primero de la fila que ya no es ella: su dibujo.
            suyas.map(|e| e.rect).nth(1).expect("tiene dibujo")
        };
        assert_eq!(
            dibujo(&espera, "por-llegar-0").map(f32::round),
            dibujo(&llega, "obra-").map(f32::round),
            "a {ancho}"
        );
    }
}

/// El título de una obra bajaba cuatro puntos al llegar, y mientras se decía dos veces que se estaba buscando.
#[test]
fn el_titulo_de_una_obra_no_se_mueve_al_llegar() {
    for ancho in [390.0, 1120.0, 1512.0] {
        let titulo = |nombre: &str| {
            let rt = escena(nombre, ancho);
            let suyo = rt
                .elements()
                .into_iter()
                .find(|e| e.role == "heading" && e.path.contains("/panel-vivo/"))
                .expect("lleva título");
            [suyo.rect[0], suyo.rect[1]].map(f32::round)
        };
        assert_eq!(titulo("obra-esperando"), titulo("obra-serie"), "a {ancho}");
    }
    let rt = escena("obra-esperando", 1120.0);
    let veces = textos(&rt)
        .iter()
        .filter(|t| t.contains("Buscando") || t.contains("Preguntando"))
        .count();
    assert_eq!(veces, 1, "{:?}", textos(&rt));
}

/// A ciegas nadie entendía «3», ni «rápida 412», ni la luna: se les pone su nombre.
#[test]
fn cada_cosa_de_una_fila_dice_que_es() {
    let rt = escena("resultados", 1512.0);
    for dicho in ["3 copias", "Velocidad · Comparten", "Esta noche"] {
        assert!(se_lee(&rt, dicho), "falta «{dicho}»: {:?}", textos(&rt));
    }
    // El nombre de la luna acaba donde ella, y el de las cifras donde ellas.
    let suyo = |clave: &str| {
        let e = rt.elements().into_iter();
        e.filter(|e| e.key.as_deref() == Some(clave))
            .map(|e| e.rect[0] + e.rect[2])
            .next()
            .unwrap_or_else(|| panic!("no está «{clave}»"))
    };
    assert!((suyo("columna-noche") - suyo("hueco-noche")).abs() < 1.0);
}

/// Con la ficha al lado o en estrecho no cabe todo: el dato que no cabe entero no se dice a medias.
#[test]
fn ningun_dato_de_una_fila_se_corta_por_la_mitad() {
    for (nombre, ancho) in [
        ("resultados", 390.0),
        ("resultados", 1120.0),
        ("vistazo-cargado", 1120.0),
        ("vistazo-cargado", 1512.0),
    ] {
        let rt = escena(nombre, ancho);
        let cortados: Vec<String> = rt
            .elements()
            .into_iter()
            .filter(|e| e.path.contains("/lineas/") && e.path.contains("/abrir-ficha/"))
            .filter(|e| {
                let (Some(texto), Some(letra)) = (&e.text, &e.text_style) else {
                    return false;
                };
                texto.starts_with(" · ")
                    && rune::text::measure(
                        texto,
                        &[],
                        rune::TextStyle::new(letra.size, letra.weight),
                        None,
                    )
                    .0 > e.rect[2] + 1.0
            })
            .filter_map(|e| e.text)
            .collect();
        assert!(cortados.is_empty(), "{nombre} a {ancho}: {cortados:?}");
    }
}

/// ¿Se lee ese trozo? Los nombres y las rutas llevan sitios por donde partirse, que no se ven.
fn se_lee(rt: &Runtime<State>, trozo: &str) -> bool {
    textos(rt)
        .iter()
        .any(|t| t.replace('\u{200b}', "").contains(trozo))
}

fn cajas(rt: &Runtime<State>, empieza: &str) -> Vec<ElementInfo> {
    rt.elements()
        .into_iter()
        .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with(empieza)))
        .collect()
}

#[test]
fn un_filtro_puesto_se_quita_pulsandolo() {
    let mut rt = escena("biblioteca-llena", 1120.0);
    assert!(!hay_control(&rt, "Sin filtro") && !hay_control(&rt, "Todo"));
    for queda in [Filtro::SinAbrir, Filtro::Todo] {
        rt.click("filtro-Sin abrir");
        asentar(&mut rt);
        assert_eq!(rt.state.biblioteca.filtro, queda);
    }
}

#[test]
fn en_espacio_lo_pequeno_va_junto_hasta_que_se_pide() {
    let mut rt = escena("biblioteca-espacio", 1120.0);
    let antes = cajas(&rt, "ocupa-").len();
    rt.click("ocupa-otras");
    asentar(&mut rt);
    assert!(cajas(&rt, "ocupa-").len() > antes, "{:?}", textos(&rt));
    assert!(cajas(&rt, "ocupa-otras").is_empty());
}

/// Ni una tarjeta sola debajo de las demás.
#[test]
fn los_aparatos_de_casa_no_dejan_uno_suelto() {
    let rt = escena("casa-con-gente", 1120.0);
    let mut filas: Vec<(i32, usize)> = Vec::new();
    for e in cajas(&rt, "aparato-") {
        let y = e.rect[1].round() as i32;
        match filas.iter_mut().find(|(suya, _)| *suya == y) {
            Some((_, n)) => *n += 1,
            None => filas.push((y, 1)),
        }
    }
    assert!(!filas.is_empty());
    assert!(filas.iter().all(|(_, n)| *n > 1), "{filas:?}");
}

/// El enlace que se acaba de dar se ve sin bajar: lo que aún no se usa va detrás.
#[test]
fn en_compartir_lo_que_pasa_va_antes_que_lo_que_no_se_usa() {
    for (nombre, vivo) in [
        ("casa-invitacion-viva", "invitacion-viva"),
        ("casa-rezagados", "rezagados"),
    ] {
        for ancho in [1120.0, 390.0] {
            let rt = escena(nombre, ancho);
            let (vivo, sin_usar) = (cajas(&rt, vivo), cajas(&rt, "sin-encender"));
            assert_eq!((vivo.len(), sin_usar.len()), (1, 1), "{nombre} a {ancho}");
            assert!(
                vivo[0].rect[1] + vivo[0].rect[3] <= sin_usar[0].rect[1],
                "{nombre} a {ancho}: {:?} y {:?}",
                vivo[0].rect,
                sin_usar[0].rect
            );
        }
    }
}

/// De quien descarga con el navegador se ve cuánto se ha llevado, sin tener que preguntárselo.
#[test]
fn se_ve_cuanto_se_ha_llevado_quien_abre_el_enlace() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("casa-se-lo-llevan", ancho);
        assert!(se_lee(&rt, "un aparato se lo está llevando: 45 %"));
        for (llevan, invitados, dicho) in [
            (vec![100], 1, "un aparato ya se lo ha llevado"),
            (vec![20, 100], 3, "entregado a 1 de 3 aparatos"),
            (vec![20, 30], 3, "descargándose en 2 de 3 aparatos"),
            (vec![], 1, "ha entrado un aparato"),
        ] {
            rt.update(move |s, _| {
                (s.casa.web.llevan, s.casa.web.invitados) = (llevan, invitados);
            });
            asentar(&mut rt);
            assert!(se_lee(&rt, dicho), "{ancho}: {:?}", textos(&rt));
        }
    }
}

#[test]
fn quitar_una_app_ensena_las_rutas_solo_si_se_piden() {
    for nombre in ["quitar-app", "desinstalar"] {
        let mut rt = escena(nombre, 1120.0);
        assert!(!se_lee(&rt, "/Library/"), "{nombre}: {:?}", textos(&rt));
        rt.click("donde-esta");
        asentar(&mut rt);
        assert!(se_lee(&rt, "Library/"), "{nombre}: {:?}", textos(&rt));
    }
}

/// Lo que arranca solo se llama como su app; su identificador se ve al desplegarlo.
#[test]
fn lo_que_arranca_solo_se_llama_como_su_app() {
    let rt = escena("arranca-solo", 1120.0);
    assert!(se_lee(&rt, "Nuevo y sin firma"), "{:?}", textos(&rt));
    assert!(!se_lee(&rt, "net.vieja.editor.sync"));
    assert!(se_lee(&rt, "com.update.helper.agent"), "es la desplegada");
}

/// Al señalar un disco o una película sale con qué ponerlo, y quieto no estorba.
#[test]
fn lo_que_suena_o_se_ve_se_pone_senalandolo() {
    for (nombre, tarjeta, boton) in [
        ("musica", "disco-", "escuchar-disco"),
        ("biblioteca-llena", "e:", "poner"),
    ] {
        let mut rt = escena(nombre, 1120.0);
        let se_ve = |rt: &Runtime<State>| cajas(rt, boton).iter().any(|e| e.opacity > 0.9);
        assert!(!se_ve(&rt), "{nombre}");
        // La primera puede ser algo que no se ponga.
        let sale = cajas(&rt, tarjeta).iter().take(8).any(|e| {
            let [x, y, ancho, alto] = e.rect;
            rt.pointer_move(x + ancho * 0.5, y + alto * 0.5);
            asentar(&mut rt);
            se_ve(&rt)
        });
        assert!(sale, "{nombre}");
    }
}

/// Lo que no se ve tampoco se coloca. Con los botones de señalar montados en todas las tarjetas, diez mil elementos
/// pasaron de 704 cajas por fotograma a 1.069, y al rodar se perdían fotogramas sin que nada fallara.
#[test]
fn ninguna_pantalla_monta_mas_cajas_de_las_que_ensena() {
    // Con un poco de margen sobre lo que montan. Si una pantalla enseña más cosas, su tope sube con ellas.
    for (nombre, tope) in [
        ("biblioteca-diez-mil", 440),
        ("biblioteca-llena", 520),
        ("musica-diez-mil", 420),
        ("musica", 335),
        ("mil-descargas", 620),
        ("descargas", 505),
        ("resultados", 505),
    ] {
        let rt = escena(nombre, 1120.0);
        let hay = rt.stats.layout_nodes;
        assert!(hay <= tope, "{nombre}: {hay} cajas, y el tope es {tope}");
    }
    // Pasar por encima monta los de las últimas, y no se van quedando.
    let mut rt = escena("biblioteca-diez-mil", 1120.0);
    let quieta = rt.stats.layout_nodes;
    for tarjeta in cajas(&rt, "e:").iter().take(12) {
        let [x, y, ancho, alto] = tarjeta.rect;
        rt.pointer_move(x + ancho * 0.5, y + alto * 0.5);
        asentar(&mut rt);
    }
    let paseada = rt.stats.layout_nodes;
    assert!(paseada > quieta, "al señalarla salen sus botones");
    assert!(paseada <= quieta + 90, "{paseada} cajas, y quieta {quieta}");
}

/// Al volver a la ventana, o a una lista que se dejó, las portadas están donde estaban: ni un hueco ni la ola con la que
/// llegan la primera vez.
#[test]
fn al_volver_las_portadas_siguen_en_su_sitio() {
    for nombre in ["musica", "continuar", "resultados", "biblioteca-llena"] {
        let mut rt = escena(nombre, 1120.0);
        // La de verdad, que sale al señalarla, se vuelve a abrir enseguida.
        let hay = |rt: &Runtime<State>| -> Vec<_> {
            let suyos = rt.elements().into_iter();
            let suyos = suyos.filter(|e| e.key.as_deref() != Some("de-verdad"));
            suyos
                .map(|e| (e.path, e.rect, e.opacity, e.exiting))
                .collect()
        };
        // La primera vez llegan con su ola: que acabe.
        let llegando = |rt: &Runtime<State>| hay(rt).iter().any(|e| e.0.ends_with("/puntos/#0"));
        let empieza = std::time::Instant::now();
        let mut quietas = 0;
        while quietas < 30 && empieza.elapsed().as_secs() < 20 {
            std::thread::sleep(std::time::Duration::from_millis(2));
            rt.frame(0.1);
            quietas = if llegando(&rt) { 0 } else { quietas + 1 };
        }
        asentar(&mut rt);
        let antes = hay(&rt);
        // Como si hiciera rato que no se dibuja ninguna.
        rt.state.caratulas.otra_vuelta();
        crate::caratulas::aligerar(&mut rt.state);
        for vez in 0..4 {
            rt.frame(1.0 / 120.0);
            assert_eq!(hay(&rt), antes, "{nombre}, fotograma {vez}");
        }
    }
}

/// Los botones que salen al señalar una tarjeta no están montados en las demás. Quien no la señala los tiene en el rotor de
/// acciones de VoiceOver, sin que la pantalla monte ni una caja más.
#[test]
fn lo_que_sale_al_senalar_una_tarjeta_se_puede_pedir_de_oido() {
    /// Como numera Rune las acciones.
    fn numero(accion: &str) -> i32 {
        let suma = |h: u32, b: u8| (h ^ u32::from(b)).wrapping_mul(0x0100_0193);
        accion.bytes().fold(0x811c_9dc5, suma) as i32
    }
    let pedir = |rt: &mut Runtime<State>, tarjeta: &str, accion: &str| {
        use rune::rune_a11y::{Action, ActionData};
        let datos = ActionData::CustomAction(numero(accion));
        let hecha = rt.accessibility_action(tarjeta, Action::CustomAction, Some(datos));
        asentar(rt);
        hecha
    };
    let mut rt = escena("biblioteca-llena", 1120.0);
    assert!(cajas(&rt, "gustar").is_empty() && cajas(&rt, "poner").is_empty());
    let favorita = |rt: &Runtime<State>| rt.state.biblioteca.ficha(1).expect("está").e.favorito;
    let antes = favorita(&rt);
    assert!(pedir(&mut rt, "e:1", "gustar"), "Biblioteca: a Favoritos");
    assert_ne!(favorita(&rt), antes);
    assert!(
        pedir(&mut rt, "e:1", "gustar") && favorita(&rt) == antes,
        "y fuera"
    );
    let mut rt = escena("biblioteca-llena", 1120.0);
    assert!(pedir(&mut rt, "e:1", "poner"), "Biblioteca: verla");
    let mut rt = escena("musica", 1120.0);
    let disco = cajas(&rt, "disco-")[0].key.clone().expect("tiene clave");
    assert!(cajas(&rt, "gustar-disco").is_empty());
    let cuantas = |rt: &Runtime<State>| {
        let todas = rt.state.biblioteca.fichas.iter();
        todas.filter(|f| f.e.favorito).count()
    };
    let antes = cuantas(&rt);
    assert!(pedir(&mut rt, &disco, "gustar"), "Música: a Favoritos");
    assert_ne!(cuantas(&rt), antes);
    // «Escuchar» es un botón de cada disco, también sin señalarlo.
    assert!(!cajas(&rt, "escuchar-disco").is_empty());
}

/// En una fila, el rótulo dice qué hace el botón y VoiceOver oye además de qué.
#[test]
fn el_rotulo_de_un_boton_no_repite_la_obra() {
    let mut rt = escena("resultados", 1120.0);
    let suyo = rt
        .elements()
        .into_iter()
        .find(|e| {
            let nombre = e.accessible_name.as_deref().unwrap_or_default();
            nombre.starts_with("Descargar The General")
        })
        .expect("el de bajarla");
    let [x, y, ancho, alto] = suyo.rect;
    rt.pointer_move(x + ancho * 0.5, y + alto * 0.5);
    for _ in 0..9 {
        rt.frame(0.05);
    }
    assert_eq!(rt.help_tooltip().map(|(que, _)| que), Some("Descargar"));
}

/// Un ajuste que no existe enseña el vacío de la casa, con su agua; al borrar lo escrito, el agua se va.
#[test]
fn buscar_un_ajuste_que_no_hay_ensena_la_ola_y_el_mar() {
    let mut rt = escena("ajustes-buscar-nada", 1120.0);
    assert!(crate::vista::mar(&rt.state).is_some());
    rt.click("ver-todos-los-ajustes");
    asentar(&mut rt);
    assert_eq!(crate::vista::mar(&rt.state), None);
}

/// Las canciones se ordenan desde su cabecera: una vez, otra al revés, y a la tercera como iban.
#[test]
fn las_canciones_se_ordenan_por_su_columna() {
    use crate::musica::listas::canciones_a_la_vista;
    let mut rt = escena("musica-canciones", 1120.0);
    let de_siempre = canciones_a_la_vista(&rt.state);
    let duran = |rt: &Runtime<State>| -> Vec<f64> {
        let suyas = canciones_a_la_vista(&rt.state);
        let dicho = &rt.state.musica.indice.dicho;
        suyas.iter().map(|i| dicho[*i].dura).collect()
    };
    rt.click("ordenar-canciones-Dura");
    asentar(&mut rt);
    let crecen = duran(&rt);
    assert!(crecen.is_sorted() && crecen.len() == de_siempre.len());
    rt.click("ordenar-canciones-Dura");
    asentar(&mut rt);
    assert!(duran(&rt).iter().rev().is_sorted());
    rt.click("ordenar-canciones-Dura");
    asentar(&mut rt);
    assert_eq!(canciones_a_la_vista(&rt.state), de_siempre);
}

/// Por columnas no se repite la lista de clases que ya está en el lateral, y la ficha empieza arriba.
#[test]
fn por_columnas_no_hay_dos_listas_iguales() {
    let rt = escena("biblioteca-columnas", 1120.0);
    assert_eq!(cajas(&rt, "clase-de-columnas").len(), 1);
    assert!(cajas(&rt, "columna-Clase").is_empty());
    let ficha = cajas(&rt, "columna-detalle")[0].rect;
    let cabecera = cajas(&rt, "cabecera-biblioteca")[0].rect;
    assert!(
        (ficha[1] - cabecera[1]).abs() < 1.0,
        "{ficha:?} {cabecera:?}"
    );
}

#[test]
fn los_restos_se_llaman_como_su_app() {
    let mut rt = escena("restos-de-apps", 1120.0);
    assert!(se_lee(&rt, "Editor") && !se_lee(&rt, "net.vieja.editor"));
    rt.click("donde-esta");
    asentar(&mut rt);
    assert!(se_lee(&rt, "net.vieja.editor"), "{:?}", textos(&rt));
}

/// El hueco del puerto solo sale si se quiere otro.
#[test]
fn el_puerto_se_escribe_solo_si_se_pide() {
    let mut rt = escena("ajustes-red", 1120.0);
    assert!(cajas(&rt, "puerto-personalizado").is_empty());
    rt.state.selectores.otro_puerto = true;
    asentar(&mut rt);
    assert_eq!(cajas(&rt, "puerto-personalizado").len(), 1);
}

/// «Descargar solo por: Cualquiera» no decía cualquier qué. Lo que dice ahora cabe, también en estrecho y con la
/// letra más grande.
#[test]
fn en_ajustes_ninguna_lista_dice_cualquiera_a_secas() {
    for ancho in [1120.0, 390.0] {
        for letra in [Letra::ComoEnElMac, Letra::MuyGrande] {
            let mut rt = escena("ajustes", ancho);
            rt.state.apariencia.letra = letra;
            rt.set_viewport((ancho, 20_000.0), 1.0);
            asentar(&mut rt);
            assert!(entero(&rt, "Cualquier conexión"), "a {ancho}, {letra:?}");
            assert!(textos(&rt).iter().all(|t| t != "Cualquiera"), "a {ancho}");
        }
    }
}

/// Con las conexiones abiertas, el botón de al lado seguía ofreciendo abrirlas.
#[test]
fn con_las_conexiones_abiertas_solo_se_ofrece_comprobarlas() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("ajustes", ancho);
        rt.set_viewport((ancho, 14_000.0), 1.0);
        rt.state.puertos = None;
        asentar(&mut rt);
        assert!(entero(&rt, "Comprobar y abrir"), "a {ancho}, sin saberlo");
        rt.state.puertos = Some(Puertos {
            bien: true,
            texto: "El router deja pasar.".to_owned(),
            guia: None,
            falta_permiso: None,
            id_alta: Some(true),
            mudanza: None,
            filtrada: false,
            cortafuegos: false,
            delante: None,
            partes: crate::state::Partes {
                torrents: crate::state::Llegan::Si,
                ..Default::default()
            },
        });
        asentar(&mut rt);
        assert!(entero(&rt, "Abiertas"), "a {ancho}");
        assert!(entero(&rt, "Comprobar otra vez"), "a {ancho}");
        assert!(!se_lee(&rt, "Comprobar y abrir"), "a {ancho}");
    }
}

/// La VPN, el proxy y el puerto se buscaban en «Conexión» y estaban en «Avanzado». Y no se decía qué puerto se usa.
#[test]
fn la_vpn_el_proxy_y_el_puerto_estan_en_conexion() {
    let mut rt = escena("ajustes", 1120.0);
    rt.set_viewport((1120.0, 8000.0), 1.0);
    asentar(&mut rt);
    let alto = |rt: &Runtime<State>, dice: &str| {
        let todos = rt.elements();
        let e = todos.iter().find(|e| e.text.as_deref() == Some(dice));
        e.unwrap_or_else(|| panic!("no se lee «{dice}»")).rect[1]
    };
    let [desde, hasta] = ["apartado-Conexión", "apartado-Privacidad"]
        .map(|clave| cajas(&rt, clave).first().expect("el apartado").rect[1]);
    for dice in [
        "Descargar solo por",
        "Salir por un proxy",
        "Puerto de escucha",
    ] {
        let y = alto(&rt, dice);
        assert!(desde < y && y < hasta, "«{dice}» no está en Conexión");
    }
    assert!(se_lee(&rt, "Ahora se usa el 42011"), "{:?}", textos(&rt));
}
