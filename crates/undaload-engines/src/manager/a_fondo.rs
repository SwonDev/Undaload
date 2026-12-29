//! Lo que pide quien quiere decidir más de una descarga: el orden de las piezas, cuánto se comparte, sus
//! rastreadores, su `.torrent`, con quién no se habla, y la prioridad y la nota en eD2k.

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::EngineManager;
use crate::Result;
use crate::amuled;
use crate::detalle::Prioridad;
use crate::engine::{EngineKind, EstadoDescarga, Transferencia};
use crate::rqbit::RqbitEngine;

/// Compartiendo lo justo, a cuántos se les envía a la vez.
const PUESTOS_JUSTOS: usize = 4;
/// Compartiendo lo justo, cuánto se espera a que alguien pida algo de lo terminado.
const SIN_PEDIDOS: Duration = Duration::from_secs(60 * 60);
const SIN_ED2K: &str = "eD2k no está en marcha";
/// Lo que cabe en un comentario de eD2k.
pub const LETRAS_DE_NOTA: usize = 50;

/// Lo que la persona elige de la red de sus torrents.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RedElegida {
    /// Por dónde llegan los demás. Cero, el que haya.
    pub puerto: u16,
    /// Conexiones de cada torrent. Nada, las que ponga el motor.
    pub conexiones_por_torrent: Option<usize>,
    /// Conexiones entre todos.
    pub conexiones_totales: Option<usize>,
    /// Por I2P.
    pub i2p: bool,
}

/// Cuánto se comparte de lo que no tiene una regla suya.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Reparto {
    /// A pocos a la vez, sin salir a buscar a nadie, y lo que nadie pide deja de compartirse.
    LoJusto,
    /// A quien lo pida.
    #[default]
    Normal,
    /// Además, lo propio que aún nadie más tiene entero se reparte dando a cada uno una parte distinta, que
    /// es como antes llega a haber otra copia.
    TodoLoPosible,
}

/// Lo que se recuerda de esto mientras la app está abierta.
#[derive(Default)]
pub(super) struct AFondo {
    reparto: Mutex<Reparto>,
    /// Lo subido de cada terminada la última vez que cambió, y cuándo fue.
    ultimo_pedido: Mutex<HashMap<String, (u64, Instant)>>,
    vetados: Mutex<HashSet<IpAddr>>,
}

fn candado<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// El `.torrent` de una descarga, para guardarlo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TorrentSuelto {
    pub bytes: Vec<u8>,
    /// Con qué nombre se propone.
    pub nombre: String,
    /// Lleva la clave de la persona en un rastreador: dárselo a otro es darle su cuenta.
    pub con_clave: bool,
}

impl EngineManager {
    /// Pide las piezas de un torrent de la primera a la última, o las que menos se encuentran antes, que es lo
    /// normal. Se recuerda.
    ///
    /// # Errors
    /// Si no es un torrent de Undaload o no se puede guardar.
    pub async fn bajar_en_orden(&self, infohash: &str, si: bool) -> Result<()> {
        let motor = self.propio(infohash).await?;
        self.inner.store.guardar_en_orden(infohash, si)?;
        motor.en_orden(infohash, si)
    }

    /// Cambia cuánto se comparte de lo que no tiene regla propia.
    pub fn fijar_reparto(&self, reparto: Reparto) {
        *candado(&self.inner.a_fondo.reparto) = reparto;
        candado(&self.inner.a_fondo.ultimo_pedido).clear();
        if let Some(motor) = self.rqbit_actual() {
            motor.repartir(self.puestos());
        }
    }

    fn puestos(&self) -> Option<usize> {
        (*candado(&self.inner.a_fondo.reparto) == Reparto::LoJusto).then_some(PUESTOS_JUSTOS)
    }

    /// Que a la gente se la conozca solo por los rastreadores, o como siempre. Los torrents se paran un momento
    /// y siguen: la sesión no lo cambia en marcha.
    ///
    /// # Errors
    /// Si la sesión no puede volver a abrirse.
    pub async fn fijar_solo_rastreadores(&self, si: bool) -> Result<()> {
        {
            let mut red = candado(&self.inner.rqbit_red);
            if red.solo_rastreadores == si {
                return Ok(());
            }
            red.solo_rastreadores = si;
        }
        let _turno = self.inner.reparacion.lock().await;
        self.reiniciar_rqbit().await
    }

    /// Pone en marcha lo que ha cambiado de la red de los torrents. Se paran un momento y siguen, sin volver a abrir la app.
    /// Dice si el puerto es otro: el del router hay que abrirlo otra vez. Si con lo nuevo no arrancan, vuelve a lo que había.
    ///
    /// # Errors
    /// Si la sesión no puede volver a abrirse. Con qué se ha quedado lo dice [`Self::red_elegida`].
    pub async fn cambiar_red(&self, nueva: RedElegida) -> Result<bool> {
        let _turno = self.inner.reparacion.lock().await;
        let iba = self.rqbit_actual().is_some();
        let antes = self.red_elegida();
        // Sin elegir puerto vale el que haya.
        let nueva = RedElegida {
            puerto: if nueva.puerto == 0 {
                antes.puerto
            } else {
                nueva.puerto
            },
            ..nueva
        };
        if nueva == antes {
            return Ok(false);
        }
        // Solo lo suyo: por dónde sale puede cambiar mientras tanto, y eso no se pisa.
        self.poner_red(nueva);
        if let Err(e) = self.reiniciar_rqbit().await {
            // Si no iban, no hay a qué volver: arrancarán con lo nuevo en cuanto puedan.
            if iba {
                self.poner_red(antes);
                if let Err(otra) = self.reiniciar_rqbit().await {
                    undaload_sistema::diario::anotar("torrents", otra);
                }
            }
            return Err(e);
        }
        if antes.i2p && !nueva.i2p {
            self.quitar_i2p().await;
        }
        Ok(nueva.puerto != antes.puerto)
    }

    /// Lo que hay puesto de lo que elige la persona.
    #[must_use]
    pub fn red_elegida(&self) -> RedElegida {
        let red = candado(&self.inner.rqbit_red);
        RedElegida {
            puerto: red.puerto,
            conexiones_por_torrent: red.conexiones_por_torrent,
            conexiones_totales: red.conexiones_totales,
            i2p: red.i2p,
        }
    }

    fn poner_red(&self, cual: RedElegida) {
        let mut red = candado(&self.inner.rqbit_red);
        red.puerto = cual.puerto;
        red.conexiones_por_torrent = cual.conexiones_por_torrent;
        red.conexiones_totales = cual.conexiones_totales;
        red.i2p = cual.i2p;
    }

    /// Si otra app ocupaba el puerto elegido y ya lo ha soltado, vuelve a él. Dice si ha hecho falta.
    ///
    /// # Errors
    /// Si la sesión no puede volver a abrirse.
    pub async fn recuperar_puerto(&self) -> Result<bool> {
        let suyo = candado(&self.inner.rqbit_red).puerto;
        let _turno = self.inner.reparacion.lock().await;
        let en_otro = self.puerto_escucha().is_some_and(|p| p != suyo);
        let libre = || std::net::TcpListener::bind((crate::rqbit::anfitrion(), suyo)).is_ok();
        if suyo == 0 || !en_otro || !libre() {
            return Ok(false);
        }
        self.reiniciar_rqbit().await?;
        Ok(true)
    }

    /// Lo que la sesión no recuerda entre arranques.
    pub(super) fn aplicar_a_fondo(&self, motor: &RqbitEngine) {
        motor.repartir(self.puestos());
        motor.no_hablar_con(&candado(&self.inner.a_fondo.vetados));
    }

    /// ¿Se comparte lo justo y nadie ha pedido nada de ella en un rato?
    pub(super) fn nadie_la_pide(&self, fila: &Transferencia, ahora: Instant) -> bool {
        if *candado(&self.inner.a_fondo.reparto) != Reparto::LoJusto {
            return false;
        }
        let subido = fila.subido.unwrap_or_default();
        let mut pedidos = candado(&self.inner.a_fondo.ultimo_pedido);
        let (cuanto, cuando) = pedidos
            .entry(fila.infohash.clone())
            .or_insert((subido, ahora));
        if *cuanto != subido {
            (*cuanto, *cuando) = (subido, ahora);
        }
        ahora.saturating_duration_since(*cuando) >= SIN_PEDIDOS
    }

    /// Lo propio que aún no tiene nadie más entero se reparte por partes distintas. En cuanto hay otra copia
    /// deja de hacerse: con dos ya va más despacio que lo normal.
    pub(super) fn repasar_supersiembra(&self, filas: &[Transferencia]) {
        let Some(motor) = self.rqbit_actual() else {
            return;
        };
        let todo = *candado(&self.inner.a_fondo.reparto) == Reparto::TodoLoPosible;
        let terminadas = filas
            .iter()
            .filter(|f| f.motor == EngineKind::Rqbit && f.estado == EstadoDescarga::Completada);
        for f in terminadas {
            let propia = || {
                self.inner
                    .store
                    .es_compartido_propio(&f.infohash)
                    .unwrap_or(false)
            };
            motor.supersembrar(&f.infohash, || todo && propia());
        }
    }

    /// Pregunta ya a los rastreadores de un torrent, sin esperar a que les toque.
    ///
    /// # Errors
    /// Si no es un torrent de Undaload o está parado.
    pub async fn preguntar_otra_vez(&self, infohash: &str) -> Result<()> {
        self.propio(infohash).await?.preguntar_ya(infohash)
    }

    /// Quita los rastreadores que un torrent tiene en `servidor`. La lista pública no los devuelve.
    ///
    /// # Errors
    /// Si no es un torrent de Undaload, es privado y se quedaría sin ninguno, o no se puede guardar.
    pub async fn quitar_rastreador(&self, infohash: &str, servidor: &str) -> Result<()> {
        let motor = self.propio(infohash).await?;
        let (suyos, privado) = motor.rastreadores_de(infohash)?;
        let (sobran, quedan): (Vec<String>, Vec<String>) = suyos
            .into_iter()
            .partition(|u| servidor_de(u).as_deref() == Some(servidor));
        if sobran.is_empty() {
            return Err("ese rastreador ya no está".into());
        }
        if privado && quedan.is_empty() {
            return Err("un torrent privado no encuentra a nadie sin su rastreador".into());
        }
        if quedan.is_empty() && crate::rastreadores::solo_i2p(&sobran) {
            // Sin ninguno se buscaría por la red normal, con la dirección a la vista.
            return Err(
                "este torrent va solo por I2P y no encuentra a nadie sin su rastreador".into(),
            );
        }
        let ajustes = self.inner.store.ajustes_torrent(infohash)?;
        let mut quitados = ajustes.quitados;
        quitados.extend(
            sobran
                .iter()
                .filter(|u| !quitados.contains(u))
                .cloned()
                .collect::<Vec<_>>(),
        );
        self.inner.store.guardar_quitados(infohash, &quitados)?;
        motor.retirar_rastreadores(infohash, &sobran).await?;
        let publicos: Vec<String> = ajustes
            .publicos
            .into_iter()
            .filter(|p| !sobran.contains(p))
            .collect();
        self.inner.store.guardar_publicos(infohash, &publicos)
    }

    /// Suma a un torrent que ya estaba los rastreadores con los que se ha vuelto a añadir. Dice cuántos no
    /// tenía.
    pub(super) async fn sumar_los_suyos(
        &self,
        motor: &RqbitEngine,
        id: &str,
        suyos: &[String],
    ) -> usize {
        if self.interfaz_vpn().is_some() || suyos.is_empty() {
            return 0;
        }
        let quitados = self
            .inner
            .store
            .ajustes_torrent(id)
            .map(|a| a.quitados)
            .unwrap_or_default();
        let nuevos: Vec<String> = crate::rastreadores::leer(&suyos.join("\n"))
            .into_iter()
            .filter(|u| !quitados.contains(u))
            .collect();
        // A uno privado no se le suma ninguno, y sin ellos sigue como iba.
        motor
            .anadir_rastreadores(id, &nuevos)
            .await
            .unwrap_or_default()
    }

    /// Se ha pedido otra vez uno que ya está: los rastreadores que traiga y no tenga se le suman, que por ellos puede
    /// llegar más gente. Devuelve cuántos. A uno privado no se le suma ninguno, ni a los que salen por una VPN.
    async fn sumar_rastreadores(&self, id: &str, suyos: &[String]) -> usize {
        if suyos.is_empty() || self.interfaz_vpn().is_some() {
            return 0;
        }
        match self.propio(id).await {
            Ok(motor) => self.sumar_los_suyos(&motor, id, suyos).await,
            Err(_) => 0,
        }
    }

    /// Lo mismo, con un magnet que se ha vuelto a pedir.
    pub async fn sumar_los_del_magnet(&self, magnet: &str) -> usize {
        let Some(id) = crate::engine::magnet_infohash(magnet) else {
            return 0;
        };
        let suyos = crate::engine::magnet_rastreadores(magnet);
        self.sumar_rastreadores(&id, &suyos).await
    }

    /// Lo mismo, con un `.torrent`.
    pub async fn sumar_los_del_torrent(&self, mirado: &super::TorrentMirado) -> usize {
        self.sumar_rastreadores(&mirado.infohash, &mirado.rastreadores())
            .await
    }

    /// El `.torrent` de una descarga, con los rastreadores que venían y los que ha puesto la persona, y sin los
    /// públicos que añadió la app.
    ///
    /// # Errors
    /// Si no es un torrent de Undaload o aún no se sabe lo que trae.
    pub async fn torrent_suelto(&self, infohash: &str) -> Result<TorrentSuelto> {
        let motor = self.propio(infohash).await?;
        let ajustes = self.inner.store.ajustes_torrent(infohash)?;
        let (bytes, _, _) = motor.para_copia(infohash, &ajustes.publicos)?;
        let con_clave = super::copia::lleva_clave(&bytes);
        let nombre = motor
            .nombre_original(infohash)
            .unwrap_or_else(|| infohash.to_owned());
        Ok(TorrentSuelto {
            nombre: format!("{}.torrent", nombre.replace(['/', ':'], "-")),
            bytes,
            con_clave,
        })
    }

    /// No se vuelve a hablar con quien esté en `direccion` hasta que se cierre la app, en ningún torrent: su
    /// dirección mañana puede ser de otro.
    ///
    /// # Errors
    /// Si no es la dirección de nadie.
    pub fn no_hablar_con(&self, direccion: &str) -> Result<IpAddr> {
        let ip = direccion
            .parse::<SocketAddr>()
            .map(|d| d.ip())
            .or_else(|_| direccion.parse())
            .map_err(|_| "esa persona no tiene una dirección que se pueda apuntar")?;
        candado(&self.inner.a_fondo.vetados).insert(ip.to_canonical());
        self.repasar_vetados();
        Ok(ip)
    }

    /// Vuelve a hablar con ella.
    pub fn volver_a_hablar_con(&self, ip: IpAddr) {
        candado(&self.inner.a_fondo.vetados).remove(&ip.to_canonical());
        self.repasar_vetados();
    }

    fn repasar_vetados(&self) {
        if let Some(motor) = self.rqbit_actual() {
            motor.no_hablar_con(&candado(&self.inner.a_fondo.vetados));
        }
    }

    /// Cambia cuándo se atiende una de eD2k frente a las demás de esa red.
    ///
    /// # Errors
    /// Si no es de eD2k o aMule no contesta.
    pub async fn priorizar_en_ed2k(&self, hash: &str, prioridad: Prioridad) -> Result<()> {
        self.solo_de_ed2k(hash).await?;
        self.amule_cliente().await?.priorizar(hash, prioridad).await
    }

    /// Dice en eD2k qué te ha parecido un archivo: nota de 1, falso o roto, a 5, y un comentario corto. Con 0 y
    /// sin comentario se retira. Lo ve quien lo busque.
    ///
    /// # Errors
    /// Si no es de eD2k, aún no compartes nada de él o aMule no contesta.
    pub async fn opinar(&self, hash: &str, nota: u8, comentario: &str) -> Result<()> {
        self.solo_de_ed2k(hash).await?;
        let limpio: String = comentario
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .take(LETRAS_DE_NOTA)
            .collect();
        self.amule_cliente()
            .await?
            .opinar(hash, nota.min(5), limpio.trim())
            .await
    }

    async fn solo_de_ed2k(&self, hash: &str) -> Result<()> {
        if self.motor_de(hash).await? == EngineKind::Amule {
            return Ok(());
        }
        Err("eso solo se puede con lo de eD2k".into())
    }

    /// Las carpetas de la persona que se comparten en eD2k.
    #[must_use]
    pub fn carpetas_en_ed2k(&self) -> Vec<PathBuf> {
        self.config_amule()
            .map(|config| amuled::carpetas_mias(&config))
            .unwrap_or_default()
    }

    /// Comparte en eD2k lo que hay en una carpeta de la persona, sin copiarlo ni moverlo. De lo que haya en
    /// sus subcarpetas, nada. Se recuerda.
    ///
    /// # Errors
    /// Si no es una carpeta suya que se pueda compartir, eD2k está apagado o no lo admite.
    pub async fn compartir_carpeta_en_ed2k(&self, carpeta: &Path) -> Result<PathBuf> {
        let carpeta = carpeta
            .canonicalize()
            .map_err(|_| "esa carpeta ya no está")?;
        if let Some(no) = no_se_comparte(&carpeta) {
            return Err(no.into());
        }
        let config = self.config_amule().ok_or(SIN_ED2K)?;
        self.despertar_ed2k().await?;
        let _de_una_en_una = self.inner.ed2k_carpetas.lock().await;
        let antes = amuled::carpetas_mias(&config);
        if antes.contains(&carpeta) {
            return Ok(carpeta);
        }
        // Que esté en marcha se mira antes de apuntar nada.
        self.amule_cliente().await?;
        let mut todas = antes.clone();
        todas.push(carpeta.clone());
        amuled::guardar_carpetas_mias(&config, &todas)?;
        let hecho = async {
            if self.inner.amule_propio.lock().await.is_some() {
                // Encerrado como está, no puede leerla: los permisos se le dan al arrancar.
                let _turno = self.inner.ed2k_turno.lock().await;
                self.detener_amule().await;
                self.activar_amule(|_| {}).await?;
            }
            let cliente = self.amule_cliente().await?;
            cliente.compartir_carpeta(&carpeta, false).await
        };
        if let Err(e) = hecho.await {
            amuled::guardar_carpetas_mias(&config, &antes)?;
            return Err(e);
        }
        Ok(carpeta)
    }

    /// Deja de compartir una carpeta en eD2k. Sus archivos no se tocan.
    ///
    /// # Errors
    /// Si aMule no contesta o no se puede guardar.
    pub async fn soltar_carpeta_de_ed2k(&self, carpeta: &Path) -> Result<()> {
        let config = self.config_amule().ok_or(SIN_ED2K)?;
        let _de_una_en_una = self.inner.ed2k_carpetas.lock().await;
        let cliente = self.amule_cliente().await?;
        cliente.dejar_de_compartir_carpeta(carpeta).await?;
        // Desde el próximo arranque ni siquiera puede leerla.
        let mut todas = amuled::carpetas_mias(&config);
        todas.retain(|c| c != carpeta);
        amuled::guardar_carpetas_mias(&config, &todas)
    }
}

/// Por qué una carpeta no se puede compartir entera con desconocidos.
pub(super) fn no_se_comparte(carpeta: &Path) -> Option<&'static str> {
    // Por dónde se llega no cambia qué carpeta es.
    let Some(carpeta) = carpeta.canonicalize().ok().filter(|c| c.is_dir()) else {
        return Some("eso no es una carpeta");
    };
    let casa = std::env::var_os("HOME").and_then(|c| PathBuf::from(c).canonicalize().ok());
    if carpeta.parent().is_none() || casa.as_deref().is_some_and(|c| c.starts_with(&carpeta)) {
        return Some(
            "ahí está todo lo tuyo: elige una carpeta que tenga solo lo que quieras compartir",
        );
    }
    let dentro_de_casa = casa.as_deref().and_then(|c| carpeta.strip_prefix(c).ok());
    let privada = dentro_de_casa.is_some_and(|d| {
        d.components().any(|c| {
            let c = c.as_os_str().to_string_lossy();
            c == "Library" || c.starts_with('.')
        })
    });
    privada.then_some("ahí guardan sus datos macOS y tus apps: no se puede compartir")
}

fn servidor_de(url: &str) -> Option<String> {
    reqwest::Url::parse(url).ok()?.host_str().map(str::to_owned)
}

#[cfg(test)]
mod tests;
