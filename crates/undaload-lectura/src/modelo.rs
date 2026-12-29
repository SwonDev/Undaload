//! Lo que sale de un libro o un documento, sea cual sea su formato.

use serde::{Deserialize, Serialize};

/// Cómo se escribe un trozo de texto. Se suman.
pub mod estilo {
    /// Negrita.
    pub const NEGRITA: u8 = 1;
    /// Cursiva.
    pub const CURSIVA: u8 = 1 << 1;
    /// De máquina de escribir.
    pub const MONO: u8 = 1 << 2;
    /// Subido, como las llamadas a las notas.
    pub const SUBIDO: u8 = 1 << 3;
    /// Bajado.
    pub const BAJADO: u8 = 1 << 4;
    /// Tachado.
    pub const TACHADO: u8 = 1 << 5;
    /// Subrayado.
    pub const SUBRAYADO: u8 = 1 << 6;
}

/// Un libro o un documento que se lee seguido.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Libro {
    /// Cómo se llama, si lo dice.
    pub titulo: Option<String>,
    /// Quién lo escribió.
    pub autores: Vec<String>,
    /// En qué idioma está, en su código: «es», «en-GB».
    pub idioma: Option<String>,
    /// De qué va.
    pub resumen: Option<String>,
    /// Editorial.
    pub editorial: Option<String>,
    /// Cuándo se publicó, como lo escribe.
    pub fecha: Option<String>,
    /// Qué es: «EPUB 3», «Word».
    pub formato: String,
    /// Las partes, en el orden en que se leen.
    pub capitulos: Vec<Capitulo>,
    /// El índice, si lo trae o se puede sacar de los títulos.
    pub indice: Vec<Punto>,
    /// Las imágenes que lleva dentro.
    pub recursos: Vec<Recurso>,
    /// Cuál es la portada.
    pub portada: Option<u32>,
    /// Donde empieza lo que se lee, detrás de licencias y avisos. Lo de antes sigue estando.
    pub comienzo: Sitio,
    /// Se lee de derecha a izquierda.
    pub al_reves: bool,
    /// Lo que se ha dejado fuera por los límites o porque no se entiende.
    pub reparos: Vec<String>,
}

/// Una parte de un libro.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Capitulo {
    /// Lo que trae, en orden.
    pub bloques: Vec<Bloque>,
}

/// Algo que ocupa su propio sitio en la página.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Bloque {
    /// Un párrafo, un título, un punto de una lista…
    Parrafo(Parrafo),
    /// Una imagen, con lo que dice de ella quien no la ve.
    Imagen {
        /// Cuál de [`Libro::recursos`].
        recurso: u32,
        /// Su descripción.
        descripcion: String,
    },
    /// Una tabla.
    Tabla(Vec<Vec<Celda>>),
    /// Una raya que separa.
    Raya,
    /// Un vídeo o un sonido que va dentro del libro.
    Medio(Box<Medio>),
}

/// Lo que se ve o se oye en medio de un libro.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Medio {
    /// Cuál de [`Libro::recursos`].
    pub recurso: u32,
    /// Es un vídeo; si no, un sonido.
    pub video: bool,
    /// La imagen que enseña hasta que se pone en marcha.
    pub foto: Option<u32>,
    /// Sus subtítulos, cuáles son y en qué lengua.
    pub subtitulos: Vec<(u32, String)>,
    /// Cómo se llama, si lo dice.
    pub nombre: String,
}

impl Bloque {
    /// Lo que ocupa en letras, para saber cuánto se lleva leído.
    #[must_use]
    pub fn letras(&self) -> usize {
        match self {
            Self::Parrafo(p) => p.texto.len(),
            Self::Tabla(filas) => filas.iter().map(|f| letras_de_fila(f)).sum(),
            Self::Imagen { .. } | Self::Raya | Self::Medio(_) => 1,
        }
    }

    /// Su texto, si es un párrafo.
    #[must_use]
    pub fn texto(&self) -> Option<&str> {
        match self {
            Self::Parrafo(p) => Some(&p.texto),
            _ => None,
        }
    }
}

/// Lo que ocupa en letras una fila. Vacía también cuenta: así cada una empieza en un sitio distinto de su tabla.
#[must_use]
pub fn letras_de_fila(fila: &[Celda]) -> usize {
    fila.iter().map(|c| c.texto.len()).sum::<usize>().max(1)
}

/// Una casilla de una tabla.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Celda {
    /// Lo que pone.
    pub texto: String,
    /// Es de la cabecera.
    pub cabecera: bool,
    /// Columnas que ocupa.
    pub ancho: u16,
    /// Los enlaces, en orden. Solo los hay en lo que viene de una enciclopedia.
    #[serde(default)]
    pub enlaces: Vec<Enlace>,
}

/// Qué es un párrafo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Clase {
    /// Texto normal.
    #[default]
    Normal,
    /// Un título, del uno al seis.
    Titulo(u8),
    /// Una cita, un epígrafe.
    Cita,
    /// Un punto de una lista: lo hondo que está. Su marca va en [`Parrafo::marca`].
    Punto(u8),
    /// Texto que conserva sus espacios y sus saltos.
    Tal,
    /// Una nota al pie.
    Nota,
    /// Un verso: sin sangrar ni juntar.
    Verso,
}

/// Cómo se arrima.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Alinea {
    /// Como quiera quien lee.
    #[default]
    Suya,
    /// Al centro.
    Centro,
    /// Al final de la línea.
    Final,
}

/// Un párrafo.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Parrafo {
    /// Qué es.
    pub clase: Clase,
    /// Lo que pone.
    pub texto: String,
    /// Los trozos que no van como el resto, en orden y sin pisarse.
    pub tramos: Vec<Tramo>,
    /// Los enlaces, en orden.
    pub enlaces: Vec<Enlace>,
    /// La marca de un punto de una lista: «•», «3.».
    pub marca: Option<String>,
    /// Cómo se arrima.
    pub alinea: Alinea,
    /// Empieza página nueva.
    pub salto: bool,
    /// Va pegado al anterior: el primero tras un título no se sangra.
    pub sin_sangria: bool,
}

/// Un trozo de un párrafo con su manera de escribirse.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tramo {
    /// Desde qué byte.
    pub de: u32,
    /// Hasta qué byte.
    pub a: u32,
    /// Suma de [`estilo`].
    pub estilo: u8,
}

/// Un enlace dentro de un párrafo.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Enlace {
    /// Desde qué byte.
    pub de: u32,
    /// Hasta qué byte.
    pub a: u32,
    /// A dónde va.
    pub destino: Destino,
    /// Llama a una nota: se enseña sin irse de la página.
    pub nota: bool,
}

/// A dónde lleva un enlace.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Destino {
    /// A otro sitio del libro.
    Dentro(Sitio),
    /// A una dirección de Internet. No se abre sin que lo pida la persona.
    Fuera(String),
    /// A otro artículo de la misma enciclopedia, y a cuál de sus apartados.
    Articulo {
        /// Con qué se pide.
        ruta: String,
        /// El nombre del apartado, si no es el principio.
        ancla: Option<String>,
    },
}

/// Un sitio exacto de un libro. No depende de la letra ni de la ventana.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct Sitio {
    /// En qué capítulo.
    pub capitulo: u32,
    /// En cuál de sus bloques.
    pub bloque: u32,
    /// En qué byte de su texto.
    pub byte: u32,
}

/// Una línea del índice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Punto {
    /// Lo que pone.
    pub titulo: String,
    /// Lo hondo que está, desde cero.
    pub nivel: u8,
    /// A dónde lleva.
    pub sitio: Sitio,
}

/// Una imagen que va dentro.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Recurso {
    /// Con qué se pide: su ruta dentro, su número o su clave.
    pub nombre: String,
    /// Lo que mide en píxeles, si lo dice su cabecera.
    pub medida: Option<(u32, u32)>,
}

/// Texto que se enseña tal cual.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Texto {
    /// Lo que pone, con saltos de línea «\n».
    pub contenido: String,
    /// Cómo estaba escrito: «UTF-8», «Windows-1252».
    pub codificacion: String,
    /// La lengua, si es código o configuración: «rust», «toml».
    pub lengua: Option<String>,
    /// Es más largo: se ha dejado el final fuera.
    pub recortado: bool,
}

/// Una hoja de cálculo, o la única tabla de un CSV.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hoja {
    /// Cómo se llama.
    pub nombre: String,
    /// Lo que trae.
    pub tabla: crate::Tabla,
}

impl Libro {
    /// Lo que ocupa en letras hasta el principio de cada capítulo, con el total al final.
    #[must_use]
    pub fn letras(&self) -> Vec<usize> {
        let mut suma = 0;
        let mut hasta = vec![0];
        for c in &self.capitulos {
            suma += c.bloques.iter().map(Bloque::letras).sum::<usize>();
            hasta.push(suma);
        }
        hasta
    }

    /// Los bloques de la nota que empieza en `sitio`: ese y los que le siguen hasta la siguiente nota.
    #[must_use]
    pub fn nota(&self, sitio: Sitio) -> &[Bloque] {
        const SEGUIDOS: usize = 4;
        let Some(c) = self.capitulos.get(sitio.capitulo as usize) else {
            return &[];
        };
        let desde = (sitio.bloque as usize).min(c.bloques.len());
        let resto = &c.bloques[desde..];
        let hasta = resto
            .iter()
            .enumerate()
            .skip(1)
            .find(|(i, b)| {
                *i >= SEGUIDOS
                    || !matches!(b, Bloque::Parrafo(p) if matches!(p.clase, Clase::Nota | Clase::Normal)
                        && !empieza_nota(&p.texto))
            })
            .map_or(resto.len(), |(i, _)| i);
        &resto[..hasta]
    }

    /// Un índice con los títulos, para lo que no trae el suyo.
    pub(crate) fn indice_de_titulos(&mut self) {
        const MAX: usize = 5000;
        for (c, capitulo) in self.capitulos.iter().enumerate() {
            for (b, bloque) in capitulo.bloques.iter().enumerate() {
                if let Bloque::Parrafo(p) = bloque
                    && let Clase::Titulo(n) = p.clase
                    && self.indice.len() < MAX
                {
                    self.indice.push(Punto {
                        titulo: una_linea(&p.texto),
                        nivel: n.saturating_sub(1),
                        sitio: Sitio {
                            capitulo: c as u32,
                            bloque: b as u32,
                            byte: 0,
                        },
                    });
                }
            }
        }
        // Que el más importante empiece al borde, aunque el documento no use el primer nivel.
        let menor = self.indice.iter().map(|p| p.nivel).min().unwrap_or(0);
        for p in &mut self.indice {
            p.nivel -= menor;
        }
    }

    /// Apunta dónde empieza el libro: donde él mismo dice o, si es de Gutenberg, detrás de su licencia.
    pub(crate) fn buscar_comienzo(&mut self, dicho: Option<Sitio>) {
        let suyo = dicho.unwrap_or_default();
        let comienzo = self.tras_la_licencia().map_or(suyo, |s| s.max(suyo));
        let letras = self.letras();
        let total = letras.last().copied().unwrap_or(0);
        let antes = letras
            .get(comienzo.capitulo as usize)
            .copied()
            .unwrap_or(total);
        // Una guía mal hecha puede señalar al final. En un libro corto la licencia es casi todo.
        let lejos = dicho.is_some() && comienzo == suyo && antes * 3 > total;
        if lejos {
            return;
        }
        self.comienzo = comienzo;
        // Lo que venga detrás de la licencia empieza página.
        let suyo = self
            .capitulos
            .get_mut(comienzo.capitulo as usize)
            .and_then(|c| c.bloques.get_mut(comienzo.bloque as usize));
        if comienzo.bloque > 0
            && let Some(Bloque::Parrafo(p)) = suyo
        {
            p.salto = true;
        }
    }

    /// Lo que sigue a «*** START OF THE PROJECT GUTENBERG EBOOK … ***», que va en los primeros párrafos.
    fn tras_la_licencia(&self) -> Option<Sitio> {
        const MIRADOS: usize = 400;
        let bloques = self.capitulos.iter().enumerate().flat_map(|(c, capitulo)| {
            capitulo
                .bloques
                .iter()
                .enumerate()
                .map(move |(b, bloque)| (c, b, bloque))
        });
        let (c, b, _) = bloques.take(MIRADOS).find(|(_, _, bloque)| {
            bloque.texto().is_some_and(|t| {
                let t = t.trim_start();
                t.starts_with("***") && {
                    let t = t.to_ascii_uppercase();
                    t.contains("START OF") && t.contains("PROJECT GUTENBERG")
                }
            })
        })?;
        let (capitulo, bloque) = if b + 1 < self.capitulos[c].bloques.len() {
            (c, b + 1)
        } else if c + 1 < self.capitulos.len() {
            (c + 1, 0)
        } else {
            return None;
        };
        Some(Sitio {
            capitulo: capitulo as u32,
            bloque: bloque as u32,
            byte: 0,
        })
    }

    pub(crate) fn vacio(&self) -> bool {
        self.capitulos.iter().all(|c| c.bloques.is_empty())
    }
}

/// «12. », «[3]», «*»: así empieza la siguiente nota de una lista.
fn empieza_nota(texto: &str) -> bool {
    let t = texto.trim_start().trim_start_matches(['[', '(']);
    let numeros = t.chars().take_while(char::is_ascii_digit).count();
    (1..=4).contains(&numeros) && t[numeros..].starts_with(['.', ']', ')', ' ', '\u{a0}'])
        || texto.starts_with('*')
}

/// En una sola línea y sin espacios de más.
pub(crate) fn una_linea(texto: &str) -> String {
    let mut limpio = String::with_capacity(texto.len());
    for palabra in texto.split_whitespace() {
        if !limpio.is_empty() {
            limpio.push(' ');
        }
        limpio.push_str(palabra);
    }
    limpio
}
