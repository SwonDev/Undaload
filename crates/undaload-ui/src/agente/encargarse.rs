//! «Encárgate de todo», visto desde la app: quién lo enciende, hasta cuándo vale, y cómo se deshace lo que se hizo así.
//! Qué se hace entonces sin preguntar lo decide `undaload_brain::agente::permiso`; aquí solo se le dice si está puesto,
//! cada vez que se mide algo: al apagarlo deja de valer en el acto.

use std::time::{Duration, Instant};

use undaload_brain::acciones::Faena;
use undaload_brain::agente::Encargado;
use undaload_brain::agente::encargarse::{Cuanto, lo_deja};
use undaload_brain::agente::orden::{Ajuste, Orden};

use super::asas::Cosa;
use super::hacer;
use super::{Trabajo, trabajo};
use crate::biblioteca::acciones::{self, Vuelta};
use crate::encargo::Encargo;
use crate::errores::Sujeto;
use crate::formato;
use crate::manejo::Guiado;
use crate::runtime;
use crate::state::{State, Tono};
use crate::theme::Tema;

/// Lo que dura «un rato».
const RATO: Duration = Duration::from_secs(60 * 60);

/// Un rato en el que se encarga de todo.
#[derive(Clone, Debug)]
pub struct Rato {
    hasta: Instant,
    /// La hora a la que acaba, para decirla.
    hora: String,
}

/// Hasta cuándo vale lo que se ha dejado encargado con una tarea.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plazo {
    /// Hasta que acabe.
    EstaTarea,
    /// Hasta entonces, aunque la tarea siga: después vuelve a preguntar.
    Hasta(Instant),
}

impl Plazo {
    fn sigue(self) -> bool {
        match self {
            Self::EstaTarea => true,
            Self::Hasta(cuando) => Instant::now() < cuando,
        }
    }
}

/// Con «Encargarse» puesto, por qué se pregunta algo ahora. Nada si no se está preguntando.
#[must_use]
pub fn que_lo_frena(s: &State) -> Option<String> {
    use undaload_brain::agente::permiso::Porque;
    let t = s.agente.trabajos.iter().find(|t| t.permiso.is_some())?;
    let p = t.permiso.as_ref()?;
    Some(match (&t.topes.cual, p.porque) {
        (_, Porque::TrasLeer | Porque::SaleAlgo) => {
            t!("Me encargo de lo demás. Esto te lo pregunto porque antes he leído algo de otros.")
                .to_owned()
        }
        (Some(cual), _) => {
            tf!("Me encargo de lo demás. Esto te lo pregunto porque has dicho «{cual}».")
        }
        (None, _) => t!("Me encargo de lo demás. Esto lo decides siempre tú.").to_owned(),
    })
}

/// Cómo está puesto, para enseñarlo. Nada si no lo está.
#[must_use]
pub fn puesto(s: &State) -> Option<String> {
    if s.preferencias.encargarse {
        return Some(t!("Hasta que lo quites").to_owned());
    }
    if let Some(rato) = en_el_rato(s) {
        return Some(if rato.hora.starts_with("1:") {
            tf!("Hasta la {}", rato.hora)
        } else {
            tf!("Hasta las {}", rato.hora)
        });
    }
    let suyo = |t: &&Trabajo| {
        t.encargado.is_some_and(Plazo::sigue)
            && (t.en_marcha() || super::espera_respuesta(s) == Some(t.id))
    };
    let alguno = s.agente.trabajos.iter().any(|t| suyo(&t));
    alguno.then(|| t!("Solo en este encargo").to_owned())
}

fn en_el_rato(s: &State) -> Option<&Rato> {
    s.agente.rato.as_ref().filter(|r| Instant::now() < r.hasta)
}

/// ¿Lleva así lo que se pida ahora, sin que haga falta decirlo otra vez?
#[must_use]
pub fn de_seguido(s: &State) -> bool {
    s.preferencias.encargarse || en_el_rato(s).is_some()
}

/// Vale para esa tarea.
pub(super) fn vale(s: &State, id: u64) -> bool {
    let suya = |t: &Trabajo| t.id == id && t.encargado.is_some_and(Plazo::sigue);
    de_seguido(s) || s.agente.trabajos.iter().any(suya)
}

/// En esa tarea, un cambio que se ve y se devuelve no se pregunta: ni con algo de otros leído, ni pedido desde un móvil,
/// que ahí no hay nadie mirando la ventana.
pub(super) fn sin_mirar(s: &State, id: u64) -> bool {
    let suya = s.agente.trabajos.iter().find(|t| t.id == id);
    vale(s, id) && suya.is_some_and(|t| t.leido().is_empty() && !t.desde_movil)
}

/// Mira si con ese mensaje se lo deja encargado, y hasta cuándo. Solo se llama con lo que ha escrito la persona: pulsar
/// una respuesta que ofrecía el asistente no cuenta. Desde un móvil, solo para lo que acaba de pedir: lo que se quede
/// puesto en el Mac se pone en el Mac. Dice hasta cuándo vale para esta tarea, si vale.
pub(super) fn oir(s: &mut State, texto: &str, de_lejos: bool) -> Option<Plazo> {
    let cuanto = lo_deja(texto)?;
    let hasta = Instant::now() + RATO;
    match cuanto {
        Cuanto::UnRato if !de_lejos => {
            let acaba = crate::consultor::ahora() + RATO.as_secs() as i64;
            s.agente.rato = Some(Rato {
                hasta,
                hora: formato::dia_y_hora(acaba).1,
            });
        }
        Cuanto::Siempre if !de_lejos => runtime::preferir(s, |p| p.encargarse = true),
        _ => {}
    }
    Some(match cuanto {
        Cuanto::UnRato => Plazo::Hasta(hasta),
        _ => Plazo::EstaTarea,
    })
}

/// Como si ya hubiera pasado el rato, para las pruebas.
#[cfg(test)]
pub(super) fn pasa_el_rato(s: &mut State) {
    let ya = Instant::now();
    if let Some(r) = &mut s.agente.rato {
        r.hasta = ya;
    }
    for t in &mut s.agente.trabajos {
        if let Some(Plazo::Hasta(cuando)) = &mut t.encargado {
            *cuando = ya;
        }
    }
}

/// Como si se hubiera dicho en la última tarea, para enseñarlo.
pub(crate) fn de_muestra(s: &mut State) {
    if let Some(t) = s.agente.trabajos.last_mut() {
        (t.encargado, t.con_recibo) = (Some(Plazo::EstaTarea), true);
    }
}

/// El interruptor de Ajustes.
pub fn alternar(s: &mut State) {
    if s.preferencias.encargarse {
        quitar(s);
    } else {
        runtime::preferir(s, |p| p.encargarse = true);
    }
}

/// Se acabó: desde ahora pregunta como siempre, también lo que esté en marcha.
pub fn quitar(s: &mut State) {
    if s.preferencias.encargarse {
        runtime::preferir(s, |p| p.encargarse = false);
    }
    s.agente.rato = None;
    for t in &mut s.agente.trabajos {
        t.encargado = None;
    }
    s.anuncios
        .push(t!("Undine vuelve a preguntarte").to_owned());
}

/// Lo que hay que saber de una orden si se lo ha dejado encargado. Nada, si no.
pub(super) fn medir(s: &State, id: u64, orden: &Orden, sobre: &[Cosa]) -> Option<Encargado> {
    if !vale(s, id) {
        return None;
    }
    let de_lejos = s
        .agente
        .trabajos
        .iter()
        .any(|t| t.id == id && t.desde_movil);
    let pone_o_abre = match orden {
        Orden::Hacer { pasos, .. } | Orden::Bajar { luego: pasos, .. } => pasos
            .iter()
            .any(|p| matches!(p, Faena::Instalar | Faena::Abrir)),
        _ => false,
    };
    let sale_de_aqui = matches!(
        orden,
        Orden::VerApp { .. }
            | Orden::TocarApp { .. }
            | Orden::UsarPagina { .. }
            | Orden::LlevarWeb { .. }
    ) && crate::calidad::servidor_fuera_del_mac(s).is_some();
    // Sin la del router guardada, hace falta ella: va con lo que se le deja para el final.
    let falta_ella = *orden == Orden::PuertosEnSuPagina && !crate::claves::hay_del_router(s);
    // Buscar y mirar lo encontrado no cambia nada: ningún límite obliga a preguntarlo.
    let de_buscar = matches!(
        orden,
        Orden::Buscar(_) | Orden::Filtrar(_) | Orden::Series | Orden::Descargas
    );
    Some(Encargado {
        objetos: sobre.iter().map(hacer::clave_de).collect(),
        aparte: sale_de_aqui
            || falta_ella
            || super::tirar::sin_pedirlo(s, orden, sobre)
            || super::tirar::toca_otra(s, orden, sobre)
            // Con un límite que la app no sabe medir, aunque lo tenga puesto para siempre, se le pregunta.
            || !de_buscar && super::topes(s).is_some_and(|t| t.sin_medir)
            // Ha puesto un tamaño o un formato, y de alguna no consta: lo decide ella.
            || !super::tirar::cabe_en_lo_dicho(s, &hacer::resultados_de(sobre)).unwrap_or_default()
            || de_lejos && (pone_o_abre || hacer::delicada(orden)),
    })
}

/// Los instaladores que ha puesto en marcha esa tarea y esperan a que la persona diga que sí. Escriben en el sistema, y
/// macOS le pedirá la clave de administrador.
pub(super) fn instaladores(s: &State, t: &Trabajo) -> Vec<u64> {
    let suyos = t.pasos.iter().flat_map(|p| &p.encargos);
    suyos
        .copied()
        .filter(|id| !s.agente.por_instalar.contains(id))
        .filter(|id| {
            let es = |e: &&Encargo| e.id == *id && matches!(e.guiado, Some(Guiado::Elegir));
            s.encargos.iter().any(|e| es(&e))
        })
        .collect()
}

/// Ese encargo ya se pregunta, o se preguntará, con los demás de su tarea: en su sitio no se pregunta otra vez.
#[must_use]
pub fn se_pregunta_junto(s: &State, encargo: u64) -> bool {
    let suya = |t: &&Trabajo| t.con_recibo && t.pasos.iter().any(|p| p.encargos.contains(&encargo));
    s.agente.trabajos.iter().any(|t| suya(&t))
}

/// Cómo se cuenta cada uno: qué se instala, quién lo firma y por qué macOS va a pedir la clave.
pub(super) fn contar_instaladores(s: &State, cuales: &[u64]) -> Vec<String> {
    let suyos = s.encargos.iter().filter(|e| cuales.contains(&e.id));
    suyos
        .map(|e| {
            let nombre = e.actual().map(|n| e.pasos[n].nombre.clone());
            tf!(
                "• Instalar «{}»\nLo firma {}. Escribe en carpetas del sistema: por eso macOS te pedirá la clave de \
                 administrador. Undaload no la ve.",
                hacer::corto(&nombre.unwrap_or_default()),
                e.autor().unwrap_or(t!("su autor"))
            )
        })
        .collect()
}

/// Cuántas veces va a preguntar macOS: es él quien pide la clave, y la pide en cada uno.
pub(super) fn cuantas_veces(cuantos: usize) -> String {
    match cuantos {
        0 => String::new(),
        1 => t!("macOS te pedirá permiso una vez.").to_owned(),
        n => tf!("macOS te pedirá permiso {n} veces, una por instalador."),
    }
}

/// Con el sí, se ponen a la cola: dos instaladores a la vez no se sabría cuál pide la clave. Con el no, se dejan.
pub(super) fn contestar_a_los_instaladores(s: &mut State, cuales: &[u64], si: bool) {
    if si {
        s.agente.por_instalar.extend(cuales);
    } else {
        for id in cuales {
            crate::encargo::parar(s, *id);
        }
    }
}

/// Pone en marcha el siguiente, si no hay ninguno a medias. Que uno falle, o que se le diga que no, no para a los demás.
/// Si macOS deja, sigue sus pasos el asistente; si no, se abre y los sigue ella.
pub(super) fn seguir_con_los_instaladores(s: &mut State) -> bool {
    let a_medias = |e: &Encargo| {
        let espera = matches!(e.guiado, None | Some(Guiado::Elegir));
        e.estado == crate::encargo::Estado::EnMarcha && !espera
    };
    if s.agente.por_instalar.is_empty() || s.encargos.iter().any(a_medias) {
        return false;
    }
    let Some(id) = s.agente.por_instalar.pop_front() else {
        return false;
    };
    if crate::manejo::permitido(undaload_manos::instalador::PAQUETE) {
        crate::manejo::dejar(s, id);
    } else {
        crate::manejo::a_mano(s, id);
    }
    true
}

/// Lo de la Biblioteca que ya no se puede deshacer, porque se ha deshecho en otro sitio o se ha vaciado la Papelera, deja
/// de ofrecerse. Dice si ha cambiado algo.
pub(super) fn olvidar_vueltas(s: &mut State) -> bool {
    let mut cambian = Vec::new();
    // Mientras deshace, lo que se ha sacado de la lista puede volver a ella.
    if s.biblioteca.en_marcha.is_some() || s.agente.deshaciendo.is_some() {
        return false;
    }
    let vueltas = &s.biblioteca.vueltas;
    for t in &mut s.agente.trabajos {
        for p in &mut t.pasos {
            let habia = p.vuelta.len();
            p.vuelta.retain(|v| match v {
                DeVuelta::Biblioteca(v) => vueltas.contains(v),
                _ => true,
            });
            if p.vuelta.len() != habia {
                cambian.push(t.id);
            }
        }
    }
    for id in &cambian {
        super::tocar_mensaje(s, *id, |_| {});
    }
    !cambian.is_empty()
}

/// Cómo se deja lo que ha cambiado un paso.
#[derive(Clone, Debug, PartialEq)]
pub enum DeVuelta {
    /// Lo que hizo la Biblioteca.
    Biblioteca(Vuelta),
    /// El tema: el automático no es ni claro ni oscuro.
    Tema(Tema),
    /// Un interruptor de Undaload, como estaba.
    Interruptor(Ajuste, bool),
    /// Un ajuste con valor, como estaba.
    Valor(String, String),
    /// Los límites de velocidad de antes: bajada y subida.
    Limites(u32, u32),
    /// Archivos de la persona que se han movido, copiado, llamado de otra forma o tirado, en ese orden.
    Archivos(Vec<undaload_engines::a_mano::Paso>),
}

impl DeVuelta {
    /// Lo que se hizo, para decir que sigue así.
    fn titulo(&self) -> String {
        match self {
            Self::Biblioteca(v) => v.titulo(),
            Self::Tema(_) => t!("Cambiar el tema").to_owned(),
            Self::Interruptor(cual, antes) => hacer::de_ajuste(*cual, !antes).to_owned(),
            Self::Valor(cual, _) => match super::ajustes::el_de(cual) {
                Ok(a) => (a.nombre)().to_owned(),
                Err(_) => t!("Un ajuste").to_owned(),
            },
            Self::Limites(..) => t!("Límites de velocidad").to_owned(),
            Self::Archivos(pasos) => match pasos.len() {
                1 => t!("Un archivo").to_owned(),
                n => tf!("{n} archivos"),
            },
        }
    }
}

/// Lo que se está dejando como estaba, de uno en uno: lo de los archivos tarda.
#[derive(Debug)]
pub(super) struct Deshaciendo {
    trabajo: u64,
    paso: usize,
    /// Lo que está deshaciendo ahora la Biblioteca, y cuánto tenía por deshacer sin contarlo.
    en_ella: Option<(Vuelta, usize)>,
    /// Lo que no ha vuelto, y si se puede volver a pedir.
    no: Vec<(DeVuelta, bool)>,
}

/// Cómo está ahora lo que esa orden va a cambiar.
pub(super) fn como_estaba(s: &State, orden: &Orden) -> Option<DeVuelta> {
    Some(match orden {
        Orden::Ajustar(Ajuste::Oscuro, _) => DeVuelta::Tema(s.tema),
        Orden::Ajustar(cual, puesto) => {
            let estaba = hacer::esta_puesto(s, *cual);
            (estaba != *puesto).then_some(DeVuelta::Interruptor(*cual, estaba))?
        }
        Orden::PonerAjuste {
            cual,
            valor: Some(_),
        } => {
            let ajuste = super::ajustes::el_de(cual).ok()?;
            DeVuelta::Valor(cual.clone(), ajuste.para_devolver(s))
        }
        Orden::Limitar { cual: None, .. } => {
            DeVuelta::Limites(s.preferencias.bajada_kib, s.preferencias.subida_kib)
        }
        _ => return None,
    })
}

/// ¿Lo que haga queda apuntado en la Biblioteca, y se deshace allí?
pub(super) fn va_a_la_biblioteca(orden: &Orden) -> bool {
    matches!(
        orden,
        Orden::Hacer { .. } | Orden::ConVarias { .. } | Orden::QuitarRepetidas { .. }
    )
}

/// Deja como estaba lo que cambió ese paso, empezando por lo último. Lo que no vuelva se queda apuntado en él: pedirlo otra
/// vez intenta solo eso.
pub fn deshacer(s: &mut State, id: u64, paso: usize) {
    let suyo = trabajo(s, id).and_then(|t| t.pasos.get(paso));
    if suyo.is_none_or(|p| p.vuelta.is_empty()) || s.agente.deshaciendo.is_some() {
        return;
    }
    if s.biblioteca.en_marcha.is_some() {
        s.avisar(
            Tono::Mal(Sujeto::LaApp),
            t!("Ahora no se puede deshacer. Prueba dentro de un momento"),
        );
        return;
    }
    s.agente.deshaciendo = Some(Deshaciendo {
        trabajo: id,
        paso,
        en_ella: None,
        no: Vec::new(),
    });
    seguir_deshaciendo(s);
}

/// Sigue con lo que quede por deshacer, si la Biblioteca ha acabado con lo suyo. Dice si ha hecho algo.
pub(super) fn seguir_deshaciendo(s: &mut State) -> bool {
    if s.biblioteca.en_marcha.is_some() {
        return false;
    }
    let Some(mut d) = s.agente.deshaciendo.take() else {
        return false;
    };
    if let Some((v, tenia)) = d.en_ella.take()
        && s.biblioteca.ultimo == Some(false)
    {
        // Lo que falta lo ha dejado ella en su lista, y puede no ser lo mismo: si han vuelto algunos, solo quedan los otros.
        let queda = s
            .biblioteca
            .vueltas
            .last()
            .filter(|_| s.biblioteca.vueltas.len() > tenia);
        let se_puede = queda.is_some();
        d.no.push((DeVuelta::Biblioteca(queda.cloned().unwrap_or(v)), se_puede));
    }
    loop {
        let suyo = trabajo(s, d.trabajo).and_then(|t| t.pasos.get_mut(d.paso));
        let Some(vuelta) = suyo.and_then(|p| p.vuelta.pop()) else {
            break;
        };
        let vuelve = match &vuelta {
            DeVuelta::Archivos(pasos) => {
                // Del último al primero; lo que no vuelva se queda para otra vez.
                let no_vuelve = |p: &&undaload_engines::a_mano::Paso| {
                    undaload_engines::a_mano::devolver(p).is_err()
                };
                let mut faltan: Vec<_> = pasos.iter().rev().filter(no_vuelve).cloned().collect();
                faltan.reverse();
                if !faltan.is_empty() {
                    d.no.push((DeVuelta::Archivos(faltan), true));
                }
                true
            }
            DeVuelta::Biblioteca(v) => {
                let empieza = acciones::deshacer_esta(s, v);
                if empieza && s.biblioteca.en_marcha.is_some() {
                    d.en_ella = Some((v.clone(), s.biblioteca.vueltas.len()));
                    s.agente.deshaciendo = Some(d);
                    return true;
                }
                // Si ya no está en su lista, se ha deshecho en otro sitio.
                empieza || !s.biblioteca.vueltas.contains(v)
            }
            DeVuelta::Tema(antes) => {
                crate::ordenes::poner_tema(s, *antes);
                true
            }
            DeVuelta::Interruptor(cual, antes) => hacer::ajustar(s, *cual, *antes).is_ok(),
            DeVuelta::Valor(cual, antes) => {
                super::ajustes::el_de(cual).is_ok_and(|a| a.cambiar(s, antes).is_ok())
            }
            DeVuelta::Limites(bajada, subida) => {
                runtime::preferir(s, |p| (p.bajada_kib, p.subida_kib) = (*bajada, *subida));
                runtime::aplicar_limites(s);
                true
            }
        };
        if !vuelve {
            d.no.push((vuelta, true));
        }
    }
    acabar_de_deshacer(s, d);
    true
}

/// Dice cómo ha quedado y, si algo no ha vuelto, qué es.
fn acabar_de_deshacer(s: &mut State, d: Deshaciendo) {
    /// Los que se nombran; los demás se cuentan.
    const NOMBRADOS: usize = 3;
    let (id, paso, mut quedan) = (d.trabajo, d.paso, d.no);
    quedan.reverse();
    let mut cuales: Vec<String> = quedan.iter().map(|(v, _)| v.titulo()).collect();
    let cuantos = cuales.len();
    cuales.dedup();
    let nota = if cuales.is_empty() {
        t!("Está como antes.").to_owned()
    } else {
        tf!("Queda sin deshacer: {}", cuales.join(", "))
    };
    let Some(p) = trabajo(s, id).and_then(|t| t.pasos.get_mut(paso)) else {
        return;
    };
    p.vuelta = quedan
        .into_iter()
        .filter_map(|(v, se_puede)| se_puede.then_some(v))
        .collect();
    let se_puede = !p.vuelta.is_empty();
    p.nota.clone_from(&nota);
    if cuantos > 0 {
        let (texto, detalle) = if cuantos == 1 {
            (nota, String::new())
        } else {
            let sobran = cuales.len().saturating_sub(NOMBRADOS);
            cuales.truncate(NOMBRADOS);
            if sobran > 0 {
                cuales.push(tf!("Y {} más", sobran));
            }
            (
                tf!("Quedan {cuantos} cambios sin deshacer"),
                cuales.join("\n"),
            )
        };
        s.poner_aviso(crate::errores::Aviso {
            texto,
            detalle,
            tono: Tono::Mal(Sujeto::LaApp),
            hasta: None,
            lleva: se_puede.then_some(crate::errores::Lleva::SeguirDeshaciendo(id, paso)),
        });
    }
    super::tocar_mensaje(s, id, |_| {});
}
