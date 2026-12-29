//! El mismo filtro que lleva el navegador, para lo que trae la app y no `WebKit`: las reglas que ha dejado hechas
//! [`crate::filtro`], leídas aquí. Dice si una petición se corta; no trae ni guarda nada de lo que se navega.
//!
//! Son decenas de miles: cada una se apunta por un trozo de la dirección que tiene que llevar, y de cada petición solo se
//! miran las que comparten alguno.

use std::collections::HashMap;
use std::io::Read as _;
use std::path::Path;

use serde::Deserialize;
use url::Url;

use crate::filtro::MAX_REGLAS;

/// Algo que quiere una página.
#[derive(Clone, Copy, Debug)]
pub struct Peticion<'a> {
    pub url: &'a Url,
    /// De qué es, como lo llama Chrome: «Script», «XHR»…
    pub clase: &'a str,
    /// La página que lo pide.
    pub en: &'a Url,
}

/// Las reglas, listas para mirar.
#[derive(Debug, Default)]
pub struct Criba {
    reglas: Vec<Regla>,
    /// Trozo de una dirección → las que lo llevan.
    por_trozo: HashMap<Box<str>, Vec<u32>>,
    /// Las que no llevan ninguno: se miran siempre.
    sueltas: Vec<u32>,
    /// Las de la carpeta estaban, y no se han podido usar.
    descartadas: bool,
}

#[derive(Debug)]
struct Regla {
    desde: Desde,
    pasos: Box<[Paso]>,
    distingue: bool,
    /// Bits de [`bit`].
    clases: u16,
    /// Solo lo de otras webs, o solo lo de la suya.
    de_otra: Option<bool>,
    en: Box<[Box<str>]>,
    menos_en: Box<[Box<str>]>,
    deja: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Desde {
    DondeSea,
    Principio,
    /// El nombre del servidor, o cualquiera de los que cuelgan de él.
    Servidor,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Paso {
    Igual(Box<str>),
    LoQueSea,
    Separa,
    SeparaOFin,
    Fin,
}

#[derive(Deserialize)]
struct Escrita {
    trigger: Cuando,
    action: Hace,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Cuando {
    url_filter: String,
    #[serde(default)]
    url_filter_is_case_sensitive: bool,
    #[serde(default)]
    resource_type: Vec<String>,
    #[serde(default)]
    load_type: Vec<String>,
    #[serde(default)]
    if_domain: Vec<String>,
    #[serde(default)]
    unless_domain: Vec<String>,
}

#[derive(Deserialize)]
struct Hace {
    r#type: String,
}

/// Cada clase, en su bit. Las que no salen de una página que solo se lee no están.
fn bit(clase: &str) -> u16 {
    match clase {
        "script" => 1,
        "style-sheet" => 2,
        "fetch" | "raw" => 4,
        "document" => 8,
        "other" => 16,
        _ => 0,
    }
}

/// La clase de Chrome, en los bits de las nuestras.
fn bit_de_chrome(clase: &str) -> u16 {
    bit(match clase {
        "Script" => "script",
        "Stylesheet" => "style-sheet",
        "XHR" | "Fetch" | "Preflight" => "fetch",
        "Document" => "document",
        _ => "other",
    })
}

impl Criba {
    /// Las de esas listas, que son las de `WebKit`. La que no se entienda se salta.
    #[must_use]
    pub fn de<T: AsRef<str>>(listas: &[T]) -> Self {
        let mut suya = Self::default();
        for (i, lista) in listas.iter().enumerate() {
            suya.sumar(lista.as_ref(), i == 0);
        }
        suya
    }

    /// Las que tenga el navegador en esa carpeta, enteras: si no caben o alguna no se lee, las de antes, que están al lado
    /// mientras se cambian. Sin ninguna de las dos, los rastreadores que están en todas partes. Si ha pasado, lo dice
    /// [`Self::descartadas`].
    #[must_use]
    pub fn de_carpeta(carpeta: Option<&Path>) -> Self {
        let fijas = || Self::de(&[crate::reglas::de_otros()]);
        let Some(carpeta) = carpeta else {
            return fijas();
        };
        if let Some(suya) = fijas().con_las_de(carpeta, MAX_REGLAS) {
            return suya;
        }
        let de_antes = fijas().con_las_de(&carpeta.with_extension("viejo"), MAX_REGLAS);
        Self {
            // Sin carpeta aún no se han traído nunca.
            descartadas: carpeta.is_dir(),
            ..de_antes.unwrap_or_else(fijas)
        }
    }

    /// Las de la carpeta estaban y no se han usado: no cabían o no se podían leer.
    #[must_use]
    pub fn descartadas(&self) -> bool {
        self.descartadas
    }

    /// Todas las de esa carpeta, o nada.
    fn con_las_de(mut self, carpeta: &Path, tope: usize) -> Option<Self> {
        let mut archivos = Vec::new();
        for e in std::fs::read_dir(carpeta).ok()? {
            let ruta = e.ok()?.path();
            if ruta.extension().is_some_and(|e| e == "json") {
                archivos.push(ruta);
            }
        }
        archivos.sort();
        let mut queda = tope;
        for (i, ruta) in archivos.iter().enumerate() {
            let mut lista = String::new();
            // Se cuenta lo que se lee, y no lo que dice que mide.
            let hasta = u64::try_from(queda).ok()?.checked_add(1)?;
            std::fs::File::open(ruta)
                .ok()?
                .take(hasta)
                .read_to_string(&mut lista)
                .ok()?;
            queda = queda.checked_sub(lista.len())?;
            if !self.sumar(&lista, i == 0) {
                return None;
            }
        }
        Some(self)
    }

    /// Lo que se deja pasar va repetido en todas las tandas: basta con el de la primera. Dice si se ha entendido.
    fn sumar(&mut self, lista: &str, con_lo_que_deja: bool) -> bool {
        let Ok(escritas) = serde_json::from_str::<Vec<Escrita>>(lista) else {
            return false;
        };
        for escrita in escritas {
            let deja = match escrita.action.r#type.as_str() {
                "block" => false,
                "ignore-previous-rules" if con_lo_que_deja => true,
                _ => continue,
            };
            let Some(regla) = Regla::leer(escrita.trigger, deja) else {
                continue;
            };
            let cual = u32::try_from(self.reglas.len()).unwrap_or(u32::MAX);
            match regla.trozo() {
                Some(t) => self.por_trozo.entry(t).or_default().push(cual),
                None => self.sueltas.push(cual),
            }
            self.reglas.push(regla);
        }
        true
    }

    /// Cuántas hay.
    #[must_use]
    pub fn cuantas(&self) -> usize {
        self.reglas.len()
    }

    /// ¿Se queda sin ello?
    #[must_use]
    pub fn corta(&self, pide: &Peticion) -> bool {
        let comoes = pide.url.as_str();
        let mirada = Mirada {
            en_minusculas: comoes.to_ascii_lowercase(),
            comoes,
            servidor: pide.url.host_str().unwrap_or_default(),
            pagina: pide.en.host_str().unwrap_or_default(),
            clase: bit_de_chrome(pide.clase),
        };
        let mut corta = false;
        let suyas = trozos(&mirada.en_minusculas)
            .filter_map(|(_, t)| self.por_trozo.get(t))
            .flatten();
        for cual in suyas.chain(&self.sueltas) {
            let regla = &self.reglas[*cual as usize];
            // Una vez cortada, solo importa si alguna la deja pasar.
            if (regla.deja || !corta) && regla.vale(&mirada) {
                if regla.deja {
                    return false;
                }
                corta = true;
            }
        }
        corta
    }
}

struct Mirada<'a> {
    comoes: &'a str,
    en_minusculas: String,
    servidor: &'a str,
    pagina: &'a str,
    clase: u16,
}

const fn de_trozo(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'%'
}

/// Las palabras de una dirección, y dónde empieza cada una.
fn trozos(texto: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut desde = 0;
    texto
        .split(|c: char| !c.is_ascii() || !de_trozo(c as u8))
        .map(move |t| {
            let aqui = desde;
            // Lo que separa puede medir más de un byte, pero una dirección ya leída es ASCII.
            desde += t.len() + 1;
            (aqui, t)
        })
        .filter(|(_, t)| t.len() > 1)
}

/// Lo que en las reglas de `WebKit` quiere decir «el servidor, o uno que cuelgue de él».
const DEL_SERVIDOR: &str = "^[^:]+://+([^:/]+\\.)?";
const SEPARA: &str = "[^a-zA-Z0-9_.%-]";
const SEPARA_O_FIN: &str = "([^a-zA-Z0-9_.%-].*)?$";

impl Regla {
    /// Deshace lo que hace [`crate::filtro`]. Nada si lleva algo que él no escribe.
    fn leer(cuando: Cuando, deja: bool) -> Option<Self> {
        let distingue = cuando.url_filter_is_case_sensitive;
        let (desde, resto) = if let Some(r) = cuando.url_filter.strip_prefix(DEL_SERVIDOR) {
            (Desde::Servidor, r)
        } else if let Some(r) = cuando.url_filter.strip_prefix('^') {
            (Desde::Principio, r)
        } else {
            (Desde::DondeSea, cuando.url_filter.as_str())
        };
        let clases = if cuando.resource_type.is_empty() {
            u16::MAX
        } else {
            cuando
                .resource_type
                .iter()
                .map(|c| bit(c))
                .fold(0, |a, b| a | b)
        };
        let webs = |de: Vec<String>| {
            de.iter()
                .map(|w| w.trim_start_matches('*').into())
                .collect::<Box<[Box<str>]>>()
        };
        Some(Self {
            desde,
            pasos: pasos(resto, distingue)?,
            distingue,
            clases,
            de_otra: cuando.load_type.first().map(|t| t == "third-party"),
            en: webs(cuando.if_domain),
            menos_en: webs(cuando.unless_domain),
            deja,
        })
        // La que no puede cortar nada de lo que se pide aquí no hace falta guardarla.
        .filter(|r| r.clases != 0)
    }

    /// La palabra más larga que tiene que estar entera en la dirección.
    fn trozo(&self) -> Option<Box<str>> {
        let mut mejor: Option<&str> = None;
        for (i, paso) in self.pasos.iter().enumerate() {
            let Paso::Igual(texto) = paso else { continue };
            for (donde, t) in trozos(texto) {
                let abre = donde > 0
                    || match i.checked_sub(1).map(|a| &self.pasos[a]) {
                        None => self.desde != Desde::DondeSea,
                        Some(p) => *p == Paso::Separa,
                    };
                let cierra = donde + t.len() < texto.len()
                    || matches!(
                        self.pasos.get(i + 1),
                        Some(Paso::Separa | Paso::SeparaOFin | Paso::Fin)
                    );
                if abre && cierra && mejor.is_none_or(|m| t.len() > m.len()) {
                    mejor = Some(t);
                }
            }
        }
        mejor.map(|m| m.to_ascii_lowercase().into())
    }

    fn vale(&self, m: &Mirada) -> bool {
        if self.clases & m.clase == 0
            || self
                .de_otra
                .is_some_and(|otra| otra == misma_casa(m.servidor, m.pagina))
        {
            return false;
        }
        let en = |webs: &[Box<str>]| webs.iter().any(|w| cuelga(m.pagina, w));
        if !self.en.is_empty() && !en(&self.en) || en(&self.menos_en) {
            return false;
        }
        let texto = if self.distingue {
            m.comoes
        } else {
            &m.en_minusculas
        };
        match self.desde {
            Desde::Principio => casa(&self.pasos, texto),
            Desde::DondeSea => {
                (0..=texto.len()).any(|i| texto.get(i..).is_some_and(|t| casa(&self.pasos, t)))
            }
            Desde::Servidor => {
                let Some(empieza) = texto.find("://").map(|i| i + 3) else {
                    return false;
                };
                let fin = empieza + m.servidor.len();
                let puntos = texto.get(empieza..fin).unwrap_or_default();
                let tras_un_punto = puntos.match_indices('.').map(|(i, _)| empieza + i + 1);
                std::iter::once(empieza)
                    .chain(tras_un_punto)
                    .any(|i| casa(&self.pasos, &texto[i..]))
            }
        }
    }
}

/// Lo que va detrás del principio de una regla.
fn pasos(escrito: &str, distingue: bool) -> Option<Box<[Paso]>> {
    let mut salen: Vec<Paso> = Vec::new();
    let mut junto = String::new();
    let mut resto = escrito;
    let cerrar = |junto: &mut String, salen: &mut Vec<Paso>| {
        if !junto.is_empty() {
            let texto = std::mem::take(junto);
            let texto = if distingue {
                texto
            } else {
                texto.to_ascii_lowercase()
            };
            salen.push(Paso::Igual(texto.into()));
        }
    };
    while !resto.is_empty() {
        let especial = [
            (SEPARA_O_FIN, Paso::SeparaOFin),
            (SEPARA, Paso::Separa),
            // Así lo escriben las reglas fijas: detrás de un servidor es lo mismo.
            ("[:/]", Paso::Separa),
            (".*", Paso::LoQueSea),
        ]
        .into_iter()
        .find_map(|(como, paso)| resto.strip_prefix(como).map(|r| (r, paso)));
        if let Some((sigue, paso)) = especial {
            cerrar(&mut junto, &mut salen);
            salen.push(paso);
            resto = sigue;
            continue;
        }
        if resto == "$" {
            cerrar(&mut junto, &mut salen);
            salen.push(Paso::Fin);
            break;
        }
        let mut letras = resto.chars();
        let letra = match letras.next()? {
            '\\' => letras.next()?,
            '[' | ']' | '(' | ')' | '*' | '+' | '?' | '.' | '|' | '^' | '$' | '{' | '}' => {
                return None;
            }
            otra => otra,
        };
        junto.push(letra);
        resto = letras.as_str();
    }
    cerrar(&mut junto, &mut salen);
    Some(salen.into())
}

fn es_separador(b: u8) -> bool {
    !(b.is_ascii_alphanumeric() || b"_.%-".contains(&b))
}

/// ¿Empieza así?
fn casa(pasos: &[Paso], texto: &str) -> bool {
    let Some((paso, siguen)) = pasos.split_first() else {
        return true;
    };
    match paso {
        Paso::Igual(t) => texto
            .strip_prefix(&**t)
            .is_some_and(|resto| casa(siguen, resto)),
        Paso::Fin => texto.is_empty(),
        Paso::SeparaOFin => texto.bytes().next().is_none_or(es_separador),
        Paso::Separa => {
            texto.bytes().next().is_some_and(es_separador)
                && texto.get(1..).is_some_and(|resto| casa(siguen, resto))
        }
        // Basta con el primer sitio en el que esté lo siguiente, salvo que haya que acabar justo ahí.
        Paso::LoQueSea => match siguen.first() {
            None => true,
            Some(_) => (0..=texto.len()).any(|i| texto.get(i..).is_some_and(|t| casa(siguen, t))),
        },
    }
}

/// ¿Es ese servidor, o cuelga de él?
fn cuelga(servidor: &str, de: &str) -> bool {
    servidor
        .strip_suffix(de)
        .is_some_and(|antes| antes.is_empty() || antes.ends_with('.'))
}

/// ¿Son de la misma casa? Las dos últimas partes del nombre, o tres cuando la penúltima es de todos («museo.org.uk»).
fn misma_casa(a: &str, b: &str) -> bool {
    fn casa_de(s: &str) -> &str {
        const DE_TODOS: [&str; 9] = ["com", "org", "net", "gov", "gob", "edu", "ac", "co", "nom"];
        let mut puntos = s.rmatch_indices('.').map(|(i, _)| i);
        let (Some(ultimo), Some(penultimo)) = (puntos.next(), puntos.next()) else {
            return s;
        };
        let de_pais = s.len() - ultimo == 3 && DE_TODOS.contains(&&s[penultimo + 1..ultimo]);
        let corte = if de_pais {
            puntos.next()
        } else {
            Some(penultimo)
        };
        corte.map_or(s, |i| &s[i + 1..])
    }
    casa_de(a) == casa_de(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn criba(lineas: &str) -> Criba {
        Criba::de(&crate::filtro::pasar(&[lineas]).expect("caben"))
    }

    fn corta(c: &Criba, url: &str, clase: &str, en: &str) -> bool {
        c.corta(&Peticion {
            url: &Url::parse(url).expect("dirección"),
            clase,
            en: &Url::parse(en).expect("dirección"),
        })
    }

    const EN: &str = "https://www.diario.example/noticia";

    #[test]
    fn corta_lo_mismo_que_dicen_las_listas() {
        let c = criba(
            "||rastrea.example^\n||anuncios.example^$third-party\n/pixel.js?\n||cdn.example/ads/*/banner^\n\
             -anuncio-$script\n|https://exacta.example/a.js|\n||solo.example^$domain=diario.example\n\
             ||hojas.example^$stylesheet\n@@||rastrea.example/bueno.js$script\n||mayus.example/Ruta$match-case",
        );
        assert_eq!(c.cuantas(), 10);
        for si in [
            "https://rastrea.example/x.js",
            "https://a.b.rastrea.example/x.js",
            "https://anuncios.example/",
            "https://otra.example/js/pixel.js?u=1",
            "https://cdn.example/ads/2026/banner?x",
            "https://cdn.example/ads/2026/banner",
            "https://otra.example/un-anuncio-largo.js",
            "https://exacta.example/a.js",
            "https://solo.example/a",
            "https://mayus.example/Ruta/1",
        ] {
            assert!(corta(&c, si, "Script", EN), "{si}");
        }
        for no in [
            "https://norastrea.example/x.js",
            "https://rastrea.example.org/x.js",
            "https://rastrea.example/bueno.js",
            "https://otra.example/js/pixel.jsx",
            "https://exacta.example/a.js?b",
            "https://hojas.example/a.js",
            "https://mayus.example/ruta/1",
            "https://otra.example/?de=rastrea.example",
        ] {
            assert!(!corta(&c, no, "Script", EN), "{no}");
        }
        assert!(corta(&c, "https://hojas.example/a.css", "Stylesheet", EN));
        let suya = "https://web.anuncios.example/";
        assert!(!corta(&c, "https://anuncios.example/a.js", "Script", suya));
        assert!(!corta(
            &c,
            "https://solo.example/a",
            "Script",
            "https://b.example/"
        ));
    }

    #[test]
    fn sin_listas_quedan_los_de_siempre() {
        let c = Criba::de_carpeta(None);
        assert!(corta(
            &c,
            "https://www.google-analytics.com/a.js",
            "Script",
            EN
        ));
        assert!(!corta(&c, "https://www.diario.example/a.js", "Script", EN));
    }

    /// Un filtro a medias parece entero y deja pasar lo que falta. O se usan todas, o las de antes.
    #[test]
    fn unas_reglas_que_no_caben_o_no_se_leen_no_se_usan_a_medias() {
        let dir = std::env::temp_dir().join(format!("undaload-criba-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (carpeta, viejo) = (dir.join("filtro"), dir.join("filtro.viejo"));
        let poner = |en: &Path, nombre: &str, servidor: &str| {
            std::fs::create_dir_all(en).expect("carpeta");
            let lista = crate::filtro::pasar(&[&format!("||{servidor}^")]).expect("caben");
            std::fs::write(en.join(nombre), &lista[0]).expect("se escribe");
            lista[0].len()
        };
        let mide =
            poner(&carpeta, "00.json", "uno.example") + poner(&carpeta, "01.json", "dos.example");
        poner(&viejo, "00.json", "antes.example");
        let va =
            |c: &Criba, cual: &str| corta(c, &format!("https://{cual}.example/a.js"), "Script", EN);

        let entera = Criba::de_carpeta(Some(&carpeta));
        assert!(va(&entera, "uno") && va(&entera, "dos") && !va(&entera, "antes"));
        assert!(!entera.descartadas());
        assert!(Criba::default().con_las_de(&carpeta, mide).is_some());
        assert!(Criba::default().con_las_de(&carpeta, mide - 1).is_none());

        std::fs::write(carpeta.join("01.json"), "[{\"trigger\"").expect("se escribe");
        let de_antes = Criba::de_carpeta(Some(&carpeta));
        assert!(va(&de_antes, "antes") && !va(&de_antes, "uno") && de_antes.descartadas());

        std::fs::remove_dir_all(&viejo).expect("limpio");
        let fijas = Criba::de_carpeta(Some(&carpeta));
        assert!(fijas.descartadas() && !va(&fijas, "uno"));
        assert!(corta(
            &fijas,
            "https://www.google-analytics.com/a.js",
            "Script",
            EN
        ));
        std::fs::remove_dir_all(dir).expect("limpio");
    }

    #[test]
    fn de_la_misma_casa() {
        assert!(misma_casa("static.museo.org.uk", "www.museo.org.uk"));
        assert!(!misma_casa("otro.org.uk", "www.museo.org.uk"));
        assert!(misma_casa("a.example.com", "example.com"));
        assert!(!misma_casa("example.com", "example.org"));
    }
}
