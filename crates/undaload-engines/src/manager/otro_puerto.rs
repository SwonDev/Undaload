//! El puerto de este Mac lo tiene en el router otro aparato de la casa, que puede ser otro Mac con Undaload. No se le
//! quita: se busca uno que el router sí dé, y este Mac se queda con él.

use std::sync::PoisonError;
use std::time::Duration;

use super::{EngineManager, RedElegida};
use crate::Result;
use crate::amuled::{self, PuertosAmule};
use crate::puertos::{self, Diagnostico, Mapeo, Problema, Protocolo};

/// Cuántos se prueban. Son al azar entre miles: si a la tercera tampoco, no es que estén cogidos.
const OTROS: usize = 3;
/// eD2k se para para cambiar de puerto. Con un router que un día da uno y al otro no, estaría siempre parándose.
const ENTRE_CAMBIOS: Duration = Duration::from_secs(30 * 60);

fn de_torrents(puerto: u16) -> Vec<(u16, Protocolo)> {
    vec![(puerto, Protocolo::Tcp), (puerto, Protocolo::Udp)]
}

/// Los tres de eD2k.
pub(super) fn de_ed2k(p: PuertosAmule) -> Vec<(u16, Protocolo)> {
    vec![
        (p.tcp, Protocolo::Tcp),
        (p.udp, Protocolo::Udp),
        (p.tcp_mas_3, Protocolo::Udp),
    ]
}

impl EngineManager {
    /// Abre en el router el puerto de los torrents, y dice cuáles ha pedido. Si lo tiene otro aparato pide otro, y los
    /// torrents se pasan a él cuando el router ya lo ha dado: se paran un momento, y solo si sirve de algo.
    ///
    /// `moverse`: se cambia también si el router solo dice que está cogido y no por quién. Puede ser por la regla que
    /// puso aquí la persona, y entonces hay que quedarse.
    pub async fn abrir_los_de_torrents(
        &self,
        moverse: bool,
    ) -> (Vec<(u16, Protocolo)>, Diagnostico, Option<Mapeo>) {
        let Some(suyo) = self.puerto_escucha() else {
            let (diagnostico, mapeo) = puertos::abrir(&self.inner.apuntes_router, &[]).await;
            return (Vec::new(), diagnostico, mapeo);
        };
        let pedidos = de_torrents(suyo);
        let (diagnostico, mapeo) = puertos::abrir(&self.inner.apuntes_router, &pedidos).await;
        if self.hay_que_cambiar(&diagnostico, moverse).await
            && let Some(nuevo) = self.pasar_a_otro(suyo).await
        {
            return nuevo;
        }
        (pedidos, diagnostico, mapeo)
    }

    async fn hay_que_cambiar(&self, d: &Diagnostico, moverse: bool) -> bool {
        match d.problema {
            Some(Problema::Ocupado { consta }) => consta || moverse && !self.llegaban_aqui().await,
            _ => false,
        }
    }

    async fn pasar_a_otro(
        &self,
        viejo: u16,
    ) -> Option<(Vec<(u16, Protocolo)>, Diagnostico, Option<Mapeo>)> {
        for _ in 0..OTROS {
            let nuevo = puertos::uno_libre()?;
            let pedidos = de_torrents(nuevo);
            let (diagnostico, mapeo) = puertos::abrir(&self.inner.apuntes_router, &pedidos).await;
            let Some(mapeo) = mapeo else {
                if matches!(diagnostico.problema, Some(Problema::Ocupado { .. })) {
                    continue;
                }
                return None;
            };
            let antes = self.red_elegida();
            let red = RedElegida {
                puerto: nuevo,
                ..antes
            };
            let hecho = self.cambiar_red(red).await;
            if hecho.is_ok() && self.puerto_escucha() == Some(nuevo) {
                undaload_sistema::diario::anotar(
                    "puertos",
                    format!(
                        "el {viejo} es de otro aparato en el router: los torrents pasan al {nuevo}"
                    ),
                );
                *self.mudado() = Some((viejo, nuevo));
                return Some((pedidos, diagnostico, Some(mapeo)));
            }
            mapeo.cerrar().await;
            match hecho {
                // Se lo ha quedado otra app justo ahora.
                Ok(_) => {
                    let _ = self.cambiar_red(antes).await;
                }
                Err(e) => undaload_sistema::diario::anotar("puertos", e),
            }
            return None;
        }
        None
    }

    /// En la página del router, `ocupado` es de otro aparato. Quien lo usara aquí pasa a otro, sin preguntar al router, que
    /// solo se deja en su página. Dice cuáles cambian: el de antes y el de ahora.
    ///
    /// # Errors
    /// Si no hay ninguno libre en este Mac, o con el nuevo no arrancan.
    pub async fn dejar_ese_puerto(&self, ocupado: u16) -> Result<Vec<(u16, u16)>> {
        if self.puerto_escucha() == Some(ocupado) {
            let nuevo = puertos::uno_libre().ok_or("no hay ningún puerto libre en este Mac")?;
            let red = RedElegida {
                puerto: nuevo,
                ..self.red_elegida()
            };
            self.cambiar_red(red).await?;
            *self.mudado() = Some((ocupado, nuevo));
            return Ok(vec![(ocupado, nuevo)]);
        }
        let _turno = self.inner.ed2k_turno.lock().await;
        let (Some(config), Some(antes)) = (self.config_amule(), self.puertos_de_amule().await)
        else {
            return Ok(Vec::new());
        };
        if ![antes.tcp, antes.udp, antes.tcp_mas_3].contains(&ocupado) {
            return Ok(Vec::new());
        }
        let nuevos = PuertosAmule {
            ec: antes.ec,
            api: antes.api,
            ..amuled::elegir_puertos_libres().await?
        };
        self.no_usar_los_del_otro_amule(&config, antes).await?;
        amuled::guardar_puertos(&config, nuevos)?;
        self.detener_amule().await;
        self.activar_amule(|_| {}).await?;
        Ok(vec![
            (antes.tcp, nuevos.tcp),
            (antes.udp, nuevos.udp),
            (antes.tcp_mas_3, nuevos.tcp_mas_3),
        ])
    }

    /// Si `usados` son los del aMule que la persona tiene aparte, en esta red no se vuelven a probar.
    async fn no_usar_los_del_otro_amule(
        &self,
        config: &std::path::Path,
        usados: PuertosAmule,
    ) -> Result<()> {
        let suyos = amuled::leer_heredados(config).filter(|h| h.vale && h.tcp == usados.tcp);
        let Some(suyos) = suyos else { return Ok(()) };
        let sitio = self.inner.casa.red.sitio().await;
        amuled::guardar_heredados(
            config,
            &amuled::Heredados {
                vale: false,
                sitio,
                ..suyos
            },
        )
    }

    fn mudado(&self) -> std::sync::MutexGuard<'_, Option<(u16, u16)>> {
        self.inner
            .puerto_mudado
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// El puerto que tenían los torrents y el que tienen ahora, si se ha cambiado solo. Se dice una vez, para guardarlo.
    #[must_use]
    pub fn tomar_mudado(&self) -> Option<(u16, u16)> {
        self.mudado().take()
    }

    /// Busca otros para eD2k si los suyos los tiene otro aparato, y los guarda. Valen desde que vuelva a arrancar. Dice
    /// si los hay.
    pub(super) async fn buscar_otros_de_ed2k(
        &self,
        d: &Diagnostico,
        usados: PuertosAmule,
    ) -> Result<bool> {
        let Some(config) = self.config_amule() else {
            return Ok(false);
        };
        let hace_poco = self
            .vigia()
            .otros_puertos
            .is_some_and(|t| t.elapsed() < ENTRE_CAMBIOS);
        if hace_poco || !self.hay_que_cambiar(d, true).await {
            return Ok(false);
        }
        self.vigia().otros_puertos = Some(std::time::Instant::now());
        let propios = amuled::cargar_o_elegir_puertos(&config).await?;
        // Con los del aMule de la persona, o con otros solo por hoy, los de Undaload están sin probar.
        let sin_probar = (propios.tcp, propios.udp) != (usados.tcp, usados.udp);
        for i in 0..OTROS {
            let nuevos = if i == 0 && sin_probar {
                propios
            } else {
                PuertosAmule {
                    ec: propios.ec,
                    api: propios.api,
                    ..amuled::elegir_puertos_libres().await?
                }
            };
            let (dicho, mapeo) = puertos::abrir(&self.inner.apuntes_router, &de_ed2k(nuevos)).await;
            let Some(mapeo) = mapeo else {
                if matches!(dicho.problema, Some(Problema::Ocupado { .. })) {
                    continue;
                }
                return Ok(false);
            };
            // Al arrancar se piden otra vez, ya con quien escuche.
            mapeo.cerrar().await;
            self.no_usar_los_del_otro_amule(&config, usados).await?;
            amuled::guardar_puertos(&config, nuevos)?;
            undaload_sistema::diario::anotar(
                "puertos",
                format!(
                    "el {} es de otro aparato en el router: eD2k pasa al {}",
                    usados.tcp, nuevos.tcp
                ),
            );
            return Ok(true);
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use super::*;
    use crate::puertos::tests::{Como, Regla, regla, router_como};
    use crate::store::Store;

    const OTRO: &str = "192.0.2.9";

    fn base(cual: &str) -> std::path::PathBuf {
        let base = std::env::temp_dir().join(format!(
            "undaload-otro-puerto-{cual}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("carpeta");
        base
    }

    fn gestor(base: &std::path::Path) -> EngineManager {
        EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_rqbit_persistente(&base.join("descargas"), &base.join("sesion"))
            .con_amule_propio(&base.join("amule"))
    }

    fn suyos_de(tabla: &std::sync::Mutex<Vec<Regla>>, quien: &str) -> Vec<String> {
        let tabla = tabla.lock().expect("lock");
        let suyas = tabla.iter().filter(|r| r.2 == quien);
        suyas.map(|r| format!("{} {}", r.1, r.0)).collect()
    }

    /// Dos Undaload en la misma casa con el mismo puerto: el segundo se pasa a otro, lo recuerda, y el primero no nota nada.
    #[tokio::test]
    async fn el_segundo_mac_de_la_casa_usa_otro_puerto_y_se_acuerda() {
        let base = base("torrents");
        let m = gestor(&base);
        m.rqbit().await.expect("motor");
        let suyo = m.puerto_escucha().expect("escucha");
        let del_otro = ["TCP", "UDP"]
            .map(|p| regla(p, suyo, OTRO, "Undaload"))
            .to_vec();
        let (gw, _, tabla) = router_como("198.51.100.4", Como::default(), del_otro).await;
        let aqui = (Ipv4Addr::LOCALHOST.into(), Ipv4Addr::LOCALHOST.into());
        m.apuntes_del_router().con_router((aqui, gw));

        let (pedidos, diagnostico, mapeo) = m.abrir_los_de_torrents(false).await;
        let nuevo = m.puerto_escucha().expect("escucha");
        assert_ne!(nuevo, suyo);
        assert_eq!(pedidos, de_torrents(nuevo));
        assert_eq!(diagnostico.abiertos, pedidos);
        assert_eq!(m.red_elegida().puerto, nuevo);
        assert_eq!(
            suyos_de(&tabla, OTRO),
            [format!("{suyo} TCP"), format!("{suyo} UDP")]
        );
        let mios = [format!("{nuevo} TCP"), format!("{nuevo} UDP")];
        assert_eq!(suyos_de(&tabla, "127.0.0.1"), mios);
        // Se dice una vez, para guardarlo, y a la siguiente sigue en él.
        assert_eq!(
            (m.tomar_mudado(), m.tomar_mudado()),
            (Some((suyo, nuevo)), None)
        );
        mapeo.expect("abierto").cerrar().await;
        let (_, _, mapeo) = m.abrir_los_de_torrents(false).await;
        assert_eq!((m.puerto_escucha(), m.tomar_mudado()), (Some(nuevo), None));
        mapeo.expect("abierto").cerrar().await;
        assert_eq!(suyos_de(&tabla, OTRO).len(), 2);
        m.cerrar().await;
        let _ = std::fs::remove_dir_all(base);
    }

    /// El router se niega y no dice por quién: puede ser la regla que acaba de poner la persona, y solo se cambia si no ha
    /// sido ella quien lo pide.
    #[tokio::test]
    async fn sin_saber_de_quien_es_no_se_cambia_a_quien_lo_comprueba() {
        let base = base("sin-saber");
        let m = gestor(&base);
        m.rqbit().await.expect("motor");
        let suyo = m.puerto_escucha().expect("escucha");
        let como = Como {
            se_niega: true,
            callado: true,
            ..Como::default()
        };
        let hay = vec![regla("TCP", suyo, OTRO, "Undaload")];
        let (gw, _, tabla) = router_como("198.51.100.4", como, hay.clone()).await;
        let aqui = (Ipv4Addr::LOCALHOST.into(), Ipv4Addr::LOCALHOST.into());
        m.apuntes_del_router().con_router((aqui, gw));
        let (_, diagnostico, mapeo) = m.abrir_los_de_torrents(false).await;
        assert!(mapeo.is_none());
        assert_eq!(
            diagnostico.problema,
            Some(Problema::Ocupado { consta: false })
        );
        assert_eq!((m.puerto_escucha(), m.tomar_mudado()), (Some(suyo), None));
        assert_eq!(*tabla.lock().expect("lock"), hay);

        let (_, _, mapeo) = m.abrir_los_de_torrents(true).await;
        assert_ne!(m.puerto_escucha(), Some(suyo));
        mapeo.expect("abierto").cerrar().await;
        assert_eq!(*tabla.lock().expect("lock"), hay);
        m.cerrar().await;
        let _ = std::fs::remove_dir_all(base);
    }

    /// Los dos Mac tienen un aMule con los mismos puertos: el segundo deja esos y sigue con los propios, que quedan
    /// guardados. Si también son de otro, con unos nuevos.
    #[tokio::test]
    async fn ed2k_se_pasa_a_otros_y_se_acuerda() {
        let base = base("ed2k");
        let mut m = gestor(&base);
        // La red de la casa se mira con un «ping»: que sea de mentira.
        let casa = crate::direccion::tests::Ensayo::nuevo("otro-puerto-ed2k");
        m.editar_interno(|i| i.casa.red = casa.red.clone());
        let config = m.config_amule().expect("config");
        std::fs::create_dir_all(&config).expect("carpeta");
        let propios = amuled::cargar_o_elegir_puertos(&config)
            .await
            .expect("propios");
        let usados = PuertosAmule {
            tcp: 14_662,
            udp: 14_672,
            tcp_mas_3: 14_665,
            ..propios
        };
        let heredados = amuled::Heredados {
            tcp: usados.tcp,
            udp: usados.udp,
            vale: true,
            sitio: None,
        };
        amuled::guardar_heredados(&config, &heredados).expect("heredados");
        let hay = vec![regla("UDP", propios.udp, OTRO, "Undaload")];
        let (gw, _, tabla) = router_como("198.51.100.4", Como::default(), hay.clone()).await;
        let aqui = (Ipv4Addr::LOCALHOST.into(), Ipv4Addr::LOCALHOST.into());
        m.apuntes_del_router().con_router((aqui, gw));
        let d = Diagnostico {
            problema: Some(Problema::Ocupado { consta: true }),
            ..Diagnostico::default()
        };
        assert!(m.buscar_otros_de_ed2k(&d, usados).await.expect("busca"));
        let ahora = amuled::cargar_o_elegir_puertos(&config)
            .await
            .expect("ahora");
        assert_ne!((ahora.tcp, ahora.udp), (propios.tcp, propios.udp));
        assert_ne!(ahora.tcp, usados.tcp);
        assert!(amuled::leer_heredados(&config).is_none_or(|h| !h.vale));
        assert_eq!(*tabla.lock().expect("lock"), hay, "los prueba y los cierra");
        // eD2k no se para otra vez enseguida, ni por lo que no es un puerto cogido.
        assert!(!m.buscar_otros_de_ed2k(&d, ahora).await.expect("espera"));
        m.vigia().otros_puertos = None;
        let otro = Diagnostico {
            problema: Some(Problema::RouterNoAdmite),
            ..Diagnostico::default()
        };
        assert!(!m.buscar_otros_de_ed2k(&otro, ahora).await.expect("no toca"));
        let _ = std::fs::remove_dir_all(base);
    }
}
