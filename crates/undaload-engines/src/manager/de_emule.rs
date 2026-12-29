//! Mete en el `amuled` de la app lo que trae [`crate::emule`].
//!
//! Lo largo, que es copiar y comprobar, se hace aparte y con todo en marcha. Lo que toca al perfil de la app, con
//! su `amuled` parado, porque al salir vuelve a escribir sus archivos. Antes se guarda lo que había; si algo falla a
//! mitad, vuelve.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::a_fondo::no_se_comparte;
use super::{EngineManager, SIN_CARPETAS};
use crate::Result;
use crate::amuled;
use crate::emule::{self, CLAVE, CLIENTES, CONOCIDOS, Copiada, PREFERENCIAS, Perfil};
use crate::engine::{EngineKind, EstadoDescarga};
use crate::fallos::HaFallado as _;
use crate::importar::Descartado;
use crate::store::Descarga;

/// Donde se deja lo copiado hasta que se sabe que está bien. aMule no mira las carpetas de dentro.
const DE_PASO: &str = "trayendo";
/// Las copias del perfil de la app que se hacen antes de traer.
const ANTES: &str = "antes-de-traer";
/// Lo que se le da a aMule para decir que las tiene, y cada cuánto se le pregunta. Al arrancar las lee todas.
const PARA_CONFIRMAR: Duration = Duration::from_millis(if cfg!(test) { 300 } else { 20_000 });
const ENTRE_PREGUNTAS: Duration = Duration::from_millis(if cfg!(test) { 20 } else { 500 });
/// Lo que se deja libre en el disco después de copiar.
const MARGEN: u64 = 1 << 30;

/// Qué ha pasado al traer lo de un aMule.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeEmule {
    pub anadidas: usize,
    pub ya_estaban: usize,
    pub fallidas: Vec<Descartado>,
    /// Trozos que no estaban bien y se vuelven a bajar.
    pub danados: usize,
    /// Se entra en la red con la suya de siempre.
    pub identidad: bool,
    pub personas: usize,
    /// Las que se comparten ahora desde aquí.
    pub carpetas: usize,
    pub sin_compartir: Vec<Descartado>,
    /// Todo está en su sitio y eD2k no ha arrancado: por qué. Se carga cuando arranque.
    pub sin_arrancar: Option<String>,
    /// Las que están puestas y aMule no ha llegado a decir si las admite.
    pub sin_confirmar: usize,
}

/// Una que ya está copiada y comprobada.
struct Lista {
    ficha: Descarga,
    datos: PathBuf,
}

impl EngineManager {
    /// Trae lo de `perfil`, que se vuelve a mirar: puede haber cambiado desde que se enseñó. A `avisar` se le dice
    /// cuántos bytes van comprobados y de cuántos.
    ///
    /// # Errors
    /// Si el otro programa está abierto, no hay sitio, o no se puede escribir en el perfil de la app: entonces queda
    /// como estaba. Lo que falle de una en una va en el resultado.
    pub async fn traer_de_emule(
        &self,
        perfil: &Perfil,
        avisar: impl Fn(u64, u64) + Send + 'static,
    ) -> Result<DeEmule> {
        let carpeta = self
            .inner
            .amule_propio_carpeta
            .clone()
            .ok_or(SIN_CARPETAS)?;
        let raiz = perfil.carpeta.clone();
        let perfil = tokio::task::spawn_blocking(move || emule::examinar(&raiz)).await??;
        if perfil.abierto {
            return Err(sigue_abierto(&perfil).into());
        }
        let config = carpeta.join("config");
        let temporal = carpeta.join("temp");
        let paso = temporal.join(DE_PASO);
        let _limpia = Barre(paso.clone());
        // Lo que dejó un intento cortado.
        let _ = std::fs::remove_dir_all(&paso);
        std::fs::create_dir_all(&config)?;
        std::fs::create_dir_all(&paso)?;

        let mut hecho = DeEmule::default();
        let listas = self
            .copiar_descargas(&perfil, &paso, &mut hecho, avisar)
            .await?;

        let _de_una_en_una = self.inner.ed2k_carpetas.lock().await;
        let _turno = self.inner.ed2k_turno.lock().await;
        // Copiar puede llevar minutos: se mira otra vez justo antes de lo que no tiene arreglo a medias.
        if perfil.sigue_abierto() {
            return Err(sigue_abierto(&perfil).into());
        }
        let en_marcha = self.inner.amule_propio.lock().await.is_some() || self.ed2k_aplazado();
        self.detener_amule().await;
        let carpetas = match self.cambiar_el_perfil(&perfil, &config, &mut hecho) {
            Ok(carpetas) => carpetas,
            Err(e) => {
                if en_marcha {
                    // Si ahora no arranca, lo hará al abrir la app: lo que importa es el fallo de antes.
                    let _ = self.activar_amule(|_| {}).await;
                }
                return Err(e);
            }
        };
        // Desde aquí ya no se vuelve atrás: lo que falle se cuenta, y lo demás sigue.
        let mut puestas = Vec::new();
        for lista in listas {
            match self.colocar(&lista, &temporal) {
                Ok(datos) => puestas.push(Lista { datos, ..lista }),
                Err(e) => hecho.fallidas.push(Descartado {
                    nombre: lista.ficha.nombre,
                    motivo: crate::fallos::causa(&e),
                }),
            }
        }
        hecho.anadidas = puestas.len();
        if let Err(e) = self.activar_amule(|_| {}).await {
            hecho.carpetas = carpetas.len();
            hecho.sin_arrancar = Some(crate::fallos::en_frase(e));
            return Ok(hecho);
        }
        self.confirmar(&puestas, &mut hecho).await;
        self.compartir_traidas(&config, carpetas, &mut hecho).await;
        Ok(hecho)
    }

    /// Guarda lo de la app, junta lo de los dos y apunta lo que se comparte. Si algo falla, queda como estaba.
    fn cambiar_el_perfil(
        &self,
        perfil: &Perfil,
        config: &Path,
        hecho: &mut DeEmule,
    ) -> Result<Vec<PathBuf>> {
        let guardado = guardar_lo_de_antes(config)?;
        juntar_perfiles(perfil, config, hecho)
            .and_then(|()| self.apuntar_carpetas(perfil, config, hecho))
            .inspect_err(|_| {
                if let Err(e) = devolver_lo_de_antes(&guardado, config) {
                    undaload_sistema::diario::anotar("eD2k", crate::fallos::causa(&e));
                }
            })
    }

    /// Copia y comprueba las que aquí no están.
    async fn copiar_descargas(
        &self,
        perfil: &Perfil,
        paso: &Path,
        hecho: &mut DeEmule,
        avisar: impl Fn(u64, u64) + Send + 'static,
    ) -> Result<Vec<Lista>> {
        let mut en_marcha = Vec::new();
        if let Ok(cliente) = self.amule_cliente().await {
            en_marcha = cliente.listar().await.unwrap_or_default();
        }
        let (estaban, faltan): (Vec<_>, Vec<_>) = perfil.descargas.iter().cloned().partition(|d| {
            self.ya_en_la_lista(&d.huella) || en_marcha.iter().any(|t| t.infohash == d.huella)
        });
        hecho.ya_estaban = estaban.len();
        hecho.fallidas.clone_from(&perfil.descartadas);
        let total: u64 = faltan.iter().map(|d| d.en_disco).sum();
        // Lo del mismo disco se clona. Las descargas no tienen por qué estar en el de la configuración.
        let ocupa: u64 = faltan
            .iter()
            .filter(|d| !mismo_disco(&d.ficha, paso))
            .map(|d| d.en_disco)
            .sum();
        if ocupa > 0 {
            let libre = crate::salud::espacio_libre_bytes(paso).unwrap_or(0);
            if libre < ocupa.saturating_add(MARGEN) {
                return Err(crate::salud::CausaFallo::DiscoLleno
                    .mensaje_puntual(Some(ocupa))
                    .into());
            }
        }
        let (general, paso) = (self.carpeta_de_ed2k(), paso.to_owned());
        let (listas, fallidas, danados) = tokio::task::spawn_blocking(move || {
            let (mut listas, mut fallidas, mut danados) = (Vec::new(), Vec::new(), 0);
            let van = std::cell::Cell::new(0);
            for (i, d) in faltan.into_iter().enumerate() {
                let datos = paso.join(format!("{i}.part"));
                let copiada = emule::copiar(&d, &datos, &|leidos| {
                    van.set(van.get() + leidos);
                    avisar(van.get(), total);
                });
                match copiada {
                    Ok(c) => {
                        danados += c.danados;
                        listas.push(Lista {
                            ficha: ficha_de(&d, c, general.as_deref()),
                            datos,
                        });
                    }
                    Err(e) => fallidas.push(Descartado {
                        nombre: d.nombre,
                        motivo: crate::fallos::causa(&e),
                    }),
                }
            }
            (listas, fallidas, danados)
        })
        .await?;
        hecho.fallidas.extend(fallidas);
        hecho.danados = danados;
        Ok(listas)
    }

    /// La pone donde la busca `amuled`, con un número que no tenga nadie, y le abre ficha.
    fn colocar(&self, lista: &Lista, temporal: &Path) -> Result<PathBuf> {
        let libre = (1..100_000)
            .map(|n| temporal.join(format!("{n:03}.part")))
            .find(|datos| {
                [".met", ".met.bak", ""]
                    .iter()
                    .all(|mas| con(datos, mas).symlink_metadata().is_err())
            })
            .ok_or("no queda ningún número libre")?;
        self.inner.store.alta(&lista.ficha)?;
        // La ficha, lo último: sin sus datos al lado, aMule la daría por rota.
        let puesta = std::fs::rename(&lista.datos, &libre)
            .and_then(|()| std::fs::rename(con(&lista.datos, ".met"), con(&libre, ".met")));
        if let Err(e) = puesta {
            let _ = std::fs::remove_file(&libre);
            let _ = self
                .inner
                .store
                .deshacer_alta(&lista.ficha.infohash)
                .ha_fallado("motor");
            return Err(e.into());
        }
        Ok(libre)
    }

    /// Apunta qué carpetas se comparten. Devuelve las nuevas, que hay que decirle a aMule cuando arranque.
    fn apuntar_carpetas(
        &self,
        perfil: &Perfil,
        config: &Path,
        hecho: &mut DeEmule,
    ) -> Result<Vec<PathBuf>> {
        let mut todas = amuled::carpetas_mias(config);
        // La de terminadas de fábrica está dentro de `~/Library`, donde no se deja compartir nada. Esta la hizo
        // aMule para eso.
        let de_terminadas = de_terminadas(&perfil.carpeta);
        let propia = self.carpeta_de_ed2k().and_then(|c| c.canonicalize().ok());
        let mut nuevas = Vec::new();
        for c in &perfil.carpetas {
            if todas.contains(c) || propia.as_ref() == Some(c) {
                continue;
            }
            let no = no_se_comparte(c).filter(|_| de_terminadas.as_ref() != Some(c));
            let raro = c.to_str().is_none_or(|t| t.contains('\n'));
            if let Some(motivo) =
                no.or(raro.then_some("su nombre tiene algo que aMule no entiende"))
            {
                hecho.sin_compartir.push(Descartado {
                    nombre: c.display().to_string(),
                    motivo: motivo.to_owned(),
                });
                continue;
            }
            todas.push(c.clone());
            nuevas.push(c.clone());
        }
        amuled::guardar_carpetas_mias(config, &todas)?;
        Ok(nuevas)
    }

    /// Mira en la lista de aMule que estén todas. La que diga que no tiene no se deja como si bajara; si no contesta,
    /// no se sabe, y no se toca ninguna.
    async fn confirmar(&self, puestas: &[Lista], hecho: &mut DeEmule) {
        let hasta = Instant::now() + PARA_CONFIRMAR;
        let mut faltan: Vec<&Lista> = puestas.iter().collect();
        let mut contesta = false;
        while !faltan.is_empty() {
            let filas = match self.amule_cliente().await {
                Ok(cliente) => cliente.listar().await.ok(),
                Err(_) => None,
            };
            contesta = filas.is_some();
            let filas = filas.unwrap_or_default();
            faltan.retain(|l| !filas.iter().any(|f| f.infohash == l.ficha.infohash));
            // Una que llega entera pasa a terminadas en cuanto se carga.
            if contesta {
                faltan.retain(|l| l.ficha.progreso < 100.0);
            }
            if Instant::now() >= hasta {
                break;
            }
            tokio::time::sleep(ENTRE_PREGUNTAS).await;
        }
        if !contesta {
            hecho.sin_confirmar = faltan.len();
            return;
        }
        for Lista { ficha, datos } in faltan {
            if let Err(e) = self.inner.store.deshacer_alta(&ficha.infohash) {
                undaload_sistema::diario::anotar("eD2k", crate::fallos::causa(&e));
            }
            for mas in [".met", ".met.bak", ""] {
                let _ = std::fs::remove_file(con(datos, mas));
            }
            hecho.anadidas -= 1;
            hecho.fallidas.push(Descartado {
                nombre: ficha.nombre.clone(),
                motivo: "aMule no la ha admitido; en el otro programa sigue como estaba".into(),
            });
        }
    }

    async fn compartir_traidas(&self, config: &Path, carpetas: Vec<PathBuf>, hecho: &mut DeEmule) {
        let mut fuera = Vec::new();
        for c in carpetas {
            let fin = match self.amule_cliente().await {
                Ok(cliente) => cliente.compartir_carpeta(&c, false).await,
                Err(e) => Err(e),
            };
            match fin {
                Ok(()) => hecho.carpetas += 1,
                Err(e) => {
                    hecho.sin_compartir.push(Descartado {
                        nombre: c.display().to_string(),
                        motivo: crate::fallos::causa(&e),
                    });
                    fuera.push(c);
                }
            }
        }
        if !fuera.is_empty() {
            // Lo que se ha dicho que no se comparte, que tampoco se comparta al volver a abrir.
            let mut todas = amuled::carpetas_mias(config);
            todas.retain(|c| !fuera.contains(c));
            if let Err(e) = amuled::guardar_carpetas_mias(config, &todas) {
                undaload_sistema::diario::anotar("eD2k", crate::fallos::causa(&e));
            }
        }
    }

    /// El otro programa, si está abierto y en la red es el mismo que este: los dos a la vez no pueden estar.
    pub(super) fn el_mismo_abierto(&self) -> Option<&'static str> {
        let config = self.config_amule()?;
        emule::el_mismo_abierto(&config).map(emule::Cual::nombre)
    }

    /// Si la persona ha abierto el otro, el de aquí se aparta. Dice si lo ha hecho.
    pub(super) async fn apartarse_del_mismo(&self) -> bool {
        if self.el_mismo_abierto().is_none() {
            return false;
        }
        let _turno = self.inner.ed2k_turno.lock().await;
        self.detener_amule().await;
        self.inner.ed2k_espera.store(true, Ordering::Relaxed);
        true
    }
}

/// La `Incoming` de un perfil, si es una carpeta de verdad y está dentro de él. Un enlace puede llevar a cualquier sitio.
fn de_terminadas(perfil: &Path) -> Option<PathBuf> {
    let suya = perfil.join("Incoming");
    let es_carpeta = suya.symlink_metadata().is_ok_and(|m| m.is_dir());
    let suya = suya.canonicalize().ok().filter(|_| es_carpeta)?;
    suya.starts_with(perfil.canonicalize().ok()?)
        .then_some(suya)
}

/// Borra la carpeta de paso, salga como salga.
struct Barre(PathBuf);

impl Drop for Barre {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn sigue_abierto(perfil: &Perfil) -> String {
    format!(
        "{} está abierto: ciérralo y vuelve a intentarlo. No se ha tocado nada",
        perfil.cual.nombre()
    )
}

/// `001.part` con algo detrás.
fn con(datos: &Path, mas: &str) -> PathBuf {
    PathBuf::from(format!("{}{mas}", datos.display()))
}

fn mismo_disco(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    match (a.metadata(), b.metadata()) {
        (Ok(a), Ok(b)) => a.dev() == b.dev(),
        _ => false,
    }
}

fn ficha_de(d: &emule::AMedias, c: Copiada, carpeta: Option<&Path>) -> Descarga {
    Descarga {
        infohash: d.huella.clone(),
        nombre: d.nombre.clone(),
        motor: EngineKind::Amule,
        estado: if d.parada {
            EstadoDescarga::Pausada
        } else {
            EstadoDescarga::Descargando
        },
        progreso: c.en_disco as f64 * 100.0 / d.tamano.max(1) as f64,
        tamano: Some(d.tamano),
        ruta: carpeta.map(|p| p.to_string_lossy().into_owned()),
    }
}

/// Los archivos que se cambian al traer un perfil.
const CAMBIAN: [&str; 6] = [
    PREFERENCIAS,
    CLAVE,
    CLIENTES,
    CONOCIDOS,
    emule::MARCA,
    amuled::MIAS,
];

/// Copia lo de la app a una carpeta nueva, que se queda: es la única manera de volver a ser quien se era.
fn guardar_lo_de_antes(config: &Path) -> Result<PathBuf> {
    use std::os::unix::fs::DirBuilderExt as _;
    let cuando = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
    let donde = config.join(ANTES).join(cuando.to_string());
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&donde)?;
    for nombre in CAMBIAN {
        let suyo = config.join(nombre);
        if suyo.is_file() {
            crate::restos::clonar(&suyo, &donde.join(nombre))?;
        }
    }
    Ok(donde)
}

/// Repone todo lo que pueda aunque alguno falle, y no escribe lo que no llegó a cambiar: lo que impidió escribirlo
/// tampoco dejaría reponerlo.
fn devolver_lo_de_antes(guardado: &Path, config: &Path) -> Result<()> {
    let mut resultado = Ok(());
    for nombre in CAMBIAN {
        let (de, a) = (guardado.join(nombre), config.join(nombre));
        if let Err(e) = devolver(&de, &a) {
            resultado = Err(e);
        }
    }
    resultado
}

fn devolver(de: &Path, a: &Path) -> Result<()> {
    if de.is_file() {
        let antes = std::fs::read(de)?;
        if std::fs::read(a).ok().as_ref() != Some(&antes) {
            amuled::escribir_privado(a, &antes)?;
        }
    } else if a.exists() {
        std::fs::remove_file(a)?;
    }
    Ok(())
}

/// Junta lo que conocen los dos y, si `perfil` trae la suya, cambia de identidad.
fn juntar_perfiles(perfil: &Perfil, config: &Path, hecho: &mut DeEmule) -> Result<()> {
    type Junta = fn(Option<&[u8]>, &[u8]) -> Option<Vec<u8>>;
    let listas: [(&str, Junta); 2] = [
        (CONOCIDOS, emule::juntar_conocidos),
        (CLIENTES, emule::juntar_clientes),
    ];
    for (nombre, juntar) in listas {
        let Some(suya) = emule::leer_lista(&perfil.carpeta.join(nombre)) else {
            continue;
        };
        // Lo que les deben los demás va con la identidad: sin ella, esas cuentas son de otro.
        if nombre == CLIENTES && !perfil.identidad {
            continue;
        }
        let mia = emule::leer_lista(&config.join(nombre));
        if let Some(junta) = juntar(mia.as_deref(), &suya) {
            amuled::escribir_privado(&config.join(nombre), &junta)?;
            if nombre == CLIENTES {
                hecho.personas = perfil.personas;
            }
        }
    }
    if let Some((numero, clave)) = emule::identidad(&perfil.carpeta) {
        amuled::escribir_privado(&config.join(PREFERENCIAS), &numero)?;
        amuled::escribir_privado(&config.join(CLAVE), &clave)?;
        emule::apuntar_el_mismo(perfil, config)?;
        hecho.identidad = true;
    }
    Ok(())
}

#[cfg(test)]
mod pruebas;
