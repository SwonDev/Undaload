//! Lo que tarda cada gesto en el hilo de la interfaz con 40.000 archivos y 500 descargas. Se mide el tiempo de
//! procesador de este hilo: con el Mac ocupado, el del reloj no dice nada.
//!
//! De verdad, optimizado: `cargo test --release -p undaload-ui --lib gestos -- --nocapture`.

use std::time::{Duration, Instant};

use undaload_engines::manager::Panorama;
use undaload_engines::store::Descarga;
use undaload_engines::{EngineKind, EstadoDescarga, Transferencia};

use super::*;
use crate::runtime::{self, Evento};

pub(crate) const BASE: &str = "/yo/Undaload";
/// Un fotograma a 120 por segundo.
const TOPE: Duration = Duration::from_millis(8);

/// Lo que lleva gastado este hilo.
fn gastado() -> Duration {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `t` vive durante la llamada, que solo escribe en él.
    unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &raw mut t) };
    Duration::new(t.tv_sec.unsigned_abs(), t.tv_nsec as u32)
}

fn nombre(i: usize) -> String {
    match i % 8 {
        0 | 1 => format!(
            "Series/Serie {:03}/Serie {:03} S{:02}E{:02} 1080p WEB-DL x265.mkv",
            i % 311,
            i % 311,
            i % 7 + 1,
            i / 311 % 24 + 1
        ),
        2 | 3 => format!(
            "Cine/Película número {i} ({}) 1080p BluRay.mkv",
            1950 + i % 70
        ),
        4 | 5 => format!(
            "Música/Artista {}/Disco {}/{:02} Canción {i}.flac",
            i % 97,
            i % 509,
            i / 509 % 20 + 1
        ),
        6 => format!("Fotos/Viaje {}/IMG_{i:05}.jpg", i % 211),
        _ => format!("Libros/Autora {} - Obra {i}.epub", i % 401),
    }
}

pub(crate) fn indice(cuantas: usize) -> Arc<Vec<Ficha>> {
    let raices = [PathBuf::from(BASE)];
    let fichas = (0..cuantas).map(|i| {
        let e = Elemento {
            id: i as i64 + 1,
            ruta: Path::new(BASE).join(nombre(i)),
            en_carpeta: true,
            tamano: 1_000_000 + (i * 7_919 % 900_000) as u64 * 1_000,
            anadido: 1_700_000_000 + (i * 31 % 90_000) as i64,
            modificado: 1_700_000_000,
            ..Elemento::default()
        };
        let l = Lectura::de(&e.ruta, false, &raices);
        Ficha::nueva(e, l)
    });
    Arc::new(fichas.collect())
}

fn descarga(i: usize) -> Descarga {
    Descarga {
        infohash: format!("{i:040x}"),
        nombre: format!("Suelta {i}"),
        motor: EngineKind::Directa,
        estado: EstadoDescarga::Completada,
        progreso: 100.0,
        tamano: Some(1_000_000),
        ruta: Some(format!("/otra/carpeta/Suelta {i}.mkv")),
    }
}

/// Lo que cuentan los motores: 500 terminadas que no están en el índice y una bajando.
pub(crate) fn noticia(vuelta: u64) -> Evento {
    let una = Transferencia {
        infohash: "f".repeat(40),
        nombre: "Una que baja".into(),
        progreso: vuelta as f64 % 100.0,
        estado: EstadoDescarga::Descargando,
        tamano: Some(1 << 30),
        motor: EngineKind::Rqbit,
        velocidad: Some(1_000_000 + vuelta),
        restante: Some(300),
        ruta: None,
        subida: None,
        subido: None,
        pares: Some(9),
        comprobando: false,
    };
    let panorama = Panorama {
        filas: vec![una],
        ..Panorama::default()
    };
    Evento::Motores(Ok((panorama, (0..500).map(descarga).collect())))
}

struct Medidas(Vec<(String, Duration, Duration)>);

impl Medidas {
    /// La mediana y la peor de siete. Cada vez se espera a que acabe lo que se haga aparte.
    fn gesto(&mut self, s: &mut State, que: &str, mut hacer: impl FnMut(&mut State, usize)) {
        let mut veces: Vec<Duration> = (0..7)
            .map(|vez| {
                let antes = gastado();
                hacer(s, vez);
                let hacerlo = gastado() - antes;
                hacerlo.max(asentar(s))
            })
            .collect();
        println!("VECES: {que}: {veces:.1?}");
        veces.sort_unstable();
        self.0.push((que.to_owned(), veces[3], veces[6]));
    }
}

#[test]
fn ningun_gesto_para_la_ventana() {
    let cuantas = if cfg!(debug_assertions) {
        4_000
    } else {
        40_000
    };
    let mut s = State::default();
    let fichas = indice(cuantas);
    s.biblioteca.general = Some(BASE.into());
    s.biblioteca.poner_fichas(fichas.clone());
    s.pantalla = crate::state::Pantalla::Biblioteca;
    s.musica.leida = true;
    poner_al_dia(&mut s);
    asentar(&mut s);
    let mut m = Medidas(Vec::new());
    let mut vuelta = 0;
    m.gesto(&mut s, "llegan noticias de los motores", |s, _| {
        vuelta += 1;
        s.entorno.buzon().enviar(noticia(vuelta));
        runtime::poll(s, 0.0, &mut rune::Tx::default());
    });
    m.gesto(&mut s, "escribir en el buscador", |s, vez| {
        s.biblioteca.buscar = TextEdit::new(["", "o", "p", "pe", "e", "a", "ca"][vez]);
        buscado(s);
    });
    s.biblioteca.buscar = TextEdit::new("");
    buscado(&mut s);
    asentar(&mut s);
    m.gesto(&mut s, "ir a otra sección", |s, vez| {
        let sitios = [Sitio::Clase(Clase::Series), Sitio::Todo];
        ir(s, sitios[vez % 2].clone());
    });
    ir(&mut s, Sitio::Todo);
    asentar(&mut s);
    m.gesto(&mut s, "ordenar", |s, vez| {
        ordenar_por(s, [Orden::Nombre, Orden::Tamano, Orden::Recientes][vez % 3]);
    });
    m.gesto(&mut s, "filtrar lo que está sin abrir", |s, vez| {
        filtrar(s, [Filtro::SinAbrir, Filtro::Todo][vez % 2]);
    });
    m.gesto(&mut s, "filtrar lo que hay que mirar", |s, vez| {
        filtrar(s, [Filtro::PorMirar, Filtro::Todo][vez % 2]);
    });
    filtrar(&mut s, Filtro::Todo);
    asentar(&mut s);
    m.gesto(&mut s, "marcar un favorito", |s, vez| {
        acciones::favorito(s, &[vez as i64 + 1], true);
    });
    m.gesto(&mut s, "marcar algo como visto", |s, vez| {
        crate::vistos::marcar(s, &[vez as i64 * 8 + 3], true);
    });
    m.gesto(&mut s, "desmarcar un capítulo visto", |s, vez| {
        crate::vistos::marcar(s, &[vez as i64 * 8 + 1], false);
    });
    m.gesto(&mut s, "elegirlo todo", |s, _| elegir_todo(s));
    m.gesto(&mut s, "saber qué hay elegido", |s, _| {
        std::hint::black_box(s.biblioteca.elegidos());
    });
    soltar(&mut s);
    let mut indices: Vec<_> = (0..7).map(|_| llega(&fichas)).collect();
    m.gesto(&mut s, "llega el índice", |s, _| {
        let indice = Box::new(indices.pop().expect("uno por vez"));
        let noticia = Evento::Biblioteca(Noticia::Indice(indice));
        s.entorno.buzon().enviar(noticia);
        runtime::poll(s, 0.0, &mut rune::Tx::default());
    });
    m.gesto(&mut s, "decidir qué sale en Spotlight", |s, _| {
        let filas = filas_por_id(s);
        let suyas = s.biblioteca.fichas.iter();
        let salen = suyas.filter(|f| crate::fuera::se_puede_ensenar(s, &filas, f));
        std::hint::black_box(salen.count());
    });
    s.registro = (0..500)
        .map(|i| Descarga {
            nombre: format!("paquete-{i:03}.part5000.rar"),
            ruta: Some(format!("/otra/paquete-{i:03}.part5000.rar")),
            ..descarga(i)
        })
        .collect();
    s.transferencias.clear();
    m.gesto(&mut s, "juntar los trozos de 500 comprimidos", |s, _| {
        std::hint::black_box(crate::comprimidos::juntar(&s.filas()));
    });
    let mut mal = Vec::new();
    for (que, mediana, peor) in &m.0 {
        let ms = |d: &Duration| d.as_secs_f64() * 1_000.0;
        println!(
            "GESTO: {que}: {:.2} ms, y la peor {:.2} ({cuantas} archivos)",
            ms(mediana),
            ms(peor)
        );
        if *mediana > TOPE {
            mal.push(format!("{que}: {:.1} ms", ms(mediana)));
        }
    }
    // Sin optimizar solo se ve que funciona.
    assert!(
        cfg!(debug_assertions) || mal.is_empty(),
        "paran la ventana: {mal:?}"
    );
}

/// Espera a lo que se esté calculando aparte, y dice lo que cuesta ponerlo.
fn asentar(s: &mut State) -> Duration {
    let mut peor = Duration::ZERO;
    let limite = Instant::now() + Duration::from_secs(60);
    while s.biblioteca.sucia || s.biblioteca.calculando() || s.musica.agrupando {
        std::thread::sleep(Duration::from_millis(1));
        let antes = gastado();
        runtime::poll(s, 0.0, &mut rune::Tx::default());
        peor = peor.max(gastado() - antes);
        assert!(Instant::now() < limite, "no acaba de calcularse");
    }
    peor
}

fn llega(fichas: &Arc<Vec<Ficha>>) -> obrero::Indice {
    obrero::Indice {
        preparado: Preparado::de(fichas.iter().cloned()),
        colecciones: vec![],
        carpetas: vec![],
        general: Some(BASE.into()),
        vueltas: vec![],
        vueltas_nuevas: false,
        saber: super::obras::Saber::default(),
        llevados: vec![],
        hasta: u64::MAX,
    }
}

/// Lo que tarda en verse que se ha dicho que sí: lo que hace el hilo de la ventana al confirmar.
#[test]
fn confirmar_que_se_tiran_quinientas_no_para_la_ventana() {
    let cuantas = if cfg!(debug_assertions) {
        4_000
    } else {
        40_000
    };
    let mut mal = Vec::new();
    for n in [7, 50, 500] {
        for biblioteca in [true, false] {
            let mut s = State::default();
            s.biblioteca.general = Some(BASE.into());
            s.biblioteca.poner_fichas(indice(cuantas));
            s.musica.leida = true;
            s.registro = (0..500).map(descarga).collect();
            s.pantalla = if biblioteca {
                crate::state::Pantalla::Biblioteca
            } else {
                crate::state::Pantalla::Descargas
            };
            poner_al_dia(&mut s);
            asentar(&mut s);
            let antes = gastado();
            if biblioteca {
                let ids: Vec<i64> = (1..=n as i64).collect();
                acciones::tirar(&mut s, &ids);
            } else {
                let ids = (0..n).map(|i| descarga(i).infohash).collect();
                runtime::quitar_varias(&mut s, ids, true);
            }
            std::hint::black_box(s.filas_a_la_vista());
            let tarda = gastado() - antes;
            let donde = if biblioteca {
                "Biblioteca"
            } else {
                "Descargas"
            };
            println!(
                "CONFIRMAR: {n} en {donde}: {:.2} ms",
                tarda.as_secs_f64() * 1_000.0
            );
            if tarda > TOPE {
                mal.push(format!("{n} en {donde}: {tarda:.1?}"));
            }
        }
    }
    // Sin optimizar solo se ve que funciona.
    assert!(
        cfg!(debug_assertions) || mal.is_empty(),
        "paran la ventana: {mal:?}"
    );
}

/// Añadir una carpeta con miles: lo primero sale enseguida, y mientras se lee no se para la ventana.
#[test]
fn una_carpeta_con_miles_se_llena_a_la_vista() {
    let cuantas: Vec<usize> = match std::env::var("UNDALOAD_MEDIR") {
        Ok(_) => vec![76, 20_000],
        Err(_) => vec![76, 1_500],
    };
    let mut mal = Vec::new();
    for n in cuantas {
        let base = std::env::temp_dir().join(format!("undaload-miles-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        for i in 0..n {
            let ruta = base.join(nombre(i));
            std::fs::create_dir_all(ruta.parent().unwrap()).unwrap();
            std::fs::write(ruta, b"").unwrap();
        }
        let mut s = State {
            entorno: crate::runtime::Entorno::aislado(),
            ..State::default()
        };
        obrero::empezar(&mut s);
        s.pantalla = crate::state::Pantalla::Biblioteca;
        s.musica.leida = true;
        let pasa = |s: &mut State| {
            std::thread::sleep(Duration::from_millis(4));
            let antes = gastado();
            runtime::poll(s, 0.0, &mut rune::Tx::default());
            gastado() - antes
        };
        let limite = Instant::now() + Duration::from_secs(120);
        while !s.biblioteca.cargada {
            pasa(&mut s);
            assert!(Instant::now() < limite, "no se lee la base");
        }
        let empieza = Instant::now();
        acciones::anadir_carpetas(&mut s, vec![base.canonicalize().unwrap()]);
        let (mut primera, mut peor) = (None, Duration::ZERO);
        while s.biblioteca.fichas.len() < n || s.biblioteca.mirando || s.biblioteca.calculando() {
            peor = peor.max(pasa(&mut s));
            if primera.is_none() && !s.biblioteca.entradas.is_empty() {
                primera = Some((empieza.elapsed(), s.biblioteca.fichas.len()));
            }
            assert!(Instant::now() < limite, "van {}", s.biblioteca.fichas.len());
        }
        let (primera, con) = primera.expect("algo se ve");
        println!(
            "CARPETA: {n}: lo primero a los {primera:.0?} con {con}, todas a los {:.0?}; el fotograma más largo, {peor:.1?}",
            empieza.elapsed()
        );
        if peor > TOPE {
            mal.push(format!("{n}: {peor:.1?}"));
        }
        let _ = std::fs::remove_dir_all(&base);
    }
    assert!(
        cfg!(debug_assertions) || mal.is_empty(),
        "paran la ventana: {mal:?}"
    );
}
