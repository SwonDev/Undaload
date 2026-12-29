//! Una lista repetida dentro de una página: dónde está y qué trae cada fila.
//!
//! El HTML lo escribe cualquiera y casi nunca está bien cerrado. Se lee como un árbol sencillo, con topes, sin ejecutar
//! nada y sin pedir nada más: ni estilos, ni imágenes, ni guiones.

use std::collections::{HashMap, HashSet};

use reqwest::Url;

use crate::texto::desescapar;

/// Elementos que se leen como mucho; una página de resultados no llega a la décima parte.
const MAX_ELEMENTOS: usize = 40_000;
const MAX_HONDO: usize = 60;
/// Filas que se cogen de una lista.
pub(super) const MAX_FILAS: usize = 300;
/// Con menos no se distingue una lista de un adorno que se repite.
const MIN_FILAS: usize = 2;
pub(super) const MAX_TITULO: usize = 300;
/// Delante del camino hasta el título, cuando no es un enlace. Sin camino, es lo primero que pone la fila.
const SIN_ENLACE: &str = "=";

/// Cómo se reconoce la lista otra vez: la caja, sus filas y dónde lleva cada una su título.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Lista {
    pub caja: String,
    pub fila: String,
    pub titulo: String,
}

/// Una fila, tal como viene.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fila {
    pub titulo: String,
    /// Adónde lleva el título.
    pub ficha: String,
    /// Todos los enlaces que lleva, con el suyo delante.
    pub enlaces: Vec<String>,
    /// Lo que pone, para buscar el tamaño y la fecha.
    pub texto: String,
    pub fecha: Option<String>,
    /// Lo que pone, trozo a trozo.
    pub trozos: Vec<String>,
    /// Los enlaces que dicen ser el archivo, aunque su dirección no lo parezca.
    pub bajan: Vec<String>,
}

#[derive(Debug, Default)]
struct Elemento {
    etiqueta: String,
    firma: String,
    /// `href`, `title` y `datetime`, si los lleva.
    href: Option<String>,
    rotulo: Option<String>,
    fecha: Option<String>,
    /// Lo que se diría de una imagen, o de un enlace sin letras.
    alt: Option<String>,
    /// El enlace dice que es un archivo: por su tipo, o porque se baja al pulsarlo.
    baja: bool,
    padre: usize,
    /// Hasta qué elemento llegan los que lleva dentro.
    fin: usize,
    texto: String,
}

/// Una página leída.
#[derive(Debug)]
pub(super) struct Pagina {
    base: Url,
    elementos: Vec<Elemento>,
    pub titulo: Option<String>,
    /// Pide una contraseña en algún sitio.
    pub pide_entrar: bool,
    /// Lleva dentro una comprobación de que se es una persona.
    pub pide_persona: bool,
}

/// No se cierran.
const SUELTAS: [&str; 14] = [
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];
/// Lo de dentro no es texto que se vea.
const MUDAS: [&str; 6] = ["script", "style", "noscript", "template", "svg", "textarea"];
/// Se cierran solas al empezar otra igual.
const SE_CIERRAN: [&str; 7] = ["li", "tr", "td", "th", "p", "dt", "dd"];

impl Pagina {
    pub(super) fn leer(html: &str, direccion: &str) -> Option<Self> {
        let mut pagina = Self {
            base: Url::parse(direccion).ok()?,
            elementos: vec![Elemento {
                etiqueta: "html".to_owned(),
                ..Elemento::default()
            }],
            titulo: None,
            pide_entrar: false,
            pide_persona: false,
        };
        let mut abiertos = vec![0_usize];
        let mut resto = html;
        while let Some(i) = resto.find('<') {
            if pagina.elementos.len() >= MAX_ELEMENTOS {
                break;
            }
            pagina.escribir(&abiertos, &resto[..i]);
            resto = &resto[i..];
            if let Some(r) = resto.strip_prefix("<!--") {
                resto = r.find("-->").map_or("", |f| &r[f + 3..]);
                continue;
            }
            let Some((marca, sigue)) = Marca::leer(resto) else {
                // Un «<» suelto es texto.
                pagina.escribir(&abiertos, "<");
                resto = &resto[1..];
                continue;
            };
            resto = sigue;
            if marca.cierra {
                if let Some(n) = abiertos
                    .iter()
                    .rposition(|e| pagina.elementos[*e].etiqueta == marca.etiqueta)
                    && n > 0
                {
                    pagina.cerrar(&mut abiertos, n);
                }
                continue;
            }
            if marca.etiqueta == "title" && pagina.titulo.is_none() {
                let fin = resto.find("</").unwrap_or(resto.len());
                pagina.titulo = Some(limpio(&resto[..fin])).filter(|t| !t.is_empty());
                resto = &resto[fin..];
                continue;
            }
            pagina.pide_persona |= marca.comprueba_que_es_una_persona();
            if MUDAS.contains(&&*marca.etiqueta) {
                resto = tras_el_cierre(resto, &marca.etiqueta);
                continue;
            }
            pagina.pide_entrar |= marca.etiqueta == "input"
                && marca
                    .valor("type")
                    .is_some_and(|t| t.eq_ignore_ascii_case("password"));
            if marca.etiqueta == "base"
                && let Some(base) = marca.valor("href").and_then(|h| pagina.base.join(&h).ok())
            {
                pagina.base = base;
            }
            if SE_CIERRAN.contains(&&*marca.etiqueta)
                && let Some(n) = pagina.la_que_se_cierra(&abiertos, &marca.etiqueta)
            {
                pagina.cerrar(&mut abiertos, n);
            }
            let padre = *abiertos.last().unwrap_or(&0);
            let nuevo = pagina.elementos.len();
            let queda =
                !marca.sola && !SUELTAS.contains(&&*marca.etiqueta) && abiertos.len() < MAX_HONDO;
            pagina.elementos.push(Elemento {
                firma: marca.firma(),
                href: (marca.etiqueta == "a")
                    .then(|| marca.valor("href"))
                    .flatten(),
                rotulo: marca.valor("title"),
                fecha: (marca.etiqueta == "time")
                    .then(|| marca.valor("datetime"))
                    .flatten(),
                alt: match &*marca.etiqueta {
                    "img" => marca.valor("alt"),
                    "a" => marca.valor("aria-label"),
                    _ => None,
                },
                baja: marca.etiqueta == "a" && marca.dice_que_baja(),
                etiqueta: marca.etiqueta,
                padre,
                fin: nuevo + 1,
                texto: String::new(),
            });
            if queda {
                abiertos.push(nuevo);
            }
        }
        pagina.escribir(&abiertos, resto);
        pagina.cerrar(&mut abiertos, 0);
        Some(pagina)
    }

    fn escribir(&mut self, abiertos: &[usize], texto: &str) {
        if let Some(e) = abiertos.last()
            && !texto.trim().is_empty()
            && self.elementos.len() < MAX_ELEMENTOS
        {
            // En cada uno, solo lo suyo: lo de dentro se junta al leer la fila, por orden.
            let e = *e;
            let suyo = self.elementos.len();
            self.elementos.push(Elemento {
                padre: e,
                fin: suyo + 1,
                texto: texto.to_owned(),
                ..Elemento::default()
            });
        }
    }

    fn cerrar(&mut self, abiertos: &mut Vec<usize>, desde: usize) {
        let fin = self.elementos.len();
        for e in abiertos.drain(desde..) {
            self.elementos[e].fin = fin;
        }
    }

    /// Una fila sin cerrar, si no hay otra lista abierta en medio.
    fn la_que_se_cierra(&self, abiertos: &[usize], etiqueta: &str) -> Option<usize> {
        let limites: &[&str] = match etiqueta {
            "li" => &["ul", "ol"],
            "tr" | "td" | "th" => &["table"],
            _ => &["dl", "div", "section", "article"],
        };
        for (n, e) in abiertos.iter().enumerate().rev() {
            let suya = &*self.elementos[*e].etiqueta;
            if suya == etiqueta || matches!((etiqueta, suya), ("td", "th") | ("th", "td")) {
                return Some(n);
            }
            if limites.contains(&suya) || (etiqueta != "tr" && suya == "tr") {
                return None;
            }
        }
        None
    }

    /// Lo que se lee en un enlace. Si solo lleva una imagen, lo que se diría de ella.
    fn texto_del_enlace(&self, e: usize) -> String {
        let escrito = self.texto_de(e);
        if !escrito.is_empty() {
            return escrito;
        }
        let mut dentro = self.elementos[e..self.elementos[e].fin].iter();
        dentro
            .find_map(|h| h.alt.as_deref().map(limpio).filter(|t| !t.is_empty()))
            .unwrap_or_default()
    }

    fn trozos(&self, e: usize) -> Vec<String> {
        self.elementos[e..self.elementos[e].fin]
            .iter()
            .filter(|h| !h.texto.is_empty())
            .map(|h| limpio(&h.texto).chars().take(80).collect::<String>())
            .filter(|t| !t.is_empty())
            .take(40)
            .collect()
    }

    fn texto_de(&self, e: usize) -> String {
        let mut todo = String::new();
        for hijo in &self.elementos[e..self.elementos[e].fin] {
            if !hijo.texto.is_empty() {
                todo.push_str(&hijo.texto);
            }
            if matches!(
                &*hijo.etiqueta,
                "td" | "th" | "li" | "div" | "p" | "br" | "span"
            ) {
                todo.push(' ');
            }
        }
        limpio(&todo)
    }

    /// Las listas que hay, la que más parece de resultados delante. `palabras` son las que se han buscado.
    pub(super) fn listas(&self, palabras: &[String]) -> Vec<Lista> {
        // Los hijos de cada caja, por su forma.
        let mut grupos: HashMap<(usize, &str), Vec<usize>> = HashMap::new();
        for (n, e) in self.elementos.iter().enumerate().skip(1) {
            if !e.etiqueta.is_empty() {
                grupos.entry((e.padre, &e.firma)).or_default().push(n);
            }
        }
        let mut hallados: Vec<(f32, usize, Lista)> = Vec::new();
        for ((padre, firma), filas) in grupos {
            if filas.len() < MIN_FILAS {
                continue;
            }
            // Dónde lleva el título la mayoría: el enlace con más texto, y mejor si es un encabezado.
            let mut formas: HashMap<String, usize> = HashMap::new();
            for fila in filas.iter().take(MAX_FILAS) {
                if let Some(a) = self.mejor_enlace(*fila) {
                    *formas.entry(self.camino(*fila, a)).or_default() += 1;
                }
            }
            let Some((titulo, _)) = formas
                .into_iter()
                .max_by(|a, b| (a.1, &b.0).cmp(&(b.1, &a.0)))
            else {
                continue;
            };
            let mut lista = Lista {
                caja: self.elementos[padre].firma.clone(),
                fila: firma.to_owned(),
                titulo,
            };
            let leer = |lista: &Lista| -> Vec<Fila> {
                filas
                    .iter()
                    .filter_map(|f| self.fila(*f, &lista.titulo))
                    .collect()
            };
            let mut leidas = leer(&lista);
            // Si muchas se llaman igual («Más información», «PDF», la licencia), el nombre no va en el enlace.
            let nombres: HashSet<&str> = leidas.iter().map(|f| &*f.titulo).collect();
            // O no lo dice: pone la propia dirección.
            let direcciones = nombres.iter().filter(|n| n.starts_with("http")).count();
            let repetidos = leidas.len() > 2 && nombres.len() * 3 < leidas.len() * 2
                || direcciones * 2 > leidas.len();
            let sin_encabezar = !lista
                .titulo
                .split(['>', '.'])
                .any(|t| ["h1", "h2", "h3", "h4", "h5", "title", "titulo"].contains(&t));
            if let Some(suyo) = self.titulo_sin_enlace(&filas).filter(|_| sin_encabezar) {
                lista.titulo = format!("{SIN_ENLACE}{suyo}");
                leidas = leer(&lista);
            } else if repetidos {
                SIN_ENLACE.clone_into(&mut lista.titulo);
                leidas = leer(&lista);
            }
            let puntos = puntuar(&leidas, filas.len(), palabras);
            if puntos > 0.0 {
                hallados.push((puntos, padre, lista));
            }
        }
        hallados.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        let mut vistas = HashSet::new();
        hallados.retain(|(_, _, l)| vistas.insert((l.caja.clone(), l.fila.clone())));
        hallados.into_iter().map(|(_, _, l)| l).take(8).collect()
    }

    /// Las filas de una lista, por orden y sin repetir.
    pub(super) fn filas(&self, lista: &Lista) -> Vec<Fila> {
        self.filas_que(lista, |_| true)
    }

    /// Las que valgan: de una lista larguísima, el tope es para lo que se busca y no para lo que hay.
    pub(super) fn filas_que(&self, lista: &Lista, vale: impl Fn(&Fila) -> bool) -> Vec<Fila> {
        let mut vistas = HashSet::new();
        self.elementos
            .iter()
            .enumerate()
            .skip(1)
            .filter(|(_, e)| {
                !e.etiqueta.is_empty()
                    && e.firma == lista.fila
                    && self.elementos[e.padre].firma == lista.caja
            })
            .filter_map(|(n, _)| self.fila(n, &lista.titulo))
            .filter(|f| vale(f) && vistas.insert(f.ficha.clone()))
            .take(MAX_FILAS)
            .collect()
    }

    /// El camino hasta lo que la web llama título en casi todas las filas, si no lleva enlace y no se repite.
    fn titulo_sin_enlace(&self, filas: &[usize]) -> Option<String> {
        let mut caminos: HashMap<String, HashSet<String>> = HashMap::new();
        let miradas = &filas[..filas.len().min(MAX_FILAS)];
        for fila in miradas {
            let suyo = (*fila + 1..self.elementos[*fila].fin).find(|e| {
                let f = &self.elementos[*e].firma;
                let (etiqueta, clases) = f.split_once('.').unwrap_or((f, ""));
                let clases = clases.to_ascii_lowercase();
                let lo_llama = clases
                    .split('.')
                    .any(|c| ["title", "titulo", "name"].contains(&c));
                (lo_llama || matches!(etiqueta, "h2" | "h3" | "h4" | "h5"))
                    && (*e..self.elementos[*e].fin).all(|h| self.elementos[h].href.is_none())
                    && self
                        .texto_de(*e)
                        .chars()
                        .filter(|c| c.is_alphanumeric())
                        .count()
                        > 2
            });
            if let Some(e) = suyo {
                caminos
                    .entry(self.camino(*fila, e))
                    .or_default()
                    .insert(self.texto_de(e));
            }
        }
        let (camino, distintos) = caminos
            .into_iter()
            .max_by(|a, b| (a.1.len(), &b.0).cmp(&(b.1.len(), &a.0)))?;
        (distintos.len() * 5 >= miradas.len() * 4).then_some(camino)
    }

    /// Una cuyo nombre no es un enlace: lo que hay en ese camino o, sin él, lo primero que pone.
    fn fila_por_su_texto(&self, fila: usize, camino: &str) -> Option<Fila> {
        let dentro = fila..self.elementos[fila].fin;
        let titulo = if camino.is_empty() {
            dentro.clone().find_map(|e| {
                let t = limpio(&self.elementos[e].texto);
                (!t.starts_with("http") && t.chars().filter(|c| c.is_alphanumeric()).count() > 2)
                    .then_some(t)
            })
        } else {
            let suyo = dentro.clone().find(|e| self.camino(fila, *e) == camino);
            suyo.map(|e| self.texto_de(e))
        }?;
        let mut enlaces: Vec<String> = dentro
            .clone()
            .filter_map(|e| self.enlace(e))
            .take(60)
            .collect();
        // Su página, si no es un archivo. Delante, como en las demás.
        let ficha = enlaces
            .iter()
            .find(|u| u.starts_with("https://") && super::que_es(u).is_none() && !u.contains('#'))
            .or_else(|| enlaces.iter().find(|u| u.starts_with("https://")))?
            .clone();
        enlaces.retain(|u| *u != ficha);
        enlaces.insert(0, ficha.clone());
        Some(Fila {
            titulo: titulo.chars().take(MAX_TITULO).collect(),
            ficha,
            enlaces,
            texto: self.texto_de(fila).chars().take(2_000).collect(),
            fecha: dentro
                .filter_map(|e| self.elementos[e].fecha.clone())
                .next(),
            trozos: self.trozos(fila),
            bajan: self.los_que_bajan(fila),
        })
    }

    fn fila(&self, fila: usize, titulo: &str) -> Option<Fila> {
        if let Some(camino) = titulo.strip_prefix(SIN_ENLACE) {
            return self.fila_por_su_texto(fila, camino);
        }
        let dentro = fila..self.elementos[fila].fin;
        let suyo = dentro
            .clone()
            .find(|e| {
                self.elementos[*e].href.is_some()
                    && self.camino(fila, *e) == titulo
                    && self.enlace(*e).is_some()
            })
            .or_else(|| self.mejor_enlace(fila))?;
        let e = &self.elementos[suyo];
        let escrito = self.texto_del_enlace(suyo);
        // Recortado con puntos, el entero suele ir en el rótulo.
        let rotulo = e
            .rotulo
            .as_deref()
            .map(limpio)
            .filter(|r| r.chars().count() > escrito.chars().count());
        let titulo: String = rotulo.unwrap_or(escrito).chars().take(MAX_TITULO).collect();
        // «Sí», «No», «12»: de un filtro. En chino, dos letras ya son un título.
        let mut letras = titulo.chars().filter(|c| c.is_alphanumeric());
        let cuantas = letras.clone().count();
        if cuantas < 2 || cuantas < 3 && letras.all(|c| c < '\u{250}') {
            return None;
        }
        let ficha = self.enlace(suyo)?;
        if es_de_un_filtro(&ficha, &titulo) {
            return None;
        }
        let mut enlaces = vec![ficha.clone()];
        enlaces.extend(
            dentro
                .clone()
                .filter(|e| *e != suyo)
                .filter_map(|e| self.enlace(e))
                .take(60),
        );
        Some(Fila {
            titulo,
            ficha,
            enlaces,
            texto: self.texto_de(fila).chars().take(2_000).collect(),
            fecha: dentro
                .filter_map(|e| self.elementos[e].fecha.clone())
                .next(),
            trozos: self.trozos(fila),
            bajan: self.los_que_bajan(fila),
        })
    }

    /// Un enlace, entero: a otra web cifrada o un magnet.
    fn enlace(&self, e: usize) -> Option<String> {
        let href = self.elementos[e].href.as_deref()?;
        let href = desescapar(href.trim());
        if href.starts_with('#') {
            return None;
        }
        let url = self.base.join(&href).ok()?;
        matches!(url.scheme(), "https" | "magnet").then(|| url.into())
    }

    fn mejor_enlace(&self, fila: usize) -> Option<usize> {
        let peso = |e: usize| {
            // Con un título escrito al lado, el de la imagen sobra.
            let escrito = self.texto_de(e).chars().count().min(120);
            let largo = if escrito > 0 {
                escrito + 120
            } else {
                self.texto_del_enlace(e).chars().count().min(120)
            };
            let mut arriba = e;
            let mut encabeza = false;
            while arriba != fila && arriba != 0 {
                arriba = self.elementos[arriba].padre;
                encabeza |= matches!(
                    &*self.elementos[arriba].etiqueta,
                    "h1" | "h2" | "h3" | "h4" | "h5"
                );
            }
            largo + if encabeza { 200 } else { 0 }
        };
        (fila..self.elementos[fila].fin)
            .filter(|e| {
                self.elementos[*e].href.is_some()
                    && self.enlace(*e).is_some_and(|u| u.starts_with("https://"))
            })
            .map(|e| (peso(e), e))
            .filter(|(p, _)| *p > 1 && *p != 121)
            // A igual peso, el primero.
            .max_by_key(|(p, e)| (*p, std::cmp::Reverse(*e)))
            .map(|(_, e)| e)
    }

    fn camino(&self, fila: usize, hasta: usize) -> String {
        let (mut pasos, mut e) = (Vec::new(), hasta);
        while e != fila && e != 0 {
            pasos.push(&*self.elementos[e].firma);
            e = self.elementos[e].padre;
        }
        pasos.reverse();
        pasos.join(">")
    }

    /// Los enlaces que dicen ser un archivo aunque su dirección no lo parezca.
    pub(super) fn dicen_bajar(&self) -> Vec<String> {
        self.los_que_bajan(0)
    }

    /// Los de dentro de un elemento: por su tipo, porque se bajan al pulsarlos o porque solo ponen «PDF».
    fn los_que_bajan(&self, de: usize) -> Vec<String> {
        let dice = |e: usize| {
            let t = self.texto_de(e).to_ascii_lowercase();
            super::ARCHIVOS.contains(&t.trim_matches(|c: char| !c.is_alphanumeric()))
        };
        (de..self.elementos[de].fin)
            .filter(|e| self.elementos[*e].href.is_some())
            .filter_map(|e| {
                let baja = self.elementos[e].baja || dice(e);
                self.enlace(e).filter(|u| baja || es_de_bajar(u))
            })
            .collect()
    }

    /// Todo lo que enlaza la página, por orden.
    pub(super) fn enlaces(&self) -> Vec<(String, String)> {
        (1..self.elementos.len())
            .filter_map(|e| Some((self.enlace(e)?, self.texto_de(e))))
            .collect()
    }
}

impl Pagina {
    /// ¿Es un servidor que enseña una carpeta tal cual?
    pub(super) fn es_carpeta(&self) -> bool {
        const LO_DICEN: [&str; 5] = [
            "index of",
            "directory listing",
            "listing of",
            "índice de /",
            "indice de /",
        ];
        let lo_dice = self.titulo.as_deref().is_some_and(|t| {
            let bajo = t.to_lowercase();
            LO_DICEN.iter().any(|d| bajo.starts_with(d))
        });
        let suyas = self.carpeta().len();
        if lo_dice {
            return suyas > 0;
        }
        // Sin decirlo: casi todo son cosas de dentro, y se puede subir.
        let todos: HashSet<String> = self.enlaces().into_iter().map(|(u, _)| u).collect();
        let sube = (1..self.elementos.len()).any(|e| {
            let href = self.elementos[e].href.as_deref();
            href.is_some_and(|h| matches!(h.trim(), "../" | ".." | "./.."))
        });
        sube && suyas > 0 && suyas * 10 >= todos.len().saturating_sub(1) * 8
    }

    /// Lo que cuelga de ella, si es una carpeta: solo lo que está justo dentro.
    pub(super) fn carpeta(&self) -> Vec<super::carpetas::Entrada> {
        let mut aqui = self.base.clone();
        aqui.set_query(None);
        aqui.set_fragment(None);
        let aqui = aqui.as_str();
        let aqui = &aqui[..aqui.rfind('/').map_or(aqui.len(), |i| i + 1)];
        let mut vistas = HashSet::new();
        let mut entradas = Vec::new();
        for e in 1..self.elementos.len() {
            let Some(url) = self.enlace(e) else { continue };
            let Some(resto) = url.strip_prefix(aqui) else {
                continue;
            };
            let solo = resto.trim_end_matches('/');
            if solo.is_empty() || solo.contains(['/', '?', '#']) || !vistas.insert(url.clone()) {
                continue;
            }
            // El tamaño va detrás, antes del siguiente enlace.
            let mut detras = String::new();
            for otro in &self.elementos[self.elementos[e].fin..] {
                if otro.href.is_some() || detras.len() > 200 {
                    break;
                }
                detras.push_str(&otro.texto);
                detras.push(' ');
            }
            let nombre = limpio(&crate::magnet::decodificar(solo));
            if nombre.is_empty() {
                continue;
            }
            entradas.push(super::carpetas::Entrada {
                carpeta: resto.ends_with('/'),
                // nginx los dice en bytes, y es lo último de la línea.
                tamano: super::tamano_en(&detras).or_else(|| {
                    let ultimo = detras.split_whitespace().next_back()?;
                    ultimo.parse().ok()
                }),
                nombre: nombre.chars().take(MAX_TITULO).collect(),
                url,
            });
        }
        entradas
    }

    /// ¿Está casi vacía hasta que corren sus guiones?
    pub(super) fn la_pinta_un_guion(&self, html: &str) -> bool {
        html.contains("<script") && self.enlaces().len() < 8
    }
}

/// Lo que se parece a una lista de resultados: muchas filas con título propio, que llevan a sitios distintos y dicen lo
/// que se ha buscado.
/// «/downloads/mapa:7?tamano=grande»: lleva a lo que se baja, y no a la página de las descargas.
fn es_de_bajar(url: &str) -> bool {
    let Ok(u) = Url::parse(url) else {
        return false;
    };
    let mut tramos = u.path_segments().into_iter().flatten();
    let dice = tramos
        .any(|t| ["download", "downloads", "descarga", "descargas"].contains(&&*t.to_lowercase()));
    let cual = tramos.next_back().unwrap_or_default();
    dice && !cual.is_empty() && !cual.ends_with(".html") && cual.chars().any(|c| c.is_ascii_digit())
}

/// «Salazar y Castro (3)» que lleva a «…?autor=Salazar+y+Castro»: busca otra vez, con eso puesto.
fn es_de_un_filtro(ficha: &str, titulo: &str) -> bool {
    let Ok(u) = Url::parse(ficha) else {
        return false;
    };
    let junto = |t: &str| -> String {
        crate::rank::plegar(t)
            .to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect()
    };
    // Con varios datos: «…/ver?titulo=Los+faros» sí puede ser la página de uno.
    if u.query_pairs().count() < 2 {
        return false;
    }
    let suyo = junto(titulo.split(" (").next().unwrap_or(titulo));
    suyo.len() > 1 && u.query_pairs().any(|(_, v)| junto(&v) == suyo)
}

fn puntuar(filas: &[Fila], habia: usize, palabras: &[String]) -> f32 {
    let distintas: HashSet<&str> = filas.iter().map(|f| &*f.ficha).collect();
    if distintas.len() < MIN_FILAS {
        return 0.0;
    }
    let n = filas.len() as f32;
    let con = filas
        .iter()
        .filter(|f| super::lleva(&f.titulo, palabras))
        .count() as f32
        / n;
    let cerca = filas
        .iter()
        .filter(|f| super::lleva(&f.texto, palabras))
        .count() as f32
        / n;
    let largo = filas
        .iter()
        .map(|f| f.titulo.chars().count().min(60))
        .sum::<usize>() as f32
        / n;
    let enteras = n / habia as f32;
    let variadas = distintas.len() as f32 / n;
    let suelto = filas
        .iter()
        .filter(|f| f.texto.chars().count() > f.titulo.chars().count() + 5)
        .count() as f32
        / n;
    n.min(30.0).sqrt()
        * (0.1 + con + cerca * 0.5)
        * largo.sqrt()
        * enteras
        * variadas
        * (1.0 + suelto)
}

pub(super) fn limpio(texto: &str) -> String {
    let texto = desescapar(texto);
    let texto = crate::texto::al_derecho(&texto);
    texto
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn tras_el_cierre<'a>(resto: &'a str, etiqueta: &str) -> &'a str {
    let mut desde = 0;
    while let Some(i) = resto[desde..].find("</") {
        let aqui = desde + i + 2;
        let nombre = resto.as_bytes().get(aqui..aqui + etiqueta.len());
        if nombre.is_some_and(|n| n.eq_ignore_ascii_case(etiqueta.as_bytes())) {
            return resto[aqui..]
                .find('>')
                .map_or("", |f| &resto[aqui + f + 1..]);
        }
        desde = aqui;
    }
    ""
}

pub(super) struct Marca {
    pub etiqueta: String,
    pub cierra: bool,
    pub sola: bool,
    pub atributos: Vec<(String, String)>,
}

impl Marca {
    /// La que empieza aquí, y lo que va detrás.
    pub(super) fn leer(texto: &str) -> Option<(Self, &str)> {
        let b = texto.as_bytes();
        let cierra = b.get(1) == Some(&b'/');
        let mut i = if cierra { 2 } else { 1 };
        if matches!(b.get(i), Some(b'!' | b'?')) {
            let fin = texto.find('>').map_or("", |f| &texto[f + 1..]);
            return Some((
                Self {
                    etiqueta: String::new(),
                    cierra: true,
                    sola: true,
                    atributos: Vec::new(),
                },
                fin,
            ));
        }
        if !b.get(i)?.is_ascii_alphabetic() {
            return None;
        }
        let desde = i;
        while b
            .get(i)
            .is_some_and(|c| !c.is_ascii_whitespace() && !matches!(c, b'>' | b'/'))
        {
            i += 1;
        }
        let etiqueta = texto.get(desde..i)?.to_ascii_lowercase();
        let (mut atributos, mut sola) = (Vec::new(), false);
        loop {
            while b
                .get(i)
                .is_some_and(|c| c.is_ascii_whitespace() || *c == b'/')
            {
                sola = b[i] == b'/';
                i += 1;
            }
            match b.get(i) {
                None => {
                    return Some((
                        Self {
                            etiqueta,
                            cierra,
                            sola,
                            atributos,
                        },
                        "",
                    ));
                }
                Some(b'>') => {
                    return Some((
                        Self {
                            etiqueta,
                            cierra,
                            sola,
                            atributos,
                        },
                        &texto[i + 1..],
                    ));
                }
                Some(_) => {}
            }
            sola = false;
            let nombre = i;
            i += 1;
            while b
                .get(i)
                .is_some_and(|c| !c.is_ascii_whitespace() && !matches!(c, b'=' | b'>' | b'/'))
            {
                i += 1;
            }
            let nombre = texto
                .get(nombre..i)
                .unwrap_or_default()
                .to_ascii_lowercase();
            while b.get(i).is_some_and(u8::is_ascii_whitespace) {
                i += 1;
            }
            let mut valor = String::new();
            if b.get(i) == Some(&b'=') {
                i += 1;
                while b.get(i).is_some_and(u8::is_ascii_whitespace) {
                    i += 1;
                }
                let (desde, hasta) = match b.get(i) {
                    Some(c @ (b'"' | b'\'')) => {
                        let fin = b[i + 1..]
                            .iter()
                            .position(|x| x == c)
                            .map_or(b.len(), |f| i + 1 + f);
                        let dentro = (i + 1, fin);
                        i = (fin + 1).min(b.len());
                        dentro
                    }
                    _ => {
                        let desde = i;
                        while b
                            .get(i)
                            .is_some_and(|c| !c.is_ascii_whitespace() && *c != b'>')
                        {
                            i += 1;
                        }
                        (desde, i)
                    }
                };
                valor = texto.get(desde..hasta).unwrap_or_default().to_owned();
            }
            if atributos.len() < 40 {
                atributos.push((nombre, valor));
            }
        }
    }

    pub(super) fn valor(&self, nombre: &str) -> Option<String> {
        self.atributos
            .iter()
            .find(|(n, _)| n == nombre)
            .map(|(_, v)| v.clone())
    }

    /// ¿Es la casilla de «no soy un robot», o su guion? Que la página la nombre en otra parte no lo es.
    fn comprueba_que_es_una_persona(&self) -> bool {
        const DE_ESO: [&str; 5] = [
            "g-recaptcha",
            "h-captcha",
            "hcaptcha.com",
            "recaptcha/api",
            "smartcaptcha",
        ];
        ["class", "src"]
            .iter()
            .filter_map(|a| self.valor(a))
            .any(|v| DE_ESO.iter().any(|d| v.contains(d)))
    }

    /// ¿Dice este enlace que lo suyo es un archivo?
    fn dice_que_baja(&self) -> bool {
        let tipo = self.valor("type").unwrap_or_default().to_ascii_lowercase();
        let de_archivo = ["audio/", "video/", "application/"]
            .iter()
            .any(|t| tipo.starts_with(t))
            && !["html", "xml", "json", "javascript"]
                .iter()
                .any(|no| tipo.contains(no));
        de_archivo || tipo.is_empty() && self.valor("download").is_some()
    }

    /// La etiqueta con sus clases, sin las que cambian de una fila a otra.
    fn firma(&self) -> String {
        let mut firma = self.etiqueta.clone();
        for clase in self
            .valor("class")
            .unwrap_or_default()
            .split_ascii_whitespace()
        {
            let baja = clase.to_ascii_lowercase();
            let de_paso = baja.bytes().any(|b| b.is_ascii_digit())
                || [
                    "odd", "even", "first", "last", "active", "current", "alt", "par", "impar",
                ]
                .contains(&&*baja)
                || ["tag-", "category-", "status-", "format-", "has-"]
                    .iter()
                    .any(|p| baja.starts_with(p));
            if !de_paso && firma.len() < 200 {
                firma.push('.');
                firma.push_str(clase);
            }
        }
        firma
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palabras(t: &str) -> Vec<String> {
        crate::rank::palabras_clave(t)
    }

    const PAGINA: &str = r##"<!doctype html><html><head><title>Buscar: faros &middot; Ejemplo</title>
      <script>var a = "<li><a href='/no'>guion con faros</a></li>";</script><style>li{}</style></head><body>
      <nav><ul class=menu><li><a href="/">Portada de la web<li><a href="/sobre">Sobre este sitio<li><a href="/todo">Todas las cosas</ul></nav>
      <div class="resultados"><!-- <article>no</article> -->
        <article class="post-1 item odd category-x"><h2><a href="/faro-1?a=1&amp;b=2" title="Los faros del Atlántico, tomo 1">Los faros del…</a></h2>
          <p>Un libro de 1903. <a href="/autor/x">El autor</a></p><a href="/baja/faro1.epub">EPUB</a> <b>1,5 MB</b> <time datetime="2024-05-06">mayo</time></article>
        <article class="post-2 item even"><h2><a href="https://otra.org/faro-2">Faros &quot;de Galicia&quot;</a></h2><p>Otro <a href="magnet:?xt=urn:btih:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa">imán</a></article>
        <article class="post-3 item last"><h2><a href="http://sin-cifrar.org/3">Faros sin cifrar</a></h2></article>
        <article class="post-4 item"><h2><a href="/faro-4">El faro del fin del mundo</a></h2><p>x</p></article>
      </div><footer><a href="javascript:alert(1)">faros</a></footer>"##;

    #[test]
    fn se_encuentra_la_lista_y_no_el_menu() {
        let p = Pagina::leer(PAGINA, "https://ejemplo.org/buscar?q=faros").expect("página");
        assert_eq!(p.titulo.as_deref(), Some("Buscar: faros · Ejemplo"));
        let listas = p.listas(&palabras("faros"));
        assert_eq!(
            listas[0],
            Lista {
                caja: "div.resultados".into(),
                fila: "article.item".into(),
                titulo: "h2>a".into()
            }
        );
        let filas = p.filas(&listas[0]);
        let titulos: Vec<&str> = filas.iter().map(|f| &*f.titulo).collect();
        assert_eq!(
            titulos,
            [
                "Los faros del Atlántico, tomo 1",
                "Faros \"de Galicia\"",
                "El faro del fin del mundo"
            ],
            "la que no cifra se deja"
        );
        assert_eq!(filas[0].ficha, "https://ejemplo.org/faro-1?a=1&b=2");
        assert_eq!(
            filas[0].enlaces[1..],
            [
                "https://ejemplo.org/autor/x",
                "https://ejemplo.org/baja/faro1.epub"
            ]
        );
        assert_eq!(filas[0].fecha.as_deref(), Some("2024-05-06"));
        assert!(filas[0].texto.contains("1,5 MB"), "{}", filas[0].texto);
        assert!(filas[1].enlaces[1].starts_with("magnet:"));
        assert!(!p.pide_entrar && !p.pide_persona);
    }

    #[test]
    fn una_tabla_sin_cerrar_tambien() {
        let html = r"<table class=t><tr><th>Nombre<th>Tamaño<tr><td><a href=/t/1>Mapa de faros del norte</a><td><a href=/d/1.torrent>T</a><td>700 MB
            <tr><td><a href=/t/2>Mapa de faros del sur</a><td><a href=/d/2.torrent>T</a><td>800 MB</table>";
        let p = Pagina::leer(html, "https://a.org/").expect("página");
        let lista = &p.listas(&palabras("faros"))[0];
        assert_eq!((&*lista.fila, &*lista.titulo), ("tr", "td>a"));
        let filas = p.filas(lista);
        assert_eq!(filas.len(), 2);
        assert_eq!(
            filas[1].enlaces,
            ["https://a.org/t/2", "https://a.org/d/2.torrent"]
        );
    }

    #[test]
    fn el_nombre_puede_no_ser_un_enlace() {
        let fila = |n: u32, t: &str| {
            format!(
                "<tr><td>{t}<td>J. S. Bach<td><a href=/info?id={n}>More information</a><td><a href=/f/{n}.pdf>PDF</a>"
            )
        };
        let html = format!(
            "<table class=r>{}{}{}</table>",
            fila(1, "Air on the G string"),
            fila(2, "Suite n.º 1"),
            fila(3, "Toccata")
        );
        let p = Pagina::leer(&html, "https://a.org/").expect("página");
        let filas = p.filas(&p.listas(&palabras("bach"))[0]);
        assert_eq!(filas.len(), 3);
        assert_eq!(filas[1].titulo, "Suite n.º 1");
        assert_eq!(
            filas[1].enlaces,
            ["https://a.org/info?id=2", "https://a.org/f/2.pdf"]
        );
    }

    #[test]
    fn las_opciones_de_un_filtro_no_son_resultados() {
        let html = "<ul><li><a href=/1>Sí</a><li><a href=/2>No</a><li><a href=/3>史记</a><li><a href=/4>Faros</a></ul>";
        let p = Pagina::leer(html, "https://a.org/").expect("página");
        let filas = p.filas(&p.listas(&palabras("faros"))[0]);
        let titulos: Vec<&str> = filas.iter().map(|f| &*f.titulo).collect();
        assert_eq!(titulos, ["史记", "Faros"]);
    }

    #[test]
    fn lo_que_se_baja_se_sabe_tambien_por_donde_esta() {
        let html = "<a href=/downloads/mapa:7?t=800>Medium</a><a href=/downloads/>Downloads</a><a href=/downloads/apps>Apps</a><a href=/m/7>Mapa 7</a>";
        let p = Pagina::leer(html, "https://a.org/m").expect("página");
        assert_eq!(p.dicen_bajar(), ["https://a.org/downloads/mapa:7?t=800"]);
    }

    #[test]
    fn lo_que_vuelve_a_buscar_con_eso_puesto_es_un_filtro() {
        let filtro = |t: &str| {
            format!(
                "<li><a href='/b?id=3&autor={}'>{t} (12)</a></li>",
                t.replace(' ', "+")
            )
        };
        let html = format!(
            "<ul class=f>{}{}{}</ul><ol><li><a href='/b?id=3&pos=1'>Faros de Galicia</a><li><a href='/b?id=3&pos=2'>Mapa de los faros</a></ol>",
            filtro("Faros y puertos"),
            filtro("Faro, Ana"),
            filtro("Faros, comisión de")
        );
        let p = Pagina::leer(&html, "https://a.org/").expect("página");
        let filas = p.filas(&p.listas(&palabras("faros"))[0]);
        assert_eq!(filas[0].titulo, "Faros de Galicia");
        assert!(!es_de_un_filtro(
            "https://a.org/ver?titulo=Los+faros",
            "Los faros"
        ));
    }

    #[test]
    fn un_enlace_con_solo_una_imagen_se_llama_como_ella() {
        let html = "<div class=g><div class=c><a href=/1><img src=a alt='Faro de noche'></a></div><div class=c><a href=/2><img src=b alt='Faro de día'></a></div></div>";
        let p = Pagina::leer(html, "https://a.org/").expect("página");
        let filas = p.filas(&p.listas(&palabras("faro"))[0]);
        assert_eq!(filas[1].titulo, "Faro de día");
    }

    #[test]
    fn el_titulo_es_lo_que_la_web_llama_titulo() {
        let fila = |n: u32, t: &str| {
            format!(
                "<li class=r><p class=list-title><a href=/abs/{n}>id:{n}</a> [<a href=/pdf/{n}>pdf</a>]</p><p class='title x'>{t}</p><p><a href=/au?q={n}>Un nombre bien largo de persona {n}</a></p></li>"
            )
        };
        let html = format!(
            "<ol>{}{}</ol>",
            fila(1, "Los faros"),
            fila(2, "Faros y mareas")
        );
        let p = Pagina::leer(&html, "https://a.org/").expect("página");
        let filas = p.filas(&p.listas(&palabras("faros"))[0]);
        assert_eq!(filas[1].titulo, "Faros y mareas");
        assert_eq!(filas[1].ficha, "https://a.org/abs/2");
        assert_eq!(filas[1].bajan, ["https://a.org/pdf/2"]);
    }

    #[test]
    fn con_mala_idea_ni_se_cuelga_ni_engana() {
        let muchas = "<div>".repeat(200_000);
        assert!(
            Pagina::leer(&muchas, "https://a.org/")
                .expect("página")
                .listas(&[])
                .is_empty()
        );
        for roto in [
            "<",
            "<a",
            "<a href",
            "<a href=",
            "<a href='x",
            "</",
            "<!--",
            "<script>",
            "<é>",
            "<a \u{202e}=x>",
            "&#x202e;",
        ] {
            let _ = Pagina::leer(roto, "https://a.org/")
                .expect("página")
                .listas(&[]);
        }
        let html =
            "<ul><li><a href=/1>\u{202e}gpj.faro uno</a><li><a href=/2>Faro\u{0}\u{7} dos</a></ul>";
        let p = Pagina::leer(html, "https://a.org/").expect("página");
        for f in p.filas(&p.listas(&palabras("faro"))[0]) {
            assert!(
                !f.titulo
                    .chars()
                    .any(|c| c.is_control() || crate::texto::cambia_el_sentido(c)),
                "{:?}",
                f.titulo
            );
        }
        let entra = Pagina::leer(
            "<form><input type=password name=x></form><div class='g-recaptcha'>",
            "https://a.org/",
        )
        .expect("p");
        assert!(entra.pide_entrar && entra.pide_persona);
    }

    /// Los «<» sueltos y los textos también cuentan: con cuatro megas de ellos se llenaba la memoria.
    #[test]
    fn el_tope_de_elementos_vale_para_lo_que_no_son_etiquetas() {
        for trozo in ["<", "a</b>", "<b>"] {
            let p = Pagina::leer(&trozo.repeat(MAX_ELEMENTOS * 2), "https://ejemplo.org/");
            let cuantos = p.expect("página").elementos.len();
            assert!(cuantos <= MAX_ELEMENTOS + 1, "{trozo}: {cuantos}");
        }
    }
}
