//! Listas HLS con variables (`EXT-X-DEFINE`): direcciones a medias, como `{$servidor}/v.m3u8`, que se completan con lo
//! que dice la propia lista, la principal o la dirección con la que se pidió. Ni `yt-dlp` ni ffmpeg saben: se resuelven
//! aquí y se les dan hechas.
//!
//! Se siguen las reglas de la norma (RFC 8216 bis): lo que no está definido es un error, no un hueco.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use base64::Engine as _;
use reqwest::Url;

use super::*;

/// Lo que mide como mucho una lista, y lo que puede llegar a medir con sus variables puestas.
pub(super) const MAX_LISTA: usize = 4 * 1024 * 1024;
/// Lo que cabe en la orden que se le da a ffmpeg.
const MAX_EN_LA_ORDEN: usize = 600 * 1024;
const MAX_VARIABLES: usize = 100;
/// Calidades y pistas de una misma lista.
const MAX_PISTAS: usize = 60;
const A_LA_VEZ: usize = 6;
const MAX_SALTOS: usize = 5;
const DEFINE: &str = "#EXT-X-DEFINE:";
/// Lo que va delante de una dirección en una etiqueta.
const LLEVA: &str = "URI=\"";
const MAL_ESCRITA: &str = "La lista de ese vídeo tiene errores y no se puede leer";
const EN_DIRECTO: &str =
    "Ese directo cambia de dirección mientras se emite, y Undaload no puede seguirlo";

pub(super) type Variables = BTreeMap<String, String>;

/// Una lista sin variables ni direcciones a medias.
#[derive(Debug)]
pub(super) struct Resuelta {
    pub(super) texto: String,
    /// Las que ha definido, para las listas que cuelgan de ella.
    pub(super) variables: Variables,
    /// Cómo venía escrita cada dirección y cuál es.
    direcciones: Vec<(String, String)>,
}

impl Resuelta {
    /// Ya no le van a salir más trozos.
    fn entera(&self) -> bool {
        self.texto.contains("#EXT-X-ENDLIST")
    }

    /// Es de trozos, y no de calidades.
    pub(super) fn de_trozos(&self) -> bool {
        self.texto.contains("#EXTINF")
    }
}

/// Lo que hay que abrir para ver una lista con variables.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct PorAbrir {
    pub imagen: String,
    /// Si va aparte.
    pub sonido: Option<String>,
}

/// Con qué empieza la dirección de una lista que va escrita en la propia dirección.
const ESCRITA: &str = "data:application/vnd.apple.mpegurl;base64,";

impl PorAbrir {
    /// ffmpeg no se da cuenta de que una lista escrita en la dirección es una lista.
    pub fn hay_que_decirlo(direccion: &str) -> bool {
        direccion.starts_with(ESCRITA)
    }
}

/// Cambia cada `{$nombre}` por su valor.
fn poner(texto: &str, variables: &Variables) -> Option<String> {
    let mut hecho = String::with_capacity(texto.len());
    let mut resto = texto;
    while let Some((antes, detras)) = resto.split_once("{$") {
        let (nombre, sigue) = detras.split_once('}')?;
        hecho.push_str(antes);
        hecho.push_str(variables.get(nombre)?);
        resto = sigue;
    }
    hecho.push_str(resto);
    Some(hecho)
}

/// Los atributos de una etiqueta, sin comillas: `A=1,B="x,y"`.
pub(super) fn atributos(texto: &str) -> Vec<(&str, &str)> {
    let mut hay = Vec::new();
    let mut resto = texto;
    while let Some((nombre, valor)) = resto.split_once('=') {
        let (valor, sigue) = match valor.strip_prefix('"') {
            Some(dentro) => {
                let Some((valor, sigue)) = dentro.split_once('"') else {
                    break;
                };
                (valor, sigue.strip_prefix(',').unwrap_or(sigue))
            }
            None => valor.split_once(',').unwrap_or((valor, "")),
        };
        hay.push((nombre.trim(), valor.trim()));
        resto = sigue;
    }
    hay
}

pub(super) fn atributo<'a>(hay: &[(&str, &'a str)], cual: &str) -> Option<&'a str> {
    hay.iter().find(|(n, _)| *n == cual).map(|(_, v)| *v)
}

/// Una variable: la que dice la lista, la que hereda de la principal o la que viene en su dirección.
fn definir(
    dice: &str,
    donde: &Url,
    principal: &Variables,
    suyas: &Variables,
) -> Option<(String, String)> {
    let hay = atributos(dice);
    let (nombre, valor) = if let Some(nombre) = atributo(&hay, "NAME") {
        (nombre, poner(atributo(&hay, "VALUE")?, suyas)?)
    } else if let Some(nombre) = atributo(&hay, "IMPORT") {
        (nombre, principal.get(nombre)?.clone())
    } else {
        let nombre = atributo(&hay, "QUERYPARAM")?;
        let (_, valor) = donde.query_pairs().find(|(n, _)| n == nombre)?;
        (nombre, valor.into_owned())
    };
    let vale = !nombre.is_empty()
        && nombre
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        && !valor.contains(|c: char| c.is_control());
    vale.then(|| (nombre.to_owned(), valor))
}

/// La dirección entera de la que se nombra en una lista. Ninguna, si lleva a este Mac o a algo que no sea la web: ni
/// `yt-dlp` ni ffmpeg tienen por qué verla.
fn entera(nombrada: &str, donde: &Url) -> Option<String> {
    let suya = donde.join(nombrada).ok()?;
    // `skd` y `urn` nombran la clave de lo cifrado: no se abren, y quien lo baja dice que lo está.
    matches!(suya.scheme(), "http" | "https" | "data" | "skd" | "urn").then(|| suya.into())
}

/// Las líneas de una lista, partidas por donde las parte ffmpeg: también en un retorno de carro suelto y en un cero. Si
/// aquí se vieran como una sola, lo que va detrás se le daría sin haberlo mirado. Las vacías no dicen nada.
pub(super) fn lineas(texto: &str) -> impl Iterator<Item = &str> {
    texto
        .split(['\n', '\r', '\0'])
        .map(str::trim)
        .filter(|l| !l.is_empty())
}

/// La dirección que lleva una etiqueta se reconoce y es una sola, la lea quien la lea: de dos, ffmpeg se queda con la
/// última, y admite una sin comillas. Lo que vaya dentro de unas comillas es parte de su valor y no cuenta.
fn se_ve_su_direccion(etiqueta: &str) -> bool {
    let Some((nombre, _)) = etiqueta.split_once(':') else {
        return true;
    };
    let suya = etiqueta.find(LLEVA);
    [true, false].into_iter().all(|como_ffmpeg| {
        let mut suyas = direcciones(etiqueta, nombre.len() + 1, como_ffmpeg).into_iter();
        match (suyas.next(), suyas.next()) {
            (None, _) => true,
            (una, None) => una == suya,
            _ => false,
        }
    })
}

/// Dónde empieza cada atributo que se llama `URI`. ffmpeg entiende `\"` como una comilla de dentro y acaba un valor
/// suelto en un espacio; `yt-dlp`, no.
fn direcciones(etiqueta: &str, desde: usize, como_ffmpeg: bool) -> Vec<usize> {
    let letras = etiqueta.as_bytes();
    let hueco = |b: u8| b == b',' || b.is_ascii_whitespace() || b == 0x0b;
    let mut hay = Vec::new();
    let mut aqui = desde;
    loop {
        while letras.get(aqui).is_some_and(|b| hueco(*b)) {
            aqui += 1;
        }
        let Some(mide) = letras
            .get(aqui..)
            .and_then(|r| r.iter().position(|b| *b == b'='))
        else {
            return hay;
        };
        if &letras[aqui..aqui + mide] == b"URI" {
            hay.push(aqui);
        }
        aqui += mide + 1;
        if letras.get(aqui) == Some(&b'"') {
            aqui += 1;
            while letras.get(aqui).is_some_and(|b| *b != b'"') {
                aqui += if como_ffmpeg && letras[aqui] == b'\\' {
                    2
                } else {
                    1
                };
            }
            aqui += 1;
        } else {
            while letras
                .get(aqui)
                .is_some_and(|b| *b != b',' && !(como_ffmpeg && hueco(*b)))
            {
                aqui += 1;
            }
        }
    }
}

/// Define alguna. Si no, no hay nada que hacerle.
fn las_lleva(texto: &str) -> bool {
    texto.contains(DEFINE)
}

/// Resuelve una lista que está en `donde`, si está bien escrita.
pub(super) fn resolver(texto: &str, donde: &Url, principal: &Variables) -> Option<Resuelta> {
    let mut r = Resuelta {
        texto: String::with_capacity(texto.len()),
        variables: Variables::new(),
        direcciones: Vec::new(),
    };
    for linea in lineas(texto) {
        if let Some(dice) = linea.strip_prefix(DEFINE) {
            let (nombre, valor) = definir(dice, donde, principal, &r.variables)?;
            let repetida = r.variables.insert(nombre, valor).is_some();
            if repetida || r.variables.len() > MAX_VARIABLES {
                return None;
            }
            continue;
        }
        let puesta = poner(linea, &r.variables)?;
        if puesta.is_empty() || puesta.starts_with('#') {
            if puesta.starts_with("#EXT") && !se_ve_su_direccion(&puesta) {
                return None;
            }
            match puesta.split_once(LLEVA) {
                Some((antes, detras)) if puesta.starts_with("#EXT") => {
                    let (nombrada, sigue) = detras.split_once('"')?;
                    let suya = entera(nombrada, donde)?;
                    let _ = writeln!(r.texto, "{antes}{LLEVA}{suya}\"{sigue}");
                    if let Some((_, cruda)) = linea.split_once(LLEVA) {
                        let cruda = cruda.split('"').next().unwrap_or_default();
                        r.direcciones.push((cruda.to_owned(), suya));
                    }
                }
                _ => {
                    let _ = writeln!(r.texto, "{puesta}");
                }
            }
        } else {
            let suya = entera(&puesta, donde)?;
            let _ = writeln!(r.texto, "{suya}");
            r.direcciones.push((linea.to_owned(), suya));
        }
        // Pocas letras pueden pedir muchas: una variable larga repetida en cada línea.
        if r.texto.len() > MAX_LISTA {
            return None;
        }
    }
    Some(r)
}

/// La mejor imagen de una lista de calidades, y su sonido si va aparte.
pub(super) fn la_mejor(principal: &Resuelta) -> Option<PorAbrir> {
    let mut lineas = principal.texto.lines();
    let mut mejor: Option<((bool, u64), &str, Option<&str>)> = None;
    while let Some(linea) = lineas.next() {
        let Some(dice) = linea.strip_prefix("#EXT-X-STREAM-INF:") else {
            continue;
        };
        let hay = atributos(dice);
        let suya = lineas.by_ref().find(|l| !l.starts_with('#'))?;
        let alto = atributo(&hay, "RESOLUTION")
            .and_then(|r| r.split_once('x')?.1.parse::<u32>().ok())
            .unwrap_or_default();
        let ritmo = atributo(&hay, "BANDWIDTH")
            .and_then(|b| b.parse().ok())
            .unwrap_or_default();
        // Para verla mientras llega, más de 1080 líneas solo tarda más.
        let vale = (alto <= 1_080, ritmo);
        if mejor.is_none_or(|(otra, ..)| vale > otra) {
            mejor = Some((vale, suya, atributo(&hay, "AUDIO")));
        }
    }
    let (_, imagen, grupo) = mejor?;
    let sonidos: Vec<_> = principal
        .texto
        .lines()
        .filter_map(|l| l.strip_prefix("#EXT-X-MEDIA:"))
        .map(atributos)
        .filter(|a| atributo(a, "TYPE") == Some("AUDIO") && atributo(a, "GROUP-ID") == grupo)
        .collect();
    let sonido = sonidos
        .iter()
        .find(|a| atributo(a, "DEFAULT") == Some("YES"))
        .or_else(|| sonidos.first())
        .filter(|_| grupo.is_some())
        .and_then(|a| atributo(a, "URI"));
    Some(PorAbrir {
        imagen: imagen.to_owned(),
        sonido: sonido.map(str::to_owned),
    })
}

/// Las pistas de una ficha de `yt-dlp` que salen de una lista HLS, con sus subtítulos.
fn pistas(datos: &mut Value) -> Vec<&mut Value> {
    let de_lista = |p: &Value| {
        p["protocol"]
            .as_str()
            .is_some_and(|p| p.starts_with("m3u8"))
            && p["url"].as_str().is_some_and(|u| u.len() < 16 * 1024)
    };
    let Some(datos) = datos.as_object_mut() else {
        return Vec::new();
    };
    let mut hay = Vec::new();
    for (clave, valor) in datos.iter_mut() {
        match (clave.as_str(), valor) {
            ("formats" | "requested_formats", Value::Array(v)) => hay.extend(v),
            ("subtitles", Value::Object(v)) => {
                hay.extend(v.values_mut().filter_map(Value::as_array_mut).flatten());
            }
            _ => {}
        }
    }
    hay.retain(|p| de_lista(p));
    hay
}

/// Pone en su sitio las direcciones que `yt-dlp` dejó a medias. Él une cada una a la de la lista antes de saber qué
/// vale la variable: se reconoce por cómo acaba.
fn completar(pista: &mut Value, principal: &Resuelta) {
    let Some(a_medias) = pista["url"].as_str().filter(|u| u.contains("{$")) else {
        return;
    };
    let suya = principal
        .direcciones
        .iter()
        .filter(|(cruda, _)| {
            let cruda = cruda.trim_start_matches(['.', '/']);
            cruda.contains("{$") && a_medias.ends_with(cruda)
        })
        .max_by_key(|(cruda, _)| cruda.len())
        .map(|(_, suya)| suya.clone());
    if let Some(suya) = suya {
        pista["url"] = suya.into();
    }
}

impl Videos {
    /// Una lista y desde dónde se ha dado. Los saltos se comprueban uno a uno, como la dirección que se pegó.
    pub(super) async fn leer_lista(
        &self,
        url: &str,
        pagina: Option<&str>,
    ) -> std::result::Result<(String, Url), Fallo> {
        let no_se_lee = || Fallo::definitivo("No se pudo leer la lista de ese vídeo");
        let mut donde = Url::parse(url).map_err(|_| no_se_lee())?;
        for _ in 0..MAX_SALTOS {
            self.comprobar_direccion(donde.as_str()).await?;
            let procedencia = pagina.map(|p| ("Referer".to_owned(), p.to_owned()));
            let pedido = Request::get(donde.as_str(), procedencia.into_iter().collect())
                .sin_cache()
                .with_max_response_bytes(MAX_LISTA);
            let dado = self.pedir_suelta(pedido).await;
            let dado = dado.map_err(|_| no_se_lee())?;
            match (dado.status, dado.header("location")) {
                (300..=399, Some(otra)) => donde = donde.join(otra).map_err(|_| no_se_lee())?,
                (200..=299, _) => return Ok((dado.body_text(), donde)),
                _ => break,
            }
        }
        Err(no_se_lee())
    }

    /// Resuelve las variables de las listas de una ficha de `yt-dlp`, para que las baje sin tener que entenderlas.
    ///
    /// # Errors
    /// Si la lista usa una variable que no define, o es un directo que las cambia sobre la marcha.
    pub(super) async fn sin_variables(
        &self,
        datos: &mut Value,
        url: &str,
    ) -> std::result::Result<(), Fallo> {
        let suelto = Manifiesto::leer(url).filter(Manifiesto::es_hls);
        let mut hay = pistas(datos);
        // De una página, solo si se ve que falta algo: así las demás no cuestan otra petición.
        let principal = match &suelto {
            Some(suelto) => Some(suelto.url.clone()),
            None => hay
                .iter()
                .find(|p| p["url"].as_str().is_some_and(|u| u.contains("{$")))
                .and_then(|p| p["manifest_url"].as_str().map(str::to_owned)),
        };
        let Some(principal) = principal else {
            return Ok(());
        };
        let pagina = suelto.and_then(|m| m.pagina);
        // Si no contesta, `yt-dlp` dirá por qué.
        let Ok((texto, donde)) = self.leer_lista(&principal, pagina.as_deref()).await else {
            return Ok(());
        };
        if !las_lleva(&texto) {
            return Ok(());
        }
        let mal = || Fallo::definitivo(MAL_ESCRITA);
        let principal = resolver(&texto, &donde, &Variables::new()).ok_or_else(mal)?;
        if principal.de_trozos() {
            if !principal.entera() {
                return Err(Fallo::definitivo(EN_DIRECTO));
            }
            for pista in hay {
                pista["hls_media_playlist_data"] = principal.texto.clone().into();
            }
            return Ok(());
        }
        for pista in &mut hay {
            completar(pista, &principal);
        }
        hay.truncate(MAX_PISTAS);
        for juntas in hay.chunks_mut(A_LA_VEZ) {
            let leer = juntas.iter().map(|p| {
                let suya = p["url"].as_str().unwrap_or_default().to_owned();
                let pagina = pagina.as_deref();
                async move { self.leer_lista(&suya, pagina).await }
            });
            let leidas = futures_util::future::join_all(leer).await;
            for (pista, leida) in juntas.iter_mut().zip(leidas) {
                let Ok((texto, donde)) = leida else { continue };
                if !las_lleva(&texto) {
                    continue;
                }
                let suya = resolver(&texto, &donde, &principal.variables).ok_or_else(mal)?;
                if !suya.entera() {
                    return Err(Fallo::definitivo(EN_DIRECTO));
                }
                pista["hls_media_playlist_data"] = suya.texto.into();
            }
        }
        Ok(())
    }

    /// Qué hay que abrir para ver esa lista, si lleva variables. Nada si no las lleva: se abre como está.
    ///
    /// # Errors
    /// Como [`Self::sin_variables`].
    pub(super) async fn por_abrir(
        &self,
        suelto: &Manifiesto,
    ) -> std::result::Result<Option<PorAbrir>, Fallo> {
        if !suelto.es_hls() {
            return Ok(None);
        }
        let pagina = suelto.pagina.as_deref();
        let Ok((texto, donde)) = self.leer_lista(&suelto.url, pagina).await else {
            return Ok(None);
        };
        if !las_lleva(&texto) {
            return Ok(None);
        }
        let mal = || Fallo::definitivo(MAL_ESCRITA);
        let principal = resolver(&texto, &donde, &Variables::new()).ok_or_else(mal)?;
        if principal.de_trozos() {
            return Ok(Some(PorAbrir {
                imagen: escrita(&principal)?,
                sonido: None,
            }));
        }
        let mejor = la_mejor(&principal).ok_or_else(mal)?;
        let heredan = &principal.variables;
        Ok(Some(PorAbrir {
            imagen: self.abrir_pista(mejor.imagen, pagina, heredan).await?,
            sonido: match mejor.sonido {
                Some(sonido) => Some(self.abrir_pista(sonido, pagina, heredan).await?),
                None => None,
            },
        }))
    }

    /// La dirección de una pista. Sin variables suyas se abre donde está: si es un directo, se sigue.
    async fn abrir_pista(
        &self,
        url: String,
        pagina: Option<&str>,
        heredan: &Variables,
    ) -> std::result::Result<String, Fallo> {
        let (texto, donde) = self.leer_lista(&url, pagina).await?;
        if !las_lleva(&texto) {
            return Ok(url);
        }
        let suya = resolver(&texto, &donde, heredan);
        escrita(&suya.ok_or_else(|| Fallo::definitivo(MAL_ESCRITA))?)
    }
}

/// Una lista entera, escrita en la propia dirección: así ffmpeg no tiene que poder abrir archivos.
fn escrita(lista: &Resuelta) -> std::result::Result<String, Fallo> {
    if !lista.entera() {
        return Err(Fallo::definitivo(EN_DIRECTO));
    }
    let codificada = base64::engine::general_purpose::STANDARD.encode(&lista.texto);
    if codificada.len() > MAX_EN_LA_ORDEN {
        return Err(Fallo::definitivo(
            "Ese vídeo es demasiado largo para verlo sin descargarlo",
        ));
    }
    Ok(format!("{ESCRITA}{codificada}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRINCIPAL: &str = "#EXTM3U\n\
        #EXT-X-DEFINE:NAME=\"cdn\",VALUE=\"https://b.example/x\"\n\
        #EXT-X-DEFINE:NAME=\"ruta\",VALUE=\"{$cdn}/es\"\n\
        #EXT-X-DEFINE:QUERYPARAM=\"pase\"\n\
        #EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",NAME=\"uno, dos\",DEFAULT=YES,URI=\"{$ruta}/a.m3u8?p={$pase}\"\n\
        #EXT-X-STREAM-INF:BANDWIDTH=900000,RESOLUTION=1280x720,CODECS=\"avc1,mp4a\",AUDIO=\"a\"\n\
        {$cdn}/720.m3u8?p={$pase}\n\
        #EXT-X-STREAM-INF:BANDWIDTH=9000000,RESOLUTION=3840x2160,AUDIO=\"a\"\n\
        2160/{$pase}.m3u8\n\
        #EXT-X-STREAM-INF:BANDWIDTH=3000000,RESOLUTION=1920x1080,AUDIO=\"a\"\n\
        ../1080/v.m3u8\n";

    fn donde(url: &str) -> Url {
        Url::parse(url).expect("dirección")
    }

    fn principal() -> Resuelta {
        let aqui = donde("https://a.example/v/m.m3u8?pase=s%2F1");
        resolver(PRINCIPAL, &aqui, &Variables::new()).expect("bien escrita")
    }

    #[test]
    fn cada_direccion_se_completa_y_queda_entera() {
        let r = principal();
        assert_eq!(r.variables["ruta"], "https://b.example/x/es");
        assert_eq!(r.variables["pase"], "s/1", "como la lee un navegador");
        assert!(!r.texto.contains("{$") && !r.texto.contains("DEFINE"));
        for suya in [
            "https://b.example/x/es/a.m3u8?p=s/1",
            "https://b.example/x/720.m3u8?p=s/1",
            "https://a.example/v/2160/s/1.m3u8",
            "https://a.example/1080/v.m3u8",
        ] {
            assert!(r.texto.contains(suya), "{suya}\n{}", r.texto);
        }
        assert!(!r.de_trozos());
    }

    #[test]
    fn la_de_trozos_hereda_lo_que_pide_y_solo_eso() {
        let trozos = "#EXTM3U\n#EXT-X-DEFINE:IMPORT=\"pase\"\n#EXT-X-KEY:METHOD=AES-128,URI=\"k?p={$pase}\"\n\
                      #EXTINF:4,\nt1.ts?p={$pase}\n#EXT-X-ENDLIST\n";
        let aqui = donde("https://b.example/x/720.m3u8");
        let suya = resolver(trozos, &aqui, &principal().variables).expect("bien escrita");
        assert!(suya.entera() && suya.de_trozos());
        assert!(suya.texto.contains("URI=\"https://b.example/x/k?p=s/1\""));
        assert!(suya.texto.contains("\nhttps://b.example/x/t1.ts?p=s/1\n"));
        // Usar una que no se ha pedido, o pedir una que no hay, es un error.
        let sin_pedir = "#EXTM3U\n#EXT-X-DEFINE:NAME=\"x\",VALUE=\"1\"\n#EXTINF:4,\n{$pase}.ts\n";
        assert!(resolver(sin_pedir, &aqui, &principal().variables).is_none());
        assert!(resolver(trozos, &aqui, &Variables::new()).is_none());
        // La que no define nada no se toca.
        assert!(!las_lleva("#EXTM3U\n#EXTINF:4,\n{$a}.ts\n") && las_lleva(trozos));
    }

    #[test]
    fn una_lista_con_trampas_se_rechaza() {
        let aqui = donde("https://a.example/m.m3u8");
        let rechazada = |t: &str| resolver(t, &aqui, &Variables::new()).is_none();
        assert!(rechazada("#EXT-X-DEFINE:QUERYPARAM=\"no\"\n"));
        assert!(rechazada("#EXT-X-DEFINE:NAME=\"a b\",VALUE=\"1\"\n"));
        let dos = "#EXT-X-DEFINE:NAME=\"a\",VALUE=\"1\"\n";
        assert!(rechazada(&dos.repeat(2)), "la misma dos veces");
        assert!(rechazada(&format!("{dos}{{$a\n")), "sin cerrar");
        let larga = format!("#EXT-X-DEFINE:NAME=\"a\",VALUE=\"{}\"\n", "x".repeat(4_000));
        let bomba = format!("{larga}{}", "{$a}{$a}{$a}{$a}\n".repeat(1_000));
        assert!(rechazada(&bomba), "crece sin medida");
        // Ni con una variable ni sin ella se llega a un archivo de este Mac.
        for fuera in [
            "file:///etc/passwd",
            "concat:/etc/passwd|t.ts",
            "ftp://a.example/t.ts",
        ] {
            let puesta =
                format!("#EXT-X-DEFINE:NAME=\"f\",VALUE=\"{fuera}\"\n#EXTINF:4,\n{{$f}}\n");
            assert!(rechazada(&puesta), "{fuera}");
            assert!(rechazada(&format!("#EXTINF:4,\n{fuera}\n")), "{fuera}");
            let clave = format!("#EXT-X-KEY:METHOD=AES-128,URI=\"{fuera}\"\n");
            assert!(rechazada(&clave), "{fuera}");
        }
        // Lo que ffmpeg leería y aquí no se hubiera visto (CVE-2025-54310, CVE-2026-25636 y parecidos).
        for escondida in [
            "#EXTINF:4,\rfile:///etc/passwd\nt.ts\n",
            "#EXTINF:4,\0file:///etc/passwd\nt.ts\n",
            "#EXT-X-KEY:METHOD=AES-128,URI=\"https://a.example/k\",URI=\"file:///etc/passwd\"\n",
            "#EXT-X-KEY:METHOD=AES-128,URI=file:///etc/passwd\n",
            "#EXT-X-MAP:X-URI=\"https://a.example/k\",URI=file:///etc/passwd\n",
            "#EXT-X-KEY:X=\"a\\\",Y=\",URI=file:///etc/passwd,Z=\"\"\n",
        ] {
            assert!(rechazada(escondida), "{escondida:?}");
        }
        // La misma palabra dentro de las comillas es parte de la dirección, o de un título.
        for (buena, suya) in [
            (
                "METHOD=AES-128,URI=\"k?next=,URI=1\"",
                "URI=\"https://a.example/k?next=,URI=1\"",
            ),
            (
                "METHOD=AES-128,URI=\"k?a= URI=\"",
                "URI=\"https://a.example/k?a=%20URI=\"",
            ),
            (
                "X=\"a,URI=b\",URI=\"k\"",
                "X=\"a,URI=b\",URI=\"https://a.example/k\"",
            ),
        ] {
            let r = resolver(&format!("#EXT-X-KEY:{buena}\n"), &aqui, &Variables::new());
            let r = r.unwrap_or_else(|| panic!("{buena} vale"));
            assert!(r.texto.contains(suya), "{}", r.texto);
        }
        // Con el fin de línea de Windows, o el de los Mac de antes, se entiende igual.
        for fin in ["\r\n", "\r"] {
            let buena = ["#EXTM3U", "#EXTINF:4,", "t.ts?a=URI=1", ""].join(fin);
            let r = resolver(&buena, &aqui, &Variables::new()).expect("bien escrita");
            assert!(
                r.texto.contains("\nhttps://a.example/t.ts?a=URI=1\n"),
                "{}",
                r.texto
            );
        }
        let cifrada = "#EXT-X-SESSION-KEY:METHOD=SAMPLE-AES,URI=\"skd://1\"\n";
        assert!(!rechazada(cifrada), "la dice cifrada quien la baja");
    }

    #[test]
    fn para_verla_se_abre_la_mejor_que_cabe_con_su_sonido() {
        let aqui = donde("https://a.example/v/m.m3u8?pase=s%2F1");
        let de_windows = resolver(&PRINCIPAL.replace('\n', "\r\n"), &aqui, &Variables::new());
        let de_windows = de_windows.expect("bien escrita");
        assert_eq!(de_windows.texto, principal().texto);
        assert_eq!(la_mejor(&de_windows), la_mejor(&principal()));
        let mejor = la_mejor(&principal()).expect("hay");
        assert_eq!(mejor.imagen, "https://a.example/1080/v.m3u8");
        let sonido = mejor.sonido.expect("va aparte");
        assert_eq!(sonido, "https://b.example/x/es/a.m3u8?p=s/1");
    }

    #[test]
    fn a_yt_dlp_se_le_da_la_direccion_que_no_supo_completar() {
        let mut datos = json!({
            "formats": [
                {"protocol": "m3u8_native", "url": "https://a.example/v/{$cdn}/720.m3u8?p={$pase}"},
                {"protocol": "m3u8_native", "url": "https://a.example/v/2160/{$pase}.m3u8"},
                {"protocol": "m3u8_native", "url": "https://a.example/1080/v.m3u8"},
                {"protocol": "https", "url": "https://a.example/{$cdn}.mp4"},
            ],
            "subtitles": {"es": [{"protocol": "m3u8_native", "url": "https://a.example/s.m3u8"}]},
        });
        let r = principal();
        let mut hay = pistas(&mut datos);
        assert_eq!(hay.len(), 4, "la que no es de una lista no se mira");
        hay.iter_mut().for_each(|p| completar(p, &r));
        let url = |n: usize| datos["formats"][n]["url"].as_str().expect("dirección");
        assert_eq!(url(0), "https://b.example/x/720.m3u8?p=s/1");
        assert_eq!(url(1), "https://a.example/v/2160/s/1.m3u8");
        assert_eq!(url(2), "https://a.example/1080/v.m3u8");
    }

    #[test]
    fn un_directo_que_las_cambia_no_se_da_por_bueno() {
        let aqui = donde("https://a.example/m.m3u8");
        let texto = "#EXTM3U\n#EXT-X-DEFINE:NAME=\"a\",VALUE=\"1\"\n#EXTINF:4,\n{$a}.ts\n";
        let r = |t: &str| resolver(t, &aqui, &Variables::new()).expect("bien escrita");
        assert_eq!(escrita(&r(texto)).expect_err("sigue").texto, EN_DIRECTO);
        let entera = escrita(&r(&format!("{texto}#EXT-X-ENDLIST\n"))).expect("cabe");
        assert!(PorAbrir::hay_que_decirlo(&entera));
        assert!(!PorAbrir::hay_que_decirlo("https://a.example/m.m3u8"));
    }
}
