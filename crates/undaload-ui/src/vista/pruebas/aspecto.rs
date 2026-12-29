//! Lo que se elige del aspecto y lo que hace que ninguna pantalla se quede atrás.

use super::*;
use crate::apariencia::{Densidad, Letra};
use crate::state::Verificacion;
use crate::vista::ajustes::{Apartado, abrir_por};

fn poner(rt: &mut Runtime<State>, densidad: Densidad, letra: Letra) {
    rt.state.apariencia.densidad = densidad;
    rt.state.apariencia.letra = letra;
    asentar(rt);
}

/// «中文» está en el selector de idioma, y con él Rune leía entera a memoria la letra china de macOS: 61 MB por entrar en
/// Ajustes. Ver `vendor/rune-text-fonts/PROCEDENCIA.md`.
#[test]
fn la_letra_china_del_sistema_se_queda_en_el_disco() {
    // La memoria es de todo el proceso: se mide en uno aparte, sin las demás pruebas.
    let suyo = std::process::Command::new(std::env::current_exe().expect("esta prueba"))
        .args([
            "--exact",
            "vista::pruebas::aspecto::lo_que_suma_la_letra_china",
            "--ignored",
            "--nocapture",
        ])
        .output()
        .expect("se abre");
    let dicho = String::from_utf8_lossy(&suyo.stdout);
    assert!(
        suyo.status.success() && dicho.contains("1 passed"),
        "{dicho}{}",
        String::from_utf8_lossy(&suyo.stderr)
    );
}

#[test]
#[ignore = "la abre la de arriba, sola en su proceso"]
fn lo_que_suma_la_letra_china() {
    let mide = |texto: &str| {
        let letra = rune::TextStyle::new(13.0, 400.0);
        rune::text::measure(texto, &[], letra, None).0
    };
    assert!(mide("Español") > 0.0);
    let antes = crate::runtime::uso::Uso::ahora().memoria;
    assert!(mide("中文") > 20.0, "sale con su letra");
    let suma = crate::runtime::uso::Uso::ahora().memoria - antes;
    println!("CONSUMO: la letra china suma {suma:.1} MB");
    assert!(suma < 20.0, "{suma:.1} MB");
}

#[test]
fn la_densidad_y_la_letra_cambian_las_filas_al_momento() {
    let mut rt = escena("resultados", 1120.0);
    let alto = |rt: &Runtime<State>| {
        let fila = rt.elements().into_iter().find(|e| e.role == "listitem");
        fila.expect("hay resultados").rect[3]
    };
    let normal = alto(&rt);
    poner(&mut rt, Densidad::Compacta, Letra::ComoEnElMac);
    let compacta = alto(&rt);
    poner(&mut rt, Densidad::Comoda, Letra::ComoEnElMac);
    let comoda = alto(&rt);
    assert!(compacta < normal && normal < comoda);
    poner(&mut rt, Densidad::Normal, Letra::MuyGrande);
    assert!(alto(&rt) > comoda, "con la letra crece también la fila");
}

/// ⌘+ lo pinta todo más grande, hasta el doble, sin que nada importante se quede fuera; ⌘− lo deja como estaba.
#[test]
fn todo_se_amplia_al_doble_con_el_teclado() {
    let mut rt = escena("descargas", 1120.0);
    let pulsar = |rt: &mut Runtime<State>, que: char| {
        rt.key(rune::KeyEvent {
            key: rune::Key::Command(que),
            mods: rune::Mods {
                cmd: true,
                ..rune::Mods::default()
            },
        });
        asentar(rt);
    };
    for _ in 0..4 {
        pulsar(&mut rt, '+');
    }
    assert_eq!(rt.state.preferencias.ampliacion, 200);
    assert_eq!(rt.zoom(), 2.0);
    // Y se queda ahí al volver a pintar: medía la ventana ya ampliada y encogía una vuelta sí y otra no.
    for _ in 0..3 {
        rt.update(|_, _| ());
        asentar(&mut rt);
        assert_eq!(rt.zoom(), 2.0);
    }
    // La ventana tiene la mitad de puntos: es la vista estrecha, y se llega a todo.
    let elementos = rt.elements();
    let botones: Vec<&ElementInfo> = elementos.iter().filter(|e| es_control(e)).collect();
    assert!(botones.len() > 5);
    let raiz = elementos
        .iter()
        .find(|e| e.key.as_deref() == Some("undaload"));
    let ancho = raiz.expect("la raíz").rect[2];
    for e in botones {
        let [x, _, w, _] = e.rect;
        assert!(x + w / 2.0 <= ancho, "{:?} se sale", e.key);
    }
    for _ in 0..4 {
        pulsar(&mut rt, '-');
    }
    assert_eq!((rt.state.preferencias.ampliacion, rt.zoom()), (100, 1.0));
}

#[test]
fn elegir_densidad_y_letra_se_guarda() {
    let mut rt = escena("ajustes", 1120.0);
    rt.set_viewport((1120.0, 1300.0), 1.0);
    asentar(&mut rt);
    for (nombre, papel) in [("Compacta", "densidad"), ("Mayor", "letra")] {
        let boton = rt
            .elements()
            .into_iter()
            .find(|e| es_control(e) && e.label.as_deref() == Some(nombre))
            .or_else(|| {
                rt.elements()
                    .into_iter()
                    .find(|e| e.text.as_deref() == Some(nombre))
            })
            .unwrap_or_else(|| panic!("falta {papel}: {nombre}"));
        let [x, y, ancho, alto] = boton.rect;
        pulsar_en(&mut rt, x + ancho / 2.0, y + alto / 2.0);
        asentar(&mut rt);
    }
    assert_eq!(rt.state.preferencias.densidad, Densidad::Compacta.id());
    assert_eq!(rt.state.preferencias.letra, Letra::Mayor.id());
}

#[test]
fn el_indice_baja_a_cada_apartado_y_dice_cual_se_lee() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("ajustes", ancho);
        for cual in Apartado::TODOS {
            rt.update(move |s, tx| crate::vista::ajustes::ir_al_apartado(s, tx, cual));
            asentar(&mut rt);
            let cabecera = donde(&rt, &cual.clave());
            assert!(
                cabecera[1] >= 0.0 && cabecera[1] < ALTO,
                "{cual:?} a {ancho}: {cabecera:?}"
            );
            assert_eq!(rt.state.selectores.apartado, cual, "a {ancho}");
        }
        assert_eq!(
            rt.state.selectores.avanzado,
            Some(true),
            "se despliega solo"
        );
    }
}

#[test]
fn un_aviso_de_conexion_lleva_a_conexion() {
    let mut rt = escena("descargas", 1120.0);
    abrir_por(&mut rt.state, Apartado::Conexion);
    asentar(&mut rt);
    asentar(&mut rt);
    assert_eq!(rt.state.pantalla, Pantalla::Ajustes);
    let alto = donde(&rt, &Apartado::Conexion.clave())[1];
    assert!((0.0..ALTO).contains(&alto), "{alto}");
}

/// Ni la cifra suelta ni dentro de otra frase; y se dice de dónde sale la calidad.
#[test]
fn la_ficha_dice_arriba_lo_que_decide_y_no_lo_repite() {
    for (nombre, cifras, segun) in [
        (
            "detalle",
            &["6,9\u{a0}GB", "412", "1080p"][..],
            "En el título",
        ),
        (
            "detalle-musica",
            &["1,1\u{a0}GB", "57", "FLAC"],
            "En el título",
        ),
        ("programa", &["33.0.3", "GPL-2.0"], ""),
        ("recurso-ficha", &["12,6\u{a0}MB", "CC0-1.0"], ""),
    ] {
        let rt = escena(nombre, 1120.0);
        let ficha: Vec<String> = rt
            .elements()
            .into_iter()
            .filter(|e| e.path.contains("detalle/") && a_la_vista(e))
            // El nombre de origen y lo que va detrás, los archivos y las otras copias, es lo que es.
            .filter_map(|e| e.text)
            .take_while(|t| !t.starts_with("Archivos") && !t.starts_with("Otras versiones"))
            .filter(|t| !t.contains("x265") && !t.contains('[') && !t.contains(".dmg"))
            .collect();
        for cifra in cifras {
            let suelta = cifra.replace('\u{a0}', " ");
            let en = |t: &&String| {
                let t = t.replace('\u{a0}', " ");
                t.split([' ', ',', '·']).any(|p| p == suelta) || t == suelta
            };
            let veces: Vec<_> = ficha.iter().filter(en).collect();
            assert_eq!(veces.len(), 1, "{nombre}, {cifra}: {veces:?} en {ficha:?}");
        }
        // De dónde sale la calidad se lee debajo de ella, y lo dice entero al señalarla y a quien la oye.
        assert!(segun.is_empty() || se_lee(&rt, segun), "{nombre}");
        let suya = format!("{segun}: ");
        let mut dichas = rt.elements().into_iter().filter_map(|e| e.label);
        assert!(
            segun.is_empty() || dichas.any(|l| l.starts_with(&suya) && l.contains(", según ")),
            "{nombre}"
        );
        assert!(!se_lee(&rt, "No lo dice su título"), "{nombre}");
    }
    assert!(se_lee(
        &escena("detalle", 1120.0),
        "45 descargando, según la fuente"
    ));
}

/// Con el teclado, pausar no suelta el botón aunque cambie de sitio: el siguiente espacio continúa.
#[test]
fn pausar_desde_la_ficha_no_suelta_el_foco() {
    let mut rt = escena("descarga-detalle", 1120.0);
    let id = rt.state.descarga_abierta.clone().expect("hay una abierta");
    rt.update(|_, tx| tx.focus("pausar-descarga", true));
    asentar(&mut rt);
    let estado = |rt: &Runtime<State>| rt.state.fila_por_id(&id).expect("está").estado;
    let de_antes = estado(&rt);
    for vez in 0..2 {
        rt.key(KeyEvent::from(Key::Text(" ".into())));
        asentar(&mut rt);
        assert_eq!(estado(&rt) == de_antes, vez == 1, "vuelta {vez}");
        let foco = rt.elements().into_iter().find(|e| e.focused);
        let foco = foco.and_then(|e| e.label).unwrap_or_default();
        assert!(
            foco.starts_with(["Continuar", "Pausar"][vez]),
            "vuelta {vez}: «{foco}»"
        );
    }
}

/// Desde el cuadro de la conexión: se cierra, el viaje espera a que no se lea y acaba en su sitio.
#[test]
fn del_cuadro_se_va_a_conexion_cuando_ya_no_se_lee() {
    let mut rt = escena("conexion-explicada", 1120.0);
    rt.click("ajustes-de-conexion");
    rt.frame(0.02);
    assert!(rt.state.dialogo.is_none());
    assert_ne!(rt.state.pantalla, Pantalla::Ajustes, "aún se está cerrando");
    for _ in 0..12 {
        rt.frame(0.02);
    }
    asentar(&mut rt);
    assert_eq!(rt.state.pantalla, Pantalla::Ajustes);
    let alto = donde(&rt, &Apartado::Conexion.clave())[1];
    assert!((0.0..ALTO).contains(&alto), "{alto}");
}

#[test]
fn lo_traido_de_otro_mac_se_ve_sin_reiniciar() {
    let mut s = State::default();
    s.preferencias.densidad = Densidad::Compacta.id().to_owned();
    s.preferencias.letra = Letra::Mayor.id().to_owned();
    s.apariencia.traer(&s.preferencias, &s.mis_temas);
    assert_eq!(s.apariencia.densidad, Densidad::Compacta);
    assert_eq!(s.apariencia.letra, Letra::Mayor);
}

#[test]
fn lo_que_no_consta_de_un_juego_se_dice_una_vez() {
    let rt = escena("juego-no-consta", 1120.0);
    let veces = textos(&rt).iter().filter(|t| *t == "No consta").count();
    assert_eq!(veces, 1);
    assert!(se_lee(&rt, "Si va en tu Mac, género, idioma, permiso"));
}

#[test]
fn un_ejemplo_se_copia_en_el_redactor_sin_enviarse() {
    let mut rt = escena("asistente-vacio", 1120.0);
    let ejemplo = rt
        .elements()
        .into_iter()
        .find(|e| {
            e.label
                .as_deref()
                .is_some_and(|l| l.starts_with("Escribir «"))
        })
        .expect("hay ejemplos");
    let [x, y, ancho, alto] = ejemplo.rect;
    pulsar_en(&mut rt, x + ancho / 2.0, y + alto / 2.0);
    asentar(&mut rt);
    assert_eq!(
        rt.state.borrador.text.to_string(),
        "Una del Oeste muda, en buena calidad"
    );
    assert!(rt.state.mensajes.is_empty() && !rt.state.pensando);
}

/// La ola de «ha salido limpio» es para lo que se acaba de mirar, no para lo que se repasa al abrir.
#[test]
fn salir_limpio_se_celebra_una_vez() {
    let limpio = || {
        let rt = escena("descargas-terminadas", 1120.0);
        let hecha = |v: &Verificacion| super::super::es_limpia(v);
        let mut todas = rt.state.verificaciones.iter();
        let (id, v) = todas.find(|(_, v)| hecha(v)).expect("hay una limpia");
        (id.clone(), v.clone())
    };
    let (id, hecha) = limpio();
    let cual = crate::vista::portadas::semilla(&id);
    let mut rt = escena("descargas-terminadas", 1120.0);
    let llega = |rt: &mut Runtime<State>, v: Verificacion| {
        crate::runtime::aplicar(
            &mut rt.state,
            crate::runtime::Evento::Verificacion(id.clone(), v),
        );
    };
    llega(&mut rt, hecha.clone());
    assert!(!rt.state.tramas.va_por(cual), "solo se estaba repasando");
    rt.state.sin_mirar.insert(id.clone());
    llega(&mut rt, hecha);
    assert!(rt.state.tramas.va_por(cual));
    assert!(!rt.state.sin_mirar.contains(&id), "y no vuelve a contar");
}

/// Con pocos resultados el agua llena el hueco, y nunca por detrás de una fila, de lo que va al final ni
/// de la ficha; tampoco con la letra al máximo.
#[test]
fn el_agua_de_los_resultados_no_pasa_por_detras_de_ninguno() {
    use crate::vista::marea::Mar;
    let mut con_agua = 0;
    for nombre in [
        "resultados",
        "resultados-musica",
        "resultados-fotos",
        "kiwix",
        "recursos",
        "programas",
        "obra-cancion",
        "resultados-programa-por-obra",
    ] {
        for ancho in [1120.0, 390.0] {
            for letra in [Letra::ComoEnElMac, Letra::MuyGrande] {
                let mut rt = escena(nombre, ancho);
                poner(&mut rt, Densidad::Normal, letra);
                let mar = rt.state.oceano.orilla.get();
                if mar == Mar::Bajamar {
                    continue;
                }
                con_agua += 1;
                let abajo = rt
                    .elements()
                    .iter()
                    .filter(|e| e.path.contains("resultados/") || e.path.contains("por-obra/"))
                    .filter(|e| e.text.is_some() && a_la_vista(e))
                    .map(|e| e.rect[1] + e.rect[3])
                    .fold(0.0, f32::max);
                assert!(
                    abajo > 0.0 && abajo <= ALTO - mar.nivel(),
                    "{nombre} {ancho} {letra:?}: {abajo}"
                );
            }
        }
    }
    assert!(con_agua > 4, "{con_agua}");
    let sola = escena("obra-cancion", 1120.0);
    assert_ne!(sola.state.oceano.orilla.get(), Mar::Bajamar);
    let mut rt = escena("resultados-musica", 1120.0);
    rt.state.abierto = Some(rt.state.resultados[0].clone());
    asentar(&mut rt);
    assert_eq!(rt.state.oceano.orilla.get(), Mar::Bajamar);
}

/// El agua que se pinta es la que se mueve, en todas las escenas: en Compartir se veía y estaba clavada.
#[test]
fn donde_se_ve_el_mar_el_mar_se_mueve() {
    use crate::vista::marea::Mar;
    let mut con_agua = std::collections::BTreeSet::new();
    for (nombre, _) in crate::escenas::ESCENAS {
        for ancho in [1120.0, 390.0] {
            let mut rt = escena(nombre, ancho);
            let s = &mut rt.state;
            let puesta = s.oceano.puesta.get();
            if puesta == Mar::Bajamar || crate::vista::tapada(s) {
                continue;
            }
            con_agua.insert(s.pantalla.titulo());
            let mar = crate::vista::mar(s);
            assert_eq!(mar, Some(puesta), "{nombre} a {ancho}");
            s.oceano.quieto.set(false);
            for i in 0..2 {
                assert!(s.oceano.avanzar(f64::from(i), mar), "{nombre} a {ancho}");
            }
        }
    }
    for pantalla in [
        Pantalla::Buscar,
        Pantalla::Asistente,
        Pantalla::Descargas,
        Pantalla::Biblioteca,
        Pantalla::Compartir,
    ] {
        assert!(
            con_agua.contains(pantalla.titulo()),
            "{}",
            pantalla.titulo()
        );
    }
}

/// Dentro de la misma pantalla el mar también baja y sube: al empezar a hablar tapaba la respuesta.
#[test]
fn el_mar_va_a_su_sitio_sin_cambiar_de_pantalla() {
    use crate::vista::marea::Mar;
    let mut o = crate::vista::marea::Oceano::default();
    assert!(!o.poner(Mar::Calma), "la primera vez sale en su sitio");
    assert!(o.poner(Mar::Remanso) && o.falta()[1] < -200.0);
    let mut antes = o.falta()[1];
    let mut n = 0;
    while o.avanzar(f64::from(n) / 60.0, Some(Mar::Remanso)) && o.falta() != [0.0; 2] {
        let ahora = o.falta()[1];
        assert!(
            (antes..=0.0).contains(&ahora),
            "ni se para ni se pasa: {antes} {ahora}"
        );
        antes = ahora;
        n += 1;
        assert!(n < 120, "no llega");
    }
    assert!(!o.poner(Mar::Remanso));
    // Aunque no haya agua que mover, se retira del todo.
    assert!(o.poner(Mar::Bajamar) && o.avanzar(9.0, None));
    o.quieto.set(true);
    assert!(!o.avanzar(9.1, None) && o.falta() == [0.0; 2]);
}

#[test]
fn lo_que_se_escribe_tras_una_respuesta_larga_se_ve() {
    use crate::state::{Mensaje, Rol};
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("asistente-obra", ancho);
        rt.update(|s, _| {
            s.mensajes
                .push(Mensaje::nuevo(Rol::Usuario, "cuánto ocupa"));
            s.mensajes
                .push(Mensaje::nuevo(Rol::Asistente, "Catorce gigas."));
        });
        rt.update(|s, tx| {
            crate::runtime::poll(s, 1.0, tx);
        });
        for _ in 0..120 {
            rt.frame(1.0 / 60.0);
        }
        rt.settle_all();
        assert!(se_lee(&rt, "Catorce gigas."), "a {ancho}");
    }
}

/// Al entrar en Descargas no se lee el título y, un rato después, las filas: van a la vez. La que llega
/// a la lista ya puesta sí espera a que las demás se aparten.
#[test]
fn las_filas_de_descargas_entran_con_su_pantalla() {
    let mut rt = escena("buscar-con-descargas", 1120.0);
    assert_ne!(rt.state.pantalla, Pantalla::Descargas);
    rt.update(|s, _| s.ir_a(Pantalla::Descargas));
    let mut vistas = 0;
    for n in 0..20 {
        rt.frame(1.0 / 60.0);
        let elementos = rt.elements();
        let de = |cual: &dyn Fn(&ElementInfo) -> bool| {
            let e = elementos.iter().find(|e| !e.exiting && cual(e));
            e.map(|e| e.opacity)
        };
        let resumen = de(&|e| e.key.as_deref() == Some("cifra-Bajando a"));
        let fila = de(&|e| e.key.as_deref().is_some_and(|k| k.starts_with("descarga-")));
        if let (Some(resumen), Some(fila)) = (resumen, fila) {
            vistas += 1;
            assert!(fila >= resumen - 0.05, "fotograma {n}: {fila} y {resumen}");
        }
    }
    assert!(vistas > 10, "{vistas}");
    assert!(rt.state.lista_puesta.get());
}

/// En una ficha estrecha con la letra al máximo, las cifras de arriba no se cortan.
#[test]
fn las_cifras_de_la_ficha_se_leen_enteras() {
    for nombre in [
        "detalle",
        "detalle-musica",
        "programa",
        "modelo-hugging-face",
    ] {
        for ancho in [1120.0, 390.0] {
            for letra in [Letra::ComoEnElMac, Letra::MuyGrande] {
                let mut rt = escena(nombre, ancho);
                poner(&mut rt, Densidad::Normal, letra);
                let cortadas: Vec<_> = rt
                    .elements()
                    .into_iter()
                    .filter(|e| e.path.contains("/cifras/") && e.text_cut)
                    .filter_map(|e| e.text)
                    .collect();
                assert!(
                    cortadas.is_empty(),
                    "{nombre} {ancho} {letra:?}: {cortadas:?}"
                );
            }
        }
    }
}

/// Ni con las filas más juntas se tocan las portadas de dos resultados.
#[test]
fn las_portadas_de_la_lista_no_se_tocan() {
    let mut rt = escena("resultados", 1120.0);
    for (densidad, letra) in [
        (Densidad::Compacta, Letra::Menor),
        (Densidad::Normal, Letra::ComoEnElMac),
    ] {
        poner(&mut rt, densidad, letra);
        let elementos = rt.elements();
        let suyas = elementos
            .iter()
            .filter(|e| e.key.as_deref() == Some("portada-propia"));
        let mut suyas: Vec<_> = suyas.map(|e| e.rect).collect();
        suyas.sort_by(|a, b| a[1].total_cmp(&b[1]));
        assert!(suyas.len() > 5);
        for par in suyas.windows(2) {
            assert!(par[1][1] - par[0][1] - par[0][3] >= 6.0, "{par:?}");
        }
    }
}

/// En una ventana baja, un título solo con algo casi borrado debajo no dice nada: sale con su primera fila entera o al deslizar.
#[test]
fn un_titulo_del_lateral_no_sale_sin_una_fila_entera() {
    for nombre in [
        "biblioteca-llena",
        "biblioteca-ficha",
        "biblioteca-papelera",
        "descargas",
    ] {
        for alto in (520..=760).step_by(20) {
            let caso = format!("{nombre} a {alto}");
            let mut rt = escena(nombre, 1000.0);
            rt.set_viewport((1000.0, alto as f32), 1.0);
            asentar(&mut rt);
            let sitio = donde(&rt, "lateral-vivo");
            let corte = sitio[1] + sitio[3];
            let elementos = rt.elements();
            let suyos = |titulo: &ElementInfo| {
                let grupo = titulo.path.split("/lateral-vivo/").nth(1);
                let grupo = grupo.and_then(|p| p.split('/').next()).expect("su grupo");
                let raiz = format!("/lateral-vivo/{grupo}/");
                elementos
                    .iter()
                    .filter(|e| e.path.contains(&raiz) && e.role == "button")
                    .filter(|e| e.rect[1] > titulo.rect[1] + 8.0)
                    .map(|e| e.rect[1] + e.rect[3])
                    .fold(f32::INFINITY, f32::min)
            };
            for t in elementos.iter().filter(|e| {
                e.path.contains("/lateral-vivo/") && e.role == "heading" && a_la_vista(e)
            }) {
                if t.rect[1] + 1.0 < corte {
                    let fila = suyos(t);
                    assert!(
                        fila <= corte + 0.5,
                        "{caso}: {:?} sin su fila: {fila} y {corte}",
                        t.text
                    );
                }
            }
        }
    }
}

/// El primer grupo del lateral empieza con el mismo hueco que los demás, con la Biblioteca plegada y con algo
/// en curso o sin ello.
#[test]
fn los_grupos_del_lateral_llevan_todos_el_mismo_hueco() {
    for (nombre, primero) in [
        ("resultados", "Siguiendo"),
        ("buscar-con-descargas", "En curso"),
    ] {
        let rt = escena(nombre, 1120.0);
        let alto = |titulo: &str| {
            let elementos = rt.elements();
            let suyo = elementos
                .iter()
                .find(|e| e.path.contains("lateral-vivo") && e.text.as_deref() == Some(titulo));
            suyo.unwrap_or_else(|| panic!("{nombre}: falta «{titulo}»"))
                .rect[1]
        };
        let fin = |clave: &str| {
            let [_, y, _, h] = donde(&rt, clave);
            y + h
        };
        let de_arriba = alto(primero) - fin("seccion-Biblioteca");
        let de_recientes = donde(&rt, "cabecera-recientes")[1] - fin("seguir-a-alguien");
        assert!(
            (de_arriba - de_recientes).abs() <= 4.0,
            "{nombre}: {de_arriba} y {de_recientes}"
        );
    }
}

/// Se busca por lo que dice un ajuste, sin tildes, también lo técnico; y se vuelve a todos.
#[test]
fn un_ajuste_se_encuentra_escribiendo() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("ajustes", ancho);
        let buscar = |rt: &mut Runtime<State>, que: &str| {
            rt.state.selectores.filtro = rune::TextEdit::new(que);
            asentar(rt);
        };
        for (que, halla) in [
            ("vpn", "Descargar solo por"),
            ("CARATULAS", "Carátulas"),
            ("modo noche", "Apariencia"),
            ("velocidad", "Límite de subida"),
            ("notificaciones", "Avisar al terminar"),
            // Lo que la gente escribe y el ajuste no dice. «Bajar» se perdió al decir «descargar» en toda la app.
            ("bajar", "Límite de descarga"),
            ("bajada", "Límite de descarga"),
            ("oscuro", "Apariencia"),
            ("historial", "Guardar las búsquedas recientes"),
            ("bandeja", "Icono en la barra de menús"),
            ("calidad", "Cambiar por una copia mejor"),
            ("resolucion", "Cambiar por una copia mejor"),
            ("exportar", "Llevarte Undaload"),
            ("icloud", "Llevarte Undaload"),
            ("permisos", "Manejar otras apps"),
            ("espacio", "Tirar el comprimido después"),
        ] {
            buscar(&mut rt, que);
            assert!(se_lee(&rt, halla), "{que} a {ancho}: {:?}", textos(&rt));
            assert!(!se_lee(&rt, "Licencias"), "{que}: sale de más");
        }
        buscar(&mut rt, "cafetera");
        assert!(se_lee(&rt, "Ningún ajuste dice «cafetera»"));
        rt.click("ver-todos-los-ajustes");
        asentar(&mut rt);
        assert!(se_lee(&rt, "Licencias") && se_lee(&rt, "Densidad"));
        buscar(&mut rt, "vpn");
        rt.update(|_, tx| tx.focus("filtro-de-ajustes", true));
        asentar(&mut rt);
        rt.key(KeyEvent::from(Key::Escape));
        asentar(&mut rt);
        assert!(rt.state.selectores.filtro.text.is_empty());
        assert_eq!(rt.state.pantalla, Pantalla::Ajustes);
    }
}

#[test]
fn la_explicacion_larga_se_abre_y_se_recoge() {
    let mut rt = escena("ajustes", 1120.0);
    let larga = "En esas horas no se pasa de las dos velocidades";
    let visible = |rt: &Runtime<State>| se_lee(rt, "Para no estorbar a ciertas horas");
    assert!(visible(&rt) && !se_lee(&rt, larga));
    let alternar = |rt: &mut Runtime<State>| {
        rt.state.selectores.pedido = Some(Apartado::Descargas);
        seguir(rt);
        rt.click("explicar-Horario de descarga lenta");
        asentar(rt);
    };
    alternar(&mut rt);
    assert!(visible(&rt) && se_lee(&rt, larga));
    alternar(&mut rt);
    assert!(!se_lee(&rt, larga));
}

/// Los avisos que empiezan mal no esconden el motivo.
#[test]
fn lo_que_va_mal_se_lee_sin_desplegar() {
    let mut rt = escena("ajustes", 1120.0);
    let p = rt.state.puertos.as_mut().expect("hay puertos");
    p.bien = false;
    p.texto = "El router no contesta. Reinícialo y vuelve a probar.".into();
    asentar(&mut rt);
    assert!(se_lee(&rt, "El router no contesta"));
    rt.state.preferencias.vigilar = true;
    rt.state.sin_recoger = vec!["/tmp/roto.torrent".into()];
    asentar(&mut rt);
    assert!(se_lee(&rt, "«roto.torrent» no se ha podido añadir"));
}

/// Un bloque no lleva otro dentro, en ninguna de las pantallas que los usan.
#[test]
fn ningun_bloque_va_dentro_de_otro() {
    for nombre in [
        "ajustes",
        "ajustes-explicado",
        "ajustes-buscar",
        "detalle",
        "detalle-versiones",
        "juego-no-consta",
        "programa",
        "recurso-ficha",
        "descarga-detalle",
        "descarga-opiniones",
        "descarga-datos",
        "torrent-control",
        "modelo-chat",
        "modelo",
        "biblioteca-ficha",
        "biblioteca-ficha-grupo",
        "fuentes",
        "fuentes-sin-acceso",
        "canales",
    ] {
        for ancho in [1120.0, 390.0] {
            let rt = escena(nombre, ancho);
            let mut hay = 0;
            for e in rt.elements() {
                let cuantos = e
                    .path
                    .split('/')
                    .filter(|p| p.starts_with("bloque-") && *p != "bloque-biblioteca")
                    .count();
                assert!(cuantos < 2, "{nombre} a {ancho}: {}", e.path);
                hay += cuantos;
            }
            let suyos = ["ficha-datos", "permisos", "mas-datos"];
            let otros = rt
                .elements()
                .iter()
                .any(|e| suyos.contains(&e.key.as_deref().unwrap_or("")));
            assert!(hay > 0 || otros, "{nombre} a {ancho}: sin bloques");
        }
    }
}

/// Qué es, de dónde sale y las otras versiones, en ese orden y cada cosa en su sitio.
#[test]
fn la_ficha_responde_por_bloques() {
    for ancho in [1120.0, 390.0] {
        let rt = escena("detalle-versiones", ancho);
        let de = |clave: &str| donde(&rt, clave);
        let (que, origen, otras) = (
            de("bloque-Qué es"),
            de("bloque-De dónde sale"),
            de("bloque-Otras versiones"),
        );
        assert!(que[1] + que[3] + 12.0 <= origen[1], "{que:?} {origen:?}");
        assert!(origen[1] + origen[3] + 12.0 <= otras[1]);
        let en = |texto: &str| {
            let elementos = rt.elements();
            let e = elementos
                .iter()
                .find(|e| e.text.as_deref() == Some(texto) && e.path.contains("detalle/"));
            e.unwrap_or_else(|| panic!("falta «{texto}»")).path.clone()
        };
        assert!(en("Nombre original").contains("bloque-Qué es"));
        assert!(en("Licencia").contains("bloque-De dónde sale"));
    }
}

/// Las cifras de cada versión caen en la misma vertical: se comparan sin leerlas.
#[test]
fn las_versiones_se_comparan_por_columnas() {
    for ancho in [1120.0, 390.0] {
        let rt = escena("detalle-versiones", ancho);
        let finales: Vec<f32> = rt
            .elements()
            .iter()
            .filter(|e| e.path.contains("bloque-Otras versiones"))
            .filter(|e| {
                let t = e.text.as_deref().unwrap_or_default();
                t == "Tamaño" || t.ends_with("GB")
            })
            .map(|e| e.rect[0] + e.rect[2])
            .collect();
        assert_eq!(finales.len(), 4, "{ancho}: {finales:?}");
        assert!(
            finales.windows(2).all(|p| (p[0] - p[1]).abs() <= 0.5),
            "{ancho}: {finales:?}"
        );
        assert!(boton_con(&rt, "96 lo comparten") && !boton_con(&rt, "La que estás mirando"));
    }
}

/// En la ventana más estrecha se lee el nombre de cada ajuste, y su interruptor no se le va debajo.
#[test]
fn en_estrecho_cada_ajuste_se_lee_y_lleva_su_mando_al_lado() {
    let rt = escena("ajustes-explicado", 390.0);
    let elementos = rt.elements();
    let cortados: Vec<_> = elementos
        .iter()
        .filter(|e| e.path.contains("/ajuste-") && e.text_cut)
        .filter_map(|e| e.text.clone())
        .collect();
    assert!(cortados.is_empty(), "{cortados:?}");
    let mandos = elementos.iter().filter(|e| {
        let clave = e.key.as_deref().unwrap_or_default();
        clave.starts_with("interruptor-") && !e.path.contains("Usar eD2k")
    });
    for e in mandos {
        assert!(e.rect[0] > 250.0, "{:?} en {:?}", e.key, e.rect);
    }
}

/// Se escribe, se manda y se sigue escribiendo: el cursor no se va del campo ni al mandar, con la tecla o con el
/// botón, ni al llegar la respuesta, sea la que sea.
#[test]
fn al_hablar_con_el_asistente_el_cursor_se_queda_en_el_campo() {
    use crate::runtime::{Evento, aplicar};
    use undaload_brain::assistant::{Decision, plan};
    let respuestas = [
        Decision::SinEntender,
        Decision::Reply("Hola.".into()),
        Decision::Search(plan("one punch man")),
        Decision::Pregunta {
            texto: "¿Cuál?".into(),
            opciones: vec!["Una".into()],
        },
    ];
    for con_boton in [false, true] {
        for respuesta in &respuestas {
            let mut rt = escena("asistente", 1120.0);
            rt.update(|s, tx| {
                s.modelo = crate::modelo::Modelo::Listo;
                s.borrador = rune::TextEdit::new("hola");
                tx.focus("borrador", false);
            });
            asentar(&mut rt);
            if con_boton {
                rt.click("enviar");
            } else {
                rt.key(KeyEvent::from(Key::Enter));
            }
            asentar(&mut rt);
            let en = |rt: &Runtime<State>| {
                let foco = rt.elements().into_iter().find(|e| e.focused);
                foco.map(|e| e.path).unwrap_or_default()
            };
            assert!(rt.state.borrador.text.is_empty(), "no se ha mandado");
            let al_mandar = en(&rt);
            assert!(
                al_mandar.contains("borrador"),
                "botón {con_boton}: «{al_mandar}»"
            );
            let respuesta = respuesta.clone();
            rt.update(move |s, _| aplicar(s, Evento::Asistente(Ok(respuesta))));
            asentar(&mut rt);
            let al_llegar = en(&rt);
            assert!(
                al_llegar.contains("borrador"),
                "botón {con_boton}: «{al_llegar}»"
            );
        }
    }
}

/// Nunca «no he entendido» a secas: hay algo que pulsar, y lo hace la app.
#[test]
fn si_no_se_sabe_que_pide_hay_respuestas_y_todas_hacen_algo() {
    for (n, opcion) in crate::runtime::SIN_ENTENDER.into_iter().enumerate() {
        let mut rt = escena("asistente-no-entiende", 1120.0);
        assert!(se_lee(&rt, opcion), "{opcion}");
        let (antes, mensajes) = (rt.state.pantalla, rt.state.mensajes.len());
        let i = mensajes - 1;
        rt.click(&format!("opcion-{i}-{n}"));
        asentar(&mut rt);
        let hace = rt.state.pantalla != antes || rt.state.mensajes.len() > mensajes;
        assert!(hace && !rt.state.pensando, "{opcion}");
    }
}

/// Un vídeo del que no se sabe el tamaño ni la fecha, en la conversación: ni una raya suelta.
#[test]
fn en_la_conversacion_lo_que_no_se_sabe_no_se_ensena() {
    let mut rt = escena("asistente", 1120.0);
    rt.update(|s, _| {
        for i in 0..s.mensajes.len() {
            if let Some(m) = s.mensajes.get_mut(i) {
                for r in &mut m.resultados {
                    r.hit.size = None;
                    r.hit.added = None;
                }
            }
        }
    });
    asentar(&mut rt);
    let hay = rt.state.mensajes.iter().any(|m| !m.resultados.is_empty());
    assert!(hay, "la escena no trae resultados");
    let rayas = rt
        .elements()
        .into_iter()
        .filter(|e| e.text.as_deref() == Some("—"));
    assert_eq!(rayas.count(), 0);
}

/// Lo que macOS pide reducir se respeta de serie, y en Ajustes manda la persona.
#[test]
fn los_efectos_hacen_caso_al_mac_o_a_la_persona() {
    use crate::apariencia::Efectos;
    for (efectos, el_mac, reduce) in [
        (Efectos::ComoElMac, true, true),
        (Efectos::ComoElMac, false, false),
        (Efectos::Siempre, true, false),
        (Efectos::Nunca, false, true),
    ] {
        assert_eq!(efectos.reduce(el_mac), reduce, "{efectos:?}");
    }
    let mut rt = escena("ajustes", 1120.0);
    rt.set_viewport((1120.0, 1500.0), 1.0);
    asentar(&mut rt);
    assert!(!rt.state.oceano.quieto.get());
    rt.update(|s, _| s.apariencia.efectos = Efectos::Nunca);
    asentar(&mut rt);
    assert!(rt.state.oceano.quieto.get(), "el mar se para");
    let mut s = State::default();
    s.preferencias.efectos = Efectos::Siempre.id().to_owned();
    assert_eq!(
        crate::apariencia::Apariencia::de(&s.preferencias, &s.mis_temas).efectos,
        Efectos::Siempre
    );
}

/// De un golpe largo de rueda, el índice dice el apartado que se lee y no el de antes; y al subir, igual.
#[test]
fn el_indice_sigue_a_un_salto_de_la_rueda() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("ajustes", ancho);
        // El último cuya cabecera ya ha pasado, que es lo que se está leyendo.
        let se_lee = |rt: &Runtime<State>| {
            let [_, arriba, _, alto] = donde(rt, "ajustes");
            let raya = arriba + alto - ALTO * 0.55;
            let elementos = rt.elements();
            let paso = |a: &Apartado| {
                let suya = elementos
                    .iter()
                    .find(|e| e.key.as_deref() == Some(&*a.clave()));
                suya.is_some_and(|e| e.rect[1] < raya)
            };
            Apartado::TODOS.into_iter().rfind(paso)
        };
        for salto in [-2_500.0, -100_000.0, 1_800.0, 100_000.0] {
            rt.wheel(ancho * 0.6, 500.0, salto);
            asentar(&mut rt);
            let puesto = rt.state.selectores.apartado;
            assert_eq!(Some(puesto), se_lee(&rt), "a {ancho}, tras {salto}");
        }
    }
}

/// La fila de un apunte llevaba dentro el botón de quitarlo: con el teclado no se llegaba a él. Van aparte, y se ven donde
/// siempre.
#[test]
fn quitar_un_apunte_es_un_boton_aparte_de_su_fila() {
    for (nombre, fila, quitar) in [
        ("libro-apuntes", "sub-0", "quitar-sub-0"),
        ("lectura-pdf-marcas", "marca-0", "quitar-marca-0"),
    ] {
        for ancho in [1120.0, 390.0] {
            let mut rt = escena(nombre, ancho);
            let suyos: Vec<String> = rt
                .elements()
                .iter()
                .filter(|e| e.role == "button" && e.path.contains("/fila-"))
                .map(|e| e.path.to_string())
                .collect();
            assert!(suyos.len() >= 2, "{nombre} a {ancho}: {suyos:?}");
            for b in &suyos {
                let dentro = suyos.iter().any(|o| {
                    b.strip_prefix(o.as_str())
                        .is_some_and(|r| r.starts_with('/'))
                });
                assert!(!dentro, "{nombre} a {ancho}: {b}");
            }
            let (f, q) = (donde(&rt, fila), donde(&rt, quitar));
            let sitio = [f[0] + f[2] - q[0] - q[2], q[1] - f[1], q[2], q[3]];
            for (es, era) in sitio.into_iter().zip([8.0, 9.0, 28.0, 28.0]) {
                assert!((es - era).abs() < 0.6, "{nombre} a {ancho}: {f:?} {q:?}");
            }
            let quedan = |rt: &Runtime<State>| {
                let empieza = quitar.trim_end_matches('0');
                rt.elements()
                    .iter()
                    .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with(empieza)))
                    .count()
            };
            let antes = quedan(&rt);
            rt.click(quitar);
            asentar(&mut rt);
            assert_eq!(quedan(&rt) + 1, antes, "{nombre} a {ancho}");
        }
    }
}
