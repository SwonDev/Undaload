//! Quien da y quien recibe, hablando de verdad entre ellos por un flujo en memoria, y gente que no debería.

use undaload_encierro as _;

use std::future::Future;
use std::io;
use std::num::NonZeroU32;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::time::Duration;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _, DuplexStream};
use tokio_util::sync::CancellationToken;
use undaload_compartir::anfitrion::{Anfitrion, POR_INVITADO};
use undaload_compartir::catalogo::{Catalogo, Memoria, Opciones, mirar};
use undaload_compartir::invitacion::{Invitacion, Invitado, Quien, Secreto, Usos, ahora};
use undaload_compartir::lector::Lector;
use undaload_compartir::protocolo::{
    Codigo, Pagina, Peticion, SALUDO, TROZO, leer_peticion, leer_respuesta, pedir,
};
use undaload_compartir::raiz::Raiz;
use undaload_compartir::ritmo::Ritmo;
use undaload_compartir::visita::{
    A_MEDIAS, Ajeno, Avance, Camino, Encargo, Fallo, Fin, Flujo, Visita,
};

struct Casa(PathBuf);

impl Casa {
    fn nueva() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let ruta =
            std::env::temp_dir().join(format!("undaload-dos-lados-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ruta);
        std::fs::create_dir_all(ruta.join("da")).unwrap();
        Self(std::fs::canonicalize(ruta).unwrap())
    }

    fn ruta(&self, r: &str) -> PathBuf {
        self.0.join(r)
    }

    fn poner(&self, r: &str, datos: &[u8]) {
        let ruta = self.ruta(r);
        std::fs::create_dir_all(ruta.parent().unwrap()).unwrap();
        std::fs::write(ruta, datos).unwrap();
    }

    fn catalogo(&self, antes: Option<Catalogo>) -> Catalogo {
        let raiz = Raiz::nueva(&self.ruta("da")).unwrap();
        let mirada = mirar(&raiz, &mut Memoria::default(), &|| true).unwrap();
        let mut c = antes.unwrap_or_else(|| Catalogo::nuevo([3; 16]));
        c.poner(
            &mirada,
            &Opciones {
                sin_lugar: true,
                ..Opciones::default()
            },
            None,
        );
        c
    }

    fn anfitrion(&self) -> Anfitrion {
        let raiz = Raiz::nueva(&self.ruta("da")).unwrap();
        Anfitrion::nuevo(raiz, "Verano".into(), self.catalogo(None), Arc::default())
    }

    fn encargo(&self, archivos: Vec<Ajeno>) -> Encargo {
        Encargo {
            archivos,
            destino: self.ruta("recibe"),
            apuntes: self.ruta("apuntes"),
            carriles: 3,
            ritmo: Arc::default(),
            corte: CancellationToken::new(),
            avance: Arc::default(),
            al_llegar: Arc::new(|_| Ok(())),
        }
    }
}

impl Drop for Casa {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Revueltos y siempre los mismos.
fn datos(n: usize) -> Vec<u8> {
    let mut x = 0x9e37_79b9_u32;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        })
        .collect()
}

fn invitado(id: i64, caduca: Option<u64>) -> (Invitado, Invitacion) {
    let semilla = Secreto([id as u8 + 1; 32]);
    let i = Invitado {
        id,
        usos: Usos::Muchos,
        caduca,
        semilla: semilla.clone(),
        llevaba: 0,
    };
    (i, Invitacion::nueva([1; 32], semilla))
}

/// Un camino en memoria. `cortes`: cuántas conexiones se caen a los `aguanta` bytes.
struct Directo {
    anfitrion: Anfitrion,
    cortes: AtomicUsize,
    aguanta: usize,
}

type Abriendo<'a> = Pin<Box<dyn Future<Output = io::Result<Box<dyn Flujo>>> + Send + 'a>>;

impl Camino for Directo {
    fn abrir(&self, _: usize, _: u32) -> Abriendo<'_> {
        Box::pin(async move {
            let (mio, suyo) = tokio::io::duplex(64 << 10);
            let anfitrion = self.anfitrion.clone();
            tokio::spawn(async move { anfitrion.atender(suyo).await });
            let corta = self
                .cortes
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |c| c.checked_sub(1))
                .is_ok();
            if !corta {
                return Ok(Box::new(mio) as Box<dyn Flujo>);
            }
            let (cerca, mut lejos) = tokio::io::duplex(64 << 10);
            let aguanta = self.aguanta as u64;
            tokio::spawn(async move {
                let (mut lee, mut escribe) = tokio::io::split(mio);
                let (mut de, mut a) = tokio::io::split(&mut lejos);
                let mut limitado = (&mut lee).take(aguanta);
                tokio::select! {
                    _ = tokio::io::copy(&mut limitado, &mut a) => {}
                    _ = tokio::io::copy(&mut de, &mut escribe) => {}
                }
            });
            Ok(Box::new(cerca) as Box<dyn Flujo>)
        })
    }
}

fn visita(anfitrion: &Anfitrion, con: &Invitacion) -> Visita {
    con_cortes(anfitrion, con, 0, 0)
}

fn con_cortes(anfitrion: &Anfitrion, con: &Invitacion, cortes: usize, aguanta: usize) -> Visita {
    let camino = Directo {
        anfitrion: anfitrion.clone(),
        cortes: AtomicUsize::new(cortes),
        aguanta,
    };
    Visita::nueva(Arc::new(camino), con.ficha(), Quien::default())
}

fn igual(casa: &Casa, r: &str) {
    let (a, b) = (
        std::fs::read(casa.ruta("da").join(r)).unwrap(),
        std::fs::read(casa.ruta("recibe").join(r)).unwrap(),
    );
    assert!(a == b, "{r} no es igual");
}

fn nada_a_medias(carpeta: &Path) {
    let mut pendientes = vec![carpeta.to_path_buf()];
    while let Some(c) = pendientes.pop() {
        for e in std::fs::read_dir(c).unwrap().flatten() {
            if e.file_type().unwrap().is_dir() {
                pendientes.push(e.path());
            }
            assert!(
                !e.path().to_string_lossy().ends_with(A_MEDIAS),
                "{:?}",
                e.path()
            );
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn se_ve_se_baja_y_queda_apuntado_quien() {
    let casa = Casa::nueva();
    casa.poner("da/grande.bin", &datos(5 * TROZO as usize + 123));
    casa.poner("da/justo.bin", &datos(2 * TROZO as usize));
    casa.poner("da/vacio.txt", b"");
    for n in 0..300 {
        casa.poner(
            &format!("da/muchos/{n}.txt"),
            format!("soy el {n}").as_bytes(),
        );
    }
    casa.poner("da/.env", b"CLAVE=1");
    let anfitrion = casa.anfitrion();
    let (dentro, con) = invitado(7, None);
    anfitrion.invitar(dentro);
    let visita = visita(&anfitrion, &con);
    let hay = visita.mirar().await.unwrap();
    assert_eq!(
        (hay.hola.nombre.as_str(), hay.archivos.len(), hay.rechazados),
        ("Verano", 303, 0)
    );
    assert!(!hay.archivos.iter().any(|a| a.ruta.contains("env")));
    let encargo = casa.encargo(hay.archivos);
    let avance = Arc::clone(&encargo.avance);
    let fin = visita.bajar(encargo).await.unwrap();
    assert_eq!((fin.llegados.len(), fin.cambiados.len()), (303, 0));
    for r in ["grande.bin", "justo.bin", "vacio.txt", "muchos/299.txt"] {
        igual(&casa, r);
    }
    nada_a_medias(&casa.ruta("recibe"));
    assert_eq!(
        avance.bytes.load(Ordering::Relaxed),
        avance.total.load(Ordering::Relaxed)
    );
    let [(7, suyo)] = &anfitrion.novedades()[..] else {
        panic!("una invitación");
    };
    assert_eq!(suyo.enteros.len(), 303);
    assert!(suyo.bytes >= hay.hola.bytes);
    assert_eq!(anfitrion.novedades()[0].1.enteros.len(), 0, "solo lo nuevo");
}

#[tokio::test(flavor = "multi_thread")]
async fn los_cortes_no_se_notan() {
    let casa = Casa::nueva();
    casa.poner("da/peli.mkv", &datos(9 * TROZO as usize + 5));
    let anfitrion = casa.anfitrion();
    let (dentro, con) = invitado(1, None);
    anfitrion.invitar(dentro);
    let hay = visita(&anfitrion, &con).mirar().await.unwrap();
    let floja = con_cortes(&anfitrion, &con, 5, TROZO as usize * 3 / 2);
    let fin = floja.bajar(casa.encargo(hay.archivos)).await.unwrap();
    assert_eq!(fin.llegados.len(), 1);
    igual(&casa, "peli.mkv");
}

#[tokio::test(flavor = "multi_thread")]
async fn se_sigue_otro_dia_por_donde_iba() {
    se_sigue_en("recibe").await;
}

/// Entretanto se ha llevado la carpeta a otro sitio, con lo que está a medias dentro.
#[tokio::test(flavor = "multi_thread")]
async fn se_sigue_otro_dia_aunque_se_haya_movido_donde_se_guarda() {
    se_sigue_en("alli").await;
}

async fn se_sigue_en(alli: &str) {
    let casa = Casa::nueva();
    casa.poner("da/peli.mkv", &datos(12 * TROZO as usize));
    let anfitrion = casa.anfitrion();
    let (dentro, con) = invitado(1, None);
    anfitrion.invitar(dentro);
    let hay = visita(&anfitrion, &con).mirar().await.unwrap();
    let encargo = casa.encargo(hay.archivos.clone());
    encargo.ritmo.fijar(NonZeroU32::new(8 << 20));
    let (corte, avance) = (encargo.corte.clone(), Arc::clone(&encargo.avance));
    let otra = visita(&anfitrion, &con);
    let bajando = tokio::spawn(async move { otra.bajar(encargo).await });
    while avance.bytes.load(Ordering::Relaxed) < 4 * u64::from(TROZO) {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    corte.cancel();
    assert!(matches!(bajando.await.unwrap(), Err(Fallo::Parado)));
    let llevaba = avance.bytes.load(Ordering::Relaxed);
    assert!(llevaba < 12 * u64::from(TROZO));
    assert!(casa.ruta(&format!("recibe/peli.mkv.{A_MEDIAS}")).exists());

    std::fs::rename(casa.ruta("recibe"), casa.ruta("aparte")).unwrap();
    std::fs::rename(casa.ruta("aparte"), casa.ruta(alli)).unwrap();
    let _ = anfitrion.novedades();
    let encargo = Encargo {
        destino: casa.ruta(alli),
        ..casa.encargo(hay.archivos)
    };
    let fin = visita(&anfitrion, &con).bajar(encargo).await.unwrap();
    assert_eq!(fin.llegados, [casa.ruta(alli).join("peli.mkv")]);
    let llegada = std::fs::read(&fin.llegados[0]).unwrap();
    assert!(llegada == datos(12 * TROZO as usize));
    let vuelto_a_pedir = anfitrion.novedades()[0].1.bytes;
    assert!(
        vuelto_a_pedir <= 12 * u64::from(TROZO) - llevaba + 6 * u64::from(TROZO),
        "ha repetido demasiado: {vuelto_a_pedir}"
    );
}

/// Un camino para `quien`, que se cae `cortes` veces.
fn de(anfitrion: &Anfitrion, con: &Invitacion, quien: u8, cortes: usize) -> Visita {
    let camino = Directo {
        anfitrion: anfitrion.clone(),
        cortes: AtomicUsize::new(cortes),
        aguanta: TROZO as usize * 3 / 2,
    };
    Visita::nueva(Arc::new(camino), con.ficha(), Quien([quien; 16]))
}

#[tokio::test(flavor = "multi_thread")]
async fn la_de_un_solo_uso_es_del_primero_que_baja_y_se_acaba_al_llevarselo() {
    let casa = Casa::nueva();
    casa.poner("da/foto.jpg", &datos(6 * TROZO as usize + 9));
    let anfitrion = casa.anfitrion();
    let (mut suya, con) = invitado(1, None);
    suya.usos = Usos::Uno(None);
    anfitrion.invitar(suya.clone());
    let (ana, luis) = (de(&anfitrion, &con, 1, 3), de(&anfitrion, &con, 2, 0));
    // Mirar no la gasta: quien la abre por error no deja fuera a quien la espera.
    let hay = luis.mirar().await.unwrap();
    assert!(hay.hola.una_vez && ana.mirar().await.is_ok());
    assert_eq!(anfitrion.novedades()[0].1.cogida, None);
    // Decir que ya lo tiene sin haber bajado nada no la acaba.
    luis.hecho().await.unwrap();
    // Con cortes por medio sigue siendo de quien empezó.
    let fin = ana.bajar(casa.encargo(hay.archivos.clone())).await.unwrap();
    assert_eq!(fin.llegados.len(), 1);
    igual(&casa, "foto.jpg");
    let n = anfitrion.novedades().remove(0).1;
    assert_eq!((n.cogida, n.gastada), (Some(Quien([1; 16])), false));
    let otro = casa.encargo(hay.archivos.clone());
    let otro = Encargo {
        destino: casa.ruta("de-luis"),
        apuntes: casa.ruta("apuntes-de-luis"),
        ..otro
    };
    assert!(matches!(luis.bajar(otro).await, Err(Fallo::NoEntra)));
    assert!(matches!(luis.hecho().await, Err(Fallo::NoEntra)));
    assert!(!anfitrion.novedades()[0].1.gastada, "solo la acaba Ana");
    ana.hecho().await.unwrap();
    assert!(anfitrion.novedades()[0].1.gastada);
    assert!(matches!(ana.mirar().await, Err(Fallo::NoEntra)));
    // Al reabrir la app sigue siendo de quien era.
    let otra_vez = casa.anfitrion();
    suya.usos = Usos::Uno(Some(Quien([1; 16])));
    otra_vez.invitar(suya);
    assert!(matches!(
        de(&otra_vez, &con, 2, 0).mirar().await,
        Err(Fallo::NoEntra)
    ));
    assert!(de(&otra_vez, &con, 1, 0).mirar().await.is_ok());
}

#[tokio::test(flavor = "multi_thread")]
async fn pedir_mal_no_gasta_la_de_un_solo_uso() {
    let casa = Casa::nueva();
    casa.poner("da/foto.jpg", &datos(3 * TROZO as usize));
    let anfitrion = casa.anfitrion();
    let (mut suya, con) = invitado(1, None);
    suya.usos = Usos::Uno(None);
    anfitrion.invitar(suya);
    let buena = casa
        .catalogo(None)
        .piezas()
        .values()
        .next()
        .unwrap()
        .clone();
    let trozo = |id, sello, desde, largo| Peticion::Trozo {
        id,
        sello,
        desde,
        largo,
    };
    // Un curioso con el enlace copiado: pide lo que no hay y dice que ya lo tiene.
    let mut curioso = dentro(&anfitrion, 1).await;
    for (que, espero) in [
        (trozo(999, 0, 0, 1), Codigo::Cambiado),
        (trozo(buena.id, buena.sello + 1, 0, 1), Codigo::Cambiado),
        (trozo(buena.id, buena.sello, u64::MAX, 1), Codigo::Mal),
        (trozo(buena.id, buena.sello, 0, 0), Codigo::Mal),
        (Peticion::Hecho, Codigo::Bien),
    ] {
        pedir(&mut curioso, &que).await.unwrap();
        assert_eq!(
            leer_respuesta(&mut curioso, 64).await.unwrap().0,
            espero,
            "{que:?}"
        );
    }
    // En pausa no se da nada, así que tampoco se coge.
    anfitrion.pausar(true);
    pedir(&mut curioso, &trozo(buena.id, buena.sello, 0, 1))
        .await
        .unwrap();
    let dice = leer_respuesta(&mut curioso, 64).await.unwrap().0;
    assert_eq!(dice, Codigo::AhoraNo);
    anfitrion.pausar(false);
    let n = anfitrion.novedades().remove(0).1;
    assert_eq!((n.cogida, n.gastada), (None, false));
    // La persona a la que se le mandó entra y se la lleva.
    let ana = de(&anfitrion, &con, 1, 0);
    let hay = ana.mirar().await.unwrap();
    let fin = ana.bajar(casa.encargo(hay.archivos)).await.unwrap();
    assert_eq!(fin.llegados.len(), 1);
    ana.hecho().await.unwrap();
    assert!(anfitrion.novedades()[0].1.gastada);
}

#[tokio::test(flavor = "multi_thread")]
async fn decir_que_ya_esta_sin_llevarselo_todo_no_la_acaba() {
    let casa = Casa::nueva();
    casa.poner("da/foto.jpg", &datos(3 * TROZO as usize));
    let buena = casa
        .catalogo(None)
        .piezas()
        .values()
        .next()
        .unwrap()
        .clone();
    let trozo = |n: u32| Peticion::Trozo {
        id: buena.id,
        sello: buena.sello,
        desde: u64::from(n * TROZO),
        largo: TROZO,
    };
    // Sin número, decir que ya está.
    let probar = async |llevaba: u64, orden: &[Option<u32>]| {
        let anfitrion = casa.anfitrion();
        let (mut suya, _) = invitado(1, None);
        suya.usos = Usos::Uno((llevaba > 0).then(Quien::default));
        suya.llevaba = llevaba;
        anfitrion.invitar(suya);
        let mut f = dentro(&anfitrion, 1).await;
        for que in orden {
            let que = que.map_or(Peticion::Hecho, trozo);
            pedir(&mut f, &que).await.unwrap();
            let (codigo, _) = leer_respuesta(&mut f, TROZO as usize).await.unwrap();
            assert_eq!(codigo, Codigo::Bien);
        }
        // Lo último se apunta después de enviarlo.
        tokio::time::sleep(Duration::from_millis(100)).await;
        anfitrion.novedades()[0].1.gastada
    };
    assert!(!probar(0, &[Some(0), None]).await);
    let repetido = [Some(0), Some(0), Some(0), None];
    assert!(
        !probar(0, &repetido).await,
        "tres veces el mismo no es todo"
    );
    assert!(probar(0, &[Some(0), Some(1), Some(2), None]).await);
    // Va por otra conexión: puede llegar antes de que conste el último.
    assert!(probar(0, &[Some(0), Some(1), None, Some(2)]).await);
    // Quien comparte reabrió la app a mitad.
    let uno = u64::from(TROZO);
    assert!(!probar(uno, &[Some(1), None]).await);
    assert!(probar(2 * uno, &[Some(2), None]).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn dos_a_la_vez_con_la_misma_de_un_solo_uso_solo_se_la_lleva_uno() {
    let casa = Casa::nueva();
    casa.poner("da/foto.jpg", &datos(3 * TROZO as usize));
    let anfitrion = casa.anfitrion();
    let (mut suya, con) = invitado(1, None);
    suya.usos = Usos::Uno(None);
    anfitrion.invitar(suya);
    let hay = de(&anfitrion, &con, 9, 0).mirar().await.unwrap();
    let mut todos = tokio::task::JoinSet::new();
    for quien in 1..=6_u8 {
        let visita = de(&anfitrion, &con, quien, 0);
        let encargo = Encargo {
            destino: casa.ruta(&format!("de-{quien}")),
            apuntes: casa.ruta(&format!("apuntes-{quien}")),
            ..casa.encargo(hay.archivos.clone())
        };
        todos.spawn(async move { visita.bajar(encargo).await });
    }
    let fines = todos.join_all().await;
    let (bien, mal): (Vec<_>, Vec<_>) = fines.into_iter().partition(Result::is_ok);
    assert_eq!((bien.len(), mal.len()), (1, 5));
    assert!(mal.iter().all(|f| matches!(f, Err(Fallo::NoEntra))));
}

#[tokio::test(flavor = "multi_thread")]
async fn sin_invitacion_no_entra_nadie() {
    let casa = Casa::nueva();
    casa.poner("da/a.txt", b"a");
    let anfitrion = casa.anfitrion();
    let (dentro, _) = invitado(1, None);
    anfitrion.invitar(dentro);
    let (_, de_otra) = invitado(2, None);
    assert!(matches!(
        visita(&anfitrion, &de_otra).mirar().await,
        Err(Fallo::NoEntra)
    ));
    // Caducada.
    let (vieja, con) = invitado(3, Some(ahora() - 1));
    anfitrion.invitar(vieja);
    assert!(matches!(
        visita(&anfitrion, &con).mirar().await,
        Err(Fallo::NoEntra)
    ));
}

async fn entrar(anfitrion: &Anfitrion, con: &[u8]) -> DuplexStream {
    let (mut mio, suyo) = tokio::io::duplex(1 << 20);
    let a = anfitrion.clone();
    tokio::spawn(async move { a.atender(suyo).await });
    mio.write_all(con).await.unwrap();
    mio
}

/// Una conexión ya dentro, para pedir a mano lo que un Undaload normal no pide.
async fn dentro(anfitrion: &Anfitrion, id: u8) -> DuplexStream {
    let mut suyo = SALUDO.to_vec();
    suyo.extend(ficha(id));
    let mut f = entrar(anfitrion, &suyo).await;
    assert_eq!(f.read_u8().await.unwrap(), Codigo::Bien as u8);
    f
}

/// La ficha no se puede sacar de la biblioteca: se apunta lo que envía una visita de verdad.
fn ficha(id: u8) -> Vec<u8> {
    struct Espia(std::sync::Mutex<Option<DuplexStream>>);
    impl Camino for Espia {
        fn abrir(&self, _: usize, _: u32) -> Abriendo<'_> {
            let f = self.0.lock().unwrap().take();
            Box::pin(async move { Ok(Box::new(f.unwrap()) as Box<dyn Flujo>) })
        }
    }
    let (_, con) = invitado(i64::from(id), None);
    std::thread::spawn(move || {
        tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(async move {
                let (mio, mut suyo) = tokio::io::duplex(1024);
                let v = Visita::nueva(
                    Arc::new(Espia(std::sync::Mutex::new(Some(mio)))),
                    con.ficha(),
                    Quien::default(),
                );
                let espera = tokio::spawn(async move { v.mirar().await });
                let mut todo = vec![0; 56];
                suyo.read_exact(&mut todo).await.unwrap();
                espera.abort();
                todo.split_off(8)
            })
    })
    .join()
    .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn pedir_cosas_raras_no_da_nada() {
    let casa = Casa::nueva();
    casa.poner("secreto.txt", b"NO SALE");
    casa.poner("da/a.txt", b"hola");
    casa.poner("da/b.txt", b"adios");
    casa.poner("da/.env", b"CLAVE");
    let anfitrion = casa.anfitrion();
    anfitrion.invitar(invitado(1, None).0);
    let mut f = dentro(&anfitrion, 1).await;
    let trozo = |id, sello, desde, largo| Peticion::Trozo {
        id,
        sello,
        desde,
        largo,
    };
    let buena = casa
        .catalogo(None)
        .piezas()
        .values()
        .next()
        .unwrap()
        .clone();
    for (que, espero) in [
        (trozo(buena.id, buena.sello, 0, 4), Codigo::Bien),
        (trozo(buena.id, buena.sello, 0, 5), Codigo::Mal),
        (trozo(buena.id, buena.sello, 4, 1), Codigo::Mal),
        (trozo(buena.id, buena.sello, u64::MAX, 1), Codigo::Mal),
        (trozo(buena.id, buena.sello, 0, u32::MAX), Codigo::Mal),
        (trozo(buena.id, buena.sello, 0, 0), Codigo::Mal),
        (trozo(buena.id, buena.sello + 1, 0, 4), Codigo::Cambiado),
        (trozo(999, 0, 0, 1), Codigo::Cambiado),
        (
            Peticion::Catalogo {
                desde: 0,
                version: 77,
            },
            Codigo::Cambiado,
        ),
    ] {
        pedir(&mut f, &que).await.unwrap();
        assert_eq!(
            leer_respuesta(&mut f, 1 << 20).await.unwrap().0,
            espero,
            "{que:?}"
        );
    }
    // El archivo cambia por un enlace a otro de fuera: no sale.
    std::fs::remove_file(casa.ruta("da/a.txt")).unwrap();
    symlink(casa.ruta("secreto.txt"), casa.ruta("da/a.txt")).unwrap();
    pedir(&mut f, &trozo(buena.id, buena.sello, 0, 4))
        .await
        .unwrap();
    assert_eq!(
        leer_respuesta(&mut f, 64).await.unwrap(),
        (Codigo::Cambiado, vec![])
    );
    // Una ruta en vez de un número ni se entiende, y se cierra.
    let ruta = br#"{"q":"trozo","ruta":"../secreto.txt","id":1,"sello":0,"desde":0,"largo":1}"#;
    f.write_u16(ruta.len() as u16).await.unwrap();
    f.write_all(ruta).await.unwrap();
    assert_eq!(leer_respuesta(&mut f, 64).await.unwrap().0, Codigo::Mal);
    assert!(f.read_u8().await.is_err(), "cerrada");
}

#[tokio::test(flavor = "multi_thread")]
async fn retirar_corta_en_el_acto_y_a_los_demas_no() {
    let casa = Casa::nueva();
    casa.poner("da/peli.mkv", &datos(8 * TROZO as usize));
    let ritmo = Arc::new(Ritmo::default());
    ritmo.fijar(NonZeroU32::new(2 << 20));
    let raiz = Raiz::nueva(&casa.ruta("da")).unwrap();
    let anfitrion = Anfitrion::nuevo(raiz, "x".into(), casa.catalogo(None), ritmo);
    let (una, con) = invitado(1, None);
    let (otra, con_otra) = invitado(2, None);
    anfitrion.invitar(una);
    anfitrion.invitar(otra);
    let hay = visita(&anfitrion, &con).mirar().await.unwrap();
    let encargo = casa.encargo(hay.archivos);
    let avance = Arc::clone(&encargo.avance);
    let v = visita(&anfitrion, &con);
    let bajando = tokio::spawn(async move { v.bajar(encargo).await });
    while avance.bytes.load(Ordering::Relaxed) == 0 {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(anfitrion.retirar(1));
    let antes = std::time::Instant::now();
    assert!(matches!(bajando.await.unwrap(), Err(Fallo::NoEntra)));
    assert!(
        antes.elapsed() < Duration::from_secs(8),
        "{:?}",
        antes.elapsed()
    );
    assert!(avance.bytes.load(Ordering::Relaxed) < 8 * u64::from(TROZO));
    assert!(visita(&anfitrion, &con_otra).mirar().await.is_ok());
    assert!(!anfitrion.retirar(1), "ya no estaba");
}

#[tokio::test(flavor = "multi_thread")]
async fn caduca_aunque_este_bajando() {
    let casa = Casa::nueva();
    casa.poner("da/peli.mkv", &datos(4 * TROZO as usize));
    let anfitrion = casa.anfitrion();
    anfitrion.invitar(invitado(1, Some(ahora() + 2)).0);
    let mut f = dentro(&anfitrion, 1).await;
    pedir(&mut f, &Peticion::Hola).await.unwrap();
    assert_eq!(leer_respuesta(&mut f, 4096).await.unwrap().0, Codigo::Bien);
    let cerrada = tokio::time::timeout(Duration::from_secs(5), f.read_u8()).await;
    assert!(cerrada.unwrap().is_err(), "a su hora se cierra sola");
}

/// Mil conexiones sin invitación y mil peticiones con ella: quien sí tiene invitación sigue entrando.
#[tokio::test(flavor = "multi_thread")]
async fn mil_a_la_vez() {
    let casa = Casa::nueva();
    casa.poner("da/a.bin", &datos(TROZO as usize));
    let anfitrion = casa.anfitrion();
    anfitrion.invitar(invitado(1, None).0);
    let (buena, con) = invitado(2, None);
    anfitrion.invitar(buena);
    let mut mala = SALUDO.to_vec();
    mala.extend([9; 48]);
    let mut intentos = tokio::task::JoinSet::new();
    for n in 0..1_000 {
        let (a, mala) = (anfitrion.clone(), mala.clone());
        intentos.spawn(async move {
            // Unos callan, otros dicen cualquier cosa y otros prueban una ficha.
            let mut f = match n % 3 {
                0 => entrar(&a, b"").await,
                1 => {
                    entrar(
                        &a,
                        b"GET / HTTP/1.1\r\n\r\n                                ",
                    )
                    .await
                }
                _ => entrar(&a, &mala).await,
            };
            let dicho = tokio::time::timeout(Duration::from_secs(4), f.read_u8()).await;
            !matches!(dicho, Ok(Ok(0)))
        });
    }
    // Uno con invitación se pone pesado: pasa de su cupo, pero no quita sitio a los demás.
    let mut pesados = Vec::new();
    let suya = [SALUDO.to_vec(), ficha(1)].concat();
    let mut dentro = 0;
    tokio::time::sleep(Duration::from_secs(5)).await;
    for _ in 0..POR_INVITADO + 10 {
        let mut f = entrar(&anfitrion, &suya).await;
        dentro += usize::from(f.read_u8().await.is_ok_and(|b| b == 0));
        pesados.push(f);
    }
    assert_eq!(dentro, POR_INVITADO);
    let hola =
        tokio::time::timeout(Duration::from_secs(10), visita(&anfitrion, &con).mirar()).await;
    assert_eq!(hola.expect("a tiempo").unwrap().archivos.len(), 1);
    let mut una = pesados.remove(0);
    let (mut lee, mut escribe) = tokio::io::split(&mut una);
    let pide = async {
        for _ in 0..1_000 {
            pedir(
                &mut escribe,
                &Peticion::Catalogo {
                    desde: 0,
                    version: 0,
                },
            )
            .await
            .unwrap();
        }
    };
    let recibe = async {
        for _ in 0..1_000 {
            assert_eq!(
                leer_respuesta(&mut lee, 4096).await.unwrap().0,
                Codigo::Bien
            );
        }
    };
    tokio::join!(pide, recibe);
    while let Some(fuera) = intentos.join_next().await {
        assert!(fuera.unwrap(), "ha entrado sin invitación");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn lo_que_cambia_a_mitad_se_dice_y_no_se_mezcla() {
    let casa = Casa::nueva();
    casa.poner("da/a.bin", &datos(3 * TROZO as usize));
    casa.poner("da/b.txt", b"igual");
    let anfitrion = casa.anfitrion();
    let (dentro, con) = invitado(1, None);
    anfitrion.invitar(dentro);
    let v = visita(&anfitrion, &con);
    let hay = v.mirar().await.unwrap();
    casa.poner("da/a.bin", b"otra cosa");
    let fin = v.bajar(casa.encargo(hay.archivos.clone())).await.unwrap();
    assert_eq!(fin.cambiados, ["a.bin"]);
    assert_eq!(fin.llegados.len(), 1);
    nada_a_medias(&casa.ruta("recibe"));
    // Se vuelve a mirar y ya se baja el de ahora; lo que estaba no se pide otra vez.
    anfitrion.poner_catalogo(casa.catalogo(Some(casa.catalogo(None))));
    let hay = v.mirar().await.unwrap();
    let _ = anfitrion.novedades();
    let fin = v.bajar(casa.encargo(hay.archivos)).await.unwrap();
    assert_eq!((fin.llegados.len(), fin.cambiados.len()), (2, 0));
    igual(&casa, "a.bin");
    assert_eq!(anfitrion.novedades()[0].1.enteros, ["a.bin"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn no_se_pisa_lo_que_ya_habia() {
    let casa = Casa::nueva();
    casa.poner("da/nota.txt", b"la suya");
    casa.poner("recibe/nota.txt", b"la mia");
    let anfitrion = casa.anfitrion();
    let (dentro, con) = invitado(1, None);
    anfitrion.invitar(dentro);
    let v = visita(&anfitrion, &con);
    let hay = v.mirar().await.unwrap();
    let fin = v.bajar(casa.encargo(hay.archivos)).await.unwrap();
    assert_eq!(fin.llegados, [casa.ruta("recibe/nota (2).txt")]);
    assert_eq!(
        std::fs::read(casa.ruta("recibe/nota.txt")).unwrap(),
        b"la mia"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn en_pausa_se_dice_y_al_volver_sigue() {
    let casa = Casa::nueva();
    casa.poner("da/a.txt", b"a");
    let anfitrion = casa.anfitrion();
    let (dentro, con) = invitado(1, None);
    anfitrion.invitar(dentro);
    anfitrion.pausar(true);
    assert!(matches!(
        visita(&anfitrion, &con).mirar().await,
        Err(Fallo::AhoraNo)
    ));
    anfitrion.pausar(false);
    assert_eq!(
        visita(&anfitrion, &con)
            .mirar()
            .await
            .unwrap()
            .archivos
            .len(),
        1
    );
}

/// Alguien que se hace pasar por quien comparte y contesta lo que quiere.
#[derive(Clone)]
struct Impostor {
    paginas: Vec<Vec<u8>>,
    hola: Vec<u8>,
    trozo: Vec<u8>,
    codigo_trozo: u8,
}

impl Camino for Impostor {
    fn abrir(&self, _: usize, _: u32) -> Abriendo<'_> {
        let yo = self.clone();
        Box::pin(async move {
            let (mio, mut suyo) = tokio::io::duplex(8 << 20);
            tokio::spawn(async move {
                let mut saludo = [0; 56];
                suyo.read_exact(&mut saludo).await?;
                suyo.write_u8(0).await?;
                let (mut n, nada) = (0, Vec::new());
                while let Ok(Some(p)) = leer_peticion(&mut suyo).await {
                    let (codigo, datos) = match p {
                        Peticion::Hola => (0, &yo.hola),
                        Peticion::Catalogo { .. } => {
                            let pagina = &yo.paginas[n.min(yo.paginas.len() - 1)];
                            n += 1;
                            (0, pagina)
                        }
                        Peticion::Hecho => (0, &nada),
                        Peticion::Trozo { .. } => (yo.codigo_trozo, &yo.trozo),
                    };
                    suyo.write_u8(codigo).await?;
                    suyo.write_u32(datos.len() as u32).await?;
                    suyo.write_all(datos).await?;
                }
                io::Result::Ok(())
            });
            Ok(Box::new(mio) as Box<dyn Flujo>)
        })
    }
}

fn comprimir(texto: &[u8]) -> Vec<u8> {
    use std::io::Write as _;
    let mut d = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
    d.write_all(texto).unwrap();
    d.finish().unwrap()
}

fn pagina(piezas: &[(u32, &str, u64)], sigue: Option<u32>) -> Vec<u8> {
    let piezas = piezas
        .iter()
        .map(|(id, r, t)| (*id, (*r).to_owned(), *t, 0))
        .collect();
    comprimir(
        &serde_json::to_vec(&Pagina {
            version: 1,
            piezas,
            sigue,
        })
        .unwrap(),
    )
}

fn impostor(paginas: Vec<Vec<u8>>, trozo: &[u8]) -> Visita {
    let hola = br#"{"nombre":"../../.zshrc\u202e","cuantos":1,"bytes":1,"caduca":null}"#.to_vec();
    let i = Impostor {
        paginas,
        hola,
        trozo: trozo.to_vec(),
        codigo_trozo: 0,
    };
    Visita::nueva(Arc::new(i), invitado(1, None).1.ficha(), Quien::default())
}

#[tokio::test(flavor = "multi_thread")]
async fn un_catalogo_malicioso_no_escribe_fuera() {
    let casa = Casa::nueva();
    let malas = [
        "../fuera.txt",
        "/etc/passwd",
        "a/../../fuera.txt",
        "a//b",
        "a/./b",
        "nulo\0.txt",
        "",
        "/",
        "..",
        "....",
    ];
    let largo = "x".repeat(300);
    let hondo = "d/".repeat(60) + "x";
    let mut piezas: Vec<(u32, &str, u64)> = malas
        .iter()
        .chain([&largo.as_str(), &hondo.as_str()])
        .enumerate()
        .map(|(i, r)| (i as u32 + 1, *r, 4))
        .collect();
    piezas.extend([
        (100, ".zshrc", 4),
        (101, "Foto\u{202e}gpj.app", 4),
        (102, "doc.txt", 4),
        (103, "DOC.TXT", 4),
        (104, "carpeta", 4),
        (105, "carpeta/dentro.txt", 4),
        (108, "cafe\u{301}.txt", 4),
        (109, "caf\u{e9}.txt", 4),
        (106, "linea\nnueva.txt", 4),
        (107, "C:\\Windows\\x.txt", 4),
    ]);
    let v = impostor(vec![pagina(&piezas, None)], b"dato");
    let hay = v.mirar().await.unwrap();
    assert_eq!(hay.hola.nombre, "_._.._.zshrc_");
    let rutas: Vec<_> = hay.archivos.iter().map(|a| a.ruta.as_str()).collect();
    assert_eq!(
        rutas,
        [
            "_zshrc",
            "Foto_gpj.app",
            "doc.txt",
            "DOC (2).TXT",
            "carpeta",
            "cafe\u{301}.txt",
            "caf\u{e9} (2).txt",
            "linea_nueva.txt",
            "C__Windows_x.txt"
        ]
    );
    assert_eq!(hay.rechazados, malas.len() + 3);
    let fin = v.bajar(casa.encargo(hay.archivos)).await.unwrap();
    assert_eq!(fin.llegados.len(), 9);
    assert!(
        fin.llegados
            .iter()
            .all(|r| r.starts_with(casa.ruta("recibe")))
    );
    let fuera: Vec<_> = std::fs::read_dir(&casa.0)
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(fuera.len(), 3, "{fuera:?}");
    // Aunque alguien se salte la aduana, el que escribe vuelve a mirarlo.
    let colado = Ajeno {
        id: 1,
        ruta: "../x".into(),
        tamano: 4,
        sello: 0,
    };
    let intento = v.bajar(casa.encargo(vec![colado])).await;
    assert!(matches!(intento, Err(Fallo::Disco(_))), "{intento:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn cambiarlo_y_reponer_su_fecha_no_cuela() {
    let casa = Casa::nueva();
    casa.poner("da/a.txt", b"hola");
    let anfitrion = casa.anfitrion();
    let (uno, con) = invitado(1, None);
    anfitrion.invitar(uno);
    let hay = visita(&anfitrion, &con).mirar().await.unwrap();
    let ruta = casa.ruta("da/a.txt");
    let fecha = std::fs::metadata(&ruta).unwrap().modified().unwrap();
    let abierto = std::fs::File::options().write(true).open(&ruta).unwrap();
    std::os::unix::fs::FileExt::write_all_at(&abierto, b"ay!!", 0).unwrap();
    abierto.set_modified(fecha).unwrap();
    let fin = visita(&anfitrion, &con)
        .bajar(casa.encargo(hay.archivos.clone()))
        .await
        .unwrap();
    assert!(
        fin.llegados.is_empty() && fin.cambiados == ["a.txt"],
        "{fin:?}"
    );
    // Al volver a mirar es otro archivo, con otro sello.
    let otra_vez = casa.catalogo(None);
    let pieza = otra_vez.piezas().values().next().unwrap();
    assert_ne!(pieza.sello, hay.archivos[0].sello);
}

#[tokio::test(flavor = "multi_thread")]
async fn sin_poder_marcarlo_no_llega() {
    let casa = Casa::nueva();
    casa.poner("da/a.txt", b"hola");
    let anfitrion = casa.anfitrion();
    let (uno, con) = invitado(1, None);
    anfitrion.invitar(uno);
    let hay = visita(&anfitrion, &con).mirar().await.unwrap();
    let mut encargo = casa.encargo(hay.archivos.clone());
    let final_de = casa.ruta("recibe/a.txt");
    let suyo = final_de.clone();
    encargo.al_llegar = Arc::new(move |ruta| {
        assert!(ruta.exists() && !suyo.exists(), "aún sin su nombre");
        Err(io::Error::other("sin marca"))
    });
    let fin = visita(&anfitrion, &con).bajar(encargo).await;
    assert!(matches!(fin, Err(Fallo::Disco(_))), "{fin:?}");
    assert!(!final_de.exists());
    // En cuanto se pueda, sigue y no lo pide otra vez.
    let fin = visita(&anfitrion, &con)
        .bajar(casa.encargo(hay.archivos))
        .await
        .unwrap();
    assert_eq!(fin.llegados.len(), 1);
    assert_eq!(std::fs::read(final_de).unwrap(), b"hola");
}

#[tokio::test(flavor = "multi_thread")]
async fn un_enlace_puesto_en_el_destino_no_lleva_fuera() {
    let casa = Casa::nueva();
    std::fs::create_dir_all(casa.ruta("recibe")).unwrap();
    std::fs::create_dir_all(casa.ruta("otra")).unwrap();
    symlink(casa.ruta("otra"), casa.ruta("recibe/sub")).unwrap();
    for ruta in ["sub/x.txt", "sub/2026/verano/x.txt"] {
        let v = impostor(vec![pagina(&[(1, ruta, 4)], None)], b"dato");
        let hay = v.mirar().await.unwrap();
        assert!(matches!(
            v.bajar(casa.encargo(hay.archivos)).await,
            Err(Fallo::Disco(_))
        ));
    }
    assert_eq!(std::fs::read_dir(casa.ruta("otra")).unwrap().count(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn las_mentiras_se_paran_a_tiempo() {
    let casa = Casa::nueva();
    let raro = |r: Result<_, Fallo>| assert!(matches!(r, Err(Fallo::Raro(_))), "{r:?}");
    // Da vueltas sobre la misma página, repite números, dice que ocupa el mundo o no manda JSON.
    raro(
        impostor(
            vec![
                pagina(&[(5, "a", 1)], Some(5)),
                pagina(&[(6, "b", 1)], Some(5)),
            ],
            b"",
        )
        .mirar()
        .await
        .map(|_| ()),
    );
    raro(
        impostor(vec![pagina(&[], Some(9))], b"")
            .mirar()
            .await
            .map(|_| ()),
    );
    raro(
        impostor(vec![pagina(&[(1, "a", 1), (1, "b", 1)], None)], b"")
            .mirar()
            .await
            .map(|_| ()),
    );
    raro(
        impostor(vec![pagina(&[(1, "a", u64::MAX)], None)], b"")
            .mirar()
            .await
            .map(|_| ()),
    );
    raro(
        impostor(vec![comprimir(b"no es json")], b"")
            .mirar()
            .await
            .map(|_| ()),
    );
    raro(
        impostor(vec![comprimir(&vec![b' '; 40 << 20])], b"")
            .mirar()
            .await
            .map(|_| ()),
    );
    // Más de lo pedido, o menos.
    for trozo in [&b"demasiado"[..], b"x"] {
        let v = impostor(vec![pagina(&[(1, "a", 4)], None)], trozo);
        let hay = v.mirar().await.unwrap();
        raro(v.bajar(casa.encargo(hay.archivos)).await.map(|_: Fin| ()));
    }
    // No cabe en el disco: se dice antes de empezar.
    let v = impostor(vec![pagina(&[(1, "a", 1 << 43)], None)], b"");
    let hay = v.mirar().await.unwrap();
    match v.bajar(casa.encargo(hay.archivos)).await {
        Err(Fallo::Disco(e)) => assert_eq!(e.kind(), io::ErrorKind::StorageFull),
        otro => panic!("{otro:?}"),
    }
}

#[test]
fn el_avance_se_puede_leer_desde_otro_hilo() {
    fn vale<T: Send + Sync>() {}
    vale::<Avance>();
    vale::<Visita>();
    vale::<Anfitrion>();
}

/// Cuenta las conexiones que se abren.
struct Contado(Anfitrion, Arc<AtomicUsize>);

impl Camino for Contado {
    fn abrir(&self, _: usize, _: u32) -> Abriendo<'_> {
        self.1.fetch_add(1, Ordering::Relaxed);
        let (mio, suyo) = tokio::io::duplex(64 << 10);
        let anfitrion = self.0.clone();
        tokio::spawn(async move { anfitrion.atender(suyo).await });
        Box::pin(async move { Ok(Box::new(mio) as Box<dyn Flujo>) })
    }
}

/// Alguien baja despacio, `en_medio` pasa a mitad y lo que falta sale sin límite. Dice cómo acaba y cuántas conexiones ha
/// abierto.
async fn a_mitad(casa: &Casa, lector: &Arc<Lector>, en_medio: impl AsyncFnOnce()) -> (Fin, usize) {
    let ritmo = Arc::new(Ritmo::default());
    ritmo.fijar(NonZeroU32::new(8 * TROZO));
    let catalogo = casa.catalogo(None);
    let anfitrion = Anfitrion::con(
        Arc::clone(lector),
        "Verano".into(),
        catalogo,
        Arc::clone(&ritmo),
    );
    let (quien, con) = invitado(1, None);
    anfitrion.invitar(quien);
    let hay = visita(&anfitrion, &con).mirar().await.unwrap();
    let abiertas = Arc::new(AtomicUsize::new(0));
    let camino = Contado(anfitrion, Arc::clone(&abiertas));
    let v = Visita::nueva(Arc::new(camino), con.ficha(), Quien::default());
    let avance = Arc::new(Avance::default());
    let encargo = Encargo {
        carriles: 1,
        avance: Arc::clone(&avance),
        ..casa.encargo(hay.archivos)
    };
    let bajando = tokio::spawn(async move { v.bajar(encargo).await });
    while avance.bytes.load(Ordering::Relaxed) == 0 {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    en_medio().await;
    ritmo.fijar(None);
    let fin = tokio::time::timeout(Duration::from_secs(60), bajando).await;
    let fin = fin.expect("a tiempo").unwrap().unwrap();
    (fin, abiertas.load(Ordering::Relaxed))
}

fn lector(casa: &Casa) -> Arc<Lector> {
    Arc::new(Lector::nuevo(Raiz::nueva(&casa.ruta("da")).unwrap()))
}

/// La carpeta cambia de sitio con alguien bajando: tarda un poco en saberse dónde está, y quien baja ni se entera.
#[tokio::test(flavor = "multi_thread")]
async fn si_la_carpeta_cambia_de_sitio_quien_baja_no_se_corta() {
    let casa = Casa::nueva();
    casa.poner("da/a.bin", &datos(6 * TROZO as usize));
    casa.poner("da/dentro/b.bin", &datos(5 * TROZO as usize));
    let lee = lector(&casa);
    let (fin, abiertas) = a_mitad(&casa, &lee, async || {
        std::fs::rename(casa.ruta("da"), casa.ruta("alli")).unwrap();
        tokio::time::sleep(Duration::from_millis(700)).await;
        lee.mudar(Raiz::nueva(&casa.ruta("alli")).unwrap());
    })
    .await;
    assert_eq!((fin.cambiados.len(), fin.llegados.len()), (0, 2), "{fin:?}");
    assert_eq!(abiertas, 1, "por la misma conexión");
    std::fs::rename(casa.ruta("alli"), casa.ruta("da")).unwrap();
    igual(&casa, "a.bin");
    igual(&casa, "dentro/b.bin");
}

/// Copia un archivo con su fecha, como lo hace la app entre discos.
fn copiar(de: &Path, a: &Path) {
    std::fs::create_dir_all(a.parent().unwrap()).unwrap();
    std::fs::write(a, std::fs::read(de).unwrap()).unwrap();
    let fecha = std::fs::metadata(de).unwrap().modified().unwrap();
    let copia = std::fs::File::options().write(true).open(a).unwrap();
    copia.set_modified(fecha).unwrap();
}

/// A otro disco llega una copia, que para el disco es otro archivo.
#[tokio::test(flavor = "multi_thread")]
async fn si_llega_copiada_sigue_siendo_la_misma_y_lo_cambiado_no() {
    let casa = Casa::nueva();
    casa.poner("da/a.bin", &datos(9 * TROZO as usize));
    casa.poner("da/b.txt", b"hola");
    let mut catalogo = casa.catalogo(None);
    let antes = catalogo.clone();
    let lee = lector(&casa);
    let (fin, abiertas) = a_mitad(&casa, &lee, async || {
        for r in ["a.bin", "b.txt"] {
            copiar(&casa.ruta("da").join(r), &casa.ruta("alli").join(r));
        }
        std::fs::remove_dir_all(casa.ruta("da")).unwrap();
        lee.mudar(Raiz::nueva(&casa.ruta("alli")).unwrap());
    })
    .await;
    assert_eq!((fin.cambiados.len(), abiertas), (0, 1), "{fin:?}");

    // Al volver a mirarla cada cosa conserva su número y su sello, también en las miradas siguientes.
    std::fs::rename(casa.ruta("alli"), casa.ruta("da")).unwrap();
    igual(&casa, "a.bin");
    let numeros = |c: &Catalogo| {
        let piezas = c.piezas().values();
        let suyos: Vec<_> = piezas.map(|p| (p.id, p.sello, p.fuera.clone())).collect();
        (c.version(), suyos)
    };
    catalogo.mudar();
    for _ in 0..2 {
        catalogo = casa.catalogo(Some(catalogo));
        assert_eq!(numeros(&catalogo), numeros(&antes));
    }
    // Una copia de otra cosa que mide lo mismo no es la misma.
    let pieza = antes
        .piezas()
        .values()
        .find(|p| p.fuera == "b.txt")
        .unwrap();
    casa.poner("otra/b.txt", b"ay!!");
    let abierto = std::fs::File::options()
        .write(true)
        .open(casa.ruta("otra/b.txt"));
    let ayer = std::time::SystemTime::now() - Duration::from_secs(86_400);
    abierto.unwrap().set_modified(ayer).unwrap();
    lee.mudar(Raiz::nueva(&casa.ruta("otra")).unwrap());
    assert!(lee.leer(pieza, 0, 4).is_err());
}

/// Si no se sabe dónde está, no se da por cambiado lo que se estaba bajando: se dice que ahora no.
#[tokio::test(flavor = "multi_thread")]
async fn si_falta_la_carpeta_entera_se_dice_que_ahora_no() {
    let casa = Casa::nueva();
    casa.poner("da/a.txt", b"hola");
    casa.poner("da/b.txt", b"adios");
    let anfitrion = casa.anfitrion();
    anfitrion.invitar(invitado(1, None).0);
    let catalogo = casa.catalogo(None);
    let piezas: Vec<_> = catalogo.piezas().values().cloned().collect();
    let pide = async |cual: usize| {
        let mut f = dentro(&anfitrion, 1).await;
        let que = Peticion::Trozo {
            id: piezas[cual].id,
            sello: piezas[cual].sello,
            desde: 0,
            largo: 4,
        };
        pedir(&mut f, &que).await.unwrap();
        leer_respuesta(&mut f, 64).await.unwrap().0
    };
    std::fs::remove_file(casa.ruta("da/b.txt")).unwrap();
    assert_eq!(pide(1).await, Codigo::Cambiado, "ese sí que se ha borrado");
    std::fs::rename(casa.ruta("da"), casa.ruta("alli")).unwrap();
    assert_eq!(pide(0).await, Codigo::AhoraNo);
}
