//! Quien escribe una extensión. Es una charla aparte y limpia: lleva lo que ha tecleado la persona, cómo se escriben y, si no va, el fallo
//! de la prueba. Lo que se ha leído en una web, en un archivo o en un título no llega aquí, así que nada de fuera puede pedir una.

use super::cerebro::{Cerebro, Con, Dicho};
use crate::client::ChatError;

const ORDENES: &str = include_str!("extension.txt");
/// Lo que contesta si con lo que hay no se puede.
const NO: &str = "no_se_puede:";

/// Lo que ha escrito.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Escrita {
    /// El archivo entero, sin comprobar.
    Archivo(String),
    /// No se puede hacer, y por qué.
    NoSePuede(String),
}

/// Con qué empieza: lo que pide la persona, con sus palabras, y el archivo que ya hay si es para cambiarlo.
#[must_use]
pub fn encargo(pedido: &str, hay: Option<&str>) -> Vec<Dicho> {
    let dice = hay.map_or_else(
        || pedido.to_owned(),
        |hay| {
            format!(
                "[De la app] Esta es la extensión que ya tiene. Cámbiala como pide y escríbela entera:\n{hay}\n\nLo que pide:\n{pedido}"
            )
        },
    );
    vec![Dicho::Persona(dice)]
}

/// Para que la arregle: lo que había escrito y por qué no va.
pub fn no_va(charla: &mut Vec<Dicho>, escrita: String, fallo: &str) {
    let fallo: String = fallo.chars().take(600).collect();
    charla.push(Dicho::Asistente {
        texto: escrita,
        llamadas: Vec::new(),
    });
    charla.push(Dicho::Persona(format!(
        "[De la app] Al probarla con datos de mentira ha fallado: {fallo}\nEscribe la extensión entera otra vez, arreglada y en el mismo formato."
    )));
}

/// Pide que la escriba. `idioma` es el de los textos que lee la persona.
///
/// # Errors
/// Si el modelo no contesta.
pub async fn escribir<C: Cerebro>(
    cerebro: &C,
    charla: &[Dicho],
    idioma: &str,
) -> Result<Escrita, ChatError> {
    let ordenes = ORDENES.replace("{idioma}", idioma);
    let c = cerebro
        .contestar(&ordenes, charla, Con::Nada, &|_| {})
        .await?;
    Ok(leer(&c.texto))
}

/// Lo que hay en lo que ha contestado, sin lo que lo envuelva.
fn leer(texto: &str) -> Escrita {
    if let Some((_, porque)) = texto.split_once(NO) {
        let porque = porque.trim().lines().next().unwrap_or_default();
        return Escrita::NoSePuede(porque.to_owned());
    }
    let desde = texto.find("nombre:").unwrap_or(0);
    let suyo = &texto[desde..];
    // Puede venir entre las comillas con que se escribe el código en una charla.
    let suyo = suyo.split("\n```").next().unwrap_or(suyo);
    Escrita::Archivo(suyo.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_queda_con_el_archivo_y_con_el_no() {
        let suyo = "nombre: Hoy\nclase: medidor\n---\nfunction haz(e) { return {}; }";
        for dicho in [
            suyo.to_owned(),
            format!("Aquí la tienes:\n```\n{suyo}\n```\nEspero que sirva."),
            format!("\n{suyo}\n\n"),
        ] {
            assert_eq!(leer(&dicho), Escrita::Archivo(suyo.to_owned()));
        }
        assert_eq!(
            leer("no_se_puede: aquí no se ve Spotify.\nLo siento"),
            Escrita::NoSePuede("aquí no se ve Spotify.".to_owned())
        );
    }

    #[test]
    fn las_ordenes_dicen_el_idioma_y_el_arreglo_lleva_el_fallo() {
        assert!(ORDENES.contains("{idioma}"));
        let mut c = encargo("lo que comparto cada día", Some("nombre: x"));
        no_va(&mut c, "nombre: y".to_owned(), &"z".repeat(5_000));
        assert_eq!(c.len(), 3);
        assert!(c.iter().map(Dicho::largo).sum::<usize>() < 1_500);
    }
}
