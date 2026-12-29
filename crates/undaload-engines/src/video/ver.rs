//! Ver una publicación sin esperar a bajarla. Casi todas se piden a su web por donde se quieren ver, en
//! [`super::lejos`]. Con las demás, `yt-dlp` la va escribiendo por su salida y ffmpeg la
//! parte en trozos, que se sirven al reproductor conforme llegan: solo se puede ir a lo que ha llegado o, si se sabe
//! cuánto dura, volver a traerla desde otro segundo. `yt-dlp` sigue saliendo solo por
//! su túnel y ffmpeg no sale a la red; el reproductor solo habla con este Mac. Al soltar [`EnLinea`]
//! se paran los dos y se borra lo escrito.

use std::sync::atomic::AtomicU64;

use super::lejos::{Directa, Servida};
use super::*;

/// La lista de trozos que lee el reproductor.
pub(crate) const LISTA: &str = "lista.m3u8";
/// Carpeta, entre los datos, de lo que se está viendo.
pub(super) const CARPETA_VIENDO: &str = "viendo";
/// Cuánto se espera al primer trozo.
const ESPERA_PRIMERO: Duration = Duration::from_secs(60);

/// Para ver basta 720p y arranca antes: lo que ya trae imagen y sonido juntos.
const JUNTOS: &str = "b[height<=?720]";
/// Cuando van aparte, la imagen (H.264 antes que otra cosa) y el sonido por separado: unirlos al
/// vuelo lo haría ffmpeg saliendo él a la red, y desde su caja no puede.
const IMAGEN: &str = "bv*[height<=?720][vcodec^=avc]/bv*[height<=?720]";
const SONIDO: &str = "ba[acodec^=mp4a]/ba";
/// Lo mismo de una vez, para leerlo. Lo del final, para la que no publica nada tan pequeño.
const PARA_VER: &str = "b[height<=?720]/(bv*[height<=?720][vcodec^=avc]/bv*[height<=?720])+(ba[acodec^=mp4a]/ba)/bv*+ba/b";
/// Lo que abre cualquier reproductor y cabe en los trozos.
pub(super) const ORDEN: &str = "vcodec:h264,acodec:aac";
/// La ficha ya leída, para no pedir la página otra vez.
const FICHA: &str = "ficha.json";
/// El archivo con el sonido, junto a los trozos.
const ARCHIVO_SONIDO: &str = "sonido";
/// Segundos que tiene que haber antes de enseñar nada: con uno solo, un troceado que falla enseguida
/// pasaría por bueno.
const PARA_EMPEZAR: f64 = 3.0;
/// Cada cuánto se mira cuánto ha llegado.
const ENTRE_CUENTAS: Duration = Duration::from_millis(500);
/// Sin que llegue nada en este tiempo, no va a llegar más.
const SIN_LLEGAR: Duration = Duration::from_secs(60);
const TARDA: &str = "La página tarda demasiado en contestar; prueba más tarde";

/// El error de [`crate::Result`].
type Fallido = Box<dyn std::error::Error + Send + Sync>;

/// Por qué no salió un intento de ver algo.
enum Sin {
    /// La página no tiene el formato pedido: puede tener otro.
    Formato,
    /// Lo que ha dicho `yt-dlp` de ella.
    Pagina(Fallo),
    /// Lo que se le dice a la persona.
    Otro(Fallido),
}

impl Sin {
    fn explicado(self) -> Fallido {
        match self {
            Self::Formato => "Esa página no publica un formato que se pueda ver aquí".into(),
            Self::Pagina(fallo) => super::errores::al_verlo(fallo.para_ahora()).into(),
            Self::Otro(error) => error,
        }
    }
}

impl<E: Into<Fallido>> From<E> for Sin {
    fn from(error: E) -> Self {
        Self::Otro(error.into())
    }
}

/// Cuánto ha llegado de una publicación.
#[derive(Debug, Default)]
struct Llegado {
    milisegundos: AtomicU64,
    entera: AtomicBool,
    parada: AtomicBool,
}

/// Va contando lo que llega hasta que está entera. Al soltarlo deja de mirar.
pub(super) struct Cuenta {
    llegado: Arc<Llegado>,
    tarea: tokio::task::JoinHandle<()>,
}

impl Cuenta {
    pub(super) fn de(lista: PathBuf) -> Self {
        let llegado = Arc::new(Llegado::default());
        let suyo = llegado.clone();
        let tarea = tokio::spawn(async move {
            let (mut antes, mut desde) = (0, Instant::now());
            loop {
                let texto = tokio::fs::read_to_string(&lista).await.unwrap_or_default();
                let ahora = (segundos_listados(&texto) * 1_000.0) as u64;
                if ahora > antes {
                    (antes, desde) = (ahora, Instant::now());
                    suyo.milisegundos.store(ahora, Ordering::Release);
                }
                suyo.parada
                    .store(desde.elapsed() > SIN_LLEGAR, Ordering::Release);
                if texto.contains("#EXT-X-ENDLIST") {
                    suyo.parada.store(false, Ordering::Release);
                    suyo.entera.store(true, Ordering::Release);
                    return;
                }
                tokio::time::sleep(ENTRE_CUENTAS).await;
            }
        });
        Self { llegado, tarea }
    }
}

impl Drop for Cuenta {
    fn drop(&mut self) {
        self.tarea.abort();
    }
}

/// Quién la trae.
pub(super) enum Llega {
    /// Una página, por `yt-dlp`.
    Pagina(#[expect(dead_code, reason = "al soltarlo se para")] Proceso),
    /// La propia app, y lo que dice que suena.
    Emisora(
        #[expect(dead_code, reason = "al soltarla se deja de escuchar")] super::emisora::Mientras,
        crate::directa::Suena,
    ),
    /// El que la parte, por el túnel o por un paso solo suyo.
    Suelta(#[expect(dead_code, reason = "al soltarlo se cierra")] Option<super::emisora::Mientras>),
}

/// Lo que se va trayendo, y quién lo trae.
struct DeCorrido {
    cuenta: Cuenta,
    // En este orden: primero cae lo que la trae y después se borra donde escribía.
    llega: Llega,
    _ffmpeg: Proceso,
    carpeta: Borrar,
}

/// Cómo se está viendo.
enum De {
    /// Se va trayendo de corrido.
    Corrido(Box<DeCorrido>),
    /// Se le pide a su web por donde se quiere ver.
    Web(Box<Directa>),
}

/// Una publicación que se está viendo.
pub struct EnLinea {
    de: De,
    dura: Option<f64>,
    /// Segundo desde el que se ha traído.
    desde: f64,
    por_tramos: bool,
    _cuenta: Option<Arc<Prestada>>,
}

impl std::fmt::Debug for EnLinea {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EnLinea").finish_non_exhaustive()
    }
}

impl EnLinea {
    pub(super) fn nueva(cuenta: Cuenta, llega: Llega, ffmpeg: Proceso, carpeta: Borrar) -> Self {
        Self {
            de: De::Corrido(Box::new(DeCorrido {
                cuenta,
                llega,
                _ffmpeg: ffmpeg,
                carpeta,
            })),
            dura: None,
            desde: 0.0,
            por_tramos: false,
            _cuenta: None,
        }
    }

    fn de_su_web(directa: Directa, cuenta: Option<Arc<Prestada>>) -> Self {
        Self {
            dura: directa.dura,
            de: De::Web(Box::new(directa)),
            desde: 0.0,
            por_tramos: false,
            _cuenta: cuenta,
        }
    }

    /// Se puede ir a cualquier segundo, haya llegado o no.
    #[must_use]
    pub fn a_cualquier_segundo(&self) -> bool {
        matches!(self.de, De::Web(_))
    }

    /// Los segundos que su web pide esperar antes de darle otro sitio, si los pide.
    #[must_use]
    pub fn pide_esperar(&self) -> Option<u64> {
        match &self.de {
            De::Web(d) => d.imagen.pide_esperar().map(|d| d.as_secs()),
            De::Corrido(_) => None,
        }
    }

    /// Lo que está más allá de lo que ha llegado se puede traer empezando por ahí.
    #[must_use]
    pub fn por_tramos(&self) -> bool {
        self.por_tramos
    }

    /// Lo que dura, si lo dice su página.
    #[must_use]
    pub fn dura(&self) -> Option<f64> {
        self.dura
    }

    /// Segundo desde el que se ha traído: lo de antes no está.
    #[must_use]
    pub fn desde(&self) -> f64 {
        self.desde
    }

    /// Se sirve en una lista de trozos, y no en un archivo.
    #[must_use]
    pub fn es_lista(&self) -> bool {
        match &self.de {
            De::Corrido(_) => true,
            De::Web(d) => matches!(d.imagen, Servida::Lista(_)),
        }
    }

    /// Lo que se sirve al reproductor y, si va aparte, su sonido. Nada si se va trayendo a una carpeta.
    pub(crate) fn servida(&self) -> Option<(&Servida, Option<&Servida>)> {
        match &self.de {
            De::Corrido(_) => None,
            De::Web(d) => Some((&d.imagen, d.sonido.as_ref())),
        }
    }

    /// Lo que suena ahora, si lo dice la emisora.
    #[must_use]
    pub fn suena(&self) -> Option<String> {
        match &self.de {
            De::Corrido(c) => match &c.llega {
                Llega::Emisora(_, suena) => bloquear(suena).clone(),
                _ => None,
            },
            De::Web(_) => None,
        }
    }

    /// Donde van cayendo los trozos, si se va trayendo.
    #[must_use]
    pub fn carpeta(&self) -> Option<&Path> {
        self.llegado_de().map(|(_, carpeta)| carpeta)
    }

    fn llegado_de(&self) -> Option<(&Llegado, &Path)> {
        match &self.de {
            De::Corrido(c) => Some((&c.cuenta.llegado, &c.carpeta.0)),
            De::Web(_) => None,
        }
    }

    /// Hasta qué segundo se puede ver ya.
    #[must_use]
    pub fn llegado(&self) -> f64 {
        let hay = self
            .llegado_de()
            .map_or(0, |(l, _)| l.milisegundos.load(Ordering::Acquire));
        self.desde + hay as f64 / 1_000.0
    }

    /// Ha llegado entera: lo que hay es lo que dura.
    #[must_use]
    pub fn entera(&self) -> bool {
        self.llegado_de()
            .is_some_and(|(l, _)| l.entera.load(Ordering::Acquire))
    }

    /// Lleva un rato sin llegar nada y no está entera.
    #[must_use]
    pub fn parada(&self) -> bool {
        self.llegado_de()
            .is_some_and(|(l, _)| l.parada.load(Ordering::Acquire))
    }
}

pub(super) struct Borrar(pub(super) PathBuf);

impl Borrar {
    /// Una carpeta nueva para lo que se va a ver.
    pub(super) fn nueva(datos: &Path) -> std::io::Result<Self> {
        static NUMERO: AtomicU64 = AtomicU64::new(0);
        let numero = NUMERO.fetch_add(1, Ordering::Relaxed);
        let suya = Self(
            datos
                .join(CARPETA_VIENDO)
                .join(format!("{}-{numero}", std::process::id())),
        );
        std::fs::create_dir_all(&suya.0)?;
        Ok(suya)
    }
}

impl Drop for Borrar {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Videos {
    /// Empieza a traer una publicación para verla y vuelve cuando hay con qué.
    ///
    /// # Errors
    /// Con un texto para la persona: la dirección no se admite, hay una VPN elegida o la página no
    /// deja verlo.
    pub async fn ver(&self, url: &str) -> Result<EnLinea> {
        self.ver_como(url, None).await
    }

    /// La que se va trayendo de corrido, traída ahora desde ese segundo.
    ///
    /// # Errors
    /// Como [`Self::ver`].
    pub async fn ver_desde(&self, url: &str, segundo: u32) -> Result<EnLinea> {
        self.ver_como(url, Some(segundo)).await
    }

    async fn ver_como(&self, url: &str, desde: Option<u32>) -> Result<EnLinea> {
        let url = url.trim();
        crate::veto::admitir_enlace(url, None)?;
        if super::es_emision_suelta(url) {
            return self.ver_suelta(url).await;
        }
        self.comprobar_direccion(url)
            .await
            .map_err(Fallo::para_ahora)?;
        // Una emisión en marcha solo la sabe seguir ffmpeg. Los `.mpd`, por el camino de siempre.
        if let Some(suelto) = Manifiesto::leer(url).filter(Manifiesto::es_hls) {
            if let Some(directa) = self.lista_por_donde_se_quiera(&suelto).await {
                return Ok(EnLinea::de_su_web(directa, None));
            }
            return self.ver_suelta(url).await;
        }
        // Un vídeo suelto: no hay página que leer.
        if super::es_un_archivo(url)
            && let Some(directa) = self.archivo_por_donde_se_quiera(url).await
        {
            return Ok(EnLinea::de_su_web(directa, None));
        }
        let herramientas = self.preparar().await.map_err(Fallo::para_ahora)?;
        let mut visto = self.ver_con(&herramientas, url, desde, None).await;
        let sin_leer = match &visto {
            Err(Sin::Pagina(fallo)) if fallo.se_repite() => Some(fallo.clone()),
            _ => None,
        };
        if let Some(fallo) = sin_leer {
            self.si_sigue_ahi(fallo, url)
                .await
                .map_err(Fallo::para_ahora)?;
            visto = self.ver_con(&herramientas, url, desde, None).await;
        }
        let visto = match visto {
            Err(Sin::Pagina(fallo)) if fallo.pide_cuenta() => {
                let cuenta = self.prestar_por(fallo, url).map_err(|f| f.texto)?;
                self.ver_con(&herramientas, url, desde, Some(cuenta)).await
            }
            otro => otro,
        };
        visto.map_err(Sin::explicado)
    }

    async fn ver_con(
        &self,
        herramientas: &HerramientasVideo,
        url: &str,
        desde: Option<u32>,
        cuenta: Option<Prestada>,
    ) -> std::result::Result<EnLinea, Sin> {
        let cuenta = cuenta.map(Arc::new);
        let suya = cuenta.as_deref();
        let (mut dura, mut por_tramos, mut ficha) = (None, desde.is_some(), None);
        if desde.is_none() {
            let leido = self
                .leer_lo_que_se_ve(herramientas, url, PARA_VER, suya)
                .await;
            let mut datos = leido.map_err(|f| {
                Sin::Pagina(match suya {
                    Some(_) => f.con_cuenta(),
                    None => f,
                })
            })?;
            let directa = self.por_donde_se_quiera(herramientas, &mut datos, url, cuenta.clone());
            if let Some(directa) = directa.await.map_err(Sin::Pagina)? {
                return Ok(EnLinea::de_su_web(directa, cuenta));
            }
            dura = duracion(&datos).map(|d| d.as_secs_f64());
            por_tramos = se_puede_por_tramos(&datos);
            // Leída con la cuenta lleva dentro la sesión, y esa no se deja en el disco.
            if cuenta.is_none() {
                let carpeta = Borrar::nueva(&self.interior.datos)?;
                std::fs::write(carpeta.0.join(FICHA), datos.to_string())?;
                ficha = Some(carpeta);
            }
        }
        let de = Pedido {
            url,
            ficha: ficha.as_ref().map(|c| c.0.as_path()),
            desde,
        };
        let mut visto = match self.traer(herramientas, &de, JUNTOS, None, suya).await {
            // La página no tiene ese formato: su imagen y su sonido van aparte.
            Err(Sin::Formato) => {
                self.traer(herramientas, &de, IMAGEN, Some(SONIDO), suya)
                    .await
            }
            otro => otro,
        }?;
        visto.dura = dura;
        visto.desde = desde.map_or(0.0, f64::from);
        visto.por_tramos = por_tramos;
        visto._cuenta = cuenta;
        Ok(visto)
    }

    async fn traer(
        &self,
        herramientas: &HerramientasVideo,
        de: &Pedido<'_>,
        formato: &str,
        sonido: Option<&str>,
        cuenta: Option<&Prestada>,
    ) -> std::result::Result<EnLinea, Sin> {
        let carpeta = Borrar::nueva(&self.interior.datos)?;
        if let Some(sonido) = sonido {
            let mut pedir = self
                .pedir_para_ver(herramientas, de, &carpeta.0, sonido, cuenta)
                .await?;
            pedir.arg("-o").arg(carpeta.0.join(ARCHIVO_SONIDO));
            de.poner(&mut pedir);
            let mut ytdlp = Proceso::lanzar(&mut pedir)?;
            if let Some(cuenta) = cuenta {
                cuenta.la_usa(&ytdlp);
            }
            let Some(errores) = ytdlp.hijo.stderr.take() else {
                return Err("yt-dlp no deja leer su salida".into());
            };
            let (codigo, dicho) = tokio::time::timeout(ESPERA_PRIMERO, async {
                tokio::join!(ytdlp.esperar(), ultimas_lineas(errores))
            })
            .await
            .map_err(|_| TARDA)?;
            if !codigo?.success() {
                return Err(Sin::Pagina(dicho_con(&dicho, cuenta)));
            }
        }

        let mut pedir = self
            .pedir_para_ver(herramientas, de, &carpeta.0, formato, cuenta)
            .await?;
        pedir.args(["-o", "-"]);
        de.poner(&mut pedir);
        let mut ytdlp = Proceso::lanzar(&mut pedir)?;
        if let Some(cuenta) = cuenta {
            cuenta.la_usa(&ytdlp);
        }
        let (Some(video), Some(errores)) = (ytdlp.hijo.stdout.take(), ytdlp.hijo.stderr.take())
        else {
            return Err("yt-dlp no deja leer su salida".into());
        };
        let errores = tokio::spawn(ultimas_lineas(errores));

        let mut trocear = Command::from(
            Caja {
                programa: &herramientas.ffmpeg,
                lee: None,
                escribe: Some(&carpeta.0),
                puerto: None,
            }
            .orden_con(&Permisos::default())?,
        );
        trocear
            .current_dir(&carpeta.0)
            .args(["-hide_banner", "-loglevel", "error"])
            .args(["-protocol_whitelist", "pipe,file", "-i", "pipe:0"]);
        match sonido {
            Some(_) => trocear
                .args(["-i", ARCHIVO_SONIDO])
                .args(["-map", "0:v:0", "-map", "1:a:0"]),
            None => trocear.args(["-map", "0:v:0?", "-map", "0:a:0?"]),
        };
        if let Some(segundo) = de.desde {
            // Cada trozo dice de qué segundo es: el reproductor cuenta como si estuviera entera.
            trocear
                .args(["-output_ts_offset", &segundo.to_string()])
                .args(["-muxdelay", "0", "-muxpreload", "0"]);
        }
        trocear
            .args(["-c", "copy"])
            .args(["-fs", &TOPE_PUBLICACION.to_string()])
            .args(["-f", "hls", "-hls_time", "4", "-hls_playlist_type", "event"])
            // En MPEG-TS ffmpeg adapta solo el AAC y el H.264, vengan como vengan.
            .args(["-hls_segment_type", "mpegts"])
            .args(["-hls_segment_filename", "trozo_%05d.ts", LISTA]);
        let entrada: Stdio = video.try_into()?;
        let mut ffmpeg = Proceso::lanzar_con(&mut trocear, entrada)?;
        let quejas = ffmpeg
            .hijo
            .stderr
            .take()
            .map(ultimas_lineas)
            .map(tokio::spawn);

        let lista = carpeta.0.join(LISTA);
        match empieza(&mut ffmpeg, &lista).await {
            Ok(true) => Ok(EnLinea::nueva(
                Cuenta::de(lista),
                Llega::Pagina(ytdlp),
                ffmpeg,
                carpeta,
            )),
            Ok(false) => {
                ytdlp.parar().await;
                let dicho = errores.await.unwrap_or_default();
                if dicho.contains("Requested format is not available") {
                    return Err(Sin::Formato);
                }
                if dicho.contains("ERROR:") {
                    return Err(Sin::Pagina(dicho_con(&dicho, cuenta)));
                }
                let queja = match quejas {
                    Some(q) => q.await.unwrap_or_default(),
                    None => String::new(),
                };
                Err(crate::fallos::ajeno("No se puede ver sin descargarlo", &queja).into())
            }
            Err(_) => Err(TARDA.into()),
        }
    }

    /// `yt-dlp` con lo de siempre y lo que hace falta para ver `formato`.
    async fn pedir_para_ver(
        &self,
        herramientas: &HerramientasVideo,
        de: &Pedido<'_>,
        carpeta: &Path,
        formato: &str,
        cuenta: Option<&Prestada>,
    ) -> Result<Command> {
        let mut pedir = self.comando(herramientas, Some(carpeta), cuenta).await?;
        pedir
            .args(["--no-playlist", "--quiet", "--no-part", "-f", formato])
            .args(["--socket-timeout", "20", "--fixup", "never"])
            .args(["-S", ORDEN])
            .arg("--ffmpeg-location")
            .arg(&herramientas.ffmpeg);
        if let Some(desde) = de.desde {
            pedir.args(Trozo { desde, hasta: None }.argumentos());
        }
        Ok(pedir)
    }
}

/// Qué se trae de corrido.
struct Pedido<'a> {
    url: &'a str,
    /// Dónde está su ficha, si ya se ha leído.
    ficha: Option<&'a Path>,
    /// Desde qué segundo, si no es por el principio.
    desde: Option<u32>,
}

impl Pedido<'_> {
    fn poner(&self, pedir: &mut Command) {
        match self.ficha {
            Some(ficha) => {
                con_procedencia(pedir, self.url);
                pedir.arg("--load-info-json").arg(ficha.join(FICHA));
            }
            None => con_direccion(pedir, self.url),
        }
    }
}

/// ¿Se gana algo volviendo a traerla desde otro segundo? Un archivo que su web solo da de corrido habría que leerlo
/// entero hasta ahí: lo que ya está llegando va por delante. Lo que se emite no tiene otro segundo.
pub(super) fn se_puede_por_tramos(datos: &Value) -> bool {
    let pistas = datos["requested_formats"].as_array();
    let de_archivo = |p: &Value| matches!(p["protocol"].as_str(), None | Some("http" | "https"));
    duracion(datos).is_some()
        && datos["is_live"] != true
        && !pistas.map_or_else(|| de_archivo(datos), |p| p.iter().any(de_archivo))
}

/// Espera a que haya con qué empezar. Falso, si el que la parte ha acabado sin dejar nada.
pub(super) async fn empieza(
    ffmpeg: &mut Proceso,
    lista: &Path,
) -> std::result::Result<bool, tokio::time::error::Elapsed> {
    tokio::time::timeout(ESPERA_PRIMERO, async {
        loop {
            let hay = || std::fs::read_to_string(lista).map_or(0.0, |l| segundos_listados(&l));
            // Si ffmpeg ha acabado, vale lo que haya dejado solo si acabó bien.
            match ffmpeg.hijo.try_wait() {
                Ok(None) if hay() >= PARA_EMPEZAR => return true,
                Ok(None) => {}
                Ok(Some(codigo)) => return codigo.success() && hay() > 0.0,
                Err(_) => return false,
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
}

/// Lo que ha contestado la página, según se haya entrado o no con la cuenta.
fn dicho_con(dicho: &str, cuenta: Option<&Prestada>) -> Fallo {
    let fallo = explicar(dicho);
    match cuenta {
        Some(_) => fallo.con_cuenta(),
        None => fallo,
    }
}

/// Los segundos de vídeo que anuncia una lista de trozos.
pub(crate) fn segundos_listados(lista: &str) -> f64 {
    lista
        .lines()
        .filter_map(|l| {
            l.strip_prefix("#EXTINF:")?
                .split(',')
                .next()?
                .parse::<f64>()
                .ok()
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_solo_fotograma_no_basta_para_empezar() {
        let lista = |duraciones: &[&str]| {
            duraciones
                .iter()
                .map(|d| format!("#EXTINF:{d},\ntrozo.ts\n"))
                .collect::<String>()
        };
        assert!(segundos_listados(&lista(&["0.040000"])) < PARA_EMPEZAR);
        assert!(segundos_listados(&lista(&["4.000000"])) >= PARA_EMPEZAR);
        assert_eq!(segundos_listados("#EXTM3U\n"), 0.0);
    }

    #[tokio::test]
    async fn se_sabe_cuanto_ha_llegado_y_si_esta_entera() {
        let carpeta = std::env::temp_dir().join(format!("undaload-llegado-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        let lista = carpeta.join(LISTA);
        std::fs::write(&lista, "#EXTM3U\n#EXTINF:4.0,\na.ts\n").expect("lista");
        let cuenta = Cuenta::de(lista.clone());
        let hasta = async |que: &dyn Fn(&Llegado) -> bool| {
            for _ in 0..200 {
                if que(&cuenta.llegado) {
                    return true;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            false
        };
        let llegado = |l: &Llegado| l.milisegundos.load(Ordering::Acquire);
        assert!(hasta(&|l| llegado(l) == 4_000).await);
        assert!(!cuenta.llegado.entera.load(Ordering::Acquire));
        let fin = "#EXTM3U\n#EXTINF:4.0,\na.ts\n#EXTINF:2.5,\nb.ts\n#EXT-X-ENDLIST\n";
        std::fs::write(&lista, fin).expect("lista");
        assert!(hasta(&|l| l.entera.load(Ordering::Acquire) && llegado(l) == 6_500).await);
        assert!(!cuenta.llegado.parada.load(Ordering::Acquire));
        let _ = std::fs::remove_dir_all(carpeta);
    }
}
