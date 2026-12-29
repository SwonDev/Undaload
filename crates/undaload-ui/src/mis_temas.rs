//! Los temas de la persona: cada uno es un archivo de su carpeta de datos. Se ponen, se quitan, se abren de otro y se
//! pasan. Los de serie son código y no se tocan desde aquí.
//!
//! Poner uno no pregunta: se ve y se puede deshacer.

use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rune::Tx;
use undaload_engines::de_paso::escribir_entero;
use undaload_engines::fallos;

use crate::apariencia::Cual;
use crate::errores::{Aviso, Lleva, Sujeto};
use crate::runtime;
use crate::state::{State, Tono};
use crate::temas::Identidad;
use crate::temas::suyo::{EXTENSION, No, TOPE, TemaSuyo, nombre_libre};

/// Dónde están, dentro de la carpeta de datos.
const CARPETA: &str = "temas";
/// Más no se leen: la lista de Ajustes dejaría de servir.
pub const MAXIMO: usize = 60;
/// Con qué empieza lo guardado en los ajustes si es uno de la persona.
const SUYO: &str = "suyo-";

/// Lo que puede pasar entre un tema y el siguiente para que se cuente como seguir probando.
const PROBANDO: Duration = Duration::from_secs(10 * 60);

/// Los que tiene y cómo volver de lo último que se ha hecho con ellos.
#[derive(Clone, Debug, Default)]
pub struct MisTemas {
    pub todos: Vec<Arc<TemaSuyo>>,
    antes: Option<Antes>,
}

/// Lo de antes del último cambio.
#[derive(Clone, Debug)]
struct Antes {
    /// El que llevaba. Probando varios seguidos, el de antes del primero.
    puesto: Cual,
    /// El que se acaba de añadir: al volver, se va.
    nuevo: Option<String>,
    /// El que se acaba de quitar o de cambiar: al volver, está como estaba.
    era: Option<Arc<TemaSuyo>>,
    cuando: Instant,
}

impl MisTemas {
    /// Con esos, sin leer nada: para el visor.
    pub(crate) fn con(todos: Vec<Arc<TemaSuyo>>) -> Self {
        Self { todos, antes: None }
    }

    /// Los de esa carpeta, por su nombre. Uno roto no impide leer los demás.
    pub fn leer(datos: &Path) -> Self {
        let mut todos: Vec<Arc<TemaSuyo>> = std::fs::read_dir(datos.join(CARPETA))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|r| es_tema(r))
            .filter_map(|r| {
                let id = r.file_stem()?.to_str().filter(|id| vale_de_id(id))?;
                match de_archivo(id, &r) {
                    Ok(t) => Some(Arc::new(t)),
                    Err(motivo) => {
                        undaload_sistema::diario::anotar("temas", &motivo);
                        None
                    }
                }
            })
            .take(MAXIMO)
            .collect();
        ordenar(&mut todos);
        Self { todos, antes: None }
    }

    /// El guardado en los ajustes con ese identificador, sea de serie o suyo.
    pub fn de_id(&self, id: &str) -> Option<Cual> {
        if let Some(suyo) = id.strip_prefix(SUYO) {
            return self
                .todos
                .iter()
                .find(|t| t.id == suyo)
                .map(|t| Cual::Suyo(Arc::clone(t)));
        }
        Identidad::de_id(id).map(Cual::DeSerie)
    }

    /// Todos, para llevarlos a otro Mac: con qué se guarda cada uno y su archivo.
    pub fn para_llevar(&self) -> Vec<(String, String)> {
        let uno = |t: &Arc<TemaSuyo>| (id_de(&Cual::Suyo(Arc::clone(t))), t.escribir());
        self.todos.iter().map(uno).collect()
    }

    pub fn uno(&self, id: &str) -> Option<&Arc<TemaSuyo>> {
        self.todos.iter().find(|t| t.id == id)
    }
}

/// Con qué se guarda en los ajustes.
pub fn id_de(cual: &Cual) -> String {
    match cual {
        Cual::DeSerie(i) => i.id().to_owned(),
        Cual::Suyo(t) => format!("{SUYO}{}", t.id),
    }
}

fn es_ese(cual: &Cual, id: &str) -> bool {
    matches!(cual, Cual::Suyo(t) if t.id == id)
}

/// ¿Lo que hay en los ajustes es uno suyo, esté o no?
pub fn es_suyo(id: &str) -> bool {
    id.strip_prefix(SUYO).is_some_and(vale_de_id)
}

fn ordenar(temas: &mut [Arc<TemaSuyo>]) {
    temas.sort_by_cached_key(|t| (crate::formato::llano(&t.nombre), t.id.clone()));
}

/// ¿Es un tema, por cómo acaba?
pub fn es_tema(ruta: &Path) -> bool {
    ruta.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION))
}

/// Un identificador es el nombre de un archivo: letras, cifras y guiones.
fn vale_de_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn id_nuevo(nombre: &str, hay: &[Arc<TemaSuyo>]) -> String {
    let llano: String = crate::formato::llano(nombre)
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .take(40)
        .collect();
    let base = llano.trim_matches('-');
    let base = if base.is_empty() { "tema" } else { base };
    let libre = |id: &str| hay.iter().all(|t| t.id != id);
    std::iter::once(base.to_owned())
        .chain((2..).map(|n| format!("{base}-{n}")))
        .find(|id| libre(id))
        .expect("no hay infinitos temas")
}

fn de_archivo(id: &str, ruta: &Path) -> Result<TemaSuyo, String> {
    let causa = |e: std::io::Error| fallos::causa(&e);
    let datos = ruta.symlink_metadata().map_err(causa)?;
    if !datos.is_file() || datos.len() > TOPE {
        return Err(No::NoSeEntiende(String::new()).to_string());
    }
    let mut texto = String::new();
    std::fs::File::open(ruta)
        .and_then(|a| a.take(TOPE).read_to_string(&mut texto))
        .map_err(|_| No::NoSeEntiende(String::new()).to_string())?;
    TemaSuyo::leer(id, &texto).map_err(|e| e.to_string())
}

fn sitio(s: &State, id: &str) -> Option<PathBuf> {
    let (datos, _) = s.entorno.donde_vive()?;
    Some(datos.join(CARPETA).join(format!("{id}.{EXTENSION}")))
}

/// Lo deja en el disco, detrás de la ventana: ya se ve, y si no cabe se dice. Sin carpeta de datos, como en las capturas, se queda en
/// la memoria.
fn guardar(s: &State, t: &TemaSuyo) {
    let Some(ruta) = sitio(s, &t.id) else {
        return;
    };
    let (t, nombre) = (t.clone(), t.nombre.clone());
    let hacer = move || {
        if let Some(carpeta) = ruta.parent() {
            std::fs::create_dir_all(carpeta).map_err(|e| fallos::causa(&e))?;
        }
        escribir(&ruta, &t)
    };
    s.entorno.en_fila_y(hacer, move |s, hecho| {
        if let Err(motivo) = hecho {
            s.avisar(Tono::Mal(Sujeto::llamado(&nombre)), motivo);
        }
    });
}

fn escribir(ruta: &Path, t: &TemaSuyo) -> Result<(), String> {
    escribir_entero(ruta, "tema", |mut a| {
        a.write_all(t.escribir().as_bytes())
            .and_then(|()| a.sync_all())
            .map_err(|e| fallos::causa(&e))
    })
}

fn borrar(s: &State, id: &str) {
    if let Some(ruta) = sitio(s, id) {
        s.entorno.en_fila(move || {
            let _ = std::fs::remove_file(ruta);
        });
    }
}

fn ponerse(s: &mut State, cual: Cual) {
    let id = id_de(&cual);
    s.apariencia.poner(cual);
    runtime::preferir(s, |p| p.identidad = id);
}

fn avisar(s: &mut State, texto: String) {
    s.poner_aviso(Aviso {
        texto,
        detalle: String::new(),
        tono: Tono::Bien,
        hasta: None,
        lleva: Some(Lleva::VolverDelTema),
    });
}

/// Añade uno y se lo pone. Si otro se llama igual, este lleva un número.
pub fn anadir(s: &mut State, mut t: TemaSuyo) -> Result<Arc<TemaSuyo>, String> {
    if s.mis_temas.todos.len() >= MAXIMO {
        return Err(tf!("Ya tienes {MAXIMO} temas: quita alguno antes"));
    }
    t.nombre = libre(s, &t.nombre);
    t.id = id_nuevo(&t.nombre, &s.mis_temas.todos);
    guardar(s, &t);
    let t = Arc::new(t);
    s.mis_temas.antes = Some(Antes {
        puesto: antes_de_probar(s),
        nuevo: Some(t.id.clone()),
        era: None,
        cuando: Instant::now(),
    });
    s.mis_temas.todos.push(Arc::clone(&t));
    ordenar(&mut s.mis_temas.todos);
    ponerse(s, Cual::Suyo(Arc::clone(&t)));
    avisar(s, tf!("Tienes puesto «{}»", t.nombre));
    Ok(t)
}

/// A cuál se vuelve si se añade otro ahora. Quien lleva puesto el último que ha añadido sigue probando: «Deshacer» le
/// devuelve el que tenía al empezar, no el penúltimo.
fn antes_de_probar(s: &State) -> Cual {
    let puesto = s.apariencia.cual();
    let sigue = |a: &&Antes| {
        let el_ultimo = a.nuevo.as_deref().is_some_and(|id| es_ese(puesto, id));
        el_ultimo && a.cuando.elapsed() < PROBANDO
    };
    let antes = s.mis_temas.antes.as_ref().filter(sigue);
    antes.map_or(puesto, |a| &a.puesto).clone()
}

/// Se pone uno de los que ya tiene.
pub fn elegir(s: &mut State, id: &str) {
    if let Some(t) = s.mis_temas.uno(id).cloned() {
        ponerse(s, Cual::Suyo(t));
    }
}

/// Lo cambia sin que deje de ser el mismo: su nombre, un color o un mando.
pub fn cambiar(s: &mut State, nuevo: TemaSuyo) -> Result<(), String> {
    let Some(i) = s.mis_temas.todos.iter().position(|t| t.id == nuevo.id) else {
        return Err(t!("Ese tema ya no está").to_owned());
    };
    guardar(s, &nuevo);
    let nuevo = Arc::new(nuevo);
    let era = std::mem::replace(&mut s.mis_temas.todos[i], Arc::clone(&nuevo));
    let puesto = s.apariencia.cual().clone();
    ordenar(&mut s.mis_temas.todos);
    if es_ese(&puesto, &era.id) {
        s.apariencia.poner(Cual::Suyo(nuevo));
    }
    s.mis_temas.antes = Some(Antes {
        puesto,
        nuevo: None,
        era: Some(era),
        cuando: Instant::now(),
    });
    Ok(())
}

/// Como [`cambiar`], cuando no lo ha hecho con la mano: se le cuenta y se puede deshacer. Dice cómo se ha quedado llamando.
pub fn cambiar_hablando(s: &mut State, mut nuevo: TemaSuyo) -> Result<String, String> {
    let otros = s.mis_temas.todos.iter().filter(|t| t.id != nuevo.id);
    let otros = otros.map(|t| t.nombre.as_str());
    nuevo.nombre = nombre_libre(
        &nuevo.nombre,
        otros.chain(Identidad::TODAS.map(Identidad::nombre)),
    );
    let nombre = nuevo.nombre.clone();
    cambiar(s, nuevo)?;
    avisar(s, tf!("«{nombre}» cambiado"));
    Ok(nombre)
}

/// Se pone ese, y se le cuenta.
pub fn poner_hablando(s: &mut State, cual: Cual) {
    s.mis_temas.antes = Some(Antes {
        puesto: s.apariencia.cual().clone(),
        nuevo: None,
        era: None,
        cuando: Instant::now(),
    });
    avisar(s, tf!("Tienes puesto «{}»", cual.nombre()));
    ponerse(s, cual);
}

/// ¿Hay algo que deshacer?
pub fn se_puede_volver(s: &State) -> bool {
    s.mis_temas.antes.is_some()
}

/// Lo quita. Si es el que tiene puesto, vuelve Marea.
pub fn quitar(s: &mut State, id: &str) {
    let Some(i) = s.mis_temas.todos.iter().position(|t| t.id == id) else {
        return;
    };
    let era = s.mis_temas.todos.remove(i);
    let puesto = s.apariencia.cual().clone();
    borrar(s, id);
    if es_ese(&puesto, id) {
        ponerse(s, Cual::default());
    }
    let nombre = era.nombre.clone();
    s.mis_temas.antes = Some(Antes {
        puesto,
        nuevo: None,
        era: Some(era),
        cuando: Instant::now(),
    });
    avisar(s, tf!("«{nombre}» quitado"));
}

/// Deshace lo último: el que se añadió se va, lo que se quitó o se cambió vuelve, y se pone el que había. Si se estaban
/// probando varios, los de en medio se quedan en su lista: nadie ha dicho que se tiren.
pub fn volver(s: &mut State) {
    let Some(a) = s.mis_temas.antes.take() else {
        return;
    };
    // «Ya lo tienes puesto», que esperaba detrás, ha dejado de ser verdad.
    s.avisos_detras.retain(|a| a.lleva != Some(Lleva::Charla));
    if let Some(id) = a.nuevo {
        s.mis_temas.todos.retain(|t| t.id != id);
        borrar(s, &id);
    }
    if let Some(era) = a.era {
        guardar(s, &era);
        s.mis_temas.todos.retain(|t| t.id != era.id);
        s.mis_temas.todos.push(era);
        ordenar(&mut s.mis_temas.todos);
    }
    ponerse(s, a.puesto);
}

/// Han llegado archivos de tema, del Finder o soltados. Dice los que no lo son.
pub fn atender(s: &mut State, rutas: &[PathBuf]) -> Vec<PathBuf> {
    let (suyos, resto): (Vec<PathBuf>, Vec<PathBuf>) =
        rutas.iter().cloned().partition(|r| es_tema(r));
    // Uno detrás de otro solo se vería el último, y «Deshacer» volvería de uno: se abre el primero.
    if let Some(ruta) = suyos.first() {
        abrir(s, ruta);
    }
    resto
}

fn abrir(s: &mut State, ruta: &Path) {
    let hecho = de_archivo("", ruta).and_then(|t| {
        // Si ya lo tiene, se pone el que tiene.
        match igual(s, &t) {
            Some(id) => {
                elegir(s, &id);
                Ok(())
            }
            None => anadir(s, t).map(|_| ()),
        }
    });
    if let Err(motivo) = hecho {
        s.avisar(Tono::Mal(Sujeto::archivo(ruta)), motivo);
    }
}

/// Suma los que vienen de otro Mac, sin ponerse ninguno, y dice con qué se guarda aquí el que allí llevaba puesto. Los que
/// ya tiene no se repiten, y lo que no se entienda no llega.
pub fn traer(s: &mut State, temas: &[(String, String)], puesto: &str) -> Option<String> {
    let mut aqui = None;
    for (id, texto) in temas {
        if texto.len() as u64 > TOPE {
            continue;
        }
        let Ok(mut t) = TemaSuyo::leer("", texto) else {
            continue;
        };
        let suyo = match igual(s, &t) {
            Some(suyo) => suyo,
            None if s.mis_temas.todos.len() < MAXIMO => {
                t.nombre = libre(s, &t.nombre);
                t.id = id_nuevo(&t.nombre, &s.mis_temas.todos);
                guardar(s, &t);
                let suyo = t.id.clone();
                s.mis_temas.todos.push(Arc::new(t));
                suyo
            }
            None => continue,
        };
        if id == puesto {
            aqui = Some(format!("{SUYO}{suyo}"));
        }
    }
    ordenar(&mut s.mis_temas.todos);
    aqui
}

/// El que ya tiene con ese nombre y esos colores.
fn igual(s: &State, t: &TemaSuyo) -> Option<String> {
    let suyos = &mut s.mis_temas.todos.iter();
    suyos
        .find(|x| x.nombre == t.nombre && x.siete == t.siete && x.mandos == t.mandos)
        .map(|x| x.id.clone())
}

fn libre(s: &State, nombre: &str) -> String {
    let hay = s.mis_temas.todos.iter().map(|t| t.nombre.as_str());
    nombre_libre(nombre, hay.chain(Identidad::TODAS.map(Identidad::nombre)))
}

/// Guarda una copia para pasársela a otro.
pub fn compartir(s: &mut State, id: &str, tx: &mut Tx) {
    let Some(t) = s.mis_temas.uno(id).cloned() else {
        return;
    };
    let opciones = rune::FileDialogOptions {
        file_name: Some(format!("{}.{EXTENSION}", t.nombre.replace(['/', ':'], "-"))),
        ..rune::FileDialogOptions::default()
    };
    tx.save_file(opciones, move |s: &mut State, elegido, _| match elegido {
        Ok(Some(ruta)) => {
            let nombre = t.nombre.clone();
            s.entorno.en_fila_y(
                move || escribir(&ruta, &t),
                move |s, hecho| match hecho {
                    Ok(()) => s.avisar(Tono::Bien, tf!("«{}» guardado para compartir", nombre)),
                    Err(motivo) => s.avisar(Tono::Mal(Sujeto::llamado(&nombre)), motivo),
                },
            );
        }
        Ok(None) => {}
        Err(e) => runtime::sin_selector(s, &e, t!("archivos")),
    });
}

#[cfg(test)]
mod tests;
