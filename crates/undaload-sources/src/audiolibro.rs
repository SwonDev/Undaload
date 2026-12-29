//! Qué libro es un audiolibro: quién lo lee, de qué serie es y qué número hace en ella. «Archivo de Bruma - Book 2 - El
//! mapa azul {Nora Val}.m4b» es «El mapa azul», el segundo de «Archivo de Bruma», y lo lee Nora Val.
//!
//! Se leen los nombres que ponen Audiobookshelf y los que lo imitan. Un número suelto dentro del título es del título:
//! «La habitación 2001».

use crate::comic::Cifra;
use crate::idioma::plegar_acentos;
use crate::piezas;

/// Lo que dice el nombre de un audiolibro.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Audiolibro {
    /// Cómo se llama el libro. Si el nombre solo lleva la serie, ella.
    pub titulo: String,
    /// La serie, como se escribe.
    pub serie: Option<String>,
    /// Qué número hace en la serie. Puede constar sin que se diga cuál es: «7. El faro».
    pub numero: Option<Cifra>,
    /// Quién lo lee.
    pub narrador: Option<String>,
    /// Quién lo escribe, si va delante de la serie.
    pub autor: Option<String>,
    pub año: Option<u16>,
}

/// Lo que se escribe delante de quien lo lee, plegado.
const LO_LEE: [&str; 14] = [
    "read by",
    "narrated by",
    "narrator:",
    "narrado por",
    "narrada por",
    "narrador:",
    "narradora:",
    "leido por",
    "leida por",
    "lu par",
    "narre par",
    "gelesen von",
    "朗読:",
    "朗读:",
];

/// Lo que se escribe delante del número de un libro, plegado.
const MARCAS: [&str; 15] = [
    "book", "bk", "libro", "livre", "buch", "band", "volume", "volumen", "vol", "tomo", "tome",
    "parte", "part", "entrega", "no",
];

/// Lo que dice cómo está leído y no cómo se llama, plegado.
const DE_LA_LECTURA: [&str; 12] = [
    "unabridged",
    "abridged",
    "edicion integra",
    "version integra",
    "texto integro",
    "integra",
    "lectura dramatizada",
    "dramatizado",
    "dramatizada",
    "full cast",
    "audiolibro",
    "audiobook",
];

/// Lee el nombre de un archivo o de una carpeta.
#[must_use]
pub fn leer(nombre: &str) -> Audiolibro {
    let mut leido = Audiolibro::default();
    let mut queda = piezas::sin_extension(nombre).replace(['–', '—'], "-");
    // Entre llaves va quien lo lee; entre lo demás, si se dice que lo lee.
    while let Some((antes, dentro, despues)) = entre(&queda, &[('{', '}')], |_| true) {
        if leido.narrador.is_none() {
            let dicho = sin_marca_de_lector(&dentro).unwrap_or(&dentro);
            // «{asin-B0…}» y «{1080}» son otra cosa.
            let es_nombre =
                !dicho.is_empty() && !dicho.contains(|c: char| c.is_ascii_digit() || c == '=');
            leido.narrador = es_nombre.then(|| dicho.to_owned());
        }
        queda = format!("{antes} {despues}");
    }
    let en_parentesis = [('(', ')'), ('[', ']')];
    while let Some((antes, dentro, despues)) = entre(&queda, &en_parentesis, |t| {
        sin_marca_de_lector(t).is_some() || de_la_lectura(t) || año(t).is_some()
    }) {
        if let Some(quien) = sin_marca_de_lector(&dentro) {
            leido.narrador.get_or_insert_with(|| quien.to_owned());
        }
        leido.año = leido.año.or_else(|| año(&dentro));
        queda = format!("{antes} {despues}");
    }
    let mut trozos: Vec<&str> = queda
        .split(" - ")
        .map(|t| t.trim_matches([' ', '-', '_']))
        .filter(|t| !t.is_empty())
        .collect();
    trozos.retain(|t| match sin_marca_de_lector(t) {
        Some(quien) => {
            leido.narrador.get_or_insert_with(|| quien.to_owned());
            false
        }
        None => true,
    });
    if trozos.len() > 1 && trozos[1..].iter().any(|t| !de_la_lectura(t)) {
        trozos.retain(|t| !de_la_lectura(t));
    }
    // El año, delante o detrás de todo. «1917» a secas es un título.
    if trozos.len() > 1 {
        let suyo = [0, trozos.len() - 1]
            .into_iter()
            .find_map(|i| Some((i, año(trozos[i])?)));
        if let Some((i, de)) = suyo {
            leido.año = leido.año.or(Some(de));
            trozos.remove(i);
        }
    }
    let marcado = |t: &&str| numero_con_marca(t).is_some();
    let suelto = |t: &&str| numero(t).is_some();
    let cual = trozos
        .iter()
        .position(marcado)
        // El último es el título, aunque sea un número: «Autora - 40».
        .or_else(|| {
            trozos[..trozos.len().saturating_sub(1)]
                .iter()
                .position(suelto)
        });
    let (delante, detras) = if let Some(i) = cual {
        leido.numero = numero_con_marca(trozos[i]).or_else(|| numero(trozos[i]));
        (trozos[..i].to_vec(), trozos[i + 1..].to_vec())
    } else if let Some((i, serie, n)) = trozos[..trozos.len().saturating_sub(1)]
        .iter()
        .enumerate()
        .find_map(|(i, t)| serie_y_numero(t).map(|(serie, n)| (i, serie, n)))
    {
        // «Autora - Bruma 02 - El mapa azul».
        leido.numero = Some(n);
        let mut delante = trozos[..i].to_vec();
        delante.push(serie);
        (delante, trozos[i + 1..].to_vec())
    } else {
        // «7. El séptimo archivo».
        if let Some((n, resto)) = trozos.first().and_then(|t| numerado(t)) {
            leido.numero = Some(n);
            trozos[0] = resto;
        }
        (Vec::new(), trozos)
    };
    if let [antes @ .., serie] = delante.as_slice() {
        leido.serie = Some((*serie).to_owned());
        leido.autor = (!antes.is_empty()).then(|| antes.join(" - "));
    }
    leido.titulo = if detras.iter().all(|t| de_la_lectura(t)) {
        leido.serie.clone().unwrap_or_else(|| detras.join(" - "))
    } else {
        detras.join(" - ")
    };
    leido.titulo = leido
        .titulo
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    leido
}

/// Lo primero que va entre uno de esos pares y cumple `vale`, con lo que lleva a cada lado.
fn entre(
    texto: &str,
    pares: &[(char, char)],
    vale: impl Fn(&str) -> bool,
) -> Option<(String, String, String)> {
    texto.char_indices().find_map(|(i, c)| {
        let (_, cierra) = pares.iter().find(|(abre, _)| *abre == c)?;
        let (dentro, despues) = texto[i + c.len_utf8()..].split_once(*cierra)?;
        let dentro = dentro.trim();
        vale(dentro).then(|| {
            let antes = texto[..i].trim_end().to_owned();
            (antes, dentro.to_owned(), despues.trim_start().to_owned())
        })
    })
}

/// Quien lo lee, si el trozo empieza diciéndolo.
fn sin_marca_de_lector(trozo: &str) -> Option<&str> {
    let trozo = trozo.trim();
    LO_LEE.iter().find_map(|marca| {
        // Las marcas son tan largas como lo que pliegan: se cuenta en letras, que una tilde ocupa más.
        let letras = marca.chars().count();
        let corte = trozo.char_indices().nth(letras).map(|(i, _)| i)?;
        let (delante, quien) = trozo.split_at(corte);
        let suyo = plegar_acentos(&delante.to_lowercase()) == *marca;
        let quien = quien.trim();
        (suyo && !quien.is_empty()).then_some(quien)
    })
}

fn de_la_lectura(trozo: &str) -> bool {
    DE_LA_LECTURA.contains(&plegar_acentos(&trozo.trim().to_lowercase()).as_str())
}

fn año(trozo: &str) -> Option<u16> {
    let trozo = trozo.trim();
    (trozo.len() == 4)
        .then(|| trozo.parse().ok())
        .flatten()
        .filter(|a| (1800..2100).contains(a))
}

/// «2», «2.5», «04». Con cuatro cifras es un año o es del título.
fn numero(trozo: &str) -> Option<Cifra> {
    let trozo = trozo.trim().trim_start_matches('#');
    let (entero, decimales) = trozo.split_once(['.', ',']).unwrap_or((trozo, ""));
    let con_punto = trozo.len() > entero.len();
    if entero.is_empty() || entero.len() > 3 || con_punto && decimales.is_empty() {
        return None;
    }
    Cifra::leer(entero, decimales)
}

/// «Book 2», «Vol. 04», «Libro 2.5», «第3巻».
fn numero_con_marca(trozo: &str) -> Option<Cifra> {
    let trozo = trozo.trim();
    if let Some(n) = trozo
        .strip_prefix('第')
        .and_then(|t| t.strip_suffix(['巻', '卷', '册', '冊', '部']))
    {
        return numero(n);
    }
    let corte = trozo.find(|c: char| c.is_ascii_digit())?;
    let marca = plegar_acentos(&trozo[..corte].to_lowercase());
    let marca = marca.trim_end_matches([' ', '.', '#', 'º', '°', '-']);
    MARCAS.contains(&marca).then(|| numero(&trozo[corte..]))?
}

/// ¿Solo dice qué número hace en su serie? «Book 2», «Vol. 04».
pub(crate) fn es_el_numero(trozo: &str) -> bool {
    numero_con_marca(trozo).is_some()
}

/// «Bruma 02», «Bruma, libro 3», «Bruma #4».
fn serie_y_numero(trozo: &str) -> Option<(&str, Cifra)> {
    let (antes, n) = trozo.trim_end().rsplit_once([' ', '#'])?;
    let n = numero(n)?;
    let mut serie = antes.trim_end_matches([' ', '#', ',']);
    if let Some((nombre, marca)) = serie.rsplit_once(' ')
        && MARCAS.contains(&plegar_acentos(&marca.to_lowercase()).trim_end_matches('.'))
    {
        serie = nombre.trim_end_matches([' ', ',']);
    }
    let letras = serie.chars().filter(|c| c.is_alphabetic()).count();
    (letras >= 2).then_some((serie, n))
}

/// «7. El séptimo archivo», «07) El séptimo archivo».
fn numerado(trozo: &str) -> Option<(Cifra, &str)> {
    let cifras = trozo.bytes().take_while(u8::is_ascii_digit).count();
    let resto = trozo[cifras..].strip_prefix(['.', ')'])?;
    let resto = resto.strip_prefix(' ')?.trim();
    (!resto.is_empty()).then_some((numero(&trozo[..cifras])?, resto))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Serie, número y quien lo lee.
    fn suyo(nombre: &str) -> (String, String, String) {
        let l = leer(nombre);
        (
            l.serie.unwrap_or_default(),
            l.numero.map(|n| n.to_string()).unwrap_or_default(),
            l.narrador.unwrap_or_default(),
        )
    }

    #[test]
    fn la_serie_el_numero_y_quien_lo_lee() {
        for (nombre, serie, numero, narrador, titulo) in [
            (
                "Archivo de Bruma - Vol. 2 - El mapa azul {Nora Val}.m4b",
                "Archivo de Bruma",
                "2",
                "Nora Val",
                "El mapa azul",
            ),
            (
                "2.5 - El eco del puente {Alba Neri}.m4b",
                "",
                "2.5",
                "Alba Neri",
                "El eco del puente",
            ),
            (
                "7. El séptimo archivo {Vera Sol}.m4b",
                "",
                "7",
                "Vera Sol",
                "El séptimo archivo",
            ),
            (
                "Nube de Cristal - 2.5 - Cartas de invierno {Vera Sol}.m4b",
                "Nube de Cristal",
                "2.5",
                "Vera Sol",
                "Cartas de invierno",
            ),
            (
                "Blue Lantern {Read by Mira Vale} - Book 2.m4b",
                "Blue Lantern",
                "2",
                "Mira Vale",
                "Blue Lantern",
            ),
            (
                "La ruta de los faros - Book 1 - Narrado por Alba Neri.m4b",
                "La ruta de los faros",
                "1",
                "Alba Neri",
                "La ruta de los faros",
            ),
            (
                "Cuadernos del Viento - Book 2 - Edición íntegra {Vera Sol}.m4b",
                "Cuadernos del Viento",
                "2",
                "Vera Sol",
                "Cuadernos del Viento",
            ),
            (
                "Le Cabinet 24 - Book 3 - La dernière clef {Éloi Marin}.m4b",
                "Le Cabinet 24",
                "3",
                "Éloi Marin",
                "La dernière clef",
            ),
            (
                "Iria Sanz - Mareas 04 - La boya (leído por Ivo Reed) [Unabridged].mp3",
                "Mareas",
                "4",
                "Ivo Reed",
                "La boya",
            ),
            (
                "云上茶馆 - 第9卷 - 第九封信 {林远}.m4b",
                "云上茶馆",
                "9",
                "林远",
                "第九封信",
            ),
        ] {
            let esperado = (serie.to_owned(), numero.to_owned(), narrador.to_owned());
            assert_eq!(suyo(nombre), esperado, "{nombre}");
            assert_eq!(leer(nombre).titulo, titulo, "{nombre}");
        }
        assert_eq!(
            leer("Iria Sanz - Mareas - Libro 4 - La boya.m4b")
                .autor
                .as_deref(),
            Some("Iria Sanz")
        );
    }

    #[test]
    fn un_numero_del_titulo_no_es_el_del_libro() {
        for nombre in [
            "La habitación 2001 {Tomás Neri}.m4b",
            "El séptimo archivo {Vera Sol}.m4b",
            "Iria Sanz - 40.m4b",
            "1984.m4b",
            "Iria Sanz - La habitación 7.m4b",
        ] {
            let l = leer(nombre);
            assert_eq!((l.serie, l.numero), (None, None), "{nombre}");
        }
        assert_eq!(leer("1984.m4b").titulo, "1984");
    }

    #[test]
    fn el_año_va_delante_detras_o_entre_parentesis() {
        for (nombre, titulo, de) in [
            (
                "2026 - North Window - Book 5 - The New Chart.m4b",
                "The New Chart",
                2026,
            ),
            (
                "La brújula de 2024 - 2025 {Vera Sol}.m4b",
                "La brújula de 2024",
                2025,
            ),
            (
                "Islas - Book 1 - La boya (2020) {Vera Sol}.m4b",
                "La boya",
                2020,
            ),
        ] {
            let l = leer(nombre);
            assert_eq!((l.titulo.as_str(), l.año), (titulo, Some(de)), "{nombre}");
        }
    }

    #[test]
    fn lo_que_va_entre_llaves_puede_no_ser_nadie() {
        assert_eq!(leer("La boya {asin=B0ABCDEF12}.m4b").narrador, None);
        assert_eq!(leer("La boya {}.m4b").titulo, "La boya");
        assert_eq!(leer("").titulo, "");
        assert_eq!(leer(" - {").titulo, "{");
    }
}
