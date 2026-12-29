//! Carpetas iguales entre los Mac de la persona, por el mismo canal cifrado de los envíos.
//!
//! Cada uno cuenta qué ha cambiado en la suya y pide al otro lo que le falta: nadie escribe en el disco de nadie. Las
//! reglas, y cómo se pone cada cosa sin perder nada, están en [`undaload_engines::iguales`].
//!
//! La carpeta la propone uno y la acepta el otro, que elige dónde va. Hasta entonces no sale ni un nombre de los de dentro.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use http_body_util::{BodyExt as _, StreamBody};
use hyper::body::{Frame, Incoming};
use hyper::header::{CONTENT_LENGTH, HeaderValue};
use hyper::{Request, Response, StatusCode};
use serde::{Deserialize, Serialize};
use tokio::sync::{Notify, mpsc, watch};
use tokio_util::sync::CancellationToken;
use undaload_engines::fallos::{self, frase};
use undaload_engines::fsevents::{self, Vigilante};
use undaload_engines::iguales::disco::{Donde, Huella as Escrito, NoPasa, Raiz, Yo as Este};
use undaload_engines::iguales::{Cosa, Entrada, Fin, Igualador, POR_ENVIO, Tarea, disco};
use undaload_engines::store::{CarpetaIgual, Store};
use unicode_normalization::UnicodeNormalization as _;

use crate::cliente::{Linea, Sitio};
use crate::escucha::{PLAZO_TROZO, Respuesta, estado, json, leer_json, lleno};
use crate::nombres::limpio;
use crate::vecindad::{Vecindad, Yo, cogido};
use crate::{Fallo, Huella};

pub(crate) const CAMINO: &str = "/api/undaload/v1/iguales";
pub(crate) const CAMINO_TRAER: &str = "/api/undaload/v1/iguales/traer";
/// Un envío entero con las rutas más largas que se admiten no pasa de esto.
const TOPE: usize = 8 * 1024 * 1024;
const TOPE_CORTO: usize = 16 * 1024;
/// Vueltas de una conversación: más de un millón de archivos.
const VUELTAS: usize = 4_000;
const TROZO: usize = 1 << 20;
/// Lo que se junta antes de mirar, para no hacerlo mil veces mientras se copia una carpeta.
const JUNTAR: Duration = Duration::from_millis(400);
/// Lo que se espera a que acabe de escribirse algo.
const QUE_ACABE: Duration = Duration::from_secs(3);
/// Lo que se espera para probar otra vez con el que no contesta o con lo que no se ha podido. Un corte de la wifi es de
/// segundos; un Mac apagado avisa al volver, y no hace falta insistirle.
const OTRA_VEZ: [Duration; 5] = [
    Duration::from_secs(3),
    Duration::from_secs(10),
    Duration::from_secs(30),
    Duration::from_secs(60),
    Duration::from_secs(300),
];
/// Cada cuánto se mira si ha vuelto el disco de la carpeta.
const QUE_VUELVA: Duration = Duration::from_secs(30);
/// Sitio que se deja libre en el disco.
const HOLGURA: u64 = 512 * 1024 * 1024;
/// Lo que propone uno, sin contestar.
const MAX_PROPUESTAS: usize = 16;
/// Lo que se enseña de lo que no pasa.
const MAX_NO_PASAN: usize = 200;

/// Lo que va en cada vuelta, en las dos direcciones.
#[derive(Debug, Serialize, Deserialize)]
struct Vuelta {
    /// Hasta dónde tiene guardado de quien lo lee.
    tengo: u64,
    entradas: Vec<(u64, Entrada)>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Pide {
    id: String,
    /// Cómo se llama la carpeta en ese Mac, y cuántos archivos tiene. Lo ve quien aún no la ha aceptado.
    nombre: String,
    archivos: usize,
    #[serde(flatten)]
    vuelta: Vuelta,
}

#[derive(Debug, Serialize, Deserialize)]
struct Trae {
    id: String,
    ruta: String,
    suma: String,
    desde: u64,
}

/// Cómo va una carpeta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Marcha {
    /// Se mira qué hay.
    Mirando,
    /// Aquí está todo lo que se sabe de los otros.
    Iguales,
    /// Quedan estos por poner aquí.
    Pasando { faltan: usize, bytes: u64 },
    /// El otro aún no ha dicho que sí.
    SinAceptar,
    /// Ninguno de los otros está en casa.
    SinNadie,
    /// La ha parado la persona.
    EnPausa,
    /// La carpeta no está: el disco se ha ido, o se ha movido.
    NoEsta,
    /// En el otro se han quitado casi todos. Se espera a que la persona diga.
    SeQuitanMuchos { fuera: usize, hay: usize },
    /// No cabe lo que falta.
    SinSitio { faltan: u64 },
    /// Algo no se ha podido poner. Lo demás sí.
    Fallo(String),
}

/// Una carpeta igual a la de otros Mac.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Igual {
    pub id: String,
    pub ruta: PathBuf,
    /// Con cuáles.
    pub con: Vec<Huella>,
    pub marcha: Marcha,
    pub archivos: usize,
    /// Copias que se quedaron al lado porque los dos cambiaron lo mismo, y siguen ahí.
    pub dobles: Vec<PathBuf>,
    /// Lo que se queda solo en este Mac.
    pub no_pasan: Vec<(String, NoPasa)>,
}

/// Una que propone otro Mac de la persona.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Propuesta {
    pub id: String,
    pub de: Huella,
    pub nombre: String,
    pub archivos: usize,
}

/// Todas, en un momento dado.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Iguales {
    pub carpetas: Vec<Igual>,
    pub propuestas: Vec<Propuesta>,
}

/// Lo que se lleva de ellas mientras la app está abierta.
#[derive(Default)]
pub(crate) struct Llevadas {
    obras: Mutex<HashMap<String, Arc<Obra>>>,
    foto: watch::Sender<Iguales>,
}

/// Una carpeta en marcha.
struct Obra {
    /// Hay algo que mirar o que hacer.
    aviso: Notify,
    corte: CancellationToken,
    /// Dónde ha cambiado algo desde la última vez. Nada, si hay que mirarlo todo.
    cambios: Mutex<Option<BTreeSet<String>>>,
    /// La persona ha dicho que se quiten también aquí.
    quitarlos: AtomicBool,
    /// Ha cambiado lo que se sabe sin cambiar el disco: hay que contarlo igual.
    contar: AtomicBool,
}

impl Obra {
    fn nueva(corte: CancellationToken) -> Arc<Self> {
        Arc::new(Self {
            aviso: Notify::new(),
            corte,
            cambios: Mutex::new(None),
            quitarlos: AtomicBool::new(false),
            contar: AtomicBool::new(false),
        })
    }
}

/// Lo que ha salido bien. Lo demás, al diario.
fn bien<T>(hecho: Result<T, impl std::fmt::Display>) -> Option<T> {
    hecho
        .inspect_err(|e| undaload_sistema::diario::anotar("iguales", e))
        .ok()
}

async fn en_el_disco<T: Send + 'static>(
    que: impl FnOnce() -> undaload_engines::Result<T> + Send + 'static,
) -> Result<T, String> {
    match tokio::task::spawn_blocking(que).await {
        Ok(Ok(hecho)) => Ok(hecho),
        Ok(Err(e)) => Err(fallos::en_frase(e)),
        Err(e) => Err(fallos::causa(&e)),
    }
}

/// Otro Mac cuenta lo que ha cambiado en la suya y pregunta por lo de aquí.
pub(crate) async fn atender(
    yo: &Arc<Yo>,
    peticion: Request<Incoming>,
    huella: Huella,
) -> Respuesta {
    let Some(base) = yo.base().filter(|_| yo.es_mio(&huella)) else {
        return estado(StatusCode::NOT_FOUND);
    };
    let pide: Pide = match leer_json(peticion.into_body(), TOPE).await {
        Ok(pide) => pide,
        Err(r) => return r,
    };
    if !id_vale(&pide.id) {
        return estado(StatusCode::BAD_REQUEST);
    }
    let (de, id) = (huella.to_string(), pide.id.clone());
    let (llegan, vuelta) = (!pide.vuelta.entradas.is_empty(), pide.vuelta);
    let guardar = move || {
        let Some(carpeta) = base
            .carpeta_igual(&id)?
            .filter(|c| c.aparatos.contains(&de))
        else {
            let no = base.no_quiso_carpeta_igual(&id)?;
            return Ok(Err(if no {
                StatusCode::GONE
            } else {
                StatusCode::ACCEPTED
            }));
        };
        if carpeta.en_pausa {
            return Ok(Err(StatusCode::CONFLICT));
        }
        let tengo = base.iguales_llega_de(&id, &de, &vuelta.entradas)?;
        let entradas = base.iguales_para(&id, vuelta.tengo)?;
        Ok(Ok(Vuelta { tengo, entradas }))
    };
    let hecha = bien(en_el_disco(guardar).await);
    // Mientras se guardaba ha podido dejar de ser suyo.
    if !yo.es_mio(&huella) {
        return estado(StatusCode::NOT_FOUND);
    }
    match hecha {
        Some(Ok(mia)) => {
            if llegan {
                yo.avisar_a(&pide.id);
            }
            json(&mia)
        }
        Some(Err(StatusCode::ACCEPTED)) => {
            yo.proponen(Propuesta {
                id: pide.id,
                de: huella,
                nombre: limpio(&pide.nombre, 120),
                archivos: pide.archivos,
            });
            estado(StatusCode::ACCEPTED)
        }
        Some(Err(no)) => estado(no),
        None => estado(StatusCode::INTERNAL_SERVER_ERROR),
    }
}

/// Otro Mac pide un archivo de una carpeta que tienen igual. Solo se le da si es el que se le contó.
pub(crate) async fn dar(yo: &Arc<Yo>, peticion: Request<Incoming>, huella: Huella) -> Respuesta {
    let Some(base) = yo.base().filter(|_| yo.es_mio(&huella)) else {
        return estado(StatusCode::NOT_FOUND);
    };
    let pide: Trae = match leer_json(peticion.into_body(), TOPE_CORTO).await {
        Ok(pide) => pide,
        Err(r) => return r,
    };
    let abrir = move || {
        let carpeta = base.carpeta_igual(&pide.id)?;
        let de = huella.to_string();
        let Some(carpeta) = carpeta.filter(|c| c.aparatos.contains(&de) && !c.en_pausa) else {
            return Ok(None);
        };
        let Some(apunte) = base.igual_de_aqui(&pide.id, &pide.ruta)? else {
            return Ok(None);
        };
        if apunte.entrada.cosa.suma() != Some(pide.suma.as_str()) {
            return Ok(None);
        }
        let raiz = Raiz::nueva(&carpeta.ruta)?;
        let mut archivo = raiz.abrir(&pide.ruta)?;
        let es = Escrito::de(&archivo)?;
        let quedan = es.tamano.checked_sub(pide.desde);
        let (Some(quedan), true) = (quedan, apunte.huella.is_some_and(|h| h.es_igual(&es))) else {
            return Ok(None);
        };
        archivo.seek(SeekFrom::Start(pide.desde))?;
        Ok(Some((archivo, quedan)))
    };
    let Ok(Some((mut archivo, quedan))) = en_el_disco(abrir).await else {
        // Ha cambiado: ya se lo contará.
        return estado(StatusCode::NOT_FOUND);
    };
    let (manda, mut recibe) = mpsc::channel::<std::io::Result<Bytes>>(4);
    tokio::task::spawn_blocking(move || {
        let mut faltan = quedan;
        while faltan > 0 {
            let cabe = usize::try_from(faltan).map_or(TROZO, |f| f.min(TROZO));
            let mut trozo = vec![0; cabe];
            let leido = archivo.read_exact(&mut trozo).map(|()| Bytes::from(trozo));
            let mal = leido.is_err();
            if manda.blocking_send(leido).is_err() || mal {
                return;
            }
            faltan -= cabe as u64;
        }
    });
    let trozos = futures_util::stream::poll_fn(move |c| recibe.poll_recv(c));
    let cuerpo = futures_util::StreamExt::map(trozos, |t| t.map(Frame::data));
    let mut r = Response::new(StreamBody::new(cuerpo).boxed());
    r.headers_mut()
        .insert(CONTENT_LENGTH, HeaderValue::from(quedan));
    r
}

fn id_vale(id: &str) -> bool {
    id.len() == 43
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
}

/// En qué queda hablar con uno.
enum Dicho {
    Bien,
    /// Aún no la ha aceptado.
    Espera,
    /// La ha dejado, o ha dicho que no.
    NoQuiere,
    /// No está, o la tiene parada.
    NoEsta,
}

impl Yo {
    /// Alguien ha propuesto una carpeta.
    fn proponen(&self, una: Propuesta) {
        self.iguales.foto.send_if_modified(|f| {
            let llena = f.propuestas.len() >= MAX_PROPUESTAS;
            match f.propuestas.iter_mut().find(|p| p.id == una.id) {
                Some(antes) if *antes == una => return false,
                Some(antes) => *antes = una,
                None if llena => return false,
                None => f.propuestas.push(una),
            }
            true
        });
    }

    fn avisar_a(&self, id: &str) {
        if let Some(obra) = cogido(&self.iguales.obras).get(id) {
            obra.aviso.notify_one();
        }
    }

    /// Ha aparecido un Mac de la persona, o ha cambiado algo de ellos.
    pub(crate) fn avisar_a_las_iguales(&self) {
        for obra in cogido(&self.iguales.obras).values() {
            obra.aviso.notify_one();
        }
    }

    /// Pone en marcha las que haya. Las que sobren se paran.
    pub(crate) fn poner_en_marcha_las_iguales(self: &Arc<Self>, corte: &CancellationToken) {
        let Some(base) = self.base() else {
            return;
        };
        for (_, antes) in cogido(&self.iguales.obras).drain() {
            antes.corte.cancel();
        }
        for carpeta in bien(base.carpetas_iguales()).unwrap_or_default() {
            self.empezar_igual(&base, carpeta, corte);
        }
    }

    fn empezar_igual(
        self: &Arc<Self>,
        base: &Store,
        carpeta: CarpetaIgual,
        corte: &CancellationToken,
    ) {
        let obra = Obra::nueva(corte.child_token());
        let antes = cogido(&self.iguales.obras).insert(carpeta.id.clone(), obra.clone());
        if let Some(antes) = antes {
            antes.corte.cancel();
        }
        self.contar_igual(base, &carpeta, Marcha::Mirando, None);
        let (yo, base) = (self.clone(), base.clone());
        tokio::spawn(async move {
            let hasta = obra.corte.clone();
            tokio::select! {
                () = hasta.cancelled() => {}
                () = yo.llevar(base, carpeta.id, obra) => {}
            }
        });
    }

    /// Enseña cómo va una.
    fn contar_igual(
        &self,
        base: &Store,
        carpeta: &CarpetaIgual,
        marcha: Marcha,
        no_pasan: Option<&BTreeMap<String, NoPasa>>,
    ) {
        let dobles = carpeta.dobles.iter().map(|d| carpeta.ruta.join(d));
        let una = Igual {
            id: carpeta.id.clone(),
            ruta: carpeta.ruta.clone(),
            con: carpeta
                .aparatos
                .iter()
                .filter_map(|a| Huella::leer(a))
                .collect(),
            marcha,
            archivos: base.cuantos_iguales(&carpeta.id).unwrap_or_default(),
            dobles: dobles.filter(|d| d.symlink_metadata().is_ok()).collect(),
            no_pasan: no_pasan.map_or_else(Vec::new, |n| {
                let primeros = n.iter().take(MAX_NO_PASAN);
                primeros.map(|(r, n)| (r.clone(), *n)).collect()
            }),
        };
        self.iguales.foto.send_if_modified(|f| {
            f.propuestas.retain(|p| p.id != una.id);
            match f.carpetas.iter_mut().find(|c| c.id == una.id) {
                Some(antes) if *antes == una => return false,
                Some(antes) => {
                    let sin_mirar = no_pasan.is_none();
                    let antes_no = std::mem::take(&mut antes.no_pasan);
                    *antes = una;
                    if sin_mirar {
                        antes.no_pasan = antes_no;
                    }
                }
                None => f.carpetas.push(una),
            }
            true
        });
    }

    fn quitar_de_la_foto(&self, id: &str) {
        cogido(&self.iguales.obras).remove(id);
        self.iguales.foto.send_if_modified(|f| {
            let antes = (f.carpetas.len(), f.propuestas.len());
            f.carpetas.retain(|c| c.id != id);
            f.propuestas.retain(|p| p.id != id);
            antes != (f.carpetas.len(), f.propuestas.len())
        });
    }

    /// Lleva una carpeta hasta que se deje o se apague.
    async fn llevar(self: Arc<Self>, base: Store, id: String, obra: Arc<Obra>) {
        // Se vigila desde antes de mirar por primera vez: lo que cambie en medio se verá en la siguiente.
        let mut vigila: Option<Vigilante> = None;
        let mut hay_que_contar = true;
        let mut no_pasan = BTreeMap::new();
        let mut atascos = 0_u32;
        let mut seguidas = 0;
        loop {
            let Ok(Some(carpeta)) = base.carpeta_igual(&id) else {
                return self.quitar_de_la_foto(&id);
            };
            if carpeta.en_pausa {
                vigila = None;
                *cogido(&obra.cambios) = None;
                self.contar_igual(&base, &carpeta, Marcha::EnPausa, None);
                obra.aviso.notified().await;
                hay_que_contar = true;
                continue;
            }
            let este = Este {
                aparato: self.identidad.huella().to_string(),
                nombre: self.presentacion().alias,
            };
            let igualador = Igualador::nuevo(base.clone(), id.clone(), &carpeta.ruta, este);
            let Some(igualador) = igualador.ok().filter(Igualador::esta) else {
                vigila = None;
                *cogido(&obra.cambios) = None;
                self.contar_igual(&base, &carpeta, Marcha::NoEsta, None);
                let _ = tokio::time::timeout(QUE_VUELVA, obra.aviso.notified()).await;
                continue;
            };
            if vigila.is_none() {
                *cogido(&obra.cambios) = None;
                vigila = vigilar(&igualador, &obra);
            }
            let donde = match cogido(&obra.cambios).replace(BTreeSet::new()) {
                None => Donde::Todo,
                Some(cuales) => Donde::Estas(cuales),
            };
            let todo = donde == Donde::Todo;
            if donde != Donde::Estas(BTreeSet::new()) {
                let (de, corte) = (igualador.clone(), obra.corte.clone());
                let mirada = en_el_disco(move || de.mirar(&donde, &|| !corte.is_cancelled())).await;
                let Ok(mirada) = mirada else {
                    // Se ha ido mientras se miraba. No se ha dado nada por quitado.
                    *cogido(&obra.cambios) = None;
                    self.contar_igual(&base, &carpeta, Marcha::NoEsta, None);
                    let _ = tokio::time::timeout(QUE_VUELVA, obra.aviso.notified()).await;
                    continue;
                };
                hay_que_contar |= mirada.hay;
                if todo {
                    no_pasan = mirada.no_pasan;
                } else {
                    no_pasan.extend(mirada.no_pasan);
                }
                if mirada.luego {
                    let (obra, corte) = (obra.clone(), obra.corte.clone());
                    tokio::spawn(async move {
                        tokio::select! {
                            () = corte.cancelled() => {}
                            () = tokio::time::sleep(QUE_ACABE) => {
                                *cogido(&obra.cambios) = None;
                                obra.aviso.notify_one();
                            }
                        }
                    });
                }
            }
            hay_que_contar |= obra.contar.swap(false, Ordering::AcqRel);
            let hablado = self.hablar_con_todos(&base, &carpeta, hay_que_contar).await;
            let Ok(Some(carpeta)) = base.carpeta_igual(&id) else {
                return self.quitar_de_la_foto(&id);
            };
            hay_que_contar = false;
            let hecho = self
                .hacer(&base, &carpeta, &igualador, &obra, &no_pasan)
                .await;
            // Lo que se ha puesto aquí también se cuenta: puede haber un tercero, y así el otro sabe que ya está.
            if hecho.algo {
                hay_que_contar = true;
                if hecho.sin_problemas() {
                    atascos = 0;
                    continue;
                }
            }
            if hecho.ha_cambiado {
                atascos += 1;
                *cogido(&obra.cambios) = None;
                // Alguien lo está cambiando ahora. A la cuarta no es casualidad: se dice y se espera más.
                if atascos < 4 {
                    tokio::time::sleep(QUE_ACABE).await;
                    continue;
                }
            }
            let falta_alguno = !matches!(hablado, Some(Marcha::Iguales));
            let marcha = hecho.marcha.or(hablado).unwrap_or(Marcha::SinNadie);
            // Lo que espera a la persona, espera.
            let sin_mas = matches!(marcha, Marcha::Iguales | Marcha::SeQuitanMuchos { .. });
            self.contar_igual(&base, &carpeta, marcha, Some(&no_pasan));
            let mal = falta_alguno || hecho.ha_cambiado || !sin_mas;
            let cuanto = OTRA_VEZ[seguidas.min(OTRA_VEZ.len() - 1)];
            seguidas = if mal { seguidas + 1 } else { 0 };
            let espera = async {
                if mal {
                    tokio::time::sleep(cuanto).await;
                } else {
                    std::future::pending::<()>().await;
                }
            };
            tokio::select! {
                () = obra.aviso.notified() => tokio::time::sleep(JUNTAR).await,
                () = espera => hay_que_contar = true,
            }
            hay_que_contar |= falta_alguno;
        }
    }

    /// Cuenta lo de aquí a los que estén y recoge lo suyo. Dice cómo queda, o nada si no se ha preguntado.
    async fn hablar_con_todos(
        self: &Arc<Self>,
        base: &Store,
        carpeta: &CarpetaIgual,
        hay_que_contar: bool,
    ) -> Option<Marcha> {
        if !hay_que_contar {
            return Some(Marcha::Iguales);
        }
        let sitios: HashMap<Huella, Sitio> = self.los_mios().into_iter().collect();
        let suyos = carpeta.aparatos.iter().filter_map(|a| Huella::leer(a));
        let llamadas = suyos.map(|quien| {
            let sitio = sitios.get(&quien);
            async move {
                let Some(sitio) = sitio else {
                    return (quien, Dicho::NoEsta);
                };
                let dicho = self.contar_y_oir(base, carpeta, &quien, sitio).await;
                (quien, dicho.unwrap_or(Dicho::NoEsta))
            }
        });
        let dichos = futures_util::future::join_all(llamadas).await;
        let (mut bien, mut esperan, mut faltan) = (0, 0, 0);
        for (quien, dicho) in dichos {
            match dicho {
                Dicho::Bien => bien += 1,
                Dicho::Espera => esperan += 1,
                Dicho::NoEsta => faltan += 1,
                Dicho::NoQuiere => self.sin_este(base, &carpeta.id, &quien),
            }
        }
        match (bien, esperan, faltan) {
            (_, 0, 0) => Some(Marcha::Iguales),
            (_, 1.., _) => Some(Marcha::SinAceptar),
            _ => Some(Marcha::SinNadie),
        }
    }

    /// Ese Mac ya no la quiere igual. Si no queda ninguno, se deja. Los archivos se quedan donde están.
    fn sin_este(&self, base: &Store, id: &str, quien: &Huella) {
        let quien = quien.to_string();
        let Ok(Some(mut carpeta)) = base.carpeta_igual(id) else {
            return;
        };
        carpeta.aparatos.retain(|a| *a != quien);
        bien(if carpeta.aparatos.is_empty() {
            soltar_en_el_disco(base, &carpeta);
            base.soltar_carpeta_igual(id)
        } else {
            base.guardar_carpeta_igual(&carpeta)
        });
    }

    /// Ese Mac ha dejado de ser de la persona: las carpetas que tenía iguales dejan de serlo, y lo que proponía se olvida.
    pub(crate) fn dejar_las_de(&self, base: &Store, quien: &Huella) {
        let suyo = quien.to_string();
        for carpeta in bien(base.carpetas_iguales()).unwrap_or_default() {
            if carpeta.aparatos.contains(&suyo) {
                self.sin_este(base, &carpeta.id, quien);
                self.avisar_a(&carpeta.id);
            }
        }
        self.iguales.foto.send_if_modified(|f| {
            let antes = f.propuestas.len();
            f.propuestas.retain(|p| p.de != *quien);
            antes != f.propuestas.len()
        });
    }

    async fn contar_y_oir(
        self: &Arc<Self>,
        base: &Store,
        carpeta: &CarpetaIgual,
        quien: &Huella,
        sitio: &Sitio,
    ) -> Result<Dicho, Fallo> {
        let de_dentro = |_| Fallo::Otro("la base no contesta".to_owned());
        let mut linea = Linea::abrir(&self.identidad, sitio, Some(*quien)).await?;
        let (id, suyo) = (carpeta.id.clone(), quien.to_string());
        let nombre = carpeta.ruta.file_name().unwrap_or_default();
        let nombre = nombre.to_string_lossy().into_owned();
        let archivos = base.cuantos_iguales(&id).unwrap_or_default();
        let (de, una, b) = (suyo.clone(), id.clone(), base.clone());
        let mut tengo = en_el_disco(move || b.iguales_tengo_de(&una, &de))
            .await
            .map_err(de_dentro)?;
        // La primera va sin nada de dentro: hasta que contesta no se sabe si la ha aceptado, ni qué le falta.
        let mut entradas = Vec::new();
        for _ in 0..VUELTAS {
            let pide = Pide {
                id: id.clone(),
                nombre: nombre.clone(),
                archivos,
                vuelta: Vuelta { tengo, entradas },
            };
            let (dice, cuerpo) = linea.decir(CAMINO, &pide).await?;
            match dice {
                StatusCode::OK => {}
                StatusCode::ACCEPTED => return Ok(Dicho::Espera),
                StatusCode::GONE => return Ok(Dicho::NoQuiere),
                _ => return Ok(Dicho::NoEsta),
            }
            let suya: Vuelta = serde_json::from_slice(&cuerpo).map_err(|_| Fallo::NoContesta)?;
            if !self.es_mio(quien) {
                return Ok(Dicho::NoEsta);
            }
            let (de, una, b) = (suyo.clone(), id.clone(), base.clone());
            let llegan = suya.entradas.len();
            let (guardado, faltan) = en_el_disco(move || {
                let guardado = b.iguales_llega_de(&una, &de, &suya.entradas)?;
                Ok((guardado, b.iguales_para(&una, suya.tengo)?))
            })
            .await
            .map_err(de_dentro)?;
            if faltan.is_empty() && llegan < POR_ENVIO {
                return Ok(Dicho::Bien);
            }
            (tengo, entradas) = (guardado, faltan);
        }
        Ok(Dicho::Bien)
    }

    /// Pone aquí lo que falta. Lo que no se pueda ahora se queda para luego, y no para lo demás.
    async fn hacer(
        self: &Arc<Self>,
        base: &Store,
        carpeta: &CarpetaIgual,
        igualador: &Igualador,
        obra: &Obra,
        no_pasan: &BTreeMap<String, NoPasa>,
    ) -> Hecho {
        let mut hecho = Hecho::default();
        let de = igualador.clone();
        let tareas = en_el_disco(move || {
            let tareas = de.por_hacer()?;
            let muchos = de.se_quitan_muchos(&tareas)?;
            Ok((tareas, muchos))
        });
        let (mut tareas, muchos) = match tareas.await {
            Ok(tareas) => tareas,
            Err(e) => {
                hecho.marcha = Some(Marcha::Fallo(e));
                return hecho;
            }
        };
        if tareas.is_empty() {
            obra.quitarlos.store(false, Ordering::Release);
            return hecho;
        }
        if let Some((fuera, hay)) = muchos.filter(|_| !obra.quitarlos.load(Ordering::Acquire)) {
            tareas.retain(|t| t.entrada.cosa != Cosa::Nada);
            hecho.marcha = Some(Marcha::SeQuitanMuchos { fuera, hay });
        }
        let de = igualador.clone();
        let cuantas = tareas.len();
        match en_el_disco(move || de.quitar_enteras(tareas)).await {
            Ok(quedan) => {
                hecho.algo |= quedan.len() < cuantas;
                tareas = quedan;
            }
            Err(e) => {
                hecho.marcha = Some(Marcha::Fallo(e));
                return hecho;
            }
        }
        let falta = |t: &Tarea| {
            t.trae.as_deref().map_or(0, |b| {
                t.entrada.cosa.tamano().saturating_sub(disco::va_por(b))
            })
        };
        let sitios: HashMap<Huella, Sitio> = self.los_mios().into_iter().collect();
        let mut lineas: HashMap<String, Linea> = HashMap::new();
        // Los que han dejado de contestar: insistir archivo por archivo sería esperar por cada uno.
        let mut se_han_ido: BTreeSet<&str> = BTreeSet::new();
        let mut quedan: u64 = tareas.iter().map(falta).sum();
        for (i, tarea) in tareas.iter().enumerate() {
            let pesa = falta(tarea);
            let faltan = tareas.len() - i;
            let marcha = Marcha::Pasando {
                faltan,
                bytes: quedan,
            };
            // Con miles de archivos pequeños no se cuenta cada uno.
            if pesa > TROZO as u64 || i % 25 == 0 {
                self.contar_igual(base, carpeta, marcha, Some(no_pasan));
            }
            let entero = |b: &PathBuf| b.is_file() && pesa == 0;
            let baja = tarea.trae.clone().filter(|b| !entero(b));
            // Puede que ya esté aquí: otro igual acaba de llegar.
            let baja = baja.filter(|_| {
                igualador
                    .hay_que_traer(&tarea.entrada)
                    .is_ok_and(|t| t.is_some())
            });
            if let Some(baja) = baja {
                let libre = undaload_engines::salud::espacio_libre_bytes(&carpeta.ruta);
                if libre.is_some_and(|l| l < pesa.saturating_add(HOLGURA)) {
                    hecho.marcha = Some(Marcha::SinSitio { faltan: pesa });
                    continue;
                }
                let sitio = Huella::leer(&tarea.aparato)
                    .filter(|_| !se_han_ido.contains(tarea.aparato.as_str()))
                    .and_then(|h| Some((h, sitios.get(&h)?)));
                let Some((quien, sitio)) = sitio else {
                    hecho.marcha.get_or_insert(Marcha::SinNadie);
                    continue;
                };
                let linea = lineas.remove(&tarea.aparato).filter(Linea::sirve);
                match self
                    .traer(linea, &quien, sitio, &carpeta.id, tarea, &baja)
                    .await
                {
                    Ok(Some(linea)) => drop(lineas.insert(tarea.aparato.clone(), linea)),
                    // Allí ha cambiado: ya lo contará.
                    Ok(None) => continue,
                    Err(Fallo::Cortado | Fallo::NoContesta) => {
                        se_han_ido.insert(&tarea.aparato);
                        hecho.marcha.get_or_insert(Marcha::SinNadie);
                        continue;
                    }
                    Err(e) => {
                        hecho.marcha = Some(Marcha::Fallo(e.to_string()));
                        continue;
                    }
                }
            }
            quedan = quedan.saturating_sub(pesa);
            let (de, una) = (igualador.clone(), tarea.clone());
            match en_el_disco(move || de.hacer(&una)).await {
                Ok(Fin::Hecha | Fin::Doble) => hecho.algo = true,
                Ok(Fin::HaCambiado) => hecho.ha_cambiado = true,
                Err(e) => hecho.marcha = Some(Marcha::Fallo(e)),
            }
        }
        obra.quitarlos.store(false, Ordering::Release);
        hecho
    }

    /// Trae un archivo a la carpeta de paso, desde donde se quedó. Da la conexión, que sirve para el siguiente; nada, si en
    /// el otro Mac ya no es el mismo.
    async fn traer(
        &self,
        linea: Option<Linea>,
        quien: &Huella,
        sitio: &Sitio,
        id: &str,
        tarea: &Tarea,
        baja: &Path,
    ) -> Result<Option<Linea>, Fallo> {
        let mut linea = match linea {
            Some(linea) => linea,
            None => Linea::abrir(&self.identidad, sitio, Some(*quien)).await?,
        };
        let mide = tarea.entrada.cosa.tamano();
        let mut va = disco::va_por(baja);
        if va > mide {
            let _ = tokio::fs::remove_file(baja).await;
            va = 0;
        }
        let pide = serde_json::to_vec(&Trae {
            id: id.to_owned(),
            ruta: tarea.entrada.ruta.clone(),
            suma: tarea.entrada.cosa.suma().unwrap_or_default().to_owned(),
            desde: va,
        })
        .map_err(|e| Fallo::por_dentro("no se pudo pedir un archivo", e))?;
        let largo = pide.len() as u64;
        let pedido = linea.pedir(CAMINO_TRAER, "application/json", largo, lleno(pide));
        let r = tokio::time::timeout(PLAZO_TROZO, pedido).await;
        let r = r.map_err(|_| Fallo::NoContesta)??;
        if r.status() != StatusCode::OK {
            return Ok(None);
        }
        let mut cuerpo = r.into_body();
        let (manda, mut recibe) = mpsc::channel::<Bytes>(8);
        let ruta = baja.to_owned();
        let escribe = tokio::task::spawn_blocking(move || {
            let mut archivo = std::fs::File::options()
                .create(true)
                .append(true)
                .open(&ruta)?;
            while let Some(trozo) = recibe.blocking_recv() {
                archivo.write_all(&trozo)?;
            }
            Ok::<_, std::io::Error>(())
        });
        let mut faltan = mide - va;
        let mut fin = Ok(());
        while faltan > 0 {
            let trozo = match tokio::time::timeout(PLAZO_TROZO, cuerpo.frame()).await {
                Ok(Some(Ok(trozo))) => trozo,
                _ => {
                    fin = Err(Fallo::Cortado);
                    break;
                }
            };
            let Ok(datos) = trozo.into_data() else {
                continue;
            };
            // Ni un byte más de los que dijo.
            let Some(quedan) = faltan.checked_sub(datos.len() as u64) else {
                fin = Err(Fallo::Cortado);
                break;
            };
            faltan = quedan;
            if manda.send(datos).await.is_err() {
                break;
            }
        }
        drop(manda);
        match escribe.await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => return Err(Fallo::Otro(frase(&e))),
            Err(e) => return Err(Fallo::por_dentro("no se pudo guardar un archivo", e)),
        }
        fin.map(|()| Some(linea))
    }
}

/// En qué ha quedado una ronda.
#[derive(Default)]
struct Hecho {
    /// Se ha puesto o quitado algo.
    algo: bool,
    /// Aquí había otra cosa de la que se creía.
    ha_cambiado: bool,
    /// Lo que hay que decir, si no ha ido todo bien.
    marcha: Option<Marcha>,
}

impl Hecho {
    fn sin_problemas(&self) -> bool {
        !self.ha_cambiado && self.marcha.is_none()
    }
}

/// Apunta dónde cambia algo. Lo de la carpeta de paso es de aquí, y no cuenta.
fn vigilar(igualador: &Igualador, obra: &Arc<Obra>) -> Option<Vigilante> {
    let raiz = igualador.raiz().ruta().to_owned();
    let (obra, de) = (Arc::downgrade(obra), raiz.clone());
    let avisar = move |cambios: Vec<fsevents::Cambio>| {
        let Some(obra) = obra.upgrade() else {
            return;
        };
        let mut hay = false;
        let mut en = cogido(&obra.cambios);
        for c in cambios {
            let dentro = c.carpeta.strip_prefix(&de).ok().and_then(Path::to_str);
            let Some(dentro) = dentro.filter(|_| !c.entera) else {
                *en = None;
                hay = true;
                continue;
            };
            if dentro.split('/').next() == Some(disco::DE_PASO) {
                continue;
            }
            hay = true;
            if let Some(cuales) = en.as_mut() {
                cuales.insert(dentro.nfc().collect());
            }
        }
        drop(en);
        if hay {
            obra.aviso.notify_one();
        }
    };
    bien(fsevents::vigilar(&[raiz], fsevents::ahora(), avisar))
}

fn soltar_en_el_disco(base: &Store, carpeta: &CarpetaIgual) {
    if let Ok(raiz) = Raiz::nueva(&carpeta.ruta)
        && disco::es_ella(&raiz, &carpeta.id)
    {
        undaload_engines::iguales::soltar(base, &carpeta.id, &raiz);
    }
}

/// Por qué no puede ser una carpeta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoVale {
    /// No está, o no se puede escribir en ella.
    NoSePuede,
    /// Es la personal, una del sistema o un disco entero.
    Demasiado,
    /// Está dentro de otra que ya es igual, o la tiene dentro.
    YaEsta,
    /// Ese Mac no es de la persona.
    NoEsMio,
}

/// ¿Se puede tener igual en otro Mac? `ya` son las que lo son.
fn vale(ruta: &Path, ya: &[CarpetaIgual]) -> Result<Raiz, NoVale> {
    let raiz = Raiz::nueva(ruta).map_err(|_| NoVale::NoSePuede)?;
    let ruta = raiz.ruta();
    let casa = std::env::var_os("HOME").map(PathBuf::from);
    let casa = casa.and_then(|c| c.canonicalize().ok());
    let de_la_casa = casa.as_deref().is_some_and(|c| {
        // Dentro de la Biblioteca de macOS cada programa guarda lo suyo de este Mac.
        c.starts_with(ruta) || ruta.starts_with(c.join("Library"))
    });
    let del_sistema = [
        "/System",
        "/Library",
        "/Applications",
        "/usr",
        "/bin",
        "/sbin",
        "/etc",
        "/private/etc",
    ];
    let disco = ruta
        .parent()
        .is_none_or(|p| p == Path::new("/Volumes") || p == Path::new("/"));
    if de_la_casa || disco || del_sistema.iter().any(|s| ruta.starts_with(s)) {
        return Err(NoVale::Demasiado);
    }
    let choca = |c: &CarpetaIgual| ruta.starts_with(&c.ruta) || c.ruta.starts_with(ruta);
    if ya.iter().any(choca) {
        return Err(NoVale::YaEsta);
    }
    Ok(raiz)
}

impl Vecindad {
    /// Para enterarse de cómo van las carpetas iguales.
    #[must_use]
    pub fn mirar_iguales(&self) -> watch::Receiver<Iguales> {
        self.0.iguales.foto.subscribe()
    }

    /// Vuelve a mirar todas enteras. macOS avisa de lo que cambia, pero con el Mac ocupado puede tardar un rato.
    pub fn revisar_iguales(&self) {
        for obra in cogido(&self.0.iguales.obras).values() {
            *cogido(&obra.cambios) = None;
            obra.aviso.notify_one();
        }
    }

    /// Propone a otro Mac de la persona tener esta carpeta igual. No sale nada de ella hasta que allí se acepte.
    ///
    /// # Errors
    /// Si esa carpeta no puede ser, o ese Mac no es de la persona.
    pub fn tener_igual(&self, con: &Huella, ruta: &Path) -> Result<String, NoVale> {
        self.poner_igual(crate::escucha::al_azar(), con, ruta)
    }

    /// Acepta la que propone otro, en esta carpeta de aquí. Si ya tiene algo, se juntan: no se quita nada de ninguna.
    ///
    /// # Errors
    /// Si esa carpeta no puede ser, o ya no se propone.
    pub fn aceptar_igual(&self, id: &str, ruta: &Path) -> Result<(), NoVale> {
        let de = {
            let foto = self.0.iguales.foto.borrow();
            foto.propuestas.iter().find(|p| p.id == id).map(|p| p.de)
        };
        let de = de.ok_or(NoVale::NoEsMio)?;
        self.poner_igual(id.to_owned(), &de, ruta).map(|_| ())
    }

    fn poner_igual(&self, id: String, con: &Huella, ruta: &Path) -> Result<String, NoVale> {
        let base = self.0.base().filter(|_| self.0.es_mio(con));
        let base = base.ok_or(NoVale::NoEsMio)?;
        let ya = base.carpetas_iguales().map_err(|_| NoVale::NoSePuede)?;
        // La misma, también con otro Mac.
        let misma = Raiz::nueva(ruta).ok();
        let misma = ya
            .iter()
            .find(|c| misma.as_ref().is_some_and(|m| m.ruta() == c.ruta));
        let con = con.to_string();
        let carpeta = match misma {
            Some(c) if c.aparatos.contains(&con) || c.id != id && ya.iter().any(|o| o.id == id) => {
                return Err(NoVale::YaEsta);
            }
            Some(c) => {
                let mut c = c.clone();
                c.aparatos.push(con);
                c
            }
            None => {
                let raiz = vale(ruta, &ya)?;
                disco::marcar(&raiz, &id).map_err(|_| NoVale::NoSePuede)?;
                CarpetaIgual {
                    id,
                    ruta: raiz.ruta().to_owned(),
                    aparatos: vec![con],
                    dobles: Vec::new(),
                    en_pausa: false,
                }
            }
        };
        base.guardar_carpeta_igual(&carpeta)
            .map_err(|_| NoVale::NoSePuede)?;
        let (id, corte) = (carpeta.id.clone(), self.0.corte());
        self.0.empezar_igual(&base, carpeta, &corte);
        Ok(id)
    }

    /// No se quiere la que propone otro. Se le dice la próxima vez que pregunte.
    pub fn no_quiero_igual(&self, id: &str) {
        self.dejar_igual(id);
    }

    /// Deja de ser igual a ninguna. Los archivos se quedan en los dos, cada uno por su lado.
    pub fn dejar_igual(&self, id: &str) {
        let Some(base) = self.0.base() else {
            return;
        };
        let obra = cogido(&self.0.iguales.obras).remove(id);
        if let Some(obra) = obra {
            obra.corte.cancel();
        }
        if let Ok(Some(carpeta)) = base.carpeta_igual(id) {
            soltar_en_el_disco(&base, &carpeta);
        }
        bien(base.soltar_carpeta_igual(id));
        self.0.quitar_de_la_foto(id);
    }

    /// La para o la sigue.
    pub fn parar_igual(&self, id: &str, si: bool) {
        let Some(base) = self.0.base() else {
            return;
        };
        if let Ok(Some(mut carpeta)) = base.carpeta_igual(id) {
            carpeta.en_pausa = si;
            bien(base.guardar_carpeta_igual(&carpeta));
            self.0.empezar_igual(&base, carpeta, &self.0.corte());
        }
    }

    /// En el otro se han quitado muchos. Con `si`, se quitan también aquí y van a la Papelera; si no, vuelven allí.
    pub fn quitarlos_tambien(&self, id: &str, si: bool) {
        let obra = cogido(&self.0.iguales.obras).get(id).cloned();
        let (Some(obra), Some(base)) = (obra, self.0.base()) else {
            return;
        };
        if si {
            obra.quitarlos.store(true, Ordering::Release);
        } else {
            let mio = self.0.identidad.huella().to_string();
            let ahora = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
            let ahora = ahora.unwrap_or_default().as_secs();
            bien(base.iguales_que_vuelvan(id, &mio, ahora));
            obra.contar.store(true, Ordering::Release);
        }
        obra.aviso.notify_one();
    }
}
