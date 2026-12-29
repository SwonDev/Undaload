//! Lo que se hace fuera de la ventana: leer la base, las etiquetas, las carátulas, la onda y la letra.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use undaload_engines::emision::Emision;
use undaload_engines::fallos::HaFallado as _;
use undaload_engines::musica::{Cancion, Etiquetas, Letra, Lista, Oida, Pieza, en_la_nube};
use undaload_engines::onda::{self, Onda};
use undaload_engines::store::Store;
use undaload_engines::taller::{self, Pintar, Taller, Urgencia};
use undaload_reproductor::{Capitulo, Imagen};
use undaload_sources::caratulas::Sin;

use super::etiquetar;
use super::letra::{DeDonde, Letrero};
use super::{
    Guardado, Indice, Musica, agrupadas, ahora_unix, encadenar, guardar_cola, reagrupar,
    taller as su_taller,
};
use crate::biblioteca::{self, Donde};
use crate::caratulas;
use crate::descarga::Acceso;
use crate::estampas::Foto;
use crate::runtime::Evento;
use crate::state::State;

/// Canciones que se leen de una vez: cada tanda se ve en cuanto llega.
const TANDA: usize = 60;
/// Cada cuánto se agrupan las que se van leyendo.
const CADA_POCO: std::time::Duration = std::time::Duration::from_secs(2);
/// Lado de una carátula guardada.
const LADO: u32 = 480;
/// Carátulas que se sacan a la vez.
const A_LA_VEZ: usize = 3;
/// Con qué se guardan las favoritas que aún no han llegado.
const POR_LLEGAR: &str = "favoritas-por-llegar";
/// Un `.lrc` más grande que esto no lo es.
const MAX_LRC: u64 = 1 << 20;
textos! { /// Hasta dónde se baja en una carpeta de la persona.
/// Imágenes de una carpeta que son su carátula.
const PORTADAS: [&str; 8] = [
    "cover",
    "folder",
    "front",
    "portada",
    "caratula",
    t!("carátula"),
    "album",
    "albumart",
]; }

/// Algo que ha acabado.
#[derive(Debug)]
pub enum Noticia {
    /// La canción que se pidió ya se puede leer, o no.
    Sirve(u64, Result<Emision, String>),
    /// El proceso que se fundía ya no se oye.
    Callada(u64),
    /// Es la hora de dormirse.
    Dormir(u64),
    /// Se ha apagado del todo.
    Dormida(u64),
    /// Lo que se recordaba.
    Base(Box<Base>),
    /// Las canciones, tras ponerlas al día, y ya agrupadas.
    Canciones(Vec<Arc<Cancion>>, Box<Indice>),
    /// Las que ya había, agrupadas otra vez, y en qué vuelta se pidió.
    Agrupadas(u64, Box<Indice>),
    /// Lo que dicen unas cuantas, y las que no se dejan leer.
    Leidas(Vec<(Pieza, Option<Etiquetas>)>),
    /// Lo que acompaña a la que suena.
    DeUna(Box<DeUna>),
    /// La onda de una canción.
    Onda(PathBuf, Option<Onda>),
    /// Ya está tocada otra pista de una música escrita.
    Tocada(Box<super::cola::Tema>),
    /// Las listas de la persona.
    Listas(Vec<Lista>),
    /// Se han cambiado, o devuelto, unas etiquetas.
    Etiquetadas(Box<etiquetar::Resultado>),
    /// Lo que decían las que se van a editar.
    ParaEditar(PathBuf, Option<Box<Etiquetas>>),
    /// Se ha leído una lista de fuera: su nombre, sus canciones y cuántas no están.
    Importada(String, Vec<PathBuf>, usize),
    /// Algo de un pódcast o de una emisora.
    Podcast(super::podcast::Llega),
    /// Se ha escrito una lista, o por qué no.
    /// Dónde ha quedado, o cuál no se ha podido guardar y por qué.
    Exportada(Result<PathBuf, (PathBuf, String)>),
}

/// Lo que se recuerda entre una vez y otra.
#[derive(Debug, Default)]
pub struct Base {
    canciones: Vec<Arc<Cancion>>,
    indice: Indice,
    listas: Vec<Lista>,
    cola: Option<String>,
    /// Nada si no se han podido leer, que no es lo mismo que no tener ninguna.
    vueltas: Option<Vec<etiquetar::Hecho>>,
    por_llegar: HashSet<PathBuf>,
}

/// Lo que hay junto a una canción y dentro de ella.
#[derive(Debug)]
pub struct DeUna {
    ruta: PathBuf,
    pieza: Option<Pieza>,
    e: Option<Etiquetas>,
    oida: Option<Oida>,
    letra: Option<(Letra, DeDonde)>,
    onda: Option<Onda>,
    /// Los cortes que dice la hoja CUE de un disco entero en un archivo.
    cortes: Vec<Capitulo>,
}

pub(super) fn base(s: &State) {
    let (almacen, buzon) = (s.entorno.motores().store().clone(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let leida = tokio::task::spawn_blocking(move || {
            let canciones = las_del_almacen(&almacen).unwrap_or_default();
            Base {
                indice: Indice::nuevo(&canciones),
                canciones,
                listas: almacen.listas().unwrap_or_default(),
                cola: almacen.estado_de_musica("cola").ok().flatten(),
                por_llegar: almacen
                    .estado_de_musica(POR_LLEGAR)
                    .ok()
                    .flatten()
                    .and_then(|v| serde_json::from_str(&v).ok())
                    .unwrap_or_default(),
                vueltas: almacen
                    .estado_de_musica("vueltas")
                    .ok()
                    .and_then(|v| v.map_or(Some(Vec::new()), |v| serde_json::from_str(&v).ok())),
            }
        })
        .await
        .unwrap_or_default();
        buzon.enviar(Evento::Musica(Noticia::Base(Box::new(leida))));
    });
}

fn las_del_almacen(almacen: &Store) -> Option<Vec<Arc<Cancion>>> {
    let canciones = almacen.canciones().ok()?;
    Some(canciones.into_iter().map(Arc::new).collect())
}

/// Atiende lo que ha acabado.
pub(crate) fn recibir(s: &mut State, noticia: Noticia) {
    match noticia {
        Noticia::Sirve(numero, emision) => encadenar::recibir_emision(s, numero, emision),
        Noticia::Callada(numero) => encadenar::callar(s, numero),
        Noticia::Dormida(numero) => encadenar::dormida(s, numero),
        Noticia::Dormir(turno) => {
            if matches!(s.musica.dormir, Some(super::Dormir::A(_, suyo)) if suyo == turno) {
                s.musica.dormir = None;
                encadenar::dormirse(s, super::DORMIRSE);
            }
        }
        Noticia::Base(leida) => recibir_base(s, *leida),
        Noticia::Canciones(canciones, indice) => {
            seguir_a_las_movidas(s, &canciones);
            let antes = std::mem::replace(&mut s.musica.fichas, canciones);
            s.entorno.lanzar(async move { drop(antes) });
            leer_favoritas(s);
            agrupadas(s, *indice);
            leer_las_que_faltan(s);
        }
        Noticia::Agrupadas(vuelta, indice) if vuelta == s.musica.vuelta => agrupadas(s, *indice),
        Noticia::Agrupadas(..) => {}
        Noticia::Leidas(leidas) => recibir_leidas(s, leidas),
        Noticia::DeUna(suyo) => recibir_lo_de_una(s, *suyo),
        Noticia::Onda(ruta, onda) => s.musica.onda.poner(&ruta, onda),
        Noticia::Tocada(tema) => crate::visor::documento::llega(s, *tema),
        Noticia::Listas(listas) => s.musica.listas = listas,
        Noticia::Etiquetadas(resultado) => etiquetar::recibir(s, *resultado),
        Noticia::ParaEditar(ruta, e) => etiquetar::recibir_lo_que_decia(s, &ruta, e.map(|e| *e)),
        Noticia::Podcast(llega) => super::podcast::recibir(s, llega),
        Noticia::Importada(nombre, rutas, ajenas) => {
            super::listas::recibir_importada(s, nombre, rutas, ajenas);
        }
        Noticia::Exportada(fin) => super::listas::recibir_exportada(s, fin),
    }
}

fn recibir_base(s: &mut State, leida: Base) {
    let m = &mut s.musica;
    m.fichas = leida.canciones;
    let indice = leida.indice;
    m.listas = leida.listas;
    m.leida = true;
    let vueltas = leida.vueltas;
    m.vueltas = vueltas.clone().unwrap_or_default();
    m.por_llegar.extend(leida.por_llegar);
    // Si ya se ha puesto algo mientras se leía, manda eso.
    if m.cola.vacia()
        && let Some(guardado) = leida
            .cola
            .and_then(|c| serde_json::from_str::<Guardado>(&c).ok())
    {
        m.cola = guardado.cola;
        m.cola.arreglar();
        m.segundo = Some(guardado.segundo)
            .filter(|t| t.is_finite() && *t >= 0.0)
            .unwrap_or_default();
        m.guardada = guardado.guardada;
    }
    agrupadas(s, indice);
    leer_las_que_faltan(s);
    mirar_lo_que_hay(s);
    // Sin saber cuáles se pueden pedir todavía, no se tira ningún original.
    if let (Some(vueltas), Some(carpeta)) = (vueltas, etiquetar::carpeta(s)) {
        s.entorno
            .en_fila(move || etiquetar::limpiar(&carpeta, &vueltas));
    }
}

/// Los audios que hay ahora en la Biblioteca. Los que ya estaban se quedan como estaban.
pub fn llegar(s: &mut State, piezas: Vec<Pieza>) {
    let (almacen, buzon) = (s.entorno.motores().store().clone(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let canciones = tokio::task::spawn_blocking(move || {
            let cambia = almacen.poner_canciones(&piezas, ahora_unix()).ok()?;
            let canciones = cambia.then(|| las_del_almacen(&almacen)).flatten()?;
            let indice = Box::new(Indice::nuevo(&canciones));
            Some((canciones, indice))
        })
        .await
        .ok()
        .flatten();
        if let Some((canciones, indice)) = canciones {
            buzon.enviar(Evento::Musica(Noticia::Canciones(canciones, indice)));
        }
    });
}

/// La música es lo que la Biblioteca tiene por música, está aquí y se puede abrir. La llama ella cuando cambia algo.
pub(crate) fn mirar_lo_que_hay(s: &mut State) {
    if !s.musica.leida || !s.biblioteca.cargada {
        return;
    }
    let (piezas, huella) = lo_que_hay(s);
    if s.musica.miradas != Some(huella) {
        s.musica.miradas = Some(huella);
        llegar(s, piezas);
    }
    if marcar_las_que_llegan(s) {
        guardar_las_que_faltan(s);
    }
    leer_favoritas(s);
}

/// Marca las favoritas que se trajeron de otra app y ya están en la Biblioteca. Dice si había alguna.
pub(super) fn marcar_las_que_llegan(s: &mut State) -> bool {
    if s.musica.por_llegar.is_empty() {
        return false;
    }
    let fichas = s.biblioteca.fichas.iter();
    let llegan: Vec<(i64, PathBuf)> = fichas
        .filter(|f| f.e.tirado == 0 && s.musica.por_llegar.contains(&f.e.ruta))
        .map(|f| (f.e.id, f.e.ruta.clone()))
        .collect();
    if llegan.is_empty() {
        return false;
    }
    // Antes de marcarlas: al marcarlas se vuelve a mirar.
    for (_, ruta) in &llegan {
        s.musica.por_llegar.remove(ruta);
    }
    let ids: Vec<i64> = llegan.iter().map(|(id, _)| *id).collect();
    biblioteca::acciones::poner_favoritos(s, &ids, true);
    leer_favoritas(s);
    true
}

/// Guarda las que se esperan: una carpeta con miles puede acabar de mirarse otro día.
pub(super) fn guardar_las_que_faltan(s: &State) {
    let mut faltan: Vec<&PathBuf> = s.musica.por_llegar.iter().collect();
    faltan.sort_unstable();
    let Ok(texto) = serde_json::to_string(&faltan) else {
        return;
    };
    let almacen = s.entorno.motores().store().clone();
    s.entorno.en_fila(move || {
        let _ = almacen
            .guardar_estado_de_musica(POR_LLEGAR, &texto)
            .ha_fallado("música");
    });
}

/// Las que hay ya son las que se ven: hasta que cambie algo no se miran otra vez.
pub(crate) fn dar_por_miradas(s: &mut State) {
    s.musica.miradas = Some(lo_que_hay(s).1);
}

/// La música que tiene ahora la Biblioteca, y con qué se nota si cambia.
fn lo_que_hay(s: &State) -> (Vec<Pieza>, u64) {
    let filas = biblioteca::filas_por_id(s);
    let mut piezas = Vec::new();
    for f in s.biblioteca.fichas.iter() {
        let e = &f.e;
        let suya = f.l.clase == biblioteca::Clase::Musica && !f.adulta && !e.paquete;
        if !suya || e.tirado != 0 {
            continue;
        }
        let fila = biblioteca::fila_de(&filas, e);
        let esta = matches!(biblioteca::donde(s, fila, e), Donde::Aqui | Donde::EnLaNube);
        if esta && biblioteca::acceso(s, fila, e) == Acceso::Libre {
            piezas.push(Pieza {
                id: e.id,
                ruta: e.ruta.clone(),
                descarga: e.descarga.clone(),
                tamano: e.tamano,
                modificado: e.modificado,
            });
        }
    }
    let mut huella = DefaultHasher::new();
    for p in &piezas {
        (p.id, &p.ruta, &p.descarga, p.tamano, p.modificado).hash(&mut huella);
    }
    let huella = huella.finish();
    (piezas, huella)
}

/// Las favoritas son las de la Biblioteca: aquí solo se copian para ordenar y filtrar con ellas.
pub(super) fn leer_favoritas(s: &mut State) {
    for c in &mut s.musica.fichas {
        let suya = s.biblioteca.ficha(c.pieza.id);
        let favorita = suya.is_some_and(|f| f.e.favorito);
        if c.oida.favorita != favorita {
            Arc::make_mut(c).oida.favorita = favorita;
        }
    }
}

/// Lo que se ha movido o renombrado sigue en la cola y en las listas.
fn seguir_a_las_movidas(s: &mut State, ahora: &[Arc<Cancion>]) {
    let m = &mut s.musica;
    let antes: HashMap<i64, &Path> = m
        .fichas
        .iter()
        .filter(|c| c.pieza.id != 0)
        .map(|c| (c.pieza.id, c.pieza.ruta.as_path()))
        .collect();
    for c in ahora {
        let Some(de) = antes.get(&c.pieza.id).filter(|de| ***de != *c.pieza.ruta) else {
            continue;
        };
        m.cola.mudar(de, &c.pieza.ruta);
        for ruta in m.listas.iter_mut().flat_map(|l| &mut l.rutas) {
            if ruta.as_path() == *de {
                ruta.clone_from(&c.pieza.ruta);
            }
        }
    }
}

/// Lee lo que dicen las canciones nuevas, de tanda en tanda y sin prisa.
fn leer_las_que_faltan(s: &mut State) {
    if s.musica.leyendo {
        return;
    }
    let mut faltan: Vec<Pieza> = Vec::new();
    // Las que se leyeron cuando se miraba menos se leen otra vez; mientras, valen como están.
    let falta = |c: &&Arc<Cancion>| c.e.as_ref().is_none_or(Etiquetas::de_antes);
    for c in s.musica.fichas.iter().filter(falta) {
        let ruta = &c.pieza.ruta;
        if s.musica.ilegibles.contains(ruta) {
            continue;
        }
        faltan.push(c.pieza.clone());
        if faltan.len() == TANDA {
            break;
        }
    }
    if faltan.is_empty() {
        return;
    }
    let Some(taller) = su_taller(s, true) else {
        return;
    };
    s.musica.leyendo = true;
    let (almacen, buzon) = (s.entorno.motores().store().clone(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let leidas = tokio::task::spawn_blocking(move || leer_tanda(&taller, &almacen, faltan))
            .await
            .unwrap_or_default();
        buzon.enviar(Evento::Musica(Noticia::Leidas(leidas)));
    });
}

fn leer_tanda(
    taller: &Taller,
    almacen: &Store,
    faltan: Vec<Pieza>,
) -> Vec<(Pieza, Option<Etiquetas>)> {
    // Se piden todas y luego se esperan: el taller trabaja en varias a la vez.
    let pedidas: Vec<_> = faltan
        .into_iter()
        .map(|p| {
            // Lo que está en la nube se queda con el nombre del archivo hasta que se baje.
            let aqui = !en_la_nube(&p.ruta);
            let doc = aqui.then(|| taller::abrir(taller, &p.ruta).ok()).flatten();
            (p, doc.map(|d| d.cancion(Urgencia::DeFondo)))
        })
        .collect();
    let leidas: Vec<(Pieza, Option<Etiquetas>)> = pedidas
        .into_iter()
        .map(|(p, espera)| {
            let e = espera.and_then(|e| e.esperar().ok());
            (p, e)
        })
        .collect();
    let buenas: Vec<(Pieza, Etiquetas)> = leidas
        .iter()
        .filter_map(|(p, e)| Some((p.clone(), e.clone()?)))
        .collect();
    let _ = almacen.guardar_etiquetas(&buenas).ha_fallado("música");
    leidas
}

fn recibir_leidas(s: &mut State, leidas: Vec<(Pieza, Option<Etiquetas>)>) {
    s.musica.leyendo = false;
    let ninguna = leidas.is_empty();
    for (p, e) in leidas {
        let Some(e) = e else {
            s.musica.ilegibles.insert(p.ruta);
            continue;
        };
        if let Some(i) = s.musica.indice.en(&p.ruta)
            && let Some(c) = s.musica.fichas.get_mut(i).map(Arc::make_mut)
        {
            c.e = Some(Etiquetas { letra: None, ..e });
        }
    }
    if !ninguna {
        leer_las_que_faltan(s);
    }
    // Mientras quedan por leer, cada poco y no con cada tanda.
    let hace_poco = s.musica.agrupada.is_some_and(|a| a.elapsed() < CADA_POCO);
    if !(s.musica.leyendo && hace_poco) {
        reagrupar(s);
    }
}

/// Lo que acompaña a la que suena: qué dice, su letra y su onda. De una a medio bajar, solo lo que dice.
pub(super) fn lo_de_una(s: &mut State, ruta: PathBuf, entera: bool) {
    s.musica.letra = Letrero {
        buscando: true,
        ..Letrero::default()
    };
    if entera {
        s.musica.onda.esperar(&ruta);
    }
    let Some(taller) = su_taller(s, false) else {
        s.musica.letra.buscando = false;
        return;
    };
    let gestor = s.entorno.componentes().cloned();
    let (almacen, buzon) = (s.entorno.motores().store().clone(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let (suya, almacen2) = (ruta.clone(), almacen.clone());
        let leido =
            tokio::task::spawn_blocking(move || leer_lo_de_una(&taller, &almacen2, suya, entera))
                .await;
        let Ok(leido) = leido else { return };
        let falta = leido.onda.is_none() && entera;
        let pieza = leido.pieza.clone();
        let dura = leido.e.as_ref().map_or(0.0, |e| e.duracion);
        buzon.enviar(Evento::Musica(Noticia::DeUna(Box::new(leido))));
        if !falta {
            return;
        }
        let instalar = buzon.clone();
        let hecha = async {
            // Un libro de diez horas no tiene por qué quitarle nada a nadie.
            // Si es lo primero que lo pide, se ve que se descarga y cuánto.
            let avisar = move |c, e| instalar.enviar(Evento::Componente(c, e));
            let ffmpeg = gestor?.asegurar_conversor(&avisar).await.ok()?;
            onda::mirar(&ffmpeg, &ruta, dura < 3_600.0).await.ok()
        }
        .await;
        if let (Some(onda), Some(pieza)) = (hecha.clone(), pieza) {
            let _ = tokio::task::spawn_blocking(move || {
                almacen
                    .guardar_onda(&pieza, &onda, ahora_unix())
                    .ha_fallado("música")
            })
            .await;
        }
        buzon.enviar(Evento::Musica(Noticia::Onda(ruta, hecha)));
    });
}

fn leer_lo_de_una(taller: &Taller, almacen: &Store, ruta: PathBuf, entera: bool) -> DeUna {
    let pieza = Pieza::de(&ruta, None);
    let e = taller::abrir(taller, &ruta)
        .ok()
        .and_then(|d| d.cancion(Urgencia::Ya).esperar().ok());
    let al_lado = letra_al_lado(&ruta).map(|l| (l, DeDonde::AlLado));
    let dentro = || {
        let texto = e.as_ref()?.letra.as_deref()?;
        Some((Letra::leer(texto), DeDonde::Dentro)).filter(|(l, _)| !l.0.is_empty())
    };
    DeUna {
        cortes: super::hoja::al_lado(&ruta, e.as_ref().map_or(0.0, |e| e.duracion)),
        letra: al_lado.or_else(dentro),
        onda: pieza
            .as_ref()
            .filter(|_| entera)
            .and_then(|p| almacen.onda(p).ok().flatten()),
        oida: almacen.oida(&ruta).ok().flatten(),
        pieza,
        e,
        ruta,
    }
}

/// La letra de un `.lrc` que se llama como la canción.
fn letra_al_lado(ruta: &Path) -> Option<Letra> {
    let suya = ["lrc", "LRC"]
        .iter()
        .map(|e| ruta.with_extension(e))
        .find(|r| {
            r.symlink_metadata()
                .is_ok_and(|d| d.is_file() && d.len() <= MAX_LRC)
        })?;
    let texto = undaload_engines::sueltos::en_letras(&std::fs::read(suya).ok()?)?;
    Some(Letra::leer(&texto)).filter(|l| !l.0.is_empty())
}

fn recibir_lo_de_una(s: &mut State, suyo: DeUna) {
    let suena = s
        .viendo
        .as_ref()
        .and_then(crate::reproduccion::Viendo::en_disco);
    if suena.as_deref() != Some(&suyo.ruta) {
        return;
    }
    if s.musica.indice.en(&suyo.ruta).is_none() {
        // No está en la biblioteca: se recuerda mientras suene.
        let pieza = suyo.pieza.clone().unwrap_or_else(|| Pieza {
            ruta: suyo.ruta.clone(),
            ..Pieza::default()
        });
        s.musica.suelta = Some(Cancion {
            pieza,
            e: suyo.e.clone(),
            oida: suyo.oida.unwrap_or_default(),
            ..Cancion::default()
        });
    }
    let n = s.musica.cola.actual().map(|t| t.n);
    if let Some(c) = super::ficha_de_lo_que_suena(s)
        && let Some(e) = &c.e
    {
        let dicho = c.propio.sobre(e);
        s.musica.cola.retocar(|t| {
            if Some(t.n) == n {
                t.decir(&dicho);
            }
        });
        let titulo = s.musica.cola.actual().map(|t| t.titulo.clone());
        if let (Some(v), Some(titulo)) = (&mut s.viendo, titulo) {
            v.titulo = titulo;
        }
        guardar_cola(s);
    }
    if let Some(onda) = suyo.onda {
        s.musica.onda.poner(&suyo.ruta, Some(onda));
    }
    // Los que trae el propio archivo mandan.
    if let Some(v) = s.viendo.as_mut().filter(|v| v.capitulos.len() < 2)
        && !suyo.cortes.is_empty()
    {
        v.capitulos = suyo.cortes;
    }
    let l = &mut s.musica.letra;
    l.buscando = false;
    if let Some((letra, de)) = suyo.letra {
        (l.letra, l.de) = (letra, Some(de));
    }
}

/// Con qué nombre se guarda la carátula de un disco.
pub fn clave_de_caratula(album: &str) -> String {
    caratulas::clave(&format!("musica:{album}"), None)
}

/// El archivo de la carátula de una de la cola, si ya se tiene. Lo ha escrito esta app a partir de los puntos que
/// dibujó el proceso encerrado.
pub(crate) fn archivo_de_caratula(s: &State, ruta: &Path) -> Option<PathBuf> {
    let (album, quien) = s.musica.con_que_caratula(ruta);
    let clave = clave_de_caratula(&album);
    let suena = clave_de_lo_que_suena(s);
    let mut de_rato = s.musica.de_rato.borrow_mut();
    de_rato.take_if(|(suya, _)| Some(&*suya) != suena.as_ref());
    // Con la ventana tapada no la pide nadie más.
    let imagen = s.musica.caratula(&s.caratulas, &album, quien)?;
    let carpeta = caratulas::carpeta(s)?;
    let archivo = caratulas::archivo(&carpeta, &clave);
    if archivo.is_file() {
        return Some(archivo);
    }
    let la_que_suena = suena.as_ref() == Some(&clave);
    if s.preferencias.privada || la_que_suena && s.musica.en_privado {
        if de_rato.is_none() && la_que_suena {
            let bytes = caratulas::escribir(None, &clave, &caratulas::otra_vez(imagen)?)?;
            let suyo = undaload_engines::de_rato::DeRato::con("caratula.jpg", &bytes);
            *de_rato = suyo.ok().map(|suyo| (clave, suyo));
        }
        let suyo = de_rato.as_ref().filter(|_| la_que_suena);
        return suyo.map(|(_, suyo)| suyo.ruta().to_owned());
    }
    // Se sacó con la búsqueda privada puesta, y esto ya no lo es.
    caratulas::escribir(Some(&carpeta), &clave, &caratulas::otra_vez(imagen)?)?;
    archivo.is_file().then_some(archivo)
}

/// Con qué nombre se guarda la carátula de lo que está puesto.
fn clave_de_lo_que_suena(s: &State) -> Option<String> {
    let t = s.musica.cola.actual()?;
    Some(clave_de_caratula(
        &s.musica.con_que_caratula(&t.pieza.ruta).0,
    ))
}

/// La carátula del disco de una canción, para pasarla a puntos. Si aún no está, se pide.
pub(crate) fn foto_de_caratula<'a>(s: &'a State, ruta: &Path) -> Foto<'a> {
    let (album, quien) = s.musica.con_que_caratula(ruta);
    let _ = s.musica.caratula(&s.caratulas, &album, quien);
    let clave = clave_de_caratula(&album);
    if !s.caratulas.conocida(&clave)
        && s.estampas.espera()
        && s.biblioteca.miniaturas.lanzador.is_some()
    {
        return Foto::Espera;
    }
    s.caratulas.foto(&clave)
}

impl Musica {
    /// Con qué nombre se guarda la carátula de una canción, y cuál la lleva dentro: la misma para todo su disco.
    pub(crate) fn con_que_caratula<'a>(&'a self, ruta: &'a Path) -> (String, &'a Path) {
        let album = self.indice.en(ruta).and_then(|i| self.indice.album_de(i));
        match album {
            Some(a) => {
                let quien = self.fichas.get(a.con_caratula);
                (a.clave.clone(), quien.map_or(ruta, |c| &c.pieza.ruta))
            }
            None => (format!("suelta:{}", ruta.display()), ruta),
        }
    }

    /// La carátula de un disco, si ya se puede enseñar. Si no, se pide a la canción que la lleva.
    pub fn caratula<'a>(
        &self,
        todas: &'a caratulas::Caratulas,
        album: &str,
        ruta: &Path,
    ) -> Option<&'a rune::Image> {
        let clave = clave_de_caratula(album);
        if !todas.conocida(&clave) && !self.pedidas.contains(&clave) {
            self.faltan.borrow_mut().insert((clave, ruta.to_owned()));
            return None;
        }
        todas.abierta(&clave)
    }
}

/// Saca las carátulas que han hecho falta al pintar.
pub(super) fn pedir_caratulas(s: &mut State) {
    static TURNO: OnceLock<tokio::sync::Semaphore> = OnceLock::new();
    let todas = &s.caratulas;
    s.musica.pedidas.retain(|c| !todas.conocida(c));
    let faltan = s.musica.faltan.take();
    if faltan.is_empty() {
        return;
    }
    let Some(taller) = su_taller(s, true) else {
        return;
    };
    let carpeta = caratulas::carpeta(s);
    // Con la búsqueda privada, ninguna; y la de lo que se puso con ella, tampoco después.
    let privada = s.preferencias.privada;
    let callada = clave_de_lo_que_suena(s).filter(|_| s.musica.en_privado);
    for (clave, ruta) in faltan {
        let guarda = !privada && callada.as_ref() != Some(&clave);
        if !s.musica.pedidas.insert(clave.clone()) {
            continue;
        }
        let (taller, carpeta, buzon) = (taller.clone(), carpeta.clone(), s.entorno.buzon());
        s.entorno.lanzar(async move {
            let turno = TURNO.get_or_init(|| tokio::sync::Semaphore::new(A_LA_VEZ));
            let _turno = turno.acquire().await;
            let suya = clave.clone();
            let bytes = tokio::task::spawn_blocking(move || {
                sacar_caratula(&taller, (carpeta.as_deref(), guarda), &suya, &ruta)
            })
            .await
            .ok()
            .flatten();
            buzon.enviar(Evento::Caratula(clave, bytes.ok_or(Sin::Ninguna)));
        });
    }
}

/// `guarda`: con la búsqueda privada se usan las que haya, y no se deja ninguna nueva.
fn sacar_caratula(
    taller: &Taller,
    (carpeta, guarda): (Option<&Path>, bool),
    clave: &str,
    ruta: &Path,
) -> Option<Vec<u8>> {
    if let Some(guardada) =
        carpeta.and_then(|c| caratulas::leer_guardada(&caratulas::archivo(c, clave), guarda))
    {
        return Some(guardada);
    }
    let de_dentro = (!en_la_nube(ruta))
        .then(|| taller::abrir(taller, ruta).ok())
        .flatten()
        .and_then(|d| d.caratula(LADO, Urgencia::DeFondo).esperar().ok());
    let lamina = de_dentro.or_else(|| {
        let suya = portada_al_lado(ruta).filter(|r| !en_la_nube(r))?;
        let doc = taller::abrir(taller, &suya).ok()?;
        let m = doc
            .medidas(vec![0], Urgencia::DeFondo)
            .esperar()
            .ok()?
            .pop()??;
        let menor = f64::from(m.ancho.min(m.alto));
        let (w, h) = (menor / f64::from(m.ancho), menor / f64::from(m.alto));
        let que = Pintar {
            zona: [(1.0 - w) / 2.0, (1.0 - h) / 2.0, w, h],
            ..Pintar::entera(0, LADO, LADO)
        };
        doc.pintar(que, Urgencia::DeFondo).esperar().ok()
    })?;
    let (ancho, alto) = lamina.mide();
    let rgb = lamina
        .rgba()?
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|[r, g, b, _]| [*r, *g, *b])
        .collect();
    let carpeta = carpeta.filter(|_| guarda);
    caratulas::escribir(carpeta, clave, &Imagen { ancho, alto, rgb })
}

/// La imagen de la carpeta que hace de carátula.
fn portada_al_lado(ruta: &Path) -> Option<PathBuf> {
    let mut hay: Vec<PathBuf> = std::fs::read_dir(ruta.parent()?)
        .ok()?
        .flatten()
        .take(2_000)
        .map(|e| e.path())
        .filter(|r| {
            r.extension().is_some_and(|e| {
                ["jpg", "jpeg", "png", "webp"]
                    .iter()
                    .any(|x| e.eq_ignore_ascii_case(x))
            })
        })
        .collect();
    hay.sort();
    let se_llama = |r: &PathBuf| {
        let nombre = r
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        PORTADAS.iter().position(|p| nombre == *p)
    };
    let buena = hay
        .iter()
        .filter_map(|r| Some((se_llama(r)?, r)))
        .min_by_key(|(puesto, _)| *puesto)
        .map(|(_, r)| r.clone());
    // Si solo hay una imagen, es ella.
    buena.or_else(|| hay.pop().filter(|_| hay.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::super::Tema;
    use super::*;
    use crate::reproduccion::Viendo;

    /// La carátula de lo que suena en privado, para el Centro de control: va en un temporal que dura lo que el disco,
    /// también después de salir, y en la caché no queda nada.
    #[test]
    fn la_caratula_de_lo_puesto_en_privado_dura_lo_que_el_disco() {
        let raiz = std::env::temp_dir().join(format!("undaload-de-rato-ui-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&raiz);
        let mut s = State {
            entorno: crate::runtime::Entorno::en(&raiz, &raiz.join("Descargas"))
                .expect("carpeta de la prueba"),
            ..State::default()
        };
        let [una, otra] = ["/musica/Una.mp3", "/musica/Otra.mp3"].map(Path::new);
        for (i, ruta) in [una, otra].into_iter().enumerate() {
            let clave = clave_de_caratula(&s.musica.con_que_caratula(ruta).0);
            let imagen = Imagen {
                ancho: 64,
                alto: 64,
                rgb: [90 * i as u8, 90, 120].repeat(64 * 64),
            };
            s.caratulas.poner_de_muestra(&clave, Some(&imagen));
        }
        let tema = |ruta: &Path| {
            Tema::suelto(Pieza {
                ruta: ruta.to_owned(),
                ..Pieza::default()
            })
        };
        let carpeta = caratulas::carpeta(&s).expect("hay ajustes");
        let guardadas = || std::fs::read_dir(&carpeta).map_or(0, |d| d.flatten().count());

        s.preferencias.privada = true;
        s.musica.en_privado = true;
        s.musica.cola.poner(vec![tema(una), tema(otra)], 0);
        assert_eq!(archivo_de_caratula(&s, otra), None, "esa no suena");
        let suya = archivo_de_caratula(&s, una).expect("la tiene");
        assert!(suya.is_file() && !suya.starts_with(&carpeta));

        s.preferencias.privada = false;
        assert_eq!(
            archivo_de_caratula(&s, una),
            Some(suya.clone()),
            "sigue la misma"
        );
        assert!(suya.is_file());
        s.musica.cola.avanzar(false).expect("hay otra");
        let segunda = archivo_de_caratula(&s, otra).expect("la tiene");
        assert!(segunda.is_file() && !suya.exists(), "se va con su disco");
        assert_eq!(guardadas(), 0);

        let mut v = Viendo::nuevo(7, "suyo:/x", 0, otra);
        v.tema = s.musica.cola.actual().map(|t| t.n);
        s.viendo = Some(v);
        crate::reproduccion::cerrar(&mut s);
        assert!(!segunda.exists(), "se va al dejar de sonar");

        // Puesta otra vez, ya fuera de lo privado, se guarda como siempre.
        s.musica.en_privado = false;
        let normal = archivo_de_caratula(&s, otra).expect("la tiene");
        assert!(normal.starts_with(&carpeta) && normal.is_file());
        assert_eq!(guardadas(), 1);
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn la_letra_y_la_portada_de_al_lado_se_encuentran() {
        let b = std::env::temp_dir().join(format!("undaload-al-lado-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        std::fs::create_dir_all(&b).expect("carpeta");
        let cancion = b.join("Uno.mp3");
        assert!(letra_al_lado(&cancion).is_none() && portada_al_lado(&cancion).is_none());
        std::fs::write(b.join("Uno.lrc"), b"[00:01.00]Coraz\xf3n").expect("letra");
        assert_eq!(letra_al_lado(&cancion).expect("está").0[0].texto, "Corazón");
        std::fs::write(b.join("foto.jpg"), "x").expect("foto");
        assert_eq!(portada_al_lado(&cancion), Some(b.join("foto.jpg")));
        std::fs::write(b.join("otra.png"), "x").expect("otra");
        assert_eq!(portada_al_lado(&cancion), None, "no se adivina cuál es");
        std::fs::write(b.join("Folder.JPG"), "x").expect("la buena");
        assert_eq!(portada_al_lado(&cancion), Some(b.join("Folder.JPG")));
        std::fs::remove_dir_all(b).expect("limpia");
    }
}
