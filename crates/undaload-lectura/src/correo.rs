//! Correos: sueltos (EML, EMLX), un buzón entero (MBOX) y los de Outlook (MSG). Salen como un documento con una
//! parte por mensaje. No se pide nada a Internet, y lo adjunto se nombra pero no se abre.

use mail_parser::{MessageParser, PartKind};

use crate::css::Hojas;
use crate::fichas::{peso, recortado};
use crate::html::{self, Entorno};
use crate::modelo::{Alinea, Clase, Libro, Punto, Recurso, Sitio, estilo};
use crate::obra::Obra;
use crate::ole::{self, Partes};
use crate::{Bloque, Falla, MAX_TEXTO, Res, imagen, rtf, texto};

const MAX_MENSAJES: usize = 20_000;
/// Una imagen metida en un mensaje.
const MAX_LAMINA: usize = 64 << 20;

/// Un mensaje, venga de donde venga.
#[derive(Default)]
struct Mensaje {
    asunto: String,
    de: String,
    para: String,
    copia: String,
    fecha: String,
    html: Option<String>,
    texto: String,
    /// Lo que lleva: su nombre y lo que ocupa.
    adjuntos: Vec<(String, u64)>,
    /// Las imágenes a las que llama el texto, por el nombre con el que las llama.
    laminas: Vec<(String, Recurso)>,
}

/// ¿Empieza como un correo? Varias cabeceras seguidas, y alguna de las que solo llevan ellos.
pub(crate) fn parece(cabeza: &str) -> bool {
    let mut suyas = 0;
    let mut segura = false;
    for l in cabeza.lines().take(60) {
        if l.is_empty() {
            break;
        }
        if l.starts_with([' ', '\t']) || l.starts_with("From ") {
            continue;
        }
        let Some((nombre, _)) = l.split_once(':') else {
            break;
        };
        if nombre.is_empty()
            || !nombre
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            break;
        }
        suyas += 1;
        segura |= [
            "from",
            "received",
            "message-id",
            "mime-version",
            "return-path",
        ]
        .iter()
        .any(|n| nombre.eq_ignore_ascii_case(n));
    }
    segura && suyas >= 2
}

pub(crate) fn es_buzon(cabeza: &[u8]) -> bool {
    cabeza.starts_with(b"From ")
        && cabeza
            .iter()
            .position(|b| *b == b'\n')
            .is_some_and(|fin| parece(&String::from_utf8_lossy(&cabeza[fin + 1..])))
}

/// Los de Mail llevan delante cuánto mide el mensaje, y detrás, una lista de propiedades.
fn sin_envoltorio(b: &[u8]) -> &[u8] {
    let Some(fin) = b.iter().take(24).position(|b| *b == b'\n') else {
        return b;
    };
    let mide = std::str::from_utf8(&b[..fin])
        .ok()
        .and_then(|n| n.trim().parse::<usize>().ok());
    match mide {
        Some(n) => &b[fin + 1..b.len().min((fin + 1).saturating_add(n))],
        None => b,
    }
}

/// Los mensajes de un buzón: cada uno empieza en un renglón «From …» tras uno vacío.
fn mensajes(b: &[u8]) -> Vec<&[u8]> {
    if !b.starts_with(b"From ") {
        return vec![sin_envoltorio(b)];
    }
    let tras = |i: usize| b[i..].iter().position(|b| *b == b'\n').map(|n| i + n + 1);
    let mut empiezan = Vec::new();
    let (mut i, mut vacio) = (0, true);
    while i < b.len() && empiezan.len() <= MAX_MENSAJES {
        if vacio && b[i..].starts_with(b"From ") {
            empiezan.push(i);
        }
        vacio = matches!(b[i], b'\n') || b[i..].starts_with(b"\r\n");
        let Some(siguiente) = tras(i) else { break };
        i = siguiente;
    }
    let mut hay = Vec::new();
    for (n, i) in empiezan.iter().enumerate() {
        let fin = empiezan.get(n + 1).copied().unwrap_or(b.len());
        hay.extend(tras(*i).filter(|d| *d < fin).map(|d| &b[d..fin]));
    }
    hay
}

pub(crate) fn leer(b: &[u8], cortado: bool) -> Res<Libro> {
    let todos = mensajes(b);
    let varios = todos.len() > 1;
    let mut libro = Libro {
        formato: if varios {
            t!("Buzón de correo")
        } else {
            t!("Correo")
        }
        .to_owned(),
        ..Libro::default()
    };
    let sobran = cortado || todos.len() > MAX_MENSAJES;
    let mut letras = 0;
    for (n, crudo) in todos.into_iter().take(MAX_MENSAJES).enumerate() {
        let Some(m) = de_mime(crudo, n) else { continue };
        letras += poner(&mut libro, m);
        if letras > MAX_TEXTO {
            break;
        }
    }
    acabar(libro, sobran || letras > MAX_TEXTO)
}

/// Una página guardada en un solo archivo (MHTML) va escrita como un correo: se enseña sin sus cabeceras.
pub(crate) fn pagina(b: &[u8]) -> Res<Libro> {
    let m = de_mime(b, 0).ok_or(Falla::Danado)?;
    let mut libro = Libro {
        formato: t!("Página web guardada").to_owned(),
        titulo: Some(recortado(&m.asunto)).filter(|t| !t.is_empty()),
        ..Libro::default()
    };
    let Some(marcado) = m.html else {
        return Err(Falla::NoEs);
    };
    let nombres: Vec<String> = m.laminas.iter().map(|l| l.0.clone()).collect();
    libro.recursos = m.laminas.into_iter().map(|l| l.1).collect();
    let mut imagen = |cita: &str| {
        let suya = cita.strip_prefix("cid:").unwrap_or(cita);
        nombres.iter().position(|n| n == suya).map(|n| n as u32)
    };
    let mut obra = Obra::default();
    html::leer(
        &marcado,
        &mut Entorno {
            hojas: &Hojas::default(),
            imagen: &mut imagen,
            dibujo: None,
            medio: None,
        },
        &mut obra,
    );
    texto::un_capitulo(&mut libro, obra)?;
    Ok(libro)
}

pub(crate) fn de_outlook(partes: &mut Partes<'_>) -> Res<Libro> {
    let mut libro = Libro {
        formato: t!("Correo de Outlook").to_owned(),
        ..Libro::default()
    };
    let m = de_msg(partes);
    poner(&mut libro, m);
    acabar(libro, false)
}

fn acabar(mut libro: Libro, sobran: bool) -> Res<Libro> {
    if libro.capitulos.is_empty() {
        return Err(Falla::Danado);
    }
    if libro.capitulos.len() == 1 {
        libro.titulo = libro.indice.first().map(|p| p.titulo.clone());
        libro.indice.clear();
    }
    if sobran {
        libro
            .reparos
            .push(t!("trae tantos mensajes que se han dejado los últimos fuera").to_owned());
    }
    Ok(libro)
}

fn de_mime(crudo: &[u8], numero: usize) -> Option<Mensaje> {
    let m = MessageParser::default().parse(crudo)?;
    let gente = |a: Option<mail_parser::AddressList<'_>>| {
        let dicha: Vec<String> = a
            .into_iter()
            .flat_map(|a| a.mailboxes().take(50).collect::<Vec<_>>())
            .map(|q| match (q.name(), q.address()) {
                (Some(n), Some(d)) if n != d => format!("{n} <{d}>"),
                (n, d) => n.or(d).unwrap_or_default().to_owned(),
            })
            .collect();
        dicha.join(", ")
    };
    let mut suyo = Mensaje {
        asunto: m.subject().unwrap_or_default().to_owned(),
        de: gente(m.from()),
        para: gente(m.to()),
        copia: gente(m.cc()),
        fecha: m
            .date()
            .map(|d| {
                format!(
                    "{}/{:02}/{} {:02}:{:02}",
                    d.day, d.month, d.year, d.hour, d.minute
                )
            })
            .unwrap_or_default(),
        ..Mensaje::default()
    };
    if m.html_body().any(|p| matches!(p.kind(), PartKind::Html)) {
        suyo.html = m.body_html(0).map(|t| t.into_owned());
    }
    suyo.texto = m.body_text(0).map(|t| t.into_owned()).unwrap_or_default();
    for (n, parte) in m.attachments().take(1000).enumerate() {
        let nombre = parte
            .attachment_name()
            .unwrap_or(t!("sin nombre"))
            .to_owned();
        let mide = parte.decoded_len();
        // Por su nombre de dentro o, en una página guardada, por la dirección que tenía.
        let llama = parte.content_id().map(|c| c.trim_matches(['<', '>']));
        let citada = |que: &&str| suyo.html.as_ref().is_some_and(|h| h.contains(*que));
        let llama = llama
            .filter(citada)
            .or_else(|| parte.content_location().filter(citada));
        if let Some(cid) = llama.filter(|_| mide <= MAX_LAMINA) {
            let bytes = parte.decoded();
            suyo.laminas.push((
                cid.to_owned(),
                Recurso {
                    nombre: format!("{numero}:{n}"),
                    medida: imagen::medida(&bytes),
                },
            ));
            continue;
        }
        suyo.adjuntos.push((nombre, mide as u64));
    }
    Some(suyo)
}

/// La imagen que va dentro de un mensaje, por cómo la llamó [`de_mime`].
pub(crate) fn recurso(b: &[u8], nombre: &str) -> Res<Vec<u8>> {
    let (mensaje, parte) = nombre.split_once(':').ok_or(Falla::NoEs)?;
    let puesto = |n: &str| n.parse::<usize>().map_err(|_| Falla::NoEs);
    let (mensaje, parte) = (puesto(mensaje)?, puesto(parte)?);
    let crudo = mensajes(b).into_iter().nth(mensaje).ok_or(Falla::NoEs)?;
    let m = MessageParser::default().parse(crudo).ok_or(Falla::Danado)?;
    let suya = m.attachments().nth(parte).ok_or(Falla::NoEs)?;
    if suya.decoded_len() > MAX_LAMINA {
        return Err(Falla::Demasiado);
    }
    Ok(suya.decoded().into_owned())
}

/// Un texto de las propiedades de Outlook, que puede ir en Unicode o en la codificación de quien lo mandó.
fn propiedad(partes: &mut Partes<'_>, donde: &str, cual: &str) -> Option<String> {
    let base = format!("{donde}/__substg1.0_{cual}");
    if let Some(b) = ole::parte(partes, &format!("{base}001F")) {
        let letras: Vec<u16> = b
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| u16::from_le_bytes(*p))
            .collect();
        let texto = String::from_utf16_lossy(&letras);
        return Some(texto.trim_end_matches('\0').to_owned());
    }
    let b = ole::parte(partes, &format!("{base}001E"))?;
    Some(texto::descifrar(b.strip_suffix(b"\0").unwrap_or(&b)).0)
}

fn de_msg(partes: &mut Partes<'_>) -> Mensaje {
    let mut de = |cual: &str| propiedad(partes, "", cual).unwrap_or_default();
    let (nombre, correo) = (de("0C1A"), de("5D01"));
    let correo = if correo.is_empty() {
        de("0C1F")
    } else {
        correo
    };
    let mut m = Mensaje {
        asunto: de("0037"),
        // La dirección de dentro de una empresa («/O=EMPRESA/OU=…») no le dice nada a nadie.
        de: match (nombre.is_empty(), correo.contains('@') && correo != nombre) {
            (false, true) => format!("{nombre} <{correo}>"),
            (true, true) => correo,
            _ => nombre,
        },
        para: de("0E04"),
        copia: de("0E03"),
        texto: de("1000"),
        ..Mensaje::default()
    };
    m.fecha = ole::parte(partes, "/__properties_version1.0")
        .and_then(|b| fecha_de_msg(&b))
        .unwrap_or_default();
    m.html = propiedad(partes, "", "1013").or_else(|| {
        let b = ole::parte(partes, "/__substg1.0_10130102")?;
        Some(texto::descifrar_marcado(&b))
    });
    if m.html.is_none()
        && m.texto.trim().is_empty()
        && let Some(b) = ole::parte(partes, "/__substg1.0_10090102")
    {
        m.texto = sin_apretar(&b)
            .and_then(|r| rtf::leer(&r).ok())
            .map(|l| {
                let bloques = l.capitulos.iter().flat_map(|c| &c.bloques);
                bloques
                    .filter_map(Bloque::texto)
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default();
    }
    for n in 0..1000 {
        let donde = format!("/__attach_version1.0_#{n:08X}");
        if !partes.exists(&donde) {
            break;
        }
        let nombre = propiedad(partes, &donde, "3707")
            .or_else(|| propiedad(partes, &donde, "3704"))
            .or_else(|| propiedad(partes, &donde, "3001"))
            .unwrap_or_else(|| t!("sin nombre").to_owned());
        let mide = partes
            .entry(format!("{donde}/__substg1.0_37010102"))
            .map_or(0, |e| e.len());
        m.adjuntos.push((nombre, mide));
    }
    m
}

/// Cuándo se mandó: decenas de nanosegundos por diez desde 1601.
fn fecha_de_msg(b: &[u8]) -> Option<String> {
    const DE_1601_A_1970: i64 = 11_644_473_600;
    let suyas = b.get(32..)?.as_chunks::<16>().0;
    let crudo = [0x0039_0040_u32, 0x0E06_0040].iter().find_map(|cual| {
        let e = suyas.iter().find(|e| e[..4] == cual.to_le_bytes())?;
        Some(u64::from_le_bytes(e[8..].try_into().ok()?))
    })?;
    let segundos = i64::try_from(crudo / 10_000_000).ok()? - DE_1601_A_1970;
    let (dias, resto) = (segundos.div_euclid(86_400), segundos.rem_euclid(86_400));
    let (ano, mes, dia) = del_dia(dias)?;
    let (hora, minuto) = (resto / 3600, resto / 60 % 60);
    Some(format!("{dia}/{mes:02}/{ano} {hora:02}:{minuto:02}"))
}

/// El año, el mes y el día de los contados desde 1970.
pub(crate) fn del_dia(dias: i64) -> Option<(i64, u32, u32)> {
    if !(-800_000..=3_000_000).contains(&dias) {
        return None;
    }
    let z = dias + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let mes = if mp < 10 { mp + 3 } else { mp - 9 };
    let ano = yoe + era * 400 + i64::from(mes <= 2);
    let dia = doy - (153 * mp + 2) / 5 + 1;
    Some((ano, mes as u32, dia as u32))
}

/// El RTF apretado de Outlook (MS-OXRTFCP).
fn sin_apretar(b: &[u8]) -> Option<Vec<u8>> {
    const DE_SERIE: &[u8] = b"{\\rtf1\\ansi\\mac\\deff0\\deftab720{\\fonttbl;}{\\f0\\fnil \\froman \\fswiss \\fmodern \\fscript \\fdecor MS Sans SerifSymbolArialTimes New RomanCourier{\\colortbl\\red0\\green0\\blue0\r\n\\par \\pard\\plain\\f0\\fs20\\b\\i\\u\\tab\\tx";
    let mide = u32::from_le_bytes(b.get(4..8)?.try_into().ok()?) as usize;
    let (cabeza, datos) = b.split_at_checked(16)?;
    if mide > 256 << 20 {
        return None;
    }
    if &cabeza[8..12] == b"MELA" {
        return Some(datos[..datos.len().min(mide)].to_vec());
    }
    if &cabeza[8..12] != b"LZFu" {
        return None;
    }
    let mut ventana = [b' '; 4096];
    ventana[..DE_SERIE.len()].copy_from_slice(DE_SERIE);
    let mut va = DE_SERIE.len();
    let mut sale = Vec::new();
    let mut entra = datos.iter().copied();
    while let Some(control) = entra.next() {
        for bit in 0..8 {
            if sale.len() >= mide {
                return Some(sale);
            }
            if control >> bit & 1 == 0 {
                let Some(b) = entra.next() else {
                    return Some(sale);
                };
                sale.push(b);
                ventana[va] = b;
                va = (va + 1) % 4096;
                continue;
            }
            let (Some(a), Some(b)) = (entra.next(), entra.next()) else {
                return Some(sale);
            };
            let par = usize::from(a) << 8 | usize::from(b);
            let (desde, largo) = (par >> 4, (par & 15) + 2);
            if desde == va {
                return Some(sale);
            }
            for i in 0..largo {
                let b = ventana[(desde + i) % 4096];
                sale.push(b);
                ventana[va] = b;
                va = (va + 1) % 4096;
            }
        }
    }
    Some(sale)
}

/// Pone un mensaje como una parte más y dice cuánto ocupa.
fn poner(libro: &mut Libro, m: Mensaje) -> usize {
    let asunto = Some(recortado(&m.asunto))
        .filter(|a| !a.is_empty())
        .unwrap_or_else(|| t!("Sin asunto").to_owned());
    let mut obra = Obra::default();
    obra.como(Clase::Titulo(1), Alinea::Suya);
    obra.escribir(&asunto, 0, false);
    obra.cortar();
    // Todo en un párrafo, cada cosa en su renglón.
    let mut primero = true;
    for (que, quien) in [
        (t!("De"; "quien escribe"), &m.de),
        (t!("Para"; "a quien se escribe"), &m.para),
        (t!("Copia"), &m.copia),
        (t!("Fecha"), &m.fecha),
    ] {
        let quien = recortado(quien);
        if quien.is_empty() {
            continue;
        }
        if !std::mem::take(&mut primero) {
            obra.linea();
        }
        obra.escribir(&format!("{que}: "), estilo::NEGRITA, false);
        obra.escribir(&quien, 0, false);
    }
    obra.cortar();
    obra.raya();
    let base = libro.recursos.len() as u32;
    let mut nombres = Vec::new();
    for (cid, recurso) in m.laminas {
        nombres.push(cid);
        libro.recursos.push(recurso);
    }
    match &m.html {
        Some(marcado) => {
            let hojas = Hojas::default();
            let mut imagen = |cita: &str| {
                let cid = cita.strip_prefix("cid:")?;
                let cual = nombres.iter().position(|n| n == cid)?;
                Some(base + cual as u32)
            };
            html::leer(
                marcado,
                &mut Entorno {
                    hojas: &hojas,
                    imagen: &mut imagen,
                    dibujo: None,
                    medio: None,
                },
                &mut obra,
            );
            obra.cortar();
        }
        None => {
            for parrafo in m.texto.replace("\r\n", "\n").split("\n\n") {
                // Los saltos de quien lo escribió se respetan: puede ser una firma o una lista.
                for (n, renglon) in parrafo.trim_end().lines().enumerate() {
                    if n > 0 {
                        obra.linea();
                    }
                    obra.escribir(renglon, 0, false);
                }
                obra.cortar();
            }
        }
    }
    if !m.adjuntos.is_empty() {
        obra.como(Clase::Titulo(3), Alinea::Suya);
        obra.escribir(t!("Archivos adjuntos"), 0, false);
        obra.cortar();
        for (nombre, mide) in &m.adjuntos {
            obra.como(Clase::Punto(0), Alinea::Suya);
            obra.marca("•".to_owned());
            obra.escribir(
                &format!("{} · {}", recortado(nombre), peso(*mide)),
                0,
                false,
            );
            obra.cortar();
        }
    }
    // Las direcciones de dentro se resuelven como en una página suelta.
    let mut suelto = Libro::default();
    if texto::un_capitulo(&mut suelto, obra).is_err() {
        return 0;
    }
    let numero = libro.capitulos.len() as u32;
    texto::recolocar(&mut suelto, numero);
    let bloques = suelto.capitulos.iter().flat_map(|c| &c.bloques);
    let letras = bloques.map(Bloque::letras).sum();
    libro.capitulos.append(&mut suelto.capitulos);
    libro.indice.push(Punto {
        titulo: asunto,
        nivel: 0,
        sitio: Sitio {
            capitulo: numero,
            ..Sitio::default()
        },
    });
    letras
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn dicho(l: &Libro) -> String {
        let bloques = l.capitulos.iter().flat_map(|c| &c.bloques);
        bloques
            .filter_map(Bloque::texto)
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn un_correo_dice_de_quien_es_y_que_trae_sin_pedir_nada() {
        let crudo = b"From: =?UTF-8?Q?Bego=C3=B1a?= <b@ejemplo.invalid>\r\nTo: a@ejemplo.invalid\r\nSubject: Marea\r\n\
            MIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=x\r\n\r\n--x\r\nContent-Type: text/html; charset=utf-8\r\n\r\n\
            <p>Hoy hay <b>marea</b></p><img src=\"http://ejemplo.invalid/espia.png\"><script>malo()</script>\r\n--x\r\n\
            Content-Type: application/pdf; name=\"tabla.pdf\"\r\nContent-Disposition: attachment; filename=\"tabla.pdf\"\r\n\r\nabc\r\n--x--\r\n";
        assert!(parece(&String::from_utf8_lossy(crudo)));
        let l = leer(crudo, false).expect("se lee");
        let texto = dicho(&l);
        assert_eq!(l.titulo.as_deref(), Some("Marea"));
        assert!(texto.contains("De: Begoña <b@ejemplo.invalid>"), "{texto}");
        assert!(
            texto.contains("Hoy hay marea") && texto.contains("tabla.pdf · 3 bytes"),
            "{texto}"
        );
        assert!(l.recursos.is_empty() && !texto.contains("malo"));
    }

    #[test]
    fn un_buzon_se_parte_en_sus_mensajes() {
        let buzon = b"From a Mon Jan 1 00:00:00 2024\nFrom: a@x.invalid\nSubject: Uno\nMessage-ID: <1>\n\nhola\nFrom aqui no\n\n\
                      From b Mon Jan 1 00:00:00 2024\nFrom: b@x.invalid\nSubject: Dos\nMessage-ID: <2>\n\nadios\n";
        assert!(es_buzon(buzon));
        let l = leer(buzon, false).expect("se lee");
        let titulos: Vec<_> = l.indice.iter().map(|p| p.titulo.as_str()).collect();
        assert_eq!(titulos, ["Uno", "Dos"]);
        assert!(dicho(&l).contains("From aqui no"));
        assert!(!parece("nombre: valor\notro: valor\n") && !parece("hola\n"));
    }

    #[test]
    fn el_dia_sale_del_numero() {
        assert_eq!(del_dia(0), Some((1970, 1, 1)));
        assert_eq!(del_dia(20_811), Some((2026, 12, 24)));
        assert_eq!(del_dia(i64::MAX), None);
    }
}
