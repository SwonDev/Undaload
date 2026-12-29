//! Los servidores eD2k y la búsqueda: en todos ellos a la vez, en el conectado y en Kad.

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, SocketAddrV4};
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use futures_util::future::join_all;
use tokio::task::JoinHandle;
use undaload_sources::net::HttpTransport;

use super::EngineManager;
use super::categorias::retirar_si_vacia;
use super::llegada::CARPETA_ED2K;
use crate::Result;
use crate::amule::kad::Forma;
use crate::amule::{
    AmlueapiClient, Donde, Id, Kad, OrdenEd2k, RedEd2k, ResultadoEd2k, TOPE_KAD, Visto,
    direccion_de_servidor,
};
use crate::amuled;
use crate::ed2k::servidores::{self, PuestaAlDia, Sondeado};
use crate::ed2k::{Contador, Cosecha, POR_MENSAJE, Pregunta, Tipo, por_tor, preguntar};
use crate::engine::{EngineKind, EstadoDescarga};
use crate::por_tor::{Ahora, Tor};

/// Tiempo que el servidor y Kad tienen para conectar antes de buscar sin ellos.
const ESPERA_CONEXION: Duration = Duration::from_secs(30);
/// Entre dos búsquedas en el servidor conectado. Con cinco en cinco segundos, echa a quien las hace.
const TURNO_SERVIDOR: Duration = Duration::from_secs(3);
/// Lo que se espera antes de preguntar cuánta gente tiene un archivo: casi siempre lo dice otro servidor.
const ANTES_DE_CONTAR: Duration = Duration::from_secs(2);
const ENTRE_CUENTAS: Duration = Duration::from_millis(400);
/// Archivos por los que se pregunta en una búsqueda, como mucho.
const MAX_CONTADOS: usize = 1000;
/// Por cuántas palabras se pregunta en Kad a la vez.
const PALABRAS_KAD: usize = 2;
/// Cada nodo de Kad contesta tres veces por minuto a la misma palabra: la primera y dos más.
const CLASES_KAD: usize = 2;
/// Cada cuánto se contrastan las listas con la app abierta.
const RENOVAR: Duration = Duration::from_secs(12 * 3600);
/// Lo que se espera entre un intento de ID alta y el siguiente mientras no la haya.
const ESPERAS: [Duration; 5] = [
    Duration::from_secs(3 * 60),
    Duration::from_secs(10 * 60),
    Duration::from_secs(30 * 60),
    Duration::from_secs(2 * 3600),
    Duration::from_secs(6 * 3600),
];
/// Sin entrar en ningún sitio durante esto, se mira si la red filtra, y cada cuánto se vuelve a mirar.
const SIN_ENTRAR: Duration = Duration::from_secs(3 * 60);
const MIRAR_FILTRO: Duration = Duration::from_secs(10 * 60);
/// Kad desconectado más de esto necesita gente nueva por la que empezar.
const KAD_PERDIDO: Duration = Duration::from_secs(4 * 60);

/// Lo que se espera a Tor en una búsqueda privada. La que se deja por otra se corta antes.
const ESPERA_TOR: Duration = Duration::from_secs(30 * 60);
const SIN_TOR: &str = "Tor no está, y eD2k espera a que vuelva";

/// Por dónde ha ido una búsqueda privada en eD2k.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Por {
    /// Solo a los servidores: Kad no puede.
    Tor,
    /// Tor no podía y ya se había avisado: como siempre, con Kad.
    LaNormal,
}

/// Lo que se va sabiendo de eD2k con la app abierta.
#[derive(Default)]
pub(super) struct Vigia {
    /// Los servidores, de mejor a peor.
    pub(super) servidores: Vec<Sondeado>,
    contrastados: Option<Instant>,
    /// La última búsqueda en el servidor conectado.
    buscado: Option<Instant>,
    /// El último intento de ID alta y cuántos van sin conseguirla.
    intento: Option<Instant>,
    intentos: usize,
    kad_perdido: Option<Instant>,
    /// La última vez que se buscaron otros puertos, porque los suyos los tenía otro aparato en el router.
    pub(super) otros_puertos: Option<Instant>,
    /// Ni en un servidor ni en Kad, desde cuándo.
    sin_entrar: Option<Instant>,
    /// La última vez que se miró si esta red filtra.
    mirado: Option<Instant>,
    /// Esta red deja pasar la web y no el P2P.
    pub(super) filtrada: bool,
    /// Lo que encontraría en la red, dicho por la prueba.
    #[cfg(test)]
    pub(super) simulada: Option<PuestaAlDia>,
    /// Una prueba en vivo, pedida a propósito.
    #[cfg(test)]
    pub(super) en_vivo: bool,
}

/// Lo que se le dice a la persona cuando su red filtra: qué pasa y dónde mirar.
pub const RED_FILTRADA: &str = "La web funciona, pero esta red no deja pasar eD2k y puede que tampoco los \
     torrents. Mira en el router si hay un filtro, un control parental o una regla para este Mac; en un \
     trabajo, un hotel o una residencia suele ser a propósito";

impl Vigia {
    pub(super) fn estrenar(&mut self, servidores: Vec<Sondeado>) {
        *self = Self {
            servidores,
            contrastados: Some(Instant::now()),
            buscado: self.buscado,
            otros_puertos: self.otros_puertos,
            ..Self::default()
        };
    }

    /// Hay ID alta, o se acaba de mirar que no.
    pub(super) fn anotar_id(&mut self, alta: bool) {
        self.intento = Some(Instant::now());
        self.intentos = if alta { 0 } else { self.intentos + 1 };
    }

    /// ¿Toca volver a intentar la ID alta?
    fn toca(&self, ahora: Instant) -> bool {
        let espera = ESPERAS[self.intentos.min(ESPERAS.len() - 1)];
        self.intento.is_none_or(|t| ahora - t >= espera)
    }
}

/// En qué disco está, o estaría si aún no existe.
fn disco_de(carpeta: &Path) -> Option<u64> {
    let hay = carpeta.ancestors().find_map(|c| c.metadata().ok());
    hay.map(|m| m.dev())
}

impl EngineManager {
    pub(super) fn vigia(&self) -> std::sync::MutexGuard<'_, Vigia> {
        self.inner
            .ed2k_vigia
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// La carpeta y la categoría de aMule para lo que la persona quiere en `destino`.
    ///
    /// aMule comparte entera la carpeta de cada categoría. Por eso va en una propia, dentro de la elegida:
    /// en ella publicaría también lo que haya de torrents, de la web o de la persona.
    pub(super) async fn donde_acaba_en_ed2k(
        &self,
        destino: Option<&Path>,
    ) -> Result<(Option<PathBuf>, u64)> {
        let (carpeta, categoria) = self.carpeta_y_categoria(destino).await?;
        // En otro disco se queda: puede que aún no conste lo que va a llegar a ella.
        let general = self.carpeta_de_ed2k();
        if let Some(c) = &carpeta
            && general.is_none_or(|g| g != *c && disco_de(&g) == disco_de(c))
        {
            drop(self.sin_carpetas_vacias(vec![c.clone()]));
        }
        Ok((carpeta, categoria))
    }

    /// Lo mismo, sin recoger la carpeta que se crea para decírselo a aMule. Quien la pide la recoge cuando ya conste la
    /// descarga: antes, nadie contaría con la de su tipo y se iría con ella.
    pub(super) async fn carpeta_y_categoria(
        &self,
        destino: Option<&Path>,
    ) -> Result<(Option<PathBuf>, u64)> {
        let general = self.carpeta_general().map(|g| amuled::sin_enlaces(&g));
        let Some(elegida) = destino
            .map(amuled::sin_enlaces)
            .filter(|d| Some(d) != general.as_ref())
        else {
            return Ok((self.carpeta_de_ed2k(), 0));
        };
        let nombre = elegida.file_name().unwrap_or_default().to_string_lossy();
        // La que ya es de eD2k no lleva otra dentro.
        let carpeta = if nombre == CARPETA_ED2K {
            elegida.clone()
        } else {
            elegida.join(CARPETA_ED2K)
        };
        if Some(&carpeta) == general.map(|g| g.join(CARPETA_ED2K)).as_ref() {
            return Ok((Some(carpeta), 0));
        }
        crate::salud::crear_carpeta_segura(&carpeta).map_err(|e| {
            crate::salud::CausaFallo::clasificar_io(&e, Some(&carpeta))
                .mensaje_usuario(Some(&carpeta))
        })?;
        let _de_una_en_una = self.inner.ed2k_carpetas.lock().await;
        let propio = self.inner.amule_propio.lock().await;
        let llega = propio.as_ref().map(|a| a.llega_a(&carpeta));
        drop(propio);
        if let Some(llega) = llega
            && let Some(config) = self.config_amule()
            // También la que ya se eligió, si su disco no estaba conectado al arrancar.
            && (amuled::permitir_carpeta(&config, &carpeta)? || !llega)
        {
            // Encerrado como está, no puede escribir en ella: los permisos se le dan al arrancar.
            let _turno = self.inner.ed2k_turno.lock().await;
            self.detener_amule().await;
            self.activar_amule(|_| {}).await?;
        }
        let cliente = self.amule_cliente().await?;
        let categoria = cliente.categoria_en(&carpeta, &nombre).await?;
        Ok((Some(carpeta), categoria))
    }

    /// Quita las carpetas de eD2k en las que aún no hay nada. aMule las quiere para apuntarlas y las crea todas al
    /// arrancar; si falta al terminar algo, lo deja en la general, y de ahí se lleva a la suya, que se crea entonces.
    ///
    /// La de otro disco se queda mientras se espere algo en ella: pasar por la general sería copiarlo dos veces.
    pub(super) fn sin_carpetas_vacias(&self, carpetas: Vec<PathBuf>) -> JoinHandle<()> {
        let gestor = self.clone();
        tokio::task::spawn_blocking(move || {
            // Quien lleva algo a una de ellas tiene el turno desde antes de crearla.
            let _turno = gestor.turno_de_huellas();
            let Some(general) = gestor.carpeta_de_ed2k().map(|g| amuled::sin_enlaces(&g)) else {
                return;
            };
            let mut quitadas = carpetas;
            quitadas.retain(|c| {
                let suya = c.ends_with(CARPETA_ED2K) && amuled::sin_enlaces(c) != general;
                suya && (disco_de(c) == disco_de(&general) || !gestor.se_espera_en(c))
                    && retirar_si_vacia(c)
            });
            // La de su tipo se crea con ella: «Libros» vacía sobra igual.
            gestor.retirar_categorias_vacias(&quitadas);
        })
    }

    /// ¿Hay algo de eD2k bajando que acabará en esa carpeta? Si no se sabe, sí.
    fn se_espera_en(&self, carpeta: &Path) -> bool {
        self.inner.store.listar().map_or(true, |todas| {
            todas.iter().any(|d| {
                d.motor == EngineKind::Amule
                    && d.estado != EstadoDescarga::Completada
                    && d.ruta.as_deref().map(Path::new) == Some(carpeta)
            })
        })
    }

    /// Las que se han creado al arrancar aMule y no hacían falta.
    pub(super) fn soltar_las_vacias(&self) {
        let gestor = self.clone();
        tokio::spawn(async move {
            let Ok(cliente) = gestor.amule_cliente().await else {
                return;
            };
            let categorias = cliente.categorias().await.unwrap_or_default();
            let config = gestor.config_amule();
            let permitidas = config.map(|c| amuled::carpetas_permitidas(&c));
            let todas = categorias.into_iter().map(|(_, c)| c);
            let todas = todas.chain(permitidas.unwrap_or_default()).collect();
            drop(gestor.sin_carpetas_vacias(todas));
        });
    }

    pub(super) fn config_amule(&self) -> Option<PathBuf> {
        let carpeta = self.inner.amule_propio_carpeta.as_ref()?;
        Some(carpeta.join("config"))
    }

    /// Cómo está la red eD2k y qué servidores hay, de mejor a peor.
    pub async fn red_ed2k(&self) -> Result<RedEd2k> {
        if self.red_por_estrenar() {
            return Err("eD2k se pone en marcha con tu primera descarga".into());
        }
        self.despertar_ed2k().await?;
        let mut red = self.amule_cliente().await?.red().await?;
        let puestos: HashMap<String, usize> = self
            .vigia()
            .servidores
            .iter()
            .enumerate()
            .map(|(i, s)| (s.entrada.direccion.to_string(), i))
            .collect();
        // aMule da la gente y los archivos según va preguntando a cada uno; lo de aquí ya se sabe.
        for s in &mut red.servidores {
            let Some(i) = puestos.get(&s.direccion) else {
                continue;
            };
            if let Some(e) = self.vigia().servidores.get(*i).and_then(|s| s.estado) {
                s.usuarios = s.usuarios.max(e.usuarios.into());
                s.archivos = s.archivos.max(e.archivos.into());
            }
        }
        red.servidores
            .sort_by_key(|s| puestos.get(&s.direccion).copied().unwrap_or(usize::MAX));
        Ok(red)
    }

    /// Cumple una orden sobre la red eD2k.
    pub async fn ordenar_red_ed2k(&self, orden: &OrdenEd2k) -> Result<()> {
        let cliente = self.amule_cliente().await?;
        match orden {
            OrdenEd2k::Conectar(id) => cliente.conectar_al(*id).await?,
            OrdenEd2k::Quitar(id) => {
                let red = cliente.red().await?;
                let suya = red.servidores.iter().find(|s| s.id == *id);
                cliente.quitar_servidor(*id).await?;
                if let (Some(config), Some(direccion)) = (
                    self.config_amule(),
                    suya.and_then(|s| s.direccion.parse().ok()),
                ) {
                    servidores::quitar(&config, direccion)?;
                    self.vigia()
                        .servidores
                        .retain(|s| s.entrada.direccion != direccion);
                }
            }
            OrdenEd2k::Anadir(texto) => {
                let direccion = direccion_de_servidor(texto)
                    .ok_or("Escribe una dirección como 203.0.113.5:4242")?;
                cliente.anadir_servidor(&direccion).await?;
                if let (Some(config), Ok(direccion)) = (self.config_amule(), direccion.parse()) {
                    servidores::anadir(&config, direccion)?;
                }
            }
            OrdenEd2k::Renovar => {
                self.contrastar_servidores(&cliente).await?;
                let mejor = self.mejor_servidor(&[]);
                match mejor {
                    Some(direccion) => cliente.conectar_a(direccion).await?,
                    None => cliente.conectar("ed2k").await?,
                }
                // Si ya está dentro, no hace nada.
                cliente.conectar("kad").await?;
            }
        }
        Ok(())
    }

    /// El que más conviene de los que contestan, sin contar los ya probados.
    pub(super) fn mejor_servidor(&self, probados: &[Ipv4Addr]) -> Option<SocketAddrV4> {
        self.vigia()
            .servidores
            .iter()
            .filter(|s| s.estado.is_some())
            .map(|s| s.entrada.direccion)
            .find(|d| !probados.contains(d.ip()))
    }

    /// Pregunta a los servidores cómo están; con `renovar`, tras bajar las listas de la web.
    async fn mirar_servidores(&self, renovar: bool) -> Result<PuestaAlDia> {
        self.sin_vpn(self.preguntar_como_estan(renovar)).await
    }

    async fn preguntar_como_estan(&self, renovar: bool) -> Result<PuestaAlDia> {
        #[cfg(test)]
        if !self.vigia().en_vivo {
            let simulada = self.vigia().simulada.clone();
            return simulada.ok_or_else(|| "sin red en las pruebas".into());
        }
        let config = self.config_amule().ok_or(crate::manager::SIN_CARPETAS)?;
        let vetada = |ip: Ipv4Addr| self.ip_bloqueada(IpAddr::V4(ip));
        servidores::poner_al_dia(&config, renovar, vetada).await
    }

    /// Mira si esta red deja pasar la web y no el P2P. Mientras sea así, aMule deja de llamar a los
    /// servidores en bucle y de buscar gente en Kad; cuando se pueda, sigue solo.
    pub(super) async fn mirar_filtro(&self, cliente: &AmlueapiClient) -> bool {
        self.vigia().mirado = Some(Instant::now());
        let Ok(puesta) = self.mirar_servidores(true).await else {
            return self.vigia().filtrada;
        };
        let filtra = puesta.hay_un_filtro();
        let antes = {
            let mut v = self.vigia();
            if !filtra && puesta.servidores.iter().any(|s| s.estado.is_some()) {
                v.servidores = puesta.servidores;
            }
            std::mem::replace(&mut v.filtrada, filtra)
        };
        if filtra != antes {
            // Si aMule no contesta, se queda como estaba y la próxima vez se vuelve a decir.
            let _ = cliente.insistir(!filtra).await;
            if filtra {
                let _ = cliente.desconectar("both").await;
                let estado = &self.inner.estado_ed2k;
                estado.mira(None, None, true, Instant::now());
            } else {
                let _ = cliente.conectar("both").await;
            }
        }
        filtra
    }

    /// Contrasta las listas de hoy y deja la de aMule igual: añade los que faltan y quita los que ya no
    /// están en ninguna, menos los de la persona y el conectado.
    async fn contrastar_servidores(&self, cliente: &AmlueapiClient) -> Result<()> {
        self.vigia().contrastados = Some(Instant::now());
        let puesta = self.mirar_servidores(true).await?;
        // Si aMule está dentro de uno, eD2k pasa: solo se quedan por el camino las preguntas por UDP.
        if puesta.hay_un_filtro() && cliente.conexion().await?.ed2k.is_none() {
            return Err(RED_FILTRADA.into());
        }
        let lista = puesta.servidores;
        if lista.iter().all(|s| s.estado.is_none()) {
            return Err("No se ha podido llegar a ningún servidor de eD2k".into());
        }
        let red = cliente.red().await?;
        let hay: HashSet<&str> = red
            .servidores
            .iter()
            .map(|s| s.direccion.as_str())
            .collect();
        let deben: HashSet<String> = lista
            .iter()
            .map(|s| s.entrada.direccion.to_string())
            .collect();
        for falta in deben.iter().filter(|d| !hay.contains(d.as_str())) {
            // Que uno no entre no impide que entren los demás.
            let _ = cliente.anadir_servidor(falta).await;
        }
        for sobra in red
            .servidores
            .iter()
            .filter(|s| !deben.contains(&s.direccion))
            .filter(|s| {
                let suya = s.direccion.parse::<SocketAddrV4>().ok().map(|d| *d.ip());
                suya.is_none() || suya != red.conexion.servidor_ip
            })
        {
            let _ = cliente.quitar_servidor(sobra.id).await;
        }
        self.vigia().servidores = lista;
        Ok(())
    }

    /// Lo que hay que mirar de eD2k cada minuto. Dice si toca volver a pedir los puertos y la ID alta:
    /// no hay ID alta, y ha pasado lo suyo desde la última vez.
    pub async fn ed2k_pide_puertos(&self) -> bool {
        let Ok(cliente) = self.amule_cliente().await else {
            self.inner.estado_ed2k.no_contesta(Instant::now());
            return false;
        };
        if self.apartarse_del_mismo().await {
            return false;
        }
        let viejos = self
            .vigia()
            .contrastados
            .is_none_or(|t| t.elapsed() >= RENOVAR);
        if viejos {
            // Sin red falla, y se vuelve a intentar dentro de otras tantas horas o al reabrir.
            let _ = self.contrastar_servidores(&cliente).await;
        }
        let Ok(con) = cliente.conexion().await else {
            self.inner.estado_ed2k.no_contesta(Instant::now());
            return false;
        };
        let filtrada = self.vigia().filtrada;
        let estado = &self.inner.estado_ed2k;
        estado.mira(con.ed2k, con.kad, filtrada, Instant::now());
        let conectado = matches!(con.kad, Some(Kad::Abierto | Kad::Cortafuegos));
        let (toca, filtraba) = {
            let mut v = self.vigia();
            if con.ed2k.is_some() || conectado {
                v.sin_entrar = None;
            } else {
                v.sin_entrar.get_or_insert_with(Instant::now);
            }
            let fuera = v.sin_entrar.is_some_and(|t| t.elapsed() >= SIN_ENTRAR);
            let hace = v.mirado.is_none_or(|t| t.elapsed() >= MIRAR_FILTRO);
            ((fuera || v.filtrada) && hace, v.filtrada)
        };
        if toca && self.mirar_filtro(&cliente).await != filtraba {
            // Que se cuente, o que se compruebe todo otra vez.
            return true;
        }
        if self.vigia().filtrada {
            return false;
        }
        let perdido = {
            let mut v = self.vigia();
            if conectado {
                v.kad_perdido = None;
            }
            let desde = (!conectado).then(|| *v.kad_perdido.get_or_insert_with(Instant::now));
            let perdido = desde.is_some_and(|t| t.elapsed() >= KAD_PERDIDO);
            if perdido {
                v.kad_perdido = None;
            }
            perdido
        };
        if perdido {
            let _ = cliente.renovar_nodos(amuled::URL_NODES_DAT).await;
        }
        if self.ceder_puertos_al_otro_amule().await {
            return true;
        }
        if con.ed2k == Some(Id::Alta) {
            self.vigia().anotar_id(true);
            return false;
        }
        self.vigia().toca(Instant::now())
    }

    /// Busca en todos los servidores a la vez, en el conectado y en Kad, y entrega lo nuevo y lo que
    /// cambia según llega. `clases` son las que interesan, las primeras antes; vacía, todas.
    ///
    /// # Errors
    /// Si no hay nada que buscar, no se ha podido preguntar a nadie o se enciende la búsqueda privada: entonces se deja, y
    /// toca [`Self::buscar_ed2k_en_privado`].
    pub async fn buscar_ed2k(
        &self,
        texto: &str,
        clases: &[Tipo],
        avisar: impl Fn(Vec<ResultadoEd2k>) + Send,
    ) -> Result<Vec<ResultadoEd2k>> {
        crate::veto::admitir([texto])?;
        let preguntar = self.sin_vpn(self.preguntar_a_todos(texto, clases, avisar));
        self.inner
            .cierre
            .mientras(preguntar)
            .await
            .unwrap_or_else(|| Err("Se ha encendido la búsqueda privada".into()))
    }

    async fn preguntar_a_todos(
        &self,
        texto: &str,
        clases: &[Tipo],
        avisar: impl Fn(Vec<ResultadoEd2k>) + Send,
    ) -> Result<Vec<ResultadoEd2k>> {
        // aMule tarda en arrancar porque antes mira cómo está cada servidor. A los de la última vez se les pregunta ya.
        // Sin haber bajado nunca nada, solo a ellos: aMule usa la carpeta de descargas, y por buscar no se pide permiso.
        let solo_servidores = self.red_por_estrenar();
        if !solo_servidores {
            self.despertar();
        }
        let cliente = if solo_servidores || self.ed2k_aplazado() {
            None
        } else {
            Some(self.amule_cliente().await?)
        };
        if self.vigia().filtrada {
            return Err(RED_FILTRADA.into());
        }
        let pregunta = Pregunta::leer(texto).ok_or("Escribe al menos una palabra que buscar")?;
        let con_virus = self.inner.store.con_virus().unwrap_or_default();
        let sin_arrancar = Mutex::new(None);
        let cosecha = Mutex::new(Cosecha::nueva(pregunta.palabras(), con_virus));
        let contestan = {
            let cosechado = || cosecha.lock().unwrap_or_else(PoisonError::into_inner);
            let entregar = || {
                let nuevos = cosechado().recoger();
                if !nuevos.is_empty() {
                    avisar(nuevos);
                }
            };
            let por_udp = async {
                let servidores = self.servidores_para_buscar().await;
                let todas = &Tipo::TODOS[..];
                let clases = if clases.is_empty() { todas } else { clases };
                let llega = |hallazgos| cosechado().de_servidores(hallazgos);
                let resumen = preguntar(&servidores, &pregunta, clases, llega).await;
                resumen.contestan > 0
            };
            let por_amule = async {
                if solo_servidores {
                    return false;
                }
                let cliente = match &cliente {
                    Some(cliente) => cliente.clone(),
                    None => match self.ed2k_despierto().await {
                        Ok(cliente) => cliente,
                        Err(e) => {
                            *sin_arrancar.lock().unwrap_or_else(PoisonError::into_inner) = Some(e);
                            return false;
                        }
                    },
                };
                if !conectado(&cliente).await {
                    return false;
                }
                let en_servidor = async {
                    self.turno_servidor().await;
                    let texto = pregunta.para_amule(None);
                    let llega = |vistos| cosechado().de_amule(Donde::Servidor, vistos);
                    let fin = cliente.buscar_en(Donde::Servidor, &texto, None, llega);
                    fin.await.is_ok()
                };
                let de_kad = |vistos| cosechado().de_amule(Donde::Kad, vistos);
                let en_kad = en_kad(&cliente, &pregunta, clases, de_kad);
                let (servidor, kad) = tokio::join!(en_servidor, en_kad);
                servidor || kad
            };
            let acabado = AtomicBool::new(false);
            // Kad da archivos sin decir cuánta gente los tiene, y algún servidor, también.
            let gente = async {
                tokio::time::sleep(ANTES_DE_CONTAR).await;
                let contador = Contador::abrir(&self.servidores_para_buscar().await).await;
                let mut contados = 0;
                while contados < MAX_CONTADOS {
                    let faltan = cosechado().por_contar(POR_MENSAJE);
                    if faltan.is_empty() && acabado.load(Ordering::Acquire) {
                        break;
                    }
                    if !faltan.is_empty() {
                        contados += faltan.len();
                        let dicen = contador.contar(&faltan).await;
                        cosechado().contar(dicen);
                    }
                    tokio::time::sleep(ENTRE_CUENTAS).await;
                }
            };
            let buscar = async {
                let preguntas = async {
                    let fin = tokio::join!(por_udp, por_amule);
                    acabado.store(true, Ordering::Release);
                    fin
                };
                tokio::join!(preguntas, gente).0
            };
            tokio::pin!(buscar);
            let inicio = tokio::time::Instant::now();
            let (udp, amule) = loop {
                tokio::select! {
                    fin = &mut buscar => break fin,
                    () = tokio::time::sleep(ritmo(inicio.elapsed())) => entregar(),
                }
            };
            entregar();
            udp || amule
        };
        let cosecha = cosecha.into_inner().unwrap_or_else(PoisonError::into_inner);
        if !contestan && cosecha.cuantos() == 0 {
            let motivo = sin_arrancar
                .into_inner()
                .unwrap_or_else(PoisonError::into_inner);
            return Err(motivo.unwrap_or_else(|| "eD2k todavía no ha conectado".into()));
        }
        Ok(cosecha.todo())
    }

    /// Lo de una búsqueda privada: en los servidores, por Tor y sin aMule. `red` es por donde se piden las listas de
    /// servidores si no hay ninguna guardada, y también tiene que ir por Tor.
    ///
    /// Espera a Tor. Si no puede y ya se ha avisado de que se sigue por la conexión normal, busca como siempre, con Kad
    /// incluido. Dice por dónde ha ido.
    ///
    /// # Errors
    /// Si no hay nada que buscar o no ha contestado nadie.
    pub async fn buscar_ed2k_en_privado(
        &self,
        texto: &str,
        clases: &[Tipo],
        red: Arc<dyn HttpTransport>,
        avisar: impl Fn(Vec<ResultadoEd2k>) + Send + Sync,
    ) -> Result<Por> {
        crate::veto::admitir([texto])?;
        let pregunta = Pregunta::leer(texto).ok_or("Escribe al menos una palabra que buscar")?;
        let tor = self.inner.ed2k_tor.get().ok_or(SIN_TOR)?;
        let limite = tokio::time::Instant::now() + ESPERA_TOR;
        loop {
            if !tor.espera(limite - tokio::time::Instant::now()).await {
                return Err(SIN_TOR.into());
            }
            if tor.ahora() == Ahora::Normal {
                self.buscar_ed2k(texto, clases, avisar).await?;
                return Ok(Por::LaNormal);
            }
            if self
                .en_servidores_por_tor(tor, &pregunta, &red, &avisar)
                .await
            {
                return Ok(Por::Tor);
            }
            // Que no conteste nadie con Tor en marcha es cosa de los servidores. Si se ha caído, se espera a lo que se decida.
            if tor.ahora() == Ahora::PorTor {
                return Err("Ningún servidor de eD2k contesta por Tor".into());
            }
        }
    }

    /// Los de la última vez; sin ninguno, los de hoy, con las listas pedidas por `red`.
    async fn servidores_por_tor(&self, red: &Arc<dyn HttpTransport>) -> Vec<SocketAddrV4> {
        let mut servidores = self.servidores_de_la_ultima_vez().await;
        servidores.retain(|d| !self.ip_bloqueada(IpAddr::V4(*d.ip())));
        if !servidores.is_empty() {
            return servidores;
        }
        let mut de_hoy = self.inner.ed2k_de_hoy.lock().await;
        if de_hoy.is_empty() {
            let config = self.config_amule();
            let vetada = |ip: Ipv4Addr| self.ip_bloqueada(IpAddr::V4(ip));
            *de_hoy = por_tor::servidores_de_hoy(red, config.as_deref(), vetada).await;
        }
        de_hoy.clone()
    }

    /// Va a hacer falta: que se vaya entrando por Tor en los servidores, sin decirles nada. Se puede llamar a cada letra.
    pub fn preparar_ed2k_en_privado(&self, red: impl FnOnce() -> Arc<dyn HttpTransport>) {
        let (Some(ejecutor), Some(tor)) = (self.ejecutor(), self.inner.ed2k_tor.get()) else {
            return;
        };
        if !self.inner.ed2k_antesala.toca() {
            return;
        }
        let (gestor, tor, red) = (self.clone(), tor.clone(), red());
        ejecutor.spawn(async move {
            let va = tor.espera(ESPERA_TOR).await && tor.ahora() == Ahora::PorTor;
            let servidores = if va {
                gestor.servidores_por_tor(&red).await
            } else {
                Vec::new()
            };
            gestor.inner.ed2k_antesala.llenar(&tor, &servidores).await;
        });
    }

    /// Ya no hay búsqueda privada: se sale de donde se hubiera entrado.
    pub fn dejar_ed2k_en_privado(&self) {
        self.inner.ed2k_antesala.vaciar();
    }

    /// Dice si ha contestado alguno.
    async fn en_servidores_por_tor(
        &self,
        tor: &Tor,
        pregunta: &Pregunta,
        red: &Arc<dyn HttpTransport>,
        avisar: &(impl Fn(Vec<ResultadoEd2k>) + Send + Sync),
    ) -> bool {
        let servidores = self.servidores_por_tor(red).await;
        let con_virus = self.inner.store.con_virus().unwrap_or_default();
        let mut cosecha = Cosecha::nueva(pregunta.palabras(), con_virus);
        let antesala = &self.inner.ed2k_antesala;
        // Cuánta gente tiene cada uno viene con él. Lo demás se preguntaría por UDP, y por Tor no va.
        let resumen = por_tor::preguntar(tor, antesala, &servidores, pregunta, |hallazgos| {
            cosecha.de_servidores(hallazgos);
            let nuevos = cosecha.recoger();
            if !nuevos.is_empty() {
                avisar(nuevos);
            }
        });
        resumen.await.contestan > 0
    }

    /// Solo en Kad y por la conexión de la persona, que lo ha pedido: por Tor no puede ir. A los servidores no se les
    /// pregunta nada, tampoco cuánta gente lo tiene.
    ///
    /// # Errors
    /// Si no se ha podido preguntar.
    pub async fn buscar_solo_en_kad(
        &self,
        texto: &str,
        clases: &[Tipo],
        avisar: impl Fn(Vec<ResultadoEd2k>) + Send,
    ) -> Result<()> {
        crate::veto::admitir([texto])?;
        let pregunta = Pregunta::leer(texto).ok_or("Escribe al menos una palabra que buscar")?;
        let buscar = async {
            if self.red_por_estrenar() {
                return Err("eD2k se pone en marcha con tu primera descarga".into());
            }
            let cliente = self.ed2k_despierto().await?;
            let con_virus = self.inner.store.con_virus().unwrap_or_default();
            let cosecha = Mutex::new(Cosecha::nueva(pregunta.palabras(), con_virus));
            let cosechado = || cosecha.lock().unwrap_or_else(PoisonError::into_inner);
            let llega = |vistos| {
                cosechado().de_amule(Donde::Kad, vistos);
                let nuevos = cosechado().recoger();
                if !nuevos.is_empty() {
                    avisar(nuevos);
                }
            };
            if conectado(&cliente).await && en_kad(&cliente, &pregunta, clases, llega).await {
                Ok(())
            } else {
                Err("Kad todavía no ha conectado".into())
            }
        };
        self.sin_vpn(buscar).await
    }

    /// A quién preguntar.
    async fn servidores_para_buscar(&self) -> Vec<SocketAddrV4> {
        let sabidos = || -> Vec<SocketAddrV4> {
            let v = self.vigia();
            let vivos = v.servidores.iter().filter(|s| s.estado.is_some());
            vivos.map(|s| s.entrada.direccion).collect()
        };
        let mut lista = sabidos();
        if lista.is_empty() && self.ed2k_aplazado() {
            lista = self.servidores_de_la_ultima_vez().await;
            if lista.is_empty() && !self.red_por_estrenar() {
                // La primera vez no hay lista: la baja el arranque, y si falla lo cuenta él.
                let _ = self.despertar_ed2k().await;
                lista = sabidos();
            }
        }
        if lista.is_empty() {
            // Se abrió la app sin red.
            if let Ok(puesta) = self.mirar_servidores(false).await {
                self.vigia().servidores = puesta.servidores;
            }
            lista = sabidos();
        }
        lista.retain(|d| !self.ip_bloqueada(IpAddr::V4(*d.ip())));
        lista
    }

    async fn servidores_de_la_ultima_vez(&self) -> Vec<SocketAddrV4> {
        // Puede que aún no la haya pedido nadie, y sin ella se preguntaría a los que aparta.
        self.bloqueo_para_la_sesion().await;
        self.config_amule()
            .map(|config| servidores::guardados(&config))
            .unwrap_or_default()
    }

    async fn turno_servidor(&self) {
        let espera = {
            let mut v = self.vigia();
            let ahora = Instant::now();
            let cuando = v.buscado.map_or(ahora, |t| (t + TURNO_SERVIDOR).max(ahora));
            v.buscado = Some(cuando);
            cuando - ahora
        };
        tokio::time::sleep(espera).await;
    }
}

/// Cada cuánto se entrega lo que va llegando. Casi todo llega en los primeros segundos y cada entrega
/// reordena miles de filas: al principio importa verlo ya; después, que la lista no dé tirones.
fn ritmo(pasado: Duration) -> Duration {
    Duration::from_millis(match pasado.as_secs() {
        0..=1 => 350,
        2..=9 => 1_000,
        _ => 2_500,
    })
}

/// Recién abierto tarda en conectar, y sin conexión aMule rechaza la búsqueda.
async fn conectado(cliente: &AmlueapiClient) -> bool {
    let limite = tokio::time::Instant::now() + ESPERA_CONEXION;
    loop {
        if cliente.conexion().await.is_ok_and(|c| c.dentro()) {
            return true;
        }
        if tokio::time::Instant::now() >= limite {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

/// Kad guarda cada archivo bajo cada palabra de su nombre, en nodos distintos, y ninguno da más de 300.
/// Se pregunta por las dos palabras más largas a la vez, y la que llega al tope, otra vez por clases. Si otra
/// búsqueda tiene ya una de ellas, por la siguiente.
async fn en_kad(
    cliente: &AmlueapiClient,
    pregunta: &Pregunta,
    clases: &[Tipo],
    llega: impl Fn(Vec<Visto>),
) -> bool {
    let llana = pregunta.sin_tildes();
    let mut vistas = HashSet::new();
    let preguntas = std::iter::once(pregunta).chain(llana.as_ref());
    let tareas = preguntas
        .flat_map(formas_de_kad)
        .filter(|formas| vistas.insert(formas[0].palabra.clone()))
        .map(|formas| por_una_palabra(cliente, formas, clases, &llega));
    join_all(tareas).await.contains(&true)
}

/// Las preguntas que se hacen a Kad: por cada una de las palabras más largas, con las que ninguna otra usa como
/// repuesto.
fn formas_de_kad(p: &Pregunta) -> Vec<Vec<Forma>> {
    let forma = |palabra: &String| Forma {
        texto: p.para_amule(Some(palabra)),
        palabra: palabra.clone(),
    };
    let claves = p.claves_de_kad();
    let (primeras, repuestos) = claves.split_at(claves.len().min(PALABRAS_KAD));
    primeras
        .iter()
        .map(|c| std::iter::once(c).chain(repuestos).map(forma).collect())
        .collect()
}

async fn por_una_palabra(
    cliente: &AmlueapiClient,
    formas: Vec<Forma>,
    clases: &[Tipo],
    llega: &impl Fn(Vec<Visto>),
) -> bool {
    let mut cuenta: HashMap<Tipo, usize> = HashMap::new();
    let contar = |vistos: Vec<Visto>| {
        cuenta.clear();
        for tipo in vistos.iter().filter_map(|v| Tipo::de_nombre(&v.nombre)) {
            *cuenta.entry(tipo).or_default() += 1;
        }
        llega(vistos);
    };
    let Ok(dados) = cliente.buscar_en_kad(&formas, None, contar).await else {
        return false;
    };
    if dados >= TOPE_KAD {
        for tipo in clases_para_kad(clases, &cuenta) {
            let _ = cliente.buscar_en_kad(&formas, Some(tipo), llega).await;
        }
    }
    true
}

/// Las pedidas o, si no se ha pedido ninguna, las que más salen: son las que se han quedado cortas.
fn clases_para_kad(pedidas: &[Tipo], cuenta: &HashMap<Tipo, usize>) -> Vec<Tipo> {
    let mut clases = if pedidas.is_empty() {
        Tipo::TODOS.to_vec()
    } else {
        pedidas.to_vec()
    };
    if pedidas.is_empty() {
        clases.sort_by_key(|t| std::cmp::Reverse(cuenta.get(t).copied().unwrap_or(0)));
    }
    clases.truncate(CLASES_KAD);
    clases
}

/// Con `UNDALOAD_AMULE_APP`, las pruebas en vivo usan un aMule 3.2 ya instalado, sin tocarlo: así macOS no
/// vuelve a preguntar a la persona si lo deja entrar.
#[cfg(test)]
pub(super) fn amule_ya_instalado(carpeta: &std::path::Path) {
    if let Some(app) = std::env::var_os("UNDALOAD_AMULE_APP") {
        std::fs::create_dir_all(carpeta).expect("carpeta");
        std::os::unix::fs::symlink(app, carpeta.join("aMule.app")).expect("enlace");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    fn carpeta(nombre: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("undaload-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("descargas")).expect("carpeta");
        dir.canonicalize().expect("carpeta")
    }

    /// Antes la app apuntaba la carpeta elegida y aMule dejaba el archivo en la general.
    #[tokio::test]
    async fn lo_elegido_llega_a_amule_y_se_apunta_donde_acaba() {
        let base = carpeta("ed2k-elige");
        let descargas = base.join("descargas");
        let otros = descargas.join("Otros");
        let suya = otros.join(CARPETA_ED2K);
        let general = descargas.join(CARPETA_ED2K).display().to_string();
        let escucha = std::net::TcpListener::bind((crate::rqbit::anfitrion(), 0)).expect("bind");
        let puerto = escucha.local_addr().expect("puerto").port();
        let altas = std::sync::Arc::new(Mutex::new(Vec::new()));
        let (anotar, de_otros) = (altas.clone(), suya.clone());
        std::thread::spawn(move || {
            for mut flujo in escucha.incoming().flatten() {
                let Some(pedido) = crate::manager::pruebas::leer_peticion(&mut flujo) else {
                    continue;
                };
                let cuerpo = if pedido.starts_with("GET /api/v1/categories") {
                    serde_json::json!({ "categories": [
                        { "index": 0, "save_path": "/general" },
                        { "index": 4, "save_path": de_otros },
                    ]})
                } else {
                    if pedido.starts_with("POST /api/v1/downloads ") {
                        let numero = pedido.split("\"category_index\":").nth(1);
                        let numero = numero.and_then(|n| n.chars().next());
                        anotar.lock().expect("lock").push(numero);
                    }
                    serde_json::json!({ "results": [{ "ok": true }] })
                }
                .to_string();
                let _ = std::io::Write::write_all(
                    &mut flujo,
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",
                        cuerpo.len()
                    )
                    .as_bytes(),
                );
            }
        });
        let m = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_rqbit_persistente(&descargas, &base.join("sesion"));
        let m = crate::manager::pruebas::con_ed2k_en(m, puerto).await;
        for (letra, destino, acaba) in [
            ("a", Some(otros), Some(suya.display().to_string())),
            ("b", Some(descargas.clone()), Some(general.clone())),
            ("c", None, Some(general)),
        ] {
            let enlace = format!("ed2k://|file|x.avi|9|{}|/", letra.repeat(32));
            let id = m.agregar_en(&enlace, destino).await.expect("alta");
            assert_eq!(m.store().obtener(&id).unwrap().unwrap().ruta, acaba);
        }
        assert_eq!(
            *altas.lock().expect("lock"),
            [Some('4'), Some('0'), Some('0')]
        );
        hasta_que(|| !suya.exists()).await;
        assert!(suya.parent().is_some_and(Path::is_dir), "solo la de eD2k");
        let _ = std::fs::remove_dir_all(&base);
    }

    async fn hasta_que(listo: impl Fn() -> bool) {
        for _ in 0..500 {
            if listo() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("no llega");
    }

    /// Las que aparecían en Libros, Programas y Películas sin nada dentro.
    #[tokio::test]
    async fn las_de_ed2k_sin_nada_se_quitan_y_las_demas_no() {
        let base = carpeta("ed2k-vacias");
        let descargas = base.join("descargas");
        let m = EngineManager::nueva(Store::en_memoria().expect("store")).con_directas(&descargas);
        let en = |donde: &str| {
            let c = descargas.join(donde);
            std::fs::create_dir_all(&c).expect("carpeta");
            c
        };
        let (vacia, mirada) = (en("Libros/eD2k"), en("Programas/eD2k"));
        std::fs::write(mirada.join(".DS_Store"), b"finder").expect("finder");
        let quedan = [en("Películas/eD2k"), en("eD2k"), en("Cine")];
        std::fs::write(quedan[0].join("una.avi"), b"una").expect("una");
        let todas = [&[vacia.clone(), mirada.clone()][..], &quedan].concat();
        m.sin_carpetas_vacias(todas).await.expect("quitar");
        assert!(!vacia.exists() && !mirada.exists());
        assert!(quedan.iter().all(|c| c.is_dir()));
        assert!(quedan[0].join("una.avi").exists());
        assert!(vacia.parent().is_some_and(Path::is_dir));

        // «Libros» y «Programas» se crean con ella, y se van con ella si no tienen nada más. Una de la persona, no.
        let m = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_rqbit_persistente(&descargas, &base.join("sesion"));
        let [sola, con_algo, de_ella] = ["Libros/eD2k", "Programas/eD2k", "Mis cosas/eD2k"].map(en);
        std::fs::write(descargas.join("Programas/uno.dmg"), b"uno").expect("uno");
        let todas = vec![sola.clone(), con_algo.clone(), de_ella.clone()];
        m.sin_carpetas_vacias(todas).await.expect("quitar");
        assert!(
            !descargas.join("Libros").exists(),
            "no ha llegado ningún libro"
        );
        assert!(!con_algo.exists() && descargas.join("Programas/uno.dmg").exists());
        assert!(!de_ella.exists() && descargas.join("Mis cosas").is_dir());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Con un aMule de verdad y sin bajar nada: las partes se le dejan hechas y él las da por buenas al
    /// reabrirlo. Una carpeta de la de descargas y otra de fuera, con el nombre ya cogido en las dos.
    ///
    /// `UNDALOAD_AMULE_APP=/ruta/aMule.app`
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "en vivo: arranca un aMule 3.2 instalado en una carpeta temporal"]
    async fn en_vivo_lo_de_ed2k_acaba_en_la_carpeta_elegida() {
        const PARTE: usize = 9_728_000;
        const NOMBRE: &str = "Mi vídeo.avi";
        let base = carpeta("ed2k-acaba");
        let app = std::env::var_os("UNDALOAD_AMULE_APP").expect("UNDALOAD_AMULE_APP");
        let amule = base.join("amule");
        std::fs::create_dir_all(&amule).expect("carpeta");
        std::os::unix::fs::symlink(app, amule.join("aMule.app")).expect("enlace");
        let descargas = base.join("descargas");
        let m = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_rqbit_persistente(&descargas, &base.join("sesion"))
            .con_amule_propio(&amule);
        // De antes, cuando la carpeta de aMule era la general: algo suyo, y algo de un torrent.
        let antigua = descargas.join("antigua.avi");
        std::fs::write(&antigua, b"de ed2k, de antes").expect("antigua");
        let antigua_id = crate::compartir::hash_ed2k(&antigua).expect("huella");
        let ajeno = descargas.join("de un torrent.avi");
        std::fs::write(&ajeno, b"nadie ha pedido compartirlo en ed2k").expect("ajeno");
        let ajeno_id = crate::compartir::hash_ed2k(&ajeno).expect("huella");
        let ficha = crate::store::Descarga {
            infohash: antigua_id.clone(),
            nombre: "antigua.avi".into(),
            motor: crate::EngineKind::Amule,
            estado: crate::EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: Some(17),
            ruta: Some(antigua.display().to_string()),
        };
        m.store().alta(&ficha).expect("ficha");
        m.activar_amule(|_| {}).await.expect("aMule");

        let mut pedidas = Vec::new();
        for (n, elegida) in [descargas.join("Otros"), base.join("disco/Cine")]
            .into_iter()
            .enumerate()
        {
            // De tamaños distintos: aMule reconoce lo suyo por el nombre, el tamaño y la fecha.
            let datos: Vec<u8> = (0..PARTE + 100_000 * (n + 1))
                .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8 ^ n as u8)
                .collect();
            let suelto = base.join("suelto");
            std::fs::write(&suelto, &datos).expect("datos");
            let huella = crate::compartir::hash_ed2k(&suelto).expect("huella");
            let partes: Vec<_> = datos
                .chunks(PARTE)
                .map(crate::compartir::huella_de_parte)
                .collect();
            let suya = elegida.join(CARPETA_ED2K);
            std::fs::create_dir_all(&suya).expect("carpeta");
            std::fs::write(suya.join(NOMBRE), b"de antes").expect("ajeno");
            let enlace = format!(
                "ed2k://|file|{NOMBRE}|{}|{huella}|p={}|/",
                datos.len(),
                partes.join(":")
            );
            let id = m.agregar_en(&enlace, Some(elegida)).await.expect("alta");
            assert_eq!(id, huella);
            let hecha = amule.join(format!("temp/{:03}.part", n + 1));
            for _ in 0..100 {
                if hecha.with_extension("part.met").exists() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            pedidas.push((huella, datos, suya, hecha));
        }
        m.detener_amule().await;
        for (_, datos, _, hecha) in &pedidas {
            std::fs::write(hecha, datos).expect("partes");
            // aMule solo la repasa si su fecha no es la que apuntó.
            let otra = std::time::SystemTime::now() + Duration::from_secs(60);
            let abierta = std::fs::File::options().write(true).open(hecha);
            abierta.expect("abrir").set_modified(otra).expect("fecha");
        }
        let acabada = |suya: &Path| suya.join("Mi vídeo(0).avi");
        for vuelta in 0..3 {
            m.activar_amule(|_| {}).await.expect("reabrir");
            for _ in 0..60 {
                if pedidas.iter().all(|(_, _, s, _)| acabada(s).exists()) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            println!(
                "vuelta {vuelta}: {:?}",
                pedidas
                    .iter()
                    .map(|p| acabada(&p.2).exists())
                    .collect::<Vec<_>>()
            );
            if pedidas.iter().all(|(_, _, s, _)| acabada(s).exists()) {
                break;
            }
            m.detener_amule().await;
        }
        for (_, datos, suya, _) in &pedidas {
            assert!(&std::fs::read(acabada(suya)).expect("acabada") == datos);
            assert_eq!(
                std::fs::read(suya.join(NOMBRE)).expect("ajeno"),
                b"de antes"
            );
        }
        // Sigue compartiéndose desde allí, también al reabrir otra vez.
        for _ in 0..2 {
            let cliente = m.amule_cliente().await.expect("cliente");
            let mut comparte = Vec::new();
            for _ in 0..60 {
                let lista = cliente.compartidos().await.expect("compartidos");
                comparte = lista.into_iter().map(|c| c.hash).collect();
                if pedidas.iter().all(|p| comparte.contains(&p.0)) && comparte.contains(&antigua_id)
                {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            assert!(pedidas.iter().all(|p| comparte.contains(&p.0)));
            assert!(comparte.contains(&antigua_id), "{comparte:?}");
            assert!(!comparte.contains(&ajeno_id), "lo de un torrent no sale");
            assert!(ajeno.exists() && !antigua.exists());
            let migrada = descargas.join(CARPETA_ED2K).join("antigua.avi");
            let d = m
                .store()
                .obtener(&antigua_id)
                .expect("leer")
                .expect("ficha");
            assert_eq!(d.ruta, Some(migrada.display().to_string()));
            m.detener_amule().await;
            m.activar_amule(|_| {}).await.expect("reabrir");
        }
        m.detener_amule().await;
        std::fs::remove_dir_all(&base).expect("limpiar");
    }

    #[test]
    fn sin_id_alta_se_insiste_cada_vez_menos_y_con_ella_nada() {
        let mut v = Vigia::default();
        let t = Instant::now();
        assert!(v.toca(t), "recién abierta");
        let tras =
            |v: &Vigia, minutos: u64| v.toca(Instant::now() + Duration::from_secs(minutos * 60));
        v.anotar_id(false);
        assert!(!tras(&v, 9) && tras(&v, 11));
        v.anotar_id(false);
        assert!(!tras(&v, 29) && tras(&v, 31));
        for _ in 0..20 {
            v.anotar_id(false);
        }
        assert!(!tras(&v, 300) && tras(&v, 361));
        v.anotar_id(true);
        assert!(tras(&v, 4), "perdida otra vez, se mira pronto");
    }

    #[test]
    fn kad_se_amplia_por_lo_pedido_o_por_lo_que_mas_sale() {
        let cuenta = HashMap::from([(Tipo::Documento, 90), (Tipo::Disco, 40), (Tipo::Audio, 2)]);
        assert_eq!(
            clases_para_kad(&[], &cuenta),
            [Tipo::Documento, Tipo::Disco]
        );
        assert_eq!(clases_para_kad(&[Tipo::Video], &cuenta), [Tipo::Video]);
    }

    /// `UNDALOAD_BUSCAR` cambia lo que se busca.
    #[tokio::test]
    #[ignore = "en vivo: arranca aMule en una carpeta temporal y busca contenido libre en eD2k y Kad"]
    async fn en_vivo_se_busca_en_todos_los_servidores_y_en_kad() {
        let dir = std::env::temp_dir().join(format!("undaload-ed2k-vivo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("carpeta");
        amule_ya_instalado(&dir);
        let m = EngineManager::nueva(crate::store::Store::en_memoria().expect("store"))
            .con_amule_propio(&dir);
        let t = Instant::now();
        m.activar_amule(|_| {}).await.expect("activar");
        println!("en marcha en {:.1} s", t.elapsed().as_secs_f32());
        for s in m.vigia().servidores.iter().take(5) {
            println!("  {} {:?}", s.entrada.nombre, s.estado);
        }
        let que = std::env::var("UNDALOAD_BUSCAR").unwrap_or_else(|_| "ubuntu".to_owned());
        for texto in que.split(',') {
            let (t, vistos) = (Instant::now(), Mutex::new(HashSet::new()));
            let momentos = Mutex::new(Vec::new());
            let lista = m
                .buscar_ed2k(texto, &[], |nuevos| {
                    let mut vistos = vistos.lock().expect("vistos");
                    vistos.extend(nuevos.into_iter().map(|r| r.hash));
                    let momento = (t.elapsed().as_secs_f32(), vistos.len());
                    momentos.lock().expect("momentos").push(momento);
                })
                .await
                .expect("buscar");
            let momentos = momentos.into_inner().expect("momentos");
            let a_los = |s: f32| {
                momentos
                    .iter()
                    .rfind(|(c, _)| *c <= s)
                    .map_or(0, |(_, n)| *n)
            };
            println!(
                "{texto}: {} sin saber y {} de nadie; {} archivos en {:.0} s; a 1 s {}, a 3 s {}, a 6 s {}, a 12 s {}, a 25 s {}; \
                 {} con más nombres, {} con aviso",
                lista.iter().filter(|r| r.fuentes.is_none()).count(),
                lista.iter().filter(|r| r.fuentes == Some(0)).count(),
                lista.len(),
                t.elapsed().as_secs_f32(),
                a_los(1.0),
                a_los(3.0),
                a_los(6.0),
                a_los(12.0),
                a_los(25.0),
                lista.iter().filter(|r| !r.otros_nombres.is_empty()).count(),
                lista.iter().filter(|r| r.aviso.is_some()).count(),
            );
            assert!(lista.len() > 50 && a_los(3.0) > 30);
        }
        // aMule entró al arrancar; tiene que volver a entrar, y con el router sin tocar dirá que no.
        let t = Instant::now();
        let informe = m.asegurar_id_alta(false).await.expect("informe");
        println!(
            "ID alta: {} en {:.0} s",
            informe.alta,
            t.elapsed().as_secs_f32()
        );
        for paso in &informe.pasos {
            println!("  {} {}", if paso.bien { "sí" } else { "no" }, paso.que);
        }
        let red = m.red_ed2k().await.expect("red");
        println!(
            "conectado a {:?}, {:?}",
            red.conexion.servidor, red.conexion.ed2k
        );
        m.detener_amule().await;
        std::fs::remove_dir_all(&dir).expect("limpiar");
    }

    #[tokio::test]
    async fn al_servidor_se_le_pregunta_de_una_en_una_y_con_calma() {
        let m = EngineManager::nueva(crate::store::Store::en_memoria().expect("store"));
        let inicio = tokio::time::Instant::now();
        m.turno_servidor().await;
        assert!(inicio.elapsed() < TURNO_SERVIDOR, "la primera no espera");
        tokio::join!(m.turno_servidor(), m.turno_servidor());
        assert!(inicio.elapsed() >= TURNO_SERVIDOR * 2 - Duration::from_millis(50));
    }

    /// La app pregunta a los servidores por su cuenta, y eso no puede ir por la VPN: al elegirla se deja en
    /// el acto, aunque haya una búsqueda a medias, y ya no sale nada más.
    #[tokio::test(flavor = "multi_thread")]
    async fn al_elegir_una_vpn_no_se_pregunta_nada_mas_a_ed2k() {
        al_elegir(Some("interfaz_inexistente_undaload99"), None).await;
    }

    /// Lo mismo con un proxy, que ni siquiera lleva los torrents.
    #[tokio::test(flavor = "multi_thread")]
    async fn al_poner_un_proxy_no_se_pregunta_nada_mas_a_ed2k() {
        al_elegir(None, Some("proxy-de-la-app-de-prueba")).await;
    }

    async fn al_elegir(vpn: Option<&str>, proxy: Option<&str>) {
        let servidor = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("udp");
        // El UDP de un servidor está cuatro puertos por encima del suyo.
        let puerto = servidor.local_addr().expect("puerto").port() - 4;
        let llegan = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let cuenta = llegan.clone();
        tokio::spawn(async move {
            while servidor.recv_from(&mut [0; 2048]).await.is_ok() {
                cuenta.fetch_add(1, Ordering::SeqCst);
            }
        });
        let m = EngineManager::nueva(Store::en_memoria().expect("store"));
        // Un aMule que no contesta: la búsqueda se queda esperándolo.
        let m = crate::manager::pruebas::con_ed2k_en(m, 9).await;
        let sabidos = servidores::de_prueba(&[&format!("127.0.0.1:{puerto}")]);
        m.vigia().servidores = sabidos.clone();
        let buscando = tokio::spawn({
            let m = m.clone();
            async move { m.buscar_ed2k("ubuntu", &[], |_| {}).await.map(drop) }
        });
        let limite = tokio::time::Instant::now() + Duration::from_secs(5);
        while llegan.load(Ordering::SeqCst) == 0 {
            assert!(tokio::time::Instant::now() < limite, "no pregunta");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        m.fijar_red(vpn.map(str::to_owned), proxy.map(str::to_owned));
        let fin = tokio::time::timeout(Duration::from_millis(500), buscando).await;
        let motivo = fin.expect("se deja en el acto").expect("tarea");
        assert!(
            motivo
                .expect_err("no")
                .to_string()
                .contains("VPN o el proxy")
        );
        let antes = llegan.load(Ordering::SeqCst);
        // Con otro cliente, como si aMule aún no se hubiera apagado.
        assert!(m.buscar_ed2k("ubuntu", &[], |_| {}).await.is_err());
        m.vigia().simulada = Some(PuestaAlDia {
            servidores: sabidos,
            hay_web: true,
        });
        assert!(m.mirar_servidores(true).await.is_err(), "ni las listas");
        tokio::time::sleep(Duration::from_millis(1_500)).await;
        assert_eq!(llegan.load(Ordering::SeqCst), antes, "sigue preguntando");
        let motivo = m.activar_amule(|_| {}).await.expect_err("no arranca");
        assert!(!motivo.to_string().is_empty());
        // Al quitarla se puede otra vez.
        m.fijar_red(None, None);
        assert!(m.mirar_servidores(true).await.is_ok());
    }

    /// Las listas de servidores, dichas aquí. Apunta lo que se le pide.
    #[derive(Default)]
    struct Listas(Mutex<Vec<String>>);

    type Dada =
        std::result::Result<undaload_sources::net::Response, undaload_sources::net::TransportError>;

    impl HttpTransport for Listas {
        fn get<'a, 'b>(
            &'a self,
            pedido: undaload_sources::net::Request,
        ) -> std::pin::Pin<Box<dyn Future<Output = Dada> + Send + 'b>>
        where
            'a: 'b,
            Self: 'b,
        {
            self.0.lock().expect("cerrojo").push(pedido.url);
            Box::pin(async {
                Ok(undaload_sources::net::Response {
                    status: 200,
                    headers: Vec::new(),
                    // El segundo es de casa: a ese no se le pregunta.
                    body: servidores::met_de_prueba(&["1.1.1.1:4661", "192.168.1.9:4661"]),
                })
            })
        }
    }

    /// Un servidor que oye por UDP, como se pregunta sin Tor. Cuenta lo que le llega.
    async fn por_udp(m: &EngineManager) -> Arc<std::sync::atomic::AtomicUsize> {
        let oye = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("udp");
        let puerto = oye.local_addr().expect("puerto").port() - 4;
        let llegan = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let cuenta = llegan.clone();
        tokio::spawn(async move {
            while oye.recv_from(&mut [0; 2048]).await.is_ok() {
                cuenta.fetch_add(1, Ordering::SeqCst);
            }
        });
        m.vigia().servidores = servidores::de_prueba(&[&format!("127.0.0.1:{puerto}")]);
        llegan
    }

    /// Una búsqueda privada va por Tor o no va: ni por UDP, ni por aMule, ni las listas por su cuenta.
    #[tokio::test(flavor = "multi_thread")]
    async fn en_privado_se_busca_por_tor_y_nada_sale_de_otra_manera() {
        use por_tor::pruebas::{lista, servidor, siempre};
        use undaload_sources::red_privada::{EstadoTor, Via};
        let m = EngineManager::nueva(Store::en_memoria().expect("store"));
        let mut amule = crate::manager::pruebas::Colgado::nuevo();
        let m = crate::manager::pruebas::con_ed2k_en(m, amule.puerto).await;
        let llegan = por_udp(&m).await;
        let (tor, _) = servidor(usize::MAX, siempre(lista(&[(1, "Sintel.mkv")], false)));
        let listas = Arc::new(Listas::default());
        let dados = Mutex::new(Vec::new());
        let buscar = async |m: &EngineManager| {
            let avisar = |r| dados.lock().expect("cerrojo").extend::<Vec<_>>(r);
            m.buscar_ed2k_en_privado("sintel", &[], listas.clone(), avisar)
                .await
        };
        assert!(buscar(&m).await.is_err(), "sin Tor puesto, nada");
        m.con_tor(tor.tor.clone());
        // Aún no está: espera, sin que salga nada.
        tor.estado.send_replace(EstadoTor::Conectando(10));
        let rato = Duration::from_millis(200);
        assert!(tokio::time::timeout(rato, buscar(&m)).await.is_err());
        assert!(tor.pedidos().is_empty() && listas.0.lock().expect("cerrojo").is_empty());
        tor.estado.send_replace(EstadoTor::Lista);
        assert_eq!(buscar(&m).await.expect("contesta"), Por::Tor);
        let de = |d: &Mutex<Vec<ResultadoEd2k>>| {
            let d = d.lock().expect("cerrojo");
            d.iter().map(|r| r.nombre.clone()).collect::<Vec<_>>()
        };
        assert_eq!(de(&dados), ["Sintel.mkv"]);
        assert_eq!(tor.pedidos(), ["ed2k-1.1.1.1:4661 1.1.1.1:4661"]);
        assert_eq!(llegan.load(Ordering::SeqCst), 0, "por UDP no");
        assert!(amule.pedidas.try_recv().is_err(), "ni por aMule");
        // Con Tor perdido y ya avisado va como siempre, y no por este camino.
        tor.via.send_replace(Via::Normal);
        let rato = Duration::from_secs(3);
        let _ = tokio::time::timeout(rato, buscar(&m)).await;
        assert!(llegan.load(Ordering::SeqCst) > 0, "como siempre");
        assert_eq!(tor.pedidos().len(), 1);
    }

    /// En Kad se pregunta por aMule y a nadie más: los servidores verían la dirección de la persona.
    #[tokio::test(flavor = "multi_thread")]
    async fn pedir_solo_kad_no_pregunta_a_ningun_servidor() {
        let m = EngineManager::nueva(Store::en_memoria().expect("store"));
        let mut amule = crate::manager::pruebas::Colgado::nuevo();
        let m = crate::manager::pruebas::con_ed2k_en(m, amule.puerto).await;
        let llegan = por_udp(&m).await;
        let rato = Duration::from_secs(1);
        let _ = tokio::time::timeout(rato, m.buscar_solo_en_kad("sintel", &[], |_| {})).await;
        assert!(amule.pedidas.try_recv().is_ok(), "a aMule sí");
        assert_eq!(llegan.load(Ordering::SeqCst), 0);
        m.fijar_red(Some("interfaz_inexistente_undaload99".to_owned()), None);
        assert!(m.buscar_solo_en_kad("sintel", &[], |_| {}).await.is_err());
    }
}
