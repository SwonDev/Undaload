//! La Biblioteca: los archivos de la persona, vengan de una descarga o de una carpeta que haya añadido. No es
//! otra lista de descargas: lo que se ve sale del índice de `undaload-engines`, que se pone al día solo.
//!
//! Aquí está qué se enseña y en qué orden; lo que se hace con ello, en `acciones.rs`; qué es cada cosa, en
//! `lectura.rs`; y el trabajo de fondo, en `obrero.rs`.

pub mod acciones;
pub mod al_lado;
pub mod al_lector;
pub mod aparte;
pub mod averiguar;
pub mod calculo;
pub mod cambios;
mod canciones;
pub mod cerca;
pub mod consulta;
pub mod copias;
pub mod corregir;
pub mod despejar;
pub mod enteros;
mod fotos;
pub mod hechas;
pub mod junto;
pub mod lectura;
mod lenguas;
pub mod llegan;
pub mod miniaturas;
pub mod obras;
pub mod obrero;
pub mod organizar;
pub mod parecidos;
pub mod patron;
pub mod pedir;
pub mod repetidos;
pub mod semana;
pub mod suyos;
pub mod textos;

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rune::TextEdit;
use serde::{Deserialize, Serialize};
use undaload_engines::biblioteca::duplicados::Bloque;
use undaload_engines::manager::{EnDisco, Papelera};
use undaload_engines::store::{Coleccion, Elemento};

pub use calculo::Preparado;
pub use lectura::{Clase, Lectura};

use crate::adultos::Sale;
use crate::descarga::{self, Acceso};
use crate::errores::Sujeto;
use crate::formato;
use crate::state::{Fila, State};
use crate::visor;

/// Desde aquí se considera grande.
const GRANDE: u64 = 4_000_000_000;
/// Con menos fotos juntas, cada una va por su cuenta.
const ALBUM: usize = 3;

/// Un archivo del índice, con lo que se ha leído de él.
#[derive(Clone, Debug, PartialEq)]
pub struct Ficha {
    pub e: Elemento,
    pub l: Lectura,
    /// Su nombre y su grupo sin tildes ni mayúsculas, para buscar.
    pub llano: String,
    /// Es para adultos. Dónde se ve lo dicen [`Ficha::con_lo_demas`] y [`Ficha::en_lo_de_la_persona`].
    pub adulta: bool,
    /// De qué obra es, unida con las demás, y qué parte.
    pub obra: Option<Arc<obras::DeCasa>>,
    pub parte: Option<obras::Parte>,
    /// Lo que decía su nombre solo, si lo que llegó con él lo dice mejor.
    pub(super) antes: Option<obras::Leida>,
    /// Con qué se bajó.
    pub junto: Option<Arc<junto::Junto>>,
    senas: calculo::Senas,
}

impl Ficha {
    pub fn nueva(e: Elemento, mut l: Lectura) -> Self {
        l.con_lo_que_dice();
        let adulta = e.adulto.unwrap_or(l.adulta);
        // De lo de adultos no se dice de qué obra es.
        let antes = (!adulta).then(|| l.con_su_tarjeta(&e.ruta)).flatten();
        let parte = l.obra.as_ref().and_then(|o| o.parte);
        let mut nueva = Self {
            senas: calculo::Senas::de(&e),
            e,
            l,
            llano: String::new(),
            adulta,
            obra: None,
            parte,
            antes,
            junto: None,
        };
        match nueva.l.obra.is_some() {
            true => obras::unir(std::slice::from_mut(&mut nueva), &obras::Saber::default()),
            false => nueva.poner_llano(),
        }
        nueva
    }

    /// ¿Se ve entre lo demás, saliendo así lo de adultos?
    pub fn con_lo_demas(&self, sale: Sale) -> bool {
        !self.adulta || sale == Sale::ConLoDemas
    }

    /// ¿Y donde la persona pone las cosas a mano: los favoritos y sus colecciones?
    pub fn en_lo_de_la_persona(&self, sale: Sale) -> bool {
        !self.adulta || sale != Sale::EnNingunSitio
    }

    /// Dice de qué obra es. Sin ninguna, un vídeo vuelve a ser solo un vídeo.
    fn poner_obra(&mut self, obra: Option<Arc<obras::DeCasa>>) {
        match &obra {
            Some(o) => self.l.con_su_obra(&o.titulo, &o.clave, self.parte.as_ref()),
            None if self.l.obra.is_some() => {
                self.l.clase = Clase::Videos;
                let tallo = self.e.ruta.file_stem().unwrap_or_default();
                self.l.titulo = formato::titulo(&tallo.to_string_lossy());
                (self.l.grupo, self.l.puesto, self.l.parte, self.parte) = (None, None, None, None);
            }
            None => {}
        }
        self.obra = obra;
        self.poner_llano();
    }

    fn poner_llano(&mut self) {
        let grupo = self.l.grupo.as_ref().map_or("", |g| g.titulo.as_str());
        let nombre = self
            .e
            .ruta
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        let dice = self.l.dice.as_ref();
        let autor = dice.and_then(|d| d.autor.as_deref());
        let ve = dice.map(|d| d.ve.join(" ")).unwrap_or_default();
        self.llano = formato::llano(&format!(
            "{} {grupo} {nombre} {} {} {ve}",
            self.l.titulo,
            autor.unwrap_or_default(),
            self.e.etiquetas.join(" ")
        ));
    }

    /// Con qué se junta en la rejilla: toda la serie, todas las copias de una película, un disco, un álbum.
    pub fn junta(&self) -> Option<lectura::Grupo> {
        let (clave, titulo) = self.con_que_se_junta()?;
        Some(lectura::Grupo {
            clave: clave.to_owned(),
            titulo: titulo.to_owned(),
        })
    }

    /// Lo mismo sin copiarlo: su clave y su título.
    fn con_que_se_junta(&self) -> Option<(&str, &str)> {
        if let Some(o) = &self.obra {
            return Some((&o.clave, &o.titulo));
        }
        let suyo = self.l.grupo.as_ref().filter(|_| self.l.clase.se_junta())?;
        Some((&suyo.clave, &suyo.titulo))
    }

    /// De qué año es: el de su obra, o el que dice el propio archivo.
    pub fn año(&self) -> Option<u16> {
        let de_la_obra = self.obra.as_ref().and_then(|o| o.año);
        de_la_obra.or_else(|| self.l.dice.as_ref()?.año)
    }

    /// El día de una foto o un vídeo de la persona, para decirlo. La cámara apunta la hora del sitio, y esa no se mueve.
    pub fn dia(&self) -> Option<i64> {
        let de_la_camara = self.l.clase == Clase::Imagenes
            && self.l.dice.as_ref().is_some_and(|d| d.hecha.is_some());
        let cuando = self.fecha()?;
        Some(if de_la_camara {
            cuando
        } else {
            undaload_sistema::calendario::en_la_hora_de_aqui(cuando)
        })
    }

    /// Para ordenar por fecha: el año o, de una foto o un vídeo de la persona, su día.
    pub fn fecha(&self) -> Option<i64> {
        if matches!(self.l.clase, Clase::Imagenes | Clase::Videos) {
            let hecha = self.l.dice.as_ref().and_then(|d| d.hecha);
            return Some(hecha.unwrap_or(self.e.modificado));
        }
        // Su 1 de enero, justo: a ojo, una película de 1973 quedaba detrás de una foto de la Nochevieja de 1972.
        self.año()
            .map(|a| formato::dias_hasta(i64::from(a), 1, 1) * 86_400)
    }

    /// Quien lo escribe o lo canta, según lo que el archivo dice de sí mismo.
    pub fn de_quien(&self) -> Option<&str> {
        self.l.dice.as_ref()?.autor.as_deref()
    }

    /// ¿Es de ese grupo, sea una obra entera o una temporada suya?
    fn es_de(&self, clave: &str) -> bool {
        self.obra.as_ref().is_some_and(|o| o.clave == clave)
            || self.l.grupo.as_ref().is_some_and(|g| g.clave == clave)
    }

    /// ¿Puede ser de la obra que se apunta así? Descarta casi todas sin leer su nombre.
    pub(crate) fn puede_ser_de(&self, obra: &str) -> bool {
        self.senas.puede_ser_de(obra)
    }

    /// «MKV», «CBZ»; de una carpeta, «Carpeta».
    pub fn formato(&self) -> String {
        match self.e.ruta.extension() {
            Some(ext) if ext.len() <= 6 => ext.to_string_lossy().to_uppercase(),
            _ if self.e.paquete => t!("Carpeta").to_owned(),
            _ => t!("Archivo").to_owned(),
        }
    }
}

/// Qué se está mirando.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Sitio {
    #[default]
    Todo,
    Clase(Clase),
    Favoritos,
    Coleccion(i64),
    /// Lo de adultos.
    Adultos,
    Papelera,
    /// Lo que ocupa y lo que está repetido.
    Espacio,
    /// Qué ha llegado, qué está sin ver y qué estrena, si se ha activado.
    Semana,
    /// Lo comprado en itch.io, esté guardado o no.
    Compras,
}

impl Sitio {
    /// Con qué nombre se recuerda.
    pub fn id(&self) -> String {
        let fijo = match self {
            Self::Todo => "todo",
            Self::Clase(c) => c.id(),
            Self::Favoritos => "favoritos",
            Self::Coleccion(id) => return format!("coleccion-{id}"),
            Self::Papelera => "papelera",
            Self::Adultos => "adultos",
            Self::Espacio => "espacio",
            Self::Semana => "semana",
            Self::Compras => "compras",
        };
        fijo.to_owned()
    }

    /// El de ese nombre, si es uno en el que se puede abrir la Biblioteca: el de adultos no, que hay que pedirlo.
    fn de_id(id: &str) -> Option<Self> {
        Some(match id {
            "favoritos" => Self::Favoritos,
            "papelera" => Self::Papelera,
            "espacio" => Self::Espacio,
            "semana" => Self::Semana,
            "compras" => Self::Compras,
            _ => match id.strip_prefix("coleccion-") {
                Some(n) => Self::Coleccion(n.parse().ok()?),
                None => Self::Clase(Clase::de_id(id)?),
            },
        })
    }
}

/// Cómo se enseña.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Vista {
    #[default]
    Rejilla,
    Lista,
    Columnas,
}

impl Vista {
    pub const TODAS: [Self; 3] = [Self::Rejilla, Self::Lista, Self::Columnas];

    pub fn nombre(self) -> &'static str {
        match self {
            Self::Rejilla => t!("Rejilla"),
            Self::Lista => t!("Lista"),
            Self::Columnas => t!("Columnas"),
        }
    }
}

/// Por qué se ordena.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Orden {
    #[default]
    Recientes,
    Nombre,
    Tamano,
    Clase,
    /// De qué año es, lo último primero; una foto, de qué día.
    Fecha,
    /// Las que más estrellas tienen, primero.
    Estrellas,
    Azar,
}

impl Orden {
    pub const TODOS: [Self; 7] = [
        Self::Recientes,
        Self::Nombre,
        Self::Fecha,
        Self::Estrellas,
        Self::Tamano,
        Self::Clase,
        Self::Azar,
    ];

    pub fn nombre(self) -> &'static str {
        match self {
            Self::Recientes => t!("Recientes"),
            Self::Nombre => t!("Nombre"),
            Self::Tamano => t!("Tamaño"),
            Self::Clase => t!("Tipo"),
            Self::Fecha => t!("Fecha"),
            Self::Estrellas => t!("Estrellas"),
            Self::Azar => t!("Al azar"),
        }
    }
}

/// Qué parte se enseña.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filtro {
    #[default]
    Todo,
    /// Lo que se dejó a medias.
    Empezado,
    SinAbrir,
    /// Lo que se ha visto, leído o terminado entero.
    Visto,
    Grande,
    /// Lo que el análisis no da por bueno, o no está.
    PorMirar,
    /// Las fotos que se parecen a otra. Solo en Imágenes.
    Parecidas,
}

impl Filtro {
    pub const TODOS: [Self; 6] = [
        Self::Todo,
        Self::Empezado,
        Self::SinAbrir,
        Self::Visto,
        Self::Grande,
        Self::PorMirar,
    ];

    pub fn nombre(self) -> &'static str {
        match self {
            Self::Todo => t!("Todo"),
            Self::Empezado => t!("Empezado"),
            Self::SinAbrir => t!("Sin abrir"),
            Self::Visto => t!("Visto o leído"),
            Self::Grande => t!("Más de 4 GB"),
            Self::PorMirar => t!("Con problemas"),
            Self::Parecidas => t!("Parecidas"),
        }
    }

    /// Qué deja a la vista, si su nombre no lo dice todo.
    pub fn explicado(self) -> Option<&'static str> {
        (self == Self::PorMirar).then(|| {
            t!("Lo que no se abre: no está en su sitio, su disco está desconectado o el análisis no lo da por bueno")
        })
    }
}

/// Lo que la persona ha elegido de la Biblioteca y se recuerda.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Gustos {
    pub vista: Vista,
    pub orden: Orden,
    pub al_reves: bool,
    /// Sus apartados, a la vista en el lateral.
    pub desplegada: bool,
    /// Ha cerrado la ficha de al lado: no sale hasta que la vuelva a pedir.
    pub sin_ficha: bool,
    /// El último apartado en el que se estuvo, por su nombre: por ahí se abre.
    pub ultimo: String,
    /// Los que no se quieren en el lateral, por su nombre.
    pub ocultas: BTreeSet<String>,
    /// En qué orden van; los que falten, detrás, como de serie.
    pub puestos: Vec<String>,
    /// Llevar a su carpeta lo que termine de bajar.
    pub ordenar_lo_que_llega: bool,
    /// Cómo se llaman al ordenarlos.
    pub estilo: organizar::Estilo,
    /// Carpetas con muchas cosas que se ofrecieron, y dijo que no.
    pub no_ofrecer: BTreeSet<PathBuf>,
    /// Lo mismo, de las colecciones que ya venían hechas, por su nombre.
    pub hechas_no: BTreeSet<String>,
    /// Ya se le ha ofrecido traer lo de otras apps.
    pub otras_ofrecidas: bool,
    /// De las que ha añadido, las que solo se ven en este Mac. Las demás, también desde su móvil.
    pub solo_aqui: BTreeSet<PathBuf>,
}

impl Gustos {
    /// Los apartados, en el orden de la persona.
    pub fn clases(&self) -> Vec<Clase> {
        let mut todas: Vec<Clase> = self
            .puestos
            .iter()
            .filter_map(|id| Clase::de_id(id))
            .collect();
        for c in Clase::TODAS {
            if !todas.contains(&c) {
                todas.push(c);
            }
        }
        todas
    }
}

/// Dónde está lo que se ve.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Donde {
    /// A mano.
    Aqui,
    /// En un disco que no está conectado.
    DiscoFuera(String),
    /// En iCloud: abrirlo lo baja.
    EnLaNube,
    /// Se movió o se borró desde fuera.
    Falta,
    /// En un servidor de casa, que se llama así.
    EnServidor(String),
}

/// Una casilla de la rejilla o una línea de la lista: un archivo, o varios que van juntos.
#[derive(Clone, Debug, PartialEq)]
pub struct Entrada {
    pub clave: String,
    pub titulo: String,
    pub clase: Clase,
    /// Los suyos, en su orden.
    pub ids: Vec<i64>,
    pub tamano: u64,
    pub anadido: i64,
    /// De 0 a 1, lo que se lleva; nada si no se ha empezado.
    pub avance: Option<f32>,
}

impl Entrada {
    pub fn junta(&self) -> bool {
        self.ids.len() > 1
    }
}

/// Una columna de la vista por columnas.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Camino {
    pub clase: Option<Clase>,
    pub grupo: Option<String>,
}

/// Cuántos hay de cada cosa.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cuentas {
    pub todo: usize,
    pub clases: BTreeMap<Clase, (usize, u64)>,
    pub favoritos: usize,
    pub adultos: usize,
    /// Lo que ocupa todo, lo de adultos incluido.
    pub bytes: u64,
}

/// Las últimas tarjetas por las que ha pasado el puntero, la de ahora delante. Solo ellas llevan montados los botones que
/// salen al señalarlas: en todas, y sin verse, eran casi la mitad de lo que hay que colocar en cada fotograma.
#[derive(Debug, Default)]
pub(crate) struct Senaladas(std::collections::VecDeque<String>);

impl Senaladas {
    /// El puntero entra en una. Dice si no era ya la de ahora.
    pub(crate) fn entra(&mut self, clave: &str) -> bool {
        /// Las que se dejan atrás siguen un momento: sus botones se apagan, no desaparecen.
        const CON_BOTONES: usize = 4;
        if self.0.front().is_some_and(|c| c == clave) {
            return false;
        }
        self.0.retain(|c| c != clave);
        self.0.push_front(clave.to_owned());
        self.0.truncate(CON_BOTONES);
        true
    }

    pub(crate) fn tiene(&self, clave: &str) -> bool {
        self.0.iter().any(|c| c == clave)
    }
}

/// Todo lo de la Biblioteca.
#[derive(Default)]
pub struct Biblioteca {
    /// El índice ya se ha leído.
    pub cargada: bool,
    /// Se está mirando una carpeta por primera vez.
    pub mirando: bool,
    pub fichas: Arc<Vec<Arc<Ficha>>>,
    /// Lo que se sabe de cada obra: lo corregido, lo averiguado y lo marcado.
    pub saber: Arc<obras::Saber>,
    pub averiguando: averiguar::Averiguando,
    /// Lo que dicen por dentro los libros y documentos.
    pub textos: textos::Leyendo,
    /// Las obras que ya tenía la persona y de las que no se ha dicho si se puede preguntar.
    pub mias: usize,
    /// La obra de la que acaba de llegar otra copia.
    repetida: Option<String>,
    /// Con qué se baraja al ordenar al azar.
    pub baraja: u64,

    /// Temporadas plegadas o abiertas a mano, por su obra y su número.
    pub plegadas: HashMap<(String, Option<u32>), bool>,
    por_id: HashMap<i64, usize>,
    por_descarga: HashMap<String, usize>,
    /// Las descargas con algo de lo que la persona ha dicho si es para adultos, y cada archivo suyo.
    dichas: calculo::Dichas,
    rutas: calculo::Rutas,
    por_obra: calculo::PorObra,
    distintas: usize,
    puestos: Arc<calculo::Puestos>,
    /// Cuántos índices se han puesto: lo calculado con uno no vale para otro.
    indice: u64,
    /// Lo que la persona ha cambiado, y hasta dónde está escrito.
    cambios: cambios::Cambios,
    avances: calculo::Avances,
    pub cuentas: Cuentas,
    /// Cómo sale lo de adultos: con eso están hechas las cuentas.
    pub(crate) sale: Sale,
    /// Las descargas terminadas que no están en el índice, según por qué.
    pub sin_ficha: BTreeMap<aparte::Aparte, usize>,
    /// Cómo estaban las terminadas la última vez que se pidió mirarlas.
    terminadas: Option<u64>,
    pub colecciones: Vec<Coleccion>,
    /// Las carpetas que ha añadido la persona, y cuáles no están a la vista, con su disco.
    pub carpetas: Vec<(PathBuf, Option<String>)>,
    /// La de descargas, que se mira siempre.
    pub general: Option<PathBuf>,
    pub papelera: Vec<Papelera>,
    /// En la Papelera se ha pedido ver cómo se llama lo de adultos. Al salir de ella se olvida.
    pub con_nombres: bool,
    /// En Espacio se ha pedido ver también las clases que apenas ocupan.
    pub espacio_entero: bool,
    /// Lo que ocupa de verdad cada cosa que hay en ella, por su apunte.
    pub papelera_ocupa: HashMap<i64, Vec<Bloque>>,
    /// Por qué no se ha podido leer la última vez: lo que se enseña es de antes.
    pub papelera_fallo: Option<String>,
    /// Lo que ya no estaba en ella sin que lo sacara la app: cuántas cosas y cuándo se vio.
    pub papelera_idas: Option<(usize, i64)>,
    /// Las que su motor borra al quitarlas, porque estaban a medias, y cómo se llaman: se cuenta al acabar.
    pub(crate) se_borran: Vec<(String, String)>,
    /// Los que no se han tirado porque los usa otra descarga: se cuenta al acabar.
    pub(crate) se_quedan: usize,
    /// Cuántas veces se ha mirado: lo que llegue de una de antes no vale.
    pub(crate) papelera_vez: u64,
    /// Lo mismo, de la lista entera.
    pub indice_fallo: Option<String>,
    /// Una carpeta que macOS no vigila y tampoco se deja mirar, y por qué.
    pub sin_mirar: Option<(PathBuf, String)>,
    /// Lo de la semana, mientras se mira.
    pub semana: Option<semana::Semana>,
    /// Está calculada con lo que hay ahora.
    pub semana_al_dia: bool,
    /// El apartado que la tira de una ventana estrecha ya ha llevado a la vista.
    pub apartado_ensenado: Option<Sitio>,

    pub sitio: Sitio,
    /// Un grupo en el que se ha entrado.
    pub dentro: Option<lectura::Grupo>,
    pub filtro: Filtro,
    pub buscar: TextEdit,
    pub entradas: Arc<Vec<Entrada>>,
    /// La descarga cuya portada hay que señalar en cuanto se vea.
    pub recien: Option<String>,
    /// Hay que volver a calcularlas.
    pub sucia: bool,
    /// Ha cambiado lo que hay, y no solo lo que se mira de ello.
    cambiada: bool,
    /// Cuántas obras son: una serie es una, tenga los capítulos que tenga.
    pub obras: usize,
    /// Lo que venía con la que se ve en la ficha.
    pub tambien: junto::Tambien,
    /// Cuántas veces se han calculado: lo que llegue de una de antes no vale.
    vuelta: u64,
    calculando: bool,
    /// A cuál se vuelve en cuanto esté la lista.
    al_llegar: Option<String>,
    pub elegidas: BTreeSet<String>,
    /// Las últimas por las que ha pasado el puntero, la de ahora delante: solo ellas llevan montados sus botones.
    pub(crate) senaladas: Senaladas,
    /// Desde dónde se extiende una selección.
    ancla: usize,
    /// La que tiene el teclado.
    pub actual: usize,
    /// La que se ve en la ficha.
    pub abierta: Option<String>,
    /// Hay sitio para la ficha al lado; lo dice la vista.
    pub cabe_la_ficha: Cell<bool>,
    /// Se ve por columnas; lo dice la vista. Ahí se eligen archivos sueltos, aunque en la lista vayan en su grupo.
    pub en_columnas: Cell<bool>,
    /// Se espera a saber si lo pulsado era la primera de dos.
    pub espera: Option<al_lado::Espera>,
    pub camino: Camino,
    /// Las que se dibujan, en su orden, cuando no son todas: en una serie, las de las temporadas abiertas.
    pub dibujadas: std::cell::RefCell<Vec<usize>>,
    /// Cuántas caben por fila; lo dice la vista.
    pub por_fila: Cell<usize>,
    /// Dónde cae cada casilla y cuánto se ha bajado; también lo dice la vista.
    pub reja: Cell<Reja>,
    pub bajado: std::rc::Rc<Cell<f32>>,
    /// El marco con el que se está eligiendo, y lo que había elegido antes de empezarlo.
    pub marco: Option<Marco>,
    /// Hay archivos de la app sobre esta fila del lateral.
    pub soltando_en: Option<String>,

    /// Lo que se va tecleando para ir a algo por su nombre, y cuándo se pulsó la última.
    tecleado: Option<(String, std::time::Instant)>,

    pub vueltas: Vec<acciones::Vuelta>,
    /// Qué deshace cada aviso que lo ofrece, por lo que dice.
    pub(crate) ofrecidas: Vec<(String, acciones::Vuelta)>,
    /// Se ha pedido deshacer lo que aún iba a la Papelera: se hace en cuanto llegue.
    pub(crate) deshacer_al_acabar: bool,
    /// Lo que se está haciendo con archivos, y cuánto lleva.
    pub en_marcha: Option<(String, Option<(usize, usize)>)>,
    /// Lo que está en marcha es ordenarla, y lo ha pedido la persona.
    pub(crate) ordenando: bool,
    /// Cómo acabó lo último que se hizo con archivos.
    pub ultimo: Option<bool>,
    /// Y si no se pudo, por qué.
    pub(crate) por_que: Option<String>,
    /// Lo suelto que se está descomprimiendo, y cómo se dice.
    pub descomprimiendo: Option<(PathBuf, String)>,
    /// Por dónde va, si es de lo que se puede parar.
    pub marcha: Option<std::sync::Arc<undaload_engines::descomprimir::Marcha>>,
    /// Lo que se está convirtiendo: un vídeo o un libro. Va aparte porque tarda: lo demás no espera.
    pub convirtiendo: Option<acciones::Convirtiendo>,
    /// Los lectores de tinta conectados.
    pub lectores: Vec<undaload_engines::tinta::Aparato>,
    pub miniaturas: miniaturas::Miniaturas,
    pub repetidos: repetidos::Repetidos,
    /// Lo que se está eligiendo para hacer sitio.
    pub despejar: despejar::Despejar,
    /// Lo que se recuerda del análisis de cada descarga, para no apuntarlo dos veces.
    apuntados: HashMap<String, u8>,
    /// Las descargas que ya estaban o que ya se han puesto en su carpeta. Nada hasta leer el índice.
    ya_colocadas: Option<HashSet<String>>,
    pub(crate) obrero: Option<obrero::Obrero>,
    /// Si hay algo cerca que se eche en falta.
    pub cerca: cerca::Cerca,
    /// Las colecciones que ya vienen hechas en los nombres, y de ellas las que no se han creado ni rechazado.
    numeradas: Vec<hechas::Hecha>,
    pub hechas: Vec<hechas::Hecha>,
}

/// Cómo están puestas las casillas de la rejilla o las líneas de la lista: lo que mide cada una y lo que hay
/// de una a la siguiente.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Reja {
    pub mide: [f32; 2],
    pub paso: [f32; 2],
}

impl Reja {
    /// Las casillas que toca un rectángulo, de `n` puestas de `por_fila` en `por_fila`.
    fn tocadas(self, [x0, y0, x1, y1]: [f32; 4], por_fila: usize, n: usize) -> Vec<usize> {
        let tramo = |desde: f32, hasta: f32, mide: f32, paso: f32| {
            // La primera que acaba después de `desde` y la última que empieza antes de `hasta`.
            let primera = ((desde - mide) / paso).floor() + 1.0;
            let ultima = (hasta / paso).ceil();
            (primera.max(0.0) as usize)..(ultima.max(0.0) as usize)
        };
        if self.paso[0] <= 0.0 || self.paso[1] <= 0.0 {
            return Vec::new();
        }
        let columnas = tramo(x0, x1, self.mide[0], self.paso[0]);
        let lineas = tramo(y0, y1, self.mide[1], self.paso[1]);
        lineas
            .take_while(|l| l * por_fila < n)
            .flat_map(|l| {
                columnas
                    .clone()
                    .take_while(|c| *c < por_fila)
                    .map(move |c| l * por_fila + c)
            })
            .filter(|i| *i < n)
            .collect()
    }
}

/// El rectángulo con el que se eligen varias, en puntos de lo que se desplaza.
#[derive(Clone, Debug, PartialEq)]
pub struct Marco {
    pub desde: (f32, f32),
    pub hasta: (f32, f32),
    pub antes: BTreeSet<String>,
}

impl Marco {
    /// Izquierda, arriba, derecha y abajo.
    pub fn cuadro(&self) -> [f32; 4] {
        let ((x0, y0), (x1, y1)) = (self.desde, self.hasta);
        [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)]
    }
}

impl Biblioteca {
    /// La carpeta añadida en la que está, si su disco no aparece.
    pub fn fuera(&self, ruta: &Path) -> Option<&Path> {
        let mut fuera = self.carpetas.iter().filter(|(_, disco)| disco.is_some());
        fuera.find_map(|(c, _)| ruta.starts_with(c).then_some(c.as_path()))
    }

    /// Otra baraja para «Al azar».
    pub fn barajar(&mut self) {
        let ahora = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64);
        self.baraja = self.baraja.wrapping_mul(31).wrapping_add(ahora);
    }

    /// Lo que la persona ha apuntado de un archivo: sus estrellas.
    pub fn marca(&self, f: &Ficha) -> Option<&undaload_engines::store::Apuntada> {
        self.saber.marca(f)
    }

    pub fn ficha(&self, id: i64) -> Option<&Ficha> {
        self.fichas.get(*self.por_id.get(&id)?).map(Arc::as_ref)
    }

    /// El mayor de los archivos de esa descarga: el que dice cómo es.
    pub(crate) fn de_descarga(&self, id: &str) -> Option<&Ficha> {
        let f = self.fichas.get(*self.por_descarga.get(id)?)?;
        (f.e.tirado == 0).then_some(f.as_ref())
    }

    /// La misma, para usarla mientras cambia lo demás.
    pub(crate) fn ficha_compartida(&self, id: i64) -> Option<Arc<Ficha>> {
        self.fichas.get(*self.por_id.get(&id)?).cloned()
    }

    /// Lo que la persona ha dicho de un archivo de una descarga: si es para adultos. `ruta`, la entera o la de
    /// dentro del torrent.
    pub fn dicho_de(&self, descarga: &str, ruta: &Path) -> Option<bool> {
        let suyas = self.dichas.get(descarga)?;
        let (_, adulta) = suyas.iter().find(|(r, _)| r == ruta || r.ends_with(ruta))?;
        Some(*adulta)
    }

    /// Lo mismo de la descarga entera: lo es si lo es alguno.
    pub fn dicho_de_la_descarga(&self, descarga: &str) -> Option<bool> {
        Some(self.dichas.get(descarga)?.iter().any(|(_, a)| *a))
    }

    /// Cómo se llama por dentro cada libro, por su ruta.
    pub(crate) fn libros(&self) -> &Arc<HashMap<PathBuf, String>> {
        self.rutas.libros()
    }

    /// Los archivos de una descarga.
    pub fn de_la_descarga(&self, id: &str) -> Vec<&Elemento> {
        self.fichas
            .iter()
            .map(|f| &f.e)
            .filter(|e| e.tirado == 0 && e.descarga.as_deref() == Some(id))
            .collect()
    }

    pub fn entrada(&self, clave: &str) -> Option<&Entrada> {
        self.entradas.iter().find(|e| e.clave == clave)
    }

    /// Las fichas de una entrada, en su orden.
    pub fn suyas<'a>(&'a self, e: &'a Entrada) -> impl Iterator<Item = &'a Ficha> {
        e.ids.iter().filter_map(|id| self.ficha(*id))
    }

    /// Las que se han elegido; si no hay ninguna, nada.
    pub fn elegidos(&self) -> Vec<i64> {
        let de_la_lista: Vec<i64> = self
            .entradas
            .iter()
            .filter(|e| self.elegidas.contains(&e.clave))
            .flat_map(|e| e.ids.iter().copied())
            .collect();
        // En Música se eligen canciones, que en la lista van dentro de su disco: alguna suelta no deja fuera a las demás.
        let canciones = self.sitio == Sitio::Clase(Clase::Musica) && self.dentro.is_none();
        if !canciones && !self.en_columnas.get() && !de_la_lista.is_empty() {
            return de_la_lista;
        }
        // Por columnas se elige uno que en la lista va dentro de su grupo.
        self.elegidas
            .iter()
            .filter_map(|c| suelto(c))
            .filter(|id| self.ficha(*id).is_some())
            .collect()
    }

    /// Lo que se recuperaría al vaciar esos. De lo que macOS no deja mirar, lo que medía.
    pub fn recupera_la_papelera(&self, apuntes: &[i64]) -> u64 {
        let mut medidos = Vec::new();
        // De lo que se tiró junto viene el mismo apunte por cada archivo.
        let mut sin_medir: HashSet<i64> = apuntes.iter().copied().collect();
        sin_medir.retain(|id| {
            let suyos = self.papelera_ocupa.get(id).filter(|v| !v.is_empty());
            medidos.extend(suyos.into_iter().flatten().copied());
            suyos.is_none()
        });
        let de_lejos = self.papelera.iter();
        let de_lejos = de_lejos.filter(|p| sin_medir.contains(&p.apunte));
        undaload_engines::biblioteca::duplicados::se_recupera(&medidos)
            + de_lejos.map(|p| p.tamano).sum::<u64>()
    }

    /// Un archivo por su cuenta, como si no fuera con ningún otro.
    pub fn uno(&self, id: i64) -> Option<Entrada> {
        let f = self.ficha(id)?;
        Some(Entrada {
            clave: format!("e:{id}"),
            titulo: f.l.titulo.clone(),
            clase: f.l.clase,
            ids: vec![id],
            tamano: f.e.tamano,
            anadido: f.e.anadido,
            avance: None,
        })
    }

    /// La entrada con esa clave, también si en la lista va dentro de un grupo.
    pub fn de_clave(&self, clave: &str) -> Option<Entrada> {
        if let Some(e) = self.entrada(clave) {
            return Some(e.clone());
        }
        self.uno(suelto(clave)?)
    }

    /// Pone unas fichas como índice.
    pub fn poner_fichas(&mut self, fichas: Arc<Vec<Ficha>>) {
        self.poner(Preparado::de(Arc::unwrap_or_clone(fichas)));
    }

    /// Pone el índice que acaba de llegar, y devuelve el de antes: soltarlo también cuesta.
    pub(crate) fn poner(&mut self, nuevo: Preparado) -> Preparado {
        self.indice += 1;
        self.cargada = true;
        self.ensuciar();
        Preparado {
            fichas: std::mem::replace(&mut self.fichas, nuevo.fichas),
            por_id: std::mem::replace(&mut self.por_id, nuevo.por_id),
            por_descarga: std::mem::replace(&mut self.por_descarga, nuevo.por_descarga),
            cuentas: std::mem::replace(&mut self.cuentas, nuevo.cuentas),
            sale: std::mem::replace(&mut self.sale, nuevo.sale),
            dichas: std::mem::replace(&mut self.dichas, nuevo.dichas),
            rutas: std::mem::replace(&mut self.rutas, nuevo.rutas),
            por_obra: std::mem::replace(&mut self.por_obra, nuevo.por_obra),
            puestos: std::mem::replace(&mut self.puestos, nuevo.puestos),
            numeradas: std::mem::replace(&mut self.numeradas, nuevo.numeradas),
            distintas: std::mem::replace(&mut self.distintas, nuevo.distintas),
        }
    }

    /// Cuántas obras distintas hay, sin lo de adultos ni lo tirado. Viene contado con el índice.
    pub(crate) fn obras_distintas(&self) -> usize {
        self.distintas
    }

    /// Cambia con cada índice que llega.
    pub(crate) fn numero_de_indice(&self) -> u64 {
        self.indice
    }

    /// La clave con la que está en casa la serie que se llama así, si hay algo de ella.
    pub(crate) fn clave_de_serie(&self, nombre: &str) -> Option<String> {
        let mut clave = obras::clave_dicha(nombre, None, true);
        // La persona pudo decir que es otra, o su ficha juntarla con la que se llama de otra manera.
        if let Some(va) = self
            .saber
            .apuntadas
            .get(&clave)
            .and_then(|a| a.va_con.clone())
        {
            clave = va;
        }
        (!self.por_obra.suyos(&clave).is_empty()).then_some(clave)
    }

    /// Algo de lo que depende lo que se enseña ha cambiado.
    pub(crate) fn ensuciar(&mut self) {
        self.sucia = true;
        self.cambiada = true;
    }

    /// ¿Se está calculando qué se enseña? Lo que hay en [`Self::entradas`] es de antes.
    pub fn calculando(&self) -> bool {
        self.calculando
    }

    /// Como cuando no había nada y aún no ha llegado lo que se ha pedido.
    #[cfg(test)]
    pub(crate) fn a_medio_calcular(&mut self) {
        self.entradas = Arc::default();
        self.calculando = true;
    }

    /// Cambia algo de una ficha antes de que el índice lo diga: lo pulsado se ve en el acto.
    pub(crate) fn retocar(&mut self, ids: &[i64], hacer: impl Fn(&mut Elemento)) {
        let fichas = Arc::make_mut(&mut self.fichas);
        for id in ids {
            if let Some(i) = self.por_id.get(id) {
                let f = Arc::make_mut(&mut fichas[*i]);
                hacer(&mut f.e);
                f.adulta = f.e.adulto.unwrap_or(f.l.adulta);
            }
        }
        self.cuentas = calculo::contar(&self.fichas, self.sale);
        self.dichas = calculo::dichas(&self.fichas);
        self.ensuciar();
    }
}

/// El archivo de una clave que es de uno solo.
fn suelto(clave: &str) -> Option<i64> {
    clave.strip_prefix("e:")?.parse().ok()
}

/// La descarga de la que es, si sigue en la lista.
pub fn fila_de<'a>(filas: &'a HashMap<String, Fila>, e: &Elemento) -> Option<&'a Fila> {
    filas.get(e.descarga.as_ref()?)
}

/// Las descargas de lo que se va a mirar, una vez: preguntarlas por cada casilla no saldría a cuenta.
pub fn filas_por_id(s: &State) -> HashMap<String, Fila> {
    s.filas().into_iter().map(|f| (f.id.clone(), f)).collect()
}

/// Si se puede llegar a él. De lo que sigue en la lista lo dice su análisis; de lo que bajó Undaload y ya no
/// está en ella, lo que dijo entonces; y lo demás es de la persona.
pub fn acceso(s: &State, fila: Option<&Fila>, e: &Elemento) -> Acceso {
    match fila {
        Some(f) => descarga::acceso_de(s, f, &e.ruta),
        None if !e.bajado || e.acceso == LIMPIO => Acceso::Libre,
        None if e.acceso == CON_MALWARE => Acceso::No,
        None => Acceso::ConCuidado,
    }
}

/// Cómo se apunta en el índice lo que dijo el análisis.
pub(crate) const LIMPIO: u8 = 1;
pub(crate) const SIN_GARANTIAS: u8 = 2;
/// Se encontró malware y el archivo sigue ahí: no se pudo apartar, o lo han devuelto.
pub(crate) const CON_MALWARE: u8 = 3;

/// ¿Encontró malware el análisis? También el de una descarga que ya no está en la lista.
pub fn es_malo(s: &State, fila: Option<&Fila>, e: &Elemento) -> bool {
    match fila {
        Some(f) => crate::reproduccion::con_malware(s, &f.id),
        None => e.bajado && e.acceso == CON_MALWARE,
    }
}

/// Dónde está.
pub fn donde(s: &State, fila: Option<&Fila>, e: &Elemento) -> Donde {
    if undaload_engines::servidores::es_de_servidor(&e.ruta) {
        let nombre = crate::servidores::nombre_de(s, &e.ruta).unwrap_or(t!("tu servidor"));
        return Donde::EnServidor(nombre.to_owned());
    }
    let en_disco = fila.and_then(|f| s.en_disco.get(&f.id));
    if let Some(EnDisco::SinDisco(disco)) = en_disco {
        return Donde::DiscoFuera(disco.clone());
    }
    let fuera = s
        .biblioteca
        .carpetas
        .iter()
        .find_map(|(c, disco)| disco.as_ref().filter(|_| e.ruta.starts_with(c)));
    if let Some(disco) = fuera {
        return Donde::DiscoFuera(disco.clone());
    }
    if e.falta || matches!(en_disco, Some(EnDisco::Falta)) {
        Donde::Falta
    } else if e.en_nube {
        Donde::EnLaNube
    } else {
        Donde::Aqui
    }
}

/// Con qué identificador abre el reproductor un archivo.
fn con_que_se_abre(e: &Elemento) -> String {
    e.descarga
        .clone()
        .unwrap_or_else(|| format!("{}{}", crate::reproduccion::SUYO, e.ruta.display()))
}

/// Lo que dura una película o un vídeo, en segundos, si se sabe sin abrirlo: se ha visto aquí o lo dice su ficha.
pub(crate) fn dura(s: &State, f: &Ficha) -> Option<u64> {
    if !matches!(f.l.clase, Clase::Peliculas | Clase::Videos) {
        return None;
    }
    let vista =
        crate::continuar::lo_que_dura(s.continuar.miradas(), &con_que_se_abre(&f.e), &f.e.ruta);
    vista.map(|d| d.round() as u64).or_else(|| {
        let detalle = s.biblioteca.saber.detalle(&f.obra.as_ref()?.clave)?;
        detalle.minutos.map(|m| u64::from(m) * 60)
    })
}

/// De 0 a 1, lo que se lleva visto, oído o leído. Nada si no se ha empezado.
pub(crate) fn avance(s: &State, f: &Ficha) -> Option<f32> {
    avance_con(calculo::Andado::de(s), f)
}

fn avance_con(consta: calculo::Andado<'_>, f: &Ficha) -> Option<f32> {
    let id = con_que_se_abre(&f.e);
    let leido = crate::reproduccion::Clase::de(&f.e.ruta).is_none();
    if leido
        && let Some(dicho) = consta
            .vistos
            .dicho(&crate::continuar::clave_de_visto(&id, &f.e.ruta))
    {
        return dicho.visto.then_some(1.0);
    }
    let clave = visor::clave_de(&f.e.ruta, f.e.tamano, f.e.modificado);
    if let Some(marca) = consta.marcas.get(&clave) {
        return Some(marca.avance());
    }
    crate::continuar::avance_de(consta.miradas, consta.vistos, &id, &f.e.ruta)
}

/// ¿Se ven las fotos o los vídeos por el día en que se hicieron? Entonces van una a una: la carpeta en la que estén no
/// dice cuándo.
pub fn una_a_una(sitio: &Sitio, orden: Orden) -> bool {
    matches!(sitio, Sitio::Clase(Clase::Imagenes | Clase::Videos)) && orden == Orden::Fecha
}

/// Vuelve a calcular qué se enseña, si ha cambiado algo. Con miles se calcula aparte, y mientras se ve lo de
/// antes.
pub fn poner_al_dia(s: &mut State) -> bool {
    let aparte = s.biblioteca.fichas.len() > calculo::MUCHAS;
    calcular(s, aparte)
}

/// Lo mismo sin apartarlo, por muchas que sean: una captura no espera a la vuelta siguiente.
pub(crate) fn poner_al_dia_ya(s: &mut State) {
    calcular(s, false);
}

/// Lo que se enseñaría de un apartado, o de todo, a quien no mira la ventana. Dice también si es mucho para
/// calcularlo en el hilo de la interfaz.
pub(crate) fn para_fuera(
    s: &State,
    clase: Option<Clase>,
    texto: &str,
) -> (impl FnOnce() -> Vec<Entrada> + Send + use<>, bool) {
    let pregunta = calculo::Pregunta::para_fuera(s, clase, texto);
    let muchas = s.biblioteca.fichas.len() > calculo::MUCHAS;
    (move || pregunta.responder().entradas, muchas)
}

/// Rehace las cuentas si lo de adultos sale ya de otra manera: por el ajuste o por el candado.
pub(crate) fn al_dia_con_adultos(s: &mut State) {
    let sale = crate::adultos::como_sale(s);
    let b = &mut s.biblioteca;
    if b.sale != sale {
        b.sale = sale;
        b.cuentas = calculo::contar(&b.fichas, sale);
        b.numeradas = hechas::todas(&b.fichas, sale);
        hechas::contar(s);
        s.biblioteca.ensuciar();
    }
}

fn calcular(s: &mut State, aparte: bool) -> bool {
    al_dia_con_adultos(s);
    if !std::mem::take(&mut s.biblioteca.sucia) {
        return false;
    }
    // Tapado no hay nada que elegir ni que abrir, tampoco con el teclado. Y ya, sin esperar a ningún cálculo.
    if s.biblioteca.sitio == Sitio::Adultos && crate::candado::tapado(s) {
        s.biblioteca.vuelta += 1;
        calculado(s, calculo::Respuesta::default());
        return true;
    }
    let pregunta = calculo::Pregunta::de(s);
    let b = &mut s.biblioteca;
    b.semana_al_dia = false;
    b.vuelta += 1;
    if !aparte {
        let nada = calculado(s, pregunta.responder());
        drop(nada);
        return true;
    }
    b.calculando = true;
    let (vuelta, buzon) = (b.vuelta, s.entorno.buzon());
    s.entorno.lanzar(async move {
        let sale = tokio::task::spawn_blocking(move || pregunta.responder());
        // Si fallara, se vuelve a preguntar en vez de quedarse esperando.
        let sale = sale.await.ok().map(Box::new);
        buzon.enviar(crate::runtime::Evento::Biblioteca(Noticia::Calculado(
            vuelta, sale,
        )));
    });
    false
}

/// Pone lo calculado, y devuelve lo que se enseñaba.
fn calculado(s: &mut State, sale: calculo::Respuesta) -> Arc<Vec<Entrada>> {
    let b = &mut s.biblioteca;
    b.calculando = false;
    let calculo::Respuesta {
        entradas,
        obras,
        grupos,
        avances,
    } = sale;
    b.obras = obras;
    b.avances = avances;
    let (por_id, fichas) = (&b.por_id, &b.fichas);
    let sigue = |c: &str| match suelto(c) {
        Some(id) => por_id.get(&id).is_some_and(|i| fichas[*i].e.tirado == 0),
        None => grupos.contains(c),
    };
    b.elegidas.retain(|c| sigue(c));
    b.abierta.take_if(|c| !sigue(c));
    let antes = std::mem::replace(&mut b.entradas, Arc::new(entradas));
    if let Some(clave) = b.al_llegar.take()
        && let Some(i) = b.entradas.iter().position(|e| e.clave == clave)
    {
        b.actual = i;
        b.ancla = i;
    }
    let ultima = b.entradas.len().saturating_sub(1);
    b.actual = b.actual.min(ultima);
    b.ancla = b.ancla.min(ultima);
    if std::mem::take(&mut b.cambiada) {
        crate::musica::mirar_lo_que_hay(s);
    }
    crate::tsunami::olvidar(s, &antes);
    antes
}

/// Cambia qué se enseña, y lo que hubiera elegido se suelta.
fn cambiar(s: &mut State, hacer: impl FnOnce(&mut Biblioteca)) {
    let b = &mut s.biblioteca;
    hacer(b);
    b.elegidas.clear();
    s.musica.vista.elegidas.clear();
    b.abierta = None;
    b.actual = 0;
    b.ancla = 0;
    b.sucia = true;
    poner_al_dia(s);
    textos::buscar(s);
}

/// Abre la Biblioteca por el último apartado en el que se estuvo. La primera vez, o si ya no tiene nada, por todo.
pub fn abrir(s: &mut State) {
    let ultimo = Sitio::de_id(&s.preferencias.biblioteca.ultimo);
    ir(s, ultimo.filter(|u| tiene_algo(s, u)).unwrap_or_default());
}

fn tiene_algo(s: &State, sitio: &Sitio) -> bool {
    let b = &s.biblioteca;
    match sitio {
        Sitio::Semana => s.preferencias.semana,
        Sitio::Compras => crate::compras::hay(s),
        // Hasta que se lee el índice no se sabe.
        _ if !b.cargada => true,
        Sitio::Todo | Sitio::Espacio => b.cuentas.todo > 0,
        Sitio::Clase(c) => b.cuentas.clases.contains_key(c),
        Sitio::Favoritos => b.cuentas.favoritos > 0,
        Sitio::Coleccion(id) => {
            let suya = b.colecciones.iter().find(|c| c.id == *id);
            suya.is_some_and(|c| a_la_vista_en(b, c) > 0)
        }
        // Vacía también dice algo: que no hay nada tirado.
        Sitio::Papelera => true,
        Sitio::Adultos => false,
    }
}

/// Apunta el apartado al que se va. El de adultos no: ni se abre por él ni queda escrito.
fn recordar(s: &mut State, sitio: &Sitio) {
    let id = sitio.id();
    if *sitio == Sitio::Adultos || s.preferencias.biblioteca.ultimo == id {
        return;
    }
    s.preferencias.biblioteca.ultimo = id;
    // Si no se puede guardar, solo se pierde por dónde se iba: no es para avisar.
    s.entorno.guardar(&s.preferencias);
}

/// Va a un apartado.
pub fn ir(s: &mut State, sitio: Sitio) {
    if sitio == Sitio::Adultos && crate::adultos::apagado(s) {
        return s.avisar(
            crate::state::Tono::Mal(Sujeto::LaApp),
            *crate::adultos::APAGADO,
        );
    }
    let mismo = s.biblioteca.sitio == sitio && s.biblioteca.dentro.is_none();
    recordar(s, &sitio);
    s.ir_a(crate::state::Pantalla::Biblioteca);
    // Se vacía también desde el Mac: se mira cada vez que se entra.
    if sitio == Sitio::Papelera {
        acciones::mirar_papelera(s);
    }
    if mismo {
        return;
    }
    if sitio == Sitio::Adultos && crate::candado::cerrado(s) {
        crate::candado::pedir(s, crate::candado::Para::Ver);
    }
    if sitio == Sitio::Semana {
        s.biblioteca.semana_al_dia = false;
    }
    if sitio == Sitio::Compras {
        crate::compras::al_entrar(s);
    }
    if sitio == Sitio::Espacio {
        repetidos::buscar(s);
        despejar::al_entrar(s);
        acciones::mirar_papelera(s);
    }
    cambiar(s, |b| {
        b.camino = Camino {
            clase: match &sitio {
                Sitio::Clase(c) => Some(*c),
                _ => None,
            },
            grupo: None,
        };
        b.sitio = sitio;
        b.con_nombres = false;
        b.espacio_entero = false;
        b.dentro = None;
        b.filtro = Filtro::Todo;
        b.buscar = TextEdit::new("");
    });
}

/// El apartado como al entrar en él: sin nada abierto, ni a medio buscar, ni filtrado.
pub(crate) fn al_principio(s: &mut State) {
    if crate::musica::en_su_seccion(s) {
        crate::musica::listas::volver(s);
    }
    let b = &s.biblioteca;
    if b.filtro != Filtro::Todo || !b.buscar.text.is_empty() {
        cambiar(s, sin_filtrar);
    }
}

fn sin_filtrar(b: &mut Biblioteca) {
    b.filtro = Filtro::Todo;
    b.buscar = TextEdit::new("");
}

/// Lo de una persona: lo que escribe, dirige o en lo que sale.
pub fn de_una_persona(s: &mut State, nombre: &str) {
    ir(s, Sitio::Todo);
    s.biblioteca.buscar = TextEdit::new(format!("con:\"{nombre}\""));
    buscado(s);
}

/// Otras del mismo género.
pub fn del_genero(s: &mut State, genero: &str) {
    ir(s, Sitio::Todo);
    s.biblioteca.buscar = TextEdit::new(format!("género:\"{genero}\""));
    buscado(s);
}

/// Entra en una obra desde cualquier sitio.
pub fn entrar_en_obra(s: &mut State, clave: &str) {
    ir(s, Sitio::Todo);
    let grupo = s.biblioteca.fichas.iter().find_map(|f| {
        f.obra
            .as_ref()
            .filter(|o| o.clave == clave)
            .map(|o| o.grupo())
    });
    if let Some(grupo) = grupo {
        cambiar(s, |b| {
            // Con un filtro puesto podría no quedar nada de ella.
            sin_filtrar(b);
            b.dentro = Some(grupo);
        });
    }
}

/// Va a un apartado y, si se dice, a lo que se tenía abierto en él.
pub fn ir_dentro(s: &mut State, sitio: Sitio, dentro: Option<lectura::Grupo>) {
    ir(s, sitio);
    if s.biblioteca.dentro != dentro {
        cambiar(s, |b| b.dentro = dentro);
    }
}

/// Entra en un grupo: una temporada, un disco, un álbum.
pub fn entrar(s: &mut State, clave: &str) {
    let grupo = s.biblioteca.entrada(clave).and_then(|e| {
        let f = s.biblioteca.ficha(*e.ids.first()?)?;
        f.junta()
    });
    if let Some(grupo) = grupo {
        cambiar(s, |b| b.dentro = Some(grupo));
    }
}

/// Sale del grupo en el que se estaba.
pub fn volver(s: &mut State) {
    cambiar(s, |b| {
        // Donde se estaba, para no perder el sitio.
        b.al_llegar = b.dentro.take().map(|de| format!("g:{}", de.clave));
    });
}

pub fn filtrar(s: &mut State, filtro: Filtro) {
    cambiar(s, |b| b.filtro = filtro);
}

/// Se ha escrito en su buscador.
pub fn buscado(s: &mut State) {
    let b = &mut s.biblioteca;
    b.sucia = true;
    b.actual = 0;
    poner_al_dia(s);
    textos::buscar(s);
}

pub fn quitar_filtros(s: &mut State) {
    cambiar(s, |b| {
        b.filtro = Filtro::Todo;
        b.buscar = TextEdit::new("");
    });
}

pub fn gustar(s: &mut State, cambio: impl FnOnce(&mut Gustos)) {
    crate::runtime::preferir(s, |p| cambio(&mut p.biblioteca));
    s.biblioteca.sucia = true;
    poner_al_dia(s);
}

/// Ordena por eso; si ya lo estaba, al revés.
pub fn ordenar_por(s: &mut State, orden: Orden) {
    s.biblioteca.barajar();
    gustar(s, |g| {
        g.al_reves = g.orden == orden && !g.al_reves && orden != Orden::Azar;
        g.orden = orden;
    });
}

/// Cómo se pulsa una casilla.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toque {
    /// Solo ella.
    Sola,
    /// Con ⌘, o su casilla: se añade o se quita.
    Suma,
    /// Con ⇧: desde la última hasta ella.
    Hasta,
}

/// Se ha pulsado una casilla, o se ha llegado a ella con el teclado.
pub fn tocar(s: &mut State, i: usize, toque: Toque) {
    let b = &mut s.biblioteca;
    let Some(clave) = b.entradas.get(i).map(|e| e.clave.clone()) else {
        return;
    };
    match toque {
        Toque::Sola => {
            b.elegidas = BTreeSet::from([clave.clone()]);
            b.ancla = i;
        }
        Toque::Suma => {
            if !b.elegidas.remove(&clave) {
                b.elegidas.insert(clave.clone());
            }
            b.ancla = i;
        }
        Toque::Hasta => {
            let (desde, hasta) = (b.ancla.min(i), b.ancla.max(i));
            b.elegidas = b.entradas[desde..=hasta]
                .iter()
                .map(|e| e.clave.clone())
                .collect();
        }
    }
    b.actual = i;
    // Con la ficha abierta, sigue a la que se elige.
    if b.abierta.is_some() && b.elegidas.len() == 1 {
        b.abierta = b.elegidas.first().cloned();
    }
}

pub fn elegir_todo(s: &mut State) {
    let b = &mut s.biblioteca;
    b.elegidas = if b.en_columnas.get() {
        // Solo lo de la columna: con toda la sección, la barra haría cosas con lo que no se ve.
        let suyos = del_camino(b);
        suyos.iter().map(|id| format!("e:{id}")).collect()
    } else {
        b.entradas.iter().map(|e| e.clave.clone()).collect()
    };
}

/// Suelta lo elegido. Dice si había algo.
pub fn soltar(s: &mut State) -> bool {
    // En Música van a la par.
    s.musica.vista.elegidas.clear();
    !std::mem::take(&mut s.biblioteca.elegidas).is_empty()
}

/// Empieza a elegir con un marco. Sin tecla, lo que hubiera elegido se suelta, como en el Finder.
pub fn empezar_marco(s: &mut State, donde: (f32, f32), sumar: bool) {
    if !sumar {
        soltar(s);
    }
    s.biblioteca.marco = Some(Marco {
        desde: donde,
        hasta: donde,
        antes: s.biblioteca.elegidas.clone(),
    });
}

/// Estira el marco: elige lo que toca, además de lo que ya lo estaba.
pub fn enmarcar(s: &mut State, hasta: (f32, f32)) {
    let b = &mut s.biblioteca;
    let Some(marco) = &mut b.marco else { return };
    marco.hasta = hasta;
    let mut elegidas = marco.antes.clone();
    let tocadas = b
        .reja
        .get()
        .tocadas(marco.cuadro(), b.por_fila.get(), b.entradas.len());
    if let (Some(primera), Some(ultima)) = (tocadas.first(), tocadas.last()) {
        // El teclado va con el puntero, también al estirarlo hacia arriba.
        (b.ancla, b.actual) = if marco.hasta.1 < marco.desde.1 {
            (*ultima, *primera)
        } else {
            (*primera, *ultima)
        };
    }
    elegidas.extend(tocadas.into_iter().map(|i| b.entradas[i].clave.clone()));
    b.elegidas = elegidas;
}

/// Mueve el teclado tantas casillas. Dice a cuál ha llegado.
pub fn mover(s: &mut State, pasos: isize, extender: bool) -> Option<usize> {
    let b = &s.biblioteca;
    let ultima = b.entradas.len().checked_sub(1)?;
    let dibujadas = b.dibujadas.borrow().clone();
    if let Some(fin) = dibujadas.len().checked_sub(1) {
        // Lo plegado no se recorre: nadie vería dónde está.
        let puesto = dibujadas.iter().position(|i| *i == b.actual);
        let nuevo = match puesto {
            Some(p) if !b.elegidas.is_empty() => p.saturating_add_signed(pasos).min(fin),
            Some(p) => p,
            None => 0,
        };
        let i = dibujadas[nuevo].min(ultima);
        tocar(s, i, if extender { Toque::Hasta } else { Toque::Sola });
        return Some(i);
    }
    let i = if b.elegidas.is_empty() {
        b.actual
    } else {
        b.actual.saturating_add_signed(pasos).min(ultima)
    };
    tocar(s, i, if extender { Toque::Hasta } else { Toque::Sola });
    Some(i)
}

/// Lo que se tarda en dar por acabado lo que se teclea.
const TECLEO: std::time::Duration = std::time::Duration::from_millis(1_000);

/// ¿Se está tecleando un nombre? Un número o un espacio son entonces parte de él.
pub fn tecleando(s: &State) -> bool {
    let t = s.biblioteca.tecleado.as_ref();
    t.is_some_and(|(_, cuando)| cuando.elapsed() < TECLEO)
}

/// La última letra acaba de pulsarse, tarde lo que tarde en pintarse una escena en una prueba.
#[cfg(test)]
pub(crate) fn sin_pausa(s: &mut State) {
    if let Some((_, cuando)) = &mut s.biblioteca.tecleado {
        *cuando = std::time::Instant::now();
    }
}

/// Suma una letra a lo que se teclea. Dice por qué empieza lo que se busca, y si hay que pasar de lo que ya está puesto.
pub(crate) fn lo_tecleado(s: &mut State, letra: &str) -> (String, bool) {
    let sigue = tecleando(s);
    let letra = formato::llano(letra);
    let antes = s.biblioteca.tecleado.take().filter(|_| sigue);
    let escrito = antes.map_or_else(String::new, |(t, _)| t) + &letra;
    s.biblioteca.tecleado = Some((escrito.clone(), std::time::Instant::now()));
    let repetida = escrito.chars().count() > 1 && escrito.chars().all(|c| letra.starts_with(c));
    let pasa = repetida || escrito == letra;
    (if repetida { letra } else { escrito }, pasa)
}

/// Va a lo primero que empieza por lo que se teclea, como en el Finder. La misma letra repetida pasa de uno a
/// otro. Dice en qué puesto ha quedado.
pub fn teclear(s: &mut State, letra: &str) -> Option<usize> {
    let (busca, pasa) = lo_tecleado(s, letra);
    let b = &mut s.biblioteca;
    let mut orden: Vec<usize> = b.dibujadas.borrow().clone();
    if orden.is_empty() {
        orden = (0..b.entradas.len()).collect();
    }
    let aqui = orden.iter().position(|i| *i == b.actual);
    let desde = match aqui {
        // Escribiendo un nombre entero vale también la que ya está puesta.
        Some(p) if !b.elegidas.is_empty() => p + usize::from(pasa),
        _ => 0,
    };
    let va = |i: &usize| {
        let e = b.entradas.get(*i);
        e.is_some_and(|e| formato::llano(&e.titulo).starts_with(busca.as_str()))
    };
    let i = orden[desde.min(orden.len())..]
        .iter()
        .chain(&orden)
        .copied()
        .find(va)?;
    tocar(s, i, Toque::Sola);
    Some(i)
}

/// Lo que hay en la Papelera, y lo que ocupa cada cosa por su apunte.
pub type Tirados = (Vec<Papelera>, HashMap<i64, Vec<Bloque>>);

/// Lo que ha llegado del trabajo de fondo.
pub enum Noticia {
    /// El índice, leído entero.
    Indice(Box<obrero::Indice>),
    /// Lo averiguado de una obra.
    Obra(Box<averiguar::Llegada>),
    /// Toca volver a preguntar por las obras que no se pudieron saber.
    OtraVez,
    /// Entre las que se puede elegir al corregir una.
    Candidatas(
        averiguar::Pedido,
        Result<Vec<undaload_sources::fichas::detalle::Candidata>, String>,
    ),
    /// Las fichas, juntadas otra vez con lo que ha corregido la persona.
    Juntadas(Box<corregir::Juntadas>),
    /// Lo que hay que enseñar, y para qué vuelta se calculó.
    Calculado(u64, Option<Box<calculo::Respuesta>>),
    /// Se está mirando una carpeta entera, o ya no.
    Mirando(bool),
    /// Lo que hay en la Papelera, y qué vez se miró.
    Papelera(u64, Result<Tirados, String>),
    /// Hay algo más en la Papelera: volver a mirarla.
    Tirado,
    /// De las que se quitan juntas con ese número, esa ya no está, y si sus archivos han ido a la Papelera; o por qué
    /// no se ha podido.
    VaUna(u64, String, Result<bool, String>),
    /// Se ha contestado por todas las de ese número.
    Contestadas(u64),
    /// De los que se tiran juntos con ese número, ese archivo ya está en la Papelera.
    VaUnArchivo(u64, PathBuf),
    /// Tantas cosas de las que se tiraron ya no están en la Papelera, y no las ha sacado la app.
    YaNoEstan(usize),
    /// De las que se acaban de tirar juntas, tantos archivos se quedan donde están: los usa otra descarga.
    SeQuedan(usize),
    /// Se han quitado juntas esas descargas. Lo que se haya tirado de ellas se devuelve con esos apuntes. Si es una
    /// sola cosa, cómo se llama.
    Tiradas(Vec<String>, Vec<i64>, Option<String>),
    /// Unas descargas ya no están en la lista, sus archivos siguen donde estaban y se pueden reponer.
    FueraDeLaLista(acciones::FueraDeLaLista),
    /// No se ha podido leer el índice, y por qué.
    SinIndice(String),
    /// Una carpeta sin vigilar que tampoco se ha podido mirar; nada si ya se puede.
    SinMirar(Option<(PathBuf, String)>),
    /// Ha acabado algo que se hacía con archivos.
    Acabado(acciones::Acabado),
    /// Por dónde va.
    Avance(usize, usize),
    /// La portada de un archivo, con lo que mide; nada si no se puede leer.
    Miniatura((i64, i64), Option<((u32, u32), Vec<u8>)>),
    /// Lo que lleva hecho una conversión.
    Convertido(f32),
    /// Los lectores de tinta que hay conectados ahora.
    Lectores(Vec<undaload_engines::tinta::Aparato>),
    /// Lo que se propone para ordenar.
    Plan(Box<organizar::Plan>),
    /// Lo que hay en el Mac y no se enseña.
    Cerca(cerca::Cerca),
    Repetidos(repetidos::Noticia),
    /// Leídos unos cuantos de principio a fin, y cómo están.
    Enteros(enteros::Informe),
    /// Cuánto de una carpeta cuyo disco no aparece está en la que se ha elegido.
    Parecida(PathBuf, Result<undaload_engines::manager::Parecido, String>),
    /// La carpeta era una y ya es otra, y cuánto de ella no se ha podido llevar.
    Pasada(Result<(PathBuf, PathBuf, usize), String>),
    /// Cuántos libros y documentos faltan por leer por dentro.
    PorLeer(usize),
    /// Cómo se llama de verdad un libro o un disco, y lo que se buscaba.
    Ediciones(
        String,
        Result<Vec<undaload_sources::fichas::ediciones::Edicion>, String>,
    ),
    /// Lo que venía con una obra, y por cuál se preguntó.
    Venia((PathBuf, u64), Vec<junto::Suelto>),
    /// Dónde sale por dentro lo que se busca, y qué se buscaba.
    Hallados(String, Vec<undaload_engines::textos::Hallado>),
    /// Lo que ocupa de verdad cada archivo, y en qué vuelta se midió.
    Medidas(u64, HashMap<i64, Vec<Bloque>>),
}

impl std::fmt::Debug for Noticia {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(t!("Noticia de la Biblioteca"))
    }
}

/// Ha cambiado el índice sin pasar por la Biblioteca: lo que se tira desde Descargas deja de salir en ella.
fn releer(s: &State) {
    if let Some(obrero) = &s.biblioteca.obrero {
        obrero.releer();
    }
}

pub(crate) fn recibir(s: &mut State, noticia: Noticia) {
    match noticia {
        Noticia::Indice(indice) => {
            let vale = cambios::si_vale(s, indice);
            let Some(indice) = vale.and_then(|i| crate::tsunami::esperar(s, i)) else {
                return;
            };
            cambios::poner_saber(s, indice.hasta, indice.saber);
            let b = &mut s.biblioteca;
            b.indice_fallo = None;
            b.colecciones = indice.colecciones;
            b.carpetas = indice.carpetas;
            b.general = indice.general;
            cerca::repasar(s);
            let b = &mut s.biblioteca;
            if indice.vueltas_nuevas {
                cambios::poner_vueltas(&mut b.vueltas, indice.vueltas);
            }
            crate::vistos::seguir_a_los_movidos(s, &indice.preparado.fichas);
            // Al abrir está todo por ver: solo es nuevo lo que se acaba de deducir.
            let llevados = if indice.vueltas_nuevas {
                indice.llevados
            } else {
                parecidos::recien_llevados(s, &indice.preparado.fichas)
            };
            // Al abrir no llega nada: es lo que había.
            let repetidas = if indice.vueltas_nuevas {
                None
            } else {
                llegan::dicho(&llegan::repetidas(s, &indice.preparado.fichas))
            };
            let antes = s.biblioteca.poner(indice.preparado);
            s.entorno.lanzar(async move { drop(antes) });
            aparte::contar(s);
            crate::continuar::ensuciar(s);
            despejar::olvidar(s);
            apuntar_accesos(s);
            // Al abrir también: en el lateral solo sale si tiene algo.
            if indice.vueltas_nuevas || s.biblioteca.sitio == Sitio::Papelera {
                acciones::mirar_papelera(s);
            }
            crate::por_ver::al_llegar(s);
            crate::reglas::lo_que_llega(s);
            organizar::lo_que_llega(s);
            llegan::avisar(s, repetidas);
            parecidos::avisar(s, &llevados);
            averiguar::contar_las_mias(s);
            hechas::contar(s);
            averiguar::seguir(s);
            textos::seguir(s);
            crate::recuerdos::poner_al_dia(s);
        }
        Noticia::Calculado(vuelta, sale) => match sale {
            _ if vuelta != s.biblioteca.vuelta => {
                s.entorno.lanzar(async move { drop(sale) });
            }
            Some(sale) => {
                let antes = calculado(s, *sale);
                s.entorno.lanzar(async move { drop(antes) });
            }
            None => s.biblioteca.sucia = true,
        },
        Noticia::Mirando(mirando) => s.biblioteca.mirando = mirando,
        Noticia::Papelera(vez, _) if vez != s.biblioteca.papelera_vez => {}
        Noticia::Papelera(_, Ok((hay, ocupan))) => {
            s.biblioteca.papelera = hay;
            s.biblioteca.papelera_ocupa = ocupan;
            s.biblioteca.papelera_fallo = None;
        }
        // Lo que se enseñaba sigue ahí: vacía, parecería que se ha perdido.
        Noticia::Papelera(_, Err(motivo)) => s.biblioteca.papelera_fallo = Some(motivo),
        Noticia::Tirado => {
            releer(s);
            acciones::mirar_papelera(s);
        }
        Noticia::SeQuedan(cuantos) => s.biblioteca.se_quedan = cuantos,
        Noticia::YaNoEstan(cuantas) => acciones::ya_no_estan(s, cuantas),
        Noticia::VaUna(numero, id, fin) => crate::yendose::va_una(s, numero, &id, fin),
        Noticia::Contestadas(numero) => s.yendose.ha_contestado(numero),
        Noticia::VaUnArchivo(numero, ruta) => s.yendose.va_un_archivo(numero, &ruta),
        Noticia::Tiradas(ids, apuntes, una) => {
            releer(s);
            let hay = !apuntes.is_empty();
            acciones::tiradas(s, ids, apuntes, una);
            acciones::deshacer_si_se_pidio(s, hay);
        }
        Noticia::FueraDeLaLista(fuera) => acciones::fuera_de_la_lista(s, fuera),
        Noticia::SinIndice(motivo) => s.biblioteca.indice_fallo = Some(motivo),
        Noticia::SinMirar(cual) => s.biblioteca.sin_mirar = cual,
        Noticia::Acabado(acabado) => acciones::acabar(s, acabado),
        Noticia::Avance(van, total) => {
            if let Some((_, avance)) = &mut s.biblioteca.en_marcha {
                *avance = Some((van, total));
            }
        }
        Noticia::Miniatura(clave, hecha) => miniaturas::recibir(s, clave, hecha),
        Noticia::Convertido(parte) => {
            if let Some(c) = &mut s.biblioteca.convirtiendo {
                c.parte = Some(parte);
            }
        }
        Noticia::Lectores(hay) => s.biblioteca.lectores = hay,
        Noticia::Juntadas(j) => corregir::recibir(s, *j),
        Noticia::Obra(llegada) => averiguar::recibir(s, *llegada),
        Noticia::OtraVez => averiguar::otra_vez(s),
        Noticia::Candidatas(pedido, fin) => {
            s.biblioteca.averiguando.candidatas = Some((pedido, fin));
        }
        Noticia::Plan(plan) => organizar::recibir(s, *plan),
        Noticia::Medidas(vuelta, medidas) => despejar::recibir(s, vuelta, medidas),
        Noticia::Cerca(c) => cerca::recibir(s, c),
        Noticia::Repetidos(n) => repetidos::recibir(s, n),
        Noticia::Enteros(informe) => enteros::recibir(s, informe),
        Noticia::Parecida(vieja, hay) => acciones::parecida(s, vieja, hay),
        Noticia::Pasada(fin) => acciones::pasada(s, fin),
        Noticia::PorLeer(faltan) => {
            s.biblioteca.textos.faltan = faltan;
            if faltan == 0 {
                crate::recuerdos::han_leido(s);
            }
        }
        Noticia::Ediciones(pedido, fin) => suyos::recibir(s, &pedido, fin),
        Noticia::Venia(de, hay) => s.biblioteca.tambien.poner(&de, hay),
        Noticia::Hallados(texto, hallados) => textos::recibir(s, &texto, hallados),
    }
}

/// Apunta en el índice qué dice el análisis de cada descarga: es lo que se sabrá de sus archivos cuando ya no
/// esté en la lista.
pub(crate) fn apuntar_accesos(s: &mut State) {
    let mut nuevos = Vec::new();
    for (id, v) in &s.verificaciones {
        let acceso = match descarga::de_analisis(Some(v)) {
            Acceso::Libre => LIMPIO,
            Acceso::ConCuidado => SIN_GARANTIAS,
            // Aunque antes se diera por limpio: al quitarla de la lista no puede volver a abrirse.
            Acceso::No if crate::reproduccion::con_malware(s, id) => CON_MALWARE,
            Acceso::No => continue,
        };
        if s.biblioteca.apuntados.get(id) != Some(&acceso) {
            nuevos.push((id.clone(), acceso));
        }
    }
    // Hasta que su archivo está en el índice no hay dónde apuntarlo.
    nuevos.retain(|(id, _)| s.biblioteca.rutas.descargas().contains(id));
    if nuevos.is_empty() {
        return;
    }
    s.biblioteca.apuntados.extend(nuevos.iter().cloned());
    // De las que no se dieron por buenas enteras, los que sí salieron limpios.
    let dudosas: HashSet<&str> = nuevos
        .iter()
        .filter(|(id, acceso)| *acceso == SIN_GARANTIAS && s.por_tandas.contains_key(id))
        .map(|(id, _)| id.as_str())
        .collect();
    let limpios: Vec<i64> = if dudosas.is_empty() {
        Vec::new()
    } else {
        let filas = filas_por_id(s);
        let fichas = s.biblioteca.fichas.iter();
        fichas
            .filter(|f| f.e.descarga.as_deref().is_some_and(|d| dudosas.contains(d)))
            .filter(|f| acceso(s, fila_de(&filas, &f.e), &f.e) == Acceso::Libre)
            .map(|f| f.e.id)
            .collect()
    };
    let motores = s.entorno.motores();
    s.entorno.en_fila(move || {
        for (id, acceso) in nuevos {
            if let Err(e) = motores.store().guardar_acceso(&id, acceso) {
                undaload_sistema::diario::anotar("biblioteca", e);
            }
        }
        if let Err(e) = motores.store().guardar_acceso_de_varios(&limpios, LIMPIO) {
            undaload_sistema::diario::anotar("biblioteca", e);
        }
    });
}

/// ¿Era para adultos lo que está en la Papelera? Allí tampoco se dice su nombre.
pub fn tirado_de_adultos(b: &Biblioteca, p: &Papelera) -> bool {
    let suya = b
        .fichas
        .iter()
        .find(|f| f.e.tirado != 0 && (f.e.ruta == p.a || f.e.ruta == p.de));
    suya.map_or_else(
        || crate::continuar::identificar(&p.de).es_adulta(),
        |f| f.adulta,
    )
}

/// Cuántos se ven de una colección.
pub fn a_la_vista_en(b: &Biblioteca, c: &Coleccion) -> usize {
    let suyas = c.elementos.iter().filter_map(|id| b.ficha(*id));
    calculo::obras_en(suyas.filter(|f| f.en_lo_de_la_persona(b.sale) && f.e.tirado == 0))
}

/// Los grupos de una clase, con cuántos tienen, para la segunda columna.
pub fn grupos_de(b: &Biblioteca, clase: Clase) -> Vec<(lectura::Grupo, usize)> {
    let mut hay: BTreeMap<&str, (&lectura::Grupo, usize)> = BTreeMap::new();
    for f in b
        .fichas
        .iter()
        .filter(|f| f.l.clase == clase && f.e.tirado == 0 && f.con_lo_demas(b.sale))
    {
        if let Some(g) = &f.l.grupo {
            hay.entry(&g.clave).or_insert((g, 0)).1 += 1;
        }
    }
    let mut hay: Vec<_> = hay.into_values().map(|(g, n)| (g.clone(), n)).collect();
    hay.sort_by_cached_key(|(g, _)| crate::reproduccion::natural(&formato::llano(&g.titulo)));
    hay
}

/// Los archivos de la última columna: los del grupo o, sin él, los que no tienen ninguno.
pub fn del_camino(b: &Biblioteca) -> Vec<i64> {
    let Some(clase) = b.camino.clase else {
        return Vec::new();
    };
    let mut ids: Vec<i64> = b
        .fichas
        .iter()
        .filter(|f| f.l.clase == clase && f.e.tirado == 0 && f.con_lo_demas(b.sale))
        .filter(|f| f.l.grupo.as_ref().map(|g| &g.clave) == b.camino.grupo.as_ref())
        .map(|f| f.e.id)
        .collect();
    ids.sort_by_key(|id| {
        let i = b.por_id.get(id).copied().unwrap_or_default();
        b.puestos.en_su_grupo(&b.fichas[i], i)
    });
    ids
}

/// ¿Está esa ruta en alguna de las carpetas que se miran?
pub fn se_mira(b: &Biblioteca, ruta: &Path) -> bool {
    b.carpetas
        .iter()
        .map(|(c, _)| c)
        .chain(&b.general)
        .any(|c| ruta.starts_with(c))
}

#[cfg(test)]
pub(crate) mod gestos;
#[cfg(test)]
pub(crate) mod tests;
#[cfg(test)]
mod tests_cambios;
#[cfg(test)]
mod tests_sitio;
