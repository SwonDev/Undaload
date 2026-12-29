//! «Jugar»: un botón que baja un juego de `ScummVM`, instala el programa que lo abre si falta y lo abre.
//!
//! No hay atajos: el juego y el programa pasan por la misma huella, el mismo análisis y la misma mirada a
//! la firma que cualquier otra cosa que se instale. Lo que cambia es que nadie tiene que saber qué es un
//! emulador ni dónde va cada archivo.
//!
//! [`latir`] mira en cada vuelta qué falta y da el paso siguiente; si se llama de más no pasa nada.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use undaload_engines::EstadoDescarga;
use undaload_engines::control::TipoContenido;
use undaload_engines::fallos::Diciendo as _;
use undaload_engines::manager::EngineManager;
use undaload_engines::partidas::{self, Bajado};
use undaload_sources::adaptadores::aventuras::ORIGENES;
use undaload_sources::juego::Partida;
use undaload_sources::{abierto, homebrew};

use crate::biblioteca::acciones::apuntar_tirados;
use crate::consultor;
use crate::descarga;
use crate::errores::Sujeto;
use crate::formato;
use crate::programas::{self, Instalacion};
use crate::runtime::{self, Evento};
use crate::sitio;
use crate::state::{Dialogo, Resultado, State, Tono, Verificacion};

/// De donde salen los juegos de la web de `ScummVM`; los de la lista propia, de [`ORIGENES`]. Los guardados pueden venir
/// de una copia de otro Mac: lo que no sea de aquí no se pide.
const ORIGEN: &str = "https://downloads.scummvm.org/frs/extras/";
/// Con qué nombre se recuerda la descarga del programa.
const NOMBRE: &str = "ScummVM";
/// Lo que se espera a que una descarga recién pedida salga en la lista.
pub(crate) const APARECE: Duration = Duration::from_secs(30);

/// Un archivo del juego.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Archivo {
    nombre: String,
    url: String,
    tamano: Option<u64>,
    sha256: String,
}

impl Archivo {
    fn id(&self) -> String {
        undaload_engines::directa::id_con_huella(&self.url, Some(&self.sha256))
    }
}

/// Lo que hay que recordar de un juego para volver a abrirlo.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Guardado {
    titulo: String,
    archivos: Vec<Archivo>,
    idioma: String,
    /// Está en una carpeta de la persona: ni se baja, ni se prepara, ni se toca. No se guarda entre los bajados.
    #[serde(skip)]
    suya: Option<PathBuf>,
}

impl Guardado {
    fn de(titulo: String, p: &Partida) -> Self {
        let archivos = p.piezas.iter().map(|p| Archivo {
            nombre: p.nombre.clone(),
            url: p.url.clone(),
            tamano: p.tamano,
            sha256: p.sha256.clone(),
        });
        Self {
            titulo,
            archivos: archivos.collect(),
            idioma: p.idioma.clone(),
            suya: None,
        }
    }

    /// Con qué se le reconoce, y cómo se llama su carpeta: el último archivo es el que distingue un
    /// idioma de otro.
    fn clave(&self) -> String {
        if let Some(suya) = &self.suya {
            // Con ella se guarda el tiempo jugado: la dirección de su carpeta no hace falta apuntarla.
            let huella = undaload_engines::hash::sha256_bytes(suya.as_os_str().as_encoded_bytes());
            return format!("carpeta:{}", &huella[..16]);
        }
        self.archivos.last().map(Archivo::id).unwrap_or_default()
    }

    fn carpeta(&self, s: &State) -> Option<PathBuf> {
        match &self.suya {
            Some(suya) => Some(suya.clone()),
            None => Some(carpeta_de_juegos(s)?.join(self.clave())),
        }
    }
}

/// La descarga principal de un juego: la que lo representa en la lista.
pub fn id_de(p: &Partida) -> Option<String> {
    let principal = p.piezas.first()?;
    Some(undaload_engines::directa::id_con_huella(
        &principal.url,
        Some(&principal.sha256),
    ))
}

/// Clave de un juego de ScummVM, la misma que usan su carpeta y su tiempo jugado.
pub(crate) fn clave_de_partida(p: &Partida) -> Option<String> {
    let ultima = p.piezas.last()?;
    Some(undaload_engines::directa::id_con_huella(
        &ultima.url,
        Some(&ultima.sha256),
    ))
}

/// El programa que lo abre.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Programa {
    /// Se está mirando si ya está.
    PorMirar,
    /// Bajándolo.
    Bajando(String),
    /// Comprobando su firma y copiándolo.
    Instalando(String),
    /// Listo, y dónde.
    Listo(PathBuf),
}

/// Por dónde va.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fase {
    /// Bajando, analizando o instalando lo que falte.
    EnMarcha,
    /// Sacando los datos del juego de sus archivos.
    Preparando,
    /// Pidiendo a macOS que lo abra.
    Abriendo,
    /// Abierto.
    Abierto,
    /// No se pudo, y por qué.
    Fallo(String),
}

/// Un juego que se ha pedido jugar.
#[derive(Clone, Debug)]
pub struct Jugada {
    juego: Guardado,
    /// Sus descargas; vacío hasta que se piden, o si ya no hacen falta.
    ids: Vec<String>,
    /// Las que ya se han visto en la lista: si dejan de estar es que se han quitado.
    vistas: HashSet<String>,
    programa: Programa,
    /// Se ha preguntado si instalar el programa.
    pregunta: bool,
    /// Se ha instalado ahora: macOS preguntará antes de abrirlo.
    recien: bool,
    desde: Instant,
    /// Por dónde va.
    pub fase: Fase,
}

/// Lo que cuenta el trabajo de fondo.
#[derive(Debug)]
pub enum Noticia {
    /// Ya está pedido lo que falta.
    Pedido {
        ids: Vec<String>,
        /// Dónde está `ScummVM`, o la descarga que lo trae.
        programa: Result<PathBuf, String>,
    },
    /// Los datos están en su sitio.
    Preparado,
    /// macOS lo ha abierto.
    Abierto,
    /// Se ha cerrado: cuántos segundos estuvo abierto, si acabó bien.
    Cerrado(Option<u64>),
    /// No se pudo.
    Fallo(String),
}

fn carpeta_de_juegos(s: &State) -> Option<PathBuf> {
    Some(s.entorno.trabajo()?.with_file_name("juegos"))
}

/// Dónde puede estar ya `ScummVM`.
pub(crate) fn aplicaciones(trabajo: &Path) -> Vec<PathBuf> {
    if cfg!(test) {
        return vec![programas::aplicaciones(trabajo)];
    }
    let suya = std::env::var_os("HOME").map(|casa| PathBuf::from(casa).join("Applications"));
    std::iter::once(PathBuf::from("/Applications"))
        .chain(suya)
        .collect()
}

/// Juega a un resultado: baja lo que falte y lo abre.
pub fn jugar(s: &mut State, r: &Resultado) {
    if let Some(p) = r.partida() {
        empezar(s, Guardado::de(crate::obra::de_resultado(r), p));
    }
}

/// Juega otra vez a uno que ya se bajó, desde su descarga.
pub fn otra_vez(s: &mut State, id: &str) {
    if let Some(juego) = s.preferencias.partidas.get(id).cloned() {
        empezar(s, juego);
    }
}

/// Mira en segundo plano si eso es un juego de los que abre `ScummVM`, o está en su carpeta. Una vez por cada cosa.
pub(crate) fn mirar_carpeta(s: &State, id: &str, ruta: &Path) {
    if s.juegos_en_carpeta.contains_key(id) || es_de_un_juego(s, id) {
        return;
    }
    let (buzon, id, ruta) = (s.entorno.buzon(), id.to_owned(), ruta.to_owned());
    s.entorno.asa().spawn_blocking(move || {
        let donde = partidas::carpeta_de_un_juego(&ruta);
        buzon.enviar(Evento::JuegoEnCarpeta(id, donde));
    });
}

/// En qué carpeta de la persona está ese juego, si lo es.
pub fn en_su_carpeta<'a>(s: &'a State, id: &str) -> Option<&'a Path> {
    s.juegos_en_carpeta.get(id)?.as_deref()
}

/// Juega a uno que está en una carpeta de la persona. Solo se le dice a `ScummVM` dónde está: ahí no se escribe nada.
pub fn de_una_carpeta(s: &mut State, carpeta: PathBuf) {
    let Some(clave) = pedir_el_de(s, carpeta) else {
        return;
    };
    s.estallar();
    let Some(trabajo) = s.entorno.trabajo() else {
        let motivo = t!("Undaload no puede escribir en su carpeta, así que no hay dónde ponerlo");
        return fallar(s, &clave, motivo.to_owned());
    };
    let (motores, infra, buzon) = (s.entorno.motores(), s.entorno.infra(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let programa = match buscar_programa(&motores, &buzon, &trabajo).await {
            Ok(Some(ruta)) => Ok(Ok(ruta)),
            Ok(None) => pedir_programa(&motores, &infra).await.map(Err),
            Err(e) => Err(e),
        };
        let noticia = programa.map_or_else(Noticia::Fallo, |programa| Noticia::Pedido {
            ids: Vec::new(),
            programa,
        });
        buzon.enviar(Evento::Jugada(clave, noticia));
    });
    s.entorno.pulso().notify_one();
}

/// Lo apunta como pedido. Nada si ya se está abriendo.
fn pedir_el_de(s: &mut State, carpeta: PathBuf) -> Option<String> {
    let nombre = carpeta.file_name().unwrap_or_default().to_string_lossy();
    let juego = Guardado {
        titulo: formato::titulo(&nombre),
        archivos: Vec::new(),
        idioma: String::new(),
        suya: Some(carpeta),
    };
    let clave = juego.clave();
    if en_marcha(s, &clave) {
        return None;
    }
    let jugada = Jugada {
        juego,
        ids: Vec::new(),
        vistas: HashSet::new(),
        programa: Programa::PorMirar,
        pregunta: false,
        recien: false,
        desde: Instant::now(),
        fase: Fase::EnMarcha,
    };
    s.jugadas.insert(clave.clone(), jugada);
    Some(clave)
}

/// ¿Se puede jugar desde esta descarga?
pub fn se_juega(s: &State, id: &str) -> bool {
    s.preferencias.partidas.contains_key(id)
}

/// ¿Es un archivo de un juego? Esos no se descomprimen a su lado: se preparan al jugar.
pub fn es_de_un_juego(s: &State, id: &str) -> bool {
    s.jugadas
        .values()
        .map(|j| &j.juego)
        .chain(s.preferencias.partidas.values())
        .flat_map(|j| &j.archivos)
        .any(|a| a.id() == id)
}

fn en_marcha(s: &State, clave: &str) -> bool {
    s.jugadas
        .get(clave)
        .is_some_and(|j| !matches!(j.fase, Fase::Abierto | Fase::Fallo(_)))
}

fn empezar(s: &mut State, juego: Guardado) {
    let clave = juego.clave();
    let suyo = |a: &Archivo| {
        let de_aqui = a.url.starts_with(ORIGEN) || ORIGENES.iter().any(|o| a.url.starts_with(o));
        de_aqui && !a.url.contains("..") && !a.url.to_ascii_lowercase().contains("%2e")
    };
    if juego.archivos.is_empty() || !juego.archivos.iter().all(suyo) || en_marcha(s, &clave) {
        return;
    }
    s.estallar();
    let jugada = Jugada {
        juego: juego.clone(),
        ids: Vec::new(),
        vistas: HashSet::new(),
        programa: Programa::PorMirar,
        pregunta: false,
        recien: false,
        desde: Instant::now(),
        fase: Fase::EnMarcha,
    };
    let (Some(destino), Some(trabajo)) = (juego.carpeta(s), s.entorno.trabajo()) else {
        s.jugadas.insert(clave.clone(), jugada);
        let motivo = t!("Undaload no puede escribir en su carpeta, así que no hay dónde ponerlo");
        fallar(s, &clave, motivo.to_owned());
        return;
    };
    let listo = destino.is_dir();
    // Ocupa dos veces: lo que se baja y lo que se saca de ahí.
    let ocupa: u64 = juego.archivos.iter().filter_map(|a| a.tamano).sum();
    if !listo && let Some(libre) = sitio::no_cabe(s, Some(ocupa * 2), None) {
        s.jugadas.insert(clave.clone(), jugada);
        fallar(s, &clave, sitio::frase(ocupa * 2, libre));
        return;
    }
    // Lo que se terminó y ya no está en el disco se vuelve a pedir.
    let del_programa = s
        .preferencias
        .proyectos
        .iter()
        .filter(|(_, nombre)| *nombre == NOMBRE)
        .map(|(id, _)| id.clone());
    let perdidas: Vec<String> = juego
        .archivos
        .iter()
        .map(Archivo::id)
        .chain(del_programa)
        .filter(|id| {
            s.fila_por_id(id).is_some_and(|f| {
                f.estado == EstadoDescarga::Completada
                    && f.ruta.as_deref().is_none_or(|r| !Path::new(r).exists())
            })
        })
        .collect();
    s.jugadas.insert(clave.clone(), jugada);
    if let Some(principal) = juego.archivos.first().map(Archivo::id) {
        let suyo = juego.clone();
        runtime::preferir(s, |p| {
            for a in &suyo.archivos {
                p.proyectos.insert(a.id(), suyo.titulo.clone());
            }
            p.partidas.insert(principal, suyo);
        });
    }
    let (motores, infra, buzon) = (s.entorno.motores(), s.entorno.infra(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let noticia = async {
            // Antes de bajar nada: si no se va a poder abrir, no hace falta.
            let hallado = buscar_programa(&motores, &buzon, &trabajo).await?;
            for id in perdidas {
                motores
                    .quitar(&id)
                    .await
                    .map_err(undaload_engines::fallos::en_frase)?;
            }
            // Con los datos ya fuera, los archivos no hacen falta.
            let ids = if listo {
                Vec::new()
            } else {
                pedir_archivos(&motores, &juego.archivos)?
            };
            let programa = match hallado {
                Some(ruta) => Ok(ruta),
                None => Err(pedir_programa(&motores, &infra).await?),
            };
            Ok::<_, String>(Noticia::Pedido { ids, programa })
        }
        .await
        .unwrap_or_else(Noticia::Fallo);
        buzon.enviar(Evento::Jugada(clave, noticia));
    });
    s.entorno.pulso().notify_one();
}

fn pedir_archivos(motores: &EngineManager, archivos: &[Archivo]) -> Result<Vec<String>, String> {
    let carpeta = motores.carpeta_para(TipoContenido::Juegos).ok();
    archivos
        .iter()
        .map(|a| {
            motores
                .agregar_directa_con_huella(
                    &a.url,
                    Some(&a.nombre),
                    carpeta.clone(),
                    Some(&a.sha256),
                )
                .map_err(undaload_engines::fallos::en_frase)
        })
        .collect()
}

/// Baja un juego sin abrirlo, para quien solo lo ha pedido así. Da la descarga principal.
pub(crate) fn solo_bajar(motores: &EngineManager, p: &Partida) -> Result<String, String> {
    let juego = Guardado::de(String::new(), p);
    pedir_archivos(motores, &juego.archivos)?
        .into_iter()
        .next()
        .ok_or_else(|| t!("Este juego no tiene archivos").to_owned())
}

/// Recuerda que esa descarga es un juego: así se puede jugar desde la lista.
pub(crate) fn recordar(s: &mut State, r: &Resultado) {
    let Some((p, id)) = r.partida().and_then(|p| Some((p, id_de(p)?))) else {
        return;
    };
    let juego = Guardado::de(crate::obra::de_resultado(r), p);
    runtime::preferir(s, |p| {
        for a in &juego.archivos {
            p.proyectos.insert(a.id(), juego.titulo.clone());
        }
        p.partidas.insert(id, juego);
    });
}

/// Dónde está `ScummVM`, si está. El oficial que se ha estropeado va a la Papelera, y entonces falta: se pone otro.
async fn buscar_programa(
    motores: &EngineManager,
    buzon: &runtime::Buzon,
    trabajo: &Path,
) -> Result<Option<PathBuf>, String> {
    use undaload_engines::fallos::en_frase;
    let donde = aplicaciones(trabajo);
    let motivo = match partidas::programa(&donde).await {
        Ok(hay) => return Ok(hay),
        Err(e) => en_frase(e),
    };
    let tirados = partidas::retirar_el_danado(&donde).await;
    if tirados.is_empty() {
        return Err(motivo);
    }
    apuntar_tirados(motores, buzon, NOMBRE, tirados);
    partidas::programa(&donde).await.map_err(en_frase)
}

/// Baja `ScummVM` de su web, con la huella que publica Homebrew.
async fn pedir_programa(
    motores: &EngineManager,
    infra: &consultor::InfraRed,
) -> Result<String, String> {
    let motor = homebrew::motor_scummvm();
    let version = consultor::version(&motor, infra).await.diciendo(
        "juegos",
        t!("No se ha podido preguntar por ScummVM, el programa que lo abre. Prueba dentro de un rato"),
    )?;
    let archivo = version
        .as_ref()
        .and_then(|v| abierto::para_este_mac(&motor, v))
        .filter(|a| a.sha256.is_some())
        .ok_or(t!(
            "Ahora mismo no se puede descargar ScummVM, el programa que abre este juego"
        ))?;
    motores
        .agregar_directa_con_huella(
            &archivo.url,
            Some(&archivo.nombre),
            motores.carpeta_para(TipoContenido::Programas).ok(),
            archivo.sha256.as_deref(),
        )
        .map_err(undaload_engines::fallos::en_frase)
}

/// Llega una noticia del trabajo de fondo.
pub fn recibir(s: &mut State, clave: &str, noticia: Noticia) {
    if let Noticia::Cerrado(segundos) = noticia {
        let clave = crate::tiempo_jugado::de_scummvm(clave);
        match segundos {
            Some(seg) => crate::tiempo_jugado::acabar(s, &clave, seg),
            None => crate::tiempo_jugado::cancelar(s, &clave),
        }
        return;
    }
    let Some(j) = s.jugadas.get_mut(clave) else {
        return;
    };
    match noticia {
        Noticia::Pedido { ids, programa } => {
            j.ids = ids;
            j.desde = Instant::now();
            match programa {
                Ok(ruta) => j.programa = Programa::Listo(ruta),
                Err(id) => {
                    j.programa = Programa::Bajando(id.clone());
                    // De los que se bajan lo dice su ficha. Este no tiene.
                    let sin_ficha = j.juego.suya.is_some().then(|| j.juego.titulo.clone());
                    runtime::preferir(s, |p| {
                        p.proyectos.insert(id, NOMBRE.to_owned());
                    });
                    if let Some(titulo) = sin_ficha {
                        let dicho =
                            t!("Descargando de scummvm.org ScummVM, el programa que lo abre");
                        s.avisar_de(Tono::Bien, dicho, &titulo);
                    }
                }
            }
        }
        Noticia::Preparado => {
            j.fase = Fase::Abriendo;
            s.juegos_listos.insert(clave.to_owned());
            abrir(s, clave);
        }
        Noticia::Abierto => {
            j.fase = Fase::Abierto;
            let (titulo, recien) = (j.juego.titulo.clone(), j.recien);
            crate::tiempo_jugado::empezar(s, crate::tiempo_jugado::de_scummvm(clave));
            let dicho = if recien {
                t!("Abriendo el juego. La primera vez, macOS pregunta si quieres abrir ScummVM")
            } else {
                t!("Abriendo el juego")
            };
            s.avisar_de(Tono::Bien, dicho, &titulo);
        }
        Noticia::Fallo(motivo) => fallar(s, clave, motivo),
        Noticia::Cerrado(_) => {}
    }
}

fn fallar(s: &mut State, clave: &str, motivo: String) {
    if let Some(j) = s.jugadas.get_mut(clave) {
        let titulo = j.juego.titulo.clone();
        // Desde Descargas no se ve su ficha, que es donde se queda dicho.
        j.fase = Fase::Fallo(motivo.clone());
        s.avisar(Tono::Mal(Sujeto::llamado(&titulo)), motivo);
    }
}

/// Cómo está una descarga, a efectos de seguir.
pub(crate) enum Situacion {
    /// Aún no sale en la lista.
    Falta,
    /// Bajando o analizándose.
    EnCurso,
    /// Terminada y limpia.
    Lista(PathBuf),
    /// No va a llegar.
    Mal(String),
}

pub(crate) fn situacion(s: &State, id: &str) -> Situacion {
    let Some(f) = s.fila_por_id(id) else {
        return Situacion::Falta;
    };
    if f.estado == EstadoDescarga::Error {
        return Situacion::Mal(tf!(
            "No se pudo descargar «{}»: mira por qué en Descargas",
            f.titulo()
        ));
    }
    if f.estado != EstadoDescarga::Completada || f.comprobando {
        return Situacion::EnCurso;
    }
    match (s.verificaciones.get(id), f.ruta) {
        (None | Some(Verificacion::Analizando), _) => Situacion::EnCurso,
        (Some(v), Some(ruta)) if crate::vista::es_limpia(v) => Situacion::Lista(ruta.into()),
        (Some(v), _) => Situacion::Mal(no_se_abre(v).to_owned()),
    }
}

/// Por qué no se abre algo que el análisis no ha dado por bueno.
pub(crate) fn no_se_abre(v: &Verificacion) -> &'static str {
    let raro = match v {
        Verificacion::Hecha(r) => [&r.aislados, &r.sin_aislar, &r.recuperados, &r.dudosos]
            .iter()
            .any(|cuales| !cuales.is_empty()),
        _ => false,
    };
    if raro {
        t!("No se abre: el análisis ha visto algo raro")
    } else {
        t!("No se abre: no se ha podido analizar entero")
    }
}

/// Lo que impide jugar con lo que ya está bajado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Freno {
    Analizandose,
    /// El análisis no lo da por bueno: qué descarga, y si sirve de algo repetirlo.
    NoLimpia {
        id: String,
        repetir: bool,
    },
}

/// ¿Hay algo que impida jugar a este resultado? Lo que aún no se ha bajado no es un freno.
pub fn freno(s: &State, r: &Resultado) -> Option<Freno> {
    let juego = Guardado::de(String::new(), r.partida()?);
    let programa = s
        .jugadas
        .get(&juego.clave())
        .and_then(|j| match &j.programa {
            Programa::Bajando(id) => Some(id.clone()),
            _ => None,
        });
    let mut espera = None;
    for id in juego.archivos.iter().map(Archivo::id).chain(programa) {
        let Some(f) = s.fila_por_id(&id).filter(|f| f.terminada()) else {
            continue;
        };
        match s.verificaciones.get(&id) {
            None => {}
            Some(Verificacion::Analizando) => espera = Some(Freno::Analizandose),
            Some(v) if crate::vista::es_limpia(v) => {}
            Some(_) => {
                let opciones = descarga::opciones(s, &f);
                let repetir = descarga::ofrece(&opciones, descarga::Que::Analizar).is_some();
                return Some(Freno::NoLimpia { id, repetir });
            }
        }
    }
    espera
}

/// Repite el análisis de lo que lo frena. No se abre solo al acabar: vuelve a salir «Jugar».
pub fn analizar_otra_vez(s: &mut State, r: &Resultado, id: &str) {
    if let Some(clave) = clave_de(r) {
        s.jugadas.remove(&clave);
    }
    runtime::analizar_otra_vez(s, id);
}

/// Da los pasos que se puedan dar. Dice si ha cambiado algo.
pub fn latir(s: &mut State) -> bool {
    if s.jugadas.is_empty() {
        return false;
    }
    let claves: Vec<String> = s
        .jugadas
        .iter()
        .filter(|(_, j)| j.fase == Fase::EnMarcha && j.programa != Programa::PorMirar)
        .map(|(c, _)| c.clone())
        .collect();
    let mut cambio = false;
    for clave in claves {
        cambio |= dar_paso(s, &clave);
    }
    cambio
}

fn dar_paso(s: &mut State, clave: &str) -> bool {
    let Some(j) = s.jugadas.get(clave) else {
        return false;
    };
    let tarde = j.desde.elapsed() > APARECE;
    let mut pendientes: Vec<String> = j.ids.clone();
    if let Programa::Bajando(id) = &j.programa {
        pendientes.push(id.clone());
    }
    let (mut listas, mut falta) = (Vec::new(), false);
    for id in &pendientes {
        match situacion(s, id) {
            Situacion::Mal(motivo) => {
                fallar(s, clave, motivo);
                return true;
            }
            Situacion::Falta if tarde || s.jugadas[clave].vistas.contains(id) => {
                fallar(
                    s,
                    clave,
                    t!("La descarga se ha quitado de la lista").to_owned(),
                );
                return true;
            }
            Situacion::Falta => falta = true,
            otra => {
                if let Some(j) = s.jugadas.get_mut(clave) {
                    j.vistas.insert(id.clone());
                }
                match otra {
                    Situacion::Lista(ruta) => listas.push((id.clone(), ruta)),
                    _ => falta = true,
                }
            }
        }
    }
    let Some(j) = s.jugadas.get_mut(clave) else {
        return false;
    };
    match j.programa.clone() {
        Programa::Bajando(id) => {
            let Some((_, ruta)) = listas.iter().find(|(i, _)| *i == id) else {
                return false;
            };
            j.programa = Programa::Instalando(id.clone());
            // Con dos juegos pedidos a la vez, el programa se instala una sola vez.
            let otros = s
                .jugadas
                .iter()
                .any(|(c, j)| c != clave && j.programa == Programa::Instalando(id.clone()));
            if !otros {
                s.entorno.preparar(id, ruta.clone());
            }
            true
        }
        Programa::Instalando(id) if j.pregunta => {
            match s.se_pregunta_si_instalar(&id) {
                Some(Instalacion::Lista(_)) => return false,
                Some(_) => {
                    if let Some(j) = s.jugadas.get_mut(clave) {
                        j.pregunta = false;
                    }
                }
                None => {
                    fallar(
                        s,
                        clave,
                        t!("Sin ScummVM no se puede abrir: es el programa que lo hace funcionar")
                            .to_owned(),
                    );
                }
            }
            true
        }
        Programa::Listo(_) if !falta => {
            preparar(s, clave, listas);
            true
        }
        _ => false,
    }
}

/// Saca los datos del juego de sus archivos, ya limpios.
fn preparar(s: &mut State, clave: &str, listas: Vec<(String, PathBuf)>) {
    let Some(j) = s.jugadas.get_mut(clave) else {
        return;
    };
    j.fase = Fase::Preparando;
    let archivos: Vec<Bajado> = j
        .juego
        .archivos
        .iter()
        .filter_map(|a| {
            let (_, ruta) = listas.iter().find(|(id, _)| *id == a.id())?;
            Some(Bajado {
                ruta: ruta.clone(),
                sha256: a.sha256.clone(),
            })
        })
        .collect();
    let juego = j.juego.clone();
    let Some(destino) = juego.carpeta(s) else {
        return;
    };
    if destino.is_dir() {
        recibir(s, clave, Noticia::Preparado);
        return;
    }
    let (buzon, suya) = (s.entorno.buzon(), clave.to_owned());
    s.entorno.con_analizador(move |gate, trabajo, dentro| {
        let fin = dentro.block_on(partidas::preparar(&archivos, &gate, &trabajo, &destino));
        let noticia = match fin {
            Ok(()) => Noticia::Preparado,
            Err(e) => Noticia::Fallo(undaload_engines::fallos::en_frase(e)),
        };
        buzon.enviar(Evento::Jugada(suya, noticia));
    });
}

fn abrir(s: &State, clave: &str) {
    let Some(j) = s.jugadas.get(clave) else {
        return;
    };
    let (Programa::Listo(programa), Some(datos), Some(juegos)) =
        (j.programa.clone(), j.juego.carpeta(s), carpeta_de_juegos(s))
    else {
        return;
    };
    let (idioma, buzon, clave) = (j.juego.idioma.clone(), s.entorno.buzon(), clave.to_owned());
    s.entorno.lanzar(async move {
        let inicio = Instant::now();
        // Una prueba no abre ventanas a nadie.
        let fin = if cfg!(test) {
            Ok(None)
        } else {
            partidas::abrir_esperando(&programa, &datos, &juegos, &idioma).await
        };
        match fin {
            Ok(Some(mut hijo)) => {
                buzon.enviar(Evento::Jugada(clave.clone(), Noticia::Abierto));
                let bien = hijo.wait().await.is_ok_and(|e| e.success());
                buzon.enviar(Evento::Jugada(
                    clave,
                    Noticia::Cerrado(bien.then(|| inicio.elapsed().as_secs())),
                ));
            }
            Ok(None) => {
                buzon.enviar(Evento::Jugada(clave.clone(), Noticia::Abierto));
                if !cfg!(test) {
                    buzon.enviar(Evento::Jugada(
                        clave,
                        Noticia::Cerrado(Some(inicio.elapsed().as_secs())),
                    ));
                }
            }
            Err(e) => {
                buzon.enviar(Evento::Jugada(
                    clave,
                    Noticia::Fallo(undaload_engines::fallos::en_frase(e)),
                ));
            }
        }
    });
}

/// Llega un paso de la instalación de una descarga. Dice si era la del programa de un juego.
pub fn recibir_instalacion(s: &mut State, descarga: &str, paso: &Instalacion) -> bool {
    let claves: Vec<String> = s
        .jugadas
        .iter()
        .filter(|(_, j)| j.programa == Programa::Instalando(descarga.to_owned()))
        .map(|(c, _)| c.clone())
        .collect();
    // Dos juegos pedidos a la vez esperan al mismo programa: se instala una vez.
    let Some(primera) = claves.first() else {
        return false;
    };
    let cerrar = |s: &mut State| s.quitar_la_de_instalar(descarga);
    let paso = &programas::con_su_huella(s, descarga, paso);
    match paso {
        Instalacion::Lista(p) if p.sin_dudas() => {
            programas::copiar(s, descarga.to_owned(), p.clone());
        }
        // Algo no es lo de siempre: lo decide la persona, con quién lo firma delante.
        Instalacion::Lista(_) => {
            s.abrir(Dialogo::Instalar {
                id: descarga.to_owned(),
                nombre: NOMBRE.to_owned(),
                paso: paso.clone(),
            });
            if let Some(j) = s.jugadas.get_mut(primera) {
                j.pregunta = true;
            }
        }
        Instalacion::Hecha(ruta) => {
            cerrar(s);
            for clave in &claves {
                if let Some(j) = s.jugadas.get_mut(clave) {
                    j.programa = Programa::Listo(ruta.clone());
                    j.recien = true;
                    j.pregunta = false;
                }
            }
        }
        Instalacion::Fallo(motivo) => {
            cerrar(s);
            for clave in &claves {
                fallar(s, clave, tf!("No se pudo instalar ScummVM: {motivo}"));
            }
        }
        Instalacion::Paquete(_) | Instalacion::Mirando | Instalacion::Copiando => {}
    }
    true
}

/// Un juego que tiene sus datos preparados.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preparado {
    /// Cómo se llama.
    pub titulo: String,
    /// Dónde están sus datos.
    pub carpeta: PathBuf,
    clave: String,
}

impl Preparado {
    /// Uno de mentira, para las escenas.
    pub(crate) fn de_muestra(titulo: &str) -> Self {
        Self {
            titulo: titulo.to_owned(),
            carpeta: PathBuf::from("/Users/ana/Library/Application Support/Undaload/juegos/a1"),
            clave: "a1".to_owned(),
        }
    }
}

/// Mira qué juegos hay preparados, al abrir la app.
pub(crate) fn mirar_listos(s: &State) {
    let Some(carpeta) = carpeta_de_juegos(s) else {
        return;
    };
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        let hay = tokio::task::spawn_blocking(move || {
            std::fs::read_dir(carpeta)
                .into_iter()
                .flatten()
                .flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                .filter_map(|e| e.file_name().into_string().ok())
                .collect()
        });
        if let Ok(hay) = hay.await {
            buzon.enviar(Evento::JuegosListos(hay));
        }
    });
}

fn preparado(s: &State, juego: &Guardado) -> Option<Preparado> {
    let clave = juego.clave();
    // Mientras se prepara o se abre no se toca.
    if !s.juegos_listos.contains(&clave) || en_marcha(s, &clave) {
        return None;
    }
    Some(Preparado {
        titulo: juego.titulo.clone(),
        carpeta: juego.carpeta(s)?,
        clave,
    })
}

/// Los juegos que se pueden quitar.
pub fn preparados(s: &State) -> Vec<Preparado> {
    let mut suyos: Vec<Preparado> = s
        .preferencias
        .partidas
        .values()
        .filter_map(|j| preparado(s, j))
        .collect();
    suyos.sort_by(|a, b| (&a.titulo, &a.clave).cmp(&(&b.titulo, &b.clave)));
    suyos.dedup();
    suyos
}

/// El de una descarga.
pub fn preparado_de(s: &State, id: &str) -> Option<Preparado> {
    preparado(s, s.preferencias.partidas.get(id)?)
}

/// Se han quitado sus datos. Desde su descarga se puede volver a jugar.
pub(crate) fn ya_no_esta(s: &mut State, juego: &Preparado) {
    s.juegos_listos.remove(&juego.clave);
    s.jugadas.remove(&juego.clave);
}

/// Dónde puede estar `ScummVM` en este Mac.
pub(crate) fn donde_scummvm(s: &State) -> Vec<PathBuf> {
    let carpetas = s.entorno.trabajo().map(|t| aplicaciones(&t));
    carpetas
        .unwrap_or_default()
        .into_iter()
        .map(|c| c.join("ScummVM.app"))
        .collect()
}

/// Se ha quitado una descarga: los datos que se sacaron de ella tampoco hacen falta y van a la Papelera. Las
/// partidas guardadas son de `ScummVM` y se quedan.
pub fn al_quitar(s: &mut State, id: &str) {
    if !es_de_un_juego(s, id) {
        return;
    }
    // Por qué no se pudo era de esa descarga.
    s.jugadas.retain(|_, j| {
        !matches!(j.fase, Fase::Fallo(_)) || !j.juego.archivos.iter().any(|a| a.id() == id)
    });
    let vivos: HashSet<String> = s
        .preferencias
        .partidas
        .iter()
        .filter(|(principal, _)| *principal != id)
        .map(|(_, j)| j)
        .filter(|j| !j.archivos.iter().any(|a| a.id() == id))
        .map(Guardado::clave)
        .collect();
    s.juegos_listos.retain(|clave| vivos.contains(clave));
    if se_juega(s, id) {
        runtime::preferir(s, |p| {
            p.partidas.remove(id);
        });
    }
    if let Some(carpeta) = carpeta_de_juegos(s) {
        let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
        s.entorno.lanzar(async move {
            match tokio::task::spawn_blocking(move || partidas::barrer(&carpeta, &vivos)).await {
                Ok(tirados) => {
                    let titulo = t!("Quitar los juegos que ya no tienen su descarga");
                    apuntar_tirados(&motores, &buzon, titulo, tirados);
                }
                Err(e) => undaload_sistema::diario::anotar("juegos", e),
            }
        });
    }
}

/// Lo que se cuenta de un juego que se ha pedido: la frase y, si se sabe, cuánto lleva.
pub struct Marcha {
    /// Qué se está haciendo.
    pub dicho: String,
    /// De 0 a 1.
    pub avance: Option<f32>,
}

/// Por dónde va este resultado, si se ha pedido jugar y aún no se ha abierto.
pub fn marcha(s: &State, r: &Resultado) -> Option<Marcha> {
    de_clave(s, &clave_de(r)?)
}

/// Por dónde va el juego de esta descarga.
pub fn marcha_de_descarga(s: &State, id: &str) -> Option<Marcha> {
    de_clave(s, &s.preferencias.partidas.get(id)?.clave())
}

/// Por qué no se ha podido jugar a este resultado.
pub fn fallo(s: &State, r: &Resultado) -> Option<String> {
    match &s.jugadas.get(&clave_de(r)?)?.fase {
        Fase::Fallo(motivo) => Some(motivo.clone()),
        _ => None,
    }
}

/// Uno ya pedido, para las escenas: nada se baja ni se abre.
pub(crate) fn de_muestra(s: &mut State, r: &Resultado) {
    let Some(p) = r.partida() else { return };
    let juego = Guardado::de(crate::obra::de_resultado(r), p);
    let ids: Vec<String> = juego.archivos.iter().map(Archivo::id).collect();
    for id in &ids {
        s.preferencias
            .proyectos
            .insert(id.clone(), juego.titulo.clone());
        s.preferencias.partidas.insert(id.clone(), juego.clone());
    }
    s.jugadas.insert(
        juego.clave(),
        Jugada {
            juego,
            ids,
            vistas: HashSet::new(),
            programa: Programa::Listo(PathBuf::from("/Applications/ScummVM.app")),
            pregunta: false,
            recien: false,
            desde: Instant::now(),
            fase: Fase::EnMarcha,
        },
    );
}

fn clave_de(r: &Resultado) -> Option<String> {
    Some(Guardado::de(String::new(), r.partida()?).clave())
}

fn de_clave(s: &State, clave: &str) -> Option<Marcha> {
    let j = s.jugadas.get(clave)?;
    let sin_cifra = |dicho: &str| Marcha {
        dicho: dicho.to_owned(),
        avance: None,
    };
    match &j.fase {
        Fase::Abierto | Fase::Fallo(_) => return None,
        Fase::Preparando => return Some(sin_cifra(t!("Dejándolo listo"))),
        Fase::Abriendo => return Some(sin_cifra(t!("Abriéndolo"))),
        Fase::EnMarcha => {}
    }
    let del_programa: &[String] = match &j.programa {
        Programa::PorMirar => return Some(sin_cifra(t!("Mirando qué hace falta"))),
        Programa::Bajando(id) => std::slice::from_ref(id),
        _ => &[],
    };
    // Primero se cuenta el juego, que es lo que se ha pedido.
    let bajando = bajando(s, &j.ids, t!("Descargando el juego")).or_else(|| {
        bajando(
            s,
            del_programa,
            t!("Descargando ScummVM, el programa que lo abre"),
        )
    });
    if bajando.is_some() {
        return bajando;
    }
    Some(sin_cifra(match j.programa {
        Programa::Instalando(_) => t!("Instalando ScummVM, el programa que lo abre"),
        _ => t!("Comprobando que no traiga nada malo"),
    }))
}

/// Cuánto llevan esas descargas, si falta alguna por acabar.
pub(crate) fn bajando(s: &State, ids: &[String], que: &str) -> Option<Marcha> {
    let filas: Vec<_> = ids.iter().filter_map(|id| s.fila_por_id(id)).collect();
    let falta: Vec<_> = filas
        .iter()
        .filter(|f| f.estado != EstadoDescarga::Completada)
        .collect();
    if falta.is_empty() {
        return None;
    }
    let sin_cifra = |dicho: &str| Marcha {
        dicho: dicho.to_owned(),
        avance: None,
    };
    if falta.iter().all(|f| f.estado == EstadoDescarga::Pausada) {
        return Some(sin_cifra(t!("En pausa: sigue en Descargas")));
    }
    let total: u64 = filas.iter().filter_map(|f| f.tamano).sum();
    let hecho: f64 = filas
        .iter()
        .filter_map(|f| Some(f.tamano? as f64 * f.progreso / 100.0))
        .sum();
    if total == 0 {
        return Some(sin_cifra(que));
    }
    let avance = (hecho / total as f64).clamp(0.0, 1.0);
    Some(Marcha {
        dicho: tf!(
            "{que}, {:.0} % de {}",
            (avance * 100.0).floor(),
            formato::tamano(total)
        ),
        avance: Some(avance as f32),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Tx;
    use undaload_engines::instalar::{Firma, Preparada};
    use undaload_engines::store::VeredictoMalware;
    use undaload_engines::verificacion::Resumen;
    use undaload_engines::{EngineKind, Transferencia};
    use undaload_sources::idioma::Idioma;
    use undaload_sources::juego::{Juego, Pieza};
    use undaload_sources::{Category, SourceKind};

    use crate::runtime::Entorno;

    struct Banco {
        s: State,
        base: PathBuf,
        r: Resultado,
    }

    impl Drop for Banco {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }

    impl Banco {
        /// Un juego de un archivo, ya bajado en el disco y pedido; falta que se dé por limpio.
        fn con(que: &str) -> Self {
            let base =
                std::env::temp_dir().join(format!("undaload-jugar-{que}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&base);
            std::fs::create_dir_all(base.join("dentro/faro-es")).expect("base");
            let base = base.canonicalize().expect("base");
            std::fs::write(base.join("dentro/faro-es/DISCO1.VGA"), "datos").expect("datos");
            let zip = base.join("faro-es.zip");
            let bien = std::process::Command::new("/usr/bin/tar")
                .args(["-a", "-c", "-f"])
                .arg(&zip)
                .arg("faro-es")
                .current_dir(base.join("dentro"))
                .output()
                .expect("tar");
            assert!(bien.status.success(), "{bien:?}");
            let sha256 = undaload_engines::hash::sha256_archivo(&zip).expect("huella");
            let mut r = crate::escenas::resultado(
                "Faro",
                SourceKind::DE_MUESTRA_DE_JUEGOS,
                Category::Games,
                0,
                0,
            );
            r.hit.infohash = None;
            r.hit.magnet = None;
            r.hit.idioma = Idioma::Castellano;
            r.juego = Some(Juego {
                partida: Some(Partida {
                    piezas: vec![Pieza {
                        nombre: "faro-es.zip".into(),
                        url: "https://downloads.scummvm.org/frs/extras/Faro/faro-es.zip".into(),
                        tamano: Some(200),
                        sha256: sha256.clone(),
                    }],
                    idioma: "es".into(),
                }),
                ..Juego::default()
            });
            let mut s = State {
                entorno: Entorno::en(&base.join("datos"), &base.join("bajadas"))
                    .expect("entorno")
                    .sin_componentes(),
                ..State::default()
            };
            s.entorno
                .motores()
                .store()
                .guardar_en_cache(&sha256, VeredictoMalware::Limpio, &["prueba".to_owned()])
                .expect("caché");
            de_muestra(&mut s, &r);
            let id = id_de(r.partida().expect("partida")).expect("id");
            s.transferencias = vec![transferencia(&id, 100.0, &zip)];
            Self { s, base, r }
        }

        fn id(&self) -> String {
            id_de(self.r.partida().expect("partida")).expect("id")
        }

        fn limpia(&mut self, id: &str) {
            let limpia = Verificacion::Hecha(Resumen::default());
            self.s.verificaciones.insert(id.to_owned(), limpia);
        }

        fn vuelta(&mut self) {
            runtime::poll(&mut self.s, 0.0, &mut Tx::default());
        }

        fn fase(&self) -> &Fase {
            &self.s.jugadas.values().next().expect("pedido").fase
        }

        fn acabar(&mut self) -> Fase {
            let limite = Instant::now() + Duration::from_secs(60);
            while !matches!(self.fase(), Fase::Abierto | Fase::Fallo(_)) {
                assert!(Instant::now() < limite, "no acaba: {:?}", self.fase());
                self.vuelta();
                std::thread::sleep(Duration::from_millis(5));
            }
            self.fase().clone()
        }

        fn programa(&mut self, p: Programa) {
            self.s.jugadas.values_mut().next().expect("pedido").programa = p;
        }
    }

    fn transferencia(id: &str, progreso: f64, ruta: &Path) -> Transferencia {
        Transferencia {
            infohash: id.into(),
            nombre: "faro-es.zip".into(),
            progreso,
            estado: if progreso < 100.0 {
                EstadoDescarga::Descargando
            } else {
                EstadoDescarga::Completada
            },
            tamano: Some(200),
            motor: EngineKind::Directa,
            velocidad: None,
            restante: None,
            ruta: Some(ruta.to_owned()),
            subida: None,
            subido: None,
            pares: None,
            comprobando: false,
        }
    }

    /// Una carpeta que ya tenía la persona: se abre donde está, y ni se copia, ni se toca, ni se ofrece tirarla.
    #[test]
    fn un_juego_de_una_carpeta_suya_se_abre_sin_tocarla() {
        let mut b = Banco::con("suya");
        b.s.jugadas.clear();
        let suya = b.base.join("Monkey Island 2");
        std::fs::create_dir_all(&suya).expect("carpeta");
        for a in ["MONKEY2.000", "MONKEY2.001"] {
            std::fs::write(suya.join(a), "x").expect("archivo");
        }
        let id = "ruta:/x";
        assert!(en_su_carpeta(&b.s, id).is_none());
        mirar_carpeta(&b.s, id, &suya.join("MONKEY2.000"));
        let limite = Instant::now() + Duration::from_secs(20);
        while !b.s.juegos_en_carpeta.contains_key(id) {
            assert!(Instant::now() < limite, "no se mira");
            b.vuelta();
            std::thread::sleep(Duration::from_millis(5));
        }
        let donde = en_su_carpeta(&b.s, id).expect("lo es").to_owned();
        assert_eq!(donde, suya);
        // Sin preguntar por ScummVM: en una prueba no está, y no se baja.
        assert!(pedir_el_de(&mut b.s, donde.clone()).is_some());
        assert!(pedir_el_de(&mut b.s, donde).is_none(), "una vez");
        b.programa(Programa::Listo("/Applications/ScummVM.app".into()));
        assert_eq!(b.acabar(), Fase::Abierto);
        assert_eq!(std::fs::read_dir(&suya).expect("sigue").count(), 2);
        assert_eq!(
            std::fs::read_dir(&b.base)
                .expect("base")
                .flatten()
                .filter(|e| e.file_name().to_string_lossy().starts_with('.'))
                .count(),
            0
        );
        let quitables = preparados(&b.s);
        assert!(
            quitables.iter().all(|p| p.carpeta != suya),
            "no se ofrece tirarla"
        );
        // Al quitar una descarga se barren los datos de los juegos, y esta no es de ninguna.
        let id = b.id();
        al_quitar(&mut b.s, &id);
        assert!(suya.join("MONKEY2.001").is_file());
        let (apunta, _) = b.s.jugadas.iter().next().expect("pedido");
        assert!(!apunta.contains("Monkey"), "{apunta}");
    }

    #[test]
    fn sin_analisis_no_se_abre_y_con_el_se_abre_solo() {
        let mut b = Banco::con("entero");
        b.vuelta();
        assert_eq!(*b.fase(), Fase::EnMarcha);
        let dicho = marcha(&b.s, &b.r).expect("en marcha").dicho;
        assert_eq!(dicho, "Comprobando que no traiga nada malo");
        let id = b.id();
        b.limpia(&id);
        assert_eq!(b.acabar(), Fase::Abierto);
        let datos = b.base.join("datos/juegos").join(&id);
        assert!(datos.join("DISCO1.VGA").is_file(), "{datos:?}");
        // Lo suyo no se descomprime también al lado.
        assert!(es_de_un_juego(&b.s, &id));
        assert!(!b.base.join("faro-es").exists());
        assert!(marcha(&b.s, &b.r).is_none() && se_juega(&b.s, &id));
        // Al quitar la descarga se van los datos.
        al_quitar(&mut b.s, &id);
        let limite = Instant::now() + Duration::from_secs(10);
        while datos.exists() {
            assert!(Instant::now() < limite, "no se borran");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!se_juega(&b.s, &id));
    }

    #[test]
    fn lo_que_no_sale_limpio_o_se_quita_no_se_abre() {
        let mut b = Banco::con("sucio");
        let id = b.id();
        b.s.verificaciones.insert(
            id,
            Verificacion::Hecha(Resumen {
                aislados: vec!["a".into()],
                ..Resumen::default()
            }),
        );
        b.vuelta();
        assert!(matches!(b.fase(), Fase::Fallo(m) if m.contains("ha visto algo raro")));
        assert!(!b.base.join("datos/juegos").exists());
        assert!(fallo(&b.s, &b.r).is_some());
        // Mientras no salga limpio no se ofrece jugar; al repetir el análisis, tampoco hasta que acabe.
        let id = b.id();
        assert!(matches!(freno(&b.s, &b.r), Some(Freno::NoLimpia { id: suya, .. }) if suya == id));
        let r = b.r.clone();
        analizar_otra_vez(&mut b.s, &r, &id);
        assert_eq!(freno(&b.s, &b.r), Some(Freno::Analizandose));
        assert!(fallo(&b.s, &b.r).is_none());
        b.limpia(&id);
        assert_eq!(freno(&b.s, &b.r), None);
        let sin_acabar = Verificacion::Hecha(Resumen {
            parcial: true,
            ..Resumen::default()
        });
        assert!(no_se_abre(&sin_acabar).contains("no se ha podido analizar"));

        let mut b = Banco::con("quitado");
        b.vuelta();
        b.s.transferencias.clear();
        b.vuelta();
        assert!(matches!(b.fase(), Fase::Fallo(m) if m.contains("se ha quitado")));
    }

    #[test]
    fn si_falta_el_programa_se_instala_antes_y_solo_pregunta_ante_la_duda() {
        let lista = |firma| {
            Instalacion::Lista(Box::new(Preparada::de_muestra("ScummVM", "1", firma, None)))
        };
        let mut b = Banco::con("programa");
        let id = b.id();
        b.limpia(&id);
        b.programa(Programa::Instalando("motor".into()));
        b.vuelta();
        assert_eq!(
            *b.fase(),
            Fase::EnMarcha,
            "sin el programa no se prepara nada"
        );
        // Lo de siempre: revisado por Apple y sin nada en su sitio. No se pregunta.
        assert!(recibir_instalacion(
            &mut b.s,
            "motor",
            &lista(Firma::Notarizada("Equipo".into()))
        ));
        assert!(b.s.dialogo.is_none());
        let hecha = Instalacion::Hecha("/Applications/ScummVM.app".into());
        assert!(recibir_instalacion(&mut b.s, "motor", &hecha));
        assert_eq!(b.acabar(), Fase::Abierto);
        assert!(
            !recibir_instalacion(&mut b.s, "motor", &hecha),
            "ya no es suya"
        );

        // Sin la firma esperada decide la persona, y cerrar el cuadro es un no.
        let mut b = Banco::con("duda");
        b.limpia(&id);
        b.programa(Programa::Instalando("motor".into()));
        recibir_instalacion(&mut b.s, "motor", &lista(Firma::Anonima));
        b.vuelta();
        assert_eq!(*b.fase(), Fase::EnMarcha, "espera la respuesta");
        assert!(matches!(b.s.dialogo, Some(Dialogo::Instalar { .. })));
        b.s.dialogo = None;
        b.vuelta();
        assert!(matches!(b.fase(), Fase::Fallo(m) if m.contains("Sin ScummVM")));
    }

    #[test]
    fn se_cuenta_primero_el_juego_y_luego_el_programa() {
        let mut b = Banco::con("cuenta");
        let zip = b.base.join("faro-es.zip");
        let id = b.id();
        b.s.transferencias = vec![
            transferencia(&id, 25.0, &zip),
            transferencia("motor", 50.0, &zip),
        ];
        b.programa(Programa::Bajando("motor".into()));
        let m = marcha(&b.s, &b.r).expect("en marcha");
        assert!(
            m.dicho.starts_with("Descargando el juego, 25 %"),
            "{}",
            m.dicho
        );
        assert_eq!(m.avance, Some(0.25));
        b.s.transferencias[0] = transferencia(&id, 100.0, &zip);
        let m = marcha(&b.s, &b.r).expect("en marcha");
        assert!(m.dicho.starts_with("Descargando ScummVM"), "{}", m.dicho);
        b.s.transferencias[1].estado = EstadoDescarga::Pausada;
        let m = marcha(&b.s, &b.r).expect("en marcha");
        assert!(m.dicho.starts_with("En pausa"), "{}", m.dicho);
    }

    /// Aunque Apple lo haya revisado: si se publica una huella y es otra, no es el que se pidió.
    #[test]
    fn un_programa_con_otra_huella_no_se_instala() {
        let (buena, otra) = ("a".repeat(64), "b".repeat(64));
        let llega = |publica: Option<&str>| {
            let mut b = Banco::con("huella");
            let id = b.id();
            b.limpia(&id);
            let recibo = undaload_engines::recibo::Recibo {
                huella_publicada: publica.map(str::to_owned),
                ..Default::default()
            };
            let guardado =
                b.s.entorno
                    .motores()
                    .store()
                    .guardar_recibo("motor", &recibo);
            guardado.expect("recibo");
            b.programa(Programa::Instalando("motor".into()));
            let firma = Firma::Notarizada("Equipo".into());
            let p = Preparada::de_muestra("ScummVM", "1", firma, None).de_un_paquete(&buena);
            let lista = Instalacion::Lista(Box::new(p));
            assert!(recibir_instalacion(&mut b.s, "motor", &lista));
            assert!(b.s.dialogo.is_none(), "ni se pregunta");
            b.fase().clone()
        };
        assert!(matches!(llega(Some(&otra)), Fase::Fallo(m) if m.contains("su huella es otra")));
        assert_eq!(llega(Some(&buena)), Fase::EnMarcha);
        assert_eq!(llega(None), Fase::EnMarcha, "sin ninguna, como siempre");
    }

    #[test]
    fn dos_juegos_a_la_vez_instalan_el_programa_una_vez() {
        let mut b = Banco::con("dos");
        let id = b.id();
        b.limpia(&id);
        let mut otra = b.s.jugadas.values().next().expect("pedido").clone();
        otra.juego.archivos[0].sha256 = "c".repeat(64);
        b.s.jugadas.insert("otra".into(), otra);
        for j in b.s.jugadas.values_mut() {
            j.programa = Programa::Instalando("motor".into());
        }
        let hecha = Instalacion::Hecha("/Applications/ScummVM.app".into());
        assert!(recibir_instalacion(&mut b.s, "motor", &hecha));
        let listo = Programa::Listo("/Applications/ScummVM.app".into());
        assert!(b.s.jugadas.values().all(|j| j.programa == listo));
    }

    #[test]
    fn un_juego_guardado_de_otro_sitio_no_se_pide() {
        let mut b = Banco::con("ajeno");
        b.s.jugadas.clear();
        let id = b.id();
        let mut ajeno = b.s.preferencias.partidas[&id].clone();
        for url in [
            "https://malo.example.org/a.zip",
            "https://downloads.scummvm.org/frs/extras/../../a.zip",
            "https://downloads.sourceforge.net/project/otro/a.zip",
            "https://downloads.sourceforge.net/project/scummvm/extras/%2E%2e/%2e%2e/otro/a.zip",
            "https://downloads.sourceforge.net/project/scummvm/extras/../../otro/a.zip",
        ] {
            ajeno.archivos[0].url = url.into();
            empezar(&mut b.s, ajeno.clone());
            assert!(b.s.jugadas.is_empty(), "{url}");
        }
    }

    #[test]
    fn quitar_un_juego_usa_el_cuadro_de_los_programas_y_se_puede_volver_a_jugar() {
        use crate::desinstalar::{self, Paso, Quitable, Visto};
        let mut b = Banco::con("quitar");
        let (id, clave) = (b.id(), clave_de(&b.r).expect("clave"));
        let carpeta = carpeta_de_juegos(&b.s).expect("juegos").join(&clave);
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        std::fs::write(carpeta.join("DISCO1.VGA"), "datos").expect("datos");
        mirar_listos(&b.s);
        let hasta = |b: &mut Banco, que: &dyn Fn(&State) -> bool| {
            let limite = Instant::now() + Duration::from_secs(60);
            while !que(&b.s) {
                assert!(Instant::now() < limite, "no llega: {:?}", b.s.dialogo);
                runtime::poll(&mut b.s, 0.0, &mut Tx::default());
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        hasta(&mut b, &|s| !s.juegos_listos.is_empty());
        assert!(preparado_de(&b.s, &id).is_none(), "se está preparando");
        b.s.jugadas.clear();
        assert!(matches!(
            desinstalar::de_la_descarga(&b.s, &id),
            Some(Quitable::Juego(j)) if j.titulo == "Faro"
        ));

        assert!(desinstalar::atender(&mut b.s, "quita el juego faro"));
        let en = |s: &State, que: fn(&Paso) -> bool| matches!(&s.dialogo, Some(Dialogo::Desinstalar { paso, .. }) if que(paso));
        hasta(&mut b, &|s| {
            en(s, |p| matches!(p, Paso::Lista(Visto::Juego(5))))
        });
        assert!(carpeta.is_dir(), "preguntar no toca nada");
        desinstalar::quitar_ya(&mut b.s);
        hasta(&mut b, &|s| en(s, |p| matches!(p, Paso::Hecha(_))));
        assert!(!carpeta.exists());
        assert!(desinstalar::todo(&b.s).is_empty());
        // Y está en la Papelera de la app, con su nombre.
        hasta(&mut b, &|s| !s.biblioteca.papelera.is_empty());
        assert!(b.s.biblioteca.papelera[0].nombre().starts_with("Faro"));
        assert!(b.base.join("faro-es.zip").exists() && se_juega(&b.s, &id));
    }

    #[test]
    fn dos_idiomas_del_mismo_juego_no_se_mezclan() {
        let b = Banco::con("idiomas");
        let mut otro = b.r.clone();
        let partida = otro
            .juego
            .as_mut()
            .and_then(|j| j.partida.as_mut())
            .expect("partida");
        let mut textos = partida.piezas[0].clone();
        textos.sha256 = "b".repeat(64);
        partida.piezas.push(textos);
        assert_ne!(clave_de(&b.r), clave_de(&otro));
        assert_ne!(b.r.clave(), otro.clave());
        // La descarga que los representa es la misma: el juego se baja una vez.
        assert_eq!(
            id_de(b.r.partida().unwrap()),
            id_de(otro.partida().unwrap())
        );
    }

    /// «Jugar» es una opción más: la dicen la fila, la ficha, el menú y el asistente.
    #[test]
    fn una_descarga_de_un_juego_ofrece_jugar_si_esta_limpia_y_no_se_esta_preparando() {
        use crate::descarga::{Que, opciones};
        let mut b = Banco::con("opcion");
        let id = b.id();
        let jugar = |b: &Banco| {
            let f = b.s.filas().into_iter().find(|f| f.id == id).expect("fila");
            opciones(&b.s, &f).into_iter().find(|o| o.que == Que::Jugar)
        };
        assert_eq!(jugar(&b), None, "sin analizar");
        let limpia = Verificacion::Hecha(Resumen {
            analizados: 1,
            ..Resumen::default()
        });
        b.s.verificaciones.insert(id.clone(), limpia);
        assert!(jugar(&b).expect("limpia").no.is_some(), "ya está en ello");
        b.s.jugadas.clear();
        assert_eq!(jugar(&b).expect("limpia").no, None);
    }
}
