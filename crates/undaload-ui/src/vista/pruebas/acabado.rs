//! Lo que se remató después de las críticas de vista: cada cosa, en su sitio y diciendo lo que es.

use super::*;
use crate::apariencia::Letra;
use crate::descarga::Hueco;
use crate::state::Reparto;

fn caja_de(rt: &Runtime<State>, clave: &str) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(clave) && a_la_vista(e))
}

/// Una escena en estrecho con la letra elegida.
fn con_letra(nombre: &str, letra: Letra) -> Runtime<State> {
    let mut rt = escena(nombre, 390.0);
    rt.set_viewport((390.0, 780.0), 1.0);
    rt.state.apariencia.letra = letra;
    asentar(&mut rt);
    rt
}

/// La captura de la app instalada: ocho PDF pedidos al asistente, y de cada nombre se leía una letra.
#[test]
fn el_nombre_no_desaparece_en_buscar_ni_en_el_asistente() {
    let exigir = |rt: &Runtime<State>, donde: &str, minimo: f32| {
        let filas: Vec<_> = rt
            .elements()
            .into_iter()
            .filter(|e| e.key.as_deref() == Some("abrir-ficha") && a_la_vista(e))
            .collect();
        assert!(!filas.is_empty(), "{donde}: sin filas");
        for f in filas {
            assert!(f.rect[2] >= minimo, "{donde}: {:.0} puntos", f.rect[2]);
        }
    };
    for (ancho, minimo) in [(1512.0, 220.0), (1120.0, 220.0), (390.0, 140.0)] {
        exigir(
            &escena("resultados", ancho),
            &format!("buscar {ancho}"),
            minimo,
        );
        let rt = escena("asistente-reabierta", ancho);
        exigir(&rt, &format!("asistente {ancho}"), minimo);
    }
}

/// «Con cualquiera…» abre con cualquiera, y se puede compartir ya; pasar a «solo para quien yo diga» apaga eD2k y
/// Kad de verdad, y al volver no se enciende solo.
#[test]
fn solo_para_quien_yo_diga_apaga_ed2k_y_kad() {
    fn elegido(rt: &Runtime<State>) -> (Option<bool>, bool) {
        let Some(Dialogo::Compartir(Reparto::Elegido {
            en_ed2k, privado, ..
        })) = &rt.state.dialogo
        else {
            panic!("no está el cuadro");
        };
        (*en_ed2k, privado.is_some())
    }
    let mut rt = escena("compartir", 1120.0);
    assert_eq!(elegido(&rt), (Some(true), false));
    assert!(!caja_de(&rt, "compartir-ya").expect("botón").disabled);
    rt.click_by_role("radio", "Solo para quien yo diga");
    asentar(&mut rt);
    assert_eq!(elegido(&rt), (Some(false), true));
    assert!(!se_lee(&rt, "Publicarlo también"));
    rt.click_by_role("radio", "Con cualquiera que tenga el enlace");
    asentar(&mut rt);
    assert_eq!(elegido(&rt), (Some(false), false));
    assert!(se_lee(&rt, "Publicarlo también"));
}

/// Un mando del reproductor, por cómo empieza su nombre.
fn mando(rt: &Runtime<State>, nombre: &str) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| e.role == "button" && e.label.as_deref().is_some_and(|l| l.starts_with(nombre)))
}

/// Los mandos de lo que lleva no se quitan mientras se elige la tele: se apagan, y los de al lado no saltan.
#[test]
fn al_elegir_la_tele_los_mandos_no_saltan() {
    for cual in ["Sonido (A)", "Subtítulos (S)"] {
        let antes = mando(&escena("reproductor", 1120.0), cual);
        let antes = antes.unwrap_or_else(|| panic!("falta {cual}"));
        assert!(!antes.disabled);
        for eligiendo in ["reproductor-tele", "reproductor-tele-prepara"] {
            let luego = mando(&escena(eligiendo, 1120.0), cual);
            let luego = luego.unwrap_or_else(|| panic!("{eligiendo}: falta {cual}"));
            assert_eq!(luego.rect[0], antes.rect[0], "{eligiendo}: {cual} salta");
        }
        let en_ella = mando(&escena("reproductor-en-la-tele", 1120.0), cual);
        assert!(en_ella.is_none_or(|e| !e.disabled), "en la tele se cambia");
    }
}

/// Con el modo tranquilo puesto, el cuadro habla de él y no de lo bien que está la conexión.
#[test]
fn el_cuadro_de_la_conexion_se_titula_por_lo_que_cuenta() {
    let titulo = |nombre: &str| {
        let rt = escena(nombre, 1120.0);
        let titulos: Vec<String> = rt
            .elements()
            .into_iter()
            .filter(|e| e.role == "heading" && e.path.contains("dialogo"))
            .filter_map(|e| e.text)
            .collect();
        titulos.join(" ")
    };
    assert!(titulo("conexion-explicada").contains("Modo tranquilo"));
    assert!(titulo("deja-sitio").contains("Dejando sitio"));
}

/// Una carpeta de documentos no va a «Vídeos».
#[test]
fn una_carpeta_de_archivos_va_a_las_descargas() {
    for nombre in ["carpeta-pixeldrain", "mega-carpeta"] {
        let rt = escena(nombre, 1120.0);
        assert!(!se_lee(&rt, "Vídeos ›"), "{nombre}: {:?}", textos(&rt));
        assert!(se_lee(&rt, "Undaload ›"), "{nombre}: {:?}", textos(&rt));
    }
}

/// Con la letra al máximo y en estrecho, ningún cuadro largo echa fuera de la ventana su título ni sus botones.
#[test]
fn con_la_letra_grande_los_cuadros_largos_caben() {
    for nombre in [
        "enlaces-rango",
        "licencia-dbip",
        "licencias",
        "carpeta-pixeldrain",
    ] {
        let rt = con_letra(nombre, Letra::MuyGrande);
        let hoja = caja_de(&rt, "dentro-del-dialogo").expect("cuadro");
        let [_, y, _, alto] = hoja.rect;
        assert!(
            y >= 0.0 && y + alto <= 780.0,
            "{nombre}: de {y} a {}",
            y + alto
        );
    }
}

/// Cuánto vale una invitación y con quién se comparte se leen enteros, también en inglés y con la letra al máximo.
#[test]
fn los_plazos_de_una_invitacion_se_leen_enteros() {
    use undaload_idioma::Idioma;
    for idioma in [Idioma::Espanol, Idioma::Ingles, Idioma::Chino] {
        undaload_idioma::con(idioma, || {
            for (nombre, opciones) in [
                (
                    "carpetas-invitar",
                    &["1 día", "7 días", "30 días", "Sin fin"][..],
                ),
                ("carpetas-mandar", &["1 día", "7 días", "30 días"][..]),
                (
                    "carpetas-elegir",
                    &["Con quien yo invite", "Con cualquiera"][..],
                ),
            ] {
                let rt = con_letra(nombre, Letra::MuyGrande);
                for opcion in opciones {
                    let dicha = undaload_idioma::rotulo(opcion);
                    let entera = rt
                        .elements()
                        .into_iter()
                        .any(|e| e.text.as_deref() == Some(&*dicha) && !e.text_cut);
                    assert!(entera, "{nombre}: «{dicha}» no se lee: {:?}", textos(&rt));
                }
            }
        });
    }
}

/// De dónde sale un programa se lee entero: la opción larga se cortaba porque el mando no contaba lo que mide la primera.
#[test]
fn de_donde_sale_un_programa_se_lee_entero() {
    use undaload_idioma::Idioma;
    for idioma in [Idioma::Espanol, Idioma::Ingles, Idioma::Chino] {
        undaload_idioma::con(idioma, || {
            for ancho in [1120.0, 390.0] {
                let rt = escena("programas", ancho);
                let de_la_tira = |e: &rune::ElementInfo| e.path.contains("/origenes/");
                let hay = rt.elements();
                for dicho in crate::programas::Origen::NOMBRES.map(undaload_idioma::texto) {
                    let suyo = hay
                        .iter()
                        .find(|e| de_la_tira(e) && e.text.as_deref() == Some(dicho))
                        .unwrap_or_else(|| panic!("{idioma:?} a {ancho}: falta «{dicho}»"));
                    assert!(!suyo.text_cut, "{idioma:?} a {ancho}: «{dicho}» se corta");
                }
            }
        });
    }
}

/// La fila y su ficha ofrecen lo mismo de lo que pide cuidado.
#[test]
fn lo_que_ofrece_la_fila_lo_ofrece_su_ficha() {
    let rt = escena("opinion-dudosa", 1120.0);
    let id = rt.state.descarga_abierta.clone().expect("ficha abierta");
    assert!(caja_de(&rt, &format!("ver-{id}")).is_some(), "en la fila");
    assert!(caja_de(&rt, "ver-descarga").is_some(), "en la ficha");
}

/// De un disco de Internet Archive se ve quién lo hizo y con qué licencia, y se llega a las dos cosas.
#[test]
fn un_disco_de_internet_archive_lleva_a_su_autor_y_a_su_licencia() {
    for ancho in [390.0, 1120.0] {
        let rt = escena("detalle-musica-archive", ancho);
        for clave in ["ver-web", "mas-del-autor", "leer-licencia"] {
            assert!(caja_de(&rt, clave).is_some(), "{ancho}: falta {clave}");
        }
        for dicho in ["de dormitor", "CC BY-ND 3.0 · Sin cambios"] {
            assert!(se_lee(&rt, dicho), "{ancho}: falta «{dicho}»");
        }
    }
}

/// Un consejo se puede parar donde se dice que sigue.
#[test]
fn un_consejo_a_medias_se_para_en_su_sitio() {
    let mut rt = escena("asistente-consejo-llegando", 1120.0);
    assert!(se_lee(&rt, "Compruebo más"));
    rt.click("parar-consejo");
    asentar(&mut rt);
    assert!(!se_lee(&rt, "Compruebo más"));
    assert!(se_lee(&rt, "0 A.D."), "lo que ya se enseña se queda");
}

/// Mientras no ha contestado nadie no hay «0 resultados», y se puede dejar.
#[test]
fn esperando_a_las_fuentes_se_puede_volver_a_la_portada() {
    for nombre in ["buscando", "obra-esperando"] {
        let mut rt = escena(nombre, 1120.0);
        assert!(!se_lee(&rt, "0 resultados"), "{nombre}: {:?}", textos(&rt));
        rt.click("cancelar-busqueda");
        asentar(&mut rt);
        assert!(rt.state.busqueda.is_none(), "{nombre}");
        assert_eq!(rt.state.pantalla, Pantalla::Buscar);
    }
}

/// Las que esperan turno se cuentan aparte y una sola vez: el lateral dice las que bajan.
#[test]
fn el_grupo_en_marcha_dice_cuantas_esperan() {
    let mut rt = escena("descargas-cola", 1120.0);
    let bajan = rt.state.activas();
    let esperan = rt
        .state
        .transferencias
        .iter()
        .filter(|t| t.estado == EstadoDescarga::EnCola)
        .count();
    assert!(esperan > 0);
    let hay = |rt: &Runtime<State>, dicho: &str| textos(rt).iter().any(|t| t == dicho);
    let van = format!("{bajan} en marcha");
    for dicho in [van.as_str(), &format!("· {esperan} en cola")] {
        assert!(hay(&rt, dicho), "{dicho}: {:?}", textos(&rt));
    }
    assert!(con_clave(&rt, "grupo-En marcha").is_some(), "el de siempre");
    // Si solo hay cola, solo se dice la cola.
    rt.update(|s, _| {
        s.altas.clear();
        s.transferencias
            .retain(|t| t.estado == EstadoDescarga::EnCola);
        let quedan: Vec<_> = s.transferencias.iter().map(|t| &t.infohash).collect();
        s.registro.retain(|d| quedan.contains(&&d.infohash));
    });
    asentar(&mut rt);
    let dicho = format!("{esperan} en cola");
    assert!(hay(&rt, &dicho), "{dicho}: {:?}", textos(&rt));
    assert!(!se_lee(&rt, "en marcha"), "{:?}", textos(&rt));
}

/// El agua no pasa por detrás de una serie que se sigue.
#[test]
fn el_agua_no_moja_lo_que_se_sigue() {
    for letra in [Letra::ComoEnElMac, Letra::MuyGrande] {
        let rt = con_letra("siguiendo", letra);
        let ultima = rt
            .elements()
            .into_iter()
            .filter(|e| e.path.contains("/siguiendo/") && e.text.is_some())
            .map(|e| e.rect[1] + e.rect[3])
            .fold(0.0, f32::max);
        assert!(ultima > 0.0);
        // Las crestas se quedan un décimo por debajo del nivel.
        let agua = 780.0 - rt.state.oceano.puesta.get().nivel() * 0.9;
        assert!(
            ultima <= agua,
            "{letra:?}: acaba en {ultima}, el agua en {agua}"
        );
    }
}

/// En la Biblioteca, igual que en Descargas: la segunda que se elige saca la barra, y si está abajo del todo se sube.
#[test]
fn en_la_biblioteca_la_que_se_elige_abajo_sigue_a_la_vista() {
    let mut rt = escena("biblioteca-lista", 1120.0);
    rt.update(|s, _| {
        crate::biblioteca::soltar(s);
    });
    asentar(&mut rt);
    let a_medias = |e: &ElementInfo| e.visible[3] >= e.rect[3] / 2.0;
    let ultima = rt
        .elements()
        .into_iter()
        .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("e:")) && a_medias(e))
        .max_by(|a, b| a.rect[1].total_cmp(&b.rect[1]))
        .and_then(|e| e.key)
        .expect("una lista");
    for clave in ["e:1", ultima.as_str()] {
        let [x, y, ancho, alto] = caja_de(&rt, clave).expect("a la vista").visible;
        let (x, y) = (x + ancho * 0.4, y + alto * 0.5);
        rt.physical_input(rune::PhysicalInput::Modifiers(rune::Mods::CMD));
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.physical_input(rune::PhysicalInput::Modifiers(rune::Mods::default()));
        asentar(&mut rt);
    }
    assert_eq!(rt.state.biblioteca.elegidas.len(), 2);
    let barra = caja_de(&rt, "barra-elegidas").expect("la barra");
    let fila = caja_de(&rt, &ultima).expect("la última sigue ahí");
    assert!((fila.visible[3] - fila.rect[3]).abs() < 0.5, "entera");
    assert!(fila.rect[1] + fila.rect[3] <= barra.rect[1], "sin tapar");
}

/// Los vacíos de las secciones llevan su agua, y nunca por detrás de lo que se lee.
#[test]
fn todo_vacio_lleva_su_agua_y_no_moja_el_mensaje() {
    use crate::vista::marea::Mar;
    for nombre in [
        "biblioteca-nada",
        "biblioteca-sin-favoritos",
        "biblioteca-papelera-sin-leer",
        "semana-tranquila",
        "juegos-vacio",
        "juegos-sin-red",
        "explorar-nada",
        "explorar-sin-red",
        "sin-resultados",
        "sin-resultados-categoria",
        "sin-resultados-de-mas",
        "sin-resultados-hola",
    ] {
        for (ancho, alto) in [
            (1512.0, 866.0),
            (1120.0, 740.0),
            (980.0, 600.0),
            (390.0, 780.0),
            (1120.0, 640.0),
            (1120.0, 560.0),
            (1120.0, 480.0),
            (390.0, 640.0),
        ] {
            let mut rt = escena(nombre, ancho);
            rt.set_viewport((ancho, alto), 1.0);
            asentar(&mut rt);
            let mar = rt.state.oceano.puesta.get();
            // Debajo de los filtros de Modelos no siempre cabe.
            assert!(
                mar != Mar::Bajamar
                    || nombre.starts_with("explorar")
                    || alto < 600.0
                    || ancho < alto,
                "{nombre} a {ancho}: sin agua"
            );
            let acaba = |clave: &str| {
                let todos = rt.elements();
                let suyos = todos
                    .iter()
                    .filter(|e| e.path.contains(clave) && a_la_vista(e));
                suyos.map(|e| e.rect[1] + e.rect[3]).fold(0.0, f32::max)
            };
            let boton = [
                "salida-biblioteca",
                "releer-papelera",
                "repetir-explorar",
                "quitar-filtros-vacio",
                "repetir-juegos",
                "buscar-otra-web",
                "buscar-en-todo",
                "de-lo-que-hay",
                "siguiente-paso",
                "seguir-busqueda",
                "quiero-verla",
            ]
            .into_iter()
            .map(acaba)
            .fold(0.0, f32::max);
            // Las crestas se quedan por debajo del nivel, y el panel, con su marco, encima del pie de la ventana.
            let marco = if ancho < 720.0 { 0.0 } else { 8.0 };
            let agua = alto - marco - mar.nivel() * 0.85;
            assert!(
                boton <= agua,
                "{nombre} a {ancho}: acaba en {boton}, el agua en {agua}"
            );
        }
    }
}

/// En una ventana baja la ola se encoge o no sale, y lo que se dice no se monta con las categorías ni con lo de encima.
#[test]
fn en_una_ventana_baja_lo_vacio_no_se_monta_con_nada() {
    use crate::vista::movimiento::encimados;
    for nombre in [
        "sin-resultados",
        "sin-resultados-categoria",
        "sin-resultados-de-mas",
        "sin-resultados-hola",
        "filtros-sin-nada",
        "sin-conexion",
        "juegos-vacio",
        "juegos-sin-red",
        "biblioteca-nada",
        "biblioteca-sin-favoritos",
        "descargas-vacias",
    ] {
        for ancho in [1120.0, 640.0, 390.0] {
            for alto in [420.0, 480.0, 560.0, 640.0] {
                let caso = format!("{nombre} a {ancho}x{alto}");
                let mut rt = escena(nombre, ancho);
                rt.set_viewport((ancho, alto), 1.0);
                asentar(&mut rt);
                let elementos = rt.elements();
                assert_eq!(encimados(&elementos), Vec::<String>::new(), "{caso}");
                let sitio = caja_de(&rt, crate::vista::piezas::SIN_NADA)
                    .unwrap_or_else(|| panic!("{caso}: no está"));
                let dicho = caja_de(&rt, crate::vista::piezas::LO_DICHO).expect("lo que se dice");
                assert!(
                    dicho.rect[1] >= sitio.rect[1] - 0.5,
                    "{caso}: se sale por arriba"
                );
                let ola = elementos.iter().find(|e| {
                    let suya = e.key.as_deref().is_some_and(|k| k.starts_with("ola-viva"));
                    suya && a_la_vista(e) && e.path.contains(crate::vista::piezas::SIN_NADA)
                });
                let cabe = dicho.rect[1] + dicho.rect[3] <= sitio.rect[1] + sitio.rect[3] + 0.5;
                match ola {
                    Some(ola) => {
                        assert!(cabe, "{caso}: con ola y sin caber lo que se dice");
                        assert!(ola.rect[1] >= sitio.rect[1] - 0.5, "{caso}: la ola se sale");
                        assert!(
                            ola.rect[1] + ola.rect[3] <= dicho.rect[1] + 0.5,
                            "{caso}: la ola lo tapa"
                        );
                    }
                    None => assert!(alto < 640.0, "{caso}: aquí la ola cabe"),
                }
            }
        }
    }
}

/// Sin conexión, en Juegos se dice una vez y con un solo botón.
#[test]
fn juegos_sin_red_no_repite_el_error() {
    let rt = escena("juegos-sin-red", 1120.0);
    let todos = rt.elements();
    let botones = todos
        .iter()
        .filter(|e| e.text.as_deref() == Some("Volver a intentarlo"));
    assert_eq!(botones.count(), 1, "{:?}", textos(&rt));
}

/// Pulsar una carpeta que se comparte abre su ficha al lado, y su fila sigue debajo del puntero.
#[test]
fn en_compartir_la_fila_pulsada_no_se_mueve() {
    let [antes, despues] = ["carpetas-lista", "carpetas-en-marcha"].map(|nombre| {
        let mut rt = escena(nombre, 1512.0);
        rt.set_viewport((1512.0, 866.0), 1.0);
        asentar(&mut rt);
        let todos = rt.elements();
        let suya = todos
            .iter()
            .find(|e| e.text.as_deref() == Some("Verano en Garajonay") && a_la_vista(e));
        suya.expect("la carpeta").rect
    });
    assert!(
        (antes[0] - despues[0]).abs() < 1.0,
        "de {antes:?} a {despues:?}"
    );
}

/// Con el botón que lo arregla al lado, la frase no manda pulsar nada. Por dentro sigue entera.
#[test]
fn la_fila_no_manda_pulsar_el_boton_que_tiene_al_lado() {
    for (dicha, entera, boton) in [
        (
            "Se cortó la conexión",
            "Se cortó la conexión. Pulsa Reintentar",
            "Probar ahora",
        ),
        (
            "Se ha parado",
            "Se ha parado sin decir por qué. Pulsa Reintentar",
            "Reintentar",
        ),
    ] {
        let entera = entera.to_owned();
        let mut rt = descargas(|s| {
            s.transferencias = vec![Transferencia {
                estado: EstadoDescarga::Error,
                comprobando: false,
                ..torrent("rota", None, 40.0)
            }];
            s.motivos.insert("rota".to_owned(), entera.clone());
        });
        for donde in ["fila", "ficha"] {
            assert!(boton_con(&rt, boton), "{boton}, en la {donde}");
            assert!(se_lee(&rt, dicha), "{dicha}, en la {donde}");
            assert!(!se_lee(&rt, "Pulsa Reintentar"), "{dicha}, en la {donde}");
            rt.update(|s, _| crate::runtime::mirar(s, Some("rota".to_owned())));
            asentar(&mut rt);
        }
        let f = rt.state.fila_por_id("rota").expect("está");
        let dichas = crate::descarga::frases(&rt.state, &f, crate::descarga::Hueco::Renglon);
        assert_eq!(
            dichas[0].texto, entera,
            "por la frase se sabe qué tiene arreglo"
        );
    }
}

/// De una sola descarga el muelle ya lo dice todo: el lateral no la repite.
#[test]
fn una_sola_descarga_no_se_repite_en_el_lateral() {
    for (cuantas, sale) in [(1, false), (2, true)] {
        let rt = descargas(|s| {
            s.transferencias = (0..cuantas)
                .map(|i| torrent(&format!("t{i}"), Some(1_000_000), 40.0))
                .collect();
            s.pantalla = Pantalla::Ajustes;
        });
        let todos = rt.elements();
        let hay = todos.iter().any(|e| e.key.as_deref() == Some("En curso"));
        assert_eq!(hay, sale, "con {cuantas}");
        assert!(con_clave(&rt, "muelle").is_some());
    }
}

/// Lo que la ficha ya no lleva a la vista está en su «⋯».
#[test]
fn el_menu_de_la_ficha_guarda_lo_que_ya_no_es_un_boton() {
    let mut rt = escena("descarga-con-recibo", 1120.0);
    let id = rt.state.descarga_abierta.clone().expect("hay ficha");
    rt.click("ficha-mas-descarga");
    asentar(&mut rt);
    let hoja = crate::menus::hoja(&rt.state, &crate::menus::Sobre::Descarga(id));
    for orden in [
        "finder",
        "noche",
        "copiar-enlace",
        "copiar-recibo",
        "quitar",
    ] {
        assert!(hoja.buscar(orden).is_some(), "falta «{orden}»");
    }
    // El de un sitio privado no le sirve a nadie más, y llevaría la clave de la persona.
    let Some(Ok(d)) = &mut rt.state.detalle else {
        panic!("la ficha tiene su detalle");
    };
    d.privado = true;
    let suya = rt.state.descarga_abierta.clone().expect("hay ficha");
    let hoja = crate::menus::hoja(&rt.state, &crate::menus::Sobre::Descarga(suya));
    assert!(hoja.buscar("copiar-enlace").is_none());
    assert!(hoja.buscar("copiar-recibo").is_some());
}

/// Debajo del buscador, ↓ señala lo que se propone sin dejar de escribir, e Intro lo hace.
#[test]
fn con_las_flechas_se_abre_la_web_escrita() {
    for nombre in ["web-escrita", "web-escrita-arriba"] {
        let mut rt = escena(nombre, 1120.0);
        rt.update(|s, _| crate::web_escrita::mirar(s));
        asentar(&mut rt);
        assert_eq!(rt.state.web_escrita.elegida, None);
        rt.key(rune::Key::Down.into());
        asentar(&mut rt);
        assert_eq!(rt.state.web_escrita.elegida, Some(0), "{nombre}");
        assert!(se_lee(&rt, "Abrir en el navegador de Undaload"), "{nombre}");
        rt.key(rune::Key::Enter.into());
        asentar(&mut rt);
        assert!(
            rt.state.consulta.text.is_empty(),
            "{nombre}: se ha ido a ella"
        );
    }
}

/// Las sugerencias salen a cualquier ancho y no se cortan, e Intro busca la señalada.
#[test]
fn con_las_flechas_se_busca_lo_que_se_sugiere() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("sugerencias", ancho);
        assert!(se_lee(&rt, "El padre Brown") && se_lee(&rt, "Búsqueda reciente"));
        assert!(se_lee(&rt, "Película · 1972"), "{ancho}: {:?}", textos(&rt));
        rt.update(|s, _| {
            assert!(crate::sugerencias::aceptar(s));
        });
        asentar(&mut rt);
        assert_eq!(rt.state.consulta.text, "El padrino");
        assert!(!se_lee(&rt, "Película · 1972"), "{ancho}: ya se ha buscado");
    }
}

/// Al escribir no queda ninguna señalada, e Intro busca lo escrito. Una sugerencia, solo si se ha ido a ella.
#[test]
fn intro_busca_lo_escrito_si_no_se_ha_elegido_ninguna() {
    for (abajo, se_busca) in [(0, "el padr"), (1, "El padre Brown")] {
        for ancho in [1120.0, 390.0] {
            let mut rt = escena("sugerencias-portada", ancho);
            assert!(se_lee(&rt, "El padrino"), "{ancho}: la lista está delante");
            assert_eq!(rt.state.sugerencias.elegida, None, "{ancho}");
            for _ in 0..abajo {
                rt.key(rune::Key::Down.into());
                asentar(&mut rt);
            }
            rt.key(rune::Key::Enter.into());
            asentar(&mut rt);
            assert_eq!(rt.state.consulta.text, se_busca, "{ancho}");
            assert!(
                !crate::vista::en_portada(&rt.state),
                "{ancho}: se ha buscado"
            );
        }
    }
}

/// En estrecho, lo que cuelga del buscador va a ras de su caja, en la portada y en la cabecera.
#[test]
fn en_estrecho_lo_que_cuelga_del_buscador_va_a_ras_de_su_caja() {
    let web = "archive.org/details/nosferatu-1922";
    for ancho in [390.0, 480.0] {
        for (nombre, escrito, caja) in [
            ("sugerencias-portada", None, "caja-portada"),
            ("web-escrita", None, "caja-portada"),
            ("sugerencias", None, "caja-cabecera"),
            ("sugerencias", Some(web), "caja-cabecera"),
        ] {
            let mut rt = escena(nombre, ancho);
            if let Some(escrito) = escrito {
                // Se borra lo que hay y se escribe encima, como una persona. Cambiar el campo por otro desde fuera le quita
                // el teclado, y sin él la lista se va, que es lo que tiene que hacer.
                rt.key(rune::KeyEvent {
                    key: rune::Key::Command('a'),
                    mods: rune::Mods {
                        cmd: true,
                        ..rune::Mods::default()
                    },
                });
                rt.key(rune::KeyEvent::from(rune::Key::Text(escrito.into())));
                asentar(&mut rt);
                assert_eq!(rt.state.consulta.text, escrito, "{ancho}: se ha escrito");
            }
            let ([x, _, w, _], [suya, _, mide, _]) = (donde(&rt, "web-escrita"), donde(&rt, caja));
            assert!(
                (x - suya).abs() < 0.5 && (w - mide).abs() < 0.5,
                "{nombre} a {ancho}: {x} y {w}, y la caja, {suya} y {mide}"
            );
        }
    }
}

/// En la portada salen encima de lo que hay: nada se mueve, y con Escape queda como estaba.
#[test]
fn en_la_portada_las_sugerencias_no_mueven_nada() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("inicio", ancho);
        rt.update(|s, _| s.consulta = rune::TextEdit::new("el padr"));
        asentar(&mut rt);
        let sitios = |rt: &Runtime<State>| -> Vec<_> {
            let todos = rt.elements().into_iter().filter(a_la_vista);
            todos.map(|e| (e.key, e.text, e.rect)).collect()
        };
        let antes = sitios(&rt);
        assert!(con_clave(&rt, "web-escrita").is_none(), "{ancho}");

        rt.update(|s, _| crate::sugerencias::mirar_ya(s));
        asentar(&mut rt);
        assert!(se_lee(&rt, "El padrino"), "{ancho}: {:?}", textos(&rt));
        let ahora = sitios(&rt);
        let movidos: Vec<_> = antes.iter().filter(|e| !ahora.contains(e)).collect();
        assert!(movidos.is_empty(), "{ancho}: {movidos:?}");

        rt.update(|s, _| {
            assert!(crate::web_escrita::tecla(s, &rune::Key::Escape.into()));
        });
        asentar(&mut rt);
        assert_eq!(sitios(&rt), antes, "{ancho}: con Escape se van");
        assert_eq!(rt.state.consulta.text, "el padr", "lo escrito se queda");
    }
}

/// Un aviso de malware, o de lo que va mal, se lee entero con la ficha abierta y sin ella. Lo demás de la fila sí puede
/// cortarse.
#[test]
fn en_la_lista_lo_rojo_y_lo_ambar_no_se_corta() {
    for ancho in [1600.0, 1120.0, 900.0, 390.0] {
        for nombre in [
            "con-malware",
            "con-malware-abierta",
            "descargas",
            "resistencia-descargas",
            "ed2k-descargas",
        ] {
            let rt = escena(nombre, ancho);
            let filas = rt.state.filas();
            let avisa = |f: &crate::descarga::Frase| {
                use crate::descarga::Tinte;
                matches!(f.tinte, Tinte::Aviso | Tinte::Atasco | Tinte::Mal)
            };
            let mut avisos: Vec<String> = filas
                .iter()
                .flat_map(|f| crate::descarga::frases(&rt.state, f, Hueco::Renglon))
                .filter(avisa)
                .map(|f| f.texto)
                .collect();
            avisos.extend(rt.state.altas.values().filter_map(|a| a.fallo.clone()));
            let cortados: Vec<String> = rt
                .elements()
                .into_iter()
                .filter(|e| a_la_vista(e) && e.text_cut)
                .filter_map(|e| Some(e.text?.replace('\u{a0}', " ")))
                .filter(|t| avisos.iter().any(|a| a.starts_with(t.as_str())))
                .collect();
            assert!(cortados.is_empty(), "{nombre} a {ancho}: {cortados:?}");
        }
        assert!(entero(&escena("con-malware", ancho), "No lo abras"));
    }
}

/// Lo limpio es lo normal: en su fila no lleva color, y sin nada en marcha no hay un cero enorme encima.
#[test]
fn las_terminadas_no_son_una_lista_verde_ni_llevan_un_cero_encima() {
    for ancho in [1120.0, 390.0] {
        let rt = escena("descargas-terminadas", ancho);
        assert!(se_lee(&rt, "1,1 GB · analizado"), "{:?}", textos(&rt));
        assert!(!se_lee(&rt, "Sin malware conocido"));
        assert!(con_clave(&rt, "franja").is_none());
        // «Ver» cae en la misma columna, también en la que aún se analiza.
        let ver: Vec<f32> = rt
            .elements()
            .into_iter()
            .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("ver-a")))
            .map(|e| e.rect[0])
            .collect();
        assert_eq!(ver.len(), 2, "{ancho}");
        assert!((ver[0] - ver[1]).abs() < 0.6, "{ancho}: {ver:?}");
        assert!(con_clave(&escena("descargas", ancho), "franja").is_some());
    }
}

/// Una terminada enseña la imagen que tiene en la Biblioteca. De lo de adultos y de lo que no está limpio, ninguna.
#[test]
fn en_descargas_sale_la_imagen_de_la_biblioteca_si_se_puede_ensenar() {
    use crate::estampas::Foto;
    use crate::state::Verificacion;
    use crate::vista::biblioteca::foto_de_descarga;
    let mut rt = escena("descargas-con-miniatura", 1120.0);
    let sale = |s: &State, id: &str| {
        let fila = s.fila_por_id(id).expect("está");
        matches!(foto_de_descarga(s, &fila), Foto::Lista(..))
    };
    assert!(sale(&rt.state, "a4") && sale(&rt.state, "a5"));
    assert!(!sale(&rt.state, "a6"), "no está en la Biblioteca");
    rt.state
        .verificaciones
        .insert("a4".into(), Verificacion::Analizando);
    assert!(!sale(&rt.state, "a4"), "aún no se sabe si está limpia");
    let suya = rt.state.biblioteca.de_descarga("a5").expect("está").e.id;
    rt.state
        .biblioteca
        .retocar(&[suya], |e| e.adulto = Some(true));
    assert!(!sale(&rt.state, "a5"), "es para adultos");
}

/// Lo que se sabe se dice donde se mira, y no «Se ha parado» o «Undine opina» a secas.
#[test]
fn la_fila_dice_por_que_avisa() {
    for (nombre, dice, no) in [
        ("opinion-dudosa", "Dentro hay un programa", "Undine opina"),
        (
            "descarga-falta-cuenta",
            "Tu clave ya no vale",
            "Se ha parado",
        ),
    ] {
        let rt = escena(nombre, 1120.0);
        let fila: Vec<String> = rt
            .elements()
            .into_iter()
            .filter(|e| e.path.contains("/situacion-") && a_la_vista(e))
            .filter_map(|e| e.text)
            .collect();
        assert!(fila.iter().any(|t| t == dice), "{nombre}: {fila:?}");
        assert!(!fila.iter().any(|t| t == no), "{nombre}: {fila:?}");
    }
    // Que se ha parado, solo si no se sabe por qué.
    use crate::descarga::por_que_en_dos_palabras as por_que;
    assert_eq!(
        por_que("Se ha parado sin decir por qué. Pulsa Reintentar"),
        "Se ha parado"
    );
    assert_eq!(por_que("El servidor dice que no"), "Con un error");
    // En Buscar, lo que se corta es lo que ocupa.
    let rt = escena("ed2k-nombres", 1120.0);
    for aviso in ["un programa disfrazado", "falso, según quien lo tiene"] {
        let e = rt.elements().into_iter().find(|e| {
            let suyo = e.text.as_deref().map(|t| t.replace('\u{a0}', " "));
            a_la_vista(e) && suyo.is_some_and(|t| t.starts_with(aviso))
        });
        assert!(e.is_some(), "«{aviso}» va delante: {:?}", textos(&rt));
    }
}

/// El botón es el que arregla lo que pasa, y no se ofrece otra vez lo que ya se está haciendo.
#[test]
fn no_se_ofrece_lo_que_no_sirve_ni_lo_que_ya_se_hace() {
    for nombre in ["enlace-caducado-ficha", "descarga-falta-cuenta"] {
        let rt = escena(nombre, 1120.0);
        assert!(!boton_con(&rt, "Reintentar"), "{nombre}");
        assert!(!se_lee(&rt, "Mirando cómo va"), "{nombre}: ya ha fallado");
    }
    let rt = escena("comprimidos", 1120.0);
    assert!(se_lee(&rt, "Descomprimiendo"));
    assert!(!textos(&rt).iter().any(|t| t == "Descomprimir"));
    assert!(con_clave(&rt, "franja").is_none(), "no se mueve nada");
}

/// Ni rachas ni puntos.
#[test]
fn los_totales_no_cuentan_dias_seguidos() {
    let rt = escena("totales", 1120.0);
    assert!(se_lee(&rt, "Terminadas"));
    assert!(!se_lee(&rt, "seguidos"), "{:?}", textos(&rt));
}

/// Un vídeo que su web ha quitado se apaga y lo dice, sin botones que no sirven, y los demás siguen a mano.
#[test]
fn un_video_retirado_se_apaga_y_lo_dice() {
    use undaload_engines::video::YA_NO_ESTA;

    // Bajado desde donde sea: en Descargas se lee por qué, y no se ofrece repetirlo.
    let rt = descargas(|s| {
        let mut video = torrent("v", Some(0), 0.0);
        video.motor = undaload_engines::EngineKind::Video;
        video.estado = EstadoDescarga::Error;
        s.transferencias = vec![video];
        s.motivos.insert("v".into(), YA_NO_ESTA.into());
    });
    assert!(se_lee(&rt, "ya no está") || se_lee(&rt, "Ya no está"));
    assert!(!boton_con(&rt, "Reintentar"));
}

/// Un aviso que tiene arreglo lo lleva al lado, y el resto dice cómo está ahora aquello.
#[test]
fn los_avisos_de_descargas_tienen_salida() {
    for (nombre, boton) in [
        ("descargas-sin-vpn", "Elegir otra…"),
        ("red-por-elegir", "Elegir la VPN"),
    ] {
        let mut rt = escena(nombre, 1120.0);
        rt.state.percances.clear();
        rt.state.dialogo = None;
        asentar(&mut rt);
        assert!(boton_con(&rt, boton), "{nombre}");
        rt.click("elegir-vpn");
        asentar(&mut rt);
        assert_eq!(rt.state.pantalla, Pantalla::Ajustes, "{nombre}");
        assert_eq!(rt.state.selectores.abierto, Some("red"), "{nombre}");
    }
    let mut rt = escena("errores", 1120.0);
    assert!(
        se_lee(&rt, "Ahora: parada por un error"),
        "{:?}",
        textos(&rt)
    );
    rt.click("ver-error-0");
    asentar(&mut rt);
    assert!(rt.state.dialogo.is_none());
    assert_eq!(rt.state.descarga_abierta.as_deref(), Some("a7"));
}

/// El número que da el servidor no ayuda a nadie.
#[test]
fn un_enlace_caducado_lo_dice_sin_numeros() {
    let rt = escena("enlace-caducado-ficha", 1120.0);
    assert!(se_lee(&rt, "El servidor no deja descargar con ese enlace"));
    assert!(!se_lee(&rt, "403"), "{:?}", textos(&rt));
}

/// De una web que falla no se dice que falte la conexión: la de al lado está bajando.
#[test]
fn si_falla_su_servidor_no_se_culpa_a_la_conexion() {
    let rt = escena("enlace-caducado", 1120.0);
    assert!(se_lee(&rt, "El servidor falla ahora"), "{:?}", textos(&rt));
    assert!(!se_lee(&rt, "No hay conexión"), "{:?}", textos(&rt));
}

/// A 390 y con cualquier letra, ningún mando del vídeo se sale de su tarjeta: el que no cabe baja a otra línea.
#[test]
fn los_mandos_del_video_caben_en_su_tarjeta() {
    for letra in Letra::TODAS {
        for nombre in ["reproductor", "cine-lista", "tele-puesta"] {
            let rt = con_letra(nombre, letra);
            let [x, _, ancho, _] = donde(&rt, "controles");
            for e in rt.elements() {
                let mando = e.path.contains("/controles") && e.key.is_some() && a_la_vista(&e);
                let [ex, _, ea, _] = e.rect;
                assert!(
                    !mando || (ex >= x - 0.5 && ex + ea <= x + ancho + 0.5),
                    "{nombre} con {letra:?}: «{}» se sale: {:?} de [{x}, {ancho}]",
                    e.key.as_deref().unwrap_or_default(),
                    e.rect
                );
            }
        }
    }
}

/// Con la cola de ayer en pausa, abajo manda lo que se está viendo en la tele: si no, no habría con qué pararlo.
#[test]
fn la_cola_en_pausa_no_tapa_lo_de_la_tele() {
    let mut rt = escena("musica-barra-ayer", 1120.0);
    assert!(con_clave(&rt, "barra-musica").is_some());
    let (_, tele) = ESCENAS
        .iter()
        .find(|(n, _)| *n == "tele-recogida")
        .expect("la escena");
    tele(&mut rt.state);
    asentar(&mut rt);
    assert!(rt.state.musica.hay(), "la cola sigue ahí");
    assert!(con_clave(&rt, "barra-tele").is_some());
    assert!(con_clave(&rt, "barra-musica").is_none(), "una sola barra");
}

/// Al bajar en un comprimido, un código o unos subtítulos, el renglón que pasaba por detrás se montaba con el detalle.
#[test]
fn lo_que_pasa_por_detras_no_se_monta_con_la_cabecera_del_visor() {
    let abajo = |rt: &Runtime<State>, clave: &str| {
        let [_, y, _, alto] = donde(rt, clave);
        y + alto
    };
    for letra in [Letra::ComoEnElMac, Letra::MuyGrande] {
        let rt = con_letra("visor-comprimido", letra);
        let (letras, tapa) = (abajo(&rt, "detalle-visor"), abajo(&rt, "tapa-visor"));
        assert!(letras <= tapa, "{letra:?}: {letras} y se tapa hasta {tapa}");
        // Lo primero de la lista empieza ya fuera de la sombra: sin bajar no cambia nada.
        assert!(
            donde(&rt, "dentro")[1] >= abajo(&rt, "sombra-visor"),
            "{letra:?}"
        );
    }
}

/// Los cuadros de un juego de Windows llevan la portada de su fila, entera, y al lado su nombre: también en estrecho y con
/// la letra más grande.
#[test]
fn cada_cuadro_de_windows_lleva_la_portada_de_su_juego() {
    for nombre in [
        "windows-para-mac",
        "windows-mast",
        "windows-firma",
        "windows-cual",
        "windows-a-solas",
        "windows-poner",
        "windows-internet",
        "windows-internet-vpn",
        "windows-paso",
        "windows-abierto",
        "windows-cerrado",
        "windows-cerrado-vpn",
        "windows-no-va",
        "windows-imposible",
        "windows-falta-macos",
        "windows-que-le-pasa",
        "windows-como-queda",
        "windows-sin-arreglo",
    ] {
        let mirar = |rt: &Runtime<State>, como: &str| {
            let portada = caja_de(rt, "de-que-juego")
                .unwrap_or_else(|| panic!("{nombre}, {como}: sin portada"));
            let [x, y, ancho, alto] = portada.rect;
            assert_eq!([ancho, alto], [67.0, 48.0], "{nombre}, {como}");
            let al_lado = rt.elements().into_iter().any(|e| {
                let [suya, arriba, mide, baja] = e.rect;
                e.text.as_deref() == Some("El faro de las nueve campanas")
                    && suya >= x + ancho
                    && mide > 100.0
                    && arriba < y + alto
                    && arriba + baja > y
            });
            assert!(al_lado, "{nombre}, {como}: su nombre no está al lado");
        };
        mirar(&escena(nombre, 1120.0), "a lo ancho");
        mirar(&con_letra(nombre, Letra::MuyGrande), "en estrecho");
    }
}
