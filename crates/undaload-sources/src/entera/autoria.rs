//! «Kevin MacLeod Canon in D», «Frankenstein Mary Shelley»: lo escrito es una obra y quien la firma. Ninguna copia se
//! llama así de corrido; lo que dice dónde acaba un nombre y empieza el otro son las propias copias.

use std::collections::HashMap;

use super::nombres::{Relacion, es_neutra};
use super::{Copia, Pedido};
use crate::category::Category;
use crate::piezas;
use crate::publicacion::nombre_llano;

/// Una obra y quien la firma.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Firmada {
    /// Cómo se llama la obra, como lo escriben sus copias.
    pub titulo: String,
    /// Quien la firma.
    pub autor: String,
    titulo_llano: Vec<String>,
    autor_llano: Vec<String>,
}

/// Las palabras que distinguen un nombre.
fn propias(texto: &str) -> Vec<String> {
    nombre_llano(texto)
        .into_iter()
        .filter(|p| !es_neutra(p) && !piezas::es_tecnica(p))
        .collect()
}

fn lleva(todas: &[String], suyas: &[String]) -> bool {
    !suyas.is_empty() && suyas.iter().all(|p| todas.contains(p))
}

/// Las partes de un título que van separadas por una raya o por un «by», y el archivo sin su paquete.
fn partes(titulo: &str) -> Vec<String> {
    let de_paquete = piezas::de_paquete(titulo);
    let archivo = de_paquete.map_or(titulo, |p| p.archivo);
    let archivo = piezas::sin_extension(piezas::sin_sitio(archivo)).replace('_', " ");
    archivo
        .replace(" by ", " - ")
        .replace([',', ';'], " - ")
        .split(" - ")
        .map(|t| piezas::pista(t.trim()).1)
        .filter(|t| !t.is_empty())
        .collect()
}

/// ¿Firma esa persona? Las bibliotecas ponen el apellido delante y las fechas detrás: «Granados y Campiña, Enrique,
/// 1867-1916» es Enrique Granados, y ni «Granados, Carlos Enrique» ni «Fernández Granados, Enrique» lo son.
pub(super) fn firma(autor: &str, quien: &str) -> bool {
    let quien = nombre_llano(quien);
    let Some((nombre, apellidos)) = quien.split_first() else {
        return false;
    };
    autor.split([';', '/', '&']).any(|uno| {
        if apellidos.is_empty() {
            return nombre_llano(uno) == quien;
        }
        match uno.split_once(',') {
            Some((delante, detras)) => {
                nombre_llano(delante).starts_with(apellidos)
                    && nombre_llano(detras).first() == Some(nombre)
            }
            // «Mary Wollstonecraft Shelley» es Mary Shelley.
            None => {
                let suyas = nombre_llano(uno);
                suyas.first() == Some(nombre)
                    && suyas.len() <= quien.len() + 1
                    && suyas.windows(apellidos.len()).any(|w| w == apellidos)
            }
        }
    })
}

/// ¿Nombra a otro que se apellida igual? «Pastor Pablo Granados» no es Enrique, y «Granados: Goyescas» y «E. Granados», sí.
pub(super) fn nombra_a_otro(titulo: &str, quien: &str) -> bool {
    /// Lo que se escribe delante de quien compuso, y no es su nombre.
    const LO_TOCAN: [&str; 6] = ["plays", "play", "toca", "tocan", "interpreta", "sings"];
    let quien = nombre_llano(quien);
    let [nombre, apellidos @ ..] = quien.as_slice() else {
        return false;
    };
    let Some(apellido) = apellidos.first() else {
        return false;
    };
    let palabras: Vec<&str> = titulo.split_whitespace().collect();
    let es = |p: &str, que: &String| nombre_llano(p).first() == Some(que);
    let mut otro = false;
    for (i, _) in palabras.iter().enumerate().filter(|(_, p)| es(p, apellido)) {
        let Some(delante) = i.checked_sub(1).map(|i| palabras[i]) else {
            return false;
        };
        // «Oathbringer.Brandon Sanderson»: pegado a lo de antes, y es él.
        let suyo = nombre_llano(delante).pop().unwrap_or_default();
        let de_alguien = delante.starts_with(char::is_uppercase)
            && delante.ends_with(char::is_alphabetic)
            && suyo.chars().count() > 1
            && suyo != *nombre
            && !LO_TOCAN.contains(&suyo.as_str());
        if !de_alguien {
            return false;
        }
        otro = true;
    }
    otro
}

/// Separa lo escrito en obra y autor, si al menos una copia los separa.
pub(super) fn separar(copias: &[Copia<'_>], pedido: &Pedido<'_>) -> Option<Firmada> {
    // Si consta qué es, su nombre es el que es.
    if pedido.ficha.is_some_and(|f| !f.nombre.is_empty()) {
        return None;
    }
    let escrito = propias(pedido.consulta);
    if escrito.len() < 2 {
        return None;
    }
    // Cada forma de partirlo en dos y cómo la escribe cada copia. Cuál de las dos firma se decide después, con todas.
    let mut votos: HashMap<Corte, Vec<Forma>> = HashMap::new();
    let que_se_firma =
        |c: &&Copia<'_>| matches!(c.categoria, Category::Music | Category::Libros) && !c.plataforma;
    for c in copias.iter().filter(que_se_firma) {
        let trozos = partes(c.titulo);
        let de_su_ficha = c.autor.filter(|a| toca(&escrito, a)).and_then(|a| {
            let titulo = trozos
                .iter()
                .find(|t| toca(&escrito, t) && !lleva(&propias(t), &propias(a)))?;
            // Lo dice su ficha: vale más que una raya.
            Some((titulo.clone(), a.to_owned(), 3))
        });
        let de_su_nombre = || {
            let suyos: Vec<&String> = trozos.iter().filter(|t| toca(&escrito, t)).collect();
            let [uno, otro] = suyos[..] else { return None };
            // La música se publica con quien la toca delante.
            let delante = c.categoria == Category::Music;
            let (titulo, autor) = if delante { (otro, uno) } else { (uno, otro) };
            Some((titulo.clone(), autor.clone(), 2 * i32::from(delante)))
        };
        let Some((titulo, autor, peso)) = de_su_ficha.or_else(de_su_nombre) else {
            continue;
        };
        let de = |t: &str| -> Vec<String> {
            let suyas = propias(t);
            let comunes = escrito.iter().filter(|p| suyas.contains(p));
            comunes.cloned().collect()
        };
        let (t, a) = (de(&titulo), de(&autor));
        // Entre los dos tienen que decir todo lo escrito, y cada palabra es de uno.
        if t.is_empty() || a.is_empty() || !escrito.iter().all(|p| t.contains(p) != a.contains(p)) {
            continue;
        }
        let (corte, forma) = if t <= a {
            (
                (t, a),
                Forma {
                    izquierda: titulo,
                    derecha: autor,
                    firma_la_derecha: peso,
                },
            )
        } else {
            (
                (a, t),
                Forma {
                    izquierda: autor,
                    derecha: titulo,
                    firma_la_derecha: -peso,
                },
            )
        };
        votos.entry(corte).or_default().push(forma);
    }
    let ((izquierda, derecha), formas) = votos
        .into_iter()
        .max_by(|a, b| a.1.len().cmp(&b.1.len()).then_with(|| b.0.cmp(&a.0)))?;
    let mut firma_la_derecha: i32 = formas.iter().map(|f| f.firma_la_derecha).sum();
    // Quien firma, firma más cosas: su nombre sale también sin el de esta obra. Es solo un indicio, que una pieza
    // conocida la toca mucha gente.
    let mut firma_mas = 0_i32;
    for c in copias.iter().filter(que_se_firma) {
        let dice = propias(c.titulo);
        match (lleva(&dice, &izquierda), lleva(&dice, &derecha)) {
            (false, true) => firma_mas += 1,
            (true, false) => firma_mas -= 1,
            _ => {}
        }
    }
    firma_la_derecha += firma_mas.signum();
    // Y nadie se llama «El» ni «The».
    let con_articulo = |t: &str| {
        let llano = nombre_llano(t);
        super::nombres::sin_articulo(&llano).len() < llano.len()
    };
    if let Some(f) = formas.first() {
        firma_la_derecha += 3 * i32::from(con_articulo(&f.izquierda));
        firma_la_derecha -= 3 * i32::from(con_articulo(&f.derecha));
    }
    let en_orden = |f: Forma| {
        if firma_la_derecha > 0 {
            (f.izquierda, f.derecha)
        } else {
            (f.derecha, f.izquierda)
        }
    };
    // El título más corto es el que menos añade: «Canon in D», y no «Canon in D (remix)».
    let (titulo, autor) = formas
        .into_iter()
        .map(en_orden)
        .min_by_key(|(t, a)| (t.chars().count(), a.chars().count()))?;
    let (titulo_llano, autor_llano) = if firma_la_derecha > 0 {
        (izquierda, derecha)
    } else {
        (derecha, izquierda)
    };
    Some(Firmada {
        titulo,
        autor,
        titulo_llano,
        autor_llano,
    })
}

/// Las palabras escritas, repartidas entre los dos nombres.
type Corte = (Vec<String>, Vec<String>);

/// Cómo escribe una copia los dos nombres.
struct Forma {
    izquierda: String,
    derecha: String,
    /// Cuánto hace pensar que firma la derecha; en contra, si es negativo.
    firma_la_derecha: i32,
}

/// ¿Tiene esa parte algo de lo escrito, y no más cosas que eso?
fn toca(escrito: &[String], parte: &str) -> bool {
    let suyas = propias(parte);
    let comunes = suyas.iter().filter(|p| escrito.contains(p)).count();
    comunes > 0 && comunes * 2 >= suyas.len()
}

impl Firmada {
    /// Qué tiene que ver una copia con ella. `antes` es lo que se deduce de los nombres sin mirar quién la firma.
    pub fn relacion(&self, c: &Copia<'_>, antes: Relacion) -> Relacion {
        if !matches!(c.categoria, Category::Music | Category::Libros) {
            return antes;
        }
        let mut dice = propias(piezas::sin_extension(c.titulo));
        dice.extend(c.autor.iter().flat_map(|a| propias(a)));
        if !lleva(&dice, &self.titulo_llano) {
            // Otra cosa suya: tiene que ver, y no es lo pedido.
            return if lleva(&dice, &self.autor_llano) {
                Relacion::Menciona
            } else {
                Relacion::Ninguna
            };
        }
        if lleva(&dice, &self.autor_llano) {
            return Relacion::Es;
        }
        // Se llama igual y no dice de quién es. Si dice más cosas, son de otra persona o es otra obra.
        let de_mas = dice
            .iter()
            .filter(|p| !self.titulo_llano.contains(p))
            .count();
        if c.autor.is_none() && de_mas == 0 {
            Relacion::Es
        } else {
            Relacion::Menciona
        }
    }
}
