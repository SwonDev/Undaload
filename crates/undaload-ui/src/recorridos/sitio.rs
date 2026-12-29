//! «Se me ha llenado el disco», con archivos de verdad.

use super::{Persona, bloquear, casa, escribir, recorrido};
use crate::biblioteca::{self, Sitio};
use crate::state::{Pantalla, State};

recorrido!(
    /// Elegir, tirar y vaciar, en el mismo sitio y en tres pasos más el sí. Lo que no se deja tirar se dice y sigue
    /// en su sitio.
    hacer_sitio_borra_de_verdad,
    || {
        let bajadas = casa().join("Downloads/Undaload");
        let (sobra, atado) = (bajadas.join("Sobra.mkv"), bajadas.join("Atado.mkv"));
        escribir(&sobra, &vec![1; 70_000_000]);
        escribir(&atado, &vec![2; 60_000_000]);
        let mut p = Persona::abre();
        p.hasta("salen los dos", |s| s.biblioteca.fichas.len() == 2);
        p.rt.update(|s, _| {
            s.ir_a(Pantalla::Biblioteca);
            biblioteca::ir(s, Sitio::Espacio);
        });
        let quieta = |s: &State| s.biblioteca.en_marcha.is_none();

        p.hasta_ver("Quitar Sobra");
        p.pulsa_el_de("Quitar Sobra");
        p.pulsa("tirar-lo-elegido");
        p.hasta("está en la Papelera", |s| {
            quieta(s) && s.biblioteca.papelera.len() == 1
        });
        assert!(!sobra.exists());
        let tirado = p.s().biblioteca.papelera[0].a.clone();
        assert!(tirado.exists(), "{tirado:?}");
        p.pulsa("vaciar-papelera-aqui");
        assert!(tirado.exists(), "antes del sí no se borra nada");
        p.pulsa("vaciar-ya");
        p.hasta("se vacía", |s| {
            quieta(s) && s.biblioteca.papelera.is_empty()
        });
        assert!(!tirado.exists());

        bloquear(&atado, true);
        p.hasta_ver("Quitar Atado");
        p.pulsa_el_de("Quitar Atado");
        p.pulsa("tirar-lo-elegido");
        p.hasta("se dice que no se ha podido", |s| {
            let mal = |a: &crate::errores::Aviso| a.tono.malo();
            quieta(s) && s.aviso.iter().chain(&s.avisos_detras).any(mal)
        });
        assert!(atado.exists());
        assert!(p.s().biblioteca.papelera.is_empty());
        bloquear(&atado, false);
    }
);
