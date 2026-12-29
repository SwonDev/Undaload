//! «¿Dónde salía aquello?»: libros, PDF, subtítulos, fotos y conversaciones, buscados por lo que dicen y por lo que
//! significa, con el sitio exacto.
//!
//! El texto de los libros sale de lo que ya se ha leído por dentro, y el modelo es el que ya usa la app: aquí no se
//! baja nada ni sale nada del Mac. Se prepara en un hilo aparte, cuando no hay nadie delante y con corriente, y sin
//! nada que preparar ese hilo no despierta. Lo de adultos, lo escondido y lo privado no entra; y como puede pasar a
//! serlo después, se vuelve a mirar al enseñarlo.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use rune::{Icon, Tx};
use undaload_brain::assistant::Decision;
use undaload_brain::biblioteca::lo_que_recuerda;
use undaload_brain::significado::Significado;
use undaload_engines::componentes::leer_energia;
use undaload_engines::recuerdos::partir::{
    self, de_conversacion, de_foto, formatear_segundo, leer_subtitulos, los_del_video,
    partir_documento,
};
use undaload_engines::recuerdos::{
    ClaveFuente, HalladoRecuerdo, Recuerdos, RegistroFuente, ResumenRecuerdos, TipoFuente,
    TrozoNuevo,
};
use undaload_engines::textos::Textos;

use crate::biblioteca::{Clase, Ficha, filas_por_id};
use crate::icons;
use crate::perezosa::Perezosa;
use crate::runtime::{Buzon, Evento};
use crate::state::{Fila, Mensaje, Pantalla, Rol, State};

/// Los que se piden al modelo de una vez: unas décimas. Entre uno y otro se mira si ha vuelto alguien.
const LOTE: usize = 8;
/// Con alguien delante o sin corriente, cada cuánto se vuelve a mirar. Solo mientras falte algo.
const ESPERA: Duration = Duration::from_secs(30);
/// Preguntar por la batería abre un programa: vale un rato.
const ENERGIA: Duration = Duration::from_secs(60);
/// Cada cuánto se cuenta por dónde va.
const CONTAR: Duration = Duration::from_secs(5);
/// Cada cuánto se repasa la Biblioteca entera, como mucho.
const REPASO: Duration = Duration::from_secs(20);
/// Fallos seguidos del modelo tras los que se deja para otra vez que se abra la app.
const FALLOS: u8 = 3;
/// Lo que se espera a que se acabe de escribir antes de preguntarle al modelo.
const ESCRIBIENDO: Duration = Duration::from_millis(300);
/// Con menos letras saldría casi todo.
const LETRAS: usize = 3;
textos! { /// Cómo empieza lo que contesta Undine: sigue el título de dónde sale.
const SALE_EN: &str = t!("Sale en «"); }

/// Lo que sigue a «Sale en», se dijera en el idioma que se dijera: una conversación de otro día puede ser de antes de
/// cambiarlo.
pub(crate) fn tras_sale_en(dicho: &str) -> Option<&str> {
    let en_cada_uno = undaload_idioma::Idioma::TODOS.into_iter();
    en_cada_uno
        .map(|i| undaload_idioma::con(i, || *SALE_EN))
        .find_map(|principio| dicho.strip_prefix(principio))
}

/// Dónde se ha preguntado.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origen {
    Paleta,
    Biblioteca,
    /// En ese mensaje, de esa conversación.
    Asistente {
        vuelta: u64,
        i: usize,
    },
}

impl Origen {
    fn cuantos(self) -> usize {
        match self {
            Self::Paleta => 5,
            Self::Asistente { .. } => 6,
            Self::Biblioteca => 100,
        }
    }
}

/// Un sitio hallado, como se enseña.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sale {
    pub tipo: TipoFuente,
    pub clave: String,
    pub elemento: Option<i64>,
    pub sitio: u32,
    pub titulo: String,
    pub trozo: String,
    /// «Página 12», «1:12».
    pub donde: String,
    /// Lleva las palabras escritas, y no solo algo que significa lo mismo.
    pub literal: bool,
    pub buscado: String,
}

impl Sale {
    pub fn icono(&self) -> &'static Icon {
        match self.tipo {
            TipoFuente::Libro => &icons::LIBRO,
            TipoFuente::Pdf => &icons::DOCUMENTO,
            TipoFuente::Subtitulo => &icons::PELICULA,
            TipoFuente::Foto => &icons::IMAGEN,
            TipoFuente::Conversacion => &icons::ASISTENTE,
        }
    }
}

/// Lo que cuenta el trabajo de fondo.
#[derive(Debug)]
pub enum Noticia {
    Resumen(ResumenRecuerdos),
    Hallados {
        origen: Origen,
        numero: u64,
        hallados: Vec<HalladoRecuerdo>,
        /// Ya no llegará nada más.
        fin: bool,
    },
}

/// Lo último que se ha buscado en un sitio, y lo que ha salido.
#[derive(Debug, Default)]
pub struct Buscado {
    numero: u64,
    pub texto: String,
    pub hallados: Vec<HalladoRecuerdo>,
}

#[derive(Debug, Default)]
pub struct Estado {
    db: Option<Arc<Perezosa<Recuerdos>>>,
    obrero: Option<Sender<Encargo>>,
    /// Se está viendo algo o el modelo trabaja para la persona: lo de fondo espera.
    en_uso: Arc<AtomicBool>,
    /// El número de lo último que se ha escrito: lo de antes ya no hace falta.
    escrito: Arc<AtomicU64>,
    /// Con qué se hizo el último repaso, y cuándo.
    huella: Option<u64>,
    repasado: Option<Instant>,
    /// Hay que volver a repasar.
    sucio: bool,
    pub resumen: ResumenRecuerdos,
    pub paleta: Buscado,
    pub biblioteca: Buscado,
}

#[derive(Clone, Debug, Hash)]
enum Que {
    Documento(TipoFuente),
    Subtitulos(PathBuf),
    Foto { titulo: String, ve: Vec<String> },
    Conversacion,
}

/// Algo que puede estar en el índice.
#[derive(Clone, Debug, Hash)]
struct Fuente {
    clave: String,
    elemento: Option<i64>,
    modificado: i64,
    tamano: u64,
    que: Que,
}

impl Fuente {
    fn tipo(&self) -> TipoFuente {
        match &self.que {
            Que::Documento(tipo) => *tipo,
            Que::Subtitulos(_) => TipoFuente::Subtitulo,
            Que::Foto { .. } => TipoFuente::Foto,
            Que::Conversacion => TipoFuente::Conversacion,
        }
    }

    fn clave(&self) -> ClaveFuente {
        ClaveFuente {
            tipo: self.tipo(),
            clave: self.clave.clone(),
        }
    }
}

enum Encargo {
    PonerAlDia {
        sabidas: Vec<TipoFuente>,
        faena: Faena,
    },
    Vaciar,
}

/// Lo que hay que preparar y con qué.
#[derive(Default)]
struct Faena {
    fuentes: Vec<Fuente>,
    /// Cuántas se han mirado ya.
    miradas: usize,
    textos: Option<Arc<Perezosa<Textos>>>,
    conversaciones: Option<PathBuf>,
    significado: Option<Significado>,
    /// Los subtítulos de cada carpeta por la que se ha pasado.
    subtitulos: HashMap<PathBuf, Option<Vec<PathBuf>>>,
    fallos: u8,
}

/// La base. La abre quien la usa, que la crea si no la hay.
fn la_base(s: &mut State) -> Arc<Perezosa<Recuerdos>> {
    let ruta = || s.entorno.junto_a_ajustes("recuerdos.db");
    let nueva = || {
        Perezosa::nueva("recuerdos", ruta(), |ruta| match ruta {
            Some(ruta) => Recuerdos::abrir(ruta),
            None => Recuerdos::en_memoria(),
        })
    };
    Arc::clone(s.recuerdos.db.get_or_insert_with(nueva))
}

/// La base, solo si ya la hay.
fn base_que_haya(s: &mut State) -> Option<Arc<Perezosa<Recuerdos>>> {
    let ruta = s.entorno.junto_a_ajustes("recuerdos.db");
    if s.recuerdos.db.is_none() && !ruta.is_some_and(|r| r.is_file()) {
        return None;
    }
    Some(la_base(s))
}

fn obrero(s: &mut State) -> Option<Sender<Encargo>> {
    if s.recuerdos.obrero.is_none() {
        let base = la_base(s);
        let en_uso = Arc::clone(&s.recuerdos.en_uso);
        let libre = Arc::clone(&en_uso);
        let ruta = s.entorno.junto_a_ajustes("recuerdos.db");
        let (buzon, hilos) = (s.entorno.buzon(), s.entorno.runtime.handle().clone());
        let taller = move |db| Taller {
            db,
            ruta,
            buzon,
            hilos,
            en_uso,
            a_solas: Box::new(move || {
                !libre.load(Ordering::Relaxed) && !crate::fuera::hay_alguien()
            }),
            energia: None,
            contado: None,
            faena: None,
        };
        let (envio, recibo) = channel();
        let hilo = std::thread::Builder::new().name("recuerdos".into());
        match hilo.spawn(move || {
            // Antes de ponerse el último de la cola: puede haber una búsqueda esperando a que se abra.
            let Some(db) = base.usar() else { return };
            de_fondo();
            taller(db).trabajar(&recibo);
        }) {
            Ok(_) => s.recuerdos.obrero = Some(envio),
            Err(e) => undaload_sistema::diario::anotar("recuerdos", e),
        }
    }
    s.recuerdos.obrero.clone()
}

/// macOS atiende antes a todo lo demás.
fn de_fondo() {
    // SAFETY: solo cambia este hilo, y no recibe punteros.
    unsafe { libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_BACKGROUND, 0) };
}

/// Una vuelta de la interfaz.
pub(crate) fn latir(s: &mut State) {
    let viendo = s.viendo.as_ref().is_some_and(|v| !v.es_musica());
    let en_uso = viendo || s.pensando || s.hueco.hace_sitio();
    s.recuerdos.en_uso.store(en_uso, Ordering::Relaxed);
    let hace_poco = |c: Instant| c.elapsed() < REPASO;
    if s.recuerdos.sucio && !s.recuerdos.repasado.is_some_and(hace_poco) {
        (s.recuerdos.sucio, s.recuerdos.repasado) = (false, Some(Instant::now()));
        repasar(s);
    }
}

/// Ha cambiado lo que hay. Se repasa dentro de un rato: mientras se baja o se habla cambia a cada momento.
pub fn poner_al_dia(s: &mut State) {
    s.recuerdos.sucio = true;
}

/// Ha cambiado lo que puede estar: se repasa ya.
pub(crate) fn poner_al_dia_ya(s: &mut State) {
    (s.recuerdos.sucio, s.recuerdos.repasado) = (true, None);
}

/// Mira qué puede estar: lo que sobra sale, y lo que falta se prepara a ratos.
fn repasar(s: &mut State) {
    if !s.preferencias.leer_por_dentro {
        return;
    }
    // Hasta que no se sabe todo lo que hay de una clase no se quita nada de ella.
    let mut sabidas = Vec::new();
    if s.biblioteca.cargada {
        sabidas.extend([
            TipoFuente::Libro,
            TipoFuente::Pdf,
            TipoFuente::Subtitulo,
            TipoFuente::Foto,
        ]);
    }
    if s.conversaciones.se_saben_todas() {
        sabidas.push(TipoFuente::Conversacion);
    }
    if sabidas.is_empty() {
        return;
    }
    let fuentes = las_que_pueden(s);
    let significado = s.entorno.significado_instalado();
    let mut huella = DefaultHasher::new();
    (&fuentes, &sabidas, significado.is_some()).hash(&mut huella);
    let huella = huella.finish();
    if s.recuerdos.huella == Some(huella) {
        return;
    }
    let Some(obrero) = obrero(s) else { return };
    s.recuerdos.huella = Some(huella);
    let faena = Faena {
        fuentes,
        textos: Some(crate::biblioteca::textos::el_indice(s)),
        conversaciones: s.entorno.junto_a_ajustes(crate::conversaciones::CARPETA),
        significado,
        ..Faena::default()
    };
    if obrero.send(Encargo::PonerAlDia { sabidas, faena }).is_err() {
        // No pudo abrir la base: en el próximo repaso se prueba otra vez.
        (s.recuerdos.obrero, s.recuerdos.huella) = (None, None);
    }
}

/// Se ha acabado de leer lo que faltaba por dentro: hay texto nuevo que preparar.
pub(crate) fn han_leido(s: &mut State) {
    s.recuerdos.huella = None;
    poner_al_dia(s);
}

/// Tira todo lo preparado: la persona ha apagado leer por dentro.
pub fn vaciar(s: &mut State) {
    let r = &mut s.recuerdos;
    r.huella = None;
    r.resumen = ResumenRecuerdos::default();
    (r.paleta, r.biblioteca) = Default::default();
    if let Some(obrero) = &s.recuerdos.obrero {
        let _ = obrero.send(Encargo::Vaciar);
    } else if let Some(db) = base_que_haya(s) {
        s.entorno.en_fila(move || {
            if let Some(Err(e)) = db.usar().map(|db| db.vaciar()) {
                undaload_sistema::diario::anotar("recuerdos", e);
            }
        });
    }
}

/// Las conversaciones que se borran no dejan nada aquí. Va detrás de borrar sus archivos.
pub(crate) fn olvidar_conversaciones(s: &mut State, ids: Vec<String>) {
    s.recuerdos.huella = None;
    let Some(db) = base_que_haya(s) else { return };
    s.entorno.en_fila(move || {
        let Some(db) = db.usar() else { return };
        for id in ids {
            if let Err(e) = db.olvidar(TipoFuente::Conversacion, &id) {
                undaload_sistema::diario::anotar("recuerdos", e);
            }
        }
    });
}

/// Qué puede estar: nada de adultos, escondido, privado, tirado ni sin analizar.
fn las_que_pueden(s: &State) -> Vec<Fuente> {
    let filas = filas_por_id(s);
    let mut todas: Vec<Fuente> = s
        .biblioteca
        .fichas
        .iter()
        .filter(|f| !f.e.en_nube && !f.e.paquete && puede_salir(s, &filas, f))
        .filter_map(|f| {
            let que = match f.l.clase {
                Clase::Libros | Clase::Documentos => {
                    let extension = f.e.ruta.extension().unwrap_or_default();
                    Que::Documento(if extension.eq_ignore_ascii_case("pdf") {
                        TipoFuente::Pdf
                    } else {
                        TipoFuente::Libro
                    })
                }
                Clase::Peliculas | Clase::Series | Clase::Videos => {
                    Que::Subtitulos(f.e.ruta.clone())
                }
                Clase::Imagenes => {
                    // Sin haberla mirado solo se sabría su nombre, que ya se busca.
                    let ve = f.l.dice.as_ref().map(|d| d.ve.clone());
                    Que::Foto {
                        titulo: crate::fuera::titulo_de(f),
                        ve: ve.filter(|ve| !ve.is_empty())?,
                    }
                }
                _ => return None,
            };
            Some(Fuente {
                clave: f.e.id.to_string(),
                elemento: Some(f.e.id),
                modificado: f.e.modificado,
                tamano: f.e.tamano,
                que,
            })
        })
        .collect();
    todas.extend(s.conversaciones.lista.iter().map(|c| Fuente {
        clave: c.id.clone(),
        elemento: None,
        modificado: c.tocada,
        tamano: c.preguntas as u64,
        que: Que::Conversacion,
    }));
    todas
}

fn puede_salir(s: &State, filas: &HashMap<String, Fila>, f: &Ficha) -> bool {
    let nombre = f.e.ruta.file_name().unwrap_or_default();
    !s.preferencias.biblioteca.ocultas.contains(f.l.clase.id())
        && !nombre.to_string_lossy().starts_with('.')
        // Se le puede pasar a un modelo de Internet: lo de adultos no va, tampoco si se nombra fuera.
        && crate::fuera::se_puede(s, filas, f, false)
}

/// Busca `texto`: primero lo que lo dice tal cual, que es inmediato, y después lo que significa lo mismo.
pub fn buscar(s: &mut State, origen: Origen, texto: &str) {
    let texto = texto.trim().to_owned();
    let numero = s.entorno.numero();
    let nuevo = |texto: &str| Buscado {
        numero,
        texto: texto.to_owned(),
        hallados: Vec::new(),
    };
    match origen {
        Origen::Paleta => s.recuerdos.paleta = nuevo(&texto),
        Origen::Biblioteca => s.recuerdos.biblioteca = nuevo(&texto),
        Origen::Asistente { .. } => {}
    }
    let escribe = !matches!(origen, Origen::Asistente { .. });
    if escribe {
        s.recuerdos.escrito.store(numero, Ordering::Relaxed);
    }
    let letras = texto.chars().filter(|c| c.is_alphanumeric()).count();
    if letras < LETRAS || !s.preferencias.leer_por_dentro {
        return;
    }
    let Some(db) = base_que_haya(s) else { return };
    let significado = s
        .entorno
        .significado_instalado()
        .filter(|m| !s.hueco.hace_sitio() && merece_la_pena(origen, &texto, m.en_marcha()));
    let escrito = Arc::clone(&s.recuerdos.escrito);
    let buzon = s.entorno.buzon();
    let cuantos = origen.cuantos();
    s.entorno.runtime.spawn(async move {
        let limpio = lo_que_recuerda(&texto).unwrap_or_else(|| texto.clone());
        let en_la_base = move |vector: Option<Vec<f32>>| {
            let (db, limpio) = (Arc::clone(&db), limpio.clone());
            tokio::task::spawn_blocking(move || {
                let Some(db) = db.usar() else {
                    return Vec::new();
                };
                db.buscar(&limpio, vector.as_deref(), cuantos)
                    .unwrap_or_else(|e| {
                        undaload_sistema::diario::anotar("recuerdos", e);
                        Vec::new()
                    })
            })
        };
        let enviar = |hallados, fin| {
            buzon.enviar(Evento::Recuerdos(Noticia::Hallados {
                origen,
                numero,
                hallados,
                fin,
            }));
        };
        let a_la_letra = en_la_base(None).await.unwrap_or_default();
        let Some(significado) = significado else {
            return enviar(a_la_letra, true);
        };
        enviar(a_la_letra.clone(), false);
        if escribe {
            tokio::time::sleep(ESCRIBIENDO).await;
            if escrito.load(Ordering::Relaxed) != numero {
                return;
            }
        }
        let hallados = match significado.vector_consulta(&texto).await {
            Ok(vector) => en_la_base(Some(vector)).await.unwrap_or_default(),
            Err(e) => {
                undaload_sistema::diario::anotar("recuerdos", e);
                a_la_letra
            }
        };
        enviar(hallados, true);
    });
}

/// Lo que dice de parecido a `que` un libro o un PDF, para preguntarle por él. Nada si no está en la Biblioteca o no se
/// lee por dentro.
pub(crate) fn parecidos(
    s: &mut State,
    ruta: &Path,
    que: &str,
) -> Option<impl Future<Output = Vec<String>> + Send + 'static> {
    /// Trozos de unas mil letras: con más, los de siempre se quedarían sin sitio.
    const TROZOS: usize = 8;
    /// Con el modelo de significado parado, lo que tarda en arrancar.
    const PLAZO: Duration = Duration::from_secs(10);
    if que.is_empty() || !s.preferencias.leer_por_dentro {
        return None;
    }
    let id = s.biblioteca.fichas.iter().find(|f| f.e.ruta == ruta)?.e.id;
    let db = base_que_haya(s)?;
    let significado = s
        .entorno
        .significado_instalado()
        .filter(|_| !s.hueco.hace_sitio())?;
    let que = que.to_owned();
    Some(async move {
        let Ok(Ok(vector)) = tokio::time::timeout(PLAZO, significado.vector_consulta(&que)).await
        else {
            return Vec::new();
        };
        let hay = tokio::task::spawn_blocking(move || {
            let db = db.usar();
            db.map_or_else(|| Ok(Vec::new()), |db| db.parecidos_en(id, &vector, TROZOS))
        })
        .await;
        match hay {
            Ok(Ok(hay)) => hay.into_iter().map(|(_, dice)| dice).collect(),
            Ok(Err(e)) => {
                undaload_sistema::diario::anotar("recuerdos", e);
                Vec::new()
            }
            Err(_) => Vec::new(),
        }
    })
}

/// ¿Hay que preguntarle al modelo? Una palabra suelta se busca tal cual, y en la paleta casi todo son órdenes: por
/// ellas no se pone en marcha.
fn merece_la_pena(origen: Origen, texto: &str, en_marcha: bool) -> bool {
    let palabras = texto.split_whitespace().count();
    match origen {
        Origen::Asistente { .. } => true,
        Origen::Biblioteca => palabras > 1,
        Origen::Paleta => palabras > 2 || palabras > 1 && en_marcha,
    }
}

pub(crate) fn recibir(s: &mut State, noticia: Noticia) {
    match noticia {
        Noticia::Resumen(resumen) => {
            if s.preferencias.leer_por_dentro {
                s.recuerdos.resumen = resumen;
            }
        }
        Noticia::Hallados {
            origen,
            numero,
            hallados,
            fin,
        } => {
            let suyo = match origen {
                Origen::Paleta => &mut s.recuerdos.paleta,
                Origen::Biblioteca => &mut s.recuerdos.biblioteca,
                Origen::Asistente { vuelta, i } => return contestar(s, vuelta, i, &hallados, fin),
            };
            if suyo.numero == numero {
                suyo.hallados = hallados;
            }
        }
    }
}

/// Lo que se puede enseñar de eso ahora mismo, haya cambiado lo que haya cambiado desde que se preparó.
#[must_use]
pub fn se_ensena(s: &State, buscado: &str, hallados: &[HalladoRecuerdo]) -> Vec<Sale> {
    if hallados.is_empty() {
        return Vec::new();
    }
    let filas = filas_por_id(s);
    let titulo = |h: &HalladoRecuerdo| match h.elemento {
        Some(id) => {
            let f = s.biblioteca.ficha(id)?;
            puede_salir(s, &filas, f).then(|| crate::fuera::titulo_de(f))
        }
        None if s.preferencias.privada => None,
        None => {
            let suya = s.conversaciones.lista.iter().find(|c| c.id == h.clave)?;
            Some(suya.titulo.clone())
        }
    };
    hallados
        .iter()
        .filter_map(|h| {
            Some(Sale {
                tipo: h.tipo,
                clave: h.clave.clone(),
                elemento: h.elemento,
                sitio: h.sitio,
                titulo: titulo(h)?,
                trozo: h.trozo.clone(),
                donde: donde(h),
                literal: h.literal,
                buscado: lo_que_recuerda(buscado).unwrap_or_else(|| buscado.to_owned()),
            })
        })
        .collect()
}

fn donde(h: &HalladoRecuerdo) -> String {
    let aqui = match h.tipo {
        TipoFuente::Pdf => tf!("Página {}", h.sitio + 1),
        TipoFuente::Libro if h.sitio > 0 => tf!("Parte {}", h.sitio + 1),
        TipoFuente::Libro => t!("Libro").to_owned(),
        TipoFuente::Subtitulo => formatear_segundo(h.sitio),
        TipoFuente::Foto => t!("Foto").to_owned(),
        TipoFuente::Conversacion => t!("Conversación").to_owned(),
    };
    match h.mas_sitios {
        0 => aqui,
        n => tf!("{aqui} · {n} más"),
    }
}

/// Abre uno por su sitio: esa página, ese segundo, esa foto o ese mensaje.
pub fn abrir(s: &mut State, h: &Sale, tx: &mut Tx) {
    let Some(id) = h.elemento else {
        s.ir_a(Pantalla::Asistente);
        crate::conversaciones::abrir_por(s, &h.clave, h.sitio as usize);
        return;
    };
    let Some(f) = s.biblioteca.ficha(id) else {
        return;
    };
    let (ruta, descarga) = (f.e.ruta.clone(), f.e.descarga.clone());
    match h.tipo {
        TipoFuente::Subtitulo => {
            crate::reproduccion::ver_en_segundo(s, descarga.as_deref(), &ruta, h.sitio);
        }
        TipoFuente::Libro | TipoFuente::Pdf => {
            // Si no lleva lo escrito se busca cómo lo dice él.
            let que = if h.literal {
                h.buscado.clone()
            } else {
                let suyas: Vec<&str> = h.trozo.split_whitespace().take(5).collect();
                suyas.join(" ")
            };
            s.visor.por_buscar = Some((ruta, que, h.sitio));
            crate::biblioteca::acciones::abrir(s, &[id], tx);
        }
        TipoFuente::Foto | TipoFuente::Conversacion => {
            crate::biblioteca::acciones::abrir(s, &[id], tx);
        }
    }
}

/// Undine contesta con lo que se tiene, si lo dicho pregunta por algo que se recuerda. Dice si se ha puesto a ello.
pub(crate) fn preguntado(s: &mut State, texto: &str) -> bool {
    if lo_que_recuerda(texto).is_none() || !s.preferencias.leer_por_dentro {
        return false;
    }
    if base_que_haya(s).is_none() {
        return false;
    }
    crate::runtime::dice_la_persona(s, texto);
    let origen = Origen::Asistente {
        vuelta: s.mensajes.vuelta(),
        i: s.mensajes.len(),
    };
    s.mensajes
        .push(Mensaje::nuevo(Rol::Asistente, t!("Miro en lo tuyo…")));
    buscar(s, origen, texto);
    true
}

fn contestar(s: &mut State, vuelta: u64, i: usize, hallados: &[HalladoRecuerdo], fin: bool) {
    // Puede haberse abierto otra conversación.
    if s.mensajes.vuelta() != vuelta || s.mensajes.get(i).is_none_or(|m| m.rol != Rol::Asistente) {
        return;
    }
    let Some(texto) = i.checked_sub(1).and_then(|antes| s.mensajes.get(antes)) else {
        return;
    };
    let salen = se_ensena(s, &texto.texto.clone(), hallados);
    if salen.is_empty() {
        if !fin {
            return;
        }
        // No está en lo suyo: puede que pregunte por otra cosa.
        if s.mensajes.len() == i + 1 && !s.pensando {
            s.mensajes.truncate(i);
            crate::hueco::preguntar(s, i - 1);
        } else if let Some(m) = s.mensajes.get_mut(i) {
            m.texto = t!("No lo encuentro en lo tuyo.").to_owned();
        }
        return;
    }
    // El modelo puede no ser de este Mac: le queda que se ha contestado, y no qué archivos hay.
    let eco = "(Le he enseñado en qué archivos suyos sale.)".to_owned();
    let eco = s.preguntado.eco(Decision::Reply(eco));
    if let Some(m) = s.mensajes.get_mut(i) {
        // Se guarda con la conversación, donde no van los botones: tiene que valer solo.
        m.texto = match &salen[..] {
            [uno] => tf!("Sale en «{}» ({}).", uno.titulo, minuscula(&uno.donde)),
            [uno, mas @ ..] => tf!(
                "Sale en «{}» ({}) y en {} más.",
                uno.titulo,
                minuscula(&uno.donde),
                mas.len()
            ),
            [] => return,
        };
        (m.eco, m.salen) = (Some(eco), salen);
    }
}

fn minuscula(donde: &str) -> String {
    crate::formato::minuscula(donde.split(" · ").next().unwrap_or(donde))
}

/// El que lo prepara, en su hilo.
struct Taller {
    db: Arc<Recuerdos>,
    ruta: Option<PathBuf>,
    buzon: Buzon,
    hilos: tokio::runtime::Handle,
    en_uso: Arc<AtomicBool>,
    /// ¿No hay nadie delante?
    a_solas: Box<dyn Fn() -> bool + Send>,
    energia: Option<(Instant, bool)>,
    contado: Option<Instant>,
    faena: Option<Faena>,
}

impl Taller {
    fn trabajar(mut self, encargos: &Receiver<Encargo>) {
        self.contar();
        // Cuándo seguir. Nada: hasta que haya otro encargo.
        let mut despues = None;
        loop {
            let encargo = match despues {
                None => encargos.recv().map(Some),
                Some(espera) => match encargos.recv_timeout(espera) {
                    Ok(e) => Ok(Some(e)),
                    Err(RecvTimeoutError::Timeout) => Ok(None),
                    Err(RecvTimeoutError::Disconnected) => return,
                },
            };
            match encargo {
                Err(_) => return,
                Ok(None) => {}
                Ok(Some(Encargo::Vaciar)) => {
                    self.faena = None;
                    self.anotar(self.db.vaciar());
                }
                Ok(Some(Encargo::PonerAlDia { sabidas, faena })) => {
                    // Lo que ya no puede estar sale en el acto, haya quien haya delante.
                    let quedan = faena.fuentes.iter().map(Fuente::clave).collect();
                    self.anotar(self.db.dejar_solo(&quedan, &sabidas).map(drop));
                    self.faena = Some(faena);
                    self.contar();
                }
            }
            despues = self.un_rato();
        }
    }

    fn anotar(&self, fin: undaload_engines::Result<()>) {
        if let Err(e) = fin {
            undaload_sistema::diario::anotar("recuerdos", e);
        }
    }

    /// Hace un poco y dice cuándo seguir. Nada, si ya está todo.
    fn un_rato(&mut self) -> Option<Duration> {
        let mut faena = self.faena.take()?;
        if !(self.a_solas)() || !self.con_corriente() {
            self.faena = Some(faena);
            return Some(ESPERA);
        }
        let sigue = if faena.miradas < faena.fuentes.len() {
            self.mirar_una(&mut faena);
            Some(Duration::ZERO)
        } else {
            self.entender(&mut faena)
        };
        if sigue.is_some() {
            self.faena = Some(faena);
            if self.contado.is_none_or(|c| c.elapsed() >= CONTAR) {
                self.contar();
            }
        } else {
            self.contar();
        }
        sigue
    }

    fn con_corriente(&mut self) -> bool {
        if let Some((cuando, hay)) = self.energia
            && cuando.elapsed() < ENERGIA
        {
            return hay;
        }
        let hay = leer_energia().permite_fondo();
        self.energia = Some((Instant::now(), hay));
        hay
    }

    fn contar(&mut self) {
        self.contado = Some(Instant::now());
        if let Ok(resumen) = self.db.resumen(self.ruta.as_deref()) {
            self.buzon
                .enviar(Evento::Recuerdos(Noticia::Resumen(resumen)));
        }
    }

    /// Parte en trozos lo que dice la siguiente, si es nueva o ha cambiado.
    fn mirar_una(&self, faena: &mut Faena) {
        let f = faena.fuentes[faena.miradas].clone();
        faena.miradas += 1;
        let mut suya = RegistroFuente {
            tipo: f.tipo(),
            clave: f.clave.clone(),
            elemento: f.elemento,
            modificado: f.modificado,
            tamano: f.tamano,
            marca: String::new(),
        };
        let mut subtitulos = Vec::new();
        match &f.que {
            Que::Foto { titulo, ve } => suya.marca = format!("{titulo}|{}", ve.join(",")),
            Que::Subtitulos(video) => {
                let carpeta = video.parent().unwrap_or(video);
                let hay = faena
                    .subtitulos
                    .entry(carpeta.to_owned())
                    .or_insert_with(|| partir::subtitulos_de(carpeta));
                // Con su disco fuera no se sabe: se queda lo que hubiera.
                let Some(hay) = hay else { return };
                subtitulos = los_del_video(video, hay);
                suya.marca = marca_de(&subtitulos);
            }
            Que::Documento(_) | Que::Conversacion => {}
        }
        if self.db.al_dia(&suya).unwrap_or(false) {
            return;
        }
        let trozos: Vec<TrozoNuevo> = match &f.que {
            Que::Documento(_) => {
                let leidos = f
                    .elemento
                    .zip(faena.textos.as_ref())
                    .and_then(|(id, textos)| textos.usar()?.leer_trozos(id).ok())
                    .unwrap_or_default();
                // Aún no se ha leído por dentro: se volverá al acabar.
                if leidos.is_empty() {
                    return;
                }
                partir_documento(&leidos)
            }
            Que::Subtitulos(_) => {
                let mut trozos: Vec<_> = subtitulos
                    .iter()
                    .take(2)
                    .flat_map(|r| leer_subtitulos(r))
                    .collect();
                trozos.truncate(partir::MAX_TROZOS_SUB);
                trozos
            }
            Que::Foto { titulo, ve } => de_foto(titulo, ve).into_iter().collect(),
            Que::Conversacion => {
                let dicha = faena
                    .conversaciones
                    .as_ref()
                    .and_then(|c| crate::conversaciones::dicho_en(c, &f.clave));
                let Some((titulo, dicho)) = dicha else { return };
                de_conversacion(&titulo, &dicho)
            }
        };
        self.anotar(self.db.guardar_fuente(&suya, &trozos));
        // Si se ha borrado mientras se leía, aquí tampoco se queda.
        if let (Que::Conversacion, Some(c)) = (&f.que, &faena.conversaciones)
            && !crate::conversaciones::sigue_en(c, &f.clave)
        {
            self.anotar(self.db.olvidar(suya.tipo, &suya.clave).map(drop));
        }
    }

    /// Pide al modelo lo que significan unos cuantos trozos.
    fn entender(&self, faena: &mut Faena) -> Option<Duration> {
        let significado = faena.significado.clone()?;
        let lote = match self.db.pendientes(LOTE) {
            Ok(lote) if lote.is_empty() => return None,
            Ok(lote) => lote,
            Err(e) => {
                undaload_sistema::diario::anotar("recuerdos", e);
                return None;
            }
        };
        let (numeros, textos): (Vec<i64>, Vec<String>) =
            lote.into_iter().map(|p| (p.trozo_id, p.texto)).unzip();
        let pedido = significado.vectores_documentos(&textos, &self.en_uso);
        match self.hilos.block_on(pedido) {
            Ok(vectores) => {
                faena.fallos = 0;
                let pares: Vec<_> = numeros.into_iter().zip(vectores).collect();
                match self.db.guardar_vectores(&pares) {
                    Ok(()) => Some(Duration::ZERO),
                    Err(e) => {
                        undaload_sistema::diario::anotar("recuerdos", e);
                        None
                    }
                }
            }
            Err(_) if self.en_uso.load(Ordering::Relaxed) || significado.apartado() => Some(ESPERA),
            Err(e) => {
                undaload_sistema::diario::anotar("recuerdos", e);
                faena.fallos += 1;
                (faena.fallos < FALLOS).then_some(ESPERA)
            }
        }
    }
}

/// Cambia si se añade, se quita o se toca alguno.
fn marca_de(subtitulos: &[PathBuf]) -> String {
    let mut h = DefaultHasher::new();
    for r in subtitulos {
        let datos = r.symlink_metadata().ok();
        let datos = datos.map(|m| (m.len(), m.modified().ok()));
        (r.as_path() as &Path, datos).hash(&mut h);
    }
    format!("{:016x}", h.finish())
}

/// Lo que se ha preparado para una prueba o una escena.
#[cfg(test)]
pub(crate) fn con_base(s: &mut State, db: Arc<Recuerdos>) {
    s.recuerdos.db = Some(Perezosa::ya(db));
}

#[cfg(test)]
mod pruebas;
