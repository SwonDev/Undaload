//! El camino único de Undine: lo que se le dice al modelo, lo que puede pedir y cómo lee lo que se ha
//! encontrado.
//!
//! El modelo entiende y decide; la app hace, comprueba y protege. Por eso aquí hay poco texto y pocas
//! herramientas: medido, cada regla de más le hacía acertar menos.

use std::fmt::Write as _;
use std::sync::LazyLock;

use serde_json::{Value, json};

use super::orden::Asa;

/// Lo que se le dice al modelo antes de nada.
///
/// En inglés a propósito: con el mismo texto en español contestaba en español a quien le escribía en
/// inglés, y acertaba menos obras descritas en otro idioma.
pub const SISTEMA: &str = include_str!("undine.txt");

/// Lo que se le dice si se ha quedado pensando y no ha llegado a pedir ni a decir nada.
pub const YA: &str = "Ve a lo primero que se te ocurra, sin darle más vueltas.";

/// Lo que se le dice si se ha ido a las otras herramientas para buscar o descargar.
pub const ES_BUSCAR: &str = "Finding, suggesting and downloading anything, games and programs for this Mac included, is done with buscar and bajar. If they also want something else done with it afterwards, use mas_herramientas and it will do all of it.";

/// Algo que se ha encontrado y es la obra pedida. Todo lo ha reconocido la app: aquí no llega ningún
/// texto escrito por quien lo ha publicado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Vista {
    /// Con qué lo nombra el modelo.
    pub asa: Asa,
    /// Obra, con el nombre con el que se ha pedido.
    pub obra: String,
    /// De quién es, si se sabe.
    pub autor: Option<String>,
    /// Año, si se sabe.
    pub ano: Option<u16>,
    /// Película, serie, libro…
    pub clase: &'static str,
    /// Temporada, episodio o tomo.
    pub parte: Option<String>,
    /// En qué idioma está, si se sabe.
    pub idioma: Option<String>,
    /// Calidad o formato.
    pub calidad: Option<String>,
    /// Lo que dura, si consta en su ficha.
    pub minutos: Option<u32>,
    /// Bytes que ocupa.
    pub tamano: Option<u64>,
    /// Cuánta gente lo comparte.
    pub gente: Option<u64>,
    /// Lo demás que se lee en su fila: cuántas copias, en qué idiomas, qué episodios.
    pub tambien: Vec<String>,
    /// Lo que se ha pedido y no cumple, o no dice.
    pub avisos: Vec<String>,
}

/// Lo que puede pedir el modelo desde la primera respuesta.
#[must_use]
pub fn herramientas() -> Value {
    HERRAMIENTAS.clone()
}

static HERRAMIENTAS: LazyLock<Value> = LazyLock::new(|| {
    let una = |nombre: &str, dice: &str, campos: Value, hacen_falta: Value| {
        json!({"type": "function", "function": {
            "name": nombre, "description": dice,
            "parameters": {"type": "object", "properties": campos, "required": hacen_falta}}})
    };
    let texto = |dice: &str| json!({"type": "string", "description": dice});
    let numero = |dice: &str| json!({"type": "integer", "description": dice});
    json!([
        una(
            "buscar",
            "Search every source for one work, artist or program by its name, and show what there is. For several, one call each, all at the same time.",
            json!({
                "titulo": texto("the name and nothing else, without filler words: as the person wrote it if they named it; if you thought of it, its title in English"),
                "traducido": texto("the title it was published with in the person's language, when it is not English; books and comics are read in it, so give it for them unless you do not know it"),
                "tipo": {"type": "string", "description": "what it is, only if they said it or you thought of the work yourself; if they gave just a name that could be a film, a book or a record, leave it out and everything with that name comes up",
                    "enum": ["pelicula", "serie", "anime", "musica", "libro", "comic", "juego", "programa", "otro"]},
                "autor": texto("who wrote, directed or plays it"),
                "ano": numero("year, if you know it"),
                "temporada": numero("season, only if they ask for one"),
                "idioma": texto("language code: es, en…, only if they ask for one"),
                "formato": texto("epub, pdf, flac, mp3…, only if they ask for it"),
                "calidad": texto("1080p, 4k…, only if they ask for it"),
                "tema": texto("what it is about, in a few English words, when they gave no title: sailing ships, car racing"),
                "minutos": numero("longest they will accept, in minutes, only if they care how long it is: the number they give, or 45 if they just want it short. It is their limit, the same in every call, not the length of this film"),
            }),
            json!(["titulo"]),
        ),
        una(
            "averiguar",
            "Look up in Wikipedia which work a description belongs to. Only when you are not sure of its name; never for recommending.",
            json!({"que": texto("a few key words in English: film, two hitmen, Bruges")}),
            json!(["que"]),
        ),
        una(
            "bajar",
            "Download results of buscar. Only when the person asks for it.",
            json!({
                "ids": {"type": "array", "items": {"type": "string"}, "description": "their numbers: r1, r2…"},
                "capitulos": {"type": "array", "items": {"type": "integer"}, "description": "only some episodes of that season: 1, 2…"},
            }),
            json!(["ids"]),
        ),
        una(
            "quitar",
            "Take away what has just been put to download in this conversation, when they say it was not that. Only for that mistake: to remove something they name, or just no longer want, use con_descargas.",
            json!({}),
            json!([]),
        ),
        una(
            "mis_descargas",
            "What there is in Downloads, finished or not: what each one is, how it is going and which one was mentioned last.",
            json!({}),
            json!([]),
        ),
        una(
            "con_descargas",
            "Pause, continue, delete or open something that is in Downloads. Take its number (d1, d2…) from the list of what there is: the one they name or, if they do not name it, the one that fits what they say and was mentioned last.",
            json!({
                "accion": {"type": "string", "enum": ["parar", "seguir", "borrar", "abrir"]},
                "ids": {"type": "array", "items": {"type": "string"}, "description": "d1, d2…"},
            }),
            json!(["accion", "ids"]),
        ),
        una(
            "mas_herramientas",
            "Opens the app's other tools: the Library (what I have, watched, missing), convert, add subtitles, install or send to another device, settings, sources, followed series, alerts, reading web pages and files, and fixing what does not work. Use it for anything other than searching or downloading; never to find, suggest or download something, games and programs included.",
            json!({"para": texto("what they want to do")}),
            json!(["para"]),
        ),
    ])
});

/// Lo que lee el modelo de una búsqueda.
///
/// `suyas` son las que son la obra; `mencionan`, cuántas solo la nombran; `faltan`, cuántas fuentes no han
/// contestado todavía.
///
/// Lo que no es un dato va en inglés, como las órdenes: con frases en español contestaba en español a quien le escribía
/// en inglés.
#[must_use]
pub fn filas(buscado: &str, suyas: &[Vista], mencionan: usize, faltan: usize) -> String {
    let mut dice = if suyas.is_empty() {
        format!("Nothing found is «{buscado}».")
    } else {
        format!("«{buscado}»:")
    };
    for vista in suyas {
        dice.push('\n');
        dice.push_str(&vista.fila());
    }
    if mencionan > 0 {
        // Escribir en un texto no falla.
        let _ = write!(
            dice,
            "\n{mencionan} others only mention it: they are not it and cannot be downloaded."
        );
    }
    if faltan > 0 {
        let _ = write!(dice, "\n{faltan} sources have not answered yet.");
    }
    dice
}

/// Lo mismo, cuando la persona ya tiene la tarjeta delante: primero lo que ve, en su orden, y aparte lo que ha salido y no se ve.
#[must_use]
pub fn tarjeta(buscado: &str, se_ven: &[Vista], ademas: &[Vista], faltan: usize) -> String {
    let mut dice = filas(buscado, se_ven, 0, 0);
    dice.insert_str(0, "On their screen now, in this order. ");
    if !ademas.is_empty() {
        dice.push_str("\nAlso found, not on their screen:");
        for vista in ademas {
            dice.push('\n');
            dice.push_str(&vista.fila());
        }
    }
    if faltan > 0 {
        // Escribir en un texto no falla.
        let _ = write!(dice, "\n{faltan} sources have not answered yet.");
    }
    dice.push_str(SE_VE);
    dice
}

/// Lo que ya se lee en la tarjeta no hace falta decirlo.
pub const SE_VE: &str = "\nThey can read all of that. Write a sentence only if it tells them something that is not there; if not, write nothing.";

/// Lo que lee de una consulta de [`averiguar`](herramientas): solo títulos de artículos, y ninguno largo.
#[must_use]
pub fn averiguado(titulos: &[String]) -> String {
    const LARGO: usize = 80;
    let suyos: Vec<&str> = titulos
        .iter()
        .map(|t| t.trim())
        .filter(|t| !t.is_empty() && t.chars().count() <= LARGO)
        .collect();
    if suyos.is_empty() {
        return "Wikipedia has nothing on it. Go with what you know.".to_owned();
    }
    format!(
        "Wikipedia articles that match: {}\nOne of them may be it; use your judgement.",
        suyos.join(" · ")
    )
}

impl Vista {
    /// Su renglón, como lo lee el modelo.
    #[must_use]
    pub fn fila(&self) -> String {
        [
            Some(self.asa.to_string()),
            Some(self.obra.clone()),
            self.parte.clone(),
            self.autor.clone(),
            self.ano.map(|a| a.to_string()),
            Some(self.clase.to_owned()),
            self.idioma.clone(),
            self.minutos.map(dura),
            self.calidad.clone(),
            self.tamano.map(tamano),
            self.gente.map(|g| match g {
                1 => "1 person".to_owned(),
                _ => format!("{g} people"),
            }),
        ]
        .into_iter()
        .flatten()
        .chain(self.tambien.iter().cloned())
        .chain(self.avisos.iter().cloned())
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
    }
}

/// Como lo cuenta el Mac, de mil en mil, y redondeado como en la fila que ve la persona: si aquí se corta, él dice 1,2 GB y ella lee 1,3.
fn tamano(bytes: u64) -> String {
    const MEGA: f64 = 1e6;
    let megas = bytes as f64 / MEGA;
    if megas < 999.5 {
        return format!("{:.0} MB", megas.max(1.0));
    }
    let gigas = megas / 1_000.0;
    if gigas >= 99.95 {
        return format!("{gigas:.0} GB");
    }
    let cifra = format!("{gigas:.1}");
    let cifra = undaload_idioma::con_su_coma(cifra.trim_end_matches(".0"));
    format!("{cifra} GB")
}

/// Lo que dura, ya pasado a horas y como se le va a escribir a ella: al hacer él la cuenta, 450 minutos eran siete horas y doce.
#[must_use]
pub fn dura(minutos: u32) -> String {
    match (minutos / 60, minutos % 60) {
        (0, _) => format!("{minutos} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m:02}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agente::orden::De;

    fn it(n: u32) -> Vista {
        Vista {
            asa: Asa {
                de: De::Resultado,
                n,
            },
            obra: "It".to_owned(),
            autor: None,
            ano: Some(1990),
            clase: "película",
            parte: None,
            idioma: Some("español".to_owned()),
            minutos: None,
            calidad: Some("1080p".to_owned()),
            tamano: Some(2_190_000_000),
            gente: Some(45),
            tambien: Vec::new(),
            avisos: Vec::new(),
        }
    }

    #[test]
    fn cada_fila_dice_lo_que_se_sabe_y_calla_lo_que_no() {
        let sin_nada = Vista {
            minutos: Some(188),
            idioma: None,
            calidad: Some(String::new()),
            tamano: Some(900),
            gente: Some(1),
            avisos: vec!["does not say its language".to_owned()],
            ..it(2)
        };
        assert_eq!(
            filas("It", &[it(1), sin_nada], 3, 2),
            "«It»:\nr1 · It · 1990 · película · español · 1080p · 2,2 GB · 45 people\n\
             r2 · It · 1990 · película · 3 h 08 · 1 MB · 1 person · does not say its language\n\
             3 others only mention it: they are not it and cannot be downloaded.\n2 sources have not answered yet."
        );
    }

    #[test]
    fn si_ninguna_lo_es_lo_primero_que_lee_es_eso() {
        assert!(filas("It", &[], 4, 0).starts_with("Nothing found is «It»."));
    }

    #[test]
    fn de_lo_averiguado_solo_llegan_titulos_cortos() {
        let largo = "x".repeat(200);
        let dice = averiguado(&["In Bruges".to_owned(), largo.clone(), " ".to_owned()]);
        assert!(
            dice.contains("In Bruges") && !dice.contains(&largo),
            "{dice}"
        );
        assert!(averiguado(&[largo]).ends_with("Go with what you know."));
    }

    #[test]
    fn lo_que_puede_pedir_es_lo_que_la_app_atiende() {
        let todas = herramientas();
        let nombres: Vec<_> = todas
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|h| h["function"]["name"].as_str())
            .collect();
        assert_eq!(
            nombres,
            [
                "buscar",
                "averiguar",
                "bajar",
                "quitar",
                "mis_descargas",
                "con_descargas",
                "mas_herramientas"
            ]
        );
    }
}
