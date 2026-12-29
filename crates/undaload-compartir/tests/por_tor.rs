//! Por la red Tor de verdad, con dos clientes aparte en este Mac y datos inventados. A mano:
//! `cargo test --release -p undaload-compartir --features tor --test por_tor -- --ignored --nocapture`

use undaload_encierro as _;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use tokio_util::sync::CancellationToken;
use undaload_compartir::anfitrion::Anfitrion;
use undaload_compartir::catalogo::{Catalogo, Memoria, Opciones, mirar};
use undaload_compartir::cebolla::{Cebolla, Ofrecida, apodo_al_azar, publica};
use undaload_compartir::invitacion::{Invitacion, Invitado, Secreto, ahora};
use undaload_compartir::raiz::Raiz;
use undaload_compartir::visita::{Ajeno, Encargo, Fallo, Visita};

struct Escena {
    base: PathBuf,
    da: Cebolla,
    recibe: Cebolla,
    clave: Secreto,
    apodo: String,
    anfitrion: Anfitrion,
    ofrecida: Ofrecida,
    invitados: Vec<Invitado>,
}

impl Drop for Escena {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn al_azar(n: usize) -> Vec<u8> {
    let mut x = 0x2545_f491_u32 ^ n as u32;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        })
        .collect()
}

async fn montar(nombre: &str, archivos: &[(String, usize)], caducan: &[Option<u64>]) -> Escena {
    let base =
        std::env::temp_dir().join(format!("undaload-por-tor-{nombre}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    for (ruta, n) in archivos {
        let ruta = base.join("carpeta").join(ruta);
        std::fs::create_dir_all(ruta.parent().unwrap()).unwrap();
        std::fs::write(ruta, al_azar(*n)).unwrap();
    }
    let raiz = Raiz::nueva(&base.join("carpeta")).unwrap();
    let mirada = mirar(&raiz, &mut Memoria::default(), &|| true).unwrap();
    let mut catalogo = Catalogo::nuevo([1; 16]);
    catalogo.poner(&mirada, &Opciones::default(), None);
    let anfitrion = Anfitrion::nuevo(raiz, nombre.into(), catalogo, Arc::default());
    let invitados: Vec<Invitado> = caducan
        .iter()
        .enumerate()
        .map(|(i, caduca)| Invitado {
            usos: undaload_compartir::invitacion::Usos::Muchos,
            id: i as i64,
            caduca: *caduca,
            semilla: Secreto::al_azar(),
            llevaba: 0,
        })
        .collect();
    for i in &invitados {
        anfitrion.invitar(i.clone());
    }
    let (da, recibe) = (
        Cebolla::nueva(
            base.join("tor-da"),
            undaload_sources::tor_atado::cualquiera(),
        ),
        Cebolla::nueva(
            base.join("tor-recibe"),
            undaload_sources::tor_atado::cualquiera(),
        ),
    );
    let (clave, apodo, antes) = (Secreto::al_azar(), apodo_al_azar(), Instant::now());
    let ofrecida = da
        .ofrecer(&apodo, &clave, &invitados, anfitrion.clone())
        .await
        .unwrap();
    let ofrecido = antes.elapsed();
    assert!(ofrecida.hasta_que_se_llegue(Duration::from_secs(240)).await);
    println!(
        "[{nombre}] ofrecida en {:.1} s, se llega a los {:.1} s",
        ofrecido.as_secs_f32(),
        antes.elapsed().as_secs_f32()
    );
    Escena {
        base,
        da,
        recibe,
        clave,
        apodo,
        anfitrion,
        ofrecida,
        invitados,
    }
}

impl Escena {
    async fn visita(&self, cual: usize) -> Visita {
        let enlace =
            Invitacion::nueva(publica(&self.clave), self.invitados[cual].semilla.clone()).enlace();
        let con: Invitacion = enlace.parse().unwrap();
        Visita::nueva(
            self.recibe.camino(&con).await.unwrap(),
            con.ficha(),
            undaload_compartir::invitacion::Quien::al_azar(),
        )
    }

    fn encargo(&self, archivos: Vec<Ajeno>, carriles: usize, a: &str) -> Encargo {
        Encargo {
            archivos,
            destino: self.base.join(a),
            apuntes: self.base.join(format!("apuntes-{a}")),
            carriles,
            ritmo: Arc::default(),
            corte: CancellationToken::new(),
            avance: Arc::default(),
            al_llegar: Arc::new(|_| Ok(())),
        }
    }

    fn iguales(&self, archivos: &[Ajeno], a: &str) {
        for x in archivos {
            let (uno, otro) = (
                self.base.join("carpeta").join(&x.ruta),
                self.base.join(a).join(&x.ruta),
            );
            assert!(
                std::fs::read(uno).unwrap() == std::fs::read(otro).unwrap(),
                "{}",
                x.ruta
            );
        }
    }
}

/// Uno grande: se corta a la mitad, se sigue y llega igual.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "sale a la red Tor"]
async fn grande_con_corte() {
    let e = montar("grande", &[("peli.mkv".into(), 24 << 20)], &[None]).await;
    let (v, antes) = (e.visita(0).await, Instant::now());
    let hay = v.mirar().await.unwrap();
    println!("[grande] se ve en {:.1} s", antes.elapsed().as_secs_f32());
    let encargo = e.encargo(hay.archivos.clone(), 6, "recibe");
    let (corte, avance) = (encargo.corte.clone(), Arc::clone(&encargo.avance));
    let (v2, antes) = (v.clone(), Instant::now());
    let bajando = tokio::spawn(async move { v2.bajar(encargo).await });
    while avance.bytes.load(Ordering::Relaxed) < 10 << 20 {
        assert!(!bajando.is_finished());
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    corte.cancel();
    assert!(matches!(bajando.await.unwrap(), Err(Fallo::Parado)));
    let mitad = avance.bytes.load(Ordering::Relaxed);
    println!(
        "[grande] {:.1} MB en {:.1} s: {:.2} MB/s; cortado",
        mitad as f64 / 1e6,
        antes.elapsed().as_secs_f32(),
        mitad as f64 / 1e6 / antes.elapsed().as_secs_f64()
    );
    let (encargo, antes) = (e.encargo(hay.archivos.clone(), 6, "recibe"), Instant::now());
    let avance = Arc::clone(&encargo.avance);
    let fin = v.bajar(encargo).await.unwrap();
    let resto = avance.total.load(Ordering::Relaxed) - mitad;
    println!(
        "[grande] sigue con {:.1} MB en {:.1} s: {:.2} MB/s",
        resto as f64 / 1e6,
        antes.elapsed().as_secs_f32(),
        resto as f64 / 1e6 / antes.elapsed().as_secs_f64()
    );
    assert_eq!(fin.llegados.len(), 1);
    e.iguales(&hay.archivos, "recibe");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "sale a la red Tor"]
async fn muchos_pequenos() {
    let muchos: Vec<_> = (0..1_000)
        .map(|n| (format!("d{}/{n}.txt", n % 20), 500 + n * 7))
        .collect();
    let e = montar("muchos", &muchos, &[None]).await;
    let v = e.visita(0).await;
    let hay = v.mirar().await.unwrap();
    assert_eq!(hay.archivos.len(), 1_000);
    let antes = Instant::now();
    let fin = v
        .bajar(e.encargo(hay.archivos.clone(), 4, "recibe"))
        .await
        .unwrap();
    let s = antes.elapsed().as_secs_f64();
    println!(
        "[muchos] 1000 archivos, {:.1} MB en {s:.1} s: {:.0} archivos/s",
        hay.hola.bytes as f64 / 1e6,
        1e3 / s
    );
    assert_eq!(fin.llegados.len(), 1_000);
    e.iguales(&hay.archivos, "recibe");
}

/// Retirada a mitad, caducada y la carpeta que deja de compartirse. Y ninguna clave en el disco.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "sale a la red Tor"]
async fn retirada_y_caducada() {
    let pronto = ahora() + 100;
    let e = montar(
        "retirada",
        &[("a.bin".into(), 30 << 20)],
        &[None, Some(pronto), None],
    )
    .await;
    let v = e.visita(0).await;
    let hay = v.mirar().await.unwrap();
    let encargo = e.encargo(hay.archivos.clone(), 3, "recibe");
    let avance = Arc::clone(&encargo.avance);
    let v2 = v.clone();
    let bajando = tokio::spawn(async move { v2.bajar(encargo).await });
    while avance.bytes.load(Ordering::Relaxed) == 0 {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let antes = Instant::now();
    assert!(e.anfitrion.retirar(0));
    e.ofrecida.invitados(&e.invitados[1..]).unwrap();
    let fin = bajando.await.unwrap();
    println!(
        "[retirada] cortada en {:.1} s: {fin:?}",
        antes.elapsed().as_secs_f32()
    );
    assert!(matches!(fin, Err(Fallo::NoEntra)), "{fin:?}");
    assert!(matches!(v.mirar().await, Err(Fallo::NoEntra)));
    let falta = pronto.saturating_sub(ahora());
    tokio::time::sleep(Duration::from_secs(falta + 1)).await;
    let caducada = e.visita(1).await.mirar().await;
    println!("[retirada] caducada: {caducada:?}");
    assert!(matches!(caducada, Err(Fallo::NoEntra)));
    assert!(
        e.visita(2).await.mirar().await.is_ok(),
        "la que queda sigue valiendo"
    );

    let mut pendientes = vec![e.base.join("tor-da"), e.base.join("tor-recibe")];
    let secretos = [&e.clave, &e.invitados[2].semilla].map(|s| s.0);
    let mut mirados = 0;
    while let Some(c) = pendientes.pop() {
        for x in std::fs::read_dir(c).unwrap().flatten() {
            if x.file_type().unwrap().is_dir() {
                pendientes.push(x.path());
                continue;
            }
            mirados += 1;
            let nombre = x.path().to_string_lossy().into_owned();
            assert!(
                !nombre.contains("keystore") && !nombre.contains("_private"),
                "{nombre}"
            );
            let datos = std::fs::read(x.path()).unwrap();
            for s in &secretos {
                assert!(!datos.windows(32).any(|w| w == s), "una clave en {nombre}");
            }
        }
    }
    println!("[retirada] {mirados} archivos de Tor en el disco, ninguna clave");
    e.ofrecida.cerrar();
    tokio::time::sleep(Duration::from_secs(1)).await;
    e.da.olvidar(&e.apodo).unwrap();
    let quedan = std::fs::read_dir(e.base.join("tor-da/estado/hss"))
        .unwrap()
        .count();
    assert_eq!(quedan, 0, "no queda ni el rastro del servicio");
}

/// Cuántos circuitos compensan.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "sale a la red Tor"]
async fn cuantos_carriles() {
    let e = montar("carriles", &[("a.bin".into(), 10 << 20)], &[None]).await;
    let v = e.visita(0).await;
    let hay = v.mirar().await.unwrap();
    for carriles in [6, 1, 3, 8] {
        let a = format!("r{carriles}");
        let (encargo, antes) = (
            e.encargo(hay.archivos.clone(), carriles, &a),
            Instant::now(),
        );
        let avance = Arc::clone(&encargo.avance);
        let plazo = tokio::time::timeout(Duration::from_secs(75), v.bajar(encargo)).await;
        let mb = avance.bytes.load(Ordering::Relaxed) as f64 / 1e6;
        let s = antes.elapsed().as_secs_f64();
        println!(
            "[carriles] {carriles}: {mb:.1} MB en {s:.1} s, {:.2} MB/s, {}",
            mb / s,
            if plazo.is_ok() { "entero" } else { "a medias" }
        );
    }
}
