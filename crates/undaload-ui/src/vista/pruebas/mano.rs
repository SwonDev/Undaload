//! Lo que hace que todas las pantallas parezcan de la misma mano: qué manda, dónde va cada botón y que nada tape
//! lo que se lee. Se mira en todas las escenas, para que una pantalla nueva no se salga de la regla.

use rune::Color;

use super::*;
use crate::state::Tono;
use crate::theme::{Tokens, Vista};

/// Repasa todas las escenas, o solo las de `UNDALOAD_ESCENA`, repartidas en unos cuantos hilos.
pub(super) fn en_todas(mirar: impl Fn(&str) -> Vec<String> + Sync) {
    let solo = std::env::var("UNDALOAD_ESCENA").unwrap_or_default();
    let pedidas: Vec<&str> = solo.split(',').filter(|n| !n.is_empty()).collect();
    let hay: Vec<&str> = ESCENAS
        .iter()
        .map(|(nombre, _)| *nombre)
        .filter(|nombre| pedidas.is_empty() || pedidas.contains(nombre))
        .collect();
    assert!(!hay.is_empty(), "no hay ninguna escena de «{solo}»");
    let hilos = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
    let fallos: Vec<String> = std::thread::scope(|ambito| {
        let (hay, mirar) = (&hay, &mirar);
        let tandas: Vec<_> = (0..hilos)
            .map(|hilo| {
                ambito.spawn(move || {
                    let suyas = hay.iter().skip(hilo).step_by(hilos);
                    suyas.flat_map(|nombre| mirar(nombre)).collect::<Vec<_>>()
                })
            })
            .collect();
        tandas
            .into_iter()
            .flat_map(|t| t.join().expect("el repaso no entra en pánico"))
            .collect()
    });
    assert!(
        fallos.is_empty(),
        "{} casos:\n{}",
        fallos.len(),
        fallos.join("\n")
    );
}

/// Lo que de verdad se ve de un elemento, sin lo que recorta lo que se desplaza.
fn se_ve(e: &ElementInfo) -> bool {
    a_la_vista(e) && e.visible[2] > 1.0 && e.visible[3] > 1.0
}

fn se_pisan(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] + 1.0 < b[0] + b[2]
        && b[0] + 1.0 < a[0] + a[2]
        && a[1] + 1.0 < b[1] + b[3]
        && b[1] + 1.0 < a[1] + a[3]
}

fn de_quien(e: &ElementInfo) -> String {
    let dicho = e.text.as_ref().or(e.accessible_name.as_ref());
    dicho.unwrap_or(&e.path).chars().take(60).collect()
}

/// Lo del panel que se lee o se pulsa y queda debajo de un aviso o de la barra de la música.
fn tapado(rt: &Runtime<State>) -> Vec<String> {
    let elementos = rt.elements();
    let con = |clave: &str| {
        elementos
            .iter()
            .find(|e| e.key.as_deref() == Some(clave) && !e.exiting)
    };
    let Some(panel) = con("panel-vivo") else {
        return Vec::new();
    };
    let dentro = format!("{}/", panel.path);
    let dentro = dentro.as_str();
    [
        "aviso-abajo",
        "barra-musica",
        "barra-de-elegidas",
        "barra-elegidas",
    ]
    .into_iter()
    .filter_map(con)
    .flat_map(|flota| {
        let propio = format!("{}/", flota.path);
        elementos
            .iter()
            .filter(move |e| {
                e.path.starts_with(dentro)
                    && e.path != flota.path
                    && !e.path.starts_with(&propio)
                    && se_ve(e)
            })
            .filter(|e| e.text.is_some() || e.role == "button")
            .filter(|e| se_pisan(e.visible, flota.rect))
            .map(|e| {
                let quien = flota.key.as_deref().unwrap_or_default();
                format!("«{quien}» tapa «{}»", de_quien(e))
            })
    })
    .collect()
}

/// Ni un aviso ni la barra de la música tapan nada de lo que hay en el panel, sea la pantalla que sea.
#[test]
fn nada_de_lo_que_flota_tapa_lo_que_se_lee() {
    en_todas(|nombre| {
        let mut fallos = Vec::new();
        for ancho in [1120.0, 390.0] {
            let mut rt = escena(nombre, ancho);
            // Con un cuadro, el vídeo o un visor delante, el panel no se está leyendo.
            if rt.state.dialogo.is_some() || crate::vista::tapada(&rt.state) {
                continue;
            }
            if rt.state.aviso.is_none() {
                rt.state.avisar_de(
                    Tono::Mal(crate::errores::Sujeto::LaApp),
                    "3 de 97 no se han podido añadir",
                    "En la lista está el motivo de cada uno",
                );
                asentar(&mut rt);
            }
            let suyos = tapado(&rt).into_iter().take(3);
            fallos.extend(suyos.map(|f| format!("{nombre} a {ancho:.0}: {f}")));
        }
        fallos
    });
}

/// La portada de Buscar es la excepción de arriba: ahí un aviso no mueve nada.
#[test]
fn un_aviso_no_mueve_la_portada() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("inicio", ancho);
        let donde = |rt: &Runtime<State>| -> Vec<(String, [f32; 4])> {
            let dentro = rt.elements().into_iter();
            dentro
                .filter(|e| e.path.contains("panel-vivo/") && a_la_vista(e))
                .map(|e| (e.path, e.rect))
                .collect()
        };
        let antes = donde(&rt);
        rt.state.avisar(Tono::Bien, "Copiado");
        asentar(&mut rt);
        assert_eq!(donde(&rt), antes, "a {ancho}");
    }
}

fn parecidos(a: Color, b: Color) -> bool {
    let cerca = |x: f32, y: f32| (x - y).abs() < 0.02;
    cerca(a.r, b.r) && cerca(a.g, b.g) && cerca(a.b, b.b) && cerca(a.a, b.a)
}

/// Una acción principal por pantalla. Un cuadro cuenta aparte de lo que tiene debajo.
#[test]
fn hay_un_solo_boton_lleno_por_pantalla() {
    let lleno = Tokens::para(true, Vista::default()).accent_fill;
    en_todas(|nombre| {
        let mut fallos = Vec::new();
        for ancho in [1120.0, 390.0] {
            let rt = escena(nombre, ancho);
            let elementos = rt.elements();
            let cuadros: Vec<String> = elementos
                .iter()
                .filter(|e| e.role == "dialog" && !e.exiting)
                .map(|e| format!("{}/", e.path))
                .collect();
            let mut por_capa = std::collections::BTreeMap::<&str, Vec<String>>::new();
            for e in &elementos {
                let es_boton = e.role == "button" && !e.disabled && !e.inert;
                if !es_boton || !se_ve(e) || !e.effective_fill.is_some_and(|c| parecidos(c, lleno))
                {
                    continue;
                }
                let capa = cuadros.iter().find(|c| e.path.starts_with(*c));
                por_capa
                    .entry(capa.map_or("la pantalla", String::as_str))
                    .or_default()
                    .push(de_quien(e));
            }
            for (capa, botones) in por_capa {
                if botones.len() > 1 {
                    fallos.push(format!("{nombre} a {ancho:.0}, en {capa}: {botones:?}"));
                }
            }
        }
        fallos
    });
}

/// En una fila, lo que la quita va siempre al final: nadie pulsa la equis creyendo que es otra cosa.
#[test]
fn la_equis_es_siempre_la_ultima_de_su_fila() {
    const QUITAN: [&str; 5] = ["Quitar ", "Dejar de ", "Cancelar ", "Descartar ", "Cerrar "];
    en_todas(|nombre| {
        let mut fallos = Vec::new();
        for ancho in [1120.0, 390.0] {
            let rt = escena(nombre, ancho);
            let elementos = rt.elements();
            let filas = elementos
                .iter()
                .filter(|e| e.role == "listitem" && se_ve(e));
            for fila in filas {
                let dentro = format!("{}/", fila.path);
                // Los de un solo dibujo: son cuadrados.
                let iconos: Vec<&ElementInfo> = elementos
                    .iter()
                    .filter(|e| e.path.starts_with(&dentro) && e.role == "button" && a_la_vista(e))
                    .filter(|e| (e.rect[2] - e.rect[3]).abs() < 1.0 && e.rect[2] < 44.0)
                    .collect();
                for equis in &iconos {
                    let dicho = equis.accessible_name.as_deref().unwrap_or_default();
                    // El corazón de una favorita también «quita», pero no es una equis.
                    if dicho.ends_with("de favoritas")
                        || !QUITAN.iter().any(|q| dicho.starts_with(q))
                    {
                        continue;
                    }
                    let detras = iconos.iter().find(|e| {
                        (e.rect[1] - equis.rect[1]).abs() < 8.0 && e.rect[0] > equis.rect[0] + 1.0
                    });
                    if let Some(otro) = detras {
                        let otro = de_quien(otro);
                        fallos.push(format!(
                            "{nombre} a {ancho:.0}: «{otro}» va detrás de «{dicho}»"
                        ));
                    }
                }
            }
        }
        fallos
    });
}

/// Mientras el asistente busca o piensa, el agua se agita pero no sube por detrás de lo que se está leyendo.
#[test]
fn el_agua_no_pasa_por_detras_de_la_conversacion() {
    for ancho in [1120.0, 390.0] {
        for nombre in [
            "asistente",
            "asistente-obra",
            "asistente-obra-llegando",
            "asistente-plan",
        ] {
            let mut rt = escena(nombre, ancho);
            for pensando in [false, true] {
                rt.state.pensando = pensando;
                asentar(&mut rt);
                let nivel = crate::vista::mar(&rt.state).map_or(0.0, crate::vista::Mar::nivel);
                let panel = donde(&rt, "panel-vivo");
                let abajo = rt
                    .elements()
                    .iter()
                    .filter(|e| e.path.contains("/mensajes/") && e.text.is_some() && se_ve(e))
                    .map(|e| e.visible[1] + e.visible[3])
                    .fold(0.0, f32::max);
                assert!(
                    abajo > 0.0 && abajo <= panel[1] + panel[3] - nivel + 4.0,
                    "{nombre} a {ancho} (piensa: {pensando}): se lee hasta {abajo} y hay {nivel} de agua"
                );
            }
        }
    }
}

/// Y en ninguna otra pantalla la orilla pasa por detrás de lo que hay encima. La portada tiene su propio dibujo,
/// y el redactor del asistente flota sobre el agua a propósito.
#[test]
fn la_orilla_queda_debajo_de_lo_que_se_lee() {
    use crate::vista::Mar;
    en_todas(|nombre| {
        let mut fallos = Vec::new();
        for ancho in [1120.0, 390.0] {
            let rt = escena(nombre, ancho);
            let s = &rt.state;
            let portada = s.pantalla == Pantalla::Buscar && s.busqueda.is_none();
            if portada || s.dialogo.is_some() || crate::vista::tapada(s) {
                continue;
            }
            let elementos = rt.elements();
            let agua = elementos.iter().find(|e| e.key.as_deref() == Some("agua"));
            // Más alta que la orilla es la de una pantalla vacía, que lleva su mensaje encima.
            let hay = |e: &&ElementInfo| e.rect[3] > 1.0 && e.rect[3] <= Mar::Orilla.nivel() + 1.0;
            let Some(agua) = agua.filter(hay) else {
                continue;
            };
            // El agua acaba donde empieza la ficha de al lado: detrás de sus datos no hay, aunque lleguen más abajo.
            let [x, desde, ancha, _] = agua.rect;
            let debajo = elementos
                .iter()
                .filter(|e| e.path.contains("panel-vivo/") && !e.path.contains("/redactor/"))
                .filter(|e| e.text.is_some() && se_ve(e))
                .find(|e| {
                    e.visible[1] + e.visible[3] > desde + 4.0 && e.visible[0] < x + ancha - 1.0
                });
            if let Some(e) = debajo {
                fallos.push(format!(
                    "{nombre} a {ancho:.0}: hay agua detrás de «{}»",
                    de_quien(e)
                ));
            }
        }
        fallos
    });
}

/// Abrir una carpeta no cambia de sitio ni de orden los tres botones de Compartir.
#[test]
fn los_botones_de_compartir_no_saltan_al_abrir_una() {
    let sitios = |nombre: &str| {
        let rt = escena(nombre, 1120.0);
        ["compartir-carpeta", "compartir-archivo", "abrir-invitacion"].map(|clave| {
            let [x, y, ..] = donde(&rt, clave);
            [x, y]
        })
    };
    let (cerrada, abierta) = (sitios("carpetas-lista"), sitios("carpetas-en-marcha"));
    assert!(cerrada[0][0] < cerrada[1][0] && cerrada[1][0] < cerrada[2][0]);
    for (antes, despues) in cerrada.iter().zip(abierta) {
        assert!(
            (antes[1] - despues[1]).abs() < 1.0,
            "{cerrada:?} {abierta:?}"
        );
    }
    assert!(abierta[0][0] < abierta[1][0]);
}

/// Y el botón de cada fila va dentro de ella, también cuando está elegida.
#[test]
fn el_boton_de_una_carpeta_va_dentro_de_su_fila() {
    let rt = escena("carpetas-en-marcha", 1120.0);
    let elementos = rt.elements();
    let botones: Vec<&ElementInfo> = elementos
        .iter()
        .filter(|e| {
            let clave = e.key.as_deref().unwrap_or_default();
            clave.starts_with("parar-carpeta-") && se_ve(e)
        })
        .collect();
    assert!(!botones.is_empty());
    let pintada = elementos.iter().any(|fila| {
        let clave = fila.key.as_deref().unwrap_or_default();
        let dentro = format!("{}/", fila.path);
        clave.starts_with("carpeta-")
            && fila.effective_fill.is_some_and(|c| c.a > 0.0)
            && botones.iter().any(|b| b.path.starts_with(&dentro))
    });
    assert!(pintada, "la señal de elegida deja fuera su botón");
}

/// Una sola puerta a Compartir: arriba en una ventana normal y en «Más» en una estrecha.
#[test]
fn compartir_tiene_una_sola_puerta() {
    for nombre in ["carpetas-lista", "descargas"] {
        let rt = escena(nombre, 1120.0);
        let puertas = rt
            .elements()
            .into_iter()
            .filter(|e| se_ve(e) && !e.path.contains("panel-vivo"))
            .filter(|e| e.text.as_deref() == Some("Compartir"))
            .count();
        assert_eq!(puertas, 1, "{nombre}");
    }
}

/// En estrecho los apartados de la Biblioteca van en una tira: la del que se mira queda a la vista.
#[test]
fn la_tira_de_la_biblioteca_ensena_donde_se_esta() {
    let mut rt = escena("despejar", 390.0);
    super::seguir(&mut rt);
    let [x, _, ancho, _] = donde(&rt, "tira-sitio-espacio");
    assert!(x >= 0.0 && x + ancho <= 390.0, "{x} {ancho}");
}

/// Ningún cuadro echa de la ventana su título, su equis ni sus botones: si no cabe, cede lo de en medio. En la ventana
/// más estrecha y con la letra más grande, que es donde pasaba.
#[test]
fn todos_los_cuadros_caben_con_la_letra_grande() {
    const ALTO: f32 = 780.0;
    en_todas(|nombre| {
        let preparar = ESCENAS
            .iter()
            .find(|(n, _)| *n == nombre)
            .expect("escena")
            .1;
        let mut rt = App::new(crate::app_spec_aislada())
            .headless_runtime((390.0, ALTO), Env::new(true, 1.0));
        rt.set_system_text_scale(1.6);
        preparar(&mut rt.state);
        if rt.state.dialogo.is_none() {
            return Vec::new();
        }
        asentar(&mut rt);
        let elementos = rt.elements();
        let Some(cuadro) = elementos
            .iter()
            .find(|e| e.key.as_deref() == Some("dialogo") && !e.exiting)
        else {
            return Vec::new();
        };
        let mut fallos = Vec::new();
        let [x, y, ancho, alto] = cuadro.rect;
        if y < 0.0 || y + alto > ALTO + 0.5 {
            fallos.push(format!("{nombre}: va de {y:.0} a {:.0}", y + alto));
        }
        // Un botón cortado por un lado no se lee ni se ve entero.
        let dentro = format!("{}/", cuadro.path);
        let salen = elementos.iter().filter(|e| {
            e.path.starts_with(&dentro)
                && e.role == "button"
                && a_la_vista(e)
                && (e.rect[0] < x - 0.5 || e.rect[0] + e.rect[2] > x + ancho + 0.5)
        });
        fallos.extend(salen.map(|e| format!("{nombre}: se sale «{}»", de_quien(e))));
        fallos
    });
}

/// Una opción cortada no se distingue de la de al lado: «1,… 2,…». En la ventana más estrecha, con cada letra y en los
/// tres idiomas, todas las de todos los grupos se leen enteras.
#[test]
fn ninguna_opcion_de_un_grupo_sale_cortada() {
    use crate::apariencia::Letra;
    use undaload_idioma::Idioma;
    let en_un_grupo = |e: &ElementInfo| e.path.contains("/segment");
    en_todas(|nombre| {
        // Montarla con cada letra y en cada idioma cuesta: solo las que tienen algún grupo.
        if !escena(nombre, 390.0).elements().iter().any(en_un_grupo) {
            return Vec::new();
        }
        let mut mal = Vec::new();
        for idioma in Idioma::TODOS {
            undaload_idioma::con(idioma, || {
                let mut rt = escena(nombre, 390.0);
                for letra in Letra::TODAS {
                    rt.state.apariencia.letra = letra;
                    asentar(&mut rt);
                    for e in rt.elements().iter().filter(|e| en_un_grupo(e)) {
                        let fuera = se_ve(e) && e.rect[0] + e.rect[2] > 390.5;
                        if e.text_cut || fuera {
                            mal.push(format!(
                                "{nombre} {idioma:?} {letra:?}: «{}» en {:?}",
                                de_quien(e),
                                e.rect
                            ));
                        }
                    }
                }
            });
        }
        mal
    });
}

/// Subtítulos y audiodescripción están a un toque al lado del sonido en cualquier ventana, y ningún mando del vídeo ni
/// ningún panel suyo se sale de ella o tapa a los demás. En la más pequeña, con cada letra y en los tres idiomas.
#[test]
fn los_mandos_del_video_caben_en_la_ventana_mas_pequena() {
    use undaload_idioma::Idioma;
    const VENTANA: (f32, f32) = crate::apariencia::LO_JUSTO;
    const PANELES: [&str; 4] = [
        "lista-de-detras",
        "traer-subtitulos",
        "panel-subtitulos",
        "panel-imagen",
    ];
    let mirar = |nombre: &str, letra: f32| {
        let mut rt =
            App::new(crate::app_spec_aislada()).headless_runtime(VENTANA, Env::new(true, 1.0));
        rt.set_system_text_scale(letra);
        ESCENAS
            .iter()
            .find(|(n, _)| *n == nombre)
            .expect("escena")
            .1(&mut rt.state);
        asentar(&mut rt);
        let mut mal = Vec::new();
        let elementos = rt.elements();
        let mandos = donde(&rt, "controles");
        for e in elementos.iter().filter(|e| a_la_vista(e)) {
            let suyo = e.path.contains("/controles/") && e.role == "button";
            let clave = e.key.as_deref().unwrap_or_default();
            let panel = PANELES.contains(&clave);
            let [x, y, ancho, alto] = e.rect;
            let fuera =
                x < -0.5 || x + ancho > VENTANA.0 + 0.5 || y < -0.5 || y + alto > VENTANA.1 + 0.5;
            if (suyo || panel) && fuera {
                mal.push(format!(
                    "{nombre} a {letra}: se sale «{}», {:?}",
                    de_quien(e),
                    e.rect
                ));
            }
            if panel && y + alto > mandos[1] + 0.5 {
                mal.push(format!("{nombre} a {letra}: «{clave}» tapa los mandos"));
            }
        }
        for clave in [
            "pausa-video",
            "silencio",
            "con-subtitulos",
            "pantalla-completa",
        ] {
            if con_clave(&rt, clave).is_none() {
                mal.push(format!("{nombre} a {letra}: falta «{clave}»"));
            }
        }
        if nombre == "cine-descripcion" && con_clave(&rt, "con-descripcion").is_none() {
            mal.push(format!("a {letra} falta la audiodescripción"));
        }
        mal
    };
    let mut mal = Vec::new();
    for idioma in Idioma::TODOS {
        undaload_idioma::con(idioma, || {
            for letra in [1.0, 1.25, 1.5] {
                for nombre in [
                    "reproductor",
                    "cine-descripcion",
                    "cine-lista",
                    "cine-traer-sin-cuenta",
                    "cine-subtitulos-disco",
                    "cine-imagen",
                ] {
                    mal.extend(mirar(nombre, letra));
                }
            }
        });
    }
    assert!(mal.is_empty(), "{}", mal.join("\n"));
}

/// Lo que cede su sitio en la barra del vídeo sigue estando: el botón «Más opciones» sale cuando falta algo, y solo
/// entonces.
#[test]
fn lo_que_no_cabe_en_la_barra_del_video_esta_en_mas_opciones() {
    let boton = crate::reproduccion::ceder::BOTON;
    let rt = escena("reproductor", 1120.0);
    assert!(con_clave(&rt, boton).is_none());
    assert!(con_clave(&rt, "sacar-flotante").is_some());
    let mut rt = escena("reproductor", 390.0);
    rt.set_system_text_scale(1.5);
    asentar(&mut rt);
    assert!(con_clave(&rt, "sacar-flotante").is_none());
    assert!(con_clave(&rt, boton).is_some());
}

/// Las columnas de los resultados están donde estaban: hacerle sitio a un botón corría 4 puntos todas las de su izquierda.
#[test]
fn las_columnas_de_los_resultados_no_se_corren() {
    for ancho in [1512.0, 1120.0] {
        let rt = escena("resultados", ancho);
        let acaba = |clave: &str| {
            let [x, _, w, _] = donde(&rt, clave);
            x + w
        };
        // Lo que mide la del tamaño y el hueco que la separa.
        let pasos = acaba("cabecera-filtrar-tamano") - acaba("cabecera-filtrar-gente");
        assert_eq!(pasos, 82.0, "a {ancho}");
    }
}

/// Con la letra más grande y en la ventana estrecha, lo que dice cuándo y de quién es se lee entero, y la carátula deja
/// su sitio a la cabecera.
#[test]
fn en_estrecho_no_se_corta_lo_que_se_viene_a_leer() {
    use undaload_idioma::Idioma;
    let mut mal = Vec::new();
    for idioma in Idioma::TODOS {
        undaload_idioma::con(idioma, || {
            for letra in [1.0, 1.5] {
                let montar = |nombre: &str| {
                    let mut rt = escena(nombre, 390.0);
                    rt.set_system_text_scale(letra);
                    asentar(&mut rt);
                    rt
                };
                let rt = montar("noche");
                for e in rt.elements().iter().filter(|e| {
                    e.path.contains("/cita-") && e.text_cut && a_la_vista(e) && e.role != "button"
                }) {
                    mal.push(format!("{idioma:?} {letra}: «{}»", de_quien(e)));
                }
                let rt = montar("musica-libro");
                for e in rt
                    .elements()
                    .iter()
                    .filter(|e| e.path.contains("/de-quien-es/") && e.text_cut)
                {
                    mal.push(format!("{idioma:?} {letra}: «{}»", de_quien(e)));
                }
                assert!(con_clave(&rt, "de-quien-es").is_some());
                let rt = montar("musica-entera");
                let cabecera = donde(&rt, "cabecera-reproductor");
                let caratula = donde(&rt, "caratula-grande");
                if caratula[1] < cabecera[1] + cabecera[3] - 0.5 {
                    mal.push(format!("{idioma:?} {letra}: la carátula pisa la cabecera"));
                }
            }
        });
    }
    assert!(mal.is_empty(), "{}", mal.join("\n"));
}

/// Lo pequeño se pulsa en 24 puntos, y en su fila ocupa los 20 de siempre: los nombres del lateral no se encogen.
#[test]
fn los_botones_de_24_no_empujan_a_los_de_al_lado() {
    let rt = escena("descargas", 1120.0);
    let elementos = rt.elements();
    let de = |clave: &str| {
        let e = elementos.iter().find(|e| e.key.as_deref() == Some(clave));
        e.unwrap_or_else(|| panic!("no está «{clave}»"))
    };
    let (fila, nombre) = (de("fila-reciente-Nina Simone"), de("reciente-Nina Simone"));
    let quitar = elementos
        .iter()
        .find(|e| e.role == "button" && e.path.starts_with(&fila.path) && e.path != nombre.path)
        .expect("la equis");
    assert!(
        (fila.rect[2] - nombre.rect[2] - 20.0).abs() < 0.5,
        "{:?}",
        nombre.rect
    );
    assert!(quitar.rect[2] >= 24.0, "{:?}", quitar.rect);
}
