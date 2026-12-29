//! Ningún error en bruto puede acabar en un texto visible: recorre el código y falla si aparece uno
//! nuevo. Lo que sea correcto se apunta abajo con su motivo.

use undaload_encierro as _;

use std::path::{Path, PathBuf};

/// Formas de meter en un texto lo que dice un error o un programa ajeno.
const SOSPECHOSO: [&str; 15] = [
    "{e}",
    "{err}",
    "{error}",
    "{e:#",
    "{err:#",
    "{error:#",
    "{e:?",
    "{err:?",
    "{error:?",
    "e.to_string()",
    "err.to_string()",
    "error.to_string()",
    "err.trim()",
    "error.trim()",
    "stderr.trim()",
];

/// Archivo, trozo de línea y por qué ahí no llega a la pantalla. Un trozo vacío vale para todo el
/// archivo.
const EXCEPCIONES: &[(&str, &str, &str)] = &[
    (
        "undaload-engines/src/rqbit/mod.rs",
        "let dicho = format!(\"{e:#}\");",
        "solo se mira si es que no hay nadie: lo demás lo cuenta `o_falla`",
    ),
    (
        "undaload-engines/src/lengua.rs",
        "e.to_string()",
        "va al diario: a la persona se le dice «macOS no ha podido traducirlo»",
    ),
    (
        "undaload-brain/src/dicho.rs",
        "e.to_string().starts_with(",
        "solo se mira si es por lo hondo que va, y no se enseña",
    ),
    (
        "undaload-brain/src/camino.rs",
        "{t}x{ee}",
        "la `e` es el número del episodio",
    ),
    (
        "undaload-ui/src/agente/ajustes.rs",
        "Vale: {}.",
        "es una frase de la propia tabla, y se la lee el modelo",
    ),
    (
        "undaload-reproductor/src/luz.rs",
        ".map_err(|e| e.to_string())?;",
        "va al diario: el vídeo se ve igual, sin su brillo de más",
    ),
    (
        "undaload-engines/src/libros.rs",
        "Err(e.to_string().into())",
        "el taller lo dice con palabras",
    ),
    (
        "undaload-lectura/src/escribir/mod.rs",
        "sale.push_str(&format!(",
        "es una etiqueta del libro, no un error",
    ),
    (
        "undaload-reproductor/src/mpv.rs",
        "{nombre}: {e}",
        "va al diario: a la persona se le dice otra cosa",
    ),
    (
        "undaload-ui/src/torrents.rs",
        "undaload_engines::restos::DEJADO",
        "se compara, no se enseña",
    ),
    (
        "undaload-ui/src/opinion.rs",
        "No se pudo completar el análisis: {error}",
        "llega ya traducido, y va al modelo",
    ),
    (
        "undaload-ui/src/visor/documento/libro/enciclopedia.rs",
        "Ese artículo no se puede leer: {e}",
        "el taller lo dice con palabras",
    ),
    (
        "undaload-engines/src/servidores/lector.rs",
        "Error::other(e.to_string())",
        "`Fallo` ya es una frase",
    ),
    (
        "undaload-engines/src/directa/mod.rs",
        "errores[i] = Some(error.to_string())",
        "lo escribe `validar_url_inicial`",
    ),
    (
        "undaload-engines/src/directa/ftp.rs",
        "let dicho = e.to_string().to_ascii_lowercase();",
        "solo se mira qué le pasa al certificado: a la persona se le dice con una frase nuestra",
    ),
    (
        "undaload-navega/src/reglas.rs",
        "|e| format!(\"^{e}:",
        "no es un error: es el esquema de una dirección en una regla de WebKit",
    ),
    (
        "undaload-ui/src/fuera/spotlight.rs",
        "rune::spotlight_",
        "solo va al diario: el índice se vuelve a intentar",
    ),
    (
        "undaload-ui/src/biblioteca/acciones.rs",
        "return Err(e.to_string().into());",
        "es el Fallo del taller, que ya se dice con frases nuestras",
    ),
    (
        "undaload-compartir/src/cebolla.rs",
        "Paso::Fallo(e.to_string())",
        "la interfaz solo dice que no se ha podido entrar en Tor",
    ),
    (
        "undaload-ui/src/carpetas.rs",
        "*fallo = Some(crate::formato::mayuscula(&e.to_string()))",
        "es la frase de la propia invitación: qué le falta al enlace",
    ),
    (
        "undaload-engines/src/remendar.rs",
        "Err(e) => return Err(e.to_string().into())",
        "es el Fallo del taller, que ya se dice con frases nuestras",
    ),
    (
        "undaload-ui/src/visor/pieza.rs",
        ".map_err(|e| e.to_string())",
        "es el Fallo del taller, que ya se dice con frases nuestras",
    ),
    (
        "undaload-ui/src/visor/documento/largo.rs",
        "No se ha podido leer esa parte: {e}",
        "es el Fallo del taller, que ya se dice con frases nuestras",
    ),
    (
        "undaload-engines/src/taller.rs",
        "vista_previa(lanzador, &archivo, &nombre)",
        "es el Fallo del taller, que ya se dice con frases nuestras",
    ),
    (
        "undaload-taller/src/previa.rs",
        "Fallo::SinTaller(e.to_string())",
        "ese porqué se queda en el diario: su frase no lo dice",
    ),
    (
        "undaload-lectura/src/calculo.rs",
        "Data::Error(e) => e.to_string()",
        "es lo que pone la celda, como «#N/A»",
    ),
    (
        "undaload-ui/src/visor.rs",
        "format!(\"x.{e}\")",
        "es una extensión, no un error",
    ),
    (
        "undaload-ui/src/que_es.rs",
        ".{e}",
        "es una extensión, no un error",
    ),
    (
        "undaload-taller/src/remiendo.rs",
        "Fallo::SinTaller(e.to_string())",
        "su detalle va al diario: en la pantalla sale otra frase",
    ),
    (
        "undaload-engines/src/amule.rs",
        "starts_with(RECHAZO)",
        "compara con una frase nuestra: no se enseña",
    ),
    (
        "undaload-ui/src/visor/documento",
        ".map_err(|e| e.to_string())",
        "es el Fallo del taller, que ya se dice con frases nuestras",
    ),
    (
        "undaload-ui/src/visor/documento/de_fuera.rs",
        "Fallo::SinTaller(e.to_string())",
        "su frase no lo enseña, y el asistente contesta con otra: que no ha podido leerlo",
    ),
    (
        "undaload-ui/src/visor/documento.rs",
        "Fallo::SinTaller(e.to_string())",
        "su detalle va al diario: en la pantalla sale otra frase",
    ),
    (
        "undaload-ui/src/visor/documento.rs",
        "No se ha podido guardar: {e}",
        "llega ya traducido de quien lo escribe",
    ),
    (
        "undaload-ui/src/agente/escribir.rs",
        "No se ha podido guardar: {e}",
        "viene de `en_frase`, que ya lo dice con palabras",
    ),
    (
        "undaload-ui/src/visor/imagen.rs",
        "No se ha podido imprimir: {e}",
        "llega ya traducido de quien la prepara y de quien la manda",
    ),
    (
        "undaload-ui/src/visor/documento/papel.rs",
        "No se ha podido imprimir: {e}",
        "llega ya traducido de la imprenta",
    ),
    (
        "undaload-engines/src/escaneo_local.rs",
        "== OCUPADO",
        "compara con una frase nuestra: no se enseña",
    ),
    (
        "undaload-engines/src/presupuesto.rs",
        "== OCUPADO",
        "compara con una frase nuestra: no se enseña",
    ),
    (
        "undaload-actualizar/src/",
        "",
        "va al diario o se clasifica en Fallo, que la interfaz dice con sus frases",
    ),
    (
        "undaload-publicar/src/",
        "",
        "es la herramienta de quien publica: no va dentro de la app",
    ),
    (
        "undaload-ui/src/al_dia.rs",
        "Error::",
        "lo recibe undaload-actualizar, que lo clasifica en Fallo",
    ),
    (
        "undaload-engines/src/store.rs",
        "es_dano(&e) => Ok(Some(",
        "solo dice que hay daño: a la persona se le cuenta con otra frase",
    ),
    (
        "undaload-sources/src/adaptadores/",
        "",
        "acaba en SourceError::Parse, que no se enseña",
    ),
    (
        "undaload-sources/src/abierto.rs",
        "forja",
        "el consultor lo cambia por su frase",
    ),
    (
        "undaload-sources/src/homebrew.rs",
        "homebrew:",
        "el consultor lo cambia por su frase",
    ),
    (
        "undaload-sources/src/huggingface.rs",
        "huggingface:",
        "el consultor lo cambia por su frase",
    ),
    (
        "undaload-sources/src/explorar/civitai.rs",
        "civitai:",
        "Explorar lo cambia por su frase",
    ),
    (
        "undaload-sources/src/explorar/huggingface.rs",
        "huggingface:",
        "Explorar lo cambia por su frase",
    ),
    (
        "undaload-sources/src/idioma.rs",
        "wikidata",
        "si falla, se sigue sin nombres",
    ),
    (
        "undaload-ui/src/consultor.rs",
        "openface:",
        "el consultor lo cambia por su frase",
    ),
    (
        "undaload-sources/src/net/",
        "",
        "TransportError: SourceError::message no repite su texto",
    ),
    (
        "undaload-sources/src/red_privada.rs",
        "",
        "la vista solo dice que Tor no responde; el resto es TransportError",
    ),
    (
        "undaload-brain/src/client.rs",
        "ChatError::",
        "ChatError::message no repite su texto",
    ),
    (
        "undaload-brain/src/manager.rs",
        "ManagerError::",
        "ManagerError::message no repite su texto",
    ),
    (
        "undaload-brain/src/instalador.rs",
        "asistente",
        "Red y Motor llevan frases escritas donde se producen",
    ),
    (
        "undaload-brain/src/instalador.rs",
        "No se pudo preparar el motor: {e}",
        "Paquete lleva una frase escrita donde se produce",
    ),
    (
        "undaload-brain/src/significado.rs",
        "",
        "la vista solo dice que lo volverá a intentar",
    ),
    (
        "undaload-engines/src/fallos.rs",
        "return error.to_string();",
        "lo que no se reconoce por su tipo es una frase de la app",
    ),
    ("undaload-engines/src/fallos.rs", "{e:#}", "va al diario"),
    (
        "undaload-engines/src/fallos.rs",
        "let motivo = e.to_string();",
        "solo se compara",
    ),
    (
        "undaload-engines/src/rqbit/mod.rs",
        "motivo_de_sesion(&format!(\"{e:#}\"))",
        "motivo_de_sesion lo cambia por su frase",
    ),
    (
        "undaload-engines/src/rqbit/sesion.rs",
        ".map_err(|e| format!(\"{e:#}\"))?;",
        "quien llama mira el texto y lo traduce",
    ),
    (
        "undaload-engines/src/rqbit/sesion.rs",
        "let texto = format!(\"{err:#}\");",
        "se clasifica; la frase la pone motivo_de_sesion",
    ),
    (
        "undaload-engines/src/rqbit/sesion.rs",
        "let texto = err.to_string();",
        "solo se compara",
    ),
    (
        "undaload-engines/src/salud.rs",
        "clasificar_texto",
        "solo se clasifica",
    ),
    (
        "undaload-engines/src/salud.rs",
        "corrupto-",
        "es la extensión de un archivo",
    ),
    (
        "undaload-engines/src/directa/rutas.rs",
        "{e}",
        "es la extensión de un archivo",
    ),
    (
        "undaload-engines/src/directa/descarga.rs",
        "clasificar_texto",
        "solo se clasifica",
    ),
    (
        "undaload-engines/src/video/descarga.rs",
        "clasificar_texto",
        "solo se clasifica",
    ),
    (
        "undaload-engines/src/video/descarga.rs",
        "let msg = e.to_string();",
        "solo se compara",
    ),
    (
        "undaload-engines/src/directa/red.rs",
        "let msg = e.to_string();",
        "solo se compara",
    ),
    (
        "undaload-engines/src/tunel.rs",
        "let motivo = e.to_string();",
        "solo se compara",
    ),
    (
        "undaload-reproductor/src/mpv.rs",
        "mpv no admite",
        "la app lo cambia por su frase",
    ),
    (
        "undaload-reproductor/src/revelado.rs",
        "std::io::pipe()",
        "la app lo cambia por su frase",
    ),
    (
        "undaload-ui/src/reproduccion/captura.rs",
        ".map_err(|e| e.to_string())?;",
        "lo que contesta el taller ya es una frase",
    ),
    (
        "undaload-ui/src/mis_extensiones",
        "Extension::leer(&",
        "un `NoVale` ya es una frase de la app",
    ),
    (
        "undaload-ui/src/mis_extensiones.rs",
        "Paso::Falla(e.to_string())",
        "un `NoVale` ya es una frase de la app",
    ),
    (
        "undaload-ui/src/mis_temas.rs",
        "TemaSuyo::leer(id, &texto)",
        "un `No` de los temas ya es una frase de la app",
    ),
    (
        "undaload-ui/src/temas/suyo.rs",
        "No::NoSeEntiende(e.to_string())",
        "su frase no lo enseña: el detalle solo lo lee el modelo",
    ),
    (
        "undaload-ui/src/directo/temas.rs",
        ".map_err(|e| ",
        "lo lee el modelo, para corregirse; la persona no lo ve",
    ),
    (
        "undaload-ui/src/vista/biblioteca/cuadros.rs",
        "estilo-{e:?}",
        "es la clave de un botón",
    ),
    (
        "undaload-ui/src/vista/biblioteca/obra.rs",
        "El siguiente, T{t}",
        "es el número del episodio",
    ),
    (
        "undaload-engines/src/biblioteca/nfo.rs",
        "{n}.{e}",
        "es la extensión de un archivo",
    ),
    (
        "undaload-engines/src/biblioteca/nfo.rs",
        "poner(\"episode\"",
        "es el número del episodio",
    ),
    (
        "undaload-brain/src/agente/orden.rs",
        "presentable(&e.to_string()",
        "lo lee el modelo, para corregirse; la persona no lo ve",
    ),
    (
        "undaload-casa/src/nombres.rs",
        "format!(\".{e}\")",
        "es la extensión de un archivo",
    ),
    (
        "undaload-casa/src/recepcion.rs",
        "format!(\".{e}\")",
        "es la extensión de un archivo",
    ),
    (
        "undaload-casa/src/pagina/mod.rs",
        "marcha.fallo = Some(",
        "un `Fallo` de casa ya es una frase",
    ),
    (
        "undaload-casa/src/iguales.rs",
        "Marcha::Fallo(e.to_string())",
        "`Fallo` ya es una frase",
    ),
    (
        "undaload-enlace/src/punta.rs",
        "io::Error::other(e.to_string())",
        "va al diario: al otro solo se le dice que vuelva a probar",
    ),
    (
        "undaload-casa/src/vecindad.rs",
        "fallo = Some(",
        "un `Fallo` de casa ya es una frase",
    ),
    (
        "undaload-ui/src/casa/montaje.rs",
        "mayuscula(&e.to_string())",
        "un `Fallo` de casa ya es una frase",
    ),
    (
        "undaload-ui/src/casa.rs",
        "fin.map(drop)",
        "un `Fallo` de casa ya es una frase",
    ),
    (
        "undaload-ui/src/agente/",
        "episodio {e}",
        "es el número del episodio",
    ),
    (
        "undaload-estampas/src/sujetos.rs",
        "{nombre}: {e}",
        "son los dibujos de la app: una prueba los lee todos",
    ),
    (
        "undaload-estampas/src/entender.rs",
        "{e}: {linea}",
        "son las palabras de la app: una prueba las lee todas",
    ),
    (
        "undaload-ui/src/canales.rs",
        "canal {} {e}",
        "es el identificador de una entrada",
    ),
    (
        "undaload-ui/src/runtime.rs",
        "No se descomprime: {error}",
        "llega ya traducido",
    ),
    (
        "undaload-ui/src/descarga.rs",
        "No se pudo analizar: {error}",
        "llega ya traducido",
    ),
    (
        "undaload-ui/src/vista/fuentes.rs",
        "se reintenta sola",
        "es el motivo del consultor",
    ),
];

fn archivos(carpeta: &Path, hallados: &mut Vec<PathBuf>) {
    for entrada in std::fs::read_dir(carpeta).expect("carpeta").flatten() {
        let ruta = entrada.path();
        if ruta.is_dir() {
            archivos(&ruta, hallados);
        } else if ruta.extension().is_some_and(|e| e == "rs") {
            hallados.push(ruta);
        }
    }
}

/// Si `linea` contiene `trozo` y no es el final de otro nombre («nombre.to_string()»).
fn sospecha(linea: &str, trozo: &str) -> bool {
    linea.match_indices(trozo).any(|(i, _)| {
        trozo.starts_with('{') || !linea[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_')
    })
}

/// El código hasta el módulo de pruebas escrito en el mismo archivo. Un `mod pruebas;` suelto en
/// la cabecera no corta nada.
fn sin_pruebas(codigo: &str) -> Vec<&str> {
    let lineas: Vec<&str> = codigo.lines().collect();
    let corte = lineas
        .windows(2)
        .position(|l| l[0] == "#[cfg(test)]" && l[1].contains("mod ") && l[1].ends_with('{'))
        .unwrap_or(lineas.len());
    lineas[..corte].to_vec()
}

#[test]
fn ningun_error_en_bruto_llega_a_un_texto_visible() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates");
    let mut todos = Vec::new();
    for paquete in std::fs::read_dir(crates).expect("crates").flatten() {
        archivos(&paquete.path().join("src"), &mut todos);
    }
    assert!(todos.len() > 50, "se recorre el código: {}", todos.len());
    let mut fallos = Vec::new();
    for ruta in todos {
        let nombre = ruta
            .strip_prefix(crates)
            .expect("dentro")
            .to_string_lossy()
            .into_owned();
        let codigo = std::fs::read_to_string(&ruta).expect("leer");
        if ruta.file_name().is_some_and(|n| {
            ["pruebas.rs", "tests.rs", "buscadas.rs"]
                .iter()
                .any(|p| n == *p)
        }) || nombre.contains("/pruebas/")
        {
            continue;
        }
        let lineas = sin_pruebas(&codigo);
        for (n, linea) in lineas.iter().enumerate() {
            let l = linea.trim();
            let no_se_ensena = l.starts_with("//")
                || [
                    "anotar(",
                    "tracing::",
                    "println!",
                    "panic!",
                    "expect(",
                    ".contains(",
                ]
                .iter()
                .any(|m| l.contains(m));
            // El detalle que recibe `ajeno` va al diario; en la pantalla sale su primera frase.
            let detalle_de_ajeno = lineas[n.saturating_sub(3)..=n]
                .iter()
                .any(|l| l.contains("ajeno("))
                && !l.contains("format!(");
            if no_se_ensena || detalle_de_ajeno || !SOSPECHOSO.iter().any(|s| sospecha(l, s)) {
                continue;
            }
            let apuntado = EXCEPCIONES
                .iter()
                .any(|(archivo, trozo, _)| nombre.starts_with(archivo) && l.contains(trozo));
            if !apuntado {
                fallos.push(format!("{nombre}:{}: {l}", n + 1));
            }
        }
    }
    assert!(
        fallos.is_empty(),
        "tradúcelo con `fallos` o apúntalo como excepción con su motivo:\n{}",
        fallos.join("\n")
    );
}
