//! El trabajo de fondo de las carpetas: mirarlas, ofrecerlas por Tor o por torrent, contar quién se lleva
//! qué y bajar las de otros. La interfaz no lo toca: recibe una [`Foto`] cuando algo cambia.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use rune::credentials::Credentials;
use tokio::sync::Notify;
use tokio::sync::broadcast::error::RecvError;
use tokio_util::sync::CancellationToken;
use undaload_compartir::anfitrion::{Anfitrion, Novedades};
use undaload_compartir::catalogo::{self, Catalogo, Memoria, Mirada, Opciones};
use undaload_compartir::cebolla::{Cebolla, Ofrecida, Paso, apodo_al_azar};
use undaload_compartir::filtro::{self, Cuidado, Persona};
use undaload_compartir::invitacion::{self, Invitado, Quien, Secreto, Usos};
use undaload_compartir::lector::Lector;
use undaload_compartir::raiz::Raiz;
use undaload_compartir::visita::{A_MEDIAS, Ajeno, Avance, Encargo, Escaparate, Fallo, Visita};
use undaload_engines::cuarentena::Cuarentena;
use undaload_engines::engine::{EngineKind, EstadoDescarga};
use undaload_engines::fallos::Diciendo as _;
use undaload_engines::fallos::HaFallado as _;
use undaload_engines::fsevents::{self, Vigilante};
use undaload_engines::manager::EngineManager;
use undaload_engines::manager::carpetas::{self as publicas, Publicacion, Publicado};
use undaload_engines::rqbit::RED_POR_ELEGIR;
use undaload_engines::store::carpetas::{Carpeta, Con, Invitacion, Recibida, Red, id_de_descarga};
use undaload_engines::store::{Descarga, Store};
use undaload_sistema::tuneles::{self, Tunel};
use undaload_sources::tor_atado::Donde;

use super::claves::{self, Claves};
use crate::runtime::{Buzon, Evento};

/// Conexiones a la vez al bajar. Cada una va por su circuito: con seis se va entre dos y tres veces más
/// deprisa que con una, y un circuito malo no para lo demás.
const CARRILES: usize = 6;

/// Lo que se espera antes de dar por perdida una carpeta que se estaba dando: moverla y decir dónde está no es a la vez.
const POR_SI_SE_MUEVE: Duration = Duration::from_secs(2);

/// Cada cuánto se cuenta cómo va.
const LATIDO: Duration = Duration::from_secs(1);

/// Lo mismo por fuera: dos fotos con la misma lista no hay que compararlas archivo a archivo.
#[derive(Clone, Debug, Default)]
pub struct Igual<T>(pub Arc<T>);

impl<T> PartialEq for Igual<T> {
    fn eq(&self, otra: &Self) -> bool {
        Arc::ptr_eq(&self.0, &otra.0)
    }
}

/// En qué anda una carpeta que se comparte.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Marcha {
    /// La ha parado la persona.
    Parada,
    /// Mirando qué hay dentro.
    #[default]
    Mirando,
    /// Entrando en la red Tor, de 0 a 100.
    Entrando(u8),
    /// Dentro de Tor, contando dónde está a quien puede saberlo.
    Anunciando,
    EnMarcha,
    /// No queda ninguna invitación que valga: no entra nadie.
    SinInvitados,
    /// Leyéndola para hacer los torrents.
    Preparando(u64, u64),
    /// No hay ninguna VPN puesta.
    SinVpn,
    /// La había y se ha caído.
    VpnCaida(String),
    /// Hay varias: que se diga cuál.
    ElegirVpn(Vec<Tunel>),
    /// La app espera a que se diga por dónde sale todo.
    PorElegir,
    /// No hay nada que pueda salir.
    Vacia,
    /// Ya no está donde estaba.
    NoEsta,
    /// Está en un disco que no está puesto.
    DiscoFuera(String),
    Fallo(String),
}

/// Una carpeta que se comparte, ahora.
#[derive(Clone, Debug, PartialEq)]
pub struct Suya {
    pub ficha: Carpeta,
    pub marcha: Marcha,
    pub salen: usize,
    pub bytes: u64,
    pub con_lugar: usize,
    /// Los nuevos que esperan permiso.
    pub esperan: usize,
    pub mirada: Igual<Mirada>,
    /// Las invitaciones, y cuántas conexiones tiene abiertas cada una.
    pub invitaciones: Vec<(Invitacion, u32)>,
    pub torrents: Vec<Publicado>,
    /// Por dónde sale, si es con cualquiera.
    pub por: Option<String>,
    pub aviso_ed2k: Option<String>,
    /// Bytes por segundo.
    pub sube: u64,
    /// Gente conectada.
    pub gente: usize,
}

/// En qué anda una carpeta de otra persona.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Llegada {
    /// Guardada, sin preguntar nada.
    #[default]
    Quieta,
    Entrando(u8),
    Mirando,
    /// Ya se sabe qué hay.
    Lista,
    Bajando,
    /// Quien la comparte la tiene en pausa.
    EnPausaAlli,
    /// Parada desde aquí, a medias.
    Parada,
    /// Ha llegado todo lo pedido; tantos han cambiado mientras y no están.
    Hecha(usize),
    YaNoVale,
    Fallo(String),
}

/// Una carpeta de otra persona, ahora.
#[derive(Clone, Debug, PartialEq)]
pub struct DeOtro {
    pub ficha: Recibida,
    pub llegada: Llegada,
    pub escaparate: Option<Igual<Escaparate>>,
    pub bytes: u64,
    pub total: u64,
    pub enteros: u64,
    pub cuantos: u64,
    pub baja: u64,
    /// Hay conexión con quien la da.
    pub llega: bool,
}

/// Todo, en un momento dado.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Foto {
    pub suyas: Vec<Suya>,
    pub recibidas: Vec<DeOtro>,
}

/// Los nombres que se enseñan cambiados: con más, nadie los lee.
const MUESTRA_DE_NOMBRES: usize = 40;

/// Lo que se ve de una carpeta antes de compartirla.
#[derive(Clone, Debug, PartialEq)]
pub struct Examen {
    pub ruta: PathBuf,
    /// Cómo se llamará para los demás.
    pub nombre: String,
    pub cuidado: Cuidado,
    pub mirada: Igual<Mirada>,
    pub bytes: u64,
    pub con_lugar: usize,
    /// Nombres de archivo de los que se quita el de la persona.
    pub renombrados: usize,
    /// Los primeros de esos: cómo se llaman aquí y cómo los verán los demás.
    pub cambian: Vec<(String, String)>,
    pub tuneles: Vec<Tunel>,
}

/// Lo que se ha elegido al compartirla.
#[derive(Clone, Debug, PartialEq)]
pub struct Eleccion {
    pub con: Con,
    pub red: Red,
    pub ed2k: bool,
    pub lo_nuevo: bool,
    pub sin_lugar: bool,
}

struct Viva {
    corte: CancellationToken,
    /// Hay algo que volver a mirar.
    revisar: Arc<Notify>,
    marcha: Marcha,
    mirada: Igual<Mirada>,
    salen: usize,
    bytes: u64,
    con_lugar: usize,
    esperan: usize,
    por: Option<String>,
    /// Quien lee la carpeta para todos: es a él a quien se le dice que ha cambiado de sitio.
    lector: Option<Arc<Lector>>,
    anfitrion: Option<Anfitrion>,
    ofrecida: Option<Arc<Ofrecida>>,
    /// Lo dado por torrent que ya consta.
    apuntado: u64,
}

struct Bajada {
    corte: CancellationToken,
    llegada: Llegada,
    escaparate: Option<Igual<Escaparate>>,
    visita: Option<Visita>,
    avance: Arc<Avance>,
    /// Lo que llevaba en el latido anterior.
    antes: u64,
}

impl Default for Bajada {
    fn default() -> Self {
        Self {
            corte: CancellationToken::new(),
            llegada: Llegada::Quieta,
            escaparate: None,
            visita: None,
            avance: Arc::default(),
            antes: 0,
        }
    }
}

/// Lo que hace falta para ponerlo en marcha.
pub(crate) struct Piezas {
    pub motores: Arc<EngineManager>,
    pub llavero: Credentials,
    pub buzon: Buzon,
    pub pulso: Arc<Notify>,
    pub por_repetir: Arc<Mutex<Vec<String>>>,
    pub asa: tokio::runtime::Handle,
    /// La carpeta de datos de la app.
    pub datos: PathBuf,
    pub persona: Persona,
    /// Sin ella no se entra en Tor: las pruebas y las compilaciones de trabajo no salen a la red.
    pub con_tor: bool,
    /// Por dónde sale lo de Undaload: Tor entra por ahí.
    pub donde: Donde,
}

struct Dentro {
    con: Piezas,
    cebolla: Cebolla,
    vivas: Mutex<HashMap<i64, Viva>>,
    bajadas: Mutex<HashMap<i64, Bajada>>,
    ultima: Mutex<Option<Foto>>,
    /// Lo que ha pasado con cada invitación y aún no consta en la base. Quien da la carpeta lo cuenta una sola vez.
    sin_apuntar: Mutex<HashMap<i64, Novedades>>,
    latiendo: AtomicBool,
    /// Los cambios que tocan a la vez la base y el Llavero, de uno en uno.
    cambio: tokio::sync::Mutex<()>,
}

/// El taller de las carpetas. Clonarlo da el mismo.
#[derive(Clone)]
pub(crate) struct Taller {
    yo: Arc<Dentro>,
}

impl std::fmt::Debug for Taller {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Taller")
    }
}

fn cogido<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn frase(e: Box<dyn std::error::Error + Send + Sync>) -> String {
    undaload_engines::fallos::en_frase(e)
}

/// Lo de ahora, sumado a lo que aún no se había podido guardar.
fn juntar(antes: &mut Novedades, n: Novedades) {
    antes.bytes += n.bytes;
    antes.enteros.extend(n.enteros);
    antes.visto = n.visto.or(antes.visto);
    antes.cogida = n.cogida.or(antes.cogida);
}

/// Guarda lo que ha pasado con una invitación. En `n` se queda lo que no se ha podido: dice si no falta nada.
fn apuntar(store: &Store, id: i64, n: &mut Novedades) -> bool {
    if let Some(quien) = n.cogida
        && store.coger_invitacion(id, quien).is_ok()
    {
        n.cogida = None;
    }
    let hay = n.bytes > 0 || n.visto.is_some() || !n.enteros.is_empty();
    if hay
        && store
            .anotar_bajado(id, n.bytes, &n.enteros, n.visto)
            .is_ok()
    {
        n.bytes = 0;
        n.visto = None;
        n.enteros.clear();
        return n.cogida.is_none();
    }
    !hay && n.cogida.is_none()
}

/// Trabajo de disco o del Llavero, fuera de los hilos que atienden la red.
async fn aparte<T: Send + 'static>(que: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tokio::task::spawn_blocking(que).await.diciendo(
        "carpetas",
        t!("Algo ha fallado dentro de Undaload. Vuelve a intentarlo"),
    )
}

impl Taller {
    pub fn nuevo(con: Piezas) -> Self {
        let cebolla = Cebolla::nueva(con.datos.join("carpetas").join("tor"), con.donde.clone());
        Self {
            yo: Arc::new(Dentro {
                con,
                cebolla,
                vivas: Mutex::default(),
                bajadas: Mutex::default(),
                ultima: Mutex::default(),
                sin_apuntar: Mutex::default(),
                latiendo: AtomicBool::new(false),
                cambio: tokio::sync::Mutex::default(),
            }),
        }
    }

    fn store(&self) -> &Store {
        self.yo.con.motores.store()
    }

    /// Al abrir la app: sigue compartiendo lo que se compartía y bajando lo que se bajaba.
    pub fn reanudar(&self) {
        for ficha in self.store().carpetas().unwrap_or_default() {
            if ficha.parada {
                cogido(&self.yo.vivas).remove(&ficha.id);
            } else {
                self.arrancar(ficha.id);
            }
        }
        for r in self.store().recibidas().unwrap_or_default() {
            if r.bajando {
                self.seguir_bajando(r.id);
            }
        }
        self.latir();
    }

    /// Mira una carpeta antes de compartirla. No guarda nada.
    ///
    /// # Errors
    /// Si no está o no se deja leer.
    pub async fn examinar(
        &self,
        ruta: PathBuf,
        corte: CancellationToken,
    ) -> Result<Examen, String> {
        let persona = self.yo.con.persona.clone();
        aparte(move || {
            let raiz =
                Raiz::nueva(&ruta).diciendo("carpetas", t!("No se puede abrir esa carpeta"))?;
            let cuidado = filtro::cuidado(raiz.ruta(), &casa());
            let mirada = if matches!(cuidado, Cuidado::Nunca(_)) {
                Mirada::default()
            } else {
                catalogo::mirar(&raiz, &mut Memoria::default(), &|| !corte.is_cancelled())
                    .diciendo("carpetas", t!("No se puede leer esa carpeta"))?
            };
            let sin_ella = |real: &str| {
                let partes = real.split('/').map(|p| match persona.sin_ella(p) {
                    Some(limpia) => (true, limpia),
                    None => (false, p.to_owned()),
                });
                let (cambia, partes): (Vec<bool>, Vec<String>) = partes.unzip();
                cambia.contains(&true).then(|| partes.join("/"))
            };
            let mut renombrados = 0;
            let mut cambian = Vec::new();
            for v in &mirada.salen {
                let Some(fuera) = sin_ella(&v.real) else {
                    continue;
                };
                renombrados += 1;
                if cambian.len() < MUESTRA_DE_NOMBRES {
                    cambian.push((v.real.clone(), fuera));
                }
            }
            Ok(Examen {
                nombre: catalogo::nombre_de_carpeta(raiz.ruta(), &persona),
                ruta: raiz.ruta().to_path_buf(),
                cuidado,
                bytes: mirada.salen.iter().map(|v| v.huella.tamano).sum(),
                con_lugar: mirada.salen.iter().filter(|v| v.con_lugar).count(),
                renombrados,
                cambian,
                mirada: Igual(Arc::new(mirada)),
                tuneles: tuneles::hay().unwrap_or_default(),
            })
        })
        .await?
    }

    /// Empieza a compartir una carpeta. En privado, ya con una invitación: da su enlace.
    ///
    /// # Errors
    /// Si no se pueden guardar sus claves o la carpeta: entonces no se comparte nada.
    pub async fn compartir(
        &self,
        examen: &Examen,
        elegido: Eleccion,
    ) -> Result<(i64, Option<(i64, String)>), String> {
        let _turno = self.yo.cambio.lock().await;
        let ya = self.store().carpetas().map_err(frase)?;
        let dentro = |a: &Path, b: &Path| a.starts_with(b) || b.starts_with(a);
        let carpetas = ya.iter().filter(|c| c.solo.is_none());
        if let Some(otra) = { carpetas }.find(|c| dentro(&c.ruta, &examen.ruta)) {
            return Err(if otra.ruta == examen.ruta {
                t!("Esa carpeta ya se comparte").to_owned()
            } else {
                tf!("Se cruza con «{}», que ya se comparte", otra.nombre)
            });
        }
        let id = self.store().numero_de_carpeta().map_err(frase)?;
        let mut claves = Claves::nuevas();
        let primera = if elegido.con == Con::Invitados {
            let i = self.store().numero_de_invitacion().map_err(frase)?;
            claves.semillas.insert(i, Secreto::al_azar());
            Some(i)
        } else {
            None
        };
        let ficha = Carpeta {
            id,
            ruta: examen.ruta.clone(),
            solo: None,
            nombre: examen.nombre.clone(),
            con: elegido.con,
            red: elegido.red,
            ed2k: elegido.ed2k,
            lo_nuevo: elegido.lo_nuevo,
            sin_lugar: elegido.sin_lugar,
            parada: false,
            apodo: apodo_al_azar(),
            creada: invitacion::ahora().cast_signed(),
            dado: 0,
        };
        let enlace = primera.and_then(|i| Some((i, claves.invitacion(i)?.enlace())));
        let (llavero, mirada) = (self.yo.con.llavero.clone(), Arc::clone(&examen.mirada.0));
        let store = self.store().clone();
        aparte(move || {
            claves::guardar(&llavero, id, &claves)?;
            let guardado = (|| -> undaload_engines::Result<()> {
                if !ficha.lo_nuevo {
                    store.dejar_salir(id, mirada.salen.iter().map(|v| v.real.as_str()))?;
                }
                if let Some(i) = primera {
                    store.invitar(i, id, "", None, Usos::Muchos)?;
                }
                store.guardar_carpeta(&ficha)
            })();
            guardado.map_err(|e| {
                let _ = store.olvidar_carpeta(id).ha_fallado("carpetas");
                let _ = claves::borrar(&llavero, id);
                frase(e)
            })
        })
        .await??;
        self.arrancar(id);
        Ok((id, enlace))
    }

    /// Un archivo para una persona, por Tor: se lo lleva una vez, el primero que use el enlace, y caduca. De su
    /// carpeta no sale nada más. Da la carpeta, la invitación y su enlace.
    ///
    /// # Errors
    /// Si no es un archivo que pueda salir o no se puede guardar: entonces no se comparte nada.
    pub async fn mandar(
        &self,
        ruta: PathBuf,
        para: String,
        caduca: Option<u64>,
    ) -> Result<(i64, i64, String), String> {
        let _turno = self.yo.cambio.lock().await;
        let persona = self.yo.con.persona.clone();
        let (carpeta, solo) = aparte(move || uno_que_puede_salir(&ruta)).await??;
        let id = self.store().numero_de_carpeta().map_err(frase)?;
        let invitacion = self.store().numero_de_invitacion().map_err(frase)?;
        let mut claves = Claves::nuevas();
        claves.semillas.insert(invitacion, Secreto::al_azar());
        let enlace = claves
            .invitacion(invitacion)
            .ok_or(t!("No se ha podido crear"))?
            .enlace();
        let ficha = Carpeta {
            id,
            ruta: carpeta,
            nombre: persona.sin_ella(&solo).unwrap_or_else(|| solo.clone()),
            solo: Some(solo),
            con: Con::Invitados,
            red: Red::LaVpn,
            ed2k: false,
            lo_nuevo: true,
            sin_lugar: true,
            parada: false,
            apodo: apodo_al_azar(),
            creada: invitacion::ahora().cast_signed(),
            dado: 0,
        };
        let (llavero, store) = (self.yo.con.llavero.clone(), self.store().clone());
        aparte(move || {
            claves::guardar(&llavero, id, &claves)?;
            store
                .invitar(invitacion, id, &para, caduca, Usos::Uno(None))
                .and_then(|()| store.guardar_carpeta(&ficha))
                .map_err(|e| {
                    let _ = store.olvidar_carpeta(id).ha_fallado("carpetas");
                    let _ = claves::borrar(&llavero, id);
                    frase(e)
                })
        })
        .await??;
        self.arrancar(id);
        Ok((id, invitacion, enlace))
    }

    /// Otra invitación para una carpeta. Da su enlace.
    ///
    /// # Errors
    /// Si no se puede guardar.
    pub async fn invitar(
        &self,
        carpeta: i64,
        para: String,
        caduca: Option<u64>,
        usos: Usos,
    ) -> Result<(i64, String), String> {
        let _turno = self.yo.cambio.lock().await;
        let (llavero, store) = (self.yo.con.llavero.clone(), self.store().clone());
        let nueva = aparte(move || -> Result<_, String> {
            let mut claves = claves::leer(&llavero, carpeta)?;
            let id = store.numero_de_invitacion().map_err(frase)?;
            claves.semillas.insert(id, Secreto::al_azar());
            claves::guardar(&llavero, carpeta, &claves)?;
            store
                .invitar(id, carpeta, &para, caduca, usos)
                .map_err(frase)?;
            let enlace = claves
                .invitacion(id)
                .ok_or(t!("No se ha podido crear"))?
                .enlace();
            Ok((id, enlace))
        })
        .await??;
        self.revisar(carpeta);
        Ok(nueva)
    }

    /// El enlace de una invitación que ya se hizo, para volver a enseñarlo.
    ///
    /// # Errors
    /// Si el Llavero no lo da.
    pub async fn enlace(&self, carpeta: i64, invitacion: i64) -> Result<String, String> {
        let llavero = self.yo.con.llavero.clone();
        aparte(move || {
            claves::leer(&llavero, carpeta)?
                .invitacion(invitacion)
                .map(|i| i.enlace())
                .ok_or_else(|| t!("Esa invitación ya no existe").to_owned())
        })
        .await?
    }

    /// Retira una invitación: se corta en el acto y su clave se borra.
    ///
    /// # Errors
    /// Si no se puede apuntar. Aun así, mientras la app siga abierta ya no vale.
    pub async fn retirar(&self, carpeta: i64, invitacion: i64) -> Result<(), String> {
        if let Some(anfitrion) = cogido(&self.yo.vivas)
            .get(&carpeta)
            .and_then(|v| v.anfitrion.clone())
        {
            anfitrion.retirar(invitacion);
        }
        let _turno = self.yo.cambio.lock().await;
        let (llavero, store) = (self.yo.con.llavero.clone(), self.store().clone());
        let fin = aparte(move || -> Result<(), String> {
            store.retirar_invitacion(invitacion).map_err(frase)?;
            let mut claves = claves::leer(&llavero, carpeta)?;
            claves.semillas.remove(&invitacion);
            claves::guardar(&llavero, carpeta, &claves)
        })
        .await?;
        self.revisar(carpeta);
        fin
    }

    /// Cambia algo de una carpeta y lo aplica.
    ///
    /// # Errors
    /// Si no se puede guardar.
    pub async fn cambiar(
        &self,
        id: i64,
        cambio: impl FnOnce(&mut Carpeta) + Send,
    ) -> Result<(), String> {
        let _turno = self.yo.cambio.lock().await;
        let mut ficha = self.ficha(id).ok_or(t!("Esa carpeta ya no se comparte"))?;
        let antes = ficha.clone();
        cambio(&mut ficha);
        if antes.lo_nuevo && !ficha.lo_nuevo {
            // Desde ahora solo sale lo que ya salía.
            self.dejar_salir_lo_de_ahora(id)?;
        }
        self.store().guardar_carpeta(&ficha).map_err(frase)?;
        if ficha.parada {
            self.detener(id).await;
        } else if antes.parada {
            self.arrancar(id);
        } else {
            self.revisar(id);
        }
        self.latir();
        Ok(())
    }

    /// Deja salir los nuevos que esperaban.
    ///
    /// # Errors
    /// Si no se puede guardar.
    pub fn dejar_salir_lo_de_ahora(&self, id: i64) -> Result<(), String> {
        let mirada = cogido(&self.yo.vivas).get(&id).map(|v| v.mirada.clone());
        if let Some(mirada) = mirada {
            self.store()
                .dejar_salir(id, mirada.0.salen.iter().map(|v| v.real.as_str()))
                .map_err(frase)?;
        }
        self.revisar(id);
        Ok(())
    }

    /// Para todas, o las pone en marcha.
    pub async fn parar_todas(&self, paradas: bool) -> Result<(), String> {
        for ficha in self.store().carpetas().map_err(frase)? {
            if ficha.parada != paradas {
                self.cambiar(ficha.id, |c| c.parada = paradas).await?;
            }
        }
        Ok(())
    }

    /// Deja de compartir una carpeta y olvida todo lo suyo: claves, invitaciones, torrents y quién se llevó
    /// qué. La carpeta de la persona no se toca.
    ///
    /// # Errors
    /// Si no se puede borrar algo: ya no se comparte, pero sigue en la lista para volver a intentarlo.
    pub async fn quitar(&self, id: i64) -> Result<(), String> {
        let _turno = self.yo.cambio.lock().await;
        let ficha = self.ficha(id);
        self.detener(id).await;
        self.yo.con.motores.olvidar_publica(id);
        let (llavero, store, cebolla) = (
            self.yo.con.llavero.clone(),
            self.store().clone(),
            self.yo.cebolla.clone(),
        );
        let fin = aparte(move || -> Result<(), String> {
            // Las claves, lo primero: si algo falla después, ya no se puede entrar.
            claves::borrar(&llavero, id)?;
            if let Some(mut ficha) = ficha
                && cebolla.olvidar(&ficha.apodo).is_err()
            {
                // Parada: sin claves no puede volver a compartirse.
                ficha.parada = true;
                store.guardar_carpeta(&ficha).map_err(frase)?;
                return Err(tf!(
                    "«{}» ya no se comparte, pero no se han podido borrar sus restos de Tor de este Mac. \
                     Vuelve a quitarla",
                    ficha.nombre
                ));
            }
            store.olvidar_carpeta(id).map_err(frase)
        })
        .await?;
        self.latir();
        fin
    }

    fn ficha(&self, id: i64) -> Option<Carpeta> {
        let todas = self.store().carpetas().ok()?;
        todas.into_iter().find(|c| c.id == id)
    }

    /// Algo ha cambiado: que se vuelva a mirar ya.
    pub fn revisar(&self, id: i64) {
        if let Some(viva) = cogido(&self.yo.vivas).get(&id) {
            viva.revisar.notify_one();
        }
        self.latir();
    }

    /// Ha cambiado la red o la VPN: que se miren todas.
    pub fn revisar_todas(&self) {
        for viva in cogido(&self.yo.vivas).values() {
            viva.revisar.notify_one();
        }
    }

    fn arrancar(&self, id: i64) {
        let (corte, revisar) = (CancellationToken::new(), Arc::new(Notify::new()));
        let viva = Viva {
            corte: corte.clone(),
            revisar: Arc::clone(&revisar),
            marcha: Marcha::Mirando,
            mirada: Igual::default(),
            salen: 0,
            bytes: 0,
            con_lugar: 0,
            esperan: 0,
            por: None,
            lector: None,
            anfitrion: None,
            ofrecida: None,
            apuntado: 0,
        };
        if let Some(antes) = cogido(&self.yo.vivas).insert(id, viva) {
            soltar(&antes);
        }
        let yo = self.clone();
        self.yo.con.asa.spawn(async move {
            let cuidando = yo.cuidar(id, &revisar);
            tokio::select! {
                () = corte.cancelled() => {}
                () = cuidando => {}
            }
        });
        self.latir();
    }

    async fn detener(&self, id: i64) {
        if let Some(viva) = cogido(&self.yo.vivas).remove(&id) {
            soltar(&viva);
        }
        self.yo.con.motores.despublicar(id).await;
        self.apagar_tor_si_sobra().await;
    }

    /// Sin nada que ofrecer ni que bajar, seguir dentro de Tor solo gasta.
    async fn apagar_tor_si_sobra(&self) {
        let ofrecen = cogido(&self.yo.vivas)
            .values()
            .any(|v| v.ofrecida.is_some());
        let bajan = cogido(&self.yo.bajadas)
            .values()
            .any(|b| b.visita.is_some() && b.llegada != Llegada::Quieta);
        if !ofrecen && !bajan {
            self.yo.cebolla.apagar().await;
        }
    }

    fn en_viva(&self, id: i64, hacer: impl FnOnce(&mut Viva)) {
        if let Some(viva) = cogido(&self.yo.vivas).get_mut(&id) {
            hacer(viva);
        }
    }

    fn marcar(&self, id: i64, marcha: Marcha) {
        self.en_viva(id, |v| v.marcha = marcha);
    }

    /// Lleva una carpeta mientras se comparta: la mira, la ofrece y vuelve a mirarla cuando cambia.
    async fn cuidar(&self, id: i64, revisar: &Arc<Notify>) {
        tokio::select! {
            () = self.seguirla(id, revisar) => {}
            () = self.mirarla(id, revisar) => {}
        }
    }

    /// Si la app la lleva a otro sitio, lo sabe en el acto quien la está leyendo: la vuelta puede estar a mitad de hacer
    /// un torrent de muchos gigas.
    async fn seguirla(&self, id: i64, revisar: &Notify) {
        let mut mudanzas = self.store().mudanzas();
        let mut estaba = self.ficha(id).map(|f| (f.ruta, f.solo));
        while !matches!(mudanzas.recv().await, Err(RecvError::Closed)) {
            // Con mil archivos movidos a la vez basta con mirarlo una.
            while mudanzas.try_recv().is_ok() {}
            let Some(ficha) = self.ficha(id) else {
                continue;
            };
            let esta = Some((ficha.ruta.clone(), ficha.solo.clone()));
            if esta == estaba {
                continue;
            }
            estaba = esta;
            if no_puede_salir(&ficha).is_none() {
                let ruta = ficha.ruta.clone();
                if let Ok(Ok(raiz)) = aparte(move || Raiz::nueva(&ruta)).await
                    && raiz.ruta() == ficha.ruta
                    && let Some(viva) = cogido(&self.yo.vivas).get(&id)
                    && let Some(lector) = &viva.lector
                {
                    lector.mudar(raiz);
                }
            }
            revisar.notify_one();
        }
    }

    async fn mirarla(&self, id: i64, revisar: &Arc<Notify>) {
        let mut obra = Obra::default();
        loop {
            let antes = tokio::time::Instant::now();
            let espera = match self.vuelta(id, &mut obra, revisar).await {
                Ok(espera) => espera,
                Err(marcha) => {
                    self.marcar(id, marcha);
                    Duration::from_secs(4)
                }
            };
            // Una carpeta enorme en la que se escribe sin parar no puede tener ocupado un núcleo.
            let respiro =
                (antes.elapsed() * 5).clamp(Duration::from_millis(300), Duration::from_secs(60));
            tokio::select! {
                () = async { revisar.notified().await; tokio::time::sleep(respiro).await } => {}
                () = tokio::time::sleep(espera.max(respiro)) => {}
            }
        }
    }

    /// Dónde está ahora la carpeta. Nada, si no está pero la app está moviendo algo: puede ser ella, y al acabar lo dirá.
    async fn donde_esta(
        &self,
        id: i64,
        obra: &mut Obra,
    ) -> Result<Option<(Carpeta, Raiz)>, Marcha> {
        let desde = Instant::now();
        loop {
            let ficha = self.ficha(id).ok_or(Marcha::NoEsta)?;
            if let Some(disco) = undaload_engines::salud::volumen_ausente(&ficha.ruta) {
                self.callar(id, obra).await;
                return Err(Marcha::DiscoFuera(disco));
            }
            if let Some(motivo) = no_puede_salir(&ficha) {
                self.callar(id, obra).await;
                return Err(Marcha::Fallo(tf!(
                    "Donde está ahora no se comparte: {}",
                    crate::formato::minuscula(motivo)
                )));
            }
            let suya = ficha.clone();
            let raiz = aparte(move || {
                let raiz = Raiz::nueva(&suya.ruta).ok()?;
                let esta = |solo: &String| suya.ruta.join(solo).symlink_metadata().is_ok();
                // Si en su sitio hay un enlace a otra, no es ella.
                (raiz.ruta() == suya.ruta && suya.solo.as_ref().is_none_or(esta)).then_some(raiz)
            })
            .await
            .map_err(Marcha::Fallo)?;
            if let Some(raiz) = raiz {
                return Ok(Some((ficha, raiz)));
            }
            let se_da = obra.publicado.is_some()
                || cogido(&self.yo.vivas)
                    .get(&id)
                    .is_some_and(|v| v.anfitrion.is_some());
            if se_da && self.yo.con.motores.se_esta_mudando_algo() {
                return Ok(None);
            }
            if !se_da || desde.elapsed() >= POR_SI_SE_MUEVE {
                self.callar(id, obra).await;
                return Err(Marcha::NoEsta);
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    /// Quien la lee, siempre el mismo: lo tienen también los torrents que ya se estaban dando.
    fn lector(&self, id: i64, raiz: Raiz) -> Arc<Lector> {
        let mut vivas = cogido(&self.yo.vivas);
        let Some(viva) = vivas.get_mut(&id) else {
            return Arc::new(Lector::nuevo(raiz));
        };
        let lector = viva
            .lector
            .get_or_insert_with(|| Arc::new(Lector::nuevo(raiz.clone())));
        lector.mudar(raiz);
        Arc::clone(lector)
    }

    async fn vuelta(
        &self,
        id: i64,
        obra: &mut Obra,
        revisar: &Arc<Notify>,
    ) -> Result<Duration, Marcha> {
        let fallo = |e: String| Marcha::Fallo(e);
        let Some((ficha, raiz)) = self.donde_esta(id, obra).await? else {
            return Ok(Duration::ZERO);
        };
        let lector = self.lector(id, raiz.clone());
        if obra.ruta.as_ref() != Some(&ficha.ruta) {
            // El de antes vigila donde estaba.
            obra.vigilante = None;
            let se_ha_movido = obra.ruta.replace(ficha.ruta.clone()).is_some();
            if let Some(catalogo) = obra.catalogo.as_mut().filter(|_| se_ha_movido) {
                catalogo.mudar();
            }
        }
        // De un archivo suelto no se vigila su carpeta: puede ser Descargas entera.
        if obra.vigilante.is_none() && ficha.solo.is_none() {
            let avisar = Arc::clone(revisar);
            obra.vigilante = fsevents::vigilar(
                std::slice::from_ref(&ficha.ruta),
                fsevents::ahora(),
                move |_| avisar.notify_one(),
            )
            .ok();
        }
        // Mirar, y poner al día lo que sale.
        let mut memoria = std::mem::take(&mut obra.memoria);
        let (en, solo) = (raiz.clone(), ficha.solo.clone());
        let (mirada, memoria) = aparte(move || {
            let mirada = match &solo {
                Some(solo) => catalogo::mirar_uno(&en, solo, &mut memoria),
                None => catalogo::mirar(&en, &mut memoria, &|| true),
            };
            (mirada, memoria)
        })
        .await
        .map_err(fallo)?;
        obra.memoria = memoria;
        let la_misma = |f: Carpeta| (f.ruta, f.solo) == (ficha.ruta.clone(), ficha.solo.clone());
        let a_medias = || {
            self.yo.con.motores.se_esta_mudando_algo()
                && obra
                    .catalogo
                    .as_ref()
                    .is_some_and(|c| le_falta_algo(c, &mirada))
        };
        if !raiz.esta() || !self.ficha(id).is_some_and(la_misma) || a_medias() {
            // Se ha movido mientras se miraba: con lo visto parecería que se ha borrado.
            return Ok(Duration::ZERO);
        }
        let mirada = mirada.map_err(|_| Marcha::NoEsta)?;
        if ficha.solo.is_some() && mirada.salen.is_empty() {
            self.callar(id, obra).await;
            return Err(Marcha::NoEsta);
        }
        if obra.claves.is_none() {
            let llavero = self.yo.con.llavero.clone();
            let leidas = aparte(move || claves::leer(&llavero, id))
                .await
                .map_err(fallo)?;
            obra.claves = Some(leidas.map_err(fallo)?.sal.0);
        }
        let sal = obra.claves.unwrap_or_default();
        let catalogo = obra.catalogo.get_or_insert_with(|| Catalogo::nuevo(sal));
        let admitidos: Option<BTreeSet<String>> = if ficha.lo_nuevo {
            None
        } else {
            Some(self.store().admitido(id).map_err(|e| fallo(frase(e)))?)
        };
        let opciones = Opciones {
            sin_lugar: ficha.sin_lugar,
            persona: self.yo.con.persona.clone(),
        };
        catalogo.poner(&mirada, &opciones, admitidos.as_ref());
        let esperan = admitidos.map_or(0, |a| catalogo::en_espera(&mirada, &a).len());
        let catalogo = catalogo.clone();
        self.en_viva(id, |v| {
            v.salen = catalogo.cuantas();
            v.bytes = catalogo.bytes();
            v.con_lugar = catalogo.piezas().values().filter(|p| p.con_lugar).count();
            v.esperan = esperan;
            if *v.mirada.0 != mirada {
                v.mirada = Igual(Arc::new(mirada));
            }
        });
        if ficha.con == Con::Invitados {
            self.yo.con.motores.despublicar(id).await;
            obra.publicado = None;
            self.en_privado(id, &ficha, lector, catalogo, obra).await
        } else {
            self.cerrar_privada(id);
            obra.invitados.clear();
            self.con_cualquiera(id, &ficha, lector, catalogo, obra)
                .await
        }
    }

    /// Deja de dar, sin olvidar nada: cuando vuelva la carpeta, sigue.
    async fn callar(&self, id: i64, obra: &mut Obra) {
        self.cerrar_privada(id);
        self.yo.con.motores.despublicar(id).await;
        obra.publicado = None;
        obra.vigilante = None;
    }

    fn cerrar_privada(&self, id: i64) {
        self.en_viva(id, |v| {
            // Antes que el anfitrión: a quien llegue entre una cosa y otra le diría que su invitación no vale.
            if let Some(ofrecida) = v.ofrecida.take() {
                ofrecida.cerrar();
            }
            if let Some(anfitrion) = v.anfitrion.take() {
                anfitrion.cerrar();
            }
        });
    }

    async fn en_privado(
        &self,
        id: i64,
        ficha: &Carpeta,
        lector: Arc<Lector>,
        catalogo: Catalogo,
        obra: &mut Obra,
    ) -> Result<Duration, Marcha> {
        let fallo = |e: String| Marcha::Fallo(e);
        let vacia = catalogo.cuantas() == 0;
        let puesto = cogido(&self.yo.vivas)
            .get(&id)
            .and_then(|v| v.anfitrion.clone());
        let anfitrion = match puesto {
            Some(a) => {
                a.poner_catalogo(catalogo);
                a.llamar(&ficha.nombre);
                a
            }
            None => {
                obra.invitados.clear();
                let a = Anfitrion::con(
                    lector,
                    ficha.nombre.clone(),
                    catalogo,
                    self.yo.con.motores.ritmo_de_subida(),
                );
                self.en_viva(id, |v| v.anfitrion = Some(a.clone()));
                a
            }
        };
        // Quién puede entrar ahora: lo que dice la base, con la clave que guarda el Llavero.
        let (llavero, store) = (self.yo.con.llavero.clone(), self.store().clone());
        let (claves, constan) = aparte(move || {
            (
                claves::leer(&llavero, id),
                store.invitaciones().map_err(frase),
            )
        })
        .await
        .map_err(fallo)?;
        let (claves, constan) = (claves.map_err(fallo)?, constan.map_err(fallo)?);
        let vigentes: Vec<Invitado> = constan
            .into_iter()
            .filter(|i| i.carpeta == id && i.retirada.is_none())
            .filter_map(|i| {
                Some(Invitado {
                    id: i.id,
                    usos: i.usos,
                    caduca: i.caduca,
                    semilla: claves.semillas.get(&i.id)?.clone(),
                    llevaba: i.bytes,
                })
            })
            .filter(Invitado::vigente)
            .collect();
        let ahora: BTreeSet<i64> = vigentes.iter().map(|i| i.id).collect();
        for fuera in obra.invitados.difference(&ahora) {
            anfitrion.retirar(*fuera);
        }
        for nuevo in vigentes.iter().filter(|i| !obra.invitados.contains(&i.id)) {
            anfitrion.invitar(nuevo.clone());
        }
        let han_cambiado = obra.invitados != ahora;
        obra.invitados = ahora;

        let ofrecida = cogido(&self.yo.vivas)
            .get(&id)
            .and_then(|v| v.ofrecida.clone());
        if !vigentes.is_empty() {
            obra.sin_nadie = None;
        } else if ofrecida.is_some()
            && obra.sin_nadie.get_or_insert_with(Instant::now).elapsed() < DESPEDIDA
        {
            return Err(Marcha::SinInvitados);
        }
        if vigentes.is_empty() {
            self.en_viva(id, |v| {
                if let Some(o) = v.ofrecida.take() {
                    o.cerrar();
                }
            });
            return Err(Marcha::SinInvitados);
        }
        match ofrecida {
            Some(o) if han_cambiado => {
                // Si Tor no lo acepta siguen encontrándola los de antes, pero el anfitrión no les abre.
                let _ = o.invitados(&vigentes);
            }
            Some(_) => {}
            None if !self.yo.con.con_tor => {
                #[cfg(test)]
                crate::recorridos::compartir::ofrecer(
                    undaload_compartir::cebolla::publica(&claves.servicio),
                    anfitrion,
                );
                self.marcar(id, Marcha::Anunciando);
                return Ok(Duration::from_secs(60));
            }
            None => {
                self.marcar(id, Marcha::Anunciando);
                let ofrecida = self
                    .yo
                    .cebolla
                    .ofrecer(&ficha.apodo, &claves.servicio, &vigentes, anfitrion)
                    .await
                    .map_err(|e| {
                        undaload_sistema::diario::anotar("carpetas", e.kind());
                        Marcha::Fallo(
                            t!("No se ha podido entrar en la red Tor. Se vuelve a intentar").into(),
                        )
                    })?;
                self.en_viva(id, |v| v.ofrecida = Some(Arc::new(ofrecida)));
            }
        }
        self.marcar(
            id,
            if vacia {
                Marcha::Vacia
            } else {
                Marcha::EnMarcha
            },
        );
        let caduca = vigentes.iter().filter_map(|i| i.caduca).min();
        let falta = caduca.map_or(60, |c| c.saturating_sub(invitacion::ahora()) + 1);
        Ok(Duration::from_secs(falta.clamp(1, 60)))
    }

    async fn con_cualquiera(
        &self,
        id: i64,
        ficha: &Carpeta,
        lector: Arc<Lector>,
        catalogo: Catalogo,
        obra: &mut Obra,
    ) -> Result<Duration, Marcha> {
        let motores = &self.yo.con.motores;
        let salida = self.salida(ficha).await;
        let (salida, quien) = match salida {
            Ok(salida) => salida,
            Err(marcha) => {
                let caida = cogido(&self.yo.vivas).get(&id).and_then(|v| v.por.clone());
                motores.despublicar(id).await;
                obra.publicado = None;
                return Err(match (marcha, caida) {
                    (Marcha::SinVpn, Some(cual)) => Marcha::VpnCaida(cual),
                    (otra, _) => otra,
                });
            }
        };
        if catalogo.bytes() == 0 {
            motores.despublicar(id).await;
            obra.publicado = None;
            return Err(Marcha::Vacia);
        }
        let por = match &salida {
            publicas::Salida::Vpn(cual) => Some(cual.clone()),
            publicas::Salida::Normal => None,
        };
        self.en_viva(id, |v| v.por = por);
        let sello = Sello {
            version: catalogo.version(),
            salida: salida.clone(),
            quien,
            nombre: ficha.nombre.clone(),
            ed2k: ficha.ed2k,
        };
        if obra.publicado.as_ref() != Some(&sello) {
            self.marcar(id, Marcha::Preparando(0, catalogo.bytes()));
            obra.publicado = Some(sello);
            motores
                .publicar(Publicacion {
                    carpeta: id,
                    nombre: ficha.nombre.clone(),
                    salida,
                    en_ed2k: ficha.ed2k,
                    catalogo,
                    lector,
                })
                .await;
        }
        self.marcar(id, Marcha::EnMarcha);
        Ok(Duration::from_secs(5))
    }

    /// Por dónde sale una carpeta pública. Por la conexión normal, solo si se ha dicho.
    async fn salida(&self, ficha: &Carpeta) -> Result<(publicas::Salida, Option<String>), Marcha> {
        if let Some(de_todo) = self.yo.con.motores.interfaz_vpn() {
            return if de_todo == RED_POR_ELEGIR {
                Err(Marcha::PorElegir)
            } else if undaload_sources::net::proxy::lo_es(&de_todo) {
                Err(Marcha::Fallo(publicas::SIN_ENTRADA.to_owned()))
            } else {
                Ok((publicas::Salida::Vpn(de_todo), None))
            };
        }
        match &ficha.red {
            Red::Normal => Ok((publicas::Salida::Normal, None)),
            red => {
                let hay = aparte(tuneles::hay).await.map_err(Marcha::Fallo)?;
                let suya = por_cual(red, hay.unwrap_or_default())?;
                let quien = sena_de(&suya);
                Ok((publicas::Salida::Vpn(suya.interfaz), Some(quien)))
            }
        }
    }

    /// Vuelve a contarlo todo aunque sea igual que la última vez: la pantalla adelantó algo que no ha podido ser.
    pub fn repetir(&self) {
        *cogido(&self.yo.ultima) = None;
        self.latir();
    }

    /// Cuenta cómo va mientras haya algo que contar.
    fn latir(&self) {
        if self.yo.latiendo.swap(true, Ordering::AcqRel) {
            return;
        }
        let yo = self.clone();
        self.yo.con.asa.spawn(async move {
            loop {
                let otro = yo.clone();
                let sigue = aparte(move || otro.contar()).await.unwrap_or(true);
                if !sigue {
                    break;
                }
                tokio::time::sleep(LATIDO).await;
            }
            yo.yo.latiendo.store(false, Ordering::Release);
            // Algo pudo empezar justo al acabar.
            if yo.hay_movimiento() {
                yo.latir();
            }
        });
    }

    fn hay_movimiento(&self) -> bool {
        !cogido(&self.yo.vivas).is_empty()
            || cogido(&self.yo.bajadas).values().any(|b| {
                matches!(
                    b.llegada,
                    Llegada::Bajando | Llegada::Mirando | Llegada::EnPausaAlli
                )
            })
    }

    /// Hace la foto y la envía si es otra. Dice si hay que hacer más.
    fn contar(&self) -> bool {
        let sigue = self.hay_movimiento();
        let foto = self.foto();
        let bajan = foto.recibidas.iter().any(|r| r.llegada == Llegada::Bajando);
        let dan = cogido(&self.yo.vivas)
            .values()
            .any(|v| v.ofrecida.is_some());
        self.yo.con.motores.con_privadas(bajan || dan);
        let mut ultima = cogido(&self.yo.ultima);
        if ultima.as_ref() != Some(&foto) {
            *ultima = Some(foto.clone());
            self.yo.con.buzon.enviar(Evento::Carpetas(Box::new(foto)));
        }
        sigue
    }

    fn foto(&self) -> Foto {
        let paso = self.yo.cebolla.paso().borrow().clone();
        let publicadas: HashMap<i64, publicas::EstadoPublica> = self
            .yo
            .con
            .motores
            .publicadas()
            .into_iter()
            .map(|p| (p.carpeta, p))
            .collect();
        let mut dentro: HashMap<i64, (u32, u64)> = HashMap::new();
        let anfitriones: Vec<(i64, Anfitrion)> = cogido(&self.yo.vivas)
            .iter()
            .filter_map(|(id, v)| Some((*id, v.anfitrion.clone()?)))
            .collect();
        for (carpeta, anfitrion) in anfitriones {
            for (id, n) in anfitrion.novedades() {
                dentro.insert(id, (n.dentro, n.bytes));
                if n.gastada && self.store().entregar_invitacion(id).is_ok() {
                    // Su clave sobra ya: se borra como al retirarla.
                    let yo = self.clone();
                    self.yo.con.asa.spawn(async move {
                        let _ = yo.retirar(carpeta, id).await;
                    });
                }
                juntar(cogido(&self.yo.sin_apuntar).entry(id).or_default(), n);
            }
        }
        // Lo que no se pueda guardar espera a la vuelta siguiente: sin constar quién cogió una de un solo uso, al abrir
        // otra vez la podría coger cualquiera.
        cogido(&self.yo.sin_apuntar).retain(|id, n| !apuntar(self.store(), *id, n));
        for (id, publica) in &publicadas {
            let nuevo = {
                let vivas = cogido(&self.yo.vivas);
                let Some(viva) = vivas.get(id) else {
                    continue;
                };
                publica.dado.saturating_sub(viva.apuntado)
            };
            if nuevo > 0
                && self.store().sumar_dado(*id, nuevo).is_ok()
                && let Some(viva) = cogido(&self.yo.vivas).get_mut(id)
            {
                viva.apuntado = publica.dado;
            }
        }
        let invitaciones = self.store().invitaciones().unwrap_or_default();
        let suyas = self
            .store()
            .carpetas()
            .unwrap_or_default()
            .into_iter()
            .map(|ficha| {
                let suyas: Vec<(Invitacion, u32)> = invitaciones
                    .iter()
                    .filter(|i| i.carpeta == ficha.id)
                    .map(|i| (i.clone(), dentro.get(&i.id).map_or(0, |d| d.0)))
                    .collect();
                let vivas = cogido(&self.yo.vivas);
                let viva = vivas.get(&ficha.id);
                let publica = publicadas.get(&ficha.id);
                Suya {
                    marcha: marcha_de(viva, publica, &paso),
                    salen: viva.map_or(0, |v| v.salen),
                    bytes: viva.map_or(0, |v| v.bytes),
                    con_lugar: viva.map_or(0, |v| v.con_lugar),
                    esperan: viva.map_or(0, |v| v.esperan),
                    mirada: viva.map(|v| v.mirada.clone()).unwrap_or_default(),
                    por: viva.and_then(|v| v.por.clone()),
                    torrents: publica.map(|p| p.torrents.clone()).unwrap_or_default(),
                    aviso_ed2k: publica.and_then(|p| p.aviso_ed2k.clone()),
                    sube: publica.map_or(0, |p| p.sube)
                        + suyas
                            .iter()
                            .filter_map(|(i, _)| dentro.get(&i.id).map(|d| d.1))
                            .sum::<u64>(),
                    gente: publica.map_or(0, |p| p.gente)
                        + suyas.iter().filter(|(_, n)| *n > 0).count(),
                    invitaciones: suyas,
                    ficha,
                }
            })
            .collect();
        let recibidas = self
            .store()
            .recibidas()
            .unwrap_or_default()
            .into_iter()
            .map(|ficha| {
                let mut bajadas = cogido(&self.yo.bajadas);
                let Some(b) = bajadas.get_mut(&ficha.id) else {
                    let llegada = if self.consta_bajada(ficha.id) {
                        Llegada::Hecha(0)
                    } else if ficha.destino.is_some() {
                        Llegada::Parada
                    } else {
                        Llegada::Quieta
                    };
                    return DeOtro {
                        ficha,
                        llegada,
                        escaparate: None,
                        bytes: 0,
                        total: 0,
                        enteros: 0,
                        cuantos: 0,
                        baja: 0,
                        llega: false,
                    };
                };
                let leer = |n: &std::sync::atomic::AtomicU64| n.load(Ordering::Relaxed);
                let bytes = leer(&b.avance.bytes);
                let baja = bytes.saturating_sub(std::mem::replace(&mut b.antes, bytes));
                let llegada = match (&b.llegada, &paso) {
                    (Llegada::Mirando | Llegada::Bajando, Paso::Entrando(n)) => {
                        Llegada::Entrando(*n)
                    }
                    (Llegada::Bajando, _) if b.avance.en_pausa_alli.load(Ordering::Relaxed) => {
                        Llegada::EnPausaAlli
                    }
                    (otra, _) => otra.clone(),
                };
                DeOtro {
                    ficha,
                    baja: if llegada == Llegada::Bajando { baja } else { 0 },
                    llegada,
                    escaparate: b.escaparate.clone(),
                    bytes,
                    total: leer(&b.avance.total),
                    enteros: leer(&b.avance.enteros),
                    cuantos: leer(&b.avance.cuantos),
                    llega: b.avance.carriles.load(Ordering::Relaxed) > 0,
                }
            })
            .collect();
        Foto { suyas, recibidas }
    }

    fn consta_bajada(&self, id: i64) -> bool {
        matches!(self.store().obtener(&id_de_descarga(id)), Ok(Some(_)))
    }
}

/// Lo que se sigue contestando sin ninguna invitación que valga: a quien tenía la última se le dice que ya no
/// vale. Si se cerrara en el acto creería que el Mac está apagado. No se abre a nadie.
const DESPEDIDA: Duration = Duration::from_secs(10 * 60);

/// Lo que recuerda [`Taller::cuidar`] de una vuelta a otra.
#[derive(Default)]
struct Obra {
    /// Dónde estaba.
    ruta: Option<PathBuf>,
    memoria: Memoria,
    catalogo: Option<Catalogo>,
    claves: Option<[u8; 16]>,
    vigilante: Option<Vigilante>,
    invitados: BTreeSet<i64>,
    publicado: Option<Sello>,
    /// Desde cuándo no queda ninguna invitación que valga.
    sin_nadie: Option<Instant>,
}

/// Por qué no se comparte la carpeta donde está ahora, si no se comparte. Al elegirla se miró su sitio de entonces.
fn no_puede_salir(ficha: &Carpeta) -> Option<&'static str> {
    if ficha.solo.is_some() {
        return None;
    }
    match filtro::cuidado(&ficha.ruta, &casa()) {
        Cuidado::Nunca(motivo) => Some(motivo),
        Cuidado::Ninguno | Cuidado::DeTodo(_) => None,
    }
}

/// La carpeta de la persona, sin enlaces.
fn casa() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .and_then(|c| c.canonicalize().ok())
        .unwrap_or_else(|| "/var/empty".into())
}

fn le_falta_algo(catalogo: &Catalogo, mirada: &std::io::Result<Mirada>) -> bool {
    let Ok(mirada) = mirada else { return true };
    let hay: HashSet<&str> = mirada.salen.iter().map(|v| v.real.as_str()).collect();
    let mut piezas = catalogo.piezas().values();
    piezas.any(|p| !hay.contains(p.real.as_str()))
}

fn soltar(viva: &Viva) {
    viva.corte.cancel();
    if let Some(anfitrion) = &viva.anfitrion {
        anfitrion.cerrar();
    }
    if let Some(ofrecida) = &viva.ofrecida {
        ofrecida.cerrar();
    }
}

/// Lo que se dice de una carpeta: lo que sabe quien la cuida, con lo que digan Tor o los torrents ahora.
/// Lo que hay publicado de una carpeta: si algo es otro, se publica de nuevo.
#[derive(PartialEq, Eq)]
struct Sello {
    version: u64,
    salida: publicas::Salida,
    /// Qué VPN es: la que tiene hoy ese número puede ser otra.
    quien: Option<String>,
    nombre: String,
    ed2k: bool,
}

/// Con qué se guarda la VPN que se elige para una carpeta: la seña o, sin ella, dónde está ahora.
pub(crate) fn sena_de(t: &Tunel) -> String {
    t.sena.clone().unwrap_or_else(|| {
        let ip = t.ip.map(|ip| ip.to_string()).unwrap_or_default();
        format!("{}@{ip}", t.interfaz)
    })
}

/// La interfaz por la que sale una carpeta, de las VPN que `hay`. El número suelto que guardaban las versiones de antes no dice
/// cuál es: se pregunta.
pub(super) fn por_cual(red: &Red, mut hay: Vec<Tunel>) -> Result<Tunel, Marcha> {
    if let Red::Vpn(cual) = red {
        let suyas: Vec<&Tunel> = hay.iter().filter(|t| sena_de(t) == *cual).collect();
        match suyas.as_slice() {
            [una] => return Ok((*una).clone()),
            // Está la suya fuera y hay otra: se espera a la suya.
            [] if !cual.starts_with("servicio:") && !cual.starts_with("programa:") => {}
            [] if hay
                .iter()
                .filter_map(|t| t.sena.as_deref())
                .any(|s| tuneles::del_mismo_programa(s, cual)) => {}
            [] => return Err(Marcha::SinVpn),
            _ => {}
        }
    }
    match (red, hay.len()) {
        (_, 0) => Err(Marcha::SinVpn),
        (Red::LaVpn, 1) => Ok(hay.remove(0)),
        _ => Err(Marcha::ElegirVpn(hay)),
    }
}

fn marcha_de(
    viva: Option<&Viva>,
    publica: Option<&publicas::EstadoPublica>,
    paso: &Paso,
) -> Marcha {
    let Some(viva) = viva else {
        return Marcha::Parada;
    };
    match (&viva.marcha, publica) {
        (Marcha::EnMarcha | Marcha::Preparando(..), Some(p)) => match &p.marcha {
            publicas::Marcha::EnMarcha => Marcha::EnMarcha,
            publicas::Marcha::Preparando(van, de) => Marcha::Preparando(*van, *de),
            publicas::Marcha::SinVpn(true) => {
                Marcha::VpnCaida(viva.por.clone().unwrap_or_default())
            }
            publicas::Marcha::SinVpn(false) => Marcha::SinVpn,
            publicas::Marcha::Fallo(motivo) => Marcha::Fallo(motivo.clone()),
        },
        (Marcha::Anunciando, _) => match paso {
            Paso::Entrando(n) => Marcha::Entrando(*n),
            _ => Marcha::Anunciando,
        },
        (Marcha::EnMarcha, None) if viva.ofrecida.as_ref().is_some_and(|o| !o.se_llega()) => {
            Marcha::Anunciando
        }
        (otra, _) => otra.clone(),
    }
}

/// Lo que otros comparten con la persona.
impl Taller {
    /// Guarda una invitación recibida y mira qué hay. Hasta aquí no se ha preguntado nada a nadie.
    ///
    /// # Errors
    /// Si no se puede guardar.
    pub async fn recibir(&self, con: invitacion::Invitacion) -> Result<i64, String> {
        let _turno = self.yo.cambio.lock().await;
        let mut ficha = Recibida {
            id: 0,
            senal: con.senal(),
            nombre: t!("Carpeta compartida").to_owned(),
            destino: None,
            creada: 0,
            caduca: None,
            elegidos: None,
            bajando: false,
            quien: Quien::al_azar(),
        };
        let sabidas = self.store().recibidas().map_err(frase)?;
        if let Some(ya) = sabidas.into_iter().find(|r| r.senal == ficha.senal) {
            ficha = ya;
        }
        let id = self.store().guardar_recibida(&ficha).map_err(frase)?;
        let llavero = self.yo.con.llavero.clone();
        aparte(move || claves::guardar_enlace(&llavero, id, &con.enlace())).await??;
        self.asomarse(id);
        Ok(id)
    }

    fn en_bajada(&self, id: i64, hacer: impl FnOnce(&mut Bajada)) {
        hacer(cogido(&self.yo.bajadas).entry(id).or_default());
    }

    /// Entra y mira qué hay ahora.
    pub fn asomarse(&self, id: i64) {
        let corte = CancellationToken::new();
        self.en_bajada(id, |b| {
            b.corte.cancel();
            b.corte = corte.clone();
            b.llegada = Llegada::Mirando;
        });
        let yo = self.clone();
        self.yo.con.asa.spawn(async move {
            let fin = tokio::select! {
                () = corte.cancelled() => return,
                fin = yo.mirar(id) => fin,
            };
            let caducada = yo
                .recibida(id)
                .and_then(|r| r.caduca)
                .is_some_and(|c| invitacion::ahora() >= c);
            let completa = match (&fin, yo.recibida(id)) {
                (Ok((_, hay)), Some(ficha)) if yo.consta_bajada(id) => esta_todo(&ficha, hay),
                _ => false,
            };
            yo.en_bajada(id, |b| {
                b.llegada = match fin {
                    Ok(_) if completa => Llegada::Hecha(0),
                    Ok(_) => Llegada::Lista,
                    // De una caducada no hace falta que conteste nadie.
                    Err(Fallo::Red(_)) if caducada => Llegada::YaNoVale,
                    Err(e) => no_ha_ido(&e),
                };
            });
            yo.latir();
        });
        self.latir();
    }

    async fn mirar(&self, id: i64) -> Result<(Visita, Arc<Escaparate>), Fallo> {
        if !self.yo.con.con_tor {
            return Err(Fallo::Red(std::io::ErrorKind::NetworkDown.into()));
        }
        let llavero = self.yo.con.llavero.clone();
        let con = aparte(move || claves::leer_enlace(&llavero, id))
            .await
            .and_then(|c| c)
            .map_err(|e| Fallo::Raro(std::io::Error::other(e)))?;
        let camino = self.yo.cebolla.camino(&con).await?;
        let quien = self.recibida(id).map(|r| r.quien).unwrap_or_default();
        let visita = Visita::nueva(camino, con.ficha(), quien);
        let hay = Arc::new(visita.mirar().await?);
        if let Some(mut ficha) = self.recibida(id) {
            ficha.nombre.clone_from(&hay.hola.nombre);
            ficha.caduca = hay.hola.caduca;
            let _ = self.store().guardar_recibida(&ficha).ha_fallado("carpetas");
        }
        self.en_bajada(id, |b| {
            b.escaparate = Some(Igual(Arc::clone(&hay)));
            b.visita = Some(visita.clone());
        });
        Ok((visita, hay))
    }

    fn recibida(&self, id: i64) -> Option<Recibida> {
        let todas = self.store().recibidas().ok()?;
        todas.into_iter().find(|r| r.id == id)
    }

    /// Baja lo elegido (`None`, todo), o sigue por donde iba.
    ///
    /// # Errors
    /// Si no hay dónde guardarlo o no se puede apuntar.
    pub fn bajar(&self, id: i64, elegidos: Option<Vec<String>>) -> Result<(), String> {
        let mut ficha = self
            .recibida(id)
            .ok_or(t!("Esa carpeta ya no está en la lista"))?;
        if ficha.destino.is_none() {
            self.yo.con.motores.estrenar_carpeta();
            let general = self
                .yo
                .con
                .motores
                .carpeta_general()
                .ok_or(t!("No hay carpeta de descargas donde guardarla"))?;
            // La carpeta de un archivo suelto se llama como él, sin la extensión.
            let nombre = match cogido(&self.yo.bajadas)
                .get(&id)
                .and_then(|b| b.escaparate.clone())
            {
                Some(hay) if hay.0.hola.una_vez && hay.0.archivos.len() == 1 => {
                    Path::new(&ficha.nombre).file_stem().map_or_else(
                        || ficha.nombre.clone(),
                        |t| t.to_string_lossy().into_owned(),
                    )
                }
                _ => ficha.nombre.clone(),
            };
            ficha.destino = Some(libre(&general, &nombre));
        }
        ficha.elegidos = elegidos;
        ficha.bajando = true;
        self.store().guardar_recibida(&ficha).map_err(frase)?;
        self.seguir_bajando(id);
        Ok(())
    }

    fn seguir_bajando(&self, id: i64) {
        let corte = CancellationToken::new();
        self.en_bajada(id, |b| {
            b.corte.cancel();
            b.corte = corte.clone();
            b.llegada = Llegada::Bajando;
            b.avance = Arc::default();
            b.antes = 0;
        });
        let yo = self.clone();
        self.yo.con.asa.spawn(async move {
            let fin = tokio::select! {
                () = corte.cancelled() => Err(Fallo::Parado),
                fin = yo.traer(id, &corte) => fin,
            };
            // Si se ha vuelto a pedir, ya lo lleva otra.
            if corte.is_cancelled() {
                return;
            }
            if let Some(mut ficha) = yo.recibida(id) {
                ficha.bajando = false;
                let _ = yo.store().guardar_recibida(&ficha).ha_fallado("carpetas");
                if fin.is_err() {
                    yo.apuntar_lo_que_haya(&ficha).await;
                }
            }
            yo.en_bajada(id, |b| {
                b.llegada = match &fin {
                    Ok(faltan) => Llegada::Hecha(*faltan),
                    Err(e) => no_ha_ido(e),
                };
            });
            yo.latir();
            yo.apagar_tor_si_sobra().await;
        });
        self.latir();
    }

    async fn traer(&self, id: i64, corte: &CancellationToken) -> Result<usize, Fallo> {
        /// Si algo cambia mientras se baja, se vuelve a mirar y se baja lo de ahora; no para siempre.
        const VECES: usize = 3;
        let guardar = |e: String| Fallo::Disco(std::io::Error::other(e));
        let mut faltan = 0;
        for _ in 0..VECES {
            let (visita, hay) = self.insistir(id).await?;
            let ficha = self
                .recibida(id)
                .ok_or_else(|| guardar(t!("ya no está en la lista").into()))?;
            let destino = ficha
                .destino
                .clone()
                .ok_or_else(|| guardar(t!("no hay dónde guardarla").into()))?;
            let archivos: Vec<_> = pedidos(&ficha, &hay).cloned().collect();
            if archivos.is_empty() {
                return Err(guardar(t!("lo elegido ya no está en la carpeta").into()));
            }
            let avance = cogido(&self.yo.bajadas)
                .get(&id)
                .map(|b| Arc::clone(&b.avance))
                .unwrap_or_default();
            let cuarentena = Cuarentena::nueva(&destino);
            let fin = visita
                .bajar(Encargo {
                    archivos,
                    destino: destino.clone(),
                    apuntes: self.apuntes(id),
                    carriles: CARRILES,
                    ritmo: self.yo.con.motores.ritmo_de_bajada(),
                    corte: corte.clone(),
                    avance,
                    // Que nada de fuera se abra sin que macOS lo sepa, ni aunque se pare a medias.
                    al_llegar: Arc::new(move |ruta| {
                        cuarentena.asegurar_si_falta(ruta).map_err(|e| {
                            undaload_sistema::diario::anotar("carpetas", e);
                            std::io::Error::other(
                                t!("este disco no deja marcarlo como llegado de fuera, y sin esa marca macOS no \
                                 avisa al abrirlo. Prueba en otro"),
                            )
                        })
                    }),
                })
                .await?;
            faltan = fin.cambiados.len();
            self.dar_por_llegada(id, &ficha.nombre, &destino, &fin.llegados)
                .map_err(guardar)?;
            if faltan == 0 {
                if hay.hola.una_vez {
                    // Si no se llega a decir, quien la dio la cierra sola al rato.
                    let _ = visita.hecho().await;
                }
                break;
            }
        }
        Ok(faltan)
    }

    /// Mira la carpeta hasta que se llegue: quien la comparte puede tener el Mac dormido.
    async fn insistir(&self, id: i64) -> Result<(Visita, Arc<Escaparate>), Fallo> {
        let mut espera = Duration::from_secs(5);
        loop {
            match self.mirar(id).await {
                Err(Fallo::Red(_) | Fallo::AhoraNo) => {
                    tokio::time::sleep(espera).await;
                    espera = (espera * 2).min(Duration::from_secs(300));
                }
                fin => return fin,
            }
        }
    }

    fn apuntes(&self, id: i64) -> PathBuf {
        self.yo
            .con
            .datos
            .join("carpetas")
            .join("bajando")
            .join(id.to_string())
    }

    /// Se ha quedado a medias: los archivos que ya están enteros se pueden abrir, así que se analizan ya.
    async fn apuntar_lo_que_haya(&self, ficha: &Recibida) {
        let Some(destino) = ficha.destino.clone() else {
            return;
        };
        let (yo, ficha) = (self.clone(), ficha.clone());
        let _ = aparte(move || {
            let enteros = enteros_en(&destino);
            yo.dar_por_llegada(ficha.id, &ficha.nombre, &destino, &enteros)
        })
        .await;
    }

    /// Lo apunta entre lo descargado: desde ahí lo analiza la app y sale en la Biblioteca, como lo demás.
    pub(crate) fn dar_por_llegada(
        &self,
        id: i64,
        nombre: &str,
        destino: &Path,
        llegados: &[PathBuf],
    ) -> Result<(), String> {
        if llegados.is_empty() {
            return Ok(());
        }
        let (descarga, ya) = (id_de_descarga(id), self.consta_bajada(id));
        let tamano = llegados
            .iter()
            .filter_map(|r| r.metadata().ok())
            .map(|m| m.len())
            .sum();
        self.store()
            .alta(&Descarga {
                infohash: descarga.clone(),
                nombre: nombre.to_owned(),
                motor: EngineKind::Directa,
                estado: EstadoDescarga::Completada,
                progreso: 100.0,
                tamano: Some(tamano),
                ruta: Some(destino.to_string_lossy().into_owned()),
            })
            .map_err(frase)?;
        if ya {
            cogido(&self.yo.con.por_repetir).push(descarga);
        }
        self.yo.con.pulso.notify_one();
        Ok(())
    }

    /// Deja de bajar. Lo que hay se queda, y se puede seguir.
    pub fn parar_bajada(&self, id: i64) {
        self.en_bajada(id, |b| {
            b.corte.cancel();
            b.llegada = Llegada::Parada;
        });
        if let Some(mut ficha) = self.recibida(id) {
            ficha.bajando = false;
            let _ = self.store().guardar_recibida(&ficha).ha_fallado("carpetas");
        }
        self.latir();
    }

    /// La quita de la lista y borra su invitación. Lo bajado se queda donde está.
    ///
    /// # Errors
    /// Si no se puede borrar del Llavero o de la base.
    pub async fn olvidar(&self, id: i64) -> Result<(), String> {
        let _turno = self.yo.cambio.lock().await;
        if let Some(b) = cogido(&self.yo.bajadas).remove(&id) {
            b.corte.cancel();
        }
        let (llavero, store, apuntes) = (
            self.yo.con.llavero.clone(),
            self.store().clone(),
            self.apuntes(id),
        );
        let fin = aparte(move || -> Result<(), String> {
            claves::borrar_enlace(&llavero, id)?;
            store.olvidar_recibida(id).map_err(frase)?;
            let _ = std::fs::remove_dir_all(apuntes);
            Ok(())
        })
        .await?;
        self.latir();
        self.apagar_tor_si_sobra().await;
        fin
    }
}

/// Su carpeta y su nombre, si es un archivo y puede salir.
fn uno_que_puede_salir(ruta: &Path) -> Result<(PathBuf, String), String> {
    textos! { const NO_ES: &str = t!("Eso no es un archivo que se pueda mandar"); }
    let (padre, nombre) = ruta.parent().zip(ruta.file_name()).ok_or(*NO_ES)?;
    let nombre = nombre.to_str().ok_or(*NO_ES)?.to_owned();
    let raiz = Raiz::nueva(padre).diciendo("carpetas", t!("No se puede abrir su carpeta"))?;
    let mirada = catalogo::mirar_uno(&raiz, &nombre, &mut Memoria::default())
        .diciendo("carpetas", t!("No se puede leer su carpeta"))?;
    if mirada.salen.is_empty() {
        let motivo = mirada
            .apartados
            .por_motivo()
            .next()
            .map(|(m, ..)| m.frase());
        return Err(motivo.map_or_else(
            || t!("Ese archivo ya no está").to_owned(),
            |m| {
                tf!(
                    "Ese archivo no sale nunca: {}",
                    crate::formato::minuscula(m)
                )
            },
        ));
    }
    Ok((raiz.ruta().to_path_buf(), nombre))
}

/// Lo que hay entero en una carpeta recibida, sin lo que está a medias.
fn enteros_en(carpeta: &Path) -> Vec<PathBuf> {
    let (mut hay, mut pendientes) = (Vec::new(), vec![carpeta.to_path_buf()]);
    while let Some(esta) = pendientes.pop() {
        for e in std::fs::read_dir(esta).into_iter().flatten().flatten() {
            let Ok(clase) = e.file_type() else { continue };
            if clase.is_dir() {
                pendientes.push(e.path());
            } else if clase.is_file() && e.path().extension().is_none_or(|x| x != A_MEDIAS) {
                hay.push(e.path());
            }
        }
    }
    hay
}

/// ¿Está ya aquí todo lo que se pidió de esa carpeta?
fn esta_todo(ficha: &Recibida, hay: &Escaparate) -> bool {
    let Some(destino) = &ficha.destino else {
        return false;
    };
    let mut pedidos = pedidos(ficha, hay).peekable();
    pedidos.peek().is_some()
        && pedidos.all(|a| {
            std::fs::symlink_metadata(destino.join(&a.ruta)).is_ok_and(|m| m.len() == a.tamano)
        })
}

/// Lo elegido de una carpeta. Se puede haber elegido una carpeta de dentro.
fn pedidos<'a>(ficha: &'a Recibida, hay: &'a Escaparate) -> impl Iterator<Item = &'a Ajeno> {
    let elegidos: Option<BTreeSet<&str>> = ficha
        .elegidos
        .as_ref()
        .map(|e| e.iter().map(String::as_str).collect());
    hay.archivos.iter().filter(move |a| {
        elegidos.as_ref().is_none_or(|e| {
            e.contains(a.ruta.as_str())
                || a.ruta
                    .match_indices('/')
                    .any(|(i, _)| e.contains(&a.ruta[..=i]))
        })
    })
}

fn no_ha_ido(e: &Fallo) -> Llegada {
    match e {
        Fallo::NoEntra => Llegada::YaNoVale,
        Fallo::Parado => Llegada::Parada,
        Fallo::AhoraNo => Llegada::EnPausaAlli,
        Fallo::Disco(motivo) => Llegada::Fallo(match motivo.kind() {
            std::io::ErrorKind::StorageFull => t!("No cabe en el disco").to_owned(),
            _ => tf!(
                "No se puede guardar: {}",
                undaload_engines::fallos::causa(motivo)
            ),
        }),
        otro => {
            let mut dicho = otro.to_string();
            if let Some(primera) = dicho.get_mut(..1) {
                primera.make_ascii_uppercase();
            }
            Llegada::Fallo(dicho)
        }
    }
}

/// Un nombre que no tenga nadie en `en`. No la crea.
fn libre(en: &Path, nombre: &str) -> PathBuf {
    let limpio = undaload_compartir::visita::ruta_limpia(&nombre.replace('/', "_"))
        .unwrap_or_else(|| t!("Carpeta compartida").to_owned());
    (1..)
        .map(|n| {
            en.join(if n == 1 {
                limpio.clone()
            } else {
                format!("{limpio} ({n})")
            })
        })
        .find(|r| std::fs::symlink_metadata(r).is_err())
        .unwrap_or_else(|| en.join(limpio))
}
