//! En cuáles de las fuentes que trae la app se busca: todas, menos las que apague la persona.

use undaload_sources::SourceKind;

use crate::runtime;
use crate::state::State;

pub(crate) fn apagada(s: &State, kind: SourceKind) -> bool {
    s.preferencias.fuentes_apagadas.contains(kind.id())
}

/// Deja de buscar en esas, o vuelve a buscar.
pub(crate) fn encender(s: &mut State, cuales: &[SourceKind], si: bool) {
    runtime::preferir(s, |p| {
        for kind in cuales {
            let id = kind.id().to_owned();
            if si {
                p.fuentes_apagadas.remove(&id);
            } else {
                p.fuentes_apagadas.insert(id);
            }
        }
    });
}

pub(crate) fn alternar(s: &mut State, kind: SourceKind) {
    let si = apagada(s, kind);
    encender(s, &[kind], si);
}

/// La que se llama así, por el identificador con el que la conoce Undine.
pub(crate) fn de_id(id: &str) -> Option<SourceKind> {
    crate::consultor::FUENTES.into_iter().find(|k| k.id() == id)
}

/// Lo que se cuenta cuando no ha salido nada y hay fuentes apagadas que podrían tenerlo.
pub(crate) fn por_si_estaba_ahi(b: &crate::state::Busqueda) -> Option<String> {
    use crate::state::SinPreguntar;
    let apagadas = b.sin_preguntar.iter();
    let suyas = apagadas.filter(|(_, por)| *por == SinPreguntar::Apagada);
    match suyas.count() {
        0 => None,
        1 => Some(t!("No se ha buscado en una fuente que tienes apagada.").to_owned()),
        n => Some(tf!("No se ha buscado en {n} fuentes que tienes apagadas.")),
    }
}
