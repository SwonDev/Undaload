//! Lo que el análisis ha apartado: qué es, por qué, y tirarlo o devolverlo a su sitio.

use std::path::PathBuf;
use std::sync::Arc;

use undaload_engines::manager::{Apartado, EngineManager};

use crate::errores::Sujeto;
use crate::runtime::{self, Buzon, Evento};
use crate::state::{Dialogo, State, Tono};

/// Lee la carpeta aparte: puede tener muchos archivos.
pub(crate) fn leer(motores: Arc<EngineManager>, carpeta: PathBuf, buzon: Buzon) {
    tokio::task::spawn_blocking(move || {
        let lista = motores
            .apartados(&carpeta)
            .map_err(undaload_engines::fallos::en_frase);
        buzon.enviar(Evento::Apartados(lista));
    });
}

/// Vuelve a mirar qué hay.
pub(crate) fn mirar(s: &State) {
    let Some(carpeta) = s.entorno.cuarentena() else {
        return;
    };
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    s.entorno
        .lanzar(async move { leer(motores, carpeta, buzon) });
}

pub(crate) fn recibir(s: &mut State, lista: Result<Vec<Apartado>, String>) {
    match lista {
        Ok(lista) => {
            // Con el último fuera no queda nada que enseñar.
            if lista.is_empty() && matches!(s.dialogo, Some(Dialogo::Cuarentena { .. })) {
                s.dialogo = None;
            }
            s.apartados = Some(lista);
        }
        Err(motivo) => s.avisar(
            Tono::Mal(Sujeto::LaApp),
            tf!("No se puede ver la cuarentena: {motivo}"),
        ),
    }
}

/// Abre el cuadro con lo que hay.
pub fn abrir(s: &mut State) {
    mirar(s);
    s.abrir(Dialogo::Cuarentena { devolver: None });
}

/// Pregunta antes de devolver uno a su sitio.
pub fn preguntar(s: &mut State, cual: Apartado) {
    if let Some(Dialogo::Cuarentena { devolver }) = &mut s.dialogo {
        *devolver = Some(cual);
    }
}

/// La persona ha dicho que sí, sabiendo lo que hace.
pub fn devolver(s: &mut State) {
    let Some(Dialogo::Cuarentena {
        devolver: Some(cual),
    }) = s.dialogo.take()
    else {
        return;
    };
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let fin = motores
            .recuperar_apartado(&cual)
            .await
            .map_err(undaload_engines::fallos::en_frase);
        let de = cual.de.as_ref().map(|d| d.infohash.clone());
        buzon.enviar(Evento::Devuelto(cual.nombre, de, fin));
    });
}

/// Ya está en su sitio, o no se ha podido.
pub(crate) fn devuelto(
    s: &mut State,
    nombre: &str,
    de: Option<String>,
    fin: Result<PathBuf, String>,
) {
    mirar(s);
    match fin {
        Ok(ruta) => {
            if let Some(id) = de.filter(|id| s.fila_por_id(id).is_some()) {
                runtime::analizar_otra_vez(s, &id);
            }
            let carpeta = ruta.parent().unwrap_or(&ruta);
            s.avisar_de(
                Tono::Bien,
                tf!(
                    "Devuelto a {}. Sigue sin ser de fiar",
                    crate::formato::ruta_visible(carpeta)
                ),
                nombre,
            );
        }
        Err(motivo) => s.avisar(Tono::Mal(Sujeto::llamado(nombre)), motivo),
    }
}

/// Lo manda a la Papelera.
pub fn tirar(s: &mut State, cual: Apartado) {
    let Some(carpeta) = s.entorno.cuarentena() else {
        return;
    };
    if let Some(lista) = &mut s.apartados {
        lista.retain(|a| a.sitio != cual.sitio);
    }
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let _ = tokio::task::spawn_blocking(move || {
            if let Err(e) = motores.tirar_apartado(&carpeta, &cual) {
                let motivo = undaload_engines::fallos::en_frase(e);
                buzon.enviar(Evento::NoSePudo(Sujeto::llamado(&cual.nombre), motivo));
            }
            // Si no se ha podido, vuelve a la lista.
            let lista = motores
                .apartados(&carpeta)
                .map_err(undaload_engines::fallos::en_frase);
            buzon.enviar(Evento::Apartados(lista));
        })
        .await;
    });
}
