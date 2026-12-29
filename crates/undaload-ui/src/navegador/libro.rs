//! Lo que el navegador recuerda: por dónde se ha pasado, lo marcado y lo que se ha dicho de cada web. En un
//! archivo de su carpeta, solo en este Mac. De una ventana privada, y con la búsqueda privada puesta, nada.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use undaload_engines::guardado;
use undaload_navega::direccion::{self, Buscador};
use undaload_sources::veto::{self, Donde};
use undaload_sources::{Category, rank};

/// Páginas que se recuerdan. Las que sobran, las más viejas, se olvidan.
const TOPE: usize = 5_000;
/// Lo más que se guarda de un título o una dirección.
const LARGO: usize = 2_000;
/// Tamaños de la página, los de cualquier navegador.
pub const TAMANOS: [f64; 13] = [
    0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0,
];

/// Una página por la que se ha pasado.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Visita {
    pub url: String,
    pub titulo: String,
    /// La última vez, en segundos Unix.
    pub cuando: i64,
    /// Cuántas.
    pub veces: u32,
}

/// Una página marcada.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Marcador {
    pub url: String,
    pub titulo: String,
}

/// Todo lo que se recuerda.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Libro {
    /// La última primero.
    pub visitas: Vec<Visita>,
    pub marcadores: Vec<Marcador>,
    /// Webs en las que no se quitan los anuncios.
    pub sin_filtro: BTreeSet<String>,
    /// Servidores a los que se entra sin cifrar.
    pub sin_cifrar: BTreeSet<String>,
    /// Webs que se ven más grandes o más pequeñas.
    pub tamanos: BTreeMap<String, f64>,
    pub buscador: Buscador,
    /// Apuntar por dónde se pasa.
    pub recordar: bool,
    /// Lo que estaba abierto al cerrar.
    pub ultimas: Vec<String>,
    /// Ya se ha dicho, la primera vez, qué tiene de distinto este navegador.
    pub presentado: bool,
}

impl Default for Libro {
    fn default() -> Self {
        Self {
            visitas: Vec::new(),
            marcadores: Vec::new(),
            sin_filtro: BTreeSet::new(),
            sin_cifrar: BTreeSet::new(),
            tamanos: BTreeMap::new(),
            buscador: Buscador::default(),
            recordar: true,
            ultimas: Vec::new(),
            presentado: false,
        }
    }
}

/// ¿Es una página para adultos? Lo dice su dirección o su título.
#[must_use]
pub fn de_adultos(url: &str, titulo: &str) -> bool {
    let es = |texto: &str| rank::es_adulto(Category::Otros, texto);
    undaload_engines::video::web_de_adultos(url) || es(titulo) || es(&visible(url))
}

/// ¿Es de lo que no se abre ni se recuerda?
#[must_use]
pub fn vetada(url: &str, titulo: &str) -> bool {
    veto::enlace_vetado(url) || veto::vetado(titulo, Donde::Corriente)
}

/// Algo que se propone al escribir en la barra.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Propuesta {
    pub url: String,
    pub titulo: String,
    pub marcada: bool,
}

/// Dónde está, en la carpeta del navegador.
pub fn archivo(carpeta: &Path) -> PathBuf {
    carpeta.join("libro.json")
}

impl Libro {
    /// El guardado. Uno que no se puede leer no se pisa: se aparta y se empieza de nuevo, sin apuntar por dónde se
    /// pasa, que quizá la persona lo tenía apagado.
    pub fn leer(carpeta: &Path) -> Self {
        let ruta = archivo(carpeta);
        let habia = ruta.symlink_metadata().is_ok();
        let leido = guardado::leer(&ruta, |b| serde_json::from_slice(b).ok());
        let mut leido: Self = leido.unwrap_or_else(|| Self {
            recordar: !habia,
            ..Self::default()
        });
        leido.visitas.retain(|v| !vetada(&v.url, &v.titulo));
        leido.marcadores.retain(|m| !vetada(&m.url, &m.titulo));
        leido
    }

    /// Lo escribe.
    ///
    /// # Errors
    /// Si el disco no deja.
    pub fn guardar(&self, carpeta: &Path) -> Result<(), String> {
        let datos = serde_json::to_vec(self).map_err(|e| undaload_engines::fallos::causa(&e))?;
        guardado::guardar(&archivo(carpeta), &datos).map_err(undaload_engines::fallos::en_frase)
    }

    /// Se ha visto una página.
    pub fn visitar(&mut self, url: &str, titulo: &str, ahora: i64) {
        if !self.recordar
            || url.len() > LARGO
            || direccion::sitio(url).is_none()
            || vetada(url, titulo)
        {
            return;
        }
        let antes = self.visitas.iter().position(|v| v.url == url);
        let veces = antes.map_or(0, |i| self.visitas.remove(i).veces);
        self.visitas.insert(
            0,
            Visita {
                url: url.to_owned(),
                titulo: corto(titulo),
                cuando: ahora,
                veces: veces.saturating_add(1),
            },
        );
        self.visitas.truncate(TOPE);
    }

    /// Una página vista ha dicho cómo se llama, o ha cambiado de nombre.
    pub fn titular(&mut self, url: &str, titulo: &str) {
        if vetada(url, titulo) {
            return self.olvidar(url);
        }
        if let Some(v) = self.visitas.iter_mut().find(|v| v.url == url)
            && !titulo.trim().is_empty()
        {
            v.titulo = corto(titulo);
        }
    }

    /// Olvida una.
    pub fn olvidar(&mut self, url: &str) {
        self.visitas.retain(|v| v.url != url);
    }

    /// Olvida lo de `desde` en adelante; sin fecha, todo.
    pub fn olvidar_desde(&mut self, desde: Option<i64>) {
        match desde {
            Some(desde) => self.visitas.retain(|v| v.cuando < desde),
            None => self.visitas.clear(),
        }
        self.ultimas.clear();
    }

    /// ¿Está marcada?
    pub fn marcada(&self, url: &str) -> bool {
        self.marcadores.iter().any(|m| m.url == url)
    }

    /// La marca, o le quita la marca. Dice si ha quedado marcada.
    pub fn alternar(&mut self, url: &str, titulo: &str) -> bool {
        if self.marcada(url) {
            self.marcadores.retain(|m| m.url != url);
            return false;
        }
        let titulo = corto(titulo);
        self.marcadores.push(Marcador {
            url: url.to_owned(),
            titulo: if titulo.is_empty() {
                direccion::sitio(url).unwrap_or_default()
            } else {
                titulo
            },
        });
        true
    }

    /// Lo que se propone con eso escrito: lo marcado y lo más visitado, sin repetir.
    pub fn proponer(&self, escrito: &str, cuantas: usize) -> Vec<Propuesta> {
        let palabras: Vec<String> = escrito.split_whitespace().map(str::to_lowercase).collect();
        if palabras.is_empty() {
            return Vec::new();
        }
        let casa = |url: &str, titulo: &str| {
            let todo = format!("{} {}", visible(url), titulo).to_lowercase();
            palabras.iter().all(|p| todo.contains(p.as_str()))
        };
        // Empezar por lo escrito dice mucho más que llevarlo dentro.
        let empieza = |url: &str| {
            visible(url)
                .to_lowercase()
                .starts_with(palabras[0].as_str())
        };
        let mut salen: Vec<(u32, Propuesta)> = self
            .marcadores
            .iter()
            .filter(|m| casa(&m.url, &m.titulo))
            .map(|m| {
                let puntos = 1_000 + if empieza(&m.url) { 10_000 } else { 0 };
                (puntos, propuesta(&m.url, &m.titulo, true))
            })
            .collect();
        for v in self.visitas.iter().filter(|v| casa(&v.url, &v.titulo)) {
            if salen.iter().any(|(_, p)| p.url == v.url) {
                continue;
            }
            let puntos = v.veces.min(900) + if empieza(&v.url) { 10_000 } else { 0 };
            salen.push((puntos, propuesta(&v.url, &v.titulo, false)));
        }
        salen.sort_by_key(|(puntos, _)| std::cmp::Reverse(*puntos));
        salen.into_iter().map(|(_, p)| p).take(cuantas).collect()
    }

    /// Lo grande que se ve esa web.
    pub fn tamano(&self, url: &str) -> f64 {
        direccion::sitio(url)
            .and_then(|s| self.tamanos.get(&s).copied())
            .unwrap_or(1.0)
    }

    /// Un paso más grande o más pequeña. Da el tamaño que queda.
    pub fn ampliar(&mut self, url: &str, hacia: Hacia) -> f64 {
        let Some(sitio) = direccion::sitio(url) else {
            return 1.0;
        };
        let ahora = self.tamano(url);
        let nuevo = match hacia {
            Hacia::Mas => TAMANOS.iter().copied().find(|t| *t > ahora + 0.001),
            Hacia::Menos => TAMANOS.iter().rev().copied().find(|t| *t < ahora - 0.001),
            Hacia::ElSuyo => Some(1.0),
        }
        .unwrap_or(ahora);
        if (nuevo - 1.0).abs() < 0.001 {
            self.tamanos.remove(&sitio);
        } else {
            self.tamanos.insert(sitio, nuevo);
        }
        nuevo
    }
}

/// Hacia dónde cambia el tamaño.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hacia {
    Mas,
    Menos,
    ElSuyo,
}

fn propuesta(url: &str, titulo: &str, marcada: bool) -> Propuesta {
    Propuesta {
        url: url.to_owned(),
        titulo: titulo.to_owned(),
        marcada,
    }
}

fn corto(texto: &str) -> String {
    texto.trim().chars().take(300).collect()
}

/// Una dirección como se lee: sin «https://», sin «www.» y sin la barra del final.
pub fn visible(url: &str) -> String {
    let Some(sitio) = direccion::sitio(url) else {
        return url.to_owned();
    };
    let resto = url
        .split_once("://")
        .and_then(|(_, r)| r.find(['/', '?', '#']).map(|i| &r[i..]))
        .unwrap_or_default();
    let sin_cifrar = if url.starts_with("http://") {
        "http://"
    } else {
        ""
    };
    let resto = if resto == "/" { "" } else { resto };
    format!("{sin_cifrar}{sitio}{resto}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_vetado_no_se_recuerda_ni_si_se_sabe_despues() {
        let vetado = crate::consultor::vetada_de_muestra();
        let mut l = Libro::default();
        l.visitar("https://a.example/", &vetado, 10);
        l.visitar(&format!("https://b.example/{vetado}"), "", 20);
        assert!(l.visitas.is_empty());
        l.visitar("https://c.example/", "", 30);
        l.titular("https://c.example/", &vetado);
        assert!(l.visitas.is_empty(), "su título llega más tarde");
    }

    #[test]
    fn se_recuerda_una_vez_y_se_olvida_de_verdad() {
        let mut l = Libro::default();
        l.visitar("https://a.example/", "A", 10);
        l.visitar("https://b.example/", "B", 20);
        l.visitar("https://a.example/", "A de nuevo", 30);
        l.visitar("about:blank", "", 40);
        let ve: Vec<(&str, u32)> = l
            .visitas
            .iter()
            .map(|v| (v.titulo.as_str(), v.veces))
            .collect();
        assert_eq!(ve, [("A de nuevo", 2), ("B", 1)]);
        l.titular("https://b.example/", " B entera ");
        l.titular("https://b.example/", " ");
        l.titular("https://nunca.example/", "No");
        assert_eq!(
            (l.visitas.len(), l.visitas[1].titulo.as_str()),
            (2, "B entera")
        );
        l.olvidar_desde(Some(25));
        assert_eq!(l.visitas.len(), 1);
        l.recordar = false;
        l.visitar("https://c.example/", "C", 50);
        assert_eq!(l.visitas.len(), 1);
        l.olvidar_desde(None);
        assert!(l.visitas.is_empty());
    }

    #[test]
    fn propone_lo_que_empieza_igual_y_no_repite_lo_marcado() {
        let mut l = Libro::default();
        l.visitar("https://www.archive.org/details/x", "Una peli de 1927", 1);
        l.visitar("https://noticias.example/el-archive", "Noticias", 2);
        l.visitar("https://noticias.example/el-archive", "Noticias", 3);
        assert!(l.alternar("https://www.archive.org/details/x", "Una peli de 1927"));
        let salen = l.proponer("arch", 5);
        assert_eq!(salen.len(), 2);
        assert!(salen[0].marcada && salen[0].url.contains("archive.org"));
        assert_eq!(l.proponer("peli 1927", 5).len(), 1);
        assert!(l.proponer("  ", 5).is_empty());
        assert!(!l.alternar("https://www.archive.org/details/x", ""));
    }

    #[test]
    fn el_tamano_va_por_web_y_a_pasos() {
        let mut l = Libro::default();
        let url = "https://www.a.example/x";
        assert!((l.ampliar(url, Hacia::Mas) - 1.1).abs() < 0.001);
        assert!((l.tamano("https://a.example/y") - 1.1).abs() < 0.001);
        assert!((l.tamano("https://b.example/") - 1.0).abs() < 0.001);
        l.ampliar(url, Hacia::Menos);
        assert!(l.tamanos.is_empty());
    }

    #[test]
    fn va_y_vuelve_del_disco_y_uno_roto_se_aparta() {
        let carpeta = std::env::temp_dir().join(format!("undaload-libro-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        let mut l = Libro::default();
        l.visitar("https://a.example/", "A", 1);
        l.guardar(&carpeta).expect("guarda");
        assert_eq!(Libro::leer(&carpeta), l);
        // Cada uno roto se aparta con su nombre: el segundo no se lleva al primero.
        for roto in ["{roto", r#"{"marcadores":3}"#] {
            std::fs::write(archivo(&carpeta), roto).expect("rompe");
            let de_nuevo = Libro::leer(&carpeta);
            assert!(de_nuevo.marcadores.is_empty() && !de_nuevo.recordar);
            de_nuevo.guardar(&carpeta).expect("guarda");
            let apartados = guardado::apartados(|r| r == archivo(&carpeta));
            let esta = apartados[0].esta.as_ref().expect("apartado");
            assert_eq!(std::fs::read_to_string(esta).expect("lee"), roto);
        }
        std::fs::remove_dir_all(&carpeta).expect("limpia");
    }

    #[test]
    fn la_direccion_se_lee() {
        assert_eq!(visible("https://www.a.example/"), "a.example");
        assert_eq!(visible("https://a.example/x?y#z"), "a.example/x?y#z");
        assert_eq!(visible("http://a.example/x"), "http://a.example/x");
    }
}
