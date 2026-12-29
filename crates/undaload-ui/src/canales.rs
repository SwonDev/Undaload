//! Canales RSS de la persona: cada rato se leen y lo nuevo que cumple su regla se enseña y, si así
//! se pidió, se descarga. La dirección entera va al Llavero: muchos sitios meten en ella una clave
//! personal, y no hay forma segura de adivinar cuáles.

pub mod dentro;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;

use crate::consultor::{self, InfraRed};
use crate::eleccion::{self, Criterio};
use crate::formato::llano;
use crate::seguimiento::{Vistos, episodio};
use crate::state::Resultado;

/// Novedades de un canal que se aceptan en una vuelta: uno que cambia sus identificadores no puede
/// llenar el disco. Es lo que cabe en casi cualquier canal, así que lo nuevo no se queda fuera.
const POR_VUELTA: usize = 100;

/// Un canal, tal como se guarda.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Canal {
    /// Identificador; nombra su dirección en el Llavero.
    pub id: String,
    /// Nombre que se da él mismo.
    pub nombre: String,
    /// Qué interesa de él.
    pub regla: Regla,
    /// Descargar lo nuevo sin preguntar.
    pub bajar: bool,
    /// Dónde se guarda lo que se baja de él; sin ella, donde lo demás.
    #[serde(default)]
    pub carpeta: Option<PathBuf>,
    /// No se lee hasta que la persona lo siga otra vez.
    #[serde(default)]
    pub en_pausa: bool,
}

/// Qué títulos interesan.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Regla {
    /// Palabras que tienen que estar todas; vacío es todo. `1080p|2160p` vale con una de las dos.
    pub contiene: String,
    /// Palabras de las que no puede estar ninguna.
    pub excluye: String,
}

impl Regla {
    /// ¿Interesa este título? Sin distinguir tildes ni mayúsculas.
    pub fn cumple(&self, titulo: &str) -> bool {
        let titulo = llano(titulo);
        let esta = |palabra: &str| {
            palabra
                .split('|')
                .any(|una| !una.is_empty() && titulo.contains(una))
        };
        llano(&self.contiene).split_whitespace().all(esta)
            && !llano(&self.excluye).split_whitespace().any(esta)
    }
}

/// Los canales con su dirección, compartidos con la tarea que los mira.
pub type Canales = Arc<Mutex<Vec<(Canal, String)>>>;

/// Lo que ha dado un canal en una vuelta.
#[derive(Debug)]
pub struct Vuelta {
    /// Canal.
    pub id: String,
    /// Lo nuevo que cumple la regla, o por qué no se pudo leer.
    pub nuevos: Result<Vec<Resultado>, String>,
    /// La primera lectura: cuántas entradas había ya, que no se bajan.
    pub anteriores: Option<usize>,
}

/// Lee todos los canales. Uno que falla no afecta a los demás.
pub async fn mirar(
    canales: &Canales,
    vistos: &mut Vistos,
    criterio: &Criterio,
    infra: &InfraRed,
) -> Vec<Vuelta> {
    let canales = canales
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let mut vueltas = Vec::new();
    for (canal, url) in canales {
        if canal.en_pausa {
            // Al seguirlo se empieza de cero: lo que salga mientras no llega todo de golpe.
            vistos.olvidar(&format!("canal {}", canal.id));
            continue;
        }
        let mut anteriores = None;
        let nuevos = consultor::canal(&url, infra).await.map(|(_, leidos)| {
            if !vistos.contiene(&format!("canal {}", canal.id)) {
                anteriores = Some(leidos.len());
            }
            elegir(&canal, leidos, vistos, criterio)
        });
        vueltas.push(Vuelta {
            id: canal.id,
            nuevos,
            anteriores,
        });
    }
    vueltas
}

/// Guarda lo visto cuando la interfaz dice que ya lo tiene: si la app se cierra antes, lo nuevo se
/// vuelve a dar. Si no se puede escribir, se cuenta por qué.
pub async fn guardar_al_recibir(
    vistos: &mut Vistos,
    recibido: oneshot::Receiver<()>,
) -> Result<(), String> {
    if recibido.await.is_err() {
        return Ok(());
    }
    vistos
        .intentar_guardar()
        .map_err(undaload_engines::fallos::en_frase)
}

/// De lo leído, lo que no se había visto y cumple la regla. La primera vez no hay novedades: se
/// apunta lo que ya había.
fn elegir(
    canal: &Canal,
    leidos: Vec<Resultado>,
    vistos: &mut Vistos,
    criterio: &Criterio,
) -> Vec<Resultado> {
    let estreno = vistos.apuntar(format!("canal {}", canal.id));
    let mut nuevos: Vec<Resultado> = Vec::new();
    // Bajando solo, de cada capítulo basta una versión: dónde está la de cada uno en `nuevos`.
    let mut capitulos: HashMap<String, usize> = HashMap::new();
    for r in leidos {
        // Lo que no cabe en esta vuelta se queda sin apuntar: sale en la siguiente.
        if nuevos.len() == POR_VUELTA {
            break;
        }
        if !vistos.apuntar(format!("canal {} {}", canal.id, r.clave()))
            || estreno
            || !r.descargable()
            || !canal.regla.cumple(&r.hit.title)
        {
            continue;
        }
        let Some(capitulo) = episodio(&r.hit.title).filter(|_| canal.bajar) else {
            nuevos.push(r);
            continue;
        };
        // Entre las versiones que llegan juntas se queda la mejor; una corregida cuenta como otra.
        if let Some(&puesta) = capitulos.get(&capitulo) {
            let dos = [nuevos[puesta].clone(), r];
            if let Some(mejor) = eleccion::elegir(&dos, criterio) {
                nuevos[puesta] = mejor.clone();
            }
        } else if vistos.apuntar(format!("canal {} {capitulo}", canal.id)) {
            capitulos.insert(capitulo, nuevos.len());
            nuevos.push(r);
        }
    }
    nuevos
}

#[cfg(test)]
mod tests {
    use super::*;
    use undaload_sources::{Category, SourceKind};

    fn leido(titulo: &str) -> Resultado {
        crate::escenas::resultado(titulo, SourceKind::Torznab, Category::Tv, 1, 1)
    }

    #[tokio::test]
    async fn lo_de_un_canal_solo_se_da_por_visto_cuando_la_interfaz_lo_tiene() {
        let carpeta = std::env::temp_dir().join(format!("undaload-canal-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).expect("carpeta temporal");
        let ruta = carpeta.join("episodios.json");
        let mut vistos = Vistos::leer(Some(&ruta));
        vistos.apuntar("canal c1 abc".to_owned());
        // La interfaz no llega a contestar: no se guarda nada.
        let (dice, recibido) = oneshot::channel::<()>();
        drop(dice);
        assert_eq!(guardar_al_recibir(&mut vistos, recibido).await, Ok(()));
        assert!(!Vistos::leer(Some(&ruta)).contiene("canal c1 abc"));
        let (dice, recibido) = oneshot::channel();
        dice.send(()).expect("enviado");
        assert_eq!(guardar_al_recibir(&mut vistos, recibido).await, Ok(()));
        assert!(Vistos::leer(Some(&ruta)).contiene("canal c1 abc"));
        let _ = std::fs::remove_dir_all(carpeta);
    }

    #[test]
    fn la_regla_no_distingue_tildes_ni_mayusculas() {
        let regla = Regla {
            contiene: "canción 1080P".into(),
            excluye: "cam telesync".into(),
        };
        assert!(regla.cumple("La Cancion del Mar 1080p WEB"));
        assert!(!regla.cumple("La canción del mar 720p"));
        assert!(!regla.cumple("La canción del mar 1080p CAM"));
        assert!(Regla::default().cumple("cualquier cosa"));
        let alguna = Regla {
            contiene: "mar 1080p|2160p".into(),
            ..Regla::default()
        };
        assert!(alguna.cumple("El mar 2160p") && alguna.cumple("El mar 1080p"));
        assert!(!alguna.cumple("El mar 720p"));
    }

    #[test]
    fn lo_que_no_cabe_en_una_vuelta_sale_en_la_siguiente() {
        let canal = Canal {
            id: "c3".into(),
            ..Canal::default()
        };
        let mut vistos = Vistos::leer(None);
        assert!(
            elegir(
                &canal,
                vec![leido("Vieja")],
                &mut vistos,
                &Criterio::default()
            )
            .is_empty()
        );
        let tanda: Vec<Resultado> = (0..POR_VUELTA + 5)
            .map(|i| leido(&format!("Nueva {i}")))
            .collect();
        assert_eq!(
            elegir(&canal, tanda.clone(), &mut vistos, &Criterio::default()).len(),
            POR_VUELTA
        );
        assert_eq!(
            elegir(&canal, tanda, &mut vistos, &Criterio::default()).len(),
            5
        );
    }

    #[test]
    fn uno_en_pausa_no_se_lee_y_al_seguirlo_no_llega_todo_de_golpe() {
        let mut canal = Canal {
            id: "c4".into(),
            en_pausa: true,
            ..Canal::default()
        };
        let mut vistos = Vistos::leer(None);
        elegir(
            &canal,
            vec![leido("Vieja")],
            &mut vistos,
            &Criterio::default(),
        );
        // Si se leyera, esta dirección daría un fallo.
        let canales = Arc::new(Mutex::new(vec![(canal.clone(), "nada".to_owned())]));
        let vueltas = tokio::runtime::Runtime::new()
            .expect("tokio")
            .block_on(mirar(
                &canales,
                &mut vistos,
                &Criterio::default(),
                &InfraRed::nueva(),
            ));
        assert!(vueltas.is_empty());
        canal.en_pausa = false;
        let mut ahora = |titulos: &[&str]| {
            let leidos = titulos.iter().map(|t| leido(t)).collect();
            elegir(&canal, leidos, &mut vistos, &Criterio::default()).len()
        };
        assert_eq!(ahora(&["Vieja", "Mientras"]), 0);
        assert_eq!(ahora(&["Vieja", "Mientras", "Nueva"]), 1);
    }

    #[test]
    fn al_bajar_solo_no_repite_capitulo() {
        let canal = Canal {
            id: "c2".into(),
            bajar: true,
            ..Canal::default()
        };
        let mut vistos = Vistos::leer(None);
        assert!(
            elegir(
                &canal,
                vec![leido("Otra S01E01")],
                &mut vistos,
                &Criterio::default()
            )
            .is_empty()
        );
        let nuevos = elegir(
            &canal,
            vec![
                leido("Silo.S03E04.1080p.WEB"),
                leido("Silo S03E04 720p HDTV"),
                leido("Silo S03E04 PROPER 1080p"),
                leido("Silo S03E05 1080p"),
                leido("Una película 1080p"),
            ],
            &mut vistos,
            &Criterio::default(),
        );
        let titulos: Vec<&str> = nuevos.iter().map(|r| r.hit.title.as_str()).collect();
        assert_eq!(titulos.len(), 4, "{titulos:?}");
        assert!(!titulos.contains(&"Silo S03E04 720p HDTV"));
        // La mejor de las que llegan juntas, venga en el orden que venga.
        let nuevos = elegir(
            &canal,
            vec![
                leido("Silo S03E06 720p HDTV"),
                leido("Silo S03E06 1080p WEB Castellano"),
            ],
            &mut vistos,
            &Criterio::default(),
        );
        assert_eq!(nuevos.len(), 1);
        assert_eq!(nuevos[0].hit.title, "Silo S03E06 1080p WEB Castellano");
    }

    #[test]
    fn lo_que_ya_habia_no_es_novedad_y_nada_se_repite() {
        let canal = Canal {
            id: "c1".into(),
            regla: Regla {
                contiene: "linux".into(),
                ..Regla::default()
            },
            ..Canal::default()
        };
        let mut vistos = Vistos::leer(None);
        assert!(
            elegir(
                &canal,
                vec![leido("Linux 1")],
                &mut vistos,
                &Criterio::default()
            )
            .is_empty()
        );
        let segunda = vec![leido("Linux 1"), leido("Linux 2"), leido("Otra cosa")];
        let nuevos = elegir(&canal, segunda.clone(), &mut vistos, &Criterio::default());
        assert_eq!(nuevos.len(), 1);
        assert_eq!(nuevos[0].hit.title, "Linux 2");
        assert!(elegir(&canal, segunda, &mut vistos, &Criterio::default()).is_empty());
    }
}
