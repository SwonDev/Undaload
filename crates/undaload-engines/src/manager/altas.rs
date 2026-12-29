//! Entrada de descargas: enlaces, archivos `.torrent`, directas y vídeos.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, PoisonError};
use std::time::Duration;

use super::EngineManager;
use crate::Result;
use crate::amule::AmlueapiClient;
use crate::busca::Busqueda;
use crate::directa::{Directas, Origen, PorDonde, Relevo, Renovador, Sondeo};
use crate::engine::{EngineKind, EstadoDescarga, Transferencia};
use crate::enlaces::Resuelto;
use crate::fallos::HaFallado as _;
use crate::rqbit::{AMedias, RqbitEngine};
use crate::store::{AjustesTorrent, AltaEntera, Descarga};
use crate::video::{Calidad, DeLista, Opciones, PedidoVideo};

/// Las veces que se mira si aMule ya tiene en su lista lo que ha dicho que se queda, y cada cuánto.
const VECES_EN_LA_LISTA: u32 = 12;
const ENTRE_LISTAS: Duration = Duration::from_millis(if cfg!(test) { 5 } else { 250 });

/// Lo que se espera a que alguien envíe la lista de archivos de un magnet.
pub(super) const ESPERA_METADATOS: Duration = Duration::from_secs(120);

fn ids_de(transferencias: &[Transferencia]) -> std::collections::HashSet<String> {
    transferencias.iter().map(|t| t.infohash.clone()).collect()
}

/// Si aún no se ha podido bajar la lista pública de rastreadores, los que casi siempre contestan.
fn de_siempre() -> Vec<String> {
    undaload_sources::magnet::DEFAULT_TRACKERS
        .map(str::to_owned)
        .to_vec()
}

/// El magnet con `publicos`, para el que llega sin ninguno o con los suyos caídos. El que lleva una clave es de un sitio
/// privado, y el que va solo por I2P dejaría de hacerlo: esos se quedan con los suyos.
fn con_mas_rastreadores(enlace: &str, publicos: &[String]) -> String {
    let suyos = crate::engine::magnet_rastreadores(enlace);
    let privado = |u: &String| undaload_sources::secreto::en_un_rastreador(u);
    if publicos.is_empty()
        || !enlace.starts_with("magnet:")
        || suyos.iter().any(privado)
        || crate::rastreadores::solo_i2p(&suyos)
    {
        return enlace.to_owned();
    }
    undaload_sources::magnet::add_trackers(enlace, publicos)
}

/// Lo que ha pasado con los vídeos de una lista.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AltaDeLista {
    /// Los que han entrado, por su identificador.
    pub ids: Vec<String>,
    /// Los que ya se tenían o se estaban bajando.
    pub ya_estaban: usize,
    /// Dirección, nombre y por qué no, de los demás.
    pub fallos: Vec<(String, String, String)>,
}

impl EngineManager {
    /// Motor para un enlace: los torrents van a librqbit, los `ed2k://` a `amuled` (instalándolo y
    /// arrancándolo si falta) y las URLs `https://` que no terminen en `.torrent` a
    /// [`EngineKind::Directa`].
    async fn motor_para(&self, enlace: &str) -> Result<EngineKind> {
        if enlace.starts_with("ed2k://") {
            if !self.disponibles().await.contains(&EngineKind::Amule) {
                self.activar_amule(|_| {}).await?;
            }
            return Ok(EngineKind::Amule);
        }
        if es_url_descarga_directa(enlace) {
            return Ok(EngineKind::Directa);
        }
        if crate::engine::magnet_infohash(enlace).is_none() && !es_btih_valido(enlace) {
            return Err("Ese enlace no es un magnet de torrent válido".into());
        }
        Ok(EngineKind::Rqbit)
    }

    /// Añade una descarga directa HTTPS al gestor propio [`Directas`], aplicando cola, límites,
    /// enlace de interfaz VPN (`IP_BOUND_IF`/`IPV6_BOUND_IF` en macOS) y registro en el store con
    /// identificador `"directa:…"`.
    pub fn agregar_directa(
        &self,
        url: &str,
        nombre: Option<&str>,
        carpeta: Option<PathBuf>,
    ) -> Result<String> {
        self.agregar_directa_con_huella(url, nombre, carpeta, None)
    }

    /// Como [`Self::agregar_directa`], exigiendo al terminar el SHA-256 que publica el autor.
    pub fn agregar_directa_con_huella(
        &self,
        url: &str,
        nombre: Option<&str>,
        carpeta: Option<PathBuf>,
        sha256: Option<&str>,
    ) -> Result<String> {
        let id = crate::directa::id_con_huella(url.trim(), sha256);
        if self.sigue_con_su_clave(&id, url)? {
            return Ok(id);
        }
        self.alta_directa(id, nombre, carpeta, |directas, destino| {
            directas.agregar_con_huella(url, nombre, destino, sha256)
        })
    }

    /// La huella con la que se pidió una descarga, si se pidió con alguna: la publica su autor.
    #[must_use]
    pub fn huella_pedida(&self, id: &str) -> Option<String> {
        self.directas_instancia()?.huella_pedida(id)
    }

    /// Como [`Self::agregar_directa_con_huella`], sabiendo de qué otros sitios se puede bajar lo mismo. Uno grande
    /// se baja de todos a la vez, y si uno falla se sigue con los demás.
    ///
    /// # Errors
    /// Si alguna dirección no se admite, la huella no lo es o no se puede guardar.
    pub fn agregar_directa_con_copias(
        &self,
        url: &str,
        copias: &[String],
        nombre: Option<&str>,
        carpeta: Option<PathBuf>,
        huella: Option<&str>,
    ) -> Result<String> {
        let huella = huella.map(|h| h.trim().to_ascii_lowercase());
        let id = crate::directa::id_con_huella(url.trim(), huella.as_deref());
        if self.sigue_con_su_clave(&id, url)? {
            return Ok(id);
        }
        self.alta_directa(id, nombre, carpeta, |directas, destino| {
            directas.agregar_con_espejos(url, copias, nombre, destino, huella.as_deref())
        })
    }

    /// Como [`Self::agregar_directa`], apuntando de qué página salió el enlace: si deja de valer, se
    /// le pide otro.
    pub fn agregar_directa_de(
        &self,
        url: &str,
        carpeta: Option<PathBuf>,
        nombre: Option<&str>,
        huella: Option<&str>,
        origen: Option<Origen>,
    ) -> Result<String> {
        let huella = huella.map(|h| h.trim().to_ascii_lowercase());
        let id = crate::directa::id_con_huella(url.trim(), huella.as_deref());
        self.alta_directa(id, nombre, carpeta, |directas, destino| {
            directas.agregar_de(url, nombre, destino, huella.as_deref(), origen)
        })
    }

    /// Si `url` trae la contraseña que le falta a una que ya está en la lista, la sigue con ella.
    fn sigue_con_su_clave(&self, id: &str, url: &str) -> Result<bool> {
        self.directas_instancia()
            .map_or(Ok(false), |d| d.poner_credenciales(id, url))
    }

    /// Por dónde pedir lo que hay en `url`. Mientras conteste [`PorDonde::HayQuePreguntar`], no se le ha pedido nada
    /// sin cifrar.
    pub async fn por_donde(&self, url: &str) -> PorDonde {
        let Some(directas) = self.directas_instancia() else {
            return PorDonde::TalCual;
        };
        directas.con_interfaz(self.salida_de_la_app());
        directas.por_donde(url).await
    }

    /// Quién pide otro enlace a la página de la que salió una descarga directa.
    pub fn con_renovador(&self, renovador: Renovador) {
        if let Some(directas) = self.directas_instancia() {
            directas.con_renovador(renovador);
        }
    }

    /// Las cuentas con las que se bajan las directas que las piden.
    #[must_use]
    pub fn cuentas(&self) -> undaload_sources::cuentas::Cuentas {
        self.directas_instancia()
            .map(|d| d.cuentas())
            .unwrap_or_default()
    }

    /// Lo que pide el sitio de una descarga parada para darla, y la página donde se arregla.
    #[must_use]
    pub fn falta_de_cuenta(
        &self,
        id: &str,
    ) -> Option<(undaload_sources::cuentas::Falta, Option<String>)> {
        self.directas_instancia()?.falta_de_cuenta(id)
    }

    /// Los usuarios y contraseñas de los servidores que los piden para dar sus archivos.
    #[must_use]
    pub fn accesos(&self) -> crate::directa::Accesos {
        self.directas_instancia()
            .map(|d| d.accesos())
            .unwrap_or_default()
    }

    /// Lo que hay en una carpeta de este Mac, o de un servidor FTP o SFTP, que ha escrito la persona. `url` acaba en «/».
    ///
    /// # Errors
    /// Si pide usuario y contraseña, o lo que pase, dicho para ella.
    pub async fn listar_ftp(
        &self,
        url: &str,
    ) -> std::result::Result<Vec<crate::directa::EnFtp>, crate::directa::SinLista> {
        let sin =
            || crate::directa::SinLista::Otro("Las descargas directas no han arrancado".into());
        let directas = self.directas_instancia().ok_or_else(sin)?;
        if url.starts_with("file://") {
            return directas.listar_carpeta(url).await;
        }
        if url.starts_with("sftp://") {
            return directas.listar_sftp(url).await;
        }
        directas.listar_ftp(url).await
    }

    /// Ese servidor ya no es de los de la persona: la próxima vez se mira de nuevo con quién se habla.
    pub fn olvidar_servidor(&self, origen: &str) {
        if let Some(d) = self.directas_instancia() {
            d.olvidar_a(origen);
        }
    }

    /// El servidor que pide usuario y contraseña para dar una descarga parada.
    #[must_use]
    pub fn puerta(&self, id: &str) -> Option<crate::directa::Puerta> {
        self.directas_instancia()?.puerta(id)
    }

    /// Prueba un usuario y su contraseña con el servidor que los pide para esa descarga. Si valen, quedan puestos.
    ///
    /// # Errors
    /// Con lo que hay que decirle a la persona si no los reconoce o no contesta.
    pub async fn llamar(
        &self,
        id: &str,
        suya: crate::directa::Credencial,
    ) -> std::result::Result<(), String> {
        let directas = self
            .directas_instancia()
            .ok_or_else(|| crate::manager::SIN_CARPETAS.to_owned())?;
        directas.con_interfaz(self.salida_de_la_app());
        directas.llamar(id, suya).await
    }

    /// ¿Se paró una descarga directa porque su enlace ya no vale?
    #[must_use]
    pub fn enlace_perdido(&self, id: &str) -> bool {
        self.directas_instancia().is_some_and(|d| d.perdido(id))
    }

    /// Pone otro enlace a una descarga directa parada. Solo sigue desde lo bajado si demuestra ser el
    /// mismo archivo.
    ///
    /// # Errors
    /// Si el enlace no vale, no contesta o no se puede guardar. La descarga queda como estaba.
    pub async fn cambiar_enlace(&self, id: &str, url: &str) -> Result<Relevo> {
        let directas = self
            .directas_instancia()
            .ok_or(crate::manager::SIN_CARPETAS)?;
        directas.con_interfaz(self.salida_de_la_app());
        let fin = directas.cambiar_enlace(id, url).await?;
        if fin == Relevo::Sigue {
            let estado = self.a_su_turno(&directas, id);
            if estado == EstadoDescarga::Descargando {
                // Ya no espera a nadie.
                self.sacar_de_la_cola(id);
            }
            self.anotar_estado(id, estado)?;
        }
        Ok(fin)
    }

    /// Baja `url` en otro archivo con el nombre y la carpeta de `id`, que conserva lo que tenga.
    ///
    /// # Errors
    /// Si el enlace no se admite o no se puede guardar.
    pub fn empezar_de_cero(&self, id: &str, url: &str) -> Result<String> {
        let directas = self.directas_instancia();
        let (nueva, carpeta) = directas
            .and_then(|d| Some((d.id_de_cero(id, url).ok()?, d.carpeta(id)?)))
            .ok_or("Esa descarga ya no está")?;
        self.alta_directa(nueva, None, Some(carpeta), |directas, _| {
            directas.empezar_de_cero(id, url)
        })
    }

    /// Una directa recién puesta en marcha espera su turno si ya bajan bastantes.
    fn a_su_turno(&self, directas: &Directas, id: &str) -> EstadoDescarga {
        if !self.debe_encolar() {
            return EstadoDescarga::Descargando;
        }
        // Se para aunque no se pueda guardar, y guardada ya está esperando turno.
        let _ = directas.pausar(id);
        self.poner_en_cola(id);
        EstadoDescarga::EnCola
    }

    fn alta_directa(
        &self,
        id: String,
        nombre: Option<&str>,
        carpeta: Option<PathBuf>,
        alta: impl FnOnce(&Directas, PathBuf) -> Result<String>,
    ) -> Result<String> {
        let directas = self
            .directas_instancia()
            .ok_or(crate::manager::SIN_CARPETAS)?;
        directas.con_interfaz(self.salida_de_la_app());
        let destino = carpeta
            .or_else(|| self.inner.rqbit_carpeta.clone())
            .ok_or("no hay carpeta de destino para la descarga directa")?;
        self.estrenar_si_va_a(Some(&destino));
        let suya = || {
            directas
                .transferencias()
                .into_iter()
                .find(|t| t.infohash == id)
        };
        // Pedirla otra vez no la vuelve a poner en la cola ni pisa lo que ya se sabe de ella.
        if suya().is_some() && self.inner.store.obtener(&id)?.is_some() {
            return Ok(id);
        }
        let encolar = self.debe_encolar();
        let directas = directas.que_no_empiece(encolar);
        directas.limites(self.cuotas().directas.bajada);
        let mut ficha = Descarga {
            infohash: id.clone(),
            nombre: nombre.unwrap_or("descarga").to_owned(),
            motor: EngineKind::Directa,
            estado: self.estado_al_entrar(encolar),
            progreso: 0.0,
            tamano: None,
            ruta: Some(destino.to_string_lossy().into_owned()),
        };
        self.apuntar_y_empezar(&ficha, || alta(&directas, destino).map(drop))?;
        if encolar {
            self.hacer_esperar(&id);
        }
        if let Some(info) = suya() {
            (ficha.nombre, ficha.progreso) = (info.nombre, info.progreso);
            // Con el nombre que se le ha puesto. Si no, lo corrige la siguiente vuelta.
            let _ = self.inner.store.alta(&ficha);
        }
        Ok(id)
    }

    /// Guarda la ficha y después empieza: al revés, con la base sin poder escribir bajaría algo que se ha
    /// dicho que no. Si no empieza, la ficha se va o vuelve a ser la que había.
    fn apuntar_y_empezar(
        &self,
        ficha: &Descarga,
        empezar: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let store = &self.inner.store;
        let previa = store.obtener(&ficha.infohash)?;
        store.alta(ficha)?;
        empezar().inspect_err(|_| {
            // Si no se puede, queda a la vista sin nada detrás y se puede quitar.
            let _ = match &previa {
                Some(previa) => store.alta(previa),
                None => store.deshacer_alta(&ficha.infohash),
            };
        })
    }

    /// Quita del motor un torrent recién añadido que no se ha podido guardar. Lo que haya en el disco se
    /// queda.
    pub(super) async fn sacar_del_motor(&self, motor: &RqbitEngine, infohash: &str) {
        if let Err(e) = motor.quitar(infohash).await {
            // Sigue a la vista: la lista enseña lo que tiene el motor, y la revisión le da su ficha.
            undaload_sistema::diario::anotar("torrents", e);
        }
    }

    /// Cómo consta una que acaba de entrar.
    pub(super) fn estado_al_entrar(&self, espera: bool) -> EstadoDescarga {
        match espera {
            true if self.en_pausa => EstadoDescarga::Pausada,
            true => EstadoDescarga::EnCola,
            false => EstadoDescarga::Descargando,
        }
    }

    /// Le da turno, salvo que se haya añadido en pausa.
    pub(super) fn hacer_esperar(&self, id: &str) {
        if !self.en_pausa {
            self.poner_en_cola(id);
        }
    }

    pub(super) fn poner_en_cola(&self, id: &str) {
        let mut cola = self
            .inner
            .cola
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if !cola.orden.iter().any(|h| h == id) {
            cola.orden.push(id.to_owned());
        }
    }

    /// Pregunta a un alojamiento conocido (Internet Archive, Dropbox, pCloud o Pixeldrain) qué
    /// archivo hay detrás de un enlace público, sin bajarlo.
    ///
    /// No hace falta llamarlo antes de [`Self::agregar_directa`], que acepta el mismo enlace.
    ///
    /// # Errors
    /// Con un texto para la persona si el enlace no se puede bajar.
    pub async fn mirar_enlace(&self, url: &str) -> Result<Resuelto> {
        let directas = self
            .directas_instancia()
            .ok_or(crate::manager::SIN_CARPETAS)?;
        crate::veto::admitir_enlace(url, None)?;
        directas.con_interfaz(self.salida_de_la_app());
        let mut hay = directas.mirar_enlace(url).await?;
        crate::veto::admitir(hay.nombre.as_deref())?;
        let eran = hay.archivos.len();
        hay.archivos
            .retain(|a| crate::veto::admitir_enlace(&a.url, Some(&a.nombre)).is_ok());
        if hay.archivos.is_empty() && eran > 0 {
            return Err(crate::veto::NO.into());
        }
        Ok(hay)
    }

    /// Trae a memoria un archivo pequeño por la misma vía que las directas, con la cuenta de la persona
    /// si el sitio la pide.
    ///
    /// # Errors
    /// Con un texto para la persona si no llega o pasa de `tope`.
    pub async fn traer(&self, url: &str, tope: usize) -> Result<Vec<u8>> {
        let directas = self
            .directas_instancia()
            .ok_or(crate::manager::SIN_CARPETAS)?;
        directas.con_interfaz(self.salida_de_la_app());
        directas.traer(url, tope).await
    }

    /// Si detrás de una dirección hay un archivo o una página.
    ///
    /// # Errors
    /// Con un texto para la persona si no existe o no contesta.
    pub async fn mirar_archivo(&self, url: &str) -> Result<Sondeo> {
        let directas = self
            .directas_instancia()
            .ok_or(crate::manager::SIN_CARPETAS)?;
        crate::veto::admitir_enlace(url, None)?;
        directas.con_interfaz(self.salida_de_la_app());
        let hay = directas.mirar_archivo(url).await?;
        if let Sondeo::Archivo(a) | Sondeo::GoogleDriveSinAnalizar(a) = &hay {
            crate::veto::admitir(a.nombre.as_deref())?;
        }
        Ok(hay)
    }

    /// Añade un vídeo de una página pública, con la misma cola, límites y registro que lo demás, y
    /// devuelve su identificador `"video:…"`.
    ///
    /// `titulo` es cómo se llama en su página; `nombre`, el que tendrá el archivo, sin extensión, si la
    /// persona quiere otro. Con uno de los dos, el que queda es [`Self::nombre_de_video`].
    ///
    /// # Errors
    /// Si la dirección no se admite, hay una VPN elegida o los vídeos no están configurados.
    pub fn agregar_video(
        &self,
        url: &str,
        titulo: Option<&str>,
        calidad: Calidad,
        opciones: &Opciones,
        carpeta: Option<PathBuf>,
        nombre: Option<&str>,
    ) -> Result<String> {
        // Una emisión no espera turno: lo que no se graba se pierde.
        let encolar = match opciones.directo {
            Some(_) => self.en_pausa,
            None => self.debe_encolar(),
        };
        self.alta_de_video(
            crate::video::id_con(url, calidad, opciones),
            nombre.or(titulo),
            carpeta,
            encolar,
            |videos, destino, nombre| {
                videos
                    .agregar_con_nombre(url, titulo, calidad, opciones, destino, nombre)
                    .map(drop)
            },
        )
    }

    /// Añade de una vez los vídeos elegidos de una lista en `carpeta`, que es la suya. Los que ya están en
    /// ella no se piden otra vez.
    ///
    /// # Errors
    /// Si hay una VPN elegida, los vídeos no están configurados o no se puede guardar.
    pub fn agregar_lista(
        &self,
        lista: &DeLista,
        calidad: Calidad,
        opciones: &Opciones,
        carpeta: &Path,
    ) -> Result<AltaDeLista> {
        lista.admitir()?;
        let videos = self.videos_configurados()?;
        self.estrenar_si_va_a(Some(carpeta));
        let (pedidos, ya_estaban) = lista.pedidos(|n| crate::video::en_el_disco(carpeta, n));
        let _turno = videos.turno_de_altas();
        let ya = ids_de(&videos.transferencias());
        let encolar = self.debe_encolar();
        let hechos = videos.encolar_lote(&pedidos, calidad, opciones, carpeta, encolar)?;
        let mut alta = self.apuntar_lote(EngineKind::Video, pedidos, hechos, &ya, carpeta, encolar);
        alta.ya_estaban += ya_estaban;
        Ok(alta)
    }

    /// Da de alta de una vez las imágenes elegidas de una galería, en su carpeta.
    ///
    /// # Errors
    /// Si las descargas directas no están configuradas o no se puede guardar.
    pub fn agregar_imagenes(&self, lista: &DeLista, carpeta: &Path) -> Result<AltaDeLista> {
        let directas = self
            .directas_instancia()
            .ok_or(crate::manager::SIN_CARPETAS)?;
        directas.con_interfaz(self.salida_de_la_app());
        lista.admitir()?;
        self.estrenar_si_va_a(Some(carpeta));
        // Muchas comparten título: que haya un archivo con ese nombre no dice que sea la misma. Lo dice su dirección.
        let (pedidos, _) = lista.pedidos(|_| false);
        let ya = ids_de(&directas.transferencias());
        let encolar = self.debe_encolar();
        directas.limites(self.cuotas().directas.bajada);
        let con_nombre: Vec<(String, String)> = pedidos
            .iter()
            .map(|p| {
                let extension = p.extension.as_deref().unwrap_or("jpg");
                (p.url.clone(), format!("{}.{extension}", p.nombre))
            })
            .collect();
        let hechos = directas.agregar_lote(&con_nombre, carpeta, encolar)?;
        Ok(self.apuntar_lote(EngineKind::Directa, pedidos, hechos, &ya, carpeta, encolar))
    }

    /// Apunta en la base lo que acaba de entrar de golpe en un motor.
    fn apuntar_lote(
        &self,
        motor: EngineKind,
        pedidos: Vec<PedidoVideo>,
        hechos: Vec<Result<String>>,
        ya: &std::collections::HashSet<String>,
        carpeta: &Path,
        encolar: bool,
    ) -> AltaDeLista {
        let nuevas = pedidos.iter().zip(&hechos).filter_map(|(pedido, hecho)| {
            let id = hecho.as_ref().ok().filter(|id| !ya.contains(*id))?;
            Some(Descarga {
                infohash: id.clone(),
                nombre: pedido.nombre.clone(),
                motor,
                estado: self.estado_al_entrar(encolar),
                progreso: 0.0,
                tamano: None,
                ruta: Some(carpeta.to_string_lossy().into_owned()),
            })
        });
        // Ya están en su motor: la que no se pueda apuntar aquí la apunta la revisión.
        for nueva in nuevas {
            if let Err(e) = self.inner.store.alta(&nueva) {
                undaload_sistema::diario::anotar("listas", e);
            }
            if encolar {
                self.hacer_esperar(&nueva.infohash);
            }
        }
        let mut alta = AltaDeLista {
            ids: Vec::new(),
            ya_estaban: 0,
            fallos: Vec::new(),
        };
        for (pedido, hecho) in pedidos.into_iter().zip(hechos) {
            match hecho {
                Ok(id) if ya.contains(&id) => alta.ya_estaban += 1,
                Ok(id) => alta.ids.push(id),
                Err(e) => alta
                    .fallos
                    .push((pedido.url, pedido.nombre, crate::fallos::en_frase(e))),
            }
        }
        alta
    }

    /// Como [`Self::agregar_video`] para lo elegido en una búsqueda: la calidad la pone la app y hay
    /// un tope de tamaño.
    ///
    /// # Errors
    /// Los mismos.
    pub fn agregar_publicacion(
        &self,
        url: &str,
        titulo: Option<&str>,
        carpeta: Option<PathBuf>,
    ) -> Result<String> {
        let id = crate::video::id_para(url, Calidad::default());
        let encolar = self.debe_encolar();
        self.alta_de_video(id, titulo, carpeta, encolar, |videos, destino, nombre| {
            videos
                .agregar_publicacion(url, titulo, destino, nombre)
                .map(drop)
        })
    }

    /// Con qué nombre, sin extensión, quedaría un vídeo si se pidiera ahora: el que hay que enseñar antes
    /// de pedirlo. Mira el disco.
    #[must_use]
    pub fn nombre_de_video(&self, titulo: &str, carpeta: &Path) -> String {
        match self.videos_configurados() {
            Ok(videos) => videos.nombre_que_queda(titulo, carpeta),
            Err(_) => crate::video::nombre_libre(titulo, carpeta, &[]),
        }
    }

    fn alta_de_video(
        &self,
        id: String,
        titulo: Option<&str>,
        carpeta: Option<PathBuf>,
        encolar: bool,
        encola: impl FnOnce(&crate::video::Videos, PathBuf, Option<&str>) -> Result<()>,
    ) -> Result<String> {
        let videos = self.videos_configurados()?;
        let _turno = videos.turno_de_altas();
        let destino = carpeta
            .or_else(|| self.inner.rqbit_carpeta.clone())
            .ok_or("no hay carpeta de destino para el vídeo")?;
        self.estrenar_si_va_a(Some(&destino));
        // Pedirlo otra vez no lo vuelve a poner en la cola ni pisa lo que ya se sabe de él.
        if videos.transferencias().iter().any(|t| t.infohash == id) {
            return Ok(id);
        }
        let nombre = titulo
            .filter(|t| !t.trim().is_empty())
            .map(|t| videos.nombre_que_queda(t, &destino));
        let videos = videos.que_no_empiece(encolar);
        let ficha = Descarga {
            infohash: id.clone(),
            nombre: nombre.clone().unwrap_or_else(|| "Vídeo".to_owned()),
            motor: EngineKind::Video,
            estado: self.estado_al_entrar(encolar),
            progreso: 0.0,
            tamano: None,
            ruta: Some(destino.to_string_lossy().into_owned()),
        };
        self.apuntar_y_empezar(&ficha, || encola(&videos, destino, nombre.as_deref()))?;
        if encolar {
            self.hacer_esperar(&id);
        }
        Ok(id)
    }

    /// Lo que trae un magnet, preguntado a quienes lo comparten. Dentro de [`Busqueda::en`] se sigue hasta dar con alguien;
    /// si no, se deja a los dos minutos.
    ///
    /// # Errors
    /// Si el enlace no vale, o no contesta nadie y no se va a seguir.
    pub(super) async fn lo_que_trae(&self, enlace: &str) -> Result<(Vec<u8>, Vec<SocketAddr>)> {
        let motor = self.rqbit().await?;
        let (bytes, pares) = if let Some(busca) = Busqueda::de_esta_tarea() {
            drop(motor);
            self.apuntar_busqueda(&busca);
            busca
                .hasta_que(|| async {
                    // Cada vez: la lista de rastreadores se renueva y la sesión se rehace al cambiar de red. Si ahora no
                    // hay sesión, porque falta la VPN, se espera a que la haya.
                    let motor = self.rqbit().await.ok()?;
                    let enlace = self.con_los_publicos(enlace);
                    motor
                        .metadatos_contando(&enlace, Some(busca.progreso()))
                        .await
                        .transpose()
                })
                .await?
        } else {
            let enlace = self.con_los_publicos(enlace);
            tokio::time::timeout(ESPERA_METADATOS, motor.metadatos(&enlace))
                .await
                .map_err(|_| crate::salud::NADIE_CONTESTA)??
        };
        // Solo con los suyos: los que ha puesto la app se añaden y se apuntan al darlo de alta, si no es privado.
        let suyos = crate::engine::magnet_rastreadores(enlace);
        Ok((crate::bencode::con_rastreadores(&bytes, &suyos)?, pares))
    }

    /// Cómo se llaman los archivos que trae un magnet, sin darlo de alta. Para saber de él lo que su título no dice.
    ///
    /// # Errors
    /// Si el enlace no vale, o no contesta nadie.
    pub async fn nombres_de_lo_que_trae(&self, enlace: &str) -> Result<Vec<String>> {
        let (bytes, _) = self.lo_que_trae(enlace).await?;
        let meta = librqbit::torrent_from_bytes(&bytes).map_err(|e| crate::fallos::causa(&e))?;
        let info = meta
            .info
            .data
            .validate()
            .map_err(|e| crate::fallos::causa(&e))?;
        Ok(info
            .iter_file_details()
            .map(|f| f.filename.to_string())
            .collect())
    }

    fn con_los_publicos(&self, enlace: &str) -> String {
        con_mas_rastreadores(enlace, &self.publicos_para_preguntar())
    }

    /// Los de la lista pública que toque usar, o los de siempre si aún no se ha podido bajar.
    pub(super) fn publicos_para_preguntar(&self) -> Vec<String> {
        let publicos = self.publicos_vigentes();
        if publicos.is_empty() && self.publicos_activos() && self.interfaz_vpn().is_none() {
            return de_siempre();
        }
        publicos
    }

    /// Para avisarla cuando vuelva la red.
    fn apuntar_busqueda(&self, busca: &Arc<Busqueda>) {
        let mut todas = self
            .inner
            .busquedas
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        todas.retain(|b| b.strong_count() > 0);
        todas.push(Arc::downgrade(busca));
    }

    /// ¿Se está buscando a alguien ahora mismo, sin saber aún qué trae?
    #[must_use]
    pub fn buscando(&self) -> bool {
        let todas = self.inner.busquedas.lock();
        let todas = todas.unwrap_or_else(PoisonError::into_inner);
        let mut vivas = todas.iter().filter_map(std::sync::Weak::upgrade);
        vivas.any(|b| b.buscando())
    }

    /// Lo que aún no se sabe qué trae se vuelve a preguntar ya. Lo que se estuviera preguntando por la red de antes se deja
    /// en el acto.
    pub(super) fn buscar_otra_vez(&self) {
        let todas = self.inner.busquedas.lock();
        let todas = todas.unwrap_or_else(PoisonError::into_inner);
        for busca in todas.iter().filter_map(std::sync::Weak::upgrade) {
            busca.otra_vez();
        }
    }

    /// Alta de un magnet o enlace ed2k en el motor adecuado; devuelve el infohash canónico.
    pub async fn agregar(&self, enlace: &str, destino: Option<&str>) -> Result<String> {
        self.agregar_en(enlace, destino.map(PathBuf::from)).await
    }

    /// Alta de un magnet o enlace ed2k aplicando `destino` de verdad en el motor y respetando
    /// el límite de descargas simultáneas (`EnCola`).
    pub async fn agregar_en(&self, enlace: &str, destino: Option<PathBuf>) -> Result<String> {
        let enlace = enlace.trim();
        let kind = self.motor_para(enlace).await?;
        let mut encolar = self.debe_encolar();

        // El torrent que ha entrado con esta orden: si no se puede guardar, se va.
        let nuevo;
        let (infohash, nombre) = match kind {
            EngineKind::Rqbit => {
                self.estrenar_si_va_a(destino.as_deref());
                self.estrenar_red().await;
                let motor = self.rqbit().await?;
                let hash_previo = crate::engine::magnet_v2(enlace)
                    .and_then(|v2| self.inner.store.con_v2(&v2).ok().flatten())
                    .or_else(|| crate::engine::magnet_infohash(enlace));
                let es_nuestro = hash_previo
                    .as_deref()
                    .and_then(|h| self.inner.store.obtener(h).ok())
                    .flatten()
                    .is_some();
                let estaba = hash_previo
                    .as_deref()
                    .is_some_and(|h| motor.progreso_bytes(h).is_some());
                if let Some(hash) = &hash_previo {
                    self.recolocar(hash).await?;
                }
                let (motor, hash) = if let Some(presente) = motor.ya_presente(enlace) {
                    (motor, presente)
                } else {
                    let (bytes, pares) = self.lo_que_trae(enlace).await?;
                    // Pueden haber pasado horas: la cola es otra, y la sesión también.
                    encolar = self.debe_encolar();
                    let motor = self.rqbit().await?;
                    let hash = motor
                        .agregar_bytes_con_pausa(
                            bytes,
                            destino.as_deref(),
                            es_nuestro,
                            Some(pares),
                            encolar,
                        )
                        .await?;
                    (motor, hash)
                };
                self.anotar_alta(&motor, &hash);
                if estaba {
                    self.sumar_los_suyos(
                        &motor,
                        &hash,
                        &crate::engine::magnet_rastreadores(enlace),
                    )
                    .await;
                }
                nuevo = (!es_nuestro && !estaba).then_some(motor);
                (
                    hash,
                    crate::engine::magnet_nombre(enlace).unwrap_or_default(),
                )
            }
            EngineKind::Amule => {
                return self
                    .agregar_en_ed2k(enlace, destino.as_deref(), encolar)
                    .await;
            }
            EngineKind::Directa => {
                return Err(
                    "para descargas directas HTTPS usa agregar_directa(url, nombre, carpeta)"
                        .into(),
                );
            }
            EngineKind::Video => {
                return Err("para vídeos usa agregar_video(url, titulo, calidad, carpeta)".into());
            }
        };
        let estado = self.estado_al_entrar(encolar);
        let guardado = self.inner.store.alta(&Descarga {
            infohash: infohash.clone(),
            nombre,
            motor: kind,
            estado,
            progreso: 0.0,
            tamano: None,
            ruta: destino.map(|p| p.to_string_lossy().into_owned()),
        });
        if let Err(error) = guardado {
            if let Some(motor) = nuevo {
                self.sacar_del_motor(&motor, &infohash).await;
                let _ = self
                    .inner
                    .store
                    .deshacer_alta(&infohash)
                    .ha_fallado("motor");
            }
            return Err(error);
        }
        if encolar {
            self.hacer_esperar(&infohash);
        }
        Ok(infohash)
    }

    /// Apunta la ficha y el enlace, y solo entonces se lo da a aMule: al revés, sin poder guardarla bajaría
    /// algo que se ha dicho que no. Si la app se cierra entre las dos cosas, la acaba
    /// [`Self::acabar_altas_de_ed2k`].
    async fn agregar_en_ed2k(
        &self,
        enlace: &str,
        destino: Option<&Path>,
        encolar: bool,
    ) -> Result<String> {
        let link = crate::amule::Ed2kLink::parse(enlace)?;
        if self.ya_esta_en_ed2k(&link.hash).await? {
            return Ok(link.hash);
        }
        let (carpeta, categoria) = self.carpeta_y_categoria(destino).await?;
        let suya = carpeta.clone();
        let fin = self
            .apuntar_y_dar_a_ed2k(enlace, link, (carpeta, categoria), encolar)
            .await;
        // Ya consta, o no va a constar.
        drop(self.sin_carpetas_vacias(suya.into_iter().collect()));
        fin
    }

    async fn apuntar_y_dar_a_ed2k(
        &self,
        enlace: &str,
        link: crate::amule::Ed2kLink,
        (carpeta, categoria): (Option<PathBuf>, u64),
        encolar: bool,
    ) -> Result<String> {
        let id = link.hash;
        let cliente = self.amule_cliente().await?;
        let store = &self.inner.store;
        let _alta = self.inner.altas_ed2k.lock().await;
        let previa = store.obtener(&id)?;
        let ficha = Descarga {
            infohash: id.clone(),
            nombre: link.nombre,
            motor: EngineKind::Amule,
            estado: self.estado_al_entrar(encolar),
            progreso: 0.0,
            tamano: Some(link.tamano),
            ruta: carpeta.map(|p| p.to_string_lossy().into_owned()),
        };
        let alta = AltaEntera {
            ficha: &ficha,
            ajustes: &AjustesTorrent::default(),
            elegidos: None,
            en_disco: None,
        };
        let apunte = AMedias::Ed2k {
            ed2k: enlace.to_owned(),
        };
        store.alta_por_acabar(&alta, &serde_json::to_string(&apunte)?)?;
        if let Err(e) = cliente.agregar(enlace, categoria).await {
            // Puede habérsela quedado sin que llegara su respuesta.
            let la_tiene = match cliente.listar().await {
                Ok(filas) => filas.iter().any(|f| f.infohash == id),
                // No contesta: sigue apuntada, y al arrancar otra vez se le pregunta.
                Err(_) => return Err(e),
            };
            if !la_tiene {
                match previa {
                    // Vuelve a ser la que era: una terminada cuyo archivo falta.
                    Some(previa) => {
                        store.alta(&previa)?;
                        store.olvidar_cambio(&id)?;
                    }
                    None => store.deshacer_alta(&id)?,
                }
                return Err(e);
            }
        }
        // Contesta que sí antes de apuntársela. Mientras no salga en su lista, sigue por acabar.
        if self.sale_en_la_lista(&cliente, &id).await {
            // Si no se puede borrar, al arrancar se ve que ya la tiene.
            let _ = store.olvidar_cambio(&id);
        }
        if encolar {
            // Si no llega, la cola la repite mientras siga bajando y cuenta como activa.
            let _ = cliente.pausar(&id).await;
            self.hacer_esperar(&id);
        }
        Ok(id)
    }

    /// Da a aMule lo que tiene su ficha y no le llegó porque la app se cerró. En una caja porque arrancar
    /// aMule lleva aquí, y desde aquí se le puede volver a arrancar.
    pub(super) fn acabar_altas_de_ed2k(&self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(async move {
            let store = &self.inner.store;
            let apuntadas = store.cambios_a_medias().unwrap_or_default();
            let mut faltan = apuntadas.into_iter().filter_map(|(id, texto)| {
                match serde_json::from_str(&texto) {
                    Ok(AMedias::Ed2k { ed2k }) => Some((id, ed2k)),
                    _ => None,
                }
            });
            let Some(primera) = faltan.next() else {
                return;
            };
            // Con un alta en marcha, su apunte es suyo.
            let Ok(_alta) = self.inner.altas_ed2k.try_lock() else {
                return;
            };
            for (id, enlace) in std::iter::once(primera).chain(faltan) {
                if let Err(e) = self.acabar_alta_de_ed2k(&id, &enlace).await {
                    undaload_sistema::diario::anotar("eD2k", crate::fallos::causa(&e));
                }
            }
        })
    }

    async fn acabar_alta_de_ed2k(&self, id: &str, enlace: &str) -> Result<()> {
        let store = &self.inner.store;
        // Otra vuelta puede haberla acabado, o la persona haberla quitado.
        let (Some(ficha), Some(_)) = (store.obtener(id)?, store.a_medias(id)?) else {
            return Ok(());
        };
        if !self.ya_esta_en_ed2k(id).await? {
            let elegida = ficha.ruta.as_deref().map(Path::new);
            let (_, categoria) = self.donde_acaba_en_ed2k(elegida).await?;
            let cliente = self.amule_cliente().await?;
            cliente.agregar(enlace, categoria).await?;
            if !self.sale_en_la_lista(&cliente, id).await {
                return Ok(());
            }
            if ficha.estado != EstadoDescarga::Descargando {
                let _ = cliente.pausar(id).await;
            }
        }
        store.olvidar_cambio(id)
    }

    /// aMule contesta que sí a un enlace antes de ponerlo en su lista: se le da un momento.
    pub(super) async fn sale_en_la_lista(&self, cliente: &AmlueapiClient, id: &str) -> bool {
        for _ in 0..VECES_EN_LA_LISTA {
            let filas = cliente.listar().await.unwrap_or_default();
            if filas.iter().any(|f| f.infohash == id) {
                return true;
            }
            tokio::time::sleep(ENTRE_LISTAS).await;
        }
        false
    }

    /// ¿La tiene ya, entera o a medias? Pedirla otra vez no debe tocar su ficha.
    async fn ya_esta_en_ed2k(&self, huella: &str) -> Result<bool> {
        let Some(d) = self.inner.store.obtener(huella)? else {
            return Ok(false);
        };
        if d.motor != EngineKind::Amule {
            return Ok(false);
        }
        if d.estado == EstadoDescarga::Completada {
            return Ok(d.ruta.is_some_and(|r| Path::new(&r).is_file()));
        }
        let filas = self.amule_cliente().await?.listar().await?;
        Ok(filas.iter().any(|f| f.infohash == huella))
    }

    /// Alta de un archivo `.torrent` del disco (máx. 16 MiB); lo registra en el store igual que
    /// [`agregar`](Self::agregar).
    pub async fn agregar_archivo(&self, ruta: &Path) -> Result<String> {
        self.agregar_archivo_en(ruta, None).await
    }

    /// Como [`agregar_archivo`](Self::agregar_archivo), guardándolo en `destino`.
    pub async fn agregar_archivo_en(&self, ruta: &Path, destino: Option<&Path>) -> Result<String> {
        let mirado = self.mirar_archivo_torrent(ruta).await?;
        self.agregar_mirado(mirado, destino, None).await
    }
}

/// `true` si el enlace es una URL `https://` que no apunta a un archivo `.torrent`.
fn es_url_descarga_directa(enlace: &str) -> bool {
    let recortado = enlace.trim();
    let Some(resto) = recortado
        .get(..8)
        .filter(|p| p.eq_ignore_ascii_case("https://"))
        .and_then(|_| recortado.get(8..))
    else {
        return false;
    };
    if resto.is_empty() {
        return false;
    }
    let sin_query = recortado
        .split(['?', '#'])
        .next()
        .unwrap_or(recortado)
        .to_ascii_lowercase();
    !sin_query.ends_with(".torrent")
}

/// Un magnet con el infohash en base32 (32 caracteres) también es válido.
fn es_btih_valido(enlace: &str) -> bool {
    enlace.starts_with("magnet:?") && crate::rqbit::hash_o_id(enlace).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compartir::OpcionesCompartir;
    use crate::componentes::GestorComponentes;
    use crate::manager::pruebas::{AlPedirle, AmuleQueApunta, UNA, analizar};
    use crate::rqbit::OpcionesRed;
    use crate::store::{Store, VeredictoMalware};
    use std::num::NonZeroU32;

    const DE_ED2K: &str = "ed2k://|file|x.avi|9|0123456789abcdef0123456789abcdef|/";

    /// La app decía que no y aMule la bajaba igual, sin ficha ni mandos.
    #[tokio::test]
    async fn sin_poder_apuntarla_ed2k_no_empieza_a_bajarla() {
        for corte in ["INSERT ON downloads", "INSERT ON cambios_a_medias"] {
            let m = EngineManager::nueva(Store::en_memoria().expect("store"));
            let amule = AmuleQueApunta::para(&m).await;
            m.store().sin_dejar(corte);
            let error = m.agregar_en(DE_ED2K, None).await;
            assert!(error.is_err(), "{corte}");
            assert!(amule.tiene().is_empty(), "{corte}: baja sin que conste");
            assert!(m.store().listar().expect("listar").is_empty(), "{corte}");
            m.store().dejar();
            let id = m.agregar_en(DE_ED2K, None).await.expect("ahora sí");
            assert_eq!(amule.tiene(), [id]);
        }
    }

    #[tokio::test]
    async fn si_amule_no_la_quiere_todo_queda_como_estaba() {
        let m = EngineManager::nueva(Store::en_memoria().expect("store"));
        let amule = AmuleQueApunta::para(&m).await;
        *amule.hace.lock().expect("modo") = AlPedirle::Rechaza;
        assert!(m.agregar_en(DE_ED2K, None).await.is_err());
        assert!(m.store().listar().expect("listar").is_empty());
        assert!(m.store().cambios_a_medias().expect("leer").is_empty());
        // Una terminada cuyo archivo ya no está sigue siendo esa.
        let previa = Descarga {
            infohash: UNA.into(),
            nombre: "La de antes".into(),
            motor: EngineKind::Amule,
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: Some(9),
            ruta: Some("/no/está/x.avi".into()),
        };
        m.store().alta(&previa).expect("previa");
        assert!(m.agregar_en(DE_ED2K, None).await.is_err());
        assert_eq!(m.store().obtener(UNA).expect("leer"), Some(previa));
        assert!(m.store().cambios_a_medias().expect("leer").is_empty());
    }

    /// La petición llega y la respuesta no: baja, así que tiene que constar.
    #[tokio::test]
    async fn si_se_la_queda_y_no_contesta_consta_igual() {
        let m = EngineManager::nueva(Store::en_memoria().expect("store"));
        let amule = AmuleQueApunta::para(&m).await;
        *amule.hace.lock().expect("modo") = AlPedirle::AceptaYCalla;
        let id = m.agregar_en(DE_ED2K, None).await.expect("la tiene");
        assert!(m.store().obtener(&id).expect("leer").is_some());
        assert!(m.store().cambios_a_medias().expect("leer").is_empty());
    }

    /// La app se cierra entre apuntarla y pedirla, o entre pedirla y borrar el apunte.
    #[tokio::test]
    async fn un_alta_de_ed2k_cortada_se_acaba_al_abrir_y_una_sola_vez() {
        let m = EngineManager::nueva(Store::en_memoria().expect("store"));
        let ficha = Descarga {
            infohash: UNA.into(),
            nombre: "x.avi".into(),
            motor: EngineKind::Amule,
            estado: EstadoDescarga::Descargando,
            progreso: 0.0,
            tamano: None,
            ruta: None,
        };
        let cortar = || {
            let alta = AltaEntera {
                ficha: &ficha,
                ajustes: &AjustesTorrent::default(),
                elegidos: None,
                en_disco: None,
            };
            let apunte = AMedias::Ed2k {
                ed2k: DE_ED2K.into(),
            };
            let apunte = serde_json::to_string(&apunte).expect("apunte");
            m.store().alta_por_acabar(&alta, &apunte).expect("apuntada");
        };
        cortar();
        let amule = AmuleQueApunta::para(&m).await;
        m.acabar_altas_de_ed2k().await;
        assert_eq!(amule.tiene(), [UNA]);
        assert!(m.store().cambios_a_medias().expect("leer").is_empty());
        cortar();
        m.acabar_altas_de_ed2k().await;
        assert_eq!(amule.tiene(), [UNA], "ya la tenía");
        assert!(m.store().cambios_a_medias().expect("leer").is_empty());
        // Quitada antes de llegar, no vuelve.
        amule.tiene.lock().expect("lista").clear();
        cortar();
        m.store().quitar(UNA).expect("quitar");
        m.acabar_altas_de_ed2k().await;
        assert!(amule.tiene().is_empty());
    }

    #[test]
    fn al_magnet_se_le_suman_los_vivos_salvo_que_sea_de_un_sitio_privado() {
        let vivos = ["udp://vivo.ejemplo.org:1/announce".to_owned()];
        let con = |tr: &str| format!("magnet:?xt=urn:btih:{}{tr}", "a".repeat(40));
        let lleva = |enlace: &str| {
            crate::engine::magnet_rastreadores(&con_mas_rastreadores(enlace, &vivos))
        };
        assert_eq!(lleva(&con("")), vivos, "llegó sin ninguno");
        let caido = "udp%3A%2F%2Fcaido.ejemplo.org%3A1%2Fannounce";
        assert_eq!(lleva(&con(&format!("&tr={caido}"))).len(), 2);
        // Con la clave de la persona, o solo por I2P: con los suyos y ninguno más.
        for suyo in [
            "https%3A%2F%2Fprivado.ejemplo.org%2F0123456789abcdef0123%2Fannounce",
            "http%3A%2F%2Funo.i2p%2Fannounce",
        ] {
            assert_eq!(lleva(&con(&format!("&tr={suyo}"))).len(), 1, "{suyo}");
        }
        assert_eq!(con_mas_rastreadores(&con(""), &[]), con(""), "apagados");
    }

    #[tokio::test]
    async fn un_enlace_falso_se_rechaza_sin_tocar_el_motor() {
        let manager = EngineManager::nueva(Store::en_memoria().expect("store"));
        for enlace in ["magnet:?xt=missing", "http://ejemplo.org", ""] {
            let error = manager.agregar(enlace, None).await.expect_err("rechazo");
            assert!(error.to_string().contains("magnet"), "{enlace}: {error}");
        }
        let err_https = manager
            .agregar("https://ejemplo.org", None)
            .await
            .expect_err("https va por agregar_directa");
        assert!(err_https.to_string().contains("agregar_directa"));
        assert!(manager.store().listar().expect("listar").is_empty());
    }

    #[tokio::test]
    async fn cambiar_de_enlace_respeta_la_cola_y_empezar_de_cero_es_otra_descarga() {
        let base = std::env::temp_dir().join(format!("undaload-mgr-relevo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let destino = base.join("Programas");
        std::fs::create_dir_all(&destino).expect("destino");
        let escucha = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let servidor = format!("http://{}", escucha.local_addr().expect("addr"));
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = escucha.accept().await {
                use tokio::io::{AsyncReadExt, AsyncWriteExt};
                let mut leido = [0; 2048];
                let n = sock.read(&mut leido).await.unwrap_or(0);
                let viejo = String::from_utf8_lossy(&leido[..n]).contains("/viejo");
                let respuesta: &[u8] = if viejo {
                    b"HTTP/1.1 410 Gone\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                } else {
                    b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nalgo"
                };
                let _ = sock.write_all(respuesta).await;
            }
        });
        let manager = EngineManager::nueva(Store::en_memoria().expect("store"));
        *manager.inner.directas.lock().expect("directas") =
            Some(Directas::nueva_para_pruebas(&base.join("estado")));
        let id = manager
            .agregar_directa_de(
                &format!("{servidor}/viejo.iso"),
                Some(destino.clone()),
                None,
                None,
                None,
            )
            .expect("alta");
        for _ in 0..100 {
            if manager.enlace_perdido(&id) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(
            manager.enlace_perdido(&id),
            "{:?}",
            manager.motivo_fallo(&id)
        );

        manager.maximo_activas(Some(0));
        let nuevo = format!("{servidor}/nuevo.iso");
        let fin = manager.cambiar_enlace(&id, &nuevo).await.expect("cambio");
        assert_eq!(fin, Relevo::Sigue);
        let guardada = manager.store().obtener(&id).expect("store").expect("ficha");
        assert_eq!(guardada.estado, EstadoDescarga::EnCola, "espera su turno");

        let cola = || manager.inner.cola.lock().expect("cola").orden.clone();
        assert_eq!(cola(), [id.as_str()]);

        // Con sitio libre sigue ya, y deja su turno.
        manager.maximo_activas(None);
        let otro_mas = format!("{servidor}/uno-mas.iso");
        let fin = manager.cambiar_enlace(&id, &otro_mas).await.expect("otro");
        assert_eq!(fin, Relevo::Sigue);
        assert!(cola().is_empty());
        manager.maximo_activas(Some(0));

        let otra = manager
            .empezar_de_cero(&id, &format!("{servidor}/otro.iso"))
            .expect("de cero");
        assert_ne!(otra, id);
        let guardada = manager
            .store()
            .obtener(&otra)
            .expect("store")
            .expect("ficha");
        assert_eq!(guardada.estado, EstadoDescarga::EnCola);
        assert_eq!(guardada.ruta.as_deref(), destino.to_str());
        assert_eq!(manager.store().listar().expect("listar").len(), 2);
        assert!(manager.empezar_de_cero("directa:nada", &nuevo).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Una temporada no puede soltar sus capítulos en la carpeta de las series.
    /// Decir que no se ha podido y bajarlo igual sería mentir.
    #[tokio::test]
    async fn lo_que_no_se_puede_guardar_no_se_queda_bajando() {
        let base =
            std::env::temp_dir().join(format!("undaload-mgr-sin-base-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let bajadas = base.join("bajadas");
        std::fs::create_dir_all(&bajadas).expect("bajadas");
        let m = crate::manager::pruebas::gestor(&bajadas)
            .con_directas(&base.join("estado"))
            .con_salida_propia(crate::salida::Salida::cerrada().interfaz());
        let torrent = crate::importar::ejemplo::torrent(
            "libro",
            &[("libro", crate::importar::ejemplo::datos(20_000, 3))],
            true,
        );
        let archivo = base.join("libro.torrent");
        std::fs::write(&archivo, &torrent).expect("torrent");
        let mio = base.join("mío.txt");
        std::fs::write(&mio, vec![7; 40_000]).expect("mío");
        let url = "https://ejemplo.invalid/libro.epub";

        m.store().sin_dejar("INSERT ON downloads");
        m.agregar_directa(url, None, None).expect_err("directa");
        m.agregar_archivo(&archivo).await.expect_err("torrent");
        m.compartir(&mio, OpcionesCompartir::default())
            .await
            .expect_err("compartir");
        assert!(
            m.listar().await.expect("lista").is_empty(),
            "sigue en marcha"
        );
        assert!(mio.is_file());

        m.store().dejar();
        let directa = m.agregar_directa(url, None, None).expect("directa");
        let ficha = m.store().obtener(&directa).expect("leer").expect("ficha");
        assert_eq!(ficha.nombre, "libro.epub");
        m.agregar_archivo(&archivo).await.expect("torrent");
        let suyo = m
            .compartir(&mio, OpcionesCompartir::default())
            .await
            .expect("compartir");
        assert!(
            m.store()
                .es_compartido_propio(&suyo.infohash)
                .expect("leer")
        );
        assert_eq!(m.listar().await.expect("lista").len(), 3);
        // Otra vez la misma no la vuelve a empezar.
        m.store()
            .actualizar(&directa, EstadoDescarga::Pausada, 10.0)
            .expect("pausada");
        assert_eq!(
            m.agregar_directa(url, None, None).expect("la misma"),
            directa
        );
        let ficha = m.store().obtener(&directa).expect("leer").expect("ficha");
        assert_eq!(ficha.estado, EstadoDescarga::Pausada);
        // Sin poder leer de quién es, lo de la persona no se marca como bajado de Internet.
        let filas = m.listar().await.expect("lista");
        m.store().sin_tabla("compartidos_propios");
        m.asegurar_cuarentena_completadas(&filas).await;
        let marca = crate::cuarentena::Cuarentena::nueva(&base).marca(&mio);
        assert!(marca.expect("marca").is_none());
        m.cerrar().await;
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn varios_archivos_van_en_su_carpeta() {
        let base = std::env::temp_dir().join(format!("undaload-mgr-varios-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (temporada, series) = (base.join("Temporada 1"), base.join("bajadas/Series"));
        std::fs::create_dir_all(&temporada).expect("temporada");
        for n in 1..=2 {
            std::fs::write(temporada.join(format!("e{n}.mkv")), vec![n; 40_000]).expect("capítulo");
        }
        let generado = tokio::task::spawn_blocking(move || {
            crate::compartir::construir_torrent(&temporada, &OpcionesCompartir::default())
        })
        .await
        .expect("join")
        .expect("construir");
        let torrent = base.join("t.torrent");
        std::fs::write(&torrent, &generado.bytes).expect("escribir");
        let manager = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_rqbit_persistente(&base.join("bajadas"), &base.join("bajadas/.sesion"));
        let id = manager
            .agregar_archivo_en(&torrent, Some(&series))
            .await
            .expect("alta");
        let (salida, _) = manager
            .rqbit()
            .await
            .expect("motor")
            .rutas_archivos(&id)
            .expect("rutas");
        assert_eq!(salida, series.join("Temporada 1"));
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Red real: un magnet de varios archivos (Sintel, CC-BY) guardado en una carpeta elegida.
    #[tokio::test]
    #[ignore = "usa la red"]
    async fn en_vivo_un_magnet_de_varios_archivos_va_en_su_carpeta() {
        const SINTEL: &str = "magnet:?xt=urn:btih:08ada5a7a6183aae1e09d831df6748d566095a10&dn=Sintel&tr=udp%3A%2F%2Ftracker.opentrackr.org%3A1337&tr=udp%3A%2F%2Fexplodie.org%3A6969";
        let base = std::env::temp_dir().join(format!("undaload-mgr-sintel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let cine = base.join("Cine");
        let manager = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_rqbit_persistente(&base.join("bajadas"), &base.join("bajadas/.sesion"));
        let id = manager
            .agregar_en(SINTEL, Some(cine.clone()))
            .await
            .expect("alta");
        let motor = manager.rqbit().await.expect("motor");
        let (salida, archivos) = motor.rutas_archivos(&id).expect("rutas");
        assert_eq!(salida, cine.join("Sintel"));
        assert!(archivos.len() > 1);
        // Los pares y rastreadores del magnet se conservan: baja de verdad.
        let mut progreso = 0.0;
        for _ in 0..90 {
            tokio::time::sleep(Duration::from_secs(1)).await;
            progreso = motor
                .listar()
                .iter()
                .find(|t| t.infohash == id)
                .map_or(0.0, |t| t.progreso);
            if progreso > 0.5 {
                break;
            }
        }
        println!("{} archivos, {progreso:.1} %", archivos.len());
        assert!(progreso > 0.5, "no bajó nada");
        drop(manager);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn motor_para_distingue_directa_y_torrent() {
        let manager = EngineManager::nueva(Store::en_memoria().expect("store"));
        assert_eq!(
            manager
                .motor_para("https://ejemplo.org/archivo.pdf")
                .await
                .expect("directa"),
            EngineKind::Directa
        );
        assert_eq!(
            manager
                .motor_para("https://ejemplo.org/archivo.pdf?dl=1#top")
                .await
                .expect("directa con query"),
            EngineKind::Directa
        );
        assert!(es_url_descarga_directa("https://ejemplo.org/libro.epub"));
        assert!(!es_url_descarga_directa(
            "https://ejemplo.org/linux.torrent"
        ));
        assert!(!es_url_descarga_directa(
            "https://ejemplo.org/linux.torrent?raw=1"
        ));
        assert!(!es_url_descarga_directa("http://ejemplo.org/archivo.pdf"));
        assert!(
            manager
                .agregar_en("https://ejemplo.org/archivo.pdf", None)
                .await
                .expect_err("agregar_en no cambia de significado")
                .to_string()
                .contains("agregar_directa")
        );
    }

    #[tokio::test]
    async fn directa_ciclo_completo_cola_detalle_stream_papelera_y_vpn() {
        let base = std::env::temp_dir().join(format!("undaload-mgr-dir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let descargas = base.join("descargas");
        let estado = base.join("estado");
        std::fs::create_dir_all(&descargas).expect("descargas");
        std::fs::create_dir_all(&estado).expect("estado");

        let manager = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_rqbit_persistente(&descargas, &descargas.join(".sesion"))
            .con_directas(&estado)
            .con_salida_propia(crate::salida::Salida::cerrada().interfaz());

        assert!(manager.disponibles().await.contains(&EngineKind::Directa));

        // Con cola de 1, la primera se registra como Descargando y la segunda como EnCola.
        manager.maximo_activas(Some(1));
        let id1 = manager
            .agregar_directa(
                "https://ejemplo.invalid/libro-uno.epub",
                Some("libro-uno.epub"),
                None,
            )
            .expect("id1");
        let id2 = manager
            .agregar_directa(
                "https://ejemplo.invalid/libro-dos.epub",
                Some("libro-dos.epub"),
                None,
            )
            .expect("id2");
        assert!(id1.starts_with("directa:"));
        assert!(id2.starts_with("directa:"));

        let reg1 = manager.store().obtener(&id1).expect("o1").expect("d1");
        let reg2 = manager.store().obtener(&id2).expect("o2").expect("d2");
        assert_eq!(reg1.motor, EngineKind::Directa);
        assert_eq!(reg1.estado, EstadoDescarga::Descargando);
        assert_eq!(reg2.motor, EngineKind::Directa);
        assert_eq!(reg2.estado, EstadoDescarga::EnCola);

        // detalle() devuelve un solo archivo, que no se puede ver hasta que llegue algo.
        let det = manager.detalle(&id1).await.expect("detalle directa");
        assert_eq!(det.archivos.len(), 1);
        assert!(det.pares.is_empty());
        assert!(det.magnet.is_empty());
        let a_medias = manager.emitir(&id1, 0).await.expect_err("a medias");
        assert!(a_medias.to_string().contains("Aún no ha llegado nada"));

        // Pausar, retomar y límites.
        manager.pausar(&id1).await.expect("pausar");
        manager.limites(NonZeroU32::new(256 * 1024), NonZeroU32::new(64 * 1024));
        manager
            .aplicar_limites(NonZeroU32::new(128 * 1024), NonZeroU32::new(32 * 1024))
            .await
            .expect("aplicar_limites");
        manager.retomar(&id1).await.expect("retomar");

        // VPN fijada: las descargas directas se atan a la interfaz vía reqwest::ClientBuilder::interface.
        let con_vpn = manager
            .clone()
            .con_opciones_red(OpcionesRed {
                puerto: 0,
                upnp: false,
                interfaz: Some("utun9".to_string()),
                ..OpcionesRed::default()
            })
            // Ya con la VPN: así no hay un momento en el que salgan por cualquier sitio.
            .con_salida_propia(None);
        assert_eq!(
            con_vpn
                .directas_instancia()
                .expect("dir")
                .interfaz()
                .as_deref(),
            Some("utun9")
        );
        let id_vpn = con_vpn
            .agregar_directa("https://ejemplo.invalid/vpn.zip", None, None)
            .expect("directa atada a interfaz VPN");
        assert!(id_vpn.starts_with("directa:"));
        con_vpn.quitar(&id_vpn).await.expect("quitar vpn");

        // Quitamos VPN para probar quitar_con_archivos y análisis de malware.
        let sin_vpn = manager
            .con_salida_propia(crate::salida::Salida::cerrada().interfaz())
            .con_opciones_red(OpcionesRed::default());
        let archivo_sim = descargas.join("verificable.txt");
        std::fs::write(&archivo_sim, b"texto inocuo de prueba").expect("archivo");
        let id_ver = "directa:0000000000000001";
        sin_vpn
            .store()
            .alta(&Descarga {
                infohash: id_ver.to_string(),
                nombre: "verificable.txt".to_string(),
                motor: EngineKind::Directa,
                estado: EstadoDescarga::Completada,
                progreso: 100.0,
                tamano: Some(22),
                ruta: Some(archivo_sim.to_string_lossy().into_owned()),
            })
            .expect("alta ver");
        analizar(&sin_vpn, id_ver, &archivo_sim).await;

        let _basura = crate::salud::basura::Basura::de(&base);
        let movidas = sin_vpn
            .quitar_con_archivos(id_ver)
            .await
            .expect("quitar con papelera");
        assert_eq!(movidas.len(), 1);
        assert!(!archivo_sim.exists(), "debió irse a la Papelera");
        assert!(sin_vpn.store().obtener(id_ver).expect("o").is_none());

        sin_vpn.quitar(&id1).await.expect("quitar 1");
        sin_vpn.quitar(&id2).await.expect("quitar 2");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn video_terminado_se_marca_se_analiza_y_se_va_a_la_papelera() {
        let base = std::env::temp_dir().join(format!("undaload-mgr-video-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let descargas = base.join("descargas");
        let estado = base.join("video");
        std::fs::create_dir_all(&descargas).expect("descargas");
        std::fs::create_dir_all(&estado).expect("estado");
        let archivo = descargas.join("Corto [1].mp4");
        std::fs::write(&archivo, b"texto inocuo de prueba").expect("archivo");
        let url = "https://videos.example/1";
        let id = crate::video::id_para(url, Calidad::P720);
        let guardado = serde_json::json!({"version": 1, "descargas": [{
            "id": id, "url": url, "calidad": "720", "nombre": "Corto [1].mp4",
            "carpeta": descargas, "ruta_final": archivo, "estado": "completada",
            "tamano": 22, "progreso": 100.0,
        }]});
        std::fs::write(estado.join("videos.json"), guardado.to_string()).expect("estado");

        let componentes = GestorComponentes::nuevo(base.join("datos"));
        let manager = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_rqbit_persistente(&descargas, &descargas.join(".sesion"))
            .con_videos(&estado, componentes);
        manager
            .store()
            .alta(&Descarga {
                infohash: id.clone(),
                nombre: "Corto".to_string(),
                motor: EngineKind::Video,
                estado: EstadoDescarga::Descargando,
                progreso: 0.0,
                tamano: None,
                ruta: Some(descargas.to_string_lossy().into_owned()),
            })
            .expect("alta");
        let panorama = manager.panorama().await.expect("panorama");
        assert!(panorama.motores.contains(&EngineKind::Video));
        let registro = manager.store().obtener(&id).expect("o").expect("registro");
        assert_eq!(registro.motor, EngineKind::Video);
        assert_eq!(registro.estado, EstadoDescarga::Completada);
        assert_eq!(registro.ruta.as_deref(), archivo.to_str());
        let marca = std::process::Command::new("xattr")
            .args(["-p", "com.apple.quarantine"])
            .arg(&archivo)
            .status()
            .expect("xattr");
        assert!(marca.success(), "marca de cuarentena");
        analizar(&manager, &id, &archivo).await;
        let detalle = manager.detalle(&id).await.expect("detalle");
        assert_eq!(detalle.archivos[0].bajado, 22);
        // Terminado se puede ver; con malware, no.
        assert!(manager.emitir(&id, 0).await.is_ok());
        let veredicto = |resultado| crate::store::Veredicto {
            infohash: id.clone(),
            archivo: "x".into(),
            resultado,
            escaner: "prueba".into(),
        };
        manager
            .store()
            .alta_veredicto(&veredicto(VeredictoMalware::Malware))
            .expect("marca");
        let vetada = manager.emitir(&id, 0).await.expect_err("vetada");
        assert!(vetada.to_string().contains("sospechoso"));
        manager
            .store()
            .alta_veredicto(&veredicto(VeredictoMalware::Limpio))
            .expect("desmarca");

        let _basura = crate::salud::basura::Basura::de(&base);
        let movidas = manager.quitar_con_archivos(&id).await.expect("quitar");
        assert_eq!(movidas.len(), 1);
        assert!(!archivo.exists(), "debió irse a la Papelera");
        assert!(manager.store().obtener(&id).expect("o").is_none());

        // Con una VPN elegida no se baja, no se registra nada y se dice.
        let con_vpn = manager.con_opciones_red(OpcionesRed {
            puerto: 0,
            upnp: false,
            interfaz: Some("utun9".to_string()),
            ..OpcionesRed::default()
        });
        let error = con_vpn
            .agregar_video(url, None, Calidad::Mejor, &Opciones::default(), None, None)
            .expect_err("con VPN")
            .to_string();
        assert!(error.contains("VPN"), "{error}");
        assert!(con_vpn.store().listar().expect("listar").is_empty());
        let _ = std::fs::remove_dir_all(&base);
    }
}
