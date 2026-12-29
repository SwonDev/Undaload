//! La parte de la interfaz de lo que se sigue: apunta lo que se baja de cada episodio y, cuando sale
//! una copia claramente mejor, la trae, la comprueba y solo entonces manda la anterior a la Papelera.

use std::path::{Path, PathBuf};

use undaload_engines::convertir::{self, Medidas};
use undaload_sources::publicacion;

use crate::avisos_del_mac::{self, AvisoDelMac, Destino};
use crate::biblioteca::acciones::titulo_de_tirar;
use crate::biblioteca::{self, Noticia, acciones::Vuelta};
use crate::descarga::{self, Acceso, Situacion};
use crate::eleccion::{self, Criterio, Version};
use crate::errores::Sujeto;
use crate::novedades;
use crate::reglas::{self, LoNuevo};
use crate::runtime::{self, Evento};
use crate::seguidos::{self, Copia, Mejora, PLAZO_MEJORA};
use crate::seguimiento::{self, Ronda};
use crate::sitio;
use crate::state::{Resultado, State, Tono, Verificacion};
use crate::vista;

/// Pone al día lo que la tarea de fondo necesita saber para elegir.
pub(crate) fn al_dia(s: &State) {
    let libre = sitio::libre(s, None);
    let pantalla = crate::sistema::lineas_de_pantalla();
    let mut registro = seguidos::abrir(&s.entorno.seguidos);
    registro.criterio = Criterio {
        idioma: s.preferencias.costumbres.idioma.clone(),
        // Sin ventana no se puede preguntar por la pantalla: vale la que ya se sabía.
        pantalla: pantalla.unwrap_or(registro.criterio.pantalla),
        libre,
        ..Criterio::default()
    };
    registro.publicas.permiso = crate::biblioteca::averiguar::se_puede(s);
    registro.mejorar = s.preferencias.mejorar;
    registro.personas.clone_from(&s.preferencias.personas);
    registro.reglas.clone_from(&s.preferencias.reglas.todas);
    registro.indexadores = s.entorno.indexadores().to_vec();
    {
        registro.webs = crate::webs::encendidas(s);
    }
}

/// Lo que ha dado una vuelta: se avisa, se baja si así se pidió y se cambian las copias.
pub(crate) fn recibir(s: &mut State, ronda: Ronda) {
    s.motivos_seguido.extend(ronda.motivos);
    s.proximos.olvidar();
    // Lo que ya se está dando de alta de una vuelta anterior no se anuncia otra vez.
    let (bajables, sueltos): (Vec<_>, Vec<_>) = ronda
        .nuevos
        .into_iter()
        // Las que fallaron sí: se vuelven a intentar.
        .filter(|n| {
            s.altas
                .get(&n.resultado.clave())
                .is_none_or(|a| a.fallo.is_some() && !a.sigue)
        })
        .partition(|n| n.bajable);
    // Cada serie, como se haya dicho de ella.
    let como = |que: LoNuevo| -> Vec<Resultado> {
        let suyos = bajables.iter().map(|n| n.resultado.clone());
        suyos
            .filter(|r| {
                let serie = seguimiento::serie_de(r).unwrap_or_default();
                reglas::lo_nuevo_de(s, serie) == que
            })
            .collect()
    };
    let (solas, calladas) = (como(LoNuevo::Bajar), como(LoNuevo::Callar));
    // Un solo aviso: el segundo taparía al primero.
    let dichas = [como(LoNuevo::Avisar), solas.clone()].concat();
    novedades::llegan(s, &calladas);
    runtime::novedades(s, t!("Episodios nuevos"), &dichas);
    for r in &solas {
        novedades::bajar_sola(s, r, None);
    }
    let otros: Vec<Resultado> = sueltos.iter().map(|n| n.resultado.clone()).collect();
    runtime::novedades(s, t!("Hay episodios en otro idioma"), &otros);
    // Antes de darlo por avisado: si no, un cierre lo perdería. Si no se puede, la vuelta siguiente lo repite.
    let hay = !(bajables.is_empty() && sueltos.is_empty());
    let consta = hay.then(|| novedades::guardar(s, || ()));
    // Con el aviso ya dado se apunta; lo que se está bajando, cuando el motor conteste.
    let ahora = crate::consultor::ahora();
    for n in bajables.iter().chain(&sueltos) {
        if s.altas.contains_key(&n.resultado.clave()) {
            apuntar(s, &n.episodio, &n.resultado, &n.aviso);
        } else {
            seguidos::abrir(&s.entorno.seguidos).entregar(&n.episodio, &n.aviso, ahora);
        }
    }
    if let Some(consta) = consta {
        guardar(s, move || consta.ya());
    }
    for cambio in ronda.cambios {
        cambiar(s, &cambio.episodio, &cambio.resultado);
    }
}

/// Guarda el registro, si `vale`; si no se puede, se dice: lo apuntado se perdería al cerrar.
fn guardar(s: &State, vale: impl FnOnce() -> bool + Send + 'static) {
    let suya = seguidos::abrir(&s.entorno.seguidos).por_guardar();
    s.entorno.en_fila_y(
        move || if vale() { suya.escribir() } else { Ok(()) },
        |s, fin| {
            if let Err(error) = fin {
                s.avisar(
                    Tono::Mal(Sujeto::LaApp),
                    tf!(
                        "No se pudo guardar lo que sigues: {}. Al abrir de nuevo se repetirán avisos",
                        undaload_engines::fallos::en_frase(error)
                    ),
                );
            }
        },
    );
}

/// Se ha pedido bajar `r`: si es un episodio de algo que se sigue, queda apuntado.
pub(crate) fn al_bajar(s: &State, r: &Resultado) {
    let Some(serie) = seguimiento::serie_de(r).filter(|serie| runtime::sigue_serie(s, serie))
    else {
        return;
    };
    let Some(numero) = eleccion::leida(r).numero else {
        return;
    };
    let nombre = publicacion::nombre_llano(serie).join(" ");
    apuntar(s, &format!("{nombre} {}", numero.clave()), r, "");
}

/// Apunta que la copia que se tiene del episodio es esta, si no había otra en camino o en la lista.
fn apuntar(s: &State, episodio: &str, r: &Resultado, aviso: &str) {
    let idioma = s.preferencias.costumbres.idioma.clone();
    let ahora = crate::consultor::ahora();
    let mut registro = seguidos::abrir(&s.entorno.seguidos);
    let apuntado = registro.episodio(episodio, ahora);
    let en_camino = matches!(&apuntado.mejora, Mejora::EnCurso(c) if c.clave == r.clave());
    let tenida = apuntado
        .copia
        .as_ref()
        .and_then(|c| c.id.as_deref())
        .is_some_and(|id| s.fila_por_id(id).is_some());
    if en_camino || tenida {
        return;
    }
    apuntado.copia = Some(Copia {
        clave: r.clave(),
        id: None,
        version: Version::de(&eleccion::leida(r), idioma.as_deref()),
        cuando: ahora,
        aviso: aviso.to_owned(),
    });
    let suya = registro.por_guardar();
    s.entorno.en_fila(move || {
        // Si no se puede escribir, se dice al cerrar la vuelta o al aceptar el motor.
        let _ = suya.escribir();
    });
}

/// Cómo ha acabado una petición de descarga.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Fin<'a> {
    /// El motor la tiene, con este identificador.
    Aceptada(&'a str),
    /// No ha podido: se volverá a intentar.
    Fallida,
    /// La persona la canceló o la descartó.
    Cancelada,
}

/// Qué ha sido de la descarga del resultado `clave`.
pub(crate) fn al_dar_de_alta(s: &mut State, clave: &str, fin: Fin<'_>) {
    let id = match fin {
        Fin::Aceptada(id) => Some(id),
        Fin::Fallida | Fin::Cancelada => None,
    };
    let mut registro = seguidos::abrir(&s.entorno.seguidos);
    let mut cambiado = false;
    for episodio in registro.episodios.values_mut() {
        if let Mejora::EnCurso(nueva) = &mut episodio.mejora
            && nueva.clave == clave
        {
            match id {
                // La fuente puede dar otra ficha del mismo archivo: no hay nada que cambiar.
                Some(id) if episodio.copia.as_ref().and_then(|c| c.id.as_deref()) != Some(id) => {
                    nueva.id = Some(id.to_owned());
                }
                _ => episodio.mejora = Mejora::Usada,
            }
            cambiado = true;
        } else if episodio.copia.as_ref().is_some_and(|c| c.clave == clave) {
            // Lo que falló queda pendiente: sin identificador no cuenta como tenido ni como avisado.
            if matches!(fin, Fin::Fallida) {
                continue;
            }
            // Aceptada o cancelada, la persona ya sabe de él: el aviso está entregado.
            if let Some(copia) = episodio.copia.as_mut()
                && !copia.aviso.is_empty()
            {
                episodio.avisados.push(std::mem::take(&mut copia.aviso));
            }
            match (id, episodio.copia.as_mut()) {
                (Some(id), Some(copia)) => copia.id = Some(id.to_owned()),
                _ => episodio.copia = None,
            }
            cambiado = true;
        }
    }
    drop(registro);
    if cambiado {
        guardar(s, || true);
    }
}

/// ¿Se está viendo, o se dejó a medias, ahora o en otra sesión?
fn en_uso(s: &State, id: &str) -> bool {
    s.viendo.as_ref().is_some_and(|v| v.id == id)
        || s.aparte.as_ref().is_some_and(|a| a.id == id)
        || s.por_donde_iba
            .iter()
            .any(|((suya, _), vista)| suya == id && vista.segundo > 0.0)
        // Sin poder leer lo guardado, no se toca.
        || s.entorno.motores.vistas_para_copia().map_or(true, |vistas| {
            vistas.iter().any(|v| {
                v.infohash == id
                    && v.segundo > 0.0
                    && !s.por_donde_iba.contains_key(&(v.infohash.clone(), v.indice))
            })
        })
}

/// ¿Ha hecho suya la persona esa copia? La ha abierto, la ha marcado, la ha puesto en una colección o la ha
/// llevado a otro sitio. Esa no se cambia por ninguna. Nada mientras no se sabe.
fn es_suya(s: &State, id: &str) -> Option<bool> {
    let b = &s.biblioteca;
    if !b.cargada {
        return None;
    }
    let en_coleccion = |e: i64| b.colecciones.iter().any(|c| c.elementos.contains(&e));
    // Por una regla suya no es a mano.
    let por_regla = s.preferencias.reglas.aplicadas.contains_key(id);
    let movida = |ruta: &Path| s.entorno.motores.se_ha_movido(ruta).unwrap_or(true);
    let mut fichas = b
        .fichas
        .iter()
        .filter(|f| f.e.tirado == 0 && f.e.descarga.as_deref() == Some(id));
    Some(fichas.any(|f| {
        f.e.favorito
            || !f.e.etiquetas.is_empty()
            || en_coleccion(f.e.id)
            || biblioteca::avance(s, f).is_some()
            || (!por_regla && movida(&f.e.ruta))
    }))
}

/// Empieza a bajar una copia mejor, si de verdad se puede sin molestar.
fn cambiar(s: &mut State, episodio: &str, mejor: &Resultado) {
    if !s.preferencias.mejorar {
        return;
    }
    let apuntado = seguidos::abrir(&s.entorno.seguidos)
        .episodios
        .get(episodio)
        .cloned();
    let Some(tenida) = apuntado
        .filter(|e| e.mejora == Mejora::Ninguna)
        .and_then(|e| e.copia)
    else {
        return;
    };
    let Some(id) = tenida.id.as_deref() else {
        return;
    };
    // Si la persona la quitó, no se le trae otra; sin sitio para las dos, ya habrá otra vuelta.
    if s.fila_por_id(id)
        // Sin un análisis limpio de la que se tiene, la nueva tampoco lo tendría y quedarían dos.
        .is_none_or(|f| !f.terminada() || descarga::acceso(s, &f) != Acceso::Libre)
        || en_uso(s, id)
        || es_suya(s, id) != Some(false)
        || s.descarga_de(mejor).is_some()
        || sitio::no_cabe(s, mejor.hit.size, None).is_some()
    {
        return;
    }
    let idioma = s.preferencias.costumbres.idioma.clone();
    let nueva = Copia {
        clave: mejor.clave(),
        id: None,
        version: Version::de(&eleccion::leida(mejor), idioma.as_deref()),
        cuando: crate::consultor::ahora(),
        aviso: String::new(),
    };
    // Se apunta antes de pedirla: si la app se cierra a medias, se sabe que ya se intentó.
    let cuando = nueva.cuando;
    let suya = {
        let mut registro = seguidos::abrir(&s.entorno.seguidos);
        registro.episodio(episodio, cuando).mejora = Mejora::EnCurso(nueva);
        registro.por_guardar()
    };
    let (episodio, id, mejor) = (episodio.to_owned(), id.to_owned(), mejor.clone());
    s.entorno.en_fila_y(
        move || suya.escribir().is_ok(),
        move |s, consta| {
            if !consta {
                // Sin poder apuntarlo, al abrir de nuevo se podría intentar dos veces: no se empieza.
                let mut registro = seguidos::abrir(&s.entorno.seguidos);
                registro.episodio(&episodio, cuando).mejora = Mejora::Ninguna;
                return;
            }
            crate::fuera::heredar(s, &id, &mejor.clave());
            runtime::descargar_en(s, &mejor, None);
        },
    );
}

textos! { const SE_QUEDAN: &str = t!("Hay una copia mejor en Descargas. La que tenías la has abierto, marcado o movido: se quedan las dos"); }

/// Cómo está una mejora que se está trayendo.
enum Paso {
    /// Falta que acabe, que se analice o que dejen de ver la anterior.
    Esperar,
    /// No se cambia, y por qué si hay que decirlo: se queda la anterior.
    Dejar(Option<&'static str>),
    /// Lista: falta mirar que los dos vídeos sean lo que dicen.
    Comprobar(PathBuf, PathBuf),
}

fn paso(s: &State, vieja: &Copia, nueva: &Copia) -> Paso {
    let (Some(id), Some(anterior)) = (nueva.id.as_deref(), vieja.id.as_deref()) else {
        return Paso::Esperar;
    };
    // Sin la lista aún leída no se sabe qué hay.
    if s.filas().is_empty() {
        return Paso::Esperar;
    }
    // La persona quitó una de las dos: ya no hay nada que cambiar.
    let (Some(t), Some(vieja)) = (s.fila_por_id(id), s.fila_por_id(anterior)) else {
        return Paso::Dejar(None);
    };
    // Si el archivo de la nueva no está a la vista, la de antes es la única que hay.
    if !t.terminada()
        || !vieja.terminada()
        || matches!(descarga::situacion(s, &t), Situacion::SinArchivo(_))
    {
        return Paso::Esperar;
    }
    match s.verificaciones.get(id) {
        None | Some(Verificacion::Analizando) => Paso::Esperar,
        Some(v) if !vista::es_limpia(v) => Paso::Dejar(Some(t!(
            "La copia nueva no ha pasado el análisis: se queda la que tenías y la nueva sigue en \
             Descargas"
        ))),
        Some(_) if en_uso(s, anterior) => Paso::Esperar,
        Some(_) if es_suya(s, anterior).is_none() => Paso::Esperar,
        Some(_) if es_suya(s, anterior) == Some(true) => Paso::Dejar(Some(*SE_QUEDAN)),
        Some(_) => {
            let ruta = |id: &str| {
                let t = s.transferencias.iter().find(|t| t.infohash == id);
                t.and_then(|t| t.ruta.clone()).or_else(|| {
                    let d = s.registro.iter().find(|d| d.infohash == id);
                    d.and_then(|d| d.ruta.clone()).map(PathBuf::from)
                })
            };
            match (ruta(id), ruta(anterior)) {
                (Some(nueva), Some(antes)) => Paso::Comprobar(nueva, antes),
                _ => Paso::Esperar,
            }
        }
    }
}

/// Mira en qué están las mejoras en marcha. Se puede llamar las veces que haga falta.
pub(crate) fn rematar(s: &mut State) {
    let en_curso: Vec<(String, Copia, Copia)> = seguidos::abrir(&s.entorno.seguidos)
        .episodios
        .iter()
        .filter_map(|(clave, e)| match (&e.copia, &e.mejora) {
            (Some(vieja), Mejora::EnCurso(nueva)) => {
                Some((clave.clone(), vieja.clone(), nueva.clone()))
            }
            _ => None,
        })
        .collect();
    for (episodio, vieja, nueva) in en_curso {
        // Una mejora que no acaba en dos semanas se deja, y las dos copias se quedan.
        let caducada = crate::consultor::ahora() - nueva.cuando > PLAZO_MEJORA;
        match paso(s, &vieja, &nueva) {
            Paso::Comprobar(ruta, antes) => {
                if s.comprobando_mejoras.insert(episodio.clone()) {
                    comprobar(s, episodio, nueva.version.lineas, ruta, antes);
                }
            }
            Paso::Dejar(motivo) => {
                dar_por_usada(s, &episodio);
                if let Some(motivo) = motivo {
                    s.avisar(Tono::Mal(Sujeto::llamado(&episodio)), motivo);
                }
            }
            Paso::Esperar if caducada => dar_por_usada(s, &episodio),
            Paso::Esperar => {}
        }
    }
}

fn dar_por_usada(s: &mut State, episodio: &str) {
    let mut registro = seguidos::abrir(&s.entorno.seguidos);
    if let Some(e) = registro.episodios.get_mut(episodio) {
        e.mejora = Mejora::Usada;
    }
    drop(registro);
    guardar(s, || true);
}

/// Lo que ha dado abrir los dos vídeos.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Veredicto {
    /// La nueva es lo que decía.
    Vale,
    /// No lo es.
    NoEs,
    /// No se han podido abrir: no se toca nada y se vuelve a mirar al abrir la app.
    NoSeSabe,
}

/// Abre la nueva y la anterior con el conversor de la app.
fn comprobar(s: &State, episodio: String, lineas: u32, nueva: PathBuf, antes: PathBuf) {
    let componentes = s.entorno.componentes().cloned();
    let buzon = s.entorno.buzon();
    s.entorno.runtime.spawn(async move {
        let medida = convertir::medir(&nueva, componentes.as_ref()).await;
        let anterior = convertir::medir(&antes, componentes.as_ref()).await;
        let veredicto = match (medida, anterior) {
            (Ok(nueva), Ok(antes)) if es_lo_que_dice(lineas, &nueva, &antes) => Veredicto::Vale,
            (Ok(_), Ok(_)) => Veredicto::NoEs,
            _ => Veredicto::NoSeSabe,
        };
        buzon.enviar(Evento::MejoraComprobada(episodio, veredicto));
    });
}

/// ¿Es un solo vídeo entero, de la resolución que anunciaba? La anterior también tiene que ser uno
/// solo: mandar a la Papelera una temporada entera por un capítulo no tiene vuelta.
fn es_lo_que_dice(lineas: u32, nueva: &Medidas, anterior: &Medidas) -> bool {
    // Un vídeo panorámico pierde líneas y uno antiguo, columnas: basta con cumplir una de las dos.
    let (ancho, alto) = match lineas {
        2160.. => (3600, 2000),
        1080.. => (1800, 1000),
        720.. => (1200, 680),
        _ => (0, 0),
    };
    let nitida = nueva.ancho >= ancho || nueva.alto >= alto;
    let entera = nueva
        .duracion
        .zip(anterior.duracion)
        .is_some_and(|(n, v)| n >= v * 0.9);
    nueva.videos == 1 && anterior.videos == 1 && nitida && entera
}

/// El resultado de mirar el vídeo nuevo: si vale, la anterior va a la Papelera.
pub(crate) fn comprobada(s: &mut State, episodio: &str, veredicto: Veredicto) {
    // Lo que no se pudo abrir se queda apuntado como comprobándose: no se insiste en esta sesión.
    if veredicto == Veredicto::NoSeSabe {
        return;
    }
    s.comprobando_mejoras.remove(episodio);
    let apuntado = seguidos::abrir(&s.entorno.seguidos)
        .episodios
        .get(episodio)
        .cloned();
    let Some((Some(vieja), Mejora::EnCurso(nueva))) = apuntado.map(|e| (e.copia, e.mejora)) else {
        return;
    };
    if veredicto == Veredicto::NoEs {
        dar_por_usada(s, episodio);
        // La trajo la app sin que nadie la pidiera: no se deja ocupando sitio, si nadie la ha tocado.
        let sobra = nueva
            .id
            .filter(|id| !en_uso(s, id) && es_suya(s, id) == Some(false));
        s.avisar(Tono::Mal(Sujeto::llamado(episodio)), if sobra.is_some() {
                t!("La copia nueva no era lo que decía: se queda la que tenías y la nueva va a la Papelera")
            } else {
                t!("La copia nueva no era lo que decía: la que tenías se queda, y la nueva sigue en Descargas")
            });
        if let Some(id) = sobra {
            let motores = s.entorno.motores.clone();
            let (pulso, buzon) = (s.entorno.pulso.clone(), s.entorno.buzon());
            let titulo = titulo_de_tirar(s, &id);
            let episodio = episodio.to_owned();
            s.entorno.runtime.spawn(async move {
                if let Err(e) = motores.tirar_descarga(&titulo, &id).await {
                    buzon.enviar(Evento::NoSePudo(
                        Sujeto::Llamado(episodio),
                        undaload_engines::fallos::en_frase(e),
                    ));
                }
                buzon.enviar(Evento::Biblioteca(Noticia::Tirado));
                pulso.notify_one();
            });
        }
        return;
    }
    let Some(anterior) = vieja.id else {
        return;
    };
    // Puede haberse puesto a verla mientras se comprobaba.
    if en_uso(s, &anterior) {
        return;
    }
    if es_suya(s, &anterior) != Some(false) {
        dar_por_usada(s, episodio);
        s.avisar_de(Tono::Bien, *SE_QUEDAN, episodio);
        return;
    }
    {
        let mut registro = seguidos::abrir(&s.entorno.seguidos);
        if let Some(e) = registro.episodios.get_mut(episodio) {
            e.copia = Some(nueva);
            e.mejora = Mejora::Usada;
        }
    }
    guardar(s, || true);
    let motores = s.entorno.motores.clone();
    let buzon = s.entorno.buzon();
    let pulso = s.entorno.pulso.clone();
    let episodio = episodio.to_owned();
    s.entorno.runtime.spawn(async move {
        let titulo = titulo_de(&episodio);
        let fin = motores.tirar_descarga(&titulo, &anterior).await;
        let fin = fin.map(|hecho| hecho.apunte);
        buzon.enviar(Evento::Biblioteca(Noticia::Tirado));
        buzon.enviar(Evento::MejoraHecha(
            episodio,
            fin.map_err(undaload_engines::fallos::en_frase),
        ));
        pulso.notify_one();
    });
}

/// Cómo se llama en lo que se puede deshacer.
fn titulo_de(episodio: &str) -> String {
    tf!(
        "Cambiar «{}» por una copia mejor",
        crate::formato::titulo(episodio)
    )
}

/// La anterior ya está en la Papelera, o no se ha podido llevar. `fin` lleva el apunte con el que vuelve.
pub(crate) fn hecha(s: &mut State, episodio: &str, fin: Result<i64, String>) {
    match fin {
        Ok(apunte) => {
            let titulo = titulo_de(episodio);
            biblioteca::acciones::apilar(s, Vuelta::Diario { apunte, titulo });
            let (cual, dicho) = (
                crate::formato::titulo(episodio),
                t!("Cambiado por una copia mejor; la anterior está en la Papelera"),
            );
            // Puede haber pasado con la ventana cerrada.
            if s.preferencias.avisar {
                let nueva = seguidos::abrir(&s.entorno.seguidos)
                    .episodios
                    .get(episodio)
                    .and_then(|e| e.copia.as_ref()?.id.clone());
                let reservada = crate::fuera::se_calla(s, || avisos_del_mac::es_de_adultos(&cual))
                    || nueva.is_some_and(|id| crate::fuera::se_pidio_en_privado(s, &id));
                let (titulo, cuerpo) = if reservada {
                    (
                        t!("Hay una copia mejor"),
                        t!("La anterior está en la Papelera"),
                    )
                } else {
                    (dicho, &*cual)
                };
                let aviso = AvisoDelMac::nuevo("mejora", titulo, cuerpo, Destino::Descargas);
                crate::sistema::avisar(s.permiso_avisos, &aviso);
            }
            s.avisar_con_vuelta(dicho, cual);
        }
        Err(motivo) => s.avisar(
            Tono::Mal(Sujeto::llamado(episodio)),
            tf!("Tienes la copia mejor, pero la anterior sigue: {motivo}"),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::seguimiento::Novedad;

    fn medidas(ancho: u32, alto: u32, duracion: f64, videos: usize) -> Medidas {
        Medidas {
            ancho,
            alto,
            duracion: Some(duracion),
            videos,
            idiomas: vec![],
        }
    }

    fn ronda() -> Ronda {
        let resultado = crate::escenas::resultado(
            "Silo S03E04 1080p",
            undaload_sources::SourceKind::DE_MUESTRA_CON_SERIES,
            undaload_sources::Category::Tv,
            1,
            10,
        );
        Ronda {
            nuevos: vec![Novedad {
                episodio: "silo s03e04".to_owned(),
                resultado,
                bajable: true,
                aviso: "silo s03e04".to_owned(),
            }],
            ..Ronda::default()
        }
    }

    /// Lo recibe y espera a que se escriba, que va por detrás, y a lo que diga el disco.
    fn recibir_y_escribir(s: &mut State) {
        recibir(s, ronda());
        s.entorno.fin_de_la_fila().recv().expect("escrito");
        while let Some(evento) = s.entorno.siguiente_evento() {
            runtime::aplicar(s, evento);
        }
    }

    #[test]
    fn el_aviso_se_apunta_al_recibirlo_y_si_no_se_puede_guardar_se_dice() {
        let carpeta = std::env::temp_dir().join(format!("undaload-recibir-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).expect("carpeta temporal");
        let mut s = State::default();
        let ruta = carpeta.join("seguidos.json");
        seguidos::abrir(&s.entorno.seguidos).leer(Some(&ruta));
        recibir_y_escribir(&mut s);
        let mut otra_vez = seguidos::Registro::default();
        otra_vez.leer(Some(&ruta));
        assert_eq!(otra_vez.episodios["silo s03e04"].avisados, ["silo s03e04"]);
        assert_eq!(s.novedades.len(), 1);
        // Una ruta dentro de un archivo no se puede escribir.
        std::fs::write(carpeta.join("estorbo"), b"x").expect("archivo");
        seguidos::abrir(&s.entorno.seguidos).leer(Some(&carpeta.join("estorbo/seguidos.json")));
        recibir_y_escribir(&mut s);
        let aviso = s.aviso.as_ref().expect("aviso");
        assert!(
            aviso.texto.contains("No se pudo guardar"),
            "{}",
            aviso.texto
        );
        let _ = std::fs::remove_dir_all(carpeta);
    }

    /// Con una copia en la Biblioteca y otra mejor recién bajada.
    fn con_mejora() -> State {
        let mut s = State::default();
        let e = undaload_engines::store::Elemento {
            id: 1,
            ruta: "/yo/Undaload/Silo S03E04.mkv".into(),
            descarga: Some("vieja".into()),
            bajado: true,
            ..Default::default()
        };
        let l = biblioteca::Lectura::de(&e.ruta, false, &["/yo/Undaload".into()]);
        let fichas = vec![biblioteca::Ficha::nueva(e, l)];
        s.biblioteca.poner_fichas(std::sync::Arc::new(fichas));
        let copia = |id: &str| Copia {
            clave: id.to_owned(),
            id: Some(id.to_owned()),
            ..Copia::default()
        };
        let mut registro = seguidos::abrir(&s.entorno.seguidos);
        let suyo = registro.episodio("silo s03e04", 1);
        suyo.copia = Some(copia("vieja"));
        suyo.mejora = Mejora::EnCurso(copia("nueva"));
        drop(registro);
        s
    }

    #[test]
    fn lo_que_la_persona_ha_hecho_suyo_no_se_cambia() {
        type Hacer = fn(&mut State);
        let casos: [(&str, Hacer, &str); 5] = [
            ("sin tocar", |_| {}, "nueva"),
            (
                "favorita",
                |s| s.biblioteca.retocar(&[1], |e| e.favorito = true),
                "vieja",
            ),
            (
                "con etiqueta",
                |s| {
                    s.biblioteca
                        .retocar(&[1], |e| e.etiquetas = vec!["Rojo".into()])
                },
                "vieja",
            ),
            (
                "en una colección",
                |s| {
                    s.biblioteca.colecciones = vec![undaload_engines::store::Coleccion {
                        id: 1,
                        nombre: "Las mías".into(),
                        elementos: vec![1],
                        regla: None,
                    }];
                },
                "vieja",
            ),
            (
                "vista",
                |s| {
                    let ruta = Path::new("/yo/Undaload/Silo S03E04.mkv");
                    let clave = crate::continuar::clave_de_visto("vieja", ruta);
                    let visto = undaload_engines::store::Visto {
                        visto: true,
                        cuando: 1,
                        ..Default::default()
                    };
                    s.vistos.poner_de_muestra([(clave, visto)]);
                },
                "vieja",
            ),
        ];
        for (caso, hacer, queda) in casos {
            let mut s = con_mejora();
            hacer(&mut s);
            comprobada(&mut s, "silo s03e04", Veredicto::Vale);
            let registro = seguidos::abrir(&s.entorno.seguidos);
            let suyo = &registro.episodios["silo s03e04"];
            assert_eq!(suyo.mejora, Mejora::Usada, "{caso}");
            let copia = suyo.copia.as_ref().and_then(|c| c.id.as_deref());
            assert_eq!(copia, Some(queda), "{caso}");
            let dicho = s
                .aviso
                .as_ref()
                .is_some_and(|a| a.texto.contains("se quedan las dos"));
            assert_eq!(dicho, queda == "vieja", "{caso}");
        }
    }

    #[test]
    fn el_cambio_se_dice_en_el_momento_y_se_puede_deshacer() {
        let mut s = con_mejora();
        hecha(&mut s, "silo s03e04", Ok(7));
        let aviso = s.aviso.as_ref().expect("se dice");
        assert_eq!(aviso.lleva, Some(crate::errores::Lleva::Deshacer));
        let ultima = s.biblioteca.vueltas.last();
        assert!(matches!(ultima, Some(Vuelta::Diario { apunte: 7, .. })));
    }

    #[test]
    fn solo_vale_un_video_entero_de_lo_que_anunciaba() {
        let antes = medidas(1280, 720, 3_000.0, 1);
        assert!(es_lo_que_dice(
            1080,
            &medidas(1920, 800, 2_990.0, 1),
            &antes
        ));
        let sin_duracion = Medidas {
            duracion: None,
            ..antes.clone()
        };
        for (nueva, anterior) in [
            // Dice 1080 y es 720.
            (medidas(1280, 720, 3_000.0, 1), antes.clone()),
            // Una muestra de dos minutos.
            (medidas(1920, 1080, 120.0, 1), antes.clone()),
            // La anterior traía la temporada entera.
            (
                medidas(1920, 1080, 3_000.0, 1),
                medidas(1280, 720, 3_000.0, 8),
            ),
            (medidas(1920, 1080, 3_000.0, 2), antes.clone()),
            // Sin saber cuánto dura la anterior no se puede asegurar nada.
            (medidas(1920, 1080, 3_000.0, 1), sin_duracion),
        ] {
            assert!(
                !es_lo_que_dice(1080, &nueva, &anterior),
                "{nueva:?} {anterior:?}"
            );
        }
    }

    #[test]
    fn lo_que_fallo_se_vuelve_a_intentar_hasta_que_la_persona_lo_descarta() {
        let mut s = State {
            preferencias: crate::preferencias::Preferencias {
                bajar_series: true,
                ..Default::default()
            },
            ..State::default()
        };
        recibir(&mut s, ronda());
        let clave = ronda().nuevos[0].resultado.clave();
        al_dar_de_alta(&mut s, &clave, Fin::Fallida);
        if let Some(alta) = s.altas.get_mut(&clave) {
            alta.fallo = Some("sin conexión".to_owned());
        }
        assert!(
            seguidos::abrir(&s.entorno.seguidos).episodios["silo s03e04"]
                .avisados
                .is_empty()
        );
        // La vuelta siguiente la vuelve a pedir.
        recibir(&mut s, ronda());
        assert!(s.altas[&clave].fallo.is_none());
        runtime::cancelar_alta(&mut s, &clave);
        let registro = seguidos::abrir(&s.entorno.seguidos);
        assert_eq!(registro.episodios["silo s03e04"].avisados, ["silo s03e04"]);
    }

    #[test]
    fn lo_cancelado_no_vuelve_en_la_vuelta_siguiente() {
        let mut s = State {
            preferencias: crate::preferencias::Preferencias {
                bajar_series: true,
                ..Default::default()
            },
            ..State::default()
        };
        recibir(&mut s, ronda());
        let clave = ronda().nuevos[0].resultado.clave();
        assert!(s.altas.contains_key(&clave));
        runtime::cancelar_alta(&mut s, &clave);
        let registro = seguidos::abrir(&s.entorno.seguidos);
        assert_eq!(registro.episodios["silo s03e04"].avisados, ["silo s03e04"]);
    }

    /// Con la descarga automática apagada para todas, una serie puede bajarse sola; y al revés, otra puede callar.
    #[test]
    fn cada_serie_hace_lo_que_se_dijo_de_ella() {
        for (de_todas, suyo, baja, avisa) in [
            (false, None, false, true),
            (false, Some(LoNuevo::Bajar), true, true),
            (true, Some(LoNuevo::Avisar), false, true),
            (true, Some(LoNuevo::Callar), false, false),
        ] {
            let mut s = State::default();
            s.preferencias.bajar_series = de_todas;
            if let Some(que) = suyo {
                reglas::elegir_lo_nuevo(&mut s, "SILO", que);
            }
            recibir(&mut s, ronda());
            let caso = format!("{de_todas} {suyo:?}");
            assert_eq!(!s.altas.is_empty(), baja, "{caso}");
            assert_eq!(s.aviso.is_some(), avisa, "{caso}");
            assert_eq!(s.novedades.len(), 1, "siempre queda a la vista: {caso}");
        }
    }
}
