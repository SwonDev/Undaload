use super::*;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};

fn sha256_hex(datos: &[u8]) -> String {
    crate::hash::hexadecimal(&Sha256::digest(datos))
}

pub(crate) fn servidor_con_range(
    datos: Vec<u8>,
    cortar_en_primera: Option<usize>,
) -> (String, Arc<AtomicUsize>) {
    servidor_que_corta(datos, move |vez| cortar_en_primera.filter(|_| vez == 0))
}

/// Manda en cada petición, contando desde cero, hasta donde diga `corta`.
fn servidor_que_corta(
    datos: Vec<u8>,
    corta: impl Fn(usize) -> Option<usize> + Send + 'static,
) -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let puerto = listener.local_addr().expect("addr").port();
    let llamadas = Arc::new(AtomicUsize::new(0));
    let llamadas_srv = llamadas.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            let mut buf = [0u8; 4096];
            let n = s.read(&mut buf).unwrap_or(0);
            if n == 0 {
                continue;
            }
            let req = String::from_utf8_lossy(&buf[..n]);
            let num = llamadas_srv.fetch_add(1, Ordering::SeqCst);
            let inicio = req
                .lines()
                .find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    if k.trim().eq_ignore_ascii_case("range") {
                        v.trim()
                            .strip_prefix("bytes=")?
                            .strip_suffix('-')?
                            .parse::<usize>()
                            .ok()
                    } else {
                        None
                    }
                })
                .unwrap_or(0);
            let tramo = &datos[inicio.min(datos.len())..];
            let enviar = &tramo[..corta(num).unwrap_or(usize::MAX).min(tramo.len())];
            if inicio > 0 {
                let _ = write!(
                    s,
                    "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nConnection: close\r\n\r\n",
                    tramo.len(),
                    inicio,
                    datos.len().saturating_sub(1),
                    datos.len()
                );
            } else {
                let _ = write!(
                    s,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    datos.len()
                );
            }
            let _ = s.write_all(enviar);
            let _ = s.flush();
        }
    });
    (format!("http://127.0.0.1:{puerto}/paquete.bin"), llamadas)
}

#[tokio::test]
async fn descarga_con_reanudacion_y_sha256_en_servidor_local() {
    let dir = std::env::temp_dir().join(format!("undaload-comp-res-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");

    let datos: Vec<u8> = (0..120_000).map(|i| (i % 251) as u8).collect();
    let (url, llamadas) = servidor_con_range(datos.clone(), Some(40_000));
    let art = ArtefactoOficial {
        nombre: "prueba.bin".to_string(),
        url,
        bytes: datos.len() as u64,
        sha256: sha256_hex(&datos),
        licencia: "MIT".to_string(),
        verificar_firma_pkg: false,
    };
    let gestor = GestorComponentes::nuevo(&dir).solo_en_carpeta(true);
    let destino = dir.join("prueba.bin");
    let eventos = Arc::new(Mutex::new(Vec::new()));
    let ev_cb = eventos.clone();
    descargar_con_sha256(
        &art,
        &destino,
        Componente::Reproductor,
        &gestor,
        &move |c, e| {
            ev_cb.lock().expect("lock").push((c, e));
        },
    )
    .await
    .expect("descarga con reanudación");

    assert!(llamadas.load(Ordering::SeqCst) >= 2, "debió reanudar");
    assert_eq!(std::fs::read(&destino).expect("leer"), datos);
    assert!(!eventos.lock().expect("lock").is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}

/// Una conexión que se corta cada poco: mientras avance se sigue, por muchos cortes que haya. Si no trae nada, se deja.
#[tokio::test]
async fn con_muchos_cortes_se_llega_igual_si_avanza() {
    let dir = std::env::temp_dir().join(format!("undaload-comp-cortes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let trozo = AVANZA as usize + 1_000;
    let datos: Vec<u8> = (0..trozo * 6).map(|i| (i % 251) as u8).collect();
    let (url, pedidas) = servidor_que_corta(datos.clone(), move |_| Some(trozo));
    let art = ArtefactoOficial {
        nombre: "a-trozos.bin".to_owned(),
        url,
        bytes: datos.len() as u64,
        sha256: sha256_hex(&datos),
        licencia: String::new(),
        verificar_firma_pkg: false,
    };
    let destino = dir.join("a-trozos.bin");
    bajar(&art, &destino, &Salida::default(), &|_| {})
        .await
        .expect("llega entero");
    assert_eq!(std::fs::read(&destino).expect("leer"), datos);
    assert_eq!(pedidas.load(Ordering::SeqCst), 6);

    let (url, pedidas) = servidor_que_corta(datos.clone(), |_| Some(0));
    let nada = ArtefactoOficial { url, ..art };
    let otro = dir.join("nada.bin");
    let fin = bajar(&nada, &otro, &Salida::default(), &|_| {}).await;
    assert!(fin.is_err());
    assert_eq!(pedidas.load(Ordering::SeqCst), INTENTOS_DESCARGA as usize);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Lo que viene detrás se trae sin pedirlo. Si falla, espera su hora, y en cuanto vuelve Internet sigue.
#[tokio::test]
async fn lo_de_fondo_viene_solo_y_sigue_al_volver_internet() {
    let dir = std::env::temp_dir().join(format!("undaload-comp-fondo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let guion = b"#!/bin/sh\necho 'y agua'\n";
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gz.write_all(guion).expect("comprime");
    let bueno = artefacto_local(gz.finish().expect("acaba"));
    // Falla en el acto: así no hay que esperar a los reintentos.
    let malo = ArtefactoOficial {
        url: "http://ejemplo.invalid/ojos.gz".to_owned(),
        ..bueno.clone()
    };
    let gestor = GestorComponentes::nuevo(dir.join("datos"))
        .solo_en_carpeta(true)
        .con_sistema(SistemaMac::nuevo(
            VersionMac::nueva(27, 0, 0),
            Arquitectura::Arm64,
        ))
        .con_comprobador_entorno(CondicionesEntorno::default)
        .con_artefacto(Componente::Ojos, malo);
    let demas = Componente::TODOS.into_iter().chain(Componente::DE_FONDO);
    for c in demas.filter(|c| *c != Componente::Ojos) {
        gestor.prescindir(c, true);
    }
    // Con datos limitados ni se intenta, y consta que queda.
    gestor.red_limitada(true);
    assert!(gestor.adelantar(&|_, _| {}).await);
    assert!(!matches!(
        gestor.estado(Componente::Ojos),
        EstadoComponente::Fallo { .. }
    ));
    gestor.red_limitada(false);

    let llega = async |que: &str, hay: &dyn Fn() -> bool| {
        for _ in 0..600 {
            if hay() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("no llega: {que}");
    };
    let vigilancia = gestor.iniciar_vigilancia_diaria(|_, _| {});
    llega("el primer intento", &|| {
        matches!(
            gestor.estado(Componente::Ojos),
            EstadoComponente::Fallo { .. }
        )
    })
    .await;
    let gestor = gestor.con_artefacto(Componente::Ojos, bueno);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(gestor.detectar(Componente::Ojos).is_none(), "aún no toca");
    gestor.ha_vuelto_la_red();
    llega("puesto", &|| {
        gestor.estado(Componente::Ojos) == EstadoComponente::Listo
    })
    .await;
    vigilancia.abort();
    // Con todo puesto no queda nada por traer, y otra red no hace dar otra vuelta.
    assert!(!gestor.adelantar(&|_, _| {}).await);
    let mut red = gestor.vueltas_de_la_red();
    gestor.ha_vuelto_la_red();
    let vuelta = gestor.hasta_que_toque(false, &mut red);
    let vuelta = tokio::time::timeout(Duration::from_millis(300), vuelta).await;
    assert!(vuelta.is_err(), "se ha despertado para nada");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn lo_que_pasa_de_su_tamano_se_corta() {
    let dir = std::env::temp_dir().join(format!("undaload-comp-tope-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let datos = vec![7; 300_000];
    let (url, _) = servidor_con_range(datos.clone(), None);
    let art = ArtefactoOficial {
        nombre: "largo.bin".to_string(),
        url,
        bytes: 1_000,
        sha256: sha256_hex(&datos),
        licencia: "MIT".to_string(),
        verificar_firma_pkg: false,
    };
    let gestor = GestorComponentes::nuevo(&dir).solo_en_carpeta(true);
    let destino = dir.join("largo.bin");
    let error = descargar_con_sha256(&art, &destino, Componente::Antivirus, &gestor, &|_, _| {})
        .await
        .expect_err("no cabe");
    assert!(
        error.to_string().contains("mayor de lo publicado"),
        "{error}"
    );
    assert!(!destino.exists() && !dir.join("largo.bin.parcial").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn rechaza_sha256_incorrecto_y_limpia_parcial() {
    let dir = std::env::temp_dir().join(format!("undaload-comp-sha-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");

    let datos = b"contenido alterado".to_vec();
    let (url, _) = servidor_con_range(datos.clone(), None);
    let art = ArtefactoOficial {
        nombre: "malo.bin".to_string(),
        url,
        bytes: datos.len() as u64,
        sha256: "0000000000000000000000000000000000000000000000000000000000000000".to_string(),
        licencia: "MIT".to_string(),
        verificar_firma_pkg: false,
    };
    let gestor = GestorComponentes::nuevo(&dir).solo_en_carpeta(true);
    let destino = dir.join("malo.bin");
    let err = descargar_con_sha256(&art, &destino, Componente::Antivirus, &gestor, &|_, _| {})
        .await
        .expect_err("debe fallar SHA-256");
    // Las huellas son para el diario; a la persona, qué ha pasado.
    assert_eq!(
        err.to_string(),
        "lo descargado no es lo que publicó su autor: se ha descartado"
    );
    assert!(!destino.exists());
    assert!(!dir.join("malo.bin.parcial").exists());

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn preparar_todo_respeta_bateria_baja_y_red_medida() {
    let dir = std::env::temp_dir().join(format!("undaload-comp-ent-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");

    let gestor = GestorComponentes::nuevo(&dir)
        .solo_en_carpeta(true)
        .con_comprobador_entorno(|| CondicionesEntorno {
            bateria_baja: true,
            red_medida: false,
        });
    let vistos = Arc::new(Mutex::new(Vec::new()));
    let vistos_cb = vistos.clone();
    gestor
        .preparar_todo(&move |c, e| {
            vistos_cb.lock().expect("lock").push((c, e));
        })
        .await;

    for comp in Componente::TODOS {
        assert!(
            matches!(gestor.estado(comp), EstadoComponente::Esperando { .. }),
            "{comp:?} debía quedar Esperando"
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn lo_que_no_se_usa_no_se_baja_hasta_que_se_enciende() {
    let dir = std::env::temp_dir().join(format!("undaload-comp-sobra-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    // Nada se instala de verdad: el servidor da algo que no es lo publicado.
    let (url, _) = servidor_con_range(b"no es un componente".to_vec(), None);
    let mut gestor = GestorComponentes::nuevo(&dir)
        .solo_en_carpeta(true)
        .con_salida(crate::salida::Salida::cerrada())
        .con_comprobador_entorno(CondicionesEntorno::default);
    for comp in Componente::TODOS {
        gestor = gestor.con_artefacto(
            comp,
            ArtefactoOficial {
                nombre: "falso.zip".to_string(),
                url: url.clone(),
                bytes: 19,
                sha256: "0".repeat(64),
                licencia: String::new(),
                verificar_firma_pkg: false,
            },
        );
    }
    let tocados = |gestor: &GestorComponentes| {
        let vistos = Arc::new(Mutex::new(Vec::new()));
        let (gestor, apunta) = (gestor.clone(), vistos.clone());
        async move {
            // Solo interesa lo primero que se intenta, que sin el reproductor es aMule.
            let avisar = move |c, _| apunta.lock().expect("lock").push(c);
            let _ =
                tokio::time::timeout(Duration::from_secs(5), gestor.preparar_todo(&avisar)).await;
            let vistos = vistos.lock().expect("lock").clone();
            vistos.contains(&Componente::Amule)
        }
    };
    // Va delante, y sin salida agota sus intentos antes de dejar paso.
    gestor.prescindir(Componente::Reproductor, true);
    gestor.prescindir(Componente::Amule, true);
    assert!(!tocados(&gestor).await, "apagado no se prepara");
    gestor.prescindir(Componente::Amule, false);
    assert!(tocados(&gestor).await, "encendido, sí");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn preparar_todo_con_artefacto_falso_y_reparacion_tras_rotura() {
    let dir = std::env::temp_dir().join(format!("undaload-comp-rep-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");

    // Preparamos un .zip falso con un script `mpv` que responde `--version`.
    let src = dir.join("zip-src");
    std::fs::create_dir_all(&src).expect("src");
    let fake_mpv = src.join("mpv");
    std::fs::write(&fake_mpv, "#!/bin/sh\necho \"mpv v0.42.0-test\"\n").expect("script");
    asegurar_ejecutable(&fake_mpv).expect("chmod");
    let zip_path = dir.join("fake-mpv.zip");
    let st = std::process::Command::new("/usr/bin/ditto")
        .args(["-c", "-k", "--keepParent"])
        .arg(&fake_mpv)
        .arg(&zip_path)
        .status()
        .expect("ditto");
    assert!(st.success());
    let zip_bytes = std::fs::read(&zip_path).expect("leer zip");
    let (url, _) = servidor_con_range(zip_bytes.clone(), None);
    let art = ArtefactoOficial {
        nombre: "fake-mpv.zip".to_string(),
        url,
        bytes: zip_bytes.len() as u64,
        sha256: sha256_hex(&zip_bytes),
        licencia: "LGPL-2.1".to_string(),
        verificar_firma_pkg: false,
    };

    let gestor = GestorComponentes::nuevo(&dir)
        .solo_en_carpeta(true)
        .con_artefacto(Componente::Reproductor, art);
    gestor
        .reparar(Componente::Reproductor, &|_, _| {})
        .await
        .expect("instala y comprueba mpv falso");
    assert_eq!(
        gestor.estado(Componente::Reproductor),
        EstadoComponente::Listo
    );

    // Rompemos el binario y comprobamos que reparar() lo reinstala solo.
    let bin = gestor.ruta_mpv().expect("ruta mpv");
    std::fs::write(&bin, "#!/bin/sh\nexit 1\n").expect("romper");
    assert!(gestor.comprobar(Componente::Reproductor).await.is_err());
    gestor
        .reparar(Componente::Reproductor, &|_, _| {})
        .await
        .expect("reinstala mpv");
    assert!(gestor.comprobar(Componente::Reproductor).await.is_ok());

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn primera_instalacion_no_deja_copias_rotas_y_limpieza_no_guarda_ninguna_ni_sigue_enlaces() {
    let base = std::env::temp_dir().join(format!("undaload-comp-rota-{}", std::process::id()));
    let externo = std::env::temp_dir().join(format!("undaload-comp-ext-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let _ = std::fs::remove_dir_all(&externo);
    std::fs::create_dir_all(base.join("reproductor")).expect("reproductor vacío");
    std::fs::create_dir_all(&externo).expect("externo");
    std::fs::write(externo.join("importante.txt"), b"no borrar").expect("externo file");

    let src = base.join("zip-src");
    std::fs::create_dir_all(&src).expect("src");
    let fake_mpv = src.join("mpv");
    std::fs::write(&fake_mpv, "#!/bin/sh\necho \"mpv v0.42.0-test\"\n").expect("script");
    asegurar_ejecutable(&fake_mpv).expect("chmod");
    let zip_path = base.join("fake-mpv.zip");
    let st = std::process::Command::new("/usr/bin/ditto")
        .args(["-c", "-k", "--keepParent"])
        .arg(&fake_mpv)
        .arg(&zip_path)
        .status()
        .expect("ditto");
    assert!(st.success());
    let zip_bytes = std::fs::read(&zip_path).expect("leer zip");
    let (url, _) = servidor_con_range(zip_bytes.clone(), None);
    let art = ArtefactoOficial {
        nombre: "fake-mpv.zip".to_string(),
        url,
        bytes: zip_bytes.len() as u64,
        sha256: sha256_hex(&zip_bytes),
        licencia: "LGPL-2.1".to_string(),
        verificar_firma_pkg: false,
    };

    let gestor = GestorComponentes::nuevo(&base)
        .solo_en_carpeta(true)
        .con_artefacto(Componente::Reproductor, art);
    // Primera instalación con `reproductor/` vacío: NO debe dejar `reproductor.rota-*`.
    gestor
        .reparar(Componente::Reproductor, &|_, _| {})
        .await
        .expect("instalar");
    let rotas_iniciales: Vec<_> = std::fs::read_dir(&base)
        .expect("read_dir")
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains(".rota-"))
        .collect();
    assert!(
        rotas_iniciales.is_empty(),
        "no debía dejar copias rotas en primera instalación: {rotas_iniciales:?}"
    );

    // Creamos 3 copias de distintas fechas, algo que no es de la app y un symlink hacia fuera.
    let ahora = 1_800_000_000_u64;
    let vieja = base.join(format!("reproductor.rota-{}", ahora - 10 * 86_400));
    let media = base.join(format!("reproductor.rota-{}", ahora - 2 * 86_400));
    let nueva = base.join(format!("reproductor.rota-{}", ahora - 3600));
    std::fs::create_dir_all(&vieja).expect("vieja");
    std::fs::create_dir_all(&media).expect("media");
    std::fs::create_dir_all(&nueva).expect("nueva");
    let ajena = base.join("reproductor.rota-de-ana");
    std::fs::create_dir_all(&ajena).expect("ajena");
    #[cfg(unix)]
    let symlink_rota = {
        let link = base.join(format!("reproductor.rota-{}", ahora + 10));
        std::os::unix::fs::symlink(&externo, &link).expect("symlink");
        link
    };

    gestor.limpiar_copias_rotas(Componente::Reproductor);
    for copia in [&vieja, &media, &nueva] {
        assert!(!copia.exists(), "una que no va no se guarda");
    }
    assert!(ajena.exists(), "no es de las suyas");
    #[cfg(unix)]
    {
        assert!(symlink_rota.symlink_metadata().is_ok(), "no toca symlinks");
        assert!(
            externo.join("importante.txt").exists(),
            "nunca borra fuera de la carpeta"
        );
    }

    let _ = std::fs::remove_dir_all(&base);
    let _ = std::fs::remove_dir_all(&externo);
}

/// Un reproductor de mentira en un zip, que hace siempre lo mismo.
fn mpv_que(base: &Path, hace: &str) -> Vec<u8> {
    let src = base.join("zip-src");
    std::fs::create_dir_all(&src).expect("src");
    let mpv = src.join("mpv");
    std::fs::write(&mpv, format!("#!/bin/sh\n{hace}\n")).expect("script");
    asegurar_ejecutable(&mpv).expect("chmod");
    let zip = base.join("fake-mpv.zip");
    let st = std::process::Command::new("/usr/bin/ditto")
        .args(["-c", "-k", "--keepParent"])
        .arg(&mpv)
        .arg(&zip)
        .status()
        .expect("ditto");
    assert!(st.success());
    std::fs::read(&zip).expect("leer zip")
}

/// Las carpetas que hay de más en `base`: lo que antes se guardaba en cada fallo.
fn rotas_en(base: &Path) -> Vec<String> {
    std::fs::read_dir(base)
        .expect("carpeta")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains(".rota-"))
        .collect()
}

/// Lo que hace `sandbox-exec` cuando macOS no le deja encerrar nada, como dentro de otra caja.
const SIN_CAJA: &str = "echo 'sandbox-exec: sandbox_apply: Operation not permitted' >&2; exit 71";

/// Cada fallo guardaba la copia y descargaba otra: 32 carpetas y 1,9 GB en tres horas. Se abre la app veinte veces, y en cada una
/// se intenta arreglar.
#[tokio::test]
async fn una_pieza_que_falla_siempre_se_descarga_una_vez_y_no_deja_nada() {
    for (nombre, hace, bajadas) in [
        ("mala", "echo no voy >&2; exit 1", 1),
        ("sin-caja", SIN_CAJA, 1),
    ] {
        let base =
            std::env::temp_dir().join(format!("undaload-siempre-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("carpeta");
        let zip = mpv_que(&base, hace);
        let (url, pedidas) = servidor_con_range(zip.clone(), None);
        let datos = base.join("datos");
        let gestor = || {
            GestorComponentes::nuevo(&datos)
                .solo_en_carpeta(true)
                .con_artefacto(
                    Componente::Reproductor,
                    ArtefactoOficial {
                        nombre: "fake-mpv.zip".to_string(),
                        url: url.clone(),
                        bytes: zip.len() as u64,
                        sha256: sha256_hex(&zip),
                        licencia: String::new(),
                        verificar_firma_pkg: false,
                    },
                )
        };
        for vez in 0..20 {
            let g = gestor();
            let fin = g.reparar(Componente::Reproductor, &|_, _| {}).await;
            assert!(fin.is_err(), "{nombre}, {vez}");
            assert_eq!(rotas_en(&datos), Vec::<String>::new(), "{nombre}, {vez}");
            let espera = [1, 6].get(vez).copied().unwrap_or(24) * 3_600;
            let EstadoComponente::Fallo { reintento_en, .. } = g.estado(Componente::Reproductor)
            else {
                panic!("{nombre}, {vez}: no consta que falle");
            };
            assert_eq!(reintento_en.as_secs(), espera, "{nombre}, {vez}");
            // Al abrirla otra vez se sabe que aún no toca.
            let queda = gestor().espera_su_turno(Componente::Reproductor);
            let queda = queda.expect("espera").as_secs();
            assert!(queda <= espera && queda + 60 > espera, "{nombre}: {queda}");
        }
        assert_eq!(pedidas.load(Ordering::SeqCst), bajadas, "{nombre}");
        // Si la persona lo pide, se prueba desde el principio.
        gestor().olvidar_tropiezo(Componente::Reproductor);
        assert!(gestor().espera_su_turno(Componente::Reproductor).is_none());
        let _ = std::fs::remove_dir_all(&base);
    }
}

/// Un antivirus que estaba bien y al que macOS no deja arrancar no se toca ni se descarga; al dejarle, va el mismo.
#[tokio::test]
async fn al_que_no_le_dejan_arrancar_no_se_le_da_por_roto() {
    let base = std::env::temp_dir().join(format!("undaload-no-arranca-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let bin = base.join("antivirus/bin");
    std::fs::create_dir_all(&bin).expect("carpeta");
    let pone = |hace: &str| {
        for nombre in ["clamscan", "freshclam"] {
            let programa = bin.join(nombre);
            std::fs::write(&programa, format!("#!/bin/sh\n{hace}\n")).expect("script");
            asegurar_ejecutable(&programa).expect("chmod");
        }
    };
    let (url, pedidas) = servidor_con_range(vec![1; 64], None);
    let gestor = GestorComponentes::nuevo(&base)
        .solo_en_carpeta(true)
        .con_artefacto(
            Componente::Antivirus,
            ArtefactoOficial {
                nombre: "clamav.pkg".to_string(),
                url,
                bytes: 64,
                sha256: sha256_hex(&[1; 64]),
                licencia: String::new(),
                verificar_firma_pkg: false,
            },
        );
    pone(SIN_CAJA);
    // Lo que dejaron las versiones de antes.
    let vieja = base.join("antivirus.rota-1798519105");
    std::fs::create_dir_all(&vieja).expect("vieja");
    for _ in 0..20 {
        let fin = gestor.reparar(Componente::Antivirus, &|_, _| {}).await;
        assert!(NoArranca::es(fin.expect_err("no arranca").as_ref()));
    }
    assert!(bin.join("clamscan").is_file(), "sigue en su sitio");
    assert_eq!(pedidas.load(Ordering::SeqCst), 0, "se ha descargado");
    assert_eq!(rotas_en(&base).len(), 1, "solo la que había");
    pone("echo ClamAV 1.5.5");
    let fin = gestor.reparar(Componente::Antivirus, &|_, _| {}).await;
    fin.expect("ya le dejan");
    assert_eq!(
        gestor.estado(Componente::Antivirus),
        EstadoComponente::Listo
    );
    assert!(gestor.espera_su_turno(Componente::Antivirus).is_none());
    assert_eq!(rotas_en(&base), Vec::<String>::new());
    let _ = std::fs::remove_dir_all(&base);
}

/// Rota de verdad y sin poder traer otra: se queda en su sitio, y no en una carpeta aparte.
#[tokio::test]
async fn sin_poder_traer_otra_no_se_guarda_aparte() {
    let base = std::env::temp_dir().join(format!("undaload-sin-otra-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let suya = base.join("reproductor");
    std::fs::create_dir_all(&suya).expect("carpeta");
    std::fs::write(suya.join("mpv"), "#!/bin/sh\nexit 1\n").expect("script");
    asegurar_ejecutable(&suya.join("mpv")).expect("chmod");
    std::fs::write(suya.join("fake-mpv.zip.parcial"), "a medias").expect("parcial");
    let gestor = GestorComponentes::nuevo(&base)
        .solo_en_carpeta(true)
        .con_artefacto(
            Componente::Reproductor,
            ArtefactoOficial {
                nombre: "fake-mpv.zip".to_string(),
                // Ahí no escucha nadie.
                url: "http://127.0.0.1:9/fake-mpv.zip".to_string(),
                bytes: 1_000,
                sha256: "0".repeat(64),
                licencia: String::new(),
                verificar_firma_pkg: false,
            },
        );
    let fin = gestor.reparar(Componente::Reproductor, &|_, _| {}).await;
    assert!(fin.is_err() && rotas_en(&base).is_empty());
    assert!(suya.join("mpv").is_file() && suya.join("fake-mpv.zip.parcial").is_file());
    // Lo que falla es la red: se prueba pronto.
    assert!(gestor.espera_su_turno(Componente::Reproductor).is_none());
    let _ = std::fs::remove_dir_all(&base);
}

/// `.zip` con un yt-dlp de mentira que dice ser `version`.
fn zip_ytdlp(base: &Path, version: &str) -> Vec<u8> {
    let src = base.join(format!("src-{version}"));
    std::fs::create_dir_all(&src).expect("src");
    let bin = src.join("yt-dlp_macos");
    std::fs::write(&bin, format!("#!/bin/sh\necho {version}\n")).expect("script");
    asegurar_ejecutable(&bin).expect("chmod");
    let zip = base.join(format!("{version}.zip"));
    let st = std::process::Command::new("/usr/bin/ditto")
        .args(["-c", "-k"])
        .arg(&src)
        .arg(&zip)
        .status()
        .expect("ditto");
    assert!(st.success());
    std::fs::read(&zip).expect("zip")
}

pub(crate) fn artefacto_local(datos: Vec<u8>) -> ArtefactoOficial {
    let (bytes, sha256) = (datos.len() as u64, sha256_hex(&datos));
    let (url, _) = servidor_con_range(datos, None);
    ArtefactoOficial {
        nombre: YTDLP_PAQUETE.to_string(),
        url,
        bytes,
        sha256,
        licencia: String::new(),
        verificar_firma_pkg: false,
    }
}

#[tokio::test]
async fn yt_dlp_cambia_de_version_conservando_la_anterior() {
    let dir = std::env::temp_dir().join(format!("undaload-comp-ytdlp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let gestor = GestorComponentes::nuevo(dir.join("datos")).con_artefacto(
        Componente::Extractor,
        artefacto_local(zip_ytdlp(&dir, YTDLP_VERSION)),
    );
    gestor
        .reparar(Componente::Extractor, &|_, _| {})
        .await
        .expect("primera instalación");
    assert_eq!(gestor.version_extractor().as_deref(), Some(YTDLP_VERSION));

    for version in ["2027.1.2", "2027.1.10"] {
        gestor
            .instalar_ytdlp(
                version,
                &artefacto_local(zip_ytdlp(&dir, version)),
                &|_, _| {},
            )
            .await
            .expect("versión nueva");
        assert_eq!(gestor.version_extractor().as_deref(), Some(version));
    }
    let extractor = gestor.carpeta_extractor();
    assert!(extractor.join("2027.1.2").is_dir(), "conserva la anterior");
    assert!(
        !extractor.join(YTDLP_VERSION).exists(),
        "y ninguna más antigua"
    );

    // Un paquete que no es la versión que se dijo no sustituye a la que funciona.
    let otra = artefacto_local(zip_ytdlp(&dir, "2025.1.1"));
    assert!(
        gestor
            .instalar_ytdlp("2027.2.1", &otra, &|_, _| {})
            .await
            .is_err()
    );
    assert_eq!(gestor.version_extractor().as_deref(), Some("2027.1.10"));
    gestor
        .comprobar(Componente::Extractor)
        .await
        .expect("sigue funcionando");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn versiones_y_huellas_de_yt_dlp() {
    assert!(es_version_mayor("2026.12.12", "2026.12.9"));
    assert!(es_version_mayor("2026.12.12.1", "2026.12.12"));
    assert!(!es_version_mayor("2026.12.12", "2026.12.12"));
    assert!(!es_version_mayor("../../otra", "2026.12.12"));
    assert!(!es_version_ytdlp("2026.12"));
    assert!(!es_version_ytdlp("2026.12.x"));
    let sumas = include_str!("../../recursos/ytdlp-2026.12.12-SHA2-256SUMS");
    assert_eq!(
        huella_en_sumas(sumas, YTDLP_PAQUETE),
        Some(artefacto_ytdlp_oficial().sha256),
        "la huella fijada es la que publicó yt-dlp"
    );
    assert_eq!(huella_en_sumas(sumas, "macos.zip"), None);
}

#[tokio::test]
#[ignore = "prueba en vivo: baja yt-dlp, Deno y ffmpeg y renueva yt-dlp desde una versión antigua"]
async fn en_vivo_prepara_lo_de_video_y_renueva_el_extractor() {
    let dir = std::env::temp_dir().join(format!("undaload-comp-video-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let gestor = GestorComponentes::nuevo(dir.join("datos"));
    // Se parte de una versión vieja de mentira: la renovación tiene que bajar la de verdad.
    gestor
        .instalar_ytdlp(
            "2020.1.1",
            &artefacto_local(zip_ytdlp(&dir, "2020.1.1")),
            &|_, _| {},
        )
        .await
        .expect("versión vieja");
    let herramientas = gestor.asegurar_video(&|_, _| {}).await.expect("vídeo");
    println!("{herramientas:?}");
    assert!(
        gestor
            .renovar_extractor("2020.1.1", &|_, _| {})
            .await
            .expect("renovar")
    );
    println!("yt-dlp renovado a {:?}", gestor.version_extractor());
    gestor
        .comprobar(Componente::Extractor)
        .await
        .expect("la nueva funciona");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn lo_que_falla_se_reintenta_cuando_se_dijo_y_no_al_dia_siguiente() {
    let fallo = |s| EstadoComponente::Fallo {
        motivo: String::new(),
        reintento_en: Duration::from_secs(s),
    };
    let mut estados = HashMap::from([(Componente::Amule, EstadoComponente::Listo)]);
    assert_eq!(espera_siguiente(&estados), INTERVALO_DIARIO);
    estados.insert(Componente::Antivirus, fallo(120));
    estados.insert(Componente::Firmas, fallo(30));
    assert_eq!(espera_siguiente(&estados), Duration::from_secs(30));
    // Un fallo de lo de vídeo no despierta la revisión diaria, que no lo arreglaría.
    estados.insert(Componente::Extractor, fallo(1));
    assert_eq!(espera_siguiente(&estados), Duration::from_secs(30));
}

#[test]
fn parsea_porcentaje_bateria() {
    let muestra = "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=1)	18%; discharging; 1:10 remaining";
    assert_eq!(parsear_porcentaje_bateria(muestra), Some(18));
}

#[test]
fn ningun_command_new_usa_herramientas_de_desarrollo() {
    // Lista estricta de literales de ejecutables permitidos en `Command::new("…")` (todos de
    // serie en macOS; `mkfifo` solo en pruebas). Cualquier herramienta de Xcode/CLT/Homebrew
    // (install_name_tool, otool, lipo, python3, git, make, brew, …) hace fallar esta prueba.
    const PERMITIDOS: &[&str] = &[
        "/bin/date",
        "/bin/df",
        "/bin/kill",
        "/bin/ps",
        "/bin/sh",
        "/sbin/ifconfig",
        "/sbin/mount",
        "/sbin/route",
        "/usr/bin/chflags",
        "/usr/bin/codesign",
        "/usr/bin/ditto",
        "/usr/bin/hdiutil",
        "/usr/bin/mdfind",
        "/usr/bin/nice",
        "/usr/bin/open",
        "/usr/bin/pgrep",
        "/usr/bin/plutil",
        "/usr/bin/pmset",
        "/usr/bin/sandbox-exec",
        "/usr/bin/sw_vers",
        "/usr/bin/tar",
        "/usr/sbin/pkgutil",
        "/usr/sbin/taskpolicy",
        "/usr/sbin/spctl",
        "/usr/libexec/ApplicationFirewall/socketfilterfw",
        "df",
        "mkfifo",
        "tar",
        "/usr/bin/xattr",
        "xattr",
    ];
    fn recolectar_rs(dir: &Path, salida: &mut Vec<PathBuf>) {
        for entrada in std::fs::read_dir(dir).expect("read_dir") {
            let ruta = entrada.expect("entrada").path();
            if ruta.is_dir() {
                recolectar_rs(&ruta, salida);
            } else if ruta.extension().and_then(|e| e.to_str()) == Some("rs")
                && !matches!(
                    ruta.file_name().and_then(|n| n.to_str()),
                    Some("pruebas.rs" | "tests.rs")
                )
            {
                salida.push(ruta);
            }
        }
    }
    let src_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut archivos_rs = Vec::new();
    recolectar_rs(&src_dir, &mut archivos_rs);
    let mut encontrados = Vec::new();
    for ruta in archivos_rs {
        let texto = std::fs::read_to_string(&ruta).expect("leer rs");
        let archivo = ruta
            .strip_prefix(&src_dir)
            .unwrap_or(&ruta)
            .to_string_lossy()
            .into_owned();
        // Las ayudas de las pruebas de todo el crate: `lib.rs` solo las compila con ellas.
        if archivo.starts_with("pruebas/") {
            continue;
        }
        let lineas: Vec<&str> = texto.lines().collect();
        for (idx, linea) in lineas.iter().enumerate() {
            let trim = linea.trim_start();
            // Solo código de producción: las pruebas pueden invocar utilidades de sistema auxiliares.
            if trim == "#[cfg(test)]"
                && lineas
                    .get(idx + 1)
                    .and_then(|sig| sig.trim_start().split(" {").next())
                    .is_some_and(|sig| {
                        sig.starts_with("mod ") || sig.starts_with("pub(super) mod ")
                    })
            {
                break;
            }
            // Omitir líneas de comentario puro.
            if trim.starts_with("//") || trim.starts_with("///") || trim.starts_with("//!") {
                continue;
            }
            let Some(pos) = linea.find("Command::new(\"") else {
                continue;
            };
            let resto = &linea[pos + "Command::new(\"".len()..];
            let Some(fin) = resto.find('"') else {
                continue;
            };
            let ejecutable = &resto[..fin];
            if !PERMITIDOS.contains(&ejecutable) {
                encontrados.push(format!("{archivo}:{}: {ejecutable}", idx + 1));
            }
        }
    }
    assert!(
        encontrados.is_empty(),
        "ejecutables no permitidos en Command::new: {encontrados:?}"
    );
}

#[test]
fn reescribir_rpath_macho_actualiza_thin_y_fat_in_place() {
    let mut thin = vec![0u8; 32 + 40];
    thin[0..4].copy_from_slice(&MH_MAGIC_64.to_le_bytes());
    thin[16..20].copy_from_slice(&1u32.to_le_bytes()); // ncmds
    thin[20..24].copy_from_slice(&40u32.to_le_bytes()); // sizeofcmds
    thin[32..36].copy_from_slice(&LC_RPATH.to_le_bytes());
    thin[36..40].copy_from_slice(&40u32.to_le_bytes()); // cmdsize
    thin[40..44].copy_from_slice(&12u32.to_le_bytes()); // str offset
    let orig = RPATH_CLAMAV_ORIGEN.as_bytes();
    thin[44..44 + orig.len()].copy_from_slice(orig);

    // Envolvemos en cabecera fat/universal con 1 arquitectura.
    let mut fat = vec![0u8; 8 + 20];
    fat[0..4].copy_from_slice(&FAT_MAGIC.to_be_bytes());
    fat[4..8].copy_from_slice(&1u32.to_be_bytes());
    fat[16..20].copy_from_slice(&28u32.to_be_bytes()); // offset
    fat[20..24].copy_from_slice(&(thin.len() as u32).to_be_bytes()); // size
    fat.extend_from_slice(&thin);

    assert!(
        reescribir_rpath_macho(&mut fat, RPATH_CLAMAV_ORIGEN, "@executable_path/../lib")
            .expect("reescribir")
    );
    let region = &fat[28 + 44..28 + 72];
    let fin = region.iter().position(|&b| b == 0).expect("null");
    assert_eq!(
        std::str::from_utf8(&region[..fin]).expect("utf8"),
        "@executable_path/../lib"
    );
    // Segunda pasada: idempotente (ya no hay nada que cambiar).
    assert!(
        !reescribir_rpath_macho(&mut fat, RPATH_CLAMAV_ORIGEN, "@executable_path/../lib")
            .expect("idempotente")
    );
}

#[test]
fn seleccion_de_componentes_por_version_y_arquitectura() {
    let casos = [
        ((13, 0, 0), Arquitectura::Arm64),
        ((14, 0, 0), Arquitectura::Arm64),
        ((14, 7, 9), Arquitectura::Arm64),
        ((14, 8, 0), Arquitectura::Arm64),
        ((15, 0, 0), Arquitectura::Arm64),
        ((26, 0, 0), Arquitectura::Arm64),
        ((27, 0, 0), Arquitectura::Arm64),
        ((27, 2, 1), Arquitectura::Arm64),
        ((13, 0, 0), Arquitectura::X86_64),
        ((14, 8, 0), Arquitectura::X86_64),
        ((15, 0, 0), Arquitectura::X86_64),
        ((26, 4, 0), Arquitectura::X86_64),
        ((27, 2, 1), Arquitectura::X86_64),
    ];
    for ((ma, me, pa), arq) in casos {
        let s = SistemaMac::nuevo(VersionMac::nueva(ma, me, pa), arq);
        // aMule, yt-dlp, Deno y ffmpeg existen para todas las versiones >= 13 en arm64 y x86_64.
        assert_eq!(motivo_incompatible(Componente::Amule, s), None);
        assert_eq!(motivo_incompatible(Componente::Extractor, s), None);
        assert_eq!(motivo_incompatible(Componente::Javascript, s), None);
        assert_eq!(motivo_incompatible(Componente::Conversor, s), None);

        // Deno y ffmpeg eligen la arquitectura exacta.
        let deno = seleccionar_deno(s);
        let ff = seleccionar_ffmpeg(s);
        if arq.es_arm64() {
            assert!(deno.nombre.contains("aarch64"));
            assert!(ff.url.contains("/arm64/"));
        } else {
            assert!(deno.nombre.contains("x86_64"));
            assert!(ff.url.contains("/amd64/"));
        }

        // ClamAV 1.5.5 y sus firmas exigen macOS >= 14.8.
        let espera_clam = s.version >= VersionMac::nueva(14, 8, 0);
        assert_eq!(seleccionar_clamav(s).is_ok(), espera_clam);
        assert_eq!(
            motivo_incompatible(Componente::Firmas, s).is_none(),
            espera_clam
        );

        // mpv elige el binario cuyo minos encaja de verdad.
        match (arq, s.version) {
            (Arquitectura::Arm64, v) if v >= VersionMac::nueva(27, 2, 0) => {
                assert_eq!(
                    seleccionar_mpv(s).unwrap().nombre,
                    "mpv-v0.42.0-macos-27-arm.zip"
                );
            }
            (Arquitectura::Arm64, v) if v >= VersionMac::nueva(26, 0, 0) => {
                assert_eq!(
                    seleccionar_mpv(s).unwrap().nombre,
                    "mpv-v0.42.0-macos-26-arm.zip"
                );
            }
            (Arquitectura::Arm64, v) if v >= VersionMac::nueva(15, 0, 0) => {
                assert_eq!(
                    seleccionar_mpv(s).unwrap().nombre,
                    "mpv-v0.42.0-macos-15-arm.zip"
                );
            }
            (Arquitectura::Arm64, v) if v >= VersionMac::nueva(14, 0, 0) => {
                assert_eq!(
                    seleccionar_mpv(s).unwrap().nombre,
                    "mpv-v0.41.0-macos-14-arm.zip"
                );
            }
            (Arquitectura::X86_64, v) if v >= VersionMac::nueva(15, 0, 0) => {
                assert_eq!(
                    seleccionar_mpv(s).unwrap().nombre,
                    "mpv-v0.42.0-macos-15-intel.zip"
                );
            }
            _ => {
                assert!(seleccionar_mpv(s).is_err());
            }
        }
    }
}

#[tokio::test]
async fn preparar_incompatible_no_descarga_ni_reintenta() {
    let dir = std::env::temp_dir().join(format!("undaload-comp-incomp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");

    let gestor = GestorComponentes::nuevo(&dir)
        .solo_en_carpeta(true)
        .con_sistema(SistemaMac::nuevo(
            VersionMac::nueva(13, 6, 0),
            Arquitectura::X86_64,
        ))
        .con_comprobador_entorno(CondicionesEntorno::default);
    // Comprobamos por separado mediante `asegurar` y `motivo_incompatible` para no tocar red
    // con aMule (que sí es compatible en macOS 13 Intel).
    let res = gestor
        .asegurar(
            &[
                Componente::Antivirus,
                Componente::Firmas,
                Componente::Reproductor,
            ],
            &|_, _| {},
        )
        .await;
    assert!(res.is_err());
    assert!(matches!(
        gestor.estado(Componente::Antivirus),
        EstadoComponente::NoCompatible { .. }
    ));
    assert!(!gestor.carpeta_antivirus().exists());
    assert!(!gestor.carpeta_reproductor().exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn limpiar_restos_conserva_el_parcial_activo_y_borra_sobrantes() {
    let dir = std::env::temp_dir().join(format!("undaload-comp-restos-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("pkg-expandido")).expect("pkg-expandido");
    std::fs::create_dir_all(dir.join("extraido-tmp")).expect("extraido-tmp");
    std::fs::write(dir.join("actual.tmp"), b"1").expect("actual.tmp");
    std::fs::write(dir.join("viejo.zip"), b"2").expect("viejo.zip");
    std::fs::write(dir.join("viejo.zip.parcial"), b"3").expect("viejo.zip.parcial");
    std::fs::write(dir.join("actual.zip.parcial"), b"reanudar").expect("parcial activo");

    limpiar_restos_en(&dir, "actual.zip");

    assert!(!dir.join("pkg-expandido").exists());
    assert!(!dir.join("extraido-tmp").exists());
    assert!(!dir.join("actual.tmp").exists());
    assert!(!dir.join("viejo.zip").exists());
    assert!(!dir.join("viejo.zip.parcial").exists());
    assert_eq!(
        std::fs::read(dir.join("actual.zip.parcial")).expect("conservado"),
        b"reanudar"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Cerrar la app con mpv instalado y su copia sin hacer no la deja sin reproductor: la hace quien
/// primero la necesite, y los demás esperan a esa.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "en vivo: pide en UNDALOAD_PRUEBA_DATOS el mpv que deja la prueba de la primera vez"]
async fn en_vivo_la_copia_a_medias_se_acaba_una_sola_vez() {
    let datos = PathBuf::from(std::env::var_os("UNDALOAD_PRUEBA_DATOS").expect("datos"));
    let gestor = GestorComponentes::nuevo(&datos).solo_en_carpeta(true);
    let incrustado = gestor.carpeta_incrustado();
    let _ = std::fs::remove_dir_all(&incrustado);
    // Lo que deja un cierre a mitad de la copia.
    std::fs::create_dir_all(incrustado.with_extension("nueva").join("lib")).expect("a medias");
    assert!(gestor.biblioteca_mpv().is_none() && gestor.se_puede_incrustar());
    let avances = Arc::new(Mutex::new(Vec::new()));
    let ver = |gestor: GestorComponentes, avances: Arc<Mutex<Vec<f32>>>| async move {
        let avance = move |a| avances.lock().expect("lista").push(a);
        gestor.preparar_incrustado(&avance).await
    };
    let inicio = Instant::now();
    let (a, b, c) = tokio::join!(
        ver(gestor.clone(), avances.clone()),
        gestor.comprobar(Componente::Reproductor),
        ver(gestor.clone(), avances.clone()),
    );
    println!("las tres en {:?}", inicio.elapsed());
    let lista = gestor.biblioteca_mpv().expect("hecha");
    assert_eq!(a.expect("primera"), lista);
    b.expect("comprobada");
    assert_eq!(c.expect("segunda"), lista);
    assert!(!incrustado.with_extension("nueva").exists());
    assert!(avances.lock().expect("lista").len() < 200);
    let inicio = Instant::now();
    gestor
        .preparar_incrustado(&|a| panic!("ya estaba: {a}"))
        .await
        .expect("hecha");
    assert!(inicio.elapsed() < Duration::from_millis(300));
}

/// Instala de cero lo que ejecuta código y mide la primera comprobación, que es la que espera a que
/// macOS lo revise. Con `UNDALOAD_PRUEBA_DATOS`, lo instalado se queda ahí.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "en vivo: baja mpv, ffmpeg, Deno, yt-dlp y ClamAV en una carpeta temporal"]
async fn en_vivo_lo_que_tarda_macos_la_primera_vez() {
    let fija = std::env::var_os("UNDALOAD_PRUEBA_DATOS").map(PathBuf::from);
    let dir = fija.clone().unwrap_or_else(|| {
        std::env::temp_dir().join(format!("undaload-comp-primera-{}", std::process::id()))
    });
    std::fs::create_dir_all(&dir).expect("dir");
    let gestor = GestorComponentes::nuevo(&dir).solo_en_carpeta(true);
    for comp in [
        Componente::Reproductor,
        Componente::Conversor,
        Componente::Javascript,
        Componente::Extractor,
        Componente::Antivirus,
    ] {
        let avances = Arc::new(Mutex::new(Vec::new()));
        let apunta = avances.clone();
        let avisar = move |_, e| {
            if let EstadoComponente::Preparando { que, progreso } = e
                && que.contains("macOS")
            {
                apunta.lock().expect("lista").push(progreso);
            }
        };
        gestor.instalar(comp, &avisar).await.expect("instala");
        gestor.configurar(comp).await.expect("configura");
        let mut tardan = Vec::new();
        for _ in 0..2 {
            let inicio = Instant::now();
            gestor.actualizar(comp, &avisar).await.expect("funciona");
            tardan.push(inicio.elapsed());
        }
        let avances = avances.lock().expect("lista").clone();
        println!(
            "{comp:?}: la primera {:?}, la segunda {:?}; avances {avances:?}",
            tardan[0], tardan[1]
        );
        assert!(
            tardan[1] < Duration::from_secs(5),
            "{comp:?} ya estaba revisado"
        );
    }
    if fija.is_none() {
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[tokio::test]
#[ignore = "prueba en vivo: descarga e instala aMule, ClamAV, firmas y mpv en carpeta temporal desde cero"]
async fn en_vivo_instala_y_comprueba_todos_los_componentes_aislados() {
    let dir = std::env::temp_dir().join(format!("undaload-comp-vivo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");

    let gestor = GestorComponentes::nuevo(&dir)
        .solo_en_carpeta(true)
        .con_comprobador_entorno(CondicionesEntorno::default);
    let ultimo = Arc::new(Mutex::new(HashMap::<Componente, i32>::new()));
    let ultimo_cb = ultimo.clone();
    gestor
        .preparar_todo(&move |comp, est| match est {
            EstadoComponente::Preparando { que, progreso } => {
                let pct = (progreso * 100.0) as i32;
                let mut map = ultimo_cb.lock().expect("lock");
                let prev = map.get(&comp).copied().unwrap_or(-10);
                if pct >= prev + 25 || pct >= 90 {
                    map.insert(comp, pct);
                    println!("[{comp:?}] {que} ({pct}%)");
                }
            }
            otro => println!("[{comp:?}] {otro:?}"),
        })
        .await;

    for comp in Componente::TODOS {
        let estado = gestor.estado(comp);
        println!("ESTADO FINAL {comp:?}: {estado:?}");
        assert_eq!(estado, EstadoComponente::Listo, "{comp:?} no quedó Listo");
    }
    // Verifica que ninguno apunta fuera de `dir`.
    for comp in Componente::TODOS {
        let info = gestor.detectar(comp).expect("detectado");
        assert!(
            info.ruta.starts_with(&dir) && !info.del_sistema,
            "{comp:?} usó ruta ajena: {}",
            info.ruta.display()
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

/// Un reproductor de mentira instalado en `dir` y servido desde este equipo.
async fn con_reproductor(dir: &Path) -> (GestorComponentes, PathBuf) {
    let src = dir.join("zip-src");
    std::fs::create_dir_all(&src).expect("src");
    let mpv = src.join("mpv");
    std::fs::write(&mpv, "#!/bin/sh\necho \"mpv v0.42.0-test\"\n").expect("script");
    asegurar_ejecutable(&mpv).expect("chmod");
    let zip = dir.join("mpv.zip");
    let st = std::process::Command::new("/usr/bin/ditto")
        .args(["-c", "-k", "--keepParent"])
        .arg(&mpv)
        .arg(&zip)
        .status()
        .expect("ditto");
    assert!(st.success());
    let gestor = GestorComponentes::nuevo(dir)
        .solo_en_carpeta(true)
        .con_artefacto(
            Componente::Reproductor,
            artefacto_local(std::fs::read(&zip).expect("zip")),
        );
    gestor
        .reparar(Componente::Reproductor, &|_, _| {})
        .await
        .expect("instala");
    let mpv = gestor.ruta_mpv().expect("mpv");
    (gestor, mpv)
}

/// Lo que le puede pasar a un programa con la app abierta, de una en una.
#[tokio::test]
async fn lo_que_se_estropea_con_la_app_abierta_se_nota_y_se_arregla_solo() {
    use std::os::unix::fs::PermissionsExt;
    type Romper = fn(&Path);
    let maneras: [(&str, Romper); 5] = [
        ("borrado", |r| std::fs::remove_file(r).expect("borrar")),
        ("a medias", |r| {
            let entero = std::fs::read(r).expect("leer");
            std::fs::write(r, &entero[..entero.len() / 2]).expect("cortar");
        }),
        ("vacío", |r| std::fs::write(r, b"").expect("vaciar")),
        ("sin permiso", |r| {
            std::fs::set_permissions(r, std::fs::Permissions::from_mode(0o644)).expect("chmod");
        }),
        ("de otra arquitectura", |r| {
            // Un Mach-O de PowerPC.
            let mut ajeno = vec![0xFE, 0xED, 0xFA, 0xCE, 0, 0, 0, 18];
            ajeno.resize(4096, 0);
            std::fs::write(r, ajeno).expect("cambiar");
        }),
    ];
    let dir = std::env::temp_dir().join(format!("undaload-comp-roto-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let (gestor, mpv) = con_reproductor(&dir).await;
    assert!(gestor.arreglar_averiados(false).await.is_empty(), "va bien");
    for (que, romper) in maneras {
        romper(&mpv);
        let averiados = gestor.averiados();
        assert_eq!(averiados.len(), 1, "{que}: {averiados:?}");
        let hechos = gestor.arreglar_averiados(false).await;
        assert_eq!(
            hechos,
            [Arreglado {
                componente: Componente::Reproductor,
                error: None
            }],
            "{que}"
        );
        assert!(
            gestor.comprobar(Componente::Reproductor).await.is_ok(),
            "{que}"
        );
        assert!(gestor.averiados().is_empty(), "{que}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn lo_que_no_se_puede_arreglar_se_dice_y_espera_su_turno_salvo_que_se_pida() {
    let dir = std::env::temp_dir().join(format!("undaload-comp-espera-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let (gestor, mpv) = con_reproductor(&dir).await;
    // Ahora el servidor da otra cosa.
    let (url, llamadas) = servidor_con_range(b"otra cosa".to_vec(), None);
    let bueno = gestor.artefactos.lock().expect("lock").insert(
        Componente::Reproductor,
        ArtefactoOficial {
            url,
            bytes: 9,
            ..artefacto_local(b"lo publicado".to_vec())
        },
    );
    std::fs::remove_file(&mpv).expect("borrar");
    let hechos = gestor.arreglar_averiados(false).await;
    assert!(hechos.len() == 1 && hechos[0].error.is_some(), "{hechos:?}");
    assert!(
        matches!(
            gestor.estado(Componente::Reproductor),
            EstadoComponente::Fallo { .. }
        ),
        "no se queda «preparando» para siempre"
    );
    assert_eq!(gestor.averiados().len(), 1);
    let antes = llamadas.load(Ordering::SeqCst);
    assert!(
        gestor.arreglar_averiados(false).await.is_empty(),
        "aún no toca"
    );
    assert_eq!(llamadas.load(Ordering::SeqCst), antes, "ni se pregunta");

    gestor
        .artefactos
        .lock()
        .expect("lock")
        .insert(Componente::Reproductor, bueno.expect("el de antes"));
    let hechos = gestor.arreglar_averiados(true).await;
    assert!(hechos.len() == 1 && hechos[0].error.is_none(), "{hechos:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Con la base dañada `freshclam` dice que está al día: hay que apartarla.
#[tokio::test]
async fn unas_firmas_danadas_y_de_hoy_se_cambian() {
    let dir = std::env::temp_dir().join(format!("undaload-comp-firmas-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let gestor = GestorComponentes::nuevo(&dir).solo_en_carpeta(true);
    let bin = gestor.carpeta_antivirus().join("bin");
    std::fs::create_dir_all(&bin).expect("bin");
    std::fs::create_dir_all(gestor.carpeta_firmas()).expect("firmas");
    for (nombre, guion) in [
        (
            "clamscan",
            "#!/bin/sh\ncase \"$*\" in *--version*) echo ClamAV; exit 0;; esac\n\
             for a; do case \"$a\" in --database=*) d=${a#*=};; esac; done\n\
             grep -q rota \"$d/daily.cvd\" && exit 2\nexit 0\n",
        ),
        (
            "freshclam",
            "#!/bin/sh\ncase \"$*\" in *--version*) echo ClamAV; exit 0;; esac\n\
             for a; do case \"$a\" in --datadir=*) d=${a#*=};; esac; done\n\
             for n in main daily; do [ -s \"$d/$n.cvd\" ] || echo nueva > \"$d/$n.cvd\"; done\n",
        ),
    ] {
        std::fs::write(bin.join(nombre), guion).expect("guion");
        asegurar_ejecutable(&bin.join(nombre)).expect("chmod");
    }
    let daily = gestor.carpeta_firmas().join("daily.cvd");
    std::fs::write(gestor.carpeta_firmas().join("main.cvd"), "rota").expect("main");
    std::fs::write(&daily, "rota").expect("daily");
    assert!(gestor.comprobar(Componente::Firmas).await.is_err());
    gestor
        .reparar(Componente::Firmas, &|_, _| {})
        .await
        .expect("se cambian");
    assert_eq!(std::fs::read_to_string(&daily).expect("daily"), "nueva\n");
    assert_eq!(gestor.estado(Componente::Firmas), EstadoComponente::Listo);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Verlo trabajar carga la lista entera, que ocupa más de un giga: con lo mismo de la última vez no se repite.
#[tokio::test]
async fn el_antivirus_solo_se_prueba_otra_vez_si_cambia_algo() {
    let dir = std::env::temp_dir().join(format!("undaload-comp-probada-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let gestor = GestorComponentes::nuevo(&dir).solo_en_carpeta(true);
    let bin = gestor.carpeta_antivirus().join("bin");
    std::fs::create_dir_all(&bin).expect("bin");
    std::fs::create_dir_all(gestor.carpeta_firmas()).expect("firmas");
    // Con el archivo `falla` al lado, analizar falla: así se sabe si se ha llegado a ejecutar.
    let clamscan = "#!/bin/sh\ncase \"$*\" in *--version*) echo ClamAV; exit 0;; esac\n\
                    [ -e \"${0%/*}/../falla\" ] && exit 2\nexit 0\n";
    let freshclam = "#!/bin/sh\necho ClamAV\n";
    for (nombre, guion) in [("clamscan", clamscan), ("freshclam", freshclam)] {
        std::fs::write(bin.join(nombre), guion).expect("guion");
        asegurar_ejecutable(&bin.join(nombre)).expect("chmod");
    }
    let daily = gestor.carpeta_firmas().join("daily.cvd");
    std::fs::write(gestor.carpeta_firmas().join("main.cvd"), "una").expect("main");
    std::fs::write(&daily, "una").expect("daily");
    let falla = gestor.carpeta_antivirus().join("falla");
    let comprobar = async || gestor.comprobar(Componente::Firmas).await.is_ok();

    std::fs::write(&falla, "").expect("falla");
    assert!(!comprobar().await, "la primera vez se prueba");
    assert!(!comprobar().await, "si no va, no se da por probada");
    std::fs::remove_file(&falla).expect("va");
    assert!(comprobar().await);

    std::fs::write(&falla, "").expect("falla");
    assert!(comprobar().await, "con lo mismo no se repite");
    let otra_vez = GestorComponentes::nuevo(&dir).solo_en_carpeta(true);
    assert!(
        otra_vez.comprobar(Componente::Firmas).await.is_ok(),
        "ni al volver a abrir la app"
    );

    std::fs::write(&daily, "otra").expect("daily");
    assert!(!comprobar().await, "con otra lista, sí");
    std::fs::remove_file(&falla).expect("va");
    assert!(comprobar().await);

    std::fs::write(&falla, "").expect("falla");
    std::fs::write(bin.join("clamscan"), format!("{clamscan}# otro\n")).expect("otro");
    assert!(!comprobar().await, "con otro antivirus, también");
    std::fs::remove_file(&falla).expect("va");
    assert!(comprobar().await);

    std::fs::write(&falla, "").expect("falla");
    gestor.firmas().olvidar_la_prueba();
    assert!(!comprobar().await, "ni vale si ha fallado al analizar");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
#[ignore = "baja 7-Zip de su página oficial"]
async fn en_vivo_se_instala_7zz_con_su_huella() {
    let dir = std::env::temp_dir().join(format!("undaload-comp-7zz-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let gestor = GestorComponentes::nuevo(&dir).solo_en_carpeta(true);
    assert_eq!(gestor.ruta_7zz(), None);
    gestor.asegurar_7zz().await.expect("instala");
    let ruta = gestor.ruta_7zz().expect("ruta");
    assert!(ruta.starts_with(&dir) && ruta.with_file_name("License.txt").is_file());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Cada componente, no solo el que se prueba entero: si falta algo suyo, se nota.
#[tokio::test]
async fn de_cada_componente_se_nota_que_le_falta_algo() {
    let dir = std::env::temp_dir().join(format!("undaload-comp-cada-{}", std::process::id()));
    let suyos: [(Componente, &[&str]); 7] = [
        (
            Componente::Amule,
            &[
                "amule/aMule.app/Contents/MacOS/amuled",
                "amule/aMule.app/Contents/MacOS/amuleapi",
            ],
        ),
        (
            Componente::Antivirus,
            &["antivirus/bin/clamscan", "antivirus/bin/freshclam"],
        ),
        (Componente::Firmas, &["firmas/main.cvd", "firmas/daily.cvd"]),
        (Componente::Reproductor, &["reproductor/mpv"]),
        (
            Componente::Extractor,
            &["yt-dlp/actual", "yt-dlp/2026.12.12/yt-dlp_macos"],
        ),
        (Componente::Javascript, &["deno/deno"]),
        (Componente::Conversor, &["ffmpeg/ffmpeg"]),
    ];
    let reponer = || {
        let _ = std::fs::remove_dir_all(&dir);
        for ruta in suyos.iter().flat_map(|(_, r)| *r) {
            let ruta = dir.join(ruta);
            std::fs::create_dir_all(ruta.parent().expect("carpeta")).expect("carpeta");
            std::fs::write(&ruta, "2026.12.12").expect("archivo");
            asegurar_ejecutable(&ruta).expect("chmod");
        }
    };
    for (componente, rutas) in suyos {
        for falta in rutas {
            reponer();
            let gestor = GestorComponentes::nuevo(&dir).solo_en_carpeta(true);
            gestor.marcar(componente, EstadoComponente::Listo, &|_, _| {});
            assert!(gestor.averiados().is_empty(), "{componente:?}");
            std::fs::remove_file(dir.join(falta)).expect("quitar");
            let averiados = gestor.averiados();
            assert_eq!(averiados.len(), 1, "sin {falta}: {averiados:?}");
            assert_eq!(averiados[0].0, componente);
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Con el disco lleno no se instala nada a medias, se dice, y en cuanto hay sitio se arregla.
#[tokio::test]
async fn sin_sitio_un_componente_no_queda_a_medias_y_despues_se_arregla() {
    let base = std::env::temp_dir().join(format!("undaload-comp-lleno-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("base");
    let disco = crate::manager::pruebas::Disco::montar(&base);
    let (gestor, mpv) = con_reproductor(&disco.0).await;
    std::fs::remove_file(&mpv).expect("borrar");
    let relleno = disco.llenar(0);
    let hechos = gestor.arreglar_averiados(false).await;
    assert!(hechos.len() == 1 && hechos[0].error.is_some(), "{hechos:?}");
    assert_eq!(gestor.ruta_mpv(), None, "a medias no parece instalado");
    disco.vaciar(&relleno);
    let hechos = gestor.arreglar_averiados(true).await;
    assert!(hechos.len() == 1 && hechos[0].error.is_none(), "{hechos:?}");
    assert!(gestor.comprobar(Componente::Reproductor).await.is_ok());
    drop(disco);
    let _ = std::fs::remove_dir_all(&base);
}

/// Estos filtros de FFmpeg tienen fallos publicados y ninguna versión que los arregle. Ninguna orden nuestra los usa: si
/// una los necesita, antes hay que mirar si ya están arreglados.
#[test]
fn ninguna_orden_usa_un_filtro_con_un_fallo_sin_arreglar() {
    const FILTROS: [&str; 38] = [
        "aecho",
        "afir",
        "amovie",
        "anlmdn",
        "asegment",
        "avsynctest",
        "blurdetect",
        "bwdif_cuda",
        "chromakey_cuda",
        "crossfeed",
        "dctdnoiz",
        "deshake",
        "drawgraph",
        "drawtext",
        "drawvg",
        "headphone",
        "ladspa",
        "lcevc_metadata",
        "lensfun",
        "mcompand",
        "nlmeans_opencl",
        "qrencode",
        "remap_opencl",
        "removegrain",
        "removelogo",
        "scale_vulkan",
        "showfreqs",
        "showvolume",
        "smartblur",
        "swapuv",
        "v360",
        "vaguedenoiser",
        "yadif_cuda",
        // Con palabras corrientes por nombre: solo cuentan con sus opciones detrás.
        "flanger=",
        "histogram=",
        "movie=",
        "segment=",
        "waveform=",
    ];
    fn mirar(carpeta: &Path, usos: &mut Vec<String>, vistos: &mut usize) {
        for entrada in std::fs::read_dir(carpeta).expect("carpeta") {
            let ruta = entrada.expect("entrada").path();
            if ruta.is_dir() {
                mirar(&ruta, usos, vistos);
                continue;
            }
            // Este es el único que los nombra.
            if ruta.extension().is_none_or(|e| e != "rs")
                || ruta.ends_with("componentes/pruebas.rs")
            {
                continue;
            }
            *vistos += 1;
            let texto = std::fs::read_to_string(&ruta).expect("código");
            let suyos = FILTROS.iter().filter(|f| {
                texto.match_indices(**f).any(|(i, _)| {
                    let de_nombre = |c: char| c.is_alphanumeric() || c == '_';
                    let suelto = !texto[..i].ends_with(de_nombre);
                    let sigue = texto[i + f.len()..].starts_with(de_nombre);
                    suelto && (f.ends_with('=') || !sigue)
                })
            });
            usos.extend(suyos.map(|f| format!("{}: {f}", ruta.display())));
        }
    }
    let (mut usos, mut vistos) = (Vec::new(), 0);
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for quien in ["undaload-engines", "undaload-reproductor"] {
        mirar(&crates.join(quien).join("src"), &mut usos, &mut vistos);
    }
    assert!(vistos > 100, "no ha mirado el código");
    assert!(usos.is_empty(), "{usos:#?}");
}

/// Lo que se baja y se ejecuta sale siempre cifrado, de su sitio, y con su tamaño y su huella ya sabidos.
#[test]
fn todo_programa_oficial_dice_de_donde_sale_y_que_huella_tiene() {
    let mut todos = vec![artefacto_amule_oficial(), artefacto_ytdlp_oficial()];
    for arq in [Arquitectura::Arm64, Arquitectura::X86_64] {
        for (a, b) in [(13, 0), (14, 0), (14, 8), (15, 0), (26, 0), (27, 2)] {
            let s = SistemaMac {
                version: VersionMac::nueva(a, b, 0),
                arquitectura: arq,
            };
            todos.extend([
                seleccionar_7zz(s),
                seleccionar_deno(s),
                seleccionar_ffmpeg(s),
                seleccionar_ffprobe(s),
            ]);
            todos.extend(seleccionar_mpv(s).ok());
            todos.extend(seleccionar_clamav(s).ok());
        }
    }
    let sitios = ["https://github.com/", "https://ffmpeg.martin-riedl.de/"];
    for a in &todos {
        assert!(sitios.iter().any(|s| a.url.starts_with(s)), "{}", a.url);
        let llana = a
            .sha256
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        assert!(a.sha256.len() == 64 && llana, "{}: {}", a.nombre, a.sha256);
        assert!(a.bytes > 0, "{}", a.nombre);
        assert!(
            !a.nombre.contains('/') && !a.nombre.starts_with('.'),
            "{}",
            a.nombre
        );
    }
    // La misma huella en dos direcciones sería un copiar y pegar: uno de los dos no se podría instalar.
    let mut huellas = std::collections::BTreeMap::new();
    for a in &todos {
        let otra = huellas.insert(a.sha256.as_str(), a.url.as_str());
        assert!(otra.is_none_or(|o| o == a.url), "{}", a.url);
    }
}

/// Los programas dicen si está instalado: si llegaran antes que sus bibliotecas, uno a medias constaría como puesto.
#[tokio::test]
async fn un_antivirus_que_no_se_copia_entero_no_consta_como_instalado() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("undaload-comp-clam-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (paquete, destino) = (dir.join("paquete"), dir.join("antivirus"));
    for (ruta, texto) in [
        ("bin/clamscan", "programa uno"),
        ("bin/freshclam", "programa dos"),
        ("lib/libclamav.12.dylib", "biblioteca"),
        ("etc/certs/clamav.crt", "certificado"),
    ] {
        let ruta = paquete.join(ruta);
        std::fs::create_dir_all(ruta.parent().expect("carpeta")).expect("carpeta");
        std::fs::write(ruta, texto).expect("escribir");
    }
    let de = |modo| <std::fs::Permissions as PermissionsExt>::from_mode(modo);
    let biblioteca = paquete.join("lib/libclamav.12.dylib");
    std::fs::set_permissions(&biblioteca, de(0o000)).expect("permisos");
    assert!(instalar_payload_clamav(&paquete, &destino).await.is_err());
    assert!(!destino.join("bin/clamscan").exists() && !destino.join("bin/freshclam").exists());

    // Al volver a intentarlo, un enlace que haya en su sitio se cambia y no se sigue.
    std::fs::set_permissions(&biblioteca, de(0o644)).expect("permisos");
    let ajeno = dir.join("ajeno");
    std::fs::write(&ajeno, "de otro").expect("escribir");
    let puesta = destino.join("lib/libclamav.12.dylib");
    let _ = std::fs::remove_file(&puesta);
    std::os::unix::fs::symlink(&ajeno, &puesta).expect("enlace");
    let (scan, fresh) = instalar_payload_clamav(&paquete, &destino)
        .await
        .expect("instalar");
    let leer = |r: &Path| std::fs::read_to_string(r).expect("leer");
    assert_eq!(
        (leer(&scan), leer(&fresh)),
        ("programa uno".into(), "programa dos".into())
    );
    assert_eq!(
        (leer(&puesta), leer(&ajeno)),
        ("biblioteca".into(), "de otro".into())
    );
    assert_eq!(leer(&destino.join("etc/certs/clamav.crt")), "certificado");
    assert!(!destino.join("bin-nuevo").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Lo que prepara la vigilancia de cada día y lo que se pide con el primer vídeo tienen turnos distintos: si algo estuviera
/// en las dos listas, los dos escribirían a la vez en el mismo archivo a medias.
#[test]
fn nada_se_prepara_por_dos_sitios_a_la_vez() {
    for componente in Componente::TODOS {
        assert!(!Componente::VIDEO.contains(&componente), "{componente:?}");
    }
}

/// Sin red no baja el antivirus, y por eso tampoco su lista: es un fallo, no dos.
#[tokio::test]
async fn sin_antivirus_su_lista_espera_y_no_cuenta_como_otra_averia() {
    let dir = std::env::temp_dir().join(format!("undaload-comp-sin-av-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let nadie = TcpListener::bind("127.0.0.1:0")
        .expect("puerto")
        .local_addr();
    let de_mentira = |nombre: &str| ArtefactoOficial {
        nombre: nombre.to_owned(),
        url: format!("http://{}/{nombre}", nadie.as_ref().expect("dirección")),
        bytes: 10,
        sha256: "00".repeat(32),
        licencia: "MIT".to_owned(),
        verificar_firma_pkg: false,
    };
    let gestor = GestorComponentes::nuevo(&dir)
        .solo_en_carpeta(true)
        .con_comprobador_entorno(CondicionesEntorno::default)
        .con_artefacto(Componente::Antivirus, de_mentira("antivirus.pkg"))
        .con_artefacto(Componente::Reproductor, de_mentira("mpv.zip"));
    gestor.prescindir(Componente::Amule, true);
    gestor.prescindir(Componente::Reproductor, true);
    gestor.preparar_todo(&|_, _| {}).await;
    let EstadoComponente::Fallo { motivo, .. } = gestor.estado(Componente::Antivirus) else {
        panic!("{:?}", gestor.estado(Componente::Antivirus));
    };
    assert_eq!(motivo, "no se ha podido descargar: no se pudo conectar");
    assert_eq!(
        gestor.estado(Componente::Firmas),
        EstadoComponente::Esperando {
            por_que: super::vigilar::AL_ANTIVIRUS.to_owned()
        }
    );
    let averiados: Vec<_> = gestor.averiados().into_iter().map(|(c, _)| c).collect();
    assert_eq!(averiados, [Componente::Antivirus]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Si al paquete, que es el bueno, no se le puede sacar lo de dentro —no cabe, casi siempre—, no hay que bajarlo otra vez.
#[tokio::test]
async fn un_paquete_que_no_se_pudo_abrir_no_se_baja_dos_veces() {
    let dir = std::env::temp_dir().join(format!("undaload-comp-dos-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let datos = b"esto no es un zip".repeat(100);
    let (url, llamadas) = servidor_con_range(datos.clone(), None);
    let artefacto = ArtefactoOficial {
        nombre: "ffmpeg.zip".to_owned(),
        url,
        bytes: datos.len() as u64,
        sha256: sha256_hex(&datos),
        licencia: "MIT".to_owned(),
        verificar_firma_pkg: false,
    };
    let gestor = GestorComponentes::nuevo(&dir)
        .solo_en_carpeta(true)
        .con_artefacto(Componente::Conversor, artefacto);
    for _ in 0..2 {
        assert!(
            gestor
                .instalar(Componente::Conversor, &|_, _| {})
                .await
                .is_err()
        );
    }
    assert_eq!(llamadas.load(Ordering::SeqCst), 1);
    let quedan: Vec<_> = std::fs::read_dir(gestor.carpeta_conversor())
        .expect("carpeta")
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(quedan, ["ffmpeg.zip"], "solo el paquete");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Cabe el paquete y no lo que lleva: se dice que no hay sitio, no queda nada a medias, y al hacer sitio no se baja otra vez.
#[tokio::test]
async fn si_no_cabe_lo_de_dentro_se_dice_y_no_se_repite_la_descarga() {
    let base = std::env::temp_dir().join(format!("undaload-comp-justo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("base");
    let programa = base.join("ffmpeg");
    let mut dentro = b"#!/bin/sh\necho ffmpeg version 9\nexit 0\n".to_vec();
    dentro.resize(6_000_000, b'\n');
    std::fs::write(&programa, dentro).expect("programa");
    asegurar_ejecutable(&programa).expect("chmod");
    let zip = base.join("ffmpeg.zip");
    let hecho = std::process::Command::new("/usr/bin/ditto")
        .args(["-c", "-k"])
        .arg(&programa)
        .arg(&zip)
        .status();
    assert!(hecho.expect("ditto").success());
    let datos = std::fs::read(&zip).expect("zip");
    assert!(datos.len() < 100_000, "{}", datos.len());
    let (url, llamadas) = servidor_con_range(datos.clone(), None);
    let artefacto = ArtefactoOficial {
        nombre: "ffmpeg.zip".to_owned(),
        url,
        bytes: datos.len() as u64,
        sha256: sha256_hex(&datos),
        licencia: "MIT".to_owned(),
        verificar_firma_pkg: false,
    };
    let disco = crate::manager::pruebas::Disco::montar(&base);
    let gestor = GestorComponentes::nuevo(&disco.0)
        .solo_en_carpeta(true)
        .con_artefacto(Componente::Conversor, artefacto);
    let relleno = disco.llenar(3_000_000);
    let error = gestor
        .instalar(Componente::Conversor, &|_, _| {})
        .await
        .expect_err("no cabe");
    assert_eq!(error.to_string(), "No queda espacio en el disco");
    assert!(!gestor.carpeta_conversor().join("extraido-tmp").exists());
    disco.vaciar(&relleno);
    gestor
        .reparar(Componente::Conversor, &|_, _| {})
        .await
        .expect("ya cabe");
    assert_eq!(llamadas.load(Ordering::SeqCst), 1, "una sola descarga");
    drop(disco);
    let _ = std::fs::remove_dir_all(&base);
}

/// Se llena mientras baja: se dice, lo que ha llegado se queda, y con sitio se pide solo lo que falta.
#[tokio::test]
async fn si_el_disco_se_llena_a_media_descarga_se_sigue_por_ahi() {
    let base = std::env::temp_dir().join(format!("undaload-comp-llena-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("base");
    let datos: Vec<u8> = (0..5_000_000_u32).map(|i| (i % 251) as u8).collect();
    let (url, llamadas) = servidor_con_range(datos.clone(), None);
    let artefacto = ArtefactoOficial {
        nombre: "grande.bin".to_owned(),
        url,
        bytes: datos.len() as u64,
        sha256: sha256_hex(&datos),
        licencia: "MIT".to_owned(),
        verificar_firma_pkg: false,
    };
    let disco = crate::manager::pruebas::Disco::montar(&base);
    let destino = disco.0.join("grande.bin");
    let relleno = disco.llenar(2_000_000);
    let bajar = async || bajar(&artefacto, &destino, &Salida::default(), &|_| {}).await;
    let error = bajar().await.expect_err("no cabe");
    assert_eq!(
        crate::fallos::frase(error.as_ref()),
        "No queda espacio en el disco"
    );
    let llegado = std::fs::metadata(disco.0.join("grande.bin.parcial")).expect("a medias");
    assert!(llegado.len() > 1_000_000, "{}", llegado.len());
    disco.vaciar(&relleno);
    bajar().await.expect("ya cabe");
    assert_eq!(std::fs::read(&destino).expect("leer"), datos);
    assert_eq!(llamadas.load(Ordering::SeqCst), 2);
    drop(disco);
    let _ = std::fs::remove_dir_all(&base);
}

/// Al instalar aMule se ejecuta para ver que funciona, y nada más. Eso no puede conectarlo a la red: ni a este Mac, que es lo que
/// intenta el de aquí. Lo dice `docs/privacidad.md`.
#[tokio::test]
async fn comprobar_amule_no_llega_a_la_red() {
    use std::os::unix::fs::PermissionsExt;
    let base = std::env::temp_dir().join(format!("undaload-amule-sin-red-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let gestor = GestorComponentes::nuevo(&base).solo_en_carpeta(true);
    let suyos = gestor.carpeta_amule().join("aMule.app/Contents/MacOS");
    std::fs::create_dir_all(&suyos).expect("carpeta");
    let servidor = TcpListener::bind("127.0.0.1:0").expect("puerto");
    servidor.set_nonblocking(true).expect("sin esperar");
    let puerto = servidor.local_addr().expect("dirección").port();
    let guion = format!(
        "#!/bin/bash\n(exec 3<>/dev/tcp/127.0.0.1/{puerto}) 2>/dev/null\necho \"aMule 3.2.0\"\n"
    );
    for programa in ["amuled", "amuleapi"] {
        let ruta = suyos.join(programa);
        std::fs::write(&ruta, &guion).expect("guion");
        std::fs::set_permissions(&ruta, std::fs::Permissions::from_mode(0o755)).expect("permisos");
    }
    // Suelto sí llega: el guion hace lo que dice.
    let suelto = std::process::Command::new(suyos.join("amuled"))
        .arg("--version")
        .output()
        .expect("se ejecuta");
    assert!(String::from_utf8_lossy(&suelto.stdout).contains("aMule"));
    assert!(servidor.accept().is_ok(), "el guion no ha conectado");

    gestor
        .reparar(Componente::Amule, &|_, _| {})
        .await
        .expect("funciona");
    assert_eq!(gestor.estado(Componente::Amule), EstadoComponente::Listo);
    assert!(servidor.accept().is_err(), "al comprobarlo ha conectado");
    let _ = std::fs::remove_dir_all(&base);
}
