//! La app se pone al día sola. Aquí se decide cuándo no estorba y qué se cuenta; mirar, comprobar,
//! instalar y volver atrás es de `undaload-actualizar`.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use rune::{QuitReason, Tx};
use tokio::runtime::Handle;
use undaload_actualizar::{
    Actualizador, Ajustes, Comienzo, Datos, Estado, Estorbo, Fallo, HttpRequest, HttpResponse,
    Libre, Novedad, Origen, POR_LA_FECHA, Sitio, Transport, TransportError,
};
use undaload_engines::componentes::EstadoComponente;
use undaload_engines::salida::Salida as PorDonde;
use undaload_engines::store::{Apertura, Store};
use undaload_sistema::unico::{self, Cerrojo, Toma};

use crate::encargo;
use crate::errores::Sujeto;
use crate::modelo::Modelo;
use crate::percances::{Percance, Salida};
use crate::preferencias::Preferencias;
use crate::runtime::Evento;
use crate::state::{Dialogo, Pantalla, State, Tono, Verificacion};

/// La versión de esta app.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Cuál de las que llevan esa versión: la pone `scripts/bundle.sh`, igual que en su ficha del Finder.
const COMPILACION: Option<&str> = option_env!("UNDALOAD_COMPILACION");

/// La versión, y entre paréntesis la compilación si se sabe.
#[must_use]
pub fn version_entera() -> String {
    con_compilacion(COMPILACION)
}

fn con_compilacion(cual: Option<&str>) -> String {
    match cual.filter(|c| !c.is_empty()) {
        Some(c) => format!("{VERSION} ({c})"),
        None => VERSION.to_owned(),
    }
}

const BASE: &str = "undaload.db";
const AJUSTES: &str = "ajustes.json";
/// Al abrir hay cosas más urgentes que mirar si hay otra versión.
const AL_ABRIR: Duration = Duration::from_secs(20);
const UN_DIA: Duration = Duration::from_secs(24 * 60 * 60);
/// Si no ha podido mirar, cuándo prueba otra vez: la wifi de un hotel o un sitio caído no duran un día.
const UNA_HORA: Duration = Duration::from_secs(60 * 60);
/// Con una versión lista, cada cuánto se mira si ya no se usa la app.
const RONDA: Duration = Duration::from_secs(60);

static COMIENZO: OnceLock<Comienzo> = OnceLock::new();
/// Los datos son de este proceso hasta que termine; o por qué no se han podido coger.
static CERROJO: OnceLock<Result<Cerrojo, String>> = OnceLock::new();
/// Los datos los ha dejado una versión posterior a esta.
static DE_POSTERIOR: AtomicBool = AtomicBool::new(false);

pub(crate) fn sitio() -> Option<Sitio> {
    let carpeta = crate::runtime::carpeta_de_datos()?;
    Some(Sitio::de_este_proceso(
        VERSION,
        Datos {
            carpeta,
            base: BASE.to_owned(),
            // Por dónde iba cada torrent.
            con_estado: vec!["sesion".to_owned()],
        },
    ))
}

/// Qué hace este proceso con los datos.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arranque {
    /// Son suyos, o no se puede y lo cuenta: se abre.
    Sigue,
    /// Tiene que terminar: ya hay otra app abierta con ellos, que se trae delante, u otro proceso va a reponer la versión de
    /// antes.
    Termina,
    /// Los tiene alguien que los va a dejar y está tardando: se dice, y se abre cuando acabe.
    Espera,
}

/// Antes de abrir los datos: se queda con ellos, los guarda si se estrena una versión y los repone si se
/// ha vuelto a esta.
#[must_use]
pub fn preparar() -> Arranque {
    let Some(sitio) = sitio() else {
        return Arranque::Sigue;
    };
    let cerrojo = match unico::tomar_o_contarlo(&sitio.datos.carpeta, sitio.app.as_deref()) {
        Ok(Toma::Mia(cerrojo)) => cerrojo,
        Ok(Toma::DeOtra(otra)) if otra.cerrando => return Arranque::Espera,
        Ok(Toma::DeOtra(otra)) => {
            if otra.traer_delante() {
                return Arranque::Termina;
            }
            // Cerrarse sin más parecería que no funciona.
            let _ = CERROJO.set(Err(t!(
                "Hay otra copia de la app abierta con tus datos y no he podido traerla delante. \
                 Ciérrala"
            )
            .to_owned()));
            return Arranque::Sigue;
        }
        Err(e) => {
            // La app se abre sin ellos y lo cuenta.
            let causa = undaload_engines::fallos::causa(&e);
            let _ = CERROJO.set(Err(tf!(
                "No se puede usar la carpeta de tus datos ({causa})"
            )));
            return Arranque::Sigue;
        }
    };
    let comienzo = undaload_actualizar::preparar(&sitio, &cerrojo);
    if comienzo.as_ref().is_some_and(|c| !c.sin_reponer)
        && Store::es_de_otra_posterior(&sitio.datos.carpeta.join(BASE))
    {
        // Lo más seguro es que esta sea una copia vieja y la buena siga en Aplicaciones.
        if seguir_en_la_mas_nueva(&sitio) {
            cerrojo.cerrando();
            return Arranque::Termina;
        }
        DE_POSTERIOR.store(true, Ordering::Relaxed);
    }
    let _ = CERROJO.set(Ok(cerrojo));
    match comienzo {
        Some(comienzo) => {
            let _ = COMIENZO.set(comienzo);
            Arranque::Sigue
        }
        None => Arranque::Termina,
    }
}

fn seguir_en_la_mas_nueva(sitio: &Sitio) -> bool {
    let casa = std::env::var_os("HOME").map(PathBuf::from);
    let otra = sitio
        .app
        .as_deref()
        .zip(casa)
        .and_then(|(app, casa)| undaload_actualizar::otra_mas_nueva(app, &casa));
    otra.is_some_and(|otra| {
        undaload_sistema::diario::anotar("actualizar", "los datos son de otra más nueva: se abre");
        undaload_actualizar::abrir_al_terminar(&otra).is_ok()
    })
}

/// Comprueba que este proceso es el dueño de los datos.
///
/// # Errors
/// Con lo que lo impide.
pub(crate) fn son_mios() -> Result<(), String> {
    match CERROJO.get() {
        Some(Ok(_)) => Ok(()),
        Some(Err(motivo)) => Err(motivo.clone()),
        None => Err(t!("No se ha comprobado si hay otra app abierta con tus datos").to_owned()),
    }
}

/// Se está cerrando: si se abre otra vez, la nueva espera a que esta acabe.
pub(crate) fn cerrando() {
    if let Some(Ok(cerrojo)) = CERROJO.get() {
        cerrojo.cerrando();
    }
}

/// La ventana estaba cerrada cuando se puso al día.
pub(crate) fn sin_ventana() -> bool {
    COMIENZO.get().is_some_and(|c| c.sin_ventana)
}

/// Dice si esta versión puede con los datos que hay en `carpeta`, que son una copia.
#[must_use]
pub fn ensayar(carpeta: &Path) -> bool {
    let base = Store::abrir_reparando(&carpeta.join(BASE));
    let ajustes = carpeta.join(AJUSTES);
    matches!(base, Ok((_, Apertura::Sana)))
        && (!ajustes.exists() || Preferencias::guardadas(&ajustes).is_some())
}

/// La versión de la app y cómo va la siguiente.
#[derive(Default)]
pub struct AlDia {
    actualizador: Option<Actualizador>,
    /// Cómo va, para Ajustes.
    pub estado: Option<Estado>,
    comienzo: Comienzo,
    /// Se están contando las novedades porque se acaba de actualizar, y no porque se hayan pedido en Ajustes.
    pub(crate) estrena: bool,
    /// El estreno que se enseña es el de la app y no el de una versión.
    pub primera: bool,
    /// Al enseñarlo aún no estaba el programa de eD2k: macOS preguntará por él. Quien ya lo tiene, ya contestó.
    pub falta_ed2k: bool,
    /// Lo que se iba a descargar al enseñarlo, y lo que ocupará. Se cuenta una vez: mientras se lee no cambia.
    pub del_estreno: undaload_engines::componentes::Ocupa,
    /// Por dónde va la lista del estreno y hasta dónde llega, si no cabe entera.
    pub(crate) va_por: Option<[f32; 2]>,
    /// Aún no ha empezado a bajarse lo que necesita: la bienvenida lo tiene que contar antes.
    por_preparar: bool,
    datos_abiertos: bool,
    /// Los datos son de una versión posterior: sin abrirlos, solo se puede ir a por ella.
    de_posterior: bool,
    /// Se ha pedido esa versión: en cuanto esté, se sigue en ella.
    a_por_ella: bool,
    /// Desde cuándo no se usa la app; nada si está delante.
    sin_usar: Option<Instant>,
    /// Se está llevando a Aplicaciones.
    pub colocando: bool,
}

impl AlDia {
    pub(crate) fn comenzar(&mut self) {
        self.comienzo = COMIENZO.get().cloned().unwrap_or_default();
        self.sin_usar = Some(Instant::now());
        self.de_posterior = DE_POSTERIOR.load(Ordering::Relaxed);
    }

    /// Los ha dejado una versión posterior a esta.
    pub(crate) fn de_posterior(&self) -> bool {
        self.de_posterior
    }

    /// Los datos son de una versión posterior: no se pueden tocar.
    pub(crate) fn sin_reponer(&self) -> bool {
        self.comienzo.sin_reponer
    }

    /// Acaba de estrenarse, y si no puede con los datos vuelve la de antes.
    pub(crate) fn vigilada(&self) -> bool {
        self.comienzo.vigilada
    }

    pub(crate) fn otra_firma(&self) -> bool {
        self.comienzo.otra_firma
    }

    /// Si esta versión ha podido con los datos. Si no ha podido y acaba de estrenarse, termina con un
    /// fallo antes de abrir la ventana: es la señal para que vuelva la de antes, con ellos como estaban.
    pub(crate) fn datos_abiertos(&mut self, abiertos: bool) {
        if !abiertos && self.comienzo.vigilada {
            undaload_sistema::diario::anotar("actualizar", "esta versión no puede con los datos");
            std::process::exit(1);
        }
        self.datos_abiertos = abiertos;
    }

    pub(crate) fn se_usa(&mut self) {
        self.sin_usar = None;
    }

    pub(crate) fn deja_de_usarse(&mut self) {
        self.sin_usar.get_or_insert_with(Instant::now);
    }

    pub(crate) fn vuelta_contada(&self) {
        if let Some(a) = &self.actualizador {
            a.vuelta_contada();
        }
    }

    /// Lo que falta por hacer al cerrar, para otro hilo.
    pub(crate) fn al_salir(&mut self) -> Option<impl FnOnce() + Send + 'static> {
        self.actualizador.take().map(|mut a| a.cerrar())
    }

    /// Enciende o apaga ponerse al día sola.
    fn activar(&mut self, activa: bool) {
        if let Some(a) = &mut self.actualizador {
            a.activar(activa);
        }
    }
}

/// Empieza a encargarse de las versiones nuevas y cuenta lo que haya pasado al abrir.
pub(crate) fn empezar(s: &mut State) {
    let almacen = s.entorno.motores();
    let copiar = move |_: &Path, a: &Path| {
        let base = almacen.store().copiar_en(&a.join(BASE));
        base.map_err(|e| std::io::Error::other(e.to_string()))
    };
    let salida = s.entorno.salida.clone();
    if encargarse(s, salida, copiar) {
        contar_vuelta(s);
    }
}

/// Los datos son de una versión posterior: la busca y, en cuanto está, sigue en ella. Sin abrirlos ni escribir en ellos.
pub(crate) fn a_por_la_de_los_datos(s: &mut State) {
    if s.al_dia.actualizador.is_none() {
        let mut suyos = sitio()
            .and_then(|s| Preferencias::de_otra_version(&s.datos.carpeta.join(AJUSTES)))
            .unwrap_or_default();
        if let Some(mirador) = &s.entorno.mirador {
            crate::la_vpn::al_arrancar(&mut suyos, &**mirador);
        }
        // Por donde haya elegido la persona. Si su proxy pide contraseña no sale nada, y se dice.
        let por = crate::proxy::salidas(&suyos, &crate::proxy::Clave::SinLeer).de_la_app();
        s.preferencias.interfaz = suyos.interfaz;
        (s.preferencias.vpn, s.preferencias.proxy) = (suyos.vpn, suyos.proxy);
        encargarse(s, PorDonde::por(por), |datos: &Path, a: &Path| {
            std::fs::copy(datos.join(BASE), a.join(BASE)).map(drop)
        });
    }
    if let Some(a) = &mut s.al_dia.actualizador {
        a.buscar();
        s.al_dia.a_por_ella = true;
    }
}

/// Dice si hay de qué encargarse. `copiar` lleva la base de una carpeta a otra.
fn encargarse(
    s: &mut State,
    salida: PorDonde,
    copiar: impl Fn(&Path, &Path) -> std::io::Result<()> + Send + Sync + 'static,
) -> bool {
    let (Some(sitio), Some(asa)) = (sitio(), crate::sistema::asa()) else {
        return false;
    };
    let datos = sitio.datos.carpeta.clone();
    let (origen, red) = (
        Origen::oficial(),
        PorLaSalida {
            salida,
            hilos: s.entorno.asa(),
        },
    );
    let buzon = s.entorno.buzon();
    s.al_dia.actualizador = Some(Actualizador::empezar(
        sitio,
        Ajustes {
            // Sin saber si hay otra app abierta con los datos no se cambia de versión.
            origen: origen.filter(|_| {
                CERROJO
                    .get()
                    .is_some_and(|c| c.as_ref().is_ok_and(Cerrojo::firme))
            }),
            activo: s.preferencias.al_dia_sola,
            al_abrir: AL_ABRIR,
            cada: UN_DIA,
            reintento: UNA_HORA,
            datos_abiertos: s.al_dia.datos_abiertos,
            copiar_datos: Arc::new(move |a| {
                copiar(&datos, a)?;
                match std::fs::copy(datos.join(AJUSTES), a.join(AJUSTES)) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                    _ => Ok(()),
                }
            }),
        },
        Arc::new(red),
        Arc::new(move |responder| asa.request_quit_then(QuitReason::Update, responder)),
        Arc::new(move || buzon.despertar()),
    ));
    true
}

/// Dice que hubo que volver a la versión de antes.
fn contar_vuelta(s: &mut State) {
    let Some(vuelta) = s.al_dia.comienzo.vuelta.take() else {
        return;
    };
    let (de, a) = (vuelta.de, vuelta.a);
    if !vuelta.abierta {
        s.avisar_con_salida(
            Sujeto::LaApp,
            tf!("La versión {de} no se ha podido instalar. Sigues con la {a}"),
            crate::errores::Lleva::OtraVersion,
        );
        s.al_dia.vuelta_contada();
        return;
    }
    s.percances.push(Percance {
        titulo: t!("He vuelto a la versión anterior"),
        texto: tf!(
            "La {de} no arrancaba bien en este Mac. Estás otra vez en la {a}, con tu lista y tus \
             ajustes como los tenías. Esa no la volveré a instalar: esperaré a la siguiente."
        ),
        copia: None,
        salida: Salida::Contado,
    });
}

/// Lo que se ve cuando no pudo quedarse la versión `de`.
pub(crate) fn vuelta_de_muestra(s: &mut State, de: &str) {
    s.al_dia.comienzo.vuelta = Some(undaload_actualizar::Vuelta {
        de: de.to_owned(),
        a: VERSION.to_owned(),
        abierta: true,
    });
    contar_vuelta(s);
}

/// Una vuelta de la interfaz. Dice si ha cambiado algo que se ve.
pub(crate) fn latir(s: &mut State, tx: &mut Tx) -> bool {
    let mut cambio = ensenar_novedades(s, tx);
    empezar_lo_suyo(s);
    let libre = libre(s);
    let Some(a) = &mut s.al_dia.actualizador else {
        return cambio;
    };
    cambio |= a.atender(libre);
    if s.al_dia.estado.as_ref() != Some(a.estado()) {
        s.al_dia.estado = Some(a.estado().clone());
        cambio = true;
    }
    if matches!(a.estado(), Estado::Lista(_)) && std::mem::take(&mut s.al_dia.a_por_ella) {
        a.instalar(false);
    }
    if a.toca_cerrar() {
        tx.quit();
    }
    match a.estado() {
        Estado::Lista(_) | Estado::EnOtraCuenta(_) => crate::reloj::Reloj::Actualizar.en(tx, RONDA),
        // Lo que lleva bajado no despierta a nadie.
        Estado::Bajando(..) if s.al_dia.de_posterior || s.pantalla == Pantalla::Ajustes => {
            crate::reloj::Reloj::Actualizar.en(tx, Duration::from_millis(500));
        }
        _ => {}
    }
    if cambio && s.al_dia.de_posterior {
        crate::percances::contar_la_busqueda(s);
    }
    cambio
}

/// Baja y pone al día los programas que usa la app y los catálogos de las fuentes. La primera vez de todas espera a que
/// se cierre la bienvenida, que dice qué es y cuánto ocupa: nada se baja sin haberlo dicho.
pub(crate) fn preparar_lo_suyo(s: &mut State) {
    s.al_dia.por_preparar = true;
    empezar_lo_suyo(s);
}

/// ¿Se ha cerrado ya la bienvenida? Hasta entonces no se baja nada.
pub(crate) fn se_ha_contado(s: &State) -> bool {
    let se_esta_contando = s.al_dia.comienzo.primera
        || s.al_dia.primera && matches!(s.dialogo, Some(Dialogo::Estreno));
    !se_esta_contando
}

fn empezar_lo_suyo(s: &mut State) {
    if !se_ha_contado(s) || !std::mem::take(&mut s.al_dia.por_preparar) {
        return;
    }
    crate::runtime::preparar_componentes(&s.entorno);
    crate::piezas::empezar(s);
    crate::lista_de_virus::empezar(s);
    crate::consultor::indices::empezar(s);
    crate::runtime::traer_el_modelo(s);
}

fn ensenar_novedades(s: &mut State, tx: &Tx) -> bool {
    let comienzo = &s.al_dia.comienzo;
    let toca = (comienzo.novedades || comienzo.primera)
        && s.dialogo.is_none()
        && s.percances.is_empty()
        && tx.window_visible();
    if toca {
        s.al_dia.comienzo.novedades = false;
        if s.al_dia.comienzo.primera {
            abrir_primera(s);
        } else {
            abrir_novedades(s);
            s.al_dia.estrena = true;
        }
        if let Some(a) = &s.al_dia.actualizador {
            a.novedades_vistas();
        }
    }
    toca
}

/// Lo que ocupa el modelo de Undine, si se va a bajar solo al cerrar la bienvenida o ya se está bajando.
pub(crate) fn lo_de_undine(s: &State) -> Option<u64> {
    if !s.preferencias.instalar_asistente || s.asistente.motor_elegido {
        return None;
    }
    let bytes = match &s.modelo {
        Modelo::Falta(bytes) | Modelo::FaltaLigera(bytes) => *bytes,
        Modelo::Bajando(d) => d.total,
        _ => 0,
    };
    let cabe = s.disco.is_none_or(|(libre, _)| libre >= bytes);
    (bytes > 0 && cabe).then_some(bytes)
}

/// Enseña lo que se ve la primera vez que se abre la app.
pub(crate) fn abrir_primera(s: &mut State) {
    s.al_dia.primera = true;
    // Se mira ahora y no al pintar: se instala solo mientras se lee esto.
    let ya_esta = s
        .entorno
        .junto_a_ajustes("amule/aMule.app")
        .is_some_and(|app| app.exists());
    s.al_dia.falta_ed2k = s.preferencias.ed2k && !ya_esta;
    s.al_dia.del_estreno = crate::runtime::lo_del_estreno(&s.entorno);
    s.al_dia.comienzo.primera = false;
    crate::vista::undine::gesto::queda_pendiente(s);
    s.oceano.impulsar();
    s.abrir(Dialogo::Estreno);
}

/// Enseña lo nuevo de esta versión.
pub(crate) fn abrir_novedades(s: &mut State) {
    if !novedades().is_empty() {
        s.oceano.impulsar();
        s.abrir(Dialogo::Estreno);
    }
}

/// Si cerrar la app ahora le quitaría algo a la persona. Lo que baja no cuenta: sigue por donde iba.
fn ocupada(s: &State) -> bool {
    let analizando = s
        .verificaciones
        .values()
        .any(|v| matches!(v, Verificacion::Analizando));
    let preparando = s
        .componentes
        .values()
        .any(|c| matches!(c, EstadoComponente::Preparando { .. }));
    let encargo = s.encargos.iter().any(|e| {
        matches!(
            e.estado,
            encargo::Estado::EnMarcha | encargo::Estado::Propuesto
        )
    });
    // En los demás cuadros hay algo escrito, elegido o trabajando.
    let cuadro = s.dialogo.as_ref().is_some_and(|d| {
        !matches!(
            d,
            Dialogo::Estreno
                | Dialogo::Ordenes { .. }
                | Dialogo::Ayuda
                | Dialogo::AcercaDe
                | Dialogo::Licencias { .. }
                | Dialogo::Conexion
                | Dialogo::Salir
                | Dialogo::Navegador { .. }
        )
    });
    s.viendo.is_some()
        || s.aparte.is_some()
        || s.por_ver.is_some()
        || s.por_abrir.is_some()
        || encargo
        || s.pensando
        || s.hueco.hay()
        || !s.esperando.is_empty()
        || !s.borrador.text.is_empty()
        || analizando
        || preparando
        || cuadro
        || s.entorno.trabajando()
        || s.modelo.instalando()
        || s.amule.is_some()
        || !s.cambiando.is_empty()
        || !s.entregas.is_empty()
        || s.altas.values().any(|a| a.fallo.is_none())
}

fn libre(s: &State) -> Libre {
    let sin_ventana = crate::sistema::ventana_cerrada();
    Libre {
        // Sin datos abiertos no hay nada que cortar.
        a_medias: !s.al_dia.de_posterior && ocupada(s),
        a_la_vista: s.dialogo.is_some() || s.busqueda.is_some()
            // Una conversación guardada vuelve sola: no es motivo para esperar.
            || crate::conversaciones::sin_guardar(s),
        sin_tocar: s.al_dia.sin_usar.map(|d| d.elapsed()).unwrap_or_default(),
        sin_ventana,
    }
}

/// Mira ahora si hay otra versión.
pub(crate) fn buscar(s: &mut State) {
    if let Some(a) = &mut s.al_dia.actualizador {
        a.buscar();
    }
}

/// Cierra la app y la abre puesta al día, salvo que haya algo a medias.
pub(crate) fn estrenar_ya(s: &mut State) {
    if ocupada(s) {
        s.avisar(
            Tono::Mal(Sujeto::LaApp),
            t!("Ahora hay algo a medias. La versión nueva se estrena al cerrar Undaload"),
        );
    } else if let Some(a) = &mut s.al_dia.actualizador {
        a.instalar(false);
    }
}

/// Enciende o apaga ponerse al día sola.
pub(crate) fn alternar(s: &mut State) {
    crate::runtime::preferir(s, |p| p.al_dia_sola = !p.al_dia_sola);
    s.al_dia.activar(s.preferencias.al_dia_sola);
}

/// Lleva la app a Aplicaciones, donde puede ponerse al día, y la abre desde allí.
pub(crate) fn pasar_a_aplicaciones(s: &mut State) {
    let app = s
        .al_dia
        .actualizador
        .as_ref()
        .and_then(|a| a.sitio().app.clone());
    let (Some(app), Some(casa)) = (app, std::env::var_os("HOME").map(PathBuf::from)) else {
        return;
    };
    s.al_dia.colocando = true;
    let buzon = s.entorno.buzon();
    s.entorno.asa().spawn_blocking(move || {
        let hecho = undaload_actualizar::pasar_a_aplicaciones(&app, &casa);
        buzon.enviar(Evento::Colocada(hecho.map(drop)));
    });
}

/// Cierra la app y la abre otra vez en cuanto haya terminado.
pub(crate) fn volver_a_abrir(s: &mut State) {
    let sitio = s.al_dia.actualizador.as_ref().map(|a| a.sitio());
    let app = sitio.and_then(|s| s.app.clone());
    let hecho = app.map(|app| undaload_actualizar::abrir_al_terminar(&app));
    match (hecho, crate::sistema::asa()) {
        (Some(Ok(())), Some(asa)) => asa.quit(),
        _ => s.avisar(
            Tono::Mal(Sujeto::LaApp),
            t!("No se ha podido volver a abrir sola. Ciérrala y ábrela tú"),
        ),
    }
}

/// Ya está en Aplicaciones, o no se ha podido.
pub(crate) fn colocada(s: &mut State, resultado: Result<(), String>) {
    s.al_dia.colocando = false;
    match resultado {
        // La otra espera a que esta termine para abrirse.
        Ok(()) => {
            if let Some(asa) = crate::sistema::asa() {
                asa.quit();
            }
        }
        Err(motivo) => s.avisar(Tono::Mal(Sujeto::llamado(t!("Undaload"))), motivo),
    }
}

/// Lo que se puede hacer desde Ajustes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Gesto {
    Buscar,
    Estrenar,
    Colocar,
    /// Poner al día macOS, que es lo que falta.
    PonerMacos,
    /// Está en ello.
    Esperar,
    Nada,
}

/// Si esta copia puede ponerse al día: sin sitio del que bajar o sin claves con las que comprobarlo, no.
pub(crate) fn puede() -> bool {
    Origen::oficial().is_some()
}

/// Lo nuevo de esta versión que en esta copia es verdad.
pub(crate) fn novedades() -> Vec<Novedad> {
    ciertas(undaload_actualizar::novedades_de(VERSION), puede())
}

fn ciertas(mut novedades: Vec<Novedad>, puede: bool) -> Vec<Novedad> {
    novedades.retain(|n| puede || n.probar != "version");
    novedades
}

/// Cómo va, dicho para la persona, y qué puede hacer.
pub(crate) fn resumen(s: &State) -> (String, Gesto) {
    let fijo = |texto: &str, gesto| (texto.to_owned(), gesto);
    let Some(estado) = &s.al_dia.estado else {
        return fijo("", Gesto::Nada);
    };
    if s.al_dia.colocando {
        return fijo(t!("Pasando a Aplicaciones"), Gesto::Esperar);
    }
    match estado {
        Estado::SinOrigen => fijo(
            t!("Aún no hay un sitio del que descargar versiones nuevas"),
            Gesto::Nada,
        ),
        Estado::SinMirar if s.preferencias.al_dia_sola => fijo(
            t!("Mira si hay otra al abrir la app y una vez al día"),
            Gesto::Buscar,
        ),
        Estado::SinMirar => fijo(
            t!("Solo mira si hay otra cuando se lo pides"),
            Gesto::Buscar,
        ),
        Estado::Mirando => fijo(t!("Mirando si hay otra"), Gesto::Esperar),
        Estado::AlDia => fijo(t!("Es la última versión"), Gesto::Buscar),
        Estado::Bajando(v, parte) => (
            tf!("Descargando la {v}, {:.0} %", parte * 100.0),
            Gesto::Esperar,
        ),
        Estado::Ensayando(v) => (
            tf!("Probando la {v} con una copia de tus datos"),
            Gesto::Esperar,
        ),
        Estado::Lista(v) if s.preferencias.al_dia_sola => (
            tf!("La {v} está lista: se estrena al cerrar Undaload"),
            Gesto::Estrenar,
        ),
        Estado::Lista(v) => (tf!("La {v} está lista"), Gesto::Estrenar),
        Estado::EnOtraCuenta(v) => (
            tf!("La {v} está lista, pero otra persona tiene Undaload abierta en este Mac"),
            Gesto::Estrenar,
        ),
        Estado::Instalando => fijo(t!("Cerrando para estrenar la nueva"), Gesto::Esperar),
        Estado::NoPuede(_, Estorbo::SinColocar | Estorbo::EnImagen) => fijo(
            t!("Para ponerse al día tiene que estar en Aplicaciones"),
            Gesto::Colocar,
        ),
        Estado::NoPuede(_, Estorbo::SinPermiso) => fijo(
            t!("Solo puede ponerla al día quien la instaló en este Mac"),
            Gesto::Nada,
        ),
        Estado::Descartada(v) => (
            tf!("La {v} no va bien en este Mac. Sigue esta hasta que salga otra"),
            Gesto::Buscar,
        ),
        Estado::PideMacos(v, macos) => (
            tf!("La {v} pide macOS {macos}. Hasta entonces sigue esta"),
            Gesto::PonerMacos,
        ),
        Estado::NoSeDeja(v) => (
            tf!(
                "macOS no ha dejado poner la {v} dos veces seguidas. Lo intento otra vez mañana. Si sigue igual, \
                 descarga Undaload de nuevo y ponla en Aplicaciones"
            ),
            Gesto::Buscar,
        ),
        Estado::Fallo(Fallo::NoContesta) => fijo(
            t!("No he podido mirar: su sitio no contesta como debe. Suele durar poco"),
            Gesto::Buscar,
        ),
        Estado::Fallo(Fallo::Fecha) => fijo(
            undaload_idioma::texto(undaload_engines::fallos::FECHA),
            Gesto::Buscar,
        ),
        Estado::Fallo(Fallo::Suplantado) => fijo(
            t!(
                "No he podido mirar: con esta conexión no se puede comprobar que sea su sitio. Prueba con otra"
            ),
            Gesto::Buscar,
        ),
        Estado::Fallo(Fallo::SinRed) if s.preferencias.sale_por_algo() => fijo(
            t!("No he podido mirar por la VPN o el proxy que has elegido"),
            Gesto::Buscar,
        ),
        Estado::Fallo(Fallo::SinRed) => {
            fijo(t!("No he podido mirar: no hay conexión"), Gesto::Buscar)
        }
        Estado::Fallo(Fallo::SinSitio) => fijo(
            t!("No cabe la versión nueva. Haz sitio en el disco y vuelve a buscar"),
            Gesto::Buscar,
        ),
        Estado::Fallo(Fallo::Otro) => fijo(
            t!("No he podido preparar la versión nueva. Lo volveré a intentar mañana"),
            Gesto::Buscar,
        ),
        Estado::Fallo(Fallo::NoEsDeFiar) => fijo(
            t!("Lo que he encontrado no lo firma Undaload. Lo he tirado y sigue esta"),
            Gesto::Buscar,
        ),
    }
}

/// Lleva a donde se lee qué versión es esta y cómo va la siguiente.
pub(crate) fn ensenar(s: &mut State, tx: &mut Tx) {
    s.ir_a(Pantalla::Ajustes);
    s.donde.ya_dicho();
    s.selectores.partes.enteros();
    tx.scroll_into_view_in("ajustes", "ajuste-version");
}

/// Lo que hace «Probar» con cada novedad, por su nombre en `novedades.json`.
pub(crate) fn probar(donde: &str) -> Option<fn(&mut State, &mut Tx)> {
    Some(match donde {
        "version" => ensenar,
        "copia" => |s, _| {
            s.ir_a(Pantalla::Ajustes);
            crate::copia::preguntar_guardar(s);
        },
        "voz" => |s, tx| {
            s.ir_a(Pantalla::Ajustes);
            s.donde.ya_dicho();
            s.selectores.partes.enteros();
            tx.scroll_into_view_in("ajustes", "ajuste-Voz de Undine");
        },
        "paleta" => |s, _| crate::vista::paleta::alternar(s),
        _ => return None,
    })
}

/// La red de `rune-update`, por donde salga la app.
struct PorLaSalida {
    salida: PorDonde,
    hilos: Handle,
}

impl Transport for PorLaSalida {
    fn get(&self, pedido: &HttpRequest) -> Result<HttpResponse, TransportError> {
        textos! { const OTRA_RED: &str = t!("se ha elegido otra red"); }
        let mut red = self.salida.cambio();
        // Para la respuesta entera: quien la suelte a gotas no puede tenerla esperando siempre.
        let fin = pedido.timeout.map(|t| tokio::time::Instant::now() + t);
        let pide = red.mientras(self.salida.pedir(&pedido.url, &pedido.headers));
        let respuesta = self
            .hilos
            .block_on(antes_de(fin, pide))
            .map_err(|e| TransportError::Network(e.to_string()))?
            .ok_or_else(|| TransportError::Network((*OTRA_RED).to_owned()))?
            .map_err(|e| de_la_red(&*e))?;
        let cabeceras = respuesta.headers().iter().filter_map(|(nombre, valor)| {
            Some((nombre.as_str().to_owned(), valor.to_str().ok()?.to_owned()))
        });
        Ok(HttpResponse {
            status: respuesta.status().as_u16(),
            headers: cabeceras.collect(),
            body: Box::new(Cuerpo {
                siguiente: Box::new({
                    let hilos = self.hilos.clone();
                    let mut respuesta = respuesta;
                    move || {
                        let trozo =
                            hilos.block_on(antes_de(fin, red.mientras(respuesta.chunk())))?;
                        trozo
                            .ok_or_else(|| std::io::Error::other(*OTRA_RED))?
                            .map(|t| t.map(|t| t.to_vec()))
                            .map_err(|e| std::io::Error::other(e.to_string()))
                    }
                }),
                trozo: Vec::new(),
                leido: 0,
            }),
        })
    }
}

/// Con el reloj mal no vale ningún certificado, y quien se pone en medio enseña uno suyo: no es que falte la red.
fn de_la_red(error: &(dyn std::error::Error + 'static)) -> TransportError {
    if undaload_engines::fallos::es_de_la_fecha(error) {
        TransportError::Tls(POR_LA_FECHA.to_owned())
    } else if undaload_engines::fallos::es_del_certificado(error) {
        TransportError::Tls(error.to_string())
    } else {
        TransportError::Network(error.to_string())
    }
}

/// Lo que dé `tarea`, si llega antes de `fin`.
async fn antes_de<T>(
    fin: Option<tokio::time::Instant>,
    tarea: impl Future<Output = T>,
) -> std::io::Result<T> {
    match fin {
        Some(fin) => Ok(tokio::time::timeout_at(fin, tarea).await?),
        None => Ok(tarea.await),
    }
}

type Siguiente = Box<dyn FnMut() -> std::io::Result<Option<Vec<u8>>> + Send>;

/// Lo que llega de la red, a trozos, leído como un archivo.
struct Cuerpo {
    siguiente: Siguiente,
    trozo: Vec<u8>,
    leido: usize,
}

impl Read for Cuerpo {
    fn read(&mut self, hueco: &mut [u8]) -> std::io::Result<usize> {
        while self.leido == self.trozo.len() {
            let Some(trozo) = (self.siguiente)()? else {
                return Ok(0);
            };
            self.trozo = trozo;
            self.leido = 0;
        }
        let n = hueco.len().min(self.trozo.len() - self.leido);
        hueco[..n].copy_from_slice(&self.trozo[self.leido..self.leido + n]);
        self.leido += n;
        Ok(n)
    }
}

/// El mismo servidor con certificado propio de las pruebas de los motores.
#[cfg(test)]
#[path = "../../undaload-engines/src/pruebas/tls.rs"]
mod certificado_falso;

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn la_compilacion_va_detras_de_la_version_solo_si_se_sabe() {
        assert_eq!(con_compilacion(Some("62")), format!("{VERSION} (62)"));
        assert_eq!(con_compilacion(Some("")), VERSION);
        assert_eq!(con_compilacion(None), VERSION);
    }

    #[test]
    fn cada_motivo_se_dice_y_da_su_salida() {
        let con = |estado: Estado| {
            let mut s = State::default();
            s.al_dia.estado = Some(estado);
            resumen(&s)
        };
        let (dicho, gesto) = con(Estado::PideMacos("0.2.0".into(), "28.0".into()));
        assert!(
            dicho.contains("0.2.0") && dicho.contains("macOS 28.0"),
            "{dicho}"
        );
        assert_eq!(gesto, Gesto::PonerMacos);
        let (dicho, gesto) = con(Estado::NoSeDeja("0.2.0".into()));
        assert!(
            dicho.contains("0.2.0") && dicho.contains("ponla en Aplicaciones"),
            "{dicho}"
        );
        assert_eq!(gesto, Gesto::Buscar);
        for (fallo, que) in [
            (Fallo::NoContesta, "no contesta como debe"),
            (Fallo::Fecha, "Fecha y hora"),
            (Fallo::Suplantado, "comprobar que sea su sitio"),
            (Fallo::SinRed, "no hay conexión"),
        ] {
            let (dicho, gesto) = con(Estado::Fallo(fallo));
            assert!(dicho.contains(que), "{fallo:?}: {dicho}");
            assert_eq!(gesto, Gesto::Buscar);
        }
        let error = |motivo: &str| de_la_red(&std::io::Error::other(motivo.to_owned()));
        assert_eq!(
            error("invalid peer certificate: certificate not valid yet"),
            TransportError::Tls(POR_LA_FECHA.to_owned())
        );
        assert!(matches!(
            error("invalid peer certificate: UnknownIssuer"),
            TransportError::Tls(motivo) if motivo != POR_LA_FECHA
        ));
        assert!(matches!(
            error("connection reset"),
            TransportError::Network(_)
        ));
    }

    /// Quien está en medio enseña un certificado que se ha hecho él. No se le llega a pedir nada, y se dice como es. Por un
    /// proxy de este Mac, que es la única manera de ponerse en medio sin tocar por dónde sale la app.
    #[test]
    fn con_un_certificado_falso_no_se_pide_nada_y_se_dice() {
        use std::sync::atomic::Ordering;
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        use tokio::net::{TcpListener, TcpStream};
        use undaload_sources::net::proxy::{self, Clase, Proxy};

        let hilos = tokio::runtime::Runtime::new().expect("hilos");
        let carpeta =
            std::env::temp_dir().join(format!("undaload-en-medio-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        let (falso, llamadas, pedidos) = hilos.block_on(certificado_falso::de_mentira(&carpeta));
        std::fs::remove_dir_all(&carpeta).expect("recoger");
        let puerta = hilos
            .block_on(TcpListener::bind("127.0.0.1:0"))
            .expect("puerto");
        let puerto = puerta.local_addr().expect("dirección").port();
        // Dice que conecta con quien le piden, y conecta con el falso.
        hilos.spawn(async move {
            while let Ok((mut toma, _)) = puerta.accept().await {
                let mut pide = Vec::new();
                while !pide.ends_with(b"\r\n\r\n") {
                    let Ok(b) = toma.read_u8().await else { break };
                    pide.push(b);
                }
                let mut suyo = TcpStream::connect(("127.0.0.1", falso))
                    .await
                    .expect("el falso");
                if toma.write_all(b"HTTP/1.1 200 Vale\r\n\r\n").await.is_ok() {
                    tokio::spawn(async move {
                        let _ = tokio::io::copy_bidirectional(&mut toma, &mut suyo).await;
                    });
                }
            }
        });
        let de_mentira = Proxy {
            clase: Clase::Http,
            servidor: "127.0.0.1".to_owned(),
            puerto,
            cuenta: None,
        };
        let por = proxy::poner(de_mentira, None);
        let red = PorLaSalida {
            salida: PorDonde::por(Some(por.clone())),
            hilos: hilos.handle().clone(),
        };
        let hecho = red.get(&HttpRequest {
            // De las reservadas para ejemplos: aunque se saltara el proxy, no llevaría a nadie.
            url: "https://203.0.113.5/undaload.json".to_owned(),
            headers: Vec::new(),
            timeout: Some(Duration::from_secs(20)),
        });
        proxy::quitar(&por);
        let error = hecho.err().expect("se fía del falso");
        assert!(
            matches!(&error, TransportError::Tls(motivo) if motivo != POR_LA_FECHA),
            "{error:?}"
        );
        assert!(llamadas.load(Ordering::SeqCst) >= 1, "no ha llegado a él");
        assert_eq!(pedidos.load(Ordering::SeqCst), 0, "le ha pedido algo");
    }

    #[test]
    fn con_datos_de_una_posterior_se_puede_ir_a_por_ella() {
        use crate::percances::{Toca, contar_la_busqueda, de_una_posterior, ensenar};
        let mut s = State::default();
        assert!(!contar_la_busqueda(&mut s), "no se está enseñando");
        de_una_posterior(&mut s);
        assert!(ensenar(&mut s));
        assert_eq!(s.percances[0].salida, Salida::Ajenos(Toca::Buscar));
        for (estado, toca, dice) in [
            (Estado::Bajando("0.9.0".into(), 0.4), Toca::Esperar, "0.9.0"),
            (
                Estado::NoPuede(None, Estorbo::EnImagen),
                Toca::Colocar,
                "Aplicaciones",
            ),
            (
                Estado::Fallo(Fallo::SinRed),
                Toca::Buscar,
                "no hay conexión",
            ),
        ] {
            s.al_dia.estado = Some(estado);
            assert!(contar_la_busqueda(&mut s));
            let p = &s.percances[0];
            assert_eq!(p.salida, Salida::Ajenos(toca), "{dice}");
            assert!(
                p.texto.contains("ni los he tocado") && p.texto.contains(dice),
                "{}",
                p.texto
            );
        }
    }

    /// Para saber por dónde salir se leen sus ajustes, y ni así se escribe nada junto a ellos.
    #[test]
    fn los_ajustes_de_una_posterior_se_leen_sin_tocarlos() {
        let carpeta = std::env::temp_dir().join(format!("undaload-ajenos-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&carpeta);
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        let ruta = carpeta.join(AJUSTES);
        let mut suyos = serde_json::to_value(Preferencias::default()).expect("ajustes");
        suyos["interfaz"] = "utun7".into();
        suyos["al_dia_sola"] = serde_json::json!({"de": "mañana"});
        std::fs::write(&ruta, suyos.to_string()).expect("ajustes");
        let leidos = Preferencias::de_otra_version(&ruta).expect("se entienden");
        assert_eq!(leidos.interfaz, "utun7");
        assert_eq!(std::fs::read_dir(&carpeta).expect("carpeta").count(), 1);
        let _ = std::fs::remove_dir_all(&carpeta);
    }

    /// El plazo es para la respuesta entera, no para cada trozo.
    #[tokio::test]
    async fn quien_contesta_a_gotas_no_la_tiene_esperando_siempre() {
        let gota = || tokio::time::sleep(Duration::from_millis(20));
        let fin = Some(tokio::time::Instant::now() + Duration::from_millis(200));
        let mut gotas = 0;
        let error = loop {
            match antes_de(fin, gota()).await {
                Ok(()) => gotas += 1,
                Err(e) => break e,
            }
            assert!(gotas < 100, "no se acaba nunca");
        };
        assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
        assert!(antes_de(None, gota()).await.is_ok());
    }

    #[test]
    fn todo_lo_que_dicen_las_novedades_se_puede_probar_y_dibujar() {
        let novedades = undaload_actualizar::novedades_de(VERSION);
        assert_eq!(novedades.len(), undaload_actualizar::POR_VERSION);
        for n in novedades {
            // Lo que es un arreglo va sin botón: no hay adónde ir a probarlo.
            if n.probar.is_empty() {
                assert!(crate::vista::hay_dibujo(&n.dibujo), "{}", n.dibujo);
                continue;
            }
            let mut s = State::default();
            let abrir = probar(&n.probar).unwrap_or_else(|| panic!("{}", n.probar));
            abrir(&mut s, &mut Tx::default());
            assert!(
                s.pantalla == Pantalla::Ajustes || s.dialogo.is_some(),
                "{} no lleva a ninguna parte",
                n.probar
            );
            assert!(crate::vista::hay_dibujo(&n.dibujo), "{}", n.dibujo);
        }
    }

    /// Una versión nueva actualiza las tablas de una base de verdad, escribe en ella y falla. La de antes tiene
    /// que encontrar la suya, byte a byte.
    ///
    /// `fixtures/base-anterior.db` la hizo la versión anterior a la que añadió la tabla `enteras`. Con
    /// `UNDALOAD_VERSION_ANTERIOR=/ruta/programa`, que la abra ella: se le pide `abrir RUTA`.
    #[test]
    fn al_volver_a_la_version_anterior_su_base_es_la_que_era() {
        use undaload_engines::store::Descarga;
        use undaload_engines::{EngineKind, EstadoDescarga};
        const SUYA: &[u8] = include_bytes!("../fixtures/base-anterior.db");
        let raiz = std::env::temp_dir().join(format!("undaload-vuelta-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&raiz);
        let datos = raiz.join("datos");
        std::fs::create_dir_all(datos.join("actualizaciones")).expect("carpetas");
        let base = datos.join(BASE);
        std::fs::write(&base, SUYA).expect("base");
        std::fs::write(
            datos.join("actualizaciones/arranque.json"),
            r#"{"confirmada":"0.1.0","novedades":"0.1.0"}"#,
        )
        .expect("registro");
        let Ok(Toma::Mia(cerrojo)) = unico::tomar(&datos, None) else {
            panic!("los datos son de otro");
        };
        let arrancar = |version: &str| {
            let mut sitio = Sitio::de_este_proceso(
                version,
                Datos {
                    carpeta: datos.clone(),
                    base: BASE.to_owned(),
                    con_estado: vec!["sesion".to_owned()],
                },
            );
            sitio.app = None;
            undaload_actualizar::preparar(&sitio, &cerrojo).expect("sigue")
        };
        let tablas = || {
            let salida = std::process::Command::new("/usr/bin/sqlite3")
                .arg(&base)
                .arg("SELECT name FROM sqlite_master ORDER BY name; PRAGMA integrity_check;")
                .output()
                .expect("sqlite3");
            String::from_utf8(salida.stdout).expect("texto")
        };
        let las_suyas = tablas();
        assert!(!las_suyas.contains("enteras") && las_suyas.contains("ok"));

        assert_eq!(arrancar("0.2.0").vuelta, None);
        {
            let entorno =
                crate::runtime::Entorno::en(&datos, &raiz.join("bajadas")).expect("la nueva abre");
            let motores = entorno.motores();
            let store = motores.store();
            assert_eq!(store.listar().expect("listar").len(), 5, "trae lo de antes");
            store.quitar(&"0".repeat(40)).expect("quitar");
            store
                .alta(&Descarga {
                    infohash: "f".repeat(40),
                    nombre: "De la nueva".into(),
                    motor: EngineKind::Rqbit,
                    estado: EstadoDescarga::Descargando,
                    progreso: 1.0,
                    tamano: None,
                    ruta: None,
                })
                .expect("alta");
        }
        assert!(tablas().contains("enteras"), "la ha cambiado de verdad");

        let vuelta = arrancar("0.1.0").vuelta.expect("ha vuelto");
        assert_eq!((vuelta.de.as_str(), vuelta.abierta), ("0.2.0", true));
        assert!(std::fs::read(&base).expect("base") == SUYA, "no es la suya");
        assert_eq!(tablas(), las_suyas);
        for resto in ["-journal", "-wal", "-shm"] {
            assert!(!datos.join(format!("{BASE}{resto}")).exists(), "{resto}");
        }
        if let Some(anterior) = std::env::var_os("UNDALOAD_VERSION_ANTERIOR") {
            let salida = std::process::Command::new(anterior)
                .arg("abrir")
                .arg(&base)
                .output()
                .expect("la anterior");
            let dicho = String::from_utf8(salida.stdout).expect("texto");
            println!("{dicho}");
            assert!(
                salida.status.success() && dicho.starts_with("Sana"),
                "{dicho}"
            );
            assert_eq!(dicho.lines().count(), 6, "{dicho}");
        }
        let _ = std::fs::remove_dir_all(&raiz);
    }

    /// En una copia sin sitio ni claves no se cuenta que se pone al día sola, ni se ofrece encenderlo.
    #[test]
    fn sin_de_donde_bajarlas_no_se_promete_ponerse_al_dia() {
        let todas = undaload_actualizar::novedades_de(VERSION);
        let quedan = ciertas(todas.clone(), false);
        assert_eq!(quedan.len(), todas.len() - 1);
        assert!(quedan.iter().all(|n| !n.titulo.contains("al día")));
        assert_eq!(ciertas(todas.clone(), true), todas);
        for (estado, se_ofrece) in [(Estado::SinOrigen, false), (Estado::AlDia, true)] {
            let mut rt = rune::App::new(crate::app_spec_aislada())
                .headless_runtime((1120.0, 740.0), rune::Env::new(true, 1.0));
            rt.state.pantalla = Pantalla::Ajustes;
            rt.state.al_dia.estado = Some(estado);
            rt.frame(0.0);
            rt.settle_all();
            let hay = rt
                .elements()
                .iter()
                .any(|e| e.accessible_name.as_deref() == Some("Ponerse al día sola"));
            assert_eq!(hay, se_ofrece);
        }
    }

    /// Con el foco puesto en su botón, como queda al abrirse.
    #[test]
    fn las_novedades_salen_una_vez_y_se_van_con_cualquier_tecla() {
        use rune::{Key, KeyEvent, Mods};
        let mut rt = crate::con_ganchos(rune::App::new(crate::app_spec_aislada()))
            .headless_runtime((1120.0, 740.0), rune::Env::new(true, 1.0));
        let pasar = |rt: &mut rune::Runtime<State>| {
            for _ in 0..40 {
                rt.frame(1.0 / 60.0);
            }
        };
        let abierto = |s: &State| matches!(s.dialogo, Some(Dialogo::Estreno));
        pasar(&mut rt);
        assert!(!abierto(&rt.state));
        rt.update(|s, _| s.al_dia.comienzo.novedades = true);
        pasar(&mut rt);
        assert!(abierto(&rt.state), "sale sola");
        for (tecla, sigue) in [
            (Key::Tab, true),
            (Key::Text("x".into()), false),
            (Key::Escape, false),
            (Key::Down, false),
            (Key::Enter, false),
        ] {
            rt.update(|s, _| abrir_novedades(s));
            pasar(&mut rt);
            rt.key(KeyEvent {
                key: tecla.clone(),
                mods: Mods::default(),
            });
            pasar(&mut rt);
            assert_eq!(abierto(&rt.state), sigue, "{tecla:?}");
        }
        assert!(!abierto(&rt.state), "no vuelve a salir");
    }

    /// La primera vez de todas sale lo primero, y desde Ajustes, lo nuevo.
    #[test]
    fn la_primera_vez_dice_que_pedira_macos_y_para_que() {
        let mut rt = crate::con_ganchos(rune::App::new(crate::app_spec_aislada()))
            .headless_runtime((390.0, 780.0), rune::Env::new(true, 1.0));
        let pasar = |rt: &mut rune::Runtime<State>| {
            for _ in 0..40 {
                rt.frame(1.0 / 60.0);
            }
        };
        let se_oye = |rt: &rune::Runtime<State>, que: &str| {
            rt.elements().iter().any(|e| {
                e.accessible_name.as_deref() == Some(que) || e.text.as_deref() == Some(que)
            })
        };
        rt.update(|s, _| {
            s.al_dia.comienzo.primera = true;
            preparar_lo_suyo(s);
        });
        pasar(&mut rt);
        assert!(
            matches!(rt.state.dialogo, Some(Dialogo::Estreno)),
            "sale sola"
        );
        for que in ["Undaload", "Avisos", "Red local", "Carpeta Descargas"] {
            assert!(se_oye(&rt, que), "{que}");
        }
        assert!(rt.state.al_dia.por_preparar, "nada se baja sin decirlo");
        // La ola de la marca está ahí y contesta al puntero. La última: detrás está la de la portada.
        let ola = rt
            .elements()
            .into_iter()
            .rfind(|e| e.key.as_deref().is_some_and(|k| k.starts_with("ola-viva")))
            .expect("la ola");
        let [x, y, ancho, alto] = ola.rect;
        rt.pointer_move(x + ancho / 2.0, y + alto / 2.0);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.ola.a_la_vista() && rt.state.ola.con_onda());
        rt.click("estreno-cerrar");
        pasar(&mut rt);
        assert!(rt.state.dialogo.is_none() && !rt.state.al_dia.primera);
        assert!(!rt.state.al_dia.por_preparar, "y ahora sí");
        rt.update(|s, _| abrir_novedades(s));
        pasar(&mut rt);
        assert!(!se_oye(&rt, "Carpeta Descargas"));
    }

    /// Lo que se va a descargar se dice arriba, y nada de lo que hay que leer queda debajo del borde: ni en la ventana que sale
    /// al abrir ni en la estrecha.
    #[test]
    fn la_primera_vez_se_lee_todo_sin_deslizar() {
        const MODELO: u64 = 27_900_000_000;
        for idioma in undaload_idioma::Idioma::TODOS {
            undaload_idioma::con(idioma, || {
                for medidas in [(1120.0, 740.0), (390.0, 780.0)] {
                    let mut rt = crate::con_ganchos(rune::App::new(crate::app_spec_aislada()))
                        .headless_runtime(medidas, rune::Env::new(true, 1.0));
                    rt.update(|s, _| {
                        s.al_dia.comienzo.primera = true;
                        preparar_lo_suyo(s);
                        s.al_dia.falta_ed2k = true;
                        s.modelo = Modelo::Falta(MODELO);
                    });
                    for _ in 0..40 {
                        rt.frame(1.0 / 60.0);
                    }
                    let todo = rt.elements();
                    let caja = |clave: &str| {
                        let suyo = todo.iter().find(|e| e.key.as_deref() == Some(clave));
                        suyo.unwrap_or_else(|| panic!("{clave}")).rect
                    };
                    let cuanto = rt.state.al_dia.del_estreno;
                    assert!(cuanto.baja > 300_000_000 && cuanto.queda > cuanto.baja);
                    // La letra pone los espacios que no se parten: se comparan sin ellos.
                    let llano = |t: &str| t.replace('\u{a0}', " ");
                    let cifras = [MODELO, cuanto.queda].map(|n| llano(&crate::formato::a_bulto(n)));
                    let se_dice = |t: &str| {
                        let t = llano(t);
                        t.contains("Undine") && cifras.iter().all(|c| t.contains(c))
                    };
                    assert!(
                        todo.iter().any(|e| e.text.as_deref().is_some_and(se_dice)),
                        "se dice lo que se va a descargar y lo que ocupa"
                    );
                    let [_, y, _, alto] = caja("novedad-3");
                    let boton = caja("estreno-cerrar")[1];
                    assert!(
                        y + alto <= boton - 20.0,
                        "{idioma:?} {medidas:?}: {} y el botón en {boton}",
                        y + alto
                    );
                }
            });
        }
    }

    /// Se cuenta lo que ocupa Undine solo si de verdad se va a bajar.
    #[test]
    fn la_bienvenida_no_cuenta_un_modelo_que_no_se_va_a_bajar() {
        const MODELO: u64 = 27_900_000_000;
        let con = |cambio: fn(&mut State)| {
            let mut s = State {
                modelo: Modelo::Falta(MODELO),
                ..State::default()
            };
            cambio(&mut s);
            lo_de_undine(&s)
        };
        assert_eq!(con(|_| {}), Some(MODELO));
        assert_eq!(con(|s| s.disco = Some((MODELO, MODELO))), Some(MODELO));
        assert_eq!(
            con(|s| s.disco = Some((MODELO - 1, MODELO))),
            None,
            "no cabe"
        );
        assert_eq!(con(|s| s.preferencias.instalar_asistente = false), None);
        assert_eq!(con(|s| s.asistente.motor_elegido = true), None);
        assert_eq!(con(|s| s.modelo = Modelo::EnReposo), None, "ya está");
        assert_eq!(con(|s| s.modelo = Modelo::Desconocido), None);
    }

    /// Con la letra grande no caben todos los permisos, y el cuadro acababa justo al final de uno: lo de abajo se apaga para
    /// que se note que hay más, y al llegar al final ya no.
    #[test]
    fn en_la_bienvenida_se_nota_que_hay_mas_debajo() {
        const ESCALA: f32 = 2.0;
        const LETRA: f32 = 1.6;
        let lista = |al_final: bool| {
            let ajustes = rune::tooling::HeadlessStepperConfig::default()
                .size(1120.0, 740.0)
                .scale(ESCALA)
                .scene("primera-vez")
                .gpu_timestamps(false);
            let mut visor =
                rune::tooling::HeadlessStepper::new(crate::app_aislada(), ajustes).expect("visor");
            visor.update(|s, tx| {
                s.tema = crate::theme::Tema::Oscuro;
                tx.instant();
            });
            visor.runtime_mut().set_system_text_scale(LETRA);
            visor.step_frames(90).expect("asentar");
            let caja = |visor: &rune::tooling::HeadlessStepper<State>| {
                let todo = visor.runtime().elements();
                let suya = todo
                    .iter()
                    .find(|e| e.key.as_deref() == Some("lo-del-estreno"));
                suya.expect("la lista").rect
            };
            let [x, y, w, h] = caja(&visor);
            if al_final {
                visor
                    .runtime_mut()
                    .wheel(x + w / 2.0, y + h / 2.0, -4_000.0);
                visor.step_frames(90).expect("deslizar");
            }
            let (f, _) = visor.step_and_read_rgba().expect("fotograma");
            let puntos = f.bytes.as_chunks::<4>().0;
            // Lo más claro de los títulos y los textos en los últimos renglones, que es donde se apaga.
            let claro = |desde: f32, hasta: f32| {
                let filas = ((y + desde) * ESCALA) as usize..((y + hasta) * ESCALA) as usize;
                let columnas = ((x + 102.0) * ESCALA) as usize..((x + w) * ESCALA) as usize;
                let suyos = filas.flat_map(|j| &puntos[j * f.width as usize..][columnas.clone()]);
                suyos.map(|p| p[1]).max().expect("puntos")
            };
            (claro(h - 14.0, h), claro(0.0, h - 60.0))
        };
        let (abajo, arriba) = lista(false);
        assert!(arriba > 220, "se lee entero más arriba ({arriba})");
        assert!(abajo < 160, "acaba como si no hubiera más ({abajo})");
        let (abajo, _) = lista(true);
        assert!(abajo > 180, "al final no se apaga nada ({abajo})");
    }

    /// Bajar con el teclado a lo que no cabe la cerraba sin haberlo leído. Lo demás, y lo mismo si cabe, sigue cerrando.
    #[test]
    fn en_la_bienvenida_las_teclas_de_bajar_bajan_si_no_cabe() {
        use rune::{Key, KeyEvent, Mods};
        let espacio = || Key::Text(" ".into());
        let nueva = |letra: f32| {
            let mut rt = crate::con_ganchos(rune::App::new(crate::app_spec_aislada()))
                .headless_runtime((1120.0, 740.0), rune::Env::new(true, 1.0));
            rt.update(|s, _| abrir_primera(s));
            rt.set_system_text_scale(letra);
            for _ in 0..60 {
                rt.frame(1.0 / 60.0);
            }
            rt
        };
        let pulsar = |rt: &mut rune::Runtime<State>, key: Key, shift: bool| {
            let mods = Mods {
                shift,
                ..Mods::default()
            };
            rt.key(KeyEvent { key, mods });
            for _ in 0..3 {
                rt.frame(1.0 / 60.0);
            }
        };
        let abierta =
            |rt: &rune::Runtime<State>| matches!(rt.state.dialogo, Some(Dialogo::Estreno));
        let va = |rt: &rune::Runtime<State>| rt.state.al_dia.va_por.expect("no cabe")[0];

        let mut rt = nueva(1.6);
        let mut antes = va(&rt);
        assert!(antes < 0.5);
        for (key, shift, baja) in [
            (Key::Down, false, true),
            (Key::Up, false, false),
            (Key::PageDown, false, true),
            (Key::PageUp, false, false),
            (espacio(), false, true),
            (espacio(), true, false),
            (Key::End, false, true),
            (Key::Home, false, false),
        ] {
            pulsar(&mut rt, key.clone(), shift);
            assert!(abierta(&rt), "{key:?} la cierra");
            let ahora = va(&rt);
            assert!(
                (ahora > antes) == baja && ahora != antes,
                "{key:?}: {antes} y {ahora}"
            );
            antes = ahora;
        }
        // Al final no hay más que bajar, y tampoco se cierra.
        pulsar(&mut rt, Key::End, false);
        let fin = va(&rt);
        for key in [Key::Down, Key::Right, Key::Left] {
            pulsar(&mut rt, key, false);
            assert!(abierta(&rt) && (va(&rt) - fin).abs() < 0.5);
        }
        pulsar(&mut rt, espacio(), false);
        assert!(!abierta(&rt), "leído todo, el espacio es para el botón");
        let mut rt = nueva(1.6);
        pulsar(&mut rt, Key::Enter, false);
        assert!(!abierta(&rt), "las demás cierran");
        assert_eq!(rt.state.al_dia.va_por, None);

        for key in [Key::Down, Key::PageDown, Key::End, espacio()] {
            let mut rt = nueva(1.0);
            assert_eq!(rt.state.al_dia.va_por, None, "cabe entera");
            pulsar(&mut rt, key.clone(), false);
            assert!(!abierta(&rt), "si cabe, {key:?} cierra");
        }
    }

    /// aMule se instala mientras se lee: lo que va a preguntar macOS no puede desaparecer justo antes.
    #[test]
    fn el_permiso_de_ed2k_no_desaparece_mientras_se_lee() {
        let base = std::env::temp_dir().join(format!("undaload-estreno-{}", std::process::id()));
        let app = base.join("datos/amule/aMule.app");
        let abrir = || {
            let mut s = State {
                entorno: crate::runtime::Entorno::en(&base.join("datos"), &base.join("bajadas"))
                    .expect("entorno"),
                ..State::default()
            };
            abrir_primera(&mut s);
            s
        };
        let s = abrir();
        assert!(s.al_dia.falta_ed2k);
        std::fs::create_dir_all(&app).expect("se instala");
        assert!(s.al_dia.falta_ed2k);
        drop(s);
        assert!(!abrir().al_dia.falta_ed2k, "ya estaba: ya contestó");
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn probar_que_se_pone_al_dia_deja_a_la_vista_su_ajuste() {
        let mut rt = crate::con_ganchos(rune::App::new(crate::app_spec_aislada()))
            .headless_runtime((1120.0, 740.0), rune::Env::new(true, 1.0));
        rt.update(|s, _| abrir_novedades(s));
        for _ in 0..40 {
            rt.frame(1.0 / 60.0);
        }
        let cual = novedades().iter().position(|n| n.probar == "version");
        if let Some(i) = cual {
            rt.click(&format!("probar-{i}"));
        } else {
            // Esta copia no la cuenta: se llega igual desde donde sí.
            rt.update(|s, tx| {
                s.dialogo = None;
                probar("version").expect("lleva a su ajuste")(s, tx);
            });
        }
        for _ in 0..90 {
            rt.frame(1.0 / 60.0);
        }
        let ajuste = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("ajuste-version"))
            .expect("el ajuste");
        let [_, y, _, alto] = ajuste.rect;
        assert!(y > 60.0 && y + alto < 740.0, "{y} {alto}");
    }

    #[test]
    fn no_se_reabre_con_algo_a_medias() {
        type Poner = fn(&mut State);
        assert!(!ocupada(&State::default()));
        let casos: [(&str, Poner); 7] = [
            ("análisis", |s| {
                s.verificaciones
                    .insert("a".into(), Verificacion::Analizando);
            }),
            ("un cuadro", |s| {
                s.dialogo = Some(Dialogo::GuardarCopia {
                    con_privados: false,
                    con_adultos: false,
                    con_conversaciones: false,
                });
            }),
            ("pensando", |s| s.pensando = true),
            ("escribiendo", |s| s.borrador = rune::TextEdit::new("hola")),
            ("por ver", |s| {
                s.por_abrir = Some(crate::reproduccion::PorAbrir::de("a", false))
            }),
            ("un alta", |s| {
                s.altas.insert("a".into(), crate::state::Alta::default());
            }),
            ("un motor", |s| {
                s.componentes.insert(
                    undaload_engines::componentes::Componente::Amule,
                    EstadoComponente::Preparando {
                        que: String::new(),
                        progreso: 0.5,
                    },
                );
            }),
        ];
        for (caso, poner) in casos {
            let mut s = State::default();
            poner(&mut s);
            assert!(ocupada(&s), "{caso}");
        }
        let s = State::default();
        let trabajo = s.entorno.a_medias();
        assert!(ocupada(&s), "descomprimiendo");
        drop(trabajo);
        assert!(!ocupada(&s));
    }

    #[test]
    fn la_vuelta_se_cuenta_con_calma_y_un_intento_fallido_con_un_aviso() {
        let vuelta = |abierta| undaload_actualizar::Vuelta {
            de: "0.3.0".into(),
            a: "0.2.0".into(),
            abierta,
        };
        let mut s = State::default();
        s.al_dia.comienzo.vuelta = Some(vuelta(true));
        contar_vuelta(&mut s);
        assert!(s.percances[0].texto.contains("0.3.0") && s.aviso.is_none());
        let mut s = State::default();
        s.al_dia.comienzo.vuelta = Some(vuelta(false));
        contar_vuelta(&mut s);
        assert!(s.percances.is_empty() && s.aviso.is_some());
    }

    #[test]
    fn una_version_ensaya_con_los_datos_y_dice_si_puede() {
        let carpeta = std::env::temp_dir().join(format!("undaload-ensayo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&carpeta);
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        let (store, _) = Store::abrir_reparando(&carpeta.join("viva.db")).expect("base");
        store.copiar_en(&carpeta.join(BASE)).expect("copia");
        assert!(ensayar(&carpeta), "sin ajustes también vale");
        std::fs::write(carpeta.join(AJUSTES), "{}").expect("ajustes");
        assert!(ensayar(&carpeta));
        std::fs::write(carpeta.join(BASE), "esto no es una base").expect("base");
        assert!(!ensayar(&carpeta));
        let _ = std::fs::remove_dir_all(carpeta);
    }

    /// Con esa dirección se presenta la app a los servicios: si el repositorio cambia de sitio, cambian las dos.
    #[test]
    fn la_app_se_presenta_con_el_repositorio_donde_se_publica() {
        assert_eq!(
            undaload_sources::DIRECCION_PUBLICA,
            format!("https://github.com/{}", undaload_actualizar::REPOSITORIO)
        );
    }

    #[test]
    fn el_cuerpo_se_lee_entero_aunque_llegue_a_trozos() {
        let mut trozos = vec![
            None,
            Some(b"cde".to_vec()),
            Some(vec![]),
            Some(b"ab".to_vec()),
        ];
        let mut cuerpo = Cuerpo {
            siguiente: Box::new(move || Ok(trozos.pop().flatten())),
            trozo: Vec::new(),
            leido: 0,
        };
        let mut todo = String::new();
        cuerpo.read_to_string(&mut todo).expect("lectura");
        assert_eq!(todo, "abcde");
    }
}
