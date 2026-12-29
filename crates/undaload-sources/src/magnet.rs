//! Trackers por defecto y construcción/parseo de magnets (capa 10 de anti-bloqueo).
//!
//! La lista de 11 trackers públicos (7 UDP + 4 HTTP/HTTPS) replica la de torlink
//! (`src/sources/magnet.ts` v1.13.0): los endpoints HTTP(S) existen «where UDP is blocked or
//! mangled» (salidas de VPN, NATs estrictos). Un torrent con su propia announce list manda; los
//! defaults son sólo fallback y un torrent privado (BEP-27) no recibe fallback.

use std::borrow::Cow;

use crate::hash::InfoHash;

/// Trackers públicos de fallback (7 UDP + 4 HTTP/HTTPS). Los de torlink, menos tres cuyo nombre ya no existe:
/// en su sitio, tres que contestaban el 27-12-2026.
pub const DEFAULT_TRACKERS: [&str; 11] = [
    "udp://tracker.opentrackr.org:1337/announce",
    "udp://open.demonii.com:1337/announce",
    "udp://explodie.org:6969/announce",
    "udp://tracker.torrent.eu.org:451/announce",
    "udp://exodus.desync.com:6969/announce",
    "udp://open.stealth.si:80/announce",
    "udp://tracker.dler.org:6969/announce",
    "http://tracker.opentrackr.org:1337/announce",
    "https://track3r.site:443/announce",
    "http://tracker.dler.org:6969/announce",
    "https://tracker.aburaya.live:443/announce",
];

/// Magnet ya parseado (campos que interesan a la búsqueda).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedMagnet {
    /// El del `xt=urn:btih:` o, si el magnet es solo v2, el recortado de `xt=urn:btmh:`.
    pub infohash: Option<InfoHash>,
    /// Nombre (`dn=`), decodificado.
    pub name: Option<String>,
    /// Trackers (`tr=`), decodificados y en orden.
    pub trackers: Vec<String>,
    /// Webseeds (`ws=`), decodificados.
    pub webseeds: Vec<String>,
    /// Tamaño en bytes (`xl=`), si viene.
    pub size: Option<u64>,
}

/// Un magnet que pasó por otra dirección trae su interrogación escrita como `%3F`, y a veces todo él codificado: se le
/// devuelve la suya. Los demás salen como entran.
#[must_use]
pub fn con_su_interrogacion(magnet: &str) -> Cow<'_, str> {
    const ESCRITA: &str = "magnet:%3f";
    let Some((_, resto)) = magnet
        .split_at_checked(ESCRITA.len())
        .filter(|(principio, _)| principio.eq_ignore_ascii_case(ESCRITA))
    else {
        return Cow::Borrowed(magnet);
    };
    if resto.contains('=') {
        return Cow::Owned(format!("magnet:?{resto}"));
    }
    // Un nombre con espacios lo partiría en dos.
    Cow::Owned(format!(
        "magnet:?{}",
        decodificar(resto).replace(' ', "%20")
    ))
}

/// Parsea un `magnet:?…` en sus campos útiles. Con infohash v1 y v2 manda el v1.
pub fn parse_magnet(magnet: &str) -> Option<ParsedMagnet> {
    let mut infohash = None;
    let mut infohash_v2 = None;
    let mut name = None;
    let mut trackers = Vec::new();
    let mut webseeds = Vec::new();
    let mut size = None;
    let magnet = con_su_interrogacion(magnet);
    let query = magnet.split_once(':')?.1.trim_start_matches('?');
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=')?;
        match key {
            "xt" => {
                if let Some(hash) = value.strip_prefix("urn:btih:")
                    && infohash.is_none()
                {
                    infohash = InfoHash::parse(hash);
                } else if let Some(hash) = value.strip_prefix("urn:btmh:1220")
                    && hash.len() == 64
                {
                    infohash_v2 = InfoHash::parse(hash);
                }
            }
            "dn" => name = decode_component(value).nonempty(),
            "tr" => {
                let tracker = decode_component(value);
                if !tracker.is_empty() && !trackers.contains(&tracker) {
                    trackers.push(tracker);
                }
            }
            "ws" => webseeds.push(decode_component(value)),
            "xl" => size = value.parse::<u64>().ok(),
            _ => {}
        }
    }
    Some(ParsedMagnet {
        infohash: infohash.or(infohash_v2),
        name,
        trackers,
        webseeds,
        size,
    })
}

/// ¿Van todos por I2P? Entonces no se le pone ninguno de fuera: con uno solo constaría en él, y en la DHT, la dirección de
/// verdad. Sin ninguno, no.
#[must_use]
pub fn solo_i2p<'a>(rastreadores: impl IntoIterator<Item = &'a String>) -> bool {
    let mut todos = rastreadores
        .into_iter()
        .map(|t| t.trim())
        .filter(|t| !t.is_empty())
        .peekable();
    todos.peek().is_some()
        && todos.all(|t| {
            reqwest::Url::parse(t).is_ok_and(|u| {
                let sitio = u.host_str().unwrap_or_default().trim_end_matches('.');
                sitio.to_ascii_lowercase().ends_with(".i2p")
            })
        })
}

/// Construye `magnet:?xt=urn:btih:…&dn=…&tr=…` con los trackers propios primero y los 11
/// públicos de fallback al final (duplicados descartados), como `buildMagnet` de torlink. A uno que
/// va solo por I2P no se le ponen.
pub fn build_magnet(infohash: &InfoHash, name: &str, extra: &[String]) -> String {
    let mut out = format!(
        "magnet:?xt=urn:btih:{}&dn={}",
        infohash.to_hex(),
        encode_component(name)
    );
    let de_todos: &[&str] = if solo_i2p(extra) {
        &[]
    } else {
        &DEFAULT_TRACKERS
    };
    let mut seen = Vec::new();
    for tracker in extra
        .iter()
        .map(String::as_str)
        .chain(de_todos.iter().copied())
    {
        let tracker = tracker.trim();
        if tracker.is_empty() || seen.iter().any(|existing| existing == tracker) {
            continue;
        }
        seen.push(tracker.to_owned());
        out.push_str("&tr=");
        out.push_str(&encode_component(tracker));
    }
    out
}

/// El mismo magnet con los rastreadores de `extra` que aún no lleve.
pub fn add_trackers(magnet: &str, extra: &[String]) -> String {
    let mut lleva = parse_magnet(magnet).map(|m| m.trackers).unwrap_or_default();
    let mut salida = magnet.to_owned();
    for tracker in extra {
        if !tracker.is_empty() && !lleva.contains(tracker) {
            lleva.push(tracker.clone());
            salida.push_str("&tr=");
            salida.push_str(&encode_component(tracker));
        }
    }
    salida
}

/// Une dos listas de trackers por infohash: `base` primero, sólo los no duplicados de `extra`.
pub fn merge_trackers(base: &[String], extra: &[String]) -> Vec<String> {
    let mut merged = base.to_vec();
    for tracker in extra {
        if !merged.iter().any(|existing| existing == tracker) {
            merged.push(tracker.clone());
        }
    }
    merged
}

/// Percent-encoding RFC 3986 (como `encodeURIComponent` para los caracteres que usan los magnets).
pub fn encode_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(*byte as char)
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

/// Deshace los `%20` de un texto. Lo que no es un código bien puesto se queda como está.
pub fn sin_porcentajes(value: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(value.len());
    let mut resto = value.as_bytes();
    let cifra = |b: &u8| char::from(*b).to_digit(16);
    while let [primero, cola @ ..] = resto {
        if let (b'%', [a, b, despues @ ..]) = (primero, cola)
            && let (Some(a), Some(b)) = (cifra(a), cifra(b))
        {
            out.push((a * 16 + b) as u8);
            resto = despues;
        } else {
            out.push(*primero);
            resto = cola;
        }
    }
    out
}

/// Lo mismo, como texto: lo que no lo es se cambia por `\u{fffd}`.
pub fn decodificar(value: &str) -> String {
    String::from_utf8_lossy(&sin_porcentajes(value)).into_owned()
}

/// Percent-decoding (acepta `%XX` y `+` como espacio, como hacen algunos magnets).
pub fn decode_component(value: &str) -> String {
    decodificar(&value.replace('+', " "))
}

trait NonEmpty {
    fn nonempty(self) -> Option<String>;
}

impl NonEmpty for Option<String> {
    fn nonempty(self) -> Option<String> {
        self.filter(|value| !value.is_empty())
    }
}

impl NonEmpty for String {
    fn nonempty(self) -> Option<String> {
        if self.is_empty() { None } else { Some(self) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_magnet_con_trackers_y_tamano() {
        let magnet = "magnet:?xt=urn:btih:7MQKREFLWT6YWI7ZNTB434YSGIXXTORD&dn=One%20Piece&tr=udp%3A%2F%2Ftracker.opentrackr.org%3A1337%2Fannounce&xl=382937687";
        let parsed = parse_magnet(magnet).unwrap();
        assert_eq!(
            parsed.infohash.unwrap().to_hex(),
            InfoHash::from_base32("7MQKREFLWT6YWI7ZNTB434YSGIXXTORD")
                .unwrap()
                .to_hex()
        );
        assert_eq!(parsed.name.as_deref(), Some("One Piece"));
        assert_eq!(parsed.trackers.len(), 1);
        assert_eq!(parsed.size, Some(382937687));
    }

    #[test]
    fn un_magnet_con_la_interrogacion_codificada_se_entiende() {
        const HASH: &str = "e95cf622350c38a620c6df933182242bc935208f";
        for magnet in [
            format!("magnet:%3Fxt=urn:btih:{HASH}&dn=Un%20faro"),
            format!("MAGNET:%3fxt=urn:btih:{HASH}&dn=Un%20faro"),
            // Codificado entero.
            format!("magnet:%3Fxt%3Durn%3Abtih%3A{HASH}%26dn%3DUn%2520faro"),
        ] {
            let leido = parse_magnet(&magnet).unwrap();
            assert_eq!(leido.infohash.unwrap().to_hex(), HASH, "{magnet}");
            assert_eq!(leido.name.as_deref(), Some("Un faro"), "{magnet}");
        }
        for igual in ["magnet:?xt=urn:btih:a", "magnet:", "https://a.example/%3F"] {
            assert_eq!(con_su_interrogacion(igual), igual);
        }
    }

    #[test]
    fn parse_magnet_doble_xt_y_btih_first() {
        // OpenFace/swarm traen btmh (v2) + btih (v1); el infohash sale del btih.
        let magnet = "magnet:?xt=urn:btmh:12206f5f229a29de83d520311e270f51393b628e568d53c0f462546411e92a3a7569&xt=urn:btih:e95cf622350c38a620c6df933182242bc935208f&dn=repo";
        let parsed = parse_magnet(magnet).unwrap();
        assert_eq!(
            parsed.infohash.unwrap().to_hex(),
            "e95cf622350c38a620c6df933182242bc935208f"
        );
        assert_eq!(parsed.name.as_deref(), Some("repo"));
    }

    #[test]
    fn un_magnet_solo_v2_tambien_tiene_infohash() {
        let magnet = "magnet:?xt=urn:btmh:12206f5f229a29de83d520311e270f51393b628e568d53c0f462546411e92a3a7569&dn=repo";
        assert_eq!(
            parse_magnet(magnet).unwrap().infohash.unwrap().to_hex(),
            "6f5f229a29de83d520311e270f51393b628e568d"
        );
        let cortado = &magnet[..60];
        assert_eq!(parse_magnet(cortado).unwrap().infohash, None);
    }

    #[test]
    fn build_magnet_orden_extra_primero_y_dedup() {
        let hash = InfoHash::from_hex("536a1a49b03b7c2cd3310bcf9dc1307ac8e32c8c").unwrap();
        let magnet = build_magnet(
            &hash,
            "The Witch",
            &["udp://mi.tracker:1/announce".to_owned()],
        );
        assert!(magnet.starts_with(
            "magnet:?xt=urn:btih:536a1a49b03b7c2cd3310bcf9dc1307ac8e32c8c&dn=The%20Witch"
        ));
        // 1 propio + 11 fallback = 12 tr=
        assert_eq!(magnet.matches("&tr=").count(), 12);
        // El propio va primero.
        assert!(magnet.find("mi.tracker").unwrap() < magnet.find("opentrackr").unwrap());
        // Duplicado: el propio repetido en extra no duplica.
        let dup = build_magnet(
            &hash,
            "x",
            &[
                DEFAULT_TRACKERS[0].to_owned(),
                DEFAULT_TRACKERS[0].to_owned(),
            ],
        );
        assert_eq!(dup.matches("&tr=").count(), 11);
    }

    #[test]
    fn merge_por_infohash_sin_duplicados() {
        let a = vec!["udp://a:1/announce".to_owned()];
        let b = vec![
            "udp://a:1/announce".to_owned(),
            "udp://b:2/announce".to_owned(),
        ];
        assert_eq!(
            merge_trackers(&a, &b),
            vec!["udp://a:1/announce", "udp://b:2/announce"]
        );
    }

    #[test]
    fn un_rastreador_no_se_pone_dos_veces() {
        let magnet = "magnet:?xt=urn:btih:e95cf622350c38a620c6df933182242bc935208f&tr=udp%3A%2F%2Funo.org%3A1";
        let extra =
            ["udp://uno.org:1", "udp://dos.org:2", "", "udp://dos.org:2"].map(str::to_owned);
        let lleva = parse_magnet(&add_trackers(magnet, &extra))
            .unwrap()
            .trackers;
        assert_eq!(lleva, ["udp://uno.org:1", "udp://dos.org:2"]);
    }

    #[test]
    fn al_enlace_de_uno_que_va_solo_por_i2p_no_se_le_ponen_los_de_todos() {
        let hash = InfoHash::from_hex("e95cf622350c38a620c6df933182242bc935208f").unwrap();
        let de = |l: &[&str]| {
            let suyos: Vec<String> = l.iter().map(|t| (*t).to_owned()).collect();
            parse_magnet(&build_magnet(&hash, "Obra", &suyos))
                .unwrap()
                .trackers
        };
        assert_eq!(de(&["http://uno.i2p/a", ""]), ["http://uno.i2p/a"]);
        assert_eq!(de(&[]).len(), DEFAULT_TRACKERS.len());
        assert_eq!(
            de(&["http://uno.i2p.ejemplo.org/a"]).len(),
            1 + DEFAULT_TRACKERS.len()
        );
        assert_eq!(
            de(&["http://uno.i2p/a", "udp://t.ejemplo.org:1"]).len(),
            2 + DEFAULT_TRACKERS.len()
        );
    }
}
