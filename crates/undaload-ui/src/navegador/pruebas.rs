//! El navegador sin WebKit: sus escenas, en los dos anchos, y lo que hacen sus pestañas.

use std::collections::BTreeMap;

use rune::{A11yAuditOptions, Env, Key, KeyEvent, Runtime, Tx};
use serde_json::Value;
use undaload_navega::dicho::{Aviso, Corte, Entra, Orden, PlataformaWeb, Por, Tor};
use undaload_navega::motor::{Fallo, Pregunta};

use super::escenas::{ESCENAS, Escena};
use super::estado::{Nav, Panel};
use super::router::Fase;

const ANCHOS: [(f32, f32); 2] = [(1120.0, 740.0), (390.0, 780.0)];

fn montar((_, escena): &Escena, ancho: (f32, f32), oscuro: bool) -> Runtime<Nav> {
    let mut rt = super::app_del_visor().headless_runtime(ancho, Env::new(oscuro, 1.0));
    escena(&mut rt.state);
    for i in 0..4 {
        rt.frame(f64::from(i) * 0.05);
    }
    rt
}

/// En cada escena: todo lo que se pulsa tiene nombre, no hay dos iguales, se ve con contraste y nada se sale de
/// la ventana.
#[test]
fn las_escenas_se_oyen_se_leen_y_caben() {
    const CONTROLES: [&str; 8] = [
        "button",
        "link",
        "checkbox",
        "switch",
        "textbox",
        "textinput",
        "tab",
        "option",
    ];
    let mut fallos = Vec::new();
    for escena in ESCENAS {
        for ancho in ANCHOS {
            for oscuro in [true, false] {
                let rt = montar(escena, ancho, oscuro);
                let donde = format!("{} a {:.0}, oscuro {oscuro}", escena.0, ancho.0);
                for aviso in rt.a11y_audit_with(&A11yAuditOptions::new().min_target_size(16.0)) {
                    fallos.push(format!(
                        "{donde}: {:?} {} {:?} {}",
                        aviso.rule, aviso.role, aviso.key, aviso.detail
                    ));
                }
                let arbol: Vec<Value> = serde_json::from_str(&rt.a11y_json()).expect("árbol");
                let mut vistos: BTreeMap<(String, String), usize> = BTreeMap::new();
                for e in &arbol {
                    let de = |clave: &str| e[clave].as_str().unwrap_or_default().to_owned();
                    let (tipo, nombre) = (de("k"), de("t"));
                    if !CONTROLES.contains(&tipo.as_str()) {
                        continue;
                    }
                    if nombre.trim().is_empty() {
                        fallos.push(format!("{donde}: {tipo} sin nombre en {}", de("p")));
                    }
                    *vistos.entry((tipo, nombre)).or_default() += 1;
                }
                // Dos pestañas pueden ser de la misma página; dos botones, no.
                for ((tipo, nombre), cuantos) in vistos {
                    if cuantos > 1 && tipo != "tab" && !escena.0.contains("muchas") {
                        fallos.push(format!("{donde}: {cuantos} {tipo} «{nombre}»"));
                    }
                }
                for e in rt.elements() {
                    let [x, _, w, _] = e.rect;
                    let en_la_tira = e.key.as_deref().is_some_and(|k| {
                        k.starts_with("pestana-")
                            || k.starts_with("ir-a-")
                            || k.starts_with("cerrar-")
                    });
                    if e.focusable && w > 0.0 && !en_la_tira && (x < -0.5 || x + w > ancho.0 + 0.5)
                    {
                        fallos.push(format!("{donde}: se sale {:?} {:?}", e.key, e.rect));
                    }
                }
            }
        }
    }
    assert!(fallos.is_empty(), "{fallos:#?}");
}

/// Con el tabulador se llega a todo lo que se pulsa, en todas las escenas.
#[test]
fn todo_se_alcanza_con_el_teclado() {
    use rune::rune_a11y::{Action, Role};
    let mut fallos = Vec::new();
    for escena in ESCENAS {
        for ancho in ANCHOS {
            let mut rt = montar(escena, ancho, true);
            let pulsables = |rt: &Runtime<Nav>| -> BTreeMap<u64, String> {
                rt.accessibility_tree()
                    .nodes
                    .iter()
                    .filter(|(_, n)| {
                        n.supports_action(Action::Click)
                            && !n.is_disabled()
                            // Las propuestas se recorren con las flechas, sin salir de la barra.
                            && n.role() != Role::ListBoxOption
                    })
                    .map(|(id, n)| (id.0, n.label().unwrap_or_default().to_owned()))
                    .collect()
            };
            let mut faltan = pulsables(&rt);
            for i in 0..160 {
                rt.key(KeyEvent::from(Key::Tab));
                rt.frame(1.0 + f64::from(i) * 0.02);
                let foco = rt.accessibility_tree().focus.0;
                faltan.remove(&foco);
                if faltan.is_empty() {
                    break;
                }
            }
            // Al entrar en la barra cambia lo que lleva dentro: cuenta lo que siga ahí.
            let quedan = pulsables(&rt);
            for (_, nombre) in faltan.into_iter().filter(|(id, _)| quedan.contains_key(id)) {
                fallos.push(format!("{} a {:.0}: «{nombre}»", escena.0, ancho.0));
            }
        }
    }
    assert!(fallos.is_empty(), "{fallos:#?}");
}

/// Un botón lleno por pantalla, como en el resto de la app.
#[test]
fn hay_un_boton_lleno_como_mucho() {
    let mut fallos = Vec::new();
    for escena in ESCENAS {
        for ancho in ANCHOS {
            let rt = montar(escena, ancho, true);
            let n = &rt.state;
            let v = &n.ventanas[0];
            let hay = v.actual().map_or(0, super::estado::Pestana::cuantas) > 0;
            let arriba = usize::from(hay && v.panel != Some(Panel::Bajar));
            let abajo = rt
                .elements()
                .iter()
                .filter(|e| {
                    matches!(
                        e.key.as_deref(),
                        Some("probar-otra-vez" | "recargar-caida" | "bajar-todo")
                    ) && e.rect[2] > 0.0
                })
                .count();
            if arriba + abajo > 1 {
                fallos.push(format!("{} a {:.0}", escena.0, ancho.0));
            }
        }
    }
    assert!(fallos.is_empty(), "{fallos:#?}");
}

/// El candado, solo si la página ha llegado cifrada: con un fallo delante no se promete, ni a la vista ni al oído.
#[test]
fn el_candado_no_promete_lo_que_no_hay() {
    let dichos = [
        ("pagina", "Cifrada. ", ""),
        ("sin-cifrar", "Sin cifrar. ", "Sin cifrar"),
        ("no-cifrada", "Sin cifrar. ", "Sin cifrar"),
        ("certificado", "Sin comprobar. ", "Sin comprobar"),
        ("no-contesta", "", ""),
    ];
    for (cual, oido, escrito) in dichos {
        let escena = ESCENAS.iter().find(|e| e.0 == cual).expect("está");
        for ancho in ANCHOS {
            let mut rt = montar(escena, ancho, true);
            let elementos = rt.elements();
            let de_la_capsula = |clave: &str| {
                let suyo = elementos.iter().find(|e| e.key.as_deref() == Some(clave));
                suyo.expect("está").clone()
            };
            let boton = de_la_capsula("sitio");
            let nombre = boton.label.unwrap_or_default();
            assert!(
                nombre.starts_with(&format!("{oido}Vas por")),
                "{cual}: {nombre}"
            );
            let puesto: String = elementos
                .iter()
                .filter(|e| e.path.contains("/sitio/"))
                .filter_map(|e| e.text.clone())
                .filter(|t| t.starts_with("Sin "))
                .collect();
            assert_eq!(puesto, escrito, "{cual}");
            // Lo mismo en lo que se abre al pulsarlo.
            rt.update(|n, _| n.ventanas[0].panel = Some(Panel::Sitio));
            rt.frame(1.0);
            rt.frame(1.1);
            let promete = rt.elements().iter().any(|e| {
                let t = e.text.as_deref().unwrap_or_default();
                t.contains("va cifrada") || t.contains("llega cifrada")
            });
            assert_eq!(promete, cual == "pagina", "{cual} a {:.0}", ancho.0);
        }
    }
}

/// En la guía del router, a la derecha del todo está lo que hace avanzar, y a lo que pregunta se le puede decir que no.
#[test]
fn a_la_guia_del_router_se_le_puede_decir_que_no() {
    for (cual, avanza, otro) in [
        ("router-regla", "router-guardar", "router-no"),
        ("router-pregunta", "router-rellenar", "router-no"),
        ("router-sin-guardar", "router-seguir", "router-puestas"),
        ("router-perdida", "router-puestas", "router-seguir"),
        ("router-ocupado", "router-otro-puerto", "router-seguir"),
        ("router-sigues-tu", "router-puestas", "router-seguir"),
    ] {
        let escena = ESCENAS.iter().find(|e| e.0 == cual).expect("está");
        let rt = montar(escena, ANCHOS[0], true);
        let hasta = |clave: &str| {
            let elementos = rt.elements();
            let suyo = elementos.iter().find(|e| e.key.as_deref() == Some(clave));
            suyo.map(|e| e.rect[0] + e.rect[2]).expect("está")
        };
        assert!(hasta(avanza) > hasta(otro), "{cual}");
    }
    let escena = ESCENAS
        .iter()
        .find(|e| e.0 == "router-regla")
        .expect("está");
    let mut n = vacio();
    (escena.1)(&mut n);
    n.router_no();
    let guia = |n: &Nav| n.ventanas[0].guia.clone().expect("sigue");
    assert_eq!(guia(&n).fase, Fase::SiguesTu);
    assert!(!guia(&n).sola && n.ventanas[0].pestanas[0].senalado.is_none());
    // Que no a esta no es que no a todo: mira otra vez en cuanto se le pide.
    n.router_seguir();
    assert_eq!(guia(&n).fase, Fase::Abriendo);
}

/// El puerto lo tiene otro Mac de la casa: Undaload cambia el suyo y la guía sigue con el nuevo, sin tocar la regla del otro.
#[test]
fn si_el_puerto_es_de_otro_la_guia_sigue_con_uno_nuevo() {
    let escena = ESCENAS.iter().find(|e| e.0 == "router-ocupado");
    let mut n = vacio();
    (escena.expect("está").1)(&mut n);
    let guia = |n: &Nav| n.ventanas[0].guia.clone().expect("sigue");
    let Fase::Ocupado(viejo) = guia(&n).fase else {
        panic!("no está ocupado");
    };
    n.router_otro_puerto();
    assert_eq!(guia(&n).fase, Fase::Cambiando(viejo));
    // Pulsarlo dos veces no cambia dos veces.
    n.router_otro_puerto();
    assert_eq!(guia(&n).fase, Fase::Cambiando(viejo));
    let nuevo = undaload_navega::router::Puerto {
        puerto: 23_456,
        ..viejo
    };
    n.del_router(Orden::RouterPuertos(Ok(vec![nuevo])));
    assert_eq!(guia(&n).encargo.puertos, [nuevo]);
    assert_eq!(guia(&n).fase, Fase::Abriendo);
    n.del_router(Orden::RouterPuertos(Err("No hay ninguno libre".to_owned())));
    assert!(matches!(guia(&n).fase, Fase::Fin { bien: false, .. }));
}

/// Al llegar una página sale «Bajar», y la dirección no se corre para hacerle sitio.
#[test]
fn la_direccion_no_se_mueve_al_salir_bajar() {
    let sitio = |cual: &str| {
        let escena = ESCENAS.iter().find(|e| e.0 == cual).expect("está");
        let rt = montar(escena, ANCHOS[0], true);
        let elementos = rt.elements();
        let suya = elementos
            .iter()
            .find(|e| e.key.as_deref() == Some("capsula"));
        suya.expect("está").rect
    };
    for cual in ["inicio", "no-contesta", "bajar-nada", "muchas"] {
        assert_eq!(sitio(cual), sitio("pagina"), "{cual}");
    }
}

/// Lo marcado va en tarjetas enteras de 16:9 que caben en su fila, con el panel abierto o sin él.
#[test]
fn lo_marcado_va_en_tarjetas_que_caben() {
    let escena = ESCENAS.iter().find(|e| e.0 == "inicio").expect("está");
    for ancho in [(1120.0, 740.0), (760.0, 700.0), (390.0, 780.0)] {
        for panel in [None, Some(Panel::Ajustes)] {
            // En estrecho el panel ocupa el sitio de la página.
            if panel.is_some() && ancho.0 < 700.0 {
                continue;
            }
            let mut rt = montar(escena, ancho, true);
            rt.update(|n, _| n.ventanas[0].panel = panel);
            rt.frame(1.0);
            rt.frame(1.1);
            let elementos = rt.elements();
            let de = |clave: &str| {
                let suyo = elementos.iter().find(|e| e.key.as_deref() == Some(clave));
                suyo.expect("está").rect
            };
            let pagina = de("pagina");
            let [una, otra] = [de("inicio-m-0"), de("inicio-m-1")];
            assert_eq!(una[1], otra[1], "dos por fila al menos, a {:.0}", ancho.0);
            for clave in ["inicio-m-0", "inicio-m-1", "inicio-m-2", "inicio-v-0"] {
                let [x, _, w, _] = de(clave);
                let dentro = x >= pagina[0] && x + w <= pagina[0] + pagina[2];
                assert!(dentro, "{clave} a {:.0}, {panel:?}", ancho.0);
            }
        }
    }
}

/// Cada cosa se dice una vez y con su nombre: el filtro, en su interruptor; unos subtítulos no son «Archivo».
#[test]
fn los_paneles_no_se_repiten_y_llaman_a_las_cosas_por_su_nombre() {
    let hay = |cual: &str, que: &str| {
        let escena = ESCENAS.iter().find(|e| e.0 == cual).expect("está");
        let rt = montar(escena, ANCHOS[0], true);
        rt.elements().iter().any(|e| e.text.as_deref() == Some(que))
    };
    assert!(hay("esta-web", "Quitar anuncios y rastreo"));
    assert!(!hay("esta-web", "Anuncios y rastreo fuera"));
    assert!(hay("ajustes", "Anuncios y rastreo fuera"));
    assert!(hay("bajar", "Subtítulos") && !hay("bajar", "Archivo"));
}

fn vacio() -> Nav {
    Nav::default()
}

#[test]
fn las_pestanas_se_abren_se_recorren_y_vuelven() {
    let mut n = vacio();
    let mut tx = Tx::default();
    n.ir(None, "a.example");
    n.otra_pestana(None, Some("https://b.example/".to_owned()));
    n.otra_pestana(None, Some("https://c.example/".to_owned()));
    let urls = |n: &Nav| -> Vec<String> {
        n.ventanas[0]
            .pestanas
            .iter()
            .map(|p| p.url().to_owned())
            .collect()
    };
    assert_eq!(
        urls(&n),
        [
            "https://a.example/",
            "https://b.example/",
            "https://c.example/"
        ]
    );
    assert_eq!(n.ventanas[0].elegida, 2);
    n.correr(None, 1);
    assert_eq!(n.ventanas[0].elegida, 0);
    n.correr(None, -1);
    assert_eq!(n.ventanas[0].elegida, 2);
    let id = n.ventanas[0].pestanas[1].id;
    n.cerrar(None, id, &mut tx);
    assert_eq!(
        n.ventanas[0].actual().expect("hay").url(),
        "https://c.example/"
    );
    n.volver_a_abrir(None);
    assert_eq!(
        n.ventanas[0].actual().expect("hay").url(),
        "https://b.example/"
    );
}

#[test]
fn la_barra_ensena_el_sitio_y_al_entrar_la_direccion_entera() {
    let mut n = vacio();
    n.ir(None, "https://www.archive.org/details/x?y=1");
    assert_eq!(n.ventanas[0].barra.text, "archive.org");
    n.empezar_a_escribir(None);
    assert_eq!(
        n.ventanas[0].barra.text,
        "https://www.archive.org/details/x?y=1"
    );
    assert_eq!(
        n.ventanas[0].barra.selected(),
        "https://www.archive.org/details/x?y=1"
    );
    n.dejar_de_escribir(None);
    assert_eq!(n.ventanas[0].barra.text, "archive.org");
}

#[test]
fn escape_quita_lo_de_encima_de_uno_en_uno() {
    let mut n = vacio();
    let mut tx = Tx::default();
    let mut escape = |n: &mut Nav| super::mandos::tecla(n, &KeyEvent::from(Key::Escape), &mut tx);
    n.ir(None, "a.example");
    n.ventanas[0].alternar(Panel::Sitio);
    n.abrir_busca(None);
    n.ventanas[0].pestanas[0].asistida = true;
    assert!(escape(&mut n) && !n.ventanas[0].pestanas[0].asistida);
    assert!(escape(&mut n) && n.ventanas[0].busca.is_none());
    assert!(escape(&mut n) && n.ventanas[0].panel.is_none());
    // Sin nada encima, la tecla es de la página.
    assert!(!escape(&mut n));
}

/// Una ventana privada y la búsqueda privada no dejan nada que guardar.
#[test]
fn al_cerrar_solo_se_recuerdan_las_corrientes() {
    let mut n = vacio();
    n.ir(None, "a.example");
    n.otra_ventana(true, Some("https://secreta.example/".to_owned()));
    let privada = n.ventanas[1].clave.clone();
    assert!(n.ventanas[1].privada.is_some());
    assert!(!n.al_cerrar(Some(&privada)));
    assert!(n.libro.ultimas.is_empty());
    assert!(n.al_cerrar(None), "era la última");
    assert_eq!(n.libro.ultimas, ["https://a.example/"]);
}

#[test]
fn quitar_el_filtro_vale_solo_para_esa_web() {
    let mut n = vacio();
    n.ir(None, "https://www.a.example/x");
    n.alternar_filtro(None);
    assert!(n.libro.sin_filtro.contains("a.example"));
    n.alternar_filtro(None);
    assert!(n.libro.sin_filtro.is_empty());
}

/// Por Tor no se ofrece entrar sin cifrar: quien lleva la salida lo leería todo.
#[test]
fn por_tor_no_se_ofrece_entrar_sin_cifrar() {
    let escena = ESCENAS
        .iter()
        .find(|(n, _)| *n == "no-cifrada")
        .expect("está");
    let mut rt = montar(escena, ANCHOS[0], true);
    let ofrece = |rt: &Runtime<Nav>| {
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("entrar-sin-cifrar"))
    };
    assert!(ofrece(&rt));
    let mut otra = super::app_del_visor().headless_runtime(ANCHOS[0], Env::new(true, 1.0));
    (escena.1)(&mut otra.state);
    otra.state.por = Por::Tor;
    otra.frame(0.0);
    otra.frame(0.05);
    assert!(!ofrece(&otra));
    rt.frame(1.0);
}

/// Al irse, se acuerda de lo que estaba abierto en la ventana corriente, haya las que haya.
#[test]
fn al_irse_del_todo_se_acuerda_de_lo_abierto() {
    let mut n = vacio();
    n.ir(None, "a.example");
    n.otra_ventana(true, Some("https://secreta.example/".to_owned()));
    n.despedirse();
    assert!(n.ventanas.is_empty());
    assert_eq!(n.libro.ultimas, ["https://a.example/"]);
}

/// Se escribe en otro hilo, y al irse está escrito lo último.
#[test]
fn lo_que_se_recuerda_se_escribe_aparte_y_entero() {
    let carpeta = std::env::temp_dir().join(format!("undaload-aparte-{}", std::process::id()));
    std::fs::create_dir_all(&carpeta).expect("carpeta");
    let mut n = vacio();
    n.guardar_en(&carpeta);
    for i in 0..200 {
        n.libro.visitar(&format!("https://a.example/{i}"), "Una", i);
        n.guardar();
    }
    assert!(n.esperar_a_escribir(std::time::Duration::from_secs(20)));
    let escrito = super::libro::Libro::leer(&carpeta);
    assert_eq!(escrito, n.libro);
    std::fs::remove_dir_all(&carpeta).expect("limpia");
}

/// Cerrar no espera al disco. Lo que falte acaba detrás; y si no acaba, se sale igual y en el disco sigue lo que había.
#[test]
fn con_el_disco_atascado_se_cierra_igual_y_no_se_pierde_lo_guardado() {
    use rune::{QuitCleanupStatus, QuitReason};
    use std::time::{Duration, Instant};
    let carpeta = std::env::temp_dir().join(format!("undaload-atasco-{}", std::process::id()));
    std::fs::create_dir_all(&carpeta).expect("carpeta");
    for contesta in [true, false] {
        let mut rt = super::app(vacio).headless_runtime((900.0, 600.0), rune::Env::default());
        rt.state.guardar_en(&carpeta);
        rt.state.libro.visitar("https://a.example/", "Antes", 1);
        rt.state.guardar();
        assert!(rt.state.esperar_a_escribir(Duration::from_secs(20)));
        let bueno = rt.state.libro.clone();

        let suelta = rt.state.atascar_el_disco();
        rt.state.libro.visitar("https://b.example/", "Lo último", 2);
        let ultimo = rt.state.libro.clone();
        let empieza = Instant::now();
        rt.request_quit(QuitReason::User);
        assert!(
            empieza.elapsed() < Duration::from_secs(2),
            "la ventana espera al disco"
        );
        assert_eq!(rt.quit_cleanup_status(), QuitCleanupStatus::Waiting);
        assert_eq!(super::libro::Libro::leer(&carpeta), bueno);
        if contesta {
            suelta.send(()).expect("sigue ahí");
            while rt.quit_cleanup_status() == QuitCleanupStatus::Waiting {
                assert!(empieza.elapsed() < Duration::from_secs(20), "no acaba");
                std::thread::sleep(Duration::from_millis(5));
                rt.frame(0.001);
            }
            assert_eq!(rt.quit_cleanup_status(), QuitCleanupStatus::Completed);
            assert_eq!(super::libro::Libro::leer(&carpeta), ultimo);
        } else {
            for _ in 0..120 {
                rt.frame(0.1);
            }
            assert_eq!(rt.quit_cleanup_status(), QuitCleanupStatus::TimedOut);
            assert_eq!(super::libro::Libro::leer(&carpeta), bueno);
            // En cuanto el disco responde se acaba de escribir: hasta entonces la carpeta no se puede borrar.
            drop(suelta);
            let responde = Instant::now();
            while super::libro::Libro::leer(&carpeta) != ultimo {
                assert!(responde.elapsed() < Duration::from_secs(20), "no acaba");
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }
    std::fs::remove_dir_all(&carpeta).expect("limpia");
}

fn ordenar(n: &mut Nav, que: Orden) {
    n.orden(que);
}

/// Lo que se abre desde una ficha no se apunta, ni al llegar ni al cerrar; lo que abre la persona, sí.
#[test]
fn lo_que_se_mira_desde_una_ficha_no_deja_rastro() {
    let mut n = vacio();
    n.ir(None, "a.example");
    ordenar(
        &mut n,
        Orden::AbrirCon("https://ficha.example/".to_owned(), Entra::SinRastro),
    );
    let entra = |n: &Nav| n.ventanas[0].actual().map(|p| p.entra);
    assert_eq!(entra(&n), Some(Entra::SinRastro));
    // Al volver a abrirla sigue igual.
    let id = n.ventanas[0].actual().expect("la ficha").id;
    n.cerrar(None, id, &mut Tx::default());
    n.volver_a_abrir(None);
    assert_eq!(entra(&n), Some(Entra::SinRastro));
    n.despedirse();
    assert_eq!(n.libro.ultimas, ["https://a.example/"]);
}

/// La sesión de una plataforma es para sus páginas, y por Tor para ninguna.
#[test]
fn la_sesion_de_una_plataforma_no_sale_de_ella_ni_va_por_tor() {
    const FICHA: &str = "https://civitai.com/models/1";
    let suya = Entra::Con(PlataformaWeb::Civitai);
    let abre = |por: Por, url: &str| {
        let mut n = vacio();
        n.por = por;
        ordenar(&mut n, Orden::AbrirCon(url.to_owned(), suya));
        n
    };
    let entra = |n: &Nav| n.ventanas[0].actual().map(|p| p.entra);
    assert_eq!(entra(&abre(Por::Normal, FICHA)), Some(suya));
    assert_eq!(
        entra(&abre(Por::Normal, "https://civitai.com.example/")),
        Some(Entra::SinRastro)
    );
    assert_eq!(entra(&abre(Por::Tor, FICHA)), Some(Entra::SinRastro));
    // Al encender la búsqueda privada con ella abierta, se vuelve a abrir sin la sesión.
    let mut n = abre(Por::Normal, FICHA);
    ordenar(&mut n, Orden::Por(Por::Tor));
    assert_eq!(entra(&n), Some(Entra::SinRastro));
    assert_eq!(n.ventanas[0].actual().map(|p| p.url()), Some(FICHA));
}

/// De un sitio largo se lee el final, que es de quién es: «banco.example.org.mmmm….example.org» no pasa por el banco. Las
/// letras anchas ocupan el doble que las de media.
#[test]
fn de_un_sitio_largo_se_ve_el_final_dentro_de_la_capsula() {
    use crate::apariencia::Letra;
    let escena = ESCENAS.iter().find(|e| e.0 == "sitio-largo").expect("hay");
    let mut letras = std::collections::BTreeSet::new();
    for ancho in ANCHOS {
        for letra in [Letra::default(), Letra::MuyGrande] {
            let mut rt = montar(escena, ancho, true);
            rt.update(|n, _| n.aspecto.letra = letra);
            for i in 0..4 {
                rt.frame(1.0 + f64::from(i) * 0.05);
            }
            let donde = format!("a {:.0}, letra {letra:?}", ancho.0);
            let en_el_campo = |rt: &Runtime<Nav>| {
                let todos = rt.elements().into_iter();
                let suyos: Vec<_> = todos.filter(|e| e.path.contains("/direccion/")).collect();
                let dicho = suyos.iter().find(|e| {
                    let t = e.text.as_deref().unwrap_or_default();
                    t.contains("example.org")
                });
                dicho.expect("el sitio").clone()
            };
            let dicho = en_el_campo(&rt);
            let texto = dicho.text.as_deref().unwrap_or_default();
            assert!(
                texto.starts_with('…') && texto.ends_with(".example.org"),
                "{donde}: {texto}"
            );
            assert!(!texto.contains("banco"), "{donde}: {texto}");
            // El campo recorta por detrás: lo que se le da tiene que caber, medido con su letra.
            let vista = crate::theme::Vista {
                opaca: false,
                contraste: false,
            };
            let aspecto = rt.state.aspecto.aspecto(true, true);
            let [suyo, _] = crate::theme::juegos(true, vista, aspecto);
            let ocupa = rune::text::measure(texto, &[], suyo.k.ty.ui_compact, None).0;
            letras.insert((suyo.k.ty.ui_compact.size * 10.0) as u32);
            assert!(
                ocupa <= dicho.rect[2],
                "{donde}: {ocupa} en {:?}",
                dicho.rect
            );
            // Y no sobra medio campo.
            assert!(
                ocupa > dicho.rect[2] * 0.5,
                "{donde}: {ocupa} en {:?}",
                dicho.rect
            );
            // Y se sigue entrando en ella, con la dirección entera.
            rt.click("input");
            rt.frame(2.0);
            rt.frame(2.1);
            assert!(
                rt.state.ventanas[0].barra.text.starts_with("https://"),
                "{donde}"
            );
        }
    }
    assert_eq!(letras.len(), 2, "la letra grande es más grande");
}

/// Lo que pide abrir el asistente pasa por lo mismo que lo que se escribe en la barra, haya o no una página abierta.
#[test]
fn el_asistente_no_abre_lo_que_no_abriria_la_barra() {
    let n = Nav::default();
    for (dicho, va) in [
        ("pelis.example/catalogo", "https://pelis.example/catalogo"),
        (
            "faros del norte",
            "https://duckduckgo.com/?q=faros+del+norte",
        ),
    ] {
        assert_eq!(
            n.destino_para_el_asistente(dicho).as_deref(),
            Ok(va),
            "{dicho}"
        );
    }
    for no in [
        "http://127.0.0.1/",
        "http://192.168.1.1/",
        "file:///etc/passwd",
        "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567",
        "",
    ] {
        assert!(n.destino_para_el_asistente(no).is_err(), "{no}");
    }
    let vetada = crate::consultor::vetada_de_muestra();
    assert_eq!(
        n.destino_para_el_asistente(&vetada),
        Err(undaload_engines::veto::NO)
    );
}

/// Una web sabe cuándo va a aparecer lo que pregunta, porque lo pide ella: el segundo golpe de un doble clic no puede
/// valer de sí. Decir que no, siempre se puede.
#[test]
fn un_si_no_vale_hasta_que_lleva_un_momento_a_la_vista() {
    use std::time::{Duration, Instant};

    let mut n = vacio();
    n.ir(None, "a.example");
    n.otra_pestana(None, Some("https://b.example/".to_owned()));
    let pone = |n: &mut Nav| {
        let p = &mut n.ventanas[0].pestanas[1];
        p.pregunta = Some(Pregunta::Guarda("factura.pdf".to_owned()));
        p.asoma = Instant::now();
    };
    let sigue = |n: &Nav| n.ventanas[0].pestanas[1].pregunta.is_some();
    let si = |n: &mut Nav| n.pulsar_si(None, |n, c| n.contestar(c, true));
    let hace_rato = |n: &mut Nav| {
        for p in &mut n.ventanas[0].pestanas {
            p.asoma = Instant::now()
                .checked_sub(Duration::from_secs(1))
                .expect("lleva encendido más de un segundo");
        }
    };
    pone(&mut n);
    si(&mut n);
    assert!(sigue(&n), "acaba de aparecer");
    hace_rato(&mut n);
    si(&mut n);
    assert!(!sigue(&n), "ya se ha podido leer");
    // En otra pestaña no se ve: el momento cuenta desde que se vuelve a ella, sea eligiéndola o cerrando la de delante.
    pone(&mut n);
    n.correr(None, 1);
    hace_rato(&mut n);
    n.correr(None, 1);
    si(&mut n);
    assert!(sigue(&n), "se acaba de elegir");
    n.otra_pestana(None, Some("https://c.example/".to_owned()));
    hace_rato(&mut n);
    let delante = n.ventanas[0].actual().expect("hay").id;
    n.cerrar(None, delante, &mut Tx::default());
    si(&mut n);
    assert!(sigue(&n), "se acaba de cerrar la de delante");
    n.contestar(None, false);
    assert!(!sigue(&n));
}

/// La app sabe que un archivo empieza a bajar cuando la persona dice que sí, y que no se guarda si dice que no o cierra.
#[test]
fn la_app_sabe_lo_que_se_contesta_a_un_archivo() {
    use undaload_navega::dicho::Aviso;

    let (mut n, dicho) = con_salida();
    n.ir(None, "a.example");
    dicho();
    let mapa = || Pregunta::Guarda("mapa.pdf".to_owned());
    // Si dice que baja, y si dice que no se guarda.
    let cuenta = |que: Vec<Aviso>| {
        (
            que.iter()
                .any(|a| matches!(a, Aviso::Baja(n) if n == "mapa.pdf")),
            que.iter()
                .any(|a| matches!(a, Aviso::NoGuarda(n) if n == "mapa.pdf")),
        )
    };
    use undaload_navega::motor::Cual;
    // Sin motor, todas las pestañas son la misma página.
    let suya = Cual(0);
    for (pregunta, si, sale) in [
        (mapa(), false, (false, true)),
        (mapa(), true, (true, false)),
        (Pregunta::Reenvia, true, (false, false)),
        (Pregunta::Reenvia, false, (false, false)),
    ] {
        n.pregunta_ahora(suya, &pregunta, None, true);
        n.ventanas[0].pestanas[0].pregunta = Some(pregunta);
        dicho();
        n.contestar(None, si);
        assert_eq!(cuenta(dicho()), sale);
    }
    n.otra_pestana(None, Some("https://b.example/".to_owned()));
    n.pregunta_ahora(suya, &mapa(), None, true);
    let otra = &mut n.ventanas[0].pestanas[1];
    otra.pregunta = Some(mapa());
    let id = otra.id;
    dicho();
    n.cerrar(None, id, &mut Tx::default());
    assert_eq!(cuenta(dicho()), (false, true));
    n.pregunta_ahora(suya, &mapa(), None, true);
    n.ventanas[0].pestanas[0].pregunta = Some(mapa());
    dicho();
    n.al_cerrar(None);
    assert_eq!(cuenta(dicho()), (false, true));
}

/// Una descarga es del asistente si sale de la página que lleva él, y no por cómo se llame ni por cuándo acabe.
#[test]
fn solo_es_del_asistente_lo_que_baja_de_su_pagina() {
    use std::time::Duration;
    use undaload_navega::dicho::Aviso;
    use undaload_navega::motor::Cual;

    let (mut n, dicho) = con_salida();
    let mapa = Pregunta::Guarda("mapa.pdf".to_owned());
    let (suya, de_ella) = (Cual(3), Cual(8));
    n.pregunta_ahora(de_ella, &mapa, None, false);
    assert!(dicho().is_empty(), "lo baja ella por su cuenta");
    n.pregunta_ahora(suya, &mapa, None, true);
    assert_eq!(dicho(), [Aviso::PideGuardar("mapa.pdf".to_owned())]);
    let mut llega = |cual| {
        n.llega_un_archivo(
            cual,
            "/tmp/mapa.pdf".into(),
            "mapa.pdf".to_owned(),
            Duration::ZERO,
        );
        let de = dicho();
        matches!(
            &de[..],
            [Aviso::Archivo {
                del_asistente: true,
                ..
            }]
        )
    };
    assert!(
        !llega(de_ella),
        "acaba antes la de ella, que se llama igual"
    );
    assert!(llega(suya));
    assert!(!llega(suya), "una vez");
    // Si su página pregunta por otro, el primero ya no se espera.
    let otro = Pregunta::Guarda("otro.pdf".to_owned());
    n.pregunta_ahora(suya, &mapa, None, true);
    dicho();
    n.pregunta_ahora(suya, &otro, Some(mapa), true);
    let que = [
        Aviso::NoBaja("mapa.pdf".to_owned()),
        Aviso::PideGuardar("otro.pdf".to_owned()),
    ];
    assert_eq!(dicho(), que);
}

/// Mirar cómo va y cerrar la ventana no lo para; si ya no puede seguir sola, se cierra del todo.
#[test]
fn dejar_de_mirar_no_para_lo_del_router() {
    let ordenes = ESCENAS.iter().filter(|(e, _)| e.starts_with("router-"));
    let mut n = vacio();
    let (_, escena) = ordenes
        .clone()
        .find(|(e, _)| *e == "router-quitando")
        .expect("está");
    escena(&mut n);
    assert!(
        !n.sigue_sin_que_la_miren(),
        "a la vista de la persona, cerrar es cerrar"
    );
    n.callado = true;
    n.encargar_la_guia();
    assert!(n.sigue_sin_que_la_miren());
    let (_, perdida) = ordenes
        .clone()
        .find(|(e, _)| *e == "router-perdida")
        .expect("está");
    let mut n = vacio();
    perdida(&mut n);
    n.callado = true;
    n.encargar_la_guia();
    assert!(!n.sigue_sin_que_la_miren());
}

/// Lo de la vez anterior no se abre en la ventana del router, sino en otra: la suya no puede quedarse sin pestaña.
#[test]
fn abrir_lo_de_antes_no_vacia_la_ventana_del_router() {
    let mut n = vacio();
    let escena = ESCENAS.iter().find(|(e, _)| *e == "router-pregunta");
    (escena.expect("está").1)(&mut n);
    let v = &mut n.ventanas[0];
    assert!(v.guia.is_some());
    let clave = v.clave.clone();
    let p = &mut v.pestanas[0];
    p.quiso.clear();
    p.estado.url.clear();
    assert!(p.en_blanco());
    n.libro.ultimas = vec!["https://a.example/".to_owned()];
    n.abrir_las_de_antes(Some(&clave));
    let suya = n.ventanas.iter().find(|v| v.clave == clave).expect("sigue");
    assert!(!suya.pestanas.is_empty());
}

/// Uno que le habla a la app, y lo que le ha dicho desde la última vez.
fn con_salida() -> (Nav, impl Fn() -> Vec<undaload_navega::dicho::Aviso>) {
    use std::sync::{Arc, Mutex};
    #[derive(Clone, Default)]
    struct Papel(Arc<Mutex<Vec<u8>>>);
    impl std::io::Write for Papel {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().expect("candado").extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let papel = Papel::default();
    let mut n = vacio();
    n.hablar_a(Arc::new(Mutex::new(Box::new(papel.clone()))));
    let dicho = move || {
        let leido = std::mem::take(&mut *papel.0.lock().expect("candado"));
        String::from_utf8(leido)
            .expect("texto")
            .lines()
            .map(|l| undaload_navega::dicho::entender(l).expect("un aviso"))
            .collect()
    };
    (n, dicho)
}

/// En la web de una fuente entra la persona. No se apunta, el asistente no pasa y, al cerrarla sin más, se dice.
#[test]
fn en_la_web_de_una_fuente_solo_entra_la_persona() {
    use undaload_navega::dicho::{Aviso, Contestado, EnFuente, Fuente, Para, Pedido};
    let (mut n, dicho) = con_salida();
    n.ir(None, "a.example");
    let que = |n: u8| EnFuente {
        fuente: Fuente([n; 16]),
        url: format!("https://foro{n}.example/entrar"),
        origen: format!("https://foro{n}.example"),
        nombre: "Foro".to_owned(),
        para: Para::Entrar,
    };
    ordenar(&mut n, Orden::EntrarEnFuente(que(1)));
    let id = n.ventanas[0].actual().expect("una").id;
    assert_eq!(n.ventanas[0].pestanas.len(), 2);
    assert_eq!(n.entrada(id), Some(&que(1)));
    ordenar(&mut n, Orden::Asistente(5, Pedido::Elementos));
    assert!(matches!(
        dicho().as_slice(),
        [Aviso::Contesta(5, Contestado::No(_))]
    ));
    // Pedirla otra vez no deja dos.
    ordenar(&mut n, Orden::EntrarEnFuente(que(1)));
    assert_eq!(n.ventanas[0].pestanas.len(), 2);
    n.latir(1.0, &mut Tx::default());
    let id = n.ventanas[0].actual().expect("una").id;
    assert_eq!(n.entrada(id), Some(&que(1)));
    let _ = dicho();
    // Cerrada sin decir que ya está, y sin poder volver a abrirla suelta.
    n.cerrar(None, id, &mut Tx::default());
    n.latir(2.0, &mut Tx::default());
    assert_eq!(dicho(), [Aviso::SesionDeFuente(Fuente([1; 16]), None)]);
    n.volver_a_abrir(None);
    let abiertas: Vec<&str> = n.ventanas[0].pestanas.iter().map(|p| p.url()).collect();
    assert!(
        !abiertas.iter().any(|u| u.contains("foro1")),
        "{abiertas:?}"
    );
    // Al pasar a Tor, o al cerrar el navegador, también se dice.
    ordenar(&mut n, Orden::EntrarEnFuente(que(2)));
    ordenar(&mut n, Orden::Por(undaload_navega::dicho::Por::Tor));
    n.latir(3.0, &mut Tx::default());
    assert_eq!(dicho(), [Aviso::SesionDeFuente(Fuente([2; 16]), None)]);
    ordenar(&mut n, Orden::EntrarEnFuente(que(3)));
    n.despedirse();
    assert_eq!(dicho(), [Aviso::SesionDeFuente(Fuente([3; 16]), None)]);
    assert!(n.libro.ultimas.iter().all(|u| !u.contains("foro")));
    assert!(n.libro.visitas.iter().all(|v| !v.url.contains("foro")));
}

/// Dos entradas a la vez: cada pestaña espera su vuelta, y la segunda no pisa a la primera.
#[test]
fn cada_pestana_en_la_que_se_entra_espera_su_vuelta() {
    let mut n = vacio();
    for puerto in [1, 2] {
        ordenar(
            &mut n,
            Orden::AbrirParaEntrar {
                url: format!("https://tienda{puerto}.example/entrar"),
                vuelta: format!("http://127.0.0.1:{puerto}/v"),
            },
        );
    }
    let suyas: Vec<(&str, Option<&str>, Entra)> = n.ventanas[0]
        .pestanas
        .iter()
        .filter(|p| !p.en_blanco())
        .map(|p| (&*p.quiso, p.vuelve.as_deref(), p.entra))
        .collect();
    assert_eq!(
        suyas,
        [
            (
                "https://tienda1.example/entrar",
                Some("http://127.0.0.1:1/v"),
                Entra::SinRastro
            ),
            (
                "https://tienda2.example/entrar",
                Some("http://127.0.0.1:2/v"),
                Entra::SinRastro
            ),
        ]
    );
}

/// El asistente espera a que la persona pase algo. Se nota cuando vuelve a su web, sin nada delante y quieta; mientras, no
/// mira.
#[test]
fn cuando_la_persona_pasa_lo_que_habia_delante_se_nota_solo() {
    use undaload_navega::dicho::{Aviso, Contestado, Pedido};
    use undaload_navega::puerta::Puerta;
    let (mut n, dicho) = con_salida();
    let pide = |n: &mut Nav, numero, url: Option<&str>| {
        let url = url.map(str::to_owned);
        ordenar(
            n,
            Orden::QuePaseElla {
                numero,
                url,
                para: Puerta::Entrar,
            },
        );
    };
    // Sin nada abierto no hay qué pasar.
    pide(&mut n, 1, None);
    assert_eq!(dicho(), [Aviso::HaPasado(1, false)]);
    pide(&mut n, 2, Some("https://www.foro.example/entrar"));
    let id = n.ventanas[0].actual().expect("una").id;
    assert_eq!(n.turno(id).map(|t| t.sitio.as_str()), Some("foro.example"));
    ordenar(&mut n, Orden::Asistente(5, Pedido::Leer));
    assert!(matches!(
        dicho().as_slice(),
        [Aviso::Contesta(5, Contestado::No(_))]
    ));
    let en = |donde: &str, puerta| Some((donde.to_owned(), puerta));
    for dice in [
        en("https://www.foro.example", Some(Puerta::Entrar)),
        // Entra con la cuenta de otra web: allí no se da por hecho, aunque no haya nada delante.
        en("https://cuentas.otra.example", None),
        en("https://cuentas.otra.example", None),
        en("https://cuentas.otra.example", None),
        // Una que se le parece no es ella.
        en("https://foro.example.malo.example", None),
        en("https://foro.example.malo.example", None),
        // Al volver, un momento sin nada delante y otra vez la puerta.
        en("https://cuentas.foro.example", None),
        en("https://foro.example", Some(Puerta::Comprobar)),
        en("https://foro.example", None),
        None,
        en("https://foro.example", None),
    ] {
        n.dice_la_puerta(id, dice);
        assert!(dicho().is_empty());
    }
    n.dice_la_puerta(id, en("https://foro.example", None));
    assert_eq!(dicho(), [Aviso::HaPasado(2, true)]);
    assert!(n.turno(id).is_none());
    // Lo deja, o cierra la página.
    pide(&mut n, 3, None);
    n.acabar_turno(id, false);
    pide(&mut n, 4, None);
    n.otra_pestana(None, None);
    n.cerrar(None, id, &mut Tx::default());
    n.latir(9.0, &mut Tx::default());
    assert_eq!(
        dicho(),
        [Aviso::HaPasado(3, false), Aviso::HaPasado(4, false)]
    );
}

/// Lo que se lee en la ventana, también lo que no cabe en un renglón.
fn se_lee(rt: &Runtime<Nav>, que: &str) -> bool {
    rt.elements()
        .iter()
        .filter_map(|e| e.text.as_ref())
        // Las cifras van pegadas a su unidad; aquí da igual con qué espacio.
        .any(|t| t.replace('\u{a0}', " ").contains(que))
}

/// Con la búsqueda privada recién puesta, Tor tarda en entrar: la página espera, se ve por dónde va y se abre sola.
#[test]
fn sin_tor_todavia_la_pagina_espera_y_se_ve_por_donde_va() {
    let mut rt = super::app_del_visor().headless_runtime(ANCHOS[0], Env::new(false, 1.0));
    let (n, dicho) = con_salida();
    rt.state = n;
    let mut ahora = 0.0;
    let mut vueltas = |rt: &mut Runtime<Nav>, mas: f64| {
        ahora += mas;
        for _ in 0..3 {
            ahora += 0.05;
            rt.update(|n, tx| {
                n.latir(ahora, tx);
            });
            rt.frame(ahora);
        }
    };
    ordenar(&mut rt.state, Orden::Por(Por::Tor));
    ordenar(&mut rt.state, Orden::Tor(Tor::Conectando(0)));
    rt.state.ir(None, "example.org");
    vueltas(&mut rt, 0.0);
    assert!(se_lee(&rt, "Conectando con Tor") && !se_lee(&rt, "no contesta"));
    ordenar(&mut rt.state, Orden::Tor(Tor::Conectando(45)));
    // Lo que hubiera de la página de antes no es de esta: sin página no se ofrece bajar nada, ni se dice que va cifrada.
    rt.state.ventanas[0].pestanas[0].cosas.video = true;
    vueltas(&mut rt, 0.0);
    assert!(se_lee(&rt, "Conectando con Tor, 45 %"));
    assert!(rt.find("bajar").is_none());
    let se_oye = rt.a11y_json();
    assert!(se_oye.contains("Vas por Tor, 45") && !se_oye.contains("Cifrada. Vas por Tor"));
    assert!(rt.find("tor-otra-vez").is_none(), "aún es pronto");
    // Si tarda de más, se dice y se puede volver a intentar.
    vueltas(&mut rt, 61.0);
    assert!(se_lee(&rt, "Tarda más de lo normal"));
    rt.click("tor-otra-vez");
    assert!(dicho().contains(&Aviso::PideTor));
    vueltas(&mut rt, 0.0);
    assert!(se_lee(&rt, "Volviendo a conectar con Tor"));
    // No entra: por qué, y sigue esperando.
    ordenar(
        &mut rt.state,
        Orden::Tor(Tor::No("no hay conexión".to_owned())),
    );
    vueltas(&mut rt, 0.0);
    assert!(se_lee(&rt, "No se puede entrar en Tor") && se_lee(&rt, "no hay conexión"));
    let espera = |n: &Nav| n.ventanas[0].pestanas[0].por_ir.clone();
    assert_eq!(espera(&rt.state).as_deref(), Some("https://example.org/"));
    ordenar(&mut rt.state, Orden::Tor(Tor::Listo));
    vueltas(&mut rt, 0.0);
    assert!(!rt.state.sin_tor() && !se_lee(&rt, "Tor no") && !se_lee(&rt, "Conectando con Tor"));
}

/// Tor no puede: se dice antes de abrir nada, se puede pedir que espere, y al pasar a la conexión normal la página se abre
/// sola y se ve por dónde va. Un servicio de Tor sigue esperando.
#[test]
fn si_tor_falla_se_avisa_antes_y_se_ve_por_donde_va() {
    let mut rt = super::app_del_visor().headless_runtime(ANCHOS[0], Env::new(false, 1.0));
    let (n, dicho) = con_salida();
    rt.state = n;
    let mut ahora = 0.0;
    let mut vueltas = |rt: &mut Runtime<Nav>| {
        for _ in 0..3 {
            ahora += 0.05;
            rt.update(|n, tx| {
                n.latir(ahora, tx);
            });
            rt.frame(ahora);
        }
    };
    ordenar(&mut rt.state, Orden::Por(Por::Tor));
    ordenar(&mut rt.state, Orden::Tor(Tor::Volviendo));
    rt.state.ir(None, "example.org");
    vueltas(&mut rt);
    assert!(!se_lee(&rt, "Tor no responde"), "un tropiezo no se cuenta");
    ordenar(&mut rt.state, Orden::Tor(Tor::Avisando));
    vueltas(&mut rt);
    assert!(se_lee(&rt, "Tor no responde. Sigo por tu conexión normal"));
    assert!(rt.state.sin_tor(), "aún no se abre nada");
    rt.click("esperar-a-tor");
    assert!(dicho().contains(&Aviso::EsperaATor));
    vueltas(&mut rt);
    assert!(se_lee(&rt, "Esperando a Tor") && rt.state.sin_tor());
    ordenar(&mut rt.state, Orden::Tor(Tor::Normal));
    vueltas(&mut rt);
    assert!(!rt.state.sin_tor() && rt.state.relevado());
    assert!(se_lee(&rt, "Sin Tor: tu conexión"));
    assert!(rt.a11y_json().contains("Sin Tor: tu conexión. Opciones"));
    // Lo que se mira así sigue sin apuntarse en ninguna parte.
    assert!(rt.state.por == Por::Tor && rt.state.libro.visitas.is_empty());
    rt.state.ir(None, "http://abcdefabcdefabcd.onion/");
    vueltas(&mut rt);
    assert!(se_lee(&rt, "Esta web solo está dentro de Tor"));
    // Se mira en el acto: el reloj de esta prueba y el de la app no van a la par, y el aviso dura cinco segundos.
    ordenar(&mut rt.state, Orden::Tor(Tor::Listo));
    assert!(!rt.state.relevado());
    let dice = rt.state.ventanas[0].aviso.as_ref().map(|a| a.texto.clone());
    assert!(
        dice.as_deref()
            .is_some_and(|d| d.starts_with("Tor ha vuelto")),
        "{dice:?}"
    );
}

/// Una web que no deja entrar por Tor lo dice con su nombre y ofrece los dos caminos. Nada se cambia solo, y por la conexión de
/// la persona va esa página y no la siguiente.
#[test]
fn si_una_web_rechaza_a_tor_se_dice_cual_y_se_elige_a_mano() {
    let mut rt = super::app_del_visor().headless_runtime(ANCHOS[0], Env::new(false, 1.0));
    let (n, dicho) = con_salida();
    rt.state = n;
    ordenar(&mut rt.state, Orden::Por(Por::Tor));
    ordenar(&mut rt.state, Orden::Tor(Tor::Listo));
    rt.state.ir(None, "faro.example");
    let mut ahora = 0.0;
    let mut vueltas = |rt: &mut Runtime<Nav>| {
        for _ in 0..3 {
            ahora += 0.05;
            // Lo que se cambia desde fuera de `update` no se vuelve a pintar.
            rt.update(|n, tx| {
                n.latir(ahora, tx);
            });
            rt.frame(ahora);
        }
    };
    let suya = |rt: &Runtime<Nav>| {
        rt.state.ventanas[0]
            .actual()
            .is_some_and(|p| p.por_mi_conexion())
    };
    rt.state.ventanas[0].pestanas[0].rechaza = Some(super::otra_salida::Rechazo {
        codigo: 403,
        por_llegar: false,
    });
    vueltas(&mut rt);
    assert!(se_lee(&rt, "faro.example no te deja entrar por Tor"));
    let pide = |a: &Aviso| matches!(a, Aviso::PideOtraSalida(_) | Aviso::PideMiConexion(_));
    assert!(!dicho().iter().any(pide), "nada se hace solo");
    rt.click("otra-salida");
    assert!(dicho().contains(&Aviso::PideOtraSalida("faro.example".to_owned())));
    ordenar(&mut rt.state, Orden::OtraSalida("faro.example".to_owned()));
    vueltas(&mut rt);
    assert!(!se_lee(&rt, "no te deja entrar por Tor"));
    rt.state.pedir_mi_conexion(None);
    let numero = dicho().into_iter().find_map(|a| match a {
        Aviso::PideMiConexion(n) => Some(n),
        _ => None,
    });
    let numero = numero.expect("se le pide a la app");
    assert!(!suya(&rt), "hasta que la app la deja, nada");
    ordenar(&mut rt.state, Orden::PorMiConexion(numero + 1));
    assert!(!suya(&rt), "ese permiso es de otra");
    ordenar(&mut rt.state, Orden::PorMiConexion(numero));
    vueltas(&mut rt);
    assert!(suya(&rt) && se_lee(&rt, "Sin Tor: tu conexión"));
    rt.state.ir(None, "cuentas.faro.example");
    assert!(suya(&rt), "es la misma web");
    rt.state.ir(None, "cabo.example");
    vueltas(&mut rt);
    assert!(!suya(&rt) && !se_lee(&rt, "Sin Tor: tu conexión"));
}

/// Con otra identidad no queda abierto nada de antes, ni se puede volver a abrir.
#[test]
fn con_otra_identidad_no_queda_nada_de_antes() {
    let (mut n, dicho) = con_salida();
    ordenar(&mut n, Orden::Por(Por::Tor));
    ordenar(&mut n, Orden::Tor(Tor::Listo));
    n.ir(None, "faro.example");
    n.otra_pestana(None, Some("https://cabo.example/".to_owned()));
    n.pedir_identidad_nueva();
    assert!(dicho().contains(&Aviso::PideIdentidadNueva));
    ordenar(&mut n, Orden::IdentidadNueva);
    let v = &n.ventanas[0];
    assert!(v.pestanas.len() == 1 && v.pestanas[0].en_blanco());
    n.volver_a_abrir(None);
    assert!(
        n.ventanas[0]
            .pestanas
            .iter()
            .all(super::estado::Pestana::en_blanco)
    );
    // Sin Tor no hace nada: no hay identidad que cambiar.
    ordenar(&mut n, Orden::Por(Por::Normal));
    n.ir(None, "faro.example");
    ordenar(&mut n, Orden::IdentidadNueva);
    assert!(!n.ventanas[0].pestanas[0].en_blanco());
}

/// Una página que no se abre: se le pregunta a la app si la corta el operador, y con lo que diga se abre por Tor en su misma
/// pestaña, con una sesión vacía. Al ir a otra web se vuelve a la conexión normal.
#[test]
fn la_que_corta_el_operador_se_abre_por_tor_en_su_sitio() {
    const CORTADA: &str = "https://cortada.example/a";
    let (mut n, dicho) = con_salida();
    n.ir(None, CORTADA);
    let id = n.ventanas[0].pestanas[0].id;
    let falla = |n: &mut Nav| {
        n.ventanas[0].pestanas[0].fallo = Some(Fallo::NoContesta);
        n.por_si_la_cortan(id, Fallo::NoContesta);
    };
    falla(&mut n);
    assert!(dicho().contains(&Aviso::NoLlega(id, CORTADA.to_owned())));
    let suya = |n: &Nav| {
        let p = &n.ventanas[0].pestanas[0];
        (p.entra, p.corte.clone(), p.fallo)
    };
    let sabe = |n: &mut Nav, url: &str, que| ordenar(n, Orden::Corte(id, url.to_owned(), que));
    // Lo que se diga de otra página no es para esta.
    sabe(&mut n, "https://otra.example/", Corte::PorTor);
    assert_eq!(suya(&n).0, Entra::Suya);
    sabe(&mut n, CORTADA, Corte::Preguntar);
    assert_eq!(suya(&n).1, Some(Corte::Preguntar));
    n.quiere_cortadas(None, true);
    assert!(dicho().contains(&Aviso::QuiereCortadas(true, id, CORTADA.to_owned())));
    sabe(&mut n, CORTADA, Corte::Probando);
    assert_eq!(suya(&n).1, Some(Corte::Probando));
    sabe(&mut n, CORTADA, Corte::PorTor);
    assert_eq!(suya(&n), (Entra::PorTor, None, None));
    let dice = n.ventanas[0].aviso.as_ref().map(|a| a.texto.as_str());
    assert_eq!(dice, Some("Tu operador corta esta web; la abro por Tor"));
    // Dentro de la misma web sigue por Tor.
    n.ir(None, "https://cortada.example/b");
    assert_eq!(suya(&n).0, Entra::PorTor);
    // Si por Tor tampoco, no se vuelve a preguntar.
    dicho();
    falla(&mut n);
    assert!(dicho().is_empty());
    n.ir(None, "https://normal.example/");
    assert_eq!(suya(&n).0, Entra::Suya);
    // Y la que no es un corte se queda en que no contesta.
    falla(&mut n);
    sabe(&mut n, "https://normal.example/", Corte::No);
    assert_eq!(suya(&n), (Entra::Suya, None, Some(Fallo::NoContesta)));
}

/// Donde hay una sesión de la persona, o va a entrar, no se prueba por otro camino. Tampoco con una VPN o con Tor puesto.
#[test]
fn con_una_sesion_suya_no_se_prueba_por_otro_camino() {
    let pregunta = |entra: Entra, por: Por, url: &str, fallo: Fallo| {
        let (mut n, dicho) = con_salida();
        n.ir(None, url);
        n.por = por;
        let p = &mut n.ventanas[0].pestanas[0];
        (p.entra, p.fallo) = (entra, Some(fallo));
        let id = p.id;
        n.por_si_la_cortan(id, fallo);
        dicho().iter().any(|a| matches!(a, Aviso::NoLlega(..)))
    };
    const WEB: &str = "https://web.example/";
    let (cae, suya) = (Fallo::NoContesta, Entra::Suya);
    assert!(pregunta(suya, Por::Normal, WEB, cae));
    assert!(pregunta(
        Entra::SinRastro,
        Por::Normal,
        WEB,
        Fallo::Certificado
    ));
    let civitai = Entra::Con(PlataformaWeb::Civitai);
    let fuente = Entra::Fuente(undaload_navega::dicho::Fuente([1; 16]));
    for (entra, por, url, fallo) in [
        (civitai, Por::Normal, "https://civitai.com/", cae),
        (fuente, Por::Normal, WEB, cae),
        (suya, Por::Tor, WEB, cae),
        (suya, Por::Vpn("utun4".to_owned()), WEB, cae),
        (suya, Por::Normal, "http://web.example/", cae),
        (suya, Por::Normal, WEB, Fallo::SinRed),
        (suya, Por::Normal, WEB, Fallo::SinCifrar),
    ] {
        assert!(
            !pregunta(entra, por.clone(), url, fallo),
            "{entra:?} {por:?} {url} {fallo:?}"
        );
    }
    let (mut n, dicho) = con_salida();
    ordenar(
        &mut n,
        Orden::AbrirParaEntrar {
            url: "https://cuentas.example/".to_owned(),
            vuelta: "http://127.0.0.1:1/".to_owned(),
        },
    );
    let id = n.ventanas[0].pestanas[n.ventanas[0].elegida].id;
    n.por_si_la_cortan(id, cae);
    assert!(!dicho().iter().any(|a| matches!(a, Aviso::NoLlega(..))));
}
