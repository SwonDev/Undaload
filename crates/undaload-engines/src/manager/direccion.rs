//! Saber si los puertos que la persona abrió a mano siguen apuntando a este Mac y, si no, por qué.
//!
//! Se apunta desde qué red y con qué dirección llegaban. Si un día es otra, se dice qué ha pasado y qué
//! hacer. La app no toca la red.

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::EngineManager;
use crate::direccion::{Red, Sitio};

/// Dónde estaba el Mac la última vez que llegó alguien desde fuera por un puerto abierto a mano.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Llegada {
    sitio: Sitio,
}

/// Los puertos se abrieron a mano para una dirección que este Mac ya no tiene.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mudanza {
    /// La dirección a la que los manda el router, si se sabe.
    pub antes: Option<Ipv4Addr>,
    /// La que tiene ahora este Mac.
    pub ahora: Ipv4Addr,
    /// Por qué es otra.
    pub causa: Causa,
}

/// Por qué ha cambiado la dirección de este Mac.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Causa {
    /// Está en otra red Wi-Fi, casi siempre la de un repetidor: en cada una, macOS se presenta con otra
    /// tarjeta y el router lo toma por otro aparato.
    OtraRed {
        /// Se sale por el mismo router, así que sigue en casa. Si no, puede estar en cualquier sitio.
        en_casa: bool,
    },
    /// Sale por otro lado: por cable en vez de por Wi-Fi, o al revés.
    OtraConexion {
        /// Por dónde salía.
        antes: String,
        /// Por dónde sale.
        ahora: String,
    },
    /// La misma red le ha dado otra.
    OtraDireccion {
        /// Quién se la dio, si no fue el router: mientras siga repartiendo, volverá a pasar.
        intruso: Option<Ipv4Addr>,
    },
}

/// Lo que la persona necesita para que el router le reserve la dirección a este Mac.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reserva {
    /// Con qué tarjeta conoce el router a este Mac.
    pub tarjeta: String,
    /// La dirección que hay que reservarle.
    pub ip: Ipv4Addr,
}

/// Lo que se sabe de la dirección con la app abierta.
#[derive(Default)]
pub(super) struct Casa {
    pub(super) red: Red,
    /// La primera dirección que se le ha visto al Mac.
    primera: std::sync::OnceLock<Ipv4Addr>,
    /// Cuándo se miró del todo la red, con qué dirección y si el router abría los puertos.
    mirada: Mutex<Option<(Instant, Ipv4Addr, bool)>>,
}

/// Cada cuánto se vuelve a mirar aunque la dirección sea la misma: en otra casa puede tocar la de siempre.
const OTRA_VEZ: Duration = Duration::from_secs(30 * 60);

impl Casa {
    /// ¿Se ha mirado hace poco y todo sigue igual? Mirarla son ocho programas y dos «ping» al router.
    fn sigue_igual(&self, sale: Option<Ipv4Addr>, los_abre: bool) -> bool {
        let mirada = self.mirada.lock().unwrap_or_else(PoisonError::into_inner);
        mirada.is_some_and(|(cuando, con, abria)| {
            Some(con) == sale && abria == los_abre && cuando.elapsed() < OTRA_VEZ
        })
    }
}

impl EngineManager {
    fn ruta_llegada(&self) -> Option<PathBuf> {
        Some(self.config_amule()?.join("llegada.json"))
    }

    fn llegada(&self) -> Option<Sitio> {
        let texto = std::fs::read(self.ruta_llegada()?).ok()?;
        let leida: Llegada = serde_json::from_slice(&texto).ok()?;
        Some(leida.sitio)
    }

    /// Han llegado desde fuera, y consta. `los_abre`: el router abre los puertos cuando se le pide, así que
    /// da igual qué dirección tenga el Mac.
    pub(super) async fn apuntar_llegada(&self, los_abre: bool) {
        let Some(ruta) = self.ruta_llegada() else {
            return;
        };
        if los_abre {
            let _ = std::fs::remove_file(ruta);
            return;
        }
        if let Some(sitio) = self.inner.casa.red.sitio().await {
            self.apuntar_sitio(&ruta, sitio);
        }
    }

    fn apuntar_sitio(&self, ruta: &std::path::Path, sitio: Sitio) {
        let sabida = self.llegada();
        // Un momento sin poder ver al router no borra lo que ya se sabía de él.
        if sabida.as_ref() == Some(&sitio) || sitio.tarjeta.is_none() && sabida.is_some() {
            return;
        }
        if let Ok(texto) = serde_json::to_vec(&Llegada { sitio })
            && let Err(e) = crate::guardado::guardar(ruta, &texto)
        {
            undaload_sistema::diario::anotar("dirección", crate::fallos::causa(&e));
        }
    }

    /// ¿Hay ahora alguien que haya llegado a los torrents desde fuera?
    #[must_use]
    pub fn entra_gente(&self) -> bool {
        self.rqbit_actual().is_some_and(|m| m.entra_gente())
    }

    /// Mira si a los torrents les ha llegado alguien desde fuera, que demuestra que su puerto está abierto.
    pub async fn apuntar_entradas(&self, los_abre: bool) {
        let Casa { red, primera, .. } = &self.inner.casa;
        // Antes de que entre nadie: así consta con cuál se abrió la app.
        if primera.get().is_none()
            && let Some(sitio) = red.sitio().await
        {
            primera.get_or_init(|| sitio.mac);
        }
        if !self.entra_gente() {
            return;
        }
        self.entra_gente_aqui(los_abre).await;
    }

    /// Está entrando gente: se apunta con qué dirección. Mientras siga siendo la misma, no se mira otra vez.
    async fn entra_gente_aqui(&self, los_abre: bool) {
        let casa = &self.inner.casa;
        let sale = casa.red.por_donde_sale().await;
        if casa.sigue_igual(sale, los_abre) {
            return;
        }
        let Some(sitio) = casa.red.sitio().await else {
            return;
        };
        // Sin ver la tarjeta del router no se sabe del todo dónde se está: la próxima vez se mira otra vez.
        if let Some(sale) = sale.filter(|_| sitio.tarjeta.is_some()) {
            *casa.mirada.lock().unwrap_or_else(PoisonError::into_inner) =
                Some((Instant::now(), sale, los_abre));
        }
        if !self.entraron_con(&sitio) {
            return;
        }
        if los_abre {
            self.apuntar_llegada(true).await;
        } else if let Some(ruta) = self.ruta_llegada() {
            self.apuntar_sitio(&ruta, sitio);
        }
    }

    /// ¿Entraron con la dirección que tiene ahora? Si ha cambiado con la app abierta, pudo ser antes.
    fn entraron_con(&self, sitio: &Sitio) -> bool {
        self.inner.casa.primera.get() == Some(&sitio.mac)
            || self.llegada().is_some_and(|antes| antes.mac == sitio.mac)
    }

    /// Si este Mac ya no tiene la dirección para la que se abrieron los puertos, por qué. Y si la red es la
    /// buena, los datos para reservársela en el router.
    pub async fn direccion_de_los_puertos(&self) -> (Option<Mudanza>, Option<Reserva>) {
        if self.interfaz_vpn().is_some() || crate::rqbit::solo_en_este_mac() && !cfg!(test) {
            return (None, None);
        }
        let red = &self.inner.casa.red;
        let Some(ahora) = red.sitio().await else {
            return (None, None);
        };
        let mudanza = match self.llegada() {
            Some(antes) => mudanza(&antes, &ahora, red.quien_la_dio().await),
            None => None,
        };
        let ip = match &mudanza {
            None => ahora.mac,
            Some(m) if matches!(m.causa, Causa::OtraDireccion { .. }) => m.antes.unwrap_or(m.ahora),
            // La tarjeta de aquí no es con la que lo conoce la red buena.
            Some(_) => return (mudanza, None),
        };
        let reserva = ahora.propia.map(|tarjeta| Reserva { tarjeta, ip });
        (mudanza, reserva)
    }

    /// ¿Llegaban la última vez por los puertos que abrió la persona, y este Mac sigue en la misma red y con la misma
    /// dirección? Sin eD2k en marcha nadie lo mira desde fuera, y esto es lo que se sabe.
    pub async fn llegaban_aqui(&self) -> bool {
        if self.interfaz_vpn().is_some() || crate::rqbit::solo_en_este_mac() && !cfg!(test) {
            return false;
        }
        let Some(antes) = self.llegada() else {
            return false;
        };
        // La red se reconoce por la tarjeta de su router: sin verla, podría ser otra casa.
        antes.tarjeta.is_some()
            && self.inner.casa.red.sitio().await.is_some_and(|ahora| {
                (antes.mac, antes.router, antes.tarjeta) == (ahora.mac, ahora.router, ahora.tarjeta)
            })
    }
}

fn mudanza(antes: &Sitio, ahora: &Sitio, la_dio: Option<Ipv4Addr>) -> Option<Mudanza> {
    fn otra<T: PartialEq>(a: Option<&T>, b: Option<&T>) -> bool {
        matches!((a, b), (Some(a), Some(b)) if a != b)
    }
    if antes.mac == ahora.mac {
        return None;
    }
    let otro_router =
        antes.router != ahora.router || otra(antes.tarjeta.as_ref(), ahora.tarjeta.as_ref());
    let causa = match (&antes.puerto, &ahora.puerto) {
        // Por cable en la oficina: no es que haya que tocar el router de casa.
        _ if otro_router => Causa::OtraRed { en_casa: false },
        (Some(a), Some(b)) if a != b => Causa::OtraConexion {
            antes: a.clone(),
            ahora: b.clone(),
        },
        _ if otra(antes.propia.as_ref(), ahora.propia.as_ref()) => Causa::OtraRed {
            en_casa: antes.tarjeta.is_some() && ahora.tarjeta.is_some(),
        },
        _ => Causa::OtraDireccion {
            intruso: la_dio.filter(|quien| *quien != ahora.router),
        },
    };
    Some(Mudanza {
        antes: Some(antes.mac),
        ahora: ahora.mac,
        causa,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::direccion::tests::Ensayo;
    use crate::store::Store;

    const ANTES: Ipv4Addr = Ipv4Addr::new(192, 168, 0, 77);
    const AHORA: Ipv4Addr = Ipv4Addr::new(192, 168, 0, 100);

    fn gestor(e: &Ensayo) -> EngineManager {
        let mut m = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_amule_propio(&e.base.join("amule"));
        m.editar_interno(|i| i.casa.red = e.red.clone());
        m
    }

    /// Entraba gente y se miraba dos veces la red entera, con sus «ping» al router, en cada vuelta.
    #[tokio::test]
    async fn mientras_nada_cambia_no_se_vuelve_a_mirar_la_red() {
        let e = Ensayo::nuevo("una-vez");
        let m = gestor(&e);
        // El «ping» de mentira apunta cada vez que lo lanzan.
        let cuenta = e.base.join("cuenta");
        let guion = format!("#!/bin/sh\necho x >> '{}'\n", cuenta.display());
        std::fs::write(e.base.join("ping"), guion).expect("programa");
        let pings = || std::fs::read_to_string(&cuenta).map_or(0, |t| t.lines().count());
        m.inner.casa.primera.get_or_init(|| ANTES);
        for _ in 0..3 {
            m.entra_gente_aqui(false).await;
        }
        assert_eq!(pings(), 1);
        assert_eq!(m.llegada().map(|s| s.mac), Some(ANTES));
        // Con otra dirección se mira, y no se apunta: pudieron entrar antes de que cambiara.
        e.pon("ip", &AHORA.to_string());
        m.entra_gente_aqui(false).await;
        assert_eq!(pings(), 2);
        assert_eq!(m.llegada().map(|s| s.mac), Some(ANTES));
        // Ahora los abre el router: lo apuntado sobra.
        e.pon("ip", &ANTES.to_string());
        m.entra_gente_aqui(true).await;
        assert!(m.llegada().is_none());
    }

    /// Un Mac al que le llegaban con la .23 y ahora tiene la .100, con lo que además haya cambiado.
    async fn tras(nombre: &str, cambios: &[(&str, &str)]) -> (Option<Causa>, Option<Reserva>) {
        let e = Ensayo::nuevo(nombre);
        let m = gestor(&e);
        assert_eq!(m.direccion_de_los_puertos().await.0, None, "nunca llegaron");
        m.apuntar_llegada(false).await;
        assert_eq!(m.direccion_de_los_puertos().await.0, None, "sigue igual");
        e.pon("ip", &AHORA.to_string());
        for (que, valor) in cambios {
            e.pon(que, valor);
        }
        let (mudanza, reserva) = m.direccion_de_los_puertos().await;
        if let Some(m) = &mudanza {
            assert_eq!((m.antes, m.ahora), (Some(ANTES), AHORA));
        }
        (mudanza.map(|m| m.causa), reserva)
    }

    #[tokio::test]
    async fn si_llegaban_y_nada_ha_cambiado_se_sabe_sin_preguntar_fuera() {
        let e = Ensayo::nuevo("llegaban");
        let m = gestor(&e);
        assert!(!m.llegaban_aqui().await, "nunca llegaron");
        m.apuntar_llegada(false).await;
        assert!(m.llegaban_aqui().await);
        // Otra casa donde le toca la misma dirección, y otra dirección en la suya.
        let tarjeta = m.llegada().and_then(|s| s.tarjeta).expect("tarjeta");
        e.pon("tarjeta", "0:7:7:7:7:7");
        assert!(!m.llegaban_aqui().await);
        e.pon("tarjeta", &tarjeta);
        assert!(m.llegaban_aqui().await);
        e.pon("ip", &AHORA.to_string());
        assert!(!m.llegaban_aqui().await);
    }

    /// Lo que pasó de verdad: el Mac saltó a la red del repetidor, se presentó con otra tarjeta, y la
    /// reserva que ya tenía en el router no le tocó.
    #[tokio::test]
    async fn por_el_repetidor_se_dice_que_es_otra_red_de_la_casa() {
        let otra_tarjeta = ("propia", "0:0:5e:0:53:99");
        // Aunque la dirección la diera el repetidor: el arreglo es volver a la red principal.
        for (nombre, la_dio) in [("repetidor", "192.168.0.1"), ("reparte", "192.168.0.15")] {
            assert_eq!(
                tras(nombre, &[otra_tarjeta, ("la-dio", la_dio)]).await,
                (Some(Causa::OtraRed { en_casa: true }), None),
                "reservar esta tarjeta no serviría"
            );
        }
        // Un repetidor que hace de router, u otra casa: no se distinguen.
        for (nombre, cambio) in [
            ("otro-router", ("router", "192.168.1.1")),
            ("otra-casa", ("tarjeta", "0:7:7:7:7:7")),
            ("sin-permiso", ("tarjeta", "(incomplete)")),
        ] {
            assert_eq!(
                tras(nombre, &[otra_tarjeta, cambio]).await,
                (Some(Causa::OtraRed { en_casa: false }), None),
                "{nombre}"
            );
        }
    }

    #[tokio::test]
    async fn en_la_misma_red_se_dan_los_datos_para_reservarla() {
        let reserva = Some(Reserva {
            tarjeta: "00:00:5e:00:53:17".into(),
            ip: ANTES,
        });
        assert_eq!(
            tras("misma-red", &[]).await,
            (
                Some(Causa::OtraDireccion { intruso: None }),
                reserva.clone()
            )
        );
        let intruso = Some([192, 168, 0, 15].into());
        assert_eq!(
            tras("intruso", &[("la-dio", "192.168.0.15")]).await,
            (Some(Causa::OtraDireccion { intruso }), reserva)
        );
        let cable = [("puerto", "USB LAN"), ("propia", "0:0:5e:0:53:99")];
        let por_cable = Causa::OtraConexion {
            antes: "Wi-Fi".into(),
            ahora: "USB LAN".into(),
        };
        assert_eq!(tras("cable", &cable).await, (Some(por_cable), None));
        let oficina = [cable[0], cable[1], ("tarjeta", "0:7:7:7:7:7")];
        assert_eq!(
            tras("oficina", &oficina).await,
            (Some(Causa::OtraRed { en_casa: false }), None)
        );
    }

    #[tokio::test]
    async fn sin_haber_llegado_nunca_se_reserva_la_de_ahora() {
        let e = Ensayo::nuevo("nunca");
        let m = gestor(&e);
        let (mudanza, reserva) = m.direccion_de_los_puertos().await;
        assert_eq!((mudanza, reserva.map(|r| r.ip)), (None, Some(ANTES)));
        // Con un router que abre los puertos da igual la dirección.
        m.apuntar_llegada(false).await;
        m.apuntar_llegada(true).await;
        e.pon("ip", &AHORA.to_string());
        assert_eq!(m.direccion_de_los_puertos().await.0, None);
    }

    /// Un `arp` que falla un momento no puede borrar cómo se reconoce la casa.
    #[tokio::test]
    async fn lo_que_se_sabe_de_la_red_no_se_pierde() {
        let e = Ensayo::nuevo("sabe");
        let m = gestor(&e);
        m.apuntar_llegada(false).await;
        let buena = m.llegada().expect("apunte");
        e.pon("tarjeta", "(incomplete)");
        m.apuntar_llegada(false).await;
        assert_eq!(m.llegada(), Some(buena));
    }

    #[tokio::test]
    async fn quien_entro_antes_del_cambio_no_demuestra_nada() {
        let e = Ensayo::nuevo("entraron");
        let m = gestor(&e);
        // Todavía no ha entrado nadie, y ya consta con cuál se abrió.
        m.apuntar_entradas(false).await;
        assert!(m.llegada().is_none());
        e.pon("ip", &AHORA.to_string());
        m.apuntar_entradas(false).await;
        let con = |mac| Sitio {
            router: [192, 168, 0, 1].into(),
            tarjeta: None,
            mac,
            propia: None,
            puerto: None,
        };
        assert!(m.entraron_con(&con(ANTES)));
        assert!(!m.entraron_con(&con(AHORA)), "cambió con la app abierta");
        let otra_vez = gestor(&e);
        otra_vez.apuntar_entradas(false).await;
        assert!(otra_vez.entraron_con(&con(AHORA)), "ya abrió con ella");
    }
}
