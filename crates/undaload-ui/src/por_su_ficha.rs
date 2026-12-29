//! Lo que ni su nombre ni su fuente dicen que es para adultos, y su ficha sí.
//!
//! No se pregunta por ello: se aprovecha la ficha que llega al abrir un resultado o al proponerlo Undine. Desde entonces se recuerda. La
//! fila que ya se está viendo no se mueve: se le tapa la portada, y pasa a su sitio la próxima vez que se rehaga la lista.

use undaload_sources::category::Category;
use undaload_sources::fichas::detalle::Detalle;
use undaload_sources::publicacion::nombre_llano;
use undaload_sources::rank;

use crate::consultor;
use crate::continuar;
use crate::state::{Resultado, State};

pub(crate) fn lo_dice(d: &Detalle) -> bool {
    // Una clasificada para mayores puede ser un drama: tiene que decir además que es de sexo.
    let clasificada = d.para_adultos && d.edad.as_ref().is_some_and(|e| e.años >= 18);
    let dicen = d.generos.iter().chain([&d.que_es, &d.en_ingles]);
    clasificada || dicen.into_iter().any(|g| rank::es_genero_de_adultos(g))
}

/// Se sabe que lo es, y aún está entre lo demás. Quien lo quiere ver junto, lo ve.
pub(crate) fn tapada(s: &State, r: &Resultado) -> bool {
    r.hit.category != Category::Adult
        && !crate::adultos::con_lo_demas(s)
        && continuar::se_sabe_de_adultos(s, &r.clave())
}

/// Ha llegado la ficha de ese resultado y lo es: también sus otras copias, si dicen el mismo título y el mismo año.
pub(crate) fn recordar(s: &mut State, clave: &str) {
    let mut claves = vec![clave.to_owned()];
    if let Some(b) = &s.busqueda {
        let todas = || b.brutos.iter().chain(&b.de_otra);
        let suya = todas().find(|r| r.clave() == clave);
        if let Some(suya) = suya.filter(|r| r.ficha.año.is_some() && !r.ficha.titulo.is_empty()) {
            let copias = todas().filter(|r| {
                r.hit.category == suya.hit.category
                    && r.ficha.año == suya.ficha.año
                    && nombre_llano(&r.ficha.titulo) == nombre_llano(&suya.ficha.titulo)
            });
            claves.extend(copias.map(Resultado::clave));
        }
    }
    claves.sort();
    claves.dedup();
    // De lo que se busca en privado, o sin guardar las búsquedas, no queda nada en el disco.
    let privada = s.busqueda.as_ref().is_some_and(|b| b.privada) || s.preferencias.privada;
    let se_guarda = s.preferencias.recordar_busquedas && !privada;
    for clave in &claves {
        if se_guarda {
            continuar::marcar_adulta(s, clave);
        } else {
            continuar::saber_adulta(s, clave);
        }
    }
}

/// Al rehacer la lista, cada cosa donde se sabe que va, venga de esta búsqueda o de otro día. Lo que entre lo de adultos no se admite,
/// no sale.
pub(crate) fn poner_en_su_sitio(s: &mut State) {
    if !continuar::hay_de_adultos(s) {
        return;
    }
    let Some(mut b) = s.busqueda.take() else {
        return;
    };
    let se_queda = |r: &mut Resultado| {
        let nueva =
            r.hit.category != Category::Adult && continuar::se_sabe_de_adultos(s, &r.clave());
        !nueva || consultor::pasar_a_adultos(r)
    };
    b.brutos.retain_mut(se_queda);
    b.de_otra.retain_mut(se_queda);
    s.busqueda = Some(b);
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::state::Busqueda;

    fn fila(titulo: &str, n: u32) -> Resultado {
        let mut r = crate::escenas::resultado(
            titulo,
            undaload_sources::SourceKind::DE_MUESTRA,
            Category::Movies,
            u64::from(n),
            3,
        );
        r.hit.infohash = undaload_sources::hash::InfoHash::from_hex(&format!("{n:040x}"));
        consultor::poner_ficha(&mut r);
        r
    }

    fn buscando(filas: Vec<Resultado>, privada: bool) -> State {
        State {
            resultados: filas.clone(),
            busqueda: Some(Busqueda {
                id: 1,
                texto: "hotel marina".to_owned(),
                brutos: filas,
                privada,
                ..Busqueda::default()
            }),
            ..State::default()
        }
    }

    #[test]
    fn se_tapa_donde_esta_y_cambia_de_sitio_al_rehacer_la_lista() {
        let filas = vec![
            fila("Hotel Marina (1985) 1080p", 1),
            fila("Hotel.Marina.1985.720p.x264", 2),
            fila("Hotel Marina (2011) 1080p", 3),
        ];
        let mut s = buscando(filas.clone(), false);
        recordar(&mut s, &filas[0].clave());
        assert_eq!(s.resultados.len(), 3, "a la vista no se mueve nada");
        assert!(!s.reordenar_pendiente);
        let tapadas: Vec<bool> = s.resultados.iter().map(|r| tapada(&s, r)).collect();
        assert_eq!(tapadas, [true, true, false], "la de otro año es otra");

        s.reordenar();
        let quedan: Vec<&str> = s.resultados.iter().map(|r| r.hit.title.as_str()).collect();
        assert_eq!(quedan, ["Hotel Marina (2011) 1080p"]);
        // En la búsqueda siguiente ya llegan en su sitio.
        if let Some(b) = &mut s.busqueda {
            b.brutos = filas;
        }
        s.reordenar();
        assert_eq!(s.resultados.len(), 1);
    }

    #[test]
    fn lo_que_diga_la_persona_y_lo_deducido_no_lo_cambian() {
        let r = fila("Hotel Marina (1985) 1080p", 1);
        let mut s = buscando(vec![r.clone()], true);
        continuar::deducir_adulta(&mut s, &r.clave());
        assert!(!tapada(&s, &r), "solo se había deducido");
        recordar(&mut s, &r.clave());
        assert!(tapada(&s, &r), "en privado se sabe hasta cerrar");
    }

    #[test]
    fn lo_dice_un_genero_y_no_cualquiera() {
        let con = |generos: &[&str]| {
            lo_dice(&Detalle {
                generos: generos.iter().map(|g| (*g).to_owned()).collect(),
                ..Detalle::default()
            })
        };
        assert!(con(&["Comedia", "Cine erótico"]));
        assert!(!con(&["Thriller erótico"]) && !con(&["Animación"]) && !con(&[]));
    }
}
