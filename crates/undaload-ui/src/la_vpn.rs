//! Que la VPN elegida sea siempre la misma, y no la que tenga hoy su número.
//!
//! macOS reparte `utun4`, `utun5`… según llegan. Se guarda cuál es (`undaload_sistema::tuneles`) y con qué número está ahora.
//! En cuanto su interfaz se mueve se suelta: hasta comprobar cuál es la que hay no sale nada, ni por ella. Si vuelve con otro
//! número, se la sigue. Si en el suyo hay otra, o no se puede saber, no sale nada y se dice.
//!
//! Mientras no está, en lugar de la interfaz se pone su nombre entre comillas: ninguna puede llamarse así, y todo lo que se ata
//! a ella falla en vez de salir por otro sitio.

use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use undaload_engines::rqbit::RED_POR_ELEGIR;
use undaload_sistema::tuneles::{self, Tunel};

use crate::preferencias::Preferencias;
use crate::runtime::{self, Evento, Sale};
use crate::state::{Dialogo, State};

/// Lo que puede tardar macOS en decir de quién es un túnel recién puesto.
const CALMA: Duration = Duration::from_millis(1_500);

/// Cuál es la VPN elegida.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Elegida {
    /// Con qué se la reconoce. Sin ella vale mientras no se mueva; después hay que preguntar.
    pub sena: Option<String>,
    /// Cómo se llama.
    pub nombre: String,
}

impl From<&Tunel> for Elegida {
    fn from(t: &Tunel) -> Self {
        Self {
            sena: t.sena.clone(),
            nombre: t.dicho().to_owned(),
        }
    }
}

/// A quién se le pregunta qué VPN hay. En las pruebas, a una de mentira.
pub(crate) trait Mirador: Send + Sync {
    /// Las conectadas; nada si no se ha podido saber.
    fn hay(&self) -> Option<Vec<Tunel>>;
    /// Lo mismo, dando tiempo a que macOS apunte de quién es una que acaba de llegar.
    fn hay_con_calma(&self) -> Option<Vec<Tunel>> {
        self.hay()
    }
    /// La dirección que tiene ahora esa interfaz.
    fn direccion(&self, interfaz: &str) -> Option<Ipv4Addr>;
}

/// macOS.
pub(crate) struct ElMac;

impl Mirador for ElMac {
    fn hay(&self) -> Option<Vec<Tunel>> {
        tuneles::hay()
    }

    fn hay_con_calma(&self) -> Option<Vec<Tunel>> {
        let hay = tuneles::hay()?;
        if hay.iter().all(|t| t.sena.is_some()) {
            return Some(hay);
        }
        std::thread::sleep(CALMA);
        tuneles::hay()
    }

    fn direccion(&self, interfaz: &str) -> Option<Ipv4Addr> {
        tuneles::direccion_de(interfaz)
    }
}

/// Lo que se sabe con la app abierta.
#[derive(Default)]
pub(crate) struct Vista {
    /// La interfaz comprobada y la dirección que tenía entonces.
    en: Option<(String, Option<Ipv4Addr>)>,
    mirando: bool,
    /// Se ha movido otra vez mientras se miraba.
    otra_vez: bool,
    /// Sin ninguna elegida: la única por la que ya sale este Mac.
    pub(crate) propuesta: Option<String>,
}

/// ¿Hay una elegida, esté o no?
fn hay_elegida(p: &Preferencias) -> bool {
    !p.interfaz.is_empty() && p.interfaz != RED_POR_ELEGIR
}

/// ¿Está puesta la marca de que no está?
fn suelta(p: &Preferencias) -> Option<&str> {
    p.interfaz.strip_prefix('«')?.strip_suffix('»')
}

/// Hay una elegida y no está, o no consta que sea ella.
pub(crate) fn falta(p: &Preferencias) -> bool {
    suelta(p).is_some()
}

/// Cómo se le dice a la persona.
pub(crate) fn dicha(p: &Preferencias) -> &str {
    match &p.vpn {
        Some(v) if !v.nombre.is_empty() => &v.nombre,
        _ => suelta(p).unwrap_or(&p.interfaz),
    }
}

/// La de esa interfaz, dicha: su nombre si es una de las que hay o la elegida.
pub(crate) fn dicha_de<'a>(s: &'a State, interfaz: &'a str) -> &'a str {
    if s.preferencias.interfaz == interfaz {
        return dicha(&s.preferencias);
    }
    let suya = s.selectores.tuneles.iter().find(|t| t.interfaz == interfaz);
    suya.map_or(interfaz, Tunel::dicho)
}

/// Deja de contar con su interfaz: no sale nada hasta que se compruebe.
fn soltar(p: &mut Preferencias) {
    if hay_elegida(p) && !falta(p) {
        p.interfaz = format!("«{}»", dicha(p));
    }
}

/// Pone la elegida donde esté ahora, según lo que `hay`.
fn situar(p: &mut Preferencias, hay: &[Tunel]) {
    if !hay_elegida(p) {
        p.vpn = None;
        return;
    }
    let Some(elegida) = p.vpn.clone() else {
        // De una versión que solo guardaba el número, o de una copia. Solo consta si es la única y sigue en él.
        let suyo = suelta(p).unwrap_or(&p.interfaz).to_owned();
        match hay {
            [] => p.interfaz = format!("«{suyo}»"),
            [una] if una.interfaz == suyo && una.sena.is_some() => poner(p, una),
            _ => preguntar(p),
        }
        return;
    };
    let Some(sena) = &elegida.sena else {
        // No se sabe cuál es: vale la que se eligió, mientras no se haya movido.
        if hay.is_empty() {
            soltar(p);
        } else if !hay.iter().any(|t| t.interfaz == p.interfaz) {
            preguntar(p);
        }
        return;
    };
    let suyas: Vec<&Tunel> = hay
        .iter()
        .filter(|t| t.sena.as_ref() == Some(sena))
        .collect();
    match suyas.as_slice() {
        [una] => poner(p, una),
        [] if hay
            .iter()
            .filter_map(|t| t.sena.as_deref())
            .any(|s| tuneles::del_mismo_programa(s, sena)) =>
        {
            preguntar(p);
        }
        [] => soltar(p),
        varias => match varias.iter().find(|t| t.interfaz == p.interfaz) {
            Some(una) => poner(p, una),
            None => preguntar(p),
        },
    }
}

fn poner(p: &mut Preferencias, una: &Tunel) {
    p.interfaz.clone_from(&una.interfaz);
    p.vpn = Some(Elegida::from(una));
}

/// La que traía una copia, si está en este Mac. Si no, se pregunta.
pub(crate) fn de_una_copia(
    p: &mut Preferencias,
    interfaz: &str,
    elegida: Option<&Elegida>,
    hay: &[Tunel],
) {
    interfaz.clone_into(&mut p.interfaz);
    p.vpn = elegida.cloned();
    situar(p, hay);
    if falta(p) {
        preguntar(p);
    }
}

/// No se puede saber cuál es: se para todo y lo dice la persona.
fn preguntar(p: &mut Preferencias) {
    p.interfaz = RED_POR_ELEGIR.to_owned();
    p.vpn = None;
}

/// Antes de abrir nada: desde la última vez, ese número puede ser de otra.
pub(crate) fn al_arrancar(p: &mut Preferencias, mirador: &dyn Mirador) {
    if !hay_elegida(p) {
        return;
    }
    let hay = mirador.hay();
    // La que no se pudo reconocer tampoco se da por buena aunque siga en su sitio.
    if hay.is_none() || p.vpn.as_ref().is_some_and(|v| v.sena.is_none()) {
        soltar(p);
    }
    if let Some(hay) = hay {
        situar(p, &hay);
    }
}

/// La persona ha elegido esa interfaz: cuál es, de las que se le han enseñado.
pub(crate) fn al_elegir(s: &State, interfaz: &str) -> Option<Elegida> {
    if interfaz.is_empty() || interfaz == RED_POR_ELEGIR {
        return None;
    }
    let suya = s.selectores.tuneles.iter().find(|t| t.interfaz == interfaz);
    Some(suya.map_or_else(
        || Elegida {
            sena: None,
            nombre: interfaz.to_owned(),
        },
        Elegida::from,
    ))
}

/// Qué dirección verán los demás al dejar la VPN elegida.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(
    clippy::enum_variant_names,
    reason = "se leen en frase: se ve la suya, la de la VPN"
)]
pub enum SeVe {
    /// La de la conexión, y cuál es si el router la dice.
    LaSuya(Option<IpAddr>),
    /// La de la VPN: mientras siga conectada lleva todo lo del Mac, y no solo lo de la app.
    LaDeLaVpn,
    /// La del proxy, que lleva también los torrents.
    LaDelProxy,
}

/// La persona cambia la VPN elegida por «Cualquier conexión». Antes de hacerlo se le dice qué se va a ver.
pub(crate) fn dejar(s: &mut State) {
    let p = &s.preferencias;
    if !hay_elegida(p) {
        return runtime::elegir_red(s, None);
    }
    let se_ve = if p.proxy.encendido && p.proxy.torrents {
        SeVe::LaDelProxy
    } else if (s.entorno.sale_por)(&p.interfaz) {
        SeVe::LaDeLaVpn
    } else {
        SeVe::LaSuya(None)
    };
    s.abrir(Dialogo::SinVpn(se_ve));
    // Quien no ha usado aún la red de casa no tiene por qué ver ahora la pregunta de macOS.
    #[cfg(not(test))]
    if se_ve == SeVe::LaSuya(None) && !s.entorno.motores().red_por_estrenar() {
        let buzon = s.entorno.buzon();
        s.entorno.lanzar(async move {
            let ip = undaload_engines::puertos::direccion_de_fuera().await;
            buzon.enviar(Evento::SeVeria(ip));
        });
    }
}

/// El router ha dicho cuál es la dirección de esta conexión.
pub(crate) fn se_veria(s: &mut State, ip: Option<IpAddr>) {
    if let Some(Dialogo::SinVpn(SeVe::LaSuya(cual))) = &mut s.dialogo {
        *cual = ip;
    }
}

/// Con la app abierta: escucha a macOS y comprueba la que haya.
pub(crate) fn empezar(s: &mut State) {
    if s.entorno.mirador.is_some() && !s.entorno.mudo {
        let buzon = s.entorno.buzon();
        tuneles::al_moverse(move || buzon.enviar(Evento::InterfazMovida));
    }
    movida(s);
}

/// Alguna interfaz ha aparecido, se ha ido o ha cambiado de dirección. Si es la elegida se corta aquí mismo; después se mira
/// cuál hay.
pub(crate) fn movida(s: &mut State) {
    let Some(mirador) = s.entorno.mirador.clone() else {
        return;
    };
    let p = &s.preferencias;
    if !hay_elegida(p) {
        // Se está mirando la lista: que sea la de ahora.
        if s.pantalla == crate::state::Pantalla::Ajustes {
            mirar(s);
        }
        return;
    }
    if !falta(p) {
        let ahora = mirador.direccion(&p.interfaz);
        let seguia = match &s.la_vpn.en {
            Some((interfaz, antes)) if *interfaz == p.interfaz => {
                ahora.is_some() && *antes == ahora
            }
            _ => ahora.is_some(),
        };
        if !seguia {
            let mut nuevas = p.clone();
            soltar(&mut nuevas);
            cambiar(s, nuevas);
        }
    }
    mirar(s);
}

/// Mira qué VPN hay, sin parar la interfaz.
pub(crate) fn mirar(s: &mut State) {
    let Some(mirador) = s.entorno.mirador.clone() else {
        return;
    };
    if std::mem::replace(&mut s.la_vpn.mirando, true) {
        s.la_vpn.otra_vez = true;
        return;
    }
    let buzon = s.entorno.buzon();
    s.entorno.asa().spawn_blocking(move || {
        buzon.enviar(Evento::Tuneles(mirador.hay_con_calma()));
    });
}

/// Lo que hay. Nada si no se ha podido saber: se queda como estaba.
pub(crate) fn recibir(s: &mut State, hay: Option<Vec<Tunel>>) {
    s.la_vpn.mirando = false;
    if std::mem::take(&mut s.la_vpn.otra_vez) {
        // Lo que se ha leído puede ser de antes de moverse.
        mirar(s);
        return;
    }
    let Some(hay) = hay else {
        return;
    };
    let mut nuevas = s.preferencias.clone();
    situar(&mut nuevas, &hay);
    let suya = hay.iter().find(|t| t.interfaz == nuevas.interfaz);
    s.la_vpn.en = suya.map(|t| (t.interfaz.clone(), t.ip));
    let mut salen = hay.iter().filter(|t| (s.entorno.sale_por)(&t.interfaz));
    let una = salen.next().filter(|_| salen.next().is_none());
    s.la_vpn.propuesta = una.map(|t| t.dicho().to_owned());
    s.selectores.tuneles = hay;
    if nuevas.interfaz != s.preferencias.interfaz {
        cambiar(s, nuevas);
    } else if nuevas.vpn != s.preferencias.vpn {
        // Le ha cambiado el nombre, o acaba de saberse cuál es.
        runtime::preferir(s, |p| p.vpn = nuevas.vpn);
    }
}

/// Todo sale por ahí desde ahora; lo que iba por otra interfaz se corta antes de volver.
fn cambiar(s: &mut State, nuevas: Preferencias) {
    let torrents = crate::proxy::fijar(s, &nuevas);
    runtime::preferir(s, |p| (p.interfaz, p.vpn) = (nuevas.interfaz, nuevas.vpn));
    runtime::al_cambiar_la_salida(s, torrents, Sale::PorLaSuya);
}

/// Una VPN para enseñar.
pub(crate) fn de_muestra(interfaz: &str, nombre: &str) -> Tunel {
    Tunel {
        interfaz: interfaz.to_owned(),
        nombre: Some(nombre.to_owned()),
        sena: Some(format!("servicio:{nombre}")),
        ip: Some(Ipv4Addr::new(10, 2, 0, 2)),
    }
}

/// Con una elegida, conectada o caída.
pub(crate) fn con_una_de_muestra(s: &mut State, conectada: bool) {
    let una = de_muestra("utun4", "Proton VPN");
    poner(&mut s.preferencias, &una);
    if conectada {
        s.selectores.tuneles = vec![una];
    } else {
        soltar(&mut s.preferencias);
    }
}

/// Para el `Arc` del entorno.
pub(crate) fn el_mac() -> Arc<dyn Mirador> {
    Arc::new(ElMac)
}

#[cfg(test)]
pub(crate) mod pruebas;
