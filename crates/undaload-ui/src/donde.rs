//! Por dónde se iba: a qué altura se dejó cada lista, de qué sitio se viene y cómo se vuelve.
//!
//! Se mira en cada vista y no al cambiar de sección, porque hay muchas maneras de llegar a una. Lo que se
//! recuerda dura lo que la app abierta.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::hash::{Hash as _, Hasher as _};
use std::rc::Rc;

use rune::Tx;

use crate::biblioteca::{self, Sitio, lectura::Grupo};
use crate::musica::listas;
use crate::runtime;
use crate::state::{Busqueda, Pantalla, State};
use undaload_sources::{Category, SourceKind};

/// Sitios de los que se recuerda la altura.
const SITIOS: usize = 48;
/// Pasos que se pueden desandar.
const PASOS: usize = 50;
/// Por debajo de esto, una lista está arriba.
const ARRIBA: f32 = 1.0;

/// Lo que ocupa el panel cuando es una ficha.
pub(crate) const FICHA: &str = "ficha";

/// Un sitio al que se puede volver.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Parada {
    Seccion(Pantalla),
    /// La lista de las conversaciones guardadas.
    Conversaciones,
    /// Un apartado de la Biblioteca, lo que se tiene abierto en él y, si es la música, qué se ve de ella.
    Biblioteca(Sitio, Option<Grupo>, Option<DeMusica>),
    /// La portada de Buscar, o el escaparate de esa categoría.
    Portada(Option<Category>),
    /// Lo encontrado en una búsqueda, por su número.
    Busqueda(u64),
}

/// Lo que se ve de la música: ocupa el panel entero, como un apartado más.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeMusica {
    pestana: listas::Pestana,
    /// El disco, el artista o la lista en la que se ha entrado.
    abierta: Option<listas::Abierta>,
    podcast: Option<String>,
}

impl DeMusica {
    fn de(s: &State) -> Option<Self> {
        crate::musica::en_su_seccion(s).then(|| Self {
            pestana: s.musica.vista.pestana,
            abierta: s.musica.vista.abierta.clone(),
            podcast: s.musica.podcast.abierto.clone(),
        })
    }

    fn poner(self, s: &mut State) {
        listas::mirar(s, self.pestana);
        if let Some(abierta) = self.abierta {
            listas::abrir(s, abierta);
        }
        s.musica.podcast.abierto = self.podcast;
    }

    /// ¿Sigue estando? Una lista se borra y un pódcast se deja de seguir.
    fn sigue(&self, s: &State) -> bool {
        let lista = match &self.abierta {
            Some(listas::Abierta::Lista(id)) => s.musica.listas.iter().any(|l| l.id == *id),
            _ => true,
        };
        let seguidos = &s.musica.podcast.seguidos;
        let podcast = self.podcast.as_ref();
        lista && podcast.is_none_or(|url| seguidos.iter().any(|x| x.url == *url))
    }
}

/// Lo que tiene su propia altura recordada en [`nombre_de`] y ocupa el panel es un sitio, y tiene que estar aquí: si no,
/// al volver atrás se lo salta.
impl Parada {
    fn de(s: &State) -> Self {
        match (s.pantalla, &s.busqueda) {
            (Pantalla::Buscar, Some(b)) => Self::Busqueda(b.id),
            (Pantalla::Buscar, None) => Self::Portada(s.categoria),
            (Pantalla::Biblioteca, _) => Self::Biblioteca(
                s.biblioteca.sitio.clone(),
                s.biblioteca.dentro.clone(),
                DeMusica::de(s),
            ),
            (Pantalla::Asistente, _) if s.conversaciones.a_la_vista => Self::Conversaciones,
            (otra, _) => Self::Seccion(otra),
        }
    }
}

/// La búsqueda que se dejó al volver a la portada, como estaba.
struct Guardada {
    busqueda: Busqueda,
    escrito: String,
    categoria: Option<Category>,
    resultados: Vec<crate::state::Resultado>,
    entera: Option<std::sync::Arc<crate::entera::ObraEntera>>,
    abiertas: std::collections::HashSet<String>,
    plataformas: Option<bool>,
    fuentes: std::collections::HashSet<SourceKind>,
    /// Ha llegado después cuánto se parece cada resultado a lo buscado.
    por_ordenar: bool,
    /// La ficha desde la que se ha ido a otra parte, y si ocupaba el panel.
    ficha: Option<(crate::state::Resultado, Option<bool>)>,
}

/// Cuánto se ha bajado cada lista de un sitio, por su clave.
type Alturas = BTreeMap<String, f32>;

/// Lo que se recuerda.
#[derive(Default)]
pub struct Donde {
    /// La altura de cada lista de cada sitio; el último, el más reciente.
    alturas: RefCell<VecDeque<(Rc<str>, Alturas)>>,
    /// El sitio que se ve, y la descarga cuya ficha estaba abierta.
    ahora: RefCell<(Rc<str>, Option<String>)>,
    /// Qué ocupaba el panel en la última vista.
    que: Cell<&'static str>,
    parada: RefCell<Option<Parada>>,
    /// Las listas que hay que llevar a su altura en cuanto estén puestas.
    por_poner: RefCell<Vec<(String, f32)>>,
    /// Una descarga que se ha venido a ver.
    por_ensenar: RefCell<Option<String>>,
    /// Una fila a la que se lleva en cuanto se vea su sección, y lo que toma el teclado en ella.
    por_senalar: RefCell<Option<(String, String)>>,
    /// Lo que ya se vio entrando en Descargas la última vez que se estuvo.
    entraban: RefCell<HashSet<String>>,
    /// Ya se ha dicho a qué altura hay que llegar: lo recordado no manda.
    dicho: Cell<bool>,
    atras: RefCell<Vec<Parada>>,
    adelante: RefCell<Vec<Parada>>,
    /// Este cambio es por desandar: no se apunta.
    desandando: Cell<bool>,
    guardada: RefCell<Option<Box<Guardada>>>,
}

impl std::fmt::Debug for Donde {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Donde").finish_non_exhaustive()
    }
}

impl Donde {
    /// El sitio que se ve, para quien pinta sus listas.
    pub fn lugar(&self) -> Rc<str> {
        self.ahora.borrow().0.clone()
    }

    /// Apunta por dónde va una lista.
    pub fn apuntar(&self, lugar: &Rc<str>, clave: &str, altura: f32) {
        let mut alturas = self.alturas.borrow_mut();
        let Some((_, listas)) = alturas.iter_mut().rev().find(|(l, _)| l == lugar) else {
            return;
        };
        match listas.get_mut(clave) {
            Some(suya) => *suya = altura,
            None => {
                listas.insert(clave.to_owned(), altura);
            }
        }
    }

    /// Lo que se va a enseñar tiene ya su altura: la de un ajuste al que se lleva, por ejemplo.
    pub fn ya_dicho(&self) {
        self.dicho.set(true);
        self.por_poner.borrow_mut().clear();
    }

    /// Olvida lo que se podría desandar y la búsqueda guardada.
    pub fn olvidar(&self) {
        self.guardada.borrow_mut().take();
        self.atras.borrow_mut().clear();
        self.adelante.borrow_mut().clear();
    }

    /// Lleva a una fila de la sección a la que se va, o de la que se ve.
    pub(crate) fn ensenar(&self, fila: String, foco: impl Into<String>) {
        *self.por_senalar.borrow_mut() = Some((fila, foco.into()));
    }

    /// ¿Se estaba en Descargas justo antes?
    pub(crate) fn viene_de_descargas(&self) -> bool {
        let atras = self.atras.borrow();
        atras.last() == Some(&Parada::Seccion(Pantalla::Descargas))
    }

    /// ¿Ocupa la ficha el panel, sin nada a su lado?
    pub(crate) fn con_la_ficha_sola(&self) -> bool {
        self.que.get() == FICHA
    }

    /// Las listas de donde se está que no están arriba.
    fn bajadas(&self) -> Vec<String> {
        let lugar = self.lugar();
        let alturas = self.alturas.borrow();
        let suyas = alturas.iter().rev().find(|(l, _)| *l == lugar);
        suyas
            .into_iter()
            .flat_map(|(_, listas)| listas)
            .filter(|(_, y)| **y > ARRIBA)
            .map(|(clave, _)| clave.clone())
            .collect()
    }

    /// Por dónde iba esa lista la última vez que se estuvo en ese sitio.
    pub(crate) fn altura(&self, lugar: &str, clave: &str) -> Option<f32> {
        let alturas = self.alturas.borrow();
        let (_, listas) = alturas.iter().rev().find(|(l, _)| &**l == lugar)?;
        listas.get(clave).copied()
    }

    /// ¿Se va a bajar hasta algo en concreto?
    pub(crate) fn va_a_ensenar(&self) -> bool {
        self.por_senalar.borrow().is_some()
    }

    fn listas_de(&self, lugar: &str) -> Alturas {
        let alturas = self.alturas.borrow();
        let suyas = alturas.iter().rev().find(|(l, _)| &**l == lugar);
        suyas.map(|(_, l)| l.clone()).unwrap_or_default()
    }
}

/// Lo que distingue un sitio de otro. `que` es lo que ocupa el panel: la lista o, en estrecho, una ficha.
fn nombre_de(s: &State, que: &str) -> String {
    let id = s.pantalla.id();
    match s.pantalla {
        Pantalla::Buscar => match &s.busqueda {
            // Filtrada, la lista es otra: al quitar el filtro, por donde se iba.
            Some(b) if b.criba.puesta() => {
                let mut suma = std::hash::DefaultHasher::new();
                b.criba.hash(&mut suma);
                format!("{id}/{}/{:x}/{que}", b.id, suma.finish())
            }
            Some(b) => format!("{id}/{}/{que}", b.id),
            None => format!("{id}/{:?}/{que}", s.categoria),
        },
        Pantalla::Biblioteca => {
            let (b, m) = (&s.biblioteca, &s.musica.vista);
            let dentro = b.dentro.as_ref().map_or("", |g| g.clave.as_str());
            format!(
                "{id}/{:?}/{dentro}/{:?}/{:?}/{:?}/{que}",
                b.sitio, s.preferencias.biblioteca.vista, m.pestana, m.abierta
            )
        }
        _ => format!("{id}/{que}"),
    }
}

/// Mira qué se va a enseñar. Dice si hay que llevar alguna lista a su altura en la próxima vuelta.
pub(crate) fn mirar(s: &State, que: &'static str) -> bool {
    let d = &*s.donde;
    d.que.set(que);
    apuntar_parada(s);
    let nombre = nombre_de(s, que);
    let (antes, ficha_antes) = d.ahora.borrow().clone();
    // Hasta que se calcula qué hay en un apartado se sigue viendo el de antes, con su altura.
    let b = &s.biblioteca;
    let a_medias = s.pantalla == Pantalla::Biblioteca && (b.sucia || b.calculando());
    if a_medias && seccion_de(&antes) == s.pantalla.id() {
        return false;
    }
    // Con miles de resultados se ordenan aparte: hasta que llegan se sigue viendo lo de antes.
    let suya = s
        .busqueda
        .as_ref()
        .map(|b| format!("{}/{}/", s.pantalla.id(), b.id));
    if s.ordenando && *antes != *nombre && suya.is_some_and(|suya| antes.starts_with(&suya)) {
        return false;
    }
    // Lo que ya se vio entrar no es nuevo, aunque lleve días: un magnet que nadie comparte, o uno que ha fallado.
    let hay_nuevo = s.pantalla == Pantalla::Descargas && entra_algo_nuevo(s);
    if *antes == *nombre {
        if s.pantalla == Pantalla::Descargas {
            d.ahora.borrow_mut().1.clone_from(&s.descarga_abierta);
        }
        d.dicho.set(false);
        return false;
    }
    let ahora: Rc<str> = nombre.into();
    let ficha = match s.pantalla {
        Pantalla::Descargas => s.descarga_abierta.clone(),
        _ => ficha_antes.clone(),
    };
    *d.ahora.borrow_mut() = (ahora.clone(), ficha.clone());
    let suyas = d.listas_de(&ahora);
    {
        let mut alturas = d.alturas.borrow_mut();
        alturas.retain(|(l, _)| *l != ahora);
        if alturas.len() >= SITIOS {
            alturas.pop_front();
        }
        alturas.push_back((ahora.clone(), suyas.clone()));
    }
    d.por_poner.borrow_mut().clear();
    d.por_ensenar.borrow_mut().take();
    // La primera vista no viene de ningún sitio.
    if d.dicho.take() || antes.is_empty() {
        return false;
    }
    // Lo recién añadido va arriba, y es lo que se viene a ver.
    let mut poner = if hay_nuevo {
        Alturas::new()
    } else {
        suyas.into_iter().filter(|(_, y)| *y > ARRIBA).collect()
    };
    // Dentro de una sección la lista es la misma pieza: la de un sitio nuevo empieza arriba.
    if seccion_de(&antes) == seccion_de(&ahora) {
        for (clave, y) in d.listas_de(&antes) {
            if y > ARRIBA {
                poner.entry(clave).or_insert(0.0);
            }
        }
    }
    if s.pantalla == Pantalla::Descargas && !hay_nuevo && ficha != ficha_antes {
        d.por_ensenar.borrow_mut().clone_from(&ficha);
    }
    d.por_poner.borrow_mut().extend(poner);
    !d.por_poner.borrow().is_empty()
        || d.por_ensenar.borrow().is_some()
        || d.por_senalar.borrow().is_some()
}

/// ¿Está entrando algo que no estaba la última vez que se vio Descargas? Desde ahora, consta.
fn entra_algo_nuevo(s: &State) -> bool {
    let ahora: HashSet<&String> = s.altas.keys().chain(&s.recien_pedidas).collect();
    let mut antes = s.donde.entraban.borrow_mut();
    let nuevo = ahora.iter().any(|id| !antes.contains(*id));
    if nuevo || ahora.len() != antes.len() {
        *antes = ahora.into_iter().cloned().collect();
    }
    nuevo
}

fn seccion_de(lugar: &str) -> &str {
    lugar.split('/').next().unwrap_or_default()
}

/// Lleva cada lista a su altura. Va en cuanto la pantalla está puesta.
pub(crate) fn latir(s: &State, tx: &mut Tx) -> bool {
    // En la misma sección la lista ya está puesta: su altura cambia a la vez que lo que lleva.
    if seccion_de(&s.donde.lugar()) == s.pantalla.id() {
        mirar(s, s.donde.que.get());
    }
    let poner = std::mem::take(&mut *s.donde.por_poner.borrow_mut());
    let ensenar = s.donde.por_ensenar.borrow_mut().take();
    let aqui = seccion_de(&s.donde.lugar()) == s.pantalla.id();
    let senalar = aqui
        .then(|| s.donde.por_senalar.borrow_mut().take())
        .flatten();
    let hay = !poner.is_empty() || ensenar.is_some() || senalar.is_some();
    for (clave, y) in poner {
        tx.scroll_to_instant(clave, 0.0, y);
    }
    if let Some(fila) = ensenar.and_then(|id| crate::vista::descargas::clave_de_fila(s, &id)) {
        tx.scroll_into_view(fila);
    }
    if let Some((fila, foco)) = senalar {
        tx.scroll_into_view(fila.clone());
        tx.focus_when_shown_in(fila, foco, true);
    }
    hay
}

/// Apunta de dónde se viene.
fn apuntar_parada(s: &State) {
    let d = &*s.donde;
    let ahora = Parada::de(s);
    let antes = d.parada.replace(Some(ahora.clone()));
    let Some(antes) = antes.filter(|a| *a != ahora) else {
        return;
    };
    if d.desandando.take() {
        return;
    }
    // Una búsqueda detrás de otra no se puede desandar: la de antes ya no está.
    d.adelante.borrow_mut().clear();
    let mut atras = d.atras.borrow_mut();
    if atras.last() != Some(&antes) {
        atras.push(antes);
    }
    if atras.len() > PASOS {
        atras.remove(0);
    }
}

/// ¿Se puede volver a ella?
fn sigue(s: &State, p: &Parada) -> bool {
    match p {
        Parada::Busqueda(id) => {
            s.busqueda.as_ref().is_some_and(|b| b.id == *id)
                || s.donde
                    .guardada
                    .borrow()
                    .as_ref()
                    .is_some_and(|g| g.busqueda.id == *id)
        }
        Parada::Biblioteca(Sitio::Coleccion(id), ..) => {
            s.biblioteca.colecciones.iter().any(|c| c.id == *id)
        }
        Parada::Biblioteca(_, _, Some(musica)) => musica.sigue(s),
        Parada::Portada(Some(Category::Adult)) => !crate::candado::tapado(s),
        _ => true,
    }
}

/// Vuelve a donde se estaba. En un libro o un PDF, a la página de la que se ha saltado. Dice si había dónde.
pub fn pedir_atras(s: &mut State, tx: &mut Tx) -> bool {
    if crate::vista::tapada(s) {
        return crate::visor::volver_dentro(s, tx);
    }
    if s.dialogo.is_some() {
        return false;
    }
    // Una ficha que ocupa el panel es un sitio más: se vuelve a su lista.
    if s.donde.con_la_ficha_sola() {
        if s.ficha().is_some() {
            crate::vista::volver_de_la_ficha(s, tx, true);
            return true;
        }
        if cerrar_la_de_aqui(s) {
            return true;
        }
    }
    desandar(s, true)
}

/// Se cierra una ficha que se abrió desde otra sección: se vuelve a ella.
pub(crate) fn volver_de_la_ficha(s: &mut State) {
    let de_otra = s
        .donde
        .atras
        .borrow()
        .last()
        .is_some_and(|p| !matches!(p, Parada::Portada(_) | Parada::Busqueda(_)));
    if de_otra {
        desandar(s, true);
    }
}

/// Deshace lo desandado.
pub fn pedir_adelante(s: &mut State, _: &mut Tx) -> bool {
    !crate::vista::tapada(s) && s.dialogo.is_none() && desandar(s, false)
}

fn desandar(s: &mut State, hacia_atras: bool) -> bool {
    let d = Rc::clone(&s.donde);
    let (de, a) = if hacia_atras {
        (&d.atras, &d.adelante)
    } else {
        (&d.adelante, &d.atras)
    };
    let aqui = Parada::de(s);
    let ir = loop {
        let Some(p) = de.borrow_mut().pop() else {
            return false;
        };
        if p != aqui && sigue(s, &p) {
            break p;
        }
    };
    a.borrow_mut().push(aqui);
    d.desandando.set(true);
    match ir {
        Parada::Seccion(p) => {
            s.conversaciones.a_la_vista &= p != Pantalla::Asistente;
            s.ir_a(p);
        }
        Parada::Conversaciones => {
            s.ir_a(Pantalla::Asistente);
            s.conversaciones.a_la_vista = true;
        }
        Parada::Biblioteca(sitio, dentro, musica) => {
            biblioteca::ir_dentro(s, sitio, dentro);
            if let Some(musica) = musica {
                musica.poner(s);
            }
        }
        Parada::Portada(categoria) => {
            // Sin una búsqueda delante está como se dejó, con lo que se estuviera escribiendo.
            if s.busqueda.is_some() {
                a_la_portada(s);
            }
            s.categoria = categoria;
            s.ir_a(Pantalla::Buscar);
        }
        Parada::Busqueda(id) => {
            if s.busqueda.as_ref().is_none_or(|b| b.id != id) {
                recuperar(s);
            }
            s.ir_a(Pantalla::Buscar);
        }
    }
    true
}

/// Vuelve a la portada de Buscar. Lo encontrado se guarda, por si se quiere volver a ello.
pub fn a_la_portada(s: &mut State) {
    guardar_la_busqueda(s, false);
    s.consulta = rune::TextEdit::new("");
    s.abierto = None;
    s.categoria = None;
    s.ir_a(Pantalla::Buscar);
    s.foco = Some("consulta");
}

/// Aparta lo encontrado para poder volver a ello, `con_ficha` si se va a otra parte desde la que está abierta.
pub(crate) fn guardar_la_busqueda(s: &mut State, con_ficha: bool) {
    let ficha = s
        .abierto
        .clone()
        .filter(|_| con_ficha && s.ficha_de == Pantalla::Buscar)
        .map(|r| (r, s.entera_desde));
    if let Some(busqueda) = s.busqueda.take() {
        // Lo que siga preguntando ya no le hace falta a nadie.
        s.entorno.dejar_de_buscar();
        *s.donde.guardada.borrow_mut() = Some(Box::new(Guardada {
            busqueda,
            escrito: std::mem::take(&mut s.consulta.text),
            categoria: s.categoria,
            resultados: std::mem::take(&mut s.resultados),
            entera: s.entera.take(),
            abiertas: std::mem::take(&mut s.obras_abiertas),
            plataformas: s.plataformas_abiertas.take(),
            fuentes: std::mem::take(&mut s.fuentes_desplegadas),
            por_ordenar: false,
            ficha,
        }));
        s.reagrupar();
    }
}

/// El orden por significado de la que se dejó ha llegado estando en la portada.
pub(crate) fn afinada(s: &State, id: u64, afinidad: HashMap<String, f32>) {
    let mut guardada = s.donde.guardada.borrow_mut();
    if let Some(g) = guardada.as_mut().filter(|g| g.busqueda.id == id) {
        g.busqueda.afinidad = afinidad;
        g.busqueda.afinando = false;
        g.por_ordenar = true;
    }
}

/// Pone otra vez la búsqueda guardada. La que se dejó a medias se vuelve a hacer.
fn recuperar(s: &mut State) {
    let Some(g) = s.donde.guardada.borrow_mut().take() else {
        return;
    };
    s.consulta = rune::TextEdit::new(g.escrito);
    s.categoria = g.categoria;
    if g.busqueda.pendientes() > 0 {
        let (texto, filtros) = (g.busqueda.texto.clone(), g.busqueda.filtros.clone());
        runtime::lanzar(s, &texto, filtros);
        return;
    }
    s.busqueda = Some(g.busqueda);
    s.resultados = g.resultados;
    s.entera = g.entera;
    s.obras_abiertas = g.abiertas;
    s.plataformas_abiertas = g.plataformas;
    s.fuentes_desplegadas = g.fuentes;
    if let Some((ficha, entera)) = g.ficha {
        s.abierto = Some(ficha);
        s.ficha_de = Pantalla::Buscar;
        s.entera_desde = entera;
    }
    if g.por_ordenar {
        s.reordenar();
    } else {
        s.reagrupar();
    }
}

/// A la Biblioteca: desde otra sección, por donde se dejó; desde uno de sus apartados, a todo.
pub(crate) fn a_la_biblioteca(s: &mut State) {
    if s.pantalla == Pantalla::Biblioteca && !crate::vista::tapada(s) {
        biblioteca::ir(s, Sitio::Todo);
    } else {
        biblioteca::abrir(s);
    }
}

/// Se pulsa una sección en el lateral, o su tecla. En la que ya se está, vuelve al principio.
pub fn pulsar_seccion(s: &mut State, pantalla: Pantalla, con_el_raton: bool, tx: &mut Tx) {
    let en_ella = s.pantalla == pantalla
        && !crate::vista::tapada(s)
        && (pantalla != Pantalla::Biblioteca
            || s.biblioteca.sitio == Sitio::Todo && s.biblioteca.dentro.is_none());
    if en_ella {
        al_principio(s, con_el_raton, tx);
    } else if pantalla == Pantalla::Biblioteca {
        a_la_biblioteca(s);
    } else {
        s.ir_a(pantalla);
    }
}

/// Se pulsa un apartado de la Biblioteca en el lateral. En el que ya se está, vuelve a su principio.
pub fn pulsar_apartado(s: &mut State, sitio: Sitio, con_el_raton: bool, tx: &mut Tx) {
    let b = &s.biblioteca;
    let en_el = s.pantalla == Pantalla::Biblioteca
        && b.sitio == sitio
        && b.dentro.is_none()
        && !crate::vista::tapada(s);
    if en_el {
        al_principio(s, con_el_raton, tx);
    } else {
        biblioteca::ir(s, sitio);
    }
}

/// Cierra la ficha de la sección en la que se está, o lo que tape lo suyo. Dice si había algo.
fn cerrar_la_de_aqui(s: &mut State) -> bool {
    match s.pantalla {
        Pantalla::Ajustes if !s.selectores.filtro.text.is_empty() => {
            s.selectores.filtro = rune::TextEdit::new("");
            true
        }
        Pantalla::Asistente if s.conversaciones.a_la_vista => {
            crate::conversaciones::dejar_la_lista(s);
            true
        }
        // La de un resultado se cierra con él.
        Pantalla::Buscar
            if s.explorar
                .ficha
                .as_ref()
                .is_some_and(|a| a.de_resultado.is_none()) =>
        {
            crate::explorar::cerrar_ficha(s);
            true
        }
        Pantalla::Buscar | Pantalla::Asistente | Pantalla::Descargas if s.ficha().is_some() => {
            s.abierto = None;
            true
        }
        Pantalla::Descargas if s.descarga_abierta.is_some() => {
            runtime::mirar(s, None);
            true
        }
        Pantalla::Biblioteca if s.biblioteca.sitio == Sitio::Compras => {
            let habia = s.compras.abierta.is_some();
            crate::compras::abrir(s, None);
            habia
        }
        Pantalla::Biblioteca => s.biblioteca.abierta.take().is_some(),
        Pantalla::Compartir if s.carpetas.abierta.is_some() => {
            crate::carpetas::mirar(s, None);
            true
        }
        _ => false,
    }
}

/// Cierra la ficha y sube la lista; en Buscar, si ya está así, la portada.
fn al_principio(s: &mut State, con_el_raton: bool, tx: &mut Tx) {
    let ficha = cerrar_la_de_aqui(s);
    if s.pantalla == Pantalla::Biblioteca {
        biblioteca::al_principio(s);
    }
    let bajadas = s.donde.bajadas();
    for clave in &bajadas {
        if con_el_raton {
            tx.scroll_to(clave.clone(), 0.0, 0.0);
        } else {
            tx.scroll_to_instant(clave.clone(), 0.0, 0.0);
        }
    }
    let portada = s.busqueda.is_none() && s.categoria.is_none();
    if s.pantalla == Pantalla::Buscar && !ficha && bajadas.is_empty() && !portada {
        a_la_portada(s);
    }
}

#[cfg(test)]
mod tests;
