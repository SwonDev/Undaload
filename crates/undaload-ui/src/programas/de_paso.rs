//! Lo que publican los primeros programas de GitHub y GitLab que salen al buscar, para que su botón diga desde el principio
//! si se instalan. Se mira detrás, de uno en uno y cuando la lista ya se ha asentado: de lo que ya se preguntó hoy no
//! se vuelve a preguntar, y de lo demás solo si a cada servicio le quedan preguntas de sobra.

use std::collections::HashSet;
use std::collections::hash_map::{DefaultHasher, Entry};
use std::hash::{Hash as _, Hasher as _};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use undaload_sources::SourceKind;
use undaload_sources::abierto::{Proyecto, Version};
use undaload_sources::category::Category;

use super::visto::{self, Toca};
use crate::agrupar::Linea;
use crate::consultor;
use crate::runtime::Evento;
use crate::state::{Pantalla, Resultado, State};

/// De cuántos se pregunta en una búsqueda.
const PREGUNTAS: usize = 5;
/// Hasta dónde se mira si de alguno ya se sabe.
const FILAS: usize = 60;

/// Lo que se recuerda de esto.
#[derive(Debug, Default)]
pub(crate) struct DePaso {
    /// La búsqueda en la que se está. La comparte quien pregunta: si cambia, lo deja.
    busqueda: Arc<AtomicU64>,
    /// Qué filas se vieron la última vez: mientras sean esas no hay nada que mirar.
    filas: Option<u64>,
    /// Los que ya se han mirado en esta búsqueda, sepa o no qué publican.
    mirados: HashSet<String>,
    preguntas: usize,
    en_marcha: bool,
    /// Los que se saben solo por aquí. Lo que ocupan no se enseña hasta abrir su ficha: movería lo que hay detrás.
    sin_abrir: HashSet<String>,
}

impl DePaso {
    /// ¿Se sabe por aquí, y la persona no ha abierto aún su ficha?
    pub(crate) fn sin_abrir(&self, clave: &str) -> bool {
        self.sin_abrir.contains(clave)
    }

    /// Ha abierto su ficha.
    pub(super) fn abierto(&mut self, clave: &str) {
        self.sin_abrir.remove(clave);
    }
}

/// Uno del que hay que saber qué publica.
#[derive(Debug)]
pub(super) struct Falta {
    pub(super) clave: String,
    pub(super) proyecto: Proyecto,
    /// Está entre los primeros: se le puede preguntar.
    pub(super) preguntar: bool,
}

/// Los de GitHub y GitLab, por el orden en que se ven.
fn en_la_lista(s: &State) -> impl Iterator<Item = (&Resultado, &Proyecto)> {
    let filas = s.lineas.iter().filter_map(|l| match l {
        Linea::Obra(g) => s.resultados.get(s.grupos.get(*g)?.recomendada),
        _ => None,
    });
    filas.take(FILAS).filter_map(|r| {
        let p = r.proyecto.as_ref()?;
        let suyo = matches!(p.forja, SourceKind::GitHub | SourceKind::GitLab)
            && r.hit.category == Category::Programas;
        suyo.then_some((r, p))
    })
}

/// De cuáles falta saberlo. Se pregunta por los cinco primeros, y si de alguno ya se sabe no se busca otro en su lugar.
pub(super) fn los_que_faltan(s: &State) -> Vec<Falta> {
    let suyo = &s.programas.de_paso;
    let mut quedan = PREGUNTAS.saturating_sub(suyo.preguntas);
    let mut faltan = Vec::new();
    for (i, (r, p)) in en_la_lista(s).enumerate() {
        let clave = r.clave();
        if s.versiones.contains_key(&clave)
            || suyo.mirados.contains(&clave)
            || r.aviso.is_some()
            || visto::que_toca(s, r) != Some(Toca::Descargar)
        {
            continue;
        }
        let preguntar = i < PREGUNTAS && quedan > 0;
        quedan -= usize::from(preguntar);
        faltan.push(Falta {
            clave,
            proyecto: p.clone(),
            preguntar,
        });
    }
    faltan
}

/// Se mira en cada vuelta de la app: casi siempre no hay nada que hacer.
pub(crate) fn latir(s: &mut State) {
    let Some(b) = &s.busqueda else { return };
    // Hasta que se asienta, los primeros aún no son los primeros, y las fuentes están preguntando.
    let quieta = b.asentada && b.pendientes() == 0 && !b.afinando;
    if !quieta || s.pantalla != Pantalla::Buscar || s.programas.de_paso.en_marcha {
        return;
    }
    let id = b.id;
    let mut firma = DefaultHasher::new();
    id.hash(&mut firma);
    en_la_lista(s).for_each(|(_, p)| p.id.hash(&mut firma));
    let filas = Some(firma.finish());
    if s.programas.de_paso.filas == filas {
        return;
    }
    let suyo = &mut s.programas.de_paso;
    if suyo.busqueda.swap(id, Ordering::Relaxed) != id {
        suyo.mirados.clear();
        suyo.preguntas = 0;
    }
    suyo.filas = filas;
    let faltan = los_que_faltan(s);
    if faltan.is_empty() {
        return;
    }
    let suyo = &mut s.programas.de_paso;
    suyo.en_marcha = true;
    suyo.mirados.extend(faltan.iter().map(|f| f.clave.clone()));
    suyo.preguntas += faltan.iter().filter(|f| f.preguntar).count();
    let ahora = suyo.busqueda.clone();
    let (infra, buzon) = (s.entorno.infra(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let mut por_preguntar = Vec::new();
        for f in faltan {
            match consultor::version_recordada(&f.proyecto, &infra) {
                Some(version) => buzon.enviar(Evento::VersionDePaso(Some((f.clave, version)))),
                None if f.preguntar => por_preguntar.push(f),
                None => {}
            }
        }
        for f in por_preguntar {
            if ahora.load(Ordering::Relaxed) != id {
                break;
            }
            // Si no contesta, se queda como estaba: al abrir su ficha se pregunta, y ahí se dice qué pasa.
            if let Some(version) = consultor::version_si_sobra(&f.proyecto, &infra).await {
                buzon.enviar(Evento::VersionDePaso(Some((f.clave, version))));
            }
        }
        buzon.enviar(Evento::VersionDePaso(None));
    });
}

/// Llega lo que publica uno, o que ya no se va a mirar ninguno más.
pub(crate) fn recibir(s: &mut State, que: Option<(String, Option<Version>)>) {
    let suyo = &mut s.programas.de_paso;
    let Some((clave, version)) = que else {
        suyo.en_marcha = false;
        // La lista puede haber cambiado entre tanto.
        suyo.filas = None;
        // Los que no sirven en este Mac van al final cuando se vuelva a ordenar. Lo que se está mirando no salta.
        s.marcar_reordenar();
        return;
    };
    // Lo que se preguntó al abrir su ficha manda, también si aún no ha contestado.
    if let Entry::Vacant(hueco) = s.versiones.entry(clave) {
        suyo.sin_abrir.insert(hueco.key().clone());
        hueco.insert(Some(Ok(version)));
    }
}
