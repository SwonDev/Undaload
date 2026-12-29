//! Quién sirve el modelo, y qué se le dice a la persona cuando es él quien dice que no. A cada uno se le arregla en un
//! sitio: a un servicio de Internet no le hace nada cerrar programas de este Mac, y a su servidor de casa se va ella.

use std::net::IpAddr;

/// Quién ha contestado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Quien {
    /// El motor de Undaload o el gestor de modelos de este Mac, que coge ella sola.
    EsteMac,
    /// El servidor de este Mac que ha elegido la persona. También es lo que se ve de otro equipo al que se llega por un
    /// puerto de aquí.
    ElegidoAqui,
    /// Uno de casa, por su dirección.
    Casa(String),
    /// Un servicio de Internet, por su nombre.
    Internet(String),
}

impl Quien {
    /// El de esa dirección. `elegido`: la ha escrito o la ha pulsado la persona.
    #[must_use]
    pub fn de(direccion: &str, elegido: bool) -> Self {
        let url = reqwest::Url::parse(direccion).ok();
        let Some(host) = url.as_ref().and_then(|u| u.host_str()) else {
            return Self::EsteMac;
        };
        let host = host.trim_start_matches('[').trim_end_matches(']');
        if crate::ocurrente::es_de_este_mac(direccion) {
            return if elegido {
                Self::ElegidoAqui
            } else {
                Self::EsteMac
            };
        }
        if es_de_casa(host) {
            Self::Casa(host.to_owned())
        } else {
            Self::Internet(host.to_owned())
        }
    }

    /// No es este Mac: lo que le falte a él no le falta aquí.
    pub(crate) fn esta_fuera(&self) -> bool {
        matches!(self, Self::Casa(_) | Self::Internet(_))
    }

    /// Cómo se le nombra, para empezar una frase. Nada si es el de siempre.
    fn nombre(&self) -> Option<String> {
        match self {
            Self::EsteMac => None,
            Self::ElegidoAqui => Some(t!("El servidor que elegiste en este Mac").to_owned()),
            Self::Casa(donde) => Some(tf!("Tu servidor de casa ({donde})")),
            Self::Internet(donde) => Some(tf!("El servicio de Internet {donde}")),
        }
    }

    /// Qué ha pasado con esa respuesta y qué se puede hacer, sin números de error.
    #[must_use]
    pub fn frase(&self, status: u16) -> String {
        self.suya(status)
            .unwrap_or_else(|| de_siempre(status).to_owned())
    }

    /// Lo que solo le pasa a uno que ha elegido la persona.
    fn suya(&self, status: u16) -> Option<String> {
        let quien = self.nombre()?;
        Some(match status {
            401..=403 if matches!(self, Self::Internet(_)) => tf!(
                "{quien} no me deja usar ese modelo: pide una clave, o un plan que lo incluya, y desde Undaload no se le puede dar. Elige otro servidor o vuelve al motor de Undaload en Ajustes, Asistente."
            ),
            401..=403 => tf!(
                "{quien} no me deja usarlo: pide una clave, y desde Undaload no se le puede dar. Quítasela en ese servidor, o vuelve al motor de Undaload en Ajustes, Asistente."
            ),
            404 | 410 => tf!(
                "{quien} dice que no tiene ese modelo. Mira cómo se llama allí y escríbelo en Ajustes, Asistente."
            ),
            425 | 429 if matches!(self, Self::Internet(_)) => tf!(
                "{quien} no admite más preguntas por ahora: puede que hayas llegado al límite de tu plan. Vuelve a preguntármelo en un rato."
            ),
            425 | 429 => {
                tf!("{quien} está ocupado con otra cosa. Vuelve a preguntármelo en un momento.")
            }
            408 | 504 => {
                tf!("{quien} ha tardado demasiado en contestar. Vuelve a preguntármelo.")
            }
            500..=599 => tf!(
                "{quien} ha fallado y no me ha contestado. Vuelve a preguntármelo; si sigue igual, el fallo está allí: elige otro o vuelve al motor de Undaload en Ajustes, Asistente."
            ),
            _ => return None,
        })
    }
}

/// Lo que vale para cualquiera, y lo del motor de este Mac.
fn de_siempre(status: u16) -> &'static str {
    match status {
        400 | 422 => {
            "El modelo no ha entendido lo que le he mandado. Prueba a decírmelo de otra forma o empieza otra \
             conversación."
        }
        401 | 403 => {
            "El programa que tiene el modelo en este Mac no me deja usarlo. Puedes elegir calidad en Ajustes, \
             Asistente, y usaré el mío."
        }
        404 | 410 => {
            "Mi modelo ya no está donde estaba. Mira en Ajustes, Asistente, cuál quieres usar."
        }
        413 => "Esta conversación ya no me cabe. Empieza otra y seguimos.",
        408 | 504 => "El modelo ha tardado demasiado en contestar. Vuelve a preguntármelo.",
        425 | 429 => "El modelo está ocupado con otra cosa. Vuelve a preguntármelo en un momento.",
        503 => "El modelo no ha podido ponerse en marcha. Vuelve a preguntármelo en un momento.",
        500..=599 => {
            "El modelo se ha parado a mitad. Vuelve a preguntármelo; si sigue igual, cierra Undaload y ábrela."
        }
        _ => "El modelo no ha podido contestar. Vuelve a preguntármelo.",
    }
}

/// Una dirección de casa, o el nombre de un equipo de la red de aquí.
fn es_de_casa(host: &str) -> bool {
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => {
            let [a, b, ..] = ip.octets();
            // La última es la de las redes privadas entre los equipos de uno, como Tailscale.
            ip.is_private() || ip.is_link_local() || (a == 100 && (64..128).contains(&b))
        }
        Ok(IpAddr::V6(ip)) => ip.is_unique_local() || ip.is_unicast_link_local(),
        Err(_) => !host.contains('.') || host.ends_with(".local"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_sabe_de_quien_es_la_direccion() {
        let casa = |h: &str| Quien::Casa(h.to_owned());
        let fuera = |h: &str| Quien::Internet(h.to_owned());
        for (direccion, elegido, quien) in [
            ("http://127.0.0.1:8794/v1", false, Quien::EsteMac),
            ("http://127.0.0.1:18790/v1", true, Quien::ElegidoAqui),
            ("http://localhost:1234/v1", true, Quien::ElegidoAqui),
            ("http://192.168.1.8:1234/v1", true, casa("192.168.1.8")),
            ("https://studio.local/v1", true, casa("studio.local")),
            ("http://[fc00::8]:1234/v1", true, casa("fc00::8")),
            ("https://100.101.2.3/v1", true, casa("100.101.2.3")),
            ("https://modelos.example/v1", true, fuera("modelos.example")),
            ("https://203.0.113.8/v1", true, fuera("203.0.113.8")),
            (
                "https://127.0.0.1.example/v1",
                true,
                fuera("127.0.0.1.example"),
            ),
        ] {
            assert_eq!(Quien::de(direccion, elegido), quien, "{direccion}");
        }
    }

    /// Cada uno con su nombre, y con lo que se puede hacer con él. A quien no es no se le echa la culpa.
    #[test]
    fn el_que_dice_que_no_se_nombra_y_se_dice_que_hacer() {
        let casos = [
            (
                Quien::EsteMac,
                "El programa que tiene el modelo en este Mac",
                "elegir calidad",
            ),
            (
                Quien::ElegidoAqui,
                "El servidor que elegiste en este Mac",
                "ese servidor",
            ),
            (
                Quien::Casa("192.168.1.8".into()),
                "Tu servidor de casa (192.168.1.8)",
                "ese servidor",
            ),
            (
                Quien::Internet("modelos.example".into()),
                "El servicio de Internet modelos.example",
                "un plan",
            ),
        ];
        for status in [401, 403] {
            for (quien, nombre, sale) in &casos {
                let dicho = quien.frase(status);
                assert!(dicho.starts_with(nombre), "{quien:?}: {dicho}");
                assert!(
                    dicho.contains(sale) && dicho.contains("Ajustes"),
                    "{quien:?}: {dicho}"
                );
            }
        }
        for status in [401, 402, 403, 404, 408, 429, 500, 503, 504] {
            for (quien, nombre, _) in casos.iter().skip(1) {
                let dicho = quien.frase(status);
                assert!(dicho.starts_with(nombre), "{status} {quien:?}: {dicho}");
                assert!(!dicho.contains(&status.to_string()), "{status}: {dicho}");
                if quien.esta_fuera() {
                    let de_aqui = dicho.contains("este Mac") || dicho.contains("cierra Undaload");
                    assert!(!de_aqui, "{status} {quien:?}: {dicho}");
                }
            }
        }
    }
}
