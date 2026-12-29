//! La música que hay, agrupada: discos, artistas, géneros y listas. Solo cuentas; no toca el disco.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use undaload_engines::musica::{Cancion, Etiquetas, PorQue, Reglas};
use undaload_sources::audiolibro::{self, Audiolibro};
use undaload_sources::comic::Cifra;

use crate::formato;
use crate::reproduccion::{Trozo, natural};

textos! { /// De quién es un disco que no lo dice.
pub const SIN_ARTISTA: &str = t!("Artista desconocido"); }
textos! { /// Dónde va lo que no dice de qué disco es.
pub const SIN_DISCO: &str = t!("Sin disco"); }
/// Artistas que hacen de un disco un recopilatorio.
const VARIOS: usize = 3;

/// Un disco.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Album {
    /// Con qué se reconoce. No cambia al añadir canciones.
    pub clave: String,
    /// Título.
    pub titulo: String,
    /// De quién es.
    pub artista: String,
    /// Año.
    pub ano: Option<u16>,
    /// Género de la mayoría.
    pub genero: String,
    /// Sus canciones, en orden.
    pub canciones: Vec<usize>,
    /// Cuándo llegó lo último.
    pub anadido: i64,
    /// Segundos que dura.
    pub dura: f64,
    /// Es un audiolibro.
    pub libro: bool,
    /// Quién lo lee, si es un audiolibro y consta.
    pub narrador: String,
    /// De qué serie es el libro.
    pub serie: String,
    /// Qué número hace en ella.
    pub numero: Option<Cifra>,
    /// Una canción que trae carátula, o la primera.
    pub con_caratula: usize,
}

impl Album {
    /// «Archivo de Bruma, libro 2», si es de una serie.
    pub fn de_la_serie(&self) -> Option<String> {
        let serie = &self.serie;
        (!serie.is_empty()).then(|| match self.numero {
            Some(n) => tf!("{serie}, libro {n}"),
            None => serie.clone(),
        })
    }

    /// «Lo lee Nora Val», si consta.
    pub fn quien_lo_lee(&self) -> Option<String> {
        let narrador = &self.narrador;
        (!narrador.is_empty()).then(|| tf!("Lo lee {narrador}"))
    }

    /// Quien lo escribe; si no se sabe y hay algo mejor que decir, eso.
    pub fn debajo_del_titulo(&self) -> String {
        let autor = Some(self.artista.clone())
            .filter(|a| *a != *SIN_ARTISTA || self.serie.is_empty() && self.narrador.is_empty());
        let datos: Vec<String> = [autor, self.de_la_serie(), self.quien_lo_lee()]
            .into_iter()
            .flatten()
            .collect();
        datos.join(" · ")
    }
}

/// Un artista o un género, con sus discos.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Grupo {
    /// Su nombre.
    pub nombre: String,
    /// Sus discos, por puesto en [`Indice::albumes`].
    pub albumes: Vec<usize>,
    /// Cuántas canciones suyas hay.
    pub canciones: Vec<usize>,
}

/// Por qué se juntan las canciones en montones.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Junta {
    Artistas,
    #[default]
    Generos,
    Decadas,
    Compositores,
}

impl Junta {
    /// Las que se eligen en la pestaña de Géneros.
    pub const DE_GENEROS: [Self; 3] = [Self::Generos, Self::Decadas, Self::Compositores];

    pub fn grupos(self, i: &Indice) -> &[Grupo] {
        match self {
            Self::Artistas => &i.artistas,
            Self::Generos => &i.generos,
            Self::Decadas => &i.decadas,
            Self::Compositores => &i.compositores,
        }
    }

    pub fn titulo(self) -> &'static str {
        match self {
            Self::Artistas => t!("Artistas"),
            Self::Generos => t!("Géneros"),
            Self::Decadas => t!("Décadas"),
            Self::Compositores => t!("Compositores"),
        }
    }

    /// Son personas: su foto va en redondo.
    pub fn de_personas(self) -> bool {
        matches!(self, Self::Artistas | Self::Compositores)
    }

    /// ¿Hay algo que mirar así? Con nada que lo diga solo habría un montón de «Sin compositor».
    pub fn sirve(self, i: &Indice) -> bool {
        match self {
            Self::Artistas | Self::Generos => true,
            Self::Decadas => i.dicho.iter().any(|d| !d.libro && d.ano.is_some()),
            Self::Compositores => i
                .dicho
                .iter()
                .any(|d| !d.libro && !d.compositores.is_empty()),
        }
    }
}

/// Todo agrupado.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Indice {
    /// Las canciones tal como se enseñan: con lo que la persona ha cambiado puesto encima.
    pub dicho: Vec<Dicho>,
    /// Los discos de música, por artista y año.
    pub albumes: Vec<Album>,
    /// Los audiolibros.
    pub libros: Vec<Album>,
    /// Los artistas, por nombre.
    pub artistas: Vec<Grupo>,
    /// Los géneros, por nombre.
    pub generos: Vec<Grupo>,
    /// Las décadas, la última primero.
    pub decadas: Vec<Grupo>,
    /// Quienes la escribieron, por nombre.
    pub compositores: Vec<Grupo>,
    /// Las canciones por artista, disco y número. Sin los libros.
    pub canciones: Vec<usize>,
    pub(super) por_ruta: HashMap<PathBuf, usize>,
    /// Con qué se ordena cada artista que lo dice.
    pub(super) ordenes: HashMap<String, String>,
    /// Las mismas por cada columna, según se piden: se miran en cada fotograma.
    pub(super) por_columna: [OnceLock<Vec<usize>>; 4],
}

/// Una columna de la lista de canciones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Columna {
    Titulo,
    Artista,
    Disco,
    Dura,
}

/// Lo que se enseña de una canción.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dicho {
    /// Título.
    pub titulo: String,
    /// Quien la canta; si son varios, todos.
    pub artista: String,
    /// Cada uno de ellos.
    pub(super) cada: Vec<String>,
    /// De quién es el disco.
    pub de_quien: String,
    /// Disco.
    pub album: String,
    /// Género.
    pub genero: String,
    /// Quienes la escribieron. En un audiolibro, quien lo lee: ahí no cuenta.
    pub(super) compositores: Vec<String>,
    /// Año.
    pub ano: Option<u16>,
    /// Segundos.
    pub dura: f64,
    /// Es de un audiolibro.
    pub libro: bool,
    /// Para buscar: sin tildes ni mayúsculas.
    pub(super) llano: String,
}

/// ¿Es un audiolibro? Lo dice la persona, su formato, su género o su carpeta.
pub fn es_libro(c: &Cancion) -> bool {
    if let Some(dicho) = c.oida.libro {
        return dicho;
    }
    let ruta = &c.pieza.ruta;
    let de_libro = |t: &str| {
        let t = formato::llano(t);
        [
            "audiolibro",
            "audiobook",
            "audio book",
            "hörbuch",
            "livre audio",
            "spoken word",
        ]
        .iter()
        .any(|p| t.contains(p))
    };
    let genero = c
        .propio
        .genero
        .as_deref()
        .or(c.e.as_ref().and_then(|e| e.genero.as_deref()));
    ruta.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("m4b"))
        || genero.is_some_and(de_libro)
        || ruta
            .ancestors()
            .skip(1)
            .take(3)
            .filter_map(Path::file_name)
            .any(|n| de_libro(&n.to_string_lossy()))
}

fn decir(c: &Cancion, ordenes: &mut HashMap<String, String>) -> Dicho {
    let nada = Etiquetas::default();
    let e = c.propio.sobre(c.e.as_ref().unwrap_or(&nada));
    let titulo = e
        .titulo
        .clone()
        .unwrap_or_else(|| crate::obra::de_cancion(&c.pieza.ruta));
    let artista = e
        .quien()
        .or_else(|| e.artista_album.clone())
        .unwrap_or_default();
    let demas = e.con.unwrap_or_default();
    let libro = es_libro(c);
    let compositores = e.compositor.filter(|_| !libro);
    let compositores = compositores.map(|n| cada_uno(&n)).unwrap_or_default();
    for (nombre, orden) in [
        (
            e.artista.as_ref().filter(|_| demas.is_empty()),
            e.orden_artista,
        ),
        (e.artista_album.as_ref(), e.orden_artista_album),
    ] {
        if let (Some(nombre), Some(orden)) = (nombre, orden) {
            ordenes.insert(nombre.clone(), orden);
        }
    }
    let primero = e.artista.or_else(|| e.artista_album.clone());
    let mut d = Dicho {
        titulo,
        cada: primero.into_iter().chain(demas).collect(),
        de_quien: e.artista_album.unwrap_or_default(),
        artista,
        album: e.album.unwrap_or_default(),
        genero: e.genero.unwrap_or_default(),
        compositores,
        ano: e.ano,
        dura: e.duracion,
        libro,
        llano: String::new(),
    };
    d.llano = formato::llano(&format!(
        "{} {} {} {} {} {}",
        d.titulo,
        d.artista,
        d.de_quien,
        d.album,
        d.genero,
        d.compositores.join(" ")
    ));
    d
}

/// «Lennon/McCartney» son dos. Una coma no los separa: también se escribe «Bach, Johann Sebastian».
fn cada_uno(nombres: &str) -> Vec<String> {
    let suyos = nombres.split(['/', ';']).map(str::trim);
    suyos.filter(|n| !n.is_empty()).map(str::to_owned).collect()
}

/// Con qué se ordena un nombre: «The Beatles» va en la B, «Él» en la E, y el volumen 2 antes que el 10.
fn orden(nombre: &str) -> Vec<Trozo> {
    natural(&sin_articulo(nombre))
}

fn sin_articulo(nombre: &str) -> String {
    let llano = formato::llano(nombre);
    for articulo in ["the ", "los ", "las ", "el ", "la "] {
        if let Some(resto) = llano.strip_prefix(articulo)
            && !resto.is_empty()
        {
            return resto.to_owned();
        }
    }
    llano
}

/// Con qué se ordena un artista: lo que digan sus etiquetas y, si no, su nombre.
fn orden_de(ordenes: &HashMap<String, String>, nombre: &str) -> Vec<Trozo> {
    orden(ordenes.get(nombre).map_or(nombre, String::as_str))
}

impl Indice {
    /// Las canciones por esa columna; dentro de lo que coincide, como van de siempre.
    pub fn por_columna(&self, columna: Columna) -> &[usize] {
        self.por_columna[columna as usize].get_or_init(|| {
            let mut suyas = self.canciones.clone();
            let de = |i: &usize| &self.dicho[*i];
            match columna {
                Columna::Titulo => suyas.sort_by_cached_key(|i| orden(&de(i).titulo)),
                Columna::Artista => {
                    suyas.sort_by_cached_key(|i| orden_de(&self.ordenes, &de(i).artista));
                }
                Columna::Disco => suyas.sort_by_cached_key(|i| orden(&de(i).album)),
                Columna::Dura => suyas.sort_by(|a, b| de(a).dura.total_cmp(&de(b).dura)),
            }
            suyas
        })
    }

    /// Agrupa las canciones.
    pub fn nuevo(fichas: &[Arc<Cancion>]) -> Self {
        let mut ordenes = HashMap::new();
        let mut dicho: Vec<Dicho> = fichas.iter().map(|c| decir(c, &mut ordenes)).collect();
        // Un disco es su título y su carpeta: hay muchos «Grandes éxitos», y uno con muchos artistas es uno solo.
        let mut discos: BTreeMap<(String, PathBuf), Vec<usize>> = BTreeMap::new();
        for (i, c) in fichas.iter().enumerate() {
            let carpeta = carpeta_del_disco(&c.pieza.ruta);
            discos
                .entry((formato::llano(&dicho[i].album), carpeta))
                .or_default()
                .push(i);
        }
        let mut indice = Self::default();
        let cada_uno = discos.into_iter().flat_map(|((titulo, carpeta), suyas)| {
            let libros = por_libros(titulo, suyas, fichas, &dicho);
            libros
                .into_iter()
                .map(move |(titulo, suyas)| (titulo, carpeta.clone(), suyas))
        });
        for (titulo, carpeta, mut suyas) in cada_uno.collect::<Vec<_>>() {
            suyas.sort_by_cached_key(|i| en_el_disco(&fichas[*i]));
            let album = album(&titulo, &carpeta, suyas, fichas, &dicho);
            if album.libro {
                // Se busca también por quien lo lee y por su serie, que no están en cada archivo.
                let suyo = [&album.titulo, &album.artista, &album.serie, &album.narrador];
                let suyo = formato::llano(&suyo.map(String::as_str).join(" "));
                for i in &album.canciones {
                    dicho[*i].llano.push(' ');
                    dicho[*i].llano.push_str(&suyo);
                }
                indice.libros.push(album);
            } else {
                indice.albumes.push(album);
            }
        }
        indice.albumes.sort_by_cached_key(|a| {
            let de = orden_de(&ordenes, &a.artista);
            (de, a.ano, orden(&a.titulo), a.clave.clone())
        });
        // Los de una serie, seguidos y por su número.
        indice.libros.sort_by_cached_key(|a| {
            let de = if a.serie.is_empty() {
                &a.titulo
            } else {
                &a.serie
            };
            (orden(de), a.numero, orden(&a.titulo), a.clave.clone())
        });
        indice.canciones = indice
            .albumes
            .iter()
            .flat_map(|a| a.canciones.iter().copied())
            .collect();
        // Una de varios está en lo de cada uno.
        indice.artistas = grupos(&indice, |i| dicho[i].cada.clone(), *SIN_ARTISTA, &ordenes);
        let genero = |i: usize| vec![dicho[i].genero.clone()];
        indice.generos = grupos(&indice, genero, t!("Sin género"), &HashMap::new());
        let decada = |i: usize| dicho[i].ano.map(|a| a / 10 * 10);
        let suya = |i: usize| vec![decada(i).map_or(String::new(), |n| tf!("Década de {n}"))];
        indice.decadas = grupos(&indice, suya, t!("Sin año"), &HashMap::new());
        indice
            .decadas
            .sort_by_key(|g| std::cmp::Reverse(g.canciones.first().and_then(|i| decada(*i))));
        let compositores = |i: usize| dicho[i].compositores.clone();
        indice.compositores = grupos(&indice, compositores, t!("Sin compositor"), &HashMap::new());
        indice.ordenes = ordenes;
        indice.por_ruta = fichas
            .iter()
            .enumerate()
            .map(|(i, c)| (c.pieza.ruta.clone(), i))
            .collect();
        indice.dicho = dicho;
        indice
    }

    /// El puesto de la canción que está en esa ruta.
    pub fn en(&self, ruta: &Path) -> Option<usize> {
        self.por_ruta.get(ruta).copied()
    }

    /// Un disco o un libro por su clave.
    pub fn album(&self, clave: &str) -> Option<&Album> {
        self.albumes
            .iter()
            .chain(&self.libros)
            .find(|a| a.clave == clave)
    }

    /// El disco o el libro de una canción.
    pub fn album_de(&self, i: usize) -> Option<&Album> {
        self.albumes
            .iter()
            .chain(&self.libros)
            .find(|a| a.canciones.contains(&i))
    }

    /// ¿Tiene una canción todas estas palabras?
    pub fn casa(&self, i: usize, palabras: &[String]) -> bool {
        self.dicho
            .get(i)
            .is_some_and(|d| palabras.iter().all(|p| d.llano.contains(p.as_str())))
    }

    /// Lo que lleva una lista que se hace sola.
    pub fn segun(&self, fichas: &[Arc<Cancion>], r: &Reglas, ahora: i64) -> Vec<usize> {
        const DIA: i64 = 86_400;
        let (artista, genero) = (formato::llano(&r.artista), formato::llano(&r.genero));
        let mut van: Vec<usize> = self
            .canciones
            .iter()
            .copied()
            .filter(|i| {
                let (c, d) = (&fichas[*i], &self.dicho[*i]);
                let llano =
                    |de: &str, que: &str| que.is_empty() || formato::llano(de).contains(que);
                (llano(&d.artista, &artista) || llano(&d.de_quien, &artista))
                    && llano(&d.genero, &genero)
                    && r.desde.is_none_or(|a| d.ano.is_some_and(|x| x >= a))
                    && r.hasta.is_none_or(|a| d.ano.is_some_and(|x| x <= a))
                    && (!r.favoritas || c.oida.favorita)
                    && (!r.sin_oir || c.oida.veces == 0)
                    && c.oida.veces >= r.oidas
                    && (r.dias == 0 || c.anadida >= ahora - i64::from(r.dias) * DIA)
            })
            .collect();
        // Con lo demás igual, se quedan por artista y disco.
        match r.orden {
            PorQue::Recientes => van.sort_by_key(|i| -fichas[*i].anadida),
            PorQue::MasOidas => {
                van.sort_by_key(|i| {
                    std::cmp::Reverse((fichas[*i].oida.veces, fichas[*i].oida.ultima))
                });
            }
            PorQue::Olvidadas => van.sort_by_key(|i| fichas[*i].oida.ultima),
            PorQue::Artista => {}
        }
        if r.tope > 0 {
            van.truncate(r.tope as usize);
        }
        van
    }
}

/// En una carpeta con varios libros sin etiquetas, cada uno por su lado: «Bruma - Book 1 - …» y «Bruma - Book 2 - …». Los
/// capítulos de uno solo, que no dicen ni serie ni quien los lee, siguen juntos.
fn por_libros(
    titulo: String,
    suyas: Vec<usize>,
    fichas: &[Arc<Cancion>],
    dicho: &[Dicho],
) -> Vec<(String, Vec<usize>)> {
    if !titulo.is_empty() || suyas.len() < 2 {
        return vec![(titulo, suyas)];
    }
    let cual = |i: usize| {
        let archivo = fichas[i].pieza.ruta.file_name().unwrap_or_default();
        [&*archivo.to_string_lossy(), dicho[i].titulo.as_str()]
            .into_iter()
            .filter(|_| dicho[i].libro)
            .map(audiolibro::leer)
            .find(|a| a.serie.is_some() || a.narrador.is_some())
            .map(|a| {
                let numero = a.numero.map(|n| n.to_string()).unwrap_or_default();
                let (serie, quien) = (a.serie.unwrap_or_default(), a.narrador.unwrap_or_default());
                formato::llano(&format!("{serie} {numero} {} {quien}", a.titulo))
            })
            .unwrap_or_default()
    };
    let mut libros: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for i in suyas {
        libros.entry(cual(i)).or_default().push(i);
    }
    libros.into_iter().collect()
}

/// La carpeta de un disco. «CD 1» y «CD 2» son del mismo.
fn carpeta_del_disco(ruta: &Path) -> PathBuf {
    let carpeta = ruta.parent().unwrap_or(ruta);
    let suya = disco_de_la_carpeta(ruta).and_then(|_| carpeta.parent());
    suya.unwrap_or(carpeta).to_owned()
}

/// El dos de «CD 2», si está en una carpeta que se llama así.
fn disco_de_la_carpeta(ruta: &Path) -> Option<u32> {
    let nombre = ruta.parent()?.file_name()?;
    let nombre = formato::llano(&nombre.to_string_lossy());
    let resto = ["cd", "disco", "disc", "disk"]
        .iter()
        .find_map(|p| nombre.strip_prefix(p))?;
    let cifras = resto.trim_matches([' ', '-', '_', '.']);
    let vale = cifras.len() <= 2 && cifras.chars().all(|c| c.is_ascii_digit());
    cifras.parse().ok().filter(|_| vale)
}

/// Por disco y número; sin ellos, por el nombre del archivo. El disco que no dice la etiqueta lo dice su carpeta: si no,
/// las partes de «CD 1» y de «CD 2» se oirían mezcladas.
fn en_el_disco(c: &Cancion) -> (u32, u32, Vec<Trozo>) {
    let nada = Etiquetas::default();
    let e = c.propio.sobre(c.e.as_ref().unwrap_or(&nada));
    let nombre = formato::llano(&c.pieza.ruta.to_string_lossy());
    (
        e.disco
            .or_else(|| disco_de_la_carpeta(&c.pieza.ruta))
            .unwrap_or(1),
        e.pista.unwrap_or(u32::MAX),
        natural(&nombre),
    )
}

/// Lo que dice de un audiolibro el nombre de su archivo o, si son varios, el de su carpeta: en los de dentro van los
/// capítulos.
fn lo_que_dice_el_nombre(
    canciones: &[usize],
    carpeta: &Path,
    fichas: &[Arc<Cancion>],
) -> Audiolibro {
    let de = match canciones {
        [solo] => fichas[*solo].pieza.ruta.file_name(),
        _ => carpeta.file_name(),
    };
    de.map(|n| audiolibro::leer(&n.to_string_lossy()))
        .unwrap_or_default()
}

/// ¿Su título viene en las etiquetas, y no del nombre del archivo?
fn titulo_puesto(canciones: &[usize], fichas: &[Arc<Cancion>]) -> bool {
    let nada = Etiquetas::default();
    canciones.first().is_some_and(|i| {
        let c = &fichas[*i];
        let e = c.propio.sobre(c.e.as_ref().unwrap_or(&nada));
        let hay = |t: Option<String>| t.is_some_and(|t| !t.trim().is_empty());
        hay(e.album) || canciones.len() == 1 && hay(e.titulo)
    })
}

fn compositor(c: &Cancion) -> Option<String> {
    let nada = Etiquetas::default();
    let e = c.propio.sobre(c.e.as_ref().unwrap_or(&nada));
    e.compositor
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty())
}

fn album(
    titulo: &str,
    carpeta: &Path,
    canciones: Vec<usize>,
    fichas: &[Arc<Cancion>],
    dicho: &[Dicho],
) -> Album {
    let primero = &dicho[canciones[0]];
    let mayoria = |de: &dyn Fn(&Dicho) -> String| {
        let mut cuentas: BTreeMap<String, usize> = BTreeMap::new();
        for i in &canciones {
            *cuentas.entry(de(&dicho[*i])).or_default() += 1;
        }
        let distintos = cuentas.keys().filter(|k| !k.is_empty()).count();
        let mas = cuentas
            .into_iter()
            .filter(|(k, _)| !k.is_empty())
            .max_by_key(|(_, n)| *n);
        (mas.map(|(k, _)| k).unwrap_or_default(), distintos)
    };
    let (de_quien, _) = mayoria(&|d| d.de_quien.clone());
    let (artista, cuantos) = mayoria(&|d| d.cada.first().cloned().unwrap_or_default());
    let artista = if !de_quien.is_empty() {
        de_quien
    } else if cuantos >= VARIOS {
        t!("Varios artistas").to_owned()
    } else if artista.is_empty() {
        (*SIN_ARTISTA).to_owned()
    } else {
        artista
    };
    let libro = canciones.iter().filter(|i| dicho[**i].libro).count() * 2 > canciones.len();
    let suelta = primero.album.is_empty();
    // Un libro en un solo archivo se llama como él.
    let nombre = if !suelta {
        primero.album.clone()
    } else if libro && canciones.len() == 1 {
        primero.titulo.clone()
    } else {
        carpeta
            .file_name()
            .filter(|_| canciones.len() > 1)
            .map_or_else(
                || (*SIN_DISCO).to_owned(),
                |n| n.to_string_lossy().into_owned(),
            )
    };
    let ano = canciones.iter().filter_map(|i| dicho[*i].ano).max();
    let del_nombre = if libro {
        lo_que_dice_el_nombre(&canciones, carpeta, fichas)
    } else {
        Audiolibro::default()
    };
    // «Archivo de Bruma - Book 2 - El mapa azul», también en su etiqueta.
    let de_la_etiqueta = audiolibro::leer(&nombre);
    let nombre = if !libro {
        nombre
    } else if de_la_etiqueta.serie.is_some() {
        de_la_etiqueta.titulo
    } else if titulo_puesto(&canciones, fichas) {
        nombre
    } else {
        Some(del_nombre.titulo)
            .filter(|t| !t.is_empty())
            .unwrap_or(nombre)
    };
    let (serie, numero) = if libro && de_la_etiqueta.serie.is_some() {
        (de_la_etiqueta.serie, de_la_etiqueta.numero)
    } else {
        (del_nombre.serie, del_nombre.numero)
    };
    let artista = match del_nombre.autor {
        Some(autor) if artista == *SIN_ARTISTA => autor,
        _ => artista,
    };
    // En un audiolibro, el compositor es quien lo lee.
    let narrador = canciones
        .iter()
        .filter(|_| libro)
        .find_map(|i| compositor(&fichas[*i]))
        .filter(|n| *n != artista)
        .or(del_nombre.narrador)
        .unwrap_or_default();
    let huella =
        undaload_engines::hash::sha256_bytes(format!("{titulo}\0{}", carpeta.display()).as_bytes());
    let trae = |i: &&usize| fichas[**i].e.as_ref().is_some_and(|e| e.con_caratula);
    Album {
        clave: huella[..24].to_owned(),
        titulo: nombre,
        artista,
        ano: ano.or(del_nombre.año),
        genero: mayoria(&|d| d.genero.clone()).0,
        anadido: canciones
            .iter()
            .map(|i| fichas[*i].anadida)
            .max()
            .unwrap_or_default(),
        dura: canciones.iter().map(|i| dicho[*i].dura).sum(),
        libro,
        narrador,
        serie: serie.unwrap_or_default(),
        numero,
        con_caratula: *canciones.iter().find(trae).unwrap_or(&canciones[0]),
        canciones,
    }
}

fn grupos(
    indice: &Indice,
    nombres: impl Fn(usize) -> Vec<String>,
    sin_nombre: &str,
    ordenes: &HashMap<String, String>,
) -> Vec<Grupo> {
    let mut hay: BTreeMap<(bool, String), Grupo> = BTreeMap::new();
    for (puesto, a) in indice.albumes.iter().enumerate() {
        for i in &a.canciones {
            let mut suyos = nombres(*i);
            if suyos.is_empty() {
                suyos.push(String::new());
            }
            for suyo in suyos {
                let vacio = suyo.trim().is_empty();
                let g = hay
                    .entry((vacio, sin_articulo(&suyo)))
                    .or_insert_with(|| Grupo {
                        nombre: if vacio { sin_nombre.to_owned() } else { suyo },
                        ..Grupo::default()
                    });
                if g.canciones.last() != Some(i) {
                    g.canciones.push(*i);
                }
                if g.albumes.last() != Some(&puesto) {
                    g.albumes.push(puesto);
                }
            }
        }
    }
    let mut grupos: Vec<_> = hay.into_iter().collect();
    // Lo que no lo dice, al final.
    grupos.sort_by_cached_key(|((vacio, _), g)| (*vacio, orden_de(ordenes, &g.nombre)));
    grupos.into_iter().map(|(_, g)| g).collect()
}

#[cfg(test)]
mod tests {
    use undaload_engines::musica::{Cambios, Oida, Pieza};

    use super::*;

    fn compartidas(fichas: &[Cancion]) -> Vec<Arc<Cancion>> {
        fichas.iter().cloned().map(Arc::new).collect()
    }

    fn cancion(ruta: &str, artista: &str, album: &str, pista: u32) -> Cancion {
        let texto = |t: &str| (!t.is_empty()).then(|| t.to_owned());
        Cancion {
            pieza: Pieza {
                ruta: ruta.into(),
                ..Pieza::default()
            },
            e: Some(Etiquetas {
                titulo: Some(format!("{album} {pista}")),
                artista: texto(artista),
                album: texto(album),
                pista: Some(pista),
                genero: Some("Jazz".into()),
                ano: Some(1900 + pista as u16),
                duracion: 60.0,
                ..Etiquetas::default()
            }),
            ..Cancion::default()
        }
    }

    #[test]
    fn los_discos_se_agrupan_por_su_carpeta_y_no_por_quien_canta() {
        let mut fichas = vec![
            cancion("/m/Uno/CD 2/1.flac", "The Zeta", "Uno", 1),
            cancion("/m/Uno/CD1/2.flac", "The Zeta", "Uno", 2),
            cancion("/m/Uno/CD1/1.flac", "The Zeta", "Uno", 1),
            cancion("/m/Éxitos A/1.flac", "Ana", "Éxitos", 1),
            cancion("/m/Éxitos B/1.flac", "Bea", "Éxitos", 1),
        ];
        fichas[0].e.as_mut().expect("tiene").disco = Some(2);
        for (i, quien) in ["Ana", "Bea", "Caz"].iter().enumerate() {
            let n = i as u32 + 1;
            fichas.push(cancion(&format!("/m/Mezcla/{n}.mp3"), quien, "Mezcla", n));
        }
        let x = Indice::nuevo(&compartidas(&fichas));
        let hay: Vec<_> = x
            .albumes
            .iter()
            .map(|a| (a.artista.as_str(), a.titulo.as_str(), a.canciones.clone()))
            .collect();
        assert_eq!(
            hay,
            [
                ("Ana", "Éxitos", vec![3]),
                ("Bea", "Éxitos", vec![4]),
                ("Varios artistas", "Mezcla", vec![5, 6, 7]),
                ("The Zeta", "Uno", vec![2, 1, 0]),
            ]
        );
        let artistas: Vec<_> = x.artistas.iter().map(|g| g.nombre.as_str()).collect();
        assert_eq!(artistas, ["Ana", "Bea", "Caz", "The Zeta"]);
        assert_eq!(x.artistas[0].albumes.len(), 2, "el suyo y la mezcla");
        assert_eq!((x.generos.len(), x.generos[0].canciones.len()), (1, 8));
        assert_eq!(x.en(Path::new("/m/Mezcla/2.mp3")), Some(6));
        assert!(x.casa(3, &["exitos".into(), "ana".into()]) && !x.casa(4, &["ana".into()]));
    }

    /// La última década va primero, lo que no lo dice va al final, y quien lee un audiolibro no es un compositor.
    #[test]
    fn se_junta_por_decada_y_por_quien_la_escribio() {
        let mut fichas: Vec<Cancion> = (1..=4)
            .map(|n| cancion(&format!("/m/Mezcla/{n}.mp3"), "Ana", "Mezcla", n))
            .collect();
        for (c, (ano, quien)) in fichas.iter_mut().zip([
            (Some(1968), "Lennon/McCartney"),
            (Some(1994), "Bach, Johann Sebastian"),
            (Some(1961), "McCartney"),
            (None, ""),
        ]) {
            let e = c.e.as_mut().expect("tiene");
            e.ano = ano;
            e.compositor = Some(quien.to_owned());
        }
        let mut libro = cancion("/l/Un libro.m4b", "Bea", "Un libro", 1);
        libro.e.as_mut().expect("tiene").compositor = Some("Quien lo lee".to_owned());
        fichas.push(libro);
        let x = Indice::nuevo(&compartidas(&fichas));
        let dice = |grupos: &[Grupo]| -> Vec<(String, usize)> {
            let suyos = grupos.iter();
            suyos
                .map(|g| (g.nombre.clone(), g.canciones.len()))
                .collect()
        };
        let uno = |nombre: &str, n| (nombre.to_owned(), n);
        assert_eq!(
            dice(&x.decadas),
            [
                uno("Década de 1990", 1),
                uno("Década de 1960", 2),
                uno("Sin año", 1)
            ]
        );
        assert_eq!(
            dice(&x.compositores),
            [
                uno("Bach, Johann Sebastian", 1),
                uno("Lennon", 1),
                uno("McCartney", 2),
                uno("Sin compositor", 1)
            ]
        );
        assert!(x.casa(0, &["lennon".into()]), "también se busca por él");
        assert!(Junta::DE_GENEROS.iter().all(|j| j.sirve(&x)));
        // Sin nada que lo diga no se ofrece.
        for c in &mut fichas {
            let e = c.e.as_mut().expect("tiene");
            (e.ano, e.compositor) = (None, None);
        }
        let x = Indice::nuevo(&compartidas(&fichas));
        assert!(!Junta::Decadas.sirve(&x) && !Junta::Compositores.sirve(&x));
    }

    /// Una canción de dos está en lo de los dos, y no hace de su disco un recopilatorio.
    #[test]
    fn la_de_varios_esta_en_lo_de_cada_uno_y_se_ordena_como_dicen_sus_etiquetas() {
        let mut fichas = vec![
            cancion("/m/Bruma/1.mp3", "Zoe", "Bruma", 1),
            cancion("/m/Bruma/2.mp3", "Zoe", "Bruma", 2),
            cancion("/m/Bruma/3.mp3", "Zoe", "Bruma", 3),
            cancion("/m/Mar/1.mp3", "Bea", "Mar", 1),
        ];
        for (c, otro) in fichas.iter_mut().zip(["Luis", "Eva", "Mar"]) {
            let e = c.e.as_mut().expect("tiene");
            e.con = Some(vec![otro.into()]);
        }
        fichas[3].e.as_mut().expect("tiene").orden_artista = Some("Zzz".into());
        let x = Indice::nuevo(&compartidas(&fichas));
        assert_eq!(x.dicho[0].artista, "Zoe, Luis");
        let artistas: Vec<_> = x.artistas.iter().map(|g| g.nombre.as_str()).collect();
        assert_eq!(artistas, ["Eva", "Luis", "Mar", "Zoe", "Bea"]);
        assert_eq!(x.artistas[1].canciones, [0]);
        assert_eq!(x.albumes[0].artista, "Zoe");
        assert!(x.casa(1, &["eva".into()]));
    }

    /// Con la numeración empezando otra vez en cada disco y sin decir cuál es, salían la 1 de cada uno, la 2 de cada uno…
    #[test]
    fn sin_etiqueta_de_disco_manda_su_carpeta() {
        let mut fichas = vec![
            cancion("/m/Bruma/CD 2/01.mp3", "Ana", "Bruma", 1),
            cancion("/m/Bruma/CD 1/02.mp3", "Ana", "Bruma", 2),
            cancion("/m/Bruma/CD 10/01.mp3", "Ana", "Bruma", 1),
            cancion("/m/Bruma/Disco 1/01.mp3", "Ana", "Bruma", 1),
        ];
        let orden = |f: &[Cancion]| {
            let x = Indice::nuevo(&compartidas(f));
            assert_eq!(x.albumes.len(), 1);
            x.albumes[0].canciones.clone()
        };
        assert_eq!(orden(&fichas), [3, 1, 0, 2]);
        // Lo que dice la etiqueta manda sobre la carpeta.
        fichas[2].e.as_mut().expect("tiene").disco = Some(1);
        fichas[2].e.as_mut().expect("tiene").pista = Some(3);
        assert_eq!(orden(&fichas), [3, 1, 2, 0]);
    }

    #[test]
    fn de_un_audiolibro_se_sabe_su_serie_su_numero_y_quien_lo_lee() {
        let sin_etiquetas = |ruta: &str| Cancion {
            pieza: Pieza {
                ruta: ruta.into(),
                ..Pieza::default()
            },
            e: Some(Etiquetas {
                duracion: 60.0,
                ..Etiquetas::default()
            }),
            ..Cancion::default()
        };
        let mut con_etiquetas = sin_etiquetas("/m/b.m4b");
        con_etiquetas.e = Some(Etiquetas {
            titulo: Some("Bruma - Book 1 - La puerta de sal".into()),
            artista: Some("Iria Sanz".into()),
            compositor: Some("Alba Neri".into()),
            ..Etiquetas::default()
        });
        let fichas = vec![
            sin_etiquetas("/m/Bruma - Book 10 - La última lámpara {Nora Val}.m4b"),
            sin_etiquetas("/m/Bruma - Book 2 - El mapa azul {Nora Val}.m4b"),
            // En varios archivos lo dice la carpeta: los nombres son de los capítulos.
            sin_etiquetas("/m/Audiolibros/Iria Sanz - Arena - Book 3 - La duna/01.mp3"),
            sin_etiquetas("/m/Audiolibros/Iria Sanz - Arena - Book 3 - La duna/02.mp3"),
            con_etiquetas,
        ];
        let x = Indice::nuevo(&compartidas(&fichas));
        let dicho: Vec<_> = x
            .libros
            .iter()
            .map(|a| {
                let numero = a.numero.map(|n| n.to_string()).unwrap_or_default();
                format!(
                    "{}|{numero}|{}|{}|{}",
                    a.serie, a.titulo, a.artista, a.narrador
                )
            })
            .collect();
        assert_eq!(
            dicho,
            [
                "Arena|3|La duna|Iria Sanz|".to_owned(),
                "Bruma|1|La puerta de sal|Iria Sanz|Alba Neri".to_owned(),
                format!("Bruma|2|El mapa azul|{}|Nora Val", *SIN_ARTISTA),
                format!("Bruma|10|La última lámpara|{}|Nora Val", *SIN_ARTISTA),
            ]
        );
        assert!(x.casa(1, &["nora".to_owned(), "azul".to_owned()]));
        assert!(!x.casa(1, &["alba".to_owned()]));
    }

    #[test]
    fn un_audiolibro_va_aparte_y_la_persona_manda() {
        let mut fichas = vec![
            cancion("/m/El Quijote.m4b", "Cervantes", "", 1),
            cancion("/m/Audiolibros/Platero/1.mp3", "Juan Ramón", "Platero", 1),
            cancion("/m/Disco/1.mp3", "Ana", "Disco", 1),
        ];
        let x = Indice::nuevo(&compartidas(&fichas));
        let libros: Vec<_> = x.libros.iter().map(|a| a.titulo.as_str()).collect();
        assert_eq!(
            libros,
            [" 1", "Platero"],
            "sin disco se llama como el archivo"
        );
        assert_eq!((x.albumes.len(), x.canciones.len()), (1, 1));
        fichas[1].oida.libro = Some(false);
        fichas[2].oida.libro = Some(true);
        let x = Indice::nuevo(&compartidas(&fichas));
        assert_eq!(x.albumes[0].titulo, "Platero");
        assert_eq!(x.libros.len(), 2);
    }

    #[test]
    fn lo_cambiado_por_la_persona_es_lo_que_se_ve() {
        let mut c = cancion("/m/a.mp3", "Ana", "Disco", 1);
        c.propio = Cambios {
            artista: Some("Otra".into()),
            ..Cambios::default()
        };
        let x = Indice::nuevo(&compartidas(&[c, Cancion::default()]));
        assert_eq!(x.dicho[0].artista, "Otra");
        assert_eq!(
            x.artistas.last().map(|g| g.nombre.as_str()),
            Some(*SIN_ARTISTA)
        );
    }

    #[test]
    fn una_lista_que_se_hace_sola_cumple_sus_reglas() {
        let mut fichas: Vec<Cancion> = (1..=6)
            .map(|n| cancion(&format!("/m/D/{n}.mp3"), "Ana", "D", n))
            .collect();
        for (i, c) in fichas.iter_mut().enumerate() {
            c.anadida = 1_000_000 + i as i64 * 86_400;
            c.oida = Oida {
                veces: (i % 3) as u32,
                favorita: i % 2 == 0,
                ..Oida::default()
            };
        }
        let x = Indice::nuevo(&compartidas(&fichas));
        let ahora = fichas[5].anadida;
        let con = |r: Reglas| x.segun(&compartidas(&fichas), &r, ahora);
        assert_eq!(con(Reglas::default()), [5, 4, 3, 2, 1, 0]);
        let r = Reglas {
            favoritas: true,
            tope: 2,
            ..Reglas::default()
        };
        assert_eq!(con(r), [4, 2]);
        let r = Reglas {
            sin_oir: true,
            orden: PorQue::Artista,
            ..Reglas::default()
        };
        assert_eq!(con(r), [0, 3]);
        let r = Reglas {
            dias: 2,
            desde: Some(1905),
            ..Reglas::default()
        };
        assert_eq!(con(r), [5, 4]);
        let r = Reglas {
            oidas: 1,
            orden: PorQue::MasOidas,
            ..Reglas::default()
        };
        assert_eq!(con(r)[..2], [2, 5]);
        let r = Reglas {
            artista: "nadie".into(),
            ..Reglas::default()
        };
        assert!(con(r).is_empty());
    }

    /// «Vol. 10» va detrás de «Vol. 9», como en el Finder.
    #[test]
    fn los_numeros_se_ordenan_como_numeros() {
        let mut discos = ["Vol. 10", "Vol. 2", "The Vol. 1", "vol. 9"];
        discos.sort_by_cached_key(|d| orden(d));
        assert_eq!(discos, ["The Vol. 1", "Vol. 2", "vol. 9", "Vol. 10"]);
    }
}
