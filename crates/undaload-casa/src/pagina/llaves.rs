//! Quién puede entrar en la página: códigos, móviles emparejados e invitaciones.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use tokio_util::sync::CancellationToken;

use super::Donde;
use super::servir::Ofrece;
use crate::Huella;
use crate::escucha::{DE_LEJOS, al_azar, mismo_secreto};
use crate::vecindad::{Aparato, Clase};

/// `__Host-`: el navegador solo la acepta cifrada, de esta dirección y para toda ella.
pub(super) const GALLETA: &str = "__Host-undaload";
/// La de quien entra por Tor. Va en claro por dentro de un servicio que ya cifra de punta a punta, y con `Secure` hay
/// navegadores que ahí no la guardarían.
pub(super) const GALLETA_DE_LEJOS: &str = "undaload-lejos";
/// Lo que vale el código de emparejar.
pub(super) const VALE_CODIGO: Duration = Duration::from_secs(5 * 60);
/// Y el enlace de un invitado.
pub(super) const VALE_INVITACION: Duration = Duration::from_secs(30 * 60);
/// Lo que vale el paso de la dirección al nombre: da para comparar la huella.
const VALE_MUDANZA: Duration = Duration::from_secs(5 * 60);
/// Lo que espera un móvil a que se le acepte en el Mac.
pub(super) const VALE_ESPERA: Duration = Duration::from_secs(2 * 60);
/// Lo que guarda el navegador la llave de un invitado: una bajada larga puede acabar mucho después que su enlace.
const DURA_INVITADO: u64 = 24 * 60 * 60;
/// Sin usarlo en este tiempo, un móvil deja de estar emparejado.
const SIN_USO: i64 = 30 * 24 * 60 * 60;
/// Cada cuánto se renueva su galleta y se apunta que sigue viniendo.
const UN_DIA: i64 = 24 * 60 * 60;
/// Veces que puede fallar cada uno. Cuentan por quien prueba: si no, cualquiera de la red dejaría sin código a
/// quien lo está escribiendo.
const FALLOS: u8 = 5;
/// Y entre todos, con cualquier dirección: con esto, acertar uno de seis cifras es una entre veinte mil.
const FALLOS_DE_TODOS: u8 = 50;
const MAX_MOVILES: usize = 12;
/// Navegadores a la vez con la misma invitación: los de una casa.
const MAX_INVITADOS: usize = 12;
/// Sin pedir nada en este tiempo, el móvil ha cerrado la página.
const DENTRO: Duration = Duration::from_secs(40);

/// Un móvil emparejado. Su llave no se guarda: solo con qué reconocerla.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Movil {
    /// Su número.
    pub id: String,
    /// «iPhone · Safari».
    pub nombre: String,
    /// Segundos Unix.
    pub desde: i64,
    /// Cuándo entró por última vez.
    #[serde(default)]
    pub ultima: i64,
    /// Es un lector de libros: solo ve el catálogo.
    #[serde(default)]
    pub lector: bool,
    /// Se emparejó desde fuera de casa: su llave solo vale por Tor, y las de casa allí no.
    #[serde(default)]
    pub lejos: bool,
    sello: String,
}

/// Lo que se enseña para entrar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Enlace {
    /// Lo que va en el código. El secreto va detrás de la `#`: el navegador no lo manda ni lo deja en ningún
    /// registro.
    pub url: String,
    /// La dirección sola, para escribirla a mano.
    pub direccion: String,
    /// Seis cifras para quien no puede escanear. Solo al emparejar.
    pub cifras: Option<String>,
    /// La clave para un lector de libros, que no abre páginas. Solo al emparejar.
    pub lector: Option<String>,
    /// Hasta cuándo vale.
    pub hasta: Instant,
}

impl Enlace {
    /// Es para entrar desde fuera de casa, por Tor.
    #[must_use]
    pub fn de_lejos(&self) -> bool {
        self.direccion.ends_with(".onion")
    }

    /// El mismo, por otra de las redes en las que se ve la página.
    #[must_use]
    pub fn en(&self, donde: &Donde) -> Self {
        self.por(donde.a_mano())
    }

    /// El mismo, por esa dirección.
    #[must_use]
    pub fn por(&self, direccion: String) -> Self {
        let secreto = self.url.split_once("/#").map_or("", |(_, s)| s);
        Self {
            url: format!("{direccion}/#{secreto}"),
            direccion,
            ..self.clone()
        }
    }

    /// ¿Lleva el mismo secreto, sea por la red que sea?
    #[must_use]
    pub fn es_el_mismo(&self, otro: &Self) -> bool {
        let secreto = |e: &Self| e.url.split_once("/#").map(|(_, s)| s.to_owned());
        secreto(self) == secreto(otro)
    }
}

struct Codigo {
    largo: String,
    /// Es para emparejar por Tor.
    lejos: bool,
    enlace: Enlace,
    fallos: u8,
}

/// Un móvil que ha traído el código y al que falta decir que sí en el Mac.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Espera {
    /// Su número, para contestarle.
    pub id: String,
    /// «iPhone · Safari».
    pub nombre: String,
    /// Desde dónde llama.
    pub ip: IpAddr,
    /// Cuatro cifras que salen en los dos sitios: dicen cuál de los que llaman es.
    pub cifras: String,
    /// Es un lector de libros.
    pub lector: bool,
    /// Llama desde fuera de casa, por Tor.
    pub lejos: bool,
}

struct Esperando {
    ficha: Espera,
    sello: String,
    hasta: Instant,
}

/// Con lo que se queda quien trae un código bueno.
pub(super) enum Entrada {
    /// Un invitado: ya está dentro.
    Dentro,
    /// Un móvil: falta que lo acepten, y enseña estas cifras.
    Espera(String),
}

struct Invitacion {
    largo: String,
    enlace: Enlace,
    ofrece: Arc<Ofrece>,
    corte: CancellationToken,
    /// Las llaves de los que han entrado.
    sellos: Vec<String>,
}

struct Abierto {
    movil: Movil,
    corte: CancellationToken,
    visto: Option<Instant>,
    /// Lo último que se guardó de cuándo vino.
    apuntada: i64,
}

impl Abierto {
    fn sin_uso(&self, ahora: i64) -> bool {
        ahora.saturating_sub(self.movil.ultima.max(self.movil.desde)) > SIN_USO
    }
}

/// Un móvil emparejado que se pasa de la dirección del Mac a su nombre. Para el navegador es otro sitio, y no lleva la llave
/// de uno a otro.
struct Mudanza {
    codigo: String,
    llave: String,
    /// Desde dónde lo ha pedido. Quien se lo quite en otro aparato no llama desde ahí.
    ip: IpAddr,
    hasta: Instant,
}

#[derive(Default)]
pub(super) struct Llaves {
    mudanza: Option<Mudanza>,
    codigo: Option<Codigo>,
    esperando: Option<Esperando>,
    invitacion: Option<Invitacion>,
    /// Las que han caducado mientras alguien se llevaba algo.
    rezagadas: Vec<Invitacion>,
    moviles: Vec<Abierto>,
    /// La página está encendida solo para un invitado.
    sin_moviles: bool,
    fallos: HashMap<IpAddr, (u8, Instant)>,
}

/// Con qué ha entrado.
pub(super) enum Llave {
    Movil(String),
    /// Un lector de libros.
    Lector(String),
    Invitado(Arc<Ofrece>),
    /// Su enlace ha caducado con algo a medias: puede terminarlo, y nada más.
    Rezagado(Arc<Ofrece>),
}

impl Llave {
    pub fn puede_dejar(&self) -> bool {
        match self {
            Self::Movil(_) => true,
            Self::Lector(_) | Self::Rezagado(_) => false,
            Self::Invitado(ofrece) => ofrece.archivos.is_empty(),
        }
    }
}

pub(super) struct Pase {
    pub llave: Llave,
    pub corte: CancellationToken,
    /// Hace un día que no se le renueva: la galleta que hay que darle, y toca guardar los móviles.
    pub renueva: Option<String>,
    sello: String,
}

impl Pase {
    /// Para que lo que sube salga en la lista como lo de cualquier otro aparato.
    pub fn como_aparato(&self) -> Aparato {
        let nombre = match &self.llave {
            Llave::Movil(nombre) | Llave::Lector(nombre) => nombre.clone(),
            Llave::Invitado(_) | Llave::Rezagado(_) => "Un navegador".to_owned(),
        };
        Aparato {
            huella: Huella::leer(&self.sello).unwrap_or_else(|| Huella::de_texto(&self.sello)),
            nombre,
            modelo: String::new(),
            clase: Clase::Movil,
            undaload: false,
            de_confianza: matches!(self.llave, Llave::Movil(_)),
            presente: true,
            cifrado: true,
        }
    }
}

impl Movil {
    /// Uno que no abre nada, para enseñarlo en un dibujo o en una prueba.
    #[must_use]
    pub fn de_muestra(id: &str, nombre: &str, ultima: i64) -> Self {
        Self {
            id: id.to_owned(),
            nombre: nombre.to_owned(),
            desde: ultima,
            ultima,
            lector: false,
            lejos: false,
            sello: String::new(),
        }
    }
}

fn sellar(llave: &str) -> String {
    let suma = Sha256::digest(format!("undaload llave\0{llave}"));
    suma.iter().map(|b| format!("{b:02x}")).collect()
}

fn ahora() -> i64 {
    let desde = SystemTime::now().duration_since(UNIX_EPOCH);
    desde.map_or(0, |d| d.as_secs() as i64)
}

fn cifras(cuantas: u32) -> String {
    // El resto de dividir 64 bits entre un millón no favorece a ningún número de forma que se note.
    let n = rand::random::<u64>() % 10_u64.pow(cuantas);
    format!("{n:0ancho$}", ancho = cuantas as usize)
}

impl Llaves {
    pub fn con(moviles: Vec<Movil>) -> Self {
        let moviles = moviles.into_iter().map(|movil| Abierto {
            apuntada: movil.ultima,
            movil,
            corte: CancellationToken::new(),
            visto: None,
        });
        let hoy = ahora();
        Self {
            moviles: moviles.filter(|m| !m.sin_uso(hoy)).collect(),
            ..Self::default()
        }
    }

    pub fn nuevo_codigo(&mut self, donde: &str) -> Enlace {
        self.esperando = None;
        // Lo que se enseña lleva adonde se va a entrar.
        let lejos = donde.ends_with(".onion");
        let (largo, cifras) = (al_azar(), cifras(6));
        let enlace = Enlace {
            url: format!("{donde}/#c={largo}"),
            direccion: donde.to_owned(),
            cifras: Some(cifras),
            lector: (!lejos).then(clave_de_lector),
            hasta: Instant::now() + VALE_CODIGO,
        };
        self.codigo = Some(Codigo {
            largo,
            lejos,
            enlace: enlace.clone(),
            fallos: 0,
        });
        enlace
    }

    pub fn nueva_mudanza(&mut self, llave: &str, ip: IpAddr) -> String {
        let codigo = al_azar();
        self.mudanza = Some(Mudanza {
            codigo: codigo.clone(),
            llave: llave.to_owned(),
            ip,
            hasta: Instant::now() + VALE_MUDANZA,
        });
        codigo
    }

    pub fn nueva_invitacion(&mut self, donde: &str, ofrece: Ofrece) -> Enlace {
        self.caducar();
        self.retirar_invitacion();
        let largo = al_azar();
        let enlace = Enlace {
            url: format!("{donde}/#i={largo}"),
            direccion: donde.to_owned(),
            cifras: None,
            lector: None,
            hasta: Instant::now() + VALE_INVITACION,
        };
        self.invitacion = Some(Invitacion {
            largo,
            enlace: enlace.clone(),
            ofrece: Arc::new(ofrece),
            corte: CancellationToken::new(),
            sellos: Vec::new(),
        });
        enlace
    }

    fn retirar_invitacion(&mut self) {
        if let Some(i) = self.invitacion.take() {
            i.corte.cancel();
        }
    }

    /// Y a quien lo haya traído y siga esperando se le dice que no.
    pub fn retirar_codigo(&mut self) {
        self.codigo = None;
        self.esperando = None;
    }

    pub fn retirar_enlaces(&mut self) {
        self.retirar_codigo();
        self.caducar();
        // Puede haber caducado con el botón ya a la vista: quien lo pulsa quiere que se corte.
        if self.invitacion.is_none() {
            self.cortar_rezagadas();
        }
        self.retirar_invitacion();
    }

    /// Corta lo que se estuviera terminando con enlaces ya caducados.
    pub fn cortar_rezagadas(&mut self) {
        for i in self.rezagadas.drain(..) {
            i.corte.cancel();
        }
    }

    pub fn fuera_todos(&mut self) {
        self.retirar_enlaces();
        self.cortar_rezagadas();
        self.fuera_moviles();
    }

    /// Si se abre a los emparejados. Con un no, se corta lo que tengan a medias y a un invitado no le afecta. Dice si ha
    /// habido que cortar.
    pub fn dejar_moviles(&mut self, si: bool) -> bool {
        let corta = !si && !self.sin_moviles;
        self.sin_moviles = !si;
        if corta {
            self.fuera_moviles();
        }
        corta
    }

    fn fuera_moviles(&mut self) {
        for m in &mut self.moviles {
            std::mem::take(&mut m.corte).cancel();
            m.visto = None;
        }
    }

    pub fn caducar(&mut self) {
        self.caducar_a(Instant::now());
    }

    pub(super) fn caducar_a(&mut self, ahora: Instant) {
        if self
            .codigo
            .as_ref()
            .is_some_and(|c| c.enlace.hasta <= ahora)
        {
            self.codigo = None;
        }
        self.esperando.take_if(|e| e.hasta <= ahora);
        if self
            .invitacion
            .as_ref()
            .is_some_and(|i| i.enlace.hasta <= ahora)
        {
            self.rezagadas.extend(self.invitacion.take());
        }
        self.rezagadas.retain(|i| {
            let queda = i.ofrece.bajadas.cuantos(ahora) > 0;
            if !queda {
                i.corte.cancel();
            }
            queda
        });
    }

    /// Echa a los que llevan un mes sin venir. Dice si ha echado a alguno.
    pub fn echar_a_los_que_no_vienen(&mut self) -> bool {
        self.echar_a(ahora())
    }

    fn echar_a(&mut self, hoy: i64) -> bool {
        let eran = self.moviles.len();
        self.moviles.retain(|m| {
            let se_va = m.sin_uso(hoy);
            if se_va {
                m.corte.cancel();
            }
            !se_va
        });
        self.moviles.len() != eran
    }

    /// Cambia un código por una llave. La de un móvil no abre nada hasta que se le acepta en el Mac.
    pub fn entrar(
        &mut self,
        codigo: &str,
        navegador: &str,
        ip: IpAddr,
        cuando: Instant,
    ) -> Result<(String, Entrada), &'static str> {
        const NO: &str = "Ese código no vale: pide otro en el Mac";
        let lejos = ip == DE_LEJOS;
        self.caducar_a(cuando);
        // Su enlace, el que guarda en marcadores. No se puede adivinar probando: los fallos de otro no le estorban.
        if lejos && self.abre_desde(codigo, true).is_some() {
            let galleta = escribir_galleta(codigo, SIN_USO.unsigned_abs(), true);
            return Ok((galleta, Entrada::Dentro));
        }
        // Aparte del tope de cada código: pedir otro no da más intentos a quien está probando.
        let descanso = Duration::from_secs(10 * 60);
        self.fallos
            .retain(|_, (_, desde)| cuando.duration_since(*desde) < descanso);
        if self.fallos.get(&ip).is_some_and(|(n, _)| *n >= FALLOS) {
            return Err("Demasiados intentos: espera diez minutos");
        }
        // Vale una vez, también si quien lo trae no es quien lo pidió.
        if let Some(m) = self
            .mudanza
            .take_if(|m| !lejos && mismo_secreto(&m.codigo, codigo))
        {
            let suyo = m.ip == ip && cuando < m.hasta;
            let pase = suyo.then(|| self.abre(&m.llave)).flatten();
            if !matches!(
                pase,
                Some(Pase {
                    llave: Llave::Movil(_),
                    ..
                })
            ) {
                self.apuntar_fallo(ip, cuando);
                return Err(NO);
            }
            let galleta = escribir_galleta(&m.llave, SIN_USO.unsigned_abs(), false);
            return Ok((galleta, Entrada::Dentro));
        }
        let llave = al_azar();
        let sello = sellar(&llave);
        if let Some(i) = &mut self.invitacion
            && !lejos
            && mismo_secreto(&i.largo, codigo)
        {
            if i.sellos.len() >= MAX_INVITADOS {
                return Err("Ya hay demasiados aparatos con este enlace");
            }
            i.sellos.push(sello);
            // Dura más que el enlace para poder terminar lo que esté a medias. Lo que abre se decide aquí.
            return Ok((
                escribir_galleta(&llave, DURA_INVITADO, false),
                Entrada::Dentro,
            ));
        }
        // El de casa no vale desde fuera, ni al revés.
        let Some(c) = self.codigo.as_mut().filter(|c| c.lejos == lejos) else {
            self.apuntar_fallo(ip, cuando);
            return Err(NO);
        };
        let suyas = c.enlace.cifras.as_deref().unwrap_or_default();
        let escrito: String = codigo.chars().filter(char::is_ascii_digit).collect();
        let vale =
            mismo_secreto(&c.largo, codigo) || codigo.len() <= 8 && mismo_secreto(suyas, &escrito);
        if !vale {
            c.fallos += 1;
            if c.fallos >= FALLOS_DE_TODOS {
                self.codigo = None;
            }
            self.apuntar_fallo(ip, cuando);
            return Err(NO);
        }
        if self.moviles.len() >= MAX_MOVILES {
            return Err("Hay demasiados móviles emparejados: quita alguno en el Mac");
        }
        // Vale una vez.
        self.codigo = None;
        self.fallos.remove(&ip);
        let ficha = Espera {
            id: al_azar(),
            nombre: navegador.to_owned(),
            ip,
            cifras: cifras(4),
            lector: false,
            lejos,
        };
        let ensena = ficha.cifras.clone();
        self.esperando = Some(Esperando {
            ficha,
            sello,
            hasta: cuando + VALE_ESPERA,
        });
        let galleta = escribir_galleta(&llave, SIN_USO.unsigned_abs(), lejos);
        Ok((galleta, Entrada::Espera(ensena)))
    }

    /// Un lector de libros llama con su clave: las cifras que tiene que enseñar mientras se le dice que sí, y si acaba
    /// de llegar. Nada si la clave no es la que hay a la vista.
    ///
    /// No se cuentan sus fallos: la clave no se puede adivinar probando, y a un lector que se ha quitado, que sigue
    /// llamando con la suya, contárselos le impediría volver a entrar.
    pub fn llamar_un_lector(
        &mut self,
        clave: &str,
        agente: &str,
        ip: IpAddr,
        cuando: Instant,
    ) -> Option<(String, bool)> {
        self.caducar_a(cuando);
        if let Some(cifras) = self.espera_con(clave) {
            return Some((cifras, false));
        }
        let suya = self.codigo.as_ref()?.enlace.lector.as_deref()?;
        if !mismo_secreto(&clave_llana(suya), clave) || self.moviles.len() >= MAX_MOVILES {
            return None;
        }
        // Vale una vez.
        self.codigo = None;
        let ficha = Espera {
            id: al_azar(),
            nombre: nombre_del_lector(agente),
            ip,
            cifras: cifras(4),
            lector: true,
            lejos: false,
        };
        let ensena = ficha.cifras.clone();
        self.esperando = Some(Esperando {
            ficha,
            sello: sellar(clave),
            hasta: cuando + VALE_ESPERA,
        });
        Some((ensena, true))
    }

    /// Lo que se ha dicho en el Mac del móvil que esperaba. Con un sí, los que hay que guardar.
    pub fn contestar(&mut self, id: &str, si: bool) -> Option<Vec<Movil>> {
        self.caducar();
        let e = self.esperando.take_if(|e| e.ficha.id == id)?;
        if !si {
            return None;
        }
        let hoy = ahora();
        self.moviles.push(Abierto {
            movil: Movil {
                id: e.ficha.id,
                nombre: e.ficha.nombre,
                desde: hoy,
                ultima: hoy,
                lector: e.ficha.lector,
                lejos: e.ficha.lejos,
                sello: e.sello,
            },
            corte: CancellationToken::new(),
            visto: Some(Instant::now()),
            apuntada: hoy,
        });
        Some(self.moviles())
    }

    pub fn esperando(&self) -> Option<Espera> {
        self.esperando.as_ref().map(|e| e.ficha.clone())
    }

    /// Las cifras que tiene que enseñar quien aún espera con esta llave.
    pub fn espera_con(&self, llave: &str) -> Option<String> {
        let e = self.esperando.as_ref()?;
        mismo_secreto(&e.sello, &sellar(llave)).then(|| e.ficha.cifras.clone())
    }

    fn apuntar_fallo(&mut self, ip: IpAddr, cuando: Instant) {
        let suyo = self.fallos.entry(ip).or_insert((0, cuando));
        suyo.0 = suyo.0.saturating_add(1);
    }

    /// Lo que abre una llave desde casa. Nada si no abre nada.
    pub fn abre(&mut self, llave: &str) -> Option<Pase> {
        self.abre_desde(llave, false)
    }

    /// Lo mismo, desde casa o desde fuera. Una llave solo vale por donde se emparejó.
    pub fn abre_desde(&mut self, llave: &str, lejos: bool) -> Option<Pase> {
        self.caducar();
        self.echar_a_los_que_no_vienen();
        let sello = sellar(llave);
        if let Some(m) = self
            .moviles
            .iter_mut()
            .find(|m| m.movil.lejos == lejos && mismo_secreto(&m.movil.sello, &sello))
        {
            // Sin apuntar la visita: uno perdido que insista no llegaría nunca al mes sin venir.
            if self.sin_moviles {
                return None;
            }
            m.visto = Some(Instant::now());
            m.movil.ultima = ahora();
            let toca = m.movil.ultima - m.apuntada >= UN_DIA;
            if toca {
                m.apuntada = m.movil.ultima;
            }
            return Some(Pase {
                llave: if m.movil.lector {
                    Llave::Lector(m.movil.nombre.clone())
                } else {
                    Llave::Movil(m.movil.nombre.clone())
                },
                corte: m.corte.clone(),
                renueva: toca.then(|| escribir_galleta(llave, SIN_USO.unsigned_abs(), lejos)),
                sello,
            });
        }
        if lejos {
            return None;
        }
        let es_suya = |i: &&Invitacion| i.sellos.iter().any(|s| mismo_secreto(s, &sello));
        let vigente = self.invitacion.as_ref().filter(es_suya);
        let (llave, corte) = if let Some(i) = vigente {
            (Llave::Invitado(i.ofrece.clone()), i.corte.clone())
        } else {
            let i = self.rezagadas.iter().find(es_suya)?;
            (Llave::Rezagado(i.ofrece.clone()), i.corte.clone())
        };
        let pase = Pase {
            llave,
            corte,
            renueva: None,
            sello,
        };
        // Con el enlace caducado, quien no dejó nada a medias se queda fuera.
        let entra = match &pase.llave {
            Llave::Rezagado(o) => o.bajadas.tiene(pase.como_aparato().huella, Instant::now()),
            _ => true,
        };
        entra.then_some(pase)
    }

    pub fn quitar(&mut self, movil: &str) -> Vec<Movil> {
        self.moviles.retain(|m| {
            let se_queda = m.movil.id != movil;
            if !se_queda {
                m.corte.cancel();
            }
            se_queda
        });
        self.moviles()
    }

    /// Ya no se entra desde fuera: se corta lo que hubiera a medias. Siguen emparejados.
    pub fn fuera_los_de_lejos(&mut self) {
        for m in self.moviles.iter_mut().filter(|m| m.movil.lejos) {
            std::mem::take(&mut m.corte).cancel();
            m.visto = None;
        }
        self.codigo.take_if(|c| c.lejos);
        self.esperando.take_if(|e| e.ficha.lejos);
    }

    pub fn moviles(&self) -> Vec<Movil> {
        self.moviles.iter().map(|m| m.movil.clone()).collect()
    }

    pub fn dentro(&self) -> Vec<String> {
        self.moviles
            .iter()
            .filter(|m| m.visto.is_some_and(|v| v.elapsed() < DENTRO))
            .map(|m| m.movil.id.clone())
            .collect()
    }

    pub fn codigo(&self) -> Option<Enlace> {
        self.codigo.as_ref().map(|c| c.enlace.clone())
    }

    pub fn invitacion(&self) -> Option<Enlace> {
        self.invitacion.as_ref().map(|i| i.enlace.clone())
    }

    pub fn invitados(&self) -> usize {
        self.invitacion.as_ref().map_or(0, |i| i.sellos.len())
    }

    /// Qué parte se ha llevado cada uno de los que han empezado, de cien.
    pub fn llevan(&self) -> Vec<u8> {
        self.invitacion.as_ref().map_or_else(Vec::new, |i| {
            let (son, todo) = i.ofrece.total();
            i.ofrece.bajadas.tantos(son, todo)
        })
    }

    /// Lo que se da con el enlace que está a la vista.
    pub fn ofrecido(&self) -> Option<Arc<Ofrece>> {
        self.invitacion.as_ref().map(|i| i.ofrece.clone())
    }

    /// Navegadores que están terminando algo con un enlace ya caducado.
    pub fn rezagados(&self) -> usize {
        let ahora = Instant::now();
        let cuantos = self
            .rezagadas
            .iter()
            .map(|i| i.ofrece.bajadas.cuantos(ahora));
        cuantos.sum()
    }
}

fn escribir_galleta(llave: &str, dura: u64, lejos: bool) -> String {
    if lejos {
        return format!(
            "{GALLETA_DE_LEJOS}={llave}; Path=/; Max-Age={dura}; HttpOnly; SameSite=Strict"
        );
    }
    format!("{GALLETA}={llave}; Path=/; Max-Age={dura}; Secure; HttpOnly; SameSite=Strict")
}

/// Las letras y cifras que no se confunden al copiarlas de una pantalla a otra.
const LETRAS: &[u8] = b"23456789abcdefghjkmnpqrstuvwxyz";

/// Doce de ellas, de cuatro en cuatro: casi sesenta bits, que se escriben una vez.
fn clave_de_lector() -> String {
    let letra = || {
        // El resto de dividir 64 bits entre treinta y uno no favorece a ninguna de forma que se note.
        let n = rand::random::<u64>() % LETRAS.len() as u64;
        char::from(LETRAS[n as usize])
    };
    let grupo = || (0..4).map(|_| letra()).collect::<String>();
    [grupo(), grupo(), grupo()].join("-")
}

/// La clave sin guiones ni espacios, y sin que importen las mayúsculas: muchos lectores ponen la primera.
pub(super) fn clave_llana(clave: &str) -> String {
    clave
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// «KOReader»: el programa con el que lee, si lo dice.
fn nombre_del_lector(agente: &str) -> String {
    let suyo = agente
        .split(['/', ' ', '(', ';'])
        .next()
        .unwrap_or_default();
    let vale = (3..=24).contains(&suyo.len())
        && suyo.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'+')
        // Lo que dicen todos no dice nada.
        && !["mozilla", "dalvik", "okhttp", "java", "curl"]
            .contains(&suyo.to_ascii_lowercase().as_str());
    if vale {
        format!("{suyo} · Lector de libros")
    } else {
        "Lector de libros".to_owned()
    }
}

/// «iPhone · Safari»: lo justo para reconocerlo en la lista.
pub(super) fn nombre_del_navegador(agente: &str) -> String {
    let tiene = |que: &str| agente.contains(que);
    let aparato = [
        ("iPhone", "iPhone"),
        ("iPad", "iPad"),
        ("Android", "Android"),
        ("Windows", "Windows"),
        ("Macintosh", "Mac"),
        ("CrOS", "Chromebook"),
        ("Linux", "Linux"),
    ]
    .into_iter()
    .find_map(|(busca, nombre)| tiene(busca).then_some(nombre))
    .unwrap_or("Móvil");
    let programa = [
        ("Firefox/", "Firefox"),
        ("FxiOS/", "Firefox"),
        ("EdgA/", "Edge"),
        ("EdgiOS/", "Edge"),
        ("Edg/", "Edge"),
        ("SamsungBrowser/", "Samsung"),
        ("CriOS/", "Chrome"),
        ("Chrome/", "Chrome"),
        ("Safari/", "Safari"),
    ]
    .into_iter()
    .find_map(|(busca, nombre)| tiene(busca).then_some(nombre));
    programa.map_or_else(|| aparato.to_owned(), |p| format!("{aparato} · {p}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const IP: IpAddr = IpAddr::V4(std::net::Ipv4Addr::LOCALHOST);

    fn largo(e: &Enlace) -> String {
        e.url.split_once('=').unwrap().1.to_owned()
    }

    fn llave(galleta: &str) -> &str {
        let valor = galleta.strip_prefix(GALLETA).unwrap();
        valor[1..].split(';').next().unwrap()
    }

    fn acepta(ll: &mut Llaves) -> Vec<Movil> {
        let id = ll.esperando().unwrap().id;
        ll.contestar(&id, true).unwrap()
    }

    #[test]
    fn sin_un_si_en_el_mac_no_se_entra() {
        let mut ll = Llaves::default();
        let traer = |ll: &mut Llaves| {
            let e = ll.nuevo_codigo("https://x");
            let (g, entrada) = ll.entrar(&largo(&e), "iPhone", IP, Instant::now()).unwrap();
            let Entrada::Espera(cifras) = entrada else {
                panic!("un móvil espera");
            };
            (llave(&g).to_owned(), cifras)
        };
        let (suya, cifras) = traer(&mut ll);
        assert!(ll.abre(&suya).is_none() && ll.moviles().is_empty());
        let e = ll.esperando().unwrap();
        assert_eq!(
            (e.nombre.as_str(), e.ip, &e.cifras),
            ("iPhone", IP, &cifras)
        );
        assert_eq!(ll.espera_con(&suya), Some(cifras));
        assert_eq!(ll.espera_con("otra"), None);
        // Contestar a otro no vale; un no, y se acabó.
        assert!(ll.contestar("otro", true).is_none());
        assert!(ll.contestar(&e.id, false).is_none());
        assert!(ll.contestar(&e.id, true).is_none(), "ya se le dijo que no");
        assert!(ll.abre(&suya).is_none() && ll.espera_con(&suya).is_none());
        // Si se cierra el cuadro o nadie contesta, tampoco.
        let (suya, _) = traer(&mut ll);
        ll.retirar_codigo();
        assert!(ll.espera_con(&suya).is_none());
        let (suya, _) = traer(&mut ll);
        ll.caducar_a(Instant::now() + VALE_ESPERA);
        assert!(ll.espera_con(&suya).is_none());
        let (suya, _) = traer(&mut ll);
        acepta(&mut ll);
        assert!(ll.abre(&suya).is_some());
    }

    #[test]
    fn a_los_treinta_dias_sin_venir_hay_que_emparejarlo_otra_vez() {
        let mut ll = Llaves::default();
        let e = ll.nuevo_codigo("https://x");
        let (galleta, _) = ll.entrar(&largo(&e), "x", IP, Instant::now()).unwrap();
        assert!(galleta.contains("Max-Age=2592000;"), "{galleta}");
        let mut guardados = acepta(&mut ll);
        let suya = llave(&galleta).to_owned();
        assert!(ll.abre(&suya).unwrap().renueva.is_none(), "acaba de venir");
        let hoy = ahora();
        assert!(!ll.echar_a(hoy + SIN_USO) && ll.echar_a(hoy + SIN_USO + 1));
        // Viene cada poco: cuenta desde la última vez, aunque lo emparejara hace mucho.
        guardados[0].desde = hoy - 10 * SIN_USO;
        guardados[0].ultima = hoy - 2 * UN_DIA;
        let mut ll = Llaves::con(guardados.clone());
        let renueva = ll.abre(&suya).unwrap().renueva.unwrap();
        assert_eq!(llave(&renueva), suya);
        assert!(ll.abre(&suya).unwrap().renueva.is_none(), "una vez al día");
        assert!(ll.moviles()[0].ultima >= hoy);
        guardados[0].ultima = hoy - SIN_USO - 1;
        assert!(Llaves::con(guardados).moviles().is_empty());
    }

    #[test]
    fn quien_prueba_a_ciegas_no_deja_sin_codigo_a_los_demas() {
        let mut ll = Llaves::default();
        let bueno = ll.nuevo_codigo("https://x").cifras.unwrap();
        let malo = if bueno == "000000" {
            "000001"
        } else {
            "000000"
        };
        let desde = |n: u8| IpAddr::from([192, 168, 1, n]);
        for _ in 0..3 * FALLOS {
            assert!(ll.entrar(malo, "x", desde(9), Instant::now()).is_err());
        }
        assert!(ll.entrar(&bueno, "x", desde(9), Instant::now()).is_err());
        assert!(ll.entrar(&bueno, "x", desde(2), Instant::now()).is_ok());
        // Con muchas direcciones a la vez, se acaba para todos.
        let bueno = ll.nuevo_codigo("https://x").cifras.unwrap();
        for n in 0..FALLOS_DE_TODOS {
            let _ = ll.entrar(malo, "x", desde(20 + n), Instant::now());
        }
        assert!(ll.entrar(&bueno, "x", desde(3), Instant::now()).is_err());
    }

    #[test]
    fn un_codigo_vale_una_vez_y_caduca() {
        let mut ll = Llaves::default();
        let e = ll.nuevo_codigo("https://x");
        assert!(!e.direccion.contains(&largo(&e)));
        let (galleta, _) = ll.entrar(&largo(&e), "iPhone", IP, Instant::now()).unwrap();
        let guarda = acepta(&mut ll);
        for lleva in ["Secure", "HttpOnly", "SameSite=Strict", "Path=/;"] {
            assert!(galleta.contains(lleva), "{lleva}");
        }
        // Lo que se guarda no sirve para entrar.
        let guardado = serde_json::to_string(&guarda).unwrap();
        assert!(!guardado.contains(llave(&galleta)));
        assert!(ll.abre(llave(&galleta)).is_some());
        assert!(ll.entrar(&largo(&e), "otro", IP, Instant::now()).is_err());

        let e = ll.nuevo_codigo("https://x");
        let tarde = Instant::now() + VALE_CODIGO;
        assert!(ll.entrar(&largo(&e), "otro", IP, tarde).is_err());
        assert_eq!(ll.moviles().len(), 1);
    }

    #[test]
    fn las_cifras_no_se_pueden_ir_probando() {
        let mut ll = Llaves::default();
        let e = ll.nuevo_codigo("https://x");
        let bueno = e.cifras.unwrap();
        let malo = if bueno == "000000" {
            "000001"
        } else {
            "000000"
        };
        for _ in 0..FALLOS {
            assert!(ll.entrar(malo, "x", IP, Instant::now()).is_err());
        }
        assert!(
            ll.entrar(&bueno, "x", IP, Instant::now()).is_err(),
            "ya no vale"
        );
        // Con otro código a la vista, a quien estaba probando se le acaban los intentos igual.
        for _ in 0..FALLOS {
            ll.nuevo_codigo("https://x");
            let _ = ll.entrar(malo, "x", IP, Instant::now());
        }
        let cifras = ll.nuevo_codigo("https://x").cifras.unwrap();
        assert!(ll.entrar(&cifras, "x", IP, Instant::now()).is_err());
        let otra = IpAddr::from([192, 168, 1, 9]);
        let con_hueco = format!("{} {}", &cifras[..3], &cifras[3..]);
        assert!(ll.entrar(&con_hueco, "x", otra, Instant::now()).is_ok());
    }

    #[test]
    fn a_quien_se_quita_se_le_corta_y_los_demas_siguen() {
        let mut ll = Llaves::default();
        let entrar = |ll: &mut Llaves| {
            let e = ll.nuevo_codigo("https://x");
            let (g, _) = ll.entrar(&largo(&e), "x", IP, Instant::now()).unwrap();
            acepta(ll);
            llave(&g).to_owned()
        };
        let (uno, otro) = (entrar(&mut ll), entrar(&mut ll));
        let pase = ll.abre(&uno).unwrap();
        let id = ll.moviles()[0].id.clone();
        assert_eq!(ll.quitar(&id).len(), 1);
        assert!(pase.corte.is_cancelled());
        assert!(ll.abre(&uno).is_none());
        assert!(!ll.abre(&otro).unwrap().corte.is_cancelled());
        // Al reabrir la app, el que queda sigue emparejado.
        let mut nuevas = Llaves::con(ll.moviles());
        assert!(nuevas.abre(&otro).is_some() && nuevas.abre(&uno).is_none());
        assert!(nuevas.abre("").is_none());
    }

    #[test]
    fn un_lector_de_libros_entra_con_su_clave_y_solo_a_leer() {
        let mut ll = Llaves::default();
        let e = ll.nuevo_codigo("https://x");
        let clave = e.lector.expect("al emparejar, siempre");
        assert_eq!(clave.len(), 14, "{clave}");
        let escrita = clave_llana(&clave.to_uppercase());
        let llamar = |ll: &mut Llaves, c: &str| {
            ll.llamar_un_lector(c, "KOReader/2026 (Kobo)", IP, Instant::now())
        };
        assert_eq!(llamar(&mut ll, "otracosacual"), None);
        assert_eq!(llamar(&mut ll, ""), None);
        let (cifras, nuevo) = llamar(&mut ll, &escrita).expect("llama");
        assert!(nuevo && ll.abre(&escrita).is_none(), "falta el sí");
        // Mientras espera, insistir enseña lo mismo.
        assert_eq!(llamar(&mut ll, &escrita), Some((cifras.clone(), false)));
        let quien = ll.esperando().unwrap();
        assert_eq!(
            (quien.nombre.as_str(), quien.lector, &quien.cifras),
            ("KOReader · Lector de libros", true, &cifras)
        );
        let guardados = acepta(&mut ll);
        let pase = ll.abre(&escrita).expect("ya entra");
        assert!(matches!(pase.llave, Llave::Lector(_)) && !pase.llave.puede_dejar());
        // Se recuerda al cerrar la app, y su clave no va en lo que se guarda.
        let texto = serde_json::to_string(&guardados).unwrap();
        assert!(!texto.contains(&escrita));
        let mut otra = Llaves::con(serde_json::from_str(&texto).unwrap());
        assert!(otra.abre(&escrita).is_some());
        otra.quitar(&guardados[0].id);
        assert!(otra.abre(&escrita).is_none());
        assert_eq!(nombre_del_lector("Mozilla/5.0 (Linux)"), "Lector de libros");
        assert_eq!(nombre_del_lector("<b>"), "Lector de libros");
    }

    #[test]
    fn el_navegador_se_dice_como_se_reconoce() {
        let iphone = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_7 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/27.0 Mobile/15E148 Safari/604.1";
        assert_eq!(nombre_del_navegador(iphone), "iPhone · Safari");
        let android = "Mozilla/5.0 (Linux; Android 16; Pixel) AppleWebKit/537.36 Chrome/143.0 Mobile Safari/537.36";
        assert_eq!(nombre_del_navegador(android), "Android · Chrome");
        assert_eq!(nombre_del_navegador("<script>"), "Móvil");
    }
}
