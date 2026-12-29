//! Lo que había en este Mac antes de traer cada copia. Se guarda solo y comprimido, y nunca se borra solo: en Ajustes se
//! ve de cuándo es cada una y lo que ocupa, se puede volver a una y quitar las que la persona elija.

use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::io::{Read, Write as _};
use std::path::{Path, PathBuf};

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use undaload_engines::salud::mover_a_papelera;

use super::{EXTENSION, MAXIMO, es_copia};
use crate::errores::Sujeto;
use crate::runtime::Evento;
use crate::state::{Dialogo, State, Tono};

/// Cómo empieza el nombre de todas: detrás va el segundo en que se hizo.
const NOMBRE: &str = "antes-de-traer-";
/// Con lo que empieza lo comprimido.
const COMPRIMIDA: [u8; 2] = [0x1f, 0x8b];

/// Una de ellas.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeAntes {
    pub ruta: PathBuf,
    /// Segundos Unix.
    pub cuando: i64,
    pub ocupa: u64,
}

/// Dónde se guarda la de ahora. Dos en el mismo segundo no pueden ser la misma.
pub(super) fn sitio(s: &State) -> Option<PathBuf> {
    let mut cuando = crate::consultor::ahora();
    loop {
        let ruta = s.entorno.junto_a_ajustes(&nombre(cuando))?;
        if !ruta.exists() {
            return Some(ruta);
        }
        cuando += 1;
    }
}

pub(super) fn nombre(cuando: i64) -> String {
    format!("{NOMBRE}{cuando}.{EXTENSION}")
}

pub(super) fn comprimir(datos: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut en = GzEncoder::new(Vec::new(), Compression::default());
    en.write_all(datos)?;
    en.finish()
}

/// Lo que lleva dentro, si va comprimida; si no, tal cual. Se para en cuanto pasa de lo que puede medir una copia.
pub(super) fn descomprimir(datos: Vec<u8>) -> std::io::Result<Vec<u8>> {
    if !datos.starts_with(&COMPRIMIDA) {
        return Ok(datos);
    }
    let mut entera = Vec::new();
    GzDecoder::new(datos.as_slice())
        .take(MAXIMO + 1)
        .read_to_end(&mut entera)?;
    Ok(entera)
}

fn cuando(ruta: &Path) -> Option<i64> {
    let tallo = ruta.file_stem()?.to_str()?;
    tallo.strip_prefix(NOMBRE)?.parse().ok()
}

/// ¿Es una de estas?
pub(crate) fn es_de_antes(ruta: &Path) -> bool {
    es_copia(ruta) && cuando(ruta).is_some()
}

/// Las que hay, la última primero.
fn todas(carpeta: &Path) -> Vec<DeAntes> {
    let entradas = std::fs::read_dir(carpeta).into_iter().flatten().flatten();
    let mut hay: Vec<DeAntes> = entradas
        .map(|e| e.path())
        .filter(|ruta| es_copia(ruta))
        .filter_map(|ruta| {
            let datos = ruta.symlink_metadata().ok().filter(|d| d.is_file())?;
            Some(DeAntes {
                cuando: cuando(&ruta)?,
                ocupa: datos.len(),
                ruta,
            })
        })
        .collect();
    hay.sort_by_key(|c| Reverse(c.cuando));
    hay
}

fn carpeta(s: &State) -> Option<PathBuf> {
    // La carpeta en la que están los ajustes.
    Some(s.entorno.junto_a_ajustes(NOMBRE)?.parent()?.to_owned())
}

/// Quita de las que hay lo que escribió la persona con esas palabras en esa conversación. Lo demás se queda igual.
pub(crate) fn olvidar_lo_dicho(s: &State, id: &str, dicho: &str) {
    let (id, dicho) = (id.to_owned(), dicho.to_owned());
    rehacer(s, move |datos| {
        crate::conversaciones::olvidar_en_datos(datos, &id, &dicho)
    });
}

/// Quita de las que hay lo apuntado de ese tema, con lo que dijera entonces.
pub(crate) fn olvidar_apunte(s: &State, tema: &str) {
    fn quitar(datos: &mut serde_json::Value, tema: &str) -> bool {
        use serde_json::Value;
        match datos {
            Value::Array(todos) => {
                let habia = todos.len();
                todos.retain(|v| v["tema"] != tema || !v["dice"].is_string());
                let quitado = todos.len() < habia;
                todos.iter_mut().fold(quitado, |q, v| q | quitar(v, tema))
            }
            Value::Object(campos) => campos.values_mut().fold(false, |q, v| q | quitar(v, tema)),
            _ => false,
        }
    }
    if !tema.is_empty() {
        let tema = tema.to_owned();
        rehacer(s, move |datos| quitar(datos, &tema));
    }
}

/// Cambia lo que haya que cambiar en cada una. `cambio` dice si ha cambiado algo.
fn rehacer(s: &State, cambio: impl Fn(&mut serde_json::Value) -> bool + Send + 'static) {
    let Some(carpeta) = carpeta(s) else { return };
    s.entorno.en_fila(move || rehacer_en(&carpeta, cambio));
}

/// Lo mismo, desde el hilo de las escrituras.
pub(crate) fn rehacer_en(carpeta: &Path, cambio: impl Fn(&mut serde_json::Value) -> bool) {
    for copia in todas(carpeta).into_iter().filter(|c| c.ocupa <= MAXIMO) {
        let datos = std::fs::read(&copia.ruta).and_then(descomprimir);
        let datos = datos
            .ok()
            .and_then(|d| serde_json::from_slice::<serde_json::Value>(&d).ok());
        let Some(mut datos) = datos else { continue };
        if !cambio(&mut datos) {
            continue;
        }
        let hecho = serde_json::to_vec(&datos)
            .map_err(Into::into)
            .and_then(|datos| comprimir(&datos).map_err(Into::into))
            .and_then(|datos| undaload_engines::guardado::guardar(&copia.ruta, &datos));
        if let Err(e) = hecho {
            undaload_sistema::diario::anotar("copia", undaload_engines::fallos::en_frase(e));
        }
    }
}

/// Mira las que hay sin parar la ventana.
pub(crate) fn medir(s: &State) {
    let Some(carpeta) = carpeta(s) else { return };
    let buzon = s.entorno.buzon();
    s.entorno
        .asa()
        .spawn_blocking(move || buzon.enviar(Evento::CopiasDeAntes(todas(&carpeta))));
}

/// Ya se sabe cuáles hay.
pub(crate) fn recibir(s: &mut State, hay: Vec<DeAntes>) {
    if let Some(Dialogo::CopiasDeAntes(elegidas)) = &mut s.dialogo {
        elegidas.retain(|r| hay.iter().any(|x| x.ruta == *r));
        if hay.is_empty() {
            s.dialogo = None;
        }
    }
    s.copias_de_antes = hay;
}

/// Enseña todas.
pub(crate) fn abrir(s: &mut State) {
    if !s.copias_de_antes.is_empty() {
        s.abrir(Dialogo::CopiasDeAntes(BTreeSet::new()));
    }
}

/// Elige una para quitarla, o deja de elegirla.
pub(crate) fn elegir(s: &mut State, ruta: &Path) {
    if let Some(Dialogo::CopiasDeAntes(elegidas)) = &mut s.dialogo
        && !elegidas.remove(ruta)
    {
        elegidas.insert(ruta.to_owned());
    }
}

/// Enseña lo que volvería de una, como cualquier otra copia.
pub(crate) fn volver(s: &mut State, ruta: &Path) {
    s.dialogo = None;
    super::abrir(s, ruta.to_owned());
}

/// Lleva a la Papelera las elegidas.
pub(crate) fn quitar(s: &mut State) {
    let Some(Dialogo::CopiasDeAntes(elegidas)) = &s.dialogo else {
        return;
    };
    // Solo las de la lista: ninguna otra ruta sale de aquí.
    let suyas: Vec<PathBuf> = (s.copias_de_antes.iter())
        .map(|x| &x.ruta)
        .filter(|r| elegidas.contains(*r))
        .cloned()
        .collect();
    let Some(carpeta) = carpeta(s).filter(|_| !suyas.is_empty()) else {
        return;
    };
    s.dialogo = None;
    let (buzon, a_medias) = (s.entorno.buzon(), s.entorno.a_medias());
    s.entorno.asa().spawn_blocking(move || {
        let _a_medias = a_medias;
        let fin = mover_a_papelera(&suyas, &carpeta)
            .map(|movidas| movidas.len())
            .map_err(undaload_engines::fallos::en_frase);
        buzon.enviar(Evento::CopiasDeAntes(todas(&carpeta)));
        buzon.enviar(Evento::CopiasQuitadas(fin));
    });
}

/// Ya están en la Papelera, o no se ha podido.
pub(crate) fn quitadas(s: &mut State, fin: Result<usize, String>) {
    match fin {
        Ok(1) => s.avisar(Tono::Bien, t!("La copia está en la Papelera")),
        Ok(n) => s.avisar(Tono::Bien, tf!("{n} copias están en la Papelera")),
        Err(motivo) => s.avisar_de(
            Tono::Mal(Sujeto::llamado(t!("La copia de seguridad"))),
            t!("No se ha podido llevar a la Papelera"),
            &crate::formato::minuscula(&motivo),
        ),
    }
}

/// Unas cuantas, para las capturas.
pub(crate) fn de_muestra() -> Vec<DeAntes> {
    [
        (1_798_317_660, 14_200_000),
        (1_795_120_200, 11_800_000),
        (1_790_003_400, 640_000),
    ]
    .map(|(cuando, ocupa)| DeAntes {
        ruta: nombre(cuando).into(),
        cuando,
        ocupa,
    })
    .into()
}
