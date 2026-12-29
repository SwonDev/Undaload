//! La versión de antes, sin ventana, mira arrancar a la nueva. Si se cae o se queda colgada antes de
//! darse por buena, repone la de antes y la abre.
//!
//! Vigila la vieja y no la nueva porque es la que se sabe que funciona. Cuando la app se reabre ya puesta
//! al día, hasta que se ve algo de eso se encarga `rune-update`; aquí se cubre desde ahí, y todo cuando
//! se instaló al cerrar, que nadie más mira.

use std::ffi::OsString;
use std::io::{BufReader, PipeWriter, Read, Write as _};
use std::os::fd::AsFd as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use rune_update::apply::{MacosApplyArgs, build_macos_apply_argv, parse_macos_apply_argv};
use rune_update::macos::supervisor::wait_for_exit;
use rune_update::macos::{bundle, receipt};
use rune_update::store::ApplyFailureKind;
use serde::{Deserialize, Serialize};
use undaload_sistema::procesos;
use undaload_sistema::unico::{Toma, los_tiene_alguien, tomar_de_paso};

use crate::registro::{Registro, Via};
use crate::{Reabrir, Sitio, anotar, arranque, copia, mac, secuencia};

/// Es un contrato entre versiones: la que vigila es más vieja que la que la llama. Si cambia lo que
/// significa la orden, cambia el número, y la vieja que no lo entienda no hace nada.
const VIGILAR: &str = "--vigilar-arranque-1";
/// La de `rune-update`: cambia el paquete por el que lleva dentro a quien la recibe. Solo la dan las copias
/// anteriores a [`PONER`], que dejaban que lo hiciera la preparada.
const CAMBIAR: &str = "--apply-update";
/// La de ahora: la recibe la app instalada, con la huella de lo que pasó el ensayo y lo mismo que [`CAMBIAR`]. Quien la da y
/// quien la cumple son la misma versión.
const PONER: &str = "--poner-1";
/// Lo que se espera a que la nueva empiece, al reabrirla, antes de pedirlo otra vez, y las veces que se pide antes de volver a la
/// de antes. La primera vez macOS la mira entera, y en un disco lento tarda; volver sin motivo es peor que esperar.
const EMPIEZA: Duration = Duration::from_secs(20);
const VECES: u32 = 3;
const CADA: Duration = Duration::from_millis(200);
/// Lo que se espera a que se cierre la que hay. Guardar en un disco lento le lleva unos segundos.
const SE_CIERRA: Duration = Duration::from_secs(60);

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Orden {
    pub(crate) carpeta: PathBuf,
    /// Copia de la app de antes y su ejecutable.
    pub(crate) anterior: PathBuf,
    pub(crate) ejecutable: PathBuf,
    /// Dónde está la nueva.
    pub(crate) app: PathBuf,
    pub(crate) proceso: u32,
    pub(crate) version: String,
    pub(crate) huella: String,
    pub(crate) via: Via,
    /// Ya se sabe que no arranca: en cuanto termine, se repone.
    pub(crate) reponer: bool,
    pub(crate) reabrir: Reabrir,
    pub(crate) paciencia: Duration,
    /// La cuenta del Mac de quien la usa.
    #[serde(default = "mac::esta_cuenta")]
    pub(crate) cuenta: u32,
}

/// Lo que la nueva le va diciendo a quien la vigila, por su entrada y sin pasar por el disco, que puede estar lleno. Una
/// versión de antes que no lo entienda sigue mirando el registro.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Dicho {
    Nada,
    /// Se ha visto en marcha.
    Vista,
    /// Funciona.
    Buena,
    /// Se cierra bien.
    Cerrada,
}

impl Dicho {
    const TODOS: [(Self, u8); 3] = [
        (Self::Vista, b'v'),
        (Self::Buena, b'b'),
        (Self::Cerrada, b'c'),
    ];
}

/// La entrada de quien vigila a este proceso.
static QUIEN_VIGILA: Mutex<Option<PipeWriter>> = Mutex::new(None);

pub(crate) fn decir(que: Dicho) {
    let mut quien = QUIEN_VIGILA.lock().unwrap_or_else(PoisonError::into_inner);
    let letra = Dicho::TODOS.iter().find(|(d, _)| *d == que);
    if let (Some(entrada), Some((_, letra))) = (quien.as_mut(), letra) {
        // Si ya no está, no hay a quién decírselo.
        let _ = entrada.write_all(&[*letra]);
    }
}

/// Lo último que ha dicho la vigilada.
fn escuchar(entrada: impl Read + Send + 'static) -> Arc<Mutex<Dicho>> {
    let dicho = Arc::new(Mutex::new(Dicho::Nada));
    let suyo = dicho.clone();
    std::thread::spawn(move || {
        for letra in BufReader::new(entrada).bytes().map_while(Result::ok) {
            if let Some((que, _)) = Dicho::TODOS.iter().find(|(_, l)| *l == letra) {
                let mut ultimo = suyo.lock().unwrap_or_else(PoisonError::into_inner);
                *ultimo = (*ultimo).max(*que);
            }
        }
    });
    dicho
}

impl Orden {
    /// Se la da a la versión de antes. Dice si ha empezado.
    pub(crate) fn lanzar(&self) -> bool {
        let (Ok(orden), Ok((lee, escribe))) = (serde_json::to_string(self), std::io::pipe()) else {
            return false;
        };
        // Va en su propio grupo: no cae con ella.
        let argumentos = [VIGILAR.into(), orden.into()];
        if mac::lanzar_y_que_siga(&self.ejecutable, &argumentos, Some(lee.as_fd())).is_err() {
            return false;
        }
        *QUIEN_VIGILA.lock().unwrap_or_else(PoisonError::into_inner) = Some(escribe);
        true
    }
}

/// Encarga a otro proceso de la app instalada que ponga lo preparado cuando esta se cierre. `firma` es la huella de lo que
/// pasó el ensayo.
pub(crate) fn mandar_poner(a: &MacosApplyArgs, firma: &str) -> std::io::Result<()> {
    let mut argumentos: Vec<OsString> = vec![PONER.into(), firma.into()];
    argumentos.extend(build_macos_apply_argv(a));
    let quien = mac::lanzar_y_que_siga(&a.dest.join(&a.exe_rel), &argumentos, None)?;
    // Para que al abrirse otra sepa si aún hay quien lo ponga. Si no se puede apuntar, lo pone este igual.
    let _ = Registro::cambiar(&a.updates, |r| {
        if let Some(e) = &mut r.entrega {
            e.quien = u32::try_from(quien.grupo()).unwrap_or_default();
            e.desde = procesos::empezo(e.quien).unwrap_or_default();
        }
    });
    Ok(())
}

/// ¿Es esa la orden con la que se lanza a quien la pone?
pub(crate) fn es_quien_la_pone(orden: &str) -> bool {
    orden.split(' ').any(|parte| parte == PONER)
}

/// Un cambio que se pidió y no llegó a hacerse, porque quien lo hacía no está: se pone ahora, antes de abrir nada. `false`
/// si no hay o ya no se puede, y entonces se sigue con esta.
///
/// Se hace una vez por cambio: si tampoco sale, la app se abre y se baja otra vez. Lo preparado pasó el ensayo, y ahora se
/// comprueba de nuevo que lo firma Undaload, que es lo que mira quien lo pone.
pub(crate) fn retomar(sitio: &Sitio, r: &mut Registro) -> bool {
    let Some((orden, firma)) = por_poner(sitio, r) else {
        return false;
    };
    if let Some(e) = &mut r.entrega {
        e.retomada = true;
    }
    // Sin poder apuntarlo se repetiría sin fin, y la app no llegaría a abrirse.
    if let Err(e) = r.guardar(&sitio.carpeta) {
        anotar(format_args!("no se pudo apuntar el arranque: {e}"));
        return false;
    }
    match mandar_poner(&orden, &firma) {
        Ok(()) => {
            anotar(format_args!(
                "se cerró para ponerse la {} y no se puso: se pone ahora",
                orden.version
            ));
            true
        }
        Err(e) => {
            anotar(format_args!("no se puede poner la {}: {e}", orden.version));
            false
        }
    }
}

fn por_poner(sitio: &Sitio, r: &Registro) -> Option<(MacosApplyArgs, String)> {
    let app = sitio.app.as_deref()?;
    let entrega = r.entrega.as_ref().filter(|e| {
        e.de == sitio.version && secuencia(&e.a) > secuencia(&e.de) && !e.retomada && !e.hay_quien()
    })?;
    // Si macOS no la dejó poner, ya se sabe por qué y no se insiste.
    if receipt::peek_apply_failure_info(&sitio.carpeta).is_some_and(|f| f.version == entrega.a) {
        return None;
    }
    let recibo = receipt::read_staged_receipt(&sitio.carpeta)
        .filter(|r| r.version == entrega.a && r.sha256 == entrega.huella)?;
    let preparada = recibo.ready_dir(&sitio.carpeta)?;
    let nueva = bundle::find_app_bundle(&preparada.join("unpacked")).ok()?;
    // Sin la de ahora guardada no se podría volver.
    let guardada = mac::version_de(&sitio.anterior(app)).as_ref() == Some(&sitio.version);
    if !guardada
        || mac::estorbo(app).is_some()
        || mac::abierta_en_otra_cuenta(&app.join(&sitio.ejecutable), sitio.cuenta)
    {
        return None;
    }
    if let Err(e) = mac::es_de_las_mias(&nueva) {
        anotar(format_args!("lo preparado no vale: {e}"));
        return None;
    }
    let firma = mac::huella_de_la_firma(&nueva)?;
    let orden = MacosApplyArgs {
        wait: std::process::id(),
        dest: app.to_owned(),
        staged: nueva,
        ready_dir: preparada,
        exe_rel: sitio.ejecutable.clone(),
        version: recibo.version,
        sha256: recibo.sha256,
        updates: sitio.carpeta.clone(),
        relaunch: true,
        no_activate: false,
        rest: Vec::new(),
    };
    Some((orden, firma))
}

/// Si este proceso se ha lanzado para cambiar el paquete o para vigilar un arranque, lo hace y no vuelve.
/// Tiene que ser lo primero de `main`. `datos` es la carpeta de datos de la app y `reabrir`, como se reabre.
///
/// Cualquier programa puede abrir la app con estas órdenes, y se cumplirían con los permisos que la persona ha
/// dado a Undaload. Por eso solo valen para cambiar una Undaload por otra posterior, desde donde lo hace ella: si
/// algo no cuadra, sale sin tocar nada.
pub fn atender(datos: Option<&Path>, reabrir: Reabrir) {
    let crudos: Vec<_> = std::env::args_os().skip(1).collect();
    let Some(cual) = crudos
        .first()
        .filter(|a| *a == CAMBIAR || *a == PONER || *a == VIGILAR)
    else {
        return;
    };
    if mac::los_mios().is_none() {
        // Una copia sin certificado no pone ni repone nada: no hay con qué saber que es de Undaload.
        std::process::exit(2);
    }
    if cual == VIGILAR {
        let orden = crudos
            .get(1)
            .and_then(|o| serde_json::from_str::<Orden>(o.to_str()?).ok())
            .filter(|orden| orden.reabrir == reabrir)
            .and_then(|orden| Some((vigilancia_legitima(&orden, datos)?, orden)));
        std::process::exit(match orden {
            Some((dentro, orden)) => {
                vigilar(&orden, &dentro);
                0
            }
            None => 2,
        });
    }
    let (firma, suyos) = if cual == PONER {
        let firma = crudos.get(1).and_then(|f| f.to_str());
        (firma, crudos.get(2..).filter(|_| firma.is_some()))
    } else {
        (None, Some(&crudos[..]))
    };
    let cambio = suyos
        .and_then(parse_macos_apply_argv)
        .and_then(|a| cambio_legitimo(&a, firma, datos).map(|carpeta| (a, carpeta)));
    std::process::exit(match cambio {
        Some((a, carpeta)) => poner(&a, firma, carpeta, reabrir),
        None => 2,
    });
}

/// ¿Es este el ejecutable `dentro` de `paquete`?
fn es_este(paquete: &Path, dentro: &Path) -> Option<bool> {
    let relativo = dentro
        .components()
        .all(|c| matches!(c, std::path::Component::Normal(_)));
    let este = std::env::current_exe().ok()?.canonicalize().ok()?;
    Some(relativo && paquete.join(dentro).canonicalize().ok()? == este)
}

/// ¿Son `paquete` y `app` dos Undaload de la misma copia? Devuelve la versión de cada una.
fn las_dos(paquete: &Path, app: &Path) -> Option<(u64, u64)> {
    // Un enlace llevaría el cambio a otro sitio.
    if !app.symlink_metadata().ok()?.is_dir() {
        return None;
    }
    let ((suya, mia), (otra, puesta)) = (mac::identidad(paquete)?, mac::identidad(app)?);
    // La publicada y la de este Mac se llaman igual y no llevan lo mismo.
    let la_misma = suya == otra && mac::marca(paquete) == mac::marca(app);
    la_misma.then_some((secuencia(&mia)?, secuencia(&puesta)?))
}

/// ¿Está `carpeta` donde se trabaja con las actualizaciones de `app`: con sus datos, o al lado si es otro disco?
fn es_de_trabajo(carpeta: &Path, app: &Path, datos: Option<&Path>) -> Option<bool> {
    let carpeta = carpeta.canonicalize().ok()?;
    let suya = datos?.join(crate::CARPETA).canonicalize().ok();
    let al_lado = receipt::target_volume_stage_dir(app, crate::NOMBRE)
        .filter(|c| receipt::is_private_owned_dir(c))
        .and_then(|c| c.canonicalize().ok());
    Some([suya, al_lado].contains(&Some(carpeta)))
}

/// Cambia la app por la preparada y, si se pide, la abre. Devuelve con qué sale este proceso. Si algo no va, sigue la de
/// antes.
fn poner(a: &MacosApplyArgs, firma: Option<&str>, datos: &Path, reabrir: Reabrir) -> i32 {
    undaload_sistema::diario::abrir(datos);
    let abrirla = || {
        if a.relaunch {
            let sin_ventana = arranque::sale_sin_ventana(&a.updates);
            mac::abrir(&a.dest, &a.exe_rel, reabrir, sin_ventana || a.no_activate);
        }
    };
    if a.wait != 0 && !wait_for_exit(a.wait, SE_CIERRA) {
        anotar("no se cambia nada: la app no termina de cerrarse");
        if a.relaunch {
            // La persona ha pedido que se vuelva a abrir: cuando acabe, la misma.
            while !wait_for_exit(a.wait, SE_CIERRA) {}
            abrirla();
        }
        return 3;
    }
    // Hasta soltarlo, los datos son suyos: quien la abra mientras se cambia espera.
    let cerrojo = match tomar_de_paso(datos, Some(&a.dest)) {
        Ok(Toma::Mia(cerrojo)) => cerrojo,
        Ok(Toma::DeOtra(_)) => {
            anotar("no se cambia nada: la han vuelto a abrir");
            return 3;
        }
        Err(e) => {
            anotar(format_args!("no se cambia nada: {e}"));
            abrirla();
            return 3;
        }
    };
    // Si se quedó parado, la app se ha podido abrir entretanto: lo olvidó, y con ello borró lo guardado para volver. Quien trae
    // `firma` es de esta misma versión, que siempre lo apunta.
    let sigue_pedida = |r: Registro| r.entrega.is_some_and(|e| e.a == a.version);
    if firma.is_some() && !Registro::abrir(&a.updates).is_ok_and(sigue_pedida) {
        anotar(format_args!(
            "no se cambia nada: la {} ya no se pide",
            a.version
        ));
        drop(cerrojo);
        abrirla();
        return 3;
    }
    let nueva = mac::Aparte::copiar(&a.staged, &mac::cerca_de(&a.dest, &a.updates));
    // Todo otra vez, y sobre la copia: mientras se esperaba, otro programa puede haber puesto otra cosa.
    if let Ok(nueva) = &nueva
        && let Err(e) = vale(a, firma, datos, &nueva.app)
    {
        anotar(format_args!("no se cambia nada, lo preparado no vale: {e}"));
        let _ = copia::borrar(&a.ready_dir);
        drop(cerrojo);
        abrirla();
        return 3;
    }
    let hecho = nueva.and_then(|nueva| {
        // Si se va la luz al poco de instalarla, que no quede a medio escribir.
        copia::al_disco(&nueva.app).map_err(|e| e.to_string())?;
        mac::poner(&a.updates, &nueva.app, &a.dest)
    });
    match &hecho {
        Ok(()) => apuntar_el_cambio(a),
        Err(e) => {
            anotar(format_args!("no se ha podido cambiar la app: {e}"));
            receipt::record_apply_failure_classified(
                &a.updates,
                &a.version,
                Some(&a.sha256),
                ApplyFailureKind::MechanismBlocked,
                e,
            );
        }
    }
    drop(cerrojo);
    // La nueva o, si no se ha podido, la de antes.
    abrirla();
    if a.relaunch && hecho.is_ok() {
        ver_que_empieza(a, datos, reabrir, &abrirla);
    }
    i32::from(hecho.is_err())
}

/// ¿Es `nueva`, que ya es una copia propia, lo que hay que poner?
fn vale(a: &MacosApplyArgs, firma: Option<&str>, datos: &Path, nueva: &Path) -> Result<(), String> {
    cambio_legitimo(a, firma, Some(datos)).ok_or("ya no es lo que era")?;
    mac::es_de_las_mias(nueva)?;
    let (suya, puesta) = las_dos(nueva, &a.dest).ok_or("no es otra Undaload")?;
    if suya <= puesta || mac::version_de(nueva).as_ref() != Some(&a.version) {
        return Err("no es la versión que se esperaba".to_owned());
    }
    match firma {
        Some(firma) if mac::huella_de_la_firma(nueva).as_deref() != Some(firma) => {
            Err("no es lo que pasó el ensayo".to_owned())
        }
        _ => Ok(()),
    }
}

/// Desde que coge los datos la vigila la versión de antes. Si no llega ni a eso, macOS no la abre: vuelve la de antes.
///
/// Se pide que se abra varias veces, y no hace nada si ya se está abriendo: una versión buena no puede quedar por mala porque
/// macOS no haya hecho caso a la primera. Si alguien tiene ya los datos no se pide: es ella, que los está copiando, y a una abierta
/// macOS le pide que enseñe la ventana.
fn ver_que_empieza(a: &MacosApplyArgs, datos: &Path, reabrir: Reabrir, abrirla: &dyn Fn()) {
    let empezada = |r: Registro| {
        r.confirmada.as_ref() == Some(&a.version)
            || r.estreno.is_some_and(|e| e.version == a.version)
    };
    for otra_vez in 0..VECES {
        if otra_vez > 0 && !los_tiene_alguien(datos) {
            abrirla();
        }
        let limite = Instant::now() + EMPIEZA;
        while Instant::now() < limite {
            if Registro::abrir(&a.updates).is_ok_and(empezada) {
                return;
            }
            std::thread::sleep(CADA);
        }
    }
    anotar("la versión nueva no llega a empezar");
    let anterior = mac::cerca_de(&a.dest, &a.updates).join(mac::ANTERIOR);
    let orden = Orden {
        carpeta: a.updates.clone(),
        ejecutable: anterior.join(&a.exe_rel),
        anterior,
        app: a.dest.clone(),
        proceso: 0,
        version: a.version.clone(),
        huella: a.sha256.clone(),
        via: Via::AlCerrar,
        reponer: true,
        reabrir,
        paciencia: Duration::ZERO,
        cuenta: mac::esta_cuenta(),
    };
    reponer(&orden, &a.exe_rel);
}

/// Lo que apunta `rune-update` cuando el cambio lo hace él. El primer arranque lo vigila entero la versión de antes, como
/// cuando se instala al cerrar.
fn apuntar_el_cambio(a: &MacosApplyArgs) {
    receipt::clear_staged_receipt(&a.updates);
    receipt::clear_apply_failure(&a.updates);
    receipt::write_installed_receipt(&a.updates, &a.dest.join(&a.exe_rel), &a.version, &a.sha256);
    let hecho = Registro::cambiar(&a.updates, |r| {
        if let Some(e) = &mut r.entrega {
            e.via = Via::AlCerrar;
        }
    });
    if let Err(e) = hecho {
        anotar(format_args!("no se pudo apuntar cómo se ha cambiado: {e}"));
    }
    let _ = copia::borrar(&a.ready_dir);
    mac::dar_de_alta(&a.dest);
}

/// Con `firma` la cumple la app instalada; sin ella, la preparada, que es a quien se la da `rune-update`. Lo preparado ocupa
/// siempre el sitio de una anterior. Devuelve la carpeta de datos.
fn cambio_legitimo<'a>(
    a: &MacosApplyArgs,
    firma: Option<&str>,
    datos: Option<&'a Path>,
) -> Option<&'a Path> {
    let quien = if firma.is_some() { &a.dest } else { &a.staged };
    if !es_este(quien, &a.exe_rel)? {
        return None;
    }
    let (mia, puesta) = las_dos(&a.staged, &a.dest)?;
    let nombre = a.ready_dir.file_name()?.to_str()?;
    let vale = mia > puesta
        && nombre.starts_with(&format!("ready-{}-", a.sha256))
        && a.staged.parent()? == a.ready_dir.join("unpacked")
        && a.ready_dir.symlink_metadata().ok()?.is_dir()
        && es_de_trabajo(a.ready_dir.parent()?, &a.dest, datos)?
        && a.updates.canonicalize().ok()? == datos?.join(crate::CARPETA).canonicalize().ok()?;
    vale.then_some(datos?)
}

/// ¿Se está estrenando `version`? A la que ya se dio por buena no se la quita nadie: volverían los fallos ya corregidos.
fn se_estrena(carpeta: &Path, version: &str) -> bool {
    match Registro::abrir(carpeta) {
        Ok(r) => {
            r.confirmada.as_deref() != Some(version)
                && (r.estreno.is_some_and(|e| e.version == version)
                    || r.entrega.is_some_and(|e| e.a == version))
        }
        // Se vuelve también porque no se ha podido apuntar.
        Err(_) => true,
    }
}

/// La nueva se la da siempre a la copia guardada de una anterior. Devuelve dónde lleva esta su ejecutable.
fn vigilancia_legitima(orden: &Orden, datos: Option<&Path>) -> Option<PathBuf> {
    let dentro = orden.ejecutable.strip_prefix(&orden.anterior).ok()?;
    if !es_este(&orden.anterior, dentro)? {
        return None;
    }
    let (mia, puesta) = las_dos(&orden.anterior, &orden.app)?;
    let vale = mia < puesta
        && orden.anterior.file_name()? == mac::ANTERIOR
        && orden.anterior.symlink_metadata().ok()?.is_dir()
        && es_de_trabajo(orden.anterior.parent()?, &orden.app, datos)?
        && orden.carpeta.canonicalize().ok()? == datos?.join(crate::CARPETA).canonicalize().ok()?
        && se_estrena(&orden.carpeta, &orden.version);
    vale.then(|| dentro.to_path_buf())
}

/// Cómo ha acabado el primer arranque.
#[derive(Debug, PartialEq, Eq)]
enum Fin {
    Bien,
    /// Se ha caído.
    Caida,
    /// Sigue ahí, pero no responde.
    Colgada,
}

fn vigilar(orden: &Orden, dentro: &Path) {
    if let Some(datos) = orden.carpeta.parent() {
        undaload_sistema::diario::abrir(datos);
    }
    let fin = if orden.reponer {
        esperar_a_que_termine(orden);
        Fin::Caida
    } else {
        mirar(orden, &escuchar(std::io::stdin()))
    };
    match fin {
        Fin::Bien => return,
        Fin::Caida => {}
        Fin::Colgada => {
            // Sigue siendo quien lanzó este proceso, así que el número no es de otro.
            if sigue(orden) {
                let _ = Command::new("/bin/kill")
                    .args(["-KILL", &orden.proceso.to_string()])
                    .status();
                esperar_a_que_termine(orden);
            }
        }
    }
    reponer(orden, dentro);
}

/// Al morir quien lo lanzó, un proceso pasa a depender del sistema.
fn sigue(orden: &Orden) -> bool {
    std::os::unix::process::parent_id() == orden.proceso
}

fn esperar_a_que_termine(orden: &Orden) {
    let limite = Instant::now() + orden.paciencia;
    while sigue(orden) && Instant::now() < limite {
        std::thread::sleep(CADA);
    }
}

fn mirar(orden: &Orden, dicho: &Mutex<Dicho>) -> Fin {
    let desde = Instant::now();
    loop {
        // Antes de leer: lo último que escribió ya está.
        let viva = sigue(orden);
        if !viva {
            // Lo último que dijo puede estar aún de camino.
            std::thread::sleep(CADA);
        }
        let dicho = *dicho.lock().unwrap_or_else(PoisonError::into_inner);
        if dicho >= Dicho::Buena {
            return Fin::Bien;
        }
        match Registro::abrir(&orden.carpeta) {
            Ok(registro) => {
                if let Some(fin) = juzgar(&registro, orden, viva, desde.elapsed(), dicho) {
                    return fin;
                }
            }
            // Puede entenderse a la próxima. Si no, sin saber qué ha pasado no se cierra ni se cambia nada: al abrirla
            // otra vez lo decide ella, con la copia de los datos.
            Err(e) if !viva || desde.elapsed() > orden.paciencia => {
                anotar(format_args!("no se sabe cómo ha ido el arranque: {e}"));
                return Fin::Bien;
            }
            Err(_) => {}
        }
        std::thread::sleep(CADA);
    }
}

fn juzgar(r: &Registro, orden: &Orden, viva: bool, lleva: Duration, dicho: Dicho) -> Option<Fin> {
    let Some(estreno) = r.estreno.as_ref().filter(|e| e.version == orden.version) else {
        // Ya se dio por buena, o el registro es de otra.
        return Some(Fin::Bien);
    };
    if estreno.cerrado {
        return Some(Fin::Bien);
    }
    let visto = estreno.visto || dicho >= Dicho::Vista;
    // Sin haberse visto nada, tras reabrirse es `rune-update` quien repone.
    let de_rune = orden.via == Via::Reabriendo && !visto;
    match (viva, de_rune) {
        (false, true) => Some(Fin::Bien),
        (false, false) => Some(Fin::Caida),
        // Se da por buena sola a los pocos segundos, sin que nadie toque nada. El reloj no cuenta el rato
        // que el Mac duerme.
        (true, _) if lleva <= orden.paciencia => None,
        // A la que se ha visto en marcha no se la mata. Si se ha quedado colgada y la persona la fuerza a salir, vuelve la de
        // antes sin esperar a otro arranque.
        (true, _) if visto => None,
        (true, _) => Some(Fin::Colgada),
    }
}

fn reponer(orden: &Orden, dentro: &Path) {
    // Mientras se cambia no puede abrirse otra. Si ya la han abierto, su arranque lo vigila otro como este.
    let datos = orden.carpeta.parent().unwrap_or(&orden.carpeta);
    let cerrojo = match tomar_de_paso(datos, Some(&orden.app)) {
        Ok(Toma::Mia(cerrojo)) => cerrojo,
        Ok(Toma::DeOtra(_)) => return anotar("no se repone nada: la han vuelto a abrir"),
        Err(e) => return anotar(format_args!("no se repone nada: {e}")),
    };
    if mac::abierta_en_otra_cuenta(&orden.app.join(dentro), orden.cuenta) {
        // Se la cambiaría por debajo a quien la está usando. Al abrirla otra vez se sigue con esta.
        return anotar("no se repone nada: otra cuenta tiene abierta la app");
    }
    // Mientras se vigilaba, otro programa puede haber puesto ahí otra cosa.
    if let Err(e) = mac::es_de_las_mias(&orden.anterior) {
        return anotar(format_args!("no se repone nada, lo guardado no vale: {e}"));
    }
    let sin_ventana = arranque::sale_sin_ventana(&orden.carpeta);
    match mac::poner(&orden.carpeta, &orden.anterior, &orden.app) {
        Ok(()) => {
            // Que no se vuelva a instalar la misma.
            receipt::record_apply_failure_classified(
                &orden.carpeta,
                &orden.version,
                Some(&orden.huella),
                ApplyFailureKind::ReplacementCrashed,
                "no arrancó bien",
            );
        }
        Err(e) => {
            anotar(format_args!("no se pudo reponer la versión de antes: {e}"));
            // Sin ella la próxima vez no se intenta volver, que dejaría la app sin poder abrirse.
            let _ = copia::borrar(&orden.anterior);
        }
    }
    drop(cerrojo);
    mac::abrir(&orden.app, dentro, orden.reabrir, sin_ventana);
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::registro::Estreno;

    fn orden(via: Via) -> Orden {
        Orden {
            carpeta: PathBuf::new(),
            anterior: PathBuf::new(),
            ejecutable: PathBuf::new(),
            app: PathBuf::new(),
            proceso: 1,
            version: "0.2.0".to_owned(),
            huella: String::new(),
            via,
            reponer: false,
            reabrir: Reabrir::Directo,
            paciencia: Duration::from_secs(90),
            cuenta: 501,
        }
    }

    fn registro(visto: bool, cerrado: bool) -> Registro {
        Registro {
            estreno: Some(Estreno {
                version: "0.2.0".to_owned(),
                intentos: 1,
                visto,
                cerrado,
            }),
            ..Registro::default()
        }
    }

    #[test]
    fn cada_fallo_lo_atiende_uno_y_solo_uno() {
        let (pronto, tarde) = (Duration::from_secs(2), Duration::from_secs(91));
        let cerrar = orden(Via::AlCerrar);
        let reabrir = orden(Via::Reabriendo);
        for (r, o, viva, lleva, fin) in [
            (registro(false, false), &cerrar, true, pronto, None),
            (
                registro(false, false),
                &cerrar,
                false,
                pronto,
                Some(Fin::Caida),
            ),
            (
                registro(true, false),
                &cerrar,
                false,
                pronto,
                Some(Fin::Caida),
            ),
            (
                registro(false, false),
                &cerrar,
                true,
                tarde,
                Some(Fin::Colgada),
            ),
            (registro(true, false), &cerrar, true, pronto, None),
            // Se ha visto en marcha: aunque no conste que va bien, no se la mata. Se sigue mirando.
            (registro(true, false), &cerrar, true, tarde, None),
            (
                registro(true, true),
                &cerrar,
                false,
                pronto,
                Some(Fin::Bien),
            ),
            // Antes de verse, de esto se encarga `rune-update`.
            (
                registro(false, false),
                &reabrir,
                false,
                pronto,
                Some(Fin::Bien),
            ),
            (
                registro(true, false),
                &reabrir,
                false,
                pronto,
                Some(Fin::Caida),
            ),
            (Registro::default(), &cerrar, true, pronto, Some(Fin::Bien)),
        ] {
            let hay = juzgar(&r, o, viva, lleva, Dicho::Nada);
            assert_eq!(hay, fin, "{r:?} {o:?} {viva}");
        }
        // Con el disco lleno solo consta que se abrió: lo demás lo dice ella.
        let lleno = registro(false, false);
        let con = |viva, lleva| juzgar(&lleno, &cerrar, viva, lleva, Dicho::Vista);
        assert_eq!(con(true, pronto), None);
        assert_eq!(con(true, tarde), None);
        assert_eq!(con(false, pronto), Some(Fin::Caida));
    }

    #[test]
    fn quien_vigila_oye_lo_ultimo_que_le_dicen() {
        let (lee, mut escribe) = std::io::pipe().expect("tubería");
        let dicho = escuchar(lee);
        let ahora = || *dicho.lock().expect("dicho");
        let oye = |que| {
            let limite = Instant::now() + Duration::from_secs(5);
            while ahora() != que && Instant::now() < limite {
                std::thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(ahora(), que);
        };
        assert_eq!(ahora(), Dicho::Nada);
        escribe.write_all(b"v").expect("vista");
        oye(Dicho::Vista);
        // Lo que no entienda, porque lo diga una versión posterior, no estorba.
        escribe.write_all(b"?cv").expect("cerrada");
        drop(escribe);
        oye(Dicho::Cerrada);
    }

    /// A la que ya se dio por buena no la quita una orden, la dé quien la dé.
    #[test]
    fn solo_se_vuelve_de_la_que_se_esta_estrenando() {
        let t = crate::pruebas::temporal("se-estrena");
        assert!(!se_estrena(&t, "0.2.0"), "nadie ha dicho que se estrene");
        for (r, si) in [
            (registro(false, false), true),
            (
                Registro {
                    confirmada: Some("0.2.0".to_owned()),
                    ..registro(true, false)
                },
                false,
            ),
            (
                Registro {
                    confirmada: Some("0.1.0".to_owned()),
                    entrega: Some(crate::registro::Entrega {
                        de: "0.1.0".to_owned(),
                        a: "0.2.0".to_owned(),
                        via: Via::AlCerrar,
                        huella: String::new(),
                        quien: 0,
                        desde: 0,
                        retomada: false,
                    }),
                    ..Registro::default()
                },
                true,
            ),
        ] {
            r.guardar(&t).expect("registro");
            assert_eq!(se_estrena(&t, "0.2.0"), si, "{r:?}");
        }
        let _ = std::fs::remove_dir_all(t);
    }
}
