//! Lo que son archivos: las descargas y lo de la Biblioteca.

use rune::Tx;
use undaload_engines::EngineKind;
use undaload_engines::detalle::Archivo;
use undaload_sources::Category;

use super::super::tabla::{self, Ambito, Grupo};
use super::super::{Cabecera, Dibujo, Linea};
use super::Lleva;
use crate::biblioteca::{self, Sitio, acciones};
use crate::descarga::{self, Opcion, Que};
use crate::desinstalar::{self, Quitable};
use crate::elegidas::{self, Obra};
use crate::entregar;
use crate::formato;
use crate::icons;
use crate::mas_como_este;
use crate::runtime;
use crate::state::{Fila, State};

/// Lo que se saca de la colección en la que se está.
const SACAR: &str = "sacar";
const COPIAR_ENLACE: &str = "copiar-enlace";
const COPIAR_RECIBO: &str = "copiar-recibo";
const DESINSTALAR: &str = "desinstalar";

fn linea(o: Opcion) -> Linea {
    let mut l = Linea::nueva(o.que.clave(), o.nombre);
    l.no = o.no;
    if l.nombre == undaload_idioma::texto(t!("No es esta…")) {
        // En un menú no se ve a qué obra se refiere.
        l.nombre = t!("No es esta obra…").to_owned();
    }
    // El dibujo dice lo que va a pasar, que cambia con cómo está.
    l.icono = match o.que {
        Que::Marcha if l.nombre.starts_with(undaload_idioma::texto("Pausar")) => {
            Some(&icons::PAUSAR)
        }
        // Con qué se abre lo dice su verbo: se ve, se lee, se mira por dentro.
        Que::Ver => Some(match &*l.nombre {
            n if n == undaload_idioma::texto(t!("Leer")) => &icons::LIBRO,
            n if n == undaload_idioma::texto(t!("Ver lo que trae")) => &icons::INDICE,
            n if n == undaload_idioma::texto(t!("Abrir")) => &icons::ABRIR,
            _ => &icons::SEGUIR,
        }),
        Que::Arreglar if l.nombre == undaload_idioma::texto(t!("Buscar otra")) => {
            Some(&icons::LUPA)
        }
        Que::Favorito if l.nombre != *descarga::A_FAVORITOS => Some(&icons::lleno::FAVORITO),
        _ => None,
    };
    l
}

/// «Película · 1,4 GB». Lo que no se sabe no se dice.
fn que_es(clase: &str, bytes: Option<u64>) -> String {
    match bytes.filter(|b| *b > 0) {
        Some(bytes) => format!("{clase} · {}", formato::tamano(bytes)),
        None => clase.to_owned(),
    }
}

pub(super) fn de_descarga(s: &State, id: &str) -> Lleva {
    let fila = s.fila_por_id(id);
    let lineas = fila
        .as_ref()
        .map(|f| descarga::opciones(s, f))
        .unwrap_or_default();
    let lineas = lineas.into_iter().map(|mut o| {
        if let (Que::Abrir, None, Some(f)) = (o.que, &o.no, &fila) {
            o.nombre = entregar::abrir_con(s, f);
        }
        linea(o)
    });
    Lleva {
        cabecera: fila.as_ref().map(cabecera_de),
        ambito: Ambito::Descargas,
        lineas: lineas
            .chain(fila.iter().flat_map(|f| de_sus_papeles(s, f)))
            .chain(de_sus_extensiones(s, id))
            .collect(),
    }
}

const DELANTE: &str = "antes-que-nada";
const AL_FINAL: &str = "cuando-este-lo-demas";
const A_SU_TURNO: &str = "a-su-turno";

/// Un archivo de la descarga abierta: cuándo se baja y quitarlo a él solo.
pub(super) fn de_dentro(s: &State, indice: usize) -> Lleva {
    let (Some(id), Some(Ok(d))) = (&s.descarga_abierta, &s.detalle) else {
        return Lleva::nada();
    };
    let Some(a) = d.archivos.iter().find(|a| a.indice == indice) else {
        return Lleva::nada();
    };
    let de_torrent = s
        .fila_por_id(id)
        .is_some_and(|f| f.motor == EngineKind::Rqbit);
    let falta = |a: &Archivo| a.elegido && a.bajado < a.tamano;
    let faltan_otros = d.archivos.iter().any(|o| o.indice != indice && falta(o));
    let mut lineas = Vec::new();
    if de_torrent && falta(a) && faltan_otros {
        let al_final = d.al_final.contains(&indice);
        if !a.prioritario {
            lineas.push(Linea::nueva(DELANTE, t!("Descargar primero")));
        }
        if !al_final {
            lineas.push(Linea::nueva(AL_FINAL, t!("Dejar para el final")));
        }
        if al_final || a.prioritario {
            lineas.push(Linea::nueva(A_SU_TURNO, t!("Devolver a su turno")));
        }
    }
    if a.recuperable.is_some() {
        lineas.push(Linea::nueva("papelera", t!("Mandar a la Papelera")));
    }
    if lineas.is_empty() {
        return Lleva::nada();
    }
    let nombre = a.ruta.file_name().unwrap_or_default().to_string_lossy();
    super::llevar(
        undaload_sources::texto::al_derecho(&nombre),
        formato::tamano(a.tamano),
        &icons::DOCUMENTO,
        lineas,
    )
}

pub(super) fn hacer_con_el_de_dentro(s: &mut State, indice: usize, orden: &str) {
    match orden {
        DELANTE => runtime::priorizar_varios(s, &[indice], true),
        AL_FINAL => runtime::dejar_al_final(s, indice, true),
        A_SU_TURNO => {
            let al_final = matches!(&s.detalle, Some(Ok(d)) if d.al_final.contains(&indice));
            if al_final {
                runtime::dejar_al_final(s, indice, false);
            } else {
                runtime::priorizar_varios(s, &[indice], false);
            }
        }
        "papelera" => crate::torrents::preguntar_quitar_archivo(s, indice),
        _ => {}
    }
}

/// Con qué empieza la clave de una acción que ha puesto la persona.
const DE_EXTENSION: &str = "extension-";

/// Las acciones que ha puesto la persona, con su nombre.
fn de_sus_extensiones(s: &State, id: &str) -> Vec<Linea> {
    let suyas = crate::mis_extensiones::acciones(s, id).into_iter();
    suyas
        .map(|(clave, nombre)| Linea::nueva(format!("{DE_EXTENSION}{clave}"), nombre))
        .collect()
}

/// Lo que se saca de una descarga sin tocar sus archivos, y quitar lo que se instaló con ella.
fn de_sus_papeles(s: &State, f: &Fila) -> Vec<Linea> {
    let mut lineas = Vec::new();
    let con_enlace = f.viva && matches!(f.motor, EngineKind::Rqbit | EngineKind::Amule);
    // Lo de un sitio privado, sin su rastreador, no le sirve a nadie; y con él iría la clave de la persona.
    let privada = || {
        let a_la_vista = s.descarga_abierta.as_ref() == Some(&f.id);
        let abierta = s.detalle.as_ref().filter(|_| a_la_vista);
        abierta.is_some_and(|d| d.as_ref().is_ok_and(|d| d.privado))
            || s.entorno.motores.es_privado(&f.id)
    };
    if con_enlace && !crate::reproduccion::con_malware(s, &f.id) && !privada() {
        lineas.push(Linea::nueva(
            COPIAR_ENLACE,
            t!("Copiar el enlace para compartir"),
        ));
    }
    let recibo = s.entorno.motores.store().recibo(&f.id);
    if recibo.is_ok_and(|r| r.is_some()) {
        lineas.push(Linea::nueva(COPIAR_RECIBO, t!("Copiar recibo")));
    }
    lineas.extend(desinstalar::de_la_descarga(s, &f.id).map(|que| {
        let nombre = match que {
            Quitable::Programa(_) => t!("Quitar el programa"),
            Quitable::Juego(_) | Quitable::DeWindows(_) => t!("Quitar el juego"),
        };
        Linea::nueva(DESINSTALAR, nombre)
    }));
    lineas
}

/// Lo que se dice de una sola.
fn de_una(clase: Category) -> &'static str {
    match clase {
        Category::Movies => t!("Película"),
        Category::Tv => t!("Serie"),
        Category::Anime => t!("Anime"),
        Category::Music => t!("Música"),
        Category::Games => t!("Juego"),
        Category::Libros => t!("Libro"),
        Category::Programas => t!("Programa"),
        Category::Android => t!("App de Android"),
        Category::Recursos => t!("Recurso"),
        Category::Modelos => t!("Modelo de IA"),
        Category::Adult => t!("Para adultos"),
        Category::Otros => t!("Archivo"),
    }
}

fn cabecera_de(f: &Fila) -> Cabecera {
    let clase = de_una(crate::obra::leer(&f.nombre, f.ruta.as_deref()).clase);
    Cabecera {
        titulo: f.titulo(),
        que_es: que_es(clase, f.tamano),
        dibujo: Dibujo::Descarga(f.id.clone()),
    }
}

pub(super) fn hacer_con_descarga(s: &mut State, id: &str, orden: &str, tx: &mut Tx) {
    match orden {
        COPIAR_ENLACE => crate::torrents::copiar_enlace(s, id, tx),
        COPIAR_RECIBO => crate::procedencia::copiar(s, id),
        DESINSTALAR => {
            if let Some(que) = desinstalar::de_la_descarga(s, id) {
                desinstalar::preguntar(s, que);
            }
        }
        _ => {
            if let Some(suya) = orden.strip_prefix(DE_EXTENSION) {
                crate::mis_extensiones::accion(s, suya, id);
            } else if let Some(que) = Que::de_clave(orden) {
                entregar::hacer(s, id, que, tx);
            }
        }
    }
}

/// Lo de varias se llama y se dibuja como lo de una.
fn verbo(obra: Obra) -> &'static str {
    match obra {
        Obra::Pausar => "pausar",
        Obra::Seguir => "seguir",
        Obra::Ya => "ya",
        Obra::Primeras => "primera",
        Obra::Ultimas => "ultima",
        Obra::Limitar => "limitar",
        Obra::Mover => "mover",
        Obra::Finder => "finder",
        Obra::Enviar => "enviar",
        Obra::Quitar => "quitar",
    }
}

pub(super) fn de_elegidas(s: &State) -> Lleva {
    let filas = elegidas::elegidas(s);
    let suma = filas.iter().filter_map(|f| f.tamano).sum();
    Lleva {
        cabecera: Some(Cabecera {
            titulo: elegidas::cuenta(filas.len()),
            que_es: que_es(t!("Descargas"), Some(suma)),
            dibujo: Dibujo::Icono(&icons::DESCARGA),
        }),
        ambito: Ambito::Descargas,
        lineas: elegidas::opciones(s, &filas)
            .into_iter()
            .map(|o| Linea::nueva(verbo(o), o.nombre()))
            .collect(),
    }
}

pub(super) fn hacer_con_elegidas(s: &mut State, orden: &str, tx: &mut Tx) {
    if let Some(obra) = Obra::TODAS.into_iter().find(|o| verbo(*o) == orden) {
        elegidas::hacer(s, obra, tx);
    }
}

/// Las órdenes de unos cuantos, sin su cabecera: las completa quien tenga algo más que ofrecer.
pub(super) fn lineas_de_suyos(s: &State, ids: &[i64]) -> Vec<Linea> {
    let uno = match ids {
        [id] => s.biblioteca.ficha(*id),
        _ => None,
    };
    let mut lineas: Vec<Linea> = acciones::opciones(s, ids)
        .into_iter()
        .map(|mut o| {
            if let (Que::Abrir, None, Some(f)) = (o.que, &o.no, uno) {
                o.nombre = entregar::con_su_app(&f.e.ruta);
            }
            linea(o)
        })
        .collect();
    if let Sitio::Coleccion(id) = &s.biblioteca.sitio
        && let Some(c) = s.biblioteca.colecciones.iter().find(|c| c.id == *id)
    {
        lineas.push(Linea::nueva(SACAR, tf!("Sacar de «{}»", c.nombre)));
    }
    // Con un lector enchufado, enviárselo es a lo que se viene: que no acabe un paso más adentro por comprobar el archivo.
    if ocupa(&lineas, Grupo::Compartir) + ocupa(&lineas, Grupo::Saber) > tabla::EN_UNA_PARTE {
        lineas.retain(|l| l.id != Que::Enteros.clave());
    }
    if uno.is_some_and(mas_como_este::se_puede_con_una) {
        lineas.push(Linea::nueva(mas_como_este::ORDEN, t!("Más como este")));
    }
    si_cabe_mas_como_este(&mut lineas);
    lineas
}

/// En una parte del menú no caben más líneas de las que se leen de un vistazo, y esa es la que sobra. Quien añada las suyas
/// lo vuelve a mirar.
pub(super) fn si_cabe_mas_como_este(lineas: &mut Vec<Linea>) {
    if ocupa(lineas, Grupo::Organizar) > tabla::EN_UNA_PARTE {
        lineas.retain(|l| l.id != mas_como_este::ORDEN);
    }
}

/// Las líneas que ocupan en esa parte. Lo que va junto en una que se abre cuenta por una.
fn ocupa(lineas: &[Linea], parte: Grupo) -> usize {
    let mut juntas = Vec::new();
    let mut van = 0;
    let suyos = lineas.iter().filter_map(|l| tabla::de(&l.id));
    for verbo in suyos.filter(|v| v.grupo == parte) {
        match verbo.junto {
            Some(junto) if juntas.contains(&junto) => {}
            Some(junto) => {
                juntas.push(junto);
                van += 1;
            }
            None => van += 1,
        }
    }
    van
}

pub(super) fn cabecera_de_suyos(s: &State, ids: &[i64]) -> Option<Cabecera> {
    let fichas = || ids.iter().filter_map(|id| s.biblioteca.ficha(*id));
    let primera = fichas().next()?;
    if ids.len() == 1 {
        return Some(Cabecera {
            // Lo de adultos no se nombra encima de lo que se esté viendo.
            titulo: if primera.adulta && !crate::adultos::se_lee_su_titulo(s) {
                t!("Algo de Adultos").to_owned()
            } else {
                primera.l.titulo.clone()
            },
            que_es: que_es(&clase_de(primera), Some(primera.e.tamano)),
            dibujo: Dibujo::Suyo(primera.e.id),
        });
    }
    let suma = fichas().map(|f| f.e.tamano).sum();
    let misma = fichas().all(|f| f.l.clase == primera.l.clase);
    Some(Cabecera {
        titulo: tf!("{} elegidos", formato::cantidad(ids.len() as u64)),
        que_es: que_es(
            if misma {
                primera.l.clase.titulo()
            } else {
                t!("Biblioteca")
            },
            Some(suma),
        ),
        dibujo: Dibujo::Icono(if misma {
            primera.l.clase.icono()
        } else {
            &icons::BIBLIOTECA
        }),
    })
}

/// «Serie · T2 · E5».
fn clase_de(f: &biblioteca::Ficha) -> String {
    let clase = f.l.clase.uno();
    match &f.l.parte {
        Some(parte) => format!("{clase} · {parte}"),
        None => clase.to_owned(),
    }
}

pub(super) fn de_suyos(s: &State, ids: &[i64]) -> Lleva {
    Lleva {
        cabecera: cabecera_de_suyos(s, ids),
        ambito: Ambito::Biblioteca,
        lineas: lineas_de_suyos(s, ids),
    }
}

pub(super) fn hacer_con_suyos(s: &mut State, ids: &[i64], orden: &str, tx: &mut Tx) {
    if orden == SACAR {
        acciones::sacar_de_la_coleccion(s, ids);
    } else if orden == mas_como_este::ORDEN {
        if let [id] = ids {
            mas_como_este::pedir_como_una(s, *id);
        }
    } else if let Some(que) = Que::de_clave(orden) {
        acciones::hacer(s, ids, que, tx);
    }
}
