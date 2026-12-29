//! Lo que tarda en irse a la Papelera una tanda, según de quién es cada cosa. Sin pedirlo se hace en pequeño: solo se
//! ve que acaba y que no deja nada atrás. De verdad:
//! `UNDALOAD_MEDIR=7,50,500 cargo test -p undaload-engines --lib muchas -- --nocapture --test-threads 1`.

use std::io::Write as _;
use std::time::Instant;

use super::*;
use crate::manager::pruebas::{con_ed2k_en, leer_peticion};
use crate::salud::basura::Basura;
use crate::store::Store;

/// Lo que mide una película; con huecos, así que no ocupa.
const PELICULA: u64 = 500_000_000;

#[derive(Clone, Copy, Debug, PartialEq)]
enum De {
    /// De una carpeta añadida.
    Nadie,
    Directa,
    Torrent,
    Ed2k,
}

struct Tanda {
    base: PathBuf,
    m: EngineManager,
    ids: Vec<String>,
    rutas: Vec<PathBuf>,
}

impl Drop for Tanda {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn cuantas() -> Vec<usize> {
    let pedidas = std::env::var("UNDALOAD_MEDIR").unwrap_or_default();
    let pedidas: Vec<usize> = pedidas.split(',').filter_map(|n| n.parse().ok()).collect();
    if pedidas.is_empty() { vec![3] } else { pedidas }
}

/// Un aMule con esas terminadas, que contesta como el de verdad.
fn amule(ids: &[String], mide: u64) -> u16 {
    let escucha = std::net::TcpListener::bind((crate::rqbit::anfitrion(), 0)).unwrap();
    let puerto = escucha.local_addr().unwrap().port();
    let mut suyas: Vec<String> = ids.to_vec();
    std::thread::spawn(move || {
        for mut flujo in escucha.incoming().flatten() {
            let Some(pedido) = leer_peticion(&mut flujo) else {
                continue;
            };
            let (estado, cuerpo) = if pedido.contains("GET /api/v1/downloads") {
                let filas: Vec<_> = suyas
                    .iter()
                    .map(|id| {
                        serde_json::json!({
                            "hash": id, "name": "x.mkv", "status": "completed", "size_bytes": mide,
                        })
                    })
                    .collect();
                let cuerpo = serde_json::json!({ "downloads": filas }).to_string();
                ("200 OK", cuerpo)
            } else if pedido.starts_with("DELETE") {
                ("409 Conflict", r#"{"code":"completed"}"#.to_owned())
            } else {
                suyas.retain(|id| !pedido.contains(id.as_str()));
                ("200 OK", r#"{"ok":true}"#.to_owned())
            };
            let cabecera = format!(
                "HTTP/1.1 {estado}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                cuerpo.len()
            );
            let _ = flujo.write_all((cabecera + &cuerpo).as_bytes());
        }
    });
    puerto
}

async fn preparar(de: De, n: usize) -> Tanda {
    static VECES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let vez = VECES.fetch_add(1, Ordering::Relaxed);
    let base = temporal().join(format!("undaload-muchas-{}-{vez}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (bajadas, sesion) = (base.join("bajadas"), base.join("sesion"));
    std::fs::create_dir_all(&bajadas).unwrap();
    std::fs::create_dir_all(&sesion).unwrap();
    // Con más, calcular antes sus huellas tardaría más que la prueba.
    let mide = match de {
        De::Torrent => 60_000,
        De::Ed2k if n > 50 => PELICULA / 50,
        _ if n < 5 => 100_000,
        _ => PELICULA,
    };
    let rutas: Vec<PathBuf> = (0..n)
        .map(|i| {
            let ruta = bajadas.join(format!("{i:03} de {} - {de:?}.mkv", std::process::id()));
            let mut archivo = std::fs::File::create(&ruta).unwrap();
            write!(archivo, "película {i}").unwrap();
            archivo.set_len(mide).unwrap();
            ruta
        })
        .collect();
    let store = Store::abrir(&base.join("undaload.db")).unwrap();
    let mut m = EngineManager::nueva(store).con_rqbit_persistente(&bajadas, &sesion);
    let ids: Vec<String> = match de {
        De::Nadie => Vec::new(),
        De::Directa => (0..n).map(|i| format!("directa:{i}")).collect(),
        De::Ed2k => rutas
            .iter()
            .map(|r| crate::compartir::hash_ed2k(r).unwrap())
            .collect(),
        De::Torrent => {
            let motor = m.rqbit().await.unwrap();
            let mut ids = Vec::new();
            for r in &rutas {
                let suya = r.clone();
                // Lanza su propio motor asíncrono: dentro de otro no puede.
                let suyo = tokio::task::spawn_blocking(move || {
                    crate::compartir::construir_torrent(
                        &suya,
                        &crate::compartir::OpcionesCompartir::default(),
                    )
                })
                .await
                .unwrap()
                .unwrap();
                motor
                    .agregar_bytes_eligiendo(suyo.bytes, Some(&bajadas), true, None, false, None)
                    .await
                    .unwrap();
                ids.push(suyo.infohash);
            }
            ids
        }
    };
    if de == De::Directa {
        let descargas: Vec<_> = ids
            .iter()
            .zip(&rutas)
            .map(|(id, r)| {
                serde_json::json!({
                    "id": id, "url": "https://ejemplo.org/x.mkv", "nombre": r.file_name().unwrap().to_str(),
                    "carpeta": bajadas, "ruta_final": r, "estado": "completada",
                })
            })
            .collect();
        let suyo = base.join("directas");
        std::fs::create_dir_all(&suyo).unwrap();
        let estado = serde_json::json!({ "version": 1, "descargas": descargas });
        std::fs::write(suyo.join("directas.json"), estado.to_string()).unwrap();
        m = m.con_directas(&suyo);
    }
    if de == De::Ed2k {
        m = con_ed2k_en(m, amule(&ids, mide)).await;
    }
    for (id, r) in ids.iter().zip(&rutas) {
        let suya = Descarga {
            infohash: id.clone(),
            nombre: r.file_name().unwrap().to_string_lossy().into_owned(),
            motor: match de {
                De::Torrent => EngineKind::Rqbit,
                De::Ed2k => EngineKind::Amule,
                De::Directa | De::Nadie => EngineKind::Directa,
            },
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: Some(mide),
            ruta: Some(r.to_string_lossy().into_owned()),
        };
        m.store().alta(&suya).unwrap();
        if de == De::Ed2k {
            // Como en la app: la comprobó al llegar.
            m.dar_por_suyo(id, r).unwrap();
        }
    }
    if de == De::Torrent {
        let motor = m.rqbit().await.unwrap();
        for _ in 0..2_000 {
            if motor.listar().iter().all(|t| !t.comprobando) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
    m.mirar_en(&bajadas, Hondo::Todo).unwrap();
    Tanda {
        base,
        m,
        ids,
        rutas,
    }
}

/// Un aMule con una a medias. Al quitársela borra lo que llevaba, como el de verdad.
fn amule_a_medias(id: String, parte: PathBuf) -> u16 {
    let escucha = std::net::TcpListener::bind((crate::rqbit::anfitrion(), 0)).unwrap();
    let puerto = escucha.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut flujo in escucha.incoming().flatten() {
            let Some(pedido) = leer_peticion(&mut flujo) else {
                continue;
            };
            let (estado, cuerpo) = if pedido.contains("GET /api/v1/downloads") {
                let suya = serde_json::json!({
                    "hash": id, "name": "Cómic.cbz", "status": "downloading", "size_bytes": 9_000,
                    "size_done": 3_000,
                });
                let filas: Vec<_> = parte.exists().then_some(suya).into_iter().collect();
                let cuerpo = serde_json::json!({ "downloads": filas }).to_string();
                ("200 OK", cuerpo)
            } else {
                if pedido.starts_with("DELETE") && pedido.contains(&id) {
                    let _ = std::fs::remove_file(&parte);
                }
                ("200 OK", r#"{"ok":true}"#.to_owned())
            };
            let cabecera = format!(
                "HTTP/1.1 {estado}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                cuerpo.len()
            );
            let _ = flujo.write_all((cabecera + &cuerpo).as_bytes());
        }
    });
    puerto
}

/// Lo de las 8:14:48 del 27 de diciembre: dos vídeos ya bajados y un cómic de eD2k a medias, a la Papelera. Los vídeos
/// siguen allí pase lo que pase después; de lo de eD2k no queda nada que llevar, y el motor lo dice.
#[tokio::test(flavor = "multi_thread")]
async fn lo_que_va_a_la_papelera_se_queda_alli() {
    for a_la_vez in [true, false] {
        let mut t = preparar(De::Directa, 2).await;
        let _basura: Vec<Basura> = t.rutas.iter().map(|r| Basura::de(r)).collect();
        let parte = t.base.join("001.part");
        std::fs::write(&parte, [7; 3_000]).unwrap();
        let comic = "c".repeat(32);
        t.m = con_ed2k_en(t.m.clone(), amule_a_medias(comic.clone(), parte.clone())).await;
        let suya = Descarga {
            infohash: comic.clone(),
            nombre: "Cómic.cbz".into(),
            motor: EngineKind::Amule,
            estado: EstadoDescarga::Descargando,
            progreso: 33.0,
            tamano: Some(9_000),
            ruta: None,
        };
        t.m.store().alta(&suya).unwrap();
        let cuales =
            [t.ids[0].clone(), comic.clone(), t.ids[1].clone()].map(|id| crate::manager::Quitar {
                id,
                a_la_papelera: Some("Tirar".to_owned()),
            });
        let tandas: Vec<Vec<_>> = if a_la_vez {
            vec![cuales.to_vec()]
        } else {
            cuales.iter().map(|c| vec![c.clone()]).collect()
        };
        let mut fueron = Vec::new();
        for tanda in tandas {
            t.m.quitar_varias(tanda, |id, fin| fueron.push((id, fin.unwrap().quedan)))
                .await;
        }
        assert_eq!(fueron.len(), 3);
        let de = |id: &str| &fueron.iter().find(|(suyo, _)| suyo == id).unwrap().1;
        assert!(de(&comic).is_empty() && !parte.exists(), "aMule lo borra");
        let alli: Vec<PathBuf> = t.ids.iter().flat_map(|id| de(id).clone()).collect();
        assert_eq!(alli.len(), 2);
        // Lo que hace la app después: mirar la Papelera, las carpetas y las listas, y volver a abrirse.
        let empieza = Instant::now();
        while empieza.elapsed() < Duration::from_secs(4) {
            assert_eq!(t.m.papelera().unwrap().len(), 2);
            t.m.mirar_en(&t.base.join("bajadas"), Hondo::Todo).unwrap();
            let _ = t.m.listar().await;
            t.m.promover_cola().await;
            t.m.reparar_diario().await.unwrap();
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        t.m.cerrar().await;
        let otra = EngineManager::nueva(Store::abrir(&t.base.join("undaload.db")).unwrap());
        otra.reparar_diario().await.unwrap();
        assert_eq!(otra.papelera().unwrap().len(), 2, "al volver a abrir");
        for (ruta, vino) in alli.iter().zip(&t.rutas) {
            assert_eq!(ruta.file_name(), vino.file_name());
            assert_eq!(ruta.metadata().unwrap().len(), 100_000, "entero");
        }
    }
}

async fn en_descargas(t: &Tanda) -> usize {
    let mut idas = 0;
    let cuales = t.ids.iter().map(|id| crate::manager::Quitar {
        id: id.clone(),
        a_la_papelera: Some("Tirar".to_owned()),
    });
    t.m.quitar_varias(cuales.collect(), |_, fin| idas += fin.unwrap().quedan.len())
        .await;
    idas
}

#[tokio::test(flavor = "multi_thread")]
async fn una_tanda_se_va_entera() {
    for n in cuantas() {
        for de in [De::Nadie, De::Directa, De::Torrent, De::Ed2k] {
            for biblioteca in [true, false] {
                if de == De::Nadie && !biblioteca {
                    continue;
                }
                let t = preparar(de, n).await;
                let _basura: Vec<Basura> = t.rutas.iter().map(|r| Basura::de(r)).collect();
                let empieza = Instant::now();
                let idas = if biblioteca {
                    t.m.tirar("Tirar", t.rutas.clone())
                        .await
                        .unwrap()
                        .quedan
                        .len()
                } else {
                    en_descargas(&t).await
                };
                println!(
                    "TANDA: {n} de {de:?} desde {}: {:.1} ms",
                    if biblioteca {
                        "Biblioteca"
                    } else {
                        "Descargas"
                    },
                    empieza.elapsed().as_secs_f64() * 1_000.0
                );
                assert_eq!(idas, n);
                assert!(t.rutas.iter().all(|r| !r.exists()));
                assert!(
                    t.m.store()
                        .listar()
                        .unwrap()
                        .iter()
                        .all(|d| de == De::Nadie || !t.ids.contains(&d.infohash))
                );
            }
        }
    }
}

/// Leer entera una película de eD2k para saber que es la suya tardaba más que todo lo demás junto, y la app ya lo
/// sabe desde que terminó. Si el archivo ha cambiado, sí se lee: podría ser de la persona.
#[tokio::test(flavor = "multi_thread")]
async fn la_de_ed2k_que_ya_se_comprobo_no_se_vuelve_a_leer() {
    let t = preparar(De::Ed2k, 2).await;
    let _basura: Vec<Basura> = t.rutas.iter().map(|r| Basura::de(r)).collect();
    // Con lo mismo que mide y la misma fecha, solo leyéndolo se sabría que es otro.
    let fecha = std::fs::metadata(&t.rutas[0]).unwrap().modified().unwrap();
    let otro = std::fs::OpenOptions::new()
        .write(true)
        .open(&t.rutas[0])
        .unwrap();
    std::os::unix::fs::FileExt::write_all_at(&otro, b"otra cosa", 0).unwrap();
    otro.set_modified(fecha).unwrap();
    assert_eq!(t.m.quitar_con_archivos(&t.ids[0]).await.unwrap().len(), 1);
    // Y con otra fecha, se lee y no se toca.
    std::fs::write(&t.rutas[1], vec![1; 100_000]).unwrap();
    let no = t.m.quitar_con_archivos(&t.ids[1]).await.unwrap_err();
    assert!(no.to_string().contains("no lo he tocado"), "{no}");
    assert!(t.rutas[1].exists());
}

/// Uno que no se puede no deja a los demás en su sitio, ni se da por ido.
#[tokio::test(flavor = "multi_thread")]
async fn el_que_no_se_puede_se_queda_y_los_demas_se_van() {
    let t = preparar(De::Directa, 3).await;
    let _basura: Vec<Basura> = t.rutas.iter().map(|r| Basura::de(r)).collect();
    let bloquear = |marca: &str| {
        let orden = std::process::Command::new("/usr/bin/chflags")
            .arg(marca)
            .arg(&t.rutas[1])
            .status();
        assert!(orden.unwrap().success());
    };
    bloquear("uchg");
    let vistos = std::sync::Mutex::new(Vec::new());
    let al_irse = |r: &Path| vistos.lock().unwrap().push(r.to_owned());
    let hecho =
        t.m.tirar_los_que_se_pueda("Tirar", t.rutas.clone(), al_irse)
            .await
            .unwrap();
    assert_eq!((hecho.quedan.len(), hecho.no.len()), (2, 1));
    assert!(hecho.no[0].0 == t.rutas[1] && !hecho.no[0].1.is_empty());
    let mut vistos = vistos.into_inner().unwrap();
    vistos.sort();
    assert_eq!(vistos, [t.rutas[0].clone(), t.rutas[2].clone()]);
    let quedan = |t: &Tanda| {
        t.m.store()
            .listar()
            .unwrap()
            .into_iter()
            .map(|d| d.infohash)
            .collect::<Vec<_>>()
    };
    assert_eq!(quedan(&t), [t.ids[1].clone()]);
    // «Deshacer» devuelve los que se fueron, con su ficha.
    t.m.deshacer(hecho.apunte).await.unwrap();
    assert!(t.rutas.iter().all(|r| r.exists()));
    assert_eq!(quedan(&t).len(), 3);

    // En Descargas, igual: cada una contesta por lo suyo.
    let mut fines = Vec::new();
    let cuales = t.ids.iter().map(|id| crate::manager::Quitar {
        id: id.clone(),
        a_la_papelera: Some("Tirar".to_owned()),
    });
    t.m.quitar_varias(cuales.collect(), |id, fin| fines.push((id, fin.is_ok())))
        .await;
    fines.sort();
    let espera: Vec<_> = t
        .ids
        .iter()
        .enumerate()
        .map(|(i, id)| (id.clone(), i != 1))
        .collect();
    assert_eq!(fines, espera);
    // Si ninguno se puede, no queda nada que deshacer.
    let hecho =
        t.m.tirar_los_que_se_pueda("Tirar", vec![t.rutas[1].clone()], |_| {})
            .await
            .unwrap();
    assert_eq!((hecho.apunte, hecho.no.len()), (0, 1));
    let a_medias = t.m.store().cambios_apuntados(Estado::AMedias).unwrap();
    assert!(a_medias.is_empty());
    bloquear("nouchg");
}

/// Tirarlos todos es tirar el torrent, pero quien los ha elegido espera saber de cada uno.
#[tokio::test]
async fn de_un_torrent_entero_se_dice_de_cada_archivo_si_se_ha_ido() {
    for bloqueado in [Some(1), None] {
        let base = temporal().join(format!(
            "undaload-obra-cada-uno-{}-{bloqueado:?}",
            std::process::id()
        ));
        let (m, hash, carpeta) = con_obra(&base).await;
        let _basura = Basura::de(&base);
        let archivos = m.detalle(&hash).await.unwrap().archivos;
        let mut rutas: Vec<PathBuf> = archivos.iter().map(|a| carpeta.join(&a.ruta)).collect();
        rutas.sort();
        let bloquear = |marca: &str| {
            if let Some(i) = bloqueado {
                let mut orden = std::process::Command::new("/usr/bin/chflags");
                let fin = orden.arg(marca).arg(&rutas[i]).status();
                assert!(fin.unwrap().success());
            }
        };
        bloquear("uchg");
        let idos = std::sync::Mutex::new(Vec::new());
        let al_irse = |r: &Path| idos.lock().unwrap().push(r.to_owned());
        let hecho = m
            .tirar_los_que_se_pueda("Tirar", rutas.clone(), al_irse)
            .await
            .unwrap();
        let mut no: Vec<PathBuf> = hecho.no.iter().map(|(r, _)| r.clone()).collect();
        no.sort();
        let siguen: Vec<PathBuf> = rutas.iter().filter(|r| r.exists()).cloned().collect();
        assert_eq!(siguen.is_empty(), bloqueado.is_none());
        assert_eq!(no, siguen, "se dice que siguen otros");
        let mut idos = idos.into_inner().unwrap();
        idos.sort();
        let se_fueron: Vec<PathBuf> = rutas.iter().filter(|r| !r.exists()).cloned().collect();
        assert_eq!(idos, se_fueron, "no se cuentan los que se han ido");
        bloquear("nouchg");
        m.cerrar().await;
        let _ = std::fs::remove_dir_all(&base);
    }
}

/// Todos los archivos de un torrent son el torrent: sale de la lista, y no se rehace una vez por cada uno.
#[tokio::test]
async fn todos_los_de_un_torrent_se_tiran_como_uno() {
    let base = temporal().join(format!("undaload-obra-todos-{}", std::process::id()));
    let (m, hash, carpeta) = con_obra(&base).await;
    let _basura = Basura::de(&base);
    let archivos = m.detalle(&hash).await.unwrap().archivos;
    let rutas: Vec<PathBuf> = archivos.iter().map(|a| carpeta.join(&a.ruta)).collect();
    let hecho = m.tirar("Tirar", rutas.clone()).await.unwrap();
    assert_eq!(hecho.quedan.len(), 3);
    assert!(m.store().obtener(&hash).unwrap().is_none());
    m.deshacer(hecho.apunte).await.unwrap();
    assert!(rutas.iter().all(|r| r.exists()));
    assert!(m.store().obtener(&hash).unwrap().is_some());
    entera(&m, &hash).await;
    m.cerrar().await;
    let _ = std::fs::remove_dir_all(&base);
}

/// Decir «sigue en su sitio» de uno que alguien borró es mentira: se dice aparte, y se puede quitar de la Biblioteca.
#[tokio::test(flavor = "multi_thread")]
async fn el_que_ya_no_estaba_se_dice_aparte_y_se_puede_olvidar() {
    let t = preparar(De::Nadie, 3).await;
    let _basura: Vec<Basura> = t.rutas.iter().map(|r| Basura::de(r)).collect();
    let raiz = crate::store::Raiz {
        ruta: t.base.join("bajadas"),
        aviso: None,
    };
    t.m.store().poner_raiz(&raiz, 1).unwrap();
    t.m.mirar_en(&t.base.join("bajadas"), Hondo::Todo).unwrap();
    let hay = |t: &Tanda| t.m.store().elementos().unwrap().len();
    assert_eq!(hay(&t), 3);
    let todos = t.m.store().elementos().unwrap();
    let de = |r: &Path| todos.iter().find(|e| e.ruta == r).unwrap().id;
    // Es favorito: por eso no se va solo de la Biblioteca.
    t.m.store()
        .poner_favoritos(&[de(&t.rutas[1])], true, 1)
        .unwrap();
    std::fs::remove_file(&t.rutas[1]).unwrap();
    let hecho =
        t.m.tirar_los_que_se_pueda("Tirar", t.rutas[..2].to_vec(), |_| {})
            .await
            .unwrap();
    assert_eq!(hecho.quedan.len(), 1);
    assert_eq!(
        (hecho.no.len(), hecho.faltan.as_slice()),
        (0, &t.rutas[1..2])
    );
    // El que está en su carpeta no se olvida, aunque se pida.
    assert_eq!(t.m.olvidar_los_que_faltan(&t.rutas[1..]).unwrap(), 1);
    let quedan = t.m.store().elementos().unwrap();
    assert!(quedan.iter().all(|e| e.ruta != t.rutas[1]));
    assert!(quedan.iter().any(|e| e.ruta == t.rutas[2]));
}
