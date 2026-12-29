//! Lo que se hace con los archivos de la Biblioteca. Antes de tocar uno se mira de quién es: lo que comparte
//! un torrent se mueve o cambia de nombre por su motor, y de lo que tiene que quedarse donde está se hace una
//! copia que no ocupa. Todo va al diario antes de hacerse; si algo falla, vuelve lo ya hecho.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use self::sin_acabar::SinAcabar;
use super::EngineManager;
use super::tanda::{Tanda, a_la_vez};
use crate::biblioteca::diario::{Apunte, Como, DeLista, Estado, Paso, Senas, nombre};
use crate::biblioteca::{self as biblio, Hondo};
use crate::engine::{EngineKind, EstadoDescarga, Transferencia};
use crate::fallos::HaFallado as _;
use crate::fsevents;
use crate::manager::copia::TorrentGuardado;
use crate::salud::Tirado;
use crate::store::{Ambito, Descarga};
use crate::{Result, fallos, salud};

mod sin_acabar;

/// Lo que vale saber qué se está bajando, mientras se atienden avisos seguidos.
const SE_SABE: Duration = Duration::from_millis(250);

/// De quién es un archivo a la hora de tocarlo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dueno {
    /// Solo de la persona: se puede hacer cualquier cosa.
    Nadie,
    /// Es lo que se bajó en una descarga, entero.
    Descarga { infohash: String, motor: EngineKind },
    /// Es uno de los archivos de un torrent.
    DeTorrent {
        infohash: String,
        indice: usize,
        /// Su ruta dentro del torrent.
        dentro: PathBuf,
    },
    /// Se comparte tal como está y desde donde está: por qué.
    SeQueda(&'static str),
}

impl Dueno {
    /// ¿Se queda donde está, y lo que se lleva es una copia?
    #[must_use]
    pub fn se_copia(&self) -> bool {
        matches!(self, Self::SeQueda(_))
    }
}

const SUYO: &str = "lo compartes desde ahí";
const DE_ED2K: &str = "eD2k lo comparte por su nombre y desde su carpeta";

/// Un archivo, y dónde y con qué nombre se quiere.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cambio {
    pub de: PathBuf,
    pub carpeta: PathBuf,
    pub nombre: String,
}

/// Lo que ha quedado hecho.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hecho {
    /// El apunte con el que se deshace.
    pub apunte: i64,
    /// Dónde está ahora cada uno.
    pub quedan: Vec<PathBuf>,
    /// De dónde a dónde ha ido cada uno de los que se han movido.
    pub cambian: Vec<(PathBuf, PathBuf)>,
    /// De cuántos se ha hecho una copia porque el original se sigue compartiendo.
    pub copias: usize,
    /// Los que siguen en su sitio porque no se ha podido con ellos, y por qué. Solo al tirar unos cuantos: lo demás
    /// se hace entero o no se hace.
    pub no: Vec<(PathBuf, String)>,
    /// Los que no se han podido tirar porque ya no estaban: alguien los borró o los movió por su cuenta.
    pub faltan: Vec<PathBuf>,
}

/// Algo que la app llevó a la Papelera y sigue allí.
#[derive(Clone, Debug, PartialEq)]
pub struct Papelera {
    pub apunte: i64,
    pub cuando: i64,
    /// Dónde estaba.
    pub de: PathBuf,
    /// Dónde está.
    pub a: PathBuf,
    pub tamano: u64,
}

impl Papelera {
    /// Cómo se llama. De lo que tenía una carpeta con cifras, como la de un juego, el nombre con el que se
    /// tiró; si no, el de siempre, sin lo que le añade macOS cuando ya hay otro igual.
    #[must_use]
    pub fn nombre(&self) -> String {
        let (suyo, puesto) = (nombre(&self.de), nombre(&self.a));
        let raiz = self.de.file_stem().unwrap_or_default().to_string_lossy();
        if puesto.starts_with(&*raiz) {
            suyo
        } else {
            puesto
        }
    }
}

pub(super) fn ahora() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs().cast_signed())
}

/// Los archivos de un torrent, con su puesto en él.
type Suyos = Arc<Vec<(usize, PathBuf)>>;

/// Las descargas y lo que comparten, para no preguntarlo por cada archivo.
struct Duenos {
    descargas: Vec<Descarga>,
    propias: HashSet<String>,
    ed2k: Option<PathBuf>,
    /// Lo que tiene cada torrent, según se va preguntando: con cientos, mirarlo por cada archivo tardaba más que
    /// moverlos.
    archivos: Mutex<HashMap<String, Suyos>>,
    /// Las que tienen lo suyo suelto en una carpeta con cosas de otros.
    sueltos: OnceLock<HashSet<String>>,
}

impl Duenos {
    fn archivos(&self, m: &EngineManager, d: &Descarga) -> Result<Suyos> {
        let mut leidos = self.archivos.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(suyos) = leidos.get(&d.infohash) {
            return Ok(Arc::clone(suyos));
        }
        let suyos = Arc::new(m.archivos_del_torrent(d)?);
        leidos.insert(d.infohash.clone(), Arc::clone(&suyos));
        Ok(suyos)
    }

    /// ¿Están sus archivos sueltos en una carpeta con cosas de otros?
    fn con_otros(&self, m: &EngineManager, d: &Descarga) -> bool {
        let sueltos = self
            .sueltos
            .get_or_init(|| m.sueltos().into_keys().collect());
        sueltos.contains(&d.infohash)
    }
}

impl EngineManager {
    fn duenos(&self) -> Result<Duenos> {
        let mut descargas = self.inner.store.listar()?;
        for d in &mut descargas {
            if let Some(ruta) = &mut d.ruta {
                *ruta = de_verdad(Path::new(ruta)).to_string_lossy().into_owned();
            }
        }
        Ok(Duenos {
            descargas,
            propias: self.inner.store.compartidos_propios()?,
            ed2k: self.carpeta_de_ed2k().map(|c| de_verdad(&c)),
            archivos: Mutex::default(),
            sueltos: OnceLock::new(),
        })
    }

    /// De quién es un archivo.
    ///
    /// # Errors
    /// Si se está bajando, si es una carpeta con cosas que se comparten, o si no se puede saber: entonces no
    /// se toca.
    #[cfg(test)]
    pub fn dueno_de(&self, ruta: &Path) -> Result<Dueno> {
        self.dueno_entre(&self.duenos()?, ruta)
    }

    fn dueno_entre(&self, todos: &Duenos, ruta: &Path) -> Result<Dueno> {
        // Por un enlace, o con otras mayúsculas, parecería de nadie algo que se comparte.
        let ruta = &de_verdad(ruta);
        for d in &todos.descargas {
            let Some(suya) = d.ruta.as_deref().filter(|r| !r.is_empty()).map(Path::new) else {
                continue;
            };
            if suya != ruta && suya.starts_with(ruta) {
                return Err(format!("dentro está «{}», que es de tu lista", d.nombre).into());
            }
            if !ruta.starts_with(suya) {
                continue;
            }
            let dentro = ruta.strip_prefix(suya).unwrap_or(ruta);
            let es_ella = dentro.as_os_str().is_empty();
            if d.motor != EngineKind::Rqbit {
                if !es_ella {
                    continue;
                }
                if !d.terminada() {
                    return Err("aún se está descargando".into());
                }
                if d.motor == EngineKind::Amule {
                    return Ok(Dueno::SeQueda(DE_ED2K));
                }
                return Ok(Dueno::Descarga {
                    infohash: d.infohash.clone(),
                    motor: d.motor,
                });
            }
            // En su carpeta puede haber cosas que no son del torrent.
            let archivos = todos.archivos(self, d)?;
            let suyo = archivos.iter().find(|(_, r)| r == ruta);
            let suya_entera = es_ella && (suyo.is_some() || !todos.con_otros(self, d));
            if suyo.is_none() && !suya_entera {
                if archivos.iter().any(|(_, r)| r.starts_with(ruta)) {
                    return Err(format!("dentro hay archivos de «{}»", d.nombre).into());
                }
                continue;
            }
            if todos.propias.contains(&d.infohash) {
                return Ok(Dueno::SeQueda(SUYO));
            }
            if !d.terminada() {
                return Err("aún se está descargando".into());
            }
            return Ok(match suyo {
                Some((indice, _)) if archivos.len() > 1 => Dueno::DeTorrent {
                    infohash: d.infohash.clone(),
                    indice: *indice,
                    dentro: dentro.to_owned(),
                },
                _ => Dueno::Descarga {
                    infohash: d.infohash.clone(),
                    motor: d.motor,
                },
            });
        }
        // aMule comparte entera su carpeta, también lo que ya no está en la lista.
        if todos.ed2k.as_ref().is_some_and(|c| ruta.starts_with(c)) {
            return Ok(Dueno::SeQueda(DE_ED2K));
        }
        Ok(Dueno::Nadie)
    }

    /// Los archivos de un torrent, con su número y dónde están.
    fn archivos_del_torrent(&self, d: &Descarga) -> Result<Vec<(usize, PathBuf)>> {
        if let Some(motor) = self.rqbit_actual()
            && let Ok(detalle) = motor.detalle(&d.infohash)
            && let Ok((carpeta, _)) = motor.rutas_archivos(&d.infohash)
        {
            return Ok(detalle
                .archivos
                .into_iter()
                .map(|a| (a.indice, de_verdad(&carpeta.join(a.ruta))))
                .collect());
        }
        let archivos = self.archivos_en_el_disco(&d.infohash)?;
        Ok(archivos
            .into_iter()
            .map(|a| (a.indice, de_verdad(&a.ruta)))
            .collect())
    }

    /// Lleva archivos a otro sitio, les cambia el nombre, o las dos cosas. O todos o ninguno.
    ///
    /// # Errors
    /// Lo que haya impedido hacer uno, con su nombre. Los que ya se hubieran hecho vuelven a su sitio.
    pub async fn cambiar_de_sitio(
        &self,
        titulo: &str,
        cambios: Vec<Cambio>,
        avance: impl Fn(usize, usize) + Send,
    ) -> Result<Hecho> {
        self.cambiar_de_sitio_con(titulo, cambios, Vec::new(), avance)
            .await
    }

    /// Lo mismo, y deja además unos textos junto a lo movido: dónde, qué dicen y de qué archivo son. Los que ya
    /// haya no se tocan. Al deshacer, se van con lo demás.
    ///
    /// # Errors
    /// Los de [`Self::cambiar_de_sitio`].
    pub async fn cambiar_de_sitio_con(
        &self,
        titulo: &str,
        cambios: Vec<Cambio>,
        textos: Vec<(PathBuf, String)>,
        avance: impl Fn(usize, usize) + Send,
    ) -> Result<Hecho> {
        let todos = self.duenos()?;
        let mut planes = Vec::with_capacity(cambios.len());
        for c in cambios {
            let nombrado = |e| de_cual(&c.de, e);
            crate::directa::nombre_elegido(&c.nombre)
                .filter(|n| *n == c.nombre)
                .ok_or_else(|| nombrado("ese nombre no vale para un archivo".into()))?;
            if c.carpeta.starts_with(&c.de) {
                return Err(nombrado("no se puede llevar dentro de sí misma".into()));
            }
            let dueno = self.dueno_entre(&todos, &c.de).map_err(nombrado)?;
            planes.push((c, dueno));
        }
        self.en_el_diario(titulo, async |obra| {
            let total = planes.len();
            for (i, (c, dueno)) in planes.into_iter().enumerate() {
                avance(i, total);
                let de = c.de.clone();
                self.uno_de_sitio(obra, c, dueno)
                    .await
                    .map_err(|e| de_cual(&de, e))?;
            }
            for (ruta, texto) in textos {
                obra.escribir(&ruta, &texto)?;
            }
            avance(total, total);
            Ok(())
        })
        .await
    }

    async fn uno_de_sitio(&self, obra: &mut Obra<'_>, c: Cambio, dueno: Dueno) -> Result<()> {
        let _mudandose = self.empieza_una_mudanza();
        obra.crear_carpeta(&c.carpeta)?;
        let misma = c.de.parent() == Some(&c.carpeta);
        match dueno {
            Dueno::Nadie => {
                let (de, nombre) = (c.de.clone(), c.nombre.clone());
                obra.intentar(&c.de, &c.carpeta.join(&c.nombre), Como::Movido)?;
                let carpeta = c.carpeta;
                let (ruta, copiada) = tokio::task::spawn_blocking(move || {
                    if misma {
                        return Ok((renombrar_aqui(&de, &carpeta, &nombre)?, false));
                    }
                    biblio::llevar_todo(&de, &carpeta, &nombre)
                })
                .await??;
                let mut original = biblio::Apartado::default();
                if copiada {
                    // Consta dónde está la copia antes de quitar el original: entre una cosa y otra se puede
                    // cerrar la app. Si el original no se deja quitar, no se ha movido.
                    let apuntada = obra.intentar_ya_en(&c.de, &ruta);
                    let (de, copia) = (c.de.clone(), ruta.clone());
                    original = tokio::task::spawn_blocking(move || {
                        apuntada
                            .and_then(|()| biblio::retirar(&de))
                            .inspect_err(|_| {
                                let _ = biblio::borrar(&copia);
                            })
                    })
                    .await??;
                }
                let fin = obra
                    .hecho(c.de.clone(), ruta.clone(), Como::Movido)
                    .and_then(|()| self.inner.store.cambiar_rutas(&c.de, &ruta));
                tokio::task::spawn_blocking(move || original.borrar()).await?;
                fin
            }
            Dueno::Descarga { infohash, .. } => {
                let como = Como::PorSuMotor {
                    infohash: infohash.clone(),
                    dentro: None,
                };
                obra.intentar(&c.de, &c.carpeta.join(&c.nombre), como.clone())?;
                let ruta = self
                    .por_su_motor(&infohash, &c.de, &c.carpeta, &c.nombre)
                    .await?;
                obra.hecho(c.de.clone(), ruta.clone(), como)?;
                self.inner.store.cambiar_rutas(&c.de, &ruta)
            }
            Dueno::DeTorrent {
                infohash, dentro, ..
            } if misma => {
                let ruta = c.carpeta.join(&c.nombre);
                let como = Como::PorSuMotor {
                    infohash: infohash.clone(),
                    dentro: Some(dentro.clone()),
                };
                obra.intentar(&c.de, &ruta, como.clone())?;
                self.renombrar_en_torrent(&infohash, &[(dentro, c.nombre)], None)
                    .await?;
                obra.hecho(c.de.clone(), ruta.clone(), como)?;
                self.inner.store.cambiar_rutas(&c.de, &ruta)
            }
            // De lo que tiene que seguir donde está, una copia.
            Dueno::DeTorrent { .. } | Dueno::SeQueda(_) => {
                self.una_copia(obra, c.de, c.carpeta, c.nombre).await
            }
        }
    }

    async fn una_copia(
        &self,
        obra: &mut Obra<'_>,
        de: PathBuf,
        carpeta: PathBuf,
        nombre: String,
    ) -> Result<()> {
        obra.intentar(&de, &carpeta.join(&nombre), Como::Copia)?;
        let origen = de.clone();
        let ruta =
            tokio::task::spawn_blocking(move || biblio::copiar_todo(&origen, &carpeta, &nombre))
                .await??;
        obra.copias += 1;
        obra.hecho(de, ruta, Como::Copia)
    }

    /// Cambia de carpeta y de nombre lo de una descarga por quien la lleva, y dice dónde queda.
    async fn por_su_motor(
        &self,
        infohash: &str,
        de: &Path,
        carpeta: &Path,
        nombre: &str,
    ) -> Result<PathBuf> {
        let mut esta = de.to_owned();
        if de.parent() != Some(carpeta) {
            self.mover_datos(infohash, carpeta).await?;
            esta = self.donde_consta(infohash)?;
            self.cuando_se_compruebe(infohash).await?;
        }
        if esta.file_name().is_none_or(|n| *n != *nombre) {
            let antes = esta.clone();
            esta = match self.renombrar(infohash, nombre).await {
                Ok(ruta) => ruta,
                Err(e) => {
                    // Las dos cosas o ninguna.
                    if let (true, Some(padre)) = (antes != *de, de.parent()) {
                        let _ = self.mover_datos(infohash, padre).await;
                    }
                    return Err(e);
                }
            };
        }
        Ok(esta)
    }

    /// Tras llevarlo a otro sitio, el motor comprueba un torrent antes de dejar que se le haga otra cosa.
    async fn cuando_se_compruebe(&self, infohash: &str) -> Result<()> {
        const PLAZO: Duration = Duration::from_secs(600);
        let Some(motor) = self.rqbit_actual() else {
            return Ok(());
        };
        let desde = std::time::Instant::now();
        while motor
            .listar()
            .iter()
            .any(|t| t.infohash == infohash && t.comprobando)
        {
            if desde.elapsed() > PLAZO {
                return Err("tarda demasiado en comprobar sus datos".into());
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        Ok(())
    }

    fn donde_consta(&self, infohash: &str) -> Result<PathBuf> {
        self.rqbit_actual()
            .and_then(|m| m.ruta(infohash))
            .or_else(|| {
                let d = self.inner.store.obtener(infohash).ok()??;
                d.ruta.map(PathBuf::from)
            })
            .ok_or_else(|| "no se sabe dónde está".into())
    }

    /// Deja una copia de cada uno donde se diga. Los originales no se tocan, sean de quien sean.
    ///
    /// # Errors
    /// Si alguna no se puede hacer: entonces no queda ninguna.
    pub async fn copiar_a(&self, titulo: &str, cambios: Vec<Cambio>) -> Result<Hecho> {
        self.en_el_diario(titulo, async |obra| {
            for c in cambios {
                crate::directa::nombre_elegido(&c.nombre)
                    .filter(|n| *n == c.nombre)
                    .ok_or_else(|| de_cual(&c.de, "ese nombre no vale para un archivo".into()))?;
                obra.crear_carpeta(&c.carpeta)?;
                let de = c.de.clone();
                self.una_copia(obra, c.de, c.carpeta, c.nombre)
                    .await
                    .map_err(|e| de_cual(&de, e))?;
            }
            Ok(())
        })
        .await
    }

    /// Dónde se deja lo que se saca de un archivo: a su lado o, si lo que haya ahí se comparte solo, fuera de esa carpeta.
    ///
    /// # Errors
    /// Si no se puede saber qué se comparte, o no hay dónde dejarlo.
    pub fn donde_dejar_copia(&self, de: &Path) -> Result<PathBuf> {
        let suya = de.parent().ok_or("no tiene carpeta")?;
        let config = self.inner.amule_propio_carpeta.as_ref();
        let mias = config.map(|c| crate::amuled::carpetas_mias(&c.join("config")));
        let con_lo_nuevo = self.inner.store.carpetas()?.into_iter();
        let compartidas: Vec<PathBuf> = con_lo_nuevo
            .filter(|c| c.lo_nuevo && c.solo.is_none())
            .map(|c| c.ruta)
            .chain(self.carpeta_de_ed2k())
            .chain(mias.into_iter().flatten())
            .map(|c| de_verdad(&c))
            .collect();
        let se_comparte = |r: &Path| compartidas.iter().any(|c| r.starts_with(c));
        if !se_comparte(&de_verdad(suya)) {
            return Ok(suya.to_owned());
        }
        // La primera de arriba que no se comparta. Encima de un disco no se puede escribir: entonces, en la de descargas.
        let de = de_verdad(suya);
        let arriba = de.ancestors().find(|r| !se_comparte(r)).map(Path::to_owned);
        arriba
            .into_iter()
            .chain(self.carpeta_general())
            .find(|c| !se_comparte(&de_verdad(c)) && salud::carpeta_escribible(c).is_ok())
            .ok_or_else(|| "esa carpeta se comparte y no hay otra donde dejar la copia".into())
    }

    /// Deja al lado de cada uno una copia. En un disco de macOS no ocupa hasta que se cambie.
    ///
    /// # Errors
    /// Si alguna no se puede hacer: entonces no queda ninguna.
    pub async fn duplicar(&self, titulo: &str, rutas: Vec<PathBuf>) -> Result<Hecho> {
        self.en_el_diario(titulo, async |obra| {
            for de in rutas {
                let carpeta = self.donde_dejar_copia(&de)?;
                let nombre = nombre_de_copia(&de, &carpeta);
                self.una_copia(obra, de.clone(), carpeta, nombre)
                    .await
                    .map_err(|e| de_cual(&de, e))?;
            }
            Ok(())
        })
        .await
    }

    /// Junta unos archivos en un comprimido en `carpeta`, hecho como dice `receta`. Los originales no cambian.
    /// Si sale en trozos, van juntos en una carpeta.
    ///
    /// # Errors
    /// Si alguno no se puede leer, no cabe o se para. Entonces no queda nada.
    pub async fn comprimir(
        &self,
        titulo: &str,
        rutas: Vec<PathBuf>,
        carpeta: PathBuf,
        nombre: &str,
        receta: crate::crear::Receta,
        marcha: std::sync::Arc<crate::descomprimir::Marcha>,
    ) -> Result<Hecho> {
        let extension = receta.clase.extension();
        let entero = crate::directa::nombre_elegido(&format!("{nombre}.{extension}"))
            .ok_or("ese nombre no vale para un archivo")?;
        self.en_el_diario(titulo, async |obra| {
            let primera = rutas.first().ok_or("no hay nada que comprimir")?.clone();
            obra.intentar(&primera, &carpeta.join(&entero), Como::Copia)?;
            let trabajo = Escondida(carpeta.join(format!(
                ".undaload-comprimir-{}",
                crate::emision::token_aleatorio()?
            )));
            let (dentro, salida) = (trabajo.0.join("dentro"), trabajo.0.join("salida"));
            std::fs::create_dir_all(&dentro)?;
            std::fs::create_dir_all(&salida)?;
            let base = entero
                .strip_suffix(&format!(".{extension}"))
                .unwrap_or(&entero)
                .to_owned();
            let (suyas, suya, fuera) = (rutas, base.clone(), salida.clone());
            let salen = tokio::task::spawn_blocking(move || {
                // Con clones no ocupa, y dos que se llamen igual no chocan.
                for r in &suyas {
                    biblio::copiar_todo(r, &dentro, &crate::biblioteca::diario::nombre(r))?;
                }
                crate::crear::crear(&dentro, &fuera, &suya, &receta, &marcha)
            })
            .await??;
            let ruta = match &*salen {
                [unico] => biblio::mover_a_libre(unico, &carpeta, &entero)?,
                _ => biblio::mover_a_libre(&salida, &carpeta, &format!("{base} en trozos"))?,
            };
            obra.hecho(primera, ruta, Como::Copia)
        })
        .await
    }

    /// Descomprime un archivo en una carpeta con su nombre, a su lado. El original no cambia. Con
    /// `lo_que_se_pueda`, de uno dañado se queda lo que se salve. `marcha` dice cómo va, y con ella se para.
    ///
    /// # Errors
    /// Si no se puede abrir, no cabe, se para o esa carpeta ya está.
    pub async fn descomprimir(
        &self,
        titulo: &str,
        archivo: PathBuf,
        lo_que_se_pueda: bool,
        marcha: std::sync::Arc<crate::descomprimir::Marcha>,
    ) -> Result<Hecho> {
        self.en_el_diario(titulo, async |obra| {
            let de = archivo.clone();
            let carpeta = tokio::task::spawn_blocking(move || {
                let mut cupo = crate::descomprimir::Cupo::default();
                let como = crate::descomprimir::Como {
                    lo_que_se_pueda,
                    marcha: Some(&marcha),
                };
                crate::descomprimir::descomprimir(&archivo, &mut cupo, como)
            })
            .await??
            .ok_or("ya hay una carpeta con su nombre: puede que lo descomprimieras antes")?;
            obra.hecho(de, carpeta.ruta, Como::Copia)
        })
        .await
    }

    /// Apunta algo que se acaba de hacer a partir de `de` y ha quedado en `a`, para poder deshacerlo. Convertir
    /// un vídeo tarda, y mientras tanto lo demás no espera.
    ///
    /// # Errors
    /// Si no se puede apuntar.
    pub async fn apuntar_hecho(&self, titulo: &str, de: PathBuf, a: PathBuf) -> Result<Hecho> {
        self.en_el_diario(titulo, async |obra| obra.hecho(de, a, Como::Copia))
            .await
    }

    /// Lleva archivos a la Papelera. Si era una descarga entera, también sale de la lista; de un torrent con
    /// más archivos, los demás se siguen compartiendo.
    ///
    /// # Errors
    /// Si alguno no se puede tirar. Los que ya estuvieran en la Papelera vuelven.
    pub async fn tirar(&self, titulo: &str, rutas: Vec<PathBuf>) -> Result<Hecho> {
        self.tirar_con(titulo, rutas, SiFalla::Ninguno, |_| {})
            .await
    }

    /// Lo mismo, y con el que no se puede sigue con los demás: ese se queda en su sitio, y se dice en
    /// [`Hecho::no`]. `al_irse` oye cada uno según llega a la Papelera.
    ///
    /// # Errors
    /// Si no se puede leer o escribir la base.
    pub async fn tirar_los_que_se_pueda(
        &self,
        titulo: &str,
        rutas: Vec<PathBuf>,
        al_irse: impl Fn(&Path),
    ) -> Result<Hecho> {
        self.tirar_con(titulo, rutas, SiFalla::LosDemas, al_irse)
            .await
    }

    async fn tirar_con(
        &self,
        titulo: &str,
        rutas: Vec<PathBuf>,
        si_falla: SiFalla,
        al_irse: impl Fn(&Path),
    ) -> Result<Hecho> {
        let todos = self.duenos()?;
        let (mut planes, mut no) = (Vec::with_capacity(rutas.len()), Vec::new());
        for ruta in rutas {
            let dueno = match self.dueno_entre(&todos, &ruta) {
                Ok(Dueno::SeQueda(SUYO)) => {
                    Err("lo compartes desde ahí: deja de compartirlo antes de tirarlo".into())
                }
                dueno => dueno,
            };
            match dueno {
                Ok(dueno) => planes.push((ruta, dueno)),
                Err(e) if si_falla == SiFalla::Ninguno => return Err(de_cual(&ruta, e)),
                Err(e) => no.push((ruta, fallos::frase(e.as_ref()))),
            }
        }
        let con_ella = self.enteras_si_van_todos(&todos, &mut planes)?;
        // Se mira antes de mover nada: uno que se fue a la Papelera y luego falló tampoco está en su sitio.
        let ya_no_estaban: HashSet<PathBuf> = planes
            .iter()
            .filter(|(ruta, _)| salud::ya_no_esta(ruta))
            .map(|(ruta, _)| ruta.clone())
            .collect();
        let faltan = Mutex::new(Vec::new());
        let al_irse_con_ella = |ruta: &Path| {
            al_irse(ruta);
            let con_ella = con_ella.get(ruta).into_iter().flatten();
            con_ella.for_each(|r| al_irse(r));
        };
        let no = Mutex::new(no);
        let falla = |ruta: PathBuf, e: Fallo| {
            if si_falla == SiFalla::Ninguno {
                return Err(de_cual(&ruta, e));
            }
            let motivo = fallos::frase(e.as_ref());
            let mut no = no.lock().unwrap_or_else(PoisonError::into_inner);
            // De los que iban juntos pueden haberse ido unos y otros no.
            if let Some(con_ella) = con_ella.get(&ruta) {
                let (idos, siguen): (Vec<&PathBuf>, Vec<_>) = std::iter::once(&ruta)
                    .chain(con_ella)
                    .partition(|r| salud::ya_no_esta(r));
                if !siguen.is_empty() {
                    idos.into_iter().for_each(|r| al_irse(r));
                    no.extend(siguen.into_iter().map(|r| (r.clone(), motivo.clone())));
                    return Ok(());
                }
            }
            if ya_no_estaban.contains(&ruta) {
                let mut faltan = faltan.lock().unwrap_or_else(PoisonError::into_inner);
                faltan.push(ruta);
            } else {
                no.push((ruta, motivo));
            }
            Ok(())
        };
        let (sueltos, de_motor): (Vec<_>, Vec<_>) =
            planes.into_iter().partition(|(_, d)| *d == Dueno::Nadie);
        let mut hecho = self
            .en_el_diario(titulo, async |obra| {
                self.tirar_sueltos(obra, sueltos, &falla, &al_irse_con_ella)
                    .await?;
                self.tirar_de_motores(obra, de_motor, &falla, &al_irse_con_ella)
                    .await
            })
            .await?;
        hecho.no = no.into_inner().unwrap_or_else(PoisonError::into_inner);
        hecho.faltan = faltan.into_inner().unwrap_or_else(PoisonError::into_inner);
        Ok(hecho)
    }

    /// Quita de la Biblioteca los que ya no están en su carpeta, con su sitio en favoritos y colecciones. El que haya
    /// vuelto, o esté en un disco sin conectar, se queda. Dice cuántos ha quitado.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub fn olvidar_los_que_faltan(&self, rutas: &[PathBuf]) -> Result<usize> {
        let faltan: Vec<&Path> = rutas
            .iter()
            .map(PathBuf::as_path)
            .filter(|r| salud::ya_no_esta(r))
            .collect();
        self.inner.store.olvidar_rutas(&faltan)
    }

    /// De un torrent del que se tira todo lo que hay, se tira él: archivo a archivo habría que rehacerlo cada vez, y
    /// el último no se podría. Queda el primero en nombre de todos; los que van con él, en lo que se devuelve.
    fn enteras_si_van_todos(
        &self,
        todos: &Duenos,
        planes: &mut Vec<(PathBuf, Dueno)>,
    ) -> Result<HashMap<PathBuf, Vec<PathBuf>>> {
        let mut suyos: HashMap<String, HashSet<usize>> = HashMap::new();
        for (_, d) in planes.iter() {
            if let Dueno::DeTorrent {
                infohash, indice, ..
            } = d
            {
                suyos.entry(infohash.clone()).or_default().insert(*indice);
            }
        }
        let mut enteras = HashSet::new();
        for d in &todos.descargas {
            let Some(van) = suyos.get(&d.infohash) else {
                continue;
            };
            let archivos = todos.archivos(self, d)?;
            let mut hay = archivos
                .iter()
                .filter(|(_, r)| r.symlink_metadata().is_ok());
            if hay.all(|(i, _)| van.contains(i)) {
                enteras.insert(d.infohash.clone());
            }
        }
        let mut puestas: HashMap<String, PathBuf> = HashMap::new();
        let mut con_ella: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
        planes.retain_mut(|(ruta, dueno)| {
            let Dueno::DeTorrent { infohash, .. } = dueno else {
                return true;
            };
            if !enteras.contains(infohash) {
                return true;
            }
            if let Some(primera) = puestas.get(infohash) {
                let suyos = con_ella.entry(primera.clone()).or_default();
                suyos.push(std::mem::take(ruta));
                return false;
            }
            puestas.insert(infohash.clone(), ruta.clone());
            *dueno = Dueno::Descarga {
                infohash: std::mem::take(infohash),
                motor: EngineKind::Rqbit,
            };
            true
        });
        Ok(con_ella)
    }

    /// Los que no lleva ningún motor. Moverlos es cambiarles el nombre: van seguidos, y al diario de tanda en tanda.
    async fn tirar_sueltos(
        &self,
        obra: &mut Obra<'_>,
        planes: Vec<(PathBuf, Dueno)>,
        falla: &impl Fn(PathBuf, Fallo) -> Result<()>,
        al_irse: &impl Fn(&Path),
    ) -> Result<()> {
        /// Lo que se perdería de vista si la app se cerrara justo entonces.
        const TANDA: usize = 25;
        let mut quedan = planes.into_iter().map(|(r, _)| r);
        loop {
            let suyas: Vec<PathBuf> = quedan.by_ref().take(TANDA).collect();
            if suyas.is_empty() {
                return Ok(());
            }
            let idas = tokio::task::spawn_blocking(move || {
                let tirar = |r: PathBuf| (salud::tirar_lo_de(&r, &r), r);
                suyas.into_iter().map(tirar).collect::<Vec<_>>()
            })
            .await?;
            let (mut tirados, mut fallidas) = (Vec::new(), Vec::new());
            for (fin, ruta) in idas {
                match fin {
                    Ok(t) => tirados.push(t),
                    Err(e) => fallidas.push((ruta, e)),
                }
            }
            let van: Vec<PathBuf> = tirados.iter().map(|t| t.de.clone()).collect();
            obra.tirados(tirados, Devuelta::default())?;
            van.iter().for_each(|r| al_irse(r));
            for (ruta, e) in fallidas {
                falla(ruta, e.into())?;
            }
        }
    }

    /// Los que son de una descarga. Las enteras, unas cuantas a la vez; los de un torrent que sigue, de uno en uno,
    /// que cada vez hay que rehacerlo.
    async fn tirar_de_motores(
        &self,
        obra: &mut Obra<'_>,
        planes: Vec<(PathBuf, Dueno)>,
        falla: &impl Fn(PathBuf, Fallo) -> Result<()>,
        al_irse: &impl Fn(&Path),
    ) -> Result<()> {
        if planes.is_empty() {
            return Ok(());
        }
        let de_lista = self.inner.store.listar()?;
        let (mut enteras, mut trozos) = (Vec::new(), Vec::new());
        for (ruta, dueno) in planes {
            match dueno {
                Dueno::Descarga { infohash, .. } => enteras.push((infohash, ruta)),
                Dueno::DeTorrent {
                    infohash, indice, ..
                } => trozos.push((ruta, infohash, indice)),
                // De eD2k: aMule deja de compartirlo en cuanto no está.
                Dueno::SeQueda(_) | Dueno::Nadie => {
                    let suya = de_lista
                        .iter()
                        .find(|d| d.ruta.as_deref().map(Path::new) == Some(ruta.as_path()));
                    match suya {
                        Some(d) => enteras.push((d.infohash.clone(), ruta)),
                        None => match salud::tirar_lo_de(&ruta, &ruta) {
                            Ok(t) => {
                                obra.tirados(vec![t], Devuelta::default())?;
                                al_irse(&ruta);
                            }
                            Err(e) => falla(ruta, e.into())?,
                        },
                    }
                }
            }
        }
        let tanda = Arc::new(self.tanda(enteras.iter().map(|(id, _)| id.as_str())).await);
        let suya = Arc::clone(&tanda);
        let mut van = a_la_vez(enteras, {
            let yo = self.clone();
            move |(infohash, ruta): (String, PathBuf)| {
                let (yo, tanda) = (yo.clone(), Arc::clone(&suya));
                async move {
                    let como = yo.para_devolverla(&infohash, &tanda).await;
                    let fin = yo.quitar_con_archivos_en(&infohash, &tanda).await;
                    (ruta, como, fin)
                }
            }
        });
        let mut fin = Ok(());
        while let Some(una) = van.join_next().await {
            let suyo = match una {
                Ok((ruta, como, Ok(movidas))) => {
                    let apuntada = obra.tirados(donde_estan(movidas), como);
                    apuntada.map(|()| al_irse(&ruta))
                }
                Ok((ruta, _, Err(e))) => {
                    // Lo que llegara a irse se puede devolver. A medias sigue en la lista.
                    let movidas = donde_estan(salud::se_fueron(e.as_ref()));
                    let apuntada = obra.tirados(movidas, Devuelta::default());
                    apuntada.and_then(|()| falla(ruta, e))
                }
                Err(e) => Err(e.into()),
            };
            // Las que ya van no se cortan a medias.
            fin = fin.and(suyo);
        }
        self.acabar_la_tanda(&tanda).await;
        fin?;
        for (ruta, infohash, indice) in trozos {
            match self.quitar_archivo(&infohash, indice).await {
                Ok(movida) => {
                    obra.tirados(donde_estan(vec![movida]), Devuelta::default())?;
                    al_irse(&ruta);
                }
                Err(e) => falla(ruta, e)?,
            }
        }
        Ok(())
    }

    /// ¿Se ha movido o cambiado de nombre desde la app lo que hay en `ruta`, o la carpeta en la que está?
    ///
    /// # Errors
    /// Si no se puede leer el diario.
    pub fn se_ha_movido(&self, ruta: &Path) -> Result<bool> {
        let hechos = self.inner.store.cambios_apuntados(Estado::Hecho)?;
        let mut pasos = hechos.iter().flat_map(|a| &a.pasos);
        Ok(pasos.any(|p| p.mueve() && ruta.starts_with(&p.a)))
    }

    /// Lleva a la Papelera una descarga, con lo que haya bajado, y la quita de la lista. Sin nada en
    /// `quedan`, no había ningún archivo suyo. No espera a lo que se esté haciendo con otros archivos:
    /// comprimir una carpeta grande tarda, y quitar una descarga no tiene por qué esperarla.
    ///
    /// # Errors
    /// Como [`Self::quitar_con_archivos`]. Lo que llegara a irse queda apuntado, y se puede devolver.
    pub async fn tirar_descarga(&self, titulo: &str, infohash: &str) -> Result<Hecho> {
        self.tirar_descarga_en(titulo, infohash, &Tanda::default())
            .await
    }

    pub(super) async fn tirar_descarga_en(
        &self,
        titulo: &str,
        infohash: &str,
        tanda: &Tanda,
    ) -> Result<Hecho> {
        let como = self.para_devolverla(infohash, tanda).await;
        match self.quitar_con_archivos_en(infohash, tanda).await {
            Ok(movidas) => {
                let hecho = self.apuntar_en_la_papelera(titulo, donde_estan(movidas), como)?;
                let no = tanda.dejados(infohash).into_iter();
                Ok(Hecho {
                    no: no.map(|r| (r, "lo usa otra descarga".to_owned())).collect(),
                    ..hecho
                })
            }
            Err(e) => {
                // A medias sigue en la lista: no habrá que darla de alta otra vez.
                let movidas = donde_estan(salud::se_fueron(e.as_ref()));
                if let Err(e) = self.apuntar_en_la_papelera(titulo, movidas, Devuelta::default()) {
                    undaload_sistema::diario::anotar("biblioteca", e);
                }
                Err(e)
            }
        }
    }

    /// Con qué vuelve a la lista: un torrent con el suyo, y lo demás, si estaba terminado, con lo que constaba de
    /// ello. Sin nada se tira igual, y vuelven solo sus archivos.
    pub(super) async fn para_devolverla(&self, infohash: &str, tanda: &Tanda) -> Devuelta {
        if !matches!(self.motor_de(infohash).await, Ok(EngineKind::Rqbit)) {
            let suya = self.inner.store.obtener(infohash).ok().flatten();
            return Devuelta {
                ficha: suya.filter(Descarga::terminada).map(|d| Box::new(d.into())),
                ..Devuelta::default()
            };
        }
        let bajaba = |t: &Transferencia| {
            matches!(
                t.estado,
                EstadoDescarga::Descargando | EstadoDescarga::EnCola
            )
        };
        let fila = tanda.fila(self, EngineKind::Rqbit, infohash).await;
        let seguia = fila.ok().flatten().is_some_and(|t| bajaba(&t));
        Devuelta {
            torrent: self.torrent_guardado(infohash).await.ok().map(Box::new),
            seguia: seguia.then(|| infohash.to_owned()),
            ficha: None,
        }
    }

    /// Como [`Self::quitar_archivo`], apuntado para poder devolverlo.
    ///
    /// # Errors
    /// Si no se puede quitar él solo.
    pub async fn tirar_de_un_torrent(
        &self,
        titulo: &str,
        infohash: &str,
        indice: usize,
    ) -> Result<Hecho> {
        let movida = self.quitar_archivo(infohash, indice).await?;
        self.apuntar_en_la_papelera(titulo, donde_estan(vec![movida]), Devuelta::default())
    }

    /// Apunta lo que ya está en la Papelera y no lo ha llevado ningún motor: un programa y sus datos, su
    /// versión anterior, un juego.
    ///
    /// # Errors
    /// Si no se puede escribir en el diario. Sigue en la Papelera del Mac.
    pub fn apuntar_tirados(&self, titulo: &str, tirados: Vec<Tirado>) -> Result<()> {
        self.apuntar_en_la_papelera(titulo, tirados, Devuelta::default())
            .map(drop)
    }

    /// Si no se puede apuntar no se devuelve nada: la persona ha pedido quitarlo, y quitado está.
    fn apuntar_en_la_papelera(
        &self,
        titulo: &str,
        tirados: Vec<Tirado>,
        como: Devuelta,
    ) -> Result<Hecho> {
        if tirados.is_empty() {
            return Ok(Hecho::default());
        }
        let pasos = pasos_de(tirados, como);
        let apuntado = self.inner.store.apuntar_ya_tirados(titulo, ahora(), &pasos);
        let apunte = apuntado.map_err(|e| {
            format!(
                "Está en la Papelera del Mac, pero no se ha podido apuntar aquí para devolverlo: {}",
                fallos::causa(&e)
            )
        })?;
        Ok(Hecho {
            apunte,
            quedan: pasos.into_iter().map(|p| p.a).collect(),
            ..Hecho::default()
        })
    }

    /// Lo que la app ha llevado a la Papelera y sigue allí.
    ///
    /// # Errors
    /// Si no se puede leer el diario.
    pub fn papelera(&self) -> Result<Vec<Papelera>> {
        Ok(self.papelera_y_las_idas()?.0)
    }

    /// Lo mismo, y cuántas cosas ya no están allí sin que las haya sacado la app: se olvidan, así que se dice una vez.
    ///
    /// # Errors
    /// Como [`Self::papelera`].
    pub fn papelera_y_las_idas(&self) -> Result<(Vec<Papelera>, usize)> {
        let (mut hay, mut idas) = (Vec::new(), 0);
        for mut a in self.inner.store.cambios_apuntados(Estado::Hecho)? {
            let en_ella = |p: &&Paso| matches!(p.como, Como::Papelera { ida: false, .. });
            if !a.pasos.iter().any(|p| en_ella(&p)) {
                continue;
            }
            // Si macOS no deja mirar o su disco no está puesto, no se sabe: se sigue enseñando.
            let (sin_llevar, cambia) = self.dar_por_idos(&mut a.pasos)?;
            idas += sin_llevar;
            if !a.pasos.iter().any(|p| en_ella(&p)) {
                self.inner.store.olvidar_tirados(a.id)?;
                self.inner.store.borrar_apunte(a.id)?;
                continue;
            }
            if cambia {
                self.inner.store.poner_pasos(a.id, &a.pasos)?;
            }
            hay.extend(a.pasos.iter().filter(en_ella).map(|p| Papelera {
                apunte: a.id,
                cuando: a.cuando,
                de: p.de.clone(),
                a: p.a.clone(),
                tamano: p.senas.map_or(0, |s| {
                    if s.carpeta {
                        crate::desinstalar::ocupa(&p.a)
                    } else {
                        lo_que_ocupa(&p.a, s.tamano)
                    }
                }),
            }));
        }
        Ok((hay, idas))
    }

    /// Apunta los que ya no están en la Papelera sin que los haya sacado la app. Del que ha vuelto a su sitio, porque se
    /// ha devuelto desde el Finder, se sigue sabiendo todo. Dice cuántos se han perdido de vista y si ha cambiado algo.
    fn dar_por_idos(&self, pasos: &mut [Paso]) -> Result<(usize, bool)> {
        let store = &self.inner.store;
        let (mut idas, mut cambia) = (0, false);
        for p in pasos.iter_mut() {
            let Como::Papelera {
                ida: false,
                borrandose,
                ficha,
                ..
            } = &p.como
            else {
                continue;
            };
            if !salud::ya_no_esta(&p.a) {
                continue;
            }
            if p.ha_vuelto() {
                store.destirar_elementos(&p.a, &p.de)?;
                if let Some(ficha) = ficha
                    && store.obtener(&ficha.infohash)?.is_none()
                {
                    store.alta(&Descarga::from(ficha.as_ref().clone()))?;
                }
            } else {
                store.olvidar_tirado(&p.a)?;
                idas += usize::from(!*borrandose);
            }
            if let Como::Papelera { ida, .. } = &mut p.como {
                *ida = true;
            }
            cambia = true;
        }
        Ok((idas, cambia))
    }

    /// Borra para siempre algo de lo que hay en [`Self::papelera`]. Lo pide la persona, y no se deshace.
    ///
    /// # Errors
    /// Si alguno no se puede borrar; los demás sí.
    pub fn vaciar_papelera(&self, apuntes: &[i64]) -> Result<usize> {
        let (mut borrados, mut fallo) = (0, None);
        for mut a in self.inner.store.cambios_apuntados(Estado::Hecho)? {
            if !apuntes.contains(&a.id) {
                continue;
            }
            for p in &mut a.pasos {
                if let Como::Papelera { borrandose, .. } = &mut p.como {
                    *borrandose = true;
                }
            }
            // Con el disco lleno no se puede apuntar, y es cuando más falta hace vaciarla.
            if let Err(e) = self.inner.store.poner_pasos(a.id, &a.pasos) {
                undaload_sistema::diario::anotar("biblioteca", e);
            }
            let mut queda = false;
            for p in &a.pasos {
                if !matches!(p.como, Como::Papelera { ida: false, .. }) {
                    continue;
                }
                // Está en la Papelera de un disco que no está puesto: ni se borra ni se olvida.
                if let Some(disco) = salud::volumen_ausente(&p.a) {
                    queda = true;
                    let motivo = format!("el disco «{disco}» no está conectado");
                    fallo = Some(de_cual(&p.de, motivo.into()));
                    continue;
                }
                // Solo lo que se dejó allí, si sigue siendo lo mismo.
                if !p.sigue() {
                    if !salud::ya_no_esta(&p.a) {
                        queda = true;
                        let motivo = "ha cambiado desde que se tiró: bórralo desde el Finder";
                        fallo = Some(de_cual(&p.de, motivo.into()));
                    }
                    continue;
                }
                match biblio::borrar(&p.a) {
                    Ok(()) => borrados += 1,
                    Err(e) => {
                        queda = true;
                        fallo = Some(de_cual(&p.de, fallos::causa(&e).into()));
                    }
                }
            }
            if !queda {
                self.inner.store.olvidar_tirados(a.id)?;
                self.inner.store.borrar_apunte(a.id)?;
            }
        }
        fallo.map_or(Ok(borrados), Err)
    }

    /// Deshace entero un apunte, del último paso al primero.
    ///
    /// # Errors
    /// Si algo ha cambiado desde entonces o no se puede devolver a su sitio. Lo ya devuelto se queda
    /// devuelto y el resto sigue en el diario, para intentarlo otra vez.
    pub async fn deshacer(&self, id: i64) -> Result<Apunte> {
        let mut apunte = self
            .inner
            .store
            .cambio_apuntado(Estado::Hecho, id)?
            .ok_or("ya no consta entre lo que se ha hecho")?;
        // Antes de tocar nada: si uno ya no es lo que se dejó, no se deja el resto a medias. Lo que se ha borrado o devuelto
        // desde el Mac no impide que vuelvan los demás.
        for p in &apunte.pasos {
            if p.como == Como::Carpeta || p.sigue() {
                continue;
            }
            if let Some(disco) = salud::volumen_ausente(&p.a) {
                return Err(
                    format!("«{}»: el disco «{disco}» no está conectado", nombre(&p.a)).into(),
                );
            }
            let tirado = matches!(p.como, Como::Papelera { .. });
            if !(tirado && salud::ya_no_esta(&p.a)) {
                return Err(
                    format!("«{}» ha cambiado o ya no está donde se dejó", nombre(&p.a)).into(),
                );
            }
        }
        if !apunte
            .pasos
            .iter()
            .any(|p| p.como == Como::Carpeta || p.sigue())
        {
            return Err("ya no está en la Papelera".into());
        }
        self.dar_por_idos(&mut apunte.pasos)?;
        soltar_lo_que_no_vuelve(&mut apunte.pasos);
        let mut quedan = apunte.pasos.clone();
        while let Some(paso) = quedan.pop() {
            if let Err(e) = self.volver(&paso).await {
                quedan.push(paso);
                self.inner.store.poner_pasos(id, &quedan)?;
                return Err(e);
            }
        }
        self.inner
            .store
            .cerrar_apunte(id, &apunte.titulo, Estado::Deshecho)?;
        Ok(apunte)
    }

    async fn volver(&self, paso: &Paso) -> Result<()> {
        let _mudandose = self.empieza_una_mudanza();
        let store = &self.inner.store;
        match &paso.como {
            Como::PorSuMotor {
                infohash,
                dentro: None,
            } => {
                let carpeta = paso.de.parent().ok_or("no tiene carpeta")?;
                std::fs::create_dir_all(carpeta)?;
                self.por_su_motor(infohash, &paso.a, carpeta, &nombre(&paso.de))
                    .await?;
                store.cambiar_rutas(&paso.a, &paso.de)
            }
            Como::PorSuMotor {
                infohash,
                dentro: Some(dentro),
            } => {
                let ahora = dentro.with_file_name(nombre(&paso.a));
                self.renombrar_en_torrent(infohash, &[(ahora, nombre(&paso.de))], None)
                    .await?;
                store.cambiar_rutas(&paso.a, &paso.de)
            }
            Como::Papelera {
                torrent,
                ficha,
                seguia,
                ida,
                ..
            } => {
                if !ida {
                    let suyo = paso.clone();
                    let sobra = tokio::task::spawn_blocking(move || suyo.deshacer())
                        .await?
                        .map_err(sin_permiso)?;
                    let fin = store.destirar_elementos(&paso.a, &paso.de);
                    tokio::task::spawn_blocking(move || sobra.borrar()).await?;
                    fin?;
                }
                if let Some(torrent) = torrent {
                    // El archivo ya está en su sitio. Que no vuelva a compartirse no es perderlo.
                    let carpeta = PathBuf::from(&torrent.carpeta);
                    let mut fin = self.traer_torrent(torrent, &carpeta).await;
                    if let (Ok(()), Some(infohash)) = (&fin, seguia) {
                        fin = self.retomar(infohash).await;
                    }
                    if let Err(e) = fin {
                        undaload_sistema::diario::anotar("biblioteca", e);
                    }
                }
                // Si entretanto se ha vuelto a pedir, manda la de ahora.
                if let Some(ficha) = ficha
                    && store.obtener(&ficha.infohash)?.is_none()
                {
                    store.alta(&Descarga::from(ficha.as_ref().clone()))?;
                }
                Ok(())
            }
            Como::Movido | Como::Copia | Como::Carpeta => {
                let suyo = paso.clone();
                let sobra = tokio::task::spawn_blocking(move || suyo.deshacer()).await??;
                let fin = if paso.como == Como::Movido {
                    store.cambiar_rutas(&paso.a, &paso.de)
                } else {
                    Ok(())
                };
                tokio::task::spawn_blocking(move || sobra.borrar()).await?;
                fin
            }
        }
    }

    /// Vuelve atrás lo que se quedó a medias porque la app se cerró. Con los motores en marcha, que son
    /// quienes mueven lo que se comparte. Dice cuántos se han resuelto: de los que falta un disco se sigue
    /// sabiendo lo mismo, y se intentan otra vez cuando se repita.
    ///
    /// # Errors
    /// Si no se puede leer el diario.
    pub async fn reparar_diario(&self) -> Result<usize> {
        // El que se esté haciendo ahora también está a medias.
        let _uno = self.inner.obra.lock().await;
        let mut resueltos = 0;
        for a in self.inner.store.cambios_apuntados(Estado::AMedias)? {
            // Lo que llegó entero a otro disco se queda: traerlo sería copiarlo otra vez.
            match self
                .desandar(a.id, &a.titulo, &a.pasos, EntreDiscos::SeQueda)
                .await
            {
                Ok(resuelto) => resueltos += usize::from(resuelto),
                Err(e) => undaload_sistema::diario::anotar("biblioteca", e),
            }
        }
        Ok(resueltos)
    }

    /// Lo que [`Self::reparar_diario`] no ha podido resolver: qué se estaba haciendo y qué disco falta.
    ///
    /// # Errors
    /// Si no se puede leer el diario.
    pub async fn sin_reparar(&self) -> Result<Vec<(String, String)>> {
        let _uno = self.inner.obra.lock().await;
        let cortados = self.inner.store.cambios_apuntados(Estado::AMedias)?;
        Ok(cortados
            .into_iter()
            .filter_map(|a| {
                let disco = a.pasos.iter().find_map(disco_que_falta)?;
                Some((a.titulo, disco))
            })
            .collect())
    }

    /// Vuelve atrás unos pasos, del último al primero, y deja el apunte como corresponda: sin él si no queda
    /// nada, hecho con lo que no haya podido volver, o a medias si falta un disco. Dice si ha quedado resuelto.
    async fn desandar(
        &self,
        id: i64,
        titulo: &str,
        pasos: &[Paso],
        entre_discos: EntreDiscos,
    ) -> Result<bool> {
        let store = &self.inner.store;
        let (mut dados, mut faltan) = (Vec::new(), false);
        for (i, paso) in pasos.iter().enumerate().rev() {
            match self.repasar_paso(paso, entre_discos).await? {
                Queda::Deshecho => {}
                Queda::Dado(p) => dados.push((i, p)),
                Queda::FaltaUnDisco => faltan = true,
            }
        }
        for (i, paso) in &dados {
            store.apuntar_paso(id, *i, paso, true)?;
        }
        if faltan {
            return Ok(false);
        }
        if dados.iter().all(|(_, p)| p.como == Como::Carpeta) {
            store.borrar_apunte(id)?;
            return Ok(true);
        }
        for (i, paso) in pasos.iter().enumerate() {
            if !dados.iter().any(|(suyo, _)| *suyo == i) {
                store.apuntar_paso(id, i, paso, false)?;
            }
        }
        store.cerrar_apunte(id, titulo, Estado::Hecho)?;
        Ok(true)
    }

    async fn repasar_paso(&self, paso: &Paso, entre_discos: EntreDiscos) -> Result<Queda> {
        let store = &self.inner.store;
        if paso.como == Como::Carpeta {
            self.volver(paso).await?;
            let sigue = paso.a.symlink_metadata().is_ok();
            return Ok(if sigue {
                Queda::Dado(paso.clone())
            } else {
                Queda::Deshecho
            });
        }
        let Some(dado) = paso.donde_quedo() else {
            return Ok(if disco_que_falta(paso).is_some() {
                Queda::FaltaUnDisco
            } else {
                Queda::Deshecho
            });
        };
        if dado.mueve() && dado.sigue_el_original() {
            if dado.sobra_la_copia() {
                // Se cortó entre copiarlo y quitar el original, que es el que consta. La copia la hizo la app: si
                // sigue siendo igual, se quita; si no, se quedan los dos.
                let quitar = move || -> Result<()> {
                    let huella = crate::hash::sha256_archivo;
                    if huella(&dado.de)? == huella(&dado.a)? {
                        std::fs::remove_file(&dado.a)?;
                    }
                    Ok(())
                };
                if let Err(e) = tokio::task::spawn_blocking(quitar).await? {
                    undaload_sistema::diario::anotar("biblioteca", e);
                }
                return Ok(Queda::Deshecho);
            }
            if dado.senas.is_some_and(|s| s.carpeta) {
                // Pueden ser las dos enteras: no se toca ninguna.
                return Ok(Queda::Deshecho);
            }
            // En su sitio de antes hay ya otra cosa: se queda donde está.
            store.cambiar_rutas(&dado.de, &dado.a)?;
            return Ok(Queda::Dado(dado));
        }
        let se_queda = entre_discos == EntreDiscos::SeQueda && dado.mueve() && dado.entre_discos();
        if !se_queda {
            match self.volver(&dado).await {
                Ok(()) => return Ok(Queda::Deshecho),
                Err(e) => undaload_sistema::diario::anotar("biblioteca", e),
            }
        }
        if dado.mueve() {
            // Lo que consta tiene que ser donde está.
            store.cambiar_rutas(&dado.de, &dado.a)?;
        }
        Ok(Queda::Dado(dado))
    }

    /// Hace algo apuntándolo todo; si falla, deshace lo que llevara.
    async fn en_el_diario(
        &self,
        titulo: &str,
        hacer: impl AsyncFnOnce(&mut Obra<'_>) -> Result<()>,
    ) -> Result<Hecho> {
        let _uno = self.inner.obra.lock().await;
        let store = &self.inner.store;
        let id = store.abrir_apunte(titulo, ahora())?;
        let mut obra = Obra::nueva(self, id);
        let fin = hacer(&mut obra).await;
        let Obra { pasos, copias, .. } = obra;
        if let Err(e) = fin {
            // Lo que no pueda volver sigue en el diario, con su sitio.
            if let Err(otro) = self.desandar(id, titulo, &pasos, EntreDiscos::Vuelve).await {
                undaload_sistema::diario::anotar("biblioteca", otro);
            }
            return Err(e);
        }
        if pasos.is_empty() {
            // No se ha hecho nada: no hay qué deshacer.
            store.borrar_apunte(id)?;
            return Ok(Hecho::default());
        }
        store.cerrar_apunte(id, titulo, Estado::Hecho)?;
        self.repasar_tras(&pasos);
        Ok(Hecho {
            apunte: id,
            cambian: pasos
                .iter()
                .filter(|p| p.mueve())
                .map(|p| (p.de.clone(), p.a.clone()))
                .collect(),
            quedan: pasos
                .into_iter()
                .filter(|p| p.como != Como::Carpeta)
                .map(|p| p.a)
                .collect(),
            copias,
            no: Vec::new(),
            faltan: Vec::new(),
        })
    }

    /// Mira otra vez las carpetas en las que se acaba de tocar algo. macOS también avisará, pero tarda.
    fn repasar_tras(&self, pasos: &[Paso]) {
        let carpetas: BTreeSet<PathBuf> = pasos
            .iter()
            .filter(|p| !matches!(p.como, Como::Papelera { .. }))
            .filter_map(|p| p.a.parent().map(Path::to_owned))
            .collect();
        for carpeta in carpetas {
            let _ = self.mirar_en(&carpeta, Hondo::Aqui);
        }
        for p in pasos.iter().filter(|p| p.como == Como::Copia) {
            if p.a.is_dir() && p.a.extension().is_none() {
                let _ = self.mirar_en(&p.a, Hondo::Todo);
            }
            let _ = self
                .inner
                .store
                .heredar_acceso(&p.de, &p.a)
                .ha_fallado("motor");
        }
    }

    /// Las carpetas que se miran: la de descargas y las que ha añadido la persona.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn carpetas_de_la_biblioteca(&self) -> Result<Vec<PathBuf>> {
        let mut todas: Vec<PathBuf> = self.carpeta_que_se_mira().into_iter().collect();
        for r in self.inner.store.raices()? {
            // La de dentro de otra ya se mira.
            if !todas.iter().any(|t| r.ruta.starts_with(t)) {
                todas.retain(|t| !t.starts_with(&r.ruta));
                todas.push(r.ruta);
            }
        }
        Ok(todas)
    }

    /// El disco que le falta a una carpeta de las que se miran. Uno de la red puede estar puesto en cualquier sitio, y
    /// al irse deja una carpeta vacía en su lugar: no es que se haya borrado lo que tenía.
    #[must_use]
    pub fn disco_ausente(&self, raiz: &Path) -> Option<String> {
        if let Some(disco) = salud::volumen_ausente(raiz) {
            return Some(disco);
        }
        let origen = self.inner.store.origen_de(raiz).ok().flatten()?;
        let hay_algo = || std::fs::read_dir(raiz).is_ok_and(|mut d| d.next().is_some());
        if crate::volumenes::es_de_la_red(raiz) || hay_algo() {
            return None;
        }
        // «//ana@nas/Cine» se dice «Cine».
        let nombre = origen
            .rsplit('/')
            .find(|n| !n.is_empty())
            .unwrap_or(&origen);
        Some(nombre.to_owned())
    }

    /// Pone al día el índice con lo que hay en una carpeta de las que se miran. Dice si ha cambiado algo.
    ///
    /// # Errors
    /// Si no se puede leer la carpeta: con su disco fuera, lo que se sabía de ella se queda como estaba.
    pub fn mirar_en(&self, carpeta: &Path, hondo: Hondo) -> Result<bool> {
        self.mirar_sin(&self.sin_acabar(), carpeta, hondo)
    }

    fn mirar_sin(&self, sin_acabar: &SinAcabar, carpeta: &Path, hondo: Hondo) -> Result<bool> {
        let raices = self.carpetas_de_la_biblioteca()?;
        let Some(raiz) = raices.iter().find(|r| carpeta.starts_with(r)) else {
            return Ok(false);
        };
        let con_su_disco = || match self.disco_ausente(raiz) {
            Some(disco) => Err(format!("el disco «{disco}» no está conectado")),
            None => Ok(()),
        };
        con_su_disco()?;
        let ambito = match hondo {
            Hondo::Todo => Ambito::Carpeta(carpeta),
            Hondo::Aqui => Ambito::SoloEn(carpeta),
        };
        if carpeta != raiz && salud::ya_no_esta(carpeta) {
            // Una de dentro que ya no está se ha llevado lo suyo.
            return self
                .inner
                .store
                .poner_vistos(&Ambito::Carpeta(carpeta), &[], ahora());
        }
        let mut hay = Vec::new();
        let sin_leer = biblio::recorrer(carpeta, &|r| sin_acabar.es(r), hondo, &mut |aqui| {
            hay.extend(aqui);
            Ok(())
        })?;
        // Si se ha ido mientras se miraba, lo que falta en la lista no es que se haya borrado.
        con_su_disco()?;
        if carpeta == raiz {
            let suyo = crate::volumenes::de(raiz).filter(|v| v.de_la_red);
            self.inner
                .store
                .poner_origen(raiz, suyo.as_ref().map(|v| v.origen.as_str()))?;
        }
        self.inner
            .store
            .poner_vistos_salvo(&ambito, &hay, &sin_leer, ahora())
    }

    /// Mira por primera vez una carpeta, y va poniendo en el índice lo que encuentra: `al_ir` lo oye cada poco. Al
    /// acabar queda como con [`Self::mirar_en`].
    ///
    /// # Errors
    /// Los de [`Self::mirar_en`].
    pub fn mirar_poco_a_poco(&self, carpeta: &Path, mut al_ir: impl FnMut()) -> Result<bool> {
        /// De una vez: la base se suelta entre medias.
        const TANDA: usize = 400;
        if self.disco_ausente(carpeta).is_none() {
            let ambito = Ambito::Carpeta(carpeta);
            let store = &self.inner.store;
            // Por tandas y no por subcarpetas: con miles de ellas eran miles de escrituras.
            let mut juntos = Vec::new();
            let mut poner = |vistos: &[biblio::Visto]| -> Result<()> {
                for tanda in vistos.chunks(TANDA) {
                    store.sumar_vistos(&ambito, tanda, ahora())?;
                    al_ir();
                }
                Ok(())
            };
            let sin_acabar = self.sin_acabar();
            biblio::recorrer(carpeta, &|r| sin_acabar.es(r), Hondo::Todo, &mut |aqui| {
                juntos.extend(aqui);
                if juntos.len() < TANDA {
                    return Ok(());
                }
                poner(&std::mem::take(&mut juntos))
            })?;
            poner(&juntos)?;
        }
        self.mirar_en(carpeta, Hondo::Todo)
    }

    /// Lo que aún se está bajando, que no es de la Biblioteca.
    fn sin_acabar(&self) -> SinAcabar {
        let motor = self.rqbit_actual();
        let todas = self.inner.store.listar().unwrap_or_default();
        let suyas = todas.into_iter().filter(|d| !d.terminada()).flat_map(|d| {
            let del_torrent = motor
                .as_ref()
                .and_then(|m| m.rutas_archivos(&d.infohash).ok());
            del_torrent.map_or_else(
                || d.ruta.map(PathBuf::from).into_iter().collect(),
                |(_, archivos)| archivos,
            )
        });
        SinAcabar::de(suyas)
    }

    /// Pone al día lo de las descargas terminadas que no estén ya en el índice donde dicen estar. Dice si
    /// ha cambiado algo.
    ///
    /// # Errors
    /// Si no se puede leer o escribir la base.
    pub fn mirar_descargas(&self, ya: &mut HashSet<(String, String)>) -> Result<bool> {
        let todas = self.inner.store.listar()?;
        // La que ya no está en la lista ha soltado sus archivos: hay que volver a leer. Y si vuelve, se mira otra vez.
        let habia = ya.len();
        let siguen: HashSet<&str> = todas.iter().map(|d| d.infohash.as_str()).collect();
        ya.retain(|(id, _)| siguen.contains(id.as_str()));
        let mut cambia = ya.len() != habia;
        let mut sueltos = None;
        for d in todas {
            let Some(ruta) = d.ruta.clone().filter(|r| !r.is_empty() && d.terminada()) else {
                continue;
            };
            let llave = (d.infohash.clone(), ruta.clone());
            let ruta = Path::new(&ruta);
            if salud::volumen_ausente(ruta).is_some() || ruta.symlink_metadata().is_err() {
                // Cuando vuelva hay que mirarla otra vez.
                ya.remove(&llave);
                continue;
            }
            // De eD2k se guarda la carpeta hasta saber cuál es su archivo: lo que hay en ella es de todas.
            if ya.contains(&llave) || d.motor == EngineKind::Amule && ruta.is_dir() {
                continue;
            }
            let suyos = sueltos.get_or_insert_with(|| self.sueltos());
            let rutas = suyos
                .get(&d.infohash)
                .cloned()
                .unwrap_or_else(|| vec![ruta.to_owned()]);
            let vistos = biblio::mirar_descarga(&rutas);
            let ambito = Ambito::Descarga(&d.infohash);
            cambia |= self.inner.store.poner_vistos(&ambito, &vistos, ahora())?;
            if !vistos.is_empty() {
                ya.insert(llave);
            }
        }
        Ok(cambia)
    }

    /// Busca archivos repetidos entre los de la Biblioteca.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn duplicados(
        &self,
        parar: &AtomicBool,
        avance: impl Fn(usize, usize),
    ) -> Result<Vec<biblio::duplicados::Iguales>> {
        let elementos = self.inner.store.elementos()?;
        let suyos: Vec<_> = elementos.into_iter().filter(|e| e.tirado == 0).collect();
        if parar.load(Ordering::Relaxed) {
            return Ok(Vec::new());
        }
        Ok(biblio::duplicados::buscar(
            &self.inner.store,
            &suyos,
            parar,
            avance,
        ))
    }

    /// Lo que macOS avisa que ha cambiado, puesto en el índice. Dice si ha cambiado algo.
    pub fn atender_cambios(&self, cambios: &[fsevents::Cambio]) -> bool {
        let mut vistas = HashSet::new();
        let mut cambia = false;
        // Con mil torrents a medias, preguntarlo por cada aviso ocupaba un núcleo entero.
        let mut sin_acabar = self.sin_acabar();
        let mut sabido = Instant::now();
        for c in cambios {
            let hondo = if c.entera { Hondo::Todo } else { Hondo::Aqui };
            if !vistas.insert((c.carpeta.clone(), c.entera)) {
                continue;
            }
            // Un cambio dentro de una app o de un proyecto es un cambio suyo.
            let carpeta = biblio::fuera_del_paquete(&c.carpeta);
            if sabido.elapsed() >= SE_SABE {
                sin_acabar = self.sin_acabar();
                sabido = Instant::now();
            }
            cambia |= self
                .mirar_sin(&sin_acabar, carpeta, hondo)
                .unwrap_or_default();
            // Una carpeta que llega entera de otro sitio solo avisa de la que la recibe.
            if !c.entera {
                for nueva in self.sin_mirar(carpeta) {
                    cambia |= self
                        .mirar_sin(&sin_acabar, &nueva, Hondo::Todo)
                        .unwrap_or_default();
                }
            }
        }
        cambia
    }

    /// Las subcarpetas de las que no se sabe nada: acaban de llegar.
    fn sin_mirar(&self, carpeta: &Path) -> Vec<PathBuf> {
        let raices = self.carpetas_de_la_biblioteca().unwrap_or_default();
        if !raices.iter().any(|r| carpeta.starts_with(r)) {
            // Al crearse una de las que se miran, macOS avisa a veces de la que la recibe. Esa no se abre: puede ser Descargas,
            // y preguntaría a la persona.
            return raices
                .into_iter()
                .filter(|r| r.parent() == Some(carpeta) && r.is_dir())
                .filter(|r| !self.inner.store.hay_debajo(r).unwrap_or(true))
                .collect();
        }
        let Ok(entradas) = std::fs::read_dir(carpeta) else {
            return Vec::new();
        };
        entradas
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
            .map(|e| e.path())
            .filter(|r| !self.inner.store.hay_debajo(r).unwrap_or(true))
            .collect()
    }
}

/// Qué pasa con los demás si uno no se puede tirar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SiFalla {
    /// No se va ninguno.
    Ninguno,
    /// Se van igual.
    LosDemas,
}

/// Qué se hace al volver atrás con lo que ya llegó a otro disco.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EntreDiscos {
    /// Se trae: la persona espera que quede todo como estaba.
    Vuelve,
    SeQueda,
}

/// En qué queda un paso al volver atrás.
enum Queda {
    /// Está como antes, o no llegó a darse.
    Deshecho,
    /// Sigue dado, y aquí está.
    Dado(Paso),
    /// No se sabe hasta que se conecte un disco.
    FaltaUnDisco,
}

/// El disco sin el que no se sabe qué fue de un paso.
fn disco_que_falta(paso: &Paso) -> Option<String> {
    let esta = |r: &Path| r.symlink_metadata().is_ok();
    if !paso.mueve() || esta(&paso.de) || esta(&paso.a) {
        return None;
    }
    [&paso.a, &paso.de]
        .into_iter()
        .find_map(|r| salud::volumen_ausente(r))
}

/// Con qué vuelve a la lista una descarga tirada, además de sus archivos.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Devuelta {
    pub(super) torrent: Option<Box<TorrentGuardado>>,
    pub(super) ficha: Option<Box<DeLista>>,
    pub(super) seguia: Option<String>,
}

/// Lo que se va haciendo dentro de un apunte.
struct Obra<'a> {
    manager: &'a EngineManager,
    id: i64,
    pasos: Vec<Paso>,
    copias: usize,
}

/// Los pasos con los que se devuelve lo tirado. El primero se lleva con qué volver a compartirlo, si era un torrent: con
/// él vuelve toda ella.
fn pasos_de(tirados: Vec<Tirado>, mut vuelve: Devuelta) -> Vec<Paso> {
    tirados
        .into_iter()
        .map(|Tirado { de, a }| {
            let Devuelta {
                torrent,
                ficha,
                seguia,
            } = std::mem::take(&mut vuelve);
            let como = Como::Papelera {
                torrent,
                ficha,
                seguia,
                ida: false,
                borrandose: false,
            };
            Paso::hecho(de, a, como)
        })
        .collect()
}

/// De una descarga de la que ya no queda ningún archivo en la Papelera no vuelve nada: ponerla en la lista la bajaría otra
/// vez. Sus archivos van detrás del primero, que es el que lleva cómo se comparte.
fn soltar_lo_que_no_vuelve(pasos: &mut [Paso]) {
    let mut queda = false;
    for p in pasos.iter_mut().rev() {
        let Como::Papelera {
            torrent,
            ficha,
            seguia,
            ida,
            ..
        } = &mut p.como
        else {
            queda = false;
            continue;
        };
        queda |= !*ida;
        if torrent.is_some() || ficha.is_some() {
            if !queda {
                (*torrent, *ficha, *seguia) = (None, None, None);
            }
            queda = false;
        }
    }
}

/// Lo que ocupa en el disco un archivo que mide eso: uno a medias tiene huecos, que no ocupan.
fn lo_que_ocupa(ruta: &Path, mide: u64) -> u64 {
    use std::os::unix::fs::MetadataExt as _;
    ruta.symlink_metadata()
        .map_or(mide, |m| mide.min(m.blocks() * 512))
}

/// Dónde ha dejado la Papelera cada uno de los que ha movido un motor.
fn donde_estan(movidas: Vec<PathBuf>) -> Vec<Tirado> {
    movidas
        .into_iter()
        .filter_map(|de| salud::adonde_fue(&de).map(|a| Tirado { de, a }))
        .collect()
}

impl<'a> Obra<'a> {
    fn nueva(manager: &'a EngineManager, id: i64) -> Self {
        Self {
            manager,
            id,
            pasos: Vec::new(),
            copias: 0,
        }
    }

    /// Están en la Papelera.
    fn tirados(&mut self, tirados: Vec<Tirado>, vuelve: Devuelta) -> Result<()> {
        let desde = self.pasos.len();
        // Aunque no se pueda apuntar, si hay que volver atrás se sabe dónde están.
        self.pasos.extend(pasos_de(tirados, vuelve));
        let store = &self.manager.inner.store;
        store.tirar_elementos(self.id, desde, &self.pasos[desde..])
    }

    /// Apunta lo que se va a hacer, antes de hacerlo.
    fn intentar(&self, de: &Path, a: &Path, como: Como) -> Result<()> {
        // De una copia no se puede saber si es la que se iba a hacer: sin señas, no se toca.
        let senas = Senas::de(de).filter(|_| como != Como::Copia);
        let paso = Paso {
            de: de.to_owned(),
            a: a.to_owned(),
            como,
            senas,
        };
        self.manager
            .inner
            .store
            .apuntar_paso(self.id, self.pasos.len(), &paso, false)
    }

    /// Ya hay una copia en `a`, comprobada, y se va a quitar el original.
    fn intentar_ya_en(&self, de: &Path, a: &Path) -> Result<()> {
        let paso = Paso::hecho(de.to_owned(), a.to_owned(), Como::Movido);
        self.manager
            .inner
            .store
            .apuntar_paso(self.id, self.pasos.len(), &paso, false)
    }

    /// Ya está, y ha quedado en `a`.
    fn hecho(&mut self, de: PathBuf, a: PathBuf, como: Como) -> Result<()> {
        let paso = Paso::hecho(de, a, como);
        let puesto = self.pasos.len();
        self.pasos.push(paso);
        self.manager
            .inner
            .store
            .apuntar_paso(self.id, puesto, &self.pasos[puesto], true)
    }

    /// Deja un texto nuevo. Si ya hay algo con ese nombre, o su carpeta no está, no hace nada.
    fn escribir(&mut self, ruta: &Path, texto: &str) -> Result<()> {
        use std::io::Write as _;
        let nuevo = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(ruta);
        let mut archivo = match nuevo {
            Ok(a) => a,
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::AlreadyExists | std::io::ErrorKind::NotFound
                ) =>
            {
                return Ok(());
            }
            Err(e) => return Err(fallos::causa(&e).into()),
        };
        archivo
            .write_all(texto.as_bytes())
            .and_then(|()| archivo.sync_all())
            .map_err(|e| fallos::causa(&e))?;
        drop(archivo);
        self.hecho(ruta.to_owned(), ruta.to_owned(), Como::Copia)
    }

    /// Crea lo que falte de una carpeta, y lo apunta para quitarlo al deshacer.
    fn crear_carpeta(&mut self, carpeta: &Path) -> Result<()> {
        let faltan: Vec<PathBuf> = carpeta
            .ancestors()
            .take_while(|c| c.symlink_metadata().is_err())
            .map(Path::to_owned)
            .collect();
        for c in faltan.into_iter().rev() {
            std::fs::create_dir(&c).map_err(|e| fallos::causa(&e))?;
            self.hecho(c.clone(), c, Como::Carpeta)?;
        }
        Ok(())
    }
}

/// Una carpeta de trabajo que se va con quien la usa.
struct Escondida(PathBuf);

impl Drop for Escondida {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// La ruta sin enlaces y con las mayúsculas que tiene en el disco; si no está, como venía.
fn de_verdad(ruta: &Path) -> PathBuf {
    ruta.canonicalize().unwrap_or_else(|_| ruta.to_owned())
}

/// Cambia el nombre en la misma carpeta. Cambiar solo mayúsculas no choca consigo mismo, aunque para el
/// disco sea el mismo nombre.
fn renombrar_aqui(de: &Path, carpeta: &Path, nombre: &str) -> std::io::Result<PathBuf> {
    let suyo = de.file_name().unwrap_or_default().to_string_lossy();
    let ruta = carpeta.join(nombre);
    if suyo.to_lowercase() == nombre.to_lowercase() && !crate::directa::es_otro(de, &ruta) {
        std::fs::rename(de, &ruta)?;
        return Ok(ruta);
    }
    biblio::mover_a_libre(de, carpeta, nombre)
}

type Fallo = Box<dyn std::error::Error + Send + Sync>;

/// «No se pudo con «Silo.mkv»: aún se está bajando».
fn de_cual(ruta: &Path, e: Fallo) -> Fallo {
    format!(
        "no se pudo con «{}»: {}",
        nombre(ruta),
        fallos::frase(e.as_ref())
    )
    .into()
}

/// macOS solo deja a unas pocas apps mirar en la Papelera.
fn sin_permiso(e: Fallo) -> Fallo {
    let negado = e
        .downcast_ref::<std::io::Error>()
        .is_some_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied);
    if negado {
        "macOS no deja sacarlo de la Papelera desde aquí: ábrela en el Finder y elige «Devolver»"
            .into()
    } else {
        e
    }
}

/// «Silo copia.mkv», «Silo copia 2.mkv»: como el Finder.
fn nombre_de_copia(ruta: &Path, carpeta: &Path) -> String {
    let base = ruta.file_stem().unwrap_or_default().to_string_lossy();
    let punto = ruta
        .extension()
        .map_or_else(String::new, |e| format!(".{}", e.to_string_lossy()));
    let libre = |n: &String| carpeta.join(n).symlink_metadata().is_err();
    std::iter::once(format!("{base} copia{punto}"))
        .chain((2..1_000).map(|n| format!("{base} copia {n}{punto}")))
        .find(libre)
        .unwrap_or_else(|| format!("{base} copia{punto}"))
}

#[cfg(test)]
#[path = "biblioteca/tests.rs"]
mod tests;
