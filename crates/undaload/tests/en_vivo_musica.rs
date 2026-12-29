//! La música de verdad: la app sin ventana, el mpv y el ffmpeg de verdad, y audios hechos aquí mismo.
//!
//! ```sh
//! UNDALOAD_PRUEBA_DATOS=/tmp/x cargo test -p undaload --test en_vivo_musica -- --ignored
//! ```
//!
//! En esa carpeta quedan mpv y ffmpeg, que la primera vez se bajan. No suena nada. Con `medir` al final mide
//! además lo que gasta con la ventana tapada, y tarda medio minuto más.

use undaload_encierro as _;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use rune::App;
use rune::tooling::{HeadlessStepper, HeadlessStepperConfig};
use undaload_engines::componentes::{Componente, EstadoComponente};
use undaload_engines::musica::Pieza;
use undaload_ui::musica::cola::Tema;
use undaload_ui::musica::{self, Dormir, etiquetar, listas};
use undaload_ui::reproduccion::{self, Fase};
use undaload_ui::runtime::Entorno;
use undaload_ui::state::State;
use undaload_ui::visor::{self, Cosa};

type Banco = HeadlessStepper<State>;
type Prueba = fn(&mut Banco, &Audios);

fn main() {
    if let Some(codigo) = undaload_taller::atender() {
        std::process::exit(codigo);
    }
    if let Some(codigo) = undaload_reproductor::atender() {
        std::process::exit(codigo);
    }
    if !std::env::args().any(|a| a == "--ignored" || a == "--include-ignored") {
        println!("en vivo: instala mpv y ffmpeg; pide --ignored");
        return;
    }
    let datos = PathBuf::from(
        std::env::var_os("UNDALOAD_PRUEBA_DATOS").expect("falta UNDALOAD_PRUEBA_DATOS"),
    );
    std::fs::create_dir_all(&datos).expect("carpeta");
    // macOS avisa de lo que cambia con la ruta de verdad, y la temporal es un enlace.
    let temporal = std::env::temp_dir().canonicalize().expect("temporal");
    let base = temporal.join(format!("undaload-musica-{}", std::process::id()));
    let _limpia = Limpia(base.clone());
    // Con datos propios cada vez: lo que dejara la anterior, una cola o un ajuste, cambiaría lo que se prueba.
    let propios = base.join("datos");
    std::fs::create_dir_all(&propios).expect("datos");
    for que in COMPONENTES {
        clonar(&datos.join(que), &propios.join(que));
    }
    let mut app = arrancar(&propios, &base);
    let ffmpeg = instalar(&mut app);
    for que in COMPONENTES {
        clonar(&propios.join(que), &datos.join(que));
    }
    let audios = Audios::hacer(&ffmpeg, &base.join("Música"));

    let pruebas: &[(&str, Prueba)] = &[
        (
            "la_biblioteca_lee_cada_formato",
            la_biblioteca_lee_cada_formato,
        ),
        ("un_disco_suena_seguido", un_disco_suena_seguido),
        ("cada_formato_suena", cada_formato_suena),
        ("se_funde_una_con_otra", se_funde_una_con_otra),
        ("un_libro_sigue_donde_se_dejo", un_libro_sigue_donde_se_dejo),
        ("se_duerme_sola", se_duerme_sola),
        ("las_etiquetas_van_y_vuelven", las_etiquetas_van_y_vuelven),
        ("una_m3u_va_y_vuelve", una_m3u_va_y_vuelve),
        ("lo_roto_se_salta", lo_roto_se_salta),
        ("la_musica_escrita_suena", la_musica_escrita_suena),
    ];
    for (nombre, prueba) in pruebas {
        let antes = Instant::now();
        prueba(&mut app, &audios);
        println!("test {nombre} ... ok ({:.1?})", antes.elapsed());
    }
    if std::env::args().any(|a| a == "medir") {
        medir(&mut app, &audios);
    }
    app.update(|s, _| {
        let vieja = std::mem::take(s);
        vieja.entorno.cierre()();
    });
}

/// Lo que se baja una vez y vale para las siguientes.
const COMPONENTES: [&str; 3] = ["reproductor", "ffmpeg", "video"];

/// Copia una carpeta sin ocupar más disco, si está y aún no se tiene.
fn clonar(de: &Path, a: &Path) {
    if de.is_dir() && !a.exists() {
        let fin = Command::new("/bin/cp").arg("-Rc").args([de, a]).status();
        assert!(fin.is_ok_and(|f| f.success()), "{}", de.display());
    }
}

struct Limpia(PathBuf);

impl Drop for Limpia {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn arrancar(datos: &Path, base: &Path) -> Banco {
    std::fs::create_dir_all(base).expect("base");
    let entorno = Entorno::en(datos, &base.join("bajadas")).expect("entorno");
    let mut app = App::new(undaload_ui::app_spec_aislada())
        .headless_stepper(HeadlessStepperConfig {
            size: Some((1120.0, 740.0)),
            dark: true,
            ..HeadlessStepperConfig::default()
        })
        .expect("app");
    app.update(move |s, _| {
        s.entorno = entorno;
        s.preferencias.volumen = 0.0;
        s.preferencias.caratulas = false;
        s.componentes
            .insert(Componente::Reproductor, EstadoComponente::Listo);
        musica::empezar_en_vivo(s);
    });
    app
}

fn instalar(app: &mut Banco) -> PathBuf {
    let gestor = app
        .state()
        .entorno
        .gestor_en_vivo()
        .expect("con componentes");
    let asincrono = tokio::runtime::Runtime::new().expect("runtime");
    asincrono.block_on(async {
        gestor
            .reparar(Componente::Reproductor, &|_, _| {})
            .await
            .expect("mpv");
        gestor.asegurar_conversor(&|_, _| {}).await.expect("ffmpeg")
    })
}

/// Hace latir la app hasta que se cumpla `que`.
fn hasta(app: &mut Banco, segundos: u64, nombre: &str, que: impl Fn(&State) -> bool) {
    let limite = Instant::now() + Duration::from_secs(segundos);
    while !que(app.state()) {
        app.update(|_, tx| tx.request_poll());
        app.step_frame().expect("fotograma");
        let s = app.state();
        assert!(
            Instant::now() < limite,
            "no llega «{nombre}»: {:?} {:?} {:?}",
            s.viendo
                .as_ref()
                .map(|v| (&v.titulo, &v.fase, v.ahora(), v.pausa)),
            s.musica,
            s.aviso
        );
        std::thread::sleep(Duration::from_millis(8));
    }
}

struct Audios {
    carpeta: PathBuf,
}

impl Audios {
    fn hacer(ffmpeg: &Path, carpeta: &Path) -> Self {
        let disco = carpeta.join("Disco");
        for c in [&disco, &carpeta.join("Formatos"), &carpeta.join("Otro")] {
            std::fs::create_dir_all(c).expect("carpeta");
        }
        let hacer = |argumentos: &[&str], destino: &Path| {
            let fin = Command::new(ffmpeg)
                .args(["-v", "error", "-y"])
                .args(argumentos)
                .arg(destino)
                .status()
                .expect("ffmpeg");
            assert!(fin.success(), "{}", destino.display());
        };
        let tono =
            |hz: u32, dura: u32| format!("sine=frequency={hz}:sample_rate=44100:duration={dura}");
        for (n, hz) in [(1, 220), (2, 330), (3, 440)] {
            let etiqueta = format!("track={n}/3");
            hacer(
                &[
                    "-f",
                    "lavfi",
                    "-i",
                    &tono(hz, 9),
                    "-metadata",
                    &format!("title=Tono {n}"),
                    "-metadata",
                    "artist=Undaload",
                    "-metadata",
                    "album=Tonos",
                    "-metadata",
                    &etiqueta,
                    "-metadata",
                    "genre=Prueba",
                ],
                &disco.join(format!("0{n} - Tono.flac")),
            );
        }
        std::fs::write(
            disco.join("01 - Tono.lrc"),
            "[00:00.50]Primero\n[00:03.00]Segundo\n[00:06.00]Tercero\n",
        )
        .expect("letra");
        hacer(
            &[
                "-f",
                "lavfi",
                "-i",
                "color=teal:size=600x400",
                "-frames:v",
                "1",
            ],
            &disco.join("cover.jpg"),
        );
        hacer(
            &[
                "-f",
                "lavfi",
                "-i",
                &tono(550, 9),
                "-metadata",
                "title=Suelta",
                "-metadata",
                "artist=Otra",
                "-metadata",
                "album=Otro disco",
            ],
            &carpeta.join("Otro/suelta.flac"),
        );
        let formatos = carpeta.join("Formatos");
        for (nombre, codec) in [
            ("a.mp3", "libmp3lame"),
            ("b.m4a", "aac"),
            ("c.m4a", "alac"),
            ("d.opus", "libopus"),
            ("e.wav", "pcm_s16le"),
            ("f.aiff", "pcm_s16be"),
            ("g.wv", "wavpack"),
            ("h.ogg", "libvorbis"),
        ] {
            hacer(
                &[
                    "-f",
                    "lavfi",
                    "-i",
                    &tono(440, 4),
                    "-ar",
                    "48000",
                    "-c:a",
                    codec,
                    "-metadata",
                    &format!("title=Formato {nombre}"),
                ],
                &formatos.join(nombre),
            );
        }
        std::fs::write(formatos.join("i.dsf"), dsf(4)).expect("dsd");
        let capitulos = carpeta.join("capitulos.txt");
        std::fs::write(
            &capitulos,
            ";FFMETADATA1\ntitle=El libro\nartist=Autora\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=20000\n\
             title=Uno\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=20000\nEND=40000\ntitle=Dos\n[CHAPTER]\n\
             TIMEBASE=1/1000\nSTART=40000\nEND=60000\ntitle=Tres\n",
        )
        .expect("capítulos");
        hacer(
            &[
                "-f",
                "lavfi",
                "-i",
                &tono(300, 60),
                "-i",
                &capitulos.display().to_string(),
                "-map",
                "0:a",
                "-map_metadata",
                "1",
                "-map_chapters",
                "1",
                "-c:a",
                "aac",
                "-f",
                "ipod",
            ],
            &carpeta.join("El libro.m4b"),
        );
        std::fs::write(
            carpeta.join("Otro/roto.flac"),
            b"fLaC esto no es un audio".repeat(40),
        )
        .expect("roto");
        Self {
            carpeta: carpeta.to_owned(),
        }
    }

    fn ruta(&self, nombre: &str) -> PathBuf {
        self.carpeta.join(nombre)
    }
}

/// Unos segundos de DSD en silencio: es lo único que ffmpeg no sabe hacer.
fn dsf(segundos: u32) -> Vec<u8> {
    const MUESTREO: u32 = 2_822_400;
    const BLOQUE: usize = 4_096;
    let bytes = (MUESTREO / 8 * segundos) as usize;
    let bloques = bytes.div_ceil(BLOQUE);
    let datos = bloques * BLOQUE * 2;
    let mut d = b"DSD ".to_vec();
    d.extend(28_u64.to_le_bytes());
    d.extend((28 + 52 + 12 + datos as u64).to_le_bytes());
    d.extend(0_u64.to_le_bytes());
    d.extend(b"fmt ");
    d.extend(52_u64.to_le_bytes());
    for n in [1_u32, 0, 2, 2, MUESTREO, 1] {
        d.extend(n.to_le_bytes());
    }
    d.extend(u64::from(MUESTREO * segundos).to_le_bytes());
    d.extend((BLOQUE as u32).to_le_bytes());
    d.extend(0_u32.to_le_bytes());
    d.extend(b"data");
    d.extend((12 + datos as u64).to_le_bytes());
    d.extend(std::iter::repeat_n(0x69_u8, datos));
    d
}

fn la_biblioteca_lee_cada_formato(app: &mut Banco, a: &Audios) {
    let carpeta = a.carpeta.clone();
    app.update(move |s, _| listas::anadir_carpeta(s, carpeta));
    hasta(app, 60, "etiquetas", |s| {
        let hay = &s.musica.fichas;
        hay.len() == 15 && hay.iter().filter(|c| c.e.is_some()).count() == 14
    });
    let s = app.state();
    let m = &s.musica;
    let formato = |nombre: &str| {
        let i = m
            .indice
            .en(&a.ruta(nombre))
            .unwrap_or_else(|| panic!("{nombre}"));
        m.fichas[i].e.as_ref().expect("leída").formato.clone()
    };
    for (nombre, es) in [
        ("Formatos/a.mp3", "MP3"),
        ("Formatos/b.m4a", "AAC"),
        ("Formatos/c.m4a", "ALAC"),
        ("Formatos/d.opus", "Opus"),
        ("Formatos/e.wav", "WAV"),
        ("Formatos/f.aiff", "AIFF"),
        ("Formatos/g.wv", "WavPack"),
        ("Formatos/h.ogg", "OGG"),
        ("Formatos/i.dsf", "DSD"),
        ("Disco/01 - Tono.flac", "FLAC"),
    ] {
        assert_eq!(formato(nombre), es);
    }
    let tonos = m
        .indice
        .albumes
        .iter()
        .find(|x| x.titulo == "Tonos")
        .expect("disco");
    assert_eq!(
        (tonos.canciones.len(), tonos.artista.as_str()),
        (3, "Undaload")
    );
    assert_eq!(m.indice.libros.len(), 1);
}

fn temas(s: &State, rutas: &[PathBuf]) -> Vec<Tema> {
    rutas
        .iter()
        .map(|r| {
            let i = s
                .musica
                .indice
                .en(r)
                .unwrap_or_else(|| panic!("{}", r.display()));
            Tema::de(&s.musica.fichas[i])
        })
        .collect()
}

fn poner(app: &mut Banco, rutas: Vec<PathBuf>) {
    app.update(move |s, _| {
        let temas = temas(s, &rutas);
        musica::tocar(s, temas, 0);
    });
}

fn suena(s: &State, titulo: &str, desde: f64) -> bool {
    s.viendo.as_ref().is_some_and(|v| {
        v.fase == Fase::Abierto && v.titulo == titulo && v.ahora() > desde && !v.pausa
    })
}

fn proceso(app: &Banco) -> u64 {
    app.state().viendo.as_ref().expect("suena").numero_en_vivo()
}

fn un_disco_suena_seguido(app: &mut Banco, a: &Audios) {
    let rutas = [1, 2, 3].map(|n| a.ruta(&format!("Disco/0{n} - Tono.flac")));
    let antes = Instant::now();
    poner(app, rutas.to_vec());
    hasta(app, 40, "la primera", |s| suena(s, "Tono 1", 0.5));
    println!("   suena a los {:.1?}", antes.elapsed());
    hasta(app, 20, "la onda y la letra", |s| {
        s.musica.onda.tira().is_some() && s.musica.letra.ahora() == Some("Primero")
    });
    let primero = proceso(app);
    app.update(|s, _| reproduccion::ir_a(s, 7.5, true));
    let mut quieto = Instant::now();
    let mut mayor = Duration::ZERO;
    let mut ultimo = 0.0;
    let limite = Instant::now() + Duration::from_secs(15);
    while !suena(app.state(), "Tono 2", 1.0) {
        app.update(|_, tx| tx.request_poll());
        app.step_frame().expect("fotograma");
        let t = app.state().viendo.as_ref().map_or(0.0, |v| v.ahora());
        if (t - ultimo).abs() > 1e-6 {
            mayor = mayor.max(quieto.elapsed());
            (quieto, ultimo) = (Instant::now(), t);
        }
        let s = app.state();
        assert!(
            Instant::now() < limite,
            "no pasa a la siguiente: {:?} {:?} {:?}",
            s.viendo
                .as_ref()
                .map(|v| (&v.titulo, &v.fase, v.ahora(), v.pausa, v.acabado)),
            s.musica,
            s.aviso
        );
        std::thread::sleep(Duration::from_millis(4));
    }
    assert_eq!(proceso(app), primero, "es el mismo proceso");
    assert_eq!(app.state().musica.cola.puesto(), 1);
    println!("   entre una y otra, el tiempo no avanza como mucho {mayor:.0?}");
    assert!(mayor < Duration::from_millis(900), "{mayor:?}");

    // Un salto por la cola también es en el mismo proceso, y al momento.
    let antes = Instant::now();
    let tercera = app.state().musica.cola.temas()[2].n;
    app.update(move |s, _| musica::ir_a_tema(s, tercera));
    hasta(app, 10, "la tercera", |s| suena(s, "Tono 3", 0.1));
    println!("   saltar a otra tarda {:.0?}", antes.elapsed());
    assert_eq!(proceso(app), primero);
    app.update(|s, _| musica::anterior(s));
    hasta(app, 10, "la de antes", |s| suena(s, "Tono 2", 0.1));
}

fn cada_formato_suena(app: &mut Banco, a: &Audios) {
    let mut nombres: Vec<String> = [
        "a.mp3", "b.m4a", "c.m4a", "d.opus", "e.wav", "f.aiff", "g.wv", "h.ogg", "i.dsf",
    ]
    .map(str::to_owned)
    .to_vec();
    // Uno que no se puede hacer aquí, si se da: `UNDALOAD_APE=/ruta/a/x.ape`.
    if let Some(ape) = std::env::var_os("UNDALOAD_APE") {
        std::fs::copy(ape, a.ruta("Formatos/j.ape")).expect("copia");
        let ruta = a.ruta("Formatos/j.ape");
        hasta(app, 20, "el APE", |s| {
            s.musica.ficha(&ruta).is_some_and(|c| c.e.is_some())
        });
        nombres.push("j.ape".to_owned());
    }
    for nombre in nombres {
        let ruta = a.ruta(&format!("Formatos/{nombre}"));
        poner(app, vec![ruta.clone()]);
        let suya = ruta.clone();
        hasta(app, 20, &nombre, move |s| {
            let v = s.viendo.as_ref();
            s.musica.cola.actual().is_some_and(|t| t.pieza.ruta == suya)
                && v.is_some_and(|v| v.fase == Fase::Abierto && v.ahora() > 0.4 && !v.pausa)
        });
        hasta(app, 20, &format!("la onda de {nombre}"), |s| {
            s.musica.onda.tira().is_some()
        });
    }
}

fn se_funde_una_con_otra(app: &mut Banco, a: &Audios) {
    app.update(|s, _| musica::ajustar(s, false, |a| a.fundido = 2.0));
    poner(
        app,
        vec![a.ruta("Disco/03 - Tono.flac"), a.ruta("Otro/suelta.flac")],
    );
    hasta(app, 20, "la que se irá", |s| suena(s, "Tono 3", 0.4));
    let primero = proceso(app);
    let mut antes_del_final = 0.0;
    let limite = Instant::now() + Duration::from_secs(20);
    while app
        .state()
        .viendo
        .as_ref()
        .is_some_and(|v| v.titulo == "Tono 3")
    {
        antes_del_final = app.state().viendo.as_ref().map_or(0.0, |v| v.ahora());
        app.update(|_, tx| tx.request_poll());
        app.step_frame().expect("fotograma");
        assert!(Instant::now() < limite, "no se funde");
        std::thread::sleep(Duration::from_millis(8));
    }
    assert!(
        (6.0..8.0).contains(&antes_del_final),
        "entra antes de que acabe: {antes_del_final}"
    );
    assert_ne!(proceso(app), primero, "son dos a la vez");
    hasta(app, 10, "la que entra", |s| suena(s, "Suelta", 2.8));
    app.update(|s, _| musica::ajustar(s, false, |a| a.fundido = 0.0));
}

fn un_libro_sigue_donde_se_dejo(app: &mut Banco, a: &Audios) {
    poner(app, vec![a.ruta("El libro.m4b")]);
    hasta(app, 20, "los capítulos", |s| {
        s.viendo
            .as_ref()
            .is_some_and(|v| v.capitulos.len() == 3 && v.ahora() > 0.2)
    });
    app.update(|s, _| {
        reproduccion::poner_velocidad(s, 1.5);
        musica::saltar_capitulo(s, 1);
    });
    hasta(app, 10, "el segundo", |s| {
        musica::capitulo(s).is_some_and(|(i, _)| i == 1)
    });
    app.update(|s, _| reproduccion::ir_a(s, 31.0, true));
    hasta(app, 10, "avanzar", |s| {
        s.viendo.as_ref().is_some_and(|v| v.ahora() > 31.5)
    });
    app.update(|s, _| musica::cerrar(s));
    assert!(app.state().viendo.is_none());

    poner(app, vec![a.ruta("El libro.m4b")]);
    hasta(app, 20, "seguir donde estaba", |s| {
        s.viendo.as_ref().is_some_and(|v| {
            v.fase == Fase::Abierto && (29.0..36.0).contains(&v.ahora()) && !v.pausa
        })
    });
    let v = reproduccion::velocidad(app.state());
    assert!((v - 1.5).abs() < 1e-6, "a su velocidad: {v}");
}

fn se_duerme_sola(app: &mut Banco, a: &Audios) {
    poner(
        app,
        vec![
            a.ruta("Disco/01 - Tono.flac"),
            a.ruta("Disco/02 - Tono.flac"),
        ],
    );
    hasta(app, 20, "sonar", |s| suena(s, "Tono 1", 0.3));
    app.update(|s, _| {
        musica::dormir(s, Some(Dormir::AlAcabar));
        reproduccion::ir_a(s, 8.0, true);
    });
    hasta(app, 15, "pararse", |s| {
        s.musica.dormir.is_none() && s.viendo.as_ref().is_some_and(|v| v.pausa)
    });
    assert_eq!(app.state().musica.cola.puesto(), 1);
}

fn las_etiquetas_van_y_vuelven(app: &mut Banco, a: &Audios) {
    let ruta = a.ruta("Otro/suelta.flac");
    let antes = std::fs::read(&ruta).expect("se lee");
    let suya = ruta.clone();
    app.update(move |s, _| etiquetar::editar(s, &[suya]));
    app.update(|s, _| {
        let e = s.musica.edicion.as_mut().expect("abierta");
        e.filas[0].texto = rune::TextEdit::new("Con otro nombre");
        etiquetar::aplicar(s);
    });
    let suya = ruta.clone();
    hasta(app, 20, "escribirlas", move |s| {
        s.musica.edicion.is_none()
            && s.musica
                .indice
                .en(&suya)
                .is_some_and(|i| s.musica.indice.dicho[i].titulo == "Con otro nombre")
    });
    assert_ne!(std::fs::read(&ruta).expect("se lee"), antes);
    let sobras = std::fs::read_dir(a.ruta("Otro"))
        .expect("carpeta")
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(".undaload"))
        .count();
    assert_eq!(sobras, 0, "no quedan copias");
    app.update(|s, _| etiquetar::deshacer(s));
    let suya = ruta.clone();
    hasta(app, 20, "devolverlas", move |s| {
        s.musica
            .indice
            .en(&suya)
            .is_some_and(|i| s.musica.indice.dicho[i].titulo == "Suelta")
    });
    assert_eq!(std::fs::read(&ruta).expect("se lee"), antes, "byte a byte");
}

fn una_m3u_va_y_vuelve(app: &mut Banco, a: &Audios) {
    let lista = a.ruta("mia.m3u8");
    let texto = "#EXTM3U\n#EXTINF:9,x\nDisco/02 - Tono.flac\nOtro/suelta.flac\nno está.mp3\nhttp://example.com/a.mp3\n/etc/passwd\n";
    std::fs::write(&lista, texto).expect("lista");
    app.update(move |s, _| listas::leer(s, lista));
    let vienen = [a.ruta("Disco/02 - Tono.flac"), a.ruta("Otro/suelta.flac")];
    hasta(app, 10, "la lista", |s| {
        let mut suyas = s.musica.listas.iter().filter(|l| l.nombre == "mia");
        suyas.any(|l| l.rutas == vienen)
    });
}

fn lo_roto_se_salta(app: &mut Banco, a: &Audios) {
    let rota = Tema::suelto(Pieza::de(&a.ruta("Otro/roto.flac"), None).expect("está"));
    let buena = a.ruta("Otro/suelta.flac");
    app.update(move |s, _| {
        let mut van = vec![rota];
        van.extend(temas(s, &[buena]));
        musica::tocar(s, van, 0);
    });
    hasta(app, 25, "la buena", |s| suena(s, "Suelta", 0.3));
    let aviso = app
        .state()
        .aviso
        .as_ref()
        .map(|x| x.texto.clone())
        .unwrap_or_default();
    assert!(aviso.contains("roto"), "{aviso}");
}

/// La de consolas y los MIDI los toca el taller y los oye este reproductor: con su onda, su letra y su cola.
fn la_musica_escrita_suena(app: &mut Banco, _: &Audios) {
    let suyas = Path::new(env!("CARGO_MANIFEST_DIR")).join("../undaload-melodia/tests/muestras");
    let abrir = |app: &mut Banco, nombre: &str| {
        let ruta = suyas.join(nombre);
        app.update(move |s, tx| visor::abrir(s, Cosa::Suya(&ruta), tx));
    };
    abrir(app, "faro.nsfe");
    hasta(app, 60, "la de NES", |s| suena(s, "Marea", 0.3));
    let primero = proceso(app);
    // Pasa sola a la segunda canción del mismo archivo.
    hasta(app, 60, "su segunda", |s| suena(s, "Ría", 0.1));
    assert_eq!(proceso(app), primero, "es el mismo proceso");
    abrir(app, "faro.kar");
    hasta(app, 60, "el karaoke", |s| {
        suena(s, "Marea", 2.0)
            && s.musica
                .letra
                .ahora()
                .is_some_and(|l| l.starts_with("Vilán"))
    });
    hasta(app, 20, "su onda", |s| s.musica.onda.tira().is_some());
    foto(app, "karaoke");
    // Un archivo más se lleva lo del anterior.
    abrir(app, "marea.minipsf");
    hasta(app, 60, "la de PlayStation", |s| suena(s, "Marea", 0.3));
    app.update(|s, _| musica::cerrar(s));
}

/// Con `UNDALOAD_CAPTURAS`, guarda cómo se ve a toda la ventana.
fn foto(app: &mut Banco, nombre: &str) {
    let Some(carpeta) = std::env::var_os("UNDALOAD_CAPTURAS").map(PathBuf::from) else {
        return;
    };
    app.update(|s, _| musica::ampliar(s));
    let hasta_cuando = Instant::now() + Duration::from_millis(1500);
    while Instant::now() < hasta_cuando {
        app.update(|_, tx| tx.request_poll());
        app.step_frame().expect("fotograma");
        std::thread::sleep(Duration::from_millis(8));
    }
    let hecha = app.read_rgba_buffer().expect("foto");
    let ruta = carpeta.join(format!("{nombre}.{}x{}.rgba", hecha.width, hecha.height));
    std::fs::write(ruta, &hecha.bytes).expect("captura");
}

/// Segundos de procesador de este proceso y de los que ha lanzado.
fn gastado() -> Vec<(u32, String, f64)> {
    let yo = std::process::id();
    let mut pids = vec![yo];
    pids.extend(undaload_engines::procesos::descendientes(yo));
    let lista = pids
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let salida = Command::new("/bin/ps")
        .args(["-o", "pid=,time=,comm=", "-p", &lista])
        .output()
        .expect("ps");
    String::from_utf8_lossy(&salida.stdout)
        .lines()
        .filter_map(|l| {
            let mut partes = l.split_whitespace();
            let pid = partes.next()?.parse().ok()?;
            let tiempo = partes.next()?;
            let segundos = tiempo
                .split(':')
                .fold(0.0, |t, p| t * 60.0 + p.parse::<f64>().unwrap_or(0.0));
            let nombre = partes.next()?.rsplit('/').next()?.to_owned();
            Some((pid, nombre, segundos))
        })
        .collect()
}

/// Con la ventana tapada, como late la app de verdad: solo cuando la despierta alguien.
fn medir(app: &mut Banco, a: &Audios) {
    const DURANTE: u64 = 20;
    app.update(|s, _| s.musica.cola.repetir = musica::cola::Repetir::Una);
    poner(app, vec![a.ruta("El libro.m4b")]);
    hasta(app, 20, "sonar", |s| {
        s.viendo
            .as_ref()
            .is_some_and(|v| v.fase == Fase::Abierto && v.ahora() > 0.5)
    });
    app.update(|s, _| {
        // Que no dé la vuelta mientras se mide.
        reproduccion::ir_a(s, 2.0, true);
        s.musica.tapada_en_vivo();
    });
    let despertar = |app: &mut Banco| {
        app.update(|_, tx| tx.request_poll());
        app.step_frame().expect("fotograma");
    };
    // Que se entere de que no la mira nadie antes de empezar a contar.
    for _ in 0..4 {
        despertar(app);
        std::thread::sleep(Duration::from_millis(500));
    }
    let por_donde = |app: &Banco| app.state().viendo.as_ref().map_or(0.0, |v| v.ahora());
    let empieza = por_donde(app);
    let antes = gastado();
    let fin = Instant::now() + Duration::from_secs(DURANTE);
    while Instant::now() < fin {
        // Un aviso del reproductor cada dos segundos es todo lo que la despierta. Aquí además se pinta, que con la
        // ventana tapada de verdad no se hace: se mide de más.
        std::thread::sleep(Duration::from_millis(2_000));
        despertar(app);
    }
    let ahora = gastado();
    let avanza = por_donde(app) - empieza;
    println!("   en {DURANTE} s la app ha visto pasar {avanza:.1} s");
    assert!(
        avanza > DURANTE as f64 - 4.0,
        "no estaba en marcha: {avanza}"
    );
    let mut total = 0.0;
    for (pid, nombre, t) in ahora {
        let de = antes.iter().find(|x| x.0 == pid).map_or(0.0, |x| x.2);
        let parte = (t - de) / DURANTE as f64 * 100.0;
        total += parte;
        println!("   {nombre} ({pid}): {parte:.2} %");
    }
    println!("   en total, {total:.2} % de un núcleo");
    assert!(
        total < 3.0,
        "gasta demasiado con la ventana tapada: {total:.2} %"
    );
}
