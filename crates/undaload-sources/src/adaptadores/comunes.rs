use crate::category::Category;
use crate::hit::{SearchHit, parse_quality};
use crate::source::SourceKind;

/// Fecha de un feed (RFC 822, RFC 3339 o `YYYY-MM-DD[ T]HH:MM:SS`) a unix seconds (UTC).
/// Sin chrono: parseo directo con la fórmula de días civiles de Hinnant.
#[must_use]
pub fn fecha(texto: &str) -> Option<i64> {
    let t = texto.trim();
    if t.is_empty() {
        return None;
    }
    let tokens: Vec<&str> = t.split_whitespace().collect();
    let primero = tokens.first().copied()?;
    // ISO/RFC 3339: «YYYY-MM-DD» (la hora va pegada por T o en el token siguiente).
    if es_fecha_iso(primero) {
        let (fecha, hora) = match primero.find('T') {
            Some(i) => (&primero[..i], Some(&primero[i + 1..])),
            None => (primero, None),
        };
        let (y, m, d) = fecha_iso(fecha)?;
        let mut epoch = dias(y, m, d)? * 86_400;
        let hora_str = match hora {
            Some(h) => Some(h),
            None => tokens.get(1).copied(),
        };
        let (hora_seg, zona) = hora_y_zona(hora_str, None)?;
        epoch += hora_seg;
        if let Some(z) = zona {
            epoch -= z;
        }
        return Some(epoch);
    }
    // RFC 822: [«Tue,»] día mes año [hora] [zona].
    let i = usize::from(primero.ends_with(','));
    let dia: u32 = tokens.get(i)?.parse().ok()?;
    let mes = mes_de(tokens.get(i + 1)?)?;
    let año: i64 = tokens.get(i + 2)?.parse().ok()?;
    let mut epoch = dias(año, mes, dia)? * 86_400;
    let (hora_seg, zona) = hora_y_zona(tokens.get(i + 3).copied(), tokens.get(i + 4).copied())?;
    epoch += hora_seg;
    if let Some(z) = zona {
        epoch -= z;
    }
    Some(epoch)
}

fn es_fecha_iso(s: &str) -> bool {
    s.len() >= 10 && s.as_bytes()[..4].iter().all(u8::is_ascii_digit) && s.as_bytes()[4] == b'-'
}

fn fecha_iso(s: &str) -> Option<(i64, u32, u32)> {
    let partes: Vec<&str> = s.split('-').collect();
    let y: i64 = partes.first()?.parse().ok()?;
    let m: u32 = partes.get(1)?.parse().ok()?;
    let d: u32 = partes.get(2)?.parse().ok()?;
    Some((y, m, d))
}

/// Segundos de «HH:MM:SS» + offset de zona («Z», «±HH:MM», «±HHMM»; otras se ignoran).
fn hora_y_zona(hora: Option<&str>, zona: Option<&str>) -> Option<(i64, Option<i64>)> {
    let hora = hora.unwrap_or("00:00:00");
    // La zona pegada incluye su carácter («+02:00», «-05:00», «Z»): find y no split_once.
    let (h, zona_pegada) = match hora.find(['+', '-', 'Z', 'z']) {
        Some(i) => (&hora[..i], Some(&hora[i..])),
        None => (hora, None),
    };
    let partes: Vec<&str> = h.split(':').collect();
    let hh: i64 = partes.first()?.parse().ok()?;
    let mm: i64 = partes.get(1)?.parse().ok()?;
    let ss: i64 = match partes.get(2) {
        Some(s) => s.split('.').next().unwrap_or(s).parse().ok()?,
        None => 0,
    };
    let hora_seg = hh * 3600 + mm * 60 + ss;
    let offset = match zona_pegada {
        Some(z) => zona_offset(z),
        None => zona.and_then(zona_offset),
    };
    Some((hora_seg, offset))
}

/// Offset en segundos de una zona («Z» → 0; «±HH:MM»/«±HHMM» → offset; otras → None).
fn zona_offset(zona: &str) -> Option<i64> {
    if zona == "Z" || zona == "z" {
        return Some(0);
    }
    let (signo, resto) = match zona.strip_prefix('+') {
        Some(r) => (1, r),
        None => match zona.strip_prefix('-') {
            Some(r) => (-1, r),
            None => (0, zona),
        },
    };
    let (hh, mm) = match resto.split_once(':') {
        Some((hh, mm)) => (hh, mm),
        None => (resto.get(..2)?, resto.get(2..4)?),
    };
    let hh: i64 = hh.parse().ok()?;
    let mm: i64 = mm.parse().ok()?;
    Some(signo * (hh * 3600 + mm * 60))
}

fn mes_de(s: &str) -> Option<u32> {
    match s.get(..3)?.to_ascii_lowercase().as_str() {
        "jan" => Some(1),
        "feb" => Some(2),
        "mar" => Some(3),
        "apr" => Some(4),
        "may" => Some(5),
        "jun" => Some(6),
        "jul" => Some(7),
        "aug" => Some(8),
        "sep" => Some(9),
        "oct" => Some(10),
        "nov" => Some(11),
        "dec" => Some(12),
        _ => None,
    }
}

/// Días desde 1970-01-01 (fórmula de días civiles de Hinnant; feeds post-epoch).
fn dias(y: i64, m: u32, d: u32) -> Option<i64> {
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let y = y - i64::from(m <= 2);
    let m = (m as i64 + 9) % 12;
    let dia = (153 * m + 2) / 5 + (d as i64 - 1);
    let anio = y * 365 + y / 4 - y / 100 + y / 400;
    Some(anio + dia - 719_468)
}

/// Tamaño en bytes: número plano o «1.2 GiB»/«700 MB» (×1024, como significan los trackers).
pub(crate) fn tamaño(texto: &str) -> Option<u64> {
    let t = texto.trim();
    if let Ok(n) = t.parse::<u64>() {
        return Some(n);
    }
    let at = t.find(|c: char| c.is_ascii_alphabetic())?;
    let n: f64 = t[..at].trim().replace(',', ".").parse().ok()?;
    let power = match t[at..].to_ascii_lowercase().as_str() {
        "b" | "bytes" => 0,
        "k" | "kb" | "kib" => 1,
        "m" | "mb" | "mib" => 2,
        "g" | "gb" | "gib" => 3,
        "t" | "tb" | "tib" => 4,
        _ => return None,
    };
    (n.is_finite() && n >= 0.0).then(|| (n * 1024f64.powi(power)) as u64)
}

/// Extrae el primer `magnet:?…` de un texto (ya con entidades XML decodificadas).
pub(crate) fn magnet_en_texto(texto: &str) -> Option<String> {
    let inicio = texto.find("magnet:?")?;
    let bytes = texto.as_bytes();
    let mut fin = inicio + "magnet:?".len();
    while fin < bytes.len()
        && !(bytes[fin].is_ascii_whitespace()
            || bytes[fin] == b'"'
            || bytes[fin] == b'\''
            || bytes[fin] == b'<'
            || bytes[fin] == b'>')
    {
        fin += 1;
    }
    Some(texto[inicio..fin].to_owned())
}

/// Lee un `u64` desde JSON aceptando tanto número entero como cadena numérica.
pub(crate) fn json_u64(valor: &serde_json::Value) -> Option<u64> {
    valor
        .as_u64()
        .or_else(|| valor.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
}

/// ¿Están en `pajar` todas las `palabras`, que vienen de [`crate::rank::palabras_clave`]? Vale dentro de otra
/// («ubuntu» en «kubuntu») y en singular o plural; las de una o dos letras, solo enteras.
pub(crate) fn contiene_todos(pajar: &str, palabras: &[String]) -> bool {
    if palabras.is_empty() {
        return true;
    }
    let bajo = crate::rank::plegar(pajar).to_lowercase();
    palabras.iter().all(|p| {
        if p.len() < 3 {
            return bajo
                .split(|c: char| !c.is_alphanumeric())
                .any(|trozo| trozo == p);
        }
        let raiz = p.strip_suffix('s').filter(|r| r.len() > 3).unwrap_or(p);
        bajo.contains(raiz)
    })
}

/// Las primeras palabras de `texto` que caben en `letras`, para los buscadores que rechazan una pregunta
/// larga.
pub(crate) fn recortado(texto: &str, letras: usize) -> &str {
    let texto = texto.trim();
    match texto.char_indices().nth(letras) {
        None => texto,
        Some((tope, _)) => {
            let hasta = texto[..tope].rfind(char::is_whitespace).unwrap_or(tope);
            texto[..hasta].trim_end()
        }
    }
}

/// Texto de un campo JSON, recortado; vacío cuenta como ausente.
pub(crate) fn texto_json(valor: &serde_json::Value) -> Option<&str> {
    valor.as_str().map(str::trim).filter(|s| !s.is_empty())
}

/// Resultado con lo que se saca del título; lo demás queda sin dato para que lo ponga su fuente.
pub(crate) fn resultado(source: SourceKind, category: Category, title: String) -> SearchHit {
    SearchHit {
        quality: Some(parse_quality(&title)),
        idioma: crate::idioma::detectar(&title),
        title,
        source,
        category,
        category_code: None,
        infohash: None,
        magnet: None,
        torrent_url: None,
        descarga_directa: None,
        trackers: vec![],
        size: None,
        seeders: None,
        leechers: None,
        file_count: None,
        grabs: None,
        added: None,
        imdb_id: None,
        sha256s: vec![],
        source_url: None,
        private: false,
        trusted: None,
        tambien_en: vec![],
        video: None,
        procedencia: Default::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn una_pregunta_larga_se_corta_por_una_palabra() {
        assert_eq!(recortado("  metrópolis 1927 ", 40), "metrópolis 1927");
        assert_eq!(recortado("metrópolis restaurada", 12), "metrópolis");
        assert_eq!(recortado("ñandúñandú", 4), "ñand");
    }

    #[test]
    fn los_catalogos_se_filtran_sin_tildes_y_con_las_letras_sueltas_enteras() {
        let lleva = |titulo: &str, consulta: &str| {
            contiene_todos(titulo, &crate::rank::palabras_clave(consulta))
        };
        assert!(lleva("Kubuntu 26.04", "ubuntu"));
        assert!(lleva("Metropolis 1927", "METRÓPOLIS"));
        assert!(lleva("R 4.5 para Mac", "R"));
        assert!(!lleva("Fedora Workstation", "R"));
        assert!(lleva("cualquier cosa", ""));
    }
}
