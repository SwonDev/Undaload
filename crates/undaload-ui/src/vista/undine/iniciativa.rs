//! Lo que se le ocurre a ella sin que nadie le pregunte. Siempre sale de algo que ha pasado de verdad: lo que acaba de
//! llegar, lo que se quedó a medias, la hora o el día que es. De lo que es para adultos no dice ni mu, y en privado no
//! nombra nada.

use std::collections::{HashMap, HashSet};

use rune::{TextEdit, Tx};

use super::costumbres::Costumbres;
use super::dichos;
use super::emocion::{Emocion, Fuerza};
use super::freno::Habla;
use super::ocurrencias;
use super::siente;
use crate::biblioteca::{self, Clase};
use crate::celebra::Dia;
use crate::formato;
use crate::state::{Fila, Pantalla, State};

/// Lo que se hace al pulsar lo que dice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Accion {
    /// Deja escrito en el asistente algo que buscar.
    Escribir(String),
    /// Sigue con lo que se dejó a medias: su obra y su nombre.
    Continuar(String, String),
    /// Enseña una descarga: su número y su nombre.
    Ver(String, String),
    Descargas,
    HacerSitio,
    /// Abre algo de la Biblioteca con lo que toque: su número y su nombre.
    Abrir(i64, String),
    /// Enseña una obra de la Biblioteca: su clave y su nombre.
    Obra(String, String),
    Biblioteca,
    Libros,
    Repetidos,
    Papelera,
    /// Lo nuevo de esta versión.
    Estreno,
    /// Los fuegos de Año Nuevo, otra vez.
    Fuegos,
    /// Los Reyes: otra vez, o si no salen solos.
    Reyes,
    /// Lo que se celebra hoy, otra vez.
    Festejo,
}

impl Accion {
    pub fn dice(&self) -> String {
        match self {
            Self::Escribir(que) => tf!("Escribir «{que}»"),
            Self::Continuar(_, titulo) => tf!("Seguir con «{titulo}»"),
            Self::Ver(_, titulo) => tf!("Ver «{titulo}» en Descargas"),
            Self::Descargas => t!("Ir a Descargas").to_owned(),
            Self::HacerSitio => t!("Hacer sitio en el disco").to_owned(),
            Self::Abrir(_, titulo) => tf!("Abrir «{titulo}»"),
            Self::Obra(_, titulo) => tf!("Ver «{titulo}» en la Biblioteca"),
            Self::Biblioteca => t!("Ir a la Biblioteca").to_owned(),
            Self::Libros => t!("Ver tus libros").to_owned(),
            Self::Repetidos => t!("Ver lo que está repetido").to_owned(),
            Self::Papelera => t!("Ver la Papelera").to_owned(),
            Self::Estreno => t!("Ver las novedades de esta versión").to_owned(),
            Self::Fuegos => t!("Ver los fuegos otra vez").to_owned(),
            Self::Reyes => t!("Ver pasar a los Reyes").to_owned(),
            Self::Festejo => t!("Verlo otra vez").to_owned(),
        }
    }

    pub fn hacer(self, s: &mut State, tx: &mut Tx) {
        match self {
            Self::Escribir(que) => {
                s.borrador = TextEdit::new(&que);
                tx.focus("borrador", false);
            }
            Self::Continuar(obra, _) => crate::continuar::abrir(s, &obra),
            Self::Ver(id, _) => {
                s.ir_a(Pantalla::Descargas);
                crate::runtime::mirar(s, Some(id));
            }
            Self::Descargas => s.ir_a(Pantalla::Descargas),
            Self::HacerSitio => crate::sitio::hacer(s),
            Self::Abrir(id, _) => biblioteca::acciones::abrir(s, &[id], tx),
            Self::Obra(clave, _) => biblioteca::entrar_en_obra(s, &clave),
            Self::Biblioteca => biblioteca::ir(s, biblioteca::Sitio::Todo),
            Self::Libros => biblioteca::ir(s, biblioteca::Sitio::Clase(Clase::Libros)),
            Self::Repetidos => biblioteca::ir(s, biblioteca::Sitio::Espacio),
            Self::Papelera => biblioteca::ir(s, biblioteca::Sitio::Papelera),
            Self::Estreno => crate::al_dia::abrir_novedades(s),
            Self::Fuegos | Self::Reyes | Self::Festejo => {
                crate::donde::a_la_portada(s);
                s.celebra.repetir();
            }
        }
    }
}

/// Algo que decir.
#[derive(Clone, Debug, PartialEq)]
pub struct Ocurrencia {
    pub texto: String,
    pub accion: Option<Accion>,
    pub emocion: Emocion,
    pub fuerza: Fuerza,
    /// Cómo se le cuenta al modelo, si está a mano, y lo que va en su hueco. Nada: se dice tal cual.
    pub de: Option<&'static str>,
    pub titulo: String,
    /// Si propone algo: de qué clase y qué, para recordar lo que se le conteste.
    pub propone: Option<(String, String)>,
}

impl Ocurrencia {
    fn nueva(texto: impl Into<String>, emocion: Emocion, accion: Option<Accion>) -> Self {
        Self {
            texto: texto.into(),
            accion,
            emocion,
            fuerza: Fuerza::Normal,
            de: None,
            titulo: String::new(),
            propone: None,
        }
    }
}

/// Lo que ya ha dicho, para no repetirse ni dar la lata.
#[derive(Debug, Default)]
pub struct Memoria {
    /// Las que ya estaban enteras, y las que ya se sabía que traían algo malo.
    enteras: Option<HashSet<String>>,
    malas: HashSet<String>,
    /// El día y el rato del día en que saludó.
    saludo: Option<(String, usize)>,
    continuada: HashSet<String>,
    /// Desde cuándo consta que baja cada una: no es lo mismo la que tarda un minuto que la que llevaba días.
    empezo: HashMap<String, i64>,
    /// Por qué cuarto iba cada una cuando la nombró.
    cuartos: HashMap<String, u8>,
    lleno: bool,
    /// Lo que lleva callada, lo que falta para volver a mirar, y las veces que ha hablado por hablar.
    callada: f32,
    mira: f32,
    charlas: i32,
}

/// Cada cuánto mira si ha pasado algo: recorrer las descargas cuesta.
const MIRA: f32 = 4.0;
/// Segundos callada antes de saludar, y antes de hablar por hablar la primera vez. Después, el doble cada vez.
const SALUDA: f32 = 1.2;
const CHARLA: f32 = 26.0;
const MEDIA_HORA: f32 = 1_800.0;
/// Con menos sitio que esto, avisa.
const LLENO: u64 = 8 << 30;
/// Lo que tarda poco no necesita ánimos.
const LARGA: u64 = 180;

/// La clase de lo que se dejó a medias.
const A_MEDIAS: &str = "a-medias";

/// Un título que cabe en lo que dice.
pub fn corto(titulo: &str) -> String {
    const CABE: usize = 30;
    if titulo.chars().count() <= CABE {
        return titulo.to_owned();
    }
    let trozo: String = titulo.chars().take(CABE).collect();
    let hasta = trozo.rfind(' ').filter(|i| *i > 10).unwrap_or(trozo.len());
    format!(
        "{}…",
        trozo[..hasta].trim_end_matches([' ', '-', '·', ',', ':', '('])
    )
}

pub fn poner(plantilla: &str, titulo: &str, por_ciento: u8) -> String {
    undaload_idioma::rotulo(plantilla)
        .replace("{t}", titulo)
        .replace("{p}", &por_ciento.to_string())
}

/// El rato del día: de madrugada, por la mañana, a mediodía, por la tarde y de noche.
fn rato(hora: u32) -> usize {
    match hora {
        0..=5 => 0,
        6..=12 => 1,
        13..=15 => 2,
        16..=20 => 3,
        _ => 4,
    }
}

/// El día, y el rato del día.
fn que_rato(ahora: i64) -> (String, usize) {
    let (dia, hora) = formato::dia_y_hora(ahora);
    let hora = hora.split(':').next().and_then(|h| h.parse().ok());
    (dia, rato(hora.unwrap_or(12)))
}

/// Lo que pega decir justo hoy, si hay algo. Lo que hace menos que ha pasado, delante.
fn del_momento(s: &State, ahora: i64, rato: usize, veces: u32) -> Option<&'static [&'static str]> {
    /// El 1 de enero de 1970 fue jueves.
    const LUNES: i64 = 4;
    if veces >= 3 {
        return Some(&dichos::OTRA_VEZ);
    }
    if crate::celebra::visto_ayer(s) {
        return Some(&dichos::DESPUES_DE_FIESTA);
    }
    let de_la_semana = (formato::dia_de_aqui(ahora).0 - LUNES).rem_euclid(7);
    match (de_la_semana, rato) {
        (0, 1) => Some(&dichos::LUNES),
        (4, 3) => Some(&dichos::VIERNES),
        (6, 4) => Some(&dichos::DOMINGO),
        _ => None,
    }
}

/// Lo que es muy de España se dice de otra manera en los demás sitios.
fn de_su_tierra(frase: &'static str, en_espana: bool) -> &'static str {
    dichos::DE_AQUI
        .iter()
        .find(|(aqui, _)| *aqui == frase && !en_espana)
        .map_or(frase, |(_, fuera)| fuera)
}

/// Ni lo de adultos ni lo que se pidió en privado.
fn se_nombra(s: &State, f: &Fila) -> bool {
    !crate::candado::es_de_adultos(s, f) && !crate::fuera::se_pidio_en_privado(s, &f.id)
}

impl Memoria {
    /// Ha pasado algo con ella: vuelve a contar desde cero.
    pub fn callar(&mut self) {
        self.callada = 0.0;
    }

    /// Descansa de lo que acaba de decir: el rato cuenta, pero no se le ocurre nada.
    pub fn descansar(&mut self, dt: f32) {
        self.callada += dt;
    }

    /// Ya ha saludado de otra manera.
    pub fn ya_saluda(&mut self, ahora: i64) {
        self.saludo = Some(que_rato(ahora));
    }

    /// Lo que ha llegado desde la última vez que miró, si son varias y no hay ninguna mala: se cuentan juntas, y ya no
    /// se dicen una a una.
    pub fn de_golpe(&mut self, s: &State) -> Option<usize> {
        let antes = self.enteras.as_ref()?;
        let filas = s.filas_hechas();
        let mala =
            |f: &Fila| crate::reproduccion::con_malware(s, &f.id) && !self.malas.contains(&f.id);
        if s.preferencias.privada || filas.iter().any(mala) {
            return None;
        }
        let cuantas = filas
            .iter()
            .filter(|f| f.terminada() && !antes.contains(&f.id) && se_nombra(s, f))
            .count();
        if cuantas < 2 {
            return None;
        }
        let enteras = filas.iter().filter(|f| f.terminada());
        self.enteras = Some(enteras.map(|f| f.id.clone()).collect());
        Some(cuantas)
    }

    /// Pasan `dt` segundos sin que pase nada. Devuelve lo que se le ocurre, si toca. `elige` da un número menor que el
    /// que se le pasa.
    pub fn pensar(
        &mut self,
        s: &State,
        dt: f32,
        ahora: i64,
        costumbres: &mut Costumbres,
        elige: &mut dyn FnMut(usize) -> usize,
    ) -> Option<Ocurrencia> {
        self.callada += dt;
        self.mira -= dt;
        if self.mira > 0.0 {
            return None;
        }
        self.mira = MIRA.min(SALUDA.max(0.4));
        let hallada = self
            .de_las_descargas(s, ahora, costumbres, elige)
            .or_else(|| self.saludar(s, ahora, costumbres, elige))
            .or_else(|| self.del_disco(s, ahora, costumbres, elige))
            .or_else(|| self.por_hablar(s, ahora, costumbres, elige));
        self.mira = MIRA;
        if hallada.is_some() {
            self.callada = 0.0;
        }
        hallada
    }

    fn de_las_descargas(
        &mut self,
        s: &State,
        ahora: i64,
        costumbres: &mut Costumbres,
        elige: &mut dyn FnMut(usize) -> usize,
    ) -> Option<Ocurrencia> {
        let filas = s.filas_hechas();
        let enteras: HashSet<String> = filas
            .iter()
            .filter(|f| f.terminada())
            .map(|f| f.id.clone())
            .collect();
        let malas: HashSet<String> = filas
            .iter()
            .filter(|f| crate::reproduccion::con_malware(s, &f.id))
            .map(|f| f.id.clone())
            .collect();
        // Lo que ya estaba al abrir no es noticia.
        let Some(antes) = self.enteras.replace(enteras.clone()) else {
            self.malas = malas;
            return None;
        };
        self.empezo
            .retain(|id, _| filas.iter().any(|f| f.id == *id));
        for f in filas.iter().filter(|f| !f.terminada()) {
            self.empezo.entry(f.id.clone()).or_insert(ahora);
        }
        let nueva_mala = malas.iter().any(|id| !self.malas.contains(id));
        self.malas = malas;
        if nueva_mala {
            return Some(Ocurrencia::nueva(
                costumbres.una(&dichos::APARTADO, ahora, elige),
                Emocion::Guardia,
                Some(Accion::Descargas),
            ));
        }
        if s.preferencias.privada {
            return None;
        }
        let se_nombra = |f: &&Fila| se_nombra(s, f);
        if let Some(f) = filas
            .iter()
            .filter(|f| enteras.contains(&f.id) && !antes.contains(&f.id))
            .find(se_nombra)
        {
            let titulo = f.titulo();
            // La primera de todas se merece otra cosa. A quien ya tenía descargas no se le cuenta.
            let primera = antes.is_empty() && enteras.len() == 1 && s.momentos.estrena();
            let frases: &[&str] = if primera {
                &dichos::PRIMERA
            } else {
                &dichos::LLEGADA
            };
            let emocion = match siente::de_texto(&titulo) {
                _ if primera => Emocion::Fiesta,
                suya => suya.unwrap_or(Emocion::Contenta),
            };
            let fuerza = if primera {
                Fuerza::Mucho
            } else {
                self.cuanto_costo(f, ahora)
            };
            let titulo = corto(&titulo);
            return Some(Ocurrencia {
                fuerza,
                de: Some("acaba de llegar la descarga {t}"),
                titulo: titulo.clone(),
                ..Ocurrencia::nueva(
                    poner(costumbres.una(frases, ahora, elige), &titulo, 100),
                    emocion,
                    Some(Accion::Ver(f.id.clone(), titulo)),
                )
            });
        }
        if self.callada < CHARLA {
            return None;
        }
        let f = filas
            .iter()
            .filter(|f| {
                let cuarto = (f.progreso / 25.0) as u8;
                f.velocidad.is_some_and(|v| v > 0)
                    && f.restante.is_some_and(|r| r > LARGA)
                    && cuarto > 0
                    && self.cuartos.get(&f.id).is_none_or(|c| *c < cuarto)
            })
            .find(se_nombra)?;
        self.cuartos.insert(f.id.clone(), (f.progreso / 25.0) as u8);
        let titulo = corto(&f.titulo());
        Some(Ocurrencia::nueva(
            poner(
                costumbres.una(&dichos::LARGA, ahora, elige),
                &titulo,
                f.progreso as u8,
            ),
            Emocion::Animo,
            Some(Accion::Ver(f.id.clone(), titulo)),
        ))
    }

    /// Lo que se merece por lo que ha tardado o por lo que pesa.
    fn cuanto_costo(&self, f: &Fila, ahora: i64) -> Fuerza {
        const PESADA: u64 = 30_000_000_000;
        const UN_DIA: i64 = 86_400;
        let tardo = self.empezo.get(&f.id).map(|desde| ahora - desde);
        if tardo.is_some_and(|t| t >= UN_DIA) || f.tamano.is_some_and(|t| t >= PESADA) {
            Fuerza::Mucho
        } else if tardo.is_some_and(|t| t < LARGA as i64) {
            Fuerza::Apenas
        } else {
            Fuerza::Normal
        }
    }

    /// Si hoy ya ha celebrado algo se acuerda, y no lo repite.
    fn saludar(
        &mut self,
        s: &State,
        ahora: i64,
        costumbres: &mut Costumbres,
        elige: &mut dyn FnMut(usize) -> usize,
    ) -> Option<Ocurrencia> {
        let (dia, rato) = que_rato(ahora);
        let este = (dia.clone(), rato);
        if self.callada < SALUDA || self.saludo.as_ref() == Some(&este) {
            return None;
        }
        let otro_dia = self
            .saludo
            .replace(este)
            .is_none_or(|(antes, _)| antes != dia);
        let callada = crate::celebra::se_calla_hoy(s);
        let numero = formato::dia_de_aqui(ahora).0;
        let fiesta = crate::celebra::fiesta(s, numero)
            .filter(|_| otro_dia)
            .and_then(|hoy| dichos::FIESTAS.iter().find(|(cual, ..)| *cual == hoy));
        let otra_vez = matches!(crate::celebra::visto_hoy(s), Some(Dia::Festejo { .. }))
            .then_some(Accion::Festejo);
        if otro_dia && !callada && crate::celebra::es_su_cumple(s, numero) {
            return Some(Ocurrencia {
                fuerza: Fuerza::Mucho,
                ..Ocurrencia::nueva(dichos::CUMPLE, Emocion::Tarta, otra_vez)
            });
        }
        match crate::celebra::visto_hoy(s) {
            Some(Dia::AnoNuevo(_)) if otro_dia => {
                let frase = costumbres.una(&dichos::TRAS_LOS_FUEGOS, ahora, elige);
                let idea = Some(Accion::Fuegos);
                return Some(Ocurrencia::nueva(frase, Emocion::Fiesta, idea));
            }
            None if crate::celebra::se_ofrece_hoy(s) => {
                let idea = Some(Accion::Reyes);
                return Some(Ocurrencia::nueva(dichos::REYES, Emocion::Navidad, idea));
            }
            _ => {}
        }
        Some(match fiesta {
            Some((_, texto, emocion)) => Ocurrencia::nueva(*texto, *emocion, otra_vez),
            None => {
                // Un día de luto se saluda sin bromas.
                let del_dia = (!callada)
                    .then(|| del_momento(s, ahora, rato, costumbres.veces_hoy()))
                    .flatten()
                    .and_then(|frases| costumbres.una_nueva(frases, ahora, elige));
                let emocion = if rato == 0 {
                    Emocion::Complice
                } else {
                    Emocion::Saludo
                };
                Ocurrencia {
                    de: Some(dichos::COMO_ESTA_EL_DIA[rato]),
                    ..Ocurrencia::nueva(
                        de_su_tierra(
                            del_dia.unwrap_or_else(|| {
                                let frases = dichos::BUENAS[rato];
                                let hay = if callada { &frases[..1] } else { frases };
                                costumbres.una(hay, ahora, elige)
                            }),
                            crate::celebra::en_espana(s),
                        ),
                        emocion,
                        None,
                    )
                }
            }
        })
    }

    fn del_disco(
        &mut self,
        s: &State,
        ahora: i64,
        costumbres: &mut Costumbres,
        elige: &mut dyn FnMut(usize) -> usize,
    ) -> Option<Ocurrencia> {
        let lleno = s.disco.is_some_and(|(libre, _)| libre < LLENO);
        if !lleno {
            self.lleno = false;
            return None;
        }
        if self.lleno || self.callada < CHARLA * 0.5 {
            return None;
        }
        self.lleno = true;
        Some(Ocurrencia::nueva(
            costumbres.una(&dichos::LLENO, ahora, elige),
            Emocion::Sorpresa,
            Some(Accion::HacerSitio),
        ))
    }

    /// Lo que se dejó a medias, algo de lo suyo que le puede venir bien, o una idea. Cada vez espera más.
    fn por_hablar(
        &mut self,
        s: &State,
        ahora: i64,
        costumbres: &mut Costumbres,
        elige: &mut dyn FnMut(usize) -> usize,
    ) -> Option<Ocurrencia> {
        let espera = match (s.preferencias.habla, self.charlas) {
            (Habla::Nada, _) => return None,
            (Habla::Mucho, n) => CHARLA * 2.0_f32.powi(n.min(5)),
            // Dos veces en la primera hora, y cada vez menos.
            (Habla::LoJusto, 0) => CHARLA,
            (Habla::LoJusto, n) => MEDIA_HORA * 2.0_f32.powi((n - 1).min(4)),
        };
        if crate::celebra::se_calla_hoy(s) || self.callada < espera {
            return None;
        }
        self.charlas += 1;
        let a_medias = (!s.preferencias.privada)
            .then(|| {
                crate::continuar::a_la_vista(s)
                    .into_iter()
                    .find(|t| {
                        !t.adulta
                            && matches!(t.que, crate::continuar::Que::AMedias { .. })
                            && t.sitio.is_some()
                            && !self.continuada.contains(&t.obra)
                            && costumbres.puede_proponer(A_MEDIAS, &t.obra, ahora)
                    })
                    .cloned()
            })
            .flatten();
        if let Some(t) = a_medias {
            self.continuada.insert(t.obra.clone());
            let titulo = corto(&t.titulo);
            return Some(Ocurrencia {
                propone: Some((A_MEDIAS.to_owned(), t.obra.clone())),
                de: Some("la persona se dejó {t} a medias"),
                titulo: titulo.clone(),
                ..Ocurrencia::nueva(
                    poner(costumbres.una(&dichos::A_MEDIAS, ahora, elige), &titulo, 0),
                    siente::de_texto(&t.titulo).unwrap_or(Emocion::Cine),
                    Some(Accion::Continuar(t.obra, titulo)),
                )
            });
        }
        // De cada tres veces, una es una idea nueva aunque quede algo suyo que decir.
        if self.charlas % 3 != 0
            && let Some(o) = ocurrencias::una(s, ahora, self.charlas as usize, costumbres, elige)
        {
            return Some(o);
        }
        let (dice, idea, emocion) =
            dichos::IDEAS[costumbres.elegir(&dichos::IDEAS.map(|(dice, ..)| dice), ahora, elige)];
        let idea = undaload_idioma::texto(idea).to_owned();
        Some(Ocurrencia::nueva(
            dice,
            emocion,
            Some(Accion::Escribir(idea)),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 25 de diciembre de 2026, a mediodía de aquí: el día no cambia con el huso.
    const NAVIDAD: i64 = 1_798_200_000;
    const UN_DIA_CUALQUIERA: i64 = NAVIDAD - 40 * 86_400;

    fn piensa(m: &mut Memoria, s: &State, segundos: f32, ahora: i64) -> Vec<Ocurrencia> {
        let mut dichas = vec![];
        for _ in 0..(segundos / 0.25) as usize {
            dichas.extend(m.pensar(s, 0.25, ahora, &mut Costumbres::default(), &mut |_| 0));
        }
        dichas
    }

    fn con_una(titulo: &str, progreso: f64) -> State {
        State {
            transferencias: vec![crate::escenas::bajada("una", titulo, progreso)],
            ..State::default()
        }
    }

    #[test]
    fn saluda_una_vez_y_en_navidad_felicita() {
        let (mut m, s) = (Memoria::default(), State::default());
        let dichas = piensa(&mut m, &s, 20.0, NAVIDAD);
        assert_eq!(dichas.len(), 1, "{dichas:?}");
        assert_eq!(dichas[0].texto, "¡Feliz Navidad!");
        let mut m = Memoria::default();
        let dichas = piensa(&mut m, &s, 20.0, UN_DIA_CUALQUIERA);
        assert!(
            dichos::BUENAS
                .iter()
                .any(|b| b.contains(&dichas[0].texto.as_str()))
        );
    }

    #[test]
    fn cada_vez_espera_mas_para_hablar_por_hablar() {
        let (mut m, s) = (Memoria::default(), State::default());
        let en_diez_minutos = piensa(&mut m, &s, 600.0, UN_DIA_CUALQUIERA);
        let ideas = en_diez_minutos
            .iter()
            .filter(|o| matches!(o.accion, Some(Accion::Escribir(_))))
            .count();
        assert_eq!(ideas, 1);
        let (mut m, mut s) = (Memoria::default(), State::default());
        let en_una_hora = piensa(&mut m, &s, 3_600.0, UN_DIA_CUALQUIERA).len();
        assert_eq!(en_una_hora, 3, "el saludo y dos");
        s.preferencias.habla = Habla::Mucho;
        let mut m = Memoria::default();
        let ideas = piensa(&mut m, &s, 600.0, UN_DIA_CUALQUIERA).len() - 1;
        assert!((3..=5).contains(&ideas), "{ideas}");
        s.preferencias.habla = Habla::Nada;
        let mut m = Memoria::default();
        let dichas = piensa(&mut m, &s, 3_600.0, UN_DIA_CUALQUIERA);
        assert!(dichas.len() <= 1, "{dichas:?}");
    }

    #[test]
    fn cuenta_lo_que_acaba_de_llegar_y_no_lo_que_ya_estaba() {
        let mut m = Memoria::default();
        let s = con_una("Metrópolis (1927)", 40.0);
        piensa(&mut m, &s, 8.0, UN_DIA_CUALQUIERA);
        let s = con_una("Metrópolis (1927)", 100.0);
        let dichas = piensa(&mut m, &s, 8.0, UN_DIA_CUALQUIERA);
        assert_eq!(dichas.len(), 1, "{dichas:?}");
        assert!(
            dichas[0].texto.contains("Metrópolis"),
            "{}",
            dichas[0].texto
        );
        assert!(matches!(dichas[0].accion, Some(Accion::Ver(..))));
        let mut otra = Memoria::default();
        let dichas = piensa(&mut otra, &s, 8.0, UN_DIA_CUALQUIERA);
        assert!(dichas.iter().all(|o| !o.texto.contains("Metrópolis")));
    }

    #[test]
    fn de_lo_de_adultos_y_en_privado_no_dice_nada() {
        for (titulo, privada) in [
            ("Hardcore Porn Compilation XXX", false),
            ("Metrópolis (1927)", true),
        ] {
            let mut m = Memoria::default();
            piensa(&mut m, &con_una(titulo, 40.0), 8.0, UN_DIA_CUALQUIERA);
            let mut s = con_una(titulo, 100.0);
            s.preferencias.privada = privada;
            let dichas = piensa(&mut m, &s, 60.0, UN_DIA_CUALQUIERA);
            assert!(
                dichas
                    .iter()
                    .all(|o| !matches!(o.accion, Some(Accion::Ver(..)))),
                "{titulo}: {dichas:?}"
            );
        }
    }

    #[test]
    fn un_titulo_largo_se_corta_por_una_palabra() {
        assert_eq!(corto("Sintel"), "Sintel");
        assert_eq!(
            corto("El maquinista de la General - edición restaurada"),
            "El maquinista de la General…"
        );
    }
}
