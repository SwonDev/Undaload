//! Cada formato de vídeo, en vivo y con números: si va por el chip, las imágenes que se pierden, lo que gasta quien
//! lo decodifica y lo que tarda en seguir después de cada salto.
//!
//! Va sin el armazón de pruebas: el reproductor se arranca a sí mismo, y la capa del HDR solo existe en el hilo
//! principal. No abre ventanas ni suena.
//!
//! Con `UNDALOAD_FOTOS`, deja en esa carpeta cómo se ve cada uno en marcha y tras saltar a `UNDALOAD_SEGUNDO`.
//!
//! ```sh
//! UNDALOAD_PRUEBA_DATOS=/tmp/x cargo test -p undaload --test en_vivo_formatos -- --ignored vídeo.mp4 otro.mkv
//! ```

use undaload_encierro as _;

#[path = "comun/emision.rs"]
mod emision;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use emision::emitir;
use rune_objc::cf::CFRunLoop;
use undaload_engines::componentes::{Componente, GestorComponentes};
use undaload_engines::manager::EngineManager;
use undaload_engines::store::Store;
use undaload_reproductor::{Lanzador, LuzDelVideo, Medidas, Orden, Reproductor, Suceso};

/// Lo que se deja correr antes de contar, y lo que se cuenta.
const ARRANQUE: Duration = Duration::from_secs(2);
const RATO: Duration = Duration::from_secs(8);
/// A qué parte del vídeo se salta, adelante y atrás.
const SALTOS: [f64; 6] = [0.62, 0.13, 0.81, 0.37, 0.9, 0.05];

fn main() {
    if let Some(codigo) = undaload_reproductor::atender() {
        std::process::exit(codigo);
    }
    let mut dados = std::env::args().skip(1).skip_while(|a| a != "--ignored");
    if dados.next().is_none() {
        println!("en vivo: instala mpv y mide los vídeos que se le den; pide --ignored");
        return;
    }
    let datos = PathBuf::from(std::env::var_os("UNDALOAD_PRUEBA_DATOS").expect("los datos"));
    let asincrono = tokio::runtime::Runtime::new().expect("runtime");
    let gestor = GestorComponentes::nuevo(&datos).solo_en_carpeta(true);
    if gestor.biblioteca_mpv().is_none() {
        asincrono
            .block_on(gestor.reparar(Componente::Reproductor, &|_, _| {}))
            .expect("instala mpv");
    }
    let lanzador = Lanzador {
        programa: std::env::current_exe().expect("este"),
        biblioteca: gestor.biblioteca_mpv().expect("mpv preparado"),
        mudo: true,
        muestra: false,
    };
    println!(
        "vídeo\tcódec\tbits\tluz\tchip\tsin rayas\tcanales\tprimera\tperdidos\tparón\tCPU %\tMB\tsaltos (ms)\tperdidos al saltar"
    );
    for ruta in dados.map(PathBuf::from) {
        println!("{}", medir(&asincrono, &lanzador, &ruta));
    }
}

/// Lo que se está viendo y lo último que se ha oído de él.
struct Visto {
    r: Reproductor,
    luz: LuzDelVideo,
    oido: Receiver<Suceso>,
    medidas: Medidas,
    dura: f64,
    ahora: f64,
    /// Cuándo avanzó por última vez, y lo más que ha estado sin avanzar.
    avanzo: Instant,
    paron: Duration,
    listo: bool,
    sin_sus_colores: bool,
    fallo: Option<String>,
}

impl Visto {
    /// Atiende a macOS y al reproductor hasta que se cumpla `que` o pase `limite`. Dice si se ha cumplido.
    fn hasta(&mut self, limite: Duration, que: impl Fn(&Self) -> bool) -> bool {
        let desde = Instant::now();
        while !que(self) {
            if desde.elapsed() > limite || self.fallo.is_some() {
                return false;
            }
            CFRunLoop::run_default_mode(0.002, false);
            while let Ok(s) = self.oido.try_recv() {
                match s {
                    Suceso::Fallo(m) => self.fallo = Some(m),
                    Suceso::Muerto => self.fallo = Some("se ha muerto".into()),
                    Suceso::Listo => self.listo = true,
                    Suceso::SinSusColores => self.sin_sus_colores = true,
                    Suceso::Brillo(b) => self.luz.brilla(&self.r, b),
                    Suceso::EnSuLuz(_) | Suceso::Pantalla => self.luz.cuadrar(&self.r),
                    Suceso::Medidas(m) => self.medidas = *m,
                    Suceso::Duracion(d) => self.dura = d,
                    Suceso::Tiempo(t) => {
                        self.paron = self.paron.max(self.avanzo.elapsed());
                        (self.ahora, self.avanzo) = (t, Instant::now());
                    }
                    _ => {}
                }
            }
        }
        true
    }
}

fn medir(asincrono: &tokio::runtime::Runtime, lanzador: &Lanzador, ruta: &Path) -> String {
    let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
    let manager = EngineManager::nueva(Store::en_memoria().expect("almacén"));
    let emision = asincrono.block_on(emitir(&manager, ruta));
    let (contar, oido) = channel();
    let dolby = undaload_reproductor::cajas::puede_ser_perfil_5(ruta);
    let r = Reproductor::para_ver(
        lanzador,
        emision.puerto(),
        (None, dolby),
        move |s| {
            let _ = contar.send(s);
        },
        None,
    )
    .expect("arranca");
    // La ventana entera de un portátil, en sus puntos de verdad.
    r.ordenar(Orden::Tamano {
        ancho: 3024,
        alto: 1701,
    });
    r.ordenar(Orden::Cadencia(0.01));
    r.ordenar(Orden::Medir(true));
    let mut v = Visto {
        r,
        luz: LuzDelVideo::default(),
        oido,
        medidas: Medidas::default(),
        dura: 0.0,
        ahora: 0.0,
        avanzo: Instant::now(),
        paron: Duration::ZERO,
        listo: false,
        sin_sus_colores: false,
        fallo: None,
    };
    // La primera vez, macOS revisa entero un programa recién hecho y su libmpv.
    v.hasta(Duration::from_secs(120), |v| v.listo);
    let pedido = Instant::now();
    v.r.ordenar(Orden::Abrir {
        url: emision.url().to_owned(),
        desde: 0.0,
        volumen: 0.0,
        pausa: false,
        lista: false,
        de_audio: false,
    });
    if !v.hasta(Duration::from_secs(30), |v| v.ahora > 0.05) {
        return format!("{nombre}\tNO SE VE: {:?}", v.fallo);
    }
    let primera = pedido.elapsed();
    v.hasta(ARRANQUE, |_| false);
    let (antes, cpu, desde) = (v.medidas.perdidos, auxiliar().0, Instant::now());
    v.paron = Duration::ZERO;
    v.hasta(RATO, |_| false);
    let (gastado, memoria) = auxiliar();
    let cpu = (gastado - cpu) / desde.elapsed().as_secs_f64() * 100.0;
    let (perdidos, paron, m) = (
        v.medidas.perdidos.saturating_sub(antes),
        v.paron,
        v.medidas.clone(),
    );
    if let Some(donde) = std::env::var_os("UNDALOAD_FOTOS").map(PathBuf::from) {
        foto(&v.r, &donde.join(format!("{nombre}-en-marcha.ppm")));
        v.r.ordenar(Orden::Pausa(true));
        v.r.ordenar(Orden::Ir {
            segundo: std::env::var("UNDALOAD_SEGUNDO")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(5.0),
            exacto: true,
        });
        v.hasta(Duration::from_millis(1500), |_| false);
        foto(&v.r, &donde.join(format!("{nombre}-tras-saltar.ppm")));
        v.r.ordenar(Orden::Pausa(false));
    }
    let mut saltos = Vec::new();
    for parte in SALTOS {
        let (segundo, desde) = (v.dura * parte, Instant::now());
        v.r.ordenar(Orden::Ir {
            segundo,
            exacto: true,
        });
        let sigue = v.hasta(Duration::from_secs(10), |v| {
            (segundo + 0.03..segundo + 3.0).contains(&v.ahora)
        });
        saltos.push(if sigue {
            desde.elapsed().as_millis().to_string()
        } else {
            "NO".into()
        });
        v.hasta(Duration::from_millis(700), |_| false);
    }
    // Lo que se pierde se cuenta una vez por segundo.
    v.hasta(Duration::from_millis(1100), |_| false);
    format!(
        "{nombre}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{perdidos}\t{}\t{cpu:.0}\t{memoria:.0}\t{}\t{}{}",
        m.codec.unwrap_or_default(),
        m.bits.unwrap_or_default(),
        m.luz.unwrap_or_default(),
        if m.por_el_chip { "sí" } else { "NO" },
        if m.sin_rayas { "sí" } else { "no" },
        m.canales.unwrap_or_default(),
        primera.as_millis(),
        paron.as_millis(),
        saltos.join(" "),
        v.medidas.perdidos.saturating_sub(m.perdidos),
        match (&v.fallo, v.sin_sus_colores) {
            (Some(f), _) => format!("\tFALLO: {f}"),
            (None, true) => "\tsin sus colores".to_owned(),
            (None, false) => String::new(),
        },
    )
}

/// Lo que se ve ahora: que sale derecho, sin rayas, con sus subtítulos y con sus colores.
fn foto(r: &Reproductor, donde: &Path) {
    let Some(i) = r.cuadro().and_then(|c| c.entero()) else {
        return;
    };
    let mut ppm = format!("P6 {} {} 255\n", i.ancho, i.alto).into_bytes();
    ppm.extend(i.rgb);
    std::fs::write(donde, ppm).expect("la foto");
}

/// Los segundos de procesador que lleva gastados quien decodifica, y los megas que ocupa.
fn auxiliar() -> (f64, f64) {
    let salida = std::process::Command::new("/bin/ps")
        .args(["-axo", "ppid=,time=,rss=,comm="])
        .output()
        .expect("ps");
    let yo = std::process::id().to_string();
    String::from_utf8_lossy(&salida.stdout)
        .lines()
        .filter(|l| !l.ends_with("/ps"))
        .filter_map(|l| {
            let mut campos = l.split_whitespace();
            (campos.next()? == yo).then_some(())?;
            let gastado = campos
                .next()?
                .split(':')
                .fold(0.0, |suma, p| suma * 60.0 + p.parse::<f64>().unwrap_or(0.0));
            Some((gastado, campos.next()?.parse::<f64>().ok()? / 1024.0))
        })
        .fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1))
}
