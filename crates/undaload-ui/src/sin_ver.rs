//! Lo que ha terminado y la persona aún no ha visto: lo dicen, a la vez, la marca del Dock y la de la barra
//! de menús.
//!
//! Se ve al tener delante Descargas, la Biblioteca o su ficha, y al abrirlo desde donde sea. Se guarda en
//! disco: si la app sale sola al acabar, al volver sigue diciéndolo. Solo se cuenta, nunca se nombra.

use std::collections::HashSet;

use crate::seguimiento::Vistos;
use crate::state::{Pantalla, State};
use crate::vista::portadas::semilla;

/// Lee lo que quedó sin ver la última vez.
pub(crate) fn empezar(s: &mut State) {
    let ruta = s.entorno.junto_a_ajustes("sin-ver.json");
    s.sin_ver = Vistos::leer(ruta.as_deref());
}

/// Cuántas quedan por ver.
pub fn cuantas(s: &State) -> usize {
    s.sin_ver.claves().len()
}

/// Lo mismo, con palabras; nada si no queda ninguna.
pub(crate) fn dicho(s: &State) -> Option<String> {
    match cuantas(s) {
        0 => None,
        1 => Some(t!("1 descarga terminada sin ver").to_owned()),
        n => Some(tf!("{n} descargas terminadas sin ver")),
    }
}

/// Han terminado estas. Lo que se quita de la lista deja de contar: `siguen` son las que hay.
pub(crate) fn al_listar(s: &mut State, terminadas: &HashSet<String>, siguen: &HashSet<String>) {
    let mut cambia = false;
    for id in terminadas {
        cambia |= s.sin_ver.apuntar(id.clone());
    }
    let idas: Vec<String> = s
        .sin_ver
        .claves()
        .iter()
        .filter(|id| !siguen.contains(*id))
        .cloned()
        .collect();
    for id in idas {
        cambia |= s.sin_ver.olvidar(&id);
    }
    if cambia {
        guardar(s);
    }
    // Ya se sabe qué descargas hay: se puede hacer lo que pedía el aviso que abrió la app.
    if let Some(que) = s.aviso_pulsado.take() {
        s.aviso_por_hacer = Some(que);
    }
}

/// En la cola: la ventana no espera al disco.
fn guardar(s: &mut State) {
    if let Some(escribir) = s.sin_ver.por_guardar() {
        s.entorno.en_fila(escribir);
    }
}

/// La persona ha visto esa.
pub(crate) fn visto(s: &mut State, id: &str) {
    if s.sin_ver.olvidar(id) {
        guardar(s);
    }
}

/// Con la ventana `delante`, lo que se está enseñando queda visto.
pub(crate) fn latir(s: &mut State, delante: bool) {
    if !delante || crate::vista::tapada(s) {
        return;
    }
    if s.pantalla == Pantalla::Biblioteca {
        senalar(s);
    } else {
        s.biblioteca.recien = None;
    }
    if cuantas(s) == 0 {
        return;
    }
    match s.pantalla {
        Pantalla::Descargas | Pantalla::Biblioteca => {
            for id in s.sin_ver.claves().to_vec() {
                s.sin_ver.olvidar(&id);
            }
            guardar(s);
        }
        Pantalla::Buscar | Pantalla::Asistente => {
            let abierta = s.ficha().and_then(|r| s.descarga_de(r));
            if let Some(f) = abierta {
                visto(s, &f.id);
            }
        }
        Pantalla::Compartir | Pantalla::Fuentes | Pantalla::Ajustes => {}
    }
}

/// Al entrar en la Biblioteca con algo sin ver, la ola recorre una vez la portada de lo último que ha llegado.
fn senalar(s: &mut State) {
    if let Some(ultima) = s.sin_ver.claves().last() {
        s.biblioteca.recien = Some(ultima.clone());
    }
    // Hasta que el índice la traiga no hay portada que recorrer.
    if s.biblioteca.recien.is_none() || !s.biblioteca.cargada || s.biblioteca.calculando() {
        return;
    }
    let Some(id) = s.biblioteca.recien.take() else {
        return;
    };
    let suyos = s.biblioteca.de_la_descarga(&id);
    let en_ella = |e: &&crate::biblioteca::Entrada| suyos.iter().any(|x| e.ids.contains(&x.id));
    let clave = s.biblioteca.entradas.iter().find(en_ella).map(|e| &e.clave);
    // En lista no hay portada: serían fotogramas para nada.
    let con_portadas = s.preferencias.biblioteca.vista == crate::biblioteca::Vista::Rejilla;
    if let Some(cual) = clave.filter(|_| con_portadas).map(|c| semilla(c)) {
        s.portadas.empezar(cual);
        s.entorno.buzon().despertar();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(cuales: &[&str]) -> HashSet<String> {
        cuales.iter().map(|id| (*id).to_owned()).collect()
    }

    fn con(cuales: &[&str]) -> State {
        let mut s = State::default();
        al_listar(&mut s, &ids(cuales), &ids(cuales));
        s
    }

    #[test]
    fn termina_sin_nadie_delante_cuenta_y_al_volver_se_apaga() {
        for pantalla in [Pantalla::Descargas, Pantalla::Biblioteca] {
            let mut s = con(&["a", "b"]);
            s.pantalla = pantalla;
            // La ventana está cerrada, oculta o detrás de otra: estar en esa sección no basta.
            latir(&mut s, false);
            assert_eq!(cuantas(&s), 2);
            latir(&mut s, true);
            assert_eq!(cuantas(&s), 0, "{pantalla:?}");
        }
        let mut s = con(&["a"]);
        s.pantalla = Pantalla::Ajustes;
        latir(&mut s, true);
        assert_eq!(dicho(&s).as_deref(), Some("1 descarga terminada sin ver"));
    }

    #[test]
    fn lo_quitado_y_lo_abierto_dejan_de_contar() {
        let mut s = con(&["a", "b", "c"]);
        al_listar(&mut s, &HashSet::new(), &ids(&["b", "c"]));
        assert_eq!(s.sin_ver.claves().len(), 2);
        visto(&mut s, "b");
        assert_eq!(s.sin_ver.claves(), ["c"]);
        // La misma, otra vez terminada, no cuenta dos veces.
        al_listar(&mut s, &ids(&["c"]), &ids(&["c"]));
        assert_eq!(cuantas(&s), 1);
    }

    #[test]
    fn se_recuerda_de_una_vez_para_otra() {
        let carpeta = std::env::temp_dir().join(format!("undaload-sin-ver-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        let ruta = carpeta.join("sin-ver.json");
        let mut s = State {
            sin_ver: Vistos::leer(Some(&ruta)),
            ..State::default()
        };
        al_listar(&mut s, &ids(&["a", "b"]), &ids(&["a", "b"]));
        visto(&mut s, "a");
        s.entorno.fin_de_la_fila().recv().expect("escrito");
        assert_eq!(Vistos::leer(Some(&ruta)).claves(), ["b"]);
        std::fs::remove_dir_all(carpeta).expect("limpiar");
    }

    /// Al entrar en la Biblioteca la ola recorre lo último que ha llegado, una vez; si aún no está en el índice, espera.
    #[test]
    fn lo_ultimo_que_ha_llegado_se_senala_una_vez() {
        let mut s = con(&["a"]);
        al_listar(&mut s, &ids(&["b"]), &ids(&["a", "b"]));
        s.pantalla = Pantalla::Biblioteca;
        latir(&mut s, true);
        assert_eq!(s.biblioteca.recien.as_deref(), Some("b"));
        latir(&mut s, true);
        assert!(s.biblioteca.recien.is_some(), "sin índice no hay portada");
        s.biblioteca.cargada = true;
        latir(&mut s, true);
        assert_eq!(s.biblioteca.recien, None);
        latir(&mut s, true);
        assert_eq!(s.biblioteca.recien, None, "ni una segunda vez");
        // Quien se va antes de que se lea el índice no se la encuentra después.
        let mut s = con(&["a"]);
        s.pantalla = Pantalla::Biblioteca;
        latir(&mut s, true);
        s.pantalla = Pantalla::Buscar;
        latir(&mut s, true);
        assert_eq!(s.biblioteca.recien, None);
    }
}
