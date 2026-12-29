//! Un encargo de varios pasos. El modelo es de mentira; lo que hace la app con lo que pide, no.

use undaload_engines::EstadoDescarga;
use undaload_engines::store::VeredictoMalware;

use super::internet::Servidor;
use super::llegar::ya_mirados;
use super::{Persona, mac, recorrido};
use crate::agente::{self, Estado, pruebas};
use crate::state::{Pantalla, State, Verificacion};

/// Mira qué hay y pide tirar la primera.
pub(super) const TIRAR: &[(&str, &str)] = &[
    ("descargas", "{}"),
    ("hacer", r#"{"id":"d1","pasos":["papelera"]}"#),
];

recorrido!(
    /// Pide permiso para tirar algo y se le dice que no: sigue en su sitio, la tarea acaba y consta la negativa. Se
    /// le dice que sí la segunda vez, y entonces sí.
    un_encargo_pide_permiso_y_se_le_niega,
    || {
        const SUYO: &[u8] = b"esto es mio";
        ya_mirados(&[SUYO], VeredictoMalware::Limpio);
        let servidor = Servidor::nuevo(&[("Apuntes.epub", SUYO)]);
        let mut p = Persona::abre();
        p.baja(&servidor.url("Apuntes.epub"));
        p.hasta("está y se ha analizado", |s| {
            let filas = s.filas();
            let una = filas.first();
            una.is_some_and(|f| {
                f.estado == EstadoDescarga::Completada
                    && matches!(s.verificaciones.get(&f.id), Some(Verificacion::Hecha(_)))
            })
        });
        let ruta = p.s().filas()[0].ruta.clone().expect("está en el disco");
        let ruta = std::path::PathBuf::from(ruta);
        let acabada = |s: &State| agente::en_marcha(s).is_none();

        // La persona se ha ido a otra sección: el aviso la trae.
        p.rt.update(|s, _| {
            pruebas::encargar(s, "borra lo viejo", TIRAR);
            s.ir_a(Pantalla::Ajustes);
        });
        p.hasta("pide permiso", agente::espera_permiso);
        assert!(ruta.exists(), "antes del sí no se toca nada");
        mac::pulsar("asistente");
        p.mira();
        assert_eq!(p.s().pantalla, Pantalla::Asistente);
        let id = agente::en_marcha(p.s()).expect("espera");
        p.pulsa(&format!("permiso-no-{id}"));
        p.hasta("acaba", acabada);
        let tarea = p.s().agente.trabajos.last().expect("está");
        assert_eq!(tarea.estado, Estado::Hecha);
        assert!(
            tarea
                .pasos
                .iter()
                .any(|x| x.marcha == agente::DePaso::Negado)
        );
        assert!(ruta.exists());
        assert!(p.s().biblioteca.papelera.is_empty());

        p.rt.update(|s, _| pruebas::encargar(s, "borra lo viejo de una vez", TIRAR));
        p.hasta("pide permiso otra vez", agente::espera_permiso);
        let otro = agente::en_marcha(p.s()).expect("espera");
        assert_ne!(otro, id);
        p.pulsa(&format!("permiso-si-{otro}"));
        p.hasta("se tira", |_| !ruta.exists());
        p.hasta("acaba", acabada);
    }
);
