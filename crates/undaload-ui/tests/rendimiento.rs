//! Pruebas de medida y aviso de regresiones graves.
//!
//! Ejecutar en `--release` con `--nocapture` (o mediante `scripts/medir.sh`) para obtener cifras
//! reales. Los umbrales son amplios para no fallar cuando el Mac está ocupado.

use undaload_encierro as _;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use undaload_engines::amule::ResultadoEd2k;
use undaload_engines::manager::Panorama;
use undaload_engines::store::{Descarga, Store};
use undaload_engines::{EngineKind, EstadoDescarga, Transferencia};
use undaload_sources::hash::InfoHash;
use undaload_sources::hit::SearchHit;
use undaload_sources::{Category, SourceKind};
use undaload_ui::consultor::{self, FUENTES, Filtros};
use undaload_ui::runtime::{self, Evento, huella_instantanea};
use undaload_ui::state::{Busqueda, Respuesta, Resultado, State};
use undaload_ui::vista::brillos::Brillos;
use undaload_ui::vista::marea::{Mar, Oceano};

fn hash_num(n: usize) -> String {
    format!("{n:040x}")
}

fn transferencia_num(n: usize) -> Transferencia {
    let estado = match n % 10 {
        0 | 1 => EstadoDescarga::Descargando,
        2 => EstadoDescarga::EnCola,
        3 => EstadoDescarga::Pausada,
        4 => EstadoDescarga::Error,
        _ => EstadoDescarga::Completada,
    };
    Transferencia {
        infohash: hash_num(n),
        nombre: format!("Archivo de prueba numero {n:04} 1080p BluRay x265"),
        progreso: ((n * 17) % 100) as f64,
        estado,
        tamano: Some(1_073_741_824 + n as u64 * 1024),
        motor: if n.is_multiple_of(3) {
            EngineKind::Amule
        } else {
            EngineKind::Rqbit
        },
        velocidad: (estado == EstadoDescarga::Descargando).then_some(512_000 + n as u64),
        restante: (estado == EstadoDescarga::Descargando).then_some(120 + n as u64),
        ruta: Some(PathBuf::from(format!("/tmp/undaload-med/{n:04}.mkv"))),
        subida: Some(32_000),
        subido: Some(n as u64 * 4096),
        pares: Some((n % 60) as u32),
        comprobando: false,
    }
}

fn descarga_num(n: usize) -> Descarga {
    let estado = match n % 10 {
        0 | 1 => EstadoDescarga::Descargando,
        2 => EstadoDescarga::EnCola,
        3 => EstadoDescarga::Pausada,
        4 => EstadoDescarga::Error,
        _ => EstadoDescarga::Completada,
    };
    Descarga {
        infohash: hash_num(n),
        nombre: format!("Archivo de prueba numero {n:04} 1080p BluRay x265"),
        motor: if n.is_multiple_of(3) {
            EngineKind::Amule
        } else {
            EngineKind::Rqbit
        },
        estado,
        progreso: ((n * 17) % 100) as f64,
        tamano: Some(1_073_741_824 + n as u64 * 1024),
        ruta: Some(format!("/tmp/undaload-med/{n:04}.mkv")),
    }
}

fn resultado_num(n: usize, source: SourceKind) -> Resultado {
    let hex = hash_num(n);
    let mut hit = SearchHit {
        title: format!("Pelicula de prueba {n:04} (2025) 1080p Castellano"),
        source,
        category: Category::Movies,
        category_code: None,
        infohash: InfoHash::from_hex(&hex),
        magnet: None,
        torrent_url: None,
        descarga_directa: None,
        idioma: undaload_sources::idioma::Idioma::Castellano,
        trackers: vec![],
        size: Some(2_000_000_000 + n as u64 * 4096),
        seeders: Some((n * 37 % 500) as u64),
        leechers: Some((n % 40) as u64),
        file_count: Some(3),
        grabs: None,
        added: Some(1_790_000_000 - n as i64 * 60),
        imdb_id: None,
        sha256s: vec![],
        quality: None,
        source_url: None,
        private: false,
        trusted: None,
        tambien_en: vec![],
        video: None,
        procedencia: Default::default(),
    };
    hit.ensure_magnet();
    Resultado {
        hit,
        gente: undaload_ui::recuento::Cuenta::default(),
        score: 0.0,
        proyecto: None,
        juego: None,
        archivos: vec![],
        ficha: undaload_sources::obra::Ficha::default(),
        otros_nombres: vec![],
        aviso: None,
    }
}

/// Con miles se ordenan aparte: hasta que la lista está puesta.
fn hasta_que_este(s: &mut State) {
    while !s.lista_al_dia() {
        runtime::poll(s, 0.0, &mut rune::Tx::default());
        std::thread::sleep(Duration::from_micros(200));
    }
}

fn estado_con_descargas(vivas: usize, registro: usize) -> State {
    let mut s = State::default();
    s.transferencias = (0..vivas).map(transferencia_num).collect();
    s.registro = (0..registro).map(descarga_num).collect();
    s
}

#[test]
fn medir_y_comprobar_carga_principal() {
    // 1. State::filas() con 1.000 vivas y 2.000 en registro (1.000 solapadas + 1.000 históricas).
    let s = estado_con_descargas(1_000, 2_000);
    let t0 = Instant::now();
    let filas = s.filas();
    let d_filas = t0.elapsed();
    assert_eq!(filas.len(), 2_000);
    println!(
        "MEDIDA: state_filas_2000 = {:.3} ms",
        d_filas.as_secs_f64() * 1000.0
    );

    // 2. descarga_de() para 30 filas visibles con 2.000 descargas.
    let visibles: Vec<Resultado> = (0..30)
        .map(|i| resultado_num(i * 60, SourceKind::OTRA_DE_MUESTRA))
        .collect();
    let t0 = Instant::now();
    let mut halladas = 0usize;
    for r in &visibles {
        if s.descarga_de(r).is_some() {
            halladas += 1;
        }
    }
    let d_descarga_de = t0.elapsed();
    assert_eq!(halladas, 30);
    println!(
        "MEDIDA: state_descarga_de_30x2000 = {:.3} ms",
        d_descarga_de.as_secs_f64() * 1000.0
    );

    // 3. reordenar() una sola vez con 5.000 resultados brutos.
    let brutos: Vec<Resultado> = (0..5_000)
        .map(|i| resultado_num(i, FUENTES[i % FUENTES.len()]))
        .collect();
    let mut sb = State::default();
    sb.busqueda = Some(Busqueda {
        id: 1,
        texto: "pelicula prueba".to_owned(),
        filtros: Filtros::default(),
        fuentes: FUENTES.iter().map(|k| (*k, Respuesta::Esperando)).collect(),
        brutos,
        ..Busqueda::default()
    });
    let t0 = Instant::now();
    sb.reordenar();
    hasta_que_este(&mut sb);
    let d_reordenar = t0.elapsed();
    assert!(!sb.resultados.is_empty());
    println!(
        "MEDIDA: reordenar_5000 = {:.3} ms ({} visibles)",
        d_reordenar.as_secs_f64() * 1000.0,
        sb.resultados.len()
    );

    // 4. Búsqueda con 27 fuentes contestando en ráfaga (200 resultados cada una = 5.400 brutos).
    let mut sr = State::default();
    sr.busqueda = Some(Busqueda {
        id: 42,
        texto: "pelicula prueba".to_owned(),
        filtros: Filtros::default(),
        fuentes: FUENTES.iter().map(|k| (*k, Respuesta::Esperando)).collect(),
        brutos: Vec::new(),
        ..Busqueda::default()
    });
    let lotes: Vec<(SourceKind, Vec<Resultado>)> = FUENTES
        .iter()
        .enumerate()
        .map(|(fi, &k)| {
            let items = (0..200).map(|j| resultado_num(fi * 200 + j, k)).collect();
            (k, items)
        })
        .collect();
    let t0 = Instant::now();
    for (kind, mas) in lotes {
        runtime::aplicar(
            &mut sr,
            Evento::Fuente {
                busqueda: 42,
                kind,
                respuesta: Ok(mas),
            },
        );
    }
    // Al terminar la ráfaga, `poll()` llama a `asegurar_resultados()` una sola vez.
    sr.asegurar_resultados();
    hasta_que_este(&mut sr);
    let d_27_fuentes = t0.elapsed();
    assert!(!sr.resultados.is_empty());
    println!(
        "MEDIDA: busqueda_27_fuentes_5400 = {:.3} ms",
        d_27_fuentes.as_secs_f64() * 1000.0
    );

    // 5. SQLite con 2.000 descargas: listar() vs contar_descargando().
    let store = Store::en_memoria().expect("store");
    for i in 0..2_000 {
        store.alta(&descarga_num(i)).expect("alta");
    }
    let t0 = Instant::now();
    let cont_listar = store
        .listar()
        .expect("listar")
        .into_iter()
        .filter(|d| d.estado == EstadoDescarga::Descargando)
        .count();
    let d_listar = t0.elapsed();
    let t0 = Instant::now();
    let cont_sql = store.contar_descargando().expect("contar");
    let d_contar = t0.elapsed();
    assert_eq!(cont_listar, cont_sql as usize);
    println!(
        "MEDIDA: store_listar_2000 = {:.3} ms | store_contar_descargando_2000 = {:.3} ms ({cont_sql} bajando)",
        d_listar.as_secs_f64() * 1000.0,
        d_contar.as_secs_f64() * 1000.0
    );

    // 6. Huella de instantánea: format!("{:?}") frente a hash estructural sin asignaciones.
    let instantanea = (s.transferencias.clone(), s.registro.clone());
    let t0 = Instant::now();
    let huella_dbg = format!("{instantanea:?}");
    let d_debug = t0.elapsed();
    let panorama_ok = Ok((
        Panorama {
            motores: vec![EngineKind::Rqbit, EngineKind::Amule],
            filas: instantanea.0,
            fallos: Vec::new(),
            cola: Vec::new(),
            ..Panorama::default()
        },
        instantanea.1,
    ));
    let motivos = HashMap::new();
    let propias = std::collections::HashSet::new();
    let t0 = Instant::now();
    let h1 = huella_instantanea(&panorama_ok, &motivos, &propias);
    let d_hash = t0.elapsed();
    assert_eq!(h1, huella_instantanea(&panorama_ok, &motivos, &propias));
    println!(
        "MEDIDA: huella_debug_2000 = {:.3} ms ({} bytes) | huella_hash_2000 = {:.3} ms",
        d_debug.as_secs_f64() * 1000.0,
        huella_dbg.len(),
        d_hash.as_secs_f64() * 1000.0
    );

    // 7. Animaciones: oculta/minimizada, reducida y bajamar no trabajan.
    let mut oceano = Oceano::default();
    assert!(!oceano.avanzar(1.0, None), "sin agua no debe trabajar");
    assert!(
        !oceano.avanzar(1.0, Some(Mar::Bajamar)),
        "en bajamar no debe trabajar"
    );
    oceano.quieto.set(true);
    assert!(
        !oceano.avanzar(1.0, Some(Mar::Oleaje)),
        "con reducir movimiento no debe trabajar"
    );

    let mut brillos = Brillos::default();
    assert!(
        !brillos.avanzar(1.0, false, false, false),
        "sin haz ni onda no debe trabajar"
    );
    brillos.estallar(Some([100.0, 100.0]));
    assert!(
        !brillos.avanzar(1.0, true, true, true),
        "con reducir movimiento no debe trabajar"
    );

    // Márgenes amplios para avisar de regresiones graves sin fallar si el Mac está ocupado.
    if !cfg!(debug_assertions) {
        assert!(
            d_filas < Duration::from_millis(50),
            "filas() demasiado lenta: {d_filas:?}"
        );
        assert!(
            d_descarga_de < Duration::from_millis(50),
            "descarga_de() x30 demasiado lenta: {d_descarga_de:?}"
        );
        assert!(
            d_reordenar < Duration::from_millis(900),
            "reordenar(5000) demasiado lenta: {d_reordenar:?}"
        );
        assert!(
            d_27_fuentes < Duration::from_millis(1_500),
            "27 fuentes en ráfaga demasiado lento: {d_27_fuentes:?}"
        );
        assert!(
            d_contar < Duration::from_millis(20),
            "contar_descargando() demasiado lenta: {d_contar:?}"
        );
        assert!(
            d_hash < Duration::from_millis(20),
            "huella_instantanea() demasiado lenta: {d_hash:?}"
        );
    } else {
        let _ = Duration::ZERO;
    }
}

/// 5.000 resultados repartidos en obras de varias copias: ordenar, agrupar, abrir una y pintar.
/// Una búsqueda ya contestada con cuatro copias y pico de cada obra, aún sin ordenar.
fn buscando(total: usize) -> State {
    let brutos: Vec<Resultado> = (0..total)
        .map(|n| {
            let mut r = resultado_num(n, SourceKind::OTRA_DE_MUESTRA);
            r.hit.title = format!(
                "Pelicula de prueba {:04} (2025) {} Castellano",
                n % (total * 6 / 25),
                ["720p", "1080p", "2160p"][n % 3]
            );
            r
        })
        .collect();
    let brutos = undaload_ui::consultor::preparar(
        brutos,
        "pelicula de prueba",
        &[],
        None,
        &Filtros::default(),
    );
    let mut s = State::default();
    s.busqueda = Some(Busqueda {
        id: 1,
        texto: "pelicula de prueba".into(),
        fuentes: vec![(SourceKind::OTRA_DE_MUESTRA, Respuesta::Lista(total))],
        brutos,
        asentada: true,
        ..Busqueda::default()
    });
    s
}

/// Lo que tarda en pintarse la lista, de media, ya en marcha.
fn fotograma_de(busqueda: Option<Busqueda>, resultados: Vec<Resultado>) -> Duration {
    let mut rt =
        undaload_ui::app_aislada().headless_runtime((1120.0, 740.0), rune::Env::new(true, 1.0));
    rt.state.busqueda = busqueda;
    rt.state.resultados = resultados;
    rt.state.reagrupar();
    for _ in 0..3 {
        rt.frame(0.016);
    }
    let t0 = Instant::now();
    for _ in 0..20 {
        rt.frame(0.016);
    }
    t0.elapsed() / 20
}

#[test]
fn medir_y_comprobar_cinco_mil_resultados() {
    let mut s = buscando(5_000);
    let t0 = Instant::now();
    s.reordenar();
    hasta_que_este(&mut s);
    let primera = t0.elapsed();
    let t0 = Instant::now();
    s.reordenar();
    hasta_que_este(&mut s);
    let fija = t0.elapsed();
    assert_eq!(s.resultados.len(), 5_000);
    assert_eq!(s.grupos.len(), 1_200, "una fila por obra");
    let copias: usize = s.grupos.iter().map(|g| g.copias.len()).sum();
    assert_eq!(copias, 5_000, "no se pierde ninguna copia");
    // Las copias de la primera salen abiertas; se abre la segunda.
    let con_la_primera = 1_200 + s.grupos[0].copias.len();
    assert_eq!(s.lineas.len(), con_la_primera);
    let clave = s.grupos[1].clave.clone();
    let t0 = Instant::now();
    s.alternar_obra(&clave);
    let abrir = t0.elapsed();
    assert_eq!(s.lineas.len(), con_la_primera + s.grupos[1].copias.len());

    let fotograma = fotograma_de(s.busqueda, s.resultados);
    // La misma pantalla con pocos, en el mismo proceso: con el Mac cargado suben los dos.
    let mut pocos = buscando(200);
    pocos.reordenar();
    let base = fotograma_de(pocos.busqueda, pocos.resultados);
    println!(
        "MEDIDA: resultados_5000 reordenar = {:.1} ms | ya fija = {:.1} ms | abrir obra = {:.3} ms | fotograma = {:.2} ms | con 200 = {:.2} ms",
        primera.as_secs_f64() * 1000.0,
        fija.as_secs_f64() * 1000.0,
        abrir.as_secs_f64() * 1000.0,
        fotograma.as_secs_f64() * 1000.0,
        base.as_secs_f64() * 1000.0
    );
    // Holgados: en depuración y con el Mac ocupado. Lo que se vigila es que nada sea cuadrático.
    assert!(primera < Duration::from_secs(3), "{primera:?}");
    assert!(abrir < Duration::from_millis(100), "{abrir:?}");
    // Veinticinco veces más resultados no pueden costar veinticinco veces más por fotograma.
    assert!(fotograma < base * 4, "{fotograma:?} frente a {base:?}");
}

/// Con 5.000 ya en la lista llegan 100 más: lo que tarda en estar todo en su sitio, que es lo que la
/// ventana se queda parada. Y lo mismo la primera vez, con 200.
#[test]
fn medir_lo_que_cuesta_que_lleguen_mas() {
    let llegan = |s: &mut State, desde: usize| {
        let mas = undaload_ui::consultor::preparar(
            (desde..desde + 100)
                .map(|n| resultado_num(n, SourceKind::DE_MUESTRA))
                .collect(),
            "pelicula de prueba",
            &[],
            None,
            &Filtros::default(),
        );
        let t0 = Instant::now();
        runtime::aplicar(s, Evento::Parcial { busqueda: 1, mas });
        s.asegurar_resultados();
        hasta_que_este(s);
        t0.elapsed()
    };
    let mut muchos = buscando(5_000);
    muchos.reordenar();
    hasta_que_este(&mut muchos);
    let mut pocos = buscando(200);
    let t0 = Instant::now();
    pocos.reordenar();
    let primera = t0.elapsed();
    let mut tandas: Vec<Duration> = (0..5)
        .map(|i| llegan(&mut muchos, 10_000 + i * 100))
        .collect();
    tandas.sort_unstable();
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    println!(
        "MEDIDA: primera_pantalla_200 = {:.1} ms | llegan_100_a_5000 = {:.1} ms (peor {:.1})",
        ms(primera),
        ms(tandas[2]),
        ms(tandas[4])
    );
    assert_eq!(muchos.resultados.len(), 5_500);
    if !cfg!(debug_assertions) {
        assert!(tandas[2] < Duration::from_millis(100), "{tandas:?}");
    }
}

/// Lo que da eD2k con una palabra corriente: tres mil archivos que llegan por tandas y luego cambian.
#[test]
fn miles_de_archivos_de_ed2k_no_paran_la_lista() {
    let archivo = |i: usize, fuentes: u64| ResultadoEd2k {
        hash: format!("{i:032x}"),
        nombre: format!("Concierto {i} de Beethoven, sinfonía {}.mp3", i % 9),
        tamano: 5_000_000 + i as u64,
        fuentes: Some(fuentes),
        completas: 1,
        enlace: format!(
            "ed2k://|file|Concierto {i}.mp3|{}|{i:032X}|/",
            5_000_000 + i
        ),
        otros_nombres: vec![format!("beethoven_{i}.mp3"), format!("LvB {i}.mp3")],
        aviso: None,
    };
    let t = Instant::now();
    consultor::aprender_a_leer();
    println!(
        "MEDIDA: aprender_a_leer, una vez al abrir = {:.0} ms",
        t.elapsed().as_secs_f64() * 1000.0
    );
    let filtros = Filtros::default();
    let mut s = State::default();
    s.busqueda = Some(Busqueda {
        id: 1,
        texto: "beethoven".to_owned(),
        ..Busqueda::default()
    });
    let (mut preparar, mut poner, mut ordenar) = (0.0_f64, 0.0_f64, 0.0_f64);
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
    for (desde, fuentes) in [(0, 1), (1_000, 1), (2_000, 1), (0, 9)] {
        let t = Instant::now();
        let dados = (desde..desde + 1_000)
            .map(|i| archivo(i, fuentes))
            .collect();
        let tanda = consultor::preparar_ed2k(dados, "beethoven", None, &filtros);
        preparar = preparar.max(ms(t));
        assert!(tanda.vetados.is_empty());
        let t = Instant::now();
        s.busqueda.as_mut().expect("hay").poner_al_dia(tanda);
        poner = poner.max(ms(t));
        let t = Instant::now();
        s.reordenar();
        hasta_que_este(&mut s);
        ordenar = ordenar.max(ms(t));
    }
    assert_eq!(s.resultados.len(), 3_000);
    println!(
        "MEDIDA: ed2k_3000 preparar 1000 (aparte) = {preparar:.1} ms | poner = {poner:.1} ms | reordenar = {ordenar:.1} ms"
    );
}

/// Lo que tarda un fotograma de una escena mientras se desliza una de sus partes: la mediana y el p95.
fn fotogramas_deslizando(nombre: &str, donde: &str) -> (Duration, Duration) {
    fotogramas_con(nombre, donde, |_| {})
}

/// Lo mismo, cambiando antes algo de la escena.
fn fotogramas_con(
    nombre: &str,
    donde: &str,
    cambiar: impl FnOnce(&mut State),
) -> (Duration, Duration) {
    let (_, escena) = undaload_ui::escenas::ESCENAS
        .iter()
        .find(|(n, _)| *n == nombre)
        .expect("escena");
    let mut rt =
        undaload_ui::app_aislada().headless_runtime((1120.0, 740.0), rune::Env::new(true, 2.0));
    escena(&mut rt.state);
    cambiar(&mut rt.state);
    for i in 0..10 {
        rt.frame(f64::from(i) * 0.016);
    }
    let tira = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(donde))
        .expect("lo que se desliza")
        .rect;
    let (x, y) = (tira[0] + 100.0, tira[1] + 60.0);
    let mut tiempos: Vec<Duration> = (0..120)
        .map(|_| {
            let antes = Instant::now();
            rt.wheel(x, y, -90.0);
            rt.frame(0.016);
            antes.elapsed()
        })
        .collect();
    tiempos.sort_unstable();
    (tiempos[60], tiempos[113])
}

/// Con quinientas a medias se desliza igual que con cinco.
#[test]
fn la_tira_de_continuar_se_desliza_igual_con_quinientas() {
    let (pocas, _) = fotogramas_deslizando("continuar", "continuar-tira");
    let (muchas, peor) = fotogramas_deslizando("continuar-muchas", "continuar-tira");
    println!("fotograma deslizando: {pocas:?} con cinco, {muchas:?} con quinientas (p95 {peor:?})");
    assert!(
        muchas < pocas * 3 + Duration::from_millis(4),
        "{muchas:?} frente a {pocas:?}"
    );
    if !cfg!(debug_assertions) {
        assert!(peor < Duration::from_millis(16), "{peor:?}");
    }
}

/// Descargas con mil en la lista, también con todas elegidas y buscando entre ellas. Se compara con cien: con las
/// que caben en la ventana no entra ninguna fila nueva, y no dice lo que cuesta deslizar.
#[test]
fn descargas_se_desliza_con_mil() {
    let (cien, _) = fotogramas_con("mil-descargas", "lista-descargas", |s| {
        s.transferencias.truncate(100);
    });
    for escena in [
        "mil-descargas",
        "mil-descargas-elegidas",
        "mil-descargas-buscar",
    ] {
        let (muchas, peor) = fotogramas_deslizando(escena, "lista-descargas");
        println!("{escena}: {muchas:?} por fotograma (p95 {peor:?}); con cien, {cien:?}");
        assert!(
            muchas < cien * 3 / 2 + Duration::from_millis(1),
            "{escena}: {muchas:?} frente a {cien:?}"
        );
        if !cfg!(debug_assertions) {
            assert!(peor < Duration::from_millis(16), "{escena}: {peor:?}");
        }
    }
}

/// La Biblioteca con diez mil archivos, bajando sin parar: en la rejilla y en la lista.
#[test]
fn la_biblioteca_se_desliza_con_diez_mil() {
    let (pocas, _) = fotogramas_deslizando("biblioteca-rejilla", "biblioteca-lista");
    for escena in ["biblioteca-diez-mil", "biblioteca-diez-mil-lista"] {
        let (muchas, peor) = fotogramas_deslizando(escena, "biblioteca-lista");
        println!("{escena}: {muchas:?} por fotograma (p95 {peor:?}); con 34, {pocas:?}");
        assert!(
            muchas < pocas * 3 + Duration::from_millis(4),
            "{escena}: {muchas:?} frente a {pocas:?}"
        );
        if !cfg!(debug_assertions) {
            assert!(peor < Duration::from_millis(16), "{escena}: {peor:?}");
        }
    }
}

/// Mide la Biblioteca con mil fichas, usando el mismo contenido y la misma lista que el caso de diez mil.
#[test]
#[ignore = "medición; repetir cinco veces en --release"]
fn la_biblioteca_se_desliza_con_mil() {
    let (mediana, p95) = fotogramas_con("biblioteca-diez-mil-lista", "biblioteca-lista", |s| {
        let fichas: Vec<_> = s
            .biblioteca
            .fichas
            .iter()
            .take(1_000)
            .map(|f| f.as_ref().clone())
            .collect();
        assert_eq!(fichas.len(), 1_000);
        s.biblioteca.poner_fichas(Arc::new(fichas));
    });
    println!(
        "MEDIDA biblioteca_mil: {:.3} ms por fotograma, p95 {:.3} ms",
        mediana.as_secs_f64() * 1_000.0,
        p95.as_secs_f64() * 1_000.0,
    );
}

/// Lo que se hace en el hilo de la ventana con diez mil: recibir el índice, filtrar y buscar a cada letra. Tiene
/// que caber en un fotograma; lo demás se calcula aparte.
#[test]
fn la_biblioteca_filtra_y_busca_diez_mil_en_un_fotograma() {
    use undaload_ui::biblioteca::{self, Filtro, Noticia, Preparado, obrero::Indice};
    let (_, escena) = undaload_ui::escenas::ESCENAS
        .iter()
        .find(|(n, _)| *n == "biblioteca-diez-mil")
        .expect("escena");
    let mut s = State::default();
    escena(&mut s);
    let suyas = s.biblioteca.fichas.iter();
    let fichas: Vec<_> = suyas.map(|f| f.as_ref().clone()).collect();
    let mut medir = |que: &str, hacer: &dyn Fn(&mut State)| {
        let mut tiempos: Vec<Duration> = (0..21)
            .map(|_| {
                let antes = Instant::now();
                hacer(&mut s);
                biblioteca::poner_al_dia(&mut s);
                let mut parada = antes.elapsed();
                while s.biblioteca.calculando() {
                    std::thread::sleep(Duration::from_millis(1));
                    let antes = Instant::now();
                    runtime::poll(&mut s, 0.0, &mut rune::Tx::default());
                    parada = parada.max(antes.elapsed());
                }
                parada
            })
            .collect();
        tiempos.sort_unstable();
        println!(
            "biblioteca, 10.000, {que}: {:?} (peor {:?})",
            tiempos[10], tiempos[20]
        );
        if !cfg!(debug_assertions) {
            assert!(tiempos[10] < Duration::from_millis(8), "{que}: {tiempos:?}");
        }
    };
    let llegan = std::cell::RefCell::new(Vec::new());
    llegan.borrow_mut().extend((0..21).map(|_| Indice {
        preparado: Preparado::de(fichas.iter().cloned()),
        colecciones: vec![],
        carpetas: vec![],
        general: None,
        vueltas: vec![],
        vueltas_nuevas: false,
        saber: Default::default(),
        llevados: vec![],
        hasta: u64::MAX,
    }));
    medir("recibir el índice", &|s| {
        let indice = llegan.borrow_mut().pop().expect("uno por vez");
        let noticia = Noticia::Indice(Box::new(indice));
        runtime::aplicar(s, Evento::Biblioteca(noticia));
    });
    medir("filtrar", &|s| {
        let otro = if s.biblioteca.filtro == Filtro::Todo {
            Filtro::TODOS[1]
        } else {
            Filtro::Todo
        };
        biblioteca::filtrar(s, otro);
    });
    medir("buscar", &|s| {
        let otra = if s.biblioteca.buscar.text == "no" {
            "not"
        } else {
            "no"
        };
        s.biblioteca.buscar = rune::TextEdit::new(otra);
        biblioteca::buscado(s);
    });
}

/// Lo más que se para la ventana mientras se ordenan diez mil resultados, y mientras se escribe con la lista
/// puesta.
#[test]
fn diez_mil_resultados_no_paran_la_ventana() {
    let mut s = buscando(10_000);
    // Lo que más se para en cada vuelta; de todas, la mejor: lo demás es lo ocupado que esté el Mac.
    let vuelta = |_| {
        let t0 = Instant::now();
        s.reordenar();
        let mut parada = t0.elapsed();
        while !s.lista_al_dia() {
            let t0 = Instant::now();
            runtime::poll(&mut s, 0.0, &mut rune::Tx::default());
            parada = parada.max(t0.elapsed());
            std::thread::sleep(Duration::from_millis(1));
        }
        parada
    };
    let parada = (0..8).map(vuelta).min().expect("vueltas");
    assert_eq!(s.resultados.len(), 10_000);
    println!(
        "MEDIDA: resultados_10000 lo_que_se_para_la_ventana = {:.1} ms",
        parada.as_secs_f64() * 1000.0
    );
    if !cfg!(debug_assertions) {
        assert!(parada < Duration::from_millis(8), "{parada:?}");
    }
}

/// Lo mismo con diez mensajes que con diez mil: escribir una letra, preparar lo que se envía y mirar si hay
/// algo que guardar.
#[test]
fn una_conversacion_larga_cuesta_lo_mismo_que_una_corta() {
    use undaload_ui::state::{Mensaje, Pantalla, Rol};
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    let medir = |cuantos: usize| {
        let mut rt =
            undaload_ui::app_aislada().headless_runtime((1120.0, 740.0), rune::Env::new(true, 1.0));
        rt.state.pantalla = Pantalla::Asistente;
        let dicho = |i: usize| {
            let rol = if i.is_multiple_of(2) {
                Rol::Usuario
            } else {
                Rol::Asistente
            };
            Mensaje::nuevo(
                rol,
                format!("Mensaje {i}, una frase corriente que ocupa más de un renglón."),
            )
        };
        rt.state.mensajes = (0..cuantos).map(dicho).collect::<Vec<_>>().into();
        for _ in 0..6 {
            rt.frame(0.016);
        }
        let mejor = |hacer: &mut dyn FnMut()| {
            let vez = |_| {
                let t0 = Instant::now();
                hacer();
                t0.elapsed()
            };
            (0..30).map(vez).min().expect("medidas")
        };
        let mut n = 0;
        let pintar = mejor(&mut || {
            n += 1;
            rt.update(move |s, _| s.borrador = rune::TextEdit::new(format!("{n}")));
            rt.frame(0.016);
        });
        let s = &rt.state;
        let preparar = mejor(&mut || {
            std::hint::black_box(undaload_ui::chat::mensajes(&s.mensajes, &[], &[]));
        });
        println!(
            "MEDIDA: conversacion_{cuantos} pintar = {:.2} ms | preparar = {:.3} ms",
            ms(pintar),
            ms(preparar)
        );
        (pintar, preparar)
    };
    let (corta, larga) = (medir(10), medir(10_000));
    // Con diez aún no se llena la pantalla: por eso no se exige lo mismo justo.
    let tope = |d: Duration| d * 6 + Duration::from_micros(500);
    assert!(larga.0 < tope(corta.0), "{larga:?} frente a {corta:?}");
    assert!(larga.1 < tope(corta.1), "{larga:?} frente a {corta:?}");
}

/// Cinco mil resultados con su miniatura cada uno, bajando sin parar. Aquí se componen en el propio fotograma,
/// que es lo peor que puede pasar: en la app las hace otro hilo.
#[test]
fn los_resultados_se_deslizan_con_sus_miniaturas() {
    let (normal, peor) = fotogramas_deslizando("carga-resultados", "lineas");
    println!("MEDIDA: resultados deslizando = {normal:?} por fotograma (p95 {peor:?})");
    // El p95 solo se enseña: con el Mac ocupado sube igual sin ninguna miniatura.
    if !cfg!(debug_assertions) {
        assert!(normal < Duration::from_millis(16), "{normal:?}");
    }
}

/// Doscientos ejemplos en fila, pasando sin parar: solo se montan los que se ven.
#[test]
fn doscientos_ejemplos_se_deslizan_igual_que_siete() {
    let (pocos, _) = fotogramas_deslizando("resultado-civitai-entera", "fila-de-ejemplos");
    let (muchos, peor) = fotogramas_deslizando("carga-ejemplos", "fila-de-ejemplos");
    println!("MEDIDA: ejemplos deslizando: 7 = {pocos:?} | 200 = {muchos:?} (p95 {peor:?})");
    if !cfg!(debug_assertions) {
        assert!(muchos < Duration::from_millis(8), "{muchos:?}");
    }
}

/// Lo que cuesta abrir la ficha de un resultado, pasar al siguiente y recorrerla: cada vez, un fotograma entero de la ventana.
#[test]
#[ignore = "medición; con --release y el Mac libre"]
fn medir_las_fichas_de_los_resultados() {
    let ms = |d: Duration| d.as_secs_f64() * 1e3;
    let p95 = |mut t: Vec<Duration>| {
        t.sort_unstable();
        (
            ms(t[t.len() / 2]),
            ms(t[t.len() * 95 / 100]),
            ms(t[t.len() - 1]),
        )
    };
    for nombre in [
        "resultado-civitai",
        "resultado-civitai-entera",
        "carga-ejemplos",
        "resultado-huggingface",
        "resultado-huggingface-entera",
        "resultado-github",
        "resultado-github-entera",
        "resultado-gutenberg",
        "resultado-gutenberg-entera",
        "resultado-audiolibro",
        "resultado-audiolibro-entera",
    ] {
        let Some((_, escena)) = undaload_ui::escenas::ESCENAS
            .iter()
            .find(|(n, _)| *n == nombre)
        else {
            continue;
        };
        let mut rt =
            undaload_ui::app_aislada().headless_runtime((1512.0, 900.0), rune::Env::new(true, 2.0));
        for i in 0..10 {
            rt.frame(f64::from(i) * 0.016);
        }
        // La primera vez se hacen los dibujos y las letras; después, lo que se nota al ir de una a otra.
        let mut abrir = Vec::new();
        for _ in 0..21 {
            escena(&mut rt.state);
            let antes = Instant::now();
            rt.frame(0.016);
            abrir.push(antes.elapsed());
            for _ in 0..12 {
                rt.frame(0.016);
            }
            rt.state.abierto = None;
            for _ in 0..12 {
                rt.frame(0.016);
            }
        }
        let primera = ms(abrir.remove(0));
        let (media, _, peor) = p95(abrir);
        escena(&mut rt.state);
        for _ in 0..20 {
            rt.frame(0.016);
        }
        let hoja = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("detalle"))
            .expect("la ficha")
            .rect;
        let rodar: Vec<Duration> = (0..200)
            .map(|i| {
                let antes = Instant::now();
                let hacia = if i / 50 % 2 == 0 { -60.0 } else { 60.0 };
                rt.wheel(hoja[0] + hoja[2] - 40.0, hoja[1] + hoja[3] - 80.0, hacia);
                rt.frame(0.016);
                antes.elapsed()
            })
            .collect();
        let (rueda, rueda95, rueda_peor) = p95(rodar);
        println!(
            "MEDIDA\t{nombre}\tprimera {primera:.1}\tabrir {media:.1} (peor {peor:.1})\trodar {rueda:.2} (p95 {rueda95:.2}, peor {rueda_peor:.2})"
        );
    }
}
