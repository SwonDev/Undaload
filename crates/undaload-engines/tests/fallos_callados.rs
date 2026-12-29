//! Ningún fallo se calla: si a la persona se le dice que algo ha salido mal, el porqué va al diario. Recorre el
//! código y falla si aparece un sitio que lo tira. Lo que sea correcto se apunta abajo con su motivo.

use undaload_encierro as _;

use std::path::{Path, PathBuf};

/// Archivo, trozo de la línea que tira el error y por qué ahí no hace falta apuntarlo.
const EXCEPCIONES: &[(&str, &str, &str)] = &[
    (
        "undaload-ui/src/webs.rs",
        "Esa dirección no vale",
        "es lo que ha escrito la persona",
    ),
    (
        "undaload-ui/src/fuente_nueva.rs",
        "esa web tarda demasiado en contestar",
        "es el plazo que ha vencido, y la frase ya lo dice",
    ),
    (
        "undaload-ui/src/agente/fuentes.rs",
        "Se ha dejado a medias.",
        "quien tenía que contestar ya no está: es que se ha parado",
    ),
    (
        "undaload-ui/src/vista/ajustes.rs",
        "Escribe un número entre 1 y 65535",
        "es lo que ha escrito la persona",
    ),
    (
        "undaload-ui/src/puerta/orden.rs",
        "Ese JSON no se entiende.",
        "es lo que ha escrito la persona",
    ),
    (
        "undaload-ui/src/puerta/orden.rs",
        "json!(valor.parse::<",
        "es lo que ha escrito la persona",
    ),
    (
        "undaload-engines/src/directa/relevo.rs",
        "Err(_) =>",
        "es el plazo que ha vencido, y la frase ya lo dice",
    ),
    (
        "undaload-engines/src/escaneo_local.rs",
        "fallo interno leyendo listado de tar",
        "es un hilo que ha entrado en pánico, y de eso ya queda constancia",
    ),
    (
        "undaload-ui/src/agente/archivos.rs",
        "The Shortcut has not finished in five minutes.",
        "es el plazo que ha vencido, y la frase ya lo dice",
    ),
];

/// Con qué se le cuenta algo a la persona.
const LO_DICE: [&str; 9] = [
    "avisar(",
    "avisar_de(",
    "Tono::Mal",
    "Fallo(",
    "Err(\"",
    "Err(format!",
    "fallo = Some(",
    "Orden(Err",
    "NoSePudo",
];
/// Con qué queda apuntado el motivo, o se sabe cuál es.
const LO_APUNTA: [&str; 5] = [
    "anotar(",
    "fallos::causa(",
    "fallos::en_frase(",
    "fallos::frase(",
    "ajeno(",
];
/// Formas de cambiar un error por otra cosa sin mirarlo.
const CAMBIA: [&str; 2] = [".map_err(|_|", ".unwrap_or_else(|_| Err("];
/// Líneas en las que se mira si lo que sigue lo cuenta.
const CERCA: usize = 5;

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

/// El código hasta el módulo de pruebas escrito en el mismo archivo.
fn sin_pruebas(codigo: &str) -> Vec<&str> {
    let lineas: Vec<&str> = codigo.lines().collect();
    let corte = lineas
        .windows(2)
        .position(|l| l[0] == "#[cfg(test)]" && l[1].contains("mod ") && l[1].ends_with('{'))
        .unwrap_or(lineas.len());
    lineas[..corte].to_vec()
}

/// ¿Tira esta línea un error sin mirarlo? De los motores, `map_err(|_| …)` no se mira: casi siempre es un plazo
/// que vence o un archivo que no se entiende, y la frase ya es todo lo que hay.
fn lo_tira(linea: &str, de_la_interfaz: bool) -> bool {
    let rama = linea.contains("Err(_)") && linea.contains("=>");
    let cambiado = de_la_interfaz && CAMBIA.iter().any(|c| linea.contains(c));
    rama || cambiado || linea.contains(".is_err()")
}

/// Las líneas que tiran un error del que se avisa.
fn callados(codigo: &str, de_la_interfaz: bool) -> Vec<(usize, &str)> {
    let lineas = sin_pruebas(codigo);
    let con = |trozo: &str, cuales: &[&str]| cuales.iter().any(|c| trozo.contains(c));
    lineas
        .iter()
        .enumerate()
        .filter(|(n, linea)| {
            let l = linea.trim();
            if l.starts_with("//") || !lo_tira(l, de_la_interfaz) {
                return false;
            }
            // En una rama basta con lo suyo: la siguiente es de otra cosa.
            let sola = l.contains("=>") && (l.ends_with("{}") || l.ends_with(','));
            let hasta = (n + if sola { 1 } else { CERCA }).min(lineas.len());
            let sigue = lineas[*n..hasta]
                .iter()
                .enumerate()
                .take_while(|(i, x)| *i == 0 || !x.trim_start().starts_with("Ok("))
                .map(|(_, x)| *x)
                .collect::<Vec<_>>()
                .join("\n");
            let frase = CAMBIA.iter().any(|c| l.contains(c)) && sigue.contains('"');
            (frase || con(&sigue, &LO_DICE)) && !con(&sigue, &LO_APUNTA)
        })
        .map(|(n, l)| (n + 1, l.trim()))
        .collect()
}

/// Con quién se guarda algo que tiene que seguir ahí al abrir otra vez.
const ALMACEN: [&str; 6] = [
    "store()",
    "store.",
    "almacen.",
    "registro.",
    "seguidos)",
    "guardado::",
];
/// Cómo empieza lo que se le pide para guardarlo.
const GUARDA: [&str; 19] = [
    "actualizar",
    "alta",
    "anotar",
    "borrar",
    "coger",
    "deshacer",
    "entregar",
    "espera_sitio",
    "guardar",
    "heredar",
    "marcar",
    "olvidar",
    "poner",
    "quitar",
    "registrar",
    "retirar",
    "sumar",
    "terminar",
    "ya_quitada",
];

/// Las líneas que guardan algo y tiran el fallo sin apuntarlo ni decir encima por qué da igual.
fn sin_guardar(codigo: &str) -> Vec<(usize, &str)> {
    let lineas = sin_pruebas(codigo);
    let tira = |l: &str| l.trim_start().starts_with("let _ =");
    let mut mal = Vec::new();
    for (n, linea) in lineas.iter().enumerate().filter(|(_, l)| tira(l)) {
        let orden: String = lineas[n..]
            .iter()
            .scan(true, |sigue, l| {
                let suya = *sigue;
                *sigue &= !l.trim_end().ends_with(';');
                suya.then_some(l.trim())
            })
            .collect();
        let guarda = ALMACEN.iter().any(|a| orden.contains(a))
            && GUARDA
                .iter()
                .any(|g| orden.contains(&format!(".{g}")) || orden.contains(&format!("::{g}")));
        // De varias seguidas, vale lo que se diga encima de la primera.
        let encima = lineas[..n].iter().rev().find(|l| !tira(l));
        let dicho = encima.is_some_and(|l| l.trim_start().starts_with("//"));
        if guarda && !dicho && !orden.contains("ha_fallado(") {
            mal.push((n + 1, linea.trim()));
        }
    }
    mal
}

#[test]
fn lo_que_no_se_puede_guardar_se_apunta_o_se_dice_por_que_da_igual() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates");
    let mut mal = Vec::new();
    for paquete in ["undaload-ui", "undaload-engines"] {
        let mut todos = Vec::new();
        archivos(&crates.join(paquete).join("src"), &mut todos);
        for ruta in todos {
            let nombre = ruta.strip_prefix(crates).expect("dentro").to_string_lossy();
            if ["pruebas", "tests"].iter().any(|p| nombre.contains(p)) {
                continue;
            }
            let codigo = std::fs::read_to_string(&ruta).expect("leer");
            let suyas = sin_guardar(&codigo);
            mal.extend(suyas.iter().map(|(n, l)| format!("{nombre}:{n}: {l}")));
        }
    }
    assert!(
        mal.is_empty(),
        "apúntalo con `ha_fallado` o di encima, en un comentario, por qué da igual:\n{}",
        mal.join("\n")
    );
}

#[test]
fn lo_que_se_avisa_deja_apuntado_el_motivo() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates");
    let mut todos = Vec::new();
    for paquete in ["undaload-ui", "undaload-engines"] {
        archivos(&crates.join(paquete).join("src"), &mut todos);
    }
    assert!(todos.len() > 50, "se recorre el código: {}", todos.len());
    let mut usadas = vec![false; EXCEPCIONES.len()];
    let mut mal = Vec::new();
    for ruta in todos {
        let suyo = ruta
            .file_name()
            .is_some_and(|n| n == "pruebas.rs" || n == "tests.rs");
        let nombre = ruta
            .strip_prefix(crates)
            .expect("dentro")
            .to_string_lossy()
            .into_owned();
        if suyo || nombre.contains("/pruebas/") {
            continue;
        }
        let codigo = std::fs::read_to_string(&ruta).expect("leer");
        for (n, linea) in callados(&codigo, nombre.starts_with("undaload-ui")) {
            let apuntada = EXCEPCIONES
                .iter()
                .position(|(archivo, trozo, _)| nombre == *archivo && linea.contains(trozo));
            match apuntada {
                Some(i) => usadas[i] = true,
                None => mal.push(format!("{nombre}:{n}: {linea}")),
            }
        }
    }
    assert!(
        mal.is_empty(),
        "apunta el motivo (`ha_fallado`, `diciendo`, `diario::anotar`) o ponlo como excepción con su \
         porqué:\n{}",
        mal.join("\n")
    );
    let sobran: Vec<_> = EXCEPCIONES
        .iter()
        .zip(usadas)
        .filter(|(_, usada)| !usada)
        .map(|((archivo, trozo, _), _)| format!("{archivo}: {trozo}"))
        .collect();
    assert!(
        sobran.is_empty(),
        "ya no hacen falta:\n{}",
        sobran.join("\n")
    );
}

#[test]
fn se_caza_lo_que_no_se_guarda_en_silencio() {
    assert_eq!(sin_guardar("let _ = almacen.guardar_lista(&l);").len(), 1);
    let en_varias = "let _ = self\n    .store()\n    .anotar_bajado(id, n);";
    assert_eq!(sin_guardar(en_varias).len(), 1);
    for bien in [
        "// Se repite en cada vuelta.\nlet _ = store.marcar_completada(&id);",
        "// Da igual.\nlet _ = store.quitar(a);\nlet _ = store.quitar(b);",
        "let _ = store.quitar(a).ha_fallado(\"biblioteca\");",
        "let _ = store.leer(a);",
        "let _ = std::fs::remove_file(ruta);",
    ] {
        assert!(sin_guardar(bien).is_empty(), "{bien}");
    }
}

/// La propia comprobación: lo que tiene que cazar y lo que no.
#[test]
fn se_caza_el_que_calla_y_no_el_que_apunta() {
    let calla = "match x {\n    Ok(v) => v,\n    Err(_) => s.avisar(Tono::Mal, \"No se pudo\"),\n}";
    assert_eq!(callados(calla, true).len(), 1);
    let tambien = "if tx.open_path(&r).is_err() {\n    s.avisar(Tono::Mal, \"No se pudo\");\n}";
    assert_eq!(callados(tambien, true).len(), 1);
    let cambia = "leer(&r).map_err(|_| \"Está dañado\".to_owned())?;";
    assert_eq!(callados(cambia, true).len(), 1);
    assert!(callados(cambia, false).is_empty(), "de un motor, no");
    let apunta = "Err(e) => {\n    diario::anotar(\"x\", e);\n    s.avisar(Tono::Mal, \"No\")\n}";
    assert!(callados(apunta, true).is_empty());
    let sigue = "Err(_) => continue,";
    assert!(callados(sigue, true).is_empty(), "no se le cuenta a nadie");
}

/// Lo que va a la Papelera sin pasar por el diario no se puede devolver desde la app. Desde fuera de los motores
/// ni se puede llamar; dentro, solo desde aquí.
#[test]
fn a_la_papelera_solo_se_va_por_donde_se_apunta() {
    const PERMITIDOS: &[(&str, &str)] = &[
        ("salud.rs", "es quien lo hace"),
        (
            "biblioteca.rs",
            "lo que sobra de un original ya copiado en otro disco: devolverlo lo repetiría",
        ),
        (
            "despedida.rs",
            "la app se va, y su diario con ella: va a la Papelera del Mac",
        ),
        ("manager/biblioteca.rs", "lo apunta"),
        (
            "manager/ordenes.rs",
            "devuelve lo que ha movido a quien lo apunta",
        ),
        (
            "manager/apartados.rs",
            "lo de la cuarentena tenía malware: no se devuelve con un clic",
        ),
        ("biblioteca/diario.rs", "deshace una copia que hizo la app"),
        (
            "desinstalar.rs",
            "devuelve lo que ha movido a quien lo apunta",
        ),
        ("apps.rs", "devuelve lo que ha movido a quien lo apunta"),
        ("a_mano.rs", "devuelve lo que ha movido a quien lo apunta"),
        (
            "partidas.rs",
            "devuelve el ScummVM estropeado a quien lo apunta",
        ),
        ("examen.rs", "tiene malware: no se devuelve con un clic"),
        (
            "instalar.rs",
            "devuelve la versión anterior a quien lo apunta",
        ),
        (
            "directa/mod.rs",
            "devuelve lo que ha movido a quien lo apunta",
        ),
        (
            "video/estado.rs",
            "devuelve lo que ha movido a quien lo apunta",
        ),
        (
            "rqbit/un_archivo.rs",
            "devuelve lo que ha movido a quien lo apunta",
        ),
        (
            "iguales/disco.rs",
            "devuelve lo que ha movido a `Igualador`, que lo apunta",
        ),
        (
            "rqbit/control.rs",
            "devuelve lo que ha movido a quien lo apunta",
        ),
    ];
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut todos = Vec::new();
    archivos(&src, &mut todos);
    let mut mal = Vec::new();
    for ruta in todos {
        let nombre = ruta
            .strip_prefix(&src)
            .expect("dentro")
            .to_string_lossy()
            .into_owned();
        if nombre.contains("pruebas") || nombre.contains("tests") {
            continue;
        }
        let codigo = std::fs::read_to_string(&ruta).expect("leer");
        for (n, l) in sin_pruebas(&codigo).iter().enumerate() {
            let tira = [
                "salud::tirar(",
                "mover_a_papelera(",
                "tirar_lo_de(",
                "trashItem",
            ]
            .iter()
            .any(|t| l.contains(t));
            if tira
                && !l.trim_start().starts_with("//")
                && !PERMITIDOS.iter().any(|(de, _)| nombre == *de)
            {
                mal.push(format!("{nombre}:{}: {}", n + 1, l.trim()));
            }
        }
    }
    assert!(
        mal.is_empty(),
        "que lo apunte `EngineManager`:\n{}",
        mal.join("\n")
    );

    // Y quien quita algo desde la interfaz usa el camino que lo apunta.
    let ui = Path::new(env!("CARGO_MANIFEST_DIR")).join("../undaload-ui/src");
    let mut todos = Vec::new();
    archivos(&ui, &mut todos);
    for ruta in todos {
        // Es un módulo de pruebas en su propio archivo.
        if ruta.ends_with("runtime/lo_ajeno.rs") {
            continue;
        }
        let codigo = std::fs::read_to_string(&ruta).expect("leer");
        for l in sin_pruebas(&codigo) {
            assert!(
                !l.contains(".quitar_con_archivos(") && !l.contains(".quitar_archivo("),
                "{}: usa `tirar_descarga` o `tirar_de_un_torrent`: {}",
                ruta.display(),
                l.trim()
            );
        }
    }
}
