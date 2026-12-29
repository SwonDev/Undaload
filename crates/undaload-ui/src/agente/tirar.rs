//! Lo que se tira, y lo que se cambia de una descarga: si lo ha pedido la persona, y cómo se llama de verdad. Lo decide [`undaload_brain::agente::tirar`] con
//! lo que aquí se le da; el modelo no dice nada en esto.

use undaload_brain::acciones::Faena;
use undaload_brain::agente::orden::{DeSuMenu, DeVarias, Orden};
use undaload_brain::agente::tirar::{
    Suya, la_ha_nombrado, la_nombra, lo_ha_pedido, pide_quitar_repetidas,
};
use undaload_brain::biblioteca::Apartado;
use undaload_brain::topes::{Accion, de_que_formato};

use super::asas::Cosa;
use super::hacer::dentro;
use super::{DePaso, Trabajo, solo_vistas};
use crate::biblioteca::{Ficha, pedir};
use crate::formato;
use crate::state::{Resultado, Rol, State};

/// Los que se dicen por su nombre al contarlo. El resto, cuántos son.
const CABEN: usize = 6;

const CLASES: [Apartado; 10] = [
    Apartado::Peliculas,
    Apartado::Series,
    Apartado::Videos,
    Apartado::Musica,
    Apartado::Comics,
    Apartado::Libros,
    Apartado::Imagenes,
    Apartado::Programas,
    Apartado::Juegos,
    Apartado::Documentos,
];

fn tira(orden: &Orden) -> bool {
    match orden {
        Orden::Hacer { pasos, .. } | Orden::Bajar { luego: pasos, .. } => {
            pasos.contains(&Faena::Papelera)
        }
        Orden::ConVarias { que, .. } => *que == DeVarias::Papelera,
        Orden::QuitarRepetidas { .. } => true,
        _ => false,
    }
}

fn ficha<'a>(s: &'a State, cosa: &Cosa) -> Option<&'a Ficha> {
    match cosa {
        Cosa::Suya(id, _) => s.biblioteca.ficha(*id),
        Cosa::Descarga(id, _) => s.biblioteca.de_descarga(id),
        _ => None,
    }
}

fn suya(s: &State, cosa: &Cosa) -> Suya {
    let Some(f) = ficha(s, cosa) else {
        return Suya {
            titulo: cosa.nombre(s),
            ..Suya::default()
        };
    };
    let obra = f.obra.as_ref().map(|o| o.nombre().to_owned());
    let esta = |a: &Apartado| pedir::es_de(&pedir::sitio(*a), s.biblioteca.sale, f);
    let clases: Vec<Apartado> = CLASES.into_iter().filter(esta).collect();
    let capitulo = f.l.puesto.filter(|_| clases.contains(&Apartado::Series));
    Suya {
        titulo: obra.unwrap_or_else(|| f.l.titulo.clone()),
        clases,
        episodio: capitulo.and_then(|(_, e)| u16::try_from(e).ok()),
    }
}

/// Lo que ha escrito en este mensaje y en el anterior, y lo que se le ha enseñado entre los dos. Una respuesta que ofrecía
/// el modelo no son palabras suyas.
fn lo_hablado(s: &State) -> (Vec<&str>, Vec<&str>) {
    let suyos: Vec<usize> = (0..s.mensajes.len())
        .filter(|i| s.mensajes[*i].rol == Rol::Usuario)
        .collect();
    let desde = suyos[suyos.len().saturating_sub(2)..].first();
    let ultimos = desde.map_or(&[][..], |i| &s.mensajes[*i..]);
    let de = |rol: Rol| {
        let suyos = ultimos.iter().filter(move |m| m.rol == rol && !m.elegido);
        suyos.map(|m| m.texto.as_str()).collect()
    };
    (de(Rol::Usuario), de(Rol::Asistente))
}

/// ¿Se tira algo que la persona no ha pedido tirar?
pub(super) fn sin_pedirlo(s: &State, orden: &Orden, sobre: &[Cosa]) -> bool {
    if !tira(orden) {
        return false;
    }
    let (dichos, ensenado) = lo_hablado(s);
    if matches!(orden, Orden::QuitarRepetidas { .. }) {
        // Cuáles sobran lo sabe la app.
        return !pide_quitar_repetidas(&dichos);
    }
    let suyas: Vec<Suya> = sobre.iter().map(|c| suya(s, c)).collect();
    !lo_ha_pedido(&dichos, &ensenado, &suyas, solo_vistas(s))
}

/// ¿Comprueba, rehace, mueve, deja de compartir o cambia de puesto una descarga de la que ella no ha hablado?
pub(super) fn toca_otra(s: &State, orden: &Orden, sobre: &[Cosa]) -> bool {
    let toca = match orden {
        Orden::Comprobar(_) | Orden::DejarDeCompartir(_) | Orden::Mover(_) => true,
        Orden::DeSuMenu { que, .. } => matches!(
            que,
            DeSuMenu::Primera
                | DeSuMenu::Ultima
                | DeSuMenu::EnOrden
                | DeSuMenu::Noche
                | DeSuMenu::Arreglar
                | DeSuMenu::Rehacer
                | DeSuMenu::Salvar
                | DeSuMenu::Trozo
        ),
        _ => false,
    };
    if !toca {
        return false;
    }
    let (dichos, ensenado) = lo_hablado(s);
    let suya = |c: &Cosa| {
        // El de la fila: el de su archivo puede ser otro.
        let titulo = c.nombre(s);
        // «zeta», y no «zeta.txt»: nadie dice la extensión.
        let sin_extension = std::path::Path::new(&titulo)
            .file_stem()
            .map_or_else(|| titulo.clone(), |n| n.to_string_lossy().into_owned());
        let con = |titulo| Suya {
            titulo,
            ..Suya::default()
        };
        [suya(s, c), con(sin_extension), con(titulo)]
    };
    !sobre.iter().all(|c| {
        suya(c)
            .iter()
            .any(|x| la_ha_nombrado(&dichos, &ensenado, x))
    })
}

/// «No borres Charada»: lo que ha nombrado ahí no se toca, aunque lo demás sí.
pub(super) fn dijo_que_no(s: &State, orden: &Orden, sobre: &[Cosa]) -> Option<String> {
    let topes = super::topes(s)?;
    let que = match orden {
        _ if tira(orden) => Accion::Tirar,
        Orden::Mover(_)
        | Orden::ConVarias {
            que: DeVarias::Disco,
            ..
        } => Accion::Mover,
        Orden::ConVarias {
            que: DeVarias::Nombre,
            ..
        } => Accion::Renombrar,
        _ => return None,
    };
    let frases: Vec<&str> = topes
        .menos
        .iter()
        .filter(|(a, _)| [que, Accion::Todo].contains(a))
        .map(|(_, frase)| frase.as_str())
        .collect();
    let nombrada = |c: &&Cosa| {
        let suya = Suya {
            episodio: None,
            ..suya(s, c)
        };
        frases.iter().any(|f| la_nombra(f, &suya))
    };
    sobre.iter().any(|c| nombrada(&c)).then(|| {
        "Una de esas es la que la persona ha dicho que no se toque. Quítala de la lista y sigue con las demás.".to_owned()
    })
}

/// Los límites de lo que se baja: cuánto ocupa y de qué formato es. Dice si de alguna no se sabe.
///
/// # Errors
/// Si alguna se pasa.
pub(super) fn cabe_en_lo_dicho(s: &State, van: &[&Resultado]) -> Result<bool, String> {
    let Some(topes) = super::topes(s) else {
        return Ok(true);
    };
    let mut se_sabe = true;
    if let Some((tope, entre_todas)) = topes.bytes {
        let pesan = van.iter().filter_map(|r| r.hit.size);
        let mas = if entre_todas {
            pesan.sum()
        } else {
            pesan.max().unwrap_or_default()
        };
        if mas > tope {
            return Err(format!(
                "La persona ha dicho que no pase de {}. Busca otra que quepa, con max_gb, o dile que no la hay.",
                formato::tamano(tope)
            ));
        }
        se_sabe &= van.iter().all(|r| r.hit.size.is_some());
    }
    if topes.solo.is_empty() && topes.fuera.is_empty() {
        return Ok(se_sabe);
    }
    for r in van {
        let suyo = de_que_formato(&r.hit.title);
        se_sabe &= suyo.is_some();
        let vale = suyo.is_none_or(|f| {
            !topes.fuera.contains(&f) && (topes.solo.is_empty() || topes.solo.contains(&f))
        });
        if !vale {
            return Err(
                "Esa es de un formato que la persona no quiere. Busca otra, o dile que no la hay."
                    .to_owned(),
            );
        }
    }
    Ok(se_sabe)
}

/// Cómo se llama lo que se tira, como se enseña. Nada si no se tira nada.
pub(super) fn nombres(s: &State, orden: &Orden, sobre: &[Cosa]) -> Vec<String> {
    if !tira(orden) {
        return Vec::new();
    }
    let nombre = |c: &Cosa| ficha(s, c).map_or_else(|| c.nombre(s), |f| f.l.titulo.clone());
    let copias = matches!(orden, Orden::QuitarRepetidas { .. });
    sobre
        .iter()
        .map(|c| {
            let nombre = dentro(&nombre(c));
            if let Some(f) = ficha(s, c).filter(|_| copias) {
                let (_, carpeta) = crate::biblioteca::copias::donde_esta(f);
                tf!(
                    "la copia de «{nombre}» que estaba en «{}»",
                    dentro(&carpeta)
                )
            } else if copias {
                tf!("una copia de «{nombre}»")
            } else {
                tf!("«{nombre}»")
            }
        })
        .collect()
}

/// Lo tirado que aún no se le ha contado. Se da una vez.
pub(super) fn por_contar(t: &mut Trabajo) -> Vec<String> {
    t.pasos
        .iter_mut()
        .filter(|p| p.marcha == DePaso::Hecho)
        .flat_map(|p| std::mem::take(&mut p.tira))
        .collect()
}

/// Lo que se lee al acabar: primero qué ha ido a la Papelera, y detrás lo demás que cuente.
pub(super) fn contado(tirado: &[String], resto: &str) -> String {
    if tirado.is_empty() {
        return resto.to_owned();
    }
    let mut van: Vec<String> = tirado.iter().take(CABEN).cloned().collect();
    let mas = tirado.len() - van.len();
    if mas > 0 {
        van.push(tf!("{} más", mas));
    }
    let van: Vec<&str> = van.iter().map(String::as_str).collect();
    let dicho = tf!("A la Papelera: {}.", formato::enumerar(&van));
    format!("{dicho}\n\n{resto}").trim_end().to_owned()
}
