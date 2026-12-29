//! «¿Qué veo hoy?»: tres cosas como mucho de las que la persona ya tiene, con su porqué y listas para verlas.
//!
//! Elegir cansa más que ver: una lista larga no ayuda. Salen de lo que dejó a medias, de lo que le ha gustado y del rato que
//! tiene, y de nada que no conste. Lo de adultos y lo que pidió en privado no se propone.

use std::collections::{HashMap, HashSet};

use rune::Tx;

use crate::biblioteca::{self, Clase, Ficha};
use crate::continuar::{self, Como, Que, Tarjeta};
use crate::descarga::Acceso;
use crate::formato;
use crate::state::{Dialogo, State};

/// Las que se enseñan de una vez.
const CUANTAS: usize = 3;
const MINUTO: u64 = 60;
const DIA: i64 = 86_400;
/// Desde estos días sin abrirla se dice cuándo llegó.
const OLVIDADA: i64 = 30;
/// Con estas estrellas ha gustado; con estas, no.
const GUSTA: u8 = 4;
const NO_GUSTA: u8 = 2;

/// El rato que hay.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rato {
    #[default]
    DaIgual,
    Media,
    Una,
    Dos,
}

impl Rato {
    pub const TODOS: [Self; 4] = [Self::DaIgual, Self::Media, Self::Una, Self::Dos];

    pub fn nombre(self) -> &'static str {
        match self {
            Self::DaIgual => t!("Da igual"),
            Self::Media => t!("Media hora"),
            Self::Una => t!("Una hora"),
            Self::Dos => t!("Dos horas"),
        }
    }

    /// Hasta cuántos segundos: nadie se levanta porque falten cinco minutos.
    fn tope(self) -> Option<u64> {
        Some(
            MINUTO
                * match self {
                    Self::DaIgual => return None,
                    Self::Media => 35,
                    Self::Una => 70,
                    Self::Dos => 135,
                },
        )
    }

    /// Sin saber lo que dura, no se promete que quepa.
    fn da_para(self, dura: Option<u64>) -> bool {
        self.tope()
            .is_none_or(|tope| dura.is_some_and(|d| d <= tope))
    }
}

/// Con qué se abre.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum De {
    /// Algo que se puede seguir, por su obra.
    Seguir(String),
    /// Algo de la Biblioteca.
    Suya(i64),
}

/// Una propuesta.
#[derive(Clone, Debug, PartialEq)]
pub struct Propuesta {
    pub de: De,
    pub titulo: String,
    pub por_que: String,
    /// Lo que está de su parte.
    puntos: i32,
    clase: Suerte,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Suerte {
    Empezada,
    Pelicula,
    Serie,
}

/// El cuadro abierto.
#[derive(Clone, Debug, Default)]
pub struct Hoy {
    pub rato: Rato,
    /// Las que se ven.
    pub hay: Vec<Propuesta>,
    /// Las que ya se han visto en él y no se repiten.
    ya: HashSet<De>,
    /// Quedan más que enseñar.
    pub hay_mas: bool,
}

/// ¿Se pidió en privado lo que trajo este archivo?
pub(crate) fn en_privado(s: &State, f: &Ficha) -> bool {
    let suya = f.e.descarga.as_deref();
    suya.is_some_and(|d| crate::fuera::se_pidio_en_privado(s, d))
}

/// Lo de la Biblioteca que se puede nombrar y abrir ahora mismo.
pub(crate) fn a_mano<'a>(s: &'a State) -> impl Iterator<Item = &'a Ficha> {
    let filas = biblioteca::filas_por_id(s);
    let suyas = s.biblioteca.fichas.iter().map(AsRef::as_ref);
    suyas.filter(move |f: &&'a Ficha| {
        let e = &f.e;
        e.tirado == 0
            && !e.falta
            && !e.en_nube
            && !f.adulta
            && !en_privado(s, f)
            && biblioteca::acceso(s, biblioteca::fila_de(&filas, e), e) == Acceso::Libre
    })
}

pub(crate) fn titulo(f: &Ficha) -> &str {
    f.obra.as_ref().map_or(&f.l.titulo, |o| &o.titulo)
}

/// ¿Hay algo entre lo que elegir?
pub(crate) fn se_ofrece(s: &State) -> bool {
    let de_ver = |f: &Ficha| matches!(f.l.clase, Clase::Peliculas | Clase::Series);
    !s.continuar.tarjetas.is_empty() || s.biblioteca.fichas.iter().any(|f| de_ver(f))
}

pub fn abrir(s: &mut State) {
    continuar::poner_al_dia(s);
    let mut h = Hoy::default();
    buscar(s, &mut h);
    s.abrir(Dialogo::Hoy(h));
}

fn cambiar(s: &mut State, cambio: impl FnOnce(&mut Hoy)) {
    let Some(Dialogo::Hoy(mut h)) = s.dialogo.take() else {
        return;
    };
    cambio(&mut h);
    buscar(s, &mut h);
    s.dialogo = Some(Dialogo::Hoy(h));
}

/// Se dice cuánto rato hay. Con otro, vuelven a valer las de antes.
pub fn con_rato(s: &mut State, rato: Rato) {
    cambiar(s, |h| {
        h.rato = rato;
        h.ya.clear();
    });
}

/// Ninguna convence.
pub fn otras(s: &mut State) {
    cambiar(s, |h| h.ya.extend(h.hay.drain(..).map(|p| p.de)));
}

/// Se ve esa.
pub fn ver(s: &mut State, de: &De, tx: &mut Tx) {
    s.dialogo = None;
    match de {
        De::Seguir(obra) => continuar::abrir(s, obra),
        De::Suya(id) => biblioteca::acciones::abrir(s, &[*id], tx),
    }
}

fn buscar(s: &State, h: &mut Hoy) {
    let mut todas = candidatas(s, h.rato, crate::consultor::ahora());
    todas.retain(|p| !h.ya.contains(&p.de));
    (h.hay, h.hay_mas) = elegir(todas);
}

/// Las mejores, y que no sean todas de lo mismo: de cada clase entra primero la suya.
fn elegir(mut todas: Vec<Propuesta>) -> (Vec<Propuesta>, bool) {
    todas.sort_by(|a, b| {
        b.puntos
            .cmp(&a.puntos)
            .then_with(|| a.titulo.cmp(&b.titulo))
    });
    let mut salen: Vec<usize> = Vec::new();
    for clase in [Suerte::Empezada, Suerte::Pelicula, Suerte::Serie] {
        salen.extend(todas.iter().position(|p| p.clase == clase));
    }
    let resto = (0..todas.len()).filter(|i| !salen.contains(i));
    let resto: Vec<usize> = resto.take(CUANTAS - salen.len()).collect();
    salen.extend(resto);
    salen.sort_unstable();
    let hay_mas = todas.len() > salen.len();
    let hay = salen.into_iter().map(|i| todas[i].clone()).collect();
    (hay, hay_mas)
}

fn candidatas(s: &State, rato: Rato, ahora: i64) -> Vec<Propuesta> {
    let gustos = Gustos::de(s);
    let mut hay = empezadas(s, rato);
    hay.extend(sin_ver(s, rato, ahora, &gustos));
    hay
}

/// Lo que se dejó a medias, y el capítulo que toca.
fn empezadas(s: &State, rato: Rato) -> Vec<Propuesta> {
    let a_punto = |t: &&Tarjeta| {
        let suya = t.sitio.as_ref().map(|x| x.id.as_str());
        !t.adulta
            && !t.de_audio
            && matches!(t.como, Como::Lista | Como::Abriendo)
            && suya.is_some_and(|id| !crate::fuera::se_pidio_en_privado(s, id))
    };
    let una = |t: &Tarjeta| {
        let (queda, puntos) = match t.que {
            Que::AMedias { segundo, duracion } => {
                let queda = duracion.map(|d| (d - segundo).max(0.0) as u64);
                (queda, 100 + (t.visto().unwrap_or_default() * 20.0) as i32)
            }
            Que::Siguiente { salta } => (dura_un_capitulo(s, t), if salta { 60 } else { 90 }),
            Que::Primero => (dura_un_capitulo(s, t), 55),
            Que::PorBajar(_) => return None,
        };
        if !rato.da_para(queda) {
            return None;
        }
        let mut partes: Vec<String> = t.capitulo.iter().cloned().collect();
        partes.push(t.frase());
        // Cuánto queda ya lo dice la de lo dejado a medias.
        if !matches!(t.que, Que::AMedias { .. }) {
            partes.extend(queda.map(formato::duracion));
        }
        Some(Propuesta {
            de: De::Seguir(t.obra.clone()),
            titulo: t.titulo.clone(),
            por_que: partes.join(" · "),
            puntos,
            clase: Suerte::Empezada,
        })
    };
    let tarjetas = s.continuar.tarjetas.iter();
    tarjetas.filter(a_punto).filter_map(una).collect()
}

/// Lo que suele durar un capítulo de esa serie, según su ficha.
fn dura_un_capitulo(s: &State, t: &Tarjeta) -> Option<u64> {
    let clave = s.biblioteca.clave_de_serie(&t.titulo)?;
    let minutos = s.biblioteca.saber.detalle(&clave)?.minutos?;
    Some(u64::from(minutos) * MINUTO)
}

/// Las películas que no se han abierto y las series que no se han empezado.
fn sin_ver(s: &State, rato: Rato, ahora: i64, gustos: &Gustos) -> Vec<Propuesta> {
    let mut obras: HashMap<&str, Vec<&Ficha>> = HashMap::new();
    for f in a_mano(s).filter(|f| matches!(f.l.clase, Clase::Peliculas | Clase::Series)) {
        let clave = f.obra.as_ref().map_or(f.l.titulo.as_str(), |o| &o.clave);
        obras.entry(clave).or_default().push(f);
    }
    let una = |suyas: Vec<&Ficha>| {
        // Empezada por algún sitio, ya sale entre las que se siguen, o es que se ha visto.
        if suyas.iter().any(|f| biblioteca::avance(s, f).is_some()) {
            return None;
        }
        // De una película, cualquiera de sus copias; de una serie, por el principio.
        let puesto = |f: &&&Ficha| {
            let parte = f.parte.as_ref();
            parte.map(|p| (p.temporada.is_none_or(|t| t == 0), p.temporada, p.desde))
        };
        let f = *suyas.iter().min_by_key(puesto)?;
        let detalle = f
            .obra
            .as_ref()
            .and_then(|o| s.biblioteca.saber.detalle(&o.clave));
        let dura = biblioteca::dura(s, f).or_else(|| Some(u64::from(detalle?.minutos?) * MINUTO));
        if !rato.da_para(dura) {
            return None;
        }
        let serie = f.l.clase == Clase::Series;
        let generos = detalle.map_or(&[][..], |d| &d.generos);
        let (mut puntos, gusta) = gustos.frente_a(generos);
        puntos += if serie { 35 } else { 40 };
        let dias = (ahora - f.e.anadido) / DIA;
        if f.e.favorito {
            puntos += 15;
        }
        if dias < 14 {
            puntos += 8;
        }
        let mut partes = Vec::new();
        if serie {
            partes.push(t!("Sin empezar").to_owned());
        }
        partes.extend(dura.map(formato::duracion));
        partes.extend(match gusta {
            Some(por) => Some(por),
            None if f.e.favorito => Some(t!("Es de tus favoritas").to_owned()),
            None if dias >= OLVIDADA => {
                Some(tf!("La tienes desde el {}", formato::fecha(f.e.anadido)))
            }
            None if serie => None,
            None => Some(t!("Sin ver").to_owned()),
        });
        Some(Propuesta {
            de: De::Suya(f.e.id),
            titulo: titulo(f).to_owned(),
            por_que: partes.join(" · "),
            puntos,
            clase: if serie {
                Suerte::Serie
            } else {
                Suerte::Pelicula
            },
        })
    };
    obras.into_values().filter_map(una).collect()
}

/// Lo que le gusta a la persona, por género: lo que ha puntuado, lo que tiene en favoritos y lo que ha visto entero.
#[derive(Default)]
struct Gustos(HashMap<String, DeUnGenero>);

#[derive(Default)]
struct DeUnGenero {
    puntos: i32,
    /// Una suya que le gustó, para decir por qué se propone otra.
    como: Option<String>,
}

impl Gustos {
    fn de(s: &State) -> Self {
        let mut suyos = Self::default();
        let mut obras = HashSet::new();
        for f in a_mano(s) {
            let Some(o) = &f.obra else { continue };
            let Some(detalle) = s.biblioteca.saber.detalle(&o.clave) else {
                continue;
            };
            let estrellas = biblioteca::corregir::estrellas_de(s, f);
            let puntos = match estrellas {
                Some(GUSTA..) => 6,
                Some(..=NO_GUSTA) => -6,
                _ if f.e.favorito => 4,
                _ if biblioteca::avance(s, f).is_some_and(|a| a >= 1.0) => 2,
                _ => continue,
            };
            // Diez capítulos de una serie no son diez gustos.
            if !obras.insert(o.clave.as_str()) {
                continue;
            }
            for genero in &detalle.generos {
                let suyo = suyos.0.entry(formato::llano(genero)).or_default();
                suyo.puntos += puntos;
                if estrellas.is_some_and(|e| e >= GUSTA) {
                    suyo.como.get_or_insert_with(|| o.titulo.clone());
                }
            }
        }
        suyos
    }

    /// Cuánto pega con lo que le gusta, y cómo se dice.
    fn frente_a(&self, generos: &[String]) -> (i32, Option<String>) {
        let suyos = || {
            generos
                .iter()
                .filter_map(|g| Some((g, self.0.get(&formato::llano(g))?)))
        };
        let puntos: i32 = suyos().map(|(_, d)| d.puntos).sum();
        let mejor = suyos().max_by_key(|(_, d)| (d.como.is_some(), d.puntos));
        let dicho = mejor.filter(|(_, d)| d.puntos > 0).map(|(genero, d)| {
            let genero = formato::mayuscula(genero);
            match &d.como {
                Some(otra) => tf!("{genero}, como «{otra}», que te gustó"),
                None => tf!("{genero}, que ves a menudo"),
            }
        });
        (puntos.clamp(-30, 30), dicho)
    }
}

/// Lo mismo para Undine, que lo cuenta con sus palabras.
pub(crate) fn dichas(s: &mut State) -> String {
    continuar::poner_al_dia(s);
    let mut h = Hoy::default();
    buscar(s, &mut h);
    if h.hay.is_empty() {
        return "No tiene nada por ver: ni a medias ni sin abrir. Pregúntale qué le apetece y búscaselo."
            .to_owned();
    }
    let una = |p: &Propuesta| format!("- «{}»: {}.", p.titulo, p.por_que);
    let lista: Vec<String> = h.hay.iter().map(una).collect();
    format!(
        "Lo que mejor le viene de lo que ya tiene, lo primero delante:\n{}\nPropón una y di por qué; si quiere otra, la siguiente.",
        lista.join("\n")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn escena(nombre: &str) -> State {
        let mut s = State::default();
        let escena = crate::escenas::ESCENAS.iter().find(|e| e.0 == nombre);
        escena.expect("escena").1(&mut s);
        s
    }

    fn una(titulo: &str, puntos: i32, clase: Suerte) -> Propuesta {
        Propuesta {
            de: De::Seguir(titulo.into()),
            titulo: titulo.into(),
            por_que: String::new(),
            puntos,
            clase,
        }
    }

    #[test]
    fn son_tres_como_mucho_y_no_todas_de_lo_mismo() {
        let todas = vec![
            una("a", 110, Suerte::Empezada),
            una("b", 100, Suerte::Empezada),
            una("c", 90, Suerte::Empezada),
            una("d", 40, Suerte::Pelicula),
            una("e", 38, Suerte::Pelicula),
        ];
        let (hay, mas) = elegir(todas);
        let titulos: Vec<&str> = hay.iter().map(|p| p.titulo.as_str()).collect();
        assert_eq!(titulos, ["a", "b", "d"]);
        assert!(mas);
        let (hay, mas) = elegir(vec![una("a", 1, Suerte::Serie)]);
        assert!(hay.len() == 1 && !mas);
    }

    #[test]
    fn con_poco_rato_solo_lo_que_cabe_y_consta() {
        assert!(Rato::DaIgual.da_para(None) && Rato::Una.da_para(Some(68 * MINUTO)));
        assert!(!Rato::Media.da_para(Some(50 * MINUTO)));
        assert!(!Rato::Dos.da_para(None), "no se promete lo que no se sabe");
    }

    #[test]
    fn se_dice_por_que_y_lo_que_no_gusto_resta() {
        let mut g = Gustos::default();
        g.0.insert(
            "terror".into(),
            DeUnGenero {
                puntos: 6,
                como: Some("Nosferatu".into()),
            },
        );
        g.0.insert(
            "comedia".into(),
            DeUnGenero {
                puntos: -6,
                como: None,
            },
        );
        let (puntos, dicho) = g.frente_a(&["Terror".into(), "Cine mudo".into()]);
        assert_eq!(puntos, 6);
        assert_eq!(
            dicho.as_deref(),
            Some("Terror, como «Nosferatu», que te gustó")
        );
        assert_eq!(g.frente_a(&["Comedia".into()]), (-6, None));
    }

    /// «Otras» no repite, y al acabarse se dice.
    #[test]
    fn otras_no_repite_ninguna() {
        let mut s = escena("biblioteca-rejilla");
        abrir(&mut s);
        let mut vistas = HashSet::new();
        for _ in 0..50 {
            let Some(Dialogo::Hoy(h)) = &s.dialogo else {
                panic!("se ha cerrado");
            };
            assert!(h.hay.len() <= CUANTAS);
            for p in &h.hay {
                assert!(vistas.insert(p.de.clone()), "{} otra vez", p.titulo);
                assert!(!p.por_que.is_empty());
            }
            if !h.hay_mas {
                break;
            }
            otras(&mut s);
        }
        assert!(!vistas.is_empty());
    }
}
