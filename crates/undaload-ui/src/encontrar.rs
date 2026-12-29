//! De lo que se pide al asistente a lo que se contesta: qué se ha pedido exactamente, cuándo se sabe lo bastante para
//! decidir y qué se dice. Por aquí pasan sus búsquedas, las herramientas de sus tareas y lo que propone bajar.

use std::sync::Arc;

use undaload_brain::acciones::Faena;
use undaload_brain::assistant::{self, SearchPlan};
use undaload_sources::Category;
use undaload_sources::entera::Familia;
use undaload_sources::programa::Sistema;
use undaload_sources::rank;
use undaload_sources::senas::{self, Relacion, Senas};
use undaload_sources::source::SourceKind;

use crate::consultor::Filtros;
use crate::dictamen::{self, Dictamen};
use crate::rondas::{self, Marcha};
use crate::state::{Busqueda, Mensaje, Resultado, Rol, State};

/// Lo que se ha pedido, separado: cómo se llama y qué tiene que cumplir. Solo lo que ha dicho la persona: lo que la app
/// pone por costumbre no hace que algo deje de ser lo pedido.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PedidoDicho {
    pub nombre: String,
    /// La obra de la que se partía, si se ha pedido aquella en la que se basa.
    pub de: Option<String>,
    pub senas: Senas,
    pub filtros: Filtros,
    /// Quien la hizo, según su ficha.
    pub autores: Vec<String>,
    /// La fuente de la que se quiere, si se nombra.
    pub fuente: Option<SourceKind>,
}

/// «Open TTD, el de los trenes»: el modelo puede tomar el «open» por una orden y quedarse con «TTD».
#[must_use]
pub(crate) fn con_su_open(consulta: &str, dicho: &str) -> String {
    let palabras = |t: &str| -> Vec<String> {
        t.split_whitespace()
            .map(|p| rank::plegar(p).to_lowercase())
            .collect()
    };
    let frase = dicho.split([',', ';', ':', '.']).next().unwrap_or(dicho);
    let (frase, suya) = (palabras(frase), palabras(consulta));
    match frase.split_first() {
        Some((open, resto)) if open == "open" && !suya.is_empty() && resto == suya => {
            format!("Open {consulta}")
        }
        _ => consulta.to_owned(),
    }
}

/// De dónde se quiere, si se dice, y lo que queda del nombre: «datos de población del banco mundial» es «población», del
/// Banco Mundial. La Wikipedia entera, para llevársela, solo la reparte Kiwix.
fn de_donde(nombre: &str, dicho: &str, senas: &Senas) -> Option<(SourceKind, String)> {
    const DICHAS: [(&str, SourceKind); 9] = [
        ("banco mundial", SourceKind::WorldBank),
        ("world bank", SourceKind::WorldBank),
        ("kiwix", SourceKind::Kiwix),
        ("proyecto gutenberg", SourceKind::Gutenberg),
        ("project gutenberg", SourceKind::Gutenberg),
        ("librivox", SourceKind::LibriVox),
        ("wikisource", SourceKind::Wikisource),
        ("internet archive", SourceKind::InternetArchive),
        ("archive.org", SourceKind::InternetArchive),
    ];
    const DE_ENLACE: [&str; 13] = [
        "de", "del", "en", "la", "el", "los", "datos", "data", "from", "the", "of", "on", "in",
    ];
    if matches!(
        senas.clase,
        Some(Category::Programas | Category::Android | Category::Modelos)
    ) {
        return None;
    }
    let llano = |t: &str| rank::plegar(t).to_lowercase();
    let frase = llano(dicho);
    let fuente = DICHAS
        .iter()
        .find(|(n, _)| frase.contains(n))
        .map(|(_, f)| *f);
    if fuente.is_none() && llano(nombre).split_whitespace().any(|p| p == "wikipedia") {
        return Some((SourceKind::Kiwix, sin_palabras(nombre, &["kiwix"])));
    }
    let suyas: Vec<&str> = DICHAS
        .iter()
        .filter(|(_, f)| Some(*f) == fuente)
        .flat_map(|(n, _)| n.split_whitespace())
        .collect();
    let mut quedan: Vec<&str> = nombre
        .split_whitespace()
        .filter(|p| !suyas.contains(&llano(p).as_str()))
        .collect();
    let de_enlace = |p: Option<&&str>| p.is_some_and(|p| DE_ENLACE.contains(&llano(p).as_str()));
    while de_enlace(quedan.last()) {
        quedan.pop();
    }
    // «El» y «la» de delante pueden ser del título; lo de delante solo sobra si son datos.
    if fuente == Some(SourceKind::WorldBank) {
        while de_enlace(quedan.first()) {
            quedan.remove(0);
        }
    }
    // Si no queda nada, lo que se nombraba era ella.
    fuente
        .filter(|_| !quedan.is_empty())
        .map(|f| (f, quedan.join(" ")))
}

fn sin_palabras(nombre: &str, sobran: &[&str]) -> String {
    nombre
        .split_whitespace()
        .filter(|p| !sobran.contains(&p.to_lowercase().as_str()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Un catálogo de datos o de enciclopedias: lo suyo no es de ninguna clase de las de siempre.
pub(crate) fn es_de_datos(fuente: Option<SourceKind>) -> bool {
    matches!(fuente, Some(SourceKind::WorldBank | SourceKind::Kiwix))
}

/// «The novel Apocalypse Now is based on»: el modelo contesta cuál es, pero lo que se quería era encontrarla. Si se
/// pregunta, la respuesta era eso.
pub(crate) fn en_que_se_basa(dicho: &str) -> Option<SearchPlan> {
    if dicho.contains(['?', '¿', '？']) {
        return None;
    }
    let senas = senas::leer(dicho);
    let query = senas.parte_de?;
    let category = match senas.clase {
        Some(Category::Libros) => assistant::Category::Books,
        _ => assistant::Category::Other,
    };
    Some(SearchPlan {
        query,
        category,
        language: senas.idioma.map(str::to_owned),
        quality: None,
        max_size_gb: None,
        open_source: false,
        install: false,
        then: Vec::new(),
    })
}

/// Lo que se contestó y lo que hace falta para enseñarlo.
#[derive(Clone, Debug, PartialEq)]
pub struct Veredicto {
    pub dictamen: Dictamen,
    /// Dónde se ha mirado.
    pub mirado: String,
    /// Se ve también todo lo de la obra.
    pub desplegado: bool,
    /// Se ven también las otras mejores.
    pub otras: bool,
}

/// Lo que se pide con `plan`, dicho con las palabras de `dicho`.
#[must_use]
pub fn pedido(plan: &SearchPlan, dicho: &str) -> PedidoDicho {
    let dicho = &cifras_aparte(dicho);
    let mut senas = senas::leer(dicho);
    if senas.años.is_empty() {
        // El año que ha dicho, aunque solo se entienda junto al título que ha puesto quien lo tradujo.
        let suyos = senas::leer(&plan.query).años;
        senas.años = suyos
            .into_iter()
            .filter(|a| dicho.contains(&a.to_string()))
            .collect();
    }
    let sin_idioma = crate::entera::sin_idioma(&plan.query);
    let consulta = sin_idioma.as_ref().map_or(plan.query.as_str(), |(t, _)| t);
    let nombre = sin_condiciones(consulta, &senas);
    let de_donde = de_donde(&nombre, dicho, &senas);
    let (fuente, nombre) = de_donde.map_or((None, nombre), |(f, n)| (Some(f), n));
    let nombre = con_su_medida(nombre, dicho, plan, &senas);
    let mut senas = senas.sin_lo_del_nombre(&nombre);
    // Hay un modelo de IA para cada palabra: solo se cuentan si se ha entendido que se quiere uno.
    if senas.clase.is_none() && plan.category == assistant::Category::AiModels {
        senas.clase = Some(Category::Modelos);
    }
    // Lo que no está en su frase, pero sí en lo que buscaba antes: «y en inglés».
    let del_plan = senas::leer(&plan.query);
    if senas.años.is_empty() {
        senas.años = del_plan.sin_lo_del_nombre(&nombre).años;
    }
    let mut filtros = Filtros::de_plan(plan);
    if filtros.idioma.is_none() {
        let suyo = senas.idioma.or(sin_idioma.as_ref().map(|(_, i)| *i));
        filtros.idioma = suyo.map(str::to_owned);
    }
    filtros.resolucion = filtros.resolucion.or(senas.lineas);
    filtros.max_bytes = filtros.max_bytes.or(senas.max_bytes);
    filtros.extension = senas.extension.map(str::to_owned);
    PedidoDicho {
        nombre,
        de: None,
        senas,
        filtros,
        autores: Vec::new(),
        fuente,
    }
}

/// En chino el año va pegado al título: «诺斯费拉图1922».
fn cifras_aparte(dicho: &str) -> String {
    let de_alli = |c: char| ('\u{4e00}'..='\u{9fff}').contains(&c);
    let mut aparte = String::with_capacity(dicho.len());
    let mut antes = ' ';
    for c in dicho.chars() {
        if de_alli(antes) && c.is_ascii_digit() || antes.is_ascii_digit() && de_alli(c) {
            aparte.push(' ');
        }
        aparte.push(c);
        antes = c;
    }
    aparte
}

/// «El phi 4 de 14b»: los miles de millones de un modelo son parte de su nombre, y quien separa el nombre se los puede dejar.
/// Sin ellos valdría cualquiera de su familia.
fn con_su_medida(nombre: String, dicho: &str, plan: &SearchPlan, senas: &Senas) -> String {
    let de_modelos = senas.clase == Some(Category::Modelos)
        || senas.clase.is_none() && plan.category == assistant::Category::AiModels;
    if !de_modelos {
        return nombre;
    }
    let partes = |t: &str| -> Vec<String> {
        t.to_lowercase()
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '.')
            .map(str::to_owned)
            .collect()
    };
    let suyas = partes(&nombre);
    let medida = partes(dicho).into_iter().find(|p| {
        p.starts_with(|c: char| c.is_ascii_digit())
            && p.strip_suffix('b')
                .is_some_and(|n| n.parse::<f32>().is_ok())
    });
    match medida {
        Some(m) if !suyas.contains(&m) => format!("{nombre} {m}"),
        _ => nombre,
    }
}

/// «Ubuntu 26.04» es «Ubuntu», y la versión va aparte. Si quitándolo no queda nada, era el nombre.
fn sin_condiciones(consulta: &str, senas: &Senas) -> String {
    let sobra = |p: &str| {
        let llano = rank::plegar(p).to_lowercase();
        let llano = llano.trim_matches(|c: char| !c.is_alphanumeric());
        senas.años.iter().any(|a| llano == a.to_string())
            || senas
                .version
                .as_deref()
                .is_some_and(|v| llano.trim_start_matches('v') == v)
            || senas.extension.is_some_and(|e| llano == e)
            || senas
                .lineas
                .is_some_and(|n| llano == format!("{n}p") || n == 2160 && llano == "4k")
    };
    let palabras: Vec<&str> = consulta.split_whitespace().collect();
    // Lo primero nunca es una condición.
    let mut quedan: Vec<&str> = palabras
        .iter()
        .enumerate()
        .filter(|(i, p)| *i == 0 || !sobra(p))
        .map(|(_, p)| *p)
        .collect();
    let de_enlace = |p: &str| {
        ["de", "para", "version", "versión", "en", "for", "in"].contains(&p.to_lowercase().as_str())
    };
    if quedan.len() < palabras.len() {
        while quedan.len() > 1 && quedan.last().is_some_and(|p| de_enlace(p)) {
            quedan.pop();
        }
    }
    if senas.sistema.is_some() {
        let de_sistema = |p: &&&str| {
            ["mac", "macos", "windows", "linux", "android", "para", "for"]
                .contains(&p.to_lowercase().as_str())
        };
        let cola = quedan.iter().skip(1).rev().take_while(de_sistema).count();
        quedan.truncate(quedan.len() - cola);
        // «0 AD play 5»: de una consola, su nombre y lo que lleve detrás.
        if matches!(senas.sistema, Some(Sistema::Maquina(_))) {
            let suya = |p: &&str| {
                let p = p.to_lowercase();
                matches!(
                    p.as_str(),
                    "play" | "playstation" | "xbox" | "switch" | "nintendo" | "wii" | "gameboy"
                ) || p
                    .strip_prefix("ps")
                    .is_some_and(|n| n.len() == 1 && n.bytes().all(|b| b.is_ascii_digit()))
            };
            if let Some(i) = quedan.iter().skip(1).position(suya) {
                quedan.truncate(i + 1);
            }
        }
    }
    quedan.join(" ")
}

fn por_dentro<'a>(b: &'a Busqueda, p: &'a PedidoDicho) -> dictamen::Pedido<'a> {
    dictamen::Pedido {
        nombre: &p.nombre,
        // Quien pide la obra de la que sale otra no quiere la otra.
        nombres: if p.de.is_some() { &[] } else { &b.nombres },
        senas: &p.senas,
        filtros: &p.filtros,
        ficha: b.ficha.as_deref().filter(|_| p.de.is_none()),
        autores: &p.autores,
        fuente: p.fuente,
        falta_alguna: b.esperada && b.pendientes() > 0,
        sin_saber: b.ficha.is_none() && !b.no_consta && p.de.is_none(),
    }
}

/// ¿Es la obra que se busca, para el mismo juez que decide cuál se enseña?
pub(crate) fn es_la_que_se_busca(s: &State, r: &Resultado) -> bool {
    let b = s.busqueda.as_ref();
    b.and_then(|b| Some((b, b.pedido.as_ref()?)))
        .is_some_and(|(b, p)| dictamen::es_la_obra(&por_dentro(b, p), r))
}

/// Lo que se decide con lo que hay ahora.
fn decidir(
    s: &State,
    b: &Busqueda,
    p: &PedidoDicho,
    solo: impl Fn(&Resultado) -> bool,
) -> Dictamen {
    let lista = s
        .resultados
        .iter()
        .filter(|r| !b.dudosas.contains(&r.clave()) || p.de.is_some())
        .filter(|r| crate::candado::deja_ver_el_resultado(s, r) && solo(r));
    let dentro = por_dentro(b, p);
    if let Some(campos) = &b.campos {
        // Lo que nadie ha clasificado y solo lleva la palabra en medio no es la obra.
        let suyas = lista.filter(|r| {
            let sin_clase = r.hit.category == Category::Otros && !campos.abierta;
            dictamen::es_la_obra(&dentro, r)
                && (!sin_clase || crate::es_esa::empieza_por_su_nombre(r, campos))
        });
        return crate::unico::dictaminar(suyas, campos);
    }
    dictamen::dictaminar(&dentro, lista)
}

/// ¿Ha contestado todo lo que tenía que contestar? eD2k no cuenta: tarda un minuto largo.
fn acabada(b: &Busqueda) -> bool {
    b.pendientes() == 0 && b.vuelta.esperando == 0 && !b.rondas.en_marcha()
}

/// Con qué se intentó decidir: cuántas filas y nombres, si había contestado todo o se había esperado bastante, si la lista
/// estaba quieta y cómo iba la búsqueda a fondo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cotejo {
    filas: usize,
    nombres: usize,
    acabada: bool,
    esperada: bool,
    quieta: bool,
    marcha: Marcha,
}

/// ¿Se puede mirar ya? Con la lista quieta y sabiendo qué se llama así, para dar una por buena no hay que esperar a la
/// fuente más lenta; para decir que no está, sí.
fn se_puede_mirar(s: &State, b: &Busqueda) -> bool {
    !b.fichando && !b.afinando && s.lista_al_dia() && (acabada(b) || b.asentada)
}

/// Lo más que se tarda en decidir, haya contestado quien haya contestado.
const SE_DECIDE: std::time::Duration = std::time::Duration::from_secs(30);

/// Si ya se sabe lo bastante, decide y lo cuenta. Se mira cada vez que llega algo. Dice si ha decidido.
pub(crate) fn concluir(s: &mut State) -> bool {
    if s.busqueda.as_ref().is_some_and(|b| b.dictamen.is_some()) {
        // Por el camino directo, de lo que hay habla el modelo.
        return !s.va_directo && s.lista_al_dia() && crate::hallado::sale_tarde(s);
    }
    let Some(b) = s.busqueda.as_ref().filter(|b| b.dictamen.is_none()) else {
        return false;
    };
    let Some(p) = b.pedido.clone() else {
        return false;
    };
    // Pasado un rato se decide con lo que haya: lo que falte se añade al llegar.
    let vencida = !b.rondas.pedida
        && !p.senas.a_fondo
        && !b.privada
        && b.desde.is_some_and(|d| d.elapsed() > SE_DECIDE);
    if vencida && (b.rondas.en_marcha() || !s.lista_al_dia()) {
        rondas::dejar(s);
        s.asegurar_resultados();
    }
    let Some(b) = s.busqueda.as_ref() else {
        return false;
    };
    let acabada = vencida || acabada(b);
    let quieta = vencida || se_puede_mirar(s, b);
    let (id, sin_empezar) = (b.id, b.rondas.marcha == Marcha::SinEmpezar);
    // Un programa en la web de quien lo hace no va a mejorar esperando. Y de «el libro en que se basa…» no hay nada que
    // esperar hasta saber cuál es.
    let de_programas =
        b.categoria == Some(Category::Programas) || dictamen::es_de_ordenador(&p.senas);
    let falta_origen = rondas::parte_de_otra(b);
    let falta_saberlo = falta_origen && sin_empezar && !b.fichando;
    if !quieta && !(s.lista_al_dia() && (de_programas || falta_saberlo)) {
        return false;
    }
    // Que acabe sin haber traído nada también cuenta: entonces es cuando se dice que no está.
    let con = Some(Cotejo {
        filas: b.brutos.len(),
        nombres: b.nombres.len(),
        acabada,
        esperada: b.esperada,
        quieta,
        marcha: b.rondas.marcha,
    });
    if b.cotejada == con {
        return false;
    }
    let (esperada, pedida) = (b.esperada, b.rondas.pedida);
    let instala = s
        .busca_para
        .as_ref()
        .is_some_and(|(de, luego)| *de == id && luego.contains(&Faena::Instalar));
    let se_instala = |r: &Resultado| r.proyecto.is_some() && !r.es_rehecho();
    let mut dictamen = decidir(s, b, &p, |r| !instala || se_instala(r));
    if instala && matches!(dictamen, Dictamen::NoEsta { .. }) {
        dictamen = decidir(s, b, &p, |_| true);
    }
    // Dos cosas que se llaman igual, y de momento solo ha llegado una: puede que haya que preguntar. Sin ficha y sin saber
    // de qué clase es, tampoco se puede descartar. De lo que se pide para el ordenador se sabe: es un programa.
    let sin_saber =
        !de_programas && b.categoria.is_none() && p.senas.clase.is_none() && b.ficha.is_none();
    let b_sin_campos = b.campos.is_none();
    let puede_ser_otra = match &b.campos {
        Some(campos) => {
            let dentro = por_dentro(b, &p);
            let suyas = s.resultados.iter();
            let suyas: Vec<&Resultado> =
                suyas.filter(|r| dictamen::es_la_obra(&dentro, r)).collect();
            // Lo que se espera a las fuentes no basta para dar otra por buena: un poco más.
            let pronto = b
                .desde
                .is_some_and(|d| d.elapsed() < crate::unico::ESPERA_A_LA_BUENA);
            crate::unico::puede_llegar_otra(&suyas, campos) && (pronto || !b.esperada)
        }
        None => sin_saber || dictamen::puede_ser_otra(&por_dentro(b, &p)),
    };
    // Si se ha pedido mirar a fondo, se mira todo antes de contestar.
    let basta = matches!(dictamen, Dictamen::Es { .. } | Dictamen::Duda { .. })
        && !p.senas.a_fondo
        && !(pedida && !acabada)
        && !falta_origen;
    if let Some(b) = &mut s.busqueda {
        b.cotejada = con;
    }
    // Lo que además hay que hacer con ella se propone junto a su pregunta: ahí se contesta con un sí.
    if s.busca_para.as_ref().is_none_or(|(de, _)| *de != id) {
        ponerla_abajo(s, id);
    }
    // Un programa se da por bueno antes de tiempo si consta que es para el ordenador que toca: el proyecto llega antes que su
    // instalador.
    let consta_que_va = |r: &Resultado| {
        !crate::aqui::es_programa(r)
            || crate::aqui::sistemas(r).contains(&p.senas.sistema.unwrap_or(Sistema::Mac))
    };
    let ya = basta
        && match &dictamen {
            // Lo que no ha llegado en lo que se espera a las fuentes no detiene la respuesta.
            Dictamen::Es { cual, .. } => {
                consta_que_va(cual) && (!puede_ser_otra || esperada && b_sin_campos)
            }
            // De las dos hay ya: lo que falte por llegar no lo cambia.
            _ => true,
        };
    if !quieta {
        let de_quien_lo_hace = matches!(&dictamen, Dictamen::Es { cual, .. }
            if cual.proyecto.is_some() && dictamen::es_oficial(cual));
        if !(ya && de_quien_lo_hace && !puede_ser_otra) {
            return falta_saberlo && rondas::empezar(s, false);
        }
    } else if !acabada && !ya {
        // Lo que falta puede tardar medio minuto: entretanto se ve lo que ya se llama así.
        let ensena = esperada && crate::hallado::mientras_tanto(s, id);
        // Mientras contestan las lentas se va mirando a fondo: lo que falte llega igual.
        let sigue = !basta
            && sin_empezar
            && (esperada || falta_origen)
            && !es_un_conjunto(s, &p)
            && rondas::empezar(s, false);
        return sigue || ensena;
    }
    // Para descargar una serie entera hay que saber qué temporadas hay, y haber vuelto a preguntar por las que falten.
    if s.busqueda.as_ref().is_some_and(|b| b.se_descarga)
        && !acabada
        && !esperada
        && es_un_conjunto(s, &p)
    {
        return false;
    }
    // Una serie, un grupo o una autora se enseñan enteros: no hay una sola que elegir.
    let de_mas = p.senas.a_fondo;
    if !basta && sin_empezar && !vencida && !es_un_conjunto(s, &p) && rondas::empezar(s, de_mas) {
        return true;
    }
    // Ya se sabe: a nadie le hace falta que se siga preguntando.
    if ya {
        rondas::dejar(s);
    }
    if es_un_conjunto(s, &p) && !matches!(dictamen, Dictamen::Duda { .. }) {
        if let Some(b) = &mut s.busqueda {
            b.dictamen = Some(dictamen.clone());
        }
        if !matches!(dictamen, Dictamen::NoEsta { .. }) {
            proponer(s, id, &dictamen);
        }
        crate::hallado::al_concluir(s, id);
        return true;
    }
    contar(s, id, &p, dictamen);
    crate::hallado::al_concluir(s, id);
    true
}

/// Mientras se buscaba se ha hablado de otra cosa: lo que salga va en un mensaje nuevo, y lo que ya se dijo se queda como estaba.
fn ponerla_abajo(s: &mut State, id: u64) {
    let Some(i) = s.mensajes.iter().rposition(|m| m.busqueda == Some(id)) else {
        return;
    };
    let suya = s.mensajes[i].agente.is_none() && s.mensajes[i].veredicto.is_none();
    if !suya
        || crate::hallado::tiene_algo(&s.mensajes[i])
        || !s.mensajes[i + 1..].iter().any(|m| m.rol == Rol::Usuario)
    {
        return;
    }
    let (eco, consulta) = match s.mensajes.get_mut(i) {
        Some(m) => {
            m.busqueda = None;
            (m.eco.clone(), m.consulta.clone())
        }
        None => return,
    };
    let texto = s
        .busqueda
        .as_ref()
        .map(|b| tf!("Sigo con «{}».", b.texto))
        .unwrap_or_default();
    s.mensajes.push(Mensaje {
        busqueda: Some(id),
        eco,
        consulta,
        ..Mensaje::nuevo(Rol::Asistente, texto)
    });
}

/// Pone en el mensaje de esa búsqueda lo que se ha decidido con ella y sus tarjetas, como si la hubiera lanzado él.
pub(crate) fn componer(s: &mut State, id: u64) {
    if crate::hallado::ya_descargada(s, id) {
        return;
    }
    let Some(b) = s.busqueda.as_ref().filter(|b| b.id == id) else {
        return;
    };
    let decidido = b.dictamen.clone().zip(b.pedido.clone());
    let filtrada = b.criba.puesta();
    // Quien pide el libro no quiere ver la película que se llama igual.
    let clase = crate::hallado::la_clase_pedida(s);
    let de_esa = |r: &Resultado| clase.is_none_or(|c| crate::hallado::es_de_clase(r, c));
    let entera = s
        .entera
        .clone()
        .filter(|o| o.sirve() && o.copias.iter().any(de_esa));
    let conjunto = decidido
        .as_ref()
        .is_none_or(|(d, p)| es_un_conjunto(s, p) && !matches!(d, Dictamen::Duda { .. }));
    if let Some((dictamen, p)) = decidido.filter(|_| !conjunto && !filtrada) {
        contar(s, id, &p, dictamen);
    }
    let Some(i) = s.mensajes.iter().rposition(|m| m.busqueda == Some(id)) else {
        return;
    };
    // Con un filtro puesto se enseña lo que ha quedado, y no lo que se decidió antes.
    let resultados = match &entera {
        Some(o) => o.a_la_vista(&s.enteras.de(id)),
        None => s.mejores(),
    };
    let texto = entera
        .as_ref()
        .filter(|_| conjunto || filtrada)
        .map(|o| crate::hallado::cuenta(s, o, None));
    let m = &mut s.mensajes[i];
    if m.veredicto.is_none() {
        m.resultados = resultados;
    }
    m.resultados.retain(de_esa);
    m.entera = entera;
    if let Some(texto) = texto {
        m.texto = texto;
    }
}

/// ¿Es una serie entera, un grupo o alguien que escribe, con algo dentro?
pub(crate) fn es_un_conjunto(s: &State, p: &PedidoDicho) -> bool {
    // Undine sabe que es la película: que haya una serie que se llame igual no la convierte en ella.
    let es_la_peli = s.busqueda.as_ref().is_some_and(|b| b.campos.is_some())
        && p.senas.clase == Some(Category::Movies);
    !es_la_peli
        && p.senas.capitulo.is_none()
        && p.senas.relacion != Relacion::LoUltimo
        && p.de.is_none()
        && s.entera.as_ref().is_some_and(|o| {
            o.sirve()
                && (o.orden.familia == Familia::Serie && o.temporadas().next().is_some()
                    || o.orden.familia == Familia::Autoria
                    || o.orden.familia == Familia::Artista && !es_tambien_otra_cosa(s, p))
        })
}

/// Hay un grupo que se llama «Charade»; quien pide «Charada, la de Cary Grant» quiere la película. Si no se ha entendido que
/// se quiere música, basta con que haya otra cosa que se llame así.
fn es_tambien_otra_cosa(s: &State, p: &PedidoDicho) -> bool {
    use undaload_sources::fichas::Tipo;
    let Some(b) = &s.busqueda else {
        return false;
    };
    let de_musica = [b.categoria, p.senas.clase].contains(&Some(Category::Music));
    let otra = |t: Tipo| {
        matches!(
            t,
            Tipo::Pelicula | Tipo::Serie | Tipo::Libro | Tipo::Juego | Tipo::Saga
        )
    };
    !de_musica
        && b.ficha
            .as_ref()
            .is_some_and(|f| f.lecturas.iter().any(|l| otra(l.tipo)))
}

/// Pone en la conversación lo que se ha decidido.
fn contar(s: &mut State, id: u64, p: &PedidoDicho, mut dictamen: Dictamen) {
    crate::directo::como_se_ha_leido(s, id, &mut dictamen);
    let mirado = s.busqueda.as_ref().map(lo_mirado).unwrap_or_default();
    // Lo que se echa en falta va en su tarjeta, junto a sus datos: aquí sería decirlo dos veces.
    let frase = |nombre: &str| match &dictamen {
        Dictamen::Quiza { .. } => la_que_mas_se_acerca().to_owned(),
        otro => otro
            .frase_con_su_tarjeta()
            .unwrap_or_else(|| otro.frase(nombre, &p.filtros.resumen())),
    };
    let nadie = s
        .busqueda
        .as_ref()
        .filter(|_| matches!(dictamen, Dictamen::NoEsta { casi: None }))
        .and_then(|b| nadie_contesta(b, &dicha(p)));
    let mut texto = match &p.de {
        // Sin ninguna respuesta no se sabe si está, y «no he encontrado» sería decir que se ha mirado.
        _ if nadie.is_some() => nadie.clone().unwrap_or_default(),
        Some(de) => {
            let quien = p
                .autores
                .first()
                .map(|a| tf!(", de {a}"))
                .unwrap_or_default();
            let base = tf!("«{de}» se basa en «{}»{quien}.", p.nombre);
            format!("{base} {}", frase(&p.nombre))
        }
        None => frase(&dicha(p)),
    };
    if let Some(por) = por_que_no_esta(s, p, &dictamen).filter(|_| nadie.is_none()) {
        texto.push(' ');
        texto.push_str(por);
    }
    if nadie.is_none() && !matches!(dictamen, Dictamen::Es { .. } | Dictamen::Duda { .. }) {
        texto.push(' ');
        texto.push_str(&mirado);
    }
    let mut cabeza = String::new();
    if let Some(b) = &mut s.busqueda {
        b.dictamen = Some(dictamen.clone());
        cabeza = std::mem::take(&mut b.cabeza);
    }
    let sin_constar = s.busqueda.as_ref().is_some_and(|b| b.no_consta_que_sea);
    if sin_constar && matches!(dictamen, Dictamen::Es { .. } | Dictamen::Quiza { .. }) {
        texto = tf!(
            "Esto se llama como «{}», pero no me consta que sea lo que pides. Elige tú.",
            p.nombre
        );
    }
    // De lo que no está, el nombre solo no dice nada.
    if !cabeza.is_empty() && !matches!(dictamen, Dictamen::NoEsta { .. }) {
        texto = format!("{cabeza} {texto}");
    }
    if let Some(i) = s.mensajes.iter().rposition(|m| m.busqueda == Some(id)) {
        let m = &mut s.mensajes[i];
        m.texto = texto;
        let antes = std::mem::replace(&mut m.resultados, dictamen.a_la_vista());
        if let Dictamen::Duda { opciones } = &dictamen {
            m.opciones.clone_from(opciones);
        }
        if nadie.is_some() {
            m.opciones = vec![tf!("Busca «{}»", dicha(p))];
        }
        m.veredicto = Some(Box::new(Veredicto {
            dictamen: dictamen.clone(),
            mirado,
            desplegado: false,
            otras: false,
        }));
        s.mensajes.tocar(i);
        crate::hallado::no_se_quita(s, i, antes);
    }
    if matches!(dictamen, Dictamen::Es { .. }) {
        proponer(s, id, &dictamen);
    }
}

/// Se ha preguntado y no ha contestado ninguna: qué se dice en vez de «no he encontrado».
pub(crate) fn nadie_contesta(b: &Busqueda, nombre: &str) -> Option<String> {
    (b.contestadas() == 0 && b.preguntadas() > 0).then(|| {
        let dicho = tf!("No ha contestado ninguna fuente, así que no sé si está «{nombre}».");
        match b.sin_ed2k() {
            Some(ed2k) => format!("{dicho} {ed2k}"),
            None => dicho,
        }
    })
}

/// Por qué no está, si se sabe y no lo dice ya lo más parecido.
fn por_que_no_esta(s: &State, p: &PedidoDicho, dictamen: &Dictamen) -> Option<&'static str> {
    let b = s.busqueda.as_ref()?;
    if !matches!(dictamen, Dictamen::NoEsta { casi: None }) {
        return None;
    }
    if dictamen::existe(&por_dentro(b, p)) {
        return Some(t!(
            "Existe, pero no la tiene ninguna de las fuentes que han contestado."
        ));
    }
    // De programas y de modelos no se pregunta a las fichas.
    let de_obras = !matches!(
        p.senas.clase,
        Some(Category::Programas | Category::Android | Category::Modelos)
    );
    (b.no_consta && de_obras && p.fuente.is_none()).then_some(t!(
        "En Wikidata tampoco consta nada con ese nombre: puede que se llame de otra manera."
    ))
}

fn la_que_mas_se_acerca() -> &'static str {
    t!("No he encontrado ninguna que cumpla todo. Esta es la que más se acerca.")
}

/// Lo que se contestó, entero, para donde no se ve su tarjeta: en el móvil.
#[must_use]
pub fn dicho_entero(m: &Mensaje) -> String {
    match m.veredicto.as_deref() {
        Some(Veredicto {
            dictamen: d @ Dictamen::Quiza { .. },
            ..
        }) => m.texto.replace(la_que_mas_se_acerca(), &d.frase("", "")),
        Some(Veredicto { dictamen: d, .. }) => match d.frase_con_su_tarjeta() {
            Some(corta) => m.texto.replace(&corta, &d.frase("", "")),
            None => m.texto.clone(),
        },
        _ => m.texto.clone(),
    }
}

/// El nombre con lo que lo distingue: «nosferatu (1931)», «blender 9.5».
fn dicha(p: &PedidoDicho) -> String {
    let mut nombre = p.nombre.clone();
    if let Some(v) = &p.senas.version {
        nombre.push_str(&format!(" {v}"));
    }
    if let [año] = p.senas.años[..] {
        nombre.push_str(&format!(" ({año})"));
    }
    nombre
}

/// Si se pidió hacer algo con ella en cuanto llegue, se propone bajarla y seguir.
fn proponer(s: &mut State, id: u64, dictamen: &Dictamen) {
    let Some((_, luego)) = s.busca_para.take_if(|(de, _)| *de == id) else {
        return;
    };
    let Dictamen::Es { cual, .. } = dictamen else {
        return;
    };
    let instala = luego.contains(&Faena::Instalar);
    if instala && cual.proyecto.is_none() {
        return;
    }
    crate::runtime::proponer_lo_hallado(s, id, cual, &luego);
}

/// «He mirado en 23 fuentes: Internet Archive, Proyecto Gutenberg y 21 más.»
#[must_use]
pub fn lo_mirado(b: &Busqueda) -> String {
    const SE_NOMBRAN: usize = 3;
    // Primero las abiertas y oficiales, que son en las que se insiste.
    let clase = b
        .categoria
        .or(b.pedido.as_ref().and_then(|p| p.senas.clase));
    let mut fuentes: Vec<_> = b
        .fuentes
        .iter()
        .filter(|(_, r)| matches!(r, crate::state::Respuesta::Lista(_)))
        .map(|(k, _)| *k)
        .collect();
    fuentes.extend(b.rondas.contestaron.iter().copied());
    let mut vistas = std::collections::HashSet::new();
    fuentes.retain(|k| vistas.insert(*k));
    let abiertas = rondas::abiertas(clase);
    fuentes.sort_by_key(|k| abiertas.iter().position(|a| a == k).unwrap_or(usize::MAX));
    // La misma cuenta que la de las que faltan: las dos suman las que se han preguntado.
    let han_contestado = b.contestadas();
    let falta = b.sin_contestar(b.preguntadas() - han_contestado);
    let nombradas: Vec<&str> = fuentes.iter().take(SE_NOMBRAN).map(|k| k.label()).collect();
    let mut dicho = match (han_contestado, &nombradas[..]) {
        (0, _) => return falta,
        (1, [una]) => tf!("He mirado en {una}."),
        (n, _) if n > SE_NOMBRAN => {
            tf!(
                "He mirado en {n} fuentes: {} y {} más.",
                nombradas.join(", "),
                n - nombradas.len()
            )
        }
        (_, [antes @ .., ultima]) => tf!("He mirado en {} y {ultima}.", antes.join(", ")),
        _ => String::new(),
    };
    // Dos bastan para saber por dónde se ha ido.
    let probado = match &b.rondas.nombres[..] {
        [] => String::new(),
        [uno] => tf!("También he probado con «{uno}»."),
        [uno, otro, ..] => tf!("También he probado con «{uno}» y «{otro}»."),
    };
    for mas in [probado, falta] {
        if !mas.is_empty() {
            dicho.push(' ');
            dicho.push_str(&mas);
        }
    }
    dicho
}

/// Apunta en la búsqueda recién lanzada lo que se ha pedido.
pub(crate) fn apuntar(s: &mut State, id: Option<u64>, pedido: PedidoDicho) {
    let nombradas = crate::agente::de_fuentes::nombradas(s, &lo_ultimo_dicho(s));
    if let Some(b) = s.busqueda.as_mut().filter(|b| Some(b.id) == id) {
        b.nombradas = nombradas;
        // Sin nombre no hay con qué comparar, y de lo de adultos no se aconseja ninguna.
        b.pedido = (!pedido.nombre.trim().is_empty()
            && b.categoria != Some(Category::Adult)
            && !rank::pide_adultos(&b.texto))
        .then(|| Arc::new(pedido));
    }
}

/// Lo que se le cuenta al modelo que lleva una tarea: qué ha comprobado la app y qué puede hacer con ello.
pub(crate) fn para_el_modelo(d: &Dictamen, nombre: &str, mirado: &str) -> String {
    match d {
        Dictamen::Es { por, .. } => format!(
            "La app ha comprobado que el primero es lo pedido: {}. Baja ese salvo que se pida otro.",
            por.join(", ")
        ),
        Dictamen::Quiza { .. } => format!(
            "La app no puede asegurar que ninguno sea lo pedido: {} Si bajas el primero, di lo que no consta.",
            d.frase(nombre, "")
        ),
        Dictamen::Duda { opciones } => format!(
            "Hay más de una cosa que se llama así. Pregunta a la persona cuál, solo eso: {}.",
            opciones.join(" / ")
        ),
        Dictamen::NoEsta { .. } => format!(
            "{} {mirado} No propongas otra cosa como si lo fuera: di que no está.",
            d.frase(nombre, "")
        ),
    }
}

/// Un mensaje cuya búsqueda sigue a fondo: lo que se está haciendo.
#[must_use]
pub fn va_a_fondo<'a>(s: &'a State, m: &Mensaje) -> Option<&'a rondas::Rondas> {
    s.busqueda
        .as_ref()
        .filter(|b| m.rol == Rol::Asistente && m.busqueda == Some(b.id) && b.rondas.en_marcha())
        .map(|b| &b.rondas)
}

/// ¿Aún no se sabe qué contestar a este mensaje?
#[must_use]
pub fn por_decidir(s: &State, m: &Mensaje) -> bool {
    s.busqueda
        .as_ref()
        .is_some_and(|b| m.busqueda == Some(b.id) && b.pedido.is_some() && b.dictamen.is_none())
}

/// ¿Pregunta cuál de dos es? No es que no se haya encontrado nada.
#[must_use]
pub fn pregunta_cual(m: &Mensaje) -> bool {
    m.veredicto
        .as_ref()
        .is_some_and(|v| matches!(v.dictamen, Dictamen::Duda { .. }))
}

/// Lo que está pidiendo la persona ahora: su último mensaje.
/// Con qué palabras se pidió lo que se busca ahora. Lo que se haya escrito después es de otra cosa.
pub(crate) fn lo_que_se_pidio(s: &State) -> String {
    match s.busqueda.as_ref().filter(|b| !b.dicho.is_empty()) {
        Some(b) => b.dicho.clone(),
        None => lo_ultimo_dicho(s),
    }
}

pub(crate) fn lo_ultimo_dicho(s: &State) -> String {
    if let Some(suyo) = crate::seguidas::dicho_de_esta(s) {
        return suyo.to_owned();
    }
    s.mensajes
        .iter()
        .rfind(|m| m.rol == Rol::Usuario)
        .map(|m| m.texto.clone())
        .unwrap_or_default()
}

/// «Busca más a fondo», «avísame cuando salga»: hablan de lo que se acaba de buscar, y no hace falta el modelo para
/// entenderlo. Dice si lo ha atendido.
pub(crate) fn atender(s: &mut State, texto: &str) -> bool {
    /// Con más palabras se está pidiendo otra cosa.
    const CORTA: usize = 6;
    let llano = rank::plegar(texto).to_lowercase();
    let suya = s
        .mensajes
        .iter()
        .any(|m| m.busqueda.is_some() && m.busqueda == s.busqueda.as_ref().map(|b| b.id));
    if !suya || llano.split_whitespace().count() > CORTA {
        return false;
    }
    let mensaje = |texto: &str, busqueda| Mensaje {
        busqueda,
        ..Mensaje::nuevo(Rol::Asistente, texto)
    };
    if senas::leer(texto).a_fondo && es_solo_eso(&llano) && rondas::puede(s) {
        let id = s.busqueda.as_ref().map(|b| b.id);
        crate::runtime::dice_la_persona(s, texto);
        s.mensajes
            .push(mensaje(t!("Vale, sigo buscando de otras maneras."), id));
        mas_a_fondo(s);
        return true;
    }
    let pide_aviso = [
        "avisame cuando",
        "avisame si",
        "avisame",
        "let me know when",
        "tell me when",
    ]
    .iter()
    .any(|p| {
        llano
            .trim_start_matches("vale ")
            .trim_start_matches("vale, ")
            .starts_with(p)
    }) || texto.contains("通知我");
    if pide_aviso && crate::seguir_webs::por_seguir(s).is_some() {
        crate::runtime::dice_la_persona(s, texto);
        crate::seguir_webs::seguir_busqueda(s);
        s.mensajes.push(mensaje(
            t!("Te avisaré cuando salga algo nuevo. Puedes quitarlo en «Siguiendo»."),
            None,
        ));
        return true;
    }
    false
}

/// ¿No nombra nada más? «Busca más a fondo Nosferatu» es otra búsqueda.
fn es_solo_eso(llano: &str) -> bool {
    const DE_ELLO: [&str; 21] = [
        "busca",
        "buscala",
        "buscalo",
        "buscar",
        "sigue",
        "buscando",
        "mas",
        "a",
        "fondo",
        "en",
        "profundidad",
        "vale",
        "si",
        "por",
        "favor",
        "porfa",
        "search",
        "dig",
        "look",
        "deeper",
        "harder",
    ];
    llano
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .all(|p| DE_ELLO.contains(&p))
}

/// Enseña debajo todo lo que hay de la obra.
pub fn desplegar(s: &mut State, i: usize) {
    if let Some(v) = s.mensajes.get_mut(i).and_then(|m| m.veredicto.as_mut()) {
        v.desplegado = true;
        s.mensajes.tocar(i);
    }
}

/// Enseña o recoge las otras mejores.
pub fn alternar_otras(s: &mut State, i: usize) {
    if let Some(v) = s.mensajes.get_mut(i).and_then(|m| m.veredicto.as_mut()) {
        v.otras = !v.otras;
        s.mensajes.tocar(i);
    }
}

/// Repite a fondo la búsqueda de un mensaje, a petición de la persona: vuelve a decidir cuando acabe.
pub fn mas_a_fondo(s: &mut State) {
    if rondas::empezar(s, true)
        && let Some(b) = &mut s.busqueda
    {
        (b.dictamen, b.cotejada) = (None, None);
    }
}

#[cfg(test)]
mod pruebas;
