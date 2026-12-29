//! Lo que la persona le encarga a Undine cada cierto tiempo: «cada viernes, ordena Descargas».
//!
//! A su hora, con la app abierta, se le pide con esas mismas palabras en una conversación nueva. Valen los permisos de siempre: lo que
//! pregunta, pregunta también aquí. Con el Mac apagado se hace una vez al abrir la app, aunque se hayan pasado varias.

use std::time::Duration;

use rune::Tx;
use serde::{Deserialize, Serialize};
use undaload_sistema::calendario;

use crate::avisos_del_mac::{AvisoDelMac, Destino};
use crate::reloj::Reloj;
use crate::runtime;
use crate::state::{Mensaje, Pantalla, Rol, State};

/// Las que caben: más sería otra cosa.
pub(crate) const CABEN: usize = 20;
/// La hora, si no la dice.
pub(crate) const A_LAS_DIEZ: u32 = 10 * 60;
const MINUTOS_DE_UN_DIA: u32 = 24 * 60;
/// Lo más que se tarda en volver a mirar el reloj: puede cambiar la hora del Mac.
const COMO_MUCHO: Duration = Duration::from_secs(3_600);
/// Y si toca pero no es buen momento.
const LUEGO: Duration = Duration::from_secs(60);

/// Cada cuánto.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cada {
    Dia,
    /// El lunes es 0.
    Semana(u32),
    /// El día del mes. En los meses más cortos, el último.
    Mes(u32),
}

/// Un encargo que se repite.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cita {
    pub id: u64,
    /// Lo que hay que hacer, con las palabras de la persona.
    pub que: String,
    pub cada: Cada,
    /// La hora, en minutos desde la medianoche.
    pub minuto: u32,
    /// La última vez que tocaba y ya está atendida: el día, contado desde 1970.
    pub hecha: i64,
    /// Lo que se había leído de otros en la conversación en que se encargó. Al hacerlo lo lleva puesto.
    #[serde(default)]
    pub leido: Vec<String>,
}

/// La que se está haciendo.
#[derive(Debug, Default)]
pub struct EnMarcha(Option<(u64, bool)>);

/// El día de hoy, contado desde 1970, y los minutos desde la medianoche, en la hora de este Mac.
fn ahora() -> (i64, u32) {
    let (dia, hora) = crate::formato::dia_de_aqui(crate::consultor::ahora());
    (dia, en_minutos(&hora).unwrap_or_default())
}

/// «9:30» en minutos.
pub(crate) fn en_minutos(hora: &str) -> Option<u32> {
    let (h, m) = hora.trim().split_once(':')?;
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

impl Cada {
    fn toca_el(self, dia: i64) -> bool {
        match self {
            Self::Dia => true,
            // El 1 de enero de 1970 fue jueves.
            Self::Semana(cual) => (dia + 3).rem_euclid(7) == i64::from(cual),
            Self::Mes(cual) => {
                let (_, mes, hoy) = calendario::fecha(dia);
                let es_el_ultimo = calendario::fecha(dia + 1).1 != mes;
                hoy == cual || es_el_ultimo && cual > hoy
            }
        }
    }
}

impl Cita {
    /// Una nueva. Empieza a contar desde ahora.
    pub(crate) fn nueva(s: &State, que: String, cada: Cada, minuto: u32) -> Self {
        let id = s.preferencias.citas.iter().map(|c| c.id).max();
        let mut suya = Self {
            id: id.unwrap_or_default() + 1,
            que,
            cada,
            minuto,
            hecha: 0,
            leido: crate::agente::suelta::lo_leido(s),
        };
        suya.hecha = suya.ultima(ahora());
        suya
    }

    /// La última vez que tocó.
    fn ultima(&self, (hoy, minuto): (i64, u32)) -> i64 {
        let desde = if minuto >= self.minuto { hoy } else { hoy - 1 };
        // En un mes sale seguro.
        (0..=31)
            .map(|n| desde - n)
            .find(|d| self.cada.toca_el(*d))
            .unwrap_or(desde)
    }

    fn toca(&self, ahora: (i64, u32)) -> bool {
        self.ultima(ahora) > self.hecha
    }

    /// Los minutos que faltan para la siguiente.
    fn falta(&self, (hoy, minuto): (i64, u32)) -> u32 {
        let desde = i64::from(minuto >= self.minuto);
        let dias = (desde..=desde + 31)
            .find(|n| self.cada.toca_el(hoy + n))
            .unwrap_or(desde);
        let dias = u32::try_from(dias).unwrap_or_default();
        dias * MINUTOS_DE_UN_DIA + self.minuto - minuto
    }

    /// «Cada viernes a las 10:00».
    pub(crate) fn cuando(&self) -> String {
        let hora = format!("{}:{:02}", self.minuto / 60, self.minuto % 60);
        match self.cada {
            Cada::Dia => tf!("Cada día a las {hora}"),
            Cada::Mes(dia) => tf!("El día {dia} de cada mes a las {hora}"),
            Cada::Semana(dia) => match dia {
                0 => tf!("Cada lunes a las {hora}"),
                1 => tf!("Cada martes a las {hora}"),
                2 => tf!("Cada miércoles a las {hora}"),
                3 => tf!("Cada jueves a las {hora}"),
                4 => tf!("Cada viernes a las {hora}"),
                5 => tf!("Cada sábado a las {hora}"),
                _ => tf!("Cada domingo a las {hora}"),
            },
        }
    }
}

/// La guarda.
pub(crate) fn poner(s: &mut State, cita: Cita) {
    runtime::preferir(s, |p| p.citas.push(cita));
}

/// La quita. Dice cuál era.
pub(crate) fn quitar(s: &mut State, id: u64) -> Option<Cita> {
    let n = s.preferencias.citas.iter().position(|c| c.id == id)?;
    let suya = s.preferencias.citas[n].clone();
    runtime::preferir(s, |p| {
        p.citas.remove(n);
    });
    Some(suya)
}

/// ¿Es buen momento? Nunca en privado, ni mientras ella escribe, contesta a algo o mira su conversación.
fn se_puede(s: &State) -> bool {
    let mirando = s.pantalla == Pantalla::Asistente && s.oceano.en_foco.get();
    s.va_directo
        && !s.preferencias.privada
        && !s.pensando
        && !(mirando && !s.mensajes.is_empty())
        && s.borrador.text.is_empty()
        && s.dialogo.is_none()
        && !crate::candado::tapado(s)
        && !crate::agente::espera_permiso(s)
}

/// Hace lo que toca, si es buen momento, y pide que se vuelva a mirar a la hora de la siguiente. Dice si ha cambiado algo.
pub(crate) fn latir(s: &mut State, tx: &mut Tx) -> bool {
    avisar_si_ha_acabado(s);
    if s.preferencias.citas.is_empty() {
        return false;
    }
    let hora = ahora();
    let Some(n) = s.preferencias.citas.iter().position(|c| c.toca(hora)) else {
        let falta = s.preferencias.citas.iter().map(|c| c.falta(hora)).min();
        let falta = Duration::from_secs(u64::from(falta.unwrap_or_default()) * 60);
        Reloj::Cita.en(tx, falta.clamp(Duration::from_secs(5), COMO_MUCHO));
        return false;
    };
    if !se_puede(s) {
        Reloj::Cita.en(tx, LUEGO);
        return false;
    }
    empezar(s, n, hora);
    true
}

fn empezar(s: &mut State, n: usize, hora: (i64, u32)) {
    let suya = s.preferencias.citas[n].clone();
    let hecha = suya.ultima(hora);
    // Se apunta antes de hacerla: si algo la corta, no se repite sola.
    runtime::preferir(s, |p| p.citas[n].hecha = hecha);
    if !s.mensajes.is_empty() {
        crate::conversaciones::empezar_otra(s);
    }
    let cuando = crate::formato::minuscula(&suya.cuando());
    s.mensajes.push(Mensaje {
        leido: suya.leido.clone(),
        ..Mensaje::nuevo(
            Rol::Asistente,
            tf!("Toca un encargo tuyo, {cuando}. Me pongo con ello."),
        )
    });
    let escribiendo = std::mem::replace(&mut s.borrador, rune::TextEdit::new(&suya.que));
    runtime::preguntar_otra_vez(s);
    s.borrador = escribiendo;
    s.cita = EnMarcha(Some((suya.id, false)));
}

/// Si no estaba mirando, se le dice que ha acabado, o que hace falta su sí.
fn avisar_si_ha_acabado(s: &mut State) {
    let Some((id, pedido)) = s.cita.0 else { return };
    let espera = crate::agente::espera_permiso(s);
    if espera == pedido && (espera || s.pensando) {
        return;
    }
    if !espera && s.pensando {
        s.cita.0 = Some((id, false));
        return;
    }
    s.cita.0 = espera.then_some((id, true));
    let mirando = s.pantalla == Pantalla::Asistente && s.oceano.en_foco.get();
    let suya = s.preferencias.citas.iter().find(|c| c.id == id);
    if let Some(suya) = suya.filter(|_| !mirando) {
        avisar(s, suya, espera);
    }
}

/// El aviso de que ha acabado o de que espera un sí. Lleva a la conversación.
pub(crate) fn avisar(s: &State, suya: &Cita, espera: bool) {
    let (titulo, dice) = if espera {
        (t!("Undine necesita que le digas que sí"), &suya.que)
    } else {
        (t!("Undine ha acabado lo que le encargaste"), &suya.que)
    };
    let aviso = AvisoDelMac::nuevo("cita", titulo, dice, Destino::Asistente);
    crate::sistema::avisar(s.permiso_avisos, &aviso);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cita(cada: Cada) -> Cita {
        Cita {
            id: 1,
            que: "ordena Descargas".to_owned(),
            cada,
            minuto: A_LAS_DIEZ,
            hecha: 0,
            leido: Vec::new(),
        }
    }

    fn el(ano: i64, mes: i64, dia: i64) -> i64 {
        crate::formato::dias_hasta(ano, mes, dia)
    }

    #[test]
    fn cada_viernes_toca_el_viernes_y_una_sola_vez() {
        let viernes = el(2027, 1, 1);
        let mut suya = cita(Cada::Semana(4));
        // Puesta el miércoles: el viernes pasado no cuenta.
        suya.hecha = suya.ultima((viernes - 2, 600));
        assert_eq!(suya.hecha, viernes - 7);
        assert!(!suya.toca((viernes, 599)));
        assert!(suya.toca((viernes, 600)));
        assert_eq!(suya.falta((viernes - 1, 600)), 24 * 60);
        // Con el Mac apagado dos semanas, una vez.
        assert_eq!(suya.ultima((viernes + 16, 0)), viernes + 14);
        suya.hecha = viernes;
        assert!(!suya.toca((viernes, 601)));
        assert_eq!(suya.falta((viernes, 600)), 7 * 24 * 60);
    }

    #[test]
    fn el_31_en_un_mes_corto_es_el_ultimo_dia() {
        let suya = cita(Cada::Mes(31));
        assert_eq!(suya.ultima((el(2027, 3, 5), 0)), el(2027, 2, 28));
        assert_eq!(suya.ultima((el(2027, 4, 1), 0)), el(2027, 3, 31));
        assert!(!cita(Cada::Mes(15)).cada.toca_el(el(2027, 2, 28)));
    }

    #[test]
    fn a_su_hora_se_pide_con_sus_palabras_y_en_otra_conversacion() {
        let mut s = State {
            va_directo: true,
            ..State::default()
        };
        s.mensajes.push(Mensaje::nuevo(Rol::Usuario, "lo de antes"));
        let hora = ahora();
        let mut suya = cita(Cada::Dia);
        suya.minuto = 0;
        suya.hecha = hora.0 - 1;
        s.preferencias.citas = vec![suya];
        assert!(s.preferencias.citas[0].toca(hora));
        empezar(&mut s, 0, hora);
        assert!(!s.preferencias.citas[0].toca(hora), "una sola vez");
        assert!(s.mensajes.iter().all(|m| m.texto != "lo de antes"));
        let pide = s.mensajes.iter().find(|m| m.rol == Rol::Usuario);
        assert_eq!(pide.expect("se le pide").texto, "ordena Descargas");
        // En privado no se hace nada solo.
        s.preferencias.privada = true;
        assert!(!se_puede(&s));
    }

    #[test]
    fn la_hora_que_no_existe_no_vale() {
        assert_eq!(en_minutos("9:30"), Some(570));
        for mal in ["24:00", "9", "9:75", "por la mañana"] {
            assert_eq!(en_minutos(mal), None, "{mal}");
        }
    }
}
