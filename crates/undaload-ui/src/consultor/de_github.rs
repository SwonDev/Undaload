//! Las aplicaciones de Android que se publican en GitHub, buscadas sin gastar de más: deja sesenta preguntas por hora a
//! quien no tiene cuenta, y de cada proyecto hay que preguntar su última versión.

use undaload_engines::fallos::Diciendo as _;
use undaload_sources::abierto::{Adjunto, Version};
use undaload_sources::android::github;
use undaload_sources::source::SourceKind;

use super::{
    InfraRed, NO_SE_ENTIENDE, SATURADA, adelantar, ahora, de_hit, espera_pasajera, pedir,
    version_con,
};
use crate::embudo::Lote;
use crate::juegos::sin_cupo;

/// Proyectos de los que se pregunta la última versión en una búsqueda.
const PREGUNTAS: usize = 5;
/// Los que se miran si de los demás ya se sabe.
const CANDIDATOS: usize = 15;

pub(super) async fn de_android(texto: &str, infra: &InfraRed) -> Result<Lote, String> {
    let cliente = infra
        .cliente(SourceKind::GitHub)
        .ok_or(t!("Esta fuente no se puede consultar"))?;
    let ruta = github::ruta(texto);
    let (cuerpo, ya_estan) = tokio::join!(pedir(&cliente, &ruta), infra.ya_en_un_catalogo());
    let hay =
        github::proyectos(&cuerpo.map_err(sin_cupo)?, texto).diciendo("fuentes", NO_SE_ENTIENDE)?;
    let (mut lote, mut fallo, mut adelantado) = (Lote::default(), None, false);
    let nuevos = hay
        .into_iter()
        .filter(|p| github::repositorio_de(&p.web).is_none_or(|suyo| !ya_estan.contains(&suyo)));
    let (mut preguntas, mut agotado) = (0, false);
    for p in nuevos.take(CANDIDATOS) {
        let suya = infra.versiones.de(&p.id, ahora());
        let sabida = suya.as_ref().is_some_and(|s| s.vale);
        if !sabida {
            // Con el cupo gastado, la de estos días se enseña igual.
            if preguntas == PREGUNTAS && !(agotado && suya.is_some()) {
                continue;
            }
            preguntas = PREGUNTAS.min(preguntas + 1);
        }
        let mut version = match version_con(&cliente, &p, infra).await {
            Ok(Some(version)) => version,
            Ok(None) => continue,
            Err(e) => {
                let e = sin_cupo(e);
                // Las demás contestarían lo mismo: solo quedan las que ya se saben.
                if e == SATURADA || espera_pasajera(&e).is_some() {
                    (preguntas, agotado) = (PREGUNTAS, true);
                }
                fallo = Some(e);
                continue;
            }
        };
        if !sabida && con_su_huella(&mut version, &cliente).await {
            infra
                .versiones
                .apuntar(&p.id, Some(version.clone()), ahora());
        }
        let Some(hit) = github::resultado(&p, &version) else {
            continue;
        };
        let mut parte = Lote::default();
        parte.libro.de(SourceKind::GitHub).llegaron = 1;
        parte.resultados.push(de_hit(hit));
        match adelantar(parte) {
            None => adelantado = true,
            Some(suya) => {
                lote.libro.de(SourceKind::GitHub).llegaron += 1;
                lote.resultados.extend(suya.resultados);
            }
        }
    }
    match fallo {
        Some(e) if lote.resultados.is_empty() && !adelantado => Err(e),
        _ => Ok(lote),
    }
}

/// GitHub da la huella de lo que se subió desde mediados de 2025. De lo anterior, la que publique su autor. Dice si la ha
/// encontrado.
async fn con_su_huella(
    version: &mut Version,
    cliente: &undaload_sources::net::SourceClient,
) -> bool {
    let Some(suyo) = github::apk(version).filter(|a| a.sha256.is_none()).cloned() else {
        return false;
    };
    let Some(Adjunto { url, .. }) = github::sumas(version, &suyo).cloned() else {
        return false;
    };
    let Ok(respuesta) = cliente.obtener_publico(&url).await else {
        return false;
    };
    if !respuesta.ok() {
        return false;
    }
    let huella = github::huella_en(&respuesta.body_text(), &suyo.nombre);
    let archivo = version
        .archivos
        .iter_mut()
        .find(|a| a.nombre == suyo.nombre);
    match (archivo, huella) {
        (Some(archivo), Some(huella)) => {
            archivo.sha256 = Some(huella);
            true
        }
        _ => false,
    }
}
