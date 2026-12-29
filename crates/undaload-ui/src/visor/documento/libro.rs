//! El lector: por dónde se va, qué hay abierto y qué se ha pedido. Lo que se ve está en `libro/vista.rs`.
//!
//! Se guarda siempre el sitio del texto y nunca el número de página, que cambia con la letra y con la ventana.
//! Cada capítulo se compone en un hilo de fondo; el que se lee, primero, y los demás detrás para saber cuántas
//! páginas hay.

mod buscar;
mod de_pie;
pub(super) mod enciclopedia;
pub(super) mod medio;
mod vista;
pub(super) mod voz;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use rune::{Drag, GesturePhase, KeyEvent, Phase, SelectionChange, TextEdit, Tx, WheelEvent};
use serde::Serialize;
use serde::de::DeserializeOwned;
use undaload_engines::store::{De, Marca, Store};
use undaload_engines::taller::lectura::{Bloque, Destino, Libro, Sitio};
use undaload_engines::taller::{self, Pintar, Urgencia};

use super::apuntes::{Apuntes, Rotulador, Senal, Subrayado, capitulo_de, cita, en_markdown, entre};
use super::de_pie as de_pie_en;
use super::gusto::{CUERPOS, Gusto, Reparto};
use super::pagina::{
    Compuesto, DISLEXIA, Dibujo, Forma, Letra, Pieza, componer, componer_alrededor,
};
use super::preguntar::{self, Cita, Contesta, Cubre, Material, Preguntas, Respuesta};
use super::reanclar::{self, Alrededor};
use super::todas::{self, Donde, Todas};
use super::traducir::{self, Traduccion};
use crate::errores::Sujeto;
use crate::runtime;
use crate::state::{State, Tono};
use crate::teclas::{self, Tecla};
use crate::visor::hojear::{Hojeo, Pasar};
use crate::visor::lamina::Cuadro;
use crate::visor::regreso::Regreso;
use crate::visor::{Noticia, Pase, avisar};
use buscar::Hallazgo;
pub(in crate::visor) use buscar::{alrededor, en_texto, llana, llanas};
use enciclopedia::{Llegado, Titulados, Tomo, Vuelta};
use voz::Voz;

/// Píxeles por punto con los que se piden las láminas: los de una pantalla Retina.
const ESCALA: f32 = 2.0;
/// Por debajo de este ancho, dos columnas son dos tiras.
const PARA_DOS: f32 = 860.0;
/// Hueco entre dos columnas.
pub(super) const CANAL: f32 = 56.0;
/// Lo que se deja arriba, para la cabecera, y abajo, para el pie.
pub(super) const ARRIBA: f32 = crate::vista::CABECERA + 20.0;
pub(super) const ABAJO: f32 = 64.0;
/// Capítulos compuestos que se guardan.
const GUARDADOS: usize = 8;
/// Letras de un capítulo que tarda en componerse: se empieza por lo que rodea a donde se está. Una novela no llega.
const LARGO: usize = 300_000;
/// Segundos sin escribir hasta que se busca.
const PAUSA: f64 = 0.18;
/// Sitios a los que se puede volver.
const VUELTAS: usize = 50;

/// Lo que se abre a un lado o encima.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Panel {
    Letra,
    Indice,
    Apuntes,
    Buscar,
    Ficha,
    Voz,
    Preguntar,
}

impl Panel {
    pub(super) const fn clave(self) -> &'static str {
        match self {
            Self::Letra => "panel-letra",
            Self::Indice => "panel-indice",
            Self::Apuntes => "panel-apuntes",
            Self::Buscar => "panel-buscar",
            Self::Ficha => "panel-ficha",
            Self::Voz => "panel-voz",
            Self::Preguntar => "panel-preguntar",
        }
    }
}

/// Lo que se ha seleccionado con el ratón.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Seleccion {
    pub de: Sitio,
    pub a: Sitio,
    pub dice: String,
    /// Dónde estaba el puntero al acabar: la barra sale ahí.
    pub donde: [f32; 2],
    /// A qué altura estaba al empezar.
    pub desde: f32,
}

/// Una nota al pie abierta sobre la página.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct AlPie {
    pub sitio: Sitio,
    pub donde: [f32; 2],
}

/// Lo que se está escribiendo en `visor.escribe`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Escribiendo {
    /// La nota de un subrayado.
    Nota(usize),
}

#[derive(Debug)]
enum Lamina {
    Pedida,
    Vista(Cuadro),
    No,
}

pub(crate) struct Lector {
    pub(super) libro: Arc<Libro>,
    /// De dónde salen las láminas; nada en las escenas.
    doc: Option<taller::Documento>,
    nombre: String,
    clave: String,
    ruta: PathBuf,
    /// Las notas de los demás libros.
    pub(super) todas: Todas,
    pub(super) gusto: Gusto,
    pub(super) apuntes: Apuntes,
    /// Letras hasta el principio de cada capítulo, y el total.
    letras: Vec<usize>,
    /// Ancho y alto de la ventana.
    hueco: Option<[f32; 2]>,
    /// Lo que decide la maquetación de ahora; lo que llegue de otra no vale.
    forma: Option<Forma>,
    compuestos: HashMap<u32, Arc<Compuesto>>,
    pedidos: HashSet<u32>,
    /// Alrededor de dónde se ha pedido componer un trozo, por no esperar al capítulo.
    trozo: Option<Sitio>,
    /// A qué altura va el que se desplaza.
    bajado: f32,
    /// A qué altura iba al montar por última vez una tabla larga.
    montado: std::cell::Cell<f32>,
    /// Lo mismo que `bajado`, al cambiar un trozo por su capítulo: hay que llevarlo para que no se mueva lo que se lee.
    recolocar: Option<f32>,
    /// Cambia con la forma: el trabajo de fondo mira si sigue haciendo falta.
    vigente: Arc<AtomicU64>,
    /// Hojas de cada capítulo, cuando se han contado todos.
    pub(super) cuenta: Option<Vec<u32>>,
    contando: bool,
    pub(super) sitio: Sitio,
    /// Se ha pasado la última.
    pub(super) acabado: bool,
    /// La página que pasa.
    pub(super) hojeo: Hojeo,
    laminas: HashMap<(u32, u32), Lamina>,
    pub(super) panel: Option<Panel>,
    pub(super) regreso: Regreso,
    pub(super) seleccion: Option<Seleccion>,
    pub(super) nota: Option<AlPie>,
    pub(super) traduccion: Option<Traduccion>,
    pub(super) preguntas: Preguntas,
    pub(super) escribiendo: Option<Escribiendo>,
    /// El vídeo o el sonido suyo que se ha puesto en marcha.
    medio: Option<medio::EnMarcha>,
    /// De dónde se vino al seguir un enlace.
    pub(super) vuelta: Vec<Vuelta>,
    /// La enciclopedia de la que es, si es de una.
    pub(super) tomo: Option<Tomo>,
    /// Cuántos artículos van: una lámina que llegue de otro no es de este.
    numero: u64,
    pub(super) buscado: String,
    pub(super) hallazgos: Arc<Vec<Hallazgo>>,
    pub(super) hallado: usize,
    buscando: bool,
    /// Lo que hay escrito y desde cuándo.
    escrito: (String, f64),
    pub(super) voz: Voz,
    /// Las voces que hay para este idioma, desde que se abre su panel.
    pub(super) voces: Vec<rune_speech::SpeechVoice>,
    /// Por dónde se lleva la barra de abajo mientras se arrastra.
    pub(super) arrastre: Option<f32>,
    puntero: [f32; 2],
    /// La altura a la que se empezó a seleccionar lo que se está seleccionando.
    empezo: Option<f32>,
    /// Lo que llevan los dedos de arriba abajo, que no arrastra la página pero la pasa.
    rueda: f32,
    /// Este gesto ya ha pasado una.
    ha_pasado: bool,
    /// Desde cuándo se mira esta página.
    desde: Option<f64>,
    ahora: f64,
    /// Falta guardar por dónde se va.
    sin_guardar: Option<f64>,
    /// Al que se desplaza hay que llevarlo a donde se va.
    por_llevar: bool,
    /// Hay quien lo oye con VoiceOver.
    se_oye: bool,
    /// Se acaba de pasar página: VoiceOver sigue por su primer párrafo.
    pub(super) por_oir: bool,
    /// Compone en el acto y sin hilos: en las escenas y en las pruebas.
    pub(super) en_el_acto: bool,
}

impl std::fmt::Debug for Lector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Lector")
            .field("sitio", &self.sitio)
            .field("panel", &self.panel)
            .finish_non_exhaustive()
    }
}

/// Qué columnas de un capítulo se ven juntas. Van de `n` en `n`, y el principio del libro abre siempre hoja: la
/// licencia no se queda en la página de al lado.
#[derive(Clone, Copy, Debug)]
struct Pliegos {
    n: usize,
    /// La columna en la que empieza el libro; cero si no es en este capítulo.
    corte: usize,
}

impl Pliegos {
    fn de(libro: &Libro, capitulo: u32, c: &Compuesto, n: usize) -> Self {
        let comienzo = libro.comienzo;
        let corte = if let Some(abre) = c.abre {
            abre
        } else if comienzo.capitulo == capitulo && comienzo.bloque > 0 {
            c.columna(comienzo)
        } else {
            0
        };
        Self { n, corte }
    }

    /// La primera de las que se ven con esta.
    fn primera(self, columna: usize) -> usize {
        let desde = if columna < self.corte { 0 } else { self.corte };
        desde + (columna - desde) / self.n * self.n
    }

    /// La que ya no se ve.
    fn fin(self, primera: usize) -> usize {
        let fin = primera.saturating_add(self.n);
        if primera < self.corte {
            fin.min(self.corte)
        } else {
            fin
        }
    }

    /// Hojas que hay antes de esa columna, que abre una.
    fn hojas_hasta(self, primera: usize) -> usize {
        let (antes, n) = (self.corte.min(primera), self.n);
        antes.div_ceil(n) + (primera - antes).div_ceil(n)
    }
}

struct Hecho {
    vigente: u64,
    capitulo: u32,
    compuesto: Compuesto,
}

struct Contado {
    vigente: u64,
    hojas: Vec<u32>,
}

struct Revelada {
    numero: u64,
    recurso: u32,
    ancho: u32,
    cuadro: Option<Cuadro>,
}

struct Buscado {
    numero: u64,
    que: String,
    hallazgos: Vec<Hallazgo>,
}

/// El sitio escrito para la base de datos: «capítulo/bloque/byte».
fn escribir_sitio(s: Sitio) -> String {
    format!("{}/{}/{}", s.capitulo, s.bloque, s.byte)
}

pub(super) fn leer_sitio(dicho: &str) -> Option<Sitio> {
    // Detrás puede decir en qué artículo.
    let dicho = dicho.split(' ').next().unwrap_or_default();
    let mut partes = dicho.split('/').map(|p| p.parse().ok());
    Some(Sitio {
        capitulo: partes.next()??,
        bloque: partes.next()??,
        byte: partes.next()??,
    })
}

impl Lector {
    pub fn nuevo(
        s: &State,
        pase: &Pase,
        libro: Libro,
        doc: Option<taller::Documento>,
        nombre: String,
        apuntes: Apuntes,
    ) -> Self {
        let letras = libro.letras();
        // Quien se quedó en la primera línea del archivo aún no había empezado: solo había visto la licencia.
        let sitio = pase
            .marca
            .as_ref()
            .and_then(|m| leer_sitio(&m.donde))
            .filter(|s| *s != Sitio::default())
            .unwrap_or(libro.comienzo);
        let mut l = Self {
            letras,
            doc,
            nombre,
            clave: pase.clave.clone(),
            ruta: pase.ruta().to_owned(),
            todas: Todas::default(),
            gusto: s.preferencias.lectura.clone().sano(),
            apuntes,
            hueco: None,
            forma: None,
            compuestos: HashMap::new(),
            pedidos: HashSet::new(),
            trozo: None,
            bajado: 0.0,
            montado: std::cell::Cell::new(0.0),
            recolocar: None,
            vigente: Arc::new(AtomicU64::new(0)),
            cuenta: None,
            contando: false,
            sitio: Sitio::default(),
            hojeo: Hojeo::default(),
            laminas: HashMap::new(),
            panel: None,
            regreso: Regreso::default(),
            seleccion: None,
            nota: None,
            traduccion: None,
            preguntas: Preguntas::default(),
            escribiendo: None,
            medio: None,
            vuelta: Vec::new(),
            tomo: None,
            numero: 0,
            buscado: String::new(),
            hallazgos: Arc::default(),
            hallado: 0,
            buscando: false,
            escrito: (String::new(), 0.0),
            voz: Voz::default(),
            voces: Vec::new(),
            arrastre: None,
            puntero: [0.0; 2],
            empezo: None,
            rueda: 0.0,
            ha_pasado: false,
            desde: None,
            ahora: 0.0,
            sin_guardar: None,
            acabado: false,
            por_llevar: true,
            se_oye: false,
            por_oir: false,
            en_el_acto: false,
            libro: Arc::new(libro),
        };
        l.sitio = l.dentro(sitio);
        // En otra app ya se iba por más adelante. Lo de aquí manda, si se ha empezado.
        if let Some(parte) = l.apuntes.parte.take()
            && pase.marca.is_none()
        {
            l.sitio = l.en_la_parte(parte);
        }
        l
    }

    /// Dice una vez, al abrirlo, lo que se apuntó en otra edición y en esta no está.
    pub(super) fn avisar_de_los_sueltos(&mut self, s: &mut State) {
        let faltan = std::mem::take(&mut self.apuntes.por_avisar);
        if let Some(dicho) = reanclar::aviso(faltan) {
            s.avisar(Tono::Mal(Sujeto::del_visor(s)), dicho);
            self.guardar_apuntes(s);
        }
    }

    /// Un sitio que existe: el archivo pudo cambiar desde que se apuntó.
    fn dentro(&self, s: Sitio) -> Sitio {
        let ultimo = self.libro.capitulos.len().saturating_sub(1) as u32;
        if s.capitulo > ultimo {
            return Sitio {
                capitulo: ultimo,
                ..Sitio::default()
            };
        }
        let bloques = &self.libro.capitulos[s.capitulo as usize].bloques;
        let bloque = s.bloque.min(bloques.len().saturating_sub(1) as u32);
        let largo = match bloques.get(bloque as usize) {
            Some(b @ (Bloque::Parrafo(_) | Bloque::Tabla(_))) => b.letras() as u32,
            _ => 0,
        };
        Sitio {
            capitulo: s.capitulo,
            bloque,
            byte: if bloque == s.bloque {
                s.byte.min(largo)
            } else {
                0
            },
        }
    }

    /// De pie siempre va por páginas: un renglón detrás de otro hacia la izquierda no se sabe dónde acaba.
    pub(super) fn seguido(&self) -> bool {
        self.gusto.reparto == Reparto::Seguido && !self.vertical()
    }

    /// Solo se ofrece poner de pie lo que se escribe así.
    pub(super) fn se_pone_de_pie(&self) -> bool {
        let idioma = self.libro.idioma.as_deref().unwrap_or_default();
        idioma.to_ascii_lowercase().starts_with("ja")
    }

    /// De arriba abajo: lo que diga la persona o, si no ha dicho nada, como venga. Los que van así pasan las páginas al
    /// revés, y es lo que dice el libro.
    pub(super) fn vertical(&self) -> bool {
        self.se_pone_de_pie() && self.gusto.vertical.unwrap_or(self.libro.al_reves)
    }

    /// La página siguiente está a la izquierda.
    pub(super) fn al_reves(&self) -> bool {
        if self.se_pone_de_pie() {
            self.vertical()
        } else {
            self.libro.al_reves
        }
    }

    pub(super) fn caben_dos(&self) -> bool {
        self.hueco.is_some_and(|h| h[0] >= PARA_DOS)
    }

    /// Cuántas columnas se ven a la vez.
    pub(super) fn a_la_vez(&self) -> usize {
        if self.gusto.reparto == Reparto::Dos && self.caben_dos() {
            2
        } else {
            1
        }
    }

    pub(super) fn forma(&self) -> Option<&Forma> {
        self.forma.as_ref()
    }

    /// Lo que mide una columna en esta ventana, con estos gustos.
    fn que_forma(&self, [ancho, alto]: [f32; 2]) -> Forma {
        let margen = if ancho < 560.0 {
            [16.0, 22.0, 34.0]
        } else {
            [36.0, 64.0, 112.0]
        }[usize::from(self.gusto.margen.min(2))];
        let columnas = self.a_la_vez() as f32;
        let libre = ancho - margen * 2.0 - CANAL * (columnas - 1.0);
        // Más de unas setenta letras por renglón cansan: al volver se pierde el siguiente.
        let tope = self.gusto.cuerpo * if columnas > 1.0 { 32.0 } else { 36.0 };
        let libro = &self.libro;
        if self.vertical() {
            let g = &self.gusto;
            let ancho = (libre / columnas).min(g.cuerpo * g.interlinea * de_pie_en::RENGLONES);
            let alto = (alto - ARRIBA - ABAJO).min(g.cuerpo * de_pie_en::LETRAS);
            return Forma {
                ancho: alto.max(120.0).floor(),
                alto: ancho.max(120.0).floor(),
                familia: de_pie_en::familia(g.letra, g.familia()),
                cuerpo: g.cuerpo,
                interlinea: g.interlinea,
                justificado: g.justificado,
                guiones: false,
                entre_letras: g.huecos().0,
                entre_palabras: None,
                con_aire: false,
                de_pie: true,
            };
        }
        Forma {
            ancho: (libre / columnas).min(tope).max(120.0).floor(),
            alto: (alto - ARRIBA - ABAJO).max(120.0).floor(),
            familia: self.gusto.familia(),
            cuerpo: self.gusto.cuerpo,
            interlinea: self.gusto.interlinea,
            justificado: self.gusto.justificado,
            guiones: self.gusto.guiones
                && self.gusto.justificado
                && taller::lectura::silabas::se_parte(libro.idioma.as_deref()),
            entre_letras: self.gusto.huecos().0,
            entre_palabras: self.gusto.huecos().1,
            con_aire: !["EPUB", "MOBI", "AZW3", "FictionBook", t!("Texto")]
                .iter()
                .any(|f| libro.formato.starts_with(f) && !libro.formato.contains("con formato"))
                || libro.formato.starts_with("Texto Open"),
            de_pie: false,
        }
    }

    /// La ventana mide esto.
    pub(super) fn medir(&mut self, s: &mut State, hueco: [f32; 2]) {
        if self.hueco != Some(hueco) && hueco[0] > 1.0 && hueco[1] > 1.0 {
            self.hueco = Some(hueco);
            self.recomponer(s);
            self.medir_hojeo(s.oceano.quieto.get());
        }
    }

    /// Vuelve a componer si ha cambiado algo de lo que depende.
    fn recomponer(&mut self, s: &mut State) {
        let Some(hueco) = self.hueco else { return };
        let forma = self.que_forma(hueco);
        if self.forma == Some(forma) {
            return;
        }
        self.forma = Some(forma);
        if !self.en_el_acto {
            self.hojeo.parar();
        }
        self.vigente.fetch_add(1, Ordering::Relaxed);
        // Lo de antes se sigue viendo hasta que llegue lo nuevo, salvo que aún no hubiera nada.
        self.pedidos.clear();
        self.trozo = None;
        self.por_llevar = true;
        self.cuenta = None;
        self.contando = false;
        if !self.en_el_acto {
            self.seleccion = None;
        }
        self.compuestos.retain(|c, _| *c == self.sitio.capitulo);
        self.pedir(s);
    }

    /// Pide lo que falte: este capítulo, los de al lado, las láminas y la cuenta de páginas.
    fn pedir(&mut self, s: &mut State) {
        let Some(forma) = self.forma else { return };
        let vigente = self.vigente.load(Ordering::Relaxed);
        let ultimo = self.libro.capitulos.len() as u32 - 1;
        let este = self.sitio.capitulo;
        self.soltar_lo_de_fuera();
        self.pedir_un_trozo(s, forma, vigente);
        let hacen_falta = [
            Some(este),
            (este < ultimo).then_some(este + 1),
            este.checked_sub(1),
        ];
        for capitulo in hacen_falta.into_iter().flatten() {
            if !self.pedidos.insert(capitulo) {
                continue;
            }
            let (libro, reloj) = (Arc::clone(&self.libro), Arc::clone(&self.vigente));
            if self.en_el_acto {
                let c = &libro.capitulos[capitulo as usize];
                if let Some(mut c) = componer(c, &libro.recursos, &forma, &|| true) {
                    c.vez = vigente;
                    self.compuestos.insert(capitulo, Arc::new(c));
                }
                continue;
            }
            avisar(s, move || {
                let sigue = || reloj.load(Ordering::Relaxed) == vigente;
                let c = &libro.capitulos[capitulo as usize];
                match componer(c, &libro.recursos, &forma, &sigue) {
                    Some(compuesto) => Box::new(Hecho {
                        vigente,
                        capitulo,
                        compuesto,
                    }),
                    None => Box::new(()),
                }
            });
        }
        if let Some(c) = self.compuestos.get(&este) {
            // Contar uno largo es volver a componerlo: se espera a tenerlo.
            if c.entero() && (c.vez == vigente || !self.es_largo(este)) {
                self.contar(s, forma, vigente);
            }
            self.pedir_laminas(s);
        }
        if self.compuestos.len() > GUARDADOS {
            let cerca = |c: &u32| c.abs_diff(este) <= 2;
            self.compuestos.retain(|c, _| cerca(c));
            self.pedidos.retain(cerca);
        }
    }

    fn es_largo(&self, capitulo: u32) -> bool {
        let c = capitulo as usize;
        let hasta = |c: usize| self.letras.get(c).copied().unwrap_or(0);
        hasta(c + 1).saturating_sub(hasta(c)) > LARGO
    }

    /// Lo que se lee es de un capítulo largo que aún se está repartiendo en páginas.
    pub(super) fn repartiendo(&self) -> bool {
        !self.seguido() && self.cuenta.is_none() && self.es_largo(self.sitio.capitulo)
    }

    /// Un trozo solo vale mientras se esté en él.
    fn soltar_lo_de_fuera(&mut self) {
        let sitio = self.sitio;
        if self.capitulo().is_some_and(|c| !c.contiene(sitio)) {
            self.compuestos.remove(&sitio.capitulo);
        }
    }

    /// De un capítulo largo, lo que rodea a donde se está: llega enseguida, y el resto lo cambia sin que se note.
    fn pedir_un_trozo(&mut self, s: &mut State, forma: Forma, vigente: u64) {
        /// Páginas que quedan cuando se pide el siguiente.
        const CERCA: usize = 6;
        let sitio = self.sitio;
        if self.en_el_acto || self.trozo == Some(sitio) || !self.es_largo(sitio.capitulo) {
            return;
        }
        if let Some(c) = self.capitulo().filter(|c| c.vez == vigente) {
            let va = c.columna(sitio);
            let por_detras = c.acaba() || va + CERCA < c.columnas();
            let por_delante = c.empieza() || va >= CERCA;
            if self.seguido() || por_detras && por_delante {
                return;
            }
        }
        self.trozo = Some(sitio);
        let (libro, reloj) = (Arc::clone(&self.libro), Arc::clone(&self.vigente));
        avisar(s, move || {
            let sigue = || reloj.load(Ordering::Relaxed) == vigente;
            let c = &libro.capitulos[sitio.capitulo as usize];
            match componer_alrededor(c, &libro.recursos, &forma, sitio, &sigue) {
                Some(compuesto) => Box::new(Hecho {
                    vigente,
                    capitulo: sitio.capitulo,
                    compuesto,
                }),
                None => Box::new(()),
            }
        });
    }

    /// Llega un capítulo compuesto, o un trozo suyo.
    fn llega_compuesto(&mut self, s: &mut State, capitulo: u32, mut nuevo: Compuesto) {
        let vigente = self.vigente.load(Ordering::Relaxed);
        nuevo.vez = vigente;
        let es_este = capitulo == self.sitio.capitulo;
        let habia = self.compuestos.get(&capitulo).filter(|c| c.vez == vigente);
        if !nuevo.entero()
            && (!es_este || !nuevo.contiene(self.sitio) || habia.is_some_and(|c| c.entero()))
        {
            return;
        }
        if es_este && let Some(antes) = habia.filter(|c| !c.entero()).cloned() {
            if self.seguido() {
                // Encima hay ahora lo que faltaba.
                let baja = nuevo.altura(self.sitio) - antes.altura(self.sitio);
                self.recolocar = Some(self.bajado + baja);
            } else {
                let se_lee = antes.sitio(capitulo, self.primera(&antes));
                let abre = self
                    .pliegos(capitulo, &nuevo)
                    .primera(nuevo.columna(se_lee));
                if nuevo.sitio(capitulo, abre) != se_lee {
                    let Some(forma) = self.forma.filter(|_| nuevo.entero()) else {
                        // Se ha vuelto atrás mientras venía: con él se movería la página, y el de antes aún vale.
                        return;
                    };
                    let suyo = &self.libro.capitulos[capitulo as usize];
                    nuevo.abrir_en(suyo, &forma, se_lee);
                }
            }
        }
        self.compuestos.insert(capitulo, Arc::new(nuevo));
        if es_este {
            self.pedir(s);
        }
    }

    fn contar(&mut self, s: &mut State, forma: Forma, vigente: u64) {
        if self.contando || self.seguido() {
            return;
        }
        self.contando = true;
        let (libro, reloj) = (Arc::clone(&self.libro), Arc::clone(&self.vigente));
        let n = self.a_la_vez();
        // Los que ya están no hay que componerlos otra vez.
        let mut hechos = self.compuestos.clone();
        hechos.retain(|_, c| c.entero() && c.vez == vigente);
        let todo = move |sigue: &dyn Fn() -> bool| {
            libro
                .capitulos
                .iter()
                .zip(0_u32..)
                .map(|(c, i)| {
                    let c = match hechos.get(&i) {
                        Some(hecho) => Arc::clone(hecho),
                        None => Arc::new(componer(c, &libro.recursos, &forma, sigue)?),
                    };
                    let hojas = Pliegos::de(&libro, i, &c, n).hojas_hasta(c.columnas());
                    Some(hojas as u32)
                })
                .collect::<Option<Vec<u32>>>()
        };
        if self.en_el_acto {
            self.cuenta = todo(&|| true);
            return;
        }
        avisar(s, move || {
            match todo(&|| reloj.load(Ordering::Relaxed) == vigente) {
                Some(hojas) => Box::new(Contado { vigente, hojas }),
                None => Box::new(()),
            }
        });
    }

    /// Las láminas de lo que se ve y de lo que viene.
    fn pedir_laminas(&mut self, s: &mut State) {
        let Some(doc) = self.doc.clone() else { return };
        let mut faltan = Vec::new();
        // De pie, lo compuesto está tumbado y la imagen no.
        let vertical = self.vertical();
        let mide = |p: &Pieza| {
            if vertical {
                (p.alto, p.ancho)
            } else {
                (p.ancho, p.alto)
            }
        };
        if let Some(c) = self.compuestos.get(&self.sitio.capitulo) {
            let (columna, n) = (self.primera(c), self.a_la_vez());
            let hasta = (columna + n * 2).min(c.columnas());
            let trozo = if self.seguido() {
                0.0..c.alto
            } else {
                c.trozo(columna.saturating_sub(n)).start..c.trozo(hasta - 1).end
            };
            for p in &c.piezas[c.entre(&trozo)] {
                if let Some(recurso) = p.dibujo.lamina() {
                    faltan.push((recurso, mide(p), Urgencia::Ya));
                }
            }
        }
        // La primera del capítulo siguiente suele ser su portada.
        let siguiente = self.compuestos.get(&(self.sitio.capitulo + 1));
        if let Some(p) = siguiente.and_then(|c| c.piezas.first())
            && let Some(recurso) = p.dibujo.lamina()
        {
            faltan.push((recurso, mide(p), Urgencia::Pronto));
        }
        for (recurso, (ancho, alto), urgencia) in faltan {
            let medida = [ancho, alto].map(|n| ((n * ESCALA).round() as u32).clamp(1, 8192));
            let clave = (recurso, medida[0]);
            if self.laminas.contains_key(&clave) {
                continue;
            }
            self.laminas.insert(clave, Lamina::Pedida);
            let que = Pintar::entera(0, medida[0], medida[1]);
            let suya = self.libro.recursos.get(recurso as usize);
            let espera = match suya.filter(|_| self.tomo.is_some()) {
                Some(suya) => doc.lamina_de_articulo(&suya.nombre, que, urgencia),
                None => doc.lamina_de_libro(&self.nombre, recurso, que, urgencia),
            };
            let numero = self.numero;
            avisar(s, move || {
                let cuadro = espera.esperar().ok().and_then(|l| Cuadro::de(&l).ok());
                Box::new(Revelada {
                    numero,
                    recurso,
                    ancho: medida[0],
                    cuadro,
                })
            });
        }
    }

    /// La lámina de un recurso, a cualquier tamaño que se tenga; `Err` si no se puede ver.
    pub(super) fn lamina(&self, recurso: u32, ancho: f32) -> Result<Option<&Cuadro>, ()> {
        let suya = (recurso, ((ancho * ESCALA).round() as u32).clamp(1, 8192));
        match self.laminas.get(&suya) {
            Some(Lamina::Vista(c)) => return Ok(Some(c)),
            Some(Lamina::No) => return Err(()),
            _ => {}
        }
        // Mientras llega la buena, la de antes vale.
        Ok(self.laminas.iter().find_map(|((r, _), l)| match l {
            Lamina::Vista(c) if *r == recurso => Some(c),
            _ => None,
        }))
    }

    pub(super) fn capitulo(&self) -> Option<&Arc<Compuesto>> {
        self.compuestos.get(&self.sitio.capitulo)
    }

    pub(super) fn compuesto(&self, capitulo: u32) -> Option<&Arc<Compuesto>> {
        self.compuestos.get(&capitulo)
    }

    /// Dónde está la página de al lado: su capítulo y su primera columna. Nada si no hay o aún no está compuesta.
    pub(super) fn vecina(&self, adelante: bool) -> Option<(u32, usize)> {
        let (c, este) = (self.capitulo()?, self.sitio.capitulo);
        let (pliegos, va) = (self.pliegos(este, c), self.primera(c));
        if adelante {
            let sigue = pliegos.fin(va);
            return if sigue < c.columnas() {
                Some((este, sigue))
            } else {
                let otro = self.compuestos.get(&(este + 1));
                otro.filter(|otro| c.acaba() && otro.empieza())
                    .map(|_| (este + 1, 0))
            };
        }
        if va > 0 {
            return Some((este, pliegos.primera(va - 1)));
        }
        let antes = este.checked_sub(1).filter(|_| c.empieza())?;
        let c = self.compuestos.get(&antes).filter(|c| c.acaba())?;
        Some((antes, self.pliegos(antes, c).primera(c.columnas() - 1)))
    }

    /// La primera columna de las que se ven.
    pub(super) fn primera(&self, c: &Compuesto) -> usize {
        self.pliegos(self.sitio.capitulo, c)
            .primera(c.columna(self.sitio))
    }

    fn pliegos(&self, capitulo: u32, c: &Compuesto) -> Pliegos {
        Pliegos::de(&self.libro, capitulo, c, self.a_la_vez())
    }

    /// Las columnas de una hoja de ese capítulo que empieza en `va`.
    pub(super) fn de_la_hoja(
        &self,
        capitulo: u32,
        c: &Compuesto,
        va: usize,
    ) -> std::ops::Range<usize> {
        va..self.pliegos(capitulo, c).fin(va).min(c.columnas())
    }

    /// Las que se ven.
    fn a_la_vista(&self, c: &Compuesto) -> std::ops::Range<usize> {
        self.de_la_hoja(self.sitio.capitulo, c, self.primera(c))
    }

    /// Va a un sitio, y dice si la página cambia.
    fn ir(&mut self, s: &mut State, a: Sitio) -> bool {
        let a = self.dentro(a);
        let antes = (
            self.sitio.capitulo,
            self.capitulo().map(|c| self.primera(c)),
        );
        self.sitio = a;
        self.acabado = false;
        self.soltar_lo_de_fuera();
        let ahora = (a.capitulo, self.capitulo().map(|c| self.primera(c)));
        let cambia = antes != ahora || self.seguido();
        if cambia {
            // A quien la pasa con el dedo se la deja entrar después.
            self.hojeo.parar();
            self.por_oir = self.se_oye;
            self.seleccion = None;
            self.nota = None;
            self.desde = Some(self.ahora);
            self.sin_guardar = Some(self.ahora);
            self.por_llevar = true;
        }
        self.pedir(s);
        cambia
    }

    /// Va a un sitio lejano y deja apuntado de dónde se viene.
    pub(super) fn saltar(&mut self, s: &mut State, a: Sitio) {
        let antes = self.aqui();
        if self.ir(s, a) {
            self.apuntar_vuelta(antes);
        }
    }

    fn apuntar_vuelta(&mut self, antes: Vuelta) {
        self.vuelta.push(antes);
        if self.vuelta.len() > VUELTAS {
            self.vuelta.remove(0);
        }
    }

    pub(super) fn volver(&mut self, s: &mut State) {
        let Some(a) = self.vuelta.pop() else { return };
        let suyo = self.tomo.as_ref().map(|t| &t.ruta);
        match &a.articulo {
            Some(otro) if suyo != Some(otro) => self.ir_a_articulo(s, otro, None, Some(a.sitio)),
            _ => _ = self.ir(s, a.sitio),
        }
    }

    /// Se ha pasado la última página.
    pub(super) fn acabar(&mut self) {
        self.acabado = true;
        self.hojeo.parar();
        self.panel = None;
        self.seleccion = None;
        self.nota = None;
    }

    /// Pasa página, sin más: con el teclado se hace muchas veces y no se anima. Dice si había más.
    pub(super) fn pasar(&mut self, s: &mut State, adelante: bool) -> bool {
        if self.acabado {
            // Hacia atrás se vuelve a la última página.
            self.acabado = adelante;
            return !adelante;
        }
        let Some(c) = self.capitulo().cloned() else {
            return false;
        };
        if adelante {
            self.aprender(s, &c, self.primera(&c));
        }
        let a = match self.vecina(adelante) {
            // Por el principio de un capítulo se entra a su primera línea, no a su primera columna.
            Some((capitulo, 0)) => Sitio {
                capitulo,
                ..Sitio::default()
            },
            Some((capitulo, columna)) => self.compuestos[&capitulo].sitio(capitulo, columna),
            // Se acaba lo que hay de este: se sigue por ahí, y el trozo que venga empieza en la misma línea.
            None if adelante && !c.acaba() => {
                let Some((bloque, byte)) = c.tramo.and_then(|t| t.sigue) else {
                    return false;
                };
                Sitio {
                    capitulo: self.sitio.capitulo,
                    bloque,
                    byte,
                }
            }
            // Lo de antes llega con el capítulo, que está al caer.
            None if !adelante && !c.empieza() => return false,
            // Aún se está componiendo: se va igual, y saldrá en cuanto esté.
            None if adelante => {
                let capitulo = self.sitio.capitulo + 1;
                if capitulo as usize >= self.libro.capitulos.len() {
                    // De una enciclopedia no se llega al final: se sigue por otro artículo.
                    if self.tomo.is_none() && self.al_final() {
                        self.acabar();
                    }
                    return false;
                }
                Sitio {
                    capitulo,
                    ..Sitio::default()
                }
            }
            None => match self.sitio.capitulo.checked_sub(1) {
                Some(capitulo) => Sitio {
                    capitulo,
                    bloque: u32::MAX,
                    byte: 0,
                },
                None => return false,
            },
        };
        self.ir(s, a);
        true
    }

    /// Pasa página y se la ve pasar: con el ratón, con los dedos o porque la voz llega al final.
    pub(super) fn pasar_a_la_vista(&mut self, s: &mut State, adelante: bool) -> bool {
        let (se_ve, lejos) = (self.vecina(adelante).is_some(), self.hojeo.lejos());
        let velocidad = self.hojeo.velocidad();
        if !self.pasar(s, adelante) {
            return false;
        }
        if se_ve {
            self.hojeo.seguir(lejos, velocidad);
            self.hojeo.entrar(if adelante { 1 } else { -1 });
        }
        true
    }

    /// Lo que mide la hoja y cómo pasa.
    fn medir_hojeo(&mut self, quieto: bool) {
        let ancho = self.hueco.map_or(1.0, |h| h[0]);
        let pasar = self.como_pasa(quieto);
        let (doble, al_reves) = (self.a_la_vez() == 2, self.al_reves());
        self.hojeo.medir(ancho, pasar, doble, al_reves);
    }

    pub(super) fn como_pasa(&self, quieto: bool) -> Pasar {
        // Con VoiceOver la página cambia sin más: lo que se está oyendo no puede irse de su sitio.
        if quieto || self.se_oye {
            Pasar::Nada
        } else {
            self.gusto.pasar
        }
    }

    /// De lo que se ha tardado en esta página sale lo que se tarda en leer.
    fn aprender(&mut self, s: &mut State, c: &Compuesto, va: usize) {
        let Some(desde) = self.desde else { return };
        let fin = self.a_la_vista(c).end;
        let trozo = c.trozo(va).start..c.trozo(fin - 1).end;
        let bloques = &self.libro.capitulos[self.sitio.capitulo as usize].bloques;
        // De un párrafo partido cuenta la parte que se ve.
        let letras: f32 = c.piezas[c.entre(&trozo)]
            .iter()
            .zip(&bloques[c.entre(&trozo)])
            .map(|(p, b)| {
                let visto = (p.y + p.alto).min(trozo.end) - p.y.max(trozo.start);
                b.letras() as f32 * (visto / p.alto.max(1.0)).clamp(0.0, 1.0)
            })
            .sum();
        if !self.voz.leyendo() && self.gusto.aprender(letras as usize, self.ahora - desde) {
            // Se guarda al cerrar, con lo demás: escribirlo en cada página no hace falta.
            s.preferencias.lectura.ritmo = self.gusto.ritmo;
        }
    }

    /// Letras leídas hasta aquí, y las que hay.
    pub(super) fn leidas(&self) -> (usize, usize) {
        let total = self.letras.last().copied().unwrap_or(0).max(1);
        (self.letras_hasta(self.sitio), total)
    }

    fn letras_hasta(&self, a: Sitio) -> usize {
        let c = a.capitulo as usize;
        let bloques = self.libro.capitulos.get(c).map(|c| &c.bloques);
        let suyas: usize = bloques
            .into_iter()
            .flatten()
            .take(a.bloque as usize)
            .map(Bloque::letras)
            .sum();
        self.letras.get(c).copied().unwrap_or(0) + suyas + a.byte as usize
    }

    /// ¿Se está en la última página?
    pub(super) fn al_final(&self) -> bool {
        self.sitio.capitulo as usize + 1 == self.libro.capitulos.len()
            && self
                .capitulo()
                .is_some_and(|c| c.acaba() && self.a_la_vista(c).end >= c.columnas())
            && !self.seguido()
    }

    /// De 0 a 1, lo que se lleva.
    pub(super) fn avance(&self) -> f32 {
        if self.al_final() {
            return 1.0;
        }
        let (van, total) = self.leidas();
        van as f32 / total as f32
    }

    /// Va a una parte del libro: 0 es el principio.
    pub(super) fn ir_a_parte(&mut self, s: &mut State, parte: f32) {
        self.ir(s, self.en_la_parte(parte));
    }

    fn en_la_parte(&self, parte: f32) -> Sitio {
        let total = self.letras.last().copied().unwrap_or(0);
        let busca = (f64::from(parte.clamp(0.0, 1.0)) * total as f64) as usize;
        let c = self
            .letras
            .partition_point(|l| *l <= busca)
            .saturating_sub(1)
            .min(self.libro.capitulos.len() - 1);
        let mut resto = busca - self.letras[c].min(busca);
        let bloques = &self.libro.capitulos[c].bloques;
        let mut bloque = 0;
        while bloque + 1 < bloques.len() && resto >= bloques[bloque].letras() {
            resto -= bloques[bloque].letras();
            bloque += 1;
        }
        let byte = match &bloques[bloque] {
            Bloque::Tabla(_) => resto,
            b => b
                .texto()
                .map_or(0, |t| t.floor_char_boundary(resto.min(t.len()))),
        };
        Sitio {
            capitulo: c as u32,
            bloque: bloque as u32,
            byte: byte as u32,
        }
    }

    /// Se mueve la barra de abajo. No se va a ningún sitio hasta que se suelta.
    pub(super) fn arrastrar(&mut self, s: &mut State, parte: f32, suelta: bool) {
        self.arrastre = (!suelta).then_some(parte);
        if suelta {
            self.ir_a_parte(s, parte);
        }
    }

    /// Página en la que se está y las que hay, si ya se han contado.
    pub(super) fn paginas(&self) -> Option<(u32, u32)> {
        let cuenta = self.cuenta.as_ref()?;
        let antes: u32 = cuenta.iter().take(self.sitio.capitulo as usize).sum();
        let c = self.capitulo()?;
        if !c.entero() {
            return Some((self.pagina_de(self.sitio)?.0, cuenta.iter().sum()));
        }
        let aqui = self
            .pliegos(self.sitio.capitulo, c)
            .hojas_hasta(self.primera(c));
        Some((antes + aqui as u32 + 1, cuenta.iter().sum()))
    }

    /// Letras que quedan de este capítulo del índice.
    pub(super) fn faltan_del_capitulo(&self) -> Option<usize> {
        let i = capitulo_de(&self.libro.indice, self.sitio)?;
        let aqui = self.libro.indice[i].sitio;
        let fin = self
            .libro
            .indice
            .iter()
            .map(|p| p.sitio)
            .filter(|s| *s > aqui && *s > self.sitio)
            .min();
        let hasta = fin.map_or_else(|| self.leidas().1, |s| self.letras_hasta(s));
        Some(hasta.saturating_sub(self.leidas().0))
    }

    /// Lo último que se ve ya se ha leído; lo que sigue, no.
    pub(super) fn hasta_donde_se_ha_leido(&self) -> Sitio {
        let fin_de_capitulo = Sitio {
            capitulo: self.sitio.capitulo + 1,
            ..Sitio::default()
        };
        // Sin páginas, o sin componer aún, no se sabe hasta dónde llega lo que se ve: hasta donde empieza.
        let Some(c) = self.capitulo().filter(|_| !self.seguido()) else {
            return self.sitio;
        };
        match self.a_la_vista(c).end {
            fin if fin < c.columnas() || !c.acaba() => {
                c.sitio_en(self.sitio.capitulo, c.trozo(fin).start)
            }
            _ => fin_de_capitulo,
        }
    }

    /// En qué página cae un sitio, y si es seguro: de un capítulo sin componer se calcula por lo que lleva de letras.
    fn pagina_de(&self, a: Sitio) -> Option<(u32, bool)> {
        let cuenta = self.cuenta.as_ref()?;
        let c = a.capitulo as usize;
        let antes: u32 = cuenta.iter().take(c).sum();
        if let Some(compuesto) = self.compuesto(a.capitulo).filter(|c| c.entero()) {
            let pliegos = self.pliegos(a.capitulo, compuesto);
            let hojas = pliegos.hojas_hasta(pliegos.primera(compuesto.columna(a)));
            return Some((antes + hojas as u32 + 1, true));
        }
        let (de, fin) = (*self.letras.get(c)?, *self.letras.get(c + 1)?);
        let parte = (self.letras_hasta(a) - de) as f32 / (fin - de).max(1) as f32;
        let suyas = *cuenta.get(c)?;
        let hojas = ((parte * suyas as f32) as u32).min(suyas.saturating_sub(1));
        Some((antes + hojas + 1, false))
    }

    /// Traduce lo seleccionado, encima de donde está.
    pub(super) fn traducir(&mut self, s: &mut State) {
        let Some(x) = &self.seleccion else { return };
        let mut t = Traduccion::nueva(&x.dice, x.donde, self.libro.idioma.as_deref());
        t.pedir(s);
        self.traduccion = Some(t);
    }

    /// Cambia los gustos, los recuerda y vuelve a componer.
    pub(super) fn cambiar(&mut self, s: &mut State, cambio: impl FnOnce(&mut Gusto)) {
        cambio(&mut self.gusto);
        self.gusto = self.gusto.clone().sano();
        let gusto = self.gusto.clone();
        runtime::preferir(s, |p| p.lectura = gusto);
        self.recomponer(s);
        self.pedir(s);
    }

    pub(super) fn ensenar_la_letra(&mut self) {
        self.panel = Some(Panel::Letra);
    }

    pub(super) fn cuerpo(&mut self, s: &mut State, paso: f32) {
        // Los grandes van de dos en dos.
        let paso = if self.gusto.cuerpo >= 24.0 {
            paso * 2.0
        } else {
            paso
        };
        self.cambiar(s, |g| {
            g.cuerpo = (g.cuerpo + paso).clamp(*CUERPOS.start(), *CUERPOS.end());
        });
    }

    pub(super) fn abrir(&mut self, s: &mut State, tx: &mut Tx, panel: Panel) {
        self.nota = None;
        self.acabar_nota(s);
        self.todas = Todas::default();
        self.panel = (self.panel != Some(panel)).then_some(panel);
        if self.panel.is_some() {
            self.regreso.abrir_por_dentro(tx, panel.clave());
        }
        if self.panel == Some(Panel::Letra) && tx.by_keys() {
            // Por el papel que está puesto: desde él, las flechas eligen otro.
            tx.focus_when_shown(format!("papel-{}", self.gusto.papel.nombre()), true);
        }
        if self.panel == Some(Panel::Voz) && self.voces.is_empty() {
            self.voces = self.voz.voces(self.libro.idioma.as_deref().unwrap_or("es"));
        }
        if self.panel == Some(Panel::Preguntar) {
            s.visor.escribe = TextEdit::default();
            tx.focus_when_shown("pregunta-de-libro", false);
        }
        if self.panel == Some(Panel::Buscar) {
            tx.focus_when_shown("busca-en-libro", false);
        } else {
            s.visor.busca.focused = false;
        }
    }

    /// La señal de esta página, si la tiene.
    pub(super) fn senal(&self) -> Option<usize> {
        let c = self.capitulo()?;
        let caben = self.a_la_vista(c);
        self.apuntes.senales.iter().position(|x| {
            x.sitio.capitulo == self.sitio.capitulo && caben.contains(&c.columna(x.sitio))
        })
    }

    pub(super) fn alternar_senal(&mut self, s: &mut State) {
        if let Some(i) = self.senal() {
            self.apuntes.senales.remove(i);
        } else {
            let mut fin = self.sitio;
            fin.byte = u32::MAX;
            let dice: String = entre(&self.libro, self.sitio, fin)
                .split_whitespace()
                .take(14)
                .collect::<Vec<_>>()
                .join(" ");
            let suya = Senal {
                sitio: self.sitio,
                dice,
                cuando: crate::consultor::ahora(),
                alrededor: Some(Alrededor::de(&self.libro, self.sitio, self.sitio)),
            };
            let donde = self
                .apuntes
                .senales
                .partition_point(|x| x.sitio < suya.sitio);
            self.apuntes.senales.insert(donde, suya);
        }
        self.guardar_apuntes(s);
    }

    /// Lo que dice el libro o, si no lo dice, su archivo.
    fn como_se_llama(&self) -> String {
        let suyo = self.libro.titulo.as_deref().map(str::trim);
        let tallo = self
            .nombre
            .rsplit_once('.')
            .map_or(&*self.nombre, |(t, _)| t);
        suyo.filter(|t| !t.is_empty())
            .map_or_else(|| crate::obra::titulo(tallo), str::to_owned)
    }

    fn guardar_apuntes(&self, s: &mut State) {
        let clave = match &self.tomo {
            Some(t) => enciclopedia::clave_de_articulo(&self.clave, &t.ruta),
            None => self.clave.clone(),
        };
        let suyos = Apuntes {
            titulo: Some(self.como_se_llama()),
            autor: self.libro.autores.first().cloned(),
            ruta: Some(self.ruta.clone()),
            ..self.apuntes.clone()
        };
        guardar(s, &clave, &suyos, suyos.vacio());
    }

    /// Se quita lo que se trajo de otra app.
    pub(super) fn soltar_lo_traido(&mut self, s: &mut State, ids: &HashSet<i64>) {
        if super::traidos::soltar(&mut self.apuntes, ids) {
            // La nota que se escribía iba por su puesto, y los puestos han cambiado.
            self.escribiendo = None;
            self.guardar_apuntes(s);
        }
    }

    /// Subraya lo seleccionado. Con `nota`, abre su nota para escribirla.
    pub(super) fn subrayar(&mut self, s: &mut State, tx: &mut Tx, color: Rotulador, nota: bool) {
        let Some(x) = self.seleccion.take() else {
            return;
        };
        tx.clear_text_selection();
        // La que se escribe va por su puesto, y los puestos van a cambiar.
        self.acabar_nota(s);
        let nuevo = Subrayado {
            de: x.de,
            a: x.a,
            color,
            dice: x.dice,
            nota: String::new(),
            cuando: crate::consultor::ahora(),
            alrededor: None,
            vino: None,
        };
        let i = self.apuntes.subrayar(nuevo, &self.libro);
        self.guardar_apuntes(s);
        if nota {
            self.escribir_nota(s, tx, i);
        }
    }

    pub(super) fn escribir_nota(&mut self, s: &mut State, tx: &mut Tx, cual: usize) {
        self.acabar_nota(s);
        let Some(x) = self.apuntes.subrayados.get(cual) else {
            return;
        };
        // Lo que se pregunta se escribe en el mismo sitio: acabaría en la nota.
        self.panel = self.panel.filter(|p| *p != Panel::Preguntar);
        s.visor.escribe = TextEdit::new(x.nota.as_str());
        self.escribiendo = Some(Escribiendo::Nota(cual));
        tx.focus_when_shown("nota-de-libro", false);
    }

    /// Deja escrita la nota.
    pub(super) fn acabar_nota(&mut self, s: &mut State) {
        let Some(Escribiendo::Nota(i)) = self.escribiendo.take() else {
            return;
        };
        let nota = s.visor.escribe.text.trim();
        if let Some(x) = self.apuntes.subrayados.get_mut(i)
            && x.nota != nota
        {
            x.nota = nota.to_owned();
            x.vino = None;
            self.guardar_apuntes(s);
        }
    }

    pub(super) fn pintar_de(&mut self, s: &mut State, cual: usize, color: Rotulador) {
        if let Some(x) = self.apuntes.subrayados.get_mut(cual) {
            x.color = color;
            x.vino = None;
            self.guardar_apuntes(s);
        }
    }

    pub(super) fn quitar_subrayado(&mut self, s: &mut State, cual: usize) {
        if cual < self.apuntes.subrayados.len() {
            if self.escribiendo != Some(Escribiendo::Nota(cual)) {
                self.acabar_nota(s);
            }
            self.apuntes.subrayados.remove(cual);
            self.escribiendo = None;
            self.guardar_apuntes(s);
        }
    }

    pub(super) fn quitar_suelto(&mut self, s: &mut State, cual: usize) {
        if cual < self.apuntes.sueltos.len() {
            self.apuntes.sueltos.remove(cual);
            self.guardar_apuntes(s);
        }
    }

    pub(super) fn quitar_senal(&mut self, s: &mut State, cual: usize) {
        if cual < self.apuntes.senales.len() {
            self.apuntes.senales.remove(cual);
            self.guardar_apuntes(s);
        }
    }

    /// Lo seleccionado, con su autor, su libro y su capítulo.
    pub(super) fn citar(&self, titulo: &str) -> Option<String> {
        let x = self.seleccion.as_ref()?;
        let donde = capitulo_de(&self.libro.indice, x.de)
            .map(|i| self.libro.indice[i].titulo.replace('\n', " "))
            .filter(|t| t != titulo);
        Some(cita(&x.dice, &self.libro.autores, titulo, donde.as_deref()))
    }

    /// Guarda los apuntes donde elija la persona.
    pub(super) fn exportar(&self, titulo: &str, tx: &mut Tx) {
        let texto = en_markdown(titulo, &self.libro, &self.apuntes);
        super::guardar_donde_diga(tx, tf!("Notas de {titulo}.md"), move |ruta| {
            std::fs::write(ruta, texto).map_err(|e| undaload_engines::fallos::causa(&e))
        });
    }

    /// Se ha seleccionado algo, o se ha dejado de seleccionar.
    pub(super) fn seleccionar(&mut self, cambio: &SelectionChange) {
        let Some(x) = cambio.selection() else {
            self.seleccion = None;
            self.empezo = None;
            return;
        };
        if cambio.dragging {
            self.seleccion = None;
            self.empezo.get_or_insert(self.puntero[1]);
            return;
        }
        let empezo = self.empezo.take();
        let mut extremos: Option<(Sitio, Sitio)> = None;
        for t in x.texts() {
            let Some((capitulo, bloque)) = t.key.as_deref().and_then(de_clave) else {
                continue;
            };
            let Some(Dibujo::Escrito(e)) = self
                .compuestos
                .get(&capitulo)
                .and_then(|c| c.piezas.get(bloque as usize))
                .map(|p| &p.dibujo)
            else {
                continue;
            };
            let en = |pintado: usize| Sitio {
                capitulo,
                bloque,
                byte: e.del_libro(pintado) as u32,
            };
            let (de, a) = (en(t.range().start), en(t.range().end));
            extremos = Some(match extremos {
                None => (de, a),
                Some((x, y)) => (x.min(de), y.max(a)),
            });
        }
        self.seleccion = extremos.filter(|(de, a)| de < a).map(|(de, a)| Seleccion {
            de,
            a,
            dice: entre(&self.libro, de, a),
            donde: self.puntero,
            desde: empezo.unwrap_or(self.puntero[1]),
        });
    }

    pub(super) fn mover_puntero(&mut self, donde: [f32; 2]) {
        self.puntero = donde;
    }

    /// Se ha pulsado un enlace: una nota se enseña aquí mismo; lo demás, se va.
    pub(super) fn enlace(&mut self, s: &mut State, tx: &mut Tx, cual: &str) {
        let partes: Option<Vec<usize>> = cual.split('-').skip(1).map(|p| p.parse().ok()).collect();
        // De una tabla, también la fila y la casilla.
        let suyo = match partes.as_deref() {
            Some([c, b, e]) => match self.bloque(*c, *b) {
                Some(Bloque::Parrafo(p)) => p.enlaces.get(*e),
                _ => None,
            },
            Some([c, b, fila, casilla, e]) => match self.bloque(*c, *b) {
                Some(Bloque::Tabla(f)) => f
                    .get(*fila)
                    .and_then(|f| f.get(*casilla))
                    .and_then(|c| c.enlaces.get(*e)),
                _ => None,
            },
            _ => None,
        }
        .cloned();
        let Some(enlace) = suyo else { return };
        match enlace.destino {
            Destino::Dentro(sitio) if enlace.nota && !self.libro.nota(sitio).is_empty() => {
                self.nota = Some(AlPie {
                    sitio,
                    donde: self.puntero,
                });
            }
            Destino::Dentro(sitio) => self.saltar(s, sitio),
            Destino::Fuera(web) => super::abrir_direccion(s, tx, &web),
            Destino::Articulo { ruta, ancla } => {
                self.ir_a_articulo(s, &ruta, ancla.as_deref(), None);
            }
        }
    }

    fn bloque(&self, capitulo: usize, bloque: usize) -> Option<&Bloque> {
        self.libro.capitulos.get(capitulo)?.bloques.get(bloque)
    }

    pub(super) fn rodar(&mut self, s: &mut State, ev: &WheelEvent, ahora: f64) -> bool {
        /// Lo que hay que mover los dedos de arriba abajo para pasar una página.
        const HOJA: f32 = 60.0;
        if self.seguido() {
            return false;
        }
        // La inercia de un gesto no pasa otra página.
        if ev.momentum {
            return true;
        }
        match ev.phase {
            GesturePhase::Began => {
                self.medir_hojeo(s.oceano.quieto.get());
                self.hojeo.coger();
                (self.rueda, self.ha_pasado) = (0.0, false);
            }
            GesturePhase::Ended if ev.cancelled => {
                self.hojeo.dejar();
                return true;
            }
            GesturePhase::Ended => {
                if let Some(hacia) = self.hojeo.soltar(ahora) {
                    self.pasar_a_la_vista(s, hacia > 0);
                }
                return true;
            }
            GesturePhase::Moved => {}
        }
        let de_lado = ev.dx.abs() > ev.dy.abs();
        if self.hojeo.cogida() && (de_lado || self.hojeo.lejos() != 0.0) {
            self.arrastrar_hoja(ev.dx, ahora);
            return true;
        }
        let va = if de_lado { ev.dx } else { ev.dy };
        if va == 0.0 {
            return true;
        }
        if self.rueda * va < 0.0 {
            (self.rueda, self.ha_pasado) = (0.0, false);
        }
        self.rueda += va;
        // Hasta que no se suelten los dedos o se siga bastante, no pasa otra.
        let tope = if self.ha_pasado { HOJA * 5.0 } else { HOJA };
        if self.rueda.abs() >= tope || ev.notch {
            (self.rueda, self.ha_pasado) = (0.0, true);
            let adelante = (va < 0.0) != (de_lado && self.al_reves());
            self.pasar_a_la_vista(s, adelante);
        }
        true
    }

    fn arrastrar_hoja(&mut self, dx: f32, ahora: f64) {
        // Pasada la última aún queda saber qué viene después.
        let queda = self.tomo.is_none() && self.al_final();
        let hay = [
            self.vecina(false).is_some(),
            self.vecina(true).is_some() || queda,
        ];
        self.hojeo
            .arrastrar(dx, ahora, |hacia| hay[usize::from(hacia > 0)]);
    }

    /// El ratón coge la hoja por un margen. `x` es lo que se ha movido desde la última vez.
    pub(super) fn coger_del_margen(&mut self, s: &mut State, d: &Drag, x: f32, ahora: f64) {
        /// Lo que se puede mover y seguir siendo un clic.
        const QUIETO: f32 = 4.0;
        match d.phase {
            Phase::Down => {}
            Phase::Move => {
                if !self.hojeo.cogida() && d.dx.abs() > QUIETO {
                    self.medir_hojeo(s.oceano.quieto.get());
                    self.hojeo.coger();
                }
                if self.hojeo.cogida() {
                    self.arrastrar_hoja(x, ahora);
                }
            }
            Phase::Up if !self.hojeo.cogida() => {}
            Phase::Up if d.cancelled() => self.hojeo.dejar(),
            Phase::Up => {
                if let Some(hacia) = self.hojeo.soltar_a(d.velocity()[0]) {
                    self.pasar_a_la_vista(s, hacia > 0);
                }
            }
        }
    }

    /// Qué parte de un bloque se monta en el que se desplaza. De una tabla de miles de filas, la ventana y otro tanto por
    /// cada lado: entera costaría un parpadeo en cada fotograma.
    pub(super) fn lo_que_asoma(&self, p: &Pieza) -> std::ops::Range<f32> {
        let ventana = self.hueco.map_or(0.0, |h| h[1]);
        if !matches!(p.dibujo, Dibujo::Rejilla(_)) || p.alto < ventana * 4.0 {
            return 0.0..p.alto;
        }
        self.montado.set(self.bajado);
        let arriba = self.bajado - p.y;
        arriba - ventana..arriba + ventana * 2.0
    }

    /// Se ha bajado bastante por una tabla larga: hay que montar lo que viene.
    pub(super) fn asoma_otra_parte(&self) -> bool {
        let ventana = self.hueco.map_or(0.0, |h| h[1]);
        let larga = self.capitulo().is_some_and(|c| {
            c.piezas[c.entre(&(self.bajado..self.bajado + ventana))]
                .iter()
                .any(|p| matches!(p.dibujo, Dibujo::Rejilla(_)) && p.alto >= ventana * 4.0)
        });
        larga && (self.bajado - self.montado.get()).abs() > ventana / 2.0
    }

    /// El que se desplaza va por esta altura.
    pub(super) fn deslizar(&mut self, s: &mut State, y: f32) {
        self.bajado = y;
        let Some(c) = self.capitulo() else { return };
        let a = c.sitio_en(self.sitio.capitulo, y);
        if a.bloque != self.sitio.bloque || self.asoma_otra_parte() {
            self.sitio = a;
            self.sin_guardar = Some(self.ahora);
            self.pedir_laminas(s);
        }
    }

    /// Se abre por la parte en la que sale lo que se buscaba en la Biblioteca.
    pub(super) fn empezar_buscando(&mut self, capitulo: u32) {
        self.panel = Some(Panel::Buscar);
        self.sitio = self.dentro(Sitio {
            capitulo,
            ..Sitio::default()
        });
    }

    fn buscar(&mut self, s: &mut State) {
        self.buscar_titulos(s);
        let que = self.buscado.clone();
        self.hallado = 0;
        if que.trim().is_empty() {
            self.hallazgos = Arc::default();
            self.buscando = false;
            return;
        }
        let libro = Arc::clone(&self.libro);
        if self.en_el_acto {
            self.hallazgos = Arc::new(buscar::en_libro(&libro, &que));
            return;
        }
        self.buscando = true;
        let numero = self.numero;
        avisar(s, move || {
            let hallazgos = buscar::en_libro(&libro, &que);
            Box::new(Buscado {
                numero,
                que,
                hallazgos,
            })
        });
    }

    pub(super) fn buscando(&self) -> bool {
        self.buscando
    }

    /// Va al hallazgo que está `paso` puestos más allá, dando la vuelta.
    pub(super) fn otro_hallazgo(&mut self, s: &mut State, paso: isize) {
        let n = self.hallazgos.len();
        if n > 0 {
            let i = (self.hallado as isize + paso).rem_euclid(n as isize) as usize;
            self.ir_al_hallazgo(s, i);
        }
    }

    pub(super) fn ir_al_hallazgo(&mut self, s: &mut State, cual: usize) {
        if let Some(h) = self.hallazgos.get(cual) {
            let sitio = h.sitio;
            self.hallado = cual;
            self.saltar(s, sitio);
        }
    }

    /// Ha cambiado la voz o la velocidad: lo que se estaba oyendo sigue con la nueva.
    pub(super) fn repetir_voz(&mut self, s: &mut State) {
        if let Some((sitio, r)) = self.voz.palabra() {
            let desde = Sitio {
                byte: r.start as u32,
                ..sitio
            };
            if let Err(no) = self.voz.leer(&self.libro, desde, &self.gusto) {
                s.avisar(Tono::Mal(Sujeto::del_visor(s)), no);
            }
        }
    }

    /// Lee en voz alta desde lo seleccionado o desde esta página; si ya lee, para.
    pub(super) fn alternar_voz(&mut self, s: &mut State) {
        if self.voz.leyendo() {
            self.voz.parar();
            return;
        }
        let desde = self.seleccion.take().map_or(self.sitio, |x| x.de);
        if let Err(no) = self.voz.leer(&self.libro, desde, &self.gusto) {
            s.avisar(Tono::Mal(Sujeto::del_visor(s)), no);
        }
    }
}

/// La clave de un párrafo: capítulo, bloque y columna, que un párrafo partido sale en dos.
pub(super) fn clave_de(capitulo: u32, bloque: usize, columna: usize) -> String {
    format!("t-{capitulo}-{bloque}-{columna}")
}

fn de_clave(clave: &str) -> Option<(u32, u32)> {
    let mut partes = clave.rsplit('/').next()?.strip_prefix("t-")?.split('-');
    Some((partes.next()?.parse().ok()?, partes.next()?.parse().ok()?))
}

/// Guarda unos apuntes detrás de lo que ya se esté guardando.
pub(super) fn guardar<T: Serialize + DeserializeOwned + 'static>(
    s: &mut State,
    clave: &str,
    apuntes: &T,
    vacio: bool,
) {
    let datos = if vacio {
        None
    } else {
        serde_json::to_string(apuntes).ok()
    };
    let en_privado = datos.is_some() && crate::visor::en_privado(s, clave);
    let (clave, motores) = (clave.to_owned(), s.entorno.motores());
    let cuando = crate::consultor::ahora();
    s.entorno.en_fila(move || {
        let hecho = guardar_en::<T>(motores.store(), &clave, datos.as_deref(), cuando);
        // Lo escrito a mano no se pierde, pero se queda aquí.
        let hecho = hecho.and_then(|()| match en_privado {
            true => motores.store().no_sale(De::Apuntes, &clave),
            false => Ok(()),
        });
        if let Err(e) = hecho {
            undaload_sistema::diario::anotar("visor", e);
        }
    });
}

/// Los guardados de un archivo. Si no se entienden se dice: parecería que se han perdido, y se conservan.
pub(super) fn entendidos<T: DeserializeOwned + Default>(s: &mut State, datos: &str) -> T {
    if datos.is_empty() {
        return T::default();
    }
    serde_json::from_str(datos).unwrap_or_else(|_| {
        s.avisar(Tono::Mal(Sujeto::del_visor(s)), t!("Tus notas de este archivo no se pueden leer con esta versión de Undaload. Siguen guardadas"));
        T::default()
    })
}

/// Los que escribió otra versión y aquí no se entienden no estaban a la vista: se apartan antes de poner los nuevos.
fn guardar_en<T: DeserializeOwned>(
    store: &Store,
    clave: &str,
    datos: Option<&str>,
    cuando: i64,
) -> undaload_engines::Result<()> {
    if let Some(habia) = store.apuntes(clave)?
        && serde_json::from_str::<T>(&habia).is_err()
    {
        store.guardar_apuntes(&format!("{clave}#sin-leer-{cuando}"), Some(&habia), cuando)?;
    }
    store.guardar_apuntes(clave, datos, cuando)
}

/// Con el tipo puesto: sin él, lo que hace cada una tendría que decirlo.
const fn una(
    tecla: &'static str,
    que: &'static str,
    hacer: fn(&mut Lector, &mut State, &mut Tx),
) -> Tecla<Lector> {
    teclas::tecla(tecla, que, hacer)
}

textos! { /// Las de un libro.
pub(in crate::visor) const TECLAS: Vec<Tecla<Lector>> = vec![
    una("←", t!("Pasar de página"), |v, s, _| {
        v.hacia_el_lado(s, false);
    }),
    una("→", t!("Pasar de página"), |v, s, _| {
        v.hacia_el_lado(s, true);
    }),
    una(" ", t!("Pasar de página"), |v, s, tx| v.a_saltos(s, tx, 0.9)),
    una("⇧ ", "", |v, s, tx| v.a_saltos(s, tx, -0.9)),
    // Con este fuera de su sitio no se puede cambiar por otro: lo hace el escenario al acabar.
    una("↩", "", |_, s, _| s.visor.pasa = Some(1)).si(|v, _| v.acabado),
    una("⇟", "", |v, s, tx| v.a_saltos(s, tx, 0.9)),
    una("⇞", "", |v, s, tx| v.a_saltos(s, tx, -0.9)),
    una("↓", "", |v, s, tx| v.a_saltos(s, tx, 0.14)),
    una("↑", "", |v, s, tx| v.a_saltos(s, tx, -0.14)),
    una("↖", t!("Ir al principio o al final"), |v, s, _| {
        v.al_principio(s);
    }),
    una("↘", t!("Ir al principio o al final"), |v, s, _| {
        v.saltar(
            s,
            Sitio {
                capitulo: u32::MAX,
                ..Sitio::default()
            },
        );
    }),
    una("⌘[", t!("Volver a donde estabas"), |v, s, _| v.volver(s)),
    una("T", t!("Índice"), |v, s, tx| v.abrir(s, tx, Panel::Indice)),
    una("⌘F", t!("Buscar"), |v, s, tx| {
        if v.panel == Some(Panel::Buscar) {
            tx.focus_when_shown("busca-en-libro", false);
        } else {
            v.abrir(s, tx, Panel::Buscar);
        }
    }),
    una(
        "⌘G",
        t!("Lo siguiente encontrado, o lo de antes"),
        |v, s, _| {
            v.otro_hallazgo(s, 1);
        },
    ),
    una(
        "⇧⌘G",
        t!("Lo siguiente encontrado, o lo de antes"),
        |v, s, _| {
            v.otro_hallazgo(s, -1);
        },
    ),
    una("A", t!("Letra y página"), |v, s, tx| {
        v.abrir(s, tx, Panel::Letra);
    }),
    una(
        "+",
        t!("Letra más grande, más pequeña o la de siempre"),
        |v, s, _| {
            v.cuerpo(s, 1.0);
        },
    ),
    una(
        "-",
        t!("Letra más grande, más pequeña o la de siempre"),
        |v, s, _| {
            v.cuerpo(s, -1.0);
        },
    ),
    una(
        "0",
        t!("Letra más grande, más pequeña o la de siempre"),
        |v, s, _| {
            v.cambiar(s, |g| g.cuerpo = Gusto::default().cuerpo);
        },
    ),
    una("⌘+", "", |v, s, _| v.cuerpo(s, 1.0)),
    una("⌘=", "", |v, s, _| v.cuerpo(s, 1.0)),
    una("⌘-", "", |v, s, _| v.cuerpo(s, -1.0)),
    una("V", t!("Leer en voz alta"), |v, s, _| v.alternar_voz(s)),
    una(
        "B",
        t!("Dejar una señal en la página, o quitarla"),
        |v, s, _| {
            v.alternar_senal(s);
        },
    ),
    una("H", t!("Subrayar lo seleccionado"), |v, s, tx| {
        v.subrayar(s, tx, Rotulador::default(), false);
    })
    .si(|v, _| v.seleccion.is_some()),
    una("P", t!("Preguntar por este libro"), |v, s, tx| {
        if s.entorno.modelo_propio().is_some() {
            v.abrir(s, tx, Panel::Preguntar);
        }
    }),
    una("I", t!("Sobre este libro"), |v, s, tx| {
        v.abrir(s, tx, Panel::Ficha);
    }),
]; }

impl Lector {
    /// Las flechas señalan un lado del papel: en un libro que se lee al revés, la izquierda es adelante.
    fn hacia_el_lado(&mut self, s: &mut State, derecha: bool) {
        self.pasar(s, derecha != self.al_reves());
    }

    /// Todo seguido, se desliza esas pantallas; por páginas, pasa una.
    fn a_saltos(&mut self, s: &mut State, tx: &mut Tx, pantallas: f32) {
        if self.seguido() {
            self.desplazar(tx, pantallas);
        } else {
            self.pasar(s, pantallas > 0.0);
        }
    }

    /// Al principio del libro; desde allí, a lo que lleva delante.
    pub(super) fn al_principio(&mut self, s: &mut State) {
        let comienzo = self.libro.comienzo;
        let a = if self.sitio == comienzo {
            Sitio::default()
        } else {
            comienzo
        };
        self.saltar(s, a);
    }
}

impl Contesta for Lector {
    fn preguntas(&mut self) -> &mut Preguntas {
        &mut self.preguntas
    }

    fn las_preguntas(&self) -> &Preguntas {
        &self.preguntas
    }

    fn material(&mut self, _: &mut State) -> Option<Material> {
        let libro = Arc::clone(&self.libro);
        Some(Material {
            libro: Box::new(move || libro),
            hasta: Some(self.hasta_donde_se_ha_leido()),
        })
    }

    fn archivo(&self) -> &std::path::Path {
        &self.ruta
    }

    fn se_lee_poco_a_poco(&self) -> bool {
        true
    }

    fn hay_algo_leido(&self) -> bool {
        self.hasta_donde_se_ha_leido() > self.libro.comienzo
    }

    fn cuanto_falta(&self) -> Option<String> {
        None
    }

    fn donde_esta(&self, a: Sitio) -> String {
        let pagina = match self.pagina_de(a) {
            Some((n, true)) => tf!("Página {}", n),
            Some((n, false)) => tf!("Hacia la página {n}"),
            None => format!("{} %", self.letras_hasta(a) * 100 / self.leidas().1),
        };
        match capitulo_de(&self.libro.indice, a) {
            Some(i) => {
                let suyo = self.libro.indice[i].titulo.replace('\n', " ");
                format!("{pagina} · {suyo}")
            }
            None => pagina,
        }
    }

    fn ir_a_la_cita(&mut self, s: &mut State, a: Sitio) {
        self.saltar(s, a);
    }

    fn cerrar_panel(&mut self) {
        self.panel = None;
    }
}

impl todas::ConTodas for Lector {
    fn todas(&mut self) -> &mut Todas {
        &mut self.todas
    }

    fn clave(&self) -> &str {
        &self.clave
    }

    fn ir_a_la_nota(&mut self, s: &mut State, articulo: Option<&str>, donde: Donde) {
        let otro = articulo.filter(|a| self.tomo.as_ref().is_some_and(|t| t.ruta != *a));
        if let Some(ruta) = otro {
            let Donde::Libro(sitio) = donde else { return };
            self.ir_a_articulo(s, ruta, None, Some(sitio));
            return;
        }
        let sitio = match donde {
            Donde::Libro(sitio) => Some(sitio),
            // Al abrirlo se ha puesto en su sitio; si su texto no está, se queda donde estaba.
            Donde::Traida(id) => {
                let mut suyos = self.apuntes.subrayados.iter();
                suyos.find(|x| x.vino == Some(id)).map(|x| x.de)
            }
            Donde::Pagina(_) => None,
        };
        if let Some(sitio) = sitio {
            self.saltar(s, sitio);
        }
    }
}

impl traducir::Traduce for Lector {
    fn traduccion(&mut self) -> &mut Option<Traduccion> {
        &mut self.traduccion
    }
}

impl crate::visor::Visor for Lector {
    fn se_lleva(&self) -> bool {
        true
    }

    fn ofrece(&self, s: &State, _: &Pase) -> Vec<crate::menus::Linea> {
        self.lineas(s)
    }

    fn hacer(&mut self, s: &mut State, _: &mut Pase, orden: &str, tx: &mut Tx) {
        self.del_menu(s, orden, tx);
    }

    fn pintar(&self, s: &State, l: &crate::vista::Lienzo, pase: &Pase) -> crate::visor::Partes {
        self.ver(s, l, pase)
    }

    fn papel(&self, _: &State) -> Option<rune::Color> {
        // Al acabar se está otra vez en la app, con su luz.
        self.gusto.hoja().filter(|_| !self.acabado).map(|h| h.fondo)
    }

    fn agua(&self, _: &State) -> bool {
        self.acabado
    }

    fn tecla(&mut self, s: &mut State, _: &mut Pase, ev: &KeyEvent, tx: &mut Tx) -> bool {
        teclas::hacer(&TECLAS[..], self, s, ev, tx)
    }

    fn orden(&mut self, s: &mut State, _: &mut Pase, ev: &KeyEvent, tx: &mut Tx) -> bool {
        teclas::hacer(&TECLAS[..], self, s, ev, tx)
    }

    fn a_salvo(&mut self, s: &mut State) -> bool {
        let habia = self.escribiendo.is_some();
        self.acabar_nota(s);
        habia
    }

    fn escapar(&mut self) -> bool {
        if self.traduccion.take().is_some()
            || self.nota.take().is_some()
            || self.seleccion.take().is_some()
        {
            return true;
        }
        self.panel.take().is_some() || std::mem::take(&mut self.acabado)
    }

    fn latir(&mut self, s: &mut State, _: &mut Pase, ahora: f64, tx: &mut Tx) -> bool {
        self.ahora = ahora;
        self.desde.get_or_insert(ahora);
        self.se_oye = tx.system_screen_reader();
        // La única que no trae macOS se da de alta la primera vez que se elige, y se compone otra vez con ella.
        if self.gusto.letra == Letra::Dislexia && !std::mem::replace(&mut s.visor.con_letra, true) {
            for cara in DISLEXIA {
                tx.add_static_font(cara);
            }
            // Mide lo mismo, pero lo que hay se midió con otra.
            self.forma = None;
            self.recomponer(s);
        }
        // Quien se va con el tabulador a un botón se queda en él.
        let en_un_boton = tx.focus_visible() && tx.focused().is_some_and(|foco| foco != "visor");
        self.por_oir &= !en_un_boton && self.panel.is_none();
        self.medir_hojeo(s.oceano.quieto.get());
        if self.hojeo.latir(ahora) {
            tx.wake_after(std::time::Duration::ZERO);
        }
        let mut cambio = self.hojeo.cambia();
        cambio |= self.preguntas.latir(ahora, tx);
        cambio |= self.latir_medio(s, tx);
        if self.por_llevar
            && self.seguido()
            && let Some(c) = self.capitulo()
        {
            tx.scroll_to_instant(CLAVE_SEGUIDO, 0.0, c.altura(self.sitio));
            self.por_llevar = false;
            self.recolocar = None;
        }
        if let Some(y) = self.recolocar.take() {
            tx.scroll_to_instant(CLAVE_SEGUIDO, 0.0, y);
        }
        // Se busca cuando se deja de escribir.
        if self.panel == Some(Panel::Buscar) && s.visor.busca.text != self.buscado {
            if self.escrito.0 != s.visor.busca.text {
                self.escrito = (s.visor.busca.text.clone(), ahora);
            }
            let falta = PAUSA - (ahora - self.escrito.1);
            if falta <= 0.0 || self.en_el_acto {
                self.buscado.clone_from(&self.escrito.0);
                self.buscar(s);
                cambio = true;
            } else {
                tx.wake_after(std::time::Duration::from_secs_f64(falta + 0.01));
            }
        }
        // Lo que se está oyendo se sigue con los ojos.
        if let Some(sitio) = self.voz.seguir(&self.libro, &self.gusto) {
            cambio = true;
            let fuera = self.capitulo().is_none_or(|c| {
                sitio.capitulo != self.sitio.capitulo
                    || !self.a_la_vista(c).contains(&c.columna(sitio))
            });
            if fuera {
                let sigue = self.vecina(true).is_some_and(|(c, columna)| {
                    let suyo = &self.compuestos[&c];
                    c == sitio.capitulo
                        && self
                            .de_la_hoja(c, suyo, columna)
                            .contains(&suyo.columna(sitio))
                });
                if !sigue || !self.pasar_a_la_vista(s, true) {
                    self.ir(s, sitio);
                }
            }
        }
        if let Some(no) = self.voz.tomar_fallo() {
            s.avisar(Tono::Mal(Sujeto::del_visor(s)), no);
            cambio = true;
        }
        if self.voz.leyendo() {
            crate::reloj::Reloj::Voz.en(tx, std::time::Duration::from_millis(60));
        }
        // Por si la app se cae: lo que se lleva leído se guarda al parar en una página.
        if let Some(desde) = self.sin_guardar {
            let falta = 2.0 - (ahora - desde);
            if falta <= 0.0 {
                self.sin_guardar = None;
                self.guardar_sitio(s);
            } else {
                tx.wake_after(std::time::Duration::from_secs_f64(falta + 0.05));
            }
        }
        cambio
    }

    fn recibir(&mut self, s: &mut State, pase: &mut Pase, noticia: Noticia) {
        let vigente = self.vigente.load(Ordering::Relaxed);
        let noticia = match noticia.downcast::<Llegado>() {
            Ok(a) => return self.llega_articulo(s, pase, *a),
            Err(n) => n,
        };
        let Some(noticia) = self.llega_medio(s, noticia) else {
            return;
        };
        let noticia = match noticia.downcast::<traducir::Llega>() {
            Ok(t) => {
                if let Some(suya) = &mut self.traduccion {
                    suya.recibir(*t);
                }
                return;
            }
            Err(n) => n,
        };
        let noticia = match noticia.downcast::<todas::Llega>() {
            Ok(t) => return self.todas.recibir(*t),
            Err(n) => n,
        };
        let noticia = match noticia.downcast::<preguntar::Llega>() {
            Ok(p) => return self.preguntas.recibir(*p),
            Err(n) => n,
        };
        let noticia = match noticia.downcast::<Titulados>() {
            Ok(hay) => return self.llegan_titulos(*hay),
            Err(n) => n,
        };
        let noticia = match noticia.downcast::<Hecho>() {
            Ok(h) => {
                if h.vigente == vigente {
                    self.llega_compuesto(s, h.capitulo, h.compuesto);
                }
                return;
            }
            Err(n) => n,
        };
        let noticia = match noticia.downcast::<Contado>() {
            Ok(c) => {
                if c.vigente == vigente {
                    self.cuenta = Some(c.hojas);
                }
                return;
            }
            Err(n) => n,
        };
        let noticia = match noticia.downcast::<Revelada>() {
            Ok(r) => {
                if r.numero == self.numero {
                    let suya = r.cuadro.map_or(Lamina::No, Lamina::Vista);
                    self.laminas.insert((r.recurso, r.ancho), suya);
                }
                return;
            }
            Err(n) => n,
        };
        if let Ok(b) = noticia.downcast::<Buscado>()
            && b.que == self.buscado
            && b.numero == self.numero
        {
            self.buscando = false;
            // El primero que hay desde donde se está.
            self.hallado = b
                .hallazgos
                .iter()
                .position(|h| h.sitio >= self.sitio)
                .unwrap_or(0);
            self.hallazgos = Arc::new(b.hallazgos);
        }
    }

    fn marca(&self) -> Option<Marca> {
        Some(self.marca_de_ahora())
    }
}

impl Lector {
    fn marca_de_ahora(&self) -> Marca {
        const PARTES: u32 = 1000;
        if let Some(t) = &self.tomo {
            // Una enciclopedia no se acaba: está empezada, y nada más.
            return Marca {
                parte: 1,
                de: PARTES,
                donde: enciclopedia::escribir_donde(self.sitio, &t.ruta),
            };
        }
        let parte = (self.avance() * PARTES as f32).floor() as u32;
        Marca {
            parte: parte.min(PARTES - 1),
            de: PARTES,
            donde: escribir_sitio(self.sitio),
        }
    }

    fn guardar_sitio(&self, s: &mut State) {
        super::apuntar_sitio(s, &self.clave, Some(self.marca_de_ahora()));
    }

    fn desplazar(&self, tx: &mut Tx, pantallas: f32) {
        let alto = self.hueco.map_or(600.0, |h| h[1]);
        tx.read_scroll_offset(CLAVE_SEGUIDO, move |s: &mut State, pos, tx: &mut Tx| {
            let Some(pos) = pos else { return };
            let (y, fin) = (pos.offset[1], pos.max[1]);
            // Al llegar al final, lo que sigue es el capítulo siguiente.
            if (pantallas > 0.0 && y >= fin - 1.0) || (pantallas < 0.0 && y <= 1.0) {
                crate::visor::sin_despertar::<Self>(s, tx, |l, s, _, tx| {
                    l.otro_capitulo(s, pantallas > 0.0);
                    tx.request_poll();
                });
            } else {
                tx.scroll_to(CLAVE_SEGUIDO, 0.0, (y + alto * pantallas).clamp(0.0, fin));
            }
        });
    }

    pub(super) fn otro_capitulo(&mut self, s: &mut State, adelante: bool) -> bool {
        let este = self.sitio.capitulo;
        let otro = if adelante {
            (este as usize + 1 < self.libro.capitulos.len()).then_some(este + 1)
        } else {
            este.checked_sub(1)
        };
        let Some(capitulo) = otro else { return false };
        self.ir(
            s,
            Sitio {
                capitulo,
                ..Sitio::default()
            },
        )
    }
}

/// La clave de lo que se desplaza cuando no hay páginas.
pub(super) const CLAVE_SEGUIDO: &str = "libro-seguido";

impl Lector {
    /// Lo pone como lo quiere una escena.
    pub(super) fn de_muestra(
        &mut self,
        s: &mut State,
        que: super::muestras::Libro,
        sitio: Sitio,
        lamina: Cuadro,
    ) {
        use super::muestras::Libro as Que;
        self.en_el_acto = true;
        self.sitio = self.dentro(sitio);
        self.laminas.insert((0, 1), Lamina::Vista(lamina));
        self.puntero = [420.0, 330.0];
        match que {
            Que::Fin => self.acabado = true,
            Que::Medio => self.medio = Some(medio::EnMarcha::de_muestra(1)),
            Que::Letra | Que::Mio => self.panel = Some(Panel::Letra),
            Que::Indice => self.panel = Some(Panel::Indice),
            Que::Apuntes | Que::OtraEdicion => self.panel = Some(Panel::Apuntes),
            Que::Ficha => self.panel = Some(Panel::Ficha),
            Que::Buscar => {
                self.panel = Some(Panel::Buscar);
                s.visor.busca = TextEdit::new("gigantes");
                self.buscado = "gigantes".to_owned();
                self.hallazgos = Arc::new(buscar::en_libro(&self.libro, "gigantes"));
                self.hallado = self
                    .hallazgos
                    .iter()
                    .position(|h| h.sitio >= self.sitio)
                    .unwrap_or(0);
            }
            Que::Nota => {
                self.nota = Some(AlPie {
                    sitio: Sitio {
                        capitulo: 9,
                        bloque: 1,
                        byte: 0,
                    },
                    donde: self.puntero,
                });
            }
            Que::Escribir => {
                self.escribiendo = Some(Escribiendo::Nota(1));
                s.visor.escribe = TextEdit::new(self.apuntes.subrayados[1].nota.as_str());
            }
            Que::Seleccion => {
                let de = Sitio {
                    byte: 0,
                    bloque: 4,
                    ..self.sitio
                };
                let a = Sitio { byte: 20, ..de };
                self.seleccion = Some(Seleccion {
                    de,
                    a,
                    dice: entre(&self.libro, de, a),
                    donde: self.puntero,
                    desde: self.puntero[1],
                });
            }
            Que::Dislexia => {
                self.gusto.letra = Letra::Dislexia;
                self.gusto.espacio = 1;
                self.panel = Some(Panel::Letra);
            }
            Que::Separadas => self.gusto.espacio = 2,
            Que::Todas => {
                self.panel = Some(Panel::Apuntes);
                self.todas = todas::de_muestra();
            }
            Que::Preguntar => {
                self.panel = Some(Panel::Preguntar);
                let dicho = "Porque los toma por gigantes: lleva días leyendo libros de caballerías y ve en la llanura lo \
                             que espera encontrar. Sancho le avisa de que son molinos [1], y él no le hace caso [2].";
                let citas = [
                    "gigantes, sino molinos de viento",
                    "no estás cursado en esto",
                ];
                let citas = citas.into_iter().filter_map(|que| {
                    let hay = buscar::en_libro(&self.libro, que).into_iter().next()?;
                    Some(Cita {
                        sitio: hay.sitio,
                        mide: hay.mide,
                        frase: hay.frase,
                    })
                });
                self.preguntas = Preguntas::de_muestra(
                    "¿Por qué ataca los molinos?",
                    Ok(Respuesta {
                        dicho: dicho.to_owned(),
                        cubre: Cubre::LosQueTocan,
                        citas: citas.collect(),
                    }),
                );
            }
            Que::SinCargar => {
                self.panel = Some(Panel::Preguntar);
                self.preguntas = Preguntas::a_la_espera(
                    "¿Por qué ataca los molinos?",
                    preguntar::Fase::Despertando,
                );
            }
            Que::Traducir | Que::FaltaTraducir => {
                let mut t = Traduccion::nueva("", self.puntero, Some("es"));
                t.sale = Some(if que == Que::Traducir {
                    Ok(undaload_engines::lengua::Traducido {
                        de: "es".into(),
                        texto: "Just then they came upon thirty or forty windmills in that field."
                            .into(),
                    })
                } else {
                    Err(undaload_engines::lengua::NoTraduce::Falta("es".into()))
                });
                s.preferencias.traducir_a = "en".to_owned();
                self.traduccion = Some(t);
            }
            Que::Curva => {
                self.gusto.pasar = Pasar::Curva;
                self.hojeo.a_medias(-0.36);
            }
            Que::Desliza => {
                self.gusto.pasar = Pasar::Desliza;
                self.hojeo.a_medias(-0.36);
            }
            Que::Pagina | Que::Seguido | Que::Lamina | Que::Vertical => {}
        }
    }
}

#[cfg(test)]
mod pruebas;
