//! Hacer sitio: qué ocupa más, qué se ha visto ya y qué está repetido, con lo que se recupera de verdad con cada
//! cosa y con todo lo elegido. Se elige a mano, va a la Papelera y se puede deshacer hasta vaciarla. Aquí nada se
//! elige ni se borra solo.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use undaload_engines::EngineKind;
use undaload_engines::biblioteca::duplicados::{self, Bloque};

use super::{Clase, Ficha, Noticia, acciones, avance, filas_por_id, repetidos};
use crate::runtime::Evento;
use crate::sitio::Pendiente;
use crate::state::State;

/// Con menos no se hace sitio.
const MINIMO: u64 = 50_000_000;
/// Las que se enseñan: detrás va lo que menos ocupa.
const CUANTAS: usize = 200;
/// Desde aquí se da por visto: los créditos no los ve casi nadie.
const VISTO: f32 = 0.9;

/// Qué se está enseñando.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cuales {
    #[default]
    Todo,
    Visto,
    Repetido,
}

impl Cuales {
    pub const TODOS: [Self; 3] = [Self::Todo, Self::Visto, Self::Repetido];

    pub fn nombre(self) -> &'static str {
        match self {
            Self::Todo => t!("Lo que más ocupa"),
            Self::Visto => t!("Ya visto"),
            Self::Repetido => t!("Repetido"),
        }
    }
}

/// Algo que se podría quitar: un archivo, o los de una descarga que van juntos.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidata {
    pub ids: Vec<i64>,
    pub titulo: String,
    pub clase: Clase,
    /// Lo que mide todo.
    pub ocupa: u64,
    /// Lo que se recupera con ella sola; nada hasta medirlo.
    pub recupera: Option<u64>,
    pub visto: bool,
    pub repetido: bool,
    /// Quitarla deja de compartirla.
    pub se_comparte: bool,
}

impl Candidata {
    fn es(&self, cuales: Cuales) -> bool {
        match cuales {
            Cuales::Todo => true,
            Cuales::Visto => self.visto,
            Cuales::Repetido => self.repetido,
        }
    }
}

/// Para qué hace falta el sitio: algo que no cabía.
#[derive(Clone, Debug)]
pub struct Para {
    pub titulo: String,
    pub tamano: u64,
    pub pendiente: Pendiente,
}

impl Para {
    /// Lo que queda donde va, si aún no llega.
    pub fn no_cabe(&self, s: &State) -> Option<u64> {
        let carpeta = self.pendiente.carpeta(s);
        crate::sitio::no_cabe(s, Some(self.tamano), carpeta.as_deref())
    }
}

#[derive(Debug, Default)]
pub struct Despejar {
    pub cuales: Cuales,
    pub elegidas: BTreeSet<i64>,
    /// Lo que ocupa de verdad cada una.
    bloques: HashMap<i64, Vec<Bloque>>,
    midiendo: HashSet<i64>,
    /// Cuántas veces ha cambiado el disco: lo que se midiera antes ya no vale.
    pub(crate) vuelta: u64,
    pub para: Option<Para>,
    /// Las que hay, ya calculadas: con miles de archivos no se puede repetir en cada vista.
    pub lista: Vec<Candidata>,
    /// Hay que volver a calcularlas.
    pub sucia: bool,
    /// Se enseñan todas, y no solo las primeras.
    pub desplegada: bool,
}

/// Está, se puede mover y no la usa nadie: ni la persona, que la comparte o la está viendo, ni una descarga a medias.
pub fn se_puede_quitar(s: &State, filas: &HashMap<String, crate::state::Fila>, f: &Ficha) -> bool {
    let e = &f.e;
    let viendo = s.viendo.as_ref().map(|v| v.id.as_str());
    let en_uso = e
        .descarga
        .as_deref()
        .is_some_and(|d| Some(d) == viendo || s.propias.contains(d));
    // Lo que aún baja no ha acabado de ocupar.
    let entera = super::fila_de(filas, e).is_none_or(crate::state::Fila::terminada);
    e.tirado == 0 && !e.falta && !e.en_nube && !e.solo_lectura && !en_uso && entera
}

/// Lo que se puede quitar, de más a menos. Lo que comparte la persona suyo, lo que se está viendo, lo que está
/// en iCloud o en un disco que no deja no se ofrece.
pub fn candidatas(s: &State) -> Vec<Candidata> {
    let b = &s.biblioteca;
    let filas = filas_por_id(s);
    let sobran: HashSet<i64> = repetidos::vigentes(s)
        .iter()
        .flat_map(|g| {
            let queda = repetidos::queda(s, g);
            let ids = g.elementos.iter().map(|c| c.id);
            ids.filter(move |id| *id != queda).collect::<Vec<_>>()
        })
        .collect();
    let se_puede = |f: &&Arc<Ficha>| se_puede_quitar(s, &filas, f);
    let mut juntas: Vec<Candidata> = Vec::new();
    let mut puesta: HashMap<&str, usize> = HashMap::new();
    for f in b.fichas.iter().filter(se_puede) {
        let visto = avance(s, f).is_some_and(|a| a >= VISTO);
        let repetido = sobran.contains(&f.e.id);
        // Un repetido se quita suelto: el otro puede ser de la misma descarga.
        let suya = f.e.descarga.as_deref().filter(|_| !repetido);
        if let Some(&i) = suya.and_then(|d| puesta.get(d)) {
            let c = &mut juntas[i];
            c.ids.push(f.e.id);
            c.ocupa += f.e.tamano;
            c.visto &= visto;
            continue;
        }
        let fila = super::fila_de(&filas, &f.e);
        if let Some(d) = suya {
            puesta.insert(d, juntas.len());
        }
        juntas.push(Candidata {
            ids: vec![f.e.id],
            titulo: if !f.con_lo_demas(b.sale) {
                t!("Algo de Adultos").to_owned()
            } else {
                f.l.titulo.clone()
            },
            clase: f.l.clase,
            ocupa: f.e.tamano,
            recupera: None,
            visto,
            repetido,
            se_comparte: fila.is_some_and(|f| {
                f.viva && matches!(f.motor, EngineKind::Rqbit | EngineKind::Amule)
            }),
        });
    }
    for c in juntas.iter_mut().filter(|c| c.ids.len() > 1) {
        // De varias juntas, el nombre de la descarga.
        let suya = b.ficha(c.ids[0]).filter(|f| f.con_lo_demas(b.sale));
        if let Some(fila) = suya.and_then(|f| super::fila_de(&filas, &f.e)) {
            c.titulo = fila.titulo();
        }
    }
    juntas.retain(|c| c.ocupa >= MINIMO || c.repetido);
    juntas.sort_by_key(|c| (std::cmp::Reverse(c.ocupa), c.ids[0]));
    juntas.truncate(CUANTAS);
    for c in &mut juntas {
        c.recupera = de_verdad(b, &c.ids);
    }
    juntas
}

/// Lo que se recupera quitando todos esos. Nada mientras falte alguno por medir.
fn de_verdad(b: &super::Biblioteca, ids: &[i64]) -> Option<u64> {
    let mut todos = Vec::new();
    for id in ids {
        todos.extend_from_slice(b.despejar.bloques.get(id)?);
    }
    Some(duplicados::se_recupera(&todos))
}

/// Cuántas hay de cada, y lo que ocupan.
pub fn cuenta(todas: &[Candidata], cuales: Cuales) -> (usize, u64) {
    let suyas = todas.iter().filter(|c| c.es(cuales));
    suyas.fold((0, 0), |(n, bytes), c| (n + 1, bytes + c.ocupa))
}

/// Las de lo que se está mirando.
pub fn a_la_vista(s: &State) -> Vec<&Candidata> {
    let d = &s.biblioteca.despejar;
    d.lista.iter().filter(|c| c.es(d.cuales)).collect()
}

/// Lo que se recupera con lo elegido en el disco en el que tiene que caber lo que espera.
pub fn en_su_disco(s: &State, para: &Para) -> Option<u64> {
    let disco = crate::sitio::disco_de(s, para.pendiente.carpeta(s).as_deref());
    let mut suyos = Vec::new();
    for id in &s.biblioteca.despejar.elegidas {
        let bloques = s.biblioteca.despejar.bloques.get(id)?;
        suyos.extend(
            bloques
                .iter()
                .filter(|b| disco.is_none_or(|d| b.disco == d)),
        );
    }
    Some(duplicados::se_recupera(&suyos))
}

/// Lo que se recupera con todo lo elegido; lo que comparten entre ellas se cuenta una vez.
pub fn con_lo_elegido(s: &State) -> Option<u64> {
    let ids: Vec<i64> = s.biblioteca.despejar.elegidas.iter().copied().collect();
    de_verdad(&s.biblioteca, &ids)
}

pub fn alternar(s: &mut State, ids: &[i64]) {
    let elegidas = &mut s.biblioteca.despejar.elegidas;
    if ids.iter().all(|id| elegidas.contains(id)) {
        elegidas.retain(|id| !ids.contains(id));
    } else {
        elegidas.extend(ids);
    }
}

/// Elige todas las que se ven, o ninguna.
pub fn alternar_todas(s: &mut State) {
    let vistas = a_la_vista(s);
    let ids: Vec<i64> = vistas.iter().flat_map(|c| c.ids.clone()).collect();
    alternar(s, &ids);
}

/// Al entrar: se empieza sin nada elegido.
pub(super) fn al_entrar(s: &mut State) {
    let d = &mut s.biblioteca.despejar;
    d.elegidas.clear();
    d.cuales = Cuales::Todo;
    d.desplegada = false;
    d.sucia = true;
}

/// Vuelve a calcular las que hay, si algo ha cambiado.
pub(crate) fn poner_al_dia(s: &mut State) -> bool {
    if !std::mem::take(&mut s.biblioteca.despejar.sucia) {
        return false;
    }
    s.biblioteca.despejar.lista = candidatas(s);
    true
}

/// Pone al día la lista y mide en el disco lo que aún no se sabe lo que ocupa. Dice si ha cambiado.
pub(crate) fn latir(s: &mut State) -> bool {
    if s.pantalla != crate::state::Pantalla::Biblioteca
        || s.biblioteca.sitio != super::Sitio::Espacio
    {
        return false;
    }
    let cambia = poner_al_dia(s);
    if cambia && s.biblioteca.despejar.midiendo.is_empty() {
        medir(s);
    }
    cambia
}

fn medir(s: &mut State) {
    let b = &s.biblioteca;
    let faltan: Vec<(i64, PathBuf)> = b
        .despejar
        .lista
        .iter()
        .flat_map(|c| c.ids.iter())
        .filter(|id| !b.despejar.bloques.contains_key(id))
        .filter_map(|id| Some((*id, b.ficha(*id)?.e.ruta.clone())))
        .collect();
    if faltan.is_empty() {
        return;
    }
    s.biblioteca.despejar.midiendo = faltan.iter().map(|(id, _)| *id).collect();
    let (vuelta, buzon) = (s.biblioteca.despejar.vuelta, s.entorno.buzon());
    s.entorno.runtime.spawn_blocking(move || {
        let medidas = faltan
            .into_iter()
            .map(|(id, ruta)| (id, duplicados::medir(&ruta)))
            .collect();
        buzon.enviar(Evento::Biblioteca(Noticia::Medidas(vuelta, medidas)));
    });
}

pub(super) fn recibir(s: &mut State, vuelta: u64, medidas: HashMap<i64, Vec<Bloque>>) {
    let d = &mut s.biblioteca.despejar;
    d.midiendo.clear();
    if vuelta == d.vuelta {
        d.bloques.extend(medidas);
    }
    d.sucia = true;
}

/// Ha cambiado el disco: lo medido puede no valer, porque quitar un clon cambia lo que ocupan los demás.
pub(super) fn olvidar(s: &mut State) {
    let mut elegidas = std::mem::take(&mut s.biblioteca.despejar.elegidas);
    let sigue = |id: &i64| s.biblioteca.ficha(*id).is_some_and(|f| f.e.tirado == 0);
    elegidas.retain(sigue);
    let d = &mut s.biblioteca.despejar;
    d.elegidas = elegidas;
    d.bloques.clear();
    d.vuelta += 1;
    d.sucia = true;
}

/// Lleva a la Papelera lo elegido.
pub fn tirar(s: &mut State) {
    let ids: Vec<i64> = s.biblioteca.despejar.elegidas.iter().copied().collect();
    if ids.is_empty() || s.biblioteca.en_marcha.is_some() {
        return;
    }
    s.biblioteca.despejar.elegidas.clear();
    acciones::tirar(s, &ids);
}

/// Sigue con lo que no cabía, si ahora cabe.
pub fn seguir(s: &mut State) {
    let Some(para) = s.biblioteca.despejar.para.take() else {
        return;
    };
    // Desde que se dijo que cabía ha podido entrar otra cosa.
    if let Some(libre) = para.no_cabe(s) {
        crate::sitio::preguntar(s, para.titulo, para.tamano, libre, para.pendiente);
        return;
    }
    crate::sitio::seguir_con(s, para.pendiente, None);
}

/// Lo que hay en la Papelera tirado desde Undaload: se recupera al vaciarla.
pub fn en_la_papelera(s: &State) -> (Vec<i64>, u64) {
    let b = &s.biblioteca;
    let apuntes: BTreeSet<i64> = b.papelera.iter().map(|p| p.apunte).collect();
    let apuntes: Vec<i64> = apuntes.into_iter().collect();
    let bytes = b.recupera_la_papelera(&apuntes);
    (apuntes, bytes)
}
