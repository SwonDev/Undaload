//! El hilo de la ventana no espera al disco: mientras espera no se pinta nada, y con el disco ocupado no se sabe cuánto es.
//!
//! La app marca cada vuelta de su ventana con [`dentro`], y lo que espera lo declara con [`aqui_no`]: al compilar para
//! desarrollar o para las pruebas, coincidir es un fallo. En la app de la persona no hace nada.

use std::cell::Cell;

thread_local! {
    static DENTRO: Cell<bool> = const { Cell::new(false) };
}

/// Mientras exista, este hilo está atendiendo la ventana.
#[must_use = "al soltarla deja de contar"]
pub struct Vuelta {
    antes: bool,
}

impl Drop for Vuelta {
    fn drop(&mut self) {
        DENTRO.set(self.antes);
    }
}

/// Empieza una vuelta de la ventana en este hilo.
pub fn dentro() -> Vuelta {
    Vuelta {
        antes: DENTRO.replace(true),
    }
}

/// ¿Está este hilo atendiendo la ventana?
#[must_use]
pub fn es_aqui() -> bool {
    DENTRO.get()
}

/// Lo que sigue espera al disco. Dentro de una vuelta de la ventana no puede estar: va en la cola de la app.
#[track_caller]
pub fn aqui_no(que: &str) {
    debug_assert!(!es_aqui(), "la ventana espera al disco: {que}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_cuenta_en_su_hilo_y_mientras_dura() {
        aqui_no("antes");
        {
            let _vuelta = dentro();
            assert!(es_aqui());
            {
                let _otra = dentro();
            }
            assert!(es_aqui(), "la de fuera sigue");
            std::thread::scope(|h| {
                h.spawn(|| aqui_no("en otro hilo"));
            });
        }
        aqui_no("después");
    }

    #[test]
    #[should_panic(expected = "la ventana espera al disco: guardar")]
    fn guardar_en_la_ventana_es_un_fallo() {
        let _vuelta = dentro();
        aqui_no("guardar");
    }
}
