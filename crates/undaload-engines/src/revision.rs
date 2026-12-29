//! La revisión que hace macOS a cada archivo de código la primera vez que se carga.
//!
//! De cada biblioteca que un programa carga ya en marcha, macOS pregunta por red a Apple si la conoce y
//! le pasa XProtect: alrededor de 0,17 s por archivo. La libmpv de la app son 112, que `dlopen` carga de
//! una en una: más de 20 s la primera vez que se ve un vídeo. Aquí se pide **esa misma revisión** para
//! todos a la vez, igual que la pide el cargador del sistema: se registra su firma y se proyecta su
//! código, sin ejecutarlo. No se salta ninguna; solo dejan de hacer cola. Lo revisado queda apuntado
//! por macOS, y repetirlo no cuesta nada.
//!
//! Lo pide otro programa ([`crate::quien_reproduce`]): a la app, macOS no la deja ni proyectar código que no
//! firme ella. Sin él se pide aquí mismo, que es lo que hacen las pruebas; en la app firmada, macOS dirá que
//! no y lo revisará al cargarlo.

use std::fs::File;
use std::io::{self, BufRead as _, Read as _, Write as _};
use std::os::fd::AsRawFd as _;
use std::os::unix::fs::FileExt as _;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// Con esto arranca el programa que la pide. Detrás va la carpeta.
pub const ARGUMENTO: &str = "--revisar";
/// Revisiones a la vez. Casi todo el tiempo es esperar a la red; con más no se gana nada.
const A_LA_VEZ: usize = 16;
/// Por debajo de esto no merece la pena contar que se está esperando.
const SE_NOTA: Duration = Duration::from_millis(400);
/// Cada cuánto se cuenta cuánto lleva.
const CADENCIA: Duration = Duration::from_millis(100);
/// Lo que se espera sin que acabe ni un archivo más. Uno cuesta décimas; con la red mala, segundos.
const SIN_AVANZAR: Duration = Duration::from_secs(45);

const MAGIA_64: u32 = 0xfeed_facf;
/// Varias arquitecturas en un archivo, con las posiciones en 32 o en 64 bits.
const MAGIA_VARIAS: u32 = 0xcafe_babe;
const MAGIA_VARIAS_64: u32 = 0xcafe_babf;
const ARQUITECTURA: u32 = if cfg!(target_arch = "aarch64") {
    0x0100_000c
} else {
    0x0100_0007
};
const FIRMA: u32 = 0x1d;
const SEGMENTO_64: u32 = 0x19;
/// Las cabeceras de un Mach-O caben de sobra; más es un archivo roto.
const CABECERAS_MAXIMAS: usize = 1024 * 1024;

/// macOS lleva un buen rato sin acabar de revisar nada más. Lo que esté haciendo no se puede cortar, pero
/// quien espera no tiene por qué quedarse con él.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SinRespuesta;

impl std::fmt::Display for SinRespuesta {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("macOS no termina de revisarlo. Prueba dentro de un rato o reinicia el Mac")
    }
}

impl std::error::Error for SinRespuesta {}

/// Cómo se le pide a macOS que revise un archivo, y cuánto se le espera. En las pruebas, uno que no contesta.
#[derive(Clone, Copy, Debug)]
struct ComoRevisa {
    pedir: fn(&Path) -> io::Result<()>,
    sin_avanzar: Duration,
}

impl Default for ComoRevisa {
    fn default() -> Self {
        Self {
            pedir,
            sin_avanzar: SIN_AVANZAR,
        }
    }
}

/// La revisión de una carpeta. Es una sola: quien llega con otra en marcha espera a esa.
#[derive(Debug, Default)]
pub(crate) struct Revision {
    como: ComoRevisa,
    turno: Arc<tokio::sync::Mutex<()>>,
    hechos: AtomicUsize,
    total: AtomicUsize,
    /// Cuándo empezó, en milisegundos desde [`Self::origen`]; 0 si no hay ninguna en marcha.
    empezo: AtomicU64,
    /// Cuándo acabó el último archivo, en el mismo reloj.
    ultimo: AtomicU64,
}

impl Revision {
    /// Espera a que macOS haya revisado todo el código de `carpeta`. `avance` recibe cuánto lleva, de 0
    /// a 1, solo si tarda lo bastante como para notarse.
    ///
    /// # Errors
    /// Si lleva demasiado sin acabar ninguno. La revisión sigue por su lado: si se desatasca, la próxima vez
    /// ya está hecha.
    pub(crate) async fn esperar(
        self: &Arc<Self>,
        carpeta: &Path,
        avance: &(dyn Fn(f32) + Send + Sync),
    ) -> Result<(), SinRespuesta> {
        let llega = ahora();
        let revisar = async {
            let turno = Arc::clone(&self.turno).lock_owned().await;
            let (esta, carpeta) = (Arc::clone(self), carpeta.to_owned());
            // Si alguno no se puede, macOS lo revisará al cargarlo y dirá entonces lo que pase.
            let _ = tokio::task::spawn_blocking(move || {
                // Va con el trabajo: aunque quien espera se canse, no empieza otra encima.
                let _turno = turno;
                esta.revisar_en(&carpeta);
            })
            .await;
        };
        tokio::pin!(revisar);
        loop {
            tokio::select! {
                () = &mut revisar => return Ok(()),
                () = tokio::time::sleep(CADENCIA) => {
                    if self.parada_desde(llega) >= self.como.sin_avanzar {
                        undaload_sistema::diario::anotar(
                            "revisión",
                            format_args!(
                                "macOS no contesta: {} de {} archivos",
                                self.hechos.load(Ordering::Relaxed),
                                self.total.load(Ordering::Relaxed)
                            ),
                        );
                        return Err(SinRespuesta);
                    }
                    if let Some(cuanto) = self.avance() {
                        avance(cuanto);
                    }
                }
            }
        }
    }

    /// Lo que lleva sin acabar ninguno. Si aún no ha empezado, lo que lleva esperando quien llegó en `llega`.
    fn parada_desde(&self, llega: u64) -> Duration {
        let desde = if self.empezo.load(Ordering::Acquire) > 0 {
            self.ultimo.load(Ordering::Relaxed)
        } else {
            llega
        };
        Duration::from_millis(ahora().saturating_sub(desde))
    }

    fn avance(&self) -> Option<f32> {
        let empezo = self.empezo.load(Ordering::Acquire);
        let total = self.total.load(Ordering::Relaxed);
        (empezo > 0 && total > 0 && ahora().saturating_sub(empezo) >= SE_NOTA.as_millis() as u64)
            .then(|| self.hechos.load(Ordering::Relaxed) as f32 / total as f32)
    }

    fn revisar_en(&self, carpeta: &Path) {
        let archivos = codigo_en(carpeta);
        self.empezar(archivos.len());
        let aparte = crate::quien_reproduce::programa()
            .map(|programa| pedir_a(&programa, carpeta, &|| self.uno_mas()));
        match aparte {
            Some(Ok(fin)) if fin.success() => {}
            // Lo que falte lo revisará macOS al cargarlo.
            Some(Ok(fin)) => undaload_sistema::diario::anotar(
                "revisión",
                format_args!("el programa aparte ha acabado mal: {fin}"),
            ),
            Some(Err(e)) => undaload_sistema::diario::anotar("revisión", e),
            None => todos(&archivos, self.como.pedir, &|| self.uno_mas()),
        }
        self.empezo.store(0, Ordering::Release);
    }

    fn empezar(&self, total: usize) {
        self.hechos.store(0, Ordering::Relaxed);
        self.total.store(total, Ordering::Relaxed);
        self.ultimo.store(ahora(), Ordering::Relaxed);
        self.empezo.store(ahora(), Ordering::Release);
    }

    fn uno_mas(&self) {
        self.hechos.fetch_add(1, Ordering::Relaxed);
        self.ultimo.store(ahora(), Ordering::Relaxed);
    }
}

/// Pide la revisión de todos, unos cuantos a la vez, y avisa con cada uno que acaba.
fn todos(archivos: &[PathBuf], pedir: fn(&Path) -> io::Result<()>, uno_mas: &(dyn Fn() + Sync)) {
    let siguiente = AtomicUsize::new(0);
    std::thread::scope(|hilos| {
        for _ in 0..A_LA_VEZ.min(archivos.len()) {
            hilos.spawn(|| {
                while let Some(ruta) = archivos.get(siguiente.fetch_add(1, Ordering::Relaxed)) {
                    // Lo que no se pueda lo revisará macOS al cargarlo, y dirá entonces lo que pase.
                    let _ = pedir(ruta);
                    uno_mas();
                }
            });
        }
    });
}

/// Lo mismo, desde el programa que carga la libmpv y encerrado: solo lee esa carpeta. Escribe un renglón con cada archivo.
fn pedir_a(programa: &Path, carpeta: &Path, uno_mas: &dyn Fn()) -> io::Result<ExitStatus> {
    let caja = undaload_sistema::caja::Caja {
        programa,
        lee: Some(carpeta),
        escribe: None,
        puerto: None,
    };
    let mut suyo = caja
        .orden()?
        .arg(ARGUMENTO)
        .arg(carpeta)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    if let Some(dice) = suyo.stdout.take() {
        for _ in io::BufReader::new(dice).lines().map_while(Result::ok) {
            uno_mas();
        }
    }
    suyo.wait()
}

/// Lo que hace ese programa: revisa lo que hay en `carpeta` y lo va contando. Si la app se cierra, no hay a quién y acaba.
pub fn atender(carpeta: &Path) {
    todos(&codigo_en(carpeta), pedir, &|| {
        let mut salida = io::stdout().lock();
        if writeln!(salida, "1").and_then(|()| salida.flush()).is_err() {
            std::process::exit(1);
        }
    });
}

/// Milisegundos de un reloj que no retrocede; nunca 0.
fn ahora() -> u64 {
    static ORIGEN: OnceLock<Instant> = OnceLock::new();
    ORIGEN.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

/// Los archivos de código que hay en una carpeta. No sigue enlaces: lo enlazado ya está en su sitio.
fn codigo_en(carpeta: &Path) -> Vec<PathBuf> {
    let mut codigo = Vec::new();
    let mut pendientes = vec![carpeta.to_owned()];
    while let Some(carpeta) = pendientes.pop() {
        for entrada in std::fs::read_dir(carpeta).into_iter().flatten().flatten() {
            let ruta = entrada.path();
            match entrada.file_type() {
                Ok(t) if t.is_dir() => pendientes.push(ruta),
                Ok(t) if t.is_file() && es_codigo(&ruta) => codigo.push(ruta),
                _ => {}
            }
        }
    }
    codigo
}

fn es_codigo(ruta: &Path) -> bool {
    let mut magia = [0; 4];
    File::open(ruta)
        .and_then(|mut f| f.read_exact(&mut magia))
        .is_ok()
        && (u32::from_le_bytes(magia) == MAGIA_64
            || matches!(u32::from_be_bytes(magia), MAGIA_VARIAS | MAGIA_VARIAS_64))
}

/// Un trozo de un archivo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Trozo {
    desde: u64,
    ocupa: u64,
}

/// Dónde están, dentro del archivo, el programa de esta arquitectura, su firma y su código.
#[derive(Debug, PartialEq, Eq)]
struct Partes {
    programa: u64,
    /// Cuenta desde donde empieza el programa.
    firma: Trozo,
    codigo: Trozo,
}

fn partes(archivo: &File) -> io::Result<Partes> {
    let roto = || io::Error::from(io::ErrorKind::InvalidData);
    let leer = |desde: u64, cuanto: usize| {
        let mut datos = vec![0; cuanto];
        archivo.read_exact_at(&mut datos, desde).map(|()| datos)
    };
    let u32_en = |datos: &[u8], en: usize, grande: bool| -> io::Result<u32> {
        let cuatro = datos.get(en..en + 4).and_then(|d| d.try_into().ok());
        let cuatro = cuatro.ok_or_else(roto)?;
        Ok(if grande {
            u32::from_be_bytes(cuatro)
        } else {
            u32::from_le_bytes(cuatro)
        })
    };
    let u64_en = |datos: &[u8], en: usize| -> io::Result<u64> {
        let ocho = datos.get(en..en + 8).and_then(|d| d.try_into().ok());
        ocho.map(u64::from_le_bytes).ok_or_else(roto)
    };

    let principio = leer(0, 8)?;
    let magia = u32_en(&principio, 0, true)?;
    let programa = if matches!(magia, MAGIA_VARIAS | MAGIA_VARIAS_64) {
        let largo = if magia == MAGIA_VARIAS { 20 } else { 32 };
        let cuantas = u32_en(&principio, 4, true)?.min(16) as usize;
        let tabla = leer(8, cuantas * largo)?;
        let suya = tabla
            .chunks_exact(largo)
            .find(|a| u32_en(a, 0, true).is_ok_and(|cual| cual == ARQUITECTURA))
            .ok_or_else(roto)?;
        if magia == MAGIA_VARIAS {
            u64::from(u32_en(suya, 8, true)?)
        } else {
            u64::from(u32_en(suya, 8, true)?) << 32 | u64::from(u32_en(suya, 12, true)?)
        }
    } else {
        0
    };
    let cabecera = leer(programa, 32)?;
    let ocupan = u32_en(&cabecera, 20, false)? as usize;
    if u32_en(&cabecera, 0, false)? != MAGIA_64 || ocupan > CABECERAS_MAXIMAS {
        return Err(roto());
    }
    let ordenes = leer(programa + 32, ocupan)?;
    let (mut firma, mut codigo, mut en) = (None, None, 0);
    for _ in 0..u32_en(&cabecera, 16, false)? {
        let largo = u32_en(&ordenes, en + 4, false)? as usize;
        let orden = ordenes.get(en..en + largo).filter(|o| o.len() >= 8);
        let orden = orden.ok_or_else(roto)?;
        match u32_en(orden, 0, false)? {
            FIRMA => {
                firma = Some(Trozo {
                    desde: u32_en(orden, 8, false)?.into(),
                    ocupa: u32_en(orden, 12, false)?.into(),
                });
            }
            SEGMENTO_64 if orden.get(8..15) == Some(b"__TEXT\0") => {
                codigo = Some(Trozo {
                    desde: u64_en(orden, 40)?,
                    ocupa: u64_en(orden, 48)?,
                });
            }
            _ => {}
        }
        en += largo;
    }
    match (firma, codigo) {
        (Some(firma), Some(codigo)) if codigo.ocupa > 0 => Ok(Partes {
            programa,
            firma,
            codigo,
        }),
        _ => Err(roto()),
    }
}

/// `fsignatures_t`, de `sys/fcntl.h`.
#[repr(C)]
struct Firmas {
    programa: libc::off_t,
    firma: *mut libc::c_void,
    ocupa: libc::size_t,
    esta: libc::size_t,
    huella: [u8; 20],
    clase: libc::c_int,
}

/// `F_ADDFILESIGS_RETURN`.
const REGISTRAR_FIRMA: libc::c_int = 97;

/// Pide a macOS que revise un archivo, y espera. Hace lo que el cargador del sistema antes de usarlo,
/// salvo usarlo.
fn pedir(ruta: &Path) -> io::Result<()> {
    let archivo = File::open(ruta)?;
    let p = partes(&archivo)?;
    let cabe = |n: u64| usize::try_from(n).map_err(|_| io::Error::from(io::ErrorKind::InvalidData));
    let posicion =
        |n: u64| libc::off_t::try_from(n).map_err(|_| io::Error::from(io::ErrorKind::InvalidData));
    let mut firmas = Firmas {
        programa: posicion(p.programa)?,
        // Con esta orden no es un puntero, sino la posición de la firma en el archivo.
        firma: std::ptr::without_provenance_mut(cabe(p.firma.desde)?),
        ocupa: cabe(p.firma.ocupa)?,
        esta: size_of::<Firmas>(),
        huella: [0; 20],
        clase: 0,
    };
    // SAFETY: el descriptor está abierto y `firmas` tiene la forma que espera esta orden.
    if unsafe { libc::fcntl(archivo.as_raw_fd(), REGISTRAR_FIRMA, &raw mut firmas) } == -1 {
        return Err(io::Error::last_os_error());
    }
    let ocupa = cabe(p.codigo.ocupa)?;
    let desde = posicion(p.programa.saturating_add(p.codigo.desde))?;
    // SAFETY: es una proyección nueva, privada y de solo lectura, donde elija el sistema. Nadie la lee
    // ni la ejecuta: se quita acto seguido con la misma dirección y el mismo tamaño.
    unsafe {
        let donde = libc::mmap(
            std::ptr::null_mut(),
            ocupa,
            libc::PROT_READ | libc::PROT_EXEC,
            libc::MAP_PRIVATE,
            archivo.as_raw_fd(),
            desde,
        );
        if donde == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        libc::munmap(donde, ocupa);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::sync::atomic::AtomicBool;

    fn carpeta(que: &str) -> PathBuf {
        let c =
            std::env::temp_dir().join(format!("undaload-revision-{que}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&c);
        std::fs::create_dir_all(c.join("lib/dentro")).expect("carpeta");
        c
    }

    fn yo() -> PathBuf {
        std::env::current_exe().expect("este programa")
    }

    #[test]
    fn encuentra_el_codigo_y_nada_mas() {
        let c = carpeta("busca");
        for nombre in ["a.dylib", "lib/b", "lib/dentro/c.so"] {
            std::fs::copy("/usr/bin/true", c.join(nombre)).expect("copia");
        }
        std::fs::write(c.join("lib/leeme.dylib"), "no es código").expect("texto");
        std::fs::write(c.join("vacio.so"), "").expect("vacío");
        std::os::unix::fs::symlink(c.join("a.dylib"), c.join("enlace.dylib")).expect("enlace");
        let mut hallado: Vec<_> = codigo_en(&c)
            .iter()
            .map(|r| r.strip_prefix(&c).expect("dentro").display().to_string())
            .collect();
        hallado.sort();
        assert_eq!(hallado, ["a.dylib", "lib/b", "lib/dentro/c.so"]);
        assert!(codigo_en(&c.join("no-existe")).is_empty());
        let _ = std::fs::remove_dir_all(c);
    }

    #[test]
    fn se_revisa_uno_suelto_y_uno_de_varias_arquitecturas() {
        // Los del sistema llevan varias; este programa, una.
        for ruta in [yo(), PathBuf::from("/usr/bin/true")] {
            let p = partes(&File::open(&ruta).expect("abrir")).expect("partes");
            assert!(p.firma.ocupa > 0 && p.codigo.ocupa > 0, "{ruta:?}");
            assert_eq!(p.programa > 0, ruta != yo());
        }
        pedir(&yo()).expect("se revisa");
    }

    #[test]
    fn un_archivo_roto_se_deja_pasar_sin_caerse() {
        let c = carpeta("roto");
        let bueno = std::fs::read("/usr/bin/true").expect("leer");
        let ruta = c.join("roto");
        for corte in [4, 8, 20, 40, 16_384, 16_400, 16_700, bueno.len() / 2] {
            std::fs::write(&ruta, &bueno[..corte.min(bueno.len())]).expect("escribir");
            let _ = pedir(&ruta);
        }
        let mut mentiroso = std::fs::read(yo()).expect("leer")[..65_536].to_vec();
        for en in [16, 20, 36] {
            let antes: [u8; 4] = mentiroso[en..en + 4].try_into().expect("4");
            mentiroso[en..en + 4].copy_from_slice(&u32::MAX.to_le_bytes());
            std::fs::write(&ruta, &mentiroso).expect("escribir");
            assert!(pedir(&ruta).is_err(), "{en}");
            mentiroso[en..en + 4].copy_from_slice(&antes);
        }
        let _ = std::fs::remove_dir_all(c);
    }

    /// Con macOS sin contestar, el primer vídeo se quedaba en «Revisando» para siempre.
    #[tokio::test(flavor = "multi_thread")]
    async fn si_macos_no_contesta_se_deja_de_esperar_y_quien_llega_detras_tampoco_espera() {
        static CALLADO: AtomicBool = AtomicBool::new(true);
        fn no_contesta(_: &Path) -> io::Result<()> {
            while CALLADO.load(Ordering::Acquire) {
                std::thread::sleep(Duration::from_millis(5));
            }
            Ok(())
        }
        /// Al fallar la prueba también: si no, el hilo parado la dejaría colgada en vez de en rojo.
        struct Suelta;
        impl Drop for Suelta {
            fn drop(&mut self) {
                CALLADO.store(false, Ordering::Release);
            }
        }
        let _suelta = Suelta;
        let c = carpeta("callado");
        std::fs::copy("/usr/bin/true", c.join("a.dylib")).expect("copia");
        let revision = Arc::new(Revision {
            como: ComoRevisa {
                pedir: no_contesta,
                sin_avanzar: Duration::from_secs(3),
            },
            ..Revision::default()
        });
        let esperar =
            || tokio::time::timeout(Duration::from_secs(10), revision.esperar(&c, &|_| {}));
        assert_eq!(esperar().await.expect("no espera más"), Err(SinRespuesta));
        let otra = Instant::now();
        assert_eq!(esperar().await.expect("no espera más"), Err(SinRespuesta));
        assert!(
            otra.elapsed() < Duration::from_secs(2),
            "{:?}",
            otra.elapsed()
        );
        // Vuelve a contestar: ya vale.
        CALLADO.store(false, Ordering::Release);
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(esperar().await.expect("acaba"), Ok(()));
        let _ = std::fs::remove_dir_all(c);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn quien_llega_con_una_en_marcha_espera_a_esa_y_ve_cuanto_lleva() {
        let c = carpeta("turno");
        let revision = Arc::new(Revision::default());
        // Una en marcha desde hace un rato, por la mitad.
        let turno = Arc::clone(&revision.turno).lock_owned().await;
        revision.total.store(10, Ordering::Relaxed);
        revision.hechos.store(5, Ordering::Relaxed);
        // El reloj empieza a contar la primera vez que se le pregunta.
        let empezo = ahora();
        tokio::time::sleep(SE_NOTA).await;
        revision.empezo.store(empezo, Ordering::Release);
        revision.ultimo.store(ahora(), Ordering::Release);
        let dicho = Arc::new(Mutex::new(Vec::new()));
        let (otra, apunta, donde) = (Arc::clone(&revision), Arc::clone(&dicho), c.clone());
        let espera = tokio::spawn(async move {
            otra.esperar(&donde, &|a| apunta.lock().expect("lista").push(a))
                .await
        });
        tokio::time::sleep(CADENCIA * 4).await;
        assert!(!espera.is_finished(), "espera a la que hay");
        assert!(dicho.lock().expect("lista").contains(&0.5));
        revision.empezo.store(0, Ordering::Release);
        drop(turno);
        assert_eq!(espera.await.expect("acaba"), Ok(()));
        assert_eq!(revision.avance(), None);
        let _ = std::fs::remove_dir_all(c);
    }

    #[tokio::test]
    async fn lo_que_no_tarda_no_dice_nada() {
        let revision = Arc::new(Revision::default());
        let callada = |a: f32| panic!("no había que contar {a}");
        let vacia = carpeta("vacia");
        assert_eq!(revision.esperar(&vacia, &callada).await, Ok(()));
        let _ = std::fs::remove_dir_all(vacia);
    }

    /// Copia `de` y la firma otra vez con un nombre que este Mac no ha visto, para que sea nueva de
    /// verdad: lo que ya conoce por su huella lo revisa antes.
    fn como_nueva(de: &Path, a: &Path) -> Vec<PathBuf> {
        let _ = std::fs::remove_dir_all(a);
        let copiada = std::process::Command::new("/bin/cp")
            .arg("-R")
            .args([de, a])
            .status();
        assert!(copiada.expect("cp").success());
        let unico = format!("prueba-{}-{}", std::process::id(), ahora());
        let firmar = |ruta: &PathBuf| {
            let hecho = std::process::Command::new("/usr/bin/codesign")
                .args(["--force", "--sign", "-", "--identifier", &unico, "--"])
                .arg(ruta)
                .output();
            hecho.expect("codesign").status.success()
        };
        // Lo que va dentro de un `.framework` no se firma suelto: ese se queda fuera de la medida.
        codigo_en(a).into_iter().filter(firmar).collect()
    }

    /// Con lo que deja instalado `en_vivo_lo_que_tarda_macos_la_primera_vez` en la misma carpeta.
    #[test]
    #[ignore = "en vivo: macOS pregunta a Apple por cada archivo; pide UNDALOAD_PRUEBA_DATOS"]
    fn en_vivo_todas_a_la_vez_frente_a_una_en_una() {
        let datos = std::env::var_os("UNDALOAD_PRUEBA_DATOS").expect("UNDALOAD_PRUEBA_DATOS");
        let datos = PathBuf::from(datos);
        let copia = carpeta("vivo").join("copia");
        for que in [
            "reproductor/incrustado",
            "yt-dlp",
            "deno",
            "ffmpeg",
            "antivirus",
        ] {
            let archivos = como_nueva(&datos.join(que), &copia);
            let mut tardan: Vec<_> = archivos
                .iter()
                .map(|ruta| {
                    let inicio = Instant::now();
                    pedir(ruta).expect("se revisa");
                    (inicio.elapsed(), ruta.file_name().unwrap_or_default())
                })
                .collect();
            tardan.sort();
            let una_en_una: Duration = tardan.iter().map(|t| t.0).sum();
            let archivos_nuevos = como_nueva(&datos.join(que), &copia.with_extension("otra"));
            let inicio = Instant::now();
            todos(&archivos_nuevos, pedir, &|| {});
            let a_la_vez = inicio.elapsed();
            let inicio = Instant::now();
            todos(&archivos_nuevos, pedir, &|| {});
            println!(
                "{que}: {} archivos; de uno en uno {una_en_una:?} (el del medio {:?}, los que más \
                 {:?}); a la vez {a_la_vez:?}; repetirlo {:?}",
                archivos.len(),
                tardan[tardan.len() / 2].0,
                &tardan[tardan.len().saturating_sub(3)..],
                inicio.elapsed(),
            );
        }
        let _ = std::fs::remove_dir_all(copia.parent().expect("carpeta"));
    }
}
