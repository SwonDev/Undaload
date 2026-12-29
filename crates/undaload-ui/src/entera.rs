//! La obra entera de una búsqueda: lo que han dado las fuentes, ordenado por temporadas, discos o lo que toque
//! (`undaload_sources::entera`), con lo que ya se tiene y lo que se puede hacer con ello.
//!
//! Es lo mismo en la respuesta del asistente y en «Por obra» de Buscar. El orden lo pone el código: el modelo,
//! si lo hay, solo ha entendido qué se pedía.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};

use undaload_engines::engine::EstadoDescarga;
use undaload_sources::entera::{
    self, Bloque, Clase, Copia, Cuerpo, Entera, Familia, Fila, Hay, Nombres, Plan, Temporada, Tengo,
};
use undaload_sources::explorar::cabe::{self, Equipo};
use undaload_sources::fichas::{Ficha, Pedida, Tipo};
use undaload_sources::idioma::{Idioma, Lengua};
use undaload_sources::publicacion::{self, Numero, Publicacion};
use undaload_sources::{Category, SourceKind, obra, piezas, rank};

use crate::aqui::Criterio;
use crate::consultor;
use crate::continuar;
use crate::eleccion;
use crate::formato;
use crate::runtime;
use crate::state::{Busqueda, Resultado, State, Tono};
use crate::visor::{Cosa, como_se_abre};

pub mod argumento;
pub mod de_alguien;
pub mod fichas;
pub mod vuelta;

/// Lo leído de un título, para elegir copia y para colocarla.
#[derive(Debug)]
pub struct Leido {
    /// Edición, origen, códec, idioma…
    pub publicacion: Publicacion,
    /// Qué parte de qué obra es.
    pub lectura: entera::Lectura,
}

/// Lee un resultado. Cuesta, y el mismo título da siempre lo mismo: se hace una vez, al llegar y fuera del hilo
/// de la interfaz.
pub fn leido(r: &Resultado) -> Arc<Leido> {
    const GUARDADOS: usize = 30_000;
    type Clave = (String, Category, Idioma);
    static LEIDOS: Mutex<Option<HashMap<Clave, Arc<Leido>>>> = Mutex::new(None);
    let coger = || LEIDOS.lock().unwrap_or_else(PoisonError::into_inner);
    let clave = (r.hit.title.clone(), r.hit.category, r.hit.idioma);
    if let Some(ya) = coger().get_or_insert_default().get(&clave) {
        return ya.clone();
    }
    let leido = Arc::new(Leido {
        publicacion: publicacion::leer(&r.hit.title, r.hit.category == Category::Anime),
        lectura: entera::leer(&r.hit.title, r.hit.category, r.hit.idioma),
    });
    let mut leidos = coger();
    let leidos = leidos.get_or_insert_default();
    if leidos.len() >= GUARDADOS {
        leidos.clear();
    }
    leidos.insert(clave, leido.clone());
    leido
}

/// Las palabras del nombre de un trozo del título, sin lo que cuenta de la copia.
pub(crate) fn leido_solo(trozo: &str, r: &Resultado) -> Vec<String> {
    entera::leer(trozo, r.hit.category, r.hit.idioma).nombre
}

/// La obra y las copias de las que sale.
#[derive(Debug, PartialEq)]
pub struct ObraEntera {
    /// De qué búsqueda es.
    pub busqueda: u64,
    /// Cómo queda ordenada; sus números son puestos de `copias`.
    pub orden: Entera,
    /// De quién se ha dicho que es, si se ha dicho.
    pub de_quien: Option<String>,
    /// La temporada que se ha pedido, si se ha pedido una.
    pub pedida: Option<u32>,
    pub copias: Vec<Resultado>,
    /// Los idiomas que se han pedido, el preferido delante; vacío si no se ha pedido ninguno.
    pub pedidas: Vec<Lengua>,
    /// De dónde salen las temporadas, los discos o los libros, para nombrarlo y enlazarlo.
    pub segun: Option<(&'static str, String)>,
    /// De qué va, si es una serie y lo cuenta la Wikipedia.
    pub argumento: argumento::Argumento,
    /// Ya no se mueve: lo que llegue va detrás.
    pub fija: bool,
    /// Lo que se ha hecho para encontrarla, en una línea.
    pub hecho: String,
    /// Se está volviendo a preguntar por lo que falta.
    pub sigue: bool,
    /// Las fichas han contestado, y ninguna dice cuántas temporadas son. Que no contesten no es que no conste.
    pub sin_ficha: bool,
    /// Sus episodios se cuentan de corrido, sin temporadas.
    pub corrida: bool,
    /// Son pocas, y donde quepan cada una dice lo que hay de ella; nada mientras no conste cuántas son.
    pub en_tarjetas: Option<bool>,
}

/// Lo que se está enseñando de una obra: qué está abierto y en qué idioma se mira.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Vista {
    /// Los bloques y las filas desplegados.
    pub abiertos: HashSet<String>,
    /// Solo lo que está en este idioma.
    pub solo: Option<Lengua>,
    /// Se ven también las menciones.
    pub menciones: bool,
    /// Por qué episodio se abrió cada temporada larga.
    pub desde: HashMap<u32, u32>,
    /// Las copias que se han descargado hablando, o de las que se ha hablado: son las que enseña su fila.
    pub puestas: HashSet<String>,
    /// La temporada que sale abierta en Buscar, por su bloque. Nada mientras no se sepa cuáles hay; vacía si se plegó.
    pub de_entrada: Option<Option<String>>,
}

#[cfg(test)]
thread_local! {
    /// Cuántos planes se han echado en este hilo.
    pub(crate) static PLANES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Los episodios que salen al abrir una temporada. Con más es larga: se abre por el primero que falte y lo demás va por
/// tandas.
pub(crate) const DE_ENTRADA: usize = 24;

/// Lo que se recuerda de las obras que hay a la vista.
#[derive(Debug, Default)]
pub struct Vistas {
    por_busqueda: HashMap<u64, Vista>,
    mio: RefCell<HashMap<u64, Rc<Mio>>>,
    en_casa: RefCell<HashMap<u64, Rc<EnCasa>>>,
}

/// Qué filas de una obra están ya en la Biblioteca, y con qué ficha.
type EnCasa = HashMap<(String, String), i64>;

/// Una fila que se busca en la Biblioteca: de qué clase es, su año y su sitio en la obra.
type Buscada = (Clase, Option<u16>, (String, String));

/// Los episodios que ya se tienen y los que están de camino.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Mio {
    /// En el Mac.
    pub tengo: Tengo,
    /// Bajando, en cola o en pausa.
    pub de_camino: Tengo,
    /// Cómo se escribe en Descargas y en el lateral, si es el mismo nombre con otros signos: «One Punch Man» y
    /// «One-Punch Man» a la vez parecen dos obras.
    pub nombre: Option<String>,
    /// Los que ya se han visto.
    pub vistos: Tengo,
    /// Lo que se tiene de cada fila, por su bloque y su clave: vale cualquiera de sus copias.
    pub filas: HashMap<(String, String), Tenida>,
}

impl Mio {
    /// ¿Está en el Mac o de camino?
    pub(crate) fn tiene(&self, temporada: u32, episodio: u32) -> bool {
        [&self.tengo, &self.de_camino]
            .iter()
            .any(|m| m.get(&temporada).is_some_and(|m| m.contains(&episodio)))
    }
}

/// Cómo se tiene algo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tenida {
    /// En Descargas, sin acabar: por cuánto va, de 0 a 100.
    DeCamino(u8),
    /// En Descargas, parada por un error.
    Parada,
    /// En Descargas, entera.
    Entera(String),
    /// En la Biblioteca: el número de su ficha.
    EnCasa(i64),
}

impl Vistas {
    /// Cómo se está viendo la de esa búsqueda.
    pub fn de(&self, busqueda: u64) -> Vista {
        self.por_busqueda
            .get(&busqueda)
            .cloned()
            .unwrap_or_default()
    }

    /// Como la ve quien ha buscado, con su temporada abierta. En una respuesta del asistente van todas plegadas.
    pub(crate) fn en_buscar(&self, busqueda: u64) -> Vista {
        let mut vista = self.de(busqueda);
        vista.abiertos.extend(vista.de_entrada.clone().flatten());
        vista
    }

    /// Recoge la que salió abierta: se ha pedido otra.
    pub(crate) fn plegar_la_de_entrada(&mut self, busqueda: u64) {
        self.cambiar(busqueda, |v| v.de_entrada = Some(None));
    }

    /// Se ha descargado esa hablando, o se ha hablado de ella: su fila enseña la misma, y no otra de `las_de_su_fila`.
    pub(crate) fn se_ha_puesto(&mut self, busqueda: u64, clave: String, las_de_su_fila: &[String]) {
        self.cambiar(busqueda, |v| {
            v.puestas.retain(|p| !las_de_su_fila.contains(p));
            v.puestas.insert(clave);
        });
    }

    fn cambiar(&mut self, busqueda: u64, cambio: impl FnOnce(&mut Vista)) {
        cambio(self.por_busqueda.entry(busqueda).or_default());
    }

    /// Lo que se tiene ha cambiado: se volverá a mirar cuando haga falta.
    pub(crate) fn olvidar_lo_mio(&self) {
        self.mio.borrow_mut().clear();
    }

    /// Han cambiado la Biblioteca o la obra: tampoco vale lo que se miró en casa.
    pub(crate) fn olvidar_la_casa(&self) {
        self.en_casa.borrow_mut().clear();
        self.olvidar_lo_mio();
    }
}

/// Abre o recoge un bloque o una fila.
pub fn alternar(s: &mut State, busqueda: u64, clave: &str) {
    s.enteras.cambiar(busqueda, |v| {
        if !v.abiertos.remove(clave) {
            v.abiertos.insert(clave.to_owned());
        }
    });
}

/// Abre una temporada por el episodio `desde`, o la recoge. Se apunta: si se mirara cada vez, al descargar ese mismo su
/// fila se iría de debajo del puntero.
pub fn alternar_temporada(
    s: &mut State,
    busqueda: u64,
    clave: &str,
    (temporada, desde): (u32, Option<u32>),
    en_buscar: bool,
) {
    s.enteras.cambiar(busqueda, |v| {
        // Las tandas que se hubieran pedido eran de la vez anterior.
        let suyas = format!("episodios-{temporada}-");
        v.abiertos.retain(|c| !c.starts_with(&suyas));
        v.desde.remove(&temporada);
        let sola = en_buscar
            && v.de_entrada
                .as_ref()
                .is_some_and(|d| d.as_deref() == Some(clave));
        if sola {
            v.de_entrada = Some(None);
        }
        if !v.abiertos.remove(clave) && !sola {
            v.abiertos.insert(clave.to_owned());
            v.desde.extend(desde.map(|n| (temporada, n)));
        }
    });
}

/// Se mira esa temporada, por el episodio `desde`, y ninguna otra. Si ya era la que se miraba, todo sigue como estaba.
pub(crate) fn elegir_temporada(
    s: &mut State,
    busqueda: u64,
    clave: &str,
    (temporada, desde): (u32, Option<u32>),
) {
    s.enteras.cambiar(busqueda, |v| {
        if v.abiertos.contains(clave)
            || v.de_entrada
                .as_ref()
                .is_some_and(|d| d.as_deref() == Some(clave))
        {
            return;
        }
        // Las que hubiera, y las tandas de episodios que se pidieron de ellas.
        v.abiertos
            .retain(|c| !c.starts_with("Temporada(") && !c.starts_with("episodios-"));
        v.de_entrada = Some(None);
        v.desde.clear();
        v.abiertos.insert(clave.to_owned());
        v.desde.extend(desde.map(|n| (temporada, n)));
    });
}

/// Una serie sale con una temporada abierta: la primera o, si ya se tiene algo, la primera a la que le falta. Se decide una
/// vez, al saberse cuáles hay, y no mientras alguien ande por ella: empujaría lo que va detrás.
pub(crate) fn abrir_de_entrada(s: &mut State) {
    let Some(obra) = s.entera.clone().filter(|o| o.en_tarjetas.is_some()) else {
        return;
    };
    let id = obra.busqueda;
    if s.enteras.de(id).de_entrada.is_some() || s.busqueda.as_ref().is_some_and(|b| b.sujeta) {
        return;
    }
    let mio = lo_mio(s, &obra);
    let temporadas = || {
        obra.orden.bloques.iter().filter_map(|b| match &b.cuerpo {
            // Los especiales no son por donde se empieza.
            Cuerpo::Temporada(t) if t.numero > 0 => Some((b, t)),
            _ => None,
        })
    };
    let falta = |t: &Temporada| {
        episodios_de(t, &mio)
            .iter()
            .any(|n| !mio.tiene(t.numero, *n))
    };
    let empezada = temporadas().any(|(_, t)| {
        [&mio.tengo, &mio.de_camino]
            .iter()
            .any(|m| m.get(&t.numero).is_some_and(|suyos| !suyos.is_empty()))
    });
    let elegida = temporadas()
        .find(|(_, t)| empezada && falta(t))
        .or_else(|| temporadas().next());
    let Some((bloque, temporada)) = elegida else {
        return;
    };
    let desde = primero_que_falta(temporada, &mio).map(|n| (temporada.numero, n));
    let clave = bloque.clave();
    s.enteras.cambiar(id, |v| {
        v.de_entrada = Some(Some(clave));
        v.desde.extend(desde);
    });
}

/// Los episodios que se cuentan de una temporada: los emitidos o, si no consta, hasta el último que se conoce.
pub(crate) fn episodios_de(t: &Temporada, mio: &Mio) -> Vec<u32> {
    if let Some(todos) = &t.emitidos {
        return todos.clone();
    }
    let ultimo = t
        .piezas
        .iter()
        .filter(|p| p.se_puede && p.quienes != Some(0))
        .filter_map(|p| t.trae(p).last().copied())
        .chain(
            [&mio.tengo, &mio.de_camino]
                .iter()
                .filter_map(|m| m.get(&t.numero)?.last().copied()),
        )
        .max()
        .unwrap_or(0);
    (1..=ultimo).collect()
}

/// El primer episodio que falta de una temporada larga de la que ya se tiene algo: por ahí se abre.
pub(crate) fn primero_que_falta(t: &Temporada, mio: &Mio) -> Option<u32> {
    let episodios = episodios_de(t, mio);
    if episodios.len() <= DE_ENTRADA {
        return None;
    }
    let ya = |n: &u32| mio.tiene(t.numero, *n);
    if !episodios.iter().any(ya) {
        return None;
    }
    episodios.into_iter().find(|n| !ya(n))
}

/// Enseña o esconde lo que solo menciona la obra.
pub fn alternar_menciones(s: &mut State, busqueda: u64) {
    s.enteras.cambiar(busqueda, |v| v.menciones = !v.menciones);
}

/// Mira solo lo que está en ese idioma, o vuelve a todos.
pub fn solo_en(s: &mut State, busqueda: u64, lengua: Option<Lengua>) {
    s.enteras.cambiar(busqueda, |v| v.solo = lengua);
}

/// Los idiomas que pide una frase, de más a menos: «en castellano» no es «en latino», y «español» son los dos,
/// el de aquí primero. `codigo` es el que ha entendido el asistente.
#[must_use]
pub fn lenguas_pedidas(frase: &str, codigo: Option<&str>) -> Vec<Lengua> {
    let llano = publicacion::nombre_llano(frase);
    let dice = |p: &str| llano.iter().any(|x| x == p);
    if dice("castellano") {
        return vec![
            Lengua::CastellanoYLatino,
            Lengua::Castellano,
            Lengua::Espanol,
        ];
    }
    if dice("latino") {
        return vec![Lengua::CastellanoYLatino, Lengua::Latino, Lengua::Espanol];
    }
    if dice("vose") || dice("subtitulado") || dice("subtitulada") || dice("subtitulos") {
        return vec![Lengua::Subtitulada];
    }
    match codigo {
        Some("es") => vec![
            Lengua::CastellanoYLatino,
            Lengua::Castellano,
            Lengua::Espanol,
            Lengua::Latino,
            Lengua::Subtitulada,
        ],
        Some("en") => vec![Lengua::Ingles, Lengua::DobleAudio],
        _ => Vec::new(),
    }
}

/// Separa el idioma de lo que se busca: ningún buscador entiende «one punch español». Devuelve lo que queda y el
/// código del idioma.
#[must_use]
pub fn sin_idioma(texto: &str) -> Option<(String, &'static str)> {
    /// Tras estas, el idioma es lo que se busca: «curso de español».
    const ES_LO_BUSCADO: [&str; 14] = [
        "de",
        "del",
        "curso",
        "cursos",
        "aprender",
        "aprende",
        "diccionario",
        "gramatica",
        "clases",
        "libro",
        "teclado",
        "idioma",
        "el",
        "learn",
    ];
    let palabras: Vec<&str> = texto.split_whitespace().collect();
    let llana = |p: &str| publicacion::nombre_llano(p).concat();
    let codigo = match llana(palabras.last()?).as_str() {
        "espanol" | "castellano" | "latino" | "spanish" | "subtitulada" | "subtitulado"
        | "vose" => "es",
        "ingles" | "english" => "en",
        _ => return None,
    };
    let mut quedan = palabras.len() - 1;
    // «Español latino», «español castellano».
    while quedan > 1
        && matches!(
            llana(palabras[quedan - 1]).as_str(),
            "espanol" | "audio" | "idioma"
        )
    {
        quedan -= 1;
    }
    let con_en = quedan > 1 && llana(palabras[quedan - 1]) == "en";
    if con_en {
        quedan -= 1;
    }
    let delante = llana(palabras.get(quedan.checked_sub(1)?)?);
    if !con_en && ES_LO_BUSCADO.contains(&delante.as_str()) {
        return None;
    }
    Some((palabras[..quedan].join(" "), codigo))
}

/// El nombre de lo que se busca sin lo que no es nombre: el año, la temporada o la calidad.
#[must_use]
pub fn solo_nombre(texto: &str) -> String {
    let sin = sin_idioma(texto).map_or_else(|| texto.trim().to_owned(), |(t, _)| t);
    let leida = publicacion::leer(&sin, false);
    // «Libros de Brandon Sanderson», «discos de Pink Floyd».
    let mut palabras: Vec<&str> = sin.split_whitespace().collect();
    if de_alguien::dice_la_clase(&palabras) {
        palabras.drain(..2);
    }
    if leida.numero.is_some() && !leida.nombre.is_empty() {
        palabras.truncate(leida.nombre.len());
    }
    // Ni cómo se quiere: «Sintel 1080p», «Don Quijote epub».
    let sobran = formatos_pedidos(&palabras.join(" "));
    let es_nombre = |(i, p): &(usize, &str)| {
        *i == 0 || !sobran.contains(&publicacion::nombre_llano(p).concat())
    };
    let palabras: Vec<&str> = palabras
        .into_iter()
        .enumerate()
        .filter(es_nombre)
        .map(|(_, p)| p)
        .collect();
    palabras.join(" ")
}

/// Cómo viene algo, que no es cómo se llama: «Sintel 1080p», «Don Quijote epub».
const DE_FORMATO: [&str; 26] = [
    "epub", "pdf", "mobi", "azw3", "cbr", "cbz", "mp3", "flac", "m4b", "mkv", "mp4", "avi", "iso",
    "dmg", "torrent", "4k", "8k", "uhd", "hd", "bluray", "dvdrip", "webrip", "2160p", "1080p",
    "720p", "480p",
];

/// Los formatos y calidades que se escriben detrás de un nombre.
#[must_use]
pub fn formatos_pedidos(texto: &str) -> Vec<String> {
    let llano = publicacion::nombre_llano(texto);
    // La primera palabra es el nombre: «PDF Expert», «4K Video Downloader».
    llano
        .into_iter()
        .skip(1)
        .filter(|p| DE_FORMATO.contains(&p.as_str()))
        .collect()
}

/// De qué es lo que se pide, si el formato no deja duda.
fn de_su_formato(texto: &str) -> Option<Category> {
    formatos_pedidos(texto).iter().find_map(|f| {
        Some(match f.as_str() {
            "epub" | "mobi" | "azw3" | "cbr" | "cbz" => Category::Libros,
            "mp3" | "flac" => Category::Music,
            "mkv" | "4k" | "8k" | "uhd" | "bluray" | "dvdrip" | "webrip" | "2160p" | "1080p"
            | "720p" | "480p" => Category::Movies,
            _ => return None,
        })
    })
}

/// Lo escrito, sin el año del final: «nosferatu 1922» es «nosferatu», de 1922. `hoy` es el año en curso: «Blade
/// Runner 2049» no dice cuándo es.
#[must_use]
pub fn sin_año(nombre: &str, hoy: u16) -> (String, Option<u16>) {
    let entero = || (nombre.trim().to_owned(), None);
    let Some((antes, fin)) = nombre.trim().rsplit_once(char::is_whitespace) else {
        return entero();
    };
    let cifras = fin.trim_matches(['(', ')', '[', ']']);
    let año = (cifras.len() == 4 && cifras.bytes().all(|b| b.is_ascii_digit()))
        .then(|| cifras.parse::<u16>().ok())
        .flatten()
        .filter(|a| (1890..=hoy + 1).contains(a));
    match año {
        Some(a) => (antes.trim_end().to_owned(), Some(a)),
        None => entero(),
    }
}

/// El año en curso.
pub(crate) fn este_año() -> u16 {
    formato::dia_y_hora(consultor::ahora())
        .0
        .get(..4)
        .and_then(|a| a.parse().ok())
        .unwrap_or(u16::MAX - 1)
}

/// ¿Tiene sentido ordenar por obra una búsqueda de esa categoría?
#[must_use]
pub fn va_por_obra(categoria: Option<Category>, texto: &str) -> bool {
    !matches!(
        categoria,
        Some(Category::Adult | Category::Recursos | Category::Android)
    ) && !rank::pide_adultos(texto)
}

/// Ordena lo que hay en una búsqueda. `filas` es todo lo que ha pasado los filtros de siempre, también lo que
/// dice ser de otra categoría o de otro idioma: el manga de una serie es suyo aunque se buscara anime.
pub(crate) fn montar(
    b: &Busqueda,
    filas: Vec<Resultado>,
    equipo: Option<Equipo>,
) -> Option<ObraEntera> {
    if !va_por_obra(b.categoria, &b.texto) {
        return None;
    }
    let entero = solo_nombre(&b.texto);
    let (sin, año) = sin_año(&entero, este_año());
    // «Verano 1993» se llama así: si consta con su año, no se le quita.
    let consta = b.ficha.as_ref().is_some_and(|f| {
        publicacion::nombre_llano(&f.nombre) == publicacion::nombre_llano(&entero)
    });
    let mut pedida = la_pedida(b);
    if consta {
        pedida.años.retain(|a| Some(*a) != año);
    }
    let (consulta, año) = if consta { (entero, None) } else { (sin, año) };
    let filas = sin_sobras(filas, &b.texto);
    let leidos: Vec<Arc<Leido>> = filas.iter().map(leido).collect();
    let pedido = consultor::Pedido::de(b, &b.filtros);
    let claves = consultor::claves(&b.texto, &b.nombres, b.categoria);
    let criterio = Criterio::de(&pedido, &claves, &filas);
    let mut notas = notas(&filas, &leidos, &pedido, &criterio);
    // De un libro del que se ha dicho quién lo escribe, en su fila va delante la copia que consta que es suya.
    let de_quien = b.pedido.as_ref().and_then(|p| p.senas.autor.clone());
    if let Some(quien) = &de_quien {
        for (nota, r) in notas.iter_mut().zip(&filas) {
            if r.hit.category == Category::Libros && crate::consejo::lo_firma(r, quien) {
                *nota = nota.saturating_add(DE_QUIEN_SE_DIJO);
            }
        }
    }
    let publicadas: Vec<Option<String>> = filas
        .iter()
        .map(|r| {
            r.hit
                .added
                .filter(|a| *a > 0)
                .map(|a| formato::dia_y_hora(a).0)
        })
        .collect();
    let visibles: Vec<String> = filas.iter().map(visible).collect();
    let copias: Vec<Copia<'_>> = filas
        .iter()
        .enumerate()
        .map(|(i, r)| Copia {
            titulo: &r.hit.title,
            visible: &visibles[i],
            lectura: &leidos[i].lectura,
            categoria: r.hit.category,
            bytes: r.hit.size,
            quienes: r.hit.seeders,
            publicada: publicadas[i].as_deref(),
            programa: crate::aqui::programa(r),
            se_puede: r.descargable() && r.aviso.is_none(),
            autor: r.hit.procedencia.autor.as_deref(),
            // Lo que cada uno sube a su canal se titula como quiera, también en PeerTube.
            plataforma: r.hit.source.es_plataforma() || r.hit.source == SourceKind::PeerTube,
            oficial: r.proyecto.is_some()
                || crate::aqui::es_programa(r) && crate::aqui::es_de_fiar(r),
            aqui: aqui(r, equipo),
            nota: notas[i],
        })
        .collect();
    let hoy = formato::dia_y_hora(consultor::ahora()).0;
    // Solo lo que consta que es de ella: ni el grupo que se llama como el disco, ni el libro de otro.
    let suya = b.ficha.as_ref().map(|f| f.de_la_pedida(&pedida));
    // Los de sus obras no son otros nombres de quien se busca.
    let suyos = b.nombres.iter().filter(|n| !b.de_sus_obras.contains(n));
    let nombres: Vec<String> = suyos.cloned().collect();
    let mut orden = entera::ordenar(
        &copias,
        &entera::Pedido {
            consulta: &consulta,
            año,
            nombres: &nombres,
            ficha: suya.as_ref(),
            // «Don Quijote epub» pide un libro, aunque no se haya elegido la categoría.
            categoria: b.categoria.or_else(|| de_su_formato(&b.texto)),
            hoy: &hoy,
            acabada: b.pendientes() == 0,
        },
    );
    if let Some(quien) = &de_quien {
        for bloque in orden.bloques.iter_mut().filter(|b| es_de_leer(b.clase)) {
            if let Cuerpo::Filas(suyas) = &mut bloque.cuerpo {
                suyas.sort_by_key(|f| !firmada(f, &filas, quien));
            }
        }
    }
    let copias = filas;
    Some(ObraEntera {
        de_quien,
        pedida: b.pedido.as_ref().and_then(|p| p.senas.temporada),
        busqueda: b.id,
        segun: suya.as_ref().and_then(|f| segun(f, &orden)),
        argumento: argumento::Argumento::Nada,
        orden,
        copias,
        pedidas: b.lenguas.clone(),
        fija: false,
        hecho: vuelta::lo_hecho(b),
        corrida: b
            .ficha
            .as_ref()
            .and_then(|f| f.serie.as_ref())
            .is_some_and(|s| s.corrida),
        en_tarjetas: None,
        sin_ficha: b.no_consta
            || b.ficha
                .as_ref()
                .is_some_and(|f| !f.a_medias && f.serie.is_none()),
        sigue: b.pendientes() > 0 || b.fichando || b.vuelta.esperando > 0,
    })
}

/// Lo que se ha dicho de la obra que se busca: de qué clase es, de quién y de qué año. En Buscar solo se sabe la categoría y
/// el año que se haya escrito.
#[must_use]
pub fn la_pedida(b: &Busqueda) -> Pedida {
    let dicho = b.pedido.as_ref();
    // Quien pide la obra en la que se basa otra habla de las dos.
    if dicho.is_some_and(|p| p.de.is_some()) {
        return Pedida::default();
    }
    let senas = dicho.map(|p| &p.senas);
    let clase = senas.and_then(|s| s.clase).or(b.categoria);
    // «La casa de papel» no es de nadie que se llame Papel: si está en el nombre, es del nombre.
    let autor = dicho.and_then(|p| {
        let nombre = publicacion::nombre_llano(&p.nombre);
        let aparte = |quien: &&String| {
            let suyas = publicacion::nombre_llano(quien);
            // «La película, de 1975» no es de nadie.
            suyas.concat().contains(char::is_alphabetic)
                && !suyas.iter().all(|x| nombre.contains(x))
        };
        let dichos = [&p.senas.autor, &p.senas.quiza_de];
        dichos.into_iter().flatten().find(aparte).cloned()
    });
    let mut años = senas.map(|s| s.años.clone()).unwrap_or_default();
    if años.is_empty() {
        años.extend(sin_año(&solo_nombre(&b.texto), este_año()).1);
    }
    Pedida {
        clase: clase.or_else(|| de_su_formato(&b.texto)),
        autor,
        años,
    }
}

/// Sin lo que no es una obra ni lo parece: los trozos a los que les faltan otros, las tripas de un programa, y las
/// carátulas, subtítulos y enlaces que nadie ha pedido. En la lista siguen.
fn sin_sobras(mut filas: Vec<Resultado>, texto: &str) -> Vec<Resultado> {
    let pedidas = rank::palabras_clave(texto);
    let enteros = consultor::trozos_completos(&filas);
    // Aquí cada fila es de una cosa entera: un instalador y sus datos se bajan desde la lista, donde van juntos.
    let partidos: HashSet<String> = filas
        .iter()
        .filter_map(|r| piezas::trozo(&r.hit.title).filter(|t| t.con_instalador))
        .map(|t| t.de)
        .collect();
    filas.retain(|r| match piezas::trozo(&r.hit.title) {
        Some(t) => !t.con_instalador && enteros.contains(&t.de),
        // Un «.torrent» suelto sobra si está el torrent que es.
        None if obra::de_un_torrent(&r.hit.title).is_some() => {
            let solo = r.ficha.obra.as_deref();
            solo.is_none_or(|o| o.starts_with(obra::DE_TORRENT))
        }
        None => {
            r.proyecto.is_some()
                || !rank::es_suelto(&r.hit.title, &pedidas)
                    && consultor::que_suelto(r, &pedidas).is_none()
                    && piezas::instalador(&r.hit.title).is_none_or(|de| !partidos.contains(&de))
        }
    });
    filas
}

/// De dónde sale lo que se cuenta de la obra, si se cuenta algo.
fn segun(ficha: &Ficha, orden: &Entera) -> Option<(&'static str, String)> {
    if orden.familia == Familia::Serie
        && let Some(s) = &ficha.serie
    {
        return Some(("TVmaze", s.url.clone()));
    }
    if let Some(q) = &ficha.quien {
        let de = match q.tipo {
            Tipo::Artista => "MusicBrainz",
            Tipo::Cine => t!("Wikidata"),
            _ => t!("Open Library"),
        };
        return Some((de, q.url.clone()));
    }
    let id = ficha.lectura_de(orden.familia).map(|l| l.id.clone())?;
    Some((
        t!("Wikidata"),
        format!("https://www.wikidata.org/wiki/{id}"),
    ))
}

/// Cómo se enseña una copia dentro de su bloque: sin etiquetas, y el proyecto por su nombre.
fn visible(r: &Resultado) -> String {
    match &r.proyecto {
        Some(p) => p.nombre.clone(),
        None if !r.ficha.titulo.is_empty() => r.ficha.titulo.clone(),
        None => crate::obra::limpio(&r.hit.title),
    }
}

/// Un número por copia: con el más alto se queda uno. Entre vídeos, lo de siempre (`eleccion`): idioma, lo que
/// aprovecha la pantalla, tamaño razonable y quién la comparte. Entre programas, lo de la lista (`aqui`). En lo demás, la
/// puntuación. Delante de todo, lo que
/// viene como se ha escrito: «Don Quijote epub».
fn notas(
    filas: &[Resultado],
    leidos: &[Arc<Leido>],
    pedido: &consultor::Pedido<'_>,
    de_programas: &Criterio,
) -> Vec<u32> {
    let formatos = formatos_pedidos(pedido.texto);
    let criterio = eleccion::Criterio {
        idioma: pedido.filtros.idioma.clone(),
        ..eleccion::Criterio::default()
    };
    let de_video = |r: &Resultado| {
        matches!(
            r.hit.category,
            Category::Movies | Category::Tv | Category::Anime | Category::Otros
        )
    };
    let mut puestos: Vec<usize> = (0..filas.len()).collect();
    puestos.sort_by_cached_key(|&i| {
        let r = &filas[i];
        let nota = de_video(r).then(|| {
            let episodios = cuantos_episodios(leidos[i].lectura.numero);
            eleccion::nota(r, &leidos[i].publicacion, episodios, &criterio)
        });
        let como_se_pide = !formatos.is_empty() && {
            let llano = publicacion::nombre_llano(&r.hit.title);
            formatos.iter().all(|f| llano.contains(f))
        };
        (
            como_se_pide,
            // Buscando un programa, lo que nadie ha clasificado no se elige como si fuera un vídeo.
            std::cmp::Reverse(de_programas.puesto(r)),
            nota,
            (r.score * 1e6) as i64,
            r.hit.seeders,
            std::cmp::Reverse(i),
        )
    });
    let mut notas = vec![0; filas.len()];
    for (nota, i) in puestos.into_iter().enumerate() {
        notas[i] = nota as u32;
    }
    notas
}

/// Cuántos episodios trae, más o menos: lo que ocupa una temporada no es demasiado para una temporada.
fn cuantos_episodios(n: Option<Numero>) -> u64 {
    const DE_UNA_TEMPORADA: u64 = 12;
    match n {
        Some(Numero::Episodios { desde, hasta, .. } | Numero::Absoluto { desde, hasta }) => {
            u64::from(hasta.saturating_sub(desde)) + 1
        }
        Some(Numero::Temporadas { primera, ultima }) => {
            (u64::from(ultima.saturating_sub(primera)) + 1) * DE_UNA_TEMPORADA
        }
        Some(Numero::Fecha { .. }) | None => 1,
    }
}

/// ¿Va en este Mac? Solo de los juegos, los programas y los modelos, y si se sabe.
pub fn aqui(r: &Resultado, equipo: Option<Equipo>) -> Option<bool> {
    if r.hit.category != Category::Modelos {
        return crate::aqui::va_aqui(r).filter(|_| crate::aqui::es_programa(r));
    }
    let encaje = cabe::encaje(undaload_sources::explorar::Clase::Chat, r.hit.size, equipo?);
    match encaje {
        cabe::Encaje::Bien | cabe::Encaje::Justo => Some(true),
        cabe::Encaje::No => Some(false),
        cabe::Encaje::ConSuBase | cabe::Encaje::NoSeSabe => None,
    }
}

/// Sus bloques y sus filas, en el orden en que se ven.
pub(crate) fn puestos(obra: &ObraEntera) -> Vec<String> {
    let mut claves = Vec::new();
    for b in &obra.orden.bloques {
        let clave = b.clave();
        if let Cuerpo::Filas(filas) = &b.cuerpo {
            claves.extend(filas.iter().map(|f| format!("{clave}/{}", f.clave)));
        }
        claves.push(clave);
    }
    claves
}

/// Deja en su sitio lo que ya se estaba viendo: lo nuevo va detrás de lo suyo.
pub(crate) fn fijar(obra: &mut ObraEntera, vistos: &mut Vec<String>) {
    let sitio: HashMap<&str, usize> = vistos
        .iter()
        .enumerate()
        .map(|(i, c)| (c.as_str(), i))
        .collect();
    let en_su_sitio = |clave: &str| sitio.get(clave).copied().unwrap_or(usize::MAX);
    if !vistos.is_empty() {
        obra.orden
            .bloques
            .sort_by_cached_key(|b| en_su_sitio(&b.clave()));
    }
    for b in &mut obra.orden.bloques {
        let clave = b.clave();
        if let Cuerpo::Filas(filas) = &mut b.cuerpo {
            let de = |f: &Fila| format!("{clave}/{}", f.clave);
            if !vistos.is_empty() {
                filas.sort_by_cached_key(|f| en_su_sitio(&de(f)));
            }
        }
    }
    vistos.extend(
        puestos(obra)
            .into_iter()
            .filter(|c| !sitio.contains_key(c.as_str()))
            .collect::<Vec<_>>(),
    );
    obra.fija = true;
}

/// Decide una sola vez si de cada temporada se dice lo que hay o solo su número: con las que dice su ficha o, si no la hay,
/// cuando ya no se espera a nadie más.
pub(crate) fn dar_forma(obra: &mut ObraEntera, b: &mut Busqueda) {
    /// Las que caben diciendo lo que hay de cada una; una sola no se compara con nada.
    const EN_TARJETAS: std::ops::RangeInclusive<usize> = 2..=4;
    let consta = !b.fichando && b.ficha.as_ref().is_some_and(|f| f.serie.is_some());
    let cuantas = obra.temporadas().count();
    if b.en_tarjetas.is_none() && cuantas > 0 && (consta || obra.fija) {
        b.en_tarjetas = Some(EN_TARJETAS.contains(&cuantas));
    }
    obra.en_tarjetas = b.en_tarjetas;
}

/// Más que ninguna otra cosa de las que cuentan en la nota.
const DE_QUIEN_SE_DIJO: u32 = 1 << 30;

fn es_de_leer(clase: Clase) -> bool {
    matches!(clase, Clase::Libros | Clase::Comics)
}

fn firmada(f: &Fila, copias: &[Resultado], quien: &str) -> bool {
    let suyas = f.copias.iter().filter_map(|i| copias.get(*i));
    suyas
        .into_iter()
        .any(|r| crate::consejo::lo_firma(r, quien))
}

impl ObraEntera {
    /// Si se ha dicho de quién es, ¿consta que esa fila sea suya? Sin decirlo valen todas.
    pub(crate) fn es_de_quien_se_dijo(&self, f: &Fila) -> bool {
        let quien = self.de_quien.as_deref();
        quien.is_none_or(|q| firmada(f, &self.copias, q))
    }

    /// ¿Hay algo que enseñar por obra?
    pub fn sirve(&self) -> bool {
        self.orden.bloques.iter().any(|b| b.copias() > 0)
    }

    /// Los idiomas que valen: los pedidos o, si se mira solo uno, ese.
    pub fn valen(&self, vista: &Vista) -> Vec<Lengua> {
        match vista.solo {
            Some(l) => vec![l],
            None => self.pedidas.clone(),
        }
    }

    /// En qué idioma se propone una temporada.
    pub fn lengua_de(&self, t: &Temporada, vista: &Vista) -> Option<Lengua> {
        if let Some(solo) = vista.solo {
            return Some(solo);
        }
        t.mejor_lengua(&self.pedidas)
    }

    /// Qué bajar de una temporada para tener lo que falta.
    pub fn plan(&self, t: &Temporada, vista: &Vista, mio: &Mio) -> Option<Plan> {
        #[cfg(test)]
        PLANES.with(|n| n.set(n.get() + 1));
        let lengua = self.lengua_de(t, vista)?;
        let nada = BTreeSet::new();
        let ya: BTreeSet<u32> = mio
            .tengo
            .get(&t.numero)
            .unwrap_or(&nada)
            .union(mio.de_camino.get(&t.numero).unwrap_or(&nada))
            .copied()
            .collect();
        t.plan(lengua, &ya)
    }

    /// Las claves de todas las copias de la fila en la que está esa.
    pub(crate) fn las_de_su_fila(&self, clave: &str) -> Vec<String> {
        let de = |f: &Fila| -> Vec<String> {
            let suyas = f.copias.iter().filter_map(|i| self.copias.get(*i));
            suyas.map(Resultado::clave).collect()
        };
        let filas = self.orden.bloques.iter().flat_map(|b| match &b.cuerpo {
            Cuerpo::Filas(filas) => filas.as_slice(),
            Cuerpo::Temporada(_) => &[],
        });
        filas
            .map(de)
            .find(|suyas| suyas.iter().any(|c| c == clave))
            .unwrap_or_default()
    }

    /// La copia de una fila que se propone: la mejor en el idioma que vale o, si no la hay, la mejor.
    pub fn mejor_de<'a>(&'a self, f: &Fila, vista: &Vista) -> Option<&'a Resultado> {
        if !vista.puestas.is_empty() {
            let suyas = f.copias.iter().filter_map(|i| self.copias.get(*i));
            let puesta = suyas
                .into_iter()
                .find(|r| vista.puestas.contains(&r.clave()));
            if puesta.is_some() {
                return puesta;
            }
        }
        let valen = self.valen(vista);
        let i = valen
            .iter()
            .find_map(|v| f.lenguas.iter().find(|(l, _)| entera::sirve_en(*l, *v)))
            .map(|(_, i)| *i)
            .or_else(|| vista.solo.is_none().then(|| f.mejor()).flatten())?;
        self.copias.get(i)
    }

    /// Lo que se baja al pedir una fila: su mejor copia o, si viene en partes, todas.
    pub fn lo_que_se_baja(&self, f: &Fila, vista: &Vista) -> Vec<usize> {
        if !f.partes.is_empty() {
            return f.lo_que_se_baja();
        }
        let mejor = self.mejor_de(f, vista);
        let puesto = |r: &Resultado| {
            let es = |i: &&usize| self.copias.get(**i).is_some_and(|c| std::ptr::eq(c, r));
            f.copias.iter().find(es).copied()
        };
        mejor.and_then(puesto).into_iter().collect()
    }

    /// Cómo se llama la fila de esa copia, si ella sola la llena. Las de una temporada, los programas y los juegos dicen más
    /// por su cuenta: la versión, el sistema, qué capítulos son.
    pub(crate) fn nombre_de_su_fila(&self, r: &Resultado) -> Option<String> {
        // Se pregunta al pintar: sin componer la clave de cada una.
        let es = |x: &Resultado| {
            x.hit.infohash == r.hit.infohash
                && x.hit.source == r.hit.source
                && x.hit.title == r.hit.title
                && x.hit.source_url == r.hit.source_url
        };
        let cual = self.copias.iter().position(es)?;
        let (bloque, fila) = self.orden.bloques.iter().find_map(|b| match &b.cuerpo {
            Cuerpo::Filas(filas) => Some((b, filas.iter().find(|f| f.copias.contains(&cual))?)),
            Cuerpo::Temporada(_) => None,
        })?;
        let vale = matches!(
            bloque.clase,
            Clase::Peliculas
                | Clase::Discos
                | Clase::Directos
                | Clase::Recopilatorios
                | Clase::Libros
                | Clase::Audiolibros
        );
        if !vale || !fila.partes.is_empty() {
            return None;
        }
        let nombre = con_su_año(fila);
        // «The Wall», dentro de los discos de Pink Floyd, fuera de ahí no dice de quién es.
        let de_un_grupo = self.orden.familia == Familia::Artista
            && matches!(
                bloque.clase,
                Clase::Discos | Clase::Directos | Clase::Recopilatorios
            );
        let quien = &self.orden.titulo;
        let ya = |n: &str| {
            let (dicho, suyo) = (
                publicacion::nombre_llano(n),
                publicacion::nombre_llano(quien),
            );
            suyo.iter().all(|p| dicho.contains(p))
        };
        Some(if de_un_grupo && !ya(&nombre) {
            format!("{quien} - {nombre}")
        } else {
            nombre
        })
    }

    /// Las copias que se están viendo, en orden: a las que se refiere quien dice «baja la segunda».
    pub fn a_la_vista(&self, vista: &Vista) -> Vec<Resultado> {
        const CABEN: usize = 8;
        let nada = Mio::default();
        self.orden
            .bloques
            .iter()
            .flat_map(|b| -> Vec<&Resultado> {
                match &b.cuerpo {
                    Cuerpo::Temporada(t) => self
                        .plan(t, vista, &nada)
                        .and_then(|p| self.copias.get(*p.copias.first()?))
                        .into_iter()
                        .collect(),
                    Cuerpo::Filas(f) => f.iter().filter_map(|f| self.mejor_de(f, vista)).collect(),
                }
            })
            .take(CABEN)
            .cloned()
            .collect()
    }

    pub(crate) fn temporadas(&self) -> impl Iterator<Item = &Temporada> {
        self.orden.bloques.iter().filter_map(|b| match &b.cuerpo {
            Cuerpo::Temporada(t) => Some(t),
            Cuerpo::Filas(_) => None,
        })
    }

    /// Los idiomas en los que hay algo, para poder quedarse con uno.
    pub fn lenguas(&self) -> Vec<Lengua> {
        let hay: HashSet<Lengua> = self
            .orden
            .bloques
            .iter()
            .flat_map(|b| match &b.cuerpo {
                Cuerpo::Temporada(t) => t.lenguas(),
                Cuerpo::Filas(f) => f
                    .iter()
                    .flat_map(|f| f.lenguas.iter().map(|(l, _)| *l))
                    .collect(),
            })
            .collect();
        Lengua::TODAS
            .into_iter()
            .filter(|l| hay.contains(l))
            .collect()
    }
}

/// Lo que se tiene de esa obra y lo que está de camino. Mirarlo cuesta lo que haya en Descargas: se guarda hasta
/// que cambie algo.
pub fn lo_mio(s: &State, obra: &ObraEntera) -> Rc<Mio> {
    if let Some(ya) = s.enteras.mio.borrow().get(&obra.busqueda) {
        return ya.clone();
    }
    let mio = Rc::new(mirar_lo_mio(s, obra));
    s.enteras
        .mio
        .borrow_mut()
        .insert(obra.busqueda, mio.clone());
    mio
}

fn mirar_lo_mio(s: &State, obra: &ObraEntera) -> Mio {
    let mut mio = Mio {
        filas: filas_que_tengo(s, obra),
        ..Mio::default()
    };
    if obra.temporadas().next().is_none() {
        return mio;
    }
    let nombres = Nombres::nuevos(
        std::iter::once(obra.orden.titulo.as_str())
            .chain(obra.orden.nombres.iter().map(String::as_str)),
    );
    let titulo = publicacion::nombre_llano(&obra.orden.titulo);
    for f in s.filas() {
        if mio.nombre.is_none() {
            let suyo = f.titulo();
            let suyo = suyo.split(" · ").next().unwrap_or_default();
            mio.nombre = (publicacion::nombre_llano(suyo) == titulo).then(|| suyo.to_owned());
        }
        let donde = if f.terminada() {
            &mut mio.tengo
        } else {
            &mut mio.de_camino
        };
        if f.estado == EstadoDescarga::Error {
            continue;
        }
        let dentro = continuar::partes_de(s, &f);
        let mut alguna = false;
        for (serie, numero) in dentro {
            if nombres.es_uno(&publicacion::nombre_llano(&serie)) {
                alguna = true;
                apuntar(obra, numero, donde);
            }
        }
        // De un paquete que acaba de entrar aún no se sabe qué archivos trae: vale lo que dice su nombre.
        if !alguna {
            let leida = publicacion::leer(&f.nombre, true);
            if let Some(numero) = leida.numero
                && nombres.es_uno(&leida.nombre)
            {
                apuntar(obra, numero, donde);
            }
        }
    }
    // Y lo que ya había en la Biblioteca, venga de donde venga.
    for f in s
        .biblioteca
        .fichas
        .iter()
        .filter(|f| !f.e.falta && f.e.tirado == 0 && !f.adulta)
    {
        let (Some(o), Some(p)) = (&f.obra, &f.parte) else {
            continue;
        };
        if p.de_fecha || !nombres.es_uno(&publicacion::nombre_llano(&o.titulo)) {
            continue;
        }
        let (desde, hasta) = (p.desde, p.hasta);
        let numero = match p.temporada {
            Some(temporada) => Numero::Episodios {
                temporada,
                desde,
                hasta,
            },
            None => Numero::Absoluto { desde, hasta },
        };
        apuntar(obra, numero, &mut mio.tengo);
        if crate::biblioteca::avance(s, f).is_some_and(|a| a >= 1.0) {
            apuntar(obra, numero, &mut mio.vistos);
        }
    }
    mio
}

/// Qué filas de la obra se tienen ya o están de camino. Se mira cada copia, y no solo la que se propone: quien bajó
/// otra tiene la obra igual.
fn filas_que_tengo(s: &State, obra: &ObraEntera) -> HashMap<(String, String), Tenida> {
    let mut hay = HashMap::new();
    for b in &obra.orden.bloques {
        let Cuerpo::Filas(filas) = &b.cuerpo else {
            continue;
        };
        // Las series que salen de ella no se bajan desde aquí.
        if b.clase == Clase::Derivadas {
            continue;
        }
        for f in filas {
            if let Some(tenida) = en_descargas(s, obra, f) {
                hay.insert((b.clave(), f.clave.clone()), tenida);
            }
        }
    }
    for (clave, id) in en_casa(s, obra).iter() {
        hay.entry(clave.clone()).or_insert(Tenida::EnCasa(*id));
    }
    hay
}

fn en_descargas(s: &State, obra: &ObraEntera, f: &Fila) -> Option<Tenida> {
    let de = |i: &usize| s.descarga_de(obra.copias.get(*i)?);
    let dicha = |d: &crate::state::Fila| {
        if d.terminada() {
            Tenida::Entera(d.id.clone())
        } else if d.estado == EstadoDescarga::Error {
            Tenida::Parada
        } else {
            Tenida::DeCamino(d.progreso.clamp(0.0, 100.0) as u8)
        }
    };
    // Recién pedida, aún no está en la lista.
    let pidiendo = |i: &usize| {
        let Some(clave) = obra.copias.get(*i).map(Resultado::clave) else {
            return false;
        };
        s.altas.get(&clave).is_some_and(|a| a.fallo.is_none())
            || s.bajados
                .get(&clave)
                .is_some_and(|id| s.recien_pedidas.contains(id))
    };
    let se_ha_pedido = if f.partes.is_empty() {
        f.copias.iter().any(pidiendo)
    } else {
        f.partes.iter().all(|p| pidiendo(&p.copia))
    };
    if se_ha_pedido {
        return Some(Tenida::DeCamino(0));
    }
    if f.partes.is_empty() {
        let suyas: Vec<_> = f.copias.iter().filter_map(de).collect();
        // Con una entera y otra a medias, se tiene.
        return suyas
            .iter()
            .find(|d| d.terminada())
            .or_else(|| suyas.iter().find(|d| d.estado != EstadoDescarga::Error))
            .or(suyas.first())
            .map(dicha);
    }
    // De lo que viene en partes hacen falta todas: una pista no es el disco.
    let suyas: Option<Vec<_>> = f.partes.iter().map(|p| de(&p.copia)).collect();
    let suyas = suyas?;
    suyas
        .iter()
        .find(|d| !d.terminada())
        .or(suyas.first())
        .map(dicha)
}

/// Lo que hay en la Biblioteca aunque no se bajara de aquí: el mismo título, de la misma clase y, si se dice, del mismo
/// año. Recorrerla cuesta lo que tenga: se guarda hasta que cambien ella o la obra.
fn en_casa(s: &State, obra: &ObraEntera) -> Rc<EnCasa> {
    if let Some(ya) = s.enteras.en_casa.borrow().get(&obra.busqueda) {
        return ya.clone();
    }
    let hay = Rc::new(mirar_en_casa(s, obra));
    s.enteras
        .en_casa
        .borrow_mut()
        .insert(obra.busqueda, hay.clone());
    hay
}

fn mirar_en_casa(s: &State, obra: &ObraEntera) -> EnCasa {
    use crate::biblioteca::Clase as DeCasa;
    let clases = |clase: Clase| -> &[DeCasa] {
        match clase {
            Clase::Peliculas => &[DeCasa::Peliculas, DeCasa::Videos],
            Clase::Libros => &[DeCasa::Libros],
            Clase::Comics => &[DeCasa::Comics],
            Clase::Juego => &[DeCasa::Juegos],
            Clase::Programas => &[DeCasa::Programas],
            Clase::Canciones => &[DeCasa::Musica],
            _ => &[],
        }
    };
    let junto = |nombre: &str| publicacion::nombre_llano(nombre).concat();
    let titulo = junto(&obra.orden.titulo);
    // Lo que se busca, por su nombre: la Biblioteca se recorre una sola vez.
    let mut buscadas: HashMap<String, Vec<Buscada>> = HashMap::new();
    for b in obra
        .orden
        .bloques
        .iter()
        .filter(|b| !clases(b.clase).is_empty())
    {
        let Cuerpo::Filas(filas) = &b.cuerpo else {
            continue;
        };
        for f in filas {
            let suyo = junto(&f.nombre);
            // La obra pedida vale con cualquiera de sus nombres; lo demás, solo con el suyo.
            let otros = obra.orden.nombres.iter().filter(|_| suyo == titulo);
            for nombre in otros.map(|n| junto(n)).chain([suyo.clone()]) {
                let fila = (b.clase, f.año, (b.clave(), f.clave.clone()));
                buscadas.entry(nombre).or_default().push(fila);
            }
        }
    }
    let mut hay = EnCasa::new();
    if buscadas.is_empty() {
        return hay;
    }
    for x in s.biblioteca.fichas.iter() {
        if x.e.falta || x.e.tirado != 0 || x.adulta {
            continue;
        }
        let (nombre, año) = match &x.obra {
            Some(o) if o.serie => continue,
            Some(o) => (o.nombre(), o.año),
            None => (x.l.titulo.as_str(), None),
        };
        for (clase, suyo, clave) in buscadas.get(&junto(nombre)).into_iter().flatten() {
            let del_año = match (*suyo, año) {
                (Some(a), Some(b)) => a.abs_diff(b) <= 1,
                // Sin saber de cuándo son, dos películas que se llaman igual pueden ser dos.
                (Some(_), None) | (None, Some(_)) => *clase != Clase::Peliculas,
                (None, None) => true,
            };
            if del_año && clases(*clase).contains(&x.l.clase) {
                hay.entry(clave.clone()).or_insert(x.e.id);
            }
        }
    }
    hay
}

/// Apunta qué episodios de qué temporada son.
fn apuntar(obra: &ObraEntera, numero: Numero, donde: &mut Tengo) {
    match numero {
        Numero::Episodios {
            temporada,
            desde,
            hasta,
        } => donde.entry(temporada).or_default().extend(desde..=hasta),
        Numero::Temporadas { primera, ultima } => {
            for t in obra
                .temporadas()
                .filter(|t| (primera..=ultima).contains(&t.numero))
            {
                let todos = t.emitidos.iter().flatten().copied();
                donde.entry(t.numero).or_default().extend(todos);
            }
        }
        // Numeración corrida: se reparte contando los de cada temporada.
        Numero::Absoluto { desde, hasta } => {
            let mut antes = 0;
            for t in obra.temporadas().filter(|t| t.numero > 0) {
                let cuantos = t.emitidos.as_ref().map_or(0, |e| e.len() as u32);
                let suyos = (desde..=hasta).filter(|n| *n > antes && *n <= antes + cuantos);
                let suyos: Vec<u32> = suyos.map(|n| n - antes).collect();
                if !suyos.is_empty() {
                    donde.entry(t.numero).or_default().extend(suyos);
                }
                antes += cuantos;
            }
        }
        Numero::Fecha { .. } => {}
    }
}

/// Baja las copias de un plan que no estén ya en la lista, si caben todas.
pub fn bajar(s: &mut State, obra: &ObraEntera, copias: &[usize]) {
    let quedan: Vec<Resultado> = copias
        .iter()
        .filter_map(|i| obra.copias.get(*i))
        .filter(|r| {
            s.descarga_de(r).is_none() && s.altas.get(&r.clave()).is_none_or(|a| a.fallo.is_some())
        })
        .cloned()
        .collect();
    match quedan.as_slice() {
        [] => s.avisar(Tono::Bien, t!("Eso ya está en Descargas")),
        [una] => runtime::descargar(s, una),
        varias => runtime::descargar_todas(s, varias),
    }
    s.enteras.olvidar_lo_mio();
}

/// Las temporadas de las que falta algo que se puede descargar, con qué copias lo dan. `solo` es la que se ha pedido.
pub(crate) fn con_plan<'a>(
    s: &State,
    obra: &'a ObraEntera,
    solo: Option<u32>,
) -> Vec<(&'a Temporada, Plan)> {
    let (vista, mio) = (s.enteras.de(obra.busqueda), lo_mio(s, obra));
    obra.temporadas()
        .filter(|t| t.numero > 0 && solo.is_none_or(|n| n == t.numero))
        .filter_map(|t| Some((t, obra.plan(t, &vista, &mio)?)))
        .collect()
}

/// Qué copias hay que descargar para tener lo que falta de todas las temporadas, sin descargar dos veces lo mismo: con la
/// segunda solo en un paquete de las dos primeras, la primera suelta sobra.
pub(crate) fn para_tenerlas(s: &State, obra: &ObraEntera, solo: Option<u32>) -> Vec<usize> {
    let planes = con_plan(s, obra, solo);
    let mut copias: Vec<usize> = Vec::new();
    for i in planes.iter().flat_map(|(_, p)| &p.copias) {
        if !copias.contains(i) {
            copias.push(*i);
        }
    }
    // Lo que trae cada una de lo que se quiere. Un paquete que no se sabe cuánto trae la trae entera.
    let trae = |copia: usize, t: &Temporada| -> Option<BTreeSet<u32>> {
        let pieza = t.piezas.iter().find(|p| p.copia == copia)?;
        let suyos = t.trae(pieza);
        Some(if suyos.is_empty() {
            BTreeSet::from([0])
        } else {
            suyos
        })
    };
    let bytes = |i: &usize| obra.copias.get(*i).and_then(|r| r.hit.size).unwrap_or(0);
    let mut por_tirar = copias.clone();
    por_tirar.sort_by_key(bytes);
    for una in por_tirar {
        let sobra = planes.iter().all(|(t, _)| {
            let Some(suyos) = trae(una, t) else {
                return true;
            };
            let otras = copias.iter().filter(|c| **c != una);
            let de_otras: BTreeSet<u32> = otras.filter_map(|c| trae(*c, t)).flatten().collect();
            de_otras.contains(&0) || suyos.is_subset(&de_otras)
        });
        if sobra {
            copias.retain(|c| *c != una);
        }
    }
    copias
}

/// Lo que se puede hacer ahora con la obra. Es una lista cerrada, y nada se baja sin pulsarlo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Paso {
    /// Bajar una temporada entera, o lo que falta de ella.
    BajarTemporada(u32),
    /// Bajar la obra: la película, el disco, el juego.
    BajarFila(String, String),
    /// Ya se tiene o está de camino: verla, escucharla, leerla o mirar cómo va. Con su nombre.
    Abrir(Tenida, String),
    /// Seguir la serie para que lleguen los episodios nuevos.
    Seguir(String),
    /// Mirar solo lo que está en un idioma.
    Solo(Lengua),
    /// Volver a ver todos.
    Todos,
    /// Preguntar otra vez por lo que falta.
    BuscarLoQueFalta,
}

/// Los pasos que se proponen, el primero el que más falta hace.
pub fn pasos(s: &State, obra: &ObraEntera) -> Vec<Paso> {
    let vista = s.enteras.de(obra.busqueda);
    let mio = lo_mio(s, obra);
    let mut pasos = Vec::new();
    let hay_temporadas = obra.temporadas().any(|t| t.numero > 0);
    // Pedida la segunda, no se propone la primera: ni como si fuera ella ni porque ella no esté.
    let mut de_la_serie = obra
        .temporadas()
        .filter(|t| t.numero > 0 && obra.pedida.is_none_or(|n| n == t.numero));
    if !obra.orden.iguales.is_empty() {
        // Son varias cosas y no se sabe cuál se quiere: cada una lleva su botón, y arriba no se elige por nadie.
    } else if hay_temporadas {
        // Con temporadas, lo que se pide es la serie: teniéndolas todas no se propone otra cosa suya como si no se
        // tuviera nada.
        if let Some(t) = de_la_serie.find(|t| obra.plan(t, &vista, &mio).is_some()) {
            pasos.push(Paso::BajarTemporada(t.numero));
        }
    } else if let Some((bloque, fila)) = la_principal(s, obra, &vista) {
        let nombre = con_su_año(fila);
        pasos.push(match mio.filas.get(&(bloque.clone(), fila.clave.clone())) {
            Some(tenida) => Paso::Abrir(tenida.clone(), nombre),
            None => Paso::BajarFila(bloque, fila.clave.clone()),
        });
    }
    if obra.orden.familia == Familia::Serie
        && let Some(serie) = serie_que_se_sigue(obra)
        && !runtime::sigue_serie(s, &serie)
        && crate::cobertura::se_vigilan_series(s)
    {
        pasos.push(Paso::Seguir(serie));
    }
    match vista.solo {
        Some(_) => pasos.push(Paso::Todos),
        None => {
            let hay = obra.lenguas();
            if hay.len() > 1
                && let Some(l) = [Lengua::Castellano, Lengua::Latino]
                    .into_iter()
                    .find(|l| hay.contains(l))
            {
                pasos.push(Paso::Solo(l));
            }
        }
    }
    if vuelta::puede_volver(s, obra) {
        pasos.push(Paso::BuscarLoQueFalta);
    }
    pasos
}

/// La fila de la que habla el botón: la obra, se tenga o no. Que ya se haya bajado no la cambia por la siguiente.
fn la_principal<'a>(s: &State, obra: &'a ObraEntera, vista: &Vista) -> Option<(String, &'a Fila)> {
    obra.orden.bloques.iter().find_map(|b| {
        let Cuerpo::Filas(filas) = &b.cuerpo else {
            return None;
        };
        let se_puede = |f: &&Fila| obra.mejor_de(f, vista).is_some_and(Resultado::descargable);
        // Los modelos van del menor al mayor: se propone el que más gente usa de los que caben, no el más pequeño.
        let cabe = |f: &&Fila| {
            obra.mejor_de(f, vista)
                .is_some_and(|r| aqui(r, crate::explorar::equipo(s)) == Some(true))
        };
        let gente = |f: &&Fila| obra.mejor_de(f, vista).and_then(|r| r.hit.seeders);
        let el_que_cabe = (b.clase == Clase::Modelos)
            .then(|| filas.iter().filter(se_puede).filter(cabe).max_by_key(gente))
            .flatten();
        // De un libro del que se ha dicho quién lo escribe se propone el suyo, y no otro que se llame igual.
        let suya = |f: &&Fila| !es_de_leer(b.clase) || obra.es_de_quien_se_dijo(f);
        let fila = el_que_cabe.or_else(|| filas.iter().filter(suya).find(se_puede))?;
        Some((b.clave(), fila))
    })
}

/// «Metropolis (1927)»: con el mismo nombre puede haber dos.
#[must_use]
pub fn con_su_año(f: &Fila) -> String {
    match f.año {
        Some(año) if !f.nombre.contains(&año.to_string()) => format!("{} ({año})", f.nombre),
        _ => f.nombre.clone(),
    }
}

/// Con qué nombre se sigue la serie: el que usan las fuentes, que es con el que se la va a encontrar.
fn serie_que_se_sigue(obra: &ObraEntera) -> Option<String> {
    let mut votos: BTreeMap<&str, usize> = BTreeMap::new();
    for p in obra.temporadas().flat_map(|t| &t.piezas) {
        let titulo = obra.copias.get(p.copia)?.ficha.titulo.as_str();
        if !titulo.is_empty() {
            *votos.entry(titulo).or_default() += 1;
        }
    }
    votos
        .into_iter()
        .max_by_key(|(_, n)| *n)
        .map(|(t, _)| t.to_owned())
}

/// Lo que pone el botón de algo que ya se tiene: «Ver», «Escuchar», «Leer».
#[must_use]
pub fn verbo_de(s: &State, t: &Tenida) -> &'static str {
    match t {
        Tenida::DeCamino(_) => t!("Descargando"),
        Tenida::Parada => t!("Parada por un error"),
        Tenida::Entera(id) => s.fila_por_id(id).map_or(t!("Ver en Descargas"), |d| {
            como_se_abre(s, Cosa::Descarga(&d)).verbo
        }),
        Tenida::EnCasa(id) => s
            .biblioteca
            .ficha(*id)
            .map_or(t!("Ver"), |f| como_se_abre(s, Cosa::Suya(&f.e.ruta)).verbo),
    }
}

/// Abre algo que ya se tiene.
pub fn abrir(s: &mut State, t: &Tenida, tx: &mut rune::Tx) {
    match t {
        Tenida::DeCamino(_) | Tenida::Parada => s.ir_a(crate::state::Pantalla::Descargas),
        Tenida::Entera(id) => match s.fila_por_id(id) {
            Some(d) => crate::visor::abrir(s, Cosa::Descarga(&d), tx),
            None => s.ir_a(crate::state::Pantalla::Descargas),
        },
        Tenida::EnCasa(id) => crate::biblioteca::acciones::abrir(s, &[*id], tx),
    }
}

/// Hace un paso.
pub fn hacer(s: &mut State, obra: &Arc<ObraEntera>, paso: &Paso, tx: &mut rune::Tx) {
    let id = obra.busqueda;
    match paso {
        Paso::Abrir(tenida, _) => abrir(s, tenida, tx),
        Paso::BajarTemporada(n) => bajar_temporada(s, obra, *n),
        Paso::BajarFila(bloque, fila) => bajar_fila(s, obra, bloque, fila),
        Paso::Seguir(serie) => runtime::seguir_serie(s, serie.clone()),
        Paso::Solo(l) => solo_en(s, id, Some(*l)),
        Paso::Todos => solo_en(s, id, None),
        Paso::BuscarLoQueFalta => vuelta::pedir(s, obra),
    }
}

/// Baja lo que falta de una temporada.
pub fn bajar_temporada(s: &mut State, obra: &ObraEntera, numero: u32) {
    let vista = s.enteras.de(obra.busqueda);
    let mio = lo_mio(s, obra);
    let plan = obra
        .temporadas()
        .find(|t| t.numero == numero)
        .and_then(|t| obra.plan(t, &vista, &mio));
    if let Some(plan) = plan {
        bajar(s, obra, &plan.copias);
    }
}

/// Baja un episodio. Del que solo viene en un paquete se coge su archivo y nada más: nadie que pulsa un punto espera la
/// temporada entera.
pub fn bajar_episodio(s: &mut State, obra: &ObraEntera, temporada: u32, episodio: u32) {
    let vista = s.enteras.de(obra.busqueda);
    let suya = obra
        .temporadas()
        .find(|t| t.numero == temporada)
        .and_then(|t| {
            let lengua = obra.lengua_de(t, &vista)?;
            t.por_episodio(lengua).get(&episodio).copied()
        });
    match suya {
        Some((copia, true)) => bajar(s, obra, &[copia]),
        Some((copia, false)) => {
            if let Some(r) = obra.copias.get(copia) {
                crate::capitulo::pedir(s, obra, r, temporada, episodio);
            }
        }
        None => {}
    }
}

/// Baja la mejor copia de una fila o, si viene en partes, todas.
pub fn bajar_fila(s: &mut State, obra: &ObraEntera, bloque: &str, fila: &str) {
    let vista = s.enteras.de(obra.busqueda);
    let elegida = obra
        .orden
        .bloques
        .iter()
        .filter(|b| b.clave() == bloque)
        .filter_map(|b| match &b.cuerpo {
            Cuerpo::Filas(f) => f.iter().find(|f| f.clave == fila),
            Cuerpo::Temporada(_) => None,
        })
        .map(|f| obra.lo_que_se_baja(f, &vista))
        .next()
        .unwrap_or_default();
    bajar(s, obra, &elegida);
}

/// Cuánto hay de una temporada, dicho.
#[must_use]
pub fn dicho(hay: Hay) -> String {
    match hay {
        Hay::Completa => t!("Completa").to_owned(),
        Hay::Parte(n, de) => tf!("{n} de {de} episodios"),
        Hay::Paquete => t!("En un paquete").to_owned(),
        Hay::Sueltos(1) => t!("1 episodio").to_owned(),
        Hay::Sueltos(n) => tf!("{n} episodios"),
    }
}

/// Unos episodios, juntando los seguidos: «3, 7 y 9 a 12».
#[must_use]
pub fn tramos(episodios: impl IntoIterator<Item = u32>) -> String {
    let mut tramos: Vec<(u32, u32)> = Vec::new();
    for n in episodios {
        match tramos.last_mut() {
            Some((_, hasta)) if *hasta + 1 == n => *hasta = n,
            _ => tramos.push((n, n)),
        }
    }
    let partes: Vec<String> = tramos
        .into_iter()
        .flat_map(|(a, b)| match b - a {
            0 => vec![a.to_string()],
            1 => vec![a.to_string(), b.to_string()],
            _ => vec![tf!("{a} a {b}")],
        })
        .collect();
    match partes.as_slice() {
        [] => String::new(),
        [una] => una.clone(),
        [antes @ .., ultima] => tf!("{} y {ultima}", antes.join(", ")),
    }
}

/// ¿Es un bloque que se enseña abierto de entrada?
#[must_use]
pub fn de_los_suyos(bloque: &Bloque, familia: Familia) -> bool {
    match bloque.clase {
        Clase::Temporada(_) => true,
        c => match familia {
            Familia::Cine => c == Clase::Peliculas,
            Familia::Artista => matches!(c, Clase::Discos | Clase::Canciones),
            Familia::Autoria | Familia::Libro => c == Clase::Libros,
            Familia::Juego => c == Clase::Juego,
            Familia::Programa => c == Clase::Programas,
            Familia::Modelo => c == Clase::Modelos,
            Familia::Serie | Familia::Varios => false,
        },
    }
}

#[cfg(test)]
mod pruebas;
