//! Lo que se le ha pedido al asistente mientras no hay modelo que lo atienda: no cabe en la memoria, o lo tiene ocupado
//! otra app. No se pierde nada: espera aquí, en orden, y sigue solo en cuanto se puede.
//!
//! Esperar es mirar un número del sistema cada pocos segundos. A un gestor de modelos no se le pide nada para probar:
//! cada petición puede hacer que otro programa de la persona suelte el suyo. Mientras se espera, la persona puede
//! seguir con todo lo que la app entiende sin modelo.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use tokio::task::AbortHandle;
use undaload_brain::Assistant;
use undaload_brain::assistant::{Decision, SearchPlan, a_falta_de_modelo, sin_modelo, tal_cual};
use undaload_brain::client::ChatError;
use undaload_brain::memoria::Falta;

use crate::chat::Preguntado;
use crate::errores::Sujeto;
use crate::runtime::{self, Evento};
use crate::state::{Mensaje, Rol, State, Tono};

/// Si vuelve a no caber al poco de seguir, es la misma espera.
const LA_MISMA: Duration = Duration::from_secs(60);
/// Lo que lleva pensando cuando sale el botón de parar: en lo que contesta al instante solo parpadearía.
const PARA_PARAR: Duration = Duration::from_millis(500);

/// Algo que necesita al modelo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Que {
    /// La pregunta de ese mensaje.
    Pregunta(usize),
    /// Una tarea que se ha quedado a mitad.
    Tarea(u64),
}

/// En qué anda lo primero de la cola.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Estado {
    /// No hay nada en la cola.
    #[default]
    Nada,
    /// Se le ha preguntado al modelo.
    Preguntando,
    /// Se le ha preguntado, y antes va lo de otra app.
    Ocupado,
    /// No cabe: se ha soltado lo que no hacía falta y se mira si con eso basta. Aún no se dice nada.
    HaciendoSitio(Falta),
    /// No cabe, y se espera a que quepa.
    SinSitio(Falta),
    /// Ya se puede seguir, en cuanto no haya otra cosa en marcha.
    Listo,
}

/// Lo que se ha visto al mirar si ya cabe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mirado {
    /// Ya cabe. Falso, si no se sabe y solo toca probar.
    Cabe(bool),
    /// Ni soltando lo nuestro.
    Sigue,
    /// Se ha esperado bastante.
    Basta,
}

/// Lo que espera al modelo.
#[derive(Default)]
pub struct Hueco {
    cola: VecDeque<Que>,
    estado: Estado,
    /// La vez de ahora: lo que llegue de otra no vale.
    vez: u64,
    hilo: Option<AbortHandle>,
    /// Con lo que se preguntó: entre tanto se ha podido hablar de otras descargas.
    preguntado: Option<Preguntado>,
    /// Desde cuándo se espera, y cuándo se volvió a intentar.
    desde: Option<Instant>,
    relanzado: Option<Instant>,
    /// El vídeo parado que se ha cerrado para hacer sitio.
    video: Option<String>,
    /// Veces que ha acabado cabiendo.
    pub(crate) cupo: u32,
    /// Desde cuándo piensa, y si ya se enseña con qué pararlo.
    piensa_desde: Option<Instant>,
    se_para: bool,
    /// Las preguntas de esta conversación que ha parado la persona.
    paradas: Vec<usize>,
}

/// Lo que se enseña mientras se espera.
#[derive(Clone, Debug, PartialEq)]
pub struct Espera {
    /// Por qué no cabe; nada si es que está ocupado.
    pub falta: Option<Falta>,
    /// Lo primero que se le pidió, con sus palabras.
    pub pregunta: Option<String>,
    /// Lo que se puede buscar entre tanto.
    pub busqueda: Option<SearchPlan>,
    /// Cuántas cosas esperan.
    pub cuantas: usize,
    /// El vídeo que se ha cerrado para hacerle sitio.
    pub video: Option<String>,
}

impl Hueco {
    /// Se está esperando, y se dice.
    #[must_use]
    pub fn esperando(&self) -> bool {
        matches!(self.estado, Estado::SinSitio(_) | Estado::Ocupado)
    }

    /// Se espera a que quepa.
    #[must_use]
    pub fn sin_sitio(&self) -> bool {
        matches!(self.estado, Estado::SinSitio(_))
    }

    /// Hay algo pendiente de que quepa: lo nuestro que ocupe memoria de la gráfica no se vuelve a cargar.
    #[must_use]
    pub fn hace_sitio(&self) -> bool {
        self.sin_sitio() || matches!(self.estado, Estado::HaciendoSitio(_) | Estado::Listo)
    }

    /// Queda algo por contestar.
    #[must_use]
    pub fn hay(&self) -> bool {
        !self.cola.is_empty()
    }

    /// Esa tarea espera a que quepa el modelo.
    #[must_use]
    pub fn espera_la_tarea(&self, id: u64) -> bool {
        self.cola.contains(&Que::Tarea(id))
    }

    fn cortar(&mut self) {
        self.vez += 1;
        if let Some(hilo) = self.hilo.take() {
            hilo.abort();
        }
    }

    /// Lo primero ya está: sigue lo siguiente, si lo hay.
    fn pasar(&mut self) {
        self.cola.pop_front();
        self.preguntado = None;
        (self.desde, self.relanzado, self.video) = (None, None, None);
        self.estado = if self.cola.is_empty() {
            Estado::Nada
        } else {
            Estado::Listo
        };
    }
}

/// Lo que hay que enseñar, si se espera por algo.
#[must_use]
pub fn espera(s: &State) -> Option<Espera> {
    let h = &s.hueco;
    let falta = match h.estado {
        // Lo que estorba es el modelo de otra app, y no la memoria.
        Estado::SinSitio(falta) => Some(falta).filter(|f| f.ajeno.is_none()),
        Estado::Ocupado => None,
        _ => return None,
    };
    let pregunta = match h.cola.front()? {
        Que::Pregunta(i) => s.mensajes.get(*i).map(|m| m.texto.clone()),
        Que::Tarea(_) => None,
    };
    Some(Espera {
        falta,
        busqueda: pregunta.as_deref().and_then(tal_cual),
        pregunta,
        cuantas: h.cola.len(),
        video: h.video.clone(),
    })
}

/// Contesta a la pregunta de ese mensaje. Lo que la app entiende sola se hace ya; lo demás espera su turno.
pub(crate) fn preguntar(s: &mut State, i: usize) {
    // Lo que va de algo ya enseñado, descargado o en marcha lo resuelve la app al momento.
    if crate::turno::atender(s, i) {
        return;
    }
    if s.un_camino {
        crate::turno::dejar_lo_propuesto(s, i);
        return crate::unico::empezar(s, i);
    }
    // De una fuente cuenta la app lo que consta, y una queja no es un título: nada de eso se le pide al modelo.
    if crate::agente::de_fuentes::atender(s, i) {
        return;
    }
    crate::turno::dejar_lo_propuesto(s, i);
    crate::seguidas::otra_cosa(s, i);
    // «Descárgame las temporadas de…», «busca Nosferatu»: se busca con lo que ha escrito ella, y no hay nada que interpretar.
    if !ya_la_tiene(s, i) && crate::seguidas::atender(s, i) {
        return;
    }
    // Con algo leído de otros en la conversación, todo pasa por quien pregunta antes de hacerlo.
    let de_otros = crate::agente::le_toca(s, i);
    if !de_otros {
        let p = runtime::preparar_pregunta(s, i);
        let sola = sin_modelo(&p.historial, &p.texto, &p.preguntado.situacion);
        // Para trabajar por pasos hace falta el modelo.
        if let Some(decision) = sola.filter(|d| !s.hueco.hay() || *d != Decision::Tarea) {
            s.preguntado = p.preguntado;
            return hacer(s, i, decision);
        }
    }
    s.hueco.cola.push_back(Que::Pregunta(i));
    if s.hueco.cola.len() == 1 {
        lanzar(s);
    }
}

/// Lo que la app entiende sola, sin nadie que piense: buscar lo que tiene nombre, cómo van las descargas. Lo hace, y dice si lo era.
pub(crate) fn sin_pensar(s: &mut State, i: usize) -> bool {
    if crate::turno::atender(s, i) || crate::agente::de_fuentes::atender(s, i) {
        return true;
    }
    crate::turno::dejar_lo_propuesto(s, i);
    if !ya_la_tiene(s, i) && crate::seguidas::atender(s, i) {
        return true;
    }
    let p = runtime::preparar_pregunta(s, i);
    let (texto, situacion) = (&p.texto, &p.preguntado.situacion);
    let sola = sin_modelo(&p.historial, texto, situacion)
        .or_else(|| a_falta_de_modelo(texto, situacion))
        .filter(|d| *d != Decision::Tarea);
    let Some(decision) = sola else { return false };
    s.preguntado = p.preguntado;
    hacer(s, i, decision);
    true
}

/// Lo que pide ya está en la lista: eso se dice, y no se busca otra vez.
fn ya_la_tiene(s: &mut State, i: usize) -> bool {
    let p = runtime::preparar_pregunta(s, i);
    undaload_brain::assistant::ya_la_tiene(&p.texto, &p.preguntado.situacion)
}

fn hacer(s: &mut State, i: usize, decision: Decision) {
    if let Some(que) = crate::agente::de_fuentes::otra_cosa(s, i, &decision) {
        s.pensando = false;
        crate::agente::de_fuentes::decir_en_su_lugar(s, que);
    } else if decision == Decision::Tarea {
        crate::agente::empezar_con(s, i);
    } else {
        runtime::aplicar(s, Evento::Asistente(Ok(decision)));
    }
}

/// Se pone con lo primero de la cola.
fn lanzar(s: &mut State) {
    let Some(que) = s.hueco.cola.front().copied() else {
        s.hueco.estado = Estado::Nada;
        return;
    };
    crate::vista::undine::ceder(s);
    let i = match que {
        Que::Pregunta(i) if crate::agente::le_toca(s, i) => {
            soltar_la_primera(s);
            return crate::agente::empezar_con(s, i);
        }
        Que::Pregunta(i) => i,
        Que::Tarea(id) => {
            soltar_la_primera(s);
            return crate::agente::retomar(s, id);
        }
    };
    let p = runtime::preparar_pregunta(s, i);
    empieza_a_pensar(s);
    s.pensando = true;
    s.preguntado = p.preguntado.clone();
    let config = crate::conversaciones::para_preguntar(s);
    let propio = s.entorno.modelo_propio();
    let (buzon, infra) = (s.entorno.buzon(), s.entorno.infra.clone());
    let h = &mut s.hueco;
    h.cortar();
    h.estado = Estado::Preguntando;
    h.preguntado = Some(p.preguntado.clone());
    let vez = h.vez;
    let hilo = s.entorno.lanzar_cortable(async move {
        let (texto, situacion) = (&p.texto, &p.preguntado.situacion);
        let decision = match propio {
            None => Err(ChatError::NoCarga(
                t!("Undine no está disponible.").to_owned(),
            )),
            Some(propio) => {
                let decidir = |config| {
                    let (asistente, historial) = (Assistant::new(config), p.historial.clone());
                    let infra = &infra;
                    async move {
                        crate::consejo::decidir(&asistente, historial, texto, situacion, infra)
                            .await
                    }
                };
                propio
                    .atender(config, |noticia| buzon.enviar(noticia.into()), decidir)
                    .await
            }
        };
        let decision = match decision {
            Err(ChatError::Tarde) => a_falta_de_modelo(texto, situacion).ok_or(ChatError::Tarde),
            otra => otra,
        };
        buzon.enviar(Evento::Contesta(vez, decision));
    });
    s.hueco.hilo = Some(hilo);
}

/// La primera se va a hacer por otro camino. Si vuelve a no caber al momento, es la misma espera.
fn soltar_la_primera(s: &mut State) {
    let h = &mut s.hueco;
    let (desde, relanzado) = (h.desde, h.relanzado);
    h.pasar();
    (h.desde, h.relanzado) = (desde, relanzado);
}

/// Ha contestado el modelo, o ha dicho que no puede.
pub(crate) fn contestada(s: &mut State, vez: u64, decision: Result<Decision, ChatError>) {
    if vez != s.hueco.vez {
        return;
    }
    let Some(Que::Pregunta(i)) = s.hueco.cola.front().copied() else {
        return;
    };
    if let Err(ChatError::SinMemoria(falta)) = decision {
        return no_cabe(s, falta);
    }
    if let Some(suyo) = s.hueco.preguntado.take() {
        s.preguntado = suyo;
    }
    s.hueco.hilo = None;
    s.hueco.pasar();
    s.pensando = false;
    crate::seguidas::quitar_el_aviso(s);
    match decision {
        Ok(decision) => {
            if let Some(decision) = crate::salida::del_paso_rapido(s, i, decision) {
                hacer(s, i, decision);
            }
        }
        Err(_) if crate::seguidas::en_su_lugar(s, i) => {}
        Err(error) => {
            // El detalle va al diario también cuando se dice de otra manera.
            let dicho = error.message();
            let suyo =
                matches!(error, ChatError::Transport(_)).then(|| crate::ya_hay::no_contesta(s));
            no_se_pudo(s, Some(i), &suyo.flatten().unwrap_or(dicho));
        }
    }
}

/// Otra app tiene ocupado el modelo, o ya no. La petición sigue en su cola: solo cambia lo que se dice.
pub(crate) fn ocupado(s: &mut State, si: bool) {
    if crate::agente::ocupado(s, si) {
        return;
    }
    // Mientras se espera turno se puede pedir otra cosa. Que quede libre no la contesta: se dice al contestar.
    if si && s.hueco.estado == Estado::Preguntando {
        s.hueco.estado = Estado::Ocupado;
        s.pensando = false;
    }
}

/// Una tarea se ha parado porque el modelo no cabe: va delante de lo demás.
pub(crate) fn tarea_sin_sitio(s: &mut State, id: u64, falta: Falta) {
    s.hueco.cola.push_front(Que::Tarea(id));
    no_cabe(s, falta);
}

fn no_cabe(s: &mut State, falta: Falta) {
    let ahora = Instant::now();
    let otra = s
        .hueco
        .relanzado
        .is_none_or(|r| ahora.duration_since(r) > LA_MISMA);
    if otra {
        s.hueco.desde = Some(ahora);
    }
    let suelto = otra && soltar_lo_nuestro(s);
    s.hueco.estado = if suelto {
        Estado::HaciendoSitio(falta)
    } else {
        Estado::SinSitio(falta)
    };
    s.pensando = suelto;
    mirar(s, falta, suelto);
}

/// Suelta lo que Undaload tenga en la memoria de la gráfica y no haga falta ahora. Dice si había algo.
fn soltar_lo_nuestro(s: &mut State) -> bool {
    let (_, significado) = s.entorno.modelos();
    let mut algo = significado.is_some_and(|m| m.apagar());
    if let Some(video) = crate::reproduccion::cerrar_el_parado(s) {
        s.hueco.video = Some(video);
        algo = true;
    }
    algo
}

/// Mira cada poco si ya cabe. `ya`: se acaba de soltar algo, y puede que con eso baste.
fn mirar(s: &mut State, falta: Falta, ya: bool) {
    let Some(propio) = s.entorno.modelo_propio() else {
        return;
    };
    let (modelo, buzon) = (s.asistente.chat_model.clone(), s.entorno.buzon());
    s.hueco.cortar();
    let vez = s.hueco.vez;
    let desde = s.hueco.desde.unwrap_or_else(Instant::now);
    let hilo = s.entorno.lanzar_cortable(async move {
        let ritmos = propio.ritmos;
        let decir = |que| buzon.enviar(Evento::Hueco(vez, que));
        propio.soltar_si_hay_gestor(&modelo).await;
        if ya {
            // La memoria tarda un momento en volver.
            tokio::time::sleep(ritmos.cada / 2).await;
            if propio.cabe(&modelo, &falta, false).await {
                return decir(Mirado::Cabe(true));
            }
            decir(Mirado::Sigue);
        }
        let mut probado = Instant::now();
        loop {
            tokio::time::sleep(ritmos.cada).await;
            if propio.cabe(&modelo, &falta, false).await {
                return decir(Mirado::Cabe(true));
            }
            if probado.elapsed() >= ritmos.a_ciegas {
                probado = Instant::now();
                if propio.cabe(&modelo, &falta, true).await {
                    return decir(Mirado::Cabe(false));
                }
            }
            if desde.elapsed() >= ritmos.tope {
                return decir(Mirado::Basta);
            }
        }
    });
    s.hueco.hilo = Some(hilo);
}

/// Lo que se ha visto al mirar.
pub(crate) fn mirado(s: &mut State, vez: u64, que: Mirado) {
    if vez != s.hueco.vez {
        return;
    }
    let falta = match s.hueco.estado {
        Estado::SinSitio(falta) | Estado::HaciendoSitio(falta) => falta,
        _ => return,
    };
    match que {
        Mirado::Cabe(seguro) => {
            if seguro && s.hueco.sin_sitio() {
                s.hueco.cupo += 1;
            }
            s.pensando = false;
            s.hueco.relanzado = Some(Instant::now());
            s.hueco.estado = Estado::Listo;
        }
        Mirado::Sigue => {
            s.pensando = false;
            s.hueco.estado = Estado::SinSitio(falta);
        }
        Mirado::Basta => {
            let pregunta = s.hueco.cola.iter().rev().find_map(|q| match q {
                Que::Pregunta(i) => Some(*i),
                Que::Tarea(_) => None,
            });
            dejar(s);
            let dicho = if falta.ajeno.is_some() {
                t!(
                    "He esperado media hora y otra app sigue usando su modelo. Vuelve a preguntármelo cuando acabe."
                )
            } else {
                t!(
                    "He esperado media hora y sigo sin caber en la memoria del Mac. Cierra alguna app grande, como el \
                 navegador, y vuelve a preguntármelo."
                )
            };
            no_se_pudo(s, pregunta, dicho);
        }
    }
}

/// Debajo de la pregunta, con cómo repetirla. Si ya se ha hablado de otra cosa, ella misma dice que se quedó a medias
/// y aquí basta un aviso.
fn no_se_pudo(s: &mut State, pregunta: Option<usize>, dicho: &str) {
    if pregunta.is_some_and(|i| i + 1 == s.mensajes.len()) {
        s.mensajes.push(Mensaje::nuevo(Rol::Fallo, dicho));
    } else {
        s.avisar(Tono::Mal(Sujeto::llamado(t!("Asistente"))), dicho);
    }
}

/// Lo deja todo. Las preguntas se quedan a la vista, con cómo volver a hacerlas; las tareas, con cómo seguirlas.
pub fn dejar(s: &mut State) -> bool {
    if !s.hueco.hay() {
        return false;
    }
    if matches!(
        s.hueco.estado,
        Estado::Preguntando | Estado::HaciendoSitio(_)
    ) {
        s.pensando = false;
    }
    s.hueco.cortar();
    s.hueco.cola.clear();
    s.hueco.pasar();
    true
}

/// Para la pregunta en la que está pensando, si hay alguna: al soltar su petición, el motor deja de generar. Lo que
/// hubiera escrito en el cuadro no se toca, y la pregunta se queda para poder repetirla.
pub(crate) fn parar(s: &mut State) -> bool {
    crate::seguidas::dejar(s);
    if crate::directo::parar(s) || crate::unico::parar(s) {
        s.anuncios.push(t!("Undine se ha parado").to_owned());
        return true;
    }
    let cual = s.hueco.cola.front().copied();
    if !s.pensando || !dejar(s) {
        return false;
    }
    if let Some(Que::Pregunta(i)) = cual {
        apuntar_parada(s, i);
    }
    s.anuncios.push(t!("Undine se ha parado").to_owned());
    true
}

/// Esa pregunta la ha parado la persona: si se queda sin contestar, debajo pone «Parado».
pub(crate) fn apuntar_parada(s: &mut State, pregunta: usize) {
    if !s.hueco.paradas.contains(&pregunta) {
        s.hueco.paradas.push(pregunta);
    }
}

/// Desde ahora piensa: al rato sale con qué pararlo.
pub(crate) fn empieza_a_pensar(s: &mut State) {
    (s.hueco.piensa_desde, s.hueco.se_para) = (Some(Instant::now()), false);
}

/// ¿Se enseña ya con qué pararlo?
#[must_use]
pub fn se_puede_parar(s: &State) -> bool {
    s.pensando && s.hueco.se_para
}

/// Al rato de pensar sale con qué pararlo. Dice si acaba de salir.
pub(crate) fn asomar_parar(s: &mut State, tx: &mut rune::Tx) -> bool {
    let Some(desde) = s.hueco.piensa_desde else {
        return false;
    };
    if !s.pensando || s.hueco.se_para {
        return false;
    }
    let falta = PARA_PARAR.saturating_sub(desde.elapsed());
    s.hueco.se_para = falta.is_zero();
    if !s.hueco.se_para {
        crate::reloj::Reloj::Parar.en(tx, falta);
    }
    s.hueco.se_para
}

/// Por qué se quedó una pregunta sin contestar.
#[must_use]
pub fn como_quedo(s: &State, i: usize) -> &'static str {
    if s.hueco.paradas.contains(&i) {
        t!("Parado")
    } else {
        t!("Se quedó a medias")
    }
}

/// Se cambia de conversación: las paradas eran de la otra.
pub(crate) fn en_otra_conversacion(s: &mut State) {
    dejar(s);
    crate::unico::olvidar(s);
    crate::directo::olvidar(s);
    s.hueco.paradas.clear();
}

/// La persona pulsa «Dejarlo».
pub fn dejarlo(s: &mut State) {
    if dejar(s) {
        s.anuncios.push(t!("Dejado. No espero más.").to_owned());
    }
}

/// Busca lo primero que se ha pedido con sus palabras, sin esperar a que el modelo las entienda.
pub fn buscar_tal_cual(s: &mut State) {
    let Some(busqueda) = espera(s).and_then(|e| e.busqueda) else {
        return;
    };
    // La que estuviera en la cola del gestor se retira con ella.
    s.hueco.cortar();
    s.hueco.pasar();
    runtime::buscar_lo_pedido(s, busqueda);
}

/// Sigue con lo que esperaba, en cuanto se puede y no hay otra cosa en marcha.
pub(crate) fn latir(s: &mut State) -> bool {
    if s.hueco.estado != Estado::Listo || s.pensando || crate::agente::ocupada(s).is_some() {
        return false;
    }
    lanzar(s);
    true
}

/// Lo que dice la persona sin preguntar nada: que se quede sin respuesta es lo normal.
fn no_pregunta(texto: &str) -> bool {
    crate::con_un_si::es_parar(texto)
        || crate::con_un_si::es_si(texto)
        || crate::con_un_si::es_no(texto)
}

/// ¿Es un mensaje del asistente en el que no llegó a decir nada?
fn sin_decir(s: &State, m: &Mensaje) -> bool {
    if crate::seguidas::es_el_aviso(m) {
        return true;
    }
    m.rol == Rol::Asistente
        && m.texto.is_empty()
        && crate::agente::de_mensaje(s, m).is_none()
        && m.busqueda.is_none()
        && m.resultados.is_empty()
        && m.pasado.is_none()
        && m.propuesta.is_none()
        && m.encargo.is_none()
}

/// ¿Se quedó esa pregunta sin contestar, y ya no hay nadie en ello? Pasa si se cerró la app mientras se pensaba, o si
/// se dejó.
#[must_use]
pub fn a_medias(s: &State, i: usize) -> bool {
    let Some(m) = s.mensajes.get(i).filter(|m| m.rol == Rol::Usuario) else {
        return false;
    };
    if s.pensando || s.hueco.cola.contains(&Que::Pregunta(i)) || no_pregunta(&m.texto) {
        return false;
    }
    let sola = match s.mensajes.get(i + 1) {
        None => true,
        Some(otro) if otro.rol == Rol::Usuario => true,
        Some(otro) => sin_decir(s, otro),
    };
    // Si se volvió a preguntar más abajo, lo que cuenta es aquello.
    sola && !s.mensajes[i + 1..]
        .iter()
        .any(|otro| otro.rol == Rol::Usuario && otro.texto == m.texto)
}

/// Vuelve a hacer una pregunta que se quedó sin contestar, sin dejarla dos veces si es la última.
pub fn volver_a_preguntar(s: &mut State, i: usize) {
    if s.pensando || crate::agente::ocupada(s).is_some() || !a_medias(s, i) {
        return;
    }
    // Las que se quedaron así una detrás de otra van juntas: se pide la última, y con ella las demás.
    let i = if s.un_camino {
        let ultima = (i..s.mensajes.len())
            .take_while(|n| s.mensajes[*n].rol != Rol::Asistente || sin_decir(s, &s.mensajes[*n]))
            .filter(|n| a_medias(s, *n))
            .last()
            .unwrap_or(i);
        crate::unico::retomar(s, ultima);
        ultima
    } else {
        i
    };
    let texto = s.mensajes[i].texto.clone();
    let quedan_otras = s.mensajes[i + 1..].iter().any(|m| !sin_decir(s, m));
    if !quedan_otras {
        s.mensajes.truncate(i);
        s.hueco.paradas.retain(|parada| *parada < i);
        crate::encargo::podar(s);
    }
    // Lo que se estuviera escribiendo se conserva.
    let escribiendo = std::mem::replace(&mut s.borrador, rune::TextEdit::new(texto));
    runtime::preguntar_otra_vez(s);
    crate::unico::retomado(s);
    s.borrador = escribiendo;
}

/// Lo que se lee mientras piensa, y cuánto lleva si se nota.
#[must_use]
pub fn que_hace(s: &State) -> String {
    /// Antes de esto no se nota.
    const SE_NOTA: u64 = 5;
    let que = if let Some(haciendo) = crate::directo::que_hace(s) {
        haciendo
    } else if s.modelo == crate::modelo::Modelo::Listo || crate::directo::ha_contestado_ya(s) {
        t!("Pensando")
    } else {
        t!("Cargando el modelo; la primera vez tarda un poco")
    };
    match crate::directo::lleva(s)
        .or_else(|| crate::unico::lleva(s))
        .map(|l| l.as_secs())
    {
        Some(lleva) if lleva >= SE_NOTA => format!("{que} · {}", crate::formato::reloj(lleva)),
        _ => que.to_owned(),
    }
}

/// Busca con sus palabras lo que se quedó sin contestar.
pub fn buscar_la_que_falta(s: &mut State, i: usize) {
    let texto = s.mensajes.get(i).map(|m| m.texto.clone());
    if let Some(busqueda) = texto.as_deref().and_then(tal_cual) {
        runtime::buscar_lo_pedido(s, busqueda);
    }
}

/// Para las escenas: piensa la última pregunta, y ya se puede parar o aún no.
pub(crate) fn muestra_pensando(s: &mut State, se_para: bool) {
    let ultima = s.mensajes.len().saturating_sub(1);
    s.hueco.cola = VecDeque::from([Que::Pregunta(ultima)]);
    (s.hueco.estado, s.hueco.se_para) = (Estado::Preguntando, se_para);
    s.pensando = true;
}

/// Para las escenas: la última pregunta, esperando.
pub(crate) fn muestra(s: &mut State, falta: Option<Falta>, video: Option<&str>) {
    let ultima = s.mensajes.len().saturating_sub(1);
    s.hueco.cola = VecDeque::from([Que::Pregunta(ultima)]);
    s.hueco.estado = falta.map_or(Estado::Ocupado, Estado::SinSitio);
    s.hueco.video = video.map(str::to_owned);
}

/// Para las escenas: la última tarea, esperando.
pub(crate) fn muestra_de_la_tarea(s: &mut State, falta: Falta) {
    let id = s.agente.trabajos.last().map(|t| t.id);
    s.hueco.cola = id.map(Que::Tarea).into_iter().collect();
    s.hueco.estado = Estado::SinSitio(falta);
}

#[cfg(test)]
mod pruebas;
