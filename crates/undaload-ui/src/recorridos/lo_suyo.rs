//! Lo que la persona tiene tapado, ordenado o apuntado, sin que ella haga nada más.

use std::sync::Arc;

use super::reservadas::{id_de, resultado};
use super::{Persona, casa, con_ajustes, recorrido};
use crate::candado::{self, Dice, Para};
use crate::consultor::ahora;
use crate::noche::Cita;
use crate::reglas::{Cuando, Limite, Regla};
use crate::runtime;
use crate::seguidos::{self, Copia, Episodio};
use crate::state::State;

recorrido!(
    /// Lo de adultos se abre con la huella y, con la ventana un rato sin verse, se tapa solo.
    lo_tapado_se_vuelve_a_tapar_solo,
    || {
        con_ajustes(|p| p.con_candado = true);
        let mut p = Persona::abre();
        p.rt.update(|s, _| {
            s.candado.portero = Arc::new(|_, contesta| contesta(Dice::Es));
            candado::pedir(s, Para::Ver);
        });
        p.hasta("se abre", |s| !candado::cerrado(s));
        p.sin_que("con la ventana a la vista no se tapa", candado::cerrado);
        p.rt.set_live_visible(false);
        p.rt.update(|s, _| candado::pasa_el_rato(s));
        p.hasta("se tapa", candado::cerrado);
    }
);

const EPISODIO: &str = "faro s01e01";

/// La descarga de la que es la copia apuntada de un episodio.
fn la_copia(s: &State) -> Option<String> {
    let registro = seguidos::abrir(&s.entorno.seguidos);
    registro.episodios.get(EPISODIO)?.copia.as_ref()?.id.clone()
}

recorrido!(
    /// Algo pedido para esta noche, que es también la copia de un episodio: al aceptarlo el motor, lo apuntado se queda
    /// con su descarga. Al reabrir con una regla de tamaño que lo esperaba, la descarga se va a su carpeta.
    lo_apuntado_y_lo_ordenado_siguen_a_su_descarga,
    || {
        let mut p = Persona::abre();
        let pedido = resultado("Faro", "tv");
        p.rt.update(move |s, _| {
            let clave = pedido.clave();
            let cita = Cita {
                clave: clave.clone(),
                id: None,
                titulo: "Faro".into(),
                para: ahora() + 6 * 3_600,
                pedida: ahora(),
                avisada: false,
                tarde: false,
                adulta: false,
            };
            runtime::preferir(s, |p| p.noche.citas.push(cita));
            let episodio = Episodio {
                desde: ahora(),
                copia: Some(Copia {
                    clave,
                    ..Copia::default()
                }),
                ..Episodio::default()
            };
            seguidos::abrir(&s.entorno.seguidos)
                .episodios
                .insert(EPISODIO.to_owned(), episodio);
            runtime::descargar(s, &pedido);
        });
        p.hasta("entra", |s| {
            s.altas.is_empty() && id_de(s, "Faro").is_some()
        });
        let id = id_de(p.s(), "Faro").expect("ha entrado");
        let citada = |s: &State| {
            s.preferencias
                .noche
                .citas
                .first()
                .and_then(|c| c.id.clone())
        };
        assert_eq!(citada(p.s()).as_ref(), Some(&id));
        assert_eq!(la_copia(p.s()).as_ref(), Some(&id));
        p.cierra();

        let grandes = casa().join("Grandes");
        std::fs::create_dir_all(&grandes).expect("carpeta");
        let regla = Regla {
            cuando: Cuando::MasDe(10 << 20),
            carpeta: grandes.clone(),
            idioma: None,
            limite: Limite::default(),
        };
        con_ajustes(|p| {
            p.reglas.todas = vec![regla];
            p.reglas.esperan = vec![id.clone()];
        });
        let mut p = Persona::abre();
        assert_eq!(citada(p.s()).as_ref(), Some(&id));
        assert_eq!(la_copia(p.s()).as_ref(), Some(&id));
        p.hasta("se va a su carpeta", |s| {
            let filas = s.filas();
            let suya = filas.iter().find(|f| f.id == id);
            suya.and_then(|f| f.ruta.as_ref())
                .is_some_and(|r| std::path::Path::new(r).starts_with(&grandes))
        });
        assert!(p.s().preferencias.reglas.esperan.is_empty());
    }
);
