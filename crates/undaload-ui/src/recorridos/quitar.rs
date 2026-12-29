//! ⌘⌫ en Descargas, con archivos de verdad.

use rune::Key;

use super::internet::Servidor;
use super::{Persona, casa, recorrido};
use crate::state::{Dialogo, Pantalla, State};

recorrido!(
    /// Lo terminado va a la Papelera sin preguntar y «Deshacer» lo trae de vuelta entero: su archivo y su fila. De lo
    /// que se está bajando de una web solo volvería un trozo, así que se pregunta.
    suprimir_tira_lo_terminado_y_deshacer_lo_trae,
    || {
        let servidor = Servidor::nuevo(&[("Corto.txt", b"corto"), ("Otro.txt", b"otro")]);
        let lento = Servidor::lento(&[("Lento.bin", &vec![7; 8 << 20])]);
        let mut p = Persona::abre();
        p.baja(&servidor.url("Corto.txt"));
        p.baja(&servidor.url("Otro.txt"));
        p.rt.update(|s, _| s.ir_a(Pantalla::Descargas));
        let entera = |s: &State, nombre: &str| {
            let suya = s.filas().into_iter().find(|f| f.nombre == nombre);
            suya.filter(|f| f.terminada()).map(|f| f.id)
        };
        p.hasta("acaban", |s| {
            entera(s, "Corto.txt").is_some() && entera(s, "Otro.txt").is_some()
        });
        let id = entera(p.s(), "Corto.txt").expect("acabada");
        let ruta = p.s().fila_por_id(&id).and_then(|f| f.ruta).expect("ruta");
        let ruta = std::path::PathBuf::from(ruta);
        assert!(ruta.starts_with(casa()) && ruta.exists());
        p.hasta("se sabe si está limpia", |s| {
            matches!(
                crate::descarga::situacion(s, &s.fila_por_id(&id).expect("sigue")),
                crate::descarga::Situacion::Terminada
            )
        });

        let en_su_fila = |p: &mut Persona, id: &str| {
            let clave = crate::vista::descargas::clave_de_fila(p.s(), id).expect("a la vista");
            p.rt.update(move |_, tx| tx.focus_in(clave, "abrir-ficha", true));
            p.mira();
        };
        en_su_fila(&mut p, &id);
        p.con_comando(Key::Backspace, false);
        assert!(p.s().dialogo.is_none(), "no pregunta");
        p.hasta("se va", |s| {
            s.fila_por_id(&id).is_none() && s.biblioteca.papelera.len() == 1
        });
        assert!(!ruta.exists());
        let aviso = p.s().aviso.as_ref().expect("lo dice");
        assert_eq!(aviso.lleva, Some(crate::errores::Lleva::Deshacer));
        assert!(aviso.texto.ends_with("en la Papelera"), "{}", aviso.texto);
        assert!(p.s().lleva_a_la_papelera(aviso));
        assert!(p.lee("Otro"), "las demás siguen");

        p.atajo('z');
        p.hasta("vuelve", |s| entera(s, "Corto.txt").is_some());
        assert_eq!(std::fs::read(&ruta).expect("su archivo"), b"corto");
        p.hasta("sale de la Papelera", |s| s.biblioteca.papelera.is_empty());

        p.baja(&lento.url("Lento.bin"));
        p.rt.update(|s, _| s.ir_a(Pantalla::Descargas));
        p.hasta("empieza", |s| {
            s.filas()
                .iter()
                .any(|f| f.nombre == "Lento.bin" && f.progreso > 0.0)
        });
        let suya = p.s().filas().into_iter();
        let id = suya
            .map(|f| (f.nombre, f.id))
            .find(|(n, _)| n == "Lento.bin");
        let (_, id) = id.expect("está");
        en_su_fila(&mut p, &id);
        p.con_comando(Key::Backspace, false);
        assert!(matches!(&p.s().dialogo, Some(Dialogo::Quitar { id: suya, .. }) if *suya == id));
    }
);
