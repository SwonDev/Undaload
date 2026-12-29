//! Lo que se ve al señalar un vídeo. Sin proceso, con momentos inventados; y en vivo, con el de verdad.

use std::path::Path;
use std::time::Instant;

use rune::tooling::{HeadlessStepper, HeadlessStepperConfig};
use rune::{App, ElementInfo, Env, Runtime};
use undaload_engines::store::Elemento;

use super::*;
use crate::escenas::ESCENAS;

fn ventana(escena: &str) -> Runtime<State> {
    let (_, preparar) = ESCENAS
        .iter()
        .find(|(n, _)| *n == escena)
        .expect("la escena");
    let mut rt =
        App::new(crate::app_spec_aislada()).headless_runtime((1120.0, 740.0), Env::new(true, 1.0));
    preparar(&mut rt.state);
    pasar(&mut rt, 0.1);
    rt
}

/// Deja correr el reloj.
fn pasar(rt: &mut Runtime<State>, segundos: f64) {
    for _ in 0..(segundos * 60.0).ceil() as usize {
        rt.update(|_, tx| tx.request_poll());
        rt.frame(1.0 / 60.0);
    }
}

fn a_la_vista(rt: &Runtime<State>, clave: &str) -> Vec<ElementInfo> {
    rt.elements()
        .into_iter()
        .filter(|e| e.key.as_deref() == Some(clave) && !e.exiting && e.opacity > 0.01)
        .collect()
}

/// Uno liso de cada color, menos los de `sin`.
fn llegan(rt: &mut Runtime<State>, sin: &[usize]) {
    let numero = rt.state.hojeo.senalado.as_ref().expect("señalado").numero;
    for i in 0..MOMENTOS {
        let puntos = [i as u8 * 20, 90, 120, 255].repeat(16 * 9);
        let puntos = (!sin.contains(&i)).then_some((16, 9, puntos));
        rt.update(move |s, _| recibir(s, numero, i, puntos));
    }
    pasar(rt, 0.05);
}

fn puesto(rt: &Runtime<State>) -> Option<usize> {
    rt.state.hojeo.senalado.as_ref()?.puesto
}

/// El primero de esa clave, y el puntero encima, a esa parte de su ancho.
fn al(rt: &mut Runtime<State>, clave: &str, parte: f32) -> [f32; 4] {
    let r = a_la_vista(rt, clave).first().expect("hay un vídeo").rect;
    rt.pointer_move(r[0] + r[2] * parte, r[1] + r[3] * 0.5);
    r
}

/// Lo que se señala con la búsqueda privada puesta no deja nada en el disco, ni que ahí no había imagen.
#[test]
fn en_privado_no_se_guarda_ningun_momento() {
    let rt = ventana("descargas");
    let carpeta = std::env::temp_dir().join(format!("undaload-momentos-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&carpeta);
    let con = |guarda| Encargo {
        numero: 1,
        carpeta: Some(carpeta.clone()),
        guarda,
        video: Video {
            callado: false,
            ..a_medias("suyo", None)
        },
        faltan: [true; MOMENTOS],
        quiere: Arc::default(),
        lanzador: None,
        motores: rt.state.entorno.motores(),
        buzon: rt.state.entorno.buzon(),
    };
    let imagen = Imagen {
        ancho: 16,
        alto: 9,
        rgb: vec![90; 16 * 9 * 3],
    };
    let hay = || std::fs::read_dir(&carpeta).map_or(0, |d| d.flatten().count());
    let asincrono = tokio::runtime::Runtime::new().expect("motor");
    for (guarda, quedan) in [(false, 0), (true, 2)] {
        let encargo = con(guarda);
        asincrono.block_on(async {
            encargo.guardar(0, Some(&imagen)).await;
            encargo.guardar(1, None).await;
        });
        assert_eq!(hay(), quedan, "guarda: {guarda}");
    }
    let _ = std::fs::remove_dir_all(&carpeta);
}

#[test]
fn se_reparten_sin_cabeceras_ni_creditos() {
    let en = |dura: f64, i: usize| {
        let (de, cada) = reparto(dura);
        de + (i as f64 + 0.5) * cada
    };
    for dura in [52.0, 1_500.0, 7_200.0, 12_000.0] {
        let todos: Vec<f64> = (0..MOMENTOS).map(|i| en(dura, i)).collect();
        assert!(todos.is_sorted(), "{dura}");
        assert!(todos[0] >= (dura * 0.08).min(120.0), "{dura}: {todos:?}");
        assert!(
            todos[9] <= dura - (dura * 0.1).min(420.0),
            "{dura}: {todos:?}"
        );
    }
}

/// Va pasando solo mientras se está encima, dando la vuelta y saltándose lo que no enseña nada; al salir vuelve a sus
/// puntos.
#[test]
fn va_pasando_mientras_se_senala() {
    let mut rt = ventana("biblioteca-rejilla");
    assert!(a_la_vista(&rt, "momentos").is_empty(), "sin señalar, nada");
    al(&mut rt, "hojear", 0.05);
    pasar(&mut rt, 0.1);
    llegan(&mut rt, &[1, 2]);
    assert_eq!(puesto(&rt), Some(0), "el primero, en cuanto llega");
    assert_eq!(
        a_la_vista(&rt, "momentos").len(),
        1,
        "solo en el que se señala"
    );
    let mut vistos = vec![0];
    for _ in 0..(8.0 * 60.0) as usize {
        pasar(&mut rt, 1.0 / 60.0);
        let i = puesto(&rt).expect("sigue");
        if vistos.last() != Some(&i) {
            vistos.push(i);
        }
    }
    assert_eq!(
        vistos,
        [0, 3, 4, 5, 6, 7, 8, 9, 0, 3, 4, 5],
        "a los ocho segundos"
    );
    rt.pointer_move(2.0, 2.0);
    pasar(&mut rt, 0.1);
    assert!(!rt.state.hojeo.activo());
    assert!(
        a_la_vista(&rt, "momentos").is_empty(),
        "vuelve a sus puntos"
    );
}

/// Moviendo el puntero se elige; quieto un rato, sigue desde ahí. Con «Reducir movimiento», no sigue solo.
#[test]
fn moviendo_el_puntero_se_elige_el_momento() {
    for calma in [false, true] {
        let mut rt = ventana("biblioteca-rejilla");
        rt.state.tranquilo = calma;
        al(&mut rt, "hojear", 0.05);
        pasar(&mut rt, 0.1);
        llegan(&mut rt, &[]);
        assert_eq!(puesto(&rt), Some(0));
        al(&mut rt, "hojear", 0.07);
        assert_eq!(puesto(&rt), Some(0), "moverse un poco no es elegir");
        al(&mut rt, "hojear", 0.75);
        pasar(&mut rt, 0.05);
        assert_eq!(puesto(&rt), Some(7), "calma: {calma}");
        assert!(
            (rt.state.hojeo.raya.get() - 0.8).abs() < 1e-6,
            "la raya va con él"
        );
        pasar(&mut rt, 1.4);
        assert_eq!(puesto(&rt), Some(7), "acaba de elegirse");
        pasar(&mut rt, 1.0);
        let sigue = puesto(&rt).expect("sigue");
        assert_eq!(sigue == 7, calma, "calma: {calma}, va por {sigue}");
    }
}

/// Lo de adultos se hojea igual que lo demás; lo único distinto es que no se escribe en el disco.
#[test]
fn lo_de_adultos_se_hojea_igual_y_no_deja_rastro() {
    let mut rt = ventana("biblioteca-rejilla");
    let suya = |rt: &mut Runtime<State>| {
        al(rt, "hojear", 0.05);
        pasar(rt, 0.1);
        llegan(rt, &[]);
        let x = rt.state.hojeo.senalado.as_ref().expect("señalado");
        let Cual::Suyo(id) = x.cual else {
            panic!("{:?}", x.cual)
        };
        (id, x.video.callado, a_la_vista(rt, "momentos").len())
    };
    let (id, callado, se_ven) = suya(&mut rt);
    assert_eq!((callado, se_ven), (false, 1));
    rt.pointer_move(2.0, 2.0);
    rt.update(move |s, _| {
        let mut fichas = (*s.biblioteca.fichas).clone();
        let ella = fichas.iter_mut().find(|f| f.e.id == id).expect("ella");
        Arc::make_mut(ella).adulta = true;
        s.biblioteca.fichas = Arc::new(fichas);
        s.hojeo = Hojeo::default();
        senalar(
            s,
            &Cual::Suyo(id),
            ("rejilla", false),
            true,
            &mut Tx::default(),
        );
    });
    let x = rt.state.hojeo.senalado.as_ref().expect("también se señala");
    assert!(x.video.callado, "solo en memoria");
    rt.update(|s, _| {
        s.hojeo.tiras.push(Tira {
            clave: "x".into(),
            callada: true,
            momentos: Default::default(),
        });
        s.hojeo.olvidar_callados();
    });
    assert!(
        rt.state.hojeo.tiras.iter().all(|t| !t.callada),
        "ni eso, al cerrar el candado"
    );
    assert!(!rt.state.hojeo.activo());
}

/// Donde la portada es demasiado pequeña sale una hoja junto a su fila, y en «Continuar viendo», sobre la suya.
#[test]
fn se_hojea_en_todos_los_sitios() {
    for (escena, clave, hoja) in [
        ("biblioteca-lista", None, "hoja-de-momentos"),
        ("biblioteca-columnas", None, "hoja-de-momentos"),
        ("biblioteca-ficha", Some("hojear"), "momentos"),
        ("continuar", Some("continuar-imagen"), "momentos"),
    ] {
        let mut rt = ventana(escena);
        if escena == "biblioteca-columnas" {
            rt.update(|s, _| {
                s.biblioteca.camino = biblioteca::Camino {
                    clase: Some(Clase::Peliculas),
                    grupo: None,
                };
            });
            pasar(&mut rt, 0.1);
        }
        if escena == "continuar" {
            rt.update(|s, _| {
                let suyas = s.continuar.tarjetas.iter_mut();
                for sitio in suyas.filter_map(|t| t.sitio.as_mut()) {
                    sitio.ruta = Path::new("/yo/Cine").join(&sitio.ruta);
                }
            });
            pasar(&mut rt, 0.1);
        }
        // La fila de un vídeo es la de su ficha.
        let video = |f: &&Arc<Ficha>| se_hojea(&rt.state, f);
        let filas: Vec<String> = match clave {
            Some(clave) => vec![clave.to_owned()],
            None => {
                let suyas = rt.state.biblioteca.fichas.iter().filter(video);
                suyas.map(|f| format!("e:{}", f.e.id)).collect()
            }
        };
        let fila = filas.iter().find(|c| !a_la_vista(&rt, c).is_empty());
        let fila = fila
            .unwrap_or_else(|| panic!("{escena}: ningún vídeo a la vista"))
            .clone();
        let marco = al(&mut rt, &fila, 0.3);
        pasar(&mut rt, 0.1);
        assert!(rt.state.hojeo.activo(), "{escena}: no se señala");
        llegan(&mut rt, &[]);
        let hojas = a_la_vista(&rt, hoja);
        assert_eq!(hojas.len(), 1, "{escena}");
        if clave.is_none() {
            // Junto a su fila y entera dentro de la ventana.
            let ([_, y, _, alto], [hx, hy, ha, hh]) = (marco, hojas[0].rect);
            assert!(hx >= 0.0 && hx + ha <= 1120.0 && hy >= 0.0 && hy + hh <= 740.0);
            let separa = (hy - y - alto).abs().min((y - hy - hh).abs());
            assert!(separa < 8.0, "{escena}: {:?} de {marco:?}", hojas[0].rect);
        }
        pasar(&mut rt, 1.6);
        assert!(puesto(&rt) >= Some(2), "{escena}: no pasa sola");
        // Al ir a otra sección se va de debajo del puntero sin salir de él.
        rt.update(|s, _| s.ir_a(crate::state::Pantalla::Ajustes));
        pasar(&mut rt, 0.2);
        assert!(!rt.state.hojeo.activo(), "{escena}: sigue sacando");
    }
}

/// De uno empezado, mientras se señala solo se ve una raya, la de por dónde va el puntero. Al irse vuelve la suya.
#[test]
fn mientras_se_senala_solo_hay_una_raya() {
    for (escena, clave, suya) in [
        ("biblioteca-ficha", "hojear", "por-donde-iba"),
        ("continuar", "continuar-imagen", "continuar-visto"),
    ] {
        let mut rt = ventana(escena);
        rt.update(|s, _| {
            let suyas = s.continuar.tarjetas.iter_mut();
            for sitio in suyas.filter_map(|t| t.sitio.as_mut()) {
                sitio.ruta = Path::new("/yo/Cine").join(&sitio.ruta);
            }
        });
        pasar(&mut rt, 0.1);
        let habia = a_la_vista(&rt, suya).len();
        assert!(habia > 0, "{escena}: ninguno empezado");
        al(&mut rt, clave, 0.3);
        pasar(&mut rt, 0.1);
        llegan(&mut rt, &[]);
        pasar(&mut rt, 0.4);
        assert_eq!(a_la_vista(&rt, "por-donde-va").len(), 1, "{escena}");
        assert_eq!(
            a_la_vista(&rt, suya).len(),
            habia - 1,
            "{escena}: dos rayas"
        );
        rt.pointer_move(2.0, 2.0);
        pasar(&mut rt, 0.4);
        assert_eq!(a_la_vista(&rt, suya).len(), habia, "{escena}: no vuelve");
    }
}

/// Con un vídeo y el reproductor de verdad: lo que tarda el primero, lo que gasta, y tres momentos en PNG.
///
/// ```sh
/// UNDALOAD_PROGRAMA=…/undaload UNDALOAD_MPV=…/libmpv.so UNDALOAD_VIDEO=…/x.mkv UNDALOAD_CAPTURAS=/tmp/c \
///   cargo test -p undaload-ui hojear::pruebas::en_vivo -- --ignored --nocapture
/// ```
#[test]
#[ignore = "necesita libmpv y un vídeo"]
fn en_vivo() {
    let de = |cual: &str| PathBuf::from(std::env::var_os(cual).expect(cual));
    let (video, capturas) = (de("UNDALOAD_VIDEO"), de("UNDALOAD_CAPTURAS"));
    let datos = std::env::temp_dir().join(format!("undaload-hojear-{}", std::process::id()));
    let ajustes = HeadlessStepperConfig::default()
        .size(1120.0, 740.0)
        .scale(2.0)
        .scene("biblioteca-rejilla")
        .gpu_timestamps(false);
    let mut v = HeadlessStepper::new(crate::app_aislada(), ajustes).expect("visor");
    let entorno = crate::runtime::Entorno::en(&datos.join("d"), &datos.join("b")).expect("entorno");
    let lanzador = Lanzador {
        programa: de("UNDALOAD_PROGRAMA"),
        biblioteca: de("UNDALOAD_MPV"),
        mudo: true,
        muestra: true,
    };
    let suyo = |id: i64, ruta: &Path| Elemento {
        id,
        ruta: ruta.to_owned(),
        en_carpeta: true,
        tamano: ruta.metadata().expect("vídeo").len(),
        modificado: id,
        ..Elemento::default()
    };
    let e = suyo(1, &video);
    v.update(move |s, _| {
        s.entorno = entorno;
        crate::escenas::poner_en_la_biblioteca(s, vec![e]);
        s.hojeo.de_prueba = Some(lanzador);
    });
    let nombre = video
        .file_stem()
        .expect("nombre")
        .to_string_lossy()
        .into_owned();
    let una = |v: &mut HeadlessStepper<State>, vuelta: &str| {
        for _ in 0..5 {
            v.step_frame().expect("fotograma");
        }
        let r = {
            let rt = v.runtime();
            a_la_vista(rt, "hojear").first().expect("la suya").rect
        };
        let empieza = Instant::now();
        v.runtime_mut().pointer_move(r[0] + 8.0, r[1] + r[3] * 0.5);
        let (mut primero, mut todos) = (None, None);
        while empieza.elapsed() < Duration::from_secs(20) && todos.is_none() {
            v.update(|_, tx| tx.request_poll());
            v.step_frame().expect("fotograma");
            let s = v.state();
            if primero.is_none()
                && s.hojeo
                    .senalado
                    .as_ref()
                    .is_some_and(|x| x.puesto.is_some())
            {
                primero = Some(empieza.elapsed());
            }
            let falta = |t: &Tira| t.momentos.iter().any(|m| matches!(m, Momento::Falta));
            if s.hojeo.tiras.last().is_some_and(|t| !falta(t)) {
                todos = Some(empieza.elapsed());
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        assert!(
            todos.is_some(),
            "{vuelta}: {primero:?}, {:?}",
            v.state().hojeo
        );
        let hay = |t: &Tira| (0..MOMENTOS).filter(|i| t.hay(*i).is_some()).count();
        println!(
            "{nombre} · {vuelta}: el primero a los {:.0?}, todos a los {:.0?}, valen {}",
            primero.expect("alguno"),
            todos.expect("todos"),
            v.state().hojeo.tiras.last().map_or(0, hay)
        );
        r
    };
    una(&mut v, "en frío");
    // El proceso es hijo de este: lo que ha gastado hasta aquí lo dice macOS.
    let hijos = std::process::Command::new("/bin/ps")
        .args(["-o", "ppid=,time=,rss=,comm=", "-ax"])
        .output()
        .expect("ps");
    let yo = std::process::id().to_string();
    for l in String::from_utf8_lossy(&hijos.stdout).lines() {
        if l.trim_start().starts_with(&yo) {
            println!("  gasto: {}", l.trim());
        }
    }
    let r = a_la_vista(v.runtime(), "hojear")
        .first()
        .expect("la suya")
        .rect;
    std::fs::create_dir_all(&capturas).expect("carpeta");
    // El primer movimiento solo dice dónde está el puntero: se elige al pasar de un momento a otro.
    v.runtime_mut().pointer_move(r[0] + 9.0, r[1] + r[3] * 0.5);
    for (n, parte) in [0.12, 0.45, 0.82].into_iter().enumerate() {
        v.runtime_mut()
            .pointer_move(r[0] + r[2] * parte, r[1] + r[3] * 0.5);
        for _ in 0..40 {
            v.update(|_, tx| tx.request_poll());
            v.step_frame().expect("fotograma");
        }
        let (f, _) = v.step_and_read_rgba().expect("captura");
        let png = rune::image::encode_png_rgba8(f.width, f.height, &f.bytes).expect("png");
        std::fs::write(capturas.join(format!("{nombre}-{n}.png")), png).expect("guardar");
    }
    let guardados = std::fs::read_dir(datos.join("d/momentos"));
    let guardados: Vec<_> = guardados.expect("carpeta").flatten().collect();
    let ocupan: u64 = guardados
        .iter()
        .filter_map(|e| Some(e.metadata().ok()?.len()))
        .sum();
    println!(
        "  en el disco: {} archivos, {} KB",
        guardados.len(),
        ocupan / 1024
    );
    // Olvidado lo que hay en memoria: del disco, y con el proceso aún abierto.
    v.runtime_mut().pointer_move(2.0, 2.0);
    v.update(|s, _| {
        s.hojeo.senalado = None;
        s.hojeo.tiras.clear();
    });
    una(&mut v, "del disco");
    v.runtime_mut().pointer_move(2.0, 2.0);
    let carpeta = datos.join("d/momentos");
    v.update(move |s, _| {
        s.hojeo.senalado = None;
        s.hojeo.tiras.clear();
        std::fs::remove_dir_all(carpeta).expect("borrar");
    });
    una(&mut v, "con el proceso abierto");
    drop(v);
    // Lo último que ha salido puede estar guardándose todavía.
    let limpia = (0..40).any(|_| {
        std::thread::sleep(Duration::from_millis(50));
        std::fs::remove_dir_all(&datos).is_ok()
    });
    assert!(limpia, "no se ha podido limpiar {}", datos.display());
}
