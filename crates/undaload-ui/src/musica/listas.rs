//! Cómo se mira la biblioteca de música y las listas: las de la persona, las que se hacen solas y las que vienen en un archivo.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use rune::{FileDialogOptions, TextEdit, Tx};
use undaload_engines::fallos::HaFallado as _;
use undaload_engines::musica::{Lista, PorQue, Reglas, escribir_m3u, leer_lista};
use undaload_engines::store::Store;

use super::cola::Tema;
use super::indice::{Columna, Junta};
use super::{Noticia, ahora_unix, escrito, tocar, tocar_al_azar};
use crate::errores::Sujeto;
use crate::formato;
use crate::runtime::{Buzon, Evento};
use crate::state::{State, Tono};

/// Lo más grande que se lee de una lista.
const MAX_LISTA: u64 = 16 << 20;
/// Letras que tiene el nombre de una lista.
const MAX_NOMBRE: usize = 80;

/// Por qué se mira.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pestana {
    #[default]
    Discos,
    Artistas,
    Canciones,
    Generos,
    Listas,
    Audiolibros,
    Podcast,
}

impl Pestana {
    /// Todas, en su orden.
    pub const TODAS: [Self; 7] = [
        Self::Discos,
        Self::Artistas,
        Self::Canciones,
        Self::Generos,
        Self::Listas,
        Self::Audiolibros,
        Self::Podcast,
    ];

    /// Su nombre.
    pub fn titulo(self) -> &'static str {
        match self {
            Self::Discos => t!("Discos"),
            Self::Artistas => t!("Artistas"),
            Self::Canciones => t!("Canciones"),
            Self::Generos => t!("Géneros"),
            Self::Listas => t!("Listas"),
            Self::Audiolibros => t!("Audiolibros"),
            Self::Podcast => t!("Pódcast y radio"),
        }
    }
}

/// Lo que se ha abierto.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Abierta {
    /// Un disco o un libro, por su clave.
    Album(String),
    /// Un artista, por su nombre.
    Artista(String),
    /// Un género, por su nombre.
    Genero(String),
    /// Una década, como se llama en su lista.
    Decada(String),
    /// Quien la escribió, por su nombre.
    Compositor(String),
    /// Una lista de la persona.
    Lista(i64),
    /// Una de las que trae la app, por su puesto en [`SOLAS`].
    Sola(usize),
}

/// Una lista a medio escribir.
#[derive(Clone, Debug, Default)]
pub struct Escribiendo {
    /// La que se cambia; cero es una nueva.
    pub id: i64,
    /// Su nombre.
    pub nombre: TextEdit,
    /// Se hace sola, con estas reglas.
    pub reglas: Option<Reglas>,
    /// Los textos de las reglas.
    pub artista: TextEdit,
    pub genero: TextEdit,
    pub desde: TextEdit,
    pub hasta: TextEdit,
    /// Lo que lleva o llevará.
    pub rutas: Vec<PathBuf>,
}

impl Escribiendo {
    /// Las reglas tal como quedan con lo escrito.
    pub fn reglas(&self) -> Option<Reglas> {
        let ano = |c: &TextEdit| {
            c.text
                .trim()
                .parse()
                .ok()
                .filter(|a| (1000..=2200).contains(a))
        };
        self.reglas.as_ref().map(|r| Reglas {
            artista: escrito(&self.artista),
            genero: escrito(&self.genero),
            desde: ano(&self.desde),
            hasta: ano(&self.hasta),
            ..r.clone()
        })
    }
}

/// Cómo se está mirando.
#[derive(Clone, Debug, Default)]
pub struct Vista {
    /// Por qué.
    pub pestana: Pestana,
    /// En la de Géneros, si se mira por género, por década o por compositor.
    pub por: Junta,
    /// Lo abierto, si hay algo.
    pub abierta: Option<Abierta>,
    /// La fila en la que se está con las flechas, y de qué lista: solo sus botones entran en el tabulador.
    pub fila: (&'static str, usize),
    /// Cuántos discos van en cada renglón; lo dice la vista.
    pub por_renglon: Cell<usize>,
    /// Lo escrito para encontrar algo.
    pub filtro: TextEdit,
    /// Por qué columna van las canciones, y si al revés. Nada: por artista, disco y número.
    pub orden: Option<(Columna, bool)>,
    /// Las canciones elegidas.
    pub elegidas: BTreeSet<PathBuf>,
    /// La última que se eligió: desde ella cuenta un rango.
    pub desde: Option<PathBuf>,
    /// La lista que se está escribiendo.
    pub escribiendo: Option<Escribiendo>,
    /// La última que se borró, por si se quiere recuperar.
    pub borrada: Option<Lista>,
    /// Arrastrando una de la cola: cuál, desde qué puesto y cuántos puntos lleva.
    pub arrastre: Option<(u64, usize, f32)>,
}

/// Las listas que la app tiene siempre hechas.
pub static SOLAS: LazyLock<[(&str, &str, Reglas); 5]> = LazyLock::new(|| {
    [
        // Nombre, de qué va y sus reglas.
        (
            "Recién llegadas",
            "Lo de los últimos 60 días",
            sola(60, PorQue::Recientes),
        ),
        (
            "Las que más suenan",
            "Por las veces que las has oído",
            Reglas {
                oidas: 1,
                ..sola(0, PorQue::MasOidas)
            },
        ),
        (
            "Favoritas",
            "Las que has marcado",
            Reglas {
                favoritas: true,
                tope: 0,
                ..sola(0, PorQue::Recientes)
            },
        ),
        (
            "Sin oír",
            "Las que aún no has oído",
            Reglas {
                sin_oir: true,
                ..sola(0, PorQue::Recientes)
            },
        ),
        (
            "Hace mucho que no suenan",
            "Las que oíste y dejaste",
            Reglas {
                oidas: 1,
                ..sola(0, PorQue::Olvidadas)
            },
        ),
    ]
});

fn sola(dias: u32, orden: PorQue) -> Reglas {
    Reglas {
        artista: String::new(),
        genero: String::new(),
        desde: None,
        hasta: None,
        favoritas: false,
        sin_oir: false,
        oidas: 0,
        dias,
        orden,
        tope: 200,
    }
}

/// Las canciones de algo, por su puesto en la biblioteca.
pub fn canciones_de(s: &State, que: &Abierta) -> Vec<usize> {
    let m = &s.musica;
    let grupo = |hay: &[super::indice::Grupo], nombre: &str| {
        hay.iter()
            .find(|g| g.nombre == nombre)
            .map(|g| g.canciones.clone())
            .unwrap_or_default()
    };
    match que {
        Abierta::Album(clave) => m
            .indice
            .album(clave)
            .map(|a| a.canciones.clone())
            .unwrap_or_default(),
        Abierta::Artista(nombre) => grupo(&m.indice.artistas, nombre),
        Abierta::Genero(nombre) => grupo(&m.indice.generos, nombre),
        Abierta::Decada(nombre) => grupo(&m.indice.decadas, nombre),
        Abierta::Compositor(nombre) => grupo(&m.indice.compositores, nombre),
        Abierta::Lista(id) => {
            let Some(l) = m.listas.iter().find(|l| l.id == *id) else {
                return Vec::new();
            };
            match &l.reglas {
                Some(r) => m.indice.segun(&m.fichas, r, ahora_unix()),
                None => l.rutas.iter().filter_map(|r| m.indice.en(r)).collect(),
            }
        }
        Abierta::Sola(i) => SOLAS
            .get(*i)
            .map(|(_, _, r)| m.indice.segun(&m.fichas, r, ahora_unix()))
            .unwrap_or_default(),
    }
}

/// Las de la cola para unas canciones de la biblioteca.
pub fn temas(s: &State, puestos: &[usize]) -> Vec<Tema> {
    puestos
        .iter()
        .filter_map(|i| s.musica.fichas.get(*i))
        .map(|c| Tema::de(c))
        .collect()
}

/// Pone a sonar todo eso, empezando por esa canción.
pub fn tocar_desde(s: &mut State, puestos: &[usize], ruta: &Path) {
    let temas = temas(s, puestos);
    let desde = temas.iter().position(|t| t.pieza.ruta == ruta);
    tocar(s, temas, desde.unwrap_or_default());
}

/// Pone a sonar algo entero. Un audiolibro, por el archivo en el que se dejó.
pub fn tocar_todo(s: &mut State, que: &Abierta, al_azar: bool) {
    let puestos = canciones_de(s, que);
    let temas = temas(s, &puestos);
    if al_azar {
        tocar_al_azar(s, temas);
        return;
    }
    let de_libro =
        matches!(que, Abierta::Album(c) if s.musica.indice.album(c).is_some_and(|a| a.libro));
    let desde = if de_libro {
        por_donde_iba(s, &puestos)
    } else {
        0
    };
    if s.musica.cola.aleatorio {
        // Se ha pedido oírlo en su orden.
        s.musica.cola.aleatorio = false;
    }
    tocar(s, temas, desde);
}

/// En un libro de varios archivos, el que se estaba oyendo.
pub fn por_donde_iba(s: &State, puestos: &[usize]) -> usize {
    let oida = |i: &usize| s.musica.fichas.get(*i).map(|c| &c.oida);
    let ultimo = puestos
        .iter()
        .enumerate()
        .filter(|(_, i)| oida(i).is_some_and(|o| o.ultima > 0))
        .max_by_key(|(_, i)| oida(i).map(|o| o.ultima));
    match ultimo {
        // Ese ya se acabó: el que le sigue.
        Some((n, i)) if oida(i).is_some_and(|o| o.segundo <= 0.0 && o.veces > 0) => {
            if n + 1 < puestos.len() { n + 1 } else { 0 }
        }
        Some((n, _)) => n,
        None => 0,
    }
}

/// Lo que se ha escrito para buscar, en palabras.
pub fn palabras(s: &State) -> Vec<String> {
    formato::llano(&s.musica.vista.filtro.text)
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

/// La lista de canciones y cada una de sus filas: una puede salir dos veces.
pub const CANCIONES: &str = "canciones";

pub fn clave_de_fila(puesto: usize, i: usize) -> String {
    format!("cancion-{puesto}-{i}")
}

/// ¿Se ven canciones, y no discos, artistas o listas?
pub fn se_listan_canciones(s: &State) -> bool {
    let v = &s.musica.vista;
    s.musica.podcast.abierto.is_none() && (v.abierta.is_some() || v.pestana == Pestana::Canciones)
}

/// Las que se ven, en su orden.
pub fn las_que_se_listan(s: &State) -> Vec<usize> {
    match &s.musica.vista.abierta {
        _ if !se_listan_canciones(s) => Vec::new(),
        Some(que) => canciones_de(s, que),
        None => canciones_a_la_vista(s),
    }
}

/// Entra en algo, y al volver se sigue donde se estaba.
pub fn abrir(s: &mut State, que: Abierta) {
    s.musica.vista.abierta = Some(que);
    crate::biblioteca::al_lado::olvidar(s);
    s.musica.vista.desde = None;
    s.musica.vista.fila = Default::default();
}

/// Sale de lo abierto.
pub fn volver(s: &mut State) {
    s.musica.podcast.abierto = None;
    crate::biblioteca::al_lado::olvidar(s);
    let v = &mut s.musica.vista;
    v.abierta = None;
    v.desde = None;
    v.fila = Default::default();
}

/// Cambia de pestaña.
pub fn mirar(s: &mut State, pestana: Pestana) {
    volver(s);
    s.musica.vista.pestana = pestana;
    s.musica.a_la_pestana = true;
}

/// En la pestaña de Géneros, lo mismo por década o por compositor.
pub fn mirar_por(s: &mut State, por: Junta) {
    s.musica.vista.por = por;
    s.musica.vista.fila = Default::default();
}

impl Vista {
    /// Cómo están juntadas las que se ven, si se ven en montones. Lo elegido otro día puede no servir ya.
    pub fn junta(&self, i: &super::Indice) -> Option<Junta> {
        match self.pestana {
            Pestana::Artistas => Some(Junta::Artistas),
            Pestana::Generos => Some(self.por)
                .filter(|p| p.sirve(i))
                .or(Some(Junta::Generos)),
            _ => None,
        }
    }
}

/// Pone las canciones por esa columna; otra vez, al revés, y a la tercera, como iban.
pub fn ordenar_por(s: &mut State, columna: Columna) {
    let orden = &mut s.musica.vista.orden;
    *orden = match *orden {
        Some((puesta, false)) if puesta == columna => Some((columna, true)),
        Some((puesta, true)) if puesta == columna => None,
        _ => Some((columna, false)),
    };
}

/// Todas las que casan con lo escrito, en el orden puesto.
pub fn canciones_a_la_vista(s: &State) -> Vec<usize> {
    let palabras = palabras(s);
    let m = &s.musica;
    let casan = |i: &usize| m.indice.casa(*i, &palabras);
    match m.vista.orden {
        None => m.indice.canciones.iter().copied().filter(casan).collect(),
        Some((columna, al_reves)) => {
            let suyas = m.indice.por_columna(columna).iter().copied();
            if al_reves {
                suyas.rev().filter(casan).collect()
            } else {
                suyas.filter(casan).collect()
            }
        }
    }
}

/// Elige una canción. Con ⌘ se suma o se quita; con ⇧, todas hasta ella.
pub fn elegir(s: &mut State, ruta: &Path, orden: &[PathBuf], mas: bool, rango: bool) {
    let v = &mut s.musica.vista;
    if rango
        && let Some(a) = v
            .desde
            .as_ref()
            .and_then(|d| orden.iter().position(|r| r == d))
        && let Some(b) = orden.iter().position(|r| r == ruta)
    {
        v.elegidas = orden[a.min(b)..=a.max(b)].iter().cloned().collect();
        return;
    }
    if mas {
        if !v.elegidas.remove(ruta) {
            v.elegidas.insert(ruta.to_owned());
        }
    } else {
        v.elegidas = BTreeSet::from([ruta.to_owned()]);
    }
    v.desde = Some(ruta.to_owned());
}

/// Empieza a escribir una lista: nueva, con esas canciones, o una que ya hay.
pub fn escribir(s: &mut State, l: Lista) {
    let texto = |t: String| TextEdit::new(&*t);
    let r = l.reglas.clone().unwrap_or_default();
    let ano = |a: Option<u16>| texto(a.map(|a| a.to_string()).unwrap_or_default());
    s.musica.vista.escribiendo = Some(Escribiendo {
        id: l.id,
        nombre: texto(l.nombre),
        artista: texto(r.artista.clone()),
        genero: texto(r.genero.clone()),
        desde: ano(r.desde),
        hasta: ano(r.hasta),
        reglas: l.reglas,
        rutas: l.rutas,
    });
    s.foco = Some("nombre-de-lista");
}

/// Guarda la lista que se estaba escribiendo.
pub fn guardar_escrita(s: &mut State) {
    let Some(e) = s.musica.vista.escribiendo.take() else {
        return;
    };
    let nombre: String = e.nombre.text.trim().chars().take(MAX_NOMBRE).collect();
    let l = Lista {
        id: e.id,
        nombre: if nombre.is_empty() {
            t!("Lista sin nombre").to_owned()
        } else {
            nombre
        },
        reglas: e.reglas(),
        rutas: e.rutas,
    };
    guardar(s, l);
}

/// Las listas como han quedado en la base y, si no se ha podido guardar una, cuál.
fn contar(almacen: &Store, buzon: &Buzon, sin_guardar: Option<String>) {
    if let Ok(listas) = almacen.listas() {
        buzon.enviar(Evento::Musica(Noticia::Listas(listas)));
    }
    if let Some(nombre) = sin_guardar {
        let dicho = t!("No se ha podido guardar").to_owned();
        buzon.enviar(Evento::NoSePudo(Sujeto::Llamado(nombre), dicho));
    }
}

fn guardar(s: &mut State, l: Lista) {
    if let Some(suya) = s.musica.listas.iter_mut().find(|x| x.id == l.id) {
        suya.clone_from(&l);
    }
    let (almacen, buzon) = (s.entorno.motores().store().clone(), s.entorno.buzon());
    s.entorno.en_fila(move || {
        let fallo = almacen.guardar_lista(&l).ha_fallado("música");
        contar(&almacen, &buzon, fallo.then_some(l.nombre));
    });
}

/// Guarda las que se traen de otra app, de una vez.
pub(crate) fn guardar_todas(s: &mut State, listas: Vec<Lista>) {
    if listas.is_empty() {
        return;
    }
    let (almacen, buzon) = (s.entorno.motores().store().clone(), s.entorno.buzon());
    s.entorno.en_fila(move || {
        let sin_guardar = listas
            .iter()
            .find(|l| almacen.guardar_lista(l).ha_fallado("música"));
        contar(&almacen, &buzon, sin_guardar.map(|l| l.nombre.clone()));
    });
}

/// Quita las que se trajeron, si siguen como llegaron.
pub(crate) fn quitar_las_traidas(s: &mut State, suyas: Vec<(String, Vec<PathBuf>)>) {
    if suyas.is_empty() {
        return;
    }
    let (almacen, buzon) = (s.entorno.motores().store().clone(), s.entorno.buzon());
    // Contra lo que hay en la base: las que se acaban de traer puede que aún no se vean.
    s.entorno.en_fila(move || {
        let mut hay = almacen.listas().unwrap_or_default();
        for (nombre, rutas) in suyas {
            let esta = hay
                .iter()
                .position(|l| l.reglas.is_none() && l.nombre == nombre && l.rutas == rutas);
            if let Some(i) = esta {
                let _ = almacen
                    .borrar_lista(hay.swap_remove(i).id)
                    .ha_fallado("música");
            }
        }
        contar(&almacen, &buzon, None);
    });
}

/// Añade canciones a una lista.
pub fn anadir_a(s: &mut State, id: i64, rutas: &[PathBuf]) {
    let Some(mut l) = s.musica.listas.iter().find(|l| l.id == id).cloned() else {
        return;
    };
    l.rutas.extend_from_slice(rutas);
    let nombre = l.nombre.clone();
    guardar(s, l);
    s.avisar(Tono::Bien, tf!("Añadido a «{nombre}»"));
}

/// Los sitios de las que se ven. El puesto de una fila cuenta solo esas, y la lista recuerda también las que ahora
/// faltan.
pub(crate) fn las_que_se_ven(s: &State, l: &Lista) -> Vec<usize> {
    let rutas = l.rutas.iter().enumerate();
    let hay = rutas.filter(|(_, r)| s.musica.indice.en(r).is_some());
    hay.map(|(i, _)| i).collect()
}

/// Quita de una lista la que está en ese puesto.
pub fn quitar_de(s: &mut State, id: i64, ruta: &Path, puesto: usize) {
    let Some(mut l) = s.musica.listas.iter().find(|l| l.id == id).cloned() else {
        return;
    };
    if let Some(i) = las_que_se_ven(s, &l)
        .get(puesto)
        .copied()
        .filter(|i| l.rutas[*i] == ruta)
    {
        l.rutas.remove(i);
        guardar(s, l);
    }
}

/// Sube o baja una dentro de su lista.
pub fn mover_en(s: &mut State, id: i64, puesto: usize, paso: isize) {
    let Some(mut l) = s.musica.listas.iter().find(|l| l.id == id).cloned() else {
        return;
    };
    if l.reglas.is_some() {
        return;
    }
    let Some(otro) = puesto.checked_add_signed(paso) else {
        return;
    };
    let hay = las_que_se_ven(s, &l);
    if let (Some(&este), Some(&ese)) = (hay.get(puesto), hay.get(otro)) {
        l.rutas.swap(este, ese);
        guardar(s, l);
    }
}

/// Borra una lista. Se puede recuperar mientras la app siga abierta.
pub fn borrar(s: &mut State, id: i64) {
    let Some(i) = s.musica.listas.iter().position(|l| l.id == id) else {
        return;
    };
    let suya = s.musica.listas.remove(i);
    let nombre = suya.nombre.clone();
    s.musica.vista.borrada = Some(suya);
    if s.musica.vista.abierta == Some(Abierta::Lista(id)) {
        volver(s);
    }
    let (almacen, buzon) = (s.entorno.motores().store().clone(), s.entorno.buzon());
    s.entorno.en_fila(move || {
        // Si sigue en la base, vuelve a salir.
        if almacen.borrar_lista(id).ha_fallado("música") {
            contar(&almacen, &buzon, Some(nombre));
        }
    });
}

/// Devuelve la última lista borrada.
pub fn recuperar(s: &mut State) {
    if let Some(l) = s.musica.vista.borrada.take() {
        guardar(s, l);
    }
}

/// Pide una lista de otro programa, o la biblioteca de Apple Music, y hace sus listas con ella.
pub fn importar(tx: &mut Tx) {
    let opciones = FileDialogOptions {
        filters: vec![(
            t!("Lista de canciones").to_owned(),
            ["m3u", "m3u8", "pls", "xspf", "xml"]
                .map(str::to_owned)
                .to_vec(),
        )],
        confirm_label: Some(t!("Traer").to_owned()),
        ..FileDialogOptions::default()
    };
    tx.open_file(
        opciones,
        |s: &mut State, respuesta, _: &mut Tx| match respuesta {
            // La biblioteca de Apple Music trae más que listas: se enseña antes qué es.
            Ok(Some(ruta)) if crate::reproduccion::es_de(&ruta, &["xml"]) => {
                crate::directo::del_cuadro(s, crate::directo::Cuadro::Elegido);
                crate::de_otras::abrir_archivo(s, ruta);
            }
            Ok(Some(ruta)) => {
                crate::directo::del_cuadro(s, crate::directo::Cuadro::Elegido);
                leer(s, ruta);
            }
            Ok(None) => crate::directo::del_cuadro(s, crate::directo::Cuadro::SinElegir),
            Err(e) => {
                crate::runtime::sin_selector(s, &e, t!("archivos"));
                crate::directo::del_cuadro(s, crate::directo::Cuadro::NoSale);
            }
        },
    );
}

/// Lee una M3U, una PLS o una XSPF y hace una lista con lo que haya en este Mac.
pub fn leer(s: &mut State, ruta: PathBuf) {
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        let leida = tokio::task::spawn_blocking(move || {
            let cabe = ruta
                .metadata()
                .is_ok_and(|d| d.is_file() && d.len() <= MAX_LISTA);
            let bytes = cabe.then(|| std::fs::read(&ruta).ok()).flatten()?;
            let carpeta = ruta.parent()?.to_owned();
            let leida = leer_lista(&bytes, &carpeta);
            let del_archivo = || Some(ruta.file_stem()?.to_string_lossy().into_owned());
            let nombre = leida.nombre.or_else(del_archivo)?;
            let (entradas, ajenas) = (leida.entradas, leida.ajenas);
            let total = entradas.len();
            // Solo audios que estén: una lista no abre cualquier archivo de este Mac.
            let hay: Vec<PathBuf> = entradas
                .into_iter()
                .map(|e| e.ruta)
                .filter(|r| {
                    crate::reproduccion::Clase::de(r) == Some(crate::reproduccion::Clase::Audio)
                        && r.symlink_metadata().is_ok_and(|d| d.is_file())
                })
                .collect();
            let faltan = ajenas + total - hay.len();
            Some(Noticia::Importada(nombre, hay, faltan))
        })
        .await
        .ok()
        .flatten();
        let noticia = leida.unwrap_or(Noticia::Importada(String::new(), Vec::new(), 0));
        buzon.enviar(Evento::Musica(noticia));
    });
}

pub(super) fn recibir_importada(s: &mut State, nombre: String, rutas: Vec<PathBuf>, faltan: usize) {
    if rutas.is_empty() {
        let que = if faltan > 0 {
            t!("Ninguna canción de esa lista está en este Mac")
        } else {
            t!("Eso no es una lista de canciones que se pueda leer")
        };
        s.avisar(Tono::Mal(Sujeto::llamado(&nombre)), que);
        return;
    }
    // Las que aún no se conocen entran en la biblioteca con su carpeta.
    let nuevas: BTreeSet<PathBuf> = rutas
        .iter()
        .filter(|r| s.musica.indice.en(r).is_none())
        .filter_map(|r| r.parent().map(Path::to_owned))
        .collect();
    if !nuevas.is_empty() {
        for carpeta in nuevas {
            anadir_carpeta(s, carpeta);
        }
    }
    let cuantas = rutas.len();
    guardar(
        s,
        Lista {
            nombre: nombre.clone(),
            rutas,
            ..Lista::default()
        },
    );
    let texto = match faltan {
        0 => tf!("«{nombre}»: {cuantas} canciones"),
        n => tf!("«{nombre}»: {cuantas} canciones. Faltan {n}, que no están en este Mac"),
    };
    s.avisar(Tono::Bien, texto);
    mirar(s, Pestana::Listas);
}

/// Guarda unas canciones como M3U donde se diga.
pub fn exportar(s: &State, nombre: &str, puestos: &[usize], tx: &mut Tx) {
    let canciones: Vec<(PathBuf, f64, String)> = puestos
        .iter()
        .filter_map(|i| Some((s.musica.fichas.get(*i)?, s.musica.indice.dicho.get(*i)?)))
        .map(|(c, d)| {
            let titulo = if d.artista.is_empty() {
                d.titulo.clone()
            } else {
                format!("{} - {}", d.artista, d.titulo)
            };
            (c.pieza.ruta.clone(), d.dura, titulo)
        })
        .collect();
    let limpio: String = nombre
        .chars()
        .map(|c| if matches!(c, '/' | ':') { '-' } else { c })
        .collect();
    let opciones = FileDialogOptions {
        file_name: Some(format!("{limpio}.m3u8")),
        filters: vec![(t!("Lista de canciones").to_owned(), vec!["m3u8".to_owned()])],
        confirm_label: Some(t!("Guardar").to_owned()),
        ..FileDialogOptions::default()
    };
    tx.save_file(
        opciones,
        move |s: &mut State, respuesta, _: &mut Tx| match respuesta {
            Ok(Some(ruta)) => {
                let buzon = s.entorno.buzon();
                s.entorno.en_fila(move || {
                    let carpeta = ruta.parent().unwrap_or(&ruta).to_owned();
                    let bytes = escribir_m3u(
                        canciones
                            .iter()
                            .map(|(r, d, t)| (r.as_path(), *d, t.clone())),
                        &carpeta,
                    );
                    let fin = undaload_engines::guardado::guardar(&ruta, &bytes)
                        .map_err(|e| (ruta.clone(), undaload_engines::fallos::causa(&e)))
                        .map(|()| ruta);
                    buzon.enviar(Evento::Musica(Noticia::Exportada(fin)));
                });
            }
            Ok(None) => {}
            Err(e) => crate::runtime::sin_selector(s, &e, t!("archivos")),
        },
    );
}

pub(super) fn recibir_exportada(s: &mut State, fin: Result<PathBuf, (PathBuf, String)>) {
    match fin {
        Ok(ruta) => {
            let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
            s.avisar(Tono::Bien, tf!("Guardada como «{nombre}»"));
        }
        Err((ruta, motivo)) => s.avisar(
            Tono::Mal(Sujeto::Archivo(ruta)),
            tf!("No se pudo guardar la lista: {motivo}"),
        ),
    }
}

/// Añade a la Biblioteca una carpeta de la persona. Sus archivos no se mueven ni se tocan.
pub fn anadir_carpeta(s: &mut State, carpeta: PathBuf) {
    if !crate::biblioteca::se_mira(&s.biblioteca, &carpeta) {
        crate::biblioteca::acciones::anadir_carpetas(s, vec![carpeta]);
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::*;
    use crate::base_rota::EnDisco;
    use crate::musica::indice::Indice;

    /// Lo que se dice al acabar lo pedido, después de poner las listas como están en la base.
    fn se_dice(s: &mut State) -> Vec<String> {
        s.entorno.fin_de_la_fila().recv().expect("la fila");
        let mut dichos = Vec::new();
        while let Some(evento) = s.entorno.siguiente_evento() {
            match evento {
                Evento::Musica(Noticia::Listas(listas)) => s.musica.listas = listas,
                Evento::NoSePudo(cual, que) => {
                    dichos.push(format!("{}: {que}", cual.nombre(s)));
                }
                _ => {}
            }
        }
        dichos
    }

    /// Con un archivo que ahora falta por medio, se mueve la que se ha pulsado y no la de al lado.
    #[test]
    fn en_una_lista_se_mueve_la_que_se_ve() {
        let [a, falta, b, c] = ["/a.mp3", "/falta.mp3", "/b.mp3", "/c.mp3"].map(PathBuf::from);
        let mut s = State::default();
        let hay = [&a, &b, &c].into_iter().enumerate();
        s.musica.indice = Rc::new(Indice {
            por_ruta: hay.map(|(i, r)| (r.clone(), i)).collect(),
            ..Indice::default()
        });
        s.musica.listas = vec![Lista {
            id: 1,
            nombre: "Verano".into(),
            reglas: None,
            rutas: vec![a.clone(), falta.clone(), b.clone(), c.clone()],
        }];
        // «b» es la segunda de las que se ven.
        mover_en(&mut s, 1, 1, 1);
        let rutas = &s.musica.listas[0].rutas;
        assert_eq!(*rutas, [a.clone(), falta.clone(), c.clone(), b.clone()]);
        mover_en(&mut s, 1, 1, -1);
        let rutas = &s.musica.listas[0].rutas;
        assert_eq!(*rutas, [c.clone(), falta.clone(), a.clone(), b.clone()]);
        // Por los extremos no hay a dónde.
        mover_en(&mut s, 1, 0, -1);
        mover_en(&mut s, 1, 2, 1);
        assert_eq!(s.musica.listas[0].rutas, [c, falta, a, b]);
    }

    #[test]
    fn si_una_lista_no_se_puede_guardar_ni_borrar_se_dice_y_se_ve_como_esta() {
        let datos = EnDisco::nuevo("listas-sin-guardar");
        let mut s = State {
            entorno: datos.entorno(),
            ..State::default()
        };
        let lista = |nombre: &str, id| Lista {
            id,
            nombre: nombre.into(),
            reglas: None,
            rutas: vec![],
        };
        guardar(&mut s, lista("Verano", 0));
        assert!(se_dice(&mut s).is_empty());
        let id = s.musica.listas[0].id;

        datos.sin_dejar("INSERT ON musica_lista");
        guardar(&mut s, lista("Invierno", id));
        assert_eq!(se_dice(&mut s), ["Invierno: No se ha podido guardar"]);
        assert_eq!(s.musica.listas[0].nombre, "Verano");
        datos.dejar();

        datos.sin_dejar("DELETE ON musica_lista");
        borrar(&mut s, id);
        assert_eq!(se_dice(&mut s), ["Verano: No se ha podido guardar"]);
        assert_eq!(s.musica.listas[0].nombre, "Verano", "sigue ahí");
        datos.dejar();
        borrar(&mut s, id);
        assert!(se_dice(&mut s).is_empty() && s.musica.listas.is_empty());
    }
}
