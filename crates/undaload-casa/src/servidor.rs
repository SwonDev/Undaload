//! Lo que se contesta a los demás aparatos.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use hyper::body::Incoming;
use hyper::header::CONTENT_LENGTH;
use hyper::{Method, Request, StatusCode};
use tokio::sync::oneshot;
use undaload_sistema::letras::fuerza_el_sentido;

use crate::cliente::Sitio;
use crate::escucha::{Quien, Respuesta, dato, estado, json, leer_json, no};
use crate::mensajes::{Acuerdo, Ficha, Oferta, Presentacion, RAIZ};
use crate::nombres::limpio;
use crate::recepcion::{NoEntra, Sesion, cabe, prever};
use crate::vecindad::{
    Aparato, Marcha, Pendiente, Peticion, Respuesta as Contesta, Sentido, Traslado, Yo,
};
use crate::{Fallo, Huella, MAX_ARCHIVOS};

/// Una presentación de verdad no llega a un kilobyte.
const TOPE_CORTO: usize = 16 * 1024;
/// La lista de lo que se ofrece: veinte mil archivos con nombres largos.
const TOPE_OFERTA: usize = 24 * 1024 * 1024;
/// Un mensaje más largo se manda como archivo.
const TOPE_TEXTO: usize = 64 * 1024;
/// Envíos entrando a la vez, y gente esperando un sí.
const A_LA_VEZ: usize = 4;
/// Lo que se espera a que la persona conteste.
const PLAZO_RESPUESTA: Duration = Duration::from_secs(120);
/// Después de tantos noes, no se le vuelve a enseñar en un rato.
const NOES: u8 = 3;
const DESCANSO: Duration = Duration::from_secs(30 * 60);

pub(crate) async fn atender(yo: Arc<Yo>, peticion: Request<Incoming>, quien: Quien) -> Respuesta {
    // Sin certificado no se llega hasta aquí.
    let Some(huella) = quien.huella else {
        return estado(StatusCode::UNAUTHORIZED);
    };
    let camino = peticion.uri().path().to_owned();
    let cual = (peticion.method(), camino.strip_prefix(RAIZ));
    match cual {
        (&Method::GET, Some("/info")) => json(&yo.presentacion()),
        (&Method::POST, Some("/register")) => presentarse(&yo, peticion, quien, huella).await,
        (&Method::POST, Some("/prepare-upload")) => ofrecer(&yo, peticion, quien, huella).await,
        (&Method::POST, Some("/upload")) => subir(&yo, peticion, quien, huella).await,
        (&Method::POST, Some("/cancel")) => cancelar(&yo, &peticion, huella),
        (&Method::GET, None) if camino == "/api/localsend/v1/info" => json(&yo.presentacion()),
        (&Method::POST, None) if camino == crate::pareja::CAMINO => {
            crate::pareja::atender(&yo, peticion, huella).await
        }
        (&Method::POST, None) if camino == crate::seguir::CAMINO => {
            crate::seguir::atender(&yo, peticion, huella).await
        }
        (&Method::POST, None) if camino == crate::iguales::CAMINO => {
            crate::iguales::atender(&yo, peticion, huella).await
        }
        (&Method::POST, None) if camino == crate::iguales::CAMINO_TRAER => {
            crate::iguales::dar(&yo, peticion, huella).await
        }
        _ => estado(StatusCode::NOT_FOUND),
    }
}

async fn presentarse(
    yo: &Yo,
    peticion: Request<Incoming>,
    quien: Quien,
    huella: Huella,
) -> Respuesta {
    let suya: Presentacion = match leer_json(peticion.into_body(), TOPE_CORTO).await {
        Ok(suya) => suya,
        Err(r) => return r,
    };
    // Dice ser otro del que ha demostrado ser: se le contesta, pero no se le apunta.
    if Huella::leer(&suya.fingerprint) == Some(huella)
        && suya.port != 0
        && let Some(sitio) = sitio(yo, quien, suya.port)
    {
        yo.ver(huella, &suya, sitio);
    }
    json(&yo.presentacion())
}

/// Por qué red se llega a quien ha llamado.
fn sitio(yo: &Yo, quien: Quien, puerto: u16) -> Option<Sitio> {
    let std::net::IpAddr::V4(ip) = quien.ip else {
        return None;
    };
    let red = yo.red_de(ip)?;
    Some(Sitio { red, ip, puerto })
}

/// Quita la petición de la vista si quien pide se cansa de esperar.
struct Espera<'a> {
    yo: &'a Yo,
    id: u64,
}

impl Drop for Espera<'_> {
    fn drop(&mut self) {
        self.yo
            .dentro()
            .peticiones
            .retain(|p| p.peticion.id != self.id);
        self.yo.publicar();
    }
}

async fn ofrecer(
    yo: &Arc<Yo>,
    peticion: Request<Incoming>,
    quien: Quien,
    huella: Huella,
) -> Respuesta {
    let oferta: Oferta = match leer_json(peticion.into_body(), TOPE_OFERTA).await {
        Ok(oferta) => oferta,
        Err(r) => return r,
    };
    if Huella::leer(&oferta.info.fingerprint) != Some(huella) {
        return no(
            StatusCode::FORBIDDEN,
            "La huella no es la de tu certificado",
        );
    }
    // Lo que no puede ser se dice antes de molestar a nadie.
    let bytes = match medir(yo, &oferta.files) {
        Ok(bytes) => bytes,
        Err(r) => return r,
    };
    if prever(&oferta.files).is_none() {
        return no(StatusCode::BAD_REQUEST, "Hay un nombre que no se admite");
    }
    let texto = mensaje(&oferta);
    let de = yo.retrato_de(huella, &oferta.info);
    // Lo suyo entra solo; un mensaje se enseña siempre, que para eso lo manda.
    if (!de.de_confianza || texto.is_some())
        && let Err(r) = pedir_permiso(yo, &oferta.files, (&de, false), bytes, texto.clone()).await
    {
        return r;
    }
    if texto.is_some() {
        // Ya se ha leído: no hay nada más que mandar.
        return estado(StatusCode::NO_CONTENT);
    }
    aceptar(yo, &oferta.files, de, quien.ip)
}

/// Lo que deja quien solo tiene un enlace: entra si en el Mac dicen que sí.
pub(crate) async fn ofrecer_de_paso(
    yo: &Arc<Yo>,
    fichas: &HashMap<String, Ficha>,
    de: Aparato,
    ip: IpAddr,
) -> Respuesta {
    let bytes = match medir(yo, fichas) {
        Ok(bytes) => bytes,
        Err(r) => return r,
    };
    if prever(fichas).is_none() {
        return no(StatusCode::BAD_REQUEST, "Hay un nombre que no se admite");
    }
    if let Err(r) = pedir_permiso(yo, fichas, (&de, true), bytes, None).await {
        return r;
    }
    aceptar(yo, fichas, de, ip)
}

/// Pregunta a la persona si entra, y espera a que conteste. El error ya es lo que se le dice a quien manda.
async fn pedir_permiso(
    yo: &Arc<Yo>,
    fichas: &HashMap<String, Ficha>,
    (de, de_paso): (&Aparato, bool),
    bytes: u64,
    texto: Option<String>,
) -> Result<(), Respuesta> {
    let huella = de.huella;
    let (contesta, respuesta) = oneshot::channel();
    let id = yo.numero();
    {
        let mut d = yo.dentro();
        let insiste = d
            .noes
            .get(&huella)
            .is_some_and(|(veces, cuando)| *veces >= NOES && cuando.elapsed() < DESCANSO);
        if insiste {
            return Err(no(StatusCode::FORBIDDEN, "Ha dicho que no"));
        }
        let ya = d.peticiones.iter().any(|p| p.peticion.de.huella == huella);
        if ya || d.peticiones.len() >= A_LA_VEZ {
            return Err(no(StatusCode::CONFLICT, "Aún está contestando a otra cosa"));
        }
        d.peticiones.push(Pendiente {
            peticion: Peticion {
                id,
                de: de.clone(),
                de_paso,
                archivos: fichas.len(),
                bytes,
                muestra: nombres(fichas)
                    .iter()
                    .take(4)
                    .map(|n| limpio(n, 120))
                    .collect(),
                texto,
            },
            contesta,
        });
    }
    let espera = Espera { yo, id };
    yo.publicar();
    let dicho = tokio::time::timeout(PLAZO_RESPUESTA, respuesta).await;
    drop(espera);
    match dicho {
        Ok(Ok(Contesta::Si | Contesta::Siempre)) => {
            yo.dentro().noes.remove(&huella);
            Ok(())
        }
        Ok(Ok(Contesta::No)) => {
            let mut d = yo.dentro();
            let veces = d.noes.entry(huella).or_insert((0, Instant::now()));
            *veces = (veces.0.saturating_add(1), Instant::now());
            Err(no(StatusCode::FORBIDDEN, "Ha dicho que no"))
        }
        _ => Err(no(StatusCode::FORBIDDEN, "No ha contestado")),
    }
}

/// Prepara el sitio de lo que ya tiene permiso para entrar y le da con qué mandarlo.
pub(crate) fn aceptar(
    yo: &Arc<Yo>,
    fichas: &HashMap<String, Ficha>,
    de: Aparato,
    ip: IpAddr,
) -> Respuesta {
    let bytes = match medir(yo, fichas) {
        Ok(bytes) => bytes,
        Err(r) => return r,
    };
    let Some(previstos) = prever(fichas) else {
        return no(StatusCode::BAD_REQUEST, "Hay un nombre que no se admite");
    };
    let huella = de.huella;
    let archivos = previstos.len();
    let titulo = titulo(&nombres(fichas));
    let lleno = {
        let d = yo.dentro();
        d.sesiones.len() >= A_LA_VEZ || d.sesiones.values().any(|s| s.huella == huella)
    };
    if lleno {
        return no(StatusCode::CONFLICT, "Aún está recibiendo otra cosa");
    }
    let id = yo.numero();
    let cuenta = yo.empezar(Traslado {
        id,
        sentido: Sentido::Entra,
        con: de.clone(),
        titulo,
        archivos,
        hechos: 0,
        bytes: 0,
        total: bytes,
        velocidad: 0,
        marcha: Marcha::EnMarcha,
        ruta: None,
    });
    match Sesion::abrir(yo, id, (huella, ip, de.nombre), previstos, cuenta) {
        Ok((sesion, permisos)) => json(&Acuerdo {
            session_id: sesion.id.clone(),
            files: permisos,
        }),
        Err(motivo) => {
            yo.cambiar(id, |t| t.ficha.marcha = Marcha::Fallo(motivo));
            no(StatusCode::INTERNAL_SERVER_ERROR, "No se pudo guardar")
        }
    }
}

/// Lo que ocupa todo, si puede ser y cabe.
fn medir(yo: &Yo, fichas: &HashMap<String, Ficha>) -> Result<u64, Respuesta> {
    if fichas.is_empty() {
        return Err(no(StatusCode::BAD_REQUEST, "No hay nada que recibir"));
    }
    if fichas.len() > MAX_ARCHIVOS {
        return Err(no(
            StatusCode::PAYLOAD_TOO_LARGE,
            "Son demasiados archivos de una vez: mándalos en un ZIP",
        ));
    }
    let mut suma = fichas.values().map(|f| f.size);
    let Some(bytes) = suma.try_fold(0_u64, u64::checked_add) else {
        return Err(no(StatusCode::BAD_REQUEST, "Ese tamaño no puede ser"));
    };
    if !cabe(&(yo.llegada)(), bytes) {
        return Err(no(
            StatusCode::INSUFFICIENT_STORAGE,
            "No queda sitio para todo",
        ));
    }
    Ok(bytes)
}

fn nombres(fichas: &HashMap<String, Ficha>) -> Vec<&str> {
    let mut nombres: Vec<&str> = fichas.values().map(|f| f.file_name.as_str()).collect();
    nombres.sort_unstable();
    nombres
}

/// Lo que dice, si no son archivos sino un mensaje.
fn mensaje(oferta: &Oferta) -> Option<String> {
    let mut archivos = oferta.files.values();
    let (Some(uno), None) = (archivos.next(), archivos.next()) else {
        return None;
    };
    let texto = uno.preview.as_ref()?;
    // Un archivo de texto también trae un adelanto: el mensaje es el que lo trae entero.
    let entero = uno.file_type.starts_with("text/") && texto.len() as u64 == uno.size;
    (entero && texto.len() <= TOPE_TEXTO).then(|| {
        texto
            .chars()
            // Con las que dan la vuelta a las letras, una dirección se leería como otra.
            .filter(|c| *c == '\n' || !c.is_control() && !fuerza_el_sentido(*c))
            .collect()
    })
}

/// Cómo se llama lo que viene, en pocas palabras.
pub(crate) fn titulo(nombres: &[&str]) -> String {
    let arriba = |n: &str| {
        n.split_once(['/', '\\'])
            .map(|(carpeta, _)| carpeta.to_owned())
    };
    match nombres {
        [] => String::new(),
        [uno] => {
            let suelto = uno.rsplit(['/', '\\']).next().unwrap_or(uno);
            limpio(suelto, 120)
        }
        [primero, resto @ ..] => match arriba(primero) {
            Some(c) if !c.is_empty() && resto.iter().all(|n| arriba(n).as_ref() == Some(&c)) => {
                limpio(&c, 120)
            }
            _ => format!("{} archivos", nombres.len()),
        },
    }
}

pub(crate) async fn subir(
    yo: &Arc<Yo>,
    peticion: Request<Incoming>,
    quien: Quien,
    huella: Huella,
) -> Respuesta {
    let (Some(sesion), Some(archivo), Some(permiso)) = (
        dato(&peticion, "sessionId"),
        dato(&peticion, "fileId"),
        dato(&peticion, "token"),
    ) else {
        return no(StatusCode::BAD_REQUEST, "Faltan datos");
    };
    let sesion = yo.dentro().sesiones.get(&sesion).cloned();
    // El permiso es de quien lo pidió y desde donde lo pidió.
    let Some(sesion) = sesion.filter(|s| s.huella == huella && s.ip == quien.ip) else {
        return no(StatusCode::FORBIDDEN, "Ese permiso no vale");
    };
    let mide = peticion
        .headers()
        .get(CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok()?.parse().ok());
    match sesion
        .recibir(yo, &archivo, &permiso, mide, peticion.into_body())
        .await
    {
        Ok(()) => estado(StatusCode::OK),
        Err(NoEntra::SinPermiso) => no(StatusCode::FORBIDDEN, "Ese permiso no vale"),
        Err(NoEntra::NoMideEso) => no(StatusCode::BAD_REQUEST, "No mide lo que dijiste"),
        Err(NoEntra::OtraHuella) => no(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Ha llegado distinto de como salió",
        ),
        Err(NoEntra::SinSitio) => no(StatusCode::INSUFFICIENT_STORAGE, "No queda sitio"),
        Err(NoEntra::Cortado) => no(StatusCode::BAD_REQUEST, "Se ha cortado a medias"),
        Err(NoEntra::Disco | NoEntra::SinMarca) => {
            no(StatusCode::INTERNAL_SERVER_ERROR, "No se pudo guardar")
        }
    }
}

/// Quien mandaba lo deja, o quien recibía lo que manda este Mac no quiere más. Solo lo suyo.
fn cancelar(yo: &Arc<Yo>, peticion: &Request<Incoming>, huella: Huella) -> Respuesta {
    let cual = dato(peticion, "sessionId");
    let (suyas, cortes) = {
        let mut d = yo.dentro();
        if cual.is_none() {
            // Aún no sabe ni cómo se llama su envío: estaba esperando el sí.
            d.peticiones.retain(|p| p.peticion.de.huella != huella);
        }
        let suyas: Vec<_> = d
            .sesiones
            .values()
            .filter(|s| s.huella == huella && cual.as_ref().is_none_or(|c| *c == s.id))
            .cloned()
            .collect();
        let cortes: Vec<_> = d
            .traslados
            .iter()
            .filter(|t| t.ficha.con.huella == huella && cual.is_some() && t.sesion == cual)
            .map(|t| t.corte.clone())
            .collect();
        (suyas, cortes)
    };
    for sesion in suyas {
        sesion.cerrar(yo, Some(Fallo::Parado));
    }
    cortes
        .iter()
        .for_each(tokio_util::sync::CancellationToken::cancel);
    yo.publicar();
    estado(StatusCode::OK)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_que_viene_se_cuenta_en_pocas_palabras() {
        assert_eq!(titulo(&["una.jpg"]), "una.jpg");
        assert_eq!(titulo(&["Fotos/una.jpg"]), "una.jpg");
        assert_eq!(titulo(&["Fotos/a.jpg", "Fotos/2026/b.jpg"]), "Fotos");
        assert_eq!(titulo(&["Fotos/a.jpg", "b.jpg"]), "2 archivos");
        assert_eq!(titulo(&["a", "b", "c"]), "3 archivos");
    }
}
