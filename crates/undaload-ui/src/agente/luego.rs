//! Lo que la persona escribe con el asistente ocupado o con un permiso delante. Entra al momento y manda: lo que hubiera
//! a medias se cierra, y se dice. Solo espera su turno, a la vista encima del cuadro, lo que ella misma deja para después.
//! Nunca se queda en el cuadro: se pegaría a lo siguiente.

use rune::TextEdit;
use undaload_brain::parar;

use super::{DePaso, Estado, Paso, en_marcha, espera_permiso, espera_respuesta, ocupada};
use crate::con_un_si::{CON_EL_BOTON, es_gracias, es_no, es_parar, es_si};
use crate::state::{Mensaje, Rol, State, Tono};

/// Algo que espera su turno.
#[derive(Debug)]
pub struct Espera {
    /// Lo que ha escrito.
    pub texto: String,
    /// Lo ha escrito en su móvil, y se decide como lo que se pide desde él.
    movil: bool,
}

/// Lo que espera su turno, por orden.
#[must_use]
pub fn esperando(s: &State) -> &[Espera] {
    &s.agente.luego
}

/// Lo apunta para cuando acabe lo de ahora.
pub(crate) fn apuntar(s: &mut State, texto: &str) {
    s.agente.luego.push(Espera {
        texto: texto.to_owned(),
        movil: s.casa.movil.habla,
    });
}

/// La persona se lo ha pensado mejor.
pub fn quitar(s: &mut State, i: usize) {
    if i < s.agente.luego.len() {
        s.agente.luego.remove(i);
    }
}

/// Lo primero que pasa con todo lo que se manda. Dice si con eso ya está atendido; si no, lo que hubiera a medias ya
/// está cerrado y sigue el camino de siempre. `suyo`: lo ha escrito ella, y no un botón. `con_clave`: llevaba una dentro.
pub(crate) fn llega(s: &mut State, texto: &str, suyo: bool, con_clave: bool) -> bool {
    if suyo && let Some(id) = le_piden_otra_cosa(s, texto) {
        if parar::dice_que_luego(texto) {
            apuntar(s, texto);
            return true;
        }
        dejar_la_pregunta(s, id);
    }
    if suyo && se_resuelve_ya(s, texto) {
        return true;
    }
    let permiso = espera_permiso(s);
    // La que solo espera a que acabe una descarga no estorba: se atiende lo demás, y ella sigue esperando.
    let la_deja = en_marcha(s).is_some() && es_parar(texto);
    if !permiso && !s.pensando && ocupada(s).is_none() && !la_deja {
        return deja_la_pregunta(s, texto);
    }
    if permiso && es_no(texto) {
        super::un_no_escrito(s);
        return true;
    }
    if es_no(texto) || es_parar(texto) {
        para(s, texto);
        return true;
    }
    // Un sí no puede quedarse para luego: contestaría a otra cosa.
    if es_si(texto) || es_gracias(texto) {
        let dicho = match (permiso, es_si(texto)) {
            (true, true) => *CON_EL_BOTON,
            (true, false) => t!("Contesta arriba o dime otra cosa"),
            (false, _) => t!("Sigo con ello"),
        };
        s.avisar(Tono::Bien, dicho);
        return true;
    }
    // Con una clave dentro no se deja esperando.
    if suyo && !con_clave && parar::para_despues(texto, permiso) {
        apuntar(s, texto);
        // En el móvil no se ve lo que espera.
        if s.casa.movil.habla {
            s.avisar(Tono::Bien, t!("Lo hago en cuanto acabe con esto"));
        }
        return true;
    }
    if suyo && contesta_de_paso(s, texto) {
        return true;
    }
    cerrar(s);
    false
}

/// «Páralo un momento», «bórralo», «¿dónde está?»: es de algo que se tiene delante, y la app lo hace sin pensar y sin parar
/// la tarea que haya. Si pregunta ella, manda lo que se le contesta: «la primera» es de lo que ha preguntado.
fn se_resuelve_ya(s: &mut State, texto: &str) -> bool {
    let solo_pregunta = parar::pregunta(texto);
    let permiso = espera_permiso(s);
    let le_contesta = espera_respuesta(s).is_some() && !solo_pregunta
        || permiso && (es_si(texto) || es_no(texto) || es_parar(texto));
    // «Para», con un plan haciéndose, es para el plan: se atiende más adelante, como siempre.
    let del_plan = es_parar(texto)
        && s.encargos
            .iter()
            .any(|e| e.estado == crate::encargo::Estado::EnMarcha);
    let estaba = espera_respuesta(s).is_some() || en_marcha(s).is_some();
    if le_contesta || del_plan || !crate::turno::al_momento(s, texto) {
        return false;
    }
    // Si ha cambiado algo, el permiso que tenía delante puede ser de eso mismo.
    if permiso && !solo_pregunta {
        cerrar(s);
    } else if estaba {
        s.agente.de_paso = s.mensajes.len();
    }
    true
}

/// La tarea ha preguntado algo, y en vez de contestarle le piden otra cosa.
fn le_piden_otra_cosa(s: &State, texto: &str) -> Option<u64> {
    let id = espera_respuesta(s)?;
    let suya = s.agente.trabajos.iter().find(|t| t.id == id)?;
    let pregunta = s.mensajes.iter().rfind(|m| m.agente == Some(id))?;
    parar::es_otro_encargo(texto, &pregunta.texto, &suya.opciones).then_some(id)
}

/// Cierra lo que había preguntado la tarea. La pregunta se queda a la vista, y debajo, que se deja.
fn dejar_la_pregunta(s: &mut State, id: u64) {
    super::acabar(s, id, Estado::Parada);
    super::tocar_mensaje(s, id, |m| {
        m.texto.push_str("\n\n");
        m.texto
            .push_str(t!("Dejo esa pregunta y voy con lo que me dices."));
    });
}

/// Ha preguntado algo y le dicen que lo deje: no es una respuesta.
fn deja_la_pregunta(s: &mut State, texto: &str) -> bool {
    let Some(id) = espera_respuesta(s).filter(|_| es_parar(texto)) else {
        return false;
    };
    crate::runtime::dice_la_persona(s, texto);
    super::acabar(s, id, Estado::Parada);
    s.mensajes
        .push(Mensaje::nuevo(Rol::Asistente, t!("Vale, lo dejo.")));
    true
}

/// «Para», «déjalo»: se para todo lo que haya, y lo que esperaba no empieza por su cuenta.
fn para(s: &mut State, texto: &str) {
    super::un_no_escrito(s);
    if crate::unico::detener(s) {
        crate::runtime::dice_la_persona(s, texto);
        s.mensajes
            .push(Mensaje::nuevo(Rol::Asistente, t!("Vale, lo dejo.")));
        s.anuncios.push(t!("Undine se ha parado").to_owned());
        no_empezar(s);
    } else if en_marcha(s).is_some() {
        crate::runtime::dice_la_persona(s, texto);
        super::parar_la_de_ahora(s);
    } else {
        crate::hueco::parar(s);
        no_empezar(s);
    }
}

/// Una pregunta que la app sabe contestar sola se contesta sin tocar lo que hay a medias.
fn contesta_de_paso(s: &mut State, texto: &str) -> bool {
    use undaload_brain::assistant::{Decision, sin_modelo};
    if s.pensando || !parar::pregunta(texto) {
        return false;
    }
    let i = s.mensajes.len();
    s.mensajes.push(Mensaje::nuevo(Rol::Usuario, texto));
    let p = crate::runtime::preparar_pregunta(s, i);
    s.mensajes.truncate(i);
    let sola = sin_modelo(&p.historial, &p.texto, &p.preguntado.situacion);
    let Some(Decision::Reply(dicho)) = sola else {
        return false;
    };
    crate::runtime::dice_la_persona(s, texto);
    let visto = p.preguntado.situacion.respuesta(&dicho);
    s.mensajes.push(Mensaje {
        eco: Some(p.preguntado.eco(Decision::Reply(dicho))),
        ..Mensaje::nuevo(Rol::Asistente, visto)
    });
    s.agente.de_paso = s.mensajes.len();
    true
}

/// Cierra lo que haya a medias porque ha dicho otra cosa, y lo dice en su sitio. Lo que ella dejó para después sigue
/// esperando: irá detrás.
fn cerrar(s: &mut State) {
    let con_permiso = espera_permiso(s);
    let negado = |p: &Paso| p.marcha == DePaso::Negado;
    let trabajos = s.agente.trabajos.iter();
    let de_antes: Vec<Vec<bool>> = trabajos
        .map(|t| t.pasos.iter().map(negado).collect())
        .collect();
    super::un_no_escrito(s);
    // No ha dicho que no: ha dicho otra cosa.
    for (t, antes) in s.agente.trabajos.iter_mut().zip(de_antes) {
        for (n, p) in t.pasos.iter_mut().enumerate() {
            if negado(p) && p.nota.is_empty() && !antes.get(n).is_some_and(|ya| *ya) {
                t!("Sin hacer: has pedido otra cosa").clone_into(&mut p.nota);
                p.marcha = DePaso::SinHacer;
            }
        }
    }
    let esperaban = std::mem::take(&mut s.agente.luego);
    if let Some(id) = ocupada(s) {
        super::parar(s, id);
        let dicho = if con_permiso {
            t!("Esto lo dejo sin hacer y voy con lo que me dices.")
        } else {
            t!("Dejo esto aquí y voy con lo que me dices. Lo que ya estaba hecho se queda.")
        };
        super::tocar_mensaje(s, id, |m| dicho.clone_into(&mut m.texto));
    }
    crate::unico::ceder(s);
    crate::hueco::parar(s);
    s.agente.luego = esperaban;
}

/// Al parar, lo que esperaba tampoco se hace: se dice qué era, y con pulsarlo se pide.
pub(super) fn no_empezar(s: &mut State) {
    let esperaban = std::mem::take(&mut s.agente.luego);
    if esperaban.is_empty() {
        return;
    }
    s.mensajes.push(Mensaje {
        opciones: esperaban.into_iter().map(|e| e.texto).collect(),
        ..Mensaje::nuevo(
            Rol::Asistente,
            t!("Tampoco empiezo lo que habías dejado para luego. Si lo quieres, púlsalo."),
        )
    });
}

/// Manda lo primero en cuanto no hay nada a medias. Si el asistente ha preguntado algo, eso va antes.
pub(super) fn seguir(s: &mut State) -> bool {
    let ocupado = s.pensando
        || ocupada(s).is_some()
        || espera_permiso(s)
        || s.agente.manos.ocupadas()
        || espera_respuesta(s).is_some()
        // Puede abrir otro cuadro, y se llevaría el que se está leyendo.
        || s.dialogo.is_some();
    if ocupado || s.agente.luego.is_empty() {
        return false;
    }
    let Espera { texto, movil } = s.agente.luego.remove(0);
    let a_medio = std::mem::replace(&mut s.borrador, TextEdit::new(&texto));
    let hablaba = std::mem::replace(&mut s.casa.movil.habla, movil);
    crate::runtime::preguntar(s);
    s.casa.movil.habla = hablaba;
    s.borrador = a_medio;
    true
}
