//! Lo que la persona ha comprado en itch.io: su lista, la copia que guarda de cada cosa y las versiones
//! nuevas.
//!
//! Aquí está lo que se sabe y cómo se pregunta; cómo se entra, en `entrar.rs`; guardar, ponerlo al día y
//! comprobarlo, en `guardar.rs`. Lo que se baja es una descarga más, con su análisis y su fila en Descargas, y
//! se instala o se abre como cualquier otra. Comprar, pagar y borrar no se puede desde aquí.
//!
//! La clave de la cuenta no sale de [`Cuentas`]: ni en los ajustes, ni en `compras.json`, ni en ninguna noticia.

pub mod entrar;
pub mod guardar;

#[cfg(test)]
pub(crate) mod pruebas;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rune::TextEdit;
use serde::{Deserialize, Serialize};
use undaload_brain::agente::orden::Compradas;
use undaload_engines::fallos::{Diciendo as _, HaFallado as _};
use undaload_sources::compras::{self as tienda, Archivo, Compra, Fallo, Para, Servidor};
use undaload_sources::cuentas::{Clave, Cuentas, Sitio};
use undaload_sources::net::{HttpTransport as _, Request};
use undaload_sources::rank;
use undaload_sources::veto::{self, Donde};

use crate::consultor::InfraRed;
use crate::formato;
use crate::runtime::Evento;
use crate::state::{Dialogo, State};
use crate::{biblioteca, cuentas};

pub use guardar::{Copia, Encargo, Gustos, Salud};

/// Con qué se presenta la app en itch.io. Lo da su web al registrarla (Ajustes › Aplicaciones de OAuth, con
/// `http://127.0.0.1:1234/callback` de vuelta) y no es secreto. Sin él no se puede entrar, y no se ofrece.
pub const CLIENTE: Option<&str> = None;

/// Lo que se espera a una respuesta.
const PLAZO: Duration = Duration::from_secs(20);
/// Entre una pregunta y otra. itch.io no publica cuánto admite; su propia app no pasa de ocho por segundo.
const PASO: Duration = Duration::from_millis(250);
/// Lo que vale una lista: al entrar pasado esto se vuelve a pedir.
const FRESCA: i64 = 3_600;

/// Lo que se recuerda de una vez para otra, en `compras.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Registro {
    /// Lo comprado, lo último delante.
    pub lista: Vec<Compra>,
    /// Cuándo se leyó, en segundos Unix.
    pub leida: Option<i64>,
    /// Los archivos de cada cosa, por el número del juego, si se han mirado.
    pub archivos: BTreeMap<u64, Vec<Archivo>>,
    /// Lo guardado.
    pub copias: Vec<Copia>,
    /// Lo que se está bajando.
    pub encargos: Vec<Encargo>,
    /// Cuándo se miró si había versiones nuevas.
    pub miradas: Option<i64>,
}

/// Qué parte de lo comprado se ve.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filtro {
    #[default]
    Todo,
    /// Lo que su autor dice que es para Mac.
    ParaMac,
    /// De lo que no hay copia.
    SinGuardar,
    /// De lo que hay otra versión que la guardada.
    Nuevas,
}

impl Filtro {
    pub const TODOS: [Self; 4] = [Self::Todo, Self::ParaMac, Self::SinGuardar, Self::Nuevas];

    pub fn nombre(self) -> &'static str {
        match self {
            Self::Todo => t!("Todo"),
            Self::ParaMac => t!("Para Mac"),
            Self::SinGuardar => t!("Sin guardar"),
            Self::Nuevas => t!("Con versión nueva"),
        }
    }

    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Todo => "todo",
            Self::ParaMac => "mac",
            Self::SinGuardar => "sin-guardar",
            Self::Nuevas => "nuevas",
        }
    }
}

/// Los cuadros de aquí.
#[derive(Clone, Debug)]
pub enum Cuadro {
    /// Se está entrando en itch.io, en el navegador.
    Entrar {
        /// Mientras se espera a que vuelva; al soltarlo se deja de esperar.
        espera: Option<entrar::Espera>,
        fallo: Option<String>,
    },
    /// Qué se guarda y dónde.
    Guardar {
        /// De qué juegos.
        juegos: Vec<u64>,
        /// Dónde, si se ha pedido un sitio para esto; al aceptar es el de siempre.
        carpeta: Option<PathBuf>,
    },
}

/// Lo que cuenta el trabajo de fondo. Nunca lleva la clave.
#[derive(Debug)]
pub enum Noticia {
    /// Con qué nombre se ha entrado, o por qué no; nada si la persona ha dicho que no en su web.
    Entrada(Result<Option<String>, String>),
    /// Si itch.io ha anulado la sesión al cerrarla.
    Anulada(bool),
    /// La lista entera.
    Lista(Result<Vec<Compra>, Mal>),
    /// Los archivos de un juego.
    Archivos(u64, Result<Vec<Archivo>, Mal>),
    /// Ya se ha preguntado por todos los que se pidieron, y si es para ponerlos al día.
    Mirados(ParaQue),
    /// No se ha podido pedir una descarga.
    NoPedida(String, String),
    /// Lo que mide y la huella de una que ha terminado.
    Medida(String, Result<(PathBuf, u64, String), String>),
    /// Cómo está cada copia.
    Comprobadas(Vec<(PathBuf, Result<Salud, String>)>),
}

/// Por qué se pregunta por los archivos de varios juegos.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParaQue {
    /// Para decir cuánto ocupa lo que se va a guardar.
    Elegir,
    /// Para saber si hay versiones nuevas.
    Avisar,
    /// Para bajarlas, que es lo que quiere la persona.
    PonerAlDia,
}

/// Por qué no se ha sabido algo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mal {
    /// Lo dice itch.io.
    Tienda(Fallo),
    /// No se ha llegado a preguntar.
    Red(String),
}

impl Mal {
    pub fn frase(&self) -> String {
        match self {
            Self::Tienda(f) => f.frase(),
            Self::Red(m) => m.clone(),
        }
    }
}

/// Todo lo de aquí.
#[derive(Debug)]
pub struct Compras {
    pub registro: Registro,
    pub(crate) cliente: Option<&'static str>,
    pub(crate) servidor: Servidor,
    /// Se está pidiendo la lista.
    pub leyendo: bool,
    /// Por qué no se ha podido leer.
    pub fallo: Option<Mal>,
    /// Los juegos por cuyos archivos se está preguntando.
    pub preguntando: BTreeSet<u64>,
    /// De cuáles no se ha podido saber, y por qué.
    pub sin_saber: BTreeMap<u64, Mal>,
    /// Se está mirando si hay versiones nuevas.
    pub mirando: Option<ParaQue>,
    /// Se están comprobando las copias.
    pub comprobando: bool,
    /// La ficha abierta.
    pub abierta: Option<u64>,
    /// Los elegidos para guardar.
    pub elegidas: BTreeSet<u64>,
    pub filtro: Filtro,
    pub buscar: TextEdit,
    /// De uno en uno y sin prisa, pregunte quien pregunte.
    turno: Arc<tokio::sync::Mutex<Option<Instant>>>,
    /// Las descargas que ya se han visto en la lista: si dejan de estar es que se han quitado.
    vistas: BTreeSet<String>,
    /// Las que se están midiendo.
    midiendo: BTreeSet<String>,
}

impl Default for Compras {
    fn default() -> Self {
        Self {
            registro: Registro::default(),
            cliente: CLIENTE,
            servidor: Servidor::default(),
            leyendo: false,
            fallo: None,
            preguntando: BTreeSet::new(),
            sin_saber: BTreeMap::new(),
            mirando: None,
            comprobando: false,
            abierta: None,
            elegidas: BTreeSet::new(),
            filtro: Filtro::default(),
            buscar: TextEdit::new(""),
            turno: Arc::default(),
            vistas: BTreeSet::new(),
            midiendo: BTreeSet::new(),
        }
    }
}

impl Compras {
    pub fn de(&self, juego: u64) -> Option<&Compra> {
        self.registro.lista.iter().find(|c| c.juego == juego)
    }

    /// Los archivos de un juego, si se han mirado.
    pub fn archivos(&self, juego: u64) -> Option<&[Archivo]> {
        self.registro.archivos.get(&juego).map(Vec::as_slice)
    }

    /// Lo guardado de un juego.
    pub fn copias(&self, juego: u64) -> impl Iterator<Item = &Copia> {
        self.registro
            .copias
            .iter()
            .filter(move |c| c.juego == juego)
    }

    /// Para qué sistemas es. Lo que dicen sus archivos manda sobre lo que dice su página, que a veces calla.
    pub fn para(&self, c: &Compra) -> Vec<Para> {
        let de_archivos: BTreeSet<Para> = self
            .archivos(c.juego)
            .unwrap_or_default()
            .iter()
            .flat_map(|a| a.para.iter().copied())
            .collect();
        if de_archivos.is_empty() {
            c.para.clone()
        } else {
            de_archivos.into_iter().collect()
        }
    }
}

/// ¿Se ofrece? Sin haber registrado la app en itch.io no hay forma de entrar.
pub fn se_ofrece(s: &State) -> bool {
    s.compras.cliente.is_some()
}

/// ¿Hay algo que enseñar en su apartado?
pub fn hay(s: &State) -> bool {
    dentro(s) || !s.compras.registro.copias.is_empty()
}

/// Se ha entrado con la cuenta.
pub fn dentro(s: &State) -> bool {
    cuentas::nombre(s, Sitio::Itch).is_some()
}

/// Lee lo que se recordaba y sigue con lo que estaba a medias.
pub(crate) fn empezar(s: &mut State) {
    let Some(ruta) = s.entorno.junto_a_ajustes("compras.json") else {
        return;
    };
    // Uno que no se puede leer se aparta: dentro está dónde quedó cada copia.
    let leido = undaload_engines::guardado::leer(&ruta, |b| serde_json::from_slice(b).ok());
    if let Some(registro) = leido {
        s.compras.registro = registro;
    }
}

/// Lo guarda, sin que la ventana espere al disco.
pub(crate) fn recordar(s: &State) {
    let Some(ruta) = s.entorno.junto_a_ajustes("compras.json") else {
        return;
    };
    let Ok(datos) = serde_json::to_vec(&s.compras.registro) else {
        return;
    };
    s.entorno.en_fila(move || {
        undaload_engines::guardado::guardar(&ruta, &datos).ha_fallado("compras");
    });
}

/// Con qué se pregunta desde fuera del hilo de la interfaz.
#[derive(Clone)]
pub(crate) struct Mostrador {
    infra: Arc<InfraRed>,
    cuentas: Cuentas,
    pub(crate) servidor: Servidor,
    turno: Arc<tokio::sync::Mutex<Option<Instant>>>,
}

impl Mostrador {
    pub(crate) fn de(s: &State) -> Self {
        Self {
            infra: s.entorno.infra(),
            cuentas: s.entorno.cuentas(),
            servidor: s.compras.servidor.clone(),
            turno: s.compras.turno.clone(),
        }
    }

    /// Manda una petición, sin seguir redirecciones: la clave no va a otro sitio.
    pub(crate) async fn mandar(&self, peticion: Request) -> Result<(u16, String), String> {
        let mut turno = self.turno.lock().await;
        if let Some(antes) = *turno {
            tokio::time::sleep(PASO.saturating_sub(antes.elapsed())).await;
        }
        let r = self
            .infra
            .directa(PLAZO, None)
            .get_no_redirect(peticion)
            .await
            .diciendo("compras", t!("No se ha podido conectar con itch.io"));
        *turno = Some(Instant::now());
        r.map(|r| (r.status, r.body_text()))
    }

    /// Pregunta algo con la cuenta y lo entiende con `leer`. Si pide esperar, espera una vez.
    async fn con_la_cuenta<T>(
        &self,
        pide: impl Fn(&Servidor, &Clave) -> Request,
        leer: impl Fn(u16, &str) -> Result<T, Fallo>,
    ) -> Result<T, Mal> {
        const RATO: Duration = Duration::from_secs(8);
        let mut esperado = false;
        loop {
            // Se mira cada vez: puede haberse cerrado la sesión o encendido la búsqueda privada.
            let clave = self.cuentas.clave_de(Sitio::Itch).ok_or_else(|| {
                Mal::Red(if self.cuentas.calladas() {
                    (*cuentas::CALLADAS).to_owned()
                } else {
                    t!("Entra en itch.io para ver lo que has comprado").to_owned()
                })
            })?;
            let (estado, cuerpo) = self
                .mandar(pide(&self.servidor, &clave))
                .await
                .map_err(Mal::Red)?;
            match leer(estado, &cuerpo) {
                Err(Fallo::Espera) if !esperado => {
                    esperado = true;
                    tokio::time::sleep(RATO).await;
                }
                fin => return fin.map_err(Mal::Tienda),
            }
        }
    }

    async fn lista(&self) -> Result<Vec<Compra>, Mal> {
        let mut todas = Vec::new();
        for pagina in 1..=tienda::PAGINAS {
            let suya = self
                .con_la_cuenta(|s, k| s.comprado(k, pagina), tienda::leer_comprado)
                .await?;
            let Some(mas) = suya else { break };
            todas.extend(mas);
        }
        todas.retain(|c| !vetada(c));
        Ok(tienda::sin_repetir(todas))
    }

    async fn archivos(&self, c: &Compra) -> Result<Vec<Archivo>, Mal> {
        let mut suyos = self
            .con_la_cuenta(|s, k| s.archivos(k, c), tienda::leer_archivos)
            .await?;
        suyos.retain(|a| !veto::vetado(&a.nombre, Donde::Corriente));
        Ok(suyos)
    }
}

/// Lo que no se enseña a nadie, venga de donde venga.
fn vetada(c: &Compra) -> bool {
    veto::vetado(&format!("{} {}", c.titulo, c.autor), Donde::Corriente)
}

/// ¿Es para adultos? itch.io no lo dice: por su nombre.
fn adulta(c: &Compra) -> bool {
    rank::insinua_adultos(&c.titulo)
}

/// ¿Se puede enseñar ahora ese? Con el candado echado, lo de adultos no.
pub fn se_ve(s: &State, juego: u64) -> bool {
    crate::candado::se_ensena(s, || s.compras.de(juego).is_some_and(adulta))
}

/// Las que son así, de las que se pueden enseñar.
pub(crate) fn las_que_son(s: &State, cuales: Option<Compradas>) -> Vec<&Compra> {
    let es = |c: &Compra| match cuales {
        None => true,
        Some(Compradas::ParaMac) => pasa(s, c, Filtro::ParaMac),
        Some(Compradas::SinGuardar) => pasa(s, c, Filtro::SinGuardar),
        Some(Compradas::Guardadas) => !pasa(s, c, Filtro::SinGuardar),
        Some(Compradas::Nuevas) => pasa(s, c, Filtro::Nuevas),
    };
    let todas = s.compras.registro.lista.iter();
    todas
        .filter(|c| crate::candado::se_ensena(s, || adulta(c)) && es(c))
        .collect()
}

/// Va a su apartado de la Biblioteca.
pub fn ir(s: &mut State) {
    biblioteca::ir(s, biblioteca::Sitio::Compras);
}

/// Se ha llegado a su apartado: si lo que se sabe es viejo, se vuelve a preguntar.
pub(crate) fn al_entrar(s: &mut State) {
    let hace_poco = |t: i64| crate::consultor::ahora().saturating_sub(t) < FRESCA;
    if !s.compras.registro.leida.is_some_and(hace_poco) {
        leer(s);
    }
}

/// Pide la lista.
pub fn leer(s: &mut State) {
    if s.compras.leyendo || !cuentas::lista(s, Sitio::Itch) {
        return;
    }
    s.compras.leyendo = true;
    s.compras.fallo = None;
    let (mostrador, buzon) = (Mostrador::de(s), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let fin = mostrador.lista().await;
        buzon.enviar(Evento::Compras(Noticia::Lista(fin)));
    });
}

/// Pregunta por los archivos de esos juegos, uno detrás de otro.
pub(crate) fn preguntar(s: &mut State, juegos: Vec<u64>, para: ParaQue) {
    let cuales: Vec<Compra> = juegos
        .iter()
        .filter_map(|j| s.compras.de(*j).cloned())
        .collect();
    for c in &cuales {
        s.compras.preguntando.insert(c.juego);
        s.compras.sin_saber.remove(&c.juego);
    }
    if para != ParaQue::Elegir {
        s.compras.mirando = Some(para);
    }
    let (mostrador, buzon) = (Mostrador::de(s), s.entorno.buzon());
    s.entorno.lanzar(async move {
        for c in cuales {
            let suyos = mostrador.archivos(&c).await;
            // Sin sesión, con las demás pasaría lo mismo.
            let fuera = suyos == Err(Mal::Tienda(Fallo::Fuera));
            buzon.enviar(Evento::Compras(Noticia::Archivos(c.juego, suyos)));
            if fuera {
                break;
            }
        }
        buzon.enviar(Evento::Compras(Noticia::Mirados(para)));
    });
}

/// Abre la ficha de uno, o la cierra.
pub fn abrir(s: &mut State, juego: Option<u64>) {
    s.compras.abierta = juego;
    let Some(juego) = juego else { return };
    if s.compras.archivos(juego).is_none()
        && !s.compras.preguntando.contains(&juego)
        && cuentas::lista(s, Sitio::Itch)
    {
        preguntar(s, vec![juego], ParaQue::Elegir);
    }
}

/// Vuelve a preguntar por los archivos de uno.
pub fn otra_vez(s: &mut State, juego: u64) {
    if !s.compras.preguntando.contains(&juego) {
        preguntar(s, vec![juego], ParaQue::Elegir);
    }
}

/// Lo elige para guardarlo, o deja de elegirlo.
pub fn elegir(s: &mut State, juego: u64) {
    if !s.compras.elegidas.remove(&juego) {
        s.compras.elegidas.insert(juego);
    }
}

/// Las que se ven, con su filtro y lo que se busca.
pub fn a_la_vista(s: &State) -> Vec<&Compra> {
    let c = &s.compras;
    let buscado = formato::llano(&c.buscar.text);
    let palabras: Vec<&str> = buscado.split_whitespace().collect();
    c.registro
        .lista
        .iter()
        .filter(|x| crate::candado::se_ensena(s, || adulta(x)))
        .filter(|x| pasa(s, x, c.filtro))
        .filter(|x| {
            palabras.is_empty() || {
                let suyo = formato::llano(&format!("{} {}", x.titulo, x.autor));
                palabras.iter().all(|p| suyo.contains(p))
            }
        })
        .collect()
}

fn pasa(s: &State, c: &Compra, filtro: Filtro) -> bool {
    match filtro {
        Filtro::Todo => true,
        Filtro::ParaMac => s.compras.para(c).contains(&Para::Mac),
        Filtro::SinGuardar => s.compras.copias(c.juego).next().is_none(),
        Filtro::Nuevas => !guardar::nuevas(s, c.juego).is_empty(),
    }
}

/// Cuántas hay de cada clase, para saber qué filtros ofrecer.
pub fn cuantas(s: &State, filtro: Filtro) -> usize {
    s.compras
        .registro
        .lista
        .iter()
        .filter(|x| crate::candado::se_ensena(s, || adulta(x)) && pasa(s, x, filtro))
        .count()
}

/// Ha llegado algo del trabajo de fondo.
pub(crate) fn recibir(s: &mut State, noticia: Noticia) {
    match noticia {
        Noticia::Entrada(fin) => entrar::recibir(s, fin),
        Noticia::Anulada(bien) => entrar::anulada(s, bien),
        Noticia::Lista(fin) => {
            s.compras.leyendo = false;
            // Se cerró la sesión mientras contestaba: esa lista ya no es de nadie.
            if !dentro(s) {
                return;
            }
            match fin {
                Ok(lista) => {
                    let siguen: BTreeSet<u64> = lista.iter().map(|c| c.juego).collect();
                    let r = &mut s.compras.registro;
                    // De lo que ya no sale, pero está guardado, se sigue sabiendo qué es.
                    let idas: Vec<Compra> = r
                        .lista
                        .drain(..)
                        .filter(|c| {
                            !siguen.contains(&c.juego)
                                && r.copias.iter().any(|x| x.juego == c.juego)
                        })
                        .collect();
                    r.lista = lista;
                    r.lista.extend(idas);
                    r.leida = Some(crate::consultor::ahora());
                    s.compras.elegidas.retain(|j| siguen.contains(j));
                    recordar(s);
                }
                Err(mal) => s.compras.fallo = Some(mal),
            }
        }
        Noticia::Archivos(juego, fin) => {
            s.compras.preguntando.remove(&juego);
            if !dentro(s) {
                return;
            }
            match fin {
                Ok(suyos) => {
                    s.compras.registro.archivos.insert(juego, suyos);
                }
                Err(mal) => {
                    s.compras.sin_saber.insert(juego, mal);
                }
            }
        }
        Noticia::Mirados(para) => guardar::mirados(s, para),
        Noticia::NoPedida(id, motivo) => guardar::no_pedida(s, &id, &motivo),
        Noticia::Medida(id, fin) => guardar::medida(s, &id, fin),
        Noticia::Comprobadas(como) => guardar::comprobadas(s, como),
    }
}

/// Mira en cada vuelta qué ha llegado. Dice si ha cambiado algo.
pub(crate) fn latir(s: &mut State) -> bool {
    guardar::latir(s) | guardar::al_dia_sola(s)
}

/// El cuadro que esté abierto, si es de aquí.
pub(crate) fn cuadro(s: &mut State) -> Option<&mut Cuadro> {
    match &mut s.dialogo {
        Some(Dialogo::Compras(c)) => Some(c),
        _ => None,
    }
}

/// Abre la página de un juego en itch.io.
pub fn ver_en_su_web(s: &mut State, juego: u64, tx: &mut rune::Tx) {
    let web = s.compras.de(juego).map(|c| c.web.clone());
    let Some(web) = web.filter(|w| !w.is_empty()) else {
        return;
    };
    crate::navegador::puente::abrir_web(s, &web, tx);
}
