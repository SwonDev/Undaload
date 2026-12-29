//! Las miniaturas que se están enseñando: se componen fuera del hilo de la ventana, solo las que se ven, y se
//! guardan. Mientras una llega se ve su mar; después entra con una ola, una vez. Un dibujo no se cambia por
//! otro: si una obra tiene imagen de camino, se espera por ella.
//!
//! Las que salen de una imagen se guardan en el Mac con un nombre que no dice de qué son. Con la búsqueda
//! privada no se escribe ninguna. De lo de adultos no se
//! dibuja su imagen, y su título solo da el ambiente, y solo donde ya se enseña ([`con_su_ambiente`]).
//!
//! El título que el léxico no entiende se compara por su significado, si el modelo está en este Mac. Si tarda, se ve
//! mientras el dibujo que tendría sin él: solo olas parecen un dibujo roto. Lo que
//! se decide así se apunta, y también lo que no ha quedado claro: la misma obra no cambia de dibujo de un día a
//! otro. Si el modelo aún no estaba, lo de ese día vale hasta cerrar.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use rune::{Image, Live, Pixels};
use undaload_brain::significado::Significado;
use undaload_engines::guardado;
use undaload_estampas::acabado::Figura;
use undaload_estampas::{
    Certeza, Clase, Detalle, Mapa, Obra, Tinta, VERSION, de_palabras_pegadas, elegir, entender,
    semilla, significados, sin_entrega,
};
use undaload_sources::Category;
use undaload_sources::veto::{self, Donde};

use crate::runtime::{Buzon, Evento};
use crate::state::State;

/// Hasta este alto, en puntos, se dibujan con menos cosas y más grandes.
const PEQUENA: f32 = 64.0;
/// Lo que ocupan en memoria, en bytes. Las pequeñas, unos 25 KB: caben las de una búsqueda larga.
const EN_MEMORIA: usize = 40 << 20;
/// Las que se componen de una vez, para que las primeras no esperen a las demás.
const DE_UNA_VEZ: usize = 24;
/// Los hilos que se ocupan de ellas a la vez.
const A_LA_VEZ: usize = 2;
/// Las de imagen que se guardan en el Mac, a unos 6 KB cada una.
const EN_DISCO: usize = 4_000;
/// Lo que se espera por una imagen que está de camino, o por el significado de un título, antes de dibujar lo que ya se
/// sabe. Lo guardado llega mucho antes, así que al abrir la app no se ve un dibujo y luego otro.
const PACIENCIA: Duration = Duration::from_millis(700);
/// Segundos que tarda la ola con la que llegan: lo mismo que la de siempre.
const LLEGADA: f32 = 1.3;

/// La imagen de verdad de una obra.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Foto<'a> {
    /// No tiene: se dibuja lo que dice su título.
    No,
    /// Está de camino.
    Espera,
    /// Se tiene, con ese número, y se está volviendo a abrir: sigue su dibujo.
    Soltada(u64),
    /// Aquí está, con un número propio.
    Lista(Puntos<'a>, u64),
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Puntos<'a> {
    Imagen(&'a Image),
    Sueltos(&'a Pixels),
}

impl<'a> Puntos<'a> {
    pub(crate) fn pixels(self) -> &'a Pixels {
        match self {
            Self::Imagen(i) => i.pixels(),
            Self::Sueltos(p) => p,
        }
    }
}

/// Una miniatura lista para darle el acabado.
#[derive(Clone, Debug)]
pub(crate) struct Estampa {
    pub puntos: Pixels,
    /// Lo que ocupa a lo ancho quien sale; cero, que se corte donde toque.
    pub ocupa: f32,
    pub tinta: Tinta,
    /// La ola con la que llega, si está llegando.
    pub llega: Option<Live<f32>>,
    /// El dibujo que había, que la ola se va llevando, y lo que ocupa.
    pub antes: Option<(Pixels, f32)>,
    /// Por dónde va quien sale, si se sabe.
    pub figura: Option<Figura>,
}

impl Estampa {
    /// Lo que se ve mientras llega la suya.
    pub(crate) fn mar() -> Self {
        Self::fija(&Pixels::from_rgba(2, 2, [0, 0, 0, 255].repeat(4)))
    }

    /// Una que ya está hecha y no cambia.
    pub(crate) fn fija(puntos: &Pixels) -> Self {
        Self {
            puntos: puntos.clone(),
            ocupa: 0.0,
            tinta: Tinta::Cualquiera,
            llega: None,
            antes: None,
            figura: None,
        }
    }
}

/// Los puntos de una y con qué tintas va. Pasa de un hilo a otro.
#[derive(Debug)]
pub(crate) struct Compuesta(Mapa, Tinta);

impl From<Compuesta> for Estampa {
    fn from(Compuesta(mapa, tinta): Compuesta) -> Self {
        Self {
            puntos: Pixels::from_rgba(mapa.ancho, mapa.alto, mapa.rgba()),
            ocupa: mapa.ocupa,
            tinta,
            llega: None,
            antes: None,
            figura: Some(Figura::de(&mapa)),
        }
    }
}

/// La de un título, a su tamaño grande y sin preguntar por su significado. Tarda: fuera del hilo de la ventana.
pub(crate) fn del_titulo(categoria: Category, titulo: &str) -> Compuesta {
    let escena = entender(&obra(categoria, titulo)).escena;
    Compuesta(Mapa::de(&escena, Detalle::Todo), escena.tinta)
}

type Clave = (u64, Detalle);

/// Lo que hay que componer.
#[derive(Debug)]
enum Encargo {
    Titulo {
        titulo: String,
        clase: Clase,
        genero: Option<String>,
        autor: Option<String>,
        variacion: u16,
        ambiente: bool,
    },
    Imagen(Image),
    Puntos(Pixels),
}

/// Una recién compuesta. Nada si no se ha podido sacar de su imagen.
type Hecha = (Clave, Option<(Mapa, Tinta)>);

/// Lo que llega de componerlas.
#[derive(Debug)]
pub struct Entrega {
    hechas: Vec<Hecha>,
    /// Lo que se ha decidido por el significado: qué sujeto le toca a cada título, o ninguno.
    decididas: Vec<(u64, Option<Eleccion>)>,
    /// El que las hacía ha terminado.
    acaba: bool,
}

#[derive(Debug)]
enum Estado {
    Pidiendo,
    Lista {
        estampa: Box<Estampa>,
        ocupa: usize,
        /// Con qué tanda llega.
        tanda: Option<usize>,
    },
    /// Su imagen no dice nada: vale lo del título.
    SinFoto,
}

#[derive(Debug)]
struct Guardada {
    estado: Estado,
    /// Cuándo se dibujó por última vez.
    vista: Cell<u64>,
}

/// Las que llegan juntas entran con la misma ola.
#[derive(Debug)]
struct Tanda {
    avance: Live<f32>,
    antes: Option<f64>,
}

pub struct Estampas {
    buzon: Option<Buzon>,
    hechas: RefCell<HashMap<Clave, Guardada>>,
    faltan: RefCell<Vec<(Clave, Encargo)>>,
    /// Desde cuándo se espera por la imagen de cada obra.
    esperan: RefCell<HashMap<u64, Instant>>,
    /// Hay que volver a mirar cuando se acabe la paciencia.
    avisar: Cell<bool>,
    ocupan: usize,
    trabajando: usize,
    /// Cuántas veces se ha compuesto la ventana.
    vuelta: Cell<u64>,
    tandas: Vec<Tanda>,
    /// Las que ya han entrado una vez: si vuelven, están sin más.
    entradas: HashSet<Clave>,
    decididas: Decididas,
    /// Se ha leído lo que se decidió otros días.
    leidas: bool,
    /// Se componen al pedirlas, sin hilos.
    en_el_acto: bool,
    /// Y así se quedan: una captura es un solo fotograma, y no hay otro en el que llegar.
    para_capturas: bool,
    mar: Pixels,
}

impl Default for Estampas {
    fn default() -> Self {
        Self {
            buzon: None,
            hechas: RefCell::default(),
            faltan: RefCell::default(),
            esperan: RefCell::default(),
            avisar: Cell::default(),
            ocupan: 0,
            trabajando: 0,
            vuelta: Cell::default(),
            tandas: Vec::new(),
            entradas: HashSet::new(),
            decididas: Decididas::default(),
            leidas: false,
            en_el_acto: true,
            para_capturas: false,
            mar: Pixels::from_rgba(2, 2, [0, 0, 0, 255].repeat(4)),
        }
    }
}

impl std::fmt::Debug for Estampas {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Estampas")
            .field("hechas", &self.hechas.borrow().len())
            .finish_non_exhaustive()
    }
}

/// Lo que se sabe de una obra cuando solo hay su título y su clase.
pub(crate) fn obra(categoria: Category, titulo: &str) -> Obra<'_> {
    Obra {
        titulo,
        clase: match categoria {
            Category::Movies => Clase::Pelicula,
            Category::Tv | Category::Anime => Clase::Serie,
            Category::Music => Clase::Musica,
            Category::Games => Clase::Juego,
            Category::Libros => Clase::Libro,
            Category::Programas => Clase::Programa,
            Category::Android => Clase::Movil,
            Category::Recursos => Clase::Recurso,
            Category::Modelos => Clase::Modelo,
            Category::Adult => Clase::Adultos,
            Category::Otros => Clase::Otro,
        },
        genero: None,
        autor: None,
        variacion: temporada(titulo),
        ambiente: false,
    }
}

/// La misma, dejando leer el ambiente de lo que es para adultos: solo donde se enseña su título, y nunca si el
/// filtro de menores lo aparta. De lo demás no cambia nada.
pub(crate) fn con_su_ambiente<'a>(obra: Obra<'a>, entero: &str) -> Obra<'a> {
    thread_local! {
        /// Leer un título con el filtro cuesta, y se pide en cada fotograma.
        static VETADAS: RefCell<HashMap<u64, bool>> = RefCell::new(HashMap::new());
    }
    const GUARDADAS: usize = 4_000;
    let vetada = || {
        let textos = [entero, obra.titulo].into_iter().chain(obra.genero);
        let clave = textos
            .clone()
            .fold(0, |h: u64, t| h.rotate_left(23) ^ semilla(t));
        VETADAS.with_borrow_mut(|vetadas| {
            if vetadas.len() >= GUARDADAS {
                vetadas.clear();
            }
            *vetadas
                .entry(clave)
                .or_insert_with(|| veto::alguno(textos, Donde::EntreAdultos))
        })
    };
    Obra {
        ambiente: obra.clase == Clase::Adultos && !vetada(),
        ..obra
    }
}

/// La temporada que dice un título ya leído: «Silo · T3 · E4».
fn temporada(titulo: &str) -> u16 {
    titulo
        .split(" · ")
        .skip(1)
        .find_map(|p| p.strip_prefix('T')?.parse().ok())
        .unwrap_or(0)
}

/// Con qué número se guarda la de una obra.
pub(crate) fn clave_de(obra: &Obra<'_>) -> u64 {
    // Uno detrás de otro sin juntarlos en un texto: se pide en cada fotograma.
    [
        obra.titulo,
        obra.genero.unwrap_or("\u{1}"),
        obra.autor.unwrap_or("\u{1}"),
    ]
    .iter()
    .fold(
        obra.clase as u64 ^ u64::from(obra.variacion) << 8 ^ u64::from(obra.ambiente) << 32,
        |h, t| h.rotate_left(23).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ semilla(t),
    )
}

impl Estampas {
    /// Las de las capturas: están hechas en el mismo fotograma en que se piden.
    pub fn para_capturas() -> Self {
        Self {
            para_capturas: true,
            ..Self::default()
        }
    }

    /// A quién se avisa cuando falta alguna. Desde aquí se componen en otros hilos.
    pub(crate) fn encender(&mut self, buzon: Buzon) {
        self.buzon = Some(buzon);
        self.en_el_acto = self.para_capturas;
    }

    /// La ventana se vuelve a componer: lo que no se pida desde ahora ya no se ve.
    pub(crate) fn otra_vuelta(&self) {
        self.vuelta.set(self.vuelta.get() + 1);
    }

    /// La de una obra, para enseñarla a ese alto. Si aún no está, se pide y se da su mar.
    pub(crate) fn de(&self, obra: &Obra<'_>, foto: Foto<'_>, alto: f32) -> Estampa {
        self.hecha(obra, foto, alto)
            .unwrap_or_else(|| Estampa::fija(&self.mar))
    }

    /// Lo mismo, pero nada mientras no esté.
    pub(crate) fn hecha(&self, obra: &Obra<'_>, foto: Foto<'_>, alto: f32) -> Option<Estampa> {
        let detalle = if alto < PEQUENA {
            Detalle::Poco
        } else {
            Detalle::Todo
        };
        // De lo de adultos no se dibuja nada que se reconozca.
        match foto {
            Foto::Lista(puntos, numero) if obra.clase != Clase::Adultos => {
                let clave = (numero, detalle);
                let encargo = || match puntos {
                    Puntos::Imagen(i) => Encargo::Imagen(i.clone()),
                    Puntos::Sueltos(p) => Encargo::Puntos(p.clone()),
                };
                let del_titulo = (clave_de(obra), detalle);
                match self.mirar(clave, encargo) {
                    Some(mut estampa) => {
                        self.esperan.borrow_mut().remove(&del_titulo.0);
                        // Si ya se veía el dibujo de su título, la ola que la trae se lo lleva.
                        if estampa.llega.as_ref().is_some_and(|v| v.get() < 1.0) {
                            let antes = self.ya_hecha(del_titulo);
                            estampa.antes = antes.map(|a| (a.puntos, a.ocupa));
                        }
                        return Some(estampa);
                    }
                    // Mientras se pasa a puntos sigue lo que hubiera.
                    None if !self.sin_foto(clave) => return self.ya_hecha(del_titulo),
                    None => {}
                }
            }
            Foto::Soltada(numero) if obra.clase != Clase::Adultos => {
                let del_titulo = (clave_de(obra), detalle);
                return self
                    .ya_hecha((numero, detalle))
                    .or_else(|| self.ya_hecha(del_titulo));
            }
            Foto::Espera if obra.clase != Clase::Adultos && self.con_paciencia(obra) => {
                return None;
            }
            _ => {}
        }
        let encargo = || Encargo::Titulo {
            titulo: obra.titulo.to_owned(),
            clase: obra.clase,
            genero: obra.genero.map(str::to_owned),
            autor: obra.autor.map(str::to_owned),
            variacion: obra.variacion,
            ambiente: obra.ambiente,
        };
        self.mirar((clave_de(obra), detalle), encargo)
    }

    /// ¿Se espera todavía por su imagen? Pasado un momento se dibuja su título: el cartel de una película puede tardar, y
    /// unas olas sin nada parecen un dibujo roto.
    fn con_paciencia(&self, obra: &Obra<'_>) -> bool {
        if self.en_el_acto {
            return true;
        }
        let ahora = Instant::now();
        let mut esperan = self.esperan.borrow_mut();
        let sin_mirar = esperan.is_empty();
        let desde = *esperan.entry(clave_de(obra)).or_insert(ahora);
        let espera = ahora.duration_since(desde) < PACIENCIA;
        // Que alguien vuelva a mirar cuando se acabe.
        if espera
            && (sin_mirar || desde == ahora)
            && !self.avisar.replace(true)
            && let Some(buzon) = &self.buzon
        {
            buzon.despertar();
        }
        espera
    }

    /// La que ya se tiene, sin pedirla.
    fn ya_hecha(&self, clave: Clave) -> Option<Estampa> {
        let hechas = self.hechas.borrow();
        let g = hechas.get(&clave)?;
        g.vista.set(self.vuelta.get());
        match &g.estado {
            Estado::Lista { estampa, .. } => Some(Estampa::clone(estampa)),
            Estado::Pidiendo | Estado::SinFoto => None,
        }
    }

    /// ¿Hay quien traiga las imágenes que faltan? En las capturas no: no se espera por ellas.
    pub(crate) fn espera(&self) -> bool {
        !self.en_el_acto
    }

    /// ¿Están puestas todas las pedidas, sin ninguna a medio llegar? Quien cuenta fotogramas espera a esto: la ola con la que
    /// llegan los pide de verdad.
    #[must_use]
    pub fn puestas(&self) -> bool {
        let por_su_imagen = |desde: &Instant| desde.elapsed() < PACIENCIA * 2;
        self.trabajando == 0
            && self.faltan.borrow().is_empty()
            && !self.esperan.borrow().values().any(por_su_imagen)
            && self.tandas.iter().all(|t| t.avance.get() >= 1.0)
    }

    fn sin_foto(&self, clave: Clave) -> bool {
        let hechas = self.hechas.borrow();
        matches!(hechas.get(&clave).map(|g| &g.estado), Some(Estado::SinFoto))
    }

    fn mirar(&self, clave: Clave, encargo: impl FnOnce() -> Encargo) -> Option<Estampa> {
        if let Some(g) = self.hechas.borrow().get(&clave) {
            g.vista.set(self.vuelta.get());
            return match &g.estado {
                Estado::Lista { estampa, .. } => Some(Estampa::clone(estampa)),
                Estado::Pidiendo | Estado::SinFoto => None,
            };
        }
        if self.en_el_acto {
            let hecha = componer(&encargo(), clave, &self.decididas, None)
                .ok()
                .flatten();
            let estado = estado_de(hecha, None);
            let vista = Cell::new(self.vuelta.get());
            let mut hechas = self.hechas.borrow_mut();
            let g = hechas.entry(clave).or_insert(Guardada { estado, vista });
            return match &g.estado {
                Estado::Lista { estampa, .. } => Some(Estampa::clone(estampa)),
                Estado::Pidiendo | Estado::SinFoto => None,
            };
        }
        let mut faltan = self.faltan.borrow_mut();
        if !faltan.iter().any(|(c, _)| *c == clave) {
            faltan.push((clave, encargo()));
            // Al dibujar no se puede componer: que alguien venga a por ella.
            if let Some(buzon) = self.buzon.as_ref().filter(|_| faltan.len() == 1) {
                buzon.despertar();
            }
        }
        None
    }

    fn poner(&mut self, clave: Clave, estado: Estado) {
        if let Estado::Lista { ocupa, .. } = &estado {
            self.ocupan += ocupa;
        }
        let vista = Cell::new(self.vuelta.get());
        let antes = self
            .hechas
            .get_mut()
            .insert(clave, Guardada { estado, vista });
        if let Some(Guardada {
            estado: Estado::Lista { ocupa, .. },
            ..
        }) = antes
        {
            self.ocupan -= ocupa;
        }
    }

    /// Suelta las que hace más que no se ven, y de sobra, para no hacerlo con cada una que llega.
    fn soltar(&mut self) {
        if self.ocupan <= EN_MEMORIA {
            return;
        }
        let ahora = self.vuelta.get();
        let hechas = self.hechas.get_mut();
        let mut viejas: Vec<(u64, Clave, usize)> = hechas
            .iter()
            .filter_map(|(c, g)| match &g.estado {
                Estado::Lista { ocupa, .. } if g.vista.get() < ahora => {
                    Some((g.vista.get(), *c, *ocupa))
                }
                _ => None,
            })
            .collect();
        viejas.sort_unstable_by_key(|(vista, ..)| *vista);
        for (_, clave, ocupa) in viejas {
            if self.ocupan <= EN_MEMORIA / 4 * 3 {
                break;
            }
            hechas.remove(&clave);
            self.ocupan -= ocupa;
        }
    }

    /// Una tanda nueva, para las que acaban de llegar.
    fn tanda(&mut self) -> usize {
        let nueva = Tanda {
            avance: Live::new(0.0),
            antes: None,
        };
        // La que ya ha pasado se vuelve a usar: nadie la está mirando.
        match self.tandas.iter().position(|t| t.avance.get() >= 1.0) {
            Some(i) => {
                self.olvidar_tanda(i);
                self.tandas[i] = nueva;
                i
            }
            None => {
                self.tandas.push(nueva);
                self.tandas.len() - 1
            }
        }
    }

    /// Las de una tanda que ha pasado se quedan quietas.
    fn olvidar_tanda(&mut self, i: usize) {
        for g in self.hechas.get_mut().values_mut() {
            if let Estado::Lista { estampa, tanda, .. } = &mut g.estado
                && *tanda == Some(i)
            {
                *tanda = None;
                estampa.llega = None;
                estampa.antes = None;
            }
        }
    }

    /// Lleva las olas de las que llegan hasta `ahora`; con `calma`, entran sin más. Devuelve si hace falta otro
    /// fotograma.
    #[must_use]
    pub fn avanzar(&mut self, ahora: f64, visible: bool, calma: bool) -> bool {
        let mut sigue = false;
        for t in &mut self.tandas {
            if t.avance.get() >= 1.0 {
                continue;
            }
            if calma || !visible {
                t.avance.set(1.0);
                continue;
            }
            let dt = t
                .antes
                .replace(ahora)
                .map_or(0.0, |antes| (ahora - antes).clamp(0.0, 0.05)) as f32;
            t.avance.set((t.avance.get() + dt / LLEGADA).min(1.0));
            sigue = true;
        }
        sigue
    }
}

fn estado_de(hecha: Option<(Mapa, Tinta)>, llega: Option<(usize, Live<f32>)>) -> Estado {
    let Some((mapa, tinta)) = hecha else {
        return Estado::SinFoto;
    };
    let rgba = mapa.rgba();
    let ocupa = rgba.len();
    let (tanda, llega) = llega.unzip();
    Estado::Lista {
        estampa: Box::new(Estampa {
            puntos: Pixels::from_rgba(mapa.ancho, mapa.alto, rgba),
            ocupa: mapa.ocupa,
            tinta,
            llega,
            antes: None,
            figura: Some(Figura::de(&mapa)),
        }),
        ocupa,
        tanda,
    }
}

/// Quién sale por lo que significa un título y, si hay dos igual de cerca, quién le acompaña.
type Eleccion = (&'static str, Option<&'static str>);
/// Qué le toca a cada título que no entiende el léxico; nada, si su significado tampoco lo aclara.
type Decididas = HashMap<u64, Option<Eleccion>>;

/// El léxico no entiende ese título, y aún no se ha mirado su significado.
struct Duda(String);

/// Hace una. Las de imagen, si ya se hicieron otro día, se leen de `carpeta`.
fn componer(
    encargo: &Encargo,
    clave: Clave,
    decididas: &Decididas,
    carpeta: Option<&Carpeta>,
) -> Result<Option<(Mapa, Tinta)>, Duda> {
    match encargo {
        Encargo::Titulo {
            titulo,
            clase,
            genero,
            autor,
            variacion,
            ambiente,
        } => {
            let obra = Obra {
                titulo,
                clase: *clase,
                genero: genero.as_deref(),
                autor: autor.as_deref(),
                variacion: *variacion,
                ambiente: *ambiente,
            };
            let entendido = entender(&obra);
            let mut escena = entendido.escena;
            if entendido.certeza < Certeza::Autor && *clase != Clase::Adultos {
                let limpio = sin_adornos(titulo);
                match decididas.get(&semilla(&limpio)) {
                    None if carpeta.is_some() => return Err(Duda(limpio)),
                    Some(Some((sujeto, segundo))) => {
                        escena = escena
                            .clone()
                            .con_sujeto(sujeto, *segundo)
                            .unwrap_or(escena);
                    }
                    _ => {}
                }
            }
            // Sin nadie que salga, por si es que lleva las palabras pegadas.
            if escena.sujeto.is_empty() {
                escena = de_palabras_pegadas(&obra).unwrap_or(escena);
            }
            Ok(Some((Mapa::de(&escena, clave.1), escena.tinta)))
        }
        Encargo::Imagen(_) | Encargo::Puntos(_) => Ok(de_su_imagen(encargo, clave, carpeta)),
    }
}

/// El título sin el año, la temporada ni lo que va entre corchetes: lo que se compara por su significado.
fn sin_adornos(titulo: &str) -> String {
    // Una secuela significa lo que la primera, que por eso se le parece.
    if let Some(raiz) = sin_entrega(titulo) {
        return raiz;
    }
    let solo = titulo.split(" · ").next().unwrap_or(titulo);
    let mut dentro = 0_u32;
    let limpio: String = solo
        .chars()
        .filter(|c| {
            dentro += u32::from(matches!(c, '(' | '['));
            let fuera = dentro == 0;
            dentro -= u32::from(matches!(c, ')' | ']') && dentro > 0);
            fuera
        })
        .collect();
    let limpio = limpio.trim();
    if limpio.is_empty() { solo } else { limpio }.to_owned()
}

fn de_su_imagen(
    encargo: &Encargo,
    clave: Clave,
    carpeta: Option<&Carpeta>,
) -> Option<(Mapa, Tinta)> {
    if let Some(mapa) = carpeta.and_then(|c| c.leer(clave)) {
        return Some((mapa, Tinta::Cualquiera));
    }
    let puntos = match encargo {
        Encargo::Imagen(imagen) => {
            // Se está abriendo en otro hilo; este no es el de la ventana y puede esperar.
            imagen.wait().ok()?;
            imagen.pixels()
        }
        Encargo::Puntos(puntos) => puntos,
        Encargo::Titulo { .. } => return None,
    };
    let (ancho, alto, rgba) = puntos.to_rgba()?;
    let mirada = undaload_engines::taller::mirar(ancho as usize, alto as usize, &rgba);
    let mapa = Mapa::de_foto(ancho as usize, alto as usize, &rgba, &mirada, clave.1)?;
    if let Some(carpeta) = carpeta {
        carpeta.guardar(clave, &mapa);
    }
    Some((mapa, Tinta::Cualquiera))
}

/// Dónde se guardan las que salen de una imagen.
#[derive(Clone, Debug)]
struct Carpeta {
    ruta: PathBuf,
    /// Con la búsqueda privada se leen las que haya, pero no se deja ninguna nueva.
    escribe: bool,
}

impl Carpeta {
    fn archivo(&self, (clave, detalle): Clave) -> PathBuf {
        let tamano = if detalle == Detalle::Todo { 'g' } else { 'p' };
        self.ruta
            .join(format!("{clave:016x}-{tamano}{VERSION}.png"))
    }

    fn leer(&self, clave: Clave) -> Option<Mapa> {
        let datos = std::fs::read(self.archivo(clave)).ok()?;
        let imagen = rune::image::png_rgba8(&datos).ok()?;
        let (ancho, alto) = imagen.dimensions();
        let ancha = if clave.1 == Detalle::Todo { 200 } else { 100 };
        if ancho != ancha || alto != ancha * 62 / 100 {
            return None;
        }
        let crudo = imagen.into_raw();
        let plano = |canal: usize| crudo.iter().skip(canal).step_by(4).copied().collect();
        Some(Mapa {
            ancho,
            alto,
            sujeto: plano(0),
            detras: plano(1),
            // Va en todos los puntos: con mirar uno basta.
            ocupa: f32::from(crudo[2]) / 255.0,
        })
    }

    fn guardar(&self, clave: Clave, mapa: &Mapa) {
        if !self.escribe || std::fs::create_dir_all(&self.ruta).is_err() {
            return;
        }
        let ocupa = (mapa.ocupa * 255.0).round() as u8;
        let mut rgba = mapa.rgba();
        for p in rgba.as_chunks_mut::<4>().0 {
            p[2] = ocupa;
        }
        if let Ok(png) = rune::image::encode_png_rgba8(mapa.ancho, mapa.alto, &rgba) {
            // Si no se puede escribir, otro día se vuelve a hacer.
            let _ = guardado::guardar(&self.archivo(clave), &png);
        }
    }

    fn archivo_de_decididas(&self) -> PathBuf {
        self.ruta.join(format!("significados-{VERSION}.json"))
    }

    /// Lo que se decidió otros días. Los títulos no están: solo un número de cada uno.
    fn leer_decididas(&self) -> Decididas {
        let leido = std::fs::read(self.archivo_de_decididas()).unwrap_or_default();
        let hay: HashMap<u64, Option<(String, Option<String>)>> =
            serde_json::from_slice(&leido).unwrap_or_default();
        let conocido = |s: &str| Some(significados().iter().find(|x| x.sujeto == s)?.sujeto);
        hay.into_iter()
            .map(|(t, elegido)| {
                let suyo = elegido.and_then(|(primero, segundo)| {
                    Some((conocido(&primero)?, segundo.and_then(|s| conocido(&s))))
                });
                (t, suyo)
            })
            .collect()
    }

    fn apuntar_decididas(&self, decididas: &Decididas) {
        if !self.escribe || std::fs::create_dir_all(&self.ruta).is_err() {
            return;
        }
        // Otro lote ha podido apuntar las suyas mientras tanto.
        let mut todas = self.leer_decididas();
        todas.extend(decididas);
        if let Ok(texto) = serde_json::to_vec(&todas) {
            // Si no se puede escribir, otro día se vuelve a decidir.
            let _ = guardado::guardar(&self.archivo_de_decididas(), &texto);
        }
    }

    /// Deja las últimas, si hay demasiadas.
    fn limpiar(&self) {
        let Ok(hay) = std::fs::read_dir(&self.ruta) else {
            return;
        };
        let mut hay: Vec<_> = hay
            .flatten()
            .filter(|a| a.path().extension().is_some_and(|x| x == "png"))
            .filter_map(|a| Some((a.metadata().ok()?.modified().ok()?, a.path())))
            .collect();
        if hay.len() <= EN_DISCO {
            return;
        }
        hay.sort_unstable();
        let sobran = hay.len() - EN_DISCO / 4 * 3;
        for (_, ruta) in hay.drain(..sobran) {
            let _ = std::fs::remove_file(ruta);
        }
    }
}

fn carpeta(s: &State) -> Option<Carpeta> {
    s.entorno.junto_a_ajustes("estampas").map(|ruta| Carpeta {
        ruta,
        escribe: !s.preferencias.privada,
    })
}

/// Encarga las que se han echado en falta, empezando por las últimas: son las que se están viendo.
pub(crate) fn pedir(s: &mut State) {
    if s.estampas.avisar.replace(false) {
        let buzon = s.entorno.buzon();
        s.entorno.runtime.spawn(async move {
            tokio::time::sleep(PACIENCIA + Duration::from_millis(30)).await;
            buzon.despertar();
        });
    }
    if s.estampas.faltan.get_mut().is_empty() {
        return;
    }
    let carpeta = carpeta(s);
    let significado = s.entorno.significado_listo(&s.significado);
    let significado = significado.filter(|_| !s.hueco.hace_sitio());
    let e = &mut s.estampas;
    if !std::mem::replace(&mut e.leidas, true)
        && let Some(carpeta) = &carpeta
    {
        e.decididas.extend(carpeta.leer_decididas());
    }
    while e.trabajando < A_LA_VEZ && !e.faltan.get_mut().is_empty() {
        let faltan = e.faltan.get_mut();
        let desde = faltan.len().saturating_sub(DE_UNA_VEZ);
        let lote: Vec<(Clave, Encargo)> = faltan.drain(desde..).collect();
        for (clave, _) in &lote {
            e.poner(*clave, Estado::Pidiendo);
        }
        e.trabajando += 1;
        let (buzon, carpeta) = (s.entorno.buzon(), carpeta.clone());
        let (significado, decididas) = (significado.clone(), e.decididas.clone());
        s.entorno.runtime.spawn(async move {
            let entrega = hacer(lote, decididas, carpeta, significado, &buzon).await;
            buzon.enviar(Evento::Estampas(entrega));
        });
    }
}

/// Hace un lote. Las que se entienden salen enseguida; las dudosas esperan a que se compare su significado.
async fn hacer(
    lote: Vec<(Clave, Encargo)>,
    mut decididas: Decididas,
    carpeta: Option<Carpeta>,
    significado: Option<Significado>,
    buzon: &Buzon,
) -> Entrega {
    let suya = carpeta.clone();
    let conocidas = decididas.clone();
    let primera = tokio::task::spawn_blocking(move || {
        let (mut hechas, mut dudosas) = (Vec::new(), Vec::new());
        let con_imagen = lote
            .iter()
            .any(|(_, e)| !matches!(e, Encargo::Titulo { .. }));
        for (clave, encargo) in lote {
            match componer(&encargo, clave, &conocidas, suya.as_ref()) {
                Ok(hecha) => hechas.push((clave, hecha)),
                Err(Duda(titulo)) => dudosas.push((clave, encargo, titulo)),
            }
        }
        if let Some(carpeta) = suya.filter(|_| con_imagen) {
            carpeta.limpiar();
        }
        (hechas, dudosas)
    });
    let Ok((hechas, dudosas)) = primera.await else {
        return Entrega {
            hechas: Vec::new(),
            decididas: Vec::new(),
            acaba: true,
        };
    };
    if dudosas.is_empty() {
        return Entrega {
            hechas,
            decididas: Vec::new(),
            acaba: true,
        };
    }
    if !hechas.is_empty() {
        buzon.enviar(Evento::Estampas(Entrega {
            hechas,
            decididas: Vec::new(),
            acaba: false,
        }));
    }
    let titulos: Vec<String> = dudosas.iter().map(|(.., t)| t.clone()).collect();
    // El modelo puede estar arrancando: lo que tarda en hacerlo no se pasa delante de unas olas.
    let mut a_la_vista = false;
    let pide = por_su_significado(significado, &titulos);
    let sujetos = con_paciencia(pide, || {
        a_la_vista = true;
        let mut sin_mirar = decididas.clone();
        sin_mirar.extend(titulos.iter().map(|t| (semilla(t), None)));
        let de_momento = dudosas.iter().map(|(clave, encargo, _)| {
            let hecha = componer(encargo, *clave, &sin_mirar, None);
            (*clave, hecha.ok().flatten())
        });
        buzon.enviar(Evento::Estampas(Entrega {
            hechas: de_momento.collect(),
            decididas: Vec::new(),
            acaba: false,
        }));
    })
    .await;
    let contesto = sujetos.is_some();
    let sujetos = sujetos.unwrap_or_else(|| vec![None; titulos.len()]);
    let nuevas: Vec<(u64, Option<Eleccion>)> =
        titulos.iter().map(|t| semilla(t)).zip(sujetos).collect();
    decididas.extend(nuevas.iter().copied());
    let para_apuntar = contesto.then(|| nuevas.iter().copied().collect());
    let segunda = tokio::task::spawn_blocking(move || {
        if let (Some(carpeta), Some(suyas)) = (&carpeta, &para_apuntar) {
            carpeta.apuntar_decididas(suyas);
        }
        dudosas
            .iter()
            // La que ya se ve solo cambia si se ha sabido quién sale.
            .filter(|(.., t)| {
                !a_la_vista || decididas.get(&semilla(t)).is_some_and(Option::is_some)
            })
            .map(|(clave, encargo, _)| {
                let hecha = componer(encargo, *clave, &decididas, carpeta.as_ref());
                (*clave, hecha.ok().flatten())
            })
            .collect()
    });
    Entrega {
        hechas: segunda.await.unwrap_or_default(),
        decididas: nuevas,
        acaba: true,
    }
}

/// Espera lo que haga falta, y si se acaba la paciencia hace eso mientras.
async fn con_paciencia<T>(pide: impl Future<Output = T>, mientras: impl FnOnce()) -> T {
    let mut pide = std::pin::pin!(pide);
    if let Ok(llega) = tokio::time::timeout(PACIENCIA, &mut pide).await {
        return llega;
    }
    mientras();
    pide.await
}

/// Qué le va a cada título según lo que significa. Nada si no hay modelo o no contesta.
async fn por_su_significado(
    significado: Option<Significado>,
    titulos: &[String],
) -> Option<Vec<Option<Eleccion>>> {
    let suyos: Vec<(&str, f32)> = significados()
        .iter()
        .map(|s| (s.que, s.corriente))
        .collect();
    let cercanos = significado?.mas_cercano(&suyos, titulos).await.ok()?;
    let sujetos = cercanos
        .into_iter()
        .map(|c| c.and_then(|c| elegir(c.cuales, c.pasa, c.ventaja)))
        .collect();
    Some(sujetos)
}

/// Las que acaban de llegar entran juntas, con una ola.
pub(crate) fn recibir(s: &mut State, entrega: Entrega) {
    let e = &mut s.estampas;
    e.trabajando -= usize::from(entrega.acaba && e.trabajando > 0);
    e.decididas.extend(entrega.decididas);
    let puesta = |e: &Estampas, clave: Clave| match e.hechas.borrow().get(&clave).map(|g| &g.estado)
    {
        Some(Estado::Lista { estampa, .. }) => Some((estampa.puntos.clone(), estampa.ocupa)),
        _ => None,
    };
    let nuevas = entrega
        .hechas
        .iter()
        .any(|(c, _)| !e.entradas.contains(c) || puesta(e, *c).is_some());
    let tanda = nuevas.then(|| e.tanda());
    for (clave, hecha) in entrega.hechas {
        let antes = puesta(e, clave);
        let llega = tanda
            .filter(|_| e.entradas.insert(clave) || antes.is_some())
            .map(|i| (i, e.tandas[i].avance.clone()));
        let mut estado = estado_de(hecha, llega);
        // El de momento se lo lleva la ola que trae el suyo.
        if let Estado::Lista { estampa, .. } = &mut estado {
            estampa.antes = antes;
        }
        e.poner(clave, estado);
    }
    e.soltar();
    pedir(s);
}

/// Los archivos de las que salieron de esas imágenes: lo que ya no se recuerda no deja su dibujo.
pub(crate) fn archivos_de(s: &State, imagenes: &[String]) -> Vec<PathBuf> {
    let Some(carpeta) = carpeta(s) else {
        return Vec::new();
    };
    imagenes
        .iter()
        .flat_map(|i| [Detalle::Poco, Detalle::Todo].map(|d| (semilla(i), d)))
        .map(|clave| carpeta.archivo(clave))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALTO: f32 = 40.0;

    /// Con hilos de verdad, como en la app.
    fn en_marcha() -> State {
        let mut s = State::default();
        let buzon = s.entorno.buzon();
        s.estampas.encender(buzon);
        s
    }

    fn el_faro() -> Obra<'static> {
        obra(Category::Movies, "El faro (2019)")
    }

    fn es_mar(s: &State, e: &Estampa) -> bool {
        e.puntos.signature().0 == s.estampas.mar.signature().0
    }

    /// Hace a mano lo que haría el otro hilo.
    fn llegan(s: &mut State) {
        let faltan = std::mem::take(s.estampas.faltan.get_mut());
        let hechas = faltan
            .iter()
            .map(|(c, e)| (*c, componer(e, *c, &Decididas::new(), None).ok().flatten()))
            .collect();
        let entrega = Entrega {
            hechas,
            decididas: Vec::new(),
            acaba: true,
        };
        recibir(s, entrega);
    }

    #[test]
    fn se_pide_una_vez_entra_con_la_ola_y_ya_no_cambia() {
        let mut s = en_marcha();
        for _ in 0..3 {
            let antes = s.estampas.de(&el_faro(), Foto::No, ALTO);
            assert!(es_mar(&s, &antes), "mientras no está, se ve su mar");
        }
        assert_eq!(s.estampas.faltan.borrow().len(), 1);
        llegan(&mut s);
        let suya = s.estampas.de(&el_faro(), Foto::No, ALTO);
        assert!(!es_mar(&s, &suya) && suya.llega.is_some());

        let mut t = 0.0;
        let mut pasos = 0;
        while s.estampas.avanzar(t, true, false) {
            t += 1.0 / 60.0;
            pasos += 1;
            assert!(pasos < 200, "la ola no acaba");
        }
        assert!(
            !s.estampas.avanzar(t, true, false),
            "quieta no pide fotogramas"
        );
        // Otra que llega usa la misma ola: la primera se queda como está.
        let _ = s
            .estampas
            .de(&obra(Category::Movies, "Tiburón"), Foto::No, ALTO);
        llegan(&mut s);
        let despues = s.estampas.de(&el_faro(), Foto::No, ALTO);
        assert_eq!(despues.puntos.signature(), suya.puntos.signature());
        assert!(despues.llega.is_none());
    }

    /// Mientras arrancaba el modelo, de los títulos que no se entienden solo se veían olas.
    #[test]
    fn si_el_significado_tarda_se_ve_el_de_momento_y_la_ola_trae_el_suyo() {
        let espera = |tarda: Duration| {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build();
            let mut mientras = false;
            let pide = async move {
                tokio::time::sleep(tarda).await;
                7
            };
            let sale = rt
                .expect("hilo")
                .block_on(con_paciencia(pide, || mientras = true));
            (sale, mientras)
        };
        assert_eq!(espera(Duration::ZERO), (7, false));
        assert_eq!(espera(PACIENCIA + Duration::from_millis(200)), (7, true));

        let mut s = en_marcha();
        let rara = obra(Category::Movies, "Zzyzx Qwfp");
        let _ = s.estampas.de(&rara, Foto::No, ALTO);
        llegan(&mut s);
        let de_momento = s.estampas.de(&rara, Foto::No, ALTO);
        assert!(!es_mar(&s, &de_momento));
        let mut t = 0.0;
        while s.estampas.avanzar(t, true, false) {
            t += 1.0 / 60.0;
        }
        let clave = (clave_de(&rara), Detalle::Poco);
        let escena = entender(&el_faro()).escena;
        let suyo = Some((Mapa::de(&escena, clave.1), escena.tinta));
        let entrega = Entrega {
            hechas: vec![(clave, suyo)],
            decididas: Vec::new(),
            acaba: false,
        };
        recibir(&mut s, entrega);
        let ahora = s.estampas.de(&rara, Foto::No, ALTO);
        assert!(ahora.llega.is_some(), "entra con su ola");
        let antes = ahora.antes.expect("y se lleva el que había");
        assert_eq!(antes.0.signature(), de_momento.puntos.signature());
    }

    #[test]
    fn con_calma_entran_sin_ola() {
        let mut s = en_marcha();
        let _ = s.estampas.de(&el_faro(), Foto::No, ALTO);
        llegan(&mut s);
        assert!(!s.estampas.avanzar(0.0, true, true));
    }

    #[test]
    fn si_su_imagen_esta_de_camino_se_espera_por_ella() {
        let s = en_marcha();
        assert!(es_mar(&s, &s.estampas.de(&el_faro(), Foto::Espera, ALTO)));
        assert!(
            s.estampas.faltan.borrow().is_empty(),
            "no se dibuja otra cosa mientras"
        );
    }

    #[test]
    fn una_imagen_sin_silueta_deja_paso_al_titulo() {
        let s = State::default();
        let lisa = Pixels::from_rgba(64, 64, [120, 120, 120, 255].repeat(64 * 64));
        let foto = Foto::Lista(Puntos::Sueltos(&lisa), 7);
        let suya = s.estampas.de(&el_faro(), foto, ALTO);
        let del_titulo = s.estampas.de(&el_faro(), Foto::No, ALTO);
        assert_eq!(suya.puntos.signature(), del_titulo.puntos.signature());
    }

    #[test]
    fn de_lo_de_adultos_no_se_dibuja_su_imagen_ni_su_titulo() {
        let s = State::default();
        let imagen = Pixels::from_rgba(64, 64, [120, 120, 120, 255].repeat(64 * 64));
        let suya = obra(Category::Adult, "El faro");
        let e = s
            .estampas
            .de(&suya, Foto::Lista(Puntos::Sueltos(&imagen), 7), ALTO);
        assert!(!s.estampas.hechas.borrow().contains_key(&(7, Detalle::Poco)));
        let otra = s
            .estampas
            .de(&obra(Category::Adult, "Un tren"), Foto::No, ALTO);
        let puntos = |e: &Estampa| e.puntos.to_rgba().map(|(.., rgba)| rgba);
        assert_eq!(puntos(&e), puntos(&otra), "donde no se lee, una para todas");
    }

    /// Donde se enseña su título, su ambiente las distingue; y lo que aparta el filtro de menores, no.
    #[test]
    fn el_ambiente_de_lo_de_adultos_pasa_antes_por_el_filtro_de_menores() {
        let s = State::default();
        let de = |titulo| obra(Category::Adult, titulo);
        let con = |titulo| con_su_ambiente(de(titulo), titulo);
        assert!(con("Noche en Venecia").ambiente);
        assert!(!con("Noche en Venecia, 15 años").ambiente);
        assert!(!con_su_ambiente(de("Noche"), "Noche - colegiala").ambiente);
        assert!(
            !con_su_ambiente(el_faro(), "El faro").ambiente,
            "solo lo de adultos"
        );
        let puntos = |o: &Obra<'_>| s.estampas.de(o, Foto::No, ALTO).puntos.to_rgba().unwrap().2;
        // La neutra y la suya no se confunden en lo guardado.
        assert_ne!(
            puntos(&de("Noche en Venecia")),
            puntos(&con("Noche en Venecia"))
        );
        assert_ne!(
            puntos(&con("Noche en Venecia")),
            puntos(&con("Un tren de lujo"))
        );
    }

    #[test]
    fn las_que_se_ven_no_se_sueltan_aunque_no_quepan() {
        let mut s = en_marcha();
        let titulos: Vec<String> = (0..2_000).map(|i| format!("Obra {i}")).collect();
        for t in &titulos {
            let _ = s.estampas.de(&obra(Category::Movies, t), Foto::No, ALTO);
        }
        llegan(&mut s);
        assert!(s.estampas.ocupan > EN_MEMORIA, "se están viendo todas");
        s.estampas.otra_vuelta();
        let _ = s
            .estampas
            .de(&obra(Category::Movies, &titulos[0]), Foto::No, ALTO);
        s.estampas.soltar();
        assert!(s.estampas.ocupan <= EN_MEMORIA);
        assert!(!es_mar(
            &s,
            &s.estampas
                .de(&obra(Category::Movies, &titulos[0]), Foto::No, ALTO)
        ));
    }

    #[test]
    fn se_guardan_sin_decir_de_que_son_y_en_privado_no() {
        let ruta = std::env::temp_dir().join(format!("undaload-estampas-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ruta);
        let carpeta = |escribe| Carpeta {
            ruta: ruta.clone(),
            escribe,
        };
        let clave = (semilla("una carátula"), Detalle::Poco);
        let escena = entender(&el_faro()).escena;
        let mapa = Mapa::de(&escena, Detalle::Poco);

        carpeta(false).guardar(clave, &mapa);
        carpeta(false).apuntar_decididas(&[(1, Some(("faro", None)))].into());
        assert!(!ruta.exists(), "con la búsqueda privada no queda nada");

        carpeta(true).guardar(clave, &mapa);
        let leida = carpeta(false).leer(clave).unwrap();
        assert_eq!((leida.sujeto, leida.detras), (mapa.sujeto, mapa.detras));
        assert!((leida.ocupa - mapa.ocupa).abs() < 0.01);

        carpeta(true).apuntar_decididas(&[(1, Some(("vampiro", Some("luna")))), (2, None)].into());
        carpeta(true).apuntar_decididas(&[(3, Some(("no existe", None)))].into());
        let decididas = carpeta(true).leer_decididas();
        assert_eq!(decididas.get(&1), Some(&Some(("vampiro", Some("luna")))));
        assert_eq!(decididas.get(&2), Some(&None));
        assert_eq!(decididas.get(&3), Some(&None), "un sujeto que ya no está");
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn el_titulo_se_compara_sin_ano_ni_temporada() {
        for (titulo, limpio) in [
            ("Metropolis (1927)", "Metropolis"),
            ("Silo · T3 · E4", "Silo"),
            ("[Grupo] Una serie (2020) [1080p]", "Una serie"),
            ("(500)", "(500)"),
        ] {
            assert_eq!(sin_adornos(titulo), limpio);
        }
        assert_eq!(temporada("Silo · T3 · E4"), 3);
        assert_eq!(temporada("Tres · Tristes"), 0);
    }
}
