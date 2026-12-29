//! Cómo pide cada modelo que se le hable: cuánto razona y con qué muestreo, según la ficha de quien lo publica. De uno que no está aquí no se
//! manda nada, y manda lo que traiga él de serie.

use serde_json::{Value, json};

/// Lo que recomienda quien lo ha hecho.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Ficha {
    /// Con esto en su nombre, es él: «muse-glimmer-1.5-30b», «Muse-Glimmer-1.5-30B-Q4_K_M.gguf».
    nombre: &'static str,
    razona: &'static str,
    temperatura: f64,
    top_p: f64,
    top_k: u32,
    min_p: Option<f64>,
}

/// Leídas el 29-12-2026. Vale la primera que casa.
const FICHAS: [Ficha; 3] = [
    // El de la app, sin censura y comprimido a 2 bits: con lo de su ficha inventa palabras. Medido a ciegas en el MacBook, 99 respuestas:
    // así son menos. Es provisional, hasta saber si es la compresión o el motor.
    Ficha {
        nombre: "qwen435ba3buncensored",
        razona: "high",
        temperatura: 0.6,
        top_p: 0.9,
        top_k: 20,
        min_p: Some(0.0),
    },
    // huggingface.co/meta-models/Muse-Glimmer-1.5-30B: «Best Practices» y generation_config.json. Admite low, medium, high y xhigh, y para
    // tareas de agente recomienda high o xhigh.
    Ficha {
        nombre: "museglimmer",
        razona: "high",
        temperatura: 1.0,
        top_p: 0.95,
        top_k: 64,
        min_p: None,
    },
    // huggingface.co/Qwen/Qwen4-35B-A3B: «Thinking Mode» y generation_config.json. De serie, high y conservando lo razonado.
    Ficha {
        nombre: "qwen4",
        razona: "high",
        temperatura: 1.0,
        top_p: 0.95,
        top_k: 20,
        min_p: None,
    },
];

/// Lo que puede elegir la persona. Lo admiten los dos.
pub const CUANTO: [&str; 3] = ["low", "high", "xhigh"];

fn la_suya(modelo: &str) -> Option<&'static Ficha> {
    let llano: String = modelo
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    FICHAS.iter().find(|f| llano.contains(f.nombre))
}

/// Cuánto razona ese modelo si nadie dice otra cosa. Nada, si no se sabe cómo pedírselo.
#[must_use]
pub fn de_serie(modelo: &str) -> Option<&'static str> {
    la_suya(modelo).map(|f| f.razona)
}

/// Pone en la petición lo que recomienda la ficha de ese modelo, y cuánto razona si lo ha elegido la persona.
pub(super) fn poner(cuerpo: &mut Value, modelo: &str, elegido: Option<&str>) {
    let Some(f) = la_suya(modelo) else {
        return;
    };
    let razona = elegido.filter(|e| CUANTO.contains(e)).unwrap_or(f.razona);
    cuerpo["temperature"] = json!(f.temperatura);
    cuerpo["top_p"] = json!(f.top_p);
    cuerpo["top_k"] = json!(f.top_k);
    if let Some(min_p) = f.min_p {
        cuerpo["min_p"] = json!(min_p);
    }
    cuerpo["chat_template_kwargs"] = json!({"reasoning_effort": razona});
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn lo_que_elige_ella_manda_y_lo_que_no_existe_no() {
        for (elige, sale) in [
            ("low", "low"),
            ("xhigh", "xhigh"),
            ("off", "high"),
            ("", "high"),
        ] {
            let mut cuerpo = json!({});
            poner(&mut cuerpo, "qwen4-35b-a3b", Some(elige));
            assert_eq!(cuerpo["chat_template_kwargs"]["reasoning_effort"], sale);
        }
        assert_eq!(de_serie("muse-glimmer-1.5-30b"), Some("high"));
        assert_eq!(de_serie("otro-9b"), None);
    }

    #[test]
    fn el_de_la_app_va_con_lo_medido_y_no_con_lo_de_su_ficha() {
        for nombre in [
            "qwen4-35b-a3b-uncensored",
            "Qwen4-35B-A3B-Uncensored-AD-IQ2_XS.gguf",
        ] {
            let mut cuerpo = json!({});
            poner(&mut cuerpo, nombre, None);
            assert_eq!(
                (&cuerpo["temperature"], &cuerpo["top_p"]),
                (&json!(0.6), &json!(0.9))
            );
            assert_eq!(cuerpo["min_p"], 0.0, "{nombre}");
        }
        let mut cuerpo = json!({});
        poner(&mut cuerpo, "qwen4-35b-a3b", None);
        assert_eq!(cuerpo["temperature"], 1.0);
        assert!(cuerpo.get("min_p").is_none());
    }

    #[test]
    fn cada_uno_con_lo_de_su_ficha_y_del_que_no_se_sabe_nada() {
        for (nombre, k) in [
            ("muse-glimmer-1.5-30b", 64),
            ("Muse-Glimmer-1.5-30B-Uncensored-Q4_K_M.gguf", 64),
            ("qwen4-35b-a3b", 20),
        ] {
            let mut cuerpo = json!({});
            poner(&mut cuerpo, nombre, None);
            assert_eq!(cuerpo["top_k"], k, "{nombre}");
            assert_eq!(cuerpo["temperature"], 1.0);
            assert_eq!(cuerpo["chat_template_kwargs"]["reasoning_effort"], "high");
        }
        let mut cuerpo = json!({"model": "otro"});
        poner(&mut cuerpo, "otro-9b", Some("low"));
        assert_eq!(cuerpo, json!({"model": "otro"}));
    }
}
