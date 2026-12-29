//! Cuánta gente comparte cada cosa: lo que aún no aparece en Descargas y el número comprobado en la lista.

use std::sync::Arc;

use undaload_engines::busca::{Busqueda, Cuenta};
use undaload_sources::{Category, SourceKind};

use super::resultado;
use crate::recuento::Cuenta as DeDonde;
use crate::state::{Alta, Busca, State};

/// Siempre la misma, para que las capturas salgan iguales.
const HORA: i64 = 1_798_372_800;

fn alta(titulo: &str, cuenta: Cuenta, sigue: bool) -> Alta {
    Alta {
        titulo: titulo.to_owned(),
        fallo: sigue.then(|| undaload_engines::salud::sin_nadie(&cuenta)),
        sigue,
        consulta: Some(titulo.to_owned()),
        busca: Busca(Arc::new(Busqueda::de_muestra(cuenta))),
        ..Alta::default()
    }
}

/// Cuatro que aún no se sabe qué traen: una recién pedida, una que nadie comparte, otra de la que hay una copia con gente
/// y una con gente que no contesta.
pub(super) fn buscando(s: &mut State) {
    super::descargas(s);
    s.aviso = None;
    s.altas.clear();
    let recien = Cuenta {
        rastreadores: 14,
        contestan: 9,
        lleva: 12,
        ..Cuenta::default()
    };
    let nadie = Cuenta {
        rastreadores: 17,
        contestan: 15,
        lleva: 4 * 60,
        vuelve_en: Some(3 * 60),
        ..Cuenta::default()
    };
    let callados = Cuenta {
        conocen: 3,
        semillas: 2,
        gente: 5,
        no_contesta: 5,
        lleva: 2 * 3600 + 600,
        vuelve_en: Some(15 * 60),
        ..nadie
    };
    let mut con_otra = alta("Tears of Steel (2012)", nadie, true);
    let mut otra = resultado(
        "Tears of Steel 2012 1080p",
        SourceKind::InternetArchive,
        Category::Movies,
        2,
        24,
    );
    otra.gente = DeDonde::Comprobada {
        decia: Some(31),
        cuando: HORA,
    };
    con_otra.otra = Some(Box::new(otra));
    for (clave, alta) in [
        ("a", alta("Sintel (2010)", recien, false)),
        ("b", alta("Cosmos Laundromat (2015)", nadie, true)),
        ("c", con_otra),
        ("d", alta("Elephants Dream (2006)", callados, true)),
    ] {
        s.altas.insert(clave.to_owned(), alta);
    }
}

/// La lista con el número de ahora, con el de la web donde no se ha podido comprobar y con una que ya no comparte nadie.
pub(super) fn comprobada(s: &mut State) {
    super::resultados(s);
    s.reordenar();
    let Some(b) = &mut s.busqueda else { return };
    for (i, r) in b.brutos.iter_mut().enumerate() {
        let decia = r.hit.seeders;
        r.gente = match i % 3 {
            0 => DeDonde::Comprobada {
                decia,
                cuando: HORA,
            },
            1 => DeDonde::SegunLaWeb,
            _ => {
                r.hit.seeders = decia.map(|n| if i == 2 { 0 } else { n / 2 });
                DeDonde::Comprobada {
                    decia,
                    cuando: HORA,
                }
            }
        };
    }
    s.reordenar();
}
