//! La página del móvil, desde fuera de casa: un servicio de Tor de este Mac, sin abrir ningún puerto ni pasar por el
//! servidor de nadie. La dirección no se adivina ni sale en ninguna lista, y con ella sola no se entra: hace falta el código
//! y el sí en el Mac, igual que en casa.
//!
//! Va con su propio Tor, aparte del de las búsquedas y del de las carpetas: lo que se haga con uno no se puede unir con lo
//! de los otros.

use std::path::PathBuf;
use std::time::Duration;

use rune::credentials::Credentials;
use undaload_casa::pagina::Pagina;
use undaload_compartir::cebolla::{self, Cebolla, Paso, apodo_al_azar};
use undaload_compartir::invitacion::Secreto;
use undaload_engines::fallos::Diciendo as _;
use undaload_sources::tor_atado::Donde;

use super::{Cuadro, Suceso, guardar};
use crate::runtime::{Buzon, Evento, LLAVERO};
use crate::state::{Dialogo, State};

const CLAVE: &str = "casa-desde-fuera";
/// Lo que se espera a que se pueda llegar antes de mirar otra vez.
const MIRAR: Duration = Duration::from_secs(60);
/// Si no entra, se vuelve a probar cada vez más despacio.
const OTRA_VEZ: Duration = Duration::from_secs(30);
const DESPACIO: Duration = Duration::from_secs(15 * 60);

/// Cómo va.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ComoVa {
    #[default]
    Apagada,
    /// Entrando en Tor, de 0 a 100.
    Entrando(u8),
    /// Ya está dentro, y falta que los demás sepan llegar.
    Publicando,
    /// Se puede entrar.
    Lista,
    /// No se ha podido, y se sigue intentando.
    Fallo(String),
}

/// Lo que hay en marcha.
#[derive(Default)]
pub(crate) struct Fuera {
    pub como: ComoVa,
    tarea: Option<tokio::task::AbortHandle>,
}

impl Fuera {
    fn parar(&mut self) {
        if let Some(tarea) = self.tarea.take() {
            tarea.abort();
        }
        self.como = ComoVa::Apagada;
    }
}

/// Lo ha encendido o apagado la persona.
pub fn encender(s: &mut State, si: bool) {
    guardar(s, |r| r.desde_fuera = si);
    al_dia(s);
}

/// Lo pone en marcha o lo para, según lo que haya dicho la persona.
pub(super) fn al_dia(s: &mut State) {
    let Some(pagina) = s.casa.pagina.clone() else {
        return;
    };
    if !s.casa.recuerdo.movil || !s.casa.recuerdo.desde_fuera {
        s.casa.fuera.parar();
        pagina.desde_fuera(None);
        return;
    }
    let carpeta = s.entorno.junto_a_ajustes("casa");
    let (Some(carpeta), None) = (carpeta, &s.casa.fuera.tarea) else {
        return;
    };
    s.casa.fuera.como = ComoVa::Entrando(0);
    let (llavero, buzon) = (s.entorno.llavero(), s.entorno.buzon());
    let donde = s.entorno.salida.mirar();
    let tarea = s
        .entorno
        .asa()
        .spawn(mantener(carpeta.join("tor"), donde, llavero, pagina, buzon));
    s.casa.fuera.tarea = Some(tarea.abort_handle());
}

/// Lo que cuenta la tarea. De una que ya se ha parado no se hace caso.
pub(super) fn recibir(s: &mut State, como: ComoVa) {
    if s.casa.fuera.tarea.is_some() {
        s.casa.fuera.como = como;
    }
}

/// Enseña el código para emparejar un móvil desde fuera.
pub fn emparejar(s: &mut State) {
    s.casa.para_un_lector = false;
    let Some(pagina) = s.casa.pagina.clone() else {
        return;
    };
    let _dentro = s.entorno.asa().enter();
    if let Some(enlace) = pagina.emparejar_desde_fuera() {
        s.abrir(Dialogo::Casa(Cuadro::Movil(enlace)));
    }
}

/// El apodo con el que queda en el disco y la clave de la que sale la dirección. Si no se puede guardar no se sigue: mañana
/// sería otra, y los enlaces de los móviles no llevarían a ninguna parte.
fn clave(llavero: &Credentials) -> Result<(String, Secreto), String> {
    let guardada = llavero.read_account(LLAVERO, CLAVE).diciendo(
        "casa",
        t!("El Llavero no deja leer la clave para entrar desde fuera"),
    )?;
    if let Some(suya) = guardada
        .as_ref()
        .and_then(|g| leer(std::str::from_utf8(&g.secret).ok()?))
    {
        return Ok(suya);
    }
    let nueva = (apodo_al_azar(), Secreto::al_azar());
    llavero
        .write_account(LLAVERO, CLAVE, escribir(&nueva).as_bytes())
        .diciendo(
            "casa",
            t!("No se ha podido guardar en el Llavero la clave para entrar desde fuera"),
        )?;
    Ok(nueva)
}

fn escribir((apodo, clave): &(String, Secreto)) -> String {
    let letras: String = clave.0.iter().map(|b| format!("{b:02x}")).collect();
    format!("{apodo}\n{letras}")
}

fn leer(escrito: &str) -> Option<(String, Secreto)> {
    let (apodo, letras) = escrito.split_once('\n')?;
    if letras.len() != 64 || !letras.is_ascii() {
        return None;
    }
    let mut clave = [0; 32];
    for (i, b) in clave.iter_mut().enumerate() {
        *b = u8::from_str_radix(&letras[2 * i..2 * i + 2], 16).ok()?;
    }
    Some((apodo.to_owned(), Secreto(clave)))
}

/// Mientras viva, se puede entrar. Al cortarla se va también el servicio.
async fn mantener(
    carpeta: PathBuf,
    donde: Donde,
    llavero: Credentials,
    pagina: Pagina,
    buzon: Buzon,
) {
    let contar = |como| buzon.enviar(Evento::DeCasa(Suceso::DesdeFuera(como)));
    let clave = tokio::task::spawn_blocking(move || clave(&llavero))
        .await
        .diciendo(
            "casa",
            t!("Algo ha fallado dentro de Undaload. Vuelve a intentarlo"),
        )
        .flatten();
    let (apodo, clave) = match clave {
        Ok(suya) => suya,
        // Lo del Llavero lo arregla la persona: insistir solo volvería a preguntárselo.
        Err(motivo) => return contar(ComoVa::Fallo(motivo)),
    };
    let red = Cebolla::nueva(carpeta, donde);
    let mut espera = OTRA_VEZ;
    loop {
        let fin = estar(&red, (&apodo, &clave), &pagina, &contar).await;
        pagina.desde_fuera(None);
        let Err(motivo) = fin else { return };
        contar(ComoVa::Fallo(undaload_engines::fallos::causa(&motivo)));
        undaload_sistema::diario::anotar("casa", format_args!("desde fuera: {motivo}"));
        red.apagar().await;
        tokio::time::sleep(espera).await;
        espera = (espera * 2).min(DESPACIO);
    }
}

/// Entra en Tor, se pone y se queda.
async fn estar(
    red: &Cebolla,
    (apodo, clave): (&str, &Secreto),
    pagina: &Pagina,
    contar: &impl Fn(ComoVa),
) -> std::io::Result<()> {
    let direccion = cebolla::donde(clave)?;
    let atiende = pagina.clone();
    let publicar = red.publicar(apodo, clave, move |flujo| {
        let pagina = atiende.clone();
        async move { pagina.atender_desde_fuera(flujo).await }
    });
    let mut paso = red.paso();
    let cuenta = async {
        loop {
            let ahora = paso.borrow_and_update().clone();
            if let Paso::Entrando(tanto) = ahora {
                contar(ComoVa::Entrando(tanto));
            }
            if paso.changed().await.is_err() {
                std::future::pending::<()>().await;
            }
        }
    };
    let puesta = tokio::select! {
        fin = publicar => fin?,
        () = cuenta => return Ok(()),
    };
    pagina.desde_fuera(Some(direccion));
    let mut antes = None;
    loop {
        // Si se cae y vuelve lo arregla Tor: aquí solo se cuenta.
        let ahora = if puesta.se_llega() || puesta.hasta_que_se_llegue(MIRAR).await {
            ComoVa::Lista
        } else {
            ComoVa::Publicando
        };
        if antes.as_ref() != Some(&ahora) {
            contar(ahora.clone());
            antes = Some(ahora);
        }
        tokio::time::sleep(MIRAR).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La misma clave da siempre la misma dirección: es la que tiene guardada el móvil.
    #[test]
    fn la_clave_se_guarda_una_vez_y_vuelve_a_ser_la_misma() {
        let llavero = Credentials::memory();
        let suya = clave(&llavero).expect("se guarda");
        assert_eq!(clave(&llavero).expect("está"), suya);
        assert_eq!(leer(&escribir(&suya)), Some(suya));
        for rota in ["", "c00", "c00\nzz", &format!("c00\n{}", "z".repeat(64))] {
            assert_eq!(leer(rota), None, "{rota}");
        }
    }

    /// Con la página del móvil apagada no se entra tampoco desde fuera, y lo que llegue de una tarea ya parada no cuenta.
    #[test]
    fn sin_la_pagina_encendida_no_hay_nada_fuera() {
        let mut s = State::default();
        encender(&mut s, true);
        assert!(s.casa.recuerdo.desde_fuera && s.casa.fuera.tarea.is_none());
        recibir(&mut s, ComoVa::Lista);
        assert_eq!(s.casa.fuera.como, ComoVa::Apagada);
    }

    /// Un móvil de verdad: por la red Tor, con su propio Tor. Se empareja, entra, y con su enlace vuelve a entrar después de
    /// parar el servicio y ponerlo otra vez, que es lo que pasa al cerrar y abrir la app.
    #[test]
    #[ignore = "sale a la red Tor, y tarda unos minutos"]
    fn en_vivo_un_movil_entra_desde_fuera() {
        use std::time::Instant;
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        use undaload_casa::Identidad;
        use undaload_casa::pagina::{Opciones, Vista};
        use undaload_casa::vecindad::{self, Vecindad};
        use undaload_sources::red_privada::RedPrivada;

        const PLAZO: Duration = Duration::from_secs(300);
        let taller = std::env::temp_dir().join(format!("movil-lejos-{}", std::process::id()));
        std::fs::create_dir_all(&taller).expect("carpeta");
        let entorno = crate::runtime::Entorno::aislado();
        let asa = entorno.asa();
        let _dentro = asa.enter();
        let llegada = taller.join("llegada");
        let (vecindad, _llegan) = Vecindad::nueva(vecindad::Opciones {
            identidad: Identidad::nueva().expect("identidad"),
            alias: "Estudio".to_owned(),
            llegada: Box::new(move || llegada.clone()),
            conocidos: Vec::new(),
            guardar: Box::new(|_| {}),
            puerto: Some(0),
            suyo: None,
        });
        let pagina = Pagina::nueva(Opciones {
            mando: std::sync::Arc::new(super::super::movil::Puente {
                vista: tokio::sync::watch::Sender::new(Vista::default()),
                buzon: entorno.buzon(),
                tiras: std::sync::Arc::default(),
                colores: std::sync::Mutex::new(super::super::movil::colores(&State::default())),
            }),
            vecindad,
            moviles: Vec::new(),
            guardar: Box::new(|_| {}),
            identidad: Identidad::de_la_pagina(&[std::net::Ipv4Addr::LOCALHOST])
                .expect("identidad"),
            nombre: || None,
            puerto: Some(0),
            qbittorrent: None,
        });
        let suya = std::sync::Arc::new((apodo_al_azar(), Secreto::al_azar()));
        let direccion = cebolla::donde(&suya.1).expect("dirección");
        let poner = || {
            let (carpeta, suya, pagina) = (taller.join("mac"), suya.clone(), pagina.clone());
            let (dice, lista) = tokio::sync::watch::channel(ComoVa::Apagada);
            let tarea = asa.spawn(async move {
                let red = Cebolla::nueva(carpeta, undaload_sources::tor_atado::cualquiera());
                let contar = |como| drop(dice.send_replace(como));
                estar(&red, (&suya.0, &suya.1), &pagina, &contar).await
            });
            (tarea, lista)
        };
        let hasta_lista = async |mut lista: tokio::sync::watch::Receiver<ComoVa>| {
            let desde = Instant::now();
            let fin = tokio::time::timeout(PLAZO, lista.wait_for(|c| *c == ComoVa::Lista)).await;
            assert!(matches!(fin, Ok(Ok(_))), "no se ha podido poner");
            desde.elapsed().as_secs_f32()
        };
        let movil = RedPrivada::nueva(taller.join("movil"));
        // Lo que tarda en contestar, en qué queda, su galleta y el cuerpo.
        let pide = async |que: &str, galleta: &str, cuerpo: &str| {
            let desde = Instant::now();
            loop {
                let hecho = async {
                    let c = movil.conectar("movil", &direccion, 80, Duration::from_secs(60));
                    let mut c = c.await.map_err(|e| e.to_string())?;
                    let dice = format!(
                        "{que} HTTP/1.1\r\nHost: {direccion}\r\nOrigin: http://{direccion}\r\nConnection: close\r\nCookie: {galleta}\r\nContent-Length: {}\r\n\r\n{cuerpo}",
                        cuerpo.len()
                    );
                    c.write_all(dice.as_bytes())
                        .await
                        .map_err(|e| e.to_string())?;
                    c.flush().await.map_err(|e| e.to_string())?;
                    let mut todo = Vec::new();
                    c.read_to_end(&mut todo).await.map_err(|e| e.to_string())?;
                    Ok::<_, String>(String::from_utf8_lossy(&todo).into_owned())
                };
                match hecho.await {
                    Ok(todo) if todo.starts_with("HTTP/1.1 ") => {
                        println!("{que}: {:.1} s", desde.elapsed().as_secs_f32());
                        let galleta = todo.lines().find_map(|l| {
                            let (c, v) = l.split_once(": ")?;
                            let suya = c.eq_ignore_ascii_case("set-cookie");
                            suya.then(|| v.split(';').next().unwrap_or(v).to_owned())
                        });
                        let cuerpo = todo.split_once("\r\n\r\n").map(|(_, c)| c.to_owned());
                        return (todo[9..12].to_owned(), galleta, cuerpo.unwrap_or_default());
                    }
                    otra => {
                        let otra = otra.map(|_| "sin contestar");
                        assert!(desde.elapsed() < PLAZO, "{que}: {otra:?}");
                        println!("{que}: {otra:?}, otra vez");
                        tokio::time::sleep(Duration::from_secs(3)).await;
                    }
                }
            }
        };
        asa.block_on(async {
            let (tarea, lista) = poner();
            println!("puesta en {:.1} s", hasta_lista(lista).await);
            movil.encender(|_| {}).await.expect("el móvil entra en Tor");
            let (estado, _, cuerpo) = pide("GET /", "", "").await;
            assert!(estado == "200" && cuerpo.contains("Undaload"), "{estado}");
            assert_eq!(pide("GET /api/yo", "", "").await.0, "401");

            let enlace = pagina.emparejar_desde_fuera().expect("se puede").url;
            let codigo = enlace.split_once("#c=").expect("un código").1;
            let entrar = format!("{{\"codigo\":\"{codigo}\"}}");
            let (estado, galleta, _) = pide("POST /api/entrar", "", &entrar).await;
            let galleta = galleta.expect("una galleta");
            assert_eq!(estado, "200");
            assert_eq!(
                pide("GET /api/yo", &galleta, "").await.0,
                "401",
                "sin el sí"
            );
            let espera = pagina.mirar().borrow().esperando.clone();
            pagina.contestar(&espera.expect("lo pregunta en el Mac").id, true);
            let (estado, _, yo) = pide("GET /api/yo", &galleta, "").await;
            assert!(estado == "200" && yo.contains("\"lejos\":true"), "{yo}");
            let (estado, _, mio) = pide("POST /api/mi-enlace", &galleta, "{}").await;
            assert_eq!(estado, "200");
            let llave = mio.split_once("#l=").expect("su enlace").1;
            let llave = llave.split('"').next().unwrap_or_default().to_owned();

            tarea.abort();
            let _ = tarea.await;
            pagina.desde_fuera(None);
            let (tarea, lista) = poner();
            println!("otra vez puesta en {:.1} s", hasta_lista(lista).await);
            let entrar = format!("{{\"codigo\":\"{llave}\"}}");
            let (estado, galleta, _) = pide("POST /api/entrar", "", &entrar).await;
            assert_eq!(estado, "200", "con el enlace guardado");
            let galleta = galleta.expect("una galleta");
            assert_eq!(pide("GET /api/yo", &galleta, "").await.0, "200");
            tarea.abort();
            let _ = tarea.await;
            movil.apagar();
        });
        let _ = std::fs::remove_dir_all(&taller);
    }
}
