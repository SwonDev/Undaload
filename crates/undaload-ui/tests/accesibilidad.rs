//! El árbol que oye un lector de pantalla, en todas las escenas y en los dos anchos: ningún control
//! sin nombre ni dos iguales que no se distingan.

use undaload_encierro as _;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use rune::rune_a11y::{Node, NodeId, Role};
use rune::{A11yAuditOptions, A11yAuditRule, ElementInfo, Env, Key, KeyEvent, Runtime};
use serde_json::Value;
use undaload_ui::escenas::{self, ESCENAS};
use undaload_ui::state::State;

/// Lo que se puede pulsar, escribir o mover.
const CONTROLES: [&str; 11] = [
    "button",
    "link",
    "checkbox",
    "switch",
    "radio",
    "textbox",
    "textinput",
    "combobox",
    "menuitem",
    "slider",
    "tab",
];
const ANCHOS: [(f32, f32); 2] = [(1120.0, 740.0), (390.0, 780.0)];

fn montar(escena: fn(&mut State), ancho: (f32, f32)) -> Runtime<State> {
    let mut rt = undaload_ui::app_aislada().headless_runtime(ancho, Env::new(true, 1.0));
    escena(&mut rt.state);
    for i in 0..4 {
        rt.frame(f64::from(i) * 0.05);
    }
    rt
}

fn elementos(rt: &Runtime<State>) -> Vec<(String, String, String)> {
    let arbol: Vec<Value> = serde_json::from_str(&rt.a11y_json()).expect("árbol");
    let texto = |e: &Value, clave: &str| e[clave].as_str().unwrap_or_default().to_owned();
    arbol
        .iter()
        // Las acciones de una fila («Pausar», «Quitar») salen aquí como botones, y con un botón se comparan nombres que no se
        // confunden: en VoiceOver se eligen en el rotor de su fila, que dice cuál es.
        .filter(|e| e["ca"].is_null())
        .map(|e| (texto(e, "k"), texto(e, "p"), texto(e, "t")))
        .collect()
}

/// Con un diálogo delante solo cuenta lo suyo: lo de debajo no se alcanza.
fn a_mano(todos: Vec<(String, String, String)>) -> Vec<(String, String, String)> {
    let dialogo = todos
        .iter()
        .rev()
        .find(|(k, _, _)| k == "dialog")
        .map(|(_, p, _)| p.clone());
    match dialogo {
        Some(dialogo) => todos
            .into_iter()
            .filter(|(_, p, _)| p.starts_with(&dialogo))
            .collect(),
        None => todos,
    }
}

/// Reparte el trabajo en cuatro hilos: de una en una, las escenas tardan minutos.
fn repartir<T: Sync>(casos: &[T], mirar: impl Fn(&T) -> Vec<String> + Sync) -> Vec<String> {
    let siguiente = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|hilos| {
        let trabajos: Vec<_> = (0..4)
            .map(|_| {
                hilos.spawn(|| {
                    let mut fallos = Vec::new();
                    while let Some(caso) =
                        casos.get(siguiente.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                    {
                        fallos.extend(mirar(caso));
                    }
                    fallos
                })
            })
            .collect();
        trabajos
            .into_iter()
            .flat_map(|t| t.join().expect("escena"))
            .collect()
    })
}

/// Los textos que empiezan dentro de la ventana, o de una portada, y acaban fuera. Lo que se pulsa no cuenta: las tiras de
/// botones se desplazan de lado. Tampoco lo que se desliza así, como una tabla ancha o el código.
fn se_salen(rt: &Runtime<State>, ancho: f32) -> Vec<String> {
    let arbol: Value =
        serde_json::from_str(&rune::tooling::tree_json_core(rt.core(), 0.0).to_string())
            .expect("árbol");
    let suyos = arbol["elements"].as_array().expect("elementos");
    let ruta = |e: &Value| e["path"].as_str().unwrap_or_default().to_owned();
    let mide = |e: &Value, i: usize| e["rect"][i].as_f64().unwrap_or_default();
    let botones: HashSet<String> = suyos
        .iter()
        .filter(|e| ["button", "tab", "radio", "link"].contains(&e["role"].as_str().unwrap_or("")))
        .map(ruta)
        .collect();
    let portadas: Vec<(String, f64)> = suyos
        .iter()
        .filter(|e| e["key"] == "portada-propia")
        .map(|e| (ruta(e) + "/", mide(e, 0) + mide(e, 2)))
        .collect();
    // La cabecera de una tabla va con sus filas.
    let deslizan: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| e.scroll_axes[0] || e.key.as_deref() == Some("cabecera-tabla"))
        .map(|e| e.path + "/")
        .collect();
    let mut salen = Vec::new();
    for e in suyos.iter().filter(|e| e["role"] == "text") {
        let suya = ruta(e);
        let portada = portadas.iter().find(|(p, _)| suya.starts_with(p.as_str()));
        let en_un_boton = suya
            .match_indices('/')
            .any(|(i, _)| botones.contains(&suya[..i]));
        let hasta = match portada {
            Some((_, hasta)) => *hasta,
            None if en_un_boton || deslizan.iter().any(|d| suya.starts_with(d)) => continue,
            None => f64::from(ancho),
        };
        let empieza_dentro = portada.is_some() || mide(e, 0) < hasta;
        if empieza_dentro && mide(e, 0) + mide(e, 2) > hasta + 1.0 {
            salen.push(e["text"].as_str().unwrap_or_default().to_owned());
        }
    }
    salen
}

#[test]
fn ningun_encabezado_va_sin_nombre_ni_un_texto_se_sale() {
    let fallos = repartir(&escenas::elegidas(), |(nombre, escena)| {
        let mut fallos = Vec::new();
        for ancho in ANCHOS {
            let rt = montar(*escena, ancho);
            let vacio = rt.accessibility_tree().nodes.iter().any(|(_, n)| {
                n.role() == Role::Heading
                    && n.children().is_empty()
                    && n.label().or(n.value()).is_none_or(str::is_empty)
            });
            if vacio {
                fallos.push(format!("{nombre} a {}", ancho.0));
            }
            // La hoja que entra está a medio camino: hasta que llega, parte de ella va fuera.
            if *nombre == "libro-desliza" {
                continue;
            }
            let salen = se_salen(&rt, ancho.0).into_iter();
            fallos.extend(salen.map(|t| format!("{nombre} a {}: se sale «{t}»", ancho.0)));
        }
        fallos
    });
    assert!(fallos.is_empty(), "{fallos:#?}");
}

/// Lo menos que mide algo que se pulsa.
const LADO: f32 = 24.0;

/// La separación con la que la norma (11.2.5.8) admite algo más pequeño: en un círculo de 24 puesto en su centro no entra
/// nada más que se pulse, ni el círculo de otro igual de pequeño.
fn separado([x, y, w, h]: [f32; 4], otros: &[[f32; 4]]) -> bool {
    // Las medidas llevan decimales de sobra.
    const HOLGURA: f32 = 0.05;
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    otros.iter().all(|&[x, y, w, h]| {
        let hasta_su_caja = (cx - cx.clamp(x, x + w)).hypot(cy - cy.clamp(y, y + h));
        let hasta_su_centro = (cx - x - w / 2.0).hypot(cy - y - h / 2.0);
        hasta_su_caja >= LADO / 2.0 - HOLGURA
            && (w.min(h) >= LADO || hasta_su_centro >= LADO - HOLGURA)
    })
}

/// Si todos los que llevan esa clave y miden menos de 24 tienen esa separación con lo que se ve de los demás.
fn con_aire(hay: &[ElementInfo], clave: &str) -> bool {
    // En estrecho, el panel de un visor va por encima de su barra: lo que tapa no se pulsa.
    let tapado = |e: &ElementInfo| {
        let (cx, cy) = (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0);
        hay.iter().any(|panel| {
            let [x, y, w, h] = panel.rect;
            panel.role == "complementary"
                && !e.path.starts_with(&panel.path)
                && (x..x + w).contains(&cx)
                && (y..y + h).contains(&cy)
        })
    };
    // Lo que una lista recorta por debajo de su borde no está al lado de nada.
    let se_pulsa =
        |e: &ElementInfo| !e.inert && e.visible[2] > 0.0 && e.visible[3] > 0.0 && !tapado(e);
    let controles: Vec<&ElementInfo> = hay
        .iter()
        .filter(|e| CONTROLES.contains(&e.role) || e.role == "separator")
        .collect();
    let mut suyos = controles
        .iter()
        .filter(|e| e.key.as_deref() == Some(clave) && e.rect[2].min(e.rect[3]) < LADO)
        .peekable();
    suyos.peek().is_some()
        && suyos.filter(|e| se_pulsa(e)).all(|e| {
            let otros: Vec<[f32; 4]> = controles
                .iter()
                .filter(|o| o.path != e.path && se_pulsa(o))
                .map(|o| o.visible)
                .collect();
            separado(e.rect, &otros)
        })
}

#[test]
fn la_separacion_de_lo_pequeno_se_mide_como_dice_la_norma() {
    let asa = [100.0, 100.0, 16.0, 600.0];
    assert!(separado(asa, &[]));
    // A cuatro puntos de una fila grande cabe su círculo; a tres, no.
    assert!(separado(asa, &[[0.0, 380.0, 96.0, 40.0]]));
    assert!(!separado(asa, &[[0.0, 380.0, 97.0, 40.0]]));
    // Dentro de otra cosa que se pulsa, tampoco.
    assert!(!separado(asa, &[[0.0, 0.0, 900.0, 900.0]]));
    // Dos pequeños: sus centros, a 24 o más.
    let boton = [0.0, 0.0, 20.0, 20.0];
    assert!(separado(boton, &[[24.0, 0.0, 20.0, 20.0]]));
    assert!(!separado(boton, &[[23.0, 0.0, 20.0, 20.0]]));
}

#[test]
fn todos_los_controles_tienen_nombre_y_no_se_repite() {
    let fallos = repartir(&escenas::elegidas(), |(nombre, escena)| {
        let mut fallos = Vec::new();
        for ancho in ANCHOS {
            let rt = montar(*escena, ancho);
            let donde = format!("{nombre} a {:.0}", ancho.0);
            // El renglón de un campo va dentro de su caja, que mide más y también se pulsa.
            let reglas = A11yAuditOptions::new()
                .min_target_size(LADO)
                .allow_key("input");
            let hay = rt.elements();
            for aviso in rt.a11y_audit_with(&reglas) {
                let clave = aviso.key.as_deref().unwrap_or_default();
                // La norma (11.2.5.8) no pide 24 si lo mismo se hace con algo mayor. Un episodio es un punto de una tira, y
                // separarlos a 24 partía cada temporada en dos filas: al abrirla, cada copia tiene su fila y su botón. Y una
                // búsqueda reciente se quita también desde el menú de su fila.
                let de_otra_manera = clave.starts_with("episodio-") || clave == "quitar-reciente";
                if aviso.rule == A11yAuditRule::SmallTarget
                    && (de_otra_manera || con_aire(&hay, clave))
                {
                    continue;
                }
                // Lo que le falta a su nombre es el reloj, que cambia cada segundo: se pulsa diciendo el título.
                if aviso.rule == A11yAuditRule::LabelInNameMismatch && clave.starts_with("medio-") {
                    continue;
                }
                fallos.push(format!(
                    "{donde}: {:?} {} {:?} {}",
                    aviso.rule, aviso.role, aviso.key, aviso.detail
                ));
            }
            let mut vistos: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
            for (tipo, ruta, texto) in a_mano(elementos(&rt)) {
                if !CONTROLES.contains(&tipo.as_str()) {
                    continue;
                }
                if texto.trim().is_empty() {
                    fallos.push(format!("{donde}: {tipo} sin nombre en {ruta}"));
                }
                vistos.entry((tipo, texto)).or_default().push(ruta);
            }
            for ((tipo, texto), rutas) in vistos {
                if rutas.len() > 1 {
                    fallos.push(format!(
                        "{donde}: {} {tipo} «{texto}»: {}",
                        rutas.len(),
                        rutas.join(" | ")
                    ));
                }
            }
        }
        fallos
    });
    assert!(fallos.is_empty(), "{}\n{}", fallos.len(), fallos.join("\n"));
}

/// El nombre de un nodo: el suyo o, si no lo declara, el texto que lleva dentro.
fn nombre(nodos: &HashMap<NodeId, &Node>, nodo: &Node) -> String {
    match nodo.label().or_else(|| nodo.value()) {
        Some(suyo) => suyo.to_owned(),
        None => nodo
            .children()
            .iter()
            .filter_map(|id| nodos.get(id))
            .map(|hijo| nombre(nodos, hijo))
            .collect::<Vec<_>>()
            .join(" "),
    }
}

/// Tipo y nombre: el campo «Buscar» no puede pasar por la sección «Buscar».
fn identidad(nodos: &HashMap<NodeId, &Node>, nodo: &Node) -> String {
    format!("{:?} {}", nodo.role(), nombre(nodos, nodo))
}

/// Tipos a los que se llega con el tabulador. Las opciones de un grupo se recorren con flechas.
const CON_PARADA: [Role; 6] = [
    Role::Button,
    Role::Link,
    Role::TextInput,
    Role::Switch,
    Role::CheckBox,
    Role::ComboBox,
];

/// La fila de resultados que tiene el foco, si es una: la ruta de la línea entera.
fn fila_con_foco(rt: &Runtime<State>) -> Option<String> {
    let elementos = rt.elements();
    let foco = elementos.iter().find(|e| e.focused)?;
    // En Descargas las flechas también valen, pero cada fila es una parada: el tabulador solo tiene que bastar.
    if foco.path.contains("/lista-descargas/") {
        return None;
    }
    (foco.key.as_deref() == Some("abrir-ficha"))
        .then(|| foco.path.rsplit_once('/').map(|(fila, _)| fila.to_owned()))?
}

fn en_las_fuentes(rt: &Runtime<State>) -> bool {
    let elementos = rt.elements();
    let foco = elementos.iter().find(|e| e.focused);
    foco.is_some_and(|e| e.path.contains("/webs-de-la-familia/"))
}

/// La lista de resultados es una sola parada del tabulador: sus filas se recorren con las flechas, y
/// desde cada una el tabulador lleva a sus botones y con Mayúsculas se vuelve.
fn recorrer_lista(rt: &mut Runtime<State>, anotar: &mut dyn FnMut(&Runtime<State>)) {
    let pulsar = |rt: &mut Runtime<State>, tecla: Key, atras: bool| {
        let mut evento = KeyEvent::from(tecla);
        evento.mods.shift = atras;
        rt.key(evento);
        rt.frame(0.02);
        rt.frame(0.02);
    };
    // Arriba del todo y, desde ahí, una a una.
    pulsar(rt, Key::Home, false);
    let mut anterior = None;
    for _ in 0..80 {
        let Some(fila) = fila_con_foco(rt) else {
            return;
        };
        if anterior.as_ref() == Some(&fila) {
            break;
        }
        anotar(rt);
        let mut dentro = 0;
        for _ in 0..3 {
            pulsar(rt, Key::Tab, false);
            let sigue = rt
                .elements()
                .iter()
                .any(|e| e.focused && e.path.starts_with(&format!("{fila}/")));
            if !sigue {
                pulsar(rt, Key::Tab, true);
                break;
            }
            anotar(rt);
            dentro += 1;
        }
        for _ in 0..dentro {
            pulsar(rt, Key::Tab, true);
        }
        anterior = Some(fila);
        pulsar(rt, Key::Down, false);
    }
}

/// Lo que flota encima de lo que se desplaza y podría tapar lo que tiene el foco.
const ENCIMA: [&str; 3] = ["cristal", "aviso-abajo", "barra-musica"];

/// Lo que tiene el foco, si no se ve nada de ello: fuera de la ventana, o debajo de lo que flota.
fn foco_tapado(rt: &Runtime<State>) -> Option<String> {
    let elementos = rt.elements();
    let foco = elementos.iter().find(|e| e.focused)?;
    let [x, y, ancho, alto] = foco.rect;
    let (cabe, llega) = rt.window_viewport();
    let encima: Vec<[f32; 4]> = elementos
        .iter()
        .filter(|e| e.key.as_deref().is_some_and(|k| ENCIMA.contains(&k)))
        .filter(|e| !foco.path.starts_with(&e.path))
        .map(|e| e.rect)
        .collect();
    // El centro y cerca de las esquinas: con que se vea uno, no está tapado del todo.
    let se_ve = [(0.5, 0.5), (0.1, 0.2), (0.9, 0.2), (0.1, 0.8), (0.9, 0.8)]
        .into_iter()
        .map(|(a, b)| (x + ancho * a, y + alto * b))
        .filter(|(px, py)| (0.0..=cabe).contains(px) && (0.0..=llega).contains(py))
        .any(|(px, py)| {
            !encima
                .iter()
                .any(|[x, y, w, h]| (*x..x + w).contains(&px) && (*y..y + h).contains(&py))
        });
    (!se_ve).then(|| format!("{} en {:?}", foco.path, foco.rect))
}

/// Los controles que se alcanzan pulsando Tab (y, en la lista de resultados, las flechas), y los que
/// hay. En `tapados`, los que al recibir el foco no se ven.
fn recorrer(
    rt: &mut Runtime<State>,
    tapados: &mut BTreeSet<String>,
) -> (BTreeSet<String>, BTreeSet<String>) {
    let leer = |rt: &Runtime<State>| {
        let arbol = rt.accessibility_tree();
        let nodos: HashMap<NodeId, &Node> = arbol.nodes.iter().map(|(id, n)| (*id, n)).collect();
        // Con un diálogo delante solo cuenta lo suyo.
        let raiz = arbol
            .nodes
            .iter()
            .rev()
            .find(|(_, n)| n.role() == Role::Dialog)
            .map(|(id, _)| *id)
            .unwrap_or_else(|| arbol.tree.as_ref().expect("árbol con raíz").root);
        let mut pendientes = vec![raiz];
        let mut hay = BTreeSet::new();
        while let Some(id) = pendientes.pop() {
            let Some(nodo) = nodos.get(&id) else { continue };
            if CON_PARADA.contains(&nodo.role()) && !nodo.is_disabled() && !nodo.is_hidden() {
                hay.insert(identidad(&nodos, nodo));
            }
            pendientes.extend(nodo.children());
        }
        let foco = nodos
            .get(&arbol.focus)
            .filter(|_| arbol.focus != raiz)
            .map(|n| (arbol.focus, identidad(&nodos, n)));
        (hay, foco)
    };
    let mut alcanzados = BTreeSet::new();
    let mut hay = BTreeSet::new();
    // El orden es siempre el mismo: al volver a un control ya visto, se ha dado la vuelta.
    let mut visitados = HashSet::new();
    let mut lista_hecha = false;
    for i in 0..200 {
        rt.key(KeyEvent::from(Key::Tab));
        rt.frame(1.0 + f64::from(i) * 0.05);
        if !lista_hecha && fila_con_foco(rt).is_some() {
            lista_hecha = true;
            recorrer_lista(rt, &mut |rt| {
                let (ahora, foco) = leer(rt);
                hay.extend(ahora);
                alcanzados.extend(foco.map(|(_, texto)| texto));
            });
        }
        // Las webs de una familia de fuentes son una sola parada: dentro se va con las flechas.
        while en_las_fuentes(rt) {
            let foco = leer(rt).1;
            alcanzados.extend(foco.clone().map(|(_, texto)| texto));
            rt.key(KeyEvent::from(Key::Down));
            rt.frame(1.0 + f64::from(i) * 0.05);
            if leer(rt).1 == foco {
                break;
            }
        }
        let (ahora, foco) = leer(rt);
        hay.extend(ahora);
        let Some((id, texto)) = foco else { continue };
        // La lista se desplaza hasta él en unos fotogramas.
        if foco_tapado(rt).is_some() {
            for _ in 0..20 {
                rt.frame(0.03);
            }
            tapados.extend(foco_tapado(rt).map(|donde| format!("{texto}: {donde}")));
        }
        alcanzados.insert(texto);
        if !visitados.insert(id) {
            break;
        }
    }
    (hay, alcanzados)
}

/// Una escena de cada pantalla y de cada diálogo: recorrerlas es caro, y las demás repiten sus
/// controles.
const PARA_TABULAR: [&str; 20] = [
    "inicio",
    "resultados",
    "detalle",
    "programa",
    "asistente-acciones",
    "aviso-terminada",
    "descargas",
    "descarga-detalle",
    "torrent-control",
    "fuentes",
    "ajustes",
    "paleta",
    "ayuda",
    "salir",
    "anadir",
    "compartido",
    "canal",
    "red-ed2k",
    "puertos-a-mano",
    "traer",
];

/// Las que además se recorren en ancho.
const TAMBIEN_EN_ANCHO: [&str; 6] = [
    "descargas",
    "inicio",
    "detalle",
    "asistente-acciones",
    "descarga-detalle",
    "paleta",
];

#[test]
fn con_el_tabulador_se_llega_a_todo() {
    let fallos = repartir(&PARA_TABULAR, |&nombre| {
        let mut fallos = Vec::new();
        let (_, escena) = ESCENAS
            .iter()
            .find(|(n, _)| *n == nombre)
            .expect("escena que existe");
        for ancho in ANCHOS {
            // En ancho solo cambia algo donde hay dos columnas o una capa encima.
            if ancho == ANCHOS[0] && !TAMBIEN_EN_ANCHO.contains(&nombre) {
                continue;
            }
            let mut rt = montar(*escena, ancho);
            // El aviso se retira solo a los pocos segundos, menos de lo que tarda el recorrido.
            if let Some(aviso) = &mut rt.state.aviso {
                aviso.hasta = Some(f64::INFINITY);
            }
            let mut tapados = BTreeSet::new();
            let (hay, alcanzados) = recorrer(&mut rt, &mut tapados);
            for cual in tapados {
                fallos.push(format!("{nombre} a {:.0}, tapado: {cual}", ancho.0));
            }
            // Con la raíz mal elegida no habría nada que echar en falta y pasaría sin mirar.
            assert!(!hay.is_empty(), "{nombre} a {:.0}: sin controles", ancho.0);
            if nombre == "descargas" && ancho == ANCHOS[0] {
                assert!(hay.contains("Button Fuentes"), "falta el lateral: {hay:?}");
            }
            let fuera: Vec<&String> = hay.difference(&alcanzados).collect();
            if !fuera.is_empty() {
                fallos.push(format!("{nombre} a {:.0}: {fuera:?}", ancho.0));
            }
        }
        fallos
    });
    assert!(fallos.is_empty(), "{}\n{}", fallos.len(), fallos.join("\n"));
}
