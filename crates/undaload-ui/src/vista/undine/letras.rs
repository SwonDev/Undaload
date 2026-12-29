//! Sus palabras: letra redonda, cada una con su sitio y su movimiento. Salen de una en una, y después se mueven como se
//! siente ella: tiemblan de miedo, botan de risa, ondean con la música. Moverlas no rehace la vista.

use std::f32::consts::TAU;

use rune::{Family, Live};
use undaload_voz::Silaba;

use super::emocion::Emocion;
use super::habla::{self, Boca, Compas};
use super::iniciativa::Accion;

/// Su letra: Fredoka (OFL), en un solo grosor y con los signos de aquí. La licencia, en `licencias/fredoka.txt`.
pub const LETRA: &[u8] = include_bytes!("../../../assets/fonts/undine-letra.ttf");
pub const FAMILIA: Family = Family::Named("Undine Letra");

/// Lo que espera la primera letra, y lo que tarda cada una en llegar a su sitio.
const EMPIEZA: f32 = 0.10;
const LLEGA: f32 = 0.34;
/// Lo que se queda cuando ya están todas: un rato fijo, y lo que cuesta leerlas.
const RATO: f32 = 2.4;
const POR_LETRA: f32 = 0.045;
/// Lo que tarda en irse.
const SE_VA: f32 = 0.22;

/// Cómo se mueven.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ritmo {
    Flota,
    Tiembla,
    Bota,
    Ondea,
    Late,
    Teclea,
    Cae,
    Gira,
}

impl Ritmo {
    pub fn de(e: Emocion) -> Self {
        match e {
            Emocion::Atenta
            | Emocion::Atrapa
            | Emocion::Tarta
            | Emocion::Maletas
            | Emocion::Estreno => Self::Bota,
            Emocion::Oidos => Self::Tiembla,
            Emocion::Barre | Emocion::Sol => Self::Ondea,
            Emocion::SinCable | Emocion::Pergamino | Emocion::Espera => Self::Teclea,
            Emocion::Escapa => Self::Cae,
            Emocion::Golpe | Emocion::Doble => Self::Gira,
            Emocion::Trasnocha | Emocion::Noche => Self::Flota,
            Emocion::Miedo | Emocion::Frio | Emocion::Dinosaurio | Emocion::Rock => Self::Tiembla,
            Emocion::Risa
            | Emocion::Infancia
            | Emocion::Contenta
            | Emocion::Deporte
            | Emocion::Navidad
            | Emocion::Fiesta
            | Emocion::Saludo
            | Emocion::Animo
            | Emocion::Anime
            | Emocion::Sorpresa
            | Emocion::Animales => Self::Bota,
            Emocion::Musica
            | Emocion::Mar
            | Emocion::Magia
            | Emocion::Pirata
            | Emocion::Verano
            | Emocion::Baile
            | Emocion::Canto
            | Emocion::Orquesta
            | Emocion::Dragones => Self::Ondea,
            Emocion::Amor | Emocion::Rubor | Emocion::Gracias | Emocion::Enfado => Self::Late,
            Emocion::Lista
            | Emocion::Misterio
            | Emocion::Accion
            | Emocion::Oeste
            | Emocion::Robot
            | Emocion::Guardia
            | Emocion::Obra
            | Emocion::Estudio => Self::Teclea,
            Emocion::Drama | Emocion::Lluvia | Emocion::Aburrida => Self::Cae,
            Emocion::Mareo => Self::Gira,
            Emocion::Espacio
            | Emocion::Juego
            | Emocion::Lectura
            | Emocion::Cocina
            | Emocion::Asombro
            | Emocion::Cine
            | Emocion::Arte
            | Emocion::Realeza
            | Emocion::Heroina
            | Emocion::Ciencia
            | Emocion::Naturaleza
            | Emocion::Viaje
            | Emocion::Brujas
            | Emocion::Motor
            | Emocion::Calma
            | Emocion::Poesia
            | Emocion::Historia
            | Emocion::Orgullo
            | Emocion::Curiosa
            | Emocion::Complice => Self::Flota,
        }
    }

    /// Lo que se aparta de su sitio la letra `i`, en puntos y radianes, y cuánto crece.
    fn mueve(self, i: f32, t: f32) -> ([f32; 2], f32, f32) {
        match self {
            Self::Flota => ([0.0, 0.9 * (t * 2.2 + i * 0.5).sin()], 0.0, 1.0),
            // De lado tiemblan todas a la vez: si cada una va a su aire, los huecos bailan y se lee «enc end ida».
            Self::Tiembla => (
                [0.9 * (t * 39.0).sin(), 1.0 * (t * 47.0 + i * 3.7).sin()],
                0.03 * (t * 31.0 + i * 1.3).sin(),
                1.0,
            ),
            Self::Bota => {
                let s = (t * 5.0 - i * 0.42).sin().max(0.0);
                ([0.0, -4.2 * s], 0.0, 1.0 + 0.05 * s)
            }
            Self::Ondea => (
                [0.0, 2.6 * (t * 3.4 - i * 0.55).sin()],
                0.07 * (t * 3.4 - i * 0.55).cos(),
                1.0,
            ),
            Self::Late => {
                let s = (t * 5.2).sin().max(0.0).powi(4);
                ([0.0, 0.0], 0.0, 1.0 + 0.09 * s)
            }
            Self::Teclea => ([0.0, 0.0], 0.0, 1.0),
            Self::Cae => (
                [0.0, 1.4 + 1.2 * (t * 1.1 + i * 0.3).sin()],
                0.04 * (t * 0.9 + i).sin(),
                1.0,
            ),
            Self::Gira => (
                [
                    1.8 * (t * 3.0 + i * 0.7).cos(),
                    1.8 * (t * 3.0 + i * 0.7).sin(),
                ],
                0.16 * (t * 2.6 + i * 0.7).sin(),
                1.0,
            ),
        }
    }
}

pub(super) fn es_ideograma(c: char) -> bool {
    ('\u{4e00}'..='\u{9fff}').contains(&c)
}

/// Un renglón puede acabar detrás de cualquiera, pero no empezar por un signo: el que va detrás se queda con él, y el
/// espacio de alrededor de una palabra de fuera también.
fn ideograma_a_ideograma(texto: &str) -> Vec<&str> {
    let mut partes = Vec::new();
    let (mut desde, mut antes) = (0, None);
    for (i, c) in texto.char_indices() {
        let corta = es_ideograma(c) || (c.is_alphanumeric() && antes.is_some_and(es_ideograma));
        if corta && i > desde {
            partes.push(&texto[desde..i]);
            desde = i;
        }
        if !c.is_whitespace() {
            antes = Some(c);
        }
    }
    partes.push(&texto[desde..]);
    partes
}

/// Una letra y dónde está ahora.
pub struct Letra {
    pub signo: String,
    pub sitio: Live<[f32; 2]>,
    pub giro: Live<f32>,
    pub crece: Live<f32>,
    pub ve: Live<f32>,
}

/// Lo que está diciendo.
pub struct Dicho {
    pub texto: String,
    /// Lo que se hace si se pulsa.
    pub idea: Option<Accion>,
    pub ritmo: Ritmo,
    /// Por palabras: una no se parte entre dos renglones.
    pub palabras: Vec<Vec<Letra>>,
    /// En chino no hay espacios: cada letra es una palabra y van todas pegadas.
    pub seguido: bool,
    pub ve: Live<f32>,
    lleva: f32,
    /// En qué segundo sale cada letra: se para en las comas y en los puntos.
    cuando: Vec<f32>,
    /// Cuándo acaba de decirlo.
    dicho: f32,
    /// Las letras que ya ha dicho, para el cuerpo.
    contadas: usize,
    /// Ya va al paso de la voz.
    con_voz: bool,
}

impl Dicho {
    pub fn nuevo(texto: &str, idea: Option<Accion>, ritmo: Ritmo) -> Self {
        let seguido = texto.chars().any(es_ideograma);
        let partes = if seguido {
            ideograma_a_ideograma(texto)
        } else {
            texto.split(' ').collect()
        };
        let (cuando, dicho) = habla::cuando(&partes, EMPIEZA);
        let palabras = partes
            .into_iter()
            .map(|p| {
                p.chars()
                    .map(|c| Letra {
                        signo: c.to_string(),
                        sitio: Live::new([0.0, 7.0]),
                        giro: Live::new(0.0),
                        crece: Live::new(0.6),
                        ve: Live::new(0.0),
                    })
                    .collect()
            })
            .collect();
        Self {
            texto: texto.to_owned(),
            idea,
            ritmo,
            palabras,
            seguido,
            ve: Live::new(0.0),
            lleva: 0.0,
            cuando,
            dicho,
            contadas: 0,
            con_voz: false,
        }
    }

    /// Las letras que se ven, con el octeto donde empieza cada una.
    fn octetos(&self) -> impl Iterator<Item = (usize, char)> {
        let seguido = self.seguido;
        self.texto
            .char_indices()
            .filter(move |(_, c)| seguido || *c != ' ')
    }

    /// El cuerpo acompaña lo que ha dicho desde la última vez.
    pub fn acompasar(&mut self, compas: &mut Compas, dt: f32) {
        if self.contadas == 0 {
            compas.otra();
        }
        let van = self.cuando.partition_point(|t| *t <= self.lleva);
        let mut hasta = 0;
        for (i, (o, c)) in self.octetos().take(van).enumerate() {
            hasta = o + c.len_utf8();
            if i >= self.contadas {
                let antes = self.texto[..o].chars().next_back();
                compas.letra(antes, &self.texto[o..]);
            }
        }
        self.contadas = van;
        compas.pasar(habla::en_pregunta(&self.texto, hasta), dt);
    }

    /// Se la empieza a oír: lo que falta por salir va con cada sílaba, y lo que no se dice en voz alta, detrás.
    pub fn al_paso_de(&mut self, guion: &[Silaba], segundos: f32) {
        let cabe = guion.last().is_some_and(|s| s.hasta <= self.texto.len());
        if self.con_voz || !cabe || segundos > 0.3 {
            return;
        }
        self.con_voz = true;
        let empieza = self.lleva - segundos;
        let octetos: Vec<usize> = self.octetos().map(|(o, _)| o).collect();
        let suyos = std::mem::take(&mut self.cuando);
        let mut antes = 0.0_f32;
        self.cuando = octetos
            .iter()
            .zip(&suyos)
            .enumerate()
            .map(|(i, (o, suyo))| {
                let k = guion.partition_point(|s| s.hasta <= *o);
                let toca = match guion.get(k) {
                    Some(s) => {
                        let desde = k.checked_sub(1).map_or(0, |k| guion[k].hasta);
                        let va = (o - desde) as f32 / (s.hasta - desde).max(1) as f32;
                        empieza + s.cuando + 0.6 * va * s.dura
                    }
                    // A su paso, desde donde se ha callado.
                    None => antes + suyo - i.checked_sub(1).map_or(*suyo, |i| suyos[i]),
                };
                antes = if *suyo <= self.lleva {
                    *suyo
                } else {
                    toca.max(antes)
                };
                antes
            })
            .collect();
        self.dicho = antes + 0.1;
    }

    /// La letra que está diciendo ahora, si aún no ha acabado.
    pub fn boca(&self) -> Option<Boca> {
        if self.lleva > self.dicho {
            return None;
        }
        let va = self.cuando.partition_point(|t| *t <= self.lleva);
        let letra = self.palabras.iter().flatten().nth(va.saturating_sub(1))?;
        letra.signo.chars().next().map(Boca::de_letra)
    }

    fn cuantas(&self) -> f32 {
        self.palabras.iter().map(Vec::len).sum::<usize>() as f32
    }

    /// Lo que está a la vista. Una idea se queda más: hay que decidir si gusta.
    fn dura(&self) -> f32 {
        let n = self.cuantas();
        self.dicho
            + n * POR_LETRA
            + if self.idea.is_some() {
                RATO * 2.2
            } else {
                RATO
            }
    }

    /// Pasa `dt`. Devuelve si sigue ahí.
    pub fn avanzar(&mut self, dt: f32) -> bool {
        self.lleva += dt;
        let t = self.lleva;
        let queda = self.dura() - t;
        self.ve
            .set((t / 0.16).min(1.0) * (queda / SE_VA).clamp(0.0, 1.0));
        for (i, l) in self.palabras.iter().flatten().enumerate() {
            let sale = self.cuando.get(i).copied().unwrap_or(self.dicho);
            let i = i as f32;
            let s = ((t - sale) / LLEGA).clamp(0.0, 1.0);
            // Llega pasándose un poco y vuelve, como una gota que salta.
            let llega = 1.0 - (1.0 - s).powi(3) * (1.0 + 2.2 * s) * (s * TAU * 0.62).cos();
            let ([x, y], giro, crece) = self.ritmo.mueve(i, t);
            let baja = if self.ritmo == Ritmo::Teclea {
                0.0
            } else {
                9.0 * (1.0 - llega)
            };
            l.sitio.set([x * s, y * s + baja]);
            l.giro.set(giro * s);
            l.crece.set((0.55 + 0.45 * llega) * crece);
            l.ve.set((s * 3.0).min(1.0));
        }
        queda > 0.0
    }

    /// Aún no se ha leído: puede empezar otra vez desde el principio.
    pub fn otra_vez(&mut self) -> bool {
        let recien = self.lleva < 0.4;
        (self.lleva, self.contadas) = (0.0, 0);
        self.ve.set(0.0);
        recien
    }

    /// Todo puesto y sin moverse.
    pub fn quieto(&mut self) {
        self.ve.set(1.0);
        for l in self.palabras.iter().flatten() {
            l.sitio.set([0.0; 2]);
            l.giro.set(0.0);
            l.crece.set(1.0);
            l.ve.set(1.0);
        }
    }

    /// Sin animar solo cuenta el tiempo. Devuelve si sigue ahí.
    pub fn esperar(&mut self, dt: f32) -> bool {
        self.lleva += dt;
        self.lleva < self.dura()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Con voz, cada letra sale con su sílaba; lo que no se dice en voz alta sale detrás, a su paso.
    #[test]
    fn el_bocadillo_va_al_paso_de_la_voz() {
        let texto = "Hola, ¿qué te pongo? Hay cosas nuevas.";
        let silaba = |hasta: usize, cuando: f32, vocal: char| Silaba {
            hasta,
            cuando,
            dura: 0.2,
            vocal,
            fuerte: false,
            respira: false,
            acaba: false,
        };
        let guion = [
            silaba(2, 0.0, 'o'),
            silaba(5, 0.5, 'a'),
            silaba(12, 1.0, 'e'),
        ];
        let mut d = Dicho::nuevo(texto, None, Ritmo::Flota);
        d.avanzar(0.01);
        d.al_paso_de(&guion, -0.05);
        let empieza = 0.06;
        for (octeto, cuando) in [(0, 0.0), (2, 0.5), (6, 1.0)] {
            let i = d.octetos().position(|(o, _)| o == octeto).expect("está");
            assert!(
                (d.cuando[i] - empieza - cuando).abs() < 0.13,
                "{octeto}: {}",
                d.cuando[i]
            );
        }
        assert!(d.cuando.is_sorted() && d.dicho > 1.5, "{:?}", d.cuando);
        assert_eq!(d.cuando.len(), d.octetos().count());
        let antes = d.cuando.clone();
        d.al_paso_de(&guion, 0.0);
        assert_eq!(d.cuando, antes, "una sola vez");
    }

    #[test]
    fn las_letras_salen_de_una_en_una_llegan_a_su_sitio_y_se_van() {
        for ritmo in [
            Ritmo::Flota,
            Ritmo::Tiembla,
            Ritmo::Bota,
            Ritmo::Ondea,
            Ritmo::Late,
            Ritmo::Teclea,
            Ritmo::Cae,
            Ritmo::Gira,
        ] {
            let mut d = Dicho::nuevo("¿Has oído eso?", None, ritmo);
            assert!(d.avanzar(0.18));
            let letras: Vec<f32> = d.palabras.iter().flatten().map(|l| l.ve.get()).collect();
            assert!(
                letras[0] > 0.3 && letras[letras.len() - 1] == 0.0,
                "{ritmo:?}: {letras:?}"
            );
            for _ in 0..120 {
                assert!(d.avanzar(1.0 / 60.0), "{ritmo:?}");
            }
            for l in d.palabras.iter().flatten() {
                let [x, y] = l.sitio.get();
                assert!(
                    l.ve.get() == 1.0 && x.abs() < 5.0 && y.abs() < 5.0,
                    "{ritmo:?}: {x} {y}"
                );
            }
            let mut pasos = 0;
            while d.avanzar(0.05) {
                pasos += 1;
                assert!(pasos < 400, "{ritmo:?} no se calla");
            }
            assert_eq!(d.ve.get(), 0.0);
        }
    }

    /// Con las letras a la vista, dos vecinas guardan siempre su hueco, tiemble o baile.
    #[test]
    fn los_huecos_entre_letras_no_bailan() {
        for ritmo in [
            Ritmo::Tiembla,
            Ritmo::Bota,
            Ritmo::Ondea,
            Ritmo::Flota,
            Ritmo::Cae,
        ] {
            for paso in 0..240 {
                let t = 2.0 + paso as f32 / 60.0;
                for i in 0..24 {
                    let ([a, _], ..) = ritmo.mueve(i as f32, t);
                    let ([b, _], ..) = ritmo.mueve(i as f32 + 1.0, t);
                    assert!((a - b).abs() < 0.3, "{ritmo:?} {i} {t}: {a} {b}");
                }
            }
        }
    }

    #[test]
    fn en_chino_se_parte_entre_letras_y_no_antes_de_un_signo() {
        let partes = ideograma_a_ideograma("试试 AI 模型？好…");
        assert_eq!(partes, ["试", "试 ", "AI ", "模", "型？", "好…"]);
        let d = Dicho::nuevo("别动，我给你画像", None, Ritmo::Flota);
        assert!(d.seguido && d.palabras.len() == 7);
        assert!(!Dicho::nuevo("Un segundito", None, Ritmo::Flota).seguido);
    }

    /// En los tres idiomas. En chino la letra es la del sistema, y cada una ocupa como dos.
    #[test]
    fn su_letra_tiene_todos_los_signos_de_lo_que_dice() {
        use super::super::{dichos, emocion::Emocion};
        use undaload_idioma::Idioma;
        let todos = || {
            Emocion::TODAS
                .iter()
                .flat_map(|e| dichos::al_oir(*e))
                .chain(&dichos::HALLADO)
                .chain(&dichos::NADA)
                .chain(&dichos::FAENA)
                .chain(&dichos::TOCADA)
                .chain(&dichos::OCUPADA)
                .copied()
                .chain(dichos::IDEAS.iter().map(|(d, ..)| *d))
                .map(undaload_idioma::texto)
                .collect::<Vec<_>>()
        };
        for idioma in Idioma::TODOS {
            for d in undaload_idioma::con(idioma, todos) {
                let chino = d.chars().any(es_ideograma);
                let ocupa = d.chars().count() * if chino { 2 } else { 1 };
                assert!(ocupa <= 44, "«{d}» no cabe a su lado");
                for c in d.chars().filter(|_| !chino) {
                    let puesto = c.is_ascii() || "áéèíóúüñÁÉÍÓÚÑ¿¡…’“”".contains(c);
                    assert!(puesto, "«{c}», en «{d}», no está en su letra");
                }
            }
        }
    }
}
