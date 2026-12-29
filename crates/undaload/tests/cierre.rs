//! Cerrar la app con todo en marcha: cuánto tarda, qué guarda y si deja algún programa suelto.
//!
//! La app hace de sí misma en otro proceso, sin ventana y con sus datos en una carpeta temporal, para
//! poder cerrarla bien y también matarla. Necesita las piezas ya instaladas: `UNDALOAD_PRUEBA_DATOS` es
//! una carpeta con las de la app (`amule`, `significado`, `yt-dlp`, `deno`, `ffmpeg`, `reproductor`,
//! `antivirus` y `firmas`). Usa la red con vídeos libres de Blender.
//!
//! ```sh
//! UNDALOAD_PRUEBA_DATOS=/tmp/x cargo test -p undaload --test cierre -- --ignored
//! ```

use undaload_encierro as _;

use std::collections::{HashSet, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rune::{Env, QuitCleanupStatus, QuitReason, Tx, WindowPlacement};
use undaload_engines::escaneo_local::EscaneoClamscan;
use undaload_engines::manager::EngineManager;
use undaload_engines::para_tele::{self, Encargo, Flujo};
use undaload_engines::procesos::descendientes;
use undaload_engines::rqbit::RED_POR_ELEGIR;
use undaload_engines::store::Descarga;
use undaload_engines::video::Calidad;
use undaload_engines::{EngineKind, EstadoDescarga};
use undaload_reproductor::{Lanzador, Reproductor};
use undaload_sistema::ajeno::{Ajeno, que_siga};
use undaload_ui::disposicion;
use undaload_ui::preferencias::Preferencias;
use undaload_ui::runtime::Entorno;
use undaload_ui::state::{Pantalla, State};

const CORTO: &str = "https://www.youtube.com/watch?v=aqz-KE-bpKQ";
const PELICULA: &str =
    "https://download.blender.org/demo/movies/BBB/bbb_sunflower_1080p_30fps_normal.mp4.zip";
const DE_ED2K: usize = 25;
/// El papel de la app que guarda sin parar hasta que la matan.
const GUARDAR: &str = "guardar";
/// Despacio, para que siga bajando cuando se cierre.
const LIMITE: Option<NonZeroU32> = NonZeroU32::new(400_000);

fn main() {
    if let Some(codigo) = undaload_reproductor::atender() {
        std::process::exit(codigo);
    }
    let mut argumentos = std::env::args().skip(1);
    if argumentos.next().as_deref() == Some("--papel") {
        let papel = argumentos.next().expect("papel");
        let base = PathBuf::from(argumentos.next().expect("carpeta"));
        if papel == GUARDAR {
            guardar_sin_parar(&base);
        }
        hacer_de_app(&papel, &base);
        return;
    }
    al_salir_no_queda_nadie();
    println!("test al_salir_no_queda_nadie ... ok");
    al_salir_sigue_quien_pone_la_version_nueva();
    println!("test al_salir_sigue_quien_pone_la_version_nueva ... ok");
    al_salir_se_guarda_lo_que_estaba_a_medias();
    println!("test al_salir_se_guarda_lo_que_estaba_a_medias ... ok");
    a_la_fuerza_no_se_pierde_lo_guardado();
    println!("test a_la_fuerza_no_se_pierde_lo_guardado ... ok");
    if !std::env::args().any(|a| a == "--ignored" || a == "--include-ignored") {
        println!("con todas las piezas de la app en marcha: pide --ignored");
        return;
    }
    let piezas = PathBuf::from(std::env::var_os("UNDALOAD_PRUEBA_DATOS").expect("piezas"));
    let solo = std::env::var("UNDALOAD_PAPEL").ok();
    for papel in ["ed2k", "video"]
        .into_iter()
        .filter(|p| solo.as_deref().is_none_or(|s| s == *p))
    {
        let base =
            std::env::temp_dir().join(format!("undaload-cierre-{papel}-{}", std::process::id()));
        preparar(papel, &piezas, &base);
        for golpe in [false, true] {
            cerrar_y_mirar(papel, &base, golpe);
        }
        // Tras el cierre forzado se abre igual y se cierra bien.
        cerrar_y_mirar(papel, &base, false);
        std::fs::remove_dir_all(&base).expect("limpiar");
        println!("test {papel} ... ok");
    }
}

/// ⌘Q llega hasta el final sin nada instalado, y se lleva a un programa que nadie más pararía.
fn al_salir_no_queda_nadie() {
    let mut olvidado = Command::new("/bin/sleep").arg("60").spawn().expect("sleep");
    let entorno = Entorno::aislado();
    // Como un análisis a medias: no se puede interrumpir, y no por eso se espera a que acabe.
    entorno
        .asa()
        .spawn_blocking(|| std::thread::sleep(Duration::from_secs(20)));
    let (fin, tarda) = salir_de(entorno, |_, _| {});
    assert_eq!(fin, QuitCleanupStatus::Completed);
    assert!(tarda < Duration::from_secs(3), "tarda {tarda:?}");
    assert_eq!(orden_de(olvidado.id()), None);
    olvidado.wait().expect("fin");
}

/// La app se cierra para cambiarse: quien pone la nueva espera justo a eso, y no puede caer con los demás.
fn al_salir_sigue_quien_pone_la_version_nueva() {
    let nada = std::fs::File::options()
        .write(true)
        .open("/dev/null")
        .expect("nada");
    let dormir = || Ajeno::nuevo(Path::new("/bin/sleep"), &["60".into()], &[], &nada);
    let numero = |a: &Ajeno| u32::try_from(a.grupo()).expect("número");
    let mut quien_la_pone = que_siga(dormir).expect("sleep");
    let mut otro = dormir().expect("sleep");
    let (fin, _) = salir_de(Entorno::aislado(), |_, _| {});
    assert_eq!(fin, QuitCleanupStatus::Completed);
    assert_eq!(orden_de(numero(&otro)), None, "los demás sí se van");
    assert!(
        orden_de(numero(&quien_la_pone)).is_some(),
        "ha caído con la app"
    );
    quien_la_pone.parar(Duration::ZERO);
    otro.parar(Duration::ZERO);
}

/// Datos sin nada, en los que falta decir si se descarga por una VPN: así no sale nada a la red.
fn en_pausa(nombre: &str) -> PathBuf {
    let base =
        std::env::temp_dir().join(format!("undaload-cierre-{nombre}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("datos")).expect("datos");
    Preferencias {
        interfaz: RED_POR_ELEGIR.to_owned(),
        ..Preferencias::default()
    }
    .guardar(&base.join("datos/ajustes.json"))
    .expect("ajustes");
    base
}

fn abrir_en(base: &Path) -> Entorno {
    Entorno::en(&base.join("datos"), &base.join("bajadas")).expect("entorno")
}

fn apuntar(entorno: &Entorno, n: u16) {
    let url = format!("https://ejemplo.org/{n}.bin");
    entorno
        .motores()
        .agregar_directa(&url, Some(&format!("{n}.bin")), None)
        .expect("a la lista");
}

/// Los nombres que tienen a la vez el registro y la lista de las directas.
fn apuntadas(entorno: &Entorno) -> HashSet<String> {
    let motores = entorno.motores();
    let registro = motores.store().listar().expect("registro").into_iter();
    let registro: HashSet<String> = registro.map(|d| d.nombre).collect();
    let lista = entorno.asa().block_on(motores.panorama()).expect("lista");
    let lista = lista.filas.into_iter().map(|t| t.nombre);
    lista.filter(|n| registro.contains(n)).collect()
}

/// Lo que solo aparece si algo se quedó a medio escribir o no se pudo leer.
fn estropicios(carpeta: &Path) -> Vec<PathBuf> {
    let mut hay = Vec::new();
    for entrada in std::fs::read_dir(carpeta).expect("carpeta").flatten() {
        let ruta = entrada.path();
        let nombre = entrada.file_name().to_string_lossy().into_owned();
        if ruta.is_dir() {
            hay.extend(estropicios(&ruta));
        } else if nombre.ends_with(".tmp") || nombre.contains("corrupt") {
            hay.push(ruta);
        }
    }
    hay
}

/// ⌘Q sin dar tiempo a que se guarde solo: la sección, la ventana y la lista entera están al volver, y
/// guardarlo de golpe cabe en lo que se tarda en salir.
fn al_salir_se_guarda_lo_que_estaba_a_medias() {
    let base = en_pausa("guardar");
    let entorno = abrir_en(&base);
    for n in 0..60 {
        apuntar(&entorno, n);
    }
    let (fin, tarda) = salir_de(entorno, |s, tx| {
        s.ir_a(Pantalla::Fuentes);
        let colocacion = WindowPlacement {
            position: (40, 40),
            content_size: (1_800, 1_200),
            scale: 2.0,
            ..WindowPlacement::default()
        };
        disposicion::al_colocar(s, colocacion, tx);
    });
    assert_eq!(fin, QuitCleanupStatus::Completed);
    assert!(tarda < Duration::from_millis(2_300), "tarda {tarda:?}");
    let datos = base.join("datos");
    let ajustes = Preferencias::guardadas(&datos.join("ajustes.json")).expect("ajustes");
    assert_eq!(ajustes.seccion, Pantalla::Fuentes.id());
    assert_eq!(ajustes.interfaz, RED_POR_ELEGIR, "lo demás no cambia");
    assert!(disposicion::Ventana::leer(&datos.join("ventana.json")).is_some());
    let entorno = abrir_en(&base);
    assert_eq!(apuntadas(&entorno).len(), 60);
    drop(entorno);
    assert_eq!(estropicios(&datos), Vec::<PathBuf>::new());
    std::fs::remove_dir_all(&base).expect("limpiar");
}

/// La app muere mientras guarda, cada vez en un momento distinto. Lo que se apuntó sigue ahí, de los ajustes se pierde como
/// mucho el último segundo, y lo que dejó a medias no estorba.
fn a_la_fuerza_no_se_pierde_lo_guardado() {
    let base = en_pausa("golpe");
    let datos = base.join("datos");
    let mut ultimo = 0;
    for vuelta in 0..10_u64 {
        let mut app = Command::new(std::env::current_exe().expect("yo"))
            .args(["--papel", GUARDAR])
            .arg(&base)
            .stdout(Stdio::piped())
            .spawn()
            .expect("app");
        let mut lineas = BufReader::new(app.stdout.take().expect("salida")).lines();
        let numero = |linea: std::io::Result<String>| -> u16 {
            linea.expect("línea").parse().expect("un número")
        };
        let antes = ultimo;
        ultimo = numero(lineas.next().expect("empieza"));
        std::thread::sleep(Duration::from_millis(60 + vuelta * 17));
        app.kill().expect("matar");
        app.wait().expect("fin");
        for linea in lineas {
            ultimo = numero(linea);
        }
        assert!(ultimo > antes, "sigue por donde iba");

        let ajustes = Preferencias::guardadas(&datos.join("ajustes.json")).expect("ajustes");
        assert!(ajustes.puerto >= ultimo, "{} < {ultimo}", ajustes.puerto);
        assert_eq!(ajustes.interfaz, RED_POR_ELEGIR);
        let entorno = abrir_en(&base);
        let hay = apuntadas(&entorno);
        let faltan = |n: &u16| !hay.contains(&format!("{n}.bin"));
        assert_eq!(
            (1..=ultimo).filter(faltan).collect::<Vec<_>>(),
            Vec::<u16>::new()
        );
        drop(entorno);
        assert_eq!(estropicios(&datos), Vec::<PathBuf>::new());
    }
    std::fs::remove_dir_all(&base).expect("limpiar");
}

/// El otro proceso de [`a_la_fuerza_no_se_pierde_lo_guardado`]: cambia los ajustes y la lista sin
/// parar, como quien la usa, y dice cada número cuando hace un segundo que lo cambió.
fn guardar_sin_parar(base: &Path) -> ! {
    let entorno = abrir_en(base);
    let mut suyas = entorno.preferencias();
    // De la vez anterior puede haber más números en la lista que en los ajustes.
    let ya = apuntadas(&entorno);
    let mut cambiados = VecDeque::new();
    loop {
        suyas.puerto += 1;
        if !ya.contains(&format!("{}.bin", suyas.puerto)) {
            apuntar(&entorno, suyas.puerto);
        }
        entorno.guardar(&suyas);
        cambiados.push_back((suyas.puerto, Instant::now()));
        while let Some((n, _)) = cambiados.pop_front_if(|(_, c)| c.elapsed().as_secs() >= 1) {
            println!("{n}");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Pide salir a la app con ese entorno y tras esos cambios, como ⌘Q, y espera a que se cierre.
fn salir_de(
    entorno: Entorno,
    cambios: impl FnOnce(&mut State, &mut Tx),
) -> (QuitCleanupStatus, Duration) {
    let mut app = undaload_ui::app_aislada().headless_runtime((1120.0, 740.0), Env::default());
    app.frame(0.0);
    app.update(move |s, tx| {
        s.preferencias = entorno.preferencias();
        s.entorno = entorno;
        cambios(s, tx);
    });
    let antes = Instant::now();
    app.request_quit(QuitReason::User);
    while app.quit_cleanup_status() == QuitCleanupStatus::Waiting {
        std::thread::sleep(Duration::from_millis(10));
        app.frame(0.01);
    }
    let fin = app.quit_cleanup_status();
    // Rune puede soltar el estado antes de terminar el proceso.
    drop(app);
    (fin, antes.elapsed())
}

fn preparar(papel: &str, piezas: &Path, base: &Path) {
    let _ = std::fs::remove_dir_all(base);
    let datos = base.join("datos");
    std::fs::create_dir_all(&datos).expect("datos");
    let suyas: &[&str] = if papel == "ed2k" {
        &["amule", "significado"]
    } else {
        &[
            "yt-dlp",
            "deno",
            "ffmpeg",
            "reproductor",
            "antivirus",
            "firmas",
        ]
    };
    for pieza in suyas {
        let fin = Command::new("/bin/cp")
            .arg("-cR")
            .arg(piezas.join(pieza))
            .arg(datos.join(pieza))
            .status();
        assert!(fin.expect("cp").success(), "falta {pieza}");
    }
    let preferencias = Preferencias {
        // `amuled` atado a este Mac: en otra dirección, el cortafuegos preguntaría a la persona.
        interfaz: if papel == "ed2k" { "lo0" } else { "" }.to_owned(),
        abrir_puerto: false,
        ..Preferencias::default()
    };
    preferencias
        .guardar(&datos.join("ajustes.json"))
        .expect("ajustes");
}

fn orden_de(pid: u32) -> Option<String> {
    let salida = Command::new("/bin/ps")
        .args(["-o", "stat=,command=", "-p", &pid.to_string()])
        .output()
        .ok()?;
    let texto = String::from_utf8_lossy(&salida.stdout).trim().to_owned();
    let estado = texto.split_whitespace().next()?;
    // Terminado, o recogiéndose ya su memoria.
    (!estado.contains(['Z', 'E'])).then_some(texto)
}

fn abrir(papel: &str, base: &Path) -> (Child, HashSet<u32>, Vec<String>) {
    let mut app = Command::new(std::env::current_exe().expect("yo"))
        .args(["--papel", papel])
        .arg(base)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("app");
    let mut lineas = BufReader::new(app.stdout.take().expect("salida")).lines();
    let mut dicho = Vec::new();
    loop {
        let linea = lineas.next().expect("la app sigue").expect("línea");
        if linea == "LISTO" {
            break;
        }
        println!("  {linea}");
        dicho.push(linea);
    }
    // Lo que diga al cerrarse se lee aparte para no bloquearla.
    std::thread::spawn(move || lineas.map_while(Result::ok).for_each(|l| println!("  {l}")));
    let suyos = descendientes(app.id());
    (app, suyos, dicho)
}

fn cerrar_y_mirar(papel: &str, base: &Path, golpe: bool) {
    let (mut app, suyos, _) = abrir(papel, base);
    let nombres: Vec<String> = suyos.iter().filter_map(|p| orden_de(*p)).collect();
    let hay = |que: &str| nombres.iter().any(|n| n.contains(que));
    let esperados: &[&str] = if papel == "ed2k" {
        &["MacOS/amuled", "amuleapi", "llama-server"]
    } else {
        &[
            "yt-dlp_macos",
            "ffmpeg",
            "--reproductor-aislado",
            "clamscan",
        ]
    };
    for que in esperados {
        assert!(hay(que), "{que} no estaba en marcha: {nombres:#?}");
    }
    let antes = Instant::now();
    if golpe {
        app.kill().expect("matar");
    } else {
        writeln!(app.stdin.as_mut().expect("entrada"), "salir").expect("pedir");
    }
    let fin = app.wait().expect("fin");
    let tarda = antes.elapsed();
    let quedan = || -> Vec<String> { suyos.iter().filter_map(|p| orden_de(*p)).collect() };
    let al_salir = quedan();
    if golpe {
        while !quedan().is_empty() {
            assert!(
                antes.elapsed() < Duration::from_secs(20),
                "siguen en marcha: {:#?}",
                quedan()
            );
            std::thread::sleep(Duration::from_millis(50));
        }
        println!(
            "{papel}, a la fuerza: {} de {} seguían al morir; ninguno a los {:?} ({:.60?})",
            al_salir.len(),
            suyos.len(),
            antes.elapsed(),
            al_salir
        );
    } else {
        println!("{papel}: cerrada en {tarda:?} con {} procesos", suyos.len());
        assert!(fin.success());
        assert!(tarda < Duration::from_secs(3), "tarda {tarda:?}");
        assert!(al_salir.is_empty(), "han quedado: {al_salir:#?}");
    }
}

/// Lo que hace el otro proceso: abrir los datos, ponerlo todo en marcha y salir cuando se lo pidan.
fn hacer_de_app(papel: &str, base: &Path) {
    let entorno = Entorno::en(&base.join("datos"), &base.join("bajadas")).expect("entorno");
    let asincrono = tokio::runtime::Runtime::new().expect("runtime");
    let motores = entorno.motores();
    let _en_marcha: Box<dyn std::any::Any> = if papel == "ed2k" {
        asincrono.block_on(con_ed2k(&motores, &entorno, base));
        Box::new(())
    } else {
        Box::new(asincrono.block_on(con_videos(&motores, base)))
    };
    println!("LISTO");
    let mut orden = String::new();
    std::io::stdin().read_line(&mut orden).expect("orden");

    let (fin, tarda) = salir_de(entorno, |_, _| {});
    println!("{fin:?} en {tarda:?}");
    std::process::exit(0);
}

async fn con_ed2k(motores: &Arc<EngineManager>, entorno: &Entorno, base: &Path) {
    motores.activar_amule(|_| {}).await.expect("amuled");
    let (_, significado) = entorno.modelos();
    let significado = significado.expect("significado");
    significado.preparar(|_| {}).await.expect("modelo");
    significado
        .afinidad("mar", &["océano".to_owned(), "coche".to_owned()])
        .await
        .expect("afinidad");
    let mio = base.join("mio.bin");
    if !mio.exists() {
        std::fs::write(&mio, vec![7; 30_000_000]).expect("archivo");
        motores
            .compartir(&mio, Default::default())
            .await
            .expect("compartir");
    }
    // Unos cuantos a medias, para que `amuled` tenga algo que guardar.
    let enlace = |i: usize| {
        let hash = format!(
            "{:032x}",
            0x31d6_cfe0_d16a_e931_b73c_59d7_e0c0_89c0_u128 + i as u128
        );
        format!(
            "ed2k://|file|undaload-prueba-{i}.bin|{}|{hash}|/",
            700_000_000 + i
        )
    };
    let suyos = |filas: &[undaload_engines::Transferencia]| {
        let es = |f: &&undaload_engines::Transferencia| f.motor == EngineKind::Amule;
        filas.iter().filter(es).count()
    };
    let hay = suyos(&motores.panorama().await.expect("panorama").filas);
    println!("al abrir, {hay} descargas de eD2k");
    if base.join("con-ed2k").exists() {
        assert_eq!(hay, DE_ED2K, "se ha perdido alguna");
    } else {
        for i in 0..DE_ED2K {
            motores.agregar(&enlace(i), None).await.expect("ed2k");
        }
        std::fs::write(base.join("con-ed2k"), b"").expect("marca");
        let limite = Instant::now() + Duration::from_secs(10);
        while suyos(&motores.panorama().await.expect("panorama").filas) < DE_ED2K {
            assert!(Instant::now() < limite, "no entran");
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }
    // Al reabrir, el torrent sigue ahí, entero y en su puerto.
    let limite = Instant::now() + Duration::from_secs(20);
    loop {
        let filas = motores.panorama().await.expect("panorama").filas;
        if filas
            .iter()
            .any(|f| f.motor == EngineKind::Rqbit && f.estado == EstadoDescarga::Completada)
        {
            break;
        }
        assert!(Instant::now() < limite, "el torrent no vuelve: {filas:?}");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

async fn con_videos(motores: &Arc<EngineManager>, base: &Path) -> impl std::any::Any {
    motores.limites(LIMITE, None);
    let ya = motores.store().listar().expect("registro");
    let progreso = |motor: EngineKind| {
        let motores = motores.clone();
        async move {
            let filas = motores.panorama().await.expect("panorama").filas;
            filas
                .into_iter()
                .find(|f| f.motor == motor && f.nombre != "Largo")
                .map(|f| (f.estado, f.progreso))
        }
    };
    if ya.is_empty() {
        motores
            .agregar_directa(PELICULA, None, None)
            .expect("directa");
        motores
            .agregar_video(
                CORTO,
                Some("Corto"),
                Calidad::P720,
                &undaload_engines::video::Opciones::default(),
                None,
                None,
            )
            .expect("vídeo");
    } else {
        for motor in [EngineKind::Directa, EngineKind::Video] {
            let (estado, hecho) = progreso(motor).await.expect("sigue en la lista");
            println!("al abrir, {motor:?}: {estado:?} al {hecho:.2} %");
            assert!(
                matches!(estado, EstadoDescarga::EnCola | EstadoDescarga::Descargando),
                "{motor:?} no sigue sola: {estado:?}"
            );
            assert!(hecho > 0.0, "{motor:?} empieza de cero");
        }
    }
    let largo = base.join("largo.mp4");
    let ffmpeg = base.join("datos/ffmpeg/ffmpeg");
    if !largo.exists() {
        let hecho = Command::new(&ffmpeg)
            .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i"])
            .arg("testsrc2=duration=900:size=320x180:rate=10")
            .args(["-c:v", "h264_videotoolbox", "-b:v", "300k"])
            .arg(&largo)
            .status();
        assert!(hecho.expect("ffmpeg").success());
    }
    let id = largo.display().to_string();
    motores
        .store()
        .alta(&Descarga {
            infohash: id.clone(),
            nombre: "Largo".into(),
            motor: EngineKind::Directa,
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: None,
            ruta: Some(id.clone()),
        })
        .expect("alta");
    let emision = motores.emitir(&id, 0).await.expect("emite");
    let encargo = Encargo {
        imagen: Some(Flujo {
            numero: 0,
            // Se da por uno que hay que recodificar.
            codec: "av1".into(),
            perfil: None,
            luz: None,
        }),
        duracion: Some(900.0),
        ..Encargo::default()
    };
    let gestor = undaload_engines::componentes::GestorComponentes::nuevo(base.join("datos"));
    let tele = para_tele::preparar(&emision.origen(), &encargo, Some(&gestor), &|_, _| {})
        .await
        .expect("para la tele");
    let lanzador = Lanzador {
        programa: std::env::current_exe().expect("yo"),
        biblioteca: gestor.biblioteca_mpv().expect("mpv"),
        mudo: true,
        muestra: false,
    };
    let visor =
        Reproductor::arrancar(&lanzador, emision.puerto(), |_| {}, None).expect("reproductor");
    // Un archivo grande: el análisis dura más que la prueba.
    let grande = base.join("grande.bin");
    std::fs::File::create(&grande)
        .and_then(|f| f.set_len(1_900_000_000))
        .expect("grande");
    let clamscan = base.join("datos/antivirus");
    let clamscan = buscar(&clamscan, "clamscan").expect("clamscan");
    let firmas = base.join("datos/firmas");
    tokio::task::spawn_blocking(move || {
        let _ = EscaneoClamscan::nueva(clamscan.to_string_lossy())
            .con_base(&firmas)
            .escanear(&grande);
    });
    let limite = Instant::now() + Duration::from_secs(90);
    for motor in [EngineKind::Directa, EngineKind::Video] {
        loop {
            let ahora = progreso(motor).await;
            if matches!(ahora, Some((EstadoDescarga::Descargando, p)) if p > 0.2) {
                break;
            }
            assert!(Instant::now() < limite, "{motor:?} no baja: {ahora:?}");
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }
    (emision, tele, visor)
}

fn buscar(carpeta: &Path, nombre: &str) -> Option<PathBuf> {
    for entrada in std::fs::read_dir(carpeta).ok()?.flatten() {
        let ruta = entrada.path();
        if ruta.is_dir() {
            if let Some(hallado) = buscar(&ruta, nombre) {
                return Some(hallado);
            }
        } else if entrada.file_name() == nombre {
            return Some(ruta);
        }
    }
    None
}
