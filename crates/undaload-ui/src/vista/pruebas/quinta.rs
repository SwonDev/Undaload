//! Lo que halló la quinta crítica de la interfaz.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rune::{TextEdit, Tx};

use super::*;
use crate::errores::Sujeto;
use crate::paginas::QueHay;
use crate::runtime::{self, Entorno};
use crate::state::{Mensaje, PruebaCanal, Rol, Tono};

/// La inteligencia no sale del Mac; la búsqueda sí pregunta fuera, y no se puede decir lo contrario en ningún
/// sitio.
#[test]
fn en_ningun_texto_se_dice_que_buscar_no_envia_nada() {
    fn mirar(carpeta: &Path, fallos: &mut Vec<String>) {
        for e in std::fs::read_dir(carpeta).expect("carpeta").flatten() {
            let ruta = e.path();
            if ruta.is_dir() {
                mirar(&ruta, fallos);
            } else if ruta.extension().is_some_and(|e| e == "rs" || e == "md")
                && !ruta.ends_with("pruebas/quinta.rs")
            {
                // Una frase puede ir partida en dos líneas.
                let texto = std::fs::read_to_string(&ruta).expect("texto");
                let junto = texto.replace('\\', " ");
                let junto = junto.split_whitespace().collect::<Vec<_>>().join(" ");
                for falso in [
                    "enviar nada fuera",
                    "envía nada fuera",
                    "recuerdo de ti, y no sale de este Mac",
                ] {
                    if junto.to_lowercase().contains(&falso.to_lowercase()) {
                        fallos.push(format!("{}: «{falso}»", ruta.display()));
                    }
                }
            }
        }
    }
    let raiz = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut fallos = Vec::new();
    mirar(&raiz.join("src"), &mut fallos);
    let leeme = std::fs::read_to_string(raiz.join("../../README.md")).expect("README");
    assert!(leeme.contains("la búsqueda pregunta a las fuentes"));
    assert!(!leeme.contains("nada fuera"));
    assert!(fallos.is_empty(), "{fallos:#?}");
    for nombre in ["asistente-falta", "ajustes"] {
        for ancho in [1120.0, 390.0] {
            let rt = escena(nombre, ancho);
            assert!(
                se_lee(&rt, "la búsqueda pregunta a las fuentes"),
                "{nombre} a {ancho}"
            );
        }
    }
}

#[test]
fn el_asistente_recibe_cuantas_descargas_hay_de_verdad() {
    let rt = descargas(|s| {
        s.transferencias = (0..45)
            .map(|i| torrent(&format!("t{i}"), Some(1_000), 10.0))
            .collect();
    });
    let filas = rt.state.filas();
    let situacion = runtime::situacion(&rt.state, &filas);
    assert_eq!(situacion.descargas.len(), 30);
    assert_eq!(situacion.por_estado.values().sum::<usize>(), filas.len());
}

fn hasta(s: &mut State, que: impl Fn(&State) -> bool) {
    let tope = Instant::now() + Duration::from_secs(20);
    while !que(s) {
        assert!(Instant::now() < tope, "no llega");
        runtime::poll(s, 0.0, &mut Tx::default());
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// El nombre que se enseña antes de bajar cuenta con lo que ya hay en la carpeta, y cambia con ella.
#[test]
fn antes_de_bajar_un_video_se_dice_como_quedara_si_ya_hay_otro_igual() {
    let base = std::env::temp_dir().join(format!("undaload-queda-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let bajadas = base.join("bajadas");
    let videos = bajadas.join(crate::paginas::CARPETA);
    std::fs::create_dir_all(&videos).expect("carpeta");
    std::fs::write(videos.join("Caminandes 3 - Llamigos.webm"), "de antes").expect("previo");
    let mut s = State {
        entorno: Entorno::en(&base.join("datos"), &bajadas).expect("entorno"),
        ..State::default()
    };
    let url = "https://video.example/v";
    let ficha = undaload_engines::video::Ficha {
        url: url.into(),
        titulo: "Caminandes 3: Llamigos".into(),
        formatos: crate::escenas::formatos_de_muestra(),
        ..Default::default()
    };
    s.dialogo = Some(Dialogo::Anadir {
        texto: TextEdit::new(url),
        carpeta: None,
    });
    let que = QueHay::Video(ficha);
    crate::nombrar::de_pagina(&mut s, url, &que);
    s.pagina = Some(Pagina::nueva(url.into(), Some(Ok(que))));
    let queda = |s: &State| crate::nombrar::el_que_queda(s, "Caminandes 3 - Llamigos");
    hasta(&mut s, |s| queda(s) == "Caminandes 3 - Llamigos-2");
    let dicho = crate::nombrar::aviso(&s, "Caminandes 3 - Llamigos").expect("se avisa");
    assert!(dicho.starts_with("Ya hay otro igual"), "{dicho}");
    // En otra carpeta no hay ninguno.
    if let Some(Dialogo::Anadir { carpeta, .. }) = &mut s.dialogo {
        *carpeta = Some(base.join("otra"));
    }
    hasta(&mut s, |s| {
        s.queda.is_some() && queda(s) == "Caminandes 3 - Llamigos"
    });
    let _ = std::fs::remove_dir_all(&base);
}

/// Un cuadro de cada clase con algo escrito, y cómo se reconoce que sigue ahí.
fn cuadros_escritos() -> Vec<(Dialogo, Option<crate::nombrar::Nombrar>)> {
    const DICHO: &str = "lo que he escrito";
    let t = || TextEdit::new(DICHO);
    let nada = || TextEdit::new("");
    let mut nombres = escena("nombres", 1120.0);
    let arbol = nombres.state.dialogo.take().expect("cuadro de nombres");
    let mut repetido = escena("archivo-directo", 1120.0);
    let con_nombre = repetido.state.dialogo.take().expect("cuadro de añadir");
    let nombrar = repetido.state.nombrar.take();
    let solos = vec![
        Dialogo::Anadir {
            texto: t(),
            carpeta: None,
        },
        Dialogo::Indexador {
            base: nada(),
            clave: t(),
            probando: false,
            fallo: None,
        },
        Dialogo::Canal {
            url: t(),
            contiene: nada(),
            excluye: nada(),
            bajar: false,
            prueba: PruebaCanal::Nada,
            pendiente: None,
            suyo: None,
        },
        Dialogo::Seguir {
            texto: t(),
            paso: crate::personas::Paso::Escribir,
            desde_el_chat: false,
        },
        Dialogo::ListaBloqueo {
            direccion: t(),
            leyendo: false,
            fallo: None,
        },
        Dialogo::Rastreadores {
            id: "a".into(),
            texto: t(),
            fallo: None,
        },
        Dialogo::Velocidad {
            cual: crate::velocidad::Cual::Bajada,
            texto: t(),
        },
        Dialogo::OtroEnlace {
            id: "a".into(),
            nombre: "b".into(),
            texto: t(),
            paso: crate::relevo::Paso::Escribir,
        },
        Dialogo::Ed2k {
            direccion: t(),
            red: None,
            ocupado: false,
        },
        Dialogo::Licencias {
            fichas: Default::default(),
            filtro: t(),
            abierta: None,
        },
        Dialogo::Ordenes {
            texto: t(),
            elegida: Default::default(),
        },
        arbol,
    ];
    let mut todos: Vec<_> = solos.into_iter().map(|d| (d, None)).collect();
    todos.push((con_nombre, nombrar));
    todos
}

fn con_comando(s: &mut State, letra: char) {
    let mut tecla = KeyEvent::from(Key::Command(letra));
    tecla.mods.cmd = true;
    let atendida = super::super::tecla(s, &tecla, &mut Tx::default());
    assert!(atendida, "⌘{letra} es un atajo");
}

/// ⌘N, pegar, soltar, un enlace de otra app, cerrar la ventana: nada de eso quita lo escrito, y lo que llega
/// no se pierde.
#[test]
fn ningun_atajo_borra_lo_escrito_en_un_cuadro() {
    type Entrada = (&'static str, bool, fn(&mut State));
    const URL: &str = "https://ejemplo.org/otro/video";
    let entradas: [Entrada; 9] = [
        ("⌘N", false, |s| {
            con_comando(s, 'n');
        }),
        ("⌘K", false, |s| {
            con_comando(s, 'k');
        }),
        ("Ayuda", false, |s| s.abrir(Dialogo::Ayuda)),
        ("pegar", true, |s| runtime::pegar(s, URL)),
        ("lo copiado", true, |s| runtime::pegar_pedido(s, URL)),
        ("enlace de otra app", true, |s| {
            runtime::abrir_enlace(s, URL)
        }),
        ("soltar una carpeta", true, |s| {
            runtime::recibir_archivos(s, &[PathBuf::from("/tmp/mis cosas")]);
        }),
        ("soltar un torrent", false, |s| {
            runtime::recibir_archivos(s, &[PathBuf::from("/tmp/no-existe.torrent")]);
        }),
        ("⌘Q con algo sonando", true, |s| {
            s.pensando = true;
            let fin =
                crate::disposicion::pedir_salida(s, rune::QuitReason::User, &mut Tx::default());
            assert!(matches!(fin, rune::QuitResponse::Defer));
        }),
    ];
    let mut fallos = Vec::new();
    for (cuadro, nombrar) in cuadros_escritos() {
        for (como, trae, hacer) in entradas {
            // Pulsar ⌘K con la paleta delante es cerrarla.
            let paleta = matches!(cuadro, Dialogo::Ordenes { .. });
            if paleta && como == "⌘K" {
                continue;
            }
            let mut s = State {
                dialogo: Some(cuadro.clone()),
                nombrar: nombrar.clone(),
                ..State::default()
            };
            assert!(s.escribiendo(), "{cuadro:?}");
            let antes = format!("{cuadro:?}");
            hacer(&mut s);
            let ahora = s.dialogo.as_ref().map(|d| format!("{d:?}"));
            // En el de añadir, un enlace nuevo se pone debajo de lo escrito.
            let sumado = matches!(&s.dialogo, Some(Dialogo::Anadir { texto, .. })
                if texto.text.starts_with("lo que he escrito\n") && texto.text.contains(URL));
            if ahora.as_ref() != Some(&antes) && !sumado {
                fallos.push(format!("{como} cambia {antes}"));
            }
            if nombrar.is_some() && !s.nombrar.as_ref().is_some_and(|n| n.cambiado()) {
                fallos.push(format!("{como} borra el nombre escrito"));
            }
            if trae && !sumado {
                // Espera a que se cierre este, y entonces sale.
                s.dialogo = None;
                runtime::poll(&mut s, 0.0, &mut Tx::default());
                if s.dialogo.is_none() {
                    fallos.push(format!("{como} se pierde con {antes}"));
                }
            }
        }
    }
    assert!(fallos.is_empty(), "{}", fallos.join("\n"));
}

#[test]
fn un_cuadro_sin_nada_escrito_se_cambia_sin_mas() {
    let mut s = State::default();
    runtime::abrir_anadir(&mut s);
    s.abrir(Dialogo::Ayuda);
    assert!(matches!(s.dialogo, Some(Dialogo::Ayuda)) && s.cuadros_detras.is_empty());
}

#[test]
fn los_errores_que_no_caben_se_abren_desde_el_aviso_y_desde_el_lateral() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("errores-de-mas", ancho);
        assert!(
            se_lee(&rt, "Hay otros 3 errores que no has visto"),
            "{ancho}"
        );
        rt.click("aviso-errores");
        asentar(&mut rt);
        let Some(Dialogo::Errores(lista)) = &rt.state.dialogo else {
            panic!("no se abre la lista a {ancho}");
        };
        assert_eq!(
            lista.len(),
            8,
            "están todos, también los que se fueron solos"
        );
        assert!(se_lee(&rt, "Caminandes 3") && se_lee(&rt, "A las "));
    }
    let mut rt = escena("descargas", 1120.0);
    rt.update(|s, _| {
        s.aviso = None;
        s.avisar(Tono::Mal(Sujeto::LaApp), "El disco está lleno");
        s.aviso = None;
    });
    asentar(&mut rt);
    assert!(se_lee(&rt, "1 error por leer"));
    rt.click("errores");
    asentar(&mut rt);
    assert!(se_lee(&rt, "El disco está lleno"));
}

#[test]
fn la_calidad_y_el_idioma_de_la_lista_dicen_de_donde_salen() {
    for ancho in [1120.0, 390.0] {
        for (nombre, dice) in [
            ("resultados", "Calidad e idioma, según el título"),
            ("asistente-mas-nuevos", "Calidad e idioma, según el título"),
        ] {
            let rt = escena(nombre, ancho);
            let veces =
                rt.elements()
                    .iter()
                    // En la lista lo cuenta lo que ordena por calidad, sea su columna o, sin sitio, su nombre en la fila de
                    // los órdenes; en las demás, una línea suya.
                    .filter(|e| {
                        let en_su_columna =
                            e.key.as_deref().is_some_and(|k| {
                                k.starts_with("columna-") || k.starts_with("orden-")
                            }) && e.label.as_deref().is_some_and(|t| t.ends_with(dice));
                        en_su_columna || e.text.as_deref().is_some_and(|t| t.starts_with(dice))
                    })
                    .count();
            assert_eq!(veces, 1, "{nombre} a {ancho}: una vez, y no en cada fila");
        }
        let rt = escena("resultados", ancho);
        let filas = rt.elements().into_iter();
        let filas: Vec<_> = filas
            .filter(|e| e.key.as_deref() == Some("abrir-ficha"))
            .filter_map(|e| e.label)
            .filter(|l| l.contains("1080p"))
            .collect();
        assert!(!filas.is_empty() && filas.iter().all(|l| l.contains("según el título")));
    }
    // En Descargas se dice al señalarla, y no encima de la lista.
    assert!(!se_lee(&escena("descargas", 1120.0), "Calidad e idioma"));
    // Los programas no tienen calidad ni idioma que atribuir.
    assert!(!se_lee(&escena("programas", 1120.0), "Calidad e idioma"));
}

#[test]
fn en_ajustes_se_ve_que_puertos_hay_abiertos_y_se_pueden_cerrar() {
    const NOMBRE: &str = "Abrir los puertos del router automáticamente";
    let mut rt = escena("ajustes", 1120.0);
    assert!(se_lee(&rt, "Hay 5 puertos abiertos"));
    rt.state.selectores.explicados.insert(NOMBRE.to_owned());
    asentar(&mut rt);
    assert!(boton_con(&rt, NOMBRE) || rt.find_by_role("switch", NOMBRE).is_ok());
    for dato in [
        "42011 TCP y UDP para torrents",
        "24672 y 24665 UDP",
        "hoy a las",
    ] {
        assert!(se_lee(&rt, dato), "{dato}");
    }
    assert!(
        !boton_con(&rt, "Cerrar los puertos"),
        "encendido se volverían a abrir"
    );
    assert!(se_lee(
        &escena("router-apagado", 1120.0),
        "no tiene ninguno abierto"
    ));
    // Si ya no se abren solos, los que queden se pueden cerrar a mano.
    let mut a_mano = escena("ajustes", 1120.0);
    a_mano.update(|s, _| s.preferencias.abrir_puerto = false);
    asentar(&mut a_mano);
    assert!(boton_con(&a_mano, "Cerrar los puertos"));
}

/// En las pruebas los selectores de archivos se fingen: sin esta pieza de Rune no se abre ninguno de verdad, y durante
/// meses nadie lo notó.
#[test]
fn los_selectores_de_macos_van_en_la_app() {
    let raiz = include_str!("../../../../../Cargo.toml");
    let rune = raiz.lines().find(|l| l.starts_with("rune = "));
    assert!(rune.is_some_and(|l| l.contains("\"native-file-dialog\"")));
}

#[test]
fn de_una_conversacion_larga_solo_existe_lo_que_se_ve() {
    let con = |cuantos: usize| {
        let mut rt = escena("conversacion-larga", 1120.0);
        rt.update(move |s, _| {
            let lista = (0..cuantos).map(|i| Mensaje::nuevo(Rol::Usuario, format!("mensaje {i}")));
            s.mensajes = lista.collect::<Vec<_>>().into();
        });
        asentar(&mut rt);
        let ultimo = format!("mensaje {}", cuantos - 1);
        assert!(se_lee(&rt, &ultimo), "se abre por el final");
        rt.elements().len()
    };
    let (cien, muchos) = (con(100), con(10_000));
    assert!(muchos <= cien * 2, "{muchos} elementos frente a {cien}");
}

/// Viendo algo, el espacio pausa; con el teclado en un botón, lo pulsa.
#[test]
fn el_espacio_pulsa_el_boton_enfocado_del_reproductor_y_si_no_pausa() {
    let espacio = |rt: &mut Runtime<State>| {
        rt.key(rune::KeyEvent::from(rune::Key::Text(" ".into())));
        rt.frame(0.02);
        let v = rt.state.viendo.as_ref().expect("se está viendo");
        (v.pausa, v.silencio)
    };
    let poner = |rt: &mut Runtime<State>, nombre: &str| {
        let escena = crate::escenas::ESCENAS.iter().find(|(n, _)| *n == nombre);
        escena.expect("existe").1(&mut rt.state);
    };
    let abrir = || {
        let mut rt =
            crate::app_aislada().headless_runtime((1120.0, 740.0), rune::Env::new(true, 1.0));
        poner(&mut rt, "descargas");
        rt.frame(0.0);
        rt.try_focus_by_role("button", "Ver Metropolis (1927)")
            .expect("se ve");
        rt.frame(0.02);
        poner(&mut rt, "reproductor");
        rt.frame(0.02);
        rt.frame(0.02);
        rt
    };
    let mut rt = abrir();
    let antes = rt.state.viendo.as_ref().map(|v| v.pausa);
    assert_eq!(espacio(&mut rt), (antes == Some(false), false), "pausa");
    let mut rt = abrir();
    rt.try_focus_by_role("button", "Quitar el sonido (M)")
        .expect("se ve");
    rt.frame(0.02);
    assert_eq!(espacio(&mut rt), (antes == Some(true), true), "lo pulsa");
}

/// Cada nombre de la cabecera cae encima de su columna, con y sin versiones, series o ficha abierta.
#[test]
fn los_nombres_caen_sobre_su_columna() {
    for nombre in ["resultados", "resultados-serie", "resultados-nombres"] {
        for ancho in [1512.0, 1280.0, 1120.0] {
            let rt = escena(nombre, ancho);
            let de = |clave: &str| {
                rt.elements()
                    .into_iter()
                    .find(|e| e.key.as_deref() == Some(clave))
                    .map(|e| e.rect)
            };
            for (cabeza, columna, al_final) in [
                ("columna-Calidad e idioma", "como", false),
                ("columna-Fuente", "fuente", false),
                ("columna-Más compartidos", "comparten", true),
                ("columna-Tamaño", "tamano", true),
                ("columna-Fecha", "fecha", true),
            ] {
                let (Some(a), Some(b)) = (de(cabeza), de(columna)) else {
                    continue;
                };
                let borde = |[x, _, w, _]: [f32; 4]| if al_final { x + w } else { x };
                assert!(
                    (borde(a) - borde(b)).abs() < 1.0,
                    "{nombre} a {ancho}: «{cabeza}» en {a:?} y su columna en {b:?}"
                );
            }
        }
    }
}

/// La marca, arriba, recoge y saca el lateral: con el ratón y con el teclado, y dice en qué está.
#[test]
fn la_marca_recoge_y_saca_el_lateral() {
    let mut rt = escena("descargas", 1120.0);
    let nombre = |rt: &Runtime<State>| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("recoger-lateral"))
            .and_then(|e| e.label)
    };
    assert!(rt.state.lateral.is_open());
    assert_eq!(nombre(&rt).as_deref(), Some("Undaload: ocultar el lateral"));
    rt.click("recoger-lateral");
    asentar(&mut rt);
    assert!(!rt.state.lateral.is_open());
    assert_eq!(nombre(&rt).as_deref(), Some("Undaload: mostrar el lateral"));
    assert!(!se_lee(&rt, "Ajustes"), "el lateral sigue a la vista");
    rt.click("recoger-lateral");
    asentar(&mut rt);
    assert!(rt.state.lateral.is_open() && se_lee(&rt, "Ajustes"));
}

/// Un clic en lo oscuro es muchas veces sin querer: con algo escrito, el cuadro sigue ahí con todo.
#[test]
fn un_clic_fuera_no_se_lleva_lo_escrito() {
    let fuera = |rt: &mut Runtime<State>| {
        pulsar_en(rt, 12.0, ALTO - 12.0);
        asentar(rt);
    };
    let mut fallos = Vec::new();
    for (cuadro, nombrar) in cuadros_escritos() {
        // La paleta y un filtro se abren y se cierran sin pensar.
        if matches!(cuadro, Dialogo::Ordenes { .. } | Dialogo::Licencias { .. }) {
            continue;
        }
        let antes = format!("{cuadro:?}");
        let mut rt = escena("descargas", 1120.0);
        (rt.state.dialogo, rt.state.nombrar) = (Some(cuadro), nombrar);
        asentar(&mut rt);
        fuera(&mut rt);
        if rt.state.dialogo.is_none() {
            fallos.push(antes);
        }
    }
    assert!(fallos.is_empty(), "se cierran: {fallos:#?}");
    // Sin nada que perder se cierra como siempre.
    let mut rt = escena("descargas", 1120.0);
    rt.state.dialogo = Some(Dialogo::Ayuda);
    asentar(&mut rt);
    fuera(&mut rt);
    assert!(rt.state.dialogo.is_none());
}
