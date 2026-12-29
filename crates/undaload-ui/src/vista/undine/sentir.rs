//! Cómo le sienta la conversación. El modelo dice una palabra de una lista corta y con qué fuerza, aparte de lo que contesta;
//! aquí se sabe qué cara es, cuánto le dura y cómo se le va pasando.
//!
//! Lo que pasa de verdad en la app (algo que falla, que llega o que acaba) va por encima: eso lo lleva su humor, y al
//! pasársele vuelve a esto. Lo que se adivina por las palabras sueltas va por debajo.

use super::animos::Animo;
use super::emocion::{Emocion, Fuerza};

/// Las palabras que puede decir el modelo, con la cara de cada una y, si es para tanto, lo que saca un momento.
const PALABRAS: [(&str, Animo, Option<Emocion>); 18] = [
    ("ternura", Animo::Tierna, Some(Emocion::Amor)),
    ("tristeza", Animo::Apenada, None),
    ("preocupación", Animo::Preocupada, None),
    ("alegría", Animo::Contenta, Some(Emocion::Contenta)),
    ("risa", Animo::Risuena, Some(Emocion::Risa)),
    ("ilusión", Animo::Ilusionada, Some(Emocion::Fiesta)),
    ("picardía", Animo::Traviesa, Some(Emocion::Complice)),
    ("curiosidad", Animo::Curiosa, Some(Emocion::Curiosa)),
    ("sorpresa", Animo::Sorprendida, Some(Emocion::Sorpresa)),
    ("calma", Animo::Tranquila, None),
    ("orgullo", Animo::Orgullosa, Some(Emocion::Orgullo)),
    ("vergüenza", Animo::Avergonzada, None),
    ("apuro", Animo::Apurada, None),
    ("cansancio", Animo::ConSueno, None),
    ("despedida", Animo::SeDespide, None),
    ("ánimo", Animo::Animosa, Some(Emocion::Animo)),
    ("gratitud", Animo::Agradecida, Some(Emocion::Gracias)),
    ("duda", Animo::Pensativa, None),
];

/// Segundos que le dura después de callarse, según la fuerza; en el último tercio se le va pasando.
const fn dura(fuerza: Fuerza) -> f32 {
    match fuerza {
        Fuerza::Apenas => 40.0,
        Fuerza::Normal => 90.0,
        Fuerza::Mucho => 180.0,
    }
}

/// Lo que siente ahora por lo que se está hablando.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sentido {
    pub animo: Animo,
    fuerza: Fuerza,
    /// Lo que lleva así, y lo que le queda. Mientras se habla no se le pasa.
    pub lleva: f32,
    queda: f32,
}

impl Sentido {
    /// Por su palabra y su fuerza. `None`, si no están en la lista. Lo segundo, lo que saca un momento si es para tanto.
    pub fn de(que: &str, fuerza: &str) -> Option<(Self, Option<Emocion>)> {
        let fuerza = match fuerza {
            "apenas" => Fuerza::Apenas,
            "normal" => Fuerza::Normal,
            "mucho" => Fuerza::Mucho,
            _ => return None,
        };
        let (_, animo, saca) = PALABRAS.into_iter().find(|(p, ..)| *p == que)?;
        let suyo = Self {
            animo,
            fuerza,
            lleva: 0.0,
            queda: dura(fuerza),
        };
        Some((suyo, saca.filter(|_| fuerza == Fuerza::Mucho)))
    }

    /// Pasan `dt` segundos; `hablando`, si se sigue con ello. Devuelve si aún lo siente.
    pub fn pasar(&mut self, dt: f32, hablando: bool) -> bool {
        self.lleva += dt;
        if hablando {
            self.queda = dura(self.fuerza);
        } else {
            self.queda -= dt;
        }
        self.queda > 0.0
    }

    /// Cuánto se le nota, de 0 a 1.
    pub fn cuanto(&self) -> f32 {
        let entera = match self.fuerza {
            Fuerza::Apenas => 0.55,
            Fuerza::Normal => 0.85,
            Fuerza::Mucho => 1.0,
        };
        entera * (self.queda / (dura(self.fuerza) / 3.0)).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn solo_vale_lo_de_la_lista_y_cada_palabra_tiene_su_cara() {
        let mut caras = std::collections::HashSet::new();
        for (palabra, ..) in PALABRAS {
            for fuerza in ["apenas", "normal", "mucho"] {
                let (s, saca) = Sentido::de(palabra, fuerza).expect(palabra);
                caras.insert(s.animo);
                assert!(saca.is_none() || fuerza == "mucho", "{palabra} {fuerza}");
            }
        }
        assert_eq!(caras.len(), PALABRAS.len(), "dos con la misma cara");
        for (que, fuerza) in [("alegria", "normal"), ("alegría", "poco"), ("", "")] {
            assert!(Sentido::de(que, fuerza).is_none(), "{que} {fuerza}");
        }
    }

    /// Lo que ha oído le dura, y se le pasa despacio.
    #[test]
    fn se_le_pasa_despacio_y_no_mientras_se_habla() {
        let (mut s, _) = Sentido::de("tristeza", "normal").expect("está");
        for _ in 0..600 {
            assert!(s.pasar(1.0, true));
        }
        let (entera, mut antes) = (s.cuanto(), s.cuanto());
        let mut segundos = 0;
        while s.pasar(1.0, false) {
            segundos += 1;
            if segundos < 45 {
                assert!((s.cuanto() - entera).abs() < 1e-6, "a los {segundos} s");
            }
            assert!(antes - s.cuanto() < 0.05, "de golpe");
            antes = s.cuanto();
        }
        assert!((80..=95).contains(&segundos), "{segundos}");
    }
}
