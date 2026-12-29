//! Cuántas veces se despierta el proceso sin ventana y sin nada bajando.

use super::*;

/// Veces que ha hecho falta despertar al procesador por este proceso, y lo gastado en él.
fn cuentas() -> (u64, Duration) {
    // SAFETY: `uso` es una estructura de C que vale a cero y que la llamada rellena; es del tamaño que se pide.
    let uso = unsafe {
        let mut uso: libc::rusage_info_v4 = std::mem::zeroed();
        let donde = (&raw mut uso).cast();
        libc::proc_pid_rusage(libc::getpid(), libc::RUSAGE_INFO_V4, donde);
        uso
    };
    // El tiempo viene en vueltas del reloj del Mac: 125/3 ns en los de Apple.
    let gastado = (uso.ri_user_time + uso.ri_system_time) * 125 / 3;
    (
        uso.ri_interrupt_wkups + uso.ri_pkg_idle_wkups,
        Duration::from_nanos(gastado),
    )
}

/// Lo gastado por cada hilo, con su nombre: dice quién se despierta.
fn por_hilos() -> std::collections::BTreeMap<u64, (String, u64)> {
    const LISTA: i32 = 6;
    let pid = std::process::id().cast_signed();
    let mut ids = [0_u64; 256];
    // SAFETY: se da un sitio con su tamaño, y se usa solo lo que la llamada dice haber escrito.
    let escritos = unsafe {
        let mide = std::mem::size_of_val(&ids) as i32;
        libc::proc_pidinfo(pid, LISTA, 0, ids.as_mut_ptr().cast(), mide)
    };
    let cuantos = usize::try_from(escritos).unwrap_or(0) / size_of::<u64>();
    let de = |id: u64| {
        // SAFETY: una estructura de C que vale a cero, con su tamaño.
        let info = unsafe {
            let mut info: libc::proc_threadinfo = std::mem::zeroed();
            let mide = size_of::<libc::proc_threadinfo>() as i32;
            libc::proc_pidinfo(
                pid,
                libc::PROC_PIDTHREADINFO,
                id,
                (&raw mut info).cast(),
                mide,
            );
            info
        };
        let nombre: Vec<u8> = info.pth_name.iter().map(|c| c.cast_unsigned()).collect();
        let nombre = String::from_utf8_lossy(&nombre);
        let nombre = nombre.trim_end_matches('\0').to_owned();
        (id, (nombre, info.pth_user_time + info.pth_system_time))
    };
    ids[..cuantos].iter().copied().map(de).collect()
}

/// Se lanza sola: `cargo test -p undaload-ui --lib en_reposo -- --ignored --nocapture`.
#[test]
#[ignore = "mide el proceso entero durante medio minuto: tiene que ir sola"]
fn sin_ventana_y_sin_nada_bajando_no_se_despierta() {
    const RATO: Duration = Duration::from_secs(30);
    let base = std::env::temp_dir().join(format!("undaload-reposo-{}", std::process::id()));
    std::fs::create_dir_all(base.join("bajadas")).expect("base");
    let store = Store::abrir(&base.join("undaload.db")).expect("base de datos");
    for i in 0..500 {
        let d = Descarga {
            infohash: format!("{i:040x}"),
            nombre: format!("Suelta {i}"),
            motor: EngineKind::Directa,
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: Some(1_000),
            ruta: Some(base.join(format!("bajadas/{i}.mkv")).display().to_string()),
        };
        store.alta(&d).expect("alta");
    }
    // Como en la app: los torrents están en marcha aunque no haya ninguno.
    let motores = EngineManager::nueva(store)
        .con_rqbit_persistente(&base.join("bajadas"), &base.join("sesion"));
    let mut s = State {
        entorno: Entorno::con(motores),
        ..State::default()
    };
    crate::biblioteca::obrero::empezar(&mut s);
    vigilar(&s.entorno, s.asistente.clone());
    s.entorno
        .motores
        .vigilar_carpeta(Some(base.join("bajadas")));
    let limite = Instant::now() + Duration::from_secs(20);
    while Instant::now() < limite {
        poll(&mut s, 0.0, &mut Tx::default());
        std::thread::sleep(Duration::from_millis(100));
    }
    // La ventana se cierra. Lo que ya estaba esperando da su última vuelta.
    s.entorno.se_ve(false);
    if let Some(obrero) = &s.biblioteca.obrero {
        obrero.ventana(false);
    }
    std::thread::sleep(Duration::from_secs(8));
    let hilos = por_hilos();
    let antes = cuentas();
    std::thread::sleep(RATO);
    let ahora = cuentas();
    for (id, (nombre, gastado)) in por_hilos() {
        let antes = hilos.get(&id).map_or(0, |(_, g)| *g);
        if gastado > antes {
            println!("REPOSO: «{nombre}» gasta {} µs", (gastado - antes) / 1_000);
        }
    }
    let gasto = ahora.1.saturating_sub(antes.1);
    let veces = ahora.0 - antes.0;
    println!("REPOSO: {veces} despertares y {gasto:?} de procesador en {RATO:?}");
    let _ = std::fs::remove_dir_all(&base);
    // El hilo que mide y alguno suelto del sistema.
    assert!(veces <= 8, "{veces} despertares en {RATO:?}");
}
