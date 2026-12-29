//! La obra entera, pulsada: temporadas, renglones, puntos y botones.

use rune::{ElementInfo, Runtime};

use super::{
    asentar, boton_con, con_clave, donde, es_control, escena, fuera_de_su_panel, pulsar_en, se_lee,
    textos,
};
use crate::state::State;

fn id(rt: &Runtime<State>) -> u64 {
    rt.state.entera.as_ref().expect("hay obra").busqueda
}

/// La obra de la última respuesta del asistente.
fn id_de_la_charla(rt: &Runtime<State>) -> u64 {
    let ultimo = rt.state.mensajes.last().expect("hay respuesta");
    ultimo.entera.as_ref().expect("hay obra").busqueda
}

fn pulsar(rt: &mut Runtime<State>, clave: &str) {
    let [x, y, ancho, alto] = donde(rt, clave);
    pulsar_en(rt, x + ancho / 2.0, y + alto / 2.0);
    asentar(rt);
}

/// Lo que perdía contra Stremio: con la primera abierta, la segunda y la tercera quedaban fuera de la ventana.
#[test]
fn las_temporadas_se_eligen_arriba_y_ninguna_queda_fuera_de_la_vista() {
    for (nombre, cuantas) in [("obra-serie", 3), ("obra-mil", 8)] {
        for ancho in [1512.0, 1120.0, 390.0] {
            let mut rt = escena(nombre, ancho);
            let id = id(&rt);
            let abre = |n: u32| format!("abrir-{id}-Temporada({n})");
            let sitios: Vec<[f32; 4]> = (1..=cuantas).map(|n| donde(&rt, &abre(n))).collect();
            let lista = donde(&rt, &format!("capitulo-{id}-1-1"));
            for s in &sitios {
                assert!(
                    s[1] + s[3] < lista[1],
                    "{nombre} a {ancho}: {s:?} y {lista:?}"
                );
            }
            let filas = |alto: f32| (sitios[0][1] - alto).abs() < 1.0;
            assert!(filas(sitios[1][1]), "{nombre} a {ancho}: no van en fila");
            // Se ve una y solo una, y pulsar la que ya se ve no la quita.
            for _ in 0..2 {
                rt.click(&abre(2));
                asentar(&mut rt);
                let esta =
                    |n: u32| con_clave(&rt, &format!("abierta-{id}-Temporada({n})")).is_some();
                assert!(esta(2) && !esta(1), "{nombre} a {ancho}");
            }
            // Su dibujo va al lado de su nombre, y no por encima de sus episodios.
            let dibujo = donde(&rt, "dibujo-de-la-temporada");
            let [_, arriba, ..] = donde(&rt, &format!("abierta-{id}-Temporada(2)"));
            let [_, primero, ..] = donde(&rt, &format!("capitulo-{id}-2-1"));
            assert!(
                dibujo[1] >= arriba && dibujo[1] + dibujo[3] <= primero,
                "{nombre} a {ancho}"
            );
            assert!(
                primero - arriba < 130.0,
                "{nombre} a {ancho}: {}",
                primero - arriba
            );
            assert_eq!(fuera_de_su_panel(&rt, ancho), Vec::<String>::new());
        }
    }
    // Con sitio y pocas, cada una dice qué hay; en estrecho, su número, y debajo lo que hay de la elegida.
    assert!(se_lee(
        &escena("obra-serie", 1120.0),
        "7 de 12 episodios en castellano"
    ));
    let rt = escena("obra-serie", 390.0);
    assert!(!se_lee(&rt, "7 de 12 episodios en castellano"));
    assert!(
        se_lee(&rt, "12 episodios en castellano"),
        "{:?}",
        textos(&rt)
    );
    // En el asistente, en renglones.
    let rt = escena("asistente-obra", 1120.0);
    let id = id_de_la_charla(&rt);
    let alto = |n: u32| donde(&rt, &format!("temporada-{id}-Temporada({n})"))[1];
    assert!(alto(2) > alto(1) + 20.0);
}

/// Los puntos no se entendían, y «64 comparten» tampoco: en Buscar se dice con palabras, y los de cada temporada van escritos.
#[test]
fn en_buscar_no_hay_puntos_que_adivinar() {
    for nombre in ["obra-serie", "obra-mil", "obra-larga"] {
        for ancho in [1512.0, 1120.0, 390.0] {
            let rt = escena(nombre, ancho);
            let punto = |k: &str| {
                k.starts_with("episodio-")
                    || k.starts_with("episodios-")
                    || k == "leyenda-episodios"
            };
            let elementos = rt.elements();
            let hay = elementos
                .iter()
                .find(|e| e.key.as_deref().is_some_and(punto));
            assert!(
                hay.is_none(),
                "{nombre} a {ancho}: {:?}",
                hay.map(|e| &e.path)
            );
            // «64 comparten», sin decir quién.
            let suelto = |t: &str| {
                let n = t.strip_suffix(" comparten");
                n.is_some_and(|n| n.chars().all(|c| c.is_ascii_digit() || c == '.'))
            };
            let dichos = textos(&rt);
            assert!(
                !dichos.iter().flat_map(|t| t.split(" · ")).any(suelto),
                "{dichos:?}"
            );
        }
    }
}

/// Pulsa y deja correr el tiempo hasta que la vista llega a donde va: asentarlo antes la pararía a medio camino.
fn pulsar_y_llegar(rt: &mut Runtime<State>, clave: &str) {
    let [x, y, ancho, alto] = donde(rt, clave);
    pulsar_en(rt, x + ancho / 2.0, y + alto / 2.0);
    for _ in 0..40 {
        rt.frame(0.05);
    }
    asentar(rt);
}

/// Uno que no cabe en tres renglones ni a lo ancho.
fn alargar_el_argumento(rt: &mut Runtime<State>) {
    use crate::entera::argumento::Argumento;
    let b = rt.state.busqueda.as_mut().expect("hay búsqueda");
    if let Argumento::Dicho(c) = &b.argumento {
        let mut c = crate::entera::argumento::Contado::clone(c);
        c.texto = format!("{0} {0}", c.texto);
        b.argumento = Argumento::Dicho(std::sync::Arc::new(c));
    }
    rt.state.reordenar();
    asentar(rt);
}

/// Recoge la temporada que sale abierta, para probar lo que pasa al abrirla.
fn plegar(rt: &mut Runtime<State>) {
    let id = id(rt);
    rt.state.enteras.plegar_la_de_entrada(id);
    asentar(rt);
}

/// Una serie sale con su primera temporada abierta y sin mover la vista. Si ya se tiene algo, la primera a la que le falta.
#[test]
fn una_serie_sale_con_su_primera_temporada_abierta() {
    for ancho in [1512.0, 1120.0, 390.0] {
        let mut rt = escena("obra-serie", ancho);
        let id = id(&rt);
        let esta =
            |rt: &Runtime<State>, t: u32| con_clave(rt, &format!("capitulo-{id}-{t}-1")).is_some();
        assert!(esta(&rt, 1) && !esta(&rt, 2) && !esta(&rt, 3), "{ancho}");
        let titulo = |e: &ElementInfo| {
            e.text.as_deref() == Some("One-Punch Man") && e.path.contains("/por-obra/")
        };
        let elementos = rt.elements();
        let titulo = elementos.iter().find(|e| titulo(e)).expect("su título");
        let [_, y, _, alto] = donde(&rt, "cristal");
        assert!(titulo.rect[1] >= y + alto, "{ancho}: se ha movido la vista");
        assert_eq!(fuera_de_su_panel(&rt, ancho), Vec::<String>::new());
        // Plegada, sigue plegada aunque llegue algo más.
        plegar(&mut rt);
        rt.state.reordenar();
        asentar(&mut rt);
        assert!(!esta(&rt, 1), "{ancho}");
    }
    let rt = escena("obra-lo-mio", 1120.0);
    let id = id(&rt);
    let esta = |t: u32| con_clave(&rt, &format!("capitulo-{id}-{t}-1")).is_some();
    assert!(esta(2) && !esta(1), "la primera ya se tiene entera");
}

/// El botón que se busca es el de la serie: el de su OVA, el manga, la música o el juego va sin fondo y más lejos.
#[test]
fn lo_que_no_es_la_serie_va_aparte_y_sin_competir() {
    let rt = escena("obra-serie", 1120.0);
    let id = id(&rt);
    let caja = |b: &str| donde(&rt, &format!("bloque-{id}-{b}"));
    let ([_, serie, _, alto], [_, ova, ..]) = (
        donde(&rt, &format!("abierta-{id}-Temporada(1)")),
        caja("Especiales"),
    );
    assert!(ova - (serie + alto) > 50.0, "{}", ova - (serie + alto));
    let con_fondo = |b: &str| {
        let elementos = rt.elements();
        let suyo = |e: &&ElementInfo| {
            e.role == "button"
                && e.path.contains(&format!("/bloque-{id}-{b}/"))
                && e.key.as_deref().is_some_and(|k| k.starts_with("bajar-"))
        };
        let suyo = elementos.iter().find(suyo).expect("tiene su botón");
        suyo.fill.a > 0.0
    };
    let de_temporada = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(&*format!("bajar-temporada-{id}-1")));
    assert!(de_temporada.expect("tiene su botón").fill.a > 0.0);
    for otro in ["Especiales", "Comics", "BandaSonora", "Juego"] {
        assert!(!con_fondo(otro), "{otro}");
    }
}

/// Con el ajuste puesto, lo que no se ha visto es «Episodio 5» hasta señalarlo, también al oído.
#[test]
fn se_tapan_los_titulos_de_lo_que_no_se_ha_visto() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("obra-primera-temporada", ancho);
        let id = id(&rt);
        let titulo = "El más fuerte";
        assert!(se_lee(&rt, titulo) && !se_lee(&rt, "Episodio 1"), "{ancho}");
        rt.state.preferencias.tapar_titulos = true;
        asentar(&mut rt);
        let se_ve = |rt: &Runtime<State>, dicho: &str| {
            let elementos = rt.elements();
            let suyo = |e: &&ElementInfo| e.text.as_deref() == Some(dicho) && e.opacity > 0.9;
            elementos.iter().any(|e| suyo(&e))
        };
        assert!(se_ve(&rt, "Episodio 1") && !se_ve(&rt, titulo), "{ancho}");
        let lo_dice = |rt: &Runtime<State>| {
            rt.elements()
                .iter()
                .filter_map(|e| e.label.clone())
                .any(|dicho| dicho.contains(titulo))
        };
        assert!(!lo_dice(&rt), "{ancho}: se oye");
        let fila = format!("capitulo-{id}-1-1");
        let suya = fila.clone();
        rt.update(move |_, tx| tx.scroll_center_in("por-obra", suya));
        asentar(&mut rt);
        let [x, y, _, alto] = donde(&rt, &fila);
        rt.pointer_move(x + 60.0, y + alto / 2.0);
        asentar(&mut rt);
        assert!(se_ve(&rt, titulo) && !se_ve(&rt, "Episodio 1"), "{ancho}");
        assert!(se_ve(&rt, "Episodio 2"), "{ancho}: solo el señalado");
    }
}

#[test]
fn elegir_una_temporada_la_deja_a_la_vista() {
    let mut rt = escena("obra-serie", 1120.0);
    let id = id(&rt);
    pulsar_y_llegar(&mut rt, &format!("abrir-{id}-Temporada(2)"));
    let abierta = donde(&rt, &format!("abierta-{id}-Temporada(2)"));
    assert!(
        abierta[1] < super::ALTO - 80.0,
        "se abre fuera de la vista: {abierta:?}"
    );
    assert!(se_lee(&rt, "Los episodios 6, 7 y 10 a 12 en castellano"));
}

#[test]
fn un_punto_dice_su_episodio_y_baja_solo_ese() {
    let mut rt = escena("asistente-obra", 1120.0);
    let id = id_de_la_charla(&rt);
    let punto = |t: u32, n: u32| format!("episodio-{id}-{t}-{n}");
    let dicho = |rt: &Runtime<State>, clave: &str| {
        let e = con_clave(rt, clave).expect("está el punto");
        (e.role, e.label.unwrap_or_default().replace('\u{a0}', " "))
    };
    assert_eq!(
        dicho(&rt, &punto(2, 3)),
        (
            "button",
            "Temporada 2. Descargar el episodio 3 en castellano · 600 MB · La caza de los héroes"
                .to_owned()
        )
    );
    // Lo que falta se explica, pero no hay nada que pulsar.
    assert_eq!(
        dicho(&rt, &punto(2, 6)),
        (
            "img",
            "Temporada 2. Episodio 6 · no lo hay en castellano · El levantamiento de los monstruos"
                .to_owned()
        )
    );
    let antes = rt.state.altas.len();
    rt.click(&punto(2, 3));
    asentar(&mut rt);
    assert_eq!(rt.state.altas.len(), antes + 1, "se pide una y solo una");
}

/// En la lista ↓ ya bajaba desde el buscador; por obra había que pasar por todo el lateral con el tabulador.
#[test]
fn la_flecha_baja_del_buscador_a_lo_primero_de_la_obra() {
    use rune::{Key, KeyEvent};
    for (nombre, ancho) in [
        ("obra-serie", 1120.0),
        ("obra-serie", 390.0),
        ("obra-mil", 1120.0),
    ] {
        let mut rt = escena(nombre, ancho);
        plegar(&mut rt);
        let id = id(&rt);
        rt.update(|_, tx| tx.focus_in("consulta", "input", false));
        asentar(&mut rt);
        rt.key(KeyEvent::from(Key::Down));
        asentar(&mut rt);
        let elementos = rt.elements();
        let foco = elementos.iter().find(|e| e.focused).expect("hay foco");
        let clave = foco.key.clone().unwrap_or_default();
        assert!(
            clave.starts_with(&format!("abrir-{id}-Temporada(")),
            "{nombre} a {ancho}: {}",
            foco.path
        );
        // Intro la abre y no descarga nada.
        let (abiertas, bajan) = (
            rt.state.enteras.de(id).abiertos.len(),
            rt.state.transferencias.len(),
        );
        rt.key(KeyEvent::from(Key::Enter));
        asentar(&mut rt);
        assert_eq!(
            rt.state.enteras.de(id).abiertos.len(),
            abiertas + 1,
            "{nombre}"
        );
        assert_eq!(rt.state.transferencias.len(), bajan, "{nombre}");
    }
}

/// Se cortaba con puntos suspensivos y no había manera de leer lo demás.
#[test]
fn el_argumento_se_abre_entero_ahi_mismo() {
    for ancho in [1512.0, 1120.0, 390.0] {
        let mut rt = escena("obra-serie", ancho);
        if ancho > 390.0 {
            // Con sitio cabe entera, y no hay nada que abrir.
            assert!(con_clave(&rt, "argumento-entero").is_none(), "{ancho}");
            alargar_el_argumento(&mut rt);
        }
        let entero = match &rt.state.entera.as_ref().expect("hay obra").argumento {
            crate::entera::argumento::Argumento::Dicho(c) => c.texto.clone(),
            otro => panic!("{otro:?}"),
        };
        let sitio = donde(&rt, "temporadas");
        let suyo = |rt: &Runtime<State>| {
            let todos = textos(rt);
            let suyo = todos.into_iter().find(|t| t.starts_with("Saitama"));
            suyo.expect("está")
        };
        assert!(suyo(&rt).ends_with('…'), "{ancho}: {}", suyo(&rt));
        // «Más» va en su último renglón y no pisa lo escrito.
        let elementos = rt.elements();
        let texto = elementos
            .iter()
            .find(|e| e.text.as_deref().is_some_and(|t| t.starts_with("Saitama")));
        assert!(!texto.expect("está").text_cut, "{ancho}");
        let [_, y, _, h] = donde(&rt, "argumento");
        let [_, my, _, mh] = donde(&rt, "argumento-entero");
        assert!((my + mh - (y + h)).abs() < 1.0, "{ancho}: {my} {mh}");
        rt.click("argumento-entero");
        asentar(&mut rt);
        assert_eq!(suyo(&rt), entero.replace('\u{a0}', " "), "{ancho}");
        assert_eq!(fuera_de_su_panel(&rt, ancho), Vec::<String>::new());
        rt.click("argumento-entero");
        asentar(&mut rt);
        assert_eq!(
            donde(&rt, "temporadas"),
            sitio,
            "{ancho}: vuelve a su sitio"
        );
    }
}

/// La Biblioteca lo decía y la búsqueda no.
#[test]
fn de_una_serie_se_dice_su_nota_y_lo_que_dura_un_episodio() {
    for ancho in [1120.0, 390.0] {
        let rt = escena("obra-serie", ancho);
        assert!(
            se_lee(&rt, "3 temporadas · 24 min · 8,5 sobre 10 · Acción"),
            "{ancho}: {:?}",
            textos(&rt)
        );
    }
}

/// Con la letra más grande se salía por la derecha, también en la 62.1.
#[test]
fn con_cualquier_letra_nada_de_una_serie_se_sale() {
    for letra in [1.0, 1.3, 1.6] {
        let mut rt = escena("obra-serie", 390.0);
        rt.set_system_text_scale(letra);
        asentar(&mut rt);
        assert_eq!(
            fuera_de_su_panel(&rt, 390.0),
            Vec::<String>::new(),
            "letra {letra}"
        );
        assert!(se_lee(&rt, "2 que hablan de ello o solo lo mencionan"));
    }
}

/// De una de trescientos salen los primeros, y a los últimos se llega de una vez.
#[test]
fn de_una_temporada_larga_se_llega_a_los_ultimos_de_una_vez() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("obra-larga", ancho);
        let id = id(&rt);
        assert!(se_lee(&rt, "2008-2013"), "{ancho}: {:?}", textos(&rt));
        plegar(&mut rt);
        pulsar_y_llegar(&mut rt, &format!("abrir-{id}-Temporada(1)"));
        let esta =
            |rt: &Runtime<State>, n: u32| con_clave(rt, &format!("capitulo-{id}-1-{n}")).is_some();
        assert!(esta(&rt, 1) && esta(&rt, 24) && !esta(&rt, 25) && !esta(&rt, 300));
        assert!(con_clave(&rt, &format!("anteriores-{id}-1")).is_none());
        assert!(se_lee(&rt, "Ver 100 más") && se_lee(&rt, "Ver los últimos"));
        let ultimos = format!("ultimos-episodios-{id}-1");
        let suyos = ultimos.clone();
        rt.update(move |_, tx| tx.scroll_center_in("por-obra", suyos));
        asentar(&mut rt);
        pulsar_y_llegar(&mut rt, &ultimos);
        assert!(esta(&rt, 24) && !esta(&rt, 25) && !esta(&rt, 276));
        assert!(esta(&rt, 277) && esta(&rt, 300), "{ancho}");
        assert!(con_clave(&rt, &ultimos).is_none(), "ya están");
        let [_, y, _, h] = donde(&rt, &format!("capitulo-{id}-1-300"));
        assert!(y + h <= super::ALTO, "{ancho}: el último queda en {y}");
        assert_eq!(fuera_de_su_panel(&rt, ancho), Vec::<String>::new());
    }
}

/// «La comparten 64» no decía quién, ni qué más da; y «Solo en castellano» parecía contar cómo es la serie.
#[test]
fn de_una_temporada_se_dice_con_palabras_que_hay_y_como_llega() {
    for ancho in [1512.0, 1120.0, 390.0] {
        let rt = escena("obra-mil", ancho);
        let (hay, llega) = ("13 episodios en castellano", "baja rápido");
        for dicho in [hay, llega, "Ver solo en castellano"] {
            assert!(se_lee(&rt, dicho), "{ancho}, {dicho}: {:?}", textos(&rt));
        }
        let llano = |e: &ElementInfo| e.text.as_deref().unwrap_or_default().replace('\u{a0}', " ");
        for e in rt.elements() {
            if llano(&e).starts_with(hay) || llano(&e).ends_with(llega) {
                assert!(e.rect[3] < 24.0, "{ancho}, se parte: {:?}", e.text);
            }
        }
        // Quien la oye sabe además cuántos son.
        let abrir = con_clave(&rt, &format!("abrir-{}-Temporada(1)", id(&rt)));
        let oido = abrir
            .and_then(|e| e.label)
            .unwrap_or_default()
            .replace('\u{a0}', " ");
        assert!(
            oido.contains("13 de 13 episodios disponibles")
                && oido.contains("56 personas la comparten"),
            "{ancho}: {oido}"
        );
        assert_eq!(fuera_de_su_panel(&rt, ancho), Vec::<String>::new());
    }
}

/// De una larga de la que ya se tiene algo, cuántos hay de cada manera se lee sin bajar por ella.
#[test]
fn de_una_temporada_larga_se_lee_por_donde_va() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("obra-larga", ancho);
        assert!(!se_lee(&rt, "300 disponibles"), "{ancho}");
        let titulo = "La isla del faro S01E01-E150 1080p Castellano.mkv";
        let otro = "La isla del faro S01E151 1080p Castellano.mkv";
        rt.state.transferencias = vec![
            crate::escenas::bajada("a1", titulo, 100.0),
            crate::escenas::bajada("a2", otro, 40.0),
        ];
        rt.state.enteras.olvidar_lo_mio();
        asentar(&mut rt);
        let cuentas = "Tienes 150 · 1 descargando · 149 disponibles";
        let suya = rt.elements().into_iter().find(|e| {
            let dicho = e.text.as_deref().unwrap_or_default().replace('\u{a0}', " ");
            dicho == cuentas
        });
        assert!(suya.is_some(), "{ancho}: {:?}", textos(&rt));
        assert_eq!(fuera_de_su_panel(&rt, ancho), Vec::<String>::new());
    }
}

/// Cada vez que se rehace la vista se vuelve a pensar qué bajar de cada temporada. Son pocas veces, y no dependen de los
/// episodios que tenga: con trescientos eran 60 ms, y la ficha daba tirones.
#[test]
fn rehacer_la_ficha_de_una_serie_no_echa_mas_planes_por_ser_larga() {
    let planes = |nombre: &str| {
        let mut rt = escena(nombre, 1120.0);
        crate::entera::PLANES.set(0);
        rt.update(|_, _| {});
        rt.frame(0.0);
        crate::entera::PLANES.get()
    };
    let larga = planes("obra-larga");
    assert!((1..=5).contains(&larga), "{larga} con una temporada");
    let con_ocho = planes("obra-mil");
    assert!((8..=5 * 8).contains(&con_ocho), "{con_ocho} con ocho");
}

/// Si ya se tienen algunos, se abre por el primero que falta, y al descargarlo no se mueve de debajo del puntero.
#[test]
fn una_temporada_larga_se_abre_por_el_primero_que_falta() {
    let mut rt = escena("obra-larga", 1120.0);
    plegar(&mut rt);
    let id = id(&rt);
    let bajados = |hasta: u32| {
        let titulo = format!("La isla del faro S01E01-E{hasta} 1080p Castellano.mkv");
        vec![crate::escenas::bajada("a1", &titulo, 100.0)]
    };
    rt.state.transferencias = bajados(150);
    rt.state.enteras.olvidar_lo_mio();
    asentar(&mut rt);
    pulsar_y_llegar(&mut rt, &format!("abrir-{id}-Temporada(1)"));
    let esta =
        |rt: &Runtime<State>, n: u32| con_clave(rt, &format!("capitulo-{id}-1-{n}")).is_some();
    assert!(esta(&rt, 151) && esta(&rt, 174) && !esta(&rt, 150) && !esta(&rt, 175));
    assert!(se_lee(&rt, "Ver 100 anteriores"));
    // Ya se tiene uno más: la lista sigue donde estaba.
    rt.state.transferencias = bajados(151);
    rt.state.enteras.olvidar_lo_mio();
    asentar(&mut rt);
    assert!(esta(&rt, 151) && !esta(&rt, 175));
    pulsar_y_llegar(&mut rt, &format!("anteriores-{id}-1"));
    assert!(esta(&rt, 51) && !esta(&rt, 50));
    assert!(se_lee(&rt, "Ver 50 anteriores"));
}

/// La fecha de cada episodio va en su columna; en estrecho manda el título.
#[test]
fn de_cada_episodio_se_dice_cuando_salio() {
    let rt = escena("obra-primera-temporada", 1120.0);
    assert!(se_lee(&rt, "El más fuerte"));
    assert!(se_lee(&rt, "2 oct 2015"), "{:?}", textos(&rt));
    let rt = escena("obra-primera-temporada", 390.0);
    assert!(se_lee(&rt, "El más fuerte") && !se_lee(&rt, "2 oct 2015"));
    // Las cortas no llevan ningún botón de más.
    assert!(!se_lee(&rt, "Ver los últimos"));
}

/// Los puntos no decían qué episodio era cada uno. Al abrir la temporada sale uno por renglón, con su título y su botón.
#[test]
fn la_temporada_abierta_dice_que_episodio_es_cada_uno() {
    for ancho in [1120.0, 390.0] {
        let cerrada = escena("obra-serie", ancho);
        let id_cerrada = id(&cerrada);
        let suyo = format!("capitulo-{id_cerrada}-2-3");
        assert!(con_clave(&cerrada, &suyo).is_none(), "{ancho}: plegada");
        let mut rt = escena("obra-temporada", ancho);
        let id = id(&rt);
        for (n, titulo) in [(1, "El regreso del héroe"), (12, "Limpiar el destrozo")] {
            assert!(
                con_clave(&rt, &format!("capitulo-{id}-2-{n}")).is_some(),
                "{ancho}: falta el {n}"
            );
            assert!(se_lee(&rt, titulo), "{ancho}: {titulo}");
        }
        assert_eq!(fuera_de_su_panel(&rt, ancho), Vec::<String>::new());
        // El que no hay lo dice y no se pulsa.
        assert!(con_clave(&rt, &format!("bajar-episodio-{id}-2-6")).is_none());
        assert!(se_lee(&rt, "No se ha encontrado"), "{ancho}");
        // Su botón es un dibujo: al oído dice cuál es.
        let boton = con_clave(&rt, &format!("bajar-episodio-{id}-2-3")).and_then(|e| e.label);
        assert!(
            boton.is_some_and(|b| b.contains("Descargar el episodio 3")),
            "{ancho}"
        );
        let antes = rt.state.altas.len();
        rt.update(move |_, tx| tx.scroll_center_in("por-obra", format!("capitulo-{id}-2-3")));
        asentar(&mut rt);
        rt.click(&format!("bajar-episodio-{id}-2-3"));
        asentar(&mut rt);
        assert_eq!(rt.state.altas.len(), antes + 1, "{ancho}: uno y solo uno");
        // Sin títulos se cuentan igual.
        rt.update(|s, _| crate::entera::elegir_temporada(s, id, "Temporada(3)", (3, None)));
        asentar(&mut rt);
        assert!(se_lee(&rt, "Episodio 12"), "{ancho}");
    }
}

/// Con una descarga abajo la lista es más baja, y el nombre de la temporada quedaba debajo de la cabecera.
#[test]
fn con_una_descarga_abajo_tambien_se_ve_el_nombre_de_la_temporada() {
    for ancho in [1512.0, 1120.0, 390.0] {
        for con_descarga in [false, true] {
            let mut rt = escena("obra-serie", ancho);
            let id = id(&rt);
            if con_descarga {
                rt.state.transferencias = vec![crate::escenas::bajada("zz", "Otra cosa.mkv", 40.0)];
                rt.state.enteras.olvidar_lo_mio();
                asentar(&mut rt);
                assert!(
                    con_clave(&rt, "sitio-muelle").is_some(),
                    "{ancho}: hay muelle"
                );
            }
            let abre = format!("abrir-{id}-Temporada(2)");
            let suya = abre.clone();
            rt.update(move |_, tx| tx.scroll_center_unless_visible_in("por-obra", suya));
            asentar(&mut rt);
            pulsar_y_llegar(&mut rt, &abre);
            let [_, y, _, alto] = donde(&rt, "cristal");
            // Su nombre va con sus episodios.
            let suyo = ["abierta", "temporada"]
                .iter()
                .find_map(|que| con_clave(&rt, &format!("{que}-{id}-Temporada(2)")));
            let suyo = suyo.expect("está su nombre").rect[1];
            assert!(
                suyo >= y + alto,
                "{ancho}, con descarga {con_descarga}: el nombre va en {suyo} y la cabecera acaba en {}",
                y + alto
            );
        }
    }
}

/// Con la letra más grande, de la última se leía «el episodio 13 sale el 9 e…».
#[test]
fn con_cualquier_letra_se_lee_cuando_sale_el_siguiente() {
    for ancho in [1512.0, 1120.0, 390.0] {
        for letra in [1.0, 1.6, 2.0] {
            let mut rt = escena("obra-serie", ancho);
            rt.set_system_text_scale(letra);
            asentar(&mut rt);
            let id = id(&rt);
            rt.update(move |s, _| {
                crate::entera::elegir_temporada(s, id, "Temporada(3)", (3, None));
            });
            asentar(&mut rt);
            let suya = format!("/abierta-{id}-Temporada(3)");
            let sale = |t: &str| {
                t.replace('\u{a0}', " ")
                    .ends_with("el episodio 13 sale el 9 ene")
            };
            let elementos = rt.elements();
            let dicho = elementos
                .iter()
                .find(|e| e.path.contains(&suya) && e.text.as_deref().is_some_and(sale))
                .unwrap_or_else(|| panic!("{ancho}, letra {letra}: {:?}", textos(&rt)));
            assert!(!dicho.text_cut, "{ancho}, letra {letra}");
        }
    }
}

/// Se abre debajo de lo que se pulsa. Bajaba hasta el final de la temporada, y los primeros episodios quedaban por arriba.
#[test]
fn al_abrir_una_temporada_se_ven_sus_primeros_episodios() {
    for ancho in [1512.0, 1120.0, 390.0] {
        for temporada in [1, 2, 3] {
            let mut rt = escena("obra-serie", ancho);
            if temporada == 1 {
                plegar(&mut rt);
            }
            let id = id(&rt);
            let abre = format!("abrir-{id}-Temporada({temporada})");
            let suya = abre.clone();
            rt.update(move |_, tx| tx.scroll_center_unless_visible_in("por-obra", suya));
            asentar(&mut rt);
            pulsar_y_llegar(&mut rt, &abre);
            let elementos = rt.elements();
            let abajo = |clave: &str| {
                let e = elementos.iter().find(|e| e.key.as_deref() == Some(clave));
                let e = e.unwrap_or_else(|| panic!("{ancho}: no está {clave}"));
                (e.rect[1], e.rect[1] + e.rect[3])
            };
            let (_, cabecera) = abajo("cristal");
            let (_, panel) = abajo("por-obra");
            for n in [1, 2] {
                let (y, fin) = abajo(&format!("capitulo-{id}-{temporada}-{n}"));
                assert!(
                    y >= cabecera && fin <= panel,
                    "{ancho}, temporada {temporada}: el {n} va de {y} a {fin}, y se ve de {cabecera} a {panel}"
                );
            }
        }
    }
}

/// En estrecho el buscador es otro, y ↓ no hacía nada.
#[test]
fn en_estrecho_la_flecha_baja_del_buscador_a_la_lista() {
    let mut rt = escena("resultados", 390.0);
    rt.update(|_, tx| tx.focus_in("consulta", "input", false));
    asentar(&mut rt);
    rt.key(rune::KeyEvent::from(rune::Key::Down));
    asentar(&mut rt);
    let elementos = rt.elements();
    let foco = elementos.iter().find(|e| e.focused).expect("hay foco");
    assert_eq!(foco.key.as_deref(), Some("abrir-ficha"), "{}", foco.path);
    let primera = rt.state.lineas.first().map(|&l| rt.state.clave_de_linea(l));
    let primera = primera.expect("hay filas");
    assert!(foco.path.contains(&primera), "{}", foco.path);
}

/// Sin partir renglones se salía de la ventana, y de «de qué va» se leía la mitad de una frase.
#[test]
fn el_argumento_se_lee_en_su_sitio_y_no_se_sale() {
    for (ancho, renglones) in [(1512.0, 3.0), (1120.0, 3.0), (390.0, 3.0)] {
        let rt = escena("obra-serie", ancho);
        let [x, y, w, h] = donde(&rt, "argumento");
        let elementos = rt.elements();
        let suyo = elementos
            .iter()
            .find(|e| e.text.as_deref().is_some_and(|t| t.starts_with("Saitama")))
            .expect("está");
        let [tx, ty, tw, th] = suyo.rect;
        assert!(
            tx >= x - 0.5 && tx + tw <= x + w + 0.5,
            "a {ancho}: {:?}",
            suyo.rect
        );
        assert!(
            ty >= y - 0.5 && ty + th <= y + h + 0.5,
            "a {ancho}: {:?}",
            suyo.rect
        );
        assert!(x + w <= ancho, "a {ancho}: se sale");
        // Ocupa los que se le guardan.
        assert!(
            (th - h).abs() < 1.0,
            "a {ancho}: {th} de {h}, para {renglones}"
        );
    }
}

/// Llega después que lo demás: si empujara, se pulsaría otra cosa.
#[test]
fn el_argumento_entra_en_su_hueco_y_no_mueve_nada() {
    use crate::entera::argumento::Argumento;
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("obra-serie", ancho);
        assert!(se_lee(&rt, "Saitama entrenó tanto"), "a {ancho}");
        let sitio = |rt: &Runtime<State>| donde(rt, "temporadas");
        let dicho = sitio(&rt);
        let poner = |rt: &mut Runtime<State>, va: Argumento| {
            rt.update(move |s, _| {
                s.busqueda.as_mut().expect("hay búsqueda").argumento = va;
                s.reordenar();
            });
            asentar(rt);
            assert!(!se_lee(rt, "Saitama entrenó tanto"));
        };
        poner(&mut rt, Argumento::Pidiendo);
        assert_eq!(sitio(&rt), dicho, "a {ancho}");
        assert!(con_clave(&rt, "argumento").is_some());
        // Si no lo hay, no queda un hueco de dos renglones entre los datos y los botones.
        poner(&mut rt, Argumento::Vacio);
        assert!(con_clave(&rt, "argumento").is_none(), "a {ancho}");
        assert!(sitio(&rt)[1] <= dicho[1], "a {ancho}");
    }
}

/// Lo que tarda pierde su sitio y luego llega por la red: lo de debajo sube y baja poco a poco, y acaba donde estaba.
#[test]
fn el_sitio_del_argumento_se_cierra_y_se_abre_sin_saltos() {
    use crate::entera::argumento::Argumento;
    use crate::runtime::Evento;
    let mut rt = escena("obra-serie", 1120.0);
    let b = rt.state.busqueda.as_ref().expect("búsqueda");
    let (id, Argumento::Dicho(contado)) = (b.id, b.argumento.clone()) else {
        panic!("la escena lo trae");
    };
    let sitio = |rt: &Runtime<State>| donde(rt, "temporadas")[1];
    // Asentar deja pedido que lo siguiente caiga ya en su sitio: que no sea lo que se mira.
    let quieta = |rt: &mut Runtime<State>| {
        asentar(rt);
        for _ in 0..3 {
            rt.frame(1.0 / 60.0);
        }
    };
    quieta(&mut rt);
    let abierto = sitio(&rt);
    let mut cerrado = None;
    for llega in [None, Some(contado.as_ref().clone()), None] {
        let desde = sitio(&rt);
        rt.state
            .entorno
            .buzon()
            .enviar(Evento::Argumento(id, llega));
        // El primer fotograma en el que algo se mueve.
        let mut pasa = desde;
        for _ in 0..60 {
            rt.update(|_, tx| tx.request_poll());
            rt.frame(1.0 / 120.0);
            pasa = sitio(&rt);
            if (pasa - desde).abs() > 0.1 {
                break;
            }
        }
        quieta(&mut rt);
        let hasta = sitio(&rt);
        // Tres renglones y su aire, sin que quede nada de ellos.
        assert!((hasta - desde).abs() > 40.0, "{desde} y {hasta}");
        assert!(
            (pasa - desde).abs() < (hasta - desde).abs() * 0.5,
            "de golpe: de {desde} a {pasa}, camino de {hasta}"
        );
        if (desde - abierto).abs() < 1.0 {
            let ya = *cerrado.get_or_insert(hasta);
            assert!((hasta - ya).abs() < 1.0, "{hasta} y {ya}");
        } else {
            assert!((hasta - abierto).abs() < 1.0, "{hasta} y {abierto}");
        }
    }
}

/// Si no se ha podido traducir, se lee en inglés y a su lado se ofrece, sin mover nada de lo de debajo.
#[test]
fn el_argumento_en_ingles_se_ofrece_traducido() {
    use crate::entera::argumento::{Argumento, Contado};
    let mut rt = escena("obra-serie", 1120.0);
    assert!(con_clave(&rt, "traducir-la-ficha").is_none());
    let antes = donde(&rt, "temporadas");
    rt.state.lengua =
        crate::lengua::DelMac::de_muestra(undaload_engines::lengua::Idiomas::default());
    let b = rt.state.busqueda.as_mut().expect("búsqueda");
    b.argumento = Argumento::Dicho(std::sync::Arc::new(Contado {
        texto: "Saitama can beat anyone with a single punch, and since then he is bored."
            .to_owned(),
        url: "https://www.tvmaze.com/shows/2/one-punch-man".to_owned(),
        en_ingles: true,
    }));
    rt.state.reordenar();
    asentar(&mut rt);
    assert!(con_clave(&rt, "traducir-la-ficha").is_some());
    assert_eq!(donde(&rt, "temporadas"), antes);
}

#[test]
fn de_una_serie_se_dice_de_que_va_y_como_se_coge_un_episodio() {
    for (nombre, ancho) in [
        ("obra-serie", 1120.0),
        ("obra-serie", 390.0),
        ("asistente-obra", 1120.0),
    ] {
        let rt = escena(nombre, ancho);
        assert!(se_lee(&rt, "Acción, Comedia, Anime"), "{nombre} a {ancho}");
        // Solo donde hay puntos.
        assert_eq!(
            se_lee(&rt, "Pulsa un punto y se descarga solo ese episodio"),
            nombre == "asistente-obra",
            "{nombre} a {ancho}"
        );
    }
}

#[test]
fn un_episodio_que_solo_viene_en_un_paquete_no_baja_el_paquete() {
    let mut rt = escena("obra-serie", 1120.0);
    let (id, antes) = (id(&rt), rt.state.altas.len());
    // Se puede coger solo el suyo: su botón es como el de los demás.
    let boton = format!("bajar-episodio-{id}-1-4");
    let fila = |rt: &Runtime<State>| {
        let suya = format!("/capitulo-{id}-1-4/");
        let suyos = rt.elements().into_iter().filter(|e| e.path.contains(&suya));
        suyos.filter_map(|e| e.text).collect::<Vec<_>>()
    };
    assert!(con_clave(&rt, &boton).is_some() && !se_lee(&rt, "Con la temporada"));
    assert!(!se_lee(&rt, "Ver ficha"));
    rt.click(&boton);
    asentar(&mut rt);
    assert_eq!(rt.state.altas.len(), antes, "aún no se sabe qué trae");
    // Aquí no hay red: ha contestado que no se sabe, y no se ha bajado nada.
    assert!(se_lee(&rt, "Nadie ha contestado"), "{:?}", textos(&rt));
    rt.state.capitulos.poner((id, 1, 4));
    asentar(&mut rt);
    assert!(fila(&rt).iter().any(|t| t == "En su paquete…"));
    // De una copia que no deja elegir se dice que viene todo.
    for r in &mut rt.state.busqueda.as_mut().expect("hay búsqueda").brutos {
        (r.hit.magnet, r.hit.torrent_url, r.hit.infohash) = (None, None, None);
        r.hit.descarga_directa = Some(format!("https://example.org/{}.zip", r.hit.title));
    }
    rt.state.capitulos = crate::capitulo::Capitulos::default();
    rt.state.reordenar();
    asentar(&mut rt);
    assert!(se_lee(&rt, "Con la temporada"), "{:?}", textos(&rt));
    // De la segunda sigue habiendo sueltos, y esos sí se cogen de uno en uno.
    rt.update(|s, _| crate::entera::elegir_temporada(s, id, "Temporada(2)", (2, None)));
    asentar(&mut rt);
    let suelto = con_clave(&rt, &format!("bajar-episodio-{id}-2-3")).and_then(|e| e.label);
    assert!(suelto.is_some_and(|d| d.contains("Descargar")));
}

#[test]
fn delante_hay_un_boton_principal_y_como_mucho_dos_mas() {
    let con_web = |s: &mut crate::state::State| {
        crate::cobertura::con_una_web(s, Some(undaload_sources::Category::Tv))
    };
    let rt = super::escena_con("obra-serie", 1120.0, con_web);
    let id = id(&rt);
    let pasos = rt
        .elements()
        .iter()
        .filter(|e| {
            e.role == "button"
                && e.key
                    .as_deref()
                    .is_some_and(|k| k.starts_with(&format!("paso-{id}-")))
        })
        .count();
    assert_eq!(pasos, 3);
    assert!(se_lee(&rt, "No dice en qué idioma está"));
}

#[test]
fn se_propone_el_modelo_que_cabe_y_la_pelicula_con_su_año() {
    assert!(se_lee(
        &escena("obra-modelo", 1120.0),
        "Descargar «Faro3 8B»"
    ));
    assert!(se_lee(
        &escena("obra-saga", 1120.0),
        "Descargar «Metrópolis (1927)»"
    ));
}

fn boton_de_la_obra(rt: &Runtime<State>) -> String {
    let clave = format!("paso-{}-bajar", id(rt));
    con_clave(rt, &clave)
        .and_then(|e| e.label)
        .unwrap_or_default()
        .replace('\u{a0}', " ")
}

/// Lo que pasó: al bajar la película, el botón pasaba a ofrecer un trozo suelto como si no se tuviera nada.
#[test]
fn el_boton_de_la_obra_sigue_hablando_de_la_obra() {
    let mut rt = escena("obra-corto", 1120.0);
    assert_eq!(boton_de_la_obra(&rt), "Descargar «El faro (2010)»");
    let antes = rt.state.altas.len();
    let clave = format!("paso-{}-bajar", id(&rt));
    pulsar(&mut rt, &clave);
    assert_eq!(rt.state.altas.len(), antes + 1);
    // Aquí no hay motor que la acepte: se hace como si estuviera en ello.
    for alta in rt.state.altas.values_mut() {
        alta.fallo = None;
    }
    rt.state.reordenar();
    asentar(&mut rt);
    assert_eq!(boton_de_la_obra(&rt), "Descargando «El faro (2010)» · 0 %");
    // Con otra copia que la que se propone, también se tiene.
    let rt = escena("obra-corto-bajando", 1120.0);
    assert_eq!(boton_de_la_obra(&rt), "Descargando «El faro (2010)» · 34 %");
    let rt = escena("obra-corto-mio", 1120.0);
    assert_eq!(boton_de_la_obra(&rt), "Ver «El faro (2010)»");
    assert!(se_lee(&rt, "Lo tienes"));
}

#[test]
fn una_serie_entera_no_ofrece_otra_cosa_suya() {
    let mut rt = escena("obra-serie", 1120.0);
    let una = escena("obra-lo-mio", 1120.0).state.transferencias[0].clone();
    let bajada = |n: u32| {
        let mut t = una.clone();
        t.infohash = format!("a{n}");
        t.nombre = format!("One Punch Man S{n:02}E01-E12 1080p.mkv");
        t
    };
    rt.state.transferencias = (1..=3).map(bajada).collect();
    rt.state.reordenar();
    asentar(&mut rt);
    assert!(!boton_con(&rt, "Descargar «"), "{:?}", textos(&rt));
}

#[test]
fn en_la_obra_no_hay_trozos_ni_enlaces_y_la_musica_va_en_su_disco() {
    let mut rt = escena("obra-corto", 1120.0);
    for sobra in ["part2", ".url", ".gif", "sitio.org", "estudio (1907)"] {
        assert!(!se_lee(&rt, sobra), "{sobra}: {:?}", textos(&rt));
    }
    assert!(se_lee(&rt, "Cortometraje de animación de 2010"));
    assert!(se_lee(&rt, "El faro - Original film score"));
    assert!(se_lee(&rt, "4 pistas"), "{:?}", textos(&rt));
    let obra = rt.state.entera.clone().expect("hay obra");
    let (bloque, fila) = obra
        .orden
        .bloques
        .iter()
        .find_map(|b| match &b.cuerpo {
            undaload_sources::entera::Cuerpo::Filas(f) => {
                let f = f.iter().find(|f| !f.partes.is_empty())?;
                Some((b.clave(), f.clave.clone()))
            }
            undaload_sources::entera::Cuerpo::Temporada(_) => None,
        })
        .expect("está el disco");
    // Bajar el disco son sus cuatro pistas.
    let antes = rt.state.altas.len();
    crate::entera::bajar_fila(&mut rt.state, &obra, &bloque, &fila);
    assert_eq!(rt.state.altas.len(), antes + 4);
}

#[test]
fn una_cancion_tiene_su_cabecera_con_quien_la_toca() {
    let rt = escena("obra-cancion", 1120.0);
    assert!(se_lee(&rt, "Canon in D Major"), "{:?}", textos(&rt));
    assert!(se_lee(&rt, "Canción de Ana Rios"));
    assert_eq!(boton_de_la_obra(&rt), "Descargar «Canon in D Major»");
    assert!(!se_lee(&rt, "METAL SUITS"));
}

/// Con una sola cosa sus datos van bajo el botón, y no otra vez en una lista de una fila. Al pulsarlos salen sus copias.
#[test]
fn lo_unico_que_hay_no_sale_dos_veces() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("obra-cancion", ancho);
        let botones = |rt: &Runtime<State>| {
            let elementos = rt.elements();
            let suyos = elementos.iter().filter(|e| {
                es_control(e)
                    && e.label
                        .as_deref()
                        .is_some_and(|l| l.starts_with("Descargar"))
            });
            suyos.count()
        };
        assert_eq!(botones(&rt), 1, "a {ancho}");
        let suya = format!("abrir-{}-", id(&rt));
        let clave = |e: &ElementInfo| e.key.clone().filter(|k| k.starts_with(&suya));
        let datos = rt.elements().iter().find_map(clave).expect("sus datos");
        let (boton, suyos) = (
            donde(&rt, &format!("paso-{}-bajar", id(&rt))),
            donde(&rt, &datos),
        );
        assert!(suyos[1] >= boton[1] + boton[3], "{suyos:?} y {boton:?}");
        assert!(!hay_copias(&rt));
        pulsar(&mut rt, &datos);
        assert!(hay_copias(&rt), "a {ancho}");
        assert_eq!(fuera_de_su_panel(&rt, ancho), Vec::<String>::new());
    }
}

fn hay_copias(rt: &Runtime<State>) -> bool {
    let elementos = rt.elements();
    let suya = |e: &ElementInfo| e.key.as_deref().is_some_and(|k| k.starts_with("copia-"));
    elementos.iter().any(suya)
}

/// Todas las filas se bajan con el mismo botón; de los modelos, el recomendado lo dice su línea.
#[test]
fn el_modelo_recomendado_lo_dice_su_linea() {
    let rt = escena("obra-modelo", 1120.0);
    let dichos = textos(&rt);
    let veces = dichos.iter().filter(|t| t.starts_with("Recomendado · "));
    assert_eq!(veces.count(), 1, "{dichos:?}");
    assert!(!se_lee(&escena("obra-saga", 1120.0), "Recomendado"));
}

/// Con «Descargar» en vez de «Bajar» los botones ocupan más, y se partía cuánta gente y, debajo, «la comparten».
#[test]
fn cuanta_gente_la_comparte_no_se_queda_a_medias() {
    let rt = escena("obra-mil", 1120.0);
    let suyos: Vec<ElementInfo> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            e.text
                .as_deref()
                .is_some_and(|t| t.replace('\u{a0}', " ").contains("personas la comparten"))
        })
        .collect();
    assert!(suyos.len() > 3, "{:?}", textos(&rt));
    for e in &suyos {
        assert!(e.rect[3] < 24.0, "en dos renglones: {:?}", e.text);
    }
    let rt = escena("obra-artista", 390.0);
    let elementos = rt.elements();
    let partidos: Vec<&str> = elementos
        .iter()
        .filter(|e| e.path.contains("/datos/") && e.text_cut)
        .filter_map(|e| e.text.as_deref())
        .collect();
    assert!(partidos.is_empty(), "{partidos:?}");
    // Al oído, la frase entera.
    let oido = |dicho: &str| {
        let suyo = |e: &ElementInfo| e.label.as_deref().is_some_and(|l| l.contains(dicho));
        elementos.iter().any(suyo)
    };
    assert!(oido("140 personas la comparten") || oido("140\u{a0}personas la\u{a0}comparten"));
}

/// Con más de cien personas pasaba de veinticuatro letras, y salía «140 perso…».
#[test]
fn una_cifra_sale_entera_o_no_sale() {
    use crate::vista::piezas::es_frase;
    for dato in [
        "140 personas la comparten",
        "1.234\u{a0}personas la\u{a0}comparten",
        "solo 3 personas la comparten",
        "210 people are sharing it",
        "only 3 people are sharing it",
        "FLAC",
    ] {
        assert!(!es_frase(dato), "{dato}");
    }
    assert!(es_frase("no la comparte nadie ahora"));
    assert!(es_frase("se descarga en cuanto alguien vuelva"));
}

/// En la pantalla de un portátil sobraba el tercio derecho.
#[test]
fn con_sitio_lo_demas_de_la_obra_va_al_lado() {
    for nombre in ["obra-corto", "obra-saga", "obra-artista"] {
        let rt = escena(nombre, 1512.0);
        let (una, otra) = (donde(&rt, "lo-pedido"), donde(&rt, "lo-demas"));
        assert!((una[1] - otra[1]).abs() < 1.0, "{nombre}: no van a la par");
        assert!(una[0] + una[2] < otra[0], "{nombre}: se pisan");
        assert!(otra[0] + otra[2] > 1_400.0, "{nombre}: sobra sitio");
        assert!(una[2] <= 860.0, "{nombre}: renglones demasiado largos");
        assert_eq!(fuera_de_su_panel(&rt, 1512.0), Vec::<String>::new());
    }
    let rt = escena("obra-corto", 1120.0);
    assert!(con_clave(&rt, "lo-demas").is_none());
}

/// De una serie van primero sus episodios: su OVA, su manga, su música y su juego distraían a su lado, y ahora van debajo.
#[test]
fn lo_demas_de_una_serie_va_debajo_de_sus_episodios() {
    let rt = escena("obra-serie", 1512.0);
    let id = id(&rt);
    let abierta = donde(&rt, &format!("abierta-{id}-Temporada(1)"));
    let demas = donde(&rt, "lo-demas");
    assert!(
        demas[1] > abierta[1] + abierta[3],
        "{demas:?} y {abierta:?}"
    );
    assert!(abierta[2] > 1_000.0, "sobra sitio: {abierta:?}");
    let episodio = donde(&rt, &format!("capitulo-{id}-1-1"));
    assert!(episodio[2] <= 860.0, "renglones demasiado largos");
    assert_eq!(fuera_de_su_panel(&rt, 1512.0), Vec::<String>::new());
}

/// «Películas de Buster Keaton»: una fila por película, con el nombre que tiene aquí, y de dónde sale.
#[test]
fn de_alguien_salen_sus_obras_cada_una_en_su_fila() {
    for ancho in [1512.0, 1120.0, 390.0] {
        let rt = escena("obra-persona", ancho);
        for dicho in [
            "Buster Keaton",
            "El maquinista de La General (1926)",
            "El moderno Sherlock Holmes (1924)",
            "Cops (1922)",
            "Películas: datos de",
        ] {
            assert!(se_lee(&rt, dicho), "{dicho} a {ancho}: {:?}", textos(&rt));
        }
        assert_eq!(fuera_de_su_panel(&rt, ancho), Vec::<String>::new());
    }
}

/// En la ficha de una película, los nombres van en su columna aunque ocupen dos renglones, y nada se dice dos veces.
#[test]
fn los_nombres_de_la_ficha_van_en_su_columna() {
    for ancho in [1512.0, 1120.0, 390.0] {
        let rt = escena("biblioteca-pelicula", ancho);
        let nombres: Vec<ElementInfo> = rt
            .elements()
            .into_iter()
            .filter(|e| e.path.contains("/de-que-va/") && e.role == "button")
            .collect();
        let columna = nombres.first().expect("hay a quién pulsar").rect[0];
        let mut arriba = f32::MIN;
        for e in &nombres {
            let [x, y, ..] = e.rect;
            // El primero de cada renglón.
            if y > arriba + 1.0 {
                assert!((x - columna).abs() < 1.0, "a {ancho}: {:?} en {x}", e.key);
                arriba = y;
            }
        }
        for una_vez in ["Fritz Lang", "Ciencia ficción"] {
            let veces = textos(&rt).iter().filter(|t| t.contains(una_vez)).count();
            assert_eq!(veces, 1, "a {ancho}: «{una_vez}»");
        }
    }
}
/// Con el botón al lado, de «Metropolis Original Soundtrack (1927)» se leía la mitad.
#[test]
fn con_la_letra_grande_y_en_estrecho_se_lee_el_nombre_de_cada_una() {
    for nombre in ["obra-saga", "obra-corto"] {
        let mut rt = escena(nombre, 390.0);
        rt.set_system_text_scale(1.6);
        asentar(&mut rt);
        let elementos = rt.elements();
        let de_una_fila = |mut i: usize| {
            while let Some(p) = elementos[i].parent {
                let clave = elementos[p].key.as_deref().unwrap_or_default();
                if clave.starts_with("abrir-") {
                    return true;
                }
                i = p;
            }
            false
        };
        let cortados: Vec<_> = (0..elementos.len())
            .filter(|i| elementos[*i].text_cut && de_una_fila(*i))
            .map(|i| elementos[i].text.clone())
            .collect();
        assert!(cortados.is_empty(), "{nombre}: {cortados:?}");
        assert_eq!(fuera_de_su_panel(&rt, 390.0), Vec::<String>::new());
    }
}

/// Con el botón más ancho se cortaba «One Punch Man Tomo 01-20 [Castellano][Manga]», que en la 62.1 se leía.
#[test]
fn lo_demas_de_una_serie_dice_su_nombre_entero() {
    for ancho in [1512.0, 1120.0] {
        let rt = escena("obra-serie", ancho);
        for nombre in [
            "One Punch Man Tomo 01-20 [Castellano][Manga]",
            "One-Punch Man v01-31 (2015-2025) (Digital)",
        ] {
            let elementos = rt.elements();
            let suyo = elementos.iter().find(|e| e.text.as_deref() == Some(nombre));
            let suyo = suyo.unwrap_or_else(|| panic!("{nombre} a {ancho}: {:?}", textos(&rt)));
            assert!(!suyo.text_cut, "se corta a {ancho}: {nombre}");
        }
        assert_eq!(fuera_de_su_panel(&rt, ancho), Vec::<String>::new());
    }
}

/// «Los miserables» a secas: las tres se ven sin bajar, y ningún botón elige por nadie.
#[test]
fn si_se_llaman_igual_se_ven_las_tres_y_no_se_elige() {
    let rt = escena("obra-tres", 1120.0);
    let id = id(&rt);
    assert!(se_lee(&rt, "Libro, película y serie"), "{:?}", textos(&rt));
    assert!(con_clave(&rt, &format!("paso-{id}-bajar")).is_none());
    for clase in ["Libros", "Películas", "Temporadas"] {
        assert!(se_lee(&rt, clase), "{clase}: {:?}", textos(&rt));
    }
    assert!(
        se_lee(&rt, "Ver 1 más"),
        "de las películas, tres: {:?}",
        textos(&rt)
    );
}
