//! Usar Undaload desde la Terminal y desde otro asistente. Apagado de fábrica, solo desde este Mac y con el permiso de la
//! persona para cada programa.
//!
//! Lo que se pide entra por el mismo sitio que lo que pide Undine ([`crate::directo::de_fuera`]): las mismas herramientas, los
//! mismos frenos y a la vista, en su conversación. Con una diferencia, y es a menos: lo pide otro, así que nada de lo que
//! diga cuenta como dicho por la persona, y lo que no tenga vuelta atrás se le pregunta a ella.

use std::collections::VecDeque;
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::oneshot;
use tokio::task::{AbortHandle, JoinSet};

use crate::errores::Sujeto;
use crate::runtime::{self, Buzon, Evento};
use crate::state::{State, Tono};

mod orden;
mod proceso;
mod protocolo;

pub use orden::atender;
use protocolo::{Paso, Sesion, resultado};

/// Por dónde se entra, junto a los ajustes. No es un puerto: desde otro equipo no se llega.
const ENCHUFE: &str = "puerta.sock";
/// Lo más que se admite en un mensaje.
const MAX_MENSAJE: u64 = 1 << 20;
/// Programas a la vez, y lo que puede esperar entre todos.
const A_LA_VEZ: usize = 8;
const EN_COLA: usize = 16;
/// Programas que se recuerdan. A los que se deja entrar no se les olvida nunca.
const CONOCIDOS: usize = 30;
/// Lo que se espera a que acabe algo. Después sigue, y se dice.
const PACIENCIA: Duration = Duration::from_secs(5 * 60);

/// Un programa que ha llamado, y si la persona le deja.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeFuera {
    /// Para la persona: cómo dice él que se llama, y desde qué app.
    pub nombre: String,
    /// Con qué se le reconoce, dicho por macOS: su firma y la de esa app.
    #[serde(default)]
    pub clave: String,
    pub entra: bool,
}

/// Lo que ha pedido uno al que se le deja.
#[derive(Debug)]
pub struct Pide {
    quien: String,
    herramienta: String,
    argumentos: String,
    responde: oneshot::Sender<String>,
}

#[derive(Debug, Default)]
pub struct Puerta {
    escucha: Option<AbortHandle>,
    cola: VecDeque<Pide>,
    /// Lo que se está haciendo, con el número de su llamada.
    va: Option<(String, Pide)>,
}

/// Lo que llega por la puerta.
#[derive(Debug)]
pub enum Suceso {
    /// ¿Se le deja a este? El nombre para la persona, y su clave.
    Llama(String, String, oneshot::Sender<bool>),
    Pide(Pide),
    /// No se ha podido abrir, y por qué.
    NoAbre(String),
}

/// La abre o la cierra, según lo que haya puesto la persona.
pub(crate) fn al_dia(s: &mut State) {
    let Some(ruta) = s.entorno.junto_a_ajustes(ENCHUFE) else {
        return;
    };
    if !s.preferencias.puerta {
        if let Some(escucha) = s.puerta.escucha.take() {
            // Con ella se van las conexiones abiertas.
            escucha.abort();
            let _ = std::fs::remove_file(ruta);
        }
        s.puerta.cola.clear();
        return;
    }
    if s.puerta.escucha.is_none() {
        let buzon = s.entorno.buzon();
        s.puerta.escucha = Some(s.entorno.lanzar_cortable(escuchar(ruta, buzon)));
    }
}

pub(crate) fn alternar(s: &mut State) {
    runtime::preferir(s, |p| p.puerta = !p.puerta);
    al_dia(s);
}

/// Lo que se escribe para llamarla: dónde está la app de verdad, que no está entre las órdenes de la Terminal.
pub(crate) fn como_se_llama(orden: &str) -> String {
    let app = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("undaload"));
    let app = app.to_string_lossy().replace('\'', r"'\''");
    format!("'{app}' {orden}")
}

/// Se le deja a ese, o ya no.
pub(crate) fn dejar(s: &mut State, clave: &str) {
    runtime::preferir(s, |p| {
        let suyo = p.puerta_de.iter_mut().find(|d| d.clave == clave);
        suyo.into_iter().for_each(|d| d.entra = !d.entra);
    });
}

pub(crate) fn recibir(s: &mut State, suceso: Suceso) {
    match suceso {
        Suceso::Llama(quien, clave, responde) => {
            let _ = responde.send(se_le_deja(s, quien, clave));
        }
        Suceso::Pide(p) => {
            if s.puerta.cola.len() < EN_COLA {
                s.puerta.cola.push_back(p);
                latir(s);
            } else {
                let _ = p.responde.send(
                    t!("Undaload tiene ya mucho en espera. Prueba dentro de un rato.").to_owned(),
                );
            }
        }
        Suceso::NoAbre(motivo) => {
            s.puerta.escucha = None;
            runtime::preferir(s, |p| p.puerta = false);
            s.avisar(
                Tono::Mal(Sujeto::llamado(t!("Ajustes"))),
                tf!("No se ha podido abrir la puerta para otros programas: {motivo}"),
            );
        }
    }
}

/// Al que llama por primera vez se le apunta sin dejarle, y se avisa a la persona. Si ya no caben más, se olvida al más antiguo de los
/// que no entran: uno sin firma cuenta como otro cada vez que se actualiza, y con la lista llena no se podría dejar entrar a nadie.
fn se_le_deja(s: &mut State, quien: String, clave: String) -> bool {
    if !s.preferencias.puerta || clave.is_empty() {
        return false;
    }
    if let Some(d) = s.preferencias.puerta_de.iter().find(|d| d.clave == clave) {
        return d.entra;
    }
    s.avisar(
        Tono::Ojo,
        tf!("«{quien}» quiere usar Undaload. Si le dejas, dilo en Ajustes, en «Desde la Terminal y otros asistentes»"),
    );
    runtime::preferir(s, |p| {
        while p.puerta_de.len() >= CONOCIDOS
            && let Some(sobra) = p.puerta_de.iter().position(|d| !d.entra)
        {
            p.puerta_de.remove(sobra);
        }
        p.puerta_de.push(DeFuera {
            nombre: quien,
            clave,
            entra: false,
        });
    });
    false
}

/// Empieza lo siguiente, si no se está con nada: ni con lo de fuera ni con lo que haya pedido la persona. Dice si ha cambiado algo.
pub(crate) fn latir(s: &mut State) -> bool {
    if s.puerta.va.is_some() || s.pensando || crate::directo::en_marcha(s) {
        return false;
    }
    while let Some(p) = s.puerta.cola.pop_front() {
        // Quien lo pidió ya se ha ido.
        if p.responde.is_closed() {
            continue;
        }
        if !s.va_directo {
            let _ = p
                .responde
                .send(t!("Undine no está disponible ahora.").to_owned());
            continue;
        }
        let (herramienta, argumentos) = (p.herramienta.clone(), p.argumentos.clone());
        let l = crate::directo::la_de_fuera(s, herramienta, argumentos);
        let (id, quien) = (l.id.clone(), p.quien.clone());
        s.puerta.va = Some((id, p));
        crate::directo::de_fuera(s, l, &quien);
        return true;
    }
    false
}

/// Se lo cuenta a quien lo pidió. Falso si no era de nadie de fuera.
pub(crate) fn contesta(s: &mut State, llamada: &str, dice: &str) -> bool {
    let suya = s.puerta.va.take_if(|(id, _)| *id == *llamada);
    let Some((_, p)) = suya else { return false };
    let _ = p.responde.send(dice.to_owned());
    true
}

async fn escuchar(ruta: PathBuf, buzon: Buzon) {
    let (oyente, de_quien) = match abrir(&ruta) {
        Ok(abierta) => abierta,
        Err(e) => {
            let motivo = undaload_engines::fallos::causa(&e);
            return buzon.enviar(Evento::Puerta(Suceso::NoAbre(motivo)));
        }
    };
    let mut van = JoinSet::new();
    loop {
        tokio::select! {
            llega = oyente.accept() => {
                let Ok((con, _)) = llega else {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                };
                let suya = con.peer_cred().is_ok_and(|c| c.uid() == de_quien);
                if suya && van.len() < A_LA_VEZ {
                    van.spawn(una(con, buzon.clone()));
                }
            }
            Some(_) = van.join_next(), if !van.is_empty() => {}
        }
    }
}

/// El enchufe, que solo abre la persona, y quién es ella.
fn abrir(ruta: &Path) -> std::io::Result<(UnixListener, u32)> {
    // El que dejó la vez anterior.
    let _ = std::fs::remove_file(ruta);
    let oyente = UnixListener::bind(ruta)?;
    std::fs::set_permissions(ruta, std::fs::Permissions::from_mode(0o600))?;
    Ok((oyente, std::fs::metadata(ruta)?.uid()))
}

/// Atiende a un programa hasta que cuelgue.
async fn una(con: UnixStream, buzon: Buzon) {
    let (lee, mut escribe) = con.into_split();
    let mut lee = BufReader::new(lee);
    let mut sesion = Sesion::default();
    loop {
        let mut linea = Vec::new();
        let mut corto = (&mut lee).take(MAX_MENSAJE);
        if corto.read_until(b'\n', &mut linea).await.is_err() || !linea.ends_with(b"\n") {
            return;
        }
        let sale = match sesion.atender(&linea) {
            Paso::Nada => continue,
            Paso::Dice(v) => v,
            Paso::Usa {
                id,
                herramienta,
                argumentos,
            } => {
                // Cada vez: quien tiene la conexión puede habérsela dado a otro.
                let ficha = proceso::ficha(lee.get_ref().as_ref());
                let (dice, mal) =
                    usar(&buzon, ficha, sesion.quien(), herramienta, argumentos).await;
                resultado(id, &dice, mal)
            }
        };
        if escribe
            .write_all(format!("{sale}\n").as_bytes())
            .await
            .is_err()
        {
            return;
        }
    }
}

/// Lo que ha salido, y si no se ha hecho.
async fn usar(
    buzon: &Buzon,
    ficha: Option<proceso::Ficha>,
    dice_ser: String,
    herramienta: String,
    argumentos: String,
) -> (String, bool) {
    let es = tokio::task::spawn_blocking(move || proceso::es(&ficha?)).await;
    let Some(es) = es.ok().flatten() else {
        let no = tf!(
            "macOS no sabe decir qué programa es «{dice_ser}», así que Undaload no le deja entrar."
        );
        return (no, true);
    };
    let quien = if dice_ser == es.app {
        dice_ser
    } else {
        let app = protocolo::limpio(&es.app);
        tf!("{dice_ser}, desde {app}")
    };
    let (deja, dejan) = oneshot::channel();
    buzon.enviar(Evento::Puerta(Suceso::Llama(quien.clone(), es.clave, deja)));
    if !dejan.await.unwrap_or(false) {
        let no = tf!(
            "Undaload aún no deja entrar a «{quien}». Se le deja en Ajustes, en «Desde la Terminal y otros asistentes»."
        );
        return (no, true);
    }
    let (responde, respuesta) = oneshot::channel();
    buzon.enviar(Evento::Puerta(Suceso::Pide(Pide {
        quien,
        herramienta,
        argumentos,
        responde,
    })));
    match tokio::time::timeout(PACIENCIA, respuesta).await {
        Ok(Ok(dice)) => (dice, false),
        Ok(Err(_)) => (t!("Undaload lo ha dejado sin hacer.").to_owned(), true),
        Err(_) => (
            t!("Aún no ha acabado. Puede que Undaload esté esperando a que alguien conteste en su ventana.")
                .to_owned(),
            true,
        ),
    }
}

#[cfg(test)]
pub(crate) mod pruebas;
