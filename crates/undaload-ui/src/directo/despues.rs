//! Lo que viene después de algo que acaba de llegar: el capítulo siguiente, que no está en su idioma, que no hay con qué abrirlo.
//!
//! Aquí solo se mira lo que consta, y se le dice al modelo una vez. Si ayuda, lo ofrece él en una frase; si no, no dice nada.

use std::sync::Arc;
use std::time::{Duration, Instant};

use undaload_sources::category::Category;
use undaload_sources::idioma::Lengua;

use super::{manos, sigue_con_lo_tarde};
use crate::descarga;
use crate::entera::ObraEntera;
use crate::hallado::{self, ParaBajar};
use crate::state::{Fila, Mensaje, Resultado, Rol, State, Verificacion};
use crate::unico::{Pedida, campos};

/// Algo que se ha puesto a descargar hablando, y aún no ha llegado.
#[derive(Clone, Debug)]
pub(super) struct Puesta {
    /// Con qué número lo conoce el modelo.
    pub id: String,
    pub copia: Resultado,
    pub pedida: Pedida,
    /// De una serie, hasta qué episodio llega: con él, su temporada. Sin episodio, la temporada entera.
    pub de: Option<(Arc<ObraEntera>, u32, Option<u32>)>,
}

/// Algo que se ha puesto a bajar para usarlo ya.
#[derive(Clone, Debug)]
pub(super) struct EnCuanto {
    /// Cómo lo conoce el modelo.
    id: String,
    /// La copia, si ha salido buscando.
    copia: Option<Resultado>,
    /// Si es de un enlace, lo que había en Descargas antes de ponerlo.
    habia: Vec<String>,
    para: String,
    /// Si es de un enlace, cuál es en Descargas.
    fila: Option<String>,
    /// Ya se ha visto en Descargas.
    vista: bool,
    /// Desde cuándo no está.
    falta: Option<Instant>,
}

pub(super) fn las_que_hay(s: &State) -> Vec<String> {
    crate::candado::filas(s).into_iter().map(|f| f.id).collect()
}

pub(super) fn apuntar(s: &mut State, ids: &[String], para: &str) {
    if para.is_empty() {
        return;
    }
    let de_esas = s.directo.puestas.iter().filter(|p| ids.contains(&p.id));
    let nuevas: Vec<EnCuanto> = de_esas
        .map(|p| EnCuanto {
            id: format!("[{}]", p.id),
            copia: Some(p.copia.clone()),
            habia: Vec::new(),
            para: para.to_owned(),
            fila: None,
            vista: false,
            falta: None,
        })
        .collect();
    s.directo.en_cuanto.extend(nuevas);
}

pub(super) fn apuntar_enlace(s: &mut State, enlace: &str, habia: Vec<String>, para: &str) {
    if para.trim().is_empty() {
        return;
    }
    s.directo.en_cuanto.push(EnCuanto {
        id: enlace.to_owned(),
        copia: None,
        habia,
        para: para.trim().to_owned(),
        fila: None,
        vista: false,
        falta: None,
    });
}

/// Lo que se esperaba ya no está en Descargas: se deja de esperar y se dice, sin pedirle nada al modelo. Al pasar de prepararse a bajar puede
/// faltar un momento, y eso no es haberla quitado.
pub(super) fn ya_no_se_espera(s: &mut State) -> bool {
    const UN_MOMENTO: Duration = Duration::from_millis(if cfg!(test) { 100 } else { 4_000 });
    if s.directo.en_cuanto.is_empty() {
        return false;
    }
    let mut esperan = std::mem::take(&mut s.directo.en_cuanto);
    for e in &mut esperan {
        let esta = if let Some(c) = &e.copia {
            s.descarga_de(c).is_some() || s.altas.contains_key(&c.clave())
        } else {
            if e.fila.is_none() {
                e.fila = las_que_hay(s).into_iter().find(|f| !e.habia.contains(f));
            }
            let suya = e.fila.as_ref();
            suya.is_some_and(|f| s.fila_por_id(f).is_some() || s.altas.contains_key(f))
        };
        e.vista |= esta;
        e.falta = if esta || !e.vista {
            None
        } else {
            e.falta.or_else(|| Some(Instant::now()))
        };
    }
    // Hablando de otra cosa no se corta: se dice al acabar.
    if s.directo.va.is_some() || s.pensando {
        s.directo.en_cuanto = esperan;
        return false;
    }
    let se_ha_ido = |e: &EnCuanto| e.falta.is_some_and(|d| d.elapsed() >= UN_MOMENTO);
    let (idas, quedan): (Vec<EnCuanto>, Vec<EnCuanto>) = esperan.into_iter().partition(se_ha_ido);
    s.directo.en_cuanto = quedan;
    for e in &idas {
        let dice = match &e.copia {
            Some(c) => tf!(
                "«{}» ya no está en Descargas, así que no la espero más.",
                crate::obra::de_resultado(c)
            ),
            None => t!("Esa descarga ya no está, así que no la espero más.").to_owned(),
        };
        s.mensajes.push(Mensaje::nuevo(Rol::Asistente, dice));
        s.directo.contestado.push(format!(
            "{} is not in Downloads any more: it was taken away before it was ready. What they wanted it for is over. Do not look for it, wait for it or download it again unless they ask.",
            e.id
        ));
    }
    !idas.is_empty()
}

/// Ha llegado algo que quería para ya: se le dice al modelo, y él sigue con ello.
pub(super) fn mirar_lo_que_se_queria_ya(s: &mut State) -> bool {
    if s.directo.en_cuanto.is_empty() || s.directo.va.is_some() || s.pensando {
        return false;
    }
    let llega = |e: &EnCuanto| {
        let fila = match &e.copia {
            Some(c) => s.descarga_de(c),
            // Del enlace, la que no estaba.
            None => crate::candado::filas(s)
                .into_iter()
                .find(|f| !e.habia.contains(&f.id)),
        }?;
        fila.terminada().then_some(fila)
    };
    let encontrada = s.directo.en_cuanto.iter().enumerate();
    let encontrada = encontrada
        .into_iter()
        .find_map(|(i, e)| Some((i, llega(e)?)));
    let Some((i, fila)) = encontrada else {
        return false;
    };
    let suya = s.directo.en_cuanto.remove(i);
    let codigo = crate::unico::suyas::el_numero_de(s, &fila.id);
    let codigo = super::codigos::de_descarga(codigo);
    s.directo.tarde.push(format!(
        "{} has finished downloading: it is [{codigo}] in Downloads. They wanted it for this: {}. Tell them it is here and go on with it now: if it is something to read, open the group biblioteca and read it with leer_texto before you speak of what it says.",
        suya.id, suya.para
    ));
    sigue_con_lo_tarde(s);
    true
}

/// Una que nadie comparte se cambia por otra copia de lo mismo con gente, si cumple lo mismo. Se le dice, y él se lo cuenta.
pub(super) fn cambiar_las_paradas(s: &mut State) -> bool {
    let parada = s.directo.puestas.iter().enumerate().find_map(|(n, p)| {
        let a = s.altas.get(&p.copia.clave()).filter(|a| a.sigue)?;
        let otra = a.otra.as_deref()?;
        let la_quito = manos::quitada(s, std::slice::from_ref(otra)).is_some();
        (!la_quito && vale_lo_mismo(&p.copia, otra, &p.pedida)).then(|| (n, otra.clone()))
    });
    let Some((n, otra)) = parada else {
        return false;
    };
    let vieja = s.directo.puestas[n].copia.clave();
    crate::altas::bajar_la_otra(s, &vieja);
    // Si no cabe se ha preguntado, y la de antes sigue.
    if s.altas.contains_key(&vieja) {
        s.directo.puestas.remove(n);
        return true;
    }
    // El recibo y su «Deshacer» hablan desde ahora de la nueva.
    let nueva = otra.clave();
    let suyo = s
        .mensajes
        .iter()
        .rposition(|m| matches!(&m.para_bajar, Some(ParaBajar::Bajadas(c)) if c.contains(&vieja)));
    if let Some(i) = suyo {
        let m = &mut s.mensajes[i];
        if let Some(ParaBajar::Bajadas(claves)) = &mut m.para_bajar {
            claves
                .iter_mut()
                .filter(|c| **c == vieja)
                .for_each(|c| c.clone_from(&nueva));
        }
        m.resultados.push(otra.clone());
    }
    let gente = otra.hit.seeders.unwrap_or(1);
    let id = s.directo.puestas[n].id.clone();
    // Lo que la esperaba espera ahora a la nueva.
    for e in &mut s.directo.en_cuanto {
        if let Some(c) = e.copia.as_mut().filter(|c| c.clave() == vieja) {
            c.clone_from(&otra);
        }
    }
    s.directo.puestas[n].copia = otra;
    s.directo.tarde.push(format!(
        "Nobody was sharing {id}, so the app has changed it by itself for another copy of the same, with {gente} people and in the same language. Tell them in one sentence."
    ));
    sigue_con_lo_tarde(s);
    true
}

/// La misma obra ya lo es: que no pierda ni el idioma ni nada de lo que se pidió.
fn vale_lo_mismo(una: &Resultado, otra: &Resultado, p: &Pedida) -> bool {
    let cotejo = campos::cotejar(otra, p);
    let choca = cotejo.impide(p).is_some() || cotejo.casi();
    otra.descargable()
        && otra.aviso.is_none()
        && !choca
        && hallado::su_lengua(una) == hallado::su_lengua(otra)
}

/// Mira si ha llegado algo de lo que se puso, con la charla quieta. Dice si hay algo que contar.
pub(super) fn mirar(s: &mut State) -> bool {
    // Todavía se está probando: en la app no se adelanta.
    let se_prueba = cfg!(test) || std::env::var_os("UNDALOAD_ADELANTARSE").is_some();
    if !se_prueba || s.directo.puestas.is_empty() || s.directo.va.is_some() || s.pensando {
        return false;
    }
    let llegada = |p: &Puesta| {
        // Hasta que no se ha analizado no se sabe si se puede abrir.
        let fila = s.descarga_de(&p.copia).filter(Fila::terminada)?;
        let mirada = s.verificaciones.get(&fila.id)?;
        matches!(mirada, Verificacion::Hecha(_) | Verificacion::Fallo(_)).then_some(())?;
        Some((p.clone(), fila))
    };
    let Some((puesta, fila)) = s.directo.puestas.iter().find_map(llegada) else {
        return false;
    };
    let clave = puesta.copia.clave();
    s.directo.puestas.retain(|p| p.copia.clave() != clave);
    let consta: Vec<String> = [
        lo_siguiente(s, &puesta),
        en_que_idioma(&puesta),
        con_que_se_abre(s, &fila),
    ]
    .into_iter()
    .flatten()
    .collect();
    if consta.is_empty() {
        return false;
    }
    s.directo.tarde.push(format!(
        "{} has finished downloading. {} If one of these would really help them now, offer it in one sentence, without doing it yet. If not, write nothing.",
        puesta.id,
        consta.join(" ")
    ));
    sigue_con_lo_tarde(s);
    true
}

/// El episodio que va detrás o, de una temporada entera, la siguiente. Con su número, para que baste con un «sí».
fn lo_siguiente(s: &mut State, p: &Puesta) -> Option<String> {
    let (obra, temporada, episodio) = p.de.as_ref()?;
    let vista = s.enteras.de(obra.busqueda);
    let de = |n: u32| {
        let t = obra.temporadas().find(|t| t.numero == n)?;
        Some(t.por_episodio(obra.lengua_de(t, &vista)?))
    };
    let (temporada, episodio) = match episodio {
        Some(e) if de(*temporada)?.contains_key(&(e + 1)) => (*temporada, e + 1),
        _ => (temporada + 1, 1),
    };
    let copia = de(temporada)?.get(&episodio)?.0;
    let r = obra.copias.get(copia).cloned()?;
    if s.descarga_de(&r).is_some_and(|f| f.terminada()) && p.copia.clave() != r.clave() {
        return None;
    }
    let id = manos::apuntar_episodio(s, r, &p.pedida, (obra.clone(), temporada, episodio));
    Some(format!(
        "The next one exists: {id}, season {temporada}, episode {episodio}."
    ))
}

/// Se oye en otro idioma que el de la app. Si no consta, no se dice.
fn en_que_idioma(p: &Puesta) -> Option<String> {
    let de_ver = matches!(
        p.copia.hit.category,
        Category::Movies | Category::Tv | Category::Anime
    );
    let suya = hallado::su_lengua(&p.copia);
    let en_espanol = undaload_idioma::actual() == undaload_idioma::Idioma::Espanol;
    let ajena = matches!(suya, Lengua::Ingles | Lengua::Otra);
    (de_ver && en_espanol && ajena && p.pedida.idioma.is_none())
        .then(|| "Its audio is not in Spanish: subtitles may help.".to_owned())
}

/// No hay en el Mac con qué abrirlo.
fn con_que_se_abre(s: &State, f: &Fila) -> Option<String> {
    let opciones = descarga::opciones(s, f);
    if descarga::como_se_usa(s, f, &opciones).is_some() {
        return None;
    }
    let ruta = f.ruta.as_deref().map(std::path::Path::new)?;
    let extension = ruta
        .extension()?
        .to_str()
        .filter(|e| (1..=5).contains(&e.len()) && e.chars().all(|c| c.is_ascii_alphanumeric()))?;
    Some(format!(
        "Nothing here opens a .{extension} file: they may need a program for it."
    ))
}
