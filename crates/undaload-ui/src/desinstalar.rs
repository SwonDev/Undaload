//! Quitar un programa que instaló la app o un juego que preparó: desde su ficha, desde Ajustes o
//! pidiéndoselo al asistente. Siempre se enseña antes qué se va y qué se queda.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use undaload_brain::assistant::Decision;
use undaload_engines::desinstalar::{self, Impedimento, Quitado, Revisado};
use undaload_engines::store::Instalada;

use crate::biblioteca::acciones::apuntar_tirados;
use crate::chat::Eco;
use crate::errores::Sujeto;
use crate::formato;
use crate::jugar;
use crate::runtime::Evento;
use crate::state::{Dialogo, Mensaje, Rol, State};

/// Lo que se puede quitar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Quitable {
    /// Un programa que está en Aplicaciones.
    Programa(Instalada),
    /// Los datos de un juego que se abre con `ScummVM`.
    Juego(jugar::Preparado),
    /// Un juego de Windows, con su disco y sus partidas.
    DeWindows(crate::de_windows::Instalado),
}

impl Quitable {
    /// Cómo se llama.
    pub fn nombre(&self) -> &str {
        match self {
            Self::Programa(app) => &app.nombre,
            Self::Juego(juego) => &juego.titulo,
            Self::DeWindows(juego) => &juego.titulo,
        }
    }

    /// Qué versión es, o qué es si no tiene.
    pub fn version(&self) -> Option<&str> {
        match self {
            Self::Programa(app) => app.version.as_deref(),
            Self::Juego(_) | Self::DeWindows(_) => None,
        }
    }

    pub(crate) fn ruta(&self) -> &Path {
        match self {
            Self::Programa(app) => &app.ruta,
            Self::Juego(juego) => &juego.carpeta,
            Self::DeWindows(juego) => &juego.carpeta,
        }
    }
}

/// Todo lo que consta que se puede quitar: primero los programas.
pub fn todo(s: &State) -> Vec<Quitable> {
    let programas = s.instaladas.iter().cloned().map(Quitable::Programa);
    programas
        .chain(jugar::preparados(s).into_iter().map(Quitable::Juego))
        .chain(
            crate::de_windows::instalados(s)
                .into_iter()
                .map(Quitable::DeWindows),
        )
        .collect()
}

/// Lo que se sabe antes de quitarlo.
#[derive(Clone, Debug, PartialEq)]
pub enum Visto {
    /// Un programa y lo que ha guardado.
    Programa(Revisado),
    /// Lo que ocupa un juego.
    Juego(u64),
    /// Lo que ocupa uno de Windows, y cuántos archivos suyos parecen partidas o ajustes.
    DeWindows { ocupa: u64, partidas: usize },
}

/// En qué punto está.
#[derive(Clone, Debug, PartialEq)]
pub enum Paso {
    /// Comprobando que es ella y buscando lo suyo.
    Mirando,
    /// Falta que la persona diga que sí.
    Lista(Visto),
    /// Moviéndola a la Papelera.
    Quitando,
    /// Ya no está, y qué queda.
    Hecha(Quitado),
    /// No se puede, y por qué.
    Impedida(Impedimento),
}

fn casa() -> Option<PathBuf> {
    if cfg!(test) {
        // Una prueba no mira la biblioteca de nadie.
        return Some(std::env::temp_dir().join("undaload-casa-de-nadie"));
    }
    std::env::var_os("HOME").map(PathBuf::from)
}

/// Enseña qué se quitaría.
pub fn preguntar(s: &mut State, que: Quitable) {
    s.abrir(Dialogo::Desinstalar {
        que: que.clone(),
        // De uno de Windows es guardar sus partidas aparte: de entrada, sí.
        con_datos: matches!(que, Quitable::DeWindows(_)),
        elegidos: BTreeSet::new(),
        paso: Paso::Mirando,
    });
    s.llegar.apps.con_rutas = false;
    crate::llegar::iconos::pedir_el_de(s, que.ruta());
    let Some(casa) = casa() else { return };
    let (buzon, programas) = (s.entorno.buzon(), jugar::donde_scummvm(s));
    let quien_mas = s.entorno.mac.quien_mas();
    s.entorno.lanzar(async move {
        let visto = match &que {
            Quitable::Programa(app) => desinstalar::mirar(app, &casa, &quien_mas)
                .await
                .map(Visto::Programa),
            Quitable::Juego(juego) => desinstalar::mirar_juego(&juego.carpeta, &programas)
                .await
                .map(Visto::Juego),
            Quitable::DeWindows(juego) => mirar_de_windows(juego.clone()).await,
        };
        let paso = visto.map_or_else(Paso::Impedida, Paso::Lista);
        buzon.enviar(Evento::Desinstalacion(que.ruta().to_owned(), paso));
    });
}

/// Desde cuándo lo que hay en su disco lo ha escrito el juego.
fn desde(juego: &crate::de_windows::Instalado) -> std::time::SystemTime {
    std::time::UNIX_EPOCH + std::time::Duration::from_secs(juego.desde)
}

fn lugar_de(juego: &crate::de_windows::Instalado) -> undaload_engines::windows::lugar::Lugar {
    let todos = juego.carpeta.parent().unwrap_or(&juego.carpeta);
    undaload_engines::windows::lugar::Lugar::de(todos, &juego.clave)
}

async fn mirar_de_windows(juego: crate::de_windows::Instalado) -> Result<Visto, Impedimento> {
    let ocupa = desinstalar::mirar_juego(&juego.carpeta, &[]).await?;
    tokio::task::spawn_blocking(move || {
        let lugar = lugar_de(&juego);
        if lugar.abierto() {
            return Err(Impedimento::Abierto);
        }
        Ok(Visto::DeWindows {
            ocupa,
            partidas: lugar.partidas(desde(&juego)).len(),
        })
    })
    .await
    .map_err(|e| Impedimento::Fallo(undaload_engines::fallos::causa(&e)))?
}

/// Lo manda a la Papelera y, si se pide, antes copia sus partidas a una carpeta de la persona. Si no se pueden copiar
/// no se quita nada.
async fn quitar_de_windows(
    juego: crate::de_windows::Instalado,
    guardar: Option<PathBuf>,
) -> Result<(undaload_engines::salud::Tirado, Vec<PathBuf>), Impedimento> {
    mirar_de_windows(juego.clone()).await?;
    let suyo = juego.clone();
    let quedan = tokio::task::spawn_blocking(move || {
        let Some(juegos) = guardar else {
            return Ok(Vec::new());
        };
        let base = undaload_engines::directa::sanear_nombre(&tf!("Partidas de {}", suyo.titulo));
        // La de otra vez no se toca.
        let destino = (1..)
            .map(|n| match n {
                1 => juegos.join(&base),
                n => juegos.join(format!("{base} {n}")),
            })
            .find(|d| d.symlink_metadata().is_err())
            .unwrap_or_else(|| juegos.join(&base));
        lugar_de(&suyo)
            .guardar_partidas(desde(&suyo), &destino)
            .map(|cuantas| {
                if cuantas == 0 {
                    Vec::new()
                } else {
                    vec![destino]
                }
            })
    })
    .await
    .map_err(|e| Impedimento::Fallo(undaload_engines::fallos::causa(&e)))?
    .map_err(|e| Impedimento::Fallo(undaload_engines::fallos::en_frase(e)))?;
    let tirado = desinstalar::quitar_juego(&juego.carpeta, &juego.titulo, &[]).await?;
    Ok((tirado, quedan))
}

/// Elige o deja algo de lo suyo.
pub fn alternar(s: &mut State, ruta: PathBuf) {
    if let Some(Dialogo::Desinstalar { elegidos, .. }) = &mut s.dialogo
        && !elegidos.remove(&ruta)
    {
        elegidos.insert(ruta);
    }
}

/// La persona ha dicho que sí.
pub fn quitar_ya(s: &mut State) {
    let Some(Dialogo::Desinstalar {
        que,
        con_datos,
        elegidos,
        paso,
    }) = &mut s.dialogo
    else {
        return;
    };
    if !matches!(paso, Paso::Lista(_)) {
        return;
    }
    *paso = Paso::Quitando;
    let (que, con_datos) = (que.clone(), *con_datos);
    let elegidos: Vec<PathBuf> = elegidos.iter().cloned().collect();
    let Some(casa) = casa() else { return };
    let (buzon, motores) = (s.entorno.buzon(), s.entorno.motores());
    let (programas, quien_mas) = (jugar::donde_scummvm(s), s.entorno.mac.quien_mas());
    let juegos = motores.carpeta_para(undaload_engines::control::TipoContenido::Juegos);
    // Cerrar la app a la mitad dejaría el programa quitado y sus datos sin mover.
    let a_medias = s.entorno.a_medias();
    s.entorno.lanzar(async move {
        let _a_medias = a_medias;
        let app = match que {
            Quitable::Programa(app) => app,
            Quitable::DeWindows(juego) => {
                let carpeta = juego.carpeta.clone();
                let titulo = tf!("Quitar «{}»", juego.titulo);
                let guardar = juegos.ok().filter(|_| con_datos);
                let paso = match quitar_de_windows(juego, guardar).await {
                    Ok((tirado, quedan)) => {
                        apuntar_tirados(&motores, &buzon, &titulo, vec![tirado]);
                        Paso::Hecha(Quitado {
                            quedan,
                            ..Quitado::default()
                        })
                    }
                    Err(e) => Paso::Impedida(e),
                };
                buzon.enviar(Evento::Desinstalacion(carpeta, paso));
                return;
            }
            Quitable::Juego(juego) => {
                let fin =
                    desinstalar::quitar_juego(&juego.carpeta, &juego.titulo, &programas).await;
                let paso = match fin {
                    Ok(tirado) => {
                        let titulo = tf!("Quitar «{}»", juego.titulo);
                        apuntar_tirados(&motores, &buzon, &titulo, vec![tirado]);
                        Paso::Hecha(Quitado::default())
                    }
                    Err(e) => Paso::Impedida(e),
                };
                buzon.enviar(Evento::Desinstalacion(juego.carpeta, paso));
                return;
            }
        };
        let paso = match desinstalar::quitar(&app, &casa, &quien_mas, &elegidos).await {
            Ok(mut fin) => {
                let titulo = tf!("Desinstalar «{}»", app.nombre);
                let tirados = std::mem::take(&mut fin.tirados);
                apuntar_tirados(&motores, &buzon, &titulo, tirados);
                Paso::Hecha(fin)
            }
            Err(e) => Paso::Impedida(e),
        };
        buzon.enviar(Evento::Desinstalacion(app.ruta.clone(), paso.clone()));
        if !matches!(paso, Paso::Hecha(_) | Paso::Impedida(Impedimento::NoEsta)) {
            return;
        }
        let quedan = tokio::task::spawn_blocking(move || {
            let almacen = motores.store();
            almacen
                .olvidar_instalada(&app.ruta)
                .and_then(|()| almacen.instaladas())
        });
        if let Ok(Ok(instaladas)) = quedan.await {
            buzon.enviar(Evento::Instaladas(instaladas));
        }
    });
}

/// Ha avanzado. Si se cerró el cuadro, solo se cuenta el final.
pub(crate) fn recibir(s: &mut State, ruta: &Path, nuevo: Paso) {
    let ya_no_esta = matches!(nuevo, Paso::Hecha(_) | Paso::Impedida(Impedimento::NoEsta));
    let suyo = todo(s).into_iter().find(|q| q.ruta() == ruta);
    if ya_no_esta {
        s.instaladas.retain(|a| a.ruta != ruta);
        if let Some(Quitable::Juego(juego)) = &suyo {
            jugar::ya_no_esta(s, juego);
        }
        if let Some(Quitable::DeWindows(juego)) = &suyo {
            crate::de_windows::ya_no_esta(s, juego);
        }
    }
    if let Some(Dialogo::Desinstalar { que, paso, .. }) = &mut s.dialogo
        && que.ruta() == ruta
    {
        *paso = nuevo;
        return;
    }
    use crate::state::Tono;
    let Some(suyo) = suyo else { return };
    match nuevo {
        Paso::Hecha(_) => s.avisar_de(Tono::Bien, t!("En la Papelera"), suyo.nombre()),
        Paso::Impedida(e) => s.avisar(
            Tono::Mal(Sujeto::llamado(suyo.nombre())),
            explicar(&suyo, &e),
        ),
        _ => {}
    }
}

/// Por qué no se puede y qué hacer.
pub fn explicar(que: &Quitable, e: &Impedimento) -> String {
    if matches!(que, Quitable::DeWindows(_)) && *e == Impedimento::Abierto {
        return t!("Está abierto. Ciérralo, que lo que no se haya guardado se pierde, y vuelve a intentarlo.")
            .to_owned();
    }
    if matches!(que, Quitable::Juego(_) | Quitable::DeWindows(_)) {
        match e {
            Impedimento::NoEsta => {
                return t!("No hay nada suyo que quitar. Lo que se descargó sigue en Descargas.")
                    .to_owned();
            }
            Impedimento::EsOtro => {
                return t!("Lo que hay ahora en su sitio no es lo que preparó Undaload.")
                    .to_owned();
            }
            Impedimento::Abierto => {
                return t!(
                    "ScummVM está abierto y puede estar usándolo. Ciérralo y vuelve a \
                        intentarlo."
                )
                .to_owned();
            }
            Impedimento::Fallo(_) => {}
        }
    }
    match e {
        Impedimento::NoEsta => t!("Ya no está en Aplicaciones: no hay nada que quitar.").to_owned(),
        Impedimento::EsOtro => t!(
            "Lo que hay ahora en su sitio no es lo que instaló Undaload. Si no lo quieres, \
             arrástralo tú a la Papelera desde Aplicaciones."
        )
        .to_owned(),
        Impedimento::Abierto => t!("Está abierto. Ciérralo y vuelve a intentarlo.").to_owned(),
        Impedimento::Fallo(causa) => tf!("No se ha podido mover a la Papelera: {causa}"),
    }
}

/// Lo que se instaló o se preparó con una descarga, si sigue constando.
pub fn de_la_descarga(s: &State, id: &str) -> Option<Quitable> {
    let programa = s
        .instaladas
        .iter()
        .find(|a| a.descarga.as_deref() == Some(id));
    match programa {
        Some(app) => Some(Quitable::Programa(app.clone())),
        None => jugar::preparado_de(s, id)
            .map(Quitable::Juego)
            .or_else(|| crate::de_windows::instalado_de(s, id).map(Quitable::DeWindows)),
    }
}

/// Lo que se pide quitar con una frase: «desinstala VLC», «borra el juego Lure». Solo cuentan las que
/// hablan de programas o de juegos: «quita esa descarga» es otra cosa y la entiende el modelo.
pub(crate) fn pedido_en(frase: &str) -> Option<String> {
    let palabras: Vec<&str> = frase.split_whitespace().collect();
    let llanas: Vec<String> = palabras
        .iter()
        .map(|p| {
            formato::llano(p)
                .trim_matches(|c: char| !c.is_alphanumeric())
                .to_owned()
        })
        .collect();
    let dice =
        |i: usize, cuales: &[&str]| llanas.get(i).is_some_and(|p| cuales.contains(&p.as_str()));
    // «Puedes desinstalar…», «quiero quitar…», «por favor, …».
    let mut i = 0;
    while dice(
        i,
        &["por", "favor", "puedes", "podrias", "quiero", "oye", "me"],
    ) {
        i += 1;
    }
    let desinstala = dice(
        i,
        &["desinstala", "desinstalar", "desinstalame", "desinstales"],
    );
    let quita = dice(
        i,
        &[
            "quita", "quitar", "quitame", "borra", "borrar", "borrame", "elimina", "eliminar",
        ],
    );
    if !desinstala && !quita {
        return None;
    }
    i += 1;
    let mut de_programa = false;
    while dice(i, &["el", "la", "programa", "app", "aplicacion", "juego"]) {
        de_programa |= !dice(i, &["el", "la"]);
        i += 1;
    }
    if !desinstala && !de_programa {
        return None;
    }
    let nombre = palabras
        .get(i..)?
        .join(" ")
        .trim_end_matches(['.', '!', '?'])
        .trim_matches(['«', '»', '"'])
        .to_owned();
    (!nombre.is_empty()).then_some(nombre)
}

/// Si el mensaje pide quitar un programa o un juego, contesta. No hace falta el modelo, y así no puede proponer quitar
/// lo que no puso la app.
pub(crate) fn atender(s: &mut State, texto: &str) -> bool {
    let Some(nombre) = pedido_en(texto) else {
        return false;
    };
    let buscado = formato::llano(&nombre);
    if buscado == "undaload" {
        s.mensajes.push(Mensaje::nuevo(Rol::Usuario, texto));
        s.mensajes.push(Mensaje::nuevo(
            Rol::Asistente,
            t!("Miro todo lo que tengo en este Mac y te lo enseño antes de quitar nada."),
        ));
        crate::despedida::preguntar(s);
        return true;
    }
    let hay = todo(s);
    let iguales = |f: &dyn Fn(&str) -> bool| -> Vec<Quitable> {
        hay.iter()
            .filter(|q| f(&formato::llano(q.nombre())))
            .cloned()
            .collect()
    };
    let mut halladas = iguales(&|n| n == buscado);
    if halladas.is_empty() {
        halladas = iguales(&|n| buscado.split_whitespace().all(|p| n.contains(p)));
    }
    s.mensajes.push(Mensaje::nuevo(Rol::Usuario, texto));
    // El nombre de una app lo escribe su autor: al modelo no le llega.
    let (dicho, para_modelo) = match &halladas[..] {
        [una] => (
            tf!("Miro qué hay que quitar de {} y te pregunto.", una.nombre()),
            t!("Miro qué hay que quitar de eso y te pregunto."),
        ),
        [] => (
            tf!(
                "No consta que Undaload haya instalado «{nombre}», y yo solo quito lo que instalé. Tú puedes \
                 quitar cualquiera, con todo lo suyo, en Ajustes, «Quitar apps del todo»."
            ),
            t!("Ese programa no lo instaló Undaload y no se puede quitar desde aquí."),
        ),
        varias => {
            let nombres: Vec<&str> = varias.iter().map(Quitable::nombre).collect();
            (
                tf!("¿Cuál quieres quitar: {}?", nombres.join(", ")),
                t!("Hay varios que encajan. Pregunto cuál."),
            )
        }
    };
    s.mensajes.push(Mensaje {
        eco: Some(Eco {
            decision: Decision::Reply(para_modelo.to_owned()),
            descargas: Vec::new(),
        }),
        ..Mensaje::nuevo(Rol::Asistente, dicho)
    });
    if let [una] = &halladas[..] {
        preguntar(s, una.clone());
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(nombre: &str) -> Instalada {
        Instalada {
            ruta: Path::new("/Applications").join(format!("{nombre}.app")),
            identificador: format!("org.{}", nombre.to_lowercase()),
            nombre: nombre.to_owned(),
            version: None,
            equipo: None,
            descarga: Some("d1".to_owned()),
        }
    }

    #[test]
    fn solo_se_entiende_lo_que_habla_de_programas() {
        for (frase, nombre) in [
            ("Desinstala VLC", Some("VLC")),
            ("desinstálame el programa «OBS Studio»", Some("OBS Studio")),
            ("¿puedes desinstalar Rectangle?", Some("Rectangle")),
            ("borra la aplicación Rectangle.", Some("Rectangle")),
            ("quita esa descarga", None),
            (
                "quita el juego Lure of the Temptress",
                Some("Lure of the Temptress"),
            ),
            ("borra Metropolis", None),
            ("quita el límite", None),
            ("instala VLC", None),
            ("desinstala", None),
        ] {
            assert_eq!(pedido_en(frase).as_deref(), nombre, "{frase}");
        }
    }

    #[test]
    fn el_asistente_solo_ofrece_quitar_lo_que_instalo_la_app() {
        let mut s = State {
            instaladas: vec![app("VLC"), app("Rectangle"), app("Rectangle Pro")],
            ..State::default()
        };
        assert!(atender(&mut s, "desinstala vlc"));
        assert!(
            matches!(&s.dialogo, Some(Dialogo::Desinstalar { que, .. }) if que.nombre() == "VLC")
        );
        s.dialogo = None;
        assert!(
            atender(&mut s, "desinstala Rectangle"),
            "el que se llama justo así"
        );
        assert!(
            matches!(&s.dialogo, Some(Dialogo::Desinstalar { que, .. }) if que.nombre() == "Rectangle")
        );
        s.dialogo = None;
        assert!(atender(&mut s, "desinstala Photoshop"));
        assert!(s.dialogo.is_none());
        assert!(
            s.mensajes
                .last()
                .is_some_and(|m| m.texto.contains("No consta"))
        );
        // Al modelo no le llega ningún nombre de los que ponen los autores.
        for m in crate::chat::mensajes(&s.mensajes[1..2], &[], &[]) {
            assert!(!m.content.contains("VLC"), "{}", m.content);
        }
        assert!(!atender(&mut s, "pausa todo"));
    }

    #[test]
    fn cerrar_el_cuadro_no_pierde_el_final() {
        let mut s = State {
            instaladas: vec![app("VLC")],
            ..State::default()
        };
        let ruta = app("VLC").ruta;
        recibir(&mut s, &ruta, Paso::Impedida(Impedimento::Abierto));
        assert_eq!(s.instaladas.len(), 1);
        assert!(s.aviso.is_some());
        recibir(&mut s, &ruta, Paso::Hecha(Quitado::default()));
        assert!(s.instaladas.is_empty());
    }
}
