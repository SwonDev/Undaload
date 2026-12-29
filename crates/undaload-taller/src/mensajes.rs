//! Lo que se dicen la app y el taller.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use undaload_etiquetas::{Cambios, Etiquetas};
use undaload_lectura::escribir::Envase;
use undaload_lectura::malla::Mirada3d;
use undaload_melodia::Cartel;

/// Lado mayor de una lámina, en píxeles.
pub(crate) const LADO_MAXIMO: u32 = 8192;
/// Píxeles de una lámina: más que la pantalla más grande.
pub(crate) const PUNTOS_LAMINA: u64 = 48 << 20;
/// Puntos de una imagen: por encima no se intenta abrir.
pub(crate) const PUNTOS_IMAGEN: u64 = 1 << 30;
/// Lo que puede traer un comprimido.
pub(crate) const MAX_ENTRADAS: usize = 50_000;
/// Páginas que se miden de una vez.
pub(crate) const MAX_MEDIDAS: usize = 512;
/// Páginas de un PDF que se enseñan. Las que dice tener las escribe quien lo hizo.
pub(crate) const MAX_PAGINAS: u32 = 100_000;
/// Lo más que ocupa sin comprimir algo de dentro de un comprimido.
pub(crate) const MAX_ENTRADA: u64 = 512 << 20;
/// Canciones de un archivo de consola.
pub(crate) const MAX_PISTAS: usize = 256;
/// Artículos que se enseñan de una búsqueda.
pub(crate) const MAX_TITULOS: u32 = 200;
/// Cuadros de una animación.
pub(crate) const MAX_CUADROS: usize = 10_000;

/// Qué es lo que se ha abierto. Se sabe por lo que lleva dentro, no por su nombre.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Clase {
    /// Una imagen, con uno o más cuadros.
    Imagen,
    /// Un dibujo por trazos.
    Svg,
    /// Un PDF.
    Pdf,
    /// ZIP, RAR, 7z o TAR.
    Comprimido,
    /// Una pieza o una escena en tres dimensiones.
    Malla,
    /// Nada de lo de arriba. Queda abierto para el oficio que lo sepa leer.
    Otro,
}

/// Algo que va dentro de un comprimido.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entrada {
    /// Con qué se pide.
    pub numero: u32,
    /// Su ruta dentro, como la escribió quien lo hizo.
    pub nombre: String,
    /// Bytes sin comprimir, según él.
    pub tamano: u64,
}

/// Lo que trae un documento.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Indice {
    /// Qué es.
    pub clase: Clase,
    /// Páginas de un PDF, o cuadros de una imagen. De un comprimido, cero.
    pub paginas: u32,
    /// Los archivos de un comprimido, en su orden.
    pub entradas: Vec<Entrada>,
}

/// Lo que mide una página, ya de pie: píxeles, o puntos si es un PDF.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Medida {
    /// Ancho.
    pub ancho: f32,
    /// Alto.
    pub alto: f32,
}

/// Qué se pinta y a qué tamaño.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pintar {
    /// Página de un PDF o número de una [`Entrada`]. De una imagen suelta, cero.
    pub pagina: u32,
    /// Cuadro de una animación.
    pub cuadro: u32,
    /// Qué parte: `[x, y, ancho, alto]`, de cero a uno, con el cero arriba a la izquierda.
    pub zona: [f64; 4],
    /// Píxeles de ancho de lo que sale.
    pub ancho: u32,
    /// Píxeles de alto de lo que sale.
    pub alto: u32,
    /// Solo a una foto: a un PDF o a un dibujo por trazos no se le hace.
    pub retoque: Retoque,
}

/// Lo que se le cambia a una foto al enseñarla y al guardar una copia. A cero, nada.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Retoque {
    /// Lo que se gira para enderezarla, en grados y en el sentido del reloj. Se amplía lo justo para que siga llenando
    /// su sitio.
    pub grados: f32,
    /// De -1 a 1, como los demás.
    pub luz: f32,
    pub contraste: f32,
    /// De gris a vivo.
    pub color: f32,
    /// De fría a cálida.
    pub calidez: f32,
}

impl Retoque {
    /// Lo que se puede girar a cada lado.
    pub const GRADOS: f32 = 45.0;

    /// No cambia nada.
    #[must_use]
    pub fn nada(&self) -> bool {
        *self == Self::default()
    }

    /// Ni la luz ni el color.
    pub(crate) fn sin_color(&self) -> bool {
        Self {
            grados: 0.0,
            ..*self
        }
        .nada()
    }

    fn se_entiende(&self) -> bool {
        let mandos = [self.luz, self.contraste, self.color, self.calidez];
        self.grados.abs() <= Self::GRADOS && mandos.iter().all(|m| m.abs() <= 1.0)
    }
}

impl Pintar {
    /// Una página entera a ese tamaño.
    #[must_use]
    pub fn entera(pagina: u32, ancho: u32, alto: u32) -> Self {
        Self {
            pagina,
            cuadro: 0,
            zona: [0.0, 0.0, 1.0, 1.0],
            ancho,
            alto,
            retoque: Retoque::default(),
        }
    }
}

/// Lo que se ve en una página sin leerla.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Mirada {
    /// Lo que queda al quitar los márgenes: `[x, y, ancho, alto]`, de cero a uno.
    pub contenido: [f32; 4],
    /// Las viñetas, en el orden en que se leen. Vacío si no se reconocen con seguridad.
    pub vinetas: Vec<[f32; 4]>,
}

/// Hacia dónde se lee.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sentido {
    /// De izquierda a derecha.
    #[default]
    Occidental,
    /// De derecha a izquierda.
    Manga,
}

/// Con qué se hizo una foto.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Toma {
    /// Cámara.
    pub camara: Option<String>,
    /// Objetivo.
    pub objetivo: Option<String>,
    /// Segundos de exposición.
    pub exposicion: Option<f64>,
    /// Número f.
    pub apertura: Option<f64>,
    /// Sensibilidad.
    pub iso: Option<u32>,
    /// Distancia focal, en milímetros.
    pub focal: Option<f64>,
    /// Fecha, como la escribe la cámara: «2026:12:23 11:00:00».
    pub fecha: Option<String>,
    /// Lleva el sitio en el que se hizo.
    pub con_sitio: bool,
}

/// Lo que se sabe de una imagen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Detalle {
    /// Píxeles, ya de pie.
    pub medida: Medida,
    /// Formato, como lo llama macOS: «public.jpeg».
    pub formato: String,
    /// Perfil de color que lleva puesto.
    pub perfil: Option<String>,
    /// Bits por canal.
    pub bits: Option<u32>,
    /// Tiene partes transparentes.
    pub transparente: bool,
    /// Puntos por pulgada.
    pub resolucion: Option<f64>,
    /// Segundos que dura cada cuadro, si se mueve.
    pub cuadros: Vec<f32>,
    /// Veces que se repite; cero es siempre.
    pub vueltas: u32,
    /// La foto.
    pub toma: Toma,
    /// Cuánto hay de cada luz en rojo, verde y azul: 64 tramos de cero a uno.
    pub histograma: [Vec<f32>; 3],
}

/// Lo que cuenta `ComicInfo.xml` de un cómic.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FichaComic {
    /// Título del número.
    pub titulo: Option<String>,
    /// Serie.
    pub serie: Option<String>,
    /// Número, que puede ser «1.5» o «Especial».
    pub numero: Option<String>,
    /// Cuántos tiene la serie.
    pub total: Option<u32>,
    /// Volumen.
    pub volumen: Option<String>,
    /// De qué va.
    pub resumen: Option<String>,
    /// Año.
    pub ano: Option<i32>,
    /// Quién lo ha hecho, con su papel: guion, dibujo, color…
    pub autores: Vec<(String, String)>,
    /// Editorial.
    pub editorial: Option<String>,
    /// Géneros.
    pub generos: Option<String>,
    /// Idioma, en su código.
    pub idioma: Option<String>,
    /// Hacia dónde se lee, si lo dice.
    pub sentido: Option<Sentido>,
    /// Páginas que son dobles, contando desde cero en el orden de lectura.
    pub dobles: Vec<u32>,
}

/// En qué se guarda una copia.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Formato {
    /// JPEG.
    Jpeg,
    /// PNG.
    Png,
    /// HEIC.
    Heic,
    /// AVIF.
    Avif,
    /// TIFF.
    Tiff,
}

impl Formato {
    /// Todos.
    pub const TODOS: [Self; 5] = [Self::Jpeg, Self::Png, Self::Heic, Self::Avif, Self::Tiff];

    /// Su extensión.
    #[must_use]
    pub fn extension(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
            Self::Heic => "heic",
            Self::Avif => "avif",
            Self::Tiff => "tiff",
        }
    }

    /// Cómo se llama.
    #[must_use]
    pub fn nombre(self) -> &'static str {
        match self {
            Self::Jpeg => "JPEG",
            Self::Png => "PNG",
            Self::Heic => "HEIC",
            Self::Avif => "AVIF",
            Self::Tiff => "TIFF",
        }
    }
}

/// Una copia de una página en otro archivo.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Guardar {
    /// Cuál, como en [`Pintar`].
    pub pagina: u32,
    /// Cuadro de una animación.
    pub cuadro: u32,
    /// Qué parte, como en [`Pintar`].
    pub zona: [f64; 4],
    /// Antes de quedarse con la zona, como en [`Pintar`].
    pub retoque: Retoque,
    /// Cuartos de vuelta, en el sentido del reloj.
    pub giro: u8,
    /// Dada la vuelta de lado a lado, antes de girar.
    pub espejo: bool,
    /// En qué.
    pub formato: Formato,
    /// De cero a uno, en los que pierden algo.
    pub calidad: f32,
    /// Lado mayor, si se quiere más pequeña.
    pub lado: Option<u32>,
}

/// Lo que se sabe de una pieza en tres dimensiones.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DatosMalla {
    /// Qué es: «Pieza STL».
    pub formato: String,
    /// Cuántos triángulos tiene. Una nube de puntos, ninguno.
    pub triangulos: u64,
    /// Cuántos puntos.
    pub puntos: u64,
    /// Ancho, fondo y alto, en sus unidades.
    pub mide: [f32; 3],
    /// En qué se mide, si lo dice.
    pub unidad: Option<String>,
    /// Lo que se ha dejado fuera.
    pub reparos: Vec<String>,
}

/// Con qué está comprimido un archivo suelto que solo sabe abrir el taller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Envoltura {
    Brotli,
    Lz4,
    Lzip,
}

/// Por qué no se ha podido. Ya es una frase para la persona.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fallo {
    /// No es nada que se sepa leer.
    Desconocido,
    /// Está dañado o incompleto.
    Danado,
    /// Tiene contraseña.
    ConClave,
    /// Está protegido por quien lo vende.
    ConDrm,
    /// Usa una forma de comprimir que no se sabe leer.
    SinSoporte,
    /// Pasa de los límites.
    Demasiado,
    /// No trae nada que leer.
    Vacio,
    /// No trae lo que se pide.
    NoEsta,
    /// Lo suyo va en otro archivo, que no está a su lado.
    FaltaOtro,
    /// Es música, para un chip que no se imita.
    SinChip,
    /// Es música, y no suena nada.
    Mudo,
    /// Ya no hacía falta.
    Cancelado,
    /// No acaba nunca.
    Tarda,
    /// Tumba a quien lo lee.
    LoTumba,
    /// No se ha podido escribir la copia.
    NoSeGuarda,
    /// El taller no arranca.
    SinTaller(String),
}

impl fmt::Display for Fallo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Desconocido => "no es un formato que se pueda leer",
            Self::Danado => "está dañado o incompleto",
            Self::ConClave => "tiene contraseña",
            Self::ConDrm => "tiene protección de copia (DRM)",
            Self::SinSoporte => "usa una forma de comprimir que no se puede leer desde aquí",
            Self::Demasiado => "es demasiado grande para abrirlo con seguridad",
            Self::Vacio => "no trae nada que leer",
            Self::NoEsta => "no trae esa página",
            Self::FaltaOtro => "le falta otro archivo, que va a su lado",
            Self::SinChip => "es para un chip de sonido que aquí no se imita",
            Self::Mudo => "no suena nada: puede que le falten sonidos que iban aparte",
            Self::Cancelado => "ya no hacía falta",
            Self::Tarda => "tarda demasiado: puede estar hecho para bloquear el Mac",
            Self::LoTumba => "está mal hecho y no se puede leer con seguridad",
            Self::NoSeGuarda => "no se pudo escribir la copia",
            // El porqué es de macOS, en inglés: queda en el diario.
            Self::SinTaller(_) => "no se pudo empezar a leer: cierra y abre Undaload",
        })
    }
}

impl std::error::Error for Fallo {}

/// Un renglón de la muestra de una letra.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Renglon {
    /// Lo que pone.
    pub texto: String,
    /// De qué cuerpo, en píxeles.
    pub cuerpo: f32,
}

/// Cómo se enseña un tipo de letra.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Muestra {
    /// Cuál, si el archivo trae varias.
    pub cual: u32,
    /// Lo que se escribe, de arriba abajo; si no cabe en una línea, sigue en la siguiente.
    pub lineas: Vec<Renglon>,
    /// Con qué color, en rojo, verde y azul de cero a uno.
    pub tinta: [f32; 3],
    /// Píxeles de ancho.
    pub ancho: u32,
    /// Píxeles de alto.
    pub alto: u32,
}

/// A dónde se va dentro de un PDF.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct IrPdf {
    /// A qué página, desde cero.
    pub pagina: u32,
    /// A qué altura, de cero (arriba) a uno.
    pub y: f32,
}

/// Una línea del índice de un PDF.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PuntoPdf {
    /// Lo que pone.
    pub titulo: String,
    /// Lo hondo que está, desde cero.
    pub nivel: u8,
    /// A dónde lleva, si lo dice bien.
    pub ir: Option<IrPdf>,
}

/// Lo que un PDF cuenta de sí mismo.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DatosPdf {
    /// Título.
    pub titulo: Option<String>,
    /// Quién lo escribió.
    pub autor: Option<String>,
    /// De qué va.
    pub tema: Option<String>,
    /// Con qué se hizo.
    pub hecho_con: Option<String>,
    /// Quien lo hizo deja copiar su texto.
    pub se_copia: bool,
    /// El índice.
    pub indice: Vec<PuntoPdf>,
    /// El número que lleva impreso cada página, vacío en las que coincide con su puesto. Nada, si coinciden todos.
    #[serde(default)]
    pub numeros: Vec<String>,
    /// Lleva una firma digital, que deja de valer en cuanto se cambia algo.
    #[serde(default)]
    pub firmado: bool,
}

/// Un enlace de una página de un PDF, o una nota que escribieron en ella con otra app.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EnlacePdf {
    /// Dónde está: `[x, y, ancho, alto]`, de cero a uno, con el cero arriba a la izquierda.
    pub caja: [f32; 4],
    /// A otra página.
    pub ir: Option<IrPdf>,
    /// A una dirección de Internet.
    pub fuera: Option<String>,
    /// Lo que dice la nota, y quién la escribió, si consta.
    #[serde(default)]
    pub nota: Option<(String, Option<String>)>,
}

/// El texto de una página de un PDF.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PaginaPdf {
    /// Lo que pone.
    pub texto: String,
    /// Dónde está cada letra de [`Self::texto`], como en [`EnlacePdf::caja`]. Un espacio no tiene sitio.
    pub letras: Vec<[f32; 4]>,
    /// Los enlaces.
    pub enlaces: Vec<EnlacePdf>,
    /// Lo que se puede rellenar.
    #[serde(default)]
    pub campos: Vec<CampoPdf>,
}

/// Lo escrito en los campos de un formulario, por el nombre de cada uno.
pub type Rellenos = BTreeMap<String, String>;

/// Un campo de un formulario, en su página.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CampoPdf {
    /// Dónde está, como en [`EnlacePdf::caja`].
    pub caja: [f32; 4],
    /// Los que se llaman igual son el mismo y dicen lo mismo.
    pub nombre: String,
    /// Lo que cuenta de él quien hizo el formulario. Puede faltar.
    pub dice: String,
    /// Qué se puede poner.
    pub clase: ClaseCampo,
    /// Lo que trae puesto. Una casilla sin marcar no trae nada.
    pub vale: String,
}

/// Qué se puede poner en un campo.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ClaseCampo {
    /// Lo que se quiera.
    Letras {
        /// Caben varios renglones.
        renglones: bool,
        /// Cuántas letras caben. Cero, las que sean.
        tope: u32,
    },
    /// Marcada vale `marca`, y sin marcar nada.
    Casilla { marca: String },
    /// Una de varias: marcarla quita las demás.
    Una { marca: String },
    /// Lo que se guarda y lo que se lee de cada opción.
    Lista { opciones: Vec<(String, String)> },
}

/// Cómo se marca un PDF.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ComoMarca {
    /// Con rotulador.
    Resaltar,
    /// Con una raya debajo.
    Subrayar,
    /// Con una raya encima.
    Tachar,
    /// Con un papelito pegado.
    Nota,
}

/// Una marca sobre una página de un PDF.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MarcaPdf {
    /// En qué página, desde cero.
    pub pagina: u32,
    /// Qué renglones coge, como en [`EnlacePdf::caja`].
    pub cajas: Vec<[f32; 4]>,
    /// Cómo.
    pub como: ComoMarca,
    /// De qué color, en rojo, verde y azul de cero a uno.
    pub color: [f32; 3],
    /// Lo que se escribe en ella.
    pub nota: String,
}

/// Lo que se puede hacer con un documento.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) enum Que {
    Indice,
    Medidas(Vec<u32>),
    Pintar(Pintar),
    /// Como [`Self::Pintar`], con el papel oscuro y la tinta clara, y cada color en el suyo.
    PintarDeNoche(Pintar),
    /// Una página de un PDF con su formulario relleno.
    PintarRelleno {
        pintar: Pintar,
        con: Rellenos,
        noche: bool,
    },
    Mirar {
        pagina: u32,
        sentido: Sentido,
    },
    Detalle {
        pagina: u32,
    },
    Leer {
        entrada: u32,
        maximo: u64,
    },
    FichaComic {
        entrada: u32,
    },
    /// Con esta va el archivo en el que se escribe.
    Guardar(Guardar),
    /// Un libro, un documento o la ficha de otra cosa.
    Lectura {
        nombre: String,
    },
    /// Un artículo de una enciclopedia, y por cuál de sus apartados se empieza.
    Articulo {
        ruta: String,
        ancla: Option<String>,
    },
    /// Los artículos cuyo título empieza así.
    Titulos {
        texto: String,
        cuantos: u32,
    },
    /// Una imagen de un artículo.
    LaminaDeArticulo {
        ruta: String,
        pintar: Pintar,
    },
    /// Una imagen que va dentro de un libro.
    LaminaDeLibro {
        nombre: String,
        cual: u32,
        pintar: Pintar,
    },
    Muestra(Muestra),
    DatosMalla,
    /// Una pieza en tres dimensiones, vista desde un sitio.
    PintarMalla(Mirada3d),
    /// Una parte de un texto largo: esa, o la primera desde ella en la que ponga algo.
    ParteLarga {
        nombre: String,
        cual: u32,
        con: Option<String>,
    },
    /// Qué música trae, si es de la que se toca.
    Cartel {
        nombre: String,
    },
    /// Una de sus pistas. Con esta va el archivo en el que se escribe lo que suena.
    Tocar {
        nombre: String,
        cual: u32,
    },
    /// Lo que se puede saber de lo que nadie sabe leer.
    LoDeDentro,
    /// La vista previa que lleva dentro, con estos píxeles de lado como mucho.
    Previa {
        lado: u32,
    },
    /// La contraseña de un PDF o de un comprimido.
    Clave(String),
    DatosPdf,
    PaginaPdf(u32),
    /// Con esta va el archivo en el que se escribe.
    AnotarPdf(Vec<MarcaPdf>, Rellenos),
    /// Lo que dice un audio.
    Cancion,
    /// Su carátula, en un cuadrado con estos píxeles de lado.
    Caratula {
        lado: u32,
    },
    /// Con esta va la copia del audio en la que se escriben, abierta para leer y escribir.
    Etiquetar(Box<Cambios>),
    /// Un libro, en otro formato. Con esta va el archivo en el que se escribe.
    PasarLibro {
        nombre: String,
        en: Envase,
    },
    /// Con esta va el archivo en el que se escribe lo que hay debajo.
    Desenvolver {
        cual: Envoltura,
        maximo: u64,
    },
}

impl Que {
    /// Lo que no es un número no cabe en un mensaje, y el taller lo tomaría por otra cosa.
    pub(crate) fn se_entiende(&self) -> bool {
        let zona = match self {
            Self::Pintar(p) if !p.retoque.se_entiende() => return false,
            Self::Guardar(g) if !g.retoque.se_entiende() => return false,
            Self::Pintar(p)
            | Self::PintarDeNoche(p)
            | Self::PintarRelleno { pintar: p, .. }
            | Self::LaminaDeLibro { pintar: p, .. }
            | Self::LaminaDeArticulo { pintar: p, .. } => &p.zona,
            Self::Guardar(g) if g.calidad.is_finite() => &g.zona,
            Self::Guardar(_) => return false,
            Self::PintarMalla(m) => return m.se_entiende(),
            Self::Muestra(m) => {
                return m.tinta.iter().all(|n| n.is_finite())
                    && m.lineas.iter().all(|l| l.cuerpo.is_finite());
            }
            Self::AnotarPdf(marcas, _) => {
                return marcas
                    .iter()
                    .flat_map(|m| m.cajas.iter().flatten().chain(&m.color))
                    .all(|n| n.is_finite());
            }
            _ => return true,
        };
        zona.iter().all(|n| n.is_finite())
    }
}

/// Lo que la app manda.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) enum Orden {
    /// Con esta va el archivo y, si hace falta, dónde dejar lo que se va descomprimiendo.
    Abrir {
        doc: u32,
        /// Cómo se llama: hay formatos que por dentro no se distinguen de otros.
        nombre: String,
        /// Si los que van detrás no son para dejar nada, sino otros de los que este necesita algo, cómo se llaman.
        vecinos: Vec<String>,
    },
    Cerrar {
        doc: u32,
    },
    Hacer {
        id: u64,
        doc: u32,
        urgencia: u8,
        /// Sin nada más a la vez: es sospechoso de haber tumbado al anterior.
        a_solas: bool,
        que: Que,
    },
    Cancelar {
        id: u64,
    },
    /// La app ya tiene esa lámina.
    Soltar {
        numero: u32,
    },
}

/// Lo que sale de un trabajo.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) enum Obra {
    Indice(Indice),
    Medidas(Vec<Option<Medida>>),
    Lamina {
        numero: u32,
        ancho: u32,
        alto: u32,
        transparente: bool,
    },
    Mirada(Mirada),
    Detalle(Box<Detalle>),
    /// Van detrás del mensaje.
    Bytes,
    /// Ya está escrito, y ocupa eso.
    Pasado {
        bytes: u64,
    },
    FichaComic(Box<FichaComic>),
    /// Va detrás, en JSON.
    Lectura,
    /// Va detrás, en JSON.
    Articulo,
    /// Van detrás, en JSON.
    Titulos,
    /// Va detrás, en JSON.
    ParteLarga,
    Abierto,
    DatosPdf(Box<DatosPdf>),
    /// Va detrás, en JSON.
    PaginaPdf,
    DatosMalla(Box<DatosMalla>),
    Guardado {
        ancho: u32,
        alto: u32,
    },
    Cancion(Box<Etiquetas>),
    Cartel(Box<Cartel>),
    Tocado {
        segundos: f64,
    },
    Desenvuelto {
        bytes: u64,
    },
}

impl Obra {
    /// Con esto se puede trabajar. El taller ha abierto lo que ha abierto, y con lo que cuenta la app reserva
    /// memoria y hace cuentas.
    pub(crate) fn se_entiende(&self) -> bool {
        let mide = |m: &Medida| [m.ancho, m.alto].iter().all(|n| (0.5..=1e7).contains(n));
        let dentro = |z: &[f32; 4]| z.iter().all(|n| (-0.01..=1.01).contains(n));
        match self {
            Self::Indice(i) => i.paginas <= MAX_PAGINAS && i.entradas.len() <= MAX_ENTRADAS,
            Self::Medidas(m) => m.len() <= MAX_MEDIDAS && m.iter().flatten().all(mide),
            Self::Mirada(m) => {
                dentro(&m.contenido) && m.vinetas.len() <= 1000 && m.vinetas.iter().all(dentro)
            }
            Self::Detalle(d) => {
                mide(&d.medida)
                    && d.cuadros.len() <= MAX_CUADROS
                    && d.histograma.iter().all(|h| h.len() <= 256)
            }
            Self::DatosMalla(d) => d.mide.iter().all(|n| n.is_finite()) && d.reparos.len() <= 100,
            Self::Tocado { segundos } => (0.0..=1e5).contains(segundos),
            Self::Cartel(c) => {
                (1..=MAX_PISTAS).contains(&c.pistas.len()) && c.primera < c.pistas.len()
            }
            Self::Cancion(e) => (0.0..=1e8).contains(&e.duracion),
            _ => true,
        }
    }
}

/// Lo que el taller cuenta.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) enum Aviso {
    Empieza { id: u64 },
    Hecho { id: u64, obra: Result<Obra, Fallo> },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_que_cuenta_el_taller_no_se_cree_sin_mirar() {
        let indice = |paginas, entradas| {
            Obra::Indice(Indice {
                clase: Clase::Pdf,
                paginas,
                entradas,
            })
        };
        assert!(indice(MAX_PAGINAS, Vec::new()).se_entiende());
        assert!(!indice(u32::MAX, Vec::new()).se_entiende());
        let medidas = |ancho, alto| Obra::Medidas(vec![None, Some(Medida { ancho, alto })]);
        assert!(medidas(1400.0, 2000.0).se_entiende());
        for mala in [0.0, -5.0, f32::INFINITY, f32::NAN] {
            assert!(!medidas(1400.0, mala).se_entiende(), "{mala}");
        }
        let mirada = |vineta| {
            Obra::Mirada(Mirada {
                contenido: [0.0, 0.0, 1.0, 1.0],
                vinetas: vec![vineta],
            })
        };
        assert!(mirada([0.1, 0.1, 0.4, 0.4]).se_entiende());
        assert!(!mirada([0.1, 0.1, 4e9, 0.4]).se_entiende());
    }
}
