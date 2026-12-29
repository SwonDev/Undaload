//! La obra entera: todo lo que han dado las fuentes de una cosa, ordenado por lo que es. Una serie, por
//! temporadas; un grupo, por discos; una autora, por libros; y lo demás, cada cosa en su sitio.
//!
//! El orden lo ponen estas reglas, no el modelo: aquí no se inventa ninguna temporada ni ningún título. Lo
//! que no se sabe se calla, y lo que solo menciona la obra va aparte.

mod autoria;
mod filas;
mod nombres;
mod temporada;

use std::collections::{BTreeMap, BTreeSet, HashMap};

pub use filas::{Fila, Parte, TROZOS, maquina, nombre_de_disco, solo_version};
pub use nombres::{Nombres, Relacion};
pub use temporada::{Alcance, Episodio, Hay, Pieza, Plan, Temporada, sirve_en};

use serde::{Deserialize, Serialize};

use crate::category::Category;
use crate::fichas::{self, Ficha, Tipo};
use crate::idioma::{Idioma, Lengua, Voces};
use crate::piezas;
use crate::programa::Programa;
use crate::publicacion::{self, Especie, Numero};

/// Lo que se lee del título de una copia para colocarla. Cuesta y siempre da lo mismo: se hace una vez.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lectura {
    /// Qué parte de una serie es.
    pub numero: Option<Numero>,
    /// En qué idioma se puede asegurar que está.
    pub lengua: Lengua,
    /// Qué es, si no es la obra tal cual.
    pub especie: Option<Especie>,
    /// Las palabras del nombre.
    pub nombre: Vec<String>,
    /// Otras partes del título que pueden llevar el nombre.
    pub trozos: Vec<Vec<String>>,
    /// Año que dice.
    pub año: Option<u16>,
    /// Es una parte de su temporada.
    pub parte: Option<u32>,
    /// Dice que lleva todas las temporadas.
    pub serie_entera: bool,
    /// Se publica como un vídeo: dice sus líneas, su origen o acaba en su extensión.
    pub de_video: bool,
    /// Dice algo que solo se dice de una copia: la calidad, el idioma, el año entre paréntesis, la extensión.
    pub marcada: bool,
    /// Números de tres o cuatro cifras sin nada que los explique: en España, «306» es el 6 de la tercera.
    pub sueltos: Vec<u32>,
}

/// Lee un título. `declarado` es el idioma que dice la fuente.
#[must_use]
pub fn leer(titulo: &str, categoria: Category, declarado: Idioma) -> Lectura {
    let titulo = piezas::sin_sitio(titulo);
    // «Qwen/Qwen3-8B»: quien publica un modelo no es parte de su nombre.
    let titulo = match titulo.rsplit_once('/') {
        Some((_, nombre)) if categoria == Category::Modelos => nombre,
        _ => crate::obra::sin_numero_de_lista(titulo),
    };
    let p = publicacion::leer(titulo, categoria == Category::Anime);
    // «sitio / 1907 / Obra» es una lista, y ese número, el de la lista. «1920» suelto es lo que mide la imagen.
    let año = p
        .año
        .filter(|a| dice_el_año(titulo, *a) || titulo.split(" / ").count() < 3 && *a != 1920);
    let lengua = Voces::leer(titulo, declarado).lengua();
    let de_video = filas::es_video(titulo);
    // «Qwen3 8B» o «Blender 2.8» no son episodios de nada.
    let con_numero = de_video
        || !matches!(
            categoria,
            Category::Modelos | Category::Programas | Category::Games | Category::Music
        );
    let sin_espacios = !titulo.trim().contains(' ');
    let entre_parentesis = |a: u16| sin_espacios || dice_el_año(titulo, a);
    Lectura {
        numero: p.numero.filter(|_| con_numero),
        lengua,
        de_video,
        marcada: de_video
            || p.lineas.is_some()
            || p.origen.is_some()
            || año.is_some_and(entre_parentesis)
            || filas::con_extension(titulo)
            // La fuente lo declara de todo lo suyo; el título, solo de una copia.
            || Voces::leer(titulo, Idioma::NoDice).lengua() != Lengua::NoDice,
        sueltos: filas::numeros_sueltos(titulo),
        especie: publicacion::especie(titulo),
        nombre: p.nombre,
        trozos: nombres::trozos(titulo),
        año,
        parte: publicacion::dice_parte(titulo),
        serie_entera: publicacion::dice_serie_entera(titulo)
            || p.numero.is_none() && año.is_none() && publicacion::dice_completa_sin_mas(titulo),
    }
}

/// ¿Dice ese año entre paréntesis?
fn dice_el_año(titulo: &str, año: u16) -> bool {
    titulo.contains(&format!("({año}")) || titulo.contains(&format!("[{año}"))
}

/// Una copia, con lo justo para colocarla.
#[derive(Clone, Copy, Debug)]
pub struct Copia<'a> {
    /// Su título, sin tocar.
    pub titulo: &'a str,
    /// Cómo se enseña: sin etiquetas.
    pub visible: &'a str,
    /// Lo leído de él.
    pub lectura: &'a Lectura,
    /// De qué dice ser.
    pub categoria: Category,
    /// Bytes.
    pub bytes: Option<u64>,
    /// Quienes la comparten; nada si no se comparte o no se sabe.
    pub quienes: Option<u64>,
    /// Día en que se publicó, «2026-03-14».
    pub publicada: Option<&'a str>,
    /// Qué programa o qué juego es, si puede serlo.
    pub programa: Option<&'a Programa>,
    /// Se puede bajar.
    pub se_puede: bool,
    /// Quién lo hizo, si lo dice la fuente.
    pub autor: Option<&'a str>,
    /// Está publicada en una plataforma de vídeo o audio.
    pub plataforma: bool,
    /// La publican sus autores: el proyecto, no una copia.
    pub oficial: bool,
    /// Funciona o cabe en este Mac; nada si no viene al caso.
    pub aqui: Option<bool>,
    /// Cuánto conviene frente a otra igual: más es mejor.
    pub nota: u32,
}

/// Qué se ha pedido.
#[derive(Clone, Copy, Debug)]
pub struct Pedido<'a> {
    /// Lo escrito, sin el idioma, el año ni el formato.
    pub consulta: &'a str,
    /// El año que se ha escrito.
    pub año: Option<u16>,
    /// Los demás nombres que se le conocen.
    pub nombres: &'a [String],
    /// Lo que dicen de ella los datos públicos.
    pub ficha: Option<&'a Ficha>,
    /// La categoría elegida.
    pub categoria: Option<Category>,
    /// Hoy, «2026-12-23».
    pub hoy: &'a str,
    /// Ya han contestado todas: lo que falta, falta.
    pub acabada: bool,
}

/// Qué clase de cosa es la obra: decide qué va delante.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Familia {
    /// Serie, anime o programa de televisión.
    Serie,
    /// Una película o una saga.
    Cine,
    /// Quien hace música.
    Artista,
    /// Quien escribe.
    Autoria,
    /// Un libro o un cómic.
    Libro,
    /// Un juego.
    Juego,
    /// Un programa.
    Programa,
    /// Un modelo de IA.
    Modelo,
    /// Nada de lo anterior: grupos por tipo.
    Varios,
}

/// De qué es un bloque.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Clase {
    /// Una temporada.
    Temporada(u32),
    /// De la serie, sin decir de qué temporada.
    SinTemporada,
    /// OVA y especiales.
    Especiales,
    /// Películas.
    Peliculas,
    /// Una canción o una pieza suelta.
    Canciones,
    /// Discos de estudio.
    Discos,
    /// Conciertos.
    Directos,
    /// Recopilatorios y discografías.
    Recopilatorios,
    /// El juego.
    Juego,
    /// Ampliaciones.
    Ampliaciones,
    /// Para otras máquinas.
    OtrasMaquinas,
    /// Parches y trucos.
    Parches,
    /// Programas.
    Programas,
    /// Modelos de IA.
    Modelos,
    /// Libros.
    Libros,
    /// Cómic y manga.
    Comics,
    /// Audiolibros.
    Audiolibros,
    /// Su música.
    BandaSonora,
    /// Otras series que salen de ella: «Naruto Shippuden», «Dune: Prophecy».
    Derivadas,
    /// Cursos y guías de un programa.
    Aprender,
    /// Lo que se llama parecido y no consta que sea suyo.
    Parecidas,
    /// Lo demás.
    Otros,
}

impl Clase {
    /// Cómo se titula.
    #[must_use]
    pub fn titulo(self) -> String {
        match self {
            Self::Temporada(0) => t!("Especiales de la serie").to_owned(),
            Self::Temporada(n) => tf!("Temporada {n}"),
            Self::SinTemporada => t!("Sin decir la temporada").to_owned(),
            Self::Especiales => t!("OVA y especiales").to_owned(),
            Self::Peliculas => t!("Películas").to_owned(),
            Self::Canciones => t!("Canciones").to_owned(),
            Self::Discos => t!("Discos").to_owned(),
            Self::Directos => t!("Directos").to_owned(),
            Self::Recopilatorios => t!("Recopilatorios").to_owned(),
            Self::Juego => t!("Juego").to_owned(),
            Self::Ampliaciones => t!("Ampliaciones").to_owned(),
            Self::OtrasMaquinas => t!("Para otras máquinas").to_owned(),
            Self::Parches => t!("Parches y añadidos").to_owned(),
            Self::Programas => t!("Programas").to_owned(),
            Self::Modelos => t!("Modelos de IA").to_owned(),
            Self::Libros => t!("Libros").to_owned(),
            Self::Comics => t!("Cómic y manga").to_owned(),
            Self::Audiolibros => t!("Audiolibros").to_owned(),
            Self::BandaSonora => t!("Banda sonora").to_owned(),
            Self::Derivadas => t!("Otras series suyas").to_owned(),
            Self::Aprender => t!("Cursos y guías").to_owned(),
            Self::Parecidas => t!("Se llaman parecido").to_owned(),
            Self::Otros => t!("Lo demás").to_owned(),
        }
    }

    /// La categoría de su portada y de su icono.
    #[must_use]
    pub fn categoria(self) -> Category {
        match self {
            Self::Temporada(_) | Self::SinTemporada | Self::Especiales | Self::Derivadas => {
                Category::Tv
            }
            Self::Peliculas | Self::Parecidas => Category::Movies,
            Self::Canciones
            | Self::Discos
            | Self::Directos
            | Self::Recopilatorios
            | Self::BandaSonora => Category::Music,
            Self::Juego | Self::Ampliaciones | Self::OtrasMaquinas | Self::Parches => {
                Category::Games
            }
            Self::Programas => Category::Programas,
            Self::Modelos => Category::Modelos,
            Self::Libros | Self::Comics | Self::Audiolibros | Self::Aprender => Category::Libros,
            Self::Otros => Category::Otros,
        }
    }
}

/// Un bloque de la respuesta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bloque {
    /// De qué es.
    pub clase: Clase,
    /// De una serie de libros, cuál; en lo demás, nada.
    pub de: Option<String>,
    /// Lo que lleva.
    pub cuerpo: Cuerpo,
}

/// Lo que lleva un bloque.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cuerpo {
    /// Una temporada.
    Temporada(Temporada),
    /// Una fila por obra.
    Filas(Vec<Fila>),
}

impl Bloque {
    /// Con qué se le reconoce aunque lleguen más.
    #[must_use]
    pub fn clave(&self) -> String {
        match &self.de {
            Some(de) => format!(
                "{:?}-{}",
                self.clase,
                publicacion::nombre_llano(de).join("-")
            ),
            None => format!("{:?}", self.clase),
        }
    }

    /// Cómo se titula.
    #[must_use]
    pub fn titulo(&self) -> String {
        self.de.clone().unwrap_or_else(|| self.clase.titulo())
    }

    /// Cuántas copias reúne.
    #[must_use]
    pub fn copias(&self) -> usize {
        match &self.cuerpo {
            Cuerpo::Temporada(t) => t.piezas.len(),
            Cuerpo::Filas(f) => f.iter().map(|f| f.copias.len()).sum(),
        }
    }
}

/// La obra y todo lo que hay de ella.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entera {
    /// Cómo se llama.
    pub titulo: String,
    /// Los demás nombres con los que se la conoce.
    pub nombres: Vec<String>,
    /// Qué es, en una frase: «serie de anime · desde 2015».
    pub que_es: String,
    /// De qué va, si es una serie y su ficha lo dice: «Drama», «Ciencia ficción».
    pub generos: Vec<String>,
    /// Qué nota le dan, en décimas, si es una serie.
    pub nota: Option<u8>,
    /// Lo que dura un episodio, si es una serie.
    pub minutos: Option<u32>,
    /// Qué clase de cosa es.
    pub familia: Familia,
    /// Lo que hay, en su orden.
    pub bloques: Vec<Bloque>,
    /// Lo que solo la menciona, lo que habla de ella y lo publicado en plataformas.
    pub menciones: Vec<usize>,
    /// Otras obras que se llaman igual: «película de 1996».
    pub otras: Vec<String>,
    /// Lo que es a la vez, lo más conocido delante: «Les Misérables» es una novela, varias películas y una serie, y no se
    /// sabe cuál se quiere. Vacío si está claro.
    pub iguales: Vec<Familia>,
}

/// Ordena las copias. Las que no tienen nada que ver con la obra no salen en ningún sitio: siguen en la lista.
#[must_use]
pub fn ordenar(copias: &[Copia<'_>], pedido: &Pedido<'_>) -> Entera {
    let deducido = nombre_mas_visto(copias, pedido);
    let conocidos: Vec<&str> = pedido
        .ficha
        .iter()
        .flat_map(|f| {
            std::iter::once(f.nombre.as_str()).chain(f.nombres.iter().map(String::as_str))
        })
        .chain(pedido.nombres.iter().map(String::as_str))
        .chain(deducido.as_deref())
        .chain([pedido.consulta])
        .collect();
    // «Sanderson Brandon - El héroe de las eras»: en los libros el apellido va muchas veces delante.
    let al_reves = pedido
        .ficha
        .and_then(|f| f.quien.as_ref())
        .filter(|q| q.tipo == Tipo::Autoria)
        .and_then(|q| q.nombre.rsplit_once(' '))
        .map(|(nombre, apellido)| format!("{apellido} {nombre}"));
    // «Kevin MacLeod Canon in D» es una pieza y quien la toca: se llama solo como la segunda.
    let firmada = autoria::separar(copias, pedido);
    let suyos = Nombres::nuevos(
        conocidos
            .iter()
            .copied()
            .chain(al_reves.as_deref())
            .chain(firmada.as_ref().map(|f| f.titulo.as_str())),
    );
    let ficha = pedido
        .ficha
        .map(|f| filas::con_lo_que_dicen(f, copias, &suyos));
    let pedido = &Pedido {
        ficha: ficha.as_ref(),
        ..*pedido
    };
    let relaciones: Vec<Relacion> = copias
        .iter()
        .map(|c| {
            // «Yennefer (Witcher 3).rar» no es el juego: el otro nombre entre paréntesis es cosa de vídeos y libros.
            let de_libros = pedido.categoria == Some(Category::Libros)
                || pedido.ficha.is_some_and(|f| f.quien.is_some());
            let sin_trozos = match c.categoria {
                Category::Games | Category::Programas | Category::Modelos | Category::Otros => {
                    !c.lectura.de_video
                }
                Category::Libros => !de_libros,
                _ => false,
            };
            let trozos: &[Vec<String>] = if sin_trozos { &[] } else { &c.lectura.trozos };
            let relacion = suyos.relacion(&c.lectura.nombre, trozos);
            let relacion = match &firmada {
                Some(f) => f.relacion(c, relacion),
                None => relacion,
            };
            filas::sin_lo_de_la_copia(c, relacion, pedido.ficha)
        })
        .collect();
    let familia = familia(copias, &relaciones, pedido);
    // Lo que no va marcado como una copia y sigue con otras palabras habla de la obra: «Opening de…», «Lo mejor de…».
    let de_ver = |c: &Copia<'_>| {
        matches!(
            c.categoria,
            Category::Movies | Category::Tv | Category::Anime | Category::Otros
        )
    };
    // Con una obra suya pedida por su nombre, lo demás que firma no es lo que se busca.
    let de_persona = matches!(familia, Familia::Artista | Familia::Autoria) && firmada.is_none();
    // De quien hace cine, cada copia es una de sus películas.
    let de_cine = pedido.ficha.is_some_and(Ficha::de_cine);

    let mut menciones = Vec::new();
    let mut por_clase: BTreeMap<Clase, Vec<usize>> = BTreeMap::new();
    let mut temporadas: BTreeMap<u32, Temporada> = BTreeMap::new();
    let serie = pedido.ficha.and_then(|f| f.serie.as_ref());
    if let Some(serie) = serie {
        for t in &serie.temporadas {
            temporadas.insert(t.numero, de_ficha(t, pedido.hoy, serie.sigue));
        }
    }
    for (i, (copia, relacion)) in copias.iter().zip(&relaciones).enumerate() {
        if de_cine {
            match filas::de_quien_hace_cine(copia, relacion, pedido.ficha) {
                Some(true) => por_clase.entry(Clase::Peliculas).or_default().push(i),
                Some(false) => menciones.push(i),
                None => {}
            }
            continue;
        }
        let quien = pedido.ficha.and_then(|f| f.quien.as_ref());
        let firma = |c: &Copia<'_>| {
            let (Some(quien), Some(autor)) = (quien, c.autor) else {
                return false;
            };
            autoria::firma(autor, &quien.nombre)
        };
        // «Tardes americanas», de José Joaquín Granados, no es de Enrique: ni un libro que firma otro, ni lo que nombra a otro
        // que se apellida igual.
        let de_otro = de_persona
            && !firma(copia)
            && quien.is_some_and(|q| {
                let dice = publicacion::nombre_llano(copia.titulo);
                let suyas = publicacion::nombre_llano(&q.nombre);
                let lo_nombra = suyas.iter().all(|p| dice.contains(p));
                let lo_firma_otro = copia.categoria == Category::Libros
                    && copia.autor.is_some_and(|a| !a.is_empty());
                !lo_nombra && lo_firma_otro || autoria::nombra_a_otro(copia.titulo, &q.nombre)
            });
        let suya = match relacion {
            Relacion::Ninguna if de_persona && firma(copia) => true,
            Relacion::Es | Relacion::Deriva(_) | Relacion::Menciona if de_otro => false,
            Relacion::Es | Relacion::Deriva(_) => true,
            // «Evershore, de Brandon Sanderson»: en un libro o un disco el nombre va donde quiere.
            Relacion::Menciona => {
                de_persona && matches!(copia.categoria, Category::Libros | Category::Music)
                    // «Udemy - Learn Blender in 3.5 Hours»: quien da el curso va delante.
                    || familia == Familia::Programa && filas::ensena(copia)
                    || copia.categoria == Category::Libros
                        && matches!(familia, Familia::Serie | Familia::Cine | Familia::Libro)
                        && filas::firmado(copia.titulo, &suyos)
            }
            // «Oathbringer», a secas, en la ficha de una biblioteca: consta que es suyo.
            Relacion::Ninguna if de_persona && filas::es_de_sus_obras(copia, pedido.ficha) => true,
            Relacion::Ninguna => continue,
        };
        // Un vídeo de una plataforma puede titularse como quiera quien lo sube: no es la obra.
        let suelta = matches!(relacion, Relacion::Deriva(_))
            && de_ver(copia)
            && !copia.lectura.marcada
            && copia.lectura.numero.is_none()
            && !matches!(
                familia,
                Familia::Autoria | Familia::Juego | Familia::Programa
            )
            && !matches!(
                copia.lectura.especie,
                Some(Especie::Especial | Especie::Pelicula)
            )
            && !filas::es_de_las_publicas(copia, relacion, pedido.ficha);
        // Un pódcast archivado como música no es su banda sonora.
        let charla = copia.categoria == Category::Music
            && !de_persona
            && !(firmada.is_some() && *relacion == Relacion::Es)
            && copia.lectura.especie.is_none()
            && !filas::es_audio(copia.titulo);
        // «Dune-Router-Qwen»: un modelo con su nombre no es suyo. Ni un título largo que empieza igual, su libro.
        let casual = copia.categoria == Category::Modelos && familia != Familia::Modelo
            || copia.categoria == Category::Libros
                && !de_persona
                && matches!(relacion, Relacion::Deriva(r) if r.len() > 6);
        if !suya
            || suelta
            || charla
            || casual
            || copia.plataforma
            // «Animals (2018 Remix) [FLAC]» es el disco, no un vídeo que habla de él.
            || copia.lectura.especie == Some(Especie::Acerca)
                && !(familia == Familia::Artista && filas::es_audio(copia.titulo))
        {
            menciones.push(i);
            continue;
        }
        let resto = match relacion {
            Relacion::Deriva(resto) => resto.as_slice(),
            _ => &[],
        };
        if let Some(donde) = en_que_temporadas(copia, resto, serie, familia) {
            let cuantas = u32::try_from(donde.len()).unwrap_or(u32::MAX);
            for (numero, alcance) in donde {
                temporadas
                    .entry(numero)
                    .or_insert_with(|| Temporada {
                        numero,
                        ..Temporada::default()
                    })
                    .piezas
                    .push(Pieza {
                        copia: i,
                        alcance,
                        lengua: copia.lectura.lengua,
                        temporadas: cuantas,
                        bytes: copia.bytes,
                        quienes: copia.quienes,
                        nota: copia.nota,
                        se_puede: copia.se_puede,
                        publicada: copia.publicada.map(str::to_owned),
                    });
            }
            continue;
        }
        por_clase
            .entry(clase_de(
                copia,
                relacion,
                familia,
                pedido.ficha,
                firmada.is_some(),
            ))
            .or_default()
            .push(i);
    }
    if let Some(serie) = serie {
        for t in &serie.temporadas {
            if let Some(suya) = temporadas.get_mut(&t.numero) {
                suya.ajustar(&t.episodios);
            }
        }
    } else if familia != Familia::Serie {
        // «Dune (2021) / Se ha escrito un crimen S03E11»: una sola copia no hace una serie.
        temporadas.retain(|_, t| {
            let varias = t.piezas.len() > 2;
            if !varias {
                menciones.extend(t.piezas.iter().map(|p| p.copia));
            }
            varias
        });
    }
    // Una serie de la que no ha llegado nada no es de lo que se habla: sus temporadas vacías no se enseñan.
    if pedido.acabada
        && temporadas.values().all(|t| t.piezas.is_empty())
        && familia != Familia::Serie
    {
        temporadas.clear();
    }
    // Las que aún no se han emitido no son un hueco.
    temporadas
        .retain(|_, t| !t.piezas.is_empty() || t.emitidos.as_ref().is_none_or(|e| !e.is_empty()));

    let mut bloques: Vec<Bloque> = temporadas
        .into_values()
        .map(|t| Bloque {
            clase: Clase::Temporada(t.numero),
            de: None,
            cuerpo: Cuerpo::Temporada(t),
        })
        .collect();
    let titulo = match &firmada {
        Some(f) => f.titulo.clone(),
        None => titulo_de(copias, pedido, deducido.as_deref(), familia),
    };
    let contexto = filas::Contexto {
        copias,
        relaciones: &relaciones,
        ficha: pedido.ficha,
        nombres: &suyos,
        familia,
        titulo: &titulo,
        año: pedido.año,
        homonimas: filas::homonimas(copias, &relaciones, &suyos, pedido.ficha),
        disco_de: pedido.ficha.and_then(Ficha::disco_de),
    };
    for (clase, suyas) in por_clase {
        bloques.extend(filas::bloques(clase, &suyas, &contexto));
    }
    let derivadas = bloques.iter_mut().filter(|b| b.clase == Clase::Derivadas);
    for b in derivadas {
        menciones.extend(filas::solo_las_que_se_repiten(b));
    }
    bloques.retain(|b| b.copias() > 0 || matches!(b.cuerpo, Cuerpo::Temporada(_)));
    let iguales = if firmada.is_some() {
        Vec::new()
    } else {
        las_que_se_llaman_igual(&bloques, &relaciones, pedido, familia)
    };
    for b in &mut bloques {
        if familia_de(b.clase).is_some_and(|f| iguales.contains(&f))
            && let Cuerpo::Filas(filas) = &mut b.cuerpo
        {
            // De cada una se ven pocas: delante, la que casi todo el mundo busca.
            filas::las_que_mas_hay_delante(filas, &relaciones);
        }
    }
    bloques.sort_by_key(|b| {
        let suya = familia_de(b.clase).and_then(|f| iguales.iter().position(|x| *x == f));
        (suya.unwrap_or(iguales.len()), puesto(b.clase, familia))
    });

    let que_es = if iguales.is_empty() {
        pedido
            .ficha
            .map(|f| f.que_es(familia, pedido.año))
            .filter(|q| !q.is_empty())
            .unwrap_or_else(|| lo_que_consta(familia, &bloques, firmada.as_ref()))
    } else {
        las_tres(&iguales)
    };
    let suya = pedido
        .ficha
        .filter(|_| familia == Familia::Serie)
        .and_then(|f| f.serie.as_ref());
    Entera {
        // De una pieza y su autor, lo escrito ya está dicho entre el título y lo que es.
        nombres: if firmada.is_some() {
            Vec::new()
        } else {
            otros_nombres(&titulo, &conocidos)
        },
        que_es,
        generos: suya.map(|s| s.generos.clone()).unwrap_or_default(),
        nota: suya.and_then(|s| s.nota),
        minutos: suya.and_then(|s| s.minutos),
        otras: pedido
            .ficha
            .filter(|_| iguales.is_empty())
            .map(|f| f.otras_lecturas(familia))
            .unwrap_or_default(),
        iguales,
        titulo,
        familia,
        bloques,
        menciones,
    }
}

/// De qué es un bloque, de las cosas que se confunden: una serie, una película y un libro que se llaman igual.
fn familia_de(clase: Clase) -> Option<Familia> {
    match clase {
        Clase::Temporada(n) if n > 0 => Some(Familia::Serie),
        Clase::Peliculas => Some(Familia::Cine),
        Clase::Libros => Some(Familia::Libro),
        _ => None,
    }
}

/// Las que se llaman justo así, si no se sabe cuál se quiere: lo más conocido con ese nombre no es lo que más copias tiene,
/// y lo que más tiene no manda tanto como para dar lo demás por sabido.
fn las_que_se_llaman_igual(
    bloques: &[Bloque],
    relaciones: &[Relacion],
    pedido: &Pedido<'_>,
    familia: Familia,
) -> Vec<Familia> {
    /// Con menos copias no se sabe si es suya.
    const BASTAN: usize = 3;
    let Some(ficha) = pedido.ficha.filter(|f| f.quien.is_none()) else {
        return Vec::new();
    };
    if pedido.categoria.is_some() || pedido.año.is_some() {
        return Vec::new();
    }
    // «Los miserables — Victor Hugo» y «Los miserables.epub» son la novela: en un libro se dice también quién lo escribe y
    // cómo viene.
    let de_libros = ficha.lecturas.iter().filter(|l| l.tipo == Tipo::Libro);
    let quien_lo_escribe: BTreeSet<String> = de_libros
        .flat_map(|l| publicacion::nombre_llano(&l.dato))
        .collect();
    let se_llama = |i: usize, suya: Familia| match &relaciones[i] {
        Relacion::Es => true,
        Relacion::Deriva(resto) => {
            suya == Familia::Libro
                && resto
                    .iter()
                    .all(|p| quien_lo_escribe.contains(p) || filas::DE_LEER.contains(&p.as_str()))
        }
        _ => false,
    };
    // De una fila cuentan todas si alguna se llama justo así: las demás son ella con otras señas.
    let se_llaman = |copias: &[usize], suya: Familia| {
        let es = copias.iter().any(|&i| se_llama(i, suya));
        if es { copias.len() } else { 0 }
    };
    let mut cuantas: BTreeMap<u8, (Familia, usize)> = BTreeMap::new();
    for b in bloques {
        let Some(suya) = familia_de(b.clase) else {
            continue;
        };
        let suyas = match &b.cuerpo {
            Cuerpo::Filas(filas) => filas.iter().map(|f| se_llaman(&f.copias, suya)).sum(),
            Cuerpo::Temporada(t) => {
                let suyas: Vec<usize> = t.piezas.iter().map(|p| p.copia).collect();
                se_llaman(&suyas, suya)
            }
        };
        cuantas.entry(orden_de_familia(suya)).or_insert((suya, 0)).1 += suyas;
    }
    let mut hay: Vec<(Familia, usize)> = cuantas
        .into_values()
        .filter(|(_, n)| *n >= BASTAN)
        .collect();
    let todas: usize = hay.iter().map(|(_, n)| n).sum();
    let manda = hay.iter().any(|(_, n)| n * 4 > todas * 3);
    let nombres = Nombres::nuevos(
        std::iter::once(ficha.nombre.as_str())
            .chain(ficha.nombres.iter().map(String::as_str))
            .chain([pedido.consulta]),
    );
    let conocidas: Vec<Familia> = ficha
        .lecturas
        .iter()
        .filter(|l| {
            let suyos = std::iter::once(&l.nombre).chain(&l.tambien);
            suyos
                .into_iter()
                .any(|n| nombres.es_uno(&publicacion::nombre_llano(n)))
        })
        .map(|l| l.tipo.familia())
        .filter(|f| hay.iter().any(|(h, _)| h == f))
        .collect();
    if hay.len() < 2 || manda || conocidas.first().is_none_or(|f| *f == familia) {
        return Vec::new();
    }
    hay.sort_by_key(|(f, n)| {
        let conocida = conocidas.iter().position(|c| c == f);
        (conocida.unwrap_or(usize::MAX), std::cmp::Reverse(*n))
    });
    hay.into_iter().map(|(f, _)| f).collect()
}

/// «Libro, película y serie».
fn las_tres(cuales: &[Familia]) -> String {
    let nombres: Vec<&str> = cuales
        .iter()
        .map(|f| match f {
            Familia::Serie => t!("serie"; "qué es"),
            Familia::Libro => t!("libro"; "qué es"),
            _ => t!("película"; "qué es"),
        })
        .collect();
    let dicho = match nombres.as_slice() {
        [antes @ .., ultima] if !antes.is_empty() => tf!("{} y {ultima}", antes.join(t!(", "))),
        otras => otras.concat(),
    };
    let mut letras = dicho.chars();
    letras
        .next()
        .map(|c| c.to_uppercase().chain(letras).collect())
        .unwrap_or_default()
}

/// En qué puesto va cada bloque según lo que sea la obra: lo suyo, delante.
fn puesto(clase: Clase, familia: Familia) -> (u8, u32) {
    use Clase as C;
    let delante: &[Clase] = match familia {
        Familia::Serie => &[],
        Familia::Cine => &[C::Peliculas],
        Familia::Artista => &[C::Discos, C::Directos, C::Recopilatorios, C::Canciones],
        Familia::Autoria | Familia::Libro => &[C::Libros, C::Audiolibros, C::Comics],
        Familia::Juego => &[C::Juego, C::Ampliaciones, C::OtrasMaquinas, C::Parches],
        Familia::Programa => &[C::Programas],
        Familia::Modelo => &[C::Modelos],
        Familia::Varios => &[],
    };
    if let Some(i) = delante.iter().position(|c| *c == clase) {
        return (0, i as u32);
    }
    match clase {
        // Los especiales de una serie van detrás de sus temporadas.
        C::Temporada(0) => (2, 0),
        C::Temporada(n) => (1, n),
        C::SinTemporada => (3, 0),
        C::Especiales => (4, 0),
        C::Peliculas => (5, 0),
        C::Comics => (6, 0),
        C::Libros => (7, 0),
        C::Audiolibros => (8, 0),
        C::Discos => (9, 0),
        C::Canciones => (9, 1),
        C::BandaSonora => (10, 0),
        C::Directos => (11, 0),
        C::Recopilatorios => (12, 0),
        C::Aprender => (12, 1),
        C::Juego => (13, 0),
        C::Ampliaciones => (14, 0),
        C::OtrasMaquinas => (15, 0),
        C::Parches => (16, 0),
        C::Programas => (17, 0),
        C::Modelos => (18, 0),
        C::Derivadas => (19, 0),
        C::Otros => (20, 0),
        C::Parecidas => (21, 0),
    }
}

fn titulo_de(
    copias: &[Copia<'_>],
    pedido: &Pedido<'_>,
    deducido: Option<&str>,
    familia: Familia,
) -> String {
    pedido
        .ficha
        .and_then(|f| f.nombre_para(familia))
        .or(deducido)
        .or_else(|| como_se_escribe(copias, pedido.consulta))
        .unwrap_or(pedido.consulta)
        .to_owned()
}

/// Cómo escriben las copias lo que se ha buscado: se teclea «tears of steel» y se llama «Tears of Steel».
fn como_se_escribe<'a>(copias: &[Copia<'a>], consulta: &str) -> Option<&'a str> {
    let suyo = publicacion::nombre_llano(consulta);
    let mut votos: BTreeMap<&str, usize> = BTreeMap::new();
    let con_mayusculas = |t: &str| {
        t.contains(char::is_uppercase) && t.contains(char::is_lowercase) && !t.contains(['_', '.'])
    };
    for c in copias {
        // «OpenTTD 14.1» se llama «OpenTTD».
        let version = c.programa.and_then(|p| p.version.as_ref());
        let sin_version = version.and_then(|v| c.visible.split_once(&format!(" {v}")));
        let nombre = sin_version.map_or(c.visible, |(nombre, _)| nombre);
        if con_mayusculas(nombre) && publicacion::nombre_llano(nombre) == suyo {
            *votos.entry(nombre).or_default() += 1;
        }
    }
    votos
        .into_iter()
        .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(a.0)))
        .map(|(t, _)| t)
}

/// Qué es, sin nadie que lo cuente: lo que dicen sus copias. «Película de 2010», «Canción de Kevin MacLeod».
fn lo_que_consta(
    familia: Familia,
    bloques: &[Bloque],
    firmada: Option<&autoria::Firmada>,
) -> String {
    let filas = |clase: Clase| {
        bloques
            .iter()
            .filter(move |b| b.clase == clase)
            .filter_map(|b| match &b.cuerpo {
                Cuerpo::Filas(f) => Some(f.iter()),
                Cuerpo::Temporada(_) => None,
            })
            .flatten()
    };
    let (clase, que) = match familia {
        Familia::Cine => (Clase::Peliculas, t!("Película")),
        Familia::Artista if firmada.is_some() => (Clase::Canciones, t!("Canción")),
        Familia::Libro => (Clase::Libros, t!("Libro")),
        Familia::Juego => (Clase::Juego, t!("Juego")),
        Familia::Programa => (Clase::Programas, t!("Programa")),
        Familia::Modelo => (Clase::Modelos, t!("Modelo de IA")),
        Familia::Serie | Familia::Artista | Familia::Autoria | Familia::Varios => {
            return String::new();
        }
    };
    let Some(primera) = filas(clase).next() else {
        return String::new();
    };
    if let Some(f) = firmada {
        return tf!("{que} de {}", f.autor);
    }
    // De varias con el mismo nombre no se sabe de cuál se habla.
    let años: BTreeSet<u16> = filas(clase).filter_map(|f| f.año).collect();
    match (familia, primera.año) {
        (Familia::Cine, Some(año)) if años.len() == 1 => tf!("{que} de {año}"),
        (Familia::Cine, _) if años.len() > 1 => String::new(),
        _ => que.to_owned(),
    }
}

/// Los otros nombres, sin repetir el que ya se ve ni los que solo cambian en un guion.
fn otros_nombres(titulo: &str, conocidos: &[&str]) -> Vec<String> {
    const CABEN: usize = 4;
    let junto = |n: &str| publicacion::nombre_llano(n).concat();
    let mut vistos = vec![junto(titulo)];
    let mut otros = Vec::new();
    for nombre in conocidos {
        let suyo = junto(nombre);
        // «one punch» no es otro nombre de «One Punch Man»: es lo que se ha escrito. Y «Nosferatu (juego)» es el nombre
        // de otra ficha.
        if suyo.is_empty() || nombre.ends_with(')') || vistos.iter().any(|v| v.starts_with(&suyo)) {
            continue;
        }
        vistos.push(suyo);
        otros.push((*nombre).to_owned());
    }
    otros.truncate(CABEN);
    otros
}

/// El nombre que más se repite entre lo que empieza por lo buscado: sin datos públicos, de «one punch» se
/// deduce «One Punch Man».
fn nombre_mas_visto(copias: &[Copia<'_>], pedido: &Pedido<'_>) -> Option<String> {
    const BASTAN: usize = 3;
    let escrito = Nombres::nuevos(
        std::iter::once(pedido.consulta).chain(pedido.nombres.iter().map(String::as_str)),
    );
    // Si ya hay copias que se llaman justo como lo escrito, eso es su nombre: en «dune» no se busca «Dune: Prophecy».
    let justas = copias
        .iter()
        .filter(|c| !c.plataforma && escrito.relacion(&c.lectura.nombre, &[]) == Relacion::Es);
    if justas.take(BASTAN).count() == BASTAN {
        return None;
    }
    let mut votos: HashMap<String, (usize, &str)> = HashMap::new();
    let mut todos = 0;
    for c in copias
        .iter()
        .filter(|c| !c.plataforma && c.lectura.numero.is_some())
    {
        if escrito.relacion(&c.lectura.nombre, &[]) == Relacion::Ninguna {
            continue;
        }
        todos += 1;
        let nombre = nombres::sin_articulo(&c.lectura.nombre).concat();
        votos.entry(nombre).or_insert((0, c.visible)).0 += 1;
    }
    let (_, (cuantos, visible)) = votos
        .into_iter()
        .max_by(|a, b| a.1.0.cmp(&b.1.0).then_with(|| b.0.cmp(&a.0)))?;
    (cuantos >= BASTAN && cuantos * 2 > todos).then(|| visible.to_owned())
}

/// Qué clase de cosa es: lo que dicen los datos públicos si hay copias que lo respalden y, si no, lo que más
/// hay entre lo que se llama como ella.
fn familia(copias: &[Copia<'_>], relaciones: &[Relacion], pedido: &Pedido<'_>) -> Familia {
    let de_categoria = |c: Category| match c {
        Category::Movies => Some(Familia::Cine),
        Category::Tv | Category::Anime => Some(Familia::Serie),
        Category::Music => Some(Familia::Artista),
        Category::Libros => Some(Familia::Libro),
        Category::Games => Some(Familia::Juego),
        Category::Programas => Some(Familia::Programa),
        Category::Modelos => Some(Familia::Modelo),
        Category::Adult | Category::Recursos | Category::Android | Category::Otros => None,
    };
    let persona = pedido.ficha.and_then(|f| f.quien.as_ref()).map(|q| q.tipo);
    // Con la categoría elegida, es de eso; solo se afina si es una persona.
    let mut votos: HashMap<Familia, usize> = HashMap::new();
    for (c, r) in copias.iter().zip(relaciones).filter(|(c, _)| !c.plataforma) {
        let peso = match r {
            // «El señor de los anillos: los anillos de poder» es otra serie: no hace serie a esta.
            Relacion::Deriva(_) if c.lectura.numero.is_some() => continue,
            // Un curso de Blender no hace un libro de Blender: dice que Blender es algo que se aprende.
            _ if filas::ensena(c) => continue,
            Relacion::Es => 4,
            // «Blender 5.2.6 - Windows» es el programa, con su versión.
            Relacion::Deriva(resto)
                if matches!(c.categoria, Category::Programas | Category::Games)
                    && filas::solo_version(resto) =>
            {
                4
            }
            Relacion::Deriva(_) => 1,
            Relacion::Menciona if persona.is_some() => 1,
            _ => continue,
        };
        let suya = match (c.lectura.especie, c.lectura.numero) {
            (Some(Especie::Acerca | Especie::BandaSonora), _) => None,
            (Some(Especie::Comic | Especie::Libro | Especie::Audiolibro), _) => {
                Some(Familia::Libro)
            }
            (_, Some(_))
                if !matches!(
                    c.categoria,
                    Category::Music | Category::Games | Category::Programas
                ) =>
            {
                Some(Familia::Serie)
            }
            _ => de_categoria(c.categoria),
        };
        if let Some(f) = suya {
            *votos.entry(f).or_default() += peso;
        }
    }
    // Un juego libre está de juego en un sitio y de programa en otro: es lo que diga quien lo reparte de verdad o, si no
    // lo dice nadie, la mayoría, y todos cuentan juntos.
    if let (Some(&juego), Some(&programa)) =
        (votos.get(&Familia::Juego), votos.get(&Familia::Programa))
    {
        let oficial = |cual: Category| {
            copias
                .iter()
                .zip(relaciones)
                .any(|(c, r)| c.oficial && c.categoria == cual && se_llama_asi(c, r))
        };
        let de_juego = match (oficial(Category::Games), oficial(Category::Programas)) {
            (true, false) => true,
            (false, true) => false,
            _ => juego >= programa,
        };
        let (si, no) = if de_juego {
            (Familia::Juego, Familia::Programa)
        } else {
            (Familia::Programa, Familia::Juego)
        };
        votos.insert(si, juego + programa);
        votos.remove(&no);
    }
    let votado = votos
        .iter()
        .max_by_key(|(f, n)| (**n, std::cmp::Reverse(orden_de_familia(**f))))
        .map(|(f, _)| *f);
    let elegida = pedido.categoria.and_then(de_categoria);
    let base = match (elegida, votado) {
        // Lo que se pide como película y es una serie, o al revés, lo dicen las copias.
        (Some(Familia::Serie | Familia::Cine) | None, Some(v)) => v,
        (Some(e), _) => e,
        (None, None) => pedido
            .ficha
            .and_then(|f| f.lecturas.first())
            .map_or(Familia::Varios, |l| l.tipo.familia()),
    };
    match (base, persona) {
        (_, Some(Tipo::Cine)) => Familia::Cine,
        (Familia::Libro, Some(Tipo::Autoria)) => Familia::Autoria,
        (Familia::Cine | Familia::Varios, Some(Tipo::Artista))
            if votos.contains_key(&Familia::Artista) =>
        {
            Familia::Artista
        }
        // De quien compuso hace un siglo hay más partituras que discos, y están archivadas como libros.
        (Familia::Libro, Some(Tipo::Artista)) if pedido.categoria.is_none() => Familia::Artista,
        (base, _) => base,
    }
}

/// ¿Se llama como lo buscado, con su versión o sin ella?
fn se_llama_asi(copia: &Copia<'_>, relacion: &Relacion) -> bool {
    match relacion {
        Relacion::Es => true,
        Relacion::Deriva(resto) => {
            matches!(copia.categoria, Category::Programas | Category::Games)
                && filas::solo_version(resto)
        }
        _ => false,
    }
}

/// A igualdad de votos, un orden fijo: el resultado no puede depender del de un mapa.
fn orden_de_familia(f: Familia) -> u8 {
    f as u8
}

/// La temporada que cuentan los datos públicos, con lo que ya se ha emitido hoy. De una serie acabada, el que no dice su
/// fecha no está por salir: los tres últimos de «Firefly» no se dieron por televisión y existen.
fn de_ficha(t: &fichas::TemporadaPublica, hoy: &str, sigue: bool) -> Temporada {
    let emitido = |e: &&Episodio| {
        if e.fecha.is_empty() {
            !sigue
        } else {
            e.fecha.as_str() <= hoy
        }
    };
    Temporada {
        numero: t.numero,
        emitidos: Some(
            t.episodios
                .iter()
                .filter(emitido)
                .map(|e| e.numero)
                .collect(),
        ),
        titulos: t
            .episodios
            .iter()
            .filter(emitido)
            .filter(|e| !e.titulo.is_empty())
            .map(|e| (e.numero, e.titulo.clone()))
            .collect(),
        fechas: t
            .episodios
            .iter()
            .filter(emitido)
            .filter(|e| !e.fecha.is_empty())
            .map(|e| (e.numero, e.fecha.clone()))
            .collect(),
        por_salir: t.episodios.iter().find(|e| !emitido(e)).cloned(),
        ultimo: t
            .episodios
            .iter()
            .filter(emitido)
            .map(|e| e.fecha.clone())
            .filter(|fecha| !fecha.is_empty())
            .max(),
        piezas: Vec::new(),
    }
}

/// A qué temporadas pertenece una copia y qué trae de cada una; nada si no es de la serie.
fn en_que_temporadas(
    copia: &Copia<'_>,
    resto: &[String],
    serie: Option<&fichas::Serie>,
    familia: Familia,
) -> Option<Vec<(u32, Alcance)>> {
    let l = copia.lectura;
    // Hay fuentes que archivan un episodio entre los libros o los juegos: manda cómo se publica.
    let puede = matches!(
        copia.categoria,
        Category::Movies | Category::Tv | Category::Anime | Category::Otros
    ) || l.de_video
        // El «01» de «[Stormlight Archive 01]» es un libro, no un episodio.
        || copia.categoria == Category::Libros
            && !matches!(familia, Familia::Autoria | Familia::Libro)
            && matches!(l.numero, Some(Numero::Episodios { .. }));
    // «(001-220 + Movies)» es la serie, con las películas de regalo.
    let paquete = l.numero.is_some_and(|n| !n.uno_solo());
    let otra_cosa = matches!(
        l.especie,
        Some(e) if !(matches!(e, Especie::Especial | Especie::Juego) || e == Especie::Pelicula && paquete)
    );
    if !puede || otra_cosa {
        return None;
    }
    // «One Punch Man 3 - 05»: el número que queda detrás del nombre es la temporada.
    let suelta: Option<u32> = match resto {
        [n] => n.parse().ok().filter(|n| (1..=40).contains(n)),
        _ => None,
    };
    // «Naruto Shippuden - 05» es otra serie: su episodio 5 no es el de esta.
    let ajena = suelta.is_none()
        && resto
            .iter()
            .any(|p| !nombres::es_neutra(p) && p.parse::<u32>().is_err());
    let publicas = serie.map(|s| s.temporadas.as_slice()).unwrap_or_default();
    let cuantos = |n: u32| {
        publicas
            .iter()
            .find(|t| t.numero == n)
            .map(|t| t.episodios.len() as u32)
    };
    let corrida = serie.is_some_and(|s| s.corrida);
    match l.numero {
        // Fichada de corrido, «Season 1» son unos cuantos del principio y no se sabe cuáles.
        Some(Numero::Temporadas { primera, ultima }) if corrida && !ajena && !l.serie_entera => {
            (primera == 1).then(|| vec![(1, Alcance::Trozo(ultima))])
        }
        Some(Numero::Episodios { temporada, .. }) if corrida && !ajena && temporada > 1 => None,
        Some(Numero::Temporadas { primera, ultima }) if !ajena => {
            // Una «Season 17» de la que no consta nada se enseña como dice.
            let alcance = match l.parte {
                Some(n) if primera == ultima => Alcance::Trozo(n),
                _ => Alcance::Entera,
            };
            Some(
                (primera..=ultima.min(primera + 60))
                    .map(|n| (n, alcance))
                    .collect(),
            )
        }
        Some(Numero::Episodios {
            temporada,
            desde,
            hasta,
        }) if !ajena => {
            // Hay quien numera todo como temporada 1: «One Piece S01E1165».
            if temporada == 1
                && cuantos(1).is_some_and(|n| n > 0 && desde > n)
                && publicas.len() > 1
            {
                return Some(corridos(desde, hasta, publicas)).filter(|d| !d.is_empty());
            }
            Some(vec![(temporada, Alcance::Tramo(desde, hasta))])
        }
        Some(Numero::Absoluto { desde, hasta }) if !ajena => {
            if let Some(n) = suelta {
                return Some(vec![(n, Alcance::Tramo(desde, hasta))]);
            }
            // «One Punch Man (2025) - 12»: el año dice cuál.
            let del_año = l.año.and_then(|a| {
                let a = a.to_string();
                publicas.iter().find(|t| {
                    t.episodios.first().is_some_and(|e| e.fecha.starts_with(&a))
                        && t.episodios.len() as u32 >= hasta
                })
            });
            if let Some(t) = del_año {
                return Some(vec![(t.numero, Alcance::Tramo(desde, hasta))]);
            }
            let donde = corridos(desde, hasta, publicas);
            if !donde.is_empty() {
                return Some(donde);
            }
            Some(vec![(1, Alcance::Tramo(desde, hasta))])
        }
        None if l.serie_entera && !ajena && familia == Familia::Serie => {
            if publicas.is_empty() {
                return None;
            }
            Some(
                publicas
                    .iter()
                    .filter(|t| t.numero > 0)
                    .map(|t| (t.numero, Alcance::Entera))
                    .collect(),
            )
        }
        // «Juego de tronos - 306 [HD]»: sin una serie con la que contrastarlo sería un número cualquiera.
        None if !ajena && (l.marcada || copia.categoria == Category::Tv) => {
            l.sueltos.iter().find_map(|n| {
                let (t, e) = (n / 100, n % 100);
                (e > 0 && cuantos(t).is_some_and(|hay| e <= hay))
                    .then(|| vec![(t, Alcance::Tramo(e, e))])
            })
        }
        _ => None,
    }
}

/// Reparte una numeración corrida entre las temporadas, contando sus episodios.
fn corridos(desde: u32, hasta: u32, publicas: &[fichas::TemporadaPublica]) -> Vec<(u32, Alcance)> {
    let mut antes = 0;
    let mut donde = Vec::new();
    for t in publicas.iter().filter(|t| t.numero > 0) {
        let suyos = t.episodios.len() as u32;
        let (primero, ultimo) = (antes + 1, antes + suyos);
        let (a, b) = (desde.max(primero), hasta.min(ultimo));
        if a <= b {
            let tramo = if a == primero && b == ultimo {
                Alcance::Entera
            } else {
                Alcance::Tramo(a - antes, b - antes)
            };
            donde.push((t.numero, tramo));
        }
        antes = ultimo;
    }
    donde
}

/// De qué bloque es lo que no es de una temporada.
fn clase_de(
    copia: &Copia<'_>,
    relacion: &Relacion,
    familia: Familia,
    ficha: Option<&Ficha>,
    firmada: bool,
) -> Clase {
    let l = copia.lectura;
    let resto = match relacion {
        Relacion::Deriva(resto) => resto.as_slice(),
        _ => &[],
    };
    // Lo que se publica como un vídeo lo es, lo archive quien lo archive donde lo archive.
    let categoria = match copia.categoria {
        Category::Libros | Category::Music | Category::Otros
            if l.de_video && l.especie.is_none() =>
        {
            Category::Movies
        }
        otra => otra,
    };
    let de_ver = matches!(
        categoria,
        Category::Movies | Category::Tv | Category::Anime | Category::Otros
    );
    let de_cine = matches!(familia, Familia::Cine | Familia::Varios);
    if de_ver && de_cine && l.especie.is_none() && filas::no_llega_a_pelicula(copia) {
        return Clase::Otros;
    }
    match (categoria, l.especie) {
        (Category::Modelos, _) if familia == Familia::Modelo => Clase::Modelos,
        (Category::Programas | Category::Games | Category::Otros, _)
            if familia == Familia::Programa =>
        {
            if filas::ensena(copia) {
                Clase::Aprender
            } else if categoria != Category::Otros {
                Clase::Programas
            } else {
                Clase::Otros
            }
        }
        (Category::Libros | Category::Movies | Category::Tv, _) if familia == Familia::Programa => {
            Clase::Aprender
        }
        (_, Some(Especie::BandaSonora)) => Clase::BandaSonora,
        (Category::Games, _) | (Category::Programas | Category::Otros, _)
            if categoria == Category::Games || familia == Familia::Juego =>
        {
            match l.especie {
                Some(Especie::Ampliacion) => Clase::Ampliaciones,
                Some(Especie::Parche) => Clase::Parches,
                Some(Especie::Libro | Especie::Comic) => Clase::Libros,
                Some(Especie::Audiolibro) => Clase::Audiolibros,
                _ if filas::maquina(copia.titulo).is_some() && copia.aqui != Some(true) => {
                    Clase::OtrasMaquinas
                }
                _ => Clase::Juego,
            }
        }
        (Category::Modelos | Category::Programas, _) => Clase::Otros,
        (_, Some(Especie::Audiolibro)) => Clase::Audiolibros,
        (Category::Libros, Some(Especie::Comic)) => Clase::Comics,
        (Category::Libros, especie) => {
            // De una serie de dibujos, lo que no dice ser un libro es su manga.
            let dibujada = ficha
                .and_then(|f| f.serie.as_ref())
                .is_some_and(|s| s.clase == fichas::ANIMACION);
            if familia == Familia::Serie && dibujada && especie != Some(Especie::Libro) {
                Clase::Comics
            } else {
                Clase::Libros
            }
        }
        (Category::Music, _) if familia == Familia::Artista => {
            if firmada && !matches!(relacion, Relacion::Menciona) || filas::es_una_cancion(copia) {
                Clase::Canciones
            } else {
                filas::clase_de_disco(copia, resto)
            }
        }
        // Los audiolibros se archivan casi siempre como música.
        (Category::Music, _) if matches!(familia, Familia::Autoria | Familia::Libro) => {
            Clase::Audiolibros
        }
        (Category::Otros, _) if familia == Familia::Autoria => {
            // Un libro no llega a los cien megas; leído en voz alta, siempre los pasa.
            const DE_AUDIO: u64 = 100_000_000;
            if copia.bytes.is_some_and(|b| b > DE_AUDIO) {
                Clase::Audiolibros
            } else {
                Clase::Libros
            }
        }
        (Category::Music, _) if filas::serie_de_libro(copia.titulo).is_some() => Clase::Audiolibros,
        (Category::Music, _) => Clase::BandaSonora,
        (_, Some(Especie::Comic)) => Clase::Comics,
        (_, Some(Especie::Libro)) => Clase::Libros,
        (_, Some(Especie::Especial)) => Clase::Especiales,
        (Category::Movies | Category::Tv | Category::Anime, _) if familia == Familia::Artista => {
            match filas::clase_de_disco(copia, resto) {
                Clase::Directos => Clase::Directos,
                _ => Clase::Peliculas,
            }
        }
        (Category::Movies | Category::Tv | Category::Anime | Category::Otros, especie) => {
            de_video(copia, relacion, familia, ficha, especie)
        }
        _ => Clase::Otros,
    }
}

/// Entre los vídeos: una película, otra serie que sale de esta, un episodio que no dice cuál es, o algo que solo se
/// llama parecido.
fn de_video(
    copia: &Copia<'_>,
    relacion: &Relacion,
    familia: Familia,
    ficha: Option<&Ficha>,
    especie: Option<Especie>,
) -> Clase {
    let l = copia.lectura;
    let publica = filas::es_de_las_publicas(copia, relacion, ficha);
    let deriva = matches!(relacion, Relacion::Deriva(_));
    // «Naruto Shippuden (001-500 + Movies)» es otra serie, con sus películas de regalo.
    let paquete = l.numero.is_some_and(|n| !n.uno_solo());
    if especie == Some(Especie::Pelicula) && !(deriva && paquete) || publica {
        return Clase::Peliculas;
    }
    if l.numero.is_some() && deriva {
        return Clase::Derivadas;
    }
    if familia == Familia::Serie {
        // «Fargo (1996)» no es la serie de 2014; «Juego de tronos (2011)», sí.
        let de_sus_años = ficha.and_then(|f| f.serie.as_ref()).and_then(|s| {
            let ultimo = s
                .temporadas
                .iter()
                .flat_map(|t| &t.episodios)
                .map(|e| &e.fecha)
                .max()?;
            let ultimo: u16 = ultimo.get(..4)?.parse().ok()?;
            Some(s.estreno?..=ultimo.saturating_add(1))
        });
        let es_pelicula = match (l.año, de_sus_años) {
            // «Game of Thrones (2010) COMPLETE»: con el año equivocado sigue siendo la serie.
            (Some(a), Some(suyos)) => {
                !suyos.contains(&a) && !publicacion::dice_completa_sin_mas(copia.titulo)
            }
            (Some(_), None) => copia.categoria == Category::Movies,
            (None, _) => false,
        };
        return if es_pelicula {
            Clase::Peliculas
        } else if deriva {
            Clase::Derivadas
        } else {
            Clase::SinTemporada
        };
    }
    // Con la lista de sus películas delante, lo que no está en ella solo se llama parecido.
    let consta = ficha.is_some_and(|f| {
        f.obras
            .iter()
            .filter(|o| o.clase == Clase::Peliculas)
            .count()
            > 2
    });
    // Lo que su fuente no clasifica y se llama justo como la película, ocupando lo que ocupa una, lo es.
    let de_su_tamaño = familia == Familia::Cine
        && *relacion == Relacion::Es
        && copia
            .bytes
            .is_some_and(|b| (40_000_000..100_000_000_000).contains(&b));
    if copia.categoria == Category::Otros && !l.marcada && !de_su_tamaño {
        Clase::Otros
    } else if deriva
        && !filas::varias(copia)
        && (consta || l.año.is_none() && l.lengua == Lengua::NoDice)
    {
        Clase::Parecidas
    } else {
        Clase::Peliculas
    }
}

/// Los episodios de cada temporada que ya se tienen: los identifica quien conoce las descargas.
pub type Tengo = BTreeMap<u32, BTreeSet<u32>>;

#[cfg(test)]
mod pruebas;
