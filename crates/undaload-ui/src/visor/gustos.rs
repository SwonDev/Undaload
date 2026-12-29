//! Cómo le gusta leer a la persona, serie a serie, y lo que ha marcado. Va en su propio archivo,
//! `lectura.json`: un manga se lee al revés y un webtoon de arriba abajo, y no hay que decirlo dos veces.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use undaload_engines::guardado;
use undaload_engines::taller::Sentido;

use crate::state::State;

/// Series y obras de las que se recuerda algo.
const MUCHAS: usize = 2_000;

/// Cómo se reparten las páginas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Modo {
    /// De una en una.
    #[default]
    Una,
    /// De dos en dos, como el libro abierto.
    Doble,
    /// Una detrás de otra, sin cortes.
    Tira,
    /// De viñeta en viñeta.
    Vineta,
}

impl Modo {
    pub const TODOS: [Self; 4] = [Self::Una, Self::Doble, Self::Tira, Self::Vineta];

    pub fn nombre(self) -> &'static str {
        match self {
            Self::Una => t!("1 página"),
            Self::Doble => t!("Doble"),
            Self::Tira => t!("Tira"),
            Self::Vineta => t!("Viñeta"),
        }
    }
}

/// A qué se ajusta una página.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ajuste {
    /// Se ve entera.
    #[default]
    Entera,
    /// Llena de lado a lado.
    Ancho,
    /// Llena de arriba abajo.
    Alto,
}

impl Ajuste {
    pub const TODOS: [Self; 3] = [Self::Entera, Self::Ancho, Self::Alto];

    pub fn nombre(self) -> &'static str {
        match self {
            Self::Entera => t!("Entera"),
            Self::Ancho => t!("A lo ancho"),
            Self::Alto => t!("A lo alto"),
        }
    }
}

/// Cómo se ve el papel. Todo a cero es como está hecho.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Luz {
    /// De -1 a 1.
    pub brillo: f32,
    pub contraste: f32,
    /// Más frío o más cálido.
    pub tono: f32,
    /// Papel oscuro y tinta clara.
    pub noche: bool,
    /// Menos, junta los puntos de la trama; más, perfila la línea.
    pub nitidez: f32,
    /// El papel amarillento o gris de un escaneo se ve blanco.
    pub limpio: bool,
}

/// Cómo se lee una serie.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Gustos {
    pub modo: Modo,
    /// Nada mientras no lo elija la persona: entonces manda la ficha del cómic.
    pub sentido: Option<Sentido>,
    pub ajuste: Ajuste,
    /// Quitar los márgenes.
    pub sin_margenes: bool,
    /// La portada va emparejada, y no sola.
    pub portada_en_pareja: bool,
    /// Cuartos de vuelta.
    pub giro: u8,
    pub luz: Luz,
}

/// Lo que va al disco.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Guardado {
    /// Lo último que se eligió: con ello empieza una serie nueva.
    de_serie: Gustos,
    series: BTreeMap<String, Gustos>,
    /// Páginas marcadas de cada obra, por su clave.
    marcadores: BTreeMap<String, Vec<u32>>,
}

/// Todo lo que se recuerda. Se lee la primera vez que se abre un cómic.
#[derive(Debug, Default)]
pub struct Recuerdo {
    hay: Guardado,
    ruta: Option<PathBuf>,
}

impl Recuerdo {
    pub(super) fn leer(s: &State) -> Self {
        let ruta = s.entorno.junto_a_ajustes("lectura.json");
        let hay = ruta
            .as_deref()
            .and_then(|r| guardado::leer(r, |datos| serde_json::from_slice(datos).ok()))
            .unwrap_or_default();
        Self { hay, ruta }
    }

    pub fn de(&self, serie: &str) -> Gustos {
        let suyos = self.hay.series.get(serie);
        suyos.copied().unwrap_or(Gustos {
            // Estos son de aquella serie, no de cómo le gusta leer.
            sentido: None,
            giro: 0,
            sin_margenes: false,
            ..self.hay.de_serie
        })
    }

    pub fn marcadores(&self, clave: &str) -> &[u32] {
        self.hay.marcadores.get(clave).map_or(&[], Vec::as_slice)
    }

    pub(super) fn poner(&mut self, s: &State, serie: &str, gustos: Gustos) {
        if self.hay.series.get(serie) == Some(&gustos) {
            return;
        }
        podar(&mut self.hay.series);
        self.hay.series.insert(serie.to_owned(), gustos);
        self.hay.de_serie = gustos;
        self.guardar(s);
    }

    pub(super) fn marcar(&mut self, s: &State, clave: &str, paginas: Vec<u32>) {
        if paginas.is_empty() {
            self.hay.marcadores.remove(clave);
        } else {
            podar(&mut self.hay.marcadores);
            self.hay.marcadores.insert(clave.to_owned(), paginas);
        }
        self.guardar(s);
    }

    fn guardar(&self, s: &State) {
        let Some(ruta) = self.ruta.clone() else {
            return;
        };
        let hay = self.hay.clone();
        s.entorno.en_fila(move || {
            let escrito = serde_json::to_vec_pretty(&hay)
                .map_err(Into::into)
                .and_then(|datos| guardado::guardar(&ruta, &datos));
            if let Err(e) = escrito {
                undaload_sistema::diario::anotar("lectura", e);
            }
        });
    }
}

impl Guardado {
    /// Lo que se sabe de una serie o de un archivo se queda solo si pasa por aquí.
    pub(crate) fn conservar(&mut self, serie: impl Fn(&str) -> bool, clave: impl Fn(&str) -> bool) {
        self.series.retain(|k, _| serie(k));
        self.marcadores.retain(|k, _| clave(k));
    }

    /// Añade lo de otro Mac a lo de aquí, que manda.
    fn sumar(&mut self, otro: &Self) {
        if *self == Self::default() {
            self.de_serie = otro.de_serie;
        }
        for (serie, gustos) in &otro.series {
            if self.series.len() < MUCHAS {
                self.series.entry(serie.clone()).or_insert(*gustos);
            }
        }
        for (clave, paginas) in &otro.marcadores {
            if self.marcadores.len() >= MUCHAS && !self.marcadores.contains_key(clave) {
                continue;
            }
            let suyas = self.marcadores.entry(clave.clone()).or_default();
            suyas.extend(paginas);
            suyas.sort_unstable();
            suyas.dedup();
        }
    }
}

/// Lo recordado, para la copia que se lleva a otro Mac.
pub(crate) fn para_copia(s: &State) -> Guardado {
    match &s.visor.gustos {
        Some(r) => r.hay.clone(),
        None => Recuerdo::leer(s).hay,
    }
}

/// ¿Es eso lo que hay en el disco? Se pregunta detrás de haberlo guardado.
pub(crate) fn consta(ruta: &std::path::Path, hay: &Guardado) -> bool {
    match std::fs::read(ruta) {
        Ok(datos) => serde_json::from_slice::<Guardado>(&datos).is_ok_and(|x| x == *hay),
        Err(_) => *hay == Guardado::default(),
    }
}

/// Cambia lo recordado y lo guarda, si cambia algo.
fn cambiar(s: &mut State, como: impl FnOnce(&mut Guardado)) {
    let mut r = s.visor.gustos.take().unwrap_or_else(|| Recuerdo::leer(s));
    let antes = r.hay.clone();
    como(&mut r.hay);
    if r.hay != antes {
        r.guardar(s);
    }
    s.visor.gustos = Some(r);
}

/// Lo que viene de otro Mac.
pub(crate) fn sumar(s: &mut State, otro: &Guardado) {
    cambiar(s, |hay| hay.sumar(otro));
}

/// Unos archivos se apuntan ahora con otra clave: sus marcadores van con ellos.
pub(crate) fn mudar(s: &mut State, claves: &[(&str, &str)]) {
    cambiar(s, |hay| {
        for (antes, ahora) in claves {
            if let Some(paginas) = hay.marcadores.remove(*antes) {
                hay.marcadores.entry((*ahora).to_owned()).or_insert(paginas);
            }
        }
    });
}

/// Deja sitio para uno más.
fn podar<T>(hay: &mut BTreeMap<String, T>) {
    while hay.len() >= MUCHAS {
        hay.pop_first();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cada_serie_recuerda_lo_suyo_y_la_nueva_empieza_como_la_ultima() {
        let s = State::default();
        let mut r = Recuerdo::default();
        let manga = Gustos {
            modo: Modo::Doble,
            sentido: Some(Sentido::Manga),
            giro: 1,
            ..Gustos::default()
        };
        r.poner(&s, "Faros", manga);
        assert_eq!(r.de("Faros"), manga);
        // Otra se abre también en doble, pero ni al revés ni girada: eso era de aquella.
        let otra = r.de("Mareas");
        assert_eq!((otra.modo, otra.sentido, otra.giro), (Modo::Doble, None, 0));
        r.marcar(&s, "a", vec![3, 7]);
        assert_eq!(r.marcadores("a"), [3, 7]);
        r.marcar(&s, "a", Vec::new());
        assert!(r.marcadores("a").is_empty());
    }

    #[test]
    fn lo_de_otro_mac_se_suma_y_manda_lo_de_aqui() {
        let gustos = |modo| Gustos {
            modo,
            ..Gustos::default()
        };
        let mut aqui = Guardado {
            series: [("Faros".to_owned(), gustos(Modo::Doble))].into(),
            marcadores: [("cbz:1:1".to_owned(), vec![3, 9])].into(),
            ..Guardado::default()
        };
        let alli = Guardado {
            de_serie: gustos(Modo::Tira),
            series: [
                ("Faros".to_owned(), gustos(Modo::Una)),
                ("Mareas".to_owned(), gustos(Modo::Tira)),
            ]
            .into(),
            marcadores: [("cbz:1:1".to_owned(), vec![5, 3])].into(),
        };
        for _ in 0..2 {
            aqui.sumar(&alli);
            assert_eq!(aqui.series["Faros"].modo, Modo::Doble);
            assert_eq!(aqui.series["Mareas"].modo, Modo::Tira);
            assert_eq!(aqui.de_serie, Gustos::default());
            assert_eq!(aqui.marcadores["cbz:1:1"], [3, 5, 9]);
        }
    }

    #[test]
    fn un_archivo_de_otra_version_no_estorba() {
        let hay: Guardado =
            serde_json::from_str(r#"{"series":{"a":{"modo":"tira","luz":{"noche":true}}},"x":1}"#)
                .expect("se lee");
        assert_eq!(hay.series["a"].modo, Modo::Tira);
        assert!(hay.series["a"].luz.noche && hay.series["a"].ajuste == Ajuste::Entera);
    }
}
