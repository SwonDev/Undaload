//! Leer y escribir las etiquetas de un audio: ID3, comentarios de Vorbis, MP4 y APE.

use std::fmt;
use std::io::{BufReader, Read, Seek};

use lofty::config::{GlobalOptions, ParseOptions, ParsingMode, WriteOptions, apply_global_options};
use lofty::file::{AudioFile, FileType, TaggedFile, TaggedFileExt};
use lofty::id3::v2::{
    Frame, FrameFlags, Id3v2Tag, SyncTextContentType, SynchronizedTextFrame, TimestampFormat,
};
use lofty::io::FileLike;
use lofty::picture::PictureType;
use lofty::probe::Probe;
use lofty::tag::{ItemKey, Tag, TagType};
use serde::{Deserialize, Serialize};

use crate::letra::Letra;
use crate::limpio;

/// Más letras que estas no son un nombre.
const MAX_NOMBRE: usize = 300;
/// Lo más larga que puede ser una letra incrustada.
const MAX_LETRA: usize = 200_000;
/// Lo más que puede ocupar una cosa suelta, carátula incluida.
const MAX_COSA: usize = 32 << 20;
/// Los que se leen de una canción: por encima no son quienes la cantan.
const MAX_ARTISTAS: usize = 20;

/// Por qué no se ha podido.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fallo {
    /// No es un audio que se sepa leer.
    Desconocido,
    /// Está dañado o incompleto.
    Danado,
    /// No se han podido escribir.
    NoSeEscribe,
}

impl fmt::Display for Fallo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Desconocido => "no es un audio con etiquetas que se puedan leer",
            Self::Danado => "está dañado o incompleto",
            Self::NoSeEscribe => "no se pudieron escribir las etiquetas",
        })
    }
}

impl std::error::Error for Fallo {}

/// Lo que hay que subirlo o bajarlo para que suene como los demás, en decibelios.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Ganancia {
    /// Como si cada canción fuera suelta.
    pub cancion: Option<f32>,
    /// El disco entero.
    pub disco: Option<f32>,
}

/// Lo que dice un audio.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Etiquetas {
    /// Título.
    pub titulo: Option<String>,
    /// Quien la canta; si son varios, el primero.
    pub artista: Option<String>,
    /// Los demás, si cada uno viene por su lado. Sin nada, se leyó cuando aún no se miraba.
    pub con: Option<Vec<String>>,
    /// Con qué se ordena quien la canta, si lo dice: «Beatles, The».
    pub orden_artista: Option<String>,
    /// Con qué se ordena el del disco.
    pub orden_artista_album: Option<String>,
    /// Disco en el que viene.
    pub album: Option<String>,
    /// De quién es el disco, que en un recopilatorio no es quien canta.
    pub artista_album: Option<String>,
    /// Género.
    pub genero: Option<String>,
    /// Quien la compuso; en un audiolibro, quien lo lee.
    pub compositor: Option<String>,
    /// Año.
    pub ano: Option<u16>,
    /// Número dentro del disco.
    pub pista: Option<u32>,
    /// Cuántas tiene.
    pub pistas: Option<u32>,
    /// Qué disco es, si son varios.
    pub disco: Option<u32>,
    /// Cuántos son.
    pub discos: Option<u32>,
    /// Segundos que dura.
    pub duracion: f64,
    /// En qué está grabado: «FLAC», «MP3»…
    pub formato: String,
    /// Muestras por segundo.
    pub muestreo: Option<u32>,
    /// Bits por muestra, si no pierde nada.
    pub bits: Option<u8>,
    /// Canales.
    pub canales: Option<u8>,
    /// Kilobits por segundo.
    pub caudal: Option<u32>,
    /// Lo fuerte que suena.
    pub ganancia: Ganancia,
    /// La letra que trae, tal cual o con tiempos.
    pub letra: Option<String>,
    /// Trae una imagen.
    pub con_caratula: bool,
}

impl Etiquetas {
    /// Todos los que la cantan, en su orden.
    #[must_use]
    pub fn quien(&self) -> Option<String> {
        let demas = self.con.iter().flatten().map(String::as_str);
        let todos: Vec<&str> = self.artista.as_deref().into_iter().chain(demas).collect();
        (!todos.is_empty()).then(|| todos.join(", "))
    }

    /// Se leyó antes de que se mirara todo lo que se mira ahora.
    #[must_use]
    pub fn de_antes(&self) -> bool {
        self.con.is_none()
    }
}

/// Lo que se cambia. Lo que no se dice se queda como está, y un texto vacío lo quita.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cambios {
    /// Título.
    pub titulo: Option<String>,
    /// Artista.
    pub artista: Option<String>,
    /// Disco.
    pub album: Option<String>,
    /// Artista del disco.
    pub artista_album: Option<String>,
    /// Género.
    pub genero: Option<String>,
    /// Año, en cifras.
    pub ano: Option<String>,
    /// Número, en cifras.
    pub pista: Option<String>,
    /// Qué disco es, en cifras.
    pub disco: Option<String>,
    /// La letra.
    pub letra: Option<String>,
}

impl Cambios {
    /// No cambia nada.
    #[must_use]
    pub fn vacio(&self) -> bool {
        *self == Self::default()
    }

    /// Los textos, con el sitio en que va cada uno.
    fn textos(&self) -> [(ItemKey, &Option<String>); 9] {
        [
            (ItemKey::TrackTitle, &self.titulo),
            (ItemKey::TrackArtist, &self.artista),
            (ItemKey::AlbumTitle, &self.album),
            (ItemKey::AlbumArtist, &self.artista_album),
            (ItemKey::Genre, &self.genero),
            (ItemKey::RecordingDate, &self.ano),
            (ItemKey::TrackNumber, &self.pista),
            (ItemKey::DiscNumber, &self.disco),
            (ItemKey::UnsyncLyrics, &self.letra),
        ]
    }

    /// Cómo quedan unas etiquetas al aplicarlo: es la vista previa, y lo que se comprueba después de escribir.
    #[must_use]
    pub fn sobre(&self, antes: &Etiquetas) -> Etiquetas {
        let mut e = antes.clone();
        let texto = |de: &Option<String>, a: &mut Option<String>| {
            if let Some(t) = de {
                *a = limpio(t, MAX_NOMBRE);
            }
        };
        texto(&self.titulo, &mut e.titulo);
        texto(&self.artista, &mut e.artista);
        texto(&self.album, &mut e.album);
        texto(&self.artista_album, &mut e.artista_album);
        texto(&self.genero, &mut e.genero);
        // Lo que acompañaba al nombre de antes ya no vale para el nuevo.
        if self.artista.is_some() {
            (e.con, e.orden_artista) = (Some(Vec::new()), None);
        }
        if self.artista_album.is_some() {
            e.orden_artista_album = None;
        }
        if let Some(a) = &self.ano {
            e.ano = ano(a);
        }
        if let Some(n) = &self.pista {
            e.pista = numero(n);
        }
        if let Some(n) = &self.disco {
            e.disco = numero(n);
        }
        if let Some(l) = &self.letra {
            e.letra = Letra::acotar(l, MAX_LETRA);
        }
        e
    }
}

fn numero(texto: &str) -> Option<u32> {
    let cifras: String = texto
        .trim()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    cifras.parse().ok().filter(|n| (1..100_000).contains(n))
}

fn ano(texto: &str) -> Option<u16> {
    let cifras: String = texto.trim().chars().take(4).collect();
    cifras.parse().ok().filter(|a| (1000..=2200).contains(a))
}

/// «-7.03 dB».
fn decibelios(texto: &str) -> Option<f32> {
    let numero = texto.trim().trim_end_matches(|c: char| c.is_alphabetic());
    let db: f32 = numero.trim().parse().ok()?;
    (db.is_finite() && db.abs() <= 60.0).then_some(db)
}

fn abrir<R: Read + Seek>(mut lector: R, con_imagenes: bool) -> Result<TaggedFile, Fallo> {
    lector.rewind().map_err(|_| Fallo::Danado)?;
    apply_global_options(
        GlobalOptions::new()
            .use_custom_resolvers(false)
            .allocation_limit(MAX_COSA),
    );
    let opciones = ParseOptions::new()
        .parsing_mode(ParsingMode::Relaxed)
        .read_cover_art(con_imagenes);
    let sonda = Probe::new(BufReader::new(lector))
        .options(opciones)
        .guess_file_type()
        .map_err(|_| Fallo::Danado)?;
    if sonda.file_type().is_none() {
        return Err(Fallo::Desconocido);
    }
    sonda.read().map_err(|_| Fallo::Danado)
}

fn formato(cual: FileType, bits: Option<u8>) -> &'static str {
    match cual {
        FileType::Aac => "AAC",
        FileType::Aiff => "AIFF",
        FileType::Ape => "APE",
        FileType::Dff | FileType::Dsf => "DSD",
        FileType::Flac => "FLAC",
        FileType::Mpeg => "MP3",
        // Lo que no pierde dice cuántos bits tiene, y AAC no.
        FileType::Mp4 if bits.is_some_and(|b| b > 0) => "ALAC",
        FileType::Mp4 => "AAC",
        FileType::Mpc => "Musepack",
        FileType::Opus => "Opus",
        FileType::Vorbis => "OGG",
        FileType::Speex => "Speex",
        FileType::Wav => "WAV",
        FileType::WavPack => "WavPack",
        _ => "Audio",
    }
}

/// Lee lo que dice un audio. La clase se sabe por lo que lleva dentro, no por su nombre.
///
/// # Errors
/// Si no es un audio conocido o está roto.
pub fn leer<R: Read + Seek>(lector: R) -> Result<Etiquetas, Fallo> {
    // Las imágenes se leen para saber si las hay: el tope de cada una ya está puesto.
    let mut leido = abrir(lector, true)?;
    let p = leido.properties();
    let bits = p.bit_depth().filter(|b| *b > 0);
    let mut e = Etiquetas {
        duracion: p.duration().as_secs_f64(),
        formato: formato(leido.file_type(), bits).to_owned(),
        muestreo: p.sample_rate().filter(|m| *m > 0),
        bits,
        canales: p.channels().filter(|c| *c > 0),
        caudal: p.audio_bitrate().or(p.overall_bitrate()).filter(|c| *c > 0),
        ..Etiquetas::default()
    };
    // La de su clase manda; las demás rellenan lo que falte.
    let principal = leido.primary_tag();
    let otras = leido
        .tags()
        .iter()
        .filter(|t| Some(t.tag_type()) != principal.map(Tag::tag_type));
    for t in principal.into_iter().chain(otras) {
        completar(&mut e, t);
    }
    e.con.get_or_insert_default();
    if e.letra.is_none() {
        e.letra = leido.remove(TagType::Id3v2).and_then(sincronizada);
    }
    Ok(e)
}

/// La letra que un MP3 trae con el tiempo de cada trozo, como la de un LRC. Un trozo que empieza con un salto abre un
/// verso; si ninguno lo hace, cada uno es el suyo.
fn sincronizada(t: Tag) -> Option<String> {
    let suya = Id3v2Tag::from(t).into_iter().find_map(|f| {
        let Frame::Binary(b) = &f else { return None };
        if b.id().as_str() != "SYLT" {
            return None;
        }
        let modo = ParsingMode::Relaxed;
        let l = SynchronizedTextFrame::parse(&b.data, modo, FrameFlags::default()).ok()?;
        let cantada = matches!(
            l.content_type,
            SyncTextContentType::Lyrics | SyncTextContentType::TextTranscription
        );
        (cantada && l.timestamp_format == TimestampFormat::MS).then_some(l.content)
    })?;
    let salta = |t: &str| t.starts_with(['\n', '\r']);
    let con_saltos = suya.iter().any(|(_, t)| salta(t));
    let mut lrc = String::new();
    for (i, (ms, trozo)) in suya.iter().enumerate() {
        if lrc.len() > MAX_LETRA {
            break;
        }
        if i == 0 || !con_saltos || salta(trozo) {
            let (s, cs) = (ms / 1_000, ms % 1_000 / 10);
            lrc.push_str(&format!("\n[{:02}:{:02}.{cs:02}]", s / 60, s % 60));
        }
        lrc.extend(trozo.chars().filter(|c| !c.is_control()));
    }
    Letra::acotar(&lrc, MAX_LETRA).filter(|l| Letra::leer(l).con_tiempos())
}

/// Lo que dice en la primera de esas claves que diga algo, sin repetir ninguno.
fn todos(t: &Tag, claves: &[ItemKey]) -> Vec<String> {
    let de_una = |clave: &ItemKey| {
        let mut hay: Vec<String> = Vec::new();
        for v in t.get_strings(*clave).take(MAX_ARTISTAS) {
            if let Some(v) = limpio(v, MAX_NOMBRE).filter(|v| !hay.contains(v)) {
                hay.push(v);
            }
        }
        hay
    };
    let hay = claves.iter().map(de_una).find(|h| !h.is_empty());
    hay.unwrap_or_default()
}

fn completar(e: &mut Etiquetas, t: &Tag) {
    let primero = |claves: &[ItemKey]| claves.iter().find_map(|c| t.get_string(*c));
    let nombre = |claves: &[ItemKey]| primero(claves).and_then(|v| limpio(v, MAX_NOMBRE));
    let falta = |hay: &mut Option<String>, claves: &[ItemKey]| {
        if hay.is_none() {
            *hay = nombre(claves);
        }
    };
    falta(&mut e.titulo, &[ItemKey::TrackTitle]);
    if e.artista.is_none() {
        let mut suyos = todos(t, &[ItemKey::TrackArtist, ItemKey::TrackArtists]).into_iter();
        e.artista = suyos.next();
        e.con = Some(suyos.collect());
        if e.artista.is_some() {
            e.orden_artista = nombre(&[ItemKey::TrackArtistSortOrder]);
        }
    }
    falta(&mut e.album, &[ItemKey::AlbumTitle]);
    if e.artista_album.is_none() {
        e.artista_album = nombre(&[ItemKey::AlbumArtist, ItemKey::AlbumArtists]);
        if e.artista_album.is_some() {
            e.orden_artista_album = nombre(&[ItemKey::AlbumArtistSortOrder]);
        }
    }
    falta(&mut e.genero, &[ItemKey::Genre]);
    falta(&mut e.compositor, &[ItemKey::Composer]);
    e.ano = e.ano.or_else(|| {
        primero(&[
            ItemKey::RecordingDate,
            ItemKey::Year,
            ItemKey::ReleaseDate,
            ItemKey::OriginalReleaseDate,
        ])
        .and_then(ano)
    });
    let cuenta = |clave| t.get_string(clave).and_then(numero);
    // «3/12» en el número, que es como lo escriben muchos.
    let tras_la_barra = |clave| {
        t.get_string(clave)
            .and_then(|v| v.split_once('/'))
            .and_then(|(_, total)| numero(total))
    };
    e.pista = e.pista.or_else(|| cuenta(ItemKey::TrackNumber));
    e.disco = e.disco.or_else(|| cuenta(ItemKey::DiscNumber));
    e.pistas = e
        .pistas
        .or_else(|| cuenta(ItemKey::TrackTotal))
        .or_else(|| tras_la_barra(ItemKey::TrackNumber));
    e.discos = e
        .discos
        .or_else(|| cuenta(ItemKey::DiscTotal))
        .or_else(|| tras_la_barra(ItemKey::DiscNumber));
    // Opus lo mide contra otra referencia: cinco decibelios menos, en 256 partes.
    let de_opus = |clave| {
        let q: i32 = t.get_string(clave)?.trim().parse().ok()?;
        let db = q as f32 / 256.0 + 5.0;
        (db.abs() <= 60.0).then_some(db)
    };
    let db = |clave| t.get_string(clave).and_then(decibelios);
    let g = &mut e.ganancia;
    g.cancion = g
        .cancion
        .or_else(|| db(ItemKey::ReplayGainTrackGain))
        .or_else(|| de_opus(ItemKey::R128TrackGain));
    g.disco = g
        .disco
        .or_else(|| db(ItemKey::ReplayGainAlbumGain))
        .or_else(|| de_opus(ItemKey::R128AlbumGain));
    if e.letra.is_none() {
        // Si hay una con tiempos, esa.
        let letras: Vec<&str> = [ItemKey::Lyrics, ItemKey::UnsyncLyrics]
            .into_iter()
            .flat_map(|c| t.get_strings(c))
            .take(4)
            .collect();
        let con_tiempos = letras.iter().find(|l| Letra::leer(l).con_tiempos());
        e.letra = con_tiempos
            .or(letras.first())
            .and_then(|l| Letra::acotar(l, MAX_LETRA));
    }
    e.con_caratula |= t.picture_count() > 0;
}

/// La imagen que trae: la portada, o la primera que haya.
///
/// # Errors
/// Si no es un audio conocido o está roto.
pub fn caratula<R: Read + Seek>(lector: R) -> Result<Option<Vec<u8>>, Fallo> {
    let leido = abrir(lector, true)?;
    let todas = || leido.tags().iter().flat_map(|t| t.pictures());
    let portada = todas().find(|p| p.pic_type() == PictureType::CoverFront);
    Ok(portada
        .or_else(|| todas().find(|p| !p.data().is_empty()))
        .map(|p| p.data().to_vec()))
}

/// Cambia las etiquetas de un audio en su sitio. Lo que no se nombra, imágenes incluidas, se conserva.
///
/// # Errors
/// Si no se entiende o no se puede escribir. Lo escrito a medias no vale: hay que dárselo sobre una copia.
pub fn escribir<F: FileLike>(archivo: &mut F, cambios: &Cambios) -> Result<Etiquetas, Fallo> {
    let mut leido = abrir(&mut *archivo, true)?;
    let suya = leido.primary_tag_type();
    if leido.tag_mut(suya).is_none() {
        // Lo que ya decía en otra se pasa a la suya, que es la que leen los demás programas.
        let mut nueva = leido.first_tag().cloned().unwrap_or_else(|| Tag::new(suya));
        nueva.re_map(suya);
        leido.insert_tag(nueva);
    }
    let clases: Vec<_> = leido.tags().iter().map(Tag::tag_type).collect();
    for clase in clases {
        let Some(t) = leido.tag_mut(clase) else {
            continue;
        };
        for (clave, valor) in cambios.textos() {
            let Some(valor) = valor else { continue };
            let principal = clase == suya;
            // En las que solo están por estar, se cambia lo que ya decían y nada más.
            if !principal && t.get_string(clave).is_none() {
                continue;
            }
            poner(t, clave, valor);
        }
    }
    archivo.rewind().map_err(|_| Fallo::NoSeEscribe)?;
    leido
        .save_to(archivo, WriteOptions::default())
        .map_err(|_| Fallo::NoSeEscribe)?;
    archivo.flush().map_err(|_| Fallo::NoSeEscribe)?;
    leer(&mut *archivo)
}

fn poner(t: &mut Tag, clave: ItemKey, valor: &str) {
    let valor = match clave {
        ItemKey::UnsyncLyrics => Letra::acotar(valor, MAX_LETRA),
        ItemKey::TrackNumber | ItemKey::DiscNumber => numero(valor).map(|n| n.to_string()),
        ItemKey::RecordingDate => ano(valor).map(|a| a.to_string()),
        _ => limpio(valor, MAX_NOMBRE),
    };
    // «3/12»: el doce no se pierde por cambiar el tres.
    let total = match clave {
        ItemKey::TrackNumber => Some(ItemKey::TrackTotal),
        ItemKey::DiscNumber => Some(ItemKey::DiscTotal),
        _ => None,
    };
    let junto = t
        .get_string(clave)
        .and_then(|v| v.split_once('/'))
        .and_then(|(_, n)| numero(n));
    let valor = match (valor, total, junto) {
        (Some(v), Some(total), Some(n)) if !t.insert_text(total, n.to_string()) => {
            Some(format!("{v}/{n}"))
        }
        (valor, ..) => valor,
    };
    // El año, la letra y los nombres están en más de un sitio: si uno se quedara, seguiría diciendo lo de antes.
    let hermanas: &[ItemKey] = match clave {
        ItemKey::RecordingDate => &[ItemKey::RecordingDate, ItemKey::Year, ItemKey::ReleaseDate],
        ItemKey::UnsyncLyrics => &[ItemKey::UnsyncLyrics, ItemKey::Lyrics],
        ItemKey::TrackArtist => &[
            ItemKey::TrackArtist,
            ItemKey::TrackArtists,
            ItemKey::TrackArtistSortOrder,
        ],
        ItemKey::AlbumArtist => &[
            ItemKey::AlbumArtist,
            ItemKey::AlbumArtists,
            ItemKey::AlbumArtistSortOrder,
        ],
        _ => std::slice::from_ref(&clave),
    };
    for h in hermanas {
        t.remove_key(*h);
    }
    if let Some(valor) = valor {
        // La primera que ese formato tenga.
        let _ = hermanas.iter().any(|h| t.insert_text(*h, valor.clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    use lofty::id3::v2::{BinaryFrame, FrameId};
    use lofty::tag::{ItemValue, TagItem};

    /// Un WAV de un segundo en silencio, que se puede hacer a mano.
    fn wav() -> Vec<u8> {
        let datos = vec![0_u8; 16_000];
        let mut w = b"RIFF".to_vec();
        w.extend((36 + datos.len() as u32).to_le_bytes());
        w.extend(b"WAVEfmt ");
        w.extend(16_u32.to_le_bytes());
        for n in [1_u16, 1] {
            w.extend(n.to_le_bytes());
        }
        w.extend(8_000_u32.to_le_bytes());
        w.extend(16_000_u32.to_le_bytes());
        for n in [2_u16, 16] {
            w.extend(n.to_le_bytes());
        }
        w.extend(b"data");
        w.extend((datos.len() as u32).to_le_bytes());
        w.extend(datos);
        w
    }

    #[test]
    fn se_escribe_se_vuelve_a_leer_y_lo_demas_sigue_ahi() {
        let mut archivo = Cursor::new(wav());
        let primero = Cambios {
            titulo: Some("Sueño  de\u{202e} una noche\n".into()),
            artista: Some("Musopen".into()),
            pista: Some("03/12".into()),
            ano: Some("1891".into()),
            letra: Some("[00:01.00]Uno\n[00:02.00]Dos".into()),
            ..Cambios::default()
        };
        let e = escribir(&mut archivo, &primero).expect("se escribe");
        assert_eq!(e.titulo.as_deref(), Some("Sueño de una noche"));
        assert_eq!((e.pista, e.ano), (Some(3), Some(1891)));
        assert_eq!((e.formato.as_str(), e.muestreo), ("WAV", Some(8_000)));
        assert!((e.duracion - 1.0).abs() < 0.01);
        assert!(Letra::leer(e.letra.as_deref().expect("letra")).con_tiempos());

        let segundo = Cambios {
            artista: Some(String::new()),
            album: Some("Rêverie".into()),
            ..Cambios::default()
        };
        let previsto = segundo.sobre(&e);
        let e = escribir(&mut archivo, &segundo).expect("otra vez");
        assert_eq!(e, previsto, "la vista previa dice lo que queda");
        assert_eq!((e.artista, e.album.as_deref()), (None, Some("Rêverie")));
        assert_eq!(e.titulo.as_deref(), Some("Sueño de una noche"));
        assert!(!e.con_caratula);
        assert_eq!(caratula(&mut archivo).expect("se mira"), None);
    }

    fn muestra(nombre: &str) -> Vec<u8> {
        let ruta = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/muestras");
        std::fs::read(ruta.join(nombre)).unwrap_or_else(|e| panic!("{nombre}: {e}"))
    }

    /// Cada formato, con las etiquetas que le puso otro programa: se leen, se cambian y la imagen y lo que no
    /// se nombra siguen ahí.
    #[test]
    fn cada_formato_se_lee_y_se_cambia_sin_perder_nada() {
        for (nombre, formato, con_imagen) in [
            ("a.mp3", "MP3", true),
            ("a.flac", "FLAC", true),
            ("a.m4a", "AAC", true),
            ("a-alac.m4a", "ALAC", false),
            ("a.ogg", "OGG", false),
            ("a.opus", "Opus", false),
            ("a.aiff", "AIFF", false),
            ("a.wv", "WavPack", false),
            ("a.wav", "WAV", false),
        ] {
            let mut archivo = Cursor::new(muestra(nombre));
            let e = leer(&mut archivo).unwrap_or_else(|e| panic!("{nombre}: {e}"));
            assert_eq!(e.formato, formato, "{nombre}");
            assert!((e.duracion - 1.0).abs() < 0.2, "{nombre}: {}", e.duracion);
            assert_eq!(e.titulo.as_deref(), Some("Tono ñ"), "{nombre}");
            assert_eq!(e.artista.as_deref(), Some("Undaload"), "{nombre}");
            assert_eq!(e.con_caratula, con_imagen, "{nombre}");
            let antes = caratula(&mut archivo).expect("se mira");
            assert_eq!(antes.is_some(), con_imagen, "{nombre}");

            let cambios = Cambios {
                titulo: Some("Otro título, más largo que el de antes".into()),
                genero: Some("Pruebas".into()),
                pista: Some("7".into()),
                letra: Some("[00:00.50]La".into()),
                ..Cambios::default()
            };
            let previsto = cambios.sobre(&e);
            let mut despues = escribir(&mut archivo, &cambios).expect(nombre);
            // Lo que ocupan las etiquetas puede contar en lo que da por segundo.
            despues.caudal = previsto.caudal;
            assert_eq!(despues, previsto, "{nombre}");
            assert_eq!(caratula(&mut archivo).expect("se mira"), antes, "{nombre}");
        }
    }

    /// El título, en cada una de las letras que puede usar un MP3 y en el sitio de los más antiguos.
    #[test]
    fn el_titulo_de_un_mp3_se_lee_en_todas_sus_letras() {
        let entero = muestra("a.mp3");
        assert_eq!(&entero[..3], b"ID3");
        let mide = entero[6..10]
            .iter()
            .fold(0, |n, b| n << 7 | usize::from(*b));
        let sonido = &entero[10 + mide..];
        let con = |version: u8, dicho: Vec<u8>| {
            let mut marco = b"TIT2\0\0\0".to_vec();
            marco.push(dicho.len() as u8);
            marco.extend([0, 0]);
            marco.extend(dicho);
            let mut todo = vec![b'I', b'D', b'3', version, 0, 0, 0, 0, 0, marco.len() as u8];
            todo.extend(marco);
            todo.extend(sonido);
            todo
        };
        let texto = "Canción 海";
        let le = || texto.encode_utf16().flat_map(u16::to_le_bytes);
        let be = || texto.encode_utf16().flat_map(u16::to_be_bytes);
        let latino: Vec<u8> = "Canción".chars().map(|c| c as u8).collect();
        for (que, version, letras, dicho, dice) in [
            ("2.3, latinas", 3, vec![0], latino, "Canción"),
            (
                "2.3, UTF-16 LE",
                3,
                vec![1, 0xff, 0xfe],
                le().collect(),
                texto,
            ),
            (
                "2.3, UTF-16 BE",
                3,
                vec![1, 0xfe, 0xff],
                be().collect(),
                texto,
            ),
            ("2.4, UTF-8", 4, vec![3], texto.into(), texto),
            (
                "2.4, UTF-16 BE sin marca",
                4,
                vec![2],
                be().collect(),
                texto,
            ),
        ] {
            let e = leer(Cursor::new(con(version, [letras, dicho].concat())));
            assert_eq!(e.expect(que).titulo.as_deref(), Some(dice), "{que}");
        }
        let mut viejo = sonido.to_vec();
        viejo.extend(b"TAG");
        viejo.extend(format!("{:<125}", "Tono").bytes());
        let e = leer(Cursor::new(viejo)).expect("ID3v1");
        assert_eq!(
            e.titulo.as_deref(),
            Some("Tono"),
            "sin los espacios de relleno"
        );
    }

    /// Solo se leía el primero, y los demás no salían en ningún sitio.
    #[test]
    fn se_leen_todos_los_que_la_cantan_y_no_se_pierden_al_cambiar_otra_cosa() {
        for nombre in ["a.mp3", "a.flac", "a.m4a", "a.ogg", "a.opus"] {
            let mut archivo = Cursor::new(muestra(nombre));
            let mut leido = abrir(&mut archivo, true).expect(nombre);
            let t = leido.primary_tag_mut().expect(nombre);
            for quien in ["Luis", "Undaload", "Eva"] {
                let quien = ItemValue::Text(quien.into());
                t.push(TagItem::new(ItemKey::TrackArtist, quien));
            }
            t.insert_text(ItemKey::TrackArtistSortOrder, "Undaload, El".into());
            archivo.rewind().expect(nombre);
            leido
                .save_to(&mut archivo, WriteOptions::default())
                .expect(nombre);
            let e = leer(&mut archivo).expect(nombre);
            assert_eq!(
                e.quien().as_deref(),
                Some("Undaload, Luis, Eva"),
                "{nombre}"
            );
            assert_eq!(e.orden_artista.as_deref(), Some("Undaload, El"), "{nombre}");
            let otro = Cambios {
                titulo: Some("Otro".into()),
                ..Cambios::default()
            };
            let e = escribir(&mut archivo, &otro).expect(nombre);
            assert_eq!(
                e.quien().as_deref(),
                Some("Undaload, Luis, Eva"),
                "{nombre}"
            );
            let otro = Cambios {
                artista: Some("Ana".into()),
                ..Cambios::default()
            };
            let previsto = otro.sobre(&e);
            let e = escribir(&mut archivo, &otro).expect(nombre);
            assert_eq!(
                (e.quien().as_deref(), &e.orden_artista),
                (Some("Ana"), &None)
            );
            assert_eq!(e.con, previsto.con, "{nombre}");
        }
    }

    /// La letra con tiempos de un MP3 no se veía. Lo de cada palabra se junta en su verso.
    #[test]
    fn la_letra_con_tiempos_de_un_mp3_se_lee_y_no_se_pierde() {
        let mut trozos = b"\x03spa\x02\x01\0".to_vec();
        for (texto, ms) in [
            ("Baja ", 1_000_u32),
            ("la marea", 1_500),
            ("\nY sube", 62_340),
        ] {
            trozos.extend(texto.as_bytes());
            trozos.push(0);
            trozos.extend(ms.to_be_bytes());
        }
        let mut archivo = Cursor::new(muestra("a.mp3"));
        let mut leido = abrir(&mut archivo, true).expect("se lee");
        let t = leido.remove(TagType::Id3v2).expect("trae");
        let mut t = Id3v2Tag::from(t);
        let id = FrameId::new("SYLT").expect("vale");
        t.insert(Frame::Binary(BinaryFrame::new(id, trozos)));
        leido.insert_tag(t.into());
        archivo.rewind().expect("vuelve");
        leido
            .save_to(&mut archivo, WriteOptions::default())
            .expect("se escribe");
        let dice = Some("[00:01.00]Baja la marea\n[01:02.34]Y sube");
        assert_eq!(leer(&mut archivo).expect("se lee").letra.as_deref(), dice);
        let otro = Cambios {
            titulo: Some("Otro".into()),
            ..Cambios::default()
        };
        let e = escribir(&mut archivo, &otro).expect("se escribe");
        assert_eq!(e.letra.as_deref(), dice);
    }

    #[test]
    fn lo_cortado_y_lo_que_no_es_audio_no_rompen_nada() {
        let mut entero = Cursor::new(wav());
        let cambios = Cambios {
            titulo: Some("Título".into()),
            ..Cambios::default()
        };
        escribir(&mut entero, &cambios).expect("se escribe");
        let bytes = entero.into_inner();
        for hasta in (0..bytes.len()).step_by(37) {
            let _ = leer(Cursor::new(&bytes[..hasta]));
        }
        for nombre in ["a.mp3", "a.flac", "a.m4a", "a.ogg", "a.opus", "a.wv"] {
            let bytes = muestra(nombre);
            for hasta in (0..bytes.len()).step_by(211) {
                let _ = leer(Cursor::new(&bytes[..hasta]));
            }
            for i in (0..bytes.len().min(1_200)).step_by(5) {
                let mut roto = bytes.clone();
                roto[i] ^= 0xff;
                let _ = leer(Cursor::new(&roto));
                let _ = caratula(Cursor::new(roto));
            }
        }
        // Cabeceras que dicen medir lo que no miden.
        for i in (0..bytes.len().min(400)).step_by(3) {
            let mut roto = bytes.clone();
            roto[i] = 0xff;
            let _ = leer(Cursor::new(roto));
        }
        assert_eq!(
            leer(Cursor::new(b"esto no es un audio".repeat(50))),
            Err(Fallo::Desconocido)
        );
    }

    #[test]
    fn los_numeros_raros_no_cuentan() {
        assert_eq!(numero("007"), Some(7));
        assert_eq!(
            (numero("0"), numero("doce"), numero("9999999")),
            (None, None, None)
        );
        assert_eq!((ano("2026-12-23"), ano("26")), (Some(2026), None));
        assert_eq!(decibelios("-7.03 dB"), Some(-7.03));
        assert_eq!((decibelios("inf"), decibelios("999 dB")), (None, None));
    }
}
