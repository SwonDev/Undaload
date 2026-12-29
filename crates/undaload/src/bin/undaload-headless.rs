//! La misma interfaz sin ventana, sin datos del usuario y sin red, para capturas:
//!
//! ```sh
//! cargo run -p undaload --bin undaload-headless -- --snap a.png --scene resultados --theme dark
//! ```
//!
//! Nunca abre una ventana: si lo que se le pide la necesita, o no lo entiende, dice por qué y sale con un 2.

#![forbid(unsafe_code)]

use undaload_encierro as _;

/// Por qué no se arranca. `sin_ventana` es lo que Rune entiende de lo que se pide, y `de_mas`, lo que no conoce.
fn por_que_no(sin_ventana: bool, de_mas: &[String]) -> Option<String> {
    if let Some(raro) = de_mas.first() {
        return Some(format!("no conozco «{raro}»; --help dice lo que hay"));
    }
    (!sin_ventana).then(|| {
        "solo hace capturas, y eso abriría una ventana: pide --snap, --tree, --video o --list-scenes, o \
         --inspect-socket con --realtime"
            .to_owned()
    })
}

fn main() {
    // Con él se prueba el reproductor sin la app delante. No va en el paquete.
    if let Some(codigo) = undaload_reproductor::atender() {
        std::process::exit(codigo);
    }
    if let Some(codigo) = undaload_taller::atender() {
        std::process::exit(codigo);
    }
    // Sin las herramientas de captura Rune no conoce `--snap` y abriría una ventana de verdad.
    if !cfg!(any(debug_assertions, feature = "visor")) {
        eprintln!("undaload-headless: compílalo con `--features visor` para usarlo en --release");
        std::process::exit(2);
    }
    if let Some(motivo) = por_que_no(rune::is_headless(), rune::extra_args()) {
        eprintln!("undaload-headless: {motivo}");
        std::process::exit(2);
    }
    // El navegador es otra app, con sus propias escenas.
    if std::env::var_os("UNDALOAD_NAVEGADOR").is_some() {
        undaload_ui::navegador::app_del_visor().run();
    } else {
        undaload_ui::app_del_visor().run();
    }
}

#[cfg(test)]
mod tests {
    use super::por_que_no;

    #[test]
    fn solo_arranca_lo_que_no_abre_ventana() {
        assert_eq!(por_que_no(true, &[]), None);
        assert!(por_que_no(false, &[]).is_some_and(|m| m.contains("ventana")));
        // Con algo que no se conoce tampoco, aunque lo demás esté bien: puede ser una opción mal escrita.
        let raro = ["--sacene".to_owned()];
        assert!(por_que_no(true, &raro).is_some_and(|m| m.contains("--sacene")));
    }
}
