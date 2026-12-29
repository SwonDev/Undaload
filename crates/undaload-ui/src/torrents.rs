//! Lo que se le pide a un torrent desde su ficha y lo que se trae de otros programas.

use std::collections::HashSet;
use std::future::Future;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, PoisonError};
use std::time::Duration;

use rune::{TextEdit, Tx};
use undaload_brain::acciones::EnDescarga;
use undaload_engines::descomprimir::Marcha;
use undaload_engines::emule::{self, Perfil};
use undaload_engines::importar::{self, Examen};
use undaload_engines::manager::EngineManager;
use undaload_engines::rqbit::LimitesTorrent;
use undaload_engines::store::ReglaCompartir;
use undaload_engines::{EngineKind, EstadoDescarga};

use crate::descarga::{self, Situacion};
use crate::errores::Sujeto;
use crate::formato;
use crate::runtime::{self, Evento};
use crate::state::{DeOtros, Dialogo, EnOtros, Pantalla, State, Tono, Traida};

textos! { const MOVIENDO: &str = t!("Moviendo los datos"); }

/// Llevarse lo de la carpeta de descargas de antes.
#[derive(Clone, Debug, Default)]
pub struct Mudando {
    /// Cuántas van.
    pub van: usize,
    /// Cuántas son; ninguna, si aún no se sabe.
    pub son: usize,
    /// Cómo va la que se está copiando a otro disco.
    pub marcha: Arc<Marcha>,
}

impl Mudando {
    /// «Moviendo la 3 de 23 · 42 %».
    pub fn dicho(&self) -> String {
        if self.son == 0 {
            return t!("Moviendo").to_owned();
        }
        let cual = (self.van + 1).min(self.son);
        let parte = match self.marcha.parte() {
            _ if self.marcha.rematando() => t!(" · comprobando la copia").to_owned(),
            Some(parte) => tf!(" · {:.0} %", parte * 100.0),
            None => String::new(),
        };
        tf!("Moviendo la {cual} de {}{parte}", self.son)
    }
}

/// Lanza un cambio en un torrent; mientras dura, la ficha lo dice y no admite otro. Lo que salga
/// bien se cuenta con su frase, si la tiene.
pub(crate) fn cambiar<F, Fut>(s: &mut State, id: &str, haciendo: &'static str, operacion: F)
where
    F: FnOnce(Arc<EngineManager>, String) -> Fut + Send + 'static,
    Fut: Future<Output = Result<Option<String>, String>> + Send,
{
    if s.cambiando.contains_key(id) {
        return;
    }
    s.cambiando.insert(id.to_owned(), haciendo);
    let motores = s.entorno.motores();
    let buzon = s.entorno.buzon();
    let pulso = s.entorno.pulso.clone();
    let id = id.to_owned();
    s.entorno.lanzar(async move {
        let fin = operacion(motores, id.clone()).await;
        buzon.enviar(Evento::Cambiado(id, fin));
        pulso.notify_one();
    });
}

/// Ha terminado un cambio.
pub(crate) fn cambiado(s: &mut State, id: &str, fin: Result<Option<String>, String>) {
    s.cambiando.remove(id);
    s.moviendo.remove(id);
    s.ultimo_cambio = Some((id.to_owned(), fin.is_ok()));
    match fin {
        Ok(Some(frase)) => s.avisar(Tono::Bien, frase),
        Ok(None) => {}
        Err(motivo) => {
            s.avisar(Tono::Mal(Sujeto::descarga(id)), motivo);
        }
    }
}

/// Cuándo deja de compartirse.
pub fn fijar_regla(s: &mut State, id: &str, regla: ReglaCompartir) {
    cambiar(s, id, t!("Guardando"), move |motores, id| async move {
        motores
            .fijar_regla(&id, regla)
            .await
            .map(|()| None)
            .map_err(undaload_engines::fallos::en_frase)
    });
}

/// Límites de velocidad propios.
pub fn fijar_limites(s: &mut State, id: &str, limites: LimitesTorrent) {
    cambiar(
        s,
        id,
        t!("Cambiando el límite"),
        move |motores, id| async move {
            motores
                .fijar_limites(&id, limites)
                .await
                .map(|()| None)
                .map_err(undaload_engines::fallos::en_frase)
        },
    );
}

/// Pregunta antes de mandar un archivo de la ficha abierta a la Papelera.
pub fn preguntar_quitar_archivo(s: &mut State, indice: usize) {
    let (Some(id), Some(Ok(detalle))) = (&s.descarga_abierta, &s.detalle) else {
        return;
    };
    let Some(archivo) = detalle.archivos.iter().find(|a| a.indice == indice) else {
        return;
    };
    let Some(libera) = archivo.recuperable else {
        return;
    };
    s.abrir(Dialogo::QuitarArchivo {
        id: id.clone(),
        indice,
        nombre: archivo.ruta.to_string_lossy().into_owned(),
        libera,
        queda: archivo.bajado.saturating_sub(libera),
    });
}

/// La persona ha dicho que sí.
pub fn quitar_archivo(s: &mut State) {
    let Some(Dialogo::QuitarArchivo { id, indice, .. }) = s.dialogo.take() else {
        return;
    };
    // Si se está viendo, el reproductor se quedaría esperando algo que ya no va a llegar.
    if s.viendo
        .as_ref()
        .is_some_and(|v| v.id == id && v.indice == indice)
    {
        crate::reproduccion::cerrar(s);
    }
    if s.descarga_abierta.as_ref() == Some(&id)
        && let Some(Ok(detalle)) = &mut s.detalle
        && let Some(archivo) = detalle.archivos.iter_mut().find(|a| a.indice == indice)
    {
        archivo.elegido = false;
        archivo.recuperable = None;
    }
    let titulo = crate::biblioteca::acciones::titulo_de_tirar(s, &id);
    let buzon = s.entorno.buzon();
    cambiar(
        s,
        &id,
        t!("Quitando el archivo"),
        move |motores, id| async move {
            motores
                .tirar_de_un_torrent(&titulo, &id, indice)
                .await
                .map(|_| {
                    buzon.enviar(crate::runtime::Evento::Biblioteca(
                        crate::biblioteca::Noticia::Tirado,
                    ));
                    Some(t!("En la Papelera; los demás archivos siguen igual").to_owned())
                })
                .map_err(undaload_engines::fallos::en_frase)
        },
    );
}

/// Lo que el asistente propuso sobre un torrent y la persona ha aceptado, en el mensaje `i`.
pub(crate) fn pedir(s: &mut State, tx: &mut Tx, i: usize, id: &str, que: &EnDescarga) {
    // Ver no cambia el torrent: no queda ningún resultado que esperar.
    if matches!(que, EnDescarga::Ver | EnDescarga::EnviarATele) {
        crate::reproduccion::dicho_al_asistente(s);
        reproducir(s, id, *que == EnDescarga::EnviarATele, i);
        return;
    }
    // Con otro cambio a medias este no se haría, y nadie lo sabría.
    if *que == EnDescarga::DejarDeCompartir && s.cambiando.contains_key(id) {
        runtime::fallo(s, i);
        s.avisar(
            Tono::Mal(Sujeto::descarga(id)),
            t!("Hay otro cambio a medias en esta descarga: pídelo otra vez cuando acabe"),
        );
        return;
    }
    s.esperando.push(i);
    match *que {
        EnDescarga::DejarDeCompartir if terminado(s, id) => parar_de_compartir(s, id),
        EnDescarga::DejarDeCompartir => al_terminar(s, id),
        EnDescarga::Limitar { bajada, subida } => cambiar_limites(s, id, bajada, subida),
        EnDescarga::Comprobar => comprobar(s, id),
        EnDescarga::Mover => mover(tx, id.to_owned()),
        EnDescarga::Ver | EnDescarga::EnviarATele | EnDescarga::OtroEnlace => {}
    }
}

/// Abre la ficha de la descarga y, en cuanto se sabe qué trae, el reproductor.
pub(crate) fn reproducir(s: &mut State, id: &str, en_tele: bool, i: usize) {
    s.ir_a(Pantalla::Descargas);
    runtime::mirar(s, Some(id.to_owned()));
    s.por_ver = Some((id.to_owned(), en_tele, i));
}

/// Ha llegado el detalle de la ficha: si se pidió verla, se abre lo que toca.
pub(crate) fn reproducir_pendiente(s: &mut State) {
    let Some((id, en_tele, i)) = s.por_ver.clone() else {
        return;
    };
    let abierta = s.pantalla == Pantalla::Descargas && s.descarga_abierta.as_ref() == Some(&id);
    let detalle = match &s.detalle {
        Some(Ok(detalle)) if abierta => detalle,
        // La ficha se ha dejado o no se puede leer: no se abrirá.
        Some(_) => {
            s.por_ver = None;
            runtime::fallo(s, i);
            return;
        }
        None => return,
    };
    // Un magnet recién añadido aún no sabe qué archivos trae.
    if detalle.archivos.is_empty() {
        return;
    }
    let archivos = detalle.archivos.clone();
    s.por_ver = None;
    s.por_abrir = Some(crate::reproduccion::PorAbrir::de(&id, en_tele));
    if !crate::reproduccion::recibir_archivos(s, &id, Ok(archivos)) {
        runtime::fallo(s, i);
    }
}

pub(crate) fn terminado(s: &State, id: &str) -> bool {
    s.filas().iter().any(|f| f.id == id && f.terminada())
}

/// Deja de compartir algo ya terminado, y lo dice cuando es verdad. Lo que es de la persona se quita de la
/// lista: también estaba en eD2k, y pausarlo no lo retiraría de allí.
pub fn parar_de_compartir(s: &mut State, id: &str) {
    if s.propias.contains(id) {
        return cambiar(
            s,
            id,
            t!("Dejando de compartir"),
            |motores, id| async move {
                motores
                    .quitar(&id)
                    .await
                    .map(|()| Some(t!("Ya no lo compartes; sigue donde estaba").to_owned()))
                    .map_err(undaload_engines::fallos::en_frase)
            },
        );
    }
    cambiar(
        s,
        id,
        t!("Dejando de compartir"),
        |motores, id| async move {
            motores
                .pausar(&id)
                .await
                .map(|()| Some(t!("Ya no se comparte; los archivos se quedan").to_owned()))
                .map_err(undaload_engines::fallos::en_frase)
        },
    );
}

/// Vuelve a compartir uno terminado.
pub fn volver_a_compartir(s: &mut State, id: &str) {
    cambiar(
        s,
        id,
        t!("Volviendo a compartir"),
        |motores, id| async move {
            motores
                .volver_a_compartir(&id)
                .await
                .map(|sin_limite| {
                    Some(if sin_limite {
                        t!("Se comparte otra vez, sin límite: ya había llegado al que tenía")
                            .to_owned()
                    } else {
                        t!("Se comparte otra vez").to_owned()
                    })
                })
                .map_err(undaload_engines::fallos::en_frase)
        },
    );
}

/// Baja otra vez una terminada cuyo archivo ya no está.
pub fn bajar_otra_vez(s: &mut State, id: &str) {
    crate::reproduccion::soltar(s, id);
    cambiar(s, id, t!("Pidiéndola otra vez"), |motores, id| async move {
        motores
            .bajar_otra_vez(&id)
            .await
            .map(|()| None)
            .map_err(undaload_engines::fallos::en_frase)
    });
}

/// Vuelve a bajar una que llegó cortada. De un torrent se sabe qué trozos están mal, y se piden solo esos.
pub fn bajar_la_entera(s: &mut State, id: &str) {
    if s.fila_por_id(id)
        .is_some_and(|f| f.motor == EngineKind::Rqbit)
    {
        return comprobar(s, id);
    }
    crate::reproduccion::soltar(s, id);
    cambiar(s, id, t!("Pidiéndola otra vez"), |motores, id| async move {
        motores
            .bajar_la_entera(&id)
            .await
            .map(|antes| {
                let antes = antes.file_name().unwrap_or_default().to_string_lossy();
                Some(tf!(
                    "Se descarga otra vez. La incompleta se queda al lado: «{antes}»"
                ))
            })
            .map_err(undaload_engines::fallos::en_frase)
    });
}

/// aMule no puede leer lo que lleva de una: lo suelta y se le pide desde cero.
pub fn pedir_de_nuevo(s: &mut State, id: &str) {
    cambiar(s, id, t!("Pidiéndola de nuevo"), |motores, id| async move {
        motores
            .pedir_de_nuevo(&id)
            .await
            .map(|()| Some(t!("Pedida de nuevo, desde cero").to_owned()))
            .map_err(undaload_engines::fallos::en_frase)
    });
}

/// Lo que aún baja deja de compartirse en cuanto acabe.
pub(crate) fn al_terminar(s: &mut State, id: &str) {
    let regla = ReglaCompartir::Propia {
        ratio: None,
        tiempo: Some(Duration::ZERO),
    };
    cambiar(s, id, t!("Guardando"), move |motores, id| async move {
        motores
            .fijar_regla(&id, regla)
            .await
            .map(|()| Some(t!("Dejará de compartirse en cuanto termine").to_owned()))
            .map_err(undaload_engines::fallos::en_frase)
    });
}

/// Cambia solo los límites pedidos, en KiB/s, y conserva el otro; con cero quita ese, y sin ninguno, los dos.
pub(crate) fn cambiar_limites(s: &mut State, id: &str, bajada: Option<u32>, subida: Option<u32>) {
    let (bajada, subida) = que_cambia(bajada, subida);
    cambiar(
        s,
        id,
        t!("Cambiando el límite"),
        move |motores, id| async move {
            motores
                .cambiar_limites(&id, bajada, subida)
                .await
                .map(|()| Some(t!("Límite aplicado").to_owned()))
                .map_err(undaload_engines::fallos::en_frase)
        },
    );
}

/// Un límite como lo admite el motor: nada si no se toca, y vacío si se quita.
type Cambio = Option<Option<NonZeroU32>>;

fn que_cambia(bajada: Option<u32>, subida: Option<u32>) -> (Cambio, Cambio) {
    let bytes = |kib: u32| NonZeroU32::new(kib.saturating_mul(1024));
    match (bajada, subida) {
        (None, None) => (Some(None), Some(None)),
        (b, u) => (b.map(bytes), u.map(bytes)),
    }
}

/// Repite la comprobación de lo que hay en disco.
pub fn comprobar(s: &mut State, id: &str) {
    let por_repetir = s.entorno.por_repetir.clone();
    let propia = s.propias.contains(id);
    cambiar(
        s,
        id,
        t!("Comprobando los datos"),
        move |motores, id| async move {
            let entero = motores
                .comprobar_datos(&id)
                .await
                .map_err(undaload_engines::fallos::en_frase)?;
            if entero {
                return Ok(Some(t!("Los datos están bien").to_owned()));
            }
            // Lo suyo no se repara: se queda como lo dejó, y su ficha dice por qué no se comparte.
            if propia {
                return Err(t!("Ya no es lo que compartiste. No se ha tocado").to_owned());
            }
            // Lo que se vuelva a bajar se analiza de nuevo cuando termine.
            por_repetir
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(id);
            Ok(Some(t!("Faltan datos o no coinciden").to_owned()))
        },
    );
}

/// Copia el enlace con el que otra persona puede bajar una descarga. Sin su ficha abierta, se le pide a su motor.
pub fn copiar_enlace(s: &mut State, id: &str, tx: &mut Tx) {
    if s.descarga_abierta.as_deref() == Some(id)
        && let Some(Ok(d)) = &s.detalle
        && !d.magnet.is_empty()
    {
        let enlace = d.magnet.clone();
        return copiar(s, id, enlace, tx);
    }
    let (motores, buzon, id) = (s.entorno.motores(), s.entorno.buzon(), id.to_owned());
    s.entorno.lanzar(async move {
        let enlace = match motores.detalle(&id).await {
            Ok(d) if !d.magnet.is_empty() => Ok(d.magnet),
            Ok(d) if d.privado => {
                Err(t!("Es de un sitio privado: su enlace no le sirve a nadie más").to_owned())
            }
            Ok(_) => Err(t!("Esta descarga no tiene enlace para compartir").to_owned()),
            Err(error) => Err(undaload_engines::fallos::en_frase(error)),
        };
        buzon.enviar(Evento::Enlace(id, enlace));
    });
}

/// Con el enlace en la mano se da por hecho que alguien lo podrá bajar: si no, se dice.
pub(crate) fn copiar(s: &mut State, id: &str, enlace: String, tx: &mut Tx) {
    let parado = s.fila_por_id(id).is_some_and(|f| {
        f.terminada() && f.estado != EstadoDescarga::Completada
            || matches!(descarga::situacion(s, &f), Situacion::SuyaParada(_))
    });
    tx.copy(enlace);
    if parado {
        s.avisar(
            Tono::Mal(Sujeto::descarga(id)),
            t!("Enlace copiado, pero ahora no lo compartes: nadie podrá descargarlo de ti"),
        );
    } else {
        s.avisar(Tono::Bien, t!("Enlace copiado"));
    }
}

/// Abre el diálogo para añadir rastreadores.
pub fn abrir_rastreadores(s: &mut State, id: &str) {
    s.abrir(Dialogo::Rastreadores {
        id: id.to_owned(),
        texto: TextEdit::new(""),
        fallo: None,
    });
}

/// Añade lo escrito en el diálogo.
pub fn anadir_rastreadores(s: &mut State) {
    let Some(Dialogo::Rastreadores { id, texto, fallo }) = &mut s.dialogo else {
        return;
    };
    if undaload_engines::rastreadores::leer(&texto.text).is_empty() {
        *fallo =
            Some(t!("Ahí no hay ninguna dirección que empiece por udp, http o https").to_owned());
        return;
    }
    let (id, texto) = (id.clone(), texto.text.clone());
    s.dialogo = None;
    cambiar(
        s,
        &id,
        t!("Añadiendo rastreadores"),
        move |motores, id| async move {
            motores
                .anadir_rastreadores(&id, &texto)
                .await
                .map(|n| {
                    Some(match n {
                        0 => t!("Esos rastreadores ya estaban").to_owned(),
                        1 => t!("Un rastreador añadido").to_owned(),
                        n => tf!("{n} rastreadores añadidos"),
                    })
                })
                .map_err(undaload_engines::fallos::en_frase)
        },
    );
}

/// Pide una carpeta y lleva allí los datos.
pub fn mover(tx: &mut Tx, id: String) {
    runtime::elegir_carpeta(tx, move |s, destino| {
        // Sin recordarla, lo movido quedaría fuera de donde se puede analizar.
        runtime::recordar_destinos(s, [destino.clone()]);
        llevar_a(s, &id, destino);
    });
}

/// Pide la carpeta a la que la persona ha movido los archivos y sigue desde ella: nada se vuelve a bajar.
pub fn senalar(tx: &mut Tx, id: String) {
    runtime::elegir_carpeta(tx, move |s, carpeta| seguir_desde(s, &id, carpeta));
}

pub(crate) fn seguir_desde(s: &mut State, id: &str, carpeta: PathBuf) {
    runtime::recordar_destinos(s, [carpeta.clone()]);
    let buzon = s.entorno.buzon();
    cambiar(
        s,
        id,
        t!("Comprobando los datos"),
        move |motores, id| async move {
            let queda = motores
                .usar_carpeta(&id, &carpeta)
                .await
                .map_err(undaload_engines::fallos::en_frase)?;
            let donde = formato::ruta_visible(&queda.carpeta);
            let dicho = match queda.con_ella.len() {
                0 => tf!("Ahora está en {donde}"),
                1 => tf!("Ahora está en {donde}, y otra que faltaba también sigue"),
                n => tf!("Ahora está en {donde}, y otras {n} que faltaban también siguen"),
            };
            let mut todas = queda.con_ella;
            todas.push(id);
            buzon.enviar(Evento::SeHanEncontrado(todas));
            Ok(Some(dicho))
        },
    );
}

fn llevar_a(s: &mut State, id: &str, destino: PathBuf) {
    if s.cambiando.contains_key(id) {
        return;
    }
    let marcha = Arc::new(Marcha::default());
    s.moviendo.insert(id.to_owned(), Arc::clone(&marcha));
    cambiar(s, id, *MOVIENDO, move |motores, id| async move {
        match motores.mover_datos_con(&id, &destino, Some(marcha)).await {
            Ok(carpeta) => Ok(Some(tf!(
                "Ahora está en {}",
                formato::ruta_visible(&carpeta)
            ))),
            // Lo ha pedido la persona: no es un fallo.
            Err(e) if e.to_string() == undaload_engines::restos::DEJADO => {
                Ok(Some(t!("No se ha movido: sigue donde estaba").to_owned()))
            }
            Err(e) => Err(undaload_engines::fallos::en_frase(e)),
        }
    });
}

/// Deja de llevar a otra carpeta lo de una descarga. Sigue donde estaba.
pub fn dejar_de_mover(s: &mut State, id: &str) {
    if let Some(marcha) = s.moviendo.get(id) {
        marcha.parar();
    }
}

/// Por dónde va: «Moviendo los datos · 42 %», y después lo que tarda en comprobarse la copia.
pub fn como_va_el_traslado(m: &Marcha) -> String {
    if m.parada() && !m.rematando() {
        t!("Dejándolo como estaba").to_owned()
    } else if m.rematando() {
        t!("Comprobando la copia").to_owned()
    } else {
        m.parte().map_or_else(
            || (*MOVIENDO).to_owned(),
            |parte| tf!("{MOVIENDO} · {:.0} %", parte * 100.0),
        )
    }
}

/// Mueve los archivos de varias a una carpeta que se elige una vez.
pub fn mover_varias(tx: &mut Tx, ids: Vec<String>) {
    runtime::elegir_carpeta(tx, move |s, destino| {
        runtime::recordar_destinos(s, [destino.clone()]);
        for id in ids {
            llevar_a(s, &id, destino.clone());
        }
    });
}

/// Enciende o apaga los rastreadores públicos.
pub fn alternar_publicos(s: &mut State) {
    runtime::preferir(s, |p| p.rastreadores_publicos = !p.rastreadores_publicos);
    aplicar_publicos(s);
}

/// Pone o quita los públicos según lo elegido. Con lo que piden los rastreadores privados no se usan.
pub(crate) fn aplicar_publicos(s: &mut State) {
    let activos = s.preferencias.rastreadores_publicos && !s.preferencias.solo_rastreadores;
    let motores = s.entorno.motores();
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        if let Err(e) = motores.fijar_rastreadores_publicos(activos).await {
            buzon.enviar(Evento::NoSePudo(
                Sujeto::LaApp,
                tf!(
                    "No se pudo cambiar en todos los torrents: {}",
                    undaload_engines::fallos::frase(e.as_ref())
                ),
            ));
        }
    });
}

/// Cada cuánto se mira si se ha cerrado el otro aMule, con el diálogo abierto.
const MIRADA_EMULE: Duration = Duration::from_secs(2);

/// Abre el diálogo de traer lo de otros programas y mira qué hay.
pub fn abrir_traer(s: &mut State) {
    s.abrir(Dialogo::Traer(Traida::Mirando));
    let buzon = s.entorno.buzon();
    let Some(soporte) = s.entorno.soporte.clone() else {
        buzon.enviar(Evento::Examinado(EnOtros::default()));
        return;
    };
    let lectura = crate::de_otras::Lectura::nueva(s);
    s.entorno.lanzar(async move {
        // Lee cientos de archivos y pregunta por los procesos: en su propio hilo.
        let hay = tokio::task::spawn_blocking(move || EnOtros {
            torrents: importar::detectar(&soporte),
            emule: emule::detectar(&soporte).map(Box::new),
            tuyo: lectura.leer(),
            fuera: HashSet::new(),
            fallo: None,
        });
        buzon.enviar(Evento::Examinado(hay.await.unwrap_or_default()));
    });
}

pub(crate) fn examinado(s: &mut State, mut hay: EnOtros) {
    // Si ya se cerró el diálogo, no vuelve a aparecer solo.
    if matches!(s.dialogo, Some(Dialogo::Traer(Traida::Mirando))) {
        crate::de_otras::preparar(s, &mut hay.tuyo);
        let algo = se_puede_traer(&hay);
        s.abrir(Dialogo::Traer(Traida::Hallado(hay)));
        esperar_a_que_cierre(s);
        if algo {
            s.foco = Some("traer");
        }
    }
}

/// La carpeta de un eMule o un aMule: la de un Windows, copiada o en un disco.
pub(crate) fn elegida_la_de_emule(s: &mut State, carpeta: PathBuf) {
    let Some(Dialogo::Traer(Traida::Hallado(hay))) = &s.dialogo else {
        return;
    };
    let mut hay = hay.clone();
    s.abrir(Dialogo::Traer(Traida::Mirando));
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        let suyo = tokio::task::spawn_blocking(move || {
            emule::examinar(&carpeta).map_err(undaload_engines::fallos::en_frase)
        });
        match suyo.await {
            Ok(Ok(perfil)) => (hay.emule, hay.fallo) = (Some(Box::new(perfil)), None),
            Ok(Err(motivo)) => hay.fallo = Some(motivo),
            Err(e) => undaload_sistema::diario::anotar("traer", e),
        }
        buzon.enviar(Evento::Examinado(hay));
    });
}

/// Con el otro abierto no se puede traer lo suyo. Se mira hasta que lo cierre o se cierre el diálogo.
fn esperar_a_que_cierre(s: &State) {
    let Some(Dialogo::Traer(Traida::Hallado(hay))) = &s.dialogo else {
        return;
    };
    let Some(perfil) = hay.emule.clone().filter(|p| p.abierto) else {
        return;
    };
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        tokio::time::sleep(MIRADA_EMULE).await;
        // Al cerrarse escribe lo suyo: se vuelve a leer.
        let ahora = tokio::task::spawn_blocking(move || {
            let cerrado = !perfil.sigue_abierto();
            cerrado
                .then(|| emule::examinar(&perfil.carpeta).ok())
                .flatten()
                .filter(|p| !p.abierto)
        });
        buzon.enviar(Evento::EmuleCerrado(
            ahora.await.ok().flatten().map(Box::new),
        ));
    });
}

pub(crate) fn emule_cerrado(s: &mut State, perfil: Option<Box<Perfil>>) {
    if let Some(Dialogo::Traer(Traida::Hallado(hay))) = &mut s.dialogo
        && let Some(suyo) = &mut hay.emule
        && let Some(perfil) = perfil.filter(|p| p.carpeta == suyo.carpeta)
    {
        *suyo = perfil;
        s.foco = Some("traer");
    }
    esperar_a_que_cierre(s);
}

pub(crate) fn va_trayendo(s: &mut State, va: u8) {
    if let Some(Dialogo::Traer(Traida::Trayendo(antes))) = &mut s.dialogo {
        *antes = Some(va);
    }
}

/// Cuántos torrents se pueden traer.
pub(crate) fn cuantos(examenes: &[Examen]) -> usize {
    examenes.iter().map(|e| e.candidatos.len()).sum()
}

/// El de eMule, si está cerrado y tiene algo.
pub(crate) fn emule_a_punto(hay: &EnOtros) -> Option<&Perfil> {
    hay.emule
        .as_deref()
        .filter(|p| !p.abierto && p.trae_algo())
        .filter(|p| !hay.fuera.contains(p.cual.nombre()))
}

/// Los de torrents que no se han dejado fuera.
pub(crate) fn elegidos(hay: &EnOtros) -> Vec<Examen> {
    hay.torrents
        .iter()
        .filter(|e| !hay.fuera.contains(e.programa.nombre()))
        .cloned()
        .collect()
}

fn se_puede_traer(hay: &EnOtros) -> bool {
    cuantos(&elegidos(hay)) > 0
        || emule_a_punto(hay).is_some()
        || crate::de_otras::hay_que_traer(&hay.tuyo)
}

/// Lo de otras apps, cuando se sepa cómo ha ido: hasta que no esté en el disco no se dice que se ha traído.
async fn ya_guardado(
    tuyo: crate::de_otras::Dicho,
    guardado: crate::de_otras::Guardandose,
) -> DeOtros {
    match guardado.await {
        Ok(Ok(())) => DeOtros {
            tuyo,
            ..DeOtros::default()
        },
        Ok(Err(motivo)) => DeOtros {
            tuyo_fallo: Some(motivo),
            ..DeOtros::default()
        },
        // Nadie ha llegado a decir que está guardado.
        Err(_) => DeOtros {
            tuyo_fallo: Some(t!("no se ha podido escribir en el disco").to_owned()),
            ..DeOtros::default()
        },
    }
}

/// Trae todo lo encontrado.
pub fn traer(s: &mut State) {
    let Some(Dialogo::Traer(Traida::Hallado(hay))) = &s.dialogo else {
        return;
    };
    if !se_puede_traer(hay) {
        return;
    }
    let (examenes, suyo) = (elegidos(hay), emule_a_punto(hay).cloned());
    let tuyo = hay.tuyo.clone();
    let (tuyo, guardado) = crate::de_otras::traer(s, &tuyo);
    let lo_tuyo = ya_guardado(tuyo, guardado);
    if cuantos(&examenes) == 0 && suyo.is_none() {
        s.abrir(Dialogo::Traer(Traida::Trayendo(None)));
        let (buzon, a_medias) = (s.entorno.buzon(), s.entorno.a_medias());
        s.entorno.lanzar(async move {
            let _a_medias = a_medias;
            buzon.enviar(Evento::Traido(lo_tuyo.await));
        });
        return;
    }
    runtime::recordar_destinos(
        s,
        examenes
            .iter()
            .flat_map(|e| &e.candidatos)
            .map(|c| c.carpeta.clone()),
    );
    s.abrir(Dialogo::Traer(Traida::Trayendo(None)));
    let motores = s.entorno.motores();
    let buzon = s.entorno.buzon();
    let pulso = s.entorno.pulso.clone();
    let a_medias = s.entorno.a_medias();
    s.entorno.lanzar(async move {
        let _a_medias = a_medias;
        let mut hecho = lo_tuyo.await;
        for mut examen in examenes {
            // Puede haberse abierto o cerrado desde que se miró.
            examen.abierto = examen.programa.abierto();
            if examen.candidatos.is_empty() {
                continue;
            }
            match motores.importar(&examen).await {
                Ok(suyo) => hecho.torrents.push((examen.programa, suyo)),
                Err(e) => {
                    hecho.fallo = Some(undaload_engines::fallos::en_frase(e));
                    break;
                }
            }
            pulso.notify_one();
        }
        if let Some(perfil) = suyo {
            let (avisos, ultimo) = (buzon.clone(), AtomicU8::new(u8::MAX));
            let avisar = move |van: u64, de: u64| {
                let va = (van * 100 / de.max(1)).min(100) as u8;
                if ultimo.swap(va, Ordering::Relaxed) != va {
                    avisos.enviar(Evento::Trayendo(va));
                }
            };
            let fin = motores.traer_de_emule(&perfil, avisar).await;
            hecho.emule = Some((
                perfil.cual.nombre(),
                fin.map(Box::new)
                    .map_err(undaload_engines::fallos::en_frase),
            ));
            pulso.notify_one();
        }
        buzon.enviar(Evento::Traido(hecho));
    });
}

/// Ha entrado algo, o ya estaba todo.
pub(crate) fn ha_ido_bien(fin: &DeOtros) -> bool {
    fin.fallo.is_none() && fin.tuyo_fallo.is_none() && !matches!(fin.emule, Some((_, Err(_))))
}

pub(crate) fn traido(s: &mut State, fin: DeOtros) {
    if matches!(fin.emule, Some((_, Ok(_)))) && !s.preferencias.ed2k {
        // Lo que se ha traído es de eD2k: sin él encendido no bajaría.
        runtime::preferir(s, |p| p.ed2k = true);
    }
    if matches!(s.dialogo, Some(Dialogo::Traer(Traida::Trayendo(_)))) {
        let nada = fin.torrents.is_empty() && fin.emule.is_none() && fin.tuyo.is_empty();
        let paso = match fin.fallo.as_ref().or(fin.tuyo_fallo.as_ref()) {
            Some(motivo) if nada => Traida::Fallo(motivo.clone()),
            _ => Traida::Hecho(fin),
        };
        s.abrir(Dialogo::Traer(paso));
        return;
    }
    let mal = match &fin.emule {
        Some((_, Err(motivo))) => Some(motivo.clone()),
        _ => fin.fallo.clone().or_else(|| fin.tuyo_fallo.clone()),
    };
    let torrents: usize = fin.torrents.iter().map(|(_, h)| h.anadidos).sum();
    let bajadas = match &fin.emule {
        Some((_, Ok(h))) => h.anadidas,
        _ => 0,
    };
    match mal {
        Some(motivo) => s.avisar(Tono::Mal(Sujeto::llamado(t!("Descargas"))), motivo),
        None if torrents + bajadas == 0 && !fin.tuyo.is_empty() => {
            s.avisar(Tono::Bien, t!("Ya tienes aquí lo de tus otras apps"));
        }
        None if bajadas == 0 => s.avisar(Tono::Bien, tf!("{torrents} torrents traídos")),
        None => s.avisar(
            Tono::Bien,
            tf!(
                "{} descargas traídas de otros programas",
                torrents + bajadas
            ),
        ),
    }
}

#[cfg(test)]
mod tests {
    use undaload_engines::manager::DeEmule;

    use super::*;

    fn perfil(abierto: bool) -> Box<Perfil> {
        Box::new(Perfil {
            cual: emule::Cual::Amule,
            carpeta: "/no/esta/aMule".into(),
            descargas: vec![emule::AMedias::nueva("Faros.pdf", 10, 5)],
            descartadas: Vec::new(),
            conocidos: 0,
            personas: 0,
            identidad: false,
            carpetas: Vec::new(),
            carpetas_que_faltan: 0,
            abierto,
        })
    }

    fn hallado(s: &State) -> &EnOtros {
        match &s.dialogo {
            Some(Dialogo::Traer(Traida::Hallado(hay))) => hay,
            otro => panic!("{otro:?}"),
        }
    }

    #[test]
    fn con_amule_abierto_se_espera_y_al_cerrarlo_se_puede_traer() {
        let mut s = State {
            dialogo: Some(Dialogo::Traer(Traida::Mirando)),
            ..State::default()
        };
        let hay = EnOtros {
            emule: Some(perfil(true)),
            ..EnOtros::default()
        };
        examinado(&mut s, hay);
        assert!(emule_a_punto(hallado(&s)).is_none());
        traer(&mut s);
        assert!(hallado(&s).emule.is_some(), "abierto no se toca nada");
        // Sigue abierto: nada cambia. Se cierra: ya se puede.
        emule_cerrado(&mut s, None);
        assert!(emule_a_punto(hallado(&s)).is_none());
        emule_cerrado(&mut s, Some(perfil(false)));
        assert!(emule_a_punto(hallado(&s)).is_some());
        assert_eq!(s.foco, Some("traer"));
        // Con el diálogo cerrado, lo que llegue no lo vuelve a abrir.
        s.dialogo = None;
        emule_cerrado(&mut s, Some(perfil(false)));
        assert!(s.dialogo.is_none());
    }

    #[test]
    fn lo_traido_se_cuenta_y_enciende_ed2k() {
        let bien = |anadidas| DeOtros {
            emule: Some((
                "aMule",
                Ok(Box::new(DeEmule {
                    anadidas,
                    ..DeEmule::default()
                })),
            )),
            ..DeOtros::default()
        };
        let mut s = State::default();
        s.preferencias.ed2k = false;
        s.dialogo = Some(Dialogo::Traer(Traida::Trayendo(Some(40))));
        va_trayendo(&mut s, 41);
        assert!(matches!(
            s.dialogo,
            Some(Dialogo::Traer(Traida::Trayendo(Some(41))))
        ));
        traido(&mut s, bien(2));
        assert!(s.preferencias.ed2k);
        assert!(matches!(s.dialogo, Some(Dialogo::Traer(Traida::Hecho(_)))));
        // Cerrado, se dice en un aviso; y si no ha podido, también.
        s.dialogo = None;
        traido(&mut s, bien(3));
        assert!(
            s.aviso
                .as_ref()
                .is_some_and(|a| a.texto.contains("3 descargas"))
        );
        let mal = DeOtros {
            emule: Some(("aMule", Err("aMule está abierto".into()))),
            ..DeOtros::default()
        };
        assert!(!ha_ido_bien(&mal));
        traido(&mut s, mal);
        assert!(s.aviso.is_some_and(|a| a.texto.contains("abierto")));
    }

    #[tokio::test]
    async fn lo_que_nadie_confirma_que_se_ha_guardado_no_se_da_por_traido() {
        let tuyo = || vec![(undaload_engines::de_otras::App::Mpv, Vec::new())];
        let (avisar, espera) = tokio::sync::oneshot::channel();
        avisar.send(Ok(())).expect("se espera");
        let bien = ya_guardado(tuyo(), espera).await;
        assert!(bien.tuyo_fallo.is_none() && bien.tuyo.len() == 1);
        // Quien guardaba se ha caído sin contestar.
        let (avisar, espera) = tokio::sync::oneshot::channel();
        drop(avisar);
        let mal = ya_guardado(tuyo(), espera).await;
        assert!(mal.tuyo_fallo.is_some() && mal.tuyo.is_empty());
    }

    #[test]
    fn un_cero_quita_ese_limite_y_no_el_otro() {
        let mil = Some(NonZeroU32::new(1_024_000));
        assert_eq!(que_cambia(Some(0), None), (Some(None), None));
        assert_eq!(que_cambia(None, Some(1000)), (None, mil));
        assert_eq!(que_cambia(None, None), (Some(None), Some(None)));
    }
}
