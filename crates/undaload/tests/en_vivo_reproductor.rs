//! El recorrido completo, en vivo: la app sin ventana, un torrent a medio bajar y el reproductor de
//! verdad; y todo el camino hasta la tele menos la tele, con macOS haciendo de ella.
//!
//! Va sin el armazón de pruebas: `AVPlayer` avisa por el hilo principal, y el proceso que
//! decodifica es este mismo programa con un argumento. Se lanza como las demás en vivo:
//!
//! ```sh
//! UNDALOAD_PRUEBA_DATOS=/tmp/x cargo test -p undaload --test en_vivo_reproductor -- --ignored
//! ```
//!
//! Con `flotante` al final, solo la de la ventana pequeña; con `enlinea`, solo la de ver una
//! publicación sin descargarla, y con su dirección en `UNDALOAD_SEGUIR`, solo la de seguirla o, con segundos en
//! `UNDALOAD_SALTOS`, lo que tarda cada salto; con `apple`,
//! solo la de lo que se envía a las teles de Apple; con `servidor`, solo la de ver algo de un servidor de casa.

use undaload_encierro as _;

mod comun;
#[path = "../../undaload-engines/src/servidores/de_mentira.rs"]
mod de_mentira;
#[path = "comun/emision.rs"]
mod emision;

use std::num::NonZeroU32;
use std::time::{Duration, Instant};

use comun::{Datos, MKV, MP4};
use de_mentira::{CONTRASENA, DeMentira, Dialecto, ID, USUARIO, pelicula};
use emision::emitir;
use rune::tooling::{HeadlessStepper, HeadlessStepperConfig};
use rune::{App, Env, QuitCleanupStatus, QuitReason, Runtime};
use rune_objc::cf::CFRunLoop;
use undaload_engines::componentes::{Componente, EstadoComponente, GestorComponentes};
use undaload_engines::detalle::Archivo;
use undaload_engines::manager::EngineManager;
use undaload_engines::para_tele::{self, Encargo, Flujo, Subtitulos};
use undaload_engines::store::Store;
use undaload_reproductor::Tipo;
use undaload_reproductor::centro::{Centro, Puesto};
use undaload_reproductor::tele::Jugador;
use undaload_ui::continuar;
use undaload_ui::reproduccion::{self, Clase, Fase, Publicacion, Viendo, previa};
use undaload_ui::runtime::Entorno;
use undaload_ui::state::{Dialogo, State};

/// «Sintel», de Blender: 129 MB de vídeo y subtítulos en nueve idiomas.
const SINTEL: &str = "https://webtorrent.io/torrents/sintel.torrent";

fn main() {
    if let Some(codigo) = undaload_reproductor::atender() {
        std::process::exit(codigo);
    }
    if !std::env::args().any(|a| a == "--ignored" || a == "--include-ignored") {
        println!("en vivo: instala mpv y ffmpeg y baja vídeos de Blender; pide --ignored");
        return;
    }
    if std::env::args().any(|a| a == "apple") {
        let datos = Datos::preparar();
        let asincrono = tokio::runtime::Runtime::new().expect("runtime");
        asincrono.block_on(lo_que_se_envia_se_puede_ver(&datos));
        println!("test lo_que_se_envia_se_puede_ver ... ok");
        return;
    }
    if std::env::args().any(|a| a == "servidor") {
        let datos = Datos::preparar();
        let asincrono = tokio::runtime::Runtime::new().expect("runtime");
        lo_de_un_servidor_se_ve_tal_cual(&datos, &asincrono);
        println!("test lo_de_un_servidor_se_ve_tal_cual ... ok");
        return;
    }
    el_centro_de_control_lo_cuenta_y_se_vacia();
    println!("test el_centro_de_control_lo_cuenta_y_se_vacia ... ok");
    // Solo esa, que no baja nada.
    if std::env::args().any(|a| a == "centro") {
        return;
    }
    let datos = Datos::preparar();
    let asincrono = tokio::runtime::Runtime::new().expect("runtime");
    let solo_en_linea = std::env::args().any(|a| a == "enlinea");
    if let (Ok(pagina), true) = (std::env::var("UNDALOAD_SEGUIR"), solo_en_linea) {
        una_publicacion_se_sigue_tras_reabrir(&datos, &pagina);
        println!("test una_publicacion_se_sigue_tras_reabrir ... ok");
        return;
    }
    las_publicaciones_se_ven_sin_descargarlas(&datos, &asincrono);
    println!("test las_publicaciones_se_ven_sin_descargarlas ... ok");
    if solo_en_linea {
        return;
    }
    el_flotante_no_corta_el_video(&datos, &asincrono);
    println!("test el_flotante_no_corta_el_video ... ok");
    // Solo esa, que no baja más que un tráiler.
    if std::env::args().any(|a| a == "flotante") {
        return;
    }
    un_torrent_se_ve_mientras_baja(&datos, &asincrono);
    println!("test un_torrent_se_ve_mientras_baja ... ok");
    asincrono.block_on(lo_que_se_envia_se_puede_ver(&datos));
    println!("test lo_que_se_envia_se_puede_ver ... ok");
}

/// Hace latir la app hasta que se cumpla `que`.
fn hasta(
    app: &mut HeadlessStepper<State>,
    segundos: u64,
    nombre: &str,
    que: impl Fn(&Viendo) -> bool,
) {
    let limite = Instant::now() + Duration::from_secs(segundos);
    loop {
        app.update(|_, tx| tx.request_poll());
        app.step_frame().expect("fotograma");
        let v = app.state().viendo.as_ref().expect("sigue abierto");
        if let Fase::Fallo(motivo) = &v.fase {
            panic!("esperando «{nombre}»: {motivo}");
        }
        if que(v) {
            return;
        }
        assert!(
            Instant::now() < limite,
            "no llega «{nombre}»: {:?} {:.1}",
            v.fase,
            v.ahora()
        );
        std::thread::sleep(Duration::from_millis(15));
    }
}

/// Cuánto brilla de media el centro de lo que enseña la ventana, de 0 a 255.
fn brillo(app: &mut HeadlessStepper<State>, guardar: &str, datos: &Datos) -> f64 {
    let cuadro = app.read_rgba_buffer().expect("se lee");
    std::fs::write(datos.0.join(guardar), &cuadro.bytes).expect("se guarda");
    let (ancho, alto) = (cuadro.width as usize, cuadro.height as usize);
    let centro = (alto / 3..alto / 2).flat_map(|y| (ancho / 4..3 * ancho / 4).map(move |x| (x, y)));
    let (mut suma, mut cuantos) = (0.0, 0.0);
    for (x, y) in centro {
        let i = (y * ancho + x) * 4;
        suma += cuadro.bytes[i..i + 3]
            .iter()
            .map(|c| f64::from(*c))
            .sum::<f64>()
            / 3.0;
        cuantos += 1.0;
    }
    suma / cuantos
}

/// Lo que macOS dice que hay puesto: título, segundo y estado.
fn en_el_centro() -> (Option<String>, Option<f64>, usize) {
    use rune_objc::foundation::NSString;
    use rune_objc::{AnyObject, class, msg_send};
    // SAFETY: son mensajes de MPNowPlayingInfoCenter y NSDictionary, con el marco ya cargado; a un
    // diccionario nulo se le puede preguntar y contesta nulo.
    unsafe {
        let centro: *mut AnyObject = msg_send![class!(MPNowPlayingInfoCenter), defaultCenter];
        let datos: *mut AnyObject = msg_send![centro, nowPlayingInfo];
        let valor = |clave: &str| -> *mut AnyObject {
            let clave = NSString::from_str(clave);
            msg_send![datos, objectForKey: clave.as_objc_ptr()]
        };
        let titulo = NSString::retain_ptr(valor("title").cast_const());
        let segundo = valor("MPNowPlayingInfoPropertyElapsedPlaybackTime");
        let segundo = (!segundo.is_null()).then(|| msg_send![segundo, doubleValue]);
        (
            titulo.map(|t| t.to_string()),
            segundo,
            msg_send![centro, playbackState],
        )
    }
}

/// Lo que macOS dice de una canción: de quién es, su disco, y si la carátula da una imagen al pedírsela.
fn de_la_cancion() -> (Option<String>, Option<String>, bool) {
    use rune_objc::foundation::NSString;
    use rune_objc::{AnyObject, CGSize, class, msg_send};
    // SAFETY: como en `en_el_centro`; a una carátula nula se le puede pedir la imagen y contesta nulo.
    unsafe {
        let centro: *mut AnyObject = msg_send![class!(MPNowPlayingInfoCenter), defaultCenter];
        let datos: *mut AnyObject = msg_send![centro, nowPlayingInfo];
        let valor = |clave: &str| -> *mut AnyObject {
            let clave = NSString::from_str(clave);
            msg_send![datos, objectForKey: clave.as_objc_ptr()]
        };
        let texto =
            |clave: &str| NSString::retain_ptr(valor(clave).cast_const()).map(|t| t.to_string());
        let lado = CGSize {
            width: 100.0,
            height: 100.0,
        };
        let imagen: *mut AnyObject = msg_send![valor("artwork"), imageWithSize: lado];
        (texto("artist"), texto("albumTitle"), !imagen.is_null())
    }
}

/// Con el Centro de control de este Mac: lo que suene en otra app sigue siendo suyo al acabar.
fn el_centro_de_control_lo_cuenta_y_se_vacia() {
    let centro = Centro::nuevo(|_| {}).expect("este Mac lo ofrece");
    let mut puesto = Puesto {
        titulo: "Sintel".into(),
        duracion: Some(888.0),
        segundo: 42.0,
        en_marcha: true,
        ..Puesto::default()
    };
    centro.contar(&puesto);
    assert_eq!(en_el_centro(), (Some("Sintel".into()), Some(42.0), 1));
    // Una canción, con todo lo que se dice de ella y una carátula que ha escrito la app.
    let caratula = std::env::temp_dir().join(format!("undaload-centro-{}.jpg", std::process::id()));
    let gris = rune::encode_jpeg_rgb8(8, 8, &[128; 8 * 8 * 3], 90).expect("jpeg");
    std::fs::write(&caratula, gris).expect("escribir");
    centro.contar(&Puesto {
        artista: Some("Claude Debussy".into()),
        album: Some("Suite Bergamasque".into()),
        caratula: Some(caratula.clone()),
        de_audio: true,
        con_anterior: true,
        ..puesto.clone()
    });
    assert_eq!(
        de_la_cancion(),
        (
            Some("Claude Debussy".into()),
            Some("Suite Bergamasque".into()),
            true
        )
    );
    std::fs::remove_file(&caratula).expect("borrar");
    puesto.en_marcha = false;
    centro.contar(&puesto);
    assert_eq!(en_el_centro().2, 2, "en pausa");
    drop(centro);
    assert_eq!(en_el_centro(), (None, None, 3), "no queda nada puesto");
}

/// Espera a que se cumpla `que` mientras se ve; si el reproductor falla, devuelve el motivo.
fn hasta_ver(
    app: &mut HeadlessStepper<State>,
    segundos: u64,
    que: impl Fn(&Viendo) -> bool,
) -> Result<(), String> {
    let limite = Instant::now() + Duration::from_secs(segundos);
    loop {
        app.update(|_, tx| tx.request_poll());
        app.step_frame().expect("fotograma");
        let Some(v) = app.state().viendo.as_ref() else {
            return Err("se ha cerrado".into());
        };
        if let Fase::Fallo(motivo) = &v.fase {
            return Err(motivo.clone());
        }
        if que(v) {
            return Ok(());
        }
        if Instant::now() > limite {
            return Err(format!(
                "no llega: {:?} por el segundo {:.1}",
                v.fase,
                v.ahora()
            ));
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

/// Lo que escribe `yt-dlp`, troceado y servido: tiene que verse y empezar por el principio, también
/// al volver a abrir lo que ya se vio entero.
///
/// Las páginas, en `UNDALOAD_PUBLICACIONES` separadas por espacios, y en `UNDALOAD_CORTA` la que se ve
/// hasta el final. De ellas solo se escribe el servidor: de las de adultos no queda ni el título.
fn las_publicaciones_se_ven_sin_descargarlas(datos: &Datos, asincrono: &tokio::runtime::Runtime) {
    const PAGINA: &str = "https://www.youtube.com/watch?v=aqz-KE-bpKQ";
    // «The Builder», de Kevin MacLeod (CC BY): dos minutos.
    const CORTA: &str = "https://soundcloud.com/kevin-9-1/the-builder";
    let dadas = std::env::var("UNDALOAD_PUBLICACIONES").unwrap_or_else(|_| PAGINA.to_owned());
    let corta = std::env::var("UNDALOAD_CORTA").unwrap_or_else(|_| CORTA.to_owned());
    let gestor = GestorComponentes::nuevo(&datos.0).solo_en_carpeta(true);
    asincrono
        .block_on(gestor.reparar(Componente::Reproductor, &|_, _| {}))
        .expect("instala mpv");
    let _ = std::fs::remove_file(datos.0.join("undaload.db"));
    let entorno = Entorno::en(&datos.0, &datos.0.join("bajadas")).expect("entorno");
    let videos = entorno.motores().videos().expect("vídeos");
    // La primera vez instala lo que hace falta para leer la página.
    asincrono
        .block_on(videos.mirar(dadas.split_whitespace().next().unwrap_or(PAGINA)))
        .expect("lee la página");

    let config = HeadlessStepperConfig {
        size: Some((1120.0, 740.0)),
        scale: 2.0,
        dark: true,
        ..HeadlessStepperConfig::default()
    };
    let mut app = App::new(undaload_ui::app_spec_aislada())
        .headless_stepper(config)
        .expect("app");
    app.update(move |s, _| {
        s.entorno = entorno;
        s.preferencias.volumen = 0.0;
    });
    let servidor = |pagina: &str| pagina.split('/').nth(2).unwrap_or_default().to_owned();
    let abrir = |app: &mut HeadlessStepper<State>, pagina: &str| {
        let pagina = pagina.to_owned();
        app.update(move |s, _| reproduccion::ver_en_linea(s, publicacion(pagina)));
    };
    let cerrar = |app: &mut HeadlessStepper<State>| {
        app.update(|s, _| reproduccion::cerrar(s));
        app.step_frame().expect("fotograma");
        std::thread::sleep(Duration::from_millis(500));
        assert!(!hay_auxiliares(), "el proceso se va al cerrar");
    };

    let mut fallos = Vec::new();
    for pagina in dadas.split_whitespace() {
        let antes = Instant::now();
        abrir(&mut app, pagina);
        match hasta_ver(&mut app, 180, |v| v.ahora() > 2.0) {
            Ok(()) => {
                let v = app.state().viendo.as_ref().expect("abierto");
                let desde_el_principio = v.ahora() < 30.0;
                println!(
                    "{}: se ve a los {:.1} s de pedirlo, por el segundo {:.1}, {}",
                    servidor(pagina),
                    antes.elapsed().as_secs_f64(),
                    v.ahora(),
                    if v.con_imagen() {
                        "con imagen"
                    } else {
                        "solo sonido"
                    },
                );
                if !desde_el_principio {
                    fallos.push(format!("{}: no empieza por el principio", servidor(pagina)));
                }
            }
            Err(motivo) => {
                println!("{}: FALLO {motivo}", servidor(pagina));
                fallos.push(format!("{}: {motivo}", servidor(pagina)));
            }
        }
        cerrar(&mut app);
    }

    abrir(&mut app, &corta);
    hasta_ver(&mut app, 600, |v| v.acabado).expect("se ve hasta el final");
    let final_ = app.state().viendo.as_ref().expect("abierto").ahora();
    println!("{}: acaba en el segundo {final_:.1}", servidor(&corta));
    // Sin cerrar, el botón de seguir la pone otra vez desde el principio.
    app.update(|s, _| reproduccion::alternar_pausa(s));
    hasta_ver(&mut app, 30, |v| {
        !v.acabado && v.ahora() > 1.0 && v.ahora() < 20.0
    })
    .expect("vuelve a empezar sin cerrar");
    println!("vuelve a empezar sin cerrar");
    cerrar(&mut app);
    // Cerrada y pedida otra vez.
    abrir(&mut app, &corta);
    hasta_ver(&mut app, 180, |v| !v.acabado && v.ahora() > 2.0).expect("se vuelve a abrir");
    let ahora = app.state().viendo.as_ref().expect("abierto").ahora();
    println!("la ya vista se abre otra vez por el segundo {ahora:.1}");
    assert!(ahora < 30.0, "empieza por el principio");
    cerrar(&mut app);
    assert!(fallos.is_empty(), "{fallos:?}");
    drop(app);
    // Tras varias seguidas, YouTube pide demostrar que no se es un robot: se puede dar otra.
    let otra = std::env::var("UNDALOAD_SEGUIR").unwrap_or_else(|_| PAGINA.to_owned());
    una_publicacion_se_sigue_tras_reabrir(datos, &otra);
}

fn publicacion(pagina: String) -> Publicacion {
    Publicacion {
        pagina,
        titulo: "Publicación".to_owned(),
        de_audio: false,
        duracion: Some(635.0),
        adulta: false,
        directo: None,
        episodio: false,
    }
}

/// Se deja más allá del primer minuto, se cierra la app y desde la tarjeta sigue ahí, aunque aún no haya
/// llegado hasta ese segundo.
fn una_publicacion_se_sigue_tras_reabrir(datos: &Datos, pagina: &str) {
    const DONDE: f64 = 150.0;
    // La web de mentira es de este Mac.
    if pagina.starts_with("http://127.0.0.1") {
        undaload_sistema::desarrollo::admitir_servidores_de_aqui();
    }
    let _ = std::fs::remove_file(datos.0.join("undaload.db"));
    let arrancar = || {
        let entorno = Entorno::en(&datos.0, &datos.0.join("bajadas")).expect("entorno");
        let mut app = App::new(undaload_ui::app_spec_aislada())
            .headless_stepper(HeadlessStepperConfig {
                size: Some((1120.0, 740.0)),
                scale: 2.0,
                dark: true,
                ..HeadlessStepperConfig::default()
            })
            .expect("app");
        app.update(move |s, _| {
            s.entorno = entorno;
            s.preferencias.volumen = 0.0;
            s.preferencias.caratulas = false;
            s.entorno.guardar_ya(&s.preferencias).expect("ajustes");
            s.componentes
                .insert(Componente::Reproductor, EstadoComponente::Listo);
            continuar::empezar_en_vivo(s);
        });
        app
    };
    let apagar = |mut app: HeadlessStepper<State>| {
        app.update(|s, _| {
            let vieja = std::mem::take(s);
            vieja.entorno.cierre()();
        });
    };
    let mut app = arrancar();
    let pedida = pagina.to_owned();
    app.update(move |s, _| reproduccion::ver_en_linea(s, publicacion(pedida)));
    hasta_ver(&mut app, 180, |v| v.ahora() > 1.0).expect("empieza");
    if let Ok(saltos) = std::env::var("UNDALOAD_SALTOS") {
        for donde in saltos.split_whitespace().filter_map(|d| d.parse().ok()) {
            app.update(move |s, _| reproduccion::ir_a(s, donde, true));
            let antes = Instant::now();
            hasta_ver(&mut app, 60, Viendo::saltando).expect("salta");
            hasta_ver(&mut app, 60, |v| !v.saltando()).expect("se ve");
            println!("al {donde}: {:.2} s", antes.elapsed().as_secs_f64());
            // Un rato viéndolo, como quien lo busca.
            let limite = Instant::now() + Duration::from_secs(3);
            let _ = hasta_ver(&mut app, 4, |_| Instant::now() > limite);
        }
        apagar(app);
        return;
    }
    app.update(|s, _| reproduccion::ir_a(s, DONDE, true));
    let antes = Instant::now();
    hasta_ver(&mut app, 180, |v| v.ahora() > DONDE + 1.0).expect("llega");
    println!("salta al segundo {DONDE} en {:?}", antes.elapsed());

    // La vista previa, de lo que ya ha llegado.
    app.update(|s, tx| previa::senalar(s, Some(60.0), 100.0, tx));
    hasta_ver(&mut app, 15, |v| v.previa.imagen().is_some()).expect("vista previa");
    app.update(|s, tx| previa::senalar(s, None, 0.0, tx));

    let dejado = app.state().viendo.as_ref().expect("abierto").ahora();
    app.update(reproduccion::al_salir);
    apagar(app);

    let mut app = arrancar();
    let limite = Instant::now() + Duration::from_secs(20);
    let tarjeta = loop {
        app.update(|_, tx| tx.request_poll());
        app.step_frame().expect("fotograma");
        let lista = app.state().continuar.tarjetas.first().cloned();
        let con_imagen = |t: &continuar::Tarjeta| app.state().caratulas.de(&t.imagen).is_some();
        if let Some(t) = lista.filter(con_imagen) {
            break t;
        }
        assert!(Instant::now() < limite, "no sale la tarjeta con su imagen");
        std::thread::sleep(Duration::from_millis(15));
    };
    println!("la tarjeta: {}", tarjeta.dicha());
    let antes = Instant::now();
    app.update(move |s, _| continuar::abrir(s, &tarjeta.obra));
    hasta_ver(&mut app, 180, |v| v.ahora() > dejado + 1.0).expect("sigue");
    let v = app.state().viendo.as_ref().expect("abierto");
    println!(
        "dejada en {dejado:.1}, sigue en {:.1} a los {:?}",
        v.ahora(),
        antes.elapsed()
    );
    assert!(v.ahora() < dejado + 5.0 && !v.pausa);
    app.update(|s, _| {
        reproduccion::cerrar(s);
        continuar::vaciar(s);
    });
    apagar(app);
    let app = arrancar();
    let obras = app
        .state()
        .entorno
        .motores()
        .store()
        .miradas()
        .expect("lee");
    assert!(
        obras.is_empty(),
        "vaciada, no queda ni la página: {obras:?}"
    );
    apagar(app);
}

fn un_torrent_se_ve_mientras_baja(datos: &Datos, asincrono: &tokio::runtime::Runtime) {
    let gestor = GestorComponentes::nuevo(&datos.0).solo_en_carpeta(true);
    asincrono
        .block_on(gestor.reparar(Componente::Reproductor, &|_, _| {}))
        .expect("instala mpv");
    let torrent = datos.0.join("sintel.torrent");
    if !torrent.exists() {
        comun::bajar(SINTEL, &torrent);
    }
    let bajadas = datos.0.join("bajadas");
    let _ = std::fs::remove_dir_all(&bajadas);
    let _ = std::fs::remove_dir_all(datos.0.join("sesion"));
    let _ = std::fs::remove_file(datos.0.join("undaload.db"));
    let entorno = Entorno::en(&datos.0, &bajadas).expect("entorno");
    let motores = entorno.motores();
    // Despacio, para que al empezar a verlo falte casi todo.
    motores.limites(NonZeroU32::new(4 << 20), NonZeroU32::new(64 << 10));
    let (id, detalle) = asincrono.block_on(async {
        let id = motores.agregar_archivo(&torrent).await.expect("se añade");
        let detalle = motores.detalle(&id).await.expect("detalle");
        (id, detalle)
    });
    let video = detalle
        .archivos
        .iter()
        .find(|a| a.ruta.extension().is_some_and(|e| e == "mp4"))
        .expect("vídeo")
        .indice;

    let config = HeadlessStepperConfig {
        size: Some((1120.0, 740.0)),
        scale: 2.0,
        dark: true,
        ..HeadlessStepperConfig::default()
    };
    let mut app = App::new(undaload_ui::app_spec_aislada())
        .on_key_capture(reproduccion::tecla)
        .headless_stepper(config)
        .expect("app");
    app.update(move |s, _| {
        s.entorno = entorno;
        s.descarga_abierta = Some(id);
        s.detalle = Some(Ok(detalle));
        s.componentes
            .insert(Componente::Reproductor, EstadoComponente::Listo);
        s.preferencias.volumen = 0.0;
    });
    let antes = Instant::now();
    app.update(move |s, _| reproduccion::ver(s, video));
    hasta(&mut app, 60, "que empiece", |v| v.ahora() > 1.0);
    println!("Sintel se ve a los {:?} de pedirlo", antes.elapsed());

    let bajado = |app: &HeadlessStepper<State>| {
        let id = app.state().descarga_abierta.clone().expect("abierta");
        let motores = app.state().entorno.motores();
        let d = asincrono.block_on(motores.detalle(&id)).expect("detalle");
        let a = d
            .archivos
            .into_iter()
            .find(|a| a.indice == video)
            .expect("vídeo");
        a.bajado as f64 / a.tamano as f64
    };
    let parte = bajado(&app);
    println!("con el {:.0} % bajado", parte * 100.0);
    assert!(parte < 0.9, "tenía que estar bajando todavía");
    hasta(&mut app, 30, "los subtítulos", |v| {
        v.de(Tipo::Subtitulos).count() == 9
    });
    let v = app.state().viendo.as_ref().expect("abierto");
    let primera = v.de(Tipo::Subtitulos).next().expect("hay");
    assert_eq!(
        primera.idioma.as_deref(),
        Some("es"),
        "los españoles, primero"
    );
    assert_eq!(primera.titulo, None, "y no se llaman «es.srt»");
    let dura = v.duracion.expect("duración");
    assert!((880.0..900.0).contains(&dura), "{dura}");
    let espanol = v
        .de(Tipo::Subtitulos)
        .find(|p| p.idioma.as_deref() == Some("es"))
        .expect("en español")
        .id;

    // La vista previa solo enseña lo que ya ha bajado, y no le quita piezas a lo que se ve.
    let que_hay = |app: &HeadlessStepper<State>, hay: bool| {
        let v = app.state().viendo.as_ref().expect("abierto");
        let motores = app.state().entorno.motores();
        // Lo bajado se busca desde el principio, y lo que falta, desde el final.
        (3..98)
            .map(|n| f64::from(if hay { n } else { 100 - n }) / 100.0)
            .find(|p| motores.hay_en(&v.id, v.indice, *p) == hay)
            .map(|p| p * dura)
    };
    let ahora =
        |app: &HeadlessStepper<State>| app.state().viendo.as_ref().expect("abierto").ahora();
    for hay in [true, false] {
        let limite = Instant::now() + Duration::from_secs(60);
        let segundo = loop {
            if let Some(segundo) = que_hay(&app, hay) {
                break segundo;
            }
            assert!(Instant::now() < limite, "ningún trozo así");
            hasta(&mut app, 5, "que siga", |_| true);
            std::thread::sleep(Duration::from_millis(200));
        };
        let (antes, desde) = (ahora(&app), Instant::now());
        app.update(move |s, tx| previa::senalar(s, Some(segundo), 100.0, tx));
        if hay {
            hasta(&mut app, 15, "la vista previa", |v| {
                v.previa.imagen().is_some()
            });
            println!("vista previa de lo bajado en {:?}", desde.elapsed());
        }
        while desde.elapsed() < Duration::from_secs(3) {
            hasta(&mut app, 5, "que siga", |v| {
                hay || v.previa.imagen().is_none()
            });
        }
        let visto = ahora(&app) - antes;
        assert!(visto > 2.4, "se ha parado señalando: {visto} de 3");
        let v = app.state().viendo.as_ref().expect("abierto");
        assert!(v.previa.senalado.is_some(), "el tiempo se dice siempre");
        app.update(|s, tx| previa::senalar(s, None, 0.0, tx));
    }

    // A un sitio que aún no ha bajado: se pide ese trozo antes que lo demás.
    app.update(move |s, _| {
        reproduccion::elegir_pista(s, Tipo::Subtitulos, Some(espanol));
        reproduccion::ir_a(s, 107.0, true);
    });
    let antes = Instant::now();
    hasta(&mut app, 60, "el salto", |v| {
        v.ahora() > 108.5 && v.ahora() < 130.0
    });
    println!("salto a lo que faltaba en {:?}", antes.elapsed());
    assert!(
        app.state()
            .viendo
            .as_ref()
            .is_some_and(|v| v.de(Tipo::Subtitulos).any(|p| p.puesta && p.id == espanol))
    );
    let luz = brillo(&mut app, "visto-2240x1480.rgba", datos);
    println!("brillo del centro: {luz:.0}");
    assert!(luz > 8.0, "la imagen no llega a la ventana");

    // Un subtítulo que alguien deja al lado mientras se ve se pone solo, y si cambia se relee.
    app.update(|s, _| reproduccion::elegir_pista(s, Tipo::Subtitulos, None));
    hasta(&mut app, 10, "sin subtítulos", |v| !v.con_subtitulos());
    let carpeta = bajadas.join("Sintel");
    let suelto = carpeta.join("Sintel.gl.srt");
    std::fs::write(&suelto, "1\n00:01:40,000 --> 00:10:00,000\nOla\n").expect("suelto");
    let antes = Instant::now();
    let en_gallego = |v: &Viendo| {
        v.de(Tipo::Subtitulos)
            .find(|p| p.puesta && p.idioma.as_deref() == Some("gl"))
            .map(|p| p.id)
    };
    hasta(&mut app, 20, "el que llega", |v| en_gallego(v).is_some());
    println!("el que llega se pone en {:?}", antes.elapsed());
    std::fs::write(&suelto, "1\n00:01:40,000 --> 00:10:00,000\nOla de novo\n").expect("cambia");
    hasta(&mut app, 20, "el que cambia", |v| {
        v.letrero() == Some("Subtítulos recargados")
    });
    hasta(&mut app, 10, "y sigue puesto", |v| en_gallego(v).is_some());

    // Se cierra y se vuelve a abrir: ofrece seguir por ahí, quieto en ese segundo.
    let segundo = app.state().viendo.as_ref().expect("abierto").ahora();
    app.update(|s, _| {
        reproduccion::mover_subtitulos(s, 0.5);
        reproduccion::cerrar(s);
        // Como si la app se hubiera cerrado: solo queda lo que hay en la base.
        std::thread::sleep(Duration::from_millis(300));
        s.por_donde_iba.clear();
    });
    // Esta vez, con «Ver» y la ficha cerrada: el motor dice qué trae y se abre lo último visto.
    app.update(|s, _| {
        let id = s.descarga_abierta.take().expect("abierta");
        s.detalle = None;
        let motores = s.entorno.motores();
        s.registro = motores.store().listar().expect("registro");
        let (clases, dentro, _) = undaload_ui::continuar::que_traen(
            &motores,
            &s.registro,
            &mut undaload_ui::continuar::Mirados::default(),
        );
        s.para_ver = clases;
        assert!(dentro.contains_key(&id));
        assert_eq!(s.para_ver.get(&id), Some(&Clase::Video));
        reproduccion::ver_descarga(s, &id, false);
    });
    let limite = Instant::now() + Duration::from_secs(10);
    while app.state().viendo.is_none() {
        assert!(Instant::now() < limite, "«Ver» no abre nada");
        app.update(|_, tx| tx.request_poll());
        app.step_frame().expect("fotograma");
        std::thread::sleep(Duration::from_millis(15));
    }
    assert_eq!(app.state().viendo.as_ref().map(|v| v.indice), Some(video));
    assert!(app.state().descarga_abierta.is_none());
    hasta(&mut app, 60, "que ofrezca seguir", |v| {
        v.fase == Fase::Abierto && v.ofrece.is_some() && v.con_imagen()
    });
    std::thread::sleep(Duration::from_millis(700));
    hasta(&mut app, 5, "que espere", |v| {
        v.pausa && (v.ahora() - segundo).abs() < 1.0 && (v.retraso - 0.5).abs() < 1e-9
    });
    app.update(|s, _| reproduccion::seguir(s));
    hasta(&mut app, 60, "que siga", |v| v.ahora() > segundo + 1.5);

    app.update(|s, _| reproduccion::cerrar(s));
    app.step_frame().expect("fotograma");
    std::thread::sleep(Duration::from_millis(500));
    assert!(!hay_auxiliares(), "el proceso se va al cerrar");
}

/// El proceso que decodifica y los segundos de procesador que lleva gastados.
fn auxiliar() -> (u32, f64) {
    let salida = std::process::Command::new("/bin/ps")
        .args(["-axo", "pid=,ppid=,time=,command="])
        .output()
        .expect("ps");
    let yo = std::process::id();
    let texto = String::from_utf8_lossy(&salida.stdout).into_owned();
    let suyos: Vec<_> = texto
        .lines()
        .filter(|l| l.contains("--reproductor-aislado"))
        .filter_map(|l| {
            let mut campos = l.split_whitespace();
            let (pid, padre) = (campos.next()?.parse().ok()?, campos.next()?.parse().ok()?);
            let gastado = campos
                .next()?
                .split(':')
                .fold(0.0, |suma, p| suma * 60.0 + p.parse::<f64>().unwrap_or(0.0));
            Some((pid, padre, gastado))
        })
        .filter(|(_, padre, _): &(u32, u32, f64)| *padre == yo)
        .collect();
    assert_eq!(suyos.len(), 1, "un reproductor y solo uno: {suyos:?}");
    (suyos[0].0, suyos[0].2)
}

/// Da un fotograma a cada ventana.
fn pintar_todo(app: &mut Runtime<State>) {
    app.update(|_, tx| tx.request_poll());
    app.frame(1.0 / 60.0);
    let claves: Vec<String> = app
        .shared_window_keys()
        .into_iter()
        .map(str::to_owned)
        .collect();
    for clave in claves {
        app.with_window(&clave, |w| {
            w.update(|_, tx| tx.request_poll());
            w.frame(1.0 / 60.0);
        });
    }
    std::thread::sleep(Duration::from_millis(15));
}

/// Pinta hasta que se cumpla `que`.
fn pintar_hasta(app: &mut Runtime<State>, nombre: &str, que: impl Fn(&State) -> bool) {
    let limite = Instant::now() + Duration::from_secs(30);
    while !que(&app.state) {
        if let Some(Fase::Fallo(motivo)) = app.state.viendo.as_ref().map(|v| &v.fase) {
            panic!("esperando «{nombre}»: {motivo}");
        }
        assert!(Instant::now() < limite, "no llega «{nombre}»");
        pintar_todo(app);
    }
}

/// Procesador que gasta quien decodifica durante unos segundos de vídeo, en tanto por ciento.
fn gasto(app: &mut Runtime<State>) -> f64 {
    const RATO: Duration = Duration::from_secs(6);
    let (antes, desde) = (auxiliar().1, Instant::now());
    while desde.elapsed() < RATO {
        pintar_todo(app);
    }
    (auxiliar().1 - antes) / desde.elapsed().as_secs_f64() * 100.0
}

/// Lo que mide la imagen que llega.
fn mide(s: &State) -> Option<[u32; 2]> {
    let r = s.viendo.as_ref()?.reproductor.as_ref()?;
    r.superficie().latest().map(|c| c.size)
}

/// Sacarlo a la ventana pequeña y devolverlo no corta el vídeo ni deja nada suelto.
fn el_flotante_no_corta_el_video(datos: &Datos, asincrono: &tokio::runtime::Runtime) {
    let gestor = GestorComponentes::nuevo(&datos.0).solo_en_carpeta(true);
    asincrono
        .block_on(gestor.reparar(Componente::Reproductor, &|_, _| {}))
        .expect("instala mpv");
    let carpeta = datos.0.join("flotante");
    let _ = std::fs::remove_dir_all(&carpeta);
    let _ = std::fs::remove_file(datos.0.join("undaload.db"));
    let entorno = Entorno::en(&datos.0, &carpeta).expect("entorno");
    let motores = entorno.motores();
    let id = datos.0.join(MKV).display().to_string();
    // Dos capítulos de forma parecida: así los da la app cuando los saca ella de una descarga.
    const HECHO: usize = 1 << 32;
    std::fs::create_dir_all(&carpeta).expect("carpeta");
    let capitulos = [(MKV, "Sintel.S01E01.mkv"), (MP4, "Sintel.S01E02.mp4")];
    for (de, a) in capitulos {
        std::fs::copy(datos.0.join(de), carpeta.join(a)).expect("capítulo");
    }
    let mut detalle = asincrono.block_on(async {
        // La emisión solo sirve para darlo de alta.
        drop(emitir(&motores, &datos.0.join(MKV)).await);
        motores.detalle(&id).await.expect("detalle")
    });
    let modelo = detalle.archivos.pop().expect("el suyo");
    detalle.archivos = capitulos
        .iter()
        .enumerate()
        .map(|(n, (_, nombre))| Archivo {
            indice: HECHO + n,
            ruta: carpeta.join(nombre),
            ..modelo.clone()
        })
        .collect();
    let mut app = undaload_ui::app_aislada().headless_runtime((1120.0, 740.0), Env::new(true, 2.0));
    let abierta = id.clone();
    app.update(move |s, _| {
        s.entorno = entorno;
        s.descarga_abierta = Some(abierta);
        s.detalle = Some(Ok(detalle));
        s.preferencias.volumen = 0.0;
        reproduccion::ver(s, HECHO);
    });
    let ahora = |s: &State| s.viendo.as_ref().map_or(0.0, Viendo::ahora);
    pintar_hasta(&mut app, "que empiece", |s| ahora(s) > 1.0);
    let (proceso, _) = auxiliar();
    let proporcion = app.state.viendo.as_ref().and_then(|v| v.proporcion);
    assert!(
        proporcion.is_some_and(|p| (2.3..2.4).contains(&p)),
        "{proporcion:?}"
    );
    let grande = mide(&app.state).expect("hay imagen");
    println!("en la ventana, {grande:?}: {:.1} % de CPU", gasto(&mut app));
    for vuelta in 0..4 {
        let (segundo, desde) = (ahora(&app.state), Instant::now());
        app.update(reproduccion::sacar);
        pintar_hasta(&mut app, "la imagen pequeña", |s| {
            mide(s).is_some_and(|m| m[0] < grande[0] / 2)
        });
        assert_eq!(app.shared_window_keys().len(), 1);
        if vuelta == 0 {
            let medida = mide(&app.state).expect("hay imagen");
            println!("flotante, {medida:?}: {:.1} % de CPU", gasto(&mut app));
        }
        app.update(|s, _| reproduccion::volver(s));
        pintar_hasta(&mut app, "la imagen grande", |s| mide(s) == Some(grande));
        assert!(app.shared_window_keys().is_empty());
        let (visto, pasado) = (ahora(&app.state) - segundo, desde.elapsed().as_secs_f64());
        assert!(
            (visto - pasado).abs() < 0.8,
            "vuelta {vuelta}: {visto:.2} s de vídeo en {pasado:.2} s"
        );
        assert_eq!(auxiliar().0, proceso, "es el mismo proceso");
    }

    // Fuera, pasa al siguiente capítulo: otro proceso y la misma ventana, con su imagen.
    app.update(reproduccion::sacar);
    pintar_hasta(&mut app, "la imagen pequeña", |s| {
        mide(s).is_some_and(|m| m[0] < grande[0] / 2)
    });
    let ventana = app.shared_window_keys().join(",");
    app.update(|s, _| reproduccion::ver_siguiente(s));
    pintar_hasta(&mut app, "el siguiente capítulo", |s| {
        s.viendo.as_ref().is_some_and(|v| v.indice == HECHO + 1)
            && ahora(s) > 0.5
            && mide(s).is_some()
    });
    assert_eq!(app.shared_window_keys().join(","), ventana);
    assert_ne!(auxiliar().0, proceso, "y del anterior no queda nada");

    // Acaba estando fuera: la ventana se queda, y quitar la descarga se lo lleva todo.
    app.update(|s, _| reproduccion::ir_a(s, 50.0, true));
    pintar_hasta(&mut app, "el final", |s| {
        s.viendo.as_ref().is_some_and(|v| v.acabado)
    });
    assert_eq!(app.shared_window_keys().len(), 1);
    app.update(move |s, _| reproduccion::soltar(s, &id));
    for _ in 0..20 {
        pintar_todo(&mut app);
    }
    assert!(app.shared_window_keys().is_empty(), "no queda la ventana");
    assert!(!hay_auxiliares(), "ni el proceso");

    // Salir de la app con el vídeo fuera.
    app.update(|s, _| reproduccion::ver(s, HECHO));
    pintar_hasta(&mut app, "que vuelva a empezar", |s| {
        reproduccion::se_puede_sacar(s) && mide(s).is_some()
    });
    app.update(reproduccion::sacar);
    pintar_todo(&mut app);
    assert!(hay_auxiliares() && app.shared_window_keys().len() == 1);
    // Hay un vídeo fuera: salir lo cortaría, así que antes lo pregunta. Pedirlo otra vez es contestar que sí.
    app.request_quit(QuitReason::User);
    assert_eq!(app.quit_cleanup_status(), QuitCleanupStatus::Idle);
    assert!(
        matches!(app.state.dialogo, Some(Dialogo::Salir)),
        "pregunta"
    );
    assert!(hay_auxiliares(), "y mientras, el vídeo sigue");
    app.request_quit(QuitReason::User);
    while app.quit_cleanup_status() == QuitCleanupStatus::Waiting {
        std::thread::sleep(Duration::from_millis(10));
        app.frame(0.01);
    }
    assert_eq!(app.quit_cleanup_status(), QuitCleanupStatus::Completed);
    assert!(!hay_auxiliares(), "al salir no queda el proceso");
}

/// Una película de un servidor de casa, de mentira y en este Mac: se ve el original por trozos aunque corte a cada
/// rato, se salta dentro, llegan sus subtítulos y el servidor se entera de por dónde se va.
fn lo_de_un_servidor_se_ve_tal_cual(datos: &Datos, asincrono: &tokio::runtime::Runtime) {
    let gestor = GestorComponentes::nuevo(&datos.0).solo_en_carpeta(true);
    asincrono
        .block_on(gestor.reparar(Componente::Reproductor, &|_, _| {}))
        .expect("instala mpv");
    let _ = std::fs::remove_file(datos.0.join("undaload.db"));
    let video = std::fs::read(datos.0.join(MKV)).expect("vídeo");
    let mitad = video.len() / 2;
    let mut sintel = pelicula("sintel", "Sintel", 2010, video.len());
    sintel["RunTimeTicks"] = 520_000_000_i64.into();
    let casa = DeMentira::nuevo(Dialecto::Jellyfin, vec![sintel], video);
    casa.cortar_cada(3_000_000);
    // El doble de lo que gasta: más deprisa ya estaría entero cuando se apague.
    casa.ir_despacio(100);
    let entorno = Entorno::en(&datos.0, &datos.0.join("bajadas"))
        .expect("entorno")
        .con_llavero_en_memoria();
    let motores = entorno.motores();
    asincrono.block_on(async {
        motores
            .entrar_en_servidor(&casa.direccion(), USUARIO, CONTRASENA, None)
            .await
            .expect("entra");
        motores.repasar_servidor(ID).await.expect("repasa");
    });
    let ruta = motores.store().piezas_de(ID).expect("lee")[0].ruta.clone();
    casa.pedidos();
    let mut app = undaload_ui::app_aislada().headless_runtime((1120.0, 740.0), Env::new(true, 2.0));
    app.update(move |s, _| {
        s.entorno = entorno;
        s.preferencias.volumen = 0.0;
        undaload_ui::servidores::empezar(s);
        reproduccion::ver_suyo(s, &ruta);
    });
    let ahora = |s: &State| s.viendo.as_ref().map_or(0.0, Viendo::ahora);
    pintar_hasta(&mut app, "que empiece", |s| {
        ahora(s) > 1.0 && mide(s).is_some()
    });
    let v = app.state.viendo.as_ref().expect("abierto");
    let sueltos = v.pistas.iter().filter(|p| p.tipo == Tipo::Subtitulos);
    assert!(sueltos.count() >= 1, "sus subtítulos: {:?}", v.pistas);
    // Se apaga a la mitad. No se da por visto: espera donde estaba, y al volver sigue solo.
    casa.dar_solo_hasta(mitad);
    app.update(|s, _| reproduccion::ir_a(s, 20.0, true));
    let parado = |s: &State| s.viendo.as_ref().is_some_and(|v| v.esperando);
    pintar_hasta(&mut app, "que se note el corte", |s| {
        parado(s) && ahora(s) > 21.0
    });
    let (cortado, desde) = (ahora(&app.state), Instant::now());
    while desde.elapsed() < Duration::from_secs(14) {
        pintar_todo(&mut app);
    }
    let v = app.state.viendo.as_ref().expect("sigue abierto");
    assert!(v.fase == Fase::Abierto && !v.acabado, "{:?}", v.fase);
    assert!((v.ahora() - cortado).abs() < 1.0, "{cortado}");
    assert_ne!(casa.consta("sintel")["Played"], true);
    casa.dar_solo_hasta(usize::MAX);
    pintar_hasta(&mut app, "que siga solo", |s| ahora(s) > cortado + 1.0);
    app.update(|s, _| reproduccion::ir_a(s, 30.0, true));
    pintar_hasta(&mut app, "el salto", |s| (31.0..36.0).contains(&ahora(s)));
    app.update(|s, _| reproduccion::cerrar(s));
    let limite = Instant::now() + Duration::from_secs(10);
    let segundo = loop {
        let consta = casa.consta("sintel");
        let ticks = consta["PlaybackPositionTicks"].as_i64().unwrap_or(0);
        if ticks > 0 {
            break ticks / 10_000_000;
        }
        assert!(Instant::now() < limite, "no se entera: {consta}");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!((30..37).contains(&segundo), "{segundo}");
    let pedidos = casa.pedidos();
    let videos: Vec<_> = pedidos
        .iter()
        .filter(|p| p.camino.contains("/stream"))
        .collect();
    println!("{} trozos pedidos", videos.len());
    assert!(
        videos.iter().all(|p| p.camino.contains("static=true")),
        "sin convertir"
    );
    assert!(pedidos.iter().any(|p| p.camino == "/Sessions/Playing"));
    pintar_todo(&mut app);
    assert!(!hay_auxiliares(), "ni el proceso");
}

fn hay_auxiliares() -> bool {
    let quedan = std::process::Command::new("/usr/bin/pgrep")
        .args([
            "-P",
            &std::process::id().to_string(),
            "-f",
            "reproductor-aislado",
        ])
        .output()
        .expect("pgrep");
    !quedan.stdout.is_empty()
}

/// Deja pasar un momento atendiendo a lo que macOS manda al hilo principal.
fn atender_al_sistema() {
    CFRunLoop::run_default_mode(0.05, false);
}

/// Lo que dice el primer subtítulo de lo que se envía y en qué segundo de la película sale.
fn primer_subtitulo(url: &str, empieza: f64) -> f64 {
    let casa = &url[..url.rfind('/').expect("dirección")];
    let pedir = |nombre: &str| {
        let salida = std::process::Command::new("/usr/bin/curl")
            .args(["-sf", "-m", "5", &format!("{casa}/{nombre}")])
            .output()
            .expect("curl");
        assert!(salida.status.success(), "{nombre}: {}", salida.status);
        String::from_utf8_lossy(&salida.stdout).into_owned()
    };
    let lista = pedir("lista_vtt.m3u8");
    let trozos = lista.lines().filter(|l| l.ends_with(".vtt"));
    let texto: String = trozos.map(pedir).collect();
    let cuando = texto.lines().find_map(|l| l.split_once(" --> "));
    let (cuando, _) = cuando.unwrap_or_else(|| panic!("sin subtítulos: {lista}{texto}"));
    let segundos = cuando
        .split(':')
        .fold(0.0, |suma, p| suma * 60.0 + p.parse::<f64>().expect("hora"));
    empieza + segundos
}

async fn lo_que_se_envia_se_puede_ver(datos: &Datos) {
    let gestor = GestorComponentes::nuevo(&datos.0).solo_en_carpeta(true);
    let manager = EngineManager::nueva(Store::en_memoria().expect("almacén"));
    let flujo = |numero, codec: &str| Flujo {
        numero,
        codec: codec.into(),
        perfil: Some("High".into()),
        luz: None,
    };
    let srt = datos.0.join("suelto.srt");
    // En Windows-1252, como tantos.
    std::fs::write(
        &srt,
        b"1\n00:00:26,000 --> 00:00:34,000\n\xbfQu\xe9 te trae a la tierra de los guardianes?\n",
    )
    .expect("subtítulos");
    let suelto = emitir(&manager, &srt).await;
    let sin = |codec: &str| Encargo {
        imagen: Some(flujo(0, codec)),
        sonido: Some(flujo(1, "aac")),
        sonido_primero: true,
        desde: 20.0,
        duracion: Some(52.2),
        ..Encargo::default()
    };
    let con = |codec: &str, cuales, retraso| Encargo {
        subtitulos: Some(cuales),
        idioma: Some("es"),
        retraso,
        ..sin(codec)
    };
    let aparte = || Subtitulos::Suelto(suelto.origen());
    // Copiando se empieza en el fotograma clave anterior; recodificando, donde se pide. El
    // subtítulo tiene que salir en su segundo de la película en todos los casos. En el MKV, el
    // primero después del 20 es el del 36,808.
    let hevc = "sintel-hevc.mkv";
    if !datos.0.join(hevc).exists() {
        let hecho = std::process::Command::new(datos.0.join("ffmpeg/ffmpeg"))
            .args(["-nostdin", "-v", "error", "-t", "40", "-i"])
            .arg(datos.0.join(MP4))
            .args(["-c:v", "hevc_videotoolbox", "-b:v", "3M", "-c:a", "copy"])
            .arg(datos.0.join(hevc))
            .status()
            .expect("ffmpeg");
        assert!(hecho.success(), "se prepara uno en HEVC");
    }
    let casos = [
        ("tal cual", MP4, sin("h264"), 0.0, None),
        ("copiando", MKV, sin("h264"), 17.917, None),
        (
            "los de dentro",
            MKV,
            con("h264", Subtitulos::Dentro(flujo(2, "subrip")), 0.0),
            17.917,
            Some(18.563),
        ),
        (
            "los de dentro, retrasados",
            MKV,
            con("h264", Subtitulos::Dentro(flujo(2, "subrip")), 4.0),
            17.917,
            Some(22.563),
        ),
        (
            "sueltos",
            MP4,
            con("h264", aparte(), -1.0),
            13.917,
            Some(25.0),
        ),
        (
            "en HEVC",
            hevc,
            con("hevc", aparte(), 0.0),
            f64::NAN,
            Some(26.0),
        ),
        (
            "recodificando",
            MP4,
            con("av1", aparte(), 0.5),
            20.0,
            Some(26.5),
        ),
    ];
    for (caso, nombre, encargo, empieza, sale) in casos {
        let emision = emitir(&manager, &datos.0.join(nombre)).await;
        let antes = Instant::now();
        let lista = para_tele::preparar(&emision.origen(), &encargo, Some(&gestor), &|_, _| {})
            .await
            .expect("se prepara");
        let tarda = antes.elapsed();
        println!(
            "{caso}: listo en {tarda:?}, desde el {:.3}",
            lista.empieza()
        );
        // En el que se acaba de codificar, los fotogramas clave caen donde quiere el codificador.
        let cerca = (12.0..=20.0).contains(&lista.empieza());
        let justo = (lista.empieza() - empieza).abs() < 0.01;
        assert!(justo || empieza.is_nan() && cerca, "{caso}");
        assert_eq!(lista.subtitulos().van(), sale.is_some(), "{caso}");
        let url = lista.url().to_owned();
        {
            let jugador = Jugador::nuevo().expect("AVPlayer");
            jugador.callar(true);
            jugador.poner(&url).expect("pone");
            jugador.ir_a(5.0);
            jugador.sonar(true);
            let limite = Instant::now() + Duration::from_secs(15);
            let mut puestos = None;
            while jugador.tiempo() < 7.0 || puestos.is_none() {
                puestos = puestos.or_else(|| jugador.poner_subtitulos());
                assert_eq!(jugador.fallo(), None, "{caso}");
                let va = jugador.tiempo();
                assert!(Instant::now() < limite, "{caso}: no avanza: {va}");
                atender_al_sistema();
            }
            assert_eq!(puestos, Some(sale.is_some()), "{caso}");
            assert!(!jugador.fuera(), "sin tele elegida se ve aquí");
        }
        if let Some(sale) = sale {
            let visto = primer_subtitulo(&url, lista.empieza());
            println!("{caso}: el subtítulo sale en el {visto:.3}");
            assert!((visto - sale).abs() < 0.12, "{caso}: {visto} y no {sale}");
        }
        drop(lista);
        let cerrada = std::process::Command::new("/usr/bin/curl")
            .args(["-s", "-m", "3", &url])
            .status()
            .expect("curl");
        assert!(!cerrada.success(), "al soltarlo ya no escucha");
    }
    // Desde el 40 ya no queda ningún subtítulo suelto, y se envía igual.
    for codec in ["h264", "av1"] {
        let encargo = Encargo {
            desde: 40.0,
            ..con(codec, aparte(), 0.0)
        };
        let emision = emitir(&manager, &datos.0.join(MP4)).await;
        let antes = Instant::now();
        let lista = para_tele::preparar(&emision.origen(), &encargo, Some(&gestor), &|_, _| {})
            .await
            .expect("sin más subtítulos también se envía");
        println!(
            "{codec}, sin más subtítulos: listo en {:?}",
            antes.elapsed()
        );
        assert!(antes.elapsed() < Duration::from_secs(30) && lista.subtitulos().van());
    }
    let mias = format!("undaload-tele-{}-", std::process::id());
    let restos = std::fs::read_dir(undaload_engines::de_rato::donde_dura())
        .expect("donde va")
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(&mias))
        .count();
    assert_eq!(restos, 0, "lo convertido se borra");
}
