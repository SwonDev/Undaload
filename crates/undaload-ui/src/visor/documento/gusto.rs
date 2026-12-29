//! Cómo le gusta leer a cada cual: letra, cuerpo, aire, papel. Vale para todos los libros y se recuerda.

use std::collections::BTreeSet;
use std::sync::{Mutex, PoisonError};

use rune::Color;
use rune::tok::Family;
use serde::{Deserialize, Serialize};

use super::pagina::Letra;
use crate::transparencia::{contraste, en_srgb};
use crate::visor::Pasar;

/// Cuerpos de letra, en puntos. El mayor es cuatro veces el que se lee cómodo.
pub(crate) const CUERPOS: std::ops::RangeInclusive<f32> = 12.0..=64.0;
/// Letras que lee por minuto quien no se sabe aún cuánto lee.
const RITMO: f32 = 1100.0;
/// Lo menos que contrasta un texto con su papel.
pub(crate) const SE_LEE: f32 = 4.5;

/// Cómo se reparte el texto.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reparto {
    /// Dos columnas si la ventana da para dos.
    #[default]
    Dos,
    /// Una columna.
    Una,
    /// Sin páginas: se desplaza.
    Seguido,
}

impl Reparto {
    pub const TODOS: [Self; 3] = [Self::Dos, Self::Una, Self::Seguido];
}

/// De qué color es la página.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Papel {
    /// Claro u oscuro, según vaya la app.
    #[default]
    App,
    /// Crudo, para ratos largos.
    Crudo,
    Claro,
    Noche,
    /// El que se elija.
    Propio,
}

impl Papel {
    pub const TODOS: [Self; 5] = [
        Self::App,
        Self::Crudo,
        Self::Claro,
        Self::Noche,
        Self::Propio,
    ];

    pub fn nombre(self) -> &'static str {
        match self {
            Self::App => t!("App"),
            Self::Crudo => t!("Crudo"),
            Self::Claro => t!("Claro"),
            Self::Noche => t!("Noche"),
            Self::Propio => t!("Tuyo"),
        }
    }

    /// Lo que no cabe debajo de su muestra.
    pub fn largo(self) -> &'static str {
        match self {
            Self::App => t!("Claro u oscuro, como la app"),
            Self::Crudo => t!("Crudo, para ratos largos"),
            Self::Propio => t!("El que tú elijas"),
            Self::Claro | Self::Noche => self.nombre(),
        }
    }

    /// Cómo lo oye quien no lo ve: el que se elige dice de qué color es.
    pub fn dicho(self, gusto: &Gusto) -> String {
        let fondo = FONDOS.iter().find(|(_, que)| *que == gusto.fondo);
        match (self, fondo) {
            (Self::Propio, Some((color, _))) => tf!("El tuyo, {}", color.to_lowercase()),
            (Self::App, _) => t!("Como la app").to_owned(),
            _ => self.nombre().to_owned(),
        }
    }
}

textos! { /// Los fondos que se pueden elegir para el papel propio.
pub(crate) const FONDOS: [(&str, [u8; 3]); 8] = [
    (t!("Crema"), [251, 243, 224]),
    (t!("Sepia"), [238, 222, 192]),
    (t!("Rosa"), [248, 233, 231]),
    (t!("Salvia"), [226, 236, 224]),
    (t!("Niebla"), [222, 230, 236]),
    (t!("Pizarra"), [44, 52, 58]),
    (t!("Marino"), [17, 28, 46]),
    (t!("Negro"), [0, 0, 0]),
]; }

textos! { /// Las tintas para el papel propio.
pub(crate) const TINTAS: [(&str, [u8; 3]); 7] = [
    (t!("Negra"), [20, 24, 26]),
    (t!("Parda"), [74, 52, 32]),
    (t!("Azul"), [24, 52, 92]),
    (t!("Verde"), [22, 70, 58]),
    (t!("Blanca"), [240, 243, 242]),
    (t!("Ámbar"), [240, 200, 138]),
    (t!("Gris"), [172, 184, 186]),
]; }

/// Lo que ha elegido quien lee.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Gusto {
    pub letra: Letra,
    /// Cómo se llama la elegida entre las del Mac, si es [`Letra::Propia`].
    pub propia: String,
    /// Cuánto aire entre letras y entre palabras: 0, el suyo; 2, mucho.
    pub espacio: u8,
    pub cuerpo: f32,
    /// Veces el cuerpo que hay entre renglones.
    pub interlinea: f32,
    /// Cuánto aire a los lados: 0, poco; 1, lo normal; 2, mucho.
    pub margen: u8,
    pub justificado: bool,
    pub guiones: bool,
    pub reparto: Reparto,
    /// El japonés, de arriba abajo. Nada es como venga el libro.
    pub vertical: Option<bool>,
    /// Cómo se ve pasar página. Vale también para los cómics y los PDF.
    pub pasar: Pasar,
    pub papel: Papel,
    pub fondo: [u8; 3],
    pub tinta: [u8; 3],
    /// La voz que lee, por su identificador; vacía, la mejor que haya en el idioma del libro.
    pub voz: String,
    /// De 0,5 a 2.
    pub deprisa: f32,
    /// Letras que lee por minuto, según se le ha visto pasar páginas.
    pub ritmo: f32,
}

impl Default for Gusto {
    fn default() -> Self {
        Self {
            letra: Letra::default(),
            propia: String::new(),
            espacio: 0,
            cuerpo: 18.0,
            interlinea: 1.6,
            margen: 1,
            justificado: true,
            guiones: true,
            reparto: Reparto::default(),
            vertical: None,
            pasar: Pasar::default(),
            papel: Papel::default(),
            fondo: FONDOS[0].1,
            tinta: TINTAS[0].1,
            voz: String::new(),
            deprisa: 1.0,
            ritmo: RITMO,
        }
    }
}

/// El nombre de una letra, para siempre: Rune los pide así. Son los pocos que alguien elige.
fn guardada(nombre: &str) -> &'static str {
    static NOMBRES: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
    let mut nombres = NOMBRES.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(suyo) = nombres.get(nombre) {
        return suyo;
    }
    let suyo: &'static str = Box::leak(nombre.to_owned().into_boxed_str());
    nombres.insert(suyo);
    suyo
}

fn de(c: [u8; 3]) -> Color {
    Color::srgb_u8(c[0], c[1], c[2])
}

/// ¿Se lee mejor encima el blanco que el negro?
pub(crate) fn es_oscuro(papel: Color) -> bool {
    let papel = en_srgb(papel);
    contraste(Color::WHITE, papel) > contraste(Color::BLACK, papel)
}

/// Papel y tinta de una página.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hoja {
    pub fondo: Color,
    pub tinta: Color,
    /// Para lo que acompaña: citas, notas, pies.
    pub suave: Color,
}

impl Gusto {
    /// Lo que venga de un archivo tocado a mano, dentro de lo que se sabe enseñar.
    pub fn sano(mut self) -> Self {
        let en = |n: f32, r: std::ops::RangeInclusive<f32>, si_no: f32| {
            if n.is_finite() {
                n.clamp(*r.start(), *r.end())
            } else {
                si_no
            }
        };
        self.cuerpo = en(self.cuerpo, CUERPOS, 18.0).round();
        self.interlinea = en(self.interlinea, 1.2..=2.2, 1.6);
        self.deprisa = en(self.deprisa, 0.5..=2.0, 1.0);
        self.ritmo = en(self.ritmo, 200.0..=6000.0, RITMO);
        self.margen = self.margen.min(2);
        self.espacio = self.espacio.min(2);
        if self.letra == Letra::Propia && self.propia.trim().is_empty() {
            self.letra = Letra::default();
        }
        if contraste(de(self.tinta), en_srgb(de(self.fondo))) < SE_LEE {
            self.tinta = self.tinta_que_se_lee();
        }
        self
    }

    /// La primera tinta que se lee en el fondo elegido.
    fn tinta_que_se_lee(&self) -> [u8; 3] {
        TINTAS
            .iter()
            .map(|t| t.1)
            .find(|t| self.se_lee(*t))
            .unwrap_or(TINTAS[0].1)
    }

    pub fn se_lee(&self, tinta: [u8; 3]) -> bool {
        contraste(de(tinta), en_srgb(de(self.fondo))) >= SE_LEE
    }

    pub fn poner_fondo(&mut self, fondo: [u8; 3]) {
        self.fondo = fondo;
        if !self.se_lee(self.tinta) {
            self.tinta = self.tinta_que_se_lee();
        }
    }

    /// La letra elegida, como la pide Rune.
    pub fn familia(&self) -> Family {
        match self.letra {
            Letra::Propia => Family::Named(guardada(&self.propia)),
            otra => otra.familia(),
        }
    }

    /// Lo que se separan las letras, en partes del cuerpo, y el espacio que se suma entre palabras: uno finísimo o uno
    /// fino. El mayor pasa de lo que piden las guías de accesibilidad (WCAG 1.4.12): 0,12 y 0,16 del cuerpo.
    pub fn huecos(&self) -> (f32, Option<char>) {
        [
            (0.0, None),
            (0.05, Some('\u{200A}')),
            (0.12, Some('\u{2009}')),
        ][usize::from(self.espacio.min(2))]
    }

    /// `None` si va con la app.
    pub fn hoja(&self) -> Option<Hoja> {
        let (fondo, tinta) = match self.papel {
            Papel::App => return None,
            Papel::Crudo => ([246, 244, 238], [27, 36, 38]),
            Papel::Claro => ([250, 252, 251], [18, 31, 34]),
            Papel::Noche => ([14, 20, 23], [214, 222, 221]),
            Papel::Propio => (self.fondo, self.tinta),
        };
        let (fondo, tinta) = (de(fondo), de(tinta));
        // Lo que acompaña se apaga hacia el papel, sin dejar de leerse.
        let suave = (1..=8)
            .rev()
            .map(|n| tinta.mix(fondo, n as f32 * 0.05))
            .find(|c| contraste(*c, en_srgb(fondo)) >= SE_LEE)
            .unwrap_or(tinta);
        Some(Hoja {
            fondo,
            tinta,
            suave,
        })
    }

    /// Aprende de lo que se ha tardado en una página: `letras` en `segundos`. Pasar hojas buscando algo o
    /// dejar el libro abierto y marcharse no es leer.
    pub fn aprender(&mut self, letras: usize, segundos: f64) -> bool {
        if letras < 300 || !(4.0..=600.0).contains(&segundos) {
            return false;
        }
        let visto = (letras as f64 / segundos * 60.0) as f32;
        if !(200.0..=6000.0).contains(&visto) {
            return false;
        }
        self.ritmo += (visto - self.ritmo) * 0.12;
        true
    }
}

/// «9 h 12 min», «3 min», «menos de un minuto».
pub(crate) fn tiempo(letras: usize, ritmo: f32) -> String {
    let minutos = (letras as f32 / ritmo.max(1.0)).round() as u64;
    match (minutos / 60, minutos % 60) {
        (0, 0) => t!("menos de un minuto").to_owned(),
        (0, m) => tf!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => tf!("{h} h {m} min"),
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn todo_papel_se_lee() {
        for papel in Papel::TODOS {
            for (_, fondo) in *FONDOS {
                let mut g = Gusto {
                    papel,
                    ..Gusto::default()
                };
                g.poner_fondo(fondo);
                let Some(h) = g.hoja() else { continue };
                assert!(
                    contraste(h.tinta, en_srgb(h.fondo)) >= SE_LEE,
                    "{papel:?} {fondo:?}"
                );
                assert!(
                    contraste(h.suave, en_srgb(h.fondo)) >= SE_LEE,
                    "{papel:?} {fondo:?}"
                );
                assert!(
                    TINTAS.iter().filter(|t| g.se_lee(t.1)).count() >= 2,
                    "{fondo:?}"
                );
            }
        }
        let raro = Gusto {
            cuerpo: f32::NAN,
            interlinea: 90.0,
            fondo: [255; 3],
            tinta: [250; 3],
            ..Gusto::default()
        }
        .sano();
        assert!(raro.cuerpo == 18.0 && raro.interlinea == 2.2 && raro.se_lee(raro.tinta));
        assert!(es_oscuro(de([14, 20, 23])) && !es_oscuro(de([246, 244, 238])));
    }

    #[test]
    fn se_aprende_de_leer_y_no_de_hojear() {
        let mut g = Gusto::default();
        assert!(!g.aprender(1500, 1.0) && !g.aprender(1500, 4000.0) && !g.aprender(10, 30.0));
        for _ in 0..60 {
            assert!(g.aprender(1500, 45.0));
        }
        assert!((g.ritmo - 2000.0).abs() < 20.0);
        assert_eq!(tiempo(100, 1000.0), "menos de un minuto");
        assert_eq!(tiempo(552_000, 1000.0), "9 h 12 min");
    }
}
