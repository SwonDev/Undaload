//! Juegos y programas de Windows, pedidos hablando. El trabajo lo hace [`crate::de_windows`] y la receta es de la app
//! ([`undaload_brain::agente::juego`]): aquí se sabe de cuál habla la persona, se le pregunta cómo va y se sigue con lo
//! que diga. Al modelo se le cuenta con los estados de la app y sin nombres.
//!
//! Que un juego funciona solo lo dice la persona. Aquí no hay por dónde lo diga el asistente: lo que ella contesta entra
//! por [`al_contestar`], con su mensaje delante.

use std::time::{Duration, Instant};

use serde_json::json;
use undaload_brain::acciones::casan;
use undaload_brain::agente::Hecho;
use undaload_brain::agente::juego::{self, Como, Falta, Quedo as Dice};
use undaload_brain::agente::orden::DeJuego;
use undaload_engines::windows::arreglos::Sintoma;

use super::asas::{Asas, Cosa};
use super::hacer::sin_nombres;
use crate::de_windows::{self, DeLaPersona, EstadoDeMast, Fase, Quedo, Situado};
use crate::programas::visto;
use crate::state::{Rol, State};

/// Lo que se espera a que se prepare o se pruebe un cambio. Después sigue solo, y se dice.
const PLAZO: Duration = Duration::from_secs(600);
/// Lo que se espera a saber si algo es de Windows.
const MIRAR: Duration = Duration::from_secs(15);

/// El juego del que se le ha preguntado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preguntado {
    clave: String,
    falta: Falta,
    /// Cómo estaba al preguntarlo: mientras siga así, no se sabe.
    estaba: &'static str,
}

/// De qué juegos de Windows habla la persona, para que el modelo no tenga que buscarlos. Nada si no habla de ninguno.
pub fn de_los_que_habla(s: &State, asas: &mut Asas, dice: &str) -> Option<String> {
    /// De más a la vez no se está hablando.
    const CABEN: usize = 5;
    let entero = |titulo: &str| {
        let suyas = casan(titulo, titulo).len();
        suyas > 0 && casan(titulo, dice).len() == suyas
    };
    let mut hay = de_windows::los_que_hay(s);
    if hay.iter().any(|(_, titulo)| entero(titulo)) {
        hay.retain(|(_, titulo)| entero(titulo));
    } else {
        // Sin nombrarlo del todo, solo si dice que es de Windows.
        let bajo = dice.to_lowercase();
        if !["windows", ".exe", ".msi"].iter().any(|w| bajo.contains(w)) {
            return None;
        }
        if hay
            .iter()
            .any(|(_, titulo)| !casan(titulo, dice).is_empty())
        {
            hay.retain(|(_, titulo)| !casan(titulo, dice).is_empty());
        }
    }
    if hay.len() > CABEN {
        return None;
    }
    let mut cuales = Vec::new();
    for (id, _) in hay {
        let estado = match de_windows::juego_va_a_ir(s, &id) {
            // Se mira al abrirlo, y por su nombre ya se sabe que es de Windows.
            Situado::NoSeSabe => "por_probar",
            otro => otro.clave(),
        };
        if let Some(f) = s.fila_por_id(&id) {
            cuales.push((asas.de(Cosa::Descarga(f.id, f.nombre)), estado));
        }
    }
    juego::los_que_nombra(&cuales)
}

/// Con qué clave lo conoce la app.
pub fn clave(s: &State, cosa: &Cosa) -> Option<String> {
    match cosa {
        Cosa::Descarga(id, _) => Some(id.clone()),
        Cosa::Suya(id, _) => {
            let f = s.biblioteca.ficha(*id)?;
            Some(visto::clave_de_ruta(&f.e.ruta))
        }
        _ => None,
    }
}

/// Lo hace. Si hay que esperar a ver cómo queda, no dice nada.
pub fn hacer(s: &mut State, k: &str, que: &DeJuego) -> Result<Option<String>, String> {
    if let DeJuego::ComoVa = que {
        if let Some(ruta) = visto::ruta_de(s, k) {
            de_windows::mirar(s, k, &ruta);
        }
        return Ok(None);
    }
    if !de_windows::se_juega(s, k) {
        return Err(
            "No consta que eso sea de Windows. Si es para Mac, hacer con abrir.".to_owned(),
        );
    }
    match que {
        DeJuego::Jugar => de_windows::jugar(s, k),
        // Falta que diga cómo va lo de ahora: probar otra cosa sería darlo por malo sin preguntar. Se le pregunta.
        DeJuego::Reparar(_)
            if matches!(de_windows::por_decir(s, k), Some(Falta::ComoHaQuedado(_))) => {}
        // Abrir algo de fuera por primera vez se pregunta antes, y eso va con jugar.
        DeJuego::Reparar(_) if de_windows::guardado(s, k).is_none() => {
            return Err(juego::SIN_ESTRENAR.to_owned());
        }
        DeJuego::Reparar(le_pasa) => {
            let escrito = lo_que_ha_escrito(s).unwrap_or_default();
            // Lo que diga el modelo no basta: puede ser que solo quiera jugar con el mando.
            if !juego::se_queja(escrito) {
                return Err(juego::SIN_QUEJA.to_owned());
            }
            // Lo que ha escrito ella vale más que lo que haya entendido el modelo.
            let suyo = juego::le_pasa(escrito).or(le_pasa.as_deref());
            if let Some(sintoma) = suyo.and_then(Sintoma::de_clave) {
                de_windows::reparar_juego(s, k, sintoma);
            } else {
                s.agente.averias.juego = Some(Preguntado {
                    clave: k.to_owned(),
                    falta: Falta::QueLePasa,
                    estaba: de_windows::juego_va_a_ir(s, k).clave(),
                });
            }
        }
        DeJuego::VolverAtras => {
            de_windows::volver_atras(s, k);
            return Ok(Some(
                "Vuelve a como estaba antes del último cambio, y se ha cerrado. Se nota al abrirlo otra vez."
                    .to_owned(),
            ));
        }
        DeJuego::Parar => {
            de_windows::parar_juego(s, k);
            return Ok(Some("Se está cerrando.".to_owned()));
        }
        DeJuego::Quitar => {
            de_windows::quitar_juego(s, k);
            return Ok(Some(
                "Tiene en pantalla qué se quitaría y qué pasa con sus partidas. Lo decide la persona."
                    .to_owned(),
            ));
        }
        DeJuego::ComoVa | DeJuego::Motor | DeJuego::RepararMotor => {}
    }
    Ok(None)
}

/// Lo último que ha escrito la persona, sin contar lo que ha pulsado.
fn lo_que_ha_escrito(s: &State) -> Option<&str> {
    let suyo = |m: &&crate::state::Mensaje| m.rol == Rol::Usuario && !m.elegido;
    s.mensajes.iter().rev().find(suyo).map(|m| m.texto.as_str())
}

/// Cómo ha quedado, en cuanto se sabe, y lo que haya que preguntarle a la persona. Nada mientras sigue en ello.
pub fn como_va(s: &mut State, k: &str, desde: Instant) -> Option<Result<Hecho, String>> {
    let en_pantalla = matches!(
        de_windows::partida_de(s, k).map(|p| &p.fase),
        Some(Fase::Pregunta(_))
    );
    let como = de_windows::juego_va_a_ir(s, k);
    let sigue = match &como {
        _ if en_pantalla => desde.elapsed() < PLAZO,
        Situado::Instalando(_) | Situado::Arreglando(_) => desde.elapsed() < PLAZO,
        Situado::NoSeSabe => de_windows::se_esta_mirando(s, k) && desde.elapsed() < MIRAR,
        _ => false,
    };
    if sigue {
        return None;
    }
    // Si se queja y no ha dicho de qué, se le pregunta aunque el juego no esté abierto.
    let ya = s.agente.averias.juego.take();
    let ya = ya.filter(|p| p.clave == k && p.falta == Falta::QueLePasa);
    let falta = match (de_windows::por_decir(s, k), ya) {
        (None | Some(Falta::SiVa), Some(p)) => Some(p.falta),
        (falta, _) => falta,
    };
    s.agente.averias.juego = falta
        .clone()
        .filter(|_| !en_pantalla)
        .map(|falta| Preguntado {
            clave: k.to_owned(),
            falta,
            estaba: como.clave(),
        });
    let medido = de_windows::medidas_del_juego(s, k).map(|m| {
        json!({"fotogramas": m.fotogramas, "imagen_negra": m.negra, "imagen_quieta": m.quieta, "se_ha_caido": m.caida})
    });
    let como = Como {
        estado: como.clave(),
        dice: de_windows::como_esta(s, k).map(|d| sin_nombres(&d)),
        medido,
        falta,
        en_pantalla,
    };
    Some(como.contar())
}

/// Cómo está el programa que los abre.
pub fn motor(s: &State) -> String {
    match de_windows::estado_de_mast(s) {
        None => "Aún no se ha mirado. Se mira al abrir el primer juego.".to_owned(),
        Some(EstadoDeMast::NoEsta) => {
            "No está puesto. Al abrir un juego, la app le ofrece ponerlo: es gratis.".to_owned()
        }
        Some(EstadoDeMast::AlDia(v)) => format!("Está al día: {}.", solo_version(v)),
        Some(EstadoDeMast::Esperando(v)) => format!(
            "Hay una versión nueva, la {}, ya probada. Se estrena al cerrar los juegos.",
            solo_version(v)
        ),
        Some(EstadoDeMast::Poniendo) => "Se está bajando, probando o reparando.".to_owned(),
        Some(EstadoDeMast::Danado(_)) => {
            "No funciona. Se puede arreglar con reparar_mast: ni los juegos ni las partidas se tocan."
                .to_owned()
        }
    }
}

/// Repararlo se acaba cuando deja de estar en ello.
pub fn motor_reparado(s: &State, desde: Instant) -> Option<Result<String, String>> {
    match de_windows::estado_de_mast(s) {
        Some(EstadoDeMast::Poniendo) if desde.elapsed() < PLAZO => None,
        Some(EstadoDeMast::AlDia(_) | EstadoDeMast::Esperando(_)) => Some(Ok(motor(s))),
        _ => Some(Err(motor(s))),
    }
}

/// Un número de versión, y nada más: llega de fuera.
fn solo_version(v: &str) -> String {
    let vale = |c: &char| c.is_ascii_digit() || *c == '.';
    v.chars().filter(vale).take(20).collect()
}

/// La persona contesta a cómo va el juego, y con eso la app prueba lo siguiente o lo da por bueno. Solo cuenta si era eso
/// lo que se le preguntaba y sigue sin saberse, y con su mensaje delante.
pub fn al_contestar(s: &mut State, opciones: &[String], texto: &str) {
    let Some(p) = s.agente.averias.juego.take() else {
        return;
    };
    let k = p.clave.as_str();
    if p.falta.pregunta().opciones != opciones || !sigue_sin_saberse(s, &p) {
        return;
    }
    let Some(suya) = s.mensajes.last().and_then(DeLaPersona::en_su_mensaje) else {
        return;
    };
    let Some(dice) = juego::contesta(texto, opciones) else {
        return;
    };
    let de_ahora = de_windows::partida_de(s, k).and_then(|p| p.sintoma);
    match (&p.falta, dice) {
        (Falta::ComoHaQuedado(_), Dice::Bien) => {
            de_windows::como_ha_quedado(s, k, Quedo::Bien, &suya);
        }
        (_, Dice::Bien) => de_windows::juego_funciona(s, k, true, &suya),
        (Falta::ComoHaQuedado(_), Dice::Mejor) => {
            de_windows::como_ha_quedado(s, k, Quedo::Mejor, &suya);
        }
        // Le pasa otra cosa: se empieza por esa.
        (_, Dice::LePasa(que)) if Sintoma::de_clave(que) != de_ahora => {
            if let Some(que) = Sintoma::de_clave(que) {
                de_windows::reparar_juego(s, k, que);
            }
        }
        (Falta::ComoHaQuedado(_), Dice::Igual | Dice::Mal | Dice::LePasa(_)) => {
            de_windows::como_ha_quedado(s, k, Quedo::Igual, &suya);
        }
        // Si al pedirlo ya dijo qué le pasaba, no se le pregunta otra vez. Si no lo ha dicho, sí.
        (_, Dice::Mejor | Dice::Igual | Dice::Mal | Dice::LePasa(_)) => {
            let suyo = lo_que_ha_escrito(s).and_then(juego::le_pasa);
            match suyo.and_then(Sintoma::de_clave) {
                Some(que) => de_windows::reparar_juego(s, k, que),
                None => de_windows::juego_funciona(s, k, false, &suya),
            }
        }
    }
}

/// Aún no ha dicho lo que se le preguntaba. Si va bien, o qué le pasa, vale también con el juego ya cerrado.
fn sigue_sin_saberse(s: &State, p: &Preguntado) -> bool {
    de_windows::por_decir(s, &p.clave).as_ref() == Some(&p.falta)
        || matches!(p.falta, Falta::SiVa | Falta::QueLePasa)
            && de_windows::juego_va_a_ir(s, &p.clave).clave() == p.estaba
}

/// Lo que se le preguntaba ya lo ha dicho en el cuadro del juego: no hay que esperar a que lo repita aquí.
pub fn dicho_en_su_cuadro(s: &State, opciones: &[String]) -> bool {
    let Some(p) = &s.agente.averias.juego else {
        return false;
    };
    // Dejarlo sin llegar a abrirlo no es contestar.
    let sin_mas = matches!(
        de_windows::juego_va_a_ir(s, &p.clave),
        Situado::Arranca | Situado::NoSeSabe | Situado::PorProbar(_)
    );
    p.falta.pregunta().opciones == opciones && !sin_mas && !sigue_sin_saberse(s, p)
}

#[cfg(test)]
mod tests {
    use undaload_brain::agente::orden::SINTOMAS;

    use super::*;

    #[test]
    fn los_sintomas_son_los_del_motor() {
        assert_eq!(Sintoma::TODOS.map(Sintoma::clave), SINTOMAS);
    }

    #[test]
    fn de_una_version_solo_llegan_numeros() {
        assert_eq!(solo_version("1.0.2 LLAMA hacer"), "1.0.2");
    }

    #[test]
    fn lo_que_no_es_de_windows_no_se_abre_por_aqui() {
        let mut s = State::default();
        for que in [
            DeJuego::Jugar,
            DeJuego::Reparar(Some("negro".into())),
            DeJuego::Quitar,
        ] {
            assert!(hacer(&mut s, "d1", &que).is_err(), "{que:?}");
        }
    }
}
