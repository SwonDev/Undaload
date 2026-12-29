//! Lo que deja quien lee: señales, subrayados y notas. Se guardan con el libro, aguantan que se cambie la letra
//! y se pueden llevar a un archivo.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use undaload_engines::taller::lectura::{Libro, Punto, Sitio};

use super::reanclar::{Alrededor, Obra};

/// Una señal en una página.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Senal {
    pub sitio: Sitio,
    /// Las primeras palabras de donde está.
    pub dice: String,
    pub cuando: i64,
    #[serde(default)]
    pub alrededor: Option<Alrededor>,
}

/// De qué color se subraya.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Rotulador {
    #[default]
    Agua,
    Sol,
    Coral,
    Violeta,
}

impl Rotulador {
    pub const TODOS: [Self; 4] = [Self::Agua, Self::Sol, Self::Coral, Self::Violeta];

    pub fn nombre(self) -> &'static str {
        match self {
            Self::Agua => t!("Agua"),
            Self::Sol => t!("Sol"),
            Self::Coral => t!("Coral"),
            Self::Violeta => t!("Violeta"),
        }
    }

    /// En rojo, verde y azul.
    pub fn color(self) -> [u8; 3] {
        match self {
            Self::Agua => [46, 196, 178],
            Self::Sol => [245, 190, 60],
            Self::Coral => [255, 128, 118],
            Self::Violeta => [167, 128, 240],
        }
    }
}

/// Un trozo subrayado, con su nota si la tiene.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Subrayado {
    pub de: Sitio,
    /// Hasta aquí, sin incluirlo.
    pub a: Sitio,
    pub color: Rotulador,
    pub dice: String,
    pub nota: String,
    pub cuando: i64,
    /// Con qué se encuentra en otra edición.
    #[serde(default)]
    pub alrededor: Option<Alrededor>,
    /// Se trajo de otra app, y cuál era. Deja de constar en cuanto se retoca.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vino: Option<i64>,
}

/// Lo de un libro.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Apuntes {
    pub senales: Vec<Senal>,
    /// Por orden, y sin pisarse.
    pub subrayados: Vec<Subrayado>,
    /// Lo que se apuntó en otra edición y en esta no está. Se conserva con lo que decía.
    pub sueltos: Vec<Subrayado>,
    /// De qué libro son.
    pub obra: Option<Obra>,
    /// Vinieron de otra edición: aunque se quiten todos, no se vuelven a traer.
    pub traidos: bool,
    /// Cuántos se han quedado sin sitio y aún no se ha dicho.
    pub por_avisar: usize,
    /// Cómo se llama el libro, de quién es y dónde estaba su archivo: para enseñarlos con los de los demás.
    pub titulo: Option<String>,
    pub autor: Option<String>,
    pub ruta: Option<PathBuf>,
    /// Por dónde se iba en otra app, de cero a uno: para abrirlo por ahí la primera vez.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parte: Option<f32>,
}

impl Apuntes {
    /// No hay nada que guardar.
    pub fn vacio(&self) -> bool {
        self.sin_nada() && !self.traidos
    }

    /// No hay nada que enseñar.
    pub fn sin_nada(&self) -> bool {
        self.senales.is_empty() && self.subrayados.is_empty() && self.sueltos.is_empty()
    }

    /// Subraya un trozo. Lo que ya hubiera debajo se junta con él, y sus notas no se pierden.
    pub fn subrayar(&mut self, nuevo: Subrayado, libro: &Libro) -> usize {
        let mut suma = nuevo;
        self.subrayados.retain(|s| {
            if s.a <= suma.de || s.de >= suma.a {
                return true;
            }
            // Junto a uno propio, ya no es solo lo que se trajo.
            suma.vino = suma.vino.and(s.vino);
            suma.de = suma.de.min(s.de);
            suma.a = suma.a.max(s.a);
            if !s.nota.is_empty() {
                if !suma.nota.is_empty() {
                    suma.nota.insert(0, '\n');
                }
                suma.nota.insert_str(0, &s.nota);
            }
            false
        });
        suma.dice = entre(libro, suma.de, suma.a);
        suma.alrededor = Some(Alrededor::de(libro, suma.de, suma.a));
        let donde = self.subrayados.partition_point(|s| s.de < suma.de);
        self.subrayados.insert(donde, suma);
        donde
    }
}

/// El texto que va de un sitio a otro, con los párrafos separados.
pub(crate) fn entre(libro: &Libro, de: Sitio, a: Sitio) -> String {
    let mut dice = String::new();
    for c in de.capitulo..=a.capitulo {
        let Some(capitulo) = libro.capitulos.get(c as usize) else {
            break;
        };
        for (b, bloque) in capitulo.bloques.iter().enumerate() {
            let aqui = |byte: usize| Sitio {
                capitulo: c,
                bloque: b as u32,
                byte: byte as u32,
            };
            let Some(texto) = bloque.texto() else {
                continue;
            };
            if aqui(texto.len()) <= de || aqui(0) >= a {
                continue;
            }
            let desde = if aqui(0) < de { de.byte as usize } else { 0 };
            let hasta = if aqui(texto.len()) > a {
                a.byte as usize
            } else {
                texto.len()
            };
            let (desde, hasta) = (
                texto.floor_char_boundary(desde),
                texto.floor_char_boundary(hasta),
            );
            if desde < hasta {
                if !dice.is_empty() {
                    dice.push('\n');
                }
                dice.push_str(&texto[desde..hasta]);
            }
        }
    }
    dice
}

/// Dónde estamos, por el índice.
pub(crate) fn capitulo_de(indice: &[Punto], s: Sitio) -> Option<usize> {
    // El índice va casi siempre en orden, pero no es obligatorio.
    indice
        .iter()
        .enumerate()
        .filter(|(_, p)| p.sitio <= s)
        .max_by_key(|(i, p)| (p.sitio, *i))
        .map(|(i, _)| i)
}

/// Lo seleccionado como se cita: entre comillas, con de quién es y de dónde sale.
pub(crate) fn cita(dice: &str, autores: &[String], titulo: &str, donde: Option<&str>) -> String {
    let dice = dice.trim();
    // Unas comillas dentro de otras cambian de forma.
    let dentro = dice.replace('«', "“").replace('»', "”");
    let quien = match autores {
        [] => None,
        [uno] => Some(uno.clone()),
        [uno, dos] => Some(tf!("{uno} y {dos}")),
        [uno, ..] => Some(tf!("{uno} y otros")),
    };
    let de_donde: Vec<&str> = [quien.as_deref(), Some(titulo), donde]
        .into_iter()
        .flatten()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .collect();
    tf!("«{dentro}»\n— {}", de_donde.join(", "))
}

/// Todo en Markdown, para llevárselo.
pub(crate) fn en_markdown(titulo: &str, libro: &Libro, a: &Apuntes) -> String {
    let mut sale = format!("# {titulo}\n");
    if !libro.autores.is_empty() {
        sale.push_str(&format!("\n{}\n", libro.autores.join(", ")));
    }
    let donde = |s: Sitio| {
        capitulo_de(&libro.indice, s).map_or_else(
            || tf!("Parte {}", s.capitulo + 1),
            |i| libro.indice[i].titulo.clone(),
        )
    };
    let mut va = String::new();
    for s in &a.subrayados {
        let suyo = donde(s.de);
        if suyo != va {
            sale.push_str(&format!("\n## {suyo}\n"));
            va = suyo;
        }
        sale.push('\n');
        for linea in s.dice.lines() {
            sale.push_str(&format!("> {linea}\n"));
        }
        if !s.nota.is_empty() {
            sale.push_str(&format!("\n{}\n", s.nota));
        }
    }
    if !a.senales.is_empty() {
        sale.push_str("\n## Señales\n\n");
        for s in &a.senales {
            sale.push_str(&format!("- {}: {}\n", donde(s.sitio), s.dice));
        }
    }
    if !a.sueltos.is_empty() {
        sale.push_str(t!("\n## No están en esta edición\n"));
        for s in &a.sueltos {
            sale.push('\n');
            for linea in s.dice.lines() {
                sale.push_str(&format!("> {linea}\n"));
            }
            if !s.nota.is_empty() {
                sale.push_str(&format!("\n{}\n", s.nota));
            }
        }
    }
    sale
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use undaload_engines::taller::lectura::{Bloque, Capitulo, Parrafo};

    fn libro() -> Libro {
        let p = |t: &str| {
            Bloque::Parrafo(Parrafo {
                texto: t.to_owned(),
                ..Parrafo::default()
            })
        };
        Libro {
            autores: vec!["Ana".into()],
            capitulos: vec![
                Capitulo {
                    bloques: vec![p("Año uno"), Bloque::Raya, p("La mar en calma")],
                },
                Capitulo {
                    bloques: vec![p("Fin")],
                },
            ],
            indice: vec![Punto {
                titulo: "Uno".into(),
                nivel: 0,
                sitio: Sitio::default(),
            }],
            ..Libro::default()
        }
    }

    fn en(capitulo: u32, bloque: u32, byte: u32) -> Sitio {
        Sitio {
            capitulo,
            bloque,
            byte,
        }
    }

    fn raya(de: Sitio, a: Sitio, nota: &str) -> Subrayado {
        Subrayado {
            de,
            a,
            color: Rotulador::Agua,
            dice: String::new(),
            nota: nota.into(),
            cuando: 0,
            alrededor: None,
            vino: None,
        }
    }

    #[test]
    fn una_cita_lleva_de_quien_es_y_de_donde_sale() {
        let suyos = ["Ana Ría".to_owned(), "Leo Mar".to_owned(), "Eva".to_owned()];
        assert_eq!(
            cita(
                " Dijo «no» y se fue. ",
                &suyos[..1],
                "El faro",
                Some("Capítulo I")
            ),
            "«Dijo “no” y se fue.»\n— Ana Ría, El faro, Capítulo I"
        );
        assert_eq!(
            cita("a", &suyos[..2], "F", None),
            "«a»\n— Ana Ría y Leo Mar, F"
        );
        assert_eq!(
            cita("a", &suyos, "F", Some("")),
            "«a»\n— Ana Ría y otros, F"
        );
        assert_eq!(cita("a", &[], "F", Some("p. 3")), "«a»\n— F, p. 3");
    }

    #[test]
    fn dos_que_se_pisan_son_uno_con_las_dos_notas() {
        let l = libro();
        let mut a = Apuntes::default();
        a.subrayar(raya(en(0, 2, 3), en(0, 2, 6), "una"), &l);
        a.subrayar(raya(en(1, 0, 0), en(1, 0, 3), ""), &l);
        assert_eq!(a.subrayados[0].dice, "mar");
        let i = a.subrayar(raya(en(0, 0, 5), en(0, 2, 5), "dos"), &l);
        assert_eq!((i, a.subrayados.len()), (0, 2));
        assert_eq!(a.subrayados[0].dice, "uno\nLa mar");
        assert_eq!(a.subrayados[0].nota, "una\ndos");
        // Un sitio que cae en medio de una letra no rompe nada.
        assert_eq!(entre(&l, en(0, 0, 2), en(0, 0, 4)), "ñ".to_owned() + "o");
        a.senales.push(Senal {
            sitio: en(1, 0, 0),
            dice: "Fin".into(),
            cuando: 0,
            alrededor: None,
        });
        let md = en_markdown("El faro", &l, &a);
        assert!(
            md.contains("# El faro\n\nAna\n\n## Uno\n\n> uno\n> La mar\n\nuna\ndos\n"),
            "{md}"
        );
        assert!(md.ends_with("## Señales\n\n- Uno: Fin\n"));
    }
}
