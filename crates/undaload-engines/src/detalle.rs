//! Detalle bajo demanda de una transferencia: archivos, pares, trackers, enlace magnet y ratio.

use std::num::NonZeroU32;
use std::path::PathBuf;
use std::time::SystemTime;

use crate::store::AjustesTorrent;

/// Archivo perteneciente a una transferencia.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Archivo {
    /// Índice del archivo dentro del torrent (coincide con el usado al seleccionar archivos).
    pub indice: usize,
    /// Ruta relativa al directorio raíz del torrent.
    pub ruta: PathBuf,
    /// Tamaño total en bytes.
    pub tamano: u64,
    /// Bytes descargados hasta ahora.
    pub bajado: u64,
    /// Si está marcado para descargarse.
    pub elegido: bool,
    /// Si es el archivo priorizado para bajarse antes que el resto.
    pub prioritario: bool,
    /// Bytes que se recuperan mandándolo a la Papelera; nada si no se puede quitar él solo.
    pub recuperable: Option<u64>,
}

/// Par conectado a una transferencia.
#[derive(Clone, Debug, PartialEq)]
pub struct Par {
    /// Dirección de red del par (`ip:puerto`).
    pub direccion: String,
    /// Nombre del cliente remoto si lo reporta.
    pub cliente: Option<String>,
    /// A cuánto se baja ahora de este par, en bytes por segundo, si se sabe.
    pub bajada: Option<u64>,
    /// A cuánto se le sube ahora, en bytes por segundo, si se sabe.
    pub subida: Option<u64>,
    /// Bytes que ha dado en total, si el motor lo cuenta.
    pub bajado: Option<u64>,
    /// Bytes que se le han dado en total, si el motor lo cuenta.
    pub subido: Option<u64>,
    /// Progreso del par entre 0.0 y 1.0, si el motor lo ofrece.
    pub progreso: Option<f64>,
    /// Ninguno de los dos podía llamar al otro, y los ha presentado un tercero.
    pub presentado: bool,
}

/// Lo que otra persona opina de un archivo de la red eD2k.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opinion {
    /// Nota de 1 (falso o roto) a 5 (excelente).
    pub nota: Option<u8>,
    /// Comentario, vacío si solo puso nota.
    pub texto: String,
}

/// Cómo le va a un rastreador con un torrent. De su dirección solo se guarda el servidor: el resto
/// puede llevar la clave de la persona.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rastreador {
    /// Nombre del servidor.
    pub servidor: String,
    /// Qué ha pasado con él.
    pub estado: EstadoRastreador,
    /// La última vez que se le preguntó.
    pub ultimo_intento: Option<SystemTime>,
}

/// Lo último que se sabe de un rastreador. El orden es el de enseñarlos.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum EstadoRastreador {
    /// Contestó al último aviso.
    Responde,
    /// El último aviso falló.
    Falla(FalloRastreador),
    /// Todavía no ha contestado.
    Esperando,
    /// No se le pregunta porque el torrent está en pausa.
    EnPausa,
    /// Es de un tipo que la app no usa: los `wss://` solo sirven a navegadores.
    NoAdmitido,
}

/// Por qué falló, sin repetir nada de lo que escriba el rastreador.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FalloRastreador {
    /// No contestó a tiempo.
    Tarda,
    /// No se encuentra su dirección.
    NoExiste,
    /// Contestó que no quiere este torrent o a esta persona.
    Rechaza,
    /// Contestó con un error web.
    Http(u16),
    /// Es de I2P, y está apagado.
    SinI2p,
    /// Es de I2P, y aún se está entrando.
    EntrandoEnI2p,
    /// Cualquier otra cosa.
    NoSePuede,
}

/// Reconoce el mensaje de la biblioteca. Lo que no conozca es [`FalloRastreador::NoSePuede`].
fn motivo(error: &str) -> FalloRastreador {
    // En UDP la negativa llega como «remote errored» seguido de lo que escriba el rastreador.
    if error.contains("Failure reason") || error.contains("remote errored") {
        return FalloRastreador::Rechaza;
    }
    if let Some((_, resto)) = error.split_once("responded with HTTP ") {
        let codigo: String = resto.chars().take_while(char::is_ascii_digit).collect();
        if let Ok(codigo) = codigo.parse() {
            return FalloRastreador::Http(codigo);
        }
    }
    if error.contains("I2P is off") {
        return FalloRastreador::SinI2p;
    }
    if error.contains("no I2P session yet") {
        return FalloRastreador::EntrandoEnI2p;
    }
    let error = error.to_ascii_lowercase();
    if error.contains("looking up") || error.contains("failed to lookup") {
        FalloRastreador::NoExiste
    } else if error.contains("timed out") || error.contains("timeout") {
        FalloRastreador::Tarda
    } else {
        FalloRastreador::NoSePuede
    }
}

/// Lo que el motor sabe de un rastreador.
pub(crate) struct Aviso<'a> {
    pub url: &'a str,
    pub error: Option<&'a str>,
    pub contesto: bool,
    pub ultimo_intento: Option<SystemTime>,
}

/// Los rastreadores de un torrent listos para enseñar. `callado` dice por qué no se les pregunta.
pub(crate) fn rastreadores<'a>(
    avisos: impl Iterator<Item = Aviso<'a>>,
    callado: Option<EstadoRastreador>,
) -> Vec<Rastreador> {
    let mut todos: Vec<Rastreador> = avisos
        .filter_map(|aviso| {
            let url = reqwest::Url::parse(aviso.url).ok()?;
            let servidor = url.host_str()?.to_owned();
            let estado = if !["udp", "http", "https"].contains(&url.scheme()) {
                EstadoRastreador::NoAdmitido
            } else {
                callado.unwrap_or(match aviso.error {
                    Some(error) => EstadoRastreador::Falla(motivo(error)),
                    None if aviso.contesto => EstadoRastreador::Responde,
                    None => EstadoRastreador::Esperando,
                })
            };
            Some(Rastreador {
                servidor,
                estado,
                ultimo_intento: aviso.ultimo_intento,
            })
        })
        .collect();
    todos.sort_by(|a, b| {
        (a.estado, &a.servidor, b.ultimo_intento).cmp(&(b.estado, &b.servidor, a.ultimo_intento))
    });
    // El mismo servidor por dos caminos solo sale dos veces si les va distinto.
    todos.dedup_by(|a, b| a.servidor == b.servidor && a.estado == b.estado);
    todos
}

/// Detalle completo de una transferencia para la vista lateral.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Detalle {
    /// Archivos del torrent (sin archivos de relleno/padding).
    pub archivos: Vec<Archivo>,
    /// Los que se dejan para cuando esté lo demás, por su índice.
    pub al_final: Vec<usize>,
    /// Pares conectados actualmente.
    pub pares: Vec<Par>,
    /// Los rastreadores del torrent y cómo le va a cada uno.
    pub rastreadores: Vec<Rastreador>,
    /// Enlace magnet para compartir, sin la clave de nadie. Vacío si es privado: sin su rastreador no sirve.
    pub magnet: String,
    /// Ratio subida/bajada si hay bytes descargados.
    pub ratio: Option<f64>,
    /// Si es un torrent privado, que solo puede usar su propio rastreador (solo torrents propios).
    pub privado: bool,
    /// Porcentaje comprobado mientras se revisan los datos del disco.
    pub comprobando: Option<f64>,
    /// Lo que la persona le ha cambiado (solo torrents del motor propio).
    pub ajustes: Option<AjustesTorrent>,
    /// Carpeta donde están los datos (solo torrents del motor propio).
    pub carpeta: Option<PathBuf>,
    /// Nombres con los que lo comparten y cuántas personas usan cada uno (solo eD2k).
    pub nombres: Vec<(String, u64)>,
    /// Qué opinan quienes lo tienen (solo eD2k).
    pub opiniones: Vec<Opinion>,
    /// Lo que puede bajar como mucho una de una web o un vídeo, en bytes por segundo; dentro, nada si no se le
    /// ha puesto límite.
    pub limite: Option<Option<NonZeroU32>>,
    /// Qué partes han llegado, de la primera a la última. Vacía si el motor no lo dice.
    pub tira: Vec<Tramo>,
    /// A cuáles se da antes la vez (solo eD2k).
    pub prioridad: Option<Prioridad>,
    /// Lo que la persona ha dicho de él: nota de 0, que es ninguna, a 5, y comentario (solo eD2k).
    pub mia: Option<(u8, String)>,
    /// Si se está compartiendo, terminada (solo eD2k).
    pub en_ed2k: Option<EnEd2k>,
}

/// Cómo se comparte ahora una de eD2k terminada.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnEd2k {
    /// Está entre lo que comparte aMule. No quiere decir que otros la encuentren: eso no lo sabe ni él.
    Compartida {
        /// Cuántas veces se la han pedido, desde siempre. No son personas: quien vuelve a la cola cuenta otra vez, y
        /// pedirla no es que le llegara a tocar.
        pedida: u64,
        /// A cuántos se les envía.
        enviando: u32,
        /// Cuántos la han pedido y esperan.
        esperan: u32,
    },
    /// aMule la tiene para compartir, pero está apagado o no ha entrado en la red.
    SinRed,
    /// aMule la ha perdido de vista y se le está volviendo a decir.
    Volviendo,
    /// Se le ha dicho varias veces y no la recoge.
    NoLaRecoge,
    /// Su archivo está en una carpeta que eD2k no comparte.
    Fuera,
}

/// Un trozo de la tira de una descarga.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tramo {
    /// Cuánto ha llegado, de 0 a 1.
    pub hay: f32,
    /// Cuántos de los conectados tienen lo que menos se encuentra de él. De una web no se sabe.
    pub tienen: Option<u32>,
}

/// En cuántos tramos cabe la tira: los que se distinguen en una columna estrecha.
const TRAMOS: usize = 96;

/// Resume en una tira `total` partes. De cada una se dice cuánto ha llegado y cuántos la tienen.
pub(crate) fn resumir(total: usize, parte: impl Fn(usize) -> (f32, Option<u32>)) -> Vec<Tramo> {
    let tramos = total.min(TRAMOS);
    (0..tramos)
        .map(|n| {
            let suyas = n * total / tramos..(n + 1) * total / tramos;
            let cuantas = suyas.len() as f32;
            let mut tramo = Tramo::default();
            for (hay, tienen) in suyas.map(&parte) {
                tramo.hay += hay / cuantas;
                // De lo que ya está aquí da igual cuántos lo tengan.
                if hay < 1.0 {
                    tramo.tienen = tramo.tienen.into_iter().chain(tienen).min();
                }
            }
            tramo
        })
        .collect()
}

/// Cuándo se atiende una de eD2k frente a las demás.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Prioridad {
    Baja,
    Normal,
    Alta,
    /// La decide aMule según la gente que haya.
    #[default]
    Automatica,
}

impl Prioridad {
    /// Todas, en el orden de enseñarlas.
    pub const TODAS: [Self; 4] = [Self::Automatica, Self::Alta, Self::Normal, Self::Baja];

    pub(crate) fn clave(self) -> &'static str {
        match self {
            Self::Baja => "low",
            Self::Normal => "normal",
            Self::Alta => "high",
            Self::Automatica => "auto",
        }
    }

    pub(crate) fn de(clave: &str, automatica: bool) -> Option<Self> {
        if automatica {
            return Some(Self::Automatica);
        }
        Self::TODAS.into_iter().find(|p| p.clave() == clave)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_tira_resume_sin_dejarse_nada_y_dice_lo_que_mas_cuesta_encontrar() {
        assert!(resumir(0, |_| (0.0, None)).is_empty());
        let corta = resumir(3, |i| (if i == 0 { 1.0 } else { 0.0 }, Some(i as u32)));
        let de = |hay, tienen| Tramo { hay, tienen };
        assert_eq!(corta, [de(1.0, None), de(0.0, Some(1)), de(0.0, Some(2))]);
        // Mil partes, la mitad de delante aquí.
        let larga = resumir(1000, |i| (f32::from(u8::from(i < 500)), Some(7)));
        assert_eq!(larga.len(), TRAMOS);
        assert!(larga[0].hay > 0.99 && larga[TRAMOS - 1].hay == 0.0);
        let suma: f32 = larga.iter().map(|t| t.hay).sum();
        assert!((suma / TRAMOS as f32 - 0.5).abs() < 0.01, "{suma}");
    }

    fn aviso<'a>(url: &'a str, error: Option<&'a str>, contesto: bool) -> Aviso<'a> {
        Aviso {
            url,
            error,
            contesto,
            ultimo_intento: None,
        }
    }

    #[test]
    fn de_un_rastreador_solo_salen_el_servidor_y_la_clase_de_fallo() {
        let lista = rastreadores(
            [
                aviso(
                    "https://yo:clave@privado.example/abcdef123456/announce?passkey=secreta",
                    Some("tracker returned failure. Failure reason: user secreta is banned"),
                    false,
                ),
                aviso("udp://abierto.example:1337/announce", None, true),
                aviso(
                    "http://abierto.example/announce",
                    Some("the tracker timed out"),
                    false,
                ),
                aviso("udp://nuevo.example:80", None, false),
                aviso("wss://navegador.example", None, false),
                aviso(
                    "udp://cerrado.example:1",
                    Some("remote errored: connection timed out"),
                    false,
                ),
                aviso(
                    "http://caido.example/announce",
                    Some("tracker responded with HTTP 503 Service Unavailable"),
                    false,
                ),
            ]
            .into_iter(),
            None,
        );
        let dicho = format!("{lista:?}");
        for secreto in ["clave", "secreta", "abcdef123456", "banned"] {
            assert!(!dicho.contains(secreto), "{dicho}");
        }
        let resumen: Vec<(&str, EstadoRastreador)> = lista
            .iter()
            .map(|r| (r.servidor.as_str(), r.estado))
            .collect();
        use EstadoRastreador::{Esperando, Falla, Responde};
        assert_eq!(
            resumen,
            [
                ("abierto.example", Responde),
                ("abierto.example", Falla(FalloRastreador::Tarda)),
                ("cerrado.example", Falla(FalloRastreador::Rechaza)),
                ("privado.example", Falla(FalloRastreador::Rechaza)),
                ("caido.example", Falla(FalloRastreador::Http(503))),
                ("nuevo.example", Esperando),
                ("navegador.example", EstadoRastreador::NoAdmitido),
            ]
        );
    }

    #[test]
    fn en_pausa_no_se_dice_que_se_espera_respuesta() {
        let lista = rastreadores(
            [aviso(
                "udp://uno.example:1",
                Some("the tracker timed out"),
                false,
            )]
            .into_iter(),
            Some(EstadoRastreador::EnPausa),
        );
        assert_eq!(lista[0].estado, EstadoRastreador::EnPausa);
    }
}
