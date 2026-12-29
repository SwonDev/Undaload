//! Para qué categorías hay a quién preguntar.
//!
//! Una categoría sin nadie detrás no se enseña, y vuelve sola en cuanto la persona añade una fuente que la cubra.

use undaload_sources::Category;

use crate::adultos::Adultos;
use crate::consultor;
use crate::runtime;
use crate::seguimiento;
use crate::state::{Resultado, State};

/// ¿Lo cubre alguna de las fuentes que ha añadido la persona? Un indexador no dice de qué tiene: puede ser de todo.
fn la_cubre_una_suya(s: &State, categoria: Category) -> bool {
    // El material y lo de Android solo salen de las fuentes que lo tienen.
    if matches!(categoria, Category::Recursos | Category::Android) {
        return false;
    }
    let de_esto = |b: &undaload_sources::propio::Buscador| {
        b.categoria.as_deref().is_none_or(|c| c == categoria.id())
    };
    !s.entorno.indexadores().is_empty() || crate::webs::encendidas(s).iter().any(de_esto)
}

/// ¿Hay quien mire si salen episodios nuevos? Sin nadie no se ofrece seguir una serie.
pub(crate) fn se_vigilan_series(s: &State) -> bool {
    !consultor::fuentes_para(Some(Category::Tv)).is_empty() || la_cubre_una_suya(s, Category::Tv)
}

/// La serie de un resultado, si se puede seguir o ya se sigue.
pub(crate) fn serie_para_seguir<'a>(s: &State, r: &'a Resultado) -> Option<&'a str> {
    seguimiento::serie_de(r).filter(|serie| se_vigilan_series(s) || runtime::sigue_serie(s, serie))
}

/// ¿Se enseña esta categoría?
pub(crate) fn se_ensena(s: &State, categoria: Option<Category>) -> bool {
    let Some(cual) = categoria else {
        return true;
    };
    if !consultor::fuentes_para(categoria).is_empty() || s.categoria == categoria {
        return true;
    }
    match cual {
        Category::Adult => {
            s.preferencias.adultos != Adultos::NoEnsenarlo && crate::webs::hay_de_adultos(s)
        }
        // eD2k y Kad no preguntan por modelos, ni por lo que solo tienen sus fuentes.
        Category::Modelos | Category::Recursos | Category::Android => la_cubre_una_suya(s, cual),
        _ => s.preferencias.ed2k || la_cubre_una_suya(s, cual),
    }
}

/// Una web añadida por la persona, que da de eso.
#[cfg(test)]
pub(crate) fn con_una_web(s: &mut State, categoria: Option<Category>) {
    use undaload_sources::propio::{Buscador, Forma};

    s.preferencias.webs = vec![Buscador {
        id: "suya".into(),
        nombre: "Suya".into(),
        plantilla: "https://ejemplo.org/buscar?q={}".into(),
        cuerpo: None,
        forma: Forma::Canal,
        entera: false,
        dicha: None,
        palabra: None,
        servidor: None,
        en_su_pagina: false,
        pintada: false,
        cambio: None,
        mudanza: None,
        otras: Vec::new(),
        con_cuenta: false,
        categoria: categoria.map(|c| c.id().to_owned()),
        apagado: false,
    }];
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_que_no_cubre_nadie_no_sale_hasta_anadir_una_que_la_cubra() {
        let mut s = State::default();
        s.preferencias.ed2k = false;
        let sale = |s: &State, c| se_ensena(s, Some(c));
        for c in Category::ALL {
            let de_serie = !consultor::fuentes_para(Some(c)).is_empty();
            s.preferencias.webs.clear();
            assert_eq!(sale(&s, c), de_serie, "{c:?} sin nada añadido");
            con_una_web(&mut s, Some(c));
            let cerrada = matches!(c, Category::Recursos | Category::Android);
            assert!(sale(&s, c) || cerrada && !de_serie, "{c:?} con una suya");
            // Apagada no cuenta, y la de otra cosa tampoco.
            s.preferencias.webs[0].apagado = true;
            assert_eq!(sale(&s, c), de_serie, "{c:?} con la suya apagada");
        }
        assert!(se_ensena(&s, None), "«Todo» está siempre");
    }

    #[test]
    fn con_ed2k_salen_las_que_cubre_y_lo_de_adultos_pide_una_suya() {
        let mut s = State::default();
        s.preferencias.ed2k = true;
        assert!(se_ensena(&s, Some(Category::Tv)) && se_ensena(&s, Some(Category::Anime)));
        let de_serie = !consultor::fuentes_para(Some(Category::Adult)).is_empty();
        assert_eq!(se_ensena(&s, Some(Category::Adult)), de_serie);
        // Una web que no dice de qué es no abre la de adultos; una que lo dice, sí.
        con_una_web(&mut s, None);
        assert_eq!(se_ensena(&s, Some(Category::Adult)), de_serie);
        con_una_web(&mut s, Some(Category::Adult));
        assert!(se_ensena(&s, Some(Category::Adult)));
        s.preferencias.adultos = Adultos::NoEnsenarlo;
        assert_eq!(se_ensena(&s, Some(Category::Adult)), de_serie);
    }
    /// En la pública no hay ninguna de serie que publique episodios: seguir una serie se ofrece al añadir quien los tenga.
    #[test]
    fn una_serie_solo_se_ofrece_seguir_si_alguien_la_mira() {
        let mut s = State::default();
        s.preferencias.ed2k = true;
        let r = crate::escenas::resultado(
            "Faro S01E02 1080p",
            undaload_sources::SourceKind::Ed2k,
            Category::Tv,
            1,
            9,
        );
        let de_serie = !consultor::fuentes_para(Some(Category::Tv)).is_empty();
        assert_eq!(serie_para_seguir(&s, &r).is_some(), de_serie);
        runtime::seguir_serie(&mut s, "Faro".to_owned());
        assert_eq!(runtime::sigue_serie(&s, "Faro"), de_serie);
        con_una_web(&mut s, Some(Category::Tv));
        assert!(serie_para_seguir(&s, &r).is_some());
        // La que ya se seguía se puede dejar aunque ya no la mire nadie.
        s.preferencias.webs.clear();
        s.preferencias.series = vec!["Faro".to_owned()];
        assert!(serie_para_seguir(&s, &r).is_some());
    }
    #[test]
    fn sin_nadie_a_quien_preguntar_se_dice_por_que_y_se_ofrece_anadir_una() {
        use crate::state::{Busqueda, Respuesta, SinPreguntar};
        use undaload_sources::SourceKind;

        for (por, dice) in [
            (SinPreguntar::PorLaVpn, "con la VPN o el proxy"),
            (SinPreguntar::NoArranca, "no arranca"),
            (SinPreguntar::Origen, "Ninguna de tus fuentes"),
        ] {
            let mut b = Busqueda {
                sin_preguntar: vec![(SourceKind::Ed2k, por)],
                ..Busqueda::default()
            };
            let dicho = b.sin_nadie().expect("no había a quién");
            assert!(dicho.contains(dice), "{por:?}: {dicho}");
            assert!(dicho.contains("añadirla como fuente") && b.lo_que_falta() == dicho);
            // Con alguien preguntado ya no se dice, conteste lo que conteste.
            b.fuentes = vec![(SourceKind::InternetArchive, Respuesta::Lista(0))];
            assert_eq!(b.sin_nadie(), None);
        }
    }
}
