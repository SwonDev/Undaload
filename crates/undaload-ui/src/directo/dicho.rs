//! Lo que cambia algo sale de lo que ha dicho ella. Preguntar si se puede no es pedirlo, y una hora, una carpeta, un nombre o un destino que
//! no ha salido en la charla no lo pone el modelo: lo pregunta.

use serde_json::Value;
use undaload_brain::agente::cerebro::{Dicho, Llamada};
use undaload_brain::agente::orden::Orden;
use undaload_brain::agente::permiso::Efecto;
use undaload_brain::turno;

use crate::agente::ajustes;
use crate::formato::llano;
use crate::state::State;

/// Las de aquí que cambian algo. Las demás lo dicen ellas mismas.
const CAMBIAN: [&str; 27] = [
    "abrir_al_encender",
    "bajar",
    "bajar_de_pagina",
    "cambiar_tema",
    "compartir_una_carpeta",
    "con_descargas",
    "con_extension",
    "con_tema",
    "corregir_ficha",
    "crear_tema",
    "elegir_carpeta",
    "escribir_extension",
    "esperar_pelicula",
    "fondo_de_escritorio",
    "idioma_de_undaload",
    "lista_de_bloqueo",
    "mandar_a",
    "mover_a_carpeta",
    "olvidar",
    "para_esta_noche",
    "poner_en_carpetas",
    "quitar_una_app",
    "red_ed2k",
    "seguir_a",
    "traer_lo_que_falta",
    "con_carpeta_compartida",
    "invitacion",
];

/// Estas cambian algo o solo miran, según lo que se les pida.
const SEGUN: [&str; 3] = ["cada_tanto", "listas_de_musica", "reglas_de_carpetas"];

/// ¿Cambia algo de lo que se podría arrepentir? Enseñar, leer y buscar, no.
pub(super) fn cambia(l: &Llamada, pide: &Value) -> bool {
    let nombre = l.nombre.as_str();
    if CAMBIAN.contains(&nombre) {
        return true;
    }
    if SEGUN.contains(&nombre) {
        return pide["accion"] != "ver";
    }
    if nombre == "deshacer" {
        return pide["cual"].as_str().is_some_and(|c| !c.trim().is_empty());
    }
    match Orden::leer(nombre, &l.argumentos) {
        // Lo repetido se mira así, y abrir una web es enseñarla.
        Ok(Orden::Biblioteca(que)) => {
            use undaload_brain::biblioteca::EnBiblioteca as En;
            matches!(que, En::Ordenar(_) | En::PorNumero | En::Vaciar)
        }
        Ok(Orden::IrAWeb(_) | Orden::Recordar(_) | Orden::LoPuesto(_)) => false,
        Ok(orden) => orden.cambia_algo() && orden.efecto() >= Efecto::Maneja,
        Err(_) => false,
    }
}

/// Lo que se le contesta en lugar de hacerlo. Nada, si se puede hacer.
pub(super) fn no_lo_ha_dicho(s: &mut State, l: &Llamada) -> Option<String> {
    let pide: Value = serde_json::from_str(&l.argumentos).ok()?;
    if !cambia(l, &pide) {
        return None;
    }
    // Lo que pide otro programa no lo ha escrito ella: eso ya se le pregunta.
    let va = s.directo.va.as_ref().filter(|v| !v.de_fuera)?;
    let (pregunta, ya_se_le_ha_dicho) = (va.pregunta, va.solo_preguntaba);
    let dicho = s.mensajes.get(pregunta)?.texto.clone();
    let que = que_dice(&dicho);
    if que == Dice::Pregunta || que == Dice::PreguntaYAlgoMas && !ya_se_le_ha_dicho {
        if let Some(va) = &mut s.directo.va {
            va.solo_preguntaba = true;
        }
        let como = pide["cual"]
            .as_str()
            .and_then(|cual| ajustes::el_de(cual).ok())
            .map(|a| format!(" «{}», in Ajustes. {}", (a.nombre)(), a.como_esta(s)))
            .unwrap_or_default();
        return Some(if que == Dice::Pregunta {
            format!(
                "NOT DONE: they have asked about it, they have not asked for it, so nothing has been changed.{como} Answer their question from what \
                 you know or can look up, and offer to do it in a few words."
            )
        } else {
            format!(
                "NOT DONE yet: there is a question in what they wrote.{como} If they only ask whether it can be done or how, answer that and offer \
                 it. If their own words also ask for this, call it again."
            )
        });
    }
    let charla = Charla::de(&s.directo.dichos);
    let cual = lo_inventado(l.nombre.as_str(), &pide, &charla)?;
    Some(format!(
        "NOT DONE: {cual} is not something they have said, and it does not come from this conversation. Never make it up. If the tool works without \
         it, leave it out; if not, ask them for it in one short question."
    ))
}

/// Lo que ella ha escrito.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Dice {
    /// Pide algo, o cuenta algo.
    Otra,
    /// Solo pregunta.
    Pregunta,
    PreguntaYAlgoMas,
}

fn palabras(texto: &str) -> Vec<String> {
    llano(texto)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect()
}

/// «¿Se puede poner un horario?» pregunta. «¿Puedes ponerlo de 1 a 7?» y «¿por qué no lo quitas?» lo encargan.
fn que_dice(dicho: &str) -> Dice {
    let chino = |c: char| ('\u{4e00}'..='\u{9fff}').contains(&c);
    if dicho.chars().any(chino) {
        let encarga = ["帮我", "给我", "你能", "请", "把"];
        let pregunta = turno::solo_pregunta(dicho)
            || dicho.contains("可以") && dicho.contains(['吗', '?', '？'])
            || dicho.contains("能不能");
        return if pregunta && !encarga.iter().any(|p| dicho.contains(p)) {
            Dice::Pregunta
        } else {
            Dice::Otra
        };
    }
    // «Hola», «oye», «porfa»: no piden nada.
    const SALUDA: [&str; 16] = [
        "hola", "oye", "eh", "hey", "hi", "hello", "undine", "porfa", "porfavor", "please",
        "gracias", "thanks", "vale", "bueno", "ok", "perdona",
    ];
    let (mut preguntan, mut seguro, mut algo_mas) = (0, true, false);
    for (n, trozo) in dicho
        .split_inclusive(['.', '!', '?', '¿', '¡', '\n', ';', ',', ':'])
        .enumerate()
    {
        let con_signo = trozo.ends_with('?');
        let con_tilde = ["qué", "cómo", "cuándo", "dónde", "cuánt", "cuál", "quién"]
            .iter()
            .any(|p| trozo.to_lowercase().contains(p));
        let todas = palabras(trozo);
        for suyo in todas.split(|p| ["y", "e", "and", "then", "luego"].contains(&p.as_str())) {
            if suyo.is_empty() || suyo.iter().all(|p| SALUDA.contains(&p.as_str())) {
                continue;
            }
            // «Quítala, que no está en español»: ese «que» no pregunta.
            let suelto = suyo[0] == "que" && n > 0 && !con_signo && !con_tilde;
            if !suelto && es_pregunta(suyo) {
                preguntan += 1;
                seguro &= con_signo || con_tilde || si_se_puede(suyo);
            } else {
                algo_mas = true;
            }
        }
    }
    match (preguntan, algo_mas) {
        (0, _) => Dice::Otra,
        // Sin signo ni tilde puede que lo esté pidiendo: «que descargue solo de noche».
        (_, false) if seguro => Dice::Pregunta,
        _ => Dice::PreguntaYAlgoMas,
    }
}

/// Sin lo que se dice antes de preguntar: «oye», «sabes si».
fn sin_lo_de_delante(trozo: &[String]) -> String {
    const DELANTE: [&str; 14] = [
        "oye", "pero", "entonces", "hola", "hey", "undine", "so", "but", "sabes", "si", "a", "en",
        "de", "que",
    ];
    let suyo = trozo.iter().map(String::as_str);
    let suyo: Vec<&str> = suyo.skip_while(|p| DELANTE.contains(p)).collect();
    suyo.join(" ")
}

fn empieza_por(dicho: &str, con: &str) -> bool {
    let resto = dicho.strip_prefix(con);
    resto.is_some_and(|r| r.is_empty() || r.starts_with(' '))
}

/// «¿Se puede…?», «¿hay forma de…?».
fn si_se_puede(trozo: &[String]) -> bool {
    const SI_SE_PUEDE: [&str; 27] = [
        "se puede",
        "se pueden",
        "se podria",
        "puede undaload",
        "es posible",
        "seria posible",
        "hay forma",
        "hay manera",
        "hay modo",
        "hay algun",
        "hay alguna",
        "tiene algun",
        "tiene alguna",
        "tiene opcion",
        "existe",
        "esta puesto",
        "esta activado",
        "is it possible",
        "is there",
        "is it on",
        "are there",
        "does it",
        "does undaload",
        "does this",
        "can undaload",
        "can it",
        "can this",
    ];
    let limpio = sin_lo_de_delante(trozo);
    SI_SE_PUEDE.iter().any(|p| empieza_por(&limpio, p))
}

fn es_pregunta(trozo: &[String]) -> bool {
    // «¿Por qué no la descargas?», «¿qué tal si lo quitas?», «why don't you».
    const LO_PROPONE: [&str; 13] = [
        "por que no",
        "que tal si",
        "que te parece si",
        "que esperas",
        "why don t you",
        "why not",
        "how about",
        "what if you",
        // «Quiero que descargues Up» y «que descargue de noche» lo piden.
        "quiero que",
        "necesito que",
        "me gustaria que",
        "i want you to",
        "i want it to",
    ];
    let junto = trozo.join(" ");
    if LO_PROPONE.iter().any(|p| junto.starts_with(p)) {
        return false;
    }
    if si_se_puede(trozo) {
        return true;
    }
    // «Dime cuando acabe» pide que se le avise. «Dime cuándo sale» pregunta.
    const AVISA: [&str; 8] = [
        "cuando acabe",
        "cuando termine",
        "cuando llegue",
        "cuando este",
        "cuando salga",
        "cuando haya",
        "when it s",
        "when it is",
    ];
    if AVISA.iter().any(|p| junto.contains(p)) {
        return false;
    }
    // «Descárgala y dime cuánto ocupa»: solo pregunta si empieza así.
    let dime = ["dime", "me dices", "tell me"];
    turno::solo_pregunta(&junto)
        && (!dime.iter().any(|p| junto.contains(p))
            || dime
                .iter()
                .any(|p| empieza_por(&sin_lo_de_delante(trozo), p)))
}

/// Lo que ha salido en la charla.
struct Charla {
    /// Todo lo dicho y lo que han devuelto las herramientas.
    todo: String,
    /// Los números que ha dicho ella, o que se le propusieron antes de lo último que ha escrito.
    numeros: Vec<f64>,
    /// Ha dicho «la mitad» o «el doble»: la cuenta la hace el modelo.
    echa_cuentas: bool,
}

impl Charla {
    fn de(dichos: &[Dicho]) -> Self {
        let ultimo = dichos.iter().rposition(|d| matches!(d, Dicho::Persona(_)));
        let ultimo = ultimo.unwrap_or(dichos.len());
        let (mut todo, mut suyo) = (String::new(), String::new());
        for (n, d) in dichos.iter().enumerate() {
            match d {
                Dicho::Persona(t) => {
                    todo.push_str(t);
                    suyo.push_str(t);
                    suyo.push('\n');
                }
                // Lo que dice mientras lo hace no vale: sería decírselo a sí mismo.
                Dicho::Asistente { texto, .. } if n < ultimo => {
                    todo.push_str(texto);
                    suyo.push_str(texto);
                    suyo.push('\n');
                }
                Dicho::Asistente { .. } | Dicho::Pensado(_) => {}
                Dicho::App(t) | Dicho::Vuelta { texto: t, .. } => todo.push_str(t),
            }
            todo.push('\n');
        }
        let suyas = palabras(&suyo);
        let cuentas = ["mitad", "doble", "triple", "half", "double", "twice"];
        Self {
            todo: llano(&todo),
            numeros: numeros(&suyo),
            echa_cuentas: suyas.iter().any(|p| cuentas.contains(&p.as_str()))
                || suyo.contains("一半")
                || suyo.contains('倍'),
        }
    }

    /// ¿Ha salido esa palabra? `entera`, sin que valga el principio: «Luis» no es «Luisa».
    fn tiene(&self, palabra: &str, entera: bool) -> bool {
        const EMPIEZA: usize = 4;
        const IGUALES: [&[&str]; 6] = [
            &["escritorio", "desktop", "桌面"],
            &["descargas", "downloads", "下载"],
            &["documentos", "documents", "文稿"],
            &["peliculas", "pelis", "movies", "影片"],
            &["musica", "music", "音乐"],
            &["imagenes", "fotos", "pictures", "图片"],
        ];
        if !palabra.is_ascii() {
            return self.todo.contains(palabra);
        }
        let esta = |p: &str| {
            let mut suyas = self.todo.split(|c: char| !c.is_alphanumeric());
            suyas.any(|s| s == p || !entera && s.starts_with(p))
        };
        let corta: String = palabra.chars().take(EMPIEZA).collect();
        esta(if entera { palabra } else { &corta })
            || IGUALES
                .iter()
                .filter(|i| i.contains(&palabra))
                .flat_map(|i| i.iter())
                .any(|p| self.todo.contains(p))
    }

    fn todas(&self, valor: &str, enteras: bool) -> bool {
        las_que_dicen(valor).iter().all(|p| self.tiene(p, enteras))
    }

    fn alguna(&self, valor: &str) -> bool {
        let suyas = las_que_dicen(valor);
        suyas.is_empty() || suyas.iter().any(|p| self.tiene(p, false))
    }

    /// ¿Sale de algo que ha dicho? Las ocho de la tarde son las 20, y «las ocho menos diez» las 19:50.
    fn cuadra(&self, n: f64) -> bool {
        const VECES: [f64; 6] = [60.0, 125.0, 128.0, 1000.0, 1024.0, 1_048_576.0];
        let igual = |a: f64, b: f64| (a - b).abs() < 0.01;
        self.echa_cuentas
            || self.numeros.iter().any(|x| {
                igual(*x, n)
                    || n <= 24.0 && (igual((x - n).abs(), 12.0) || igual((x - n).abs(), 24.0))
                    || VECES.iter().any(|v| igual(x * v, n))
            })
    }

    /// Una hora con sus minutos.
    fn dice_la_hora(&self, h: f64, m: f64) -> bool {
        let menos = m > 30.0 && self.cuadra(h + 1.0) && self.numeros.contains(&(60.0 - m));
        menos || self.cuadra(h) && (m < 1.0 || self.numeros.contains(&m))
    }
}

/// Las palabras que dicen algo de un nombre.
fn las_que_dicen(valor: &str) -> Vec<String> {
    let todas = palabras(valor);
    let largas = |p: &&String| p.chars().count() > 2 || !p.is_ascii();
    let suyas: Vec<String> = todas.iter().filter(largas).cloned().collect();
    if suyas.is_empty() { todas } else { suyas }
}

/// Los números de un texto, escritos con cifras o con letras.
fn numeros(texto: &str) -> Vec<f64> {
    const DICHOS: [(&str, &[f64]); 58] = [
        ("cero", &[0.0]),
        ("dos", &[2.0]),
        ("tres", &[3.0]),
        ("cuatro", &[4.0]),
        ("cinco", &[5.0]),
        ("seis", &[6.0]),
        ("siete", &[7.0]),
        ("ocho", &[8.0]),
        ("nueve", &[9.0]),
        ("diez", &[10.0]),
        ("once", &[11.0]),
        ("doce", &[12.0]),
        ("trece", &[13.0]),
        ("catorce", &[14.0]),
        ("quince", &[15.0]),
        ("dieciseis", &[16.0]),
        ("diecisiete", &[17.0]),
        ("dieciocho", &[18.0]),
        ("diecinueve", &[19.0]),
        ("veinte", &[20.0]),
        ("veintiuna", &[21.0]),
        ("veintidos", &[22.0]),
        ("veintitres", &[23.0]),
        ("veinticinco", &[25.0]),
        ("treinta", &[30.0]),
        ("cuarenta", &[40.0]),
        ("cincuenta", &[50.0]),
        ("cien", &[100.0]),
        ("mil", &[1000.0]),
        ("media", &[0.5, 30.0]),
        ("medio", &[0.5]),
        ("cuarto", &[15.0, 45.0]),
        ("mediodia", &[12.0]),
        ("medianoche", &[0.0]),
        ("primero", &[1.0]),
        ("semana", &[7.0]),
        ("mes", &[30.0]),
        ("two", &[2.0]),
        ("three", &[3.0]),
        ("four", &[4.0]),
        ("five", &[5.0]),
        ("six", &[6.0]),
        ("seven", &[7.0]),
        ("eight", &[8.0]),
        ("nine", &[9.0]),
        ("ten", &[10.0]),
        ("eleven", &[11.0]),
        ("twelve", &[12.0]),
        ("fifteen", &[15.0]),
        ("twenty", &[20.0]),
        ("thirty", &[30.0]),
        ("hundred", &[100.0]),
        ("thousand", &[1000.0]),
        ("half", &[0.5, 30.0]),
        ("quarter", &[15.0, 45.0]),
        ("noon", &[12.0]),
        ("midnight", &[0.0]),
        ("first", &[1.0]),
    ];
    let mut hay = en_cifras(texto);
    let dichas = palabras(texto);
    for p in &dichas {
        let suyos = DICHOS.iter().find(|(d, _)| d == p);
        hay.extend(suyos.iter().flat_map(|(_, n)| n.iter()));
    }
    // «Una» y «one» sueltas son un artículo.
    let la_una = |v: &[String]| {
        matches!(
            (v[0].as_str(), v[1].as_str()),
            ("la", "una") | ("at", "one")
        )
    };
    if dichas.windows(2).any(la_una) {
        hay.push(1.0);
    }
    hay.extend(en_chino(texto));
    hay
}

fn en_cifras(texto: &str) -> Vec<f64> {
    let mut hay = Vec::new();
    for trozo in texto.split(|c: char| !c.is_ascii_digit() && c != '.' && c != ',') {
        let trozo = trozo.trim_matches(['.', ',']);
        if let Ok(n) = trozo.replace(',', ".").parse::<f64>() {
            hay.push(n);
        }
        hay.extend(
            trozo
                .split(['.', ','])
                .filter_map(|p| p.parse::<f64>().ok()),
        );
    }
    hay
}

/// «十一点半» son las 11 y 30. «一部电影» no es ningún número.
fn en_chino(texto: &str) -> Vec<f64> {
    const CIFRAS: [char; 10] = ['零', '一', '二', '三', '四', '五', '六', '七', '八', '九'];
    let valor = |c: char| -> Option<f64> {
        if c == '两' {
            return Some(2.0);
        }
        CIFRAS.iter().position(|x| *x == c).map(|n| n as f64)
    };
    let letras: Vec<char> = texto.chars().collect();
    let mut hay = Vec::new();
    let mut i = 0;
    while i < letras.len() {
        let desde = i;
        while i < letras.len() && (letras[i] == '十' || valor(letras[i]).is_some()) {
            i += 1;
        }
        let suyas = &letras[desde..i];
        if suyas.is_empty() {
            if letras[i] == '半' {
                hay.extend([0.5, 30.0]);
            }
            i += 1;
            continue;
        }
        let n = match suyas.iter().position(|c| *c == '十') {
            Some(p) => {
                let decenas = suyas[..p].last().and_then(|c| valor(*c)).unwrap_or(1.0);
                let sueltas = suyas[p + 1..].first().and_then(|c| valor(*c));
                decenas * 10.0 + sueltas.unwrap_or(0.0)
            }
            None => suyas
                .iter()
                .filter_map(|c| valor(*c))
                .fold(0.0, |a, n| a * 10.0 + n),
        };
        if suyas != ['一'] || letras.get(i) == Some(&'点') {
            hay.push(n);
        }
    }
    hay
}

/// El primer dato de esa llamada que no sale de ningún sitio: cómo se llama en ella.
fn lo_inventado(herramienta: &str, pide: &Value, charla: &Charla) -> Option<&'static str> {
    let texto = |campo: &str| {
        let suyo = pide[campo].as_str().map(str::trim);
        suyo.filter(|t| !t.is_empty())
    };
    let numero = |campo: &str| {
        let suyo = &pide[campo];
        suyo.as_f64()
            .or_else(|| suyo.as_str().and_then(|t| t.trim().parse().ok()))
    };
    let accion = texto("accion").unwrap_or_default();
    // «b3» lo ha dado una herramienta.
    let con_todas = |campo: &str, enteras: bool| {
        texto(campo).is_none_or(|t| es_un_codigo(t) || charla.todas(ultima_parte(t), enteras))
    };
    let con_alguna = |campo: &str| texto(campo).is_none_or(|t| charla.alguna(t));
    let con_su_hora = |campo: &str| {
        texto(campo).is_none_or(|t| {
            let (h, m) = t.split_once(':').unwrap_or((t, "0"));
            let suya = h.trim().parse().ok().zip(m.trim().parse().ok());
            suya.is_none_or(|(h, m)| charla.dice_la_hora(h, m))
        })
    };
    // Una fecha la puede haber dado una ficha.
    let ha_salido = |campo: &str| {
        numero(campo).is_none_or(|n| charla.tiene(&format!("{n:.0}"), true) || charla.cuadra(n))
    };
    match herramienta {
        "ajuste" => {
            let v = texto("valor")?;
            let cifras = en_cifras(v);
            (!cifras.iter().all(|n| charla.cuadra(*n))).then_some("the figure in valor")
        }
        "limitar" => ["bajada_kib", "subida_kib"]
            .into_iter()
            .find(|c| numero(c).is_some_and(|n| n > 0.0 && !charla.cuadra(n))),
        "para_esta_noche" => {
            (!numero("hora").is_none_or(|h| charla.dice_la_hora(h, 0.0))).then_some("hora")
        }
        "cada_tanto" if accion == "poner" => {
            if !con_su_hora("hora") {
                Some("hora")
            } else if !numero("dia").is_none_or(|n| charla.cuadra(n)) {
                Some("dia")
            } else {
                (!texto("cada").is_none_or(|c| dice_el_dia(c, &charla.todo))).then_some("cada")
            }
        }
        "reglas_de_carpetas" if accion == "poner" => {
            let de = texto("de").unwrap_or_default();
            let bien = match de.split_once(':') {
                Some(("mas_de", n)) => n.trim().parse().map_or(true, |n| charla.cuadra(n)),
                Some((_, serie)) => charla.alguna(serie),
                None => true,
            };
            if !con_todas("carpeta", false) {
                Some("carpeta")
            } else {
                (!bien).then_some("de")
            }
        }
        "mover_a_carpeta" | "compartir_una_carpeta" => {
            (!con_todas("carpeta", false)).then_some("carpeta")
        }
        "archivos" => match texto("que").unwrap_or_default() {
            "mover" | "copiar" => (!con_todas("a", false)).then_some("a"),
            "crear_carpeta" => (!con_todas("carpeta", false)).then_some("carpeta"),
            "cambiar_nombre" => (!con_alguna("a")).then_some("a"),
            _ => None,
        },
        "invitacion" if accion == "crear" => (!con_todas("para", true)).then_some("para"),
        "mandar_a" => ["aparato", "para"]
            .into_iter()
            .find(|c| !con_todas(c, true)),
        "listas_de_musica" if accion == "crear" => (!con_alguna("nombre")).then_some("nombre"),
        "con_varias" => match texto("que").unwrap_or_default() {
            "disco" => (!con_todas("valor", true)).then_some("valor"),
            "coleccion" | "etiqueta" => (!con_alguna("valor")).then_some("valor"),
            _ => None,
        },
        "hacer" | "seguir_a" | "quitar_una_app" => (!con_alguna("nombre")).then_some("nombre"),
        "corregir_ficha" => ["titulo", "artista", "disco"]
            .into_iter()
            .find(|c| !con_alguna(c))
            .or_else(|| (!ha_salido("ano")).then_some("ano")),
        "esperar_pelicula" => {
            if con_alguna("titulo") {
                (!ha_salido("ano")).then_some("ano")
            } else {
                Some("titulo")
            }
        }
        _ => None,
    }
}

fn es_un_codigo(texto: &str) -> bool {
    undaload_brain::agente::orden::Asa::leer(texto).is_some()
}

/// De una ruta, la carpeta. De «disco Externo», cómo se llama.
fn ultima_parte(ruta: &str) -> &str {
    let suya = ruta.trim_end_matches('/').rsplit('/').next();
    let suya = suya.unwrap_or(ruta);
    suya.strip_prefix("disco ").unwrap_or(suya)
}

/// Un día de la semana lo tiene que haber dicho. «Cada día» y «cada mes» se dicen de muchas maneras.
fn dice_el_dia(cada: &str, dicho: &str) -> bool {
    const DIAS: [(&str, [&str; 4]); 7] = [
        ("lunes", ["lunes", "monday", "周一", "星期一"]),
        ("martes", ["martes", "tuesday", "周二", "星期二"]),
        ("miercoles", ["miercoles", "wednesday", "周三", "星期三"]),
        ("jueves", ["jueves", "thursday", "周四", "星期四"]),
        ("viernes", ["viernes", "friday", "周五", "星期五"]),
        ("sabado", ["sabado", "saturday", "周六", "星期六"]),
        ("domingo", ["domingo", "sunday", "周日", "星期日"]),
    ];
    const FINDE: [&str; 5] = [
        "finde",
        "fin de semana",
        "fines de semana",
        "weekend",
        "周末",
    ];
    let Some((dia, como)) = DIAS.iter().find(|(d, _)| *d == cada) else {
        return true;
    };
    como.iter().any(|c| dicho.contains(c))
        || ["viernes", "sabado", "domingo"].contains(dia) && FINDE.iter().any(|f| dicho.contains(f))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn preguntar_si_se_puede_no_es_pedirlo() {
        for solo in [
            "¿se puede poner un horario para las descargas?",
            "se puede hacer que descargue solo de noche?",
            "¿a qué horas descarga?",
            "oye, ¿hay forma de mover las pelis a otro disco?",
            "¿cómo comparto una carpeta con mi hermana?",
            "¿es posible limitar la velocidad?",
            "¿dónde se quitan las repetidas?",
            "¿qué pasa si borro una copia?",
            "dime cuánto ocupa la música",
            "is there a way to download only at night?",
            "can undaload rename files?",
            "可以设置下载时间吗？",
        ] {
            assert_eq!(que_dice(solo), Dice::Pregunta, "{solo}");
        }
        for encarga in [
            "¿puedes ponerlo de 1 a 7?",
            "¿me pones la de Nosferatu?",
            "¿por qué no la descargas ya?",
            "¿qué tal si quitas las repetidas?",
            "¿te importa borrar esa?",
            "¿me la mueves a Cine?",
            "descarga Metrópolis y dime cuando acabe",
            "pon que descargue solo de noche",
            "could you move it to Movies?",
            "why don't you delete the copies?",
            "你能把它移到电影文件夹吗？",
            "sí",
            "",
            "quítala, que no está en español",
            "bájame Marea Baja, que la quiero ya",
            "quiero que descargues Up",
            "pon un horario, que descargue solo de noche",
        ] {
            assert_eq!(que_dice(encarga), Dice::Otra, "{encarga}");
        }
        for las_dos in [
            "dime cuánto ocupa y borra lo repetido",
            "¿dónde está Nosferatu? ponla en la tele",
            "¿cuál es la mejor? descárgala",
            // Sin signos no se sabe del todo: se le hace mirarlo otra vez, y si lo ha pedido, sigue.
            "que ocupa tanto",
            "cuanto falta",
        ] {
            assert_eq!(que_dice(las_dos), Dice::PreguntaYAlgoMas, "{las_dos}");
        }
    }

    fn charla(dichos: &[&str], vuelve: &str) -> Charla {
        let mut todos: Vec<Dicho> = dichos
            .iter()
            .enumerate()
            .map(|(n, t)| {
                if n % 2 == 0 {
                    Dicho::Persona((*t).to_owned())
                } else {
                    Dicho::Asistente {
                        texto: (*t).to_owned(),
                        llamadas: Vec::new(),
                    }
                }
            })
            .collect();
        todos.push(Dicho::Asistente {
            texto: "Lo pongo de 3 a 4 en la carpeta Zafiro".to_owned(),
            llamadas: Vec::new(),
        });
        todos.push(Dicho::Vuelta {
            id: "c1".to_owned(),
            texto: vuelve.to_owned(),
        });
        Charla::de(&todos)
    }

    #[test]
    fn lo_que_no_ha_dicho_no_se_pone() {
        for (dichos, herramienta, pide, falta) in [
            (
                &["pon un horario para descargar"][..],
                "ajuste",
                r#"{"cual":"horario","valor":"1-7"}"#,
                Some("the figure in valor"),
            ),
            (
                &["que descargue de una a siete"],
                "ajuste",
                r#"{"cual":"horario","valor":"1-7"}"#,
                Some("the figure in valor"),
            ),
            (
                &["que descargue de la una a las siete"],
                "ajuste",
                r#"{"cual":"horario","valor":"1-7"}"#,
                None,
            ),
            (
                &["de once y media de la noche a 7"],
                "ajuste",
                r#"{"cual":"horario","valor":"23:30-7"}"#,
                None,
            ),
            (
                &["pon un horario", "¿De 1 a 7 te va bien?", "sí"],
                "ajuste",
                r#"{"cual":"horario","valor":"1-7"}"#,
                None,
            ),
            (
                &["quita el horario"],
                "ajuste",
                r#"{"cual":"horario","valor":"no"}"#,
                None,
            ),
            (
                &["limita la bajada a 2 megas"],
                "limitar",
                r#"{"bajada_kib":2048}"#,
                None,
            ),
            (
                &["limita la bajada a medio mega"],
                "limitar",
                r#"{"bajada_kib":512}"#,
                None,
            ),
            (
                &["limita la bajada"],
                "limitar",
                r#"{"bajada_kib":1024}"#,
                Some("bajada_kib"),
            ),
            (&["quita el límite"], "limitar", r#"{"bajada_kib":0}"#, None),
            (
                &["tenla lista para las nueve de la noche"],
                "para_esta_noche",
                r#"{"id":"kz","hora":21}"#,
                None,
            ),
            (
                &["tenla lista para esta noche"],
                "para_esta_noche",
                r#"{"id":"kz","hora":21}"#,
                Some("hora"),
            ),
            (
                &["cada viernes ordena Descargas"],
                "cada_tanto",
                r#"{"accion":"poner","cada":"viernes"}"#,
                None,
            ),
            (
                &["ordena Descargas cada semana"],
                "cada_tanto",
                r#"{"accion":"poner","cada":"lunes"}"#,
                Some("cada"),
            ),
            (
                &["cada día a las 8 menos diez"],
                "cada_tanto",
                r#"{"accion":"poner","cada":"dia","hora":"07:50"}"#,
                None,
            ),
            (
                &["mueve los capítulos a la carpeta de pelis"],
                "mover_a_carpeta",
                r#"{"ids":["b1"],"carpeta":"Películas"}"#,
                None,
            ),
            (
                &["muévelos al escritorio"],
                "mover_a_carpeta",
                r#"{"ids":["b1"],"carpeta":"/Users/x/Desktop"}"#,
                None,
            ),
            (
                &["muévelos a otra carpeta"],
                "mover_a_carpeta",
                r#"{"ids":["b1"],"carpeta":"Zafiro"}"#,
                Some("carpeta"),
            ),
            (
                &["pon los PDF en Facturas"],
                "archivos",
                r#"{"que":"mover","carpeta":"~/Downloads","nombres":["a.pdf"],"a":"~/Documents/Facturas"}"#,
                None,
            ),
            (
                &["ordena mis descargas"],
                "archivos",
                r#"{"que":"mover","carpeta":"~/Downloads","nombres":["a.pdf"],"a":"~/Documents/Trabajo"}"#,
                Some("a"),
            ),
            (
                &["mándaselo a mi hermana"],
                "mandar_a",
                r#"{"ids":["b1"],"lejos":true,"para":"hermana"}"#,
                None,
            ),
            (
                &["mándaselo a Luis"],
                "mandar_a",
                r#"{"ids":["b1"],"para":"Luisa"}"#,
                Some("para"),
            ),
            (
                &["mándalo al otro Mac"],
                "mandar_a",
                r#"{"ids":["b1"],"aparato":"Portátil de Ana"}"#,
                None,
            ),
            (
                &["mándalo"],
                "mandar_a",
                r#"{"ids":["b1"],"aparato":"iPad del salón"}"#,
                Some("aparato"),
            ),
            (
                &["发送给小明"],
                "mandar_a",
                r#"{"ids":["b1"],"para":"小明"}"#,
                None,
            ),
            (
                &["晚上十一点半以后下载，到七点"],
                "ajuste",
                r#"{"cual":"horario","valor":"23:30-7"}"#,
                None,
            ),
            (
                &["avísame cuando salga Avengers Doomsday"],
                "esperar_pelicula",
                r#"{"titulo":"Avengers: Doomsday","ano":2026}"#,
                None,
            ),
        ] {
            let c = charla(
                dichos,
                "Aparatos: Portátil de Ana. Avengers: Doomsday, 2026.",
            );
            let pide: Value = serde_json::from_str(pide).expect("JSON");
            assert_eq!(
                lo_inventado(herramienta, &pide, &c),
                falta,
                "{dichos:?} · {pide}"
            );
        }
    }
}
