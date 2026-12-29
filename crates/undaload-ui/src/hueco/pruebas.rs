//! Un gestor de mentira que dice que no le cabe, o que está con otra app, y luego cede.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use rune::Tx;

use super::*;
use crate::agente;
use crate::modelo::tests::{ConGestor, Gestor};
use crate::runtime::Entorno;
use crate::state::Pantalla;

const DIFICIL: &str = "¿qué me recomiendas para esta noche?";
const DICE: &str = "Prueba con Sintel, que es corta y muy bonita.";

struct Banco {
    s: State,
    gestor: Arc<Gestor>,
    mac: ConGestor,
    base: PathBuf,
    /// Lleva el hilo del gestor.
    _hilos: State,
}

impl Drop for Banco {
    fn drop(&mut self) {
        self.gestor.retiene.store(false, Ordering::Release);
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn abrir(base: &Path, mac: &ConGestor) -> State {
    let mut s = State {
        entorno: Entorno::en(&base.join("datos"), &base.join("bajadas"))
            .expect("entorno")
            .sin_componentes()
            .sin_internet()
            .con_modelo(mac.propio.clone()),
        pantalla: Pantalla::Asistente,
        ..State::default()
    };
    runtime::conectar(&mut s, Arc::new(|| ()));
    s
}

impl Banco {
    fn nuevo(que: &str) -> Self {
        let base =
            std::env::temp_dir().join(format!("undaload-hueco-{que}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let gestor = Arc::new(Gestor::default());
        gestor.lleno.store(true, Ordering::Release);
        DICE.clone_into(&mut gestor.dice.lock().unwrap());
        let hilos = State::default();
        let url = gestor.servir(&hilos.entorno.asa());
        let mac = ConGestor::nuevo(&base.join("modelos"), &url);
        let s = abrir(&base, &mac);
        Self {
            s,
            gestor,
            mac,
            base,
            _hilos: hilos,
        }
    }

    fn vuelta(&mut self) {
        runtime::poll(&mut self.s, 0.0, &mut Tx::default());
        std::thread::sleep(Duration::from_millis(5));
    }

    fn hasta(&mut self, que: &str, listo: impl Fn(&State) -> bool) {
        let limite = Instant::now() + Duration::from_secs(20);
        while !listo(&self.s) {
            let dicho: Vec<&str> = self.s.mensajes.iter().map(|m| m.texto.as_str()).collect();
            assert!(
                Instant::now() < limite,
                "{que}: {:?} {dicho:?}",
                self.s.hueco.estado
            );
            self.vuelta();
        }
    }

    fn un_rato(&mut self) {
        for _ in 0..60 {
            self.vuelta();
        }
    }

    fn pide(&mut self, texto: &str) {
        self.s.borrador = rune::TextEdit::new(texto);
        runtime::preguntar(&mut self.s);
    }

    fn chats(&self) -> u32 {
        self.gestor.chats.load(Ordering::Acquire)
    }

    fn cede(&self) {
        self.gestor.lleno.store(false, Ordering::Release);
        self.mac.reservar(4.2);
    }

    fn ultimo(&self) -> (Rol, &str) {
        let m = self.s.mensajes.last().expect("algo");
        (m.rol, &m.texto)
    }
}

/// Lo que vio la persona, y cómo tiene que ser: se le dice con sus cifras, no se pierde, y sigue solo.
#[test]
fn si_no_cabe_se_espera_sin_molestar_al_gestor_y_sigue_solo() {
    let mut b = Banco::nuevo("espera");
    b.pide(DIFICIL);
    b.hasta("que lo diga", |s| s.hueco.sin_sitio());
    let e = espera(&b.s).expect("se enseña");
    assert_eq!(e.pregunta.as_deref(), Some(DIFICIL));
    let dicho = e.falta.expect("por la memoria").frase();
    assert!(
        dicho.contains("unos 15 GB") && dicho.contains("navegador"),
        "{dicho}"
    );
    assert!(!dicho.contains("503") && !dicho.to_lowercase().contains("error"));
    assert_eq!(
        b.s.mensajes.len(),
        1,
        "no se guarda como si fuera una respuesta"
    );
    b.un_rato();
    assert_eq!(b.chats(), 1, "mirar no es volver a pedirlo");

    // Mientras, lo que la app entiende sola se hace igual.
    assert!(!b.s.pensando);
    b.pide("¿cuánto queda?");
    assert!(
        b.ultimo().1.contains("no se está descargando nada"),
        "{:?}",
        b.ultimo()
    );
    b.pide("lo que más ocupa");
    assert_eq!(b.ultimo().0, Rol::Asistente);
    // Y otra que necesita al modelo espera detrás.
    let van = b.s.mensajes.len();
    b.pide("¿y algo de música para trabajar tranquilo?");
    assert_eq!(espera(&b.s).map(|e| e.cuantas), Some(2));
    assert_eq!(b.s.mensajes.len(), van + 1);
    assert_eq!(b.chats(), 1);

    b.cede();
    b.hasta("las dos respuestas", |s| !s.hueco.hay() && !s.pensando);
    assert_eq!(b.chats(), 3);
    assert_eq!(b.s.hueco.cupo, 1, "ella se entera de que ya cabe");
    let dichas = b.s.mensajes.iter().filter(|m| m.texto == DICE).count();
    assert_eq!(dichas, 2);
    assert!(!(0..b.s.mensajes.len()).any(|i| i > 0 && a_medias(&b.s, i)));
}

#[test]
fn dejarlo_deja_la_pregunta_con_como_repetirla() {
    let mut b = Banco::nuevo("dejarlo");
    b.pide(DIFICIL);
    b.hasta("que lo diga", |s| s.hueco.sin_sitio());
    assert!(!a_medias(&b.s, 0), "se está en ello");
    dejarlo(&mut b.s);
    b.cede();
    b.un_rato();
    assert_eq!((b.chats(), b.s.mensajes.len()), (1, 1), "ya no se espera");
    assert!(a_medias(&b.s, 0));
    volver_a_preguntar(&mut b.s, 0);
    b.hasta("la respuesta", |s| s.mensajes.len() == 2 && !s.pensando);
    assert_eq!(b.ultimo(), (Rol::Asistente, DICE));

    // Escribir «para» también lo deja.
    b.gestor.lleno.store(true, Ordering::Release);
    b.gestor.cargado.store(false, Ordering::Release);
    b.mac.reservar(9.0);
    b.pide("¿y para mañana qué me pongo?");
    b.hasta("que lo diga", |s| s.hueco.sin_sitio());
    b.pide("para");
    assert!(!b.s.hueco.hay());
    assert_eq!(b.ultimo().1, "Vale, lo dejo.");
}

/// «Un juego para mi Mac», a una pulsación y sin modelo.
#[test]
fn mientras_no_cabe_se_puede_buscar_tal_cual() {
    let mut b = Banco::nuevo("tal-cual");
    b.pide("Un juego para mi Mac");
    b.hasta("que lo diga", |s| s.hueco.sin_sitio());
    assert!(espera(&b.s).is_some_and(|e| e.busqueda.is_some()));
    buscar_tal_cual(&mut b.s);
    assert!(
        !b.s.hueco.hay() && b.ultimo().1.starts_with("Busco «Mac»"),
        "{:?}",
        b.ultimo()
    );
    assert!(b.s.busqueda.is_some());
    b.cede();
    b.un_rato();
    assert_eq!(b.chats(), 1, "ya está contestada");
    // De una pregunta no hay nada que buscar.
    let mut b = Banco::nuevo("sin-buscar");
    b.pide(DIFICIL);
    b.hasta("que lo diga", |s| s.hueco.sin_sitio());
    assert!(espera(&b.s).is_some_and(|e| e.busqueda.is_none()));
}

/// Aconsejar necesita el modelo; mientras no cabe, se ofrece buscarlo tal cual.
#[test]
fn una_peli_de_miedo_espera_al_modelo_y_se_puede_buscar_mientras() {
    let mut b = Banco::nuevo("consejo");
    b.pide("una peli de miedo");
    b.hasta("que lo diga", |s| s.hueco.sin_sitio());
    assert!(espera(&b.s).is_some_and(|e| e.busqueda.is_some()));
    buscar_tal_cual(&mut b.s);
    assert!(!b.s.hueco.hay() && b.s.busqueda.is_some());
}

#[test]
fn en_otra_conversacion_no_contesta_lo_que_esperaba_en_esta() {
    let mut b = Banco::nuevo("otra");
    b.pide(DIFICIL);
    b.hasta("que lo diga", |s| s.hueco.sin_sitio());
    runtime::empezar_de_nuevo(&mut b.s);
    assert!(!b.s.hueco.hay() && b.s.mensajes.is_empty());
    b.cede();
    b.un_rato();
    assert!(b.s.mensajes.is_empty() && b.chats() == 1);
}

#[test]
fn se_espera_con_un_tope_y_se_dice() {
    let mut b = Banco::nuevo("tope");
    b.pide(DIFICIL);
    b.hasta("que se rinda", |s| s.mensajes.len() == 2);
    let (rol, dicho) = b.ultimo();
    assert!(rol == Rol::Fallo && dicho.contains("media hora"), "{dicho}");
    assert!(!b.s.hueco.hay() && !b.s.pensando);
    b.cede();
    runtime::repreguntar(&mut b.s);
    b.hasta("la respuesta", |s| {
        s.mensajes.last().is_some_and(|m| m.texto == DICE)
    });
    assert_eq!(b.s.mensajes.len(), 2);
}

/// A las 18:29 el modelo estaba con otra app: la pregunta se quedó sola, sin nada debajo.
#[test]
fn si_esta_con_otra_app_se_dice_y_se_contesta_cuando_toca() {
    let mut b = Banco::nuevo("ocupado");
    b.gestor.lleno.store(false, Ordering::Release);
    b.gestor.cargado.store(true, Ordering::Release);
    b.gestor.de_otros.store(1, Ordering::Release);
    b.gestor.retiene.store(true, Ordering::Release);
    b.pide(DIFICIL);
    b.hasta("que lo diga", |s| s.hueco.esperando());
    assert!(espera(&b.s).is_some_and(|e| e.falta.is_none()) && !b.s.pensando);
    b.pide("¿cuánto queda?");
    assert_eq!(b.ultimo().0, Rol::Asistente);
    b.gestor.retiene.store(false, Ordering::Release);
    b.hasta("la respuesta", |s| !s.hueco.hay());
    assert_eq!((b.ultimo().1, b.chats()), (DICE, 1));

    // Con el sobre vacío no hay respuesta, pero tampoco silencio.
    b.gestor.dice.lock().unwrap().clear();
    b.pide("¿y tú qué verías?");
    b.hasta("que diga algo", |s| !s.pensando && !s.hueco.hay());
    assert_eq!(b.ultimo().0, Rol::Fallo);
    // Ni si no le toca nunca.
    b.gestor.retiene.store(true, Ordering::Release);
    b.pide("¿seguro que no hay nada mejor?");
    b.hasta("que se rinda", |s| !s.pensando && !s.hueco.hay());
    let (rol, dicho) = b.ultimo();
    assert!(
        rol == Rol::Fallo && dicho.contains("ocupado con otra app"),
        "{dicho}"
    );
}

/// Una tarea de varios pasos se queda donde estaba y sigue sola.
#[test]
fn una_tarea_espera_y_sigue_donde_estaba() {
    let mut b = Banco::nuevo("tarea");
    b.s.mensajes
        .push(Mensaje::nuevo(Rol::Usuario, "ordéname lo que tengo"));
    agente::empezar(&mut b.s);
    b.hasta("que lo diga", |s| s.hueco.sin_sitio());
    let id = b.s.agente.trabajos[0].id;
    assert!(b.s.hueco.espera_la_tarea(id) && b.s.mensajes.len() == 2);
    b.un_rato();
    assert_eq!(b.chats(), 1);
    b.cede();
    b.hasta("que acabe", |s| {
        s.agente.trabajos[0].estado == agente::Estado::Hecha
    });
    assert_eq!((b.ultimo().1, b.s.agente.trabajos.len()), (DICE, 1));
}

/// Cerrar la conexión es lo único que le dice al motor que deje de generar: si no se cierra, sigue gastando para nadie.
#[test]
fn al_parar_se_corta_la_peticion_y_la_siguiente_entra() {
    for en_una_tarea in [false, true] {
        let mut b = Banco::nuevo(if en_una_tarea {
            "cortar-tarea"
        } else {
            "cortar"
        });
        b.cede();
        let gestor = b.gestor.clone();
        gestor.dicta.store(true, Ordering::Release);
        let letras = || gestor.letras.load(Ordering::Acquire);
        let cortadas = || gestor.cortadas.load(Ordering::Acquire);
        if en_una_tarea {
            let pide = Mensaje::nuevo(Rol::Usuario, "ordéname lo que tengo");
            b.s.mensajes.push(pide);
            agente::empezar(&mut b.s);
        } else {
            b.pide(DIFICIL);
        }
        b.hasta("que esté contestando", |_| letras() > 5);
        assert_eq!((cortadas(), b.chats()), (0, 1), "tarea: {en_una_tarea}");

        let cuando = Instant::now();
        assert!(agente::parar_lo_que_hace(&mut b.s), "tarea: {en_una_tarea}");
        b.hasta("que se corte", |_| cortadas() == 1);
        assert!(cuando.elapsed() < Duration::from_secs(1));
        let van = letras();
        b.un_rato();
        assert_eq!((letras(), b.chats()), (van, 1), "ni sigue ni se repite");

        gestor.dicta.store(false, Ordering::Release);
        b.pide(DIFICIL);
        b.hasta("que conteste a la siguiente", |s| {
            s.mensajes.last().is_some_and(|m| m.texto == DICE)
        });
    }
}

/// No había manera de parar una pregunta corriente: «para» se quedaba en el cuadro sin hacer nada.
#[test]
fn lo_que_piensa_se_para_diciendolo_y_la_pregunta_se_puede_repetir() {
    let mut b = Banco::nuevo("decir-para");
    b.cede();
    let gestor = b.gestor.clone();
    let cortadas = || gestor.cortadas.load(Ordering::Acquire);
    for (n, para) in (1..).zip(["para", "stop", "停"]) {
        gestor.dicta.store(true, Ordering::Release);
        b.pide(DIFICIL);
        assert!(!se_puede_parar(&b.s), "aún no se ofrece");
        let desde = Instant::now();
        b.hasta("que se ofrezca parar", se_puede_parar);
        assert!(desde.elapsed() >= Duration::from_millis(400));
        b.hasta("que esté contestando", |_| {
            gestor.letras.load(Ordering::Acquire) > 5
        });
        let habia = b.s.mensajes.len();
        b.pide(para);
        assert!(!b.s.pensando && b.s.borrador.text.is_empty(), "{para}");
        b.hasta("que se corte", |_| cortadas() == n);
        assert_eq!(b.s.mensajes.len(), habia, "la pregunta se queda sola");
        let ultima = habia - 1;
        assert!(a_medias(&b.s, ultima));
        assert_eq!(como_quedo(&b.s, ultima), "Parado");

        gestor.dicta.store(false, Ordering::Release);
        b.s.borrador = rune::TextEdit::new("lo que escribía");
        volver_a_preguntar(&mut b.s, ultima);
        b.hasta("que conteste al repetirla", |s| {
            s.mensajes.last().is_some_and(|m| m.texto == DICE)
        });
        assert_eq!(b.s.mensajes.len(), habia + 1, "no sale dos veces");
        assert_eq!(b.s.borrador.text, "lo que escribía");
        gestor.letras.store(0, Ordering::Release);
    }
}

/// Lo último manda también mientras piensa: se corta lo de antes, y el segundo mensaje se contesta sin esperar ni pegarse.
#[test]
fn lo_que_se_escribe_mientras_piensa_corta_lo_de_antes_y_se_contesta() {
    let mut b = Banco::nuevo("manda-lo-ultimo");
    b.cede();
    let gestor = b.gestor.clone();
    gestor.dicta.store(true, Ordering::Release);
    b.pide(DIFICIL);
    b.hasta("que esté contestando", |_| {
        gestor.letras.load(Ordering::Acquire) > 5
    });
    let primera = b.s.mensajes.len() - 1;
    gestor.dicta.store(false, Ordering::Release);
    let segunda = format!("no, mejor esto otro: {DIFICIL}");
    b.pide(&segunda);
    assert!(b.s.borrador.text.is_empty());
    b.hasta("que se corte", |_| {
        gestor.cortadas.load(Ordering::Acquire) == 1
    });
    b.hasta("que conteste a la segunda", |s| {
        s.mensajes.last().is_some_and(|m| m.texto == DICE)
    });
    let dichos = &b.s.mensajes[primera..];
    assert_eq!(dichos.len(), 3, "ni se pierde ni se contesta dos veces");
    assert_eq!(
        (dichos[0].texto.as_str(), &dichos[1].texto),
        (DIFICIL, &segunda)
    );
    assert!(a_medias(&b.s, primera));
    assert_eq!(como_quedo(&b.s, primera), "Parado");
}

/// Al reabrir la app, la que se quedó sin contestar lo dice y se puede repetir.
#[test]
fn al_reabrir_una_pregunta_sola_dice_que_se_quedo_a_medias() {
    let mut b = Banco::nuevo("reabrir");
    b.pide(DIFICIL);
    b.hasta("que lo diga", |s| s.hueco.sin_sitio());
    crate::conversaciones::al_salir(&mut b.s);
    let vieja = std::mem::take(&mut b.s);
    vieja.entorno.cierre()();
    b.s = abrir(&b.base, &b.mac);
    crate::conversaciones::empezar(&b.s);
    b.hasta("la conversación", |s| !s.mensajes.is_empty());
    b.s.pantalla = Pantalla::Asistente;
    assert_eq!(b.ultimo(), (Rol::Usuario, DIFICIL));
    assert!(a_medias(&b.s, 0));
    b.cede();
    volver_a_preguntar(&mut b.s, 0);
    b.hasta("la respuesta", |s| s.mensajes.len() == 2 && !s.pensando);
    assert_eq!(b.ultimo().1, DICE);
}

#[test]
fn a_medias_es_solo_lo_que_se_quedo_sin_respuesta() {
    let con = |mensajes: Vec<Mensaje>| State {
        mensajes: mensajes.into(),
        ..State::default()
    };
    let yo = |t: &str| Mensaje::nuevo(Rol::Usuario, t);
    let dice = |t: &str| Mensaje::nuevo(Rol::Asistente, t);
    assert!(a_medias(&con(vec![yo("hola")]), 0));
    // Una tarea que se cortó y ya no se puede recuperar.
    assert!(a_medias(&con(vec![yo("ordénalo"), dice("")]), 0));
    assert!(a_medias(&con(vec![yo("una"), yo("otra"), dice("ya")]), 0));
    for (mensajes, i) in [
        (vec![yo("hola"), dice("¡Hola!")], 0),
        (vec![yo("hola"), Mensaje::nuevo(Rol::Fallo, "no")], 0),
        // «Sí», «no» y «para» no preguntan nada.
        (vec![dice("¿La quito?"), yo("sí")], 1),
        (vec![dice("¿La quito?"), yo("no")], 1),
        (vec![yo("para")], 0),
        // Se volvió a preguntar más abajo.
        (vec![yo("una"), yo("una"), dice("ya")], 0),
    ] {
        assert!(!a_medias(&con(mensajes), i));
    }
    let mut pensando = con(vec![yo("hola")]);
    pensando.pensando = true;
    assert!(!a_medias(&pensando, 0));
}

/// Un vídeo parado ocupa la gráfica: se cierra, y se dice cuál era. Uno que se está viendo, no.
#[test]
fn se_suelta_el_video_parado_y_no_el_que_se_ve() {
    let mut s = State::default();
    let mut v = crate::reproduccion::Viendo::nuevo(1, "a", 0, Path::new("/x/Sintel (2010).mkv"));
    v.pistas = vec![una_imagen()];
    s.viendo = Some(v);
    assert_eq!(crate::reproduccion::cerrar_el_parado(&mut s), None);
    assert!(s.viendo.is_some());
    if let Some(v) = &mut s.viendo {
        v.pausa = true;
    }
    s.cine.sin_apuntar = true;
    assert_eq!(
        crate::reproduccion::cerrar_el_parado(&mut s),
        None,
        "perdería por dónde iba"
    );
    s.cine.sin_apuntar = false;
    let titulo = crate::reproduccion::cerrar_el_parado(&mut s).expect("lo cierra");
    assert!(titulo.contains("Sintel") && s.viendo.is_none());
}

fn una_imagen() -> undaload_reproductor::Pista {
    undaload_reproductor::Pista {
        id: 1,
        tipo: undaload_reproductor::Tipo::Imagen,
        titulo: None,
        idioma: None,
        codec: None,
        perfil: None,
        flujo: None,
        canales: None,
        origen: None,
        puesta: true,
        segunda: false,
        forzada: false,
        para_sordos: false,
        para_ciegos: false,
        medida: None,
    }
}
