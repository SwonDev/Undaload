//! Lo que no va por temporadas: una fila por película, disco, libro, juego, versión o tamaño, con sus copias
//! debajo.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use super::nombres::{es_neutra, sin_articulo};
use super::{Bloque, Clase, Copia, Cuerpo, Familia, Nombres, Relacion};
use crate::audiolibro;
use crate::category::Category;
use crate::fichas::{Ficha, Obra};
use crate::idioma::Lengua;
use crate::piezas;
use crate::publicacion::Especie;
use crate::publicacion::nombre_llano;

/// Una obra dentro de un bloque.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fila {
    /// Con qué se la reconoce aunque lleguen más.
    pub clave: String,
    /// Cómo se llama.
    pub nombre: String,
    /// De qué año es.
    pub año: Option<u16>,
    /// Qué número hace en su serie.
    pub orden: Option<u32>,
    /// Sus copias por su puesto en la lista, la mejor delante.
    pub copias: Vec<usize>,
    /// En qué idiomas hay algo que se pueda bajar, con la mejor de cada uno.
    pub lenguas: Vec<(Lengua, usize)>,
    /// Las partes de las que se compone, en su orden, cuando no hay ninguna copia que lo traiga entero: las pistas
    /// de un disco, los trozos de un archivo partido. Se bajan todas o ninguna sirve.
    pub partes: Vec<Parte>,
}

/// Una parte de algo que se publica a trozos.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parte {
    /// Su puesto en la lista de copias.
    pub copia: usize,
    /// Qué número hace.
    pub numero: Option<u32>,
    /// Cómo se llama, sin el disco delante.
    pub nombre: String,
}

impl Fila {
    /// La que conviene bajar.
    #[must_use]
    pub fn mejor(&self) -> Option<usize> {
        self.copias.first().copied()
    }

    /// Lo que hay que bajar para tenerla: una copia o, si viene a trozos, todos.
    #[must_use]
    pub fn lo_que_se_baja(&self) -> Vec<usize> {
        if self.partes.is_empty() {
            self.mejor().into_iter().collect()
        } else {
            self.partes.iter().map(|p| p.copia).collect()
        }
    }
}

/// Con lo que empieza la clave de un archivo partido en trozos.
pub const TROZOS: &str = "trozos ";

/// Con lo que empieza la clave de lo que consta en los datos públicos.
const PUBLICA: &str = "publica ";

/// Lo que hace falta para repartir en filas.
pub(super) struct Contexto<'a> {
    pub copias: &'a [Copia<'a>],
    pub relaciones: &'a [Relacion],
    pub ficha: Option<&'a Ficha>,
    pub nombres: &'a Nombres,
    pub familia: Familia,
    /// Cómo se titula la obra: así se llaman sus copias, las escriba quien las escriba.
    pub titulo: &'a str,
    /// El año que se ha pedido.
    pub año: Option<u16>,
    /// Las películas que se llaman justo como lo buscado.
    pub homonimas: Vec<Homonima>,
    /// Si lo buscado es un disco, y no quien lo hizo, de quién es, en palabras: su nombre es el del disco y no se le quita.
    pub disco_de: Option<Vec<String>>,
}

/// Una de las películas que se llaman igual.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Homonima {
    clave: String,
    nombre: Option<String>,
    año: u16,
}

/// Cómo se agrupa una copia dentro de su bloque.
struct Sitio {
    /// Copias con la misma son la misma obra.
    clave: String,
    nombre: String,
    año: Option<u16>,
    orden: Option<u32>,
    /// La serie de libros de la que es.
    serie: Option<String>,
}

/// Los bloques que salen de las copias de una clase: uno, salvo en los libros, que van por series.
pub(super) fn bloques(clase: Clase, copias: &[usize], c: &Contexto<'_>) -> Vec<Bloque> {
    /// Las filas de una serie, cada una con sus copias, por su clave.
    type Filas = BTreeMap<String, (Sitio, Vec<usize>)>;
    let mut series: BTreeMap<Option<String>, Filas> = BTreeMap::new();
    for &i in copias {
        let sitio = sitio_de(clase, i, c);
        let suya = series
            .entry(
                sitio
                    .serie
                    .as_deref()
                    .map(|s| sin_articulo(&nombre_llano(s)).join(" ")),
            )
            .or_default();
        match suya.get_mut(&sitio.clave) {
            Some((ya, suyas)) => {
                suyas.push(i);
                ya.año = ya.año.or(sitio.año);
                ya.orden = ya.orden.or(sitio.orden);
            }
            None => {
                suya.insert(sitio.clave.clone(), (sitio, vec![i]));
            }
        }
    }
    // Una serie de un solo libro no hace un bloque aparte.
    let mut sueltos = series.remove(&None).unwrap_or_default();
    let (con_varios, de_uno): (Vec<_>, Vec<_>) =
        series.into_values().partition(|filas| filas.len() > 1);
    for (clave, (sitio, copias)) in de_uno.into_iter().flatten() {
        // El mismo libro puede estar ya sin decir su serie: sus copias se juntan.
        let (ya, suyas) = sueltos.entry(clave).or_insert_with(|| (sitio, Vec::new()));
        ya.año = ya
            .año
            .or_else(|| copias.iter().find_map(|&i| c.copias[i].lectura.año));
        suyas.extend(copias);
    }
    let hay_series = !con_varios.is_empty();
    let mut salida: Vec<Bloque> = con_varios
        .into_iter()
        .map(|filas| {
            // El nombre de la serie, como lo escribe la fila que más copias tiene.
            let de = filas
                .values()
                .max_by_key(|(_, copias)| copias.len())
                .and_then(|(s, _)| s.serie.clone());
            Bloque {
                clase,
                de,
                cuerpo: Cuerpo::Filas(en_filas(clase, filas, c)),
            }
        })
        .collect();
    salida.sort_by_key(|b| Reverse(b.copias()));
    if !sueltos.is_empty() {
        salida.push(Bloque {
            clase,
            de: (hay_series && clase == Clase::Libros).then(|| "Otros libros".to_owned()),
            cuerpo: Cuerpo::Filas(en_filas(clase, sueltos, c)),
        });
    }
    salida
}

fn en_filas(
    clase: Clase,
    filas: BTreeMap<String, (Sitio, Vec<usize>)>,
    c: &Contexto<'_>,
) -> Vec<Fila> {
    let mut filas: Vec<Fila> = filas
        .into_values()
        .map(|(sitio, mut copias)| {
            let partes = partes_de(&copias, c);
            copias.sort_by_key(|&i| {
                let copia = &c.copias[i];
                (
                    parte_de(copia).is_some(),
                    !ya(copia),
                    copia.aqui == Some(false),
                    Reverse(copia.nota),
                )
            });
            let mut lenguas: Vec<(Lengua, usize)> = Vec::new();
            for &i in &copias {
                let copia = &c.copias[i];
                let lengua = copia.lectura.lengua;
                if ya(copia) && !lenguas.iter().any(|(l, _)| *l == lengua) {
                    lenguas.push((lengua, i));
                }
            }
            lenguas.sort_by_key(|(l, _)| *l);
            Fila {
                clave: sitio.clave,
                nombre: sitio.nombre,
                año: sitio.año,
                orden: sitio.orden,
                copias,
                lenguas,
                partes,
            }
        })
        .collect();
    let muchas = filas.len() > 12;
    let puntos = |f: &Fila| f.mejor().map_or(0, |i| c.copias[i].nota);
    match clase {
        // Del año que se ha pedido, y por año. Lo que no lo dice, detrás. Delante, lo que consta o tiene varias
        // copias: de un grupo conocido hay cien grabaciones sueltas.
        Clase::Peliculas | Clase::Discos | Clase::Directos => {
            // Las de quien hace cine van de más a menos conocidas, como en su ficha: hay quien hizo quinientas.
            let puesto = |f: &Fila| {
                let suya = c.ficha.filter(|x| x.de_cine())?;
                let id = f.clave.strip_prefix(PUBLICA);
                let donde = suya.obras.iter().position(|o| Some(o.id.as_str()) == id);
                Some(donde.unwrap_or(usize::MAX))
            };
            // De un disco, delante el que dice que es de quien lo hizo: «Marea alta», a secas, puede ser de cualquiera.
            let de_otro = |f: &Fila| {
                let suyo = c.disco_de.as_ref().filter(|q| !q.is_empty());
                suyo.is_some_and(|q| {
                    let dice = nombre_llano(&f.nombre);
                    !q.iter().all(|p| dice.contains(p))
                })
            };
            filas.sort_by_cached_key(|f| {
                let conocida = !muchas || f.clave.starts_with(PUBLICA) || f.copias.len() > 1;
                (
                    c.año.is_some() && f.año != c.año,
                    de_otro(f),
                    puesto(f),
                    lejania(f, c),
                    !conocida,
                    f.año.is_none(),
                    f.año,
                    f.nombre.clone(),
                )
            });
        }
        Clase::Libros | Clase::Comics | Clase::Audiolibros => {
            filas.sort_by_cached_key(|f| {
                (
                    f.orden.is_none(),
                    f.orden,
                    Reverse(f.copias.len()),
                    f.nombre.clone(),
                )
            });
        }
        // Lo que publican sus autores, delante; después, lo que va en este Mac y la versión más nueva. De los
        // modelos, del más pequeño al mayor.
        Clase::Programas => filas.sort_by_cached_key(|f| {
            // Una de prueba va detrás de cualquiera acabada.
            let la_suya = |f: &Fila| {
                let v = f
                    .mejor()
                    .and_then(|i| c.copias[i].programa)?
                    .version
                    .clone()?;
                Some((!v.de_prueba(), v))
            };
            let suya = |que: fn(&Copia<'_>) -> bool| f.mejor().is_some_and(|i| que(&c.copias[i]));
            (
                !suya(|c| c.oficial),
                suya(|c| c.aqui == Some(false)),
                Reverse(la_suya(f)),
                Reverse(puntos(f)),
            )
        }),
        // Primero el modelo tal cual en todos sus tamaños; después, sus variantes para otras cosas.
        Clase::Modelos => {
            filas.sort_by_cached_key(|f| {
                let variante = nombre_llano(&f.nombre).iter().skip(1).any(|p| {
                    !p.starts_with(|c: char| c.is_ascii_digit())
                        && !matches!(
                            p.as_str(),
                            "instruct" | "base" | "chat" | "it" | "a3b" | "a22b" | "b"
                        )
                });
                (
                    variante,
                    medida(&f.nombre).unwrap_or(u32::MAX),
                    Reverse(puntos(f)),
                )
            });
        }
        _ => filas.sort_by_cached_key(|f| (lejania(f, c), Reverse(puntos(f)), f.nombre.clone())),
    }
    // En cualquier bloque, delante lo que se puede bajar ya: de lo que no comparte nadie solo queda esperar.
    filas.sort_by_key(|f| !f.lo_que_se_baja().iter().all(|&i| ya(&c.copias[i])));
    filas
}

/// Cómo viene un libro, que no es parte de su nombre.
pub(super) const DE_LEER: [&str; 9] = [
    "epub", "pdf", "mobi", "azw3", "fb2", "djvu", "txt", "ebook", "retail",
];

/// Las filas que se llaman justo así y tienen más copias, delante.
pub(super) fn las_que_mas_hay_delante(filas: &mut [Fila], relaciones: &[Relacion]) {
    filas.sort_by_key(|f| {
        let es = f.copias.iter().any(|&i| relaciones[i] == Relacion::Es);
        (!es, Reverse(f.copias.len()))
    });
}

/// ¿Se puede bajar ahora? Que no conste cuántos lo comparten no es que no lo comparta nadie.
fn ya(copia: &Copia<'_>) -> bool {
    copia.se_puede && copia.quienes != Some(0)
}

/// Cuánto se aleja de lo pedido lo que hay en una fila: se llama igual, consta o sigue con otras palabras.
fn lejania(f: &Fila, c: &Contexto<'_>) -> u8 {
    let es = |i: &usize| c.relaciones[*i] == Relacion::Es;
    if f.copias.iter().any(es) {
        0
    } else if f.clave.starts_with(PUBLICA) {
        1
    } else {
        2
    }
}

/// Qué parte es una copia que no va entera.
fn parte_de(copia: &Copia<'_>) -> Option<(Option<u32>, String)> {
    if let Some(t) = piezas::trozo(copia.titulo) {
        return Some((Some(t.numero), tf!("Trozo {}", t.numero)));
    }
    let suena = piezas::extension(copia.titulo).is_some_and(|e| SUENAN.contains(&e.as_str()));
    let p = piezas::de_paquete(copia.titulo).filter(|_| suena)?;
    Some(piezas::pista(p.archivo))
}

/// Las partes de una fila. Con una copia que lo traiga entero y se pueda bajar, ninguna hace falta.
fn partes_de(copias: &[usize], c: &Contexto<'_>) -> Vec<Parte> {
    let entera = |i: &usize| parte_de(&c.copias[*i]).is_none() && ya(&c.copias[*i]);
    if copias.iter().any(entera) {
        return Vec::new();
    }
    // La misma pista de dos sitios cuenta una vez: la que mejor llegue.
    let mut mejores: BTreeMap<(Option<u32>, String), Parte> = BTreeMap::new();
    for &i in copias {
        let Some((numero, nombre)) = parte_de(&c.copias[i]) else {
            continue;
        };
        let clave = (numero, nombre_llano(&nombre).join(" "));
        let conviene = |i: usize| (ya(&c.copias[i]), c.copias[i].nota);
        let nueva = Parte {
            copia: i,
            numero,
            nombre,
        };
        match mejores.get_mut(&clave) {
            Some(ya_puesta) if conviene(ya_puesta.copia) < conviene(i) => *ya_puesta = nueva,
            Some(_) => {}
            None => {
                mejores.insert(clave, nueva);
            }
        }
    }
    let mut partes: Vec<Parte> = mejores.into_values().collect();
    // Lo que no lleva número va detrás de lo que sí.
    partes.sort_by_key(|p| p.numero.is_none());
    partes
}

/// Los archivos que suenan.
const SUENAN: [&str; 9] = [
    "mp3", "flac", "m4a", "ogg", "opus", "wav", "aac", "alac", "wma",
];

/// ¿Es una canción suelta, y no un disco?
pub(super) fn es_una_cancion(copia: &Copia<'_>) -> bool {
    piezas::extension(copia.titulo).is_some_and(|e| SUENAN.contains(&e.as_str()))
        && !piezas::de_paquete(copia.titulo).is_some_and(|p| p.carpeta.is_some())
}

/// ¿Ocupa tan poco que no puede ser una película? Un corto de diez minutos a la peor calidad pasa de esto.
pub(super) fn no_llega_a_pelicula(copia: &Copia<'_>) -> bool {
    const MINIMO: u64 = 15_000_000;
    copia.lectura.numero.is_none()
        && copia.bytes.is_some_and(|b| b < MINIMO)
        && piezas::trozo(copia.titulo).is_none()
}

/// Palabras que dicen qué clase de cosa es y no cómo se llama: «Third Open Movie», «Animated Short Film».
const DESCRIBE: [&str; 24] = [
    "open",
    "short",
    "corto",
    "cortometraje",
    "largometraje",
    "animated",
    "animation",
    "animacion",
    "animado",
    "animada",
    "cgi",
    "3d",
    "2d",
    "official",
    "oficial",
    "free",
    "libre",
    "project",
    "proyecto",
    "fundacion",
    "foundation",
    "dvdset",
    "anti",
    "banding",
];
/// Cómo se oye o se lee, y para qué teles se hizo.
const SUBTITULADA: [&str; 16] = [
    "subtitulos",
    "subtitulado",
    "subtitulada",
    "subtitled",
    "subtitles",
    "doblada",
    "doblado",
    "doblaje",
    "dubbed",
    "vo",
    "vos",
    "ov",
    "swesub",
    "nlsubs",
    "ntsc",
    "pal",
];

/// Lo que de verdad distingue lo que sigue al nombre: sin lo técnico, sin el montaje y sin quién la hizo.
fn lo_propio(resto: &[String]) -> Vec<&str> {
    // «… by Blender Foundation»: desde ahí es la firma.
    let hasta = resto
        .iter()
        .position(|p| matches!(p.as_str(), "by" | "por"))
        .unwrap_or(resto.len());
    let resto = &resto[..hasta];
    // «Third Open Movie», «Estudio VFX Open Movie», «Animated Short Film»: todo dice qué clase de corto es y de
    // quién. Lo que hace un aficionado, no: ese es otro.
    let de_encargo = resto.windows(2).any(|w| {
        matches!(w[0].as_str(), "open" | "short") && matches!(w[1].as_str(), "movie" | "film")
    }) && !resto.iter().any(|p| p == "fan");
    if de_encargo {
        return Vec::new();
    }
    resto
        .iter()
        .map(String::as_str)
        .filter(|p| {
            !(es_neutra(p)
                || DE_EDICION.contains(p)
                || DESCRIBE.contains(p)
                || SUBTITULADA.contains(p)
                || piezas::extension(&format!("x.{p}")).is_some()
                || piezas::es_tecnica(p))
        })
        .collect()
}

/// «Sintel 2048 stereo» y «Sintel - Open Movie by Blender Foundation» son la obra: lo que sigue a su nombre habla de la
/// copia o de quién la hizo.
pub(super) fn sin_lo_de_la_copia(
    copia: &Copia<'_>,
    relacion: Relacion,
    ficha: Option<&Ficha>,
) -> Relacion {
    let de_ver = matches!(
        copia.categoria,
        Category::Movies | Category::Tv | Category::Anime | Category::Otros
    ) || copia.lectura.de_video;
    match &relacion {
        Relacion::Deriva(resto)
            if de_ver
                && copia.lectura.especie.is_none_or(|e| e == Especie::Pelicula)
                && lo_propio(resto).is_empty()
                && !es_de_las_publicas(copia, &relacion, ficha) =>
        {
            Relacion::Es
        }
        _ => relacion,
    }
}

/// Los años que dice un título: el que se ha leído como suyo y los demás, menos si va el primero («1917», «2001: …»).
fn años_que_dice(copia: &Copia<'_>) -> Vec<u16> {
    let mut años: Vec<u16> = copia.lectura.año.into_iter().collect();
    for p in nombre_llano(copia.titulo).iter().skip(1) {
        // 1920 y 2048 son también lo que mide una imagen.
        let año = p
            .parse::<u16>()
            .ok()
            .filter(|a| p.len() == 4 && (1890..2080).contains(a) && !matches!(a, 1920 | 2048));
        años.extend(año.filter(|a| !años.contains(a)));
    }
    años
}

/// Las películas que se llaman justo como lo buscado: las que constan o, si no consta ninguna, las de los años que
/// repiten sus copias. Con una sola, una copia que no dice el año es de esa; con dos, no se sabe.
pub(super) fn homonimas(
    copias: &[Copia<'_>],
    relaciones: &[Relacion],
    nombres: &Nombres,
    ficha: Option<&Ficha>,
) -> Vec<Homonima> {
    let publicas: Vec<Homonima> = ficha
        .into_iter()
        .flat_map(|f| &f.obras)
        .filter(|o| o.clase == Clase::Peliculas)
        .filter(|o| nombres.es_uno(sin_articulo(&nombre_llano(&o.nombre))))
        .filter_map(|o| {
            Some(Homonima {
                clave: format!("{PUBLICA}{}", o.id),
                nombre: Some(o.nombre.clone()),
                año: o.año?,
            })
        })
        .collect();
    // Los años que dice cada copia y cuánta gente la comparte. «Metropolis 1927 (2010 Restored)» dice dos.
    let mut quedan: Vec<(Vec<u16>, u64)> = copias
        .iter()
        .zip(relaciones)
        .filter(|(c, r)| {
            let de_cine = matches!(c.categoria, Category::Movies | Category::Otros);
            **r == Relacion::Es && de_cine && !c.plataforma && c.lectura.año.is_some()
        })
        .map(|(c, _)| (años_que_dice(c), c.quienes.unwrap_or(0)))
        .collect();
    // Si consta alguna, un año suelto es una errata; si no, es lo único que se sabe.
    let bastan = if publicas.is_empty() { 1 } else { 2 };
    let mut suyas = publicas;
    // El que más copias dicen es una película, y las que lo dicen ya no cuentan para las demás.
    loop {
        quedan.retain(|(años, _)| {
            let es_de = |h: &Homonima| años.iter().any(|a| h.año.abs_diff(*a) <= 1);
            !suyas.iter().any(es_de)
        });
        let mut votos: BTreeMap<u16, (usize, u64)> = BTreeMap::new();
        for (años, gente) in &quedan {
            for año in años {
                let suyos = votos.entry(*año).or_default();
                suyos.0 += 1;
                suyos.1 += gente;
            }
        }
        let mas_dicho = votos
            .into_iter()
            .max_by_key(|(año, votos)| (*votos, Reverse(*año)));
        let Some((año, _)) = mas_dicho.filter(|(_, (n, _))| *n >= bastan) else {
            break;
        };
        let mut del_año = ficha
            .into_iter()
            .flat_map(|f| &f.obras)
            .filter(|o| o.clase == Clase::Peliculas && o.año == Some(año));
        let publica = del_año.next().filter(|_| del_año.next().is_none());
        suyas.push(Homonima {
            clave: publica.map_or_else(|| format!("de {año}"), |o| format!("{PUBLICA}{}", o.id)),
            nombre: publica.map(|o| o.nombre.clone()),
            año,
        });
    }
    suyas
}

fn sitio_de(clase: Clase, i: usize, c: &Contexto<'_>) -> Sitio {
    let copia = &c.copias[i];
    if let Some(t) = piezas::trozo(copia.titulo) {
        return Sitio {
            clave: format!("{TROZOS}{}", t.de),
            nombre: limpio(&sin_parentesis(&t.nombre.replace('_', " "))),
            año: None,
            orden: None,
            serie: None,
        };
    }
    // De una pista se lee el disco: «Paquete - Disco/07 - Pista.mp3».
    if let Some(disco) = disco_de(clase, copia) {
        let suyo = Copia {
            titulo: disco,
            visible: disco,
            ..*copia
        };
        return match clase {
            Clase::Discos | Clase::Directos | Clase::Recopilatorios
                if c.familia == Familia::Artista =>
            {
                de_disco(clase, &suyo, c)
            }
            _ => de_musica(&suyo),
        };
    }
    match clase {
        Clase::Canciones => de_cancion(copia, &c.relaciones[i], c),
        Clase::BandaSonora => de_musica(copia),
        Clase::Peliculas => de_pelicula(copia, &c.relaciones[i], c),
        Clase::Discos | Clase::Directos | Clase::Recopilatorios
            if c.familia == Familia::Artista =>
        {
            de_disco(clase, copia, c)
        }
        Clase::Libros | Clase::Audiolibros => de_libro(copia, c),
        Clase::Modelos => de_modelo(copia),
        Clase::Programas => de_programa(copia),
        Clase::Juego | Clase::OtrasMaquinas | Clase::Ampliaciones => de_juego(clase, copia, c),
        // «Shippuden» y «Shippuuden» son la misma: una letra doblada no hace otra serie.
        Clase::Derivadas => {
            let mut letras: Vec<char> = copia.lectura.nombre.join(" ").chars().collect();
            letras.dedup_by(|a, b| a == b && a.is_alphabetic());
            suelto(copia, letras.into_iter().collect())
        }
        // Una sola fila: son copias de lo mismo que no dicen de qué temporada.
        Clase::SinTemporada => Sitio {
            clave: "obra".to_owned(),
            nombre: "Copias que no dicen cuál es".to_owned(),
            año: None,
            orden: None,
            serie: None,
        },
        _ => {
            let clave = nombre_llano(copia.visible)
                .into_iter()
                .filter(|p| !es_neutra(p) && !es_version(p))
                .collect::<Vec<_>>()
                .join(" ");
            suelto(copia, clave)
        }
    }
}

/// El disco del que sale una pista, si se publica con él.
fn disco_de<'a>(clase: Clase, copia: &Copia<'a>) -> Option<&'a str> {
    let de_musica = matches!(
        clase,
        Clase::BandaSonora | Clase::Discos | Clase::Directos | Clase::Recopilatorios
    );
    if !de_musica || parte_de(copia).is_none() {
        return None;
    }
    let p = piezas::de_paquete(copia.titulo)?;
    Some(p.carpeta.unwrap_or(p.paquete))
}

/// Una banda sonora: dos copias son la misma si solo cambia cómo están hechas.
fn de_musica(copia: &Copia<'_>) -> Sitio {
    let llano: Vec<String> = nombre_llano(piezas::sin_extension(copia.visible))
        .into_iter()
        .filter(|p| !es_neutra(p) && !es_version(p) && !piezas::es_tecnica(p))
        .collect();
    let nombre = copia.visible.replace('_', " ");
    suelto(
        &Copia {
            visible: &nombre,
            ..*copia
        },
        llano.join(" "),
    )
}

/// Una canción: la que se ha pedido es una, la publique quien la publique.
fn de_cancion(copia: &Copia<'_>, relacion: &Relacion, c: &Contexto<'_>) -> Sitio {
    if *relacion == Relacion::Es {
        return Sitio {
            clave: "obra".to_owned(),
            nombre: c.titulo.to_owned(),
            año: None,
            orden: None,
            serie: None,
        };
    }
    let archivo = piezas::de_paquete(copia.titulo).map_or(copia.titulo, |p| p.archivo);
    let (_, nombre) = piezas::pista(piezas::sin_sitio(archivo));
    let suya = Copia {
        titulo: archivo,
        visible: &nombre,
        ..*copia
    };
    let nombre = sin_quien(&suya, c);
    let clave: Vec<String> = nombre_llano(&nombre)
        .into_iter()
        .filter(|p| !es_neutra(p) && !piezas::es_tecnica(p))
        .collect();
    Sitio {
        clave: clave.join(" "),
        nombre,
        año: None,
        orden: None,
        serie: None,
    }
}

fn suelto(copia: &Copia<'_>, clave: String) -> Sitio {
    let nombre = limpio(piezas::sin_extension(copia.visible));
    Sitio {
        clave: if clave.is_empty() {
            "obra".to_owned()
        } else {
            clave
        },
        nombre: if nombre.is_empty() {
            copia.titulo.to_owned()
        } else {
            nombre
        },
        año: copia.lectura.año,
        orden: None,
        serie: None,
    }
}

/// De las otras series solo se quedan las que tienen varias copias; devuelve las demás.
pub(super) fn solo_las_que_se_repiten(b: &mut Bloque) -> Vec<usize> {
    const BASTAN: usize = 3;
    let Cuerpo::Filas(filas) = &mut b.cuerpo else {
        return Vec::new();
    };
    filas
        .extract_if(.., |f| f.copias.len() < BASTAN)
        .flat_map(|f| f.copias)
        .collect()
}

fn limpio(nombre: &str) -> String {
    nombre
        .trim_matches(|c: char| {
            c.is_whitespace() || matches!(c, '-' | '_' | '·' | ',' | ':' | '.' | '|')
        })
        .to_owned()
}

/// Un nombre sin lo que va entre paréntesis o corchetes.
fn sin_parentesis(nombre: &str) -> String {
    let (mut salida, mut hondo) = (String::new(), 0_u32);
    for c in nombre.chars() {
        match c {
            '(' | '[' | '{' => hondo += 1,
            ')' | ']' | '}' => hondo = hondo.saturating_sub(1),
            _ if hondo == 0 => salida.push(c),
            _ => {}
        }
    }
    limpio(&salida.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// ¿Reúne varias en un paquete?
pub(super) fn varias(copia: &Copia<'_>) -> bool {
    const JUNTAS: [&str; 14] = [
        "trilogy",
        "trilogia",
        "saga",
        "coleccion",
        "collection",
        "pack",
        "quadrilogy",
        "cuatrilogia",
        "anthology",
        "antologia",
        "duologia",
        "duology",
        "peliculas",
        "movies",
    ];
    copia
        .lectura
        .nombre
        .iter()
        .chain(copia.lectura.trozos.iter().flatten())
        .any(|p| JUNTAS.contains(&p.as_str()))
}

/// El montaje no hace otra película.
const DE_EDICION: [&str; 19] = [
    "part1",
    "part2",
    "part3",
    "extended",
    "extendida",
    "edition",
    "edicion",
    "theatrical",
    "cut",
    "directors",
    "director",
    "alternative",
    "redux",
    "version",
    "ver",
    "ext",
    "unrated",
    "imax",
    "final",
];

/// La película de los datos públicos que es: por su nombre o, si no lo dice, por su año.
fn publica<'f>(
    copia: &Copia<'_>,
    relacion: &Relacion,
    ficha: Option<&'f Ficha>,
) -> Option<&'f Obra> {
    let resto = match relacion {
        Relacion::Deriva(resto) => resto.as_slice(),
        Relacion::Es => &[],
        _ => return None,
    };
    let util: Vec<&str> = resto
        .iter()
        .map(String::as_str)
        .filter(|p| !es_neutra(p))
        .collect();
    let de_cine = || {
        ficha
            .into_iter()
            .flat_map(|f| &f.obras)
            .filter(|o| o.clase == Clase::Peliculas)
    };
    let por_nombre = de_cine()
        .filter(|o| !util.is_empty() && o.empieza_como(&util))
        // Con el mismo nombre, la de su año: la de 1978 y la de 2001 empiezan igual.
        .max_by_key(|o| {
            let del_año = copia.lectura.año.is_none() || o.año == copia.lectura.año;
            (del_año, o.llanos.iter().map(Vec::len).max())
        });
    // «El señor de los anillos la comunidad», a medio escribir: si solo una empieza así, es esa.
    let a_medias = || {
        let largas = util.iter().map(|p| p.len()).sum::<usize>() >= 8;
        let mut posibles = de_cine().filter(|o| largas && o.sigue_a(&util));
        let una = posibles.next()?;
        posibles.next().is_none().then_some(una)
    };
    // «Nosferatu: A Symphony of Horror (1922)»: con otro subtítulo, la de ese año, si es de las que lo tienen.
    let con_subtitulo = || {
        let mut del_año = de_cine().filter(|o| o.año.is_some() && o.año == copia.lectura.año);
        let una = del_año.next()?;
        // Llamarse como la saga no es tener subtítulo.
        let saga = ficha.map(|f| nombre_llano(&f.nombre)).unwrap_or_default();
        let suyo = |l: &Vec<String>| sin_articulo(&saga) == l.as_slice();
        let propio = |l: &Vec<String>| {
            let de_parte = |p: &String| es_de_parte(p) || p.chars().count() < 5;
            !l.iter().all(de_parte) && !suyo(l)
        };
        (del_año.next().is_none() && !util.is_empty() && una.llanos.iter().any(propio))
            .then_some(una)
    };
    por_nombre
        .or_else(a_medias)
        .or_else(con_subtitulo)
        .or_else(|| {
            let mut del_año = de_cine().filter(|o| o.año.is_some() && o.año == copia.lectura.año);
            let una = del_año.next()?;
            // «Dune Warriors (1991)» no es la de ese año: el nombre tiene que ser el suyo o decir solo la parte.
            let solo_la_parte = util.iter().all(|p| es_de_parte(p));
            (del_año.next().is_none() && solo_la_parte).then_some(una)
        })
}

/// «Part», «dos», «iii»: dice qué parte es.
fn es_de_parte(p: &str) -> bool {
    matches!(
        p,
        "part" | "parte" | "one" | "two" | "three" | "uno" | "dos" | "i" | "ii" | "iii"
    ) || p.parse::<u32>().is_ok()
}

/// La ficha, con los subtítulos que usan sus copias. Si una copia dice «A Symphony of Horror (1922)» y de ese año solo hay
/// una, las que dicen «A Symphony of Horror», a secas, son la misma.
pub(super) fn con_lo_que_dicen(ficha: &Ficha, copias: &[Copia<'_>], nombres: &Nombres) -> Ficha {
    let mut ficha = ficha.clone();
    // Las películas de alguien no se llaman como él: no hay subtítulo que aprender.
    if ficha.de_cine() {
        return ficha;
    }
    let mut nuevos: Vec<(String, Vec<String>)> = Vec::new();
    for c in copias.iter().filter(|c| !c.plataforma) {
        if c.lectura.año.is_none() || !matches!(c.categoria, Category::Movies | Category::Otros) {
            continue;
        }
        let relacion = nombres.relacion(&c.lectura.nombre, &[]);
        let Relacion::Deriva(resto) = &relacion else {
            continue;
        };
        let suyo: Vec<String> = lo_propio(resto).into_iter().map(str::to_owned).collect();
        // Con una palabra corta sería casualidad.
        if suyo.iter().map(String::len).sum::<usize>() < 8 {
            continue;
        }
        if let Some(o) = publica(c, &relacion, Some(&ficha)) {
            nuevos.push((o.id.clone(), suyo));
        }
    }
    for (id, suyo) in nuevos {
        let ya = |o: &Obra| o.llanos.contains(&suyo);
        if ficha.obras.iter().any(ya) {
            continue;
        }
        if let Some(o) = ficha.obras.iter_mut().find(|o| o.id == id) {
            o.llanos.push(suyo);
        }
    }
    ficha
}

/// ¿Es una de las que constan en los datos públicos?
pub(super) fn es_de_las_publicas(
    copia: &Copia<'_>,
    relacion: &Relacion,
    ficha: Option<&Ficha>,
) -> bool {
    publica(copia, relacion, ficha).is_some()
}

/// ¿Es una película de quien se busca? Nada si no tiene que ver, y `false` si solo lo menciona.
pub(super) fn de_quien_hace_cine(
    copia: &Copia<'_>,
    relacion: &Relacion,
    ficha: Option<&Ficha>,
) -> Option<bool> {
    let de_ver = matches!(
        copia.categoria,
        Category::Movies | Category::Tv | Category::Anime | Category::Otros
    );
    let lo_nombra = *relacion != Relacion::Ninguna;
    let suya = de_su_filmografia(copia, lo_nombra, ficha).is_some();
    if !suya && !lo_nombra {
        return None;
    }
    // Una colección suya no consta como película, y se quiere igual: vale si es un vídeo entero.
    let coleccion = || {
        copia.lectura.de_video
            && copia.lectura.especie.is_none()
            && (copia.lectura.marcada || copia.categoria == Category::Movies)
            && !no_llega_a_pelicula(copia)
    };
    let habla_de_ella = matches!(
        copia.lectura.especie,
        Some(Especie::Acerca | Especie::BandaSonora)
    );
    Some(!copia.plataforma && de_ver && !habla_de_ella && (suya || coleccion()))
}

/// Cuál de sus películas es: la que lleva su nombre seguido y su año. Sin año hace falta algo más, que hay muchas cosas
/// que se titulan «Cops»: que la copia nombre a quien la hizo, o que el nombre sea largo.
fn de_su_filmografia<'f>(
    copia: &Copia<'_>,
    lo_nombra: bool,
    ficha: Option<&'f Ficha>,
) -> Option<&'f Obra> {
    const LARGO: usize = 4;
    let palabras = nombre_llano(copia.titulo);
    let años = años_que_dice(copia);
    let del_año = |o: &Obra| {
        o.año
            .is_some_and(|a| años.iter().any(|x| x.abs_diff(a) <= 1))
    };
    ficha?
        .obras
        .iter()
        .filter(|o| o.clase == Clase::Peliculas)
        .filter_map(|o| {
            let (largo, delante) = o.esta_en(&palabras)?;
            let consta = if años.is_empty() {
                lo_nombra || largo >= LARGO && delante
            } else {
                del_año(o) && (largo > 1 || delante || lo_nombra)
            };
            consta.then_some((largo, o))
        })
        // De dos que valen, la del nombre más largo; a la par, la más conocida, que va delante.
        .fold(
            None,
            |mejor: Option<(usize, &Obra)>, (largo, o)| match mejor {
                Some((ya, _)) if ya >= largo => mejor,
                _ => Some((largo, o)),
            },
        )
        .map(|(_, o)| o)
}

fn de_pelicula(copia: &Copia<'_>, relacion: &Relacion, c: &Contexto<'_>) -> Sitio {
    if c.ficha.is_some_and(Ficha::de_cine) {
        let suya = de_su_filmografia(copia, *relacion != Relacion::Ninguna, c.ficha);
        return match suya {
            Some(o) => Sitio {
                clave: format!("{PUBLICA}{}", o.id),
                nombre: o.nombre.clone(),
                año: o.año,
                orden: None,
                serie: None,
            },
            None => Sitio {
                clave: format!("suya {}", nombre_llano(copia.visible).join(" ")),
                nombre: limpio(copia.visible),
                año: copia.lectura.año,
                orden: None,
                serie: None,
            },
        };
    }
    if varias(copia) {
        return Sitio {
            clave: "varias".to_owned(),
            nombre: "Varias en un paquete".to_owned(),
            año: None,
            orden: Some(0),
            serie: None,
        };
    }
    let resto = match relacion {
        Relacion::Deriva(resto) => resto.as_slice(),
        _ => &[],
    };
    let util = lo_propio(resto);
    if util.is_empty()
        && let Some(sitio) = de_su_nombre(copia, c)
    {
        return sitio;
    }
    if let Some(o) = publica(copia, relacion, c.ficha) {
        return Sitio {
            clave: format!("{PUBLICA}{}", o.id),
            nombre: o.nombre.clone(),
            año: o.año,
            orden: None,
            serie: None,
        };
    }
    Sitio {
        // Dos del mismo año con el mismo nombre de saga son la misma: «Dune (2021)» y «Dune Part One 2021».
        clave: match copia.lectura.año {
            // El mismo año y otro nombre son dos: «Dune (2020)» y «Dune Drifter (2020)».
            Some(a) if util.is_empty() || util.iter().all(|p| p.len() < 5) => format!("de {a}"),
            Some(a) => format!("de {a} {}", util.join(" ")),
            None => format!("sin {}", util.join(" ")),
        },
        nombre: limpio(copia.visible),
        año: copia.lectura.año,
        orden: None,
        serie: None,
    }
}

/// La película que es una copia que se llama justo como lo buscado: la de su año, aunque se equivoque por uno, o la
/// única que hay si no dice ninguno.
fn de_su_nombre(copia: &Copia<'_>, c: &Contexto<'_>) -> Option<Sitio> {
    // «Nosferatu, eine Symphonie des Grauens», sin año: su nombre entero es el de una sola de las que se llaman
    // «Nosferatu».
    if copia.lectura.año.is_none() && c.homonimas.len() > 1 {
        let corto = Nombres::nuevos([c.titulo]).relacion(&copia.lectura.nombre, &[]);
        if let Some(o) = publica(copia, &corto, c.ficha).filter(|_| corto != Relacion::Es) {
            return Some(Sitio {
                clave: format!("{PUBLICA}{}", o.id),
                nombre: o.nombre.clone(),
                año: o.año,
                orden: None,
                serie: None,
            });
        }
    }
    let hallada = match (copia.lectura.año, c.homonimas.as_slice()) {
        (None, [una]) => Some(una),
        (None, _) => None,
        // «Nosferatu (1922) VHS Tape (1984)»: el otro año es el de la copia.
        (Some(año), todas) => {
            let dice = años_que_dice(copia);
            todas
                .iter()
                .find(|h| dice.contains(&h.año))
                .or_else(|| todas.iter().find(|h| h.año.abs_diff(año) <= 1))
        }
    };
    match hallada {
        Some(h) => Some(Sitio {
            clave: h.clave.clone(),
            nombre: h.nombre.clone().unwrap_or_else(|| c.titulo.to_owned()),
            año: Some(h.año),
            orden: None,
            serie: None,
        }),
        // Con varias que se llaman igual, las que no dicen de cuándo son van juntas y sin prometer nada.
        None if copia.lectura.año.is_none() => Some(Sitio {
            clave: "sin ".to_owned(),
            nombre: c.titulo.to_owned(),
            año: None,
            orden: None,
            serie: None,
        }),
        None => None,
    }
}

/// ¿Se llama justo como una de las obras que constan de quien se busca?
pub(super) fn es_de_sus_obras(copia: &Copia<'_>, ficha: Option<&Ficha>) -> bool {
    if copia.categoria != Category::Libros {
        return false;
    }
    let nombre = copia
        .titulo
        .split([':', '('])
        .next()
        .unwrap_or(copia.titulo);
    let llano = nombre_llano(nombre);
    let palabras: Vec<&str> = sin_articulo(&llano).iter().map(String::as_str).collect();
    ficha.is_some_and(|f| f.obras.iter().any(|o| o.se_llama(&palabras)))
}

/// Palabras que dicen que un disco es un concierto.
const EN_DIRECTO: [&str; 13] = [
    "live",
    "directo",
    "vivo",
    "concierto",
    "concert",
    "tour",
    "bootleg",
    "unplugged",
    "pompeii",
    "acustico",
    "festival",
    "sessions",
    "broadcast",
];
/// Las que dicen que reúne canciones de otros.
const REUNE: [&str; 16] = [
    "discography",
    "discografia",
    "greatest",
    "hits",
    "best",
    "collection",
    "coleccion",
    "anthology",
    "antologia",
    "recopilatorio",
    "exitos",
    "grandes",
    "box",
    "complete",
    "ultimate",
    "essential",
];

/// Un disco de estudio, un concierto o un recopilatorio.
pub(super) fn clase_de_disco(copia: &Copia<'_>, resto: &[String]) -> Clase {
    let dice = |lista: &[&str]| {
        resto
            .iter()
            .chain(copia.lectura.nombre.iter())
            .chain(copia.lectura.trozos.iter().flatten())
            .any(|p| lista.contains(&p.as_str()))
    };
    // «1975-06-18 - Boston»: lo que empieza por un día es un concierto grabado.
    let con_dia = copia.titulo.split([' ', '_', '(', '[']).any(|p| {
        let partes: Vec<&str> = p.split(['-', '.']).collect();
        matches!(partes[..], [a, m, d, ..] if a.len() == 4 && m.len() == 2 && d.len() == 2
            && [a, m, d].iter().all(|n| n.bytes().all(|b| b.is_ascii_digit())))
    });
    if con_dia {
        Clase::Directos
    } else if dice(&REUNE) || de_año_a_año(copia.titulo).is_some() {
        Clase::Recopilatorios
    } else if dice(&EN_DIRECTO) {
        Clase::Directos
    } else {
        Clase::Discos
    }
}

/// El título sin el nombre de quien lo firma: «Words of Radiance», de «Brandon Sanderson - Words of
/// Radiance», de «Words of Radiance by Brandon Sanderson» y de «Brandon Sanderson-Words of Radiance».
fn sin_quien(copia: &Copia<'_>, c: &Contexto<'_>) -> String {
    let entero = sin_parentesis(copia.visible);
    let entero = if entero.is_empty() {
        copia.visible.to_owned()
    } else {
        entero
    };
    // Las rayas pegadas separan igual cuando a un lado está el nombre.
    let suelto = entero
        .replace(['-', '–', '—', ':', '_'], " - ")
        .replace(" by ", " - ");
    let trozos: Vec<&str> = suelto
        .split(" - ")
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .filter(|t| !firma(t, c.nombres))
        // «1973 - The Dark Side of the Moon»: el año se lee aparte.
        .filter(|t| t.parse::<u32>().is_err())
        .collect();
    let junto = limpio(&trozos.join(" - "));
    // «Pink Floyd The Wall», sin raya.
    let palabras: Vec<&str> = junto.split_whitespace().collect();
    let corte = (1..=palabras.len().min(6))
        .rev()
        .find(|&n| c.nombres.es_uno(&nombre_llano(&palabras[..n].join(" "))));
    match corte {
        Some(n) if n < palabras.len() => limpio(&palabras[n..].join(" ")),
        Some(_) => entero,
        None if junto.is_empty() => entero,
        None => junto,
    }
}

/// «Martin, George R. R. - Juego de tronos.epub»: un libro lleva delante quién lo escribe.
pub(super) fn firmado(titulo: &str, nombres: &Nombres) -> bool {
    let sin_extension = titulo
        .rsplit_once('.')
        .filter(|(_, fin)| (3..=4).contains(&fin.len()) && !fin.contains(' '))
        .map_or(titulo, |(nombre, _)| nombre);
    sin_parentesis(sin_extension)
        .split(" - ")
        .skip(1)
        .any(|t| nombres.es_uno(sin_articulo(&nombre_llano(t))))
}

/// ¿Es la firma: su nombre, el de otra persona y el suyo, o el apellido delante?
fn firma(trozo: &str, nombres: &Nombres) -> bool {
    if nombres.es_uno(&nombre_llano(trozo)) {
        return true;
    }
    let partes: Vec<&str> = trozo.split([',', '&']).map(str::trim).collect();
    // «Brandon Sanderson, Janci Patterson - ReDawn» lleva detrás el título.
    if partes.len() < 2 || trozo.contains(" - ") {
        return false;
    }
    let al_reves = format!("{} {}", partes[1], partes[0]);
    nombres.es_uno(&nombre_llano(&al_reves))
        || partes.iter().any(|p| nombres.es_uno(&nombre_llano(p)))
}

/// Desde aquí un disco dice cómo se copió y no cómo se llama.
const DE_LA_COPIA: [&str; 45] = [
    "flac",
    "ac3",
    "mp3",
    "wav",
    "ape",
    "alac",
    "aac",
    "dsd",
    "lp",
    "cd",
    "2cd",
    "3cd",
    "dvd",
    "dvda",
    "sacd",
    "vinyl",
    "vinilo",
    "japan",
    "japanese",
    "uk",
    "us",
    "usa",
    "edition",
    "edicion",
    "ed",
    "remaster",
    "remastered",
    "remasters",
    "deluxe",
    "anniversary",
    "stereo",
    "mono",
    "kbps",
    "bit",
    "khz",
    "web",
    "hi",
    "hires",
    "eac",
    "log",
    "cue",
    "proper",
    "expanded",
    "bonus",
    "atmos",
];

/// «Pink Floyd - 1973 to 1983 AC3»: del nombre solo quedan los años que abarca.
fn de_año_a_año(titulo: &str) -> Option<(u16, u16)> {
    let palabras = nombre_llano(titulo);
    let año = |i: usize| {
        let p = palabras.get(i)?;
        let a: u16 = p.parse().ok()?;
        (p.len() == 4 && (1900..2100).contains(&a)).then_some(a)
    };
    (1..palabras.len()).find_map(|i| {
        let desde = año(i)?;
        let une = matches!(palabras.get(i + 1)?.as_str(), "to" | "a" | "al" | "hasta");
        let fin = if une { i + 2 } else { i + 1 };
        let hasta = año(fin).filter(|h| *h > desde)?;
        // «1967-1972 The Early Years» sí tiene nombre.
        let sin_nombre = palabras.get(fin + 1).is_none_or(|p| {
            DE_LA_COPIA.contains(&p.as_str()) || p.bytes().any(|b| b.is_ascii_digit())
        });
        sin_nombre.then_some((desde, hasta))
    })
}

/// Lo que va delante del primer año.
fn hasta_el_año(titulo: &str) -> Vec<String> {
    nombre_llano(titulo)
        .into_iter()
        .take_while(|p| p.len() != 4 || p.parse::<u16>().is_err())
        .collect()
}

/// «Miles Davis - Kind Of Blue», de «Miles Davis - Kind Of Blue [1959, 2009 Columbia 88697524922 REM] FLAC 88»: quién y cómo
/// se llama, sin nada de la copia. Lo que va entre paréntesis y es del título se queda: «(Live at Montreux)». Nada si no dice
/// las dos cosas o si es una canción suelta.
#[must_use]
pub fn nombre_de_disco(titulo: &str) -> Option<String> {
    /// Fuera de los paréntesis, solo lo que no puede ser de un título: «Us and Them» y «21» lo son.
    const DESDE_AQUI: [&str; 20] = [
        "flac", "mp3", "wav", "ape", "alac", "aac", "ac3", "dsd", "sacd", "eac", "kbps", "khz",
        "lossless", "24bit", "16bit", "2cd", "3cd", "vinyl", "320kbps", "320",
    ];
    if es_audio(titulo) && con_extension(titulo) || piezas::de_paquete(titulo).is_some() {
        return None;
    }
    let mut suyo = String::new();
    let mut resto = piezas::sin_sitio(titulo);
    while let Some(i) = resto.find(['(', '[', '{']) {
        let cierre = match resto.as_bytes()[i] {
            b'(' => ')',
            b'[' => ']',
            _ => '}',
        };
        let Some(largo) = resto[i..].find(cierre) else {
            break;
        };
        suyo.push_str(&resto[..i]);
        let dentro = nombre_llano(&resto[i + 1..i + largo]);
        let de_la_copia = |p: &String| {
            DE_LA_COPIA.contains(&p.as_str())
                || DESDE_AQUI.contains(&p.as_str())
                || p.len() > 3 && p.bytes().all(|b| b.is_ascii_digit())
        };
        if !dentro.is_empty() && !dentro.iter().any(de_la_copia) {
            suyo.push_str(&resto[i..=i + largo]);
        }
        resto = &resto[i + largo + 1..];
    }
    suyo.push_str(resto);
    let palabras = suyo.split_whitespace().take_while(|p| {
        let llana = nombre_llano(p).concat();
        !DESDE_AQUI.contains(&llana.as_str())
    });
    let suyo = limpio(&palabras.collect::<Vec<_>>().join(" "));
    suyo.contains(" - ").then_some(suyo)
}

fn de_disco(clase: Clase, copia: &Copia<'_>, c: &Contexto<'_>) -> Sitio {
    if clase == Clase::Recopilatorios
        && let Some((desde, hasta)) = de_año_a_año(copia.titulo)
        && c.nombres.es_uno(&hasta_el_año(copia.titulo))
    {
        return Sitio {
            clave: format!("de {desde} a {hasta}"),
            nombre: tf!("De {desde} a {hasta}"),
            año: Some(hasta),
            orden: None,
            serie: None,
        };
    }
    let del_disco = c.disco_de.is_some().then(|| nombre_de_disco(copia.titulo));
    if let Some(Some(nombre)) = del_disco {
        let clave = nombre_llano(&nombre).into_iter();
        return Sitio {
            clave: clave
                .filter(|p| !es_neutra(p))
                .collect::<Vec<_>>()
                .join(" "),
            nombre,
            año: copia.lectura.año,
            orden: None,
            serie: None,
        };
    }
    let nombre = if c.disco_de.is_some() {
        limpio(copia.visible)
    } else {
        sin_quien(copia, c)
    };
    let mut llano = nombre_llano(&nombre);
    // «1977 07-06 Montreal»: lo que va delante es la fecha.
    let fechas = llano
        .iter()
        .take_while(|p| p.parse::<u32>().is_ok())
        .count();
    if fechas < llano.len() {
        llano.drain(..fechas);
    }
    let ruido = |p: &str| {
        let cifras = p.bytes().filter(u8::is_ascii_digit).count();
        DE_LA_COPIA.contains(&p) || p.len() > 1 && cifras * 2 > p.len() || p.starts_with("vtwin")
    };
    let fin = llano
        .iter()
        .skip(1)
        .position(|p| ruido(p))
        .map_or(llano.len(), |i| i + 1);
    let palabras: Vec<&str> = llano[..fin]
        .iter()
        .map(String::as_str)
        .filter(|p| !es_neutra(p))
        .collect();
    let publica = c.ficha.and_then(|f| {
        f.obras
            .iter()
            .filter(|o| {
                o.clase == clase || clase == Clase::Discos && o.clase == Clase::Recopilatorios
            })
            .filter(|o| o.empieza_como(&palabras))
            // «The Wall» y «The Wall Live»: el que más palabras comparte.
            .max_by_key(|o| o.llanos.iter().map(Vec::len).max())
    });
    if let Some(o) = publica {
        return Sitio {
            clave: format!("{PUBLICA}{}", o.id),
            nombre: o.nombre.clone(),
            año: o.año,
            orden: None,
            serie: None,
        };
    }
    // El nombre visible, hasta donde empieza a hablar de la copia.
    let visible: Vec<&str> = nombre
        .split_whitespace()
        .take_while(|p| {
            let llana = nombre_llano(p).concat();
            llana.is_empty() || !ruido(&llana) || nombre.starts_with(*p)
        })
        .collect();
    let visible = limpio(&visible.join(" "));
    Sitio {
        clave: palabras.join(" "),
        nombre: if visible.is_empty() { nombre } else { visible },
        año: copia.lectura.año,
        orden: None,
        serie: None,
    }
}

/// Desde aquí el título de un juego habla de la copia: la versión, quién la empaqueta, el sistema.
fn es_de_la_copia_de_un_juego(p: &str) -> bool {
    const RUIDO: &[&str] = &[
        "internal",
        "nosteam",
        "rip",
        "torrent",
        "gog",
        "repack",
        "p2p",
        "codex",
        "razordox",
        "trb",
        "rune",
        "reloaded",
        "flt",
        "plaza",
        "decepticon",
        "by",
        "www",
        "pc",
        "win",
        "win64",
        "mac",
        "macos",
        "linux",
        "incl",
        "dlc",
        "dlcs",
        "proper",
        "build",
        "update",
        "multi",
        "eng",
        "rus",
        "preload",
    ];
    RUIDO.contains(&p)
        || p.starts_with("multi") && p.len() > 5
        || p.strip_prefix('v')
            .is_some_and(|n| n.starts_with(|c: char| c.is_ascii_digit()))
}

/// El nombre sin la firma que se le pega detrás: «Mar abierto Remastered», de «Mar.Abierto.Remastered-GRUPo». Una firma se
/// escribe con mayúsculas o cifras por medio; «Tux-Racer» es un nombre.
fn sin_firma(nombre: &str) -> &str {
    let Some((antes, firma)) = nombre.trim_end().rsplit_once('-') else {
        return nombre;
    };
    let mayusculas = firma.chars().filter(|c| c.is_uppercase()).count();
    let con_cifras = firma.contains(|c: char| c.is_ascii_digit()) && mayusculas > 0;
    let es_firma = firma.len() > 2
        && firma.chars().all(char::is_alphanumeric)
        && !antes.ends_with(' ')
        && (mayusculas > 1 || con_cifras);
    if es_firma { antes } else { nombre }
}

/// Un juego: la edición lo distingue; la versión y quién lo empaqueta, no.
fn de_juego(clase: Clase, copia: &Copia<'_>, c: &Contexto<'_>) -> Sitio {
    let sin_lo_de_fuera = sin_parentesis(piezas::sin_extension(copia.visible));
    let resto = c.nombres.cola(&nombre_llano(sin_firma(&sin_lo_de_fuera)));
    let hasta: Vec<&str> = resto
        .iter()
        .map(String::as_str)
        .enumerate()
        .take_while(|(i, p)| {
            let ampliacion = clase == Clase::Ampliaciones && matches!(*p, "dlc" | "dlcs");
            // «The Witcher 3 1.32»: tras un número suelto viene el resto de la versión.
            let version = p.parse::<u32>().is_ok() && (*i == 0 || resto.len() > i + 1);
            // «… PS5 Grupo»: la máquina se dice aparte, y lo de detrás ya no es el nombre.
            let maquina = clase == Clase::OtrasMaquinas && maquina(p).is_some();
            ampliacion || !es_de_la_copia_de_un_juego(p) && !version && !maquina
        })
        .map(|(_, p)| p)
        .collect();
    let mut palabras: Vec<&str> = hasta
        .iter()
        .copied()
        .filter(|p| matches!(*p, "complete" | "remastered" | "completa") || !es_neutra(p))
        .filter(|p| !matches!(*p, "edition" | "edicion"))
        .collect();
    let de_un_año = palabras.windows(2).any(|w| w == ["game", "year"]);
    if de_un_año {
        palabras.retain(|p| !matches!(*p, "game" | "year"));
        palabras.push("goty");
    }
    for p in &mut palabras {
        if *p == "ce" {
            *p = "complete";
        }
    }
    let maquina = (clase == Clase::OtrasMaquinas)
        .then(|| maquina(copia.titulo))
        .flatten();
    let obra = c.ficha.map(|f| f.nombre.clone()).filter(|n| !n.is_empty());
    // Para enseñarlo, con sus artículos: «Rise of a Ninja».
    let mut cola: Vec<String> = if de_un_año || palabras.contains(&"complete") {
        palabras.iter().map(|p| en_titulo(p)).collect()
    } else {
        hasta.iter().map(|p| en_titulo(p)).collect()
    };
    let dice_que_amplia = palabras
        .iter()
        .any(|p| matches!(*p, "dlc" | "dlcs" | "expansion" | "ampliacion"));
    if clase == Clase::Ampliaciones && !dice_que_amplia {
        cola.push("DLC".to_owned());
    }
    let nombre = match (obra, cola.is_empty()) {
        (Some(o), true) => o,
        (Some(o), false) => format!("{o} {}", cola.join(" ")),
        (None, true) => c.titulo.to_owned(),
        (None, false) => format!("{} {}", c.titulo, cola.join(" ")),
    };
    Sitio {
        clave: format!("{} {}", palabras.join(" "), maquina.unwrap_or_default()),
        nombre: match maquina {
            Some(m) => format!("{nombre} · {m}"),
            None => nombre,
        },
        año: None,
        orden: None,
        serie: None,
    }
}

/// Una palabra plegada, como en un título.
fn en_titulo(p: &str) -> String {
    if matches!(
        p,
        "of" | "the" | "a" | "and" | "de" | "la" | "el" | "y" | "to" | "in"
    ) {
        return p.to_owned();
    }
    if matches!(p, "goty" | "dlc")
        || p.len() <= 3 && p.chars().all(|c| matches!(c, 'i' | 'v' | 'x'))
    {
        return p.to_uppercase();
    }
    let mut letras = p.chars();
    letras
        .next()
        .map(|c| c.to_uppercase().chain(letras).collect())
        .unwrap_or_default()
}

/// La serie de un libro y su número: «(Mistborn #4)», «[Reckoners 03]», «Stormlight Archive 02 - …».
pub(super) fn serie_de_libro(titulo: &str) -> Option<(String, u32)> {
    let titulo = piezas::sin_sitio(titulo);
    let numero = |t: &str| {
        let t = t.trim_start_matches('#');
        (t.len() <= 2)
            .then(|| t.parse::<u32>().ok())
            .flatten()
            .filter(|n| (1..=60).contains(n))
    };
    let leer = |trozo: &str| {
        let trozo = trozo.replace(['#', ','], " #");
        let mut palabras: Vec<&str> = trozo.split_whitespace().collect();
        let n = numero(palabras.pop()?.trim_matches(['.', ')', ']']))?;
        while palabras.last().is_some_and(|p| {
            matches!(
                p.trim_matches(['#', '.']).to_lowercase().as_str(),
                "" | "book"
                    | "libro"
                    | "vol"
                    | "volume"
                    | "volumen"
                    | "tomo"
                    | "part"
                    | "parte"
                    | "bk"
            )
        }) {
            palabras.pop();
        }
        let serie = limpio(&palabras.join(" ").replace(" #", ""));
        (serie.chars().filter(|c| c.is_alphabetic()).count() >= 3).then_some((serie, n))
    };
    let dentro = titulo
        .split(['(', '['])
        .skip(1)
        .filter_map(|t| t.split([')', ']']).next())
        .find_map(leer);
    // «Bruma - Book 2 - El mapa azul»: el número va en su propio trozo, detrás de la serie. Sin decir que es un libro no
    // vale: «Autora - 05 - Canción» es un disco.
    let dice_libro = |t: &str| {
        let palabras = nombre_llano(t);
        let primera = palabras.first().map(String::as_str);
        matches!(primera, Some("book" | "libro" | "livre" | "buch")) && audiolibro::es_el_numero(t)
    };
    let aparte = || {
        if !titulo.split(" - ").any(dice_libro) {
            return None;
        }
        let a = audiolibro::leer(titulo);
        let n = a.numero.filter(|n| n.decimales() == 0)?.entero();
        Some((a.serie?, n)).filter(|(_, n)| (1..=60).contains(n))
    };
    dentro.or_else(aparte).or_else(|| {
        let trozos: Vec<&str> = titulo.split(" - ").collect();
        // «Autora - Serie 02 - Título»: el último es el título, aunque acabe en número.
        trozos[..trozos.len().saturating_sub(1)]
            .iter()
            .find_map(|t| leer(t))
    })
}

/// ¿Es uno de los tomos de una obra, y no la obra? «Volume 1», «Tomo II».
fn es_un_tomo(nombre: &str) -> bool {
    nombre_llano(nombre).windows(2).any(|w| {
        matches!(
            w[0].as_str(),
            "volume" | "volumen" | "vol" | "tomo" | "tome" | "parte" | "part"
        ) && (w[1].parse::<u32>().is_ok() || w[1].chars().all(|c| matches!(c, 'i' | 'v' | 'x')))
    })
}

fn de_libro(copia: &Copia<'_>, c: &Contexto<'_>) -> Sitio {
    let junta = varias(copia)
        || copia
            .lectura
            .nombre
            .iter()
            .chain(copia.lectura.trozos.iter().flatten())
            .any(|p| {
                matches!(
                    p.as_str(),
                    "books" | "libros" | "novels" | "novelas" | "volumes" | "series"
                )
            });
    // «Mistborn 1 - 3»: de un número a otro son varios.
    let de_uno_a_otro = copia
        .titulo
        .split(" - ")
        .collect::<Vec<_>>()
        .windows(2)
        .any(|w| {
            let acaba = w[0]
                .trim_end()
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_digit());
            acaba && w[1].trim_start().starts_with(|c: char| c.is_ascii_digit())
        });
    let solo_la_firma =
        c.familia == Familia::Autoria && firma(&sin_parentesis(copia.visible), c.nombres);
    if (junta || de_uno_a_otro || solo_la_firma) && c.familia == Familia::Autoria {
        return Sitio {
            clave: "varios".to_owned(),
            nombre: "Varios en un paquete".to_owned(),
            año: None,
            orden: None,
            serie: None,
        };
    }
    let serie = serie_de_libro(copia.titulo);
    let entero = if c.familia == Familia::Autoria {
        sin_quien(copia, c)
    } else {
        copia.visible.to_owned()
    };
    // Hay catálogos que separan el autor con una raya larga.
    // Entre llaves va quien lee un audiolibro.
    let entero = entero.replace('{', "(").replace('}', ")");
    let mut nombre = sin_parentesis(&entero.replace(" — ", " - ").replace(" – ", " - "));
    if let Some((suya, _)) = &serie {
        // Sin la serie delante: «Stormlight Archive 02 - Words of Radiance».
        let llana = nombre_llano(suya);
        let partes: Vec<&str> = nombre
            .split(" - ")
            .filter(|t| !nombre_llano(t).starts_with(&llana) && !audiolibro::es_el_numero(t))
            .collect();
        if !partes.is_empty() {
            nombre = limpio(&partes.join(" - "));
        }
    }
    let llano: Vec<String> = nombre_llano(&nombre)
        .into_iter()
        .filter(|p| {
            !matches!(
                p.as_str(),
                "epub"
                    | "mobi"
                    | "pdf"
                    | "azw3"
                    | "retail"
                    | "ebook"
                    | "v5"
                    | "audiobook"
                    | "audiolibro"
                    | "audio"
                    | "graphic"
                    | "graphicaudio"
                    | "m4b"
                    | "mp3"
                    | "unabridged"
            )
        })
        .collect();
    let mut palabras: Vec<&str> = sin_articulo(&llano).iter().map(String::as_str).collect();
    let publica = c.ficha.and_then(|f| {
        f.obras
            .iter()
            .find(|o| o.clase == Clase::Libros && o.se_llama(&palabras))
    });
    if let Some(o) = publica {
        return Sitio {
            clave: format!("{PUBLICA}{}", o.id),
            nombre: o.nombre.clone(),
            // El de Open Library se equivoca a menudo por varios años: solo vale el que dice la copia.
            año: copia.lectura.año,
            orden: serie.as_ref().map(|(_, n)| *n),
            serie: serie.map(|(s, _)| s),
        };
    }
    // «Don Quijote», «Don Quijote de la Mancha - Miguel de Cervantes» y «Frankenstein; or, The Modern Prometheus» son
    // el libro que se busca con otro de sus nombres, con quien lo firma o con su subtítulo.
    let es_el = |t: &str| c.nombres.es_uno(sin_articulo(&nombre_llano(t)));
    let es_la_obra = c.familia == Familia::Libro
        && (es_el(&nombre)
            || !es_un_tomo(&nombre)
                && nombre
                    .split([';', ':'])
                    .flat_map(|t| t.split(" - "))
                    .flat_map(|t| t.split(" by "))
                    // «Frankenstein, or The Modern Prometheus», «Frankenstein o El moderno Prometeo».
                    .flat_map(|t| t.split(" or "))
                    .flat_map(|t| t.split(" o "))
                    .flat_map(|t| t.split(" ou "))
                    .any(|t| es_el(t.trim_matches([' ', ',', '.']))));
    if es_la_obra {
        return Sitio {
            clave: "obra".to_owned(),
            nombre: c.titulo.to_owned(),
            año: None,
            orden: serie.as_ref().map(|(_, n)| *n),
            serie: serie.map(|(s, _)| s),
        };
    }
    palabras.retain(|p| !matches!(*p, "by" | "de"));
    Sitio {
        clave: palabras.join(" "),
        nombre,
        año: copia.lectura.año,
        orden: serie.as_ref().map(|(_, n)| *n),
        serie: serie.map(|(s, _)| s),
    }
}

/// «8B», «30B», «0.6B»: millones de millones de parámetros, en décimas para poder compararlos.
fn medida(nombre: &str) -> Option<u32> {
    nombre
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '.')
        .find_map(|p| {
            let n = p.strip_suffix(['b', 'B'])?;
            let n: f32 = n.parse().ok()?;
            (0.1..5_000.0).contains(&n).then_some((n * 10.0) as u32)
        })
}

fn de_modelo(copia: &Copia<'_>) -> Sitio {
    // «Qwen/Qwen3-8B-GGUF»: quien lo publica no cambia qué modelo es.
    // Del título y no de lo que se enseña, que pierde el punto de «Qwen3.5».
    let nombre = copia.titulo.rsplit('/').next().unwrap_or(copia.titulo);
    let nombre = nombre.strip_suffix(".gguf").unwrap_or(nombre);
    let sobra = |p: &str| {
        let p = p.to_ascii_lowercase();
        let cuantizado = p.strip_prefix(['q', 'i']).is_some_and(|r| {
            r.trim_start_matches('q')
                .starts_with(|c: char| c.is_ascii_digit())
        }) && !p.starts_with("qwen");
        cuantizado
            || matches!(
                p.as_str(),
                "gguf"
                    | "mlx"
                    | "awq"
                    | "gptq"
                    | "fp8"
                    | "fp16"
                    | "bf16"
                    | "f16"
                    | "k"
                    | "m"
                    | "s"
                    | "l"
                    | "xl"
                    | "4bit"
                    | "8bit"
                    | "6bit"
                    | "3bit"
                    | "5bit"
                    | "bit"
                    | "exl2"
                    | "safetensors"
                    | "imatrix"
                    | "i1"
                    | "bnb"
                    | "unsloth"
            )
    };
    let mut tras_la_cuantizacion = false;
    let partes: Vec<&str> = nombre
        .split(['-', '_', ' '])
        .filter(|p| {
            // «Q4_0»: la cifra es de la cuantización.
            let resto = tras_la_cuantizacion && matches!(*p, "0" | "1");
            tras_la_cuantizacion = sobra(p);
            !p.is_empty() && !tras_la_cuantizacion && !resto
        })
        .collect();
    let nombre = partes.join(" ");
    Sitio {
        clave: nombre.to_lowercase(),
        nombre: if nombre.is_empty() {
            copia.visible.to_owned()
        } else {
            nombre
        },
        año: None,
        orden: None,
        serie: None,
    }
}

fn es_version(p: &str) -> bool {
    p.strip_prefix('v')
        .unwrap_or(p)
        .starts_with(|c: char| c.is_ascii_digit())
}

/// ¿Lo que sigue al nombre es solo la versión y para qué ordenador es?
#[must_use]
pub fn solo_version(resto: &[String]) -> bool {
    const PARA_QUE: [&str; 27] = [
        "windows",
        "win",
        "win32",
        "win64",
        "mac",
        "macos",
        "osx",
        "os",
        "linux",
        "apple",
        "silicon",
        "intel",
        "arm64",
        "aarch64",
        "amd64",
        "x64",
        "x86",
        "64",
        "32",
        "bit",
        "bits",
        "portable",
        "installer",
        "msi",
        "exe",
        "dmg",
        "desktop",
    ];
    resto
        .iter()
        .all(|p| es_version(p) || PARA_QUE.contains(&p.as_str()) || es_neutra(p))
}

fn de_programa(copia: &Copia<'_>) -> Sitio {
    let nombre = sin_parentesis(copia.visible);
    let familia = copia
        .programa
        .map_or_else(|| nombre_llano(&nombre).concat(), |p| p.familia.clone());
    let version = copia
        .programa
        .and_then(|p| p.version.as_ref())
        .map(ToString::to_string)
        .unwrap_or_default();
    // «Blender 5.2.6 - Windows» y «… - macOS» son la misma versión: la fila se llama como ella.
    let corto = nombre
        .find(version.as_str())
        .filter(|_| !version.is_empty())
        .map(|i| limpio(&nombre[..i + version.len()]));
    Sitio {
        clave: format!("{familia} {version}").trim_end().to_owned(),
        nombre: corto.unwrap_or(nombre),
        año: None,
        orden: None,
        serie: None,
    }
}

/// La máquina de un juego que no es un ordenador: «Switch», «PS4».
#[must_use]
pub fn maquina(titulo: &str) -> Option<&'static str> {
    textos! { const MAQUINAS: [(&str, &str); 24] = [
        ("switch", t!("Switch")),
        ("nsw", t!("Switch")),
        ("nsp", t!("Switch")),
        ("xci", t!("Switch")),
        ("ps5", "PS5"),
        ("ps4", "PS4"),
        ("ps3", "PS3"),
        ("ps2", "PS2"),
        ("psp", "PSP"),
        ("psx", "PlayStation"),
        ("ps1", "PlayStation"),
        ("vita", t!("PS Vita")),
        ("xbox", t!("Xbox")),
        ("xbox360", "Xbox 360"),
        ("wii", t!("Wii")),
        ("wiiu", "Wii U"),
        ("3ds", "3DS"),
        ("nds", "DS"),
        ("gba", t!("Game Boy Advance")),
        ("gamecube", "GameCube"),
        ("dreamcast", t!("Dreamcast")),
        ("android", t!("Android")),
        ("apk", t!("Android")),
        ("ios", "iPhone"),
    ]; }
    let palabras = nombre_llano(titulo);
    MAQUINAS
        .iter()
        .find(|(p, _)| palabras.iter().any(|x| x == p))
        .map(|(_, n)| *n)
}

/// ¿Dice que es un vídeo, por su extensión o por cómo viene?
pub(super) fn es_video(titulo: &str) -> bool {
    const MARCAS: [&str; 18] = [
        ".mkv", ".mp4", ".avi", ".webm", ".m4v", ".wmv", "1080p", "720p", "2160p", "480p",
        "bluray", "dvdrip", "webrip", "web-dl", "bdrip", "hdtv", "brrip", "microhd",
    ];
    let llano = titulo.to_lowercase();
    MARCAS.iter().any(|m| llano.contains(m))
}

/// ¿Dice que es audio?
pub(super) fn es_audio(titulo: &str) -> bool {
    nombre_llano(titulo).iter().any(|p| {
        matches!(
            p.as_str(),
            "mp3"
                | "flac"
                | "m4a"
                | "ogg"
                | "320kbps"
                | "320"
                | "aac"
                | "opus"
                | "wav"
                | "alac"
                | "album"
        )
    })
}

/// ¿Acaba en la extensión de un archivo?
pub(super) fn con_extension(titulo: &str) -> bool {
    titulo.trim_end().rsplit_once('.').is_some_and(|(_, e)| {
        matches!(
            e.to_ascii_lowercase().as_str(),
            "mkv"
                | "mp4"
                | "avi"
                | "webm"
                | "epub"
                | "pdf"
                | "mobi"
                | "cbr"
                | "cbz"
                | "zip"
                | "rar"
                | "iso"
                | "mp3"
                | "flac"
                | "m4b"
                | "torrent"
        )
    })
}

/// Los números de tres o cuatro cifras que no son un año, unas líneas ni un códec.
pub(super) fn numeros_sueltos(titulo: &str) -> Vec<u32> {
    nombre_llano(titulo)
        .iter()
        .skip(1)
        .filter(|p| (3..=4).contains(&p.len()))
        .filter_map(|p| p.parse().ok())
        .filter(|n| {
            !matches!(
                n,
                264 | 265 | 480 | 540 | 576 | 720 | 1080 | 1900..2100 | 2160
            )
        })
        .collect()
}

/// ¿Enseña a usar un programa?
pub(super) fn ensena(copia: &Copia<'_>) -> bool {
    copia
        .lectura
        .nombre
        .iter()
        .chain(copia.lectura.trozos.iter().flatten())
        .any(|p| {
            matches!(
                p.as_str(),
                "course"
                    | "curso"
                    | "guide"
                    | "guia"
                    | "tutorial"
                    | "tutorials"
                    | "masterclass"
                    | "training"
                    | "bootcamp"
                    | "learn"
                    | "aprende"
                    | "aprender"
                    | "fundamentals"
                    | "beginner"
                    | "beginners"
                    | "cookbook"
                    | "dummies"
                    | "udemy"
                    | "workflow"
                    | "academy"
                    | "manual"
                    | "lessons"
                    | "video2brain"
                    | "skillshare"
                    | "mastery"
                    | "lighting"
                    | "rendering"
                    | "essentials"
                    | "introduction"
                    | "introduccion"
                    | "modeling"
                    | "modelado"
                    | "sculpting"
            )
        })
}
