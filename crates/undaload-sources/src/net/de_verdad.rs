//! Preguntar a una fuente ahora, y saber si se le ha preguntado. Lo que se contesta en una búsqueda puede salir de una copia de
//! hace un rato, y a la que lleva varios fallos se la deja descansar: ahí nadie le ha preguntado nada, y no se puede decir
//! que sí.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::source::SourceKind;

struct Pregunta {
    a: SourceKind,
    ha_salido: AtomicBool,
}

tokio::task_local! {
    static PREGUNTA: Arc<Pregunta>;
}

/// Hace esa consulta sin servirse de copias de lo que `a` contestó antes. Dice también si se le ha llegado a preguntar. Lo que se
/// haga en otra tarea no se ve desde aquí, y cuenta como que no, salvo que vaya con [`con_la_pregunta`].
pub async fn de_verdad<T>(a: SourceKind, consulta: impl Future<Output = T>) -> (T, bool) {
    let pregunta = Arc::new(Pregunta {
        a,
        ha_salido: AtomicBool::new(false),
    });
    let fin = PREGUNTA.scope(pregunta.clone(), consulta).await;
    (fin, pregunta.ha_salido.load(Ordering::Acquire))
}

/// Para la parte de una consulta que va en su propia tarea: si se está preguntando de verdad, lo que pida ella también cuenta.
pub fn con_la_pregunta<F: Future>(parte: F) -> impl Future<Output = F::Output> {
    let suya = PREGUNTA.try_with(Arc::clone).ok();
    async move {
        match suya {
            Some(pregunta) => PREGUNTA.scope(pregunta, parte).await,
            None => parte.await,
        }
    }
}

fn es_a(kind: SourceKind) -> Option<Arc<Pregunta>> {
    let suya = PREGUNTA.try_with(Arc::clone).ok()?;
    (suya.a == kind).then_some(suya)
}

/// ¿Se le está preguntando de verdad? Entonces no vale lo guardado.
pub(super) fn sin_copias(kind: SourceKind) -> bool {
    es_a(kind).is_some()
}

/// Se ha intentado llegar a ella.
pub(super) fn ha_salido(kind: SourceKind) {
    if let Some(suya) = es_a(kind) {
        suya.ha_salido.store(true, Ordering::Release);
    }
}
