//! Tor de mentira: entra, se cuelga o falla según se le diga. Con el reloj parado, un minuto no dura nada.

use std::collections::VecDeque;
use std::sync::atomic::AtomicBool;

use super::*;
use crate::net::transport::{HttpTransport, Request, TransportError};

#[derive(Clone, Copy, Debug)]
pub(in crate::red_privada) enum Paso {
    Entra,
    /// Tarda eso y entra.
    Tarda(u64),
    /// No acaba nunca, como sin red.
    Cuelga,
    Falla(De),
}

#[derive(Default)]
pub(in crate::red_privada) struct DeMentira {
    /// Lo que hace en cada arranque. Al acabarse, entra.
    guion: Mutex<VecDeque<Paso>>,
    arranques: AtomicU32,
    /// Lo que ya ha entrado deja de ir.
    caido: Arc<AtomicBool>,
    /// Cuántos caminos se han pedido, y cuántos de los primeros no contestan nunca.
    caminos: Arc<(AtomicU32, AtomicU32)>,
}

struct Suyo(Arc<AtomicBool>, Arc<(AtomicU32, AtomicU32)>);

const PLAZO: Duration = Duration::from_secs(45);

impl DeMentira {
    fn con(guion: impl IntoIterator<Item = Paso>) -> Arc<Self> {
        Arc::new(Self {
            guion: Mutex::new(guion.into_iter().collect()),
            ..Self::default()
        })
    }

    fn cuantos(&self) -> u32 {
        self.arranques.load(Ordering::Relaxed)
    }

    fn se_cae(&self) {
        self.caido.store(true, Ordering::Relaxed);
    }
}

#[async_trait]
impl Motor for DeMentira {
    async fn arrancar(
        &self,
        _: &Path,
        _: Donde,
        avance: &(dyn Fn(Avance) + Send + Sync),
    ) -> Result<Arc<dyn Cliente>, Mal> {
        self.arranques.fetch_add(1, Ordering::Relaxed);
        let paso = abrir(&self.guion).pop_front().unwrap_or(Paso::Entra);
        avance(Avance {
            va: 15,
            parado: None,
        });
        match paso {
            Paso::Entra => {}
            Paso::Tarda(segundos) => tokio::time::sleep(Duration::from_secs(segundos)).await,
            Paso::Cuelga => std::future::pending().await,
            Paso::Falla(de) => return Err(Mal::nuevo(de, "no ha podido conectar", &"de mentira")),
        }
        self.caido.store(false, Ordering::Relaxed);
        Ok(Arc::new(Suyo(self.caido.clone(), self.caminos.clone())))
    }
}

#[async_trait]
impl Cliente for Suyo {
    async fn abrir(
        &self,
        _: arti_client::IsolationToken,
        servidor: &str,
        _: u16,
    ) -> Result<Conexion, Mal> {
        if self.0.load(Ordering::Relaxed) {
            return Err(Mal::sin_tor("no ha podido conectar", &"circuito roto"));
        }
        let este = self.1.0.fetch_add(1, Ordering::Relaxed);
        if este < self.1.1.load(Ordering::Relaxed) {
            std::future::pending::<()>().await;
        }
        if servidor == "muda.example" {
            return Err(Mal::nuevo(De::Duda, "no ha podido conectar", &"mudo"));
        }
        if servidor == "cerrado.example" {
            return Err(Mal::nuevo(
                De::ElServidor,
                "no ha podido conectar",
                &"rechaza",
            ));
        }
        Ok(Box::new(tokio::io::duplex(64).0))
    }
}

fn red(motor: &Arc<DeMentira>) -> RedPrivada {
    RedPrivada::con_motor("/no/se/usa", motor.clone())
}

async fn llega(red: &RedPrivada) -> Result<(), TransportError> {
    red.conectar("prueba", "ejemplo.example", 443, PLAZO)
        .await
        .map(drop)
}

async fn un_rato(segundos: u64) {
    tokio::time::sleep(Duration::from_secs(segundos)).await;
}

/// La búsqueda que encendía Tor se cansaba a medias, y Tor se quedaba en «Conectando» sin nadie arrancándolo.
#[tokio::test(start_paused = true)]
async fn quien_se_cansa_a_medias_no_deja_tor_colgado() {
    let motor = DeMentira::con([Paso::Tarda(10)]);
    let red = red(&motor);
    let cansada = tokio::time::timeout(Duration::from_secs(1), red.encender(|_| {})).await;
    assert!(cansada.is_err());
    assert!(llega(&red).await.is_ok(), "las demás se contestan");
    assert_eq!((red.estado(), motor.cuantos()), (EstadoTor::Lista, 1));
}

#[tokio::test(start_paused = true)]
async fn apagar_y_encender_a_medias_no_espera_al_primero() {
    let motor = DeMentira::con([Paso::Cuelga]);
    let red = red(&motor);
    assert!(
        tokio::time::timeout(Duration::from_secs(1), red.encender(|_| {}))
            .await
            .is_err()
    );
    red.apagar();
    assert_eq!(red.estado(), EstadoTor::Apagada);
    let otra = tokio::time::timeout(Duration::from_secs(1), red.encender(|_| {})).await;
    assert_eq!(otra, Ok(Ok(())));
}

#[tokio::test(start_paused = true)]
async fn si_se_cae_vuelve_solo_y_las_que_esperan_se_contestan() {
    let motor = DeMentira::con([Paso::Entra, Paso::Tarda(5)]);
    let red = red(&motor);
    let dichos: Arc<Mutex<Vec<EstadoTor>>> = Arc::default();
    let suyos = dichos.clone();
    red.encender(move |e| abrir(&suyos).push(e))
        .await
        .expect("entra");
    motor.se_cae();
    let varias = futures::future::join_all((0..8).map(|_| llega(&red))).await;
    assert!(varias.iter().all(Result::is_ok), "{varias:?}");
    assert_eq!(motor.cuantos(), 2, "un arranque para todas");
    let dichos = abrir(&dichos);
    assert!(
        dichos.ends_with(&[EstadoTor::Lista, EstadoTor::Volviendo, EstadoTor::Lista]),
        "{dichos:?}"
    );
}

/// Un servidor que no contesta no es que Tor se haya caído.
#[tokio::test(start_paused = true)]
async fn un_servidor_que_rechaza_no_da_a_tor_por_caido() {
    let motor = DeMentira::con([]);
    let red = red(&motor);
    red.encender(|_| {}).await.expect("entra");
    for _ in 0..10 {
        let fin = red
            .conectar("prueba", "cerrado.example", 443, PLAZO)
            .await
            .map(drop);
        assert!(
            matches!(fin, Err(TransportError::Connect { .. })),
            "{fin:?}"
        );
    }
    assert_eq!((red.estado(), motor.cuantos()), (EstadoTor::Lista, 1));
}

/// Dormir y despertar, u otro wifi: se vuelve a entrar en el acto, también si estaba a medias.
#[tokio::test(start_paused = true)]
async fn al_cambiar_de_red_se_vuelve_a_entrar() {
    let motor = DeMentira::con([Paso::Cuelga, Paso::Entra, Paso::Tarda(3)]);
    let red = red(&motor);
    let _ = tokio::time::timeout(Duration::from_secs(1), red.encender(|_| {})).await;
    red.volver_a_entrar();
    un_rato(1).await;
    assert_eq!((red.estado(), motor.cuantos()), (EstadoTor::Lista, 2));
    motor.se_cae();
    red.volver_a_entrar();
    un_rato(1).await;
    assert_eq!(red.estado(), EstadoTor::Volviendo);
    assert!(llega(&red).await.is_ok());
    assert_eq!(motor.cuantos(), 3);
}

/// Sin red insiste unas cuantas veces y se queda quieto. En cuanto algo cambia, entra.
#[tokio::test(start_paused = true)]
async fn sin_red_deja_de_insistir_y_al_volver_entra() {
    let motor = DeMentira::con([Paso::Falla(De::Tor); 6]);
    let red = red(&motor);
    assert!(red.encender(|_| {}).await.is_err());
    un_rato(10 * 3600).await;
    assert_eq!(motor.cuantos(), 6, "ni uno más en diez horas");
    assert_eq!(
        red.estado(),
        EstadoTor::Fallo("no ha podido conectar".to_owned())
    );
    red.volver_a_entrar();
    un_rato(1).await;
    assert_eq!(red.estado(), EstadoTor::Lista);
}

/// Y si lo que cambia es que alguien pregunta, se prueba otra vez antes de decirle que no.
#[tokio::test(start_paused = true)]
async fn quien_pregunta_hace_que_se_pruebe_otra_vez() {
    let motor = DeMentira::con([Paso::Falla(De::EsteMac), Paso::Falla(De::EsteMac)]);
    let red = red(&motor);
    assert!(red.encender(|_| {}).await.is_err());
    let fin = llega(&red).await;
    assert!(matches!(fin, Err(TransportError::SinTor(_))), "{fin:?}");
    assert!(llega(&red).await.is_ok(), "ya hay sitio en el disco");
}

/// Un arranque que no avanza se deja y se empieza otro.
#[tokio::test(start_paused = true)]
async fn un_arranque_colgado_se_deja() {
    let motor = DeMentira::con([Paso::Cuelga]);
    let red = red(&motor);
    assert!(red.encender(|_| {}).await.is_err());
    assert_eq!(
        red.estado(),
        EstadoTor::Volviendo,
        "la primera vez, sin decir más"
    );
    un_rato(2).await;
    assert_eq!((red.estado(), motor.cuantos()), (EstadoTor::Lista, 2));
}

#[tokio::test]
async fn lo_guardado_que_esta_danado_se_aparta_y_se_empieza_limpio() {
    let carpeta = std::env::temp_dir().join(format!("undaload-tor-danado-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&carpeta);
    std::fs::create_dir_all(carpeta.join("estado")).expect("carpeta");
    std::fs::write(carpeta.join("estado/guards.json"), "{{{").expect("dañado");
    let motor = DeMentira::con([Paso::Falla(De::LoGuardado("estado"))]);
    let red = RedPrivada::con_motor(&carpeta, motor.clone());
    let _ = red.encender(|_| {}).await;
    assert!(llega(&red).await.is_ok());
    assert!(!carpeta.join("estado/guards.json").exists());
    assert!(
        carpeta.join("estado-apartado/guards.json").exists(),
        "se guarda por si acaso"
    );
    let _ = std::fs::remove_dir_all(&carpeta);
}

#[tokio::test(start_paused = true)]
async fn encenderlo_varias_veces_a_la_vez_es_un_arranque() {
    let motor = DeMentira::con([Paso::Tarda(3)]);
    let red = red(&motor);
    let todas = futures::future::join_all((0..10).map(|_| red.encender(|_| {}))).await;
    assert!(todas.iter().all(Result::is_ok));
    assert_eq!(motor.cuantos(), 1);
}

/// Listo y sin que nadie pregunte, no hace nada; y apagado no vuelve solo.
#[tokio::test(start_paused = true)]
async fn en_reposo_no_trabaja_y_apagado_no_vuelve() {
    let motor = DeMentira::con([]);
    let red = red(&motor);
    red.encender(|_| {}).await.expect("entra");
    motor.se_cae();
    un_rato(10 * 3600).await;
    assert_eq!(
        (red.estado(), motor.cuantos()),
        (EstadoTor::Lista, 1),
        "nadie ha preguntado"
    );
    red.apagar();
    red.volver_a_entrar();
    un_rato(3600).await;
    assert_eq!((red.estado(), motor.cuantos()), (EstadoTor::Apagada, 1));
    assert!(matches!(llega(&red).await, Err(TransportError::SinTor(_))));
}

/// Lo que hace el otro lado de una conexión.
type Habla = fn(tokio::io::DuplexStream);

/// Tor que abre de verdad y con el que se puede hablar. Lo que haga cada conexión lo dice `abre`, y al acabarse no abre más.
struct Hablado {
    abre: Mutex<VecDeque<Habla>>,
}

#[async_trait]
impl Motor for Arc<Hablado> {
    async fn arrancar(
        &self,
        _: &Path,
        _: Donde,
        _: &(dyn Fn(Avance) + Send + Sync),
    ) -> Result<Arc<dyn Cliente>, Mal> {
        Ok(Arc::new(self.clone()))
    }
}

#[async_trait]
impl Cliente for Arc<Hablado> {
    async fn abrir(
        &self,
        _: arti_client::IsolationToken,
        _: &str,
        _: u16,
    ) -> Result<Conexion, Mal> {
        let que = abrir(&self.abre).pop_front();
        let Some(que) = que else {
            return std::future::pending().await;
        };
        let (suya, nuestra) = tokio::io::duplex(64 * 1024);
        que(nuestra);
        Ok(Box::new(suya))
    }
}

/// Abre y no contesta nunca.
fn callada(conexion: tokio::io::DuplexStream) {
    tokio::spawn(async move {
        let _abierta = conexion;
        std::future::pending::<()>().await;
    });
}

/// Contesta con `trozos` de `cuanto` bytes, uno cada diez segundos.
fn poco_a_poco(mut conexion: tokio::io::DuplexStream, trozos: usize, cuanto: usize) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    tokio::spawn(async move {
        let mut pide = Vec::new();
        while !pide.ends_with(b"\r\n\r\n") {
            pide.push(conexion.read_u8().await.expect("la pregunta entera"));
        }
        let largo = trozos * cuanto;
        let cabecera = format!("HTTP/1.1 200 OK\r\nContent-Length: {largo}\r\n\r\n");
        conexion
            .write_all(cabecera.as_bytes())
            .await
            .expect("se contesta");
        for _ in 0..trozos {
            un_rato(10).await;
            // Quien pregunta puede haberse cansado.
            if conexion.write_all(&vec![b'x'; cuanto]).await.is_err() {
                return;
            }
        }
    });
}

async fn con_abiertas(abre: impl IntoIterator<Item = Habla>) -> RedPrivada {
    let motor = Arc::new(Hablado {
        abre: Mutex::new(abre.into_iter().collect()),
    });
    let red = RedPrivada::con_motor("/no/se/usa", Arc::new(motor));
    red.encender(|_| {}).await.expect("entra");
    red
}

fn pregunta() -> Request {
    Request::get("http://ejemplo.onion/", Vec::new())
}

/// Una respuesta a gotas se deja al acabarse el tiempo. Una grande y lenta que avanza llega entera, aunque tarde más.
#[tokio::test(start_paused = true)]
async fn a_gotas_se_deja_y_lo_que_avanza_llega_entero() {
    for (caso, abre, llega) in [
        ("a gotas", (|c| poco_a_poco(c, 60, 1)) as Habla, None),
        ("grande", |c| poco_a_poco(c, 20, 60_000), Some(1_200_000)),
    ] {
        let red = con_abiertas([abre]).await;
        let desde = tokio::time::Instant::now();
        let fin = red
            .transporte_aislado("prueba", PLAZO)
            .get(pregunta())
            .await;
        match llega {
            Some(cuanto) => {
                assert_eq!(fin.expect(caso).body.len(), cuanto);
                assert!(desde.elapsed() > PLAZO, "{caso}: tenía que tardar más");
            }
            None => {
                assert!(
                    matches!(fin, Err(TransportError::Timeout { .. })),
                    "{fin:?}"
                );
                assert!(desde.elapsed() < PLAZO + Duration::from_secs(10), "{caso}");
            }
        }
        red.apagar();
    }
}

/// El plazo es para todo, también para volver a arrancar si no estaba.
#[tokio::test(start_paused = true)]
async fn el_plazo_cuenta_tambien_lo_que_tarda_en_volver() {
    let motor = DeMentira::con([Paso::Falla(De::EsteMac), Paso::Cuelga, Paso::Cuelga]);
    let red = red(&motor);
    assert!(red.encender(|_| {}).await.is_err());
    let desde = tokio::time::Instant::now();
    let fin = red
        .conectar("prueba", "ejemplo.example", 443, Duration::from_secs(8))
        .await
        .map(drop);
    assert!(matches!(fin, Err(TransportError::SinTor(_))), "{fin:?}");
    assert!(desde.elapsed() <= Duration::from_secs(9));
    red.apagar();
}

/// Un nodo que no contesta se esperaba el minuto entero. Ahora se prueba otro camino, y el siguiente ya va por el bueno.
#[tokio::test(start_paused = true)]
async fn un_camino_atascado_se_cambia_por_otro_sin_que_se_note() {
    let motor = DeMentira::con([]);
    let red = red(&motor);
    assert_eq!(red.encender(|_| {}).await, Ok(()));
    motor.caminos.1.store(1, Ordering::Relaxed);
    let desde = tokio::time::Instant::now();
    assert!(llega(&red).await.is_ok());
    assert_eq!(desde.elapsed().as_secs(), 7, "uno atascado");
    let desde = tokio::time::Instant::now();
    assert!(llega(&red).await.is_ok());
    assert!(desde.elapsed().as_secs() < 1);
    un_rato(20).await;
    assert_eq!(
        (red.estado(), motor.cuantos()),
        (EstadoTor::Lista, 1),
        "Tor iba bien"
    );
}

/// Con la red cortada ningún camino contesta, y eso contaba como que el servidor no quería: Tor decía «lista» para siempre.
#[tokio::test(start_paused = true)]
async fn si_ningun_camino_contesta_se_vuelve_a_entrar_y_si_es_la_web_no() {
    let motor = DeMentira::con([]);
    let red = red(&motor);
    assert_eq!(red.encender(|_| {}).await, Ok(()));
    let muda = red.conectar("prueba", "muda.example", 443, PLAZO).await;
    assert!(matches!(muda, Err(TransportError::Connect { .. })));
    un_rato(20).await;
    assert_eq!(motor.cuantos(), 1, "es esa web: las demás contestan");
    motor.caminos.1.store(u32::MAX, Ordering::Relaxed);
    let espera = red.conectar("prueba", "ejemplo.example", 443, Duration::from_secs(18));
    assert!(espera.await.is_err());
    motor.caminos.1.store(0, Ordering::Relaxed);
    assert_eq!(motor.cuantos(), 2, "se ha dado por caído y ha vuelto");
    assert!(llega(&red).await.is_ok());
}

/// Lo que se pide por una conexión que ya estaba abierta, con el otro lado callado.
async fn pide_y_no_contesta(sondas: Vec<Habla>) -> (RedPrivada, std::io::Result<usize>, u64) {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let mut abre = VecDeque::from([callada as Habla]);
    abre.extend(sondas);
    let motor = Arc::new(Hablado {
        abre: Mutex::new(abre),
    });
    let red = RedPrivada::con_motor("/no/se/usa", Arc::new(motor));
    red.encender(|_| {}).await.expect("entra");
    let abierta = red.conectar("prueba", "ejemplo.example", 443, PLAZO).await;
    let Ok(mut abierta) = abierta else {
        panic!("no abre");
    };
    // Sin pedir nada, el silencio es lo normal.
    let nada = tokio::time::timeout(Duration::from_secs(300), abierta.read_u8()).await;
    assert!(nada.is_err());
    assert_eq!(red.estado(), EstadoTor::Lista);
    let desde = tokio::time::Instant::now();
    abierta.write_all(b"hola").await.expect("escribe");
    let llega = async {
        let mut algo = [0; 8];
        abierta.read(&mut algo).await
    };
    let fin = tokio::time::timeout(Duration::from_secs(90), llega)
        .await
        .unwrap_or(Ok(0));
    (red, fin, desde.elapsed().as_secs())
}

/// Con el camino cortado, lo que se pedía por una conexión ya abierta esperaba un minuto o más sin que nadie lo notara.
#[tokio::test(start_paused = true)]
async fn si_se_corta_con_una_conexion_abierta_se_nota() {
    let (red, fin, tarda) = pide_y_no_contesta(Vec::new()).await;
    assert!(fin.is_err_and(|e| e.kind() == std::io::ErrorKind::ConnectionReset));
    assert!(tarda <= 22, "{tarda}");
    assert_ne!(red.estado(), EstadoTor::Lista, "no hay por dónde salir");
}

/// Y si Tor va, es que esa web tarda: se la espera, y no se comprueba otra vez en un minuto.
#[tokio::test(start_paused = true)]
async fn una_web_que_tarda_en_contestar_no_se_corta() {
    let (red, fin, tarda) = pide_y_no_contesta(vec![callada; 6]).await;
    assert!(matches!(fin, Ok(0)), "sigue esperando");
    assert_eq!((red.estado(), tarda), (EstadoTor::Lista, 90));
}

/// Con lo guardado al día, Tor dice que está listo aunque no haya por dónde salir. Al volver de una caída no basta: decía que
/// había vuelto, se caía otra vez, y así no se llegaba a avisar nunca.
#[tokio::test(start_paused = true)]
async fn no_dice_que_ha_vuelto_hasta_que_se_puede_salir() {
    let motor = DeMentira::con([]);
    let red = red(&motor);
    assert_eq!(red.encender(|_| {}).await, Ok(()));
    motor.caminos.1.store(u32::MAX, Ordering::Relaxed);
    let desde = tokio::time::Instant::now();
    let (relevo, cuando) = (crate::red_privada::Relevo::default(), Arc::default());
    let suyo: Arc<Mutex<Option<Duration>>> = Arc::clone(&cuando);
    tokio::spawn(red.relevar(&relevo, move |_| {
        abrir(&suyo).get_or_insert(desde.elapsed());
    }));
    let pide = tokio::spawn({
        let red = red.clone();
        async move { llega(&red).await }
    });
    un_rato(44).await;
    assert_ne!(red.estado(), EstadoTor::Lista);
    let cuando = abrir(&cuando).expect("se avisa");
    assert!(cuando < Duration::from_secs(32), "{cuando:?}");
    // Y lo que esperaba a que se abriera se abre en cuanto se puede.
    motor.caminos.1.store(0, Ordering::Relaxed);
    red.volver_a_entrar();
    assert!(pide.await.expect("acaba").is_ok());
    assert_eq!(red.estado(), EstadoTor::Lista);
}
