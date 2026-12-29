//! Qué se hace cuando Tor no puede: se avisa y, pasado un rato para leerlo, se sigue por la conexión normal. O se espera a
//! que vuelva, si la persona lo prefiere.
//!
//! Lo decide una sola pieza y todos le preguntan a ella: las búsquedas, el navegador, lo que se baja de él y el
//! asistente. Por eso hay un aviso por caída, y no uno por petición. Y nada sale por la normal sin haberlo dicho: el rato no
//! empieza a contar hasta que quien lo enseña dice que ya está dicho ([`Relevo::dicho`]).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tokio::sync::{Notify, watch};
use tokio::time::{Instant, sleep, sleep_until};

use super::EstadoTor;

/// Lo que se deja para leer el aviso.
pub const PARA_LEERLO: Duration = Duration::from_secs(8);

/// Por dónde va ahora lo que debería ir por Tor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Via {
    /// Por él: está, o es un tropiezo y se le da un momento.
    #[default]
    Tor,
    /// No puede. Se está diciendo, y mientras no sale nada.
    Avisando,
    /// No puede, y se espera a que vuelva: no sale nada.
    Esperando,
    /// Ya se ha dicho y ha pasado el rato: por la conexión normal hasta que vuelva.
    Normal,
}

/// Lo que se aguanta sin Tor antes de darlo por perdido. Por debajo es un tropiezo, y se arregla sin decir nada.
#[derive(Clone, Copy, Debug)]
pub(super) struct Aguante {
    /// Entrando la primera vez.
    pub entrar: Duration,
    /// Volviendo, después de haber estado.
    pub volver: Duration,
    pub leerlo: Duration,
}

impl Default for Aguante {
    fn default() -> Self {
        Self {
            entrar: Duration::from_secs(60),
            // Con lo guardado vuelve en dos o tres.
            volver: Duration::from_secs(12),
            leerlo: PARA_LEERLO,
        }
    }
}

struct Dentro {
    via: watch::Sender<Via>,
    /// Si no puede, se sigue por la normal. Si no, se espera.
    seguir: watch::Sender<bool>,
    /// El aviso ya se ve.
    dicho: Notify,
    /// Se está pidiendo que espere: hasta que vuelva, no se sigue por la normal.
    esperar: Notify,
    /// Sin red en este Mac no hay normal que valga.
    hay_red: AtomicBool,
}

/// Quien decide. Lo comparten todos.
#[derive(Clone)]
pub struct Relevo(Arc<Dentro>);

impl Default for Relevo {
    fn default() -> Self {
        Self(Arc::new(Dentro {
            via: watch::Sender::new(Via::Tor),
            seguir: watch::Sender::new(true),
            dicho: Notify::new(),
            esperar: Notify::new(),
            hay_red: AtomicBool::new(true),
        }))
    }
}

impl std::fmt::Debug for Relevo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Relevo({:?})", self.via())
    }
}

impl Relevo {
    #[must_use]
    pub fn via(&self) -> Via {
        *self.0.via.borrow()
    }

    #[must_use]
    pub fn mirar(&self) -> watch::Receiver<Via> {
        self.0.via.subscribe()
    }

    /// Lo que tiene elegido la persona para cuando no pueda: seguir por su conexión, o parar y esperar.
    pub fn si_falla_seguir(&self, si: bool) {
        self.0
            .seguir
            .send_if_modified(|antes| std::mem::replace(antes, si) != si);
    }

    /// Lo que tiene elegido, para quien se encuentra con que un sitio no admite Tor.
    #[must_use]
    pub fn sigue_si_falla(&self) -> bool {
        *self.0.seguir.borrow()
    }

    /// El aviso ya está a la vista, o mandado a macOS si no hay nadie delante. Empieza a contar el rato.
    pub fn dicho(&self) {
        self.0.dicho.notify_one();
    }

    /// «Esperar a Tor».
    pub fn esperar(&self) {
        // Se cierra ya: entre que se pulsa y lo ve quien vigila no puede salir nada.
        self.0.via.send_if_modified(|v| {
            let cambia = matches!(v, Via::Avisando | Via::Normal);
            if cambia {
                *v = Via::Esperando;
            }
            cambia
        });
        self.0.esperar.notify_one();
    }

    /// Se ha encendido o se ha apagado: lo que se decidiera antes no vale.
    pub fn olvidar(&self) {
        self.0
            .via
            .send_if_modified(|v| std::mem::take(v) != Via::Tor);
    }

    /// macOS dice si este Mac tiene red.
    pub fn hay_red(&self, hay: bool) {
        self.0.hay_red.store(hay, Ordering::Release);
    }

    fn poner(&self, via: Via, contar: &(dyn Fn(Via) + Send + Sync)) {
        let cambia = self
            .0
            .via
            .send_if_modified(|antes| std::mem::replace(antes, via) != via);
        if cambia {
            contar(via);
        }
    }

    /// Mira cómo va Tor y decide. Acaba cuando ya nadie lo mantiene. `contar` se llama en cada cambio de vía.
    pub(super) async fn vigilar(
        self,
        mut estado: watch::Receiver<EstadoTor>,
        aguante: Aguante,
        contar: Arc<dyn Fn(Via) + Send + Sync>,
    ) {
        let mut seguir = self.0.seguir.subscribe();
        let mut ha_estado = false;
        // Se empieza a mirar a la vez que se enciende.
        if estado.wait_for(|e| *e != EstadoTor::Apagada).await.is_err() {
            return;
        }
        loop {
            // Mientras esté, o mientras se le aguante.
            let Some(()) = self.se_pierde(&mut estado, aguante, &mut ha_estado).await else {
                self.poner(Via::Tor, &*contar);
                return;
            };
            // Un permiso de la vez anterior no vale para esta.
            for viejo in [&self.0.dicho, &self.0.esperar] {
                let _ = tokio::time::timeout(Duration::ZERO, viejo.notified()).await;
            }
            let mut espera = !*seguir.borrow_and_update();
            self.poner(
                if espera {
                    Via::Esperando
                } else {
                    Via::Avisando
                },
                &*contar,
            );
            loop {
                let rato = async {
                    if espera {
                        std::future::pending::<()>().await;
                    }
                    if self.via() == Via::Avisando {
                        self.0.dicho.notified().await;
                        sleep(aguante.leerlo).await;
                        // Sin red no se va a ninguna parte: cuando la haya se vuelve a mirar.
                        while !self.0.hay_red.load(Ordering::Acquire) {
                            sleep(Duration::from_millis(500)).await;
                        }
                    } else {
                        std::future::pending::<()>().await;
                    }
                };
                tokio::select! {
                    biased;
                    vuelve = vuelve(&mut estado) => {
                        self.poner(Via::Tor, &*contar);
                        if !vuelve {
                            return;
                        }
                        break;
                    }
                    () = self.0.esperar.notified() => {
                        espera = true;
                        self.poner(Via::Esperando, &*contar);
                        // Lo ha puesto ya el botón, y a él también hay que contárselo.
                        contar(Via::Esperando);
                    }
                    cambia = seguir.changed() => {
                        if cambia.is_err() {
                            return;
                        }
                        espera = !*seguir.borrow_and_update();
                        // Pasar a «seguir» también se dice antes.
                        self.poner(if espera { Via::Esperando } else { Via::Avisando }, &*contar);
                    }
                    () = rato => self.poner(Via::Normal, &*contar),
                }
            }
        }
    }

    /// Acaba cuando Tor no está y ya se le ha aguantado bastante. Nada, si se ha apagado.
    async fn se_pierde(
        &self,
        estado: &mut watch::Receiver<EstadoTor>,
        aguante: Aguante,
        ha_estado: &mut bool,
    ) -> Option<()> {
        let mut desde: Option<Instant> = None;
        loop {
            let ahora = estado.borrow_and_update().clone();
            let hasta = match ahora {
                EstadoTor::Lista => {
                    (*ha_estado, desde) = (true, None);
                    None
                }
                EstadoTor::Apagada => return None,
                // Sin red no es él quien falla, y por la normal tampoco se iría.
                _ if !self.0.hay_red.load(Ordering::Acquire) => {
                    desde = None;
                    Some(Instant::now() + Duration::from_secs(1))
                }
                EstadoTor::Conectando(_) | EstadoTor::Volviendo | EstadoTor::Fallo(_) => {
                    let cuanto = if *ha_estado {
                        aguante.volver
                    } else {
                        aguante.entrar
                    };
                    let limite = *desde.get_or_insert_with(Instant::now) + cuanto;
                    if limite <= Instant::now() {
                        return Some(());
                    }
                    Some(limite)
                }
            };
            let plazo = async {
                match hasta {
                    Some(hasta) => sleep_until(hasta).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                cambia = estado.changed() => cambia.ok()?,
                () = plazo => {}
            }
        }
    }

    /// Acaba cuando ya no se va por Tor.
    pub async fn deja_tor(&self) {
        let mut mira = self.mirar();
        let _ = mira.wait_for(|v| *v != Via::Tor).await;
    }

    /// Espera a que se pueda ir por algún sitio, y dice cuál. Nada si en `plazo` no se ha podido.
    pub async fn por_donde(&self, plazo: Duration) -> Option<Via> {
        let mut mira = self.mirar();
        let va = mira.wait_for(|v| matches!(v, Via::Tor | Via::Normal));
        tokio::time::timeout(plazo, va).await.ok()?.ok().map(|v| *v)
    }
}

/// Acaba cuando Tor vuelve a estar (sí) o cuando se apaga (no).
async fn vuelve(estado: &mut watch::Receiver<EstadoTor>) -> bool {
    let fin = estado.wait_for(|e| matches!(e, EstadoTor::Lista | EstadoTor::Apagada));
    fin.await.is_ok_and(|e| e.esta_lista())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Caso {
        relevo: Relevo,
        tor: watch::Sender<EstadoTor>,
        dichas: Arc<Mutex<Vec<Via>>>,
    }

    fn caso() -> Caso {
        let (relevo, tor) = (
            Relevo::default(),
            watch::Sender::new(EstadoTor::Conectando(0)),
        );
        let dichas = Arc::new(Mutex::new(Vec::new()));
        let suyas = dichas.clone();
        let contar = Arc::new(move |v| suyas.lock().expect("cerrojo").push(v));
        tokio::spawn(
            relevo
                .clone()
                .vigilar(tor.subscribe(), Aguante::default(), contar),
        );
        Caso {
            relevo,
            tor,
            dichas,
        }
    }

    async fn pasan(segundos: u64) {
        for _ in 0..segundos {
            sleep(Duration::from_secs(1)).await;
        }
    }

    impl Caso {
        fn dichas(&self) -> Vec<Via> {
            self.dichas.lock().expect("cerrojo").clone()
        }
    }

    #[tokio::test(start_paused = true)]
    async fn un_tropiezo_no_se_dice_y_una_caida_se_dice_una_vez_antes_de_seguir() {
        let c = caso();
        c.tor.send_replace(EstadoTor::Lista);
        pasan(5).await;
        for _ in 0..4 {
            c.tor.send_replace(EstadoTor::Volviendo);
            pasan(10).await;
            c.tor.send_replace(EstadoTor::Lista);
            pasan(1).await;
        }
        assert!(c.dichas().is_empty(), "son tropiezos: {:?}", c.dichas());
        c.tor.send_replace(EstadoTor::Volviendo);
        pasan(5).await;
        // Cambiar de manera de no estar no le da más tiempo.
        c.tor.send_replace(EstadoTor::Fallo("no".into()));
        pasan(8).await;
        assert_eq!(c.dichas(), [Via::Avisando]);
        // Mientras nadie lo haya enseñado no se sigue, pase lo que pase.
        pasan(600).await;
        assert_eq!(c.relevo.via(), Via::Avisando);
        c.relevo.dicho();
        pasan(7).await;
        assert_eq!(
            c.relevo.via(),
            Via::Avisando,
            "falta un segundo para leerlo"
        );
        pasan(2).await;
        assert_eq!(c.dichas(), [Via::Avisando, Via::Normal]);
        c.tor.send_replace(EstadoTor::Conectando(3));
        pasan(300).await;
        assert_eq!(c.dichas().len(), 2, "uno por caída");
        c.tor.send_replace(EstadoTor::Lista);
        pasan(1).await;
        assert_eq!(c.dichas(), [Via::Avisando, Via::Normal, Via::Tor]);
        // El aviso de antes no vale para la siguiente.
        c.tor.send_replace(EstadoTor::Volviendo);
        pasan(200).await;
        assert_eq!(c.relevo.via(), Via::Avisando);
    }

    #[tokio::test(start_paused = true)]
    async fn quien_dice_que_espera_no_sale_hasta_que_vuelve() {
        for con_ajuste in [false, true] {
            let c = caso();
            c.relevo.si_falla_seguir(!con_ajuste);
            pasan(61).await;
            c.relevo.dicho();
            pasan(3).await;
            if !con_ajuste {
                assert_eq!(c.relevo.via(), Via::Avisando);
                c.relevo.esperar();
                assert_eq!(c.relevo.via(), Via::Esperando, "en el acto");
            }
            pasan(3_600).await;
            assert_eq!(c.relevo.via(), Via::Esperando);
            assert!(!c.dichas().contains(&Via::Normal));
            c.tor.send_replace(EstadoTor::Lista);
            pasan(1).await;
            assert_eq!(c.relevo.via(), Via::Tor);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn ya_por_la_normal_tambien_se_puede_pedir_que_espere_y_cambiar_el_ajuste() {
        let c = caso();
        pasan(61).await;
        c.relevo.dicho();
        pasan(9).await;
        assert_eq!(c.relevo.via(), Via::Normal);
        c.relevo.si_falla_seguir(false);
        pasan(1).await;
        assert_eq!(c.relevo.via(), Via::Esperando);
        c.relevo.si_falla_seguir(true);
        pasan(100).await;
        assert_eq!(c.relevo.via(), Via::Avisando, "también ahora se dice antes");
        c.tor.send_replace(EstadoTor::Apagada);
        pasan(1).await;
        assert_eq!(c.relevo.via(), Via::Tor, "apagada, no hay nada que relevar");
    }

    #[tokio::test(start_paused = true)]
    async fn sin_red_en_el_mac_no_se_da_a_tor_por_perdido() {
        let c = caso();
        c.tor.send_replace(EstadoTor::Lista);
        pasan(1).await;
        c.relevo.hay_red(false);
        c.tor.send_replace(EstadoTor::Volviendo);
        pasan(900).await;
        assert!(c.dichas().is_empty());
        c.relevo.hay_red(true);
        pasan(10).await;
        c.tor.send_replace(EstadoTor::Lista);
        pasan(60).await;
        assert!(c.dichas().is_empty(), "{:?}", c.dichas());
    }
}
