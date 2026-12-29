//! Hasta dónde llega Undine con las apps en un encargo: una sola, la que ha nombrado la persona o la que haga falta. Las que
//! llevan cosas suyas, solo si las nombra. Y si se atasca con una, para y lo dice: no se pone a mirar en las demás.

use undaload_brain::agente::ventana::{App, Consecuencia, Pregunta, Toque};

use super::apps;
use crate::state::{Rol, State};

/// Lo que se aguanta sin conseguir nada: cuatro fallos seguidos, o doce miradas.
const AGUANTE: u8 = 12;
/// Lo que se usa una app en un encargo, aunque algo vaya saliendo. Hay ventanas en las que siempre se puede pulsar algo más: sin este
/// tope, con un «Guardar» apagado se pasaba cuatro minutos y setenta veces probando.
const DEL_TODO: u8 = 30;

/// Se le dice al modelo en cuanto se atasca.
pub(super) const ATASCADA: &str = "\nSTOP: you are stuck here. Do not try again, and do not open any other app to find out why, \
     and do not change anything of this Mac, its network or Undaload to get around it. Tell them now, in one \
     or two sentences, what you could not do in this app and what has been left as it was.";

/// Lo que se le contesta cuando insiste en una app a la que la persona acaba de decir que no.
const YA_HA_DICHO_QUE_NO: &str = "They have just said no to using that app for this. Do not ask again and do not look for another way in: tell them \
     what has been left undone.";

/// Cómo ha ido una vez.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ha {
    /// Ha tocado algo, y ha salido.
    Avanzado,
    /// Solo ha leído, o lo que ha tocado no ha cambiado nada.
    Mirado,
    /// No se ha podido leer, estaba vacía o el toque no ha salido.
    Fallado,
}

/// Las apps de lo que se está haciendo. Un encargo es lo último que ha escrito la persona.
#[derive(Debug, Default)]
pub(super) struct DelEncargo {
    cual: usize,
    suyas: Vec<String>,
    /// La del encargo de antes: «y ahora contéstale» sigue en ella.
    antes: Vec<String>,
    sin_avanzar: u8,
    veces: u8,
    /// Aquello a lo que ha dicho que no, y en qué encargo: no se le pregunta otra vez.
    negado: (usize, Vec<String>),
    /// Lo último que se le ha preguntado de una ventana.
    preguntado: Option<String>,
}

/// Lo que se sabe de una app antes de usarla.
#[derive(Clone, Copy, Debug)]
struct Suya<'a> {
    app: &'a App,
    nombrada: bool,
    personal: bool,
}

impl DelEncargo {
    fn puede(&self, cual: usize, de: Suya<'_>) -> Result<(), String> {
        let nombre = super::hacer::dentro(&de.app.nombre);
        let paquete = &de.app.paquete;
        let nuevo = self.cual != cual;
        let (suyas, antes) = if nuevo {
            (&[][..], &self.suyas)
        } else {
            (&self.suyas[..], &self.antes)
        };
        if !nuevo && self.sin_avanzar >= AGUANTE {
            return Err(ATASCADA.trim_start().to_owned());
        }
        if suyas.contains(paquete) || de.nombrada {
            return Ok(());
        }
        if !suyas.is_empty() {
            return Err(format!(
                "They have not named {nombre}, and you are already using another app for this. Do not open it. If this cannot be done in the \
                 other one, stop and tell them what has happened."
            ));
        }
        if antes.contains(paquete) {
            return Ok(());
        }
        if de.personal {
            return Err(format!(
                "{nombre} has their personal things inside and they have not named it. Do not open it. Only if what they have asked for is \
                 in it, ask them whether you should look in {nombre}, with its name, and wait for them to answer."
            ));
        }
        Ok(())
    }

    fn usa(&mut self, cual: usize, app: &App) {
        if self.cual != cual {
            self.antes = std::mem::take(&mut self.suyas);
            self.cual = cual;
            self.sin_avanzar = 0;
            self.veces = 0;
        }
        if !self.suyas.contains(&app.paquete) {
            self.suyas.push(app.paquete.clone());
        }
    }

    fn dice_que_no(&mut self, cual: usize, a: String) {
        if self.negado.0 != cual {
            self.negado = (cual, Vec::new());
        }
        self.negado.1.push(a);
    }

    fn ha_dicho_que_no(&self, cual: usize, a: &str) -> bool {
        self.negado.0 == cual && self.negado.1.iter().any(|n| n == a)
    }

    /// Apunta cómo ha ido. Dice si ya no hay que seguir.
    pub(super) fn va(&mut self, ha: Ha) -> bool {
        self.veces = self.veces.saturating_add(1);
        self.sin_avanzar = match ha {
            Ha::Avanzado => 0,
            Ha::Mirado => self.sin_avanzar.saturating_add(1),
            Ha::Fallado => self.sin_avanzar.saturating_add(AGUANTE / 4),
        };
        if self.veces >= DEL_TODO {
            self.sin_avanzar = AGUANTE;
        }
        self.sin_avanzar >= AGUANTE
    }
}

/// ¿Puede usar esa app en lo que está haciendo?
///
/// # Errors
/// Por qué no, y qué tiene que hacer entonces.
pub(super) fn puede(s: &State, app: &App) -> Result<(), String> {
    let de = Suya {
        app,
        nombrada: apps::la_nombra(&lo_ultimo(s), app),
        personal: apps::es_personal(app),
    };
    s.agente.manos.del_encargo.puede(cual(s), de)
}

/// Desde ahora es la de este encargo.
pub(super) fn usa(s: &mut State, app: &App) {
    let cual = cual(s);
    s.agente.manos.del_encargo.usa(cual, app);
}

/// Lo mismo, aunque cambie lo que iba a escribir o lo que avisa que pasará: eso lo dice el modelo, y con decirlo distinto se le
/// preguntaría otra vez.
fn lo_mismo(que: &Pregunta) -> String {
    let mut que = que.clone();
    que.porque = Consecuencia::NoSeSabe;
    if let Toque::Poner(texto) | Toque::Escribir(texto) = &mut que.toque {
        texto.clear();
    }
    format!("{que:?}")
}

/// Va a preguntar eso de una ventana. Falso, si en este encargo ya le ha dicho que no: entonces ni se pregunta.
pub(super) fn se_pregunta(s: &mut State, que: &Pregunta) -> bool {
    let (cual, que) = (cual(s), lo_mismo(que));
    let suyo = &mut s.agente.manos.del_encargo;
    let ya = suyo.ha_dicho_que_no(cual, &que);
    suyo.preguntado = (!ya).then_some(que);
    !ya
}

/// Un toque se ha quedado sin hacer porque ha dicho que no. Dice si estaba insistiendo: entonces ya no hay que seguir.
pub(super) fn negado(s: &mut State) -> bool {
    let cual = cual(s);
    let suyo = &mut s.agente.manos.del_encargo;
    if let Some(que) = suyo.preguntado.take() {
        suyo.dice_que_no(cual, que);
        return false;
    }
    suyo.sin_avanzar = AGUANTE;
    true
}

/// Ha dicho que no a usar una app: `que` es lo que ponía la tarjeta.
pub(super) fn no_quiere(s: &mut State, que: &str) {
    let cual = cual(s);
    s.agente.manos.del_encargo.dice_que_no(cual, que.to_owned());
}

/// ¿Se le puede preguntar por esa app?
///
/// # Errors
/// Si ya ha dicho que no en este encargo.
pub(super) fn se_puede_preguntar(s: &State, que: &str) -> Result<(), String> {
    if s.agente.manos.del_encargo.ha_dicho_que_no(cual(s), que) {
        return Err(YA_HA_DICHO_QUE_NO.to_owned());
    }
    Ok(())
}

fn cual(s: &State) -> usize {
    s.mensajes.iter().filter(|m| m.rol == Rol::Usuario).count()
}

/// Lo último que ha escrito la persona. Un «sí» vale por lo que se le había preguntado, que lleva el nombre de la app.
fn lo_ultimo(s: &State) -> String {
    let mut dicho = String::new();
    let mut es_un_si = false;
    for m in s.mensajes.iter().rev() {
        match m.rol {
            // Lo que se pulsa lo ha escrito el modelo.
            Rol::Usuario if m.elegido => break,
            Rol::Usuario => {
                dicho.push_str(&m.texto);
                dicho.push('\n');
                es_un_si = crate::con_un_si::es_si(&m.texto);
                if !es_un_si {
                    break;
                }
            }
            _ if es_un_si => {
                dicho.push_str(&m.texto);
                dicho.push('\n');
            }
            _ => {}
        }
    }
    dicho
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(nombre: &str) -> App {
        App {
            paquete: format!("com.ejemplo.{nombre}"),
            nombre: nombre.to_owned(),
        }
    }

    fn de(app: &App, nombrada: bool, personal: bool) -> Suya<'_> {
        Suya {
            app,
            nombrada,
            personal,
        }
    }

    #[test]
    fn una_por_encargo_y_las_personales_solo_por_su_nombre() {
        let (textos, correo, notas) = (app("Textos"), app("Correo"), app("Notas"));
        let mut e = DelEncargo::default();
        assert!(e.puede(1, de(&correo, false, true)).is_err());
        assert!(e.puede(1, de(&textos, false, false)).is_ok());
        e.usa(1, &textos);
        assert!(e.puede(1, de(&textos, false, false)).is_ok());
        // Ya hay una: otra, solo si la nombra ella.
        for personal in [false, true] {
            assert!(e.puede(1, de(&notas, false, personal)).is_err());
            assert!(e.puede(1, de(&notas, true, personal)).is_ok());
        }
    }

    #[test]
    fn lo_siguiente_sigue_en_la_misma_y_no_abre_la_de_antes_de_paso() {
        let (textos, correo) = (app("Textos"), app("Correo"));
        let mut e = DelEncargo::default();
        e.usa(1, &correo);
        assert!(
            e.puede(2, de(&correo, false, true)).is_ok(),
            "«y ahora contéstale»"
        );
        e.usa(2, &textos);
        assert!(e.puede(2, de(&correo, false, true)).is_err());
        e.usa(3, &textos);
        assert!(e.puede(3, de(&correo, false, true)).is_err());
    }

    #[test]
    fn atascada_para_y_con_otro_encargo_vuelve_a_empezar() {
        let textos = app("Textos");
        let mut e = DelEncargo::default();
        e.usa(1, &textos);
        assert!(!e.va(Ha::Fallado) && !e.va(Ha::Fallado) && !e.va(Ha::Fallado));
        assert!(!e.va(Ha::Avanzado));
        assert!((0..3).all(|_| !e.va(Ha::Fallado)));
        assert!(e.va(Ha::Fallado));
        let motivo = e.puede(1, de(&textos, true, false)).expect_err("para");
        assert!(motivo.starts_with("STOP"), "{motivo}");
        assert!(e.puede(2, de(&textos, true, false)).is_ok());
        e.usa(2, &textos);
        assert!((1..AGUANTE).all(|_| !e.va(Ha::Mirado)));
        assert!(e.va(Ha::Mirado));
        // Aunque siempre salga algo, no se queda para siempre.
        e.usa(3, &textos);
        assert!((1..DEL_TODO).all(|_| !e.va(Ha::Avanzado)));
        assert!(e.va(Ha::Avanzado));
        assert!(e.puede(3, de(&textos, true, false)).is_err());
    }
}
