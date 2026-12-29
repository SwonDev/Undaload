//! EPUB 2 y 3: un paquete con XHTML, su orden de lectura y su índice.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use crate::css::Hojas;
use crate::entidades;
use crate::html::{self, Entorno, Pieza, Piezas, atributo};
use crate::imagen;
use crate::modelo::{Bloque, Capitulo, Destino, Libro, Punto, Recurso, Sitio, una_linea};
use crate::obra::{Ancla, Obra};
use crate::paquete::{Paquete, junto_a};
use crate::{Falla, MAX_TEXTO, Res};

const CONTENEDOR: &str = "META-INF/container.xml";
/// Lo que va entre la ruta de una página y de dónde a dónde está en ella un dibujo suyo.
const DIBUJO: &str = "#dibujo-";
/// Los de un HTMLZ o un TXTZ, que no llevan contenedor.
const DATOS_DE_CALIBRE: &str = "metadata.opf";
const UNA_PAGINA: &str = "index.html";
const MAX_PIEZAS: usize = 20_000;
const MAX_PUNTOS: usize = 20_000;
/// Imágenes que se miden: abrir cada una cuesta.
const MAX_MEDIDAS: usize = 4000;

pub(crate) fn es(p: &mut Paquete<'_>) -> bool {
    p.tiene(CONTENEDOR)
        || p.cabeza("mimetype", 64)
            .is_ok_and(|m| m.starts_with(b"application/epub+zip"))
}

/// Lo que Calibre deja en un ZIP con los datos del libro al lado.
pub(crate) enum DeCalibre {
    /// HTMLZ: una sola página con sus imágenes.
    Pagina,
    /// TXTZ: el texto, y cómo se llama su archivo.
    Texto(String),
}

pub(crate) fn de_calibre(p: &Paquete<'_>) -> Option<DeCalibre> {
    if !p.tiene(DATOS_DE_CALIBRE) {
        return None;
    }
    if p.tiene(UNA_PAGINA) {
        return Some(DeCalibre::Pagina);
    }
    ["index.txt", "index.md"]
        .into_iter()
        .find(|n| p.tiene(n))
        .map(|n| DeCalibre::Texto(n.to_owned()))
}

/// En un HTMLZ el OPF solo trae los datos: lo que se lee es la página, y lo demás se busca por su extensión.
fn completar_htmlz(p: &Paquete<'_>, o: &mut Paquetillo) {
    o.libro.formato = "HTMLZ".to_owned();
    for nombre in p.nombres().take(MAX_PIEZAS) {
        let extension = nombre.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
        let tipo = match extension.as_deref() {
            Some("css") => "text/css",
            Some("jpg" | "jpeg" | "png" | "gif" | "webp" | "svg") => "image/",
            _ if nombre.eq_ignore_ascii_case(UNA_PAGINA) => "text/html",
            _ => continue,
        };
        let pieza = Suelta {
            ruta: nombre.to_owned(),
            tipo: tipo.to_owned(),
            propiedades: String::new(),
            relevo: None,
        };
        if o.piezas.insert(nombre.to_owned(), pieza).is_none() {
            o.orden.push(nombre.to_owned());
        }
        if tipo == "text/html" {
            o.espina = vec![nombre.to_owned()];
        }
    }
}

struct Suelta {
    ruta: String,
    tipo: String,
    propiedades: String,
    /// La que va en su lugar para quien no sepa leer esta.
    relevo: Option<String>,
}

impl Suelta {
    /// Un vídeo, un sonido o unos subtítulos.
    fn es_medio(&self) -> bool {
        self.tipo.starts_with("video/")
            || self.tipo.starts_with("audio/")
            || matches!(self.tipo.as_str(), "text/vtt" | "application/x-subrip")
    }

    /// Una página o una imagen. Lo demás (un JSON, un XML de otra cosa) no es para leerlo tal cual.
    fn se_lee(&self) -> bool {
        self.tipo.starts_with("image/")
            || self.tipo.contains("html")
            || matches!(
                self.tipo.as_str(),
                "application/x-dtbook+xml" | "text/x-oeb1-document"
            )
    }
}

/// La que se enseña donde va `id`: ella o, si no es de las que se leen, la que el libro pone en su lugar.
fn la_que_se_lee<'a>(piezas: &'a HashMap<String, Suelta>, id: &str) -> Option<&'a Suelta> {
    /// Uno que se releve a sí mismo no acabaría nunca.
    const RELEVOS: usize = 16;
    let suya = piezas.get(id)?;
    let mut va = suya;
    for _ in 0..RELEVOS {
        if va.se_lee() {
            return Some(va);
        }
        let Some(otra) = va.relevo.as_ref().and_then(|r| piezas.get(r)) else {
            break;
        };
        va = otra;
    }
    Some(suya)
}

#[derive(Default)]
struct Paquetillo {
    libro: Libro,
    piezas: HashMap<String, Suelta>,
    /// En el orden en que vienen.
    orden: Vec<String>,
    espina: Vec<String>,
    ncx: Option<String>,
    portada: Option<String>,
    /// Lo que la guía de un EPUB 2 llama principio del texto.
    texto: Option<String>,
}

pub(crate) fn leer(p: &mut Paquete<'_>) -> Res<Libro> {
    sin_drm(p)?;
    let opf = donde_esta_el_opf(p)?;
    let marcado = p.texto(&opf)?;
    let mut suyo = leer_opf(&opf, &marcado);
    if matches!(de_calibre(p), Some(DeCalibre::Pagina)) && !es(p) {
        completar_htmlz(p, &mut suyo);
    }
    let Paquetillo {
        mut libro,
        piezas,
        orden,
        espina,
        ncx,
        portada,
        texto,
    } = suyo;

    // Las imágenes, con lo que miden, y lo que se ve o se oye.
    let mut cual_es: HashMap<String, u32> = HashMap::new();
    let mut medios: HashMap<String, u32> = HashMap::new();
    for id in &orden {
        let pieza = &piezas[id];
        let n = libro.recursos.len() as u32;
        if pieza.es_medio() && p.tiene(&pieza.ruta) {
            medios.insert(pieza.ruta.to_lowercase(), n);
            libro.recursos.push(Recurso {
                nombre: pieza.ruta.clone(),
                medida: None,
            });
            continue;
        }
        if !pieza.tipo.starts_with("image/") || !p.tiene(&pieza.ruta) {
            continue;
        }
        let medida = if libro.recursos.len() < MAX_MEDIDAS {
            let cabeza = p.cabeza(&pieza.ruta, imagen::CABECERA as u64)?;
            imagen::medida(&cabeza)
        } else {
            None
        };
        if portada.as_ref() == Some(id) || pieza.propiedades.contains("cover-image") {
            libro.portada = Some(n);
        }
        cual_es.insert(pieza.ruta.to_lowercase(), n);
        libro.recursos.push(Recurso {
            nombre: pieza.ruta.clone(),
            medida,
        });
    }

    let mut hojas = Hojas::default();
    for id in &orden {
        if piezas[id].tipo == "text/css"
            && let Ok(css) = p.texto(&piezas[id].ruta)
        {
            hojas.sumar(&css);
        }
    }

    let mut anclas: Vec<Vec<Ancla>> = Vec::new();
    // De cada archivo, en qué capítulo ha quedado.
    let mut capitulo_de: HashMap<String, u32> = HashMap::new();
    let mut letras = 0;
    let mut faltan = 0;
    for id in &espina {
        let Some(pieza) = la_que_se_lee(&piezas, id) else {
            faltan += 1;
            continue;
        };
        let aqui = libro.capitulos.len() as u32;
        // A la que releva también se la puede citar.
        for suya in piezas.get(id).into_iter().chain([pieza]) {
            capitulo_de.insert(suya.ruta.to_lowercase(), aqui);
        }
        let mut obra = Obra::default();
        if let Some(n) = cual_es.get(&pieza.ruta.to_lowercase()) {
            obra.imagen(*n, String::new());
        } else {
            let Ok(marcado) = p.texto(&pieza.ruta) else {
                faltan += 1;
                continue;
            };
            letras += marcado.len();
            if letras > MAX_TEXTO * 4 {
                libro
                    .reparos
                    .push("es tan largo que se ha dejado el final fuera".to_owned());
                break;
            }
            let mut imagen = |cita: &str| {
                cual_es
                    .get(&junto_a(&pieza.ruta, cita).to_lowercase())
                    .copied()
            };
            let mut medio = |cita: &str| {
                medios
                    .get(&junto_a(&pieza.ruta, cita).to_lowercase())
                    .copied()
                    .filter(|_| !cita.is_empty())
            };
            let recursos = &mut libro.recursos;
            let mut dibujo = |suyo: Range<usize>, medida| {
                recursos.push(Recurso {
                    nombre: format!("{}{DIBUJO}{}-{}.svg", pieza.ruta, suyo.start, suyo.end),
                    medida: Some(medida),
                });
                recursos.len() as u32 - 1
            };
            let mut entorno = Entorno {
                hojas: &hojas,
                imagen: &mut imagen,
                dibujo: Some(&mut dibujo),
                medio: Some(&mut medio),
            };
            html::leer(&marcado, &mut entorno, &mut obra);
        }
        let mut obra = obra.acabar();
        if obra.bloques.is_empty() {
            continue;
        }
        resolver_despues(&mut obra.bloques, &pieza.ruta);
        libro.capitulos.push(Capitulo {
            bloques: obra.bloques,
        });
        anclas.push(obra.anclas);
    }
    if faltan > 0 {
        libro.reparos.push(match faltan {
            1 => "falta una parte que el libro dice que trae".to_owned(),
            n => format!("faltan {n} partes que el libro dice que trae"),
        });
    }
    if libro.vacio() {
        return Err(Falla::Vacio);
    }
    let sitios = Sitios::nuevos(&libro, capitulo_de, &anclas);
    sitios.resolver(&mut libro);

    let nav = orden
        .iter()
        .map(|id| &piezas[id])
        .find(|x| x.propiedades.split_whitespace().any(|p| p == "nav"));
    let mut comienzo = texto.and_then(|cita| sitios.de(&entero("", &cita)));
    if let Some(nav) = nav
        && let Ok(marcado) = p.texto(&nav.ruta)
    {
        libro.indice = de_nav(&marcado, &nav.ruta, &sitios);
        libro.formato = "EPUB 3".to_owned();
        comienzo = del_cuerpo(&marcado, &nav.ruta, &sitios).or(comienzo);
    }
    if libro.indice.is_empty()
        && let Some(ncx) = ncx
            .and_then(|id| piezas.get(&id))
            .or_else(|| piezas.values().find(|x| x.tipo.contains("dtbncx")))
        && let Ok(marcado) = p.texto(&ncx.ruta)
    {
        libro.indice = de_ncx(&marcado, &ncx.ruta, &sitios);
    }
    if libro.indice.is_empty() {
        libro.indice_de_titulos();
    }
    libro.buscar_comienzo(comienzo);
    Ok(libro)
}

/// Un dibujo escrito dentro de una página, como si fuera un archivo suelto. Nada, si `nombre` no es de uno.
pub(crate) fn dibujo_de(p: &mut Paquete<'_>, nombre: &str) -> Option<Res<Vec<u8>>> {
    const ABRE: &str = "<svg";
    let (ruta, donde) = nombre.rsplit_once(DIBUJO)?;
    let (desde, hasta) = donde.strip_suffix(".svg")?.split_once('-')?;
    let (desde, hasta): (usize, usize) = (desde.parse().ok()?, hasta.parse().ok()?);
    let marcado = match p.texto(ruta) {
        Ok(marcado) => marcado,
        Err(e) => return Some(Err(e)),
    };
    let suyo = marcado.get(desde..hasta)?.strip_prefix(ABRE)?;
    // Lo que se dice una vez para toda la página, aquí hay que repetirlo.
    let mut sale = ABRE.to_owned();
    let cabecera = &suyo[..suyo.find('>')?];
    for (falta, dice) in [
        ("xmlns=", "http://www.w3.org/2000/svg"),
        ("xmlns:xlink=", "http://www.w3.org/1999/xlink"),
    ] {
        if !cabecera.contains(falta) {
            sale.push_str(&format!(" {falta}\"{dice}\""));
        }
    }
    sale.push_str(&suyo.replace("&nbsp;", "&#160;"));
    Some(Ok(sale.into_bytes()))
}

/// La letra ofuscada no es DRM: solo evita que se copie suelta. Cualquier otra cosa cifrada, sí.
pub(crate) fn sin_drm(p: &mut Paquete<'_>) -> Res<()> {
    const DE_LETRA: [&str; 2] = [
        "http://www.idpf.org/2008/embedding",
        "http://ns.adobe.com/pdf/enc#RC",
    ];
    if p.tiene("META-INF/sinf.xml") {
        return Err(Falla::ConDrm);
    }
    if !p.tiene("META-INF/encryption.xml") {
        return Ok(());
    }
    let marcado = p.texto("META-INF/encryption.xml")?;
    let mut dentro = false;
    for pieza in Piezas::de(&marcado) {
        match pieza {
            // El método con el que se cifra la clave va en su propia etiqueta y no dice nada de los datos.
            Pieza::Abre { nombre, .. } if nombre == "encrypteddata" => dentro = true,
            Pieza::Cierra(nombre) if nombre == "encrypteddata" => dentro = false,
            Pieza::Abre {
                nombre, atributos, ..
            } if dentro && nombre == "encryptionmethod" => {
                let como = atributo(atributos, "Algorithm").unwrap_or_default();
                if !DE_LETRA.contains(&como.as_str()) {
                    return Err(Falla::ConDrm);
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Lo que el contenedor dice que hay que abrir. En un EPUB es su OPF; una partitura comprimida usa el mismo
/// contenedor para la suya.
pub(crate) fn donde_esta_el_opf(p: &mut Paquete<'_>) -> Res<String> {
    if let Ok(marcado) = p.texto(CONTENEDOR) {
        for pieza in Piezas::de(&marcado) {
            if let Pieza::Abre {
                nombre, atributos, ..
            } = pieza
                && nombre == "rootfile"
                && let Some(ruta) = atributo(atributos, "full-path")
            {
                let ruta = junto_a("", &ruta);
                if p.tiene(&ruta) {
                    return Ok(ruta);
                }
            }
        }
    }
    let suelto = p
        .nombres()
        .find(|n| n.to_ascii_lowercase().ends_with(".opf"))
        .map(str::to_owned);
    suelto.ok_or(Falla::Danado)
}

/// Las páginas que se leen, por su ruta en minúsculas.
pub(crate) fn paginas(opf: &str, marcado: &str) -> HashSet<String> {
    let suyo = leer_opf(opf, marcado);
    suyo.piezas
        .values()
        .filter(|x| x.tipo == "application/xhtml+xml" || x.tipo == "text/html")
        .filter(|x| !x.propiedades.split_whitespace().any(|p| p == "nav"))
        .map(|x| x.ruta.to_lowercase())
        .collect()
}

fn leer_opf(opf: &str, marcado: &str) -> Paquetillo {
    let mut o = Paquetillo {
        libro: Libro {
            formato: "EPUB 2".to_owned(),
            ..Libro::default()
        },
        ..Paquetillo::default()
    };
    let mut dato: Option<String> = None;
    let mut texto = String::new();
    for pieza in Piezas::de(marcado) {
        match pieza {
            Pieza::Letras(t) if dato.is_some() => entidades::poner(t, &mut texto),
            Pieza::Tal(t) if dato.is_some() => texto.push_str(t),
            Pieza::Cierra(nombre) if dato.as_deref() == Some(&nombre) => {
                dato = None;
                apuntar(&mut o.libro, &nombre, &texto);
                texto.clear();
            }
            Pieza::Abre {
                nombre,
                atributos,
                sola,
            } => {
                let dicho = |cual: &str| atributo(atributos, cual);
                match &*nombre {
                    "package" => {
                        if dicho("version").is_some_and(|v| v.starts_with('3')) {
                            o.libro.formato = "EPUB 3".to_owned();
                        }
                    }
                    "title" | "creator" | "language" | "description" | "publisher" | "date"
                        if !sola =>
                    {
                        dato = Some(nombre.into_owned());
                        texto.clear();
                    }
                    "meta" if dicho("name").as_deref() == Some("cover") => {
                        o.portada = dicho("content");
                    }
                    "item" if o.piezas.len() < MAX_PIEZAS => {
                        if let (Some(id), Some(href)) = (dicho("id"), dicho("href")) {
                            let pieza = Suelta {
                                ruta: junto_a(opf, &href),
                                tipo: dicho("media-type").unwrap_or_default().to_ascii_lowercase(),
                                propiedades: dicho("properties").unwrap_or_default(),
                                relevo: dicho("fallback"),
                            };
                            if o.piezas.insert(id.clone(), pieza).is_none() {
                                o.orden.push(id);
                            }
                        }
                    }
                    "spine" => {
                        o.ncx = dicho("toc");
                        o.libro.al_reves =
                            dicho("page-progression-direction").as_deref() == Some("rtl");
                    }
                    "reference"
                        if o.texto.is_none()
                            && dicho("type").is_some_and(|t| t.eq_ignore_ascii_case("text")) =>
                    {
                        o.texto = dicho("href").map(|cita| junto_a_su_ancla(opf, &cita));
                    }
                    "itemref" if o.espina.len() < MAX_PIEZAS => o.espina.extend(dicho("idref")),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    o
}

fn apuntar(libro: &mut Libro, que: &str, texto: &str) {
    let dicho = una_linea(texto);
    if dicho.is_empty() || dicho.len() > 20_000 {
        return;
    }
    let primero = |donde: &mut Option<String>, valor: String| {
        donde.get_or_insert(valor);
    };
    match que {
        "title" => primero(&mut libro.titulo, dicho),
        "creator" if libro.autores.len() < 50 => libro.autores.push(dicho),
        "language" => primero(&mut libro.idioma, dicho),
        "publisher" => primero(&mut libro.editorial, dicho),
        "date" => primero(&mut libro.fecha, dicho),
        // Suele traer etiquetas escritas como texto.
        "description" => primero(&mut libro.resumen, sin_etiquetas(&dicho)),
        _ => {}
    }
}

pub(crate) fn sin_etiquetas(texto: &str) -> String {
    let mut limpio = String::new();
    for pieza in Piezas::de(texto) {
        match pieza {
            Pieza::Letras(t) => entidades::poner(t, &mut limpio),
            Pieza::Tal(t) => limpio.push_str(t),
            _ => limpio.push(' '),
        }
    }
    una_linea(&limpio)
}

/// Deja en cada enlace la ruta completa de a dónde va: aún no se sabe en qué capítulo cae.
fn resolver_despues(bloques: &mut [Bloque], quien: &str) {
    for e in enlaces(bloques) {
        if let Destino::Fuera(cita) = &mut e.destino
            && !es_de_fuera(cita)
        {
            *cita = entero(quien, cita);
        }
    }
}

fn entero(quien: &str, cita: &str) -> String {
    let (ruta, ancla) = cita.split_once('#').unwrap_or((cita, ""));
    let ruta = if ruta.is_empty() {
        quien.to_owned()
    } else {
        junto_a(quien, ruta)
    };
    format!(
        "{}#{}",
        ruta.to_lowercase(),
        crate::paquete::descodificar(ancla)
    )
}

pub(crate) fn es_de_fuera(cita: &str) -> bool {
    cita.split_once(':').is_some_and(|(esquema, _)| {
        !esquema.is_empty() && esquema.bytes().all(|b| b.is_ascii_alphanumeric())
    })
}

pub(crate) fn enlaces(bloques: &mut [Bloque]) -> impl Iterator<Item = &mut crate::modelo::Enlace> {
    bloques.iter_mut().flat_map(|b| match b {
        Bloque::Parrafo(p) => p.enlaces.as_mut_slice(),
        _ => &mut [],
    })
}

/// Dónde está cada nombre del libro.
struct Sitios {
    capitulo_de: HashMap<String, u32>,
    anclas: HashMap<(u32, String), Sitio>,
    capitulos: u32,
}

impl Sitios {
    fn nuevos(libro: &Libro, capitulo_de: HashMap<String, u32>, anclas: &[Vec<Ancla>]) -> Self {
        let mut todas = HashMap::new();
        for (c, suyas) in anclas.iter().enumerate() {
            let cuantos = libro.capitulos[c].bloques.len() as u32;
            for a in suyas {
                // La que va detrás de todo señala al último.
                let bloque = a.bloque.min(cuantos.saturating_sub(1));
                let byte = if bloque == a.bloque { a.byte } else { 0 };
                todas.entry((c as u32, a.nombre.clone())).or_insert(Sitio {
                    capitulo: c as u32,
                    bloque,
                    byte,
                });
            }
        }
        Self {
            capitulo_de,
            anclas: todas,
            capitulos: libro.capitulos.len() as u32,
        }
    }

    /// De una ruta completa con su ancla, a dónde va.
    fn de(&self, entero: &str) -> Option<Sitio> {
        let (ruta, ancla) = entero.split_once('#').unwrap_or((entero, ""));
        let capitulo = *self.capitulo_de.get(ruta)?;
        let suyo = (!ancla.is_empty())
            .then(|| self.anclas.get(&(capitulo, ancla.to_owned())))
            .flatten();
        let principio = Sitio {
            capitulo: capitulo.min(self.capitulos.saturating_sub(1)),
            ..Sitio::default()
        };
        Some(suyo.copied().unwrap_or(principio))
    }

    fn resolver(&self, libro: &mut Libro) {
        for capitulo in &mut libro.capitulos {
            for bloque in &mut capitulo.bloques {
                let Bloque::Parrafo(p) = bloque else { continue };
                p.enlaces.retain_mut(|e| {
                    let Destino::Fuera(cita) = &e.destino else {
                        return true;
                    };
                    if es_de_fuera(cita) {
                        e.nota = false;
                        // Solo lo que una persona abriría: nada de «javascript:» ni «file:».
                        return ["http://", "https://", "mailto:"]
                            .iter()
                            .any(|s| cita.starts_with(s));
                    }
                    match self.de(cita) {
                        Some(sitio) => {
                            e.destino = Destino::Dentro(sitio);
                            true
                        }
                        None => false,
                    }
                });
            }
        }
    }
}

fn de_nav(marcado: &str, ruta: &str, sitios: &Sitios) -> Vec<Punto> {
    let mut indice: Vec<Punto> = Vec::new();
    let (mut dentro, mut hondo) = (false, 0_u8);
    let mut va: Option<String> = None;
    let mut texto = String::new();
    for pieza in Piezas::de(marcado) {
        match pieza {
            Pieza::Abre {
                nombre, atributos, ..
            } => match &*nombre {
                "nav" => {
                    dentro = atributo(atributos, "epub:type").is_none_or(|t| t.contains("toc"))
                        && indice.is_empty();
                }
                "ol" => hondo = hondo.saturating_add(1),
                "a" if dentro => {
                    va = atributo(atributos, "href");
                    texto.clear();
                }
                "img" if va.is_some() => {
                    texto.push_str(&atributo(atributos, "alt").unwrap_or_default());
                }
                _ => {}
            },
            Pieza::Letras(t) if va.is_some() => entidades::poner(t, &mut texto),
            Pieza::Cierra(nombre) => match &*nombre {
                "nav" => dentro = false,
                "ol" => hondo = hondo.saturating_sub(1),
                "a" => {
                    if let Some(sitio) = va.take().and_then(|c| sitios.de(&entero(ruta, &c))) {
                        punto(&mut indice, &texto, hondo.saturating_sub(1), sitio);
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
    indice
}

/// Lo que un EPUB 3 señala como el cuerpo del libro, si lo hace.
fn del_cuerpo(marcado: &str, ruta: &str, sitios: &Sitios) -> Option<Sitio> {
    Piezas::de(marcado).find_map(|pieza| {
        let Pieza::Abre {
            nombre, atributos, ..
        } = pieza
        else {
            return None;
        };
        let es = nombre == "a"
            && atributo(atributos, "epub:type")
                .is_some_and(|t| t.split_whitespace().any(|t| t == "bodymatter"));
        es.then(|| atributo(atributos, "href"))
            .flatten()
            .and_then(|cita| sitios.de(&entero(ruta, &cita)))
    })
}

/// La ruta completa de una cita, con su ancla.
fn junto_a_su_ancla(quien: &str, cita: &str) -> String {
    match cita.split_once('#') {
        Some((ruta, ancla)) => format!("{}#{ancla}", junto_a(quien, ruta)),
        None => junto_a(quien, cita),
    }
}

fn de_ncx(marcado: &str, ruta: &str, sitios: &Sitios) -> Vec<Punto> {
    let mut indice = Vec::new();
    let (mut hondo, mut etiqueta) = (0_u8, false);
    let mut texto = String::new();
    for pieza in Piezas::de(marcado) {
        match pieza {
            Pieza::Abre {
                nombre, atributos, ..
            } => match &*nombre {
                "navpoint" => hondo = hondo.saturating_add(1),
                "navlabel" => {
                    etiqueta = hondo > 0;
                    texto.clear();
                }
                "content" if hondo > 0 => {
                    if let Some(sitio) =
                        atributo(atributos, "src").and_then(|c| sitios.de(&entero(ruta, &c)))
                    {
                        punto(&mut indice, &texto, hondo - 1, sitio);
                    }
                }
                _ => {}
            },
            Pieza::Letras(t) if etiqueta => entidades::poner(t, &mut texto),
            Pieza::Cierra(nombre) => match &*nombre {
                "navpoint" => hondo = hondo.saturating_sub(1),
                "navlabel" => etiqueta = false,
                _ => {}
            },
            _ => {}
        }
    }
    indice
}

fn punto(indice: &mut Vec<Punto>, texto: &str, nivel: u8, sitio: Sitio) {
    let titulo = una_linea(texto);
    if !titulo.is_empty() && indice.len() < MAX_PUNTOS {
        indice.push(Punto {
            titulo,
            nivel: nivel.min(8),
            sitio,
        });
    }
}
