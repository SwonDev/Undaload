//! Lo que entra con movimiento se va igual de bien. Se abre y se cierra cada cosa y se mira fotograma a
//! fotograma: cuánto tarda en llegar, cuánto en irse y si algo da un salto por el camino.

use std::collections::HashMap;
use std::fmt::Write as _;

use super::*;
use crate::vista::movimiento::{FOTOGRAMA, abrir, estado_de};

/// Por debajo de esto no se percibe.
const SE_VE: f32 = 0.05;
/// En el primer fotograma tiene que quedar a la vista, como poco, esto de lo que se va.
const CASI_TODO: f32 = 0.25;
/// Un cambio ya ha acabado de sobra.
const TODO: usize = 48;

/// Cambia lo suyo entre la escena que lo tiene abierto y la que no: la primera vez cierra, y la segunda abre.
type Cambia = fn(&mut State, &mut State);

/// Una cosa que se abre y se cierra: cómo se llama, la escena que la tiene abierta, la que no, y qué va de una a otra.
type Caso = (&'static str, &'static str, &'static str, Cambia);

macro_rules! cambia {
    ($($campo:ident).+) => {
        |a, b| std::mem::swap(&mut a.$($campo).+, &mut b.$($campo).+)
    };
}

const CASOS: &[Caso] = &[
    (
        "ficha · Biblioteca, portadas",
        "biblioteca-ficha",
        "biblioteca-rejilla",
        cambia!(biblioteca.abierta),
    ),
    (
        "ficha · Biblioteca, lista",
        "biblioteca-ficha",
        "biblioteca-lista",
        |a, b| {
            a.preferencias.biblioteca.vista = crate::biblioteca::Vista::Lista;
            std::mem::swap(&mut a.biblioteca.abierta, &mut b.biblioteca.abierta);
        },
    ),
    ("ficha · Buscar", "detalle", "resultados", cambia!(abierto)),
    ("ficha · Juegos", "juego", "juegos", cambia!(abierto)),
    (
        "ficha · Explorar",
        "modelo",
        "explorar",
        cambia!(explorar.ficha),
    ),
    (
        "ficha · Descargas",
        "descarga-detalle",
        "descargas",
        cambia!(descarga_abierta),
    ),
    (
        "ficha · Música",
        "musica-una-cancion",
        "musica-canciones",
        cambia!(biblioteca.abierta),
    ),
    (
        "ficha · Compras",
        "compras-ficha",
        "compras",
        cambia!(compras.abierta),
    ),
    (
        "ficha · Compartir",
        "carpetas-de-otro",
        "carpetas-lista",
        cambia!(carpetas.abierta),
    ),
    (
        "ficha · Asistente",
        "asistente-ficha-al-lado",
        "asistente-es-esta",
        cambia!(abierto),
    ),
    ("cuadro", "anadir", "descargas", cambia!(dialogo)),
    ("cuadro · Ayuda", "ayuda", "descargas", cambia!(dialogo)),
    ("cuadro · Totales", "totales", "descargas", cambia!(dialogo)),
    ("⌘K", "paleta", "descargas", cambia!(dialogo)),
    (
        "menú contextual",
        "menu-bajando",
        "descargas",
        cambia!(menus),
    ),
    (
        "hoja de filtros",
        "filtrar-por-calidad",
        "resultados",
        cambia!(filtrando),
    ),
    (
        "sugerencias",
        "sugerencias",
        "resultados",
        cambia!(sugerencias),
    ),
    (
        "sugerencias · portada",
        "sugerencias-portada",
        "inicio",
        cambia!(sugerencias),
    ),
    ("web escrita", "web-escrita", "inicio", cambia!(web_escrita)),
    ("aviso", "descargas", "descargas", |a, _| {
        if a.aviso.take().is_none() {
            a.avisar(crate::state::Tono::Bien, "Enlace copiado");
        }
    }),
    (
        "barra de elegidas · Descargas",
        "elegidas",
        "descargas",
        cambia!(elegidas),
    ),
    (
        "barra de elegidas · Biblioteca",
        "biblioteca-elegidas",
        "biblioteca-rejilla",
        cambia!(biblioteca.elegidas),
    ),
    (
        "barra de marcados · Buscar",
        "resultados-marcados",
        "resultados",
        cambia!(marcados),
    ),
    (
        "barra de la música",
        "musica-barra",
        "musica-vacia",
        cambia!(musica.cola),
    ),
    ("música entera", "musica-entera", "musica", cambia!(viendo)),
    ("vídeo", "reproductor", "descargas", cambia!(viendo)),
    (
        "cola de la música",
        "musica-entera-cola",
        "musica-entera",
        |a, b| {
            std::mem::swap(&mut a.musica.panel, &mut b.musica.panel);
            std::mem::swap(&mut a.musica.panel_abierto, &mut b.musica.panel_abierto);
        },
    ),
    (
        "capítulos del vídeo",
        "cine-capitulos",
        "reproductor",
        |a, b| {
            std::mem::swap(&mut a.cine, &mut b.cine);
            std::mem::swap(&mut a.viendo, &mut b.viendo);
        },
    ),
    ("datos del vídeo", "cine-datos", "reproductor", |a, b| {
        std::mem::swap(&mut a.cine, &mut b.cine);
        std::mem::swap(&mut a.viendo, &mut b.viendo);
    }),
    ("cómic", "visor-comic", "descargas", cambia!(visor)),
    (
        "ajustes del cómic",
        "visor-comic-ajustes",
        "visor-comic",
        cambia!(visor),
    ),
    (
        "miniaturas del cómic",
        "visor-comic-miniaturas",
        "visor-comic",
        cambia!(visor),
    ),
    ("libro", "libro", "descargas", cambia!(visor)),
    ("índice del libro", "libro-indice", "libro", cambia!(visor)),
    ("letra del libro", "libro-letra", "libro", cambia!(visor)),
    ("imagen", "visor-imagen", "descargas", cambia!(visor)),
    (
        "color de la imagen",
        "visor-imagen-color",
        "visor-imagen",
        cambia!(visor),
    ),
    (
        "ficha del cómic",
        "visor-comic-ficha",
        "visor-comic",
        cambia!(visor),
    ),
    (
        "ficha de la imagen",
        "visor-imagen-ficha",
        "visor-imagen",
        cambia!(visor),
    ),
    (
        "guardar la imagen",
        "visor-imagen-guardar",
        "visor-imagen",
        cambia!(visor),
    ),
    (
        "recortar la imagen",
        "visor-imagen-recortar",
        "visor-imagen",
        cambia!(visor),
    ),
    (
        "buscar en el libro",
        "libro-buscar",
        "libro",
        cambia!(visor),
    ),
    (
        "apuntes del libro",
        "libro-apuntes",
        "libro",
        cambia!(visor),
    ),
    ("ficha del libro", "libro-ficha", "libro", cambia!(visor)),
    ("nota del libro", "libro-nota", "libro", cambia!(visor)),
    ("lateral", "descargas", "descargas", |a, _| {
        let abierto = a.lateral.is_open();
        a.lateral.set_open(!abierto);
    }),
    ("lateral asomado", "lateral-asomado", "descargas", |a, _| {
        a.asomado ^= true;
    }),
    ("conversaciones", "conversaciones", "asistente", |a, _| {
        a.conversaciones.a_la_vista ^= true;
    }),
    // La que empieza con ellas a la vista: en «resultados» están plegadas, y se mediría al revés.
    (
        "copias de una obra",
        "resultados-nombres",
        "resultados",
        |a, _| {
            let varias = a.grupos.iter().find(|g| g.copias.len() > 1);
            let clave = varias.expect("con copias").clave.clone();
            a.alternar_obra(&clave);
        },
    ),
    (
        "plegado de una ficha",
        "torrent-control",
        "torrent-control",
        |a, _| {
            let datos = crate::state::Plegado::Datos;
            if !a.desplegados.remove(&datos) {
                a.desplegados.insert(datos);
            }
        },
    ),
    ("modo tranquilo", "modo-tranquilo", "descargas", |a, _| {
        a.tranquilo ^= true
    }),
    ("soltar un archivo", "arrastrar", "descargas", |a, _| {
        a.arrastrando ^= true
    }),
    (
        "fila que se quita · Descargas",
        "descargas",
        "descargas",
        |a, b| {
            if a.transferencias.len() == b.transferencias.len() {
                a.transferencias.remove(1);
            } else {
                a.transferencias.clone_from(&b.transferencias);
            }
        },
    ),
    (
        "fila que se quita · Biblioteca",
        "biblioteca-rejilla",
        "biblioteca-rejilla",
        |a, b| {
            if a.biblioteca.entradas.len() == b.biblioteca.entradas.len() {
                let mut menos = a.biblioteca.entradas.to_vec();
                menos.remove(1);
                a.biblioteca.entradas = menos.into();
            } else {
                a.biblioteca.entradas = std::sync::Arc::clone(&b.biblioteca.entradas);
            }
        },
    ),
    (
        "escribir en la conversación · lo de Undine",
        "asistente",
        "asistente-vacio",
        |a, b| {
            std::mem::swap(&mut a.mensajes, &mut b.mensajes);
            std::mem::swap(&mut a.encargos, &mut b.encargos);
        },
    ),
];

/// Lo que se ve de cada elemento: dónde y cuánto.
type Vista = HashMap<String, ([f32; 4], f32)>;

fn lo_que_hay(rt: &Runtime<State>, ancho: f32) -> Vista {
    let elementos = rt.elements();
    let mut veces: HashMap<String, usize> = HashMap::new();
    elementos
        .iter()
        .filter(|e| e.visible[2] > 1.0 && e.visible[3] > 1.0)
        .filter(|e| e.visible[0] < ancho && e.visible[1] < ALTO)
        // Solo lo que se nota: letras, dibujos y piezas con cara.
        .filter(|e| e.text.is_some() || e.fill.a > 0.02 || e.trace_name.is_some())
        .map(|e| {
            let n = veces.entry(e.path.clone()).or_default();
            *n += 1;
            let clave = format!("{}#{n}{}", e.path, if e.exiting { " se va" } else { "" });
            (clave, (e.rect, e.opacity * e.layer_opacity))
        })
        .collect()
}

/// Lo que ha pasado en un cambio.
#[derive(Debug, Default)]
struct Medida {
    /// Elementos que se van, y en qué fotograma deja de verse el último.
    se_van: usize,
    ido: usize,
    /// Cuánto queda a la vista de lo que se va en el primer fotograma, de 0 a 1.
    al_empezar: f32,
    /// Elementos que llegan, y en qué fotograma están ya del todo.
    llegan: usize,
    llegado: usize,
    /// Lo que más se mueve en un fotograma algo que estaba y sigue, y qué es.
    salto: f32,
    cual: String,
}

fn medir(rt: &mut Runtime<State>, ancho: f32, cambio: impl FnOnce(&mut State)) -> Medida {
    let sin_marca = |k: &str| k.trim_end_matches(" se va").to_owned();
    let antes = lo_que_hay(rt, ancho);
    rt.update(|s, tx| {
        tx.animated();
        cambio(s);
    });
    let mut va = Vec::with_capacity(TODO);
    for _ in 0..TODO {
        rt.frame(FOTOGRAMA);
        va.push(lo_que_hay(rt, ancho));
    }
    let fin = va.last().cloned().unwrap_or_default();
    let mut m = Medida::default();
    let se_van: Vec<&String> = antes.keys().filter(|k| !fin.contains_key(*k)).collect();
    m.se_van = se_van.len();
    let visible = |v: &Vista, k: &str| {
        let suyo = v.get(k).or_else(|| v.get(&format!("{k} se va")));
        suyo.map_or(0.0, |(_, o)| *o)
    };
    for (n, v) in va.iter().enumerate() {
        let quedan = se_van.iter().filter(|k| visible(v, k) > SE_VE).count();
        if quedan > 0 {
            m.ido = n + 1;
        }
        if n == 0 && !se_van.is_empty() {
            m.al_empezar = quedan as f32 / se_van.len() as f32;
        }
    }
    let llegan: Vec<(&String, &([f32; 4], f32))> = fin
        .iter()
        .filter(|(k, _)| !antes.contains_key(*k))
        .collect();
    m.llegan = llegan.len();
    for (n, v) in va.iter().enumerate() {
        let falta = llegan.iter().any(|(k, (donde, o))| {
            v.get(*k).is_none_or(|(d, oo)| {
                (o - oo).abs() > SE_VE || (0..4).any(|i| (d[i] - donde[i]).abs() > 1.0)
            })
        });
        if falta {
            m.llegado = n + 1;
        }
    }
    let mut anterior = &antes;
    for v in &va {
        for (k, (d, o)) in v {
            if k.ends_with(" se va") || *o <= SE_VE {
                continue;
            }
            let Some((d0, o0)) = anterior.get(&sin_marca(k)) else {
                continue;
            };
            let salto = (d[0] - d0[0]).abs().max((d[1] - d0[1]).abs());
            if *o0 > SE_VE && salto > m.salto {
                m.salto = salto;
                m.cual = k.rsplit('/').take(3).collect::<Vec<_>>().join(" < ");
            }
        }
        anterior = v;
    }
    m
}

/// Lo que se va de golpe a propósito, y por qué.
const DE_GOLPE: &[(&str, &str)] = &[
    (
        "soltar un archivo",
        "entra igual: a medio fundir se leería a la vez que lo de debajo",
    ),
    (
        "modo tranquilo",
        "no abre nada: cambia el color de su botón",
    ),
    ("⌘K", "se usa sin parar con el teclado"),
];

/// Escribe la tabla en `UNDALOAD_MEDIDAS`, si se pide, y no deja que nada que entre con movimiento se vaya de golpe.
#[test]
fn lo_que_entra_bien_se_va_igual_de_bien() {
    let mut tabla = String::from(
        "cosa\tancho\tllega (fotogramas)\tse va (fotogramas)\tqueda en el primero\tsalto al abrir\tsalto al cerrar\tqué salta al cerrar\n",
    );
    let mut bruscas = Vec::new();
    let solo = std::env::var("UNDALOAD_SOLO").ok();
    for &(que, abierta, cerrada, cambia) in CASOS {
        if solo.as_deref().is_some_and(|solo| !que.contains(solo)) {
            continue;
        }
        let ancho = 1280.0;
        let mut rt = abrir(abierta, ancho, false);
        let mut otra = estado_de(cerrada);
        // Una vuelta entera antes: la primera vez hay cosas que se montan.
        medir(&mut rt, ancho, |s| cambia(s, &mut otra));
        let abre = medir(&mut rt, ancho, |s| cambia(s, &mut otra));
        let cierra = medir(&mut rt, ancho, |s| cambia(s, &mut otra));
        _ = writeln!(
            tabla,
            "{que}\t{ancho}\t{}\t{}\t{:.0} %\t{:.0}\t{:.0}\t{}",
            abre.llegado,
            cierra.ido,
            cierra.al_empezar * 100.0,
            abre.salto,
            cierra.salto,
            cierra.cual,
        );
        let a_proposito = DE_GOLPE.iter().any(|(cual, _)| *cual == que);
        // Que quede algo por irse no basta: puede ser el botón que lo abrió, y no lo que se ha cerrado.
        let de_golpe = cierra.ido < 2 || cierra.al_empezar < CASI_TODO;
        if !a_proposito && abre.llegado > 2 && cierra.se_van > 0 && de_golpe {
            bruscas.push(format!(
                "{que}: llega en {} y se va en {}, con el {:.0} % en el primero",
                abre.llegado,
                cierra.ido,
                cierra.al_empezar * 100.0
            ));
        }
    }
    if let Some(donde) = std::env::var_os("UNDALOAD_MEDIDAS") {
        std::fs::write(donde, &tabla).expect("se escribe la tabla");
    }
    assert!(bruscas.is_empty(), "{}\n{tabla}", bruscas.join("\n"));
}

/// La ficha y la lista van pegadas todo el camino, también si se vuelve a abrir a medias, y ninguna pisa a la otra. Las
/// portadas salen de donde se las veía: nada da un salto en el primer fotograma.
#[test]
fn la_ficha_se_recoge_y_la_rejilla_crece_con_ella() {
    let mut rt = abrir("biblioteca-ficha", 1280.0, false);
    let abierta = rt.state.biblioteca.abierta.clone();
    let caja = |rt: &Runtime<State>, clave: &str| {
        let suyos = rt.elements();
        let suyo = suyos.iter().rfind(|e| e.key.as_deref() == Some(clave));
        suyo.map(|e| e.rect)
    };
    let casillas = |rt: &Runtime<State>| -> HashMap<String, [f32; 4]> {
        rt.elements()
            .iter()
            .filter(|e| e.role == "option" && e.visible[2] > 1.0 && e.visible[3] > 1.0)
            .map(|e| (e.path.clone(), e.rect))
            .collect()
    };
    let mut antes = casillas(&rt);
    let mut ancho = caja(&rt, "lista-al-lado").expect("está")[2];
    // Se cierra, se abre a medias, se cierra a medias y se deja acabar.
    for (abre, fotogramas) in [(false, 5), (true, 4), (false, 30)] {
        let suya = abierta.clone().filter(|_| abre);
        rt.update(move |s, tx| {
            tx.animated();
            s.biblioteca.abierta = suya;
        });
        for n in 0..fotogramas {
            rt.frame(FOTOGRAMA);
            let caso = format!("abrir {abre}, {n}");
            let [x, _, w, _] = caja(&rt, "lista-al-lado").expect("está");
            if let Some(ficha) = caja(&rt, "columna-detalle") {
                let hueco = ficha[0] - (x + w);
                assert!((-0.6..14.6).contains(&hueco), "{caso}: hueco de {hueco}");
            }
            assert!(
                (w - ancho).abs() < 110.0,
                "{caso}: la lista salta de {ancho} a {w}"
            );
            ancho = w;
            let ahora = casillas(&rt);
            for (cual, [x, y, ..]) in &ahora {
                if let Some([x0, y0, ..]) = antes.get(cual) {
                    // La que cambia de fila no cruza la rejilla: sigue la cinta y asoma por el otro lado.
                    if (y - y0).abs() > 120.0 {
                        continue;
                    }
                    assert!((x - x0).abs() < 90.0, "{caso}: {cual} salta de {x0} a {x}");
                }
            }
            // Y ninguna pisa a otra.
            let cajas: Vec<[f32; 4]> = ahora.values().copied().collect();
            for (i, a) in cajas.iter().enumerate() {
                for b in &cajas[i + 1..] {
                    let comun =
                        [0, 1].map(|e| (a[e] + a[e + 2]).min(b[e] + b[e + 2]) - a[e].max(b[e]));
                    assert!(
                        comun[0] < 1.5 || comun[1] < 1.5,
                        "{caso}: {a:?} pisa a {b:?}"
                    );
                }
            }
            antes = ahora;
        }
    }
    assert!(
        caja(&rt, "columna-detalle").is_none(),
        "la ficha no se ha ido"
    );
}

/// Las novedades de Descargas llevan otras columnas con la ficha y sin ella: al cerrarla, nada de una fila cruza por encima
/// de lo demás.
#[test]
fn al_cerrar_la_ficha_de_una_novedad_nada_se_pisa() {
    let mut rt = abrir("descargas-ficha-de-novedad", 1280.0, false);
    assert!(rt.state.abierto.is_some(), "no hay ninguna abierta");
    rt.update(|s, tx| {
        tx.animated();
        s.abierto = None;
    });
    for n in 0..30 {
        rt.frame(FOTOGRAMA);
        let elementos = rt.elements();
        let suyas: Vec<_> = elementos
            .iter()
            .filter(|e| e.path.contains("novedad-") && !e.exiting && e.opacity > 0.3)
            .filter(|e| e.text.is_some() || e.role == "button")
            .filter(|e| e.visible[2] > 1.0 && e.visible[3] > 1.0)
            .collect();
        assert!(suyas.len() > 4, "{n}: no hay novedades a la vista");
        for (i, a) in suyas.iter().enumerate() {
            for b in &suyas[i + 1..] {
                // Un botón lleva dentro lo suyo.
                if a.path.starts_with(&b.path) || b.path.starts_with(&a.path) {
                    continue;
                }
                let [a_en, b_en] = [a.visible, b.visible];
                let comun = [0, 1].map(|e| {
                    (a_en[e] + a_en[e + 2]).min(b_en[e] + b_en[e + 2]) - a_en[e].max(b_en[e])
                });
                assert!(
                    comun[0] < 1.5 || comun[1] < 1.5,
                    "{n}: {} {:?} pisa a {} {:?}",
                    a.path,
                    a.text,
                    b.path,
                    b.text
                );
            }
        }
    }
}
