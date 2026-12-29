//! Lo pedido va en campos, y de cada fila se sabe, campo por campo, si lo cumple, si no, o si no lo dice.
//!
//! Hay un solo juez. Con lo mismo se elige la tarjeta y su botón, se marcan las filas que lee el modelo y se decide si algo se puede
//! descargar: así no puede ofrecerse una cosa y descargarse otra.

use serde::Deserialize;
use undaload_brain::assistant::Category as Clase;
use undaload_brain::consejo::Idea;
use undaload_brain::descargar as dice;
use undaload_sources::category::Category;
use undaload_sources::entera::sirve_en;
use undaload_sources::idioma::Lengua;
use undaload_sources::publicacion::{self, Numero, nombre_llano};
use undaload_sources::senas::{self, Senas};

use super::{Pedida, clase_de, sin_lo_que_no_quiere};
use crate::consejo;
use crate::consultor::{self, Filtros};
use crate::dictamen::{self, Dictamen, Que};
use crate::encontrar::PedidoDicho;
use crate::formato;
use crate::hallado;
use crate::state::Resultado;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Campo {
    Tipo,
    Temporada,
    Idioma,
    Formato,
    Calidad,
    Ano,
    Autor,
    /// Para qué ordenador es.
    Sistema,
}

const TODOS: [Campo; 8] = [
    Campo::Tipo,
    Campo::Temporada,
    Campo::Idioma,
    Campo::Formato,
    Campo::Calidad,
    Campo::Ano,
    Campo::Autor,
    Campo::Sistema,
];

/// Lo que dice una fila de un campo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dice {
    Cumple,
    /// Lo es a medias: está en español de América, y quien habla el de España ha pedido «en español». Se dice antes de descargarla.
    Casi,
    No,
    Calla,
}

/// Lo que dice una fila de cada campo que se ha pedido.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Cotejo(Vec<(Campo, Dice)>);

impl Cotejo {
    fn dice(&self, c: Campo) -> Option<Dice> {
        self.0.iter().find(|(x, _)| *x == c).map(|(_, d)| *d)
    }

    fn con(&self, d: Dice) -> impl Iterator<Item = Campo> {
        self.0.iter().filter(move |(_, x)| *x == d).map(|(c, _)| *c)
    }

    /// Lo que ha pedido ella y no cumple. Una temporada que no se dice tampoco vale: no hay forma de saber cuál es.
    pub(crate) fn choca(&self, p: &Pedida) -> Option<Campo> {
        let calla_la_temporada = self.con(Dice::Calla).find(|c| *c == Campo::Temporada);
        self.con(Dice::No)
            .find(|c| p.firme(*c))
            .or(calla_la_temporada)
    }

    /// Por qué no se descarga, venga de donde venga: lo que ha pedido ella y no cumple, o que es de otro tipo. Un disco no es un pódcast que
    /// hable de él, aunque lo de que sea un disco solo lo piense el modelo.
    pub(crate) fn impide(&self, p: &Pedida) -> Option<Campo> {
        let otro_tipo = p.parecida || self.dice(Campo::Tipo) == Some(Dice::No);
        self.choca(p).or(otro_tipo.then_some(Campo::Tipo))
    }

    /// Dice que es de otra cosa. Si lo calla, no.
    pub(crate) fn no_cumple(&self, c: Campo) -> bool {
        self.dice(c) == Some(Dice::No)
    }

    pub(crate) fn casi(&self) -> bool {
        self.con(Dice::Casi).next().is_some()
    }

    pub(crate) fn calla(&self, c: Campo) -> bool {
        self.dice(c) == Some(Dice::Calla)
    }

    /// Cuanto menos, mejor. Que sea otra obra, por su clase o su año, pesa más que no decir en qué idioma está.
    fn puesto(&self, p: &Pedida) -> (bool, usize, usize, usize) {
        let cuantas = |d: Dice, firmes: bool| self.con(d).filter(|c| p.firme(*c) == firmes).count();
        (
            self.choca(p).is_some(),
            cuantas(Dice::No, false),
            // Peor que callarlo no es: de la que lo calla puede salir cualquier cosa.
            2 * cuantas(Dice::Calla, true) + cuantas(Dice::Casi, true),
            cuantas(Dice::Calla, false),
        )
    }

    /// Lo que lee el modelo al final de la fila.
    pub(crate) fn avisos(&self, p: &Pedida) -> Vec<String> {
        let nombre = |c: Campo| match c {
            Campo::Tipo => "kind",
            Campo::Temporada => "season",
            Campo::Idioma => "language",
            Campo::Formato => "format",
            Campo::Calidad => "quality",
            Campo::Ano => "year",
            Campo::Autor => "author",
            Campo::Sistema => "computer",
        };
        let no = self.con(Dice::No).map(|c| {
            if c == Campo::Tipo && p.para_oir {
                "NOT an audiobook".to_owned()
            } else if p.firme(c) {
                format!("NOT the {} asked for", nombre(c))
            } else {
                format!("another {}", nombre(c))
            }
        });
        let calla = self
            .con(Dice::Calla)
            .filter(|c| p.firme(*c) || *c == Campo::Autor)
            .map(|c| match (c, p.idioma.as_deref()) {
                (Campo::Idioma, Some(i)) => format!("does not say it is in {i}"),
                _ => format!("does not say its {}", nombre(c)),
            });
        let casi = self
            .casi()
            .then(|| "in Latin American Spanish, not in Spanish from Spain".to_owned());
        no.chain(casi).chain(calla).collect()
    }
}

impl Pedida {
    /// ¿Ha dicho qué es?
    pub(crate) fn dice_de_que_tipo(&self) -> bool {
        clase_de(&self.tipo) != Clase::Other
    }

    /// La misma, para quien la comprueba entre varias.
    pub(crate) fn idea(&self) -> Idea {
        Idea {
            titulo: self
                .traducido
                .clone()
                .unwrap_or_else(|| self.titulo.clone()),
            original: self.traducido.is_some().then(|| self.titulo.clone()),
            año: self.ano,
            de: self.autor.clone(),
            porque: String::new(),
        }
    }

    /// La de algo que ya se enseñaba, por su nombre y sin las marcas de la copia.
    pub(crate) fn de(r: &Resultado) -> Self {
        let nombre = publicacion::leer(&r.hit.title, r.hit.category == Category::Anime).nombre;
        Self {
            titulo: super::suyas::corto(&nombre.join(" ")),
            ..Self::default()
        }
    }

    /// ¿Lo ha pedido ella? Entonces no se cambia por otra cosa. Lo que solo piensa el modelo, como el año o quién lo hizo, ordena; si
    /// nada lo cumple, puede ser que se equivoque y no quita nada.
    pub(crate) fn firme(&self, c: Campo) -> bool {
        matches!(
            c,
            Campo::Temporada | Campo::Idioma | Campo::Formato | Campo::Calidad | Campo::Sistema
        ) || self.firmes.contains(&c)
    }

    /// No se sabe de qué clase la quiere.
    pub(crate) fn sin_tipo(&mut self) {
        self.tipo.clear();
        self.firmes.retain(|c| *c != Campo::Tipo);
    }

    /// De qué clase es, si lo ha dicho ella.
    pub(crate) fn clase_firme(&self) -> Option<Category> {
        consultor::categoria_de(clase_de(&self.tipo)).filter(|_| self.firme(Campo::Tipo))
    }

    /// Lo que ha escrito ella con todas las letras y el modelo no ha puesto en su sitio.
    pub(crate) fn completar(&mut self, dicho: &str) {
        let dicho = &sin_lo_que_no_quiere(dicho);
        let senas = senas::leer(dicho);
        self.temporada = self.temporada.or(senas.temporada);
        self.latino |= dice_que_latino(dicho);
        self.para_oir |= para_oir(dicho);
        if self.para_oir && self.tipo.is_empty() {
            "libro".clone_into(&mut self.tipo);
        }
        if self.idioma.is_none() {
            let otro = || undaload_brain::lengua_pedida::codigo(dicho);
            self.idioma = senas.idioma.or_else(otro).map(str::to_owned);
        }
        if self.formato.is_none() {
            // «En mp3», sin nada delante: no hay título que apartar, y también lo dice.
            let suyo = dice::formato_dicho(dicho)
                .or_else(|| dice::formato_dicho(&format!("x {}", dicho.trim())));
            self.formato = suyo.map(|f| f.formato.to_owned());
        }
        if self.calidad.is_none() {
            self.calidad = senas.lineas.map(|n| format!("{n}p"));
        }
        self.sistema = self.sistema.or(senas.sistema);
        if self.ano.is_none() {
            self.ano = senas.años.first().copied();
        }
        if self.ano.is_some_and(|a| senas.años.contains(&a)) {
            self.firmar(Campo::Ano);
        }
        let suya = consultor::categoria_de(clase_de(&self.tipo));
        let la_dice = hallado::clase_dicha(dicho);
        // «El libro de la selva» es un título; si él también lo toma por un libro, lo es.
        let un_libro = || {
            nombre_llano(dicho)
                .iter()
                .any(|w| ["libro", "libros", "book", "books"].contains(&w.as_str()))
                || dicho.contains('书')
        };
        match (suya, la_dice) {
            // Lo que dice ella que es manda sobre lo que piense él.
            (_, Some(c)) if !suya.is_some_and(|a| a == c || es_de_ver(a) && es_de_ver(c)) => {
                como_se_escribe(c).clone_into(&mut self.tipo);
                self.firmar(Campo::Tipo);
            }
            (Some(_), Some(_)) => self.firmar(Campo::Tipo),
            (Some(Category::Libros), None) if un_libro() => self.firmar(Campo::Tipo),
            _ => {}
        }
    }

    /// La misma obra que otra de la conversación: de «bájala en español» solo cambia el idioma.
    pub(crate) fn heredar(&mut self, de: &Self, r: &Resultado) {
        if clase_de(&self.tipo) == Clase::Other {
            self.tipo.clone_from(&de.tipo);
        }
        // El autor, solo si consta: el que pensó el modelo se puede haber equivocado.
        let consta = |a: &&String| consejo::lo_firma(r, a);
        self.autor = self
            .autor
            .take()
            .or_else(|| de.autor.as_ref().filter(consta).cloned());
        self.ano = self.ano.or(de.ano);
        self.traducido = self.traducido.take().or_else(|| de.traducido.clone());
        let clase = consultor::categoria_de(clase_de(&self.tipo));
        if clase.is_some_and(|c| hallado::es_de_clase(r, c)) {
            self.firmar(Campo::Tipo);
        }
    }

    /// Lo que ya se ha pedido de la misma obra y sigue valiendo.
    pub(crate) fn seguir_pidiendo(&mut self, ultima: &Self) {
        self.temporada = self.temporada.or(ultima.temporada);
        self.latino |= ultima.latino;
        self.para_oir |= ultima.para_oir;
        self.sistema = self.sistema.or(ultima.sistema);
        for (suyo, de) in [
            (&mut self.idioma, &ultima.idioma),
            (&mut self.formato, &ultima.formato),
            (&mut self.calidad, &ultima.calidad),
        ] {
            if suyo.is_none() {
                suyo.clone_from(de);
            }
        }
    }

    fn firmar(&mut self, c: Campo) {
        if !self.firmes.contains(&c) {
            self.firmes.push(c);
        }
    }

    fn lineas(&self) -> Option<u32> {
        lineas_de(self.calidad.as_deref()?)
    }

    /// Lo mismo, para lo que ya sabe decidir la app: cómo se llama y con qué se filtra.
    pub(crate) fn dicho(&self) -> PedidoDicho {
        let idioma = self.idioma.as_deref().and_then(codigo);
        let firmado = matches!(clase_de(&self.tipo), Clase::Books | Clase::Music);
        PedidoDicho {
            nombre: self.titulo.trim().to_owned(),
            senas: Senas {
                autor: self.autor.clone().filter(|_| firmado),
                clase: consultor::categoria_de(clase_de(&self.tipo)),
                temporada: self.temporada,
                idioma,
                lineas: self.lineas(),
                ..Senas::default()
            },
            filtros: Filtros {
                idioma: idioma.map(str::to_owned),
                resolucion: self.lineas(),
                ..Filtros::default()
            },
            ..PedidoDicho::default()
        }
    }
}

/// «En audiolibro»: un artículo sobre robots no se oye.
fn para_oir(dicho: &str) -> bool {
    nombre_llano(dicho)
        .iter()
        .any(|p| p.starts_with("audiolibro") || p.starts_with("audiobook"))
        || dicho.contains("有声书")
}

/// «En latino», «español de México»: entonces ese es el suyo.
fn dice_que_latino(dicho: &str) -> bool {
    let llano = formato::llano(dicho);
    [
        "latino",
        "latam",
        "latinoameric",
        "de america",
        "de mexico",
        "latin american",
    ]
    .iter()
    .any(|p| llano.contains(p))
        || dicho.contains("拉美")
}

/// Esa clase, como la escribe el modelo.
pub(crate) fn como_se_escribe(c: Category) -> &'static str {
    match c {
        Category::Movies => "pelicula",
        Category::Tv => "serie",
        Category::Anime => "anime",
        Category::Music => "musica",
        Category::Libros => "libro",
        Category::Games => "juego",
        Category::Programas | Category::Android => "programa",
        _ => "otro",
    }
}

/// ¿Dice estar en el idioma de la app? Nada, si no lo dice.
pub(crate) fn en_el_de_la_app(r: &Resultado) -> Option<bool> {
    use undaload_idioma::Idioma as De;
    let suya = crate::hallado::su_lengua(r);
    if suya == Lengua::NoDice {
        return None;
    }
    let de_ella = match undaload_idioma::actual() {
        De::Ingles => Lengua::Ingles,
        De::Chino => return (r.hit.procedencia.lengua != Some("zh")).then_some(false),
        _ => Lengua::Castellano,
    };
    let espanol = matches!(
        suya,
        Lengua::Castellano | Lengua::CastellanoYLatino | Lengua::Espanol
    );
    Some(suya == Lengua::DobleAudio || suya == de_ella || de_ella == Lengua::Castellano && espanol)
}

pub(crate) fn es_de_ver(c: Category) -> bool {
    matches!(c, Category::Movies | Category::Tv | Category::Anime)
}

/// «es-ES» y «ES» son «es».
fn codigo(idioma: &str) -> Option<&'static str> {
    const CONOCIDOS: [&str; 13] = [
        "es", "en", "fr", "it", "de", "pt", "ja", "zh", "ko", "ru", "ca", "gl", "eu",
    ];
    let llano = idioma.trim().to_lowercase();
    CONOCIDOS.into_iter().find(|c| llano.starts_with(c))
}

/// Compara una fila con lo pedido, campo por campo.
pub(crate) fn cotejar(r: &Resultado, p: &Pedida) -> Cotejo {
    Cotejo(
        TODOS
            .into_iter()
            .filter_map(|c| Some((c, uno(r, p, c)?)))
            .collect(),
    )
}

fn si(cumple: bool) -> Dice {
    if cumple { Dice::Cumple } else { Dice::No }
}

/// Nada, si no se ha pedido o si en esa clase de cosas no dice nada.
fn uno(r: &Resultado, p: &Pedida, c: Campo) -> Option<Dice> {
    // Lo que nadie ha clasificado también se mira: si no dice en qué idioma está, no lo dice, y no es que dé igual.
    let de_ver = es_de_ver(r.hit.category) || r.hit.category == Category::Otros;
    match c {
        Campo::Tipo => {
            let clase = consultor::categoria_de(clase_de(&p.tipo))?;
            Some(de_que_tipo(r, clase, p))
        }
        Campo::Temporada => {
            let n = p.temporada?;
            Some(
                match publicacion::leer(&r.hit.title, r.hit.category == Category::Anime).numero {
                    Some(Numero::Temporadas { primera, ultima }) => {
                        si((primera..=ultima).contains(&n))
                    }
                    Some(Numero::Episodios { temporada, .. }) => si(temporada == n),
                    _ if r.hit.category == Category::Movies => Dice::No,
                    _ => Dice::Calla,
                },
            )
        }
        Campo::Idioma => {
            // Un audiolibro va con la música: si se pide un libro en español, también se le mira.
            let da_igual = |c| {
                matches!(
                    c,
                    Category::Music | Category::Games | Category::Programas | Category::Android
                )
            };
            let pedida = consultor::categoria_de(clase_de(&p.tipo));
            if pedida.map_or_else(|| da_igual(r.hit.category), da_igual) {
                return None;
            }
            let pide = codigo(p.idioma.as_deref()?)?;
            // Un libro titulado «Duna» está en español: el original se llama de otra manera.
            let lleva_su_titulo = || {
                let suyas = nombre_llano(&r.hit.title);
                nombre_llano(&p.titulo).iter().all(|w| suyas.contains(w))
            };
            // Con la app en español, el español a secas es el de España.
            let solo_latino = pide == "es"
                && !p.latino
                && undaload_idioma::actual() == undaload_idioma::Idioma::Espanol
                && hallado::su_lengua(r) == Lengua::Latino;
            if solo_latino {
                return Some(Dice::Casi);
            }
            Some(match idioma(r, pide) {
                Dice::Calla
                    if p.en_su_idioma
                        && r.hit.category == Category::Libros
                        && lleva_su_titulo() =>
                {
                    Dice::Cumple
                }
                dice => dice,
            })
        }
        Campo::Formato => {
            let pide = formato::llano(p.formato.as_deref()?);
            let lo_nombra = nombre_llano(&r.hit.title).contains(&pide);
            Some(match consultor::formato_de(r) {
                _ if lo_nombra => Dice::Cumple,
                Some(suyo) => si(suyo == pide),
                None => Dice::Calla,
            })
        }
        Campo::Calidad => {
            let filtro = Filtros {
                resolucion: Some(p.lineas()?),
                ..Filtros::default()
            };
            if !de_ver {
                return None;
            }
            Some(if filtro.cumple(r) {
                Dice::Cumple
            } else if filtro.incumple(r) {
                Dice::No
            } else {
                Dice::Calla
            })
        }
        Campo::Ano => {
            let ano = p.ano.filter(|a| (1880..=2100).contains(a))?;
            if !de_ver {
                // El de un libro o un disco es el de su edición.
                return None;
            }
            let suyo = r.ficha.año.and_then(|a| u16::try_from(a).ok());
            // «IT - 2017 (Latino)»: lo lleva escrito, aunque no se haya leído como su año.
            let escrito = || nombre_llano(&r.hit.title).contains(&ano.to_string());
            let suyo = suyo.or_else(|| escrito().then_some(ano));
            Some(suyo.map_or(Dice::Calla, |a| si(a.abs_diff(ano) <= 1)))
        }
        Campo::Sistema => dictamen::es_para(p.sistema, r).map(|v| match v {
            Some(si_o_no) => si(si_o_no),
            None => Dice::Calla,
        }),
        Campo::Autor => {
            let firmado = matches!(r.hit.category, Category::Libros | Category::Music);
            let autor = p.autor.as_deref().filter(|_| firmado)?;
            Some(if consejo::lo_firma(r, autor) {
                Dice::Cumple
            } else {
                Dice::Calla
            })
        }
    }
}

/// ¿Es un juego, un disco, un programa…? Lo dice la fuente y, si es de otra cosa que se le parece, lo que cuenta de sí mismo.
fn de_que_tipo(r: &Resultado, clase: Category, p: &Pedida) -> Dice {
    use undaload_sources::publicacion::Especie;
    let suya = r.hit.category;
    let firme = p.firme(Campo::Tipo);
    let especie = || crate::entera::leido(r).lectura.especie;
    let habla_de_el = || {
        let de_radio = |t: &str| {
            t.contains("播客") || nombre_llano(t).iter().any(|w| w.starts_with("podcast"))
        };
        de_radio(&r.hit.title) && !de_radio(&p.titulo)
    };
    let lo_que_cuenta = r.proyecto.as_ref().map(|x| x.descripcion.as_str());
    match clase {
        Category::Libros if p.para_oir => si(crate::gusto::es_audiolibro(r)),
        Category::Libros if p.abierta && crate::gusto::es_audiolibro(r) => Dice::No,
        Category::Music if suya == Category::Music => {
            si(!habla_de_el() && especie() != Some(Especie::Audiolibro))
        }
        // Los juegos libres del Mac van en el catálogo de programas, con lo que son.
        Category::Games if matches!(suya, Category::Games | Category::Programas) => {
            match lo_que_cuenta.filter(|d| !d.is_empty()) {
                Some(d) => si(consejo::es_un_juego(d)),
                None if suya == Category::Games => Dice::Cumple,
                None => Dice::Calla,
            }
        }
        Category::Programas if matches!(suya, Category::Games | Category::Android) => Dice::Calla,
        // Lo que se oye en vez de leerse solo vale si no ha dicho que es un libro.
        Category::Libros if suya == Category::Music && !firme => {
            if especie() == Some(Especie::Audiolibro) {
                Dice::Calla
            } else {
                Dice::No
            }
        }
        c if es_de_ver(c) && suya == Category::Adult => Dice::Cumple,
        _ => match hallado::es_de_clase(r, clase) {
            // Nadie lo ha clasificado: puede serlo, y no lo dice.
            true if suya == Category::Otros && !es_de_ver(clase) => Dice::Calla,
            false if suya == Category::Otros && es_de_ver(clase) && !firme => Dice::Calla,
            es => si(es),
        },
    }
}

/// «trad. Ramón Hernández», «Colección Austral»: no dice en qué idioma está, y se sabe por quién lo tradujo o dónde salió.
pub(crate) fn su_edicion_es_espanola(titulo: &str) -> bool {
    const LO_DICEN: [&str; 8] = [
        "traduccion",
        "traductor",
        "traductora",
        "traducido",
        "coleccion",
        "clasicos",
        "edicion",
        "ediciones",
    ];
    let suyas = nombre_llano(titulo);
    // «Trad.» lo escriben también en Italia y en Francia, y detrás dicen «di» o «par».
    let de_fuera = |p: &String| ["di", "da", "par", "por", "du"].contains(&p.as_str());
    let abreviado = suyas.windows(2).any(|v| v[0] == "trad" && !de_fuera(&v[1]));
    abreviado || suyas.iter().any(|p| LO_DICEN.contains(&p.as_str()))
}

fn idioma(r: &Resultado, pide: &str) -> Dice {
    let suya = hallado::su_lengua(r);
    let otro = undaload_brain::lengua_pedida::otra(&format!(
        "en {}",
        super::como_se_llama_el_idioma(pide)
    ));
    if otro.is_some_and(|como| undaload_brain::lengua_pedida::lo_dice(&r.hit.title, como))
        || pide == "zh" && consultor::libro_en_chino(r)
    {
        return Dice::Cumple;
    }
    let valen = crate::entera::lenguas_pedidas("", Some(pide));
    if valen.iter().any(|v| sirve_en(suya, *v))
        || pide == "es" && suya == Lengua::NoDice && su_edicion_es_espanola(&r.hit.title)
    {
        return Dice::Cumple;
    }
    match suya {
        // «Varios idiomas» no dice cuáles. En inglés, lo corriente es no decirlo.
        Lengua::NoDice if pide == "en" => Dice::Cumple,
        Lengua::NoDice | Lengua::DobleAudio => Dice::Calla,
        Lengua::Otra if otro.is_some() => Dice::Calla,
        _ => Dice::No,
    }
}

/// ¿Espera el modelo una que aún no ha llegado? «It», de 2017, y de momento solo está la de 1990.
pub(crate) fn puede_llegar_otra(suyas: &[&Resultado], p: &Pedida) -> bool {
    let filas: Vec<Cotejo> = suyas.iter().map(|r| cotejar(r, p)).collect();
    TODOS.into_iter().filter(|c| !p.firme(*c)).any(|c| {
        let dicen: Vec<Dice> = filas.iter().filter_map(|x| x.dice(c)).collect();
        !dicen.is_empty() && !dicen.contains(&Dice::Cumple)
    })
}

/// Lo que sabe el modelo de ella y ninguna cumple, para que no la confunda con lo que hay.
pub(crate) fn lo_que_no_ha_salido(suyas: &[&Resultado], p: &Pedida) -> Option<String> {
    let ninguna = |c: Campo| {
        let dicen: Vec<Dice> = suyas.iter().filter_map(|r| uno(r, p, c)).collect();
        !p.firme(c) && !dicen.is_empty() && !dicen.contains(&Dice::Cumple)
    };
    let ano = ninguna(Campo::Ano).then(|| {
        let ano = p.ano.unwrap_or_default();
        format!("None of these is from {ano}.")
    });
    let tipo = ninguna(Campo::Tipo).then(|| format!("None of these is a {}.", p.tipo));
    ano.or(tipo)
}

/// «1080p», «4k». Lo primero de una frase se toma por su título: por eso va detrás de algo.
fn lineas_de(calidad: &str) -> Option<u32> {
    senas::leer(&format!("en {calidad}")).lineas
}

/// Las que son la obra, de la que mejor cumple a la que peor, y lo que dice cada una. A igualdad se quedan como estaban en la lista.
pub(crate) fn ordenar<'a>(
    suyas: impl IntoIterator<Item = &'a Resultado>,
    p: &Pedida,
) -> Vec<(&'a Resultado, Cotejo)> {
    let mut filas: Vec<(&Resultado, Cotejo)> =
        suyas.into_iter().map(|r| (r, cotejar(r, p))).collect();
    // Lo que solo piensa el modelo, si no lo cumple ninguna, no cuenta.
    for c in TODOS.into_iter().filter(|c| !p.firme(*c)) {
        if !filas.iter().any(|(_, x)| x.dice(c) == Some(Dice::Cumple)) {
            let avisa = c == Campo::Autor;
            for (_, x) in &mut filas {
                x.0.retain(|(suyo, _)| *suyo != c || avisa);
            }
        }
    }
    // De un programa, a igualdad, el de quien lo hace.
    let suelto = |r: &Resultado| crate::aqui::es_programa(r) && !dictamen::es_oficial(r);
    // «Ubuntu» es la distribución, y no un proyecto cualquiera de GitHub que se llame igual: delante, los catálogos de lo oficial.
    let de_una_forja = |r: &Resultado| {
        use undaload_sources::SourceKind as F;
        let forja = r.proyecto.as_ref().map(|x| x.forja).unwrap_or(r.hit.source);
        crate::aqui::es_programa(r) && matches!(forja, F::GitHub | F::GitLab)
    };
    let no_va = |r: &Resultado| !p.otro_ordenador && para_este_mac(r) == Some(false);
    // En cine y series, sin pedir otro, el idioma de partida es el de ella: delante las que lo dicen, y luego las que callan.
    let de_su_idioma = |r: &Resultado| {
        if p.idioma.is_some() || !es_de_ver(r.hit.category) {
            return 0;
        }
        match en_el_de_la_app(r) {
            Some(true) => 0,
            None => 1,
            Some(false) => 2,
        }
    };
    // La que comparte uno solo tarda o no acaba: detrás de cualquiera del mismo idioma que tenga más gente.
    let a_solas = |r: &Resultado| es_de_ver(r.hit.category) && r.hit.seeders == Some(1);
    // Si no ha pedido calidad, una de tamaño razonable: de una serie de doce gigas no se elige la de sesenta.
    let medio = {
        let mut suyos: Vec<u64> = filas.iter().filter_map(|(r, _)| r.hit.size).collect();
        suyos.sort_unstable();
        suyos.get(suyos.len() / 2).copied().unwrap_or(0)
    };
    let desmedida = |r: &Resultado| {
        const DE_SOBRA: u64 = 8_000_000_000;
        p.calidad.is_none()
            && es_de_ver(r.hit.category)
            && r.hit.size.is_some_and(|b| b > DE_SOBRA && b > 2 * medio)
    };
    let nombrado = nombre_llano(&p.titulo);
    let rara = |r: &Resultado| crate::aqui::es_programa(r).then(|| rareza(r, &nombrado));
    // A igualdad, la que da su sitio. Se compara con las que cumplen lo mismo que la mejor.
    let mejor = filas.iter().map(|(_, x)| x.puesto(p)).min();
    let iguales = filas.iter().filter(|(_, x)| Some(x.puesto(p)) == mejor);
    let entre = crate::de_su_sitio::Entre::de(iguales.map(|(r, _)| *r));
    filas.sort_by_key(|(r, x)| {
        (
            x.puesto(p),
            de_su_idioma(r),
            a_solas(r),
            no_va(r),
            suelto(r),
            de_una_forja(r),
            desmedida(r),
            rara(r),
            !entre.va_delante(r),
        )
    });
    filas
}

/// Cuántas cosas pide con esa frase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cuantas {
    /// Una de cada una que nombra.
    Una,
    Estas(usize),
    /// «Todas», «descárgalos», una colección.
    Todas,
}

/// «Descarga Ubuntu» es una, aunque haya ocho. Más, solo si nombra varias, dice cuántas o las quiere todas.
pub(crate) fn cuantas_pide(dicho: &str) -> Cuantas {
    if let Some(n) = super::cuantas_dice(dicho) {
        return Cuantas::Estas(n);
    }
    let llano = nombre_llano(dicho);
    let en_plural = |p: &str| {
        [
            "them",
            "these",
            "those",
            "esas",
            "esos",
            "estas",
            "estos",
            "otras",
            "otros",
            "others",
            "ellas",
            "ellos",
            "coleccion",
            "collection",
            "saga",
            "discografia",
            "discography",
            "trilogia",
            "trilogy",
            "pack",
        ]
        .contains(&p)
            || p.len() > 5
                && [
                    "alas", "alos", "elas", "elos", "arlas", "arlos", "rlas", "rlos",
                ]
                .iter()
                .any(|f| p.ends_with(f))
    };
    // «The Four Seasons» es un título. «The four seasons of The Wire», no.
    let es_vivaldi = llano.ends_with(&["the", "four", "seasons"].map(str::to_owned));
    let todas = !es_vivaldi && (dice::pide_todo(dicho) || dice::quiere_varias_temporadas(dicho))
        || llano.iter().any(|p| en_plural(p))
        || ["这些", "它们", "他们", "全部", "所有", "系列", "合集"]
            .iter()
            .any(|p| dicho.contains(p));
    if todas { Cuantas::Todas } else { Cuantas::Una }
}

/// Cuántas cosas distintas junta la frase: «el VLC y el Keka» son dos.
fn partes(dicho: &str) -> usize {
    let llano = formato::llano(dicho);
    let juntan = llano
        .split_whitespace()
        .filter(|p| ["y", "e", "and"].contains(p))
        .count();
    // Si se quedó algo por hacer va delante, en su renglón, y también es una.
    dicho.lines().count().max(1) + juntan + dicho.matches([',', '，', '、', '和', '跟']).count()
}

/// De lo que se iba a descargar, lo que de verdad ha pedido. Va aquí, con lo demás que decide si algo se descarga: lo elija quien lo elija,
/// con «descarga Ubuntu» no se ponen ocho.
pub(crate) fn las_que_pide<T>(dicho: &str, suyas: Vec<(T, &Pedida)>) -> Vec<T> {
    let suyas_todas = |v: Vec<(T, &Pedida)>| v.into_iter().map(|(t, _)| t).collect();
    let caben = match cuantas_pide(dicho) {
        Cuantas::Todas => return suyas_todas(suyas),
        Cuantas::Estas(n) => return suyas.into_iter().take(n).map(|(t, _)| t).collect(),
        Cuantas::Una => partes(dicho),
    };
    let mut titulos: Vec<String> = Vec::new();
    let mut quedan = Vec::new();
    for (t, p) in suyas {
        let suyo = formato::llano(p.titulo.trim());
        let la_nombra = || super::lo_dice_entero(&p.titulo, dicho);
        if titulos.contains(&suyo) || titulos.len() >= caben && !la_nombra() {
            continue;
        }
        titulos.push(suyo);
        quedan.push(t);
    }
    quedan
}

/// De las versiones de un programa, cuánto se aleja cada una de la normal y de ahora para este Mac: la de servidores, una variante o la de
/// otro procesador van detrás, salvo que se haya nombrado.
type Rareza = (
    usize,
    u8,
    std::cmp::Reverse<Option<undaload_sources::programa::Version>>,
);

fn rareza(r: &Resultado, nombrado: &[String]) -> Rareza {
    use undaload_sources::programa::Chip;
    const OTRAS: [&str; 21] = [
        "server", "netboot", "netinst", "minimal", "core", "cloud", "beta", "daily", "alpha",
        "preview", "nightly", "mate", "unity", "budgie", "kubuntu", "xubuntu", "lubuntu", "studio",
        "cinnamon", "kylin", "edubuntu",
    ];
    let titulo = nombre_llano(&r.hit.title);
    let tiene = |v: &[String], o: &str| v.iter().any(|p| p == o);
    let raras = OTRAS
        .iter()
        .filter(|o| tiene(&titulo, o) != tiene(nombrado, o));
    let mio = if cfg!(target_arch = "aarch64") {
        Chip::Arm
    } else {
        Chip::Intel
    };
    let chip = match crate::aqui::chip(r) {
        Some(c) if c == mio || c == Chip::Universal => 0,
        None => 1,
        Some(_) => 2,
    };
    let version = crate::aqui::programa(r).and_then(|p| p.version.clone());
    (raras.count(), chip, std::cmp::Reverse(version))
}

/// De esas, la normal.
pub(crate) fn la_normal<'a>(suyas: &[&'a Resultado], dicho: &str) -> Option<&'a Resultado> {
    let nombrado = nombre_llano(dicho);
    let de_un_programa = suyas.iter().filter(|r| crate::aqui::es_programa(r));
    de_un_programa.min_by_key(|r| rareza(r, &nombrado)).copied()
}

/// Cumple todo menos el idioma que ha pedido: se enseña si no hay otra, diciéndolo, y no se descarga sin que lo pida.
pub(crate) fn solo_falla_el_idioma(r: &Resultado, p: &Pedida) -> bool {
    let sin_el = Pedida {
        idioma: None,
        ..p.clone()
    };
    cotejar(r, p).dice(Campo::Idioma) == Some(Dice::No)
        && cotejar(r, &sin_el).impide(&sin_el).is_none()
}

pub(crate) fn es_de_otro_tipo(r: &Resultado, p: &Pedida) -> bool {
    uno(r, p, Campo::Tipo) == Some(Dice::No)
}

/// ¿Se puede descargar para lo que se ha pedido? El único sitio donde se decide.
pub(crate) fn vale(r: &Resultado, p: &Pedida) -> bool {
    cotejar(r, p).impide(p).is_none()
}

/// ¿Cumple todo lo que ha pedido ella, y lo dice?
pub(crate) fn cumple(r: &Resultado, p: &Pedida) -> bool {
    let x = cotejar(r, p);
    x.impide(p).is_none() && !x.casi() && !x.con(Dice::Calla).any(|c| p.firme(c))
}

/// La primera que dice todo lo que se pide de ella, si se pide algo.
pub(crate) fn la_que_cumple<'a>(vistas: &[&'a Resultado], p: &Pedida) -> Option<&'a Resultado> {
    vistas.iter().copied().find(|r| {
        let x = cotejar(r, p);
        !x.0.is_empty() && x.0.iter().all(|(_, d)| *d == Dice::Cumple)
    })
}

/// Decide cuál se enseña, con las mismas marcas que lee el modelo.
pub(crate) fn dictaminar<'a>(
    suyas: impl IntoIterator<Item = &'a Resultado>,
    p: &Pedida,
) -> Dictamen {
    let suyas = suyas.into_iter().filter(|r| dictamen::se_puede_proponer(r));
    let filas = ordenar(suyas, p);
    if let Some(opciones) = son_varias(&filas, p).filter(|_| !p.abierta) {
        return Dictamen::Duda { opciones };
    }
    let mut vistas = std::collections::HashSet::new();
    let mut distintas = filas
        .iter()
        .filter(|(r, _)| vistas.insert(dictamen::como_se_distingue(r)));
    let Some((cual, suyo)) = distintas.next() else {
        return Dictamen::NoEsta { casi: None };
    };
    if let Some(c) = suyo.choca(p) {
        // De otra clase no es ni lo más parecido: «la peli» no es un juego.
        let casi = que(c)
            .filter(|q| *q != Que::Clase)
            .map(|q| (Box::new((*cual).clone()), q));
        return Dictamen::NoEsta { casi };
    }
    // De otro tipo, aunque lo de que sea una película solo lo piense el modelo, o en el español de otro sitio: se enseña, y no se da por buena.
    let casi = suyo.casi().then_some(Que::Idioma);
    if let Some(por) = suyo.impide(p).map(|_| Que::Clase).or(casi) {
        return Dictamen::NoEsta {
            casi: Some((Box::new((*cual).clone()), por)),
        };
    }
    let otras = distintas
        .filter(|(_, x)| p.abierta || x.puesto(p) == suyo.puesto(p))
        .take(if p.abierta { 7 } else { 2 })
        .map(|(r, _)| (*r).clone())
        .collect();
    let cual = Box::new((*cual).clone());
    let calla: Vec<Que> = suyo
        .con(Dice::Calla)
        .filter(|c| p.firme(*c))
        .filter_map(que)
        .collect();
    if calla.is_empty() {
        Dictamen::Es {
            cual,
            otras,
            por: Vec::new(),
        }
    } else {
        Dictamen::Quiza { cual, otras, calla }
    }
}

pub(crate) fn que(c: Campo) -> Option<Que> {
    Some(match c {
        Campo::Tipo => Que::Clase,
        Campo::Temporada => Que::Capitulo,
        Campo::Idioma => Que::Idioma,
        Campo::Formato => Que::Formato,
        Campo::Calidad => Que::Calidad,
        Campo::Ano => Que::Año,
        Campo::Sistema => Que::Sistema,
        Campo::Autor => return None,
    })
}

/// Se llaman igual un libro y una película, y nadie ha dicho cuál. Solo se pregunta si están a la par: si una la tiene muchísima más
/// gente, es esa, y las demás quedan al lado.
fn son_varias(filas: &[(&Resultado, Cotejo)], p: &Pedida) -> Option<Vec<String>> {
    /// Cuántas veces más gente hace falta para no preguntar.
    const DE_CALLE: u64 = 3;
    if clase_de(&p.tipo) != Clase::Other || p.temporada.is_some() || p.autor.is_some() {
        return None;
    }
    let grupo = |c: Category| match c {
        Category::Tv | Category::Anime => Some(t!("la serie")),
        Category::Movies => Some(t!("la película")),
        Category::Libros => Some(t!("el libro")),
        Category::Music => Some(t!("la música")),
        Category::Games => Some(t!("el juego")),
        _ => None,
    };
    let mut hay: Vec<(&str, u64)> = Vec::new();
    for (r, x) in filas {
        let Some(suyo) = grupo(r.hit.category).filter(|_| x.choca(p).is_none()) else {
            continue;
        };
        let gente = r.hit.seeders.unwrap_or(0);
        match hay.iter_mut().find(|(g, _)| *g == suyo) {
            Some((_, n)) => *n = (*n).max(gente),
            None => hay.push((suyo, gente)),
        }
    }
    hay.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    let [(_, primera), (_, segunda), ..] = hay[..] else {
        return None;
    };
    if primera >= DE_CALLE * segunda.max(1) {
        return None;
    }
    let nombre = p.titulo.trim();
    let opciones = hay.iter().filter(|(_, n)| DE_CALLE * (*n).max(1) > primera);
    Some(opciones.map(|(g, _)| format!("{nombre}, {g}")).collect())
}

/// Lo que se le dice al modelo si no vale.
pub(crate) fn por_que_no(c: Campo, r: &Resultado, p: &Pedida) -> String {
    let es = |que: &str, pide: &str| format!("it is not the {que} they asked for ({pide})");
    match c {
        Campo::Temporada => {
            let suya = r
                .ficha
                .capitulo
                .as_deref()
                .unwrap_or("it does not say which");
            format!(
                "it is not season {}: {suya}",
                p.temporada.unwrap_or_default()
            )
        }
        Campo::Idioma => es("language", p.idioma.as_deref().unwrap_or_default()),
        Campo::Formato => es("format", p.formato.as_deref().unwrap_or_default()),
        Campo::Calidad => es("quality", p.calidad.as_deref().unwrap_or_default()),
        Campo::Tipo if p.parecida => {
            "it only looks like what they asked for; ask them which one they mean".to_owned()
        }
        // De lo que nadie ha clasificado no hay otra búsqueda que hacer: es otra copia la que hay que coger.
        Campo::Tipo if r.hit.category == Category::Otros => {
            "that file is not what they want: choose another copy".to_owned()
        }
        Campo::Tipo => format!(
            "it is another kind ({}), and you searched for tipo={}. If that is what they want, search for it again with tipo={}",
            r.hit.category.id(),
            p.tipo,
            como_se_escribe(r.hit.category)
        ),
        Campo::Ano => es("year", &p.ano.unwrap_or_default().to_string()),
        Campo::Autor => es("author", p.autor.as_deref().unwrap_or_default()),
        Campo::Sistema => "it is for another computer, and they have a Mac".to_owned(),
    }
}

/// Lo que no consta de lo que se descarga y ella había pedido, para decirlo en la misma frase.
pub(crate) fn lo_que_no_consta(x: &Cotejo) -> Option<String> {
    let calla: Vec<&str> = [
        (Campo::Formato, t!("en qué formato viene")),
        (Campo::Calidad, t!("qué calidad tiene")),
        (Campo::Idioma, t!("en qué idioma está")),
    ]
    .into_iter()
    .filter(|(c, _)| x.calla(*c))
    .map(|(_, dice)| dice)
    .collect();
    (!calla.is_empty()).then(|| tf!("No dice {}.", formato::enumerar(&calla)))
}

/// Una búsqueda, con los nombres de la herramienta.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Busca {
    pub titulo: String,
    original: Option<String>,
    autor: Option<String>,
    tipo: String,
    #[serde(alias = "año")]
    ano: Option<u16>,
    idioma: Option<String>,
    temporada: Option<u32>,
    formato: Option<String>,
    tema: Temas,
    minutos: Option<u32>,
    ordenador: Option<String>,
}

/// De qué va, dicho de varias maneras: como lo diría un catálogo en el idioma de ella, y en inglés.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
enum Temas {
    Una(String),
    Varias(Vec<String>),
}

impl Default for Temas {
    fn default() -> Self {
        Self::Varias(Vec::new())
    }
}

impl Temas {
    fn todas(self) -> Vec<String> {
        const CABEN: usize = 5;
        let suyas = match self {
            // «cuentos infantiles, cuentos» también son dos.
            Self::Una(t) => t.split(',').map(str::to_owned).collect(),
            Self::Varias(v) => v,
        };
        let suyas = suyas.into_iter().map(|t| t.trim().to_owned());
        suyas.filter(|t| !t.is_empty()).take(CABEN).collect()
    }
}

/// «windows», «linux», «android». De un Mac con Intel basta con que no sea este.
fn sistema_de(ordenador: &str) -> Option<undaload_sources::programa::Sistema> {
    use undaload_sources::programa::Sistema;
    let dice = formato::llano(ordenador);
    [
        ("windows", Sistema::Windows),
        ("linux", Sistema::Linux),
        ("android", Sistema::Android),
    ]
    .into_iter()
    .find(|(nombre, _)| dice.contains(nombre))
    .map(|(_, s)| s)
}

/// ¿Arranca o se abre en este Mac? De un sistema entero manda el procesador. Nada, si no lo dice.
pub(crate) fn para_este_mac(r: &Resultado) -> Option<bool> {
    use undaload_sources::programa::Chip;
    if !crate::aqui::es_programa(r) {
        return None;
    }
    if crate::aqui::programa(r).is_some_and(|p| p.sistema_entero) {
        return match crate::aqui::chip(r)? {
            Chip::Universal => Some(true),
            Chip::Arm => Some(cfg!(target_arch = "aarch64")),
            Chip::Intel => Some(!cfg!(target_arch = "aarch64")),
            Chip::DeAntes => Some(false),
        };
    }
    crate::aqui::va_aqui(r)
}

impl Busca {
    /// Si solo ha dicho el original, ese es el título. Rechazarla le cuesta otra vuelta.
    pub(crate) fn con_su_titulo(mut self) -> Self {
        if self.titulo.trim().is_empty() {
            self.titulo = self.original.take().unwrap_or_default();
        }
        self
    }

    /// No nombra ninguna: quiere ver qué hay de ese género. «El …» tampoco es un título.
    pub(crate) fn sin_titulo(&self) -> bool {
        nombre_llano(&self.titulo).is_empty()
            || self.titulo.contains("...")
            || self.titulo.contains('…')
    }

    /// La ha pensado el modelo para lo que quiere ella: hay que mirar que lo cumpla antes de enseñarla.
    pub(crate) fn es_una_idea(&self) -> bool {
        self.tipo == "documental"
    }

    pub(crate) fn pedida(self) -> Pedida {
        let lleno = |t: Option<String>| t.filter(|t| !t.trim().is_empty());
        let de_oir = self.tipo == "audiolibro";
        let documental = self.tipo == "documental";
        // «volcano» da películas que se llaman así.
        let temas = self.tema.todas().into_iter();
        let temas: Vec<String> = if documental {
            let dice = |t: &str| t.contains("documental") || t.contains("documentar");
            temas
                .map(|t| {
                    if dice(&t) {
                        t
                    } else {
                        format!("{t} documentary")
                    }
                })
                .collect()
        } else {
            temas.collect()
        };
        // «1080p» y «4k» no son un formato de archivo, y el modelo no tiene por qué saberlo.
        let (calidad, formato) = lleno(self.formato)
            .into_iter()
            .partition::<Vec<_>, _>(|f| lineas_de(f).is_some());
        let con_tipo = !matches!(self.tipo.as_str(), "" | "otro");
        let original = lleno(self.original);
        Pedida {
            traducido: original.is_some().then(|| self.titulo.clone()),
            titulo: original.unwrap_or(self.titulo),
            tipo: if de_oir {
                "libro".to_owned()
            } else if documental {
                "pelicula".to_owned()
            } else {
                self.tipo
            },
            para_oir: de_oir,
            documental,
            abierta: true,
            sistema: self.ordenador.as_deref().and_then(sistema_de),
            otro_ordenador: self
                .ordenador
                .as_deref()
                .is_some_and(|o| !o.trim().is_empty()),
            tema: temas.first().cloned(),
            temas,
            como_mucho: self.minutos.filter(|m| *m > 0),
            autor: lleno(self.autor),
            ano: self.ano,
            temporada: self.temporada,
            idioma: lleno(self.idioma),
            formato: formato.into_iter().next(),
            calidad: calidad.into_iter().next(),
            firmes: if con_tipo {
                vec![Campo::Tipo]
            } else {
                Vec::new()
            },
            ..Pedida::default()
        }
    }
}

#[cfg(test)]
mod pruebas {
    use undaload_sources::SourceKind;

    use super::*;
    use crate::escenas::resultado;

    fn fila(t: &str, c: Category, gente: u64) -> Resultado {
        resultado(t, SourceKind::DE_MUESTRA, c, 2, gente)
    }

    fn pide(json: &str, dicho: &str) -> Pedida {
        let mut p: Pedida = serde_json::from_str(json).expect("se lee");
        p.completar(dicho);
        p
    }

    fn elegida(d: &Dictamen) -> Option<&str> {
        match d {
            Dictamen::Es { cual, .. } | Dictamen::Quiza { cual, .. } => Some(&cual.hit.title),
            _ => None,
        }
    }

    #[test]
    fn con_solo_el_original_ya_hay_titulo() {
        let de = |json: &str| {
            let b: Busca = serde_json::from_str(json).expect("se lee");
            b.con_su_titulo()
        };
        let p = de(r#"{"original":"The Ladykillers","tipo":"pelicula"}"#).pedida();
        assert_eq!((p.titulo.as_str(), p.traducido), ("The Ladykillers", None));
        assert!(de(r#"{"tema":"volcanes"}"#).sin_titulo());
        let p =
            de(r#"{"titulo":"El quinteto de la muerte","original":"The Ladykillers"}"#).pedida();
        assert_eq!(p.titulo, "The Ladykillers");
        assert_eq!(p.traducido.as_deref(), Some("El quinteto de la muerte"));
    }

    /// El botón es siempre de la primera que cumple: pedida la segunda temporada, la primera no se ofrece.
    #[test]
    fn la_segunda_temporada_no_puede_ofrecer_la_primera() {
        let una = fila("One Punch Man S01 1080p", Category::Anime, 900);
        let dos = fila("One Punch Man S02 1080p", Category::Anime, 30);
        let p = pide(r#"{"titulo":"One Punch Man"}"#, "la segunda temporada");
        assert_eq!(p.temporada, Some(2));
        assert_eq!(
            elegida(&dictaminar([&una, &dos], &p)),
            Some("One Punch Man S02 1080p")
        );
        assert!(matches!(
            dictaminar([&una], &p),
            Dictamen::NoEsta { casi: Some(_) }
        ));
    }

    #[test]
    fn la_calidad_que_pide_el_modelo_no_es_un_formato_de_archivo() {
        let b: Busca = serde_json::from_str(r#"{"titulo":"x","formato":"1080p"}"#).expect("se lee");
        let p = b.pedida();
        assert_eq!((p.lineas(), p.formato.as_deref()), (Some(1080), None));
    }

    /// Lo que ha escrito ella va en su campo, lo haya puesto el modelo o no; y lo que dice que no quiere, no cuenta.
    #[test]
    fn lo_que_dice_ella_va_en_su_campo() {
        let vacia = r#"{"titulo":"El Muelle"}"#;
        let p = pide(vacia, "la temporada 2 de El Muelle en castellano y en 720p");
        assert_eq!((p.temporada, p.idioma.as_deref()), (Some(2), Some("es")));
        assert_eq!(p.lineas(), Some(720));
        let p = pide(vacia, "en flac no, en mp3");
        assert_eq!(p.formato.as_deref(), Some("mp3"));
        let p = pide(vacia, "ponme El Muelle");
        assert!(p.temporada.is_none() && p.idioma.is_none() && p.formato.is_none());
        // Lo que ya ha puesto él no se cambia.
        let p = pide(
            r#"{"titulo":"El Muelle","temporada":3}"#,
            "la segunda no, la tercera temporada",
        );
        assert_eq!(p.temporada, Some(3));
    }

    /// «Quiero leer Dune», y luego «en español»: es el mismo libro, y no la película.
    #[test]
    fn la_misma_obra_hereda_lo_que_ya_se_sabia() {
        let libro = fila("Dune - Frank Herbert.epub", Category::Libros, 9);
        let antes = pide(
            r#"{"titulo":"Dune","tipo":"libro","autor":"Frank Herbert"}"#,
            "quiero leer dune",
        );
        let mut p = pide(r#"{"titulo":"Dune","idioma":"es"}"#, "en español");
        p.heredar(&antes, &libro);
        let peli = fila("Dune 2021 1080p Castellano", Category::Movies, 900);
        assert!(p.firme(Campo::Tipo));
        assert!(matches!(dictaminar([&peli], &p), Dictamen::NoEsta { .. }));
    }

    /// Lo que pide ella manda; lo que solo piensa el modelo, si no lo cumple ninguna, no quita nada.
    #[test]
    fn lo_que_piensa_el_modelo_ordena_y_no_quita() {
        let brubeck = fila(
            "The Dave Brubeck Quartet - Time Out (1959) [FLAC]",
            Category::Music,
            40,
        );
        let monk = r#"{"titulo":"Time Out","tipo":"musica","autor":"Thelonious Monk"}"#;
        let p = pide(monk, "bájame el disco Time Out");
        assert!(elegida(&dictaminar([&brubeck], &p)).is_some());
        let avisa = ordenar([&brubeck], &p)[0].1.avisos(&p);
        assert_eq!(avisa, ["does not say its author"]);

        let (vieja, nueva) = (
            fila("It (1990) 1080p", Category::Tv, 90),
            fila("It.2017.1080p.BRRip", Category::Movies, 10),
        );
        let p = pide(
            r#"{"titulo":"It","tipo":"pelicula","ano":2017}"#,
            "la del payaso",
        );
        assert_eq!(
            elegida(&dictaminar([&vieja, &nueva], &p)),
            Some("It.2017.1080p.BRRip")
        );
    }

    #[test]
    fn si_dice_que_es_una_peli_no_vale_un_juego_ni_un_libro() {
        let juego = fila("Barco Roto PC Farero Repack", Category::Games, 90);
        let p = pide(
            r#"{"titulo":"Barco Roto","tipo":"pelicula"}"#,
            "la peli del barco roto",
        );
        assert!(matches!(
            dictaminar([&juego], &p),
            Dictamen::NoEsta { casi: None }
        ));
        // Sin haberlo dicho ella, se enseña: el modelo se puede equivocar. Pero no se da por buena.
        let p = pide(r#"{"titulo":"Barco Roto","tipo":"pelicula"}"#, "barco roto");
        assert!(matches!(
            dictaminar([&juego], &p),
            Dictamen::NoEsta { casi: Some(_) }
        ));
        assert!(!cumple(&juego, &p));
    }

    /// «Busca el GIMP», en un Mac, es el de Mac; el instalador de Windows solo si lo pide. Un sistema entero es para cualquiera.
    #[test]
    fn un_programa_es_el_de_este_ordenador() {
        let win = fila("gimp-3.0.4-setup.exe", Category::Programas, 90);
        let mac = fila("gimp-3.0.4-arm64.dmg", Category::Programas, 5);
        let p = pide(r#"{"titulo":"GIMP","tipo":"programa"}"#, "busca el gimp");
        assert_eq!(
            elegida(&dictaminar([&win, &mac], &p)),
            Some("gimp-3.0.4-arm64.dmg")
        );
        assert_eq!(cotejar(&win, &p).choca(&p), Some(Campo::Sistema));
        let p = pide(r#"{"titulo":"GIMP"}"#, "busca el gimp para windows");
        assert_eq!(cotejar(&win, &p).choca(&p), None);
        let entero = fila("ubuntu-26.10-desktop-amd64.iso", Category::Programas, 90);
        let p = pide(
            r#"{"titulo":"Ubuntu","tipo":"programa"}"#,
            "descarga ubuntu",
        );
        assert_eq!(cotejar(&entero, &p).choca(&p), None);
    }

    /// Lo de otro tipo no se descarga, lo haya dicho ella o lo piense el modelo: ni un pódcast que habla del disco, ni una utilidad del Mac
    /// que se llama como un juego.
    #[test]
    fn lo_que_es_de_otro_tipo_no_se_descarga() {
        let disco = r#"{"titulo":"Radio Music Society","tipo":"musica"}"#;
        let p = pide(disco, "el primero, bájamelo");
        let habla = fila(
            "Podcast 42: Music Radio Society - Esperanza Spalding",
            Category::Music,
            9,
        );
        let suyo = fila(
            "Esperanza Spalding - Radio Music Society [FLAC]",
            Category::Music,
            9,
        );
        assert!(!vale(&habla, &p) && vale(&suyo, &p));
        let del_mac = |cuenta: &str| {
            let mut r = fila("Turbo", Category::Programas, 0);
            let casks = SourceKind::HomebrewCasks;
            r.proyecto = Some(crate::escenas::del_catalogo(
                casks, "turbo", "Turbo", cuenta,
            ));
            r
        };
        let p = pide(r#"{"titulo":"Turbo","tipo":"juego"}"#, "descárgalo");
        assert!(!vale(
            &del_mac("Enable and disable the Intel CPU Turbo Boost feature"),
            &p
        ));
        assert!(vale(&del_mac("Kart racing game"), &p));
        // Sin clasificar puede ser una película; un juego, no.
        let p = pide(r#"{"titulo":"Barco Roto","tipo":"pelicula"}"#, "bájala");
        assert!(vale(&fila("Barco Roto", Category::Otros, 9), &p));
        assert!(!vale(&fila("Barco Roto", Category::Games, 9), &p));
    }

    /// «Motomami», «en mp3», «bájalo»: la copia en FLAC que ya se veía no vale.
    #[test]
    fn lo_ultimo_que_se_pidio_de_ella_sigue_valiendo() {
        let flac = fila(
            "Rosalia - MOTOMAMI (2022) [24 Bit FLAC]",
            Category::Music,
            9,
        );
        let en_mp3 = pide(r#"{"titulo":"Motomami","formato":"mp3"}"#, "en mp3");
        let mut p = pide(r#"{"titulo":"Motomami"}"#, "bájalo");
        assert!(cotejar(&flac, &p).choca(&p).is_none());
        p.seguir_pidiendo(&en_mp3);
        assert_eq!(cotejar(&flac, &p).choca(&p), Some(Campo::Formato));
    }

    /// «Duna» es como se llama «Dune» en español: el libro que se titula así está en español.
    #[test]
    fn un_libro_con_su_titulo_traducido_esta_en_ese_idioma() {
        let libro = fila("Duna (COMPLETO) - Frank Herbert [PDF]", Category::Libros, 9);
        let mut p = pide(r#"{"titulo":"Duna"}"#, "en español");
        assert_eq!(cotejar(&libro, &p).dice(Campo::Idioma), Some(Dice::Calla));
        p.en_su_idioma = true;
        assert_eq!(cotejar(&libro, &p).dice(Campo::Idioma), Some(Dice::Cumple));
        let peli = fila("Duna 2021 1080p", Category::Movies, 9);
        assert_eq!(cotejar(&peli, &p).dice(Campo::Idioma), Some(Dice::Calla));
    }

    /// Una imagen de un DVD sin clasificar se colaba por no mirarle el idioma. Y si aún no ha llegado la del año que se espera, se espera.
    #[test]
    fn lo_que_nadie_ha_clasificado_tambien_se_mira() {
        let suelta = fila(
            "牠 第一章It Chapter One[台版DVD][D5].ISO",
            Category::Otros,
            9,
        );
        let p = pide(r#"{"titulo":"It Chapter One"}"#, "bájala en español");
        assert_eq!(cotejar(&suelta, &p).dice(Campo::Idioma), Some(Dice::Calla));
        let vieja = fila("IT (1990) [1080p] MeloneBox", Category::Tv, 9);
        let nueva = fila("It.2017.1080p.BRRip", Category::Movies, 9);
        let p = pide(r#"{"titulo":"It","ano":2017}"#, "la del payaso");
        assert!(puede_llegar_otra(&[&vieja], &p));
        assert!(!puede_llegar_otra(&[&vieja, &nueva], &p));
    }

    /// Con copias de tamaños muy distintos y sin pedir calidad, una razonable; pidiéndola, la que sea.
    #[test]
    fn sin_pedir_calidad_no_se_elige_la_mas_grande() {
        let con = |t: &str, gigas: u64| {
            let mut r = fila(t, Category::Movies, 50);
            r.hit.size = Some(gigas * 1_000_000_000);
            r
        };
        let filas = [
            con("It 2017 2160p REMUX", 60),
            con("It 2017 1080p", 6),
            con("It 2017 1080p x265", 4),
        ];
        let p = pide(r#"{"titulo":"It"}"#, "bájala");
        assert_eq!(ordenar(&filas, &p)[0].0.hit.title, "It 2017 1080p");
        let p = pide(r#"{"titulo":"It"}"#, "bájala en 2160p");
        assert_eq!(ordenar(&filas, &p)[0].0.hit.title, "It 2017 2160p REMUX");
    }

    /// «Descarga Ubuntu» es una, y la normal; más, solo si las nombra, dice cuántas o las quiere todas.
    #[test]
    fn una_cosa_es_una() {
        for (dicho, cuantas) in [
            ("descarga ubuntu", Cuantas::Una),
            ("download ubuntu", Cuantas::Una),
            ("下载ubuntu", Cuantas::Una),
            ("descárgala", Cuantas::Una),
            ("vale, bájalo", Cuantas::Una),
            ("descarga los dos", Cuantas::Estas(2)),
            ("las tres primeras", Cuantas::Estas(3)),
            ("descárgalas", Cuantas::Todas),
            ("descárgalos todos", Cuantas::Todas),
            ("download them", Cuantas::Todas),
            ("descarga la discografía de Queen", Cuantas::Todas),
        ] {
            assert_eq!(cuantas_pide(dicho), cuantas, "{dicho}");
        }
        // Un número dentro de un nombre no dice cuántas quiere.
        for nombre in [
            "descarga Los cuatro fantásticos",
            "bájame Los tres mosqueteros",
            "Las dos torres",
            "can you find me The Four Seasons?",
            "download The Three Musketeers",
            "The Two Towers",
        ] {
            assert_eq!(cuantas_pide(nombre), Cuantas::Una, "{nombre}");
        }
        for (dicho, n) in [
            ("los dos", 2),
            ("las tres primeras", 3),
            ("descarga las dos en español", 2),
            ("los otros dos, porfa", 2),
            ("the two books", 2),
            ("the first two please", 2),
            ("esas cuatro de arriba", 4),
            ("los dos. Busca también Nosferatu", 2),
        ] {
            assert_eq!(cuantas_pide(dicho), Cuantas::Estas(n), "{dicho}");
        }
        let ubuntu = pide(
            r#"{"titulo":"Ubuntu","tipo":"programa"}"#,
            "descarga ubuntu",
        );
        let ocho: Vec<(u32, &Pedida)> = (0..8).map(|n| (n, &ubuntu)).collect();
        assert_eq!(las_que_pide("descarga ubuntu", ocho.clone()), [0]);
        assert_eq!(las_que_pide("descárgalas todas", ocho).len(), 8);
        let (vlc, keka) = (
            pide(r#"{"titulo":"VLC"}"#, "baja el vlc y el keka"),
            pide(r#"{"titulo":"Keka"}"#, "baja el vlc y el keka"),
        );
        let dos = vec![(1, &vlc), (2, &keka), (3, &keka)];
        assert_eq!(las_que_pide("baja el vlc y el keka", dos), [1, 2]);
    }

    #[test]
    fn de_varias_versiones_la_normal_de_este_mac() {
        let filas: Vec<Resultado> = [
            "ubuntu-24.04.5-live-server-arm64.iso",
            "ubuntu-mate-26.10-desktop-arm64.iso",
            "ubuntu-26.04.1-desktop-amd64.iso",
            "ubuntu-26.04-desktop-arm64.iso",
            "ubuntu-26.10-desktop-arm64.iso",
            "ubuntu-unity-26.10-desktop-amd64.iso",
        ]
        .into_iter()
        .map(|t| fila(t, Category::Programas, 50))
        .collect();
        let suyas: Vec<&Resultado> = filas.iter().collect();
        let normal = |dicho| la_normal(&suyas, dicho).map(|r| r.hit.title.as_str());
        if cfg!(target_arch = "aarch64") {
            assert_eq!(
                normal("descarga ubuntu"),
                Some("ubuntu-26.10-desktop-arm64.iso")
            );
            assert_eq!(
                normal("descarga ubuntu server"),
                Some("ubuntu-24.04.5-live-server-arm64.iso")
            );
        }
    }

    /// Un libro que solo hay en inglés, pedido en español: se enseña diciéndolo, y no se descarga sin más.
    #[test]
    fn en_otro_idioma_se_ensena_y_no_se_descarga() {
        let mut ingles = fila("Sailing Ships - John Smith.epub", Category::Libros, 9);
        ingles.hit.idioma = undaload_sources::idioma::Idioma::Ingles;
        let p = pide(
            r#"{"titulo":"Sailing Ships","tipo":"libro","idioma":"es"}"#,
            "en español",
        );
        assert!(!vale(&ingles, &p) && solo_falla_el_idioma(&ingles, &p));
        let p = pide(
            r#"{"titulo":"Sailing Ships","tipo":"juego","idioma":"es"}"#,
            "bájalo",
        );
        assert!(!solo_falla_el_idioma(&ingles, &p));
    }

    /// «En español», con la app en español, es el de España. Si solo hay latino, no se da por bueno: se dice antes. Quien pide latino lo tiene.
    #[test]
    fn el_espanol_a_secas_es_el_de_espana() {
        let latino = fila("It 2017 1080p Latino", Category::Movies, 900);
        let suyo = fila("It 2017 1080p Castellano", Category::Movies, 3);
        let p = pide(r#"{"titulo":"It"}"#, "bájala en español");
        assert_eq!(
            elegida(&dictaminar([&latino, &suyo], &p)),
            Some("It 2017 1080p Castellano")
        );
        assert!(cotejar(&latino, &p).casi() && !cumple(&latino, &p));
        assert!(matches!(
            dictaminar([&latino], &p),
            Dictamen::NoEsta { casi: Some(_) }
        ));
        let p = pide(r#"{"titulo":"It","idioma":"es"}"#, "bájala en latino");
        assert!(cumple(&latino, &p));
    }

    #[test]
    fn del_idioma_se_sabe_si_no_o_no_lo_dice() {
        let p = pide(r#"{"titulo":"It"}"#, "bájala en español");
        for (titulo, dice) in [
            ("It 2017 1080p Castellano", Dice::Cumple),
            ("It 2017 1080p BRRip", Dice::Calla),
            ("It 2017 1080p FRENCH", Dice::No),
        ] {
            let r = fila(titulo, Category::Movies, 9);
            assert_eq!(cotejar(&r, &p).dice(Campo::Idioma), Some(dice), "{titulo}");
        }
    }

    /// «One punch man» a secas: la serie, y lo demás al lado. Con dos a la par, se pregunta.
    #[test]
    fn solo_se_pregunta_si_estan_a_la_par() {
        let serie = fila("One Punch Man S01 1080p", Category::Anime, 900);
        let tomo = fila("One Punch Man v01", Category::Libros, 40);
        let p = pide(r#"{"titulo":"One Punch Man"}"#, "one punch man");
        assert!(elegida(&dictaminar([&tomo, &serie], &p)).is_some());
        let peli = fila("Frankenstein 1931 1080p", Category::Movies, 50);
        let libro = fila("Frankenstein - Mary Shelley.epub", Category::Libros, 40);
        let p = pide(r#"{"titulo":"Frankenstein"}"#, "frankenstein");
        assert!(matches!(
            dictaminar([&peli, &libro], &p),
            Dictamen::Duda { .. }
        ));
    }

    /// Con su nombre salen otras: a la de otro año o a la que solo se le parece no se le ponen el año, lo que dura ni quién la dirige.
    #[test]
    fn la_ficha_no_presta_sus_datos_a_otra() {
        use undaload_sources::fichas::detalle::Detalle;
        let ficha = Detalle {
            nombre: "Volcano".to_owned(),
            año: Some(1997),
            minutos: Some(104),
            ..Detalle::default()
        };
        let p = Pedida {
            titulo: "Volcano".to_owned(),
            tipo: "pelicula".to_owned(),
            ficha: Some(std::sync::Arc::new(ficha)),
            ..Pedida::default()
        };
        let es = |t: &str| {
            let mut r = fila(t, Category::Movies, 9);
            r.ficha.año = t.split(['(', ')']).nth(1).and_then(|a| a.parse().ok());
            crate::unico::tarjeta::es_la_de_su_ficha(&r, &p)
        };
        assert!(es("Volcano (1997) 1080p"));
        assert!(!es("Volcano (2011) 720p"));
        assert!(!es("Volcano Fire on the Mountain (1997)"));
    }
}
