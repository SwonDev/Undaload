//! Han abierto la app mientras se cambia por la versión nueva, o mientras otra tarda en cerrarse. Los datos los tiene quien está
//! acabando: esta ventana lo dice, no lee ni escribe ninguno y, en cuanto acaba, da paso a la app que haya puesta.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rune::{App, Tx};
use serde::{Deserialize, Serialize};

use crate::percances::{Percance, Salida};
use crate::reloj::Reloj;
use crate::state::State;

/// Lo que se espera sin decir nada. Lo normal es que acabe antes, y una ventana que sale y se va parecería un fallo.
const SIN_DECIR: Duration = Duration::from_secs(2);
/// Cada cuánto se mira si ha acabado.
const RONDA: Duration = Duration::from_millis(200);
/// Lo que se espera antes de dejar de esperar. Cambiarla en un disco lento lleva un minuto o dos.
const TARDA: Duration = Duration::from_secs(3 * 60);

/// A qué se espera.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Que {
    /// Se está cambiando la versión.
    SePone,
    /// Otra se está cerrando.
    SeCierra,
    /// Cualquiera de las dos, pasado un buen rato y con los datos aún cogidos.
    Tarda,
}

/// Lo que hace falta para esperar y dar paso.
#[derive(Debug)]
pub(crate) struct Poniendose {
    app: Option<PathBuf>,
    desde: Instant,
    cada: Duration,
    /// Ya se ha dicho que tarda.
    dicho: bool,
    /// Dónde se dejan los enlaces y archivos que llegan mientras.
    por_abrir: Option<PathBuf>,
    sigue: fn() -> bool,
    /// Deja de esperar a quien la pone. Dice si se ha podido apuntar.
    olvidar: fn() -> bool,
    abrir: fn(&Path) -> Result<(), String>,
    salir: fn(&mut Tx),
}

fn olvidar() -> bool {
    crate::al_dia::sitio().is_some_and(|s| undaload_actualizar::no_esperar_mas(&s))
}

fn se_pone() -> bool {
    crate::al_dia::sitio().is_some_and(|s| undaload_actualizar::se_esta_poniendo(&s))
}

fn sigue() -> bool {
    let datos = crate::runtime::carpeta_de_datos();
    datos.is_some_and(|d| undaload_sistema::unico::se_van_a_dejar(&d)) || se_pone()
}

/// ¿Se está cambiando la versión, y a los dos segundos sigue? Lo que se ponga saldrá con ventana, que es lo que ha pedido quien
/// ha abierto la app.
#[must_use]
pub fn toca() -> bool {
    if !se_pone() {
        return false;
    }
    if let Some(sitio) = crate::al_dia::sitio() {
        undaload_actualizar::la_quieren_ver(&sitio);
    }
    let desde = Instant::now();
    while desde.elapsed() < SIN_DECIR {
        std::thread::sleep(RONDA);
        if !sigue() {
            return false;
        }
    }
    true
}

/// La ventana que lo dice.
#[must_use]
pub fn app() -> App<State> {
    crate::idioma::empezar(crate::idioma::del_mac());
    // Como en las capturas: sin disco, motores ni red.
    let app = App::new(crate::spec(contado, crate::runtime::conectar));
    let app = crate::con_ventana(app)
        .on_open_url(|s, url, _| guardar(s, [Cosa::Enlace(url.to_owned())]))
        .on_open_files(|s, rutas, _| guardar(s, rutas.iter().cloned().map(Cosa::Archivo)))
        .on_close(|_, tx| tx.quit())
        .on_placement(|_, _, _| false)
        .on_focus(|s, activa, _| s.oceano.en_foco.set(activa));
    let asa = app.handle();
    std::thread::spawn(move || {
        vigilar(sigue, TARDA, || {
            asa.update(|s, tx| {
                latir(s, tx);
            });
        });
    });
    app
}

/// Avisa al acabar, y pasado el tope en cada ronda. Va aparte de la ventana: escondida, tapada o en el Dock, macOS le frena los
/// relojes, y ni dar paso a la nueva ni dejar de esperar pueden depender de ellos.
fn vigilar(sigue: impl Fn() -> bool, tope: Duration, mut avisar: impl FnMut()) {
    let desde = Instant::now();
    while sigue() {
        if desde.elapsed() >= tope {
            avisar();
        }
        std::thread::sleep(RONDA);
    }
    avisar();
}

/// Algo que se ha abierto con la app mientras se esperaba.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Cosa {
    Enlace(String),
    Archivo(PathBuf),
}

/// Junto a quien tiene los datos: lo suelto en su carpeta se copia y se repone al cambiar de versión.
const POR_ABRIR: &str = "en-uso/por-abrir.json";

fn leer(ruta: &Path) -> Vec<Cosa> {
    let leido = std::fs::read(ruta).unwrap_or_default();
    serde_json::from_slice(&leido).unwrap_or_default()
}

/// Lo que se abre con la app mientras se espera va al disco: así no se pierde al cerrar esta ventana, ni si la que se abre
/// después tiene que dar paso a otra.
fn guardar(s: &State, cosas: impl IntoIterator<Item = Cosa>) {
    let Some(ruta) = s.poniendose.as_ref().and_then(|p| p.por_abrir.as_deref()) else {
        return;
    };
    let mut todas = leer(ruta);
    todas.extend(cosas);
    let guardadas = match serde_json::to_vec(&todas) {
        Ok(datos) => undaload_engines::guardado::guardar(ruta, &datos),
        Err(e) => Err(e.into()),
    };
    if let Err(e) = guardadas {
        undaload_sistema::diario::anotar("abrir", e);
    }
}

/// Abre lo que llegó mientras se esperaba, una sola vez. Va con los datos ya abiertos.
pub(crate) fn recoger(s: &mut State, tx: &mut Tx) {
    let Some(ruta) = s.entorno.junto_a_ajustes(POR_ABRIR) else {
        return;
    };
    let cosas = leer(&ruta);
    if cosas.is_empty() {
        return;
    }
    if let Err(e) = std::fs::remove_file(&ruta) {
        undaload_sistema::diario::anotar("abrir", e);
    }
    crate::sistema::abrir_ventana();
    let mut archivos = Vec::new();
    for cosa in cosas {
        match cosa {
            Cosa::Enlace(url) => crate::runtime::abrir_enlace(s, &url),
            Cosa::Archivo(ruta) => archivos.push(ruta),
        }
    }
    if !archivos.is_empty() {
        crate::llegar::abrir::del_finder(s, &archivos, tx);
    }
}

fn contado() -> State {
    let mut s = State::default();
    s.percances.push(percance(if se_pone() {
        Que::SePone
    } else {
        Que::SeCierra
    }));
    s.poniendose = Some(Poniendose {
        app: crate::al_dia::sitio().and_then(|s| s.app),
        desde: Instant::now(),
        cada: RONDA,
        dicho: false,
        por_abrir: crate::runtime::carpeta_de_datos().map(|d| d.join(POR_ABRIR)),
        sigue,
        olvidar,
        abrir: undaload_actualizar::abrir_al_terminar,
        salir: Tx::quit,
    });
    s
}

pub(crate) fn percance(que: Que) -> Percance {
    let (titulo, texto, salida) = match que {
        Que::SePone => (
            t!("Se está poniendo al día"),
            t!("En cuanto acabe se abre sola, con todo como lo dejaste."),
            Salida::Esperar,
        ),
        Que::SeCierra => (
            t!("Undaload se está cerrando"),
            t!("Está guardando lo último que hiciste. En cuanto acabe se abre otra vez sola."),
            Salida::Esperar,
        ),
        Que::Tarda => (
            t!("Está tardando más de lo normal"),
            t!(
                "Si esperas, se abre sola cuando acabe. También puedes salir: lo que está haciendo sigue, y podrás abrirla más tarde."
            ),
            Salida::Salir,
        ),
    };
    Percance {
        titulo,
        texto: texto.to_owned(),
        copia: None,
        salida,
    }
}

/// Cambia lo que se está contando.
fn contar(s: &mut State, que: Percance) {
    crate::percances::cerrar(s);
    s.percances.push(que);
    crate::percances::ensenar(s);
}

/// Una vuelta: al acabar, abre la app y se va. Nada si no es esta ventana.
///
/// Pasado el tope se deja de esperar a quien pone la nueva, pase lo que pase: la app se abre como siempre, y si alguien tuviera los
/// datos lo diría el cerrojo. Solo entonces se sigue esperando, diciéndolo y pudiendo salir.
pub(crate) fn latir(s: &mut State, tx: &mut Tx) -> Option<bool> {
    let p = s.poniendose.as_mut()?;
    let vence = !p.dicho && p.desde.elapsed() >= TARDA;
    p.dicho |= vence;
    if (p.sigue)() && !(vence && (p.olvidar)() && !(p.sigue)()) {
        Reloj::Poniendose.en(tx, p.cada);
        if vence {
            contar(s, percance(Que::Tarda));
            return Some(true);
        }
        return Some(crate::percances::ensenar(s));
    }
    // Este proceso es de la versión de antes: macOS la abriría a ella, y no a la nueva, si no termina primero. Quien la abre lo
    // hace cuando este ya no está, y no puede decir que no la encuentra: se mira antes.
    let puesta = p.app.as_deref();
    let puesta = puesta.filter(|app| app.join("Contents/Info.plist").is_file());
    if puesta.is_some_and(|app| (p.abrir)(app).is_ok()) {
        (p.salir)(tx);
        s.poniendose = None;
    } else {
        s.poniendose = None;
        contar(
            s,
            Percance {
                titulo: t!("Ya puedes abrirla"),
                texto: t!("macOS no ha podido abrirla. Ábrela tú desde el Finder").to_owned(),
                copia: None,
                salida: Salida::Salir,
            },
        );
    }
    Some(true)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::state::Dialogo;

    /// Con una app que está de verdad en su sitio. Salir y volver a mirar se notan en `Tx`: las dos piden una vuelta ya.
    type Abrir = fn(&Path) -> Result<(), String>;

    fn con(nombre: &str, sigue: fn() -> bool, abrir: Abrir) -> State {
        let base =
            std::env::temp_dir().join(format!("undaload-pone-{nombre}-{}", std::process::id()));
        let app = base.join("Undaload.app");
        std::fs::create_dir_all(app.join("Contents")).expect("carpeta");
        std::fs::write(app.join("Contents/Info.plist"), "").expect("ficha");
        let mut s = State::default();
        s.percances.push(percance(Que::SePone));
        s.poniendose = Some(Poniendose {
            app: Some(app),
            desde: Instant::now(),
            cada: Duration::ZERO,
            dicho: false,
            por_abrir: Some(base.join(POR_ABRIR)),
            sigue,
            olvidar: || true,
            abrir,
            salir: |tx| tx.wake_after(Duration::ZERO),
        });
        s
    }

    fn una_vuelta(s: &mut State) -> (Option<bool>, bool) {
        let mut tx = Tx::default();
        let cambio = latir(s, &mut tx);
        (cambio, tx.has_immediate_wake_at(0.0, 0))
    }

    /// Mientras dura se ve lo que pasa, se vuelve a mirar y no se abre nada; al acabar, da paso y se va.
    #[test]
    fn mientras_se_pone_se_dice_y_al_acabar_se_abre() {
        let mut s = con("sigue", || true, |_| panic!("aún no ha acabado"));
        assert_eq!(una_vuelta(&mut s), (Some(true), true));
        assert!(matches!(s.dialogo, Some(Dialogo::Percance)));
        assert_eq!(s.percances[0].salida, Salida::Esperar);
        assert_eq!(una_vuelta(&mut s), (Some(false), true), "deja de mirar");
        assert!(s.entorno.junto_a_ajustes("undaload.db").is_none());

        let mut s = con(
            "acaba",
            || false,
            |app| {
                assert!(app.ends_with("Undaload.app"));
                Ok(())
            },
        );
        assert_eq!(una_vuelta(&mut s), (Some(true), true), "no se va");
        assert_eq!(una_vuelta(&mut s), (None, false));
    }

    /// Atascado, se dice y se puede salir; y si al final acaba, se abre igual.
    #[test]
    fn si_tarda_mucho_se_puede_salir() {
        let mut s = con("tarda", || true, |_| Ok(()));
        let _ = una_vuelta(&mut s);
        s.poniendose.as_mut().expect("espera").desde = Instant::now()
            .checked_sub(TARDA)
            .expect("lleva encendido más de tres minutos");
        assert_eq!(una_vuelta(&mut s), (Some(true), true));
        assert_eq!(s.percances, [percance(Que::Tarda)]);
        assert_eq!(s.percances[0].salida, Salida::Salir);
        assert_eq!(una_vuelta(&mut s), (Some(false), true), "se dice una vez");
        s.poniendose.as_mut().expect("espera").sigue = || false;
        assert_eq!(una_vuelta(&mut s), (Some(true), true));
        assert!(s.poniendose.is_none());
    }

    /// Quien la ponía no acaba nunca, pero los datos no los tiene nadie: se le deja de esperar y se abre como siempre.
    #[test]
    fn pasado_el_tope_se_abre_aunque_siga_ahi() {
        use std::sync::atomic::{AtomicBool, Ordering};
        static SIGUE: AtomicBool = AtomicBool::new(true);
        let mut s = con("tope", || SIGUE.load(Ordering::Relaxed), |_| Ok(()));
        let p = s.poniendose.as_mut().expect("espera");
        p.olvidar = || {
            SIGUE.store(false, Ordering::Relaxed);
            true
        };
        let _ = una_vuelta(&mut s);
        s.poniendose.as_mut().expect("espera").desde = Instant::now()
            .checked_sub(TARDA)
            .expect("lleva encendido más de tres minutos");
        assert_eq!(una_vuelta(&mut s), (Some(true), true));
        assert!(s.poniendose.is_none(), "sigue esperando");
    }

    /// Lanzar a quien la abre siempre sale bien: que la app siga ahí se mira antes.
    #[test]
    fn si_la_app_ya_no_esta_se_dice() {
        let mut s = con("no-esta", || false, |_| panic!("no hay nada que abrir"));
        let app = s.poniendose.as_ref().and_then(|p| p.app.clone());
        std::fs::remove_dir_all(app.expect("la hay")).expect("fuera");
        assert_eq!(una_vuelta(&mut s), (Some(true), false));
        assert!(matches!(s.dialogo, Some(Dialogo::Percance)));
        assert_eq!(s.percances.len(), 1);
        assert_eq!(s.percances[0].salida, Salida::Salir);
    }

    /// Con la ventana en el Dock no late nada en ella: el tope llega igual, y da paso.
    #[test]
    fn el_tope_no_depende_del_reloj_de_la_ventana() {
        use std::sync::atomic::{AtomicBool, Ordering};
        static SIGUE: AtomicBool = AtomicBool::new(true);
        let espera = || SIGUE.load(Ordering::Relaxed);
        let mut s = con("dock", espera, |_| Ok(()));
        let p = s.poniendose.as_mut().expect("espera");
        p.olvidar = || {
            SIGUE.store(false, Ordering::Relaxed);
            true
        };
        p.desde = Instant::now()
            .checked_sub(TARDA)
            .expect("lleva encendido más de tres minutos");
        // Nadie da una vuelta a la ventana: solo la mueve quien vigila.
        let (mut avisos, empieza) = (0, Instant::now());
        vigilar(espera, Duration::from_millis(500), || {
            assert!(avisos > 0 || empieza.elapsed() >= Duration::from_millis(500));
            avisos += 1;
            let _ = latir(&mut s, &mut Tx::default());
        });
        assert!(s.poniendose.is_none(), "sigue esperando");
        assert_eq!(avisos, 2, "el del tope y el de acabar");
    }

    /// Lo que llega mientras se espera se abre después, aunque esta ventana se cierre y en medio se abra otra vez.
    #[test]
    fn lo_que_llega_mientras_se_abre_despues() {
        let base = std::env::temp_dir().join(format!("undaload-llega-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let datos = base.join("datos");
        let magnet = format!("magnet:?xt=urn:btih:{}", "a".repeat(40));
        let (uno, otro) = (Cosa::Enlace(magnet.clone()), base.join("faro.torrent"));
        for cosa in [uno, Cosa::Archivo(otro.clone())] {
            let mut s = con("llega", || true, |_| Ok(()));
            s.poniendose.as_mut().expect("espera").por_abrir = Some(datos.join(POR_ABRIR));
            guardar(&s, [cosa]);
        }
        let ruta = datos.join(POR_ABRIR);
        assert_eq!(
            leer(&ruta),
            [Cosa::Enlace(magnet.clone()), Cosa::Archivo(otro)]
        );

        let entorno = crate::runtime::Entorno::en(&datos, &base.join("bajadas")).expect("entorno");
        let mut s = State {
            entorno,
            ..State::default()
        };
        // Solo el enlace: qué se hace con cada archivo lo prueban los suyos.
        let solo = serde_json::to_vec(&[Cosa::Enlace(magnet.clone())]).expect("se escribe");
        std::fs::write(&ruta, solo).expect("en su sitio");
        recoger(&mut s, &mut Tx::default());
        let Some(Dialogo::Anadir { texto, .. }) = &s.dialogo else {
            panic!("no pregunta por él");
        };
        assert!(texto.text.contains(&"a".repeat(40)));
        assert!(!ruta.exists(), "saldría cada vez que se abre");
        s.dialogo = None;
        recoger(&mut s, &mut Tx::default());
        assert!(s.dialogo.is_none(), "una sola vez");
        drop(s);
        let _ = std::fs::remove_dir_all(base);
    }
}
