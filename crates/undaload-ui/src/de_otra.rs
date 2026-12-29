//! Los datos de este Mac son de otra copia de Undaload. Se dice y se ofrece abrirla. Esta no lee ni escribe nada: ni
//! datos, ni cuentas, ni red.

use std::path::Path;

use rune::{App, Tx};
use undaload_actualizar::ajena::Otra;

use crate::errores::Sujeto;
use crate::percances::{Percance, Toca, ajenos};
use crate::runtime;
use crate::state::{State, Tono};

/// De quién son los datos, si no son de esta.
fn la_otra() -> Option<Otra> {
    Otra::de(&runtime::carpeta_de_datos()?)
}

/// La ventana que lo dice, si toca. Va antes que cualquier otra cosa de la app.
#[must_use]
pub fn app() -> Option<App<State>> {
    la_otra()?;
    crate::idioma::empezar(crate::idioma::del_mac());
    // Como en las capturas: sin disco, motores ni red.
    let app = App::new(crate::spec(contado, runtime::conectar));
    Some(
        crate::con_ventana(app)
            .on_close(|_, tx| tx.quit())
            .on_placement(|_, _, _| false)
            .on_focus(|s, activa, _| s.oceano.en_foco.set(activa)),
    )
}

fn contado() -> State {
    let mut s = State::default();
    let otra = la_otra();
    s.percances
        .push(percance(otra.as_ref().and_then(Otra::app)));
    s
}

pub(crate) fn percance(app: Option<&Path>) -> Percance {
    match app.and_then(Path::parent) {
        Some(carpeta) => {
            // Con el nombre que le da el Finder.
            let carpeta = if carpeta == Path::new("/Applications") {
                t!("Aplicaciones").to_owned()
            } else {
                carpeta.display().to_string()
            };
            let suya = tf!("Son de la copia que tienes en {carpeta}.");
            ajenos(&suya, Toca::AbrirLaOtra)
        }
        None => ajenos(
            t!(
                "Son de otra copia que ya no encuentro: siguen enteros y se abren volviendo a ponerla en Aplicaciones."
            ),
            Toca::Salir,
        ),
    }
}

pub(crate) fn abrir(s: &mut State, tx: &mut Tx) {
    match la_otra().map(|otra| otra.abrir()) {
        Some(Ok(())) => tx.quit(),
        _ => s.avisar(
            Tono::Mal(Sujeto::llamado(t!("Undaload"))),
            t!("macOS no ha podido abrirla. Ábrela tú desde el Finder"),
        ),
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::percances::Salida;

    /// Lo que se ve dice de quién son los datos, no deja quitarlo de delante y no ha abierto ninguno.
    #[test]
    fn con_los_datos_de_otra_se_dice_y_no_se_abren() {
        let mut s = State::default();
        let suya = Path::new("/Applications/Undaload.app");
        s.percances.push(percance(Some(suya)));
        assert!(crate::percances::ensenar(&mut s));
        assert!(s.percances[0].texto.contains("en Aplicaciones."));
        assert_eq!(s.percances[0].salida, Salida::Ajenos(Toca::AbrirLaOtra));
        // Lo de buscar versiones no es para datos de otra copia.
        let como_estaba = s.percances[0].clone();
        s.al_dia.estado = Some(undaload_actualizar::Estado::Lista("9.0.0".into()));
        assert!(!crate::percances::contar_la_busqueda(&mut s));
        assert_eq!(s.percances[0], como_estaba);
        assert!(s.entorno.junto_a_ajustes("undaload.db").is_none());
        assert_eq!(percance(None).salida, Salida::Ajenos(Toca::Salir));
        let en_otra = percance(Some(Path::new("/Users/ana/Programas/Undaload.app")));
        assert!(en_otra.texto.contains("/Users/ana/Programas."));
    }

    /// De otra copia o de una versión posterior, se cuenta igual: cambia de quién son y lo que se puede hacer.
    #[test]
    fn sean_de_quien_sean_se_dice_lo_mismo() {
        let mut s = State::default();
        crate::percances::de_una_posterior(&mut s);
        let posterior = s.percances.remove(0);
        let fin = |p: &Percance| p.texto.split_once(". ").map(|(_, fin)| fin.to_owned());
        assert!(fin(&posterior).is_some());
        for otra in [
            percance(Some(Path::new("/Applications/Undaload.app"))),
            percance(None),
        ] {
            assert_eq!(otra.titulo, posterior.titulo);
            assert_eq!(fin(&otra), fin(&posterior));
        }
    }
}
