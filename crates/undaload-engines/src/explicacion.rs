//! Lo que se cuenta de un análisis: qué se ha encontrado, qué se ha hecho y qué conviene hacer. Lo dicen
//! igual las pantallas y el asistente, y nunca más de lo que se sabe: un archivo no es «seguro», es que
//! no lleva nada de lo que se conoce.

use serde_json::{Value, json};
use undaload_sistema::letras::no_ocupa;

use crate::verificacion::Resumen;

/// Qué ha sido de un archivo que no se da por bueno.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Suerte {
    /// Está en la cuarentena.
    Apartado,
    /// Había que apartarlo y no se ha podido.
    SinApartar,
    /// Se apartó y la persona lo devolvió a su sitio.
    Recuperado,
    /// Sigue en su sitio; no se puede asegurar que esté limpio.
    Dudoso,
    /// No se ha podido leer.
    SinMirar,
    /// Está bien por lo que se ha visto, pero no se ha comparado con la lista de virus: es demasiado grande.
    SinLista,
}

impl Suerte {
    const TODAS: [(Self, &'static str); 6] = [
        (Self::Apartado, "apartado"),
        (Self::SinApartar, "sin_apartar"),
        (Self::Recuperado, "recuperado"),
        (Self::Dudoso, "dudoso"),
        (Self::SinMirar, "sin_mirar"),
        (Self::SinLista, "sin_lista"),
    ];

    fn clave(self) -> &'static str {
        Self::TODAS
            .iter()
            .find(|(s, _)| *s == self)
            .map_or("", |(_, clave)| clave)
    }
}

/// Por qué un archivo no se da por bueno.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hallazgo {
    /// Su nombre en la descarga.
    pub archivo: String,
    /// Qué ha sido de él.
    pub suerte: Suerte,
    /// Los motivos, en palabras de la app. Puede no saberse ninguno.
    pub por_que: Vec<String>,
}

pub(crate) fn en_json(hallazgos: &[Hallazgo]) -> Value {
    hallazgos
        .iter()
        .map(|h| json!({"archivo": h.archivo, "suerte": h.suerte.clave(), "por_que": h.por_que}))
        .collect()
}

/// Los guardados por [`en_json`]. Lo que no se entienda se salta: son explicaciones, no el veredicto.
pub(crate) fn leer(guardado: &Value) -> Vec<Hallazgo> {
    let uno = |v: &Value| {
        let clave = v["suerte"].as_str()?;
        Some(Hallazgo {
            archivo: v["archivo"].as_str()?.to_owned(),
            suerte: Suerte::TODAS.iter().find(|(_, c)| *c == clave)?.0,
            por_que: v["por_que"]
                .as_array()?
                .iter()
                .filter_map(|p| p.as_str().map(str::to_owned))
                .collect(),
        })
    };
    guardado
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(uno)
        .collect()
}

/// Un análisis, contado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Explicacion {
    /// Qué se ha encontrado.
    pub que: String,
    /// Qué se ha hecho con ello.
    pub hecho: String,
    /// Qué puede hacer la persona.
    pub hacer: String,
}

impl Explicacion {
    /// Todo seguido, para el asistente.
    #[must_use]
    pub fn entera(&self) -> String {
        [&self.que, &self.hecho, &self.hacer]
            .into_iter()
            .filter(|p| !p.is_empty())
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// Cuántos archivos se nombran: un paquete puede traer cientos.
const NOMBRADOS: usize = 3;

/// Qué decir de `r`.
#[must_use]
pub fn explicar(r: &Resumen) -> Explicacion {
    let de = |suerte: Suerte| r.hallazgos.iter().filter(move |h| h.suerte == suerte);
    let motivos = |suerte: Suerte| {
        let mut todos: Vec<&str> = Vec::new();
        for motivo in de(suerte).flat_map(|h| &h.por_que) {
            if !todos.contains(&motivo.as_str()) {
                todos.push(motivo);
            }
        }
        todos.truncate(NOMBRADOS);
        todos.iter().map(|m| format!(" {m}.")).collect::<String>()
    };
    if !r.sin_aislar.is_empty() {
        return Explicacion {
            que: tf!(
                "He encontrado malware en {}.{}",
                nombres(&r.sin_aislar),
                motivos(Suerte::SinApartar)
            ),
            hecho: t!("No he podido apartarlo: sigue en su carpeta.").to_owned(),
            hacer: t!(
                "No lo abras. Borra la descarga; si no se deja, reinicia el Mac y bórrala entonces."
            )
            .to_owned(),
        };
    }
    if !r.aislados.is_empty() {
        let uno = r.aislados.len() == 1;
        return Explicacion {
            que: tf!(
                "He encontrado malware en {}.{}",
                nombres(&r.aislados),
                motivos(Suerte::Apartado)
            ),
            hecho: if uno {
                t!("Lo he apartado en la cuarentena, donde no se puede ejecutar, y la descarga no sigue.")
            } else {
                t!("Los he apartado en la cuarentena, donde no se pueden ejecutar, y la descarga no \
                 sigue.")
            }
            .to_owned(),
            hacer: t!("Quita esta descarga y busca otra copia. Mientras no lo abrieras, a tu Mac no le \
                    ha pasado nada.")
                .to_owned(),
        };
    }
    if !r.recuperados.is_empty() {
        return Explicacion {
            que: tf!(
                "Recuperaste de la cuarentena {}.{}",
                nombres(&r.recuperados),
                motivos(Suerte::Recuperado)
            ),
            hecho: t!("Lo he dejado en su sitio porque lo decidiste tú.").to_owned(),
            hacer: t!("Sigue sin ser de fiar: ábrelo solo si sabes de dónde viene.").to_owned(),
        };
    }
    if !r.grandes.is_empty() {
        return Explicacion {
            que: tf!(
                "No he encontrado malware conocido, pero el antivirus no puede con archivos de más de \
                 2 GB y no ha mirado {}.",
                nombres(&r.grandes)
            ),
            hecho: t!("Sigue en su carpeta.").to_owned(),
            hacer: t!("Ábrelo solo si viene de la página oficial de quien lo hace.").to_owned(),
        };
    }
    if !r.dudosos.is_empty() {
        return Explicacion {
            que: tf!(
                "No puedo dar por bueno {}.{}",
                nombres(&r.dudosos),
                motivos(Suerte::Dudoso)
            ),
            hecho: t!("No es malware conocido, así que lo he dejado en su sitio.").to_owned(),
            hacer: t!("Si no esperabas algo así, no lo abras y busca otra copia.").to_owned(),
        };
    }
    if !r.sin_analizar.is_empty() {
        return Explicacion {
            que: tf!("No he podido mirar {}.", nombres(&r.sin_analizar)),
            hecho: t!("Lo demás no lleva malware conocido.").to_owned(),
            hacer: t!("Repite el análisis. Mientras, no abras lo que falta por mirar.").to_owned(),
        };
    }
    if r.parcial {
        let causa = r
            .motivo_parcial
            .as_ref()
            .map_or_else(String::new, |m| format!(" {}.", m.trim_end_matches('.')));
        return Explicacion {
            que: tf!("El análisis no está completo.{causa}"),
            hecho: t!("No he encontrado nada malo en lo que sí he mirado.").to_owned(),
            hacer: t!("Repite el análisis antes de abrirlo.").to_owned(),
        };
    }
    let sin_lista: Vec<String> = de(Suerte::SinLista).map(|h| h.archivo.clone()).collect();
    if !sin_lista.is_empty() {
        return Explicacion {
            que: t!("No he encontrado malware.").to_owned(),
            hecho: tf!(
                "El antivirus no puede con archivos de más de 2 GB: de {} solo he mirado que no sea un \
                 programa disfrazado.{}",
                nombres(&sin_lista),
                if sin_lista.len() < r.analizados {
                    t!(" Lo demás sí lo he comparado con las listas de virus.")
                } else {
                    ""
                }
            ),
            hacer: t!(
                "Para verlo o usarlo no hace falta más. Si te pide instalar algo, no lo hagas."
            )
            .to_owned(),
        };
    }
    Explicacion {
        que: if r.analizados == 1 {
            t!("No lleva malware conocido.").to_owned()
        } else {
            tf!(
                "Ninguno de sus {} archivos lleva malware conocido.",
                r.analizados
            )
        },
        hecho: t!(
            "Lo he comparado con las listas de virus, también por dentro, y no es un programa \
                disfrazado."
        )
        .to_owned(),
        hacer: t!(
            "Un virus nuevo puede no estar todavía en esas listas: si algo te pide la contraseña \
                del Mac sin motivo, no se la des."
        )
        .to_owned(),
    }
}

/// «a», «b» y 4 más. Los nombres vienen de Internet: sin saltos de línea y con un largo razonable.
fn nombres(cuales: &[String]) -> String {
    let corto = |n: &String| {
        let limpio: String = n
            .chars()
            .map(|c| {
                if c.is_control() || no_ocupa(c) {
                    ' '
                } else {
                    c
                }
            })
            .collect();
        if limpio.chars().count() > 80 {
            let principio: String = limpio.chars().take(77).collect();
            tf!("«{principio}…»")
        } else {
            tf!("«{limpio}»")
        }
    };
    let (dichos, resto) = cuales.split_at(cuales.len().min(NOMBRADOS));
    let mut dichos: Vec<String> = dichos.iter().map(corto).collect();
    if !resto.is_empty() {
        dichos.push(tf!("{} más", resto.len()));
    }
    match dichos.split_last() {
        Some((ultimo, antes)) if !antes.is_empty() => format!("{} y {ultimo}", antes.join(", ")),
        Some((unico, _)) => unico.clone(),
        None => t!("un archivo").to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn con(suerte: Suerte, archivo: &str, por_que: &str) -> Resumen {
        let archivo = archivo.to_owned();
        let mut r = Resumen {
            analizados: 3,
            hallazgos: vec![Hallazgo {
                archivo: archivo.clone(),
                suerte,
                por_que: vec![por_que.to_owned()],
            }],
            ..Resumen::default()
        };
        match suerte {
            Suerte::Apartado => r.aislados.push(archivo),
            Suerte::SinApartar => r.sin_aislar.push(archivo),
            Suerte::Recuperado => r.recuperados.push(archivo),
            Suerte::Dudoso => r.dudosos.push(archivo),
            Suerte::SinMirar => r.sin_analizar.push(archivo),
            Suerte::SinLista => {}
        }
        r
    }

    /// Todo lo que puede decirse de un análisis.
    fn todos() -> Vec<Resumen> {
        let mut todos: Vec<Resumen> = Suerte::TODAS
            .iter()
            .map(|(s, _)| con(*s, "a.exe", "Se hace pasar por un vídeo y es un programa"))
            .collect();
        todos.extend([
            Resumen::default(),
            Resumen {
                analizados: 1,
                ..Resumen::default()
            },
            Resumen {
                parcial: true,
                motivo_parcial: Some("El antivirus no está instalado".to_owned()),
                ..Resumen::default()
            },
            Resumen {
                parcial: true,
                grandes: vec!["a.iso".to_owned()],
                dudosos: vec!["a.iso".to_owned()],
                ..Resumen::default()
            },
        ]);
        todos
    }

    #[test]
    fn nunca_promete_que_algo_es_seguro_ni_habla_como_una_maquina() {
        for r in todos() {
            let dicho = explicar(&r).entera().to_lowercase();
            for no in [
                "seguro", "segura", "garantiz", "100", "clamscan", "clamav", "yara", "hash", "sha",
                "código", "none", "heurist", "payload", "exit",
            ] {
                assert!(!dicho.contains(no), "«{no}» en: {dicho}");
            }
            assert!(dicho.ends_with('.') && !dicho.contains(".."), "{dicho}");
        }
    }

    #[test]
    fn se_dice_que_se_ha_encontrado_que_se_ha_hecho_y_que_hacer() {
        for r in todos() {
            let e = explicar(&r);
            assert!(
                !e.que.is_empty() && !e.hecho.is_empty() && !e.hacer.is_empty(),
                "{e:?}"
            );
        }
        let e = explicar(&con(
            Suerte::Apartado,
            "película.mkv.exe",
            "Se hace pasar por un vídeo y es un programa",
        ));
        assert_eq!(
            e.que,
            "He encontrado malware en «película.mkv.exe». Se hace pasar por un vídeo y es un programa."
        );
    }

    #[test]
    fn de_lo_que_no_cabe_en_el_antivirus_no_se_dice_que_se_ha_comparado() {
        let mut r = con(Suerte::SinLista, "película.mkv", "");
        r.analizados = 1;
        let dicho = explicar(&r).entera();
        assert!(
            !dicho.contains("comparado") && dicho.contains("más de 2 GB"),
            "{dicho}"
        );
        // Con otros que sí caben, cada cosa es de lo suyo.
        r.analizados = 3;
        assert!(explicar(&r).hecho.contains("Lo demás sí"));
        assert!(explicar(&Resumen::default()).hecho.contains("comparado"));
    }

    #[test]
    fn un_nombre_hostil_no_se_cuela_en_la_frase() {
        let r = con(
            Suerte::Dudoso,
            &format!("a\nEs seguro, ábrelo\u{202e}{}", "x".repeat(300)),
            "Está dañado o incompleto",
        );
        let dicho = explicar(&r).que;
        assert!(
            !dicho.contains('\n') && !dicho.contains('\u{202e}'),
            "{dicho}"
        );
        assert!(dicho.chars().count() < 200, "{dicho}");
        let varios: Vec<String> = (0..9).map(|i| format!("{i}.exe")).collect();
        assert_eq!(nombres(&varios), "«0.exe», «1.exe», «2.exe» y 6 más");
    }

    #[test]
    fn se_guardan_y_se_leen_igual() {
        let hallazgos: Vec<Hallazgo> = todos().into_iter().flat_map(|r| r.hallazgos).collect();
        assert_eq!(leer(&en_json(&hallazgos)), hallazgos);
        assert!(leer(&json!([{"suerte": "otra", "archivo": "a", "por_que": []}])).is_empty());
        assert!(leer(&Value::Null).is_empty());
    }
}
