//! Lo que se contesta cuando la persona habla de una fuente, o dice que algo que buscó no sale. Se dice lo que consta de esa,
//! y si no consta se le pregunta en ese momento, solo a ella y como en cualquier búsqueda. Nunca que va bien porque vayan
//! las demás. Quien lo dice es la app: al modelo no se le pide.
//!
//! Que conteste no es que tenga lo que se buscaba, y que no dé nada no es que esté rota: se dice cada cosa por su nombre.

use undaload_brain::acciones::UltimaBusqueda;
use undaload_brain::assistant::{Decision, con_ese_titulo};
use undaload_brain::fuentes::{self, Frase, Habla, PorAño};
use undaload_sources::adaptadores::cubre;
use undaload_sources::net::de_verdad;
use undaload_sources::titulos::Titulos;
use undaload_sources::{Category, SourceKind};

use crate::consultor;
use crate::formato;
use crate::runtime::{self, Evento};
use crate::state::{Busqueda, Mensaje, Respuesta, Resultado, Rol, State};

/// Con lo que contestó hace menos que esto no se le vuelve a preguntar.
const RECIENTE: i64 = 600;
/// De cuántas se habla de una vez, y cuántas se nombran de las que fallan.
const DE_UNA_VEZ: usize = 3;
const SE_NOMBRAN: usize = 12;

/// Palabras de un nombre que no dicen cuál es.
const CORRIENTES: [&str; 24] = [
    "torrents",
    "torrent",
    "project",
    "proyecto",
    "library",
    "archive",
    "internet",
    "software",
    "programming",
    "books",
    "academic",
    "google",
    "fonts",
    "world",
    "games",
    "music",
    "linux",
    "artista",
    "repacks",
    "finder",
    "tokyo",
    "commons",
    "tiendas",
    "textbooks",
];

/// Una fuente de las que hay puestas.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cual {
    Serie(SourceKind),
    /// De las que ha añadido la persona: su identificador y cómo se llama.
    Suya(String, String),
}

impl Cual {
    fn nombre(&self) -> &str {
        match self {
            Self::Serie(kind) => kind.label(),
            Self::Suya(_, nombre) => nombre,
        }
    }

    fn clave(&self) -> &str {
        match self {
            Self::Serie(kind) => kind.id(),
            Self::Suya(id, _) => id,
        }
    }
}

/// Las que se conocen en chino por otro nombre.
const EN_CHINO: [(SourceKind, &str); 5] = [
    (SourceKind::Gutenberg, "古腾堡"),
    (SourceKind::Gutenberg, "古登堡"),
    (SourceKind::Wikisource, "维基文库"),
    (SourceKind::InternetArchive, "互联网档案馆"),
    (SourceKind::WikimediaCommons, "维基共享资源"),
];

/// Para quien lleva una tarea por pasos.
pub(super) const NO_ES_UN_TITULO: &str = "Eso es la frase entera que ha dicho la persona, y no un título: no se ha buscado. Pregúntale qué \
     título es, o busca solo el nombre si lo ha dicho.";

textos! { /// Lo que se ofrece cuando se queja de lo que ha salido.
const NO_SALE: &str = t!("No está lo que busco");
/// Ha salido algo, y no era eso.
const NO_ES_ESE: &str = t!("No es ese");
/// Es eso, pero no como lo quiere.
const OTRO_IDIOMA: &str = t!("Está en otro idioma");
/// Cómo lo quiere.
const EN_ESPANOL: &str = t!("En español");
/// Cómo lo quiere.
const EN_INGLES: &str = t!("En inglés"); }

/// Las que se enseñan para que elija.
const PARA_ELEGIR: usize = 5;

/// Lo que se le ha preguntado a la persona: si lo que buscaba era eso o, sin `texto`, cómo se llama.
#[derive(Clone, Debug)]
pub struct Duda {
    en: Vec<Cual>,
    texto: Option<String>,
    /// Se le ha propuesto `texto`, y también puede decir otro nombre.
    o_su_nombre: bool,
}

/// Lo que ha contestado una a la que se le ha preguntado ahora.
#[derive(Debug)]
pub struct Comprobada {
    cual: Cual,
    texto: String,
    fin: Result<usize, String>,
    /// La petición ha llegado a salir hacia ella. Sin eso no se dice que se le ha preguntado.
    ha_salido: bool,
    /// Lo que se dijo mientras tanto: ahí va la respuesta.
    decia: String,
    /// Se le ha preguntado por algo que la persona no encontraba.
    buscado: bool,
    /// Era privado: no queda apuntado cuándo contestó.
    privada: bool,
}

/// Las de adultos, si se ven. eD2k cuenta lo suyo en otro sitio.
fn se_cuenta(s: &State, kind: SourceKind) -> bool {
    !(kind.es_de_adultos() && crate::candado::tapado(s))
        && !matches!(
            kind,
            SourceKind::Ed2k | SourceKind::Torznab | SourceKind::Propio
        )
}

/// Las que hay, y con qué nombres se conoce a cada una.
fn las_que_hay(s: &State) -> Vec<(Cual, Vec<String>)> {
    let kinds: Vec<SourceKind> = consultor::FUENTES
        .into_iter()
        .chain(consultor::NO_DISPONIBLES.iter().map(|(k, _)| *k))
        .filter(|k| se_cuenta(s, *k))
        .collect();
    let palabras = |k: SourceKind| -> Vec<String> {
        // Detrás del punto dice qué hay en ella, y «datos.gob.es» no se llama «datos»: una palabra corriente no es su nombre.
        let nombre = k.nombre();
        let suyas = nombre.split(|c: char| !c.is_alphanumeric());
        suyas
            .filter(|p| !nombre.contains('.') && p.starts_with(char::is_uppercase))
            .map(formato::llano)
            .collect()
    };
    let todas: Vec<Vec<String>> = kinds.iter().map(|k| palabras(*k)).collect();
    // «Gutenberg» basta: ninguna otra lo lleva en el nombre.
    let la_distingue = |p: &String| {
        p.chars().count() > 4
            && !CORRIENTES.contains(&p.as_str())
            && todas.iter().filter(|t| t.contains(p)).count() == 1
    };
    let servidor = |url: &str| {
        let url = url.split_once("://").map_or(url, |(_, resto)| resto);
        let suyo = url.split(['/', '?', ':']).next().unwrap_or_default();
        suyo.trim_start_matches("www.").to_owned()
    };
    let mut hay: Vec<(Cual, Vec<String>)> = kinds
        .iter()
        .zip(&todas)
        .map(|(k, suyas)| {
            let mut nombres = vec![k.nombre().to_owned(), k.id().to_owned()];
            nombres.extend(suyas.iter().filter(|p| la_distingue(p)).cloned());
            nombres.extend(consultor::web_de_fuente(*k).map(|w| servidor(&w)));
            let en_chino = EN_CHINO.iter().filter(|(suya, _)| suya == k);
            nombres.extend(en_chino.map(|(_, nombre)| (*nombre).to_owned()));
            (Cual::Serie(*k), nombres)
        })
        .collect();
    let p = &s.preferencias;
    let webs = p.webs.iter().map(|b| (&b.id, &b.nombre, &b.plantilla));
    let suyas = webs.chain(p.indexadores.iter().map(|i| (&i.id, &i.nombre, &i.base)));
    hay.extend(suyas.map(|(id, nombre, url)| {
        let nombres = vec![nombre.clone(), servidor(url)];
        (Cual::Suya(id.clone(), nombre.clone()), nombres)
    }));
    hay
}

/// Las de la app que se nombran ahí.
pub(crate) fn nombradas(s: &State, dicho: &str) -> Vec<SourceKind> {
    let hay = las_que_hay(s);
    let nombres: Vec<_> = hay.iter().map(|(_, n)| n.clone()).collect();
    fuentes::nombradas(dicho, &nombres)
        .into_iter()
        .filter_map(|i| match hay[i].0 {
            Cual::Serie(kind) => Some(kind),
            Cual::Suya(..) => None,
        })
        .collect()
}

/// Si lo que acaba de decir la persona habla de una fuente o de algo que no encuentra, se le contesta aquí. Dice si lo ha
/// hecho. No se busca ni se toca la barra hasta saber cómo se llama lo que quería.
pub(crate) fn atender(s: &mut State, i: usize) -> bool {
    let Some(dicho) = s.mensajes.get(i).map(|m| m.texto.clone()) else {
        return false;
    };
    if lo_que_falla_es(s, i, &dicho) {
        return true;
    }
    if let Some(frase) = la_que_pulsa(s, i, &dicho) {
        s.duda_de_fuente = None;
        preparar(s, i);
        buscar(s, &frase);
        return true;
    }
    if let Some(cual) = fuentes::la_quiere_por_año(&dicho)
        && viene_de_buscar(s)
        && la_de_aqui(s).is_some()
        && !s.resultados.is_empty()
        && !es_un_titulo(s, &dicho)
    {
        s.duda_de_fuente = None;
        preparar(s, i);
        por_año(s, cual);
        return true;
    }
    let hay = las_que_hay(s);
    let nombres: Vec<_> = hay.iter().map(|(_, n)| n.clone()).collect();
    // «Esto no es un atraco» también es un título.
    let habla = fuentes::de_que_habla(&dicho, &nombres).filter(|_| !es_un_titulo(s, &dicho));
    if let Some(duda) = s.duda_de_fuente.take()
        && habla.is_none()
        && contesta_a_la_duda(s, i, &dicho, duda)
    {
        return true;
    }
    let cuales = |suyas: Vec<usize>| -> Vec<Cual> {
        let suyas = suyas.into_iter().take(DE_UNA_VEZ);
        suyas.map(|i| hay[i].0.clone()).collect()
    };
    match habla {
        None => return false,
        Some(Habla::NoEsta(nombre)) => {
            // De esas hay, y no se cuentan aquí.
            let otra = |k: &SourceKind| {
                !se_cuenta(s, *k) && formato::llano(k.label()).contains(&formato::llano(&nombre))
            };
            if SourceKind::ALL.iter().any(otra) {
                return false;
            }
            preparar(s, i);
            let texto = tf!(
                "No tienes ninguna fuente que se llame «{nombre}». En Fuentes se ven todas las que hay."
            );
            decir(s, texto, &[], Vec::new());
        }
        Some(Habla::Todas) => {
            preparar(s, i);
            let texto = de_todas(s);
            decir(s, texto, &[], Vec::new());
        }
        // Si no venía de una búsqueda, habla de otra cosa: lo entiende quien lleve la conversación.
        Some(Habla::NoEraEso) if !viene_de_buscar(s) => return false,
        Some(Habla::NoEraEso) => {
            preparar(s, i);
            como_se_llama(s, Vec::new(), Some(&dicho));
        }
        Some(Habla::ComoEsta(suyas)) => {
            preparar(s, i);
            como_estan(s, &cuales(suyas));
        }
        Some(Habla::NoSale { en, que }) => {
            preparar(s, i);
            no_sale(s, cuales(en), que, &dicho);
        }
    }
    true
}

/// ¿Hay algo que se llame justo así? Lo que se sigue, y los títulos conocidos que van dentro de la app. No se le pregunta a nadie.
fn es_un_titulo(s: &State, dicho: &str) -> bool {
    let llano = formato::llano(dicho);
    s.preferencias
        .series
        .iter()
        .any(|t| formato::llano(t) == llano)
        || Titulos::leer().is_ok_and(|t| t.consta(dicho))
        || fuentes::es_larga(dicho) && ha_salido(s, dicho)
}

/// ¿Está ese nombre, entero, en lo que ha dado una fuente o en lo que ha dicho el asistente?
fn ha_salido(s: &State, dicho: &str) -> bool {
    let palabras = |t: &str| format!(" {} ", undaload_sources::titulos::palabras(t).join(" "));
    let suyas = palabras(dicho);
    if suyas.trim().is_empty() {
        return false;
    }
    let lleva = |t: &str| palabras(t).contains(&suyas);
    let dichos = s.mensajes.iter().filter(|m| m.rol == Rol::Asistente);
    s.resultados.iter().any(|r| lleva(&r.hit.title))
        || dichos.into_iter().any(|m| {
            let halladas = m.consejo.iter().flat_map(|c| &c.halladas);
            lleva(&m.texto)
                || m.resultados.iter().any(|r| lleva(&r.hit.title))
                || halladas.into_iter().any(|h| lleva(h.nombre()))
        })
}

/// ¿Lo que se va a buscar es la frase entera de la persona, y no un título? Es la red de debajo: lo que no se haya entendido
/// acaba en una pregunta, y no en una búsqueda sin sentido.
pub(crate) fn no_es_un_titulo(s: &State, busca: &str) -> bool {
    let dicho = crate::encontrar::lo_ultimo_dicho(s);
    let lo_es = match fuentes::es_una_frase(&dicho, busca) {
        Frase::No => false,
        Frase::Si => true,
        // «Creo en ti»: si aún no se ha buscado nada, no hay de qué quejarse.
        Frase::Quiza => s.mensajes.iter().any(|m| m.busqueda.is_some()),
    };
    lo_es && !es_un_titulo(s, &dicho)
}

/// Pregunta qué título es. Si la frase lo era, o quería lo último que buscó, basta con pulsar.
pub(crate) fn que_titulo_es(s: &mut State) {
    let dicho = crate::encontrar::lo_ultimo_dicho(s);
    let ultimo = ultima(s).map(|b| b.texto.clone());
    let mut opciones = vec![esa_frase(&dicho)];
    opciones.extend(ultimo.as_ref().map(|u| queria(u)));
    let texto = t!("Eso no me parece un título, y no lo he buscado. ¿Qué título es?");
    decir(s, texto.to_owned(), &[], opciones);
    s.duda_de_fuente = Some(Duda {
        en: Vec::new(),
        texto: ultimo,
        o_su_nombre: true,
    });
}

/// Para quien había dicho un título que parece otra cosa.
fn esa_frase(dicho: &str) -> String {
    tf!("Busca «{}»", dicho.trim())
}

/// La frase que se le había ofrecido buscar tal cual, si es eso lo que acaba de pulsar. Se busca sin que nadie la vuelva a
/// interpretar: un título no puede costar más que eso.
fn la_que_pulsa(s: &State, i: usize, dicho: &str) -> Option<String> {
    let antes = &s.mensajes[..i];
    let ofrecia = antes.iter().rfind(|m| m.rol == Rol::Asistente)?;
    if !ofrecia.opciones.iter().any(|o| o == dicho) {
        return None;
    }
    let mut suyas = antes.iter().rev().filter(|m| m.rol == Rol::Usuario);
    suyas
        .find(|m| esa_frase(&m.texto) == dicho)
        .map(|m| m.texto.clone())
}

fn queria(que: &str) -> String {
    tf!("Quería «{que}»")
}

/// La última búsqueda, si se ha hecho en esta conversación.
fn la_de_aqui(s: &State) -> Option<&Busqueda> {
    ultima(s).filter(|b| s.mensajes.iter().any(|m| m.busqueda == Some(b.id)))
}

/// Cómo acabó, para el modelo.
pub(crate) fn como_acabo(s: &State) -> Option<UltimaBusqueda> {
    let b = la_de_aqui(s)?;
    Some(UltimaBusqueda {
        texto: b.texto.clone(),
        en: b.categoria.map_or("todo", |c| c.id()),
        idioma: b.filtros.idioma.clone(),
        resultados: s.resultados.len(),
        han_contestado: b.contestadas(),
        de: b.preguntadas(),
        sigue: b.pendientes() > 0,
    })
}

/// ¿Lo cuenta la app, haya decidido lo que haya decidido el modelo? De cómo va una fuente consta lo que consta, y sin nada a la
/// vista no se puede decir que ahí está.
pub(crate) fn lo_cuenta_la_app(s: &State, i: usize, decision: &Decision) -> bool {
    let Some(b) = la_de_aqui(s) else {
        return false;
    };
    let dicho = s.mensajes.get(i).map_or("", |m| m.texto.as_str());
    let igual = |a: &str, b: &str| formato::llano(a) == formato::llano(b);
    // «Aquí lo tienes, arriba», si lo tiene, ya le contesta.
    let ya_contesta = matches!(decision, Decision::Reply(texto)
        if !s.resultados.is_empty() && fuentes::dice_que_lo_ensena(texto));
    // «Llevo media hora y no hay manera» no es un encargo: habla de lo que se acaba de buscar. Qué ha pasado lo sabe la app.
    let sin_nombrar = fuentes::se_queja_sin_nombrar_nada(dicho);
    let se_queja = fuentes::se_queja_de_lo_buscado(dicho);
    let de_eso = match decision {
        // Si lo que se iba a buscar lo ha dicho ella, puede ser un título.
        Decision::Search(plan) => {
            let lo_ha_dicho = formato::llano(dicho).contains(&formato::llano(&plan.query));
            sin_nombrar || se_queja && !lo_ha_dicho || fuentes::es_un_trozo(&plan.query, dicho)
        }
        Decision::Tarea | Decision::SinEntender => sin_nombrar || se_queja,
        // Ni encarga ni pregunta nada: lo que ha pasado lo sabe la app, y el modelo solo lo puede suponer.
        Decision::Reply(texto) => {
            sin_nombrar
                || !fuentes::encarga_o_pregunta(dicho)
                    && !fuentes::es_cortesia(dicho)
                    && !fuentes::solo_conversa(texto, dicho)
        }
        _ => false,
    };
    if de_eso && !ya_contesta && viene_de_buscar(s) && !es_un_titulo(s, dicho) {
        return true;
    }
    match decision {
        Decision::Queja => true,
        // Si hubo resultados o no, lo dice lo que consta.
        Decision::Reply(texto) if viene_de_buscar(s) && fuentes::cuenta_la_busqueda(texto) => true,
        Decision::Reply(texto) if s.resultados.is_empty() && fuentes::dice_que_lo_ensena(texto) => {
            true
        }
        // Si nombra una fuente que se conoce y no pide nada, lo que consta de ella, diga lo que diga lo demás.
        Decision::Reply(_)
        | Decision::Pregunta { .. }
        | Decision::Tarea
        | Decision::SinEntender => {
            !fuentes::pide_algo(dicho) && !las_nombradas(s, dicho).is_empty()
        }
        // Otra vez lo mismo, sin que lo haya pedido ni haya cambiado nada. A «en catalán» le falta algo por mirar, aunque el modelo se lo deje.
        Decision::Search(plan) => {
            igual(&plan.query, &b.texto)
                && plan.language == b.filtros.idioma
                && plan.quality.is_none()
                && !formato::llano(dicho).contains(&formato::llano(&b.texto))
                && fuentes::habla_de_como_va(dicho)
                && !fuentes::anade_una_condicion(dicho)
        }
        _ => false,
    }
}

/// Lo que contesta el modelo que no se puede enseñar, y qué se dice entonces. Siempre se dice algo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EnSuLugar {
    /// Cómo acabó la búsqueda, y qué falla.
    LoQueConsta,
    /// Que no se sabe a qué se debe, y lo que falta para saberlo.
    NoLoSe,
    /// Si es un título.
    SiEsUnTitulo,
}

/// ¿Hay que decir otra cosa? Vale en cualquier momento, y no solo tras buscar.
pub(crate) fn otra_cosa(s: &State, i: usize, decision: &Decision) -> Option<EnSuLugar> {
    if lo_cuenta_la_app(s, i, decision) {
        return Some(EnSuLugar::LoQueConsta);
    }
    let dicho = s.mensajes.get(i).map_or("", |m| m.texto.as_str());
    let situacion = &s.preguntado.situacion;
    let (texto, opciones) = match decision {
        Decision::Reply(texto) => (texto, &[][..]),
        Decision::Pregunta { texto, opciones } => (texto, opciones.as_slice()),
        _ => return None,
    };
    let hay = situacion.descargas.len();
    let nombra = |t: &str| fuentes::nombra_una_que_no_hay(t, hay);
    if nombra(texto)
        || opciones.iter().any(|o| nombra(o))
        || fuentes::habla_por_dentro(texto, dicho)
    {
        return Some(EnSuLugar::SiEsUnTitulo);
    }
    let sabe = situacion
        .puertos
        .as_ref()
        .map_or(String::new(), |p| format!("puertos ports router {p}"));
    fuentes::se_inventa_la_causa(texto, dicho, &sabe).then(|| {
        if viene_de_buscar(s) {
            EnSuLugar::LoQueConsta
        } else {
            EnSuLugar::NoLoSe
        }
    })
}

/// Lo dice.
pub(crate) fn decir_en_su_lugar(s: &mut State, que: EnSuLugar) {
    match que {
        EnSuLugar::LoQueConsta => queja(s),
        EnSuLugar::SiEsUnTitulo => {
            let dicho = crate::encontrar::lo_ultimo_dicho(s);
            let texto = t!("No sé si es un título o me pides otra cosa. ¿Lo busco?");
            decir(s, texto.to_owned(), &[], vec![esa_frase(&dicho)]);
        }
        EnSuLugar::NoLoSe => {
            let texto = t!(
                "No sé a qué se debe, y no quiero adivinarlo. ¿Qué estabas haciendo, y con qué archivo o qué búsqueda te pasa?"
            );
            let opciones = [
                t!("Una descarga no avanza"),
                t!("Un vídeo no se ve o no se oye"),
                t!("La búsqueda no encuentra nada"),
            ];
            decir(
                s,
                texto.to_owned(),
                &[],
                opciones.map(str::to_owned).to_vec(),
            );
        }
    }
}

/// En una frase, cómo acabó la última búsqueda, para ponerlo detrás de lo que ha averiguado una tarea.
pub(super) fn la_cuenta(s: &State) -> Option<String> {
    la_de_aqui(s).map(|b| cuantos(s, b))
}

fn cuantos(s: &State, b: &Busqueda) -> String {
    let texto = &b.texto;
    match s.resultados.len() {
        0 => tf!("Lo último que he buscado es «{texto}», y no ha salido nada."),
        1 => tf!("Lo último que he buscado es «{texto}», y ha salido 1 resultado."),
        n => tf!("Lo último que he buscado es «{texto}», y han salido {n} resultados."),
    }
}

/// Lo que ha usado una tarea. Cambiar algo de las fuentes no es mirarlas, si ha salido; y mirar qué les pasa sí lo es.
pub(super) fn lo_usado(nombre: &str, argumentos: &str, ha_salido: bool) -> String {
    let dice = |p: &str| argumentos.contains(&format!("\"{p}\""));
    match nombre {
        "fuentes" if ha_salido && !["ver", "probar", "proponer"].iter().any(|q| dice(q)) => {
            "cambiar_fuentes".to_owned()
        }
        "que_falla" if dice("fuentes") => "fuentes".to_owned(),
        otra => otra.to_owned(),
    }
}

/// Cómo ha ido una búsqueda al acabar una tarea.
pub(super) enum Cuenta {
    /// Lo que dice el modelo no habla de eso.
    NoHabla,
    /// Solo hablaba de eso: lo dice la app.
    Ella,
    /// Además ha averiguado algo: eso se queda, con la cuenta de la app.
    Con(String),
}

/// Las cuentas de resultados y de fuentes las pone siempre la app, haya hecho lo que haya hecho la tarea por el camino.
pub(super) fn cuenta_de(s: &State, contesta: &str, herramientas: &[String]) -> Cuenta {
    const DE_MIRAR: [&str; 3] = ["buscar", "fuentes", "descargas"];
    let usa = |que: &str| herramientas.iter().any(|h| h == que);
    // La que ha hecho la tarea no tiene su mensaje en la conversación, y cuenta igual.
    let la_suya = || ultima(s).filter(|_| usa("buscar")).map(|b| cuantos(s, b));
    let Some(cuenta) = la_cuenta(s).or_else(la_suya) else {
        return Cuenta::NoHabla;
    };
    if contesta.trim().is_empty() {
        // Sin haber mirado nada, y si no se habla de la búsqueda, contar cómo acabó no contesta a lo que se ha dicho.
        let dicho = crate::encontrar::lo_ultimo_dicho(s);
        let habla_de_ella =
            fuentes::habla_de_como_va(&dicho) || fuentes::cuenta_un_problema(&dicho);
        let solo_eso = herramientas.iter().all(|h| DE_MIRAR.contains(&h.as_str()));
        return if solo_eso && habla_de_ella {
            Cuenta::Ella
        } else if solo_eso && usa("buscar") && undaload_brain::descargar::pide_buscar(&dicho) {
            Cuenta::Con(cuenta)
        } else {
            Cuenta::NoHabla
        };
    }
    let dicho = crate::encontrar::lo_ultimo_dicho(s);
    // De un problema, con haber mirado las fuentes no se sabe la causa: se la inventaría. Lo que consta de ellas lo sabe la app.
    // Si ha cambiado algo de ellas, eso sí lo tiene que contar.
    let ha_mirado = (usa("buscar") || usa("fuentes")) && !usa("cambiar_fuentes");
    let se_queja = ha_mirado && fuentes::cuenta_un_problema(&dicho) && !fuentes::pide_algo(&dicho);
    let solo_fuentes = !herramientas.is_empty()
        && herramientas
            .iter()
            .all(|h| ["buscar", "fuentes"].contains(&h.as_str()));
    if se_queja && (solo_fuentes || fuentes::habla_de_las_fuentes(contesta)) {
        return Cuenta::Ella;
    }
    if !fuentes::cuenta_la_busqueda(contesta) {
        return Cuenta::NoHabla;
    }
    let queda = fuentes::sin_la_cuenta(contesta, &dicho);
    // A quien solo contaba algo se le dice lo que consta y se le pregunta.
    if queda.is_empty() || !fuentes::encarga_o_pregunta(&dicho) {
        Cuenta::Ella
    } else {
        Cuenta::Con(format!("{queda}\n\n{cuenta}"))
    }
}

/// De lo que ha salido, por su año. Si no consta el de varias, se le enseñan y elige.
fn por_año(s: &mut State, cual: PorAño) {
    let año = |r: &Resultado| undaload_sources::publicacion::leer(&r.hit.title, false).año;
    let mut con_año: Vec<(u16, Resultado)> = s
        .resultados
        .iter()
        .filter_map(|r| Some((año(r)?, r.clone())))
        .collect();
    con_año.sort_by_key(|(a, _)| *a);
    let varios = con_año.first().map(|(a, _)| *a) != con_año.last().map(|(a, _)| *a);
    if cual == PorAño::LaNueva {
        con_año.reverse();
    }
    let (texto, suyas): (&str, Vec<Resultado>) = if varios {
        let dice = match cual {
            PorAño::LaVieja => {
                t!("Esto es lo que ha salido, de lo más antiguo a lo más nuevo. ¿Cuál es?")
            }
            PorAño::LaNueva => {
                t!("Esto es lo que ha salido, de lo más nuevo a lo más antiguo. ¿Cuál es?")
            }
        };
        (dice, con_año.into_iter().map(|(_, r)| r).collect())
    } else {
        let dice = t!("De lo que ha salido no consta de qué año es cada uno. ¿Cuál de estos es?");
        (dice, s.resultados.clone())
    };
    decir(s, texto.to_owned(), &[], vec![(*NO_ES_ESE).to_owned()]);
    if let Some(m) = s.mensajes.last_mut() {
        m.resultados = suyas.into_iter().take(PARA_ELEGIR).collect();
    }
}

fn las_nombradas(s: &State, dicho: &str) -> Vec<Cual> {
    let hay = las_que_hay(s);
    let nombres: Vec<_> = hay.iter().map(|(_, n)| n.clone()).collect();
    let suyas = fuentes::nombradas(dicho, &nombres);
    let suyas = suyas.into_iter().take(DE_UNA_VEZ);
    suyas.map(|i| hay[i].0.clone()).collect()
}

/// Se queja de lo que se ha buscado, o pregunta cómo va una fuente. Se le dice lo que consta y se le pregunta qué falla: no se busca
/// nada hasta saberlo.
pub(crate) fn queja(s: &mut State) {
    let dicho = crate::encontrar::lo_ultimo_dicho(s);
    let en = las_nombradas(s, &dicho);
    if !en.is_empty() {
        return if dicho.contains(['?', '？']) {
            como_estan(s, &en)
        } else {
            no_sale(s, en, None, &dicho)
        };
    }
    let salieron = s.resultados.len();
    let Some(texto) = la_de_aqui(s)
        .map(|b| b.texto.clone())
        .filter(|_| salieron > 0)
    else {
        return no_sale(s, en, None, &dicho);
    };
    let cuantos = match salieron {
        1 => tf!("Lo último que he buscado es «{texto}», y ha salido 1 resultado."),
        n => tf!("Lo último que he buscado es «{texto}», y han salido {n} resultados."),
    };
    let opciones = [*NO_SALE, *NO_ES_ESE, *OTRO_IDIOMA].map(str::to_owned);
    let mut opciones = opciones.to_vec();
    opciones.push(esa_frase(&dicho));
    decir(
        s,
        format!("{cuantos} {}", t!("¿Qué es lo que falla?")),
        &[],
        opciones,
    );
}

/// Pulsa qué es lo que falla, o en qué idioma lo quiere. Lo hace la app, sin volver a preguntar al modelo.
fn lo_que_falla_es(s: &mut State, i: usize, dicho: &str) -> bool {
    let antes = &s.mensajes[..i];
    let ofrecia = antes.iter().rfind(|m| m.rol == Rol::Asistente);
    if !ofrecia.is_some_and(|m| m.opciones.iter().any(|o| o == dicho)) {
        return false;
    }
    let es = |cual: &str| cual == dicho;
    if es(*NO_SALE) || es(*NO_ES_ESE) {
        preparar(s, i);
        como_se_llama(s, Vec::new(), None);
    } else if es(*OTRO_IDIOMA) {
        preparar(s, i);
        let opciones = [*EN_ESPANOL, *EN_INGLES].map(str::to_owned);
        decir(
            s,
            t!("¿En qué idioma lo quieres?").to_owned(),
            &[],
            opciones.to_vec(),
        );
    } else if (es(*EN_ESPANOL) || es(*EN_INGLES))
        && let Some(texto) = ultima(s).map(|b| b.texto.clone())
    {
        let idioma = if es(*EN_ESPANOL) { "es" } else { "en" };
        preparar(s, i);
        let mut plan = con_ese_titulo(&texto);
        plan.language = Some(idioma.to_owned());
        runtime::buscar_lo_pedido(s, plan);
    } else {
        return false;
    }
    true
}

/// Lo último que dijo el asistente fue lo que había encontrado.
fn viene_de_buscar(s: &State) -> bool {
    let ultimo = s.mensajes.iter().rfind(|m| m.rol == Rol::Asistente);
    ultimo.is_some_and(|m| m.busqueda.is_some())
}

/// Lo que se le contó al modelo de la situación va con lo que se conteste ahora.
fn preparar(s: &mut State, i: usize) {
    s.preguntado = runtime::preparar_pregunta(s, i).preguntado;
}

/// Lo dice el asistente. Al modelo no le llega cómo se llaman las de la persona: el nombre lo pudo poner la web.
fn decir(s: &mut State, texto: String, de: &[Cual], opciones: Vec<String>) {
    let eco = s.preguntado.eco(Decision::Reply(sin_nombres(&texto, de)));
    s.mensajes.push(Mensaje {
        eco: Some(eco),
        opciones,
        ..Mensaje::nuevo(Rol::Asistente, texto)
    });
}

fn sin_nombres(texto: &str, de: &[Cual]) -> String {
    de.iter().fold(texto.to_owned(), |t, c| match c {
        Cual::Suya(_, nombre) if !nombre.is_empty() => t.replace(nombre.as_str(), "esa fuente"),
        _ => t,
    })
}

/// La última búsqueda, si se puede hablar de ella.
fn ultima(s: &State) -> Option<&Busqueda> {
    s.busqueda
        .as_ref()
        .filter(|b| !b.texto.trim().is_empty())
        .filter(|b| crate::candado::deja_buscar(s, b.categoria, &b.texto))
}

fn respuesta<'a>(b: &'a Busqueda, cual: &Cual) -> Option<&'a Respuesta> {
    match cual {
        Cual::Serie(kind) => b.fuentes.iter().find(|(k, _)| k == kind).map(|(_, r)| r),
        Cual::Suya(id, _) => b.buscadores.iter().find(|(k, _)| k == id).map(|(_, r)| r),
    }
}

/// Lo que le pasa, sin más: que está bloqueada o que no responde. Por qué, no se sabe, y no se dice.
fn que_le_pasa(m: &str) -> String {
    if m.starts_with(consultor::BLOQUEADA_AQUI) {
        t!("está bloqueada en tu conexión").to_owned()
    } else if m.starts_with(consultor::CAIDA) {
        t!("no responde").to_owned()
    } else {
        motivo(m)
    }
}

/// Un motivo de los que ya se enseñan en Fuentes, dentro de una frase.
fn motivo(m: &str) -> String {
    let m = undaload_idioma::frase(m);
    formato::minuscula(m.trim_end_matches('.'))
}

/// Lo que consta de una, y si hace falta preguntarle ahora para saberlo.
fn consta(s: &State, cual: &Cual) -> (String, bool) {
    let n = cual.nombre();
    let apagada = matches!(cual, Cual::Suya(id, _) if s.preferencias.webs.iter().any(|b| b.id == *id && b.apagado));
    if apagada {
        let dicho =
            tf!("«{n}» está apagada: no se busca en ella hasta que la enciendas en Fuentes.");
        return (dicho, false);
    }
    if let Cual::Serie(kind) = cual
        && let Some((_, por)) = consultor::NO_DISPONIBLES.iter().find(|(k, _)| k == kind)
    {
        return (tf!("En {n} no se puede buscar: {}.", motivo(por)), false);
    }
    let antes = s.chequeo.ultima_vez(cual.clave());
    let hace_poco = antes.is_some_and(|(cuando, _)| consultor::ahora() - cuando < RECIENTE);
    let (mut dicho, pregunta) = match ultima(s) {
        None => (
            tf!("{n} está puesta, y desde que abriste Undaload no se le ha preguntado nada."),
            true,
        ),
        Some(b) => {
            let q = &b.texto;
            match respuesta(b, cual) {
                Some(Respuesta::Lista(0)) => (
                    tf!("Al buscar «{q}», {n} contestó y no dio nada."),
                    !hace_poco,
                ),
                Some(Respuesta::Lista(1)) => (
                    tf!("Al buscar «{q}», {n} contestó y dio 1 resultado."),
                    !hace_poco,
                ),
                Some(Respuesta::Lista(k)) => (
                    tf!("Al buscar «{q}», {n} contestó y dio {k} resultados."),
                    !hace_poco,
                ),
                Some(Respuesta::Esperando) => (
                    tf!("{n} aún no ha contestado a «{q}»: sigue buscando."),
                    false,
                ),
                Some(Respuesta::Fallo(m)) => (
                    if m.starts_with(consultor::CAIDA) {
                        tf!("Al buscar «{q}», {n} no respondió.")
                    } else {
                        tf!("Al buscar «{q}», {n} falló: {}.", que_le_pasa(m))
                    },
                    // Ni a la que pide un rato, ni a la que pide una persona, ni a la que no llega la conexión se le insiste.
                    consultor::es_pasajero(m)
                        && !consultor::pide_esperar(m)
                        && !m.starts_with(consultor::BLOQUEADA_AQUI),
                ),
                None => {
                    let suyo = match cual {
                        Cual::Serie(kind) => b.sin_preguntar.iter().find(|(k, _)| k == kind),
                        Cual::Suya(..) => None,
                    };
                    match suyo {
                        Some((_, por)) => {
                            let por = motivo(crate::vista::fuentes::por_que_no(*por));
                            (tf!("A {n} no se le ha preguntado por «{q}»: {por}."), false)
                        }
                        None => {
                            let no_trata =
                                matches!(cual, Cual::Serie(kind) if !cubre(*kind, b.categoria));
                            let dicho = if no_trata {
                                tf!(
                                    "A {n} no se le ha preguntado por «{q}»: no trata esa categoría."
                                )
                            } else {
                                tf!("A {n} no se le ha preguntado por «{q}».")
                            };
                            (dicho, true)
                        }
                    }
                }
            }
        }
    };
    if let Some((cuando, dio)) = antes.filter(|_| pregunta) {
        let cuando = formato::fecha_y_hora(cuando);
        dicho.push(' ');
        dicho.push_str(&match dio {
            0 => tf!("Contestó por última vez el {cuando}, sin resultados."),
            1 => tf!("Contestó por última vez el {cuando}, con 1 resultado."),
            k => tf!("Contestó por última vez el {cuando}, con {k} resultados."),
        });
    }
    if let Cual::Serie(kind) = cual
        && let Some(rota) = s.chequeo.rota(*kind)
    {
        dicho.push(' ');
        dicho.push_str(&rota.frase());
        dicho.push('.');
    }
    (dicho, pregunta)
}

/// Cómo está cada una. A la que no se sabe, se le pregunta ahora.
fn como_estan(s: &mut State, cuales: &[Cual]) {
    let mut lineas = Vec::new();
    let mut por_preguntar = Vec::new();
    for cual in cuales {
        let (dicho, pregunta) = consta(s, cual);
        let ahora = (pregunta && !s.sin_red)
            .then(|| con_que_se_pregunta(s, cual))
            .flatten();
        match (pregunta, ahora) {
            (true, Some(con)) => {
                let linea = format!("{dicho} {}", t!("Se lo pregunto ahora."));
                por_preguntar.push((cual.clone(), con, linea.clone()));
                lineas.push(linea);
            }
            (true, None) => lineas.push(format!("{dicho} {}", no_lo_sabe(s))),
            (false, _) => lineas.push(dicho),
        }
    }
    decir(s, lineas.join("\n\n"), cuales, Vec::new());
    for (cual, con, linea) in por_preguntar {
        preguntar(s, cual, con, linea, false);
    }
}

fn no_lo_sabe(s: &State) -> &'static str {
    if s.sin_red {
        t!("Este Mac no tiene conexión, así que no sé si contesta ahora.")
    } else {
        t!("No sé si contesta ahora.")
    }
}

/// Qué se le pregunta para saber si contesta: lo último que se buscó, si es de lo suyo, o algo corriente de lo que tiene.
fn con_que_se_pregunta(s: &State, cual: &Cual) -> Option<(String, Option<Category>)> {
    let b = ultima(s);
    let Cual::Serie(kind) = cual else {
        return b.map(|b| (b.texto.clone(), None));
    };
    if !se_le_puede_preguntar(s, *kind) {
        return None;
    }
    if let Some(b) = b.filter(|b| cubre(*kind, b.categoria)) {
        return Some((b.texto.clone(), b.categoria));
    }
    const CON: [(Category, &str); 12] = [
        (Category::Libros, "Quijote"),
        (Category::Games, "chess"),
        (Category::Movies, "Nosferatu"),
        (Category::Tv, "Nosferatu"),
        (Category::Music, "Bach"),
        (Category::Programas, "VLC"),
        (Category::Android, "VLC"),
        (Category::Modelos, "llama"),
        (Category::Recursos, "wood"),
        (Category::Anime, "astro"),
        (Category::Otros, "Madrid"),
        (Category::Adult, "amateur"),
    ];
    let (cat, con) = CON.iter().find(|(c, _)| cubre(*kind, Some(*c)))?;
    Some(((*con).to_owned(), Some(*cat)))
}

/// En una búsqueda tampoco se le preguntaría: pide una cuenta que no hay, o necesita algo que no está instalado.
fn se_le_puede_preguntar(s: &State, kind: SourceKind) -> bool {
    match kind {
        SourceKind::Civitai => crate::cuentas::lista(s, undaload_sources::cuentas::Sitio::Civitai),
        _ => true,
    }
}

/// Le pregunta solo a ella, por donde va cualquier búsqueda y con lo mismo que se le espera, sin servirse de lo que contestó
/// antes. De las de la persona no se sabe desde aquí si la petición ha llegado a salir, y no se dice.
fn preguntar(
    s: &mut State,
    cual: Cual,
    (texto, categoria): (String, Option<Category>),
    decia: String,
    buscado: bool,
) {
    let (infra, buzon) = (s.entorno.infra(), s.entorno.buzon());
    let privada = s.preferencias.privada;
    let contesta =
        move |cual: Cual, texto: String, (fin, ha_salido): (Result<usize, String>, bool)| {
            buzon.enviar(Evento::FuenteComprobada(Box::new(Comprobada {
                cual,
                texto,
                fin,
                ha_salido,
                decia,
                buscado,
                privada,
            })));
        };
    let id = match &cual {
        Cual::Serie(kind) => {
            let kind = *kind;
            s.entorno.lanzar(async move {
                let consulta = consultor::consultar(kind, &texto, categoria, &infra);
                let (fin, ha_salido) = de_verdad(kind, consulta).await;
                contesta(cual, texto, (fin.map(|r| r.len()), ha_salido));
            });
            return;
        }
        Cual::Suya(id, _) => id.clone(),
    };
    if let Some(web) = s.preferencias.webs.iter().find(|b| b.id == id).cloned() {
        if web.pintada {
            crate::webs::preparar_ojos(s);
        }
        s.entorno.lanzar(async move {
            let dicho = texto.clone();
            let fin = crate::webs::consultar(vec![web], dicho, None, infra, |_, _| {}, None).await;
            contesta(cual, texto, (fin.map(|lote| lote.resultados.len()), false));
        });
        return;
    }
    let config = s.entorno.indexadores().iter().find(|c| c.id == id).cloned();
    let Some(config) = config else {
        let falta = t!("No se ha podido leer su clave del Llavero").to_owned();
        return contesta(cual, texto, (Err(falta), false));
    };
    s.entorno.lanzar(async move {
        let fin = consultor::consultar_indexadores(vec![config], texto.clone(), None, infra).await;
        contesta(cual, texto, (fin.map(|lote| lote.resultados.len()), false));
    });
}

/// Ya ha contestado, o no: va donde se dijo que se le preguntaba.
pub(crate) fn comprobada(s: &mut State, c: Comprobada) {
    let suya = matches!(c.cual, Cual::Suya(..));
    if let Ok(dio) = &c.fin
        && !c.privada
        && (c.ha_salido || suya)
    {
        s.chequeo.contesta(c.cual.clave(), *dio, consultor::ahora());
    }
    // Si se ha pasado a otra conversación, aquí ya no se espera.
    let suyo = s
        .mensajes
        .iter()
        .rposition(|m| m.rol == Rol::Asistente && m.texto.contains(&c.decia));
    let Some(i) = suyo else { return };
    let (q, n) = (&c.texto, c.cual.nombre());
    let dicho = if c.ha_salido {
        match &c.fin {
            Ok(0) => tf!("Le he preguntado ahora a {n}: contesta, y con «{q}» no da nada."),
            Ok(1) => tf!("Le he preguntado ahora a {n}: contesta, y con «{q}» da 1 resultado."),
            Ok(k) => tf!("Le he preguntado ahora a {n}: contesta, y con «{q}» da {k} resultados."),
            Err(m) => tf!("Le he preguntado ahora a {n}: {}.", que_le_pasa(m)),
        }
    } else {
        let dicho = match &c.fin {
            Ok(0) => tf!("En {n}, con «{q}» no sale nada."),
            Ok(1) => tf!("En {n}, con «{q}» sale 1 resultado."),
            Ok(k) => tf!("En {n}, con «{q}» salen {k} resultados."),
            Err(m) => tf!("De {n} no se ha podido saber: {}.", que_le_pasa(m)),
        };
        if suya {
            dicho
        } else {
            format!("{dicho} {}", t!("Ahora no se le ha preguntado."))
        }
    };
    // Lo que constaba de antes se queda; que se le iba a preguntar, no.
    let antes = c.decia.strip_suffix(t!("Se lo pregunto ahora."));
    let dice = format!("{}{dicho}", antes.unwrap_or_default());
    let Some(m) = s.mensajes.get_mut(i) else {
        return;
    };
    m.texto = m.texto.replacen(&c.decia, &dice, 1);
    if c.buscado && matches!(c.fin, Ok(n) if n > 0) {
        m.opciones = vec![tf!("Busca «{q}»")];
    }
    let eco = sin_nombres(&m.texto, std::slice::from_ref(&c.cual));
    if let Some(suyo) = &mut m.eco {
        suyo.decision = Decision::Reply(eco);
    }
}

/// Cómo se llaman las que no han respondido, también las de la persona.
fn las_que_fallan(s: &State, b: &Busqueda) -> Vec<String> {
    let fallo = |r: &Respuesta| matches!(r, Respuesta::Fallo(_));
    let kinds = b
        .fuentes
        .iter()
        .filter(|(k, r)| fallo(r) && !matches!(k, SourceKind::Torznab | SourceKind::Propio))
        .map(|(k, _)| k.label().to_owned());
    let p = &s.preferencias;
    let suya = |id: &String| {
        let web = p
            .webs
            .iter()
            .find(|w| w.id == *id)
            .map(|w| w.nombre.clone());
        web.or_else(|| {
            let suyo = p.indexadores.iter().find(|w| w.id == *id);
            suyo.map(|w| w.nombre.clone())
        })
    };
    let suyas = b.buscadores.iter().filter(|(_, r)| fallo(r));
    kinds.chain(suyas.filter_map(|(id, _)| suya(id))).collect()
}

/// «GitHub, ScummVM y 3 más».
pub(crate) fn en_lista(nombres: &[String]) -> String {
    match nombres {
        [] => String::new(),
        [uno] => uno.clone(),
        _ if nombres.len() > SE_NOMBRAN => tf!(
            "{} y {} más",
            nombres[..SE_NOMBRAN].join(", "),
            nombres.len() - SE_NOMBRAN
        ),
        [antes @ .., ultimo] => tf!("{} y {ultimo}", antes.join(", ")),
    }
}

/// Cómo van en general: las que han contestado en la última búsqueda, y cuáles no.
fn de_todas(s: &State) -> String {
    let Some(b) = ultima(s) else {
        return t!(
            "Aún no lo sé: desde que abriste Undaload no se le ha preguntado nada a ninguna. Busca algo y te digo cuáles \
             contestan."
        )
        .to_owned();
    };
    let mut dicho = tf!(
        "Al buscar «{}» han contestado {} de {}.",
        b.texto,
        b.contestadas(),
        b.preguntadas()
    );
    let fallan = las_que_fallan(s, b);
    let mas = match fallan.len() {
        0 => None,
        1 => Some(tf!("No ha respondido {}.", fallan[0])),
        _ => Some(tf!("No han respondido: {}.", en_lista(&fallan))),
    };
    let faltan = (b.pendientes() > 0).then(|| t!("Aún falta alguna por contestar.").to_owned());
    for otra in mas.into_iter().chain(faltan) {
        dicho.push(' ');
        dicho.push_str(&otra);
    }
    dicho
}

/// Buscó algo y no sale. Se dice lo que consta; si no se sabe qué era, se pregunta.
fn no_sale(s: &mut State, en: Vec<Cual>, que: Option<String>, frase: &str) {
    let ultimo = ultima(s).map(|b| b.texto.clone());
    let igual = |a: &str, b: &str| formato::llano(a) == formato::llano(b);
    match (que, ultimo) {
        (Some(que), Some(u)) if igual(&que, &u) => {
            let (dicho, falta) = lo_que_paso(s, &en);
            let falta: Vec<Cual> = falta.into_iter().map(|i| en[i].clone()).collect();
            if falta.is_empty() {
                decir(s, dicho, &en, Vec::new());
            } else {
                preguntar_por(s, &falta, &que);
            }
        }
        (Some(que), _) if en.is_empty() => buscar(s, &que),
        (Some(que), _) => preguntar_por(s, &en, &que),
        (None, Some(u)) => {
            let (dicho, _) = lo_que_paso(s, &en);
            let texto = format!("{dicho} {}", tf!("¿Era «{u}» lo que buscabas?"));
            let mut opciones = vec![era(&u), t!("No, era otra cosa").to_owned()];
            // Si nombra una fuente, habla de ella.
            opciones.extend(en.is_empty().then(|| esa_frase(frase)));
            decir(s, texto, &en, opciones);
            s.duda_de_fuente = Some(Duda {
                en,
                texto: Some(u),
                o_su_nombre: false,
            });
        }
        (None, None) => como_se_llama(s, en, Some(frase)),
    }
}

fn era(que: &str) -> String {
    tf!("Sí, «{que}»")
}

fn como_se_llama(s: &mut State, en: Vec<Cual>, frase: Option<&str>) {
    let texto = match en.first() {
        Some(cual) => tf!(
            "¿Cómo se llama lo que buscabas? Con el nombre se lo pregunto a {}.",
            cual.nombre()
        ),
        None => t!("¿Cómo se llama lo que buscabas?").to_owned(),
    };
    let frase = frase.filter(|_| en.is_empty()).map(esa_frase);
    decir(s, texto, &en, frase.into_iter().collect());
    s.duda_de_fuente = Some(Duda {
        en,
        texto: None,
        o_su_nombre: false,
    });
}

/// Lo que pasó con la última búsqueda en esas, o en todas. Y de cuáles no consta, por su puesto.
fn lo_que_paso(s: &State, en: &[Cual]) -> (String, Vec<usize>) {
    if en.is_empty() {
        let dicho = de_todas(s);
        return (dicho, Vec::new());
    }
    let mut falta = Vec::new();
    let mut lineas = Vec::new();
    for (i, cual) in en.iter().enumerate() {
        let (dicho, _) = consta(s, cual);
        let contesto = ultima(s)
            .and_then(|b| respuesta(b, cual))
            .is_some_and(|r| matches!(r, Respuesta::Lista(_) | Respuesta::Esperando));
        if !contesto {
            falta.push(i);
        }
        lineas.push(dicho);
    }
    (lineas.join(" "), falta)
}

/// Le pregunta a cada una por eso, y solo a ellas.
fn preguntar_por(s: &mut State, en: &[Cual], que: &str) {
    let mut lineas = Vec::new();
    let mut por_preguntar = Vec::new();
    for cual in en {
        let n = cual.nombre();
        let de_serie = match cual {
            Cual::Serie(kind) => {
                se_le_puede_preguntar(s, *kind)
                    && !consultor::NO_DISPONIBLES.iter().any(|(k, _)| k == kind)
            }
            Cual::Suya(..) => true,
        };
        let (dicho, _) = consta(s, cual);
        let apagada = matches!(cual, Cual::Suya(id, _) if s.preferencias.webs.iter().any(|b| b.id == *id && b.apagado));
        if !de_serie || apagada {
            lineas.push(dicho);
            continue;
        }
        if s.sin_red {
            lineas.push(format!("{n}: {}", no_lo_sabe(s)));
            continue;
        }
        let linea = tf!("Le pregunto a {n} por «{que}».");
        let cat = match cual {
            Cual::Serie(kind) => su_categoria(s, *kind),
            Cual::Suya(..) => None,
        };
        por_preguntar.push((cual.clone(), (que.to_owned(), cat), linea.clone()));
        lineas.push(linea);
    }
    decir(s, lineas.join("\n\n"), en, Vec::new());
    for (cual, con, linea) in por_preguntar {
        preguntar(s, cual, con, linea, true);
    }
}

/// En qué se le busca: en lo de la última búsqueda, si es de lo suyo, o en todo.
fn su_categoria(s: &State, kind: SourceKind) -> Option<Category> {
    let b = ultima(s).and_then(|b| b.categoria);
    let suya =
        |c: &Category| (*c != Category::Adult || kind.es_de_adultos()) && cubre(kind, Some(*c));
    b.filter(suya).or_else(|| {
        (!cubre(kind, None))
            .then(|| Category::ALL.into_iter().find(suya))
            .flatten()
    })
}

/// Ya se sabe cómo se llama: se busca como si lo acabara de pedir.
fn buscar(s: &mut State, que: &str) {
    runtime::buscar_lo_pedido(s, con_ese_titulo(que));
}

/// Contesta a «¿Era «…»?» o dice cómo se llama. Dice si lo ha hecho.
fn contesta_a_la_duda(s: &mut State, i: usize, dicho: &str, duda: Duda) -> bool {
    // «Cierra la app» ya no contesta a eso: es una orden, y la entiende quien toque.
    let manda = undaload_brain::camino::va_por_pasos(dicho) && !es_un_titulo(s, dicho);
    let nombre = fuentes::el_nombre_dicho(dicho).filter(|_| !manda);
    let que = match &duda.texto {
        Some(era_eso) if dicho == era(era_eso) || dicho == queria(era_eso) => Some(era_eso.clone()),
        Some(_) if dicho == t!("No, era otra cosa") => None,
        Some(era_eso) => match fuentes::si_o_no(dicho) {
            Some(true) => Some(era_eso.clone()),
            Some(false) => nombre,
            None if duda.o_su_nombre && nombre.is_some() => nombre,
            None => return false,
        },
        None if nombre.is_none() => return false,
        None => nombre,
    };
    preparar(s, i);
    match que {
        None => como_se_llama(s, duda.en, None),
        Some(que) if duda.en.is_empty() => buscar(s, &que),
        Some(que) => preguntar_por(s, &duda.en, &que),
    }
    true
}

/// Lo que consta, para quien lleva una tarea: cómo van, y lo de las que la persona ha nombrado.
pub(super) fn para_el_modelo(s: &State) -> String {
    let dicho = crate::encontrar::lo_ultimo_dicho(s);
    let suyas = nombradas(s, &dicho);
    let mut partes = vec![match ultima(s) {
        None => {
            "Desde que se abrió la app no se le ha preguntado nada a ninguna: no se sabe si contestan.".to_owned()
        }
        Some(b) => format!(
            "En la última búsqueda han contestado {} de {}, y {} no han respondido.",
            b.contestadas(),
            b.preguntadas(),
            b.fallidas()
        ),
    }];
    for kind in suyas.into_iter().take(DE_UNA_VEZ) {
        partes.push(consta(s, &Cual::Serie(kind)).0);
    }
    partes.push(
        "Que conteste no dice que tenga lo que se busca. De una que no conste, di que no lo sabes."
            .to_owned(),
    );
    partes.join(" ")
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;
    use crate::runtime::Entorno;

    /// Sin salir a ninguna parte: lo que se pregunte contesta que no hay conexión.
    struct Banco(State, std::path::PathBuf);

    impl Drop for Banco {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.1);
        }
    }

    const DE_JUEGOS: &str = "GitLab";

    impl Banco {
        fn nuevo(que: &str) -> Self {
            let nombre = format!("undaload-fuentes-{que}-{}", std::process::id());
            let base = std::env::temp_dir().join(nombre);
            let _ = std::fs::remove_dir_all(&base);
            let entorno = Entorno::en(&base.join("datos"), &base.join("bajadas"));
            let s = State {
                entorno: entorno.expect("entorno").sin_componentes().sin_internet(),
                ..State::default()
            };
            Self(s, base)
        }

        /// Con «zak» buscado: una no da nada, otra da dos, otra no responde y otra no trata de eso.
        fn con_zak(que: &str) -> Self {
            let mut b = Self::nuevo(que);
            b.0.busqueda = Some(Busqueda {
                id: 7,
                texto: "zak".into(),
                categoria: Some(Category::Games),
                fuentes: vec![
                    (SourceKind::DE_MUESTRA_DE_JUEGOS, Respuesta::Lista(0)),
                    (SourceKind::ItchIo, Respuesta::Lista(2)),
                    (
                        SourceKind::GitHub,
                        Respuesta::Fallo(consultor::CAIDA.into()),
                    ),
                ],
                ..Busqueda::default()
            });
            crate::chequeo::al_contestar(&mut b.0);
            b
        }

        fn dice(&mut self, dicho: &str) -> bool {
            self.0.mensajes.push(Mensaje::nuevo(Rol::Usuario, dicho));
            let i = self.0.mensajes.len() - 1;
            atender(&mut self.0, i)
        }

        fn ultimo(&self) -> &Mensaje {
            self.0.mensajes.last().expect("contesta")
        }

        /// Hasta que conteste la que se ha preguntado.
        fn espera(&mut self) {
            let hasta = Instant::now() + Duration::from_secs(60);
            while Instant::now() < hasta {
                if let Some(e) = self.0.entorno.siguiente_evento() {
                    let es = matches!(e, Evento::FuenteComprobada(_));
                    runtime::aplicar(&mut self.0, e);
                    if es {
                        return;
                    }
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            panic!("no ha contestado");
        }
    }

    /// El modelo solo dice que es una queja, o se equivoca: lo que ha pasado lo cuenta la app, y no busca nada hasta saber qué falla.
    #[test]
    fn de_una_queja_cuenta_la_app_como_acabo_la_busqueda() {
        let con = |que: &str, dicho: &str| {
            let mut b = Banco::con_zak(que);
            b.0.mensajes.push(Mensaje {
                busqueda: Some(7),
                ..Mensaje::nuevo(Rol::Asistente, "Busco «zak».")
            });
            b.0.mensajes.push(Mensaje::nuevo(Rol::Usuario, dicho));
            b
        };
        let dos = || {
            let de = |titulo| {
                crate::escenas::resultado(titulo, SourceKind::ItchIo, Category::Games, 1, 1)
            };
            vec![de("Zak"), de("Zak 2")]
        };
        let decide = |b: &Banco, d: Decision| lo_cuenta_la_app(&b.0, b.0.mensajes.len() - 1, &d);
        let id = |b: &Banco| b.0.busqueda.as_ref().map(|b| b.id);

        let mut b = con("queja-idioma", "me has traído la versión en portugués");
        b.0.resultados = dos();
        let acabo = como_acabo(&b.0).expect("se sabe");
        assert_eq!(
            (acabo.texto.as_str(), acabo.en, acabo.resultados),
            ("zak", "games", 2)
        );
        assert_eq!((acabo.han_contestado, acabo.de), (2, 3));
        assert!(decide(&b, Decision::Queja));
        queja(&mut b.0);
        let m = b.ultimo();
        assert!(
            m.texto
                .contains("«zak», y han salido 2 resultados. ¿Qué es lo que falla?"),
            "{}",
            m.texto
        );
        assert_eq!(id(&b), Some(7));
        runtime::contestar_con(&mut b.0, *OTRO_IDIOMA);
        assert_eq!(b.ultimo().opciones, [*EN_ESPANOL, *EN_INGLES]);
        runtime::contestar_con(&mut b.0, *EN_ESPANOL);
        let hay = b.0.busqueda.as_ref().expect("busca");
        assert!(hay.id != 7 && hay.texto == "zak" && hay.filtros.idioma.as_deref() == Some("es"));

        // Con una fuente nombrada, lo suyo, decida lo que decida el modelo.
        let mut b = con("queja-fuente", &format!("pues en {DE_JUEGOS} sí que está"));
        for d in [
            Decision::Tarea,
            Decision::Reply("No puedo abrir esa web.".into()),
        ] {
            assert!(decide(&b, d));
        }
        queja(&mut b.0);
        assert!(
            b.ultimo()
                .texto
                .contains(&format!("{DE_JUEGOS} contestó y no dio nada")),
            "{}",
            b.ultimo().texto
        );
        // Diga lo que diga lo demás, y en los tres idiomas.
        for (n, dicho) in [
            &format!("I literally have it open on {DE_JUEGOS}"),
            &format!("le di a descargar en {DE_JUEGOS} y tan ricamente"),
            &format!("我在 {DE_JUEGOS} 上看到了"),
        ]
        .into_iter()
        .enumerate()
        {
            let b = con(&format!("queja-nombra-{n}"), dicho);
            assert!(
                decide(&b, Decision::Reply("Qué bien, lo tiene.".into())),
                "{dicho}"
            );
        }
        // Pedir algo de ella no es preguntar cómo va.
        for pide in [
            &format!("ábreme la web de {DE_JUEGOS}"),
            &format!("¿qué es {DE_JUEGOS}?"),
        ] {
            assert!(!decide(&con("queja-pide", pide), Decision::Tarea), "{pide}");
        }

        // «Aquí lo tienes», y no hay nada. Si lo hay, sí.
        let mut b = con("queja-aqui", "¿y dónde está?");
        let aqui = || Decision::Reply("Aquí lo tienes, arriba.".into());
        assert!(decide(&b, aqui()));
        b.0.resultados = dos();
        assert!(!decide(&b, aqui()));

        // Lo mismo otra vez, solo si lo pide o si cambia algo.
        let otra = |idioma: Option<&str>| {
            let mut plan = con_ese_titulo("zak");
            plan.language = idioma.map(str::to_owned);
            Decision::Search(plan)
        };
        assert!(decide(&con("queja-otra", "sigue sin salir"), otra(None)));
        assert!(!decide(&con("queja-zak", "zak otra vez"), otra(None)));
        assert!(!decide(
            &con("queja-es", "mejor en español"),
            otra(Some("es"))
        ));
    }

    /// Decía que Wikisource no trata libros. De la que no consta nada, no se dice por qué.
    #[test]
    fn de_una_que_trata_de_eso_no_se_dice_que_no() {
        let mut b = Banco::con_zak("trata");
        b.0.busqueda.as_mut().expect("está").categoria = Some(Category::Libros);
        let dice = |kind| consta(&b.0, &Cual::Serie(kind)).0;
        let dicho = dice(SourceKind::Wikisource);
        assert!(dicho.contains("no se le ha preguntado"), "{dicho}");
        assert!(!dicho.contains("no trata"), "{dicho}");
        assert!(dice(SourceKind::HuggingFace).contains("no trata esa categoría"));
    }

    /// Tras buscar «zak», con lo que haya salido.
    fn tras_buscar(que: &str, titulos: &[&str]) -> Banco {
        let mut b = Banco::con_zak(que);
        b.0.mensajes.push(Mensaje {
            busqueda: Some(7),
            ..Mensaje::nuevo(Rol::Asistente, "Busco «zak».")
        });
        let de = |t: &&str| crate::escenas::resultado(t, SourceKind::ItchIo, Category::Games, 1, 1);
        b.0.resultados = titulos.iter().map(de).collect();
        b
    }

    /// Una tarea volvía a buscar, decía que no había salido nada y mandaba añadir fuentes a mano. Habían salido dos.
    #[test]
    fn de_una_queja_que_no_nombra_nada_cuenta_la_app_lo_que_consta() {
        for (n, dicho) in [
            "llevo media hora y no hay manera",
            "esto no va ni a la de tres",
            "¿y dónde está lo que te he pedido?",
        ]
        .into_iter()
        .enumerate()
        {
            let mut b = tras_buscar(&format!("nada-{n}"), &["Zak", "Zak 2"]);
            b.0.mensajes.push(Mensaje::nuevo(Rol::Usuario, dicho));
            let i = b.0.mensajes.len() - 1;
            let repite = Decision::Search(con_ese_titulo("la de antes"));
            for d in [
                Decision::Tarea,
                Decision::Reply("Ahora lo miro.".into()),
                repite,
            ] {
                assert!(lo_cuenta_la_app(&b.0, i, &d), "{dicho}");
            }
            queja(&mut b.0);
            let texto = &b.ultimo().texto;
            assert!(
                texto.contains("«zak», y han salido 2 resultados"),
                "{texto}"
            );
        }
        // Lo que diga de otra cosa sigue siendo suyo.
        let mut b = tras_buscar("nada-otra", &["Zak"]);
        let otra = Mensaje::nuevo(Rol::Usuario, "¿cuánto le queda a la ISO?");
        b.0.mensajes.push(otra);
        let i = b.0.mensajes.len() - 1;
        let dice = |t: &str| lo_cuenta_la_app(&b.0, i, &Decision::Reply(t.into()));
        assert!(!dice("Le quedan dos minutos."));
        assert!(dice("La búsqueda no encontró nada."));
    }

    /// Una palabra corriente no es una fuente, aunque la lleve en lo que cuenta de sí.
    #[test]
    fn una_palabra_corriente_no_es_una_fuente() {
        let b = Banco::nuevo("corriente");
        for dicho in [
            "ponme música de baile",
            "la biblioteca me sale vacía",
            "los datos están mal",
            "qué partituras tienes",
        ] {
            assert!(las_nombradas(&b.0, dicho).is_empty(), "{dicho}");
        }
        for dicho in [
            "Gallica no va",
            "¿va bien datos.gob.es?",
            "Incompetech falla",
            "¿y Gutenberg?",
        ] {
            assert_eq!(las_nombradas(&b.0, dicho).len(), 1, "{dicho}");
        }
    }

    /// Lo que el modelo supone no se enseña, y siempre se dice algo en su lugar. Un encargo sigue siendo suyo.
    #[test]
    fn lo_que_no_consta_no_se_dice_y_no_se_queda_muda() {
        let contesta = |b: &mut Banco, dicho: &str, d: Decision| {
            b.0.mensajes.push(Mensaje::nuevo(Rol::Usuario, dicho));
            let que = otra_cosa(&b.0, b.0.mensajes.len() - 1, &d);
            if let Some(que) = que {
                decir_en_su_lugar(&mut b.0, que);
                let m = b.ultimo();
                assert!(m.rol == Rol::Asistente && !m.texto.is_empty() && !m.opciones.is_empty());
            }
            que
        };
        let dice = |t: &str| Decision::Reply(t.into());
        // Sin haber buscado nada.
        let mut b = Banco::nuevo("suelto");
        let cambia = dice("Prueba a cambiar el DNS.");
        assert_eq!(
            contesta(&mut b, "las portadas salen con errores", cambia),
            Some(EnSuLugar::NoLoSe)
        );
        let dentro = dice("Te lo he puesto en JSON.");
        assert_eq!(
            contesta(&mut b, "calla un rato", dentro),
            Some(EnSuLugar::SiEsUnTitulo)
        );
        let cual = Decision::Pregunta {
            texto: "¿Cuál?".into(),
            opciones: vec!["La #1".into(), "La #2".into()],
        };
        assert_eq!(
            contesta(&mut b, "suéltame", cual),
            Some(EnSuLugar::SiEsUnTitulo)
        );
        for (dicho, d) in [
            (
                "¿cómo cambio de carpeta?",
                dice("Desde Ajustes, en Descargas."),
            ),
            ("gracias, maja", dice("A ti.")),
        ] {
            assert_eq!(contesta(&mut b, dicho, d), None, "{dicho}");
        }
        // Tras buscar.
        for (n, (dicho, d, que)) in [
            (
                "ayer formateé el Mac y han volado mis novelas",
                dice("Conéctalo."),
                Some(EnSuLugar::LoQueConsta),
            ),
            (
                "ahí sale entera y suena de lujo por cierto",
                dice("Qué bien."),
                Some(EnSuLugar::LoQueConsta),
            ),
            ("me encanta esta peli", dice("Es preciosa."), None),
            ("good morning", dice("Buenos días."), None),
            (
                "hoy ha llovido todo el día",
                dice("Buen día de sofá."),
                None,
            ),
            (
                "¿y la tercera entrega?",
                Decision::Search(con_ese_titulo("Zak 3")),
                None,
            ),
            (
                "esa no, la de 1962",
                Decision::Search(con_ese_titulo("Zak 1962")),
                None,
            ),
            ("otra por el estilo", Decision::Tarea, None),
            ("en catalán", Decision::Search(con_ese_titulo("zak")), None),
            ("cuánto ocupa", dice("Ocupa 3 GB."), None),
            (
                "no me la enseña de ninguna forma que yo sepa",
                Decision::Search(con_ese_titulo("de ninguna forma")),
                Some(EnSuLugar::LoQueConsta),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let mut b = tras_buscar(&format!("muda-{n}"), &["Zak", "Zak 2"]);
            assert_eq!(contesta(&mut b, dicho, d), que, "{dicho}");
        }
    }

    /// De una queja, tras mirar solo las fuentes, no se sabe la causa. Si ha cambiado algo o ha mirado otra cosa, vale lo que diga.
    #[test]
    fn de_una_queja_no_dice_la_causa_quien_solo_ha_mirado_las_fuentes() {
        let como = |n: usize, dicho: &str, contesta: &str, usadas: &[(&str, &str)]| {
            let mut b = tras_buscar(&format!("causa-{n}"), &["Zak"]);
            // Como si la búsqueda la hubiera hecho la tarea: sin mensaje suyo.
            if n >= 7 {
                let resto = b.0.mensajes.iter().filter(|m| m.busqueda.is_none());
                b.0.mensajes = resto.cloned().collect::<Vec<_>>().into();
            }
            b.0.mensajes.push(Mensaje::nuevo(Rol::Usuario, dicho));
            let usadas = usadas
                .iter()
                .map(|(n, a)| lo_usado(n, a, !a.contains("roto")));
            let usadas: Vec<String> = usadas.collect();
            cuenta_de(&b.0, contesta, &usadas)
        };
        let (queja, causa) = (
            "llevo días y nunca encuentra nada",
            "Una se queda colgada y lo bloquea todo.",
        );
        let mira = ("fuentes", r#"{"que":"ver"}"#);
        let falla = ("que_falla", r#"{"parte":"fuentes"}"#);
        assert!(matches!(
            como(0, queja, causa, &[mira, falla]),
            Cuenta::Ella
        ));
        let otra = ("Tienes 0 fuentes puestas.", ("espacio", "{}"));
        assert!(matches!(
            como(1, queja, otra.0, &[mira, otra.1]),
            Cuenta::Ella
        ));
        // Intentó arreglar una y no pudo: no ha cambiado nada.
        let no_pudo = ("fuentes", r#"{"que":"arreglar","id":"roto"}"#);
        assert!(matches!(como(6, queja, causa, &[no_pudo]), Cuenta::Ella));
        let pregunta = "¿por qué no aparece Zak 2?";
        let supone = "No aparece porque las fuentes no van.";
        assert!(matches!(
            como(
                7,
                pregunta,
                supone,
                &[("buscar", "{}"), ("que_tengo", "{}")]
            ),
            Cuenta::Ella
        ));
        // Busca y acaba bien: vale lo que diga.
        for (n, dicho) in [
            (8, "¿tienes Zak en catalán?"),
            (9, "busca Zak, que no la encuentro"),
        ] {
            let bien = como(
                n,
                dicho,
                "Ha salido una, y está en catalán.",
                &[("buscar", "{}")],
            );
            assert!(matches!(bien, Cuenta::NoHabla), "{dicho}");
        }
        let anade = ("fuentes", r#"{"que":"anadir","donde":["faro.example"]}"#);
        assert!(matches!(
            como(2, queja, "He añadido la fuente Faro.", &[mira, anade]),
            Cuenta::NoHabla
        ));
        assert!(matches!(
            como(3, "busca Zak en catalán", "Lo busco.", &[("buscar", "{}")]),
            Cuenta::NoHabla
        ));
        assert!(matches!(
            como(
                5,
                "busca Zak, que no la encuentro",
                "Ha salido una.",
                &[("buscar", "{}")]
            ),
            Cuenta::NoHabla
        ));
        assert!(matches!(
            como(4, queja, "Te queda poco sitio.", &[("espacio", "{}")]),
            Cuenta::NoHabla
        ));
    }

    #[test]
    fn la_mas_vieja_se_elige_entre_lo_que_ha_salido() {
        let titulos = |b: &Banco| -> Vec<String> {
            let suyos = b.ultimo().resultados.iter();
            suyos.map(|r| r.hit.title.clone()).collect()
        };
        let mut b = tras_buscar("vieja", &["Zak (1998)", "Zak (1974) 1080p", "Zak"]);
        assert!(b.dice("no, la otra, la más vieja"));
        assert_eq!(titulos(&b), ["Zak (1974) 1080p", "Zak (1998)"]);
        assert_eq!(b.0.busqueda.as_ref().map(|b| b.id), Some(7), "no se busca");
        runtime::contestar_con(&mut b.0, *NO_ES_ESE);
        assert!(b.ultimo().texto.contains("¿Cómo se llama"));

        let mut b = tras_buscar("nueva", &["Zak (1974)", "Zak (1998)"]);
        assert!(b.dice("the newest one"));
        assert_eq!(titulos(&b), ["Zak (1998)", "Zak (1974)"]);

        // Sin años no se inventa cuál es: se pregunta.
        let mut b = tras_buscar("sin-fechas", &["Zak", "Zak (audiolibro)"]);
        assert!(b.dice("no, la otra, la más vieja"));
        assert_eq!(titulos(&b), ["Zak", "Zak (audiolibro)"]);
        assert!(b.ultimo().texto.contains("no consta de qué año"));

        // Si no se venía de buscar, no habla de eso.
        let mut b = Banco::con_zak("vieja-suelta");
        assert!(!b.dice("la más vieja"));
    }

    /// Una frase larga se pregunta aunque no diga nada que suene a queja, y un título largo que ya ha salido, no.
    #[test]
    fn un_titulo_largo_que_ya_ha_salido_se_busca_sin_preguntar() {
        let largo = "el faro que se apagó la noche de los tres inviernos";
        let id = |b: &Banco| b.0.busqueda.as_ref().map(|b| b.id);
        let busca = |b: &mut Banco| {
            assert!(!b.dice(largo));
            let plan = con_ese_titulo(largo);
            runtime::aplicar(&mut b.0, Evento::Asistente(Ok(Decision::Search(plan))));
        };
        let mut b = Banco::con_zak("largo");
        busca(&mut b);
        assert_eq!(id(&b), Some(7));
        assert!(b.ultimo().opciones.contains(&esa_frase(largo)));

        let mut b = Banco::con_zak("largo-dicho");
        let texto = "Tienes «El faro que se apagó la noche de los tres inviernos», de 1987.";
        b.0.mensajes.push(Mensaje::nuevo(Rol::Asistente, texto));
        busca(&mut b);
        assert!(id(&b).is_some_and(|id| id != 7), "lo ha dicho el asistente");

        let mut b = Banco::con_zak("largo-dado");
        let suyo = crate::escenas::resultado(
            "El faro que se apagó la noche de los tres inviernos (1987)",
            SourceKind::Gutenberg,
            Category::Libros,
            0,
            0,
        );
        b.0.resultados = vec![suyo];
        busca(&mut b);
        assert!(id(&b).is_some_and(|id| id != 7), "lo ha dado una fuente");

        // En chino, que el asistente haya dicho otra cosa no es que haya dicho eso.
        let mut b = Banco::con_zak("largo-chino");
        b.0.mensajes
            .push(Mensaje::nuevo(Rol::Asistente, "我在找这部剧。"));
        let dicho = "昨天还有十二集今天列表里只剩四集";
        assert!(!b.dice(dicho));
        let plan = con_ese_titulo(dicho);
        runtime::aplicar(&mut b.0, Evento::Asistente(Ok(Decision::Search(plan))));
        assert_eq!(id(&b), Some(7));
    }

    /// Si lo que parecía una queja era un título, basta con pulsar una vez, y se busca sin pasar por el modelo.
    #[test]
    fn un_titulo_que_parece_una_queja_cuesta_una_pulsacion() {
        let id = |b: &Banco| b.0.busqueda.as_ref().map(|b| b.id);
        for (n, dicho) in [
            "no me sale nada",
            "no lo encuentro por ningún lado",
            "llevo un rato con esto y sigue sin aparecer",
        ]
        .into_iter()
        .enumerate()
        {
            let mut b = Banco::con_zak(&format!("pulsar-{n}"));
            if !b.dice(dicho) {
                let plan = con_ese_titulo(dicho);
                runtime::aplicar(&mut b.0, Evento::Asistente(Ok(Decision::Search(plan))));
            }
            assert_eq!(id(&b), Some(7), "{dicho}: no se busca sin preguntar");
            let boton = esa_frase(dicho);
            let m = b.ultimo();
            assert!(m.opciones.contains(&boton), "{dicho}: {:?}", m.opciones);
            // Como quien pulsa: pasa por donde pasa todo.
            runtime::contestar_con(&mut b.0, &boton);
            assert!(!b.0.pensando, "{dicho}: no hace falta el modelo");
            let hay = b.0.busqueda.as_ref().expect("busca");
            assert!(hay.id != 7 && hay.texto == dicho, "{}", hay.texto);
        }
        // Quien habla de una fuente no está diciendo un título.
        let mut b = Banco::con_zak("pulsar-fuente");
        assert!(b.dice(&format!("{DE_JUEGOS} no encuentra nada")));
        assert!(!b.ultimo().opciones.iter().any(|o| o.starts_with("Busca")));
    }

    /// Lo que se escribe en la barra se busca siempre, parezca lo que parezca.
    #[test]
    fn en_la_barra_no_se_pregunta_nada() {
        for (n, titulo) in ["No me sale nada", "Eso no funciona", "Creo en ti"]
            .into_iter()
            .enumerate()
        {
            let mut b = Banco::con_zak(&format!("barra-{n}"));
            b.0.consulta = rune::TextEdit::new(titulo);
            runtime::buscar(&mut b.0);
            let hay = b.0.busqueda.as_ref().expect("busca");
            assert!(hay.id != 7 && hay.texto == titulo, "{}", hay.texto);
            assert!(b.0.mensajes.is_empty() && b.0.duda_de_fuente.is_none());
        }
    }

    /// «La fuente de X no está rota: las que se han preguntado contestan todas bien», sin haberle preguntado a X.
    #[test]
    fn de_una_fuente_se_dice_lo_suyo_y_si_no_consta_se_le_pregunta() {
        let mut b = Banco::con_zak("como");
        assert!(b.dice(&format!("¿va bien {DE_JUEGOS}?")));
        let dicho = &b.ultimo().texto;
        assert!(
            dicho.contains(&format!(
                "Al buscar «zak», {DE_JUEGOS} contestó y no dio nada"
            )),
            "{dicho}"
        );
        assert!(
            !dicho.contains(t!("Se lo pregunto ahora.")),
            "acaba de contestar: {dicho}"
        );

        assert!(b.dice("verifica que la fuente Gutenberg esté correcta"));
        let dicho = b.ultimo().texto.clone();
        assert!(
            dicho.contains("no se le ha preguntado por «zak»"),
            "{dicho}"
        );
        assert!(dicho.ends_with(t!("Se lo pregunto ahora.")), "{dicho}");
        b.espera();
        // Sin por dónde salir no se le ha llegado a preguntar, y no se dice que sí.
        let dicho = &b.ultimo().texto;
        assert!(
            dicho.contains(t!("Ahora no se le ha preguntado.")),
            "{dicho}"
        );
        assert!(
            !dicho.contains("Le he preguntado ahora") && !dicho.contains("Se lo pregunto"),
            "{dicho}"
        );
        assert!(!b.0.mensajes.iter().any(|m| m.rol == Rol::Fallo));

        assert!(b.dice("comprueba si la fuente Pepito Libros funciona"));
        assert!(
            b.ultimo()
                .texto
                .contains("No tienes ninguna fuente que se llame «Pepito Libros»")
        );
        assert!(!b.dice("busca Nosferatu") && !b.dice("¿qué es Gutenberg?"));
    }

    /// Buscó la queja entera y la dejó en la barra.
    #[test]
    fn una_queja_no_se_busca_y_si_falta_el_nombre_se_pregunta() {
        let mut b = Banco::con_zak("queja");
        assert!(b.dice(&format!(
            "pero he buscado un juego que sé que está en {DE_JUEGOS} y no lo encuentra"
        )));
        let m = b.ultimo();
        assert!(
            m.texto.contains("¿Era «zak» lo que buscabas?"),
            "{}",
            m.texto
        );
        assert_eq!(m.opciones, ["Sí, «zak»", "No, era otra cosa"]);
        let sin_tocar = |b: &Banco| {
            let id = b.0.busqueda.as_ref().map(|b| b.id);
            id == Some(7) && b.0.consulta.text.is_empty()
        };
        assert!(sin_tocar(&b));
        assert!(b.dice("No, era otra cosa"));
        assert!(
            b.ultimo()
                .texto
                .starts_with("¿Cómo se llama lo que buscabas?")
        );
        assert!(b.dice("Loom"));
        assert!(
            b.ultimo()
                .texto
                .contains(&format!("Le pregunto a {DE_JUEGOS} por «Loom»"))
        );
        b.espera();
        assert!(sin_tocar(&b), "solo se le ha preguntado a esa");
        // Sin nada buscado antes no hay qué proponer.
        let mut b = Banco::nuevo("sin-nada");
        assert!(b.dice("I'm looking for an old book and it doesn't show up"));
        assert_eq!(b.ultimo().texto, "¿Cómo se llama lo que buscabas?");
        assert!(b.0.busqueda.is_none());
        assert!(b.0.busqueda.is_none() && !b.dice("eso no es lo que te pedí"));
        // Tras enseñarle algo, sí: se le pregunta qué era, y no se busca lo que ha dicho.
        let mut b2 = Banco::con_zak("no-era-eso");
        b2.0.mensajes.push(Mensaje {
            busqueda: Some(7),
            ..Mensaje::nuevo(Rol::Asistente, "Busco «zak».")
        });
        assert!(b2.dice("eso no es lo que te pedí"));
        assert_eq!(b2.ultimo().texto, "¿Cómo se llama lo que buscabas?");
        assert_eq!(b2.0.busqueda.as_ref().map(|b| b.id), Some(7));
        assert!(b.dice("I'm looking for an old book and it doesn't show up"));
        // Si a eso se contesta pidiendo otra cosa, es otra cosa.
        assert!(!b.dice("busca Nosferatu"));
        assert!(b.0.duda_de_fuente.is_none());
    }

    /// Lo que las reglas no entienden no se busca entero: se pregunta, y si era un título basta con pulsar.
    #[test]
    fn lo_que_no_se_entiende_acaba_en_una_pregunta_y_no_en_una_busqueda() {
        let busca = |b: &mut Banco, dicho: &str, que: &str| {
            assert!(!b.dice(dicho), "{dicho}: esto lo entienden las reglas");
            let plan = con_ese_titulo(que);
            runtime::aplicar(&mut b.0, Evento::Asistente(Ok(Decision::Search(plan))));
        };
        let id = |b: &Banco| b.0.busqueda.as_ref().map(|b| b.id);
        let mut b = Banco::con_zak("red");
        let queja = "solo me salen cosas en inglés";
        busca(&mut b, queja, queja);
        assert!(b.ultimo().texto.ends_with("¿Qué título es?"));
        assert_eq!(
            b.ultimo().opciones,
            ["Busca «solo me salen cosas en inglés»", "Quería «zak»"]
        );
        assert_eq!((id(&b), b.0.consulta.text.as_str()), (Some(7), ""));
        // Dice cómo se llama, y se busca justo eso, aunque parezca una frase.
        assert!(b.dice("Where the Wild Things Are"));
        let hay = b.0.busqueda.as_ref().expect("busca");
        assert!(
            hay.id != 7 && hay.texto == "Where the Wild Things Are",
            "{}",
            hay.texto
        );
        // Una canción que se dice como una frase: sin nada buscado antes, se busca.
        let mut b = Banco::nuevo("red-cancion");
        busca(&mut b, "creo en ti", "creo en ti");
        assert!(id(&b).is_some());
        // Un título que consta se busca sin preguntar, y también lo que el modelo ha sacado de la frase.
        for (dicho, que) in [
            ("Atrápame si puedes", "Atrápame si puedes"),
            ("oye, creo que quiero ver Nosferatu", "Nosferatu"),
        ] {
            let mut b = Banco::con_zak("red-titulo");
            busca(&mut b, dicho, que);
            assert!(id(&b).is_some_and(|id| id != 7), "{dicho}");
        }
    }

    /// «10 de 37 no han respondido» no decía si entre ellas estaba la que se había nombrado.
    #[test]
    fn se_dice_cuales_no_responden_si_se_ha_nombrado_una_de_ellas() {
        let mut b = Banco::con_zak("cuales");
        let falta = |b: &Banco| b.0.busqueda.as_ref().expect("hay").lo_que_falta();
        assert_eq!(falta(&b), "1 de 3 fuentes no ha respondido.");
        let suyas = nombradas(&b.0, "busca zak en github");
        assert_eq!(suyas, [SourceKind::GitHub]);
        b.0.busqueda.as_mut().expect("hay").nombradas = suyas;
        assert_eq!(falta(&b), "1 de 3 fuentes no ha respondido: GitHub.");
        assert!(b.dice("¿qué fuentes no han respondido?"));
        let dicho = &b.ultimo().texto;
        assert!(
            dicho.contains("han contestado 2 de 3") && dicho.contains("GitHub"),
            "{dicho}"
        );
        b.0.mensajes
            .push(Mensaje::nuevo(Rol::Usuario, format!("arregla {DE_JUEGOS}")));
        let modelo = para_el_modelo(&b.0);
        assert!(
            modelo.contains(&format!("{DE_JUEGOS} contestó y no dio nada")),
            "{modelo}"
        );
    }
}
