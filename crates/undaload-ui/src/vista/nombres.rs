//! La lista de nombres de un torrent, cada uno en su campo.

use crate::idioma::text;
use rune::{El, ScrollSpec, col, el, row};
use rune_kit::{Button, ButtonVariant, ControlSize, TextInput};

use super::Lienzo;
use super::dialogos::hueco;
use super::piezas::{dato, letra_grande};
use crate::formato;
use crate::nombres::Arbol;
use crate::state::{State, Tono};

/// Más filas no se montan; los botones de nombres limpios y originales las cambian igual.
const MAXIMO: usize = 200;

/// Ancho de la columna que dice «carpeta» o la extensión.
const EXTENSION: f32 = 46.0;

/// Cómo llegar al árbol que se está editando.
pub type Acceso = fn(&mut State) -> Option<&mut Arbol>;

/// Los dos botones y los campos, desplazables si son muchos.
pub fn lista(l: &Lienzo, arbol: &Arbol, acceso: Acceso) -> El {
    let botones = row().w_full().gap(8.0);
    let botones = if letra_grande(l) {
        botones.flex_wrap()
    } else {
        botones
    };
    let botones = botones
        .child(
            Button::new(t!("Proponer nombres limpios"))
                .control_size(ControlSize::Small)
                .on_press(move |s: &mut State| {
                    if acceso(s).is_some_and(|a| !a.proponer()) {
                        s.avisar(Tono::Bien, t!("Los nombres ya están limpios"));
                    }
                })
                .build(&l.k)
                .key("nombres-limpios"),
        )
        .child(
            Button::new(t!("Volver a los originales"))
                .control_size(ControlSize::Small)
                .variant(ButtonVariant::Ghost)
                .disabled(arbol.esta_como_venia())
                .on_press(move |s: &mut State| {
                    if let Some(a) = acceso(s) {
                        a.como_venian();
                    }
                })
                .build(&l.k)
                .key("nombres-originales"),
        );
    let mut filas = col()
        .key("nombres")
        .w_full()
        .max_h(300.0)
        .gap(8.0)
        .scroll(ScrollSpec::default())
        .mask_fade_y(0.0, 0.06);
    for (i, f) in arbol.filas.iter().take(MAXIMO).enumerate() {
        let etiqueta = match (f.es_carpeta, f.nivel) {
            (true, 0) if i == 0 => t!("Carpeta de la descarga").to_owned(),
            (true, _) => tf!("Carpeta {}", formato::titulo(&f.campo.text)),
            (false, _) => tf!("Archivo {}", i + 1),
        };
        let entrada = TextInput::new(&f.campo)
            .plain()
            .label(crate::idioma::dicho(etiqueta))
            .width(None)
            .on_edit_opt(move |s: &mut State| {
                acceso(s)
                    .and_then(|a| a.filas.get_mut(i))
                    .map(|f| &mut f.campo)
            })
            .build(&l.k)
            .key(format!("nombre-{i}"));
        let clase = if f.es_carpeta {
            "carpeta"
        } else {
            &f.extension
        };
        // En una columna fija: si midiera lo que su texto, el borde de los campos bailaría.
        let clase = el()
            .w(l.k.text_size(EXTENSION))
            .child(dato(l, clase).max_w(l.k.text_size(EXTENSION)));
        let fila = row()
            .w_full()
            .items_center()
            .gap(8.0)
            .child(hueco(l, entrada).grow(1.0).min_w(0.0))
            .child(clase);
        filas = filas.child(
            col()
                .w_full()
                .gap(3.0)
                .pl(16.0 * f.nivel.min(6) as f32)
                .child(fila)
                .children(f.venia().map(|v| {
                    text(tf!("Antes: {v}"))
                        .key(format!("venia-{i}"))
                        .font(l.k.ty.text_small)
                        .color(l.tk.tinta[2])
                        .truncate_middle()
                        .px(12.0)
                })),
        );
    }
    if arbol.filas.len() > MAXIMO {
        filas = filas.child(dato(
            l,
            tf!(
                "y {} más, que cambian con los botones de arriba",
                formato::cantidad((arbol.filas.len() - MAXIMO) as u64)
            ),
        ));
    }
    col().w_full().gap(10.0).child(botones).child(filas)
}
