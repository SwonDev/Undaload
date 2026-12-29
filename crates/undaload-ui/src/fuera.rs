//! Undaload desde fuera de su ventana: las acciones de Atajos y Siri, Spotlight, el widget y el Centro de
//! control, y los navegadores. Las piezas de fuera están escritas en Swift (`macos/`) o en JavaScript
//! (`macos/navegador/`) y no deciden nada: piden por un canal local y aquí se hace lo mismo que al pulsar.
//!
//! Lo que se puede enseñar fuera lo dice una sola función: [`se_puede_ensenar`] para lo que se tiene y
//! [`se_puede_decir`] para lo que baja. Lo que se pidió en privado no sale por ninguna, y lo de adultos solo
//! si la persona lo enciende ([`crate::adultos::se_dice_fuera`]).

pub mod canal;
pub mod estado;
pub mod navegadores;
mod oferta;
mod puente;
pub mod quien;
pub mod soltar;
pub mod spotlight;
#[cfg(test)]
mod tests;
pub(crate) mod undine;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use rune::Tx;
use serde::{Deserialize, Serialize};

use undaload_engines::store::carpetas::DE_CASA;

use crate::biblioteca::{self, Ficha};
use crate::descarga::{self, Acceso};
use crate::enlace::Enlace;
use crate::errores::Sujeto;
use crate::formato;
use crate::runtime::{self, Evento};
use crate::state::{Dialogo, Fila, Pantalla, Resultado, State};
use canal::Pedido;
use estado::Estado;
use quien::Pieza;

/// Los que se enseñan al elegir algo de la Biblioteca.
const ELEMENTOS: usize = 25;
/// Sin tocar el Mac este rato, no hay nadie delante.
const AUSENTE: f64 = 90.0;

/// Lo que se puede pedir desde fuera.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "hacer", rename_all = "snake_case")]
pub enum Orden {
    Buscar {
        texto: String,
        #[serde(default)]
        confirmado: bool,
    },
    /// Bajar unos enlaces.
    Anadir {
        enlaces: Vec<String>,
        #[serde(default)]
        confirmado: bool,
    },
    /// Enseñar unos enlaces para que la persona decida.
    Proponer {
        enlaces: Vec<String>,
    },
    /// Algo que el navegador ya está bajando, por si se quiere aquí. Mide lo que él dice que mide.
    Ofrecer {
        enlace: String,
        #[serde(default)]
        tamano: Option<u64>,
    },
    /// El recadero de un navegador en el que ha dejado entrar a Undine pregunta si hay algo que hacer, y trae lo que se le pidió.
    UndineEspera {
        /// El proceso del navegador, que es quien lanza al recadero.
        navegador: i32,
        #[serde(default)]
        trae: Option<serde_json::Value>,
    },
    QueSeBaja,
    Pausar,
    Seguir {
        #[serde(default)]
        confirmado: bool,
    },
    /// Lo que hay en la Biblioteca: con ese texto, con esos números o, sin nada, lo último.
    Elementos {
        #[serde(default)]
        texto: Option<String>,
        #[serde(default)]
        ids: Option<Vec<i64>>,
    },
    Abrir {
        ids: Vec<i64>,
    },
    EstaNoche {
        texto: String,
        #[serde(default)]
        confirmado: bool,
    },
    /// El modo tranquilo, puesto o quitado.
    Tranquilo {
        puesto: bool,
    },
    /// La búsqueda privada.
    Privada {
        puesto: bool,
    },
}

impl Orden {
    /// Cada pieza, lo suyo: una extensión de navegador no puede pausar ni saber qué se tiene.
    pub fn la_puede_dar(&self, pieza: Pieza) -> bool {
        match pieza {
            Pieza::Atajos => !matches!(
                self,
                Self::Proponer { .. }
                    | Self::Ofrecer { .. }
                    | Self::UndineEspera { .. }
                    | Self::Tranquilo { .. }
                    | Self::Privada { .. }
            ),
            Pieza::Panel => matches!(
                self,
                Self::Pausar | Self::Seguir { .. } | Self::Tranquilo { .. } | Self::Privada { .. }
            ),
            Pieza::Safari => matches!(self, Self::Proponer { .. }),
            // Safari no deja saber qué se baja.
            Pieza::Navegador => matches!(
                self,
                Self::Proponer { .. } | Self::Ofrecer { .. } | Self::UndineEspera { .. }
            ),
        }
    }

    /// Lo que tiene que haberse leído antes de poder hacerlo: recién abierta, la app aún no sabe qué hay.
    fn se_puede_hacer_ya(&self, s: &State) -> bool {
        match self {
            Self::QueSeBaja
            | Self::Pausar
            | Self::Seguir { .. }
            | Self::Anadir { .. }
            | Self::Ofrecer { .. } => s.fuera.motores_leidos,
            Self::Elementos { .. } | Self::Abrir { .. } => s.biblioteca.cargada,
            Self::Buscar { .. }
            | Self::Proponer { .. }
            | Self::UndineEspera { .. }
            | Self::EstaNoche { .. }
            | Self::Tranquilo { .. }
            | Self::Privada { .. } => true,
        }
    }
}

/// Algo de la Biblioteca, como se ve fuera.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Elemento {
    pub id: i64,
    pub titulo: String,
    pub detalle: String,
    pub portada: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Respuesta {
    pub bien: bool,
    pub dice: String,
    /// Está ya llegando aquí: el navegador puede dejar de bajarlo.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub cogida: bool,
    /// Lo que hay que preguntar antes de hacerlo.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pregunta: Option<String>,
    /// Lo que queda por ver o decidir está en la ventana.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ventana: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub elementos: Option<Vec<Elemento>>,
    /// Lo que Undine quiere que haga el navegador.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pide: Option<serde_json::Value>,
}

impl Respuesta {
    pub fn si(dice: impl Into<String>) -> Self {
        Self {
            bien: true,
            dice: dice.into(),
            ..Self::default()
        }
    }

    pub fn no(dice: impl Into<String>) -> Self {
        Self {
            dice: dice.into(),
            ..Self::default()
        }
    }

    fn con_recado(pide: serde_json::Value) -> Self {
        Self {
            pide: Some(pide),
            ..Self::si("")
        }
    }

    fn en_la_ventana(dice: impl Into<String>) -> Self {
        Self {
            ventana: true,
            ..Self::si(dice)
        }
    }

    fn preguntar(pregunta: String) -> Self {
        Self {
            pregunta: Some(pregunta),
            ..Self::default()
        }
    }
}

/// Lo que se recuerda de fuera.
pub struct Fuera {
    /// Lo pedido con la búsqueda privada, por su descarga o, mientras entra, por su enlace.
    privadas: HashSet<String>,
    /// Archivos de antes de apuntarlo, que no salen por si acaso.
    pub dudosos: usize,
    motores_leidos: bool,
    pendientes: VecDeque<Pedido>,
    oferta: Option<oferta::Oferta>,
    canal: Option<canal::Canal>,
    escrito: estado::Escrito,
    pub(crate) spotlight: spotlight::Spotlight,
    pub navegadores: Vec<navegadores::Navegador>,
    /// Los que ha dejado usar a Undine.
    pub(crate) puertas: undine::Puertas,
    /// Lo elegido en Spotlight, hasta que la Biblioteca se haya leído.
    por_abrir: Option<i64>,
    /// ¿Hay alguien usando el Mac? Las pruebas ponen lo suyo.
    pub(crate) hay_alguien: fn() -> bool,
    /// La búsqueda de la que se dejará algo para esta noche en cuanto acabe.
    para_esta_noche: Option<u64>,
}

impl Default for Fuera {
    fn default() -> Self {
        Self {
            privadas: HashSet::new(),
            dudosos: 0,
            motores_leidos: false,
            pendientes: VecDeque::new(),
            oferta: None,
            canal: None,
            escrito: estado::Escrito::default(),
            spotlight: spotlight::Spotlight::default(),
            navegadores: Vec::new(),
            puertas: undine::Puertas::new(),
            por_abrir: None,
            hay_alguien,
            para_esta_noche: None,
        }
    }
}

/// La carpeta que leen las piezas de fuera. En sus permisos está escrita la misma ruta.
fn carpeta(s: &State) -> Option<PathBuf> {
    s.entorno.junto_a_ajustes("fuera")
}

/// Pone en marcha lo de fuera, con los datos ya abiertos.
pub fn empezar(s: &mut State) {
    let store = s.entorno.motores();
    let store = store.store();
    // La red privada solo deja su carpeta al usarse: sin ella, nada de lo que hay se pidió en privado.
    let usada = s.preferencias.privada
        || s.entorno
            .junto_a_ajustes("tor/estado")
            .is_some_and(|t| t.exists());
    if !usada && let Err(e) = store.aclarar_dudosos() {
        undaload_sistema::diario::anotar("fuera", e);
    }
    s.fuera.privadas = store.privadas().unwrap_or_default();
    s.fuera.dudosos = store.dudosos().unwrap_or_default();
    navegadores::empezar(s);
    let Some(carpeta) = carpeta(s) else { return };
    let abierto = canal::carpeta(&carpeta)
        .and_then(|()| canal::abrir(&s.entorno.asa(), &carpeta, s.entorno.buzon(), quien::llama));
    match abierto {
        Ok(canal) => {
            s.fuera.canal = Some(canal);
        }
        Err(e) => undaload_sistema::diario::anotar("canal", e),
    }
}

fn despertar_en(s: &State, espera: Duration) {
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        tokio::time::sleep(espera).await;
        buzon.despertar();
    });
}

/// La app se cierra: el widget lo dice en vez de quedarse con lo de antes.
pub(crate) fn al_salir(s: &mut State) {
    s.fuera.canal = None;
    if let Some(carpeta) = carpeta(s).filter(|c| c.is_dir()) {
        let ultimo = Estado {
            abierta: false,
            ..Estado::de(s)
        };
        s.fuera.escrito.escribir(&carpeta, &ultimo);
    }
}

impl Fuera {
    /// Cuántas cosas constan como pedidas en privado.
    pub(crate) fn cuantas_privadas(&self) -> usize {
        self.privadas.len()
    }

    /// ¿Consta que esa se pidió en privado?
    pub(crate) fn es_privada(&self, clave: &str) -> bool {
        self.privadas.contains(clave)
    }
}

/// Los motores han contado por primera vez lo que hay.
pub fn motores_leidos(s: &mut State) {
    s.fuera.motores_leidos = true;
}

/// ¿Se está pidiendo en privado? Cuenta también lo que salió de una búsqueda o de una conversación hechas así,
/// aunque ya se haya apagado.
pub(crate) fn es_en_privado(s: &State, clave: &str) -> bool {
    s.preferencias.privada
        || s.es_de_busqueda_privada(clave)
        || (s.pantalla == Pantalla::Asistente && s.conversaciones.privada())
}

/// Apunta que algo se ha pedido con la búsqueda privada: su enlace y, cuando el motor lo acepta, su descarga.
pub(crate) fn marcar_privada(s: &mut State, clave: &str) {
    if s.fuera.privadas.insert(clave.to_owned()) {
        let (motores, clave) = (s.entorno.motores(), clave.to_owned());
        s.entorno.en_fila(move || {
            if let Err(e) = motores.store().marcar_privada(&clave) {
                undaload_sistema::diario::anotar("fuera", e);
            }
        });
    }
}

/// El motor ha aceptado lo que se pidió con `clave`.
pub(crate) fn aceptada(s: &mut State, clave: &str, id: &str) {
    oferta::aceptada(s, clave, id);
    if s.fuera.privadas.contains(clave) {
        marcar_privada(s, id);
    }
}

/// Una copia que se pide en lugar de otra es igual de reservada que ella.
pub(crate) fn heredar(s: &mut State, de: &str, clave: &str) {
    crate::continuar::aceptada(s, de, clave);
    aceptada(s, de, clave);
}

/// Con la búsqueda privada puesta, lo que aparece en la lista queda marcado aunque no venga de un alta: las partes
/// de un modelo o de un juego, y lo que recoge la carpeta vigilada. Lo que comparte la persona o le manda alguien de
/// casa no lo ha buscado nadie. `habia` es lo que ya estaba.
pub(crate) fn al_listar(s: &mut State, habia: &HashSet<String>) {
    let nuevas: HashSet<String> = en_la_lista(s)
        .filter(|id| !habia.contains(*id) && !s.fuera.privadas.contains(*id))
        .filter(|id| !id.starts_with(DE_CASA))
        .map(str::to_owned)
        .collect();
    let motores = s.entorno.motores();
    for id in nuevas {
        if !motores.store().es_compartido_propio(&id).unwrap_or(false) {
            marcar_privada(s, &id);
        }
    }
}

/// Los identificadores de lo que hay en la lista.
pub(crate) fn en_la_lista(s: &State) -> impl Iterator<Item = &str> {
    let en_el_motor = s.transferencias.iter().map(|t| t.infohash.as_str());
    en_el_motor.chain(s.registro.iter().map(|d| d.infohash.as_str()))
}

/// Lo que ya se sabía que estaba, si la búsqueda privada está puesta. En la primera lectura todo es de antes.
pub(crate) fn lo_que_habia(s: &State) -> Option<HashSet<String>> {
    (s.preferencias.privada && s.fuera.motores_leidos)
        .then(|| en_la_lista(s).map(str::to_owned).collect())
}

/// La persona dice que lo de antes puede salir.
pub fn aclarar(s: &mut State) {
    s.fuera.dudosos = 0;
    if let Err(e) = s.entorno.motores().store().aclarar_dudosos() {
        s.avisar(
            crate::state::Tono::Mal(Sujeto::llamado(t!("Biblioteca"))),
            undaload_engines::fallos::frase(e.as_ref()),
        );
        return;
    }
    s.fuera.privadas = s.entorno.motores().store().privadas().unwrap_or_default();
    if let Some(obrero) = &s.biblioteca.obrero {
        obrero.releer();
    }
}

/// Mientras se da de alta algo reservado, su descarga puede salir en la lista antes de saberse que es suya: hasta
/// que se sepa, no se nombra ninguna de las nuevas.
fn puede_ser_de_un_alta_reservada(s: &State, id: &str) -> bool {
    s.altas.iter().any(|(clave, alta)| {
        alta.fallo.is_none()
            && !alta.previas.contains(id)
            && (s.fuera.privadas.contains(clave)
                || se_calla(s, || crate::continuar::se_pidio_de_adultos(s, clave)))
    })
}

/// ¿Se pidió en privado, o puede que sí?
pub fn se_pidio_en_privado(s: &State, id: &str) -> bool {
    s.fuera.privadas.contains(id) || puede_ser_de_un_alta_reservada(s, id)
}

/// ¿Hay que callarlo por ser de adultos?
pub(crate) fn se_calla(s: &State, adulta: impl FnOnce() -> bool) -> bool {
    !crate::adultos::se_dice_fuera(s) && adulta()
}

/// ¿Se puede decir fuera cómo se llama algo que está bajando?
pub fn se_puede_decir(s: &State, f: &Fila) -> bool {
    !se_pidio_en_privado(s, &f.id) && !se_calla(s, || parece_adulta(s, f))
}

/// ¿Y enseñar su imagen? La de lo de adultos no sale nunca, aunque se haya encendido que se nombre.
pub(crate) fn se_puede_ver(s: &State, f: &Fila) -> bool {
    !se_pidio_en_privado(s, &f.id) && !parece_adulta(s, f)
}

/// El widget está a la vista de cualquiera: con la duda, lo es.
fn parece_adulta(s: &State, f: &Fila) -> bool {
    let adulta = |t: &str| {
        crate::continuar::identificar(Path::new(t)).insinua()
            || crate::continuar::es_adulta(s, &f.id, Path::new(t))
    };
    adulta(f.ruta.as_deref().unwrap_or(&f.nombre)) || adulta(&f.nombre)
}

/// ¿Y algo recién pedido, que aún no está en la lista?
pub fn se_puede_decir_el_alta(s: &State, clave: &str, alta: &crate::state::Alta) -> bool {
    !s.fuera.privadas.contains(clave)
        && !se_calla(s, || {
            crate::continuar::identificar(Path::new(&alta.titulo)).insinua()
                || crate::continuar::se_pidio_de_adultos(s, clave)
        })
}

/// ¿Se pidió en privado, o no se sabe si se pidió así?
pub fn es_reservada(s: &State, f: &Ficha) -> bool {
    f.e.privado
        || f.e
            .descarga
            .as_ref()
            .is_some_and(|d| se_pidio_en_privado(s, d))
}

/// ¿Puede salir de la app algo de la Biblioteca? Ni lo de adultos, si no se ha encendido, ni lo pedido en privado, ni
/// lo que ya no está, ni lo que el análisis no da por limpio.
pub fn se_puede_ensenar(s: &State, filas: &HashMap<String, Fila>, f: &Ficha) -> bool {
    se_puede(s, filas, f, crate::adultos::se_dice_fuera(s))
}

/// Lo mismo, dicho aparte si vale lo de adultos: la paleta de la ventana no está fuera.
pub(crate) fn se_puede(
    s: &State,
    filas: &HashMap<String, Fila>,
    f: &Ficha,
    con_adultos: bool,
) -> bool {
    let fila = biblioteca::fila_de(filas, &f.e);
    f.e.tirado == 0
        && !f.e.falta
        // Lo de un servidor de casa se ve aquí, y no se va con él a ningún otro sitio.
        && !f.de_servidor()
        && !es_reservada(s, f)
        && (con_adultos
            || !crate::continuar::es_adulta_la_ficha(s, f, fila)
                // Con la duda tampoco, salvo que la persona haya dicho que no lo es.
                && (f.e.adulto == Some(false)
                    || !crate::continuar::identificar(&f.e.ruta).insinua()))
        && biblioteca::acceso(s, fila, &f.e) == Acceso::Libre
}

/// Cómo se llama fuera: lo suelto por su título, y un capítulo o un número con lo que es.
pub(crate) fn titulo_de(f: &Ficha) -> String {
    match (&f.l.grupo, &f.l.parte) {
        (Some(g), Some(parte)) => format!("{} · {parte}", g.titulo),
        _ => f.l.titulo.clone(),
    }
}

/// «Película · MKV · 1,4 GB».
fn detalle_de(f: &Ficha) -> String {
    format!(
        "{} · {} · {}",
        f.l.clase.uno(),
        f.formato(),
        formato::tamano(f.e.tamano)
    )
}

/// Una vuelta: contesta lo que hayan pedido y pone al día lo que se enseña fuera.
pub(crate) fn latir(s: &mut State, tx: &mut Tx) -> bool {
    let mut cambio = false;
    if let Some(id) = s.fuera.por_abrir.take_if(|_| s.biblioteca.cargada) {
        abrir(s, id, tx);
        cambio = true;
    }
    cambio |= dejar_para_esta_noche(s);
    cambio |= oferta::latir(s);
    let mut despues = VecDeque::new();
    while let Some(p) = s.fuera.pendientes.pop_front() {
        // Ya se han cansado de esperar.
        if p.vuelta.is_closed() {
            continue;
        }
        if !p.orden.se_puede_hacer_ya(s) {
            despues.push_back(p);
            continue;
        }
        // Contesta cuando la persona decida.
        if let Orden::Ofrecer { enlace, tamano } = p.orden {
            oferta::llega(s, enlace, tamano, p.vuelta);
            cambio = true;
            continue;
        }
        // Contesta cuando haya algo que hacer. No cambia nada de lo que se ve.
        if let Orden::UndineEspera { navegador, trae } = p.orden {
            if let Some(paquete) = crate::agente::apps::de_que_app(navegador) {
                let puerta = s.fuera.puertas.entry(paquete).or_default();
                puerta.pregunta(trae, p.vuelta);
            }
            continue;
        }
        let respuesta = hacer(s, p.orden, tx);
        // Antes de contestar: al hacerlo, macOS vuelve a leer el estado.
        contar(s, true);
        let _ = p.vuelta.send(respuesta);
        cambio = true;
    }
    s.fuera.pendientes = despues;
    if s.fuera.motores_leidos {
        contar(s, false);
    }
    spotlight::latir(s);
    cambio
}

pub(crate) fn recibir(s: &mut State, pedido: Pedido) {
    s.fuera.pendientes.push_back(pedido);
}

/// Deja escrito cómo van las descargas, si hay algo nuevo que contar.
fn contar(s: &mut State, ya: bool) {
    if !s.fuera.escrito.toca() && !ya {
        return;
    }
    let Some(carpeta) = carpeta(s).filter(|_| s.fuera.canal.is_some()) else {
        return;
    };
    let estado = Estado::de(s);
    if s.fuera.escrito.hay_que_contarlo(&estado) {
        s.fuera.escrito.escribir(&carpeta, &estado);
    }
}

/// Hace lo que se ha pedido, por el mismo camino que si se hubiera pulsado.
fn hacer(s: &mut State, orden: Orden, tx: &mut Tx) -> Respuesta {
    match orden {
        Orden::Buscar { texto, confirmado } => {
            let texto = texto.trim();
            if texto.is_empty() {
                return Respuesta::no(t!("Falta decir qué buscar"));
            }
            if !confirmado && !(s.fuera.hay_alguien)() {
                return Respuesta::preguntar(tf!("¿Buscar «{texto}» en Undaload?"));
            }
            s.ir_a(Pantalla::Buscar);
            runtime::buscar_texto(s, texto);
            crate::sistema::abrir_ventana();
            Respuesta::en_la_ventana(t!("Buscando en Undaload"))
        }
        Orden::Anadir {
            enlaces,
            confirmado,
        } => anadir(s, &enlaces, confirmado),
        Orden::Proponer { enlaces } => proponer(s, &enlaces),
        // Lo atiende `oferta`, que no contesta en el momento.
        Orden::Ofrecer { .. } | Orden::UndineEspera { .. } => Respuesta::no(""),
        Orden::QueSeBaja => Respuesta::si(Estado::de(s).frase()),
        Orden::Pausar => {
            let cuantas = las_que(s, descarga::se_puede_pausar);
            runtime::pausar_todo(s);
            Respuesta::si(match cuantas {
                0 => t!("No se estaba descargando nada").to_owned(),
                1 => t!("En pausa").to_owned(),
                n => tf!("{n} descargas en pausa"),
            })
        }
        Orden::Seguir { confirmado } => {
            let cuantas = las_que_seguirian(s);
            if cuantas == 0 {
                return Respuesta::si(t!("No hay nada en pausa"));
            }
            if !confirmado && !(s.fuera.hay_alguien)() {
                return Respuesta::preguntar(match cuantas {
                    1 => t!("¿Seguir con la descarga que está en pausa?").to_owned(),
                    n => tf!("¿Seguir con las {n} descargas que están en pausa?"),
                });
            }
            runtime::seguir_todo(s);
            Respuesta::si(match cuantas {
                1 => t!("Se sigue descargando").to_owned(),
                n => tf!("Siguen {n} descargas"),
            })
        }
        Orden::Elementos { texto, ids } => Respuesta {
            elementos: Some(elementos(s, texto.as_deref(), ids.as_deref())),
            ..Respuesta::si("")
        },
        Orden::Abrir { ids } => match ids.first() {
            Some(id) => abrir(s, *id, tx),
            None => Respuesta::no(t!("Falta decir qué abrir")),
        },
        Orden::EstaNoche { texto, confirmado } => {
            let texto = texto.trim();
            if texto.is_empty() {
                return Respuesta::no(t!("Falta decir qué quieres ver"));
            }
            if !confirmado && !(s.fuera.hay_alguien)() {
                return Respuesta::preguntar(tf!(
                    "¿Dejar «{texto}» descargándose para esta noche?"
                ));
            }
            esta_noche(s, texto)
        }
        // Se pide cómo ha de quedar y no que cambie: el control puede llevar un rato sin repintarse.
        Orden::Tranquilo { puesto } => {
            if s.tranquilo != puesto {
                runtime::alternar_tranquilo(s);
            }
            Respuesta::si(if puesto {
                t!("Modo tranquilo: las descargas ceden el paso")
            } else {
                t!("Modo tranquilo apagado")
            })
        }
        Orden::Privada { puesto } => {
            if s.preferencias.privada != puesto {
                runtime::alternar_privada(s);
            }
            Respuesta::si(if puesto {
                t!("Búsqueda privada encendida")
            } else {
                t!("Búsqueda privada apagada")
            })
        }
    }
}

/// Lo busca y, cuando acabe, lo deja para esta noche. Cuál llega a tiempo lo decide `noche.rs`.
fn esta_noche(s: &mut State, texto: &str) -> Respuesta {
    let antes = s.busqueda.as_ref().map(|b| b.id);
    s.ir_a(Pantalla::Buscar);
    runtime::buscar_texto(s, texto);
    crate::sistema::abrir_ventana();
    let nueva = s
        .busqueda
        .as_ref()
        .map(|b| b.id)
        .filter(|b| Some(*b) != antes);
    s.fuera.para_esta_noche = nueva;
    match nueva {
        Some(_) => Respuesta::en_la_ventana(tf!(
            "Buscando «{texto}» para esta noche. En Undaload verás cómo queda"
        )),
        None => Respuesta::no(tf!("No se ha podido buscar «{texto}»")),
    }
}

/// La búsqueda de «Esta noche» ha acabado. Si está claro qué obra se pedía, se deja bajando; si hay varias que se
/// llaman igual, o ninguna, la elige la persona.
fn dejar_para_esta_noche(s: &mut State) -> bool {
    let Some(cual) = s.fuera.para_esta_noche else {
        return false;
    };
    let suya = s.busqueda.as_ref().filter(|b| b.id == cual);
    let Some(texto) = suya.map(|b| b.texto.clone()) else {
        // Ya se está buscando otra cosa.
        s.fuera.para_esta_noche = None;
        return false;
    };
    if suya.is_some_and(|b| b.pendientes() > 0) {
        return false;
    }
    s.fuera.para_esta_noche = None;
    s.asegurar_resultados();
    match la_obra_que_se_pide(&texto, &s.resultados) {
        Some(r) => crate::noche::pedir(s, &r, crate::noche::Senalada::Obra),
        None if s.resultados.is_empty() => {}
        None => s.avisar(
            crate::state::Tono::Bien,
            t!("Elige cuál quieres para esta noche"),
        ),
    }
    true
}

/// Entre lo encontrado, la única obra que se llama como se ha dicho, con su año o sin él.
fn la_obra_que_se_pide(texto: &str, resultados: &[Resultado]) -> Option<Resultado> {
    let pedida = formato::llano(texto);
    let suyos: Vec<(String, &Resultado)> = resultados
        .iter()
        .filter(|r| crate::noche::se_ofrece(r) && r.aviso.is_none())
        .map(|r| (formato::llano(&crate::obra::de_resultado(r)), r))
        .filter(|(titulo, _)| {
            let sin_ano = titulo.rsplit_once(" (").map_or(titulo.as_str(), |(t, _)| t);
            let junto = titulo.replace(['(', ')'], "");
            [titulo.as_str(), sin_ano, &junto].contains(&pedida.as_str())
        })
        .collect();
    let (primera, r) = suyos.first()?;
    suyos
        .iter()
        .all(|(t, _)| t == primera)
        .then(|| (*r).clone())
}

/// Cuántas de las que se pueden decir.
fn las_que(s: &State, cuales: fn(&State, &Fila) -> bool) -> usize {
    let filas = s.filas();
    let suyas = filas.iter().filter(|f| f.viva && cuales(s, f));
    suyas.filter(|f| se_puede_decir(s, f)).count()
}

/// Cuántas de las que seguirían se pueden decir.
fn las_que_seguirian(s: &State) -> usize {
    let filas = runtime::las_que_seguirian(s);
    let filas = filas.iter().filter_map(|id| s.fila_por_id(id));
    filas.filter(|f| se_puede_decir(s, f)).count()
}

/// Los enlaces que se entienden de lo que ha llegado. Los que llevan dentro un usuario y una contraseña, no: lo
/// que se baja queda apuntado, y con ellos quedarían también.
fn leer(enlaces: &[String]) -> Result<Vec<Enlace>, &'static str> {
    let todos = Enlace::varios(&enlaces.join("\n"));
    let habia = !todos.is_empty();
    let valen: Vec<_> = todos
        .into_iter()
        .filter(|e| !con_clave(e.texto()))
        .collect();
    match (valen.is_empty(), habia) {
        (false, _) => Ok(valen),
        (true, true) => Err(t!(
            "Ese enlace lleva dentro un usuario y una contraseña: no se manda"
        )),
        (true, false) => Err(t!("Undaload no reconoce ese enlace")),
    }
}

/// `https://usuario:clave@…`
fn con_clave(enlace: &str) -> bool {
    let empieza = |con: &str| {
        enlace
            .get(..con.len())
            .is_some_and(|p| p.eq_ignore_ascii_case(con))
    };
    (empieza("http://") || empieza("https://"))
        && enlace
            .split("://")
            .nth(1)
            .and_then(|r| r.split(['/', '?', '#']).next())
            .is_some_and(|servidor| servidor.contains('@'))
}

fn anadir(s: &mut State, enlaces: &[String], confirmado: bool) -> Respuesta {
    let enlaces = match leer(enlaces) {
        Ok(enlaces) => enlaces,
        Err(motivo) => return Respuesta::no(motivo),
    };
    let cuales = match &enlaces[..] {
        [uno] => tf!("«{}»", uno.nombre()),
        varios => tf!("{} enlaces", varios.len()),
    };
    if !confirmado && !(s.fuera.hay_alguien)() {
        return Respuesta::preguntar(tf!("¿Descargar {cuales} con Undaload?"));
    }
    let texto = juntos(&enlaces);
    // Con otro cuadro delante, lo que se haga ahora se lo llevaría por medio. Y lo que no
    // puede ir por Tor lo dice antes el cuadro.
    if s.dialogo.is_some() || crate::por_la_normal::no_va_por_tor(s, &texto) {
        return ensenar(s, &texto);
    }
    let en_marcha = |s: &State| -> Vec<bool> {
        enlaces
            .iter()
            .map(|e| s.altas.get(e.texto()).is_some_and(|a| a.fallo.is_none()))
            .collect()
    };
    let (pantalla, antes) = (s.pantalla, en_marcha(s));
    let se_tenian = enlaces
        .iter()
        .filter(|e| runtime::ya_esta(s, e, undaload_engines::video::Calidad::default()))
        .count();
    s.poner(Dialogo::Anadir {
        texto: rune::TextEdit::new(&texto),
        carpeta: None,
    });
    runtime::anadir(s);
    if s.dialogo.is_some() {
        // Hay que elegir algo: la calidad, qué hacer si no cabe…
        s.ir_a(Pantalla::Descargas);
        crate::sistema::abrir_ventana();
        return Respuesta::en_la_ventana(tf!("Falta decidir algo de {cuales}: está en Undaload"));
    }
    // Quien esté usando la ventana sigue donde estaba.
    s.pantalla = pantalla;
    let nuevas = en_marcha(s)
        .iter()
        .zip(&antes)
        .filter(|(ahora, antes)| **ahora && !**antes)
        .count();
    let estaban = se_tenian + antes.iter().filter(|a| **a).count();
    match (nuevas, enlaces.len()) {
        (n, de) if n == de => Respuesta::si(tf!("Descargando {cuales}")),
        (0, de) if estaban >= de => Respuesta::si(tf!("Ya tienes {cuales}")),
        (0, _) => Respuesta::no(tf!(
            "No se ha podido añadir {cuales}: en Undaload pone por qué"
        )),
        (n, de) => Respuesta::si(tf!("Descargando {n} de {de} enlaces")),
    }
}

/// Enseña los enlaces que manda un navegador: nada se baja hasta que la persona lo diga. Una web no puede
/// señalar un archivo de este Mac.
fn proponer(s: &mut State, enlaces: &[String]) -> Respuesta {
    let enlaces = match leer(enlaces) {
        Ok(enlaces) => enlaces,
        Err(motivo) => return Respuesta::no(motivo),
    };
    let de_la_web: Vec<_> = enlaces
        .into_iter()
        .filter(|e| !matches!(e, Enlace::Archivo(_)))
        .collect();
    if de_la_web.is_empty() {
        return Respuesta::no(t!("Undaload no reconoce ese enlace"));
    }
    ensenar(s, &juntos(&de_la_web))
}

fn juntos(enlaces: &[Enlace]) -> String {
    enlaces
        .iter()
        .map(Enlace::texto)
        .collect::<Vec<_>>()
        .join("\n")
}

fn ensenar(s: &mut State, texto: &str) -> Respuesta {
    runtime::pegar_pedido(s, texto);
    crate::sistema::abrir_ventana();
    Respuesta::en_la_ventana(t!("Te espera en Undaload"))
}

fn elementos(s: &State, texto: Option<&str>, ids: Option<&[i64]>) -> Vec<Elemento> {
    let filas = biblioteca::filas_por_id(s);
    let buscado: Vec<String> = formato::llano(texto.unwrap_or_default())
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let mut suyas: Vec<&Ficha> = s
        .biblioteca
        .fichas
        .iter()
        .map(Arc::as_ref)
        .filter(|f: &&Ficha| ids.is_none_or(|ids| ids.contains(&f.e.id)))
        .filter(|f| buscado.iter().all(|p| f.llano.contains(p.as_str())))
        .filter(|f| se_puede_ensenar(s, &filas, f))
        .collect();
    suyas.sort_by_key(|f| (std::cmp::Reverse(f.e.anadido), f.e.id));
    if ids.is_none() {
        suyas.truncate(ELEMENTOS);
    }
    suyas
        .into_iter()
        .map(|f| Elemento {
            id: f.e.id,
            titulo: titulo_de(f),
            detalle: detalle_de(f),
            portada: s.fuera.spotlight.portada(f.e.id),
        })
        .collect()
}

/// Se ha elegido algo en Spotlight.
pub fn abrir_de_spotlight(s: &mut State, identificador: &str) {
    crate::sistema::abrir_ventana();
    s.fuera.por_abrir = spotlight::numero(identificador);
}

fn abrir(s: &mut State, id: i64, tx: &mut Tx) -> Respuesta {
    crate::sistema::abrir_ventana();
    let fichas = Arc::clone(&s.biblioteca.fichas);
    let filas = biblioteca::filas_por_id(s);
    let suya = fichas.iter().find(|f| f.e.id == id);
    let Some(f) = suya.filter(|f| se_puede_ensenar(s, &filas, f)) else {
        let dice = t!("Eso ya no está en tu Biblioteca");
        s.avisar(crate::state::Tono::Mal(Sujeto::LaApp), dice);
        return Respuesta::no(dice);
    };
    biblioteca::acciones::abrir(s, &[id], tx);
    Respuesta::en_la_ventana(tf!("Abriendo {}", titulo_de(f)))
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventSourceSecondsSinceLastEventType(estado: i32, clase: u32) -> f64;
}

/// ¿Ha tocado alguien el teclado o el ratón hace poco? Con la pantalla bloqueada tampoco se toca nada.
pub(crate) fn hay_alguien() -> bool {
    const DE_LA_SESION: i32 = 0;
    const CUALQUIERA: u32 = u32::MAX;
    // SAFETY: es una lectura sin punteros, que se puede hacer desde cualquier hilo.
    unsafe { CGEventSourceSecondsSinceLastEventType(DE_LA_SESION, CUALQUIERA) < AUSENTE }
}

/// Lo que llega a la interfaz desde el trabajo de fondo de aquí.
#[derive(Debug)]
pub enum Noticia {
    /// Se ha puesto al día Spotlight.
    Spotlight(spotlight::Hecho),
    /// De lo que se pidió con una clave ha entrado esta descarga. De una lista de vídeos entran muchas, y el alta
    /// solo dice una.
    Entra(String, String),
    /// Si lo que ofrece un navegador se puede bajar aquí.
    Mirada(u64, bool),
}

impl Noticia {
    pub(crate) fn entra(clave: &str, id: &str) -> Evento {
        Self::Entra(clave.to_owned(), id.to_owned()).into()
    }
}

pub(crate) fn enterarse(s: &mut State, noticia: Noticia) {
    match noticia {
        Noticia::Spotlight(hecho) => {
            if hecho.faltan {
                despertar_en(s, spotlight::SEGUIDO);
            }
            s.fuera.spotlight.acabar(hecho);
        }
        Noticia::Entra(clave, id) => {
            crate::continuar::aceptada(s, &clave, &id);
            aceptada(s, &clave, &id);
        }
        Noticia::Mirada(numero, vale) => oferta::mirada(s, numero, vale),
    }
}

impl From<Noticia> for Evento {
    fn from(noticia: Noticia) -> Self {
        Self::DeFuera(noticia)
    }
}
