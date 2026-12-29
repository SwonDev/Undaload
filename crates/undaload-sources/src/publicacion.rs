//! Lo que anuncia el título de una publicación: qué parte de una serie es y cómo viene (edición,
//! origen, imagen, sonido, idioma). Todo sale de lo que dice el título, así que nada de esto sirve
//! para esconder un resultado: solo para ordenar copias y para no confundir un episodio con otro.
//!
//! Las etiquetas se buscan a partir de donde acaba el nombre (el año, la numeración o la primera
//! marca técnica): antes de ahí, «Dual», «IMAX» o «Proper» son palabras del título.

use crate::category::Category;
use crate::idioma::{self, Idioma};
use crate::numerada;

/// Qué parte de una serie es.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Numero {
    /// Uno o varios episodios seguidos de una temporada.
    Episodios {
        /// Temporada.
        temporada: u32,
        /// Primer episodio.
        desde: u32,
        /// Último; igual que el primero si es uno solo.
        hasta: u32,
    },
    /// Temporadas enteras.
    Temporadas {
        /// Primera.
        primera: u32,
        /// Última; igual que la primera si es una sola.
        ultima: u32,
    },
    /// Programas diarios, por su fecha de emisión.
    Fecha {
        /// Año.
        año: u16,
        /// Mes, de 1 a 12.
        mes: u8,
        /// Día, de 1 a 31.
        dia: u8,
    },
    /// Numeración corrida, como en el anime.
    Absoluto {
        /// Primer episodio.
        desde: u32,
        /// Último.
        hasta: u32,
    },
}

impl Numero {
    /// Clave estable dentro de su serie: «s02e05», «s01e01-e03», «t02», «2026-03-14», «#29».
    #[must_use]
    pub fn clave(self) -> String {
        match self {
            Self::Episodios {
                temporada,
                desde,
                hasta,
            } if desde == hasta => format!("s{temporada:02}e{desde:02}"),
            Self::Episodios {
                temporada,
                desde,
                hasta,
            } => format!("s{temporada:02}e{desde:02}-e{hasta:02}"),
            Self::Temporadas { primera, ultima } if primera == ultima => format!("t{primera:02}"),
            Self::Temporadas { primera, ultima } => format!("t{primera:02}-t{ultima:02}"),
            Self::Fecha { año, mes, dia } => format!("{año}-{mes:02}-{dia:02}"),
            Self::Absoluto { desde, hasta } if desde == hasta => format!("#{desde}"),
            Self::Absoluto { desde, hasta } => format!("#{desde}-{hasta}"),
        }
    }

    /// ¿Es un solo episodio? Lo demás son paquetes.
    #[must_use]
    pub fn uno_solo(self) -> bool {
        match self {
            Self::Episodios { desde, hasta, .. } | Self::Absoluto { desde, hasta } => {
                desde == hasta
            }
            Self::Fecha { .. } => true,
            Self::Temporadas { .. } => false,
        }
    }
}

/// Montaje o versión de una obra.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Edicion {
    /// Con escenas añadidas.
    Extendida,
    /// El montaje de quien la dirigió.
    Director,
    /// Montaje final o definitivo.
    Final,
    /// Restaurada o remasterizada.
    Remasterizada,
    /// Formato IMAX.
    Imax,
    /// Sin censura ni cortes.
    SinCensura,
    /// Edición especial o de aniversario.
    Especial,
}

impl Edicion {
    /// Cómo se dice.
    #[must_use]
    pub fn palabras(self) -> &'static str {
        match self {
            Self::Extendida => t!("Extendida"),
            Self::Director => t!("Montaje del director"),
            Self::Final => t!("Montaje final"),
            Self::Remasterizada => t!("Remasterizada"),
            Self::Imax => "IMAX",
            Self::SinCensura => t!("Sin censura"),
            Self::Especial => t!("Edición especial"),
        }
    }
}

/// De dónde sale la imagen, de peor a mejor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Origen {
    /// Grabada en la sala.
    Camara,
    /// Copia de sala con otro sonido.
    Telesync,
    /// Copia adelantada para prensa o premios.
    Screener,
    /// De DVD.
    Dvd,
    /// De la televisión.
    Tv,
    /// Capturada de una plataforma.
    WebRip,
    /// Bajada de una plataforma sin recomprimir.
    WebDl,
    /// De disco Blu-ray.
    Bluray,
    /// El disco tal cual.
    Remux,
}

impl Origen {
    /// ¿Es una copia de cine, mala se mire como se mire?
    #[must_use]
    pub fn de_sala(self) -> bool {
        matches!(self, Self::Camara | Self::Telesync)
    }
}

/// Cómo está comprimida la imagen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    /// H.264.
    H264,
    /// H.265 o HEVC.
    H265,
    /// AV1.
    Av1,
    /// Xvid o `DivX`.
    Xvid,
}

/// Rango de color ampliado.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hdr {
    /// HDR, HDR10 o HDR10+.
    Hdr,
    /// Dolby Vision con respaldo HDR.
    DolbyVisionConHdr,
    /// Solo Dolby Vision: sin pantalla compatible los colores pueden verse mal.
    DolbyVision,
}

/// Sonido que se anuncia.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Audio {
    /// Dolby Atmos.
    Atmos,
    /// `TrueHD` o DTS-HD, sin pérdidas.
    SinPerdidas,
    /// DTS.
    Dts,
    /// Dolby Digital o Digital Plus.
    Dolby,
    /// AAC.
    Aac,
    /// MP3.
    Mp3,
}

/// Subtítulos en español que se anuncian.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subtitulos {
    /// De España o sin decir de dónde.
    Español,
    /// De Latinoamérica.
    Latino,
}

/// Lo que dice un título.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Publicacion {
    /// El nombre de la serie, plegado y en minúsculas, si hay numeración que lo delimite.
    pub serie: String,
    /// Las palabras del nombre, plegadas, hasta donde empiezan las etiquetas; sin el año.
    pub nombre: Vec<String>,
    /// El último año que dice.
    pub año: Option<u16>,
    /// Qué parte de la serie es.
    pub numero: Option<Numero>,
    /// Montajes que anuncia, sin repetir y en orden.
    pub ediciones: Vec<Edicion>,
    /// Origen de la imagen.
    pub origen: Option<Origen>,
    /// Códec.
    pub codec: Option<Codec>,
    /// Rango de color.
    pub hdr: Option<Hdr>,
    /// Sonido.
    pub audio: Option<Audio>,
    /// Líneas de la imagen.
    pub lineas: Option<u32>,
    /// 0 la primera publicación; 1 corregida (PROPER, REPACK, v2); 2 la corrección de la corrección.
    pub revision: u8,
    /// Idioma del sonido.
    pub idioma: Idioma,
    /// Subtítulos en español.
    pub subtitulos: Option<Subtitulos>,
    /// Otros idiomas que anuncia, por su código; los pone quien sabe cuáles le importan.
    pub marcas: Vec<String>,
}

/// Una palabra del título y lo que la separa de la anterior.
struct Palabra {
    texto: String,
    antes: String,
}

fn palabras(plegado: &str) -> Vec<Palabra> {
    let mut palabras = Vec::new();
    let (mut antes, mut texto) = (String::new(), String::new());
    let mut letras = plegado.chars().peekable();
    while let Some(c) = letras.next() {
        // El apóstrofo no separa: «Grey's» es una palabra. El guion blando no se ve.
        if matches!(c, '\'' | '’' | '`' | '\u{ad}') {
            continue;
        }
        // «HDR10+» es una palabra; «S01+OVA», dos.
        let remata = c == '+' && letras.peek().is_none_or(|sigue| !sigue.is_alphanumeric());
        if c.is_alphanumeric() || !texto.is_empty() && remata {
            texto.push(c);
        } else {
            if !texto.is_empty() {
                palabras.push(Palabra {
                    texto: std::mem::take(&mut texto),
                    antes: std::mem::take(&mut antes),
                });
            }
            antes.push(c);
        }
    }
    if !texto.is_empty() {
        palabras.push(Palabra { texto, antes });
    }
    palabras
}

/// Las palabras de un nombre, plegadas igual que las de un título.
#[must_use]
pub fn nombre_llano(nombre: &str) -> Vec<String> {
    con_sus_siglas(&palabras(&idioma::plegar_acentos(nombre)))
}

/// «M.A.S.H.» y «MASH» son lo mismo: las letras sueltas entre puntos hacen una palabra. Con dos podría ser otra cosa.
fn con_sus_siglas(palabras: &[Palabra]) -> Vec<String> {
    const SIGLAS: usize = 3;
    let suelta = |p: &Palabra| {
        let mut letras = p.texto.chars();
        letras.next().is_some_and(char::is_alphabetic) && letras.next().is_none()
    };
    let mut salen: Vec<String> = Vec::with_capacity(palabras.len());
    let mut resto = palabras;
    while let Some((primera, demas)) = resto.split_first() {
        let siguen = demas
            .iter()
            .take_while(|p| suelta(p) && p.antes == ".")
            .count();
        let juntas = if suelta(primera) && siguen + 1 >= SIGLAS {
            siguen + 1
        } else {
            1
        };
        salen.push(resto[..juntas].iter().map(|p| p.texto.as_str()).collect());
        resto = &resto[juntas..];
    }
    salen
}

/// «Fr - Paris 2054»: el idioma, delante del nombre.
pub(crate) fn sin_idioma_delante(titulo: &str) -> &str {
    let suyo = titulo
        .get(..5)
        .filter(|d| d.eq_ignore_ascii_case("fr - ") || d.eq_ignore_ascii_case("vf - "));
    suyo.map_or(titulo, |d| &titulo[d.len()..])
}

fn cifras(texto: &str, maximo: usize) -> Option<u32> {
    (!texto.is_empty() && texto.len() <= maximo && texto.bytes().all(|b| b.is_ascii_digit()))
        .then(|| texto.parse().ok())
        .flatten()
}

/// «e05», «e05e06»: los episodios de una palabra que ya perdió la temporada.
fn episodios(resto: &str) -> Option<(u32, u32)> {
    let mut trozos = resto.split('e');
    if !trozos.next()?.is_empty() {
        return None;
    }
    let numeros: Vec<u32> = trozos.map(|t| cifras(t, 4)).collect::<Option<Vec<_>>>()?;
    Some((*numeros.first()?, *numeros.last()?))
}

/// «s02e05», «s02e05e06», «2x05», «2x05x06», «s02».
fn marca_de_serie(texto: &str) -> Option<(u32, Option<(u32, u32)>)> {
    if let Some(resto) = texto.strip_prefix('s') {
        let corte = resto
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(resto.len());
        let (temporada, cola) = resto.split_at(corte);
        if cola.is_empty() {
            return Some((cifras(temporada, 2)?, None));
        }
        // «s06xe01»: la cruz sobra.
        let suyos = episodios(cola.strip_prefix('x').unwrap_or(cola))?;
        // «s013e18», y «s2025e01» de lo que cuenta sus temporadas por años.
        let temporada = cifras(temporada, 2)
            .or_else(|| cifras(temporada, 3).filter(|_| temporada.starts_with('0')))
            .or_else(|| es_año(temporada).map(u32::from))?;
        return Some((temporada, Some(suyos)));
    }
    let mut trozos = texto.split('x');
    let temporada = trozos.next()?;
    // «1x264» no es un capítulo 264: es el códec.
    let suyos: Vec<u32> = trozos
        .map(|t| cifras(t, 3).filter(|e| t.len() >= 2 && !matches!(e, 264 | 265)))
        .collect::<Option<_>>()?;
    let extremos = (*suyos.first()?, *suyos.last()?);
    let temporada = cifras(temporada, 2)?;
    suyos.is_sorted().then_some((temporada, Some(extremos)))
}

fn es_año(texto: &str) -> Option<u16> {
    cifras(texto, 4)
        .filter(|a| texto.len() == 4 && (1950..2100).contains(a))
        .and_then(|a| u16::try_from(a).ok())
}

/// El año que dice la palabra `i`: desde los primeros del cine, salvo el «1920» de «1920*1080» y el «2048» de una
/// copia de cine digital, que es lo que mide de ancho.
fn año_de_la_obra(p: &[Palabra], i: usize) -> Option<u16> {
    let de_pantalla = p.get(i + 1).is_some_and(|q| q.texto == "1080")
        || p[i].texto == "2048"
        // «BT.2020» es la norma del color.
        || i > 0 && p[i - 1].texto == "bt";
    cifras(&p[i].texto, 4)
        .filter(|a| p[i].texto.len() == 4 && (1890..2100).contains(a) && !de_pantalla)
        .and_then(|a| u16::try_from(a).ok())
}

/// Tres palabras seguidas que son una fecha, en orden año-mes-día o día-mes-año.
fn fecha(trio: &[Palabra]) -> Option<Numero> {
    let [a, b, c] = trio else { return None };
    // Las tres van unidas por el mismo separador corto.
    let sep = |p: &Palabra| matches!(p.antes.as_str(), "." | "-" | " " | "_" | "/");
    if !sep(b) || !sep(c) || b.antes != c.antes {
        return None;
    }
    let dos = |p: &Palabra| (p.texto.len() == 2).then(|| cifras(&p.texto, 2)).flatten();
    match es_año(&a.texto) {
        Some(año) => dia_del_mes(año, dos(b)?, dos(c)?),
        None => dia_del_mes(es_año(&c.texto)?, dos(b)?, dos(a)?),
    }
}

/// La fecha, si lo es. Hay quien pone el día y el mes al revés, «04.28.2014»: con un «28» no hay duda de cuál es cuál.
fn dia_del_mes(año: u16, mes: u32, dia: u32) -> Option<Numero> {
    let (mes, dia) = if mes > 12 { (dia, mes) } else { (mes, dia) };
    ((1..=12).contains(&mes) && (1..=31).contains(&dia)).then_some(Numero::Fecha {
        año,
        mes: u8::try_from(mes).ok()?,
        dia: u8::try_from(dia).ok()?,
    })
}

/// Los meses por su nombre o sus tres primeras letras, en español y en inglés.
fn mes_en_letra(texto: &str) -> Option<u32> {
    const MESES: [[&str; 2]; 12] = [
        ["enero", "january"],
        ["febrero", "february"],
        ["marzo", "march"],
        ["abril", "april"],
        ["mayo", "may"],
        ["junio", "june"],
        ["julio", "july"],
        ["agosto", "august"],
        ["septiembre", "september"],
        ["octubre", "october"],
        ["noviembre", "november"],
        ["diciembre", "december"],
    ];
    let suyo = |m: &str| texto == m || texto.len() == 3 && m.starts_with(texto);
    let cual = MESES.iter().position(|m| m.iter().any(|m| suyo(m)))?;
    u32::try_from(cual + 1).ok()
}

/// «July.30.2021», «30 jul 2021» y «30 de julio de 2021», desde la palabra `i`. El día va siempre en cifras: «4th of July»
/// y «cuatro de julio» son títulos.
fn fecha_en_letra(p: &[Palabra], i: usize) -> Option<Numero> {
    let texto = |i: usize| p.get(i).map_or("", |p| p.texto.as_str());
    let dia = |t: &str| cifras(t, 2).filter(|_| t.len() <= 2);
    let de = usize::from(texto(i + 1) == "de");
    let (dia, mes, año) = if let Some(mes) = mes_en_letra(texto(i)) {
        (dia(texto(i + 1))?, mes, i + 2)
    } else {
        (
            dia(texto(i))?,
            mes_en_letra(texto(i + 1 + de))?,
            i + 2 + 2 * de,
        )
    };
    // Todo seguido: lo que hay entre corchetes o detrás de otro signo ya es otra cosa.
    let seguido = p
        .get(i + 1..=año)?
        .iter()
        .all(|p| matches!(p.antes.as_str(), "." | "-" | " " | "_" | ", "));
    if !seguido || de == 1 && texto(año - 1) != "de" {
        return None;
    }
    dia_del_mes(es_año(texto(año))?, mes, dia)
}

/// «20201013»: la fecha de una pieza.
fn fecha_junta(texto: &str) -> Option<Numero> {
    let junta = cifras(texto, 8).filter(|_| texto.len() == 8)?;
    let año = es_año(&texto[..4])?;
    let (mes, dia) = (junta / 100 % 100, junta % 100);
    (mes <= 12).then(|| dia_del_mes(año, mes, dia)).flatten()
}

/// «140722», delante de lo que dice cómo es la copia: así fechan los programas de cada día. Suelto puede ser cualquier
/// número.
fn fecha_corta(p: &[Palabra], i: usize) -> Option<Numero> {
    let texto = &p[i].texto;
    let junta = cifras(texto, 6).filter(|_| texto.len() == 6)?;
    let de_la_copia = |x: &Palabra| es_marca_tecnica(&x.texto) || x.texto == "web";
    if i == 0 || !p.get(i + 1).is_some_and(de_la_copia) {
        return None;
    }
    let (año, mes, dia) = (junta / 10_000, junta / 100 % 100, junta % 100);
    let año = u16::try_from(2000 + año).ok().filter(|a| *a < 2050)?;
    // Aquí el mes no puede ir detrás del día: con dos cifras de año no se sabría cuál es cuál.
    (mes <= 12).then(|| dia_del_mes(año, mes, dia)).flatten()
}

/// «Cap.304» es el capítulo 4 de la temporada 3, como se escribe en España.
fn capitulo_español(numero: u32) -> Option<(u32, u32)> {
    let (temporada, episodio) = (numero / 100, numero % 100);
    (temporada > 0 && episodio > 0).then_some((temporada, episodio))
}

/// «Cap.102_104»: el último, si también lleva delante la temporada.
fn hasta_su_capitulo(p: &[Palabra], j: usize, temporada: u32, desde: u32) -> Option<u32> {
    let (suya, hasta) = cifras(&p.get(j)?.texto, 4).and_then(capitulo_español)?;
    (suya == temporada && hasta > desde).then_some(hasta)
}

/// Con qué palabra se quedan los capítulos y las temporadas que no van en letra latina ([`en_latino`]).
const SERIYA: &str = "серия";
const SEZON: &str = "сезон";

const TEMPORADA: [&str; 10] = [
    SEZON,
    "temporada",
    "temporadas",
    "season",
    "seasons",
    "temp",
    "tem",
    "saison",
    "stagione",
    "staffel",
];

const EPISODIO: [&str; 13] = [
    SERIYA,
    "cap",
    "caps",
    "capitulo",
    "capitulos",
    "episodio",
    "episodios",
    "episode",
    "episodes",
    "ep",
    "eps",
    "epi",
    "e",
];

/// De esas, las que dicen el número tal cual: «Temporada 1 Episodio 151» es el 151, no el 51 de la primera.
const TAL_CUAL: [&str; 7] = [
    "episodio",
    "episodios",
    "episode",
    "episodes",
    "ep",
    "eps",
    "e",
];

/// Cifras que en un título son la imagen o el códec, nunca un episodio.
const NO_SON_EPISODIO: [u32; 8] = [264, 265, 480, 540, 576, 720, 1080, 2160];

/// Lo que separa los extremos de un tramo: «01-12», «01 ~ 12», «01 – 12».
fn une_tramo(antes: &str) -> bool {
    matches!(antes.trim(), "-" | "~" | "–" | "—" | "～")
}

/// «primera», «2nd», «3ª», «second»: el orden de una temporada.
fn ordinal(texto: &str) -> Option<u32> {
    const EN_LETRA: [(&str, u32); 23] = [
        ("primera", 1),
        ("1ra", 1),
        ("1era", 1),
        ("first", 1),
        ("segunda", 2),
        ("2da", 2),
        ("second", 2),
        ("tercera", 3),
        ("3ra", 3),
        ("3era", 3),
        ("third", 3),
        ("cuarta", 4),
        ("4ta", 4),
        ("fourth", 4),
        ("quinta", 5),
        ("5ta", 5),
        ("fifth", 5),
        ("sexta", 6),
        ("6ta", 6),
        ("sixth", 6),
        ("septima", 7),
        ("octava", 8),
        ("novena", 9),
    ];
    if let Some((_, n)) = EN_LETRA.iter().find(|(p, _)| *p == texto) {
        return Some(*n);
    }
    let cifra = texto
        .trim_end_matches("st")
        .trim_end_matches("nd")
        .trim_end_matches("rd")
        .trim_end_matches("th")
        .trim_end_matches(['a', 'ª', 'º']);
    (cifra.len() < texto.len()).then(|| cifras(cifra, 2))?
}

/// El número de un episodio suelto: «05», «05v2», «e05», «ep05», «24全集».
fn numero_de_episodio(texto: &str) -> Option<u32> {
    let texto = texto
        .find(|c: char| !c.is_ascii())
        .map_or(texto, |i| texto[..i].trim_end_matches("tv"));
    let texto = sin_version(texto).0;
    // «E576» es el episodio: la imagen nunca lleva la letra delante.
    if let Some(suyo) = tras_su_letra(texto) {
        return cifras(suyo, 5).filter(|_| es_año(suyo).is_none());
    }
    cifras(texto, 4).filter(|n| !NO_SON_EPISODIO.contains(n) && es_año(texto).is_none())
}

/// Lo que va detrás de la letra en «e05» y «ep05».
fn tras_su_letra(texto: &str) -> Option<&str> {
    texto
        .strip_prefix("ep")
        .or_else(|| texto.strip_prefix('e'))
        .filter(|r| r.starts_with(|c: char| c.is_ascii_digit()))
}

/// El otro extremo del tramo que empieza en `desde`, si lo que va en `j` lo es: «-12», «~ 12», «al 12»,
/// «-E12», «-S01E12», «-1x12». Sueltos y con espacios no valen: «S01E01 - 24 horas» es un nombre.
fn hasta_donde(p: &[Palabra], j: usize, desde: u32, temporada: Option<u32>) -> Option<u32> {
    tramo_hasta(p, j, desde, temporada, 2)
}

/// Lo mismo, con el segundo extremo de al menos `cifras_minimas`: detrás de «Capítulos 1-6» también vale una sola.
fn tramo_hasta(
    p: &[Palabra],
    j: usize,
    desde: u32,
    temporada: Option<u32>,
    cifras_minimas: usize,
) -> Option<u32> {
    let siguiente = p.get(j)?;
    let (palabra, con_letra) = if une_tramo(&siguiente.antes) {
        let pegado = !siguiente.antes.contains(' ') || siguiente.antes.contains(['~', '～']);
        (siguiente, !pegado)
    } else if matches!(siguiente.texto.as_str(), "al" | "a" | "to" | "hasta") {
        (p.get(j + 1)?, false)
    } else {
        return None;
    };
    let de_marca = marca_de_serie(&palabra.texto)
        .filter(|(t, _)| temporada.is_none_or(|x| x == *t))
        .and_then(|(_, e)| e)
        .map(|e| e.1);
    let hasta = de_marca
        .or_else(|| episodios(&palabra.texto).map(|e| e.1))
        .or_else(|| {
            let limpio = sin_version(&palabra.texto).0;
            let suelto = (!con_letra && limpio.len() >= cifras_minimas
                || tras_su_letra(limpio).is_some())
            .then(|| numero_de_episodio(limpio))
            .flatten();
            // «Cap.201-210»: el segundo también lleva la temporada.
            suelto.map(|n| match temporada {
                Some(t) if n / 100 == t && desde < 100 => n % 100,
                _ => n,
            })
        })?;
    (hasta > desde && hasta - desde < 1_500).then_some(hasta)
}

/// El último de los que se dicen seguidos desde `este`: «S01E02-E05», «S01E02.S01E03», «S01E01+02», «1x02-03-04»,
/// «S01E00 and S01E01». Después de un tramo, cada uno tiene que ser justo el siguiente.
fn ultimo_seguido(
    p: &[Palabra],
    mut j: usize,
    este: u32,
    temporada: Option<u32>,
    minimas: usize,
) -> u32 {
    let mut ultimo = este;
    if let Some(hasta) = tramo_hasta(p, j, este, temporada, minimas) {
        ultimo = hasta;
        j += if une_tramo(&p[j].antes) { 1 } else { 2 };
    }
    while let Some((hasta, detras)) = el_que_sigue(p, j, ultimo, temporada) {
        (ultimo, j) = (hasta, detras);
    }
    ultimo
}

/// Si lo que va en `j` es el siguiente a `este`, hasta cuál llega y qué palabra va detrás.
fn el_que_sigue(
    p: &[Palabra],
    j: usize,
    este: u32,
    temporada: Option<u32>,
) -> Option<(u32, usize)> {
    let unido = p
        .get(j)
        .is_some_and(|x| matches!(x.texto.as_str(), "y" | "and" | "et" | "und"));
    let j = j + usize::from(unido);
    let palabra = p.get(j)?;
    let texto = palabra.texto.as_str();
    let con_marca = marca_de_serie(texto)
        .filter(|(t, _)| temporada.is_none_or(|x| x == *t))
        .and_then(|(_, e)| e)
        .or_else(|| episodios(texto));
    let junto = matches!(palabra.antes.trim(), "+" | "&") || palabra.antes == "-";
    let (desde, hasta) = con_marca.or_else(|| {
        let suelto = junto.then(|| cifras(texto, 4)).flatten();
        suelto.or_else(|| el_de_despues(p, j, este)).map(|n| (n, n))
    })?;
    (desde == este + 1).then_some((hasta, j + 1))
}

/// «S03E21.22»: el capítulo doble que solo separa un punto. Tiene que ser justo el siguiente.
fn el_de_despues(p: &[Palabra], j: usize, este: u32) -> Option<u32> {
    let palabra = p.get(j).filter(|x| x.antes == "." && x.texto.len() == 2)?;
    cifras(&palabra.texto, 2).filter(|n| *n == este + 1)
}

/// Los episodios que se dicen justo detrás de una temporada: «S2 - 05», «S01 E05», «Season 2 [01-12]»,
/// «Temporada 3 Cap 301-310».
fn tras_la_temporada(p: &[Palabra], j: usize, temporada: u32) -> Option<(u32, u32)> {
    let primera = p.get(j)?;
    if let Some((desde, hasta)) = episodios(&primera.texto) {
        return Some((desde, ultimo_seguido(p, j + 1, hasta, Some(temporada), 2)));
    }
    // «Ep10718», pegado, también lo dice.
    let pegado = tras_su_letra(&primera.texto).is_some();
    let con_nombre = EPISODIO.contains(&primera.texto.as_str()) || pegado;
    let j = if con_nombre && !pegado { j + 1 } else { j };
    let palabra = p.get(j)?;
    let numero = numero_de_episodio(&palabra.texto)?;
    let numero = match capitulo_español(numero) {
        Some((t, e)) if t == temporada && !TAL_CUAL.contains(&primera.texto.as_str()) => e,
        _ => numero,
    };
    let cifras_minimas = if con_nombre { 1 } else { 2 };
    let hasta = tramo_hasta(p, j + 1, numero, Some(temporada), cifras_minimas).or_else(|| {
        con_nombre
            .then(|| hasta_su_capitulo(p, j + 1, temporada, numero))
            .flatten()
    });
    // «24 серия»: también puede ir detrás.
    let con_nombre = con_nombre || p.get(j + 1).is_some_and(|x| x.texto == SERIYA);
    // Sin su palabra delante, un número suelto solo es un episodio tras una raya: «S2 - 05».
    let suelto = palabra.antes.contains('-')
        && palabra.antes.contains(' ')
        && sin_version(&palabra.texto).0.len() >= 2;
    (con_nombre || hasta.is_some() || suelto).then(|| (numero, hasta.unwrap_or(numero)))
}

/// Cómo se ha dicho la temporada de la que se parte: cambia lo que puede significar el número siguiente.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Dicha {
    /// «S01», «T1»: con cuántas cifras.
    Marca(usize),
    /// «Temporada 1», «2nd Season»: con cuántas cifras.
    Palabra(usize),
    /// «Temporadas 1…»: lo que sigue son más temporadas.
    Plural,
}

/// Hasta qué temporada llega lo que empieza en `primera`: «S01-S03», «S01+S02», «S01-03»,
/// «Temporadas 1, 2 y 3», «Seasons 1 to 4».
fn ultima_temporada(p: &[Palabra], mut j: usize, primera: u32, dicha: Dicha) -> u32 {
    const UNEN: [&str; 7] = ["y", "e", "a", "al", "to", "and", "hasta"];
    let mut ultima = primera;
    let mut unida = false;
    while let Some(palabra) = p.get(j) {
        let texto = palabra.texto.as_str();
        if UNEN.contains(&texto) && !unida {
            unida = true;
            j += 1;
            continue;
        }
        let pegada = une_tramo(&palabra.antes) && !palabra.antes.contains(' ');
        let numero = temporada_suelta(texto).or_else(|| {
            // «S2-05» es un episodio; «S01-03» y «S01-3», tres temporadas.
            let vale = match dicha {
                Dicha::Plural => unida || !palabra.antes.contains(['[', '(', '.']),
                Dicha::Marca(largo) | Dicha::Palabra(largo) => {
                    let del_mismo_largo = texto.len() == largo || texto.len() == 1;
                    // «Season 1-10»: con la primera delante, son las diez.
                    let desde_la_primera =
                        dicha == Dicha::Palabra(1) && primera == 1 && !texto.starts_with('0');
                    (pegada || matches!(palabra.antes.trim(), "," | "+"))
                        && (del_mismo_largo || desde_la_primera)
                        || unida && dicha != Dicha::Marca(largo)
                }
            };
            vale.then(|| cifras(texto, 2)).flatten()
        });
        match numero {
            Some(t) if t > ultima => ultima = t,
            _ => break,
        }
        unida = false;
        j += 1;
    }
    ultima
}

/// «s02», «t2»: una temporada y nada más.
fn temporada_suelta(texto: &str) -> Option<u32> {
    let resto = texto.strip_prefix(['s', 't'])?;
    cifras(resto, 2)
}

/// Junta lo que se dice de una temporada con lo que va detrás.
fn de_temporada(p: &[Palabra], detras: usize, primera: u32, dicha: Dicha) -> Numero {
    let ultima = ultima_temporada(p, detras, primera, dicha);
    if ultima == primera
        && let Some((desde, hasta)) = tras_la_temporada(p, detras, primera)
    {
        return Numero::Episodios {
            temporada: primera,
            desde,
            hasta,
        };
    }
    Numero::Temporadas { primera, ultima }
}

/// «3ª temporada», «2nd Season», «1ª, 2ª y 3ª Temporadas», «13 Temporadas»: la primera, la última y la
/// palabra que va detrás.
fn con_ordinal(p: &[Palabra], i: usize) -> Option<(u32, u32, usize)> {
    const CUANTAS: usize = 40;
    let numero = |texto: &str| ordinal(texto).or_else(|| cifras(texto, 2));
    let primera = numero(&p[i].texto)?;
    let (mut ultima, mut j) = (primera, i + 1);
    while let Some(palabra) = p.get(j).filter(|_| j < i + CUANTAS) {
        let texto = palabra.texto.as_str();
        if matches!(
            texto,
            "temporada" | "temporadas" | "season" | "seasons" | SEZON
        ) {
            // «Studio 60 Season 5»: el número es el que va detrás, salvo que sea el de «2 сезон 3 серия».
            let le_sigue = p.get(j + 1).is_some_and(|x| cifras(&x.texto, 2).is_some())
                && p.get(j + 2).is_none_or(|x| x.texto != SERIYA);
            if le_sigue && ordinal(&p[i].texto).is_none() && ultima == primera {
                return None;
            }
            let plural = texto.ends_with('s');
            // «13 Temporadas» son trece; «2 Temporada», la segunda.
            let primera = if plural && ultima == primera && ordinal(&p[i].texto).is_none() {
                1
            } else {
                primera
            };
            return Some((primera, ultima, j + 1));
        }
        if !matches!(texto, "y" | "e" | "a" | "al" | "to" | "and") {
            let siguiente = numero(texto).filter(|n| *n > ultima)?;
            // Dos números cualesquiera delante de «temporadas» no son un tramo.
            if ordinal(texto).is_none() && ordinal(&p[i].texto).is_some() {
                return None;
            }
            ultima = siguiente;
        }
        j += 1;
    }
    None
}

/// ¿Empieza ahí la cuenta de unos tomos? «v01-31», «Vol. 4», «Volumes 01-42», «Tomo 3».
fn es_tomo(p: &[Palabra], i: usize) -> bool {
    let texto = p[i].texto.as_str();
    let con_cifra = |t: &str| t.len() >= 2 && t.bytes().all(|b| b.is_ascii_digit());
    // «v2» es una versión; «v01», un tomo.
    texto.strip_prefix('v').is_some_and(con_cifra) && !p[i].antes.contains('.')
        || matches!(
            texto,
            "vol" | "vols" | "volume" | "volumes" | "volumen" | "volumenes" | "tomo" | "tomos"
        ) && p
            .get(i + 1)
            .is_some_and(|s| cifras(&s.texto, 3).is_some() || s.texto.starts_with(char::is_numeric))
}

/// La numeración y en qué palabra empieza.
/// `seguro`: además de poder ser anime, lo dice la persona o la copia lleva lo que solo llevan esas.
fn numeracion(p: &[Palabra], anime: bool, seguro: bool) -> Option<(usize, Numero)> {
    let texto = |i: usize| p.get(i).map_or("", |p| p.texto.as_str());
    for i in 0..p.len() {
        let actual = texto(i);
        if let Some((temporada, episodios_)) = marca_de_serie(actual) {
            let Some((desde, hasta)) = episodios_ else {
                let dicha = Dicha::Marca(actual.len() - 1);
                return Some((i, de_temporada(p, i + 1, temporada, dicha)));
            };
            // «S1E1-8»: con una cifra el primero, también el último.
            let de_una = actual
                .rsplit(['e', 'x'])
                .next()
                .is_some_and(|n| n.len() == 1);
            let minimas = if de_una { 1 } else { 2 };
            let hasta = ultimo_seguido(p, i + 1, hasta, Some(temporada), minimas);
            return Some((
                i,
                Numero::Episodios {
                    temporada,
                    desde,
                    hasta,
                },
            ));
        }
        if matches!(actual, "cap" | "caps" | "capitulo" | "capitulos")
            && let Some((temporada, desde)) = cifras(texto(i + 1), 4).and_then(capitulo_español)
        {
            let hasta = hasta_donde(p, i + 2, desde, Some(temporada))
                .or_else(|| hasta_su_capitulo(p, i + 2, temporada, desde))
                .unwrap_or(desde);
            return Some((
                i,
                Numero::Episodios {
                    temporada,
                    desde,
                    hasta,
                },
            ));
        }
        // «T2» y «T02E05», como se escribe en España. Al principio puede ser el nombre.
        if i > 0
            && let Some(resto) = actual.strip_prefix('t')
            && let Some((temporada, e)) = marca_de_serie(&format!("s{resto}"))
        {
            return Some((
                i,
                match e {
                    Some((desde, hasta)) => Numero::Episodios {
                        temporada,
                        desde,
                        hasta: ultimo_seguido(p, i + 1, hasta, Some(temporada), 2),
                    },
                    None => de_temporada(p, i + 1, temporada, Dicha::Marca(resto.len())),
                },
            ));
        }
        if i > 0 && es_tomo(p, i) {
            return None;
        }
        // «Temporada 3», «Temporada3», «Temporadas 1-3», «3ª temporada», «2nd Season».
        let pegada = ["temporada", "season"]
            .iter()
            .find_map(|t| cifras(actual.strip_prefix(t)?, 2));
        let temporada = if let Some(t) = pegada {
            Some((t, None, i + 1, Dicha::Palabra(2)))
        } else if TEMPORADA.contains(&actual) {
            let numero = texto(i + 1);
            let dicha = if matches!(actual, "temporadas" | "seasons") {
                Dicha::Plural
            } else {
                Dicha::Palabra(numero.len())
            };
            cifras(numero, 2).map(|t| (t, None, i + 2, dicha))
        } else {
            con_ordinal(p, i).map(|(t, u, detras)| (t, Some(u), detras, Dicha::Palabra(9)))
        };
        if let Some((temporada, hasta, despues, dicha)) = temporada {
            let inicio = i;
            let suyo = match hasta {
                Some(ultima) if ultima > temporada => Numero::Temporadas {
                    primera: temporada,
                    ultima,
                },
                _ => de_temporada(p, despues, temporada, dicha),
            };
            if !matches!(suyo, Numero::Temporadas { primera, ultima } if primera == ultima) {
                return Some((inicio, suyo));
            }
            // Con un capítulo detrás, la temporada solo lo acompaña.
            let capitulo = (despues..p.len())
                .filter(|&j| {
                    matches!(
                        texto(j),
                        "cap" | "caps" | "capitulo" | "capitulos" | "episodio" | "episode" | "ep"
                    )
                })
                .find_map(|j| tras_la_temporada(p, j, temporada))
                .or_else(|| en_su_marca(p, despues, temporada))
                .or_else(|| {
                    (actual == SEZON)
                        .then(|| en_el_otro_idioma(p, despues, temporada))
                        .flatten()
                });
            return Some((
                inicio,
                match capitulo {
                    Some((desde, hasta)) => Numero::Episodios {
                        temporada,
                        desde,
                        hasta,
                    },
                    None => suyo,
                },
            ));
        }
        if let Some(numero) = p
            .get(i..i + 3)
            .and_then(fecha)
            .or_else(|| fecha_en_letra(p, i))
            .or_else(|| fecha_junta(actual))
            .or_else(|| fecha_corta(p, i))
            // Una fecha al principio del título es el nombre («1922.01.01 …»), no una emisión.
            && i > 0
        {
            return Some((i, numero));
        }
        if i > 0
            && let Some((desde, hasta)) = corrida(p, i, anime, seguro)
        {
            return Some((i, Numero::Absoluto { desde, hasta }));
        }
    }
    None
}

/// «Faro - Temporada 01 - S01E03»: la temporada dicha dos veces, y el capítulo solo en la segunda.
fn en_su_marca(p: &[Palabra], desde: usize, temporada: u32) -> Option<(u32, u32)> {
    (desde..p.len()).find_map(|j| {
        let (suya, episodios) = marca_de_serie(&p[j].texto)?;
        let (primero, ultimo) = episodios.filter(|_| suya == temporada)?;
        Some((
            primero,
            ultimo_seguido(p, j + 1, ultimo, Some(temporada), 2),
        ))
    })
}

/// El capítulo que va con la misma temporada, dicha otra vez más adelante: «送葬者芙莉莲 第二季 / Sousou no Frieren 2nd
/// Season - 36» lleva el nombre en cada idioma, y el capítulo solo detrás del último.
fn en_el_otro_idioma(p: &[Palabra], desde: usize, temporada: u32) -> Option<(u32, u32)> {
    (desde..p.len()).find_map(|j| {
        let (primera, ultima, detras) = con_ordinal(p, j)?;
        (primera == temporada && ultima == temporada)
            .then(|| tras_la_temporada(p, detras, temporada))
            .flatten()
    })
}

/// ¿El número que sigue a «Episodio» cuenta episodios? «Episode 366», «Episodio 05» y «Episodio 5 de 12», sí; «Star Wars
/// Episode 4» es una película.
fn de_una_cuenta(p: &[Palabra], j: usize) -> bool {
    let Some(numero) = p.get(j).map(|x| sin_version(&x.texto).0) else {
        return false;
    };
    let de_cuantos = p
        .get(j + 1)
        .is_some_and(|x| matches!(x.texto.as_str(), "de" | "of" | "di" | "van" | "din" | "sur"))
        && p.get(j + 2).is_some_and(|x| cifras(&x.texto, 4).is_some());
    cifras(numero, 5).is_some()
        && (numero.len() >= 3 || numero.len() == 2 && numero.starts_with('0') || de_cuantos)
}

/// Numeración corrida: «Nombre - 29», «Nombre - 01 ~ 12», «Nombre [01-24]», «Nombre Capítulo 12» y, en
/// anime, «Nombre EP 05» y «Nombre E1071».
fn corrida(p: &[Palabra], i: usize, anime: bool, seguro: bool) -> Option<(u32, u32)> {
    let palabra = &p[i];
    let actual = palabra.texto.as_str();
    // «Cap 06» a secas es también un programa suelto; entre corchetes, «[cap. 3 Al 18]», es la numeración.
    let capitulo = matches!(actual, "capitulo" | "capitulos" | "caps" | SERIYA)
        || actual == "cap" && palabra.antes.ends_with(['[', '('])
        || EPISODIO.contains(&actual)
            && actual != "e"
            && (anime || actual != "cap" && de_una_cuenta(p, i + 1));
    if capitulo {
        let desde = numero_de_episodio(&p.get(i + 1)?.texto)?;
        let hasta = tramo_hasta(p, i + 2, desde, None, 1);
        return Some((desde, hasta.unwrap_or(desde)));
    }
    // «5 серия из 12».
    if p.get(i + 1).is_some_and(|x| x.texto == SERIYA) {
        return numero_de_episodio(actual).map(|n| (n, n));
    }
    // «Nombre #1-4».
    if anime && palabra.antes.ends_with('#') {
        let desde = numero_de_episodio(actual)?;
        let hasta = tramo_hasta(p, i + 1, desde, None, 1);
        return Some((desde, hasta.unwrap_or(desde)));
    }
    let limpio = sin_version(actual).0;
    let entre_corchetes = palabra.antes.ends_with(['[', '(']);
    let tras_raya = palabra.antes.contains('-')
        && (palabra.antes.contains(' ') || palabra.antes.contains(".-."));
    let desde = numero_de_episodio(limpio)
        // «One Piece - 1080 [1080p]»: tras la raya y sin su «p», es el episodio.
        .or_else(|| cifras(limpio, 4).filter(|n| anime && tras_raya && NO_SON_EPISODIO.contains(n)))
        // «[Grupo]_Nombre_264_[1A2B3C4D]»: sin su «x» ni su «h», también.
        .or_else(|| {
            let de_la_imagen = i == 0 || matches!(p[i - 1].texto.as_str(), "h" | "x");
            let detras = p.get(i + 1).is_some_and(|s| s.antes.ends_with('['));
            cifras(limpio, 3)
                .filter(|n| anime && seguro && !de_la_imagen && detras && matches!(n, 264 | 265))
        })
        .filter(|_| limpio.len() >= 2 || entre_corchetes)?;
    if let Some(suyo) = tras_su_letra(limpio) {
        // Fuera del anime, «E576» y «E05» no son otra cosa; «E20» puede ser el nombre.
        let claro = suyo.len() >= 3 || suyo.len() == 2 && suyo.starts_with('0');
        return (anime || claro)
            .then(|| (desde, hasta_donde(p, i + 1, desde, None).unwrap_or(desde)));
    }
    let hasta = hasta_donde(p, i + 1, desde, None);
    let de_cien = desde >= 100 && limpio.len() >= 3;
    if let Some(hasta) = hasta
        && (anime || entre_corchetes && desde <= 1 || tras_raya && de_cien)
    {
        return Some((desde, hasta));
    }
    // «Nombre [10][1080p]», como publican los grupos asiáticos.
    let solo = entre_corchetes
        && limpio.len() == 2
        && p.get(i + 1).is_none_or(|s| s.antes.starts_with(']'));
    // «Nombre 01 (H.264)», «Nombre 10 v2»: un cero delante, o una versión detrás, no los lleva ningún título.
    let siguiente = p.get(i + 1);
    // El de «v1.03» es de la versión.
    let de_version = palabra.antes == "." && p[i - 1].texto.ends_with(|c: char| c.is_ascii_digit());
    let con_cero = desde > 0
        && limpio.starts_with('0')
        && !de_version
        && siguiente.is_none_or(|s| s.antes.ends_with(['[', '(']) || s.antes == " - ");
    let con_version = siguiente
        .is_some_and(|s| s.texto.len() == 2 && sin_version(&format!("1{}", s.texto)).0 == "1");
    // «Faro - 003 …»: con tres cifras y un cero delante lo es aunque nadie haya dicho que sea anime.
    let de_tres = tras_raya && desde > 0 && limpio.len() == 3 && limpio.starts_with('0');
    // De más de cien: «Nombre - 722 [720p]», «[Grupo] Nombre 264 [1A2B3C4D]», «Nombre 804 VOSTFR». «Autor - 300 (2006)» es
    // una película: lo dice su año.
    let en_vose = siguiente.is_some_and(|s| matches!(s.texto.as_str(), "vostfr" | "vostf"));
    let acaba = siguiente.is_none_or(|s| {
        (s.antes.ends_with('[') || es_marca_tecnica(&s.texto)) && año_de_la_obra(p, i + 1).is_none()
    });
    let de_cien = de_cien && (en_vose || acaba && (tras_raya || anime && seguro));
    let con_vose = en_vose && limpio.starts_with('0') && desde > 0;
    (de_tres
        || de_cien
        || con_vose
        || anime && (tras_raya || solo || con_cero || con_version) && limpio.len() >= 2)
        .then_some((desde, desde))
}

/// Qué es una publicación que se llama como una obra y no es la obra tal cual.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Especie {
    /// Episodios sueltos fuera de temporada: OVA, ONA, especiales.
    Especial,
    /// La película de una serie.
    Pelicula,
    /// Su música.
    BandaSonora,
    /// Cómic o manga.
    Comic,
    /// Novela o libro.
    Libro,
    /// Libro leído en voz alta.
    Audiolibro,
    /// Juego.
    Juego,
    /// Ampliación de un juego.
    Ampliacion,
    /// Parche, truco o herramienta para un juego.
    Parche,
    /// Tráiler, avance, reacción, resumen o cómo se hizo.
    Acerca,
}

/// Lo que dice un título de qué es, a partir de donde acaba el nombre o en cualquier parte si es una
/// palabra que no se usa para otra cosa.
#[must_use]
pub fn especie(titulo: &str) -> Option<Especie> {
    let plegado = idioma::plegar_acentos(titulo);
    let p = palabras(&plegado);
    let hay = |lista: &[&str]| p.iter().skip(1).any(|x| lista.contains(&x.texto.as_str()));
    let frase = |frase: &[&str]| {
        p.windows(frase.len())
            .any(|w| w.iter().map(|x| x.texto.as_str()).eq(frase.iter().copied()))
    };
    let acaba = |finales: &[&str]| {
        plegado
            .trim_end()
            .rsplit_once('.')
            .is_some_and(|(_, e)| finales.contains(&e))
    };
    if hay(&[
        "trailer",
        "teaser",
        "reaction",
        "reaccion",
        "review",
        "resena",
        "resumen",
        "recap",
        "explicado",
        "explained",
        "analisis",
        "podcast",
        "entrevista",
        "interview",
        "featurette",
        "bloopers",
        "opening",
        "openings",
        "ending",
        "endings",
        "remix",
        "parody",
        "parodia",
        "announced",
        "announcement",
        "avatars",
        "wallpaper",
        "wallpapers",
        "unboxing",
        "commentary",
        "comentario",
        "critica",
        "teoria",
        "cosplay",
        "fancut",
        "fandub",
        "bypass",
        "keygen",
        "gameplay",
        "walkthrough",
        "longplay",
        "amv",
    ]) || frase(&["making", "of"])
        || frase(&["fan", "made"])
        || frase(&["behind", "the", "scenes"])
        || frase(&["como", "se", "hizo"])
        || frase(&["release", "date"])
        || frase(&["fecha", "de", "estreno"])
    {
        return Some(Especie::Acerca);
    }
    if hay(&["audiobook", "audiobooks", "audiolibro", "audiolibros", "m4b"])
        // Hay fuentes que cortan los nombres largos: «[Graphic Aud».
        || p.windows(2)
            .any(|w| w[0].texto == "graphic" && w[1].texto.starts_with("aud"))
        || frase(&["audio", "book"])
    {
        return Some(Especie::Audiolibro);
    }
    if hay(&["ost", "osts", "soundtrack", "soundtracks", "bso", "score"])
        || frase(&["banda", "sonora"])
        || frase(&["theme", "song"])
        || frase(&["theme", "songs"])
        || frase(&["opening", "ending"])
        || frase(&["character", "songs"])
    {
        return Some(Especie::BandaSonora);
    }
    let de_comic = [
        "manga", "mangas", "comic", "comics", "cbr", "cbz", "manhwa", "webcomic",
    ];
    if p.iter().any(|x| de_comic.contains(&x.texto.as_str()))
        || frase(&["graphic", "novel"])
        || hay(&["digital"]) && (1..p.len()).any(|i| es_tomo(&p, i))
        || frase(&["novela", "grafica"])
        || acaba(&["cbr", "cbz"])
    {
        return Some(Especie::Comic);
    }
    if hay(&[
        "epub",
        "mobi",
        "azw3",
        "ebook",
        "ebooks",
        "novel",
        "novels",
        "novela",
        "novelas",
        "libro",
        "libros",
        "artbook",
        "guidebook",
        "fb2",
    ]) || acaba(&["epub", "mobi", "azw3", "pdf", "fb2", "djvu"])
    {
        return Some(Especie::Libro);
    }
    let es_parche = hay(&[
        "patch", "parche", "hotfix", "trainer", "crack", "crackfix", "savegame", "cheat", "mod", "mods", "unlocker",
        "goodies",
    ]) || frase(&["save", "game"])
        || frase(&["language", "pack"])
        || frase(&["language", "packs"])
        || frase(&["update", "only"])
        // «[Update 5.02]» detrás del nombre dice qué lleva ya puesto; «Update v5.01», que es solo eso.
        || p.iter().skip(1).any(|x| x.texto == "update" && !x.antes.contains(['[', '(', '+']))
            && !hay(&["repack"]);
    if es_parche {
        return Some(Especie::Parche);
    }
    if es_ampliacion(&p) {
        return Some(Especie::Ampliacion);
    }
    if hay(&[
        "ova",
        "ovas",
        "ona",
        "onas",
        "oad",
        "oads",
        "especiales",
        "specials",
    ]) || hay(&["special", "especial"])
        && !frase(&["special", "edition"])
        && !frase(&["edicion", "especial"])
    {
        return Some(Especie::Especial);
    }
    if frase(&["the", "movie"]) || frase(&["la", "pelicula"]) || hay(&["movie", "movies"]) {
        return Some(Especie::Pelicula);
    }
    None
}

/// ¿Es solo una ampliación? «+ 16 DLC» e «incl DLC» las trae el juego entero; «DLC Pack» y «Blood & Wine
/// Expansion» son lo que se añade.
fn es_ampliacion(p: &[Palabra]) -> bool {
    const LA_TRAE: [&str; 10] = [
        "incl",
        "including",
        "all",
        "con",
        "todos",
        "with",
        "and",
        "y",
        "complete",
        "goty",
    ];
    (1..p.len())
        .find(|&i| {
            matches!(
                p[i].texto.as_str(),
                "dlc" | "dlcs" | "expansion" | "ampliacion"
            )
        })
        .is_some_and(|i| {
            let mut antes = i;
            while antes > 1 && p[antes - 1].texto.bytes().all(|b| b.is_ascii_digit()) {
                antes -= 1;
            }
            let sumado = p[antes..=i].iter().any(|x| x.antes.contains('+'));
            !sumado && !LA_TRAE.contains(&p[antes - 1].texto.as_str())
        })
}

/// ¿Es solo una parte de su temporada? «Part 01», «Parte 2», «Cour 2».
#[must_use]
pub fn dice_parte(titulo: &str) -> Option<u32> {
    let p = nombre_llano(titulo);
    p.windows(2).find_map(|w| {
        matches!(w[0].as_str(), "part" | "parte" | "cour" | "pt")
            .then(|| cifras(&w[1], 2))
            .flatten()
    })
}

/// ¿Dice que lleva todas las temporadas? «Serie completa», «Complete Series», «Todas las temporadas».
#[must_use]
pub fn dice_serie_entera(titulo: &str) -> bool {
    let p = nombre_llano(titulo);
    let frase = |f: &[&str]| p.windows(f.len()).any(|w| w.iter().eq(f.iter()));
    frase(&["serie", "completa"])
        || frase(&["complete", "series"])
        || frase(&["complete", "tv", "series"])
        || frase(&["full", "series"])
        || frase(&["todas", "las", "temporadas"])
        || frase(&["all", "seasons"])
        || frase(&["complete", "collection"])
}

/// ¿Dice que lleva la serie completa sin nombrar temporadas? «Breaking.Bad.Complete.1080p» sí; «COMPLETE.BLURAY»
/// dice que es una copia íntegra del disco, y con un año suele ser una película.
#[must_use]
pub fn dice_completa_sin_mas(titulo: &str) -> bool {
    dice_completa(titulo)
        && !nombre_llano(titulo).windows(2).any(|p| {
            p[0].starts_with("complet")
                && matches!(p[1].as_str(), "bluray" | "uhd" | "bd" | "dvd" | "edition")
        })
}

/// ¿Dice que va entera? «Completa», «Complete», «Batch», «Integral».
#[must_use]
pub fn dice_completa(titulo: &str) -> bool {
    nombre_llano(titulo).iter().any(|p| {
        matches!(
            p.as_str(),
            "completa"
                | "completo"
                | "complete"
                | "completas"
                | "batch"
                | "integral"
                | "fullseason"
        )
    })
}

/// «29v2» es la segunda versión del 29.
fn sin_version(texto: &str) -> (&str, u8) {
    match texto.split_once('v') {
        Some((n, v)) if cifras(n, 4).is_some() => match cifras(v, 1) {
            // «13v0» es la que salió antes de estar acabada.
            Some(v) => (n, u8::try_from(v.saturating_sub(1)).unwrap_or(1)),
            None => (texto, 0),
        },
        _ => (texto, 0),
    }
}

fn lineas(palabra: &str) -> Option<u32> {
    match palabra {
        "4320p" | "8k" => Some(4320),
        "2160p" | "4k" | "uhd" => Some(2160),
        "1080p" | "1080i" | "fhd" => Some(1080),
        "720p" => Some(720),
        "480p" | "576p" => Some(480),
        _ => de_pantalla(palabra),
    }
}

/// «1280x720», «1916x1036»: lo que mide la imagen. Las de cine son más anchas que altas, y manda el lado que llegue.
fn de_pantalla(palabra: &str) -> Option<u32> {
    let (ancho, alto) = palabra.split_once('x')?;
    let largas = ancho.len() >= 3 && alto.len() >= 3;
    let (ancho, alto) = (cifras(ancho, 4)?, cifras(alto, 4)?);
    match (ancho, alto) {
        _ if !largas => None,
        (3_800.., 1_500..) => Some(2160),
        (1_900.., 700..) | (1_400.., 1_000..) => Some(1080),
        (1_200.., 500..) | (900.., 700..) => Some(720),
        (600.., 300..) => Some(480),
        _ => None,
    }
}

/// Marcas que nadie usa como palabra de un título.
fn es_marca_tecnica(palabra: &str) -> bool {
    lineas(palabra).is_some()
        || matches!(
            palabra,
            "bluray"
                | "bdrip"
                | "brrip"
                | "bdremux"
                | "webrip"
                | "webdl"
                | "hdtv"
                | "hdtvrip"
                | "pdtv"
                | "sdtv"
                | "tvrip"
                | "vostfr"
                | "dvdrip"
                | "dvdr"
                | "hdrip"
                | "hdcam"
                | "camrip"
                | "x264"
                | "x265"
                | "h264"
                | "h265"
                | "hevc"
                | "xvid"
                | "flac"
                | "2cd"
                | "3cd"
                | "microhd"
                | "bdremux1080p"
        )
}

/// Dónde acaban las palabras del nombre y empiezan las etiquetas. Sin ninguna señal, no hay
/// etiquetas que leer.
fn corte(p: &[Palabra], numero: Option<usize>) -> usize {
    let tecnica = (1..p.len()).find(|&i| {
        es_marca_tecnica(&p[i].texto)
            || matches!(p[i].antes.trim_end(), "[" | "(" | "{")
            || p[i].antes.ends_with(['[', '(', '{'])
    });
    // El año, salvo que sea la primera palabra: «1917» es un título.
    let año = (1..p.len()).rev().find(|&i| año_de_la_obra(p, i).is_some());
    [numero.map(|i| i + 1), tecnica, año.map(|i| i + 1)]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(p.len())
}

/// El título sin el grupo y las etiquetas que lo encabezan. Hay quien lo mete todo entre corchetes,
/// «[Grupo][Nombre][01-24][1080p]»: ahí el nombre es lo que va delante de los números.
fn sin_grupo(plegado: &str) -> &str {
    let mut cuerpo = plegado.trim_start();
    // «www.sitio.org  -  Nombre»: el anuncio del sitio no es parte del nombre.
    if cuerpo.starts_with("www.")
        && let Some((sitio, resto)) = cuerpo.split_once(" - ")
        && !sitio.trim_end().contains(' ')
    {
        cuerpo = resto.trim_start();
    }
    let mut anterior = cuerpo;
    let mut quitados = 0;
    while let Some((dentro, resto)) = cuerpo.strip_prefix('[').and_then(|c| c.split_once(']')) {
        let desde_cifra = dentro
            .split(|c: char| !c.is_ascii_digit())
            .next()
            .is_some_and(|n| (2..=4).contains(&n.len()) && es_año(n).is_none());
        if quitados >= 2 && desde_cifra && !es_marca_tecnica(dentro) {
            return anterior;
        }
        anterior = cuerpo;
        cuerpo = resto.trim_start();
        quitados += 1;
    }
    // «[Nombre].148.[Xvid][1A2B3C4D]», «[Grupo][Nombre] 02 [720P]»: si detrás solo queda el número, lo de antes es el nombre.
    let numero = cuerpo.trim_start_matches(['.', '_', '-', ' ']);
    let cifra = numero
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(numero.len());
    let solo_numero = (2..=4).contains(&cifra)
        && numero[cifra..]
            .trim_start_matches(['.', '_', ' '])
            .starts_with('[')
        && (numero.starts_with('0') || con_huella(plegado));
    if quitados > 0 && solo_numero && es_año(&numero[..cifra]).is_none() {
        return anterior;
    }
    cuerpo
}

/// «[1A2B3C4D]»: la huella que ponen al final los grupos de anime.
fn con_huella(titulo: &str) -> bool {
    titulo.split('[').skip(1).any(|t| {
        t.split_once(']').is_some_and(|(dentro, _)| {
            dentro.len() == 8
                && dentro.bytes().all(|b| b.is_ascii_hexdigit())
                && dentro.bytes().any(|b| b.is_ascii_alphabetic())
        })
    })
}

/// Dónde acaba el nombre sin el año que lo sigue: «Nombre 2024 S01E01» distingue la serie, pero no se llama así. De
/// «Blade Runner 2049 (2017)» el año es el segundo, y de «Nombre 2005-2013» no lo es ninguno de los dos.
fn sin_año(p: &[Palabra], fin: usize) -> usize {
    let es = |i: usize| año_de_la_obra(p, i).is_some();
    // «El Faro 2010 (2019 Restored)»: el segundo es el de la copia, y el primero, el de la película.
    let de_la_copia = p.get(fin + 1).is_some_and(|x| {
        x.texto.starts_with("remaster") || x.texto.starts_with("resto") || x.texto == "restaurada"
    });
    if fin < 2 || !es(fin - 1) || p.get(fin).is_some_and(|_| es(fin)) && !de_la_copia {
        return fin;
    }
    let tramo = |i: usize| i > 1 && es(i) && es(i - 1) && une_tramo(&p[i].antes);
    let mut fin = fin - 1;
    if tramo(fin) {
        return fin - 1;
    }
    // «Nombre 2005-2013 2020».
    if fin > 2 && tramo(fin - 1) {
        fin -= 2;
    }
    fin
}

/// «Nombre 2005-2013 2020»: el que va detrás de un tramo de años es de la copia.
fn tras_un_tramo(p: &[Palabra], i: usize) -> bool {
    let es = |i: usize| año_de_la_obra(p, i).is_some();
    i > 2 && es(i - 1) && es(i - 2) && une_tramo(&p[i - 1].antes) && !une_tramo(&p[i].antes)
}

/// «Nombre - 101 (01) - 20021107»: delante de la fecha, los números son otras maneras de contar el mismo episodio.
fn sin_otras_cuentas(p: &[Palabra], mut fin: usize) -> usize {
    while fin > 1 && cifras(&p[fin - 1].texto, 4).is_some() && p[fin - 1].antes.contains(['-', '('])
    {
        fin -= 1;
    }
    fin
}

/// «Черное зеркало / Black Mirror»: el mismo nombre en dos letras. Se queda la latina, que es la que llevan las demás
/// copias; si apenas hay, son unas siglas y el nombre es el otro.
fn en_una_letra(nombre: Vec<String>) -> Vec<String> {
    const LETRAS: usize = 3;
    let de_otra = |p: &String| {
        p.chars()
            .any(|c| matches!(c, '\u{400}'..='\u{52f}' | '\u{600}'..='\u{6ff}'))
    };
    if !nombre.iter().any(de_otra) {
        return nombre;
    }
    let latinas = |t: &[String]| {
        let letras = t.iter().flat_map(|p| p.chars());
        letras.filter(char::is_ascii_alphabetic).count()
    };
    let suya = nombre
        .split(de_otra)
        .max_by_key(|t| latinas(t))
        .filter(|t| latinas(t) >= LETRAS)
        .map(<[String]>::to_vec);
    suya.unwrap_or(nombre)
}

/// «Cinema.Paradiso.Extended.1988»: el montaje que va entre el nombre y el año es una etiqueta. «The Extended 2016» se
/// llama así.
fn sin_montaje(p: &[Palabra], corte: usize) -> usize {
    let Some(antes) = corte.checked_sub(2).filter(|i| *i > 0) else {
        return corte;
    };
    let montaje = matches!(
        p[antes].texto.as_str(),
        "extended" | "remastered" | "uncut" | "unrated"
    );
    let queda_nombre = antes > 1 || p[0].texto.chars().count() > 3;
    if montaje && queda_nombre && año_de_la_obra(p, corte - 1).is_some() {
        antes
    } else {
        corte
    }
}

/// Dónde acaba el nombre sin las etiquetas que van pegadas a él, delante de la primera señal: «Suicide Squad EXTENDED
/// (2016)», «The X-Files Complete S01-S09». Si no hay señal detrás, son parte del nombre.
fn sin_cola(p: &[Palabra], fin: usize) -> usize {
    const SUELTAS: [&str; 8] = [
        "complete",
        "completa",
        "completas",
        "extended",
        "limited",
        "proper",
        "repack",
        "uncut",
    ];
    const PARES: [[&str; 2]; 15] = [
        ["deluxe", "edition"],
        ["edicion", "deluxe"],
        ["complete", "season"],
        ["complete", "seasons"],
        ["complete", "series"],
        ["serie", "completa"],
        ["temporadas", "completas"],
        ["theatrical", "edition"],
        ["extended", "edition"],
        ["special", "edition"],
        ["limited", "edition"],
        ["criterion", "edition"],
        ["audio", "latino"],
        ["audio", "dual"],
        ["dual", "audio"],
    ];
    if fin >= p.len() {
        // Sin ninguna señal, lo único que sobra es en qué acaba el archivo.
        let de_archivo = fin > 1
            && p[fin - 1].antes == "."
            && matches!(
                p[fin - 1].texto.as_str(),
                "mkv" | "mp4" | "avi" | "m4v" | "mov" | "wmv" | "webm" | "ts" | "mpg" | "ogm"
            );
        return fin - usize::from(de_archivo);
    }
    let texto = |i: usize| p[i].texto.as_str();
    let mut fin = fin;
    loop {
        let quita = if fin > 2 && PARES.contains(&[texto(fin - 2), texto(fin - 1)]) {
            2
        } else if fin > 1 && SUELTAS.contains(&texto(fin - 1)) {
            1
        } else {
            return fin;
        };
        fin -= quita;
    }
}

/// Lo mismo, con la numeración en letra latina y los espacios puestos: «第二季 第3集» y «2 сезон 3 серия» son una temporada
/// y un capítulo como los demás, «2×7» es «2x07» y «Nombre_-_01» lleva espacios.
fn en_latino(plegado: &str) -> String {
    let con_espacios = !plegado.contains(' ') || plegado.contains("_-_");
    let mut salida = String::with_capacity(plegado.len());
    let mut resto = plegado;
    while let Some(c) = resto.chars().next() {
        let detras = &resto[c.len_utf8()..];
        match c {
            '_' if con_espacios => salida.push(' '),
            '【' => salida.push('['),
            '】' => salida.push(']'),
            '第' => {
                if let Some((marca, n, sigue)) = contado(detras) {
                    let palabra = if marca { SEZON } else { SERIYA };
                    salida.push_str(&format!(" {palabra} {n} "));
                    resto = sigue;
                    continue;
                }
                salida.push(c);
            }
            'シ' if detras.starts_with("ーズン") => {
                salida.push_str(&format!(" {SEZON} "));
                resto = &detras["ーズン".len()..];
                continue;
            }
            '×' => {
                let capitulo = detras.bytes().take_while(u8::is_ascii_digit).count();
                salida.push('x');
                if capitulo == 1 {
                    salida.push('0');
                }
            }
            _ => salida.push(c),
        }
        resto = detras;
    }
    if !salida.contains(['с', 'С', 'э', 'Э']) {
        return salida;
    }
    en_ruso(&salida)
}

/// «二季», «3集», «01話»: si es una temporada, qué número es y lo que va detrás.
fn contado(texto: &str) -> Option<(bool, u32, &str)> {
    let fin = texto.find(['季', '期', '話', '话', '集', '回'])?;
    let numero = &texto[..fin];
    let n = cifras(numero, 4).or_else(|| en_chino(numero))?;
    let marca = texto[fin..].chars().next()?;
    Some((
        matches!(marca, '季' | '期'),
        n,
        &texto[fin + marca.len_utf8()..],
    ))
}

/// «二十三» es 23.
pub(crate) fn en_chino(texto: &str) -> Option<u32> {
    const CIFRAS: [char; 9] = ['一', '二', '三', '四', '五', '六', '七', '八', '九'];
    let una = |t: &str| {
        let mut letras = t.chars();
        let c = letras.next()?;
        let n = CIFRAS.iter().position(|x| *x == c)?;
        letras.next().is_none().then_some(n as u32 + 1)
    };
    match texto.split_once('十') {
        None => una(texto),
        Some((decenas, unidades)) => {
            let decenas = if decenas.is_empty() { 1 } else { una(decenas)? };
            let unidades = if unidades.is_empty() {
                0
            } else {
                una(unidades)?
            };
            Some(decenas * 10 + unidades)
        }
    }
}

/// Con las palabras rusas de temporada y capítulo dichas siempre igual, y sin la terminación de los ordinales: «5-й сезон
/// 09-я серия» es «5 сезон 09 серия».
fn en_ruso(texto: &str) -> String {
    const TERMINAN: [&str; 6] = ["й", "я", "го", "ая", "ый", "ой"];
    let mut salida = String::with_capacity(texto.len());
    for palabra in palabras(texto) {
        let llana = palabra.texto.to_lowercase();
        let tras_cifra = palabra.antes == "-" && salida.ends_with(|c: char| c.is_ascii_digit());
        if tras_cifra && TERMINAN.contains(&llana.as_str()) {
            continue;
        }
        salida.push_str(&palabra.antes);
        let dicha = match llana.as_str() {
            "сезон" | "сезоны" | "сезона" => SEZON,
            "серия" | "серии" | "серий" | "эпизод" | "эпизоды" => {
                SERIYA
            }
            _ => palabra.texto.as_str(),
        };
        salida.push_str(dicha);
    }
    salida
}

/// De qué es de verdad algo que su fuente da por película o por juego. Hay fuentes que no dicen de qué es nada, y se
/// adivina: «One Punch Man (2019) 1080p» parece una película aunque diga «S1+S2», y «REPACK», un juego.
#[must_use]
pub fn categoria(titulo: &str, dicha: Category) -> Category {
    if !matches!(dicha, Category::Movies | Category::Games) {
        return dicha;
    }
    if de_un_grupo_de_anime(titulo) {
        return Category::Anime;
    }
    if dicha == Category::Games {
        return dicha;
    }
    match leer(titulo, false).numero {
        Some(Numero::Episodios { .. }) => Category::Tv,
        Some(Numero::Temporadas { primera, .. }) if dice_temporada(titulo, primera) => Category::Tv,
        // «Naruto Shippuden (001-500)». Con un cero delante, para que «James Bond 1-24» siga siendo sus películas.
        Some(Numero::Absoluto { desde, hasta })
            if desde < hasta
                && [2, 3]
                    .iter()
                    .any(|n| titulo.contains(&format!("{desde:0n$}-")))
                && desde < 10 =>
        {
            Category::Tv
        }
        _ => dicha,
    }
}

/// Un «T2» suelto puede ser de otra cosa: «Apple T2», o quien lo publica, «T12 & Satanas». Entre paréntesis, no.
fn dice_temporada(titulo: &str, cual: u32) -> bool {
    const LO_DICEN: [&str; 7] = [
        "season",
        "temporada",
        "stagione",
        "saison",
        "staffel",
        "series",
        "complet",
    ];
    let titulo = titulo.to_lowercase();
    LO_DICEN.iter().any(|p| titulo.contains(p))
        || [
            format!("s{cual}"),
            format!("s{cual:02}"),
            format!("(t{cual}"),
            format!("[t{cual}"),
        ]
        .iter()
        .any(|p| titulo.contains(p))
}

/// «[Erai-raws] One Punch Man (2025) - 11 [1080p][5DD01281].mkv»: así firman los grupos que subtitulan anime. Delante va el
/// grupo, y detrás el número del episodio y la suma del archivo.
fn de_un_grupo_de_anime(titulo: &str) -> bool {
    let Some((grupo, resto)) = titulo
        .trim_start()
        .strip_prefix('[')
        .and_then(|t| t.split_once(']'))
    else {
        return false;
    };
    // «[torrent emule-qt.org]» y «[www.sitio.com]» son sitios.
    if grupo.is_empty() || grupo.contains(". ") || grupo.contains("www.") || grupo.contains(".org")
    {
        return false;
    }
    let suma = resto
        .split('[')
        .skip(1)
        .filter_map(|t| t.split_once(']'))
        .any(|(t, _)| {
            t.len() == 8
                && t.bytes()
                    .all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(&b))
        });
    let leida = leer(titulo, true);
    let con_numero = matches!(
        leida.numero,
        Some(Numero::Absoluto { .. } | Numero::Episodios { .. } | Numero::Temporadas { .. })
    );
    leida.lineas.is_some() && (con_numero || suma)
}

/// Lee un título. `anime` admite la numeración corrida, que en otras cosas sería parte del nombre.
#[must_use]
pub fn leer(titulo: &str, anime: bool) -> Publicacion {
    let plegado = en_latino(&idioma::plegar_acentos(numerada::sin_ella(titulo)));
    // El grupo que encabeza, «[Grupo] …», no es parte del nombre.
    // Hay listas que ponen cada nombre entre comillas.
    let entero = plegado.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '"' | '“'));
    let cuerpo = sin_grupo(entero);
    let grupo = cuerpo.len() < entero.len();
    let mut p = palabras(cuerpo);
    // «Fr - Paris 2054, Renaissance (2005)».
    let en_frances =
        p.len() > 2 && matches!(p[0].texto.as_str(), "fr" | "vf") && p[1].antes == " - ";
    if en_frances {
        p.remove(0);
    }
    let p = p;
    let numeracion = numeracion(&p, anime || grupo, anime || con_huella(entero));
    let inicio = numeracion.map(|(i, _)| i);
    // Las etiquetas pueden ir delante del capítulo: «Nombre [HDTV 720p][Cap.304]».
    let corte = sin_montaje(&p, corte(&p, inicio));
    let mut fin = sin_cola(&p, inicio.unwrap_or(p.len()).min(corte));
    if matches!(numeracion, Some((_, Numero::Fecha { .. }))) {
        fin = sin_otras_cuentas(&p, fin);
    }
    // «Naruto Collection [1080p]» es Naruto. Una película puede llamarse así.
    let de_coleccion = |x: &Palabra| matches!(x.texto.as_str(), "collection" | "coleccion");
    if (anime || grupo) && fin > 1 && fin < p.len() && de_coleccion(&p[fin - 1]) {
        fin -= 1;
    }
    let etiquetas = &p[corte.min(fin.max(1))..];
    let hay = |palabra: &str| etiquetas.iter().any(|x| x.texto == palabra);
    let frase = |frase: &[&str]| {
        etiquetas
            .windows(frase.len())
            .any(|w| w.iter().map(|x| x.texto.as_str()).eq(frase.iter().copied()))
    };
    let alguna = |lista: &[&str]| lista.iter().any(|p| hay(p));

    let mut ediciones = Vec::new();
    let mut edicion = |si: bool, cual: Edicion| {
        if si {
            ediciones.push(cual);
        }
    };
    edicion(
        alguna(&["extended", "extendida", "ampliada"]),
        Edicion::Extendida,
    );
    edicion(
        frase(&["directors", "cut"])
            || frase(&["director", "cut"])
            || frase(&["montaje", "del", "director"])
            || frase(&["version", "del", "director"])
            || hay("directors"),
        Edicion::Director,
    );
    edicion(
        frase(&["final", "cut"]) || frase(&["montaje", "final"]) || frase(&["ultimate", "cut"]),
        Edicion::Final,
    );
    edicion(
        alguna(&[
            "remastered",
            "remasterizada",
            "remasterizado",
            "remaster",
            "restored",
            "restaurada",
        ]),
        Edicion::Remasterizada,
    );
    edicion(hay("imax"), Edicion::Imax);
    edicion(
        alguna(&["uncensored", "uncut", "unrated"]) || frase(&["sin", "censura"]),
        Edicion::SinCensura,
    );
    edicion(
        frase(&["special", "edition"])
            || frase(&["edicion", "especial"])
            || alguna(&["anniversary", "aniversario"]),
        Edicion::Especial,
    );

    // Lo grabado de la tele se guarda en «.ts», que también es como se dice que se ha grabado en una sala.
    let de_la_tele = alguna(&[
        "hdtv", "hdtvrip", "pdtv", "sdtv", "tvrip", "dvb", "dvbrip", "1080i", "mpeg2",
    ]);
    // Se mira de peor a mejor: «BluRay» de una grabación de sala sigue siendo de sala.
    let origen = [
        (alguna(&["cam", "camrip", "hdcam", "hqcam"]), Origen::Camara),
        (
            alguna(&["hdts", "telesync", "tsrip", "predvd"]) || hay("ts") && !de_la_tele,
            Origen::Telesync,
        ),
        (
            alguna(&["screener", "scr", "dvdscr", "bdscr"]),
            Origen::Screener,
        ),
        (alguna(&["remux", "bdremux"]), Origen::Remux),
        (
            alguna(&["bluray", "bdrip", "brrip", "bdr", "bd", "microhd"]) || frase(&["blu", "ray"]),
            Origen::Bluray,
        ),
        (hay("webdl") || frase(&["web", "dl"]), Origen::WebDl),
        (hay("webrip") || frase(&["web", "rip"]), Origen::WebRip),
        (hay("web"), Origen::WebDl),
        (
            alguna(&["hdtv", "hdtvrip", "pdtv", "sdtv", "tvrip", "dvb", "dvbrip"]),
            Origen::Tv,
        ),
        (
            alguna(&["dvdrip", "dvd", "dvdr", "dvd9", "dvd5"]),
            Origen::Dvd,
        ),
    ]
    .into_iter()
    .find_map(|(si, origen)| si.then_some(origen));

    let codec = [
        (
            alguna(&["x265", "h265", "hevc"]) || frase(&["h", "265"]),
            Codec::H265,
        ),
        (
            alguna(&["x264", "h264", "avc"]) || frase(&["h", "264"]),
            Codec::H264,
        ),
        (hay("av1"), Codec::Av1),
        (alguna(&["xvid", "divx"]), Codec::Xvid),
    ]
    .into_iter()
    .find_map(|(si, codec)| si.then_some(codec));

    let vision = alguna(&["dv", "dovi", "dolbyvision"]) || frase(&["dolby", "vision"]);
    let hdr = alguna(&["hdr", "hdr10", "hdr10+", "hdr10plus"]);
    let hdr = match (vision, hdr) {
        (true, true) => Some(Hdr::DolbyVisionConHdr),
        (true, false) => Some(Hdr::DolbyVision),
        (false, true) => Some(Hdr::Hdr),
        (false, false) => None,
    };

    let audio = [
        (hay("atmos"), Audio::Atmos),
        (
            alguna(&["truehd", "dtshd", "flac"]) || frase(&["dts", "hd"]),
            Audio::SinPerdidas,
        ),
        (hay("dts"), Audio::Dts),
        (
            alguna(&["ddp", "ddp5", "dd+", "eac3", "ac3", "dd5", "ddp2"]),
            Audio::Dolby,
        ),
        (alguna(&["aac", "aac2"]), Audio::Aac),
        (hay("mp3"), Audio::Mp3),
    ]
    .into_iter()
    .find_map(|(si, audio)| si.then_some(audio));

    let version = inicio
        .and_then(|i| p.get(i))
        .map_or(0, |x| sin_version(&x.texto).1);
    let revision = if alguna(&["proper2", "repack2"]) || frase(&["real", "proper"]) {
        2
    } else if alguna(&["proper", "repack", "rerip"]) {
        1
    } else {
        version
    };

    let idioma = match idioma::detectar(titulo) {
        Idioma::NoDice if en_frances => Idioma::Otro,
        dicho => dicho,
    };
    let subtitulada = alguna(&["vose", "voses", "subtitulado", "subtitulos"])
        || etiquetas
            .iter()
            .any(|x| matches!(x.texto.as_str(), "sub" | "subs"));
    let subtitulos = (idioma == Idioma::Vose
        || subtitulada
            && alguna(&[
                "esp",
                "es",
                "spa",
                "spanish",
                "espanol",
                "castellano",
                "cast",
            ])
        || frase(&["sub", "latino"])
        || frase(&["subs", "latino"])
        || frase(&["sub", "lat"])
        || frase(&["subs", "lat"]))
    .then(|| {
        if alguna(&["latino", "lat", "latam"]) {
            Subtitulos::Latino
        } else {
            Subtitulos::Español
        }
    });

    let suyas = &p[..sin_año(&p, fin)];
    let nombre = suyas.iter().map(|x| x.texto.clone());
    let serie = inicio.map_or_else(String::new, |_| en_una_letra(nombre.collect()).join(" "));
    let nombre = en_una_letra(con_sus_siglas(suyas));
    // «The Insider (1999) … 1996»: el que va solo entre paréntesis es el de la obra.
    let entre_parentesis = |i: usize| {
        p[i].antes.ends_with('(') && p.get(i + 1).is_none_or(|x| x.antes.starts_with(')'))
    };
    let años = |vale: &dyn Fn(usize) -> bool| {
        (1..p.len())
            .rev()
            .filter(|&i| vale(i) && !tras_un_tramo(&p, i))
            .find_map(|i| año_de_la_obra(&p, i).filter(|a| *a < 2080))
    };
    let año = años(&entre_parentesis).or_else(|| años(&|_| true));

    Publicacion {
        serie,
        nombre,
        año,
        numero: numeracion.map(|(_, n)| n),
        ediciones,
        origen,
        codec,
        hdr,
        audio,
        lineas: etiquetas.iter().find_map(|x| lineas(&x.texto)),
        revision,
        idioma,
        subtitulos,
        marcas: Vec::new(),
    }
}

#[cfg(test)]
mod nombres;

#[cfg(test)]
mod causas {
    use super::*;

    fn numero(titulo: &str, anime: bool) -> String {
        let leida = leer(titulo, anime);
        let clave = leida.numero.map_or_else(String::new, Numero::clave);
        format!("{} {clave}", leida.nombre.join(" "))
    }

    #[test]
    fn con_mas_de_cien_episodios_cada_uno_es_el_suyo() {
        for (titulo, anime, dice) in [
            ("Faro S01E151 1080p.mkv", false, "faro s01e151"),
            ("Faro Temporada 1 Episodio 151", false, "faro s01e151"),
            ("Faro Temporada 3 Cap.304", false, "faro s03e04"),
            ("Faro S01E100-E101 1080p.mkv", false, "faro s01e100-e101"),
            ("Faro 2x01-02 1080p.mkv", false, "faro s02e01-e02"),
            ("Faro - 151 1080p.mkv", true, "faro #151"),
        ] {
            assert_eq!(numero(titulo, anime), dice, "{titulo}");
        }
        // Sin temporada dicha, 1071 no es el 71 de la décima.
        for anime in [false, true] {
            let leida = leer("Faro 1071 1080p.mkv", anime).numero;
            assert!(
                !matches!(leida, Some(Numero::Episodios { .. })),
                "{leida:?}"
            );
        }
    }

    #[test]
    fn la_numeracion_se_lee_en_cualquier_letra() {
        for (titulo, dice) in [
            ("海の灯台 第二季 第3集.mp4", "海の灯台 s02e03"),
            ("海の灯台 シーズン2 第3話.mkv", "海の灯台 s02e03"),
            ("Faro 第195話.mkv", "faro #195"),
            ("Faro 第二十三集.mkv", "faro #23"),
            ("Faro Сезон 3 Эпизод 21 1080p", "faro s03e21"),
            ("Faro 5-й сезон 09-я серия", "faro s05e09"),
            ("Faro 2 сезон 720p", "faro t02"),
            ("Faro.5.серия.из.12.WEB-DL.1080p", "faro #5"),
            ("Faro 2×7.mkv", "faro s02e07"),
            ("Faro 60 Сезон 5 1080p", "faro 60 t05"),
            ("Faro 60 Season 5 1080p", "faro 60 t05"),
            (
                "[Grupo] 海の灯台 第二季 / 海の灯 第二期 / Umi no Todai 2nd Season - 36 [WebRip]（检索用：海の灯台 第二季）",
                "海の灯台 s02e36",
            ),
            ("海の灯台 第二季 / Umi no Todai [1080p]", "海の灯台 t02"),
            // Sin temporada, el «Cap» de un programa suelto no es la numeración de una serie.
            (
                "Las recetas de Faro Cap 06 - Vacuno",
                "las recetas de faro cap 06 vacuno ",
            ),
        ] {
            assert_eq!(numero(titulo, false), dice, "{titulo}");
        }
    }

    #[test]
    fn los_guiones_bajos_son_espacios_y_un_cero_delante_es_un_capitulo() {
        for (titulo, dice) in [
            ("[Grupo]_Faro_Norte!_-_01_[2048A39A].mkv", "faro norte #1"),
            ("[Grupo] Faro A 01 (H.264) [C83164B9].mkv", "faro a #1"),
            ("[Grupo]_Faro_10_v2_[DVD][h264].mkv", "faro #10"),
            ("[Grupo] Faro - 13v0 [1080p].mkv", "faro #13"),
            ("[Grupo] Faro #1-4 (1280x720).mp4", "faro #1-4"),
            // Un número que es del nombre se queda en él.
            ("[Grupo] Faro 88 [1080p]", "faro 88 "),
            ("[Grupo] Faro 00 [1080p]", "faro 00 "),
            (
                "[Grupo] Faro L-1011 Norte v1.03",
                "faro l 1011 norte v1 03 ",
            ),
        ] {
            assert_eq!(numero(titulo, true), dice, "{titulo}");
        }
    }

    #[test]
    fn una_fecha_se_entiende_en_cualquier_orden() {
        for titulo in [
            "Faro.2014.04.28.720p",
            "Faro.2014.28.04.720p",
            "Faro 04.28.2014 hdtv",
            "Faro 28-04-2014 HDTV",
            "Faro 20140428 720p",
        ] {
            assert_eq!(numero(titulo, false), "faro 2014-04-28", "{titulo}");
        }
        // Ocho cifras que no son un día.
        assert_eq!(leer("Faro 20149999 720p", false).numero, None);
    }

    #[test]
    fn una_fecha_con_el_mes_en_letra_tambien_se_entiende() {
        for titulo in [
            "Faro.July.30.2021.1080p.WEB-DL.x264-GRP.mkv",
            "Faro July 30, 2021 HDTV",
            "Faro 30 Jul 2021 720p",
            "Faro 30 de julio de 2021 HDTV",
        ] {
            assert_eq!(numero(titulo, false), "faro 2021-07-30", "{titulo}");
        }
        for titulo in [
            // El nombre no se queda vacío: la primera palabra es suya.
            "October.1.2014.1080p.WEB-DL",
            "Born.on.the.Fourth.of.July.1989.1080p",
            "Faro de mayo 2021 1080p",
            "Faro.May.2021.1080p",
            "Faro 30 febreros 2021",
            "Faro 32 julio 2021 720p",
        ] {
            assert_eq!(leer(titulo, false).numero, None, "{titulo}");
        }
    }

    #[test]
    fn el_capitulo_se_encuentra_aunque_la_temporada_se_diga_dos_veces() {
        for (titulo, dice) in [
            (
                "Faro - Temporada 01 - S01E03 - La puerta.mkv",
                "faro s01e03",
            ),
            ("Faro - Season 2 - S02E04-E05.mkv", "faro s02e04-e05"),
            // Otra temporada es otra cosa.
            ("Faro Temporada 1 y extras de S02E01", "faro t01"),
            ("Faro.S03E21.22.FASTSUB.HDTV", "faro s03e21-e22"),
            ("Faro.S03E21.24.horas.HDTV", "faro s03e21"),
            ("Faro_-_003_DVB-Rip_by_grupo.avi", "faro #3"),
        ] {
            assert_eq!(numero(titulo, false), dice, "{titulo}");
        }
        assert_eq!(numero("Faro 013 - La cometa.mkv", true), "faro #13");
    }

    #[test]
    fn el_año_del_nombre_no_es_el_de_estreno() {
        for (titulo, nombre, año) in [
            ("Faro-(1999)-x02-60_Minutos-1996.mp4", "faro", 1999),
            ("Faro 2049 (2017) 1080p", "faro 2049", 2017),
            ("Faro 1984 2020 1080p", "faro 1984", 2020),
            ("Faro 2010 (2019 Restored) 720p", "faro", 2019),
            ("Faro 2005-2013 1080p", "faro", 2013),
            ("Faro (2011) 1080p", "faro", 2011),
            ("1917.2019.1080p", "1917", 2019),
        ] {
            let leida = leer(titulo, false);
            assert_eq!(leida.nombre.join(" "), nombre, "{titulo}");
            assert_eq!(leida.año, Some(año), "{titulo}");
        }
    }

    #[test]
    fn el_nombre_en_dos_letras_se_queda_en_la_que_llevan_los_demas() {
        for (titulo, nombre) in [
            (
                "Маяк / The Lighthouse / Сезон 4 / Серии 1-6 [1080p]",
                "the lighthouse",
            ),
            ("Маяк 2 (2019) WEB-DL 1080p", "маяк 2"),
            ("МАЯК HD 1080p", "маяк hd"),
            ("Маяк.S01E02.1080p", "маяк"),
            ("منارة مترجم Faro.Norte.2023.1080p", "faro norte"),
        ] {
            assert_eq!(leer(titulo, false).nombre.join(" "), nombre, "{titulo}");
        }
    }

    /// Lo que dice cada nombre: si es anime, su nombre y su número, o nada.
    #[track_caller]
    fn se_lee(casos: &[(&str, bool, &str, &str)]) {
        let mal: Vec<String> = casos
            .iter()
            .filter_map(|(titulo, anime, nombre, numero)| {
                let leido = leer(titulo, *anime);
                let dice = (
                    leido.nombre.join(" "),
                    leido.numero.map_or_else(String::new, Numero::clave),
                );
                (dice != (nombre.to_string(), numero.to_string()))
                    .then(|| format!("{titulo}: {dice:?} y no {:?}", (nombre, numero)))
            })
            .collect();
        assert!(mal.is_empty(), "{}", mal.join("\n"));
    }

    #[test]
    fn varios_episodios_seguidos_llegan_hasta_el_ultimo() {
        se_lee(&[
            (
                "Faro.Norte.S01E01+02.HDTV",
                false,
                "faro norte",
                "s01e01-e02",
            ),
            (
                "Faro Norte S01E00 & S01E01 & S01E02",
                false,
                "faro norte",
                "s01e00-e02",
            ),
            (
                "Faro.Norte.S01E02.S01E03.HDTV",
                false,
                "faro norte",
                "s01e02-e03",
            ),
            (
                "Faro Norte - S01E02 - S01E03 - S01E04 - La marea",
                false,
                "faro norte",
                "s01e02-e04",
            ),
            (
                "Faro.Norte.1x02.1x03.HDTV",
                false,
                "faro norte",
                "s01e02-e03",
            ),
            (
                "Faro_Norte.1x02x03x04.HDTV",
                false,
                "faro norte",
                "s01e02-e04",
            ),
            (
                "Faro Norte - 1x02-03-04 - La marea",
                false,
                "faro norte",
                "s01e02-e04",
            ),
            ("Faro.Norte.S01.E02.E03", false, "faro norte", "s01e02-e03"),
            (
                "Faro.Norte.S14E00.and.S14E01.720p",
                false,
                "faro norte",
                "s14e00-e01",
            ),
            (
                "Faro Norte - S26E96-97-98-99-100 - La marea",
                false,
                "faro norte",
                "s26e96-e100",
            ),
            (
                "Faro Norte (S1E1-8 of 8) WEB-DL",
                false,
                "faro norte",
                "s01e01-e08",
            ),
            (
                "Faro Norte - S42 Ep10718 - Ep10722",
                false,
                "faro norte",
                "s42e10718-e10722",
            ),
            (
                "Faro.Norte.-.Temporada.1.720p.HDTV[Cap.102_104]",
                false,
                "faro norte",
                "s01e02-e04",
            ),
            (
                "Faro Norte - Tem.1 [HDTV][Cap.111_120]",
                false,
                "faro norte",
                "s01e11-e20",
            ),
            // Lo que sigue a un episodio no siempre es otro.
            (
                "Faro Norte S01E01 - 24 horas",
                false,
                "faro norte",
                "s01e01",
            ),
            ("Faro Norte S01E02.S02E03", false, "faro norte", "s01e02"),
            ("Faro Norte 1x02 & 5 más", false, "faro norte", "s01e02"),
            ("Faro.Norte.1x264", false, "faro norte 1x264", ""),
            ("Faro.Norte.1920x1080", false, "faro norte", ""),
        ]);
    }

    #[test]
    fn los_de_mas_de_cien_se_leen_sin_confundirlos_con_un_titulo() {
        se_lee(&[
            (
                "Faro.Norte.E576.VOSTFR.720p.HDTV",
                false,
                "faro norte",
                "#576",
            ),
            (
                "Faro Norte Episode 366v2 VOSTFR.avi",
                false,
                "faro norte",
                "#366",
            ),
            (
                "Faro Norte - 722 [HD_1280x720].mp4",
                false,
                "faro norte",
                "#722",
            ),
            ("Faro Norte - 313-314", false, "faro norte", "#313-314"),
            (
                "Faro.Norte.-.476-479.(2007).[WEBRip]",
                false,
                "faro norte",
                "#476-479",
            ),
            ("Faro Norte 804 vostfr HD", false, "faro norte", "#804"),
            ("[Grupo]_Faro_264_[012073FE].avi", false, "faro", "#264"),
            ("[Grupo]_Faro_Norte_679_[720p]", true, "faro norte", "#679"),
            (
                "[Grupo] Faro Norte - 1080 [1080p][x264].mkv",
                false,
                "faro norte",
                "#1080",
            ),
            ("[Faro].148.[Xvid].[FE68D5F1].avi", true, "faro", "#148"),
            (
                "[Grupo][Faro Norte] 02 [BIG][720P].mp4",
                true,
                "faro norte",
                "#2",
            ),
            ("Faro.Norte.S013E18.720p", false, "faro norte", "s13e18"),
            ("Faro.Norte.S2025E01.1080p", false, "faro norte", "s2025e01"),
            // Películas con un número en el nombre.
            ("Faro 451 [1080p]", false, "faro 451", ""),
            ("[Grupo] Faro 451 [1080p]", false, "faro 451", ""),
            ("Autora - 300 (2006) 1080p", false, "autora 300", ""),
            ("Autora - 2012 [1080p]", false, "autora", ""),
            ("[Grupo] 300 [1080p]", false, "300", ""),
        ]);
    }

    #[test]
    fn episodio_con_su_palabra_se_lee_si_cuenta_episodios() {
        se_lee(&[
            (
                "Faro.Norte.Episodio.5.de.12.1080p",
                false,
                "faro norte",
                "#5",
            ),
            ("Faro Norte Episodio 05 [HDTV]", false, "faro norte", "#5"),
            ("Faro.Norte.E01.HDTV", false, "faro norte", "#1"),
            (
                "Faro.Norte.Season.2.epi.02.XviD",
                false,
                "faro norte",
                "s02e02",
            ),
            (
                "Faro Norte Episode 4 La marea 1080p",
                false,
                "faro norte episode 4 la marea",
                "",
            ),
        ]);
    }

    #[test]
    fn unas_siglas_con_puntos_son_una_palabra() {
        let nombre = |t: &str| leer(t, false).nombre.join(" ");
        assert_eq!(nombre("F.A.R.O. (1970) 1080p"), "faro");
        assert_eq!(nombre("F.A.R.O.1970.1080p.BluRay"), "faro");
        assert_eq!(
            nombre_llano("Los hombres de F.A.R.O."),
            ["los", "hombres", "de", "faro"]
        );
        // Dos letras, o letras con espacios, son otra cosa.
        assert_eq!(nombre("A.B.Faro.1970.1080p"), "a b faro");
        assert_eq!(nombre_llano("Plan A B C"), ["plan", "a", "b", "c"]);
    }

    #[test]
    fn la_fecha_corta_solo_delante_de_como_es_la_copia() {
        for (titulo, dice) in [
            ("Faro.140722.720p.HDTV", "faro 2014-07-22"),
            (
                "Faro - 101 (01) - 20021107 - La cometa.avi",
                "faro 2002-11-07",
            ),
            // Ni un número cualquiera, ni un día que no existe.
            ("Faro 140722 La cometa 720p", "faro 140722 la cometa "),
            ("Faro.149922.720p", "faro 149922 "),
        ] {
            assert_eq!(numero(titulo, false), dice, "{titulo}");
        }
    }

    #[test]
    fn lo_que_no_es_del_nombre_ni_de_una_sala() {
        let leida = leer("Fr - Faro 2054, La cometa (2005) - Divx.avi", false);
        assert_eq!(leida.nombre.join(" "), "faro 2054 la cometa");
        assert_eq!((leida.año, leida.idioma), (Some(2005), Idioma::Otro));
        let leida = leer("Grupo-La Boya-Deluxe Edition-2CD-FLAC-2015-ABC", false);
        assert_eq!(leida.nombre.join(" "), "grupo la boya");
        assert_eq!(numero("[Grupo] Faro Collection [1080p]", true), "faro ");
        assert_eq!(numero("Faro Collection 1080p", false), "faro collection ");
        assert_eq!(numero("\"[Grupo] Faro - 05 [1080p].mkv\"", true), "faro #5");
        assert_eq!(leer("Faro 2005-2013 2020 1080p", false).año, Some(2013));
        // Lo que acaba en «.ts» se ha grabado de la tele; un «TS» sin más, en una sala.
        let origen = |t: &str| leer(t, false).origen;
        assert_eq!(
            origen("Faro 2012 1080i HDTV MPEG2-Abc.ts"),
            Some(Origen::Tv)
        );
        assert_eq!(origen("Faro.2012.TS.x264"), Some(Origen::Telesync));
    }

    #[test]
    fn lo_que_va_pegado_al_nombre_no_es_del_nombre() {
        let leida = leer("Faro Norte EXTENDED (2016) 2160p", false);
        assert_eq!(leida.nombre.join(" "), "faro norte");
        assert_eq!(leida.ediciones, [Edicion::Extendida]);
        assert_eq!(numero("Faro.Complete.S01-S09.1080p", false), "faro t01-t09");
        assert_eq!(numero("Faro Season 1-10 1080p", false), "faro t01-t10");
        let leida = leer("Faro.Norte.Extended.1988.1080p", false);
        assert_eq!(leida.nombre.join(" "), "faro norte");
        assert_eq!(leida.ediciones, [Edicion::Extendida]);
        assert_eq!(leida.año, Some(1988));
        // Sin nada detrás, es como se llama.
        assert_eq!(
            leer("Faro Extended", false).nombre.join(" "),
            "faro extended"
        );
        assert_eq!(
            leer("Extended 2016 1080p", false).nombre.join(" "),
            "extended"
        );
    }

    #[test]
    fn la_imagen_se_dice_tambien_por_lo_que_mide() {
        for (medida, dice) in [
            ("1280x720", Some(720)),
            ("1920X1080", Some(1080)),
            ("1916x1036", Some(1080)),
            ("3840x2160", Some(2160)),
            ("704x480", Some(480)),
            ("2x264", None),
        ] {
            let titulo = format!("Faro 2016 {medida} AAC");
            assert_eq!(leer(&titulo, false).lineas, dice, "{medida}");
        }
        assert_eq!(leer("Faro [BD 1080p]", true).origen, Some(Origen::Bluray));
    }
}
