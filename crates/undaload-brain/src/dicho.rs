//! Lo que ha escrito el modelo, listo para leerlo una persona: sin lo que se decía a sí mismo y sin las marcas de
//! formato, que la conversación no pinta.

use crate::assistant::strip_accents;

/// Todo a la vez. Vacío, si no había más que razonamiento o datos.
pub(crate) fn para_leer(texto: &str) -> String {
    let limpio = sin_marcas(&sin_datos(&sin_pensar(texto)));
    sin_repetir(limpio.trim())
}

/// Lo mismo cuando lo que se espera es un JSON, y quien lo lee es la app.
pub(crate) fn lo_que_contesta(texto: &str) -> String {
    sin_marcas(&sin_pensar(texto)).trim().to_owned()
}

/// Sin nada con forma de JSON, esté entero o cortado. A veces escribe una orden en vez de pedirla, y eso no es para leer.
fn sin_datos(texto: &str) -> String {
    /// Una respuesta no llega ni a la décima parte. De una que no para, lo que sobra no se mira ni se enseña.
    const LARGA: usize = 64 << 10;
    let texto = &texto[..texto.floor_char_boundary(LARGA)];
    let mut limpio = String::with_capacity(texto.len());
    let mut resto = texto;
    let mut quitado = false;
    while let Some(i) = resto.find(['{', '[']) {
        let (antes, desde) = resto.split_at(i);
        limpio.push_str(antes);
        let Some(largo) = datos_al_principio(desde) else {
            limpio.push_str(&desde[..1]);
            resto = &desde[1..];
            continue;
        };
        quitado = true;
        resto = &desde[largo..];
    }
    limpio.push_str(resto);
    if quitado {
        // El bloque de código en el que iban.
        limpio = limpio.replace("```json", "").replace("```", "");
    }
    limpio
}

/// Cuánto ocupan los datos con que empieza un texto, si empieza por ellos. Un «[1]» y un «{nombre}» no lo son.
///
/// Se mira en cada llave: lo que recorre tiene que ser corto, o un texto lleno de ellas no se acabaría de leer.
fn datos_al_principio(texto: &str) -> Option<usize> {
    use serde_json::Value;
    /// Más adentro no lee `serde_json`.
    const HONDO: usize = 128;
    /// Lo que mide como mucho una clave.
    const CLAVE: usize = 128;
    let son = |v: &Value| match v {
        Value::Object(o) => !o.is_empty(),
        Value::Array(a) => a.iter().any(|v| !v.is_number()),
        _ => false,
    };
    let mut lee = serde_json::Deserializer::from_str(texto).into_iter::<Value>();
    match lee.next() {
        Some(Ok(v)) => return son(&v).then(|| lee.byte_offset()),
        // Más de cien, uno dentro de otro, no es nada que se le diga a nadie: de ahí en adelante, nada.
        Some(Err(e)) if e.to_string().starts_with("recursion limit") => return Some(texto.len()),
        _ => {}
    }
    // Cortado, o mal escrito: con una clave entre comillas ya se ve lo que es. Se va hasta donde cierre, o entero.
    let llaves = texto.bytes().take(HONDO);
    let llaves = llaves.take_while(|b| b"{[".contains(b)).count();
    let mut dentro = texto[llaves..].chars().skip_while(|c| c.is_whitespace());
    let comilla = dentro.next().filter(|c| ['"', '\''].contains(c))?;
    let mut clave = dentro.by_ref().take(CLAVE);
    clave.find(|c| *c == comilla)?;
    let detras = dentro.find(|c| !c.is_whitespace());
    (detras == Some(':')).then(|| texto.rfind(['}', ']']).map_or(texto.len(), |i| i + 1))
}

/// Las frases de un texto, cada una con su punto y sus espacios: juntas dan lo mismo.
pub(crate) fn frases(texto: &str) -> Vec<String> {
    let mut hay = Vec::new();
    let mut frase = String::new();
    let mut siguen = texto.chars().peekable();
    while let Some(c) = siguen.next() {
        frase.push(c);
        let acaba = match c {
            '\n' | '。' | '！' | '？' => true,
            // El de «Faro.app» no acaba nada.
            '.' | '!' | '?' => siguen.peek().is_none_or(|s| s.is_whitespace()),
            _ => false,
        };
        if acaba {
            hay.push(std::mem::take(&mut frase));
        }
    }
    if !frase.is_empty() {
        hay.push(frase);
    }
    hay
}

/// Una frase dicha dos veces se dice una. Las cortas pueden repetirse: «Sí.», «Hecho.».
fn sin_repetir(texto: &str) -> String {
    const CORTA: usize = 12;
    let mut dichas = std::collections::HashSet::new();
    let quedan = frases(texto).into_iter().filter(|f| {
        let llana = f.trim().to_lowercase();
        llana.chars().count() <= CORTA || dichas.insert(llana)
    });
    quedan.collect::<String>().trim().to_owned()
}

/// Lo que se dice a sí mismo antes de contestar: entre `<think>`, o hablando de «el usuario» a quien es el usuario.
fn sin_pensar(texto: &str) -> String {
    const ABRE: &str = "<think>";
    const CIERRA: &str = "</think>";
    // Lo de detrás del último cierre es la respuesta, también si la apertura se perdió.
    let texto = texto.rsplit_once(CIERRA).map_or(texto, |(_, d)| d);
    let texto = texto.split_once(ABRE).map_or(texto, |(antes, _)| antes);
    let parrafos: Vec<&str> = texto
        .split('\n')
        .skip_while(|p| p.trim().is_empty() || habla_del_usuario(p))
        .collect();
    parrafos.join("\n")
}

fn habla_del_usuario(parrafo: &str) -> bool {
    /// Con estas, «la persona» es quien está escribiendo.
    const HACE: [&str; 12] = [
        "pregunta", "pide", "quiere", "dice", "ha", "esta", "busca", "escribe", "parece", "podria",
        "puede", "necesita",
    ];
    let llano = strip_accents(&parrafo.to_lowercase());
    let palabras: Vec<&str> = llano
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .collect();
    let seguidas = |a: &str, b: &str| palabras.windows(2).any(|v| v[0] == a && v[1] == b);
    seguidas("el", "usuario")
        || seguidas("la", "usuaria")
        || seguidas("the", "user")
        || palabras
            .windows(3)
            .any(|v| v[0] == "la" && v[1] == "persona" && HACE.contains(&v[2]))
}

/// Sin negritas, cursivas, títulos, código ni direcciones escondidas. Un `*.mkv` y un `#3` se quedan.
fn sin_marcas(texto: &str) -> String {
    let renglones: Vec<String> = texto.lines().map(un_renglon).collect();
    renglones.join("\n")
}

fn un_renglon(renglon: &str) -> String {
    let sangria = renglon.len() - renglon.trim_start().len();
    let (hueco, resto) = renglon.split_at(sangria);
    let sin_titulo = resto.trim_start_matches('#');
    let resto = match (sin_titulo.len() < resto.len(), sin_titulo.strip_prefix(' ')) {
        (true, Some(titulo)) => titulo,
        _ => resto,
    };
    let (punto, resto) = match resto
        .strip_prefix("* ")
        .or_else(|| resto.strip_prefix("- "))
    {
        Some(resto) => ("• ", resto),
        None => ("", resto),
    };
    let resto = sin_enlaces(resto).replace(['`'], "");
    let resto = sin_pareja(&sin_pareja(&resto, "**"), "__");
    format!("{hueco}{punto}{}", sin_pareja(&resto, "*"))
}

/// Quita una marca cuando abre pegada a una palabra y cierra pegada a otra.
fn sin_pareja(texto: &str, marca: &str) -> String {
    let mut salida = String::with_capacity(texto.len());
    let mut resto = texto;
    while let Some(i) = resto.find(marca) {
        let dentro = &resto[i + marca.len()..];
        let cierre = dentro.match_indices(marca).map(|(f, _)| f).find(|f| {
            let que = &dentro[..*f];
            que.starts_with(|c: char| !c.is_whitespace() && c != '.')
                && que.ends_with(|c: char| !c.is_whitespace())
        });
        salida.push_str(&resto[..i]);
        if let Some(f) = cierre {
            salida.push_str(&dentro[..f]);
            resto = &dentro[f + marca.len()..];
        } else {
            salida.push_str(marca);
            resto = dentro;
        }
    }
    salida.push_str(resto);
    salida
}

/// `[esto](dirección)` es «esto».
fn sin_enlaces(texto: &str) -> String {
    let mut salida = String::with_capacity(texto.len());
    let mut resto = texto;
    while let Some(i) = resto.find('[') {
        let dentro = &resto[i + 1..];
        let entero = dentro.split_once("](").and_then(|(que, d)| {
            let (_, detras) = d.split_once(')')?;
            (!que.contains(['[', ']'])).then_some((que, detras))
        });
        salida.push_str(&resto[..i]);
        if let Some((que, detras)) = entero {
            salida.push_str(que);
            resto = detras;
        } else {
            salida.push('[');
            resto = dentro;
        }
    }
    salida.push_str(resto);
    salida
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Salió en la conversación `{"texto": "La isla del tesoro", "clase": "libros"}`.
    #[test]
    fn lo_que_tiene_forma_de_json_no_se_lee_nunca() {
        for (escrito, queda) in [
            (r#"{"texto": "Faro", "clase": "libros"}"#, ""),
            ("```json\n{\"action\": \"task\"}\n```", ""),
            (
                r#"Lo miro. {"id": "d1", "pasos": ["papelera"]}"#,
                "Lo miro.",
            ),
            (
                r#"[{"nombre": "buscar", "argumentos": {}}] Ya está."#,
                "Ya está.",
            ),
            (r#"["uno", "dos"]"#, ""),
            // Cortado, y con otras comillas.
            (r#"Vale. {"texto": "La isla del"#, "Vale."),
            ("{'texto': 'Faro'}", ""),
            (r#"{ "a": {"b": [1, 2"#, ""),
            // No son datos.
            ("Mira la nota [1] y la [2].", "Mira la nota [1] y la [2]."),
            ("Se llama {nombre} [1080p].", "Se llama {nombre} [1080p]."),
            ("Caben 3 { o más", "Caben 3 { o más"),
        ] {
            assert_eq!(para_leer(escrito), queda, "{escrito}");
        }
    }

    #[test]
    fn lo_repetido_se_dice_una_vez() {
        assert_eq!(
            para_leer("Lo he mirado y no está. Lo he mirado y no está.\nDime otro."),
            "Lo he mirado y no está.
Dime otro."
        );
        assert_eq!(para_leer("Sí. Sí. Ya va."), "Sí. Sí. Ya va.");
    }

    /// Diez megas de «{» no se acababan de leer en media hora.
    #[test]
    fn por_muchas_llaves_que_traiga_se_lee_enseguida() {
        for trozo in [
            "{", "[", "[ ", "{\"", "[\"a\",", "[1,", "{\"a\":", "{'a' ", "{ \n",
        ] {
            let largo = trozo.repeat((10 << 20) / trozo.len());
            let empieza = std::time::Instant::now();
            sin_datos(&largo);
            let tarda = empieza.elapsed();
            assert!(tarda.as_secs() < 10, "{trozo:?}: {tarda:?}");
        }
        // Muy adentro, y con mucho detrás.
        let largo = format!("{}{}", "[".repeat(127), "1,".repeat(5 << 20));
        let empieza = std::time::Instant::now();
        sin_datos(&largo);
        // Sin optimizar y con el Mac cargado pasa del segundo. Lo que no puede es crecer con lo que mida el texto.
        let tarda = empieza.elapsed();
        assert!(tarda.as_secs() < 10, "{tarda:?}");
    }

    /// Tal como salió en la app.
    #[test]
    fn lo_que_piensa_no_se_ensena() {
        let salio = "El usuario pregunta \"cuánto queda\" — puede referirse al espacio en disco o a las descargas. Dado \
                     que hay 10 descargas y 0 sin terminar, lo más probable es que pregunte por el espacio en disco.\n\n\
                     Quedan **433 GB libres** en el disco. Hay 10 descargas, todas terminadas.";
        assert_eq!(
            para_leer(salio),
            "Quedan 433 GB libres en el disco. Hay 10 descargas, todas terminadas."
        );
        for (salio, queda) in [
            ("<think>\nvale\n</think>\n\nHola.", "Hola."),
            ("me lo pienso</think>Hola.", "Hola."),
            ("Hola.<think>y ahora", "Hola."),
            ("The user wants a film.\nHola.", "Hola."),
            (
                "La persona quiere saber cuánto queda.\n\nUn rato.",
                "Un rato.",
            ),
            ("El usuario pregunta por el disco.", ""),
        ] {
            assert_eq!(para_leer(salio), queda, "{salio}");
        }
        for igual in [
            "La persona que lo sube decide si lo comparte.",
            "Hola, ¿qué buscas?",
        ] {
            assert_eq!(para_leer(igual), igual);
        }
    }

    #[test]
    fn las_marcas_se_quitan_y_lo_que_no_lo_es_se_queda() {
        for (salio, queda) in [
            (
                "Quedan **433 GB** y __nada__ más",
                "Quedan 433 GB y nada más",
            ),
            ("Es *muy* larga, con `ffmpeg`", "Es muy larga, con ffmpeg"),
            ("## Pasos\n* uno\n- dos", "Pasos\n• uno\n• dos"),
            (
                "Mira [la guía](https://x.example/a) antes",
                "Mira la guía antes",
            ),
        ] {
            assert_eq!(para_leer(salio), queda, "{salio}");
        }
        for igual in [
            "#3 va al 40 %",
            "Los *.mkv y los *.avi",
            "2 * 3 = 6",
            "[REC] 2 (2009)",
            "mi_archivo_1",
        ] {
            assert_eq!(para_leer(igual), igual);
        }
    }
}
