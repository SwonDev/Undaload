//! La maquetación: de los bloques de un capítulo a columnas de una altura, con sus renglones ya partidos.
//!
//! No pinta nada y no sabe de la ventana: va en un hilo de fondo. Un capítulo es una columna muy larga y una
//! página, un trozo suyo que empieza y acaba entre dos renglones. Así un párrafo que pasa de una página a la
//! siguiente es el mismo en las dos, con el mismo justificado, y seleccionar y subrayar no se parten.

use std::ops::Range;

use rune::Span;
use rune::text::{MeasuredLineMetrics, RichLayoutOptions, measure, measure_line_metrics_styled};
use rune::tok::{Family, TextStyle};
use undaload_engines::taller::lectura::{
    Alinea, Bloque, Capitulo, Celda, Clase, Medio, Parrafo, Recurso, Sitio, estilo, letras_de_fila,
    silabas,
};

use super::de_pie::{self, Casilla};
use super::libro::medio::SONIDO;

/// Las letras que se pueden elegir. Vienen con macOS, menos la de quien confunde las letras, que va en la app: no se
/// baja ninguna, ni se usan las que traiga el libro, que son programas de fuera.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Letra {
    /// New York: con remates, hecha para pantalla.
    #[default]
    NuevaYork,
    /// La del sistema.
    Sistema,
    /// Georgia.
    Georgia,
    /// Iowan Old Style.
    Iowan,
    /// Charter.
    Charter,
    /// Verdana: ancha, abierta y sin letras que se confundan.
    Clara,
    /// OpenDyslexic: más gruesa por abajo, para quien da la vuelta a las letras.
    Dislexia,
    /// Otra de las que la persona tiene puestas en su Mac; cuál, en `Gusto::propia`.
    Propia,
}

impl Letra {
    pub const TODAS: [Self; 7] = [
        Self::NuevaYork,
        Self::Iowan,
        Self::Charter,
        Self::Georgia,
        Self::Sistema,
        Self::Clara,
        Self::Dislexia,
    ];

    pub fn nombre(self) -> &'static str {
        match self {
            Self::NuevaYork => t!("New York"),
            Self::Sistema => t!("SF Pro"),
            Self::Georgia => t!("Georgia"),
            Self::Iowan => t!("Iowan"),
            Self::Charter => t!("Charter"),
            Self::Clara => t!("Clara"),
            Self::Dislexia => t!("OpenDyslexic"),
            Self::Propia => t!("Otra de este Mac…"),
        }
    }

    pub fn familia(self) -> Family {
        match self {
            Self::NuevaYork => Family::Named(".New York, New York, ui-serif, Georgia"),
            Self::Sistema => Family::Sans,
            Self::Georgia => Family::Named("Georgia, ui-serif"),
            Self::Iowan => Family::Named("Iowan Old Style, Georgia"),
            Self::Charter => Family::Named("Charter, Georgia"),
            Self::Clara => Family::Named(t!("Verdana")),
            Self::Dislexia => Family::Named("OpenDyslexic, Verdana"),
            // Sin saber cuál, la de siempre.
            Self::Propia => Self::NuevaYork.familia(),
        }
    }

    /// Lo que crece por arriba y por abajo la luz de un subrayado. OpenDyslexic mide 1,82 veces su cuerpo, más que el
    /// renglón: sin encogerla, la de uno pisa la del siguiente y se ve una raya más oscura.
    pub(super) fn aire_de_la_luz(self, estilo: &TextStyle) -> Option<f32> {
        (self == Self::Dislexia)
            .then(|| ((estilo.line_height * 0.88 - estilo.size * 1.82) / 2.0).min(1.0))
    }
}

/// OpenDyslexic, de Abbie Gonzalez (OFL), tal como la publica: su nombre está reservado, y recortarla obligaría a
/// cambiárselo. La licencia, en `licencias/opendyslexic.txt`. La cursiva la inclina Rune: la suya dice por dentro que es
/// la normal, y con ella puesta salía todo inclinado.
pub(super) const DISLEXIA: [&[u8]; 2] = [
    include_bytes!("../../../../../assets/letras/OpenDyslexic-Regular.otf"),
    include_bytes!("../../../../../assets/letras/OpenDyslexic-Bold.otf"),
];

/// Todo lo que decide dónde cae cada renglón. Si cambia algo de aquí, se vuelve a componer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Forma {
    /// Lo que mide una columna.
    pub ancho: f32,
    pub alto: f32,
    pub familia: Family,
    pub cuerpo: f32,
    /// Veces el cuerpo que hay de un renglón al siguiente.
    pub interlinea: f32,
    pub justificado: bool,
    /// Lo que se separan las letras, en partes del cuerpo.
    pub entre_letras: f32,
    /// El espacio que se suma al que hay entre dos palabras.
    pub entre_palabras: Option<char>,
    /// Parte palabras: solo si se sabe cómo en el idioma del libro.
    pub guiones: bool,
    /// Los párrafos se separan con aire y no con sangría: informes, apuntes, páginas web.
    pub con_aire: bool,
    /// De arriba abajo y de derecha a izquierda. Entonces `ancho` es lo que mide de alto un renglón, y `alto`, lo que la
    /// página tiene de ancho.
    pub de_pie: bool,
}

impl Forma {
    /// Lo que mide de verdad la página: ancho y alto.
    pub fn en_la_hoja(&self) -> (f32, f32) {
        if self.de_pie {
            (self.alto, self.ancho)
        } else {
            (self.ancho, self.alto)
        }
    }
}

/// Un renglón de un párrafo.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Renglon {
    /// Qué bytes de lo que se pinta son suyos.
    pub letras: Range<usize>,
    /// Desde lo alto del párrafo.
    pub arriba: f32,
    pub abajo: f32,
}

/// Un párrafo ya partido en renglones.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Escrito {
    /// Lo que se pinta: el texto del libro con su sangría delante y un guion blando donde se parte una palabra.
    pub texto: String,
    /// Bytes de la sangría.
    pub sangria: usize,
    /// Dónde están los guiones, en bytes de lo que se pinta.
    pub guiones: Vec<usize>,
    /// Peso, cursiva y cuerpo de cada trozo; el color lo pone quien pinta.
    pub tramos: Vec<Span>,
    pub estilo: TextStyle,
    pub renglones: Vec<Renglon>,
    pub clase: Clase,
    pub alinea: Alinea,
    pub justificado: bool,
    /// Dónde se ha metido un espacio más entre dos palabras, en bytes del texto sin sangría ni guiones.
    pub aires: Vec<usize>,
    /// «•», «3.», y cuánto a la izquierda del texto va.
    pub marca: Option<(String, f32)>,
    /// De pie, dónde cae cada letra. Si no, no hay ninguna.
    pub casillas: Vec<Casilla>,
}

/// El guion blando, que ocupa dos bytes.
const BLANDO: char = '\u{ad}';
const BLANDO_MIDE: usize = 2;
/// Los espacios finos ocupan tres.
const AIRE_MIDE: usize = 3;
/// Un espacio del ancho de una eme: no se estira al justificar.
const SANGRIA: &str = "\u{2003}";

impl Escrito {
    /// De un byte de lo que se pinta, el del texto del libro.
    pub fn del_libro(&self, pintado: usize) -> usize {
        if !self.casillas.is_empty() {
            let i = self.casillas.partition_point(|c| c.pintada <= pintado);
            let c = &self.casillas[i.saturating_sub(1)];
            // Detrás de cada una va un salto que no es del libro.
            return (c.del_libro.start + (pintado - c.pintada)).min(c.del_libro.end);
        }
        let guiones = self.guiones.iter().filter(|g| **g < pintado).count();
        let aireado = pintado
            .saturating_sub(self.sangria)
            .saturating_sub(guiones * BLANDO_MIDE);
        let aires = self.aires.partition_point(|a| *a < aireado);
        // Dentro del que se ha metido es donde empieza el suyo.
        let suyo = aires
            .checked_sub(1)
            .map_or(0, |i| self.aires[i] - i * AIRE_MIDE);
        aireado.saturating_sub(aires * AIRE_MIDE).max(suyo)
    }

    /// De un byte del texto del libro, el de lo que se pinta.
    pub fn pintado(&self, del_libro: usize) -> usize {
        if !self.casillas.is_empty() {
            let i = self
                .casillas
                .partition_point(|c| c.del_libro.start <= del_libro);
            let c = &self.casillas[i.saturating_sub(1)];
            return c.pintada + (del_libro - c.del_libro.start).min(c.del_libro.len());
        }
        let mut i = con_aires(&self.aires, del_libro) + self.sangria;
        for g in &self.guiones {
            if *g < i {
                i += BLANDO_MIDE;
            }
        }
        i.min(self.texto.len())
    }

    /// Por qué renglón va un byte del texto del libro.
    fn renglon(&self, del_libro: usize) -> usize {
        let mut i = self.pintado(del_libro);
        // Lo que sigue a un guion es ya del renglón de abajo.
        if self.guiones.contains(&i) {
            i += BLANDO_MIDE;
        }
        self.renglones
            .partition_point(|r| r.letras.end <= i)
            .min(self.renglones.len().saturating_sub(1))
    }
}

/// Una fila de una tabla: lo que mide de alto y lo que pone en cada casilla.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Fila {
    pub alto: f32,
    /// Lo que hay de tabla por encima.
    arriba: f32,
    /// Las letras que hay de tabla por encima. Es el byte de los sitios que caen en ella.
    desde: usize,
    pub celdas: Vec<Celda>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Rejilla {
    /// Lo que mide de ancho cada columna.
    pub anchos: Vec<f32>,
    pub filas: Vec<Fila>,
    pub estilo: TextStyle,
}

impl Rejilla {
    /// La fila en la que cae un byte de la tabla.
    fn fila(&self, byte: usize) -> Option<&Fila> {
        let i = self.filas.partition_point(|f| f.desde <= byte);
        self.filas.get(i.saturating_sub(1))
    }
}

/// Lo que se pinta de un bloque.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Dibujo {
    Escrito(Box<Escrito>),
    Imagen { recurso: u32, descripcion: String },
    Rejilla(Box<Rejilla>),
    Raya,
    Medio(Box<Medio>),
}

impl Dibujo {
    /// Qué imagen hace falta para pintarlo.
    pub(super) fn lamina(&self) -> Option<u32> {
        match self {
            Self::Imagen { recurso, .. } => Some(*recurso),
            Self::Medio(m) => m.foto,
            _ => None,
        }
    }
}

/// Un bloque puesto en su sitio dentro de la columna del capítulo.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Pieza {
    pub x: f32,
    pub y: f32,
    pub ancho: f32,
    pub alto: f32,
    pub dibujo: Dibujo,
}

impl Pieza {
    /// La de un bloque que aún no se ha compuesto.
    fn sin_nada() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            ancho: 0.0,
            alto: 0.0,
            dibujo: Dibujo::Raya,
        }
    }
}

/// Un capítulo compuesto. La pieza `n` es su bloque `n`.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Compuesto {
    pub piezas: Vec<Pieza>,
    pub alto: f32,
    /// Dónde empieza cada columna. Siempre hay una.
    pub cortes: Vec<f32>,
    /// Lo que hay compuesto, si no es todo.
    pub tramo: Option<Tramo>,
    /// La columna que abre hoja, si es una en concreto: la de lo que se está leyendo.
    pub abre: Option<usize>,
    /// Con qué forma se compuso.
    pub vez: u64,
}

/// La parte de un capítulo que se compone primero, para no esperar al resto. Sitios, por bloque y byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Tramo {
    /// Donde empieza lo que se puede enseñar.
    de: (u32, u32),
    /// Lo primero que ya no está; nada si llega al final del capítulo.
    pub sigue: Option<(u32, u32)>,
}

/// Lo que no se puede partir: un renglón, una imagen, la fila de una tabla.
struct Unidad {
    arriba: f32,
    abajo: f32,
    /// Cuántas de su bloque van delante y cuántas detrás.
    delante: usize,
    detras: usize,
    /// No se queda sola al pie: lo que sigue va con ella.
    pegada: bool,
    salto: bool,
}

impl Compuesto {
    pub fn columnas(&self) -> usize {
        self.cortes.len()
    }

    /// Está el capítulo entero.
    pub fn entero(&self) -> bool {
        self.tramo.is_none()
    }

    /// Está desde su principio.
    pub fn empieza(&self) -> bool {
        self.tramo.is_none_or(|t| t.de == (0, 0))
    }

    /// Está hasta su final.
    pub fn acaba(&self) -> bool {
        self.tramo.is_none_or(|t| t.sigue.is_none())
    }

    /// ¿Está compuesto lo de ese sitio?
    pub fn contiene(&self, s: Sitio) -> bool {
        let s = (s.bloque, s.byte);
        self.tramo
            .is_none_or(|t| t.de <= s && t.sigue.is_none_or(|sigue| s < sigue))
    }

    /// Qué trozo del capítulo es la columna `cual`.
    pub fn trozo(&self, cual: usize) -> Range<f32> {
        let desde = self.cortes.get(cual).copied().unwrap_or(self.alto);
        desde..self.cortes.get(cual + 1).copied().unwrap_or(self.alto)
    }

    /// Con el capítulo ya entero, corta para que lo de ese sitio siga abriendo hoja: es lo que se está leyendo, y si la
    /// persona llegó con la barra o buscando no cae donde empezaría una página.
    pub fn abrir_en(&mut self, c: &Capitulo, f: &Forma, s: Sitio) {
        let mut unidades = Vec::new();
        for (pieza, bloque) in self.piezas.iter().zip(&c.bloques) {
            let salto = matches!(bloque, Bloque::Parrafo(p) if p.salto);
            desmenuzar(pieza, salto, &mut unidades);
        }
        let (mut cortes, despues) = cortar_en(&unidades, self.arriba_de(s), f.alto);
        self.abre = Some(cortes.len());
        cortes.extend(despues);
        self.cortes = cortes;
    }

    /// Dónde empieza lo que lleva ese sitio: la primera línea de un bloque va con su aire.
    fn arriba_de(&self, s: Sitio) -> f32 {
        match self.piezas.get(s.bloque as usize) {
            Some(p) if s.byte == 0 => p.y,
            _ => self.altura(s),
        }
    }

    /// A qué altura está un sitio.
    pub fn altura(&self, s: Sitio) -> f32 {
        let Some(p) = self.piezas.get(s.bloque as usize) else {
            return 0.0;
        };
        match &p.dibujo {
            Dibujo::Escrito(e) => {
                p.y + e
                    .renglones
                    .get(e.renglon(s.byte as usize))
                    .map_or(0.0, |r| r.arriba)
            }
            // Una tabla puede llevar muchas páginas: se está en una de sus filas.
            Dibujo::Rejilla(r) => p.y + r.fila(s.byte as usize).map_or(0.0, |f| f.arriba),
            _ => p.y,
        }
    }

    /// En qué columna cae una altura.
    pub fn columna_en(&self, y: f32) -> usize {
        self.cortes
            .partition_point(|c| *c <= y + 0.5)
            .saturating_sub(1)
    }

    /// La de un sitio que aún no está compuesto no es ninguna de las que hay.
    pub fn columna(&self, s: Sitio) -> usize {
        if self.contiene(s) {
            self.columna_en(self.altura(s))
        } else {
            usize::MAX
        }
    }

    /// Lo primero que se lee desde una altura.
    pub fn sitio_en(&self, capitulo: u32, y: f32) -> Sitio {
        let i = self
            .piezas
            .partition_point(|p| p.y + p.alto <= y + 0.5)
            .min(self.piezas.len().saturating_sub(1));
        let byte = match self.piezas.get(i).map(|p| (p, &p.dibujo)) {
            Some((p, Dibujo::Escrito(e))) => e
                .renglones
                .iter()
                .find(|r| p.y + r.arriba >= y - 0.5)
                .map_or(0, |r| e.del_libro(r.letras.start)),
            Some((p, Dibujo::Rejilla(r))) => {
                let i = r.filas.partition_point(|f| p.y + f.arriba < y - 0.5);
                r.filas.get(i).or(r.filas.last()).map_or(0, |f| f.desde)
            }
            _ => 0,
        };
        Sitio {
            capitulo,
            bloque: i as u32,
            byte: byte as u32,
        }
    }

    pub fn sitio(&self, capitulo: u32, columna: usize) -> Sitio {
        self.sitio_en(capitulo, self.trozo(columna).start)
    }

    /// Las piezas que se ven entre dos alturas.
    pub fn entre(&self, trozo: &Range<f32>) -> Range<usize> {
        let desde = self
            .piezas
            .partition_point(|p| p.y + p.alto <= trozo.start + 0.5);
        let hasta = self.piezas.partition_point(|p| p.y < trozo.end - 0.5);
        desde..hasta.max(desde)
    }
}

/// Compone un capítulo. `sigue` se mira a menudo: si dice que no, se deja a medias y no hay nada.
pub(crate) fn componer(
    c: &Capitulo,
    recursos: &[Recurso],
    f: &Forma,
    sigue: &dyn Fn() -> bool,
) -> Option<Compuesto> {
    let mut sale = Compuesto::default();
    let unidades = poner(c, recursos, f, 0..c.bloques.len(), sigue, &mut sale)?;
    sale.cortes = cortar(&unidades, f.alto);
    Some(sale)
}

/// Letras que se componen por delante y por detrás de donde se está, para enseñarlo ya: unas páginas para volver y
/// bastantes para seguir.
const POR_DELANTE: usize = 15_000;
const POR_DETRAS: usize = 60_000;

/// Compone lo que rodea a un sitio, que queda al principio de una página. Si ahí empezaba una, las que siguen se cortan
/// por donde se cortarán con el capítulo entero. Nada si no sale ni una página.
pub(crate) fn componer_alrededor(
    c: &Capitulo,
    recursos: &[Recurso],
    f: &Forma,
    en: Sitio,
    sigue: &dyn Fn() -> bool,
) -> Option<Compuesto> {
    let n = c.bloques.len();
    let aqui = (en.bloque as usize).min(n.checked_sub(1)?);
    let delante = los_que_llenan(POR_DELANTE, c.bloques[..aqui].iter().rev());
    let desde = aqui - delante;
    let hasta = aqui + los_que_llenan(POR_DETRAS, c.bloques[aqui..].iter());
    let mut sale = Compuesto {
        // Los de antes no ocupan: así cada pieza sigue siendo su bloque.
        piezas: (0..desde).map(|_| Pieza::sin_nada()).collect(),
        ..Compuesto::default()
    };
    let unidades = poner(c, recursos, f, desde..hasta, sigue, &mut sale)?;
    let (mut cortes, despues) = cortar_en(&unidades, sale.arriba_de(en), f.alto);
    let mut abre = cortes.len();
    cortes.extend(despues);
    if hasta == n && cortes.len() == abre + 1 {
        // Es la última página: empieza por donde le toque, y no a la mitad.
        cortes = cortar(&unidades, f.alto);
        abre = 0;
    }
    let mut de = (desde as u32, 0);
    if abre % 2 == 1 {
        // De dos en dos, la de donde se está tiene que quedar a la izquierda.
        cortes.remove(0);
        abre -= 1;
        let s = sale.sitio_en(0, cortes[0]);
        de = (s.bloque, s.byte);
    }
    let mut sigue = None;
    if hasta < n {
        // La última está a medias.
        sale.alto = cortes.pop()?;
        let s = sale.sitio_en(0, sale.alto);
        sigue = Some((s.bloque, s.byte));
    }
    if cortes.len() <= abre {
        return None;
    }
    sale.cortes = cortes;
    sale.tramo = Some(Tramo { de, sigue });
    sale.abre = Some(abre);
    Some(sale)
}

/// Cuántos bloques hacen falta para juntar esas letras.
fn los_que_llenan<'a>(letras: usize, bloques: impl Iterator<Item = &'a Bloque>) -> usize {
    let mut van = 0;
    bloques
        .take_while(|b| {
            let faltan = van < letras;
            van += b.letras().max(1);
            faltan
        })
        .count()
}

/// Pone esos bloques debajo de lo que haya. Da lo que no se puede partir.
fn poner(
    c: &Capitulo,
    recursos: &[Recurso],
    f: &Forma,
    cuales: Range<usize>,
    sigue: &dyn Fn() -> bool,
    sale: &mut Compuesto,
) -> Option<Vec<Unidad>> {
    let mut unidades = Vec::new();
    let mut y = 0.0;
    let mut antes: Option<Clase> = None;
    let sola = c.bloques.len() == 1;
    let (ancho_de_hoja, alto_de_hoja) = f.en_la_hoja();
    let hoja = Forma {
        ancho: ancho_de_hoja,
        alto: alto_de_hoja,
        ..*f
    };
    // Una imagen no se tumba, aunque el texto vaya de pie.
    let puesta = |p: Pieza| if f.de_pie { de_pie::girar(p, f) } else { p };
    for bloque in &c.bloques[cuales] {
        if !sigue() {
            return None;
        }
        let em = f.cuerpo;
        let mut salto = false;
        let (pieza, aire) = match bloque {
            Bloque::Parrafo(p) => {
                salto = p.salto;
                let aire = aire(p.clase, antes, f);
                antes = Some(p.clase);
                let pieza = if f.de_pie {
                    de_pie::escribir(p, f)
                } else {
                    escribir(p, f)
                };
                (pieza, aire)
            }
            Bloque::Imagen {
                recurso,
                descripcion,
            } => {
                antes = None;
                let medida = recursos.get(*recurso as usize).and_then(|r| r.medida);
                let (ancho, alto) = caber(medida, &hoja, sola);
                let pieza = Pieza {
                    x: (hoja.ancho - ancho) / 2.0,
                    y: 0.0,
                    ancho,
                    alto,
                    dibujo: Dibujo::Imagen {
                        recurso: *recurso,
                        descripcion: descripcion.clone(),
                    },
                };
                (puesta(pieza), em)
            }
            Bloque::Tabla(filas) => {
                antes = None;
                let pieza = if f.de_pie {
                    de_pie::escribir(&de_pie::de_una_tabla(filas), f)
                } else {
                    enrejar(filas, f)
                };
                (pieza, em)
            }
            Bloque::Medio(m) => {
                antes = None;
                let (ancho, alto) = if m.video {
                    let foto = m.foto.and_then(|n| recursos.get(n as usize)?.medida);
                    // Sin foto no se sabe lo que mide: lo de casi todos.
                    caber(Some(foto.unwrap_or((1280, 720))), &hoja, sola)
                } else {
                    (hoja.ancho.min(MAX_SONIDO), SONIDO)
                };
                let pieza = Pieza {
                    // Un sonido empieza donde el texto.
                    x: if m.video {
                        (hoja.ancho - ancho) / 2.0
                    } else {
                        0.0
                    },
                    y: 0.0,
                    ancho,
                    alto,
                    dibujo: Dibujo::Medio(m.clone()),
                };
                (puesta(pieza), em)
            }
            Bloque::Raya => {
                antes = None;
                let pieza = Pieza {
                    x: f.ancho * 0.35,
                    y: 0.0,
                    ancho: f.ancho * 0.3,
                    alto: em,
                    dibujo: Dibujo::Raya,
                };
                (pieza, em)
            }
        };
        if !sale.piezas.is_empty() {
            y += aire;
        }
        let pieza = Pieza { y, ..pieza };
        desmenuzar(&pieza, salto, &mut unidades);
        y += pieza.alto;
        sale.piezas.push(pieza);
    }
    sale.alto = y;
    Some(unidades)
}

/// El hueco que va delante de un párrafo.
fn aire(clase: Clase, antes: Option<Clase>, f: &Forma) -> f32 {
    let em = f.cuerpo;
    let suyo = |c: Clase| match c {
        Clase::Titulo(1 | 2) => 1.6 * em,
        Clase::Titulo(_) => 1.3 * em,
        Clase::Cita | Clase::Verso | Clase::Tal => 0.9 * em,
        Clase::Punto(_) => 0.3 * em,
        Clase::Nota => 0.5 * em,
        Clase::Normal if f.con_aire => 0.7 * em,
        Clase::Normal => 0.0,
    };
    let Some(antes) = antes else {
        return suyo(clase).max(em);
    };
    match (antes, clase) {
        (Clase::Titulo(1 | 2), _) => 1.1 * em,
        (Clase::Titulo(_), _) => 0.7 * em,
        (a, b) if std::mem::discriminant(&a) == std::mem::discriminant(&b) => match b {
            Clase::Cita => 0.4 * em,
            b => suyo(b),
        },
        // Al salir de una lista o una cita, el mismo aire que al entrar.
        (a, b) => suyo(a).max(suyo(b)).max(0.6 * em),
    }
}

/// Lo que ocupa una imagen: su tamaño, sin pasar de la columna. Una página que es solo una imagen, la llena.
/// Más ancho, el botón de un sonido se queda lejos de su nombre.
const MAX_SONIDO: f32 = 460.0;

fn caber(medida: Option<(u32, u32)>, f: &Forma, sola: bool) -> (f32, f32) {
    let (w, h) = medida.map_or((f.ancho * 0.6, f.ancho * 0.4), |(w, h)| {
        (w as f32, h as f32)
    });
    let tope = if sola { f.alto } else { f.alto * 0.86 };
    let k = (f.ancho / w).min(tope / h);
    let k = if sola { k } else { k.min(1.0) };
    ((w * k).max(1.0), (h * k).max(1.0))
}

/// Cómo se escribe cada clase: cuerpo, peso, lo que se mete por la izquierda y si se justifica.
pub(super) fn vestir(clase: Clase, f: &Forma) -> (TextStyle, f32, f32) {
    let em = f.cuerpo;
    let base = |cuerpo: f32, peso: f32, interlinea: f32| {
        TextStyle::new(cuerpo, peso)
            .family(f.familia)
            .tracking(cuerpo * f.entre_letras)
            .lh((cuerpo * interlinea).round())
    };
    let texto = base(em, 400.0, f.interlinea);
    match clase {
        Clase::Normal => (texto, 0.0, 0.0),
        Clase::Titulo(n) => {
            let k = [1.7, 1.42, 1.22, 1.1, 1.0, 1.0][usize::from(n.clamp(1, 6)) - 1];
            (base((em * k).round(), 680.0, 1.24), 0.0, 0.0)
        }
        Clase::Cita => (texto, 1.6 * em, 1.0 * em),
        Clase::Punto(hondo) => (texto, 1.5 * em * (f32::from(hondo) + 1.0), 0.0),
        Clase::Tal => (
            TextStyle::new((em * 0.82).round(), 400.0)
                .family(Family::SystemMono)
                .lh((em * 0.82 * 1.5).round()),
            0.8 * em,
            0.8 * em,
        ),
        Clase::Nota => (
            base((em * 0.86).round(), 400.0, f.interlinea * 0.95),
            1.4 * em,
            0.0,
        ),
        Clase::Verso => (texto, 2.0 * em, 0.0),
    }
}

/// Un párrafo con algo más de aire entre sus palabras, y dónde se ha metido. Rune separa letras pero no palabras, y un
/// espacio más grande descuadraría los renglones: delante de cada uno va otro, más fino.
fn airear(p: &Parrafo, aire: char) -> (Parrafo, Vec<usize>) {
    let mut texto = String::with_capacity(p.texto.len() * 3 / 2);
    let mut aires = Vec::new();
    for c in p.texto.chars() {
        if c == ' ' {
            aires.push(texto.len());
            texto.push(aire);
        }
        texto.push(c);
    }
    let corre = |b: u32| con_aires(&aires, b as usize) as u32;
    let mut suyo = Parrafo { texto, ..p.clone() };
    for t in &mut suyo.tramos {
        (t.de, t.a) = (corre(t.de), corre(t.a));
    }
    (suyo, aires)
}

/// De un byte del texto del libro, el del aireado.
fn con_aires(aires: &[usize], del_libro: usize) -> usize {
    let mut i = del_libro;
    for a in aires {
        if *a >= i {
            break;
        }
        i += AIRE_MIDE;
    }
    i
}

pub(super) fn tramos(p: &Parrafo, e: &TextStyle, corre: &dyn Fn(usize) -> usize) -> Vec<Span> {
    p.tramos
        .iter()
        .map(|t| {
            let mut s = Span::new(corre(t.de as usize), corre(t.a as usize));
            if t.estilo & estilo::NEGRITA != 0 {
                s.weight = Some(680.0);
            }
            s.italic = t.estilo & estilo::CURSIVA != 0;
            s.mono = t.estilo & estilo::MONO != 0;
            if t.estilo & (estilo::SUBIDO | estilo::BAJADO) != 0 {
                s.size = Some((e.size * 0.72).round());
            } else if s.mono {
                s.size = Some((e.size * 0.9).round());
            }
            s
        })
        .collect()
}

/// Los renglones de un párrafo, con las palabras partidas donde hace falta.
fn escribir(p: &Parrafo, f: &Forma) -> Pieza {
    let (estilo, izquierda, derecha) = vestir(p.clase, f);
    let ancho = (f.ancho - izquierda - derecha).max(40.0);
    let corrido = matches!(
        p.clase,
        Clase::Normal | Clase::Cita | Clase::Punto(_) | Clase::Nota
    );
    let justificado = f.justificado && corrido && p.alinea == Alinea::Suya;
    let sangria =
        if p.clase == Clase::Normal && !f.con_aire && !p.sin_sangria && p.alinea == Alinea::Suya {
            SANGRIA
        } else {
            ""
        };
    let opciones = if p.clase == Clase::Tal {
        RichLayoutOptions::new().wrap_anywhere()
    } else {
        RichLayoutOptions::new()
    };
    let medir = |texto: &str, tramos: &[Span]| {
        measure_line_metrics_styled(texto, tramos, estilo, Some(ancho), opciones)
    };
    let aireado = f.entre_palabras.filter(|_| p.clase != Clase::Tal);
    let aireado = aireado.map(|aire| airear(p, aire));
    let (suyo, aires) = match &aireado {
        Some((suyo, aires)) => (suyo, aires.clone()),
        None => (p, Vec::new()),
    };
    let mut posibles = Vec::new();
    if f.guiones && corrido {
        partir(&suyo.texto, &mut posibles);
    }
    let (texto, guiones, lineas) = con_guiones(suyo, sangria, &estilo, posibles, &medir);
    let justificado = justificado
        && !lineas.windows(2).any(|w| {
            // Delante de una palabra que no cabe ni se parte (una dirección web), el renglón queda corto y
            // estirarlo lo llenaría de huecos.
            let larga = texto[w[1].range.clone()]
                .split_whitespace()
                .next()
                .is_some_and(|p| p.len() > 16);
            larga && measure(&texto[w[0].range.clone()], &[], estilo, None).0 < ancho * 0.75
        });
    let e = Escrito {
        sangria: sangria.len(),
        tramos: Vec::new(),
        renglones: renglones(&lineas),
        clase: p.clase,
        alinea: p.alinea,
        justificado,
        aires,
        marca: (p.clase != Clase::Tal)
            .then(|| p.marca.clone())
            .flatten()
            .map(|m| (m, 1.3 * f.cuerpo)),
        casillas: Vec::new(),
        texto,
        guiones,
        estilo,
    };
    let e = Escrito {
        tramos: tramos(p, &estilo, &|i| e.pintado(i)),
        ..e
    };
    // El código lleva su fondo, con aire por arriba y por abajo.
    let margen = if p.clase == Clase::Tal {
        0.7 * f.cuerpo
    } else {
        0.0
    };
    let alto = e.renglones.last().map_or(estilo.line_height, |r| r.abajo) + margen * 2.0;
    let mut e = e;
    for r in &mut e.renglones {
        r.arriba += margen;
        r.abajo += margen;
    }
    Pieza {
        x: izquierda,
        y: 0.0,
        ancho,
        alto,
        dibujo: Dibujo::Escrito(Box::new(e)),
    }
}

fn renglones(lineas: &[MeasuredLineMetrics]) -> Vec<Renglon> {
    lineas
        .iter()
        .map(|l| Renglon {
            letras: l.range.clone(),
            arriba: l.block_min,
            abajo: l.block_max,
        })
        .collect()
}

/// Es parte de una dirección web, un correo o un nombre de archivo: un guion la cambiaría.
fn es_direccion(texto: &str, byte: usize) -> bool {
    let desde = texto[..byte]
        .char_indices()
        .rfind(|(_, c)| c.is_whitespace())
        .map_or(0, |(i, c)| i + c.len_utf8());
    let resto = texto[byte..].find(char::is_whitespace);
    let entera = &texto.as_bytes()[desde..resto.map_or(texto.len(), |i| byte + i)];
    entera
        .iter()
        .any(|b| matches!(b, b'/' | b'@' | b'_' | b'\\'))
        || entera
            .windows(3)
            .any(|v| v[1] == b'.' && v[0].is_ascii_alphanumeric() && v[2].is_ascii_alphanumeric())
}

/// Los bytes de un texto delante de los que se puede partir una palabra.
fn partir(texto: &str, donde: &mut Vec<usize>) {
    let mut suyos = Vec::new();
    let mut desde = None;
    for (i, c) in texto.char_indices().chain([(texto.len(), ' ')]) {
        if c.is_alphabetic() {
            desde.get_or_insert(i);
        } else if let Some(d) = desde.take() {
            // La última palabra no se parte: dejaría unas letras solas en el último renglón.
            if texto[i..].chars().any(char::is_alphabetic) && !es_direccion(texto, d) {
                silabas::cortes(&texto[d..i], &mut suyos);
                donde.extend(suyos.iter().map(|s| d + s));
            }
        }
    }
}

/// Elige qué palabras se parten. El guion también ocupa: si con él no cabe, esa palabra se queda entera y se
/// vuelve a empezar.
fn con_guiones(
    p: &Parrafo,
    sangria: &str,
    estilo: &TextStyle,
    mut posibles: Vec<usize>,
    medir: &dyn Fn(&str, &[Span]) -> Vec<MeasuredLineMetrics>,
) -> (String, Vec<usize>, Vec<MeasuredLineMetrics>) {
    const INTENTOS: usize = 8;
    /// Más renglones seguidos acabados en guion hacen una escalera.
    const SEGUIDOS: usize = 2;
    // El texto con `que` delante de cada byte de `donde`, y dónde ha quedado cada uno.
    let con = |donde: &[usize], que: &str| {
        let mut texto = String::with_capacity(p.texto.len() + sangria.len() + donde.len() * 2);
        texto.push_str(sangria);
        let mut puestos = Vec::with_capacity(donde.len());
        let mut va = 0;
        for d in donde {
            texto.push_str(&p.texto[va..*d]);
            puestos.push(texto.len());
            texto.push_str(que);
            va = *d;
        }
        texto.push_str(&p.texto[va..]);
        let mide = que.len();
        let tramos = tramos(p, estilo, &|i| {
            i + sangria.len() + donde.iter().take_while(|d| **d < i).count() * mide
        });
        let lineas = medir(&texto, &tramos);
        (texto, puestos, lineas)
    };
    let blando = BLANDO.to_string();
    for _ in 0..INTENTOS {
        if posibles.is_empty() {
            break;
        }
        let (_, puestos, lineas) = con(&posibles, &blando);
        // Los que han caído al final de un renglón.
        let mut elegidos = Vec::new();
        let mut seguidos = 0;
        let mut fuera = Vec::new();
        for l in &lineas {
            match puestos.binary_search(&l.range.end.wrapping_sub(BLANDO_MIDE)) {
                Ok(i) if seguidos == SEGUIDOS => {
                    fuera.push(posibles[i]);
                    seguidos = 0;
                }
                Ok(i) => {
                    elegidos.push(posibles[i]);
                    seguidos += 1;
                }
                Err(_) => seguidos = 0,
            }
        }
        if fuera.is_empty() {
            if elegidos.is_empty() {
                break;
            }
            // Con el guion de verdad, que es como se va a pintar.
            let (_, puestos, lineas) = con(&elegidos, "-");
            fuera.extend(
                puestos
                    .iter()
                    .zip(&elegidos)
                    .filter(|(donde, _)| !lineas.iter().any(|l| l.range.end == **donde + 1))
                    .map(|(_, d)| *d),
            );
            if fuera.is_empty() {
                // Lo que se guarda lleva guiones blandos, que miden un byte más.
                let (texto, blandos, _) = con(&elegidos, &blando);
                let corre = |i: usize| i + puestos.iter().filter(|p| **p < i).count();
                let lineas = lineas
                    .into_iter()
                    .map(|l| MeasuredLineMetrics {
                        range: corre(l.range.start)..corre(l.range.end),
                        ..l
                    })
                    .collect();
                return (texto, blandos, lineas);
            }
        }
        posibles.retain(|d| !fuera.contains(d));
    }
    let (texto, _, lineas) = con(&[], "");
    (texto, Vec::new(), lineas)
}

/// Lo que se deja a la derecha de cada casilla.
pub(crate) const AIRE: f32 = 20.0;

/// Las de la cabecera van en negrita, que es más ancha.
pub(crate) fn de_celda(estilo: TextStyle, celda: &Celda) -> TextStyle {
    TextStyle {
        weight: if celda.cabecera { 650.0 } else { estilo.weight },
        ..estilo
    }
}

/// Reparte el ancho de una tabla y mide sus filas.
fn enrejar(filas: &[Vec<Celda>], f: &Forma) -> Pieza {
    let cuerpo = (f.cuerpo * 0.86).round();
    let estilo = TextStyle::new(cuerpo, 400.0)
        .family(f.familia)
        .tracking(cuerpo * f.entre_letras)
        .lh((cuerpo * 1.4).round());
    let columnas = filas
        .iter()
        .map(|f| f.iter().map(|c| usize::from(c.ancho)).sum())
        .max()
        .unwrap_or(1)
        .max(1);
    let mut quieren = vec![0.0_f32; columnas];
    let mut menos = vec![0.0_f32; columnas];
    for fila in filas {
        let mut i = 0;
        for celda in fila {
            if celda.ancho == 1 && i < columnas {
                let corto: String = celda.texto.chars().take(400).collect();
                let suyo = de_celda(estilo, celda);
                quieren[i] = quieren[i].max(measure(&corto, &[], suyo, None).0 + AIRE);
                menos[i] = menos[i].max(measure(&corto, &[], suyo, Some(0.0)).0 + AIRE);
            }
            i += usize::from(celda.ancho);
        }
    }
    let anchos = repartir(&quieren, &menos, f.ancho);
    let (mut arriba, mut desde) = (0.0, 0);
    let filas: Vec<Fila> = filas
        .iter()
        .map(|fila| {
            let mut i = 0;
            let mut alto = estilo.line_height;
            for celda in fila {
                let suyo: f32 = anchos.iter().skip(i).take(usize::from(celda.ancho)).sum();
                let cabe = Some((suyo - AIRE).max(8.0));
                let opciones = RichLayoutOptions::new().wrap_anywhere();
                let suyo = de_celda(estilo, celda);
                let lineas = measure_line_metrics_styled(&celda.texto, &[], suyo, cabe, opciones);
                alto = alto.max(lineas.last().map_or(0.0, |l| l.block_max));
                i += usize::from(celda.ancho);
            }
            // Una fila más alta que la página no se podría ver entera.
            let alto = (alto + 12.0).min(f.alto);
            let suya = Fila {
                alto,
                arriba,
                desde,
                celdas: fila.clone(),
            };
            arriba += alto;
            desde += letras_de_fila(fila);
            suya
        })
        .collect();
    Pieza {
        x: 0.0,
        y: 0.0,
        ancho: anchos.iter().sum(),
        alto: arriba,
        dibujo: Dibujo::Rejilla(Box::new(Rejilla {
            anchos,
            filas,
            estilo,
        })),
    }
}

/// A cada columna lo que quiere, si cabe. Si no, lo menos que necesita y lo que sobre en proporción.
fn repartir(quieren: &[f32], menos: &[f32], ancho: f32) -> Vec<f32> {
    let suma = |v: &[f32]| v.iter().sum::<f32>();
    if suma(quieren) <= ancho {
        return quieren.to_vec();
    }
    let base = suma(menos);
    if base >= ancho {
        let parte = ancho / quieren.len() as f32;
        let pobres: Vec<f32> = menos
            .iter()
            .map(|m| (m * ancho / base).max(parte * 0.3))
            .collect();
        let pasa = ancho / suma(&pobres);
        return pobres.iter().map(|p| p * pasa).collect();
    }
    let sobra = ancho - base;
    let falta = (suma(quieren) - base).max(1.0);
    quieren
        .iter()
        .zip(menos)
        .map(|(q, m)| m + (q - m) * sobra / falta)
        .collect()
}

fn desmenuzar(p: &Pieza, salto: bool, unidades: &mut Vec<Unidad>) {
    let mut poner = |i: usize, de: usize, arriba: f32, abajo: f32, pegada: bool| {
        unidades.push(Unidad {
            arriba: p.y + arriba,
            abajo: p.y + abajo,
            delante: i,
            detras: de - 1 - i,
            pegada,
            salto: salto && i == 0,
        });
    };
    match &p.dibujo {
        Dibujo::Escrito(e) => {
            let n = e.renglones.len();
            for (i, r) in e.renglones.iter().enumerate() {
                // El aire del fondo del código va con sus renglones de los bordes.
                let arriba = if i == 0 { 0.0 } else { r.arriba };
                let abajo = if i + 1 == n { p.alto } else { r.abajo };
                poner(i, n, arriba, abajo, matches!(e.clase, Clase::Titulo(_)));
            }
        }
        Dibujo::Rejilla(r) => {
            let mut y = 0.0;
            for (i, f) in r.filas.iter().enumerate() {
                let cabecera = f.celdas.iter().any(|c| c.cabecera);
                poner(i, r.filas.len(), y, y + f.alto, cabecera);
                y += f.alto;
            }
        }
        Dibujo::Imagen { .. } | Dibujo::Raya | Dibujo::Medio(_) => {
            poner(0, 1, 0.0, p.alto, false);
        }
    }
}

/// Las columnas de antes de una altura y las que empiezan justo en ella.
fn cortar_en(unidades: &[Unidad], arriba: f32, alto: f32) -> (Vec<f32>, Vec<f32>) {
    let corte = unidades.partition_point(|u| u.arriba < arriba - 0.5);
    let (antes, despues) = unidades.split_at(corte);
    let antes = if antes.is_empty() {
        Vec::new()
    } else {
        cortar(antes, alto)
    };
    (antes, cortar(despues, alto))
}

/// Dónde empieza cada columna. No deja un título al pie, ni el primer renglón de un párrafo solo al final de
/// una página, ni el último solo al principio de la siguiente.
fn cortar(u: &[Unidad], alto: f32) -> Vec<f32> {
    let mut cortes = vec![u.first().map_or(0.0, |u| u.arriba)];
    let mut primera = 0;
    let mut i = 0;
    while i < u.len() {
        let desde = u[primera].arriba;
        if u[i].salto && i > primera {
            cortes.push(u[i].arriba);
            primera = i;
        } else if u[i].abajo - desde > alto + 0.5 && i > primera {
            let mut corte = i;
            if u[corte].detras == 0 && u[corte].delante >= 2 && corte - 1 > primera {
                corte -= 1;
            }
            if u[corte].delante == 1 && corte - 1 > primera {
                corte -= 1;
            }
            while corte - 1 > primera && u[corte - 1].pegada {
                corte -= 1;
            }
            // Una página entera de títulos se corta por donde sea.
            if u[primera].pegada && corte == primera + 1 && i > corte {
                corte = i;
            }
            cortes.push(u[corte].arriba);
            primera = corte;
            i = corte;
        }
        i += 1;
    }
    cortes
}

#[cfg(test)]
mod pruebas {
    use super::*;

    pub(super) fn forma(ancho: f32, alto: f32) -> Forma {
        Forma {
            ancho,
            alto,
            familia: Letra::Georgia.familia(),
            cuerpo: 17.0,
            interlinea: 1.6,
            justificado: true,
            guiones: true,
            entre_letras: 0.0,
            entre_palabras: None,
            con_aire: false,
            de_pie: false,
        }
    }

    const QUIJOTE: &str = "En un lugar de la Mancha, de cuyo nombre no quiero acordarme, no ha mucho tiempo que \
        vivía un hidalgo de los de lanza en astillero, adarga antigua, rocín flaco y galgo corredor. Una olla de \
        algo más vaca que carnero, salpicón las más noches, duelos y quebrantos los sábados, lentejas los \
        viernes, algún palomino de añadidura los domingos, consumían las tres partes de su hacienda.";

    fn parrafo(texto: &str, clase: Clase) -> Bloque {
        Bloque::Parrafo(Parrafo {
            clase,
            texto: texto.to_owned(),
            ..Parrafo::default()
        })
    }

    fn compuesto(bloques: Vec<Bloque>, f: &Forma) -> Compuesto {
        componer(&Capitulo { bloques }, &[], f, &|| true).expect("se compone")
    }

    fn escrito(p: &Pieza) -> &Escrito {
        match &p.dibujo {
            Dibujo::Escrito(e) => e,
            otro => panic!("{otro:?}"),
        }
    }

    #[test]
    fn con_las_palabras_separadas_los_renglones_miden_lo_mismo_y_ningun_byte_se_pierde() {
        let mut parrafo = Parrafo {
            texto: QUIJOTE.to_owned(),
            ..Parrafo::default()
        };
        parrafo.tramos = vec![undaload_engines::taller::lectura::Tramo {
            de: 3,
            a: 15,
            estilo: estilo::NEGRITA,
        }];
        let suyo = forma(420.0, 600.0);
        let sueltas = Forma {
            entre_letras: 0.12,
            entre_palabras: Some('\u{2009}'),
            ..suyo
        };
        let escrito = |f: &Forma| match escribir(&parrafo, f).dibujo {
            Dibujo::Escrito(e) => *e,
            otro => panic!("{otro:?}"),
        };
        let (antes, e) = (escrito(&suyo), escrito(&sueltas));
        assert!(e.renglones.len() > antes.renglones.len(), "ocupa más");
        let altos = |e: &Escrito| -> Vec<i32> {
            let alto = |r: &Renglon| ((r.abajo - r.arriba) * 10.0).round() as i32;
            e.renglones.iter().map(alto).collect()
        };
        assert!(
            altos(&e).iter().all(|a| *a == altos(&antes)[0]),
            "{:?}",
            altos(&e)
        );
        assert!(!e.guiones.is_empty() && !e.aires.is_empty());
        for (i, c) in QUIJOTE.char_indices() {
            let p = e.pintado(i);
            assert_eq!(e.del_libro(p), i, "{c}");
            if c != ' ' && !e.guiones.contains(&p) {
                assert!(e.texto[p..].starts_with(c), "{c} en {i}");
            }
        }
        // Un clic dentro de lo que se ha metido es el espacio del libro.
        let aire = e.pintado(2);
        assert_eq!((e.del_libro(aire + 3), e.del_libro(aire + 4)), (2, 3));
        let negrita = &e.tramos[0];
        assert_eq!(
            &e.texto[negrita.start as usize..negrita.end as usize].replace('\u{2009}', ""),
            "un lugar de "
        );
    }

    #[test]
    fn cada_guion_va_al_final_de_su_renglon_y_no_cambia_el_texto() {
        let mut con_guion = 0;
        for ancho in (180..420).step_by(7) {
            let c = compuesto(
                vec![parrafo(QUIJOTE, Clase::Normal)],
                &forma(ancho as f32, 600.0),
            );
            let e = escrito(&c.piezas[0]);
            let limpio: String = e.texto.chars().filter(|c| *c != BLANDO).collect();
            assert_eq!(limpio.strip_prefix(SANGRIA), Some(QUIJOTE));
            con_guion += e.guiones.len();
            for g in &e.guiones {
                assert!(
                    e.renglones.iter().any(|r| r.letras.end == g + BLANDO_MIDE),
                    "a {ancho}, uno se queda en medio: {:?}",
                    e.renglones
                );
            }
            // Con el guion puesto, ningún renglón se sale.
            let pintado = e.texto.replace(BLANDO, "-");
            for l in measure_line_metrics_styled(
                &pintado,
                &[],
                e.estilo,
                Some(ancho as f32),
                RichLayoutOptions::new(),
            ) {
                let dicho = &pintado[l.range];
                assert!(measure(dicho.trim_end(), &[], e.estilo, None).0 <= ancho as f32 + 0.5);
            }
            // Ida y vuelta de cualquier letra.
            for (i, _) in QUIJOTE.char_indices() {
                assert_eq!(e.del_libro(e.pintado(i)), i);
            }
        }
        assert!(con_guion > 20, "{con_guion}");
    }

    #[test]
    fn un_renglon_corto_no_se_estira() {
        let f = forma(300.0, 400.0);
        let justificado =
            |t: &str| match &compuesto(vec![parrafo(t, Clase::Normal)], &f).piezas[0].dibujo {
                Dibujo::Escrito(e) => e.justificado,
                _ => unreachable!(),
            };
        assert!(justificado(QUIJOTE));
        assert!(!justificado(
            "Más datos en: www.ejemplo.org/libros/faros/2701-0"
        ));
    }

    /// Lo escrito en un trozo, sin el aire que quede debajo.
    fn ocupa(c: &Compuesto, t: &Range<f32>) -> f32 {
        let mut fin = t.start;
        for p in &c.piezas[c.entre(t)] {
            let abajos: Vec<f32> = match &p.dibujo {
                Dibujo::Escrito(e) => e.renglones.iter().map(|r| r.abajo).collect(),
                Dibujo::Rejilla(r) => r
                    .filas
                    .iter()
                    .scan(0.0, |y, f| {
                        *y += f.alto;
                        Some(*y)
                    })
                    .collect(),
                _ => vec![p.alto],
            };
            let abajos = abajos
                .into_iter()
                .map(|a| p.y + a)
                .filter(|a| *a <= t.end + 0.5);
            fin = abajos.fold(fin, f32::max);
        }
        fin - t.start
    }

    #[test]
    fn las_paginas_no_pierden_ni_repiten_nada() {
        let mut bloques = vec![parrafo("Capítulo I", Clase::Titulo(2))];
        for i in 0..40 {
            bloques.push(parrafo(
                &QUIJOTE[..QUIJOTE.floor_char_boundary(40 + i * 9)],
                Clase::Normal,
            ));
            if i % 7 == 3 {
                bloques.push(parrafo("Otro título", Clase::Titulo(3)));
            }
        }
        for alto in [120.0, 333.0, 700.0] {
            let c = compuesto(bloques.clone(), &forma(300.0, alto));
            assert!(c.columnas() > 2);
            for n in 0..c.columnas() {
                let t = c.trozo(n);
                assert!(ocupa(&c, &t) <= alto + 1.0, "{alto}: {t:?}");
                assert!(t.end > t.start);
                let s = c.sitio(0, n);
                assert_eq!(c.columna(s), n, "al sitio de una columna se vuelve");
                // Los cortes caen entre renglones.
                let p = &c.piezas[s.bloque as usize];
                let e = escrito(p);
                assert!(
                    e.renglones
                        .iter()
                        .any(|r| (p.y + r.arriba - t.start).abs() < 0.6)
                        || (p.y - t.start).abs() < 0.6
                );
                let ultima = c.entre(&t).end - 1;
                let titulo = matches!(escrito(&c.piezas[ultima]).clase, Clase::Titulo(_));
                assert!(
                    !titulo || n + 1 == c.columnas() || alto < 200.0,
                    "un título al pie"
                );
            }
        }
    }

    #[test]
    fn cambiar_la_letra_no_mueve_de_sitio() {
        let bloques: Vec<Bloque> = (0..30).map(|_| parrafo(QUIJOTE, Clase::Normal)).collect();
        let a = compuesto(bloques.clone(), &forma(400.0, 600.0));
        let s = a.sitio(3, a.columnas() / 2);
        let b = compuesto(
            bloques,
            &Forma {
                cuerpo: 26.0,
                ..forma(300.0, 500.0)
            },
        );
        let t = b.trozo(b.columna(s));
        assert!(t.contains(&b.altura(s)));
        assert_eq!(s.capitulo, 3);
    }

    #[test]
    fn imagenes_tablas_y_saltos_caben_siempre() {
        let recursos = [
            Recurso {
                nombre: "a".into(),
                medida: Some((4000, 9000)),
            },
            Recurso {
                nombre: "b".into(),
                medida: None,
            },
        ];
        let imagen = |recurso| Bloque::Imagen {
            recurso,
            descripcion: String::new(),
        };
        let celda = |t: &str| Celda {
            enlaces: Vec::new(),
            texto: t.into(),
            cabecera: false,
            ancho: 1,
        };
        let tabla = Bloque::Tabla(
            (0..60)
                .map(|n| {
                    vec![
                        celda(&n.to_string()),
                        celda(QUIJOTE),
                        celda(&"x".repeat(90)),
                    ]
                })
                .collect(),
        );
        let mut salto = parrafo("Empieza página", Clase::Normal);
        if let Bloque::Parrafo(p) = &mut salto {
            p.salto = true;
        }
        let f = forma(320.0, 400.0);
        let c = componer(
            &Capitulo {
                bloques: vec![imagen(0), imagen(1), imagen(9), tabla, salto, Bloque::Raya],
            },
            &recursos,
            &f,
            &|| true,
        )
        .expect("se compone");
        for p in &c.piezas {
            assert!(
                p.x >= -0.5 && p.x + p.ancho <= f.ancho + 1.0,
                "{:?}",
                p.ancho
            );
        }
        assert!(c.piezas[0].alto <= f.alto);
        assert!((0..c.columnas()).all(|n| ocupa(&c, &c.trozo(n)) <= f.alto + 1.0));
        assert!(
            c.cortes.iter().any(|y| (*y - c.piezas[4].y).abs() < 0.5),
            "el salto empieza página"
        );
        // Sola en su capítulo, la portada llena la página.
        let sola = componer(
            &Capitulo {
                bloques: vec![imagen(0)],
            },
            &recursos,
            &f,
            &|| true,
        );
        assert!((sola.expect("sola").piezas[0].alto - 400.0).abs() < 1.0);
        assert!(
            componer(&Capitulo::default(), &[], &f, &|| true)
                .expect("vacío")
                .columnas()
                == 1
        );
        assert!(
            componer(
                &Capitulo {
                    bloques: vec![imagen(0)]
                },
                &[],
                &f,
                &|| false
            )
            .is_none()
        );
    }

    /// De un texto muy largo se enseña un trozo mientras se compone el resto: al cambiarlo no se puede mover nada.
    #[test]
    fn un_trozo_tiene_las_mismas_paginas_que_el_capitulo_entero() {
        let frase = |i: usize| {
            let largo = QUIJOTE.floor_char_boundary(90 + i * 37 % 200);
            format!("{i}. {}", &QUIJOTE[..largo])
        };
        let bloques: Vec<_> = (0..900)
            .map(|i| {
                parrafo(
                    &frase(i),
                    if i % 40 == 0 {
                        Clase::Titulo(2)
                    } else {
                        Clase::Normal
                    },
                )
            })
            .collect();
        let (c, f) = (Capitulo { bloques }, forma(380.0, 560.0));
        let entero = componer(&c, &[], &f, &|| true).expect("se compone");
        assert!(entero.entero() && entero.columnas() > 100);
        let lee = |c: &Compuesto, columna: usize| {
            let trozo = c.trozo(columna);
            (c.sitio(0, columna), (trozo.end - trozo.start).round())
        };
        for columna in [0, 1, 2, 51, 90] {
            let en = entero.sitio(0, columna);
            let t = componer_alrededor(&c, &[], &f, en, &|| true).expect("un trozo");
            assert!(t.contiene(en) && !t.entero() && t.empieza() == [0, 2].contains(&columna));
            let abre = t.abre.expect("trozo");
            assert!(abre.is_multiple_of(2) && t.columna(en) == abre, "{columna}");
            assert!(t.columnas() - abre > 20, "{columna}: {}", t.columnas());
            for i in 0..t.columnas() - abre {
                assert_eq!(
                    lee(&t, abre + i),
                    lee(&entero, columna + i),
                    "{columna}+{i}"
                );
            }
            // Donde acaba es donde sigue el entero, y lo de fuera no cae en ninguna página.
            let (bloque, byte) = t.tramo.and_then(|t| t.sigue).expect("no llega al final");
            let sigue = Sitio {
                capitulo: 0,
                bloque,
                byte,
            };
            assert_eq!(entero.sitio(0, columna + t.columnas() - abre), sigue);
            assert!(!t.contiene(sigue) && t.columna(sigue) == usize::MAX);
        }
        // A donde se llega con la barra no empieza página: con el capítulo entero sigue abriéndola, y nada más cambia.
        let en = entero.sitio(0, 60);
        let en = Sitio {
            bloque: en.bloque + 2,
            byte: 0,
            ..en
        };
        assert_ne!(entero.sitio(0, entero.columna(en)), en);
        let t = componer_alrededor(&c, &[], &f, en, &|| true).expect("un trozo");
        let mut puesto = entero.clone();
        puesto.abrir_en(&c, &f, en);
        let (aqui, alli) = (t.abre.expect("trozo"), puesto.abre.expect("puesto"));
        assert_eq!(puesto.sitio(0, alli), en);
        for i in 0..t.columnas() - aqui {
            assert_eq!(lee(&t, aqui + i), lee(&puesto, alli + i), "{i}");
        }
        assert_eq!(puesto.cortes[..60], entero.cortes[..60]);
        assert!(puesto.entero() && puesto.piezas == entero.piezas);
        // Al final del todo se ve la última página, y no solo su última línea.
        let fin = Sitio {
            capitulo: 0,
            bloque: 899,
            byte: 0,
        };
        let t = componer_alrededor(&c, &[], &f, fin, &|| true).expect("un trozo");
        assert!(t.acaba() && !t.empieza());
        assert_eq!(t.columna(fin), t.columnas() - 1);
        assert!(t.columnas() > 3);
    }
}
