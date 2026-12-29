//! Entrar en itch.io y salir. La persona entra en su web, en el navegador de Undaload o en el que haya elegido, y la app
//! espera la vuelta en un puerto de este Mac que solo está abierto mientras tanto. Undaload no ve su contraseña.

use std::sync::Arc;
use std::time::Duration;

use rune::Tx;
use rune::credentials::Credentials;
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Semaphore, mpsc, oneshot};
use undaload_engines::fallos::Diciendo as _;
use undaload_sources::compras::{self as tienda, Entrada, Traido, Vuelta};
use undaload_sources::cuentas::{Clave, Cuentas, Sitio};

use super::{Cuadro, Mostrador, Noticia};
use crate::cuentas;
use crate::errores::Sujeto;
use crate::runtime::{Evento, LLAVERO, preferir};
use crate::state::{Dialogo, State, Tono};

/// Lo que se espera a que la persona vuelva. El código de itch.io vale diez minutos desde que lo da.
const PACIENCIA: Duration = Duration::from_secs(15 * 60);
/// Lo que se espera a que el navegador diga qué pide.
const PLAZO: Duration = Duration::from_secs(5);
/// Lo más que se lee de esa línea.
const MAXIMO: u64 = 8 * 1024;
/// Los navegadores abren conexiones de más y las dejan calladas: ninguna puede tapar a la buena.
const A_LA_VEZ: usize = 16;

/// La espera de una entrada. Al soltarla se cierra el puerto.
#[derive(Clone, Debug)]
pub struct Espera {
    /// En qué puerto de este Mac.
    puerto: u16,
    #[expect(dead_code, reason = "al soltarlo se avisa")]
    dejar: Arc<oneshot::Sender<()>>,
}

impl Espera {
    pub(crate) fn nueva(puerto: u16) -> (Self, oneshot::Receiver<()>) {
        let (dejar, dejada) = oneshot::channel();
        let dejar = Arc::new(dejar);
        (Self { puerto, dejar }, dejada)
    }
}

/// Abre itch.io en el navegador y espera a que vuelva.
pub fn entrar(s: &mut State, tx: &mut Tx) {
    let Some(cliente) = s.compras.cliente else {
        return;
    };
    if s.preferencias.privada {
        s.avisar(Tono::Mal(Sujeto::LaApp), *cuentas::CALLADAS);
        return;
    }
    if !matches!(super::cuadro(s), Some(Cuadro::Entrar { .. })) {
        s.abrir(Dialogo::Compras(Cuadro::Entrar {
            espera: None,
            fallo: None,
        }));
    }
    let puerto = std::net::TcpListener::bind("127.0.0.1:0").and_then(|e| {
        e.set_nonblocking(true)?;
        Ok((e.local_addr()?.port(), e))
    });
    let abierto = puerto.diciendo(
        "compras",
        t!("No se ha podido esperar la respuesta de itch.io"),
    );
    let entrada = Entrada::nueva();
    let abierto = abierto.and_then(|(puerto, escucha)| {
        let vuelta = Vuelta::al_puerto(puerto);
        let pagina = entrada.pagina(cliente, &vuelta);
        let no = t!("No se pudo abrir el navegador");
        if s.preferencias.paginas_aqui {
            if !crate::navegador::puente::abrir_para_entrar(s, &pagina, vuelta.donde()) {
                return Err(no.to_owned());
            }
        } else {
            tx.open_url(&pagina).diciendo("compras", no)?;
            crate::navegador::puente::decir_que_va_por_fuera(s);
        }
        Ok((puerto, vuelta, escucha))
    });
    // Si había delante otro cuadro con algo escrito, este no ha salido.
    let Some(Cuadro::Entrar { espera, fallo }) = super::cuadro(s) else {
        return;
    };
    let (puerto, vuelta, escucha) = match abierto {
        Ok(abierto) => abierto,
        Err(motivo) => {
            *fallo = Some(motivo);
            return;
        }
    };
    let (nueva, dejada) = Espera::nueva(puerto);
    *espera = Some(nueva);
    *fallo = None;
    let (mostrador, buzon) = (Mostrador::de(s), s.entorno.buzon());
    let (llavero, cuentas) = (s.entorno.llavero(), s.entorno.cuentas());
    s.entorno.lanzar(async move {
        let traido = tokio::select! {
            traido = esperar(escucha, &entrada) => traido,
            // Se cerró el cuadro: ya no se espera a nadie.
            _ = dejada => return,
        };
        let fin = async {
            let codigo = match traido? {
                Traido::Codigo(codigo) => codigo,
                Traido::No => return Ok(None),
            };
            let canje = mostrador
                .servidor
                .canje(cliente, &entrada, &vuelta, &codigo);
            let (estado, cuerpo) = mostrador.mandar(canje).await?;
            let clave = tienda::leer_canje(estado, &cuerpo)?;
            let (estado, cuerpo) = mostrador.mandar(mostrador.servidor.perfil(&clave)).await?;
            let nombre = tienda::leer_perfil(estado, &cuerpo).map_err(tienda::Fallo::frase)?;
            guardar(llavero, &cuentas, clave).await?;
            Ok(Some(nombre))
        }
        .await;
        buzon.enviar(Evento::Compras(Noticia::Entrada(fin)));
    });
}

/// El navegador de Undaload no va a direcciones de este Mac: la vuelta la trae él y la lleva la app a su propia espera, que
/// es quien sabe si es buena. A otro puerto no se llama, lo diga quien lo diga: puede haber otra cosa escuchando.
pub(crate) fn vuelve(s: &mut State, donde: &str) {
    let Some(Cuadro::Entrar {
        espera: Some(Espera { puerto, .. }),
        ..
    }) = super::cuadro(s)
    else {
        return;
    };
    let puerto = *puerto;
    let suyo = donde.strip_prefix("http://127.0.0.1:").and_then(|r| {
        let (cual, resto) = r.split_once('/')?;
        let limpio = !resto.contains(|c: char| c.is_whitespace() || c.is_control());
        (limpio && cual.parse::<u16>() == Ok(puerto)).then(|| resto.to_owned())
    });
    let Some(resto) = suyo else {
        return;
    };
    s.entorno.lanzar(async move {
        let llevar = async {
            let mut c = TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, puerto)).await?;
            c.write_all(format!("GET /{resto} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").as_bytes())
                .await?;
            // Se espera a que conteste: al cerrar antes, podría no leerlo.
            let mut dicho = Vec::new();
            c.take(MAXIMO).read_to_end(&mut dicho).await
        };
        let _ = tokio::time::timeout(PLAZO, llevar).await;
    });
}

async fn guardar(llavero: Credentials, cuentas: &Cuentas, clave: Clave) -> Result<(), String> {
    // El Llavero puede preguntar algo a la persona: nunca en el hilo de la interfaz.
    let suya = clave.clone();
    let guardada = tokio::task::spawn_blocking(move || {
        let cuenta = Sitio::Itch.en_el_llavero();
        llavero.write_account(LLAVERO, cuenta, suya.en_claro().as_bytes())
    })
    .await;
    if crate::runtime::sin_guardar(guardada) {
        return Err(t!("No se pudo guardar la sesión en el Llavero").to_owned());
    }
    cuentas.poner(Sitio::Itch, clave);
    Ok(())
}

/// Lo que trae el navegador. A quien llame y no sea él se le contesta que ahí no hay nada, y se sigue.
async fn esperar(escucha: std::net::TcpListener, entrada: &Entrada) -> Result<Traido, String> {
    let no = t!("No se ha podido esperar la respuesta de itch.io");
    let escucha = TcpListener::from_std(escucha).diciendo("compras", no)?;
    let (trae, mut llega) = mpsc::channel(1);
    let sitio = Arc::new(Semaphore::new(A_LA_VEZ));
    let abrir = async {
        loop {
            let Ok(turno) = sitio.clone().acquire_owned().await else {
                return;
            };
            let Ok((conexion, _)) = escucha.accept().await else {
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            };
            let (entrada, trae) = (entrada.clone(), trae.clone());
            tokio::spawn(async move {
                let _turno = turno;
                if let Some(traido) = atender(conexion, &entrada).await {
                    let _ = trae.send(traido).await;
                }
            });
        }
    };
    tokio::select! {
        () = abrir => Err(no.to_owned()),
        Some(traido) = llega.recv() => Ok(traido),
        () = tokio::time::sleep(PACIENCIA) => {
            Err(t!("itch.io no ha contestado. Vuelve a intentarlo cuando quieras").to_owned())
        }
    }
}

async fn atender(mut conexion: TcpStream, entrada: &Entrada) -> Option<Traido> {
    let (lee, mut escribe) = conexion.split();
    let mut lector = BufReader::new(lee.take(MAXIMO));
    let mut linea = String::new();
    let leida = tokio::time::timeout(PLAZO, lector.read_line(&mut linea)).await;
    if !matches!(leida, Ok(Ok(n)) if n > 0) {
        return None;
    }
    let traido = entrada.leer(&linea);
    let dicho = match &traido {
        Some(Traido::Codigo(_)) => Some(t!(
            "Ya está. Puedes cerrar esta página y volver a Undaload."
        )),
        Some(Traido::No) => Some(t!("No se ha entrado. Puedes cerrar esta página.")),
        None => None,
    };
    // Se lee lo demás que manda: con algo sin leer, al cerrar, el navegador daría un error en vez de la página.
    let resto = async {
        let mut otra = String::new();
        while matches!(lector.read_line(&mut otra).await, Ok(n) if n > 2) {
            otra.clear();
        }
    };
    let _ = tokio::time::timeout(PLAZO, resto).await;
    let _ = tokio::time::timeout(PLAZO, async {
        escribe.write_all(respuesta(dicho).as_bytes()).await?;
        escribe.shutdown().await
    })
    .await;
    traido
}

/// La página que se queda en el navegador. No trae nada de fuera ni deja la dirección, que lleva el código, a otros.
fn respuesta(dicho: Option<&str>) -> String {
    let (estado, cuerpo) = match dicho {
        Some(dicho) => (
            "200 OK",
            format!(
                "<!doctype html><meta charset=utf-8><meta name=viewport content=\"width=device-width\">\
                 <title>Undaload</title><style>:root{{color-scheme:light dark}}body{{font:17px/1.5 \
                 system-ui;display:grid;place-items:center;min-height:90vh;margin:0 24px;text-align:center}}\
                 </style><p>{dicho}</p><script>history.replaceState(null,'','/')</script>"
            ),
        ),
        None => ("404 Not Found", String::new()),
    };
    format!(
        "HTTP/1.1 {estado}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\n\
         Connection: close\r\n\r\n{cuerpo}",
        cuerpo.len()
    )
}

/// Ha acabado la entrada, bien o mal.
pub(super) fn recibir(s: &mut State, fin: Result<Option<String>, String>) {
    let en_ello = matches!(super::cuadro(s), Some(Cuadro::Entrar { .. }));
    match fin {
        Ok(Some(nombre)) if en_ello => {
            s.dialogo = None;
            preferir(s, |p| {
                p.cuentas
                    .insert(Sitio::Itch.id().to_owned(), nombre.clone());
            });
            s.avisar_de(Tono::Bien, t!("Ya has entrado en itch.io"), &nombre);
            s.compras.registro.leida = None;
            super::ir(s);
            super::leer(s);
            cuentas::al_conectar(s, Sitio::Itch);
        }
        // Se cerró el cuadro cuando ya estaba casi: la persona cambió de idea. No se anula en itch.io, que da la
        // misma clave a todos sus Macs.
        Ok(Some(_)) if !super::dentro(s) => cuentas::olvidar(s, Sitio::Itch),
        Ok(Some(_)) => {}
        Ok(None) => {
            if en_ello {
                s.dialogo = None;
            }
        }
        Err(motivo) => {
            if let Some(Cuadro::Entrar { espera, fallo }) = super::cuadro(s) {
                *espera = None;
                *fallo = Some(motivo);
            }
        }
    }
}

/// Cierra la sesión: se borra de este Mac y se anula en itch.io, que si no la daría por buena para siempre. Lo
/// guardado se queda donde está.
pub fn salir(s: &mut State) {
    let clave = s.entorno.cuentas().clave_de(Sitio::Itch);
    let mostrador = Mostrador::de(s);
    cuentas::olvidar(s, Sitio::Itch);
    s.avisos_de_cuentas.remove(&Sitio::Itch);
    preferir(s, |p| {
        p.cuentas.remove(Sitio::Itch.id());
        p.compras.solas = false;
    });
    let c = &mut s.compras;
    c.elegidas.clear();
    c.fallo = None;
    c.mirando = None;
    c.sin_saber.clear();
    c.registro.leida = None;
    c.registro.miradas = None;
    // De lo demás ya no hay por qué saber nada.
    let guardados: std::collections::BTreeSet<u64> =
        c.registro.copias.iter().map(|x| x.juego).collect();
    c.registro.lista.retain(|x| guardados.contains(&x.juego));
    c.registro.archivos.retain(|j, _| guardados.contains(j));
    if c.abierta.is_some_and(|j| !guardados.contains(&j)) {
        c.abierta = None;
    }
    super::recordar(s);
    let (Some(clave), Some(cliente)) = (clave, s.compras.cliente) else {
        // Con la búsqueda privada no se habla con itch.io, tampoco para esto.
        anulada(s, false);
        return;
    };
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        let peticion = mostrador.servidor.anular(cliente, &clave);
        let bien = matches!(mostrador.mandar(peticion).await, Ok((200, _)));
        buzon.enviar(Evento::Compras(Noticia::Anulada(bien)));
    });
}

pub(super) fn anulada(s: &mut State, bien: bool) {
    if bien {
        s.avisar_de(
            Tono::Bien,
            t!("Has salido de itch.io. Lo guardado sigue en tu disco"),
            t!("Si usas Undaload en otro Mac, allí también habrá que entrar otra vez"),
        );
    } else {
        s.avisar_de(Tono::Mal(Sujeto::LaApp), t!("Tu sesión ya no está en este Mac, pero no se ha podido avisar a itch.io"), t!("Para anularla del todo, quita el permiso de Undaload en los ajustes de tu cuenta de itch.io"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn llamar(puerto: u16, primera: &str) -> String {
        let mut c = TcpStream::connect(("127.0.0.1", puerto))
            .await
            .expect("conecta");
        c.write_all(format!("{primera}\r\nHost: 127.0.0.1\r\n\r\n").as_bytes())
            .await
            .expect("pide");
        let mut dicho = String::new();
        c.read_to_string(&mut dicho).await.expect("contesta");
        dicho
    }

    /// La señal con la que tiene que volver, sacada de la página que abre el navegador.
    fn senal(pagina: &str) -> &str {
        let detras = pagina.split("state=").nth(1).expect("señal");
        detras.split('&').next().expect("señal")
    }

    #[tokio::test]
    async fn se_espera_al_navegador_aunque_llamen_otros_antes() {
        let escucha = std::net::TcpListener::bind("127.0.0.1:0").expect("puerto");
        escucha.set_nonblocking(true).expect("sin esperar");
        let puerto = escucha.local_addr().expect("dirección").port();
        let entrada = Entrada::nueva();
        let pagina = entrada.pagina("x", &Vuelta::al_puerto(puerto));
        let llama = async {
            // Una conexión de más, que se queda callada, y otra página que prueba suerte.
            let _callada = TcpStream::connect(("127.0.0.1", puerto)).await;
            let ajena = llamar(puerto, "GET /callback?code=malo&state=otra HTTP/1.1").await;
            assert!(ajena.starts_with("HTTP/1.1 404"), "{ajena}");
            let buena = format!("GET /callback?code=abc&state={} HTTP/1.1", senal(&pagina));
            llamar(puerto, &buena).await
        };
        let (traido, dicho) = tokio::join!(esperar(escucha, &entrada), llama);
        assert_eq!(traido, Ok(Traido::Codigo("abc".to_owned())));
        assert!(dicho.contains("Undaload") && dicho.contains("no-referrer"));
        assert!(
            !dicho.contains("abc"),
            "el código no se repite en la página"
        );
    }

    /// La vuelta que trae el navegador de Undaload acaba en la misma espera, y nada más que mientras se espera.
    #[tokio::test]
    async fn la_vuelta_de_nuestro_navegador_llega_a_la_espera() {
        let escucha = std::net::TcpListener::bind("127.0.0.1:0").expect("puerto");
        escucha.set_nonblocking(true).expect("sin esperar");
        let puerto = escucha.local_addr().expect("dirección").port();
        let entrada = Entrada::nueva();
        let vuelta = Vuelta::al_puerto(puerto);
        let pagina = entrada.pagina("cliente", &vuelta);
        let donde = format!("{}?code=abc&state={}", vuelta.donde(), senal(&pagina));
        let (espera, _dejada) = Espera::nueva(puerto);
        let mut s = State::default();
        // Sin nadie esperando, ni se llama.
        vuelve(&mut s, &donde);
        s.dialogo = Some(Dialogo::Compras(Cuadro::Entrar {
            espera: Some(espera),
            fallo: None,
        }));
        for mala in [
            "http://example.org/x",
            "http://127.0.0.1:x/",
            "http://127.0.0.1:1/a b",
        ] {
            vuelve(&mut s, mala);
        }
        vuelve(&mut s, &donde);
        let traido = tokio::time::timeout(PLAZO, esperar(escucha, &entrada)).await;
        assert_eq!(traido, Ok(Ok(Traido::Codigo("abc".to_owned()))));
    }

    /// Aunque el navegador la diera por buena, la app solo llama al puerto de su espera.
    #[tokio::test]
    async fn a_otro_puerto_de_este_mac_no_se_llama() {
        let suya = TcpListener::bind("127.0.0.1:0").await.expect("puerto");
        let otra = TcpListener::bind("127.0.0.1:0").await.expect("puerto");
        let puerto = |e: &TcpListener| e.local_addr().expect("dirección").port();
        let (espera, _dejada) = Espera::nueva(puerto(&suya));
        let mut s = State {
            dialogo: Some(Dialogo::Compras(Cuadro::Entrar {
                espera: Some(espera),
                fallo: None,
            })),
            ..State::default()
        };
        for cual in [&otra, &suya] {
            let donde = format!("http://127.0.0.1:{}/callback?code=abc", puerto(cual));
            vuelve(&mut s, &donde);
        }
        let llega = tokio::time::timeout(PLAZO, suya.accept()).await;
        assert!(matches!(llega, Ok(Ok(_))), "a la suya, sí");
        let ajena = tokio::time::timeout(Duration::from_millis(300), otra.accept()).await;
        assert!(ajena.is_err(), "a la otra, nada");
    }

    #[test]
    fn decir_que_no_cierra_el_cuadro_y_un_fallo_se_queda_en_el() {
        let con_cuadro = || {
            let (espera, _) = Espera::nueva(0);
            State {
                dialogo: Some(Dialogo::Compras(Cuadro::Entrar {
                    espera: Some(espera),
                    fallo: None,
                })),
                ..State::default()
            }
        };
        let mut s = con_cuadro();
        recibir(&mut s, Ok(None));
        assert!(s.dialogo.is_none() && !super::super::dentro(&s));
        let mut s = con_cuadro();
        recibir(&mut s, Err("no contesta".to_owned()));
        let Some(Cuadro::Entrar { espera, fallo }) = super::super::cuadro(&mut s) else {
            panic!("sigue abierto")
        };
        assert!(espera.is_none() && fallo.as_deref() == Some("no contesta"));
        // Se cerró el cuadro antes de que acabara: no se entra.
        let mut s = State::default();
        recibir(&mut s, Ok(Some("ola".to_owned())));
        assert!(!super::super::dentro(&s));
    }

    #[tokio::test]
    async fn al_soltar_la_espera_se_deja_de_escuchar() {
        let (espera, dejada) = Espera::nueva(0);
        drop(espera);
        assert!(dejada.await.is_err());
    }
}
