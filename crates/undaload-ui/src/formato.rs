//! Cifras para leer: tamaños, velocidades, tiempos y cantidades, como se escriben en el idioma de la app.

use undaload_idioma::con_su_coma;
use undaload_sistema::calendario::{self, en_la_hora_de_aqui};
use undaload_sources::texto::al_derecho;

/// «1,4 GB», «340 MB», «12 KB». En unidades decimales, como el Finder y el resto de macOS: un archivo
/// dice lo mismo aquí que allí.
pub fn tamano(bytes: u64) -> String {
    const UNIDADES: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut valor = bytes as f64;
    let mut i = 0;
    // Con 999 500 se redondea a «1000 KB»: pasa ya a la siguiente unidad.
    while valor >= 999.5 && i + 1 < UNIDADES.len() {
        valor /= 1000.0;
        i += 1;
    }
    let cifra = if i < 2 || valor >= 100.0 {
        format!("{valor:.0}")
    } else {
        con_su_coma(format!("{valor:.1}").trim_end_matches(".0"))
    };
    format!("{cifra} {}", UNIDADES[i])
}

/// Un tamaño que se sabe a bulto, de cincuenta en cincuenta megas: «700 MB», «1,1 GB».
pub fn a_bulto(bytes: u64) -> String {
    const PASO: u64 = 50_000_000;
    if bytes < PASO {
        return tamano(bytes);
    }
    tamano(bytes.saturating_add(PASO / 2) / PASO * PASO)
}

/// Un límite de velocidad, con el número redondo que se eligió: los motores cuentan de 1024 en
/// 1024 y «5 MB/s» no debe leerse «5,2 MB/s».
pub fn tope(bytes: u64) -> String {
    let (binario, decimal) = if bytes < 1 << 20 {
        (1 << 10, 1_000)
    } else {
        (1 << 20, 1_000_000)
    };
    velocidad(bytes.saturating_mul(decimal) / binario)
}

/// «3,4 MB/s».
pub fn velocidad(bytes: u64) -> String {
    format!("{}/s", tamano(bytes))
}

/// «40 s», «12 min», «3 h 05 min», «2 d».
pub fn duracion(segundos: u64) -> String {
    match segundos {
        0..=59 => tf!("{segundos} s"),
        60..=3_599 => tf!("{} min", segundos / 60),
        3_600..=86_399 => tf!("{} h {:02} min", segundos / 3_600, segundos % 3_600 / 60),
        _ => tf!("{} d", segundos / 86_400),
    }
}

/// Una nota: «8,1 sobre 10».
pub fn sobre_diez(nota: f32) -> String {
    tf!("{} sobre 10", con_su_coma(&format!("{nota:.1}")))
}

/// Duración de un vídeo: «9:56» o «1:02:05».
pub fn reloj(segundos: u64) -> String {
    let (h, m, s) = (segundos / 3_600, segundos % 3_600 / 60, segundos % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// «1,4», y «2» si es redondo: un decimal con coma.
pub fn decimal(n: f64) -> String {
    let texto = format!("{n:.1}");
    texto
        .strip_suffix(".0")
        .map_or_else(|| con_su_coma(&texto), str::to_owned)
}

/// Con la primera letra en minúscula, para seguir una frase.
pub fn minuscula(texto: &str) -> String {
    if empieza_por_un_nombre(texto) {
        return texto.to_owned();
    }
    let mut letras = texto.chars();
    letras.next().map_or_else(String::new, |primera| {
        primera.to_lowercase().chain(letras).collect()
    })
}

/// Un nombre propio, unas siglas o el «I» del inglés no cambian dentro de una frase: ni «undine» ni «vPN».
fn empieza_por_un_nombre(texto: &str) -> bool {
    let primera = texto
        .split(|c: char| !c.is_alphanumeric())
        .next()
        .unwrap_or_default();
    let siglas = primera.chars().nth(1).is_some_and(char::is_uppercase);
    let yo = primera == "I" && undaload_idioma::actual() == undaload_idioma::Idioma::Ingles;
    siglas || yo || ["Undine", "Undaload", "Mac", "Apple", "Tor", "Finder"].contains(&primera)
}

/// Con la primera letra en mayúscula.
pub fn mayuscula(texto: &str) -> String {
    let mut letras = texto.chars();
    letras.next().map_or_else(String::new, |primera| {
        primera.to_uppercase().chain(letras).collect()
    })
}

/// Título para leer: los nombres de archivo que usan `_` o `.` en vez de espacios los recuperan.
/// Sin lo que hace que un nombre se lea al revés.
pub fn titulo(nombre: &str) -> String {
    let nombre = al_derecho(nombre);
    if nombre.contains(' ') {
        return nombre;
    }
    let nombre = sin_guiones_bajos(&nombre);
    if nombre.contains(' ') {
        return nombre;
    }
    // Con varios, hacen de espacio. Con uno o dos, solo entre letras: «Cosmos.Laundromat».
    let varios = nombre.matches('.').count() >= 3;
    let extension = nombre.rfind('.').filter(|i| {
        let trozo = &nombre[i + 1..];
        let conocida = trozo.to_ascii_lowercase();
        // En «The.General.1926.x265» lo último no es una extensión.
        crate::obra::NO_SON_VIDEO.contains(&conocida.as_str()) || !varios && es_extension(trozo)
    });
    let letras: Vec<(usize, char)> = nombre.char_indices().collect();
    letras
        .iter()
        .enumerate()
        .map(|(n, &(i, c))| {
            if c != '.' {
                return c;
            }
            let lado = |n: Option<usize>| n.and_then(|n| letras.get(n)).map(|(_, c)| *c);
            let (antes, despues) = (lado(n.checked_sub(1)), lado(Some(n + 1)));
            let ambos = |que: fn(char) -> bool| antes.is_some_and(que) && despues.is_some_and(que);
            // Los de una versión son suyos: «33.0.3». «1926.1080p» son dos cosas.
            let version = cifras(nombre[..i].chars().rev()) && cifras(nombre[i + 1..].chars());
            let separa = Some(i) != extension
                && if varios {
                    !version
                } else {
                    ambos(char::is_alphabetic)
                };
            if separa { ' ' } else { '.' }
        })
        .collect()
}

/// Cambia los `_` por espacios, menos los de la cuantización de un modelo: `Q4_K_M` es una sola palabra.
fn sin_guiones_bajos(texto: &str) -> String {
    let empieza = |t: &str| {
        t.trim_start_matches(['I', 'i'])
            .strip_prefix(['Q', 'q'])
            .is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit())
    };
    let corta = |t: &str| {
        (1..=3).contains(&t.len())
            && t.bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
    };
    let mut sale = String::with_capacity(texto.len());
    let mut dentro = false;
    for (i, trozo) in texto.split('_').enumerate() {
        let mut partes = trozo.split(['-', '.']);
        let primera = partes.next().unwrap_or_default();
        let ultima = partes.next_back();
        let sigue = dentro && corta(primera);
        if i > 0 {
            sale.push(if sigue { '_' } else { ' ' });
        }
        sale.push_str(trozo);
        dentro = empieza(ultima.unwrap_or(primera)) || sigue && ultima.is_none();
    }
    sale
}

/// ¿Empieza por un número de los que hay en una versión, de tres cifras como mucho?
fn cifras(letras: impl Iterator<Item = char>) -> bool {
    (1..=3).contains(&letras.take_while(char::is_ascii_digit).count())
}

/// «txt», «MKV», «dmg»: lo que va tras el último punto de un archivo.
fn es_extension(trozo: &str) -> bool {
    (1..=5).contains(&trozo.len())
        && trozo.chars().all(|c| c.is_ascii_alphanumeric())
        && (trozo.chars().all(|c| !c.is_ascii_uppercase())
            || trozo.chars().all(|c| !c.is_ascii_lowercase()))
}

/// Las cifras no se separan de lo suyo al cambiar de línea: ni «21,6 / GB», ni «quedan 1 / h 32 min», ni «macOS / 27».
pub fn juntas(texto: &str) -> String {
    const UNIDADES: [&str; 19] = [
        "B", "KB", "MB", "GB", "TB", "B/s", "KB/s", "MB/s", "GB/s", "%", "h", "min", "s", "d",
        "小时", "分钟", "分", "秒", "天",
    ];
    // «3» en un renglón y «temporadas» en el siguiente parece que falta algo.
    const LO_QUE_SE_CUENTA: [&str; 12] = [
        "temporadas",
        "episodios",
        "personas",
        "veces",
        "descargándola",
        "esperando",
        "seasons",
        "episodes",
        "people",
        "times",
        "downloading",
        "waiting",
    ];
    let es_cifra = |p: &str| p.starts_with(|c: char| c.is_ascii_digit());
    let mut salida = String::with_capacity(texto.len());
    let (mut anterior, mut separa) = ("", "");
    // Un salto de línea también separa, y se conserva.
    for palabra in texto.split_inclusive([' ', '\n']) {
        let (palabra, corte) = match palabra.strip_suffix([' ', '\n']) {
            Some(sola) => (sola, &palabra[sola.len()..]),
            None => (palabra, ""),
        };
        if separa == " " {
            let unidad = palabra.trim_end_matches([',', '.', ';', ':', ')']);
            // «1 h 32 min» es una sola cifra.
            let pegada = es_cifra(anterior)
                && (UNIDADES.contains(&unidad) || LO_QUE_SE_CUENTA.contains(&unidad))
                || matches!(anterior, "h" | "小时" | "quedan" | "macOS") && es_cifra(palabra)
                // «Hace falta un macOS más / nuevo».
                || (anterior, palabra) == ("más", "nuevo")
                // «la comparten 56» no deja el «la» en un renglón ni el «56» solo en otro.
                || matches!(anterior, "comparten" | "comparte" | "by") && es_cifra(palabra)
                || anterior == "la" && palabra.starts_with("comparte");
            salida.push(if pegada { '\u{a0}' } else { ' ' });
        } else {
            salida.push_str(separa);
        }
        salida.push_str(palabra);
        (anterior, separa) = (palabra, corte);
    }
    salida.push_str(separa);
    salida
}

/// Deja que un nombre o una ruta sin espacios se parta por sus barras, sus guiones bajos y sus puntos, y no a media
/// palabra.
pub fn partible(texto: &str) -> String {
    const LARGA: usize = 20;
    texto
        .split(' ')
        .map(|palabra| {
            if palabra.chars().count() < LARGA {
                return palabra.to_owned();
            }
            let trozos: Vec<&str> = palabra.split_inclusive(['/', '_', '.']).collect();
            trozos.join("\u{200b}")
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// «Uno, dos y tres».
pub fn enumerar(cosas: &[&str]) -> String {
    // Delante de «i» la conjunción es «e».
    let con_i = cosas.last().is_some_and(|c| llano(c).starts_with('i'));
    undaload_idioma::enumerar(cosas, if con_i { "e" } else { "y" })
}

/// «1.204»: separa los millares.
pub fn cantidad(n: u64) -> String {
    let cifras = n.to_string();
    let mut salida = String::new();
    for (i, c) in cifras.chars().enumerate() {
        if i > 0 && (cifras.len() - i).is_multiple_of(3) {
            salida.push(',');
        }
        salida.push(c);
    }
    con_su_coma(&salida)
}

/// Año, mes (de 1 a 12) y día de unos segundos ya puestos en la hora en la que se van a decir.
fn civil(segundos: i64) -> (i64, usize, i64) {
    let (ano, mes, dia) = calendario::fecha(segundos.div_euclid(86_400));
    (ano, mes as usize, dia.into())
}

/// «12 mar 2026», el día en este Mac de unos segundos Unix.
pub fn fecha(unix: i64) -> String {
    fecha_sin_hora(en_la_hora_de_aqui(unix))
}

/// «12 mar 2026», de un día suelto: un estreno, el de una foto. Es el mismo en todas partes, y no se mueve de hora.
pub fn fecha_sin_hora(segundos: i64) -> String {
    let (ano, mes, dia) = civil(segundos);
    undaload_idioma::fecha(ano, mes, dia)
}

/// La fecha que da una web de lo que publica. Muchas dicen el día y no la hora, y entonces es el que dicen.
pub fn fecha_publicada(unix: i64) -> String {
    if unix.rem_euclid(86_400) == 0 {
        fecha_sin_hora(unix)
    } else {
        fecha(unix)
    }
}

/// «Marzo de 2026», de un día suelto.
pub fn mes_sin_hora(segundos: i64) -> String {
    let (ano, mes, _) = civil(segundos);
    undaload_idioma::mes(ano, mes)
}

/// Días desde 1970 hasta uno del calendario.
pub fn dias_hasta(año: i64, mes: i64, dia: i64) -> i64 {
    // El año empieza en marzo, para que febrero quede al final.
    let año = if mes <= 2 { año - 1 } else { año };
    let en_el_año = (153 * ((mes + 9) % 12) + 2) / 5 + dia - 1;
    año * 365 + año.div_euclid(4) - año.div_euclid(100) + año.div_euclid(400) + en_el_año - 719_468
}

/// El día y la hora de este Mac: «2026-12-23» y «17:00».
pub fn dia_y_hora(unix: i64) -> (String, String) {
    let (dias, hora) = dia_de_aqui(unix);
    let (ano, mes, dia) = calendario::fecha(dias);
    (format!("{ano}-{mes:02}-{dia:02}"), hora)
}

/// El año, el mes y el día en este Mac.
pub fn fecha_de_aqui(unix: i64) -> (i64, u32, u32) {
    undaload_sistema::calendario::fecha(dia_de_aqui(unix).0)
}

/// El día en este Mac, contado desde 1970, y la hora: «17:00».
pub fn dia_de_aqui(unix: i64) -> (i64, String) {
    let aqui = en_la_hora_de_aqui(unix);
    let minutos = aqui.rem_euclid(86_400) / 60;
    (
        aqui.div_euclid(86_400),
        format!("{}:{:02}", minutos / 60, minutos % 60),
    )
}

/// Un nombre que ha escrito otro, como se puede enseñar: se marcan los controles y lo que da la vuelta a las letras a la
/// fuerza. Lo que lleva de verdad un nombre árabe, hebreo o persa se queda.
pub fn de_fuera(nombre: &str) -> std::borrow::Cow<'_, str> {
    let raro = |c: char| c.is_control() || undaload_sources::texto::fuerza_el_sentido(c);
    if nombre.contains(raro) {
        nombre.replace(raro, "\u{fffd}").into()
    } else {
        nombre.into()
    }
}

/// «26 dic 2026, 20:41», en la hora de este Mac.
pub fn fecha_y_hora(unix: i64) -> String {
    format!("{}, {}", fecha(unix), dia_de_aqui(unix).1)
}

/// La hora de este Mac, de 0 a 23.
pub fn hora_del_dia() -> u32 {
    let (_, hora) = dia_y_hora(crate::consultor::ahora());
    hora.split(':')
        .next()
        .and_then(|h| h.parse().ok())
        .unwrap_or_default()
}

/// «12 mar», el día en este Mac, cuando el año se sobreentiende.
pub fn dia(unix: i64) -> String {
    dia_sin_hora(en_la_hora_de_aqui(unix))
}

/// «12 mar», de un día suelto.
pub fn dia_sin_hora(segundos: i64) -> String {
    let (_, mes, dia) = civil(segundos);
    undaload_idioma::dia(mes, dia)
}

/// Sin tildes ni mayúsculas, para comparar.
pub fn llano(texto: &str) -> String {
    use unicode_normalization::UnicodeNormalization as _;
    // Un nombre del disco puede traer la tilde aparte de su letra: se ve igual, y sin juntarlas no se encontraba.
    texto
        .to_lowercase()
        .nfc()
        .map(|c| match c {
            'á' | 'à' => 'a',
            'é' | 'è' => 'e',
            'í' => 'i',
            'ó' | 'ò' => 'o',
            'ú' | 'ü' => 'u',
            // Lo que se escribe a mano lleva el recto, y los textos en inglés, el de imprenta.
            '’' => '\'',
            otro => otro,
        })
        .collect()
}

/// Ruta para enseñar: la carpeta personal se escribe `~`.
pub fn ruta_visible(ruta: &std::path::Path) -> String {
    let entera = ruta.display().to_string();
    match std::env::var("HOME") {
        Ok(casa) if !casa.is_empty() && ruta.starts_with(&casa) => entera.replacen(&casa, "~", 1),
        _ => entera,
    }
}

/// Una carpeta, como la nombra el Finder: «Descargas › Undaload › Series».
pub fn en_que_carpeta(ruta: &std::path::Path) -> String {
    let casa = std::env::var_os("HOME").map(std::path::PathBuf::from);
    let (dentro, de_casa) = match casa.as_deref().and_then(|c| ruta.strip_prefix(c).ok()) {
        Some(dentro) => (dentro, true),
        None => (
            ruta.strip_prefix("/Volumes")
                .or_else(|_| ruta.strip_prefix("/"))
                .unwrap_or(ruta),
            false,
        ),
    };
    let nombres: Vec<String> = dentro
        .components()
        .enumerate()
        .map(|(n, c)| match c.as_os_str().to_string_lossy() {
            c if n == 0 && de_casa => como_en_el_finder(&c).to_owned(),
            c if n == 0 && c == "Applications" => t!("Aplicaciones").to_owned(),
            c => c.into_owned(),
        })
        .collect();
    if nombres.is_empty() {
        return if de_casa {
            t!("tu carpeta personal").to_owned()
        } else {
            ruta_visible(ruta)
        };
    }
    nombres.join(" › ")
}

/// macOS traduce las de casa, y en el disco siguen en inglés.
fn como_en_el_finder(carpeta: &str) -> &str {
    match carpeta {
        "Downloads" => t!("Descargas"),
        "Documents" => t!("Documentos"),
        "Desktop" => t!("Escritorio"),
        "Movies" => t!("Películas"),
        "Music" => t!("Música"),
        "Pictures" => t!("Imágenes"),
        otra => otra,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use undaload_idioma::Idioma;

    #[test]
    fn un_nombre_propio_no_se_pone_en_minuscula() {
        for igual in [
            "Undine está lista",
            "VPN y proxy",
            "Undaload en el Mac",
            "HDR",
        ] {
            assert_eq!(minuscula(igual), igual);
        }
        assert_eq!(minuscula("A la Papelera"), "a la Papelera");
        assert_eq!(minuscula("Índice"), "índice");
        let en = |t: &str| undaload_idioma::con(Idioma::Ingles, || minuscula(t));
        assert_eq!(en("I’ll be back"), "I’ll be back");
        assert_eq!(en("In Spanish"), "in Spanish");
    }

    #[test]
    fn una_carpeta_se_dice_como_la_nombra_el_finder() {
        let casa = std::path::PathBuf::from(std::env::var_os("HOME").expect("casa"));
        let dice = |r: &str| en_que_carpeta(&casa.join(r));
        assert_eq!(
            dice("Downloads/Undaload/Series"),
            "Descargas › Undaload › Series"
        );
        assert_eq!(dice("Movies"), "Películas");
        assert_eq!(
            en_que_carpeta(std::path::Path::new("/Volumes/Cine/Series")),
            "Cine › Series"
        );
        assert_eq!(
            en_que_carpeta(std::path::Path::new("/Applications")),
            "Aplicaciones"
        );
    }

    /// Un archivo hecho en un Mac de antes, o sacado de un zip, trae la tilde aparte de su letra. Al buscarlo por su
    /// nombre no salía.
    #[test]
    fn a_bulto_no_se_presume_de_exacto() {
        let dice = |mb: u64| a_bulto(mb * 1_000_000).replace('\u{a0}', " ");
        assert_eq!(dice(701), "700 MB");
        assert_eq!(dice(726), "750 MB");
        assert_eq!(dice(1_093), "1,1 GB");
        assert_eq!(dice(12), "12 MB");
        // Una lista que dice un disparate no tira la app.
        assert_eq!(a_bulto(u64::MAX), tamano(u64::MAX));
    }

    #[test]
    fn una_tilde_aparte_de_su_letra_es_la_misma() {
        for (junta, aparte) in [
            ("Canción", "Cancio\u{301}n"),
            ("El Señor", "El Sen\u{303}or"),
            ("Björk", "Bjo\u{308}rk"),
            ("Pingüino", "Pingu\u{308}ino"),
        ] {
            assert_ne!(junta, aparte);
            assert_eq!(llano(junta), llano(aparte), "{junta}");
        }
        assert!(llano("sen\u{303}or").contains('ñ'), "la eñe no es una ene");
        assert_eq!(llano("Don’t"), llano("don't"));
    }

    #[test]
    fn un_nombre_de_fuera_no_esconde_lo_que_es() {
        assert_eq!(de_fuera("canción – 七.txt"), "canción – 七.txt");
        assert_eq!(de_fuera("a\u{202e}gnp.exe"), "a\u{fffd}gnp.exe");
        assert_eq!(de_fuera("c\u{7}\n.txt"), "c\u{fffd}\u{fffd}.txt");
        assert_eq!(de_fuera("\u{2067}a\u{2069}.txt"), "\u{fffd}a\u{fffd}.txt");
        // En persa, en árabe y en hebreo son parte de cómo se escribe, y un emoji de familia va unido con U+200D.
        for suyo in [
            "می\u{200c}خواهم.txt",
            "\u{200f}تقرير (1)\u{200f}.pdf",
            "שלום\u{200e} 2024.docx",
            "👩\u{200d}👧.png",
        ] {
            assert_eq!(de_fuera(suyo), suyo);
        }
    }

    #[test]
    fn los_decimales_redondos_no_llevan_coma() {
        assert_eq!(decimal(2.0), "2");
        assert_eq!(decimal(1.5), "1,5");
        assert_eq!(decimal(0.04), "0");
    }

    #[test]
    fn los_nombres_de_archivo_se_leen_como_titulos() {
        assert_eq!(
            titulo("Night_of_the_Living_Dead"),
            "Night of the Living Dead"
        );
        assert_eq!(
            titulo("The.General.1926.1080p.x265"),
            "The General 1926 1080p x265"
        );
        assert_eq!(titulo("modelo-v1.5.gguf"), "modelo-v1.5.gguf");
        assert_eq!(titulo("Cosmos.Laundromat"), "Cosmos Laundromat");
        assert_eq!(titulo("nota.txt"), "nota.txt");
        assert_eq!(
            titulo("OBS-Studio-33.0.3-macOS-Apple.dmg"),
            "OBS-Studio-33.0.3-macOS-Apple.dmg"
        );
        assert_eq!(titulo("foto\u{202e}gpj.app"), "fotogpj.app");
        assert_eq!(titulo("Metrópolis (1927) v.o."), "Metrópolis (1927) v.o.");
    }

    #[test]
    fn las_cifras_se_leen_en_espanol() {
        assert_eq!(tamano(0), "0 B");
        assert_eq!(tamano(1_536), "2 KB");
        assert_eq!(tamano(25_123_456_789), "25,1 GB");
        assert_eq!(tamano(10_000_000_000), "10 GB");
        assert_eq!(tamano(4_960_000_000), "5 GB", "4,96 no es «5,0»");
        assert_eq!(tamano(999_999_999), "1 GB", "nunca «1000 MB»");
        assert_eq!(velocidad(3_355_443), "3,4 MB/s");
        assert_eq!(tope(512 << 10), "512 KB/s");
        assert_eq!(tope(5 << 20), "5 MB/s");
        assert_eq!(duracion(59), "59 s");
        assert_eq!(duracion(11_100), "3 h 05 min");
        assert_eq!(cantidad(1_204), "1.204");
        assert_eq!(cantidad(1_234_567), "1.234.567");
        assert_eq!(cantidad(7), "7");
    }

    #[test]
    fn la_cifra_y_su_unidad_van_juntas() {
        assert_eq!(
            juntas("8 % de 7 GB · 1,2 MB/s · quedan 1 h 32 min"),
            "8\u{a0}% de 7\u{a0}GB · 1,2\u{a0}MB/s · quedan\u{a0}1\u{a0}h\u{a0}32\u{a0}min"
        );
        assert_eq!(
            juntas("se descargan 21,6 GB."),
            "se descargan 21,6\u{a0}GB."
        );
        assert_eq!(juntas("Los 3 de siempre"), "Los 3 de siempre");
        assert_eq!(
            juntas("pedida 37 veces, 2 descargándola ahora, 5 esperando"),
            "pedida 37\u{a0}veces, 2\u{a0}descargándola ahora, 5\u{a0}esperando"
        );
        assert_eq!(
            juntas("Mast needs macOS 27. El asistente, macOS 26.0 o posterior"),
            "Mast needs macOS\u{a0}27. El asistente, macOS\u{a0}26.0 o posterior"
        );
        assert_eq!(
            juntas("Hace falta un macOS más nuevo"),
            "Hace falta un macOS más\u{a0}nuevo"
        );
        assert_eq!(
            juntas("desde 2015 · 3 temporadas · Drama"),
            "desde 2015 · 3\u{a0}temporadas · Drama"
        );
        assert_eq!(
            juntas("Completa · 18,2 GB · la comparten 56"),
            "Completa · 18,2\u{a0}GB · la\u{a0}comparten\u{a0}56"
        );
        assert_eq!(
            juntas("18,2 GB · 56 personas la comparten"),
            "18,2\u{a0}GB · 56\u{a0}personas la\u{a0}comparten"
        );
        assert_eq!(
            juntas("1,2 MB/s\nquedan 4 min"),
            "1,2\u{a0}MB/s\nquedan\u{a0}4\u{a0}min"
        );
    }

    #[test]
    fn un_nombre_largo_se_parte_por_sus_signos() {
        assert_eq!(
            partible("Una_recopilación_larguísima v1.5"),
            "Una_\u{200b}recopilación_\u{200b}larguísima v1.5"
        );
    }

    #[test]
    fn la_fecha_sale_de_unix() {
        assert_eq!(fecha_sin_hora(0), "1 ene 1970");
        assert_eq!(fecha_sin_hora(1_709_164_800), "29 feb 2024");
        assert_eq!(fecha_sin_hora(1_797_811_200), "21 dic 2026");
        assert_eq!(dia_sin_hora(1_797_811_200), "21 dic");
        assert_eq!(mes_sin_hora(1_797_811_200), "Diciembre de 2026");
    }

    #[test]
    fn cada_idioma_escribe_las_cifras_y_las_fechas_a_su_manera() {
        let todo = || {
            [
                tamano(25_123_456_789),
                cantidad(1_204),
                decimal(1.5),
                duracion(11_100),
                duracion(200_000),
                fecha_sin_hora(1_797_811_200),
                dia_sin_hora(1_797_811_200),
                mes_sin_hora(1_797_811_200),
                enumerar(&["Ana", "Luis", "Inés"]),
                juntas(&format!("8 % · {}", duracion(720))),
            ]
        };
        assert_eq!(todo()[8], "Ana, Luis e Inés");
        assert_eq!(
            undaload_idioma::con(Idioma::Ingles, todo),
            [
                "25.1 GB",
                "1,204",
                "1.5",
                "3 h 05 min",
                "2 d",
                "Dec 21, 2026",
                "Dec 21",
                "December 2026",
                "Ana, Luis and Inés",
                "8\u{a0}% · 12\u{a0}min",
            ]
        );
        assert_eq!(
            undaload_idioma::con(Idioma::Chino, todo),
            [
                "25.1 GB",
                "1,204",
                "1.5",
                "3 小时 05 分",
                "2 天",
                "2026/12/21",
                "12月21日",
                "2026年12月",
                "Ana、Luis和Inés",
                "8\u{a0}% · 12\u{a0}分钟",
            ]
        );
    }

    #[test]
    fn titulo_conserva_cuantizaciones_con_guion_bajo() {
        assert_eq!(
            titulo("Qwen4-35B-A3B-Q4_K_M.gguf"),
            "Qwen4-35B-A3B-Q4_K_M.gguf"
        );
        assert_eq!(
            titulo("modelo_libre_Q4_K_M.gguf"),
            "modelo libre Q4_K_M.gguf"
        );
        assert_eq!(titulo("otra_prueba_Q8_0.gguf"), "otra prueba Q8_0.gguf");
        assert_eq!(titulo("Llama_IQ3_XXS.gguf"), "Llama IQ3_XXS.gguf");
        assert_eq!(titulo("La_Q_de_quien.mkv"), "La Q de quien.mkv");
    }

    /// Una conversación de esta madrugada decía el día de ayer: se contaba en hora universal.
    #[test]
    fn el_dia_es_el_de_este_mac_aunque_sea_de_noche() {
        // Media tarde del 26 en hora universal: ningún cambio de hora anda cerca.
        let (_, hora) = dia_de_aqui(1_798_300_800);
        let (h, m) = hora.split_once(':').expect("con minutos");
        let desde_las_doce =
            h.parse::<i64>().expect("h") * 3_600 + m.parse::<i64>().expect("m") * 60;
        let doce = 1_798_300_800 - desde_las_doce;
        let (hoy, _) = dia_de_aqui(doce);
        assert_eq!(dia_de_aqui(doce + 60), (hoy, "0:01".to_owned()));
        assert_eq!(dia_de_aqui(doce - 60), (hoy - 1, "23:59".to_owned()));
        assert_eq!(fecha(doce + 60), fecha(doce + 86_340));
        assert_ne!(fecha(doce - 60), fecha(doce));
    }

    /// La fecha se contaba en hora universal y la hora en la de aquí: un fallo de las 0:30 salía con el día de ayer.
    #[test]
    fn el_dia_y_la_hora_son_del_mismo_reloj_en_cualquier_sitio() {
        // La zona es de todo el proceso: cada una va en el suyo.
        for zona in ZONAS {
            let suyo = std::process::Command::new(std::env::current_exe().expect("esta prueba"))
                .args(["--exact", "formato::tests::en_una_zona", "--ignored"])
                .env("TZ", zona)
                .output()
                .expect("se abre");
            let dicho = String::from_utf8_lossy(&suyo.stdout);
            assert!(
                suyo.status.success() && dicho.contains("1 passed"),
                "{zona}: {dicho}"
            );
        }
    }

    const ZONAS: [&str; 4] = [
        "Europe/Madrid",
        "America/Los_Angeles",
        "Asia/Kolkata",
        "Pacific/Auckland",
    ];

    #[test]
    #[ignore = "la abre la de arriba, con su zona"]
    fn en_una_zona() {
        let zona = std::env::var("TZ").expect("la pone la de arriba");
        assert!(ZONAS.contains(&zona.as_str()));
        // Todo 2026 de media en media hora, y un segundo antes de cada una: van las medianoches y los dos cambios de hora.
        for unix in (1_767_139_200..1_798_848_000)
            .step_by(1_800)
            .flat_map(|t| [t - 1, t])
        {
            // SAFETY: `libc::tm` son enteros y un puntero que `localtime_r` rellena; a cero es un valor válido.
            let mut t: libc::tm = unsafe { std::mem::zeroed() };
            // SAFETY: los dos punteros son de variables locales que viven durante la llamada.
            unsafe { libc::localtime_r(&raw const unix, &raw mut t) };
            let (ano, mes, dia_) = (t.tm_year + 1900, t.tm_mon + 1, t.tm_mday);
            let hora = format!("{}:{:02}", t.tm_hour, t.tm_min);
            let suya = undaload_idioma::fecha(ano.into(), mes as usize, dia_.into());
            assert_eq!(fecha(unix), suya, "{unix}");
            assert_eq!(fecha_y_hora(unix), format!("{suya}, {hora}"), "{unix}");
            assert_eq!(dia(unix), undaload_idioma::dia(mes as usize, dia_.into()));
            assert_eq!(
                dia_y_hora(unix),
                (format!("{ano}-{mes:02}-{dia_:02}"), hora),
                "{unix}"
            );
        }
        // Un día sin hora es el mismo en todas.
        assert_eq!(fecha_publicada(1_797_811_200), "21 dic 2026");
        if zona == "Europe/Madrid" {
            for (unix, dicho) in [
                (1_798_325_999, "26 dic 2026, 23:59"),
                (1_798_326_000, "27 dic 2026, 0:00"),
                // De las 2 se pasa a las 3, y en octubre las 2 y media son dos veces.
                (1_774_745_999, "29 mar 2026, 1:59"),
                (1_774_746_000, "29 mar 2026, 3:00"),
                (1_774_821_599, "29 mar 2026, 23:59"),
                (1_774_821_600, "30 mar 2026, 0:00"),
                (1_792_888_200, "25 oct 2026, 2:30"),
                (1_792_891_800, "25 oct 2026, 2:30"),
                (1_792_969_199, "25 oct 2026, 23:59"),
                (1_792_969_200, "26 oct 2026, 0:00"),
            ] {
                assert_eq!(fecha_y_hora(unix), dicho, "{unix}");
            }
        }
    }
}
