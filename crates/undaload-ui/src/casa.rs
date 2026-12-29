//! En casa: los aparatos de la misma red con los que se manda y se recibe, y manejar la app desde el móvil.
//!
//! Aquí está lo que se ve y lo que se puede hacer. Los aparatos y la página son de `undaload-casa`; lo que pide un
//! móvil lo atiende [`movil`], y el paso de unos a otros es [`montaje`].

pub(crate) mod charla;
pub(crate) mod fuera;
mod mando;
pub(crate) mod montaje;
pub(crate) mod movil;
#[cfg(test)]
mod pruebas;
pub(crate) mod teles;

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::time::Duration;

use rune::{TextEdit, Tx};
use serde::{Deserialize, Serialize};
use undaload_casa::pagina::{Donde, Enlace, Espera, Foto as FotoPagina, Movil, Pagina};
use undaload_casa::teles::Teles;
use undaload_casa::vecindad::{
    Aparato, Como, Conocido, Estado, Foto, Llegado, Marcha, Pareja, Paso, Sentido, Traslado,
    Vecindad,
};
use undaload_casa::{Fallo, Huella};
use undaload_engines::fallos::HaFallado as _;
use undaload_engines::store::carpetas::DE_CASA;

pub use undaload_casa::vecindad::Respuesta;

use crate::avisos_del_mac::{self, AvisoDelMac, Destino};
use crate::errores::Sujeto;
use crate::formato;
use crate::mios;
use crate::runtime::Evento;
use crate::state::{Dialogo, Pantalla, State, Tono};

/// Lo que se recuerda entre una vez y otra. Las claves no: están en el Llavero.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Recuerdo {
    /// Se ve a los aparatos de casa y ellos a este Mac. Apagado de fábrica.
    pub aparatos: bool,
    /// Se puede entrar desde un móvil. Apagado de fábrica.
    pub movil: bool,
    /// También desde fuera de casa, por Tor. Apagado de fábrica.
    pub desde_fuera: bool,
    /// La API compatible con qBittorrent solo escucha en este Mac.
    pub api_qb_local: bool,
    /// También se puede llamar a la API desde la red de casa.
    pub api_qb_casa: bool,
    /// Las teles pueden entrar a la Biblioteca. Apagado de fábrica.
    pub teles: bool,
    /// Las redes en las que se encendió, por lo que las distingue: en otra no se enciende.
    pub teles_en: Vec<String>,
    /// Por el que entran los móviles y los programas, que lo tienen apuntado. Nada si aún no se ha encendido.
    pub puerto: Option<u16>,
    /// Cómo llaman los demás a este Mac; vacío, por lo que es.
    pub nombre: String,
    pub conocidos: Vec<Conocido>,
    pub moviles: Vec<Movil>,
    /// Las redes en las que ya ha entrado alguien, por lo que las distingue: no dice cuáles son.
    pub redes: Vec<String>,
}

/// Redes que se recuerdan.
const REDES: usize = 40;

/// Cómo llega algo a quien no está en casa: un archivo, una vez; una carpeta, a cada invitado.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lejos {
    Archivo,
    Carpeta,
}

/// Los cuadros de casa.
#[derive(Clone, Debug)]
pub enum Cuadro {
    /// A quién se manda.
    Enviar {
        rutas: Vec<PathBuf>,
        titulo: String,
        bytes: Option<u64>,
        /// De qué botón sale la hoja de macOS para enviarlo con otra app.
        ancla: Option<String>,
        /// Es una sola cosa: también se puede mandar lejos.
        lejos: Option<Lejos>,
    },
    /// El que se ha elegido pide una clave.
    Clave {
        a: Aparato,
        rutas: Vec<PathBuf>,
        clave: TextEdit,
        mal: bool,
    },
    /// Alguien pide permiso para mandar algo.
    Piden(u64),
    /// En un Mac sale un número y en el otro se escribe.
    Numero(Emparejar),
    /// El código para que entre un móvil.
    Movil(Enlace),
    /// Un móvil lo ha traído y espera un sí.
    Aceptar(Espera),
    /// El código para quien no tiene nada instalado. `lleva` dice lo que se le da; nada, si viene a dejar algo.
    Invitado {
        enlace: Enlace,
        lleva: Option<String>,
    },
    /// Un enlace para quien no tiene Undaload, esté donde esté.
    PorEnlace {
        rutas: Vec<PathBuf>,
        titulo: String,
        bytes: Option<u64>,
        fase: crate::por_enlace::Fase,
    },
    /// Llamar a uno que no sale en la lista.
    Direccion {
        texto: TextEdit,
        fallo: Option<String>,
        llamando: bool,
    },
    /// Cómo lo llaman los demás.
    Nombre(TextEdit),
}

impl Cuadro {
    pub(crate) fn con_algo_escrito(&self) -> bool {
        match self {
            Self::Clave { clave: texto, .. } | Self::Direccion { texto, .. } => {
                !texto.text.trim().is_empty()
            }
            Self::Numero(e) => e.fin.is_none() && !e.texto.text.is_empty(),
            _ => false,
        }
    }

    /// Dónde cae el teclado al abrirlo.
    pub(crate) fn foco(&self) -> &'static str {
        match self {
            Self::Enviar { .. }
            | Self::Movil(_)
            | Self::Invitado { .. }
            | Self::PorEnlace { .. } => "cancelar",
            Self::Clave { .. } => "clave-de-casa",
            // Quien esté escribiendo cuando salta no puede decir que sí sin querer.
            Self::Piden(_) | Self::Aceptar(_) => "casa-no",
            Self::Numero(e) if e.escribe && e.fin.is_none() => NUMERO,
            Self::Numero(_) => "cancelar",
            Self::Direccion { .. } => "direccion-de-casa",
            Self::Nombre(_) => "nombre-en-casa",
        }
    }
}

/// Donde se escribe el número del otro.
pub(crate) const NUMERO: &str = "numero-de-casa";
/// Las cifras que tiene.
const CIFRAS: usize = 6;

/// Lo que se ve al emparejarse con otro Mac.
#[derive(Clone, Debug)]
pub struct Emparejar {
    pub con: Aparato,
    /// Aquí se escribe; si no, aquí se enseña.
    pub escribe: bool,
    pub texto: TextEdit,
    /// El último que no era. Repetirlo no gasta otro intento.
    pub malo: String,
    /// Cómo ha acabado, si ya ha acabado.
    pub fin: Option<Como>,
}

impl Emparejar {
    fn nuevo(p: &Pareja) -> Self {
        Self {
            con: p.con.clone(),
            escribe: matches!(p.paso, Paso::Escribe { .. } | Paso::Comprueba | Paso::Falta),
            texto: TextEdit::new(""),
            malo: String::new(),
            fin: None,
        }
    }

    /// Cómo se llama al otro en el lado que escribe. El nombre lo pone él: uno que lleve un número podría hacer que se
    /// escribiera ese.
    pub(crate) fn el_otro(&self) -> String {
        let mut seguidas = 0;
        for c in self.con.nombre.chars() {
            if c.is_numeric() {
                seguidas += 1;
            } else if c.is_alphabetic() {
                seguidas = 0;
            }
            if seguidas >= CIFRAS {
                return t!("el otro Mac").to_owned();
            }
        }
        self.con.nombre.clone()
    }
}

/// Las cifras de lo que se ha escrito o pegado. Sobran los espacios, los guiones y las palabras de alrededor; las de
/// ancho entero son las que salen al escribir en chino.
pub(crate) fn cifras_de(texto: &str) -> String {
    let cifra = |c: char| match c {
        '０'..='９' => char::from_digit(u32::from(c) - u32::from('０'), 10),
        c => c.is_ascii_digit().then_some(c),
    };
    texto.chars().filter_map(cifra).collect()
}

/// De tres en tres, como se ve en el otro Mac.
fn agrupadas(cifras: &str) -> String {
    match cifras.split_at_checked(3) {
        Some((antes, despues)) if !despues.is_empty() => format!("{antes} {despues}"),
        _ => cifras.to_owned(),
    }
}

/// Al cambiar lo escrito. Con las seis cifras se manda solo.
pub(crate) fn al_escribir_numero(s: &mut State) {
    let espera = matches!(
        s.casa.gente.pareja.as_ref().map(|p| &p.paso),
        Some(Paso::Escribe { .. })
    );
    let Some(Dialogo::Casa(Cuadro::Numero(e))) = &mut s.dialogo else {
        return;
    };
    let cifras = cifras_de(&e.texto.text);
    e.texto.amend_text(agrupadas(&cifras));
    // Pegar de más no gasta un intento: no se sabe cuáles son las buenas.
    if cifras.len() != CIFRAS || cifras == e.malo || !espera {
        return;
    }
    if let Some(vecindad) = &s.casa.vecindad
        && vecindad.escribir_numero(&cifras)
    {
        e.malo = cifras;
    }
}

/// Lo que recuerda la app de la casa.
#[derive(Default)]
pub struct Casa {
    pub recuerdo: Recuerdo,
    /// Los aparatos y lo que va y viene.
    pub gente: Foto,
    /// Las carpetas que tiene iguales en otros Mac suyos.
    pub iguales: undaload_casa::iguales::Iguales,
    /// Los enlaces que ha dado para quien no tiene Undaload.
    pub enlaces: crate::por_enlace::Enlaces,
    /// La página y los móviles.
    pub web: FotoPagina,
    /// Credenciales que la app guarda en el Llavero y enseña en Ajustes.
    pub(crate) api_usuario: String,
    pub(crate) api_clave: String,
    /// La nueva clave aún se está guardando en el Llavero.
    pub(crate) api_cambiando_clave: bool,
    /// Se está leyendo la clave en Ajustes, y no solo sus puntos.
    pub(crate) api_clave_a_la_vista: bool,
    /// Se está encendiendo: el Llavero o el permiso de macOS pueden tardar.
    pub encendiendo: bool,
    /// Lo último que se iba a mandar, por si pide una clave.
    ultimo: Option<(u64, Huella, Vec<PathBuf>)>,
    pub(crate) vecindad: Option<Vecindad>,
    pub(crate) pagina: Option<Pagina>,
    pub(crate) movil: movil::Movil,
    pub(crate) fuera: fuera::Fuera,
    /// El servidor de las teles, y cómo está.
    pub(crate) para_teles: Option<Teles>,
    pub teles: undaload_casa::teles::Foto,
    /// Se acaba de encender: vale también para la red de ahora.
    pub(crate) teles_aqui: bool,
    /// La página se ha encendido solo para un invitado: al acabar, se apaga.
    pub(crate) solo_invitado: bool,
    /// Lo que lleva el enlace para navegadores que está vivo; nada si es para recibir.
    pub lleva: Option<String>,
    /// La red por la que ha elegido enseñarlo la persona, si hay varias.
    por_donde: Option<Ipv4Addr>,
    /// En su cuadro se ve cómo comparar la huella.
    pub huella_a_la_vista: bool,
    /// En el cuadro de emparejar se ve lo de un lector de libros, y no lo del móvil.
    pub para_un_lector: bool,
    /// Lo que se quería hacer cuando esté encendida.
    luego: Option<Luego>,
    delante: Option<Delante>,
}

impl std::fmt::Debug for Casa {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Casa")
            .field("recuerdo", &self.recuerdo)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Luego {
    CodigoMovil,
    Invitar(Vec<PathBuf>),
}

/// Lo que cuenta la casa.
pub enum Suceso {
    /// Ya se puede usar.
    Montada(Box<montaje::Montada>),
    /// No se ha podido encender.
    NoEnciende(String),
    Gente(Box<Foto>),
    Web(Box<FotoPagina>),
    /// Cómo está lo de las teles.
    Teles(undaload_casa::teles::Foto),
    /// Ha cambiado de quién se fía.
    Conocidos(Vec<Conocido>),
    Moviles(Vec<Movil>),
    /// Cómo va lo de entrar desde fuera de casa.
    DesdeFuera(fuera::ComoVa),
    /// Ha llegado algo y ya está apuntado: se analiza solo.
    Llegado(Llegado),
    /// Cómo ha acabado una llamada a una dirección escrita.
    Llamado(Result<(), String>),
    /// Cómo ha acabado de emparejarse con otro.
    Emparejado(Aparato, Result<(), Fallo>),
    /// Lo que pide un móvil.
    DelMovil(movil::Pregunta),
    /// El resultado de guardar una clave nueva de la API.
    ApiClaveCambiada(Result<String, String>),
    /// Cómo van las carpetas iguales.
    Iguales(Box<undaload_casa::iguales::Iguales>),
    /// La que se ha elegido no puede ser.
    NoPuedeSerIgual(undaload_casa::iguales::NoVale),
    /// Está el enlace que se ha pedido, o por qué no.
    EnlaceHecho(u64, Result<Box<crate::por_enlace::Dado>, String>),
    /// Cómo va uno de los que se han dado.
    EnlaceVa(u64, undaload_engines::por_enlace::Marcha),
    /// Otro Mac de la persona ha contado algo, o ya no es suyo.
    HanContado,
    /// Lo que se sabe de los otros Mac de la persona.
    DeLosMios(Box<undaload_engines::store::Contado>),
}

impl std::fmt::Debug for Suceso {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("casa::Suceso")
    }
}

impl Casa {
    /// Se ve a los aparatos.
    #[must_use]
    pub fn encendida(&self) -> bool {
        self.recuerdo.aparatos
    }

    /// Los que se pueden elegir ahora, primero los de confianza.
    pub fn presentes(&self) -> impl Iterator<Item = &Aparato> {
        self.gente.aparatos.iter().filter(|a| a.presente)
    }

    /// Lo que está pasando con uno ahora mismo.
    #[must_use]
    pub fn con(&self, quien: &Huella) -> Option<&Traslado> {
        self.gente
            .traslados
            .iter()
            .find(|t| t.con.huella == *quien && en_marcha(t))
    }
}

/// Aún no ha acabado.
#[must_use]
pub fn en_marcha(t: &Traslado) -> bool {
    matches!(t.marcha, Marcha::Esperando | Marcha::EnMarcha)
}

/// Lee lo de otra vez y enciende lo que estuviera encendido. Al abrir la app.
pub fn empezar(s: &mut State) {
    if let Some(ruta) = s.entorno.junto_a_ajustes(montaje::ARCHIVO) {
        s.casa.recuerdo = montaje::leer(&ruta);
    }
    if s.casa.recuerdo.aparatos
        || s.casa.recuerdo.movil
        || s.casa.recuerdo.api_qb_local
        || s.casa.recuerdo.api_qb_casa
        || s.casa.recuerdo.teles
    {
        montar(s);
    }
}

textos! { const AUN_NO: &str = t!("Lo de casa aún se está preparando: prueba en un momento"); }

/// Lo de casa, o el porqué de que aún no se pueda: al abrir la app tarda un momento en estar.
fn vecindad(s: &mut State) -> Option<Vecindad> {
    if s.casa.vecindad.is_none() {
        aun_no(s);
    }
    s.casa.vecindad.clone()
}

/// Dice que espere. Si la otra vez no pudo encenderse, lo intenta ahora: si no, esperaría para nada.
fn aun_no(s: &mut State) {
    montar(s);
    if s.casa.encendiendo {
        s.avisar(Tono::Mal(Sujeto::LaApp), *AUN_NO);
    }
}

fn pagina(s: &mut State) -> Option<Pagina> {
    if s.casa.pagina.is_none() {
        aun_no(s);
    }
    s.casa.pagina.clone()
}

fn montar(s: &mut State) {
    if s.casa.vecindad.is_some() {
        poner_al_dia(s);
        return;
    }
    if s.casa.encendiendo {
        return;
    }
    if !montaje::montar(s) {
        s.casa.luego = None;
        s.avisar(
            Tono::Mal(Sujeto::LaApp),
            t!("Ahora no se puede: tus datos de Undaload no están abiertos"),
        );
        return;
    }
    s.casa.encendiendo = true;
}

/// Enciende o apaga cada cosa según lo que diga la persona. También cuando cambia la red.
pub(crate) fn poner_al_dia(s: &mut State) {
    teles::poner_al_dia(s);
    let (Some(vecindad), Some(pagina)) = (s.casa.vecindad.clone(), s.casa.pagina.clone()) else {
        return;
    };
    let aparatos = s.casa.recuerdo.aparatos;
    let web = s.casa.recuerdo.movil || s.casa.solo_invitado;
    let api_local = s.casa.recuerdo.api_qb_local;
    let api_casa = s.casa.recuerdo.api_qb_casa;
    pagina.api_qbittorrent(api_local || api_casa, api_casa);
    // Un enlace para un invitado la enciende un rato: no es para los móviles.
    pagina.dejar_moviles(s.casa.recuerdo.movil);
    let _dentro = s.entorno.asa().enter();
    // Un recorrido no sale a la red de casa: los aparatos de mentira están en este Mac.
    #[cfg(test)]
    if crate::recorridos::dentro() {
        let redes = crate::recorridos::mac::redes_de_casa();
        if aparatos {
            vecindad.encender_en(redes.clone());
        } else {
            vecindad.apagar();
        }
        if web || api_casa || api_local {
            let mut direcciones = if web || api_casa { redes } else { Vec::new() };
            if api_local {
                direcciones.push(undaload_engines::tele::Red::propia());
            }
            pagina.encender_en_con_pagina(direcciones, web);
        } else {
            pagina.apagar();
        }
        return;
    }
    if aparatos {
        vecindad.encender();
    } else {
        vecindad.apagar();
    }
    if web || api_local || api_casa {
        pagina.encender_casa(web, api_local, api_casa);
    } else {
        pagina.apagar();
    }
}

fn guardar(s: &mut State, cambio: impl FnOnce(&mut Recuerdo)) {
    cambio(&mut s.casa.recuerdo);
    let Some(ruta) = s.entorno.junto_a_ajustes(montaje::ARCHIVO) else {
        return;
    };
    let recuerdo = s.casa.recuerdo.clone();
    let buzon = s.entorno.buzon();
    s.entorno.en_fila(move || {
        if montaje::escribir(&ruta, &recuerdo).ha_fallado("casa") {
            buzon.enviar(Evento::DeCasa(Suceso::NoEnciende(
                t!("No se han podido guardar los aparatos de casa: se olvidarán al cerrar")
                    .to_owned(),
            )));
        }
    });
}

/// Enciende o apaga los aparatos de casa.
pub fn encender(s: &mut State, si: bool) {
    if si {
        crate::estreno::en_casa(s);
    }
    guardar(s, |r| r.aparatos = si);
    montar(s);
}

/// Deja entrar desde el móvil, o ya no.
pub fn encender_movil(s: &mut State, si: bool) {
    if si {
        crate::estreno::en_casa(s);
    }
    guardar(s, |r| r.movil = si);
    s.casa.solo_invitado = false;
    if si {
        s.casa.luego = Some(Luego::CodigoMovil);
    }
    montar(s);
    fuera::al_dia(s);
    if s.casa.vecindad.is_some() {
        seguir_con_lo_pendiente(s);
    }
}

/// Deja entrar por la API qBittorrent desde este Mac.
pub fn encender_api_qb_local(s: &mut State, si: bool) {
    guardar(s, |r| {
        r.api_qb_local = si;
        if !si {
            r.api_qb_casa = false;
        }
    });
    montar(s);
}

/// Deja entrar también por la API qBittorrent desde la red de casa.
pub fn encender_api_qb_casa(s: &mut State, si: bool) {
    if si {
        crate::estreno::en_casa(s);
    }
    guardar(s, |r| {
        r.api_qb_casa = si;
        if si {
            r.api_qb_local = true;
        }
    });
    montar(s);
}

/// Guarda una clave aleatoria nueva y echa a los clientes conectados.
pub fn cambiar_clave_api_qb(s: &mut State) {
    if s.casa.api_cambiando_clave {
        return;
    }
    s.casa.api_cambiando_clave = true;
    let (llavero, buzon) = (s.entorno.llavero(), s.entorno.buzon());
    s.entorno.asa().spawn_blocking(move || {
        let resultado = montaje::cambiar_clave_qb(&llavero);
        buzon.enviar(Evento::DeCasa(Suceso::ApiClaveCambiada(resultado)));
    });
}

/// Enseña el código para emparejar otro móvil.
pub fn emparejar_movil(s: &mut State) {
    s.casa.para_un_lector = false;
    if pagina(s).is_some() {
        s.casa.luego = Some(Luego::CodigoMovil);
        seguir_con_lo_pendiente(s);
    }
}

/// Otra clave para el lector, sin salir de lo suyo.
pub fn otra_contrasena(s: &mut State) {
    emparejar_movil(s);
    s.casa.para_un_lector = true;
}

/// Contesta al móvil que espera.
pub fn aceptar_movil(s: &mut State, id: &str, si: bool) {
    if let Some(pagina) = pagina(s) {
        pagina.contestar(id, si);
    }
    // Ya está dicho: al cerrarse el cuadro no se vuelve a contestar.
    s.casa.web.esperando = None;
    s.dialogo = None;
}

/// Enseña un código a quien no tiene nada instalado: para llevarse algo o para dejarlo.
pub fn invitar(s: &mut State, rutas: Vec<PathBuf>) {
    if !s.casa.recuerdo.movil {
        s.casa.solo_invitado = true;
    }
    s.casa.luego = Some(Luego::Invitar(rutas));
    montar(s);
    seguir_con_lo_pendiente(s);
}

/// Hace lo que esperaba a que la página estuviera encendida.
fn seguir_con_lo_pendiente(s: &mut State) {
    if s.casa.web.direcciones.is_empty() {
        // Sin red de casa no va a encenderse. Se dice, y no se enseña un código cuando ya nadie lo espera.
        if let (Some(_), Some(fallo)) = (&s.casa.luego, &s.casa.web.fallo) {
            let dicho = tf!("Ahora no se puede: {fallo}");
            s.casa.luego = None;
            s.avisar(Tono::Mal(Sujeto::llamado(t!("En casa"))), dicho);
        }
        return;
    }
    let (Some(pagina), Some(luego)) = (s.casa.pagina.clone(), s.casa.luego.take()) else {
        return;
    };
    let _dentro = s.entorno.asa().enter();
    match luego {
        Luego::CodigoMovil => match pagina.emparejar() {
            Some(enlace) => {
                let enlace = s.casa.para_un_movil(&enlace);
                s.abrir(Dialogo::Casa(Cuadro::Movil(enlace)));
            }
            // Se acaba de apagar y aún no constaba: sale en cuanto vuelva a estar encendida.
            None => s.casa.luego = Some(Luego::CodigoMovil),
        },
        Luego::Invitar(rutas) => match pagina.invitar(rutas.clone()) {
            Some(enlace) => {
                s.casa.lleva = (!rutas.is_empty()).then(|| titulo_de(&rutas));
                abrir_invitacion(s, &enlace);
            }
            None => s.casa.luego = Some(Luego::Invitar(rutas)),
        },
    }
}

impl Casa {
    /// La red por la que se enseña un enlace: la que ha elegido la persona o, si no está, la primera.
    #[must_use]
    pub fn donde_se_ensena(&self) -> Option<&Donde> {
        let hay = &self.web.ofrecidas;
        let elegida = hay.iter().find(|d| Some(d.ip) == self.por_donde);
        elegida.or(hay.first())
    }

    /// El código de un móvil, por el nombre del Mac: así no se pierde al cambiar de dirección. Si no tiene o se ha elegido
    /// otra cosa, por la dirección.
    fn para_un_movil(&self, enlace: &Enlace) -> Enlace {
        match &self.web.por_nombre {
            // Ese no lleva a ninguna red de casa.
            _ if enlace.de_lejos() => enlace.clone(),
            Some(nombre) if self.por_donde.is_none() => enlace.por(nombre.clone()),
            _ => self.por_su_red(enlace),
        }
    }

    pub(crate) fn por_su_red(&self, enlace: &Enlace) -> Enlace {
        let donde = self.donde_se_ensena();
        donde.map_or_else(|| enlace.clone(), |d| enlace.en(d))
    }

    /// ¿Aún no ha entrado nadie por esta red? Si no se puede reconocer, tampoco consta.
    fn en_una_red_nueva(&self) -> bool {
        let suya = self.donde_se_ensena().and_then(|d| d.red.as_ref());
        suya.is_none_or(|r| !self.recuerdo.redes.contains(r))
    }
}

fn abrir_invitacion(s: &mut State, enlace: &Enlace) {
    let (enlace, lleva) = (s.casa.por_su_red(enlace), s.casa.lleva.clone());
    s.casa.huella_a_la_vista = s.casa.en_una_red_nueva();
    s.abrir(Dialogo::Casa(Cuadro::Invitado { enlace, lleva }));
}

/// Enseña el enlace por otra de las redes. Se escucha en todas: el de antes sigue valiendo.
pub fn elegir_red(s: &mut State, ip: Ipv4Addr) {
    s.casa.por_donde = Some(ip);
    s.casa.huella_a_la_vista = s.casa.en_una_red_nueva();
    poner_por_su_red(s);
}

/// Enseña el código por el nombre del Mac.
pub fn elegir_nombre(s: &mut State) {
    s.casa.por_donde = None;
    poner_por_su_red(s);
}

/// ¿Se ha elegido enseñarlo por una de las direcciones?
pub fn por_direccion(s: &State) -> bool {
    let hay = &s.casa.web.ofrecidas;
    hay.iter().any(|d| Some(d.ip) == s.casa.por_donde)
}

/// El enlace que se ve lleva a donde se está escuchando ahora: la red puede cambiar con el cuadro delante.
fn poner_por_su_red(s: &mut State) {
    match &mut s.dialogo {
        Some(Dialogo::Casa(Cuadro::Movil(e))) => *e = s.casa.para_un_movil(e),
        Some(Dialogo::Casa(Cuadro::Invitado { enlace, .. })) => {
            *enlace = s.casa.por_su_red(enlace);
        }
        _ => {}
    }
}

/// Lo que se estaba preguntando o enseñando, para saber cuándo se cierra: un cuadro se quita de muchas maneras.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Delante {
    Codigo,
    Aceptar,
    Piden(u64),
    Numero,
}

fn delante(s: &State) -> Option<Delante> {
    match &s.dialogo {
        Some(Dialogo::Casa(Cuadro::Movil(_))) => Some(Delante::Codigo),
        Some(Dialogo::Casa(Cuadro::Aceptar(_))) => Some(Delante::Aceptar),
        Some(Dialogo::Casa(Cuadro::Piden(id))) => Some(Delante::Piden(*id)),
        // Acabado ya no espera nada: al cerrarlo no hay que dejar ninguna, y menos la que venga después.
        Some(Dialogo::Casa(Cuadro::Numero(e))) if e.fin.is_none() => Some(Delante::Numero),
        _ => None,
    }
}

/// Lo que se cierra sin contestar es que no, y un código que no se ve no vale. Si lo ha tapado otro cuadro, la
/// pregunta espera en su sección.
fn mirar_lo_cerrado(s: &mut State) {
    let ahora = delante(s);
    let antes = std::mem::replace(&mut s.casa.delante, ahora);
    if antes == ahora {
        return;
    }
    match antes {
        Some(Delante::Codigo) if s.casa.web.codigo.is_some() => {
            if let Some(pagina) = &s.casa.pagina {
                pagina.retirar_codigo();
            }
        }
        Some(Delante::Aceptar) => {
            if let Some(e) = s.casa.web.esperando.take()
                && let Some(pagina) = &s.casa.pagina
            {
                pagina.contestar(&e.id, false);
            }
        }
        Some(Delante::Piden(id)) if s.dialogo.is_none() => responder(s, id, Respuesta::No),
        // Cerrarlo es dejarlo para otro momento. Si ya ha acabado, no queda nada que dejar.
        Some(Delante::Numero) if s.casa.gente.pareja.is_some() => {
            if let Some(vecindad) = &s.casa.vecindad {
                vecindad.dejar_pareja();
            }
        }
        _ => {}
    }
}

pub(crate) fn titulo_de(rutas: &[PathBuf]) -> String {
    match rutas {
        [una] => {
            let nombre = una.file_name().unwrap_or_default().to_string_lossy();
            formato::titulo(&nombre)
        }
        varias => tf!("{} cosas", varias.len()),
    }
}

/// Pregunta a qué aparato se manda.
pub fn proponer_enviar(
    s: &mut State,
    rutas: Vec<PathBuf>,
    bytes: Option<u64>,
    ancla: Option<String>,
) {
    let titulo = titulo_de(&rutas);
    let lejos = match rutas.as_slice() {
        [una] if una.is_file() => Some(Lejos::Archivo),
        [una] if una.is_dir() => Some(Lejos::Carpeta),
        _ => None,
    };
    s.abrir(Dialogo::Casa(Cuadro::Enviar {
        rutas,
        titulo,
        bytes,
        ancla,
        lejos,
    }));
}

/// Elige qué mandar a uno.
pub fn elegir_para(tx: &mut Tx, a: Huella) {
    let opciones = rune::FileDialogOptions {
        allow_directories: true,
        confirm_label: Some(t!("Mandar").to_owned()),
        ..rune::FileDialogOptions::default()
    };
    tx.open_files(opciones, move |s: &mut State, elegido, _| match elegido {
        Ok(Some(rutas)) => enviar(s, a, rutas, None),
        Ok(None) => {}
        Err(e) => {
            undaload_sistema::diario::anotar("casa", e);
            s.avisar(
                Tono::Mal(Sujeto::LaApp),
                t!("No se pudo abrir el selector de archivos"),
            );
        }
    });
}

/// Lo manda. El cuadro se quita y se ve cómo va en su aparato.
pub fn enviar(s: &mut State, a: Huella, rutas: Vec<PathBuf>, clave: Option<String>) {
    let Some(vecindad) = vecindad(s) else {
        return;
    };
    if matches!(s.dialogo, Some(Dialogo::Casa(_))) {
        s.dialogo = None;
    }
    if crate::directo::se_queda_aqui(s) {
        let suyo = s.casa.gente.aparatos.iter().find(|x| x.huella == a);
        let nombre = suyo.map(|a| a.nombre.clone()).unwrap_or_default();
        s.avisar(
            Tono::Bien,
            tf!("Va para {nombre}: en Compartir se ve cómo va"),
        );
    } else {
        s.ir_a(Pantalla::Compartir);
    }
    let _dentro = s.entorno.asa().enter();
    let id = vecindad.enviar(a, rutas.clone(), clave);
    s.casa.ultimo = Some((id, a, rutas));
}

/// Lo manda con la clave que se acaba de escribir.
pub fn enviar_con_clave(s: &mut State) {
    if let Some(Dialogo::Casa(Cuadro::Clave {
        a, rutas, clave, ..
    })) = &s.dialogo
    {
        let escrita = clave.text.trim().to_owned();
        if !escrita.is_empty() {
            let (a, rutas) = (a.huella, rutas.clone());
            enviar(s, a, rutas, Some(escrita));
        }
    }
}

/// Contesta a quien pide permiso.
pub fn responder(s: &mut State, id: u64, que: Respuesta) {
    if !matches!(que, Respuesta::No) {
        s.entorno.motores().estrenar_carpeta();
    }
    let texto = s
        .casa
        .gente
        .peticiones
        .iter()
        .find(|p| p.id == id)
        .and_then(|p| p.texto.clone());
    if let Some(vecindad) = &s.casa.vecindad {
        vecindad.responder(id, que);
    }
    if matches!(s.dialogo, Some(Dialogo::Casa(Cuadro::Piden(cual))) if cual == id) {
        s.dialogo = None;
    }
    // Un enlace que se acepta es para bajarlo.
    if que != Respuesta::No
        && let Some(texto) = texto
        && crate::enlace::Enlace::de_fuera(&texto).is_some()
    {
        crate::runtime::abrir_enlace(s, texto.trim());
    }
}

/// Empieza a emparejarse con otro Undaload.
pub fn emparejar(s: &mut State, con: &Aparato) {
    let Some(vecindad) = vecindad(s) else {
        return;
    };
    let con = con.clone();
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        let fin = vecindad.emparejar(&con.huella).await;
        buzon.enviar(Evento::DeCasa(Suceso::Emparejado(con, fin)));
    });
}

/// En el otro ya han escrito el número, y la persona de aquí lo confirma.
pub fn confirmar_pareja(s: &mut State) {
    if let Some(vecindad) = vecindad(s) {
        vecindad.confirmar_pareja();
    }
}

/// El número de antes ya no vale: se empieza con otro.
pub fn otro_numero(s: &mut State) {
    let Some(Dialogo::Casa(Cuadro::Numero(e))) = &s.dialogo else {
        return;
    };
    let con = e.con.clone();
    s.dialogo = None;
    emparejar(s, &con);
}

/// Lo enseña en el cuadro, si es el que está delante. Dice si lo ha hecho.
fn acaba_el_cuadro(s: &mut State, escribe: bool, con: &Huella, como: Como) -> bool {
    match &mut s.dialogo {
        Some(Dialogo::Casa(Cuadro::Numero(e)))
            if e.escribe == escribe && e.con.huella == *con && e.fin.is_none() =>
        {
            if como == Como::Dejada {
                s.dialogo = None;
                return false;
            }
            e.fin = Some(como);
            // Lo que tenía el teclado se ha ido con el campo.
            s.foco = Some("cancelar");
            true
        }
        _ => false,
    }
}

/// Deja de fiarse de uno.
pub fn olvidar(s: &mut State, quien: &Huella) {
    let Some(vecindad) = vecindad(s) else {
        return;
    };
    let _dentro = s.entorno.asa().enter();
    vecindad.olvidar(quien);
}

/// Uno de confianza con el que se compararon los números: solo ese puede ser de la persona.
fn conocido<'a>(s: &'a State, quien: &Huella) -> Option<&'a Conocido> {
    let quien = quien.to_string();
    let mut todos = s.casa.recuerdo.conocidos.iter();
    todos.find(|c| c.comprobado && c.undaload && c.huella == quien)
}

/// Nada si no puede ser de la persona; si puede, si ha dicho que lo es.
#[must_use]
pub fn es_mio(s: &State, quien: &Huella) -> Option<bool> {
    conocido(s, quien).map(|c| c.mio)
}

/// Ese Mac también es de la persona, o ya no.
pub fn decir_que_es_mio(s: &mut State, quien: &Huella, si: bool) {
    let (Some(vecindad), Some(c)) = (s.casa.vecindad.clone(), conocido(s, quien)) else {
        return;
    };
    let nombre = c.nombre.clone();
    if !vecindad.es_mio(quien, si) {
        return;
    }
    // Lo que manda guardar el otro lado llega después, y lo que sigue ya cuenta con ello.
    let suyo = quien.to_string();
    let todos = s.casa.recuerdo.conocidos.iter_mut();
    todos.filter(|c| c.huella == suyo).for_each(|c| c.mio = si);
    if si {
        mios::contar_todo(s);
        s.avisar(
            Tono::Bien,
            tf!("Lo que dejes a medias en uno seguirá en el otro. Dilo también en {nombre}"),
        );
    } else {
        s.avisar(
            Tono::Bien,
            tf!("Olvidado lo que contó {nombre}. Lo de este Mac se queda"),
        );
    }
}

/// Vuelve a enseñar el enlace para navegadores que sigue valiendo.
pub fn ensenar_invitacion(s: &mut State) {
    if let Some(enlace) = s.casa.web.invitacion.clone() {
        abrir_invitacion(s, &enlace);
    }
}

/// Retira el enlace para navegadores. Quien estuviera bajando algo con él se queda a medias.
pub fn retirar_invitacion(s: &mut State) {
    s.casa.web.invitacion = None;
    if let Some(pagina) = &s.casa.pagina {
        pagina.dejar_de_ensenar();
    }
}

/// Corta a quien siga bajando algo con un enlace que ya ha caducado.
pub fn cortar_rezagados(s: &mut State) {
    s.casa.web.rezagados = 0;
    if let Some(pagina) = &s.casa.pagina {
        pagina.cortar_rezagados();
    }
}

/// Quita un móvil emparejado.
pub fn quitar_movil(s: &mut State, id: &str) {
    if let Some(pagina) = pagina(s) {
        pagina.quitar(id);
    }
}

/// Para algo que va o viene.
pub fn parar(s: &mut State, traslado: u64) {
    let Some(vecindad) = vecindad(s) else {
        return;
    };
    let _dentro = s.entorno.asa().enter();
    vecindad.parar(traslado);
}

/// Lo quita de la vista.
pub fn quitar(s: &mut State, traslado: u64) {
    s.casa.gente.traslados.retain(|t| t.id != traslado);
    if let Some(vecindad) = &s.casa.vecindad {
        vecindad.quitar(traslado);
    }
}

/// Vuelve a mandar lo último que no llegó.
pub fn repetir(s: &mut State, traslado: u64) {
    let Some((_, a, rutas)) = s.casa.ultimo.clone().filter(|(id, ..)| *id == traslado) else {
        return;
    };
    quitar(s, traslado);
    enviar(s, a, rutas, None);
}

/// ¿Se puede repetir con lo que se recuerda?
pub fn se_repite(s: &State, traslado: u64) -> bool {
    s.casa
        .ultimo
        .as_ref()
        .is_some_and(|(id, ..)| *id == traslado)
}

/// Llama a la dirección escrita en su cuadro.
pub fn llamar(s: &mut State) {
    let Some(vecindad) = vecindad(s) else {
        return;
    };
    let Some(Dialogo::Casa(Cuadro::Direccion {
        texto,
        fallo,
        llamando,
    })) = &mut s.dialogo
    else {
        return;
    };
    let direccion = texto.text.trim().to_owned();
    if direccion.is_empty() || *llamando {
        return;
    }
    (*fallo, *llamando) = (None, true);
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        let fin = vecindad.llamar(&direccion).await;
        let fin = fin.map(drop).map_err(|e| e.to_string());
        buzon.enviar(Evento::DeCasa(Suceso::Llamado(fin)));
    });
}

/// Cambia cómo lo llaman los demás.
pub fn llamarse(s: &mut State) {
    let Some(Dialogo::Casa(Cuadro::Nombre(texto))) = &s.dialogo else {
        return;
    };
    let nombre = undaload_casa::limpio(&texto.text, 40);
    s.dialogo = None;
    guardar(s, |r| r.nombre.clone_from(&nombre));
    let _dentro = s.entorno.asa().enter();
    if let Some(vecindad) = &s.casa.vecindad {
        let nombre = if nombre.is_empty() {
            montaje::que_mac_es()
        } else {
            nombre
        };
        vecindad.llamarse(&nombre);
        if let Some(teles) = &s.casa.para_teles {
            teles.llamarse(&nombre);
        }
    }
}

/// Se queda con el puerto en el que escucha. Si no es el de siempre lo dice: quien entraba por el de antes ya no llega.
fn recordar_puerto(s: &mut State) {
    let Some((_, puerto)) = s.casa.web.direcciones.first().copied() else {
        return;
    };
    let Some(antes) = s.casa.recuerdo.puerto.replace(puerto) else {
        return guardar(s, |_| {});
    };
    if antes == puerto {
        return;
    }
    guardar(s, |_| {});
    let r = &s.casa.recuerdo;
    let detalle = match (r.api_qb_local || r.api_qb_casa, r.movil) {
        (true, false) => t!("Cámbialo en Sonarr o en el programa que tengas conectado"),
        (true, true) => {
            t!("Cámbialo en los programas conectados, y en el móvil abre el código otra vez")
        }
        (false, _) => t!("En el móvil, abre el código otra vez"),
    };
    s.poner_aviso(crate::errores::Aviso {
        texto: tf!("El puerto {antes} lo usa otro programa: ahora es el {puerto}"),
        detalle: detalle.to_owned(),
        // Hay algo que hacer: si no se lee ahora, se queda en la lista.
        tono: Tono::Mal(Sujeto::LaApp),
        hasta: None,
        lleva: None,
    });
}

/// Los móviles que se han emparejado en casa: en ellos se ha comparado la huella.
fn en_casa(web: &FotoPagina) -> usize {
    web.moviles.iter().filter(|m| !m.lejos).count()
}

/// Lo que ha contado la casa.
pub(crate) fn recibir(s: &mut State, suceso: Suceso) {
    match suceso {
        Suceso::Montada(m) => {
            s.casa.encendiendo = false;
            s.casa.api_usuario = m.api_usuario;
            s.casa.api_clave = m.api_clave;
            s.casa.vecindad = Some(m.vecindad);
            s.casa.pagina = Some(m.pagina);
            s.casa.movil.vista = Some(m.vista);
            s.casa.para_teles = Some(m.teles);
            poner_al_dia(s);
            fuera::al_dia(s);
            mios::leer(s);
        }
        Suceso::Iguales(foto) => s.casa.iguales = *foto,
        Suceso::NoPuedeSerIgual(no) => crate::iguales::no_puede_ser(s, no),
        Suceso::EnlaceHecho(id, que) => crate::por_enlace::hecho(s, id, que),
        Suceso::EnlaceVa(id, marcha) => crate::por_enlace::va(s, id, marcha),
        Suceso::HanContado => mios::leer(s),
        Suceso::DeLosMios(contado) => mios::recibir(s, *contado),
        Suceso::NoEnciende(motivo) => {
            s.casa.encendiendo = false;
            s.casa.luego = None;
            s.avisar(Tono::Mal(Sujeto::llamado(t!("En casa"))), motivo);
        }
        Suceso::ApiClaveCambiada(resultado) => {
            s.casa.api_cambiando_clave = false;
            match resultado {
                Ok(clave) => {
                    if let Some(pagina) = &s.casa.pagina {
                        pagina.api_qbittorrent_cambiar_clave(clave.clone());
                    }
                    s.casa.api_clave = clave;
                    s.avisar(
                        Tono::Bien,
                        t!("Clave cambiada. Los programas tienen que volver a entrar, y lo que pidieron con la de antes \
                         ya no lo verán."),
                    );
                }
                Err(motivo) => s.avisar(
                    Tono::Mal(Sujeto::llamado(t!("En casa"))),
                    formato::mayuscula(&motivo),
                ),
            }
        }
        Suceso::Gente(foto) => {
            recibir_gente(s, *foto);
            crate::runtime::desvelar_si_toca(s);
        }
        Suceso::Web(foto) => {
            let antes = std::mem::replace(&mut s.casa.web, *foto);
            seguir_con_lo_pendiente(s);
            // Lo que se acaba de pedir no consta en la foto que ha llegado: se decide con la de ahora.
            if let Some(pagina) = &s.casa.pagina {
                s.casa.web = pagina.mirar().borrow().clone();
            }
            crate::runtime::desvelar_si_toca(s);
            poner_por_su_red(s);
            recordar_puerto(s);
            // Quien ha emparejado un móvil también la ha comparado ahí.
            let entra = s.casa.web.invitados > antes.invitados
                || !antes.direcciones.is_empty() && en_casa(&s.casa.web) > en_casa(&antes);
            if entra
                && let Some(red) = s.casa.donde_se_ensena().and_then(|d| d.red.clone())
                && !s.casa.recuerdo.redes.contains(&red)
            {
                guardar(s, |r| {
                    r.redes.insert(0, red);
                    r.redes.truncate(REDES);
                });
            }
            // Se encendió solo para un invitado y su enlace ya no vale.
            // Mientras alguien termine lo que se estaba llevando, hace falta encendida.
            let web = &s.casa.web;
            let sobra = web.invitacion.is_none() && web.rezagados == 0 && s.casa.luego.is_none();
            if s.casa.solo_invitado && sobra && !s.casa.web.direcciones.is_empty() {
                s.casa.solo_invitado = false;
                poner_al_dia(s);
            }
            // Alguien ha traído el código: antes de que vea nada hay que decir que sí.
            if let Some(e) = s.casa.web.esperando.clone()
                && antes.esperando.as_ref() != Some(&e)
                && matches!(
                    s.dialogo,
                    None | Some(Dialogo::Casa(Cuadro::Movil(_) | Cuadro::Aceptar(_)))
                )
            {
                s.dialogo = Some(Dialogo::Casa(Cuadro::Aceptar(e)));
                return;
            }
            let esperaba = matches!(&s.dialogo, Some(Dialogo::Casa(Cuadro::Aceptar(_))));
            if esperaba && s.casa.web.esperando.is_none() {
                s.dialogo = None;
            }
            let mut nuevo = s.casa.web.moviles.iter();
            let nuevo = nuevo.rfind(|m| antes.moviles.iter().all(|a| a.id != m.id));
            if let Some(dicho) = nuevo
                .filter(|m| s.casa.web.dentro.contains(&m.id))
                .map(|m| tf!("{} ya puede manejar Undaload", m.nombre))
            {
                s.avisar(Tono::Bien, dicho);
            }
            // El código ha caducado: ya no hay nada que enseñar.
            // Uno recién pedido aún no consta en la foto: solo cuenta el que estaba y ha dejado de estar.
            let sobra = matches!(&s.dialogo, Some(Dialogo::Casa(Cuadro::Movil(e)))
                if antes.codigo.as_ref().is_some_and(|a| a.es_el_mismo(e))
                    && !s.casa.web.codigo.as_ref().is_some_and(|a| a.es_el_mismo(e)));
            if sobra {
                s.dialogo = None;
            }
        }
        Suceso::Teles(foto) => teles::recibir(s, foto),
        Suceso::Conocidos(c) => guardar(s, |r| r.conocidos = c),
        Suceso::Moviles(m) => guardar(s, |r| r.moviles = m),
        Suceso::DesdeFuera(como) => fuera::recibir(s, como),
        Suceso::Llegado(l) => {
            if let Some(obrero) = &s.biblioteca.obrero {
                obrero.descargas();
            }
            let titulo = formato::titulo(&l.nombre);
            let dicho = tf!("Ha llegado de {}: se está analizando", l.de);
            let id = format!("{DE_CASA}{}", l.sesion);
            let aviso = avisos_del_mac::de_descarga(s, &id, &dicho, &titulo);
            crate::sistema::avisar(s.permiso_avisos, &aviso);
            s.avisar_de(Tono::Bien, dicho, &titulo);
        }
        Suceso::Llamado(fin) => {
            if let Some(Dialogo::Casa(Cuadro::Direccion {
                fallo, llamando, ..
            })) = &mut s.dialogo
            {
                *llamando = false;
                match fin {
                    Ok(()) => s.dialogo = None,
                    Err(motivo) => *fallo = Some(formato::mayuscula(&motivo)),
                }
            }
        }
        Suceso::Emparejado(con, fin) => {
            let como = match &fin {
                Ok(()) => Como::Hecha,
                Err(Fallo::Agotado) => Como::Agotada,
                Err(Fallo::Caducado) => Como::Caducada,
                Err(_) => Como::Dejada,
            };
            if acaba_el_cuadro(s, false, &con.huella, como) {
                return;
            }
            let nombre = &con.nombre;
            match fin {
                Ok(()) => s.avisar(Tono::Bien, ya_es_de_confianza(nombre)),
                Err(Fallo::Parado) => {}
                Err(motivo) => s.avisar(
                    Tono::Mal(Sujeto::llamado(nombre)),
                    format!("{nombre}: {motivo}"),
                ),
            }
        }
        Suceso::DelMovil(p) => movil::atender(s, p),
    }
}

fn ya_es_de_confianza(nombre: &str) -> String {
    tf!("{nombre} es de confianza: lo que mande entra sin preguntar")
}

/// Ha pasado algo con el número: el teclado va a donde toca seguir.
fn cambia_la_pareja(s: &mut State) {
    let paso = s.casa.gente.pareja.as_ref().map(|p| p.paso.clone());
    let Some(Dialogo::Casa(Cuadro::Numero(e))) = &mut s.dialogo else {
        return;
    };
    match paso {
        // No era: se escribe otra vez desde el principio.
        Some(Paso::Escribe { .. }) => {
            e.texto.replace_text("");
            s.foco = Some(NUMERO);
        }
        Some(Paso::Confirma) => s.foco = Some("confirmar-pareja"),
        _ => {}
    }
}

fn recibir_gente(s: &mut State, foto: Foto) {
    let antes = std::mem::replace(&mut s.casa.gente, foto);
    // Pide una clave: se escribe y se sigue, sin volver a elegir nada.
    let pide = s.casa.ultimo.clone().and_then(|(id, _, rutas)| {
        let t = s.casa.gente.traslados.iter().find(|t| t.id == id)?;
        let Marcha::Fallo(Fallo::PideClave(mal)) = t.marcha else {
            return None;
        };
        Some((id, t.con.clone(), rutas, mal))
    });
    if let Some((id, a, rutas, mal)) = pide {
        s.casa.ultimo = None;
        quitar(s, id);
        s.abrir(Dialogo::Casa(Cuadro::Clave {
            a,
            rutas,
            clave: TextEdit::new(""),
            mal,
        }));
    }
    // Quien enseñaba el número lo sabe por su lado; quien lo escribía, por aquí.
    if let Some(a) = s.casa.gente.acabada.clone()
        && s.casa.gente.acabada != antes.acabada
        && !acaba_el_cuadro(s, true, &a.con.huella, a.como)
    {
        let nombre = &a.con.nombre;
        match a.como {
            Como::Hecha => s.avisar(Tono::Bien, ya_es_de_confianza(nombre)),
            Como::Agotada | Como::Caducada | Como::Dejada => s.avisar(
                Tono::Mal(Sujeto::llamado(nombre)),
                tf!("No se han emparejado: vuelve a empezar en {nombre}"),
            ),
        }
    }
    if let Some((_, nombre)) = s.casa.gente.anterior.clone()
        && s.casa.gente.anterior != antes.anterior
    {
        s.avisar(Tono::Mal(Sujeto::llamado(&nombre)), tf!(
                "{nombre} quiere emparejarse, pero lleva una versión anterior de Undaload: actualízala allí y prueba otra vez"
            ));
    }
    // Un cuadro cuya pregunta ya no espera respuesta se va solo.
    let sobra = match &s.dialogo {
        Some(Dialogo::Casa(Cuadro::Piden(id))) => {
            !s.casa.gente.peticiones.iter().any(|p| p.id == *id)
        }
        // El que enseñaba el número espera a que se diga en qué ha quedado.
        Some(Dialogo::Casa(Cuadro::Numero(e))) => {
            e.escribe && e.fin.is_none() && s.casa.gente.pareja.is_none()
        }
        _ => false,
    };
    if sobra {
        s.dialogo = None;
    }
    if let Some(p) = &s.casa.gente.pareja {
        if antes.pareja.is_none() {
            s.abrir(Dialogo::Casa(Cuadro::Numero(Emparejar::nuevo(p))));
        } else if antes.pareja.as_ref() != Some(p) {
            cambia_la_pareja(s);
        }
    }
    // Una pregunta cada vez. Si hay otra cosa delante, espera en su sección.
    let nueva = s.casa.gente.peticiones.first().map(|p| p.id);
    if let Some(id) = nueva
        && !antes.peticiones.iter().any(|p| p.id == id)
    {
        let p = &s.casa.gente.peticiones[0];
        // El aviso lo lee quien pase por delante: lo de adultos no se nombra.
        let reservado = crate::fuera::se_calla(s, || {
            p.muestra.iter().any(|n| avisos_del_mac::es_de_adultos(n))
        });
        let dicho = if reservado {
            t!("Mira qué es en Undaload").to_owned()
        } else {
            que_piden(p)
        };
        let titulo = tf!("{} te manda algo", p.de.nombre);
        let clave = format!("casa-{id}");
        let aviso = AvisoDelMac::nuevo(&clave, &titulo, &dicho, Destino::Compartir);
        crate::sistema::avisar(s.permiso_avisos, &aviso);
    }
    // El del enlace dice que se acepte aquí: no puede taparlo él.
    let deja = matches!(
        s.dialogo,
        None | Some(Dialogo::Casa(Cuadro::Invitado { lleva: None, .. }))
    );
    if deja && let Some(id) = nueva {
        s.abrir(Dialogo::Casa(Cuadro::Piden(id)));
    }
}

/// Lo que se pide, en una frase.
pub fn que_piden(p: &undaload_casa::vecindad::Peticion) -> String {
    if p.texto.is_some() {
        return t!("Un mensaje").to_owned();
    }
    let que = match (p.archivos, p.muestra.first()) {
        (1, Some(nombre)) => nombre.rsplit('/').next().unwrap_or(nombre).to_owned(),
        (n, _) => tf!("{} archivos", formato::cantidad(n as u64)),
    };
    format!("{que} · {}", formato::tamano(p.bytes))
}

/// «377 de 1.204».
pub fn cuantos_de(t: &Traslado) -> String {
    tf!(
        "{} de {}",
        formato::cantidad(t.hechos as u64),
        formato::cantidad(t.archivos as u64)
    )
}

/// Lo que dice un traslado de cómo va.
pub fn como_va(t: &Traslado) -> String {
    match &t.marcha {
        Marcha::Esperando => tf!("Esperando a que {} diga que sí", t.con.nombre),
        Marcha::EnMarcha if t.velocidad == 0 => t!("Empezando").to_owned(),
        Marcha::EnMarcha => {
            let quedan = t.total.saturating_sub(t.bytes) / t.velocidad.max(1);
            let mut dicho = formato::velocidad(t.velocidad);
            if quedan > 2 {
                dicho.push_str(&tf!(" · quedan {}", formato::duracion(quedan)));
            }
            dicho
        }
        Marcha::Hecho if t.sentido == Sentido::Sale => tf!("Ya está en {}", t.con.nombre),
        Marcha::Hecho => tf!("Llegó de {}", t.con.nombre),
        Marcha::Fallo(Fallo::Parado) if t.hechos > 0 => {
            tf!("Parado con {}", cuantos_de(t))
        }
        Marcha::Fallo(Fallo::Parado) => t!("Parado").to_owned(),
        Marcha::Fallo(motivo) => {
            let dicho = match motivo {
                Fallo::Cortado | Fallo::YaNoEsta(_) | Fallo::SinSitio | Fallo::Otro(_) => {
                    formato::mayuscula(&motivo.to_string())
                }
                _ => format!("{} {motivo}", t.con.nombre),
            };
            if t.hechos > 0 && t.archivos > 1 {
                tf!("{dicho}. Llegaron {}", cuantos_de(t))
            } else {
                dicho
            }
        }
    }
}

/// Lo que pasa con el tiempo.
pub(crate) fn latir(s: &mut State, ahora: f64, visible: bool, tx: &mut rune::Tx) {
    mirar_lo_cerrado(s);
    // Solo se pregunta quién hay mientras alguien mira la lista o elige a quién mandar.
    let mira = visible
        && s.casa.recuerdo.aparatos
        && (s.pantalla == Pantalla::Compartir
            || matches!(s.dialogo, Some(Dialogo::Casa(Cuadro::Enviar { .. }))));
    if let Some(vecindad) = &s.casa.vecindad {
        vecindad.mirando(mira);
    }
    crate::por_enlace::latir(s, tx);
    movil::latir(s, ahora, tx);
}

/// Cuánto se han llevado los que han abierto el enlace, dicho. Nada si no ha empezado ninguno.
pub fn se_lo_llevan(web: &undaload_casa::pagina::Foto) -> Option<String> {
    let enteros = web.llevan.iter().filter(|n| **n == 100).count();
    Some(match (web.llevan.as_slice(), web.invitados) {
        ([], _) => return None,
        ([100], ..=1) => t!("Un aparato ya se lo ha llevado").to_owned(),
        ([tanto], ..=1) => tf!("Un aparato se lo está llevando: {tanto} %"),
        (_, n) if enteros > 0 => tf!("Entregado a {enteros} de {n} aparatos"),
        (_, n) => tf!("Descargándose en {} de {n} aparatos", web.llevan.len()),
    })
}

/// Lo que puede tardar un código en caducar, dicho.
pub fn cuanto_vale(hasta: std::time::Instant) -> String {
    let queda = hasta.saturating_duration_since(std::time::Instant::now());
    let minutos = queda.as_secs().div_ceil(60);
    if queda < Duration::from_secs(60) {
        t!("Vale menos de un minuto").to_owned()
    } else {
        tf!("Vale {minutos} minutos, y para una sola vez")
    }
}

/// Lo que queda para abrir el catálogo por primera vez. La contraseña sigue valiendo después.
pub fn para_abrirlo(hasta: std::time::Instant) -> String {
    let queda = hasta.saturating_duration_since(std::time::Instant::now());
    match queda.as_secs().div_ceil(60) {
        0 | 1 => t!("Queda menos de un minuto para abrirlo").to_owned(),
        minutos => tf!("Tienes {minutos} minutos para abrirlo la primera vez"),
    }
}

/// Dónde está este Mac, para enseñarlo.
pub fn donde(s: &State) -> Option<String> {
    match &s.casa.gente.estado {
        Estado::Encendida(donde) => donde.first().map(|(ip, puerto)| format!("{ip}:{puerto}")),
        _ => None,
    }
}
