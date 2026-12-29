//! Las teclas de lo que se lee y de lo que suena. En cada sitio hay una tabla: de ella salen lo que hace cada tecla y
//! lo que cuenta la ayuda, para que no digan cosas distintas. Las del vídeo, que se pueden cambiar, van en `mandos.rs`.

use rune::{Key, KeyEvent, Tx};

use crate::llegar::atajos;
use crate::reproduccion::mandos::{es_signo, letra};
use crate::state::State;

/// Una tecla y lo que hace en un `V`.
pub(crate) struct Tecla<V> {
    /// Como se lee en un Mac: `T`, `⇧T`, `⌘F`. Con Mayúsculas y sin una suya, vale la de sin ellas.
    tecla: &'static str,
    /// Lo que se cuenta en la ayuda; las seguidas que dicen lo mismo salen juntas. Vacío, no sale.
    que: &'static str,
    hacer: fn(&mut V, &mut State, &mut Tx),
    /// Si no se cumple, la tecla no es suya.
    si: fn(&V, &Tx) -> bool,
}

pub(crate) const fn tecla<V>(
    tecla: &'static str,
    que: &'static str,
    hacer: fn(&mut V, &mut State, &mut Tx),
) -> Tecla<V> {
    Tecla {
        tecla,
        que,
        hacer,
        si: |_, _| true,
    }
}

impl<V> Tecla<V> {
    pub(crate) const fn si(mut self, si: fn(&V, &Tx) -> bool) -> Self {
        self.si = si;
        self
    }
}

/// Lo pulsado, como se escribe en las tablas, y si iba con Mayúsculas.
fn escrita(ev: &KeyEvent) -> Option<(String, bool)> {
    let una = match &ev.key {
        Key::Command(c) => format!("⌘{}", c.to_uppercase()),
        Key::Home => "↖".to_owned(),
        Key::End => "↘".to_owned(),
        Key::Enter => "↩".to_owned(),
        _ => letra(ev)?.to_uppercase(),
    };
    // Un signo ya lleva dentro sus Mayúsculas.
    let con_mayusculas = ev.mods.shift && !es_signo(&una);
    Some((una, con_mayusculas))
}

/// Hace lo de esa tecla. Dice si era de alguna de la tabla.
pub(crate) fn hacer<V>(
    tabla: &[Tecla<V>],
    v: &mut V,
    s: &mut State,
    ev: &KeyEvent,
    tx: &mut Tx,
) -> bool {
    let Some((una, con_mayusculas)) = escrita(ev) else {
        return false;
    };
    let de = |cual: &str| tabla.iter().find(|t| t.tecla == cual);
    let suya = con_mayusculas
        .then(|| de(&format!("⇧{una}")))
        .flatten()
        .or_else(|| de(&una));
    let Some(t) = suya.filter(|t| (t.si)(v, tx)) else {
        return false;
    };
    (t.hacer)(v, s, tx);
    true
}

/// Lo que se cuenta de una tabla en la ayuda: qué hace y con qué teclas.
pub(crate) fn ayuda<V>(tabla: &[Tecla<V>]) -> Vec<(&'static str, String)> {
    let mut fuera: Vec<(&'static str, String)> = Vec::new();
    for t in tabla.iter().filter(|t| !t.que.is_empty()) {
        let suya = atajos::sola(t.tecla);
        match fuera.last_mut().filter(|(que, _)| *que == t.que) {
            Some((_, teclas)) => {
                teclas.push_str("  ");
                teclas.push_str(&suya);
            }
            None => fuera.push((t.que, suya)),
        }
    }
    fuera
}

/// Una letra o un número a secas, con las teclas de una letra apagadas: no hace nada. Al escribir, y en una lista que
/// tiene el teclado, sigue siendo suya. El espacio, las flechas y Escape no son letras.
pub(crate) fn apagada(s: &State, ev: &KeyEvent, tx: &Tx) -> bool {
    let con_algo = ev.mods.cmd || ev.mods.ctrl || ev.mods.alt;
    !s.preferencias.letras_sueltas
        && !con_algo
        && matches!(&ev.key, Key::Text(t) if !t.trim().is_empty())
        && !tx.text_focused()
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::HashSet;

    use rune::Mods;

    use super::*;

    fn una(key: Key, shift: bool) -> KeyEvent {
        KeyEvent {
            key,
            mods: Mods {
                shift,
                ..Mods::default()
            },
        }
    }

    #[test]
    fn se_escriben_como_en_las_tablas() {
        let texto = |t: &str| Key::Text(t.into());
        for (ev, dice) in [
            (una(texto("t"), false), ("T", false)),
            (una(texto("T"), true), ("T", true)),
            (una(texto("+"), true), ("+", false)),
            (una(texto(" "), true), (" ", true)),
            (una(Key::Left, false), ("←", false)),
            (una(Key::Home, false), ("↖", false)),
            (una(Key::Command('f'), false), ("⌘F", false)),
            (una(Key::Command('g'), true), ("⌘G", true)),
        ] {
            let (tecla, mayusculas) = escrita(&ev).expect("se escribe");
            assert_eq!((tecla.as_str(), mayusculas), dice);
        }
    }

    /// Ninguna tapa a otra, y todas se leen como se pulsan.
    pub(crate) fn sana<V>(tabla: &[Tecla<V>]) {
        let mut vistas = HashSet::new();
        for t in tabla {
            assert!(vistas.insert(t.tecla), "«{}» está dos veces", t.tecla);
            assert_eq!(t.tecla, t.tecla.to_uppercase());
        }
        for (que, _) in ayuda(tabla) {
            let veces = ayuda(tabla).iter().filter(|(otra, _)| *otra == que).count();
            assert_eq!(veces, 1, "«{que}» sale partido");
        }
    }

    #[test]
    fn las_que_dicen_lo_mismo_salen_juntas() {
        let tabla: [Tecla<()>; 4] = [
            tecla("←", "Pasar de página", |(), _, _| {}),
            tecla("→", "Pasar de página", |(), _, _| {}),
            tecla("↑", "", |(), _, _| {}),
            tecla(" ", "Seguir", |(), _, _| {}),
        ];
        let hay = ayuda(&tabla);
        assert_eq!(hay[0], ("Pasar de página", "←  →".to_owned()));
        assert_eq!(hay[1], ("Seguir", "Espacio".to_owned()));
        assert_eq!(hay.len(), 2);
    }
}
