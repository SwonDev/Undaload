//! Una carpeta que se comparte con alguien, desde que se elige hasta que se le retira.
//!
//! Tor no se arranca en las pruebas: quien da lo hace en esta lista, y quien recibe lo busca en ella. Lo demás
//! (la invitación, lo que se dicen y lo que se apunta) es lo de verdad.

use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio_util::sync::CancellationToken;
use undaload_compartir::anfitrion::Anfitrion;
use undaload_compartir::invitacion::{Invitacion, Quien};
use undaload_compartir::visita::{Avance, Camino, Encargo, Fallo, Flujo, Visita};
use undaload_engines::manager::CambioDeSitio;
use undaload_engines::musica::Pieza;
use undaload_engines::store::carpetas::{Con, Red};

use super::abrir_y_cerrar::en_la_base;
use super::{OTRO_DISCO, Persona, casa, escribir, recorrido};
use crate::carpetas::taller::{Eleccion, Marcha};
use crate::carpetas::{Abierta, Cuadro};
use crate::musica::cola::Tema;
use crate::state::{Dialogo, State};

static OFRECIDAS: Mutex<Option<HashMap<[u8; 32], Anfitrion>>> = Mutex::new(None);

/// La app deja que se llegue a una carpeta por su dirección.
pub(crate) fn ofrecer(servicio: [u8; 32], anfitrion: Anfitrion) {
    OFRECIDAS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_or_insert_default()
        .insert(servicio, anfitrion);
}

struct SinTor(Anfitrion);

type Abriendo<'a> = Pin<Box<dyn Future<Output = io::Result<Box<dyn Flujo>>> + Send + 'a>>;

impl Camino for SinTor {
    fn abrir(&self, _: usize, _: u32) -> Abriendo<'_> {
        Box::pin(async {
            let (mio, suyo) = tokio::io::duplex(64 << 10);
            let anfitrion = self.0.clone();
            tokio::spawn(async move { anfitrion.atender(suyo).await });
            Ok(Box::new(mio) as Box<dyn Flujo>)
        })
    }
}

/// La otra persona, que tiene el enlace.
pub(crate) fn quien_llega(enlace: &str) -> Visita {
    let con: Invitacion = enlace.parse().expect("el enlace vale");
    let ofrecidas = OFRECIDAS.lock().unwrap_or_else(PoisonError::into_inner);
    let anfitrion = ofrecidas.as_ref().and_then(|o| o.get(&con.servicio));
    let camino = SinTor(anfitrion.expect("no se ofrece").clone());
    Visita::nueva(Arc::new(camino), con.ficha(), Quien::default())
}

recorrido!(
    /// Se comparte, alguien se lleva dos archivos, se ve cuáles, se le retira y ya no entra.
    compartir_con_alguien_y_retirarlo,
    || {
        let suya = casa().join("Verano");
        for nombre in ["playa.txt", "monte.txt", "secreto.txt"] {
            escribir(&suya.join(nombre), nombre.as_bytes());
        }
        let mut p = Persona::abre();
        let ruta = suya.clone();
        p.rt.update(move |s, _| crate::runtime::recibir_archivos(s, &[ruta]));
        p.pulsa("soltado-compartir");
        p.hasta("se mira la carpeta", |s| {
            matches!(s.dialogo, Some(Dialogo::Carpetas(Cuadro::Elegir { .. })))
        });
        p.pulsa("compartir-la-carpeta");
        p.hasta("sale su invitación", |s| {
            matches!(
                s.dialogo,
                Some(Dialogo::Carpetas(Cuadro::Invitacion { .. }))
            )
        });
        let Some(Dialogo::Carpetas(Cuadro::Invitacion {
            enlace, invitacion, ..
        })) = p.s().dialogo.clone()
        else {
            unreachable!("se acaba de ver");
        };
        p.hasta("salen los tres", |s| {
            let salen = s.carpetas.foto.suyas.first().map(|c| c.salen);
            let ofrecidas = OFRECIDAS.lock().unwrap_or_else(PoisonError::into_inner);
            salen == Some(3) && ofrecidas.is_some()
        });

        let hilos = tokio::runtime::Runtime::new().expect("hilos");
        let otra = casa().join("otra");
        hilos.block_on(async {
            let visita = quien_llega(&enlace);
            let hay = visita.mirar().await.expect("entra");
            let archivos = hay.archivos.into_iter();
            let archivos = archivos.filter(|a| a.ruta != "secreto.txt").collect();
            let encargo = Encargo {
                archivos,
                destino: otra.join("Verano"),
                apuntes: otra.join("apuntes"),
                carriles: 1,
                ritmo: Arc::default(),
                corte: CancellationToken::new(),
                avance: Arc::default(),
                al_llegar: Arc::new(|_| Ok(())),
            };
            visita.bajar(encargo).await.expect("baja");
        });
        assert_eq!(
            std::fs::read(otra.join("Verano/playa.txt")).expect("llega"),
            b"playa.txt"
        );

        p.rt.update(|s, _| s.dialogo = None);
        p.hasta("consta lo que se ha llevado", |s: &State| {
            let suya = s.carpetas.foto.suyas.first();
            suya.is_some_and(|c| c.invitaciones[0].0.enteros == 2)
        });
        assert!(matches!(p.s().carpetas.abierta, Some(Abierta::Suya(_))));
        assert!(!p.lee("playa.txt"));
        p.pulsa(&format!("llevado-de-{invitacion}"));
        assert!(p.lee("playa.txt") && p.lee("monte.txt") && !p.lee("secreto.txt"));

        p.pulsa(&format!("retirar-{invitacion}"));
        p.pulsa("retirar-ya");
        p.hasta("se retira", |s| {
            let suya = s.carpetas.foto.suyas.first();
            suya.is_some_and(|c| c.invitaciones[0].0.retirada.is_some())
        });
        p.hasta("ya no entra", |_| {
            let fin = hilos.block_on(quien_llega(&enlace).mirar());
            matches!(fin, Err(Fallo::NoEntra))
        });
        p.cierra();
        // Y al reabrir sigue constando.
        let mut p = Persona::abre();
        p.hasta("se recuerda", |s| {
            let suya = s.carpetas.foto.suyas.first();
            suya.is_some_and(|c| c.invitaciones[0].0.retirada.is_some())
        });
    }
);

/// Con la app abierta, se lleva una carpeta a otro sitio por donde pasa todo lo que se mueve.
fn llevar(p: &Persona, de: &Path, carpeta: &Path) {
    let cambio = CambioDeSitio {
        de: de.to_owned(),
        carpeta: carpeta.to_owned(),
        nombre: de.file_name().unwrap().to_string_lossy().into_owned(),
    };
    let (motores, asa) = (p.s().entorno.motores(), p.s().entorno.asa());
    asa.block_on(motores.cambiar_de_sitio("Mover", vec![cambio], |_, _| {}))
        .expect("se mueve");
}

/// Lo que se elige al compartir una carpeta, sin pasar por su cuadro. Da el enlace, si es para alguien.
fn compartir(p: &Persona, carpeta: &Path, con: Con) -> Option<String> {
    let taller = p.s().carpetas.taller.clone().expect("abierta");
    let elegido = Eleccion {
        con,
        red: Red::Normal,
        ed2k: false,
        lo_nuevo: true,
        sin_lugar: true,
    };
    let hecho = p.s().entorno.asa().block_on(async {
        let examen = taller
            .examinar(carpeta.to_owned(), CancellationToken::new())
            .await?;
        taller.compartir(&examen, elegido).await
    });
    hecho.expect("se comparte").1.map(|(_, enlace)| enlace)
}

fn esta(s: &State, marcha: &Marcha) -> bool {
    let suya = s.carpetas.foto.suyas.first();
    suya.is_some_and(|c| c.marcha == *marcha)
}

recorrido!(
    /// Una carpeta que se está dando y en la que hay algo puesto a continuación y algo en la cola de escuchar se va a otro
    /// disco: quien la baja no se corta y las colas van detrás, también al volver a abrir.
    lo_que_se_lleva_a_otro_disco_se_sigue_viendo_oyendo_y_compartiendo,
    otro_disco = true,
    || {
        let suya = casa().join("Verano");
        let grande: Vec<u8> = (0..9_000_000_u32).map(|n| (n / 5) as u8).collect();
        escribir(&suya.join("playa.mkv"), &grande);
        escribir(&suya.join("ola.mp3"), b"suena");
        let (video, cancion) = (suya.join("playa.mkv"), suya.join("ola.mp3"));
        en_la_base(|base| {
            let luego =
                serde_json::json!([{"descarga": null, "ruta": video, "titulo": "La playa"}]);
            base.guardar_estado_de_musica("cola-de-video", &luego.to_string())
                .expect("cola");
        });
        let mut p = Persona::abre();
        p.hasta("se leen las colas", |s| {
            s.musica.leida && s.cine.detras.cola().len() == 1
        });
        p.rt.update(move |s, _| {
            let pieza = Pieza {
                ruta: cancion,
                ..Pieza::default()
            };
            s.musica.cola.poner(vec![Tema::suelto(pieza)], 0);
            crate::musica::guardar_cola(s);
        });
        let enlace = compartir(&p, &suya, Con::Invitados).expect("con invitación");
        p.hasta("se ofrece", |s| esta(s, &Marcha::Anunciando));

        let ritmo = p.s().entorno.motores().ritmo_de_subida();
        ritmo.fijar(std::num::NonZeroU32::new(6 << 20));
        let (avance, otra) = (Arc::new(Avance::default()), casa().join("otra"));
        let (visita, suyo) = (quien_llega(&enlace), Arc::clone(&avance));
        let bajando = p.s().entorno.asa().spawn(async move {
            let hay = visita.mirar().await.expect("entra");
            let encargo = Encargo {
                archivos: hay.archivos,
                destino: otra.join("Verano"),
                apuntes: otra.join("apuntes"),
                carriles: 1,
                ritmo: Arc::default(),
                corte: CancellationToken::new(),
                avance: suyo,
                al_llegar: Arc::new(|_| Ok(())),
            };
            let bajando = tokio::time::timeout(Duration::from_secs(60), visita.bajar(encargo));
            bajando.await.expect("a tiempo").expect("baja")
        });
        while avance.bytes.load(Ordering::Relaxed) == 0 {
            std::thread::sleep(Duration::from_millis(5));
        }
        let disco = casa().join(OTRO_DISCO);
        llevar(&p, &suya, &disco);
        assert!(avance.bytes.load(Ordering::Relaxed) < 9_000_000, "a mitad");
        ritmo.fijar(None);
        let fin = p.s().entorno.asa().block_on(bajando).expect("acaba");
        assert_eq!((fin.llegados.len(), fin.cambiados), (2, vec![]));
        let llegada = std::fs::read(casa().join("otra/Verano/playa.mkv")).expect("llega");
        assert!(llegada == grande && !suya.exists());

        let ahora = disco.join("Verano");
        let siguen = |s: &State| {
            let ver = s.cine.detras.cola().first().and_then(|v| v.ruta.clone());
            let oir = s.musica.cola.temas().first().map(|t| t.pieza.ruta.clone());
            ver == Some(ahora.join("playa.mkv")) && oir == Some(ahora.join("ola.mp3"))
        };
        p.hasta("las colas van detrás", siguen);
        p.hasta("se sigue ofreciendo", |s| {
            esta(s, &Marcha::Anunciando) && s.carpetas.foto.suyas[0].ficha.ruta == ahora
        });
        p.cierra();
        let mut p = Persona::abre();
        p.hasta("y al reabrir", siguen);
    }
);

recorrido!(
    /// Una carpeta que se da a cualquiera se mueve desde fuera: deja de salir. Al decir dónde está vuelve sola, con los
    /// mismos torrents.
    la_que_se_da_a_cualquiera_vuelve_al_decir_donde_esta,
    || {
        let (suya, lejos) = (casa().join("Verano"), casa().join("lejos/Verano"));
        escribir(&suya.join("playa.txt"), b"playa");
        let mut p = Persona::abre();
        compartir(&p, &suya, Con::Cualquiera);
        let torrents = |s: &State| {
            let suya = s.carpetas.foto.suyas.first();
            let suya = suya.filter(|c| c.marcha == Marcha::EnMarcha);
            suya.map(|c| c.torrents.clone()).filter(|t| !t.is_empty())
        };
        p.hasta("sale", |s| torrents(s).is_some());
        let antes = torrents(p.s());
        std::fs::create_dir_all(casa().join("lejos")).expect("carpeta");
        std::fs::rename(&suya, &lejos).expect("se mueve");
        p.hasta("no está", |s| esta(s, &Marcha::NoEsta));
        let motores = p.s().entorno.motores();
        motores.pasar_carpeta(&suya, &lejos).expect("se dice");
        p.hasta("vuelve", |s| torrents(s) == antes);
        // Y si la mueve la app, ni deja de salir.
        llevar(&p, &lejos, &casa().join("alli"));
        p.sin_que("se ha cortado", |s| torrents(s) != antes);
    }
);
