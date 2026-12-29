//! La mejor copia de un episodio: idioma, lo que aprovecha la pantalla, que quepa, que la compartan y
//! que no parezca falsa. Sin perfiles que configurar: solo cuenta el idioma, si la persona lo dijo.

use std::cmp::Reverse;

use serde::{Deserialize, Serialize};
use undaload_sources::idioma::Idioma;
use undaload_sources::publicacion::{Codec, Edicion, Hdr, Origen, Publicacion, Subtitulos};
use undaload_sources::rank;

use crate::consultor;
use crate::state::Resultado;

/// Lo que se espera a que salga algo mejor de un episodio recién publicado.
pub const ESPERA: i64 = 3 * 60 * 60;

/// Lo que pide la persona y da su equipo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Criterio {
    /// Idioma que dijo querer, por su código. Sin él se prefiere el español y vale cualquiera.
    pub idioma: Option<String>,
    /// Líneas que aprovecha la pantalla.
    pub pantalla: u32,
    /// Bytes libres para algo nuevo, si se sabe.
    pub libre: Option<u64>,
    /// Lo más que se quiere de cada episodio.
    pub limite: crate::reglas::Limite,
}

impl Default for Criterio {
    fn default() -> Self {
        Self {
            idioma: None,
            pantalla: 1080,
            libre: None,
            limite: crate::reglas::Limite::default(),
        }
    }
}

/// Cuánto se entiende una copia en el idioma querido.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lengua {
    /// Ni lo dice ni se sabe.
    #[default]
    Otra,
    /// Con subtítulos, o con varios idiomas entre los que puede estar.
    Ayudada,
    /// Hablada en él.
    Hablada,
}

/// Lo que se apunta de una copia para saber si otra es mejor.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Version {
    /// Líneas que anuncia; 0 si no lo dice.
    pub lineas: u32,
    /// Cuánto se entiende.
    pub lengua: Lengua,
    /// Grabada en la sala.
    pub de_sala: bool,
    /// Corregida: PROPER, REPACK.
    pub revision: u8,
    /// Montajes que anuncia.
    pub ediciones: Vec<String>,
}

impl Version {
    /// Lo que anuncia `publicacion` para quien pide `idioma`.
    pub fn de(publicacion: &Publicacion, idioma: Option<&str>) -> Self {
        Self {
            lineas: publicacion.lineas.unwrap_or(0),
            lengua: lengua(publicacion, idioma),
            de_sala: publicacion.origen.is_some_and(Origen::de_sala),
            revision: publicacion.revision,
            ediciones: publicacion
                .ediciones
                .iter()
                .map(|e: &Edicion| e.palabras().to_owned())
                .collect(),
        }
    }

    /// ¿Merece esta sustituir a `vieja`? Solo si gana algo que se nota y no pierde nada.
    pub fn mejora_a(&self, vieja: &Self, pantalla: u32) -> bool {
        // Otro montaje no es una copia mejor: es otra cosa.
        if self.ediciones != vieja.ediciones || self.lengua < vieja.lengua {
            return false;
        }
        if self.de_sala != vieja.de_sala {
            return vieja.de_sala;
        }
        let (nueva, antes) = (
            aprovechado(self.lineas, pantalla),
            aprovechado(vieja.lineas, pantalla),
        );
        if self.lengua > vieja.lengua {
            // Ganar el idioma compensa bajar un escalón, no quedarse en calidad de DVD.
            return nueva >= antes.min(3);
        }
        // Sin saber lo que era, no se puede asegurar que la nueva se vea mejor.
        let mas_nitida = vieja.lineas > 0 && nueva > antes;
        mas_nitida || nueva >= antes && self.revision > vieja.revision
    }

    /// ¿Ya es de las buenas y no hace falta esperar a otra?
    pub fn basta(&self, criterio: &Criterio) -> bool {
        // Con un máximo dicho, llegar a él ya es lo bueno.
        let tope = criterio.limite.lineas.unwrap_or(1080);
        let pedida = aprovechado(1080.min(criterio.pantalla).min(tope), criterio.pantalla);
        !self.de_sala
            && self.lengua == Lengua::Hablada
            && aprovechado(self.lineas, criterio.pantalla) >= pedida
    }
}

/// El escalón de calidad que de verdad se ve en esa pantalla. Sin decirlo vale como el más bajo.
fn aprovechado(lineas: u32, pantalla: u32) -> u8 {
    let escalon = |l: u32| match l {
        0 => 1,
        1..=576 => 2,
        577..=720 => 3,
        721..=1440 => 4,
        _ => 5,
    };
    // Una pantalla de 900 o 1000 líneas aprovecha un 1080.
    escalon(lineas).min(escalon(pantalla.max(1080)))
}

fn lengua(publicacion: &Publicacion, idioma: Option<&str>) -> Lengua {
    let pedido = idioma.unwrap_or("es");
    let hablada = match pedido {
        "es" => matches!(publicacion.idioma, Idioma::Castellano | Idioma::Latino),
        // Lo que no lo dice suele venir en inglés.
        "en" => matches!(publicacion.idioma, Idioma::Ingles | Idioma::NoDice),
        otro => publicacion.marcas.iter().any(|m| m == otro),
    };
    if hablada {
        return Lengua::Hablada;
    }
    let español = matches!(
        publicacion.subtitulos,
        Some(Subtitulos::Español | Subtitulos::Latino)
    );
    if publicacion.idioma == Idioma::Multi || pedido == "es" && español {
        Lengua::Ayudada
    } else {
        Lengua::Otra
    }
}

/// Los idiomas, además del español y el inglés, que se reconocen por las marcas del título.
const IDIOMAS: [&str; 8] = ["fr", "it", "de", "pt", "ja", "ru", "zh", "ar"];

/// Lo leído del título de un resultado.
pub fn leida(r: &Resultado) -> Publicacion {
    completar(r, crate::entera::leido(r).publicacion.clone())
}

/// Lo que el título no dice y la fuente sí, y los demás idiomas que anuncia.
fn completar(r: &Resultado, mut p: Publicacion) -> Publicacion {
    let titulo = r.hit.title.to_lowercase();
    p.marcas = IDIOMAS
        .iter()
        .filter(|i| consultor::en_idioma(&titulo, i))
        .map(|i| (*i).to_owned())
        .collect();
    // Lo que declara la fuente vale cuando el título no lo dice.
    if p.idioma == Idioma::NoDice {
        p.idioma = r.hit.idioma;
    }
    p
}

/// Cuánto suele ocupar un episodio con esas líneas; más del triple no es razonable.
fn habitual(lineas: u32) -> u64 {
    match lineas {
        2160.. => 6_000_000_000,
        1080.. => 2_200_000_000,
        720.. => 1_100_000_000,
        _ => 500_000_000,
    }
}

/// ¿Tiene pinta de no ser lo que dice?
fn sospechosa(r: &Resultado, p: &Publicacion, episodios: u64) -> bool {
    let enana = r.hit.size.is_some_and(|t| {
        // Ni el códec más apretado mete un episodio de tantas líneas en tan poco.
        t / episodios
            < match p.lineas {
                Some(2160..) => 700_000_000,
                Some(1080..) => 250_000_000,
                _ => 40_000_000,
            }
    });
    enana || rank::fake_penalties(&r.hit).0 > 0.3
}

/// Para ordenar: lo de más a la izquierda pesa más.
pub(crate) type Nota = (bool, bool, Lengua, u8, bool, u8, u8, Reverse<u64>, u32, u64);

/// Cuánto conviene una copia que trae tantos episodios. `leida` es lo que dice su título.
pub(crate) fn nota(
    r: &Resultado,
    leida: &Publicacion,
    episodios: u64,
    criterio: &Criterio,
) -> Nota {
    let p = &completar(r, leida.clone());
    let episodios = episodios.max(1);
    let lengua = lengua(p, criterio.idioma.as_deref());
    let de_sala = p.origen.is_some_and(Origen::de_sala) || p.origen == Some(Origen::Screener);
    // Sin pantalla compatible, el Dolby Vision solo se ve con los colores cambiados.
    let se_ve_bien = p.hdr != Some(Hdr::DolbyVision);
    // Xvid, con el mismo tamaño, se ve peor que cualquier códec de ahora.
    let origen = match p.origen {
        _ if p.codec == Some(Codec::Xvid) => 0,
        Some(Origen::Bluray | Origen::WebDl | Origen::Remux) => 3,
        Some(Origen::WebRip) | None => 2,
        _ => 1,
    };
    let lineas = p.lineas.unwrap_or(0);
    let exceso = r
        .hit
        .size
        .map_or(0, |t| t.saturating_sub(3 * episodios * habitual(lineas)));
    let quienes = r.hit.seeders.unwrap_or(0);
    (
        !sospechosa(r, p, episodios),
        !de_sala,
        lengua,
        aprovechado(lineas, criterio.pantalla),
        se_ve_bien,
        origen,
        p.revision,
        Reverse(exceso),
        // Por duplicaciones: entre 40 y 45 personas compartiéndola no hay diferencia.
        u64::BITS - quienes.leading_zeros(),
        u64::MAX - r.hit.size.unwrap_or(u64::MAX / 2),
    )
}

/// ¿Se puede bajar y cabe?
pub fn sirve(r: &Resultado, criterio: &Criterio) -> bool {
    r.descargable()
        && r.hit.seeders != Some(0)
        && !matches!((r.hit.size, criterio.libre), (Some(t), Some(libre)) if t > libre)
        && no_se_pasa(r, criterio)
}

/// ¿Respeta lo más que se quiere de un episodio? Si no se sabe cuánto ocupa, con un tamaño dicho no vale: puede ser
/// cualquier cosa.
fn no_se_pasa(r: &Resultado, criterio: &Criterio) -> bool {
    let limite = criterio.limite;
    let p = &crate::entera::leido(r).publicacion;
    limite
        .bytes
        .is_none_or(|tope| r.hit.size.is_some_and(|t| t <= tope))
        && limite
            .lineas
            .is_none_or(|tope| p.lineas.is_none_or(|l| l <= tope))
}

/// La mejor de `candidatas` para esa persona y ese equipo.
pub fn elegir<'a>(candidatas: &'a [Resultado], criterio: &Criterio) -> Option<&'a Resultado> {
    candidatas
        .iter()
        .filter(|r| sirve(r, criterio))
        .max_by_key(|r| nota(r, &crate::entera::leido(r).publicacion, 1, criterio))
}

/// Por qué no se eligió una copia. Sale de lo mismo que decide [`elegir`], y en el mismo orden: no puede decir otra cosa.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Porque {
    SinEnlace,
    SinNadie,
    NoCabe,
    /// Pasa de la calidad o del tamaño que se dijo.
    SePasa,
    /// No dice cuánto ocupa, y hay un máximo dicho.
    SinTamano,
    Sospechosa,
    DeSala,
    OtroIdioma,
    SoloSubtitulos,
    /// Se ve peor: las líneas que anuncia, si las dice.
    MenosNitida(u32),
    DolbyVision,
    PeorOrigen,
    SinCorregir,
    OcupaDeMas,
    MenosGente,
    OcupaMas,
    /// Tan buena como la elegida.
    Igual,
}

impl Porque {
    /// Lo que se enseña a su lado.
    pub fn frase(&self) -> String {
        match self {
            Self::SinEnlace => t!("No hay de dónde descargarla").to_owned(),
            Self::SinNadie => t!("Ahora no la comparte nadie").to_owned(),
            Self::NoCabe => t!("No cabía en el disco").to_owned(),
            Self::SePasa => t!("Pasa del máximo que pusiste").to_owned(),
            Self::SinTamano => t!("No dice cuánto ocupa").to_owned(),
            Self::Sospechosa => t!("Por lo que ocupa, no parece lo que dice").to_owned(),
            Self::DeSala => t!("Está grabada en el cine").to_owned(),
            Self::OtroIdioma => t!("No está en tu idioma").to_owned(),
            Self::SoloSubtitulos => {
                t!("En tu idioma solo trae subtítulos, o varios sin decir cuáles").to_owned()
            }
            Self::MenosNitida(0) => t!("No dice con qué calidad se ve").to_owned(),
            Self::MenosNitida(l) => tf!("Se ve peor: {l}p"),
            Self::DolbyVision => {
                t!("Es Dolby Vision, y aquí saldría con los colores cambiados").to_owned()
            }
            Self::PeorOrigen => t!("Sale de una emisión, o está muy comprimida").to_owned(),
            Self::SinCorregir => t!("La elegida está corregida").to_owned(),
            Self::OcupaDeMas => t!("Ocupa mucho más de lo normal").to_owned(),
            Self::MenosGente => t!("La comparte menos gente").to_owned(),
            Self::OcupaMas => t!("Ocupa más y no se ve mejor").to_owned(),
            Self::Igual => t!("Igual de buena que la elegida").to_owned(),
        }
    }
}

/// Por qué no es esta: porque no sirve o, si sirve, en qué la gana `elegida`.
pub fn por_que_no(r: &Resultado, elegida: Option<&Resultado>, criterio: &Criterio) -> Porque {
    if !r.descargable() {
        return Porque::SinEnlace;
    }
    if r.hit.seeders == Some(0) {
        return Porque::SinNadie;
    }
    if !sirve(r, criterio) {
        return if no_se_pasa(r, criterio) {
            Porque::NoCabe
        } else if criterio.limite.bytes.is_some() && r.hit.size.is_none() {
            Porque::SinTamano
        } else {
            Porque::SePasa
        };
    }
    let suya = nota(r, &crate::entera::leido(r).publicacion, 1, criterio);
    let (limpia, sin_sala, lengua, nitida, se_ve, origen, revision, exceso, gente, tamano) = suya;
    if !limpia {
        return Porque::Sospechosa;
    }
    if !sin_sala {
        return Porque::DeSala;
    }
    let Some(e) = elegida else {
        // Sin ninguna elegida, lo que queda es el idioma pedido.
        return match lengua {
            Lengua::Otra => Porque::OtroIdioma,
            _ => Porque::Igual,
        };
    };
    let mejor = nota(e, &crate::entera::leido(e).publicacion, 1, criterio);
    if lengua < mejor.2 {
        return if lengua == Lengua::Otra {
            Porque::OtroIdioma
        } else {
            Porque::SoloSubtitulos
        };
    }
    if nitida < mejor.3 {
        return Porque::MenosNitida(leida(r).lineas.unwrap_or(0));
    }
    let resto = [
        (!se_ve && mejor.4, Porque::DolbyVision),
        (origen < mejor.5, Porque::PeorOrigen),
        (revision < mejor.6, Porque::SinCorregir),
        (exceso < mejor.7, Porque::OcupaDeMas),
        (gente < mejor.8, Porque::MenosGente),
        (tamano < mejor.9, Porque::OcupaMas),
    ];
    let primero = resto.into_iter().find(|(pierde, _)| *pierde);
    primero.map_or(Porque::Igual, |(_, porque)| porque)
}

#[cfg(test)]
mod tests {
    use super::*;
    use undaload_sources::{Category, SourceKind, publicacion};

    fn copia(titulo: &str, gb: f64, semillas: u64) -> Resultado {
        let mut r = crate::escenas::resultado(
            titulo,
            SourceKind::DE_MUESTRA_CON_SERIES,
            Category::Tv,
            1,
            semillas,
        );
        r.hit.size = Some((gb * 1e9) as u64);
        r
    }

    fn elegida(lista: &[Resultado], criterio: &Criterio) -> String {
        elegir(lista, criterio).map_or_else(String::new, |r| r.hit.title.clone())
    }

    #[test]
    fn primero_el_idioma_luego_la_pantalla_y_al_final_quien_la_comparte() {
        let lista = [
            copia("Silo S03E04 2160p WEB-DL", 6.0, 900),
            copia("Silo S03E04 1080p WEB-DL Castellano", 2.2, 40),
            copia("Silo S03E04 720p HDTV Castellano", 1.0, 500),
        ];
        let c = Criterio::default();
        assert_eq!(elegida(&lista, &c), "Silo S03E04 1080p WEB-DL Castellano");
        // En inglés, y en una pantalla que no pasa de 1080, el 4K no aporta y gana lo más ligero.
        let en = Criterio {
            idioma: Some("en".to_owned()),
            ..c.clone()
        };
        let dos = [
            copia("Silo S03E04 2160p WEB-DL", 6.0, 40),
            copia("Silo S03E04 1080p WEB-DL", 2.2, 40),
        ];
        assert_eq!(elegida(&dos, &en), "Silo S03E04 1080p WEB-DL");
        let grande = Criterio {
            pantalla: 2160,
            ..en
        };
        assert_eq!(elegida(&dos, &grande), "Silo S03E04 2160p WEB-DL");
    }

    #[test]
    fn lo_falso_lo_de_sala_y_lo_que_no_cabe_quedan_detras() {
        let lista = [
            copia("Silo S03E04 1080p WEB Castellano", 0.02, 9000),
            copia("Silo S03E04 1080p HDCAM Castellano", 2.0, 900),
            copia("Silo S03E04 720p WEB", 1.0, 30),
        ];
        assert_eq!(
            elegida(&lista, &Criterio::default()),
            "Silo S03E04 720p WEB"
        );
        let sin_sitio = Criterio {
            libre: Some(100_000_000),
            ..Criterio::default()
        };
        assert_eq!(elegida(&lista[1..], &sin_sitio), "");
        // Sin nadie que la comparta no se puede bajar.
        assert_eq!(
            elegida(&[copia("Silo S03E04 1080p", 2.0, 0)], &Criterio::default()),
            ""
        );
    }

    /// Cada una dice en qué pierde, y ninguna se contradice con la que se elige.
    #[test]
    fn el_porque_sale_de_lo_mismo_que_elige() {
        let mut lista = vec![
            copia("Silo S03E04 1080p WEB-DL Castellano", 2.2, 40),
            copia("Silo S03E04 2160p WEB-DL", 6.0, 900),
            copia("Silo S03E04 720p WEB-DL Castellano", 1.0, 500),
            copia("Silo S03E04 1080p HDCAM Castellano", 2.0, 900),
            copia("Silo S03E04 1080p WEB Castellano", 0.02, 9000),
            copia("Silo S03E04 1080p HDTV Castellano", 2.0, 40),
            copia("Silo S03E04 1080p WEB-DL Castellano x264", 2.2, 2),
            copia("Silo S03E04 1080p WEB-DL Castellano x265", 2.2, 0),
            copia("Silo S03E04 1080p BluRay Castellano", 3.0, 40),
        ];
        let c = Criterio {
            libre: Some(5_000_000_000),
            ..Criterio::default()
        };
        let mejor = elegir(&lista, &c).expect("hay una").clone();
        assert_eq!(mejor.hit.title, lista[0].hit.title);
        let porque: Vec<Porque> = lista[1..]
            .iter()
            .map(|r| por_que_no(r, Some(&mejor), &c))
            .collect();
        assert_eq!(
            porque,
            [
                Porque::NoCabe,
                Porque::MenosNitida(720),
                Porque::DeSala,
                Porque::Sospechosa,
                Porque::PeorOrigen,
                Porque::MenosGente,
                Porque::SinNadie,
                Porque::OcupaMas,
            ]
        );
        // Con sitio de sobra, el 4K pierde por el idioma. Con un máximo, por él.
        let ancho = Criterio::default();
        assert_eq!(
            por_que_no(&lista[1], Some(&mejor), &ancho),
            Porque::OtroIdioma
        );
        assert_eq!(por_que_no(&lista[1], None, &ancho), Porque::OtroIdioma);
        let corto = Criterio {
            limite: crate::reglas::Limite {
                bytes: Some(2_500_000_000),
                ..Default::default()
            },
            ..Criterio::default()
        };
        assert_eq!(por_que_no(&lista[8], Some(&mejor), &corto), Porque::SePasa);
        lista[8].hit.size = None;
        assert_eq!(
            por_que_no(&lista[8], Some(&mejor), &corto),
            Porque::SinTamano
        );
    }

    fn version(titulo: &str) -> Version {
        Version::de(&publicacion::leer(titulo, false), None)
    }

    #[test]
    fn solo_es_mejor_lo_que_gana_algo_sin_perder_nada() {
        let base = version("Silo S03E04 720p WEB");
        for mejor in [
            "Silo S03E04 1080p WEB",
            "Silo S03E04 720p WEB Castellano",
            "Silo S03E04 PROPER 720p WEB",
        ] {
            assert!(version(mejor).mejora_a(&base, 1080), "{mejor}");
        }
        for no in [
            "Silo S03E04 720p HDTV",
            "Silo S03E04 480p WEB Castellano",
            "Silo S03E04 1080p HDCAM",
            "Silo S03E04 Extended 1080p WEB",
        ] {
            assert!(!version(no).mejora_a(&base, 1080), "{no}");
        }
        // Sin pantalla para él, el 4K no mejora un 1080.
        let full = version("Silo S03E04 1080p WEB");
        assert!(!version("Silo S03E04 2160p WEB").mejora_a(&full, 1080));
        assert!(version("Silo S03E04 2160p WEB").mejora_a(&full, 2160));
        // De lo que no decía su calidad no se puede saber si la otra es mejor.
        assert!(!full.mejora_a(&version("Silo S03E04"), 1080));
        assert!(version("Silo S03E04 1080p WEB").mejora_a(&version("Silo S03E04 TS"), 1080));
    }

    #[test]
    fn se_espera_si_no_es_de_las_buenas() {
        let c = Criterio::default();
        assert!(version("Silo S03E04 1080p Castellano").basta(&c));
        assert!(!version("Silo S03E04 1080p").basta(&c));
        assert!(!version("Silo S03E04 720p Castellano").basta(&c));
    }
}
