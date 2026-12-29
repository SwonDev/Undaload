//! Bajar un modelo: todo lo que hace falta y nada más, y dejarlo donde su programa lo busca.
//!
//! Cada archivo grande es una descarga corriente, con su huella, su análisis y su fila en Descargas. Se
//! bajan a una carpeta aparte, en el mismo disco, y solo cuando están todos y el análisis los da por buenos
//! se llevan a su sitio: ningún programa llega a ver un modelo a medias o sin mirar. Los pequeños que los
//! acompañan (ajustes, vocabulario) se traen al final, se comprueban con su huella y se analizan también.
//!
//! [`latir`] mira en cada vuelta qué falta y da el paso siguiente; si se llama de más no pasa nada. Lo que
//! está en marcha se guarda en los ajustes, así que al abrir la app otra vez sigue.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use undaload_engines::EstadoDescarga;
use undaload_engines::destinos::{self, Destino, Manifiesto, Programa};
use undaload_engines::directa::id_con_huella;
use undaload_engines::fallos::Diciendo as _;
use undaload_engines::gate::{Decision, Gate};
use undaload_engines::manager::EngineManager;
use undaload_sources::abierto::Proyecto;
use undaload_sources::cuentas::Sitio;
use undaload_sources::explorar::{Archivo, Opcion, Pieza, Tarjeta};

use super::Noticia as DeExplorar;
use crate::cuentas;
use crate::errores::Sujeto;
use crate::runtime::{self, Evento};
use crate::sitio;
use crate::state::{State, Tono, Verificacion};

/// Lo más que mide un archivo de los que se traen aparte.
const PEQUENO: u64 = 64 * 1024 * 1024;
/// Lo que se espera a que una descarga recién pedida salga en la lista.
const APARECE: Duration = Duration::from_secs(30);
/// Carpeta en la que esperan, junto a la del programa.
const ESPERA: &str = ".undaload-modelos";

/// Lo que hay donde tiene que acabar un archivo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hay {
    Nada,
    /// El mismo, con su huella.
    Ese,
    /// Otro distinto, o a medias.
    Otro,
}

/// Un archivo de los que hacen falta.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Parte {
    url: String,
    tamano: Option<u64>,
    sha256: Option<String>,
    git: Option<String>,
    /// Dónde tiene que acabar.
    lugar: PathBuf,
    /// Se baja con las demás descargas; si no, se trae aparte.
    grande: bool,
}

impl Parte {
    fn id(&self) -> String {
        id_con_huella(&self.url, self.sha256.as_deref())
    }

    /// ¿Parece que ya está? Solo por lo que mide, que es lo que se puede mirar en cada vuelta.
    fn parece_estar(&self) -> bool {
        std::fs::metadata(&self.lugar)
            .is_ok_and(|m| m.is_file() && self.tamano.is_none_or(|t| t == m.len()))
    }

    /// Qué hay en su sitio, de verdad. Lee el archivo entero: nunca en el hilo de la interfaz.
    fn en_su_sitio(&self) -> Hay {
        if self.lugar.symlink_metadata().is_err() {
            Hay::Nada
        } else if self.parece_estar() && destinos::es_ese_archivo(&self.archivo(), &self.lugar) {
            Hay::Ese
        } else {
            Hay::Otro
        }
    }

    /// Lo que se dice si su sitio es de otro archivo: lo de la persona no se pisa.
    fn ocupado(&self) -> String {
        let dicho = |p: Option<&std::ffi::OsStr>| {
            p.map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        tf!(
            "En la carpeta «{}» ya hay otro archivo que se llama «{}», y no se toca. Elige otro sitio o cámbiale el nombre",
            dicho(self.lugar.parent().and_then(Path::file_name)),
            dicho(self.lugar.file_name())
        )
    }

    fn archivo(&self) -> Archivo {
        Archivo {
            ruta: String::new(),
            url: self.url.clone(),
            tamano: self.tamano,
            sha256: self.sha256.clone(),
            git: self.git.clone(),
            pieza: Pieza::Ajustes,
        }
    }
}

/// Lo que hay que recordar para acabar de ponerlo aunque se cierre la app.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Guardado {
    /// Cómo se llama.
    pub titulo: String,
    /// De qué sitio es, por si hay que volver a pedir la cuenta.
    sitio: String,
    /// Repositorio o número.
    id: String,
    revision: Option<String>,
    opcion: String,
    partes: Vec<Parte>,
    /// En qué programa se deja.
    programa: String,
    raiz: PathBuf,
    /// Dónde esperan mientras.
    espera: PathBuf,
}

impl Guardado {
    fn programa(&self) -> Option<Programa> {
        Programa::TODOS
            .into_iter()
            .find(|p| p.id() == self.programa)
    }

    /// Las descargas que lo forman.
    pub fn ids(&self) -> impl Iterator<Item = String> {
        self.partes.iter().filter(|p| p.grande).map(Parte::id)
    }

    /// Lo justo de la tarjeta para volver a hablar de él con Ollama o con la caché.
    fn tarjeta(&self) -> Tarjeta {
        Tarjeta {
            sitio: Sitio::de_id(&self.sitio).unwrap_or(Sitio::HuggingFace),
            id: self.id.clone(),
            nombre: self.titulo.clone(),
            autor: String::new(),
            clase: undaload_sources::explorar::Clase::Chat,
            muestras: Vec::new(),
            base: None,
            licencia: undaload_sources::explorar::Licencia::default(),
            condiciones: None,
            bajadas: 0,
            gusta: 0,
            publicado: None,
            millones: None,
            ocupa: None,
            a_ojo: false,
            disparadores: Vec::new(),
            adultos: false,
            revision: self.revision.clone(),
            web: String::new(),
        }
    }

    fn opcion(&self) -> Opcion {
        Opcion {
            nombre: self.opcion.clone(),
            explicacion: "",
            archivos: self.partes.iter().map(Parte::archivo).collect(),
            juntos: false,
            recomendada: false,
            con_codigo: false,
        }
    }
}

/// Por dónde va.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fase {
    /// Bajando y analizando.
    Bajando,
    /// Llevándolo a su sitio.
    Poniendo,
    /// Ya está, y en qué programa.
    Listo(Programa),
    /// El análisis no lo da por bueno: no se pone solo.
    SinGarantias,
    /// No se pudo, y por qué.
    Fallo(String),
}

/// Un modelo que se está bajando.
#[derive(Clone, Debug)]
pub struct Bajada {
    /// Lo que se recuerda de él.
    pub que: Guardado,
    /// Por dónde va.
    pub fase: Fase,
    vistas: HashSet<String>,
    desde: Instant,
}

impl Bajada {
    pub(crate) fn nueva(que: Guardado) -> Self {
        Self {
            que,
            fase: Fase::Bajando,
            vistas: HashSet::new(),
            desde: Instant::now(),
        }
    }
}

/// Lo que cuenta el trabajo de fondo.
#[derive(Debug)]
pub enum Noticia {
    /// No se ha podido pedir alguna de sus descargas.
    NoPedido(String),
    /// Ya está en su sitio, o por qué no.
    Puesto(Result<(), String>),
}

/// Con qué se conoce la descarga de esta opción de este modelo.
pub fn clave(t: &Tarjeta, version: &str, o: &Opcion) -> String {
    format!("{}/{version}/{}", t.clave(), o.nombre)
}

/// Dónde se dejaría lo que se está mirando: lo elegido o lo que más conviene.
pub fn destino(s: &State) -> Option<Destino> {
    let a = s.explorar.ficha.as_ref()?;
    let o = a.elegida()?;
    let sitios = s.explorar.sitios.as_ref()?;
    let sirven = sitios.para(&a.tarjeta, o);
    a.destino
        .clone()
        .filter(|d| sirven.contains(&d))
        .or_else(|| sirven.first().map(|d| (*d).clone()))
}

/// Pide lo que se está mirando.
pub fn pedir(s: &mut State) {
    let Some(a) = &mut s.explorar.ficha else {
        return;
    };
    let tarjeta = a.tarjeta.clone();
    let (Some(version), Some(o)) = (a.version().cloned(), a.elegida().cloned()) else {
        return;
    };
    if version.cerrada.is_some() {
        return;
    }
    // Al volver con la cuenta puesta se sigue desde aquí.
    a.al_conectar = false;
    if let Some(disco) = falta_disco(s) {
        s.avisar(
            Tono::Mal(Sujeto::llamado(&tarjeta.nombre)),
            sin_disco(&disco),
        );
        return;
    }
    let Some(destino) = destino(s) else {
        s.avisar(
            Tono::Mal(Sujeto::llamado(&tarjeta.nombre)),
            t!("No hay dónde dejarlo"),
        );
        return;
    };
    let clave = clave(&tarjeta, &version.id, &o);
    iniciar(s, clave, &tarjeta, &o, &destino);
}

/// Un repositorio entero elegido en Buscar: queda en su carpeta, dentro de `raiz`, con sus archivos como los espera el
/// programa que lo abra.
pub(crate) fn de_la_busqueda(s: &mut State, proyecto: &Proyecto, o: &Opcion, raiz: PathBuf) {
    let tarjeta = undaload_sources::huggingface::tarjeta(proyecto);
    let destino = Destino {
        programa: Programa::Descargas,
        raiz,
    };
    let clave = clave(&tarjeta, &proyecto.rama, o);
    iniciar(s, clave, &tarjeta, o, &destino);
}

fn iniciar(s: &mut State, clave: String, tarjeta: &Tarjeta, o: &Opcion, destino: &Destino) {
    if s.explorar
        .bajadas
        .get(&clave)
        .is_some_and(|b| matches!(b.fase, Fase::Bajando | Fase::Poniendo))
    {
        return;
    }
    let que = preparar(tarjeta, o, destino);
    let faltan: u64 = que
        .partes
        .iter()
        .filter(|p| !p.parece_estar())
        .filter_map(|p| p.tamano)
        .sum();
    // Si se ve ya que su sitio es de otro, no se baja nada. Lo que mide igual se compara aparte.
    if let Some(p) = que
        .partes
        .iter()
        .find(|p| p.lugar.symlink_metadata().is_ok() && !p.parece_estar())
    {
        s.avisar(Tono::Mal(Sujeto::llamado(&tarjeta.nombre)), p.ocupado());
        return;
    }
    if let Some(libre) = sitio::no_cabe(s, Some(faltan), Some(&destino.raiz)) {
        s.avisar(
            Tono::Mal(Sujeto::llamado(&tarjeta.nombre)),
            sitio::frase(faltan, libre),
        );
        return;
    }
    s.estallar();
    if tarjeta.adultos && tarjeta.sitio == Sitio::Civitai {
        for id in que.ids().collect::<Vec<_>>() {
            crate::continuar::marcar_de_civitai(s, &id);
        }
    }
    empezar(s, clave, que);
}

/// El disco elegido para los modelos que ahora no está, si nadie ha dicho otro sitio para este.
pub fn falta_disco(s: &State) -> Option<String> {
    let elegido = s
        .explorar
        .ficha
        .as_ref()
        .is_some_and(|a| a.destino.is_some());
    s.explorar
        .sitios
        .as_ref()?
        .falta_disco
        .clone()
        .filter(|_| !elegido)
}

/// Lo que se dice entonces.
pub fn sin_disco(disco: &str) -> String {
    tf!("El disco «{disco}», donde guardas tus modelos, no está conectado")
}

fn preparar(t: &Tarjeta, o: &Opcion, d: &Destino) -> Guardado {
    let partes = o
        .archivos
        .iter()
        .map(|a| Parte {
            url: a.url.clone(),
            tamano: a.tamano,
            sha256: a.sha256.clone(),
            git: a.git.clone(),
            lugar: d.lugar(t, o, a),
            grande: a.sha256.is_some()
                && (a.pieza != Pieza::Ajustes || a.tamano.is_none_or(|t| t > PEQUENO)),
        })
        .collect();
    let titulo = if o.nombre == "Completo" || o.archivos.len() == 1 && o.nombre.is_empty() {
        t.nombre.clone()
    } else {
        format!("{} · {}", t.nombre, o.nombre)
    };
    // En el mismo disco que su sitio: llevarlo después es cambiarle el nombre.
    let junto = d.raiz.parent().unwrap_or(&d.raiz);
    let suya =
        undaload_engines::hash::sha256_bytes(format!("{}{}", t.clave(), o.nombre).as_bytes());
    Guardado {
        titulo,
        sitio: t.sitio.id().to_owned(),
        id: t.id.clone(),
        revision: t.revision.clone(),
        opcion: o.nombre.clone(),
        partes,
        programa: d.programa.id().to_owned(),
        raiz: d.raiz.clone(),
        espera: junto.join(ESPERA).join(&suya[..16]),
    }
}

fn empezar(s: &mut State, clave: String, que: Guardado) {
    let grandes: Vec<Parte> = que.partes.iter().filter(|p| p.grande).cloned().collect();
    let cuantas = grandes.len();
    let titulo = que.titulo.clone();
    let (guardar, pedido) = (que.clone(), que.clone());
    let suya = clave.clone();
    runtime::preferir(s, |p| {
        for (i, parte) in grandes.iter().enumerate() {
            let nombre = if cuantas > 1 {
                tf!("{titulo}, parte {} de {cuantas}", i + 1)
            } else {
                titulo.clone()
            };
            p.proyectos.insert(parte.id(), nombre);
        }
        p.modelos.insert(suya, guardar);
    });
    s.explorar.bajadas.insert(clave.clone(), Bajada::nueva(que));
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let fin = tokio::task::spawn_blocking(move || pedir_grandes(&motores, &pedido));
        if let Err(motivo) = fin
            .await
            .diciendo("modelos", t!("No se ha podido empezar"))
            .flatten()
        {
            let noticia = Noticia::NoPedido(motivo);
            buzon.enviar(Evento::Explorar(DeExplorar::Bajada(clave, noticia)));
        }
    });
    s.entorno.pulso().notify_one();
}

/// Da de alta las que falten. Las que ya están en su sitio no se vuelven a bajar, y si alguno es de otro
/// archivo no se empieza.
fn pedir_grandes(motores: &EngineManager, que: &Guardado) -> Result<(), String> {
    let hay = lo_que_hay(que)?;
    if que.programa() == Some(Programa::Ollama)
        && destinos::ollama_tiene_otro(&que.raiz, &que.tarjeta(), &que.opcion())
    {
        return Err(
            t!("Ollama ya tiene otra versión de este modelo con el mismo nombre. Quítala en Ollama y vuelve a intentarlo")
                .into(),
        );
    }
    let grandes = que.partes.iter().zip(hay).filter(|(p, _)| p.grande);
    for (i, (parte, hay)) in grandes.enumerate() {
        if hay == Hay::Ese {
            continue;
        }
        let nombre = parte.lugar.file_name().map(|n| n.to_string_lossy());
        // Dos piezas pueden llamarse igual en carpetas distintas.
        let carpeta = que.espera.join(i.to_string());
        motores
            .agregar_directa_con_huella(
                &parte.url,
                nombre.as_deref(),
                Some(carpeta),
                parte.sha256.as_deref(),
            )
            .map_err(undaload_engines::fallos::en_frase)?;
    }
    Ok(())
}

/// Qué hay ya en el sitio de cada parte. Falla si alguno es de otro archivo.
fn lo_que_hay(que: &Guardado) -> Result<Vec<Hay>, String> {
    que.partes
        .iter()
        .map(|p| match p.en_su_sitio() {
            Hay::Otro => Err(p.ocupado()),
            hay => Ok(hay),
        })
        .collect()
}

/// Retoma lo que estaba en marcha al cerrar la app.
pub(crate) fn reanudar(s: &mut State) {
    for (clave, que) in s.preferencias.modelos.clone() {
        s.explorar
            .bajadas
            .entry(clave)
            .or_insert_with(|| Bajada::nueva(que));
    }
}

/// Llega una noticia del trabajo de fondo.
pub(super) fn recibir(s: &mut State, clave: &str, noticia: Noticia) {
    match noticia {
        Noticia::NoPedido(motivo) | Noticia::Puesto(Err(motivo)) => fallar(s, clave, motivo),
        Noticia::Puesto(Ok(())) => {
            let Some(b) = s.explorar.bajadas.get_mut(clave) else {
                return;
            };
            let programa = b.que.programa().unwrap_or(Programa::Carpeta);
            b.fase = Fase::Listo(programa);
            let titulo = b.que.titulo.clone();
            olvidar(s, clave);
            let dicho = match programa {
                Programa::Carpeta | Programa::Descargas => {
                    tf!("Ya está en {}", programa.nombre().to_lowercase())
                }
                _ => tf!("Ya lo tienes en {}", programa.nombre()),
            };
            s.avisar_de(Tono::Bien, &dicho, &titulo);
            super::mirar_sitios(s);
        }
    }
}

fn olvidar(s: &mut State, clave: &str) {
    if s.preferencias.modelos.contains_key(clave) {
        runtime::preferir(s, |p| {
            p.modelos.remove(clave);
        });
    }
}

fn fallar(s: &mut State, clave: &str, motivo: String) {
    if let Some(b) = s.explorar.bajadas.get_mut(clave) {
        let titulo = b.que.titulo.clone();
        b.fase = Fase::Fallo(motivo);
        s.avisar(
            Tono::Mal(Sujeto::llamado(&titulo)),
            t!("No se ha podido dejar listo el modelo"),
        );
    }
}

/// Deja de contar con él. Lo que ya esté bajando sigue en Descargas.
pub fn dejar(s: &mut State, clave: &str) {
    s.explorar.bajadas.remove(clave);
    olvidar(s, clave);
}

/// Cómo está el conjunto de sus descargas.
#[derive(Clone, Debug, PartialEq)]
enum Conjunto {
    EnCurso,
    /// Todas terminadas y limpias.
    Listas,
    /// Alguna no la da por buena el análisis.
    SinGarantias,
    /// El análisis ha encontrado algo malo.
    ConMalware,
    /// Se ha quitado alguna.
    Quitada,
}

fn conjunto(s: &State, b: &Bajada) -> (Conjunto, Vec<String>) {
    let tarde = b.desde.elapsed() > APARECE;
    let mut vistas = Vec::new();
    let mut peor = Conjunto::Listas;
    for parte in b.que.partes.iter().filter(|p| p.grande) {
        let id = parte.id();
        let Some(f) = s.fila_por_id(&id) else {
            // Antes de darlo por puesto se compara su huella.
            if parte.parece_estar() {
                continue;
            }
            if tarde || b.vistas.contains(&id) {
                return (Conjunto::Quitada, vistas);
            }
            peor = Conjunto::EnCurso;
            continue;
        };
        vistas.push(id.clone());
        if f.estado != EstadoDescarga::Completada || f.comprobando {
            peor = Conjunto::EnCurso;
            continue;
        }
        match s.verificaciones.get(&id) {
            None | Some(Verificacion::Analizando) => peor = Conjunto::EnCurso,
            Some(v) if crate::vista::es_limpia(v) => {}
            Some(Verificacion::Hecha(r)) if !r.aislados.is_empty() || !r.sin_aislar.is_empty() => {
                return (Conjunto::ConMalware, vistas);
            }
            Some(_) if peor == Conjunto::Listas => peor = Conjunto::SinGarantias,
            Some(_) => {}
        }
    }
    (peor, vistas)
}

/// Da los pasos que se puedan dar. Dice si ha cambiado algo.
pub(super) fn latir(s: &mut State) -> bool {
    let en_marcha: Vec<String> = s
        .explorar
        .bajadas
        .iter()
        .filter(|(_, b)| b.fase == Fase::Bajando)
        .map(|(c, _)| c.clone())
        .collect();
    let mut cambio = false;
    for clave in en_marcha {
        let (como, vistas) = conjunto(s, &s.explorar.bajadas[&clave]);
        let Some(b) = s.explorar.bajadas.get_mut(&clave) else {
            continue;
        };
        b.vistas.extend(vistas);
        match como {
            Conjunto::EnCurso => continue,
            Conjunto::Listas => poner(s, &clave),
            Conjunto::SinGarantias => b.fase = Fase::SinGarantias,
            Conjunto::ConMalware => {
                b.fase =
                    Fase::Fallo(t!("El análisis ha encontrado algo malo y lo ha apartado").into());
                olvidar(s, &clave);
            }
            Conjunto::Quitada => dejar(s, &clave),
        }
        cambio = true;
    }
    cambio
}

/// Ponerlo aunque el análisis no lo dé por bueno: lo decide la persona, sabiéndolo.
pub fn poner_igualmente(s: &mut State, clave: &str) {
    if s.explorar
        .bajadas
        .get(clave)
        .is_some_and(|b| b.fase == Fase::SinGarantias)
    {
        poner(s, clave);
    }
}

/// Vuelve a intentar lo que no se pudo dejar listo.
pub fn otra_vez(s: &mut State, clave: &str) {
    if let Some(b) = s.explorar.bajadas.get(clave)
        && matches!(b.fase, Fase::Fallo(_))
    {
        let que = b.que.clone();
        empezar(s, clave.to_owned(), que);
    }
}

fn poner(s: &mut State, clave: &str) {
    let Some(b) = s.explorar.bajadas.get_mut(clave) else {
        return;
    };
    b.fase = Fase::Poniendo;
    let que = b.que.clone();
    let clave = clave.to_owned();
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    let analizador = s.entorno.analizador();
    // Mientras se lleva, la app no se cierra sola para ponerse al día.
    let a_medias = s.entorno.a_medias();
    s.entorno.lanzar(async move {
        let fin = colocar(&motores, analizador, &que).await;
        let noticia = Noticia::Puesto(fin);
        buzon.enviar(Evento::Explorar(DeExplorar::Bajada(clave, noticia)));
        drop(a_medias);
    });
}

/// Lleva cada archivo a su sitio y trae los pequeños.
async fn colocar(
    motores: &EngineManager,
    analizador: Option<impl FnOnce() -> Gate + Send + 'static>,
    que: &Guardado,
) -> Result<(), String> {
    let frase = undaload_engines::fallos::en_frase;
    if let Some(disco) = undaload_engines::salud::volumen_ausente(&que.raiz) {
        return Err(sin_disco(&disco));
    }
    let mirar = que.clone();
    let hay = tokio::task::spawn_blocking(move || lo_que_hay(&mirar))
        .await
        .diciendo("modelos", t!("No se ha podido mirar su carpeta"))??;
    let faltan: Vec<&Parte> = que
        .partes
        .iter()
        .zip(hay)
        .filter(|(_, hay)| *hay == Hay::Nada)
        .map(|(p, _)| p)
        .collect();
    // Primero los pequeños: si alguno no llega, el programa no ve un modelo al que le falta algo.
    let mut pequenos = Vec::new();
    for parte in faltan.iter().filter(|p| !p.grande) {
        let tope = usize::try_from(PEQUENO).unwrap_or(usize::MAX);
        let bytes = motores.traer(&parte.url, tope).await.map_err(frase)?;
        if !destinos::es_el_que_se_vio(&parte.archivo(), &bytes) {
            return Err(t!(
                "Uno de sus archivos ha cambiado desde que se eligió. Vuelve a abrir su ficha"
            )
            .into());
        }
        pequenos.push((parte, bytes));
    }
    let mut aparte = Vec::new();
    for (i, (parte, bytes)) in pequenos.iter().enumerate() {
        // Se miran con su nombre, porque de él depende cómo, y antes de ponerlos.
        let nombre = parte.lugar.file_name().unwrap_or_default();
        let ruta = que.espera.join(format!("p{i}")).join(nombre);
        undaload_engines::guardado::guardar(&ruta, bytes).map_err(frase)?;
        aparte.push(ruta);
    }
    if let Some(analizador) = analizador.filter(|_| !aparte.is_empty()) {
        let (por_mirar, asa) = (aparte.clone(), tokio::runtime::Handle::current());
        // Lee los archivos enteros y puede esperar al antivirus: en su propio hilo.
        tokio::task::spawn_blocking(move || {
            let gate = analizador();
            for ruta in &por_mirar {
                let visto = asa
                    .block_on(gate.verificar(ruta, None, None))
                    .map_err(frase)?;
                if visto.decision != Decision::Instalar {
                    let _ = std::fs::remove_file(ruta);
                    return Err(t!(
                        "El análisis no da por bueno uno de los archivos que lo acompañan"
                    )
                    .to_owned());
                }
            }
            Ok(())
        })
        .await
        .diciendo("modelos", t!("El análisis se ha interrumpido"))
        .flatten()?;
    }
    for parte in faltan.iter().filter(|p| p.grande) {
        let carpeta = parte.lugar.parent().ok_or(t!("No se sabe dónde dejarlo"))?;
        let puesto = motores
            .llevar_directa(&parte.id(), carpeta)
            .await
            .map_err(frase)?;
        if puesto != parte.lugar {
            return Err(parte.ocupado());
        }
    }
    for ((parte, _), aparte) in pequenos.iter().zip(&aparte) {
        destinos::poner(aparte, &parte.lugar).map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                parte.ocupado()
            } else {
                undaload_engines::fallos::frase(&e)
            }
        })?;
    }
    match que.programa() {
        Some(Programa::CacheHf) => {
            destinos::apuntar_revision(&que.raiz, &que.tarjeta()).map_err(frase)?;
        }
        Some(Programa::Ollama) => en_ollama(motores, que).await?,
        _ => {}
    }
    limpiar(&que.espera);
    Ok(())
}

async fn en_ollama(motores: &EngineManager, que: &Guardado) -> Result<(), String> {
    let frase = undaload_engines::fallos::en_frase;
    let (t, o) = (que.tarjeta(), que.opcion());
    let tope = destinos::PIEZA_DE_OLLAMA as usize;
    let texto = motores
        .traer(&destinos::url_de_manifiesto(&t, &o), tope)
        .await
        .map_err(frase)?;
    let manifiesto = Manifiesto::leer(&String::from_utf8_lossy(&texto), &o).map_err(frase)?;
    let mut piezas = Vec::new();
    for (huella, _) in &manifiesto.piezas {
        let url = destinos::url_de_pieza(&t, huella);
        piezas.push((
            huella.clone(),
            motores.traer(&url, tope).await.map_err(frase)?,
        ));
    }
    manifiesto
        .apuntar(&que.raiz, &t, &o, &piezas)
        .map_err(frase)
}

/// Quita las carpetas de espera que hayan quedado vacías; si queda algo dentro, se deja.
fn limpiar(espera: &Path) {
    if let Ok(dentro) = std::fs::read_dir(espera) {
        for carpeta in dentro.flatten() {
            let _ = std::fs::remove_dir(carpeta.path());
        }
    }
    let _ = std::fs::remove_dir(espera);
    if let Some(todas) = espera.parent().filter(|p| p.ends_with(ESPERA)) {
        let _ = std::fs::remove_dir(todas);
    }
}

/// Cuánto lleva, de 0 a 1, entre todas sus descargas.
pub fn avance(s: &State, b: &Bajada) -> Option<f32> {
    let (mut bajado, mut total) = (0.0, 0.0);
    for parte in b.que.partes.iter().filter(|p| p.grande) {
        let mide = parte.tamano? as f64;
        total += mide;
        bajado += match s.fila_por_id(&parte.id()) {
            Some(f) => mide * f.progreso.clamp(0.0, 100.0) / 100.0,
            None if parte.parece_estar() => mide,
            None => 0.0,
        };
    }
    (total > 0.0).then_some((bajado / total) as f32)
}

/// Lo que le falta a alguna de sus descargas para seguir: la cuenta o unas condiciones.
pub fn falta<'a>(
    s: &'a State,
    b: &Bajada,
) -> Option<&'a (undaload_sources::cuentas::Falta, Option<String>)> {
    b.que.ids().find_map(|id| s.faltas.get(&id))
}

/// Por qué está parada alguna, si no es por la cuenta.
pub fn parada(s: &State, b: &Bajada) -> Option<String> {
    b.que.ids().find_map(|id| {
        s.fila_por_id(&id)
            .filter(|f| f.estado == EstadoDescarga::Error)?;
        Some(s.motivos.get(&id).cloned().unwrap_or_else(|| {
            t!("No se ha podido descargar. En Descargas verás por qué").to_owned()
        }))
    })
}

/// Vuelve a pedir la ficha de lo que se quiso bajar sin tener permiso, por si ya se ha dado.
pub(super) fn seguir_paradas(s: &mut State) {
    let pendiente = s
        .explorar
        .ficha
        .as_ref()
        .is_some_and(|a| a.al_conectar && cuentas::lista(s, a.tarjeta.sitio));
    if pendiente {
        pedir(s);
    }
}

/// La descarga de lo que se está mirando, en la fase que se diga, para las escenas y las pruebas.
pub(crate) fn de_prueba(s: &mut State, fase: Fase) -> String {
    let (Some(a), Some(d)) = (&s.explorar.ficha, destino(s)) else {
        return String::new();
    };
    let (Some(v), Some(o)) = (a.version(), a.elegida()) else {
        return String::new();
    };
    let clave = clave(&a.tarjeta, &v.id, o);
    let mut b = Bajada::nueva(preparar(&a.tarjeta, o, &d));
    b.fase = fase;
    s.explorar.bajadas.insert(clave.clone(), b);
    clave
}
