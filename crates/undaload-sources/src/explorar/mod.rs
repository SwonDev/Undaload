//! Explorar: mirar qué modelos hay sin saber qué se busca, con [`huggingface`] y [`civitai`] juntos.
//!
//! Solo funciones puras: qué se pregunta a cada sitio y cómo se lee lo que contesta. Los dos acaban en la
//! misma [`Tarjeta`], que es lo que enseña la rejilla, y en la misma [`Ficha`], que es lo que se ve al
//! abrirla. Lo que un sitio marca como de menores o de personas reales no llega a salir de aquí, y lo de
//! adultos solo si se ha elegido esa clase o que vaya con todo lo demás.

pub mod cabe;
pub mod civitai;
pub mod cuenta;
pub mod huggingface;
pub mod licencia;
pub mod plan;

use crate::cuentas::Sitio;
use crate::veto;

pub use cabe::{Encaje, Equipo};
pub use licencia::Licencia;
pub use plan::{Archivo, Opcion, Pareja, Pieza, Ruido};

/// Lo que se pide de cada sitio en una página.
pub const POR_PAGINA: usize = 24;

/// Clases de modelo, como las busca la persona.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Clase {
    /// De todo.
    #[default]
    Todo,
    /// Conversar y escribir.
    Chat,
    /// Hacer imágenes.
    Imagen,
    /// Hacer vídeo.
    Video,
    /// Pasar voz a texto.
    Transcribir,
    /// Leer en voz alta.
    Voz,
    /// Hacer música y sonidos.
    Musica,
    /// Hacer objetos en 3D.
    TresD,
    /// Añadidos que cambian el estilo de otro modelo.
    Lora,
    /// Guías para la postura o el contorno de una imagen.
    ControlNet,
    /// La pieza que pasa los números a imagen.
    Vae,
    /// Ampliar imágenes.
    Ampliar,
    /// Para adultos.
    Adultos,
}

impl Clase {
    /// Todas, en el orden en que se enseñan.
    pub const TODAS: [Self; 13] = [
        Self::Todo,
        Self::Chat,
        Self::Imagen,
        Self::Video,
        Self::Transcribir,
        Self::Voz,
        Self::Musica,
        Self::TresD,
        Self::Lora,
        Self::ControlNet,
        Self::Vae,
        Self::Ampliar,
        Self::Adultos,
    ];

    /// Cómo se llama en la fila de clases.
    #[must_use]
    pub fn nombre(self) -> &'static str {
        match self {
            Self::Todo => t!("Todo"),
            Self::Chat => t!("Chat"),
            Self::Imagen => t!("Imagen"),
            Self::Video => t!("Vídeo"),
            Self::Transcribir => t!("Transcribir"),
            Self::Voz => t!("Voz"),
            Self::Musica => t!("Música"),
            Self::TresD => "3D",
            Self::Lora => "LoRA",
            Self::ControlNet => "ControlNet",
            Self::Vae => "VAE",
            Self::Ampliar => t!("Ampliar"; "una imagen, con IA"),
            Self::Adultos => t!("Adultos"),
        }
    }

    /// Qué hace, dicho a alguien que no sabe de esto.
    #[must_use]
    pub fn que_hace(self) -> &'static str {
        match self {
            Self::Todo => t!("Un modelo de IA que funciona en tu Mac"),
            Self::Chat => t!("Conversa, escribe y responde preguntas"),
            Self::Imagen => t!("Hace imágenes a partir de lo que le escribas"),
            Self::Video => t!("Hace vídeos cortos a partir de un texto o de una imagen"),
            Self::Transcribir => t!("Escucha una grabación y la pasa a texto"),
            Self::Voz => t!("Lee un texto en voz alta"),
            Self::Musica => t!("Hace música o sonidos a partir de lo que le escribas"),
            Self::TresD => t!("Hace un objeto en 3D a partir de una imagen o un texto"),
            Self::Lora => {
                t!("Un añadido: le da un estilo o un tema a otro modelo, y no funciona solo")
            }
            Self::ControlNet => {
                t!("Una guía: la imagen sigue la postura, el contorno o la profundidad de otra")
            }
            Self::Vae => {
                t!("Una pieza de los modelos de imagen: afecta al color y al detalle fino")
            }
            Self::Ampliar => t!("Agranda imágenes sin que se vean borrosas"),
            Self::Adultos => t!("Contenido para adultos"),
        }
    }

    /// ¿Es un complemento que necesita otro modelo?
    #[must_use]
    pub fn es_complemento(self) -> bool {
        matches!(self, Self::Lora | Self::ControlNet | Self::Vae)
    }
}

/// Por dónde se empieza a mirar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Orden {
    /// Lo que más se está usando estos días.
    #[default]
    Destacados,
    /// Lo publicado hace poco.
    Nuevos,
    /// Lo que más se ha bajado.
    MasBajados,
}

impl Orden {
    /// Todos.
    pub const TODOS: [Self; 3] = [Self::Destacados, Self::Nuevos, Self::MasBajados];
    /// Sus nombres.
    pub const NOMBRES: [&'static str; 3] = ["Destacados", "Nuevos", "Más descargados"];
}

/// Una familia de modelos: los que salen del mismo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Familia {
    /// Cómo se llama.
    pub nombre: &'static str,
    /// Con qué palabra se la encuentra en Hugging Face.
    hf: &'static str,
    /// Cómo llama Civitai a sus bases.
    civitai: &'static [&'static str],
    /// En qué clases tiene sentido.
    clases: &'static [Clase],
}

const DE_IMAGEN: &[Clase] = &[Clase::Imagen, Clase::Lora, Clase::ControlNet, Clase::Vae];
const DE_VIDEO: &[Clase] = &[Clase::Video, Clase::Lora];

/// Las que se ofrecen para filtrar.
pub const FAMILIAS: [Familia; 26] = [
    Familia {
        nombre: "Qwen",
        hf: "qwen",
        civitai: &[],
        clases: &[Clase::Chat],
    },
    Familia {
        nombre: "Llama",
        hf: "llama",
        civitai: &[],
        clases: &[Clase::Chat],
    },
    Familia {
        nombre: "Gemma",
        hf: "gemma",
        civitai: &[],
        clases: &[Clase::Chat],
    },
    Familia {
        nombre: "Mistral",
        hf: "mistral",
        civitai: &[],
        clases: &[Clase::Chat],
    },
    Familia {
        nombre: "DeepSeek",
        hf: "deepseek",
        civitai: &[],
        clases: &[Clase::Chat],
    },
    Familia {
        nombre: "gpt-oss",
        hf: "gpt-oss",
        civitai: &[],
        clases: &[Clase::Chat],
    },
    Familia {
        nombre: "GLM",
        hf: "glm",
        civitai: &[],
        clases: &[Clase::Chat],
    },
    Familia {
        nombre: "Phi",
        hf: "phi",
        civitai: &[],
        clases: &[Clase::Chat],
    },
    Familia {
        nombre: "FLUX",
        hf: "flux",
        civitai: &[
            "Flux.1 D",
            "Flux.1 S",
            "Flux.1 Krea",
            "Flux.1 Kontext",
            "Flux.2 D",
            "Flux.2 Klein 9B",
            "Flux.2 Klein 9B-base",
            "Flux.2 Klein 4B",
            "Flux.2 Klein 4B-base",
            "Flux.3",
            "Flux.3 Klein",
            "Flux.3 Klein-base",
        ],
        clases: DE_IMAGEN,
    },
    Familia {
        nombre: "SDXL",
        hf: "sdxl",
        civitai: &["SDXL 1.0", "SDXL Lightning", "SDXL Hyper"],
        clases: DE_IMAGEN,
    },
    Familia {
        nombre: "SD 1.5",
        hf: "sd15",
        civitai: &["SD 1.5", "SD 1.5 LCM", "SD 1.5 Hyper"],
        clases: DE_IMAGEN,
    },
    Familia {
        nombre: "Illustrious",
        hf: "illustrious",
        civitai: &["Illustrious"],
        clases: DE_IMAGEN,
    },
    Familia {
        nombre: "Pony",
        hf: "pony",
        civitai: &["Pony", "Pony V7"],
        clases: DE_IMAGEN,
    },
    Familia {
        nombre: "Anima",
        hf: "anima",
        civitai: &["Anima", "Anima Turbo"],
        clases: DE_IMAGEN,
    },
    Familia {
        nombre: "Qwen Image",
        hf: "qwen-image",
        civitai: &["Qwen", "Qwen 2", "Qwen 2.1", "Qwen 2.1 Turbo"],
        clases: DE_IMAGEN,
    },
    Familia {
        nombre: "Z-Image",
        hf: "z-image",
        civitai: &["ZImageTurbo", "ZImageBase"],
        clases: DE_IMAGEN,
    },
    Familia {
        nombre: "Krea",
        hf: "krea",
        civitai: &["Krea 2", "Krea 2 Turbo"],
        clases: DE_IMAGEN,
    },
    Familia {
        nombre: "Wan",
        hf: "wan",
        civitai: &[
            "Wan Video 1.3B t2v",
            "Wan Video 14B t2v",
            "Wan Video 14B i2v 480p",
            "Wan Video 14B i2v 720p",
            "Wan Video 2.2 TI2V-5B",
            "Wan Video 2.2 I2V-A14B",
            "Wan Video 2.2 T2V-A14B",
            "Wan Video 2.5 T2V",
            "Wan Video 2.5 I2V",
            "Wan Video 2.7",
            "Wan Video 3.0",
        ],
        clases: DE_VIDEO,
    },
    Familia {
        nombre: "LTX",
        hf: "ltx",
        civitai: &["LTXV", "LTXV2", "LTXV 2.3", "LTXV 2.5"],
        clases: DE_VIDEO,
    },
    Familia {
        nombre: "Hunyuan Video",
        hf: "hunyuanvideo",
        civitai: &["Hunyuan Video"],
        clases: DE_VIDEO,
    },
    Familia {
        nombre: "Whisper",
        hf: "whisper",
        civitai: &[],
        clases: &[Clase::Transcribir],
    },
    Familia {
        nombre: "Parakeet",
        hf: "parakeet",
        civitai: &[],
        clases: &[Clase::Transcribir],
    },
    Familia {
        nombre: "Kokoro",
        hf: "kokoro",
        civitai: &[],
        clases: &[Clase::Voz],
    },
    Familia {
        nombre: "Qwen TTS",
        hf: "qwen3-tts",
        civitai: &[],
        clases: &[Clase::Voz],
    },
    Familia {
        nombre: "ACE-Step",
        hf: "ace-step",
        civitai: &["ACE Audio"],
        clases: &[Clase::Musica],
    },
    Familia {
        nombre: "Hunyuan 3D",
        hf: "hunyuan3d",
        civitai: &[],
        clases: &[Clase::TresD],
    },
];

/// Las familias entre las que se elige en una clase.
pub fn familias(clase: Clase) -> impl Iterator<Item = &'static Familia> {
    FAMILIAS.iter().filter(move |f| f.clases.contains(&clase))
}

/// Las bases con las que Civitai marca lo que hace vídeo.
fn bases_de_video() -> impl Iterator<Item = &'static str> {
    FAMILIAS
        .iter()
        .filter(|f| f.clases.contains(&Clase::Video))
        .flat_map(|f| f.civitai.iter().copied())
        .chain(["CogVideoX", "HappyWan", "Mochi", "Flux 3 Video"])
}

/// Las bases con las que Civitai marca lo que hace música.
const BASES_DE_MUSICA: [&str; 4] = ["ACE Audio", "MiniMax Music 3", "YuE2", "Sonilo"];

/// Qué se quiere ver.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filtros {
    /// De qué clase.
    pub clase: Clase,
    /// Por dónde se empieza.
    pub orden: Orden,
    /// De qué familia, por su nombre.
    pub familia: Option<&'static str>,
    /// Palabras.
    pub texto: String,
    /// Solo lo que publica alguien, y en qué sitio.
    pub autor: Option<(Sitio, String)>,
    /// Solo lo que cabe en este Mac, si se sabe cuánta memoria tiene.
    pub cabe: Option<Equipo>,
    /// Lo de adultos va también entre lo de las demás clases.
    pub con_adultos: bool,
    /// Lo de Civitai sale entero, sin mirar lo anterior: ha puesto su cuenta para eso.
    pub civitai_entero: bool,
}

impl Filtros {
    /// La familia elegida.
    #[must_use]
    pub fn de_familia(&self) -> Option<&'static Familia> {
        let nombre = self.familia?;
        FAMILIAS.iter().find(|f| f.nombre == nombre)
    }

    /// El autor por el que se pregunta en ese sitio: `Err` si se busca lo de alguien que es de otro.
    fn de_quien(&self, sitio: Sitio) -> Result<Option<&str>, ()> {
        match &self.autor {
            None => Ok(None),
            Some((suyo, autor)) if *suyo == sitio && !autor.is_empty() => Ok(Some(autor)),
            Some(_) => Err(()),
        }
    }

    /// ¿Hay que enseñar esta tarjeta?
    #[must_use]
    pub fn deja_pasar(&self, t: &Tarjeta) -> bool {
        // En la clase de adultos solo lo de adultos, y en las demás, nada de eso si no se ha elegido o es de Civitai.
        let en_su_clase = self.clase == Clase::Adultos;
        let mezclado = self.con_adultos || self.civitai_entero && t.sitio == Sitio::Civitai;
        (t.adultos == en_su_clase || mezclado && !en_su_clase)
            && self
                .cabe
                .is_none_or(|equipo| !matches!(t.encaje(equipo), Encaje::No))
    }
}

/// Por dónde se sigue preguntando a un sitio.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sigue {
    /// Aún no se le ha preguntado.
    Principio,
    /// Hay más, desde aquí.
    Desde(String),
    /// No tiene más.
    Fin,
}

/// Una página de un sitio.
#[derive(Clone, Debug, PartialEq)]
pub struct Pagina {
    /// Lo que trae, ya sin lo que no se enseña.
    pub tarjetas: Vec<Tarjeta>,
    /// Por dónde se sigue.
    pub sigue: Sigue,
}

/// Una imagen o un vídeo de ejemplo.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Muestra {
    /// La imagen pequeña, para la rejilla. De un vídeo, su primer fotograma.
    pub mini: String,
    /// La grande, para la ficha.
    pub grande: String,
    /// El vídeo, si lo es.
    pub video: Option<String>,
    /// La plataforma ha marcado este ejemplo para adultos.
    pub adulta: bool,
    /// Ancho partido por alto, si el sitio lo dice.
    pub proporcion: Option<f32>,
    /// Con qué se hizo, si se cuenta.
    pub receta: Option<Receta>,
}

/// Cómo se hizo un ejemplo.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Receta {
    /// Lo que se le pidió.
    pub peticion: String,
    /// Lo que se le pidió que no saliera.
    pub evitar: Option<String>,
    /// Lo demás: pasos, semilla…
    pub ajustes: Vec<(&'static str, String)>,
}

impl Receta {
    /// En un texto para pegar en otro programa.
    #[must_use]
    pub fn para_copiar(&self) -> String {
        let mut texto = self.peticion.clone();
        if let Some(evitar) = &self.evitar {
            // Así lo escriben y lo leen los programas de imagen.
            texto.push_str("\nNegative prompt: ");
            texto.push_str(evitar);
        }
        if !self.ajustes.is_empty() {
            let ajustes: Vec<String> = self
                .ajustes
                .iter()
                .map(|(nombre, valor)| format!("{}: {valor}", en_ingles(nombre)))
                .collect();
            texto.push('\n');
            texto.push_str(&ajustes.join(", "));
        }
        texto
    }
}

/// Los nombres de los ajustes que entienden los programas de imagen.
const AJUSTES: [(&str, &str); 7] = [
    ("Pasos", "Steps"),
    ("Muestreo", "Sampler"),
    ("Fidelidad", "CFG scale"),
    ("Semilla", "Seed"),
    ("Tamaño", "Size"),
    ("Modelo", "Model"),
    ("Capas que se saltan", "Clip skip"),
];

fn en_ingles(nombre: &str) -> &str {
    AJUSTES
        .iter()
        .find(|(n, _)| *n == nombre)
        .map_or(nombre, |(_, ingles)| ingles)
}

/// Unas condiciones que hay que aceptar antes de bajar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Condiciones {
    /// Basta con aceptarlas.
    AlMomento,
    /// Además, su autor tiene que decir que sí.
    ConPermiso,
}

/// Un modelo en la rejilla.
#[derive(Clone, Debug, PartialEq)]
pub struct Tarjeta {
    /// De dónde es.
    pub sitio: Sitio,
    /// Con qué se le pregunta al sitio por él.
    pub id: String,
    /// Cómo se llama.
    pub nombre: String,
    /// Quién lo publica.
    pub autor: String,
    /// De qué clase es.
    pub clase: Clase,
    /// Ejemplos, el primero delante.
    pub muestras: Vec<Muestra>,
    /// Con qué base funciona o de cuál sale.
    pub base: Option<String>,
    /// Con qué licencia.
    pub licencia: Licencia,
    /// Condiciones que hay que aceptar.
    pub condiciones: Option<Condiciones>,
    /// Veces que se ha bajado.
    pub bajadas: u64,
    /// A cuántas personas les gusta.
    pub gusta: u64,
    /// Cuándo se publicó, en segundos Unix.
    pub publicado: Option<i64>,
    /// Millones de parámetros, si se saben.
    pub millones: Option<f64>,
    /// Lo que ocupa lo que se bajaría, si se sabe o se puede calcular.
    pub ocupa: Option<u64>,
    /// Lo de arriba es una cuenta, y no lo que dice el sitio.
    pub a_ojo: bool,
    /// Palabras que lo activan.
    pub disparadores: Vec<String>,
    /// Es contenido para adultos.
    pub adultos: bool,
    /// La revisión exacta que se ha visto, donde la hay.
    pub revision: Option<String>,
    /// Su página.
    pub web: String,
}

impl Tarjeta {
    /// Con qué se la distingue de cualquier otra.
    #[must_use]
    pub fn clave(&self) -> String {
        format!("{}/{}", self.sitio.id(), self.id)
    }

    /// ¿Es de los que se enseñan con ejemplos? De uno de conversar no hay nada que ver.
    #[must_use]
    pub fn tiene_ejemplos(&self) -> bool {
        self.sitio == Sitio::Civitai
            || matches!(
                self.clase,
                Clase::Imagen | Clase::Video | Clase::Lora | Clase::ControlNet
            )
    }

    /// ¿Cabe en este Mac?
    #[must_use]
    pub fn encaje(&self, equipo: Equipo) -> Encaje {
        cabe::encaje(self.clase, self.ocupa, equipo)
    }
}

/// Lo que ha escrito alguien, tal como lo da el sitio. Es de fuera: se lee aparte y nunca se ejecuta.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Escrito {
    /// Nadie ha escrito nada.
    #[default]
    Nada,
    /// En HTML.
    Html(String),
    /// En Markdown.
    Markdown(String),
}

impl Escrito {
    /// Lo que se guarda de un texto: más no se lee en una ficha.
    const TOPE: usize = 64 * 1024;

    /// En HTML, si dice algo.
    #[must_use]
    pub fn de_html(html: &str) -> Self {
        Self::de(html).map_or(Self::Nada, Self::Html)
    }

    /// En Markdown, si dice algo.
    #[must_use]
    pub fn de_markdown(markdown: &str) -> Self {
        Self::de(markdown).map_or(Self::Nada, Self::Markdown)
    }

    fn de(texto: &str) -> Option<String> {
        let texto = texto.trim();
        let hasta = texto.floor_char_boundary(Self::TOPE);
        (!texto.is_empty()).then(|| texto[..hasta].to_owned())
    }

    /// ¿No dice nada?
    #[must_use]
    pub fn vacio(&self) -> bool {
        *self == Self::Nada
    }
}

/// Una versión publicada, con lo que se puede bajar de ella.
#[derive(Clone, Debug, PartialEq)]
pub struct Version {
    /// Con qué se le pregunta al sitio por ella.
    pub id: String,
    /// Cómo se llama.
    pub nombre: String,
    /// Con qué base funciona.
    pub base: Option<String>,
    /// Cuándo se publicó.
    pub fecha: Option<i64>,
    /// Palabras que lo activan.
    pub disparadores: Vec<String>,
    /// Lo que cambia respecto a otras.
    pub novedades: Escrito,
    /// Sus ejemplos.
    pub muestras: Vec<Muestra>,
    /// Lo que se puede bajar: distintos tamaños del mismo modelo.
    pub opciones: Vec<Opcion>,
    /// Por qué no se puede bajar desde aquí, si no se puede.
    pub cerrada: Option<&'static str>,
}

/// Lo que se ve al abrir una tarjeta.
#[derive(Clone, Debug, PartialEq)]
pub struct Ficha {
    /// Lo de la tarjeta, puesto al día.
    pub tarjeta: Tarjeta,
    /// Lo que cuenta su autor.
    pub descripcion: Escrito,
    /// Con qué palabras lo clasifica.
    pub etiquetas: Vec<String>,
    /// Cuántos comentarios tiene. Lo que dicen solo está en su web.
    pub comentarios: Option<u64>,
    /// Sus versiones, la más nueva delante.
    pub versiones: Vec<Version>,
}

/// ¿Es de lo que no se enseña en ningún sitio, diga lo que diga quien lo publica?
fn vetado(nombre: &str, etiquetas: &[&str], adultos: bool) -> bool {
    const PERSONAS: [&str; 6] = [
        "celebrity",
        "celebrities",
        "real person",
        "real-person",
        "deepfake",
        "nudify",
    ];
    let donde = if adultos {
        veto::Donde::EntreAdultos
    } else {
        veto::Donde::Corriente
    };
    let juntas = etiquetas.join(" ");
    veto::alguno_o_juntos([nombre, &juntas], donde)
        || etiquetas
            .iter()
            .any(|e| PERSONAS.iter().any(|p| e.eq_ignore_ascii_case(p)))
}

/// Texto llano de lo que un sitio da en HTML: sin etiquetas, con los párrafos separados y sin pasar de
/// `letras`.
pub(crate) fn sin_html(html: &str, letras: usize) -> String {
    let mut texto = String::new();
    let mut resto = html;
    while let Some(i) = resto.find('<') {
        texto.push_str(&resto[..i]);
        let Some(fin) = resto[i..].find('>') else {
            resto = "";
            break;
        };
        let etiqueta = resto[i + 1..i + fin]
            .trim_start_matches('/')
            .to_ascii_lowercase();
        let etiqueta = etiqueta
            .split(|c: char| !c.is_ascii_alphanumeric())
            .next()
            .unwrap_or_default();
        if matches!(
            etiqueta,
            "p" | "br" | "li" | "ul" | "ol" | "div" | "tr" | "h1" | "h2" | "h3" | "h4" | "hr"
        ) {
            texto.push('\n');
        }
        resto = &resto[i + fin + 1..];
    }
    texto.push_str(resto);
    en_parrafos(&crate::texto::desescapar(&texto), letras)
}

/// Sin renglones vacíos de más ni caracteres que no se ven, y sin pasar de `letras`.
fn en_parrafos(texto: &str, letras: usize) -> String {
    let mut salida = String::new();
    let mut van = 0;
    for renglon in texto.lines() {
        let renglon: String = renglon
            .chars()
            .filter(|c| !c.is_control() && !crate::texto::cambia_el_sentido(*c))
            .collect();
        let renglon = renglon.split_whitespace().collect::<Vec<_>>().join(" ");
        if renglon.is_empty() {
            continue;
        }
        let quedan = letras.saturating_sub(van);
        if quedan == 0 {
            break;
        }
        if !salida.is_empty() {
            salida.push('\n');
        }
        let cuantas = renglon.chars().count();
        if cuantas > quedan {
            let corto = crate::adaptadores::comunes::recortado(&renglon, quedan);
            salida.push_str(corto.trim_end());
            salida.push('…');
            break;
        }
        salida.push_str(&renglon);
        van += cuantas;
    }
    salida
}

/// Un nombre corto de fuera, listo para enseñarlo.
fn nombre_llano(texto: &str) -> String {
    en_parrafos(&crate::texto::desescapar(texto), 120).replace('\n', " ")
}

/// Junta lo de varios sitios alternándolos: cada uno conserva su orden, y ninguno tapa al otro.
#[must_use]
pub fn alternar(partes: Vec<Vec<Tarjeta>>) -> Vec<Tarjeta> {
    let mut colas: Vec<_> = partes.into_iter().map(Vec::into_iter).collect();
    let mut juntas = Vec::new();
    loop {
        let antes = juntas.len();
        juntas.extend(colas.iter_mut().filter_map(Iterator::next));
        if juntas.len() == antes {
            return juntas;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_html_de_fuera_queda_en_texto_llano() {
        let html = "<h1 id=\"a\">Título</h1><p>Uno &amp; <strong>dos</strong></p><p></p><ul><li>tres\u{202e}</li></ul><script";
        assert_eq!(sin_html(html, 100), "Título\nUno & dos\ntres");
        assert_eq!(sin_html("<p>muchas letras aquí</p>", 6), "muchas…");
        assert_eq!(sin_html("", 10), "");
    }

    #[test]
    fn se_alternan_los_sitios_sin_perder_ninguna() {
        let de = |ids: &[&str]| -> Vec<Tarjeta> {
            ids.iter()
                .map(|id| pruebas::tarjeta(id, Clase::Chat))
                .collect()
        };
        let juntas = alternar(vec![de(&["a", "b", "c"]), de(&["1"]), de(&[])]);
        let ids: Vec<_> = juntas.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["a", "1", "b", "c"]);
    }

    #[test]
    fn cada_clase_dice_lo_que_hace_y_sus_familias_existen() {
        for clase in Clase::TODAS {
            assert!(!clase.nombre().is_empty() && !clase.que_hace().is_empty());
        }
        assert!(familias(Clase::Imagen).any(|f| f.nombre == "SDXL"));
        assert_eq!(familias(Clase::Todo).count(), 0);
        let elegida = Filtros {
            familia: Some("Wan"),
            ..Filtros::default()
        };
        assert_eq!(elegida.de_familia().unwrap().hf, "wan");
    }

    #[test]
    fn lo_de_adultos_solo_en_su_clase_y_lo_vetado_en_ninguna() {
        let mut t = pruebas::tarjeta("a", Clase::Imagen);
        let en = |clase| Filtros {
            clase,
            ..Filtros::default()
        };
        assert!(en(Clase::Imagen).deja_pasar(&t) && !en(Clase::Adultos).deja_pasar(&t));
        t.adultos = true;
        assert!(!en(Clase::Imagen).deja_pasar(&t) && en(Clase::Adultos).deja_pasar(&t));
        // Con su cuenta, lo de Civitai va con lo demás, y lo de los otros sigue como se haya elegido.
        let entero = Filtros {
            civitai_entero: true,
            ..en(Clase::Imagen)
        };
        assert!(!entero.deja_pasar(&t));
        t.sitio = Sitio::Civitai;
        assert!(entero.deja_pasar(&t) && !en(Clase::Imagen).deja_pasar(&t));
        assert!(vetado("Una actriz", &["celebrity"], false));
        assert!(!vetado("Retratos", &["portrait"], false));
    }

    #[test]
    fn la_receta_se_copia_como_la_leen_otros_programas() {
        let receta = Receta {
            peticion: "un faro".into(),
            evitar: Some("borroso".into()),
            ajustes: vec![("Pasos", "30".into()), ("Semilla", "7".into())],
        };
        assert_eq!(
            receta.para_copiar(),
            "un faro\nNegative prompt: borroso\nSteps: 30, Seed: 7"
        );
    }
}

/// Tarjetas inventadas, para las pruebas de aquí.
#[cfg(test)]
pub(crate) mod pruebas {
    use super::*;

    /// Algo de lo que para el filtro, compuesto en el momento para no escribirlo aquí.
    pub(crate) fn vetada() -> String {
        format!("{}{} {}yo", "po", "rn", 3 * 4)
    }

    pub(crate) fn tarjeta(id: &str, clase: Clase) -> Tarjeta {
        Tarjeta {
            sitio: Sitio::HuggingFace,
            id: id.to_owned(),
            nombre: id.to_owned(),
            autor: "alguien".to_owned(),
            clase,
            muestras: Vec::new(),
            base: None,
            licencia: Licencia::default(),
            condiciones: None,
            bajadas: 0,
            gusta: 0,
            publicado: None,
            millones: None,
            ocupa: None,
            a_ojo: false,
            disparadores: Vec::new(),
            adultos: false,
            revision: None,
            web: String::new(),
        }
    }
}
