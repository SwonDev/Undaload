//! Lo que nota mientras se le escribe. Solo pone cara: quien escribe no quiere que le hablen. Espera a que se pare un
//! momento, y entre una cara y la siguiente deja un respiro.

use undaload_sources::veto::{self, Donde};

use super::emocion::Emocion;
use super::siente;

/// Lo que hay que dejar de escribir para que lea lo que hay.
const PARA: f32 = 0.45;
/// Lo que dura una cara como poco antes de cambiar a otra.
const RESPIRO: f32 = 2.4;
/// Una pregunta sin mandar, al cabo de este rato, está a medias.
const A_MEDIAS: f32 = 14.0;
/// Letras a partir de las que ya había algo que borrar, y de las que es un texto larguísimo.
const HABIA: usize = 12;
const LARGO: usize = 320;
/// Menos letras en mayúsculas son unas siglas.
const GRITO: usize = 9;

/// Lo que lleva leído de lo que se está escribiendo.
#[derive(Debug, Default)]
pub struct Lectura {
    texto: String,
    /// Cuál es la conversación y lo último que se mandó: si cambia, el campo no lo ha vaciado la persona.
    en: (u64, Option<usize>),
    parado: f32,
    leido: bool,
    a_medias: bool,
    cara: Option<Emocion>,
    respiro: f32,
}

impl Lectura {
    /// Pasan `dt` segundos con ese borrador delante. Da la cara que toca, si cambia.
    pub fn mirar(&mut self, texto: &str, en: (u64, Option<usize>), dt: f32) -> Option<Emocion> {
        self.respiro = (self.respiro - dt).max(0.0);
        let otra = self.en != en;
        self.en = en;
        if self.texto != texto {
            let habia = self.texto.chars().count();
            texto.clone_into(&mut self.texto);
            (self.parado, self.leido, self.a_medias) = (0.0, false, false);
            if texto.is_empty() {
                self.leido = true;
                self.cara = None;
                // Mandarlo o abrir otra conversación también lo vacía.
                return (habia >= HABIA && !otra && self.respiro <= 0.0)
                    .then(|| self.poner(Emocion::Sorpresa));
            }
            return None;
        }
        self.parado += dt;
        if !self.leido && self.parado >= PARA && self.respiro <= 0.0 {
            self.leido = true;
            let nueva = cara_de(texto);
            if nueva == self.cara {
                return None;
            }
            self.cara = nueva;
            return nueva.map(|e| self.poner(e));
        }
        if self.leido && !self.a_medias && self.parado >= A_MEDIAS && pregunta(texto) {
            self.a_medias = true;
            return se_mira(texto).then(|| self.poner(Emocion::Espera));
        }
        None
    }

    fn poner(&mut self, e: Emocion) -> Emocion {
        self.respiro = RESPIRO;
        e
    }
}

/// De lo que no se enseña y de lo de adultos no se le nota nada, ni siquiera que lo ha leído.
fn se_mira(texto: &str) -> bool {
    !veto::vetado(texto, Donde::Corriente) && !crate::avisos_del_mac::es_de_adultos(texto)
}

/// La cara que se le pone. Primero de qué va; después, cómo está escrito.
fn cara_de(texto: &str) -> Option<Emocion> {
    if !se_mira(texto) {
        return None;
    }
    let texto = texto.trim();
    if es_enlace(texto) {
        return Some(Emocion::Misterio);
    }
    let letras = texto.chars().count();
    if letras >= LARGO {
        return Some(Emocion::Pergamino);
    }
    de_emoji(texto)
        .or_else(|| siente::de_texto(texto))
        .or_else(|| grita(texto).then_some(Emocion::Oidos))
        .or_else(|| pregunta(texto).then_some(Emocion::Curiosa))
}

fn es_enlace(texto: &str) -> bool {
    const EMPIEZA: [&str; 5] = ["http://", "https://", "magnet:?", "ed2k://", "www."];
    texto.split_whitespace().any(|p| {
        EMPIEZA.iter().any(|e| {
            p.get(..e.len())
                .is_some_and(|suyo| suyo.eq_ignore_ascii_case(e))
        })
    })
}

/// Todo en mayúsculas, y no son solo unas siglas.
fn grita(texto: &str) -> bool {
    let con_caja = |c: &char| c.is_uppercase() || c.is_lowercase();
    texto.chars().filter(con_caja).count() >= GRITO && !texto.chars().any(char::is_lowercase)
}

fn pregunta(texto: &str) -> bool {
    let texto = texto.trim();
    texto.starts_with('¿') || texto.ends_with(['?', '？'])
}

/// Lo que dice un dibujo. El último manda: es el que se acaba de poner.
fn de_emoji(texto: &str) -> Option<Emocion> {
    texto.chars().rev().find_map(|c| {
        Some(match c {
            '😂' | '🤣' | '😆' | '😹' | '😜' | '🤪' => Emocion::Risa,
            '❤' | '😍' | '🥰' | '😘' | '💕' | '💖' | '💙' | '💜' | '💘' => {
                Emocion::Amor
            }
            '😱' | '👻' | '💀' | '😨' | '🧟' | '🧛' => Emocion::Miedo,
            '😢' | '😭' | '💔' | '🥺' | '😞' => Emocion::Drama,
            '😡' | '🤬' | '😠' => Emocion::Enfado,
            '🎉' | '🥳' | '🎊' | '🍾' => Emocion::Fiesta,
            '🎂' => Emocion::Tarta,
            '🎄' | '🎅' | '🎁' => Emocion::Navidad,
            '🎵' | '🎶' | '🎧' => Emocion::Musica,
            '🎸' | '🤘' => Emocion::Rock,
            '🎤' => Emocion::Canto,
            '💃' | '🕺' => Emocion::Baile,
            '🎮' | '🕹' | '👾' => Emocion::Juego,
            '🎬' | '🍿' | '🎥' => Emocion::Cine,
            '📚' | '📖' => Emocion::Lectura,
            '🚀' | '🌌' | '🛸' | '🌙' | '⭐' => Emocion::Espacio,
            '🐉' | '🐲' => Emocion::Dragones,
            '🦖' | '🦕' => Emocion::Dinosaurio,
            '🐱' | '🐶' | '🐈' | '🐕' | '🐼' | '🦁' => Emocion::Animales,
            '🌊' | '🐟' | '🐬' | '🐳' | '🐙' => Emocion::Mar,
            '🏖' | '🌴' => Emocion::Verano,
            '☀' | '😎' => Emocion::Sol,
            '🌧' | '☔' | '⛈' => Emocion::Lluvia,
            '❄' | '⛄' | '🥶' => Emocion::Frio,
            '🌸' | '🌿' | '🌳' | '🌻' => Emocion::Naturaleza,
            '🍕' | '🍳' | '🍝' | '🍰' => Emocion::Cocina,
            '🤖' => Emocion::Robot,
            '✨' | '🪄' | '🔮' => Emocion::Magia,
            '👑' => Emocion::Realeza,
            '🏴' | '☠' => Emocion::Pirata,
            '🎃' | '🧙' => Emocion::Brujas,
            '🏎' | '🚗' | '🏍' => Emocion::Motor,
            '⚽' | '🏀' | '🏆' | '🎾' => Emocion::Deporte,
            '🧘' | '😌' => Emocion::Calma,
            '😴' | '🥱' | '🛌' => Emocion::Trasnocha,
            '🤕' | '🩹' => Emocion::Golpe,
            '🧹' | '🧽' => Emocion::Barre,
            '⏰' | '⏳' | '⌛' => Emocion::Espera,
            '🧳' => Emocion::Maletas,
            '🎀' => Emocion::Estreno,
            '🔌' => Emocion::SinCable,
            '📜' => Emocion::Pergamino,
            '🙉' => Emocion::Oidos,
            '😳' | '☺' | '😊' => Emocion::Rubor,
            '🙏' => Emocion::Gracias,
            '👋' => Emocion::Saludo,
            '🤔' | '🧐' => Emocion::Curiosa,
            '😏' | '😉' | '🤫' => Emocion::Complice,
            '😮' | '😲' | '🤯' => Emocion::Sorpresa,
            '😀' | '😃' | '😄' | '😁' | '🙂' | '👍' => Emocion::Contenta,
            _ => return None,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Escribe letra a letra, a buen ritmo, y luego espera.
    fn escribir(l: &mut Lectura, texto: &str, espera: f32) -> Vec<Emocion> {
        let mut caras = vec![];
        let desde = l.texto.clone();
        let nuevo = texto.strip_prefix(&desde).unwrap_or(texto);
        let base = if nuevo.len() == texto.len() {
            ""
        } else {
            &desde
        };
        for (i, c) in nuevo.char_indices() {
            let hasta = format!("{base}{}", &nuevo[..i + c.len_utf8()]);
            for _ in 0..6 {
                caras.extend(l.mirar(&hasta, (0, None), 1.0 / 60.0));
            }
        }
        for _ in 0..(espera * 60.0) as usize {
            caras.extend(l.mirar(texto, (0, None), 1.0 / 60.0));
        }
        caras
    }

    #[test]
    fn lee_al_parar_y_pone_la_cara_de_lo_que_va_saliendo() {
        let mut l = Lectura::default();
        assert_eq!(escribir(&mut l, "una peli de miedo", 1.0), [Emocion::Miedo]);
        assert_eq!(escribir(&mut l, "una peli de miedo", 5.0), [], "una vez");
        assert_eq!(
            escribir(&mut l, "una comedia", 4.0),
            [Emocion::Risa],
            "si cambia de idea, cambia ella"
        );
    }

    #[test]
    fn entre_una_cara_y_otra_hay_un_respiro() {
        let mut l = Lectura::default();
        assert_eq!(l.mirar("piratas", (0, None), 0.1), None);
        assert_eq!(l.mirar("piratas", (0, None), PARA), Some(Emocion::Pirata));
        assert_eq!(l.mirar("dinosaurios", (0, None), 0.1), None);
        assert_eq!(l.mirar("dinosaurios", (0, None), PARA), None, "aún no");
        assert_eq!(
            l.mirar("dinosaurios", (0, None), RESPIRO),
            Some(Emocion::Dinosaurio)
        );
    }

    #[test]
    fn nota_como_esta_escrito() {
        for (texto, cara) in [
            ("https://blender.org/x", Some(Emocion::Misterio)),
            ("mira MAGNET:?xt=urn:btih:aa", Some(Emocion::Misterio)),
            ("QUE ME LO PONGAS YA", Some(Emocion::Oidos)),
            ("DVD ISO", None),
            ("eso de ayer 😂", Some(Emocion::Risa)),
            ("¿cómo se hace lo de antes?", Some(Emocion::Curiosa)),
            ("lo de ayer", None),
        ] {
            assert_eq!(cara_de(texto), cara, "{texto}");
        }
        let largo = "lo de antes y lo de ahora ".repeat(20);
        assert_eq!(cara_de(&largo), Some(Emocion::Pergamino));
    }

    #[test]
    fn borrarlo_todo_la_sorprende_y_mandarlo_o_cambiar_de_conversacion_no() {
        let texto = "lo que quieras de ayer";
        let escrito = || {
            let mut l = Lectura::default();
            assert_eq!(escribir(&mut l, texto, 1.0), []);
            l
        };
        assert_eq!(
            escrito().mirar("", (0, None), 0.02),
            Some(Emocion::Sorpresa)
        );
        assert_eq!(escrito().mirar("", (0, Some(0)), 0.02), None, "mandado");
        assert_eq!(escrito().mirar("", (1, None), 0.02), None, "otra charla");
        let mut poco = Lectura::default();
        escribir(&mut poco, "eh", 1.0);
        assert_eq!(poco.mirar("", (0, None), 0.02), None, "no había casi nada");
    }

    #[test]
    fn una_pregunta_que_se_deja_a_medias_la_hace_mirar_el_reloj_una_vez() {
        let mut l = Lectura::default();
        assert_eq!(
            escribir(&mut l, "¿y lo de antes?", A_MEDIAS + 20.0),
            [Emocion::Curiosa, Emocion::Espera]
        );
        let mut l = Lectura::default();
        assert_eq!(escribir(&mut l, "lo de antes", A_MEDIAS + 20.0), []);
    }

    #[test]
    fn de_lo_de_adultos_no_se_le_nota_nada() {
        for texto in [
            "Hardcore Porn Compilation XXX",
            "¿Hardcore Porn Compilation XXX?",
        ] {
            let mut l = Lectura::default();
            assert_eq!(escribir(&mut l, texto, A_MEDIAS + 5.0), [], "{texto}");
        }
    }
}
