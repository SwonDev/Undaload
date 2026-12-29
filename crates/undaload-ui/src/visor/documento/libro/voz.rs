//! Leer en voz alta con las voces del Mac. Se da un párrafo detrás de otro y se sigue la palabra que suena.

use std::ops::Range;

use rune::{El, Tx, row};
use rune_speech::{
    Speech, SpeechError, SpeechEvent, SpeechOptions, SpeechState, SpeechVoice, SpeechVoiceQuality,
    UtteranceId,
};
use undaload_engines::taller::lectura::{Bloque, Libro, Sitio};

use super::super::gusto::Gusto;
use super::super::piezas::boton;
use crate::icons;
use crate::state::State;
use crate::visor::{Pase, Visor};
use crate::vista::{Lienzo, cristal};

/// Lo que lee.
#[derive(Default)]
pub(crate) struct Voz {
    /// No se pide al sistema hasta que hace falta.
    motor: Option<Speech>,
    /// Lo que suena y de dónde es.
    suena: Option<(UtteranceId, Sitio)>,
    /// La palabra, en bytes del texto de su párrafo.
    palabra: Option<Range<usize>>,
    /// Por qué se ha callado sin que nadie se lo pida, hasta que se diga.
    fallo: Option<&'static str>,
}

/// Lo que se dice cuando el Mac deja de leer. El detalle va al diario.
fn por_que(e: &SpeechError) -> &'static str {
    match e {
        SpeechError::Unsupported | SpeechError::Unavailable(_) => {
            t!(
                "Las voces del Mac no responden. Mira que haya alguna en Ajustes del Sistema › Accesibilidad"
            )
        }
        SpeechError::InvalidInput(_) => {
            t!("El Mac no puede leer este trozo en voz alta. Prueba más adelante")
        }
        _ => t!("El Mac ha dejado de leer en voz alta. Vuelve a intentarlo o elige otra voz"),
    }
}

impl std::fmt::Debug for Voz {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Voz")
            .field("suena", &self.suena)
            .finish_non_exhaustive()
    }
}

/// El siguiente párrafo con algo que decir, desde ahí incluido.
fn siguiente(libro: &Libro, desde: Sitio) -> Option<(Sitio, String)> {
    let mut capitulo = desde.capitulo as usize;
    let mut bloque = desde.bloque as usize;
    let mut byte = desde.byte as usize;
    while let Some(c) = libro.capitulos.get(capitulo) {
        while let Some(b) = c.bloques.get(bloque) {
            let dice = match b {
                Bloque::Parrafo(p) => p.texto.get(p.texto.floor_char_boundary(byte)..),
                Bloque::Imagen { descripcion, .. } => Some(descripcion.as_str()),
                Bloque::Medio(m) => Some(m.nombre.as_str()),
                _ => None,
            };
            if let Some(dice) = dice.filter(|d| d.chars().any(char::is_alphanumeric)) {
                let sitio = Sitio {
                    capitulo: capitulo as u32,
                    bloque: bloque as u32,
                    byte: byte as u32,
                };
                return Some((sitio, dice.to_owned()));
            }
            bloque += 1;
            byte = 0;
        }
        capitulo += 1;
        bloque = 0;
        byte = 0;
    }
    None
}

/// ¿Vale esa voz para ese idioma? «es» vale para «es-MX».
fn vale(voz: &SpeechVoice, idioma: &str) -> bool {
    let raiz = |i: &str| i.split(['-', '_']).next().unwrap_or(i).to_ascii_lowercase();
    raiz(&voz.language) == raiz(idioma)
}

/// Lo natural que suena: las que se bajan aparte ganan a las de serie.
fn natural(voz: &SpeechVoice) -> u8 {
    match voz.quality {
        SpeechVoiceQuality::Premium => 2,
        SpeechVoiceQuality::Enhanced => 1,
        _ => 0,
    }
}

/// La mejor para un idioma: la de este país antes que la de otro, y la más natural antes que la de serie.
pub(crate) fn la_mejor<'a>(voces: &'a [SpeechVoice], idioma: &str) -> Option<&'a SpeechVoice> {
    let suyo = idioma.replace('_', "-").to_ascii_lowercase();
    let suyo = if suyo == "es" { "es-es" } else { suyo.as_str() };
    voces
        .iter()
        .filter(|v| vale(v, idioma) && v.local_service)
        .max_by_key(|v| {
            (
                natural(v),
                v.language.replace('_', "-").eq_ignore_ascii_case(suyo),
                v.is_default,
            )
        })
}

/// Lo que se hace con el visor al pulsar un mando.
type Hacer<V> = fn(&mut V, &mut State, &mut Pase, &mut Tx);

/// Mientras se lee en voz alta: pausar y dejarlo, sin tapar la página.
pub(in crate::visor::documento) fn mandos<V: Visor>(
    l: &Lienzo,
    pausa: bool,
    alternar: Hacer<V>,
    parar: Hacer<V>,
) -> El {
    let (icono, nombre) = if pausa {
        (&icons::SEGUIR, t!("Seguir leyendo"))
    } else {
        (&icons::PAUSAR, t!("Pausar la lectura"))
    };
    let fila = row()
        .px(8.0)
        .py(6.0)
        .gap(4.0)
        .items_center()
        .child(boton::<V>(l, icono, nombre, "pausa-voz", false, alternar))
        .child(boton::<V>(
            l,
            &icons::QUITAR,
            t!("Dejar de leer (V)"),
            "parar-voz",
            false,
            parar,
        ));
    row()
        .key("mandos-voz")
        .pin(None, None, Some(18.0), Some(12.0))
        .child(cristal(l, fila))
}

impl Voz {
    #[cfg(test)]
    pub fn de_mentira(motor: Speech) -> Self {
        let mut voz = Self::default();
        voz.motor = Some(motor);
        voz
    }

    fn motor(&mut self) -> &Speech {
        self.motor.get_or_insert_with(Speech::new)
    }

    /// Las voces que hay para un idioma, las mejores primero.
    pub fn voces(&mut self, idioma: &str) -> Vec<SpeechVoice> {
        let mut hay: Vec<SpeechVoice> = self
            .motor()
            .voices()
            .iter()
            .filter(|v| vale(v, idioma) && v.local_service)
            .cloned()
            .collect();
        hay.sort_by(|a, b| {
            natural(b)
                .cmp(&natural(a))
                .then_with(|| a.name.cmp(&b.name))
        });
        hay
    }

    pub fn leyendo(&self) -> bool {
        self.suena.is_some()
    }

    pub fn en_pausa(&self) -> bool {
        self.motor
            .as_ref()
            .is_some_and(|m| m.state() == SpeechState::Paused)
    }

    pub fn alternar_pausa(&mut self) {
        if let Some(m) = &self.motor {
            if m.is_paused() {
                m.resume();
            } else {
                m.pause();
            }
        }
    }

    pub fn parar(&mut self) {
        self.suena = None;
        self.palabra = None;
        if let Some(m) = &self.motor {
            m.stop();
            let _ = m.take_events();
        }
    }

    /// Empieza a leer desde un sitio.
    ///
    /// # Errors
    /// Si no hay voces o no queda nada que leer.
    pub fn leer(&mut self, libro: &Libro, desde: Sitio, gusto: &Gusto) -> Result<(), &'static str> {
        if !self.motor().is_available() {
            return Err(t!("Este Mac no tiene voces instaladas"));
        }
        self.parar();
        self.decir(libro, desde, gusto)
            .then_some(())
            .ok_or(t!("Desde aquí no queda nada que leer"))
    }

    fn decir(&mut self, libro: &Libro, desde: Sitio, gusto: &Gusto) -> bool {
        let Some((sitio, dice)) = siguiente(libro, desde) else {
            return false;
        };
        let idioma = libro.idioma.as_deref().unwrap_or("es");
        let motor = self.motor();
        let voces = motor.voices();
        let voz = voces
            .iter()
            .find(|v| v.id == gusto.voz && vale(v, idioma))
            .or_else(|| la_mejor(&voces, idioma));
        let mut como = SpeechOptions::default().rate(gusto.deprisa);
        como = match voz {
            Some(v) => como.voice(v.id.clone()),
            None => como.language(idioma),
        };
        let id = motor.enqueue(dice, &como);
        self.suena = Some((id, sitio));
        self.palabra = None;
        true
    }

    /// Lo que ha cambiado desde la última vez: da el sitio de la palabra que suena.
    pub fn seguir(&mut self, libro: &Libro, gusto: &Gusto) -> Option<Sitio> {
        let sucesos = self.motor.as_ref()?.take_events();
        let mut cambio = false;
        for suceso in sucesos {
            let Some((id, sitio)) = self.suena else { break };
            match suceso {
                SpeechEvent::Word {
                    id: suyo,
                    byte_range,
                } if suyo == id => {
                    let desde = sitio.byte as usize;
                    self.palabra = Some(byte_range.start + desde..byte_range.end + desde);
                    cambio = true;
                }
                SpeechEvent::Finished { id: suyo } if suyo == id => {
                    let sigue = Sitio {
                        bloque: sitio.bloque + 1,
                        byte: 0,
                        ..sitio
                    };
                    self.suena = None;
                    self.palabra = None;
                    self.decir(libro, sigue, gusto);
                    cambio = true;
                }
                SpeechEvent::Failed { id: suyo, error } if suyo == id => {
                    self.fallo = Some(por_que(&error));
                    undaload_sistema::diario::anotar("voz", error);
                    self.suena = None;
                    self.palabra = None;
                }
                SpeechEvent::Cancelled { id: suyo } if suyo == id => {
                    self.suena = None;
                    self.palabra = None;
                }
                _ => {}
            }
        }
        if !cambio {
            return None;
        }
        let (_, sitio) = self.suena?;
        Some(Sitio {
            byte: self.palabra.as_ref().map_or(sitio.byte, |p| p.start as u32),
            ..sitio
        })
    }

    /// Por qué ha dejado de leer sin que nadie se lo pida. Se dice una vez.
    pub fn tomar_fallo(&mut self) -> Option<&'static str> {
        self.fallo.take()
    }

    /// La palabra que suena: su párrafo y sus bytes.
    pub fn palabra(&self) -> Option<(Sitio, Range<usize>)> {
        Some((self.suena?.1, self.palabra.clone()?))
    }
}

impl Drop for Voz {
    fn drop(&mut self) {
        self.parar();
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use rune_speech::FakeSpeech;
    use undaload_engines::taller::lectura::{Capitulo, Parrafo};

    /// Se callaba a mitad de una frase y parecía que había acabado. Que lo pare alguien no es un fallo.
    #[test]
    fn si_el_mac_deja_de_leer_se_dice_por_que() {
        let libro = Libro {
            capitulos: vec![Capitulo {
                bloques: vec![Bloque::Parrafo(Parrafo {
                    texto: "La mar está en calma".into(),
                    ..Parrafo::default()
                })],
            }],
            ..Libro::default()
        };
        let falso = FakeSpeech::new();
        falso.set_voices(vec![
            SpeechVoice::new("es", "es", "es-ES").local_service(true),
        ]);
        let mut voz = Voz::de_mentira(Speech::fake(&falso));
        let g = Gusto::default();
        voz.leer(&libro, Sitio::default(), &g).expect("hay voz");
        falso.emit_started();
        assert!(falso.fail_active(SpeechError::Backend("synthesizer died".into())));
        let apuntado = undaload_sistema::diario::recoger(|| {
            voz.seguir(&libro, &g);
        });
        assert!(!voz.leyendo());
        assert!(
            apuntado.iter().any(|a| a.contains("synthesizer died")),
            "{apuntado:?}"
        );
        let dicho = voz.tomar_fallo().expect("se dice");
        assert!(dicho.contains("ha dejado de leer"), "{dicho}");
        assert_eq!(voz.tomar_fallo(), None, "una vez");

        voz.leer(&libro, Sitio::default(), &g).expect("otra vez");
        voz.parar();
        voz.seguir(&libro, &g);
        assert_eq!(voz.tomar_fallo(), None);
    }

    #[test]
    fn se_lee_parrafo_a_parrafo_y_se_sigue_la_palabra() {
        let p = |t: &str| {
            Bloque::Parrafo(Parrafo {
                texto: t.into(),
                ..Parrafo::default()
            })
        };
        let libro = Libro {
            idioma: Some("es".into()),
            capitulos: vec![
                Capitulo {
                    bloques: vec![p("La mar está"), Bloque::Raya, p("* * *")],
                },
                Capitulo {
                    bloques: vec![p("en calma")],
                },
            ],
            ..Libro::default()
        };
        let falso = FakeSpeech::new();
        let v = |id: &str, idioma: &str, q| {
            SpeechVoice::new(id, id, idioma)
                .quality(q)
                .local_service(true)
        };
        falso.set_voices(vec![
            v("mx", "es-MX", SpeechVoiceQuality::Standard),
            v("fea", "es-ES", SpeechVoiceQuality::Standard),
            v("buena", "es-ES", SpeechVoiceQuality::Premium),
            v("en", "en-US", SpeechVoiceQuality::Premium),
        ]);
        let mut voz = Voz::de_mentira(Speech::fake(&falso));
        assert_eq!(voz.voces("es").len(), 3);
        let g = Gusto::default();
        let desde = Sitio {
            byte: 3,
            ..Sitio::default()
        };
        voz.leer(&libro, desde, &g).expect("hay voces");
        assert_eq!(falso.spoken()[0].text, "mar está");
        assert_eq!(falso.spoken()[0].options.voice_id(), Some("buena"));
        falso.emit_started();
        assert!(falso.emit_word(4..9));
        let en = voz.seguir(&libro, &g).expect("ha cambiado");
        assert_eq!(en.byte, 7);
        assert_eq!(voz.palabra().expect("suena").1, 7..12);
        // Los asteriscos no se leen: pasa al capítulo siguiente.
        falso.finish_active();
        assert_eq!(voz.seguir(&libro, &g).expect("sigue").capitulo, 1);
        assert_eq!(falso.spoken()[1].text, "en calma");
        falso.emit_started();
        falso.finish_active();
        assert_eq!(voz.seguir(&libro, &g), None);
        assert!(!voz.leyendo());
        assert!(
            voz.leer(
                &libro,
                Sitio {
                    capitulo: 9,
                    ..desde
                },
                &g
            )
            .is_err()
        );
    }
}
