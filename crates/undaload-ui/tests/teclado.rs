//! Todo lo que se puede pulsar se alcanza con el teclado y contesta a Intro y a Espacio, en todas las escenas y en
//! los dos anchos. Y al pulsarlo el teclado sigue en algún sitio, y no empieza otra vez por el principio.
//!
//! Pulsarlo todo hace de verdad lo que haría en la app: buscar, abrir los ajustes de macOS, tirar algo a la
//! Papelera. Por eso el recorrido se hace en otro proceso, encerrado: sin red, sin escribir fuera de su carpeta
//! temporal y sin poder pedirle nada a otra app.

use undaload_encierro as _;

use std::cmp::Ordering as Orden;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use rune::rune_a11y::{Action, Node, NodeId, Role, Toggled};
use rune::{Env, Key, KeyEvent, Runtime};
use undaload_ui::escenas;
use undaload_ui::state::State;

const ANCHOS: [(f32, f32); 2] = [(1120.0, 740.0), (390.0, 780.0)];
/// Pulsaciones de tabulador que se dan como mucho en una escena.
const VUELTA: usize = 400;
/// Filas de una lista que se recorren como mucho.
const FILAS: usize = 60;

/// Se lee, pero no se escribe, no se llama a nadie y no se le pide a macOS que abra nada. Manda la última regla que
/// se cumple.
const CAJA: &str = r#"(version 1)
(allow default)
(deny network*)
(deny lsopen)
(deny appleevent-send)
(deny file-write*)
(allow file-write* (subpath (param "SUYA")) (literal "/dev/null"))
"#;

#[test]
fn todo_se_alcanza_y_contesta_con_el_teclado() {
    let suya = std::env::temp_dir().join(format!("undaload-teclado-{}", std::process::id()));
    std::fs::create_dir_all(&suya).expect("carpeta");
    let suya = suya.canonicalize().expect("carpeta");
    let fin = Command::new("/usr/bin/sandbox-exec")
        .arg("-D")
        .arg(format!("SUYA={}", suya.display()))
        .args(["-p", CAJA])
        .arg(std::env::current_exe().expect("esta prueba"))
        .args(["--exact", "encerrado", "--ignored", "--nocapture"])
        .env("TMPDIR", &suya)
        .output()
        .expect("sandbox-exec");
    let _ = std::fs::remove_dir_all(&suya);
    let dicho = String::from_utf8_lossy(&fin.stdout);
    let quejas = String::from_utf8_lossy(&fin.stderr);
    println!("{dicho}");
    assert!(fin.status.success(), "{dicho}\n{quejas}");
    assert!(
        dicho.contains("1 passed"),
        "no se ha recorrido nada: {dicho}"
    );
}

/// Fuera de la caja no se pulsa nada.
fn exigir_caja() {
    let casa = std::env::var_os("HOME").expect("HOME");
    let testigo = std::path::Path::new(&casa).join(".undaload-prueba-de-teclado");
    if std::fs::File::create(&testigo).is_ok() {
        let _ = std::fs::remove_file(&testigo);
        panic!("esto solo se ejecuta encerrado: lo lanza la otra prueba");
    }
}

type Escena = fn(&mut State);
/// Una escena, cómo se prepara y a qué tamaño.
type Donde = (&'static str, Escena, (f32, f32));
/// Algo que pulsar, en qué escena y a qué ancho, con el puesto que tienen en la lista.
type Caso = (usize, Donde, Pulsable);

fn montar(escena: Escena, ancho: (f32, f32)) -> Runtime<State> {
    // La anterior de este hilo pudo elegir otro.
    undaload_idioma::poner_en_este_hilo(undaload_idioma::Idioma::Espanol);
    let mut rt = undaload_ui::app_aislada().headless_runtime(ancho, Env::new(true, 1.0));
    escena(&mut rt.state);
    for i in 0..4 {
        rt.frame(f64::from(i) * 0.05);
    }
    // El aviso se retira solo a los pocos segundos, menos de lo que tarda el recorrido.
    if let Some(aviso) = &mut rt.state.aviso {
        aviso.hasta = Some(f64::INFINITY);
    }
    rt
}

/// Algo que se puede pulsar. Es el mismo aunque entretanto se elija otra opción.
#[derive(Clone, Debug)]
struct Pulsable {
    rol: String,
    nombre: String,
    /// Es la opción que ya está puesta: volver a pulsarla no tiene por qué cambiar nada.
    puesta: bool,
    /// En qué pantalla, en qué cuadro y con qué clave, si es lo que tiene el foco.
    sitio: String,
}

impl Ord for Pulsable {
    fn cmp(&self, otro: &Self) -> Orden {
        (&self.rol, &self.nombre).cmp(&(&otro.rol, &otro.nombre))
    }
}

impl PartialOrd for Pulsable {
    fn partial_cmp(&self, otro: &Self) -> Option<Orden> {
        Some(self.cmp(otro))
    }
}

impl PartialEq for Pulsable {
    fn eq(&self, otro: &Self) -> bool {
        self.cmp(otro).is_eq()
    }
}

impl Eq for Pulsable {}

/// Una fila entera se puede pulsar con el ratón, y dentro lleva un botón con su nombre que hace lo mismo: con el
/// teclado se llega a ese.
fn es_fila_con_su_boton(nodos: &HashMap<NodeId, &Node>, fila: &Node) -> bool {
    fn pulsable(nodos: &HashMap<NodeId, &Node>, n: &Node) -> bool {
        n.children()
            .iter()
            .filter_map(|id| nodos.get(id))
            .any(|hijo| {
                hijo.supports_action(Action::Click) && hijo.role() == Role::Button
                    || pulsable(nodos, hijo)
            })
    }
    fila.role() == Role::ListItem && pulsable(nodos, fila)
}

fn nombre(nodos: &HashMap<NodeId, &Node>, nodo: &Node) -> String {
    match nodo.label().or_else(|| nodo.value()) {
        Some(suyo) => suyo.to_owned(),
        None => {
            let hijos = nodo.children().iter().filter_map(|id| nodos.get(id));
            let dichos: Vec<String> = hijos.map(|hijo| nombre(nodos, hijo)).collect();
            dichos.join(" ")
        }
    }
}

/// Lo que se puede pulsar o escribir ahora y lo que tiene el foco. Con un cuadro delante, solo lo suyo.
fn mirar(rt: &Runtime<State>) -> (BTreeSet<Pulsable>, Option<(NodeId, Pulsable)>) {
    let arbol = rt.accessibility_tree();
    let nodos: HashMap<NodeId, &Node> = arbol.nodes.iter().map(|(id, n)| (*id, n)).collect();
    let raiz = arbol
        .nodes
        .iter()
        .rev()
        .find(|(_, n)| n.role() == Role::Dialog)
        .map_or_else(|| arbol.tree.as_ref().expect("raíz").root, |(id, _)| *id);
    let quien = |n: &Node| Pulsable {
        rol: format!("{:?}", n.role()),
        nombre: nombre(&nodos, n),
        puesta: n.toggled() == Some(Toggled::True)
            || n.is_selected() == Some(true)
            || n.aria_current().is_some(),
        sitio: String::new(),
    };
    let mut hay = BTreeSet::new();
    let mut pendientes = vec![raiz];
    while let Some(id) = pendientes.pop() {
        let Some(n) = nodos.get(&id) else { continue };
        let escribe = matches!(
            n.role(),
            Role::TextInput | Role::MultilineTextInput | Role::PasswordInput
        );
        let se_pulsa = n.supports_action(Action::Click) && !es_fila_con_su_boton(&nodos, n);
        if (se_pulsa || escribe) && !n.is_disabled() && !n.is_hidden() {
            let p = quien(n);
            if !SOLO_CON_EL_RATON.contains(&format!("{} {}", p.rol, p.nombre).as_str()) {
                hay.insert(p);
            }
        }
        pendientes.extend(n.children());
    }
    // Una lista que es una sola parada dice por cuál de los suyos va.
    let con_foco = nodos
        .get(&arbol.focus)
        .and_then(|n| n.active_descendant())
        .filter(|id| nodos.contains_key(id))
        .unwrap_or(arbol.focus);
    // Sin nada con el foco, lo tiene la ventana, que no se pulsa.
    let es_algo = |n: &&&Node| con_foco != raiz && n.role() != Role::Window;
    let foco = nodos.get(&con_foco).filter(es_algo).map(|n| {
        let cuadro = rt.state.dialogo.as_ref().map(std::mem::discriminant);
        let clave = rt.presented_focus_key().unwrap_or_default();
        let sitio = format!("{:?} {cuadro:?} {}", rt.state.pantalla, fijo(clave));
        (con_foco, Pulsable { sitio, ..quien(n) })
    });
    (hay, foco)
}

fn tecla(rt: &mut Runtime<State>, tecla: Key) {
    rt.key(KeyEvent::from(tecla));
    rt.frame(0.02);
}

fn hacia_atras(rt: &mut Runtime<State>) {
    let mut atras = KeyEvent::from(Key::Tab);
    atras.mods.shift = true;
    rt.key(atras);
    rt.frame(0.02);
}

/// Del reproductor: la imagen entera es un botón de pausa, y el de verdad está en los controles; lo que va encima
/// solo recoge los clics para que no lleguen a la imagen. Lo mismo en los visores con la página.
const SOLO_CON_EL_RATON: [&str; 15] = [
    "Complementary Este cómic",
    "Complementary Información",
    "Toolbar Controles de lectura",
    "Toolbar Controles de la imagen",
    "Toolbar Controles de la pieza",
    "Toolbar Partes",
    "Image Pausar",
    "Image Seguir",
    "Group Pausar",
    "Toolbar Controles del reproductor",
    "Group Ya empezaste a verlo",
    "Group A continuación",
    "Group ¿Sigues ahí?",
    "Group La tele del salón ha dejado de contestar",
    "Group La tele del salón no puede con este archivo",
];

/// Cómo llama Rune a un papel del árbol.
fn papel(rol: &str) -> String {
    match rol {
        "RadioButton" => "radio".to_owned(),
        "ListBoxOption" => "option".to_owned(),
        otro => otro.to_lowercase(),
    }
}

/// Lo que se recorre con flechas además de lo que hay en una lista.
const DE_UN_GRUPO: [&str; 4] = ["RadioButton", "Tab", "MenuItem", "ListBoxOption"];

/// Las listas de miles de filas: una sola parada, y dentro se va con las flechas.
const LISTAS: [&str; 3] = ["/lineas/", "/dentro/", "/videos-de-la-lista/"];

/// La fila de una de esas listas que tiene el foco, si es una: la ruta de la línea entera.
fn fila_con_foco(rt: &Runtime<State>) -> Option<String> {
    let elementos = rt.elements();
    let foco = elementos.iter().find(|e| e.focused)?;
    let mut listas = ["/lineas/", "/videos-de-la-lista/"].iter();
    let (_, linea) = listas.find_map(|l| foco.path.split_once(l))?;
    let fila = linea.split('/').next()?;
    let hasta = foco.path.len() - linea.len() + fila.len();
    Some(foco.path[..hasta].to_owned())
}

/// ¿Tiene el foco una lista que se recorre sin que el foco salga de ella?
fn por_su_activo(rt: &Runtime<State>) -> bool {
    let arbol = rt.accessibility_tree();
    let foco = arbol.nodes.iter().find(|(id, _)| *id == arbol.focus);
    foco.is_some_and(|(_, n)| n.role() == Role::ListBox && n.supports_action(Action::Focus))
}

/// ¿Propone algo debajo el campo con el foco? Se elige con las flechas sin dejar de escribir.
fn con_propuestas(rt: &Runtime<State>) -> bool {
    let elementos = rt.elements();
    let en_el_campo = |e: &rune::ElementInfo| e.focused && e.path.contains("/campo/");
    elementos.iter().any(en_el_campo) && elementos.iter().any(|e| e.path.ends_with("/web-escrita"))
}

/// La propuesta que está señalada.
fn propuesta(rt: &Runtime<State>) -> Option<Pulsable> {
    let hay = mirar(rt).0;
    hay.into_iter()
        .find(|p| p.rol == "ListBoxOption" && p.puesta)
}

/// ¿Tiene el foco un menú? Es una sola parada: dice por qué línea va.
fn en_un_menu(rt: &Runtime<State>) -> bool {
    let arbol = rt.accessibility_tree();
    let foco = arbol.nodes.iter().find(|(id, _)| *id == arbol.focus);
    foco.is_some_and(|(_, n)| n.role() == Role::Menu)
}

/// Recorre un menú como lo haría cualquiera: con la flecha de bajar por sus líneas, y con la de la derecha en lo que
/// se abre al lado. Se para en la primera que vale.
fn por_el_menu(rt: &mut Runtime<State>, vale: &mut impl FnMut(&Pulsable) -> bool) -> bool {
    tecla(rt, Key::Home);
    let primera = mirar(rt).1.map(|(id, _)| id);
    for _ in 0..FILAS {
        let Some((id, p)) = mirar(rt).1 else {
            return false;
        };
        if vale(&p) {
            return true;
        }
        let arbol = rt.accessibility_tree();
        let suya = arbol.nodes.iter().find(|(otra, _)| *otra == id);
        if suya.is_some_and(|(_, n)| n.has_popup().is_some()) {
            tecla(rt, Key::Right);
            if por_el_menu(rt, vale) {
                return true;
            }
            tecla(rt, Key::Left);
        }
        tecla(rt, Key::Down);
        if mirar(rt).1.map(|(id, _)| id) == primera {
            return false;
        }
    }
    false
}

/// ¿Está el foco en los episodios de una temporada, que son una sola parada?
fn en_los_episodios(rt: &Runtime<State>) -> bool {
    rt.presented_focus_key()
        .is_some_and(|k| k.starts_with("episodio-"))
}

/// Las webs de una familia de fuentes: son decenas, y cada familia es una sola parada.
fn en_las_fuentes(rt: &Runtime<State>) -> bool {
    let elementos = rt.elements();
    let foco = elementos.iter().find(|e| e.focused);
    foco.is_some_and(|e| e.path.contains("/webs-de-la-familia/"))
}

/// ¿Está el foco en el muro de modelos?
fn en_el_muro(rt: &Runtime<State>) -> bool {
    let elementos = rt.elements();
    let foco = elementos.iter().find(|e| e.focused);
    foco.is_some_and(|e| e.path.contains("/muro/"))
}

/// El muro es una sola parada: las flechas van a la tarjeta de al lado como se ve. Se baja y se sube por cada
/// columna, de izquierda a derecha.
fn por_el_muro(rt: &mut Runtime<State>, alcanzados: &mut BTreeSet<Pulsable>) {
    /// Dice si se ha movido.
    fn paso(rt: &mut Runtime<State>, hacia: Key, alcanzados: &mut BTreeSet<Pulsable>) -> bool {
        let antes = mirar(rt).1.map(|(id, _)| id);
        tecla(rt, hacia);
        // La siguiente puede no existir hasta que el muro se desliza.
        rt.frame(0.02);
        let Some((id, p)) = mirar(rt).1 else {
            return false;
        };
        alcanzados.insert(p);
        Some(id) != antes
    }
    let mut dados = 0;
    let mut mientras = |rt: &mut Runtime<State>, hacia: Key| {
        while dados < 4 * FILAS && paso(rt, hacia.clone(), alcanzados) {
            dados += 1;
        }
    };
    mientras(rt, Key::Up);
    mientras(rt, Key::Left);
    // Más columnas no caben.
    for _ in 0..6 {
        mientras(rt, Key::Down);
        mientras(rt, Key::Up);
        // A la de al lado; al subir por ella se llega arriba.
        let antes = mirar(rt).1.map(|(id, _)| id);
        tecla(rt, Key::Right);
        rt.frame(0.02);
        if mirar(rt).1.map(|(id, _)| id) == antes {
            break;
        }
    }
}

/// Dentro de un grupo que es una sola parada (la lista de resultados, unas opciones) se va con las flechas.
fn con_las_flechas(
    rt: &mut Runtime<State>,
    montar: &impl Fn() -> Runtime<State>,
    hay: &BTreeSet<Pulsable>,
    alcanzados: &mut BTreeSet<Pulsable>,
) {
    let Some((entrada, quien)) = mirar(rt).1 else {
        return;
    };
    if en_un_menu(rt) {
        por_el_menu(rt, &mut |p| {
            alcanzados.insert(p.clone());
            false
        });
        return;
    }
    if con_propuestas(rt) {
        // Tras la última se vuelve a lo escrito, y puede haber ya una señalada: hasta pasar dos veces por ahí no se han visto
        // las de antes.
        let mut en_lo_escrito = 0;
        for _ in 0..FILAS {
            tecla(rt, Key::Down);
            rt.frame(0.02);
            match propuesta(rt) {
                Some(esta) => {
                    alcanzados.insert(esta);
                }
                None if en_lo_escrito == 1 => break,
                None => en_lo_escrito += 1,
            }
        }
        return;
    }
    if por_su_activo(rt) {
        // El foco no se mueve de la lista: con cada flecha dice otro de los suyos.
        for ir in [Key::Right, Key::Down] {
            tecla(rt, Key::Home);
            let mut quietas = 0;
            for _ in 0..FILAS {
                let antes = mirar(rt).1;
                alcanzados.extend(antes.iter().map(|(_, p)| p.clone()));
                if hay.is_subset(alcanzados) || quietas > 1 {
                    break;
                }
                tecla(rt, ir.clone());
                // La siguiente puede no existir hasta que la lista se desliza.
                rt.frame(0.02);
                let ahora = mirar(rt).1.map(|(id, _)| id);
                quietas = if ahora == antes.map(|(id, _)| id) {
                    quietas + 1
                } else {
                    0
                };
            }
        }
        return;
    }
    if en_el_muro(rt) {
        return por_el_muro(rt, alcanzados);
    }
    let en_la_lista = fila_con_foco(rt).is_some();
    let en_un_grupo = DE_UN_GRUPO.contains(&quien.rol.as_str());
    if !en_la_lista && !en_un_grupo && !en_los_episodios(rt) && !en_las_fuentes(rt) {
        return;
    }
    // Pasar por una opción la elige, y eso puede cambiar la pantalla entera: se hace en otra ventana igual.
    let mut otra;
    let rt = if en_la_lista {
        rt
    } else {
        otra = montar();
        if otra
            .try_focus_by_role(&papel(&quien.rol), &quien.nombre)
            .is_err()
        {
            return;
        }
        otra.frame(0.02);
        &mut otra
    };
    if en_la_lista {
        tecla(rt, Key::Home);
        alcanzados.extend(mirar(rt).1.map(|(_, p)| p));
        botones_de_la_fila(rt, alcanzados);
    }
    for (ir, volver) in [(Key::Down, Key::Up), (Key::Right, Key::Left)] {
        let mut dados = 0;
        let mut vistos = HashSet::from([entrada]);
        // En la lista, las flechas a los lados abren y cierran la fila.
        while dados < FILAS && !(en_la_lista && ir == Key::Right) {
            if hay.is_subset(alcanzados) {
                return;
            }
            let antes = mirar(rt).1.map(|(id, _)| id);
            tecla(rt, ir.clone());
            if en_la_lista {
                // La fila siguiente puede no existir hasta que la lista se desliza.
                rt.frame(0.02);
            }
            dados += 1;
            match mirar(rt).1 {
                Some((id, p)) if Some(id) != antes && (vistos.insert(id) || en_la_lista) => {
                    alcanzados.insert(p);
                }
                _ => break,
            }
            if en_la_lista {
                botones_de_la_fila(rt, alcanzados);
            }
        }
        for _ in 0..=dados {
            if en_la_lista || mirar(rt).1.is_some_and(|(id, _)| id == entrada) {
                break;
            }
            tecla(rt, volver.clone());
        }
    }
}

/// Desde una fila, el tabulador lleva a sus botones, y con Mayúsculas se vuelve a ella. No se sale de la fila: con
/// miles, al hacerlo por debajo la lista se desliza hasta el final.
fn botones_de_la_fila(rt: &mut Runtime<State>, alcanzados: &mut BTreeSet<Pulsable>) {
    let Some(fila) = fila_con_foco(rt) else {
        return;
    };
    let dentro = format!("{fila}/");
    let suyos = rt.elements();
    let suyos = suyos.iter().filter(|e| e.path.starts_with(&dentro));
    let paradas = suyos
        .filter(|e| e.focusable && !e.disabled && !e.exiting)
        .count();
    for _ in 1..paradas {
        tecla(rt, Key::Tab);
        alcanzados.extend(mirar(rt).1.map(|(_, p)| p));
    }
    for _ in 1..paradas {
        hacia_atras(rt);
    }
}

/// Lo que hay a la vista y lo que se alcanza dando la vuelta con el tabulador.
fn recorrer(montar: impl Fn() -> Runtime<State>) -> (BTreeSet<Pulsable>, BTreeSet<Pulsable>) {
    let mut rt = montar();
    let (mut hay, foco) = mirar(&rt);
    // Lo que ya tiene el foco al abrirla está alcanzado.
    let mut alcanzados: BTreeSet<Pulsable> = foco.map(|(_, p)| p).into_iter().collect();
    // De una lista de miles hay montadas filas que aún no se ven: son como las que se ven.
    for e in rt.elements() {
        let fuera = e.visible[2] <= 0.0 || e.visible[3] <= 0.0;
        if fuera && LISTAS.iter().any(|l| e.path.contains(l)) {
            hay.retain(|p| Some(p.nombre.as_str()) != e.label.as_deref());
        }
    }
    // Probar las flechas en cada parada es lento: solo si falta algo. Y con miles de filas, a lo que va antes que
    // ellas se llega volviendo hacia atrás.
    let adelante: fn(&mut Runtime<State>) = |rt| tecla(rt, Key::Tab);
    for (paso, con_flechas) in [(adelante, false), (hacia_atras, false), (adelante, true)] {
        if hay.is_subset(&alcanzados) {
            break;
        }
        dar_la_vuelta(&mut rt, &montar, paso, &hay, &mut alcanzados, con_flechas);
        rt = montar();
    }
    (hay, alcanzados)
}

fn dar_la_vuelta(
    rt: &mut Runtime<State>,
    montar: &impl Fn() -> Runtime<State>,
    paso: fn(&mut Runtime<State>),
    hay: &BTreeSet<Pulsable>,
    alcanzados: &mut BTreeSet<Pulsable>,
    con_flechas: bool,
) {
    let mut visitados = HashSet::new();
    let mut filas_hechas = false;
    // Al salir del campo, lo que propone se va: antes de moverse.
    if con_propuestas(rt) {
        con_las_flechas(rt, montar, hay, alcanzados);
    }
    for _ in 0..VUELTA {
        // Con miles de filas la vuelta no acaba: basta con lo que había a la vista.
        if hay.is_subset(alcanzados) {
            break;
        }
        paso(rt);
        let Some((id, quien)) = mirar(rt).1 else {
            continue;
        };
        if !visitados.insert(id) {
            break;
        }
        alcanzados.insert(quien);
        let en_la_lista = con_flechas && fila_con_foco(rt).is_some();
        if con_flechas && !(en_la_lista && filas_hechas) {
            filas_hechas |= en_la_lista;
            // Al pasar por los idiomas se elige cada uno, y en esta ventana se sigue hablando el de antes.
            undaload_idioma::con(undaload_idioma::actual(), || {
                con_las_flechas(rt, montar, hay, alcanzados);
            });
        }
    }
}

/// Lo que se ve, se oye o queda guardado: si no cambia, no ha pasado nada.
fn huella(rt: &mut Runtime<State>) -> String {
    let mut dicho = rt.a11y_json();
    dicho.push_str(&format!("{:?}", rt.state.preferencias));
    dicho.push_str(rt.presented_focus_key().unwrap_or_default());
    for e in rt.elements() {
        dicho.push_str(e.text.as_deref().unwrap_or_default());
        dicho.push_str(&format!("{:?}", e.target));
    }
    dicho
}

/// Lo que hay ahora dentro de la ventana, dónde está cada cosa y de qué color. Lo que cambia más abajo de donde se está
/// mirando, o debajo de un cuadro, no lo ve nadie.
fn a_la_vista(rt: &Runtime<State>) -> BTreeSet<String> {
    /// Menos que esto asomando por un borde no se ve.
    const ASOMA: f32 = 8.0;
    let (cabe, llega) = rt.window_viewport();
    rt.elements()
        .into_iter()
        .filter(|e| {
            let [x, y, ancho, alto] = e.rect;
            x + ancho.min(ASOMA) <= cabe
                && y + alto.min(ASOMA) <= llega
                && x + ancho >= ancho.min(ASOMA)
                && y + alto >= alto.min(ASOMA)
        })
        .map(|e| {
            let donde = e.rect.map(|n| n.round() as i32);
            format!(
                "{} {:?} {:?} {donde:?} {:?}",
                e.path, e.text, e.label, e.fill
            )
        })
        .collect()
}

/// Dónde se ve el marco del foco. Llevarlo a lo que nombra un botón también es contestar: «Tor no responde» lo deja en
/// «Volver a probar».
fn marco_a_la_vista(rt: &Runtime<State>) -> Option<String> {
    let (_, llega) = rt.window_viewport();
    let suyo = rt.elements().into_iter().find(|e| e.focused)?;
    let [_, y, _, alto] = suyo.rect;
    (y >= 0.0 && y + alto <= llega).then_some(suyo.path)
}

/// Lo que se le ha pedido al sistema: un selector de archivos, un menú, el portapapeles, el navegador.
fn pedido(rt: &mut Runtime<State>) -> bool {
    rt.file_dialog().is_some()
        || rt.popup_menu().is_some()
        || rt.take_copy_request().is_some()
        || !rt.take_clipboard_read_requests().is_empty()
        || !rt.take_url_requests().is_empty()
        || !rt.take_path_requests().is_empty()
        || !rt.take_quick_look_requests().is_empty()
        || !rt.take_trash_requests().is_empty()
        || !rt.take_open_with_requests().is_empty()
        || rt.quitted()
        || rt.window_closed()
}

/// Lo que contesta fuera de lo que se ve aquí: otra app, o algo que en esta app de prueba, sin datos ni motores, no
/// hay. De esto se exige que la tecla llegue a quien la atiende. Con la escena delante, solo vale en ella. Los que
/// aquí solo pueden decir que no se puede van en [`DICEN_QUE_NO`], con lo que dicen. Que lleve a donde ya se está no es
/// una razón: tiene que llegar a lo que nombra, y señalarlo.
const CONTESTAN_FUERA: [(&str, &str); 37] = [
    ("copias-de-antes · A la Papelera", SIN_DATOS),
    (
        "libro-medio · Pausar El capítulo",
        "el libro de la muestra no trae el sonido",
    ),
    (
        "Comprobar Mast y arreglar lo que esté mal",
        "aquí no hay carpeta de juegos de Windows que mirar",
    ),
    (
        "ajustes-otras-apps-permiso · Dar permiso",
        "lo pide macOS, y solo a la app abierta de verdad",
    ),
    ("Desconectar Brave", "aquí no hay carpeta de datos suya"),
    (
        "navegador-chromium · Ver la carpeta",
        "la extensión de la muestra no está en el disco",
    ),
    (
        "navegador-safari · Abrir Ajustes de Safari",
        "los abre Safari",
    ),
    (
        "cine-traer · Buscar",
        "el vídeo de la muestra no está en el disco, y sin eso la app no abre el panel",
    ),
    (
        "comprimidos · Dejar de trabajar con",
        "en la muestra no hay nadie descomprimiendo",
    ),
    (
        "visor-imagen-guardar · Guardar…",
        "la imagen de la muestra no está en el disco",
    ),
    (
        "lectura-pdf · Imprimir",
        "el de la muestra no está en el disco",
    ),
    (
        "Guardar una copia con las marcas…",
        "el de la muestra no está en el disco",
    ),
    ("Buscar en el diccionario", "lo enseña macOS"),
    (
        "rastreadores · Añadir",
        "ya dice que eso no es una dirección",
    ),
    (
        "asistente-fallo · Reintentar",
        "aquí no hay dónde instalarlo",
    ),
    ("Ver las anteriores", "ya se ven las primeras"),
    ("Salir de Undaload", "cierra la app entera"),
    ("Salir del todo", "cierra la app entera"),
    ("Cerrar Undaload", "cierra la app entera"),
    ("Abrir Ajustes del Sistema", "abre los ajustes de macOS"),
    ("Dar el permiso", "abre los ajustes de macOS"),
    (
        "libro-falta-traducir · Abrir Ajustes",
        "abre los ajustes de macOS",
    ),
    (
        "tele-sin-permiso · Abrir Ajustes",
        "abre los ajustes de macOS",
    ),
    (
        "visor-comprimido-fallo · Mostrar en el Finder",
        "el de la muestra no está en el disco",
    ),
    ("Compartir…", "abre la hoja de compartir de macOS"),
    ("Descargar a Undine", "aquí no hay dónde instalarlo"),
    (
        "Descargar la versión ligera",
        "aquí no hay dónde instalarlo",
    ),
    ("Buscar ahora", "aquí no hay de dónde descargar versiones"),
    (
        "datos-posteriores · Buscar la versión nueva",
        "aquí no hay de dónde descargar versiones",
    ),
    ("Estrenarla ya", "aquí no hay versión preparada"),
    ("Pasar a Aplicaciones", "aquí no hay app que mover"),
    ("Mover ", "aquí no hay cuarentena"),
    ("Pantalla completa", "la pone macOS"),
    (
        "carpetas-abrir-invitacion · Ver qué hay",
        "ya dice que a la invitación le falta un trozo",
    ),
    (
        "asistente-servidor-fallo · Añadir",
        "vuelve a probar el servidor, y sigue sin contestar: dice lo mismo",
    ),
    (
        "resultados-recomendada · Sintel (2010) Recomendada",
        "su ficha ya está abierta al lado, y debajo sale marcada la copia",
    ),
    (
        "sistemas · debian-13.8.0-amd64-netinst.iso Recomendada",
        "su ficha ya está abierta al lado, y debajo sale marcada la copia",
    ),
];

/// Lo que esta app de prueba, sin datos, ni motores, ni red, ni la app instalada, solo puede contestar con un aviso
/// de que no se puede: lo que dice y por qué lo dice aquí. Cualquier otro aviso así no es una respuesta: o el botón
/// hace otra cosa de la que dice, o no se ha pensado qué decirle a la persona.
const DICEN_QUE_NO: [(&str, &str); 54] = [
    ("nadie ha contestado qué trae el paquete", ENCERRADA),
    ("no hay dónde dejarlo", SIN_DATOS),
    ("no se puede abrir ese archivo", SIN_ARCHIVOS),
    ("ya no está en su carpeta", SIN_ARCHIVOS),
    ("ya no están en su carpeta", SIN_ARCHIVOS),
    (
        "su disco no está conectado",
        "el disco de la muestra no está enchufado",
    ),
    ("ahora no se puede escuchar este vídeo", SIN_ARCHIVOS),
    (
        "no puede comprobar quién eres",
        "aquí nadie pregunta por macOS",
    ),
    ("falta el conversor", "aquí no hay dónde instalarlo"),
    (
        "ed2k no puede ir solo por la vpn",
        "es lo que pasa con una VPN o un proxy elegidos",
    ),
    ("ahora no se puede instalar", SIN_DATOS),
    (
        "«manejar otras apps» en ajustes para poder devolverlo",
        "lo que maneja otras apps no se instala en una prueba",
    ),
    ("ya no están donde estaban", SIN_ARCHIVOS),
    ("macos no ha dejado cambiarlo todo", ENCERRADA),
    ("sin tus datos no se puede abrir el navegador", SIN_DATOS),
    ("eso no es una app", SIN_ARCHIVOS),
    (
        "macos no ha podido abrirla",
        "en la muestra no hay otra copia de la app que abrir",
    ),
    ("ya no está ahí", SIN_ARCHIVOS),
    ("no se han podido abrir los ajustes del sistema", ENCERRADA),
    ("datos de undaload no están abiertos", SIN_DATOS),
    ("tus datos no están abiertos", SIN_DATOS),
    ("undaload no puede escribir en su carpeta", SIN_DATOS),
    ("no hay carpeta donde guardarlos", SIN_DATOS),
    ("ahora no se pueden cambiar las etiquetas", SIN_DATOS),
    (
        "ahora no se puede añadir: tu biblioteca no está abierta",
        SIN_DATOS,
    ),
    ("esa descarga ya no está", SIN_MOTORES),
    ("no se ha podido empezar a guardar", SIN_MOTORES),
    (
        "no se sabe cuál de sus archivos hay que volver a descargar",
        SIN_MOTORES,
    ),
    (
        "ahora mismo no da abasto; vuelve en",
        "aquí se pulsa todo en unos minutos, y eso gasta lo que se le puede preguntar a una fuente en una hora",
    ),
    ("no se han podido añadir", SIN_MOTORES),
    ("ed2k no está en marcha", SIN_MOTORES),
    ("ya no consta entre lo que se ha hecho", SIN_MOTORES),
    ("no se ha podido dejar listo el modelo", SIN_MOTORES),
    ("ya no está donde se guardó", SIN_ARCHIVOS),
    ("ya no está donde estaba", SIN_ARCHIVOS),
    ("ya no está en su sitio", SIN_ARCHIVOS),
    ("ya no lo tienes", SIN_ARCHIVOS),
    (
        "ya no está en aplicaciones",
        "la app de la muestra no está instalada",
    ),
    (
        "ese artículo no está en esta enciclopedia",
        "de la enciclopedia de la muestra solo hay un artículo",
    ),
    ("ya no está conectado", "no hay ningún lector enchufado"),
    (
        "conecta el disco «copias» y vuelve a comprobar",
        "el disco de copias de la muestra no está enchufado",
    ),
    (
        "puede que otro aparato se haga pasar por",
        "es lo que se contesta al decir que el número no es el mismo",
    ),
    ("no se encuentra el archivo o la carpeta", SIN_ARCHIVOS),
    ("sin permiso para acceder al archivo", ENCERRADA),
    ("no se pudo conectar", ENCERRADA),
    ("no se pudieron abrir los puertos", ENCERRADA),
    ("no se puede enviar a la tele ahora mismo", ENCERRADA),
    ("no se pudieron abrir los ajustes de macos", ENCERRADA),
    ("solo la app instalada", "se prueba sin instalar"),
    (
        "solo se puede conectar con la app instalada",
        "se prueba sin instalar",
    ),
    (
        "no publica una versión para mac",
        "es lo que pasa con ese programa",
    ),
    (
        "para mac solo publica una versión de intel",
        "es lo que pasa con ese programa",
    ),
    (
        "no hay ahora ninguna copia que se pueda descargar",
        "es lo que pasa con ese resultado",
    ),
    (
        "no se puede mirar desde aquí",
        "el botón ya lo dice en su nombre",
    ),
];

const SIN_DATOS: &str = "no hay carpeta de datos";
const SIN_MOTORES: &str = "no hay motores ni diario, y nadie conoce lo de la muestra";
const SIN_ARCHIVOS: &str = "los archivos de la muestra no están en el disco";
const ENCERRADA: &str = "la caja no deja salir, ni escribir fuera, ni abrir otra app";

/// Llega con las flechas a uno de una lista que es una sola parada. Dice si ha llegado.
fn ir_por_su_lista(rt: &mut Runtime<State>, p: &Pulsable) -> bool {
    if con_propuestas(rt) {
        for _ in 0..FILAS {
            if propuesta(rt).is_some_and(|q| q == *p) {
                return true;
            }
            tecla(rt, Key::Down);
            rt.frame(0.02);
        }
        return false;
    }
    let listas: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| e.role == "listbox" && e.focusable)
        .filter_map(|e| e.label)
        .collect();
    for lista in listas {
        if rt.try_focus_by_role("listbox", &lista).is_err() {
            continue;
        }
        for ir in [Key::Right, Key::Down] {
            tecla(rt, Key::Home);
            for _ in 0..FILAS {
                if mirar(rt).1.is_some_and(|(_, q)| q == *p) {
                    return true;
                }
                tecla(rt, ir.clone());
                rt.frame(0.02);
            }
        }
    }
    false
}

/// Con mil descargas, a una de las del final se llega como lo haría cualquiera: buscándola. Cada una lleva su número
/// en el nombre.
fn buscar_en_descargas(rt: &mut Runtime<State>, p: &Pulsable) -> bool {
    let es_numero = |w: &&str| w.len() == 4 && w.bytes().all(|b| b.is_ascii_digit());
    let Some(numero) = p.nombre.split_whitespace().find(es_numero) else {
        return false;
    };
    if rt.state.pantalla != undaload_ui::state::Pantalla::Descargas
        || rt.state.transferencias.len() < 1_000
    {
        return false;
    }
    let buscado = rune::TextEdit::new(numero);
    rt.update(|s, _| s.filtro_descargas = buscado);
    for _ in 0..3 {
        rt.frame(0.1);
    }
    mirar(rt).0.contains(p)
}

/// Una lista larga solo tiene hechas las filas que se ven: a las de más abajo se llega con el tabulador.
fn bajar_hasta(rt: &mut Runtime<State>, p: &Pulsable) {
    if buscar_en_descargas(rt, p) {
        return;
    }
    // En cada fila puede haber varias cosas que pulsar.
    for _ in 0..4 * FILAS {
        tecla(rt, Key::Tab);
        if mirar(rt).0.contains(p) {
            return;
        }
    }
}

/// Con el tabulador, la lista baja sola hasta lo que coge el foco; al dárselo desde aquí, no. Se sale y se vuelve a entrar.
fn traerlo_a_la_vista(rt: &mut Runtime<State>, p: &Pulsable) {
    let (_, llega) = rt.window_viewport();
    let con_foco = |rt: &Runtime<State>| rt.elements().into_iter().find(|e| e.focused);
    let fuera = |[_, y, _, alto]: [f32; 4]| y < 0.0 || y + alto > llega;
    let Some(suyo) = con_foco(rt).filter(|e| fuera(e.rect)) else {
        return;
    };
    hacia_atras(rt);
    tecla(rt, Key::Tab);
    if con_foco(rt).is_none_or(|e| e.path != suyo.path) {
        // En un grupo, el tabulador entra por otro de los suyos.
        let _ = rt.try_focus_by_role(&papel(&p.rol), &p.nombre);
    }
    // Lo que tarda la lista en llegar.
    for _ in 0..10 {
        rt.frame(0.05);
    }
}

/// Lo que pasa al pulsar algo.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Contesta {
    Si,
    /// Un aviso de que no se puede, que no está en [`DICEN_QUE_NO`].
    DiceQueNo(String),
    /// Ha cambiado algo, y en la ventana está todo igual: quien pulsa no se entera.
    NoSeVe,
    Calla,
}

/// La escena, con el foco en `p`.
fn con_el_foco_en((_, preparar, ancho): Donde, p: &Pulsable) -> Option<(Runtime<State>, Pulsable)> {
    let mut rt = montar(preparar, ancho);
    // Lo que lleva una hora se llama de otra manera cuando pasa un minuto.
    if !mirar(&rt).0.contains(p) {
        bajar_hasta(&mut rt, p);
    }
    let ahora = mirar(&rt).0;
    let p = ahora.get(p).or_else(|| {
        ahora
            .iter()
            .find(|q| q.rol == p.rol && sin_cifras(q) == sin_cifras(p))
    })?;
    let p = p.clone();
    let p = &p;
    let llega = if en_un_menu(&rt) {
        por_el_menu(&mut rt, &mut |q| q == p)
    } else {
        rt.try_focus_by_role(&papel(&p.rol), &p.nombre).is_ok() || ir_por_su_lista(&mut rt, p)
    };
    if !llega {
        return None;
    }
    rt.frame(0.02);
    traerlo_a_la_vista(&mut rt, p);
    let _ = pedido(&mut rt);
    Some((rt, p.clone()))
}

/// Pone el foco en `p`, pulsa la tecla y dice qué ha pasado.
fn contesta(donde: Donde, p: &Pulsable, con: Key) -> Option<Contesta> {
    let escena = donde.0;
    let (mut rt, p) = con_el_foco_en(donde, p)?;
    let mal = |rt: &Runtime<State>| {
        let aviso = rt.state.aviso.as_ref().filter(|a| a.tono.malo());
        // Con cuáles no y por qué va debajo.
        aviso.map(|a| format!("{}\n{}", a.texto, a.detalle).trim_end().to_owned())
    };
    let ya_dicho = mal(&rt);
    let (antes, pintadas) = (huella(&mut rt), rt.present_view_commits());
    let (se_veia, marco) = (a_la_vista(&rt), marco_a_la_vista(&rt));
    tecla(&mut rt, con);
    let atendida = rt.present_view_commits() > pintadas;
    rt.frame(0.3);
    if let Some(dicho) = mal(&rt).filter(|d| ya_dicho.as_ref() != Some(d)) {
        let suyo = dicho.to_lowercase();
        if DICEN_QUE_NO.iter().any(|(dice, _)| suyo.contains(dice)) {
            return Some(Contesta::Si);
        }
        return Some(Contesta::DiceQueNo(dicho));
    }
    let fuera = CONTESTAN_FUERA
        .iter()
        .any(|(cual, _)| match cual.split_once(" · ") {
            Some((donde, nombre)) => donde == escena && p.nombre.starts_with(nombre),
            None => p.nombre.starts_with(cual),
        });
    if pedido(&mut rt) || fuera && atendida {
        return Some(Contesta::Si);
    }
    if huella(&mut rt) == antes {
        return Some(Contesta::Calla);
    }
    // Lo que se lleva la lista hasta otro sitio tarda unos fotogramas en llegar.
    for _ in 0..10 {
        let otro = marco_a_la_vista(&rt);
        if a_la_vista(&rt) != se_veia || otro.is_some() && otro != marco {
            return Some(Contesta::Si);
        }
        rt.frame(0.05);
    }
    Some(Contesta::NoSeVe)
}

/// Lo que se pone delante de lo que había: un cuadro, un menú, un vídeo o un libro.
fn delante(rt: &Runtime<State>) -> [bool; 4] {
    let s = &rt.state;
    let arbol = rt.accessibility_tree();
    let mut nodos = arbol.nodes.iter();
    [
        s.dialogo.is_some(),
        nodos.any(|(_, n)| n.role() == Role::Menu && !n.is_hidden()),
        s.viendo.is_some(),
        s.visor.abierto.is_some(),
    ]
}

/// Pulsa `p` y sale de lo que se haya abierto. El teclado tiene que estar siempre en algún sitio: si no, el tabulador
/// empieza por el principio de la app. Dice dónde se ha perdido.
fn donde_se_pierde(donde: Donde, p: &Pulsable) -> Option<String> {
    let dejar_pasar = |rt: &mut Runtime<State>| {
        for _ in 0..12 {
            rt.frame(0.1);
        }
    };
    let (mut rt, _) = con_el_foco_en(donde, p)?;
    // Sin foco de verdad no hay nada que perder.
    mirar(&rt).1?;
    let habia = delante(&rt);
    tecla(&mut rt, Key::Enter);
    dejar_pasar(&mut rt);
    // De lo que abre macOS se encarga él.
    if pedido(&mut rt) {
        return None;
    }
    let ahora = delante(&rt);
    // Un vídeo y un libro atienden a sus teclas sin que nada tenga el foco.
    if mirar(&rt).1.is_none() && ahora[2..] == [false; 2] {
        return Some("al pulsarlo".to_owned());
    }
    let mas = |rt: &Runtime<State>| delante(rt).iter().zip(habia).any(|(a, b)| *a && !b);
    if !mas(&rt) {
        return None;
    }
    for _ in 0..3 {
        if mas(&rt) {
            tecla(&mut rt, Key::Escape);
            dejar_pasar(&mut rt);
        }
    }
    (!mas(&rt) && habia[2..] == [false; 2] && mirar(&rt).1.is_none())
        .then(|| "al salir de lo que abre".to_owned())
}

/// Con qué se reconoce un control que se repite en otras escenas: está en el mismo sitio y se llama igual, así
/// que hace lo mismo, y basta con pulsarlo una vez.
fn clase(p: &Pulsable) -> String {
    if p.nombre.contains(", licencia ") {
        return "una licencia".to_owned();
    }
    let nombre = sin_cifras(p);
    let palabras: Vec<&str> = nombre.split(' ').take(3).collect();
    format!("{} {} {}", p.rol, p.sitio, palabras.join(" "))
}

/// Una clave sin lo que es de cada fila, que lleva cifras.
fn fijo(clave: &str) -> String {
    let trozos = clave.split('-');
    let fijos: Vec<&str> = trozos
        .filter(|t| !t.contains(|c: char| c.is_ascii_digit()))
        .collect();
    fijos.join("-")
}

fn sin_cifras(p: &Pulsable) -> String {
    let palabras = p.nombre.split_whitespace();
    let sueltas: Vec<String> = palabras
        .map(|w| w.chars().filter(|c| !c.is_ascii_digit()).collect())
        .collect();
    sueltas.join(" ")
}

/// Reparte el trabajo en varios hilos: de una en una, las escenas tardan minutos.
fn repartir<T: Sync>(casos: &[T], mirar: impl Fn(&T) + Sync) {
    let siguiente = AtomicUsize::new(0);
    std::thread::scope(|hilos| {
        for _ in 0..6 {
            hilos.spawn(|| {
                while let Some(caso) = casos.get(siguiente.fetch_add(1, Ordering::Relaxed)) {
                    // Cada una en su hilo: Rune guarda cosas en él y la anterior se notaría en la siguiente.
                    std::thread::scope(|suyo| {
                        suyo.spawn(|| mirar(caso));
                    });
                }
            });
        }
    });
}

#[test]
#[ignore = "lo lanza, encerrado, todo_se_alcanza_y_contesta_con_el_teclado"]
fn encerrado() {
    exigir_caja();
    let casos: Vec<(usize, Donde)> = escenas::elegidas()
        .into_iter()
        .flat_map(|(n, e)| ANCHOS.map(|a| (n, e, a)))
        .enumerate()
        .collect();
    let fallos = Mutex::new(BTreeSet::new());
    let por_pulsar = Mutex::new(BTreeMap::<String, Vec<Caso>>::new());
    let total = AtomicUsize::new(0);
    let reloj = Instant::now();
    repartir(&casos, |&(puesto, (escena, preparar, ancho))| {
        let empieza = reloj.elapsed();
        let (hay, alcanzados) = recorrer(|| montar(preparar, ancho));
        let tarda = reloj.elapsed() - empieza;
        if tarda.as_secs() >= 2 {
            eprintln!("lenta: {escena} a {:.0}: {tarda:.1?}", ancho.0);
        }
        total.fetch_add(hay.len(), Ordering::Relaxed);
        for p in hay.difference(&alcanzados) {
            // Lo que lleva una hora se llama de otra manera cuando pasa un minuto.
            let el_mismo = |q: &Pulsable| q.rol == p.rol && sin_cifras(q) == sin_cifras(p);
            if p.nombre.contains(':') && alcanzados.iter().any(el_mismo) {
                continue;
            }
            let queja = format!(
                "no se alcanza · {escena} a {:.0}: {} «{}»",
                ancho.0, p.rol, p.nombre
            );
            eprintln!("{queja}");
            fallos.lock().expect("fallos").insert(queja);
        }
        let mut por_pulsar = por_pulsar.lock().expect("por pulsar");
        for p in alcanzados {
            // La caja de un desplegable y un menú no se pulsan, sino sus opciones; un tirador y una zona que se desplaza se mueven
            // con las flechas.
            if !p.rol.ends_with("Input")
                && !["Slider", "Splitter", "ListBox", "ScrollView", "Menu"].contains(&p.rol.as_str())
                // El menú que abre el reproductor va fuera de su cuadro, y aquí solo se vería la opción en la que se cae
                // al abrirlo. Cada menú se recorre en su prueba.
                && (!p.rol.starts_with("MenuItem") || hay.contains(&p))
            {
                por_pulsar.entry(clase(&p)).or_default().push((
                    puesto,
                    (escena, preparar, ancho),
                    p,
                ));
            }
        }
    });
    let recorrido = reloj.elapsed();
    let mut por_pulsar: Vec<Vec<Caso>> = por_pulsar
        .into_inner()
        .expect("por pulsar")
        .into_values()
        .collect();
    // Los hilos acaban en cualquier orden, y se tienen que pulsar siempre los mismos.
    for iguales in &mut por_pulsar {
        iguales.sort_by(|a, b| (a.0, &a.2).cmp(&(b.0, &b.2)));
    }
    repartir(&por_pulsar, |iguales| {
        for (tecla, como) in [(Key::Enter, "Intro"), (Key::Text(" ".into()), "Espacio")] {
            // Uno puede no estar a la vista al abrir su escena, o no tener ya nada que hacer (ir a donde ya se está):
            // vale otro igual.
            let dicho: Vec<(Contesta, &Caso)> = iguales
                .iter()
                .filter_map(|caso| {
                    let (_, donde, p) = caso;
                    Some((contesta(*donde, p, tecla.clone())?, caso))
                })
                .take(8)
                .scan(false, |ya, dicho| {
                    (!std::mem::replace(ya, dicho.0 == Contesta::Si)).then_some(dicho)
                })
                .collect();
            if dicho
                .iter()
                .any(|(si, (.., p))| *si == Contesta::Si || p.puesta)
            {
                continue;
            }
            let (queja, (_, (escena, _, ancho), p)) = match dicho.first() {
                Some((Contesta::DiceQueNo(que), caso)) => {
                    (format!("dice «{que}» con {como}"), *caso)
                }
                Some((Contesta::NoSeVe, caso)) => {
                    (format!("cambia algo que no se ve con {como}"), *caso)
                }
                Some((_, caso)) => (format!("no hace nada con {como}"), *caso),
                None => ("no admite el foco".to_owned(), &iguales[0]),
            };
            let queja = format!(
                "{queja} · {escena} a {:.0}: {} «{}»",
                ancho.0, p.rol, p.nombre
            );
            eprintln!("{queja}");
            fallos.lock().expect("fallos").insert(queja);
        }
    });
    repartir(&por_pulsar, |iguales| {
        // Uno puede no estar a la vista al abrir su escena: vale otro igual.
        let dicho = iguales.iter().take(4).find_map(|(_, donde, p)| {
            donde_se_pierde(*donde, p).map(|cuando| {
                let (escena, _, ancho) = donde;
                format!(
                    "se pierde el foco {cuando} · {escena} a {:.0}: {} «{}»",
                    ancho.0, p.rol, p.nombre
                )
            })
        });
        if let Some(queja) = dicho {
            eprintln!("{queja}");
            fallos.lock().expect("fallos").insert(queja);
        }
    });
    let fallos = fallos.into_inner().expect("fallos");
    println!(
        "{} escenas y anchos en {recorrido:.0?}, {} cosas que pulsar, {} distintas pulsadas en {:.0?}",
        casos.len(),
        total.into_inner(),
        por_pulsar.len(),
        reloj.elapsed() - recorrido
    );
    let lista: Vec<String> = fallos.into_iter().collect();
    assert!(lista.is_empty(), "{}\n{}", lista.len(), lista.join("\n"));
}
