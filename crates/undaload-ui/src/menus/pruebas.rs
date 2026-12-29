//! Los menús de toda la app, uno a uno: que cada cosa tenga el suyo, que ninguno pase de los topes y que lo mismo
//! se llame y se dibuje igual en todos.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use rune::{App, Env, Runtime};

use super::tabla::{self, EN_UNA_PARTE, PARTES};
use super::*;
use crate::biblioteca::Sitio;
use crate::carpetas::Abierta;
use crate::escenas::ESCENAS;
use crate::reproduccion::Fase;
use crate::state::Pantalla;
use crate::vista::lo_que_se_ve;
use crate::vista::musica::DeMusica;

fn escena(nombre: &str) -> Runtime<State> {
    let preparar = ESCENAS.iter().find(|(n, _)| *n == nombre).expect(nombre).1;
    let mut rt =
        App::new(crate::app_spec_aislada()).headless_runtime((1120.0, 740.0), Env::default());
    preparar(&mut rt.state);
    // Como en la app de verdad: hay dónde guardar lo que baja.
    rt.state.entorno.descargas = Some("/Undaload".into());
    rt.frame(0.0);
    rt.settle_all();
    rt
}

/// Todo lo que hay en ese estado que tiene menú.
fn lo_que_hay(s: &State) -> Vec<Sobre> {
    let mut hay: Vec<Sobre> = [
        Pantalla::Buscar,
        Pantalla::Asistente,
        Pantalla::Descargas,
        Pantalla::Biblioteca,
        Pantalla::Compartir,
        Pantalla::Fuentes,
        Pantalla::Ajustes,
    ]
    .map(Sobre::Fondo)
    .into();
    hay.extend([Sobre::Marca, Sobre::Conexion]);
    if s.disco.is_some() {
        hay.push(Sobre::Disco);
    }
    hay.extend(s.aviso.iter().map(|a| Sobre::Aviso(Box::new(a.clone()))));
    hay.extend(s.filas().into_iter().map(|f| Sobre::Descarga(f.id)));
    if s.elegidas.hay() {
        hay.push(Sobre::Elegidas);
    }
    if s.marcados.varios() {
        hay.push(Sobre::Marcados);
    }
    if crate::compras::dentro(s) || !s.compras.registro.copias.is_empty() {
        hay.push(Sobre::Compras);
    }
    if s.biblioteca.sitio == Sitio::Papelera {
        hay.push(Sobre::Papelera);
    }
    let tirados = s.biblioteca.papelera.iter();
    hay.extend(tirados.map(|p| Sobre::Tirado(p.apunte)));
    if let Some(Ok(d)) = &s.detalle {
        let suyos = d.archivos.iter().map(|a| Sobre::DeDentro(a.indice));
        hay.extend(suyos.filter(|x| !hoja(s, x).vacia()).take(3));
    }
    let b = &s.biblioteca;
    hay.extend(b.fichas.iter().map(|f| Sobre::Suyos(vec![f.e.id])));
    if b.fichas.len() > 1 {
        hay.push(Sobre::Suyos(b.fichas.iter().map(|f| f.e.id).collect()));
    }
    hay.extend(b.cuentas.clases.keys().map(|c| Sobre::Clase(*c)));
    hay.extend(
        [
            (Sitio::Favoritos, "Favoritos"),
            (Sitio::Papelera, "Papelera"),
        ]
        .map(|(x, nombre)| Sobre::Sitio(x, nombre.into())),
    );
    let colecciones = b.colecciones.iter();
    hay.extend(colecciones.map(|c| Sobre::Sitio(Sitio::Coleccion(c.id), c.nombre.clone())));
    if s.pantalla == Pantalla::Biblioteca {
        hay.push(Sobre::OrdenDeBiblioteca);
    }
    if s.pantalla == Pantalla::Descargas {
        hay.push(Sobre::OrdenDeDescargas);
    }
    // En la conversación y en las novedades también hay resultados, con el mismo menú.
    let hablados = s.mensajes.iter().flat_map(|m| &m.resultados);
    let sueltos = hablados.chain(&s.novedades);
    hay.extend(sueltos.map(|r| Sobre::Resultado(Box::new(r.clone()), None)));
    for r in &s.resultados {
        // Solo encabeza una obra, con sus versiones debajo, en Buscar.
        let mut grupos = s.grupos.iter().filter(|_| s.pantalla == Pantalla::Buscar);
        let obra = grupos.find(|g| {
            s.resultados
                .get(g.recomendada)
                .is_some_and(|x| x.clave() == r.clave())
        });
        hay.push(Sobre::Resultado(
            Box::new(r.clone()),
            obra.map(|o| o.clave.clone()),
        ));
    }
    let modelos = s.explorar.tarjetas.iter();
    hay.extend(modelos.map(|t| Sobre::Modelo(t.clave())));
    let continuar = crate::continuar::a_la_vista(s).into_iter();
    hay.extend(continuar.map(|t| Sobre::Continuar(t.obra.clone())));
    let p = &s.preferencias;
    hay.extend(p.recientes.iter().cloned().map(Sobre::Reciente));
    hay.extend(p.personas.iter().map(|p| Sobre::Seguido(p.id.clone())));
    hay.extend(p.series.iter().cloned().map(Sobre::Serie));
    hay.extend(p.canales.iter().map(|c| Sobre::Canal(c.id.clone())));
    let buscadores = p.indexadores.iter();
    hay.extend(buscadores.map(|b| Sobre::Buscador(b.id.clone())));
    let temas = s.mis_temas.todos.iter();
    hay.extend(temas.map(|t| Sobre::MiTema(t.id.clone())));
    let extensiones = s.mis_extensiones.todas.iter();
    hay.extend(extensiones.map(|p| Sobre::MiExtension(p.id.clone())));
    hay.extend(crate::consultor::FUENTES.iter().copied().map(Sobre::Fuente));
    for c in &s.carpetas.foto.suyas {
        hay.push(Sobre::Carpeta(Abierta::Suya(c.ficha.id)));
        let suyas = c.invitaciones.iter();
        hay.extend(suyas.map(|(i, _)| Sobre::Invitacion(i.carpeta, i.id)));
    }
    let ajenas = s.carpetas.foto.recibidas.iter();
    hay.extend(ajenas.map(|c| Sobre::Carpeta(Abierta::DeOtro(c.ficha.id))));
    let aparatos = s.casa.gente.aparatos.iter();
    hay.extend(aparatos.map(|a| Sobre::Aparato(a.huella.to_string())));
    let iguales = s.casa.iguales.carpetas.iter();
    hay.extend(iguales.map(|i| Sobre::Igual(i.id.clone())));
    let habladas = s.conversaciones.halladas().into_iter();
    hay.extend(habladas.map(|f| Sobre::Conversacion(f.id.clone())));
    hay.extend((0..s.mensajes.len()).map(Sobre::Mensaje));
    if s.viendo
        .as_ref()
        .is_some_and(|v| !v.es_musica() && v.fase == Fase::Abierto)
    {
        hay.push(Sobre::Cine);
    }
    if s.visor.abierto.is_some() {
        hay.push(Sobre::Visor);
    }
    let m = &s.musica;
    hay.extend(m.cola.temas().iter().map(|t| Sobre::Tema(t.n)));
    hay.extend(s.cine.detras.cola().iter().map(|p| Sobre::PorVer(p.n)));
    if !m.cola.vacia() {
        hay.push(Sobre::LoQueSuena);
    }
    use crate::musica::listas::Abierta as De;
    let discos = m.indice.albumes.iter().take(3);
    hay.extend(discos.map(|a| Sobre::Musica(DeMusica::Todo(De::Album(a.clave.clone())))));
    for x in &m.listas {
        hay.push(Sobre::Musica(DeMusica::Todo(De::Lista(x.id))));
        if let Some(ruta) = x.rutas.get(1) {
            hay.push(Sobre::Musica(DeMusica::EnLista(x.id, 1, ruta.clone())));
        }
    }
    let de_fuera = m.podcast.seguidos.iter().map(|x| x.url.clone());
    hay.extend(de_fuera.map(|url| Sobre::Musica(DeMusica::Podcast(url))));
    let sueltas = m.fichas.iter().take(3).map(|c| c.pieza.ruta.clone());
    hay.extend(sueltas.map(|r| Sobre::Musica(DeMusica::Canciones(vec![r]))));
    hay
}

/// La clase de cosa, sin decir cuál.
fn clase(sobre: &Sobre) -> String {
    let dicho = format!("{sobre:?}");
    let fin = dicho.find(['(', ' ']).unwrap_or(dicho.len());
    match sobre {
        Sobre::Fondo(_) => dicho,
        _ => dicho[..fin].to_owned(),
    }
}

fn falla_de_topes(hoja: &Hoja, hondo: usize) -> Option<String> {
    if hoja.grupos.len() > PARTES {
        return Some(format!("{} partes", hoja.grupos.len()));
    }
    let ultima = hoja.grupos.len() - 1;
    for (i, grupo) in hoja.grupos.iter().enumerate() {
        let nombres: Vec<&str> = grupo.iter().map(|l| l.nombre.as_str()).collect();
        // Las listas de cosas (capítulos, salidas de sonido, letras) son lo largas que sean.
        let de_cosas = grupo
            .iter()
            .all(|l| l.id.contains(':') && !l.id.starts_with("orden:"))
            || hondo > 0 && grupo.iter().any(|l| l.id.contains(':'));
        if grupo.len() > EN_UNA_PARTE && !de_cosas {
            return Some(format!("{} en una parte: {nombres:?}", grupo.len()));
        }
        // Una sola, solo si quita o cierra, o si no hay más donde ponerla.
        let va_aparte =
            |l: &Linea| tabla::de(&l.id).is_some_and(|v| v.grupo == tabla::Grupo::Quitar);
        let quita = i == ultima && grupo.iter().all(va_aparte);
        if grupo.len() < 2 && hondo == 0 && !quita && hoja.grupos.len() > 2 {
            return Some(format!("una parte de una sola: {nombres:?}"));
        }
    }
    let dentro = hoja.lineas().filter_map(|l| l.dentro.as_ref());
    dentro.filter_map(|h| falla_de_topes(h, hondo + 1)).next()
}

fn todas(hoja: &Hoja) -> Vec<&Linea> {
    hoja.lineas()
        .flat_map(|l| {
            let dentro = l.dentro.as_ref().map(todas).unwrap_or_default();
            std::iter::once(l).chain(dentro)
        })
        .collect()
}

/// En todas las escenas de la app: ningún menú pasa de los topes, todas sus órdenes están en la tabla, quitar va
/// lo último y nada se repite.
#[test]
fn ningun_menu_de_la_app_pasa_de_los_topes() {
    let mut malos: BTreeMap<String, String> = BTreeMap::new();
    let mut vistos = BTreeSet::new();
    let mut dibujos: HashMap<String, String> = HashMap::new();
    for (nombre, preparar) in ESCENAS {
        let mut s = State::default();
        preparar(&mut s);
        for sobre in lo_que_hay(&s) {
            let hoja = hoja(&s, &sobre);
            let clase = clase(&sobre);
            let mut mal = |que: String| {
                malos
                    .entry(format!("{clase}: {que}"))
                    .or_insert_with(|| (*nombre).to_owned());
            };
            if hoja.vacia() {
                mal("vacío".into());
                continue;
            }
            vistos.insert(clase.clone());
            if let Some(que) = falla_de_topes(&hoja, 0) {
                mal(que);
            }
            let de_orden = matches!(sobre, Sobre::OrdenDeBiblioteca | Sobre::OrdenDeDescargas);
            if hoja.cabecera.is_none() && !de_orden {
                mal("sin cabecera".into());
            }
            let mut ids = BTreeSet::new();
            let mut nombres = BTreeSet::new();
            for l in todas(&hoja) {
                if !ids.insert(l.id.clone()) {
                    mal(format!("«{}» dos veces", l.id));
                }
                if !nombres.insert(l.nombre.clone()) {
                    mal(format!("dos se llaman «{}»", l.nombre));
                }
                let de_la_tabla = tabla::de(&l.id).is_some() || l.id.starts_with("junto-");
                let de_una_lista = l.id.contains(':');
                if !de_la_tabla && !de_una_lista {
                    mal(format!("«{}» no está en la tabla", l.id));
                }
                if l.icono.is_none() && !de_una_lista {
                    mal(format!("«{}» sin dibujo", l.id));
                }
                // Lo mismo, con el mismo dibujo.
                if let Some(icono) = l.icono.filter(|_| !de_una_lista) {
                    let suyo = icono.name.to_owned();
                    let antes = dibujos.entry(l.nombre.clone()).or_insert(suyo.clone());
                    if *antes != suyo {
                        mal(format!("«{}»: {antes:?} y {suyo:?}", l.nombre));
                    }
                }
                if l.id == "bajar-puesto" && l.nombre != "Bajar" {
                    mal(format!("bajar de puesto se llama «{}»", l.nombre));
                }
                if l.no.as_deref() == Some("") {
                    mal(format!("«{}» apagada sin decir por qué", l.nombre));
                }
            }
            let quitan: Vec<bool> = hoja.lineas().map(|l| l.quita).collect();
            if quitan.windows(2).any(|w| w[0] && !w[1]) {
                mal("quitar no va lo último".into());
            }
        }
    }
    let dicho: Vec<String> = malos.iter().map(|(q, e)| format!("{q}  [{e}]")).collect();
    assert!(
        malos.is_empty(),
        "{} fallos:\n{}",
        malos.len(),
        dicho.join("\n")
    );
    // Todo lo del inventario ha salido en alguna escena.
    for clase in [
        "Descarga",
        "DeDentro",
        "Elegidas",
        "Marcados",
        "Suyos",
        "Clase",
        "Sitio",
        "OrdenDeBiblioteca",
        "OrdenDeDescargas",
        "Papelera",
        "Tirado",
        "Compras",
        "Resultado",
        "Modelo",
        "Continuar",
        "Reciente",
        "Seguido",
        "Serie",
        "Carpeta",
        "Invitacion",
        "Aparato",
        "Igual",
        "Conversacion",
        "Mensaje",
        "Fuente",
        "Canal",
        "Buscador",
        "Cine",
        "Visor",
        "Musica",
        "Tema",
        "LoQueSuena",
        "Marca",
        "Disco",
        "Conexion",
        "Aviso",
        "Fondo(Buscar)",
        "Fondo(Descargas)",
        "Fondo(Biblioteca)",
        "Fondo(Ajustes)",
    ] {
        assert!(
            vistos.contains(clase),
            "«{clase}» no sale en ninguna escena"
        );
    }
}

/// Lo que se ve, lo que se guarda y lo que se le pide al Mac.
fn huella(rt: &mut Runtime<State>) -> String {
    let mut dicho = rt.a11y_json();
    dicho.push_str(&format!("{:?}{:?}", rt.state.preferencias, rt.state.cola));
    dicho.push_str(rt.presented_focus_key().unwrap_or_default());
    dicho.push_str(&format!("{:?}", rt.state.dialogo));
    // Lo que se ha pedido ver y espera: a que se encuentre su archivo o a que se mire qué trae.
    let espera = (&rt.state.continuar.pendiente, rt.state.por_abrir.is_some());
    dicho.push_str(&format!("{espera:?}"));
    // Lo que se escribe, las ventanas que se abren y el orden de la música, que no salen en la foto de esa pantalla.
    let s = &rt.state;
    let aparte = (&s.consulta.text, s.cine.otras.len());
    dicho.push_str(&format!(
        "{aparte:?}{:?}{:?}",
        s.musica.cola.temas(),
        s.musica.listas
    ));
    // Las que se ponen y se quitan sin que se vea en esa pantalla.
    for o in crate::ordenes::ORDENES {
        dicho.push_str(
            o.marcada
                .map_or("", |puesta| if puesta(&rt.state) { "1" } else { "0" }),
        );
    }
    dicho
}

fn ha_pedido_algo(rt: &mut Runtime<State>) -> bool {
    rt.file_dialog().is_some()
        || !rt.take_clipboard_read_requests().is_empty()
        || rt.popup_menu().is_some()
        || rt.take_copy_request().is_some()
        || !rt.take_url_requests().is_empty()
        || !rt.take_path_requests().is_empty()
        || !rt.take_quick_look_requests().is_empty()
        || !rt.take_open_with_requests().is_empty()
}

/// El archivo se comprueba en otro hilo: con el Mac cargado tarda en contestar.
fn acaba(rt: &mut Runtime<State>, ya: impl Fn(&mut Runtime<State>) -> bool) -> bool {
    let limite = Instant::now() + Duration::from_secs(10);
    loop {
        if ya(rt) {
            return true;
        }
        if Instant::now() >= limite {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
        // Sin que pase el tiempo: si no, algo que cambia solo taparía una muda.
        rt.frame(0.0);
    }
}

/// Lo que hacen no se ve aquí: la ventana es de macOS, y no hay motores ni sonido.
const SE_VE_FUERA: &[(&str, &str)] = &[
    ("Cine · cine-pantalla", "la ventana la agranda macOS"),
    ("Cine · cine-trozo", "lo hace el reproductor"),
    ("Cine · cine-entero", "lo hace el reproductor"),
    ("Cine · cine-llenar", "lo hace el reproductor"),
    ("Cine · cine-copiar", "lo hace el reproductor"),
    ("Cine · cine-guardar", "lo hace el reproductor"),
    ("Cine · cine-leer", "lo hace el reproductor"),
    ("Cine · cine-datos", "los da el reproductor"),
    ("Cine · salida", "lo hace el reproductor"),
    (
        "Cine · dormir",
        "se ve en los controles, que aquí están apartados",
    ),
    ("Suyos · visto", "se apunta en la base"),
    ("Invitacion · mandar", "la invitación la da el taller"),
    ("Invitacion · llevado", "lo cuenta el taller"),
    ("Carpeta · probar", "lo mira el taller"),
    ("Conversacion · ir", "la conversación se lee del disco"),
    (
        "Buscador · buscador",
        "en esa escena ya está abierto su cuadro",
    ),
];

/// Escenas en las que, entre todas, sale de todo.
const RECORRIDO: [&str; 30] = [
    "cola-larga",
    "descarga-un-archivo-al-final",
    "descargas-terminadas",
    "elegidas",
    "biblioteca-rejilla",
    "musica-canciones",
    "musica-listas",
    "musica-entera-cola",
    "cine-capitulos",
    "visor-imagen",
    "lectura-pdf",
    "libro",
    "resultados",
    "resultados-serie",
    "explorar",
    "continuar",
    "seguidos",
    "carpetas-lista",
    "carpetas-llevado",
    "carpetas-de-otro",
    "casa-con-gente",
    "conversaciones",
    "conversacion-larga",
    "fuentes",
    "indexador",
    "asistente-es-esta-otras",
    "asistente-consejo",
    "descargas-series",
    "biblioteca-papelera",
    "compras",
];

/// La clave de lo que está dentro de una lista, para ir a ello aunque quede más abajo.
fn clave_en_su_lista(s: &State, sobre: &Sobre) -> Option<String> {
    Some(match sobre {
        Sobre::Sitio(Sitio::Favoritos, _) => "sitio-favoritos".to_owned(),
        Sobre::Tirado(apunte) => {
            let tirados = &s.biblioteca.papelera;
            let suyo = tirados.iter().find(|p| p.apunte == *apunte)?;
            format!("tirado-{}", suyo.a.display())
        }
        Sobre::DeDentro(indice) => format!("archivo-{indice}"),
        Sobre::Marca => "recoger-lateral".to_owned(),
        Sobre::Disco => "disco".to_owned(),
        Sobre::Conexion => "conexion".to_owned(),
        Sobre::Aviso(_) => "aviso-abajo".to_owned(),
        Sobre::Seguido(id) => format!("persona-{id}"),
        Sobre::Aparato(huella) => format!("aparato-{huella}"),
        Sobre::Igual(id) => format!("igual-{id}"),
        Sobre::Invitacion(_, id) => format!("invitacion-{id}"),
        Sobre::Continuar(obra) => crate::continuar::clave_de(obra),
        Sobre::Canal(id) => id.clone(),
        Sobre::MiTema(id) => format!("tema-suyo-{id}"),
        Sobre::MiExtension(id) => format!("interruptor-extension-{id}"),
        Sobre::Buscador(id) => {
            let propios = &s.preferencias.indexadores;
            format!("fuente-{}", propios.iter().find(|b| b.id == *id)?.nombre)
        }
        _ => return None,
    })
}

/// Pulsa ahí con el botón derecho, mira el menú que sale y lo cierra.
fn con_el_derecho(rt: &mut Runtime<State>, (x, y): (f32, f32), mirar: impl FnOnce(&PopupMenu)) {
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    // El clic llega con el fotograma siguiente.
    rt.frame(0.03);
    let Some(menu) = rt.popup_menu() else {
        return;
    };
    mirar(menu);
    rt.resolve_popup(None).expect("se cierra");
    rt.frame(0.03);
}

/// Pulsando de verdad con el botón derecho en lo que se ve: en cada sitio sale el menú de lo que hay debajo.
#[test]
fn con_el_boton_derecho_cada_sitio_abre_el_suyo() {
    use rune::rune_a11y::Action;
    let mut faltan: BTreeSet<String> = [
        "Descarga",
        "DeDentro",
        "Elegidas",
        "Marcados",
        "Suyos",
        "Clase",
        "Sitio",
        "Papelera",
        "Tirado",
        "Compras",
        "Resultado",
        "Modelo",
        "Continuar",
        "Reciente",
        "Seguido",
        "Serie",
        "Carpeta",
        "Invitacion",
        "Aparato",
        "Igual",
        "Conversacion",
        "Mensaje",
        "Fuente",
        "Canal",
        "Buscador",
        "Cine",
        "Visor",
        "Musica",
        "Tema",
        "LoQueSuena",
        "Marca",
        "Disco",
        "Conexion",
        "Aviso",
        "Fondo(Buscar)",
        "Fondo(Asistente)",
        "Fondo(Descargas)",
        "Fondo(Biblioteca)",
        "Fondo(Compartir)",
        "Fondo(Fuentes)",
        "Fondo(Ajustes)",
    ]
    .map(str::to_owned)
    .into();
    // Sus sitios propios, por si en el recorrido queda debajo de otra cosa o no se llega a ver.
    let propias = [
        "resultados-marcados",
        "descargas",
        "biblioteca-lista",
        "musica",
        "musica-barra",
        "reproductor",
        "asistente",
        "ajustes",
        "carpetas-en-marcha",
        "carpetas-a-cualquiera",
        "canales",
        "canal",
        "fuentes-sin-clave",
        "fuentes-motivos",
        "serie-seguida",
        "seguidos-ajustes",
        "continuar-muchas",
        "musica-entera",
        "asistente-obra",
        "casa-iguales",
    ];
    for nombre in RECORRIDO.into_iter().chain(propias) {
        let mut rt = escena(nombre);
        let pantalla = rt.state.pantalla;
        // Un aviso se va a los pocos segundos.
        if let Some(a) = &mut rt.state.aviso {
            a.hasta = Some(f64::INFINITY);
        }
        let hay = lo_que_hay(&rt.state);
        let esperados: Vec<(String, PopupMenu)> = hay
            .iter()
            .filter(|x| faltan.contains(&clase(x)))
            .filter(|x| !matches!(x, Sobre::Fondo(p) if *p != pantalla))
            .map(|x| (clase(x), hoja(&rt.state, x).para_macos()))
            .collect();
        // Donde algo contesta al botón derecho, tres de cada fila de iguales; y donde no hay nada, una cuadrícula.
        let mut iguales: HashMap<[i32; 3], usize> = HashMap::new();
        let mut puntos: Vec<(f32, f32)> = Vec::new();
        for (_, n) in &rt.accessibility_tree().nodes {
            let Some(b) = n
                .bounds()
                .filter(|_| n.supports_action(Action::ShowContextMenu))
            else {
                continue;
            };
            let (x, y) = ((b.x0 + b.x1) / 2.0, (b.y0 + b.y1) / 2.0);
            let forma = [b.x0, b.x1 - b.x0, b.y1 - b.y0].map(|v| v.round() as i32);
            let van = iguales.entry(forma).or_default();
            *van += 1;
            if *van <= 3 || b.x1 < 240.0 {
                puntos.push((x as f32, y as f32));
            }
        }
        let vacio = [300.0, 700.0, 1080.0].map(|x| [110.0, 420.0, 700.0].map(|y| (x, y)));
        puntos.extend(vacio.into_iter().flatten());
        let con_clave: Vec<(&Sobre, String)> = hay
            .iter()
            .filter_map(|x| Some((x, clave_en_su_lista(&rt.state, x)?)))
            .collect();
        for (sobre, clave) in con_clave {
            if !faltan.contains(&clase(sobre)) {
                continue;
            }
            let suya = clave.clone();
            rt.update(move |_, tx| tx.scroll_into_view(suya));
            for _ in 0..12 {
                rt.frame(0.1);
            }
            let elementos = rt.elements();
            let ella = elementos.iter().find(|e| {
                e.key.as_deref() == Some(&clave) && e.visible[2] > 4.0 && e.visible[3] > 4.0
            });
            let Some([x, y, w, h]) = ella.map(|e| e.visible) else {
                continue;
            };
            let esperado = hoja(&rt.state, sobre).para_macos();
            // Lejos de los botones que tenga a la derecha.
            con_el_derecho(&mut rt, (x + w * 0.3, y + h / 2.0), |menu| {
                if *menu == esperado {
                    faltan.remove(&clase(sobre));
                }
            });
        }
        for (x, y) in puntos {
            if !esperados.iter().any(|(c, _)| faltan.contains(c)) {
                break;
            }
            con_el_derecho(&mut rt, (x, y), |menu| {
                let suyo = esperados.iter().find(|(c, esperado)| {
                    // El del lateral es otro sitio.
                    esperado == menu && (!c.starts_with("Fondo") || x > 240.0)
                });
                if let Some((c, _)) = suyo {
                    faltan.remove(c);
                }
            });
        }
        eprintln!("{nombre}: faltan {faltan:?}");
        if faltan.is_empty() {
            return;
        }
    }
    panic!("al pulsar no sale el de: {faltan:?}");
}

/// Una orden que hay que probar: en qué escena, cuál de sus cosas la tiene, de qué clase es y la orden.
type PorProbar = (&'static str, usize, String, String);

/// La orden, sin decir de cuál de las cosas de una lista.
fn que_es(id: &str) -> &str {
    if id.starts_with("orden:") {
        id
    } else {
        id.split(':').next().unwrap_or_default()
    }
}

/// Las que se pueden elegir en los menús de una escena, con la sección en la que están.
fn las_de(nombre: &'static str) -> Vec<(&'static str, PorProbar)> {
    let s = escena(nombre).state;
    let mut hay = Vec::new();
    for (puesto, sobre) in lo_que_hay(&s).iter().enumerate() {
        let hoja = hoja(&s, sobre);
        let pueden = todas(&hoja)
            .into_iter()
            .filter(|l| l.se_puede() && l.dentro.is_none())
            // Elegir de una lista lo que ya está puesto no cambia nada, y así tiene que ser.
            .filter(|l| !(l.id.contains(':') && l.marcada == Some(true)))
            // Abre su propia ventana, y aquí no se abre ninguna.
            .filter(|l| l.id != "orden:navegador");
        let donde = s.pantalla.id();
        hay.extend(pueden.map(|l| (donde, (nombre, puesto, clase(sobre), l.id.clone()))));
    }
    hay
}

/// Las de todo el recorrido, una vez por sección y clase de cosa: con mil descargas, pausar es siempre pausar. Por
/// sección, porque «Ver su ficha» iba en Buscar y en el asistente no enseñaba nada.
static POR_PROBAR: LazyLock<Vec<PorProbar>> = LazyLock::new(|| {
    let montadas = RECORRIDO.map(|nombre| std::thread::spawn(move || las_de(nombre)));
    let mut vistas = BTreeSet::new();
    let mut hay = Vec::new();
    for (donde, orden) in montadas
        .into_iter()
        .flat_map(|m| m.join().expect("se monta"))
    {
        if vistas.insert((donde, orden.2.clone(), que_es(&orden.3).to_owned())) {
            hay.push(orden);
        }
    }
    hay
});

/// Se abre cada menú de verdad y se elige cada una de sus órdenes: todas hacen algo, o dicen por qué no. Cada una va en
/// una escena recién montada, que es lo que tarda: por eso se reparten y van a la vez.
macro_rules! cada_orden_hace_algo {
    ($($trozo:ident $puesto:literal)*) => {
        mod cada_orden_de_cada_menu_hace_algo {
            const TROZOS: usize = [$($puesto),*].len();
            $(#[test]
            fn $trozo() {
                super::hacen_algo($puesto, TROZOS);
            })*
        }
    };
}

cada_orden_hace_algo! {
    trozo_a 0 trozo_b 1 trozo_c 2 trozo_d 3 trozo_e 4 trozo_f 5
    trozo_g 6 trozo_h 7 trozo_i 8 trozo_j 9 trozo_k 10 trozo_l 11
}

fn hacen_algo(trozo: usize, trozos: usize) {
    let mut mudas = Vec::new();
    let hay = POR_PROBAR.len();
    assert!(hay > 500, "solo hay {hay} por probar");
    for (nombre, puesto, clase_suya, id) in POR_PROBAR.iter().skip(trozo).step_by(trozos) {
        let mut rt = escena(nombre);
        let sobre = lo_que_hay(&rt.state).swap_remove(*puesto);
        assert_eq!(
            clase(&sobre),
            *clase_suya,
            "{nombre}: han cambiado de sitio"
        );
        let antes = huella(&mut rt);
        let se_veia = lo_que_se_ve(&rt);
        rt.update(move |s, tx| abrir(s, sobre, (300.0, 200.0), tx));
        rt.frame(0.02);
        rt.resolve_popup(Some(id)).expect("está en el menú");
        rt.frame(0.04);
        // Un aviso se va solo: con el Mac cargado ya no estaría al acabar de pintarse todo.
        let enseguida = huella(&mut rt) != antes;
        rt.settle_all();
        assert!(rt.state.menus.abierto.is_none());
        let de_que = id.split(':').next().unwrap_or_default();
        let quien = format!("{clase_suya} · {de_que}");
        let fuera = SE_VE_FUERA.iter().any(|(suya, _)| *suya == quien);
        let hace_algo = |rt: &mut Runtime<State>| huella(rt) != antes || ha_pedido_algo(rt);
        if !enseguida && !fuera && !acaba(&mut rt, hace_algo) {
            mudas.push(format!("{nombre}: {clase_suya} · {id}"));
            continue;
        }
        // La que dice que enseña algo o que lleva a un sitio, que se vea.
        let ensena = ["ficha", "ir", "ver"].contains(&que_es(id));
        let se_ve = |rt: &mut Runtime<State>| lo_que_se_ve(rt) != se_veia || ha_pedido_algo(rt);
        if ensena && !fuera && !acaba(&mut rt, se_ve) {
            mudas.push(format!("{nombre}: {clase_suya} · {id}, sin que se vea"));
        }
    }
    assert!(
        mudas.is_empty(),
        "{} mudas:\n{}",
        mudas.len(),
        mudas.join("\n")
    );
}

/// Cambiar algo de puesto es subirlo o bajarlo, que no es lo mismo que descargarlo.
#[test]
fn bajar_de_puesto_no_se_llama_descargar() {
    use undaload_idioma::{Idioma, con};
    const MUEVEN: [&str; 5] = ["Clase", "Sitio", "Tema", "PorVer", "Musica"];
    let mut mueven = BTreeSet::new();
    for (nombre, preparar) in ESCENAS {
        let mut s = State::default();
        preparar(&mut s);
        let hay = lo_que_hay(&s).into_iter();
        for sobre in hay.filter(|x| MUEVEN.contains(&clase(x).as_str())) {
            for (idioma, arriba, abajo) in [
                (Idioma::Espanol, "Subir", "Bajar"),
                (Idioma::Ingles, "Move Up", "Move Down"),
                (Idioma::Chino, "上移", "下移"),
            ] {
                let hoja = con(idioma, || hoja(&s, &sobre));
                let lineas = todas(&hoja).into_iter();
                let de_mover =
                    lineas.filter(|l| ["subir", "bajar-puesto"].contains(&l.id.as_str()));
                for l in de_mover {
                    let queda = if l.id == "subir" { arriba } else { abajo };
                    assert_eq!(l.nombre, queda, "{nombre}: {sobre:?}");
                    mueven.insert(clase(&sobre));
                }
            }
        }
    }
    for que in MUEVEN {
        assert!(mueven.contains(que), "ninguna escena mueve de sitio: {que}");
    }
}

/// En la Papelera y en las compras no se ven los archivos de la Biblioteca: cambiar cómo se ven no se notaría hasta
/// volver a ella.
#[test]
fn lo_de_la_biblioteca_no_se_toca_donde_no_se_ve() {
    let toca = |s: &State, sobre: &Sobre| {
        let hoja = hoja(s, sobre);
        let ids: Vec<String> = todas(&hoja).into_iter().map(|l| l.id.clone()).collect();
        let suyas = ["ver-como", "ordenar-por", "filtrar"];
        ids.iter().any(|id| suyas.iter().any(|x| id.starts_with(x)))
    };
    let del_lateral = Sobre::Fondo(Pantalla::Biblioteca);
    let s = escena("biblioteca-rejilla").state;
    assert_eq!(Sobre::del_fondo(&s), del_lateral);
    assert!(toca(&s, &del_lateral));
    for (nombre, suyo) in [
        ("biblioteca-papelera", Sobre::Papelera),
        ("compras", Sobre::Compras),
        ("compras-sin-entrar", Sobre::Compras),
        ("biblioteca-espacio", del_lateral.clone()),
    ] {
        let s = escena(nombre).state;
        assert_eq!(Sobre::del_fondo(&s), suyo, "{nombre}");
        assert!(!toca(&s, &suyo) && !toca(&s, &del_lateral), "{nombre}");
        assert!(!hoja(&s, &suyo).vacia(), "{nombre}");
    }

    let mut s = escena("biblioteca-papelera").state;
    let tirado = Sobre::Tirado(s.biblioteca.papelera[0].apunte);
    let suyo = ["Devolver · Mostrar en el Finder", "Borrar…"];
    assert_eq!(dicho(&s, &tirado), suyo);
    // Ya no está: no se abre nada.
    s.biblioteca.papelera.clear();
    assert!(hoja(&s, &tirado).vacia());
}

/// Lo que se ve de un menú, parte a parte. Lo de dentro de una línea va detrás de su nombre.
fn dicho(s: &State, sobre: &Sobre) -> Vec<String> {
    let una = |l: &Linea| match (&l.dentro, &l.no) {
        (Some(h), _) => {
            let dentro: Vec<&str> = h.lineas().map(|l| l.nombre.as_str()).collect();
            format!("{} [{}]", l.nombre, dentro.join(", "))
        }
        (_, Some(no)) => format!("{} ({no})", l.nombre),
        _ => l.nombre.clone(),
    };
    let partes = hoja(s, sobre).grupos;
    partes
        .iter()
        .map(|g| g.iter().map(una).collect::<Vec<_>>().join(" · "))
        .collect()
}

#[test]
fn un_libro_va_al_lector_y_una_serie_baja_lo_que_falta() {
    // Con un Kindle conectado, un libro que él no abre se le envía pasado, y se puede dejar en EPUB.
    let s = escena("menu-libro-con-kindle").state;
    let Some(sobre) = s.menus.abierto.as_ref().and_then(|a| a.muestra.clone()) else {
        panic!("la escena abre uno");
    };
    let de_un_libro = dicho(&s, &sobre).join(" · ");
    for si in ["Enviar al Kindle · Enviar por AirDrop", "Pasar a EPUB"] {
        assert!(de_un_libro.contains(si), "{si}: {de_un_libro}");
    }
    // De lo que se sigue, lo que falta es lo primero.
    let s = escena("siguiendo").state;
    let serie = dicho(&s, &Sobre::Serie("Caminandes".into()));
    assert!(serie[0].starts_with("Descargar los "), "{serie:?}");
}

/// Escrito a mano: ni sobra ni falta ninguna orden según cómo esté cada cosa.
#[test]
fn cada_menu_lleva_lo_suyo_segun_su_estado() {
    let s = escena("menu-bajando").state;
    let de = |s: &State, estado: &dyn Fn(&crate::state::Fila) -> bool| {
        let filas = s.filas();
        let suya = filas.iter().find(|f| estado(f)).expect("hay una así");
        dicho(s, &Sobre::Descarga(suya.id.clone()))
    };
    let espera = |f: &crate::state::Fila| s.cola.get(1) == Some(&f.id);
    assert_eq!(
        de(&s, &espera),
        [
            "Empezar ya · En la cola [Poner primera, Poner la última, Dejar en pausa, Descargar en orden, \
             Para esta noche]",
            "Mostrar en el Finder · Copiar el enlace para compartir · Comprobar los trozos",
            "Quitar…"
        ]
    );

    // De la Biblioteca, una película vista a medias.
    let s = escena("menu-biblioteca").state;
    let id = s.biblioteca.fichas[0].e.id;
    assert_eq!(
        dicho(&s, &Sobre::Suyos(vec![id])),
        [
            "Ver · Ver en la tele… · Poner a continuación · Marcar como visto · Quitar de Favoritos",
            "Vista rápida · Abrir con su app · Abrir en otra ventana · Ver sin apuntarlo · Mostrar en el Finder",
            "Cambiar el nombre… · Mover a otra carpeta… · Clasificar [Añadir a una colección…, \
             Etiquetas…, No es esta obra…, Es para adultos] · Copiar y convertir [Duplicar, Comprimir…, \
             Convertir para la tele, Convertir a HEVC, ProRes o GIF…, Sacar el sonido…] · Más como este",
            "Enviar por AirDrop, Mensajes o Correo… · Compartir con cualquiera por torrent y eD2k… · Qué es… · \
             Comprobar que está entero · Analizar",
            "Mover a la Papelera"
        ]
    );

    // De varias cosas, solo lo que admiten todas.
    let todas: Vec<i64> = s.biblioteca.fichas.iter().map(|f| f.e.id).collect();
    let varias = dicho(&s, &Sobre::Suyos(todas)).join(" · ");
    for no in [
        "Cambiar el nombre…",
        "Vista rápida",
        "Qué es…",
        "Ver en la tele…",
    ] {
        assert!(!varias.contains(no), "{no}: {varias}");
    }

    // Lo que falta por analizar lo dice una vez y no deja tocar el archivo.
    let s = escena("menu-sin-analizar").state;
    let Some(sobre) = s.menus.abierto.as_ref().and_then(|a| a.muestra.clone()) else {
        panic!("la escena abre uno");
    };
    let sin_mirar = dicho(&s, &sobre).join(" · ");
    assert_eq!(
        sin_mirar.matches("falta analizarla").count(),
        1,
        "{sin_mirar}"
    );
    for no in ["Finder", "Enviar", "Mover a otra"] {
        assert!(!sin_mirar.contains(no), "{no}: {sin_mirar}");
    }

    // Algo encontrado: se baja, y si ya está en Descargas se va a verlo.
    let mut s = escena("menu-resultado").state;
    let r = s.resultados[0].clone();
    let suya = s.grupos[0].clave.clone();
    let encontrado = Sobre::Resultado(Box::new(r), Some(suya.clone()));
    assert_eq!(
        dicho(&s, &encontrado),
        [
            "Descargar · Buscar otras versiones",
            "Ver sus versiones · Quiero verlo · Más como este",
            "Copiar el nombre · Copiar el enlace · Ver su ficha"
        ]
    );
    s.alternar_obra(&suya);
    // «Recoger» es también ir a por algo, como en «Recoger los .torrent solos». Lo que deja de verse se oculta.
    assert_eq!(
        dicho(&s, &encontrado)[1],
        "Ocultar sus versiones · Quiero verlo · Más como este"
    );

    // Lo que se sigue: a alguien se le busca; una película se espera.
    let mut s = escena("menu-seguido").state;
    let alguien = s.preferencias.personas[0].clone();
    assert_eq!(
        dicho(&s, &Sobre::Seguido(alguien.id.clone())),
        ["Buscar lo suyo", "Dejar de seguir"]
    );
    let pelicula = crate::seguir_webs::Seguido::Pelicula {
        titulo: "Sintel".to_owned(),
        año: Some(2010),
    };
    s.preferencias.personas[0].id = pelicula.id();
    assert_eq!(
        dicho(&s, &Sobre::Seguido(pelicula.id())),
        ["Buscarla ahora · Descargarla sola", "Ya no la espero"]
    );

    // El fondo de una pantalla lleva lo de ella.
    let s = escena("menu-fondo-descargas").state;
    assert_eq!(
        dicho(&s, &Sobre::Fondo(Pantalla::Descargas)),
        [
            "Añadir una descarga… · Añadir lo copiado · Pausar todas · Continuar todas",
            "Ver como [Filas, Columnas] · Buscar en Descargas · Abrir la carpeta de descargas",
            "Ordenar por [Estado, Nombre, Tamaño, Velocidad, Fecha] · Traer de otro programa… · Modo tranquilo · Al acabar todo [Salir de Undaload, Dormir el Mac, Apagar el Mac]"
        ]
    );

    // Con muchas, también; sin saber dónde se guarda, no hay carpeta que abrir.
    let mut s = escena("mil-descargas").state;
    let suyo = |s: &State| dicho(s, &Sobre::Fondo(Pantalla::Descargas)).join(" · ");
    assert!(suyo(&s).contains("Buscar en Descargas · Abrir la carpeta de descargas"));
    s.entorno.descargas = None;
    assert!(!suyo(&s).contains("carpeta"));
    assert_eq!(dicho(&s, &Sobre::Disco), ["Hacer sitio"]);

    // En el sitio en el que ya se está no se ofrece ir a él.
    let s = escena("descargas").state;
    let aqui = dicho(&s, &Sobre::Fondo(Pantalla::Descargas)).join(" · ");
    let alli = dicho(&s, &Sobre::Fondo(Pantalla::Ajustes)).join(" · ");
    assert!(!aqui.contains("Ir a Descargas") && alli.contains("Ir a Ajustes"));
}

/// Con el ratón y con el teclado, en la ventana de la app: el menú lo pinta ella y hace lo que se elige.
#[test]
fn se_abre_con_el_boton_derecho_y_con_el_teclado_y_se_elige_de_las_dos_formas() {
    use rune::{Key, KeyEvent};
    let montar = || {
        let preparar = ESCENAS
            .iter()
            .find(|(n, _)| *n == "cola-larga")
            .expect("está")
            .1;
        let mut rt = crate::app_aislada().headless_runtime((1120.0, 740.0), Env::default());
        preparar(&mut rt.state);
        rt.frame(0.0);
        rt.settle_all();
        rt
    };
    let id = |rt: &Runtime<State>| rt.state.cola[1].clone();
    let medio = |rt: &Runtime<State>, clave: &str| {
        let hay = rt.elements();
        let e = hay.iter().find(|e| e.key.as_deref() == Some(clave));
        let [x, y, w, h] = e.unwrap_or_else(|| panic!("no está «{clave}»")).rect;
        (x + w / 2.0, y + h / 2.0)
    };

    // Con el ratón.
    let mut rt = montar();
    let suya = id(&rt);
    let fila = format!("descarga-{suya}");
    let (x, y) = medio(&rt, &fila);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.02);
    assert!(rt.state.menus.abierto.is_some(), "no se abre");
    let (x, y) = medio(&rt, "menu-junto-En la cola");
    rt.pointer_move(x, y);
    rt.frame(0.04);
    let (x, y) = medio(&rt, "menu-primera");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.06);
    rt.settle_all();
    assert_eq!(rt.state.cola[0], suya);
    assert!(rt.find("menu").is_none(), "sigue abierto");

    // Con el teclado: Mayús+F10, las letras y las flechas. Escape cierra uno y no toca nada más.
    let mut rt = montar();
    let suya = id(&rt);
    let fila = format!("descarga-{suya}");
    rt.update(move |_, tx| tx.focus_when_shown_in(fila, "abrir-ficha", true));
    rt.frame(0.02);
    let con_mayusculas = |key| KeyEvent {
        key,
        mods: rune::Mods {
            shift: true,
            ..rune::Mods::default()
        },
    };
    rt.key(con_mayusculas(Key::Function(10)));
    rt.frame(0.04);
    assert!(rt.find("menu").is_some(), "Mayús+F10 no lo abre");
    for tecla in [Key::Text("en la".into()), Key::Right, Key::Escape] {
        rt.key(KeyEvent::from(tecla));
        rt.frame(0.05);
    }
    assert!(
        rt.find("menu").is_some(),
        "Escape cierra solo lo de al lado"
    );
    for tecla in [Key::Right, Key::Enter] {
        rt.key(KeyEvent::from(tecla));
        rt.frame(0.06);
    }
    rt.settle_all();
    assert_eq!(rt.state.cola[0], suya);
}

/// «Más como este» se lo pide a Undine, y la conversación se guarda: de lo que se busca en privado y de lo de adultos, no sale.
#[test]
fn mas_como_este_se_le_pide_a_undine_menos_en_privado() {
    use undaload_sources::Category;
    let mut s = escena("menu-resultado").state;
    let mut r = s.resultados[0].clone();
    let esta = |s: &State, r: &crate::state::Resultado| {
        dicho(s, &Sobre::Resultado(Box::new(r.clone()), None))
            .join(" · ")
            .contains("Más como este")
    };
    assert!(esta(&s, &r));
    let antes = r.hit.category;
    for otra in [Category::Modelos, Category::Adult, Category::Recursos] {
        r.hit.category = otra;
        assert!(!esta(&s, &r), "{otra:?}");
    }
    r.hit.category = antes;
    if let Some(b) = &mut s.busqueda {
        b.privada = true;
    }
    assert!(s.busqueda.is_none() || !esta(&s, &r));
    s.busqueda = None;

    s.borrador = rune::TextEdit::new("a medias");
    crate::mas_como_este::pedir(&mut s, &r);
    let pedido = s
        .mensajes
        .iter()
        .find(|m| m.rol == crate::state::Rol::Usuario)
        .expect("lo ve la persona, con sus palabras");
    assert!(
        pedido.texto.starts_with("Quiero algo parecido a «"),
        "{}",
        pedido.texto
    );
    assert_eq!(s.pantalla, Pantalla::Asistente);
    assert_eq!(
        s.borrador.text, "a medias",
        "lo que se escribía no se pierde"
    );
}
