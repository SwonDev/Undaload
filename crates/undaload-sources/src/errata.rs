//! Erratas evidentes: «metropils» por «metrópolis». La corrección la propone Wikipedia y aquí se decide
//! si es de fiar; quien llama comprueba además que lo corregido sí da resultados.

use serde_json::Value;

use crate::magnet::encode_component;
use crate::net::{HttpTransport, Request, TransportError};
use crate::rank;

/// Una consulta corregida.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Correccion {
    /// Lo que se pregunta a las fuentes.
    pub consulta: String,
    /// Lo mismo como se escribe, con sus tildes.
    pub escrita: String,
}

/// Palabras de un nombre: en una frase, Wikipedia corrige lo que estaba bien.
const MAXIMO_DE_PALABRAS: usize = 5;

/// ¿Puede llevar `texto` una errata que se sepa corregir preguntando fuera?
#[must_use]
pub fn corregible(texto: &str) -> bool {
    corregible_hasta(texto, MAXIMO_DE_PALABRAS)
}

/// Lo mismo con lo que hay en el Mac. Ahí se compara con títulos enteros, y uno largo no es una frase: «Alicia en el país de las
/// maravillas».
#[must_use]
pub fn corregible_aqui(texto: &str) -> bool {
    corregible_hasta(texto, 12)
}

fn corregible_hasta(texto: &str, caben: usize) -> bool {
    let palabras = rank::tokens(texto);
    (1..=caben).contains(&palabras.len())
        // Con otra al lado que lo confirme, basta con cuatro: «asro boy».
        && palabras
            .iter()
            .any(|p| p.len() > if palabras.len() > 1 { 3 } else { 4 } && de_letras(p))
}

fn de_letras(palabra: &str) -> bool {
    palabra.bytes().all(|b| b.is_ascii_alphabetic())
}

/// Letras cambiadas de más que puede llevar una palabra.
pub(crate) const CAMBIOS: usize = 2;

/// Lo que propone Wikipedia, sin comprobar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Propuesta {
    /// Lo que se pregunta a las fuentes, sin tildes.
    pub consulta: String,
    /// De qué Wikipedia ha salido.
    lengua: &'static str,
    /// Con sus tildes, si ha venido así.
    escrita: Option<String>,
}

impl Propuesta {
    /// La que ya se sabe cómo se escribe.
    #[must_use]
    pub fn sabida(c: Correccion) -> Self {
        Self {
            consulta: c.consulta,
            lengua: "es",
            escrita: Some(c.escrita),
        }
    }
}

/// Pregunta a Wikipedia si `texto` se escribe de otra manera.
///
/// Primero, los títulos que completan lo escrito, que admiten una letra mal: con una pregunta basta casi siempre, y ya
/// traen sus tildes. Si ninguno vale, lo que propone su buscador, que se satura a menudo: a la española y, si no propone
/// nada a una sola letra, a la inglesa. Vale la más parecida: por «audacty», una dice «audaces» y la otra, «audacity».
///
/// Se le pregunta de dos en dos segundos: son tres preguntas como mucho, y las tildes van aparte ([`con_tildes`]).
///
/// # Errors
/// Los de la red, o que ninguna de las dos se entienda.
pub async fn corregir(
    transporte: &dyn HttpTransport,
    texto: &str,
) -> Result<Option<Propuesta>, TransportError> {
    let q = encode_component(texto.trim());
    let mut fallo = None;
    let url = format!(
        "https://es.wikipedia.org/w/api.php?action=opensearch&search={q}&limit=10&profile=fuzzy&format=json"
    );
    match pedir(transporte, url)
        .await
        .map(|c| en_los_titulos(&c, texto))
    {
        // Hay un artículo que se llama como lo escrito: no es una errata.
        Ok(Titulos::Igual) => return Ok(None),
        Ok(Titulos::Parecido(propuesta)) => return Ok(Some(propuesta)),
        Ok(Titulos::Ninguno) => {}
        Err(error) => fallo = Some(error),
    }
    let mut mejor: Option<(usize, Propuesta)> = None;
    for lengua in ["es", "en"] {
        let url = format!(
            "https://{lengua}.wikipedia.org/w/api.php?action=query&list=search&srsearch={q}&srlimit=1&srinfo=suggestion&srprop=&format=json&maxlag=5"
        );
        let cuerpo = match pedir(transporte, url).await {
            Ok(cuerpo) => cuerpo,
            Err(error) => {
                fallo = Some(error);
                continue;
            }
        };
        let Some(consulta) = leer_sugerencia(&cuerpo).filter(|s| es_evidente(texto, s)) else {
            continue;
        };
        let lejos = letras_cambiadas(texto, &consulta);
        if mejor.as_ref().is_none_or(|(antes, _)| lejos < *antes) {
            let propuesta = Propuesta {
                consulta,
                lengua,
                escrita: None,
            };
            mejor = Some((lejos, propuesta));
        }
        if lejos <= 1 {
            break;
        }
    }
    match (mejor, fallo) {
        (Some((_, propuesta)), _) => Ok(Some(propuesta)),
        (None, Some(fallo)) => Err(fallo),
        (None, None) => Ok(None),
    }
}

/// La propuesta, como se escribe. Si no se puede saber, sin tildes: con eso ya se busca.
pub async fn con_tildes(transporte: &dyn HttpTransport, propuesta: Propuesta) -> Correccion {
    let Propuesta {
        consulta,
        lengua,
        escrita,
    } = propuesta;
    if let Some(escrita) = escrita {
        return Correccion { consulta, escrita };
    }
    let url = format!(
        "https://{lengua}.wikipedia.org/w/api.php?action=opensearch&search={}&limit=5&format=json&maxlag=5",
        encode_component(&consulta)
    );
    let escrita = pedir(transporte, url)
        .await
        .ok()
        .and_then(|cuerpo| con_sus_tildes(&cuerpo, &consulta));
    Correccion {
        escrita: escrita.unwrap_or_else(|| consulta.clone()),
        consulta,
    }
}

/// Cuántas letras las separan, palabra a palabra.
pub(crate) fn letras_cambiadas(texto: &str, sugerida: &str) -> usize {
    let (suyas, otras) = (rank::tokens(texto), rank::tokens(sugerida));
    let pares = suyas.iter().zip(&otras);
    pares.map(|(a, b)| distancia(a, b)).sum()
}

/// De dos maneras de corregirlo, la que cambia menos letras. Si cambian las mismas, la primera.
#[must_use]
pub fn la_mas_cercana(texto: &str, una: Correccion, otra: Option<&Correccion>) -> Correccion {
    let cambia = |c: &Correccion| letras_cambiadas(texto, &c.consulta);
    match otra {
        Some(otra) if cambia(otra) < cambia(&una) => otra.clone(),
        _ => una,
    }
}

/// Cuántas letras de las escritas no están en la otra, palabra a palabra.
fn letras_perdidas(texto: &str, sugerida: &str) -> usize {
    let (suyas, otras) = (rank::tokens(texto), rank::tokens(sugerida));
    let pares = suyas.iter().zip(&otras);
    pares
        .map(|(a, b)| {
            let mut quedan = b.as_bytes().to_vec();
            a.bytes()
                .filter(|letra| {
                    let donde = quedan.iter().position(|otra| otra == letra);
                    donde.map(|i| quedan.swap_remove(i)).is_none()
                })
                .count()
        })
        .sum()
}

async fn pedir(transporte: &dyn HttpTransport, url: String) -> Result<String, TransportError> {
    let ua = vec![("User-Agent".to_owned(), crate::agente())];
    let respuesta = transporte.get(Request::get(url, ua)).await?;
    if respuesta.ok() {
        Ok(respuesta.body_text())
    } else {
        Err(TransportError::Other(format!(
            "wikipedia HTTP {}",
            respuesta.status
        )))
    }
}

fn leer_sugerencia(cuerpo: &str) -> Option<String> {
    let v: Value = serde_json::from_str(cuerpo).ok()?;
    let sugerida = v["query"]["searchinfo"]["suggestion"].as_str()?.trim();
    (!sugerida.is_empty() && sugerida.len() < 150).then(|| sugerida.to_owned())
}

/// Lo que hay de `texto` entre unos títulos.
enum Titulos {
    Igual,
    Parecido(Propuesta),
    Ninguno,
}

/// De los títulos que completan lo escrito, el que se quiso escribir: el de menos letras cambiadas y, a la par, el que
/// conserva más de las escritas. Con dos cambios tiene que conservarlas todas: «metropils» está igual de cerca de
/// «Metroplús» que de «Metrópolis», y solo en la segunda sigue su «i».
fn en_los_titulos(cuerpo: &str, texto: &str) -> Titulos {
    let escrito = rank::tokens(texto);
    let titulos = titulos(cuerpo);
    if titulos.iter().any(|t| rank::tokens(t) == escrito) {
        return Titulos::Igual;
    }
    titulos
        .into_iter()
        .filter(|t| es_evidente(texto, t))
        .map(|t| (letras_cambiadas(texto, &t), letras_perdidas(texto, &t), t))
        .filter(|(cambiadas, perdidas, _)| *cambiadas <= 1 || *perdidas == 0)
        .min_by_key(|(cambiadas, perdidas, _)| (*cambiadas, *perdidas))
        .map_or(Titulos::Ninguno, |(.., titulo)| {
            let consulta = rank::tokens(&titulo).join(" ");
            Titulos::Parecido(Propuesta {
                escrita: con_sus_tildes(cuerpo, &consulta),
                consulta,
                lengua: "es",
            })
        })
}

/// Los títulos de una respuesta, en minúsculas y sin lo que los distingue entre paréntesis.
fn titulos(cuerpo: &str) -> Vec<String> {
    let v: Value = serde_json::from_str(cuerpo).unwrap_or_default();
    let titulos = v[1].as_array().into_iter().flatten();
    titulos
        .filter_map(Value::as_str)
        .map(|titulo| titulo.split(" (").next().unwrap_or(titulo).to_lowercase())
        .collect()
}

/// El título de Wikipedia que dice lo mismo que `sugerida`, que viene sin tildes. Si hay varios, el que las
/// lleva: «Metrópolis (película de 1927)» antes que «Metropolis».
fn con_sus_tildes(cuerpo: &str, sugerida: &str) -> Option<String> {
    let buscada = rank::tokens(sugerida);
    titulos(cuerpo)
        .into_iter()
        .filter(|titulo| rank::tokens(titulo) == buscada)
        .min_by_key(|titulo| titulo.is_ascii())
}

/// ¿Es `sugerida` lo que se quiso escribir? Las mismas palabras y, en las que cambian, una letra; dos
/// si son largas. Wikipedia propone también «brenda» por «blendr» u «oriol» por «orlok».
#[must_use]
pub fn es_evidente(texto: &str, sugerida: &str) -> bool {
    let (suyas, otras) = (rank::tokens(texto), rank::tokens(sugerida));
    if suyas.len() != otras.len() {
        return false;
    }
    // Una de cuatro letras tiene muchas vecinas: solo si las demás son las mismas, y a una sola letra.
    let corta = if suyas.len() > 1 { 4 } else { 5 };
    let (mut cambios, mut cortas) = (0, 0);
    for (a, b) in suyas.iter().zip(&otras).filter(|(a, b)| a != b) {
        let admite = if a.len() > 6 { CAMBIOS } else { 1 };
        if a.len() < corta || !de_letras(a) || !de_letras(b) || distancia(a, b) > admite {
            return false;
        }
        cambios += 1;
        cortas += usize::from(a.len() < 5);
    }
    cambios == 1 || cortas == 0 && cambios == 2 && suyas.len() > 3
}

/// El nombre que se quiso escribir, entre los que ya se conocen en el Mac: los programas de un catálogo, lo que se tiene, lo que se
/// ha buscado. Si lo escrito es uno de ellos, o se queda igual de cerca de dos distintos, no se corrige.
#[must_use]
pub fn de_entre<'a>(
    escrito: &str,
    nombres: impl IntoIterator<Item = &'a str>,
) -> Option<Correccion> {
    if !corregible_aqui(escrito) {
        return None;
    }
    let pedidas = rank::tokens(escrito);
    // La primera letra casi nunca se falla, y así casi todos se descartan sin partirlos.
    let primera = pedidas.first()?.chars().next()?;
    let mut mejor: Option<(usize, Vec<String>, &str)> = None;
    let mut empate = false;
    for nombre in nombres {
        let empieza = rank::plegar(nombre.get(..nombre.ceil_char_boundary(4))?).to_lowercase();
        if !empieza.starts_with(primera)
            || nombre.len().abs_diff(escrito.len()) > CAMBIOS + nombre.len() / 4
        {
            continue;
        }
        let suyas = rank::tokens(nombre);
        if suyas == pedidas {
            return None;
        }
        if !es_evidente(escrito, nombre) {
            continue;
        }
        let lejos = letras_cambiadas(escrito, nombre);
        match &mejor {
            Some((ya, ..)) if *ya < lejos => {}
            Some((ya, otras, _)) if *ya == lejos => empate |= *otras != suyas,
            _ => (mejor, empate) = (Some((lejos, suyas, nombre)), false),
        }
    }
    let (_, suyas, nombre) = mejor.filter(|_| !empate)?;
    let consulta = suyas.join(" ");
    let vale = !rank::consulta_vetada(&consulta, None) && !rank::pide_adultos(&consulta);
    vale.then(|| Correccion {
        consulta,
        escrita: nombre.trim().to_owned(),
    })
}

/// Cuántas palabras pueden sobrar detrás de un título: quien la hizo, con su nombre o sin él.
pub(crate) const DETRAS: usize = 2;

/// «Nosferatu Murnau», «openttd team»: el nombre más largo de los que se conocen con el que empieza lo escrito, si detrás solo queda
/// quien la hizo. Para cuando no ha salido nada: ninguna copia lleva las dos cosas.
#[must_use]
pub fn empieza_por_uno<'a>(
    escrito: &str,
    nombres: impl IntoIterator<Item = &'a str>,
) -> Option<Correccion> {
    let pedidas = rank::tokens(escrito);
    let suyos = nombres.into_iter().filter_map(|nombre| {
        let suyas = rank::tokens(nombre);
        va_delante(&suyas, &pedidas).then_some((suyas, nombre))
    });
    let (suyas, nombre) = suyos.max_by_key(|(suyas, _)| suyas.len())?;
    let consulta = suyas.join(" ");
    let vale = !rank::consulta_vetada(&consulta, None) && !rank::pide_adultos(&consulta);
    vale.then(|| Correccion {
        consulta,
        escrita: nombre.trim().to_owned(),
    })
}

/// ¿Empieza `pedidas` por ese nombre, y lo que queda puede ser alguien?
pub(crate) fn va_delante(nombre: &[String], pedidas: &[String]) -> bool {
    let Some(resto) = pedidas.strip_prefix(nombre) else {
        return false;
    };
    let dice_algo = nombre.iter().any(|p| !rank::es_vacia(p));
    let de_nombre = |p: &String| p.len() > 1 && de_letras(p) && !rank::es_vacia(p);
    dice_algo && (1..=DETRAS).contains(&resto.len()) && resto.iter().all(de_nombre)
}

/// Letras que hay que poner, quitar, cambiar o intercambiar con la de al lado para ir de una a otra.
pub(crate) fn distancia(a: &str, b: &str) -> usize {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let ancho = b.len() + 1;
    let mut d = vec![0; (a.len() + 1) * ancho];
    for i in 0..=a.len() {
        for j in 0..=b.len() {
            d[i * ancho + j] = if i == 0 || j == 0 {
                i + j
            } else {
                let igual = usize::from(a[i - 1] != b[j - 1]);
                let mut menor = (d[(i - 1) * ancho + j] + 1)
                    .min(d[i * ancho + j - 1] + 1)
                    .min(d[(i - 1) * ancho + j - 1] + igual);
                if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                    menor = menor.min(d[(i - 2) * ancho + j - 2] + 1);
                }
                menor
            };
        }
    }
    d[a.len() * ancho + b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::Response;
    use async_trait::async_trait;

    #[test]
    fn delante_de_quien_la_hizo_esta_el_titulo() {
        let hay = [
            "Nosferatu",
            "OpenTTD",
            "Metropolis",
            "Metropolis Refound",
            "The General",
            "The",
        ];
        for (escrito, queda) in [
            ("nosferatu murnau", Some("Nosferatu")),
            ("Nosferatu F. W. Murnau", None),
            ("metropolis fritz lang", Some("Metropolis")),
            ("metropolis refound lang", Some("Metropolis Refound")),
            ("the general keaton", Some("The General")),
            ("openttd team", Some("OpenTTD")),
            ("nosferatu", None),
            ("nosferatu 1922", None),
            ("the keaton", None),
            ("nosferatu en la ciudad perdida", None),
        ] {
            let c = empieza_por_uno(escrito, hay);
            assert_eq!(c.map(|c| c.escrita).as_deref(), queda, "{escrito}");
        }
    }

    #[test]
    fn se_corrige_con_lo_que_ya_se_conoce() {
        let hay = [
            "Audacity",
            "Inkscape",
            "Blender",
            "Blended",
            "Krita",
            "Rita",
            "Astro Boy",
            "Linux Mint",
        ];
        for (escrito, queda) in [
            ("audaity", Some("Audacity")),
            ("inksape", Some("Inkscape")),
            ("asto boy", Some("Astro Boy")),
            ("astr boy", Some("Astro Boy")),
            ("linx mint", Some("Linux Mint")),
            ("audacity", None),
            // A la misma distancia de dos.
            ("blendex", None),
            ("krita", None),
            ("vlc", None),
        ] {
            let c = de_entre(escrito, hay);
            assert_eq!(c.as_ref().map(|c| c.escrita.as_str()), queda, "{escrito}");
        }
        assert_eq!(de_entre("audaity", hay).expect("está").consulta, "audacity");
    }

    #[test]
    fn solo_lo_evidente_se_corrige() {
        for (escrito, sugerida) in [
            ("metropils", "metropolis"),
            ("nosfertu", "nosferatu"),
            ("beatels", "beatles"),
            ("gerra de las galaxias", "guerra de las galaxias"),
            ("Métropils 1927", "metropolis 1927"),
        ] {
            assert!(es_evidente(escrito, sugerida), "{escrito}");
        }
        for (escrito, sugerida) in [
            ("blendr", "brenda"),
            ("pelicula muda orlok murnau", "pelicula muda oriol murray"),
            ("sintel", "sintel"),
            ("ubunto server", "ubuntu"),
            ("gta 5", "gta 6"),
            ("casa", "cosa"),
        ] {
            assert!(!es_evidente(escrito, sugerida), "{escrito}");
        }
    }

    #[test]
    fn hay_consultas_que_no_se_corrigen() {
        assert!(corregible("metropils"));
        assert!(corregible("asdkfjh qwoeiur zzxqv"));
        for texto in [
            "ENP",
            "C",
            "1984",
            "千と千尋",
            "",
            "una frase con más de cinco palabras largas",
        ] {
            assert!(!corregible(texto), "{texto}");
        }
    }

    /// Contesta según lo que se pida.
    struct Wikipedia(Vec<(&'static str, u16, &'static str)>);

    #[async_trait]
    impl HttpTransport for Wikipedia {
        async fn get(&self, request: Request) -> Result<Response, TransportError> {
            let (_, status, cuerpo) = self
                .0
                .iter()
                .find(|(trozo, ..)| request.url.contains(trozo))
                .ok_or_else(|| TransportError::Other("no se esperaba".to_owned()))?;
            Ok(Response {
                status: *status,
                headers: vec![],
                body: cuerpo.as_bytes().to_vec(),
            })
        }
    }

    async fn corregida(red: &Wikipedia, texto: &str) -> Correccion {
        let propuesta = corregir(red, texto).await.unwrap().unwrap();
        con_tildes(red, propuesta).await
    }

    const METROPOLIS: &str = r#"{"query":{"searchinfo":{"suggestion":"metropolis"}}}"#;

    #[tokio::test]
    async fn se_pregunta_lo_llano_y_se_ensena_con_tildes() {
        let red = Wikipedia(vec![
            ("es.wikipedia.org/w/api.php?action=query", 200, METROPOLIS),
            (
                "action=opensearch",
                200,
                r#"["metropolis",["Metropolis","Metrópolis (película de 1927)"]]"#,
            ),
        ]);
        let c = corregida(&red, "metropils").await;
        assert_eq!(
            (c.consulta.as_str(), c.escrita.as_str()),
            ("metropolis", "metrópolis")
        );
    }

    /// Lo que contesta de verdad a cada una, el 26 de diciembre de 2026: basta esa pregunta, aunque su buscador esté
    /// saturado.
    #[tokio::test]
    async fn los_titulos_que_completan_lo_escrito_bastan() {
        for (escrito, titulos, consulta, escrita) in [
            (
                "metropils",
                r#"["",["Metropolitano (Lima)","Metroplús","Metrópolis (película de 1927)","Metropolitan Railway"]]"#,
                "metropolis",
                "metrópolis",
            ),
            (
                "nosfertu",
                r#"["",["Nosferatu (película de 2024)","Nosferatu, eine Symphonie des Grauens"]]"#,
                "nosferatu",
                "nosferatu",
            ),
            (
                "blendr",
                r#"["",["Blender","Alexis Bledel","Blended","Blondie"]]"#,
                "blender",
                "blender",
            ),
            (
                "audacty",
                r#"["",["Audacity","Audaces (empresa)","Audacious Media Player"]]"#,
                "audacity",
                "audacity",
            ),
        ] {
            let red = Wikipedia(vec![(
                "es.wikipedia.org/w/api.php?action=opensearch",
                200,
                titulos,
            )]);
            let c = corregida(&red, escrito).await;
            assert_eq!(
                (c.consulta.as_str(), c.escrita.as_str()),
                (consulta, escrita)
            );
        }
    }

    /// Si hay un artículo que se llama así, no se pregunta más.
    #[tokio::test]
    async fn lo_que_tiene_su_articulo_no_es_una_errata() {
        let red = Wikipedia(vec![(
            "es.wikipedia.org/w/api.php?action=opensearch",
            200,
            r#"["",["Blended","Blender"]]"#,
        )]);
        assert_eq!(corregir(&red, "blended").await.unwrap(), None);
    }

    /// La española propone otra palabra que también se parece: gana la que está más cerca, venga de donde venga.
    #[tokio::test]
    async fn entre_las_dos_wikipedias_vale_la_mas_parecida() {
        const AUDACES: &str = r#"{"query":{"searchinfo":{"suggestion":"audaces"}}}"#;
        const AUDACITY: &str = r#"{"query":{"searchinfo":{"suggestion":"audacity"}}}"#;
        let red = Wikipedia(vec![
            ("es.wikipedia.org/w/api.php?action=query", 200, AUDACES),
            ("en.wikipedia.org/w/api.php?action=query", 200, AUDACITY),
            (
                "en.wikipedia.org/w/api.php?action=opensearch",
                200,
                r#"["audacity",["Audacity"]]"#,
            ),
        ]);
        let c = corregida(&red, "audacty").await;
        assert_eq!(
            (c.consulta.as_str(), c.escrita.as_str()),
            ("audacity", "audacity")
        );
    }

    #[tokio::test]
    async fn si_la_espanola_falla_se_prueba_la_inglesa_y_si_no_hay_nada_no_se_corrige() {
        let red = Wikipedia(vec![
            ("es.wikipedia.org", 429, ""),
            ("en.wikipedia.org/w/api.php?action=query", 200, METROPOLIS),
            ("action=opensearch", 500, ""),
        ]);
        let c = corregida(&red, "metropils").await;
        assert_eq!(c.escrita, "metropolis");
        const NADA: &str = r#"{"query":{"searchinfo":{"totalhits":106}}}"#;
        let red = Wikipedia(vec![("wikipedia.org", 200, NADA)]);
        assert_eq!(corregir(&red, "sintel").await.unwrap(), None);
        let red = Wikipedia(vec![("wikipedia.org", 503, "")]);
        assert!(corregir(&red, "sintel").await.is_err());
    }
}
