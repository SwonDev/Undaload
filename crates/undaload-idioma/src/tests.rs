use std::collections::{BTreeSet, HashSet};

use super::catalogo::{Catalogo, Trozo, entradas, trozos};
use super::frases::traducir;
use super::*;

const CATALOGOS: [(&str, &str); 2] = [
    ("en.po", include_str!("../textos/en.po")),
    ("zh-Hans.po", include_str!("../textos/zh-Hans.po")),
];

fn huecos(texto: &str) -> BTreeSet<&str> {
    // En la página del móvil, un `${…}` puede llevar dentro otros textos con sus huecos: cuentan los de más adentro.
    if texto.contains("${") {
        let dentro = |t: &'_ str| t.split_once('}').map(|(hueco, _)| hueco.len());
        return texto
            .split('{')
            .skip(1)
            .filter_map(|t| dentro(t).map(|n| &t[..n]))
            .collect();
    }
    trozos(texto)
        .into_iter()
        .filter_map(|t| match t {
            Trozo::Hueco(nombre) => Some(nombre),
            Trozo::Letra(_) => None,
        })
        .collect()
}

#[test]
fn en_espanol_sale_lo_escrito() {
    let (quien, n) = ("Ana", 2.5);
    assert_eq!(t!("Pausar"), "Pausar");
    assert_eq!(tf!("{quien} tiene {n:.2} de {}", 7), "Ana tiene 2.50 de 7");
    assert_eq!(frase("El disco está lleno"), "El disco está lleno");
}

#[test]
fn en_otro_idioma_se_traduce_y_los_huecos_van_donde_toca() {
    con(Idioma::Ingles, || {
        assert_eq!(t!("Idioma"), "Language");
        assert_eq!(
            t!("Esto no lo ha traducido nadie"),
            "Esto no lo ha traducido nadie"
        );
        let (h, m) = (3, 5);
        assert_eq!(tf!("{} h {:02} min", h, m), "3 h 05 min");
        assert_eq!(tf!("{actual} de {total}", total = m, actual = h), "3 of 5");
    });
    con(Idioma::Chino, || {
        let (h, m) = (3, 5);
        assert_eq!(t!("Idioma"), "语言");
        assert_eq!(tf!("{} h {:02} min", h, m), "3 小时 05 分");
        assert_eq!(t!("Bajar"; "mover en una lista"), "下移");
    });
    assert_eq!(actual(), Idioma::Espanol, "al acabar se vuelve");
}

/// Como los dicen los motores: sueltos, con mayúscula o dentro de otra frase.
#[test]
fn los_motivos_de_los_motores_se_traducen_enteros() {
    for (dicho, ingles, chino) in [
        (
            "Nadie comparte este torrent",
            "Nobody is sharing this torrent",
            "没有人共享这个种子",
        ),
        (
            "No hay conexión: va por Tor, y Tor no responde. Seguirá sola cuando se pueda.",
            "No connection: it goes over Tor, and Tor isn’t responding. It will resume on its own when it can.",
            "没有连接：它通过 Tor，而 Tor 没有响应。可以时会自动继续。",
        ),
    ] {
        assert_eq!(con(Idioma::Ingles, || frase(dicho).into_owned()), ingles);
        assert_eq!(con(Idioma::Chino, || frase(dicho).into_owned()), chino);
    }
}

#[test]
fn un_rotulo_guardado_se_traduce_si_es_de_la_app() {
    let guardado = String::from("Idioma");
    assert_eq!(rotulo(&guardado), "Idioma");
    con(Idioma::Chino, || {
        assert_eq!(rotulo(&guardado), "语言");
        assert_eq!(rotulo("Otra cosa"), "Otra cosa");
    });
}

#[test]
fn las_marcas_ensenan_lo_que_pasa_por_aqui() {
    con(Idioma::Marcas, || {
        assert_eq!(t!("Pausar"), "⟦Pausar~~⟧");
        let que = "x";
        assert_eq!(tf!("Ver {que}"), "⟦Ver x~~~⟧");
    });
}

textos! {
    const TABLA: [&str; 2] = [t!("Idioma"), t!("Sin traducir")];
}

#[test]
fn una_tabla_cambia_con_el_idioma() {
    assert_eq!(*TABLA, ["Idioma", "Sin traducir"]);
    con(Idioma::Ingles, || assert_eq!(TABLA[0], "Language"));
    assert_eq!(TABLA.first(), Some(&"Idioma"));
}

#[test]
fn el_del_mac_es_el_primero_que_se_habla() {
    let de = |codigos: &[&str]| {
        let codigos: Vec<String> = codigos.iter().map(|c| (*c).to_owned()).collect();
        Idioma::del_mac(&codigos)
    };
    assert_eq!(de(&["es-ES", "en-US"]), Idioma::Espanol);
    assert_eq!(de(&["ca", "es-419"]), Idioma::Espanol);
    assert_eq!(de(&["zh-Hans-CN"]), Idioma::Chino);
    assert_eq!(de(&["fr-FR", "en-GB"]), Idioma::Ingles);
    assert_eq!(de(&["fr-FR"]), Idioma::Ingles);
    for idioma in Idioma::TODOS {
        assert_eq!(Idioma::de_id(idioma.id()), Some(idioma));
    }
}

#[test]
fn las_cifras_llevan_la_coma_de_cada_idioma() {
    assert_eq!(con_su_coma("1,204.5"), "1.204,5");
    assert_eq!(enumerar(&["a", "b", "c"], "y"), "a, b y c");
    con(Idioma::Ingles, || {
        assert_eq!(con_su_coma("1,204.5"), "1,204.5");
        assert_eq!(enumerar(&["a", "b", "c"], "y"), "a, b and c");
    });
    con(Idioma::Chino, || {
        assert_eq!(enumerar(&["a", "b", "c"], "y"), "a、b和c")
    });
}

#[test]
fn una_frase_ya_escrita_se_reconoce() {
    let catalogo = Catalogo::leer(
        r#"
#, frase
msgid "El disco está lleno"
msgstr "The disk is full"

#, frase
msgid "Faltan {} en «{}»"
msgstr "“{1}” is {0} short"

#, frase
msgid "No se pudo guardar «{nombre}»: {causa}"
msgstr "Couldn't save “{nombre}”: {causa}"

#, frase
msgid "{a}: {b}"
msgstr "{b} {a}"

#, frase
msgid "en un ZIP no puede llevar tildes"
msgstr "a ZIP can't have accents"

#, frase
msgid "Busco «{}»."
msgstr "Searching for “{}”."

msgid "Música"
msgstr "Music"
"#,
    );
    let dicho = |frase: &str| traducir(Idioma::Ingles, &catalogo, frase, 0);
    for (espanol, ingles) in [
        ("El disco está lleno", "The disk is full"),
        ("el disco está lleno", "the disk is full"),
        (
            "Faltan 21,6 GB en «Copias: 2»",
            "“Copias: 2” is 21.6 GB short",
        ),
        (
            "No se pudo guardar «a.mkv»: el disco está lleno",
            "Couldn't save “a.mkv”: the disk is full",
        ),
        ("2 GB · El disco está lleno", "2 GB · The disk is full"),
        ("El disco está lleno.", "The disk is full."),
        ("Busco «Metropolis».", "Searching for “Metropolis”."),
        (
            "En un ZIP no puede llevar tildes",
            "A ZIP can't have accents",
        ),
        (
            "No se pudo guardar «a.mkv»: «Copias»",
            "Couldn't save “a.mkv”: “Copias”",
        ),
    ] {
        assert_eq!(dicho(espanol).as_deref(), Some(ingles));
    }
    // Ni un nombre que coincide con un texto de la app ni una frase casi sin letras suyas.
    for ajeno in ["Música", "Versión: 33.0.3", "Mi serie favorita"] {
        assert_eq!(dicho(ajeno), None, "{ajeno}");
    }
}

/// La letra de la temporada es la del idioma, también en lo que se guardó, y nada que solo se le parezca cambia.
#[test]
fn la_temporada_lleva_su_letra() {
    let en = |dicho: &str| con(Idioma::Ingles, || frase(dicho).into_owned());
    assert_eq!(en("Silo · T3 · E4"), "Silo · S3 · E4");
    assert_eq!(en("T12 · E1-3"), "S12 · E1-3");
    assert_eq!(en("Watch T2 · E1"), "Watch S2 · E1");
    assert_eq!(en("Silo · T3"), "Silo · S3");
    assert_eq!(en("查看T2 · E1"), "查看S2 · E1");
    for igual in ["T3", "PT3 · E4", "Terminator T800", "T3 · Extras", "BT2020"] {
        assert_eq!(en(igual), igual);
    }
    assert_eq!(frase("Silo · T3 · E4"), "Silo · T3 · E4");
}

/// Los dos traducen lo mismo, sin perder ni inventar huecos.
#[test]
fn los_catalogos_estan_enteros() {
    let mut claves = Vec::new();
    let mut mal = Vec::new();
    for (archivo, po) in CATALOGOS {
        let mut vistas = HashSet::new();
        for e in entradas(po) {
            let sitio = format!("{archivo}: «{}»", e.espanol);
            if e.traducido.is_empty() {
                mal.push(format!("{sitio} no está traducido"));
            } else if huecos(&e.espanol) != huecos(&e.traducido) {
                mal.push(format!(
                    "{sitio} no lleva los mismos huecos que «{}»",
                    e.traducido
                ));
            }
            if !vistas.insert((e.espanol.clone(), e.sentido.clone())) {
                mal.push(format!("{sitio} está dos veces"));
            }
        }
        claves.push(vistas);
    }
    for falta in claves[0].symmetric_difference(&claves[1]) {
        mal.push(format!("«{}» solo está en uno", falta.0));
    }
    assert!(mal.is_empty(), "{}", mal.join("\n"));
}

/// Los textos de lo que va fuera de la app: el panel, los atajos y la extensión del navegador.
const DE_FUERA: [&str; 3] = [
    include_str!("../../../macos/textos/en.lproj/Localizable.strings"),
    include_str!("../../../macos/textos/zh-Hans.lproj/Localizable.strings"),
    include_str!("../../../macos/navegador/textos.js"),
];

/// Lo que se dice con «bajar» a propósito.
const CON_BAJAR: [&str; 28] = [
    // En su renglón de la ficha no cabe «descargado».
    "{} veces lo bajado",
    // La velocidad.
    ": entre todas bajan como mucho a {}",
    "Entre todas bajan como mucho a {tope}{como}",
    "Entre todas bajan como mucho a {} y suben a {}",
    "Aún no se sabe a cuánto baja tu conexión: si no llega, te lo digo",
    "Bajando a",
    "bajando a",
    "Bajas a toda velocidad sin llenar la línea: lo demás que hagas en la red sigue yendo fluido.",
    "baja lento",
    "baja rápido",
    // Bajar de sitio, de volumen o de número.
    "Bajar",
    "Bajar el volumen",
    "Bajar los subtítulos",
    "El límite más bajo que se puede cumplir es {} KB/s: se queda en ese",
    "En la página que se abre, entra con tu cuenta, baja hasta «API Keys» y pulsa «Add API key».",
    "Son {letras} letras. Baja hasta el final para leerlo todo.",
    "Volumen bajo",
    "Bajo",
    // Undine habla de su agua.
    "Bajo mi escudo, tranquilo",
    "¡Marea baja! Se ve todo mejor",
    "Todo baja en orden",
    "¡Ñam! Esto se baja",
    // En la lista de webs halladas, junto a cuántos resultados ha dado: «se descarga» no cabe.
    "se baja",
    // Con lo que se busca en Ajustes: quien escriba «bajar» tiene que encontrarlo.
    "bajar horario horas",
    "velocidad bajada bajar",
    "bajar excluir extensión",
    "bajar series",
    "bajar reposo energía",
];

/// Las de un texto, en minúscula y sin el nombre de sus huecos.
fn palabras(texto: &str) -> impl Iterator<Item = String> + '_ {
    let mut hueco = false;
    let corta = move |c: char| {
        match c {
            '{' => hueco = true,
            '}' => {
                hueco = false;
                return true;
            }
            _ => {}
        }
        hueco || !c.is_alphabetic()
    };
    texto.split(corta).map(str::to_lowercase)
}

/// Un solo verbo para lo mismo: «descargar», «download» y «下载».
#[test]
fn descargar_se_dice_igual_en_toda_la_app() {
    // «¿Bajo el límite…?» es reducirlo.
    let es_bajar = |p: String| (p.starts_with("baj") || p.starts_with("báj")) && p != "bajo";
    let mut mal = Vec::new();
    for (archivo, po) in CATALOGOS {
        // Lo que dijo una versión anterior puede estar guardado, y hay que seguir entendiéndolo.
        let de_ahora: Vec<&str> = po
            .split("\n\n")
            .filter(|e| !e.starts_with("#: de antes"))
            .collect();
        let suyo = if archivo == "en.po" {
            "download"
        } else {
            "下载"
        };
        for e in entradas(&de_ahora.join("\n\n")) {
            if palabras(&e.espanol).any(es_bajar) && !CON_BAJAR.contains(&e.espanol.as_str()) {
                mal.push(format!("{archivo}: «{}» dice bajar", e.espanol));
            }
            if palabras(&e.espanol).any(|p| p.starts_with("descarg"))
                && !e.traducido.to_lowercase().contains(suyo)
            {
                mal.push(format!("{archivo}: «{}» no dice {suyo}", e.traducido));
            }
        }
    }
    for linea in DE_FUERA.iter().flat_map(|t| t.lines()) {
        if palabras(linea).any(es_bajar) {
            mal.push(format!("macos: {}", linea.trim()));
        }
    }
    assert!(mal.is_empty(), "{}", mal.join("\n"));
}

/// En chino se habla de tú, como en el resto: trece frases del asistente lo hacían de usted.
#[test]
fn en_chino_se_habla_de_tu() {
    let (_, chino) = CATALOGOS[1];
    let de_usted: Vec<&str> = chino.lines().filter(|l| l.contains('您')).collect();
    assert!(de_usted.is_empty(), "{de_usted:#?}");
}

/// A quien lee se le habla de tú, no de vosotros, y Undaload es ella: «ábrela», «con Undaload abierta».
#[test]
fn en_espanol_se_habla_de_tu_y_undaload_es_ella() {
    const NO: [&str; 9] = [
        "vuestr",
        "vosotr",
        " os ",
        "un Undaload",
        "otro Undaload",
        "todo Undaload",
        "Undaload abierto",
        "Undaload y ábrelo",
        "Undaload y vuelve a abrirlo",
    ];
    let mal: Vec<String> = entradas(CATALOGOS[0].1)
        .into_iter()
        .map(|e| e.espanol)
        .filter(|t| t.starts_with("Os ") || NO.iter().any(|no| t.contains(no)))
        .collect();
    assert!(mal.is_empty(), "{}", mal.join("\n"));
}

/// Lo que no se usa en `CON_BAJAR` sobra: así la lista no crece sola.
#[test]
fn lo_que_se_dice_con_bajar_existe() {
    let todas = entradas(CATALOGOS[0].1);
    for dicho in CON_BAJAR {
        assert!(todas.iter().any(|e| e.espanol == dicho), "sobra «{dicho}»");
    }
}

/// Lo que se monta con `format!` y no es un texto de la app para la persona.
const NO_SE_ENSENA: [(&str, &str); 27] = [
    ("undaload-brain/src/agente/", "lo lee el modelo"),
    ("undaload-brain/src/assistant.rs", "lo lee el modelo"),
    ("undaload-brain/src/acciones.rs", "lo lee el modelo"),
    ("undaload-brain/src/camino.rs", "lo lee el modelo"),
    ("undaload-brain/src/consejo.rs", "lo lee el modelo"),
    ("undaload-brain/src/lengua.rs", "lo lee el modelo"),
    ("undaload-brain/src/ocurrente.rs", "lo lee el modelo"),
    ("undaload-brain/src/opinar.rs", "lo lee el modelo"),
    (
        "undaload-brain/src/limites.rs",
        "cada una está entera en el catálogo: «de todas» y «de {n}»",
    ),
    ("undaload-ui/src/agente/", "lo lee el modelo"),
    ("undaload-ui/src/encontrar.rs", "lo lee el modelo"),
    ("undaload-ui/src/opinion.rs", "lo lee el modelo"),
    ("undaload-ui/src/puertos.rs", "lo lee el modelo"),
    ("undaload-engines/src/a_mano.rs", "lo lee el modelo"),
    (
        "undaload-ui/src/biblioteca/lenguas.rs",
        "pasa a español lo que se busca",
    ),
    (
        "undaload-sources/src/fichas/descripcion.rs",
        "solo se compone con la app en español",
    ),
    ("undaload-encierro/", "son avisos de las pruebas"),
    (
        "undaload-publicar/",
        "es la herramienta con la que se publica",
    ),
    (
        "undaload/src/bin/undaload-headless.rs",
        "es la herramienta con la que se hacen las capturas",
    ),
    (
        "undaload-estampas/",
        "son avisos de quien dibuja las láminas",
    ),
    ("undaload-actualizar/src/servicio.rs", "va al diario"),
    ("undaload-reproductor/src/", "va al diario"),
    ("undaload-ui/src/vigilante.rs", "va al diario"),
    (
        "undaload-engines/src/rqbit/renombrar.rs",
        "son carpetas del disco, y luego se reconocen",
    ),
    (
        "undaload-engines/src/ordenar.rs",
        "son carpetas del disco, y luego se reconocen",
    ),
    (
        "undaload-engines/src/servidores/rutas.rs",
        "son carpetas del disco, y luego se reconocen",
    ),
    (
        "undaload-ui/src/biblioteca/organizar.rs",
        "son carpetas del disco, y luego se reconocen",
    ),
];

/// Lo mismo, un texto suelto de un archivo que también tiene de los que se ven.
const SUELTOS: [(&str, &str); 17] = [
    ("- «{}»: {}.", "solo lo lee el modelo: lo que tiene por ver"),
    (
        "certificado de «{cual}»",
        "es un trozo: la frase entera está en el catálogo",
    ),
    ("la lectura falló: {}", "con eso se sabe si está dañado"),
    (
        "{casa}/Music/Orquesta de la Bahía/Mareas/{archivo}",
        "es una ruta de la muestra",
    ),
    (
        "nombre: {}\nclase: {}\nlee: {}\nhace: {}\nred: {}\npara: {PARA}\n",
        "es la cabecera del archivo de una extensión",
    ),
    (
        "It is written and it works with sample data: «{}». Its card is on their screen, with how it looks and what it may do. It is not on until they accept it there.",
        "solo lo lee el modelo",
    ),
    ("de otro {n}", "lo dice el router de las pruebas"),
    (
        "«{}» lasts {m} min: too long, not shown.",
        "solo lo lee el modelo",
    ),
    ("de muestra {i}", "es la clave de una carátula de prueba"),
    (
        "no se pudo preparar la conexión: {causa}",
        "está en el catálogo con el hueco sin nombre",
    ),
    ("sin el texto de {clave}", "va al diario"),
    ("sin cifrar {}", "sale de ahí la huella de un aparato"),
    ("de {desde} a {hasta}", "es una clave"),
    (
        "Pista {}",
        "es la etiqueta de un archivo: la pantalla pone la suya",
    ),
    ("Name: {archivo}", "se busca en un archivo de Android"),
    (
        "contestado con un error {n}",
        "con eso se reconoce un fallo",
    ),
    (
        "el archivo entero (error {n})",
        "con eso se reconoce un fallo",
    ),
];

/// Motivos de los motores y de las fuentes que no llegan a la persona.
const MOTIVOS_DE_DENTRO: [(&str, &str); 22] = [
    (
        "la Wikipedia no ha contestado",
        "sin argumento no se enseña nada",
    ),
    ("no es una ficha", "sin parientes no se enseña nada"),
    ("civitai: no se enseña", "sin muestras no se enseña nada"),
    ("el DNS no contesta", "se dice «No se pudo conectar»"),
    ("no se llega", "se dice qué le pasa al proxy"),
    ("la pueden abrir otros usuarios", "va al diario"),
    (
        "quiere dar la clave de la persona a otro servidor",
        "se dice que no es una dirección segura",
    ),
    (
        "quiere que lo escrito vaya a otro servidor",
        "se dice que no es una dirección segura",
    ),
    ("sin aislar ", "es una marca: se quita antes de enseñarlo"),
    ("ahí no está aMule 3.2", "solo lo dicen las pruebas"),
    (
        "no se le puede hablar",
        "se lanza con sus tuberías: siempre las tiene",
    ),
    (
        "no se le puede oír",
        "se lanza con sus tuberías: siempre las tiene",
    ),
    (
        "no se sabe dónde llega",
        "sería un fallo de la app: siempre se sabe",
    ),
    ("sin red en las pruebas", "solo lo dicen las pruebas"),
    (
        "sin entrada",
        "se lanza con sus tuberías: siempre las tiene",
    ),
    ("sin salida", "se lanza con sus tuberías: siempre las tiene"),
    ("sin quejas", "se lanza con sus tuberías: siempre las tiene"),
    (
        "Una ola, otra ola y la misma agua.\n",
        "es un texto de muestra",
    ),
    ("Apartado por Undaload", "es una carpeta del disco"),
    (
        "La página pide demostrar que no eres un robot",
        "con eso se reconoce un fallo",
    ),
    ("con este puerto no arranca", "solo lo dicen las pruebas"),
    (
        "ffmpeg no deja escribirle",
        "se lanza con su entrada: siempre la tiene",
    ),
];

/// Los motivos que da un motor tal cual, con su línea: `Err("…")`, `ok_or("…")`, los que tienen nombre y los demás.
///
/// `dichos` es lo que puede haber antes de las comillas: nada, o `t!(`.
fn de_motivo(fuente: &str, dichos: &[&str]) -> Vec<(usize, String)> {
    let formas = [
        "Err(",
        "ok_or(",
        "ok_or_else(|| ",
        "o_falla(",
        "bail!(",
        "Otro(",
        "Ahora::No(",
        "&str =",
        "f.write_str(",
    ];
    let mut todos = Vec::new();
    for forma in formas {
        for (i, _) in fuente.match_indices(forma) {
            let resto = fuente[i + forma.len()..].trim_start();
            for dicho in dichos {
                let suyo = resto.strip_prefix(dicho).map(str::trim_start);
                if let Some(suyo) = suyo.and_then(|s| s.strip_prefix('"')) {
                    let linea = fuente[..i].matches('\n').count() + 1;
                    todos.push((linea, literal(suyo)));
                }
            }
        }
    }
    todos
}

/// Por donde pasa lo que se pide hasta que entra en la lista.
const DE_LAS_ALTAS: [&str; 6] = [
    "undaload-ui/src/runtime.rs",
    "undaload-ui/src/programas.rs",
    "undaload-ui/src/paginas.rs",
    "undaload-ui/src/reglas.rs",
    "undaload-ui/src/jugar.rs",
    "undaload-ui/src/consultor.rs",
];

/// Los literales de cada `format!` de un archivo, con su línea. Lo de sus pruebas no.
fn de_format(fuente: &str) -> Vec<(usize, String)> {
    let mut todos = Vec::new();
    for (i, llamada) in fuente.match_indices("format!(") {
        // `tf!`, `write!` y los `anotar(…, format!(…))` del diario son otra cosa.
        let antes = &fuente[..i];
        let ajena = antes.ends_with(|c: char| c.is_alphanumeric() || c == '_');
        let en_curso = &antes[antes.rfind(';').map_or(0, |p| p + 1)..];
        if ajena || en_curso.contains("anotar(") {
            continue;
        }
        let Some(resto) = fuente[i + llamada.len()..].trim_start().strip_prefix('"') else {
            continue;
        };
        todos.push((antes.matches('\n').count() + 1, literal(resto)));
    }
    todos
}

/// Lo que hay hasta las comillas que cierran.
fn literal(resto: &str) -> String {
    let mut texto = String::new();
    let mut letras = resto.chars();
    while let Some(c) = letras.next() {
        match c {
            '"' => break,
            '\\' => match letras.next() {
                Some('n') => texto.push('\n'),
                Some('r') => texto.push('\r'),
                // Un renglón partido: sigue donde empiezan las letras.
                Some('\n') => letras = letras.as_str().trim_start().chars(),
                Some(otra) => texto.push(otra),
                None => break,
            },
            c => texto.push(c),
        }
    }
    texto
}

/// ¿Está en el catálogo como frase, con mayúscula o sin ella y con su punto o sin él? Es como la busca la app.
fn se_reconoce(texto: &str, conocidas: &HashSet<String>) -> bool {
    let primera = |cambia: fn(char) -> String| {
        let mut letras = texto.chars();
        letras.next().map(cambia).unwrap_or_default() + letras.as_str()
    };
    [
        texto.to_owned(),
        primera(|c| c.to_lowercase().collect()),
        primera(|c| c.to_uppercase().collect()),
        texto.trim_end_matches('.').to_owned(),
    ]
    .iter()
    .any(|forma| conocidas.contains(forma))
}

/// ¿Es algo escrito en español, y no una clave, una dirección o un formato?
fn es_espanol(texto: &str) -> bool {
    const PALABRAS: [&str; 30] = [
        "el", "la", "los", "las", "de", "del", "que", "no", "se", "un", "una", "con", "para", "en",
        "su", "ya", "sin", "por", "al", "y", "o", "es", "va", "lo", "nadie", "este", "esta", "ese",
        "esa", "ha",
    ];
    let mut fuera = texto.to_owned();
    while let Some(desde) = fuera.find('{') {
        let hasta = fuera[desde..]
            .find('}')
            .map_or(fuera.len(), |n| desde + n + 1);
        fuera.replace_range(desde..hasta, "");
    }
    let suyo = fuera.trim();
    // «Autor: », una palabra y su dato.
    let rotulo = suyo
        .strip_suffix(':')
        .is_some_and(|p| texto.contains(": {") && p.starts_with(char::is_uppercase))
        && suyo.chars().skip(1).all(|c| c.is_lowercase() || c == ':');
    let codigo = suyo.contains(['<', '=', ';', '_', '\r']) && !suyo.contains(['«', '¿']);
    rotulo
        || suyo.contains(' ')
            && !codigo
            && (suyo.contains(['á', 'é', 'í', 'ó', 'ú', 'ñ', '¿', '¡', '«'])
                || palabras(&fuera).any(|p| PALABRAS.contains(&p.as_str())))
}

/// Las herramientas de Undine. Lo que devuelven lo lee el modelo, y se le escribe en inglés; lo que sale en pantalla
/// se escribe en español, como todo lo de la app, y va con `t!` o `tf!`.
const SUS_HERRAMIENTAS: [&str; 2] = ["undaload-ui/src/directo/", "undaload-ui/src/directo.rs"];

/// ¿Está escrito para el modelo? Lo que va entre comillas o en un hueco no cuenta: puede ser el nombre de un ajuste.
/// En la duda, no: `«{nombre}» quitada` no lleva ninguna palabra conocida, y es para la persona.
fn es_para_el_modelo(texto: &str) -> bool {
    const INGLESAS: [&str; 33] = [
        "the", "is", "are", "was", "it", "its", "there", "they", "them", "their", "that", "this",
        "to", "of", "and", "or", "has", "have", "had", "what", "with", "not", "in", "on", "out",
        "now", "more", "you", "your", "if", "already", "can", "id",
    ];
    const NUESTRAS: [&str; 24] = [
        "el", "la", "los", "las", "de", "del", "que", "se", "un", "una", "con", "para", "en", "su",
        "ya", "sin", "por", "al", "y", "es", "lo", "este", "esta", "ha",
    ];
    let mut fuera = texto.to_owned();
    while let Some(desde) = fuera.find('«') {
        let hasta = fuera[desde..].find('»').map_or(fuera.len(), |n| desde + n);
        fuera.replace_range(desde..hasta, "");
        fuera = fuera.replacen('»', " ", 1);
    }
    let suyas: Vec<String> = palabras(&fuera).filter(|p| !p.is_empty()).collect();
    let cuantas = |de: &[&str]| suyas.iter().filter(|p| de.contains(&p.as_str())).count();
    suyas.is_empty() || cuantas(&INGLESAS) > cuantas(&NUESTRAS)
}

#[test]
fn lo_que_lee_el_modelo_se_distingue_de_lo_que_se_ve() {
    for suyo in [
        "«{nombre}» is already like that.",
        " «{}», in Ajustes. {}",
        "id {} · {}: «{}»",
        "{} «{}», {}: {}",
        "They can allow it in Ajustes del Sistema › Privacidad y seguridad › Archivos y carpetas.",
    ] {
        assert!(es_para_el_modelo(suyo), "{suyo}");
    }
    for se_ve in [
        "«{nombre}» quitada",
        "«{nombre}» ya está así.",
        "No hay ninguna extensión {id}.",
        "Tienes puesto «{}»",
        "En {donde}. Dentro hay {cosas} archivos, que ocupan {ocupa}.",
        "Undaload no llega a «The Is It»",
    ] {
        assert!(!es_para_el_modelo(se_ve), "{se_ve}");
    }
}

/// Un `format!` no pasa por el catálogo: lo que se ve va con `tf!`, o está en él como frase si lo dice un motor.
#[test]
fn nada_de_lo_que_se_ve_se_monta_fuera_del_catalogo() {
    use std::path::{Path, PathBuf};

    fn archivos(carpeta: &Path, todos: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(carpeta).expect("se lee").flatten() {
            let ruta = e.path();
            if ruta.is_dir() {
                archivos(&ruta, todos);
            } else if ruta.extension().is_some_and(|e| e == "rs") {
                todos.push(ruta);
            }
        }
    }
    /// Dónde empiezan las pruebas de un archivo, y los módulos que solo son para ellas.
    fn pruebas(fuente: &str) -> (usize, Vec<String>) {
        let mut fin = fuente.len();
        let mut modulos = Vec::new();
        for (i, marca) in fuente.match_indices("#[cfg(test)]") {
            let mut resto = fuente[i + marca.len()..].trim_start();
            while let Some(otra) = resto.strip_prefix("#[") {
                resto = otra.split_once(']').map_or("", |(_, r)| r).trim_start();
            }
            // «pub(super) mod»; una función suelta de pruebas no es el final del archivo.
            let sin_pub = resto.strip_prefix("pub").map_or(resto, |r| {
                let r = r
                    .strip_prefix('(')
                    .and_then(|r| r.split_once(')'))
                    .map_or(r, |(_, r)| r);
                r.trim_start()
            });
            let Some(modulo) = sin_pub.strip_prefix("mod ") else {
                continue;
            };
            match modulo.find(['{', ';']) {
                Some(n) if modulo[n..].starts_with('{') => fin = fin.min(i),
                Some(n) => modulos.push(modulo[..n].trim().to_owned()),
                None => {}
            }
        }
        (fin, modulos)
    }

    let raiz = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut rutas = Vec::new();
    for crate_ in std::fs::read_dir(&raiz).expect("los crates").flatten() {
        let suyo = crate_.path().join("src");
        if suyo.is_dir() {
            archivos(&suyo, &mut rutas);
        }
    }
    let leidos: Vec<(String, String)> = rutas
        .iter()
        .map(|r| {
            let nombre = r.strip_prefix(&raiz).expect("dentro").to_string_lossy();
            let fuente = std::fs::read_to_string(r).expect("se lee");
            (nombre.into_owned(), fuente)
        })
        .collect();
    assert!(leidos.len() > 500, "solo se han mirado {}", leidos.len());
    let mut de_prueba: HashSet<String> = leidos.iter().flat_map(|(_, f)| pruebas(f).1).collect();
    // El visor de escenas y las medidas enseñan ejemplos, no la app.
    de_prueba.extend(
        [
            "escenas",
            "medida",
            "muestras",
            "recorridos",
            "tests",
            "pruebas",
        ]
        .map(str::to_owned),
    );
    // Estos dos los carga una prueba con `#[path]`.
    de_prueba.extend(["muchas", "tests_hechas"].map(str::to_owned));
    let conocidas: HashSet<String> = entradas(CATALOGOS[0].1)
        .into_iter()
        .filter(|e| e.es_frase)
        .map(|e| e.espanol)
        .collect();
    let mut mal = Vec::new();
    for (nombre, fuente) in &leidos {
        let ajeno = nombre.starts_with("undaload-idioma")
            || NO_SE_ENSENA
                .iter()
                .any(|(suyo, _)| nombre.starts_with(suyo))
            || nombre
                .split(['/', '.'])
                .any(|parte| de_prueba.contains(parte));
        if ajeno {
            continue;
        }
        for (linea, texto) in de_format(&fuente[..pruebas(fuente).0]) {
            // La app le quita el prefijo antes de enseñarlo.
            let dicho = texto.trim_start_matches("torznab: ");
            let vale = conocidas.contains(dicho)
                || SUELTOS.iter().any(|(suyo, _)| *suyo == texto)
                || SUS_HERRAMIENTAS.iter().any(|h| nombre.starts_with(h))
                    && es_para_el_modelo(&texto);
            if es_espanol(&texto) && !vale {
                mal.push(format!("{nombre}:{linea}: «{texto}»"));
            }
        }
        // El motivo de un alta se guarda en español y se traduce al enseñarlo: tiene que reconocerse.
        if DE_LAS_ALTAS.contains(&nombre.as_str()) {
            for (linea, texto) in de_motivo(&fuente[..pruebas(fuente).0], &["t!(", "tf!("]) {
                if !conocidas.contains(&texto) {
                    mal.push(format!("{nombre}:{linea}: «{texto}» no está como frase"));
                }
            }
        }
        // «Nadie comparte este torrent» salía en español con la app en inglés.
        // De lo que no entiende un adaptador, la app dice «La fuente respondió algo que no se entiende».
        let da_motivos = nombre.starts_with("undaload-engines")
            || nombre.starts_with("undaload-sources")
                && !nombre.starts_with("undaload-sources/src/adaptadores/");
        if !da_motivos {
            continue;
        }
        for (linea, texto) in de_motivo(&fuente[..pruebas(fuente).0], &[""]) {
            let de_dentro = MOTIVOS_DE_DENTRO.iter().any(|(suyo, _)| *suyo == texto);
            let dicho = texto.trim_start_matches("torznab: ");
            if es_espanol(&texto) && !de_dentro && !se_reconoce(dicho, &conocidas) {
                mal.push(format!("{nombre}:{linea}: «{texto}»"));
            }
        }
    }
    assert!(
        mal.is_empty(),
        "van con `tf!`, o al catálogo como frase:\n{}",
        mal.join("\n")
    );
}

#[test]
fn se_distingue_lo_que_va_en_espanol() {
    for si in [
        "De {}, {}",
        "Autor: {}",
        "¿Pauso #{}?",
        "{n} más de {total}",
    ] {
        assert!(es_espanol(si), "{si}");
    }
    for no in [
        "por-ver-{id}",
        "Bearer {}",
        "{a} · {b}",
        "x=\"{}\" y {}",
        "{n}",
    ] {
        assert!(!es_espanol(no), "{no}");
    }
    let fuente = "let a = format!(\n    \"Hay {} \\\n     de sobra\", 1); anotar(\"x\", format!(\"no va\")); tf!(\"de {x}\");";
    assert_eq!(de_format(fuente), [(1, "Hay {} de sobra".to_owned())]);
}

/// El asistente pone los nombres antes de que se traduzca: «¿Pauso #1?» llega como «¿Pauso «Sintel»?».
#[test]
fn una_propuesta_con_el_nombre_puesto_se_traduce() {
    for (dicho, ingles) in [
        ("¿Pauso #1?", "Pause #1?"),
        ("¿Pauso «Sintel»?", "Pause “Sintel”?"),
        ("¿Abro «Sintel»?", "Open “Sintel”?"),
        ("«Sintel» va ya por el 40 %.", "“Sintel” is at 40% now."),
        (
            "¿Cuál? La primera es «Sintel» y la segunda es «Charada».",
            "Which one? The first is “Sintel” and the second is “Charada”.",
        ),
    ] {
        con(Idioma::Ingles, || assert_eq!(frase(dicho), ingles));
    }
}

/// Lo que dice Undine se escribe en estos archivos.
const DE_UNDINE: [&str; 10] = [
    "undaload-ui/src/unico.rs",
    "undaload-ui/src/hallado.rs",
    "undaload-ui/src/turno.rs",
    "undaload-ui/src/turno/tema.rs",
    "undaload-ui/src/encontrar.rs",
    "undaload-ui/src/consejo.rs",
    "undaload-ui/src/seguidas.rs",
    "undaload-ui/src/hueco.rs",
    "undaload-ui/src/salida.rs",
    "undaload-ui/src/dictamen.rs",
];

/// Cómo empieza lo que solo lee el modelo.
const AL_MODELO: [&str; 5] = [
    "There ",
    "La app ha comprobado que el primero es lo pedido",
    "La app no puede asegurar que ninguno sea lo pedido",
    "Hay más de una cosa que se llama así. Pregunta a la persona",
    "On screen now",
];

/// Una frase escrita a pelo sale en español con la app en inglés o en chino. Lo que va con `t!` o `tf!` ya se mira que esté en los tres:
/// aquí, que no haya ninguna fuera.
#[test]
fn todo_lo_que_dice_undine_pasa_por_el_catalogo() {
    let raiz = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut mal = Vec::new();
    for nombre in DE_UNDINE {
        let fuente = std::fs::read_to_string(raiz.join(nombre)).expect(nombre);
        let fin = fuente.find("#[cfg(test)]").unwrap_or(fuente.len());
        let fuente = &fuente[..fin];
        let mut linea = 1;
        let mut resto = fuente;
        while let Some(i) = resto.find(['"', '\n', '/', '\'']) {
            let desde = &resto[i..];
            // Un comentario, o un carácter suelto: '"'.
            if desde.starts_with("//") {
                resto = &desde[desde.find('\n').unwrap_or(desde.len())..];
                continue;
            }
            if let Some(sigue) = desde.strip_prefix("'\"'") {
                resto = sigue;
                continue;
            }
            if let Some(sigue) = desde.strip_prefix('\n') {
                linea += 1;
                resto = sigue;
                continue;
            }
            if !desde.starts_with('"') {
                resto = &desde[1..];
                continue;
            }
            let hasta = desde[1..]
                .char_indices()
                .scan(false, |escapada, (n, c)| {
                    let acaba = c == '"' && !*escapada;
                    *escapada = c == '\\' && !*escapada;
                    Some((n, acaba))
                })
                .find(|(_, acaba)| *acaba)
                .map_or(desde.len(), |(n, _)| n + 1);
            let texto = &desde[1..hasta];
            let delante = fuente[..fuente.len() - desde.len()].trim_end();
            let traducida = ["t!(", "tf!("].iter().any(|m| delante.ends_with(m));
            let al_modelo = AL_MODELO.iter().any(|m| texto.starts_with(m));
            let frase = texto.starts_with(|c: char| c.is_uppercase() || "¿¡«".contains(c))
                && texto.trim_end().ends_with(['.', '?', '!', ':', '…'])
                && es_espanol(texto);
            if frase && !traducida && !al_modelo {
                mal.push(format!("{nombre}:{linea}: «{texto}»"));
            }
            linea += texto.matches('\n').count();
            resto = &desde[(hasta + 1).min(desde.len())..];
        }
    }
    assert!(mal.is_empty(), "van con `t!` o `tf!`:\n{}", mal.join("\n"));
}
