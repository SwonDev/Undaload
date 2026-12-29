//! «Quiero verla»: una película que aún no está, o solo grabada en el cine. Se mira cada pocas horas y, en cuanto
//! hay una copia buena, se baja sola y deja de esperarse. Se guarda con lo demás que se sigue.

use std::sync::Arc;

use undaload_sources::publicacion::{Origen, nombre_llano};
use undaload_sources::{Category, obra};

use crate::consultor::{self, InfraRed};
use crate::eleccion;
use crate::motivo::Motivo;
use crate::personas::{self, Persona};
use crate::seguidos::{self, Seguidos};
use crate::seguimiento::{self, Fallo};
use crate::seguir_webs::Seguido;
use crate::state::{Resultado, State};

/// Lo que se ha visto de una en una vuelta.
#[derive(Debug)]
pub(crate) enum Hallada {
    /// Ya hay una buena.
    Esta(Box<Resultado>),
    /// Aún no, y por qué.
    AunNo(Motivo),
}

/// Pregunta a todas las fuentes de películas si ya hay una copia buena de esta.
pub(crate) async fn mirar(
    titulo: &str,
    año: Option<u16>,
    seguidos: &Seguidos,
    infra: &Arc<InfraRed>,
    ahora: i64,
) -> Hallada {
    let mut nombres = vec![titulo.to_owned()];
    nombres.extend(consultor::otros_nombres(titulo, infra).await.0);
    let indexadores = seguidos::abrir(seguidos).indexadores.clone();
    let mut tareas = tokio::task::JoinSet::new();
    for nombre in &nombres {
        let consulta = año.map_or_else(|| nombre.clone(), |a| format!("{nombre} {a}"));
        // Una publicación de una plataforma no es una copia de la película.
        let fuentes = consultor::fuentes_para(Some(Category::Movies));
        for kind in fuentes.into_iter().filter(|k| !k.es_plataforma()) {
            let (consulta, infra) = (consulta.clone(), infra.clone());
            tareas.spawn(async move {
                consultor::consultar(kind, &consulta, Some(Category::Movies), &infra).await
            });
        }
        if !indexadores.is_empty() {
            let consulta = consultor::consultar_indexadores(
                indexadores.clone(),
                consulta,
                Some(Category::Movies),
                infra.clone(),
            );
            tareas.spawn(async move { consulta.await.map(|lote| lote.resultados) });
        }
    }
    let (copias, contesto) = seguimiento::juntar(tareas).await;
    if !contesto {
        return Hallada::AunNo(Motivo::SinFuentes);
    }
    let (criterio, desde) = {
        let mut registro = seguidos::abrir(seguidos);
        let clave = suya(titulo, año).id();
        let hay = copias.iter().any(|r| es_ella(r, &nombres, año) && buena(r));
        // Se espera a una mejor desde que se ve la primera, no desde que se pidió.
        let desde = if hay {
            registro.episodio(&clave, ahora).desde
        } else {
            ahora
        };
        (registro.criterio.clone(), desde)
    };
    decidir(copias, &nombres, año, &criterio, desde, ahora)
}

fn decidir(
    mut copias: Vec<Resultado>,
    nombres: &[String],
    año: Option<u16>,
    criterio: &eleccion::Criterio,
    desde: i64,
    ahora: i64,
) -> Hallada {
    copias.retain(|r| es_ella(r, nombres, año));
    if copias.is_empty() {
        return Hallada::AunNo(Motivo::SinEstrenar);
    }
    copias.retain(buena);
    if copias.is_empty() {
        return Hallada::AunNo(Motivo::SoloMalas);
    }
    match seguimiento::resolver(&copias, criterio, desde, ahora) {
        Fallo::Bajar(mejor, true) => Hallada::Esta(Box::new(mejor.clone())),
        Fallo::Bajar(_, false) => Hallada::AunNo(Motivo::sin_idioma(criterio.idioma.as_deref())),
        Fallo::Esperar(_) => Hallada::AunNo(Motivo::Esperando),
        Fallo::Nada(motivo) => Hallada::AunNo(motivo),
    }
}

/// ¿Es esa película? Se tiene que llamar justo así y, si se sabe el año, ser de ese o del de al lado.
fn es_ella(r: &Resultado, nombres: &[String], año: Option<u16>) -> bool {
    let otra_cosa = matches!(
        r.hit.category,
        Category::Music | Category::Games | Category::Libros | Category::Adult | Category::Tv
    );
    let suyo = nombre_llano(&r.ficha.titulo);
    !otra_cosa
        && r.ficha.capitulo.is_none()
        && nombres.iter().any(|n| nombre_llano(n) == suyo)
        && año.is_none_or(|a| r.ficha.año.is_some_and(|b| (i64::from(a) - b).abs() <= 1))
}

/// Una que merece la pena: ni grabada en el cine, ni de las que se veían en DVD.
fn buena(r: &Resultado) -> bool {
    let p = eleccion::leida(r);
    let de_sala = p
        .origen
        .is_some_and(|o| o.de_sala() || o == Origen::Screener);
    let nitida = p.lineas.is_some_and(|l| l >= 720)
        || p.lineas.is_none()
            && matches!(
                p.origen,
                Some(Origen::Bluray | Origen::WebDl | Origen::WebRip | Origen::Remux)
            );
    !de_sala && nitida
}

fn suya(titulo: &str, año: Option<u16>) -> Seguido {
    Seguido::Pelicula {
        titulo: titulo.to_owned(),
        año,
    }
}

/// La película que se está buscando, si aún no hay una copia buena y no se espera ya. Sin el año no se sabe cuál
/// es, y bajar sola otra que se llama igual sería peor que no bajar nada.
#[must_use]
pub fn propuesta(s: &State) -> Option<(String, u16)> {
    let b = s.busqueda.as_ref().filter(|b| b.pendientes() == 0)?;
    if s.preferencias.privada || !matches!(b.categoria, None | Some(Category::Movies)) {
        return None;
    }
    let ficha = obra::leer(&b.texto, Category::Movies);
    let año = ficha.año.filter(|_| ficha.capitulo.is_none())?;
    let año = u16::try_from(año).ok()?;
    let titulo = ficha.titulo.trim().to_owned();
    let seguido = suya(&titulo, Some(año));
    let nombres: Vec<String> = [titulo.clone()]
        .into_iter()
        .chain(b.nombres.iter().cloned())
        .collect();
    let ya_hay = b
        .brutos
        .iter()
        .any(|r| es_ella(r, &nombres, Some(año)) && buena(r) && r.hit.seeders != Some(0));
    let ya_se_espera = s.preferencias.personas.iter().any(|p| p.id == seguido.id());
    (seguido.vale() && !ya_hay && !ya_se_espera && !la_tiene(s, &titulo, año))
        .then_some((titulo, año))
}

/// ¿Está ya en su Biblioteca?
fn la_tiene(s: &State, titulo: &str, año: u16) -> bool {
    let suyo = nombre_llano(titulo);
    s.biblioteca.fichas.iter().any(|f| {
        f.e.tirado == 0
            && f.obra.as_ref().is_some_and(|o| {
                !o.serie
                    && o.año.is_some_and(|a| a.abs_diff(año) <= 1)
                    && nombre_llano(&o.titulo) == suyo
            })
    })
}

/// «Avísame cuando salga Dune 3»: lo mismo, dicho en la conversación.
///
/// # Errors
/// Por qué no, para el modelo.
pub(crate) fn esperar_esa(s: &mut State, titulo: &str, año: u16) -> Result<(), &'static str> {
    let seguido = suya(titulo, Some(año));
    if s.preferencias.privada {
        return Err(
            "With private search on nothing is kept waiting: it would have to be written down.",
        );
    }
    if !seguido.vale() {
        return Err("That title cannot be waited for.");
    }
    if s.preferencias.personas.iter().any(|p| p.id == seguido.id()) {
        return Err("It is already being waited for.");
    }
    if la_tiene(s, titulo, año) {
        return Err("They already have it in the Library.");
    }
    esperar(s, titulo.to_owned(), año);
    Ok(())
}

/// «Quiero verla».
pub fn esperarla(s: &mut State) {
    if let Some((titulo, año)) = propuesta(s) {
        esperar(s, titulo, año);
    }
}

fn esperar(s: &mut State, titulo: String, año: u16) {
    let persona = Persona {
        id: suya(&titulo, Some(año)).id(),
        nombre: titulo,
        dato: tf!("Película de {año}"),
        desde: consultor::ahora(),
        bajar: true,
    };
    personas::seguir_a(s, persona);
}

/// ¿Es una película que se espera, y no alguien o algo que se sigue?
#[must_use]
pub fn es_una(id: &str) -> bool {
    matches!(Seguido::leer(id), Some(Seguido::Pelicula { .. }))
}

/// Ya se está bajando, o la persona la ha bajado desde su aviso: no hay nada más que esperar.
pub(crate) fn llego(s: &mut State, id: &str) {
    if !es_una(id) {
        return;
    }
    s.motivos_seguido.remove(id);
    {
        let mut registro = seguidos::abrir(&s.entorno.seguidos);
        registro.obras.remove(id);
        registro.episodios.remove(id);
        let suya = registro.por_guardar();
        s.entorno.en_fila(move || {
            // Si no se puede escribir queda un apunte de sobra, que no hace nada.
            let _ = suya.escribir();
        });
    }
    crate::runtime::preferir(s, |p| p.personas.retain(|x| x.id != id));
}

#[cfg(test)]
mod pruebas;
