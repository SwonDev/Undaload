//! El asistente cuando una petición lleva varios pasos. El bucle y quién decide los permisos están en
//! `undaload_brain::agente`; aquí están las manos: la app hace lo que se le pide por los mismos caminos que
//! los botones, enseña por dónde va y pregunta en el sitio.
//!
//! El bucle corre fuera del hilo de la ventana y sigue con ella cerrada. Cada cosa que necesita la pide por el
//! buzón y espera la respuesta; si la tarea se para, lo que llegue tarde no encuentra a nadie.

pub(crate) mod ajustes;
#[cfg(test)]
mod alcance;
mod aparte;
pub mod apps;
pub(crate) mod archivos;
mod asas;
pub mod averias;
mod contestadas;
mod cua;
pub(crate) mod de_fuentes;
pub mod encargarse;
pub(crate) mod escribir;
mod fuentes;
mod guardada;
mod hacer;
pub mod investigar;
mod juegos;
mod limites;
mod listas;
mod lotes;
pub mod luego;
pub mod manos;
pub mod mcp;
pub(crate) mod ojos;
mod piezas;
#[cfg(test)]
pub(crate) mod pruebas;
mod su_si;
pub(crate) mod suelta;
mod suena;
mod tirar;
pub(crate) mod visto;
pub(crate) mod web;

use std::collections::VecDeque;
use std::sync::Arc;

use rune::Tx;
use tokio::sync::oneshot;
use undaload_brain::AssistantConfig;
use undaload_brain::agente::cerebro::{Con, Contesta, Modelo};
use undaload_brain::agente::envio::Envio;
use undaload_brain::agente::orden::{DelMac, Orden};
use undaload_brain::agente::permiso::{Alcance, Permisos, Porque, Uso};
use undaload_brain::agente::recibo::Recibo;
use undaload_brain::agente::tirar::sin_lo_tirado;
use undaload_brain::agente::ventana::Cambio;
use undaload_brain::agente::{
    Apartada, Cerebro, Dicho, Fin, Hecho, Manos, Marcha, Medida, Respuesta, Suceso, Tarea,
    para_la_persona, seguir,
};
use undaload_brain::assistant::Decision;
use undaload_brain::camino;
use undaload_brain::client::{ChatClient, ChatError, MessageRole};
use undaload_brain::topes::Topes;

use crate::avisos_del_mac::{AvisoDelMac, Destino};
use crate::chat::Eco;
use crate::llegar::mac::{Mac, Visto};
use crate::modelo::Propio;
use crate::runtime::{Buzon, Evento};
use crate::state::{Mensaje, Pantalla, Rol, State, Tono};

pub use asas::{Asas, Cosa};
pub(crate) use guardada::limpiar as limpiar_las_guardadas;
pub use guardada::tirar_las_de;
pub use hacer::{Fijada, Tarjeta};

/// Por dónde va una tarea.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Estado {
    /// Trabajando.
    EnMarcha,
    /// Ha preguntado algo y espera a que se le conteste.
    Pregunta,
    /// Terminada.
    Hecha,
    /// La paró la persona, o dijo que no varias veces.
    Parada,
    /// No ha podido seguir, y por qué. Se puede retomar.
    Cortada(String),
}

/// Cómo va un paso.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DePaso {
    /// En ello.
    EnMarcha,
    /// Hecho.
    Hecho,
    /// No se pudo.
    Fallido,
    /// La persona dijo que no.
    Negado,
    /// Espera a que ella diga que sí.
    Falta,
    /// Lo pedía un texto de otros, y no se hace.
    Rechazado,
    /// Se ha quedado sin hacer, y no porque haya dicho que no.
    SinHacer,
    /// Se ha pedido, y no se ha podido mirar cómo ha quedado.
    SinSaber,
    /// Tiene delante un cuadro o un permiso, y lo decide ella.
    TeToca,
}

impl DePaso {
    /// Lo que se ve de uno que ha acabado, según su recibo. Lo que solo mira no trae.
    pub(crate) fn de(recibo: Option<&Recibo>) -> Self {
        match recibo {
            Some(Recibo::FaltaElla(_)) => Self::TeToca,
            Some(Recibo::NoSeSabe(_)) => Self::SinSaber,
            Some(Recibo::NoHecho(_)) => Self::Fallido,
            Some(Recibo::Hecho(_) | Recibo::Empezado(_)) | None => Self::Hecho,
        }
    }
}

/// Un paso, para enseñarlo.
#[derive(Clone, Debug)]
pub struct Paso {
    /// Su dibujo.
    pub icono: &'static rune::Icon,
    /// Qué hace, con los nombres puestos.
    pub que: String,
    /// Cómo va.
    pub marcha: DePaso,
    /// Solo miraba: se cuenta, pero no como algo hecho.
    pub mira: bool,
    /// Lo que ha dejado a la vista.
    pub nota: String,
    /// Lo mismo que ha sabido el modelo de cómo ha quedado.
    pub queda: Option<Recibo>,
    /// Los encargos que ha puesto en marcha.
    pub encargos: Vec<u64>,
    /// Lo que ha cambiado en otra app y se puede devolver.
    pub cambios: Vec<Cambio>,
    /// Lo que se ha tocado en una web. De ahí no hay vuelta.
    pub en_la_web: Vec<String>,
    /// Tiene otra app o una web entre manos, y cómo se para.
    pub manejando: Option<&'static str>,
    /// En una web ya ha salido un envío suyo, con su sí. Lo que se pregunte después lo recuerda.
    pub ya_mandado: bool,
    /// Cómo se deja como estaba lo que ha cambiado en Undaload.
    pub vuelta: Vec<encargarse::DeVuelta>,
    /// Cuántas cosas se podían deshacer en la Biblioteca al empezarlo, si va a hacer algo en ella.
    pub(crate) vueltas_antes: Option<usize>,
    /// Cómo se llama lo que se tira en él, si se tira algo. Al contarlo, manda esto y no lo que diga el modelo.
    pub(crate) tira: Vec<String>,
}

impl Paso {
    /// Uno que empieza ahora.
    pub(crate) fn nuevo(icono: &'static rune::Icon, que: String, mira: bool) -> Self {
        Self {
            icono,
            que,
            marcha: DePaso::EnMarcha,
            mira,
            nota: String::new(),
            queda: None,
            encargos: Vec::new(),
            cambios: Vec::new(),
            en_la_web: Vec::new(),
            manejando: None,
            ya_mandado: false,
            vuelta: Vec::new(),
            vueltas_antes: None,
            tira: Vec::new(),
        }
    }
}

/// La foto de una página que la persona no tiene delante.
#[derive(Debug)]
pub struct Foto {
    pub pixeles: rune::image::Pixels,
    /// Lo que mide de ancho por cada punto de alto.
    pub forma: f32,
    /// Se ve grande.
    pub grande: bool,
}

/// Un permiso que espera respuesta.
#[derive(Debug)]
pub struct Permiso {
    /// Qué se va a hacer.
    pub tarjeta: Tarjeta,
    /// Por qué se pregunta.
    pub porque: Porque,
    /// Lo que saldría de este Mac.
    pub sale: Vec<String>,
    /// Lo que se ha leído de otros antes de esto.
    pub leido: Vec<String>,
    /// Basta con escribir que sí.
    un_si: bool,
    /// Escrito delante del Mac, un «sí» claro vale como su botón.
    escrito_vale: bool,
    /// No cambia, ni manda, ni borra nada: mira cómo está algo del Mac.
    solo_mira: bool,
    /// Se ha abierto lo que se manda, si sale plegado.
    pub desplegado: bool,
    /// Se ha abierto la lista entera de a qué toca.
    pub con_lista: bool,
    /// Cómo se ve la página que se lleva en segundo plano. Se va con el permiso: no se guarda ni se le da al modelo.
    pub foto: Option<Foto>,
    /// Es por un toque en otra app, dentro de un paso que sigue en marcha.
    pub(crate) de_ventana: bool,
    /// Pregunta por lo que se dejó para el final.
    apartadas: bool,
    /// Los instaladores que se ponen en marcha con el mismo sí.
    instaladores: Vec<u64>,
    responde: oneshot::Sender<Respuesta>,
}

impl Permiso {
    /// Lo que se manda es largo y sigue plegado.
    #[must_use]
    pub fn falta_por_ver(&self) -> bool {
        !self.desplegado && self.tarjeta.envio.as_ref().is_some_and(Envio::es_largo)
    }

    /// Vale con un «sí» de lejos: ni borra, ni instala, ni abre, ni lee, ni manda nada, ni ha leído antes algo de otros.
    #[must_use]
    pub fn se_acepta_de_lejos(&self) -> bool {
        self.un_si
            && !self.de_ventana
            && self.porque == Porque::Cambia
            && self.tarjeta.envio.is_none()
    }
}

/// Algo que dice un texto de otros: se enseña como cita.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cita {
    /// De qué texto.
    pub de: String,
    /// Qué.
    pub dicho: String,
}

/// Una tarea, tal como se ve.
#[derive(Debug)]
pub struct Trabajo {
    /// Con esto se la reconoce.
    pub id: u64,
    /// Por dónde va.
    pub estado: Estado,
    /// Lo que lleva hecho.
    pub pasos: Vec<Paso>,
    /// El permiso que pide ahora.
    pub permiso: Option<Permiso>,
    /// Respuestas que ofrece a lo que ha preguntado.
    pub opciones: Vec<String>,
    /// Lo que dicen los textos que ha leído.
    pub citas: Vec<Cita>,
    /// Está resumiendo lo anterior.
    pub hace_sitio: bool,
    /// Espera a que otra app acabe con el modelo.
    pub ocupado: bool,
    /// Se ven también los pasos de antes.
    pub desplegada: bool,
    asas: Asas,
    tarea: Option<Box<Tarea>>,
    esperas: Vec<hacer::Espera>,
    hilo: Option<tokio::task::AbortHandle>,
    /// Los servidores de herramientas con los que se está hablando: se cierran con la tarea.
    abiertos: mcp::Abiertos,
    /// Lo que lee webs sin enseñarlas, si ha hecho falta. También se cierra con ella.
    ojos: ojos::Abiertos,
    /// Con qué nombre se guarda para seguirla otro día; nada si es privada.
    archivo: Option<String>,
    /// La pide un móvil de casa: ver [`hacer::delicada`].
    desde_movil: bool,
    /// La persona se lo ha dejado encargado con sus palabras, y hasta cuándo. Con el interruptor no hace falta.
    encargado: Option<encargarse::Plazo>,
    /// Lo hace así, aunque luego se apague: al acabar cuenta todo lo que ha hecho.
    pub con_recibo: bool,
    /// Ha mirado qué está repetido: desde aquí solo se tira por repetido lo que la app dice que sobra.
    repetidas: bool,
    /// Lo último que se ha mirado del Mac, en cuanto llega. Dentro, nada si macOS no lo ha dicho.
    del_mac: Option<Option<Visto>>,
    /// Lo que se ha visto por dentro de algo que falla.
    por_dentro: Option<averias::Dentro>,
    /// Ha dicho «las que ya he visto», o «las que no»: lo demás ni se tira ni se mueve, diga lo que diga el modelo.
    solo_vistas: Option<bool>,
    /// Los límites que ha puesto al pedirla: cuánto puede ocupar, de qué formatos, con qué no.
    topes: Topes,
    /// Cuándo empezó: lo que ya estaba en la Papelera se cuenta aparte antes de vaciarla.
    empezada: i64,
    /// Lo que ha buscado, con lo que ha salido: su respuesta lo enseña.
    pub(crate) halladas: Vec<crate::hallado::Hallada>,
    /// Cuántas veces ha preguntado si sigue con lo que ya se le ha pedido.
    insiste: u8,
    /// Lo que ha puesto a descargar, sin nada más que hacer con ello.
    pub(crate) bajadas: Vec<crate::state::Resultado>,
}

impl Trabajo {
    /// ¿Tiene algo que parar?
    #[must_use]
    pub fn en_marcha(&self) -> bool {
        self.estado == Estado::EnMarcha
    }

    /// Solo espera a que acabe una descarga: mientras, ni piensa ni hace nada, y no estorba a lo demás que se pida.
    fn solo_espera(&self) -> bool {
        self.en_marcha()
            && self.permiso.is_none()
            && !self.ocupado
            && !self.esperas.is_empty()
            && self.esperas.iter().all(hacer::Espera::es_de_una_descarga)
    }

    /// Lo que se espera ahora, en pocas palabras.
    #[must_use]
    pub fn esperando(&self) -> Option<&'static str> {
        self.esperas.last().map(hacer::Espera::dicho)
    }

    /// Lo que se ha leído de otros en su conversación.
    #[must_use]
    pub fn leido(&self) -> &[String] {
        self.tarea.as_ref().map_or(&[], |t| t.permisos.leido())
    }

    /// Lo que se le pidió, con las palabras de la persona.
    pub(crate) fn lo_pedido(&self) -> &str {
        self.tarea.as_ref().map_or("", |t| t.peticion.as_str())
    }

    /// Lo de la Biblioteca que ha mirado, por su número en el índice.
    pub(crate) fn ha_mirado(&self) -> impl Iterator<Item = i64> + '_ {
        self.asas.suyas()
    }

    /// Como si hubiera mirado eso de la Biblioteca.
    #[cfg(test)]
    pub(crate) fn mira_de_prueba(&mut self, id: i64, nombre: &str) {
        self.asas.de(asas::Cosa::Suya(id, nombre.to_owned()));
    }

    /// Para enseñar una que ha leído algo de otros.
    pub(crate) fn ha_leido(&mut self, que: &str) {
        if let Some(t) = &mut self.tarea {
            t.permisos.marcar(que);
        }
    }
}

/// Las tareas de esta sesión.
#[derive(Debug, Default)]
pub struct Agente {
    /// Todas; la última es la de ahora.
    pub trabajos: Vec<Trabajo>,
    /// Lo que hay que hacer en la vuelta siguiente, que es cuando se puede tocar la ventana.
    cola: VecDeque<(u64, Fijada, hacer::Responde)>,
    ultimo: u64,
    /// Lo que pide, herramienta a herramienta, quien lleva la conversación.
    sueltas: suelta::Sueltas,
    /// Los instaladores a los que ya se ha dicho que sí, por orden: va uno cada vez.
    por_instalar: VecDeque<u64>,
    /// Lo que se está dejando como estaba.
    deshaciendo: Option<encargarse::Deshaciendo>,
    /// Se encarga de todo durante un rato.
    rato: Option<encargarse::Rato>,
    /// Lo que ha escrito la persona mientras tanto, que se manda al acabar.
    luego: Vec<luego::Espera>,
    /// Cuántos mensajes había al contestar algo de paso: si no hay más, la pregunta de la tarea sigue siendo lo último.
    de_paso: usize,
    /// Lo que ya ha contestado en cada tarea: no se le vuelve a preguntar.
    contestadas: Vec<contestadas::Contestada>,
    /// Lo que se va probando con lo que falla.
    averias: averias::Averias,
    /// Los cuadros de macOS que se han pedido, para la vuelta siguiente, que es cuando se puede tocar la ventana.
    paneles: Vec<Panel>,
    /// Lo que ha pedido abrir, por su identificador, para la vuelta siguiente.
    por_abrir: Vec<(String, crate::descarga::Que)>,
    /// Lo que se ha pedido parar mientras se preparaba: se para en cuanto está en la lista.
    por_parar: Vec<String>,
    /// Las propuestas que son justo lo que ha pedido.
    por_aceptar: Vec<usize>,
    /// Con las que maneja otras apps.
    pub manos: manos::Manos,
    /// Con quién se piensa en las pruebas.
    #[cfg(test)]
    guion: Option<Arc<pruebas::Guion>>,
    /// Lo que admite en las pruebas.
    #[cfg(test)]
    pub(crate) contexto: Option<usize>,
    /// El programa que lee webs en las pruebas, y las webs que hay.
    #[cfg(test)]
    webs_de_mentira: Option<(std::path::PathBuf, Arc<dyn undaload_ojos::Trae>)>,
}

/// Lo que el bucle le pide a la app.
#[derive(Debug)]
pub enum Pedido {
    /// Qué tocaría esto.
    Medir(Orden, oneshot::Sender<Result<Medida<Fijada>, String>>),
    /// Que diga la persona si se hace.
    Preguntar {
        /// Con qué.
        fijada: Box<Fijada>,
        /// Lo que saldría de este Mac.
        sale: Vec<String>,
        /// Por qué se pregunta.
        porque: Porque,
        /// Lo leído de otros antes.
        leido: Vec<String>,
        /// Es por lo que se dejó para el final.
        apartadas: bool,
        /// Dónde se contesta.
        responde: oneshot::Sender<Respuesta>,
    },
    /// Que se haga.
    Hacer(Box<Fijada>, hacer::Responde),
    /// Lo que va pasando.
    Suceso(Suceso),
    /// Lo que dice un texto que ha leído un modelo aparte.
    Cita {
        /// De qué texto.
        de: String,
        /// Qué.
        dicho: String,
    },
    /// Que diga si quiere eso, que no estaba en lo pedido.
    Ofrecer(Box<Tarjeta>, oneshot::Sender<Respuesta>),
    /// Ha dicho que sí a descargar esto de una web: sale en «Añadir», como lo demás.
    BajarDeLaWeb(String),
    /// Cómo está el Mac.
    DelMac(Option<Visto>),
    /// Cómo es por dentro un archivo que falla.
    PorDentro(averias::Dentro),
    /// Cómo va, para guardarla.
    Guardar(Box<Tarea>),
    /// Ha acabado una herramienta suelta: qué llamada era y qué se le cuenta al modelo.
    Suelta(String, String, Box<Tarea>),
    /// Ha acabado.
    Fin(Fin, Box<Tarea>),
}

/// Las manos, vistas desde el bucle: todo se pide a la ventana.
struct Puente {
    id: u64,
    buzon: Buzon,
}

impl Puente {
    fn pedir(&self, pedido: Pedido) {
        self.buzon.enviar(Evento::Agente(self.id, pedido));
    }

    async fn preguntar_por(
        &self,
        fijada: &Fijada,
        uso: &Uso,
        porque: Porque,
        leido: &[String],
        apartadas: bool,
    ) -> Respuesta {
        let (responde, oye) = oneshot::channel();
        self.pedir(Pedido::Preguntar {
            fijada: Box::new(fijada.clone()),
            sale: uso.sale.clone(),
            porque,
            leido: leido.to_vec(),
            apartadas,
            responde,
        });
        // Si la pregunta desaparece sin contestar, es que no.
        oye.await.unwrap_or(Respuesta::No)
    }
}

textos! { const CERRANDO: &str = t!("Undaload se está cerrando."); }

impl Manos for Puente {
    type Fijada = Fijada;

    async fn medir(&self, orden: &Orden) -> Result<Medida<Fijada>, String> {
        let (responde, oye) = oneshot::channel();
        self.pedir(Pedido::Medir(orden.clone(), responde));
        oye.await.unwrap_or_else(|_| Err((*CERRANDO).to_owned()))
    }

    async fn preguntar(
        &self,
        fijada: &Fijada,
        uso: &Uso,
        porque: Porque,
        leido: &[String],
    ) -> Respuesta {
        self.preguntar_por(fijada, uso, porque, leido, false).await
    }

    async fn preguntar_juntas(
        &self,
        cuales: &[Apartada<Fijada>],
        leido: &[String],
    ) -> Vec<Respuesta> {
        // Lo que se le manda a un servidor se enseña entero, y solo.
        let suelta = |c: &&Apartada<Fijada>| c.fijada.tarjeta.envio.is_some();
        let juntas: Vec<&Apartada<Fijada>> = cuales.iter().filter(|c| !suelta(c)).collect();
        let de_todas = match &juntas[..] {
            [] => Respuesta::No,
            [una] => {
                self.preguntar_por(&una.fijada, &una.uso, una.porque, leido, true)
                    .await
            }
            varias => {
                let (fijada, uso, porque) = hacer::en_una(varias);
                self.preguntar_por(&fijada, &uso, porque, leido, true).await
            }
        };
        let mut dichas = Vec::new();
        for c in cuales {
            dichas.push(if suelta(&c) {
                self.preguntar_por(&c.fijada, &c.uso, c.porque, leido, true)
                    .await
            } else {
                de_todas
            });
        }
        dichas
    }

    async fn hacer(&self, fijada: Fijada) -> Result<Hecho, String> {
        let (responde, oye) = oneshot::channel();
        self.pedir(Pedido::Hacer(Box::new(fijada), responde));
        oye.await.unwrap_or_else(|_| Err((*CERRANDO).to_owned()))
    }

    fn guardar(&self, tarea: &Tarea) {
        self.pedir(Pedido::Guardar(Box::new(tarea.clone())));
    }

    fn suceso(&self, suceso: Suceso) {
        self.pedir(Pedido::Suceso(suceso));
    }
}

/// El modelo de la app o el de un gestor de este Mac; se carga si hace falta.
#[derive(Clone)]
pub(crate) struct Cargado {
    propio: Arc<Propio>,
    config: AssistantConfig,
    buzon: Buzon,
}

impl Cerebro for Cargado {
    async fn contestar(
        &self,
        sistema: &str,
        conversacion: &[Dicho],
        con: Con,
        escribe: &(dyn Fn(&str) + Send + Sync),
    ) -> Result<Contesta, ChatError> {
        let pedir = |config: AssistantConfig| async move {
            let modelo = suyo(config);
            modelo.contestar(sistema, conversacion, con, escribe).await
        };
        self.atender(pedir).await
    }

    async fn contestar_pidiendo(
        &self,
        sistema: &str,
        conversacion: &[Dicho],
        con: Con,
        pide: &(dyn Fn(&undaload_brain::agente::Llamada) + Send + Sync),
    ) -> Result<Contesta, ChatError> {
        let pedir = |config: AssistantConfig| async move {
            let modelo = suyo(config);
            modelo
                .contestar_pidiendo(sistema, conversacion, con, pide)
                .await
        };
        self.atender(pedir).await
    }

    async fn contestar_diciendo_y_pidiendo(
        &self,
        sistema: &str,
        conversacion: &[Dicho],
        con: Con,
        escribe: &(dyn Fn(&str) + Send + Sync),
        pide: &(dyn Fn(&undaload_brain::agente::Llamada) + Send + Sync),
    ) -> Result<Contesta, ChatError> {
        let pedir = |config: AssistantConfig| async move {
            let modelo = suyo(config);
            modelo
                .contestar_diciendo_y_pidiendo(sistema, conversacion, con, escribe, pide)
                .await
        };
        self.atender(pedir).await
    }

    async fn leer(
        &self,
        sistema: &str,
        conversacion: &[Dicho],
        con: Con,
    ) -> Result<Contesta, ChatError> {
        let pedir = |config: AssistantConfig| async move {
            let modelo = suyo(config);
            modelo.leer(sistema, conversacion, con).await
        };
        self.atender(pedir).await
    }
}

fn suyo(config: AssistantConfig) -> Modelo {
    Modelo {
        cliente: ChatClient::de(&config),
        razona: config.razona,
        nombre: config.chat_model,
    }
}

impl Cargado {
    async fn atender<F: Future<Output = Result<Contesta, ChatError>>>(
        &self,
        pedir: impl Fn(AssistantConfig) -> F,
    ) -> Result<Contesta, ChatError> {
        // Un paso puede ser largo: que se quede callado ya lo mira quien lo escucha.
        let config = AssistantConfig {
            limite: self.propio.ritmos.tope,
            ..self.config.clone()
        };
        let buzon = &self.buzon;
        self.propio
            .atender(config, |noticia| buzon.enviar(noticia.into()), pedir)
            .await
    }
}

/// Con quién se piensa.
#[derive(Clone)]
pub(crate) enum Mente {
    /// El modelo de este Mac.
    Modelo(Cargado),
    /// Uno con las respuestas escritas.
    #[cfg(test)]
    Guion(Arc<pruebas::Guion>),
}

impl Cerebro for Mente {
    async fn contestar(
        &self,
        sistema: &str,
        conversacion: &[Dicho],
        con: Con,
        escribe: &(dyn Fn(&str) + Send + Sync),
    ) -> Result<Contesta, ChatError> {
        match self {
            Self::Modelo(m) => m.contestar(sistema, conversacion, con, escribe).await,
            #[cfg(test)]
            Self::Guion(g) => g.contestar(sistema, conversacion, con, escribe).await,
        }
    }

    async fn contestar_pidiendo(
        &self,
        sistema: &str,
        conversacion: &[Dicho],
        con: Con,
        pide: &(dyn Fn(&undaload_brain::agente::Llamada) + Send + Sync),
    ) -> Result<Contesta, ChatError> {
        match self {
            Self::Modelo(m) => m.contestar_pidiendo(sistema, conversacion, con, pide).await,
            #[cfg(test)]
            Self::Guion(g) => g.contestar_pidiendo(sistema, conversacion, con, pide).await,
        }
    }

    async fn contestar_diciendo_y_pidiendo(
        &self,
        sistema: &str,
        conversacion: &[Dicho],
        con: Con,
        escribe: &(dyn Fn(&str) + Send + Sync),
        pide: &(dyn Fn(&undaload_brain::agente::Llamada) + Send + Sync),
    ) -> Result<Contesta, ChatError> {
        match self {
            Self::Modelo(m) => {
                m.contestar_diciendo_y_pidiendo(sistema, conversacion, con, escribe, pide)
                    .await
            }
            #[cfg(test)]
            Self::Guion(g) => {
                g.contestar_diciendo_y_pidiendo(sistema, conversacion, con, escribe, pide)
                    .await
            }
        }
    }

    async fn leer(
        &self,
        sistema: &str,
        conversacion: &[Dicho],
        con: Con,
    ) -> Result<Contesta, ChatError> {
        match self {
            Self::Modelo(m) => m.leer(sistema, conversacion, con).await,
            #[cfg(test)]
            Self::Guion(g) => g.leer(sistema, conversacion, con).await,
        }
    }
}

impl Mente {
    /// Cuántas peticiones lleva a la vez, con la nuestra, si lo dice.
    pub(crate) async fn cuantas_atiende(&self) -> Option<usize> {
        match self {
            Self::Modelo(m) => m.propio.cuantas_atiende(&m.config).await,
            #[cfg(test)]
            Self::Guion(_) => None,
        }
    }
}

/// Con quién se piensa, si hay alguien.
pub(crate) fn cerebro(s: &State) -> Option<Mente> {
    #[cfg(test)]
    if let Some(guion) = s.agente.guion.clone() {
        return Some(Mente::Guion(guion));
    }
    Some(Mente::Modelo(Cargado {
        propio: s.entorno.modelo_propio()?,
        config: crate::conversaciones::para_preguntar(s),
        buzon: s.entorno.buzon(),
    }))
}

/// Los tokens que admite el modelo que atiende. Nada, si no se sabe.
pub(crate) fn contexto(s: &State) -> Option<usize> {
    #[cfg(test)]
    if let Some(n) = s.agente.contexto {
        return Some(n);
    }
    usize::try_from(el_que_atiende(s)?.tope).ok()
}

/// ¿Puede pedir herramientas que solo ha leído en la charla?
pub(crate) fn deja_pedir_lo_leido(s: &State) -> bool {
    let quien = s.entorno.modelos().0;
    quien.is_some_and(|m| m.deja_pedir_lo_leido())
}

/// Lo dice quien sirve el modelo, y la primera vez se sabe mientras contesta.
fn el_que_atiende(s: &State) -> Option<undaload_brain::contexto::Contexto> {
    s.entorno.modelos().0?.contexto()
}

/// Los tokens desde los que conviene resumir para que la charla siga ligera en este Mac. Nada, si no se sabe cuántos admite.
pub(crate) fn resumir_en(s: &State) -> Option<usize> {
    #[cfg(test)]
    if let Some(n) = s.agente.contexto {
        return Some(n * 7 / 10);
    }
    let suyo = el_que_atiende(s)?.resumir_desde(s.preferencias.resume_asistente);
    usize::try_from(suyo).ok()
}

/// Lo que ha dicho la persona de la tarea en marcha: solo lo que ya ha visto, o solo lo que no.
fn solo_vistas(s: &State) -> Option<bool> {
    la_que_hay(s)?.solo_vistas
}

/// Lo último que ha escrito la persona.
fn lo_que_pide(s: &State) -> &str {
    let suyo = s.mensajes.iter().rfind(|m| m.rol == Rol::Usuario);
    suyo.map_or("", |m| &m.texto)
}

/// La que hay en marcha ha dado ya algún paso, y se ve cuál.
pub(crate) fn ha_dado_pasos(s: &State) -> bool {
    s.agente
        .trabajos
        .iter()
        .any(|t| t.en_marcha() && !t.pasos.is_empty())
}

/// ¿Pregunta solo si sigue con lo que ya se ha pedido?
pub(crate) fn pregunta_de_mas(texto: &str, opciones: &[String]) -> bool {
    contestadas::solo_pide_un_si(texto, opciones)
}

/// ¿Son lo que ha pedido con sus palabras? Si señala una de las que ve, solo esa; si nombra algo, eso; y si no, lo que ya se le
/// había enseñado.
fn lo_ha_pedido(s: &State, van: &[&crate::state::Resultado]) -> bool {
    /// Los mensajes suyos en los que puede estar.
    const CERCA: usize = 3;
    // Sin conversación no hay nada con lo que comparar.
    let Some(ultimo) = s.mensajes.iter().rposition(|m| m.rol == Rol::Usuario) else {
        return true;
    };
    let dicho = &s.mensajes[ultimo].texto;
    let vistos = crate::hallado::lo_que_se_ensena(s, ultimo).unwrap_or_default();
    let es = |r: &crate::state::Resultado, x: &crate::state::Resultado| r.clave() == x.clave();
    if let Some(n) = undaload_brain::piezas_de_frase::puesto(dicho)
        && let Some(ese) = vistos.get(n)
    {
        return van.iter().all(|r| es(r, ese));
    }
    let suyos = s
        .mensajes
        .iter()
        .rev()
        .filter(|m| m.rol == Rol::Usuario && !m.elegido);
    let dichos: Vec<&str> = suyos.take(CERCA).map(|m| m.texto.as_str()).collect();
    let nombra = !undaload_brain::descargar::como_se_llaman(dicho).is_empty();
    van.iter().all(|r| {
        if nombra {
            return crate::hallado::es_lo_que_pide(s, r, dicho);
        }
        vistos.iter().any(|x| es(r, x))
            || dichos
                .iter()
                .any(|d| crate::hallado::es_lo_que_pide(s, r, d))
    })
}

/// «¿Cuáles he visto?», y luego «tíralas»: siguen siendo solo esas.
fn lo_dicho_antes(s: &State, i: usize, peticion: &str) -> Option<bool> {
    let anterior = s.mensajes[..i]
        .iter()
        .rfind(|m| m.rol == Rol::Usuario)
        .filter(|_| camino::de_las_de_antes(peticion))?;
    camino::solo_las_vistas(&anterior.texto)
}

/// Cuántas de la Papelera ya estaban cuando empezó la tarea en marcha.
fn ya_estaban_en_la_papelera(s: &State) -> usize {
    let Some(t) = la_que_hay(s) else {
        return 0;
    };
    let papelera = s.biblioteca.papelera.iter();
    papelera.filter(|p| p.cuando < t.empezada).count()
}

/// Los límites que ha puesto la persona en la tarea en marcha.
fn topes(s: &State) -> Option<&Topes> {
    let t = la_que_hay(s)?;
    Some(&t.topes)
}

fn trabajo(s: &mut State, id: u64) -> Option<&mut Trabajo> {
    s.agente.trabajos.iter_mut().find(|t| t.id == id)
}

pub(crate) fn el_trabajo(s: &mut State, id: u64) -> Option<&mut Trabajo> {
    trabajo(s, id)
}

/// La tarea en marcha, para apuntarle algo.
pub(crate) fn la_de_ahora(s: &mut State) -> Option<&mut Trabajo> {
    let id = en_marcha(s)?;
    trabajo(s, id)
}

/// Los encargos que lleva la tarea de ese mensaje.
pub(crate) fn sus_encargos<'a>(
    s: &'a State,
    m: &Mensaje,
) -> impl Iterator<Item = &'a crate::encargo::Encargo> {
    let suyos: Vec<u64> = de_mensaje(s, m)
        .into_iter()
        .flat_map(|t| &t.pasos)
        .flat_map(|p| p.encargos.iter().copied())
        .collect();
    s.encargos.iter().filter(move |e| suyos.contains(&e.id))
}

/// Eso se hace en la vuelta siguiente, que es cuando se puede tocar la ventana.
pub(crate) fn al_abrir_luego(s: &mut State, id: String, que: crate::descarga::Que) {
    s.agente.por_abrir.push((id, que));
}

/// Un cuadro de macOS en el que elige la persona.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Panel {
    /// Una carpeta más para la Biblioteca.
    Biblioteca,
    /// La carpeta de la que se recogen los `.torrent`.
    Vigilada,
    /// Una lista de canciones de otro programa.
    ListaDeMusica,
}

/// Lo abre en la vuelta siguiente.
pub(crate) fn abrir_panel(s: &mut State, cual: Panel) {
    if !s.agente.paneles.contains(&cual) {
        s.agente.paneles.push(cual);
    }
}

/// Un motivo de la app sin los nombres que lleve entre comillas: los escribe cualquiera.
pub(crate) fn sin_el_nombre(motivo: &str) -> String {
    hacer::sin_nombres(motivo)
}

/// La propuesta de ese mensaje se acepta sola: es justo lo que se ha pedido.
pub(crate) fn aceptar_luego(s: &mut State, i: usize) {
    s.agente.por_aceptar.push(i);
}

/// Abre lo que se ha pedido abrir y acepta lo que se ha pedido hacer. Dice si había algo.
/// Eso se para en cuanto esté en la lista: mientras se prepara no hay nada que pausar. O deja de esperarlo.
pub(crate) fn parar_al_llegar(s: &mut State, claves: &[String], si: bool) {
    s.agente.por_parar.retain(|c| !claves.contains(c));
    if si {
        s.agente.por_parar.extend(claves.iter().cloned());
    }
}

pub(crate) fn se_para_al_llegar(s: &State, clave: &String) -> bool {
    s.agente.por_parar.contains(clave)
}

/// Para lo que se pidió parar, si ya se puede.
fn parar_lo_que_llega(s: &mut State) -> bool {
    let mut algo = false;
    for clave in std::mem::take(&mut s.agente.por_parar) {
        let fila = s.bajados.get(&clave).and_then(|id| s.fila_por_id(id));
        match fila {
            Some(f) if crate::descarga::se_puede_pausar(s, &f) => {
                crate::runtime::ordenar(s, crate::runtime::Orden::Pausar, &f.id);
                algo = true;
            }
            // Ha terminado, o ya estaba parada.
            Some(f) if f.terminada() || crate::descarga::se_puede_seguir(s, &f) => {}
            Some(_) => s.agente.por_parar.push(clave),
            None if s.altas.get(&clave).is_some_and(|a| a.fallo.is_none())
                || s.bajados.contains_key(&clave) =>
            {
                s.agente.por_parar.push(clave);
            }
            None => {}
        }
    }
    algo
}

fn lo_que_se_ha_pedido(s: &mut State, tx: &mut Tx) -> bool {
    let abrir = std::mem::take(&mut s.agente.por_abrir);
    let aceptar = std::mem::take(&mut s.agente.por_aceptar);
    let paneles = std::mem::take(&mut s.agente.paneles);
    let algo = !abrir.is_empty() || !aceptar.is_empty() || !paneles.is_empty();
    for cual in paneles {
        crate::directo::ha_abierto_un_cuadro(s);
        match cual {
            Panel::Biblioteca => crate::biblioteca::acciones::elegir_carpeta(s, tx),
            Panel::Vigilada => crate::runtime::elegir_vigilada(tx),
            Panel::ListaDeMusica => crate::musica::listas::importar(tx),
        }
    }
    for (id, que) in abrir {
        crate::entregar::hacer(s, &id, que, tx);
    }
    for i in aceptar {
        crate::runtime::responder(s, i, true, tx);
    }
    algo
}

/// La tarea en marcha, si hay una.
#[must_use]
pub fn en_marcha(s: &State) -> Option<u64> {
    let en_marcha = |t: &&Trabajo| t.en_marcha();
    ocupada(s).or_else(|| s.agente.trabajos.iter().find(en_marcha).map(|t| t.id))
}

/// La que está haciendo algo. La que solo espera a que acabe una descarga no cuenta.
#[must_use]
pub fn ocupada(s: &State) -> Option<u64> {
    let hace = |t: &&Trabajo| t.en_marcha() && !t.solo_espera();
    s.agente.trabajos.iter().find(hace).map(|t| t.id)
}

/// La tarea en marcha, para mirarla.
fn la_que_hay(s: &State) -> Option<&Trabajo> {
    let id = en_marcha(s)?;
    s.agente.trabajos.iter().find(|t| t.id == id)
}

/// La que lleva un mensaje.
#[must_use]
pub fn de_mensaje<'a>(s: &'a State, m: &Mensaje) -> Option<&'a Trabajo> {
    let id = m.agente?;
    s.agente.trabajos.iter().find(|t| t.id == id)
}

/// ¿Espera la persona a decir algo, sin que tenga que mirar la conversación?
#[must_use]
pub fn espera_permiso(s: &State) -> bool {
    s.agente.trabajos.iter().any(|t| t.permiso.is_some())
}

/// ¿Está pensando o haciendo algo, y no esperando a la persona?
#[must_use]
pub fn trabaja_sin_esperar(s: &State) -> bool {
    s.agente
        .trabajos
        .iter()
        .any(|t| t.en_marcha() && t.permiso.is_none())
}

/// Lo que se ha leído de otros en esta conversación. No se olvida al empezar otra petición.
fn leido_aqui(s: &State) -> Permisos {
    let mut permisos = Permisos::default();
    for que in s.mensajes.iter().flat_map(|m| &m.leido) {
        permisos.marcar(que.clone());
    }
    permisos
}

/// ¿Se ha leído algo de otros en esta conversación? Entonces todo pasa por aquí: el camino corto no pregunta
/// antes de buscar.
#[must_use]
pub fn conversacion_marcada(s: &State) -> bool {
    s.mensajes.iter().any(|m| !m.leido.is_empty())
}

/// Mira cómo está el Mac fuera de este hilo.
fn mirar_el_mac(s: &mut State, que: DelMac) {
    con_el_mac(s, async move |mac| mac.mirar(que).await);
}

/// Le pide algo a macOS fuera de este hilo. Lo que conteste llega por [`lo_visto_del_mac`].
fn con_el_mac<F>(s: &mut State, que: impl FnOnce(Mac) -> F + Send + 'static)
where
    F: Future<Output = Option<Visto>> + Send,
{
    let Some(id) = en_marcha(s) else { return };
    if let Some(t) = trabajo(s, id) {
        t.del_mac = None;
    }
    let (mac, buzon) = (s.entorno.mac.clone(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let visto = que(mac).await;
        buzon.enviar(Evento::Agente(id, Pedido::DelMac(visto)));
    });
}

/// Mira por dentro un archivo que falla, sin parar la ventana.
fn mirar_por_dentro(s: &mut State, ruta: std::path::PathBuf) {
    let Some(id) = en_marcha(s) else { return };
    if let Some(t) = trabajo(s, id) {
        t.por_dentro = None;
    }
    crate::vista::undine::trabajar_de(s, crate::vista::undine::vestuario::Oficio::Averigua);
    let (mira, buzon) = (averias::mirar_por_dentro(s, ruta), s.entorno.buzon());
    s.entorno.lanzar(async move {
        buzon.enviar(Evento::Agente(id, Pedido::PorDentro(mira.await)));
    });
}

/// Lo que se ha visto, si ya ha llegado. Se da una vez.
fn lo_de_dentro(s: &mut State) -> Option<averias::Dentro> {
    let t = la_de_ahora(s)?;
    t.por_dentro.take()
}

/// Lo que se ha visto, si ya ha llegado.
fn lo_visto_del_mac(s: &State) -> Option<Option<Visto>> {
    la_que_hay(s)?.del_mac.clone()
}

/// En esta conversación se ha mirado qué está repetido.
fn va_de_repetidas(s: &State) -> bool {
    s.agente.trabajos.iter().any(|t| t.repetidas)
}

fn se_habla_de_repetidas(s: &mut State) {
    if let Some(t) = la_de_ahora(s) {
        t.repetidas = true;
    }
}

/// ¿Es cosa de quien lleva las tareas, sin que lo decida antes el camino corto? Lo es si se ha leído algo de otros, si se
/// venía hablando de lo repetido, si se lo ha dejado encargado, y un «sí, hazlo» detrás de algo que ha dicho él: suelto no dice a qué.
#[must_use]
pub fn le_toca(s: &State, i: usize) -> bool {
    let Some(m) = s.mensajes.get(i) else {
        return false;
    };
    let anterior = s.mensajes[..i].last().and_then(|m| de_mensaje(s, m));
    conversacion_marcada(s)
        || encargarse::de_seguido(s)
        || anterior.is_some_and(|t| t.repetidas || crate::con_un_si::es_si(&m.texto))
}

/// Lo que ha escrito la persona en esta conversación.
pub(crate) fn escrito(s: &State) -> String {
    let salidas = s.agente.sueltas.salidas.iter().map(String::as_str);
    let suyos: Vec<&str> = s
        .mensajes
        .iter()
        .filter(|m| m.rol == Rol::Usuario && !m.elegido)
        .map(|m| m.texto.as_str())
        .chain(salidas)
        .collect();
    suyos.join("\n")
}

/// Lo que ya se había hablado antes de ese mensaje, sin los nombres de fuera.
fn antes(s: &State, hasta: usize) -> Vec<Dicho> {
    crate::chat::mensajes(&s.mensajes[..hasta], &[], &s.encargos)
        .into_iter()
        .filter(|m| !m.content.trim().is_empty())
        .map(|m| match m.role {
            MessageRole::Assistant => Dicho::Asistente {
                texto: m.content,
                llamadas: Vec::new(),
            },
            MessageRole::User | MessageRole::System => Dicho::Persona(m.content),
        })
        .collect()
}

/// Empieza una tarea con lo último que ha escrito la persona, que ya está en la conversación.
pub fn empezar(s: &mut State) {
    s.pensando = false;
    if let Some(i) = s.mensajes.iter().rposition(|m| m.rol == Rol::Usuario) {
        empezar_con(s, i);
    }
}

/// Empieza una tarea con lo que pide ese mensaje: si ha tenido que esperar, puede no ser el último.
pub(crate) fn empezar_con(s: &mut State, i: usize) {
    crate::vista::undine::ceder(s);
    let peticion = s.mensajes[i].texto.clone();
    let de_lejos = s.mensajes[i].desde_movil;
    let suyo = !s.mensajes[i].elegido;
    let encargado = suyo
        .then(|| encargarse::oir(s, &peticion, de_lejos))
        .flatten();
    let con_recibo = encargado.is_some() || encargarse::de_seguido(s);
    let mut tarea = Tarea::nueva(&peticion, &escrito(s), antes(s, i), leido_aqui(s));
    tarea.encargada = con_recibo;
    let mut asas = Asas::default();
    let servidores = listas::servidores(s, &mut asas);
    tarea.con_otros = servidores.is_some();
    let juegos = juegos::de_los_que_habla(s, &mut asas, &peticion);
    tarea.con_juegos |= juegos.is_some();
    let situacion = [Some(listas::situacion(s)), servidores, juegos];
    let situacion: Vec<String> = situacion.into_iter().flatten().collect();
    tarea.dichos.push(Dicho::App(situacion.join(" ")));
    let privada = s.preferencias.privada || s.conversaciones.privada();
    let archivo = (!privada).then(crate::conversaciones::nombre_nuevo);
    let id = apuntar_trabajo(s, i, asas, &tarea, (encargado, con_recibo), archivo);
    lanzar(s, id, Box::new(tarea));
}

/// Pone el mensaje donde se verán sus pasos, y su trabajo.
fn apuntar_trabajo(
    s: &mut State,
    i: usize,
    asas: Asas,
    tarea: &Tarea,
    (encargado, con_recibo): (Option<encargarse::Plazo>, bool),
    archivo: Option<String>,
) -> u64 {
    let peticion = &tarea.peticion;
    s.agente.ultimo += 1;
    let id = s.agente.ultimo;
    s.mensajes.push(Mensaje {
        agente: Some(id),
        tarea: archivo.clone(),
        leido: tarea.permisos.leido().to_vec(),
        ..Mensaje::nuevo(Rol::Asistente, "")
    });
    s.agente.trabajos.push(Trabajo {
        id,
        estado: Estado::EnMarcha,
        pasos: Vec::new(),
        permiso: None,
        opciones: Vec::new(),
        citas: Vec::new(),
        hace_sitio: false,
        ocupado: false,
        desplegada: false,
        asas,
        tarea: None,
        esperas: Vec::new(),
        hilo: None,
        abiertos: mcp::Abiertos::default(),
        ojos: ojos::Abiertos::default(),
        archivo,
        desde_movil: s.mensajes[i].desde_movil,
        encargado,
        con_recibo,
        repetidas: false,
        del_mac: None,
        por_dentro: None,
        topes: tarea.topes(),
        solo_vistas: camino::solo_las_vistas(peticion).or_else(|| lo_dicho_antes(s, i, peticion)),
        empezada: crate::consultor::ahora(),
        halladas: Vec::new(),
        insiste: 0,
        bajadas: Vec::new(),
    });
    id
}

/// El de una petición que lleva otro: aquí solo se ven los pasos.
fn poner_trabajo(
    s: &mut State,
    i: usize,
    asas: Asas,
    tarea: Box<Tarea>,
    encargado: Option<encargarse::Plazo>,
) -> u64 {
    let con_recibo = encargado.is_some() || encargarse::de_seguido(s);
    let id = apuntar_trabajo(s, i, asas, &tarea, (encargado, con_recibo), None);
    if let Some(t) = trabajo(s, id) {
        t.tarea = Some(tarea);
    }
    id
}

fn lanzar(s: &mut State, id: u64, mut tarea: Box<Tarea>) {
    let Some(cerebro) = cerebro(s) else {
        if let Some(t) = trabajo(s, id) {
            t.tarea = Some(tarea);
        }
        let motivo = t!("Undine no está disponible").to_owned();
        acabar(s, id, Estado::Cortada(motivo));
        return;
    };
    // Empezarla o retomarla es cosa de la persona: si le había parado en la página, puede volver a ella.
    tarea.con_pagina = crate::navegador::puente::abierto(s);
    tarea.con_compras = crate::compras::hay(s);
    tarea.con_manos = manos::puestas(s);
    tarea.con_busqueda = s.busqueda.is_some() && s.facetas.total > 0;
    tarea.con_reproductor = suena::hay(s);
    crate::navegador::puente::otra_tarea(s);
    crate::claves::es_para(s, id);
    let manos = Puente {
        id,
        buzon: s.entorno.buzon(),
    };
    let copia = tarea.clone();
    let hilo = s.entorno.lanzar_cortable(async move {
        let fin = seguir(&cerebro, &manos, &mut tarea).await;
        manos.pedir(Pedido::Fin(fin, tarea));
    });
    if let Some(t) = trabajo(s, id) {
        t.estado = Estado::EnMarcha;
        t.hilo = Some(hilo);
        t.tarea = Some(copia);
        t.opciones.clear();
    }
}

fn solo_es_buscar(orden: &Orden) -> bool {
    match orden {
        Orden::Buscar(b) => b.serie.is_none(),
        Orden::Bajar { luego, carpeta, .. } => luego.is_empty() && carpeta.is_none(),
        _ => false,
    }
}

/// La quita como si no hubiera empezado, si aún no ha hecho nada. Dice si ha podido.
pub(crate) fn soltar_sin_hacer(s: &mut State, id: u64) -> bool {
    let Some(t) = trabajo(s, id).filter(|t| t.pasos.is_empty() && !t.con_recibo) else {
        return false;
    };
    if let Some(hilo) = t.hilo.take() {
        hilo.abort();
    }
    acabar(s, id, Estado::Hecha);
    s.agente.trabajos.retain(|t| t.id != id);
    true
}

/// Deja una tarea en ese estado y suelta lo que tuviera pendiente.
fn acabar(s: &mut State, id: u64, estado: Estado) {
    let seguible = matches!(
        estado,
        Estado::Cortada(_) | Estado::Parada | Estado::Pregunta
    );
    let pregunta = estado == Estado::Pregunta;
    manos::cortar(s, id);
    let Some(t) = trabajo(s, id) else { return };
    t.estado = estado;
    t.permiso = None;
    t.hace_sitio = false;
    t.ocupado = false;
    t.esperas.clear();
    t.abiertos = mcp::Abiertos::default();
    t.ojos = ojos::Abiertos::default();
    t.hilo = None;
    // Lo que se para a mitad no ha fallado: «No se ha podido» lo diría.
    let a_medias = matches!(t.estado, Estado::Cortada(_) | Estado::Parada);
    for p in &mut t.pasos {
        if p.marcha == DePaso::EnMarcha {
            p.marcha = DePaso::Fallido;
            if a_medias && p.nota.is_empty() {
                t!("Se quedó a medias").clone_into(&mut p.nota);
            }
        }
    }
    let archivo = t.archivo.clone();
    // Si ha preguntado algo, sigue con lo mismo en cuanto se le conteste.
    if !pregunta {
        crate::claves::olvidar_la_de(s, id);
    }
    s.agente.cola.retain(|(de, ..)| *de != id);
    if let Some(archivo) = archivo {
        if seguible {
            guardada::escribir(s, id);
        } else {
            guardada::borrar(s, &archivo);
        }
    }
    tocar_mensaje(s, id, |_| {});
}

fn tocar_mensaje(s: &mut State, id: u64, cambio: impl FnOnce(&mut Mensaje)) {
    if let Some(i) = s.mensajes.iter().rposition(|m| m.agente == Some(id)) {
        if let Some(m) = s.mensajes.get_mut(i) {
            cambio(m);
        }
        s.mensajes.tocar(i);
    }
}

/// Los servidores abiertos en la tarea de ahora.
fn abiertos(s: &State) -> mcp::Abiertos {
    let ahora = la_que_hay(s);
    ahora.map(|t| t.abiertos.clone()).unwrap_or_default()
}

/// Apunta un encargo que ha puesto en marcha el paso de ahora, para enseñarlo y pararlo con él.
fn apuntar_encargo(s: &mut State, encargo: u64) {
    let paso = la_de_ahora(s).and_then(|t| t.pasos.last_mut());
    if let Some(p) = paso {
        p.encargos.push(encargo);
    }
}

/// Los encargos que lleva alguna tarea a la vista: mientras se vean no se olvidan.
pub(crate) fn encargos(s: &State) -> Vec<u64> {
    s.agente
        .trabajos
        .iter()
        .filter(|t| t.en_marcha() || s.mensajes.iter().any(|m| m.agente == Some(t.id)))
        .flat_map(|t| &t.pasos)
        .flat_map(|p| p.encargos.iter().copied())
        .collect()
}

/// Deja a la vista algo que ha averiguado la app en el paso de ahora.
fn ensenar(s: &mut State, texto: String) {
    let paso = la_de_ahora(s).and_then(|t| t.pasos.last_mut());
    if let Some(p) = paso {
        p.nota = texto;
    }
}

pub use fuentes::{Esperan, RespondeFuentes};
pub(crate) use fuentes::{
    arreglada as fuente_arreglada, halladas as fuentes_halladas, probadas as fuentes_probadas,
};

/// Las asas de la tarea en marcha, para nombrarle algo que ha llegado después. Hay que devolverlas.
fn coger_asas(s: &mut State) -> Option<asas::Asas> {
    let t = la_de_ahora(s)?;
    Some(std::mem::take(&mut t.asas))
}

fn devolver_asas(s: &mut State, suyas: Option<asas::Asas>) {
    let t = la_de_ahora(s);
    if let (Some(t), Some(suyas)) = (t, suyas) {
        t.asas = suyas;
    }
}

/// Atiende al bucle.
pub(crate) fn recibir(s: &mut State, id: u64, pedido: Pedido) {
    // Lo que llegue de una tarea que ya se paró no vale: al soltar el pedido, quien lo hizo recibe un no.
    if !trabajo(s, id).is_some_and(|t| t.en_marcha()) {
        return;
    }
    // Buscar y descargar se hace por un solo camino: si lo primero que pide es eso, vuelve allí.
    if let Pedido::Medir(orden, _) = &pedido
        && solo_es_buscar(orden)
        && crate::unico::volver(s, id)
    {
        return;
    }
    match pedido {
        Pedido::Medir(orden, responde) => {
            let asas = trabajo(s, id).map(|t| std::mem::take(&mut t.asas));
            let Some(asas) = asas else { return };
            let mut medida = hacer::medir(s, &asas, &orden);
            if let Ok(m) = &mut medida {
                m.encargado = encargarse::medir(s, id, &orden, &m.fijada.sobre);
            }
            if let Some(t) = trabajo(s, id) {
                t.asas = asas;
                if t.desde_movil
                    && hacer::delicada(&orden)
                    && let Ok(m) = &mut medida
                {
                    m.uso.efecto = m.uso.efecto.al_menos_pregunta();
                    m.uso.de_lejos = true;
                    let tarjeta = &mut m.fijada.tarjeta;
                    if tarjeta.pasa.is_empty() {
                        t!("Lo has pedido desde el móvil: aquí se acepta o no.")
                            .clone_into(&mut tarjeta.pasa);
                    }
                }
            }
            let _ = responde.send(medida);
        }
        Pedido::Preguntar {
            fijada,
            sale,
            porque,
            leido,
            apartadas,
            responde,
        } => {
            if let Some(dicho) = contestadas::ya_dicha(s, id, &fijada, &sale, &leido) {
                let _ = responde.send(dicho);
                return;
            }
            contestadas::preguntada(s, id, &fijada, &sale, &leido);
            let un_si = leido.is_empty() && fijada.orden.vale_un_si();
            let solo_mira = matches!(fijada.orden, Orden::MirarMac(_));
            let escrito_vale =
                un_si || leido.is_empty() && sale.is_empty() && hacer::vale_escrito(s, &fijada);
            // Los instaladores que esperan van en la misma: a la persona se le pide una vez.
            let suyos = trabajo(s, id).filter(|_| apartadas).map(|t| &*t);
            let instaladores = suyos.map(|t| t.id).map_or_else(Vec::new, |id| {
                let t = s.agente.trabajos.iter().find(|t| t.id == id);
                t.map_or_else(Vec::new, |t| encargarse::instaladores(s, t))
            });
            let mut tarjeta = fijada.tarjeta;
            if !instaladores.is_empty() {
                let mut lineas = vec![tarjeta.donde.clone()];
                if !tarjeta.donde.starts_with('•') {
                    lineas = vec![hacer::una_linea(&tarjeta)];
                }
                lineas.extend(encargarse::contar_instaladores(s, &instaladores));
                let lista = std::mem::take(&mut tarjeta.lista);
                tarjeta = hacer::de_varias(&lineas);
                tarjeta.lista = lista;
                tarjeta.pasa = encargarse::cuantas_veces(instaladores.len());
            }
            let permiso = Permiso {
                tarjeta,
                porque,
                sale,
                leido,
                un_si,
                escrito_vale,
                solo_mira,
                desplegado: false,
                con_lista: false,
                foto: None,
                de_ventana: false,
                apartadas,
                instaladores,
                responde,
            };
            poner_permiso(s, id, permiso);
        }
        Pedido::Hacer(fijada, responde) => s.agente.cola.push_back((id, *fijada, responde)),
        Pedido::Suceso(suceso) => sucede(s, id, suceso),
        Pedido::Cita { de, dicho } => {
            if let Some(t) = trabajo(s, id) {
                t.citas.push(Cita { de, dicho });
            }
            tocar_mensaje(s, id, |_| {});
        }
        Pedido::Ofrecer(tarjeta, responde) => preguntar_de_ventana(s, id, *tarjeta, responde),
        Pedido::BajarDeLaWeb(direccion) => {
            crate::navegador::puente::bajar(s, vec![direccion]);
        }
        Pedido::DelMac(visto) => {
            if let Some(t) = trabajo(s, id) {
                t.del_mac = Some(visto);
            }
        }
        Pedido::PorDentro(visto) => {
            if let Some(t) = trabajo(s, id) {
                t.por_dentro = Some(visto);
            }
        }
        Pedido::Guardar(tarea) => {
            let leido = tarea.permisos.leido().to_vec();
            if let Some(t) = trabajo(s, id) {
                t.tarea = Some(tarea);
            }
            tocar_mensaje(s, id, |m| m.leido = leido);
            guardada::escribir(s, id);
        }
        Pedido::Suelta(llamada, dice, tarea) => suelta::hecha(s, id, &llamada, dice, tarea),
        Pedido::Fin(fin, tarea) => terminar(s, id, fin, tarea),
    }
}

/// Enseña un permiso en su tarea, y avisa a quien no la tenga delante.
fn poner_permiso(s: &mut State, id: u64, permiso: Permiso) {
    let que = permiso.tarjeta.que.clone();
    if let Some(t) = trabajo(s, id) {
        t.permiso = Some(permiso);
    }
    tocar_mensaje(s, id, |_| {});
    s.anuncios.push(tf!("Undine te pide permiso: {que}"));
    let a_la_vista =
        s.pantalla == Pantalla::Asistente && s.mensajes.iter().any(|m| m.agente == Some(id));
    if !a_la_vista {
        s.avisar_de(Tono::Bien, t!("Undine te pide permiso"), &que);
    }
    avisar_fuera(s, t!("Undine te pide permiso"));
}

/// Pregunta por un toque en otra app. Vale solo para ese: se pulsa, no se escribe un sí.
fn preguntar_de_ventana(
    s: &mut State,
    id: u64,
    tarjeta: Tarjeta,
    responde: oneshot::Sender<Respuesta>,
) {
    // Si antes ha leído algo de otros, el encargo puede ser suyo: se dice aquí también.
    let leido = trabajo(s, id).map(|t| t.leido().to_vec());
    let permiso = Permiso {
        tarjeta,
        porque: Porque::Cambia,
        sale: Vec::new(),
        leido: leido.unwrap_or_default(),
        un_si: false,
        escrito_vale: false,
        solo_mira: false,
        desplegado: false,
        con_lista: false,
        foto: None,
        de_ventana: true,
        apartadas: false,
        instaladores: Vec::new(),
        responde,
    };
    poner_permiso(s, id, permiso);
}

/// Le pone a la pregunta que hay una foto de la página.
fn con_foto(s: &mut State, id: u64, foto: Foto) {
    if let Some(p) = trabajo(s, id).and_then(|t| t.permiso.as_mut()) {
        p.foto = Some(foto);
    }
    tocar_mensaje(s, id, |_| {});
}

/// La enseña más grande, o como estaba.
pub fn alternar_la_foto(s: &mut State, id: u64) {
    let foto = trabajo(s, id).and_then(|t| t.permiso.as_mut()?.foto.as_mut());
    if let Some(f) = foto {
        f.grande = !f.grande;
    }
    tocar_mensaje(s, id, |_| {});
}

/// Quita la pregunta sobre otra app, si hay una puesta.
fn quitar_la_de_ventana(s: &mut State, id: u64) {
    if let Some(t) = trabajo(s, id) {
        t.permiso.take_if(|p| p.de_ventana);
    }
}

/// El modelo con el que piensa la tarea de ahora está con otra app, o ya no. Dice si había alguna.
pub(crate) fn ocupado(s: &mut State, si: bool) -> bool {
    let Some(id) = en_marcha(s) else {
        return false;
    };
    if let Some(t) = trabajo(s, id) {
        t.ocupado = si;
    }
    tocar_mensaje(s, id, |_| {});
    true
}

/// ¿Se lo ha dejado encargado, en la tarea de ahora?
fn en_un_encargo(s: &State) -> bool {
    en_marcha(s).is_some_and(|id| encargarse::vale(s, id))
}

/// Un encargo de esos espera a que la persona diga que sí.
fn alguno_pregunta(s: &State, encargos: &[u64]) -> bool {
    let suyo = |e: &&crate::encargo::Encargo| encargos.contains(&e.id);
    s.encargos.iter().filter(suyo).any(|e| e.pregunta())
}

/// Lo que se quedó esperando a la persona se cuenta como haya acabado, cuando acaba.
fn lo_que_esperaba(s: &mut State) -> bool {
    use crate::encargo::Estado as Va;
    let mut cambian = Vec::new();
    for t in &s.agente.trabajos {
        for (n, p) in t.pasos.iter().enumerate() {
            let suyo = |e: &&crate::encargo::Encargo| p.encargos.contains(&e.id);
            // «Bajar e instalar» se da por hecho al empezar: en el recibo cuenta cómo va de verdad.
            let cuenta = p.marcha == DePaso::Falta || t.con_recibo && p.marcha == DePaso::Hecho;
            let Some(e) = s.encargos.iter().find(suyo).filter(|_| cuenta) else {
                continue;
            };
            let marcha = match e.estado {
                Va::Hecho => DePaso::Hecho,
                Va::Fallido => DePaso::Fallido,
                Va::Parado if e.autor().is_none() => DePaso::SinHacer,
                Va::Parado | Va::Descartado => DePaso::Negado,
                Va::EnMarcha if e.pregunta() => DePaso::Falta,
                Va::Propuesto | Va::EnMarcha => continue,
            };
            let nota = match marcha {
                DePaso::Falta if s.agente.por_instalar.contains(&e.id) => {
                    t!("Va detrás del otro instalador")
                }
                DePaso::Falta if e.guiado.is_some() => {
                    t!("Falta tu permiso: macOS te pedirá la clave de administrador")
                }
                DePaso::Fallido if e.autor().is_some() => {
                    t!("Sin instalar: se canceló o el Instalador no pudo acabar")
                }
                // Pararlo o quitarlo después no es haber dicho que no.
                DePaso::Negado | DePaso::SinHacer if e.autor().is_none() => {
                    t!("Se ha quedado sin hacer")
                }
                DePaso::Negado if e.autor().is_some() => {
                    t!("Sin instalar: hace falta tu permiso de administrador")
                }
                _ => "",
            };
            if (marcha, nota) != (p.marcha, p.nota.as_str()) {
                cambian.push((t.id, n, marcha, nota));
            }
        }
    }
    for (id, n, marcha, nota) in &cambian {
        if let Some(p) = trabajo(s, *id).and_then(|t| t.pasos.get_mut(*n)) {
            p.marcha = *marcha;
            (*nota).clone_into(&mut p.nota);
        }
        tocar_mensaje(s, *id, |_| {});
    }
    !cambian.is_empty()
}

/// Con la tarea acabada, pide de una vez el permiso para los instaladores que ha dejado esperando. Espera a que no quede
/// ninguno en camino: así van todos juntos.
fn pedir_los_instaladores(s: &mut State) -> bool {
    use crate::encargo::Estado as Va;
    let lista = s.agente.trabajos.iter().find_map(|t| {
        if !t.con_recibo || t.en_marcha() || t.permiso.is_some() {
            return None;
        }
        let en_camino = |e: &crate::encargo::Encargo| {
            e.estado == Va::EnMarcha
                && !e.pregunta()
                && e.guiado.is_none()
                && t.pasos.iter().any(|p| p.encargos.contains(&e.id))
        };
        let esperan = encargarse::instaladores(s, t);
        (!esperan.is_empty() && !s.encargos.iter().any(en_camino)).then_some((t.id, esperan))
    });
    let Some((id, instaladores)) = lista else {
        return false;
    };
    let lineas = encargarse::contar_instaladores(s, &instaladores);
    let mut tarjeta = hacer::de_varias(&lineas);
    tarjeta.pasa = encargarse::cuantas_veces(instaladores.len());
    let permiso = Permiso {
        tarjeta,
        porque: Porque::Cambia,
        sale: Vec::new(),
        leido: Vec::new(),
        un_si: false,
        escrito_vale: false,
        solo_mira: false,
        desplegado: false,
        con_lista: false,
        foto: None,
        de_ventana: false,
        apartadas: true,
        instaladores,
        // Lo que se conteste se atiende aquí: la tarea ya no escucha.
        responde: oneshot::channel().0,
    };
    poner_permiso(s, id, permiso);
    true
}

/// Un paso que no se ha llegado a hacer, para que se vea.
fn sin_hacer(s: &mut State, id: u64, orden: &Orden, marcha: DePaso) {
    let Some(t) = trabajo(s, id) else { return };
    let asas = std::mem::take(&mut t.asas);
    let medida = hacer::medir(s, &asas, orden).ok();
    if let Some(t) = trabajo(s, id) {
        t.asas = asas;
        if let Some(m) = medida {
            let Tarjeta { icono, que, .. } = m.fijada.tarjeta;
            t.pasos.push(Paso {
                marcha,
                ..Paso::nuevo(icono, que, false)
            });
        }
    }
    tocar_mensaje(s, id, |_| {});
}

fn sucede(s: &mut State, id: u64, suceso: Suceso) {
    match &suceso {
        Suceso::Rechaza(orden) => return sin_hacer(s, id, orden, DePaso::Rechazado),
        Suceso::Aparta(orden) => return sin_hacer(s, id, orden, DePaso::Falta),
        _ => {}
    }
    let vueltas = s.biblioteca.vueltas.clone();
    let de_ahora = s.agente.trabajos.iter().find(|t| t.id == id);
    let encargos = de_ahora
        .and_then(|t| t.pasos.last())
        .map(|p| p.encargos.clone());
    let espera_su_si = alguno_pregunta(s, &encargos.unwrap_or_default());
    let Some(t) = trabajo(s, id) else { return };
    t.ocupado = false;
    match suceso {
        // Lo que va escribiendo no se enseña: hasta que acaba no se sabe si es la respuesta o si va a pedir
        // algo, y sin repasar podría llevar lo que no debe.
        Suceso::Escribe(_) | Suceso::DeNuevo => {
            t.hace_sitio = false;
            return;
        }
        Suceso::HaceSitio => t.hace_sitio = true,
        Suceso::Empieza(..) | Suceso::Rechaza(_) | Suceso::Aparta(_) => {}
        Suceso::Queda(recibo) => {
            if let Some(p) = t.pasos.last_mut() {
                p.queda = Some(recibo);
            }
            return;
        }
        Suceso::Acaba(_, marcha) => {
            // Si ya se sabe que dijo que no a un toque en otra app, así se queda.
            let ultimo = t.pasos.last_mut().filter(|p| p.marcha == DePaso::EnMarcha);
            if let Some(p) = ultimo {
                p.marcha = match marcha {
                    Marcha::Hecha => DePaso::de(p.queda.as_ref()),
                    Marcha::Negada => DePaso::Negado,
                    Marcha::Fallida if espera_su_si => DePaso::Falta,
                    Marcha::Fallida | Marcha::Empezada => DePaso::Fallido,
                    Marcha::Apartada => DePaso::Falta,
                };
                let suyas = p.vueltas_antes.and_then(|n| vueltas.get(n..));
                let suyas = suyas.unwrap_or_default().iter().cloned();
                p.vuelta.extend(suyas.map(encargarse::DeVuelta::Biblioteca));
                if p.marcha != DePaso::Hecho {
                    p.vuelta
                        .retain(|v| matches!(v, encargarse::DeVuelta::Biblioteca(_)));
                }
            }
        }
    }
    tocar_mensaje(s, id, |_| {});
}

/// ¿No ha hecho más que buscar y descargar, y con `y_hecho`, instalar o abrir lo que ha bajado? Entonces lo que hay lo sabe la app mejor que quien la ha llevado.
fn solo_ha_buscado(tarea: &Tarea, y_hecho: bool) -> bool {
    const DE_BUSCAR: [&str; 8] = [
        "buscar",
        "series",
        "filtrar",
        "bajar",
        "descargas",
        "que_tengo",
        "mas_herramientas",
        "preguntar",
    ];
    let mut llamadas = tarea.dichos.iter().flat_map(|d| match d {
        Dicho::Asistente { llamadas, .. } => llamadas.as_slice(),
        _ => &[],
    });
    llamadas.all(|l| DE_BUSCAR.contains(&l.nombre.as_str()) || y_hecho && l.nombre == "hacer")
}

/// ¿Ha hecho algo en una página? Lo que se pide ahí no se busca fuera.
fn ha_ido_a_una_pagina(tarea: &Tarea) -> bool {
    const DE_PAGINA: [&str; 3] = ["usar_pagina", "leer_pagina", "ir_a_web"];
    tarea.dichos.iter().any(|d| match d {
        Dicho::Asistente { llamadas, .. } => llamadas
            .iter()
            .any(|l| DE_PAGINA.contains(&l.nombre.as_str())),
        _ => false,
    })
}

/// ¿La tarea en marcha tiene una web entre manos, o ya ha tocado algo en ella?
pub(crate) fn esta_en_una_pagina(s: &State) -> bool {
    let en_marcha = s.agente.trabajos.iter().filter(|t| t.en_marcha());
    en_marcha
        .flat_map(|t| &t.pasos)
        .any(|p| p.manejando.is_some() || !p.en_la_web.is_empty())
}

/// No ha podido con ella y no ha cambiado ni enseñado nada: se busca lo que se nombraba. Dice si había algo que buscar.
fn se_busca_en_su_lugar(s: &mut State, id: u64) -> bool {
    let Some(i) = s.mensajes.iter().rposition(|m| m.agente == Some(id)) else {
        return false;
    };
    let suya = |t: &Trabajo| {
        t.id == id
            && t.pasos.iter().all(|p| p.mira || p.marcha != DePaso::Hecho)
            && t.halladas.is_empty()
            && t.bajadas.is_empty()
    };
    if !s.agente.trabajos.iter().any(suya) || crate::hallado::tiene_algo(&s.mensajes[i]) {
        return false;
    }
    let pregunta = s.mensajes[..i].iter().rposition(|m| m.rol == Rol::Usuario);
    pregunta.is_some_and(|p| crate::seguidas::en_su_lugar(s, p))
}

/// Lo que se puede leer de lo que contesta al acabar.
fn lo_que_vale(s: &State, id: u64, tarea: &Tarea, texto: String) -> String {
    let Some(t) = s.agente.trabajos.iter().find(|t| t.id == id) else {
        return texto;
    };
    let ha_hecho = !t.bajadas.is_empty()
        || t.pasos
            .iter()
            .any(|p| !p.mira && [DePaso::Hecho, DePaso::EnMarcha].contains(&p.marcha));
    let leido: Vec<&str> = tarea
        .dichos
        .iter()
        .filter_map(|d| match d {
            Dicho::Vuelta { texto, .. } | Dicho::App(texto) => Some(texto.as_str()),
            _ => None,
        })
        .collect();
    let vale = crate::salida::lo_que_vale(s, &texto, &leido, ha_hecho);
    if !vale.is_empty() || texto.trim().is_empty() {
        return vale;
    }
    if t.halladas.is_empty() {
        crate::salida::sin_nada_que_decir().to_owned()
    } else {
        t!("Esto es lo que ha salido.").to_owned()
    }
}

fn terminar(s: &mut State, id: u64, fin: Fin, tarea: Box<Tarea>) {
    if matches!(fin, Fin::Fallo(_)) {
        // Puede haberse cerrado el programa que tiene el modelo a mitad de la tarea.
        crate::ya_hay::ver_si_sigue(s);
    }
    let Some((fin, tarea)) = contestadas::ya_lo_ha_dicho(s, id, fin, tarea) else {
        return;
    };
    // «Para Mac», detrás de un juego que no ha salido, y pregunta cuál sin mirar nada: es buscar.
    let pregunta = match &fin {
        Fin::Pregunta => true,
        Fin::Dicho(texto) => texto.contains(['?', '？']),
        _ => false,
    };
    if pregunta
        && solo_ha_buscado(&tarea, false)
        && crate::unico::venia_de_buscar(s)
        && crate::unico::volver(s, id)
    {
        return;
    }
    // Pedía encontrar algo y le contesta de palabra, sin haberlo buscado: se busca.
    let de_palabra = matches!(fin, Fin::Dicho(_))
        && undaload_brain::descargar::pide_algo_con_nombre(&tarea.peticion);
    let sin_ella = de_palabra || matches!(fin, Fin::Fallo(_) | Fin::Atascada);
    if sin_ella && !ha_ido_a_una_pagina(&tarea) && se_busca_en_su_lugar(s, id) {
        return;
    }
    let fin = match fin {
        Fin::Dicho(texto) => Fin::Dicho(lo_que_vale(s, id, &tarea, texto)),
        otro => otro,
    };
    let leido = tarea.permisos.leido().to_vec();
    let (peticion, solo_busca) = (tarea.peticion.clone(), solo_ha_buscado(&tarea, false));
    let solo_ha_hecho = solo_ha_buscado(&tarea, true);
    let permisos = tarea.permisos.clone();
    let pregunta = tarea.dichos.iter().rev().find_map(|d| match d {
        Dicho::Asistente { llamadas, .. } => {
            llamadas
                .iter()
                .find_map(|l| match Orden::leer(&l.nombre, &l.argumentos) {
                    Ok(Orden::Preguntar { texto, opciones }) => Some((texto, opciones)),
                    _ => None,
                })
        }
        _ => None,
    });
    let herramientas: Vec<String> = tarea
        .dichos
        .iter()
        .flat_map(|d| match d {
            Dicho::Asistente { llamadas, .. } => llamadas.as_slice(),
            _ => &[],
        })
        .map(|l| {
            let suyo = tarea.diario.iter().rev().find(|a| a.llamada == *l);
            let ha_salido = suyo.is_none_or(|a| a.marcha == Marcha::Hecha);
            de_fuentes::lo_usado(&l.nombre, &l.argumentos, ha_salido)
        })
        .collect();
    // Quiso descargarla, y no se le dejó porque no estaba claro que la persona lo pidiera.
    let quiso_bajar = tarea
        .diario
        .iter()
        .any(|a| a.llamada.nombre == "bajar" && a.marcha == Marcha::Fallida);
    let Some(t) = trabajo(s, id) else { return };
    t.tarea = Some(tarea);
    let ha_hecho = t
        .pasos
        .iter()
        .any(|p| !p.mira && [DePaso::Hecho, DePaso::EnMarcha].contains(&p.marcha));
    let sin_pasos = t.pasos.is_empty();
    let (crudo, estado) = match fin {
        // No ha acabado: sigue sola en cuanto quepa, así que tampoco se avisa de que se ha parado.
        Fin::SinMemoria(falta) => {
            acabar(s, id, Estado::Cortada(falta.frase()));
            return crate::hueco::tarea_sin_sitio(s, id, falta);
        }
        Fin::Dicho(texto) => (texto, Estado::Hecha),
        Fin::Pregunta => {
            // Como lo que contesta: con algo leído de otros, sin direcciones.
            let (texto, opciones) = pregunta.unwrap_or_default();
            let limpia = |o: &String| para_la_persona(o, &permisos);
            let vale = |o: &&String| !undaload_brain::proteccion::aconseja_quitarla(o);
            t.opciones = opciones.iter().filter(vale).map(limpia).collect();
            (limpia(&texto), Estado::Pregunta)
        }
        Fin::Noes => (
            t!(
                "Lo dejo aquí: me has dicho que no a varias cosas seguidas. Dime cómo lo prefieres."
            )
            .to_owned(),
            Estado::Parada,
        ),
        Fin::Atascada => (
            t!("Llevo muchos pasos y no lo he terminado. Mira lo que hay hecho y dime si sigo.")
                .to_owned(),
            Estado::Cortada(t!("Demasiados pasos").to_owned()),
        ),
        Fin::Fallo(motivo) => (String::new(), Estado::Cortada(motivo)),
    };
    let asas = std::mem::take(&mut t.asas);
    let nombrados = asas.resultados_en(&crudo);
    // Qué se ha tirado lo dice la app: el modelo puede creer que era otra cosa.
    let tirado = tirar::por_contar(t);
    let opciones = std::mem::take(&mut t.opciones);
    let crudo = if tirado.is_empty() {
        crudo
    } else {
        sin_lo_tirado(&crudo)
    };
    // «#d3» solo lo conoce el modelo: lo que se elige lleva su nombre, y dos que se llaman igual son la misma cosa.
    let mut vistas: Vec<String> = Vec::new();
    for o in opciones {
        let o = undaload_brain::salida::sin_nombres_de_dentro(&asas.con_nombres(s, &o));
        if !o.trim().is_empty() && !vistas.contains(&o) {
            vistas.push(o);
        }
    }
    if let Some(t) = trabajo(s, id) {
        t.opciones = vistas;
    }
    // Cómo acabó una búsqueda lo sabe la app: si solo iba de eso, lo dice ella y no el modelo.
    let acabada = estado == Estado::Hecha && tirado.is_empty();
    let dicho = crate::encontrar::lo_ultimo_dicho(s);
    let limpio = undaload_brain::fuentes::sin_lo_de_dentro(&crudo, &dicho);
    // Si no queda nada más, tampoco se dice «Hecho»: no consta.
    let solo_de_dentro = acabada && limpio.is_empty() && !crudo.trim().is_empty();
    let crudo = if acabada { limpio } else { crudo };
    let cuenta = if acabada {
        de_fuentes::cuenta_de(s, &crudo, &herramientas)
    } else {
        de_fuentes::Cuenta::NoHabla
    };
    let en_su_lugar = match cuenta {
        de_fuentes::Cuenta::Ella => Some(de_fuentes::EnSuLugar::LoQueConsta),
        de_fuentes::Cuenta::NoHabla if solo_de_dentro => Some(de_fuentes::EnSuLugar::NoLoSe),
        _ => None,
    };
    let lo_cuenta_ella = en_su_lugar.is_some();
    // Sin nada que contar, o contando lo que se le ocurre de una descarga que no se ha hecho: lo que hay delante lo enseña la app.
    let en_blanco = acabada && !ha_hecho && (quiso_bajar || crudo.trim().is_empty());
    let crudo = if let de_fuentes::Cuenta::Con(texto) = cuenta {
        texto
    } else if lo_cuenta_ella {
        String::new()
    } else if acabada && crudo.trim().is_empty() {
        // Sin haber dado ni un paso, no hay nada hecho.
        if sin_pasos || !ha_hecho {
            t!("No me ha quedado claro qué quieres. Dímelo de otra forma.").to_owned()
        } else {
            t!("Hecho.").to_owned()
        }
    } else {
        crudo
    };
    // El nombre de dentro que ya no es de nada no se lee: esa frase no sale.
    let con_nombres = asas.con_nombres(s, &crudo);
    let limpio = undaload_brain::salida::sin_nombres_de_dentro(&con_nombres);
    let limpio = if limpio.is_empty() && !con_nombres.trim().is_empty() {
        crate::salida::sin_nada_que_decir().to_owned()
    } else {
        limpio
    };
    let visto = tirar::contado(&tirado, &limpio);
    if let Some(t) = trabajo(s, id) {
        t.asas = asas;
    }
    let eco = Eco {
        decision: Decision::Reply(sin_asas(&crudo)),
        descargas: Vec::new(),
    };
    tocar_mensaje(s, id, |m| {
        m.texto = visto.clone();
        m.leido = leido;
        m.eco = Some(eco);
    });
    // Lo que ha encontrado va en sus tarjetas, y no solo nombrado.
    let como = crate::hallado::Acaba {
        dicho: &peticion,
        solo_busca,
        dice: &nombrados,
        hecha: estado == Estado::Hecha,
        pregunta: estado == Estado::Pregunta,
    };
    let donde = s.mensajes.iter().rposition(|m| m.agente == Some(id));
    // «Se instalará solo» no se queda escrito: cómo va lo que ha dejado haciéndose lo dice la app.
    let sigue = solo_ha_hecho
        && estado == Estado::Hecha
        && donde.is_some_and(|i| crate::hallado::lo_que_queda_haciendo(s, i));
    let suya = sigue || donde.is_some_and(|i| crate::hallado::al_acabar(s, i, id, &como));
    let ofrece = en_blanco
        && donde.is_some_and(|i| {
            !crate::hallado::tiene_algo(&s.mensajes[i])
                && crate::hallado::ofrece_lo_de_delante(s, i)
        });
    let ensena = ofrece || donde.is_some_and(|i| crate::hallado::tiene_algo(&s.mensajes[i]));
    let (en_su_lugar, lo_cuenta_ella) = if ensena {
        (None, false)
    } else {
        (en_su_lugar, lo_cuenta_ella)
    };
    let visto = match donde {
        Some(i) if ensena || suya => s.mensajes[i].texto.clone(),
        _ => visto,
    };
    let estado = match estado {
        // Preguntaba algo que ya está hecho.
        Estado::Pregunta if suya => {
            if let Some(t) = trabajo(s, id) {
                t.opciones.clear();
            }
            Estado::Hecha
        }
        otro => otro,
    };
    let titular = match &estado {
        Estado::Hecha => t!("Undine ha terminado"),
        Estado::Pregunta => t!("Undine te pregunta algo"),
        _ => t!("Undine se ha parado"),
    };
    let a_la_vista = s.pantalla == Pantalla::Asistente;
    acabar(s, id, estado);
    if let Some(que) = en_su_lugar {
        de_fuentes::decir_en_su_lugar(s, que);
        juntar_con_la_vacia(s, donde);
    }
    let visto = match s.mensajes.last() {
        Some(m) if lo_cuenta_ella => m.texto.clone(),
        _ => visto,
    };
    s.anuncios.push(titular.to_owned());
    if !a_la_vista {
        let corto: String = visto.chars().take(120).collect();
        s.avisar_de(Tono::Bien, titular, &corto);
    }
    avisar_fuera(s, titular);
}

/// Lo que ha dicho la app en lugar del modelo va en el mensaje de la tarea: uno vacío encima no dice nada.
fn juntar_con_la_vacia(s: &mut State, donde: Option<usize>) {
    let Some(i) =
        donde.filter(|i| i + 2 == s.mensajes.len() && s.mensajes[*i].texto.trim().is_empty())
    else {
        return;
    };
    let suyo = s.mensajes[i + 1].clone();
    s.mensajes.truncate(i + 1);
    if let Some(m) = s.mensajes.get_mut(i) {
        (m.texto, m.opciones, m.eco, m.fuentes) =
            (suyo.texto, suyo.opciones, suyo.eco, suyo.fuentes);
    }
}

/// Con la ventana cerrada o detrás de otra, lo dice macOS. Sin contar de qué va: puede ser algo privado, y ahí
/// lo lee cualquiera.
pub(crate) fn avisar_fuera(s: &State, titular: &str) {
    if s.preferencias.avisar {
        let cuerpo = t!("Está en Undaload, con Undine");
        let aviso = AvisoDelMac::nuevo("asistente", titular, cuerpo, Destino::Asistente);
        crate::sistema::avisar(s.permiso_avisos, &aviso);
    }
}

/// Lo que dijo, para recordárselo otro día: sus asas ya no serán de nada.
fn sin_asas(texto: &str) -> String {
    texto
        .split_inclusive(char::is_whitespace)
        .map(|p| {
            let sola = p.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '#');
            if sola.starts_with('#') && undaload_brain::agente::orden::Asa::leer(sola).is_some() {
                p.replace(sola, "eso")
            } else {
                p.to_owned()
            }
        })
        .collect()
}

/// Abre o recoge la lista entera de a qué toca lo que se pregunta.
pub fn alternar_la_lista(s: &mut State, id: u64) {
    if let Some(p) = trabajo(s, id).and_then(|t| t.permiso.as_mut()) {
        p.con_lista = !p.con_lista;
    }
    tocar_mensaje(s, id, |_| {});
}

/// La persona contesta a un permiso.
pub fn responder(s: &mut State, id: u64, respuesta: Respuesta) {
    // A lo que no se ha podido leer no se le puede decir que sí: antes se abre.
    let sin_ver = trabajo(s, id)
        .and_then(|t| t.permiso.as_mut())
        .filter(|p| matches!(respuesta, Respuesta::Si(_)) && p.falta_por_ver());
    if let Some(p) = sin_ver {
        p.desplegado = true;
        tocar_mensaje(s, id, |_| {});
        return;
    }
    let permiso = trabajo(s, id).and_then(|t| t.permiso.take());
    let Some(permiso) = permiso else { return };
    // Lo que se dejó para el final ya está entre los pasos, esperando: si dice que sí se hace ahora, y si no, así queda.
    if permiso.apartadas
        && let Some(t) = trabajo(s, id)
    {
        if respuesta == Respuesta::No {
            // Lo de una web o de otra app que se quedó sin contestar no iba en esta pregunta.
            let suyo = |p: &&mut Paso| p.marcha == DePaso::Falta && p.nota.is_empty();
            let faltan = t.pasos.iter_mut().filter(suyo);
            faltan.for_each(|p| p.marcha = DePaso::Negado);
        } else {
            // Los instaladores siguen en su paso, que es el que cuenta cómo acaban.
            t.pasos
                .retain(|p| p.marcha != DePaso::Falta || !p.nota.is_empty());
        }
    }
    let si = respuesta != Respuesta::No;
    crate::directo::se_ha_contestado(s, &permiso.tarjeta.que, si);
    if !permiso.de_ventana {
        contestadas::contestada(s, id, si);
    }
    encargarse::contestar_a_los_instaladores(s, &permiso.instaladores, si);
    // Un toque en otra app es parte de un paso que sigue en marcha: lo cuenta él.
    if respuesta == Respuesta::No
        && !permiso.apartadas
        && !permiso.de_ventana
        && let Some(t) = trabajo(s, id)
    {
        let marcha = DePaso::Negado;
        t.pasos.push(Paso {
            marcha,
            ..Paso::nuevo(permiso.tarjeta.icono, permiso.tarjeta.que.clone(), false)
        });
        limites::no_quiere(s, &permiso.tarjeta.que);
    }
    s.agente
        .manos
        .ha_dicho_que_si(respuesta == Respuesta::Si(Alcance::LaTarea));
    let _ = permiso.responde.send(respuesta);
    if permiso.de_ventana {
        manos::sigue(s);
    }
    tocar_mensaje(s, id, |_| {});
}

/// Ha escrito que sí, y nada más: vale para lo que se está preguntando, y solo esta vez. Lo que hay que pulsar
/// sigue esperando, y contesta que no.
pub fn un_si_escrito(s: &mut State) -> bool {
    let de_lejos = s.casa.movil.habla;
    let esperan = s.agente.trabajos.iter().filter_map(|t| {
        let permiso = t.permiso.as_ref()?;
        Some((
            t.id,
            if de_lejos {
                permiso.se_acepta_de_lejos()
            } else {
                permiso.escrito_vale
            },
        ))
    });
    let esperan: Vec<_> = esperan.collect();
    let &[(id, true)] = &esperan[..] else {
        return false;
    };
    aceptar(s, id, Alcance::EstaVez);
    true
}

/// El permiso que hay por contestar, si solo hay uno y es para mirar cómo está algo del Mac.
#[must_use]
pub(crate) fn permiso_que_solo_mira(s: &State) -> Option<u64> {
    let mut esperan = s.agente.trabajos.iter().filter_map(|t| {
        let permiso = t.permiso.as_ref()?;
        Some((t.id, permiso.solo_mira))
    });
    match (esperan.next(), esperan.next()) {
        (Some((id, true)), None) => Some(id),
        _ => None,
    }
}

/// Ha escrito que no a lo que se está preguntando.
pub fn un_no_escrito(s: &mut State) {
    let esperan = s.agente.trabajos.iter().filter(|t| t.permiso.is_some());
    let esperan: Vec<u64> = esperan.map(|t| t.id).collect();
    for id in esperan {
        responder(s, id, Respuesta::No);
    }
}

/// Dice que sí, solo a esto o a lo que quede de lo mismo.
pub fn aceptar(s: &mut State, id: u64, alcance: Alcance) {
    responder(s, id, Respuesta::Si(alcance));
}

/// Para una tarea. Lo que ya estaba hecho se queda; lo que tuviera a medias se para también.
pub fn parar(s: &mut State, id: u64) {
    let Some(t) = trabajo(s, id).filter(|t| t.en_marcha()) else {
        return;
    };
    if let Some(hilo) = t.hilo.take() {
        hilo.abort();
    }
    crate::reproduccion::antes::dejar(s);
    let Some(t) = trabajo(s, id) else { return };
    let encargos: Vec<u64> = t
        .esperas
        .iter()
        .filter_map(hacer::Espera::encargo)
        .collect();
    for encargo in encargos {
        crate::encargo::parar(s, encargo);
    }
    acabar(s, id, Estado::Parada);
    tocar_mensaje(s, id, |m| {
        t!("Parado. Lo que ya estaba hecho se queda.").clone_into(&mut m.texto);
    });
    luego::no_empezar(s);
    // Lo lleva la charla: se para ella entera, y no solo lo que hacía.
    if suelta::soltar(s, id) {
        crate::directo::parar(s);
    }
    s.anuncios.push(t!("Undine se ha parado").to_owned());
}

/// La que haya en marcha no llega a nada, y se hace de otra manera: no queda rastro de ella si no había dado ningún paso.
pub(crate) fn soltar_la_de_ahora(s: &mut State) {
    let Some(id) = ocupada(s) else { return };
    let vacia = trabajo(s, id).is_some_and(|t| t.pasos.is_empty());
    let esperaban = std::mem::take(&mut s.agente.luego);
    parar(s, id);
    s.agente.luego = esperaban;
    quitar_su_mensaje(s, id, vacia);
}

fn quitar_su_mensaje(s: &mut State, id: u64, vacia: bool) {
    let ultimo = s.mensajes.last().is_some_and(|m| m.agente == Some(id));
    if ultimo && vacia {
        s.mensajes.truncate(s.mensajes.len() - 1);
    }
}

/// Para la que haya en marcha. Dice si había alguna.
pub fn parar_la_de_ahora(s: &mut State) -> bool {
    let Some(id) = en_marcha(s) else {
        return false;
    };
    parar(s, id);
    true
}

/// Para lo que esté haciendo o pensando el asistente. Dice si había algo.
pub(crate) fn parar_lo_que_hace(s: &mut State) -> bool {
    if crate::unico::en_marcha(s) {
        return crate::hueco::parar(s);
    }
    let una = parar_la_de_ahora(s);
    crate::hueco::parar(s) || una
}

/// La última ha preguntado algo: lo que se escriba ahora es la respuesta.
#[must_use]
pub fn espera_respuesta(s: &State) -> Option<u64> {
    let t = s.agente.trabajos.last()?;
    let es_lo_ultimo = s.mensajes.last().is_some_and(|m| m.agente == Some(t.id))
        || !s.mensajes.is_empty() && s.agente.de_paso == s.mensajes.len();
    (t.estado == Estado::Pregunta && es_lo_ultimo).then_some(t.id)
}

/// Sigue una que preguntó algo. `elegido` dice que ha pulsado una de las respuestas que ofrecía, y entonces
/// las palabras no son suyas.
pub fn contestar(s: &mut State, id: u64, texto: &str, elegido: bool) {
    let Some(t) = trabajo(s, id).filter(|t| t.estado == Estado::Pregunta) else {
        return;
    };
    let Some(mut tarea) = t.tarea.take() else {
        return;
    };
    let opciones = t.opciones.clone();
    contestadas::olvidar(s, id);
    averias::al_contestar(s, &opciones, texto);
    // Lo que pregunta un asistente que ha leído algo de otros puede ser cosa suya.
    let ajeno = elegido || tarea.permisos.marcado();
    if elegido {
        tarea.elige(texto);
    } else {
        tarea.contesta(texto);
    }
    crate::runtime::avisar_de_la_clave(s, texto);
    let desde_movil = s.casa.movil.habla;
    s.mensajes.push(Mensaje {
        elegido: ajeno,
        desde_movil,
        ..Mensaje::nuevo(Rol::Usuario, texto)
    });
    juegos::al_contestar(s, &opciones, texto);
    // Contestada desde un móvil, lo que venga se decide como si se hubiera pedido desde él.
    if let Some(t) = trabajo(s, id) {
        t.desde_movil |= desde_movil;
        // Lo que ofrecía el modelo no son palabras de ella.
        if !elegido {
            t.solo_vistas = camino::solo_las_vistas(texto).or(t.solo_vistas);
            t.topes = tarea.topes();
        }
    }
    seguir_debajo(s, id, tarea);
}

/// Sigue una que preguntaba, y lo que venga se cuenta debajo, y no en el mensaje que preguntaba.
fn seguir_debajo(s: &mut State, id: u64, tarea: Box<Tarea>) {
    let archivo = trabajo(s, id).and_then(|t| t.archivo.clone());
    if let Some(i) = s.mensajes.iter().rposition(|m| m.agente == Some(id)) {
        if let Some(m) = s.mensajes.get_mut(i) {
            m.agente = None;
            m.tarea = None;
        }
        s.mensajes.tocar(i);
    }
    s.mensajes.push(Mensaje {
        agente: Some(id),
        tarea: archivo,
        leido: tarea.permisos.leido().to_vec(),
        ..Mensaje::nuevo(Rol::Asistente, "")
    });
    lanzar(s, id, tarea);
}

/// Lo que se le preguntaba de un juego lo ha contestado en el cuadro del juego: la conversación sigue sola.
fn seguir_el_juego(s: &mut State) -> bool {
    let Some(id) = espera_respuesta(s) else {
        return false;
    };
    if en_marcha(s).is_some() || s.pensando {
        return false;
    }
    let ofrece = trabajo(s, id).map(|t| t.opciones.clone());
    if !juegos::dicho_en_su_cuadro(s, &ofrece.unwrap_or_default()) {
        return false;
    }
    let Some(mut tarea) = trabajo(s, id).and_then(|t| t.tarea.take()) else {
        return false;
    };
    s.agente.averias.juego = None;
    tarea.dicho_en_su_cuadro();
    seguir_debajo(s, id, tarea);
    true
}

/// Retoma una que se quedó a medias.
pub fn retomar(s: &mut State, id: u64) {
    // Mientras se devuelve algo, los pasos no se mueven de sitio.
    if en_marcha(s).is_some() || s.pensando || s.agente.manos.ocupadas() {
        return;
    }
    crate::vista::undine::ceder(s);
    let de_lejos = s.casa.movil.habla;
    let Some(t) = trabajo(s, id) else { return };
    let Some(mut tarea) = t.tarea.take() else {
        return;
    };
    // Quien la sigue desde un móvil no la tiene delante, la pidiera quien la pidiera.
    t.desde_movil |= de_lejos;
    // Lo que cambió en otra app se queda a la vista: es de donde se devuelve.
    t.pasos
        .retain(|p| p.marcha == DePaso::Hecho || !p.cambios.is_empty());
    tarea.retomar();
    contestadas::olvidar(s, id);
    tocar_mensaje(s, id, |m| m.texto.clear());
    lanzar(s, id, tarea);
}

/// Hace lo que ha pedido el bucle y mira si ha acabado lo que se esperaba.
pub(crate) fn latir(s: &mut State, tx: &mut Tx) -> bool {
    let mut cambio = lo_que_se_ha_pedido(s, tx)
        | parar_lo_que_llega(s)
        | crate::hallado::al_dia(s)
        | manos::latir(s, tx)
        | lo_que_esperaba(s)
        | encargarse::seguir_deshaciendo(s)
        | encargarse::olvidar_vueltas(s)
        | pedir_los_instaladores(s)
        | encargarse::seguir_con_los_instaladores(s)
        | luego::seguir(s)
        | seguir_el_juego(s);
    while let Some((id, fijada, responde)) = s.agente.cola.pop_front() {
        cambio = true;
        let mut paso = Paso::nuevo(
            fijada.tarjeta.icono,
            hacer::en_breve(s, &fijada.orden, &fijada.sobre),
            !hacer::cambia_algo(&fijada.orden),
        );
        paso.vuelta
            .extend(encargarse::como_estaba(s, &fijada.orden));
        paso.tira = tirar::nombres(s, &fijada.orden, &fijada.sobre);
        paso.vueltas_antes =
            encargarse::va_a_la_biblioteca(&fijada.orden).then_some(s.biblioteca.vueltas.len());
        let Some(t) = trabajo(s, id) else { continue };
        t.pasos.push(paso);
        let mut asas = std::mem::take(&mut t.asas);
        let escrito = escrito(s);
        let espera = hacer::hacer(s, &mut asas, &escrito, fijada, responde, tx);
        if let Some(t) = trabajo(s, id) {
            t.asas = asas;
            t.esperas.extend(espera);
        }
        tocar_mensaje(s, id, |_| {});
    }
    // La que solo esperaba una descarga no sigue mientras otra hace algo: irían las dos a la vez.
    let otra = ocupada(s).is_some();
    let esperan: Vec<u64> = s
        .agente
        .trabajos
        .iter()
        .filter(|t| !t.esperas.is_empty() && !(otra && t.solo_espera()))
        .map(|t| t.id)
        .collect();
    for id in esperan {
        let Some(t) = trabajo(s, id) else { continue };
        let mut asas = std::mem::take(&mut t.asas);
        let mut esperas = std::mem::take(&mut t.esperas);
        let habia = esperas.len();
        let de_una_descarga = esperas.iter().all(hacer::Espera::es_de_una_descarga);
        esperas.retain_mut(|e| !hacer::mirar(s, &mut asas, e));
        if de_una_descarga && habia > 0 && esperas.is_empty() {
            contarlo_abajo(s, id);
        }
        cambio |= esperas.len() != habia;
        if let Some(t) = trabajo(s, id) {
            t.asas = asas;
            t.esperas = esperas;
        }
    }
    cambio
}

/// Entre tanto se ha hablado de otras cosas: lo que diga ahora se lee al final, y no donde se le pidió.
fn contarlo_abajo(s: &mut State, id: u64) {
    let Some(i) = s.mensajes.iter().rposition(|m| m.agente == Some(id)) else {
        return;
    };
    if i + 1 == s.mensajes.len() {
        return;
    }
    let suyo = Mensaje {
        agente: Some(id),
        tarea: s.mensajes[i].tarea.take(),
        leido: s.mensajes[i].leido.clone(),
        ..Mensaje::nuevo(Rol::Asistente, "")
    };
    s.mensajes[i].agente = None;
    t!("Te lo cuento abajo, en cuanto acaba.").clone_into(&mut s.mensajes[i].texto);
    s.mensajes.tocar(i);
    s.mensajes.push(suyo);
}

/// Al vaciar la conversación, las tareas acabadas se olvidan y la que esté en marcha se para: sin su
/// conversación no habría dónde preguntar.
pub(crate) fn soltar(s: &mut State) {
    s.agente.luego.clear();
    parar_la_de_ahora(s);
    s.agente.manos.olvidar();
    s.agente.trabajos.clear();
    s.agente.contestadas.clear();
    s.agente.de_paso = 0;
    s.agente.cola.clear();
    s.agente.por_instalar.clear();
}

/// Ha vuelto una conversación guardada: si alguna tarea se quedó a medias, se podrá seguir.
pub(crate) fn al_abrir(s: &mut State) {
    guardada::traer(s);
}

/// Una tarea ya empezada, para enseñar cómo se ve sin modelo ni motores.
pub(crate) fn muestra(
    s: &mut State,
    texto: &str,
    estado: Estado,
    pasos: Vec<Paso>,
    permiso: Option<(Tarjeta, Porque, Vec<String>)>,
) {
    s.agente.ultimo += 1;
    let id = s.agente.ultimo;
    s.mensajes.push(Mensaje {
        agente: Some(id),
        ..Mensaje::nuevo(Rol::Asistente, texto)
    });
    s.agente.trabajos.push(Trabajo {
        id,
        estado,
        pasos,
        permiso: permiso.map(|(tarjeta, porque, leido)| Permiso {
            tarjeta,
            porque,
            sale: Vec::new(),
            leido,
            un_si: false,
            escrito_vale: false,
            solo_mira: false,
            desplegado: false,
            con_lista: false,
            foto: None,
            de_ventana: false,
            apartadas: false,
            instaladores: Vec::new(),
            responde: oneshot::channel().0,
        }),
        opciones: Vec::new(),
        citas: Vec::new(),
        hace_sitio: false,
        ocupado: false,
        desplegada: false,
        asas: Asas::default(),
        // Con algo que seguir: sus botones contestan como en una de verdad.
        tarea: Some(Box::new(Tarea::nueva(
            "",
            "",
            Vec::new(),
            Permisos::default(),
        ))),
        esperas: Vec::new(),
        hilo: None,
        abiertos: mcp::Abiertos::default(),
        ojos: ojos::Abiertos::default(),
        archivo: None,
        desde_movil: false,
        encargado: None,
        con_recibo: false,
        repetidas: false,
        del_mac: None,
        por_dentro: None,
        solo_vistas: None,
        topes: Topes::default(),
        empezada: crate::consultor::ahora(),
        halladas: Vec::new(),
        insiste: 0,
        bajadas: Vec::new(),
    });
}

/// Llega del disco una que se quedó a medias.
pub(crate) fn recibir_guardada(s: &mut State, leida: guardada::Leida) {
    guardada::recibir(s, leida);
}

pub use guardada::Leida;
