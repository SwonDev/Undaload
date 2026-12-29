//! La comprobación final: lo que ha contestado, contra lo que ha leído. La hace el mismo modelo, que con el dato y la frase delante ve lo
//! que se le ha escapado al escribirla. Aquí no se toca el texto: se dice qué no se sostiene, y lo vuelve a escribir él.

use serde::Deserialize;

use super::cerebro::{Cerebro, Con, Dicho};
use crate::client::ChatError;

const ORDENES: &str = include_str!("sostiene.txt");
const PROMESA: &str = include_str!("promesa.txt");
/// Letras de lo leído que se le dan: lo último es lo que cuenta.
const CABEN: usize = 14_000;

/// Una frase que no sale de lo leído.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Suelta {
    pub says: String,
    pub read: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Repaso {
    wrong: Vec<Suelta>,
}

/// Desde aquí ya cuenta algo: de qué va una película, por ejemplo.
const LARGA: usize = 180;

/// ¿Dice algo que se pueda comprobar? Un consejo o una broma no se repasan.
#[must_use]
pub fn hay_que_mirar(dice: &str) -> bool {
    const LO_DICEN: [&str; 22] = [
        "español",
        "castellano",
        "latino",
        "inglés",
        "doblad",
        "subtitul",
        "idioma",
        "spanish",
        "english",
        "dubbed",
        "subtitle",
        "language",
        "中文",
        "西班牙",
        "英语",
        "配音",
        "no existe",
        "no hay",
        "no consta",
        "doesn't exist",
        "there is no",
        "没有",
    ];
    let llano = dice.to_lowercase();
    dice.chars().count() > LARGA
        || dice.chars().any(|c| c.is_ascii_digit())
        || LO_DICEN.iter().any(|p| llano.contains(p))
}

/// Lo que no se sostiene de esa respuesta. Vacío, si todo sale de lo leído o si no se ha entendido al que repasa.
///
/// # Errors
/// Si el modelo no contesta.
pub async fn repasar(
    cerebro: &impl Cerebro,
    leido: &str,
    dice: &str,
) -> Result<Vec<Suelta>, ChatError> {
    let leido = lo_ultimo(leido);
    let pide = Dicho::Persona(format!("READ:\n{leido}\n\nANSWER:\n{dice}"));
    let contesta = cerebro
        .contestar(ORDENES, &[pide], Con::Nada, &|_| {})
        .await?;
    Ok(leer(&contesta.texto, dice))
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct EnElAire {
    hanging: Vec<String>,
}

/// Lo que ha dicho que hace y no ha hecho nadie, con el turno ya acabado. No se mira con qué palabras lo dice: se le enseña a quien lo
/// comprueba lo que se ha llamado y lo que ha salido.
///
/// # Errors
/// Si el modelo no contesta.
pub async fn en_el_aire(
    cerebro: &impl Cerebro,
    persona: &str,
    hecho: &str,
    dice: &str,
) -> Result<Vec<String>, ChatError> {
    let pide = Dicho::Persona(format!(
        "PERSON:\n{persona}\n\nDONE:\n{hecho}\n\nANSWER:\n{dice}"
    ));
    let contesta = cerebro
        .contestar(PROMESA, &[pide], Con::Nada, &|_| {})
        .await?;
    let suyas: EnElAire = en_json(&contesta.texto);
    let mut suyas = suyas.hanging;
    // Lo que ha quedado sin contestar lo dice con las palabras de ella.
    suyas.retain(|frase| la_ha_dicho(frase, dice) || la_ha_dicho(frase, persona));
    Ok(suyas)
}

fn en_json<T: Default + serde::de::DeserializeOwned>(contesta: &str) -> T {
    let trozo = contesta.find('{').zip(contesta.rfind('}'));
    let trozo = trozo.and_then(|(a, b)| contesta.get(a..=b));
    trozo
        .and_then(|t| serde_json::from_str(t).ok())
        .unwrap_or_default()
}

fn la_ha_dicho(frase: &str, dice: &str) -> bool {
    let frase = frase.trim_matches(|c: char| !c.is_alphanumeric());
    !frase.is_empty() && dice.contains(frase)
}

fn lo_ultimo(leido: &str) -> String {
    let sobran = leido.chars().count().saturating_sub(CABEN);
    leido.chars().skip(sobran).collect()
}

/// Solo vale lo que de verdad ha dicho.
fn leer(contesta: &str, dice: &str) -> Vec<Suelta> {
    let mut suyas = en_json::<Repaso>(contesta).wrong;
    suyas.retain(|s| la_ha_dicho(&s.says, dice));
    suyas
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn solo_cuenta_lo_que_ha_dicho() {
        let dice = "La colección está en español, y The General dura 78 minutos.";
        let contesta = r#"```json
{"wrong":[{"says":"está en español,","read":"nobody says"},{"says":"dura 90 minutos","read":""}]}
```"#;
        let suyas = leer(contesta, dice);
        assert_eq!(suyas.len(), 1);
        assert_eq!(suyas[0].says, "está en español,");
        assert!(leer("no sé", dice).is_empty() && leer(r#"{"wrong":[]}"#, dice).is_empty());
    }

    #[test]
    fn de_lo_que_queda_en_el_aire_solo_cuenta_lo_que_ha_dicho() {
        let leidas = |t: &str| en_json::<EnElAire>(t).hanging;
        assert_eq!(
            leidas(r#"{"hanging": ["Voy a bajarla"]}"#),
            ["Voy a bajarla"]
        );
        assert!(leidas("ninguna").is_empty());
        assert!(la_ha_dicho("Voy a bajarla.", "Es esta. ¡Voy a bajarla!"));
        assert!(!la_ha_dicho("La borro", "Es esta.") && !la_ha_dicho("…", "Es esta…"));
    }

    #[test]
    fn una_charla_no_se_repasa() {
        assert!(!hay_que_mirar("Uf, eso duele. ¿Qué ha pasado?"));
        assert!(hay_que_mirar(
            "La colección completa en español está, pero pesa muchísimo."
        ));
        // Lo que ha hecho lo dicen los recibos: de eso no se le pregunta a nadie.
        assert!(!hay_que_mirar("Hecho, la he quitado."));
    }
}
