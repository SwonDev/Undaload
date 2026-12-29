//! Lo que se sabe de cada episodio de lo que se sigue: desde cuándo se conoce, qué copia se tiene y
//! si ya se ha cambiado por una mejor. Lo comparten la tarea que mira las fuentes y la interfaz.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use undaload_engines::guardado;
use undaload_sources::torznab::TorznabConfig;

use crate::eleccion::{self, Criterio, Porque, Version};
use crate::state::Resultado;

/// Episodios que se recuerdan.
const MEMORIA: usize = 500;
/// Pasado este tiempo ya no se le busca una copia mejor a un episodio.
pub const PLAZO_MEJORA: i64 = 14 * 24 * 60 * 60;

/// Una copia que se ha pedido.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Copia {
    /// Clave del resultado que se pidió.
    pub clave: String,
    /// Identificador de la descarga, cuando el motor la acepta.
    pub id: Option<String>,
    /// Lo que anunciaba.
    pub version: Version,
    /// Cuándo se pidió, en segundos Unix.
    pub cuando: i64,
    /// Aviso que queda por dar por entregado cuando el motor conteste; vacío si no hay.
    pub aviso: String,
}

/// La única mejora que se intenta por episodio.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mejora {
    /// Aún no se ha intentado.
    #[default]
    Ninguna,
    /// Bajando o comprobándose; la de antes sigue en su sitio.
    EnCurso(Copia),
    /// Intentada, saliera bien o mal: no se repite.
    Usada,
}

/// Un episodio de algo que se sigue.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Episodio {
    /// Cuándo se vio por primera vez, en segundos Unix.
    pub desde: i64,
    /// La copia que se tiene o se está bajando.
    pub copia: Option<Copia>,
    /// Si ya se cambió por otra.
    pub mejora: Mejora,
    /// Cuándo se preguntó por última vez a todas las fuentes por una copia mejor.
    pub mirada_mejora: i64,
    /// Avisos de este episodio que ya han llegado a la persona.
    pub avisados: Vec<String>,
    /// Las que había cuando se eligió, y por qué no fueron ellas.
    pub no_elegidas: Vec<NoElegida>,
}

/// Una copia que no se eligió. De ella no se guarda el enlace: los de un indexador llevan una clave de la persona.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoElegida {
    pub titulo: String,
    /// De qué fuente venía, dicho.
    pub fuente: String,
    pub tamano: Option<u64>,
    pub porque: Porque,
}

/// Las que se recuerdan de cada episodio: las que más cerca estuvieron.
const NO_ELEGIDAS: usize = 8;

/// Lo que ya se conoce de las obras de una persona.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Conocidas {
    /// Cuándo se miró por última vez.
    pub mirada: i64,
    /// Las que ya estaban o ya se han ofrecido.
    pub ids: Vec<String>,
    /// Las nuevas de las que se ha avisado sin copias todavía.
    pub avisadas: Vec<String>,
}

/// Lo que va al disco.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Guardado {
    episodios: BTreeMap<String, Episodio>,
    obras: BTreeMap<String, Conocidas>,
    miradas: BTreeMap<String, i64>,
}

/// El registro y lo que hace falta para decidir.
#[derive(Debug, Default)]
pub struct Registro {
    ruta: Option<PathBuf>,
    /// Cuántas veces se ha pedido guardarlo, y cuál es la última escrita.
    va: u64,
    escrita: Arc<Mutex<u64>>,
    /// Por la clave del episodio: «silo s02e05».
    pub episodios: BTreeMap<String, Episodio>,
    /// Cuándo se miró por última vez cada serie sin dejar nada atrás, por su nombre.
    pub miradas: BTreeMap<String, i64>,
    /// Por el identificador de la persona.
    pub obras: BTreeMap<String, Conocidas>,
    /// A quién se sigue; lo pone al día la interfaz.
    pub personas: Vec<crate::personas::Persona>,
    /// Lo que pide la persona y da su equipo; lo pone al día la interfaz.
    pub criterio: Criterio,
    /// Sus indexadores, para preguntarles también.
    pub indexadores: Vec<TorznabConfig>,
    /// Y las webs que ha añadido.
    pub webs: Vec<undaload_sources::propio::Buscador>,
    /// Si se cambian las copias por otras mejores.
    pub mejorar: bool,
    /// Cuándo sale cada episodio de lo que se sigue.
    pub publicas: crate::proximos::Publicas,
    /// Las reglas de la persona: de una serie pueden decir el idioma.
    pub reglas: Vec<crate::reglas::Regla>,
}

/// El registro, compartido.
pub type Seguidos = Arc<Mutex<Registro>>;

/// Lo coge; un fallo a media escritura en memoria no deja nada a medias que importe.
pub fn abrir(seguidos: &Seguidos) -> MutexGuard<'_, Registro> {
    seguidos.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Registro {
    /// Pone lo guardado en `ruta`. Si no se puede leer se empieza de cero, sin mejorar nada de antes.
    pub fn leer(&mut self, ruta: Option<&Path>) {
        let guardado: Guardado = ruta
            .and_then(|r| guardado::leer(r, |b| serde_json::from_slice(b).ok()))
            .unwrap_or_default();
        self.episodios = guardado.episodios;
        self.obras = guardado.obras;
        self.miradas = guardado.miradas;
        self.publicas.leer(ruta);
        self.ruta = ruta.map(Path::to_path_buf);
    }

    /// El episodio, apuntándolo si es nuevo.
    pub fn episodio(&mut self, clave: &str, ahora: i64) -> &mut Episodio {
        self.episodios
            .entry(clave.to_owned())
            .or_insert_with(|| Episodio {
                desde: ahora,
                ..Episodio::default()
            })
    }

    /// Apunta por qué no se eligieron las demás copias de un episodio.
    pub fn apuntar_no_elegidas(
        &mut self,
        clave: &str,
        copias: &[Resultado],
        elegida: Option<&Resultado>,
        criterio: &Criterio,
        ahora: i64,
    ) {
        let mut demas: Vec<&Resultado> = copias
            .iter()
            .filter(|r| elegida.is_none_or(|e| e.clave() != r.clave()))
            .collect();
        // Lo que no se puede bajar va detrás, por mucho que anuncie.
        demas.sort_by_cached_key(|r| {
            let leida = &crate::entera::leido(r).publicacion;
            std::cmp::Reverse((
                eleccion::sirve(r, criterio),
                eleccion::nota(r, leida, 1, criterio),
            ))
        });
        demas.truncate(NO_ELEGIDAS);
        self.episodio(clave, ahora).no_elegidas = demas
            .into_iter()
            .map(|r| NoElegida {
                titulo: r.hit.title.chars().take(200).collect(),
                fuente: r.hit.source.label().to_owned(),
                tamano: r.hit.size,
                porque: eleccion::por_que_no(r, elegida, criterio),
            })
            .collect();
    }

    /// Da por recibido un aviso. Se hace cuando la persona ya lo tiene, nunca antes: si la app se
    /// cierra entre medias, se vuelve a dar.
    pub fn entregar(&mut self, clave: &str, aviso: &str, ahora: i64) {
        let avisados = &mut self.episodio(clave, ahora).avisados;
        if !aviso.is_empty() && !avisados.iter().any(|a| a == aviso) {
            avisados.push(aviso.to_owned());
        }
    }

    /// Lo que lo guarda, soltando los más antiguos si son demasiados. Se escribe después de soltar el registro: el disco puede
    /// tardar, y la ventana también lo mira.
    pub fn por_guardar(&mut self) -> Escritura {
        while self.episodios.len() > MEMORIA {
            let Some(viejo) = self
                .episodios
                .iter()
                .min_by_key(|(_, e)| e.desde)
                .map(|(clave, _)| clave.clone())
            else {
                break;
            };
            self.episodios.remove(&viejo);
        }
        self.va += 1;
        Escritura {
            ruta: self.ruta.clone(),
            guardado: Guardado {
                episodios: self.episodios.clone(),
                obras: self.obras.clone(),
                miradas: self.miradas.clone(),
            },
            va: self.va,
            escrita: Arc::clone(&self.escrita),
        }
    }

    /// Lo guarda ahora.
    ///
    /// # Errors
    /// Si no se puede escribir; en memoria sigue apuntado.
    #[cfg(test)]
    pub fn guardar(&mut self) -> undaload_engines::Result<()> {
        self.por_guardar().escribir()
    }
}

/// El registro como estaba al pedir que se guardara.
#[must_use = "aún no se ha escrito"]
pub struct Escritura {
    ruta: Option<PathBuf>,
    guardado: Guardado,
    va: u64,
    /// La última que se ha escrito.
    escrita: Arc<Mutex<u64>>,
}

impl Escritura {
    /// Espera al disco: nunca desde el hilo de la ventana. Si otra posterior se le ha adelantado, no la pisa.
    ///
    /// # Errors
    /// Si no se puede escribir; en memoria sigue apuntado.
    pub fn escribir(self) -> undaload_engines::Result<()> {
        let Some(ruta) = &self.ruta else {
            return Ok(());
        };
        let mut escrita = self.escrita.lock().unwrap_or_else(PoisonError::into_inner);
        if *escrita > self.va {
            return Ok(());
        }
        guardado::guardar_con_anterior(ruta, &serde_json::to_vec(&self.guardado)?)?;
        *escrita = self.va;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_apuntado_sobrevive_a_cerrar_la_app_tambien_a_media_mejora() {
        let carpeta =
            std::env::temp_dir().join(format!("undaload-seguidos-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).expect("carpeta temporal");
        let ruta = carpeta.join("seguidos.json");
        let mut registro = Registro::default();
        registro.leer(Some(&ruta));
        registro.episodio("silo s02e05", 7).mejora = Mejora::EnCurso(Copia {
            clave: "abc".to_owned(),
            ..Copia::default()
        });
        registro.guardar().expect("guardar");
        let mut otra_vez = Registro::default();
        otra_vez.leer(Some(&ruta));
        assert_eq!(otra_vez.episodios, registro.episodios);
        for i in 0..MEMORIA as i64 + 3 {
            otra_vez.episodio(&format!("x s01e{i}"), 100 + i);
        }
        otra_vez.guardar().expect("guardar");
        assert_eq!(otra_vez.episodios.len(), MEMORIA);
        assert!(!otra_vez.episodios.contains_key("silo s02e05"));
        let _ = std::fs::remove_dir_all(carpeta);
    }
}
