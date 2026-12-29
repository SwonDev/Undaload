//! Lo que hace la app cuando el Mac despierta, cambia de red o se queda sin ella.

use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use rune::{NetworkStatus, PowerEvent, Tx};
use undaload_engines::rqbit::RED_POR_ELEGIR;

use crate::preferencias::Preferencias;
use crate::runtime::{self, Evento};
use crate::state::State;

/// Los avisos llegan a rachas mientras la red se asienta: se atiende el último.
const CALMA: Duration = Duration::from_secs(3);
/// Al despertar, el wifi puede tardar. Pasado esto se deja: avisará cuando vuelva.
const INTENTOS: u32 = 20;

/// El router, si hay, y la dirección de este Mac.
type Sitio = (Option<IpAddr>, IpAddr);

/// Qué se sabe de la red en la que está el Mac.
#[derive(Debug, Default)]
pub(crate) struct Red {
    /// Dónde estaba el Mac la última vez que se miró.
    sitio: Mutex<Option<Sitio>>,
    /// Ha dormido o se ha quedado sin red: aunque todo parezca igual, las conexiones se han cortado.
    cortada: AtomicBool,
    aviso: AtomicU64,
    /// Una recuperación cada vez.
    turno: tokio::sync::Mutex<()>,
}

impl Red {
    /// Apunta dónde está el Mac y dice si hay que recuperar las conexiones. La primera vez no: la app
    /// acaba de abrirse y las está haciendo.
    fn ha_cambiado(&self, ahora: Sitio) -> bool {
        let antes = self
            .sitio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .replace(ahora);
        self.cortada.swap(false, Ordering::AcqRel) || antes.is_some_and(|a| a != ahora)
    }

    fn es_el_ultimo(&self, aviso: u64) -> bool {
        self.aviso.load(Ordering::Acquire) == aviso
    }
}

/// El Mac se duerme o despierta.
pub fn al_cambiar_la_energia(s: &mut State, que: PowerEvent, tx: &mut Tx) {
    match que {
        // Puede quedarse sin batería dormido.
        PowerEvent::WillSleep => {
            crate::reproduccion::al_salir(s, tx);
            crate::navegador::puente::cortar_router(s);
        }
        PowerEvent::DidWake { .. } => {
            s.entorno.red.cortada.store(true, Ordering::Release);
            revisar(s);
        }
        _ => {}
    }
}

/// Hay otra red, o ninguna.
pub fn al_cambiar_la_red(s: &mut State, red: NetworkStatus, _: &mut Tx) {
    s.sin_red = !red.online;
    undaload_engines::salud::poner_red(red.online);
    s.entorno.infra().relevo().hay_red(red.online);
    if let Some(componentes) = s.entorno.componentes() {
        componentes.red_limitada(red.expensive || red.constrained);
        if red.online {
            componentes.ha_vuelto_la_red();
        }
    }
    crate::runtime::desvelar_si_toca(s);
    crate::continuar::ensuciar(s);
    if red.online {
        // El modelo sigue por donde iba, o empieza si aún no había podido.
        undaload_brain::instalador::vuelve_la_red();
        crate::runtime::traer_el_modelo(s);
        crate::caratulas::volver_a_intentar(s);
    }
    // También sin Internet: el servidor puede estar en esta casa.
    crate::servidores::otra_red(s);
    if red.online {
        revisar(s);
    } else {
        s.entorno.red.cortada.store(true, Ordering::Release);
        crate::casa::poner_al_dia(s);
        crate::navegador::puente::cortar_router(s);
    }
}

/// Lo que ha elegido la persona para salir y por donde no va lo que la app abre sin poder atarlo: un juego de Windows o el
/// navegador del Mac.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PorFuera {
    DeLaVpn,
    DelProxy,
}

/// Nada si no ha elegido por dónde salir, o si el Mac entero va por su VPN. Un proxy es solo de la app: siempre cuenta.
pub(crate) fn por_fuera(s: &State) -> Option<PorFuera> {
    if !s.preferencias.interfaz.is_empty() && !s.el_mac_por_la_vpn {
        return Some(PorFuera::DeLaVpn);
    }
    let con_proxy = s.preferencias.proxy.encendido;
    con_proxy.then_some(PorFuera::DelProxy)
}

/// Mira si el Mac entero va por la VPN elegida. Es leer la tabla de rutas, así que se mira cada vez que hace falta.
pub(crate) fn mirar_el_mac(s: &mut State) {
    let elegida = &s.preferencias.interfaz;
    s.el_mac_por_la_vpn = !elegida.is_empty() && (s.entorno.sale_por)(elegida);
}

/// La red ha cambiado y ya está quieta: hasta entonces la VPN puede estar a medio poner.
pub(crate) fn asentada(s: &mut State) {
    crate::la_vpn::movida(s);
    mirar_el_mac(s);
    crate::de_windows::decir_los_que_siguen(s);
}

fn revisar(s: &mut State) {
    crate::la_vpn::movida(s);
    mirar_el_mac(s);
    crate::navegador::puente::revisar_router(s);
    crate::router::solo::quitar_las_que_queden(s);
    // Puede haberse puesto o caído una VPN.
    if let Some(taller) = &s.carpetas.taller {
        taller.revisar_todas();
    }
    crate::casa::poner_al_dia(s);
    let red = s.entorno.red.clone();
    let aviso = red.aviso.fetch_add(1, Ordering::AcqRel) + 1;
    let motores = s.entorno.motores().clone();
    let infra = s.entorno.infra.clone();
    let router = s.entorno.router.clone();
    let buzon = s.entorno.buzon();
    let pulso = s.entorno.pulso.clone();
    let abrir = llama_al_router(&s.preferencias);
    s.entorno.lanzar(async move {
        let Some(aqui) = esperar_sitio(&red, aviso).await else {
            return;
        };
        // Aunque el Mac siga en el mismo sitio: una VPN puede llevárselo todo sin tocar la ruta por defecto.
        buzon.enviar(Evento::RedAsentada);
        let _turno = red.turno.lock().await;
        if !red.ha_cambiado(aqui) {
            return;
        }
        infra.otra_red();
        motores.red_nueva().await;
        pulso.notify_one();
        let pedidos = if abrir {
            runtime::pedir_puertos(&motores, &router, false).await
        } else {
            None
        };
        match pedidos {
            Some(puertos) => buzon.enviar(Evento::Puertos(puertos, false)),
            None => motores.reconectar_ed2k().await,
        }
    });
}

/// ¿Hay que volver a pedir los puertos en la red nueva? No sin saber si se descarga por una VPN.
pub(crate) fn llama_al_router(p: &Preferencias) -> bool {
    p.abrir_puerto && p.interfaz != RED_POR_ELEGIR
}

/// Al abrir la app: apunta dónde está el Mac, para notar el primer cambio.
pub fn empezar(s: &State) {
    let red = s.entorno.red.clone();
    let buzon = s.entorno.buzon();
    let pulso = s.entorno.pulso.clone();
    // Lo que quedó abierto se cierra también si ya no se quiere que se abran solos.
    let por_cerrar = (s.preferencias.interfaz != RED_POR_ELEGIR).then(|| s.entorno.motores());
    s.entorno.lanzar(async move {
        let aqui = donde_estoy().await;
        // Abrir sin red no trae ningún aviso de cambio: hay que mirarlo.
        if aqui.is_none() {
            buzon.enviar(Evento::SinRed);
            pulso.notify_one();
        }
        if let Some(aqui) = aqui {
            red.sitio
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get_or_insert(aqui);
            if let Some(motores) = por_cerrar {
                motores.apuntes_del_router().recoger().await;
            }
        }
    });
}

/// El router y la dirección de este Mac.
async fn donde_estoy() -> Option<Sitio> {
    // En un recorrido no se mira la red de casa: la caja no deja, y sin saberlo la app se cree desconectada.
    #[cfg(test)]
    if crate::recorridos::dentro() {
        let de_ejemplo = |n| IpAddr::from([192, 0, 2, n]);
        return Some((Some(de_ejemplo(1)), de_ejemplo(10)));
    }
    undaload_engines::puertos::donde_estoy().await
}

/// Dónde está el Mac cuando la red se asienta; nada si entretanto llega otro aviso o no vuelve.
async fn esperar_sitio(red: &Arc<Red>, aviso: u64) -> Option<Sitio> {
    for _ in 0..INTENTOS {
        tokio::time::sleep(CALMA).await;
        if !red.es_el_ultimo(aviso) {
            return None;
        }
        if let Some(aqui) = donde_estoy().await {
            return Some(aqui);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_se_recupera_si_la_red_ha_cambiado_o_se_ha_cortado() {
        let casa = (Some([192, 168, 1, 1].into()), [192, 168, 1, 20].into());
        let bar = (Some([10, 0, 0, 1].into()), [10, 0, 0, 7].into());
        let vpn = (None, [10, 8, 0, 2].into());
        let red = Red::default();
        assert!(!red.ha_cambiado(casa), "al abrir ya se está conectando");
        assert!(!red.ha_cambiado(casa), "un aviso sin cambio");
        assert!(red.ha_cambiado(bar), "otra wifi");
        assert!(!red.ha_cambiado(bar));
        red.cortada.store(true, Ordering::Release);
        assert!(red.ha_cambiado(bar), "ha dormido en el mismo sitio");
        assert!(!red.ha_cambiado(bar), "una vez basta");
        assert!(red.ha_cambiado(vpn), "sin router también es otro sitio");
    }

    #[test]
    fn el_navegador_del_mac_se_avisa_solo_si_va_por_fuera() {
        use crate::navegador::puente::abrir_en_el_mac;
        const VPN: &str = "Abierta en el navegador del Mac, que no va por tu VPN";
        const PROXY: &str = "Abierta en el navegador del Mac, que no va por tu proxy";
        const TOR: &str = "Abierta en el navegador del Mac, que no va por Tor";
        let mut rt = crate::app_aislada().headless_runtime((1120.0, 740.0), rune::Env::default());
        rt.frame(0.0);
        let todo: fn(&str) -> bool = |i| i == "utun4";
        let nada: fn(&str) -> bool = |_| false;
        for (interfaz, sale_por, proxy, privada, dice) in [
            ("", nada, false, false, None),
            ("utun4", nada, false, false, Some(VPN)),
            // La VPN elegida se lleva todo lo del Mac: decirlo sería mentira.
            ("utun4", todo, false, false, None),
            // Otra VPN que no es la elegida.
            ("utun9", todo, false, false, Some(VPN)),
            // Un proxy es solo de la app, vaya por donde vaya el Mac.
            ("", nada, true, false, Some(PROXY)),
            ("utun4", todo, true, false, Some(PROXY)),
            ("utun4", nada, false, true, Some(TOR)),
        ] {
            let caso = format!("«{interfaz}», proxy {proxy}, privada {privada}");
            rt.update(|s, tx| {
                s.aviso = None;
                s.entorno.sale_por = sale_por;
                s.preferencias.interfaz = interfaz.to_owned();
                s.preferencias.proxy.encendido = proxy;
                s.preferencias.privada = privada;
                abrir_en_el_mac(s, "https://faro.example/", tx);
            });
            let dicho = rt.state.aviso.as_ref().map(|a| a.texto.as_str());
            assert_eq!(dicho, dice, "{caso}");
            rt.frame(0.0);
            assert_eq!(rt.take_url_requests().len(), 1, "se abre igual: {caso}");
        }
    }

    #[test]
    fn si_la_vpn_deja_de_llevarlo_todo_se_vuelve_a_mirar() {
        let mut rt = crate::app_aislada().headless_runtime((1120.0, 740.0), rune::Env::default());
        rt.frame(0.0);
        rt.update(|s, _| {
            s.entorno.sale_por = |i| i == "utun4";
            runtime::preferir(s, |p| p.interfaz = "utun4".into());
        });
        assert_eq!(por_fuera(&rt.state), None, "al elegirla ya se sabe");
        rt.state.entorno.sale_por = |_| false;
        let red = |hay| NetworkStatus::new(hay, false, false, rune::NetworkKind::Wifi);
        rt.set_network_status(red(false));
        rt.set_network_status(red(true));
        assert_eq!(por_fuera(&rt.state), Some(PorFuera::DeLaVpn));
        rt.state.entorno.sale_por = |_| true;
        rt.notify_network_path_change();
        assert_eq!(por_fuera(&rt.state), None, "y al volver, también");
        // Lo que se ha visto a medio cambiar se mira otra vez cuando la red ya está quieta.
        rt.state.entorno.sale_por = |_| false;
        rt.update(|s, _| {
            s.entorno.buzon().enviar(Evento::RedAsentada);
            runtime::poll(s, 0.0, &mut Tx::default());
        });
        assert_eq!(por_fuera(&rt.state), Some(PorFuera::DeLaVpn));
    }

    #[test]
    fn una_racha_de_avisos_es_una_sola_revision() {
        let mut s = State::default();
        for _ in 0..5 {
            revisar(&mut s);
        }
        let red = &s.entorno.red;
        assert!(!red.es_el_ultimo(4) && red.es_el_ultimo(5));
    }

    #[test]
    fn con_la_red_por_elegir_no_se_llama_al_router() {
        let mut s = State::default();
        assert!(llama_al_router(&s.preferencias));
        s.preferencias.interfaz = RED_POR_ELEGIR.into();
        assert!(!llama_al_router(&s.preferencias), "al volver de reposo");
        runtime::abrir_puertos(&mut s);
        assert!(!s.comprobando_puertos, "ni pidiéndolo en Ajustes");
        assert!(s.aviso.is_some(), "se dice qué falta");
    }

    #[test]
    fn la_app_se_entera_de_que_cambia_la_red_y_de_que_el_mac_despierta() {
        let mut rt = crate::app_aislada().headless_runtime((1120.0, 740.0), rune::Env::default());
        rt.frame(0.0);
        let red = rt.state.entorno.red.clone();
        let avisos = || red.aviso.load(Ordering::Acquire);
        let cortada = || red.cortada.load(Ordering::Acquire);
        let (sin, con) = (
            NetworkStatus::new(false, false, false, rune::NetworkKind::Offline),
            NetworkStatus::new(true, false, false, rune::NetworkKind::Wifi),
        );
        rt.set_network_status(sin);
        assert!(
            cortada() && avisos() == 0,
            "sin red no hay nada que recuperar"
        );
        rt.set_network_status(con);
        assert_eq!(avisos(), 1);
        rt.notify_network_path_change();
        assert_eq!(avisos(), 2, "otra wifi");
        red.cortada.store(false, Ordering::Release);
        rt.update(|s, tx| al_cambiar_la_energia(s, PowerEvent::WillSleep, tx));
        assert_eq!(avisos(), 2);
        rt.update(|s, tx| al_cambiar_la_energia(s, PowerEvent::DidWake { user: true }, tx));
        assert!(cortada() && avisos() == 3);
    }
}
