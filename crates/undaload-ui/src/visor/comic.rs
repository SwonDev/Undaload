//! El lector de cómics: CBZ, CBR, CB7, CBT, PDF y carpetas de páginas.
//!
//! Lo que se ve es siempre papel; los controles se apartan solos y pasar de página no los llama. Las páginas
//! llegan del taller, y las que vienen ya están listas cuando se piden.

mod paginas;
mod serie;
pub(super) mod texto;
mod vista;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use rune::{ColorMatrix, KeyEvent, Pixels, TextEdit, Tx};
use undaload_engines::store::Marca;
use undaload_engines::taller::{
    self, Clase, Documento, Entrada, Fallo, FichaComic, Indice, Leido, Mirada, Pintar, Sentido,
    Urgencia,
};

use super::gustos::{Ajuste, Gustos, Luz, Modo, Recuerdo};
use super::mandos::{Clave, FICHA_AL_LADO};
use super::mesa::{De, Filtro, Gestos, Hoja, Mesa, Tablero, de_un_toque};
use super::regreso::Regreso;
use super::{Cosa, Noticia, Partes, Pase, Visor, avisar};
use crate::errores::Sujeto;
use crate::formato;
use crate::reproduccion::natural;
use crate::state::{State, Tono};
use crate::teclas::{self, Tecla};
use crate::vista::Lienzo;

/// Páginas de las que se pregunta lo que miden de una vez.
const TANDA: usize = 64;
/// Lo que dura un letrero, en segundos.
const LETRERO: f64 = 1.6;
/// Con qué se apunta que lo leído es una carpeta de imágenes.
const CARPETA: &str = "carpeta";
/// Aire que se deja alrededor de una viñeta: arriba, derecha, abajo e izquierda.
const AIRE: [f32; 4] = [28.0, 28.0, 44.0, 28.0];
/// Veces que se acerca con cada toque de tecla.
const DE_CADA_TOQUE: f32 = 1.25;

#[derive(Debug)]
pub(super) struct Comic {
    pub(super) mesa: Mesa,
    /// De quién son los gustos.
    serie: String,
    clave: String,
    /// Qué número es, si se sabe.
    numero: Option<u32>,
    pub(super) gustos: Gustos,
    /// Por qué no se puede leer.
    pub(super) fallo: Option<String>,
    /// Tiene contraseña: el archivo, que mientras se prueba una lo tiene quien la prueba, y por dónde va.
    pub(super) con_clave: Option<(Option<Documento>, Clave)>,
    pub(super) abierto: bool,
    /// Se ha pedido lo que mide hasta esta.
    medidas: usize,
    /// La primera de las que se ven.
    pub(super) pagina: usize,
    pub(super) vineta: usize,
    /// Es una carpeta de imágenes, leída como un cómic.
    carpeta: bool,
    /// Le falta el final, y se leen las páginas que hay.
    pub(super) cortado: bool,
    /// Al llegar atrás se empieza por la última viñeta.
    por_el_final: bool,
    pub(super) miradas: HashMap<usize, Mirada>,
    mirando: HashSet<usize>,
    pub(super) ficha: Option<FichaComic>,
    pub(super) marcadores: Vec<u32>,
    pub(super) panel: Option<Panel>,
    pub(super) regreso: Regreso,
    /// La lista de a qué se ajusta está desplegada.
    menu: bool,
    /// El número de página que se está escribiendo.
    ir_a: Option<TextEdit>,
    /// Se ha pasado la última.
    pub(super) acabado: bool,
    pub(super) siguiente: Option<Siguiente>,
    letrero: Option<(String, f64)>,
    /// Hay que volver a colocar las páginas.
    recolocar: bool,
    /// Donde se señala en la barra de páginas: qué página y a qué distancia.
    senalada: Option<(usize, f32)>,
    /// Lo que se veía al medirse la ventana por última vez.
    ventana: [f32; 2],
    /// Por dónde se iba dentro de una tira, de cero a uno de su página.
    por_donde: f32,
    /// Hay quien lo oye con VoiceOver: se lee lo que pone en lo que se mira.
    se_oye: bool,
    /// Lo último que se le ha dicho de por dónde va.
    dicho: String,
    /// Lo leído de cada página, y la que se está leyendo.
    leido: HashMap<usize, Vec<Leido>>,
    leyendo: Option<usize>,
}

/// La clave del panel de ajustes.
pub(super) const AJUSTES: &str = "ajustes-comic";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Panel {
    Miniaturas,
    Ajustes,
    Ficha,
}

/// Lo que va después, si se tiene.
#[derive(Clone, Debug)]
pub(super) struct Siguiente {
    titulo: String,
    donde: Donde,
    pub(super) portada: Option<Pixels>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Donde {
    /// El de al lado.
    Hermano(PathBuf),
    /// En otra descarga.
    Descarga(String),
}

/// Las páginas de un cómic, y dónde está su ficha.
struct Abierto {
    doc: Documento,
    paginas: Vec<(u32, String)>,
    ficha: Option<u32>,
    trazos: bool,
    /// Le falta el final: estas son las que han llegado.
    cortado: bool,
}

enum Suceso {
    Abierto(Result<Abierto, String>),
    /// Le falta el final, y no ha llegado ninguna página.
    Cortado,
    /// Tiene contraseña. `true` si se ha probado una y no es.
    ConClave(Documento, bool),
    Ficha(Result<FichaComic, Fallo>),
    Mirada(usize, Result<Mirada, Fallo>),
    Portada(Option<Pixels>),
    Leido(usize, Vec<Leido>),
}

pub(super) fn nuevo(s: &mut State, pase: &Pase) -> Box<dyn Visor> {
    con_orden(s, pase, None)
}

/// Un libro que solo trae láminas, una por página: se lee como lo que es. `orden` son sus láminas, según se pasan.
pub(super) fn de_laminas(
    s: &mut State,
    pase: &Pase,
    orden: Vec<String>,
    ficha: FichaComic,
) -> Box<dyn Visor> {
    let mut comic = con_orden(s, pase, Some(orden));
    comic.ficha = Some(ficha);
    comic
}

fn con_orden(s: &mut State, pase: &Pase, orden: Option<Vec<String>>) -> Box<Comic> {
    let mut comic = Comic::con(s, pase, Vec::new());
    let ruta = pase.ruta().to_owned();
    if let Some(taller) = comic.mesa.taller().cloned() {
        avisar(s, move || Box::new(abrir(&taller, &ruta, orden.as_deref())));
    } else {
        comic.fallo = Some(t!("No se puede leer desde aquí").to_owned());
    }
    comic.buscar_siguiente(s, pase);
    Box::new(comic)
}

/// Unas imágenes sueltas leídas como un cómic: una carpeta de páginas.
pub(super) fn de_imagenes(s: &mut State, pase: &Pase) -> Box<dyn Visor> {
    let hojas = pase
        .hermanos
        .iter()
        .map(|ruta| super::imagen::hoja_de(ruta))
        .collect();
    let mut comic = Comic::con(s, pase, hojas);
    comic.abierto = true;
    comic.carpeta = true;
    if pase.puesto > 0 || !es_de_carpeta(pase.marca.as_ref()) {
        (comic.pagina, comic.vineta, comic.por_donde) = (pase.puesto, 0, 0.0);
    }
    Box::new(comic)
}

/// Lo que se apuntó fue leyendo una carpeta de imágenes como un cómic.
pub(super) fn es_de_carpeta(marca: Option<&Marca>) -> bool {
    marca.is_some_and(|m| m.donde.split(' ').any(|p| p == CARPETA))
}

/// Abre el cómic y dice qué páginas trae. Fuera del hilo de la interfaz.
fn abrir(taller: &taller::Taller, ruta: &Path, orden: Option<&[String]>) -> Suceso {
    let cortado = undaload_engines::formatos::zip_sin_final(ruta);
    match taller::abrir(taller, ruta) {
        Ok(doc) if cortado => lo_que_quede(doc, orden),
        Ok(doc) => mirar(doc, orden),
        Err(e) => Suceso::Abierto(Err(undaload_engines::fallos::en_frase(e))),
    }
}

/// Lo que trae uno ya abierto, si no le falta la contraseña.
fn mirar(doc: Documento, orden: Option<&[String]>) -> Suceso {
    match doc.indice().esperar() {
        Ok(indice) => Suceso::Abierto(paginas_de(doc, indice, orden)),
        Err(Fallo::ConClave) => Suceso::ConClave(doc, false),
        Err(f) => Suceso::Abierto(Err(tf!("Este cómic {f}"))),
    }
}

/// De uno al que le falta el final, las páginas que han llegado enteras.
fn lo_que_quede(doc: Documento, orden: Option<&[String]>) -> Suceso {
    let Suceso::Abierto(Ok(mut a)) = mirar(doc, orden) else {
        return Suceso::Cortado;
    };
    // La última que hay en el archivo es la que se cortó: si no se sabe ni lo que mide, no se ve.
    if let Some(ultima) = a.paginas.iter().map(|(numero, _)| *numero).max() {
        let mide = a.doc.medidas(vec![ultima], Urgencia::Ya).esperar();
        if !mide.is_ok_and(|m| m.iter().any(Option::is_some)) {
            a.paginas.retain(|(numero, _)| *numero != ultima);
        }
    }
    if a.paginas.is_empty() {
        return Suceso::Cortado;
    }
    a.cortado = true;
    Suceso::Abierto(Ok(a))
}

fn paginas_de(doc: Documento, indice: Indice, orden: Option<&[String]>) -> Result<Abierto, String> {
    let (paginas, ficha) = match indice.clase {
        Clase::Comprimido => (
            orden.map_or_else(
                || en_orden(&indice.entradas),
                |orden| segun(&indice.entradas, orden),
            ),
            la_ficha(&indice.entradas),
        ),
        Clase::Pdf => {
            let paginas = (0..indice.paginas).map(|n| (n, tf!("Página {}", n + 1)));
            (paginas.collect(), None)
        }
        Clase::Imagen | Clase::Svg => (vec![(0, String::new())], None),
        Clase::Malla | Clase::Otro => return Err(tf!("Este cómic {}", Fallo::Desconocido)),
    };
    if paginas.is_empty() {
        return Err(t!("Este cómic no trae ninguna página").to_owned());
    }
    Ok(Abierto {
        doc,
        paginas,
        ficha,
        trazos: matches!(indice.clase, Clase::Pdf | Clase::Svg),
        cortado: false,
    })
}

/// Las páginas, en el orden en que se leen: por carpetas y con los números en su sitio.
fn en_orden(entradas: &[Entrada]) -> Vec<(u32, String)> {
    let mut hay: Vec<&Entrada> = entradas
        .iter()
        .filter(|e| {
            let ultimo = e.nombre.rsplit('/').next().unwrap_or_default();
            // Los que empiezan por punto y lo de `__MACOSX` son restos de quien lo comprimió.
            !ultimo.starts_with('.')
                && !e.nombre.starts_with("__MACOSX/")
                && super::Especie::de(Path::new(&e.nombre)) == super::Especie::Imagen
        })
        .collect();
    hay.sort_by_cached_key(|e| natural(&formato::llano(&e.nombre)));
    hay.into_iter()
        .map(|e| (e.numero, e.nombre.clone()))
        .collect()
}

/// Las que dice un libro, en su orden.
fn segun(entradas: &[Entrada], orden: &[String]) -> Vec<(u32, String)> {
    let suyas: HashMap<String, &Entrada> = entradas
        .iter()
        .map(|e| (e.nombre.to_lowercase(), e))
        .collect();
    orden
        .iter()
        .filter_map(|nombre| suyas.get(&nombre.to_lowercase()))
        .map(|e| (e.numero, e.nombre.clone()))
        .collect()
}

fn la_ficha(entradas: &[Entrada]) -> Option<u32> {
    entradas
        .iter()
        .find(|e| {
            let ultimo = e.nombre.rsplit('/').next().unwrap_or_default();
            ultimo.eq_ignore_ascii_case("ComicInfo.xml")
        })
        .map(|e| e.numero)
}

/// Con el color que se ha elegido; nada si es el suyo.
pub(super) fn color(luz: &Luz) -> Option<Filtro> {
    if *luz == Luz::default() {
        return None;
    }
    let mut m = ColorMatrix::brightness(1.0 + luz.brillo * 0.5)
        .then(ColorMatrix::contrast(1.0 + luz.contraste * 0.5));
    if luz.noche {
        // Tinta clara sobre papel oscuro, sin cambiar los colores por sus contrarios.
        m = m
            .then(ColorMatrix::invert(0.92))
            .then(ColorMatrix::hue_rotate(std::f32::consts::PI));
    }
    if luz.tono != 0.0 {
        let t = luz.tono * 0.22;
        // Cálido quita azul; frío quita rojo.
        let (r, g, b) = (1.0 + t.min(0.0), 1.0 - t.abs() * 0.18, 1.0 - t.max(0.0));
        m = m.then(ColorMatrix::from_rows([
            [r, 0.0, 0.0, 0.0, 0.0],
            [0.0, g, 0.0, 0.0, 0.0],
            [0.0, 0.0, b, 0.0, 0.0],
            [0.0, 0.0, 0.0, 1.0, 0.0],
        ]));
    }
    Some(Filtro {
        color: m,
        nitidez: luz.nitidez,
        limpio: luz.limpio,
    })
}

impl Comic {
    pub(super) fn con(s: &mut State, pase: &Pase, hojas: Vec<Hoja>) -> Self {
        let recuerdo = recuerdo(s);
        let suya = serie::de_nombre(&pase.ruta().to_string_lossy());
        let numero = suya.as_ref().map(serie::Suyo::numero);
        let serie = suya.map_or_else(|| pase.clave.clone(), |s| s.serie);
        let gustos = recuerdo.de(&serie);
        let marcadores = recuerdo.marcadores(&pase.clave).to_vec();
        let (pagina, vineta, por_donde) = por_donde_iba(pase.marca.as_ref());
        let mut comic = Self {
            mesa: Mesa::nueva(s, hojas),
            serie,
            clave: pase.clave.clone(),
            numero,
            gustos,
            fallo: None,
            con_clave: None,
            abierto: false,
            cortado: false,
            carpeta: false,
            medidas: 0,
            pagina,
            vineta,
            por_el_final: false,
            miradas: HashMap::new(),
            mirando: HashSet::new(),
            ficha: None,
            marcadores,
            panel: None,
            regreso: Regreso::default(),
            menu: false,
            ir_a: None,
            acabado: false,
            siguiente: None,
            letrero: None,
            recolocar: true,
            senalada: None,
            ventana: [0.0; 2],
            por_donde,
            se_oye: false,
            dicho: String::new(),
            leido: HashMap::new(),
            leyendo: None,
        };
        comic.mesa.filtro = color(&comic.gustos.luz);
        comic
    }

    fn cuantas(&self) -> usize {
        self.mesa.hojas.len()
    }

    /// Se lee de derecha a izquierda.
    fn al_reves(&self) -> bool {
        self.sentido() == Sentido::Manga
    }

    /// Lo que eligió la persona o, si no, lo que dice su ficha.
    fn sentido(&self) -> Sentido {
        let suyo = self.ficha.as_ref().and_then(|f| f.sentido);
        self.gustos.sentido.or(suyo).unwrap_or_default()
    }

    fn es_doble(&self, pagina: usize) -> bool {
        let dicha = self
            .ficha
            .as_ref()
            .is_some_and(|f| f.dobles.contains(&(pagina as u32)));
        let entera = [0.0, 0.0, 1.0, 1.0];
        dicha || paginas::es_doble(self.mesa.mide(pagina, entera, self.gustos.giro))
    }

    /// Qué páginas se ven juntas, por orden.
    fn grupos(&self) -> Vec<Vec<usize>> {
        match self.gustos.modo {
            Modo::Doble => paginas::parejas(
                self.cuantas(),
                |p| self.es_doble(p),
                self.gustos.portada_en_pareja,
            ),
            _ => (0..self.cuantas()).map(|p| vec![p]).collect(),
        }
    }

    fn en_tira(&self) -> bool {
        self.gustos.modo == Modo::Tira
    }

    /// Qué parte de una página se enseña.
    fn zona(&self, pagina: usize) -> [f32; 4] {
        let quitar = self.gustos.sin_margenes && self.gustos.modo != Modo::Vineta;
        self.miradas
            .get(&pagina)
            .filter(|_| quitar)
            .map(|m| m.contenido)
            .filter(|c| c[2] > 0.1 && c[3] > 0.1)
            .unwrap_or([0.0, 0.0, 1.0, 1.0])
    }

    /// Las páginas que se están viendo.
    fn a_la_vista(&self) -> Vec<usize> {
        if self.en_tira() {
            return vec![self.pagina];
        }
        let grupos = self.grupos();
        grupos
            .into_iter()
            .find(|g| g.contains(&self.pagina))
            .unwrap_or_else(|| vec![self.pagina])
    }

    /// Pone cada página en su sitio. Se llama solo cuando algo ha cambiado.
    fn colocar(&mut self) {
        self.recolocar = false;
        if self.cuantas() == 0 {
            return;
        }
        self.pagina = self.pagina.min(self.cuantas() - 1);
        self.ventana = self.mesa.ventana();
        let al_reves = self.al_reves();
        if self.en_tira() {
            let zona = |p: usize| self.zona(p);
            let tira = paginas::tira(&self.mesa, self.cuantas(), &self.gustos, zona);
            self.mesa.poner(
                [Tablero::default(), tira, Tablero::default()],
                Vec::new(),
                false,
            );
            self.a_su_altura();
            return;
        }
        let grupos = self.grupos();
        let i = grupos
            .iter()
            .position(|g| g.contains(&self.pagina))
            .unwrap_or(0);
        self.pagina = grupos[i][0];
        let zona = |p: usize| self.zona(p);
        let de = |i: Option<usize>| {
            i.and_then(|i| grupos.get(i))
                .map_or_else(Tablero::default, |g| {
                    paginas::tablero(&self.mesa, g, &self.gustos, zona, al_reves)
                })
        };
        let tableros = [de(i.checked_sub(1)), de(Some(i)), de(Some(i + 1))];
        let lejanas = de(Some(i + 2)).puestos;
        let primera = self.mesa.ahora().puestos.is_empty();
        self.mesa.poner(tableros, lejanas, al_reves);
        if primera && !self.mesa.ahora().puestos.is_empty() {
            self.mesa.encajar(true, true);
            self.a_la_vineta(true);
        }
    }

    /// En una tira, deja arriba la página por la que se va, y por donde se iba.
    fn a_su_altura(&mut self) {
        if let Some(p) = self.mesa.ahora().puestos.get(self.pagina) {
            let y = p.donde[1] + p.donde[3] * self.por_donde;
            self.mesa.llevar_arriba(y, true);
        }
    }

    /// Por qué página se va en una tira: la que está a la altura de los ojos.
    fn seguir_la_tira(&mut self) -> bool {
        let [_, y, _, h] = self.mesa.visible();
        let puestos = &self.mesa.ahora().puestos;
        let ojos = y + h * 0.35;
        let i = puestos
            .partition_point(|p| p.donde[1] <= ojos)
            .saturating_sub(1);
        let arriba = puestos
            .partition_point(|p| p.donde[1] <= y)
            .saturating_sub(1);
        let Some(p) = puestos.get(arriba) else {
            return false;
        };
        self.por_donde = if arriba == i {
            ((y - p.donde[1]) / p.donde[3]).clamp(0.0, 1.0)
        } else {
            0.0
        };
        std::mem::replace(&mut self.pagina, i) != i
    }

    /// Va a una página. `entra` es de qué lado viene, si se ve entrar.
    fn ir(&mut self, s: &State, pagina: usize, entra: Option<i32>) {
        let pagina = pagina.min(self.cuantas().saturating_sub(1));
        let (antes, quieto) = (self.a_la_vista(), s.oceano.quieto.get());
        let desde = self.mesa.desde_donde();
        self.acabado = false;
        self.pagina = pagina;
        self.por_donde = 0.0;
        if self.en_tira() {
            self.a_su_altura();
            return;
        }
        if antes.contains(&pagina) && self.gustos.modo != Modo::Vineta {
            return;
        }
        self.vineta = if self.por_el_final { usize::MAX } else { 0 };
        self.colocar();
        if self.gustos.modo == Modo::Vineta {
            self.mesa.encajar(true, true);
            match entra {
                // A la de al lado se llega sin cortar: la cámara va de la última viñeta a la primera.
                Some(hacia) if !quieto => {
                    self.a_la_vineta(false);
                    self.mesa.cruzar(desde, hacia);
                }
                _ => self.a_la_vineta(true),
            }
            return;
        }
        self.mesa.encajar(true, true);
        match entra {
            Some(hacia) if !quieto => self.mesa.entrar(hacia),
            _ => self.mesa.sin_paso(),
        }
    }

    fn vinetas(&self, pagina: usize) -> &[[f32; 4]] {
        self.miradas.get(&pagina).map_or(&[], |m| &m.vinetas)
    }

    /// Dónde está en el tablero la viñeta que toca.
    fn enfocada(&self) -> Option<[f32; 4]> {
        if self.gustos.modo != Modo::Vineta {
            return None;
        }
        let vineta = self.vinetas(self.pagina).get(self.vineta)?;
        let puesto = self.mesa.ahora().puestos.first()?;
        Some(super::mesa::en_el_tablero(puesto, *vineta))
    }

    fn a_la_vineta(&mut self, de_golpe: bool) {
        if self.gustos.modo != Modo::Vineta {
            self.mesa.enfocar(None, true);
            return;
        }
        let ultima = self.vinetas(self.pagina).len().saturating_sub(1);
        self.vineta = self.vineta.min(ultima);
        self.mesa.enfocar(self.enfocada(), de_golpe);
        match self.enfocada() {
            Some(donde) => self.mesa.llevar_a(donde, AIRE, de_golpe),
            // No se reconocen: se ve la página entera, y se dice al llegar a ella.
            None => self.mesa.encajar(true, de_golpe),
        }
    }

    /// Adelante o atrás, como toque en este modo. Dice si había a dónde ir.
    fn avanzar(&mut self, s: &mut State, hacia: i32, entra: bool) -> bool {
        if self.cuantas() == 0 {
            return false;
        }
        let quieto = s.oceano.quieto.get();
        self.por_el_final = false;
        if self.acabado {
            if hacia < 0 {
                self.acabado = false;
            }
            return hacia < 0;
        }
        if self.en_tira() {
            let alto = self.mesa.ventana()[1] * 0.85;
            let sobra = self.mesa.mover(0.0, -alto * hacia as f32, quieto)[1];
            if hacia > 0 && sobra.abs() > alto * 0.9 {
                self.acabar(s);
            }
            return true;
        }
        if self.gustos.modo == Modo::Vineta {
            let hay = self.vinetas(self.pagina).len();
            let toca = self.vineta as i64 + i64::from(hacia);
            if hay > 0 && (0..hay as i64).contains(&toca) {
                self.vineta = toca as usize;
                self.a_la_vineta(quieto);
                return true;
            }
            self.por_el_final = hacia < 0;
        } else {
            // Lo que no cabe se recorre antes de pasar.
            let [_, y, _, h] = self.mesa.visible();
            let alto = self.mesa.ahora().mide[1];
            let queda = if hacia > 0 { alto - y - h } else { y };
            if queda > 2.0 {
                self.mesa.mover(0.0, -h * 0.85 * hacia as f32, quieto);
                return true;
            }
        }
        let grupos = self.grupos();
        let i = grupos
            .iter()
            .position(|g| g.contains(&self.pagina))
            .unwrap_or(0) as i64
            + i64::from(hacia);
        if i < 0 {
            return false;
        }
        let Some(g) = grupos.get(i as usize) else {
            self.acabar(s);
            return true;
        };
        // De viñeta en viñeta se va siempre por el camino, también con el teclado.
        let entra = entra || self.gustos.modo == Modo::Vineta;
        self.ir(s, g[0], entra.then_some(hacia));
        true
    }

    /// Se ha pasado la última página.
    fn acabar(&mut self, s: &mut State) {
        self.acabado = true;
        self.mesa.sin_paso();
        self.panel = None;
        let Some(sig) = self.siguiente.as_ref().filter(|x| x.portada.is_none()) else {
            return;
        };
        let (Some(taller), Some(ruta)) = (self.mesa.taller().cloned(), self.ruta_de(s, &sig.donde))
        else {
            return;
        };
        avisar(s, move || {
            Box::new(Suceso::Portada(portada(&taller, &ruta)))
        });
    }

    fn ruta_de(&self, s: &State, donde: &Donde) -> Option<PathBuf> {
        match donde {
            Donde::Hermano(ruta) => Some(ruta.clone()),
            Donde::Descarga(id) => {
                let f = s.fila_por_id(id)?;
                crate::descarga::lo_suyo(s, &f).into_iter().next()
            }
        }
    }

    /// El que va después: el de al lado o, si no, el que le siga en otra descarga.
    pub(super) fn buscar_siguiente(&mut self, s: &State, pase: &Pase) {
        if let Some(ruta) = pase.hermanos.get(pase.puesto + 1) {
            self.siguiente = Some(Siguiente {
                titulo: super::titulo(ruta),
                donde: Donde::Hermano(ruta.clone()),
                portada: None,
            });
            return;
        }
        let Some(este) = serie::de_nombre(&pase.ruta().to_string_lossy()) else {
            return;
        };
        let filas: Vec<_> = s
            .filas()
            .into_iter()
            .filter(|f| {
                Some(&f.id) != pase.descarga.as_ref()
                    && super::como_se_abre(s, Cosa::Descarga(f)).no.is_none()
                    && super::especie_de(s, f) == super::Especie::Comic
            })
            .collect();
        let nombres = filas.iter().map(|f| (f, f.nombre.as_str()));
        self.siguiente = serie::siguiente(&este, nombres).map(|f| Siguiente {
            titulo: f.titulo(),
            donde: Donde::Descarga(f.id.clone()),
            portada: None,
        });
    }

    /// Cambia cómo se lee y lo recuerda para toda la serie.
    fn cambiar(&mut self, s: &mut State, cambio: impl FnOnce(&mut Gustos)) {
        cambio(&mut self.gustos);
        self.mesa.filtro = color(&self.gustos.luz);
        self.recolocar = true;
        let mut suyo = std::mem::take(recuerdo(s));
        suyo.poner(s, &self.serie, self.gustos);
        *recuerdo(s) = suyo;
    }

    fn poner_modo(&mut self, s: &mut State, tx: &Tx, modo: Modo) {
        if self.gustos.modo == modo {
            return;
        }
        self.por_donde = 0.0;
        self.vineta = 0;
        self.acabado = false;
        self.cambiar(s, |g| g.modo = modo);
        self.colocar();
        self.mesa.encajar(true, true);
        if modo == Modo::Tira {
            self.a_su_altura();
        }
        self.a_la_vineta(true);
        self.decir(
            tx,
            match modo {
                Modo::Una => t!("De una en una"),
                Modo::Doble => t!("Doble página"),
                Modo::Tira => t!("Tira vertical"),
                Modo::Vineta => t!("De viñeta en viñeta"),
            },
        );
    }

    fn poner_sentido(&mut self, s: &mut State, tx: &Tx, sentido: Sentido) {
        self.cambiar(s, |g| g.sentido = Some(sentido));
        // El orden de las viñetas también cambia.
        self.miradas.clear();
        self.vineta = 0;
        self.decir(
            tx,
            match sentido {
                Sentido::Occidental => t!("De izquierda a derecha"),
                Sentido::Manga => t!("De derecha a izquierda"),
            },
        );
    }

    fn poner_ajuste(&mut self, s: &mut State, tx: &Tx, ajuste: Ajuste) {
        self.cambiar(s, |g| g.ajuste = ajuste);
        self.colocar();
        self.mesa.encajar(true, true);
        self.decir(tx, ajuste.nombre());
    }

    fn girar(&mut self, s: &mut State) {
        self.cambiar(s, |g| g.giro = (g.giro + 1) % 4);
        self.colocar();
        self.mesa.encajar(true, true);
    }

    fn marcar(&mut self, s: &mut State, tx: &Tx) {
        let pagina = self.pagina as u32;
        let quitar = self.marcadores.contains(&pagina);
        if quitar {
            self.marcadores.retain(|p| *p != pagina);
        } else {
            self.marcadores.push(pagina);
            self.marcadores.sort_unstable();
        }
        let mut suyo = std::mem::take(recuerdo(s));
        suyo.marcar(s, &self.clave, self.marcadores.clone());
        *recuerdo(s) = suyo;
        self.decir(
            tx,
            &if quitar {
                tf!("Página {} sin marcar", pagina + 1)
            } else {
                tf!("Página {} marcada", pagina + 1)
            },
        );
    }

    fn poner_lupa(&mut self, tx: &Tx) {
        let puesta = !self.mesa.con_lupa();
        self.mesa.poner_lupa(puesta);
        self.decir(
            tx,
            if puesta {
                t!("Con lupa")
            } else {
                t!("Sin lupa")
            },
        );
    }

    fn marcada(&self) -> bool {
        self.marcadores.contains(&(self.pagina as u32))
    }

    /// Lo dice un momento, sin llamar a los controles.
    fn decir(&mut self, tx: &Tx, que: &str) {
        self.letrero = Some((que.to_owned(), tx.clock() + LETRERO));
    }

    /// Se sabe de qué serie es y qué número: hay algo que buscar.
    fn con_serie(&self) -> bool {
        self.numero.is_some()
    }

    fn abrir_panel(&mut self, tx: &mut Tx, panel: Panel) {
        self.panel = (self.panel != Some(panel)).then_some(panel);
        self.ir_a = None;
        match self.panel {
            Some(Panel::Ajustes) => self.regreso.abrir(tx, AJUSTES),
            Some(Panel::Ficha) => self.regreso.abrir(tx, FICHA_AL_LADO),
            // La tira de miniaturas no se lleva el teclado: con ella a la vista se siguen pasando páginas.
            Some(Panel::Miniaturas) | None => {}
        }
    }

    /// Va a la página escrita.
    fn ir_a_la_escrita(&mut self, s: &mut State, tx: &Tx) {
        let Some(escrito) = self.ir_a.take() else {
            return;
        };
        match escrito.text.trim().parse::<usize>() {
            Ok(n) if (1..=self.cuantas()).contains(&n) => self.ir(s, n - 1, None),
            _ => self.decir(tx, &tf!("Hay {} páginas", self.cuantas())),
        }
    }

    /// Pide lo que miden las que aún no se sabe, empezando por donde se va.
    fn medir(&mut self, s: &mut State) {
        let sin_medir = |c: &Self, p: usize| {
            let h = &c.mesa.hojas[p];
            h.medida.is_none() && matches!(h.de, De::Abierto(_))
        };
        if self.medidas == 0 {
            let desde = self.pagina.saturating_sub(2);
            let cerca = (desde..(self.pagina + 6).min(self.cuantas())).collect();
            self.mesa.medir(s, cerca, Urgencia::Ya);
            let resto: Vec<usize> = (0..self.cuantas())
                .filter(|p| sin_medir(self, *p))
                .collect();
            for tanda in resto.chunks(TANDA) {
                self.mesa.medir(s, tanda.to_vec(), Urgencia::Pronto);
            }
            self.medidas = self.cuantas();
        }
    }

    /// Mira viñetas y márgenes de las páginas que se van a ver, si hacen falta.
    fn mirar(&mut self, s: &mut State) {
        if self.gustos.modo != Modo::Vineta && !self.gustos.sin_margenes && !self.se_oye {
            return;
        }
        let sentido = self.sentido();
        let (desde, hasta) = (self.pagina.saturating_sub(1), self.pagina + 4);
        for p in desde..hasta.min(self.cuantas()) {
            let hoja = &self.mesa.hojas[p];
            let De::Abierto(doc) = &hoja.de else {
                continue;
            };
            if self.miradas.contains_key(&p) || hoja.fallo.is_some() || !self.mirando.insert(p) {
                continue;
            }
            let urgencia = if p == self.pagina {
                Urgencia::Ya
            } else {
                Urgencia::Pronto
            };
            let espera = doc.mirar(hoja.numero, sentido, urgencia);
            avisar(s, move || Box::new(Suceso::Mirada(p, espera.esperar())));
        }
    }

    /// Lee lo que pone en las páginas que se miran, de una en una: solo si hay quien lo oiga.
    fn leer_paginas(&mut self, s: &mut State) {
        if !self.se_oye || self.leyendo.is_some() {
            return;
        }
        let toca = self
            .a_la_vista()
            .into_iter()
            .find(|p| !self.leido.contains_key(p));
        let Some(pagina) = toca else { return };
        let Some(hoja) = self.mesa.hojas.get(pagina) else {
            return;
        };
        let (De::Abierto(doc), numero) = (&hoja.de, hoja.numero) else {
            return;
        };
        let doc = doc.clone();
        self.leyendo = Some(pagina);
        avisar(s, move || {
            // Una página que no se puede leer se queda como antes: con su número.
            let hay = crate::reproduccion::captura::renglones(&doc, numero).unwrap_or_default();
            Box::new(Suceso::Leido(pagina, hay))
        });
    }

    /// Lo que pone en lo que se mira, por bocadillos y en su orden.
    fn leidos(&self) -> Vec<(usize, Vec<texto::Bocadillo>)> {
        self.a_la_vista()
            .into_iter()
            .filter_map(|p| {
                let hay = self.leido.get(&p).filter(|x| !x.is_empty())?;
                let suyos = texto::bocadillos(hay, self.vinetas(p), self.al_reves());
                Some((p, suyos))
            })
            .collect()
    }

    fn zoom(&mut self, s: &State, veces: f32) {
        self.mesa.acercar(veces, None, s.oceano.quieto.get());
    }

    /// Lo que pone debajo del título.
    fn detalle(&self) -> String {
        let hay = self.cuantas();
        if hay == 0 {
            return String::new();
        }
        let ven = self.a_la_vista();
        let (primera, ultima) = (ven[0] + 1, ven[ven.len() - 1] + 1);
        let paginas = if primera == ultima {
            tf!("Página {primera} de {hay}")
        } else {
            tf!("Páginas {primera}–{ultima} de {hay}")
        };
        let vinetas = self.vinetas(self.pagina).len();
        if self.gustos.modo == Modo::Vineta && vinetas > 0 {
            tf!("Viñeta {} de {vinetas} · {paginas}", self.vineta + 1)
        } else {
            paginas
        }
    }

    /// «14–15 de 48»: por dónde se va, donde no cabe más. Por qué viñeta ya lo dicen las rayas de abajo.
    fn pagina_corta(&self) -> String {
        let (hay, ven) = (self.cuantas(), self.a_la_vista());
        match (ven.first(), ven.last()) {
            (Some(a), Some(b)) if a != b => tf!("{}–{} de {hay}", a + 1, b + 1),
            (Some(a), _) => tf!("{} de {hay}", a + 1),
            _ => String::new(),
        }
    }

    /// No hay páginas que enseñar: ha fallado o le falta la contraseña.
    fn sin_pagina(&self) -> bool {
        self.fallo.is_some() || self.con_clave.is_some()
    }

    /// Prueba la contraseña que se ha escrito.
    pub(super) fn dar_clave(&mut self, s: &mut State) {
        let Some((suyo, va)) = &mut self.con_clave else {
            return;
        };
        if s.visor.escribe.text.is_empty() {
            // Con una probándose ya no hay nada escrito, y no es que falte.
            if *va != Clave::Probando {
                *va = Clave::Vacia;
            }
            return;
        }
        let Some(doc) = suyo.take() else { return };
        *va = Clave::Probando;
        let dicha = std::mem::take(&mut s.visor.escribe.text);
        avisar(s, move || {
            Box::new(match doc.clave(&dicha).esperar() {
                Ok(()) => mirar(doc, None),
                Err(Fallo::ConClave) => Suceso::ConClave(doc, true),
                Err(Fallo::SinSoporte) => Suceso::Abierto(Err(t!(
                    "Este cómic va cifrado de una manera que aquí no se abre. Descomprímelo con su contraseña y lee la carpeta"
                )
                .to_owned())),
                Err(f) => Suceso::Abierto(Err(tf!("Este cómic {f}"))),
            })
        });
    }

    fn recibir_suyo(&mut self, s: &mut State, suceso: Suceso) {
        match suceso {
            Suceso::Abierto(Ok(a)) => {
                self.con_clave = None;
                self.abierto = true;
                self.cortado = a.cortado;
                self.mesa.hojas = a
                    .paginas
                    .into_iter()
                    .map(|(numero, nombre)| Hoja {
                        nombre,
                        de: De::Abierto(a.doc.clone()),
                        numero,
                        medida: None,
                        trazos: a.trazos,
                        fallo: None,
                    })
                    .collect();
                self.pagina = self.pagina.min(self.cuantas() - 1);
                self.medir(s);
                if let Some(entrada) = a.ficha {
                    let espera = a.doc.ficha_comic(entrada);
                    avisar(s, move || Box::new(Suceso::Ficha(espera.esperar())));
                }
            }
            Suceso::Abierto(Err(motivo)) => {
                self.con_clave = None;
                self.fallo = Some(motivo);
            }
            // Lo releva otro visor.
            Suceso::Cortado => return,
            Suceso::ConClave(doc, mal) => {
                if !mal {
                    s.visor.escribe = TextEdit::default();
                }
                let va = if mal { Clave::NoEs } else { Clave::PorPoner };
                self.con_clave = Some((Some(doc), va));
                return;
            }
            Suceso::Ficha(Ok(ficha)) => {
                let antes = self.sentido();
                self.ficha = Some(ficha);
                if self.sentido() != antes {
                    self.miradas.clear();
                    self.mirando.clear();
                }
            }
            // Sin ficha se lee igual.
            Suceso::Ficha(Err(_)) => {}
            Suceso::Mirada(p, mirada) => {
                self.mirando.remove(&p);
                // Una que no se puede mirar se enseña entera.
                self.miradas.insert(p, mirada.unwrap_or_default());
                if p == self.pagina && self.gustos.modo == Modo::Vineta {
                    self.a_la_vineta(s.oceano.quieto.get());
                }
            }
            Suceso::Leido(pagina, hay) => {
                self.leyendo = None;
                self.leido.insert(pagina, hay);
                return;
            }
            Suceso::Portada(portada) => {
                if let Some(sig) = &mut self.siguiente {
                    sig.portada = portada;
                }
                return;
            }
        }
        self.recolocar = true;
    }
}

/// Deja el lector y busca el número que sigue.
fn buscar_el_siguiente(s: &mut State, tx: &mut Tx) {
    let Some((serie, numero)) =
        super::abierto_como::<Comic>(s).and_then(|c| Some((c.serie.clone(), c.numero?)))
    else {
        return;
    };
    super::salir(s, tx);
    s.ir_a(crate::state::Pantalla::Buscar);
    crate::runtime::buscar_texto(s, &format!("{serie} {}", numero + 1));
}

/// La portada de otro cómic. Fuera del hilo de la interfaz.
fn portada(taller: &taller::Taller, ruta: &Path) -> Option<Pixels> {
    const ALTO: f32 = 420.0;
    let Suceso::Abierto(Ok(otro)) = abrir(taller, ruta, None) else {
        return None;
    };
    let numero = otro.paginas.first()?.0;
    let mide = otro.doc.medidas(vec![numero], Urgencia::Ya);
    let mide = mide.esperar().ok()?.into_iter().next()??;
    let ancho = (ALTO * mide.ancho / mide.alto).clamp(1.0, ALTO * 2.0) as u32;
    let que = Pintar::entera(numero, ancho, ALTO as u32);
    super::lamina::mini(&otro.doc.pintar(que, Urgencia::Ya).esperar().ok()?)
}

/// Lo que se recuerda de cómo se lee. Se lee del disco la primera vez.
fn recuerdo(s: &mut State) -> &mut Recuerdo {
    if s.visor.gustos.is_none() {
        s.visor.gustos = Some(Recuerdo::leer(s));
    }
    s.visor.gustos.get_or_insert_default()
}

/// Página, viñeta y altura dentro de la página en las que se dejó.
fn por_donde_iba(marca: Option<&Marca>) -> (usize, usize, f32) {
    let Some(marca) = marca else {
        return (0, 0, 0.0);
    };
    let dice = |letra: char| marca.donde.split(' ').find_map(|p| p.strip_prefix(letra));
    let vineta = dice('v').and_then(|n| n.parse().ok()).unwrap_or(0);
    let altura = dice('y').and_then(|n| n.parse::<f32>().ok());
    // En doble se apunta la última que se veía.
    (
        marca.parte as usize,
        vineta,
        altura.filter(|n| (0.0..=1.0).contains(n)).unwrap_or(0.0),
    )
}

impl Visor for Comic {
    fn pintar(&self, s: &State, l: &Lienzo, pase: &Pase) -> Partes {
        vista::pintar(self, s, l, pase)
    }

    fn de_noche(&self) -> bool {
        // Al acabar, o si no se puede leer, se está otra vez en la app, con su luz.
        !self.acabado && !self.sin_pagina()
    }

    fn escribe(&self) -> bool {
        self.ir_a.is_some() || self.con_clave.is_some()
    }

    fn listo(&self) -> bool {
        let se_ve = !self.recolocar && !self.mesa.ahora().puestos.is_empty() && self.mesa.lista();
        self.sin_pagina() || self.acabado || se_ve
    }

    fn agua(&self, _: &State) -> bool {
        self.acabado || self.sin_pagina() || self.mesa.con_rota()
    }

    fn escapar(&mut self) -> bool {
        if self.ir_a.take().is_some() {
            return true;
        }
        if std::mem::take(&mut self.menu) || self.panel.take().is_some() {
            return true;
        }
        if self.acabado {
            self.acabado = false;
            return true;
        }
        if self.mesa.con_lupa() {
            self.mesa.poner_lupa(false);
            return true;
        }
        if self.mesa.de_cerca() && self.gustos.modo != Modo::Vineta {
            self.mesa.encajar(true, false);
            return true;
        }
        false
    }

    fn a_la_vista(&self) -> Vec<(undaload_engines::taller::Documento, u32)> {
        self.mesa.a_la_vista()
    }

    fn tecla(&mut self, s: &mut State, _: &mut Pase, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if self.sin_pagina() || self.cuantas() == 0 {
            return false;
        }
        let suya = teclas::hacer(&TECLAS[..], self, s, ev, tx);
        if suya {
            tx.request_poll();
        }
        suya
    }

    fn latir(&mut self, s: &mut State, _: &mut Pase, ahora: f64, tx: &mut Tx) -> bool {
        let mut cambio = false;
        self.se_oye = tx.system_screen_reader();
        if self.se_oye && self.abierto && self.cuantas() > 0 {
            let dicho = self.detalle();
            if self.dicho != dicho {
                tx.announce(dicho.clone(), rune::LiveRegion::Polite);
                self.dicho = dicho;
            }
        }
        self.mesa.poner_pasar(s.preferencias.lectura.pasar);
        if self.mesa.ventana() != self.ventana {
            self.recolocar = true;
        }
        if self.abierto && self.mesa.ventana()[0] > 0.0 {
            self.mesa.abrir_cerca(s, self.pagina);
            self.mirar(s);
            self.leer_paginas(s);
            if self.recolocar {
                self.colocar();
                if !self.mesa.enfocando() {
                    self.mesa.enfocar(self.enfocada(), true);
                }
                cambio = true;
            }
            if self.en_tira() {
                cambio |= self.seguir_la_tira();
            }
        }
        cambio |= self.mesa.latir(s, ahora, tx);
        if self.panel == Some(Panel::Miniaturas) {
            super::mandos::centrar_minis(&self.mesa, tx, self.pagina, s.oceano.quieto.get());
        } else {
            self.mesa.mini_centrada.set(None);
        }
        cambio |= super::mandos::se_va(&mut self.letrero, ahora, tx);
        cambio
    }

    fn recibir(&mut self, s: &mut State, pase: &mut Pase, noticia: Noticia) {
        match self.mesa.recibir(s, noticia) {
            Ok(medidas) => self.recolocar |= medidas,
            Err(noticia) => match noticia.downcast::<Suceso>().map(|suceso| *suceso) {
                Ok(Suceso::Cortado) => {
                    s.visor.relevo = Some(super::documento::incompleto(s, pase));
                }
                Ok(suceso) => self.recibir_suyo(s, suceso),
                Err(_) => {}
            },
        }
    }

    fn otra_clave(&mut self, clave: &str) {
        clave.clone_into(&mut self.clave);
    }

    fn marca(&self) -> Option<Marca> {
        // Sin haber llegado a verse, manda lo que ya estuviera apuntado.
        if self.cuantas() == 0 || !self.mesa.lista() {
            return None;
        }
        let ultima = self.a_la_vista().last().copied().unwrap_or(self.pagina);
        let mut donde = Vec::new();
        if self.carpeta {
            donde.push(CARPETA.to_owned());
        }
        if self.gustos.modo == Modo::Vineta && self.vineta > 0 {
            donde.push(format!("v{}", self.vineta));
        }
        if self.en_tira() && self.por_donde > 0.0 {
            donde.push(format!("y{:.3}", self.por_donde));
        }
        Some(Marca {
            parte: ultima as u32,
            de: self.cuantas() as u32,
            donde: donde.join(" "),
        })
    }
}

/// Con el tipo puesto: sin él, lo que hace cada una tendría que decirlo.
const fn una(
    tecla: &'static str,
    que: &'static str,
    hacer: fn(&mut Comic, &mut State, &mut Tx),
) -> Tecla<Comic> {
    teclas::tecla(tecla, que, hacer)
}

textos! { /// Las de un cómic.
pub(super) const TECLAS: Vec<Tecla<Comic>> = vec![
    una("←", t!("Pasar de página"), |c, s, tx| {
        c.hacia_el_lado(s, tx, -1);
    }),
    una("→", t!("Pasar de página"), |c, s, tx| {
        c.hacia_el_lado(s, tx, 1);
    }),
    una(" ", t!("Pasar de página"), |c, s, tx| c.con_tecla(s, tx, 1)),
    una("⇧ ", "", |c, s, tx| c.con_tecla(s, tx, -1)),
    una("⇟", "", |c, s, tx| c.con_tecla(s, tx, 1)),
    una("⇞", "", |c, s, tx| c.con_tecla(s, tx, -1)),
    una("↓", "", |c, s, tx| c.hacia_abajo(s, tx, 1)),
    una("↑", "", |c, s, tx| c.hacia_abajo(s, tx, -1)),
    una("↖", t!("Ir al principio o al final"), |c, s, tx| {
        c.ir(s, 0, None);
        c.sin_animar(s, tx);
    }),
    una("↘", t!("Ir al principio o al final"), |c, s, tx| {
        c.ir(s, c.cuantas() - 1, None);
        c.sin_animar(s, tx);
    }),
    una("P", t!("Ir a una página"), |c, _, tx| {
        c.ir_a = Some(TextEdit::default());
        c.panel = None;
        tx.focus("ir-a-pagina", false);
    }),
    una("↩", "", |c, s, tx| c.abrir_siguiente(s, tx)).si(|c, _| c.acabado),
    una("⇧T", t!("Miniaturas"), |c, _, tx| {
        c.abrir_panel(tx, Panel::Miniaturas);
    }),
    una(
        "D",
        t!("De dos en dos, seguidas o viñeta a viñeta"),
        |c, s, tx| {
            c.alternar_modo(s, tx, Modo::Doble);
        },
    ),
    una(
        "T",
        t!("De dos en dos, seguidas o viñeta a viñeta"),
        |c, s, tx| {
            c.alternar_modo(s, tx, Modo::Tira);
        },
    ),
    una(
        "G",
        t!("De dos en dos, seguidas o viñeta a viñeta"),
        |c, s, tx| {
            c.alternar_modo(s, tx, Modo::Vineta);
        },
    ),
    una("L", t!("Brillo, color y márgenes"), |c, _, tx| {
        c.abrir_panel(tx, Panel::Ajustes);
    }),
    una("+", t!("Acercar o alejar"), |c, s, _| c.zoom(s, DE_CADA_TOQUE)),
    una("-", t!("Acercar o alejar"), |c, s, _| {
        c.zoom(s, 1.0 / DE_CADA_TOQUE);
    }),
    una("=", "", |c, s, _| c.zoom(s, DE_CADA_TOQUE)),
    una("0", t!("La página entera, o a su tamaño"), |c, s, _| {
        c.mesa.encajar(true, s.oceano.quieto.get());
    }),
    una("1", t!("La página entera, o a su tamaño"), |c, s, _| {
        c.mesa.a_tamano(1.0, None, s.oceano.quieto.get());
    }),
    una("Z", t!("Lupa"), |c, _, tx| c.poner_lupa(tx)),
    una("R", t!("Girar la página"), |c, s, _| c.girar(s)),
    una(
        "B",
        t!("Dejar una señal en la página, o quitarla"),
        |c, s, tx| {
            c.marcar(s, tx);
        },
    ),
    una("I", t!("Sobre este cómic"), |c, _, tx| {
        c.abrir_panel(tx, Panel::Ficha);
    }),
    // El de al lado lo abre el escenario.
    una("N", "", |c, s, tx| {
        if c.siguiente.is_some() {
            c.abrir_siguiente(s, tx);
        } else {
            c.decir(tx, t!("No tienes el siguiente"));
        }
    })
    .si(|c, _| {
        !matches!(
            c.siguiente.as_ref().map(|x| &x.donde),
            Some(Donde::Hermano(_))
        )
    }),
]; }

impl Comic {
    /// Las flechas señalan un lado del papel: en un manga, la izquierda es adelante.
    fn hacia_el_lado(&mut self, s: &mut State, tx: &mut Tx, lado: i32) {
        let al_reves = self.al_reves() && !self.en_tira();
        self.con_tecla(s, tx, if al_reves { -lado } else { lado });
    }

    /// Lo que no cabe se desliza; si cabe, pasa.
    fn hacia_abajo(&mut self, s: &mut State, tx: &mut Tx, hacia: i32) {
        let [_, _, _, h] = self.mesa.visible();
        if self.en_tira() || self.mesa.ahora().mide[1] > h + 1.0 {
            let paso = self.mesa.ventana()[1] * 0.14;
            self.mesa
                .mover(0.0, -paso * hacia as f32, s.oceano.quieto.get());
        } else {
            self.con_tecla(s, tx, hacia);
        }
    }

    fn con_tecla(&mut self, s: &mut State, tx: &mut Tx, hacia: i32) {
        if !self.avanzar(s, hacia, false) && !self.acabado {
            self.decir(tx, t!("Es la primera página"));
        }
        self.sin_animar(s, tx);
    }

    /// Con el teclado no se anima: se pasa muchas veces.
    fn sin_animar(&self, s: &State, tx: &mut Tx) {
        if self.gustos.modo != Modo::Vineta || s.oceano.quieto.get() {
            tx.instant();
        }
    }

    /// Pone ese modo o, si ya estaba, vuelve al de una página.
    fn alternar_modo(&mut self, s: &mut State, tx: &Tx, modo: Modo) {
        let puesto = self.gustos.modo == modo;
        self.poner_modo(s, tx, if puesto { Modo::Una } else { modo });
    }

    /// Abre el que va después.
    fn abrir_siguiente(&mut self, s: &mut State, tx: &mut Tx) {
        match self.siguiente.as_ref().map(|x| x.donde.clone()) {
            Some(Donde::Descarga(id)) => match s.fila_por_id(&id) {
                Some(f) => super::abrir(s, Cosa::Descarga(&f), tx),
                None => s.avisar(Tono::Mal(Sujeto::descarga(&id)), t!("Ese ya no está")),
            },
            // Con este fuera de su sitio no se puede cambiar por otro: lo hace el escenario al acabar.
            Some(Donde::Hermano(_)) => s.visor.pasa = Some(1),
            None => {}
        }
    }

    /// Vuelve a la primera página.
    fn al_principio(&mut self, s: &State) {
        self.ir(s, 0, None);
    }
}

impl Gestos for Comic {
    fn mesa(&mut self) -> &mut Mesa {
        &mut self.mesa
    }

    fn corrida(&self) -> bool {
        self.en_tira()
    }

    fn a_saltos(&self) -> bool {
        self.gustos.modo == Modo::Vineta
    }

    fn pasar(&mut self, s: &mut State, _: &mut Pase, hacia: i32, _: &mut Tx) -> bool {
        self.avanzar(s, hacia, true)
    }

    fn pulsar(&mut self, s: &mut State, _: &mut Pase, donde: [f32; 2], veces: u32, tx: &mut Tx) {
        if self.panel.is_some() || self.ir_a.is_some() {
            self.panel = None;
            self.ir_a = None;
            return;
        }
        let parte = donde[0] / self.mesa.ventana()[0].max(1.0);
        let en_medio = (1.0 / 3.0..2.0 / 3.0).contains(&parte);
        if self.en_tira() || en_medio {
            if veces == 2 && self.gustos.modo != Modo::Vineta {
                de_un_toque(&mut self.mesa, s, donde);
            }
            s.visor.alternar = true;
            return;
        }
        let derecha = parte > 0.5;
        let hacia = if derecha == self.al_reves() { -1 } else { 1 };
        if !self.avanzar(s, hacia, true) && !self.acabado {
            self.decir(tx, t!("Es la primera página"));
        }
    }
}

#[cfg(test)]
mod tests;
