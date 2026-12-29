//! Los puertos que Undaload tiene abiertos en el router: los de los torrents y los de eD2k. Se abren solos si
//! la persona lo deja, se ven en Ajustes y al apagarlo se cierran.

pub(crate) mod solo;

use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};
use undaload_engines::manager::{Abiertos, EngineManager};
use undaload_engines::puertos::{Diagnostico, Mapeo, Protocolo};
use undaload_navega::router::{Puerto, Sobra};

use crate::consultor::ahora;
use crate::formato;
use crate::runtime::{self, Evento};
use crate::state::State;

/// Una regla que la app ha puesto en la página del router. Con el mismo puerto puede haber otra que no es suya: solo se
/// puede quitar la que vaya a este Mac, en este router.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReglaPuesta {
    pub router: Ipv4Addr,
    /// Con qué se reconoce su red, como en [`crate::claves::Para::Router`].
    pub huella: String,
    /// A qué dirección lleva.
    pub mac: Ipv4Addr,
    pub puerto: u16,
    pub tcp: bool,
    pub udp: bool,
}

impl ReglaPuesta {
    pub(crate) fn sobra(&self) -> Sobra {
        Sobra {
            puerto: Puerto {
                puerto: self.puerto,
                tcp: self.tcp,
                udp: self.udp,
            },
            mac: self.mac,
        }
    }
}

/// Las que ha puesto la app en ese router.
pub(crate) fn las_de<'a>(
    s: &'a State,
    ip: Ipv4Addr,
    huella: &'a str,
) -> impl Iterator<Item = &'a ReglaPuesta> {
    s.preferencias
        .reglas_del_router
        .iter()
        .filter(move |r| r.router == ip && !huella.is_empty() && r.huella == huella)
}

/// El router ya no la tiene.
pub(crate) fn olvidar(s: &mut State, ip: Ipv4Addr, huella: &str, cual: Sobra) {
    runtime::preferir(s, |p| {
        p.reglas_del_router.retain(|r| {
            r.router != ip
                || r.huella != huella
                || r.mac != cual.mac
                || r.puerto != cual.puerto.puerto
        });
    });
    solo::quitada(s, cual);
}

/// Las más viejas se olvidan: con cambiar de dirección cada día, en un año serían cientos.
const REGLAS: usize = 64;

/// Queda apuntada desde que se manda guardar: si la app se cierra ahí mismo, puede estar puesta.
pub(crate) fn apuntar(s: &mut State, regla: ReglaPuesta) {
    if s.preferencias.reglas_del_router.contains(&regla) {
        return;
    }
    solo::puesta(s, &regla);
    runtime::preferir(s, |p| {
        let suyas = &mut p.reglas_del_router;
        suyas.push(regla);
        let sobran = suyas.len().saturating_sub(REGLAS);
        suyas.drain(..sobran);
    });
}

/// Lo que se le ha pedido al router.
#[derive(Debug)]
pub(crate) struct Router {
    /// Los de los torrents; los de eD2k los tiene su motor. Con el cerrojo puesto se abren y se cierran: dos
    /// aperturas a la vez se pisarían.
    pub(crate) torrents: tokio::sync::Mutex<Option<Mapeo>>,
    /// La persona deja que se abran sin pedirlo cada vez.
    solo: AtomicBool,
    /// Cuántas veces ha cambiado de idea. Lo que se estuviera abriendo o cerrando entonces ya no vale.
    cambios: AtomicU64,
    /// Lo último que ha pedido es que no haya ninguno.
    cerrados: AtomicBool,
    /// Se están cerrando: lo siguiente que se abra espera a que acabe.
    cerrando: tokio::sync::Mutex<()>,
}

impl Default for Router {
    fn default() -> Self {
        Self {
            torrents: tokio::sync::Mutex::default(),
            solo: AtomicBool::new(true),
            cambios: AtomicU64::new(0),
            cerrados: AtomicBool::new(false),
            cerrando: tokio::sync::Mutex::default(),
        }
    }
}

impl Router {
    /// Lo que ha elegido la persona.
    pub(crate) fn elegir(&self, solo: bool) {
        self.solo.store(solo, Ordering::Release);
    }

    /// ¿Se le puede pedir algo sin que lo pida la persona?
    pub(crate) fn solo(&self) -> bool {
        self.solo.load(Ordering::Acquire)
    }

    /// Con qué se sabe después si la persona ha cambiado de idea entretanto.
    pub(crate) fn permiso(&self) -> u64 {
        self.cambios.load(Ordering::Acquire)
    }

    /// Ahora quiere que no haya ninguno. Da el permiso para cerrarlos.
    fn dejar_de_querer(&self) -> u64 {
        self.cerrados.store(true, Ordering::Release);
        self.cambios.fetch_add(1, Ordering::AcqRel) + 1
    }

    /// Vuelve a quererlos: lo que se estuviera cerrando ya no hace falta.
    pub(crate) fn volver_a_querer(&self) {
        if self.cerrados.swap(false, Ordering::AcqRel) {
            self.cambios.fetch_add(1, Ordering::AcqRel);
        }
    }

    /// ¿Sigue en pie lo que se empezó con ese permiso?
    pub(crate) fn vale(&self, permiso: u64) -> bool {
        self.permiso() == permiso
    }

    /// Cierra los que haya y dice si se ha hecho: si la persona ha vuelto a quererlos, no.
    async fn cerrar(&self, motores: &EngineManager, permiso: u64) -> bool {
        let _cerrando = self.cerrando.lock().await;
        if !self.vale(permiso) {
            return false;
        }
        let suyos = async {
            let mapeo = self.torrents.lock().await.take();
            if let Some(mapeo) = mapeo {
                mapeo.cerrar().await;
            }
        };
        tokio::join!(suyos, motores.cerrar_puertos_ed2k());
        self.vale(permiso)
    }

    /// Abre los de los torrents con `abrir` en lugar de los que hubiera. Nada si entretanto la persona ha
    /// cambiado de idea: entonces lo abierto se cierra aquí mismo.
    pub(crate) async fn abrir_torrents(
        &self,
        permiso: u64,
        abrir: impl Future<Output = (Diagnostico, Option<Mapeo>)>,
    ) -> Option<Diagnostico> {
        drop(self.cerrando.lock().await);
        // Con el cerrojo puesto de principio a fin: el mapeo anterior se cierra antes de pedir el nuevo.
        let mut mapeo = self.torrents.lock().await;
        if !self.vale(permiso) {
            return None;
        }
        if let Some(anterior) = mapeo.take() {
            anterior.cerrar().await;
        }
        let (diagnostico, nuevo) = abrir.await;
        if self.vale(permiso) {
            *mapeo = nuevo;
            return Some(diagnostico);
        }
        if let Some(nuevo) = nuevo {
            nuevo.cerrar().await;
        }
        None
    }

    /// Los torrents pasan a ir por una VPN o un proxy: cierra lo que haya en el router de casa. Lo que quiere la persona
    /// no cambia, y al volver se piden otra vez.
    pub(crate) async fn soltar(&self, motores: &EngineManager) {
        let mapeo = self.torrents.lock().await.take();
        if let Some(mapeo) = mapeo {
            mapeo.cerrar().await;
        }
        motores.cerrar_puertos_ed2k().await;
    }

    /// eD2k ya ha pedido los suyos. Dice si siguen haciendo falta; si no, los cierra.
    pub(crate) async fn quedan_los_de_ed2k(&self, motores: &EngineManager, permiso: u64) -> bool {
        if self.vale(permiso) {
            return true;
        }
        // Si se han vuelto a pedir, son los mismos: los cuenta quien los ha pedido.
        if self.cerrados.load(Ordering::Acquire) {
            motores.cerrar_puertos_ed2k().await;
        }
        false
    }

    /// Los que hay ahora y para qué son. Nada si se están abriendo o cerrando: hay que volver a mirarlo.
    pub(crate) fn abiertos(
        &self,
        motores: &EngineManager,
    ) -> Option<Vec<(&'static str, Abiertos)>> {
        let torrents = self.torrents.try_lock().ok()?.as_ref().map(Abiertos::from);
        let ed2k = motores.puertos_ed2k().ok()?;
        let todos = [("torrents", torrents), (t!("eD2k y Kad"), ed2k)];
        Some(
            todos
                .into_iter()
                .filter_map(|(para, a)| Some((para, a?)))
                .collect(),
        )
    }
}

/// Enciende o apaga que se abran solos. Al apagarlo se cierran los que haya.
pub fn alternar(s: &mut State) {
    runtime::preferir(s, |p| p.abrir_puerto = !p.abrir_puerto);
}

/// Lo que se ha elegido vale desde ya. Lo llama `preferir`, venga el cambio de Ajustes o de una copia.
pub(crate) fn al_preferir(s: &mut State) {
    let (router, quiere) = (s.entorno.router.clone(), s.preferencias.abrir_puerto);
    if router.solo() == quiere {
        return;
    }
    router.elegir(quiere);
    if quiere {
        pedir(s);
    } else {
        cerrar(s);
        solo::al_apagar(s);
    }
}

/// Los pide ya, sin esperar a la próxima vuelta.
fn pedir(s: &mut State) {
    if !crate::red::llama_al_router(&s.preferencias) {
        return;
    }
    s.comprobando_puertos = true;
    s.entorno.router.volver_a_querer();
    let (motores, router, buzon) = (
        s.entorno.motores(),
        s.entorno.router.clone(),
        s.entorno.buzon(),
    );
    s.entorno.lanzar(async move {
        if let Some(puertos) = runtime::pedir_puertos(&motores, &router, false).await {
            buzon.enviar(Evento::Puertos(puertos, false));
        }
    });
}

/// Cierra los que haya abierto la app.
pub fn cerrar(s: &mut State) {
    let (motores, router, buzon) = (
        s.entorno.motores(),
        s.entorno.router.clone(),
        s.entorno.buzon(),
    );
    let permiso = router.dejar_de_querer();
    s.entorno.lanzar(async move {
        if router.cerrar(&motores, permiso).await {
            buzon.enviar(Evento::PuertosCerrados);
        }
    });
}

/// Ya no hay ninguno: lo que se dijo de ellos no vale.
pub(crate) fn cerrados(s: &mut State) {
    s.comprobando_puertos = false;
    s.puertos = None;
    s.abiertos = Some(Vec::new());
}

/// «36940 TCP y UDP», «24662 TCP, 24672 y 24665 UDP».
fn numeros(puertos: &[(u16, Protocolo)]) -> String {
    let son = |p: Protocolo| -> Vec<u16> {
        let suyos = puertos.iter().filter(|(_, q)| *q == p);
        suyos.map(|(n, _)| *n).collect()
    };
    let (tcp, udp) = (son(Protocolo::Tcp), son(Protocolo::Udp));
    let lista = |numeros: &[u16]| {
        let numeros: Vec<String> = numeros.iter().map(u16::to_string).collect();
        numeros.join(t!(" y "))
    };
    if tcp == udp {
        return tf!("{} TCP y UDP", lista(&tcp));
    }
    [(tcp, Protocolo::Tcp), (udp, Protocolo::Udp)]
        .into_iter()
        .filter(|(n, _)| !n.is_empty())
        .map(|(n, p)| format!("{} {}", lista(&n), p.nombre()))
        .collect::<Vec<_>>()
        .join(", ")
}

/// «hoy a las 9:12».
fn cuando(unix: i64) -> String {
    let (dia, hora) = formato::dia_y_hora(unix);
    if dia == formato::dia_y_hora(ahora()).0 {
        tf!("hoy a las {hora}")
    } else {
        tf!("el {} a las {hora}", formato::dia(unix))
    }
}

/// Qué hay abierto ahora y desde cuándo, para Ajustes.
pub fn resumen(s: &State) -> String {
    let Some(abiertos) = &s.abiertos else {
        return t!("Mirando cuáles hay abiertos").to_owned();
    };
    let en_su_pagina = solo::puestas_aqui(s);
    if abiertos.is_empty() && !en_su_pagina.is_empty() {
        let cuales = solo::numeros(&en_su_pagina);
        return if s.preferencias.abrir_puerto {
            tf!("{cuales}, en la página de tu router. Ahí siguen al salir de Undaload")
        } else {
            tf!("Quedan en la página de tu router, y se quitan en cuanto se pueda: {cuales}")
        };
    }
    if abiertos.is_empty() {
        return if s.preferencias.abrir_puerto {
            t!("Ahora no hay ninguno abierto por Undaload")
        } else {
            t!("Undaload no le pide nada al router y no tiene ninguno abierto")
        }
        .to_owned();
    }
    let como = |a: &Abiertos| {
        let desde = a.desde.duration_since(UNIX_EPOCH).unwrap_or_default();
        let cuando = cuando(desde.as_secs() as i64);
        tf!("{cuando} con {}", a.metodo.nombre())
    };
    let cuales = |(para, a): &(&str, Abiertos)| tf!("{} para {para}", numeros(&a.puertos));
    let primero = como(&abiertos[0].1);
    // Lo corriente es que se abran todos a la vez: entonces se dice una.
    let dichos = if abiertos.iter().all(|(_, a)| como(a) == primero) {
        let todos: Vec<String> = abiertos.iter().map(cuales).collect();
        tf!("{}. Abiertos {primero}", todos.join("; "))
    } else {
        let cada = |a: &(&str, Abiertos)| tf!("{}, abiertos {}", cuales(a), como(&a.1));
        let todos: Vec<String> = abiertos.iter().map(cada).collect();
        todos.join("; ")
    };
    tf!("{dichos}. Se cierran al salir de Undaload")
}

/// TCP y UDP van aparte, como los cuenta el router.
fn cuantos_abre(p: &Puerto) -> usize {
    usize::from(p.tcp) + usize::from(p.udp)
}

/// Lo mismo en una frase corta, si hay alguno abierto.
pub fn en_corto(s: &State) -> Option<String> {
    let abiertos = s.abiertos.as_ref()?;
    let mut cuantos: usize = abiertos.iter().map(|(_, a)| a.puertos.len()).sum();
    if cuantos == 0 {
        cuantos = solo::puestas_aqui(s).iter().map(cuantos_abre).sum();
    }
    Some(match cuantos {
        0 => return None,
        1 => t!("Hay 1 puerto abierto").to_owned(),
        n => tf!("Hay {n} puertos abiertos"),
    })
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use rune::Tx;

    use super::*;

    const SUYOS: [(u16, Protocolo); 2] = [(36_940, Protocolo::Tcp), (36_940, Protocolo::Udp)];

    fn con_puertos() -> (State, tokio::sync::oneshot::Receiver<()>) {
        let s = State::default();
        let (mapeo, cerrado) = Mapeo::simulado(SUYOS.to_vec());
        *s.entorno.router.torrents.try_lock().expect("libre") = Some(mapeo);
        (s, cerrado)
    }

    fn hasta(s: &mut State, que: impl Fn(&State) -> bool) {
        let tope = Instant::now() + Duration::from_secs(20);
        while !que(s) {
            assert!(Instant::now() < tope, "no llega");
            runtime::poll(s, 0.0, &mut Tx::default());
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn al_apagarlo_se_cierran_los_suyos_y_deja_de_decirse_que_estan_abiertos() {
        let (mut s, mut cerrado) = con_puertos();
        s.abiertos = s.entorno.router.abiertos(&s.entorno.motores());
        let dicho = resumen(&s);
        for dato in ["36940 TCP y UDP para torrents", "hoy a las", "con UPnP"] {
            assert!(dicho.contains(dato), "{dicho}");
        }
        assert!(cerrado.try_recv().is_err());
        alternar(&mut s);
        assert!(!s.preferencias.abrir_puerto && !s.entorno.router.solo());
        hasta(&mut s, |s| s.abiertos.as_ref().is_some_and(Vec::is_empty));
        assert!(cerrado.try_recv().is_ok(), "se cierran en el router");
        assert!(resumen(&s).contains("no tiene ninguno abierto"));
    }

    /// Apagado no se le pide nada, tampoco al cambiar de red; y lo que se estaba abriendo no se queda.
    #[test]
    fn apagado_no_se_le_pide_nada_al_router() {
        let mut s = State::default();
        let (motores, router) = (s.entorno.motores(), s.entorno.router.clone());
        let asa = s.entorno.asa();
        let pedir = |pedida| asa.block_on(runtime::pedir_puertos(&motores, &router, pedida));
        assert!(pedir(false).is_some());
        let permiso = router.permiso();
        alternar(&mut s);
        hasta(&mut s, |s| s.abiertos.is_some());
        assert!(
            !router.vale(permiso),
            "lo que estuviera a medias ya no vale"
        );
        assert!(pedir(false).is_none());
        assert!(pedir(true).is_some(), "la persona sí puede pedirlo una vez");
        assert!(!crate::red::llama_al_router(&s.preferencias));
    }

    /// Apagar y volver a encender mientras se abrían: acaban abiertos, y solo los últimos.
    #[test]
    fn cambiar_de_idea_mientras_se_abren_los_deja_abiertos() {
        let s = State::default();
        let (motores, router) = (s.entorno.motores(), s.entorno.router.clone());
        let (primero, mut cerrado) = Mapeo::simulado(SUYOS.to_vec());
        let (segundo, mut cerrado_el_segundo) = Mapeo::simulado(SUYOS.to_vec());
        let (seguir, espera) = tokio::sync::oneshot::channel::<()>();
        let abierto = |mapeo| (Diagnostico::default(), Some(mapeo));
        let permiso = router.permiso();
        let (entrado, dentro) = tokio::sync::oneshot::channel::<()>();
        let abriendo = async {
            let abrir = async {
                entrado.send(()).expect("quien espera");
                espera.await.expect("la señal");
                abierto(primero)
            };
            router.abrir_torrents(permiso, abrir).await
        };
        let cambiando = async {
            dentro.await.expect("abriendo");
            let apagar = router.dejar_de_querer();
            let apagado = router.cerrar(&motores, apagar);
            let encendido = async {
                router.volver_a_querer();
                seguir.send(()).expect("quien abre");
                let permiso = router.permiso();
                let segundo = async { abierto(segundo) };
                router.abrir_torrents(permiso, segundo).await
            };
            tokio::join!(apagado, encendido)
        };
        let (primera, (apagado, segunda)) = s
            .entorno
            .asa()
            .block_on(async { tokio::join!(abriendo, cambiando) });
        assert!(primera.is_none() && cerrado.try_recv().is_ok());
        assert!(!apagado, "ya no había que cerrarlos");
        assert!(segunda.is_some() && cerrado_el_segundo.try_recv().is_err());
        assert_eq!(router.abiertos(&motores).expect("libre").len(), 1);
    }

    /// Lo mismo desde el interruptor: no se queda comprobando para siempre.
    #[test]
    fn apagar_y_encender_seguido_acaba_de_comprobar() {
        let mut s = State::default();
        for _ in 0..2 {
            alternar(&mut s);
        }
        assert!(s.comprobando_puertos && s.entorno.router.solo());
        hasta(&mut s, |s| !s.comprobando_puertos && s.puertos.is_some());
    }

    #[test]
    fn los_numeros_se_dicen_juntos() {
        use Protocolo::{Tcp, Udp};
        assert_eq!(numeros(&SUYOS), "36940 TCP y UDP");
        let ed2k = [(24_662, Tcp), (24_672, Udp), (24_665, Udp)];
        assert_eq!(numeros(&ed2k), "24662 TCP, 24672 y 24665 UDP");
        assert_eq!(numeros(&[(7, Udp)]), "7 UDP");
    }
}
