//! La barra de buscar de los visores que no tienen cajón: tablas, texto, JSON y subtítulos.

use crate::idioma::text;
use rune::{El, Tx, row};
use rune_kit::TextInput;

use super::piezas::boton;
use crate::icons;
use crate::state::State;
use crate::visor::{Pase, Visor, con};
use crate::vista::{CABECERA, Lienzo, cristal};

/// Lo que se está buscando, y cuándo se escribió: se busca al parar de escribir.
#[derive(Clone, Debug, Default)]
pub(in crate::visor) struct Busca {
    pub abierta: bool,
    /// Lo último que se ha buscado.
    pub que: String,
    pub escrito: (String, f64),
}

/// Va al hallazgo que está tantos más allá.
type Paso<V> = fn(&mut V, &mut State, &mut Pase, &mut Tx, isize);

const PAUSA: f64 = 0.16;
const CLAVE: &str = "busca-aqui";

impl Busca {
    /// Ya abierta: sigue lo que se estaba buscando en la parte anterior.
    pub fn seguida() -> Self {
        Self {
            abierta: true,
            ..Self::default()
        }
    }

    pub fn abrir(&mut self, tx: &mut Tx) {
        self.abierta = true;
        tx.focus_when_shown(CLAVE, false);
    }

    /// Cierra la barra. Dice si estaba abierta.
    pub fn cerrar(&mut self) -> bool {
        std::mem::take(&mut self.abierta)
    }

    /// ¿Toca buscar otra cosa? Vacío, si la barra se ha cerrado.
    pub fn toca(&mut self, s: &State, ahora: f64, tx: &mut Tx) -> bool {
        let quiere = if self.abierta {
            s.visor.busca.text.as_str()
        } else {
            ""
        };
        if quiere == self.que {
            return false;
        }
        if self.escrito.0 != quiere {
            self.escrito = (quiere.to_owned(), ahora);
        }
        let falta = PAUSA - (ahora - self.escrito.1);
        if falta > 0.0 && self.abierta {
            tx.wake_after(std::time::Duration::from_secs_f64(falta + 0.01));
            return false;
        }
        self.que.clone_from(&self.escrito.0);
        true
    }

    /// La barra. `cuantos` dice lo que se ha encontrado; `pasos`, si se puede ir de uno en uno.
    pub fn ver<V: Visor>(
        &self,
        s: &State,
        l: &Lienzo,
        ayuda: &str,
        cuantos: String,
        pasos: Option<Paso<V>>,
        cerrar: fn(&mut V),
    ) -> Option<El> {
        if !self.abierta {
            return None;
        }
        let v = &l.en_vidrio();
        let mut campo = TextInput::new(&crate::visor::otras::este(s).busca)
            .plain()
            .label(t!("Buscar"))
            .placeholder(ayuda.to_owned())
            .width(None)
            .on_edit(crate::visor::otras::campo(s, |v| &mut v.busca));
        if let Some(ir) = pasos {
            campo = campo.on_submit(move |s: &mut State, tx: &mut Tx| {
                con::<V>(s, tx, |v, s, pase, tx| ir(v, s, pase, tx, 1));
            });
        }
        let mut fila = row()
            .w((l.ancho - 20.0).min(420.0))
            .pl(14.0)
            .pr(6.0)
            .py(5.0)
            .gap(8.0)
            .items_center()
            .child(rune::icon(&icons::LUPA, 16.0).color(v.tk.tinta[1]))
            .child(
                row()
                    .grow(1.0)
                    .min_w(0.0)
                    .child(campo.build(&v.k).key(CLAVE)),
            )
            .child(
                text(cuantos)
                    .font(v.k.ty.text_small)
                    .font_features([(*b"tnum", 1)])
                    .color(v.tk.tinta[1])
                    .live_region(rune::LiveRegion::Polite),
            );
        if let Some(ir) = pasos {
            for (paso, icono, nombre, clave) in [
                (-1, &icons::ANTERIOR, t!("El de antes (⇧⌘G)"), "busca-antes"),
                (
                    1,
                    &icons::DESPLEGAR,
                    t!("El siguiente (⌘G)"),
                    "busca-despues",
                ),
            ] {
                fila = fila.child(boton::<V>(
                    v,
                    icono,
                    nombre,
                    clave,
                    false,
                    move |v, s, pase, tx| {
                        ir(v, s, pase, tx, paso);
                    },
                ));
            }
        }
        fila = fila.child(boton::<V>(
            v,
            &icons::QUITAR,
            t!("Cerrar (Esc)"),
            "busca-cerrar",
            false,
            move |v, _, _, _| cerrar(v),
        ));
        Some(
            row()
                .key("barra-de-buscar")
                .pin(None, Some(CABECERA + 10.0), Some(10.0), None)
                .child(cristal(l, fila)),
        )
    }
}
