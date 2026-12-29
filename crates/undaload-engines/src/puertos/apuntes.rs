//! Lo que la app le ha pedido al router, apuntado antes de pedirlo.
//!
//! Al salir se cierra todo, pero si la app muere de golpe no hay quien lo cierre, y con UPnP un puerto puede quedarse
//! abierto para siempre. Al volver a abrirla se cierra lo que haya quedado, y solo si el router dice que sigue siendo
//! de este Mac.

use std::net::IpAddr;
use std::num::NonZeroU16;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crab_nat::{GatewayAddress, natpmp};
use igd_next::aio::Gateway;
use igd_next::aio::tokio::Tokio;
use igd_next::{GetGenericPortMappingEntryError as Sin, PortMappingEntry};
use serde::{Deserialize, Serialize};

use super::{
    DESCRIPCION_UPNP, ESPERA_PASO, Metodo, Protocolo, buscar_upnp, descubrir_ip_local,
    descubrir_router, timeout_crab,
};

/// Reglas que se miran en la tabla del router. Ninguno de casa tiene tantas.
const MAX_REGLAS: u32 = 512;
/// Lo que se le deja para decirlas todas.
const PLAZO_TABLA: Duration = Duration::from_secs(20);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Apunte {
    router: IpAddr,
    /// La dirección que tenía este Mac.
    mac: IpAddr,
    puerto: u16,
    protocolo: Protocolo,
    metodo: Metodo,
    descripcion: String,
    /// Cuándo lo cierra el router por su cuenta, en segundos Unix. Nada si puede ser nunca.
    #[serde(default)]
    hasta: Option<u64>,
}

impl Apunte {
    fn es(&self, router: IpAddr, (puerto, protocolo): (u16, Protocolo)) -> bool {
        self.router == router && (self.puerto, self.protocolo) == (puerto, protocolo)
    }

    /// La regla del router, ¿es esta y sigue llevando a este Mac?
    fn sigue_en(&self, regla: &PortMappingEntry, mac: IpAddr) -> bool {
        self.puesta_en(regla)
            && regla.internal_port == self.puerto
            && regla.port_mapping_description == self.descripcion
            && regla.internal_client.trim().parse() == Ok(mac)
    }

    fn puesta_en(&self, regla: &PortMappingEntry) -> bool {
        (regla.external_port, regla.protocol) == (self.puerto, self.protocolo.a_igd())
    }
}

#[derive(Default)]
struct Dentro {
    ruta: Option<PathBuf>,
    hay: Mutex<Listas>,
    /// Se recoge de una vez, y quien vaya a abrir espera a que acabe.
    turno: tokio::sync::Mutex<()>,
    /// Los torrents van por una VPN o un proxy: al router de casa no se le pide nada.
    vetado: tokio::sync::watch::Sender<bool>,
    /// Hasta cuándo puede estar la persona contestando a macOS si deja usar la red local.
    preguntando: Mutex<Option<std::time::Instant>>,
    /// Lo que se le ha pedido al router de mentira, si lo hay.
    de_mentira: OnceLock<Arc<Mutex<Vec<String>>>>,
    /// Por dónde se sale en las pruebas, con un router que habla UPnP de verdad.
    #[cfg(test)]
    de_prueba: OnceLock<super::DePrueba>,
}

#[derive(Default)]
struct Listas {
    /// Lo que ha pedido la app desde que se abrió.
    de_ahora: Vec<Apunte>,
    /// Lo que quedó de otra vez.
    de_antes: Vec<Apunte>,
    /// Dónde se ha mirado ya. Lo que ahí no se pudo cerrar se deja para la próxima vez que se abra la app.
    mirado: Vec<(IpAddr, IpAddr)>,
}

/// Los apuntes de la app. Sin archivo, no apunta nada.
#[derive(Clone, Default)]
pub struct Apuntes(Arc<Dentro>);

impl std::fmt::Debug for Apuntes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Apuntes")
    }
}

fn ahora() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl Apuntes {
    /// Los de ese archivo, con lo que quedara apuntado de la última vez.
    #[must_use]
    pub fn en(ruta: &Path) -> Self {
        let de_antes = crate::guardado::leer(ruta, |datos| serde_json::from_slice(datos).ok());
        Self(Arc::new(Dentro {
            ruta: Some(ruta.to_owned()),
            hay: Mutex::new(Listas {
                de_ahora: Vec::new(),
                de_antes: de_antes.unwrap_or_default(),
                mirado: Vec::new(),
            }),
            ..Dentro::default()
        }))
    }

    /// Los torrents pasan a ir por una VPN o un proxy, o dejan de hacerlo. Mientras vayan, al router de casa no se le pide
    /// ni se le renueva nada: enseñaría la dirección que se quiere tapar. Lo que hubiera abierto se cierra solo.
    pub(crate) fn vetar(&self, si: bool) {
        self.0.vetado.send_replace(si);
    }

    pub(super) fn vetado(&self) -> bool {
        *self.0.vetado.borrow()
    }

    /// La red de casa se usa por primera vez: macOS va a preguntar.
    pub(crate) fn recien_estrenada(&self) {
        let hasta = std::time::Instant::now() + super::POR_SI_PREGUNTA;
        *self
            .0
            .preguntando
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(hasta);
    }

    /// Lo que se espera a que la persona conteste. Nada si no le han preguntado hace un momento.
    pub(super) fn lo_que_se_espera(&self) -> Duration {
        let hasta = *self
            .0
            .preguntando
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        hasta.map_or(Duration::ZERO, |h| {
            h.saturating_duration_since(std::time::Instant::now())
        })
    }

    /// Espera a que se vete.
    pub(super) async fn al_vetar(&self) {
        // Quien lo dice vive mientras vivan los apuntes.
        let _ = self.0.vetado.subscribe().wait_for(|v| *v).await;
    }

    /// Desde ahora contesta un router de mentira, que abre lo que se le pida y lo apunta aquí: para probar quién llama al
    /// de la persona, y quién no.
    #[doc(hidden)]
    #[must_use]
    pub fn simular(&self) -> Arc<Mutex<Vec<String>>> {
        self.0.de_mentira.get_or_init(Arc::default).clone()
    }

    pub(super) fn de_mentira(&self) -> Option<&Arc<Mutex<Vec<String>>>> {
        self.0.de_mentira.get()
    }

    #[cfg(test)]
    pub(crate) fn con_router(&self, suyo: super::DePrueba) {
        assert!(self.0.de_prueba.set(suyo).is_ok(), "ya hay uno");
    }

    #[cfg(test)]
    pub(super) fn de_prueba(&self) -> Option<super::DePrueba> {
        self.0.de_prueba.get().cloned()
    }

    fn hay(&self) -> MutexGuard<'_, Listas> {
        self.0.hay.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Hace el cambio y lo escribe. Con el cerrojo puesto: dos a la vez dejarían en el disco lo del que llegó antes.
    fn cambiar(&self, como: impl FnOnce(&mut Listas)) {
        let mut hay = self.hay();
        como(&mut hay);
        let Some(ruta) = &self.0.ruta else { return };
        let todos: Vec<&Apunte> = hay.de_antes.iter().chain(&hay.de_ahora).collect();
        let hecho = if todos.is_empty() {
            match std::fs::remove_file(ruta) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
                _ => Ok(()),
            }
        } else {
            serde_json::to_vec(&todos)
                .map_err(Into::into)
                .and_then(|datos| crate::guardado::guardar(ruta, &datos))
        };
        if let Err(e) = hecho {
            undaload_sistema::diario::anotar("router", e);
        }
    }

    /// Se va a pedir esto. `dura`: lo que puede quedarse abierto si no se renueva; nada, si puede ser siempre.
    pub(super) fn anotar(
        &self,
        (router, mac): (IpAddr, IpAddr),
        metodo: Metodo,
        puertos: &[(u16, Protocolo)],
        dura: Option<u32>,
    ) {
        let hasta = dura.map(|d| ahora() + u64::from(d));
        self.cambiar(|hay| {
            for &que in puertos {
                // Lo que quedara de antes ahora es de esta vez.
                hay.de_antes.retain(|a| !a.es(router, que));
                hay.de_ahora.retain(|a| !a.es(router, que));
                hay.de_ahora.push(Apunte {
                    router,
                    mac,
                    puerto: que.0,
                    protocolo: que.1,
                    metodo,
                    descripcion: DESCRIPCION_UPNP.to_owned(),
                    hasta,
                });
            }
        });
    }

    /// El router lo ha cerrado, o no llegó a abrirlo.
    pub(super) fn borrar(&self, router: IpAddr, puertos: &[(u16, Protocolo)]) {
        if puertos.is_empty() {
            return;
        }
        self.cambiar(|hay| {
            hay.de_ahora
                .retain(|a| !puertos.iter().any(|que| a.es(router, *que)));
        });
    }

    /// Cierra lo que quedó abierto cuando la app se cerró de golpe. Si no quedó nada, no llama a nadie. Lo de otro
    /// router se queda apuntado hasta volver a él.
    pub async fn recoger(&self) {
        let _turno = self.0.turno.lock().await;
        // Lo que el router ya habrá cerrado solo no hace falta mirarlo.
        let ya = ahora();
        if self
            .hay()
            .de_antes
            .iter()
            .any(|a| a.hasta.is_some_and(|h| h <= ya))
        {
            self.cambiar(|hay| hay.de_antes.retain(|a| a.hasta.is_none_or(|h| h > ya)));
        }
        if self.hay().de_antes.is_empty() || crate::rqbit::solo_en_este_mac() {
            return;
        }
        let Some(router) = descubrir_router().await else {
            return;
        };
        let Some(mac) = descubrir_ip_local(router) else {
            return;
        };
        self.recoger_en(router, mac, buscar_upnp).await;
    }

    /// Lo mismo, con el router ya encontrado.
    pub(super) async fn recoger_en<F>(
        &self,
        router: IpAddr,
        mac: IpAddr,
        buscar: impl FnOnce() -> F,
    ) where
        F: Future<Output = Option<Gateway<Tokio>>>,
    {
        let suyos: Vec<Apunte> = {
            let mut hay = self.hay();
            if hay.mirado.contains(&(router, mac)) {
                return;
            }
            hay.mirado.push((router, mac));
            hay.de_antes
                .iter()
                .filter(|a| a.router == router)
                .cloned()
                .collect()
        };
        let (por_upnp, otros): (Vec<_>, Vec<_>) =
            suyos.into_iter().partition(|a| a.metodo == Metodo::Upnp);
        let mut fuera = Vec::new();
        for a in otros {
            if cerrar_natpmp(&a).await {
                fuera.push(a);
            }
        }
        if !por_upnp.is_empty()
            && let Some(gw) = buscar().await
            // Con dos routers puede contestar el otro.
            && gw.addr.ip() == router
        {
            fuera.extend(cerrar_upnp(&gw, mac, por_upnp).await);
        }
        if !fuera.is_empty() {
            self.cambiar(|hay| hay.de_antes.retain(|a| !fuera.contains(a)));
        }
    }

    #[cfg(test)]
    pub(super) fn cuantos(&self) -> usize {
        let hay = self.hay();
        hay.de_ahora.len() + hay.de_antes.len()
    }
}

/// Con NAT-PMP solo se puede cerrar lo de quien lo pide. Lo de PCP pide la clave con la que se abrió, que se fue con la
/// app: lo cierra el router al pasar sus dos horas.
async fn cerrar_natpmp(a: &Apunte) -> bool {
    let Some(puerto) = NonZeroU16::new(a.puerto).filter(|_| a.metodo == Metodo::NatPmp) else {
        return false;
    };
    let router = GatewayAddress::from(a.router);
    let cerrar = natpmp::try_drop_mapping(
        router,
        a.protocolo.a_crab(),
        Some(puerto),
        Some(timeout_crab()),
    );
    matches!(tokio::time::timeout(ESPERA_PASO, cerrar).await, Ok(Ok(())))
}

/// De esos, los que ya no hay que recordar: se han cerrado, ya no están o ahora son de otro.
async fn cerrar_upnp(gw: &Gateway<Tokio>, mac: IpAddr, de_antes: Vec<Apunte>) -> Vec<Apunte> {
    // Sin ver de quién es cada regla no se cierra ninguna.
    let Ok(Some((tabla, entera))) = tokio::time::timeout(PLAZO_TABLA, reglas(gw)).await else {
        return Vec::new();
    };
    let mut fuera = Vec::new();
    for a in de_antes {
        let hecho = match tabla.iter().find(|r| a.puesta_en(r)) {
            None => entera,
            Some(regla) if a.sigue_en(regla, mac) => {
                let cerrar = gw.remove_port(a.protocolo.a_igd(), a.puerto);
                matches!(tokio::time::timeout(ESPERA_PASO, cerrar).await, Ok(Ok(())))
            }
            // Lleva a la dirección que tenía este Mac. Ahora la puede tener otro, que también use Undaload: no se toca, y
            // se vuelve a mirar por si este Mac la recupera.
            Some(regla) => regla.internal_client.trim().parse() != Ok(a.mac),
        };
        if hecho {
            fuera.push(a);
        }
    }
    fuera
}

/// Las reglas del router, y si se han entendido todas. Nada si no las dice.
async fn reglas(gw: &Gateway<Tokio>) -> Option<(Vec<PortMappingEntry>, bool)> {
    let (mut hay, mut entera) = (Vec::new(), true);
    for i in 0..MAX_REGLAS {
        match gw.get_generic_port_mapping_entry(i).await {
            Ok(regla) => hay.push(regla),
            // Se han acabado: unos lo dicen con el 713 y otros con el 714.
            Err(
                Sin::SpecifiedArrayIndexInvalid
                | Sin::RequestError(igd_next::RequestError::ErrorCode(714, _)),
            ) => return Some((hay, entera)),
            // Una regla mal escrita no impide ver las demás.
            Err(Sin::RequestError(igd_next::RequestError::InvalidResponse(_))) => entera = false,
            Err(_) => return None,
        }
    }
    Some((hay, false))
}

#[cfg(test)]
mod tests {
    use super::super::tests::{regla, router_con_tabla};
    use super::super::{ResultadoIntento, crear_mapeo_upnp, intentar_upnp};
    use super::*;

    const TCP: Protocolo = Protocolo::Tcp;
    const UDP: Protocolo = Protocolo::Udp;
    const MAC: &str = "192.168.1.7";

    fn archivo(nombre: &str) -> PathBuf {
        let de = format!("undaload-router-{nombre}-{}", std::process::id());
        let ruta = std::env::temp_dir().join(de).join("router.json");
        let _ = std::fs::remove_dir_all(ruta.parent().expect("carpeta"));
        ruta
    }

    fn casa() -> IpAddr {
        IpAddr::from([127, 0, 0, 1])
    }

    fn mac() -> IpAddr {
        MAC.parse().expect("dirección")
    }

    /// La app abre dos puertos en un router que los deja para siempre y muere sin cerrarlos. Al volver los cierra, y no
    /// toca lo de otro aparato ni lo que la persona puso a mano.
    #[tokio::test]
    async fn lo_que_quedo_abierto_se_cierra_al_volver() {
        let ruta = archivo("volver");
        let ajenas = vec![
            regla("TCP", 24_662, "192.168.1.9", "Undaload"),
            regla("TCP", 51_413, MAC, "a mano"),
        ];
        let (gw, acciones, tabla) = router_con_tabla("198.51.100.4", true, ajenas.clone()).await;
        let suyos = [(36_940, TCP), (36_940, UDP)];
        let una = Apuntes::en(&ruta);
        let aqui = (casa(), mac());
        let abierto = intentar_upnp(&una, aqui, Arc::new(gw.clone()), &suyos).await;
        let ResultadoIntento::Abierto { concesiones, .. } = abierto else {
            panic!("no abre");
        };
        let mapeo = crear_mapeo_upnp(
            (una, aqui),
            suyos.to_vec(),
            None,
            concesiones.0,
            concesiones.1,
            0,
        );
        // Muere: nadie llega a cerrarlo.
        std::mem::forget(mapeo);
        assert_eq!(tabla.lock().expect("tabla").len(), 4);

        let otra = Apuntes::en(&ruta);
        assert_eq!(otra.cuantos(), 2);
        otra.recoger_en(casa(), mac(), || async { Some(gw) }).await;
        assert_eq!(*tabla.lock().expect("tabla"), ajenas);
        assert_eq!(otra.cuantos(), 0);
        assert!(!ruta.exists(), "sin nada pendiente no queda ni el archivo");
        let cierres = acciones.lock().expect("acciones").clone();
        let cierres = cierres.iter().filter(|a| *a == "DeletePortMapping");
        assert_eq!(cierres.count(), 2, "ni uno de más");
    }

    /// El puerto que se apuntó ya no es de este Mac: lo tiene otro aparato, o se llama de otra manera.
    #[tokio::test]
    async fn lo_que_ya_no_es_de_este_mac_no_se_toca() {
        let ruta = archivo("ajeno");
        let suyos = [(1_001, TCP), (1_002, TCP), (1_003, TCP), (1_004, TCP)];
        let antes: IpAddr = IpAddr::from([192, 168, 1, 5]);
        let una = Apuntes::en(&ruta);
        una.anotar((casa(), antes), Metodo::Upnp, &suyos, None);
        drop(una);
        let reglas = vec![
            // La dirección que tenía este Mac puede ser hoy de otro con Undaload.
            regla("TCP", 1_001, "192.168.1.5", "Undaload"),
            regla("TCP", 1_002, "192.168.1.9", "Undaload"),
            regla("TCP", 1_003, MAC, "Otra app"),
            regla("UDP", 1_004, MAC, "Undaload"),
        ];
        let (gw, acciones, tabla) = router_con_tabla("198.51.100.4", true, reglas.clone()).await;
        let otra = Apuntes::en(&ruta);
        otra.recoger_en(casa(), mac(), || async { Some(gw) }).await;
        assert_eq!(*tabla.lock().expect("tabla"), reglas);
        let dichas = acciones.lock().expect("acciones").clone();
        assert!(!dichas.iter().any(|a| a == "DeletePortMapping"));
        // Solo se sigue recordando la que lleva a donde estaba este Mac.
        assert_eq!(otra.cuantos(), 1);
        let _ = std::fs::remove_dir_all(ruta.parent().expect("carpeta"));
    }

    /// En otra wifi no se pregunta a nadie, y al volver a casa se cierra.
    #[tokio::test]
    async fn en_otra_red_se_queda_apuntado() {
        let ruta = archivo("otra-red");
        let una = Apuntes::en(&ruta);
        una.anotar((casa(), mac()), Metodo::Upnp, &[(1_001, TCP)], None);
        let otra = Apuntes::en(&ruta);
        let fuera = IpAddr::from([10, 0, 0, 1]);
        otra.recoger_en(fuera, mac(), || async { panic!("ha buscado un router") })
            .await;
        assert_eq!(otra.cuantos(), 1);
        // Contesta otro router que hay en la misma red: tampoco es él.
        let (mut gw, acciones, _) = router_con_tabla("198.51.100.4", true, Vec::new()).await;
        gw.addr.set_ip(IpAddr::from([127, 0, 0, 2]));
        otra.recoger_en(casa(), mac(), || async { Some(gw) }).await;
        assert_eq!(otra.cuantos(), 1);
        assert!(acciones.lock().expect("acciones").is_empty());
        let _ = std::fs::remove_dir_all(ruta.parent().expect("carpeta"));
    }

    /// Al salir bien no queda nada apuntado; lo que se vuelve a abrir deja de ser de antes, y no se cierra debajo de quien
    /// lo usa.
    #[tokio::test]
    async fn lo_que_esta_en_uso_no_se_recoge() {
        let ruta = archivo("en-uso");
        Apuntes::en(&ruta).anotar((casa(), mac()), Metodo::Upnp, &[(1_001, TCP)], None);
        let hoy = Apuntes::en(&ruta);
        hoy.anotar((casa(), mac()), Metodo::Upnp, &[(1_001, TCP)], None);
        hoy.recoger_en(casa(), mac(), || async { panic!("no hay nada de antes") })
            .await;
        assert_eq!(hoy.cuantos(), 1);
        hoy.borrar(casa(), &[(1_001, TCP)]);
        assert!(!ruta.exists());
        // Un archivo roto no impide abrir la app ni cierra nada.
        std::fs::write(&ruta, "{").expect("roto");
        assert_eq!(Apuntes::en(&ruta).cuantos(), 0);
        let _ = std::fs::remove_dir_all(ruta.parent().expect("carpeta"));
    }
}
