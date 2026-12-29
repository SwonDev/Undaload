//! Los archivos de la persona que no son de Undaload, y sus Atajos de macOS. Lo que se puede tocar y cómo se hace sin pisar nada
//! lo lleva [`undaload_engines::a_mano`]; aquí se cuenta y se apunta para poder deshacerlo.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;
use undaload_brain::agente::Hecho;
use undaload_brain::agente::orden::ConArchivos;
use undaload_brain::agente::recibo::Recibo;
use undaload_engines::a_mano::{self, Paso, Repetidos};
use undaload_engines::fallos::en_frase;

use super::hacer::{Sigue, corto, dentro};
use crate::formato;
use crate::runtime::Evento;
use crate::state::State;

/// Nombres que se le enseñan al modelo de una carpeta.
const LINEAS: usize = 200;
/// Lo que se le deja a un Atajo: los hay que preguntan algo a la persona.
const PLAZO: Duration = Duration::from_secs(300);
/// Letras de lo que contesta un Atajo.
const MAX_SALIDA: usize = 4_000;
const SHORTCUTS: &str = "/usr/bin/shortcuts";

/// Qué va a pasar, para el paso y para la tarjeta.
pub(super) fn en_breve(carpeta: &str, que: &ConArchivos) -> String {
    let aqui = donde(carpeta);
    match que {
        ConArchivos::Ver(_) | ConArchivos::Repetidos => tf!("Mirar {aqui}"),
        ConArchivos::Crear => tf!("Crear la carpeta {aqui}"),
        ConArchivos::Mover(n, a) => tf!("Llevar {} a {}", cuales(n), donde(a)),
        ConArchivos::Copiar(n, a) => tf!("Copiar {} en {}", cuales(n), donde(a)),
        ConArchivos::Nombrar(n, a) => tf!("Llamar «{}» a «{}»", dentro(a), dentro(n)),
        ConArchivos::Tirar(n) => tf!("Tirar {} a la Papelera", cuales(n)),
        ConArchivos::TirarCopias(n, quedan) => match &n[..] {
            [_] => tf!("Quitar una copia repetida de {}", cuales(quedan)),
            varias => tf!("Quitar {} copias repetidas", varias.len()),
        },
    }
}

/// Esa carpeta, escrita con su ruta o como la dice ella: «Descargas/Mis cosas».
pub(super) fn la_carpeta(escrita: &str) -> Result<PathBuf, String> {
    let tal_cual = a_mano::suya(escrita).map_err(en_frase);
    if tal_cual.as_ref().is_ok_and(|r| r.is_dir()) || escrita.trim().starts_with('/') {
        return tal_cual;
    }
    let dicha = escrita.trim().trim_start_matches("~/");
    crate::directo::la_que_dice(dicha)
        .and_then(|r| a_mano::suya(&r.to_string_lossy()).ok())
        .map_or(tal_cual, Ok)
}

/// La de una orden: si es para crearla, basta con que esté la de encima.
fn la_de(escrita: &str, que: &ConArchivos) -> Result<PathBuf, String> {
    let nueva = escrita.trim().trim_end_matches('/').rsplit_once('/');
    match (que, nueva) {
        (ConArchivos::Crear, Some((encima, nombre))) if !encima.is_empty() => {
            let ruta = la_carpeta(encima)?.join(nombre);
            a_mano::suya(&ruta.to_string_lossy()).map_err(en_frase)
        }
        _ => la_carpeta(escrita),
    }
}

/// Cada copia que se va, con la que se queda en su lugar. Solo las que constan iguales: se han comparado, y no han cambiado desde entonces.
/// La que se queda tiene que ser otro archivo, no el mismo escrito de otra forma.
///
/// # Errors
/// Por qué no se quita ninguna, para el modelo.
fn parejas(
    carpeta: &Path,
    se_van: &[String],
    quedan: &[String],
) -> Result<Vec<(String, String)>, String> {
    let el_mismo = |a: &String, b: &String| a_mano::es_el_mismo(&carpeta.join(a), &carpeta.join(b));
    for (n, se_va) in se_van.iter().enumerate() {
        let mut otra_vez = quedan.iter().chain(&se_van[..n]);
        if let Some(ya) = otra_vez.find(|ya| el_mismo(ya, se_va)) {
            return Err(format!(
                "NOT DONE: «{}» and «{}» are the same file, not two copies: it cannot go and stay, nor go twice. Leave it out of nombres.",
                dentro(se_va),
                dentro(ya)
            ));
        }
    }
    let sabida = |nombre: &String| {
        a_mano::huella_sabida(&carpeta.join(nombre)).ok_or_else(|| {
            format!(
                "NOT DONE: «{}» has not been compared, or it has changed since. Use archivos with que repetidos on this folder, and then ask again with \
                 the names that come out.",
                dentro(nombre)
            )
        })
    };
    let quedan: Vec<(&String, String)> = quedan
        .iter()
        .map(|q| Ok((q, sabida(q)?)))
        .collect::<Result<_, String>>()?;
    let pareja = |nombre: &String| {
        let suya = sabida(nombre)?;
        let queda = quedan.iter().find(|(_, huella)| *huella == suya);
        let (queda, _) = queda.ok_or_else(|| {
            format!(
                "NOT DONE: «{}» is not the same inside as any of the ones in se_queda, so it is not a copy of them. Leave it out, or add to se_queda the one \
                 that stays of its group.",
                dentro(nombre)
            )
        })?;
        Ok((nombre.clone(), (*queda).clone()))
    };
    se_van.iter().map(pareja).collect()
}

/// Lo que se dice antes de quitar copias: el nombre de cada una que se va y el de la que se queda.
///
/// # Errors
/// Por qué no se quita ninguna.
pub(super) fn cual_por_cual(carpeta: &str, que: &ConArchivos) -> Result<Vec<String>, String> {
    let ConArchivos::TirarCopias(se_van, quedan) = que else {
        return Ok(Vec::new());
    };
    let ruta = la_carpeta(carpeta)?;
    let como = |nombre: &str| {
        let mide = ruta.join(nombre).symlink_metadata().map_or(0, |m| m.len());
        format!("«{}» ({})", dentro(nombre), formato::tamano(mide))
    };
    let parejas = parejas(&ruta, se_van, quedan)?;
    let lineas = parejas
        .iter()
        .map(|(se_va, queda)| tf!("Se va {} y se queda {}", como(se_va), como(queda)));
    Ok(lineas.collect())
}

/// Dónde está, para la tarjeta. Si va a otra carpeta, las dos con su ruta: puede haber más de una con ese nombre.
pub(super) fn en_que_sitio(carpeta: &str, que: &ConArchivos) -> String {
    let ruta = la_de(carpeta, que).unwrap_or_else(|_| PathBuf::from(carpeta));
    let ruta = formato::ruta_visible(&ruta);
    match que {
        ConArchivos::Mover(_, a) | ConArchivos::Copiar(_, a) => {
            let a = la_carpeta(a).unwrap_or_else(|_| PathBuf::from(a));
            tf!("De {} a {}", ruta, formato::ruta_visible(&a))
        }
        _ => tf!("En {}", ruta),
    }
}

fn donde(ruta: &str) -> String {
    let nombre = Path::new(ruta.trim_end_matches('/')).file_name();
    tf!(
        "«{}»",
        dentro(&nombre.map_or(ruta.into(), |n| n.to_string_lossy()))
    )
}

fn cuales(nombres: &[String]) -> String {
    match nombres {
        [uno] => tf!("«{}»", dentro(&corto(uno))),
        varios => tf!("{} cosas", varios.len()),
    }
}

/// Cada una de las que toca, para verlas todas antes de decir que sí.
pub(super) fn lista(que: &ConArchivos) -> Vec<String> {
    match que {
        ConArchivos::Mover(n, _) | ConArchivos::Copiar(n, _) | ConArchivos::Tirar(n)
            if n.len() > 1 =>
        {
            n.iter().map(|n| dentro(n)).collect()
        }
        _ => Vec::new(),
    }
}

/// ¿Son sitios de la persona?
///
/// # Errors
/// Por qué no, para el modelo.
pub(super) fn se_puede(carpeta: &str, que: &ConArchivos) -> Result<(), String> {
    let ruta = la_de(carpeta, que)?;
    match que {
        ConArchivos::Mover(_, a) | ConArchivos::Copiar(_, a) => la_carpeta(a).map(|_| ()),
        ConArchivos::Tirar(nombres) => {
            let se_van: Vec<PathBuf> = nombres.iter().map(|n| ruta.join(n)).collect();
            let Some(sin) = a_mano::sin_ninguna(&se_van) else {
                return Ok(());
            };
            let nombre = sin.file_name().unwrap_or_default().to_string_lossy();
            Err(format!(
                "NOT DONE: every copy of «{}» is in nombres and none would stay. Say which one stays in se_queda: the one they want, if they have said it; if not, ask them.",
                dentro(&nombre)
            ))
        }
        _ => Ok(()),
    }
}

/// Si se tira una carpeta, lo que lleva dentro: se dice antes de preguntar.
///
/// # Errors
/// Si lleva la terminación de un archivo y es una carpeta: se tiraría sin preguntar.
pub(super) fn cuanto_se_tira(carpeta: &str, que: &ConArchivos) -> Result<Option<String>, String> {
    let ConArchivos::Tirar(nombres) = que else {
        return Ok(None);
    };
    let ruta = la_carpeta(carpeta)?;
    let suyas: Vec<_> = nombres
        .iter()
        .map(|n| ruta.join(n))
        .filter(|r| r.is_dir())
        .collect();
    if suyas.is_empty() {
        return Ok(None);
    }
    if nombres.len() == 1
        && nombres[0].contains('.')
        && !undaload_engines::biblioteca::es_paquete(&suyas[0])
    {
        return Err("That is a whole folder, though its name looks like a file: look inside and bin what they say, by name.".to_owned());
    }
    let (mut cosas, mut bytes, mut mas) = (0, 0, false);
    for d in suyas.iter().map(|r| a_mano::dentro(r)) {
        cosas += d.cosas;
        bytes += d.bytes;
        mas |= d.hay_mas;
    }
    let ocupa = formato::tamano(bytes);
    let donde = formato::ruta_visible(&ruta);
    Ok(Some(if mas {
        tf!("En {donde}. Dentro hay más de {cosas} archivos, que ocupan más de {ocupa}.")
    } else if cosas == 1 {
        tf!("En {donde}. Dentro hay un archivo, que ocupa {ocupa}.")
    } else {
        tf!("En {donde}. Dentro hay {cosas} archivos, que ocupan {ocupa}.")
    }))
}

/// Lo hace, y apunta en su paso cómo deshacerlo.
pub(super) fn hacer(s: &State, carpeta: String, que: ConArchivos) -> Sigue {
    let paso = super::manos::el_paso_de_ahora(s);
    let buzon = s.entorno.buzon();
    Sigue::Aparte(Box::pin(async move {
        let hecho = tokio::task::spawn_blocking(move || hacerlo(&carpeta, &que)).await;
        let (pasos, hecho) = hecho.map_err(|e| {
            let por = undaload_engines::fallos::causa(&e);
            format!("It could not be done: {por}.")
        })?;
        if let Some((trabajo, paso)) = paso.filter(|_| !pasos.is_empty()) {
            buzon.enviar(Evento::ArchivosTocados(trabajo, paso, pasos));
        }
        hecho
    }))
}

/// Lo que se ha llegado a hacer, aunque a mitad algo haya fallado, y lo que se le cuenta al modelo.
fn hacerlo(carpeta: &str, que: &ConArchivos) -> (Vec<Paso>, Result<Hecho, String>) {
    let ruta = match la_de(carpeta, que) {
        Ok(ruta) => ruta,
        Err(e) => return (Vec::new(), Err(e)),
    };
    let ajeno = tf!("los nombres de la carpeta {}", donde(carpeta));
    let con_nombres = |texto: String| Hecho {
        ajeno: Some(ajeno.clone()),
        ..Hecho::dice(texto)
    };
    let (nombres, a) = match que {
        ConArchivos::Ver(busca) => {
            let hay = a_mano::ver(&ruta).map_err(|e| {
                let mut dice = en_frase(e);
                if let Some(app) = super::apps::en_esa_ruta(carpeta) {
                    let _ = write!(
                        dice,
                        " But {} is an app of this Mac: what it keeps is read in its window, with ver_app.",
                        dentro(&app.nombre)
                    );
                }
                dice
            });
            let dicho = hay.map(|hay| con_nombres(contada(carpeta, &hay, busca.as_deref())));
            return (Vec::new(), dicho);
        }
        ConArchivos::Repetidos => {
            let hay = a_mano::repetidos(&ruta).map_err(en_frase);
            let dicho = hay.map(|r| con_nombres(las_repetidas(carpeta, &r)));
            return (Vec::new(), dicho);
        }
        ConArchivos::Crear => {
            let esta = |que: &str| {
                let no = "The folder is not there.";
                Ok(Hecho::queda(Recibo::mirado(Some(ruta.is_dir()), que, no)))
            };
            return match a_mano::crear(&ruta) {
                Ok(Some(nueva)) => (vec![nueva], esta("The folder is there now.")),
                Ok(None) => (Vec::new(), esta("That folder was already there.")),
                Err(e) => (Vec::new(), Err(en_frase(e))),
            };
        }
        ConArchivos::Mover(n, a) | ConArchivos::Copiar(n, a) => (n.clone(), Some(a)),
        ConArchivos::Nombrar(n, _) => (vec![n.clone()], None),
        ConArchivos::Tirar(n) => (n.clone(), None),
        // Entre la pregunta y el sí han podido cambiar: se vuelve a mirar que siguen siendo iguales.
        ConArchivos::TirarCopias(n, quedan) => match parejas(&ruta, n, quedan) {
            Ok(_) => (n.clone(), None),
            Err(no) => return (Vec::new(), Err(no)),
        },
    };
    let destino = match a.map(|a| la_carpeta(a)).transpose() {
        Ok(a) => a,
        Err(e) => return (Vec::new(), Err(e)),
    };
    let (mut pasos, mut bien, mut mal) = (Vec::new(), 0_usize, String::new());
    for nombre in &nombres {
        let cosa = ruta.join(nombre);
        let hecho = match (que, &destino) {
            (ConArchivos::Mover(..), Some(a)) => a_mano::llevar(&cosa, a),
            (ConArchivos::Copiar(..), Some(a)) => a_mano::copiar(&cosa, a).map(|p| vec![p]),
            (ConArchivos::Nombrar(_, nuevo), _) => a_mano::nombrar(&cosa, nuevo).map(|p| vec![p]),
            _ => a_mano::tirar(&cosa).map(|p| vec![p]),
        };
        match hecho {
            Ok(suyos) => {
                bien += 1;
                pasos.extend(suyos);
            }
            Err(e) => {
                let _ = write!(mal, "\n«{}»: {}", dentro(&corto(nombre)), en_frase(e));
            }
        }
    }
    // Se mira en el disco: lo nuevo y lo llevado están donde se dice.
    let estan = pasos.iter().all(|p| match p {
        Paso::Nuevo(a) => a.symlink_metadata().is_ok(),
        Paso::Llevado { de, a } => a.symlink_metadata().is_ok() && de.symlink_metadata().is_err(),
    });
    let hecho = if bien == 0 {
        Err(format!("Nothing done.{mal}"))
    } else {
        let que = if mal.is_empty() {
            let de = formato::ruta_visible(&ruta);
            format!(
                "{bien} of {bien}, from «{}». They can undo it.",
                dentro(&de)
            )
        } else {
            format!("{bien} of {}. Not these:{mal}", nombres.len())
        };
        let no = "Something is not where it should be: look at the folder.";
        Ok(Hecho {
            ajeno: (!mal.is_empty()).then(|| ajeno.clone()),
            ..Hecho::queda(Recibo::mirado(Some(estan), que, no))
        })
    };
    (pasos, hecho)
}

/// Lo que hay en una carpeta. Los nombres los ha puesto cualquiera: van entre comillas.
fn contada(carpeta: &str, hay: &[a_mano::Cosa], busca: Option<&str>) -> String {
    let palabras: Vec<String> = busca
        .map(formato::llano)
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let suyas: Vec<&a_mano::Cosa> = hay
        .iter()
        .filter(|c| {
            let nombre = formato::llano(&c.nombre);
            palabras.is_empty() || palabras.iter().any(|p| nombre.contains(p.as_str()))
        })
        .collect();
    let mut dice = format!(
        "{}: {} things, {} shown.",
        donde(carpeta),
        hay.len(),
        suyas.len().min(LINEAS)
    );
    for c in suyas.iter().take(LINEAS) {
        // Entero: con uno recortado no se podría pedir nada.
        let _ = write!(dice, "\n«{}»", dentro(&c.nombre));
        if c.carpeta {
            dice.push_str(" folder");
        } else if let Some(bytes) = c.bytes {
            let _ = write!(dice, " {}", formato::tamano(bytes));
        }
        if let Some(cuando) = c.cambiado {
            let _ = write!(dice, ", {}", formato::dia(cuando));
        }
    }
    if suyas.len() > LINEAS {
        let _ = write!(dice, "\nAnd {} more: use busca.", suyas.len() - LINEAS);
    }
    dice
}

/// Los que llevan dentro lo mismo, por grupos y con su nombre entero.
fn las_repetidas(carpeta: &str, r: &Repetidos) -> String {
    let nombrados = |n: &[String]| {
        let nombres: Vec<String> = n.iter().map(|n| format!("«{}»", dentro(n))).collect();
        nombres.join(", ")
    };
    let mut dice = if r.grupos.is_empty() {
        format!(
            "In {} no file has the same inside as another. Two that only look alike by their name are not copies: never call them repeated.",
            donde(carpeta)
        )
    } else {
        format!(
            "In {}, files with exactly the same inside, group by group:",
            donde(carpeta)
        )
    };
    let mut van = 0;
    for (mide, nombres) in &r.grupos {
        van += nombres.len();
        if van > LINEAS {
            dice.push_str("\nAnd more groups: do these first and look again.");
            break;
        }
        let _ = write!(
            dice,
            "\n- {} each: {}",
            formato::tamano(*mide),
            nombrados(nombres)
        );
    }
    if !r.grupos.is_empty() {
        dice.push_str(
            "\nTo remove the spare ones, papelera, all the groups in one call: in nombres the ones that go, and in se_queda the one that stays of each group. \
             If they have said which one they want, that one and no other. If they have not, the one with the plainest name. The app asks them, naming both.",
        );
    }
    for (que, nombres) in [
        ("Only in iCloud, so not compared", &r.en_la_nube),
        ("Could not be read, so not compared", &r.sin_leer),
    ] {
        if !nombres.is_empty() {
            let _ = write!(dice, "\n{que}: {}.", nombrados(nombres));
        }
    }
    if r.carpetas > 0 {
        let _ = write!(
            dice,
            "\nFolders inside it, not looked into: {}. Say so if it matters.",
            r.carpetas
        );
    }
    dice
}

/// Ha acabado: se apunta cómo deshacerlo.
pub(crate) fn tocados(s: &mut State, trabajo: u64, paso: usize, pasos: Vec<Paso>) {
    if let Some(p) = super::trabajo(s, trabajo).and_then(|t| t.pasos.get_mut(paso)) {
        p.vuelta.push(super::encargarse::DeVuelta::Archivos(pasos));
    }
    super::tocar_mensaje(s, trabajo, |_| {});
}

/// Los Atajos que hay, o usa uno.
pub(super) fn atajos(usa: Option<String>, texto: Option<String>) -> Sigue {
    Sigue::Aparte(Box::pin(async move {
        let nombres = pedir(&["list"], None).await?;
        let hay: Vec<&str> = nombres
            .lines()
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .collect();
        let Some(usa) = usa else {
            let dicho: Vec<String> = hay
                .iter()
                .take(LINEAS)
                .map(|n| format!("«{}»", dentro(n)))
                .collect();
            return Ok(Hecho::dice(if dicho.is_empty() {
                "They have no Shortcuts.".to_owned()
            } else {
                format!("Their Shortcuts: {}", dicho.join(", "))
            }));
        };
        let suyo = hay
            .iter()
            .find(|n| formato::llano(n) == formato::llano(&usa))
            .ok_or("There is no Shortcut with that name.")?;
        // Tras «--», un nombre que empiece por guion no es una opción.
        let sale = pedir(&["run", "--", suyo], texto).await?;
        let sale: String = sale.chars().take(MAX_SALIDA).collect();
        // Consta que ha acabado; lo que haya hecho por el camino solo lo sabe él.
        let nada = sale.trim().is_empty();
        let que = if nada {
            "The Shortcut has finished and returned nothing.".to_owned()
        } else {
            format!(
                "The Shortcut has finished and returned: «{}»",
                dentro(&sale)
            )
        };
        Ok(Hecho {
            ajeno: (!nada).then(|| tf!("lo que devuelve el Atajo «{}»", dentro(suyo))),
            ..Hecho::queda(Recibo::mirado(Some(true), que, ""))
        })
    }))
}

/// Le pide algo a `shortcuts` y espera a lo que conteste.
async fn pedir(que: &[&str], entra: Option<String>) -> Result<String, String> {
    const NO: &str = "The Shortcut has not worked.";
    if cfg!(test) {
        // Una prueba no usa los de nadie.
        return Ok(String::new());
    }
    let mut orden = Command::new(SHORTCUTS);
    // Lo que se le da va en un archivo, que es como lo admite. Al soltarlo se borra.
    let no = |e: std::io::Error| format!("{NO} {}.", undaload_engines::fallos::causa(&e));
    let entra = entra.map(DeEntrada::nueva).transpose().map_err(no)?;
    let (verbo, resto) = que.split_first().ok_or(NO)?;
    orden.arg(verbo);
    if let Some(entra) = &entra {
        orden.arg("--input-path").arg(&entra.0);
    }
    let salida = orden
        .args(resto)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .output();
    let salida = tokio::time::timeout(PLAZO, salida)
        .await
        .map_err(|_| "The Shortcut has not finished in five minutes.")?
        .map_err(no)?;
    if !salida.status.success() {
        return Err(NO.to_owned());
    }
    Ok(String::from_utf8_lossy(&salida.stdout).into_owned())
}

/// El texto que se le da a un Atajo, en un archivo que solo lee la persona.
struct DeEntrada(std::path::PathBuf);

impl DeEntrada {
    fn nueva(texto: String) -> std::io::Result<Self> {
        use std::io::Write as _;
        use std::os::unix::fs::OpenOptionsExt as _;
        static VAN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let van = VAN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let nombre = format!("undaload-atajo-{}-{van}.txt", std::process::id());
        let ruta = std::env::temp_dir().join(nombre);
        let mut opciones = std::fs::OpenOptions::new();
        let mut archivo = opciones
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&ruta)?;
        let suyo = Self(ruta);
        archivo.write_all(texto.as_bytes())?;
        Ok(suyo)
    }
}

impl Drop for DeEntrada {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
