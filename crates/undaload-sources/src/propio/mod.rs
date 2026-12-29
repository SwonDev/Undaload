//! Las fuentes que añade la persona sin programar: dice una dirección y [`reconocer`] averigua cómo se busca en ella.
//!
//! De ahí sale la [`Plantilla`]. Se le pregunta dos veces, con la palabra y con otra que no existe: la lista de
//! resultados es la que cambia, y no el menú ni «lo más visto». Queda apuntado dónde está ([`Forma`]) para leer igual las
//! demás búsquedas.
//!
//! Lo que pide captcha no se rodea: se dice. Y nada de lo que llega se da por bueno: ni sus textos, ni adónde llevan sus
//! enlaces. Una definición guardada son datos: dice dónde preguntar y dónde mirar, y no se ejecuta.

#[cfg(test)]
mod cambian;
pub mod carpetas;
mod datos;
pub mod dav;
mod dc;
mod de_serie;
mod dominios;
mod dspace;
mod en_la_web;
mod ficha;
pub mod libres;
mod mudanza;
mod openapi;
mod pagina;
mod plantilla;
mod reconocer;
pub mod robots;
mod seguir;
mod vias;

pub use datos::Lugar;
pub use de_serie::de_serie;
pub use en_la_web::{EnLaWeb, Sale, enlaces_de, lo_que_sale, webs_que_salen};
pub use ficha::llegar;
pub use mudanza::{es_la_misma, se_anuncia as mudanza_anunciada};
pub use plantilla::{Plantilla, Pregunta, secreta as es_de_una_clave};
pub use reconocer::{
    Encontrada, Llegada, NoVale, Reconocida, Red, la_pinta_un_guion, por_sus_consultas, reconocer,
};
pub use seguir::siguiente;
pub use vias::mismo_sitio;

use reqwest::Url;

use crate::adaptadores::comunes;
use crate::category::Category;
use crate::hit::SearchHit;
use crate::net::Response;
use crate::source::SourceKind;
use pagina::Pagina;

/// Más no es una página de resultados.
pub const TOPE: usize = 4 * 1024 * 1024;
/// Letras que puede llevar lo que dice dónde está una lista.
const MAX_SITIO: usize = 2_000;
/// Lo que nadie ha escrito en ninguna web: con ella solo se queda lo que sale siempre.
pub const NO_EXISTE: &str = "qzxvjwkplt";

/// Con qué nombre se guarda lo que está en la red de la persona, en su Mac o en un servidor que no es una web. Es de los que
/// nunca existen (RFC 2606).
pub const EN_CASA: &str = "https://en-casa.invalid";

/// En [`SearchHit::category_code`] de los de la persona: lo que se baja está en su página, y se mira al pedirlo.
pub const EN_SU_PAGINA: &str = "en-su-pagina";

/// Uno de la persona, como se guarda. No lleva nada secreto: se puede pasar tal cual a otro Mac.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Buscador {
    pub id: String,
    pub nombre: String,
    /// La dirección con su hueco: ver [`Plantilla`].
    pub plantilla: String,
    /// Lo que se envía con ella, si es un formulario de los que envían. Entonces el hueco va aquí.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cuerpo: Option<String>,
    pub forma: Forma,
    /// No tiene búsqueda: contesta siempre con lo mismo, y se elige aquí.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub entera: bool,
    /// La dirección con la que se añadió, para reconocerla otra vez si cambia.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dicha: Option<String>,
    /// La palabra que dio resultados entonces: sirve para saber si ha dejado de ir.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub palabra: Option<String>,
    /// Dónde está de verdad, si no es una web cifrada de Internet: «http://192.168.1.5:8080», «ftp://ejemplo.org». Lo da la
    /// persona al escribir su dirección, vale solo en este Mac y para ese puerto. Lo demás se guarda como si estuviera en
    /// [`EN_CASA`], que no existe: sin este permiso no lleva a ningún sitio.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub servidor: Option<String>,
    /// Su lista no lleva los archivos, y en la página de cada uno sí están.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub en_su_pagina: bool,
    /// Su lista la pinta un guion: hay que correrlo para leerla.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pintada: bool,
    /// Lo último que se le ha arreglado sola, y cómo era antes: se puede deshacer, y se vuelve a ella si deja de ir.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cambio: Option<Box<Cambio>>,
    /// Dice que se ha mudado a otro dominio. Hasta que la persona conteste no se le pregunta nada, ni aquí ni allí.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mudanza: Option<Mudanza>,
    /// Otros buscadores de la misma web, por si la persona quería buscar en su catálogo y no en su blog.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub otras: Vec<String>,
    /// La persona ha entrado en ella: con qué está en su Llavero, no aquí.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub con_cuenta: bool,
    /// De qué es lo que da, si la persona lo ha dicho.
    #[serde(default)]
    pub categoria: Option<String>,
    #[serde(default)]
    pub apagado: bool,
}

/// Cómo contesta y dónde está la lista.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Forma {
    /// RSS o Atom.
    Canal,
    Json(datos::Lugar),
    Pagina(pagina::Lista),
    /// Carpetas a la vista: no hay una búsqueda que leer, se abren ([`carpetas::buscar`]).
    Carpetas,
}

impl Forma {
    /// ¿Es de un tamaño que se pueda guardar?
    fn cabe(&self) -> bool {
        let largos = match self {
            Self::Canal | Self::Carpetas => vec![],
            Self::Json(l) => vec![&l.lista, &l.titulo],
            Self::Pagina(l) => vec![&l.caja, &l.fila, &l.titulo],
        };
        largos.iter().all(|t| t.len() <= MAX_SITIO)
    }
}

/// A dónde dice una web que se ha mudado.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Mudanza {
    pub a: String,
    /// La persona ha dicho que se quede donde está: no se le vuelve a preguntar.
    #[serde(default)]
    pub no: bool,
}

/// Algo que se ha arreglado solo.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Cambio {
    pub que: Arreglo,
    /// Cuándo, en segundos Unix.
    pub cuando: i64,
    /// Como estaba.
    pub antes: Buscador,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Arreglo {
    /// Está en otra dirección.
    SeMudo,
    /// Su página no quiere programas, y se le pregunta por la interfaz que publica para ellos.
    PorSuInterfaz,
    /// Contesta de otra manera.
    HaCambiado,
}

/// Cómo se llaman las partes de una web al hablar y cómo suelen llamarse en su dirección.
const SE_DICEN: [(&str, &str); 8] = [
    ("libros", "book"),
    ("coleccion", "collection"),
    ("noticias", "news"),
    ("articulos", "article"),
    ("imagenes", "image"),
    ("fotos", "photo"),
    ("mapas", "map"),
    ("datos", "data"),
];

/// Los demás buscadores de una web que se apuntan con ella.
pub const MAX_OTRAS: usize = 4;

/// En qué parte de la web busca una plantilla, para decírselo a la persona: «ejemplo.org/catalogo».
#[must_use]
pub fn en_que_parte(plantilla: &str) -> String {
    let sin_nada = plantilla.split(['?', '#']).next().unwrap_or_default();
    let sitio = sin_nada.split_once("://").map_or(sin_nada, |(_, s)| s);
    let sitio = sitio.split('{').next().unwrap_or_default();
    let sitio = sitio
        .trim_start_matches("www.")
        .trim_end_matches(['/', '=']);
    crate::texto::al_derecho(sitio).chars().take(80).collect()
}

impl Buscador {
    /// De los otros buscadores de su web, el que se dice con esas palabras («el catálogo»), listo para reconocerlo: la
    /// dirección de una búsqueda ya hecha. Con uno solo, ese.
    #[must_use]
    pub fn otra_parte(&self, dicho: &str) -> Option<String> {
        let dichas: Vec<String> = crate::rank::plegar(dicho)
            .split(|c: char| !c.is_alphanumeric())
            .filter(|p| p.chars().count() > 3)
            .map(|p| p.chars().take(5).collect())
            .filter(|p: &String| !["busca", "busqu", "searc", "parte"].contains(&&**p))
            .collect();
        let casa = |o: &&String| {
            let donde = crate::rank::plegar(o);
            dichas.iter().any(|d| {
                donde.contains(&**d)
                    || SE_DICEN
                        .iter()
                        .any(|(es, en)| es.starts_with(&**d) && donde.contains(en))
            })
        };
        let suya = self.otras.iter().find(casa).or(match &self.otras[..] {
            [sola] => Some(sola),
            _ => None,
        })?;
        let suya = Plantilla::nueva(suya).ok()?;
        Some(suya.para(self.palabra.as_deref()?))
    }

    /// Uno que pregunta así y se lee así, sin nada más dicho.
    #[must_use]
    pub fn de(plantilla: impl Into<String>, forma: Forma) -> Self {
        Self {
            id: String::new(),
            nombre: String::new(),
            plantilla: plantilla.into(),
            cuerpo: None,
            forma,
            entera: false,
            dicha: None,
            palabra: None,
            servidor: None,
            en_su_pagina: false,
            pintada: false,
            cambio: None,
            mudanza: None,
            otras: Vec::new(),
            con_cuenta: false,
            categoria: None,
            apagado: false,
        }
    }

    /// ¿Vale uno que llega de otro sitio? Se guarda tal cual, pero lo pudo escribir cualquiera.
    ///
    /// # Errors
    /// Con el motivo.
    pub fn revisar(&self) -> Result<Plantilla, String> {
        if self.nombre.trim().is_empty() || self.nombre.chars().count() > 80 || !self.forma.cabe() {
            return Err("Ese buscador no está bien guardado".to_owned());
        }
        let suya = if self.entera || self.forma == Forma::Carpetas {
            Plantilla::fija(&self.plantilla)
        } else {
            Plantilla::con_cuerpo(&self.plantilla, self.cuerpo.as_deref())
        }?;
        // En la dirección con la que se añadió se entra con la cuenta: no puede ser la de otra web.
        let servidor = |u: &str| Url::parse(u).ok()?.host_str().map(str::to_owned);
        let casan = match &self.dicha {
            None => true,
            Some(d) => {
                plantilla::admitida(d).is_ok()
                    && matches!((servidor(d), servidor(&suya.para("x"))),
                    (Some(a), Some(b)) if vias::mismo_sitio(&a, &b))
            }
        };
        let otra_no_vale = |o: &String| {
            let suyo = Plantilla::nueva(o)
                .ok()
                .and_then(|o| servidor(&o.para("x")));
            !matches!((suyo, servidor(&suya.para("x"))),
                (Some(a), Some(b)) if vias::mismo_sitio(&a, &b))
        };
        if self.otras.len() > MAX_OTRAS || self.otras.iter().any(otra_no_vale) {
            return Err("Ese buscador no está bien guardado".to_owned());
        }
        if let Some(c) = &self.cambio {
            // Uno dentro de otro no acabaría nunca.
            if c.antes.cambio.is_some() {
                return Err("Ese buscador no está bien guardado".to_owned());
            }
            c.antes.revisar()?;
        }
        if !casan
            || self
                .palabra
                .as_ref()
                .is_some_and(|p| p.chars().count() > 120)
        {
            return Err("Ese buscador no está bien guardado".to_owned());
        }
        Ok(suya)
    }
}

/// ¿Dice `texto` lo buscado?
pub(crate) fn lleva(texto: &str, palabras: &[String]) -> bool {
    comunes::contiene_todos(texto, palabras)
}

const SIN_PROGRAMAS: &str = "Esa web no deja que un programa busque en ella";
const SIEMPRE_LO_MISMO: &str = "En esa web sale la misma lista se busque lo que se busque: la dirección no es la de una búsqueda";
const NO_ESTA: &str = "Esa web dice que la página de búsqueda no existe";

/// Por qué no sirve una respuesta, si no sirve.
///
/// # Errors
/// Con el motivo, para la persona.
pub fn servible(r: &Response) -> Result<(), String> {
    match r.status {
        200..=299 => Ok(()),
        401 | 407 => Err("Esa web pide entrar con una cuenta para buscar. Aquí solo valen las que buscan sin entrar".to_owned()),
        403 => Err(SIN_PROGRAMAS.to_owned()),
        429 | 503 => Err("Esa web dice que se le pregunta demasiado: prueba dentro de un rato".to_owned()),
        404 | 410 => Err(NO_ESTA.to_owned()),
        n => Err(format!("Esa web contesta con un error {n}")),
    }
}

/// Lo que trae una respuesta, ya leída.
enum Leida {
    Canal(Vec<SearchHit>),
    Json(serde_json::Value),
    Pagina(Box<Pagina>),
}

fn leer(r: &Response, direccion: &str) -> Result<Leida, String> {
    let texto = texto_de(r);
    let inicio: String = texto
        .trim_start_matches('\u{feff}')
        .trim_start()
        .chars()
        .take(2_000)
        .collect::<String>()
        .to_ascii_lowercase();
    if inicio.starts_with('{') || inicio.starts_with('[') {
        let v: serde_json::Value = serde_json::from_str(texto.trim_start_matches('\u{feff}'))
            .map_err(|_| "Lo que contesta esa web no se entiende".to_owned())?;
        // Un catálogo OPDS se lee como el de siempre, venga como venga.
        if let (Some(libros), Ok(base)) = (datos::de_opds(&v), Url::parse(direccion)) {
            let hits = libros.into_iter().filter_map(|d| del_dato(d, &base));
            return Ok(Leida::Canal(hits.collect()));
        }
        return Ok(Leida::Json(v));
    }
    if dc::lo_es(&inicio) {
        return Ok(Leida::Canal(dc::leer(&texto)));
    }
    if ["<rss", "<feed", "<rdf:rdf"]
        .iter()
        .any(|m| inicio.contains(m))
    {
        let base = Url::parse(direccion).map_err(|_| "Esa dirección no vale".to_owned())?;
        return crate::torznab::parse_feed_en(&texto, &base)
            .map(Leida::Canal)
            .map_err(|_| "Lo que contesta esa web no se entiende".to_owned());
    }
    Pagina::leer(&texto, direccion)
        .map(|p| Leida::Pagina(Box::new(p)))
        .ok_or_else(|| "Lo que contesta esa web no se entiende".to_owned())
}

/// Con el alfabeto que diga, que en webs antiguas no siempre es UTF-8.
#[must_use]
pub fn texto_de(r: &Response) -> String {
    let Err(_) = std::str::from_utf8(&r.body) else {
        return r.body_text();
    };
    let principio =
        String::from_utf8_lossy(&r.body[..r.body.len().min(2_048)]).to_ascii_lowercase();
    let tipo = r
        .header("content-type")
        .unwrap_or_default()
        .to_ascii_lowercase();
    let latino = ["iso-8859-1", "iso-8859-15", "windows-1252", "latin1"]
        .iter()
        .any(|a| tipo.contains(a) || principio.contains(a));
    if latino {
        r.body.iter().map(|b| char::from(*b)).collect()
    } else {
        r.body_text()
    }
}

/// Los que tiene que dar uno que no nombra lo buscado en ningún título.
const DAN_ALGO: usize = 3;

/// Lo que se ha encontrado al probar uno.
#[derive(Clone, Debug)]
pub struct Hallado {
    pub forma: Forma,
    /// Cómo se llama la web, si lo dice.
    pub nombre: Option<String>,
    pub resultados: Vec<SearchHit>,
}

/// Encuentra la lista de resultados comparando lo que sale con la palabra buscada y con otra que no existe. `direccion`
/// es de donde ha salido.
///
/// Lo que devuelve aún no ha pasado por el filtro: quien prueba una fuente tiene que saber cuánto se para.
///
/// # Errors
/// Con lo que pasa, para la persona.
fn encontrar(
    con: &Response,
    sin: Option<&Response>,
    direccion: &str,
    palabra: &str,
) -> Result<Hallado, String> {
    let palabras = crate::rank::palabras_clave(palabra);
    let leida = leer(con, direccion)?;
    let otra = sin.and_then(|r| leer(r, direccion).ok());
    let formas: Vec<Forma> = match &leida {
        Leida::Canal(_) => vec![Forma::Canal],
        Leida::Json(v) => datos::listas(v, &palabras)
            .into_iter()
            .map(Forma::Json)
            .collect(),
        Leida::Pagina(p) => p.listas(&palabras).into_iter().map(Forma::Pagina).collect(),
    };
    let mut siempre_igual = false;
    // Primero una que nombre lo buscado. Si no la hay, vale la de un canal o un JSON que con lo que no existe no da nada: buscan
    // de verdad, también en lo que no enseñan.
    for nombrandolo in [true, false] {
        if !nombrandolo && (matches!(leida, Leida::Pagina(_)) || otra.is_none()) {
            break;
        }
        for forma in formas.iter().filter(|f| f.cabe()) {
            let mut resultados = de(&leida, forma, direccion);
            // De una lista de dos, que lo digan ellos: el menú y el logotipo también son dos.
            let lo_dicen = resultados.iter().any(|h| lleva(&h.title, &palabras));
            if resultados.len() < DAN_ALGO && !lo_dicen {
                continue;
            }
            con_lo_que_casa(&mut resultados, &leida, forma, &palabras);
            if resultados.is_empty()
                || nombrandolo && !resultados.iter().any(|h| lleva(&h.title, &palabras))
            {
                continue;
            }
            // La que sale también con lo que no existe no es de resultados.
            let las_de_siempre = otra
                .as_ref()
                .map(|o| de(o, forma, direccion))
                .unwrap_or_default();
            if !nombrandolo && (resultados.len() < DAN_ALGO || !las_de_siempre.is_empty()) {
                continue;
            }
            let repetidas = resultados
                .iter()
                .filter(|h| {
                    las_de_siempre
                        .iter()
                        .any(|o| o.source_url == h.source_url && o.title == h.title)
                })
                .count();
            if repetidas * 2 > resultados.len() {
                siempre_igual = true;
                continue;
            }
            let nombre = match &leida {
                Leida::Pagina(p) => p.titulo.as_deref().and_then(|t| nombre_de(t, palabra)),
                _ => None,
            };
            return Ok(Hallado {
                forma: forma.clone(),
                nombre,
                resultados,
            });
        }
    }
    if let Leida::Pagina(p) = &leida {
        if p.pide_persona {
            return Err("Esa web pide demostrar que eres una persona antes de buscar. Eso no se rodea: búscalo en su página".to_owned());
        }
        if p.pide_entrar {
            return Err("Esa web pide entrar con una cuenta para buscar. Aquí solo valen las que buscan sin entrar".to_owned());
        }
    }
    Err(if siempre_igual {
        SIEMPRE_LO_MISMO.to_owned()
    } else {
        format!(
            "No se encuentra ninguna lista que hable de «{palabra}». Prueba con una palabra que dé varios resultados, o puede que esa web los pinte después, con un guion que aquí no se ejecuta"
        )
    })
}

/// «faros - Buscar - Mi Biblioteca»: lo último que no hable de la búsqueda.
fn nombre_de(titulo: &str, palabra: &str) -> Option<String> {
    let palabra = palabra.to_lowercase();
    titulo
        .split(['|', '·', '–', '—', '»', '«', ':'])
        .flat_map(|t| t.split(" - "))
        .map(str::trim)
        .filter(|t| {
            let bajo = t.to_lowercase();
            (2..=40).contains(&t.chars().count())
                && !bajo.contains(&palabra)
                && !["buscar", "search", "resultados", "results", "búsqueda"]
                    .iter()
                    .any(|b| bajo.starts_with(b))
        })
        .last()
        .map(str::to_owned)
}

/// Lo que contesta un buscador ya guardado. `direccion` es de donde ha contestado.
///
/// # Errors
/// Si ha dejado de contestar como cuando se añadió.
pub fn resultados(
    r: &Response,
    direccion: &str,
    b: &Buscador,
    texto: &str,
) -> Result<Vec<SearchHit>, NoVale> {
    leidos(r, direccion, b, texto, |hits| {
        hits.retain(crate::veto::se_admite);
        Ok(())
    })
}

/// Lo mismo de una que aún no se ha añadido: si lo que se para no es algo suelto, no vale. Se cuenta sobre lo que ha dado;
/// después de [`resultados`] ya no se sabría.
///
/// # Errors
/// Como [`resultados`], y si no se admite.
pub fn resultados_de_prueba(
    r: &Response,
    direccion: &str,
    b: &Buscador,
    texto: &str,
) -> Result<Vec<SearchHit>, NoVale> {
    leidos(r, direccion, b, texto, |hits| {
        crate::veto::repasar_la_muestra(hits).map_err(|_| NoVale::Vetada)
    })
}

fn leidos(
    r: &Response,
    direccion: &str,
    b: &Buscador,
    texto: &str,
    filtrar: impl FnOnce(&mut Vec<SearchHit>) -> Result<(), NoVale>,
) -> Result<Vec<SearchHit>, NoVale> {
    if matches!(r.status, 401 | 407) {
        return Err(NoVale::PideUsuario);
    }
    if lleva_a_entrar(direccion) {
        return Err(NoVale::PideEntrar);
    }
    servible(r)?;
    let leida = leer(r, direccion)?;
    if let Leida::Pagina(p) = &leida
        && !matches!(b.forma, Forma::Pagina(_))
    {
        return Err(if p.pide_entrar {
            NoVale::PideEntrar
        } else {
            NoVale::Cambiada
        });
    }
    if matches!((&leida, &b.forma), (Leida::Canal(_), f) if *f != Forma::Canal)
        || matches!((&leida, &b.forma), (Leida::Json(_), f) if !matches!(f, Forma::Json(_)))
    {
        return Err(NoVale::Cambiada);
    }
    let mut hits = match (&leida, &b.forma) {
        (Leida::Pagina(p), Forma::Pagina(lista)) if b.entera => {
            let palabras = crate::rank::palabras_clave(texto);
            let suyas = p.filas_que(lista, |f| lleva(&f.titulo, &palabras));
            suyas.into_iter().map(de_la_fila).collect()
        }
        _ => de(&leida, &b.forma, direccion),
    };
    con_lo_que_casa(
        &mut hits,
        &leida,
        &b.forma,
        &crate::rank::palabras_clave(texto),
    );
    if b.entera {
        let palabras = crate::rank::palabras_clave(texto);
        hits.retain(|h| lleva(&h.title, &palabras));
    }
    let categoria = b.categoria.as_deref().and_then(categoria_de);
    if let Some(categoria) = categoria {
        for h in &mut hits {
            h.category = categoria;
        }
    }
    filtrar(&mut hits)?;
    if b.en_su_pagina {
        let sin_nada = |h: &&mut SearchHit| {
            h.magnet.is_none() && h.torrent_url.is_none() && h.descarga_directa.is_none()
        };
        for h in hits.iter_mut().filter(sin_nada) {
            h.category_code = Some(EN_SU_PAGINA.to_owned());
        }
    }
    if hits.is_empty()
        && let Leida::Pagina(p) = &leida
    {
        if p.pide_persona {
            return Err(NoVale::PidePersona);
        }
        // Muchas llevan arriba dónde entrar y no dice nada. A quien ya ha entrado no se le pide: la sesión ha caducado.
        if p.pide_entrar && b.con_cuenta {
            return Err(NoVale::PideEntrar);
        }
    }
    Ok(hits)
}

/// ¿Ha mandado a la página de entrar en vez de buscar?
fn lleva_a_entrar(direccion: &str) -> bool {
    const ENTRADAS: [&str; 9] = [
        "login",
        "log-in",
        "signin",
        "sign-in",
        "sign_in",
        "entrar",
        "acceder",
        "iniciar-sesion",
        "accounts",
    ];
    Url::parse(direccion).is_ok_and(|u| {
        u.path_segments().is_some_and(|mut p| {
            p.any(|t| {
                let t = t.to_ascii_lowercase();
                let t = t.split('.').next().unwrap_or_default();
                ENTRADAS.contains(&t)
            })
        })
    })
}

/// Si lo buscado está en la fila y no en el nombre —el autor, el año—, se le añade: «Toccata · J. S. Bach». Sin eso no se
/// sabría por qué ha salido.
fn con_lo_que_casa(hits: &mut [SearchHit], leida: &Leida, forma: &Forma, palabras: &[String]) {
    let (Leida::Pagina(p), Forma::Pagina(lista)) = (leida, forma) else {
        return;
    };
    for (h, f) in hits.iter_mut().zip(p.filas(lista)) {
        if h.title == f.titulo
            && !lleva(&f.titulo, palabras)
            && let Some(donde) = f.trozos.iter().find(|t| lleva(t, palabras))
        {
            h.title = format!("{} · {donde}", f.titulo);
        }
    }
}

fn de(leida: &Leida, forma: &Forma, direccion: &str) -> Vec<SearchHit> {
    match (leida, forma) {
        (Leida::Canal(hits), Forma::Canal) => hits
            .iter()
            .cloned()
            .filter_map(del_canal)
            .take(pagina::MAX_FILAS)
            .collect(),
        (Leida::Json(v), Forma::Json(lugar)) => {
            let Ok(base) = Url::parse(direccion) else {
                return Vec::new();
            };
            datos::leer(v, lugar)
                .into_iter()
                .filter_map(|d| del_dato(d, &base))
                .collect()
        }
        (Leida::Pagina(p), Forma::Pagina(lista)) => {
            p.filas(lista).into_iter().map(de_la_fila).collect()
        }
        _ => Vec::new(),
    }
}

/// Lo de un canal pasa por lo mismo que lo demás: solo enlaces cifrados a sitios de Internet.
fn del_canal(mut h: SearchHit) -> Option<SearchHit> {
    h.source = SourceKind::Propio;
    h.title = pagina::limpio(&h.title)
        .chars()
        .take(pagina::MAX_TITULO)
        .collect();
    h.torrent_url = h.torrent_url.filter(|u| de_fuera(u));
    h.descarga_directa = h.descarga_directa.filter(|u| de_fuera(u));
    h.source_url = h.source_url.filter(|u| de_fuera(u));
    (!h.title.is_empty()
        && (h.source_url.is_some()
            || h.magnet.is_some()
            || h.torrent_url.is_some()
            || h.descarga_directa.is_some()))
    .then_some(h)
}

fn de_la_fila(f: pagina::Fila) -> SearchHit {
    let mut h = comunes::resultado(SourceKind::Propio, Category::Otros, f.titulo);
    repartir(&mut h, &f.enlaces);
    if h.magnet.is_none() && h.torrent_url.is_none() && h.descarga_directa.is_none() {
        h.descarga_directa = f.bajan.into_iter().find(|u| de_fuera(u));
    }
    h.source_url = Some(f.ficha).filter(|u| de_fuera(u));
    h.size = tamano_en(&f.texto);
    h.added = f.fecha.as_deref().and_then(comunes::fecha);
    h
}

fn del_dato(d: datos::Dato, base: &Url) -> Option<SearchHit> {
    let entero = |u: &String| {
        if u.starts_with("magnet:") {
            Some(u.clone())
        } else {
            base.join(u).ok().map(String::from).filter(|u| de_fuera(u))
        }
    };
    let mut h = comunes::resultado(SourceKind::Propio, Category::Otros, d.titulo);
    let enlaces: Vec<String> = d
        .bajadas
        .iter()
        .chain(&d.ficha)
        .filter_map(entero)
        .collect();
    repartir(&mut h, &enlaces);
    // Lo que se llama «descarga» lo es aunque no se le vea la extensión.
    if h.magnet.is_none() && h.torrent_url.is_none() && h.descarga_directa.is_none() {
        h.descarga_directa = d
            .bajadas
            .iter()
            .filter_map(entero)
            .find(|u| u.starts_with("https://"));
    }
    h.infohash = h
        .infohash
        .or_else(|| d.huella.as_deref().and_then(crate::hash::InfoHash::parse));
    h.source_url = d
        .ficha
        .as_ref()
        .and_then(entero)
        .filter(|u| u.starts_with("https://"));
    h.size = d.tamano;
    h.added = d.fecha.as_deref().and_then(comunes::fecha);
    h.seeders = d.semillas;
    h.leechers = d.sanguijuelas;
    (h.source_url.is_some()
        || h.magnet.is_some()
        || h.torrent_url.is_some()
        || h.descarga_directa.is_some()
        || h.infohash.is_some())
    .then_some(h)
}

/// Pone cada enlace donde toca: el imán, el `.torrent` o el archivo.
fn repartir(h: &mut SearchHit, enlaces: &[String]) {
    let mut archivos = Vec::new();
    for u in enlaces {
        match que_es(u) {
            Some(Enlace::Iman) if h.magnet.is_none() => {
                h.infohash = crate::magnet::parse_magnet(u).and_then(|m| m.infohash);
                h.magnet = Some(u.clone());
            }
            Some(Enlace::Torrent) if h.torrent_url.is_none() => h.torrent_url = Some(u.clone()),
            Some(Enlace::Archivo) => archivos.push(u),
            _ => {}
        }
    }
    // Con varios formatos, el que abre cualquiera.
    h.descarga_directa = archivos
        .into_iter()
        .min_by_key(|u| preferencia(u))
        .cloned()
        .or_else(|| h.descarga_directa.take());
    if h.magnet.is_some() || h.torrent_url.is_some() {
        h.descarga_directa = None;
    }
}

/// En qué formato está lo de una dirección, si es un archivo: por cómo acaba («faros.epub», «2600.epub3.images») o porque lo
/// pide («?format=epub&page=Faros»).
fn formato(url: &str) -> Option<&'static str> {
    let u = Url::parse(url).ok()?;
    let conocido = |t: &str| {
        let t = t.to_ascii_lowercase();
        let suyo = ARCHIVOS.iter().chain(&["torrent"]).find(|a| **a == t);
        // «epub3» y «epub».
        suyo.or_else(|| {
            ARCHIVOS
                .iter()
                .find(|a| t.strip_prefix(**a) == Some("3") && **a == "epub")
        })
        .copied()
    };
    let nombre = u
        .path_segments()
        .and_then(|mut p| p.next_back())
        .unwrap_or_default();
    // «/wiki/Indice:Faros.djvu» es la página de ese archivo.
    let es_de_wiki = nombre.contains(':') || nombre.to_ascii_lowercase().contains("%3a");
    let mut trozos = nombre.split('.').skip(1);
    let acaba = nombre.rsplit_once('.').and_then(|(_, e)| conocido(e));
    acaba
        .or_else(|| {
            trozos
                .find_map(conocido)
                .filter(|_| nombre.ends_with("images"))
        })
        .filter(|_| !es_de_wiki)
        .or_else(|| {
            u.query_pairs()
                .find(|(c, _)| c.eq_ignore_ascii_case("format"))
                .and_then(|(_, v)| conocido(&v))
        })
}

/// Cuánto se prefiere un formato a otro de lo mismo: menos es mejor. Un `.ps.gz` al lado de un PDF es para la imprenta.
fn preferencia(url: &str) -> usize {
    match formato(url) {
        Some("gz" | "xz" | "bz2" | "zst") => 1_000,
        otro => ARCHIVOS
            .iter()
            .position(|a| Some(*a) == otro)
            .unwrap_or(500),
    }
}

enum Enlace {
    Iman,
    Torrent,
    Archivo,
}

/// Lo que se baja, por cómo acaba.
const ARCHIVOS: [&str; 33] = [
    "epub",
    "pdf",
    "mobi",
    "azw3",
    "cbz",
    "cbr",
    "djvu",
    "zip",
    "7z",
    "rar",
    "gz",
    "xz",
    "bz2",
    "zst",
    "tar",
    "iso",
    "img",
    "dmg",
    "pkg",
    "mp3",
    "flac",
    "ogg",
    "opus",
    "m4a",
    "m4b",
    "wav",
    "mp4",
    "mkv",
    "webm",
    "avi",
    "stl",
    "gguf",
    "safetensors",
];

fn que_es(url: &str) -> Option<Enlace> {
    if url.starts_with("magnet:") {
        return crate::magnet::parse_magnet(url).map(|_| Enlace::Iman);
    }
    if !de_fuera(url) {
        return None;
    }
    match formato(url)? {
        "torrent" => Some(Enlace::Torrent),
        _ => Some(Enlace::Archivo),
    }
}

/// El primer tamaño que se lea en una fila: «… 1,5 MB …» o «… 700MB …».
fn tamano_en(texto: &str) -> Option<u64> {
    let trozos: Vec<&str> = texto.split_whitespace().take(400).collect();
    let limpio = |t: &str| t.trim_matches(|c: char| "()[],;:".contains(c)).to_owned();
    let con_letras = |t: &str| {
        t.starts_with(|c: char| c.is_ascii_digit())
            && t.ends_with(|c: char| c.is_ascii_alphabetic())
    };
    trozos.iter().enumerate().find_map(|(i, t)| {
        let t = limpio(t);
        if con_letras(&t) {
            return comunes::tamaño(&t);
        }
        let unidad = trozos.get(i + 1).map(|u| limpio(u))?;
        let numero = t.starts_with(|c: char| c.is_ascii_digit())
            && unidad.chars().all(|c| c.is_ascii_alphabetic());
        numero.then(|| comunes::tamaño(&format!("{t} {unidad}")))?
    })
}

/// La categoría con ese nombre interno.
fn categoria_de(id: &str) -> Option<Category> {
    Category::ALL.into_iter().find(|c| c.id() == id)
}

fn de_fuera(url: &str) -> bool {
    SearchHit::es_descarga_directa_valida(url) && !crate::net::url_es_local(url)
}

/// Lo que se puede bajar de la página de un resultado que no lo decía en la lista.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EnSuPagina {
    Iman(String),
    Torrent(String),
    Archivo(String),
}

/// Mira la página de un resultado. Con varios archivos distintos no se elige: podría no ser el que se ve.
///
/// # Errors
/// Si no hay nada que bajar, o no se sabe cuál.
pub fn en_su_pagina(r: &Response, direccion: &str, titulo: &str) -> Result<EnSuPagina, String> {
    servible(r)?;
    // En los OPDS que enseñan antes la ficha, el archivo va en otro catálogo.
    if let Ok(Leida::Canal(hits)) = leer(r, direccion) {
        let mut suyos = hits.into_iter().filter_map(del_canal);
        return suyos
            .find_map(|h| {
                let bajar = h.descarga_directa.map(EnSuPagina::Archivo);
                h.magnet
                    .map(EnSuPagina::Iman)
                    .or(h.torrent_url.map(EnSuPagina::Torrent))
                    .or(bajar)
            })
            .ok_or_else(|| "En su página no hay ningún archivo que descargar".to_owned());
    }
    let pagina = Pagina::leer(&texto_de(r), direccion).ok_or("Su página no se entiende")?;
    let (mut torrents, mut archivos) = (Vec::new(), Vec::new());
    let mut imagenes: Vec<(String, String)> = Vec::new();
    let dicen_bajar = pagina.dicen_bajar();
    for (url, texto) in pagina.enlaces() {
        match que_es(&url) {
            Some(Enlace::Iman) => return Ok(EnSuPagina::Iman(url)),
            Some(Enlace::Torrent) if !torrents.contains(&url) => torrents.push(url),
            otro => {
                let baja = matches!(otro, Some(Enlace::Archivo))
                    || otro.is_none() && dicen_bajar.contains(&url) && de_fuera(&url);
                if baja && !archivos.iter().any(|(u, _)| *u == url) {
                    archivos.push((url, texto));
                } else if es_imagen(&url) && !imagenes.iter().any(|(u, _)| *u == url) {
                    imagenes.push((url, texto));
                }
            }
        }
    }
    if let Some(primero) = torrents.into_iter().next() {
        return Ok(EnSuPagina::Torrent(primero));
    }
    if archivos.len() > 1 {
        let palabras = crate::rank::palabras_clave(titulo);
        let suyos: Vec<_> = archivos
            .iter()
            .filter(|(u, t)| {
                lleva(&u.replace(['-', '_', '+', '%'], " "), &palabras) || lleva(t, &palabras)
            })
            .collect();
        // Los de una sola obra se llaman igual y cambian de formato.
        let de_quien = if suyos.is_empty() {
            archivos.iter().collect()
        } else {
            suyos
        };
        let urls: Vec<&str> = de_quien.iter().map(|(u, _)| &**u).collect();
        if let Some(uno) = el_mismo_en_varios_formatos(&urls) {
            return Ok(EnSuPagina::Archivo(uno.to_owned()));
        }
        return Err(
            "En su página hay varios archivos y no se sabe cuál es: elígelo tú allí".to_owned(),
        );
    }
    match archivos.pop() {
        Some((url, _)) => Ok(EnSuPagina::Archivo(url)),
        None if !imagenes.is_empty() => {
            la_imagen(&imagenes)
                .map(EnSuPagina::Archivo)
                .ok_or_else(|| {
                    "En su página hay varias imágenes y no se sabe cuál es: elígela tú allí"
                        .to_owned()
                })
        }
        None if pagina.pide_persona => {
            Err("Su página pide demostrar que eres una persona: descárgalo desde allí".to_owned())
        }
        None if pagina.pide_entrar => {
            Err("Su página pide entrar con una cuenta para descargarlo".to_owned())
        }
        None => Err("En su página no hay ningún archivo que descargar".to_owned()),
    }
}

fn es_imagen(url: &str) -> bool {
    const DE_IMAGEN: [&str; 8] = ["jpg", "jpeg", "png", "tif", "tiff", "svg", "webp", "jp2"];
    let Ok(u) = Url::parse(url) else { return false };
    let nombre = u
        .path_segments()
        .and_then(|mut p| p.next_back())
        .unwrap_or_default();
    let acaba = nombre
        .rsplit_once('.')
        .map_or("", |(_, e)| e)
        .to_ascii_lowercase();
    de_fuera(url) && !nombre.contains(':') && DE_IMAGEN.contains(&&*acaba)
}

/// De un mapa o una foto, el original: el único que hay, o el que lo dice.
fn la_imagen(todas: &[(String, String)]) -> Option<String> {
    const LO_DICE: [&str; 9] = [
        "original",
        "full",
        "download",
        "descarg",
        "high",
        "alta",
        "master",
        "télécharg",
        "scarica",
    ];
    let dice = |(_, t): &&(String, String)| {
        let t = t.to_lowercase();
        LO_DICE.iter().any(|d| t.contains(d))
    };
    match todas {
        [una] => Some(una.0.clone()),
        varias => varias.iter().find(dice).map(|(u, _)| u.clone()),
    }
}

/// «…/downloads/7?size=medium» y «…?size=full»: el mismo, en varios tamaños. El entero.
fn en_varios_tamanos<'a>(urls: &[&'a str]) -> Option<&'a str> {
    const TAMANOS: [&str; 11] = [
        "full", "original", "large", "medium", "small", "thumb", "preview", "size", "width",
        "_800", "resol",
    ];
    let partes: Vec<(&str, String)> = urls
        .iter()
        .map(|u| u.split_once('?').map(|(a, b)| (a, b.to_lowercase())))
        .collect::<Option<_>>()?;
    let ruta = partes.first()?.0;
    let hablan = partes
        .iter()
        .any(|(_, q)| TAMANOS.iter().any(|t| q.contains(t)));
    if urls.len() < 2 || !hablan || partes.iter().any(|(r, _)| *r != ruta) {
        return None;
    }
    let puesto = |q: &str| {
        ["full", "original", "large"]
            .iter()
            .position(|t| q.contains(t))
            .unwrap_or(9)
    };
    let cual = (0..urls.len()).min_by_key(|i| puesto(&partes[*i].1))?;
    Some(urls[cual])
}

/// Si todos son lo mismo en formatos distintos, el que abre cualquiera.
fn el_mismo_en_varios_formatos<'a>(urls: &[&'a str]) -> Option<&'a str> {
    /// Cómo se llama, sin su formato. Si lo dice en la consulta, lo demás que pide.
    fn nombre(url: &str) -> String {
        let Ok(u) = Url::parse(url) else {
            return url.to_owned();
        };
        let archivo = u
            .path_segments()
            .and_then(|mut p| p.next_back())
            .unwrap_or_default();
        if archivo.contains('.') {
            return archivo.split('.').next().unwrap_or_default().to_lowercase();
        }
        let demas = u
            .query_pairs()
            .filter(|(c, _)| !c.eq_ignore_ascii_case("format"));
        demas
            .map(|(c, v)| format!("{c}={v}"))
            .collect::<Vec<_>>()
            .join("&")
            .to_lowercase()
    }
    if let Some(suyo) = en_varios_tamanos(urls) {
        return Some(suyo);
    }
    let nombres: Vec<String> = urls.iter().map(|u| nombre(u)).collect();
    let corto = nombres
        .iter()
        .min_by_key(|n| n.len())
        .filter(|n| !n.is_empty())?;
    // «tomo-1» y «tomo-11» se parecen y no son lo mismo; «2600» y «pg2600-h», sí.
    let lo_lleva = |n: &String| {
        n.match_indices(corto.as_str()).any(|(i, _)| {
            let cifra = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
            !cifra(n[..i].chars().next_back()) && !cifra(n[i + corto.len()..].chars().next())
        })
    };
    nombres
        .iter()
        .all(lo_lleva)
        .then(|| urls.iter().min_by_key(|u| (preferencia(u), u.len())))?
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Al añadir una se cuenta lo que se para antes de quitarlo; en las búsquedas solo se quita.
    #[test]
    fn una_fuente_se_juzga_por_lo_que_da_y_no_por_lo_que_queda() {
        let (malo, b) = (
            crate::veto::tests::uno_malo(),
            Buscador::de("https://ejemplo.org/rss?q={palabras+}", Forma::Canal),
        );
        let con = |buenos: usize, malos: usize| {
            let titulos = (0..buenos)
                .map(|n| format!("Faros {n}"))
                .chain((0..malos).map(|_| malo.clone()));
            let filas: String = titulos
                .enumerate()
                .map(|(n, t)| {
                    format!("<item><title>{t}</title><link>https://ejemplo.org/{n}</link></item>")
                })
                .collect();
            Response {
                status: 200,
                headers: Vec::new(),
                body: format!("<rss><channel><title>X</title>{filas}</channel></rss>").into_bytes(),
            }
        };
        let donde = "https://ejemplo.org/rss?q=faros";
        let cuantos = |r: &Response| resultados(r, donde, &b, "faros").map(|h| h.len());
        let prueba = |r: &Response| resultados_de_prueba(r, donde, &b, "faros").map(|h| h.len());
        assert_eq!(
            (cuantos(&con(4, 3)), prueba(&con(4, 3))),
            (Ok(4), Err(NoVale::Vetada))
        );
        assert_eq!((cuantos(&con(4, 1)), prueba(&con(4, 1))), (Ok(4), Ok(4)));
    }

    #[test]
    fn de_varios_formatos_de_lo_mismo_se_elige_uno() {
        let elige = |u: &[&str]| el_mismo_en_varios_formatos(u).map(str::to_owned);
        assert_eq!(
            elige(&[
                "https://a.org/x/esmond.azw3",
                "https://a.org/x/esmond_advanced.epub",
                "https://a.org/x/esmond.epub"
            ]),
            Some("https://a.org/x/esmond.epub".to_owned())
        );
        assert_eq!(
            elige(&["https://a.org/tomo-1.pdf", "https://a.org/tomo-2.pdf"]),
            None
        );
        assert_eq!(
            elige(&["https://a.org/tomo-1.pdf", "https://a.org/tomo-11.pdf"]),
            None
        );
        assert_eq!(elige(&["https://a.org/a.pdf", "https://a.org/b.pdf"]), None);
        assert_eq!(
            elige(&[
                "https://a.org/2600.epub3.images",
                "https://a.org/2600.epub.images",
                "https://a.org/c/pg2600-h.zip"
            ]),
            Some("https://a.org/2600.epub.images".to_owned())
        );
        assert_eq!(
            elige(&[
                "https://e.org/?format=mobi&page=Faros",
                "https://e.org/?format=epub&page=Faros"
            ]),
            Some("https://e.org/?format=epub&page=Faros".to_owned())
        );
        let foto = |t: &str| {
            let r = dice(&format!(
                "<a href=/m/200px-faro.jpg>200 px</a><a href=/faro.jpg>{t}</a>"
            ));
            en_su_pagina(&r, "https://a.org/ficha", "Faro")
        };
        assert_eq!(
            foto("Original file"),
            Ok(EnSuPagina::Archivo("https://a.org/faro.jpg".into()))
        );
        assert!(foto("otra").is_err());
        assert_eq!(formato("https://a.org/wiki/Indice:Faros.djvu"), None);
        assert_eq!(formato("https://a.org/x.TORRENT"), Some("torrent"));
        let r = dice(
            "<a href=/l/7.epub.images type='application/epub+zip'>EPUB</a><a href=/l/7.html type=text/html>Web</a>",
        );
        assert_eq!(
            en_su_pagina(&r, "https://a.org/l/7", "Faros"),
            Ok(EnSuPagina::Archivo("https://a.org/l/7.epub.images".into()))
        );
    }

    fn dice(cuerpo: &str) -> Response {
        Response {
            status: 200,
            headers: Vec::new(),
            body: cuerpo.as_bytes().to_vec(),
        }
    }

    fn pagina(filas: &str) -> String {
        format!(
            "<title>Resultados de faros | Mi Biblioteca</title><ul class=lo-mas-visto><li><a href=/v/1>Lo más visto de hoy, uno</a> 3 MB<li><a href=/v/2>Lo más visto de hoy, faros</a> 3 MB<li><a href=/v/3>Lo más visto de hoy, tres</a> 3 MB</ul><div class=lista>{filas}</div>"
        )
    }

    const FILAS: &str = "<div class=uno><a href=/l/1>Los faros del norte</a> <a href=/f/faros1.epub>EPUB</a> 1,5 MB</div><div class=uno><a href=/l/2>Faros del sur</a> <a href=/t/2.torrent>T</a> 700MB</div><div class=uno><a href=/l/3>Guía de faros</a></div>";

    fn plantilla() -> Plantilla {
        Plantilla::deducir("https://ejemplo.org/buscar?q=faros", "faros").expect("plantilla")
    }

    #[test]
    fn la_lista_es_la_que_cambia_con_lo_buscado() {
        let h = encontrar(
            &dice(&pagina(FILAS)),
            Some(&dice(&pagina("Nada"))),
            &plantilla().para("faros"),
            "faros",
        )
        .expect("lista");
        assert_eq!(h.nombre.as_deref(), Some("Mi Biblioteca"));
        let r = &h.resultados;
        assert_eq!(r.len(), 3);
        assert_eq!(
            r[0].descarga_directa.as_deref(),
            Some("https://ejemplo.org/f/faros1.epub")
        );
        assert_eq!(r[0].size, Some(1_572_864));
        assert_eq!(
            (r[1].torrent_url.as_deref(), &r[1].descarga_directa),
            (Some("https://ejemplo.org/t/2.torrent"), &None)
        );
        assert_eq!(r[1].size, Some(734_003_200));
        assert!(
            r[2].magnet.is_none() && r[2].source_url.as_deref() == Some("https://ejemplo.org/l/3")
        );
        assert!(r.iter().all(|h| h.source == SourceKind::Propio));

        // Guardado, lee otra búsqueda igual, con la categoría que se le dijo.
        let b = Buscador {
            id: "b1".into(),
            nombre: "Mi Biblioteca".into(),
            categoria: Some(Category::Libros.id().into()),
            ..Buscador::de(plantilla().texto(), h.forma)
        };
        let otra = pagina("<div class=uno><a href=/l/9>Mapas del mar</a></div>");
        let r = resultados(
            &dice(&otra),
            "https://ejemplo.org/buscar?q=mapas",
            &b,
            "mapas",
        )
        .expect("lee");
        assert_eq!(
            (r.len(), &*r[0].title, r[0].category),
            (1, "Mapas del mar", Category::Libros)
        );
        assert!(
            resultados(
                &dice(&pagina("Nada")),
                "https://ejemplo.org/buscar?q=mapas",
                &b,
                "mapas"
            )
            .expect("vacía")
            .is_empty()
        );
        let guardado = serde_json::to_string(&b).expect("guardar");
        assert_eq!(
            serde_json::from_str::<Buscador>(&guardado).expect("leer"),
            b
        );
        assert!(b.revisar().is_ok());
    }

    #[test]
    fn lo_que_sale_siempre_no_es_un_resultado() {
        let fija = pagina(FILAS);
        let error = encontrar(
            &dice(&fija),
            Some(&dice(&fija)),
            &plantilla().para("faros"),
            "faros",
        )
        .expect_err("no");
        assert!(error.contains("sale la misma lista"), "{error}");
        let error = encontrar(
            &dice(&pagina("")),
            None,
            &plantilla().para("faros"),
            "pulpos",
        )
        .expect_err("no");
        assert!(error.contains("«pulpos»"), "{error}");
    }

    #[test]
    fn lo_que_no_se_puede_se_dice() {
        for (cuerpo, motivo) in [
            ("<form><input type=password></form>", "con una cuenta"),
            ("<div class=g-recaptcha></div>", "eres una persona"),
            ("<p>nada</p>", "«faros»"),
            ("{roto", "no se entiende"),
        ] {
            let error = encontrar(&dice(cuerpo), None, &plantilla().para("faros"), "faros")
                .expect_err(cuerpo);
            assert!(error.contains(motivo), "{cuerpo}: {error}");
        }
        for (estado, motivo) in [
            (401, "cuenta"),
            (403, "no deja"),
            (404, "no existe"),
            (500, "error 500"),
        ] {
            let r = Response {
                status: estado,
                ..dice("")
            };
            assert!(servible(&r).is_err_and(|e| e.contains(motivo)));
        }
    }

    #[test]
    fn tambien_los_canales_y_el_json() {
        let canal = r#"<?xml version="1.0"?><rss><channel><title>C</title><item><title>Faros en la radio</title><link>https://ejemplo.org/1</link><enclosure url="https://ejemplo.org/1.mp3" type="audio/mpeg" length="9"/></item><item><title>Faros en casa</title><link>http://192.168.1.1/x</link></item></channel></rss>"#;
        let vacio = "<rss><channel><title>C</title></channel></rss>";
        let h = encontrar(
            &dice(canal),
            Some(&dice(vacio)),
            &plantilla().para("faros"),
            "faros",
        )
        .expect("canal");
        assert_eq!(h.forma, Forma::Canal);
        assert_eq!(h.resultados.len(), 1, "el de casa no: {:?}", h.resultados);
        assert_eq!(
            h.resultados[0].descarga_directa.as_deref(),
            Some("https://ejemplo.org/1.mp3")
        );

        let json = r#"{"total":2,"hits":[{"name":"Faros","url":"/l/1","infohash":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","size":10},{"name":"Más faros","download":"https://ejemplo.org/baja?id=2","url":"/l/2"}]}"#;
        let h = encontrar(
            &dice(json),
            Some(&dice(r#"{"total":0,"hits":[]}"#)),
            &plantilla().para("faros"),
            "faros",
        )
        .expect("json");
        assert!(h.resultados[0].infohash.is_some() && h.resultados[0].size == Some(10));
        assert_eq!(
            h.resultados[1].descarga_directa.as_deref(),
            Some("https://ejemplo.org/baja?id=2")
        );
        assert_eq!(
            h.resultados[1].source_url.as_deref(),
            Some("https://ejemplo.org/l/2")
        );
    }

    #[test]
    fn un_canal_enorme_se_corta_como_lo_demas() {
        let largo = "faros ".repeat(200);
        let entradas: String = (0..400)
            .map(|n| {
                format!("<item><title>{largo}</title><link>https://ejemplo.org/{n}</link></item>")
            })
            .collect();
        let canal = format!("<rss><channel><title>C</title>{entradas}</channel></rss>");
        let h = encontrar(&dice(&canal), None, &plantilla().para("faros"), "faros").expect("canal");
        assert_eq!(h.resultados.len(), pagina::MAX_FILAS);
        let letras = h.resultados.iter().map(|h| h.title.chars().count());
        assert_eq!(letras.max(), Some(pagina::MAX_TITULO));
    }

    #[test]
    fn un_buscador_que_no_nombra_lo_buscado_vale_si_con_otra_cosa_no_da_nada() {
        let con = r#"{"results":[{"key":1,"scientificName":"Vanessa atalanta","references":"https://ejemplo.org/1","doi":"10.5061/dryad.a1"},
            {"key":2,"scientificName":"Pieris rapae","doi":"doi:10.5061/dryad.a2"},{"key":3,"scientificName":"Aglais io","doi":"https://doi.org/10.5061/dryad.a3"}]}"#;
        let ver = |sin: &str| {
            encontrar(
                &dice(con),
                Some(&dice(sin)),
                "https://ejemplo.org/b?q=mariposa",
                "mariposa",
            )
        };
        let h = ver(r#"{"results":[]}"#).expect("busca de verdad");
        assert_eq!(h.resultados[1].title, "Pieris rapae");
        assert_eq!(
            h.resultados[1].source_url.as_deref(),
            Some("https://doi.org/10.5061/dryad.a2")
        );
        // Si da lo mismo, u otra cosa, no se sabe que busque.
        assert!(ver(con).is_err());
        assert!(encontrar(&dice(con), None, "https://ejemplo.org/b", "mariposa").is_err());
    }

    #[test]
    fn del_mismo_en_varios_tamanos_se_coge_el_entero() {
        let de = |fin: &str| format!("https://a.org/downloads/7?id=image_{fin}");
        let (a, b, c) = (de("access_800"), de("access_full"), de("primary"));
        assert_eq!(el_mismo_en_varios_formatos(&[&a, &b, &c]), Some(&*b));
        // Dos que solo se distinguen en un número no se sabe si son el mismo.
        assert_eq!(
            en_varios_tamanos(&["https://a.org/ver?id=1", "https://a.org/ver?id=2"]),
            None
        );
    }

    #[test]
    fn se_pasa_a_otra_parte_de_la_misma_web_por_como_se_dice() {
        let con = |otras: &[&str]| Buscador {
            nombre: "Costas".into(),
            palabra: Some("faros".into()),
            otras: otras.iter().map(|o| (*o).to_owned()).collect(),
            ..Buscador::de("https://ejemplo.org/blog?s={palabras+}", Forma::Canal)
        };
        let b = con(&[
            "https://ejemplo.org/catalog?q={palabras+}",
            "https://libros.ejemplo.org/ebooks/{palabras}",
        ]);
        assert!(b.revisar().is_ok());
        let parte = |dicho: &str| b.otra_parte(dicho);
        let catalogo = Some("https://ejemplo.org/catalog?q=faros".to_owned());
        assert_eq!(parte("busca en el catálogo"), catalogo);
        assert_eq!(
            parte("en los libros"),
            Some("https://libros.ejemplo.org/ebooks/faros".into())
        );
        assert_eq!(parte("busca en la fonoteca"), None);
        let sola = con(&["https://ejemplo.org/catalog?q={palabras+}"]);
        assert_eq!(sola.otra_parte("en el otro sitio"), catalogo);
        // Una que llega de otro Mac no puede llevar dentro la dirección de otra web.
        assert!(
            con(&["https://otra.net/catalog?q={palabras+}"])
                .revisar()
                .is_err()
        );
    }

    #[test]
    fn en_la_pagina_de_uno_se_coge_lo_suyo_o_nada() {
        let mirar =
            |html: &str| en_su_pagina(&dice(html), "https://ejemplo.org/l/3", "Guía de faros");
        assert_eq!(
            mirar("<a href=/a.pdf>Bases</a><a href=/x.torrent>T</a>"),
            Ok(EnSuPagina::Torrent("https://ejemplo.org/x.torrent".into()))
        );
        assert_eq!(
            mirar("<a href=/a.pdf>PDF</a><a href=/a.pdf>otra vez</a>"),
            Ok(EnSuPagina::Archivo("https://ejemplo.org/a.pdf".into()))
        );
        assert_eq!(
            mirar("<a href=/bases.pdf>Bases</a><a href=/guia-de-faros.pdf>PDF</a>"),
            Ok(EnSuPagina::Archivo(
                "https://ejemplo.org/guia-de-faros.pdf".into()
            ))
        );
        assert!(
            mirar("<a href=/a.pdf>A</a><a href=/b.pdf>B</a>").is_err_and(|e| e.contains("varios"))
        );
        assert!(
            mirar("<a href=http://192.168.1.1/a.pdf>A</a>")
                .is_err_and(|e| e.contains("ningún archivo"))
        );
        assert!(mirar("<input type=password>").is_err_and(|e| e.contains("cuenta")));
    }

    #[test]
    fn uno_de_otro_mac_se_revisa() {
        let bueno = Buscador {
            id: "x".into(),
            nombre: "Uno".into(),
            ..Buscador::de("https://a.org/?q={palabras}", Forma::Canal)
        };
        assert!(bueno.revisar().is_ok());
        for malo in [
            Buscador {
                plantilla: "http://a.org/?q={palabras}".into(),
                ..bueno.clone()
            },
            Buscador {
                plantilla: "https://192.168.1.1/?q={palabras}".into(),
                ..bueno.clone()
            },
            // Se busca en una y se entraría en otra.
            Buscador {
                dicha: Some("https://malo.example/entrar".into()),
                ..bueno.clone()
            },
            Buscador {
                nombre: " ".into(),
                ..bueno.clone()
            },
            Buscador {
                forma: Forma::Json(datos::Lugar {
                    lista: "x".repeat(5_000),
                    titulo: String::new(),
                }),
                ..bueno
            },
        ] {
            assert!(malo.revisar().is_err(), "{malo:?}");
        }
    }
}
