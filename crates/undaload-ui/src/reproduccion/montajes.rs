//! Los títulos de un disco, su menú, y los montajes que trae un archivo: la versión de cine y la del director.

use rune::{Key, KeyEvent};
use undaload_reproductor::{Montaje, Orden, TeclaMenu};

use super::Viendo;
use crate::menus::Linea;
use crate::state::State;

/// Con qué empieza lo que se elige en el menú.
const MONTAJE: &str = "montaje:";

/// Cómo se llama uno. De un disco, mpv da el número y lo que dura: «title: 1 (00:54:12.233)».
fn nombre(v: &Viendo, i: usize, m: &Montaje) -> String {
    if m.menu {
        return t!("Menú del disco").to_owned();
    }
    let de_disco = m
        .titulo
        .as_deref()
        .and_then(|t| t.strip_prefix("title: "))
        .and_then(|t| t.split_once(" ("));
    match (de_disco, &m.titulo) {
        (Some((numero, dura)), _) => {
            let dura = dura.trim_end_matches(')');
            let dura = dura.split_once('.').map_or(dura, |(d, _)| d);
            tf!("Título {numero} · {}", dura.trim_start_matches("00:"))
        }
        (None, Some(titulo)) => titulo.clone(),
        (None, None) if v.disco().is_some() => tf!("Título {}", i + 1),
        (None, None) => tf!("Montaje {}", i + 1),
    }
}

/// Para el menú del botón derecho, si hay entre qué elegir.
pub(super) fn lineas(v: &Viendo) -> Option<(&'static str, Vec<Linea>)> {
    if v.montajes.is_empty() {
        return None;
    }
    let suyos = v.montajes.iter().enumerate().map(|(i, m)| {
        let puesto = if m.menu {
            v.en_el_menu
        } else {
            v.montaje == Some(m.id) && !v.en_el_menu
        };
        Linea::nueva(format!("{MONTAJE}{}", m.id), nombre(v, i, m)).marcada(puesto)
    });
    let titulo = if v.disco().is_some() {
        t!("Títulos del disco")
    } else {
        t!("Montajes")
    };
    Some((titulo, suyos.collect()))
}

/// Pasa al que se ha elegido. Dice si era cosa suya.
pub(super) fn elegir(s: &mut State, elegido: &str) -> bool {
    let Some(id) = elegido.strip_prefix(MONTAJE).and_then(|n| n.parse().ok()) else {
        return false;
    };
    let Some(v) = &mut s.viendo else { return true };
    let Some(i) = v.montajes.iter().position(|m| m.id == id) else {
        return true;
    };
    let dicho = nombre(v, i, &v.montajes[i]);
    (v.montaje, v.acabado, v.tiempo) = (Some(id), false, 0.0);
    v.ordenar(Orden::Montaje(id));
    v.decir(dicho);
    true
}

/// En el menú del disco, las flechas y Retorno son suyas. Dice si la tecla lo era.
pub(super) fn tecla(v: &Viendo, ev: &KeyEvent) -> bool {
    if !v.en_el_menu {
        return false;
    }
    let que = match ev.key {
        Key::Up => TeclaMenu::Arriba,
        Key::Down => TeclaMenu::Abajo,
        Key::Left => TeclaMenu::Izquierda,
        Key::Right => TeclaMenu::Derecha,
        Key::Enter => TeclaMenu::Elegir,
        Key::Backspace => TeclaMenu::Volver,
        _ => return false,
    };
    v.ordenar(Orden::Menu(que));
    true
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn montaje(id: i64, titulo: &str) -> Montaje {
        Montaje {
            id,
            titulo: Some(titulo.into()),
            menu: titulo == "Disc Menu",
        }
    }

    #[test]
    fn se_llaman_como_los_llamaria_cualquiera_y_se_elige_el_que_toca() {
        let mut v = Viendo::nuevo(1, "aa", 0, Path::new("Peli.iso"));
        let ordenes = v.de_prueba();
        v.montajes = vec![
            montaje(0, "title: 1 (01:54:12.233)"),
            montaje(1, "title: 2 (00:03:05.000)"),
            montaje(2, "Disc Menu"),
        ];
        let nombres: Vec<_> = (v.montajes.iter().enumerate())
            .map(|(i, m)| nombre(&v, i, m))
            .collect();
        assert_eq!(
            nombres,
            ["Título 1 · 01:54:12", "Título 2 · 03:05", "Menú del disco"]
        );
        let mut s = State {
            viendo: Some(v),
            ..State::default()
        };
        assert!(elegir(&mut s, "montaje:1"));
        assert_eq!(ordenes.borrow().last(), Some(&Orden::Montaje(1)));
        assert!(!elegir(&mut s, "cine-pausa"));
    }

    #[test]
    fn las_flechas_son_del_menu_solo_mientras_se_ve() {
        let mut v = Viendo::nuevo(1, "aa", 0, Path::new("Peli.iso"));
        let ordenes = v.de_prueba();
        let abajo = KeyEvent {
            key: Key::Down,
            mods: Default::default(),
        };
        assert!(!tecla(&v, &abajo));
        v.en_el_menu = true;
        assert!(tecla(&v, &abajo));
        assert_eq!(*ordenes.borrow(), [Orden::Menu(TeclaMenu::Abajo)]);
    }
}
