//! Preguntar qué es la obra a las fichas públicas y recordarlo, para no volver a preguntar lo mismo.
//!
//! Solo sale el título. Con la búsqueda privada va por Tor o no va, y entonces no se apunta nada; tampoco si no
//! se guardan las búsquedas recientes, porque lo guardado dice qué se ha buscado.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use undaload_engines::guardado;
use undaload_sources::fichas::{self, Ficha, LoDe};
use undaload_sources::{Category, rank};

use super::argumento::{Argumento, Argumentos};
use super::{este_año, sin_año, solo_nombre};
use crate::consultor;
use crate::runtime::{self, Evento};
use crate::state::State;

/// Lo que se espera a las fichas antes de seguir sin ellas; por Tor, más.
const PLAZO: Duration = Duration::from_secs(12);
const PLAZO_TOR: Duration = Duration::from_secs(45);
/// Cuándo se vuelve a preguntar por lo que ha llegado a medias o no ha llegado, mientras no se busque otra cosa: pasado el
/// minuto por el que cuentan, y cada vez con más calma.
const COMPLETAR: [Duration; 4] = [
    Duration::from_secs(65),
    Duration::from_secs(130),
    Duration::from_secs(5 * 60),
    Duration::from_secs(15 * 60),
];
/// Más allá, quien buscaba ya está a otra cosa: la próxima vez que lo busque se pregunta de nuevo.
const HASTA_CUANDO: Duration = Duration::from_secs(70 * 60);
/// Una serie en emisión cambia cada semana; lo demás, casi nunca.
const DE_LO_QUE_SIGUE: i64 = 2 * 24 * 60 * 60;
const DE_LO_DEMAS: i64 = 30 * 24 * 60 * 60;
/// Dónde se guarda de qué va cada serie.
pub(super) const DE_QUE_VAN: &str = "argumentos.json";
/// Fichas que se recuerdan.
const CABEN: usize = 150;

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Guardada {
    cuando: i64,
    ficha: Ficha,
    /// Se pidió sin guardar las búsquedas: no va al disco tampoco después.
    #[serde(skip)]
    solo_en_memoria: bool,
}

impl Guardada {
    fn vale(&self, ahora: i64) -> bool {
        let dura = match &self.ficha.serie {
            Some(s) if s.sigue => DE_LO_QUE_SIGUE,
            _ => DE_LO_DEMAS,
        };
        (0..dura).contains(&(ahora - self.cuando))
    }
}

/// Las fichas que ya se han pedido.
#[derive(Debug, Default)]
pub struct Archivo {
    /// Nada hasta que se lee del disco.
    fichas: Mutex<Option<BTreeMap<String, Guardada>>>,
    /// De qué va cada serie.
    pub(super) argumentos: Argumentos,
}

impl Archivo {
    fn con<T>(
        &self,
        ruta: Option<&PathBuf>,
        que: impl FnOnce(&mut BTreeMap<String, Guardada>) -> T,
    ) -> T {
        let mut fichas = self.fichas.lock().unwrap_or_else(PoisonError::into_inner);
        let suyas = fichas.get_or_insert_with(|| {
            ruta.and_then(|r| std::fs::read(r).ok())
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default()
        });
        que(suyas)
    }

    /// La que se tiene, y si aún vale. Una vieja se enseña igual mientras se pide la nueva.
    fn buscar(&self, ruta: Option<&PathBuf>, clave: &str, ahora: i64) -> Option<(Ficha, bool)> {
        self.con(ruta, |f| {
            f.get(clave).map(|g| (g.ficha.clone(), g.vale(ahora)))
        })
    }

    fn apuntar(&self, ruta: Option<&PathBuf>, clave: String, ficha: Ficha, ahora: i64) {
        self.con(ruta, |fichas| {
            if fichas.len() >= CABEN
                && let Some(vieja) = fichas
                    .iter()
                    .min_by_key(|(_, g)| g.cuando)
                    .map(|(c, _)| c.clone())
            {
                fichas.remove(&vieja);
            }
            fichas.insert(
                clave,
                Guardada {
                    cuando: ahora,
                    ficha,
                    solo_en_memoria: ruta.is_none(),
                },
            );
            let van: BTreeMap<_, _> = fichas.iter().filter(|(_, g)| !g.solo_en_memoria).collect();
            if let Some(ruta) = ruta
                && let Ok(bytes) = serde_json::to_vec(&van)
            {
                // Es una copia de algo público: si no se puede guardar, se vuelve a pedir.
                let _ = guardado::guardar(ruta, &bytes);
            }
        });
    }

    fn vaciar(&self) {
        *self.fichas.lock().unwrap_or_else(PoisonError::into_inner) = Some(BTreeMap::new());
        self.argumentos.vaciar();
    }
}

/// ¿Se puede preguntar por esto?
fn procede(s: &State, texto: &str) -> bool {
    let con_ficha = matches!(
        s.categoria,
        None | Some(
            Category::Movies
                | Category::Tv
                | Category::Anime
                | Category::Music
                | Category::Libros
                | Category::Games
        )
    );
    s.preferencias.datos_publicos && con_ficha && !rank::pide_adultos(texto)
}

/// Pregunta qué es lo que se busca. Dice si ha preguntado: hasta que conteste, la obra no se da por fija.
pub(crate) fn pedir(s: &State, id: u64, texto: &str) -> bool {
    let nombre = solo_nombre(texto);
    if nombre.is_empty() || !procede(s, texto) {
        return false;
    }
    let categoria = s.categoria;
    let privada = s.preferencias.privada;
    let (nombre, lo_de) = match super::de_alguien::lo_de(texto) {
        _ if privada => (nombre, LoDe::EnPrivado),
        // «Lo de Granados» es de Granados; «Cosas de casa», una serie: se pregunta primero por lo escrito.
        Some((LoDe::Alguien, quien)) => (quien, LoDe::Alguien),
        Some((lo_de, _)) => (nombre, lo_de),
        None => (nombre, LoDe::NoConsta),
    };
    let escrito = texto.trim().to_owned();
    let recordar = s.preferencias.recordar_busquedas && !privada;
    let ruta = recordar
        .then(|| s.entorno.junto_a_ajustes("fichas.json"))
        .flatten();
    let archivo = s.entorno.fichas();
    let infra = s.entorno.infra();
    let buzon = s.entorno.buzon();
    let vigente = s.entorno.vigente();
    s.entorno.lanzar(async move {
        let ahora = consultor::ahora();
        let clave = match lo_de {
            LoDe::NoConsta | LoDe::EnPrivado => fichas::clave(&nombre, categoria),
            LoDe::Alguien => fichas::clave(&escrito, categoria),
            LoDe::QuienHace(t) => format!("{} {t:?}", fichas::clave(&nombre, categoria)),
        };
        let guardada = {
            let (archivo, ruta, clave) = (archivo.clone(), ruta.clone(), clave.clone());
            tokio::task::spawn_blocking(move || {
                let argumentos = ruta.as_ref().map(|r| r.with_file_name(DE_QUE_VAN));
                archivo.argumentos.leer(argumentos.as_deref());
                archivo.buscar(ruta.as_ref(), &clave, ahora)
            })
            .await
        };
        let guardada = guardada.ok().flatten();
        let vieja = match guardada {
            Some((ficha, vale)) => {
                buzon.enviar(Evento::Ficha(id, Some(Arc::new(ficha.clone()))));
                if vale {
                    return;
                }
                Some(ficha)
            }
            None => None,
        };
        let averiguar = async || {
            let red = infra.transporte_de_obras()?;
            let plazo = if privada { PLAZO_TOR } else { PLAZO };
            let averiguar_como = async |nombre: &str, lo_de: LoDe| {
                fichas::averiguar(red.as_ref(), nombre, categoria, lo_de)
                    .await
                    .ok()
            };
            let averiguar = async |nombre: &str| averiguar_como(nombre, lo_de).await;
            tokio::time::timeout(plazo, async {
                if lo_de == LoDe::Alguien
                    && let Some(suya) = averiguar_como(&escrito, LoDe::NoConsta).await
                    && suya.sirve()
                {
                    return Some(suya);
                }
                let entera = averiguar(&nombre).await?;
                // «Verano 1993» se llama así; «Nosferatu 1922» es «Nosferatu», y con el año nadie la conoce.
                match sin_año(&nombre, este_año()) {
                    (sin, Some(_)) if !entera.sirve() => averiguar(&sin).await.or(Some(entera)),
                    _ => Some(entera),
                }
            })
            .await
            .ok()?
        };
        let a_medias = |f: &Option<Ficha>| f.as_ref().is_none_or(|f| f.a_medias);
        let mut averiguada = averiguar().await;
        // Con una vieja a la vista, solo se cambia por otra entera y distinta.
        let mejora = |f: &Option<Ficha>| match &vieja {
            Some(v) => !a_medias(f) && f.as_ref() != Some(v),
            None => true,
        };
        if mejora(&averiguada) {
            buzon.enviar(Evento::Ficha(id, averiguada.clone().map(Arc::new)));
        }
        // Las fichas públicas dejan muy pocas preguntas por minuto: lo que falte se completa después, sin que se note.
        for espera in COMPLETAR {
            if !a_medias(&averiguada) {
                break;
            }
            // Si han pedido más calma, cuando digan: preguntar antes no sirve de nada.
            let pedida = infra.calma_de_las_fichas();
            if pedida > HASTA_CUANDO {
                break;
            }
            tokio::time::sleep(espera.max(pedida)).await;
            if vigente.load(Ordering::Relaxed) != id {
                return;
            }
            let otra = averiguar().await;
            if !a_medias(&otra) {
                if mejora(&otra) {
                    buzon.enviar(Evento::Ficha(id, otra.clone().map(Arc::new)));
                }
                averiguada = otra;
            }
        }
        // Lo que se queda a medias no se apunta: la próxima vez puede llegar entero.
        if let Some(ficha) = averiguada.filter(|f| !f.a_medias)
            && !privada
        {
            let _ = tokio::task::spawn_blocking(move || {
                archivo.apuntar(ruta.as_ref(), clave, ficha, ahora);
            })
            .await;
        }
    });
    true
}

/// Llega la ficha, o que no la hay.
pub(crate) fn recibir(s: &mut State, id: u64, ficha: Option<Arc<Ficha>>) {
    /// Nombres con los que se compara cada título: con más, cualquier cosa acaba pareciéndose.
    const NOMBRES: usize = 4;
    let Some(b) = s.busqueda.as_mut().filter(|b| b.id == id) else {
        return;
    };
    b.fichando = false;
    // Si se ha dicho de quién es, ni quien se llama como la obra ni lo suyo tienen que ver con ella.
    let pedida = super::la_pedida(b);
    let ficha = ficha.map(|f| match &f.quien {
        Some(_) => Arc::new(f.sin_quien_no_es(&pedida)),
        None => f,
    });
    // Que no contesten no es que no conste.
    b.no_consta = ficha
        .as_ref()
        .is_some_and(|f| !f.a_medias && !f.sirve() && f.lecturas.is_empty());
    b.ficha = ficha.filter(|f| f.sirve());
    if b.argumento == Argumento::Nada && b.ficha.as_ref().is_some_and(|f| f.serie.is_some()) {
        b.argumento = Argumento::PorPedir;
    }
    let nuevos: Vec<String> = b
        .ficha
        .iter()
        .flat_map(|f| std::iter::once(&f.nombre).chain(f.nombres.iter()))
        // Sin letras latinas ningún buscador de estos lo encuentra mejor.
        .filter(|n| !rank::palabras_clave(n).is_empty() && !b.nombres.contains(n))
        .take(NOMBRES)
        .cloned()
        .collect();
    if !nuevos.is_empty() {
        s.entorno.buzon().enviar(Evento::Nombres(id, nuevos));
    }
    super::de_alguien::preguntar(s, id);
    s.marcar_reordenar();
    let contestadas = s.busqueda.as_ref().is_some_and(|b| b.pendientes() == 0);
    if contestadas {
        super::vuelta::al_acabar(s);
    }
}

/// Olvida todo lo guardado: dice qué se ha buscado.
pub fn olvidar(s: &State) {
    let (archivo, infra) = (s.entorno.fichas(), s.entorno.infra());
    let ruta = s.entorno.junto_a_ajustes("fichas.json");
    let buzon = s.entorno.buzon();
    s.entorno.en_fila(move || {
        archivo.vaciar();
        let suyos = ruta.map(|r| [r.with_file_name(DE_QUE_VAN), r]);
        let suyos = suyos.into_iter().flatten();
        let suyos = suyos.chain(infra.versiones().olvidar());
        runtime::olvidar_archivos(&buzon, suyos, |causa| {
            tf!("No se ha podido borrar lo que has buscado: {causa}")
        });
    });
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::runtime::Entorno;
    use undaload_sources::fichas::Serie;

    /// Lo buscado seguía en el disco y nadie lo decía. Lo que sí se puede borrar se va igual.
    #[test]
    fn si_lo_buscado_no_se_puede_borrar_se_dice() {
        let raiz = std::env::temp_dir().join(format!("undaload-olvidar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&raiz);
        let mut s = State {
            entorno: Entorno::en(&raiz, &raiz.join("Descargas")).expect("carpeta de la prueba"),
            ..State::default()
        };
        let suyo = |s: &State, nombre: &str| s.entorno.junto_a_ajustes(nombre).expect("ruta");
        let (fichas, argumentos) = (suyo(&s, "fichas.json"), suyo(&s, DE_QUE_VAN));
        let mut olvidado = || {
            std::fs::write(&argumentos, "{}").expect("argumentos");
            olvidar(&s);
            s.entorno.fin_de_la_fila().recv().expect("borrado");
            assert!(!argumentos.exists());
            s.aviso = None;
            while let Some(evento) = s.entorno.siguiente_evento() {
                runtime::aplicar(&mut s, evento);
            }
            s.aviso.take()
        };
        std::fs::write(&fichas, "{}").expect("fichas");
        assert!(olvidado().is_none_or(|a| !a.tono.malo()));
        assert!(!fichas.exists());
        // Una carpeta con algo dentro no se borra como un archivo.
        std::fs::create_dir_all(fichas.join("dentro")).expect("estorbo");
        let aviso = olvidado().expect("lo dice");
        assert!(aviso.tono.malo());
        assert!(
            aviso.texto.contains("lo que has buscado"),
            "{}",
            aviso.texto
        );
        drop(s);
        let _ = std::fs::remove_dir_all(raiz);
    }

    fn ficha(nombre: &str, sigue: Option<bool>) -> Ficha {
        Ficha {
            nombre: nombre.to_owned(),
            serie: sigue.map(|sigue| Serie {
                nombre: nombre.to_owned(),
                url: "https://www.tvmaze.com/shows/1".to_owned(),
                estreno: None,
                sigue,
                corrida: false,
                cuenta: String::new(),
                generos: Vec::new(),
                nota: None,
                minutos: None,
                clase: String::new(),
                temporadas: Vec::new(),
            }),
            ..Ficha::default()
        }
    }

    #[test]
    fn se_recuerda_en_el_disco_y_caduca_antes_lo_que_sigue_en_emision() {
        let carpeta = std::env::temp_dir().join(format!("undaload-fichas-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        let ruta = carpeta.join("fichas.json");
        let archivo = Archivo::default();
        archivo.apuntar(Some(&ruta), "silo".into(), ficha("Silo", Some(true)), 1_000);
        archivo.apuntar(Some(&ruta), "sintel".into(), ficha("Sintel", None), 1_000);
        // Otra sesión lo lee del disco.
        let otra = Archivo::default();
        let cinco_dias = 1_000 + 5 * 24 * 60 * 60;
        let vale = |nombre: &str, ahora: i64| {
            let hallada = otra.buscar(Some(&ruta), nombre, ahora);
            hallada.map(|(_, vale)| vale)
        };
        assert_eq!(vale("silo", 2_000), Some(true));
        assert_eq!(
            vale("silo", cinco_dias),
            Some(false),
            "vieja, pero se tiene"
        );
        assert_eq!(vale("sintel", cinco_dias), Some(true));
        std::fs::remove_dir_all(&carpeta).expect("se limpia");
    }

    #[test]
    fn lo_pedido_sin_guardar_las_busquedas_no_va_al_disco_despues() {
        let carpeta =
            std::env::temp_dir().join(format!("undaload-fichas-sin-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        let ruta = carpeta.join("fichas.json");
        let archivo = Archivo::default();
        archivo.apuntar(None, "silo".into(), ficha("Silo", None), 1_000);
        archivo.apuntar(Some(&ruta), "sintel".into(), ficha("Sintel", None), 1_000);
        assert!(archivo.buscar(None, "silo", 2_000).is_some(), "se recuerda");
        let otra = Archivo::default();
        assert!(otra.buscar(Some(&ruta), "sintel", 2_000).is_some());
        assert_eq!(otra.buscar(Some(&ruta), "silo", 2_000), None);
        std::fs::remove_dir_all(&carpeta).expect("se limpia");
    }

    #[test]
    fn no_se_guardan_mas_de_las_que_caben() {
        let archivo = Archivo::default();
        for i in 0..(CABEN as i64 + 20) {
            archivo.apuntar(None, format!("obra {i}"), ficha("x", None), 1_000 + i);
        }
        assert_eq!(archivo.con(None, |f| f.len()), CABEN);
        assert_eq!(
            archivo.buscar(None, "obra 0", 2_000),
            None,
            "se va la más vieja"
        );
    }
}
