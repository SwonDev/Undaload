//! Una herramienta de la app, suelta, para el modelo que lleva la conversación. Va con los permisos de siempre y sus pasos se ven en un
//! mensaje, uno por petición. Aquí no hay nadie más pensando: se hace lo que se pide y se cuenta lo que ha pasado.

use std::collections::VecDeque;

use undaload_brain::agente::cerebro::Dicho;
use undaload_brain::agente::encargarse::lo_dicho_ahora;
use undaload_brain::agente::orden::{De, Orden};
use undaload_brain::agente::permiso::Permisos;
use undaload_brain::agente::recibo::Recibo;
use undaload_brain::agente::{Llamada, Tarea, una_sola};
use undaload_sources::rank;

use super::asas::{Asas, Cosa};
use super::{
    DePaso, Estado, Paso, Pedido, Puente, acabar, encargarse, poner_trabajo, tocar_mensaje, trabajo,
};
use crate::con_un_si;
use crate::directo::MirarCarpeta;
use crate::state::{Rol, State};

#[derive(Debug, Default)]
pub(crate) struct Sueltas {
    /// Los pasos de ahora: su trabajo, y de qué mensaje de la persona es.
    va: Option<(u64, usize)>,
    /// La que se está haciendo.
    haciendo: Option<String>,
    cola: VecDeque<Llamada>,
    /// Las que esperan un permiso de una petición de antes: su trabajo y la llamada. La persona ha escrito otra cosa, y eso no espera detrás.
    apartadas: Vec<(u64, String)>,
    /// Con qué se nombra cada cosa, en toda la conversación.
    asas: Asas,
    /// Las direcciones que han salido en internet y se han pedido abrir: se va a ellas como a las que dice la persona.
    pub(super) salidas: Vec<String>,
    /// Lo que se ha leído de otros en esta conversación: de dónde.
    leido: Vec<String>,
    /// La última petición en la que se ha tocado algo suyo.
    tocado: Option<usize>,
    /// Lo que ha hecho quien lleva la conversación mientras otra seguía a medias: se apunta detrás de ella.
    por_apuntar: Vec<(String, Recibo)>,
    /// Las que ha pedido otro programa y aún no se han hecho.
    de_otro_programa: Vec<String>,
}

/// Se ha leído eso, que lo ha escrito otro. Desde ahora lo que no tenga vuelta atrás dice de dónde ha podido salir la idea.
pub(crate) fn ha_leido(s: &mut State, que: &str) {
    let leido = &mut s.agente.sueltas.leido;
    if !leido.iter().any(|l| l == que) {
        leido.push(que.to_owned());
    }
}

/// De dónde es lo que hay escrito por otros en esta conversación. También lo que se leyó antes de cerrarla: eso se queda en sus mensajes.
pub(crate) fn lo_leido(s: &State) -> Vec<String> {
    let mut hay: Vec<String> = Vec::new();
    let suyos = s.mensajes.iter().flat_map(|m| &m.leido);
    for que in suyos.chain(&s.agente.sueltas.leido) {
        if !hay.contains(que) {
            hay.push(que.clone());
        }
    }
    hay
}

fn lo_que_se_le_dijo(s: &State, pregunta: usize) -> &str {
    let suyos = s.mensajes[..pregunta].iter();
    let ultimo = suyos.rev().find(|m| m.rol == Rol::Asistente);
    ultimo.map_or("", |m| m.texto.as_str())
}

/// Con algo de otros leído, ¿lo que se va a hacer no lo ha pedido ella ahora? `como` son maneras de decirlo.
pub(crate) fn puede_ser_ajeno(s: &State, pregunta: usize, como: &[&str]) -> bool {
    let Some(m) = s.mensajes.get(pregunta).filter(|_| hay_algo_leido(s)) else {
        return false;
    };
    let dicho = lo_dicho_ahora(&m.texto, lo_que_se_le_dijo(s, pregunta));
    !con_un_si::lo_pide(dicho, como)
}

/// ¿Hay algo escrito por otros en esta conversación?
pub(crate) fn hay_algo_leido(s: &State) -> bool {
    !s.agente.sueltas.leido.is_empty() || s.mensajes.iter().any(|m| !m.leido.is_empty())
}

/// ¿No se ha tocado aún nada suyo en esta petición? Si no se sabe de qué petición es, no lo es.
pub(super) fn es_lo_primero(s: &State) -> bool {
    let sueltas = &s.agente.sueltas;
    sueltas.va.is_some_and(|(_, de)| sueltas.tocado != Some(de))
}

pub(super) fn ya_ha_tocado(s: &mut State) {
    s.agente.sueltas.tocado = s.agente.sueltas.va.map(|(_, de)| de);
}

/// Lo de la Biblioteca que lleva ese número: «b3».
pub(crate) fn la_suya(s: &State, id: &str) -> Option<i64> {
    let asa = undaload_brain::agente::orden::Asa::leer(id)?;
    let va = s.agente.sueltas.va.map(|(id, _)| id);
    let de_ahora = s.agente.trabajos.iter().find(|t| Some(t.id) == va);
    let asas = de_ahora.map_or(&s.agente.sueltas.asas, |t| &t.asas);
    match asas.cosa(asa) {
        Ok(Cosa::Suya(id, _)) => Some(*id),
        _ => None,
    }
}

/// Lo que dice, sin los números que se le han dado para nombrar las cosas.
pub(crate) fn sin_numeros(s: &State, texto: &str) -> String {
    let va = s.agente.sueltas.va.map(|(id, _)| id);
    let de_ahora = s.agente.trabajos.iter().find(|t| Some(t.id) == va);
    let asas = de_ahora.map_or(&s.agente.sueltas.asas, |t| &t.asas);
    asas.sin_numeros(s, texto)
}

/// Lo pone detrás de lo que se esté haciendo. Al acabar se le cuenta al modelo.
pub(crate) fn pedir(s: &mut State, pregunta: usize, l: Llamada, sale: Option<String>) {
    s.agente.sueltas.salidas.extend(sale);
    if crate::directo::es_de_fuera(s) {
        s.agente.sueltas.de_otro_programa.push(l.id.clone());
    }
    los_pasos_de(s, pregunta);
    s.agente.sueltas.cola.push_back(l);
    siguiente(s);
}

/// Lo que ha hecho sin pasar por aquí, entre los demás pasos de esa petición: la persona ve cómo ha quedado igual que el modelo.
pub(crate) fn consta(s: &mut State, pregunta: usize, que: String, recibo: Recibo) {
    if s.agente.sueltas.haciendo.is_some() {
        s.agente.sueltas.por_apuntar.push((que, recibo));
        return;
    }
    los_pasos_de(s, pregunta);
    apuntar(s, que, recibo);
}

fn apuntar(s: &mut State, que: String, recibo: Recibo) {
    let Some((id, _)) = s.agente.sueltas.va else {
        return;
    };
    let Some(t) = trabajo(s, id) else { return };
    t.estado = Estado::Hecha;
    let mut paso = Paso::nuevo(&crate::icons::HECHO, que, false);
    paso.marcha = DePaso::de(Some(&recibo));
    paso.queda = Some(recibo);
    // Lo que no salió y ha vuelto a probar se cuenta una vez, como haya acabado.
    let otra_vez = |p: &Paso| p.que == paso.que && p.marcha == DePaso::Fallido;
    t.pasos.retain(|p| !otra_vez(p));
    t.pasos.push(paso);
    tocar_mensaje(s, id, |_| {});
}

/// Ha contestado en el cuadro que se le abrió: su paso deja de decir que le toca. `paso`, lo que se dijo al abrirlo.
pub(crate) fn ya_contesto(s: &mut State, paso: &str, queda: Recibo) -> bool {
    let suyo =
        |p: &Paso| matches!(&p.queda, Some(Recibo::FaltaElla(d)) if !d.is_empty() && d == paso);
    let mut tareas = s.agente.trabajos.iter_mut().rev();
    let Some((id, p)) =
        tareas.find_map(|t| Some((t.id, t.pasos.iter_mut().rev().find(|p| suyo(p))?)))
    else {
        return false;
    };
    p.marcha = match &queda {
        // Cerrarlo es decidirlo: no es que no se haya podido.
        Recibo::NoHecho(_) => DePaso::SinHacer,
        otro => DePaso::de(Some(otro)),
    };
    p.queda = Some(queda);
    tocar_mensaje(s, id, |_| {});
    true
}

fn tarea_de(s: &State, pregunta: usize, peticion: &str) -> Tarea {
    // Un «sí» contesta a esto.
    let antes = vec![Dicho::Asistente {
        texto: lo_que_se_le_dijo(s, pregunta).to_owned(),
        llamadas: Vec::new(),
    }];
    Tarea::nueva(peticion, &super::escrito(s), antes, Permisos::default())
}

/// ¿Va esa orden sin preguntar? Lo decide quien lleva los permisos, para lo que aquí se hace por un camino más corto.
pub(crate) fn va_sin_preguntar(
    s: &State,
    pregunta: usize,
    nombre: &str,
    paso: Option<&str>,
) -> bool {
    let mut pide = serde_json::json!({"id": "d1"});
    if let Some(paso) = paso {
        pide["pasos"] = serde_json::json!([paso]);
    }
    let (Ok(orden), Some(m)) = (
        Orden::leer(nombre, &pide.to_string()),
        s.mensajes.get(pregunta),
    ) else {
        return false;
    };
    let mut tarea = tarea_de(s, pregunta, &m.texto);
    // Que se borra se le enseña después, con su «Deshacer»: eso no es preguntarlo.
    lo_leido(s)
        .into_iter()
        .for_each(|que| tarea.permisos.marcar(que));
    let de_lejos = m.desde_movil && super::hacer::delicada(&orden);
    undaload_brain::agente::va_sin_preguntar(&tarea, &orden, de_lejos)
}

/// Los pasos de esa petición, con su mensaje. Mientras haya algo de la anterior a medias siguen siendo los suyos.
fn los_pasos_de(s: &mut State, pregunta: usize) {
    let de_otra = s.agente.sueltas.va.is_none_or(|(_, de)| de != pregunta);
    if de_otra && s.agente.sueltas.haciendo.is_none() {
        cerrar(s, Estado::Hecha);
        // Lo que pide otro programa no es la persona dejando nada en sus manos.
        let de_fuera = crate::directo::es_de_fuera(s);
        let peticion = if de_fuera {
            String::new()
        } else {
            s.mensajes[pregunta].texto.clone()
        };
        let de_lejos = s.mensajes[pregunta].desde_movil;
        // Ni un botón ni un encargo de cada día lo ha escrito ella ahora: no la dejan en manos de nadie.
        let suyo = !de_fuera && !s.mensajes[pregunta].elegido;
        let encargado = suyo
            .then(|| encargarse::oir(s, &peticion, de_lejos))
            .flatten();
        let asas = std::mem::take(&mut s.agente.sueltas.asas);
        let tarea = tarea_de(s, pregunta, &peticion);
        crate::navegador::puente::otra_tarea(s);
        let id = poner_trabajo(s, pregunta, asas, Box::new(tarea), encargado);
        s.agente.sueltas.va = Some((id, pregunta));
    }
}

fn siguiente(s: &mut State) {
    let sueltas = &mut s.agente.sueltas;
    if sueltas.haciendo.is_some() {
        return;
    }
    let Some((id, _)) = sueltas.va else { return };
    let Some(l) = sueltas.cola.pop_front() else {
        return;
    };
    sueltas.haciendo = Some(l.id.clone());
    let suyas = &mut sueltas.de_otro_programa;
    let de_otro = suyas.iter().position(|id| *id == l.id);
    let de_otro = de_otro.map(|n| suyas.swap_remove(n)).is_some();
    let busca = MirarCarpeta::de_otro(s, &l).filter(|_| de_otro);
    // «d2» es la misma aquí y en la lista de Descargas que ya ha leído.
    let suyas: Vec<Cosa> = s
        .unico
        .suyas
        .iter()
        .map(|clave| {
            let titulo = s.fila_por_id(clave).map(|f| f.titulo());
            Cosa::Descarga(clave.clone(), titulo.unwrap_or_default())
        })
        .collect();
    let leido = lo_leido(s);
    let pide_anadir = pide_anadir(s, &l);
    crate::claves::es_para(s, id);
    let manos = Puente {
        id,
        buzon: s.entorno.buzon(),
    };
    let Some(t) = trabajo(s, id) else { return };
    for (n, cosa) in suyas.into_iter().enumerate() {
        t.asas.fijar(n as u32 + 1, cosa);
    }
    let Some(mut tarea) = t.tarea.clone() else {
        return;
    };
    for que in leido {
        if !tarea.permisos.leido().contains(&que) {
            tarea.permisos.marcar(que);
        }
    }
    t.estado = Estado::EnMarcha;
    // Quien la mide mira la que está guardada: tiene que llevar ya la marca.
    t.tarea = Some(tarea.clone());
    tarea.pide_anadir = l.nombre == "fuentes" && pide_anadir;
    tarea.de_otro_programa = de_otro;
    let hilo = s.entorno.lanzar_cortable(async move {
        let dice = match busca {
            Some(busca) => busca.para_otro(&manos, &tarea).await,
            None => una_sola(&manos, &mut tarea, &l).await.0,
        };
        manos.pedir(Pedido::Suelta(l.id, dice, tarea));
    });
    if let Some(t) = trabajo(s, id) {
        t.hilo = Some(hilo);
    }
    tocar_mensaje(s, id, |_| {});
}

/// ¿Ha pedido ella que se añada, o ha dicho que sí a la que se le acaba de ofrecer por su nombre?
fn pide_anadir(s: &State, l: &Llamada) -> bool {
    let Some(i) = s.agente.sueltas.va.map(|(_, i)| i) else {
        return false;
    };
    let Some(dicho) = s.mensajes.get(i).map(|m| m.texto.as_str()) else {
        return false;
    };
    const COMO: [&str; 12] = [
        "anad", "añad", "agreg", "incorpor", "=add", "=ponla", "=ponlo", "=metela", "=metelo",
        "添加", "加上", "加到",
    ];
    if con_un_si::lo_pide(dicho, &COMO) {
        return true;
    }
    if !undaload_brain::acciones::es_si(dicho) {
        return false;
    }
    let pide: serde_json::Value = serde_json::from_str(&l.argumentos).unwrap_or_default();
    let donde = pide["donde"][0].as_str().unwrap_or_default();
    let suya = crate::directo::web_que_ha_salido(s, donde).unwrap_or_else(|| donde.to_owned());
    let sitio = undaload_navega::direccion::sitio(&suya).unwrap_or(suya);
    let nombre = sitio.split('.').next().unwrap_or_default().to_lowercase();
    let ofrecido = s
        .mensajes
        .iter()
        .take(i)
        .rfind(|m| m.rol == crate::state::Rol::Asistente);
    nombre.len() > 2
        && ofrecido.is_some_and(|m| {
            rank::plegar(&m.texto)
                .to_lowercase()
                .replace(' ', "")
                .contains(&nombre)
        })
}

/// Ha acabado: se le cuenta a quien la pidió y se sigue con la siguiente.
pub(super) fn hecha(s: &mut State, id: u64, llamada: &str, dice: String, tarea: Box<Tarea>) {
    let mut apartadas = s.agente.sueltas.apartadas.iter();
    let apartada = apartadas.position(|(de, l)| *de == id && l == llamada);
    // Se paró, y ahora se está con otra: lo que llega tarde no la da por acabada.
    if apartada.is_none() && s.agente.sueltas.haciendo.as_deref() != Some(llamada) {
        return;
    }
    let leido = tarea.permisos.leido().to_vec();
    if let Some(t) = trabajo(s, id) {
        t.tarea = Some(tarea);
        t.estado = Estado::Hecha;
        t.hilo = None;
        // Las descargas que haya nombrado por primera vez siguen con ese número.
        let nuevas = t.asas.descargas();
        let ya = s.unico.suyas.len();
        s.unico.suyas.extend(nuevas.into_iter().skip(ya));
    }
    for que in &leido {
        ha_leido(s, que);
        crate::directo::ha_leido(s);
    }
    tocar_mensaje(s, id, |m| m.leido = leido);
    if let Some(n) = apartada {
        // Ha contestado al permiso después de hablar de otra cosa. Lo de ahora sigue por su lado, y conoce lo que haya salido aquí.
        s.agente.sueltas.apartadas.remove(n);
        let suyas = trabajo(s, id).map(|t| t.asas.clone()).unwrap_or_default();
        let de_ahora = s.agente.sueltas.va.map(|(de, _)| de);
        let dice = match de_ahora.and_then(|de| trabajo(s, de)) {
            Some(t) => t.asas.juntar(&suyas, &dice),
            None => s.agente.sueltas.asas.juntar(&suyas, &dice),
        };
        acabar(s, id, Estado::Hecha);
        return crate::directo::contesta(s, llamada, dice);
    }
    s.agente.sueltas.haciendo = None;
    for (que, recibo) in std::mem::take(&mut s.agente.sueltas.por_apuntar) {
        apuntar(s, que, recibo);
    }
    crate::directo::contesta(s, llamada, dice);
    siguiente(s);
}

/// Lo de esa petición se queda como está, y lo que tuviera abierto se cierra.
fn cerrar(s: &mut State, estado: Estado) {
    let Some((id, _)) = s.agente.sueltas.va.take() else {
        return;
    };
    acabar(s, id, estado);
    if let Some(t) = trabajo(s, id) {
        let asas = t.asas.clone();
        s.agente.sueltas.asas = asas;
    }
}

/// Hay un permiso por contestar y ella ha escrito otra cosa. El permiso se queda delante, para cuando lo conteste; lo que se pida ahora va por
/// su lado. Da lo que esperaba detrás y ya no se va a hacer.
pub(crate) fn apartar_la_que_espera(s: &mut State) -> Vec<String> {
    let Some((id, _)) = s.agente.sueltas.va else {
        return Vec::new();
    };
    let suyas = trabajo(s, id)
        .filter(|t| t.permiso.is_some())
        .map(|t| t.asas.clone());
    let Some(asas) = suyas else {
        return Vec::new();
    };
    let sueltas = &mut s.agente.sueltas;
    sueltas.va = None;
    sueltas.asas = asas;
    if let Some(llamada) = sueltas.haciendo.take() {
        sueltas.apartadas.push((id, llamada));
    }
    std::mem::take(&mut sueltas.cola)
        .into_iter()
        .map(|l| l.id)
        .collect()
}

/// ¿Es esa llamada la que tiene un permiso por contestar?
pub(crate) fn es_la_que_pregunta(s: &State, llamada: &str) -> bool {
    let sueltas = &s.agente.sueltas;
    let suya = |id: u64| s.agente.trabajos.iter().find(|t| t.id == id);
    sueltas.haciendo.as_deref() == Some(llamada)
        && sueltas
            .va
            .and_then(|(id, _)| suya(id))
            .is_some_and(|t| t.permiso.is_some())
}

/// ¿Es un permiso lo último que se le ha preguntado? Solo entonces un «vale» escrito es para él. Si después se ha hablado de otra cosa hay
/// que pulsarlo: ese «vale» puede ser para lo otro, y borrar o mandar algo fuera no se hace por si acaso.
pub(crate) fn pregunta_ahora(s: &State) -> bool {
    let de_antes = |id: u64| s.agente.sueltas.apartadas.iter().any(|(a, _)| *a == id);
    let mut esperan = s.agente.trabajos.iter().filter(|t| t.permiso.is_some());
    let hay = super::espera_permiso(s);
    hay && !esperan.any(|t| de_antes(t.id))
}

/// Se ha parado esa tarea desde su botón. Si era la de la charla, no puede quedar nada esperándola: lo siguiente que se pidiera se quedaría
/// detrás de ella para siempre. Dice si lo era.
pub(super) fn soltar(s: &mut State, id: u64) -> bool {
    let apartadas = s.agente.sueltas.apartadas.len();
    s.agente.sueltas.apartadas.retain(|(suya, _)| *suya != id);
    if s.agente.sueltas.va.is_none_or(|(suya, _)| suya != id) {
        return s.agente.sueltas.apartadas.len() < apartadas;
    }
    if let Some(t) = trabajo(s, id) {
        let asas = t.asas.clone();
        s.agente.sueltas.asas = asas;
    }
    let sueltas = &mut s.agente.sueltas;
    (sueltas.va, sueltas.haciendo) = (None, None);
    sueltas.cola.clear();
    true
}

/// La persona lo ha parado.
pub(crate) fn parar(s: &mut State) {
    crate::reproduccion::antes::dejar(s);
    s.agente.sueltas.cola.clear();
    for (id, _) in std::mem::take(&mut s.agente.sueltas.apartadas) {
        if let Some(hilo) = trabajo(s, id).and_then(|t| t.hilo.take()) {
            hilo.abort();
        }
        acabar(s, id, Estado::Parada);
    }
    if s.agente.sueltas.haciendo.take().is_none() {
        return;
    }
    let suyo = s.agente.sueltas.va.and_then(|(id, _)| trabajo(s, id));
    if let Some(hilo) = suyo.and_then(|t| t.hilo.take()) {
        hilo.abort();
    }
    cerrar(s, Estado::Parada);
}

/// Otra conversación.
pub(crate) fn olvidar(s: &mut State) {
    cerrar(s, Estado::Hecha);
    s.agente.sueltas = Sueltas::default();
    s.agente.manos.olvidar();
}

impl Asas {
    /// Esa cosa lleva ese número, aunque aquí no se haya nombrado antes.
    fn fijar(&mut self, n: u32, cosa: Cosa) {
        self.poner(De::Descarga, n, cosa);
    }

    /// Las descargas nombradas, por su número.
    fn descargas(&self) -> Vec<String> {
        self.de_descarga().map(str::to_owned).collect()
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::state::{Mensaje, Rol};

    /// Desde un móvil, lo que cambia algo espera en el Mac: también lo que no se le ocurrió a nadie apuntar.
    #[test]
    fn de_lejos_solo_se_cuida_de_las_descargas() {
        let de_lejos = |nombre: &str, con: &str| {
            let orden = Orden::leer(nombre, con).unwrap_or_else(|e| panic!("{nombre}: {e}"));
            !super::super::hacer::delicada(&orden)
        };
        for (nombre, con) in [
            ("con_varias", r#"{"clase":"peliculas","que":"papelera"}"#),
            ("quitar_repetidas", r#"{"ids":["b1"]}"#),
            ("ajustar", r#"{"ajuste":"busqueda_privada","puesto":false}"#),
            ("menu", r#"{"orden":"al-acabar-apagar"}"#),
            ("hacer", r#"{"id":"d1","pasos":["papelera"]}"#),
            ("hacer", r#"{"id":"d1","pasos":["ver","abrir"]}"#),
            ("archivos", r#"{"que":"ver","carpeta":"~/Documents"}"#),
            ("biblioteca", r#"{"que":"vaciar_papelera"}"#),
        ] {
            assert!(!de_lejos(nombre, con), "{nombre} {con}");
        }
        for (nombre, con) in [
            ("pausar", r#"{"id":"d1"}"#),
            ("seguir", r#"{"id":"d1"}"#),
            ("hacer", r#"{"id":"d1","pasos":["ver"]}"#),
            ("espacio", "{}"),
        ] {
            assert!(de_lejos(nombre, con), "{nombre} {con}");
        }
    }

    #[test]
    fn anadela_ya_es_un_si_y_otra_cosa_no() {
        let l = Llamada {
            id: "c1".to_owned(),
            nombre: "fuentes".to_owned(),
            argumentos: r#"{"que":"anadir","donde":["manuales.example"]}"#.to_owned(),
        };
        for (ofrece, dice, vale) in [
            ("", "añádela", true),
            ("", "puedes añadir algun sitio d manuales?", true),
            ("", "add it please", true),
            ("", "no la añadas", false),
            ("¿Añado Manuales, para buscar ahí?", "sí", true),
            ("¿Te busco otro?", "sí", false),
            ("Está en Manuales.", "gracias", false),
        ] {
            let mut s = State::default();
            s.mensajes.push(Mensaje::nuevo(Rol::Asistente, ofrece));
            s.mensajes.push(Mensaje::nuevo(Rol::Usuario, dice));
            s.agente.sueltas.va = Some((1, 1));
            assert_eq!(pide_anadir(&s, &l), vale, "{ofrece} · {dice}");
        }
    }
}
