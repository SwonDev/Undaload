//! Cuándo baja cada cosa: las horas elegidas, cuántas a la vez y en qué orden.

use undaload_engines::EstadoDescarga::{Completada, Descargando, EnCola};

use super::internet::Servidor;
use super::{Persona, con_ajustes, recorrido};
use crate::conexion::{Arreglo, arreglar};
use crate::formato::hora_del_dia;
use crate::preferencias::{Cuando, Cuantas, Dias, Tramo};
use crate::state::State;

fn estado(s: &State, nombre: &str) -> Option<undaload_engines::EstadoDescarga> {
    let filas = s.filas();
    let suya = filas.iter().find(|f| f.nombre.starts_with(nombre));
    suya.map(|f| f.estado)
}

recorrido!(
    /// Fuera de las horas elegidas no empieza nada, salvo lo que se manda empezar ya. Al quitar las horas baja de una
    /// en una y por el orden que se puso.
    bajar_a_sus_horas_y_por_su_orden,
    || {
        let largo = vec![8_u8; 700_000];
        let servidor = Servidor::lento(&[
            ("Uno.bin", &largo),
            ("Dos.bin", b"dos"),
            ("Tres.bin", &largo),
        ]);
        // Dentro de unas horas: aunque cambie la hora a mitad, aún no toca.
        let hora = |mas: u32| ((hora_del_dia() + mas) % 24) as u8;
        con_ajustes(|p| {
            p.a_la_vez = Cuantas::OFRECIDAS[1];
            p.bajar = Cuando::MisHoras;
            p.horas_de_bajar = Tramo {
                desde: hora(3),
                hasta: hora(5),
                dias: Dias::Todos,
            };
        });
        let mut p = Persona::abre();
        for nombre in ["Uno.bin", "Dos.bin", "Tres.bin"] {
            p.baja(&servidor.url(nombre));
        }
        let esperan = |s: &State, cuales: &[&str]| {
            cuales.iter().all(|n| estado(s, n) == Some(EnCola)) && s.fuera_de_hora
        };
        p.hasta("esperan las tres", |s| esperan(s, &["Uno", "Dos", "Tres"]));

        p.pulsa_el_de("Poner primera Tres");
        p.hasta("va delante", |s| {
            let filas = s.filas();
            let tres = filas.iter().find(|f| f.nombre.starts_with("Tres"));
            tres.is_some_and(|f| s.cola.first() == Some(&f.id))
        });
        p.pulsa_el_de("Empezar ya Dos");
        p.hasta("esa baja", |s| estado(s, "Dos") == Some(Completada));
        assert!(esperan(p.s(), &["Uno", "Tres"]));

        p.rt.update(|s, _| arreglar(s, Arreglo::BajarAhora));
        p.hasta("empieza la que se puso delante", |s| {
            estado(s, "Tres") == Some(Descargando)
        });
        assert_eq!(estado(p.s(), "Uno"), Some(EnCola), "de una en una");
        p.hasta("y luego la otra", |s| estado(s, "Uno") == Some(Descargando));
        assert_eq!(estado(p.s(), "Tres"), Some(Completada));
    }
);
