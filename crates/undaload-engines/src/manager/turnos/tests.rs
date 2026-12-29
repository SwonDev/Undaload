use super::*;
use crate::manager::pruebas::{con_ed2k_que_obedece, gestor};
use crate::manager::verdad::{web, web_sin_pausas};
use crate::store::{Descarga, Store};
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn ids(letras: &str) -> Vec<String> {
    letras.chars().map(|l| l.to_string().repeat(32)).collect()
}

fn en_orden(ids: &[&String]) -> Vec<String> {
    ids.iter().map(|id| (*id).clone()).collect()
}

fn base(que: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!("undaload-turnos-{que}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("carpeta");
    base
}

/// Un gestor con esas de eD2k: las `bajan` primeras, en marcha y con distinto avance, y las demás esperando.
async fn con(gestor: EngineManager, todas: &[String], bajan: usize) -> EngineManager {
    for (i, id) in todas.iter().enumerate() {
        let ficha = Descarga {
            infohash: id.clone(),
            nombre: format!("obra {i}"),
            motor: EngineKind::Amule,
            estado: if i < bajan {
                EstadoDescarga::Descargando
            } else {
                EstadoDescarga::EnCola
            },
            progreso: 10.0,
            tamano: Some(1000),
            ruta: None,
        };
        gestor.store().alta(&ficha).expect("alta");
        if i >= bajan {
            gestor.poner_en_cola(id);
        }
    }
    con_ed2k_que_obedece(gestor, todas, &todas[..bajan]).await
}

/// Lo que dice su motor, con el avance que se le ponga.
async fn vuelta(m: &EngineManager, avance: impl Fn(usize) -> f64) -> Vec<Transferencia> {
    let mut filas = m.listar_de(EngineKind::Amule).await.expect("lista");
    for (i, f) in filas.iter_mut().enumerate() {
        f.progreso = avance(i);
        f.pares = Some(3);
        f.velocidad = Some(100_000);
    }
    m.gestionar_cola_en(&mut filas, Instant::now(), Duration::from_secs(600))
        .await;
    filas
}

impl EngineManager {
    pub(in crate::manager) fn con_directas_de_prueba(self, carpeta: &std::path::Path) -> Self {
        *self.inner.directas.lock().expect("webs") =
            Some(crate::directa::Directas::nueva_para_pruebas(carpeta));
        self
    }
}

fn bajan(filas: &[Transferencia]) -> Vec<&str> {
    filas
        .iter()
        .filter(|f| f.estado == EstadoDescarga::Descargando)
        .map(|f| &f.infohash[..1])
        .collect()
}

#[test]
fn se_llevan_juntas_y_en_su_orden_a_donde_se_sueltan() {
    let orden = || -> Vec<String> { "abcde".chars().map(String::from).collect() };
    let mover = |cuales: &str, delante: Option<&str>| {
        let cuales: Vec<String> = cuales.chars().map(String::from).collect();
        reordenar(orden(), &cuales, delante).concat()
    };
    assert_eq!(mover("d", Some("b")), "adbce");
    assert_eq!(mover("a", Some("d")), "bcade");
    assert_eq!(
        mover("ec", Some("a")),
        "ecabd",
        "en el orden en que se dicen"
    );
    assert_eq!(mover("b", None), "acdeb", "al final");
    assert_eq!(mover("bc", Some("c")), "abcde", "encima de sí mismas");
    assert_eq!(mover("e", Some("no está")), "abcde");
    assert_eq!(mover("z", Some("a")), "abcde", "una que no espera no entra");
}

/// El orden puesto a mano sobrevive al cierre, y con él también las de webs que esperaban en la cola de todos:
/// antes volvían en pausa.
#[tokio::test]
async fn el_orden_puesto_a_mano_se_conserva_al_reabrir() {
    let base = base("reabrir");
    let datos = base.join("undaload.db");
    let (url, dado) = web(4_000_000);
    let abrir = || {
        let m = EngineManager::nueva(Store::abrir(&datos).expect("base"))
            .con_rqbit_persistente(&base, &base.join("sesion"))
            .con_directas_de_prueba(&base.join("directas"));
        m.maximo_activas(Some(1));
        m
    };
    let todas = ids("abc");
    let m = con(abrir(), &todas, 1).await;
    let suya = m
        .agregar_directa(&url, Some("de una web.bin"), Some(base.clone()))
        .expect("alta");
    assert_eq!(m.turnos(), en_orden(&[&todas[1], &todas[2], &suya]));
    m.mover_en_la_cola(std::slice::from_ref(&suya), Some(&todas[1]));
    assert_eq!(m.turnos(), en_orden(&[&suya, &todas[1], &todas[2]]));
    assert_eq!(
        dado.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "ni un byte"
    );
    drop(m);

    let m = con_ed2k_que_obedece(abrir(), &todas, &todas[..1]).await;
    assert_eq!(m.turnos(), en_orden(&[&suya, &todas[1], &todas[2]]));
    let vista = m.panorama().await.expect("panorama");
    let fila = vista.filas.iter().find(|f| f.infohash == suya);
    assert_eq!(fila.expect("está").estado, EstadoDescarga::EnCola);
    let _ = std::fs::remove_dir_all(base);
}

#[tokio::test]
async fn al_pedir_menos_a_la_vez_esperan_las_que_menos_llevan() {
    let todas = ids("abcd");
    let m = con(gestor(&base("menos")), &todas, 3).await;
    m.a_la_vez(ALaVez::Fijas(3));
    let filas = vuelta(&m, |i| [50.0, 5.0, 80.0, 0.0][i]).await;
    assert_eq!(bajan(&filas), ["a", "b", "c"], "las que había");
    m.a_la_vez(ALaVez::Fijas(1));
    let filas = vuelta(&m, |i| [50.0, 5.0, 80.0, 0.0][i]).await;
    assert_eq!(bajan(&filas), ["c"]);
    assert_eq!(m.turnos(), en_orden(&[&todas[0], &todas[1], &todas[3]]));
    // Una puesta en marcha a mano no espera turno, y no se la vuelve a parar.
    m.retomar(&todas[3]).await.expect("ya");
    let filas = vuelta(&m, |_| 50.0).await;
    assert_eq!(bajan(&filas), ["c", "d"]);
    m.a_la_vez(ALaVez::Todas);
    let filas = vuelta(&m, |_| 50.0).await;
    assert_eq!(bajan(&filas).len(), 4);
}

#[tokio::test]
async fn pausar_unas_cuantas_no_toca_las_demas() {
    let todas = ids("abcdef");
    let m = con(gestor(&base("varias")), &todas, 2).await;
    m.maximo_activas(Some(2));
    let pegas = m
        .pausar_varias(&[todas[0].clone(), todas[2].clone(), todas[3].clone()])
        .await
        .expect("pausadas");
    assert!(pegas.is_empty(), "{pegas:?}");
    let estado = |i: usize| {
        let d = m.store().obtener(&todas[i]).expect("leer").expect("está");
        d.estado
    };
    for i in [0, 2, 3] {
        assert_eq!(estado(i), EstadoDescarga::Pausada, "{i}");
    }
    assert_eq!(estado(1), EstadoDescarga::Descargando, "sigue");
    let filas = vuelta(&m, |_| 10.0).await;
    assert_eq!(bajan(&filas), ["b", "e"], "el sitio, para la siguiente");
    assert_eq!(m.turnos(), en_orden(&[&todas[5]]));
}

/// De noche: a mediodía todo espera, lo puesto a mano baja y lo que se pausó sigue en pausa al abrir.
#[tokio::test]
async fn fuera_de_hora_espera_todo_menos_lo_que_se_pone_a_mano() {
    let todas = ids("abcd");
    let m = con(gestor(&base("noche")), &todas, 2).await;
    let las = |hora: u16| {
        bloquear_control(&m.inner.control_vel).es_la_hora(2, hora * 60);
        m.mirar_la_hora();
    };
    las(12);
    m.horas_de_bajar(Some(Horario {
        desde_min: 23 * 60,
        hasta_min: 7 * 60,
        dias: 0x7f,
        bajada: None,
        subida: None,
    }));
    assert!(m.fuera_de_hora());
    let filas = vuelta(&m, |i| [20.0, 60.0, 0.0, 0.0][i]).await;
    assert!(bajan(&filas).is_empty());
    assert_eq!(
        m.turnos(),
        en_orden(&[&todas[1], &todas[0], &todas[2], &todas[3]]),
        "las que bajaban, delante y la que más llevaba primero"
    );
    m.retomar(&todas[2]).await.expect("a mano");
    m.pausar(&todas[3]).await.expect("en pausa");
    let filas = vuelta(&m, |_| 10.0).await;
    assert_eq!(bajan(&filas), ["c"]);
    las(23);
    let filas = vuelta(&m, |_| 10.0).await;
    assert_eq!(bajan(&filas), ["a", "b", "c"], "la pausada no arranca sola");
}

/// Lo que se graba en directo no se para por la hora ni al pedir menos a la vez: lo que no se graba se pierde.
#[test]
fn una_emision_que_se_graba_no_sobra_nunca() {
    let filas: Vec<Transferencia> = ["video:a", "video:b", "video:c"]
        .map(|id| Transferencia {
            infohash: id.to_owned(),
            nombre: id.to_owned(),
            progreso: 10.0,
            estado: EstadoDescarga::Descargando,
            tamano: None,
            motor: EngineKind::Video,
            velocidad: None,
            restante: None,
            ruta: None,
            subida: None,
            subido: None,
            pares: None,
            comprobando: false,
        })
        .to_vec();
    let emisiones = HashSet::from(["video:b".to_owned()]);
    let mut cola = ColaEstado {
        cerrado: true,
        ..ColaEstado::default()
    };
    let sobran = EngineManager::las_que_sobran(&mut cola, &filas, &emisiones);
    assert_eq!(sobran, ["video:a", "video:c"], "fuera de hora");
    let mut cola = ColaEstado {
        maximo: Some(1),
        recortar: true,
        ..ColaEstado::default()
    };
    let sobran = EngineManager::las_que_sobran(&mut cola, &filas, &emisiones);
    assert_eq!(sobran, ["video:c"], "al pedir una a la vez");
}

/// Añadida en pausa no le llega ni un byte, y no espera turno: hay que seguirla.
#[tokio::test]
async fn lo_que_se_anade_en_pausa_no_empieza() {
    let base = base("pausa");
    let (url, dado) = web(1_000_000);
    let m = EngineManager::nueva(Store::en_memoria().expect("base"))
        .con_rqbit_persistente(&base, &base.join("sesion"))
        .con_directas_de_prueba(&base.join("directas"));
    let id = m
        .en_pausa(true)
        .agregar_directa(&url, None, Some(base.clone()))
        .expect("alta");
    for _ in 0..3 {
        let vista = m.panorama().await.expect("panorama");
        assert_eq!(vista.filas[0].estado, EstadoDescarga::Pausada);
        assert!(vista.cola.is_empty());
        tokio::time::sleep(Duration::from_millis(60)).await;
    }
    assert_eq!(dado.load(std::sync::atomic::Ordering::SeqCst), 0);
    m.retomar(&id).await.expect("seguir");
    let limite = Instant::now() + Duration::from_secs(20);
    while m.panorama().await.expect("panorama").filas[0].estado != EstadoDescarga::Completada {
        assert!(Instant::now() < limite, "no acaba");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let _ = std::fs::remove_dir_all(base);
}

/// El límite de una no frena a la de al lado, se puede quitar en marcha y se recuerda.
#[tokio::test]
async fn cada_una_puede_llevar_su_limite() {
    use crate::rqbit::LimitesTorrent;
    let base = base("limite");
    let abrir = || {
        EngineManager::nueva(Store::abrir(&base.join("u.db")).expect("base"))
            .con_rqbit_persistente(&base, &base.join("sesion"))
            .con_directas_de_prueba(&base.join("directas"))
    };
    let m = abrir();
    // A 400 KB/s cada una son treinta segundos: si el límite de una fuera de las dos, la otra no llegaría a tiempo.
    let [lenta, otra] = [(); 2].map(|()| web_sin_pausas(12_000_000));
    let parado = m.en_pausa(true);
    let lenta = parado
        .agregar_directa(&lenta, Some("lenta.bin"), Some(base.clone()))
        .expect("alta");
    let tope = |n| LimitesTorrent {
        bajada: std::num::NonZeroU32::new(n),
        subida: None,
    };
    m.fijar_limites(&lenta, tope(400_000))
        .await
        .expect("límite");
    m.retomar(&lenta).await.expect("seguir");
    let hecho = |m: &EngineManager, id: &str| {
        let filas = m.directas_instancia().expect("webs").transferencias();
        let f = filas.into_iter().find(|f| f.infohash == id).expect("está");
        f.progreso
    };
    let limite = Instant::now() + Duration::from_secs(20);
    while hecho(&m, &lenta) <= 0.0 {
        assert!(Instant::now() < limite, "no empieza la lenta");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let otra = m
        .agregar_directa(&otra, Some("otra.bin"), Some(base.clone()))
        .expect("alta");
    let limite = Instant::now() + Duration::from_secs(20);
    while hecho(&m, &otra) < 100.0 {
        assert!(Instant::now() < limite, "no acaba la otra");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let lleva = hecho(&m, &lenta);
    assert!(lleva < 60.0, "a 400 KB/s no puede llevar {lleva} %");
    let d = m.detalle(&lenta).await.expect("detalle");
    assert_eq!(d.limite, Some(tope(400_000).bajada));
    m.pausar(&lenta).await.expect("pausa");
    drop(m);
    let m = abrir();
    let d = m.detalle(&lenta).await.expect("detalle");
    assert_eq!(d.limite, Some(tope(400_000).bajada), "se recuerda");
    // Pedirle el de subida se niega, y no le quita el de bajada.
    let sube = Some(tope(9_000).bajada);
    let no = m.cambiar_limites(&lenta, None, sube).await;
    let no = no.expect_err("no se comparte").to_string();
    assert!(no.contains("solo tiene límite de descarga"), "{no}");
    m.cambiar_limites(&lenta, None, Some(None))
        .await
        .expect("no tenía");
    let sigue = m.limites_puestos(EngineKind::Directa, &lenta);
    assert_eq!(sigue, tope(400_000));
    m.fijar_limites(&lenta, tope(0)).await.expect("sin límite");
    assert_eq!(m.detalle(&lenta).await.expect("detalle").limite, Some(None));
    let _ = std::fs::remove_dir_all(base);
}

/// De eD2k se dice por qué no.
#[tokio::test]
async fn a_una_de_ed2k_no_se_le_puede_poner_limite() {
    let todas = ids("a");
    let m = con(gestor(&base("ed2k")), &todas, 1).await;
    let limites = crate::rqbit::LimitesTorrent::default();
    let no = m.fijar_limites(&todas[0], limites).await;
    let no = no.expect_err("no se puede").to_string();
    assert!(no.contains("eD2k no admite"), "{no}");
}

/// De una en una, la que se ha soltado cuenta desde ya aunque su motor no haya llegado a mirarla. Con el Mac
/// cargado, en la vuelta siguiente se soltaba otra, y de las dos empezaba la que se añadió antes.
#[tokio::test]
async fn la_que_se_acaba_de_soltar_ya_ocupa_su_sitio() {
    let base = base("soltar");
    let m = EngineManager::nueva(Store::en_memoria().expect("base"))
        .con_directas_de_prueba(&base.join("directas"));
    m.a_la_vez(ALaVez::Fijas(1));
    let directas = m.directas_instancia().expect("webs");
    let mut suyas = Vec::new();
    for nombre in ["uno.bin", "tres.bin"] {
        let (url, _) = web(40_000_000);
        let id = m
            .en_pausa(true)
            .agregar_directa(&url, Some(nombre), Some(base.clone()))
            .expect("alta");
        m.poner_en_cola(&id);
        suyas.push(id);
    }
    m.primera(&suyas[1]);
    // Seguidas, sin dejar que corra nada más.
    for _ in 0..2 {
        let mut filas = directas.transferencias();
        m.gestionar_cola_en(&mut filas, Instant::now(), Duration::from_secs(600))
            .await;
        assert_eq!(m.turnos(), en_orden(&[&suyas[0]]));
    }
    let filas = directas.transferencias();
    let de = |id: &String| filas.iter().find(|f| f.infohash == *id).map(|f| f.estado);
    assert_eq!(de(&suyas[1]), Some(EstadoDescarga::Descargando));
    assert_eq!(de(&suyas[0]), Some(EstadoDescarga::Pausada));
    drop(m);
    let _ = std::fs::remove_dir_all(base);
}

/// Una web muy lenta y otra que espera, con sitio para una. `rangos` es si la lenta deja seguir por donde iba.
async fn lenta_y_otra(que: &str, rangos: bool) -> (PathBuf, EngineManager, [String; 2]) {
    let base = base(que);
    let m = gestor(&base).con_directas_de_prueba(&base.join("directas"));
    m.maximo_activas(Some(1));
    let direccion = if rangos {
        web(40_000_000).0
    } else {
        crate::manager::verdad::web_sin_rangos(40_000_000)
    };
    let mut hechas = Vec::new();
    for (nombre, url) in [("lenta.bin", direccion), ("otra.bin", web(40_000_000).0)] {
        let alta = m.agregar_directa(&url, Some(nombre), Some(base.clone()));
        hechas.push(alta.expect("alta"));
    }
    // Hasta que lleva algo bajado: sin nada, parar no pierde nada.
    let web = m.directas_instancia().expect("webs");
    for _ in 0..500 {
        let va = |t: &Transferencia| t.infohash == hechas[0] && t.progreso > 0.0;
        if web.transferencias().iter().any(va) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    (base, m, hechas.try_into().expect("dos"))
}

/// Vueltas cada cinco segundos con las que bajan a `velocidad`, o a la que digan. Devuelve quién baja al final.
async fn a_este_paso(
    m: &EngineManager,
    t0: Instant,
    segundos: std::ops::Range<u64>,
    velocidad: impl Into<Option<u64>>,
) -> Vec<String> {
    let velocidad = velocidad.into();
    let mut filas = Vec::new();
    for s in segundos.step_by(5) {
        filas = m.listar_de(EngineKind::Directa).await.expect("lista");
        for f in &mut filas {
            f.velocidad = velocidad.or(f.velocidad);
        }
        m.gestionar_cola_en(
            &mut filas,
            t0 + Duration::from_secs(s),
            Duration::from_secs(600),
        )
        .await;
    }
    let bajan = filas
        .iter()
        .filter(|f| f.estado == EstadoDescarga::Descargando);
    bajan.map(|f| f.infohash.clone()).collect()
}

#[tokio::test]
async fn una_web_muy_lenta_cede_su_sitio_y_vuelve_sola() {
    let (base, m, [lenta, otra]) = lenta_y_otra("web-lenta", true).await;
    let t0 = Instant::now();
    assert_eq!(
        a_este_paso(&m, t0, 0..120, 1_000).await,
        std::slice::from_ref(&lenta),
        "por ir lenta un rato, no"
    );
    assert!(m.las_que_cedieron().is_empty());
    assert_eq!(
        a_este_paso(&m, t0, 120..125, 1_000).await,
        std::slice::from_ref(&otra)
    );
    assert_eq!(m.turnos(), std::slice::from_ref(&lenta));
    assert!(m.las_que_cedieron().contains(&lenta), "y se dice por qué");
    let guardado = m.directas_instancia().expect("webs").transferencias();
    let suya = guardado.iter().find(|t| t.infohash == lenta);
    assert!(
        suya.expect("está").progreso > 0.0,
        "conserva lo que llevaba"
    );

    // La otra va igual de mal, pero no se turnan sin fin.
    assert_eq!(
        a_este_paso(&m, t0, 125..600, 1_000).await,
        std::slice::from_ref(&otra)
    );
    // Al dejar su sitio la otra, vuelve ella sola.
    m.quitar(&otra).await.expect("quitar");
    assert_eq!(
        a_este_paso(&m, t0, 600..610, 1_000).await,
        std::slice::from_ref(&lenta)
    );
    assert!(m.las_que_cedieron().is_empty());
    let _ = std::fs::remove_dir_all(base);
}

/// La que empezó deprisa y se arrastra cede igual: cuenta cómo va ahora, no la media desde el principio.
#[tokio::test(flavor = "multi_thread")]
async fn una_web_que_se_queda_sin_fuelle_tambien_cede() {
    let base = base("web-sin-fuelle");
    let m = gestor(&base).con_directas_de_prueba(&base.join("directas"));
    m.maximo_activas(Some(1));
    let gotea = crate::manager::verdad::web_que_gotea(20_000_000, 8_000_000);
    let lenta = m
        .agregar_directa(&gotea, Some("lenta.bin"), Some(base.clone()))
        .expect("alta");
    let otra = m
        .agregar_directa(&web(40_000_000).0, Some("otra.bin"), Some(base.clone()))
        .expect("alta");
    tokio::time::sleep(Duration::from_secs(8)).await;
    let filas = m.listar_de(EngineKind::Directa).await.expect("lista");
    let suya = filas.iter().find(|f| f.infohash == lenta).expect("está");
    assert!(suya.progreso > 35.0, "iba deprisa: {}", suya.progreso);
    let va = suya.velocidad.expect("baja");
    assert!(va < 5 * 1024, "ahora va a {va}");
    let bajan = a_este_paso(&m, Instant::now(), 0..125, None).await;
    assert_eq!(bajan, std::slice::from_ref(&otra));
    assert!(m.las_que_cedieron().contains(&lenta));
    let _ = std::fs::remove_dir_all(base);
}

#[tokio::test]
async fn una_web_lenta_no_cede_si_es_la_unica_ni_si_perderia_lo_bajado_ni_por_un_limite() {
    let (base, m, [lenta, otra]) = lenta_y_otra("web-de-un-tiron", false).await;
    let t0 = Instant::now();
    assert_eq!(
        a_este_paso(&m, t0, 0..600, 1_000).await,
        std::slice::from_ref(&lenta),
        "su servidor solo la da desde el principio"
    );
    m.quitar(&lenta).await.expect("quitar");
    assert_eq!(
        a_este_paso(&m, t0, 600..1_200, 1_000).await,
        std::slice::from_ref(&otra)
    );
    assert!(m.turnos().is_empty(), "sin nadie esperando, sigue");
    let _ = std::fs::remove_dir_all(base);

    let (base, m, [lenta, _]) = lenta_y_otra("web-con-limite", true).await;
    let limite = std::num::NonZeroU32::new(4_000);
    let webs = m.directas_instancia().expect("webs");
    webs.limitar(&lenta, limite).expect("límite");
    assert_eq!(
        a_este_paso(&m, t0, 0..600, 1_000).await,
        std::slice::from_ref(&lenta)
    );
    let _ = std::fs::remove_dir_all(base);
}
