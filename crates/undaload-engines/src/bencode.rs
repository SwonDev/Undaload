//! Lectura de bencode (con profundidad acotada) y reescritura de los rastreadores de un `.torrent`
//! sin tocar el diccionario `info`, que es lo que da el infohash.

use std::collections::BTreeMap;

use crate::Result;

pub(crate) enum BVal<'a> {
    Int(i64),
    Bytes(&'a [u8]),
    List(Vec<BVal<'a>>),
    Dict(Vec<(&'a [u8], BVal<'a>)>),
}

impl<'a> BVal<'a> {
    pub(crate) fn dict_get(&self, clave: &[u8]) -> Option<&BVal<'a>> {
        let Self::Dict(pares) = self else {
            return None;
        };
        pares.iter().find(|(k, _)| *k == clave).map(|(_, v)| v)
    }

    pub(crate) fn as_str(&self) -> Option<&'a str> {
        let Self::Bytes(b) = self else {
            return None;
        };
        std::str::from_utf8(b).ok()
    }

    pub(crate) fn as_bytes(&self) -> Option<&'a [u8]> {
        let Self::Bytes(b) = self else {
            return None;
        };
        Some(b)
    }

    pub(crate) fn dict_entries(&self) -> Option<&[(&'a [u8], BVal<'a>)]> {
        let Self::Dict(pares) = self else {
            return None;
        };
        Some(pares)
    }

    pub(crate) fn as_u64(&self) -> Option<u64> {
        let Self::Int(n) = self else {
            return None;
        };
        u64::try_from(*n).ok()
    }

    pub(crate) fn as_list(&self) -> Option<&[BVal<'a>]> {
        let Self::List(items) = self else {
            return None;
        };
        Some(items)
    }
}

pub(crate) fn parsear_bencode<'a>(
    datos: &'a [u8],
    pos: &mut usize,
    prof: usize,
) -> Result<BVal<'a>> {
    if prof > 64 {
        return Err("bencode demasiado profundo".into());
    }
    let Some(&b) = datos.get(*pos) else {
        return Err("bencode truncado".into());
    };
    match b {
        b'i' => {
            *pos += 1;
            let ini = *pos;
            while *pos < datos.len() && datos[*pos] != b'e' {
                *pos += 1;
            }
            if *pos >= datos.len() {
                return Err("entero bencode sin cierre".into());
            }
            let s = std::str::from_utf8(&datos[ini..*pos])?;
            let n: i64 = s.parse()?;
            *pos += 1;
            Ok(BVal::Int(n))
        }
        b'l' => {
            *pos += 1;
            let mut items = Vec::new();
            while datos.get(*pos) != Some(&b'e') {
                items.push(parsear_bencode(datos, pos, prof + 1)?);
            }
            *pos += 1;
            Ok(BVal::List(items))
        }
        b'd' => {
            *pos += 1;
            let mut pares = Vec::new();
            while datos.get(*pos) != Some(&b'e') {
                let BVal::Bytes(clave) = parsear_bencode(datos, pos, prof + 1)? else {
                    return Err("clave de diccionario bencode no es cadena".into());
                };
                let valor = parsear_bencode(datos, pos, prof + 1)?;
                pares.push((clave, valor));
            }
            *pos += 1;
            Ok(BVal::Dict(pares))
        }
        b'0'..=b'9' => {
            let ini = *pos;
            while *pos < datos.len() && datos[*pos].is_ascii_digit() {
                *pos += 1;
            }
            if datos.get(*pos) != Some(&b':') {
                return Err("cadena bencode sin ':'".into());
            }
            let len: usize = std::str::from_utf8(&datos[ini..*pos])?.parse()?;
            *pos += 1;
            let fin = pos.checked_add(len).ok_or("longitud bencode desbordada")?;
            if fin > datos.len() {
                return Err("cadena bencode truncada".into());
            }
            let slice = &datos[*pos..fin];
            *pos = fin;
            Ok(BVal::Bytes(slice))
        }
        otro => Err(format!("byte bencode inesperado: {otro}").into()),
    }
}

/// Valor raíz de un documento bencode.
pub(crate) fn leer(datos: &[u8]) -> Result<BVal<'_>> {
    parsear_bencode(datos, &mut 0, 0)
}

/// ¿Es privado el torrent? Ante un `.torrent` ilegible se contesta que sí: es la respuesta que no
/// enseña nada a nadie.
pub(crate) fn es_privado(torrent: &[u8]) -> bool {
    let Ok(raiz) = leer(torrent) else {
        return true;
    };
    match raiz.dict_get(b"info") {
        Some(info) => info
            .dict_get(b"private")
            .is_some_and(|v| v.as_u64() != Some(0)),
        None => true,
    }
}

/// Rastreadores que anuncia un `.torrent`, sin repetir y en su orden.
pub(crate) fn rastreadores(torrent: &[u8]) -> Result<Vec<String>> {
    let raiz = leer(torrent)?;
    let niveles = raiz
        .dict_get(b"announce-list")
        .and_then(BVal::as_list)
        .unwrap_or_default();
    let mut lista: Vec<String> = Vec::new();
    for valor in raiz
        .dict_get(b"announce")
        .into_iter()
        .chain(niveles.iter().filter_map(BVal::as_list).flatten())
    {
        if let Some(url) = valor.as_str()
            && !url.is_empty()
            && !lista.iter().any(|x| x == url)
        {
            lista.push(url.to_string());
        }
    }
    Ok(lista)
}

fn cadena(salida: &mut Vec<u8>, texto: &[u8]) {
    salida.extend_from_slice(format!("{}:", texto.len()).as_bytes());
    salida.extend_from_slice(texto);
}

/// El mismo `.torrent` anunciando exactamente `lista`. Las demás claves, `info` incluida, se copian
/// byte a byte.
pub(crate) fn con_rastreadores(torrent: &[u8], lista: &[String]) -> Result<Vec<u8>> {
    if torrent.first() != Some(&b'd') {
        return Err("el .torrent no es un diccionario".into());
    }
    let mut pos = 1;
    let mut claves: BTreeMap<&[u8], Vec<u8>> = BTreeMap::new();
    while torrent.get(pos) != Some(&b'e') {
        let BVal::Bytes(clave) = parsear_bencode(torrent, &mut pos, 1)? else {
            return Err("clave de diccionario bencode no es cadena".into());
        };
        let desde = pos;
        parsear_bencode(torrent, &mut pos, 1)?;
        claves.insert(clave, torrent[desde..pos].to_vec());
    }
    claves.remove(b"announce".as_slice());
    claves.remove(b"announce-list".as_slice());
    if let Some(primero) = lista.first() {
        let mut anuncio = Vec::new();
        cadena(&mut anuncio, primero.as_bytes());
        claves.insert(b"announce", anuncio);
        let mut niveles = vec![b'l'];
        for url in lista {
            niveles.push(b'l');
            cadena(&mut niveles, url.as_bytes());
            niveles.push(b'e');
        }
        niveles.push(b'e');
        claves.insert(b"announce-list", niveles);
    }
    let mut salida = vec![b'd'];
    for (clave, valor) in claves {
        cadena(&mut salida, clave);
        salida.extend_from_slice(&valor);
    }
    salida.push(b'e');
    Ok(salida)
}

#[cfg(test)]
mod tests {
    use super::*;

    const INFO: &str =
        "d6:lengthi4e4:name7:archivo12:piece lengthi16384e6:pieces20:aaaaaaaaaaaaaaaaaaaae";

    fn infohash(torrent: &[u8]) -> String {
        librqbit::torrent_from_bytes(torrent)
            .expect("torrent")
            .info_hash
            .as_string()
    }

    #[test]
    fn cambiar_rastreadores_no_cambia_el_infohash() {
        let original = format!("d7:comment4:hola4:info{INFO}e").into_bytes();
        let lista = vec![
            "udp://a.example:80/announce".to_string(),
            "https://b.example/announce".to_string(),
        ];
        let nuevo = con_rastreadores(&original, &lista).expect("reescribir");
        assert_eq!(infohash(&nuevo), infohash(&original));
        assert_eq!(rastreadores(&nuevo).expect("leer"), lista);
        assert!(nuevo.windows(12).any(|v| v == b"7:comment4:h"));
        let limpio = con_rastreadores(&nuevo, &[]).expect("quitar");
        assert_eq!(limpio, original);
    }

    #[test]
    fn lo_privado_o_ilegible_cuenta_como_privado() {
        let privado = format!("d4:infod7:privatei1e{}e", &INFO[1..]).into_bytes();
        assert!(es_privado(&privado));
        assert!(es_privado(b"basura"));
        assert!(!es_privado(format!("d4:info{INFO}e").as_bytes()));
    }
}
