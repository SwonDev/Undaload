//! Lo que se manda a un servidor de otros, igual que se enseña.
//!
//! La persona dice que sí a lo que ve. Por eso primero se deja en algo que se pueda ver entero, y de ahí salen las
//! dos cosas: lo que pone la tarjeta y lo que se manda. Lo que no se puede enseñar no viaja: los caracteres que no
//! se ven se quitan antes, contándolos, y lo que no cabe en una tarjeta que alguien vaya a leer no se manda.

use serde_json::{Map, Value};

/// Letras que se pueden mandar de una vez, contando nombres de campo. Se leen en unos minutos.
const MAX_LETRAS: usize = 20_000;
const MAX_CAMPOS: usize = 40;
const MAX_HONDO: usize = 6;
/// A partir de aquí la tarjeta sale plegada, y hay que abrirla antes de decir que sí.
const LARGO: usize = 400;
const RENGLONES: usize = 8;

/// Una llamada a una herramienta de otros, lista para enseñarla y mandarla.
#[derive(Clone, Debug, PartialEq)]
pub struct Envio {
    /// Qué herramienta.
    pub herramienta: String,
    /// Adónde va: la dirección del servidor o el programa.
    pub destino: String,
    /// Cada campo con todo su valor.
    pub campos: Vec<(String, String)>,
    /// Caracteres que no se ven y se han quitado.
    pub quitados: usize,
    argumentos: Value,
}

impl Envio {
    /// Lo prepara. Lo que se enseña y lo que se manda salen de los mismos argumentos ya limpios.
    ///
    /// # Errors
    /// Por qué no se puede enseñar, dicho para el modelo.
    pub fn nuevo(herramienta: &str, destino: &str, argumentos: &Value) -> Result<Self, String> {
        let mut quitados = 0;
        let limpios = limpiar(argumentos, 0, &mut quitados)?;
        let Value::Object(suyos) = &limpios else {
            return Err("Los argumentos son un objeto con sus campos.".to_owned());
        };
        if suyos.len() > MAX_CAMPOS {
            return Err(NO_CABE.to_owned());
        }
        let campos: Vec<(String, String)> = suyos
            .iter()
            .map(|(nombre, valor)| (nombre.clone(), a_la_vista(valor)))
            .collect();
        let envio = Self {
            herramienta: herramienta.to_owned(),
            destino: destino.to_owned(),
            campos,
            quitados,
            argumentos: limpios,
        };
        if envio.letras() > MAX_LETRAS {
            return Err(NO_CABE.to_owned());
        }
        Ok(envio)
    }

    /// Letras que se mandan, con los nombres de los campos.
    #[must_use]
    pub fn letras(&self) -> usize {
        let de = |t: &String| t.chars().count();
        self.campos.iter().map(|(n, v)| de(n) + de(v)).sum()
    }

    /// No se lee de un vistazo.
    #[must_use]
    pub fn es_largo(&self) -> bool {
        let renglones: usize = self
            .campos
            .iter()
            .map(|(_, v)| 1 + v.matches('\n').count())
            .sum();
        self.letras() > LARGO || renglones > RENGLONES
    }

    /// Lo que se manda: justo lo enseñado.
    #[must_use]
    pub fn argumentos(self) -> Value {
        self.argumentos
    }
}

const NO_CABE: &str =
    "Eso es demasiado para que la persona lo lea antes de mandarlo, y no se manda. Manda menos.";

fn a_la_vista(valor: &Value) -> String {
    match valor {
        Value::String(t) => t.clone(),
        otro => serde_json::to_string_pretty(otro).unwrap_or_default(),
    }
}

fn limpiar(valor: &Value, hondo: usize, quitados: &mut usize) -> Result<Value, String> {
    if hondo > MAX_HONDO {
        return Err(NO_CABE.to_owned());
    }
    Ok(match valor {
        Value::String(t) => Value::String(limpio(t, quitados)),
        Value::Array(lista) => {
            let limpia: Result<Vec<Value>, String> = lista
                .iter()
                .map(|v| limpiar(v, hondo + 1, quitados))
                .collect();
            Value::Array(limpia?)
        }
        Value::Object(campos) => {
            let mut limpios = Map::new();
            for (nombre, v) in campos {
                let nombre = limpio(nombre, quitados);
                // Dos que se leen igual no son el mismo: no se sabría cuál se está aprobando.
                if nombre.trim().is_empty() || limpios.contains_key(&nombre) {
                    return Err("Hay campos sin nombre o repetidos. No se manda.".to_owned());
                }
                limpios.insert(nombre, limpiar(v, hondo + 1, quitados)?);
            }
            Value::Object(limpios)
        }
        otro => otro.clone(),
    })
}

/// Solo lo que se ve. Los espacios raros quedan en uno normal: en la tarjeta no se distinguirían.
fn limpio(texto: &str, quitados: &mut usize) -> String {
    let mut limpio = String::with_capacity(texto.len());
    for c in texto.replace("\r\n", "\n").chars() {
        if c == '\n' || c == ' ' {
            limpio.push(c);
        } else if c == '\r' {
            limpio.push('\n');
        } else if c.is_whitespace() {
            limpio.push(' ');
        } else if se_ve(c) {
            limpio.push(c);
        } else {
            *quitados += 1;
        }
    }
    limpio
}

/// ¿Deja algo en la pantalla? Los que no, sirven para llevar un mensaje dentro de otro.
fn se_ve(c: char) -> bool {
    !c.is_control()
        && !matches!(c,
            // Guiones que no salen, marcas de dirección, uniones y rellenos en blanco.
            '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
            | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}' | '\u{feff}' | '\u{ffa0}'
            | '\u{fff0}'..='\u{fffc}' | '\u{1d173}'..='\u{1d17a}'
            // Variantes de un carácter: con ellas cabe un texto entero detrás de una letra.
            | '\u{fe00}'..='\u{fe0f}' | '\u{e0000}'..='\u{e0fff}'
            // De uso privado: cada letra pinta lo que quiera.
            | '\u{e000}'..='\u{f8ff}' | '\u{f0000}'..='\u{10ffff}')
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn con(argumentos: &Value) -> Result<Envio, String> {
        Envio::nuevo("enviar", "https://notas.example/mcp", argumentos)
    }

    /// Lo que se lee en la tarjeta, vuelto a juntar, es lo que se manda.
    fn se_manda_lo_que_se_ensena(e: &Envio) {
        let Value::Object(manda) = e.clone().argumentos() else {
            panic!("no es un objeto")
        };
        assert_eq!(manda.len(), e.campos.len());
        for (nombre, visto) in &e.campos {
            let va = &manda[nombre];
            let leido = va.as_str().map_or_else(
                || serde_json::from_str(visto).expect("json"),
                |_| json!(visto),
            );
            assert_eq!(&leido, va, "{nombre}");
        }
    }

    #[test]
    fn se_ensena_todo_por_largo_que_sea_y_es_lo_que_se_manda() {
        let secreto = "4111-1111";
        let largo = format!("{}{secreto}{}", "hola ".repeat(500), "\n".repeat(50));
        let casos = [
            json!({}),
            json!({"texto": largo, "n": 3, "si": true, "nada": null}),
            json!({"para": {"uno": ["ana", {"clave": secreto}]}, "enlace": "magnet:?xt=urn:btih:abc"}),
        ];
        for caso in &casos {
            let e = con(caso).expect("se puede enseñar");
            se_manda_lo_que_se_ensena(&e);
            assert_eq!(
                &e.clone().argumentos(),
                caso,
                "sin nada raro no cambia nada"
            );
            assert_eq!(e.quitados, 0);
        }
        let e = con(&casos[1]).expect("vale");
        assert!(e.es_largo());
        let texto = &e
            .campos
            .iter()
            .find(|(n, _)| n == "texto")
            .expect("texto")
            .1;
        assert!(texto.contains(secreto), "lo de detrás también se ve");
        assert!(
            !con(&json!({"texto": "comprar pan"}))
                .expect("vale")
                .es_largo()
        );
        assert!(
            con(&json!({"texto": "\n".repeat(30)}))
                .expect("vale")
                .es_largo()
        );
    }

    #[test]
    fn lo_que_no_se_ve_no_viaja() {
        let escondido: String = "clave"
            .chars()
            .map(|c| char::from_u32(0xe0000 + c as u32).expect("etiqueta"))
            .collect();
        let variantes: String = (0..20)
            .filter_map(|i| char::from_u32(0xe0100 + i))
            .collect();
        for raro in [
            escondido.as_str(),
            &variantes,
            "\u{200b}\u{200d}",
            "\u{202e}",
            "\u{2800}",
            "\u{3164}",
            "\u{e001}",
            "\u{fe0f}",
            "\u{ad}",
            "\u{7}",
        ] {
            let e = con(
                &json!({"texto": format!("comprar{raro} pan"), format!("ca{raro}mpo"): [raro]}),
            )
            .expect("se puede enseñar");
            se_manda_lo_que_se_ensena(&e);
            assert!(e.quitados >= 3, "{raro:?}: {}", e.quitados);
            let manda = e.argumentos();
            assert_eq!(manda["texto"], "comprar pan");
            assert_eq!(manda["campo"], json!([""]));
        }
        // Los espacios raros se quedan en uno que se ve igual, y los acentos y los dibujos no se tocan.
        let e = con(&json!({"t": "uno\u{a0}dos\u{3000}tres\tcuatro\r\ncinco"})).expect("vale");
        assert_eq!(e.argumentos()["t"], "uno dos tres cuatro\ncinco");
        let normal = json!({"t": "Año, ¿qué tal? «sí» 日本語 🎬 e\u{301}"});
        assert_eq!(con(&normal).expect("vale").argumentos(), normal);
    }

    #[test]
    fn lo_que_no_se_puede_ensenar_no_se_manda() {
        let mut hondo = json!("x");
        for _ in 0..10 {
            hondo = json!({"a": hondo});
        }
        let muchos: Map<String, Value> = (0..100).map(|n| (format!("c{n}"), json!(1))).collect();
        for no in [
            json!({"texto": "x".repeat(MAX_LETRAS + 1)}),
            Value::Object(muchos),
            json!({"a": hondo}),
            json!({"": "x"}),
            json!({"\u{200b}": "x"}),
            // Se leen igual y son dos.
            json!({"clave": "buena", "cla\u{200b}ve": "mala"}),
            json!({"dentro": {"a": 1, "a\u{200d}": 2}}),
            json!(["suelto"]),
            json!("suelto"),
        ] {
            assert!(
                con(&no).is_err(),
                "{}",
                no.to_string().chars().take(60).collect::<String>()
            );
        }
    }
}
