//! El panel de la barra de menús: `--window barra`.

use undaload_engines::EstadoDescarga;

use crate::bandeja::Quitar;
use crate::bandeja::panel::{Cual, de_muestra};
use crate::state::{State, Tono};

fn panel(s: &mut State) {
    s.aviso = None;
    s.dialogo = None;
    de_muestra(s, Cual::Gestor);
}

pub fn vacia(s: &mut State) {
    panel(s);
}

/// Tres a medias, algo terminado y música.
pub fn tres(s: &mut State) {
    super::musica::barra(s);
    super::descargas(s);
    s.transferencias
        .retain(|t| ["a1", "a2", "a3", "a4"].contains(&t.infohash.as_str()));
    s.registro.clear();
    s.bandeja.terminadas = vec!["a4".to_owned()];
    panel(s);
}

pub fn treinta(s: &mut State) {
    super::descargas(s);
    s.registro.clear();
    let base = s.transferencias[0].clone();
    s.transferencias = (0..30)
        .map(|i| {
            let mut t = base.clone();
            t.infohash = format!("t{i:02}");
            t.nombre = format!("Cine mudo restaurado, volumen {} (1920) 1080p", i + 1);
            t.progreso = f64::from(i * 37 % 100);
            if i % 5 == 4 {
                t.estado = EstadoDescarga::Pausada;
                t.velocidad = None;
                t.restante = None;
            }
            t
        })
        .collect();
    panel(s);
}

pub fn quitar(s: &mut State) {
    tres(s);
    s.bandeja.por_quitar = Some(Quitar::Una("a2".to_owned()));
}

pub fn con_aviso(s: &mut State) {
    tres(s);
    s.preferencias.tema = "auto".to_owned();
    s.bandeja.enlace = rune::TextEdit::new("magnet:?xt=urn:btih:0123456789abcdef");
    s.bandeja.al_acabar = crate::al_acabar::AlAcabar::Salir;
    s.avisar(
        Tono::Mal(crate::errores::Sujeto::LaApp),
        "Ahí no hay ningún enlace que se pueda descargar",
    );
}

pub fn senal(s: &mut State) {
    super::descargas(s);
    s.aviso = None;
    de_muestra(s, Cual::Senal { se_ve: true });
}

pub fn senal_oculta(s: &mut State) {
    senal(s);
    s.bandeja.panel = None;
    de_muestra(s, Cual::Senal { se_ve: false });
}
