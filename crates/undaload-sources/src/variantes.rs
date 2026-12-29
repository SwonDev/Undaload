//! Otras maneras de escribir lo mismo. Muchas fuentes comparan letra a letra: con «metrópolis» no dan
//! nada y con «metropolis», noventa. Primero se pregunta lo escrito tal cual; esto es para cuando da poco.

use crate::rank;

/// Las que se prueban como mucho: cada una es otra pregunta a la fuente.
const MAXIMO: usize = 3;

/// A partir de tantas palabras con contenido lo escrito es una descripción y no un nombre.
const LARGA: usize = 6;

/// Las variantes de `texto`, de la que menos cambia a la que más, sin repetir ni la propia consulta. Con
/// `nada`, porque la fuente no ha dado nada, también las que cambian las palabras. `junta`, si dos pueden escribirse en una:
/// los programas lo hacen, y una película o una canción, no.
#[must_use]
pub fn de(texto: &str, nada: bool, junta: bool) -> Vec<String> {
    let llano = rank::plegar(texto).to_lowercase();
    let palabras: Vec<&str> = llano.split_whitespace().collect();
    if palabras.is_empty() {
        return Vec::new();
    }
    if let Some(nombre) = nombre_dentro(texto) {
        return vec![rank::plegar(&nombre)];
    }
    let mut salida: Vec<String> = Vec::new();
    let mut anotar = |otra: Option<String>| {
        if let Some(otra) = otra
            && !otra.is_empty()
            && !otra.eq_ignore_ascii_case(texto)
            && !salida.contains(&otra)
        {
            salida.push(otra);
        }
    };
    anotar(Some(palabras.join(" ")));
    anotar(cambiar(&palabras, otro_numero));
    anotar(sin_guiones(&palabras));
    if nada {
        anotar(sin_lo_de_mas(&palabras));
        anotar(juntas(&palabras).filter(|_| junta));
        anotar(en_otro_numero(&palabras));
    }
    salida.truncate(MAXIMO);
    salida
}

/// Lo que se le dice a un buscador y no es de ningún título: «descargar libreoffice gratis», «blender última versión», «vlc para
/// mac». Solo cuando no ha salido nada: «Bajar al moro» es una película, y buscándola tal cual aparece.
fn sin_lo_de_mas(palabras: &[&str]) -> Option<String> {
    const DELANTE: [&str; 9] = [
        "descargar",
        "descarga",
        "descargarme",
        "bajar",
        "bajarme",
        "buscar",
        "download",
        "下载",
        "免费",
    ];
    const DETRAS: [&str; 26] = [
        "ultima version",
        "latest version",
        "free download",
        "full version",
        "para macos",
        "para mac",
        "for macos",
        "for mac",
        "para windows",
        "for windows",
        "para linux",
        "for linux",
        "en linea",
        "gratis",
        "gratuito",
        "gratuita",
        "download",
        "torrent",
        "online",
        "macos",
        "mac",
        "windows",
        "linux",
        "最新版",
        "免费",
        "下载",
    ];
    let mut quedan = palabras;
    // Siempre queda algo que buscar, y que diga algo.
    let dice = |p: &[&str]| p.iter().any(|w| !rank::es_vacia(w));
    while let [primera, resto @ ..] = quedan
        && DELANTE.contains(primera)
        && dice(resto)
    {
        quedan = resto;
    }
    while let Some(n) = DETRAS.iter().find_map(|frase| {
        let suyas: Vec<&str> = frase.split(' ').collect();
        let n = quedan.len().checked_sub(suyas.len())?;
        (quedan[n..] == suyas[..] && dice(&quedan[..n])).then_some(n)
    }) {
        quedan = &quedan[..n];
    }
    // «Don Quijote 1605»: el año de la obra no lo pone casi nadie. Uno que no ha llegado es del título: «Blade Runner 2049».
    if let [antes @ .., fin] = quedan
        && fin.len() == 4
        && fin
            .parse::<u16>()
            .is_ok_and(|a| (1400..=este_año()).contains(&a))
        && dice(antes)
    {
        quedan = antes;
    }
    (quedan.len() < palabras.len()).then(|| quedan.join(" "))
}

fn este_año() -> u16 {
    const DE_UN_AÑO: u64 = 31_556_952;
    let van = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    van.ok()
        .and_then(|d| u16::try_from(1970 + d.as_secs() / DE_UN_AÑO).ok())
        .unwrap_or(1970)
}

/// La frase con las palabras que `otra` sepa cambiar, si cambia alguna.
fn cambiar(palabras: &[&str], otra: impl Fn(usize, &str) -> Option<String>) -> Option<String> {
    let mut alguna = false;
    let nuevas: Vec<String> = palabras
        .iter()
        .enumerate()
        .map(|(i, p)| {
            otra(i, p).map_or_else(
                || (*p).to_owned(),
                |n| {
                    alguna = true;
                    n
                },
            )
        })
        .collect();
    alguna.then(|| nuevas.join(" "))
}

/// «Rocky 4» y «Rocky IV». Nunca la primera palabra: «4 bodas y un funeral» es un título.
fn otro_numero(i: usize, palabra: &str) -> Option<String> {
    if i == 0 {
        return None;
    }
    match palabra.parse::<u32>() {
        Ok(n) if !palabra.starts_with('0') => rank::a_romano(n).map(str::to_owned),
        Ok(_) => None,
        Err(_) => rank::de_romano(palabra).map(|n| n.to_string()),
    }
}

/// «Spider-Man» se escribe también «Spiderman».
fn sin_guiones(palabras: &[&str]) -> Option<String> {
    cambiar(palabras, |_, p| {
        let trozos: Vec<&str> = p.split('-').collect();
        let de_letras = |t: &&str| t.len() > 2 && t.chars().all(char::is_alphabetic);
        (trozos.len() == 2 && trozos.iter().all(de_letras)).then(|| trozos.concat())
    })
}

/// «Libre office» se escribe «LibreOffice».
fn juntas(palabras: &[&str]) -> Option<String> {
    let [una, otra] = palabras else { return None };
    let sirve = |p: &str| p.len() > 2 && p.chars().all(char::is_alphabetic) && !rank::es_vacia(p);
    (sirve(una) && sirve(otra)).then(|| format!("{una}{otra}"))
}

/// «Episodio nacional» y «episodios nacionales», «sirenas» y «sirena». Solo de nombres sueltos: con un artículo o un
/// pronombre dentro es un título, y «leaves me alones» no es el de nada. A cada palabra cambiada le sigue su pareja, o se deja.
fn en_otro_numero(palabras: &[&str]) -> Option<String> {
    let letras = |p: &&str| p.chars().all(|c| c.is_ascii_alphabetic());
    if !palabras.iter().all(letras) || palabras.iter().any(|p| rank::es_vacia(p)) {
        return None;
    }
    if palabras.iter().any(|p| p.ends_with('s')) {
        let todas = palabras
            .iter()
            .all(|p| !p.ends_with('s') || en_singular(p).is_some());
        return cambiar(palabras, |_, p| en_singular(p)).filter(|_| todas);
    }
    // De una sola palabra no se sabe si es un nombre propio: «Sintel» no tiene plural. Y así acaban en castellano.
    let de_aqui = palabras.len() > 1 && palabras[0].ends_with(['a', 'o']);
    let plurales: Option<Vec<String>> = palabras.iter().map(|p| en_plural(p)).collect();
    plurales.filter(|_| de_aqui).map(|p| p.join(" "))
}

const CON_ES: [char; 4] = ['l', 'n', 'r', 'd'];

fn en_singular(palabra: &str) -> Option<String> {
    if palabra.len() < 4 {
        return None;
    }
    if let Some(raiz) = palabra.strip_suffix("es").filter(|r| r.ends_with(CON_ES)) {
        return Some(raiz.to_owned());
    }
    let raiz = palabra.strip_suffix('s')?;
    raiz.ends_with(['a', 'e', 'o']).then(|| raiz.to_owned())
}

fn en_plural(palabra: &str) -> Option<String> {
    if palabra.len() < 4 {
        return None;
    }
    if palabra.ends_with(['a', 'e', 'o']) {
        return Some(format!("{palabra}s"));
    }
    palabra.ends_with(CON_ES).then(|| format!("{palabra}es"))
}

/// El nombre que hay dentro de una descripción larga: lo que va entre comillas, lo que sigue a los dos
/// puntos del final o, si no, los nombres propios seguidos.
#[must_use]
pub fn nombre_dentro(texto: &str) -> Option<String> {
    if rank::palabras_clave(texto).len() <= LARGA {
        return None;
    }
    entre_comillas(texto)
        .or_else(|| {
            let (_, final_) = texto.rsplit_once(": ")?;
            breve(final_)
        })
        .or_else(|| nombres_propios(texto))
}

fn breve(texto: &str) -> Option<String> {
    let limpio = texto.trim().trim_end_matches(['.', '!', '?']).trim();
    let n = rank::palabras_clave(limpio).len();
    (!limpio.is_empty() && (1..=LARGA).contains(&n)).then(|| limpio.to_owned())
}

fn entre_comillas(texto: &str) -> Option<String> {
    [('«', '»'), ('“', '”'), ('"', '"')]
        .into_iter()
        .find_map(|(abre, cierra)| {
            let (_, resto) = texto.split_once(abre)?;
            breve(resto.split_once(cierra)?.0)
        })
}

/// La tira más larga de palabras con mayúscula que no abra frase; a igual largo, la última. «De», «la»
/// o «the» pueden ir en medio.
fn nombres_propios(texto: &str) -> Option<String> {
    let mut mejor: Vec<&str> = Vec::new();
    let mut tira: Vec<&str> = Vec::new();
    let mut abre_frase = true;
    for palabra in texto.split_whitespace() {
        let limpia = palabra.trim_matches(|c: char| !c.is_alphanumeric());
        let mayuscula = limpia.chars().next().is_some_and(char::is_uppercase);
        if mayuscula && !abre_frase {
            tira.push(limpia);
        } else if tira.is_empty() || !rank::es_vacia(limpia) {
            tira.clear();
        } else {
            tira.push(limpia);
        }
        let util = tira
            .iter()
            .rposition(|p| !rank::es_vacia(p))
            .map_or(0, |i| i + 1);
        if util > 0 && util >= mejor.len() {
            mejor = tira[..util].to_vec();
        }
        abre_frase = palabra.ends_with(['.', '!', '?', ':']);
        if palabra.ends_with([',', '.', ';', ':', '!', '?']) {
            tira.clear();
        }
    }
    (!mejor.is_empty()).then(|| mejor.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pocas_y_buenas() {
        for (texto, esperadas) in [
            ("metrópolis", &["metropolis"][..]),
            ("rocky 4", &["rocky iv"]),
            ("Rocky IV", &["rocky 4"]),
            ("spider-man", &["spiderman"]),
            ("libre office", &["libreoffice"]),
            (
                "episodio nacional",
                &["episodionacional", "episodios nacionales"],
            ),
            ("sintel", &[]),
            ("sirenas", &["sirena"]),
            // Lo que no se llama así en ningún sitio no se pregunta.
            ("Leave the World Behind", &[]),
            ("Leave Me Alone", &[]),
            ("Go Set a Watchman", &[]),
            ("Where'd You Go, Bernadette", &[]),
            ("La casa de papel", &[]),
            ("ENP", &[]),
            ("C", &[]),
            ("R", &[]),
            ("1984", &[]),
            ("2001 odisea", &[]),
            ("", &[]),
        ] {
            assert_eq!(de(texto, true, true), esperadas, "{texto}");
        }
        assert!(de("libre office", false, true).is_empty(), "ya dio algo");
        for obra in ["Get Out", "Fix You"] {
            assert!(de(obra, true, false).is_empty(), "{obra}");
        }
        assert_eq!(de("metrópolis", false, false), ["metropolis"]);
        assert!(de("los niños héroes de 1847 ii", true, true).len() <= MAXIMO);
    }

    #[test]
    fn sin_nada_se_prueba_sin_lo_que_sobra() {
        for (escrito, queda) in [
            ("Descargar LibreOffice gratis", "libreoffice"),
            ("blender última versión", "blender"),
            ("vlc para mac", "vlc"),
            ("download blender for mac free download", "blender"),
            ("don quijote de la mancha 1605", "don quijote de la mancha"),
            ("bajar al moro", "al moro"),
        ] {
            let salen = de(escrito, true, false);
            assert!(salen.iter().any(|v| v == queda), "{escrito}: {salen:?}");
            // Si ya ha salido algo, no se cambia lo que ha escrito.
            assert!(
                !de(escrito, false, false).iter().any(|v| v == queda),
                "{escrito}"
            );
        }
        for tal_cual in [
            "gratis",
            "mac",
            "1984",
            "download",
            "linux mint",
            "2001 odisea",
            "born free",
            "blade runner 2049",
        ] {
            let salen = de(tal_cual, true, false);
            assert!(
                salen
                    .iter()
                    .all(|v| v.split(' ').count() >= tal_cual.split(' ').count()),
                "{salen:?}"
            );
        }
    }

    #[test]
    fn de_una_descripcion_larga_sale_el_nombre() {
        let orlok = "quiero encontrar una película antigua muda en blanco y negro sobre un vampiro \
                     llamado conde Orlok, dirigida por Murnau en Alemania durante los años veinte: \
                     Nosferatu";
        assert_eq!(nombre_dentro(orlok).as_deref(), Some("Nosferatu"));
        assert_eq!(de(orlok, false, false), ["Nosferatu"]);
        assert_eq!(
            nombre_dentro("busco la película antigua «El hombre mosca» que vi de pequeño en casa")
                .as_deref(),
            Some("El hombre mosca")
        );
        assert_eq!(
            nombre_dentro(
                "la novela larguísima sobre gigantes y molinos que escribió Miguel de Cervantes hace siglos"
            )
            .as_deref(),
            Some("Miguel de Cervantes")
        );
        // Un nombre corto no es una descripción, y sin nombres no se inventa ninguno.
        assert_eq!(nombre_dentro("El laberinto del fauno"), None);
        assert_eq!(
            nombre_dentro("una película antigua muda blanco negro vampiros castillos miedo"),
            None
        );
    }
}
