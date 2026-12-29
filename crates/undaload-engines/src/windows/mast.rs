//! Mast, el programa libre que abre aquí los de Windows. Va aparte: se baja de su publicación, se pone como cualquier
//! otra app y se maneja con su orden, `mast`. De él no hay nada dentro de Undaload.
//!
//! Lo que se le dice en cada arranque sale de un archivo por juego: el de la persona no se lee ni se toca, porque su
//! app lo reescribe entero.

use std::ffi::OsString;
use std::fs::File;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use undaload_sistema::ajeno::{Ajeno, variable};
use undaload_sistema::caja::{Caja, Permisos};
use undaload_sistema::caja_windows::{self, CajaDeWindows, Pantalla, Red};

use super::comun::{Componente, net_que_pide};
use super::lugar::Lugar;
use super::que_es::{Instalador, archivos, extension};
use super::versiones::{self, Versiones};
use super::{
    Como, Dictamen, Firmante, Marcha, Motor, Reglas, Senales, Veredicto, limpio, minimo, ventanas,
};
use crate::procesos::Testigo;
use crate::{Result, instalar};

/// Cómo se llama su app, con qué identidad y quién la firma.
pub(super) const APP: (&str, &str) = ("Mast.app", "framework.mast.desk");
pub(super) const EQUIPO: &str = "TQK8H7V7RP";
/// Su orden y lo que lleva, dentro de la app.
const ORDEN: &str = "Contents/Frameworks/mast.framework/Helpers/mast";
const REGLAS: &str = "Contents/Frameworks/mast.framework/Resources/games.conf";
/// Donde macOS le guarda los sombreadores.
const GRAFICA: &str = "framework.mast.host";
/// Lo que se espera a que mire un programa.
const MIRAR: Duration = Duration::from_secs(30);
/// Lo que puede medir lo que dice un juego antes de vaciarlo.
const SALIDA: u64 = 4 << 20;
/// Lo que se lee del final.
const COLA: u64 = 256 << 10;

/// El macOS que pide.
pub const MACOS: u32 = 27;
/// De dónde se baja.
pub const REPO: &str = "metalsharp/mast";
/// Lo que ocupa bajarlo, más o menos, para decirlo antes de preguntar a nadie.
pub const BYTES: u64 = 146_298_851;

/// ¿Es este el archivo de su publicación que va en este Mac?
#[must_use]
pub fn es_su_archivo(nombre: &str) -> bool {
    nombre.starts_with("Mast-") && nombre.ends_with("-arm64.dmg")
}

unsafe extern "C" {
    /// De `notify.h`.
    fn notify_post(nombre: *const libc::c_char) -> u32;
}

/// Con qué se mira un programa: sin red, sin escribir, sin lanzar nada y viendo solo el motor y lo que el programa tiene al
/// lado, que es donde busca sus bibliotecas.
fn para_mirar(orden: &Path, motor: &Path, programa: &Path) -> std::io::Result<Command> {
    let casa = std::env::var_os("HOME").map(PathBuf::from);
    // Suelto en Descargas o en un disco, lo de al lado es de la persona.
    let suelto = |c: &Path| {
        c.parent()
            .is_none_or(|p| p == Path::new("/Volumes") || Some(p) == casa.as_deref())
            || Some(c) == casa.as_deref()
    };
    let suya = programa.parent().filter(|c| !suelto(c));
    Caja {
        programa: orden,
        lee: None,
        escribe: None,
        puerto: None,
    }
    .orden_con(&Permisos {
        lee: &[motor, suya.unwrap_or(programa)],
        ..Permisos::default()
    })
}

/// Mast y dónde deja lo que comparten todos los juegos.
#[derive(Clone, Debug)]
pub struct Mast {
    todos: PathBuf,
    /// La copia de sus procesos.
    procesos: PathBuf,
}

impl Mast {
    /// Con su carpeta, que se crea cuando haga falta.
    #[must_use]
    pub fn en(todos: &Path) -> Self {
        Self {
            todos: todos.to_owned(),
            procesos: todos.join(".procesos"),
        }
    }

    fn mirar(&self, motor: &Path, orden: &str, programa: &Path) -> Result<(i32, String)> {
        // Lee un archivo hostil: con el tiempo contado y encerrado.
        let mut hijo = para_mirar(&motor.join(ORDEN), motor, programa)?
            .arg(orden)
            .arg(programa)
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", &self.procesos)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut tuberia = hijo.stdout.take().ok_or("Mast no contesta")?;
        let lector = std::thread::spawn(move || {
            let mut dicho = Vec::new();
            let _ = tuberia.by_ref().take(16 << 20).read_to_end(&mut dicho);
            dicho
        });
        let limite = Instant::now() + MIRAR;
        let fin = loop {
            if let Some(fin) = hijo.try_wait()? {
                break fin;
            }
            if Instant::now() >= limite {
                let _ = hijo.kill();
                let _ = hijo.wait();
                return Err("Mast tarda demasiado en mirarlo".into());
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let dicho = lector.join().unwrap_or_default();
        Ok((
            fin.code().unwrap_or(-1),
            String::from_utf8_lossy(&dicho).into_owned(),
        ))
    }

    fn lanzar(&self, motor: &Path, lugar: &Lugar, programa: &Path, como: &Como) -> Result<Marcha> {
        lugar.crear()?;
        std::fs::create_dir_all(&self.procesos)?;
        let ajustes = lugar.ajustes().join("choices.conf");
        std::fs::write(&ajustes, opciones(&lugar.contenedores(), como)?)?;
        let temporal = temporal()?;
        let grafica = grafica()?;
        let caja = CajaDeWindows {
            motor,
            procesos: &self.procesos,
            ajustes: &lugar.ajustes(),
            suyo: lugar.raiz(),
            temporal: &temporal,
            grafica: &grafica,
            pantalla: como.pantalla,
            red: como.red,
        };
        let mut argumentos = caja.argumentos()?;
        argumentos.push(motor.join(ORDEN).into());
        argumentos.extend(["run", "--sandbox"].map(OsString::from));
        if como.red == Red::Cerrada {
            argumentos.push("--no-network".into());
        }
        argumentos.push("--".into());
        argumentos.push(programa.into());
        argumentos.extend(como.argumentos.iter().map(OsString::from));
        let mut barra = temporal.clone().into_os_string();
        barra.push("/");
        let mut entorno = vec![
            variable("PATH", "/usr/bin:/bin"),
            variable("HOME", lugar.raiz()),
            variable("TMPDIR", barra),
            variable("MAST_CONTAINERS", lugar.contenedores()),
            variable("MAST_CACHES", lugar.caches()),
            variable("MAST_TRANSLATIONS", lugar.traducciones()),
            variable("MAST_LOGS", lugar.fallos()),
            variable("MAST_CHOICES", &ajustes),
            variable("MAST_HOST_HOME", &self.procesos),
            // Sin apps en ~/Applications ni nada en los ítems de inicio.
            variable("MAST_BUNDLES", lugar.raiz().join("apps")),
            variable("MAST_AGENTS", lugar.raiz().join("agentes")),
            // Cada dos segundos dice cuántos fotogramas ha enseñado.
            variable("MAST_FRAMES", "2"),
        ];
        if cfg!(test) {
            // Una prueba no hace ruido en el Mac de nadie.
            entorno.push(variable("MAST_AUDIO", "null"));
        }
        let fotos = lugar.fotos();
        let _ = std::fs::remove_dir_all(&fotos);
        if como.fotos {
            std::fs::create_dir_all(&fotos)?;
            entorno.push(variable("MAST_PICTURES", fotos.join("f")));
        }
        let informes = archivos(&lugar.fallos(), 0);
        let salida = lugar.salida();
        let _ = std::fs::remove_file(&salida);
        // A continuación siempre: así se puede vaciar mientras escribe.
        let archivo = File::options()
            .append(true)
            .create_new(true)
            .open(&salida)?;
        let proceso = Ajeno::nuevo(
            Path::new(caja_windows::PROGRAMA),
            &argumentos,
            &entorno,
            &archivo,
        )
        .inspect_err(|_| {
            let _ = std::fs::remove_dir_all(&temporal);
        })?;
        lugar.apuntar_abierto(proceso.grupo());
        let _ = std::fs::write(temporal.join(DE_QUIEN), proceso.grupo().to_string());
        let testigo = u32::try_from(proceso.grupo())
            .ok()
            .and_then(|g| Testigo::de(g, true).ok());
        Ok(Marcha {
            testigo,
            proceso: Some(proceso),
            salida,
            temporal,
            informes,
            desde: Instant::now(),
            visto: Senales::default(),
            libre: false,
        })
    }
}

impl Motor for Mast {
    fn nombre(&self) -> &'static str {
        "Mast"
    }

    fn detectar(&self, carpetas: &[PathBuf]) -> Result<Option<PathBuf>> {
        let asa = tokio::runtime::Handle::current();
        let (mut mejor, mut de_otro): (Option<(PathBuf, String)>, _) = (None, None);
        let suya = Versiones::en(&self.todos).actual();
        let puestas = carpetas.iter().map(|c| c.join(APP.0));
        for app in suya.into_iter().chain(puestas) {
            if asa.block_on(instalar::identificador_de(&app)).as_deref() != Some(APP.1) {
                continue;
            }
            if !matches!(asa.block_on(instalar::equipo_de(&app)), Ok(Some(e)) if e == EQUIPO) {
                de_otro = de_otro.or_else(|| Some(app.parent()?.display().to_string()));
                continue;
            }
            // La persona puede haber puesto al día la suya antes que nosotros: vale la más nueva.
            let version = versiones::numero_de(&app).unwrap_or_default();
            if mejor
                .as_ref()
                .is_none_or(|(_, v)| versiones::es_mas_nueva(&version, v))
            {
                mejor = Some((app, version));
            }
        }
        match (mejor, de_otro) {
            (Some((app, _)), _) => Ok(Some(app)),
            (None, None) => Ok(None),
            (None, Some(donde)) => Err(format!(
                "El Mast que tienes en {donde} no lleva la firma de su autor. Llévalo a otra carpeta y vuelve a \
                 pulsar Jugar: se instalará el oficial"
            )
            .into()),
        }
    }

    fn comprobar(&self, motor: &Path, programa: &Path) -> Result<Dictamen> {
        // Los paquetes de Windows Installer no los sabe mirar, aunque sí instalarlos.
        if extension(programa) == "msi" {
            return Ok(Dictamen {
                firmante: Firmante::NoSeSabe,
                veredicto: Veredicto::Puede,
                pide: Vec::new(),
            });
        }
        let (bien, dicho) = self.mirar(motor, "inspect", programa)?;
        if bien != 0 {
            return Err("No es un programa de Windows, o está estropeado".into());
        }
        let firmante = firmante(&dicho);
        let (codigo, dicho) = self.mirar(motor, "check", programa)?;
        let mut dictamen = dictamen(codigo, &dicho)?;
        dictamen.firmante = firmante;
        if let Some(net) = net_que_pide(programa) {
            dictamen.pide.push(net);
        }
        Ok(dictamen)
    }

    fn version(&self, motor: &Path) -> Option<String> {
        versiones::numero_de(motor)
    }

    fn probar(&self, motor: &Path) -> Result<()> {
        // Una para cada vez: puede haber dos juegos preparándose.
        static VEZ: AtomicU32 = AtomicU32::new(0);
        let vez = VEZ.fetch_add(1, Ordering::Relaxed);
        let pruebas = self.todos.join(".prueba");
        let lugar = Lugar::de(&pruebas, &format!("{}-{vez}", std::process::id()));
        let _ = std::fs::remove_dir_all(lugar.raiz());
        let fin = (|| {
            lugar.crear()?;
            let programa = lugar.suelto().join("prueba.exe");
            std::fs::create_dir_all(lugar.suelto())?;
            std::fs::write(&programa, minimo::programa())?;
            let como = Como {
                pantalla: Pantalla::Cerrada,
                reglas: Reglas::Apagadas,
                ..Como::default()
            };
            let mut marcha = self.lanzar(motor, &lugar, &programa, &como)?;
            let salio = loop {
                let s = self.verificar(&lugar, &mut marcha);
                if s.salida.is_some() || marcha.desde.elapsed() >= MIRAR {
                    break s.salida;
                }
                std::thread::sleep(Duration::from_millis(20));
            };
            marcha.parar();
            if salio == Some(i32::from(minimo::SALE)) {
                Ok(())
            } else {
                undaload_sistema::diario::anotar(
                    "juegos",
                    format!("Mast no pasa la prueba: {salio:?}"),
                );
                Err("Mast no responde como debe".into())
            }
        })();
        let _ = std::fs::remove_dir_all(lugar.raiz());
        let _ = std::fs::remove_dir(pruebas);
        fin
    }

    fn fotografiar(&self, lugar: &Lugar, marcha: &mut Marcha) -> Vec<PathBuf> {
        let fotos = lugar.fotos();
        if !fotos.is_dir() || !marcha.proceso.as_mut().is_some_and(Ajeno::vive) {
            return Vec::new();
        }
        // SAFETY: es un nombre acabado en cero, y solo avisa a quien lo espera: los programas que Mast abrió con fotos.
        unsafe { notify_post(c"mast.pictures".as_ptr()) };
        // Escribe varias: se espera a que deje de haber nuevas.
        let limite = Instant::now() + Duration::from_secs(4);
        let mut antes = Vec::new();
        while Instant::now() < limite {
            std::thread::sleep(Duration::from_millis(400));
            let ahora: Vec<(PathBuf, u64)> = archivos(&fotos, 0)
                .into_iter()
                .map(|r| (r.clone(), r.metadata().map_or(0, |m| m.len())))
                .collect();
            if !ahora.is_empty() && ahora == antes {
                break;
            }
            antes = ahora;
        }
        // Con otro nombre: la tanda siguiente escribe en el mismo sitio.
        let tanda = marcha.desde.elapsed().as_millis();
        antes
            .into_iter()
            .filter_map(|(r, _)| {
                let nombre = r.file_name()?.to_string_lossy().into_owned();
                let aparte = lugar.raiz().join(format!("foto-{tanda}-{nombre}"));
                std::fs::rename(&r, &aparte).ok().map(|()| aparte)
            })
            .collect()
    }

    fn reglas(&self, motor: &Path) -> Vec<Regla> {
        reglas(motor)
    }

    fn instalar(
        &self,
        motor: &Path,
        lugar: &Lugar,
        cual: &Instalador,
        como: &Como,
    ) -> Result<Marcha> {
        self.lanzar(motor, lugar, &cual.ruta, como)
    }

    fn abrir(&self, motor: &Path, lugar: &Lugar, programa: &Path, como: &Como) -> Result<Marcha> {
        self.lanzar(motor, lugar, programa, como)
    }

    fn verificar(&self, lugar: &Lugar, marcha: &mut Marcha) -> Senales {
        let (dicho, larga) = cola(&marcha.salida);
        leer_salida(&dicho, &mut marcha.visto);
        if larga {
            // Lo que ya se ha visto está apuntado.
            let _ = File::options()
                .write(true)
                .open(&marcha.salida)
                .and_then(|a| a.set_len(0));
        }
        let s = &mut marcha.visto;
        let grupo = marcha.proceso.as_ref().map(Ajeno::grupo);
        s.vivo = marcha.proceso.as_mut().is_some_and(Ajeno::vive);
        s.salida = marcha.proceso.as_mut().and_then(Ajeno::salio);
        s.ventana = grupo.filter(|_| s.vivo).and_then(ventanas::de);
        s.con_ventana = match (s.ventana, s.con_ventana) {
            (Some(_), None) => Some(Instant::now()),
            (None, _) => None,
            (_, antes) => antes,
        };
        s.caida |= archivos(&lugar.fallos(), 0)
            .iter()
            .any(|i| extension(i) == "crash" && !marcha.informes.contains(i));
        s.clone()
    }

    fn parar(&self, marcha: &mut Marcha) {
        marcha.parar();
    }
}

/// Una carpeta temporal de nombre corto: los enchufes de Mast no admiten más de 104 letras.
fn temporal() -> Result<PathBuf> {
    use std::os::unix::fs::DirBuilderExt as _;
    let token = crate::emision::token_aleatorio()?;
    let ruta = PathBuf::from(format!(
        "/private/tmp/undaload-w-{}",
        &token[..token.len().min(12)]
    ));
    // Si ya hay algo con ese nombre es de otro, y falla.
    std::fs::DirBuilder::new().mode(0o700).create(&ruta)?;
    Ok(ruta)
}

/// Donde dice cada una de qué grupo de procesos es.
const DE_QUIEN: &str = ".grupo";

/// Quita las que quedaron de otras veces y ya no usa nadie.
pub fn barrer_temporales() {
    barrer(Path::new("/private/tmp"), Duration::from_secs(2 * 86_400));
}

/// macOS borra a medianoche lo que lleva tres días en `/private/tmp` sin tocarse, también lo de un juego abierto: sus enchufes.
/// Se llama cada día, y vuelve a poner la hora a lo de los que siguen en marcha.
pub fn mantener_temporales() {
    mantener(Path::new("/private/tmp"));
}

fn mantener(carpeta: &Path) {
    for e in de_mast(carpeta).filter(|e| en_uso(&e.path())) {
        poner_la_hora(&e.path(), 0);
    }
}

/// La de ahora, a eso y a lo de dentro. A un enchufe no se le puede abrir como a un archivo: se hace por su ruta, sin seguir
/// enlaces.
fn poner_la_hora(ruta: &Path, hondo: usize) {
    use std::os::unix::ffi::OsStrExt as _;
    const HASTA: usize = 8;
    if let Ok(suya) = std::ffi::CString::new(ruta.as_os_str().as_bytes()) {
        // SAFETY: la ruta acaba en cero y vive durante la llamada; sin horas, pone la de ahora.
        unsafe {
            libc::utimensat(
                libc::AT_FDCWD,
                suya.as_ptr(),
                std::ptr::null(),
                libc::AT_SYMLINK_NOFOLLOW,
            )
        };
    }
    let es_carpeta = ruta.symlink_metadata().is_ok_and(|m| m.is_dir());
    if es_carpeta && hondo < HASTA {
        for e in std::fs::read_dir(ruta).into_iter().flatten().flatten() {
            poner_la_hora(&e.path(), hondo + 1);
        }
    }
}

/// Las carpetas de paso de Mast que son de esta persona.
fn de_mast(carpeta: &Path) -> impl Iterator<Item = std::fs::DirEntry> {
    use std::os::unix::fs::MetadataExt as _;
    // SAFETY: solo pregunta quién soy.
    let yo = unsafe { libc::getuid() };
    let todas = std::fs::read_dir(carpeta).into_iter().flatten().flatten();
    todas.filter(move |e| {
        e.file_name().to_string_lossy().starts_with("undaload-w-")
            && e.metadata().is_ok_and(|m| m.is_dir() && m.uid() == yo)
    })
}

/// ¿Sigue abierto el juego de esa carpeta? Hay quien lo deja días. Ante la duda, sí.
fn en_uso(carpeta: &Path) -> bool {
    let Ok(dicho) = std::fs::read_to_string(carpeta.join(DE_QUIEN)) else {
        return false;
    };
    let Some(grupo) = dicho.trim().parse::<i32>().ok().filter(|g| *g > 1) else {
        return true;
    };
    // SAFETY: con cero no manda ninguna señal: solo dice si hay alguien.
    let hay = unsafe { libc::killpg(grupo, 0) } == 0;
    hay || std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
}

fn barrer(carpeta: &Path, edad: Duration) {
    for e in de_mast(carpeta) {
        let desde = e.metadata().and_then(|m| m.modified());
        let vieja = desde.is_ok_and(|t| t.elapsed().is_ok_and(|hace| hace > edad));
        if vieja && !en_uso(&e.path()) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

fn grafica() -> Result<PathBuf> {
    let mut donde = vec![0_u8; 1_024];
    // SAFETY: escribe como mucho lo que mide, y dice cuánto.
    let mide = unsafe {
        libc::confstr(
            libc::_CS_DARWIN_USER_CACHE_DIR,
            donde.as_mut_ptr().cast(),
            donde.len(),
        )
    };
    if mide < 2 || mide > donde.len() {
        return Err("macOS no dice dónde guardar los sombreadores".into());
    }
    donde.truncate(mide - 1);
    let suya = PathBuf::from(String::from_utf8(donde)?).join(GRAFICA);
    std::fs::create_dir_all(&suya)?;
    Ok(suya)
}

/// Lo que ocupan los sombreadores, que comparten todos los juegos.
#[must_use]
pub fn ocupa_la_grafica() -> u64 {
    grafica().map_or(0, |g| {
        archivos(&g, 8)
            .iter()
            .filter_map(|r| r.symlink_metadata().ok())
            .map(|m| m.len())
            .sum()
    })
}

/// Vacía los sombreadores. No se pierde nada de los juegos: el próximo arranque de cada uno tarda más.
///
/// # Errors
/// Si alguno no se deja borrar.
pub fn vaciar_la_grafica() -> Result<()> {
    vaciar(&grafica()?)
}

/// Quita lo que hay dentro y deja la carpeta.
fn vaciar(carpeta: &Path) -> Result<()> {
    for e in std::fs::read_dir(carpeta)? {
        let e = e?;
        if e.file_type()?.is_dir() {
            std::fs::remove_dir_all(e.path())?;
        } else {
            std::fs::remove_file(e.path())?;
        }
    }
    Ok(())
}

/// El archivo con lo de este arranque. Vale para todo lo que haya en su disco.
fn opciones(contenedores: &Path, como: &Como) -> Result<String> {
    let suya = contenedores.to_str().filter(|r| !r.contains('\n'));
    let suya = suya.ok_or("La carpeta de los juegos tiene un nombre que Mast no entiende")?;
    let mut dicho = format!("choices 1\napps off\ngame {suya}\n");
    if como.reglas == Reglas::Apagadas {
        dicho.push_str("rules off\n");
    }
    if let Some(g) = como.grafico {
        dicho.push_str(&format!("bridges {}\n", g.clave()));
    }
    dicho.push_str(&super::arreglos::lineas(&como.ajustes));
    Ok(dicho)
}

fn firmante(dicho: &str) -> Firmante {
    let suyo = dicho.lines().find_map(|l| l.strip_prefix("signer"));
    match suyo.map(limpio).as_deref() {
        None | Some("") => Firmante::NoSeSabe,
        Some("none") => Firmante::Nadie,
        Some("the signature isn't good") => Firmante::Mala,
        Some(quien) => Firmante::De(quien.to_owned()),
    }
}

fn dictamen(codigo: i32, dicho: &str) -> Result<Dictamen> {
    if !(0..=2).contains(&codigo) {
        return Err("No es un programa de Windows, o está estropeado".into());
    }
    let mut faltan: Vec<String> = Vec::new();
    let mut pide: Vec<Componente> = Vec::new();
    for l in dicho.lines().filter_map(|l| l.strip_prefix("absent ")) {
        let Some(dll) = l.split_whitespace().next() else {
            continue;
        };
        if let Some(c) = Componente::de_biblioteca(dll) {
            if !pide.contains(&c) {
                pide.push(c);
            }
        } else if l.contains("(loaded late)") {
            // Lo que se carga más tarde puede no llegar a usarse.
        } else if !faltan.contains(&limpio(dll)) {
            faltan.push(limpio(dll));
        }
    }
    let veredicto = if codigo == 2 && !faltan.is_empty() {
        Veredicto::Falta(faltan)
    } else {
        Veredicto::Puede
    };
    Ok(Dictamen {
        firmante: Firmante::NoSeSabe,
        veredicto,
        pide,
    })
}

/// El final de lo que ha dicho, y si ya es mucho.
fn cola(ruta: &Path) -> (String, bool) {
    let Ok(mut archivo) = File::open(ruta) else {
        return (String::new(), false);
    };
    let mide = archivo.metadata().map_or(0, |m| m.len());
    let mut dicho = Vec::new();
    let _ = archivo
        .seek(SeekFrom::Start(mide.saturating_sub(COLA)))
        .and_then(|_| archivo.take(COLA).read_to_end(&mut dicho));
    (String::from_utf8_lossy(&dicho).into_owned(), mide > SALIDA)
}

/// Lo que se saca de lo que dice Mast. El juego escribe en el mismo sitio y puede imitarlo: con eso solo se engaña a sí
/// mismo.
fn leer_salida(dicho: &str, s: &mut Senales) {
    for l in dicho.lines() {
        // Los de .NET lo dicen ellos.
        if l.contains("You must install or update .NET") {
            s.pide = s.pide.or(Some(Componente::Net(8)));
        }
        if let Some(v) = l
            .split_once("Framework: 'Microsoft.WindowsDesktop.App', version '")
            .or_else(|| l.split_once("Framework: 'Microsoft.NETCore.App', version '"))
            .and_then(|(_, v)| v.split('.').next()?.parse().ok())
        {
            s.pide = Some(Componente::Net(v));
        }
        let Some(suyo) = l.strip_prefix("mast: ") else {
            continue;
        };
        if let Some((antes, _)) = suyo.split_once(" frames a second shown")
            && let Some(cuantos) = antes.rsplit(' ').next().and_then(|n| n.parse::<f32>().ok())
        {
            // Un juego por turnos solo pinta cuando cambia algo: con haber pedido un fotograma vale.
            let pedidos = suyo
                .split_once(" asked for")
                .and_then(|(antes, _)| antes.rsplit(' ').next()?.parse::<f32>().ok());
            s.fotogramas = Some(cuantos);
            s.pinta |= cuantos > 0.0 || pedidos.is_some_and(|p| p > 0.0);
        }
        if suyo.starts_with("the program stopped with exception")
            || suyo.starts_with("native code used memory")
        {
            s.caida = true;
        }
        if let Some((quien, _)) = suyo.split_once(", which is neither part of Mast")
            && let Some((_, dll)) = quien.rsplit_once(" needs ")
            && s.falta.is_none()
        {
            s.falta = Some(limpio(dll));
            s.pide = s.pide.or(Componente::de_biblioteca(dll));
        }
        if let Some((quien, _)) = suyo.split_once(", which isn't there")
            && let Some((_, funcion)) = quien.rsplit_once(" of ")
            && s.falta.is_none()
        {
            s.falta = Some(limpio(funcion));
        }
    }
}

/// Lo que dice Mast de un juego suelto. Solo lo que decide si puede ser: lo demás lo aplica él.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Regla {
    pub nombre: String,
    /// Los programas por los que se le conoce, en minúsculas.
    pub programas: Vec<String>,
    /// Solo va a solas y sin conexión.
    pub sin_conexion: bool,
    /// Su protección no carga aquí.
    pub proteccion: bool,
    /// El programa que es el juego, desde su carpeta, cuando lo suyo es empezar por el de su protección.
    pub juego: Option<String>,
    /// Lo que hay que decirle.
    pub argumentos: Vec<String>,
}

impl Regla {
    /// ¿Es de este juego? Por su nombre entero o por uno de sus programas.
    #[must_use]
    pub fn es_de(&self, nombres: &[String], titulo: &str) -> bool {
        let llano = super::probados::llano;
        !titulo.is_empty() && llano(titulo) == llano(&self.nombre)
            || self.programas.iter().any(|p| nombres.contains(p))
    }
}

/// Las reglas del Mast que está puesto.
fn reglas(motor: &Path) -> Vec<Regla> {
    let ruta = motor.join(REGLAS);
    if ruta.metadata().is_ok_and(|m| m.len() < 4 << 20) {
        std::fs::read_to_string(ruta).map_or_else(|_| Vec::new(), |t| leer_reglas(&t))
    } else {
        Vec::new()
    }
}

fn leer_reglas(texto: &str) -> Vec<Regla> {
    /// Con estos nombres vienen muchos juegos: no dicen cuál es.
    const DE_MUCHOS: [&str; 3] = ["launcher.exe", "game.exe", "start_protected_game.exe"];
    let mut lista: Vec<Regla> = Vec::new();
    for l in texto.lines() {
        let (que, valor) = l.trim().split_once(' ').unwrap_or((l.trim(), ""));
        if que == "game" {
            lista.push(Regla {
                nombre: valor.to_owned(),
                ..Regla::default()
            });
            continue;
        }
        let Some(r) = lista.last_mut() else { continue };
        match que {
            "program" => r.programas.push(valor.to_lowercase()),
            // «instead LANZADOR.exe Carpeta/juego.exe»: el segundo es el juego.
            "instead" => {
                r.juego = valor.split_once(".exe ").map(|(_, b)| b.to_owned());
                let suyos = valor
                    .split_once(".exe ")
                    .map(|(a, b)| [format!("{a}.exe"), b.to_owned()]);
                for p in suyos.into_iter().flatten() {
                    let solo = p.rsplit('/').next().unwrap_or(&p).to_lowercase();
                    if !DE_MUCHOS.contains(&solo.as_str()) && !r.programas.contains(&solo) {
                        r.programas.push(solo);
                    }
                }
            }
            "arguments" => r.argumentos = valor.split_whitespace().map(str::to_owned).collect(),
            "offline" => r.sin_conexion = valor == "yes",
            "anticheat" => r.proteccion = valor == "yes",
            _ => {}
        }
    }
    lista
}

#[cfg(test)]
mod tests;
