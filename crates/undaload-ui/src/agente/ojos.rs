//! Leer una web para el asistente sin enseñarla. Cumple [`web::Ojos`] con Blood Browser, que va enjaulado y sin red
//! (`undaload-ojos`): lo que pide la página lo trae la app por el mismo intermediario que el navegador, así que va por la
//! VPN, o por Tor en privado, y no llega a la red de casa.
//!
//! De un PDF u otro documento, el texto lo saca el lector de Undaload, en su proceso encerrado.
//!
//! Se instala solo la primera vez que hace falta. Mientras tanto, y siempre que no pueda con una página, dice que no y se
//! abre en el navegador, como antes de tenerlo.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{Mutex, oneshot};
use undaload_brain::agente::Respuesta;
use undaload_brain::agente::web::{self, Leido, SinLeer};
use undaload_engines::camino::{Camino, PorTor};
use undaload_engines::componentes::{Componente, GestorComponentes};
use undaload_engines::salida::Salida;
use undaload_engines::taller::Lanzador;
use undaload_navega::criba::Criba;
use undaload_navega::dicho::{Contestado, Por};
use undaload_navega::direccion::{self, Entrada};
use undaload_navega::documento;
use undaload_ojos::mesa::Mesa;
use undaload_ojos::{Con, Documento, Leida, Ojos, PorElCamino, Vista};
use undaload_sistema::diario;
use undaload_sources::cierre::Cierre;

use super::Pedido;
use super::hacer::{Tarjeta, dentro};
use super::web::PACIENCIA;
use crate::corte::{Cortadas, Paso, Rodeo};
use crate::icons;
use crate::navegador::puente;
use crate::runtime::{Buzon, Evento};
use crate::state::State;
use crate::visor::documento::de_fuera::{self, DeUnaWeb};

const PARTE: &str = "ojos";
/// Lo que se deja a una página antes de abrirla en el navegador.
const PLAZO: Duration = Duration::from_secs(20);
const PLAZO_TOR: Duration = Duration::from_secs(60);

/// Letras de un documento, ya con lo que tiene que ver con lo que se pregunta.
const DE_UN_DOCUMENTO: usize = 24_000;

/// Lo que hay abierto en una tarea. Al soltarlo se cierra el proceso.
#[derive(Clone, Debug, Default)]
pub(crate) struct Abiertos(Arc<Mutex<Suyo>>);

#[derive(Debug, Default)]
struct Suyo {
    ojos: Option<Arc<Ojos>>,
    /// Ya se ha mandado instalar: si no ha podido, en esta tarea no se insiste.
    pedido: bool,
}

/// Quien lee para la tarea de ahora, con lo que hace falta para salir.
pub(crate) struct EnLaJaula {
    abiertos: Abiertos,
    gestor: Option<GestorComponentes>,
    salida: Salida,
    tor: Option<PorTor>,
    /// Lo que se sabe de las webs que corta el operador. Nada, si ya se va por Tor.
    cortadas: Option<Cortadas>,
    /// Lo que corta a media lectura si se enciende la búsqueda privada. Nada, si ya lo está.
    cierre: Option<Cierre>,
    /// Donde el navegador guarda las listas de lo que no se abre.
    filtro: Option<PathBuf>,
    /// Con el navegador abierto, las listas las pone él.
    filtra_otro: bool,
    buzon: Buzon,
    /// Con qué se arranca el lector de documentos, si no es con la propia app.
    lanzador: Option<Lanzador>,
    #[cfg(test)]
    de_mentira: Option<(PathBuf, Arc<dyn undaload_ojos::Trae>)>,
}

impl EnLaJaula {
    /// Los de la tarea en marcha. Nada, si no hay por dónde salir: entonces se lee como siempre.
    pub fn de(s: &State) -> Option<Self> {
        let suya = super::la_que_hay(s)?;
        Self::con(s, suya.ojos.clone())
    }

    /// Los que se guarden en `abiertos`. Al soltarlo se cierran.
    pub fn con(s: &State, abiertos: Abiertos) -> Option<Self> {
        let tor = match puente::por_donde(s).ok()? {
            // Sin Tor no se sale de otra manera.
            // Tor no puede y ya se ha avisado: cada lectura es una sesión nueva, y no une nada con lo de antes.
            Por::Tor if crate::si_tor_falla::por_la_normal(s) => None,
            Por::Tor => Some(s.entorno.infra().por_tor()?),
            Por::Normal | Por::Vpn(_) | Por::Proxy => None,
        };
        Some(Self {
            abiertos,
            gestor: s.entorno.componentes().cloned(),
            salida: s.entorno.salida.clone(),
            tor,
            cortadas: (!s.preferencias.privada).then(|| s.entorno.infra().cortadas().clone()),
            cierre: (!s.preferencias.privada).then(|| s.entorno.motores().cierre()),
            filtro: s
                .entorno
                .junto_a_ajustes("navegador")
                .map(|c| c.join("filtro")),
            filtra_otro: puente::abierto(s),
            buzon: s.entorno.buzon(),
            lanzador: s.visor.lanzador.clone(),
            #[cfg(test)]
            de_mentira: s.agente.webs_de_mentira.clone(),
        })
    }

    /// Los abre si hace falta. Nada, si el programa aún no está.
    async fn ojos(&self) -> Option<Arc<Ojos>> {
        let mut suyo = self.abiertos.0.lock().await;
        if let Some(ojos) = &suyo.ojos {
            return Some(ojos.clone());
        }
        let (con, criba) = self.con_que(&mut suyo.pedido).await?;
        let ojos = Ojos::nuevos(con, criba);
        suyo.ojos = Some(ojos.clone());
        self.poner_filtro_al_dia();
        Some(ojos)
    }

    async fn con_que(&self, pedido: &mut bool) -> Option<(Con, Criba)> {
        let programa = self.programa(pedido).await?;
        let filtro = self.filtro.clone();
        let criba = tokio::task::spawn_blocking(move || Criba::de_carpeta(filtro.as_deref()))
            .await
            .ok()?;
        if criba.descartadas() {
            diario::anotar(
                PARTE,
                "listas: las últimas no caben o no se leen; van las de antes",
            );
        }
        let con = Con {
            programa,
            letras: self
                .gestor
                .as_ref()
                .and_then(GestorComponentes::letras_de_los_ojos),
            idioma: undaload_idioma::actual().id().to_owned(),
        };
        Some((con, criba))
    }

    /// Abre esa web para manejarla, con su propio proceso. Lo segundo es por donde sale: tiene que durar lo que ella.
    pub async fn mesa(&self, direccion: &str) -> Result<(Mesa, Option<Camino>), SinLeer> {
        let Entrada::Ir(url) = direccion::entender(direccion) else {
            return Err(SinLeer::NoPuede);
        };
        let preparado = {
            let mut suyo = self.abiertos.0.lock().await;
            self.con_que(&mut suyo.pedido).await
        };
        let (con, criba) = preparado.ok_or(SinLeer::NoPuede)?;
        self.poner_filtro_al_dia();
        #[cfg(test)]
        if let Some((_, webs)) = &self.de_mentira {
            let mesa = Mesa::abrir(&con, criba, &**webs, &url).await;
            return mesa.map(|m| (m, None)).map_err(por_que);
        }
        let camino = self.camino().await.ok_or(SinLeer::NoPuede)?;
        let mesa = Mesa::abrir(&con, criba, &por(&camino), &url).await;
        mesa.map(|m| (m, Some(camino))).map_err(por_que)
    }

    /// Dónde está. Si falta, se manda traer una vez y no se espera.
    async fn programa(&self, pedido: &mut bool) -> Option<PathBuf> {
        #[cfg(test)]
        if let Some((programa, _)) = &self.de_mentira {
            return Some(programa.clone());
        }
        // Al medir con la red de verdad, el que se diga.
        #[cfg(test)]
        if let Some(programa) = std::env::var_os("UNDALOAD_BLOOD") {
            return Some(programa.into());
        }
        let gestor = self.gestor.as_ref()?;
        if let Some(programa) = gestor.ojos_listos() {
            return Some(programa);
        }
        let esta = gestor.detectar(Componente::Ojos);
        // En privado no se instala ni se repara: lo que instala la app no va por Tor. Si ya está, basta con verlo trabajar.
        if self.tor.is_some() {
            gestor.comprobar(Componente::Ojos).await.ok()?;
            return esta.map(|i| i.ruta);
        }
        if esta.is_some() {
            return instalar(gestor, &self.buzon).await;
        }
        if !std::mem::replace(pedido, true) {
            let (gestor, buzon) = (gestor.clone(), self.buzon.clone());
            tokio::spawn(async move { instalar(&gestor, &buzon).await });
        }
        None
    }

    /// Por dónde sale una lectura. Uno para cada una: al acabar no queda ningún puerto, y si se ha cambiado de red la
    /// siguiente ya va por la nueva.
    async fn camino(&self) -> Option<Camino> {
        let abierto = Camino::abrir(self.salida.clone(), self.tor.clone()).await;
        abierto
            .map(|c| c.hasta_lo_privado(self.cierre.clone()))
            .map_err(|e| diario::anotar(PARTE, format_args!("sin camino: {e}")))
            .ok()
    }

    /// Abre esa dirección y dice cómo está hecha: para reconocer una fuente nueva. Lo que da no es para el asistente: lleva
    /// también lo que la página esconde.
    ///
    /// # Errors
    /// Como [`web::Ojos::leer`]. La red de casa y este Mac, tampoco aquí.
    pub async fn ver(&self, direccion: &str) -> Result<Vista, SinLeer> {
        let (ojos, url) = self.para(direccion).await?;
        #[cfg(test)]
        if let Some((_, webs)) = &self.de_mentira {
            return ojos.ver(&url, &**webs, PLAZO).await.map_err(por_que);
        }
        let camino = self.camino().await.ok_or(SinLeer::NoPuede)?;
        let plazo = self.plazo();
        ojos.ver(&url, &por(&camino), plazo).await.map_err(por_que)
    }

    async fn para(&self, direccion: &str) -> Result<(Arc<Ojos>, String), SinLeer> {
        // La persona puede haberla escrito sin «https://».
        let Entrada::Ir(url) = direccion::entender(direccion) else {
            return Err(SinLeer::NoPuede);
        };
        let ojos = self.ojos().await.ok_or(SinLeer::NoPuede)?;
        Ok((ojos, url))
    }

    async fn lo_leido(
        &self,
        leida: Result<Leida, undaload_ojos::SinLeer>,
        que: &str,
    ) -> Result<Leido, SinLeer> {
        match leida {
            Ok(l) => Ok(como_leido(l)),
            Err(undaload_ojos::SinLeer::Documento(d)) => {
                let leido = de_un_documento(d, que, self.lanzador.clone()).await;
                leido.map_err(|motivo| {
                    diario::anotar(PARTE, format_args!("documento: {motivo}"));
                    SinLeer::NoPuede
                })
            }
            Err(otro) => Err(por_que(otro)),
        }
    }

    /// La corta el operador: se lee entera por Tor, con lo que pida la página.
    async fn leer_por_tor(
        &self,
        ojos: &Arc<Ojos>,
        url: &str,
        que: &str,
        rodeo: &Rodeo,
    ) -> Result<Leido, SinLeer> {
        let camino = Camino::abrir(self.salida.clone(), Some(rodeo.camino()))
            .await
            .map_err(|e| {
                diario::anotar(PARTE, format_args!("sin camino: {e}"));
                SinLeer::NoPuede
            })?
            .hasta_lo_privado(self.cierre.clone());
        let leida = ojos.leer(url, &por(&camino), PLAZO_TOR).await;
        self.lo_leido(leida, que).await
    }

    fn plazo(&self) -> Duration {
        if self.tor.is_some() { PLAZO_TOR } else { PLAZO }
    }

    /// Las listas, para la próxima vez. Por su propio camino: el de una lectura se cierra con ella.
    fn poner_filtro_al_dia(&self) {
        let Some(filtro) = self.filtro.clone().filter(|_| !self.filtra_otro) else {
            return;
        };
        let (salida, tor) = (self.salida.clone(), self.tor.clone());
        tokio::spawn(async move {
            let Ok(camino) = Camino::abrir(salida, tor).await else {
                return;
            };
            if let Err(motivo) = puente::filtro_al_dia(&camino.recado(), &filtro).await {
                diario::anotar(PARTE, format_args!("listas: {motivo}"));
            }
        });
    }
}

pub(super) fn como_leido(l: Leida) -> Leido {
    Leido {
        texto: format!("{}\n\n{}", l.titulo, l.texto),
        sitio: l.sitio,
        marcos: Vec::new(),
    }
}

/// Lo que dice un documento de una web sobre `que`, con la página o la hoja en la que está cada cosa.
pub(super) async fn de_un_documento(
    d: Documento,
    que: &str,
    lanzador: Option<Lanzador>,
) -> Result<Leido, String> {
    let sitio = direccion::sitio(&d.direccion).unwrap_or_default();
    let suyo = DeUnaWeb {
        cuerpo: d.cuerpo,
        direccion: d.direccion,
        tipo: d.tipo,
        disposicion: d.disposicion,
    };
    let sacado =
        de_fuera::de_una_web(suyo, que.to_owned(), Some(DE_UN_DOCUMENTO), lanzador).await?;
    Ok(Leido {
        sitio,
        texto: sacado.seguido(DE_UN_DOCUMENTO),
        marcos: Vec::new(),
    })
}

/// Lo que hace falta para leer un documento que la persona tiene abierto en el navegador.
pub(super) struct DocumentoAbierto {
    /// Donde el navegador deja lo que hay que leer.
    espera: Option<PathBuf>,
    lanzador: Option<Lanzador>,
    /// A quién se le dice si no se puede leer.
    buzon: Buzon,
    trabajo: Option<u64>,
}

impl DocumentoAbierto {
    pub fn de(s: &State) -> Self {
        let carpeta = s.entorno.junto_a_ajustes("navegador");
        Self {
            espera: carpeta.map(|c| c.join("espera")),
            lanzador: s.visor.lanzador.clone(),
            buzon: s.entorno.buzon(),
            trabajo: super::en_marcha(s),
        }
    }

    /// Lo que dice sobre `que`. El archivo que ha dejado el navegador se borra al cogerlo. Si no se puede leer, se le dice a la
    /// persona cuál es y se le ofrece descargarlo; lo que vuelve es para el modelo, que no sabe qué pone.
    pub async fn leer(&self, dado: Contestado, que: &str) -> Result<Leido, String> {
        let Contestado::Documento {
            ruta,
            direccion,
            tipo,
            disposicion,
        } = dado
        else {
            return Err(SIN_LEER.to_owned());
        };
        // Para decírselo a ella, el que tiene: por el tipo se llamarían todos «documento.pdf».
        let llamado =
            |tipo: Option<&str>| documento::nombre_de(tipo, disposicion.as_deref(), &direccion);
        let nombre = Some(llamado(None)).filter(|n| !n.is_empty());
        let nombre = nombre.unwrap_or_else(|| llamado(Some(tipo.as_str())));
        let leido = match self.recoger(ruta).await {
            Some(cuerpo) => {
                let d = Documento {
                    cuerpo,
                    direccion: direccion.clone(),
                    tipo: Some(tipo),
                    disposicion,
                };
                de_un_documento(d, que, self.lanzador.clone()).await
            }
            None => Err(t!("No se puede abrir, o es demasiado grande.").to_owned()),
        };
        match leido {
            Ok(leido) => Ok(leido),
            Err(motivo) => Err(self.ofrecer_bajarlo(&nombre, direccion, &motivo).await),
        }
    }

    async fn recoger(&self, ruta: PathBuf) -> Option<Vec<u8>> {
        let espera = self.espera.clone()?;
        let hecho = tokio::task::spawn_blocking(move || puente::recoger_para_leer(&espera, &ruta));
        hecho.await.ok().flatten()
    }

    async fn ofrecer_bajarlo(&self, nombre: &str, direccion: String, motivo: &str) -> String {
        let Some(trabajo) = self.trabajo else {
            return SIN_LEER.to_owned();
        };
        let pedir = |que| self.buzon.enviar(Evento::Agente(trabajo, que));
        let nombre = dentro(nombre);
        pedir(Pedido::Cita {
            de: nombre.clone(),
            dicho: tf!("No he podido leer este documento. {motivo}"),
        });
        let tarjeta = Tarjeta {
            icono: &icons::MUNDO,
            que: tf!("Descargar «{nombre}»"),
            donde: tf!("De {}", direccion::sitio(&direccion).unwrap_or_default()),
            pasa: tf!("No he podido leerlo en el navegador. {motivo}"),
            verbo: t!("Descargarlo"),
            todo: None,
            envio: None,
            lista: Vec::new(),
            casillas: None,
        };
        let (responde, oye) = oneshot::channel();
        pedir(Pedido::Ofrecer(Box::new(tarjeta), responde));
        if let Ok(Ok(Respuesta::Si(_))) = tokio::time::timeout(PACIENCIA, oye).await {
            pedir(Pedido::BajarDeLaWeb(direccion));
            return format!("{SIN_LEER} Ha dicho que sí a descargarlo: lo tiene en «Añadir».");
        }
        SIN_LEER.to_owned()
    }
}

/// Para el modelo. El nombre no se le dice: lo ha puesto quien lo hizo.
const SIN_LEER: &str = "No se ha podido leer ese documento, y la persona ya lo sabe. No digas qué pone ni que está vacío.";

pub(crate) fn por(camino: &Camino) -> PorElCamino {
    PorElCamino {
        puerto: camino.puerto(),
        clave: camino.clave().to_owned(),
    }
}

fn por_que(fin: undaload_ojos::SinLeer) -> SinLeer {
    match fin {
        undaload_ojos::SinLeer::OtraWeb(cual) => SinLeer::OtraWeb(cual),
        // Eso lo pasa ella: se abre en el navegador, que es lo que se hace al no poder.
        undaload_ojos::SinLeer::Puerta(..) | undaload_ojos::SinLeer::Documento(_) => {
            SinLeer::NoPuede
        }
        undaload_ojos::SinLeer::NoPuede(motivo) => {
            // De qué web era no se apunta.
            diario::anotar(PARTE, motivo);
            SinLeer::NoPuede
        }
    }
}

async fn instalar(gestor: &GestorComponentes, buzon: &Buzon) -> Option<PathBuf> {
    let suyo = buzon.clone();
    let avisar = move |componente, estado| suyo.enviar(Evento::Componente(componente, estado));
    let puesto = gestor.asegurar_ojos(&avisar).await;
    puesto
        .map_err(|e| diario::anotar(PARTE, format_args!("no se instala: {e}")))
        .ok()
}

impl web::Ojos for EnLaJaula {
    async fn leer(&self, direccion: &str, que: &str) -> Result<Leido, SinLeer> {
        let (ojos, url) = self.para(direccion).await?;
        #[cfg(test)]
        if let Some((_, webs)) = &self.de_mentira {
            let leida = ojos.leer(&url, &**webs, PLAZO).await;
            return self.lo_leido(leida, que).await;
        }
        if let Some(rodeo) = self.cortadas.as_ref().and_then(|c| c.recordada(&url)) {
            return self.leer_por_tor(&ojos, &url, que, &rodeo).await;
        }
        let camino = self.camino().await.ok_or(SinLeer::NoPuede)?;
        let leida = ojos.leer(&url, &por(&camino), self.plazo()).await;
        let leido = self.lo_leido(leida, que).await;
        let (Err(SinLeer::NoPuede), Some(cortadas)) = (&leido, &self.cortadas) else {
            return leido;
        };
        match cortadas.tras_fallar(&url).await {
            Paso::PorTor(rodeo) => {
                self.buzon.enviar(Evento::AbiertaPorTor(
                    direccion::sitio(&url).unwrap_or_default(),
                ));
                self.leer_por_tor(&ojos, &url, que, &rodeo).await
            }
            Paso::NoEsCorte | Paso::HayQuePreguntar | Paso::TorNoPuede(_) => leido,
        }
    }
}

#[cfg(test)]
mod tests {
    use undaload_brain::agente::web::Ojos as _;

    use super::*;
    use crate::runtime::Entorno;

    fn con(gestor: GestorComponentes) -> EnLaJaula {
        EnLaJaula {
            abiertos: Abiertos::default(),
            gestor: Some(gestor),
            salida: Salida::default(),
            tor: None,
            cortadas: None,
            cierre: None,
            filtro: None,
            filtra_otro: false,
            buzon: Entorno::aislado().buzon(),
            lanzador: None,
            de_mentira: None,
        }
    }

    #[tokio::test]
    async fn sin_el_programa_se_dice_al_momento_y_se_pide_una_sola_vez() {
        let dir = std::env::temp_dir().join(format!("undaload-ui-ojos-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // Uno en el que no se puede instalar: ni se intenta salir a por él.
        let mac = undaload_sistema::SistemaMac::nuevo(
            undaload_sistema::VersionMac::nueva(27, 0, 0),
            undaload_sistema::Arquitectura::X86_64,
        );
        let gestor = GestorComponentes::nuevo(&dir)
            .solo_en_carpeta(true)
            .con_sistema(mac);
        let suyo = con(gestor);
        for _ in 0..2 {
            let fin = suyo.leer("https://web.example/", "").await;
            assert_eq!(fin, Err(SinLeer::NoPuede));
        }
        assert!(suyo.abiertos.0.lock().await.pedido);
        assert_eq!(suyo.leer("dos palabras", "").await, Err(SinLeer::NoPuede));
    }

    /// Con Tor va todo por ahí, con el nombre sin preguntar y cada lectura por su circuito. Con la VPN caída no se prueba por
    /// otro sitio.
    #[tokio::test]
    async fn lo_que_pide_una_pagina_sale_por_donde_ella_ha_elegido() {
        use undaload_ojos::{Pide, SinTraer, Trae as _};
        let pide = || Pide {
            url: "https://web.example/a".parse().expect("dirección"),
            metodo: "POST".to_owned(),
            cabeceras: Vec::new(),
            cuerpo: Some(b"n=ana".to_vec()),
            principal: false,
        };
        let pedidos: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
        let suyos = pedidos.clone();
        let tor: PorTor = Arc::new(move |quien, servidor, puerto, _| {
            let suyo = format!("{quien} {servidor}:{puerto}");
            suyos.lock().expect("candado").push(suyo);
            Box::pin(async { Err(std::io::ErrorKind::ConnectionRefused.into()) })
        });
        let camino = Camino::abrir(Salida::default(), Some(tor))
            .await
            .expect("abre");
        for _ in 0..2 {
            let recadero = por(&camino).empezar().expect("hay");
            assert_eq!(recadero.traer(pide()).await, Err(SinTraer::NoSalio));
        }
        let pedidos = pedidos.lock().expect("candado").clone();
        assert_eq!(pedidos.len(), 2, "{pedidos:?}");
        assert!(
            pedidos.iter().all(|p| p.ends_with(" web.example:443")),
            "{pedidos:?}"
        );
        assert_ne!(pedidos[0], pedidos[1], "las dos por el mismo circuito");

        let caida = Salida::por(Some("utun-que-no-existe".to_owned()));
        let camino = Camino::abrir(caida, None).await.expect("abre");
        let recadero = por(&camino).empezar().expect("hay");
        assert_eq!(recadero.traer(pide()).await, Err(SinTraer::NoSalio));
    }

    /// Las de `UNDALOAD_WEBS`, una por línea, por el camino de verdad y con el programa que haya en `UNDALOAD_OJOS_EN`.
    /// Escribe lo que ha leído en `UNDALOAD_LEIDO`.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "en vivo: lee webs de Internet"]
    async fn en_vivo_se_leen_webs() {
        let de = |v: &str| std::env::var(v).unwrap_or_else(|_| panic!("falta {v}"));
        let gestor = GestorComponentes::nuevo(de("UNDALOAD_OJOS_EN")).solo_en_carpeta(true);
        let suyo = con(gestor.clone());
        gestor.asegurar_ojos(&|_, _| {}).await.expect("está");
        let mut sale = String::new();
        for url in de("UNDALOAD_WEBS").lines() {
            let desde = std::time::Instant::now();
            let leido = suyo.leer(url, "").await;
            let tarda = desde.elapsed().as_millis();
            let fila = serde_json::json!({
                "url": url, "ms": tarda, "fin": leido.as_ref().err().map(|e| format!("{e:?}")),
                "texto": leido.map(|l| l.texto).unwrap_or_default(),
            });
            sale.push_str(&format!("{fila}\n"));
        }
        std::fs::write(de("UNDALOAD_LEIDO"), sale).expect("se guarda");
    }
}
