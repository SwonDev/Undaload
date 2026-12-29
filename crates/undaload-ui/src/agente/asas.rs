//! Con qué nombra el asistente lo que la app le enseña. Un asa vale toda la tarea y no lleva nombre: el de
//! una descarga o de un resultado lo escribe cualquiera.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use undaload_brain::agente::orden::{Asa, De};

use crate::state::{Resultado, State};

/// Lo que hay detrás de un asa.
#[derive(Clone, Debug, PartialEq)]
pub enum Cosa {
    /// Una descarga, por su identificador, y su nombre.
    Descarga(String, String),
    /// Algo de la Biblioteca, por su número en el índice, y su nombre.
    Suya(i64, String),
    /// Un resultado.
    Resultado(Box<Resultado>),
    /// Una serie que se sigue, por su nombre.
    Serie(String),
    /// Un servidor de herramientas, por su identificador y con el nombre que le puso la persona.
    Servidor(String, String),
    /// Una carpeta de la persona.
    Carpeta(PathBuf),
    /// Un programa en marcha, por su nombre.
    Programa(String),
    /// Una app instalada que no se abre, y dónde está.
    App(String, PathBuf),
    /// Un disco, por el nombre que le da macOS, y el suyo.
    Disco(String, String),
    /// Algo comprado en itch.io, por el número del juego, y su título.
    Compra(u64, String),
    /// Un sitio donde buscar, de los suyos o propuesto, por su identificador, y su nombre.
    Fuente(String, String),
}

impl Cosa {
    fn de(&self) -> De {
        match self {
            Self::Descarga(..) => De::Descarga,
            Self::Suya(..) => De::Biblioteca,
            Self::Resultado(_) => De::Resultado,
            Self::Serie(_) => De::Serie,
            Self::Servidor(..) => De::Servidor,
            Self::Carpeta(_) => De::Carpeta,
            Self::Programa(_) | Self::App(..) => De::Programa,
            Self::Disco(..) => De::Disco,
            Self::Compra(..) => De::Compra,
            Self::Fuente(..) => De::Fuente,
        }
    }

    fn es(&self, otra: &Self) -> bool {
        match (self, otra) {
            (Self::Descarga(a, _), Self::Descarga(b, _))
            | (Self::Servidor(a, _), Self::Servidor(b, _))
            | (Self::Fuente(a, _), Self::Fuente(b, _))
            | (Self::Serie(a), Self::Serie(b)) => a == b,
            (Self::Suya(a, _), Self::Suya(b, _)) => a == b,
            (Self::Compra(a, _), Self::Compra(b, _)) => a == b,
            (Self::Resultado(a), Self::Resultado(b)) => a.clave() == b.clave(),
            (Self::Carpeta(a), Self::Carpeta(b)) | (Self::App(_, a), Self::App(_, b)) => a == b,
            (Self::Programa(a), Self::Programa(b)) | (Self::Disco(a, _), Self::Disco(b, _)) => {
                a == b
            }
            _ => false,
        }
    }

    /// Cómo se le dice a la persona.
    pub fn nombre(&self, s: &State) -> String {
        if !self.se_ve(s) {
            return t!("algo guardado con Touch ID").to_owned();
        }
        match self {
            Self::Descarga(id, nombre) => s.titulo_de(id, nombre),
            Self::Suya(_, nombre)
            | Self::Serie(nombre)
            | Self::Servidor(_, nombre)
            | Self::Fuente(_, nombre)
            | Self::Compra(_, nombre) => nombre.clone(),
            Self::Resultado(r) => crate::obra::de_tarjeta(s, r),
            Self::Carpeta(ruta) => crate::formato::en_que_carpeta(ruta),
            Self::Programa(nombre) | Self::App(nombre, _) => nombre.clone(),
            Self::Disco(id, nombre) if nombre.is_empty() => id.clone(),
            Self::Disco(_, nombre) => nombre.clone(),
        }
    }

    /// Con el candado echado, lo de adultos no se nombra, ni se lee, ni se toca: tampoco lo que se conocía de
    /// antes de echarlo.
    pub fn se_ve(&self, s: &State) -> bool {
        use crate::candado;
        match self {
            Self::Descarga(id, _) => s
                .fila_por_id(id)
                .is_none_or(|f| candado::deja_ver_la_fila(s, &f)),
            Self::Suya(id, _) => s
                .biblioteca
                .ficha(*id)
                .is_none_or(|f| candado::deja_ver_la_ficha(s, f)),
            Self::Resultado(r) => candado::deja_ver_el_resultado(s, r),
            Self::Compra(juego, _) => crate::compras::se_ve(s, *juego),
            Self::Serie(_)
            | Self::Servidor(..)
            | Self::Fuente(..)
            | Self::Carpeta(_)
            | Self::Programa(_)
            | Self::App(..)
            | Self::Disco(..) => true,
        }
    }
}

/// Lo que se guarda de una para seguir otro día. Un resultado no: habrá cambiado quién lo comparte.
#[derive(Clone, Debug, Serialize, Deserialize)]
enum Guardada {
    Descarga(String, String),
    Suya(i64, String),
    Serie(String),
    Servidor(String, String),
    Compra(u64, String),
    Fuente(String, String),
    Caducada,
}

/// Todas las de una tarea.
#[derive(Clone, Debug, Default)]
pub struct Asas {
    cuales: BTreeMap<Asa, Option<Cosa>>,
}

impl Asas {
    /// La de esta cosa; la misma si ya la tenía.
    pub fn de(&mut self, cosa: Cosa) -> Asa {
        let ya = self
            .cuales
            .iter()
            .find(|(_, c)| c.as_ref().is_some_and(|c| c.es(&cosa)))
            .map(|(a, _)| *a);
        if let Some(asa) = ya {
            self.cuales.insert(asa, Some(cosa));
            return asa;
        }
        let de = cosa.de();
        let n = self.cuales.keys().filter(|a| a.de == de).map(|a| a.n).max();
        let asa = Asa {
            de,
            n: n.unwrap_or(0) + 1,
        };
        self.cuales.insert(asa, Some(cosa));
        asa
    }

    /// Las de otra tarea que iba por su lado, y lo que ha contado con ellas: la que aquí ya nombra otra cosa cambia de número, también en lo
    /// que dice. Un número que señala a otra cosa acabaría en el archivo que no es.
    pub(super) fn juntar(&mut self, otras: &Self, dice: &str) -> String {
        let cambian: BTreeMap<String, String> = otras
            .cuales
            .iter()
            .filter_map(|(asa, cosa)| {
                let nueva = self.de(cosa.clone()?);
                (nueva != *asa).then(|| (asa.to_string(), nueva.to_string()))
            })
            .collect();
        if cambian.is_empty() {
            return dice.to_owned();
        }
        let mut sale = String::with_capacity(dice.len());
        let mut palabra = String::new();
        for c in dice.chars().chain([' ']) {
            if c.is_alphanumeric() {
                palabra.push(c);
                continue;
            }
            sale.push_str(cambian.get(&palabra).unwrap_or(&palabra));
            palabra.clear();
            sale.push(c);
        }
        sale.pop();
        sale
    }

    /// Esa cosa, con ese número.
    pub(super) fn poner(&mut self, de: De, n: u32, cosa: Cosa) {
        self.cuales.insert(Asa { de, n }, Some(cosa));
    }

    /// Las descargas, por el orden de sus números.
    pub(super) fn de_descarga(&self) -> impl Iterator<Item = &str> {
        self.cuales.values().filter_map(|c| match c {
            Some(Cosa::Descarga(id, _)) => Some(id.as_str()),
            _ => None,
        })
    }

    /// Las que son de la Biblioteca, por su número en el índice.
    pub fn suyas(&self) -> impl Iterator<Item = i64> + '_ {
        self.cuales.values().filter_map(|c| match c {
            Some(Cosa::Suya(id, _)) => Some(*id),
            _ => None,
        })
    }

    /// Lo que hay detrás.
    ///
    /// # Errors
    /// Lo que se le contesta al modelo si no hay nada.
    pub fn cosa(&self, asa: Asa) -> Result<&Cosa, String> {
        match self.cuales.get(&asa) {
            Some(Some(cosa)) => Ok(cosa),
            Some(None) => Err(format!(
                "«{asa}» era de otro día. Mira otra vez y usa uno de los nuevos."
            )),
            None => Err(format!(
                "No hay nada con el id «{asa}». Mira la lista y usa uno de los suyos."
            )),
        }
    }

    /// Los resultados que nombra un texto, en el orden en que los dice.
    pub fn resultados_en(&self, texto: &str) -> Vec<Resultado> {
        let mut dichos: Vec<Resultado> = Vec::new();
        for trozo in texto.split('#').skip(1) {
            let fin = trozo
                .find(|c: char| !c.is_ascii_alphanumeric())
                .unwrap_or(trozo.len());
            let cosa = Asa::leer(&trozo[..fin]).and_then(|a| self.cosa(a).ok());
            if let Some(Cosa::Resultado(r)) = cosa
                && !dichos.iter().any(|d| d.clave() == r.clave())
            {
                dichos.push((**r).clone());
            }
        }
        dichos
    }

    /// Cambia cada `#d3` por el nombre de lo que es. El resultado se vuelve a limpiar: los nombres los
    /// escribe cualquiera.
    pub fn con_nombres(&self, s: &State, texto: &str) -> String {
        undaload_brain::acciones::para_ensenar(&self.poner_nombres(s, texto))
    }

    /// Lo mismo para algo que no se enseña en un globo, sino que se guarda: sin cortarlo.
    pub fn con_nombres_entero(&self, s: &State, texto: &str) -> String {
        undaload_brain::agente::lector::sin_lo_escondido(&self.poner_nombres(s, texto))
    }

    /// Lo que va a leer ella, sin los números con los que él nombra lo de la Biblioteca y las descargas: «quito b3» es «quito «Up»», y
    /// «Up (b3)» es «Up».
    pub fn sin_numeros(&self, s: &State, texto: &str) -> String {
        const ABRE: [char; 2] = ['(', '['];
        const CIERRA: [char; 2] = [')', ']'];
        let mut salida = String::with_capacity(texto.len());
        let mut resto = texto;
        while !resto.is_empty() {
            let fin = resto
                .find(|c: char| !c.is_alphanumeric())
                .unwrap_or(resto.len());
            if fin == 0 {
                let c = resto.chars().next().unwrap_or_default();
                salida.push(c);
                resto = &resto[c.len_utf8()..];
                continue;
            }
            let (palabra, detras) = resto.split_at(fin);
            resto = detras;
            let suya = palabra.starts_with(['b', 'd']);
            let asa = Asa::leer(palabra).filter(|_| suya);
            let Some(cosa) = asa.and_then(|a| self.cosa(a).ok()) else {
                salida.push_str(palabra);
                continue;
            };
            if salida.ends_with(ABRE) && resto.starts_with(CIERRA) {
                salida.pop();
                salida.truncate(salida.trim_end().len());
                resto = &resto[1..];
                continue;
            }
            if salida.ends_with('#') {
                salida.pop();
            }
            let nombre = cosa.nombre(s).replace(['«', '»'], "\"");
            let nombre: String = nombre.chars().take(120).collect();
            if salida.ends_with(['«', '“', '"']) {
                salida.push_str(&nombre);
            } else {
                salida.push_str(&tf!("«{nombre}»"));
            }
        }
        undaload_brain::agente::lector::sin_lo_escondido(&salida)
    }

    fn poner_nombres(&self, s: &State, texto: &str) -> String {
        let mut salida = String::with_capacity(texto.len());
        let mut trozos = texto.split('#');
        salida.push_str(trozos.next().unwrap_or_default());
        for trozo in trozos {
            let fin = trozo
                .find(|c: char| !c.is_ascii_alphanumeric())
                .unwrap_or(trozo.len());
            let cosa = Asa::leer(&trozo[..fin]).and_then(|a| self.cosa(a).ok());
            match cosa {
                Some(cosa) => {
                    let nombre = cosa.nombre(s).replace(['«', '»'], "\"");
                    let nombre: String = nombre.chars().take(120).collect();
                    salida.push_str(&tf!("«{nombre}»"));
                    salida.push_str(&trozo[fin..]);
                }
                None => {
                    // «#Dune 4»: el modelo le pone almohadilla a cualquier nombre. «C#», «#1» y «#musica» se quedan.
                    let palabra = trozo.split(|c: char| !c.is_alphanumeric()).next();
                    let es_un_nombre = palabra.is_some_and(|p| {
                        p.chars().all(char::is_alphabetic)
                            && p.starts_with(|c: char| !c.is_lowercase())
                    });
                    let pegada = salida.ends_with(char::is_alphanumeric);
                    if !es_un_nombre || pegada {
                        salida.push('#');
                    }
                    salida.push_str(trozo);
                }
            }
        }
        salida
    }
}

impl Serialize for Asas {
    fn serialize<S: serde::Serializer>(&self, a: S) -> Result<S::Ok, S::Error> {
        let lista: Vec<(Asa, Guardada)> = self
            .cuales
            .iter()
            .map(|(asa, cosa)| {
                let guardada = match cosa {
                    Some(Cosa::Descarga(id, n)) => Guardada::Descarga(id.clone(), n.clone()),
                    Some(Cosa::Suya(id, n)) => Guardada::Suya(*id, n.clone()),
                    Some(Cosa::Serie(n)) => Guardada::Serie(n.clone()),
                    Some(Cosa::Servidor(id, n)) => Guardada::Servidor(id.clone(), n.clone()),
                    Some(Cosa::Compra(id, n)) => Guardada::Compra(*id, n.clone()),
                    Some(Cosa::Fuente(id, n)) => Guardada::Fuente(id.clone(), n.clone()),
                    // Lo que se ha mirado del Mac habrá cambiado.
                    Some(
                        Cosa::Resultado(_)
                        | Cosa::Carpeta(_)
                        | Cosa::Programa(_)
                        | Cosa::App(..)
                        | Cosa::Disco(..),
                    )
                    | None => Guardada::Caducada,
                };
                (*asa, guardada)
            })
            .collect();
        lista.serialize(a)
    }
}

impl<'de> Deserialize<'de> for Asas {
    fn deserialize<D: serde::Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        let lista = Vec::<(Asa, Guardada)>::deserialize(de)?;
        let cuales = lista
            .into_iter()
            .map(|(asa, guardada)| {
                let cosa = match guardada {
                    Guardada::Descarga(id, n) => Some(Cosa::Descarga(id, n)),
                    Guardada::Suya(id, n) => Some(Cosa::Suya(id, n)),
                    Guardada::Serie(n) => Some(Cosa::Serie(n)),
                    Guardada::Servidor(id, n) => Some(Cosa::Servidor(id, n)),
                    Guardada::Compra(id, n) => Some(Cosa::Compra(id, n)),
                    Guardada::Fuente(id, n) => Some(Cosa::Fuente(id, n)),
                    Guardada::Caducada => None,
                };
                (asa, cosa)
            })
            .collect();
        Ok(Self { cuales })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_misma_cosa_tiene_siempre_la_misma_asa_y_vuelve_al_guardarla() {
        let mut asas = Asas::default();
        let una = asas.de(Cosa::Descarga("aa".into(), "Uno".into()));
        let otra = asas.de(Cosa::Descarga("bb".into(), "Dos".into()));
        assert_eq!(
            (una.to_string(), otra.to_string()),
            ("d1".into(), "d2".into())
        );
        assert_eq!(asas.de(Cosa::Descarga("aa".into(), "Uno bis".into())), una);
        assert_eq!(asas.de(Cosa::Suya(7, "Libro".into())).to_string(), "b1");
        let guardadas = serde_json::to_string(&asas).expect("guardar");
        let vueltas: Asas = serde_json::from_str(&guardadas).expect("leer");
        assert_eq!(
            vueltas.cosa(otra),
            Ok(&Cosa::Descarga("bb".into(), "Dos".into()))
        );
    }

    #[test]
    fn los_nombres_los_pone_la_app_y_se_limpian() {
        let mut asas = Asas::default();
        asas.de(Cosa::Suya(1, "Faro\u{202e} magnet:?xt=1".into()));
        let dicho = asas.con_nombres(&State::default(), "He abierto #b1. Va #b9 y #1.");
        assert!(dicho.contains("«Faro"), "{dicho}");
        assert!(
            !dicho.contains("magnet:") && !dicho.contains('\u{202e}'),
            "{dicho}"
        );
        assert!(dicho.contains("#b9 y #1"), "{dicho}");
    }

    #[test]
    fn lo_que_lee_ella_no_lleva_los_numeros() {
        let mut asas = Asas::default();
        asas.de(Cosa::Suya(1, "Nosferatu".into()));
        asas.de(Cosa::Suya(2, "Metrópolis".into()));
        let lee = |t: &str| asas.sin_numeros(&State::default(), t);
        for (dice, queda) in [
            (
                "Quito b1 y me quedo con b2.",
                "Quito «Nosferatu» y me quedo con «Metrópolis».",
            ),
            ("Está Nosferatu (b1), de 1922.", "Está Nosferatu, de 1922."),
            ("Está Nosferatu [b1].", "Está Nosferatu."),
            ("La de «b1» no.", "La de «Nosferatu» no."),
        ] {
            assert_eq!(lee(dice), queda);
        }
        for igual in [
            "Toma vitamina b12.",
            "El disco 1 y el 2, en 1080p y mp3.",
            "¿Cuál, 那部电影 (1922)?",
            "",
        ] {
            assert_eq!(lee(igual), igual);
        }
    }

    /// «Te avisará cuando salga #Dune 4»: la almohadilla es de las asas, y eso es un nombre.
    #[test]
    fn un_nombre_no_lleva_almohadilla() {
        let lee = |t: &str| Asas::default().con_nombres(&State::default(), t);
        assert_eq!(
            lee("Te avisará cuando salga #Dune 4."),
            "Te avisará cuando salga Dune 4."
        );
        assert_eq!(lee("Sigo #Ávila y «#Dune»."), "Sigo Ávila y «Dune».");
        for igual in [
            "Es la #1.",
            "Está en C# menor.",
            "Un curso de C#",
            "Está en #musica.",
        ] {
            assert_eq!(lee(igual), igual);
        }
    }
}
