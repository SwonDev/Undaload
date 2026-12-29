//! Si lo que se va a bajar cabe: se dice antes de empezar, con las dos salidas que hay.

use std::collections::HashMap;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

use undaload_engines::manager::TorrentMirado;
use undaload_engines::salud::volumen_ausente;
use undaload_engines::volumenes::es_de_la_red;
use undaload_engines::{EstadoDescarga, Transferencia};
use undaload_sources::SourceKind;

use crate::biblioteca::despejar::Para;
use crate::biblioteca::{self, Sitio};
use crate::enlace::Enlace;
use crate::errores::Sujeto;
use crate::formato;
use crate::lote::Pedida;
use crate::paginas;
use crate::programas::{self, Que};
use crate::reglas::{self, Cosa};
use crate::runtime;
use crate::sistema::Volumen;
use crate::state::Resultado;
use crate::state::{Dialogo, State, Tono};

/// Lo que se deja libre además: un disco lleno del todo estropea más cosas que la descarga.
pub(crate) const MARGEN: u64 = 500_000_000;

/// Lo que espera a que haya sitio u otra carpeta.
#[derive(Clone, Debug)]
pub enum Pendiente {
    Resultado(Box<Resultado>),
    Torrent(Box<runtime::Mirado>),
    /// Algo de un proyecto, y si después se instala.
    Programa(Box<Resultado>, Box<Que>, bool),
    /// El archivo que hay en una dirección.
    Archivo(Box<paginas::Suelto>),
    /// El vídeo de una página.
    Video(Box<paginas::Video>),
    /// Varios enlaces pegados o archivos `.torrent` soltados.
    Enlaces(Vec<Pedida>),
}

/// Lo que se sabe que ocupan unos enlaces antes de añadirlos: los `.torrent` del disco dicen lo que traen, los
/// de eD2k llevan su tamaño y algunos magnets también. De una dirección no se sabe hasta preguntar.
#[must_use]
pub fn ocupan(enlaces: &[Enlace]) -> u64 {
    /// Ninguno de verdad ocupa más.
    const MAXIMO: u64 = 16 << 20;
    let de = |enlace: &Enlace| {
        let Enlace::Archivo(ruta) = enlace else {
            return enlace.tamano();
        };
        let cabe = std::fs::metadata(ruta).ok()?.len() <= MAXIMO;
        let bytes = cabe.then(|| std::fs::read(ruta).ok()).flatten()?;
        Some(TorrentMirado::leer(bytes).ok()?.tamano)
    };
    enlaces.iter().filter_map(de).fold(0, u64::saturating_add)
}

/// El número del disco en el que está una carpeta, exista ya o no; sin ella, el de las descargas.
#[must_use]
pub fn disco_de(s: &State, carpeta: Option<&Path>) -> Option<u64> {
    let general = || s.entorno.carpeta_de_descargas();
    let carpeta = carpeta.map_or_else(general, Path::to_owned);
    // Por uno de la red que no contesta no se espera aquí.
    if es_de_la_red(&carpeta) && volumen_ausente(&carpeta).is_some() {
        return None;
    }
    let hay = carpeta.ancestors().find_map(|r| r.metadata().ok())?;
    Some(hay.dev())
}

impl Pendiente {
    /// Dónde irá: lo elegido o lo que diga una regla. Nada si va donde siempre.
    #[must_use]
    pub fn carpeta(&self, s: &State) -> Option<PathBuf> {
        let regla = |c: &Cosa| runtime::segun_regla(s, c);
        match self {
            Self::Resultado(r) | Self::Programa(r, ..) => regla(&Cosa::de_resultado(r)),
            Self::Torrent(t) => t.carpeta.clone().or_else(|| {
                let (nombre, tamano) = (&t.mirado.nombre, t.mirado.tamano);
                regla(&Cosa::de_nombre(nombre, Some(tamano)))
            }),
            Self::Archivo(a) => a.carpeta.clone().or_else(|| {
                let nombre = a.nombre.as_deref().unwrap_or_default();
                regla(&Cosa::de_nombre(nombre, a.tamano))
            }),
            Self::Video(v) => v.carpeta.clone().or_else(|| regla(&v.cosa())),
            Self::Enlaces(e) => {
                let suya = |p: &Pedida| {
                    p.carpeta
                        .clone()
                        .or_else(|| regla(&Cosa::de_enlace(&p.enlace)))
                };
                e.first().and_then(suya)
            }
        }
    }

    /// ¿Serviría otra carpeta? Lo de eD2k pasa antes por este disco.
    #[must_use]
    pub fn admite_otra(&self) -> bool {
        !matches!(self, Self::Resultado(r) if r.hit.source == SourceKind::Ed2k)
    }
}

/// Bytes que de verdad quedan para algo nuevo en `carpeta` (sin ella, la de descargas): lo libre menos
/// lo que aún tiene que llegar. `None` si no se sabe.
#[must_use]
pub fn libre(s: &State, carpeta: Option<&Path>) -> Option<u64> {
    let bajando = s.transferencias.iter().filter(|t| {
        matches!(
            t.estado,
            EstadoDescarga::Descargando | EstadoDescarga::EnCola
        )
    });
    let (libre, por_llegar): (u64, u64) = match carpeta {
        Some(carpeta) => {
            let aqui = crate::sistema::volumen(carpeta)?;
            let mut vistos = HashMap::new();
            let suyas = bajando.filter(|t| quita_sitio(t, &aqui, &mut vistos));
            (aqui.libre, suyas.filter_map(falta).sum())
        }
        None => (s.disco?.0, bajando.filter_map(falta).sum()),
    };
    Some(libre.saturating_sub(por_llegar).saturating_sub(MARGEN))
}

/// Lo que le queda por llegar a una descarga, si se sabe cuánto ocupa.
fn falta(t: &Transferencia) -> Option<u64> {
    let falta = 1.0 - (t.progreso / 100.0).clamp(0.0, 1.0);
    t.tamano.map(|total| (total as f64 * falta) as u64)
}

/// ¿Se guarda donde le quita sitio a `aqui`? Si no se sabe dónde, se cuenta: no se promete que cabe.
/// `vistos` son los volúmenes ya mirados, por su número.
fn quita_sitio(t: &Transferencia, aqui: &Volumen, vistos: &mut HashMap<u64, bool>) -> bool {
    // Su carpeta puede no existir todavía: vale la que la contiene.
    let sitio = t.ruta.iter().flat_map(|r| r.ancestors());
    let Some((ruta, numero)) = sitio
        .filter_map(|r| Some((r, r.metadata().ok()?.dev())))
        .next()
    else {
        return true;
    };
    *vistos.entry(numero).or_insert_with(|| {
        crate::sistema::volumen(ruta).is_none_or(|suyo| suyo.comparte_sitio(aqui))
    })
}

/// Lo que queda, si no llega para `tamano`. Sin saber el tamaño o el sitio, se deja empezar.
#[must_use]
pub fn no_cabe(s: &State, tamano: Option<u64>, carpeta: Option<&Path>) -> Option<u64> {
    let libre = libre(s, carpeta)?;
    tamano.filter(|t| *t > libre).map(|_| libre)
}

/// Lo que queda, si un resultado no cabe en este disco. De lo que una regla lleva a otro se dice al
/// pedirlo: aquí se pregunta en cada pintado, y mirar un disco puede tardar.
#[must_use]
pub fn no_cabe_aqui(s: &State, r: &Resultado) -> Option<u64> {
    let libre = no_cabe(s, r.hit.size, None)?;
    let suya = reglas::cual(&s.preferencias.reglas.todas, &Cosa::de_resultado(r));
    let fuera = suya.is_some_and(|regla| regla.carpeta.starts_with("/Volumes"));
    (!fuera).then_some(libre)
}

/// Lo que queda en `nueva` si no llega para llevar allí los `ocupan` de `vieja`. Dentro del mismo disco mover no
/// ocupa más.
#[must_use]
pub fn no_cabe_lo_de(s: &State, vieja: &Path, nueva: &Path, ocupan: u64) -> Option<u64> {
    let (de, a) = (
        crate::sistema::volumen(vieja),
        crate::sistema::volumen(nueva)?,
    );
    if de.is_some_and(|de| de.comparte_sitio(&a)) {
        return None;
    }
    no_cabe(s, Some(ocupan), Some(nueva))
}

/// Lo mismo para un enlace de eD2k, con lo que ocupa. aMule la baja a este disco y la lleva a `carpeta` al
/// acabar: tiene que caber en los dos.
#[must_use]
pub fn no_cabe_en_ed2k(s: &State, enlace: &str, carpeta: Option<&Path>) -> Option<(u64, u64)> {
    let tamano = undaload_engines::amule::Ed2kLink::parse(enlace)
        .ok()?
        .tamano;
    let aqui = no_cabe(s, Some(tamano), None);
    let libre = aqui.or_else(|| no_cabe(s, Some(tamano), Some(carpeta?)))?;
    Some((tamano, libre))
}

/// Cuánto ocupa y cuánto queda.
#[must_use]
pub fn medidas(tamano: u64, libre: u64) -> String {
    tf!(
        "Ocupa {} y quedan {} para algo nuevo, contando lo que ya se está descargando y dejando {} libres.",
        formato::tamano(tamano),
        formato::tamano(libre),
        formato::tamano(MARGEN)
    )
}

/// La frase para cuando no cabe, fuera de un cuadro que ya lo diga en su título.
#[must_use]
pub fn frase(tamano: u64, libre: u64) -> String {
    tf!("No cabe. {}", medidas(tamano, libre))
}

/// Pregunta qué hacer con lo que no cabe.
pub fn preguntar(s: &mut State, titulo: String, tamano: u64, libre: u64, pendiente: Pendiente) {
    s.abrir(Dialogo::NoCabe {
        titulo,
        tamano,
        libre,
        pendiente,
    });
}

/// Lleva a donde se ve qué ocupa más, para quitar lo que se quiera. Si algo no cabía, espera allí: al haber sitio
/// se sigue con ello sin volver a pedirlo.
pub fn hacer(s: &mut State) {
    let para = match s.dialogo.take() {
        Some(Dialogo::NoCabe {
            titulo,
            tamano,
            pendiente,
            ..
        }) => Some(Para {
            titulo,
            tamano,
            pendiente,
        }),
        _ => None,
    };
    biblioteca::ir(s, Sitio::Espacio);
    s.biblioteca.despejar.para = para;
}

/// Va a hacer sitio para un resultado, que se queda esperando a que lo haya.
pub fn hacer_para(s: &mut State, r: &Resultado) {
    runtime::descargar(s, r);
    // Si mientras tanto se ha liberado, ya está pedido.
    if matches!(s.dialogo, Some(Dialogo::NoCabe { .. })) {
        hacer(s);
    }
}

/// Lo pide en otra carpeta. Si no se elige ninguna, se queda la pregunta.
pub fn en_otra_para(s: &mut State, r: &Resultado, tx: &mut rune::Tx) {
    runtime::descargar(s, r);
    if matches!(s.dialogo, Some(Dialogo::NoCabe { .. })) {
        otra_carpeta(tx);
    }
}

/// Pide otra carpeta para lo que no cabía.
pub fn otra_carpeta(tx: &mut rune::Tx) {
    runtime::elegir_carpeta(tx, en_carpeta);
}

/// Sigue con lo pendiente en la carpeta elegida, si allí cabe.
fn en_carpeta(s: &mut State, carpeta: PathBuf) {
    let Some(Dialogo::NoCabe {
        titulo,
        tamano,
        pendiente,
        ..
    }) = s.dialogo.take()
    else {
        return;
    };
    if let Some(libre) = no_cabe(s, Some(tamano), Some(&carpeta)) {
        s.avisar(Tono::Mal(Sujeto::archivo(&carpeta)), t!("Ahí tampoco cabe"));
        preguntar(s, titulo, tamano, libre, pendiente);
        return;
    }
    runtime::recordar_destino(s, &carpeta);
    seguir_con(s, pendiente, Some(carpeta));
}

/// Pide lo que esperaba a que hubiera sitio, en `carpeta` si se ha elegido otra.
pub(crate) fn seguir_con(s: &mut State, pendiente: Pendiente, carpeta: Option<PathBuf>) {
    match pendiente {
        Pendiente::Resultado(resultado) => runtime::descargar_en(s, &resultado, carpeta),
        Pendiente::Torrent(mut mirado) => {
            mirado.carpeta = carpeta.or(mirado.carpeta);
            runtime::alta_mirado(s, *mirado);
        }
        Pendiente::Programa(r, que, instalar) => {
            programas::bajar_en(s, &r, *que, instalar, carpeta);
        }
        Pendiente::Archivo(mut suelto) => {
            suelto.carpeta = carpeta.or(suelto.carpeta);
            paginas::bajar_suelto(s, *suelto);
        }
        Pendiente::Video(mut video) => {
            video.carpeta = carpeta.or(video.carpeta);
            paginas::bajar_video(s, *video);
        }
        Pendiente::Enlaces(enlaces) => {
            let enlaces = enlaces.into_iter().map(|p| Pedida {
                carpeta: carpeta.clone().or(p.carpeta),
                ..p
            });
            crate::lote::pedir(s, enlaces.collect());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use undaload_engines::EngineKind;

    const GB: u64 = 1_000_000_000;

    #[test]
    fn lo_que_falta_por_llegar_no_cuenta_como_libre() {
        let mut s = State {
            disco: Some((10 * GB, 100 * GB)),
            ..State::default()
        };
        s.transferencias = vec![Transferencia {
            infohash: "a".into(),
            nombre: "a".into(),
            progreso: 25.0,
            estado: EstadoDescarga::Descargando,
            tamano: Some(8 * GB),
            motor: EngineKind::Rqbit,
            velocidad: None,
            restante: None,
            ruta: None,
            subida: None,
            subido: None,
            pares: None,
            comprobando: false,
        }];
        assert_eq!(libre(&s, None), Some(4 * GB - MARGEN));
        assert_eq!(no_cabe(&s, Some(3 * GB), None), None);
        assert_eq!(no_cabe(&s, Some(5 * GB), None), Some(4 * GB - MARGEN));
        assert_eq!(no_cabe(&s, None, None), None, "sin tamaño se deja empezar");
    }

    #[test]
    fn otra_carpeta_del_mismo_disco_tambien_descuenta_lo_que_falta() {
        let aqui = std::env::temp_dir();
        let mut s = State::default();
        let baja = |ruta: Option<&Path>| Transferencia {
            infohash: "a".into(),
            nombre: "a".into(),
            progreso: 0.0,
            estado: EstadoDescarga::EnCola,
            tamano: Some(5 * GB),
            motor: EngineKind::Rqbit,
            velocidad: None,
            restante: None,
            ruta: ruta.map(Path::to_path_buf),
            subida: None,
            subido: None,
            pares: None,
            comprobando: false,
        };
        let sin_nada = libre(&s, Some(&aqui)).expect("disco");
        // Otros programas escriben mientras tanto: se admite medio giga de diferencia.
        let descuenta = |s: &State, cuanto: u64| {
            let ahora = libre(s, Some(&aqui)).expect("disco");
            sin_nada.saturating_sub(cuanto).abs_diff(ahora) < GB / 2
        };
        // En una carpeta suya que aún no existe.
        s.transferencias = vec![baja(Some(&aqui.join("undaload-no-existe/obra")))];
        assert!(descuenta(&s, 5 * GB), "mismo disco");
        s.transferencias = vec![baja(None)];
        assert!(descuenta(&s, 5 * GB), "sin saber dónde, se cuenta");
        s.transferencias = vec![baja(Some(Path::new("/dev/no-existe/obra")))];
        assert!(descuenta(&s, 0), "en otro disco no quita sitio");
    }
}
