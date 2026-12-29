//! Qué deja hacer cada licencia, en frases. Es un resumen: lo que vale es el texto, que se enlaza.

use serde_json::Value;

/// La licencia de un modelo.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Licencia {
    /// Cómo se llama; vacío si no consta.
    pub nombre: String,
    /// Lo que deja y lo que no, en frases cortas.
    pub permite: Vec<&'static str>,
    /// Dónde está el texto.
    pub texto: Option<String>,
}

const LIBRE: &[&str] = &["Puedes usarlo para lo que quieras, también para ganar dinero"];
const CITANDO: &[&str] = &[
    "Puedes usarlo para lo que quieras, también para ganar dinero",
    "Tienes que decir quién lo ha hecho",
];
const COPYLEFT: &[&str] = &[
    "Puedes usarlo para lo que quieras, también para ganar dinero",
    "Si repartes algo hecho a partir de él, tiene que llevar la misma licencia",
];
const SIN_DINERO: &[&str] = &["No se puede usar para ganar dinero"];
const CON_REGLAS: &[&str] = &["Puedes usarlo, con las normas que pone quien lo ha hecho"];

/// La de Hugging Face, por su nombre corto. `propia` es el que le ha puesto su autor si es suya.
pub(super) fn de_huggingface(corta: &str, propia: Option<&str>, texto: Option<String>) -> Licencia {
    let corta = corta.to_ascii_lowercase();
    let permite = match corta.as_str() {
        "" => &[][..],
        "apache-2.0"
        | "mit"
        | "bsd-2-clause"
        | "bsd-3-clause"
        | "isc"
        | "zlib"
        | "bsl-1.0"
        | "unlicense"
        | "cc0-1.0"
        | "wtfpl"
        | "artistic-2.0"
        | "cdla-permissive-2.0"
        | "openmdw-1.0" => LIBRE,
        "cc-by-4.0" | "cc-by-3.0" | "cc-by-2.0" => CITANDO,
        "gpl-3.0" | "agpl-3.0" | "lgpl-3.0" | "gpl-2.0" | "mpl-2.0" | "cc-by-sa-4.0" => COPYLEFT,
        otra if otra.contains("-nc") || otra.contains("noncommercial") => SIN_DINERO,
        _ if propia.is_some_and(|p| {
            let p = p.to_ascii_lowercase();
            p.contains("non-commercial") || p.contains("noncommercial") || p.contains("research")
        }) =>
        {
            SIN_DINERO
        }
        _ => CON_REGLAS,
    };
    let nombre = match (corta.as_str(), propia) {
        ("other", Some(propia)) => super::nombre_llano(propia),
        ("other", None) => "Propia de su autor".to_owned(),
        _ => super::nombre_llano(&corta),
    };
    Licencia {
        nombre,
        permite: permite.to_vec(),
        texto,
    }
}

/// Los usos que cobran, como los marca su autor. Civitai los da en una lista y también en un texto: «{Image,RentCivit}».
pub(super) fn usos_de_civitai(modelo: &Value) -> Vec<&str> {
    match &modelo["allowCommercialUse"] {
        Value::Array(usos) => usos.iter().filter_map(Value::as_str).collect(),
        Value::String(usos) => usos
            .trim_matches(['{', '}'])
            .split(',')
            .map(|uso| uso.trim_matches([' ', '"']))
            .collect(),
        _ => Vec::new(),
    }
}

/// Lo mismo en una frase, para una lista de resultados. Nada si el modelo no lo dice.
pub(crate) fn en_corto(modelo: &Value) -> Option<&'static str> {
    if modelo["allowCommercialUse"].is_null() {
        return None;
    }
    let usos = usos_de_civitai(modelo);
    let sin_citar = modelo["allowNoCredit"].as_bool() == Some(true);
    Some(
        match (usos.contains(&"Sell"), usos.contains(&"Image"), sin_citar) {
            (true, _, true) => "Se puede vender",
            (true, _, false) => "Se puede vender, citando a su autor",
            (false, true, true) => "Se venden las imágenes, no el modelo",
            (false, true, false) => "Se venden las imágenes, no el modelo, citando a su autor",
            (false, false, true) => "Sin uso comercial",
            (false, false, false) => "Sin uso comercial, citando a su autor",
        },
    )
}

/// La de Civitai: cada autor marca qué deja hacer.
pub(super) fn de_civitai(
    comercial: &[&str],
    sin_citar: bool,
    cambiar: bool,
    otra_licencia: bool,
    pagina: &str,
) -> Licencia {
    let con = |que: &str| comercial.contains(&que);
    let permite = vec![
        if con("Image") {
            "Puedes vender las imágenes que hagas"
        } else {
            "Las imágenes que hagas no se pueden vender"
        },
        if con("Sell") {
            "Puedes vender el modelo"
        } else {
            "El modelo no se puede vender"
        },
        if sin_citar {
            "No hace falta decir quién lo ha hecho"
        } else {
            "Tienes que decir quién lo ha hecho"
        },
        match (cambiar, otra_licencia) {
            (false, _) => "No se pueden repartir mezclas hechas con él",
            (true, true) => "Puedes repartir mezclas hechas con él",
            (true, false) => "Puedes repartir mezclas hechas con él, con estas mismas normas",
        },
    ];
    Licencia {
        nombre: "La que pone su autor en Civitai".to_owned(),
        permite,
        texto: Some(pagina.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_dice_lo_que_deja_y_no_se_supone_lo_que_no_consta() {
        let hf = |corta, propia| de_huggingface(corta, propia, None);
        assert_eq!(hf("apache-2.0", None).permite, LIBRE);
        assert_eq!(hf("cc-by-nc-4.0", None).permite, SIN_DINERO);
        assert_eq!(hf("llama3.2", None).permite, CON_REGLAS);
        let propia = hf("other", Some("flux-1-dev-non-commercial-license"));
        assert_eq!(propia.permite, SIN_DINERO);
        assert_eq!(propia.nombre, "flux-1-dev-non-commercial-license");
        assert_eq!(hf("", None), Licencia::default());
    }

    #[test]
    fn los_usos_de_civitai_se_leen_en_lista_y_en_texto() {
        let modelo = |usos: &str, sin_citar: bool| -> Value {
            let suyo = format!(r#"{{"allowCommercialUse":{usos},"allowNoCredit":{sin_citar}}}"#);
            serde_json::from_str(&suyo).expect("modelo")
        };
        for usos in [r#"["Image","RentCivit"]"#, r#""{Image,RentCivit}""#] {
            let m = modelo(usos, false);
            assert_eq!(usos_de_civitai(&m), ["Image", "RentCivit"]);
            assert_eq!(
                en_corto(&m),
                Some("Se venden las imágenes, no el modelo, citando a su autor")
            );
        }
        assert_eq!(en_corto(&modelo("[]", true)), Some("Sin uso comercial"));
        assert_eq!(
            en_corto(&modelo(r#""{Sell}""#, true)),
            Some("Se puede vender")
        );
        assert_eq!(en_corto(&Value::Null), None);
    }

    #[test]
    fn la_de_civitai_dice_las_cuatro_cosas() {
        let l = de_civitai(
            &["Image", "RentCivit"],
            false,
            true,
            false,
            "https://civitai.com/models/1",
        );
        assert_eq!(l.permite.len(), 4);
        assert!(l.permite[0].starts_with("Puedes vender las imágenes"));
        assert!(l.permite[1].contains("no se puede vender"));
        assert!(l.permite[2].starts_with("Tienes que decir"));
        assert!(l.permite[3].contains("mismas normas"));
    }
}
