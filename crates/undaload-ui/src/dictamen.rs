//! El dictamen: si lo que se ha encontrado es lo que se pedía. Lo pone la app, no el modelo. Lo que contradice algo de
//! lo pedido no es; lo que no lo dice puede serlo, y se avisa; y si no hay nada, se dice, con lo más parecido y dónde se
//! ha mirado. No pregunta a nadie ni guarda nada: de lo mismo sale siempre lo mismo.

use std::cmp::Ordering;
use std::collections::HashSet;

use undaload_sources::category::Category;
use undaload_sources::entera::Nombres;
use undaload_sources::fichas::{Ficha, Tipo};
use undaload_sources::procedencia::{self, Uso};
use undaload_sources::programa::{self, Sistema};
use undaload_sources::publicacion::nombre_llano;
use undaload_sources::rank;
use undaload_sources::senas::{self, Relacion, Senas};
use undaload_sources::source::SourceKind;

use crate::agrupar;
use crate::aqui;
use crate::consultor::{self, Filtros};
use crate::state::Resultado;

/// Las que se llaman así y se comparan: más abajo no hay nada que se fuera a proponer.
const MIRADAS: usize = 300;
/// Las otras que se enseñan con la elegida.
const OTRAS: usize = 2;

/// Lo que se ha pedido, ya separado.
#[derive(Clone, Copy, Debug)]
pub struct Pedido<'a> {
    /// Cómo se llama.
    pub nombre: &'a str,
    /// Cómo más se llama.
    pub nombres: &'a [String],
    /// Lo que ha dicho la persona.
    pub senas: &'a Senas,
    /// Las condiciones con las que se busca.
    pub filtros: &'a Filtros,
    /// Qué se sabe de ella.
    pub ficha: Option<&'a Ficha>,
    /// Quien la hizo, si consta.
    pub autores: &'a [String],
    /// La fuente de la que se quiere: «datos del Banco Mundial».
    pub fuente: Option<SourceKind>,
    /// Ya se ha esperado lo que se espera, y aún falta alguna por contestar.
    pub falta_alguna: bool,
    /// No se sabe qué hay que se llame así: las fichas no han contestado. No es que digan que no hay nada.
    pub sin_saber: bool,
}

/// Algo que se ha pedido.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Que {
    Clase,
    Año,
    Version,
    Capitulo,
    Idioma,
    Sistema,
    Calidad,
    Tamano,
    Formato,
}

impl Que {
    /// Lo que no dice.
    fn no_dice(self) -> &'static str {
        match self {
            Self::Clase => t!("qué es"),
            Self::Año => t!("de qué año es"),
            Self::Version => t!("qué versión es"),
            Self::Capitulo => t!("qué capítulo es"),
            Self::Idioma => t!("en qué idioma está"),
            Self::Sistema => t!("para qué sistema es"),
            Self::Calidad => t!("qué calidad tiene"),
            Self::Tamano => t!("cuánto ocupa"),
            Self::Formato => t!("en qué formato viene"),
        }
    }

    /// Por qué no vale.
    pub(crate) fn choca(self) -> &'static str {
        match self {
            Self::Clase => t!("no es eso"),
            Self::Año => t!("es de otro año"),
            Self::Version => t!("es otra versión"),
            Self::Capitulo => t!("es otro capítulo"),
            Self::Idioma => t!("está en otro idioma"),
            Self::Sistema => t!("es para otro sistema"),
            Self::Calidad => t!("tiene otra calidad"),
            Self::Tamano => t!("ocupa más"),
            Self::Formato => t!("viene en otro formato"),
        }
    }
}

/// Lo que se decide.
#[derive(Clone, Debug, PartialEq)]
pub enum Dictamen {
    /// Es esta.
    Es {
        cual: Box<Resultado>,
        /// Las otras mejores.
        otras: Vec<Resultado>,
        /// Por qué, para una sola frase.
        por: Vec<String>,
    },
    /// Se llama igual y nada la contradice, pero no dice todo lo que se pedía.
    Quiza {
        cual: Box<Resultado>,
        otras: Vec<Resultado>,
        /// Lo que no dice.
        calla: Vec<Que>,
    },
    /// Se llaman igual dos cosas distintas: hay que preguntar.
    Duda {
        /// Dicho para pulsarlo: «El fantasma de la ópera, el libro».
        opciones: Vec<String>,
    },
    /// No está.
    NoEsta {
        /// Lo que se llama igual y choca con lo pedido, y en qué.
        casi: Option<(Box<Resultado>, Que)>,
    },
}

/// Cómo le va a algo que se llama como lo pedido.
#[derive(Debug, PartialEq, Eq)]
enum Vale {
    Si,
    Calla(Vec<Que>),
    No(Que),
}

/// ¿Es ese resultado la obra que se pide, y no algo que la nombra o lleva sus palabras sueltas?
#[must_use]
pub(crate) fn es_la_obra(p: &Pedido<'_>, r: &Resultado) -> bool {
    Nombrada::de(p).es(r)
}

/// Decide con `lista`, que va de lo mejor a lo peor.
#[must_use]
pub fn dictaminar<'a>(p: &Pedido<'_>, lista: impl IntoIterator<Item = &'a Resultado>) -> Dictamen {
    let senas = con_lo_que_consta(p);
    let p = &Pedido {
        senas: &senas,
        ..*p
    };
    let nombrada = Nombrada::de(p);
    let mut valen: Vec<(&Resultado, Vec<Que>)> = Vec::new();
    let mut casi = None;
    let suyas = lista
        .into_iter()
        .filter(|r| se_puede_proponer(r) && nombrada.es(r));
    for r in suyas.take(MIRADAS) {
        match cotejar(p, r) {
            Vale::Si => valen.push((r, Vec::new())),
            Vale::Calla(que) => valen.push((r, que)),
            Vale::No(Que::Clase) => {}
            Vale::No(que) => casi = casi.or_else(|| Some((Box::new(r.clone()), que))),
        }
    }
    if let Some(opciones) = son_dos(p, &valen) {
        return Dictamen::Duda { opciones };
    }
    // Lo que lo dice todo, delante; y a igualdad, lo oficial. Lo demás se queda como estaba en la lista.
    let lo_ultimo = p.senas.relacion == Relacion::LoUltimo;
    let entre = crate::de_su_sitio::Entre::de(valen.iter().map(|(r, _)| *r));
    valen.sort_by(|(a, calla), (b, callan)| {
        let por_nueva = if lo_ultimo {
            mas_nueva(a, b)
        } else {
            Ordering::Equal
        };
        calla
            .len()
            .cmp(&callan.len())
            // Lo que nadie ha clasificado, detrás de lo que sí.
            .then(sin_clase(a).cmp(&sin_clase(b)))
            .then(por_nueva)
            .then(dice_que_va(p, b).cmp(&dice_que_va(p, a)))
            .then(es_oficial(b).cmp(&es_oficial(a)))
            .then(entre.va_delante(b).cmp(&entre.va_delante(a)))
    });
    let mut vistas = HashSet::new();
    let mut distintas = valen
        .into_iter()
        .filter(|(r, _)| vistas.insert(como_se_distingue(r)));
    let Some((cual, calla)) = distintas.next() else {
        return Dictamen::NoEsta { casi };
    };
    // Las que se enseñan con ella cumplen lo mismo: a una que calla más no se le da su sitio.
    let otras = distintas
        .filter(|(_, suyo)| suyo.len() == calla.len())
        .take(OTRAS)
        .map(|(r, _)| r.clone())
        .collect();
    let cual_ = Box::new(cual.clone());
    if calla.is_empty() {
        Dictamen::Es {
            por: razones(p, cual),
            cual: cual_,
            otras,
        }
    } else {
        Dictamen::Quiza {
            cual: cual_,
            otras,
            calla,
        }
    }
}

/// Lo que se ha dicho y lo que de ello consta: si quien va detrás del «de» es quien hizo una de las que se llaman así, es
/// esa, y no hay nada que preguntar.
fn con_lo_que_consta(p: &Pedido<'_>) -> Senas {
    let mut senas = p.senas.clone();
    if senas.clase.is_none()
        && let Some(f) = p.ficha
    {
        let suya = senas.autor.iter().chain(&senas.quiza_de).find_map(|quien| {
            let quien = nombre_llano(quien);
            f.lecturas.iter().find(|l| {
                let dato = nombre_llano(&l.dato);
                !quien.is_empty() && quien.iter().all(|p| dato.contains(p))
            })
        });
        senas.clase = suya.and_then(|l| clase_de_tipo(l.tipo));
    }
    senas
}

/// En qué clase va lo que una ficha dice que es.
pub(crate) fn clase_de_tipo(tipo: Tipo) -> Option<Category> {
    Some(match tipo {
        Tipo::Serie => Category::Tv,
        Tipo::Pelicula | Tipo::Saga | Tipo::Cine => Category::Movies,
        Tipo::Artista | Tipo::Disco => Category::Music,
        Tipo::Autoria | Tipo::Libro => Category::Libros,
        Tipo::Juego => Category::Games,
        Tipo::Programa => Category::Programas,
        Tipo::Otra => return None,
    })
}

/// Con qué se distinguen dos para quien elige: la obra, la calidad, el idioma y, en un programa, para dónde es. Diez copias
/// iguales son una sola cosa que ofrecer.
pub(crate) fn como_se_distingue(r: &Resultado) -> String {
    format!(
        "{} {:?} {:?} {:?}",
        agrupar::clave_de(r),
        r.ficha.calidad,
        r.hit.idioma,
        aqui::sistemas(r)
    )
}

/// Cuál es más reciente, delante: por su versión si es un programa, y si no por su año. Lo que publica su autor en su sitio
/// es siempre lo último.
fn mas_nueva(a: &Resultado, b: &Resultado) -> Ordering {
    let suya = |r: &Resultado| {
        let version = aqui::programa(r).and_then(|p| p.version.clone());
        let año = crate::entera::leido(r).lectura.año;
        (r.proyecto.is_some(), version, año)
    };
    suya(b).cmp(&suya(a))
}

/// ¿Se puede ofrecer sin más? Lo que nadie comparte no se va a poder bajar, y lo de poco fiar no se propone. Lo de adultos ya solo
/// está en la lista si se ve ahí.
pub(crate) fn se_puede_proponer(r: &Resultado) -> bool {
    r.descargable()
        && r.aviso.is_none()
        && (r.hit.seeders != Some(0) || r.proyecto.is_some() || r.hit.descarga_directa.is_some())
        && r.ficha.calidad != Some(undaload_sources::obra::Calidad::Cine)
        && !aqui::programa(r).is_some_and(|p| p.aparte)
        // Ni un trozo ni una tripa de un programa sirven solos.
        && consultor::que_suelto(r, &[]).is_none()
}

/// Los nombres de lo que se pide y las palabras que lo acompañan sin cambiarlo.
struct Nombrada {
    nombres: Nombres,
    /// Juntos, como se comparan los programas: «linuxmint».
    juntos: Vec<String>,
    /// Lo que se dice de ella y no la cambia: quién la hizo y lo que cuenta su ficha, «novela de Mary Shelley».
    de_quien: HashSet<String>,
    /// Solo los nombres de quien la firma, para cuando lo que se pide es algo suyo.
    firman: HashSet<String>,
    claves: Vec<Vec<String>>,
    /// Se pide lo de una fuente en concreto.
    fuente: Option<SourceKind>,
    /// Se piden modelos de IA.
    de_modelos: bool,
}

impl Nombrada {
    fn de(p: &Pedido<'_>) -> Self {
        let mut nombres = vec![p.nombre.to_owned()];
        let mut firman = HashSet::new();
        // «Frankenstein de Mary Shelley»: también vale «Frankenstein», si es de Mary Shelley.
        if let Some((corto, quien)) = senas::de_alguien(p.nombre) {
            nombres.push(corto);
            firman.extend(nombre_llano(&quien));
        }
        nombres.extend(
            p.nombres
                .iter()
                .filter(|n| !le_falta_un_numero(n, p.nombre))
                .cloned(),
        );
        for quien in p.senas.autor.iter().chain(p.autores) {
            firman.extend(nombre_llano(quien));
        }
        if let Some(f) = p.ficha {
            firman.extend(f.quien.iter().flat_map(|q| nombre_llano(&q.nombre)));
        }
        // «Frankenstein Mary Shelley», «呐喊 鲁迅»: el nombre sin quien lo firma. Y sin la coletilla de detrás de una coma.
        let sin_firma: Vec<String> = p
            .nombre
            .split_whitespace()
            .filter(|x| !nombre_llano(x).iter().all(|y| firman.contains(y)))
            .map(str::to_owned)
            .collect();
        if !sin_firma.is_empty() {
            nombres.push(sin_firma.join(" "));
        }
        if let Some((cabeza, _)) = p.nombre.split_once(", ")
            && rank::palabras_clave(cabeza).len() > 1
        {
            nombres.push(cabeza.to_owned());
        }
        let mut de_quien = firman.clone();
        if let Some(f) = p.ficha {
            // «Novela de Mary Shelley», «película de 1922 dirigida por F. W. Murnau».
            let suyas = f.lecturas.iter().filter(|l| l.tipo != Tipo::Otra);
            de_quien.extend(suyas.flat_map(|l| nombre_llano(&l.dato)));
        }
        Self {
            juntos: nombres
                .iter()
                .map(|n| programa::junto(n))
                .filter(|n| !n.is_empty())
                .collect(),
            claves: nombres
                .iter()
                .map(|n| rank::palabras_clave(n))
                .filter(|c| !c.is_empty())
                .collect(),
            nombres: Nombres::nuevos(nombres.iter().map(String::as_str)),
            de_quien,
            firman,
            fuente: p.fuente,
            de_modelos: p.senas.clase == Some(Category::Modelos),
        }
    }

    /// ¿Es ella, y no algo que la nombra?
    fn es(&self, r: &Resultado) -> bool {
        if self.fuente.is_some_and(|f| f != r.hit.source) {
            return false;
        }
        // Un catálogo de datos titula por lo que mide: «Población, total».
        // Y de la Wikipedia hay entera y por temas: «Wikipedia de medicina».
        let por_temas = self.claves.first().is_some_and(|c| c.len() > 1);
        if self.fuente == Some(SourceKind::WorldBank)
            || self.fuente == Some(SourceKind::Kiwix) && por_temas
        {
            return rank::cobertura(&self.claves, &r.hit.title) == rank::Cobertura::Toda;
        }
        if r.hit.category == Category::Modelos {
            // Hay un modelo para cada palabra: solo cuentan si se piden. «Qwen3» es toda una familia, y vale cualquiera.
            let nombre = r.hit.title.rsplit('/').next().unwrap_or(&r.hit.title);
            let suyo = programa::junto(nombre);
            return self.de_modelos
                && (self.juntos.iter().any(|n| suyo.starts_with(n.as_str()))
                    || rank::cobertura(&self.claves, nombre) == rank::Cobertura::Toda);
        }
        if let Some(p) = &r.proyecto {
            let id = p.id.rsplit('/').next().unwrap_or(&p.id);
            return aqui::es_de_fiar(r)
                && [p.nombre.as_str(), id].iter().any(|n| {
                    let suyo = programa::junto(n);
                    let sin_mac = ["macos", "mac", "osx", "app"]
                        .iter()
                        .find_map(|c| suyo.strip_suffix(c));
                    self.juntos
                        .iter()
                        .any(|j| *j == suyo || sin_mac == Some(j.as_str()))
                        || self
                            .claves
                            .iter()
                            .any(|c| es_su_nombre_largo(c, &rank::palabras_clave(n)))
                });
        }
        if r.hit.category == Category::Programas
            && self
                .juntos
                .contains(&sin_parentesis_ni_numeros(&r.hit.title))
        {
            return true;
        }
        if let Some(p) = aqui::programa(r).filter(|_| aqui::es_programa(r)) {
            let entero = format!("{}{}", p.familia, programa::junto(&p.detalle.concat()));
            return self.juntos.iter().any(|j| *j == p.familia || *j == entero);
        }
        let leido = crate::entera::leido(r);
        let l = &leido.lectura;
        // Lo que se publica en una plataforma no lleva etiquetas de copia: detrás del año también dice qué es, «Metropolis
        // (1927) Laboratory Scene».
        let entero;
        let (nombre, trozos): (&[String], &[Vec<String>]) =
            if r.hit.video.is_some() || r.hit.source == SourceKind::PeerTube {
                entero = nombre_llano(&r.hit.title);
                (&entero, &[])
            } else {
                (&l.nombre, &l.trozos)
            };
        let autor = r
            .hit
            .procedencia
            .autor
            .as_deref()
            .map(nombre_llano)
            .unwrap_or_default();
        // «Algo de Julio Verne»: lo que se nombra es quien lo escribe, y entero. Que el nombre pedido lleve además a su
        // autora no convierte en ella a todo lo que se llame parecido.
        let de_quien_se_pide = matches!(r.hit.category, Category::Libros | Category::Music)
            // «It» no deja ninguna palabra que buscar: sin ellas valdría cualquier libro.
            && self.claves.iter().any(|c| {
                !c.is_empty() && c.iter().all(|p| {
                    let firma = autor.contains(p) || self.firman.contains(p);
                    firma && (autor.contains(p) || l.nombre.contains(p))
                })
            });
        let suelto = matches!(r.hit.category, Category::Libros | Category::Music);
        de_quien_se_pide
            || suelto && self.con_quien_la_firma(&r.hit.title)
            || self.nombres.es_ella(nombre, trozos, |p| {
                self.de_quien.contains(p)
                    || autor.iter().any(|a| a == p)
                    || p.len() == 4 && p.starts_with(['1', '2']) && p.bytes().all(|b| b.is_ascii_digit())
                    // El tomo, el opus o la pista.
                    || suelto && p.len() < 3 && p.bytes().all(|b| b.is_ascii_digit())
            })
    }

    /// «Requiem - Wolfgang Amadeus Mozart [FLAC]», «Shelley, Mary - Frankenstein.epub»: el nombre entero a un lado y quien la firma al
    /// otro. Si se sabe de quién se quiere, tiene que ser suya; si no, vale la de quien sea.
    fn con_quien_la_firma(&self, titulo: &str) -> bool {
        /// Lo que se dice de otra obra sobre esta.
        const SOBRE_ELLA: [&str; 14] = [
            "guia",
            "guide",
            "companion",
            "resumen",
            "summary",
            "analisis",
            "analysis",
            "estudio",
            "study",
            "notas",
            "notes",
            "tribute",
            "cover",
            "karaoke",
        ];
        let fuera = titulo.split(['[', '(']).enumerate().map(|(i, t)| {
            if i == 0 {
                t
            } else {
                t.split_once([']', ')']).map_or("", |(_, f)| f)
            }
        });
        let fuera: String = fuera.collect::<Vec<_>>().join(" ");
        let sin_formato = undaload_sources::piezas::sin_extension(fuera.trim());
        let partes: Vec<Vec<String>> = sin_formato
            .split(" - ")
            .map(nombre_llano)
            .filter(|p| !p.is_empty())
            .collect();
        let [una, otra] = &partes[..] else {
            return false;
        };
        let firma = |p: &[String]| {
            (1..=4).contains(&p.len())
                && p.iter().all(|x| x.chars().all(char::is_alphabetic))
                && !p.iter().any(|x| SOBRE_ELLA.contains(&x.as_str()))
                && (self.firman.is_empty() || p.iter().any(|x| self.firman.contains(x)))
        };
        self.nombres.es_uno(una) && firma(otra) || self.nombres.es_uno(otra) && firma(una)
    }
}

/// «Linux Mint 27 (Adrien) - Cinnamon (amd64)» es «linuxmintcinnamon»: la versión y lo que va entre paréntesis no son el
/// nombre.
fn sin_parentesis_ni_numeros(titulo: &str) -> String {
    let mut dentro = 0_usize;
    let fuera: String = titulo
        .chars()
        .filter(|c| {
            match c {
                '(' | '[' => dentro += 1,
                ')' | ']' => {
                    dentro = dentro.saturating_sub(1);
                    return false;
                }
                _ => {}
            }
            dentro == 0
        })
        .collect();
    let nombre: Vec<&str> = fuera
        .split_whitespace()
        .filter(|p| {
            !p.trim_start_matches('v')
                .starts_with(|c: char| c.is_ascii_digit())
        })
        .collect();
    programa::junto(&nombre.join(" "))
}

/// «OBS» es «OBS Studio»; «obs-build» y «ubuntu-hyprland» son otra cosa.
fn es_su_nombre_largo(corto: &[String], largo: &[String]) -> bool {
    const APELLIDOS: [&str; 7] = [
        "studio", "desktop", "app", "client", "player", "browser", "editor",
    ];
    largo
        .strip_prefix(corto)
        .is_some_and(|resto| resto.iter().all(|p| APELLIDOS.contains(&p.as_str())))
}

/// ¿Es `otro` el nombre pedido sin su número? «Sintel» no es otra manera de llamar a «Sintel 2».
fn le_falta_un_numero(otro: &str, pedido: &str) -> bool {
    let (otro, pedido) = (nombre_llano(otro), nombre_llano(pedido));
    let de_numero = |p: &String| p.parse::<u32>().is_ok() || rank::de_romano(p).is_some();
    pedido
        .strip_prefix(otro.as_slice())
        .is_some_and(|resto| !otro.is_empty() && resto.first().is_some_and(de_numero))
}

/// Compara lo pedido con lo que dice de sí.
fn cotejar(p: &Pedido<'_>, r: &Resultado) -> Vale {
    let mut calla = Vec::new();
    for (que, vale) in [
        (
            Que::Clase,
            es_su_trailer(p, r)
                .or(clase(p, r).filter(|v| *v != Some(true)))
                .or(subido_por_cualquiera(p, r)),
        ),
        (Que::Año, año(p, r)),
        (Que::Version, version(p, r)),
        (Que::Capitulo, capitulo(p, r)),
        (
            Que::Idioma,
            por_filtro(p, r, |f, pedido| f.idioma.clone_from(&pedido.idioma)),
        ),
        (Que::Sistema, sistema(p, r)),
        (Que::Calidad, calidad(p, r)),
        (Que::Tamano, tamano(p, r)),
        (
            Que::Formato,
            por_filtro(p, r, |f, pedido| f.extension.clone_from(&pedido.extension)),
        ),
    ] {
        match vale {
            // No se ha pedido, o lo cumple.
            None | Some(Some(true)) => {}
            Some(Some(false)) => return Vale::No(que),
            Some(None) => calla.push(que),
        }
    }
    if calla.is_empty() {
        Vale::Si
    } else {
        Vale::Calla(calla)
    }
}

/// Nada si no se ha pedido; dentro, nada si no consta.
type Cumple = Option<Option<bool>>;

/// ¿Es de la clase que se ha dicho? Lo que nadie ha clasificado puede serlo.
fn clase(p: &Pedido<'_>, r: &Resultado) -> Cumple {
    use Category as C;
    let pedida = p.senas.clase?;
    let suya = r.hit.category;
    Some(match (pedida, suya) {
        (C::Movies | C::Tv | C::Anime, C::Movies | C::Tv | C::Anime) => Some(true),
        (C::Programas | C::Games | C::Android, C::Programas | C::Games | C::Android) => Some(true),
        // «La iso de Ubuntu» o «un disco» no siempre vienen clasificados; se ve por lo que es.
        (C::Programas | C::Games, C::Otros) => Some(aqui::programa(r).is_some()),
        // Una película para adultos también es una película.
        (C::Movies | C::Tv | C::Anime, C::Otros | C::Adult) => {
            Some(crate::entera::leido(r).lectura.de_video)
        }
        (_, C::Otros) => None,
        (a, b) => Some(a == b),
    })
}

/// «The Phantom of the Opera (1925) - Original Trailer» se llama igual y es de su año, y no es la película.
fn es_su_trailer(p: &Pedido<'_>, r: &Resultado) -> Cumple {
    let de_trailer = |t: &str| {
        let suyas = nombre_llano(t);
        let es = |w: &String| matches!(w.as_str(), "trailer" | "trailers" | "teaser" | "teasers");
        suyas.iter().any(es) || t.contains("预告")
    };
    (de_trailer(&r.hit.title) && !de_trailer(p.nombre)).then_some(Some(false))
}

/// Cualquiera sube un vídeo y lo llama «Sintel 2». Que se llame así solo basta si se sabe que esa obra existe, o si quien
/// lo publica es de quien se pide.
fn subido_por_cualquiera(p: &Pedido<'_>, r: &Resultado) -> Cumple {
    let video = r.hit.video.as_ref()?;
    let canal = video.autor.as_deref().map(nombre_llano).unwrap_or_default();
    let suyo = p.senas.autor.iter().chain(&p.senas.quiza_de).any(|a| {
        let a = nombre_llano(a);
        !a.is_empty() && a.iter().all(|x| canal.contains(x))
    });
    (!suyo && !consta(p, |t| t != Tipo::Otra)).then_some(None)
}

/// ¿Hay constancia de una obra que se llame exactamente así y sea de esas?
fn consta(p: &Pedido<'_>, es: impl Fn(Tipo) -> bool) -> bool {
    let exacta =
        Nombres::nuevos(std::iter::once(p.nombre).chain(p.nombres.iter().map(String::as_str)));
    p.ficha.is_some_and(|f| {
        f.lecturas
            .iter()
            .any(|l| es(l.tipo) && exacta.es_uno(&nombre_llano(&l.nombre)))
    })
}

/// ¿Se llaman así dos cosas distintas, y no se ha dicho cuál? Con solo una de ellas en la lista todavía no se sabe si habrá
/// que preguntar.
#[must_use]
pub fn puede_ser_otra(p: &Pedido<'_>) -> bool {
    let s = con_lo_que_consta(p);
    if s.clase.is_some() || !s.años.is_empty() || s.extension.is_some() || es_de_ordenador(&s) {
        return false;
    }
    let clases = [
        consta(p, |t| t == Tipo::Libro),
        consta(p, |t| matches!(t, Tipo::Pelicula | Tipo::Saga)),
        consta(p, |t| t == Tipo::Serie),
        consta(p, |t| t == Tipo::Juego),
        consta(p, |t| matches!(t, Tipo::Artista | Tipo::Disco)),
    ];
    clases.into_iter().filter(|c| *c).count() > 1
}

/// «Para mi Mac», «la 26.04»: un libro o una película no se piden así.
pub(crate) fn es_de_ordenador(s: &Senas) -> bool {
    s.sistema.is_some()
        || s.version.is_some()
        || matches!(
            s.clase,
            Some(Category::Programas | Category::Games | Category::Android)
        )
}

/// ¿Consta que existe una obra que se llame así, de la clase y del año que se han dicho?
#[must_use]
pub fn existe(p: &Pedido<'_>) -> bool {
    let exacta =
        Nombres::nuevos(std::iter::once(p.nombre).chain(p.nombres.iter().map(String::as_str)));
    p.ficha.is_some_and(|f| {
        f.lecturas.iter().any(|l| {
            let suya = clase_de_tipo(l.tipo);
            suya.is_some()
                && (p.senas.clase.is_none() || p.senas.clase == suya)
                && (p.senas.años.is_empty()
                    || p.senas.años.iter().any(|a| l.dato.contains(&a.to_string())))
                && exacta.es_uno(&nombre_llano(&l.nombre))
        })
    })
}

fn año(p: &Pedido<'_>, r: &Resultado) -> Cumple {
    let pedidos = &p.senas.años;
    if pedidos.is_empty() || r.proyecto.is_some() || aqui::es_programa(r) {
        return None;
    }
    let casa = |a: u16| pedidos.iter().any(|s| s.abs_diff(a) <= 1);
    let l = &crate::entera::leido(r).lectura;
    // Los demás años que lleve son de la copia: «Metropolis 1927 (2010 Restored)».
    let escrito = nombre_llano(&r.hit.title)
        .iter()
        .filter_map(|x| x.parse().ok())
        .any(|a: u16| pedidos.contains(&a));
    Some(match l.año {
        _ if escrito => Some(true),
        Some(suyo) if casa(suyo) => Some(true),
        // El de un libro o un disco es el de su edición.
        Some(_) if matches!(r.hit.category, Category::Libros | Category::Music) => None,
        Some(_) => Some(false),
        None => None,
    })
}

fn version(p: &Pedido<'_>, r: &Resultado) -> Cumple {
    let pedida = p.senas.version.as_deref()?;
    let suya = aqui::programa(r)
        .and_then(|x| x.version.as_ref())
        .map(ToString::to_string);
    // «26» es también la 26.04; «26.04», no la 26.10.
    Some(suya.map(|v| {
        v.strip_prefix(pedida)
            .is_some_and(|resto| !resto.starts_with(|c: char| c.is_ascii_digit()))
    }))
}

fn capitulo(p: &Pedido<'_>, r: &Resultado) -> Cumple {
    let (temporada, capitulo) = (p.senas.temporada, p.senas.capitulo);
    if temporada.is_none() && capitulo.is_none() {
        return None;
    }
    let q = r.hit.quality.as_ref();
    let (suya, suyo) = (q.and_then(|q| q.season), q.and_then(|q| q.episode));
    let mal = |pide: Option<u32>, tiene: Option<i64>| matches!((pide, tiene), (Some(a), Some(b)) if i64::from(a) != b);
    Some(if mal(temporada, suya) || mal(capitulo, suyo) {
        Some(false)
    } else if suya.is_none() && suyo.is_none() {
        None
    } else {
        // Una temporada entera lleva dentro el capítulo.
        Some(true)
    })
}

/// Lo que ya sabe mirar un filtro, puesto él solo.
fn por_filtro(p: &Pedido<'_>, r: &Resultado, pone: impl Fn(&mut Filtros, &Filtros)) -> Cumple {
    let mut uno = Filtros::default();
    pone(&mut uno, p.filtros);
    if uno == Filtros::default() || r.proyecto.is_some() || aqui::es_programa(r) {
        return None;
    }
    Some(if uno.cumple(r) {
        Some(true)
    } else if uno.incumple(r) {
        Some(false)
    } else {
        None
    })
}

fn calidad(p: &Pedido<'_>, r: &Resultado) -> Cumple {
    por_filtro(p, r, |f, pedido| {
        f.resolucion = pedido.resolucion;
        f.formato.clone_from(&pedido.formato);
    })
}

/// De un modelo o de un programa también se pide que no pase de un tamaño.
fn tamano(p: &Pedido<'_>, r: &Resultado) -> Cumple {
    let tope = p.filtros.max_bytes?;
    Some(r.hit.size.map(|b| b <= tope))
}

/// Si no se dice, es para este Mac; y entonces callarse no hace falta contarlo.
fn sistema(p: &Pedido<'_>, r: &Resultado) -> Cumple {
    let pedido = match p.senas.clase {
        Some(Category::Android) => Some(Sistema::Android),
        _ => p.senas.sistema,
    };
    es_para(pedido, r)
}

/// ¿Es para ese ordenador? Si no se dice cuál, para este Mac. Nada, si da igual.
pub(crate) fn es_para(pedido: Option<Sistema>, r: &Resultado) -> Cumple {
    if !aqui::es_programa(r) {
        return None;
    }
    let suyos = aqui::sistemas(r);
    if suyos.is_empty() {
        let entero = aqui::programa(r).is_some_and(|x| x.sistema_entero);
        // Lo que sube cualquiera sin decir para qué ordenador es puede ser hasta el código de hace treinta años: se avisa. A
        // lo de quien lo hace, solo si se ha pedido uno.
        let hay_que_saberlo = pedido.is_some() || !es_oficial(r);
        return (hay_que_saberlo && !entero).then_some(None);
    }
    let quiere = match pedido {
        Some(s) => s,
        // Lo de Android solo sale si se pide, y una máquina de antes va con un emulador.
        None if suyos
            .iter()
            .any(|s| matches!(s, Sistema::Maquina(_) | Sistema::Android)) =>
        {
            return None;
        }
        None if aqui::programa(r).is_some_and(|x| x.sistema_entero) => return None,
        None => Sistema::Mac,
    };
    Some(Some(suyos.contains(&quiere)))
}

/// ¿Lo ha dejado su fuente sin clasificar?
fn sin_clase(r: &Resultado) -> bool {
    r.hit.category == Category::Otros
}

/// De un programa, ¿consta que es para donde se quiere? El proyecto en GitHub y su instalador para Mac son los dos suyos, y
/// el que sirve es el segundo.
fn dice_que_va(p: &Pedido<'_>, r: &Resultado) -> bool {
    aqui::es_programa(r) && aqui::sistemas(r).contains(&p.senas.sistema.unwrap_or(Sistema::Mac))
}

/// Lo que se llama igual y es de otra clase, o de la misma y de otro año. Solo se pregunta si no se ha dicho nada que lo
/// distinga, si constan las dos y si hay de las dos.
fn son_dos(p: &Pedido<'_>, valen: &[(&Resultado, Vec<Que>)]) -> Option<Vec<String>> {
    let s = p.senas;
    // Decir de quién es basta si alguna lo lleva escrito. «Charada, la de Cary Grant» no la firma él: sigue sin saberse.
    let firmada = s.autor.as_deref().is_some_and(|quien| {
        let quien = nombre_llano(quien);
        valen.iter().any(|(r, _)| {
            let suyo = r.hit.procedencia.autor.as_deref().unwrap_or_default();
            let dice = nombre_llano(&format!("{} {suyo}", r.hit.title));
            !quien.is_empty() && quien.iter().all(|x| dice.contains(x))
        })
    });
    if s.clase.is_some()
        || !s.años.is_empty()
        || firmada
        || s.extension.is_some()
        || es_de_ordenador(s)
    {
        return None;
    }
    let exacta = Nombres::nuevos([p.nombre]);
    let consta = |tipos: &[Tipo]| {
        p.ficha.is_some_and(|f| {
            f.lecturas
                .iter()
                .any(|l| tipos.contains(&l.tipo) && exacta.es_uno(&nombre_llano(&l.nombre)))
        })
    };
    // Si ninguna de las dos cumple lo pedido, preguntar cuál no lleva a ningún sitio.
    let hay = |clases: &[Category]| {
        valen
            .iter()
            .any(|(r, calla)| calla.is_empty() && clases.contains(&r.hit.category))
    };
    use Category as C;
    // Sin fichas, lo que dice que son dos es que hayan llegado las dos.
    if p.sin_saber {
        let video = if hay(&[C::Movies]) {
            Some(t!("la película"))
        } else {
            hay(&[C::Tv, C::Anime]).then_some(t!("la serie"))
        };
        let video = video.filter(|_| hay(&[C::Libros]))?;
        return Some(
            [t!("el libro"), video]
                .map(|cual| format!("{}, {cual}", p.nombre))
                .to_vec(),
        );
    }
    // Si falta alguna fuente, de lo que se sabe que existe no se puede decir que no lo haya: dar por buena la única que ha
    // llegado sería elegir por la persona.
    let alguna = valen.iter().any(|(_, calla)| calla.is_empty());
    let puede_haber = |clases: &[Category]| hay(clases) || alguna && p.falta_alguna;
    let opciones: Vec<String> = [
        (
            consta(&[Tipo::Libro]) && puede_haber(&[C::Libros]),
            t!("el libro"),
        ),
        (
            consta(&[Tipo::Pelicula, Tipo::Saga]) && puede_haber(&[C::Movies]),
            t!("la película"),
        ),
        (
            consta(&[Tipo::Serie]) && puede_haber(&[C::Tv, C::Anime]),
            t!("la serie"),
        ),
        (consta(&[Tipo::Juego]) && hay(&[C::Games]), t!("el juego")),
        (
            consta(&[Tipo::Disco, Tipo::Artista]) && hay(&[C::Music]),
            t!("la música"),
        ),
    ]
    .into_iter()
    .filter(|(si, _)| *si)
    .map(|(_, cual)| format!("{}, {cual}", p.nombre))
    .collect();
    (opciones.len() > 1).then_some(opciones)
}

/// ¿Lo da quien lo hace, o una biblioteca que solo tiene lo que se puede repartir?
#[must_use]
pub fn es_oficial(r: &Resultado) -> bool {
    use SourceKind as F;
    if aqui::es_programa(r) || r.proyecto.is_some() {
        return aqui::es_de_fiar(r);
    }
    match r.hit.source {
        F::Gutenberg
        | F::Wikisource
        | F::LibriVox
        | F::OpenStax
        | F::WikimediaCommons
        | F::Kiwix
        | F::Nasa
        | F::PepperCarrot
        | F::WorldBank
        | F::DatosGob
        | F::Gallica
        | F::Met
        | F::Sistemas
        | F::HuggingFace
        | F::Zenodo => true,
        // Ahí sube cualquiera: solo si consta su permiso.
        F::InternetArchive => con_permiso(r),

        otra => otra.lo_publica_su_autor(),
    }
}

fn con_permiso(r: &Resultado) -> bool {
    matches!(
        procedencia::uso(r.hit.procedencia.licencia.as_deref()),
        Uso::Libre | Uso::Atribucion | Uso::CompartirIgual | Uso::SinUsoComercial | Uso::SinCambios
    )
}

/// Por qué esa: de dónde sale y qué cumple de lo pedido.
fn razones(p: &Pedido<'_>, r: &Resultado) -> Vec<String> {
    const CABEN: usize = 3;
    let mut por = Vec::new();
    if es_oficial(r) {
        por.push(if r.hit.source == SourceKind::Gutenberg {
            t!("es de dominio público").to_owned()
        } else if aqui::es_programa(r) || r.proyecto.is_some() {
            t!("viene de quien lo hace").to_owned()
        } else {
            t!("se puede repartir libremente").to_owned()
        });
    }
    if p.senas.relacion == Relacion::LoUltimo {
        por.push(t!("es lo más reciente que hay").to_owned());
    }
    let dicho = |que: Cumple| que == Some(Some(true));
    if dicho(version(p, r))
        && let Some(v) = &p.senas.version
    {
        por.push(tf!("es la {v}"));
    }
    // Si ya lo dice su nombre, repetirlo no es un motivo.
    let en_el_nombre = |a: &u16| crate::obra::de_resultado(r).contains(&a.to_string());
    if dicho(año(p, r)) && !p.senas.años.iter().any(en_el_nombre) {
        let suyo = crate::entera::leido(r).lectura.año;
        por.extend(
            suyo.or(p.senas.años.first().copied())
                .map(|a| tf!("es de {a}")),
        );
    }
    if p.filtros.idioma.is_some()
        && dicho(por_filtro(p, r, |f, pedido| {
            f.idioma.clone_from(&pedido.idioma)
        }))
    {
        let en = consultor::en_que_idioma(p.filtros.idioma.as_deref().unwrap_or_default());
        por.push(tf!("está {en}"));
    }
    if let Some(n) = p.filtros.resolucion.filter(|_| dicho(calidad(p, r))) {
        por.push(tf!("va en {n}p"));
    }
    if p.senas.sistema.is_some()
        && dicho(sistema(p, r))
        && let Some(s) = p.senas.sistema
    {
        por.push(tf!("es para {}", s.nombre()));
    }
    if dicho(tamano(p, r))
        && let Some(b) = r.hit.size
    {
        por.push(tf!("ocupa {}", crate::formato::tamano(b)));
    }
    if por.len() < 2
        && let Some(gente) = r.hit.seeders.filter(|n| *n > 1)
    {
        por.push(cuantos_la_comparten(gente));
    }
    if por.is_empty() {
        por.push(se_llama_asi().to_owned());
    }
    por.truncate(CABEN);
    por
}

/// En qué choca, con su dato: «es de 1962». Nada si no se sabe o si ya lo dice su título.
fn como_es(que: Que, r: &Resultado) -> Option<String> {
    let titulo = crate::obra::de_resultado(r);
    let sin_decir = |dato: &str| !titulo.contains(dato);
    match que {
        Que::Año => {
            let a = crate::entera::leido(r).lectura.año?;
            sin_decir(&a.to_string()).then(|| tf!("es de {a}"))
        }
        Que::Version => {
            let v = aqui::programa(r)?.version.as_ref()?.to_string();
            sin_decir(&v).then(|| tf!("es la {v}"))
        }
        Que::Sistema => {
            let suyos = aqui::sistemas(r);
            let s = suyos.first()?.nombre();
            sin_decir(s).then(|| tf!("es para {}", s))
        }
        Que::Idioma if crate::hallado::su_lengua(r) == undaload_sources::idioma::Lengua::Latino => {
            Some(t!("está en español latino").to_owned())
        }
        Que::Tamano => r
            .hit
            .size
            .map(|b| tf!("ocupa {}", crate::formato::tamano(b))),
        _ => None,
    }
}

fn cuantos_la_comparten(gente: u64) -> String {
    tf!("la comparten {gente} personas")
}

fn se_llama_asi() -> &'static str {
    t!("es la que se llama así")
}

/// Una lista dicha: «a, b y c».
fn y(partes: &[String]) -> String {
    match partes {
        [] => String::new(),
        [una] => una.clone(),
        [antes @ .., ultima] => format!("{}{}{ultima}", antes.join(", "), t!(" y ")),
    }
}

impl Dictamen {
    /// Lo que se le dice a la persona.
    #[must_use]
    pub fn frase(&self, nombre: &str, condiciones: &str) -> String {
        let titulo = crate::obra::de_resultado;
        match self {
            Self::Es { cual, por, .. } if por.is_empty() => tf!("Es esta: «{}».", titulo(cual)),
            Self::Es { cual, por, .. } => {
                tf!(
                    "Es esta: «{}». {}.",
                    titulo(cual),
                    crate::formato::mayuscula(&y(por))
                )
            }
            Self::Quiza { cual, calla, .. } => {
                let no_dice: Vec<String> = calla.iter().map(|q| q.no_dice().to_owned()).collect();
                tf!(
                    "No he encontrado ninguna que cumpla todo. La que más se acerca es «{}», que no dice {}.",
                    titulo(cual),
                    y(&no_dice)
                )
            }
            Self::Duda { .. } => tf!("Hay más de una cosa que se llama «{nombre}». ¿Cuál quieres?"),
            Self::NoEsta { casi } => {
                let que = if condiciones.is_empty() {
                    tf!("No he encontrado «{nombre}».")
                } else {
                    tf!("No he encontrado «{nombre}» {condiciones}.")
                };
                match casi {
                    Some((r, por)) => {
                        let choca = como_es(*por, r).unwrap_or_else(|| por.choca().to_owned());
                        let pero = tf!("Hay «{}», pero {}.", titulo(r), choca);
                        format!("{que} {pero}")
                    }
                    None => que,
                }
            }
        }
    }

    /// Lo mismo cuando su tarjeta va justo debajo: allí se ven su nombre y cuánta gente la comparte. Solo queda por qué es
    /// la que se ha pedido, si hay algo más que decir que el nombre.
    #[must_use]
    pub fn frase_con_su_tarjeta(&self) -> Option<String> {
        let Self::Es { cual, por, .. } = self else {
            return None;
        };
        let gente = cual.hit.seeders.map(cuantos_la_comparten);
        let por: Vec<String> = por
            .iter()
            .filter(|p| Some(*p) != gente.as_ref() && p.as_str() != se_llama_asi())
            .cloned()
            .collect();
        Some(if por.is_empty() {
            t!("Es esta.").to_owned()
        } else {
            tf!("Es esta: {}.", y(&por))
        })
    }

    /// Lo que se echa en falta en la que más se acerca: «No dice de qué año es.»
    #[must_use]
    pub fn pero(&self) -> Option<String> {
        let Self::Quiza { calla, .. } = self else {
            return None;
        };
        let no_dice: Vec<String> = calla.iter().map(|q| q.no_dice().to_owned()).collect();
        Some(tf!("No dice {}.", y(&no_dice)))
    }

    /// Pasa a ser esta la elegida, y la que lo era queda entre las otras. Dice si ha cambiado.
    pub(crate) fn elegir(&mut self, r: &Resultado) -> bool {
        let (Self::Es { cual, otras, .. } | Self::Quiza { cual, otras, .. }) = self else {
            return false;
        };
        let clave = r.clave();
        if cual.clave() == clave {
            return false;
        }
        otras.retain(|o| o.clave() != clave);
        let antes = std::mem::replace(&mut **cual, r.clone());
        otras.insert(0, antes);
        true
    }

    /// Quita las que no son esa obra. Si no lo es ni la elegida, pasa la siguiente, o no hay ninguna.
    pub(crate) fn quedarse_con(&mut self, es: impl Fn(&Resultado) -> bool) {
        let (Self::Es { cual, otras, .. } | Self::Quiza { cual, otras, .. }) = self else {
            return;
        };
        otras.retain(&es);
        if es(cual) {
            return;
        }
        if otras.is_empty() {
            *self = Self::NoEsta { casi: None };
        } else {
            **cual = otras.remove(0);
        }
    }

    /// Las que se enseñan, la elegida delante.
    #[must_use]
    pub fn a_la_vista(&self) -> Vec<Resultado> {
        match self {
            Self::Es { cual, otras, .. } | Self::Quiza { cual, otras, .. } => {
                std::iter::once(cual.as_ref())
                    .chain(otras)
                    .cloned()
                    .collect()
            }
            Self::Duda { .. } | Self::NoEsta { .. } => Vec::new(),
        }
    }
}

#[cfg(test)]
mod pruebas;
