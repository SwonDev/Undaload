//! Lo que pide quien quiere decidir más de una descarga: su orden, su prioridad, con quién no habla, sus
//! rastreadores y su `.torrent`, y la nota que le pone en eD2k.

use std::path::PathBuf;
use std::sync::Arc;

use rune::{TextEdit, Tx};
use undaload_engines::detalle::Prioridad;
use undaload_engines::manager::EngineManager;

use crate::errores::{Aviso, Lleva, Sujeto};
use crate::state::{Dialogo, State, Tono};
use crate::torrents::cambiar;

textos! { /// Lo que cada nota quiere decir en eD2k; la primera es no poner ninguna.
pub const NOTAS: [&str; 6] = [
    t!("Sin nota"),
    t!("Falso o roto"),
    t!("Malo"),
    t!("Regular"),
    t!("Bueno"),
    t!("Excelente"),
]; }

/// ¿Se están pidiendo sus piezas de la primera a la última?
pub fn en_orden(s: &State, id: &str) -> bool {
    s.en_orden.contains(id)
}

/// Pide las piezas por orden, o como siempre.
pub fn alternar_orden(s: &mut State, id: &str) {
    let si = !en_orden(s, id);
    if si {
        s.en_orden.insert(id.to_owned());
    } else {
        s.en_orden.remove(id);
    }
    cambiar(
        s,
        id,
        t!("Cambiando el orden"),
        move |motores, id| async move {
            motores
                .bajar_en_orden(&id, si)
                .await
                .map(|()| {
                    Some(
                        if si {
                            t!("Descargará de principio a fin")
                        } else {
                            t!("Descargará antes lo que menos gente tiene")
                        }
                        .to_owned(),
                    )
                })
                .map_err(undaload_engines::fallos::en_frase)
        },
    );
}

/// Mira si en su web hay una más nueva y, si la hay, la baja.
pub fn buscar_version(s: &mut State, id: &str) {
    crate::reproduccion::soltar(s, id);
    cambiar(
        s,
        id,
        t!("Mirando si hay otra más nueva"),
        |motores, id| async move {
            motores
                .bajar_la_nueva(&id)
                .await
                .map(|antes| {
                    Some(
                        match antes.as_deref().and_then(std::path::Path::file_name) {
                            Some(nombre) => tf!(
                                "Hay una nueva y ya se está descargando. La que tenías es «{}»",
                                nombre.to_string_lossy()
                            ),
                            None => t!("Tienes la última").to_owned(),
                        },
                    )
                })
                .map_err(undaload_engines::fallos::en_frase)
        },
    );
}

/// Cuándo se atiende una de eD2k.
pub fn priorizar(s: &mut State, id: &str, prioridad: Prioridad) {
    cambiar(
        s,
        id,
        t!("Cambiando la prioridad"),
        move |motores, id| async move {
            motores
                .priorizar_en_ed2k(&id, prioridad)
                .await
                .map(|()| None)
                .map_err(undaload_engines::fallos::en_frase)
        },
    );
}

/// Cómo se llama en la lista.
pub fn nombre_de(prioridad: Prioridad) -> &'static str {
    match prioridad {
        Prioridad::Automatica => t!("La decide aMule"),
        Prioridad::Alta => t!("Antes que las demás"),
        Prioridad::Normal => t!("Normal"),
        Prioridad::Baja => t!("Después de las demás"),
    }
}

/// Vuelve a preguntar a los rastreadores.
pub fn preguntar(s: &mut State, id: &str) {
    cambiar(s, id, t!("Preguntando"), |motores, id| async move {
        motores
            .preguntar_otra_vez(&id)
            .await
            .map(|()| Some(t!("Preguntando a sus rastreadores").to_owned()))
            .map_err(undaload_engines::fallos::en_frase)
    });
}

/// Quita un rastreador de la descarga.
pub fn quitar_rastreador(s: &mut State, id: &str, servidor: String) {
    cambiar(
        s,
        id,
        t!("Quitando el rastreador"),
        |motores, id| async move {
            motores
                .quitar_rastreador(&id, &servidor)
                .await
                .map(|()| Some(tf!("Ya no se le pregunta a {servidor}")))
                .map_err(undaload_engines::fallos::en_frase)
        },
    );
}

/// Deja de hablar con alguien mientras la app esté abierta.
pub fn no_hablar(s: &mut State, direccion: &str) {
    match s.entorno.motores().no_hablar_con(direccion) {
        Ok(ip) => s.poner_aviso(Aviso {
            texto: t!("No se le volverá a hablar hasta que cierres Undaload").to_owned(),
            detalle: ip.to_string(),
            tono: Tono::Bien,
            hasta: None,
            lleva: Some(Lleva::Hablar(ip)),
        }),
        Err(e) => s.avisar(
            Tono::Mal(Sujeto::llamado(direccion)),
            undaload_engines::fallos::en_frase(e),
        ),
    }
}

/// Elige dónde se guarda el `.torrent` de una descarga, y lo guarda.
pub fn guardar_torrent(s: &mut State, id: &str, tx: &mut Tx) {
    let Some(f) = s.fila_por_id(id) else { return };
    let opciones = rune::FileDialogOptions {
        file_name: Some(format!("{}.torrent", f.nombre.replace(['/', ':'], "-"))),
        ..rune::FileDialogOptions::default()
    };
    let id = id.to_owned();
    tx.save_file(opciones, move |s: &mut State, elegido, _| match elegido {
        Ok(Some(ruta)) => guardar_en(s, &id, ruta),
        Ok(None) => {}
        Err(e) => crate::runtime::sin_selector(s, &e, t!("archivos")),
    });
}

fn guardar_en(s: &mut State, id: &str, ruta: PathBuf) {
    cambiar(
        s,
        id,
        t!("Guardando su .torrent"),
        |motores, id| async move {
            let guardado = async {
                let suelto = motores.torrent_suelto(&id).await?;
                let con_clave = suelto.con_clave;
                tokio::task::spawn_blocking(move || {
                    undaload_engines::guardado::guardar(&ruta, &suelto.bytes)
                })
                .await??;
                undaload_engines::Result::Ok(con_clave)
            };
            guardado
                .await
                .map(|con_clave| Some(guardado_con(con_clave).to_owned()))
                .map_err(undaload_engines::fallos::en_frase)
        },
    );
}

fn guardado_con(clave: bool) -> &'static str {
    if clave {
        t!("Guardado. Lleva la clave de tu cuenta en su rastreador: no se lo des a nadie")
    } else {
        t!("Su .torrent está guardado")
    }
}

/// Pone una nota a uno de eD2k, y deja el comentario que tuviera.
pub fn poner_nota(s: &mut State, id: &str, nota: u8) {
    let dicho = lo_dicho(s).1;
    decir(s, id, nota, dicho);
}

/// Lo que ya se ha dicho del que está en la ficha.
pub fn lo_dicho(s: &State) -> (u8, String) {
    match &s.detalle {
        Some(Ok(d)) => d.mia.clone().unwrap_or_default(),
        _ => (0, String::new()),
    }
}

/// Abre el cuadro del comentario.
pub fn pedir_comentario(s: &mut State, id: &str) {
    let dicho = lo_dicho(s).1;
    s.abrir(Dialogo::Comentario {
        id: id.to_owned(),
        texto: TextEdit::new(dicho),
    });
}

/// Publica lo escrito.
pub fn comentar(s: &mut State) {
    let Some(Dialogo::Comentario { id, texto }) = s.dialogo.take() else {
        return;
    };
    let nota = lo_dicho(s).0;
    decir(s, &id, nota, texto.text.trim().to_owned());
}

fn decir(s: &mut State, id: &str, nota: u8, comentario: String) {
    cambiar(
        s,
        id,
        t!("Guardando tu nota"),
        move |motores, id| async move {
            motores
                .opinar(&id, nota, &comentario)
                .await
                .map(|()| Some(t!("Lo verá quien busque este archivo en eD2k").to_owned()))
                .map_err(undaload_engines::fallos::en_frase)
        },
    );
}

/// Al abrir la app: lo que se enseña en Ajustes.
pub(crate) fn empezar(s: &mut State) {
    s.nunca_escrito = TextEdit::new(s.preferencias.nunca.join(", "));
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    s.entorno.runtime.spawn_blocking(move || {
        let suyas = motores.carpetas_en_ed2k();
        buzon.enviar(crate::runtime::Evento::CarpetasEd2k(suyas, None));
    });
}

/// Lo que no se quiere de ningún torrent, separado por comas o en varias líneas.
pub fn leer_nunca(texto: &str) -> Vec<String> {
    let mut suyos: Vec<String> = Vec::new();
    for t in texto
        .split([',', '\n'])
        .map(str::trim)
        .filter(|t| !t.is_empty())
    {
        if !suyos.iter().any(|s| s == t) {
            suyos.push(t.to_owned());
        }
    }
    suyos
}

/// Guarda lo escrito en Ajustes. Vale para lo que se añada desde ahora.
pub fn guardar_nunca(s: &mut State) {
    let nunca = leer_nunca(&s.nunca_escrito.text);
    s.nunca_escrito = TextEdit::new(nunca.join(", "));
    crate::runtime::preferir(s, |p| p.nunca = nunca);
    s.avisar(
        Tono::Bien,
        t!("Vale para los torrents que añadas desde ahora"),
    );
}

/// Enciende o apaga lo que piden los rastreadores privados.
pub fn alternar_privados(s: &mut State) {
    crate::runtime::preferir(s, |p| p.solo_rastreadores = !p.solo_rastreadores);
    aplicar_privados(s);
}

/// Pone en marcha lo que diga Ajustes, que puede haber llegado de otro Mac.
pub(crate) fn aplicar_todo(s: &mut State) {
    s.nunca_escrito = TextEdit::new(s.preferencias.nunca.join(", "));
    let reparto = s.preferencias.reparto.para_el_motor();
    s.entorno.motores().fijar_reparto(reparto);
    aplicar_privados(s);
    aplicar_red(s);
}

/// Pone en marcha el puerto, las conexiones e I2P que diga Ajustes, sin volver a abrir la app.
pub(crate) fn aplicar_red(s: &mut State) {
    use crate::runtime::Evento;
    let p = &s.preferencias;
    let nueva = undaload_engines::manager::RedElegida {
        puerto: p.puerto,
        conexiones_por_torrent: p.conexiones_por_torrent.map(usize::from),
        conexiones_totales: p.conexiones_totales.map(usize::from),
        i2p: p.i2p,
    };
    crate::invisible::vigilar(s);
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        match motores.cambiar_red(nueva).await {
            // El router tiene abierto el de antes.
            Ok(true) => buzon.enviar(Evento::OtroPuerto),
            Ok(false) => {}
            Err(e) => {
                let motivo = undaload_engines::fallos::en_frase(e);
                buzon.enviar(Evento::RedSinCambiar(motores.red_elegida(), motivo));
            }
        }
    });
}

/// Con lo elegido no arrancaban los torrents: Ajustes vuelve a decir lo que hay puesto de verdad, y se cuenta.
pub(crate) fn red_sin_cambiar(
    s: &mut State,
    hay: undaload_engines::manager::RedElegida,
    motivo: &str,
) {
    let corto = |n: Option<usize>| n.and_then(|n| u16::try_from(n).ok());
    let p = &s.preferencias;
    let igual = (p.puerto == hay.puerto || p.puerto == 0)
        && p.conexiones_por_torrent == corto(hay.conexiones_por_torrent)
        && p.conexiones_totales == corto(hay.conexiones_totales)
        && p.i2p == hay.i2p;
    if igual {
        // No iban ya antes: se queda lo elegido para cuando puedan.
        return s.avisar(Tono::Mal(Sujeto::llamado(t!("Conexión"))), motivo);
    }
    crate::runtime::preferir(s, |p| {
        p.puerto = hay.puerto;
        p.conexiones_por_torrent = corto(hay.conexiones_por_torrent);
        p.conexiones_totales = corto(hay.conexiones_totales);
        p.i2p = hay.i2p;
    });
    crate::invisible::vigilar(s);
    s.avisar_de(
        Tono::Mal(Sujeto::llamado(t!("Conexión"))),
        t!("No se ha podido cambiar, y los torrents siguen como estaban"),
        motivo,
    );
}

pub(crate) fn aplicar_privados(s: &mut State) {
    crate::torrents::aplicar_publicos(s);
    let si = s.preferencias.solo_rastreadores;
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        if let Err(e) = motores.fijar_solo_rastreadores(si).await {
            let motivo = undaload_engines::fallos::en_frase(e);
            buzon.enviar(crate::runtime::Evento::NoSePudo(
                Sujeto::llamado(t!("Rastreadores")),
                motivo,
            ));
        }
    });
}

/// Elige una carpeta y la comparte en eD2k.
pub fn compartir_carpeta(_: &mut State, tx: &mut Tx) {
    crate::runtime::elegir_carpeta(tx, |s, carpeta| {
        s.compartiendo_carpeta = true;
        con_las_carpetas(s, move |motores| async move {
            let hecha = motores.compartir_carpeta_en_ed2k(&carpeta).await?;
            let nombre = hecha.file_name().unwrap_or_default().to_string_lossy();
            Ok(tf!("«{nombre}» ya la puede encontrar cualquiera en eD2k"))
        });
    });
}

/// Deja de compartirla. Sus archivos se quedan.
pub fn soltar_carpeta(s: &mut State, carpeta: PathBuf) {
    s.compartiendo_carpeta = true;
    con_las_carpetas(s, move |motores| async move {
        motores.soltar_carpeta_de_ed2k(&carpeta).await?;
        Ok(t!("Ya no se comparte. Tus archivos siguen donde estaban").to_owned())
    });
}

fn con_las_carpetas<F>(s: &mut State, que: impl FnOnce(Arc<EngineManager>) -> F + Send + 'static)
where
    F: Future<Output = undaload_engines::Result<String>> + Send,
{
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    let pulso = s.entorno.pulso.clone();
    s.entorno.lanzar(async move {
        let fin = que(motores.clone())
            .await
            .map_err(undaload_engines::fallos::en_frase);
        let ahora = motores.carpetas_en_ed2k();
        buzon.enviar(crate::runtime::Evento::CarpetasEd2k(ahora, Some(fin)));
        pulso.notify_one();
    });
}

/// Cómo han quedado las carpetas que se comparten en eD2k.
pub(crate) fn carpetas(s: &mut State, ahora: Vec<PathBuf>, fin: Option<Result<String, String>>) {
    s.carpetas_ed2k = ahora;
    s.compartiendo_carpeta = false;
    match fin {
        Some(Ok(frase)) => s.avisar(Tono::Bien, frase),
        Some(Err(motivo)) => s.avisar(Tono::Mal(Sujeto::llamado(t!("Compartir"))), motivo),
        None => {}
    }
}

#[cfg(test)]
mod tests;
