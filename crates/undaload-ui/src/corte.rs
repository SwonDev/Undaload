//! Las webs que corta el operador se abren por Tor: al buscar en Internet, al leer una para el asistente y en el navegador.
//! Quién nota el corte es [`undaload_engines::corte`]. Aquí se decide si se puede, se enciende Tor solo para eso y se apaga
//! cuando nadie lo usa.
//!
//! No tiene que ver con la búsqueda privada, que sigue mandando: con ella puesta aquí no hay nada que hacer. Tampoco con las
//! fuentes de descarga, que llevan lo suyo. Lo que va por este camino va sin las sesiones ni las claves de la persona.

use std::io;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use undaload_engines::camino::{Flujo, PorTor};
use undaload_engines::corte::{Indicio, Sabidas, Sonda};
use undaload_engines::fallos::Diciendo as _;
use undaload_engines::salida::Salida;
use undaload_navega::direccion;
use undaload_sistema::diario;
use undaload_sources::net::{HttpTransport, url_es_local};
use undaload_sources::{EstadoTor, RedPrivada};

use crate::errores::{Aviso, Lleva};
use crate::runtime;
use crate::state::{State, Tono};

textos! { /// Lo que se le dice a la persona cuando se hace.
pub(crate) const LA_ABRO_POR_TOR: &str = t!("Tu operador corta esta web; la abro por Tor"); }

/// Lo que tarda Tor en entrar la primera vez, con margen.
const PARA_ENTRAR: Duration = Duration::from_secs(45);
/// Sin que nadie lo use, se apaga.
const SOBRA: Duration = Duration::from_secs(10 * 60);
const REPASO: Duration = Duration::from_secs(30);

/// Qué se hace con una web que corta el operador.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Quiere {
    No,
    #[default]
    Preguntar,
    Si,
}

/// Lo que vale ahora: lo que haya dicho la persona o, si no ha dicho nada, lo de esta copia.
pub(crate) fn quiere(s: &State) -> Quiere {
    match s.preferencias.si_la_cortan {
        Some(true) => Quiere::Si,
        Some(false) => Quiere::No,
        None => Quiere::Preguntar,
    }
}

/// Lo ha dicho la persona, en Ajustes o cuando se le ha preguntado.
pub(crate) fn elegir(s: &mut State, si: bool) {
    runtime::preferir(s, |p| p.si_la_cortan = Some(si));
    al_dia(s);
}

/// Lo elegido, para quien lee y busca.
pub(crate) fn al_dia(s: &State) {
    s.entorno.infra().cortadas().poner(quiere(s));
}

/// Puede que el operador corte una web, y no se sabe si la persona quiere abrirlas por Tor. Se pregunta una vez.
pub(crate) fn preguntar(s: &mut State, sitio: &str) {
    if s.preferencias.privada || quiere(s) != Quiere::Preguntar {
        return;
    }
    s.poner_aviso(Aviso {
        texto: tf!("Puede que tu operador corte {sitio}"),
        detalle: t!("Las que corte se pueden abrir por Tor, sin tus sesiones ni tus claves.")
            .to_owned(),
        tono: Tono::Ojo,
        hasta: None,
        lleva: Some(Lleva::AbrirCortadas),
    });
}

/// Qué ha pasado con una web que no se ha abierto.
#[derive(Clone, Debug)]
pub(crate) enum Paso {
    /// No es cosa del operador: está caída, la dirección no existe o ha contestado ella.
    NoEsCorte,
    /// La corta, y por Tor sí va.
    PorTor(Rodeo),
    /// Puede que la corte. Lo dirá la persona, y ya se le ha preguntado.
    HayQuePreguntar,
    /// La corta, y Tor no puede, con por qué.
    TorNoPuede(String),
}

/// Lo que sabe de las webs que se cortan. Uno para toda la app; sus copias saben lo mismo.
#[derive(Clone)]
pub(crate) struct Cortadas(Arc<Dentro>);

struct Dentro {
    salida: Salida,
    tor: Option<RedPrivada>,
    /// La búsqueda privada, o que Tor lo haya encendido otra parte de la app.
    privada: Arc<AtomicBool>,
    /// Para no apagar Tor mientras otro lo enciende.
    al_cambiar: Arc<Mutex<()>>,
    quiere: AtomicU8,
    sabidas: Sabidas,
    sonda: OnceLock<Option<Sonda>>,
    uso: Uso,
    /// Alguien mira si sobra.
    vigilando: AtomicBool,
    preguntar: OnceLock<Box<dyn Fn(String) + Send + Sync>>,
}

#[derive(Default)]
struct Uso {
    abiertas: AtomicUsize,
    ultimo: Mutex<Option<Instant>>,
}

impl Uso {
    fn ultimo(&self) -> MutexGuard<'_, Option<Instant>> {
        self.ultimo.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn tocar(&self) {
        *self.ultimo() = Some(Instant::now());
    }

    fn sobra(&self) -> bool {
        self.abiertas.load(Ordering::Acquire) == 0
            && self.ultimo().is_none_or(|u| u.elapsed() > SOBRA)
    }
}

/// De qué web es, si es de las que puede cortar un operador: de Internet y cifrada.
fn servidor(url: &str) -> Option<String> {
    let suya = reqwest::Url::parse(url.trim()).ok()?;
    let host = suya.host_str()?.to_ascii_lowercase();
    // Una dirección sin nombre no la corta el DNS ni se sabe de quién es su certificado.
    let con_nombre = matches!(suya.domain(), Some(d) if d.contains('.'));
    (suya.scheme() == "https"
        && suya.port_or_known_default() == Some(443)
        && con_nombre
        && !host.ends_with(".onion")
        && !url_es_local(url))
    .then_some(host)
}

impl Cortadas {
    pub(crate) fn nuevas(
        salida: Salida,
        tor: Option<RedPrivada>,
        privada: Arc<AtomicBool>,
        al_cambiar: Arc<Mutex<()>>,
    ) -> Self {
        Self(Arc::new(Dentro {
            salida,
            tor,
            privada,
            al_cambiar,
            quiere: AtomicU8::new(Quiere::No as u8),
            sabidas: Sabidas::default(),
            sonda: OnceLock::new(),
            uso: Uso::default(),
            vigilando: AtomicBool::new(false),
            preguntar: OnceLock::new(),
        }))
    }

    #[cfg(test)]
    fn con_sonda(self, sonda: Sonda) -> Self {
        let _ = self.0.sonda.set(Some(sonda));
        self
    }

    fn poner(&self, quiere: Quiere) {
        self.0.quiere.store(quiere as u8, Ordering::Release);
    }

    fn quiere(&self) -> Quiere {
        match self.0.quiere.load(Ordering::Acquire) {
            q if q == Quiere::Si as u8 => Quiere::Si,
            q if q == Quiere::Preguntar as u8 => Quiere::Preguntar,
            _ => Quiere::No,
        }
    }

    /// Cómo se le pregunta a la persona.
    pub(crate) fn al_preguntar(&self, como: impl Fn(String) + Send + Sync + 'static) {
        let _ = self.0.preguntar.set(Box::new(como));
    }

    /// ¿Hay algo que hacer? En privado manda lo suyo, y con una VPN o un proxy no es el operador quien corta.
    fn vale(&self) -> bool {
        self.0.tor.is_some()
            && !self.0.privada.load(Ordering::Acquire)
            && self.0.salida.interfaz().is_none()
            && self.quiere() != Quiere::No
    }

    /// Ya se sabe que esa la cortan: por dónde ir sin probar antes por la conexión normal.
    pub(crate) fn recordada(&self, url: &str) -> Option<Rodeo> {
        let host = servidor(url).filter(|_| self.vale() && self.quiere() == Quiere::Si)?;
        (self.0.sabidas.de(&host) == Some(true)).then(|| self.rodeo())
    }

    /// Esa no se ha abierto: ¿es que la corta el operador? Si hay que preguntárselo a la persona, se le pregunta.
    pub(crate) async fn tras_fallar(&self, url: &str) -> Paso {
        let paso = self.mirar(url, || {}).await;
        if matches!(paso, Paso::HayQuePreguntar)
            && let (Some(preguntar), Some(sitio)) = (self.0.preguntar.get(), direccion::sitio(url))
        {
            preguntar(sitio);
        }
        paso
    }

    /// Lo mismo sin preguntar, para quien lo pregunta él. Avisa con `prueba` justo antes de probar por Tor, que tarda.
    pub(crate) async fn mirar(&self, url: &str, prueba: impl FnOnce()) -> Paso {
        let Some(host) = servidor(url).filter(|_| self.vale()) else {
            return Paso::NoEsCorte;
        };
        match self.0.sabidas.de(&host) {
            Some(false) => return Paso::NoEsCorte,
            Some(true) if self.quiere() == Quiere::Si => return Paso::PorTor(self.rodeo()),
            _ => {}
        }
        let sonda = self
            .0
            .sonda
            .get_or_init(|| Sonda::nueva().map_err(|e| diario::anotar("corte", e)).ok());
        let Some(sonda) = sonda else {
            return Paso::NoEsCorte;
        };
        let Some(indicio) = sonda.mirar(&self.0.salida, &host).await else {
            return Paso::NoEsCorte;
        };
        if self.quiere() == Quiere::Preguntar {
            return Paso::HayQuePreguntar;
        }
        prueba();
        if let Err(motivo) = self.0.clone().entrar().await {
            // Solo se dice que la corta si lo ha dicho el propio operador: lo demás se queda en que no se ha abierto.
            return if indicio == Indicio::AUnAviso {
                Paso::TorNoPuede(motivo)
            } else {
                Paso::NoEsCorte
            };
        }
        let rodeo = self.rodeo();
        let cortada = sonda.llega_por(&rodeo.camino(), &host).await;
        // Mientras se miraba pudo encenderse la búsqueda privada, o decir la persona que no.
        if !self.vale() {
            return Paso::NoEsCorte;
        }
        self.0.sabidas.apuntar(&host, cortada);
        if cortada {
            Paso::PorTor(rodeo)
        } else {
            Paso::NoEsCorte
        }
    }

    fn rodeo(&self) -> Rodeo {
        Rodeo(self.0.clone())
    }

    /// El del navegador, que se abre antes de saber si hará falta. Solo lleva algo con el sí de la persona.
    pub(crate) fn para_el_navegador(&self) -> PorTor {
        self.rodeo().camino()
    }
}

impl Dentro {
    fn se_puede(&self) -> bool {
        !self.privada.load(Ordering::Acquire)
            && self.quiere.load(Ordering::Acquire) == Quiere::Si as u8
    }

    /// Enciende Tor si no lo está, y espera a que haya entrado.
    async fn entrar(self: Arc<Self>) -> Result<(), String> {
        let tor = self
            .tor
            .as_ref()
            .ok_or(t!("La búsqueda privada no está disponible"))?;
        self.uso.tocar();
        if tor.estado().esta_lista() {
            self.clone().vigilar();
            return Ok(());
        }
        let entra = async {
            if tor.estado() == EstadoTor::Apagada {
                self.clone().vigilar();
                return tor.encender(|_| {}).await;
            }
            let mut mira = tor.mirar();
            loop {
                match mira.borrow_and_update().clone() {
                    EstadoTor::Lista => return Ok(()),
                    EstadoTor::Fallo(motivo) => return Err(motivo),
                    EstadoTor::Apagada => return Err(t!("se ha apagado").to_owned()),
                    EstadoTor::Conectando(_) | EstadoTor::Volviendo => {}
                }
                if mira.changed().await.is_err() {
                    return Err(t!("se ha apagado").to_owned());
                }
            }
        };
        tokio::time::timeout(PARA_ENTRAR, entra)
            .await
            .diciendo("corte", t!("no ha entrado a tiempo"))
            .flatten()
    }

    /// Lo apaga cuando lleva un rato sin que nadie lo use, si nadie más lo quiere encendido.
    fn vigilar(self: Arc<Self>) {
        if self.vigilando.swap(true, Ordering::AcqRel) {
            return;
        }
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(REPASO).await;
                let _solo_uno = self
                    .al_cambiar
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                let de_otro = self.privada.load(Ordering::Acquire);
                if !de_otro && !self.uso.sobra() {
                    continue;
                }
                self.vigilando.store(false, Ordering::Release);
                if let Some(tor) = self.tor.as_ref().filter(|_| !de_otro) {
                    tor.apagar();
                }
                return;
            }
        });
    }
}

/// Por dónde se va a una web que corta el operador. Sin galletas, sin claves y sin preguntar el nombre fuera de Tor.
#[derive(Clone)]
pub(crate) struct Rodeo(Arc<Dentro>);

impl std::fmt::Debug for Rodeo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Rodeo")
    }
}

impl Rodeo {
    /// Para un [`undaload_engines::camino::Camino`].
    pub(crate) fn camino(&self) -> PorTor {
        let suyo = self.0.clone();
        Arc::new(move |quien, servidor, puerto, plazo| {
            let suyo = suyo.clone();
            Box::pin(async move {
                if !suyo.se_puede() {
                    return Err(io::ErrorKind::PermissionDenied.into());
                }
                let entra = suyo.clone().entrar().await;
                entra.map_err(|motivo| {
                    diario::anotar("corte", motivo);
                    io::ErrorKind::HostUnreachable
                })?;
                let tor = suyo.tor.as_ref().ok_or(io::ErrorKind::HostUnreachable)?;
                let conexion = tor
                    .conectar(&format!("cortada-{quien}"), &servidor, puerto, plazo)
                    .await
                    .map_err(|_| io::ErrorKind::HostUnreachable)?;
                let contada: Box<dyn Flujo> = Box::new(Contada::nueva(conexion, suyo));
                Ok(contada)
            })
        })
    }

    /// Para pedir algo suelto, sin abrir la página. Cada `etiqueta` va por sus circuitos.
    pub(crate) fn transporte(
        &self,
        etiqueta: &str,
        plazo: Duration,
    ) -> Option<Arc<dyn HttpTransport>> {
        let tor = self.0.tor.as_ref().filter(|_| self.0.se_puede())?;
        self.0.uso.tocar();
        Some(Arc::new(
            tor.transporte_aislado(format!("cortada-{etiqueta}"), plazo),
        ))
    }
}

/// Una conexión que cuenta mientras dura: con alguna abierta no se apaga Tor.
struct Contada<T> {
    dentro: T,
    de: Arc<Dentro>,
}

impl<T> Contada<T> {
    fn nueva(dentro: T, de: Arc<Dentro>) -> Self {
        de.uso.abiertas.fetch_add(1, Ordering::AcqRel);
        Self { dentro, de }
    }
}

impl<T> Drop for Contada<T> {
    fn drop(&mut self) {
        self.de.uso.tocar();
        self.de.uso.abiertas.fetch_sub(1, Ordering::AcqRel);
    }
}

impl<T: AsyncRead + Unpin> AsyncRead for Contada<T> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        en: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.dentro).poll_read(cx, en)
    }
}

impl<T: AsyncWrite + Unpin> AsyncWrite for Contada<T> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        que: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.dentro).poll_write(cx, que)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.dentro).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.dentro).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WEB: &str = "https://cortada.example/a?b=1";

    /// Con Tor de mentira. Lo segundo es cuántas veces se ha encendido.
    fn cortadas(
        quiere: Quiere,
        indicio: Option<Indicio>,
        por_tor: bool,
    ) -> (Cortadas, Arc<AtomicUsize>) {
        let arranques = Arc::<AtomicUsize>::default();
        let cuenta = arranques.clone();
        let tor = RedPrivada::de_ensayo(
            move || {
                cuenta.fetch_add(1, Ordering::Relaxed);
            },
            |_| tokio::io::duplex(64).0,
        );
        let sonda = Sonda::de_ensayo(indicio, por_tor).expect("sonda");
        let suyas = Cortadas::nuevas(Salida::default(), Some(tor), Arc::default(), Arc::default())
            .con_sonda(sonda);
        suyas.poner(quiere);
        (suyas, arranques)
    }

    #[tokio::test]
    async fn la_que_se_corta_va_por_tor_y_se_recuerda() {
        let (c, arranques) = cortadas(Quiere::Si, Some(Indicio::DeGolpe), true);
        assert!(c.recordada(WEB).is_none(), "aún no se sabe");
        let paso = c.tras_fallar(WEB).await;
        assert!(matches!(paso, Paso::PorTor(_)), "{paso:?}");
        assert!(c.recordada("https://CORTADA.example/otra").is_some());
        assert!(c.recordada("https://otra.example/").is_none());
        assert_eq!(arranques.load(Ordering::Relaxed), 1);
        // Si la persona dice que no, o enciende la búsqueda privada, deja de valer en el acto.
        c.poner(Quiere::No);
        assert!(c.recordada(WEB).is_none());
        assert!(matches!(c.tras_fallar(WEB).await, Paso::NoEsCorte));
        c.poner(Quiere::Si);
        c.0.privada.store(true, Ordering::Release);
        assert!(c.recordada(WEB).is_none());
        assert!(matches!(c.tras_fallar(WEB).await, Paso::NoEsCorte));
    }

    /// Una web caída no enciende Tor. Si solo lo parece y por Tor tampoco va, no se dice que la corten ni se insiste.
    #[tokio::test]
    async fn una_caida_no_enciende_tor() {
        let (c, arranques) = cortadas(Quiere::Si, None, true);
        assert!(matches!(c.tras_fallar(WEB).await, Paso::NoEsCorte));
        assert_eq!(arranques.load(Ordering::Relaxed), 0);
        let (c, arranques) = cortadas(Quiere::Si, Some(Indicio::SinNombre), false);
        for _ in 0..2 {
            assert!(matches!(c.tras_fallar(WEB).await, Paso::NoEsCorte));
        }
        assert_eq!(arranques.load(Ordering::Relaxed), 1);
        assert!(c.recordada(WEB).is_none());
    }

    /// Sin que la persona lo haya dicho no se enciende nada, y se le pregunta.
    #[tokio::test]
    async fn sin_su_si_se_pregunta_y_no_se_enciende() {
        let (c, arranques) = cortadas(Quiere::Preguntar, Some(Indicio::AUnAviso), true);
        let preguntado: Arc<Mutex<Vec<String>>> = Arc::default();
        let suyo = preguntado.clone();
        c.al_preguntar(move |sitio| suyo.lock().expect("candado").push(sitio));
        assert!(matches!(c.tras_fallar(WEB).await, Paso::HayQuePreguntar));
        assert_eq!(*preguntado.lock().expect("candado"), ["cortada.example"]);
        // El navegador lo pregunta él.
        assert!(matches!(c.mirar(WEB, || {}).await, Paso::HayQuePreguntar));
        assert_eq!(preguntado.lock().expect("candado").len(), 1);
        assert_eq!(arranques.load(Ordering::Relaxed), 0);
        let pide = c.para_el_navegador();
        let fin = pide(
            "x".into(),
            "cortada.example".into(),
            443,
            Duration::from_secs(1),
        )
        .await;
        assert_eq!(
            fin.err().map(|e| e.kind()),
            Some(io::ErrorKind::PermissionDenied)
        );
        c.poner(Quiere::Si);
        assert!(matches!(c.mirar(WEB, || {}).await, Paso::PorTor(_)));
    }

    #[test]
    fn solo_las_webs_cifradas_y_de_fuera() {
        for (url, de) in [
            ("https://Web.example/a", Some("web.example")),
            ("https://web.example:8443/", None),
            ("http://web.example/", None),
            ("https://192.168.1.1/", None),
            ("https://203.0.113.7/", None),
            ("https://nas.local/", None),
            ("https://abcdefabcdefabcd.onion/", None),
            ("https://localhost/", None),
            ("ftp://web.example/", None),
        ] {
            assert_eq!(servidor(url).as_deref(), de, "{url}");
        }
    }

    /// Mientras hay algo abierto no sobra; recién usado, tampoco.
    #[test]
    fn tor_no_se_apaga_mientras_se_usa() {
        let uso = Uso::default();
        assert!(uso.sobra());
        uso.tocar();
        assert!(!uso.sobra());
        *uso.ultimo() = Instant::now().checked_sub(SOBRA + Duration::from_secs(1));
        assert!(uso.sobra());
        uso.abiertas.store(1, Ordering::Release);
        assert!(!uso.sobra());
    }

    /// Lo que dice la persona manda sobre lo de fábrica, se guarda y le llega a quien busca y lee.
    #[test]
    fn lo_que_dice_la_persona_se_guarda_y_vale_ya() {
        let mut s = State::default();
        let de_fabrica = Quiere::Preguntar;
        assert_eq!(quiere(&s), de_fabrica);
        for (si, vale) in [(true, Quiere::Si), (false, Quiere::No)] {
            elegir(&mut s, si);
            assert_eq!(s.preferencias.si_la_cortan, Some(si));
            assert_eq!(quiere(&s), vale);
            assert_eq!(s.entorno.infra().cortadas().quiere(), vale);
        }
        // Dicho que no, no se vuelve a preguntar.
        s.aviso = None;
        preguntar(&mut s, "web.example");
        assert!(s.aviso.is_none());
    }
}
