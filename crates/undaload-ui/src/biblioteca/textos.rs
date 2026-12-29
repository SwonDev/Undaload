//! Buscar por lo que dicen los libros y los documentos. Se leen de fondo, de uno en uno y en el taller encerrado; lo
//! leído se queda en este Mac, en un índice que se puede tirar y volver a hacer.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use undaload_engines::taller::lectura::{Bloque, Lectura, Libro};
use undaload_engines::taller::{self, Clase as Especie, Limites, Taller, Urgencia};
use undaload_engines::textos::{Hallado, Textos, Trozo};

use super::{Clase, Ficha, Noticia, Sitio, acceso, fila_de, filas_por_id};
use crate::descarga::Acceso;
use crate::perezosa::Perezosa;
use crate::runtime::{Buzon, Evento};
use crate::state::State;

/// Entre uno y el siguiente: leer una biblioteca entera no puede notarse.
const DESCANSO: Duration = Duration::from_millis(250);
/// Páginas de un PDF y letras de un documento que se leen.
const PAGINAS: u32 = 3_000;
const LETRAS: usize = 12_000_000;
/// Letras de cada trozo: los de un libro no tienen páginas.
const DE_UN_TROZO: usize = 3_000;
/// Documentos que se enseñan de una búsqueda.
const HALLADOS: usize = 100;

/// Lo que se lleva entre manos.
#[derive(Debug, Default)]
pub struct Leyendo {
    /// El índice, cuando se ha abierto.
    indice: Option<Arc<Perezosa<Textos>>>,
    /// La tanda que vale: al cambiar, la de antes lo deja.
    tanda: Arc<AtomicU64>,
    /// Los que se están leyendo, para no empezar otra vez con los mismos.
    puestos: HashSet<(i64, i64)>,
    /// Los que faltan por leer.
    pub faltan: usize,
    /// Lo último que se ha preguntado, y lo que ha salido.
    pub(crate) pedido: String,
    pub hallados: Vec<Hallado>,
    /// Se están viendo en lugar de la rejilla.
    pub viendo: bool,
}

/// Uno por leer.
#[derive(Clone, Debug)]
struct PorLeer {
    id: i64,
    ruta: PathBuf,
    modificado: i64,
    tamano: u64,
}

/// ¿Es de lo que se lee por dentro?
fn se_lee(f: &Ficha) -> bool {
    matches!(f.l.clase, Clase::Libros | Clase::Documentos)
        && !f.e.paquete
        && !f.e.en_nube
        && !f.e.falta
        && f.e.tirado == 0
}

/// Lee los que falten, si no se está en ello ya. Se llama cada vez que cambia la Biblioteca.
pub(super) fn seguir(s: &mut State) {
    if !s.preferencias.leer_por_dentro {
        return;
    }
    let Some(lanzador) = s.biblioteca.miniaturas.lanzador.clone() else {
        return;
    };
    let indice = el_indice(s);
    let filas = filas_por_id(s);
    let hay: Vec<PorLeer> = s
        .biblioteca
        .fichas
        .iter()
        .filter(|f| se_lee(f) && acceso(s, fila_de(&filas, &f.e), &f.e) == Acceso::Libre)
        .map(|f| PorLeer {
            id: f.e.id,
            ruta: f.e.ruta.clone(),
            modificado: f.e.modificado,
            tamano: f.e.tamano,
        })
        .collect();
    let puestos: HashSet<(i64, i64)> = hay.iter().map(|p| (p.id, p.modificado)).collect();
    let suyo = &mut s.biblioteca.textos;
    if suyo.puestos == puestos {
        return;
    }
    suyo.puestos = puestos;
    let tanda = suyo.tanda.fetch_add(1, Ordering::Relaxed) + 1;
    let (vale, buzon) = (Arc::clone(&suyo.tanda), s.entorno.buzon());
    let hilo = std::thread::Builder::new()
        .name("textos".into())
        .spawn(move || {
            let Some(indice) = indice.usar() else { return };
            let sigue = || vale.load(Ordering::Relaxed) == tanda;
            let taller = Taller::nuevo(
                lanzador,
                Limites {
                    de_fondo: true,
                    ..Limites::default()
                },
            );
            leer_todos(&indice, &hay, &buzon, sigue, |ruta| {
                std::thread::sleep(DESCANSO);
                leer(&taller, ruta)
            });
        });
    if let Err(e) = hilo {
        undaload_sistema::diario::anotar("textos", e);
    }
}

/// El índice. Lo abre quien lo usa.
pub(crate) fn el_indice(s: &mut State) -> Arc<Perezosa<Textos>> {
    let ruta = || s.entorno.junto_a_ajustes("textos.db");
    let nuevo = || {
        Perezosa::nueva("textos", ruta(), |ruta| match ruta {
            Some(ruta) => Textos::abrir(ruta),
            None => Textos::en_memoria(),
        })
    };
    Arc::clone(s.biblioteca.textos.indice.get_or_insert_with(nuevo))
}

fn leer_todos(
    indice: &Textos,
    hay: &[PorLeer],
    buzon: &Buzon,
    sigue: impl Fn() -> bool,
    leer: impl Fn(&Path) -> Vec<Trozo>,
) {
    let dicho = |e| undaload_sistema::diario::anotar("textos", e);
    let ids: HashSet<i64> = hay.iter().map(|p| p.id).collect();
    if let Err(e) = indice.dejar_solo(&ids) {
        return dicho(e);
    }
    let nuevos: Vec<&PorLeer> = hay
        .iter()
        .filter(|p| !indice.al_dia(p.id, p.modificado, p.tamano).unwrap_or(false))
        .collect();
    for (n, p) in nuevos.iter().enumerate() {
        if !sigue() {
            return;
        }
        let faltan = nuevos.len() - n;
        buzon.enviar(Evento::Biblioteca(Noticia::PorLeer(faltan)));
        let trozos = leer(&p.ruta);
        // Lo que no se deja leer se apunta también: intentarlo cada vez que se abre la app no lo arregla.
        if let Err(e) = indice.guardar(p.id, p.modificado, p.tamano, &trozos) {
            return dicho(e);
        }
    }
    if sigue() {
        buzon.enviar(Evento::Biblioteca(Noticia::PorLeer(0)));
    }
}

/// Lo que dice uno, por páginas o por partes. Nada si no se puede leer o no lleva texto.
fn leer(taller: &Taller, ruta: &Path) -> Vec<Trozo> {
    let Ok(doc) = taller::abrir(taller, ruta) else {
        return Vec::new();
    };
    match doc.indice().esperar() {
        Ok(i) if i.clase == Especie::Pdf => {
            let mut letras = 0;
            (0..i.paginas.min(PAGINAS))
                .map_while(|sitio| {
                    let texto = doc
                        .pagina_pdf(sitio, Urgencia::DeFondo)
                        .esperar()
                        .ok()?
                        .texto;
                    letras += texto.len();
                    (letras <= LETRAS).then_some(Trozo { sitio, texto })
                })
                .filter(|t| !t.texto.trim().is_empty())
                .collect()
        }
        _ => {
            let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
            doc.lectura(&nombre)
                .esperar()
                .map(|l| de_la_lectura(&l))
                .unwrap_or_default()
        }
    }
}

fn de_la_lectura(l: &Lectura) -> Vec<Trozo> {
    match l {
        Lectura::Libro(libro) => de_un_libro(libro),
        // Un programa no es algo que se recuerde por una frase.
        Lectura::Texto(t) if t.lengua.is_none() => partir(0, t.contenido.lines()),
        _ => Vec::new(),
    }
}

fn de_un_libro(libro: &Libro) -> Vec<Trozo> {
    let mut letras = 0;
    (0..)
        .zip(&libro.capitulos)
        .take_while(|(_, c)| {
            letras += c.bloques.iter().map(Bloque::letras).sum::<usize>();
            letras <= LETRAS
        })
        .flat_map(|(sitio, c)| {
            partir(
                sitio,
                c.bloques.iter().flat_map(|b| match b {
                    Bloque::Parrafo(p) => vec![p.texto.as_str()],
                    Bloque::Tabla(filas) => {
                        filas.iter().flatten().map(|c| c.texto.as_str()).collect()
                    }
                    Bloque::Imagen { .. } | Bloque::Raya | Bloque::Medio(_) => Vec::new(),
                }),
            )
        })
        .collect()
}

/// Junta párrafos hasta hacer un trozo, sin partir ninguno.
fn partir<'a>(sitio: u32, parrafos: impl Iterator<Item = &'a str>) -> Vec<Trozo> {
    let mut trozos: Vec<Trozo> = Vec::new();
    for p in parrafos.map(str::trim).filter(|p| !p.is_empty()) {
        match trozos.last_mut() {
            Some(t) if t.texto.len() + p.len() <= DE_UN_TROZO => {
                t.texto.push('\n');
                t.texto.push_str(p);
            }
            _ => trozos.push(Trozo {
                sitio,
                texto: p.to_owned(),
            }),
        }
    }
    trozos
}

/// Ha cambiado lo escrito en el buscador de la Biblioteca.
pub(super) fn buscar(s: &mut State) {
    let texto = s.biblioteca.buscar.text.trim().to_owned();
    // «de los 80 sin ver» pregunta por los archivos, no por lo que dicen.
    let condiciones = super::consulta::Consulta::leer(&texto).con_condiciones();
    let suyo = &mut s.biblioteca.textos;
    if suyo.pedido == texto {
        return;
    }
    suyo.pedido.clone_from(&texto);
    if condiciones || texto.is_empty() {
        suyo.hallados.clear();
        suyo.viendo = false;
        s.recuerdos.biblioteca = crate::recuerdos::Buscado::default();
        return;
    }
    if let Some(indice) = suyo.indice.clone() {
        let buzon = s.entorno.buzon();
        let texto_fts = texto.clone();
        s.entorno.runtime.spawn_blocking(move || {
            let hallados = indice.usar().map(|i| i.buscar(&texto_fts, HALLADOS));
            let hallados = hallados.unwrap_or_else(|| Ok(Vec::new()));
            let hallados = hallados.unwrap_or_else(|e| {
                undaload_sistema::diario::anotar("textos", e);
                Vec::new()
            });
            buzon.enviar(Evento::Biblioteca(Noticia::Hallados(texto_fts, hallados)));
        });
    } else {
        suyo.hallados.clear();
    }
    // En Adultos solo sale lo de adultos, que en lo otro no está.
    if s.biblioteca.sitio == Sitio::Adultos {
        s.recuerdos.biblioteca = crate::recuerdos::Buscado::default();
    } else {
        crate::recuerdos::buscar(s, crate::recuerdos::Origen::Biblioteca, &texto);
    }
}

/// Ha contestado el índice. Si entretanto se ha escrito otra cosa, ya no vale.
pub(super) fn recibir(s: &mut State, texto: &str, hallados: Vec<Hallado>) {
    if s.biblioteca.textos.pedido == texto {
        s.biblioteca.textos.hallados = hallados;
    }
}

/// Dónde más sale, en lo de donde se está: los documentos que lo dicen con otras palabras, los subtítulos y las fotos.
pub fn salen_ademas(s: &State) -> Vec<crate::recuerdos::Sale> {
    let b = &s.biblioteca;
    let suyo = &s.recuerdos.biblioteca;
    if suyo.texto != b.textos.pedido || suyo.hallados.is_empty() {
        return Vec::new();
    }
    let aqui = |id: i64| match &b.sitio {
        Sitio::Todo => true,
        Sitio::Clase(c) => b.ficha(id).is_some_and(|f| f.l.clase == *c),
        _ => false,
    };
    let ya: HashSet<i64> = a_la_vista(s).into_iter().map(|(f, _)| f.e.id).collect();
    let mut salen = crate::recuerdos::se_ensena(s, &suyo.texto, &suyo.hallados);
    salen.retain(|h| h.elemento.is_some_and(|id| aqui(id) && !ya.contains(&id)));
    salen
}

/// Los hallados que se pueden enseñar donde se está.
pub fn a_la_vista(s: &State) -> Vec<(&Ficha, &Hallado)> {
    let b = &s.biblioteca;
    let aqui = |f: &Ficha| match &b.sitio {
        Sitio::Todo => f.con_lo_demas(b.sale),
        Sitio::Clase(c) => f.con_lo_demas(b.sale) && f.l.clase == *c,
        Sitio::Adultos => f.adulta,
        _ => false,
    };
    b.textos
        .hallados
        .iter()
        .filter_map(|h| Some((b.ficha(h.elemento)?, h)))
        .filter(|(f, _)| f.e.tirado == 0 && aqui(f))
        .collect()
}

/// Enseña los que lo dicen dentro, o vuelve a los que se llaman así.
pub fn alternar(s: &mut State) {
    let suyo = &mut s.biblioteca.textos;
    suyo.viendo = !suyo.viendo;
}

/// Abre uno por donde está lo que se busca.
pub fn abrir(s: &mut State, id: i64, sitio: u32, tx: &mut rune::Tx) {
    let Some(ruta) = s.biblioteca.ficha(id).map(|f| f.e.ruta.clone()) else {
        return;
    };
    s.visor.por_buscar = Some((ruta, s.biblioteca.textos.pedido.clone(), sitio));
    super::acciones::abrir(s, &[id], tx);
}

/// Lo enciende o lo apaga. Apagado no queda nada de lo leído.
pub fn encender(s: &mut State, si: bool) {
    crate::runtime::preferir(s, |p| p.leer_por_dentro = si);
    if let Some(obrero) = &s.biblioteca.obrero {
        obrero.fotos(si);
    }
    if si {
        seguir(s);
        crate::recuerdos::poner_al_dia_ya(s);
        return;
    }
    crate::recuerdos::vaciar(s);
    let indice = el_indice(s);
    let suyo = &mut s.biblioteca.textos;
    suyo.tanda.fetch_add(1, Ordering::Relaxed);
    suyo.puestos.clear();
    suyo.hallados.clear();
    (suyo.faltan, suyo.viendo) = (0, false);
    s.entorno.en_fila(move || {
        if let Some(Err(e)) = indice.usar().map(|i| i.vaciar()) {
            undaload_sistema::diario::anotar("textos", e);
        }
    });
}

#[cfg(test)]
mod pruebas;
