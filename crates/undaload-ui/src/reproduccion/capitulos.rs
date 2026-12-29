//! Moverse por un vídeo sabiendo adónde se va: de capítulo en capítulo, o a un minuto escrito.

use rune::{TextEdit, Tx};
use undaload_reproductor::Capitulo;

use super::{Fase, Viendo, ir_a};
use crate::formato;
use crate::state::State;

/// Hacia atrás, con esto ya pasado se va al principio del mismo y no al de antes.
const EMPEZADO: f64 = 3.0;
/// El campo en el que se escribe el minuto.
pub const CAMPO: &str = "ir-a-minuto";

/// Por cuál va, contando desde cero. Con uno solo no hay por dónde moverse.
pub fn actual(v: &Viendo) -> Option<usize> {
    en(&v.capitulos, v.ahora())
}

/// En cuál cae un segundo.
pub fn en(capitulos: &[Capitulo], segundo: f64) -> Option<usize> {
    (capitulos.len() > 1).then(|| {
        capitulos
            .partition_point(|c| c.desde <= segundo + 0.05)
            .saturating_sub(1)
    })
}

/// El segundo en el que acaba el capítulo por el que va.
pub(crate) fn acaba(v: &Viendo) -> Option<f64> {
    let siguiente = v.capitulos.get(actual(v)? + 1).map(|c| c.desde);
    siguiente.or(v.duracion.map(|d| d - 0.1))
}

/// Cómo se llama, o qué número es si no lo dice.
pub fn nombre(v: &Viendo, i: usize) -> String {
    let suyo = v.capitulos.get(i).and_then(|c| c.titulo.as_deref());
    suyo.filter(|t| !sin_decir_nada(t))
        .map_or_else(|| tf!("Capítulo {}", i + 1), str::to_owned)
}

/// «Chapter 03», que es lo que ponen los programas cuando nadie les ha puesto nombre.
fn sin_decir_nada(titulo: &str) -> bool {
    let llano = formato::llano(titulo);
    let resto = ["chapter", "capitulo", "kapitel", "chapitre"]
        .iter()
        .find_map(|p| llano.strip_prefix(p));
    resto.is_some_and(|r| r.trim().chars().all(|c| c.is_ascii_digit()))
}

/// Va al de detrás o al de delante. Hacia atrás, primero al principio de este.
pub fn saltar(s: &mut State, paso: isize) {
    let Some(v) = &s.viendo else { return };
    let Some(i) = actual(v) else { return };
    let empezado = paso < 0 && v.ahora() - v.capitulos[i].desde > EMPEZADO;
    let a = if empezado {
        i
    } else {
        i.saturating_add_signed(paso)
    };
    let Some(desde) = v.capitulos.get(a).map(|c| c.desde) else {
        return;
    };
    let dicho = nombre(v, a);
    ir_a(s, desde, true);
    if let Some(v) = s.viendo.as_mut().filter(|v| !v.de_audio) {
        v.decir(dicho);
    }
}

/// Enseña el campo para escribir a qué minuto se quiere ir.
pub fn pedir_minuto(s: &mut State, tx: &mut Tx) {
    if s.viendo
        .as_ref()
        .is_none_or(|v| v.fase != Fase::Abierto || v.duracion.is_none())
    {
        return;
    }
    s.cine.minuto = Some(TextEdit::new(""));
    tx.focus_when_shown(CAMPO, true);
}

/// Va a lo escrito. Si no se entiende, el campo se queda.
pub fn ir_al_minuto(s: &mut State) {
    let Some(campo) = &s.cine.minuto else { return };
    if campo.text.trim().is_empty() {
        s.cine.minuto = None;
        return;
    }
    let dura = s.viendo.as_ref().and_then(|v| v.duracion).unwrap_or(0.0);
    if let Some(segundo) = leer(&campo.text).filter(|t| *t <= dura) {
        s.cine.minuto = None;
        ir_a(s, segundo, true);
    }
}

/// Lo escrito se entiende y cae dentro. Vacío aún no es un error.
pub fn vale(s: &State) -> bool {
    let Some(campo) = &s.cine.minuto else {
        return true;
    };
    let dura = s.viendo.as_ref().and_then(|v| v.duracion).unwrap_or(0.0);
    campo.text.trim().is_empty() || leer(&campo.text).is_some_and(|t| t <= dura)
}

/// «12» es el minuto 12; «12:30» y «1:02:30» también se entienden, con dos puntos, punto o espacio.
fn leer(texto: &str) -> Option<f64> {
    let partes = texto
        .trim()
        .split([':', '.', ' ', '\''])
        .filter(|p| !p.is_empty())
        .map(|p| p.parse::<u32>().ok().map(f64::from))
        .collect::<Option<Vec<_>>>()?;
    match partes[..] {
        [m] => Some(m * 60.0),
        [m, s] if s < 60.0 => Some(m * 60.0 + s),
        [h, m, s] if m < 60.0 && s < 60.0 => Some(h * 3_600.0 + m * 60.0 + s),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use undaload_reproductor::Orden;

    use super::*;

    fn con_capitulos() -> State {
        let mut s = State::default();
        let mut v = Viendo::nuevo(7, "aa", 0, Path::new("Sintel.mkv"));
        v.mostrar(20.0, 90.0, 0.5);
        v.capitulos = [("Chapter 01", 0.0), ("El pueblo", 12.0), ("Créditos", 70.0)]
            .map(|(titulo, desde)| Capitulo {
                titulo: Some(titulo.into()),
                desde,
            })
            .to_vec();
        s.viendo = Some(v);
        s
    }

    #[test]
    fn se_salta_de_uno_a_otro_y_atras_primero_al_principio() {
        let mut s = con_capitulos();
        let donde = |s: &State| s.viendo.as_ref().expect("abierto").ahora();
        saltar(&mut s, -1);
        assert_eq!(
            donde(&s),
            12.0,
            "llevaba ocho segundos: al principio de este"
        );
        saltar(&mut s, -1);
        assert_eq!(donde(&s), 0.0);
        saltar(&mut s, 1);
        saltar(&mut s, 1);
        assert_eq!(donde(&s), 70.0);
        saltar(&mut s, 1);
        assert_eq!(donde(&s), 70.0, "tras el último no hay otro");
        let v = s.viendo.as_ref().expect("abierto");
        assert_eq!(v.letrero(), Some("Créditos"));
        assert_eq!(nombre(v, 0), "Capítulo 1", "«Chapter 01» no dice nada");
    }

    #[test]
    fn el_minuto_se_escribe_de_cualquier_forma() {
        for (texto, segundo) in [
            ("12", Some(720.0)),
            (" 1:30 ", Some(90.0)),
            ("1.02.03", Some(3_723.0)),
            ("0:75", None),
            ("dos", None),
            ("", None),
            ("1:2:3:4", None),
        ] {
            assert_eq!(leer(texto), segundo, "{texto:?}");
        }
    }

    #[test]
    fn lo_que_no_cabe_no_cierra_el_campo() {
        let mut s = con_capitulos();
        let ordenes = s.viendo.as_mut().expect("abierto").de_prueba();
        s.cine.minuto = Some(TextEdit::new("40"));
        assert!(!vale(&s));
        ir_al_minuto(&mut s);
        assert!(s.cine.minuto.is_some() && ordenes.borrow().is_empty());
        s.cine.minuto = Some(TextEdit::new("1:10"));
        ir_al_minuto(&mut s);
        assert!(s.cine.minuto.is_none());
        assert_eq!(
            ordenes.borrow().last(),
            Some(&Orden::Ir {
                segundo: 70.0,
                exacto: true
            })
        );
    }
}
