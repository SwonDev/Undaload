//! El modelo tarda, contesta a trozos, se corta o está lleno. Lento no es caído, y nada de lo que se ha pedido se pierde.

use super::*;

const LA_NIEBLA: &str = r#"{"buscar":[{"titulo":"La Niebla","tipo":"pelicula"}],"bajar":true}"#;
const LAS_DOS: &str = r#"{"buscar":[{"titulo":"La Niebla","tipo":"pelicula"},{"titulo":"Marea Alta","tipo":"pelicula"}],"bajar":true}"#;

/// Da vueltas hasta que pase eso, y dice si ha pasado.
fn hasta(c: &mut Charla, segundos: u64, pasa: impl Fn(&Charla) -> bool) -> bool {
    let empieza = Instant::now();
    while empieza.elapsed() < Duration::from_secs(segundos) {
        c.vuelta();
        if pasa(c) {
            return true;
        }
    }
    false
}

fn sin_fallos(c: &Charla) {
    let fallo = c.s.mensajes.iter().find(|m| m.rol == Rol::Fallo);
    assert!(fallo.is_none(), "{}", c.leido(0));
}

/// Noventa segundos sin decir nada: se le espera, con el tiempo a la vista, y al llegar hace lo que se le pidió.
#[test]
fn al_que_tarda_se_le_espera() {
    let mut c = charla();
    c.modelo.asi(Mal::Lento, LA_NIEBLA);
    c.escribe("descárgame una de un pueblo tapado por la niebla");
    assert!(
        hasta(&mut c, 40, |c| crate::hueco::que_hace(&c.s).contains("0:2")),
        "se ve cuánto lleva"
    );
    assert!(hasta(&mut c, 40, |c| c.s.mensajes.iter().any(|m| m.tarda)));
    assert!(
        hasta(&mut c, 180, |c| c.puestas.len() == 1),
        "{}",
        c.leido(0)
    );
    sin_fallos(&c);
    assert!(!c.s.mensajes.iter().any(|m| m.tarda), "{}", c.leido(0));
}

/// A trozos muy lentos también llega.
#[test]
fn al_que_contesta_a_trozos_se_le_espera() {
    let mut c = charla();
    c.modelo.asi(Mal::ATrozos, LA_NIEBLA);
    c.escribe("descárgame La Niebla");
    assert!(
        hasta(&mut c, 180, |c| c.puestas.len() == 1),
        "{}",
        c.leido(0)
    );
    sin_fallos(&c);
}

/// Se corta a mitad: se repite solo. Si sigue, se dice, y al volver hace lo que quedaba.
#[test]
fn si_se_corta_se_repite_y_al_volver_sigue() {
    let mut c = charla();
    c.modelo.asi(Mal::Corta, LA_NIEBLA);
    c.escribe("descárgame una de un pueblo tapado por la niebla");
    let lo_dice = |c: &Charla| {
        c.s.mensajes
            .iter()
            .any(|m| m.tarda && m.texto.contains("Buscar"))
    };
    assert!(hasta(&mut c, 60, lo_dice), "{}", c.leido(0));
    assert!(c.puestas.is_empty());
    c.modelo.bien(LA_NIEBLA);
    assert!(
        hasta(&mut c, 90, |c| c.puestas.len() == 1),
        "{}",
        c.leido(0)
    );
    sin_fallos(&c);
}

/// Está lleno, y mientras se pide otra cosa: se hacen las dos.
#[test]
fn lleno_y_con_otra_cosa_pedida_se_hacen_las_dos() {
    let mut c = charla();
    c.modelo.asi(Mal::Lleno, LAS_DOS);
    c.modelo.lleva(3);
    c.escribe("descárgame una de un pueblo tapado por la niebla");
    let lo_dice = |c: &Charla| c.s.mensajes.iter().any(|m| m.tarda);
    assert!(hasta(&mut c, 60, lo_dice), "{}", c.leido(0));
    c.escribe("y otra de una marea muy alta");
    assert!(hasta(&mut c, 60, lo_dice), "{}", c.leido(0));
    c.modelo.bien(LAS_DOS);
    assert!(
        hasta(&mut c, 90, |c| c.puestas.len() == 2),
        "{:?} {}",
        c.puestas,
        c.leido(0)
    );
    sin_fallos(&c);
}

/// Dice cuántas lleva a la vez.
#[test]
fn si_dice_cuantas_lleva_se_dice() {
    let mut c = charla();
    c.modelo.como(Mal::Tarda);
    c.modelo.lleva(4);
    c.escribe("¿quién escribió el Quijote?");
    let lo_dice = |c: &Charla| {
        c.s.mensajes
            .iter()
            .any(|m| m.tarda && m.texto.contains("otras 3"))
    };
    assert!(hasta(&mut c, 60, lo_dice), "{}", c.leido(0));
}

/// Se para con dos sin hacer, y «Volver a preguntar» pide las dos.
#[test]
fn volver_a_preguntar_pide_todo_lo_que_quedaba() {
    let mut c = charla();
    c.modelo.como(Mal::Tarda);
    c.escribe("descárgame una de un pueblo tapado por la niebla");
    hasta(&mut c, 1, |_| false);
    c.escribe("y otra de una marea muy alta");
    hasta(&mut c, 1, |_| false);
    crate::unico::detener(&mut c.s);
    assert!(crate::hueco::a_medias(&c.s, 0), "{}", c.leido(0));
    c.modelo.bien(LAS_DOS);
    crate::hueco::volver_a_preguntar(&mut c.s, 0);
    assert!(
        hasta(&mut c, 90, |c| c.puestas.len() == 2),
        "{:?} {}",
        c.puestas,
        c.leido(0)
    );
}

/// «Busca La Niebla» se entiende: mientras llega el modelo se ve lo que hay en Buscar, dicho así, y sin descargar nada. Al llegar, manda él.
#[test]
fn mientras_llega_se_ve_lo_que_hay_en_buscar() {
    let mut c = charla();
    c.modelo.asi(
        Mal::Lento,
        r#"{"buscar":[{"titulo":"La Niebla","tipo":"pelicula"}],"bajar":false}"#,
    );
    c.escribe("busca La Niebla");
    let provisional = |c: &Charla| c.s.mensajes.iter().any(|m| m.tarda && con_tarjetas(m));
    assert!(hasta(&mut c, 40, provisional), "{}", c.leido(0));
    assert!(c.s.pensando && c.puestas.is_empty());
    let ya =
        |c: &Charla| !c.s.mensajes.iter().any(|m| m.tarda) && c.s.mensajes.iter().any(con_tarjetas);
    assert!(hasta(&mut c, 180, ya), "{}", c.leido(0));
    assert!(c.puestas.is_empty(), "{:?}", c.puestas);
    sin_fallos(&c);
}
