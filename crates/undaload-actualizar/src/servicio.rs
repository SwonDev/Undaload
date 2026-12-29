//! Cuándo se mira, se baja, se ensaya y se instala una versión. Nada de esto pregunta ni interrumpe.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rune_update::config::UpdaterConfig;
use rune_update::engine::UpdateEngine;
use rune_update::hooks::{HandoffKind, UpdateHooks};
use rune_update::macos::{MacPlatform, MacUpdateConfig, bundle, receipt};
use rune_update::model::BuildChannel;
use rune_update::platform::Platform;
use rune_update::service::{MakePlatform, QuitDecision, QuitRequester, Ticket, UpdaterService};
use rune_update::store::{ApplyFailureKind, FileUpdateStore, UpdateStore};
use rune_update::transport::{HttpRequest, HttpResponse, Transport, TransportError};
use rune_update::trust::{MacTeamPolicy, SignatureMode, TrustPolicy};
use rune_update::tx::macos::DestDirLock;

use crate::fuente::{Fuente, SIN_CERTIFICADO};
use crate::mac::{self, Estorbo};
use crate::origen::{CANAL, MARCA, Origen, secuencia};
use crate::puesta::PoneLaInstalada;
use crate::registro::{Fallida, Registro, Via};
use crate::{Sitio, anotar, arranque, copia};

/// Con esto una versión abre una copia de los datos sin ventana y termina: bien si puede con ellos.
/// También es un contrato entre versiones.
const ENSAYAR: &str = "--ensayar-1";
const TOPE_ENSAYO: Duration = Duration::from_secs(90);
/// Lo que puede tardar en bajar una versión: con una línea lenta, horas. Más es que quien la da la va soltando a
/// gotas.
const TOPE_BAJADA: Duration = Duration::from_secs(6 * 60 * 60);

/// Desde la primera vuelta, cuándo tiene que seguir respondiendo para decir que se ha visto en marcha, y lo que tiene que
/// aguantar para darse por buena.
const SE_VE: Duration = Duration::from_millis(1_500);
const BUENA: Duration = Duration::from_secs(8);

/// Si no se puede apuntar que una versión va bien, cada cuánto se insiste.
const INSISTE: Duration = Duration::from_secs(2);
/// Lo que dice `rune-update` de dos paquetes distintos con el mismo número.
const REPETIDA: &str = "equivocation";

/// Qué versión miró por última vez y era la última, y cuándo: `0.1.0 1798000000`.
const MIRADO: &str = "mirado";

/// Con alguna de estas palabras, lo que ha fallado es una comprobación.
const DE_COMPROBAR: [&str; 13] = [
    "signature",
    "verif",
    "checksum",
    "digest",
    "sha256",
    "SHA-256",
    "mismatch",
    "did not match",
    "sequence",
    "manifest",
    "size",
    "serie",
    "publicaciones",
];

/// Sin tocar la app, lo que se espera para reabrirla puesta al día: poco si no tiene ventana, porque no se
/// nota; mucho si la tiene.
const SIN_VENTANA: Duration = Duration::from_secs(10 * 60);
const CON_VENTANA: Duration = Duration::from_secs(2 * 60 * 60);

/// Lo que cambia entre la app de verdad y las pruebas.
pub struct Ajustes {
    /// De dónde salen las versiones; nada si no se ha dicho.
    pub origen: Option<Origen>,
    /// Se pone al día sola.
    pub activo: bool,
    /// Lo que espera al abrir antes de mirar, para no estorbar al arranque.
    pub al_abrir: Duration,
    /// Cada cuánto vuelve a mirar.
    pub cada: Duration,
    /// Lo que espera para volver a probar si no ha llegado a mirar o no cabía el ensayo. Si el servidor pide más, eso.
    pub reintento: Duration,
    /// Esta versión ha podido abrir sus datos. Si no, nunca se da por buena.
    pub datos_abiertos: bool,
    /// Copia la base y los ajustes, con la app abierta, para ensayar con ellos.
    pub copiar_datos: CopiarDatos,
}

/// La carpeta con la que hay que ensayar, si este proceso se ha lanzado para eso. Al abrir los datos los repara, así que con los permisos
/// de Undaload solo se ensaya cuando lo pide otra Undaload: si no, sale.
#[must_use]
pub fn ensayo_pedido() -> Option<PathBuf> {
    let mut argumentos = std::env::args_os().skip(1);
    if argumentos.next()? != ENSAYAR {
        return None;
    }
    if !mac::lo_pide_una_de_las_mias() {
        std::process::exit(2);
    }
    argumentos.next().map(PathBuf::from)
}

/// Copia los datos en una carpeta.
pub type CopiarDatos = Arc<dyn Fn(&Path) -> io::Result<()> + Send + Sync>;
/// Pide permiso para cerrar la app y dice si se lo dan.
pub type PedirCierre = Arc<dyn Fn(Box<dyn FnOnce(bool) + Send>) + Send + Sync>;
/// Avisa a la interfaz de que hay algo que atender.
pub type Despertador = Arc<dyn Fn() + Send + Sync>;

/// Si se puede reabrir la app ahora mismo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Libre {
    /// Hay algo que se cortaría. Con esto no se reabre ni aunque lo pidan.
    pub a_medias: bool,
    /// Hay algo en la ventana que al volver no estaría: una búsqueda, una conversación.
    pub a_la_vista: bool,
    /// Hace cuánto que no se toca.
    pub sin_tocar: Duration,
    /// La ventana está cerrada.
    pub sin_ventana: bool,
}

impl Libre {
    fn puede(self) -> bool {
        let espera = if self.sin_ventana {
            SIN_VENTANA
        } else {
            CON_VENTANA
        };
        !self.a_medias && (self.sin_ventana || !self.a_la_vista) && self.sin_tocar >= espera
    }
}

/// Cómo va, para contarlo en Ajustes.
#[derive(Clone, Debug, PartialEq)]
pub enum Estado {
    /// Aún no se ha dicho dónde salen las versiones, o la app no está en su paquete.
    SinOrigen,
    /// Todavía no ha mirado.
    SinMirar,
    /// Mirando si hay otra.
    Mirando,
    /// Es la última.
    AlDia,
    /// Bajando otra; cuánto lleva, de 0 a 1.
    Bajando(String, f32),
    /// Bajada y comprobada; se está ensayando con una copia de los datos.
    Ensayando(String),
    /// Lista: se instala al cerrar, cuando nadie la use o cuando se pida.
    Lista(String),
    /// Lista, pero otra persona tiene la app abierta en este Mac.
    EnOtraCuenta(String),
    /// Cerrando para abrirse puesta al día.
    Instalando,
    /// Hay otra, pero donde está la app no se puede cambiar.
    NoPuede(Option<String>, Estorbo),
    /// Esa versión no va bien en este Mac. Se espera a la siguiente.
    Descartada(String),
    /// Esa versión pide un macOS posterior, y cuál.
    PideMacos(String, String),
    /// macOS no la ha dejado poner varias veces seguidas. Se vuelve a probar otro día.
    NoSeDeja(String),
    /// No se ha podido.
    Fallo(Fallo),
}

/// Por qué no se ha podido.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fallo {
    /// No contesta nadie.
    SinRed,
    /// Contestan, pero no lo que se ha pedido: su sitio está caído, pide calma, o es la página de entrada de una wifi.
    NoContesta,
    /// El certificado no vale para la fecha que tiene este Mac.
    Fecha,
    /// Quien contesta no puede demostrar que es su sitio: suele ser la red, que se pone en medio.
    Suplantado,
    /// No cabe.
    SinSitio,
    /// Lo que ha llegado no lo ha firmado Undaload, no es lo firmado o no es posterior a esta.
    NoEsDeFiar,
    /// Otra cosa, que queda en el diario.
    Otro,
}

/// Lo más que se deja para volver a mirar, diga lo que diga el servidor.
const CALMA: Duration = Duration::from_secs(24 * 60 * 60);

/// Por qué no se da por buena la que se ensaya.
#[derive(Debug, PartialEq, Eq)]
enum NoPasa {
    /// Se ha abierto con los datos y dice que no puede.
    NoVa(String),
    PideMacos(String),
    /// No cabía la copia: de la versión no se sabe nada.
    SinSitio,
    /// No se ha podido ensayar. Otro día puede ir.
    NoSeSabe(String),
}

impl From<String> for NoPasa {
    fn from(motivo: String) -> Self {
        if es_sin_sitio(&motivo) {
            Self::SinSitio
        } else {
            Self::NoSeSabe(motivo)
        }
    }
}

impl From<&str> for NoPasa {
    fn from(motivo: &str) -> Self {
        motivo.to_owned().into()
    }
}

impl std::fmt::Display for NoPasa {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoVa(motivo) | Self::NoSeSabe(motivo) => f.write_str(motivo),
            Self::PideMacos(macos) => write!(f, "pide macOS {macos}"),
            Self::SinSitio => f.write_str("no queda sitio para la copia"),
        }
    }
}

fn es_sin_sitio(motivo: &str) -> bool {
    motivo.contains("os error 28") || motivo.contains("No space left")
}

enum Aviso {
    /// La versión y, si ha ido bien, con qué reconocerla.
    Ensayada(String, Result<Buena, NoPasa>),
    /// Ha pasado un rato: se mira si toca volver a probar.
    OtraVez,
    /// Nadie más la tiene abierta.
    ViaLibre,
    Ocupada,
}

/// Lo que ha pasado el ensayo. `rune-update` puede cambiar lo preparado por otra versión entre que se pide instalar y se
/// cierra la app: solo se instala este.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Buena {
    /// Huella del paquete.
    pub(crate) paquete: String,
    /// La de la firma de la app que traía.
    pub(crate) firma: String,
}

pub(crate) type Aprobada = Arc<Mutex<Option<Buena>>>;

/// Se encarga de todo mientras la app está abierta.
pub struct Actualizador {
    sitio: Sitio,
    servicio: Option<UpdaterService>,
    copiar_datos: CopiarDatos,
    despertador: Despertador,
    avisos: (Sender<Aviso>, Receiver<Aviso>),
    estado: Estado,
    estorbo: Option<Estorbo>,
    activo: bool,
    /// Versión que se está ensayando, que ha salido bien o que ha salido mal.
    ensayando: Option<String>,
    ensayada: Option<String>,
    mala: Option<String>,
    /// El macOS que pide la mala, si es por eso.
    pide: Option<String>,
    /// La que se descartó en otro arranque, y el macOS que pedía.
    de_antes: Option<(String, Option<String>)>,
    /// La que no se ha podido ensayar por falta de sitio, y cuándo se vuelve a probar.
    no_cabe: Option<(String, Instant)>,
    /// La que no se ha dejado poner, mientras descansa.
    no_se_deja: Option<String>,
    aprobada: Aprobada,
    sin_ventana: Arc<AtomicBool>,
    red: Memoria,
    reintento: Duration,
    /// Cuándo se vuelve a mirar, si no se ha podido.
    volver_a_mirar: Option<Instant>,
    /// Se ha pedido saber si otra cuenta la tiene abierta, y hasta cuándo no se vuelve a preguntar.
    pidiendo: bool,
    /// Lo ha pedido la persona.
    a_peticion: bool,
    en_otra_cuenta: bool,
    otra_vez: Option<Instant>,
    preguntas: Vec<Ticket>,
    /// Primera vuelta de una versión que se estrena.
    estreno: Option<Option<Instant>>,
    /// La que se estrena ha respondido.
    vista: bool,
    /// Y lleva ya un rato respondiendo, se haya podido apuntar o no.
    va_bien: bool,
}

impl Actualizador {
    /// Empieza a encargarse. La red es la que diga `red`: por ella sale todo.
    #[must_use]
    pub fn empezar(
        sitio: Sitio,
        ajustes: Ajustes,
        red: Arc<dyn Transport>,
        pedir_cierre: PedirCierre,
        despertador: Despertador,
    ) -> Self {
        let sin_ventana = Arc::new(AtomicBool::new(false));
        let memoria = Memoria::default();
        let aprobada = Aprobada::default();
        olvidar_lo_preparado(&sitio);
        let estorbo = sitio.app.as_deref().and_then(mac::estorbo);
        let servicio = ajustes.origen.zip(sitio.app.as_ref()).map(|(origen, app)| {
            let red = Arc::new(ConMemoria {
                red,
                memoria: memoria.clone(),
            });
            let ganchos = Arc::new(Ganchos {
                sitio: sitio.clone(),
                sin_ventana: sin_ventana.clone(),
            });
            let config = configurar(
                &sitio.version,
                &origen,
                ajustes.activo,
                primera_espera(&sitio, ajustes.al_abrir, ajustes.cada),
                ajustes.cada,
            )
            .with_updates_dir(&sitio.carpeta);
            let exe = app.join(&sitio.ejecutable);
            let almacen = memoria_sana(&sitio.carpeta.join("versiones.json"));
            let fuente = Fuente::nueva(&origen).sin_la_descartada(&sitio.carpeta);
            let fabricar = plataforma(
                exe,
                config.clone(),
                fuente,
                red,
                almacen.clone(),
                &ganchos,
                (sitio.clone(), aprobada.clone()),
            );
            UpdaterService::start(
                &config,
                fabricar,
                Some(almacen),
                Some(ganchos),
                Some(consentimiento(&sitio, &aprobada, pedir_cierre)),
                Some(despertador.clone()),
            )
        });
        let estado = match (&servicio, estorbo) {
            (None, _) => Estado::SinOrigen,
            (_, Some(estorbo)) => Estado::NoPuede(None, estorbo),
            _ => Estado::SinMirar,
        };
        let apuntado = Registro::leer(&sitio.carpeta);
        let de_antes = apuntado
            .descartada
            .filter(|d| d.vale() && secuencia(&d.version) > secuencia(&sitio.version))
            .map(|d| (d.version, d.pide));
        let no_se_deja = apuntado
            .fallida
            .filter(Fallida::descansa)
            .map(|f| f.version);
        let estreno = apuntado
            .estreno
            .filter(|_| ajustes.datos_abiertos)
            .map(|_| None);
        Self {
            sitio,
            servicio,
            copiar_datos: ajustes.copiar_datos,
            despertador,
            avisos: channel(),
            estado,
            estorbo,
            activo: ajustes.activo,
            ensayando: None,
            ensayada: None,
            mala: None,
            pide: None,
            de_antes,
            no_cabe: None,
            no_se_deja,
            aprobada,
            sin_ventana,
            red: memoria,
            reintento: ajustes.reintento,
            volver_a_mirar: None,
            pidiendo: false,
            a_peticion: false,
            en_otra_cuenta: false,
            otra_vez: None,
            preguntas: Vec::new(),
            estreno,
            vista: false,
            va_bien: false,
        }
    }

    /// Cómo va.
    #[must_use]
    pub fn estado(&self) -> &Estado {
        &self.estado
    }

    /// Dónde está la app, para poder llevarla a otro sitio.
    #[must_use]
    pub fn sitio(&self) -> &Sitio {
        &self.sitio
    }

    /// Una vuelta de la interfaz. Dice si ha cambiado algo que se ve.
    pub fn atender(&mut self, libre: Libre) -> bool {
        self.dar_por_buena();
        while let Ok(aviso) = self.avisos.1.try_recv() {
            self.recibir(aviso, libre);
        }
        let Some(servicio) = self.servicio.as_mut() else {
            return false;
        };
        servicio.poll();
        // Lo que contesta ya se ve en su estado.
        self.preguntas
            .retain(|p| servicio.take_answer(*p).is_none());
        let vista = servicio.snapshot().clone();
        let descartada = servicio.failed_apply().is_some_and(|f| {
            f.kind == ApplyFailureKind::ReplacementCrashed
                && secuencia(&f.version) > secuencia(&self.sitio.version)
        });
        if descartada && self.mala.is_none() {
            self.mala = servicio.failed_apply().map(|f| f.version.clone());
        }
        if let rune_update::machine::View::Ready(version) = &vista.state {
            self.ensayar(version);
        }
        let nuevo = self.contar(&vista);
        self.mirar_otra_vez(&nuevo);
        self.instalar_si_nadie_mira(libre, &nuevo);
        let cambia = nuevo != self.estado;
        if cambia && nuevo == Estado::AlDia {
            apuntar_mirado(&self.sitio);
        }
        self.estado = nuevo;
        cambia
    }

    fn contar(&self, vista: &rune_update::service::Snapshot) -> Estado {
        use rune_update::machine::View;
        let descartada = |version: &String, pide: &Option<String>| match pide {
            Some(macos) => Estado::PideMacos(version.clone(), macos.clone()),
            None => Estado::Descartada(version.clone()),
        };
        let lista = |version: &String| {
            if self.mala.as_ref() == Some(version) {
                descartada(version, &self.pide)
            } else if self.no_cabe.as_ref().is_some_and(|(v, _)| v == version) {
                Estado::Fallo(Fallo::SinSitio)
            } else if self.ensayada.as_ref() == Some(version) && self.en_otra_cuenta {
                Estado::EnOtraCuenta(version.clone())
            } else if self.ensayada.as_ref() == Some(version) {
                Estado::Lista(version.clone())
            } else {
                Estado::Ensayando(version.clone())
            }
        };
        match &vista.state {
            View::Starting | View::Idle => match self.estorbo {
                Some(estorbo) => Estado::NoPuede(None, estorbo),
                None => Estado::SinMirar,
            },
            View::Disabled => Estado::SinOrigen,
            View::Checking => Estado::Mirando,
            View::Downloading(version) => {
                let parte = vista.progress.and_then(|p| p.fraction()).unwrap_or(0.0);
                Estado::Bajando(version.clone(), parte as f32)
            }
            View::UpToDate => match (&self.mala, &self.de_antes) {
                (Some(mala), _) => descartada(mala, &self.pide),
                (None, Some((mala, pide))) => descartada(mala, pide),
                (None, None) => match &self.no_se_deja {
                    Some(version) => Estado::NoSeDeja(version.clone()),
                    None => Estado::AlDia,
                },
            },
            View::Ready(version) | View::Installed(version) => lista(version),
            View::Installing(_) => Estado::Instalando,
            View::DownloadRequired(version) => Estado::NoPuede(
                Some(version.clone()),
                self.estorbo.unwrap_or(Estorbo::SinPermiso),
            ),
            View::Error(motivo) if motivo.contains(SIN_CERTIFICADO) => Estado::SinOrigen,
            // La retirada y vuelta a publicar con su mismo número: para este Mac sigue siendo la que no iba.
            View::Error(motivo) if motivo.contains(REPETIDA) && self.de_antes.is_some() => self
                .de_antes
                .as_ref()
                .map_or(Estado::AlDia, |(mala, pide)| descartada(mala, pide)),
            View::Error(motivo) => {
                let fallo = self.clasificar(motivo);
                if self.estado != Estado::Fallo(fallo) {
                    anotar(motivo);
                }
                Estado::Fallo(fallo)
            }
        }
    }

    /// `rune-update` da los motivos en inglés y sin tipo.
    fn clasificar(&self, motivo: &str) -> Fallo {
        if es_sin_sitio(motivo) {
            Fallo::SinSitio
        } else if let Some(fallo) = recordado(&self.red).fallo {
            fallo
        } else if motivo.contains(REPETIDA) {
            Fallo::Otro
        } else if DE_COMPROBAR.iter().any(|p| motivo.contains(p)) {
            Fallo::NoEsDeFiar
        } else {
            Fallo::Otro
        }
    }

    /// Mira ahora si hay otra versión.
    pub fn buscar(&mut self) {
        // Pedirlo a mano da otra oportunidad a la que falló.
        self.mala = None;
        self.pide = None;
        self.no_cabe = None;
        self.no_se_deja = None;
        self.volver_a_mirar = None;
        self.de_antes = None;
        arranque::perdonar(&self.sitio);
        if let Some(servicio) = &mut self.servicio {
            self.preguntas.push(servicio.check());
        }
    }

    /// Enciende o apaga ponerse al día sola.
    pub fn activar(&mut self, activo: bool) {
        self.activo = activo;
        if let Some(servicio) = &mut self.servicio {
            servicio.set_auto_check_enabled(activo);
        }
        self.decidir_al_cerrar();
        if activo && matches!(self.estado, Estado::SinMirar | Estado::AlDia) {
            self.buscar();
        }
    }

    /// Cierra la app y la abre puesta al día. Sin una versión lista no hace nada.
    pub fn instalar(&mut self, sin_ventana: bool) {
        if matches!(self.estado, Estado::Lista(_) | Estado::EnOtraCuenta(_)) && !self.pidiendo {
            self.a_peticion = true;
            self.sin_ventana.store(sin_ventana, Ordering::Relaxed);
            self.preguntar_por_otras_cuentas();
        }
    }

    /// Ya se ha entregado el cambio: la app tiene que cerrarse. Se contesta que sí una sola vez.
    pub fn toca_cerrar(&mut self) -> bool {
        self.servicio
            .as_mut()
            .is_some_and(UpdaterService::take_handoff_quit)
    }

    /// Lo que queda por hacer al cerrar la app, en otro hilo y cuando ya no use sus datos.
    pub fn cerrar(&mut self) -> impl FnOnce() + Send + use<> {
        if self.estreno.take().is_some() {
            if self.va_bien {
                self.apuntar_que_va_bien();
            } else {
                arranque::se_cierra(&self.sitio);
            }
        }
        self.sin_ventana.store(false, Ordering::Relaxed);
        let servicio = self.servicio.take();
        let (exe, sitio) = (self.ejecutable(), self.sitio.clone());
        let aprobada = self.aprobada.clone();
        move || {
            if let Some(mut servicio) = servicio
                && !mac::abierta_en_otra_cuenta(&exe, sitio.cuenta)
                && arranque::se_puede_apuntar(&sitio)
                && sin_tocar(&sitio, &aprobada)
            {
                servicio.quitting();
                servicio.finish_quit();
            }
        }
    }

    /// Ya se ha contado que hubo que volver.
    pub fn vuelta_contada(&self) {
        arranque::contada(&self.sitio);
    }

    /// Ya se han visto las novedades de esta versión.
    pub fn novedades_vistas(&self) {
        arranque::novedades_vistas(&self.sitio);
    }

    fn ejecutable(&self) -> PathBuf {
        self.sitio
            .app
            .as_deref()
            .unwrap_or(Path::new(""))
            .join(&self.sitio.ejecutable)
    }

    /// Las primeras vueltas de una versión recién estrenada.
    fn dar_por_buena(&mut self) {
        let Some(desde) = &mut self.estreno else {
            return;
        };
        match desde {
            None => {
                *desde = Some(Instant::now());
                let despertador = self.despertador.clone();
                // Lo dice la interfaz, y no este hilo: así se sabe que responde.
                std::thread::spawn(move || {
                    std::thread::sleep(SE_VE);
                    despertador();
                    std::thread::sleep(BUENA.saturating_sub(SE_VE));
                    despertador();
                });
            }
            Some(desde) if desde.elapsed() >= BUENA => {
                // Si no se puede apuntar, dentro de un momento otra vez: puede haberse llenado el disco solo un rato.
                *desde += INSISTE;
                self.va_bien = true;
                if self.apuntar_que_va_bien() {
                    self.estreno = None;
                } else {
                    self.despertar_en(INSISTE);
                }
            }
            Some(desde) if desde.elapsed() >= SE_VE && !self.vista => {
                self.vista = true;
                let sitio = self.sitio.clone();
                std::thread::spawn(move || arranque::se_ve(&sitio));
            }
            Some(_) => {}
        }
    }

    fn apuntar_que_va_bien(&self) -> bool {
        arranque::confirmar(&self.sitio)
            .inspect_err(|e| anotar(format_args!("no se pudo dar por buena: {e}")))
            .is_ok()
    }

    fn recibir(&mut self, aviso: Aviso, libre: Libre) {
        match aviso {
            // Ya se está ensayando otra: lo de esta no cuenta.
            Aviso::Ensayada(version, _) if self.ensayando.as_ref() != Some(&version) => {}
            Aviso::Ensayada(version, resultado) => {
                self.ensayando = None;
                match resultado {
                    Ok(buena) => {
                        self.aprobar(Some(buena));
                        self.ensayada = Some(version);
                    }
                    Err(e) => {
                        anotar(format_args!("la versión {version} no pasa el ensayo: {e}"));
                        self.no_pasa(version, e);
                    }
                }
                self.decidir_al_cerrar();
            }
            // Quien espera ya mira la hora en cada vuelta.
            Aviso::OtraVez => {}
            Aviso::ViaLibre => {
                self.pidiendo = false;
                self.en_otra_cuenta = false;
                // Entre la pregunta y la respuesta puede haber empezado algo.
                let quieta = if std::mem::take(&mut self.a_peticion) {
                    !libre.a_medias
                } else {
                    libre.puede()
                };
                if let Some(servicio) = self.servicio.as_mut().filter(|_| quieta) {
                    self.preguntas.push(servicio.install());
                }
            }
            Aviso::Ocupada => {
                self.pidiendo = false;
                self.a_peticion = false;
                self.en_otra_cuenta = true;
                self.otra_vez = Some(Instant::now() + SIN_VENTANA);
            }
        }
    }

    fn no_pasa(&mut self, version: String, por: NoPasa) {
        let pide = match por {
            NoPasa::SinSitio => {
                self.no_cabe = Some((version, Instant::now() + self.reintento));
                return self.despertar_en(self.reintento);
            }
            // Se deja para otro arranque, sin apuntar nada contra ella.
            NoPasa::NoSeSabe(_) => {
                self.pide = None;
                self.mala = Some(version);
                return;
            }
            NoPasa::NoVa(_) => None,
            NoPasa::PideMacos(macos) => Some(macos),
        };
        let recibo = receipt::read_staged_receipt(&self.sitio.carpeta);
        if let Some(recibo) = recibo.filter(|r| r.version == version) {
            arranque::descartar(&self.sitio, &version, &recibo.sha256, pide.clone());
        }
        self.pide = pide;
        self.mala = Some(version);
    }

    /// Si no ha llegado a mirar, lo vuelve a hacer al cabo de un rato: quien abre el portátil en un hotel no tiene que
    /// acordarse de nada, y con la app abierta días tampoco se espera a mañana.
    fn mirar_otra_vez(&mut self, estado: &Estado) {
        let sin_mirar = matches!(
            estado,
            Estado::Fallo(Fallo::SinRed | Fallo::NoContesta | Fallo::Fecha | Fallo::Suplantado)
        );
        if !self.activo || !sin_mirar {
            self.volver_a_mirar = None;
            return;
        }
        match self.volver_a_mirar {
            None => {
                let espera = self.reintento.max(recordado(&self.red).calma);
                self.volver_a_mirar = Some(Instant::now() + espera);
                self.despertar_en(espera);
            }
            Some(cuando) if Instant::now() >= cuando => {
                self.volver_a_mirar = None;
                if let Some(servicio) = &mut self.servicio {
                    self.preguntas.push(servicio.check());
                }
            }
            Some(_) => {}
        }
    }

    fn despertar_en(&self, espera: Duration) {
        self.en_otro_hilo(move || {
            std::thread::sleep(espera);
            Aviso::OtraVez
        });
    }

    fn aprobar(&self, buena: Option<Buena>) {
        *self.aprobada.lock().unwrap_or_else(PoisonError::into_inner) = buena;
    }

    fn decidir_al_cerrar(&mut self) {
        let lista = self.activo && self.ensayada.is_some() && self.ensayada != self.mala;
        if let Some(servicio) = &mut self.servicio {
            servicio.set_install_on_quit(lista);
        }
    }

    fn instalar_si_nadie_mira(&mut self, libre: Libre, estado: &Estado) {
        let espera = self.otra_vez.is_some_and(|hasta| Instant::now() < hasta);
        // Una versión que aún no se ha dado por buena no se cambia por otra.
        let asentada = self.estreno.is_none();
        if self.activo
            && asentada
            && !espera
            && !self.pidiendo
            && libre.puede()
            && matches!(estado, Estado::Lista(_) | Estado::EnOtraCuenta(_))
        {
            self.sin_ventana.store(libre.sin_ventana, Ordering::Relaxed);
            // Si se deniega el cierre no se insiste en cada vuelta.
            self.otra_vez = Some(Instant::now() + SIN_VENTANA);
            self.preguntar_por_otras_cuentas();
        }
    }

    fn preguntar_por_otras_cuentas(&mut self) {
        self.pidiendo = true;
        let (exe, yo) = (self.ejecutable(), self.sitio.cuenta);
        self.en_otro_hilo(move || {
            if mac::abierta_en_otra_cuenta(&exe, yo) {
                Aviso::Ocupada
            } else {
                Aviso::ViaLibre
            }
        });
    }

    /// Guarda la app de ahora por si hay que volver y prueba la nueva con una copia de los datos.
    fn ensayar(&mut self, version: &str) {
        let ya = |v: &Option<String>| v.as_deref() == Some(version);
        if ya(&self.ensayando) || ya(&self.ensayada) {
            return;
        }
        // Hasta que pase, ni al cerrar ni pidiéndolo se instala: lo preparado ya no es lo que se ensayó.
        self.ensayada = None;
        self.aprobar(None);
        self.decidir_al_cerrar();
        let espera = |(v, hasta): &(String, Instant)| v == version && Instant::now() < *hasta;
        if ya(&self.mala) || self.no_cabe.as_ref().is_some_and(espera) {
            return;
        }
        self.no_cabe = None;
        self.ensayando = Some(version.to_owned());
        let version = version.to_owned();
        let (sitio, copiar) = (self.sitio.clone(), self.copiar_datos.clone());
        self.en_otro_hilo(move || {
            let resultado = ensayo(&sitio, &version, &copiar);
            Aviso::Ensayada(version, resultado)
        });
    }

    fn en_otro_hilo(&self, que: impl FnOnce() -> Aviso + Send + 'static) {
        let (envio, despertador) = (self.avisos.0.clone(), self.despertador.clone());
        std::thread::spawn(move || {
            if envio.send(que()).is_ok() {
                despertador();
            }
        });
    }
}

/// Lo que se espera para mirar por primera vez. Si esta versión ya preguntó hace menos de `cada` y era la última, lo que
/// falte: abrir la app diez veces al día no son diez preguntas a GitHub.
fn primera_espera(sitio: &Sitio, al_abrir: Duration, cada: Duration) -> Duration {
    let hace = || {
        let apunte = std::fs::read_to_string(sitio.carpeta.join(MIRADO)).ok()?;
        let (version, cuando) = apunte.trim().split_once(' ')?;
        let cuando = UNIX_EPOCH.checked_add(Duration::from_secs(cuando.parse().ok()?))?;
        // Con el reloj atrasado no se sabe: se mira.
        let hace = SystemTime::now().duration_since(cuando).ok()?;
        (version == sitio.version).then_some(hace)
    };
    hace().map_or(al_abrir, |hace| al_abrir.max(cada.saturating_sub(hace)))
}

fn apuntar_mirado(sitio: &Sitio) {
    let Ok(ahora) = SystemTime::now().duration_since(UNIX_EPOCH) else {
        return;
    };
    let apunte = format!("{} {}", sitio.version, ahora.as_secs());
    // Si no se puede apuntar, la próxima vez se pregunta de más y ya está.
    let _ = std::fs::create_dir_all(&sitio.carpeta)
        .and_then(|()| std::fs::write(sitio.carpeta.join(MIRADO), apunte));
}

/// Tira lo que dejó preparado otro arranque: de lo que ya está extraído no se puede volver a comprobar la huella
/// firmada, que es la del paquete. Si hace falta, se baja otra vez.
fn olvidar_lo_preparado(sitio: &Sitio) {
    let (Some(app), Some(recibo)) = (&sitio.app, receipt::read_staged_receipt(&sitio.carpeta))
    else {
        return;
    };
    // Si se está instalando justo ahora, es de quien lo hace.
    let Ok(_turno) = DestDirLock::acquire(app, false) else {
        return;
    };
    if let Some(preparada) = recibo.ready_dir(&sitio.carpeta) {
        let _ = copia::borrar(&preparada);
    }
    receipt::clear_staged_receipt(&sitio.carpeta);
}

/// Lo que `rune-update` recuerda de las versiones vistas. Si no se entiende se negaría a mirar para siempre: se aparta y se
/// empieza otra, que lo que impide bajar de versión es la instalada.
fn memoria_sana(archivo: &Path) -> Arc<dyn UpdateStore> {
    let almacen = Arc::new(FileUpdateStore::new(archivo));
    if let Err(e) = almacen.load() {
        anotar(format_args!(
            "no se entiende lo visto de las versiones, y se empieza otra vez: {e}"
        ));
        if let Err(e) = std::fs::rename(archivo, archivo.with_extension("json.estropeado")) {
            anotar(format_args!("no se puede apartar: {e}"));
        }
    }
    almacen
}

/// Prueba lo preparado y dice con qué reconocerlo después.
fn ensayo(sitio: &Sitio, version: &str, copiar: &CopiarDatos) -> Result<Buena, NoPasa> {
    let app = sitio.app.as_deref().ok_or("sin paquete")?;
    let recibo = receipt::read_staged_receipt(&sitio.carpeta).ok_or("no hay nada preparado")?;
    if recibo.version != version {
        return Err(format!("lo preparado es la {}", recibo.version).into());
    }
    let preparada = recibo
        .ready_dir(&sitio.carpeta)
        .ok_or("no se encuentra lo preparado")?;
    let nueva = bundle::find_app_bundle(&preparada.join("unpacked"))?;
    // La firma ya dice de qué copia es; esto cubre haber firmado como de una el paquete de la otra.
    if mac::marca(&nueva).as_deref() != MARCA {
        return Err(NoPasa::NoVa("es de otra copia de Undaload".to_owned()));
    }
    if let Some(macos) = mac::pide_otro_macos(&nueva) {
        return Err(NoPasa::PideMacos(macos));
    }
    mac::clonar(app, &sitio.anterior(app))?;
    let datos = sitio.carpeta.join("ensayo");
    let probar = || -> Result<String, NoPasa> {
        copia::borrar(&datos).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&datos).map_err(|e| e.to_string())?;
        copiar(&datos).map_err(|e| e.to_string())?;
        // Lo último: copiar los datos lleva segundos. Se ensaya una copia propia, y con ella se compara lo que se instale.
        let suya = mac::Aparte::copiar(&nueva, &mac::cerca_de(app, &sitio.carpeta))?;
        mac::es_de_las_mias(&suya.app).map_err(NoPasa::NoVa)?;
        let firma = mac::huella_de_la_firma(&suya.app).ok_or("no se puede leer su firma")?;
        let argumentos = [ENSAYAR.into(), datos.clone().into()];
        let mut proceso = mac::lanzar(&suya.app.join(&sitio.ejecutable), &argumentos, None)
            .map_err(|e| e.to_string())?;
        let limite = Instant::now() + TOPE_ENSAYO;
        loop {
            match proceso.salio() {
                Some(0) => return Ok(firma),
                Some(fin) => return Err(NoPasa::NoVa(format!("sale con {fin}"))),
                None if Instant::now() >= limite => {
                    proceso.parar(Duration::ZERO);
                    return Err("no termina".into());
                }
                None => std::thread::sleep(Duration::from_millis(50)),
            }
        }
    };
    let resultado = probar();
    let _ = copia::borrar(&datos);
    let firma = resultado?;
    if mac::huella_de_la_firma(&nueva).as_ref() != Some(&firma) {
        return Err("lo preparado ha cambiado durante el ensayo".into());
    }
    // Si se va la luz al poco de instalarla, que no quede a medio escribir: dañada no arrancaría, y es la nueva la
    // que llama a quien repone la de antes.
    copia::al_disco(&preparada).map_err(|e| e.to_string())?;
    Ok(Buena {
        paquete: recibo.sha256,
        firma,
    })
}

pub(crate) fn configurar(
    version: &str,
    origen: &Origen,
    activo: bool,
    al_abrir: Duration,
    cada: Duration,
) -> UpdaterConfig {
    let mut c = UpdaterConfig::new("Undaload", version)
        .with_channels(BuildChannel::Stable, CANAL)
        // Ni la versión ni el sistema: quien aloja los archivos no tiene por qué saberlo.
        .with_user_agent("Undaload")
        .with_trust(TrustPolicy {
            ed25519_public_keys: origen.claves.clone(),
            signature_mode: SignatureMode::Required,
            enforce_monotonic_sequence: true,
            // La confianza está en la firma de arriba. La de Apple solo dice que el paquete está entero:
            // exigir un equipo dejaría a todos atrás el día que cambie la cuenta.
            mac_team: MacTeamPolicy::Disabled,
            ..TrustPolicy::default()
        });
    c.bundle_id.clone_from(&origen.aplicacion);
    c.app_slug = crate::NOMBRE.to_owned();
    c.download_timeout = Some(TOPE_BAJADA);
    c.auto_check = activo;
    // De fábrica lanza la nueva nada más descargarla, para que macOS la vaya mirando: como hija de esta, con sus permisos y
    // sin la copia aparte. La primera vez que se ejecuta algo suyo es en el ensayo.
    c.prewarm = false;
    c.initial_delay = al_abrir;
    c.check_interval = cada;
    c
}

fn plataforma(
    exe: PathBuf,
    config: UpdaterConfig,
    fuente: Fuente,
    red: Arc<dyn Transport>,
    almacen: Arc<dyn UpdateStore>,
    ganchos: &Arc<Ganchos>,
    (sitio, aprobada): (Sitio, Aprobada),
) -> MakePlatform {
    let ganchos: Arc<dyn UpdateHooks> = ganchos.clone();
    Box::new(move || {
        let fuente = Arc::new(fuente);
        let motor = Arc::new(UpdateEngine::new(config.clone(), fuente, red, almacen));
        let mac = MacUpdateConfig {
            skip_gatekeeper: true,
            ..MacUpdateConfig::default()
        };
        MacPlatform::with_engine(&exe, config, mac, motor, ganchos).map(|suya| {
            Arc::new(PoneLaInstalada::nueva(suya, sitio, aprobada)) as Arc<dyn Platform>
        })
    })
}

fn consentimiento(sitio: &Sitio, aprobada: &Aprobada, pedir: PedirCierre) -> QuitRequester {
    let (sitio, aprobada) = (sitio.clone(), aprobada.clone());
    Arc::new(move |_, responder| {
        let preparada = receipt::read_staged_receipt(&sitio.carpeta).map(|r| r.sha256);
        let ensayada = la_buena(&aprobada).map(|b| b.paquete);
        if preparada.is_none() || preparada != ensayada || !arranque::se_puede_apuntar(&sitio) {
            return responder(QuitDecision::Cancelled);
        }
        if !sin_tocar(&sitio, &aprobada) {
            // Al ir a ponerlo se vuelve a ver, se tira y se dice. No se cierra nada.
            return responder(QuitDecision::Approved);
        }
        pedir(Box::new(move |vale| {
            responder(if vale {
                QuitDecision::Approved
            } else {
                QuitDecision::Cancelled
            });
        }));
    })
}

pub(crate) fn la_buena(aprobada: &Aprobada) -> Option<Buena> {
    aprobada
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// ¿Es lo preparado lo que pasó el ensayo? Se compara con lo que recuerda esta app, y no con lo que diga ningún archivo. Es
/// para no cerrarse en balde: lo de dentro y de quién es la firma lo mira quien hace el cambio, en su copia.
pub(crate) fn sin_tocar(sitio: &Sitio, aprobada: &Aprobada) -> bool {
    let mirar = || {
        let recibo = receipt::read_staged_receipt(&sitio.carpeta)?;
        let suya = recibo.ready_dir(&sitio.carpeta)?;
        let app = bundle::find_app_bundle(&suya.join("unpacked")).ok()?;
        (mac::huella_de_la_firma(&app)? == la_buena(aprobada)?.firma).then_some(())
    };
    mirar().is_some()
}

struct Ganchos {
    sitio: Sitio,
    sin_ventana: Arc<AtomicBool>,
}

impl UpdateHooks for Ganchos {
    /// Aquí solo se apunta: la app todavía está abierta.
    fn on_before_handoff(&self, como: HandoffKind) {
        let Some(recibo) = receipt::read_staged_receipt(&self.sitio.carpeta) else {
            return;
        };
        let via = match como {
            HandoffKind::Relaunch => Via::Reabriendo,
            HandoffKind::InstallOnQuit => Via::AlCerrar,
        };
        let sin_ventana = self.sin_ventana.load(Ordering::Relaxed);
        arranque::entregar(
            &self.sitio,
            &recibo.version,
            &recibo.sha256,
            via,
            sin_ventana,
        );
    }

    fn on_log(&self, es_fallo: bool, que: &str) {
        if es_fallo {
            anotar(que);
        }
    }
}

/// Lo último que ha pasado con la red.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Red {
    fallo: Option<Fallo>,
    /// Lo que pide el servidor que se espere.
    calma: Duration,
}

type Memoria = Arc<Mutex<Red>>;

fn recordado(memoria: &Memoria) -> Red {
    *memoria.lock().unwrap_or_else(PoisonError::into_inner)
}

fn recordar(memoria: &Memoria, red: Red) {
    *memoria.lock().unwrap_or_else(PoisonError::into_inner) = red;
}

/// Con qué dice la red que el certificado no vale para la fecha de este Mac, en [`TransportError::Tls`]. Solo lo sabe
/// quien conecta.
pub const POR_LA_FECHA: &str = "el certificado no vale para la fecha de este Mac";

/// Recuerda si lo último que falló fue la red: el motivo llega como un texto en inglés.
struct ConMemoria {
    red: Arc<dyn Transport>,
    memoria: Memoria,
}

impl Transport for ConMemoria {
    fn get(&self, pedido: &HttpRequest) -> Result<HttpResponse, TransportError> {
        let respuesta = self.red.get(pedido);
        let visto = juzgar(&respuesta);
        recordar(&self.memoria, visto);
        let mut r = respuesta?;
        if visto.fallo.is_some() {
            // Lo que trae no se lee: ni es un manifiesto ni es un paquete.
            return Err(TransportError::Network(format!(
                "no es lo que se ha pedido: contestan {}",
                r.status
            )));
        }
        let faltan = r.header("content-length").and_then(|n| n.parse().ok());
        r.body = Box::new(CuerpoConMemoria {
            cuerpo: r.body,
            faltan: faltan.unwrap_or(0),
            memoria: self.memoria.clone(),
        });
        Ok(r)
    }
}

/// Si lo que contestan es lo que se ha pedido. Las versiones y sus paquetes no son nunca una página: lo es la de entrada
/// de la wifi de un hotel, que contesta por cualquier sitio y con un 200.
fn juzgar(respuesta: &Result<HttpResponse, TransportError>) -> Red {
    let r = match respuesta {
        Ok(r) => r,
        Err(TransportError::Tls(motivo)) => {
            let fallo = if motivo == POR_LA_FECHA {
                Fallo::Fecha
            } else {
                Fallo::Suplantado
            };
            return Red {
                fallo: Some(fallo),
                ..Red::default()
            };
        }
        Err(_) => {
            return Red {
                fallo: Some(Fallo::SinRed),
                ..Red::default()
            };
        }
    };
    let es_pagina = r
        .header("content-type")
        .is_some_and(|t| t.trim_start().to_ascii_lowercase().starts_with("text/html"));
    // El 304 es «sigue igual que la última vez que preguntaste».
    if matches!(r.status, 200 | 304) && !es_pagina {
        return Red::default();
    }
    let pide = r
        .header("retry-after")
        .and_then(|s| s.trim().parse().ok())
        .map_or(Duration::ZERO, Duration::from_secs);
    Red {
        fallo: Some(Fallo::NoContesta),
        calma: pide.min(CALMA),
    }
}

struct CuerpoConMemoria {
    cuerpo: Box<dyn io::Read + Send>,
    /// Lo anunciado que no ha llegado: si se acaba antes, se ha cortado.
    faltan: u64,
    memoria: Memoria,
}

impl io::Read for CuerpoConMemoria {
    fn read(&mut self, hueco: &mut [u8]) -> io::Result<usize> {
        let leido = self.cuerpo.read(hueco);
        match leido {
            Ok(n) if n > 0 => self.faltan = self.faltan.saturating_sub(n as u64),
            Ok(_) if self.faltan == 0 || hueco.is_empty() => {}
            _ => recordar(
                &self.memoria,
                Red {
                    fallo: Some(Fallo::SinRed),
                    ..Red::default()
                },
            ),
        }
        leido
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn dicen(status: u16, cabeceras: &[(&str, &str)]) -> Red {
        let headers = cabeceras.iter().map(|(n, v)| ((*n).into(), (*v).into()));
        juzgar(&Ok(HttpResponse {
            status,
            headers: headers.collect(),
            body: Box::new(io::empty()),
        }))
    }

    #[test]
    fn se_sabe_si_lo_que_contestan_es_lo_que_se_pidio() {
        type Cabeceras = &'static [(&'static str, &'static str)];
        let buenas: [(u16, Cabeceras); 3] = [
            (200, &[("Content-Type", "application/octet-stream")]),
            (200, &[]),
            (304, &[]),
        ];
        for (status, cabeceras) in buenas {
            assert_eq!(dicen(status, cabeceras), Red::default(), "{status}");
        }
        let malas: [(u16, Cabeceras, u64); 7] = [
            (200, &[("content-type", "Text/HTML; charset=utf-8")], 0),
            (302, &[("Location", "http://portal.hotel/")], 0),
            (403, &[("X-RateLimit-Remaining", "0")], 0),
            (404, &[], 0),
            (429, &[("Retry-After", "120")], 120),
            (503, &[("Retry-After", "Wed, 21 Oct 2026 07:28:00 GMT")], 0),
            // Un año no es calma: es no volver.
            (429, &[("Retry-After", "31536000")], 24 * 60 * 60),
        ];
        for (status, cabeceras, calma) in malas {
            let red = dicen(status, cabeceras);
            assert_eq!(red.fallo, Some(Fallo::NoContesta), "{status}");
            assert_eq!(red.calma, Duration::from_secs(calma), "{status}");
        }
        let error = |e| juzgar(&Err(e)).fallo;
        assert_eq!(
            error(TransportError::Tls(POR_LA_FECHA.to_owned())),
            Some(Fallo::Fecha)
        );
        assert_eq!(
            error(TransportError::Tls("UnknownIssuer".to_owned())),
            Some(Fallo::Suplantado)
        );
        assert_eq!(
            error(TransportError::Network("reset".to_owned())),
            Some(Fallo::SinRed)
        );
    }

    #[test]
    fn quedarse_sin_sitio_no_es_culpa_de_la_version() {
        let lleno = io::Error::from_raw_os_error(28).to_string();
        assert_eq!(NoPasa::from(lleno), NoPasa::SinSitio);
        assert_eq!(
            NoPasa::from("cp: base: No space left on device"),
            NoPasa::SinSitio
        );
        assert_eq!(
            NoPasa::from("no termina"),
            NoPasa::NoSeSabe("no termina".to_owned())
        );
    }
}
