//! El reproductor de verdad: el proceso aparte, con el mpv oficial y vídeos libres de Blender.
//!
//! Descarga unos 70 MB la primera vez. Con `UNDALOAD_PRUEBA_DATOS` se guardan en esa carpeta y las
//! siguientes veces no hace falta red:
//!
//! ```sh
//! UNDALOAD_PRUEBA_DATOS=/tmp/x cargo test -p undaload --test reproductor -- --ignored
//! ```

use undaload_encierro as _;

mod comun;
#[path = "comun/emision.rs"]
mod emision;

use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use comun::{Datos, MKV, MP4};
use emision::emitir;
use undaload_engines::componentes::{Componente, GestorComponentes};
use undaload_engines::manager::EngineManager;
use undaload_engines::store::Store;
use undaload_reproductor::{Lanzador, Orden, Reproductor, Suceso, Tipo};

/// Espera a que se cuente algo que cumpla `que`.
fn hasta<T>(oido: &Receiver<Suceso>, nombre: &str, que: impl Fn(&Suceso) -> Option<T>) -> T {
    let limite = Instant::now() + Duration::from_secs(20);
    while let Some(queda) = limite.checked_duration_since(Instant::now()) {
        match oido.recv_timeout(queda) {
            Ok(Suceso::Fallo(motivo)) => panic!("esperando «{nombre}»: {motivo}"),
            Ok(s) => {
                if let Some(t) = que(&s) {
                    return t;
                }
            }
            Err(_) => break,
        }
    }
    panic!("no llegó «{nombre}»");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "en vivo: instala mpv y baja dos tráileres de Blender en una carpeta temporal"]
async fn en_vivo_se_ve_un_mkv_y_un_mp4() {
    let datos = Datos::preparar();
    let gestor = GestorComponentes::nuevo(&datos.0).solo_en_carpeta(true);
    gestor
        .reparar(Componente::Reproductor, &|_, _| {})
        .await
        .expect("instala mpv");
    let lanzador = Lanzador {
        programa: env!("CARGO_BIN_EXE_undaload-headless").into(),
        biblioteca: gestor.biblioteca_mpv().expect("mpv preparado"),
        mudo: true,
        muestra: false,
    };

    let manager = EngineManager::nueva(Store::en_memoria().expect("almacén"));
    for nombre in [MKV, MP4] {
        let emision = emitir(&manager, &datos.0.join(nombre)).await;
        let (contar, oido) = channel();
        let antes = Instant::now();
        let r = Reproductor::arrancar(
            &lanzador,
            emision.puerto(),
            move |s| {
                let _ = contar.send(s);
            },
            None,
        )
        .expect("arranca");
        r.ordenar(Orden::Tamano {
            ancho: 1280,
            alto: 720,
        });
        r.ordenar(Orden::Abrir {
            url: emision.url().to_owned(),
            desde: 0.0,
            volumen: 0.0,
            pausa: false,
            lista: false,
            de_audio: false,
        });
        hasta(&oido, "abierto", |s| {
            matches!(s, Suceso::Abierto(_)).then_some(())
        });
        let dura = hasta(&oido, "duración", |s| match s {
            Suceso::Duracion(d) => Some(*d),
            _ => None,
        });
        assert!((50.0..56.0).contains(&dura), "{dura}");
        hasta(&oido, "tiempo", |s| {
            matches!(s, Suceso::Tiempo(t) if *t > 0.5).then_some(())
        });
        println!("{nombre}: se ve a los {:?}", antes.elapsed());
        let primero = r.superficie().revision();
        let cuadro = r.superficie().latest().expect("hay imagen");
        assert_eq!(cuadro.size, [1280, 720]);
        drop(cuadro);

        // Un salto y otra pista.
        r.ordenar(Orden::Ir {
            segundo: 30.0,
            exacto: true,
        });
        hasta(&oido, "salto", |s| {
            matches!(s, Suceso::Tiempo(t) if (30.0..32.0).contains(t)).then_some(())
        });
        if nombre == MKV {
            r.ordenar(Orden::Subtitulos(Some(2)));
            hasta(&oido, "subtítulos", |s| {
                let Suceso::Pistas(pistas) = s else {
                    return None;
                };
                pistas
                    .iter()
                    .any(|p| p.tipo == Tipo::Subtitulos && p.id == 2 && p.puesta)
                    .then_some(())
            });
        }
        std::thread::sleep(Duration::from_millis(500));
        let cuadros = r.superficie().revision();
        assert_ne!(cuadros, primero, "la imagen avanza");

        // Pausa: el tiempo se queda quieto.
        r.ordenar(Orden::Pausa(true));
        hasta(&oido, "pausa", |s| {
            (*s == Suceso::Pausa(true)).then_some(())
        });
        std::thread::sleep(Duration::from_millis(300));
        while oido.try_recv().is_ok() {}
        std::thread::sleep(Duration::from_millis(600));
        assert!(!oido.try_iter().any(|s| matches!(s, Suceso::Tiempo(_))));

        // En pausa, cambiar de tamaño vuelve a pintar.
        r.ordenar(Orden::Tamano {
            ancho: 640,
            alto: 360,
        });
        let limite = Instant::now() + Duration::from_secs(5);
        while r.superficie().latest().is_none_or(|c| c.size != [640, 360]) {
            assert!(Instant::now() < limite, "no se repinta");
            std::thread::sleep(Duration::from_millis(20));
        }
        drop(r);
        hasta(&oido, "fin", |s| (*s == Suceso::Muerto).then_some(()));
    }
}

/// Con una libmpv que este Mac no ha visto nunca: lo que revisa la app le vale al proceso encerrado que
/// la carga, y abrir el vídeo tarda como con una ya usada.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "en vivo: instala mpv y baja dos tráileres de Blender en una carpeta temporal"]
async fn en_vivo_la_primera_vez_se_abre_como_las_demas() {
    let datos = Datos::preparar();
    let gestor = GestorComponentes::nuevo(&datos.0).solo_en_carpeta(true);
    gestor
        .reparar(Componente::Reproductor, &|_, _| {})
        .await
        .expect("instala mpv");
    let biblioteca = gestor.biblioteca_mpv().expect("mpv preparado");
    let lanzador = Lanzador {
        programa: env!("CARGO_BIN_EXE_undaload-headless").into(),
        biblioteca: biblioteca.clone(),
        mudo: true,
        muestra: false,
    };
    let manager = EngineManager::nueva(Store::en_memoria().expect("almacén"));
    let emision = emitir(&manager, &datos.0.join(MP4)).await;
    let abrir = || {
        let (contar, oido) = channel();
        let antes = Instant::now();
        let contar = move |s| {
            let _ = contar.send(s);
        };
        let r = Reproductor::arrancar(&lanzador, emision.puerto(), contar, None).expect("arranca");
        r.ordenar(Orden::Abrir {
            url: emision.url().to_owned(),
            desde: 0.0,
            volumen: 0.0,
            pausa: true,
            lista: false,
            de_audio: false,
        });
        hasta(&oido, "abierto", |s| {
            matches!(s, Suceso::Abierto(_)).then_some(())
        });
        antes.elapsed()
    };
    // El programa de pruebas también es nuevo para macOS: la primera vez no cuenta.
    abrir();
    let usada = abrir();

    let archivos = std::fs::read_dir(biblioteca.with_file_name("lib")).expect("bibliotecas");
    let nueva = std::process::Command::new("/usr/bin/codesign")
        .args(["--force", "--sign", "-", "--identifier"])
        .arg(format!("prueba-{}", std::process::id()))
        .arg("--")
        .args(archivos.flatten().map(|e| e.path()))
        .arg(&biblioteca)
        .output()
        .expect("codesign");
    assert!(nueva.status.success());
    let antes = Instant::now();
    gestor
        .preparar_incrustado(&|_| {})
        .await
        .expect("se revisa");
    let revision = antes.elapsed();
    let recien_revisada = abrir();
    println!("ya usada: {usada:?}; revisión: {revision:?}; nueva y revisada: {recien_revisada:?}");
    assert!(recien_revisada < usada + Duration::from_secs(1));
}

/// El vídeo de un ejemplo, una vez traído, se mueve enseguida en su ficha: se abre igual que en `explorar::previa`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "en vivo: instala mpv y baja dos tráileres de Blender en una carpeta temporal"]
async fn en_vivo_el_video_de_un_ejemplo_se_mueve_enseguida() {
    let datos = Datos::preparar();
    let gestor = GestorComponentes::nuevo(&datos.0).solo_en_carpeta(true);
    gestor
        .reparar(Componente::Reproductor, &|_, _| {})
        .await
        .expect("instala mpv");
    let lanzador = Lanzador {
        programa: env!("CARGO_BIN_EXE_undaload-headless").into(),
        biblioteca: gestor.biblioteca_mpv().expect("mpv preparado"),
        mudo: true,
        muestra: false,
    };
    let manager = EngineManager::nueva(Store::en_memoria().expect("almacén"));
    let bytes = std::fs::read(datos.0.join(MP4)).expect("el tráiler");
    let mut tardan = Vec::new();
    for _ in 0..9 {
        let antes = Instant::now();
        let emision = manager
            .emitir_trozo(bytes.clone(), "mp4")
            .await
            .expect("emite");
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
        hasta(&oido, "listo", |s| matches!(s, Suceso::Listo).then_some(()));
        r.ordenar(Orden::Silencio(true));
        r.ordenar(Orden::Abrir {
            url: emision.url().to_owned(),
            desde: 0.0,
            volumen: 0.0,
            pausa: false,
            lista: false,
            de_audio: false,
        });
        hasta(&oido, "la proporción", |s| {
            matches!(s, Suceso::Proporcion(_)).then_some(())
        });
        r.ordenar(Orden::Tamano {
            ancho: 680,
            alto: 383,
        });
        hasta(&oido, "la imagen", |s| {
            matches!(s, Suceso::Cuadro(_)).then_some(())
        });
        tardan.push(antes.elapsed());
    }
    let primera = tardan.remove(0);
    tardan.sort_unstable();
    println!(
        "MEDIDA\tvídeo de un ejemplo\tprimera {primera:?}\tmediana {:?}\tpeor {:?}",
        tardan[tardan.len() / 2],
        tardan[tardan.len() - 1]
    );
    // Se espera antes 350 ms a que se esté quieto: entre todo, menos de un segundo.
    assert!(tardan[tardan.len() - 1] < Duration::from_millis(650));
}

/// La vista previa enseña lo que hay en ese segundo y el que se está viendo no pierde fotogramas.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "en vivo: instala mpv y baja dos tráileres de Blender en una carpeta temporal"]
async fn en_vivo_la_vista_previa_es_de_ese_momento_y_no_frena() {
    let datos = Datos::preparar();
    let gestor = GestorComponentes::nuevo(&datos.0).solo_en_carpeta(true);
    gestor
        .reparar(Componente::Reproductor, &|_, _| {})
        .await
        .expect("instala mpv");
    let lanzador = Lanzador {
        programa: env!("CARGO_BIN_EXE_undaload-headless").into(),
        biblioteca: gestor.biblioteca_mpv().expect("mpv preparado"),
        mudo: true,
        muestra: false,
    };
    let manager = EngineManager::nueva(Store::en_memoria().expect("almacén"));
    let emision = emitir(&manager, &datos.0.join(MP4)).await;
    let abrir = |lanzador: &Lanzador, desde: f64, pausa: bool, lados: (u32, u32)| {
        let (contar, oido) = channel();
        let r = Reproductor::arrancar(
            lanzador,
            emision.puerto(),
            move |s| {
                let _ = contar.send(s);
            },
            None,
        )
        .expect("arranca");
        r.ordenar(Orden::Tamano {
            ancho: lados.0,
            alto: lados.1,
        });
        r.ordenar(Orden::Abrir {
            url: emision.url().to_owned(),
            desde,
            volumen: 0.0,
            pausa,
            lista: false,
            de_audio: false,
        });
        hasta(&oido, "abierto", |s| {
            matches!(s, Suceso::Abierto(_)).then_some(())
        });
        (r, oido)
    };
    let de_muestra = Lanzador {
        muestra: true,
        ..lanzador.clone()
    };
    let (previa, oido) = abrir(&de_muestra, 0.0, true, (460, 259));
    let cuadro = |oido: &Receiver<Suceso>| {
        hasta(oido, "fotograma", |s| {
            matches!(s, Suceso::Cuadro(_)).then_some(())
        });
    };
    cuadro(&oido);

    // El mismo segundo, visto por los dos: tiene que ser la misma imagen.
    for segundo in [14.0, 33.0, 21.0, 37.0] {
        while oido.try_recv().is_ok() {}
        previa.ordenar(Orden::Ir {
            segundo,
            exacto: true,
        });
        cuadro(&oido);
        std::thread::sleep(Duration::from_millis(150));
        let (fijo, suyo) = abrir(&lanzador, segundo, true, (1280, 720));
        std::thread::sleep(Duration::from_millis(600));
        drop(suyo);
        let reducir = |r: &Reproductor| {
            let c = r.cuadro().expect("hay imagen");
            c.reducir(Some(16.0 / 9.0), 96, 54).expect("se lee").rgb
        };
        let (a, b) = (reducir(&previa), reducir(&fijo));
        let lejos: u32 = a
            .iter()
            .zip(&b)
            .map(|(a, b)| u32::from(a.abs_diff(*b)))
            .sum();
        let media = f64::from(lejos) / a.len() as f64;
        println!("a los {segundo} s se diferencian {media:.1} de 255");
        assert!(media < 4.0, "no es ese momento: {media}");
    }

    // Diez segundos seguidos sin tocar la barra y otros diez recorriéndola sin parar.
    let (viendo, _suyo) = abrir(&lanzador, 5.0, false, (2560, 1440));
    std::thread::sleep(Duration::from_secs(1));
    let contar = |saltos: bool| {
        // Las revisiones se numeran entre todas las superficies: se cuentan los cambios de esta.
        let superficie = viendo.superficie().clone();
        let mirando = std::thread::spawn(move || {
            let desde = Instant::now();
            let (mut revision, mut ultimo) = (superficie.revision(), None::<Instant>);
            let (mut fotogramas, mut peor) = (0_u32, Duration::ZERO);
            while desde.elapsed() < Duration::from_secs(10) {
                let ahora = superficie.revision();
                if ahora != revision {
                    revision = ahora;
                    fotogramas += 1;
                    peor = peor.max(ultimo.map_or(Duration::ZERO, |u| u.elapsed()));
                    ultimo = Some(Instant::now());
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            (fotogramas, peor)
        });
        let mut n = 0_u32;
        while !mirando.is_finished() {
            if saltos {
                while oido.try_recv().is_ok() {}
                n += 1;
                previa.ordenar(Orden::Ir {
                    segundo: f64::from(n * 7 % 50),
                    exacto: n.is_multiple_of(3),
                });
                cuadro(&oido);
            } else {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        (mirando.join().expect("cuenta"), n)
    };
    let ((sin, peor_sin), _) = contar(false);
    let ((con, peor_con), saltos) = contar(true);
    println!(
        "fotogramas en 10 s: {sin} sin vista previa (el mayor hueco, {peor_sin:?}) y {con} con {saltos} \
         saltos en ella ({peor_con:?})"
    );
    assert!(sin > 200, "se está viendo: {sin}");
    assert!(
        f64::from(con) >= f64::from(sin) * 0.97,
        "frena lo que se ve"
    );
}

/// Lo que solo suena, y unos subtítulos `.ass` en su propio archivo.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "en vivo: instala mpv y baja dos tráileres de Blender en una carpeta temporal"]
async fn en_vivo_se_oye_un_audio_y_se_ponen_unos_ass() {
    let datos = Datos::preparar();
    let gestor = GestorComponentes::nuevo(&datos.0).solo_en_carpeta(true);
    gestor
        .reparar(Componente::Reproductor, &|_, _| {})
        .await
        .expect("instala mpv");
    let lanzador = Lanzador {
        programa: env!("CARGO_BIN_EXE_undaload-headless").into(),
        biblioteca: gestor.biblioteca_mpv().expect("mpv preparado"),
        mudo: true,
        muestra: false,
    };
    let audio = datos.0.join("sintel.m4a");
    let _ = std::fs::remove_file(&audio);
    let sacado = std::process::Command::new("/usr/bin/afconvert")
        .args(["-f", "m4af", "-d", "aac"])
        .arg(datos.0.join(MP4))
        .arg(&audio)
        .status()
        .expect("afconvert");
    assert!(sacado.success());
    let ass = datos.0.join("sintel.ass");
    std::fs::write(
        &ass,
        "[Script Info]\nScriptType: v4.00+\n\n[Events]\nFormat: Layer, Start, End, Style, Name, \
         MarginL, MarginR, MarginV, Effect, Text\n\
         Dialogue: 0,0:00:00.00,0:00:50.00,Default,,0,0,0,,{\\b1}Hola\n",
    )
    .expect("subtítulos");
    let manager = EngineManager::nueva(Store::en_memoria().expect("almacén"));
    let (emision, suelto) = (emitir(&manager, &audio).await, emitir(&manager, &ass).await);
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
    r.ordenar(Orden::Abrir {
        url: emision.url().to_owned(),
        desde: 0.0,
        volumen: 0.0,
        pausa: false,
        lista: false,
        de_audio: false,
    });
    // Sin imagen, el tiempo solo avanza si la salida de sonido funciona.
    hasta(&oido, "que suene", |s| {
        matches!(s, Suceso::Tiempo(t) if *t > 1.0).then_some(())
    });
    r.ordenar(Orden::AnadirSubtitulos {
        url: suelto.url().to_owned(),
        titulo: "Prueba".into(),
        idioma: Some("es".into()),
        elegir: true,
    });
    let puestos = hasta(&oido, "los .ass", |s| match s {
        Suceso::Pistas(p) => p
            .iter()
            .find(|p| p.tipo == Tipo::Subtitulos && p.puesta)
            .cloned(),
        _ => None,
    });
    assert_eq!(puestos.codec.as_deref(), Some("ass"));
    assert_eq!(puestos.titulo.as_deref(), Some("Prueba"));
    assert_eq!(puestos.origen.as_deref(), Some(suelto.url()));

    // Cambian en el disco: se quitan y se vuelven a leer de la misma dirección, con lo nuevo.
    std::fs::write(&ass, "1\n00:00:00,000 --> 00:00:50,000\nHola otra vez\n").expect("cambia");
    r.ordenar(Orden::Retraso(1.5));
    r.ordenar(Orden::EscalaSubtitulos(1.5));
    r.ordenar(Orden::QuitarSubtitulos(puestos.id));
    r.ordenar(Orden::AnadirSubtitulos {
        url: suelto.url().to_owned(),
        titulo: "Prueba".into(),
        idioma: Some("es".into()),
        elegir: true,
    });
    hasta(&oido, "los cambiados", |s| match s {
        Suceso::Pistas(p) => {
            let p: Vec<_> = p.iter().filter(|p| p.tipo == Tipo::Subtitulos).collect();
            (p.len() == 1 && p[0].puesta && p[0].codec.as_deref() == Some("subrip")).then_some(())
        }
        _ => None,
    });
}

/// Archivos preparados para que el reproductor abra otra cosa o se rompa: listas y manifiestos disfrazados de vídeo, que
/// nombran algo que sí se podría abrir, y vídeos dañados. No se sale de lo que se le ha dado y, si se cierra, se cierra
/// él solo: con el siguiente se empieza de nuevo. Son CVE-2022-41325, CVE-2025-54310, CVE-2025-14326 y CVE-2025-43482.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "en vivo: instala mpv y baja dos tráileres de Blender en una carpeta temporal"]
async fn en_vivo_lo_preparado_para_hacer_dano_no_sale_de_su_caja() {
    let datos = Datos::preparar();
    let gestor = GestorComponentes::nuevo(&datos.0).solo_en_carpeta(true);
    if gestor.biblioteca_mpv().is_none() {
        gestor
            .reparar(Componente::Reproductor, &|_, _| {})
            .await
            .expect("instala mpv");
    }
    let lanzador = Lanzador {
        programa: env!("CARGO_BIN_EXE_undaload-headless").into(),
        biblioteca: gestor.biblioteca_mpv().expect("mpv preparado"),
        mudo: true,
        muestra: false,
    };
    let manager = EngineManager::nueva(Store::en_memoria().expect("almacén"));
    // El anzuelo se puede leer desde la caja: si la lista se siguiera, se vería.
    let anzuelo = emitir(&manager, &datos.0.join(MP4)).await;
    let del_disco = format!("file://{}", datos.0.join(MP4).display());
    let ajeno = std::net::TcpListener::bind("127.0.0.1:0").expect("servidor de mentira");
    ajeno.set_nonblocking(true).expect("sin esperar");
    let fuera = format!("http://{}/v.mp4", ajeno.local_addr().expect("puerto"));

    let abrir = |url: &str, subtitulos: Option<&str>| {
        let (contar, oido) = channel();
        let r = Reproductor::arrancar(
            &lanzador,
            anzuelo.puerto(),
            move |s| {
                let _ = contar.send(s);
            },
            None,
        )
        .expect("arranca");
        r.ordenar(Orden::Tamano {
            ancho: 320,
            alto: 180,
        });
        r.ordenar(Orden::Abrir {
            url: url.to_owned(),
            desde: 0.0,
            volumen: 0.0,
            pausa: false,
            lista: false,
            de_audio: false,
        });
        if let Some(url) = subtitulos {
            hasta(&oido, "el vídeo", |s| {
                matches!(s, Suceso::Abierto(_)).then_some(())
            });
            r.ordenar(Orden::AnadirSubtitulos {
                url: url.to_owned(),
                titulo: "Trampa".into(),
                idioma: None,
                elegir: true,
            });
        }
        (r, oido)
    };
    // Lo que cuenta hasta que falla, se cierra o pasa un rato.
    let contado = |oido: &Receiver<Suceso>, rato: Duration| {
        let limite = Instant::now() + rato;
        let mut dicho = Vec::new();
        while let Some(queda) = limite.checked_duration_since(Instant::now()) {
            match oido.recv_timeout(queda) {
                Ok(s) => {
                    let fin = matches!(s, Suceso::Fallo(_) | Suceso::Muerto);
                    dicho.push(s);
                    if fin {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        dicho
    };

    let trampa = datos.0.join("trampa.mp4");
    for lleva in [anzuelo.url(), &del_disco, &fuera, "vnc://127.0.0.1:1/"] {
        let disfraces = [
            format!("#EXTM3U\n#EXTINF:52,Uno\n{lleva}\n"),
            format!(
                "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:52\n#EXTINF:52,\n{lleva}\n#EXT-X-ENDLIST\n"
            ),
            format!("[playlist]\nFile1={lleva}\nNumberOfEntries=1\n"),
            format!("# mpv EDL v0\n{lleva}\n"),
            format!("ffconcat version 1.0\nfile '{lleva}'\n"),
            format!(
                "<?xml version=\"1.0\"?><MPD xmlns=\"urn:mpeg:dash:schema:mpd:2011\" type=\"static\" \
                 mediaPresentationDuration=\"PT52S\" profiles=\"urn:mpeg:dash:profile:isoff-on-demand:2011\"><Period>\
                 <AdaptationSet mimeType=\"video/mp4\"><Representation id=\"1\" bandwidth=\"1\"><BaseURL>{lleva}</BaseURL>\
                 </Representation></AdaptationSet></Period></MPD>"
            ),
        ];
        for texto in disfraces {
            std::fs::write(&trampa, &texto).expect("trampa");
            let suya = emitir(&manager, &trampa).await;
            let (r, oido) = abrir(suya.url(), None);
            let dicho = contado(&oido, Duration::from_secs(4));
            let seguida = dicho.iter().any(|s| {
                matches!(s, Suceso::Duracion(d) if *d > 1.0)
                    || matches!(s, Suceso::Tiempo(t) if *t > 0.0)
            });
            assert!(!seguida, "se ha abierto lo que nombra:\n{texto}\n{dicho:?}");
            drop(r);
        }
    }

    // En unos subtítulos, lo mismo; y si unos cuestan tanto de dibujar que lo paran, al quitarlos sigue.
    let suelto = datos.0.join("trampa.srt");
    let dice = "1\n00:00:00,000 --> 00:00:50,000\n";
    let largos = "\u{202e}ñ\u{200d}".repeat(50_000);
    let pesados = "{\\fs9999\\t(0,1,\\frx9e9)}<font size=99999999>".repeat(20_000);
    for (texto, se_quitan) in [
        (
            format!("#EXTM3U\n#EXT-X-TARGETDURATION:52\n#EXTINF:52,\n{fuera}\n#EXT-X-ENDLIST\n"),
            false,
        ),
        (format!("# mpv EDL v0\n{fuera}\n"), false),
        (format!("{dice}{largos}\n"), false),
        (format!("{dice}{pesados}\n"), true),
    ] {
        std::fs::write(&suelto, texto).expect("subtítulos");
        let suyos = emitir(&manager, &suelto).await;
        let (r, oido) = abrir(anzuelo.url(), Some(suyos.url()));
        if se_quitan {
            r.ordenar(Orden::Subtitulos(None));
        }
        hasta(&oido, "que siga", |s| {
            matches!(s, Suceso::Tiempo(t) if *t > 1.0).then_some(())
        });
        drop(r);
    }

    // Dañados por muchos sitios, siempre los mismos.
    for bueno in [MP4, MKV] {
        let entero = std::fs::read(datos.0.join(bueno)).expect("vídeo");
        for vez in 0..8_usize {
            let mut roto = entero[..entero.len().min(3 << 20)].to_vec();
            let mut n = 0x9e37_79b9_usize.wrapping_mul(vez + 1);
            for _ in 0..200 {
                n = n.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                // La mitad, en la cabecera, que es donde se dicen los tamaños.
                let tope = if n & (1 << 40) == 0 {
                    4_096
                } else {
                    roto.len()
                };
                roto[(n >> 20) % tope] = (n >> 48) as u8;
            }
            std::fs::write(&trampa, roto).expect("dañado");
            let suya = emitir(&manager, &trampa).await;
            let (r, oido) = abrir(suya.url(), None);
            let dicho = contado(&oido, Duration::from_secs(2));
            println!(
                "{bueno} dañado {vez}: {}",
                match dicho.last() {
                    Some(Suceso::Fallo(m)) => format!("dice que no: {m}"),
                    Some(Suceso::Muerto) => "se ha cerrado él solo".to_owned(),
                    _ => "se ve lo que se puede".to_owned(),
                }
            );
            drop(r);
        }
    }
    assert!(
        ajeno.accept().is_err(),
        "ha llamado a otro sitio de este Mac"
    );
    // Y después de todo eso, lo bueno se ve.
    let (r, oido) = abrir(anzuelo.url(), None);
    hasta(&oido, "que se vea", |s| {
        matches!(s, Suceso::Tiempo(t) if *t > 0.5).then_some(())
    });
    drop(r);
}

/// Con qué nombre se arranca aparte la prueba que hace de app.
const HACE_DE_APP: &str = "UNDALOAD_HACE_DE_APP";

/// Hace de app para la de abajo: deja un reproductor puesto, dice cuál es y espera a que la maten.
#[test]
#[ignore = "la lanza en_vivo_si_la_app_muere_no_queda_su_reproductor"]
fn en_vivo_una_app_que_van_a_matar() {
    if std::env::var_os(HACE_DE_APP).is_none() {
        return;
    }
    let datos = Datos::preparar();
    let gestor = GestorComponentes::nuevo(&datos.0).solo_en_carpeta(true);
    let lanzador = Lanzador {
        programa: env!("CARGO_BIN_EXE_undaload-headless").into(),
        biblioteca: gestor.biblioteca_mpv().expect("mpv preparado"),
        mudo: true,
        muestra: false,
    };
    let (contar, oido) = channel();
    let _r = Reproductor::arrancar(
        &lanzador,
        9,
        move |s| {
            let _ = contar.send(s);
        },
        None,
    )
    .expect("arranca");
    hasta(&oido, "que esté listo", |s| {
        (*s == Suceso::Listo).then_some(())
    });
    println!("listo");
    std::thread::sleep(Duration::from_secs(60));
}

/// Aunque esté atascado y no se entere de que ya no tiene con quién hablar.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "en vivo: instala mpv y baja dos tráileres de Blender en una carpeta temporal"]
async fn en_vivo_si_la_app_muere_no_queda_su_reproductor() {
    use std::io::BufRead as _;
    use undaload_engines::procesos::descendientes;
    let datos = Datos::preparar();
    let gestor = GestorComponentes::nuevo(&datos.0).solo_en_carpeta(true);
    gestor
        .reparar(Componente::Reproductor, &|_, _| {})
        .await
        .expect("instala mpv");
    let mut app = std::process::Command::new(std::env::current_exe().expect("este"))
        .args(["--exact", "en_vivo_una_app_que_van_a_matar"])
        .args(["--ignored", "--nocapture"])
        .env(HACE_DE_APP, "1")
        .env("UNDALOAD_PRUEBA_DATOS", &datos.0)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("arranca");
    let salida = std::io::BufReader::new(app.stdout.take().expect("salida"));
    assert!(
        salida
            .lines()
            .map_while(Result::ok)
            .any(|l| l.ends_with("listo")),
        "no ha llegado a ponerse"
    );
    let suyos = descendientes(app.id());
    assert!(!suyos.is_empty());
    let parar = |senal: &str, a: u32| {
        let _ = std::process::Command::new("/bin/kill")
            .args([senal, &a.to_string()])
            .status();
    };
    let es_el = |pid: u32| {
        let dicho = std::process::Command::new("/bin/ps")
            .args(["-o", "comm=", "-p", &pid.to_string()])
            .output()
            .expect("ps");
        String::from_utf8_lossy(&dicho.stdout).contains("undaload")
    };
    let reproductor = suyos.iter().copied().find(|p| es_el(*p));
    let reproductor = reproductor.expect("tiene su reproductor");
    parar("-STOP", reproductor);
    app.kill().expect("se mata");
    app.wait().expect("acaba");
    let limite = Instant::now() + Duration::from_secs(5);
    while es_el(reproductor) && Instant::now() < limite {
        std::thread::sleep(Duration::from_millis(50));
    }
    let queda = es_el(reproductor);
    parar("-KILL", reproductor);
    assert!(!queda, "sigue vivo sin la app");
}
