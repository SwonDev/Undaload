//! Markdown, con las tablas, las casillas y las notas de GitHub.

use rune_markdown::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

use crate::css::Hojas;
use crate::html::{self, Entorno};
use crate::modelo::{Alinea, Clase, Libro, estilo};
use crate::obra::Obra;
use crate::{Res, texto};

pub(crate) fn leer(contenido: &str) -> Res<Libro> {
    let mut libro = Libro {
        formato: "Markdown".to_owned(),
        ..Libro::default()
    };
    let contenido = sin_portadilla(contenido, &mut libro);
    let mut m = Montaje::default();
    let mut suelto = String::new();
    for evento in Parser::new_ext(contenido, opciones()) {
        // El HTML que lleve se junta y se lee con el mismo cuidado que una página.
        if let Event::Html(h) | Event::InlineHtml(h) = &evento {
            suelto.push_str(h);
            continue;
        }
        if !suelto.is_empty() {
            m.html(&std::mem::take(&mut suelto));
        }
        m.poner(evento);
    }
    m.html(&suelto);
    texto::un_capitulo(&mut libro, m.obra)?;
    if libro.titulo.is_none() {
        libro.titulo = libro
            .indice
            .first()
            .filter(|p| p.nivel == 0)
            .map(|p| p.titulo.clone());
    }
    Ok(libro)
}

/// Todo menos las comillas y las rayas automáticas: se enseña lo que está escrito.
fn opciones() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_HEADING_ATTRIBUTES
        | Options::ENABLE_MATH
        | Options::ENABLE_GFM
}

/// Lo que algunos llevan delante entre dos «---»: datos para programas, no texto.
fn sin_portadilla<'a>(contenido: &'a str, libro: &mut Libro) -> &'a str {
    let Some(resto) = contenido.strip_prefix("---\n") else {
        return contenido;
    };
    let Some(fin) = resto.find("\n---\n") else {
        return contenido;
    };
    for linea in resto[..fin].lines() {
        if let Some(titulo) = linea.strip_prefix("title:") {
            libro.titulo = Some(titulo.trim().trim_matches(['"', '\'']).to_owned());
        }
    }
    &resto[fin + 5..]
}

#[derive(Default)]
struct Montaje {
    obra: Obra,
    como: Vec<u8>,
    listas: Vec<Option<u64>>,
    citas: usize,
    enlaces: Vec<(u32, String)>,
    imagen: Option<String>,
    en_codigo: bool,
    en_nota: bool,
    en_cabecera: bool,
}

impl Montaje {
    fn estilo(&self) -> u8 {
        self.como.iter().fold(0, |a, b| a | b)
    }

    fn clase(&self) -> Clase {
        if self.en_nota {
            Clase::Nota
        } else if let Some(hondo) = self.listas.len().checked_sub(1) {
            Clase::Punto(hondo.min(7) as u8)
        } else if self.citas > 0 {
            Clase::Cita
        } else {
            Clase::Normal
        }
    }

    fn html(&mut self, marcado: &str) {
        if marcado.trim().is_empty() {
            return;
        }
        let mut imagen = |_: &str| None;
        html::leer(
            marcado,
            &mut Entorno {
                hojas: &Hojas::default(),
                imagen: &mut imagen,
                dibujo: None,
                medio: None,
            },
            &mut self.obra,
        );
    }

    fn escribir(&mut self, texto: &str, mas: u8) {
        if let Some(descripcion) = &mut self.imagen {
            descripcion.push_str(texto);
        } else {
            self.obra
                .escribir(texto, self.estilo() | mas, self.en_codigo);
        }
    }

    fn poner(&mut self, evento: Event<'_>) {
        match evento {
            Event::Start(tag) => self.abrir(tag),
            Event::End(tag) => self.cerrar(tag),
            Event::Text(t) => self.escribir(&t, 0),
            Event::Code(t) => self.escribir(&t, estilo::MONO),
            Event::InlineMath(t) | Event::DisplayMath(t) => self.escribir(&t, estilo::MONO),
            Event::SoftBreak => self.escribir(" ", 0),
            Event::HardBreak => self.obra.linea(),
            Event::Rule => self.obra.raya(),
            Event::TaskListMarker(hecha) => {
                self.obra.marca(if hecha { "☑" } else { "☐" }.to_owned());
            }
            Event::FootnoteReference(nombre) => {
                let de = self.obra.aqui();
                self.escribir(&nombre, estilo::SUBIDO);
                self.obra.enlace(de, format!("#nota-{nombre}"), true);
            }
            Event::Html(_) | Event::InlineHtml(_) => {}
        }
    }

    fn abrir(&mut self, tag: Tag<'_>) {
        match tag {
            Tag::Paragraph => self.obra.como(self.clase(), Alinea::Suya),
            Tag::Heading { level, .. } => {
                self.obra.cortar();
                self.obra.como(Clase::Titulo(level as u8), Alinea::Suya);
            }
            Tag::BlockQuote(_) => {
                self.obra.cortar();
                self.citas += 1;
            }
            Tag::CodeBlock(clase) => {
                self.obra.cortar();
                self.obra.como(Clase::Tal, Alinea::Suya);
                self.en_codigo = true;
                if let CodeBlockKind::Fenced(lengua) = clase
                    && let Some(lengua) = lengua.split([' ', ',']).next()
                    && !lengua.is_empty()
                {
                    self.obra.marca(lengua.to_owned());
                }
            }
            Tag::List(desde) => {
                self.obra.cortar();
                self.listas.push(desde);
            }
            Tag::Item => {
                self.obra.cortar();
                let hondo = self.listas.len().saturating_sub(1);
                self.obra.como(self.clase(), Alinea::Suya);
                let marca = match self.listas.last_mut() {
                    Some(Some(n)) => {
                        let marca = format!("{n}.");
                        *n = n.saturating_add(1);
                        marca
                    }
                    _ => ["•", "◦", "▪"][hondo % 3].to_owned(),
                };
                self.obra.marca(marca);
            }
            Tag::FootnoteDefinition(nombre) => {
                self.obra.cortar();
                self.obra.ancla(format!("nota-{nombre}"));
                self.en_nota = true;
                self.obra.como(Clase::Nota, Alinea::Suya);
                self.obra.marca(format!("{nombre}."));
            }
            Tag::Table(_) => self.obra.abrir_tabla(),
            Tag::TableHead => {
                self.en_cabecera = true;
                self.obra.fila();
            }
            Tag::TableRow => self.obra.fila(),
            Tag::TableCell => self.obra.abrir_celda(self.en_cabecera, 1),
            Tag::Emphasis => self.como.push(estilo::CURSIVA),
            Tag::Strong => self.como.push(estilo::NEGRITA),
            Tag::Strikethrough => self.como.push(estilo::TACHADO),
            Tag::Link { dest_url, .. } => {
                self.enlaces.push((self.obra.aqui(), dest_url.into_owned()));
            }
            // La imagen está fuera del archivo: queda lo que dice que es.
            Tag::Image { .. } => self.imagen = Some(String::new()),
            _ => {}
        }
    }

    fn cerrar(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph | TagEnd::Item => self.obra.cortar(),
            TagEnd::Heading(_) => {
                // Los enlaces de GitHub a un título van a su texto en minúsculas y con guiones.
                let bloque = self.obra.bloques.len();
                self.obra.cortar();
                if let Some(crate::Bloque::Parrafo(p)) = self.obra.bloques.get(bloque) {
                    let ancla = de_titulo(&p.texto);
                    self.obra.anclas.push(crate::obra::Ancla {
                        nombre: ancla,
                        bloque: bloque as u32,
                        byte: 0,
                    });
                }
            }
            TagEnd::BlockQuote(_) => {
                self.obra.cortar();
                self.citas = self.citas.saturating_sub(1);
            }
            TagEnd::CodeBlock => {
                self.obra.cortar();
                self.en_codigo = false;
            }
            TagEnd::List(_) => {
                self.obra.cortar();
                self.listas.pop();
            }
            TagEnd::FootnoteDefinition => {
                self.obra.cortar();
                self.en_nota = false;
            }
            TagEnd::Table => self.obra.cerrar_tabla(),
            TagEnd::TableHead => self.en_cabecera = false,
            TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough => {
                self.como.pop();
            }
            TagEnd::Link => {
                if let Some((de, destino)) = self.enlaces.pop() {
                    self.obra.enlace(de, destino, false);
                }
            }
            TagEnd::Image => {
                let dicho = self.imagen.take().unwrap_or_default();
                let dicho = if dicho.is_empty() {
                    t!("[imagen]").to_owned()
                } else {
                    tf!("[imagen: {dicho}]")
                };
                self.escribir(&dicho, estilo::CURSIVA);
            }
            _ => {}
        }
    }
}

fn de_titulo(texto: &str) -> String {
    texto
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            ' ' | '-' => Some('-'),
            c if c.is_alphanumeric() || c == '_' => Some(c),
            _ => None,
        })
        .collect()
}
