//! Lo que la app pide al sistema: avisos con la ventana en segundo plano y no dormir a mitad de
//! una descarga.

use std::path::Path;
use std::process::{Child, Command, Stdio};

use rune::{AppHandle, LoginItemStatus, ShortcutError, ShortcutId};
use rune_notify::Permission;
use rune_objc::app_kit::NSScreen;
use rune_objc::foundation::{NSRect, NSString};
use rune_objc::{AnyObject, class, msg_send};
use undaload_brain::acciones::Panel;

use crate::avisos_del_mac::AvisoDelMac;
use crate::reproduccion::Marco;
use crate::runtime::Evento;
use crate::state::State;

/// Líneas de verdad de la pantalla más grande. `None` sin ventana: no hay a quién preguntar.
pub fn lineas_de_pantalla() -> Option<u32> {
    if !con_ventana() {
        return None;
    }
    // SAFETY: con ventana esto corre en el hilo de la interfaz, como pide AppKit.
    let pantallas = unsafe { NSScreen::screens() };
    (0..pantallas.count())
        .filter_map(|i| pantallas.object_at_index(i))
        .map(|p| {
            // SAFETY: con ventana esto corre en el hilo de la interfaz; son dos lecturas de NSScreen.
            let (marco, escala): (NSRect, f64) = unsafe {
                (
                    msg_send![p.as_ptr(), frame],
                    msg_send![p.as_ptr(), backingScaleFactor],
                )
            };
            // Con la pantalla de pie, las líneas de un vídeo son las del lado corto.
            (marco.size.width.min(marco.size.height) * escala) as u32
        })
        .max()
}

/// Avisa si la persona está en otra app; si está mirando Undaload ya lo ve.
pub fn avisar(permiso: Option<Permission>, aviso: &AvisoDelMac) {
    #[cfg(test)]
    if !sin_permiso(permiso) {
        crate::recorridos::mac::avisado(aviso);
    }
    // Sin permiso no se publica: Rune lo pediría con la app detrás y macOS lo daría por rechazado.
    if !sin_permiso(permiso) && rune_notify::available() && !rune_notify::app_focused() {
        rune_notify::post(&aviso.para_macos());
    }
}

/// Quién atiende los avisos que se pulsan. Contesta en otro hilo, y puede ser lo que abre la app.
pub(crate) fn al_pulsar_un_aviso(hacer: impl Fn(rune_notify::Click) + Send + Sync + 'static) {
    #[cfg(test)]
    crate::recorridos::mac::atender_avisos(hacer);
    #[cfg(not(test))]
    rune_notify::on_click(hacer);
}

/// ¿Se sabe que macOS no va a enseñar los avisos?
pub fn sin_permiso(permiso: Option<Permission>) -> bool {
    matches!(
        permiso,
        Some(Permission::Denied | Permission::NotDetermined)
    )
}

/// Un atajo que vale desde cualquier app. Otra puede tenerlo cogido, o macOS no querer darlo: se apunta, y
/// quien lo pedía sigue con su botón.
pub(crate) fn atajo(puesto: Result<ShortcutId, ShortcutError>) -> Option<ShortcutId> {
    puesto
        .inspect_err(|e| undaload_sistema::diario::anotar("atajos", e))
        .ok()
}

/// Lo devuelve. Que ya no estuviera no es un fallo.
pub(crate) fn soltar_atajo(suelto: Result<(), ShortcutError>) {
    if let Err(e) = suelto
        && !matches!(e, ShortcutError::UnknownId | ShortcutError::NotRunning)
    {
        undaload_sistema::diario::anotar("atajos", e);
    }
}

/// Pregunta a macOS cómo está el permiso; la respuesta llega como un [`Evento`].
pub fn mirar_permiso(s: &State) {
    if rune_notify::available() {
        let buzon = s.entorno.buzon();
        rune_notify::permission(move |p| buzon.enviar(Evento::PermisoAvisos(p)));
    }
}

/// Pide el permiso, que macOS solo pregunta una vez, y vuelve a leer en qué ha quedado.
pub fn pedir_permiso(s: &State) {
    if rune_notify::available() {
        let buzon = s.entorno.buzon();
        // La respuesta de la petición cuenta cualquier error como un «no»: vale la lectura de después.
        rune_notify::request_permission(move |_| {
            rune_notify::permission(move |p| buzon.enviar(Evento::PermisoAvisos(p)));
        });
    }
}

/// Se pide con la app delante, que es cuando la persona puede contestar.
pub fn pedir_permiso_si_falta(s: &State) {
    if s.preferencias.avisar
        && s.permiso_avisos == Some(Permission::NotDetermined)
        && rune_notify::app_focused()
    {
        pedir_permiso(s);
    }
}

/// Cómo se llama un panel de Ajustes del Sistema en español.
pub fn nombre_panel(panel: Panel) -> &'static str {
    match panel {
        Panel::Wifi => "Wi-Fi",
        Panel::Red => t!("Red"),
        Panel::Bluetooth => t!("Bluetooth"),
        Panel::Sonido => t!("Sonido"),
        Panel::Pantallas => t!("Pantallas"),
        Panel::Almacenamiento => t!("Almacenamiento"),
        Panel::Actualizacion => t!("Actualización de software"),
        Panel::Notificaciones => t!("Notificaciones"),
        Panel::Bateria => t!("Batería"; "del Mac"),
        Panel::Inicio => t!("Ítems de inicio"),
        Panel::Privacidad => t!("Privacidad y seguridad"),
        Panel::Impresoras => t!("Impresoras y escáneres"),
        Panel::AirDrop => t!("AirDrop y Handoff"),
    }
}

/// La extensión de Ajustes del Sistema que pinta cada panel, tal como se llama desde macOS 13.
fn extension_panel(panel: Panel) -> &'static str {
    match panel {
        Panel::Wifi => "com.apple.wifi-settings-extension",
        Panel::Red => "com.apple.Network-Settings.extension",
        Panel::Bluetooth => "com.apple.BluetoothSettings",
        Panel::Sonido => "com.apple.Sound-Settings.extension",
        Panel::Pantallas => "com.apple.Displays-Settings.extension",
        Panel::Almacenamiento => "com.apple.settings.Storage",
        Panel::Actualizacion => "com.apple.Software-Update-Settings.extension",
        Panel::Notificaciones => "com.apple.Notifications-Settings.extension",
        Panel::Bateria => "com.apple.Battery-Settings.extension",
        Panel::Inicio => "com.apple.LoginItems-Settings.extension",
        Panel::Privacidad => "com.apple.settings.PrivacySecurity.extension",
        Panel::Impresoras => "com.apple.Print-Scan-Settings.extension",
        Panel::AirDrop => "com.apple.AirDrop-Handoff-Settings.extension",
    }
}

/// Abre un panel de Ajustes del Sistema. Rune solo abre páginas web y correo.
pub fn abrir_panel(panel: Panel) -> bool {
    abrir_ajustes(&format!(
        "x-apple.systempreferences:{}",
        extension_panel(panel)
    ))
}

/// Los sitios de Ajustes del Sistema a los que manda la app cuando algo solo lo puede cambiar la persona.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rincon {
    /// El Firewall, que no deja entrar conexiones.
    Cortafuegos,
    /// Donde se dice que sí a una app que Apple no conoce.
    AbrirIgualmente,
    /// Qué apps pueden pedir algo a otras.
    Automatizacion,
    /// Qué apps pueden leer todo el disco.
    TodoElDisco,
    /// Las voces con las que lee el Mac.
    Voces,
    /// La fecha y la hora.
    Fecha,
    /// La contraseña de la cuenta.
    Contrasena,
    /// Qué apps pueden usar la red local.
    RedLocal,
    /// Qué carpetas puede abrir cada app.
    Carpetas,
}

impl Rincon {
    /// Todos.
    pub const TODOS: [Self; 9] = [
        Self::Cortafuegos,
        Self::AbrirIgualmente,
        Self::Automatizacion,
        Self::TodoElDisco,
        Self::Voces,
        Self::Fecha,
        Self::Contrasena,
        Self::RedLocal,
        Self::Carpetas,
    ];

    /// La extensión que lo pinta y el apartado. Si macOS no conoce el apartado, abre el panel.
    const fn direccion(self) -> &'static str {
        match self {
            Self::Cortafuegos => {
                "x-apple.systempreferences:com.apple.Network-Settings.extension?Firewall"
            }
            Self::AbrirIgualmente => {
                "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Security"
            }
            Self::Automatizacion => {
                "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_Automation"
            }
            Self::TodoElDisco => {
                "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_AllFiles"
            }
            Self::Voces => {
                "x-apple.systempreferences:com.apple.Accessibility-Settings.extension?SpokenContent"
            }
            Self::Fecha => "x-apple.systempreferences:com.apple.Date-Time-Settings.extension",
            Self::Contrasena => {
                "x-apple.systempreferences:com.apple.Users-Groups-Settings.extension"
            }
            Self::RedLocal => {
                "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_LocalNetwork"
            }
            Self::Carpetas => {
                "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_FilesAndFolders"
            }
        }
    }

    /// Cómo se reconoce en un texto de la app, en cada idioma.
    const fn palabras(self) -> &'static [&'static str] {
        match self {
            Self::Cortafuegos => &["Firewall", "cortafuegos", "firewall", "防火墙"],
            Self::AbrirIgualmente => &["Abrir igualmente", "Open Anyway", "仍要打开"],
            Self::Automatizacion => &["Automatización", "Automation", "自动化"],
            Self::TodoElDisco => &["Acceso total al disco", "Full Disk Access", "完全磁盘访问"],
            Self::Voces => &["voces", "voices", "嗓音"],
            Self::Fecha => &["Fecha y hora", "Date & Time", "日期与时间"],
            Self::Contrasena => &["ponle una contraseña", "set a password", "设置密码"],
            Self::RedLocal => &["Red local", "Local Network", "本地网络"],
            Self::Carpetas => &["Archivos y carpetas", "Files & Folders", "文件与文件夹"],
        }
    }

    /// El sitio del que habla un texto que manda a Ajustes del Sistema, si es uno de estos.
    pub fn del_que_habla(texto: &str) -> Option<Self> {
        let dice = |suyas: &[&str]| suyas.iter().any(|t| texto.contains(t));
        // Del cortafuegos de macOS se habla también sin decir dónde está.
        if !dice(&["Ajustes del Sistema", "System Settings", "系统设置"])
            && !dice(&[
                "Firewall de macOS",
                "cortafuegos de macOS",
                "macOS firewall",
                "macOS 防火墙",
            ])
        {
            return None;
        }
        Self::TODOS.into_iter().find(|r| dice(r.palabras()))
    }

    /// Lo abre, y si no se deja lo dice.
    pub fn abrir(self, s: &mut State) {
        if !abrir_ajustes(self.direccion()) {
            s.avisar(
                crate::state::Tono::Mal(crate::errores::Sujeto::LaApp),
                t!("No se pudieron abrir los ajustes de macOS"),
            );
        }
    }
}

/// Abre la lista de apps que pueden manejar otras, para que la persona deje a la nuestra.
pub fn abrir_permiso_de_manejar(por_apps: bool) -> bool {
    // Desde macOS 27.3 ese enlace es el de los lectores de pantalla, y el de aquí no está documentado: se abre
    // «Privacidad y seguridad», que es donde está.
    if por_apps {
        return abrir_panel(Panel::Privacidad);
    }
    abrir_ajustes(&format!(
        "x-apple.systempreferences:{}?Privacy_Accessibility",
        extension_panel(Panel::Privacidad)
    ))
}

/// Abre la lista de apps que pueden usar la red local, para que la persona active la nuestra.
pub fn abrir_red_local() -> bool {
    abrir_ajustes(&format!(
        "x-apple.systempreferences:{}?Privacy_LocalNetwork",
        extension_panel(Panel::Privacidad)
    ))
}

/// Abre Ajustes del Sistema por «Idioma y región», donde se añaden los idiomas que traduce macOS.
pub fn abrir_idiomas_del_mac() -> bool {
    abrir_ajustes("x-apple.systempreferences:com.apple.Localization-Settings.extension")
}

/// El proceso de una app abierta, por su identificador.
pub fn proceso_de(identificador: &str) -> Option<i32> {
    rune_objc::autoreleasepool(|| {
        let identificador = NSString::from_str(identificador);
        // SAFETY: son mensajes de NSRunningApplication con una cadena que vive lo que la llamada; la lista y su
        // primero no salen de aquí.
        unsafe {
            let abiertas: *mut AnyObject = msg_send![
                class!(NSRunningApplication),
                runningApplicationsWithBundleIdentifier: identificador.as_objc_ptr()
            ];
            let app: *mut AnyObject = msg_send![abiertas, firstObject];
            if app.is_null() {
                return None;
            }
            let proceso: i32 = msg_send![app, processIdentifier];
            (proceso > 0).then_some(proceso)
        }
    })
}

fn abrir_ajustes(direccion: &str) -> bool {
    if cfg!(test) {
        // Una prueba no abre ventanas.
        return true;
    }
    let texto = NSString::from_str(direccion);
    // SAFETY: son mensajes de NSURL y NSWorkspace con una cadena que vive lo que la llamada; una
    // dirección que no se entienda es nula y no se abre.
    unsafe {
        let url: *mut AnyObject = msg_send![class!(NSURL), URLWithString: texto.as_objc_ptr()];
        if url.is_null() {
            return false;
        }
        let mesa: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        msg_send![mesa, openURL: url]
    }
}

/// Este hilo trabaja sin prisa: macOS le da el procesador y el disco que no quiera nadie más.
pub fn hilo_sin_prisa() {
    unsafe extern "C" {
        fn setpriority(cual: i32, quien: u32, prioridad: i32) -> i32;
    }
    const PRIO_DARWIN_THREAD: i32 = 3;
    const PRIO_DARWIN_BG: i32 = 0x1000;
    // SAFETY: es la función de `sys/resource.h`, no recibe punteros y el 0 es el hilo que llama. Si
    // falla, el hilo sigue con su prioridad de siempre.
    let _ = unsafe { setpriority(PRIO_DARWIN_THREAD, 0, PRIO_DARWIN_BG) };
}

/// Le devuelve al hilo la prioridad de siempre: los de la app se reutilizan para otras cosas.
fn hilo_como_siempre() {
    unsafe extern "C" {
        fn setpriority(cual: i32, quien: u32, prioridad: i32) -> i32;
    }
    const PRIO_DARWIN_THREAD: i32 = 3;
    // SAFETY: es la función de `sys/resource.h`, no recibe punteros y el 0 es el hilo que llama. Quitar una prioridad
    // que no se había bajado no hace nada.
    let _ = unsafe { setpriority(PRIO_DARWIN_THREAD, 0, 0) };
}

/// Este hilo, sin prisa hasta que se suelte: los de la app se reutilizan, y sin devolverle la suya lo siguiente
/// que hiciera iría a paso de tortuga.
pub struct SinPrisa;

impl SinPrisa {
    pub fn nueva() -> Self {
        hilo_sin_prisa();
        Self
    }
}

impl Drop for SinPrisa {
    fn drop(&mut self) {
        hilo_como_siempre();
    }
}

/// Mantiene el Mac despierto mientras hay algo bajando; la pantalla sí puede apagarse.
#[derive(Debug, Default)]
pub struct Desvelo(Option<Child>);

impl Desvelo {
    /// Pide o suelta el desvelo. Llamarlo repetido no hace nada.
    pub fn ajustar(&mut self, despierto: bool) {
        self.pedir("-i", despierto);
    }

    /// Como [`Self::ajustar`], sin dejar tampoco que se apague la pantalla.
    pub fn ajustar_pantalla(&mut self, despierto: bool) {
        self.pedir("-di", despierto);
    }

    fn pedir(&mut self, que: &str, despierto: bool) {
        match (&mut self.0, despierto) {
            (None, true) => {
                // `-w` lo ata a esta app: si se cierra de golpe, el Mac vuelve a dormir.
                self.0 = Command::new("/usr/bin/caffeinate")
                    .args([que, "-w", &std::process::id().to_string()])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .ok();
            }
            (Some(proceso), false) => {
                let _ = proceso.kill();
                let _ = proceso.wait();
                self.0 = None;
            }
            _ => {}
        }
    }
}

impl Drop for Desvelo {
    fn drop(&mut self) {
        self.ajustar(false);
    }
}

/// Abre `url`, que se sirve en el `puerto` de este Mac, en una ventana del reproductor que instala
/// la app. Va encerrado como el que se incrusta: no escribe, no lanza nada, no ve los archivos de la
/// persona y solo se conecta a ese puerto. Si no se puede encerrar, no se abre.
///
/// Empieza en el segundo `desde` y con los subtítulos que se sirvan en `subtitulos`.
pub fn reproducir(
    url: &str,
    puerto: u16,
    desde: f64,
    subtitulos: &[&str],
    mpv: Option<&Path>,
) -> Result<Child, String> {
    let mpv = mpv.ok_or(t!(
        "El reproductor aún se está preparando; prueba en un minuto"
    ))?;
    para_ver(url, puerto, desde, subtitulos, mpv)
        .map_err(|e| no_se_abre(&undaload_engines::fallos::causa(&e)))?
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| no_se_abre(&undaload_engines::fallos::causa(&e)))
}

fn para_ver(
    url: &str,
    puerto: u16,
    desde: f64,
    subtitulos: &[&str],
    mpv: &Path,
) -> undaload_engines::Result<Command> {
    let mut orden = encerrado(mpv, puerto)?;
    orden
        .arg(format!("--start={:.1}", desde.max(0.0)))
        .args(subtitulos.iter().map(|s| format!("--sub-file={s}")))
        .args(["--", url]);
    Ok(orden)
}

/// La orden de mpv dentro de su caja, a falta de lo que ha de abrir.
fn encerrado(mpv: &Path, puerto: u16) -> undaload_engines::Result<Command> {
    let programa = mpv.canonicalize()?;
    // Sus bibliotecas van dentro de `mpv.app`; suelto, al lado.
    let suyo = programa
        .ancestors()
        .find(|a| undaload_sistema::es_app(a))
        .or_else(|| programa.parent());
    let mut orden = undaload_sistema::caja::Caja {
        programa: &programa,
        lee: suyo,
        escribe: None,
        puerto: Some(puerto),
    }
    .orden_con_ventana()?;
    orden.args([
        "--no-config",
        "--load-scripts=no",
        "--ytdl=no",
        "--access-references=no",
        "--title=Undaload",
        "--force-window=yes",
        "--keep-open=yes",
        "--slang=es,spa",
    ]);
    Ok(orden)
}

/// Qué se dice cuando el reproductor no llega a abrirse, con lo que se puede hacer.
fn no_se_abre(causa: &str) -> String {
    tf!("No se ha podido abrir el reproductor ({causa}). {SIN_REPRODUCTOR}")
}

/// Como [`no_se_abre`], para el que arrancó y se ha cerrado con un fallo.
pub fn se_cerro_mal(causa: &str) -> String {
    tf!("El reproductor se ha cerrado con un fallo ({causa}). {SIN_REPRODUCTOR}")
}

textos! { const SIN_REPRODUCTOR: &str =
t!("Prueba a abrirlo desde el Finder, con «Mostrar en el Finder»"); }

/// Bytes libres y totales del volumen donde está `ruta`.
pub fn disco(ruta: &std::path::Path) -> Option<(u64, u64)> {
    volumen(ruta).map(|v| (v.libre, v.total))
}

/// Un volumen, con lo que hace falta para saber si otro comparte su sitio.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Volumen {
    /// `/dev/disk3s5`, o la dirección si es de red.
    aparato: String,
    total: u64,
    pub(crate) libre: u64,
}

impl Volumen {
    /// ¿Lo que se escriba en uno se lo quita al otro? Los de un mismo contenedor APFS se reparten el sitio:
    /// son trozos del mismo disco y dicen medir lo mismo.
    pub(crate) fn comparte_sitio(&self, otro: &Self) -> bool {
        let disco = |a: &str| {
            let numero = a.strip_prefix("/dev/disk")?;
            Some(numero.split('s').next()?.to_owned())
        };
        self.aparato == otro.aparato
            || disco(&self.aparato)
                .is_some_and(|d| Some(d) == disco(&otro.aparato) && self.total == otro.total)
    }
}

/// El volumen donde está `ruta`, que tiene que existir.
pub(crate) fn volumen(ruta: &std::path::Path) -> Option<Volumen> {
    use std::os::unix::ffi::OsStrExt as _;
    let ruta = std::ffi::CString::new(ruta.as_os_str().as_bytes()).ok()?;
    // SAFETY: la ruta acaba en cero y vive durante la llamada, que solo escribe en una estructura propia y a cero.
    // `f_mntfromname` acaba en cero dentro de ella.
    let (v, aparato) = unsafe {
        let mut v: libc::statfs = std::mem::zeroed();
        if libc::statfs(ruta.as_ptr(), &raw mut v) != 0 {
            return None;
        }
        let aparato = std::ffi::CStr::from_ptr(v.f_mntfromname.as_ptr());
        (v, aparato.to_string_lossy().into_owned())
    };
    let bloque = u64::from(v.f_bsize);
    let libre = v.f_bavail * bloque;
    #[cfg(test)]
    let libre = crate::recorridos::mac::disco_lleno().unwrap_or(libre);
    Some(Volumen {
        aparato,
        total: v.f_blocks * bloque,
        libre,
    })
}

thread_local! {
    /// La ventana de la app. Solo existe en el hilo de la interfaz.
    static VENTANA: std::cell::RefCell<Option<rune::WindowHandle>> =
        const { std::cell::RefCell::new(None) };
}

thread_local! {
    /// El asa de la app en marcha. Sin ella (pruebas y capturas) no hay ventana que abrir, barra
    /// de menús que montar ni inicio de sesión que tocar.
    static ASA: std::cell::RefCell<Option<AppHandle<State>>> =
        const { std::cell::RefCell::new(None) };
}

/// Guarda el asa de la app real.
pub fn recordar_asa(asa: AppHandle<State>) {
    ASA.with(|a| *a.borrow_mut() = Some(asa));
    crate::menus::apretar::poner();
}

/// El asa de la app, si es la de verdad.
pub fn asa() -> Option<AppHandle<State>> {
    ASA.with(|a| a.borrow().clone())
}

/// Enseña la ventana, también si estaba cerrada, y la trae delante. Todo lo que la abre pasa por aquí:
/// el Dock vuelve antes que ella, o macOS la enseñaría sin su barra de menús.
pub fn abrir_ventana() {
    if let Some(asa) = asa() {
        crate::bandeja::con_dock(true);
        asa.open();
    }
}

/// ¿Está cerrada la ventana de la app de verdad? Minimizada u oculta con ⌘H no lo está.
pub fn ventana_cerrada() -> bool {
    asa().is_some_and(|a| !a.is_visible())
}

/// Lo que dice el sistema sobre abrir la app al iniciar sesión.
pub fn inicio_de_sesion() -> Option<LoginItemStatus> {
    asa().map(|_| rune::login_item::status())
}

/// Lo mismo sin esperarlo: se lo pregunta a otro proceso, y con el Mac cargado puede tardar. Llega como un [`Evento`], y mientras
/// vale lo último que se supo.
pub fn mirar_inicio_de_sesion(s: &mut State) {
    if asa().is_none() {
        return;
    }
    s.al_iniciar_vez += 1;
    let (vez, buzon) = (s.al_iniciar_vez, s.entorno.buzon());
    s.entorno.runtime.spawn_blocking(move || {
        buzon.enviar(Evento::AlIniciar(vez, rune::login_item::status()));
    });
}

/// Apunta o quita la app de los elementos de inicio. Devuelve cómo queda, o por qué no se pudo.
pub fn cambiar_inicio_de_sesion(abrir: bool) -> Result<LoginItemStatus, String> {
    if asa().is_none() {
        return Err(t!("Solo la app instalada puede abrirse al iniciar sesión").to_owned());
    }
    rune::login_item::set_enabled(abrir).map_err(|e| {
        undaload_sistema::diario::anotar("inicio de sesión", e);
        t!("macOS no ha dejado cambiarlo").to_owned()
    })
}

/// Guarda la ventana recién creada.
pub fn recordar_ventana(ventana: &rune::WindowHandle) {
    VENTANA.with(|v| *v.borrow_mut() = Some(ventana.clone()));
}

/// ¿Es la de la app la ventana con ese número?
pub fn es_la_ventana(numero: isize) -> bool {
    let suyo = VENTANA.with(|v| v.borrow().as_ref()?.window_number());
    suyo.is_some_and(|n| isize::try_from(n) == Ok(numero))
}

/// El contenido de una ventana y el sitio útil de su pantalla, en puntos del escritorio.
pub fn marcos(p: &rune::WindowPlacement) -> Option<(Marco, Marco)> {
    let ((zx, zy), (zw, zh)) = p.logical_work_area()?;
    let (ancho, alto) = p.logical_content_size();
    let en_puntos = |n: i32| (f64::from(n) / p.scale) as f32;
    let (x, y) = p.content_position;
    Some((
        [en_puntos(x), en_puntos(y), ancho, alto],
        [zx as f32, zy as f32, zw, zh],
    ))
}

/// Lo mismo, de la ventana de la app.
pub fn marcos_de_la_ventana() -> Option<(Marco, Marco)> {
    VENTANA.with(|v| marcos(&v.borrow().as_ref()?.placement()?))
}

/// La ventana de la app y las que tiene por delante. Sin ventana, nada.
pub(crate) fn por_delante() -> Option<(undaload_manos::ax::Marco, Vec<undaload_manos::ax::Marco>)> {
    let numero = VENTANA.with(|v| v.borrow().as_ref()?.window_number())?;
    undaload_manos::ax::por_delante(numero)
}

/// ¿Se ejecuta desde su paquete? En desarrollo no.
pub fn empaquetada() -> bool {
    // SAFETY: son dos lecturas de NSBundle, que se pueden hacer desde cualquier hilo.
    unsafe {
        let paquete: *mut AnyObject = msg_send![class!(NSBundle), mainBundle];
        let id: *mut AnyObject = msg_send![paquete, bundleIdentifier];
        !id.is_null()
    }
}

/// ¿Hay una ventana de verdad? En pruebas y capturas no.
pub fn con_ventana() -> bool {
    VENTANA.with(|v| v.borrow().is_some())
}

/// `true` si la ventana no está oculta por la app en macOS (`⌘H` o `open -j`).
/// Sin ventana registrada (pruebas y `undaload-headless`) se considera visible.
pub fn app_visible() -> bool {
    !con_ventana() || !crate::palabras::app_oculta()
}

/// ¿Es la app con la que se está?
pub fn app_delante() -> bool {
    con_ventana() && crate::copiado::mac::delante()
}

/// Traduce el menú de la app en cuanto existe. Dice si ya está; sin ventana no hay menú.
pub fn traducir_menu() -> bool {
    con_ventana() && crate::palabras::menu_de_la_app()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La pregunta sale al entrar en Ajustes y contesta cuando puede: si entretanto se ha cambiado, manda lo cambiado. Y a
    /// quien entra no se le hace esperar por ella.
    #[test]
    fn lo_del_inicio_de_sesion_no_se_espera_ni_pisa_lo_cambiado() {
        use LoginItemStatus::{Disabled, Enabled};
        let mut s = State::default();
        let dice = |s: &mut State, vez, estado| {
            crate::runtime::aplicar(s, Evento::AlIniciar(vez, estado));
            s.al_iniciar
        };
        assert_eq!(dice(&mut s, 0, Enabled), Some(Enabled));
        s.poner_al_iniciar(Disabled);
        assert_eq!(dice(&mut s, 0, Enabled), Some(Disabled), "llega tarde");
        let vez = s.al_iniciar_vez;
        assert_eq!(dice(&mut s, vez, Enabled), Some(Enabled));

        let codigo = include_str!("state.rs");
        let entrar = codigo.split("pub fn ir_a(").nth(1).expect("está");
        let entrar = entrar.split("\n    }\n").next().expect("acaba");
        assert!(entrar.contains("mirar_inicio_de_sesion(self)"));
        assert!(
            !entrar.contains("::inicio_de_sesion("),
            "en el hilo de la ventana, no"
        );
    }

    /// Los hilos de la app se reutilizan: el que se deja sin prisa hace a paso de tortuga lo siguiente.
    #[test]
    fn al_acabar_lo_que_no_corre_prisa_el_hilo_recupera_la_suya() {
        unsafe extern "C" {
            fn getpriority(cual: i32, quien: u32) -> i32;
        }
        const PRIO_DARWIN_THREAD: i32 = 3;
        // SAFETY: es la función de `sys/resource.h`, no recibe punteros y el 0 es el hilo que llama.
        let sin_prisa = || unsafe { getpriority(PRIO_DARWIN_THREAD, 0) } == 1;
        assert!(!sin_prisa());
        let suelta = SinPrisa::nueva();
        assert!(sin_prisa());
        drop(suelta);
        assert!(!sin_prisa());
    }

    /// Si otra app tiene Escape cogido, el asistente sigue con su botón de parar y queda dicho por qué.
    #[test]
    fn un_atajo_que_no_se_puede_poner_queda_apuntado_y_uno_que_ya_no_esta_no() {
        let apuntado = undaload_sistema::diario::recoger(|| {
            assert!(atajo(Err(ShortcutError::Conflict)).is_none());
            soltar_atajo(Err(ShortcutError::Backend("busy".into())));
        });
        assert_eq!(apuntado.len(), 2, "{apuntado:?}");
        let nada = undaload_sistema::diario::recoger(|| {
            soltar_atajo(Err(ShortcutError::UnknownId));
            soltar_atajo(Ok(()));
        });
        assert!(nada.is_empty(), "{nada:?}");
    }
    use std::io::{Read as _, Write as _};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn dos_volumenes_de_un_mismo_contenedor_comparten_sitio() {
        let v = |aparato: &str, total| Volumen {
            aparato: aparato.into(),
            total,
            libre: 1,
        };
        let mio = v("/dev/disk3s5", 2_000);
        assert!(mio.comparte_sitio(&v("/dev/disk3s5", 2_000)));
        assert!(mio.comparte_sitio(&v("/dev/disk3s1s1", 2_000)));
        // Dos particiones de un disco, otro disco y uno de red.
        assert!(!mio.comparte_sitio(&v("/dev/disk3s2", 500)));
        assert!(!mio.comparte_sitio(&v("/dev/disk30s5", 2_000)));
        assert!(!mio.comparte_sitio(&v("//ana@nas/cosas", 2_000)));
        let aqui = volumen(&std::env::temp_dir()).expect("este disco");
        assert!(aqui.libre <= aqui.total && aqui.comparte_sitio(&aqui));
    }

    /// B21: en su ventana se sigue por donde se iba y con los subtítulos puestos.
    #[test]
    fn en_su_ventana_empieza_donde_se_dejo_y_con_sus_subtitulos() {
        let url = "http://127.0.0.1:4100/v";
        let subtitulo = "http://127.0.0.1:4100/s.srt";
        let orden =
            para_ver(url, 4100, 754.26, &[subtitulo], Path::new("/bin/echo")).expect("orden");
        let dicho: Vec<_> = orden.get_args().map(|a| a.to_string_lossy()).collect();
        let fin = &dicho[dicho.len() - 4..];
        assert_eq!(
            fin,
            [
                "--start=754.3",
                &format!("--sub-file={subtitulo}"),
                "--",
                url
            ]
        );
    }

    /// Sirve `cuerpo` una vez por conexión y cuenta las que llegan.
    fn servir(cuerpo: Vec<u8>) -> (u16, Arc<AtomicUsize>) {
        let escucha = TcpListener::bind("127.0.0.1:0").expect("escucha");
        let puerto = escucha.local_addr().expect("puerto").port();
        let llegadas = Arc::new(AtomicUsize::new(0));
        let apunta = llegadas.clone();
        std::thread::spawn(move || {
            for mut flujo in escucha.incoming().flatten() {
                apunta.fetch_add(1, Ordering::SeqCst);
                let _ = flujo.read(&mut [0; 4096]);
                let _ = write!(
                    flujo,
                    "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    cuerpo.len()
                );
                let _ = flujo.write_all(&cuerpo);
            }
        });
        (puerto, llegadas)
    }

    /// Un cuarto de segundo de silencio.
    fn silencio() -> Vec<u8> {
        let muestras = [0u8; 4000];
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + muestras.len() as u32).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16u32.to_le_bytes());
        wav.extend([1, 0, 1, 0]);
        wav.extend(8000u32.to_le_bytes());
        wav.extend(16000u32.to_le_bytes());
        wav.extend([2, 0, 16, 0]);
        wav.extend(b"data");
        wav.extend((muestras.len() as u32).to_le_bytes());
        wav.extend(muestras);
        wav
    }

    #[test]
    #[ignore = "necesita un mpv de verdad: UNDALOAD_MPV=…/mpv.app/Contents/MacOS/mpv"]
    fn en_vivo_el_mpv_encerrado_abre_lo_de_su_puerto_y_nada_mas() {
        let mpv = std::path::PathBuf::from(std::env::var_os("UNDALOAD_MPV").expect("UNDALOAD_MPV"));
        let (suyo, pedidos) = servir(silencio());
        let (otro, ajenos) = servir(silencio());
        let abrir = |puerto: u16| {
            encerrado(&mpv, suyo)
                .expect("orden")
                // Sin ventana ni sonido.
                .args([
                    "--vo=null",
                    "--ao=null",
                    "--force-window=no",
                    "--keep-open=no",
                    "--",
                    &format!("http://127.0.0.1:{puerto}/a.wav"),
                ])
                .output()
                .expect("arranca")
        };
        let bien = abrir(suyo);
        assert!(
            bien.status.success(),
            "{}",
            String::from_utf8_lossy(&bien.stdout)
        );
        assert!(pedidos.load(Ordering::SeqCst) > 0);
        assert!(!abrir(otro).status.success());
        assert_eq!(ajenos.load(Ordering::SeqCst), 0);
    }
}
