//! Lo que se ha encontrado, para pulsarlo o descargarlo desde la conversación. Las tarjetas, las cuentas y las descargas las pone
//! la app, conteste quien conteste: el modelo solo entiende qué se quiere.
//!
//! «Descárgame…» descarga, sin preguntar nada, y se puede deshacer. Lo que se dice de ello sale de cómo está, y cambia cuando
//! cambia. De lo que ya se ha encontrado, «muéstramelas», «esas» o «la primera» se hacen al momento, sin otra búsqueda.

use std::sync::Arc;

use undaload_brain::acciones::es_si;
use undaload_brain::assistant::{Decision, SearchPlan};
use undaload_brain::descargar::{self as dice, DeLoHallado};
use undaload_brain::turno::Dato;
use undaload_sources::Category;
use undaload_sources::entera::{Clase, Cuerpo, Familia, Hay, Temporada};
use undaload_sources::idioma::Lengua;
use undaload_sources::publicacion::{self, Numero};

use crate::agente;
use crate::chat::Eco;
use crate::dictamen::Dictamen;
use crate::encontrar;
use crate::entera::{self, ObraEntera, tramos};
use crate::formato;
use crate::obra;
use crate::runtime;
use crate::sitio;
use crate::state::{Mensaje, Resultado, Rol, State};

/// Descarga ese, que es el que ha señalado, y lo cuenta en una respuesta nueva. Señalarlo ya es pedirlo: no se pregunta.
pub(crate) fn descargar_este(s: &mut State, r: &Resultado) {
    s.mensajes.push(Mensaje {
        eco: eco(),
        resultados: vec![r.clone()],
        ..Mensaje::nuevo(Rol::Asistente, "")
    });
    let i = s.mensajes.len() - 1;
    hacerlo(s, i, std::slice::from_ref(r));
    if s.mensajes[i].texto.is_empty() {
        s.mensajes[i].texto = t!("No ha empezado. Mira el aviso que acaba de salir.").to_owned();
    }
}

/// Lo que no había terminado y se ha quitado: con qué se vuelve a pedir.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AMedias {
    /// Lo que salió de una búsqueda.
    pub resultados: Vec<Resultado>,
    /// Lo que se añadió con su enlace.
    pub enlaces: Vec<String>,
}

impl AMedias {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.resultados.is_empty() && self.enlaces.is_empty()
    }
}

/// Lo que se puede hacer con todo lo que enseña un mensaje.
#[derive(Clone, Debug, PartialEq)]
pub enum ParaBajar {
    /// Se ha pedido descargarlo y falta su sí: vale con pulsar el botón o con escribirlo.
    Ofrece,
    /// Lo ha descargado la app: se puede deshacer. Las claves de lo que ha puesto en marcha.
    Bajadas(Vec<String>),
    /// Habla de estas descargas: se pueden abrir y enseñar en el Finder. Sus identificadores.
    Suyas(Vec<String>),
    /// Se acaban de mandar a la Papelera: se puede deshacer. Las que estaban a medias se vuelven a pedir, y siguen desde donde se
    /// pueda. Y si alguna ha ido a la Papelera.
    Borradas(AMedias, bool),
    /// Son varias, y se pregunta una vez antes de mandarlas a la Papelera.
    PideBorrar(Vec<String>),
    /// Vaciar la Papelera no tiene vuelta atrás: se pregunta. Lo que hay en ella.
    PideVaciar(Vec<i64>),
}

/// Lo que ha encontrado una de las búsquedas de una tarea, tal como se enseñaría si se hubiera pedido sola.
#[derive(Debug)]
pub struct Hallada {
    id: u64,
    /// Lo que se buscaba.
    texto: String,
    mensaje: Option<Box<Mensaje>>,
    /// No consta que sea eso: se enseña, y no se descarga sola.
    dudosa: bool,
}

/// La tarea en marcha empieza a buscar eso. Lo de la búsqueda de antes se guarda: al empezar otra se pierde.
pub(crate) fn empieza(s: &mut State, id: u64, texto: &str) {
    if let Some(t) = agente::la_de_ahora(s) {
        t.halladas.push(Hallada {
            id,
            texto: texto.to_owned(),
            mensaje: None,
            dudosa: false,
        });
        let suya = t.id;
        // Las tarjetas salen en su respuesta según llegan. Lo que ya enseña no se quita por buscar otra cosa.
        if let Some(i) = s.mensajes.iter().rposition(|m| m.agente == Some(suya))
            && !tiene_algo(&s.mensajes[i])
        {
            s.mensajes[i].busqueda = Some(id);
        }
    }
}

/// La tarea en marcha no ha enseñado nada todavía: se busca ya lo que se ha nombrado, y sale en su respuesta. Dice si hay tarea.
pub(crate) fn adelantar(s: &mut State, plan: &SearchPlan) -> bool {
    if agente::la_de_ahora(s).is_none() {
        return false;
    }
    let dicho = encontrar::lo_que_se_pidio(s);
    let pedido = encontrar::pedido(plan, &dicho);
    guardar(s);
    let filtros = crate::consultor::Filtros::de_plan(plan);
    let Some(id) = runtime::lanzar_el_plan(s, plan, filtros) else {
        return false;
    };
    empieza(s, id, &plan.query);
    encontrar::apuntar(s, Some(id), pedido);
    true
}

/// Pide varias temporadas y se iba a buscar una: con el nombre de la serie salen todas de una vez, y la app las reparte.
pub(crate) fn la_serie_entera(s: &mut State, plan: &SearchPlan) -> Option<String> {
    let peticion = agente::la_de_ahora(s)?.lo_pedido().to_owned();
    if !dice::quiere_varias_temporadas(&peticion) {
        return None;
    }
    let leida = publicacion::leer(&plan.query, false);
    matches!(leida.numero, Some(Numero::Temporadas { .. })).then(|| leida.nombre.join(" "))
}

/// Lo que ya se ha encontrado de esa temporada, si la búsqueda que hay es de la misma serie y la trae: no se vuelve a buscar.
pub(crate) fn ya_buscada(s: &mut State, plan: &SearchPlan) -> Option<Vec<Resultado>> {
    let id = s.busqueda.as_ref()?.id;
    if !agente::la_de_ahora(s)?.halladas.iter().any(|h| h.id == id) {
        return None;
    }
    let obra = s.entera.clone().filter(|o| o.sirve() && o.busqueda == id)?;
    let leida = publicacion::leer(&plan.query, false);
    let nombres = std::iter::once(&obra.orden.titulo).chain(&obra.orden.nombres);
    let suya = leida.nombre.concat();
    if suya.is_empty()
        || !nombres
            .into_iter()
            .any(|n| publicacion::nombre_llano(n).concat() == suya)
    {
        return None;
    }
    let solo = match leida.numero {
        Some(Numero::Temporadas { primera, ultima }) if primera == ultima => Some(primera),
        None => None,
        _ => return None,
    };
    let copias = entera::para_tenerlas(s, &obra, solo);
    let suyas: Vec<Resultado> = copias
        .iter()
        .filter_map(|i| obra.copias.get(*i))
        .cloned()
        .collect();
    (!suyas.is_empty()).then_some(suyas)
}

/// Guarda lo que ha dado la búsqueda que hay, si es de la tarea en marcha.
pub(crate) fn guardar(s: &mut State) {
    let Some(id) = s.busqueda.as_ref().map(|b| b.id) else {
        return;
    };
    let suya = agente::la_de_ahora(s).is_some_and(|t| t.halladas.iter().any(|h| h.id == id));
    if !suya {
        return;
    }
    // Se compone como si fuera la respuesta a esa búsqueda, y se quita: la de verdad es la de la tarea.
    let donde = s.mensajes.len();
    s.mensajes.push(Mensaje {
        busqueda: Some(id),
        ..Mensaje::nuevo(Rol::Asistente, "")
    });
    encontrar::componer(s, id);
    let dudosa = lo_que_se_llama_igual(s, donde);
    let hecho = s.mensajes.last().cloned();
    s.mensajes.truncate(donde);
    let algo = hecho.filter(tiene_algo);
    if let Some(h) =
        agente::la_de_ahora(s).and_then(|t| t.halladas.iter_mut().rfind(|h| h.id == id))
    {
        h.mensaje = algo.map(Box::new);
        h.dudosa = dudosa || h.mensaje.as_deref().is_some_and(no_esta);
    }
}

/// No está justo lo que ha pedido, y esta es la que más se le acerca: tiene su tarjeta, aparte de las demás.
pub(crate) fn la_que_mas_se_acerca(m: &Mensaje) -> Option<&Resultado> {
    match &m.veredicto.as_deref()?.dictamen {
        Dictamen::NoEsta {
            casi: Some((casi, _)),
        } => Some(casi),
        _ => None,
    }
}

/// Lo que ya se ha enseñado no se quita: si lo que se decide después es que no consta que sea eso, se dice, y sigue ahí.
pub(crate) fn no_se_quita(s: &mut State, i: usize, antes: Vec<Resultado>) {
    // La película no se queda si lo que se pidió es el libro.
    let clase = s
        .busqueda
        .as_ref()
        .and_then(|b| b.pedido.as_ref()?.senas.clase);
    // La que más se acerca ya tiene su tarjeta.
    let casi = s.mensajes[i]
        .veredicto
        .as_deref()
        .and_then(|v| match &v.dictamen {
            Dictamen::NoEsta {
                casi: Some((casi, _)),
            } => Some(casi.clave()),
            _ => None,
        });
    let mut antes = antes;
    antes.retain(|r| clase.is_none_or(|c| es_de_clase(r, c)) && casi != Some(r.clave()));
    if antes.is_empty() || !s.mensajes[i].resultados.is_empty() || lo_que_se_llama_igual(s, i) {
        return;
    }
    let m = &mut s.mensajes[i];
    let no_esta = |v: &encontrar::Veredicto| matches!(v.dictamen, Dictamen::NoEsta { .. });
    if m.veredicto.as_deref().is_some_and(no_esta) {
        m.resultados = antes;
        m.texto.push(' ');
        m.texto
            .push_str(t!("Esto es lo más parecido que ha salido."));
    }
}

/// ¿Ha llegado algo que se llame así?
pub(crate) fn hay_con_ese_nombre(s: &State, nombre: &str) -> bool {
    let dicho = encontrar::lo_que_se_pidio(s);
    s.resultados
        .iter()
        .any(|r| r.descargable() && es_la_obra(s, r, nombre, &dicho))
}

/// En qué idioma está, según su título y lo que dice quien la publica.
pub(crate) fn su_lengua(r: &Resultado) -> Lengua {
    undaload_sources::idioma::Voces::leer(&r.hit.title, r.hit.idioma).lengua()
}

/// De qué clase ha dicho la persona que es lo que pide, si lo ha dicho. Un programa puede ser de lo que sea.
pub(crate) fn la_clase_pedida(s: &State) -> Option<Category> {
    if let Some(campos) = s.busqueda.as_ref().and_then(|b| b.campos.as_ref()) {
        return campos.clase_firme();
    }
    clase_dicha(&encontrar::lo_que_se_pidio(s))
}

pub(crate) fn clase_dicha(dicho: &str) -> Option<Category> {
    // «La novela de…» puede ser parte de un título para quien lee las señas; aquí basta con que lo diga.
    const LIBROS: [&str; 9] = [
        "novela",
        "novelas",
        "novel",
        "audiolibro",
        "audiobook",
        "ebook",
        "epub",
        "comic",
        "tebeo",
    ];
    let llano = formato::llano(dicho);
    let mut palabras = llano.split(|c: char| !c.is_alphanumeric());
    let de_leer = palabras.any(|p| LIBROS.contains(&p))
        || ["小说", "电子书", "漫画"].iter().any(|p| dicho.contains(p));
    let clase = undaload_sources::senas::leer(dicho).clase;
    let clase = clase.or(de_leer.then_some(Category::Libros))?;
    [
        Category::Movies,
        Category::Tv,
        Category::Anime,
        Category::Libros,
        Category::Music,
        Category::Games,
    ]
    .contains(&clase)
    .then_some(clase)
}

/// ¿Es de esa clase? Lo que no la dice y no parece un vídeo puede ser cualquier cosa que no se ve.
pub(crate) fn es_de_clase(r: &Resultado, clase: Category) -> bool {
    let de_verse = |c: Category| matches!(c, Category::Movies | Category::Tv | Category::Anime);
    let suya = r.hit.category;
    use undaload_sources::obra::Calidad as C;
    let se_ve = |c: C| matches!(c, C::Cine | C::Dvd | C::Hd | C::FullHd | C::Uhd);
    let video = de_verse(suya) || r.ficha.calidad.is_some_and(se_ve);
    de_verse(clase) == video && (video || suya == Category::Otros || suya == clase)
}

/// «Descárgala», «bájamelo», «esa», «get it»: habla de una, y no de todas.
fn habla_de_una(dicho: &str) -> bool {
    let llano = formato::llano(dicho);
    let palabras = llano.split(|c: char| !c.is_alphanumeric());
    let una = |p: &str| {
        [
            "la", "lo", "esa", "ese", "eso", "esta", "este", "it", "that", "this",
        ]
        .contains(&p)
            || p.len() > 4
                && (p.ends_with("ala")
                    || p.ends_with("alo")
                    || p.ends_with("ela")
                    || p.ends_with("elo"))
    };
    let varias = |p: &str| {
        [
            "las", "los", "esas", "esos", "estas", "estos", "todas", "todos", "todo", "them",
            "all", "those", "these",
        ]
        .contains(&p)
            || p.ends_with("alas")
            || p.ends_with("alos")
            || p.ends_with("elas")
            || p.ends_with("elos")
    };
    let palabras: Vec<&str> = palabras.filter(|p| !p.is_empty()).collect();
    let en_chino = dicho.contains('它') && !dicho.contains("它们");
    en_chino || palabras.iter().any(|p| una(p)) && !palabras.iter().any(|p| varias(p))
}

/// ¿Es lo que ha pedido la persona? Lo dice la app con sus palabras, diga lo que diga el modelo: que se llame así, que sea de la
/// clase que ha dicho, de esa temporada y en ese idioma. Lo que ya se le había enseñado lo ha podido señalar.
pub(crate) fn es_lo_que_pide(s: &State, r: &Resultado, dicho: &str) -> bool {
    if !cumple_lo_dicho(r, dicho) {
        return false;
    }
    let nombres = dice::como_se_llaman(dicho);
    if !nombres.is_empty() {
        return nombres.iter().any(|n| es_la_obra(s, r, n, dicho));
    }
    let suyas = dice::palabras_de_lo_pedido(dicho);
    // «Una de miedo» no nombra ninguna, y un programa se elige por lo que hace.
    if suyas.is_empty() || r.proyecto.is_some() {
        return true;
    }
    let titulo = formato::llano(&r.hit.title);
    let titulo: Vec<&str> = titulo.split(|c: char| !c.is_alphanumeric()).collect();
    // «Algo de Estopa»: quien lo firma va en el título. De un vídeo, una palabra suelta no dice nada.
    let suelto = matches!(r.hit.category, Category::Music | Category::Libros);
    es_la_obra(s, r, &suyas.join(" "), dicho)
        || suelto && suyas.iter().all(|w| titulo.contains(&w.as_str()))
}

/// ¿Es de la clase, del formato, de la temporada y del idioma que ha dicho? De cómo se llama no dice nada.
pub(crate) fn cumple_lo_dicho(r: &Resultado, dicho: &str) -> bool {
    let senas = undaload_sources::senas::leer(dicho);
    if clase_dicha(dicho).is_some_and(|c| r.proyecto.is_none() && !es_de_clase(r, c)) {
        return false;
    }
    // «En EPUB» es un EPUB: lo dice su nombre, o de dónde se descarga.
    if let Some(f) = dice::formato_dicho(dicho) {
        let titulo = formato::llano(&r.hit.title);
        let lo_nombra = titulo
            .split(|c: char| !c.is_alphanumeric())
            .any(|p| p == f.formato);
        if !lo_nombra && crate::consultor::formato_de(r).as_deref() != Some(f.formato) {
            return false;
        }
    }
    if let Some(n) = senas.temporada {
        let otra = match publicacion::leer(&r.hit.title, false).numero {
            Some(Numero::Temporadas { primera, ultima }) => !(primera..=ultima).contains(&n),
            Some(Numero::Episodios { temporada, .. }) => temporada != n,
            // Una película no es la temporada de nada.
            _ => r.hit.category == Category::Movies,
        };
        if otra {
            return false;
        }
    }
    let en_chino = senas.idioma == Some("zh")
        || undaload_brain::lengua_pedida::otra(dicho).is_some_and(|c| c.contains(&"chinese"));
    if en_chino && crate::consultor::libro_en_chino(r) {
        return true;
    }
    let pedidas = crate::entera::lenguas_pedidas(dicho, None);
    let suya = su_lengua(r);
    let vale = |p: &Lengua| undaload_sources::entera::sirve_en(suya, *p);
    if suya != Lengua::NoDice && !pedidas.is_empty() && !pedidas.iter().any(vale) {
        return false;
    }
    // Otro idioma tiene que constar en el título: que no lo diga, o que no se conozca, no vale.
    if undaload_brain::lengua_pedida::otra(dicho)
        .is_some_and(|como| !undaload_brain::lengua_pedida::lo_dice(&r.hit.title, como))
    {
        return false;
    }
    // Los demás idiomas, y los dichos en chino, los dicen las señas de la frase.
    let otra = senas.idioma.is_some_and(|i| match i {
        "es" => {
            !suya.se_oye_en_espanol() && !matches!(suya, Lengua::Subtitulada | Lengua::DobleAudio)
        }
        "en" => suya.se_oye_en_espanol(),
        _ => suya != Lengua::Otra && suya != Lengua::DobleAudio,
    });
    suya == Lengua::NoDice || !otra
}

/// «S03», «S03E04».
fn es_una_temporada(t: &str) -> bool {
    let mut cifras = t.strip_prefix('S').into_iter().flat_map(|t| t.split('E'));
    let numero = |n: &str| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit());
    cifras.next().is_some_and(numero) && cifras.all(numero)
}

/// ¿Es ese resultado la obra que se llama así? Lo decide el mismo juez que da algo por encontrado: llevar todas las palabras no
/// basta. «The Pioneer Woman S30E08 One Pan» lleva «pioneer» y «one», y no es «Pioneer One».
pub(crate) fn es_la_obra(s: &State, r: &Resultado, nombre: &str, dicho: &str) -> bool {
    use undaload_sources::entera::{Nombres, Relacion};
    // «Faro Norte S03»: la temporada se mira aparte, y no es de su nombre.
    let nombre = match nombre.rsplit_once(' ') {
        Some((antes, t)) if es_una_temporada(t) => antes,
        _ => nombre,
    };
    let plan = undaload_brain::assistant::con_ese_titulo(nombre);
    let p = encontrar::pedido(&plan, dicho);
    let suyo = Nombres::nuevos([nombre, p.nombre.as_str()]);
    let es_uno = |n: &str| suyo.es_uno(&publicacion::nombre_llano(n));
    // Lo que se sabe de ella, si es de ella de quien iba la búsqueda.
    let b = s
        .busqueda
        .as_ref()
        .filter(|b| es_uno(&b.texto) || b.nombres.iter().any(|n| es_uno(n)));
    let o = s
        .entera
        .as_ref()
        .filter(|o| es_uno(&o.orden.titulo) || o.orden.nombres.iter().any(|n| es_uno(n)));
    let mut alias: Vec<String> = b.map(|b| b.nombres.clone()).unwrap_or_default();
    if let Some(o) = o {
        alias.push(o.orden.titulo.clone());
        alias.extend(o.orden.nombres.iter().cloned());
    }
    let mut autores = p.autores.clone();
    autores.extend(
        b.and_then(|b| b.pedido.as_ref())
            .into_iter()
            .flat_map(|p| p.autores.clone()),
    );
    let pedido = crate::dictamen::Pedido {
        nombre: &p.nombre,
        nombres: &alias,
        senas: &p.senas,
        filtros: &p.filtros,
        ficha: b.and_then(|b| b.ficha.as_deref()),
        autores: &autores,
        fuente: p.fuente,
        falta_alguna: false,
        sin_saber: true,
    };
    if crate::dictamen::es_la_obra(&pedido, r) {
        return true;
    }
    let leida = publicacion::leer(&r.hit.title, false);
    // De un grupo, de quien escribe o de una saga, lo que empieza por su nombre es suyo.
    let de_varias = o.is_some_and(|o| {
        matches!(
            o.orden.familia,
            Familia::Artista | Familia::Autoria | Familia::Libro | Familia::Cine
        )
    });
    // «It Ends with Us» no es de la saga de «It»: a un título sin ninguna palabra que diga algo, cualquiera empieza por él.
    let con_peso = !undaload_sources::rank::es_todo_relleno(&publicacion::nombre_llano(nombre));
    if de_varias
        && match suyo.relacion(&leida.nombre, &[]) {
            Relacion::Es => true,
            Relacion::Deriva(_) => con_peso,
            _ => false,
        }
    {
        return true;
    }
    // «Ana Ruiz - Marea Baja» es «Marea Baja Ana Ruiz»: las mismas palabras, sin que sobre ninguna.
    let palabras = undaload_sources::rank::palabras_clave;
    let (pide, tiene) = (palabras(nombre), palabras(&leida.nombre.join(" ")));
    pide.len() > 1
        && pide.iter().all(|w| tiene.contains(w))
        && tiene.iter().all(|w| pide.contains(w))
}

/// Lo que se le dice al modelo de cada resultado: si es lo que se busca. Nada, si no se busca nada con nombre.
pub(crate) fn es_lo_buscado(s: &State, r: &Resultado) -> Option<bool> {
    let p = s.busqueda.as_ref()?.pedido.clone()?;
    let dicho = encontrar::lo_que_se_pidio(s);
    Some(es_la_obra(s, r, &p.nombre, &dicho))
}

/// Lo que ha llegado y lleva ese nombre entero. Si se ha dicho de qué clase es, de esa: la película no es el libro.
pub(crate) fn con_ese_nombre(
    s: &State,
    nombre: &str,
    clase: Option<Category>,
    caben: usize,
) -> Vec<Resultado> {
    use undaload_sources::rank::palabras_clave;
    let palabras = palabras_clave(nombre);
    let lleva = |r: &&Resultado| {
        let suyas = palabras_clave(&r.hit.title);
        // Un título solo en chino no se parte en palabras: vale si está entero.
        let entero = formato::llano(nombre);
        !palabras.is_empty() && palabras.iter().all(|w| suyas.contains(w))
            || entero.chars().count() > 1 && formato::llano(&r.hit.title).contains(&entero)
    };
    // Delante lo que se llama así, y detrás lo que empieza por ese nombre. Lo que solo lo lleva dentro, como el programa que «funciona con
    // Ubuntu», no se llama así: vale si no hay otra cosa y el nombre tiene varias palabras.
    use undaload_sources::entera::{Nombres, Relacion};
    let suyo = Nombres::nuevos([nombre]);
    let se_llama = |r: &Resultado| {
        let leido = crate::entera::leido(r);
        let entero;
        let (nombre, trozos): (&[String], &[Vec<String>]) = if de_una_plataforma(r) {
            entero = publicacion::nombre_llano(&r.hit.title);
            (&entero, &[])
        } else {
            (&leido.lectura.nombre, &leido.lectura.trozos)
        };
        // «The Dave Brubeck Quartet - Time Out»: en un disco o un libro, quién lo hace va delante o detrás.
        let firmado = matches!(r.hit.category, Category::Music | Category::Libros)
            && r.hit.title.split(" - ").any(|t| {
                let parte = crate::entera::leido_solo(t, r);
                suyo.relacion(&parte, &[]) == Relacion::Es
            });
        match suyo.relacion(nombre, trozos) {
            _ if firmado => 0,
            Relacion::Es => 0,
            Relacion::Deriva(_) => 1,
            Relacion::Menciona | Relacion::Ninguna => 2,
        }
    };
    let mut suyos: Vec<(u8, &Resultado)> = s
        .resultados
        .iter()
        .filter(|r| r.descargable() && r.aviso.is_none())
        .filter(|r| crate::candado::deja_ver_el_resultado(s, r))
        .filter(|r| clase.is_none_or(|c| es_de_clase(r, c)))
        .filter(lleva)
        .map(|r| (se_llama(r), r))
        .collect();
    suyos.sort_by_key(|(n, _)| *n);
    let hay_mejor = suyos.first().is_some_and(|(n, _)| *n < 2);
    let de_paso = !hay_mejor && nombre.split_whitespace().nth(1).is_some();
    suyos
        .into_iter()
        .filter(|(n, _)| *n < 2 || de_paso)
        .take(caben)
        .map(|(_, r)| r.clone())
        .collect()
}

/// Aún faltan fuentes por contestar: lo que ya se llama así se enseña, y se sigue mirando. Dice si ha cambiado algo.
pub(crate) fn mientras_tanto(s: &mut State, id: u64) -> bool {
    const CABEN: usize = 3;
    let Some(p) = s.busqueda.as_ref().and_then(|b| b.pedido.clone()) else {
        return false;
    };
    let Some(i) = s.mensajes.iter().rposition(|m| m.busqueda == Some(id)) else {
        return false;
    };
    if tiene_algo(&s.mensajes[i]) || s.mensajes[i].agente.is_some() {
        return false;
    }
    let hay = con_ese_nombre(s, &p.nombre, p.senas.clase, usize::MAX);
    let (es, se_parecen): (Vec<Resultado>, Vec<Resultado>) = hay
        .into_iter()
        .partition(|r| es_lo_buscado(s, r) == Some(true));
    let parecidas = es.is_empty();
    let mut suyos = if parecidas { se_parecen } else { es };
    suyos.truncate(CABEN);
    if suyos.is_empty() {
        return false;
    }
    let m = &mut s.mensajes[i];
    m.resultados = suyos;
    m.parecidas = parecidas;
    m.texto = if parecidas {
        tf!(
            "Aún no ha salido «{}». Faltan fuentes por contestar, y sigo mirando.",
            p.nombre
        )
    } else {
        t!("Esto es lo que ha llegado por ahora. Faltan fuentes por contestar, y sigo mirando.")
            .to_owned()
    };
    s.mensajes.tocar(i);
    true
}

/// Enseña esas como las que se llaman igual, si la búsqueda no enseña nada.
pub(crate) fn ensenar_las_que_se_llaman_igual(
    s: &mut State,
    id: u64,
    nombre: &str,
    cuales: &[Resultado],
) {
    let suyo = s.mensajes.iter().rposition(|m| m.busqueda == Some(id));
    let Some(i) = suyo.filter(|i| !cuales.is_empty() && !tiene_algo(&s.mensajes[*i])) else {
        return;
    };
    let m = &mut s.mensajes[i];
    (m.veredicto, m.entera, m.parecidas) = (None, None, false);
    m.consulta = m.consulta.take().or(Some(nombre.to_owned()));
    m.resultados = cuales.to_vec();
    m.texto = tf!(
        "Esto se llama como «{}», pero no me consta que sea lo que pides. Elige tú.",
        nombre
    );
    s.mensajes.tocar(i);
}

/// No consta que nada sea lo pedido, y hay cosas que se llaman así: se enseñan para que elija ella, sin darlas por buenas. Dice
/// si las hay.
fn lo_que_se_llama_igual(s: &mut State, i: usize) -> bool {
    const CABEN: usize = 6;
    let nada = s.mensajes[i]
        .veredicto
        .as_deref()
        .is_some_and(|v| matches!(v.dictamen, Dictamen::NoEsta { casi: None }));
    let pedido = s.busqueda.as_ref().and_then(|b| b.pedido.clone());
    let Some(p) = pedido.filter(|_| nada) else {
        return false;
    };
    let iguales = con_ese_nombre(s, &p.nombre, p.senas.clase, CABEN);
    if iguales.is_empty() {
        return false;
    }
    // Se llama justo así, y no consta que sea eso: elige ella. Si solo se parecen, no se ha encontrado, y sigue ofreciéndose avisar.
    let alguna = iguales.iter().any(|r| es_lo_buscado(s, r) == Some(true));
    let m = &mut s.mensajes[i];
    m.consulta = m.consulta.take().or(Some(p.nombre.clone()));
    m.resultados = iguales;
    m.parecidas = !alguna;
    if alguna {
        (m.veredicto, m.entera) = (None, None);
        m.texto = tf!(
            "Esto se llama como «{}», pero no me consta que sea lo que pides. Elige tú.",
            p.nombre
        );
    } else if !m
        .texto
        .ends_with(t!("Esto es lo más parecido que ha salido."))
    {
        m.texto.push(' ');
        m.texto
            .push_str(t!("Esto es lo más parecido que ha salido."));
    }
    true
}

pub(crate) fn tiene_algo(m: &Mensaje) -> bool {
    !m.resultados.is_empty() || m.entera.as_ref().is_some_and(|o| o.sirve())
}

fn no_esta(m: &Mensaje) -> bool {
    m.veredicto
        .as_deref()
        .is_some_and(|v| matches!(v.dictamen, Dictamen::NoEsta { .. }))
}

/// ¿Se enseña por temporadas, por discos…, y no una sola?
fn entera_de(m: &Mensaje) -> Option<&Arc<ObraEntera>> {
    m.entera
        .as_ref()
        .filter(|o| m.veredicto.is_none() && o.sirve())
}

/// Lo que se descargaría para tener todo lo que enseña un mensaje, la mejor copia de cada cosa. `todo` es que se ha pedido
/// entero: la discografía, y no algo suyo.
fn lo_de(s: &State, m: &Mensaje, solo: Option<u32>, todo: bool) -> Vec<Resultado> {
    let suyos: Vec<Resultado> = match (m.veredicto.as_deref(), entera_de(m)) {
        (Some(v), _) => match &v.dictamen {
            Dictamen::Es { cual, .. } | Dictamen::Quiza { cual, .. } => vec![(**cual).clone()],
            Dictamen::Duda { .. } => Vec::new(),
            // Lo más parecido, si se pide: la primera que se ve.
            Dictamen::NoEsta { .. } => m.resultados.first().cloned().into_iter().collect(),
        },
        (None, Some(o)) => de_la_obra(s, o, solo, todo),
        // Una búsqueda sola sin decidir cuál no se descarga entera; lo que ha juntado una tarea, sí.
        (None, None) if m.busqueda.is_some() => m.resultados.first().cloned().into_iter().collect(),
        (None, None) => m.resultados.clone(),
    };
    suyos
        .into_iter()
        .filter(|r| r.descargable() && crate::candado::deja_ver_el_resultado(s, r))
        .filter(|r| s.descarga_de(r).is_none())
        .filter(|r| s.altas.get(&r.clave()).is_none_or(|a| a.fallo.is_some()))
        .collect()
}

fn de_la_obra(s: &State, o: &ObraEntera, solo: Option<u32>, todo: bool) -> Vec<Resultado> {
    let vista = s.enteras.de(o.busqueda);
    let cuales = if o.temporadas().any(|t| t.numero > 0) {
        entera::para_tenerlas(s, o, solo)
    } else {
        let clase = match o.orden.familia {
            Familia::Artista => [Clase::Discos, Clase::Canciones],
            Familia::Autoria | Familia::Libro => [Clase::Libros, Clase::Comics],
            Familia::Cine => [Clase::Peliculas, Clase::Peliculas],
            _ => return Vec::new(),
        };
        if !todo {
            return Vec::new();
        }
        let de = |clase: Clase| -> Vec<usize> {
            let bloques = o.orden.bloques.iter().filter(|b| b.clase == clase);
            bloques
                .flat_map(|b| match &b.cuerpo {
                    Cuerpo::Filas(f) => f.as_slice(),
                    Cuerpo::Temporada(_) => &[],
                })
                .filter(|f| {
                    !matches!(clase, Clase::Libros | Clase::Comics) || o.es_de_quien_se_dijo(f)
                })
                .flat_map(|f| o.lo_que_se_baja(f, &vista))
                .collect()
        };
        let suyas = de(clase[0]);
        if suyas.is_empty() {
            de(clase[1])
        } else {
            suyas
        }
    };
    cuales
        .into_iter()
        .filter_map(|i| o.copias.get(i))
        .cloned()
        .collect()
}

/// «Todas las temporadas»: las copias que hacen falta para tenerlas, si esa es una de una serie que se está enseñando.
pub(crate) fn para_tener_la_serie(s: &State, r: &Resultado) -> Vec<Resultado> {
    let suya = |m: &&Mensaje| {
        entera_de(m).is_some_and(|o| {
            o.temporadas().any(|t| t.numero > 0) && o.copias.iter().any(|x| x.clave() == r.clave())
        })
    };
    let suyo = s.mensajes.iter().rfind(suya);
    suyo.map(|m| lo_de(s, m, None, true)).unwrap_or_default()
}

/// La que se ha pedido por su número, si la búsqueda era de una sola temporada.
fn la_pedida(s: &State, m: &Mensaje) -> Option<u32> {
    let b = s.busqueda.as_ref().filter(|b| Some(b.id) == m.busqueda)?;
    b.pedido.as_ref()?.senas.temporada
}

/// Lo que se descargaría con el botón de debajo de un mensaje. Solo hay botón si junta varias cosas o si falta un sí.
#[must_use]
pub fn del_boton(s: &State, m: &Mensaje) -> Vec<Resultado> {
    let ofrece = match &m.para_bajar {
        None => false,
        Some(ParaBajar::Ofrece) => true,
        Some(_) => return Vec::new(),
    };
    let temporadas = entera_de(m).map_or(0, |o| cuantas(s, o, la_pedida(s, m)));
    // Lo que juntó una tarea, sin una búsqueda detrás.
    let juntadas = m.busqueda.is_none() && m.agente.is_some() && m.resultados.len() > 1;
    if !ofrece && temporadas < 2 && !juntadas {
        return Vec::new();
    }
    lo_de(s, m, la_pedida(s, m), ofrece)
}

/// Cuántas temporadas faltan por tener y se pueden descargar.
fn cuantas(s: &State, o: &ObraEntera, solo: Option<u32>) -> usize {
    entera::con_plan(s, o, solo).len()
}

/// Lo que pone ese botón.
#[must_use]
pub fn rotulo(s: &State, m: &Mensaje, suyos: &[Resultado]) -> String {
    let temporadas = entera_de(m).map_or(0, |o| cuantas(s, o, la_pedida(s, m)));
    match (temporadas, suyos.len()) {
        (n, _) if n > 1 => tf!("Descargar las {n} temporadas"),
        (_, 1) => t!("Descargar").to_owned(),
        (_, n) => tf!("Descargar los {n}"),
    }
}

/// Ha pulsado ese botón.
pub fn pulsado(s: &mut State, i: usize) {
    let Some(m) = s.mensajes.get(i) else { return };
    let suyos = del_boton(s, m);
    let puestas = poner(s, &suyos);
    if puestas.is_empty() {
        return;
    }
    if let Some(m) = s.mensajes.get_mut(i) {
        m.para_bajar = Some(ParaBajar::Bajadas(puestas));
    }
}

/// Las pone en marcha, y dice cuáles han empezado.
fn poner(s: &mut State, suyos: &[Resultado]) -> Vec<String> {
    match suyos {
        [] => {}
        [una] => runtime::descargar(s, una),
        varias => runtime::descargar_todas(s, varias),
    }
    s.enteras.olvidar_lo_mio();
    let empezada = |r: &&Resultado| {
        s.descarga_de(r).is_some() || s.altas.get(&r.clave()).is_some_and(|a| a.fallo.is_none())
    };
    suyos
        .iter()
        .filter(empezada)
        .map(Resultado::clave)
        .collect()
}

/// Quita lo que había puesto en marcha ese mensaje, con lo que llevara descargado, o devuelve lo que mandó a la Papelera.
pub fn deshacer(s: &mut State, i: usize) {
    quitar_lo_puesto(s, i, true);
}

/// Lo mismo, pedido con otro mensaje: lo que ya se dijo se queda como estaba, y se añade lo nuevo.
pub(crate) fn deshacer_hablando(s: &mut State, i: usize) {
    quitar_lo_puesto(s, i, false);
}

/// No era lo que quería: se quita y se dice, con cómo volver a ponerla.
pub(crate) fn quitar_por_equivocada(s: &mut State, i: usize) {
    let nombres = los_de(s, i);
    let suyas = AMedias {
        resultados: las_copias(s, i),
        ..AMedias::default()
    };
    deshacer_hablando(s, i);
    s.mensajes.push(Mensaje {
        eco: eco(),
        para_bajar: (!suyas.is_empty()).then_some(ParaBajar::Borradas(suyas, false)),
        ..Mensaje::nuevo(
            Rol::Asistente,
            tf!("He quitado {nombres}: no era lo que querías."),
        )
    });
}

/// Lo que se dijo de esas descargas ya no se pone al día: lo que les pase desde ahora lo cuenta otra orden.
pub(crate) fn dejar_como_esta(s: &mut State, ids: &[String]) {
    let suya = |s: &State, c: &String| s.bajados.get(c).is_some_and(|id| ids.contains(id));
    for i in 0..s.mensajes.len() {
        let suyo = match &s.mensajes[i].para_bajar {
            Some(ParaBajar::Bajadas(claves)) => claves.iter().any(|c| suya(s, c)),
            _ => false,
        };
        if suyo && let Some(m) = s.mensajes.get_mut(i) {
            m.sabido = None;
        }
    }
}

fn quitar_lo_puesto(s: &mut State, i: usize, reescribe: bool) {
    let Some(que) = s.mensajes.get_mut(i).and_then(|m| m.para_bajar.take()) else {
        return;
    };
    let claves = match que {
        ParaBajar::Bajadas(claves) => claves,
        ParaBajar::Borradas(a_medias, papelera) => {
            if papelera {
                crate::biblioteca::acciones::deshacer_lo_tirado(s);
                if reescribe {
                    t!("Ha vuelto a su sitio.").clone_into(&mut s.mensajes[i].texto);
                }
            }
            if !a_medias.is_empty() {
                let mut puestas = poner(s, &a_medias.resultados);
                for texto in a_medias.enlaces {
                    let Some(enlace) = crate::enlace::Enlace::leer(&texto) else {
                        continue;
                    };
                    if runtime::anadir_uno(s, crate::lote::Pedida::simple(enlace, None)) {
                        puestas.push(texto);
                    }
                }
                let m = &mut s.mensajes[i];
                m.resultados = a_medias.resultados;
                m.sabido = reescribe.then(String::new);
                m.para_bajar = Some(ParaBajar::Bajadas(puestas));
            }
            return;
        }
        otra => {
            s.mensajes[i].para_bajar = Some(otra);
            return;
        }
    };
    // Deja de decir que se descarga.
    let nombres = los_nombres(s, &s.mensajes[i], &claves);
    s.mensajes[i].sabido = None;
    if reescribe {
        s.mensajes[i].texto = if nombres.is_empty() {
            t!("Quitado de Descargas.").to_owned()
        } else {
            tf!("He quitado {} de Descargas.", juntos(&nombres))
        };
    }
    let mut ids = Vec::new();
    // Lo que iba detrás de descargarlas tampoco se hace.
    crate::encargo::parar_lo_de(s, &claves);
    for clave in claves {
        ids.extend(s.bajados.get(&clave).cloned());
        runtime::cancelar_alta(s, &clave);
    }
    runtime::quitar_varias(s, ids, true);
    s.enteras.olvidar_lo_mio();
    s.mensajes.tocar(i);
}

/// «las temporadas 1 y 3».
fn las_temporadas(cuales: &[u32]) -> String {
    let n = tramos(cuales.iter().copied());
    if cuales.len() == 1 {
        tf!("la temporada {n}")
    } else {
        tf!("las temporadas {n}")
    }
}

/// Qué hay de una serie: qué temporadas, qué capítulos faltan y en qué idioma están. Sale de lo que cubre cada copia, y no
/// de lo que diga nadie.
fn de_la_serie(s: &State, o: &ObraEntera, solo: Option<u32>) -> Option<(String, String)> {
    let vista = s.enteras.de(o.busqueda);
    let suyas: Vec<&Temporada> = o
        .temporadas()
        .filter(|t| t.numero > 0 && solo.is_none_or(|n| n == t.numero))
        .collect();
    let hay = |t: &&Temporada| !t.lenguas().is_empty();
    let estan: Vec<u32> = suyas
        .iter()
        .copied()
        .filter(hay)
        .map(|t| t.numero)
        .collect();
    let ultima = suyas.iter().map(|t| t.numero).max()?;
    if estan.is_empty() {
        return None;
    }
    // Entre la primera y la última las hay todas, aunque no salgan en ninguna copia.
    let faltan: Vec<u32> = match solo {
        Some(_) => Vec::new(),
        None => (1..=ultima).filter(|n| !estan.contains(n)).collect(),
    };
    let titulo = &o.orden.titulo;
    let cabeza = if estan.len() == 1 || !faltan.is_empty() {
        tf!("De «{titulo}» he encontrado {}.", las_temporadas(&estan))
    } else {
        tf!(
            "He encontrado las {} temporadas de «{titulo}».",
            estan.len()
        )
    };
    let mut resto: Vec<String> = Vec::new();
    let mut mas = |frase: String| resto.push(frase);
    if !faltan.is_empty() {
        mas(tf!(
            "No ha salido en ninguna fuente {}.",
            las_temporadas(&faltan)
        ));
    }
    let (mut calla, mut de_otra) = (Vec::new(), Vec::new());
    for t in suyas.iter().copied().filter(hay) {
        let Some(lengua) = o.lengua_de(t, &vista) else {
            continue;
        };
        let trae: Vec<u32> = t.por_episodio(lengua).into_keys().collect();
        match (t.hay(lengua), &t.emitidos) {
            (Some(Hay::Parte(..)), Some(todos)) => {
                let sin: Vec<u32> = todos
                    .iter()
                    .copied()
                    .filter(|n| !trae.contains(n))
                    .collect();
                mas(match sin[..] {
                    [uno] => tf!("De la temporada {} falta el episodio {uno}.", t.numero),
                    _ => tf!(
                        "De la temporada {} faltan los episodios {}.",
                        t.numero,
                        tramos(sin)
                    ),
                });
            }
            (Some(Hay::Sueltos(_)), _) if !trae.is_empty() => mas(match trae[..] {
                [uno] => tf!("De la temporada {} hay el episodio {uno}.", t.numero),
                _ => tf!(
                    "De la temporada {} hay los episodios {}.",
                    t.numero,
                    tramos(trae)
                ),
            }),
            _ => {}
        }
        // En ese idioma está a medias, y entera en otro: que lo sepa antes de descargar.
        let a_medias = matches!(t.hay(lengua), Some(Hay::Parte(..) | Hay::Sueltos(_)));
        let entera = Lengua::TODAS
            .into_iter()
            .find(|l| *l != lengua && matches!(t.hay(*l), Some(Hay::Completa | Hay::Paquete)));
        if let Some(l) = entera.filter(|_| a_medias) {
            mas(tf!("Entera está {}.", crate::vista::entera::en_ese(l)));
        }
        let vale = |p: &Lengua| undaload_sources::entera::sirve_en(lengua, *p);
        if !o.pedidas.is_empty() && !o.pedidas.iter().any(vale) {
            if lengua == Lengua::NoDice {
                calla.push(t.numero);
            } else {
                de_otra.push((t.numero, lengua));
            }
        }
    }
    if calla.len() == estan.len() && calla.len() > 1 {
        mas(t!("Ninguna dice en qué idioma está.").to_owned());
    } else if let [una] = calla[..] {
        mas(tf!("La temporada {una} no dice en qué idioma está."));
    } else if !calla.is_empty() {
        mas(tf!(
            "No dicen en qué idioma están {}.",
            las_temporadas(&calla)
        ));
    }
    for (n, lengua) in de_otra {
        mas(tf!(
            "La temporada {n} solo la he encontrado {}.",
            crate::vista::entera::en_ese(lengua)
        ));
    }
    Some((cabeza, resto.join(" ")))
}

/// Cómo se cuenta una obra entera, con lo que consta.
pub(crate) fn cuenta(s: &State, o: &ObraEntera, solo: Option<u32>) -> String {
    de_la_serie(s, o, solo)
        .map(|(cabeza, resto)| format!("{cabeza} {resto}").trim_end().to_owned())
        .unwrap_or_else(|| tf!("Esto es lo que he encontrado de «{}».", o.orden.titulo))
}

/// «One Punch Man · T1–2 · 1080p».
pub(crate) fn nombre_de(s: &State, r: &Resultado) -> String {
    let mut partes = vec![obra::de_tarjeta(s, r)];
    let como = obra::como_viene(r).join(" · ");
    // «Muy buena» ya va en su tarjeta: aquí basta con lo que la distingue.
    let como = como
        .split(" · ")
        .skip(usize::from(r.ficha.calidad.is_some()));
    partes.extend(como.filter(|p| !p.is_empty()).map(str::to_owned));
    partes.join(" · ")
}

/// Junta nombres, y de más de unos cuantos dice cuántos son.
fn juntos(nombres: &[String]) -> String {
    const SE_NOMBRAN: usize = 6;
    let mas = nombres.len().saturating_sub(SE_NOMBRAN);
    let vistos: Vec<&str> = nombres
        .iter()
        .take(SE_NOMBRAN)
        .map(String::as_str)
        .collect();
    if mas == 0 {
        formato::enumerar(&vistos)
    } else {
        tf!("{} y {mas} más", vistos.join(", "))
    }
}

/// Cómo se llama cada cosa que puso a descargar un mensaje.
fn los_nombres(s: &State, m: &Mensaje, claves: &[String]) -> Vec<String> {
    let copias = m.entera.iter().flat_map(|o| &o.copias);
    let todas: Vec<&Resultado> = m.resultados.iter().chain(copias).collect();
    let suya = |clave: &String| todas.iter().find(|r| r.clave() == *clave);
    claves
        .iter()
        .filter_map(suya)
        .map(|r| tf!("«{}»", nombre_de(s, r)))
        .collect()
}

/// Cómo está lo que puso a descargar un mensaje, dicho ahora: «Descargo…», «Ya tienes…», «No se ha podido…». Nada si ya no
/// queda nada de ello.
fn como_estan(s: &State, m: &Mensaje, claves: &[String]) -> String {
    let copias = m.entera.iter().flat_map(|o| &o.copias);
    let todas: Vec<&Resultado> = m.resultados.iter().chain(copias).collect();
    let (mut van, mut ya, mut mal, mut no_estan) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for clave in claves {
        let nombre = todas
            .iter()
            .find(|r| r.clave() == *clave)
            .map(|r| nombre_de(s, r))
            .or_else(|| s.altas.get(clave).map(|a| a.titulo.clone()))
            .or_else(|| Some(s.fila_por_id(s.bajados.get(clave)?)?.titulo()));
        let Some(nombre) = nombre.map(|n| tf!("«{n}»")) else {
            continue;
        };
        let fila = s.bajados.get(clave).and_then(|id| s.fila_por_id(id));
        match (s.altas.get(clave), fila) {
            (Some(a), _) if a.fallo.is_some() => mal.push(nombre),
            (Some(_), _) => van.push(nombre),
            (None, Some(f)) if f.terminada() => match crate::descarga::situacion(s, &f) {
                crate::descarga::Situacion::ConMalware => mal.push(nombre),
                crate::descarga::Situacion::SinArchivo(_) => no_estan.push(nombre),
                _ => ya.push(nombre),
            },
            (None, Some(f)) if f.estado == undaload_engines::EstadoDescarga::Error => {
                mal.push(nombre)
            }
            (None, Some(_)) => van.push(nombre),
            // Recién pedida, aún no se ve en la lista.
            (None, None)
                if s.bajados
                    .get(clave)
                    .is_some_and(|id| s.recien_pedidas.contains(id)) =>
            {
                van.push(nombre);
            }
            (None, None) => no_estan.push(nombre),
        }
    }
    let mut frases = Vec::new();
    if !van.is_empty() {
        frases.push(tf!("Descargo {}.", juntos(&van)));
    }
    if !ya.is_empty() {
        frases.push(tf!("Ya tienes {}.", juntos(&ya)));
    }
    if !mal.is_empty() {
        frases.push(tf!(
            "No se ha podido con {}: el motivo está en Descargas.",
            juntos(&mal)
        ));
    }
    if !no_estan.is_empty() {
        frases.push(tf!("Ya no está en Descargas {}.", juntos(&no_estan)));
    }
    frases.join(" ")
}

/// Las copias que puso a descargar ese mensaje. Si solo habla de ellas, están en el que las enseñó.
pub(crate) fn las_copias(s: &State, i: usize) -> Vec<Resultado> {
    let Some(ParaBajar::Bajadas(claves)) = &s.mensajes[i].para_bajar else {
        return Vec::new();
    };
    let suya = |c: &String| {
        s.mensajes[..=i].iter().rev().find_map(|m| {
            let copias = m.entera.iter().flat_map(|o| &o.copias);
            m.resultados
                .iter()
                .chain(copias)
                .find(|r| r.clave() == *c)
                .cloned()
        })
    };
    claves.iter().filter_map(suya).collect()
}

/// Los nombres de lo que puso a descargar ese mensaje, juntos.
pub(crate) fn los_de(s: &State, i: usize) -> String {
    let m = &s.mensajes[i];
    let Some(ParaBajar::Bajadas(claves)) = &m.para_bajar else {
        return String::new();
    };
    juntos(&los_nombres(s, m, claves))
}

/// Cómo está ahora lo que puso a descargar ese mensaje.
pub(crate) fn como_esta(s: &State, i: usize) -> String {
    let m = &s.mensajes[i];
    let Some(ParaBajar::Bajadas(claves)) = &m.para_bajar else {
        return String::new();
    };
    como_estan(s, m, claves)
}

/// Cómo va lo que hay que hacer con algo, además de descargarlo: «se instalará solo» no se queda escrito si no se ha instalado.
fn de_un_encargo(e: &crate::encargo::Encargo) -> String {
    use crate::encargo::Estado;
    let nombre = e
        .pasos
        .first()
        .map(|p| crate::formato::titulo(&p.nombre))
        .unwrap_or_default();
    match e.estado {
        Estado::EnMarcha if e.pregunta() => tf!("«{nombre}» espera a que lo pulses en su cuadro."),
        Estado::Propuesto => tf!("«{nombre}» espera tu sí."),
        Estado::EnMarcha => tf!("Voy con «{nombre}»."),
        Estado::Hecho => tf!("Listo: «{nombre}»."),
        Estado::Parado | Estado::Descartado => tf!("«{nombre}» se ha quedado sin hacer."),
        Estado::Fallido => {
            let nota = e
                .pasos
                .iter()
                .map(|p| p.nota.as_str())
                .rfind(|n| !n.is_empty());
            match nota {
                Some(por) => tf!("No se ha podido con «{nombre}». {por}"),
                None => tf!("No se ha podido con «{nombre}»."),
            }
        }
    }
}

/// Una tarea que ha dejado algo haciéndose y no ha hecho más: cómo va lo dice la app, y cambia con ello. Dice si es de esas.
pub(crate) fn lo_que_queda_haciendo(s: &mut State, i: usize) -> bool {
    let m = &s.mensajes[i];
    let suyos: Vec<String> = agente::sus_encargos(s, m)
        .filter(|e| e.pasos.len() > 2)
        .map(de_un_encargo)
        .collect();
    if suyos.is_empty() || m.para_bajar.is_some() {
        return false;
    }
    let m = &mut s.mensajes[i];
    // Lo suyo tiene ya su cuadro, con sus pasos: aquí queda cuál es.
    (m.busqueda, m.entera, m.veredicto) = (None, None, None);
    m.resultados.truncate(1);
    m.texto = suyos.join(" ");
    m.sabido = Some(String::new());
    m.eco = eco();
    true
}

fn sigue_ahi(s: &State, clave: &str) -> bool {
    let id = s.bajados.get(clave);
    s.altas.contains_key(clave)
        || id.is_some_and(|id| s.recien_pedidas.contains(id) || s.fila_por_id(id).is_some())
}

/// Lo que se dijo de lo descargado cambia cuando cambia: no se queda escrito «descargo» de algo que ha fallado. Dice si ha
/// cambiado algo.
pub(crate) fn al_dia(s: &mut State) -> bool {
    /// Más arriba ya no se está leyendo.
    const CERCA: usize = 40;
    let desde = s.mensajes.len().saturating_sub(CERCA);
    let mut cambian = Vec::new();
    for i in desde..s.mensajes.len() {
        let m = &s.mensajes[i];
        let Some(sabido) = &m.sabido else {
            continue;
        };
        let como = match &m.para_bajar {
            // Que ya no esté lo cuenta quien la ha quitado: lo que se dijo se queda.
            Some(ParaBajar::Bajadas(claves)) if !claves.iter().all(|c| sigue_ahi(s, c)) => continue,
            Some(ParaBajar::Bajadas(claves)) => como_estan(s, m, claves),
            _ => {
                let propio = s
                    .encargos
                    .iter()
                    .filter(|e| m.agente.is_none() && Some(e.id) == m.encargo);
                let suyos = agente::sus_encargos(s, m).chain(propio);
                // Mientras espera el sí, la pregunta sigue puesta.
                let suyos = suyos.filter(|e| {
                    m.agente.is_some() || e.estado != crate::encargo::Estado::Propuesto
                });
                suyos.map(de_un_encargo).collect::<Vec<_>>().join(" ")
            }
        };
        let texto = format!("{como} {sabido}");
        let texto = texto.trim();
        if texto != m.texto && !texto.is_empty() {
            cambian.push((i, texto.to_owned()));
        }
    }
    for (i, texto) in &cambian {
        s.mensajes[*i].texto.clone_from(texto);
    }
    !cambian.is_empty()
}

/// Lo que se ha puesto a descargar, por su nombre.
fn descargo(s: &State, suyos: &[&Resultado]) -> String {
    let nombres: Vec<String> = suyos.iter().map(|r| tf!("«{}»", nombre_de(s, r))).collect();
    tf!("Descargo {}.", juntos(&nombres))
}

/// Las descarga y lo cuenta en un mensaje nuevo.
/// Desde aquí se dice cuánto ocupa lo que se descarga.
const MUCHO: u64 = 20_000_000_000;

pub(crate) fn descargar_aparte(s: &mut State, suyas: &[Resultado]) {
    s.pensando = false;
    s.mensajes.push(Mensaje {
        eco: eco(),
        resultados: suyas.to_vec(),
        ..Mensaje::nuevo(Rol::Asistente, "")
    });
    let nuevo = s.mensajes.len() - 1;
    hacerlo(s, nuevo, suyas);
    // Lo que ocupa mucho se dice: con «Deshacer» al lado, se está a tiempo.
    let ocupan: u64 = suyas.iter().filter_map(|r| r.hit.size).sum();
    if s.un_camino && ocupan > MUCHO && s.mensajes[nuevo].para_bajar.is_some() {
        let dice = tf!("En total, {}.", formato::tamano(ocupan));
        s.mensajes[nuevo].texto = format!("{} {dice}", s.mensajes[nuevo].texto);
    }
    // Si no ha empezado ninguna, el porqué ya está a la vista: lo dice su cuadro o su aviso.
    if s.mensajes[nuevo].texto.is_empty() {
        s.mensajes[nuevo].texto =
            t!("No ha empezado. Mira el aviso que acaba de salir.").to_owned();
    }
}

/// Descarga lo de ese mensaje y lo cuenta en él, con lo que había que saber detrás.
fn hacerlo(s: &mut State, i: usize, suyos: &[Resultado]) {
    let ocupan: u64 = suyos.iter().filter_map(|r| r.hit.size).sum();
    let sabido = s
        .mensajes
        .get(i)
        .and_then(|m| Some((entera_de(m)?.clone(), la_pedida(s, m))))
        .and_then(|(o, solo)| {
            let (cabeza, resto) = de_la_serie(s, &o, solo)?;
            // Si pidió esa, ya se dice cuál se descarga.
            Some(match solo {
                Some(_) => resto,
                None => format!("{cabeza} {resto}"),
            })
        })
        // De una sola, ya se dice cuál es; lo que no consta de ella se sigue diciendo.
        .or_else(|| {
            let m = s.mensajes.get(i)?;
            // Si es lo que pidió, sobra decir que no consta. Lo que se echa en falta de la que más se acerca, se sigue diciendo.
            let casi = |v: &encontrar::Veredicto| !matches!(v.dictamen, Dictamen::Es { .. });
            m.veredicto
                .as_deref()
                .is_some_and(casi)
                .then(|| m.texto.clone())
        })
        .unwrap_or_default();
    let (texto, para_bajar) = if let Some(libre) = sitio::no_cabe(s, Some(ocupan), None) {
        (format!("{} {sabido}", sitio::frase(ocupan, libre)), None)
    } else {
        let puestas = poner(s, suyos);
        let van: Vec<&Resultado> = suyos
            .iter()
            .filter(|r| puestas.contains(&r.clave()))
            .collect();
        if van.is_empty() {
            return;
        }
        (
            format!("{} {sabido}", descargo(s, &van)),
            Some(ParaBajar::Bajadas(puestas)),
        )
    };
    if let Some(m) = s.mensajes.get_mut(i) {
        m.texto = texto.trim_end().to_owned();
        m.sabido = para_bajar.is_some().then_some(sabido);
        m.para_bajar = para_bajar;
    }
}

/// Se ha pedido descargarlo, y ya se sabe qué hay: se hace, y se puede deshacer. Solo se ofrece si de algo no consta que sea eso.
fn lo_pedido(s: &mut State, i: usize, consta: bool, dicho: &str) {
    let Some(m) = s.mensajes.get(i) else { return };
    let suyos = lo_de(s, m, la_pedida(s, m), dice::pide_todo(dicho));
    // Lo que no es lo que ha pedido se queda enseñado, con su botón.
    if suyos.is_empty() || !suyos.iter().all(|r| es_lo_que_pide(s, r, dicho)) {
        return;
    }
    if consta {
        return hacerlo(s, i, &suyos);
    }
    if let Some(m) = s.mensajes.get_mut(i) {
        m.texto.push(' ');
        m.texto.push_str(if suyos.len() == 1 {
            t!("¿La descargo?")
        } else {
            t!("¿Lo descargo todo?")
        });
        m.para_bajar = Some(ParaBajar::Ofrece);
    }
}

/// Dos cosas que se llaman igual, y una gana de calle: quien pide descargar quiere esa. Se dice, y la otra queda a una pulsación.
/// Dice si era así.
fn la_que_gana(s: &mut State, i: usize) -> bool {
    /// Cuánta más gente la comparte que a la mejor de las demás.
    const DE_CALLE: u64 = 3;
    let duda = s.mensajes[i]
        .veredicto
        .as_deref()
        .is_some_and(|v| matches!(v.dictamen, Dictamen::Duda { .. }));
    if !duda {
        return false;
    }
    let clase = |r: &Resultado| {
        use undaload_sources::Category as C;
        match r.hit.category {
            C::Movies | C::Tv | C::Anime => C::Movies,
            otra => otra,
        }
    };
    let gente = |r: &Resultado| r.hit.seeders.unwrap_or(0);
    let hay: Vec<Resultado> = s
        .resultados
        .iter()
        .filter(|r| r.descargable() && r.aviso.is_none())
        .filter(|r| crate::candado::deja_ver_el_resultado(s, r))
        .cloned()
        .collect();
    let Some(mejor) = s
        .mejores()
        .into_iter()
        .find(|r| hay.contains(r) && es_lo_que_pide(s, r, &encontrar::lo_que_se_pidio(s)))
    else {
        return false;
    };
    let otra = hay
        .iter()
        .filter(|r| clase(r) != clase(&mejor))
        .map(gente)
        .max();
    if otra.is_some_and(|n| gente(&mejor) < DE_CALLE * n.max(1)) {
        return false;
    }
    let m = &mut s.mensajes[i];
    (m.veredicto, m.entera) = (None, None);
    m.resultados = vec![mejor.clone()];
    m.texto = t!("Si querías otra cosa con ese nombre, elígela aquí.").to_owned();
    hacerlo(s, i, &[mejor]);
    true
}

/// ¿Ya se ha puesto a descargar lo de esa búsqueda, desde su mensaje? Lo que siga llegando no cambia sus tarjetas.
pub(crate) fn ya_descargada(s: &State, id: u64) -> bool {
    let suyo = s.mensajes.iter().rfind(|m| m.busqueda == Some(id));
    suyo.is_some_and(|m| {
        matches!(
            m.para_bajar,
            Some(ParaBajar::Bajadas(_) | ParaBajar::Borradas(..))
        )
    })
}

/// Lo que ha llegado cuando ya se había dicho que no estaba. Se dice en un mensaje nuevo y, si era para descargarla, se descarga. Dice
/// si ha salido.
pub(crate) fn sale_tarde(s: &mut State) -> bool {
    let Some(b) = s.busqueda.as_ref() else {
        return false;
    };
    let (id, quiere) = (b.id, b.la_queria);
    if !matches!(b.dictamen, Some(Dictamen::NoEsta { .. })) {
        return false;
    }
    let Some(i) = s.mensajes.iter().rposition(|m| m.busqueda == Some(id)) else {
        return false;
    };
    if !(s.mensajes[i].parecidas || no_esta(&s.mensajes[i])) {
        return false;
    }
    let dicho = encontrar::lo_que_se_pidio(s);
    let campos = b.campos.clone();
    let suya = |r: &&Resultado| {
        r.descargable()
            && match &campos {
                Some(p) => encontrar::es_la_que_se_busca(s, r) && crate::unico::cumple(r, p),
                None => es_lo_buscado(s, r) == Some(true) && es_lo_que_pide(s, r, &dicho),
            }
    };
    let Some(buena) = s.resultados.iter().find(suya).cloned() else {
        return false;
    };
    let nombre = nombre_de(s, &buena);
    // Desde aquí se habla de ella: el de antes se queda como estaba.
    s.mensajes[i].busqueda = None;
    if let Some(b) = &mut s.busqueda {
        b.la_queria = false;
    }
    let texto = tf!("Ha salido «{nombre}».");
    s.mensajes.push(Mensaje {
        eco: eco(),
        resultados: vec![buena.clone()],
        ..Mensaje::nuevo(Rol::Asistente, texto)
    });
    let nuevo = s.mensajes.len() - 1;
    if quiere {
        hacerlo(s, nuevo, &[buena]);
    }
    true
}

/// La búsqueda que lanzó la app ya está decidida: si se pidió descargar, se descarga, y si no consta cuál es, se enseña lo que se
/// llama igual.
pub(crate) fn al_concluir(s: &mut State, id: u64) {
    if ya_descargada(s, id) {
        return;
    }
    let quiere = s
        .busqueda
        .as_mut()
        .filter(|b| b.id == id)
        .is_some_and(|b| std::mem::take(&mut b.se_descarga));
    let Some(i) = s.mensajes.iter().rposition(|m| m.busqueda == Some(id)) else {
        return;
    };
    if quiere && la_que_gana(s, i) {
        return;
    }
    // «No he encontrado» no se dice con cosas que se llaman así delante: se enseñan.
    if lo_que_se_llama_igual(s, i) || !quiere || no_esta(&s.mensajes[i]) {
        return;
    }
    let dicho = encontrar::lo_que_se_pidio(s);
    // De una serie, un grupo o alguien que escribe aún no se ha contado nada.
    if let Some(o) = entera_de(&s.mensajes[i]).cloned() {
        let solo = la_pedida(s, &s.mensajes[i]);
        s.mensajes[i].texto = cuenta(s, &o, solo);
    }
    lo_pedido(s, i, true, &dicho);
}

/// De qué mensaje habla quien dice «esas»: de lo último que se encontró, si no se ha hablado de otra cosa ni se le ha preguntado
/// nada. Lo que ya se descargó de ello no lo tapa.
fn de_cual_habla(s: &State, i: usize) -> Option<usize> {
    let suyos = (0..i)
        .rev()
        .filter(|n| s.mensajes[*n].rol == Rol::Asistente);
    let (mut lo_bajado, mut otras) = (None, 0);
    for n in suyos {
        let m = &s.mensajes[n];
        let de_aqui = m.eco == eco();
        let ya = m.busqueda.is_none()
            && m.entera.is_none()
            && matches!(m.para_bajar, Some(ParaBajar::Bajadas(_)));
        if tiene_algo(m) && !(de_aqui && ya) {
            return Some(n);
        }
        if tiene_algo(m) {
            lo_bajado = lo_bajado.or(Some(n));
        } else if !de_aqui {
            otras += 1;
            if otras > 1 || !m.opciones.is_empty() || m.texto.trim_end().ends_with(['?', '？']) {
                break;
            }
        }
    }
    lo_bajado
}

/// Lo que se está viendo de lo último encontrado, si es una sola cosa o hay una delante.
pub(crate) fn lo_que_se_ve(s: &State, i: usize) -> Option<Resultado> {
    let m = &s.mensajes[de_cual_habla(s, i)?];
    m.resultados.first().cloned()
}

/// Todo lo que se está enseñando de lo último encontrado, en su orden.
pub(crate) fn lo_que_se_ensena(s: &State, i: usize) -> Option<Vec<Resultado>> {
    let m = &s.mensajes[de_cual_habla(s, i)?];
    let vistos = match (m.veredicto.as_deref(), entera_de(m)) {
        (None, Some(o)) => o.a_la_vista(&s.enteras.de(o.busqueda)),
        _ => m.resultados.clone(),
    };
    (!vistos.is_empty()).then_some(vistos)
}

/// Lo que consta de uno de los que se ven: lo que se pregunta o, si solo se comenta, cómo es.
pub(crate) fn lo_que_consta(
    s: &State,
    r: &Resultado,
    vistos: &[Resultado],
    datos: &[Dato],
) -> String {
    let nombre = obra::de_tarjeta(s, r);
    let en = |i: &str| match i {
        "en" => t!("en inglés"),
        _ => t!("en español"),
    };
    let lengua = su_lengua(r);
    let mut frases = Vec::new();
    for dato in datos {
        frases.push(match dato {
            Dato::Año => match r
                .ficha
                .año
                .or_else(|| publicacion::leer(&r.hit.title, false).año.map(i64::from))
            {
                Some(a) => tf!("«{nombre}» es de {a}."),
                None => tf!("No consta de qué año es «{nombre}»."),
            },
            Dato::Idioma(_) if lengua == Lengua::NoDice => {
                tf!("«{nombre}» no dice en qué idioma está.")
            }
            Dato::Idioma(Some(i)) => {
                let como = crate::consultor::Filtros {
                    idioma: Some((*i).to_owned()),
                    ..Default::default()
                };
                if como.cumple(r) {
                    tf!("Sí, «{nombre}» está {}.", en(i))
                } else {
                    tf!(
                        "«{nombre}» no está {}: está {}.",
                        en(i),
                        crate::vista::entera::en_ese(lengua)
                    )
                }
            }
            Dato::Idioma(None) => tf!("«{nombre}» está {}.", crate::vista::entera::en_ese(lengua)),
            Dato::Calidad(Some(n)) => {
                let como = crate::consultor::Filtros {
                    resolucion: Some(*n),
                    ..Default::default()
                };
                let suya = |x: &&Resultado| como.cumple(x);
                // La que se ve, o otra copia de la misma que haya llegado.
                let hay = vistos
                    .iter()
                    .chain(&s.resultados)
                    .filter(|x| la_misma(x, r))
                    .any(|x| suya(&x));
                if hay {
                    tf!(
                        "Sí, de «{nombre}» hay una copia en {n}p. Si la quieres, dime «la de {n}p»."
                    )
                } else {
                    tf!("De «{nombre}» no ha salido ninguna copia en {n}p.")
                }
            }
            Dato::Calidad(None) => match obra::como_viene(r).join(" · ") {
                como if como.is_empty() => tf!("«{nombre}» no dice qué calidad tiene."),
                como => tf!("«{nombre}»: {como}."),
            },
            Dato::Perder => continue,
        });
    }
    if frases.is_empty() {
        let mut partes: Vec<String> = obra::como_viene(r)
            .into_iter()
            .filter(|p| !p.is_empty())
            .collect();
        partes.extend(r.hit.size.filter(|b| *b > 0).map(formato::tamano));
        frases.push(if partes.is_empty() {
            tf!("«{nombre}» está aquí por si la quieres.")
        } else {
            tf!(
                "«{nombre}»: {}. Está aquí por si la quieres.",
                partes.join(" · ")
            )
        });
    }
    frases.join(" ")
}

/// «The Köln Concert»: FLAC · 1,8 GB.
pub(crate) fn como_es_esa(s: &State, r: &Resultado) -> String {
    let nombre = obra::de_tarjeta(s, r);
    let mut partes: Vec<String> = obra::como_viene(r);
    partes.retain(|p| !p.is_empty());
    partes.extend(r.hit.size.filter(|b| *b > 0).map(formato::tamano));
    if partes.is_empty() {
        tf!("«{nombre}».")
    } else {
        tf!("«{nombre}»: {}.", partes.join(" · "))
    }
}

/// No pide buscar nada, se está hablando de algo y no ha nombrado lo que se iba a buscar: es de eso, y no otra búsqueda.
pub(crate) fn pregunta_por_lo_que_ve(s: &State, busca: &str) -> bool {
    let Some(i) = s.mensajes.iter().rposition(|m| m.rol == Rol::Usuario) else {
        return false;
    };
    let dicho = &s.mensajes[i].texto;
    let suyas = undaload_sources::rank::palabras_clave(dicho);
    let nombra = undaload_sources::rank::palabras_clave(busca)
        .iter()
        .any(|p| suyas.contains(p));
    let nombra = nombra || formato::llano(dicho).contains(&formato::llano(busca));
    let no_lo_pide =
        !dice::pide_buscar(dicho) || undaload_brain::piezas_de_frase::no_encarga_nada(dicho);
    !nombra && no_lo_pide && crate::turno::se_habla_de_algo(s, i)
}

/// ¿Señala o pide algo de lo que ya se encontró? `i` es donde iría el mensaje.
pub(crate) fn es_de_lo_hallado(s: &State, i: usize, dicho: &str) -> bool {
    de_cual_habla(s, i).is_some_and(|j| {
        let m = &s.mensajes[j];
        dice::de_lo_hallado(dicho, &como_se_llama(s, m)).is_some()
            || m.para_bajar == Some(ParaBajar::Ofrece) && es_si(dicho)
    })
}

/// Cómo se llama lo que enseña un mensaje, en todos los nombres con los que se la conoce.
fn como_se_llama(s: &State, m: &Mensaje) -> Vec<String> {
    let mut titulos: Vec<String> = m.consulta.iter().cloned().collect();
    if let Some(o) = &m.entera {
        titulos.push(o.orden.titulo.clone());
        titulos.extend(o.orden.nombres.iter().cloned());
    }
    if let Some(b) = s.busqueda.as_ref().filter(|b| Some(b.id) == m.busqueda) {
        titulos.push(b.texto.clone());
    }
    titulos
}

/// «Muéstramelas», «esas», «la primera», y el sí a lo que se acaba de ofrecer: se hace con lo que ya se encontró. Dice si lo ha
/// atendido.
pub(crate) fn atender(s: &mut State, i: usize) -> bool {
    let dicho = s.mensajes[i].texto.clone();
    let Some(j) = de_cual_habla(s, i) else {
        return un_si_a_nada(s, i, &dicho);
    };
    let m = &s.mensajes[j];
    let titulos = como_se_llama(s, m);
    // Lo que contesta la app por el camino no tapa lo que se puede deshacer.
    let ultima = (0..i)
        .rev()
        .filter(|n| s.mensajes[*n].rol == Rol::Asistente)
        .find(|n| s.mensajes[*n].para_bajar.is_some() || s.mensajes[*n].eco != eco())
        .unwrap_or(j);
    // «Mejor quítala», con ella ya en la Papelera, no es pedir que vuelva.
    let lo_deshace = match s.mensajes[ultima].para_bajar {
        Some(ParaBajar::Bajadas(_)) => dice::pide_deshacerlo(&dicho),
        Some(ParaBajar::Borradas(..)) => dice::pide_que_vuelva(&dicho),
        _ => false,
    };
    if lo_deshace {
        let vuelve = matches!(s.mensajes[ultima].para_bajar, Some(ParaBajar::Borradas(..)));
        let suyas = AMedias {
            resultados: las_copias(s, ultima),
            ..AMedias::default()
        };
        deshacer_hablando(s, ultima);
        s.pensando = false;
        let hecho = if vuelve {
            t!("Hecho: vuelve a estar como antes.")
        } else {
            t!("Vale, lo he quitado de Descargas.")
        };
        s.mensajes.push(Mensaje {
            eco: eco(),
            // Se puede arrepentir: con «Deshacer» o diciéndolo.
            para_bajar: (!vuelve && !suyas.is_empty()).then_some(ParaBajar::Borradas(suyas, false)),
            ..Mensaje::nuevo(Rol::Asistente, hecho)
        });
        return true;
    }
    let m = &s.mensajes[j];
    // «Con un sí lo hago todo seguido»: «esas» y «la primera» también lo son.
    if let Some(id) = m.encargo {
        let espera = s
            .encargos
            .iter()
            .any(|e| e.id == id && e.estado == crate::encargo::Estado::Propuesto);
        let quiere = matches!(
            dice::de_lo_hallado(&dicho, &titulos),
            Some(DeLoHallado::Todo | DeLoHallado::Una(0))
        );
        if !espera || !quiere {
            return false;
        }
        let suyos = m.resultados.clone();
        crate::encargo::aceptar(s, id);
        s.pensando = false;
        s.mensajes.push(Mensaje {
            eco: eco(),
            para_bajar: Some(ParaBajar::Bajadas(
                suyos.iter().map(Resultado::clave).collect(),
            )),
            resultados: suyos,
            ..Mensaje::nuevo(Rol::Asistente, t!("Me pongo con ello."))
        });
        return true;
    }
    let ofrecia = ultima == j && m.para_bajar == Some(ParaBajar::Ofrece);
    // Con títulos aconsejados o una propuesta delante, se le contesta a eso.
    let para_elegir = m.consejo.as_ref().is_some_and(|c| c.pensados.is_empty());
    if para_elegir || m.propuesta.is_some() {
        return false;
    }
    let que = match dice::de_lo_hallado(&dicho, &titulos) {
        Some(que) => que,
        None if ofrecia && es_si(&dicho) => DeLoHallado::Todo,
        None => return false,
    };
    if que == DeLoHallado::Ensenar {
        s.pensando = false;
        ensenar(s, j);
        return true;
    }
    // «La primera temporada», «en español»: elige o corrige, y no ha pedido descargar nada. Lo entiende el modelo, que ve la lista.
    let lo_pide =
        dice::pide_descargar(&dicho) || dice::manda_descargar(&dicho) || ofrecia && es_si(&dicho);
    // Y de lo que solo se parece, tampoco se elige nada por ella. «En español», «la de 1080»: lo mira el juez de los campos, que sabe lo que
    // no consta.
    let solo_se_parece = m.parecidas || no_esta(m);
    let pone_condiciones = matches!(
        que,
        DeLoHallado::Como {
            idioma: Some(_),
            ..
        }
    );
    if s.un_camino && (!lo_pide || solo_se_parece || pone_condiciones) {
        return false;
    }
    let m = &s.mensajes[j];
    let vistos: Vec<Resultado> = match (m.veredicto.as_deref(), entera_de(m)) {
        (None, Some(o)) => o.a_la_vista(&s.enteras.de(o.busqueda)),
        _ => m.resultados.clone(),
    };
    let por_temporadas: Vec<u32> = entera_de(m).map_or_else(Vec::new, |o| {
        let suyas = o.temporadas().filter(|t| t.numero > 0);
        suyas.map(|t| t.numero).collect()
    });
    let la_temporada = |s: &State, n: u32| lo_de(s, &s.mensajes[j], Some(n), true);
    let elegidos = match que {
        DeLoHallado::Ensenar | DeLoHallado::Todo => {
            lo_de(s, &s.mensajes[j], la_pedida(s, &s.mensajes[j]), true)
        }
        DeLoHallado::Temporada(n) => la_temporada(s, n),
        DeLoHallado::Una(n) if !por_temporadas.is_empty() => por_temporadas
            .get(n)
            .map_or_else(Vec::new, |t| la_temporada(s, *t)),
        DeLoHallado::Ultima if !por_temporadas.is_empty() => por_temporadas
            .last()
            .map_or_else(Vec::new, |t| la_temporada(s, *t)),
        DeLoHallado::Como { lineas, idioma } => {
            let como = crate::consultor::Filtros {
                resolucion: lineas,
                idioma: idioma.map(str::to_owned),
                ..Default::default()
            };
            let suyas = la_que_es_asi(s, j, &vistos, &como);
            if suyas.len() > 1 {
                s.pensando = false;
                s.mensajes.push(Mensaje {
                    eco: eco(),
                    resultados: suyas,
                    ..Mensaje::nuevo(
                        Rol::Asistente,
                        t!("Hay más de una que encaja, y no son la misma. Elige la que quieras."),
                    )
                });
                return true;
            }
            suyas
        }
        DeLoHallado::Una(n) => vistos.get(n).cloned().into_iter().collect(),
        DeLoHallado::Ultima => vistos.last().cloned().into_iter().collect(),
    };
    let elegidos: Vec<Resultado> = elegidos
        .into_iter()
        .filter(|r| r.descargable() && s.descarga_de(r).is_none())
        .collect();
    // «Descárgala» es una: con varias delante, cuál es lo dice lo que se ha hablado antes.
    let de_una_temporada = la_pedida(s, &s.mensajes[j]).is_some();
    let m = &s.mensajes[j];
    let decidida = m
        .veredicto
        .as_deref()
        .is_some_and(|v| matches!(v.dictamen, Dictamen::Es { .. } | Dictamen::Quiza { .. }));
    if s.un_camino
        && que == DeLoHallado::Todo
        && (elegidos.len() > 1 || !decidida && m.resultados.len() > 1)
        && !de_una_temporada
        && !dice::pide_todo(&dicho)
        && habla_de_una(&dicho)
    {
        return false;
    }
    // «Los dos», con uno solo delante, o algo que no es de lo que se pidió: lo mira el modelo, y se dice qué no se descarga.
    let faltan = || crate::unico::cuantas_dice(&dicho).is_some_and(|n| n > elegidos.len());
    let de_mas = elegidos.len() > 1
        && !ofrecia
        && !de_una_temporada
        && crate::unico::cuantas_pide(&dicho) == crate::unico::Cuantas::Una;
    if s.un_camino
        && !elegidos.is_empty()
        && (de_mas || faltan() || !crate::unico::son_lo_pedido(s, &s.mensajes[j], &elegidos))
    {
        return false;
    }
    // «El segundo me vale», con una sola delante, o una que no es como la pide: puede que hable de otra lista o que haya que buscarla. Lo
    // entiende el modelo, con lo que ya se ha dicho.
    let no_la_hay = match que {
        DeLoHallado::Como { .. } => true,
        DeLoHallado::Una(n) => s.un_camino && n >= vistos.len().max(por_temporadas.len()),
        DeLoHallado::Temporada(n) => s.un_camino && !por_temporadas.contains(&n),
        _ => false,
    };
    if elegidos.is_empty() && no_la_hay {
        return false;
    }
    if elegidos.is_empty() {
        let que_pasa = match que {
            DeLoHallado::Temporada(n) if !por_temporadas.contains(&n) => {
                tf!("La temporada {n} no ha salido.")
            }
            DeLoHallado::Una(n) if n >= vistos.len().max(por_temporadas.len()) => {
                t!("No hay tantas. Dime cuál de las que ves.").to_owned()
            }
            _ => t!("Eso ya está en Descargas.").to_owned(),
        };
        s.mensajes.push(Mensaje {
            eco: eco(),
            ..Mensaje::nuevo(Rol::Asistente, que_pasa)
        });
        return true;
    }
    // Lo que ocupa mucho se pregunta, salvo que esto ya sea el sí.
    if s.un_camino && !ofrecia && crate::unico::pregunta_por_el_tamano(s, &elegidos) {
        return true;
    }
    descargar_aparte(s, &elegidos);
    if let Some(m) = s.mensajes.get_mut(j)
        && m.para_bajar == Some(ParaBajar::Ofrece)
    {
        m.para_bajar = None;
    }
    true
}

/// Lo que se publica en una plataforma no lleva etiquetas de copia: detrás del año también dice qué es, «IT (2017) Los Perdedores se
/// enfrentan a Pennywise», y es una escena suelta.
fn de_una_plataforma(r: &Resultado) -> bool {
    r.hit.video.is_some() || r.hit.source == undaload_sources::SourceKind::PeerTube
}

/// ¿Son dos copias de la misma obra?
fn la_misma(una: &Resultado, otra: &Resultado) -> bool {
    let de = |r: &Resultado| {
        let leida = publicacion::leer(&r.hit.title, false);
        (leida.nombre, leida.numero)
    };
    una.ficha.obra.is_some() && una.ficha.obra == otra.ficha.obra || de(una) == de(otra)
}

/// «La de 1080»: de lo que se enseña y, si ahí no está, de lo demás que se encontró de lo mismo.
fn la_que_es_asi(
    s: &State,
    j: usize,
    vistos: &[Resultado],
    como: &crate::consultor::Filtros,
) -> Vec<Resultado> {
    let m = &s.mensajes[j];
    let vale = |r: &&Resultado| r.descargable() && como.cumple(r);
    let mut suyas: Vec<Resultado> = Vec::new();
    for r in vistos.iter().filter(vale) {
        // De la misma, la primera, que es la mejor; de otra que se llama distinto, también.
        if m.entera.is_some() && !suyas.is_empty() || suyas.iter().any(|x| la_misma(x, r)) {
            continue;
        }
        suyas.push(r.clone());
    }
    if !suyas.is_empty() {
        return suyas;
    }
    let Some(o) = &m.entera else {
        return Vec::new();
    };
    // De una serie, de la temporada que se está viendo; con varias no se sabe cuál.
    let suyas: Vec<&Temporada> = o.temporadas().filter(|t| t.numero > 0).collect();
    // De una suelta, la que no se ve la busca el modelo, y se comprueba.
    if s.un_camino && suyas.is_empty() {
        return Vec::new();
    }
    let pedida = la_pedida(s, m);
    let copias: Vec<usize> = match suyas[..] {
        [] => (0..o.copias.len()).collect(),
        [una] => una.piezas.iter().map(|p| p.copia).collect(),
        _ => suyas
            .iter()
            .filter(|t| Some(t.numero) == pedida)
            .flat_map(|t| t.piezas.iter().map(|p| p.copia))
            .collect(),
    };
    // Entre lo que se juntó hay cosas que solo la mencionan: tiene que ser otra copia de la que se ve, y del mismo año.
    let suelta = suyas.is_empty();
    copias
        .into_iter()
        .filter_map(|i| o.copias.get(i))
        .filter(|r| !suelta || vistos.iter().any(|v| es_otra_copia_de(v, r)))
        .find(vale)
        .cloned()
        .into_iter()
        .collect()
}

/// Se llama igual, sin contar lo que dice de la copia («iT», «MAX», «NOW» son de dónde sale, y no su título), y es del mismo año.
fn es_otra_copia_de(una: &Resultado, otra: &Resultado) -> bool {
    let año = |r: &Resultado| {
        r.ficha
            .año
            .or_else(|| publicacion::leer(&r.hit.title, false).año.map(i64::from))
    };
    let el_mismo = match (año(una), año(otra)) {
        (Some(a), Some(b)) => (a - b).abs() <= 1,
        _ => true,
    };
    el_mismo && la_misma(una, otra)
}

/// Un «sí» detrás de «no he encontrado» no nombra nada que buscar.
/// No se ha entendido si la quiere descargar, y la tiene delante: se le enseña otra vez con su botón, y con decir que sí vale. `i` es
/// el mensaje que le contesta. Dice si había algo.
pub(crate) fn ofrece_lo_de_delante(s: &mut State, i: usize) -> bool {
    // Si se habla de una que se quitó o que no salió, lo de antes no viene a cuento.
    if !crate::turno::se_habla_de_una_ensenada(s, i) {
        return false;
    }
    let Some(suyos) = lo_que_se_ensena(s, i).filter(|v| v.iter().any(Resultado::descargable))
    else {
        return false;
    };
    let Some(m) = s.mensajes.get_mut(i) else {
        return false;
    };
    m.texto = if suyos.len() == 1 {
        t!("Aquí la tienes. Si la quieres, dime «descárgala» o pulsa su botón.").to_owned()
    } else {
        t!("Aquí las tienes. Dime cuál quieres, o pulsa su botón.").to_owned()
    };
    m.para_bajar = (suyos.len() == 1).then_some(ParaBajar::Ofrece);
    m.resultados = suyos;
    m.eco = eco();
    true
}

fn un_si_a_nada(s: &mut State, i: usize, dicho: &str) -> bool {
    let no_estaba = s.mensajes[..i]
        .iter()
        .rfind(|m| m.rol == Rol::Asistente)
        .and_then(|m| m.veredicto.as_deref())
        .is_some_and(|v| matches!(v.dictamen, Dictamen::NoEsta { .. }));
    if !no_estaba || !es_si(dicho) {
        return false;
    }
    s.pensando = false;
    let texto = t!("Dime otro título, o «busca más a fondo» y sigo con ese.");
    s.mensajes.push(Mensaje {
        eco: eco(),
        ..Mensaje::nuevo(Rol::Asistente, texto)
    });
    true
}

/// Pone otra vez las tarjetas de ese mensaje, ahora en la última respuesta. Van en un solo sitio.
fn ensenar(s: &mut State, j: usize) {
    let Some(viejo) = s.mensajes.get_mut(j) else {
        return;
    };
    let nuevo = Mensaje {
        busqueda: viejo.busqueda.take(),
        resultados: std::mem::take(&mut viejo.resultados),
        entera: viejo.entera.take(),
        veredicto: viejo.veredicto.take(),
        consulta: viejo.consulta.take(),
        para_bajar: viejo.para_bajar.take(),
        ..Mensaje::nuevo(Rol::Asistente, "")
    };
    let texto = match entera_de(&nuevo).cloned() {
        Some(o) => cuenta(s, &o, la_pedida(s, &nuevo)),
        None => t!("Aquí lo tienes, para descargarlo.").to_owned(),
    };
    s.mensajes.push(Mensaje {
        texto,
        eco: eco(),
        ..nuevo
    });
}

/// Cómo acaba una tarea.
pub(crate) struct Acaba<'a> {
    /// Lo que se le pidió.
    pub(crate) dicho: &'a str,
    /// Solo ha buscado y descargado: entonces lo cuenta entero la app.
    pub(crate) solo_busca: bool,
    /// Los resultados que nombra lo que contesta, en su orden.
    pub(crate) dice: &'a [Resultado],
    /// Ha terminado.
    pub(crate) hecha: bool,
    /// Se ha quedado preguntando algo.
    pub(crate) pregunta: bool,
}

/// Una tarea ha acabado: si ha encontrado algo, su respuesta lleva las tarjetas, y si se pidió descargar y no se ha hecho, lo
/// hace la app. Dice si lo cuenta ella.
pub(crate) fn al_acabar(s: &mut State, i: usize, id: u64, como: &Acaba<'_>) -> bool {
    guardar(s);
    let Some(t) = agente::el_trabajo(s, id) else {
        return false;
    };
    let halladas = std::mem::take(&mut t.halladas);
    let mut bajadas = std::mem::take(&mut t.bajadas);
    let (con, sin): (Vec<Hallada>, Vec<Hallada>) =
        halladas.into_iter().partition(|h| h.mensaje.is_some());
    // Si pide descargar, no se le pregunta cuál: se descarga la mejor.
    let hecha = como.hecha || como.pregunta;
    let quiere = dice::pide_descargar(como.dicho) && hecha;
    let cuenta_la_app =
        como.solo_busca && (quiere || como.hecha && !dice::pregunta_algo(como.dicho));
    let mut suyas: Vec<Encontrada> = Vec::new();
    for h in con {
        let Some(m) = h.mensaje else { continue };
        // La misma, buscada de otra manera: vale la última.
        let repite = |vista: &Mensaje| {
            let suya = |r: &Resultado| m.resultados.iter().any(|x| x.clave() == r.clave());
            vista.resultados.iter().any(suya)
        };
        suyas.retain(|(texto, vista, duda)| {
            !es_lo_mismo(texto, &h.texto) && !(*duda && h.dudosa && repite(vista))
        });
        suyas.push((h.texto, m, h.dudosa));
    }
    if suyas.is_empty() {
        if let Some(m) = s.mensajes.get_mut(i) {
            (m.busqueda, m.veredicto) = (None, None);
        }
        // No ha buscado, pero nombra algo que ya se había encontrado.
        if !como.dice.is_empty()
            && let Some(m) = s.mensajes.get_mut(i)
        {
            m.resultados = como.dice.to_vec();
        }
        return false;
    }
    let vigente = s.busqueda.as_ref().map(|b| b.id);
    let mut dudosa = false;
    if let [(_, una, duda)] = &mut suyas[..] {
        dudosa = *duda;
        let una = std::mem::replace(una, Box::new(Mensaje::nuevo(Rol::Asistente, "")));
        let de_antes = s.mensajes[i].texto.clone();
        if let Some(m) = s.mensajes.get_mut(i) {
            // Si después se buscó otra cosa, lo que llegue ya no es de esta.
            m.busqueda = una.busqueda;
            m.resultados = una.resultados;
            m.entera = una.entera;
            m.veredicto = una.veredicto;
            m.opciones = una.opciones;
            m.texto = if cuenta_la_app || de_antes.is_empty() {
                una.texto
            } else {
                de_antes
            };
        }
    } else {
        let mut vistas: Vec<Resultado> = Vec::new();
        // Lo que se iba enseñando era de una sola.
        if let Some(m) = s.mensajes.get_mut(i) {
            (m.busqueda, m.entera, m.veredicto) = (None, None, None);
        }
        for (_, m, duda) in &suyas {
            let entero = dice::pide_todo(como.dicho);
            let mut cuales = lo_de(s, m, None, entero);
            if *duda {
                // De una entre varias, la primera que se llama así; de todo lo de alguien, lo que haya.
                let caben = if entero { m.resultados.len() } else { 1 };
                cuales = m.resultados.iter().take(caben).cloned().collect();
            } else if cuales.is_empty() {
                cuales.extend(m.resultados.first().cloned());
            }
            // Lo que se dejó sin pedir quien llevaba la tarea, lo pone la app.
            if quiere && !bajadas.is_empty() && !*duda {
                let mut faltan = lo_de(s, m, None, entero);
                faltan.retain(|r| !bajadas.iter().any(|b| b.clave() == r.clave()));
                faltan.retain(|r| es_lo_que_pide(s, r, como.dicho));
                let puestas = poner(s, &faltan);
                bajadas.extend(faltan.into_iter().filter(|r| puestas.contains(&r.clave())));
            }
            for r in cuales {
                if !vistas.iter().any(|v| v.clave() == r.clave()) {
                    vistas.push(r);
                }
            }
        }
        let texto = varias(&suyas, &sin);
        if let Some(m) = s.mensajes.get_mut(i) {
            m.resultados = vistas;
            if cuenta_la_app || m.texto.is_empty() {
                m.texto = texto;
            }
        }
    }
    if s.mensajes[i].busqueda.is_some() && s.mensajes[i].busqueda != vigente {
        s.mensajes[i].busqueda = None;
    }
    if !bajadas.is_empty() {
        // Pidió algo suyo, y no todo: se enseña eso.
        if !dice::pide_todo(como.dicho)
            && let Some(m) = s.mensajes.get_mut(i)
            && m.veredicto.is_none()
            && m.entera.is_some()
        {
            (m.entera, m.busqueda) = (None, None);
            m.resultados.clone_from(&bajadas);
            if cuenta_la_app {
                m.texto.clear();
            }
        }
        let clara = |v: &encontrar::Veredicto| matches!(v.dictamen, Dictamen::Es { .. });
        if cuenta_la_app
            && let Some(m) = s.mensajes.get_mut(i)
            && m.veredicto.as_deref().is_some_and(clara)
        {
            m.texto.clear();
        }
        let suyas: Vec<&Resultado> = bajadas.iter().collect();
        let (texto, claves) = (
            descargo(s, &suyas),
            bajadas.iter().map(Resultado::clave).collect(),
        );
        if let Some(m) = s.mensajes.get_mut(i) {
            if cuenta_la_app {
                m.sabido = Some(m.texto.clone());
                m.texto = format!("{texto} {}", m.texto).trim_end().to_owned();
            }
            m.para_bajar = Some(ParaBajar::Bajadas(claves));
        }
    } else if quiere && como.solo_busca && !dudosa {
        // Con alguna que no consta que sea, elige ella.
        let seguras = !suyas.iter().any(|(.., duda)| *duda);
        lo_pedido(s, i, seguras, como.dicho);
    }
    if cuenta_la_app {
        s.mensajes[i].eco = eco();
    }
    s.mensajes.tocar(i);
    cuenta_la_app
}

/// Lo que se le recuerda al modelo: los nombres los ha puesto cualquiera, y no le llegan.
pub(crate) fn eco() -> Option<Eco> {
    let dicho = "Hecho.".to_owned();
    Some(Eco {
        decision: Decision::Reply(dicho),
        descargas: Vec::new(),
    })
}

/// ¿Es la misma cosa, buscada con otras palabras? «dark s02» y «Dark temporada 2», sí; «dark s01», no.
fn es_lo_mismo(una: &str, otra: &str) -> bool {
    let de = |t: &str| {
        let leida = publicacion::leer(t, false);
        (leida.nombre, leida.numero)
    };
    de(una) == de(otra)
}

/// Lo que se buscó, cómo se enseña y si no consta que sea eso.
type Encontrada = (String, Box<Mensaje>, bool);

/// Lo que se cuenta de varias búsquedas.
fn varias(suyas: &[Encontrada], sin: &[Hallada]) -> String {
    let junta = |nombres: Vec<String>| match nombres.as_slice() {
        [antes @ .., ultima] if !antes.is_empty() => {
            tf!("{} y {ultima}", antes.join(", "))
        }
        otras => otras.concat(),
    };
    let nombre = |t: &str| tf!("«{t}»");
    let de = |duda: bool| -> Vec<String> {
        let suyas = suyas.iter().filter(|(.., d)| *d == duda);
        suyas.map(|(t, ..)| nombre(t)).collect()
    };
    let (claras, dudosas) = (de(false), de(true));
    let mut partes = Vec::new();
    if !claras.is_empty() {
        partes.push(tf!("He encontrado {}.", junta(claras)));
    }
    if !dudosas.is_empty() {
        partes.push(tf!(
            "De {} hay algo que se llama igual, pero no me consta que sea eso.",
            junta(dudosas)
        ));
    }
    let mut texto = partes.join(" ");
    let mut faltan: Vec<String> = Vec::new();
    for h in sin {
        let esta = suyas.iter().any(|(t, ..)| es_lo_mismo(t, &h.texto));
        let n = nombre(&h.texto);
        if !esta && !faltan.contains(&n) {
            faltan.push(n);
        }
    }
    if !faltan.is_empty() {
        texto.push(' ');
        texto.push_str(&tf!("No he encontrado {}.", junta(faltan)));
    }
    texto
}

#[cfg(test)]
mod marcas {
    use undaload_sources::SourceKind;

    use super::*;
    use crate::escenas::resultado;

    /// De dónde sale una copia, cómo está hecha o quién la sube, tal como se escribe en su nombre. Todas son también una palabra que
    /// puede ser un título.
    const MARCAS: [&str; 34] = [
        "iT", "MAX", "NOW", "WEB", "NF", "AMZN", "DSNP", "HMAX", "ATVP", "PCOK", "HULU", "RED",
        "STAN", "CR", "CC", "PMTP", "STRP", "OPUS", "DV", "HDR", "BD", "SD", "UHD", "REMUX",
        "PROPER", "LIMITED", "INTERNAL", "Up", "Her", "Us", "FLUX", "SPARKS", "PLAY", "ROKU",
    ];

    /// «Heart Of The Beast» de iTunes no es «It».
    #[test]
    fn una_marca_de_la_copia_no_es_el_titulo() {
        for marca in MARCAS {
            let suya = resultado(
                &format!("{marca}.2017.1080p.BluRay.x265-GRUPO"),
                SourceKind::OTRA_DE_MUESTRA,
                Category::Movies,
                4,
                90,
            );
            for otra in [
                format!(
                    "Heart.Of.The.Beast.2026.2160p.{marca}.WEB-DL.DV.HDR10+.MULTi.LAT.H265-BTM"
                ),
                format!("Heart.Of.The.Beast.2017.1080p.WEB-DL.Castellano.x265-{marca}"),
                format!("Heart Of The Beast (2017) [1080p] [{marca}] [Castellano]"),
            ] {
                let otra = resultado(&otra, SourceKind::OTRA_DE_MUESTRA, Category::Movies, 21, 9);
                assert!(
                    !es_otra_copia_de(&suya, &otra),
                    "{marca}: {}",
                    otra.hit.title
                );
                assert!(
                    !es_la_obra(
                        &State::default(),
                        &otra,
                        marca,
                        &format!("busca la película «{marca}»")
                    ),
                    "{marca}: {}",
                    otra.hit.title
                );
            }
        }
    }
}
