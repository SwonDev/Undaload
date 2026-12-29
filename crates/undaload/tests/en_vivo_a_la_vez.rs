//! Cuánto se separan la imagen y el sonido, medido en lo que sale del proceso que decodifica: un destello y un pitido
//! cada segundo. No abre ventanas ni suena: `comun/oido.c`, puesto entre la libmpv y macOS, apunta el instante en el
//! que va a salir cada pitido y deja el sonido en silencio.
//!
//! Va sin el armazón de pruebas: el reproductor se arranca a sí mismo.
//!
//! ```sh
//! # Una copia de la carpeta de la libmpv, con el oído compilado dentro y en el sitio de `AudioUnit`.
//! UNDALOAD_OIDO=/tmp/oido/libmpv.so cargo test -p undaload --test en_vivo_a_la_vez -- --ignored vídeo.mp4 [minutos]
//! ```

use undaload_encierro as _;

#[path = "comun/emision.rs"]
mod emision;

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use emision::emitir;
use undaload_engines::manager::EngineManager;
use undaload_engines::store::Store;
use undaload_reproductor::{Lanzador, Orden, Reproductor, Suceso};

/// Lo que se escucha en cada situación.
const RATO: Duration = Duration::from_secs(6);

fn main() {
    if let Some(codigo) = undaload_reproductor::atender() {
        std::process::exit(codigo);
    }
    let mut dados = std::env::args().skip(1).skip_while(|a| a != "--ignored");
    if dados.next().is_none() {
        println!("en vivo: mide un vídeo con un destello y un pitido cada segundo; pide --ignored");
        return;
    }
    let ruta = PathBuf::from(dados.next().expect("el vídeo"));
    let minutos: Option<u64> = dados.next().and_then(|m| m.parse().ok());
    let asincrono = tokio::runtime::Runtime::new().expect("runtime");
    let manager = EngineManager::nueva(Store::en_memoria().expect("almacén"));
    let emision = asincrono.block_on(emitir(&manager, &ruta));
    let lanzador = Lanzador {
        programa: std::env::current_exe().expect("este"),
        biblioteca: PathBuf::from(std::env::var_os("UNDALOAD_OIDO").expect("la del oído")),
        mudo: false,
        muestra: false,
    };
    let (contar, oido) = channel();
    let r = Reproductor::arrancar(
        &lanzador,
        emision.puerto(),
        move |s| {
            let _ = contar.send(s);
        },
        None,
    )
    .expect("arranca");
    let mut m = Medida {
        r,
        oido,
        listo: false,
        aparato: 0.0,
        pitidos: Vec::new(),
        destellos: Vec::new(),
        claro: false,
        fallo: None,
    };
    // Sin él puesto, los pitidos se oirían.
    assert!(
        m.hasta(Duration::from_secs(120), |m| m.listo),
        "no está el oído"
    );
    m.r.ordenar(Orden::Tamano {
        ancho: 320,
        alto: 180,
    });
    m.r.ordenar(Orden::Abrir {
        url: emision.url().to_owned(),
        desde: 0.0,
        volumen: 100.0,
        pausa: false,
        lista: false,
        de_audio: false,
    });
    if let Some(minutos) = minutos {
        for minuto in 0..=minutos {
            m.escucha(&format!("minuto {minuto}"), Duration::from_secs(10));
            m.hasta(Duration::from_secs(50), |_| false);
        }
        return;
    }
    let ir = |segundo| Orden::Ir {
        segundo,
        exacto: true,
    };
    for (que, ordenes) in [
        ("al abrir", vec![]),
        ("salto adelante", vec![ir(40.3)]),
        ("salto atrás", vec![ir(12.7)]),
        ("tres saltos seguidos", vec![ir(20.1), ir(33.6), ir(25.2)]),
        (
            "pausa y seguir",
            vec![Orden::Pausa(true), Orden::Pausa(false)],
        ),
        ("a 1,5x", vec![Orden::Velocidad(1.5)]),
        ("a 1,5x tras saltar", vec![ir(15.4)]),
        ("a 2x", vec![Orden::Velocidad(2.0)]),
        ("de vuelta a 1x", vec![ir(10.0), Orden::Velocidad(1.0)]),
        ("con el sonido 0,3 s después", vec![Orden::Desfase(0.3)]),
    ] {
        for orden in ordenes {
            let espera = matches!(orden, Orden::Pausa(true));
            m.r.ordenar(orden);
            m.hasta(
                Duration::from_millis(if espera { 1500 } else { 60 }),
                |_| false,
            );
        }
        m.escucha(que, RATO);
    }
}

struct Medida {
    r: Reproductor,
    oido: Receiver<Suceso>,
    listo: bool,
    /// Milisegundos que tarda el aparato en sonar después de recibirlo.
    aparato: f64,
    /// Segundos del reloj de macOS.
    pitidos: Vec<f64>,
    destellos: Vec<f64>,
    claro: bool,
    fallo: Option<String>,
}

impl Medida {
    /// Mira la imagen y atiende al oído hasta que se cumpla `que` o pase `limite`.
    fn hasta(&mut self, limite: Duration, que: impl Fn(&Self) -> bool) -> bool {
        let desde = Instant::now();
        while !que(self) {
            if let Some(motivo) = &self.fallo {
                panic!("{motivo}");
            }
            if desde.elapsed() > limite {
                return false;
            }
            let ahora = reloj();
            let luz = self.r.cuadro().and_then(|c| c.reducir(None, 1, 1));
            let claro = luz.is_some_and(|i| i.rgb[0] > 128);
            if claro && !self.claro {
                self.destellos.push(ahora);
            }
            self.claro = claro;
            while let Ok(s) = self.oido.try_recv() {
                match s {
                    Suceso::Fallo(m) => self.fallo = Some(m),
                    Suceso::Muerto => self.fallo = Some("se ha muerto".into()),
                    Suceso::SinHacer(dicho) => {
                        let mut p = dicho.split(' ');
                        let suyo = p.next() == Some("oido");
                        match (suyo, p.next(), p.next().and_then(|n| n.parse().ok())) {
                            (true, Some("listo"), _) => self.listo = true,
                            (true, Some("aparato"), Some(ms)) => self.aparato = ms,
                            (true, Some("pitido"), Some(t)) => self.pitidos.push(t),
                            _ => println!("{dicho}"),
                        }
                    }
                    _ => {}
                }
            }
            std::thread::sleep(Duration::from_micros(500));
        }
        true
    }

    /// Lo que se separan durante `rato`: positivo, el sonido va detrás de la imagen.
    fn escucha(&mut self, que: &str, rato: Duration) {
        // Lo que aún quedaba por salir de antes.
        self.hasta(Duration::from_millis(1200), |_| false);
        self.pitidos.clear();
        self.destellos.clear();
        self.hasta(rato, |_| false);
        let destellos = self.destellos.clone();
        // El pitido se sabe un poco antes de que salga, y puede faltar el del último destello.
        self.hasta(Duration::from_millis(300), |_| false);
        let mut separa: Vec<f64> = destellos
            .iter()
            .filter_map(|d| {
                let suena = |p: &f64| (p - d) * 1e3 + self.aparato;
                let cerca = |a: &f64, b: &f64| a.abs().total_cmp(&b.abs());
                self.pitidos.iter().map(suena).min_by(cerca)
            })
            .filter(|s| s.abs() < 450.0)
            .collect();
        separa.sort_by(f64::total_cmp);
        match (separa.first(), separa.last()) {
            (Some(menos), Some(mas)) => println!(
                "{que}\t{:+.0} ms\tde {menos:+.0} a {mas:+.0}\t{} destellos, {} pitidos",
                separa[separa.len() / 2],
                destellos.len(),
                self.pitidos.len()
            ),
            _ => println!(
                "{que}\tNO CASAN\t{} destellos, {} pitidos",
                destellos.len(),
                self.pitidos.len()
            ),
        }
    }
}

/// Los segundos del reloj con el que macOS pone hora a lo que suena.
fn reloj() -> f64 {
    #[repr(C)]
    struct Razon {
        por: u32,
        entre: u32,
    }
    unsafe extern "C" {
        fn mach_absolute_time() -> u64;
        fn mach_timebase_info(razon: *mut Razon) -> i32;
    }
    let mut razon = Razon { por: 1, entre: 1 };
    // SAFETY: la primera rellena la estructura que se le da, y la segunda no recibe nada.
    let tics = unsafe {
        mach_timebase_info(&raw mut razon);
        mach_absolute_time()
    };
    tics as f64 * f64::from(razon.por) / f64::from(razon.entre) / 1e9
}
