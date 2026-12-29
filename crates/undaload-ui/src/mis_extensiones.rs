//! Las extensiones de la persona dentro de la app: se guardan, se prueban, se encienden, se les pregunta y se hace lo que
//! piden. Quien pinta y quien actúa es la app; ellas corren encerradas, en su propio proceso (`undaload-extensiones`).
//!
//! Sin ninguna puesta, nada de esto corre ni se ve.

use std::collections::{HashMap, VecDeque};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use rune::{TextEdit, Tx};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use undaload_engines::de_paso::escribir_entero;
use undaload_engines::fallos;
use undaload_extensiones::ensayo::Muestra;
use undaload_extensiones::trato::{Entrada, Formato, Orden, Pieza, Salida, Valor};
use undaload_extensiones::{Clase, EXTENSION, Extension, Hace, TOPE};

use crate::errores::{Aviso, Lleva, Sujeto};
use crate::runtime::{self, Evento};
use crate::state::{Dialogo, Pantalla, State, Tono};

mod datos;
mod escribir;
pub(crate) mod fuente;
mod obrero;

pub use escribir::{SinElla, escribir};
pub use fuente::falta_escribirla;
use obrero::Pide;

/// Dónde están, dentro de la carpeta de datos.
const CARPETA: &str = "extensiones";
/// Más no se leen.
const MAXIMO: usize = 40;
/// Los fallos seguidos con los que se apaga.
const FALLOS: u8 = 3;
/// Cada cuánto se le pregunta a una que está a la vista, como mucho.
const CADA: Duration = Duration::from_secs(1);
/// Las órdenes que puede dar en una hora.
const POR_HORA: usize = 600;
const UNA_HORA: Duration = Duration::from_secs(3600);
/// Lo que ha tocado una regla no la vuelve a despertar en este rato: si no, dos órdenes contrarias no acabarían nunca.
const SIN_ECO: Duration = Duration::from_secs(60);
/// Filas a las que se les pide su columna de una vez.
const FILAS: usize = 60;

/// Una que tiene puesta.
#[derive(Debug)]
pub struct Puesta {
    /// El nombre de su archivo, sin lo de detrás.
    pub id: String,
    pub x: Arc<Extension>,
    pub encendida: bool,
    /// Por qué se ha apagado sin que nadie lo pida.
    pub motivo: Option<String>,
    /// Lo que quiere encontrarse la próxima vez.
    recuerda: Map<String, Value>,
    fallos: u8,
    /// Lo último que ha contestado.
    pub piezas: Vec<Pieza>,
    pub columna: HashMap<String, (Valor, Formato)>,
    /// Con qué se le preguntó, por fila; vacía, si no va por filas.
    antes: HashMap<String, Entrada>,
    cuando: Option<Instant>,
    esperan: usize,
    ordenes: VecDeque<Instant>,
    tocadas: HashMap<String, Instant>,
    /// Se probó con otra versión de la app.
    por_repasar: bool,
}

/// Lo que se guarda de cada una, aparte de su archivo.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Guardado {
    /// De la ficha y el código que se aceptaron. Si no es la del archivo, alguien lo ha cambiado: hay que aceptarla otra vez.
    aceptada: String,
    encendida: bool,
    motivo: Option<String>,
    recuerda: Map<String, Value>,
    /// Con qué versión de la app se probó.
    probada: String,
}

/// Las que tiene, y con quién habla para ejecutarlas.
#[derive(Debug, Default)]
pub struct MisExtensiones {
    pub todas: Vec<Puesta>,
    obrero: Option<Sender<Pide>>,
    /// La de antes del último cambio: si no había, al volver se quita.
    antes: Option<(String, Option<Arc<Extension>>)>,
    /// Cómo estaba cada descarga, para saber qué ha pasado.
    vistas: Option<HashMap<String, datos::Como>>,
    hora: Option<i64>,
    /// Lo que una acción quiere dejar en el portapapeles.
    copiar: Option<String>,
    cuadros: u64,
}

/// El cuadro que se lee antes de poner o cambiar una.
#[derive(Clone, Debug)]
pub struct Cuadro {
    numero: u64,
    /// La que se propone. Nada, mientras lo escrito no se entienda.
    pub x: Option<Extension>,
    /// A cuál sustituye.
    pub cambia: Option<String>,
    pub paso: Paso,
    /// El archivo entero, para leerlo y tocarlo.
    pub texto: TextEdit,
    pub codigo: bool,
    /// Si la ha escrito Undine, con qué palabras de la persona.
    pub pedido: Option<String>,
}

#[derive(Clone, Debug)]
pub enum Paso {
    Probando,
    /// Cómo queda con datos de ejemplo.
    Lista(Vec<Muestra>),
    Falla(String),
}

/// Lo que llega de su hilo.
#[derive(Debug)]
pub enum Noticia {
    /// Lo que ha contestado esa, a qué fila si va por filas, o por qué no. Verdadero, si es culpa suya.
    Dice(String, String, Result<Salida, (String, bool)>),
    /// Cómo ha ido la prueba de ese cuadro.
    Ensayada(u64, Result<Vec<Muestra>, String>),
    /// Y la de una que ya estaba, al estrenar versión.
    Repasada(String, Result<Vec<Muestra>, String>),
    /// La ha escrito Undine, o por qué no: a qué llamada se le cuenta, con qué palabras y a cuál sustituye.
    Escrita {
        llamada: String,
        pedido: String,
        cambia: Option<String>,
        hecha: Box<Result<(Extension, Vec<Muestra>), SinElla>>,
    },
}

impl Puesta {
    fn nueva(id: &str, x: Arc<Extension>) -> Self {
        Self {
            id: id.to_owned(),
            x,
            encendida: true,
            motivo: None,
            recuerda: Map::new(),
            fallos: 0,
            piezas: Vec::new(),
            columna: HashMap::new(),
            antes: HashMap::new(),
            cuando: None,
            esperan: 0,
            ordenes: VecDeque::new(),
            tocadas: HashMap::new(),
            por_repasar: false,
        }
    }

    pub fn nombre(&self) -> &str {
        &self.x.ficha.nombre
    }

    pub fn clase(&self) -> Clase {
        self.x.ficha.clase
    }

    /// Olvida lo que enseñaba: lo de una apagada no es de ahora.
    fn callar(&mut self) {
        self.piezas.clear();
        self.columna.clear();
        self.antes.clear();
        self.esperan = 0;
    }
}

impl MisExtensiones {
    /// Las de esa carpeta, por su nombre. Una rota no impide leer las demás.
    pub fn leer(datos: &Path) -> Self {
        let carpeta = datos.join(CARPETA);
        let archivos = std::fs::read_dir(&carpeta).into_iter().flatten().flatten();
        let mut todas: Vec<Puesta> = archivos
            .map(|e| e.path())
            .filter(|r| es_extension(r))
            .filter_map(|r| {
                let id = r.file_stem()?.to_str()?.to_owned();
                match de_archivo(&r) {
                    Ok(x) => Some(guardada(&carpeta, &id, x)),
                    Err(motivo) => {
                        undaload_sistema::diario::anotar("extensiones", &motivo);
                        None
                    }
                }
            })
            .take(MAXIMO)
            .collect();
        ordenar(&mut todas);
        Self {
            todas,
            ..Self::default()
        }
    }

    pub fn una(&self, id: &str) -> Option<&Puesta> {
        self.todas.iter().find(|p| p.id == id)
    }

    fn mut_una(&mut self, id: &str) -> Option<&mut Puesta> {
        self.todas.iter_mut().find(|p| p.id == id)
    }

    /// Las encendidas de esa clase.
    pub fn de(&self, clase: Clase) -> impl Iterator<Item = &Puesta> {
        let suya = move |p: &&Puesta| p.encendida && p.clase() == clase;
        self.todas.iter().filter(suya)
    }
}

fn guardada(carpeta: &Path, id: &str, x: Extension) -> Puesta {
    let g: Guardado = std::fs::read(carpeta.join(format!("{id}.json")))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let mut p = Puesta::nueva(id, Arc::new(x));
    p.recuerda = g.recuerda;
    p.por_repasar = g.probada != env!("CARGO_PKG_VERSION");
    if g.aceptada == p.x.huella() {
        p.encendida = g.encendida;
        p.motivo = g.motivo;
    } else {
        p.encendida = false;
        p.motivo = Some(t!("Ha cambiado por fuera: léela antes de encenderla").to_owned());
    }
    p
}

fn ordenar(todas: &mut [Puesta]) {
    todas.sort_by_cached_key(|p| (crate::formato::llano(p.nombre()), p.id.clone()));
}

/// ¿Es una extensión, por cómo acaba?
pub fn es_extension(ruta: &Path) -> bool {
    ruta.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION))
}

fn de_archivo(ruta: &Path) -> Result<Extension, String> {
    use std::io::Read as _;
    let no = || t!("No es una extensión de Undaload, o está a medias").to_owned();
    let datos = ruta.symlink_metadata().map_err(|e| fallos::causa(&e))?;
    if !datos.is_file() || datos.len() > TOPE as u64 {
        return Err(no());
    }
    let mut texto = String::new();
    std::fs::File::open(ruta)
        .and_then(|a| a.take(TOPE as u64).read_to_string(&mut texto))
        .map_err(|_| no())?;
    Extension::leer(&texto).map_err(|e| e.to_string())
}

fn carpeta(s: &State) -> Option<PathBuf> {
    Some(s.entorno.donde_vive()?.0.join(CARPETA))
}

fn escribir_en(ruta: &Path, texto: &str) -> Result<(), String> {
    escribir_entero(ruta, "extension", |mut a| {
        a.write_all(texto.as_bytes())
            .and_then(|()| a.sync_all())
            .map_err(|e| fallos::causa(&e))
    })
}

/// Deja en el disco cómo está, detrás de la ventana: ya se ve, y si no cabe se dice. Su archivo, solo si ha cambiado: es lo que se comparte.
fn guardar(s: &State, id: &str, tambien_su_archivo: bool) {
    let (Some(carpeta), Some(p)) = (carpeta(s), s.mis_extensiones.una(id)) else {
        return;
    };
    let (id, nombre, x) = (id.to_owned(), p.nombre().to_owned(), Arc::clone(&p.x));
    let g = Guardado {
        aceptada: x.huella(),
        encendida: p.encendida,
        motivo: p.motivo.clone(),
        recuerda: p.recuerda.clone(),
        probada: env!("CARGO_PKG_VERSION").to_owned(),
    };
    let hacer = move || {
        std::fs::create_dir_all(&carpeta).map_err(|e| fallos::causa(&e))?;
        if tambien_su_archivo {
            escribir_en(&carpeta.join(format!("{id}.{EXTENSION}")), &x.escribir())?;
        }
        let texto = serde_json::to_string_pretty(&g).map_err(|e| fallos::causa(&e))?;
        escribir_en(&carpeta.join(format!("{id}.json")), &texto)
    };
    s.entorno.en_fila_y(hacer, move |s, hecho| {
        if let Err(motivo) = hecho {
            s.avisar(Tono::Mal(Sujeto::llamado(&nombre)), motivo);
        }
    });
}

fn borrar(s: &State, id: &str) {
    let Some(c) = carpeta(s) else { return };
    let suyos = [EXTENSION, "json"].map(|cola| c.join(format!("{id}.{cola}")));
    s.entorno.en_fila(move || {
        for ruta in suyos {
            let _ = std::fs::remove_file(ruta);
        }
    });
}

fn id_nuevo(nombre: &str, hay: &[Puesta]) -> String {
    let llano: String = crate::formato::llano(nombre)
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .take(40)
        .collect();
    let base = match llano.trim_matches('-') {
        "" => "extension",
        b => b,
    };
    std::iter::once(base.to_owned())
        .chain((2..).map(|n| format!("{base}-{n}")))
        .find(|id| hay.iter().all(|p| p.id != *id))
        .expect("no hay infinitas")
}

/// Enseña una antes de ponerla: se prueba con datos de mentira y se lee qué puede hacer. `cambia` es la que sustituye.
pub fn proponer(s: &mut State, x: Extension, cambia: Option<String>) {
    s.mis_extensiones.cuadros += 1;
    let numero = s.mis_extensiones.cuadros;
    probar(s, &x, move |hecho| Noticia::Ensayada(numero, hecho));
    let cuadro = Cuadro {
        numero,
        texto: TextEdit::new(x.escribir()),
        x: Some(x),
        cambia,
        paso: Paso::Probando,
        codigo: false,
        pedido: None,
    };
    s.abrir(Dialogo::Extension(Box::new(cuadro)));
}

/// La prueba tarda poco, pero arranca un proceso: va en su hilo.
fn probar(
    s: &State,
    x: &Extension,
    noticia: impl FnOnce(Result<Vec<Muestra>, String>) -> Noticia + Send + 'static,
) {
    let (x, buzon) = (x.clone(), s.entorno.buzon());
    std::thread::spawn(move || {
        let hecho = obrero::ensayar(&x);
        buzon.enviar(Evento::Extension(Box::new(noticia(hecho))));
    });
}

/// Han tocado el código en el cuadro: se lee y se prueba otra vez lo que ponga.
pub fn probar_lo_escrito(s: &mut State) {
    let Some(Dialogo::Extension(c)) = &mut s.dialogo else {
        return;
    };
    s.mis_extensiones.cuadros += 1;
    c.numero = s.mis_extensiones.cuadros;
    let numero = c.numero;
    match Extension::leer(&c.texto.text) {
        Ok(x) => {
            c.paso = Paso::Probando;
            c.x = Some(x.clone());
            probar(s, &x, move |hecho| Noticia::Ensayada(numero, hecho));
        }
        Err(e) => {
            c.x = None;
            c.paso = Paso::Falla(e.to_string());
        }
    }
}

/// ¿Lo que se lee en el cuadro es lo que se ha probado? Si no, no se puede poner.
pub fn se_puede_poner(c: &Cuadro) -> bool {
    let igual = |x: &Extension| c.texto.text.trim_end() == x.escribir().trim_end();
    matches!(c.paso, Paso::Lista(_)) && c.x.as_ref().is_some_and(igual) && !falta_escribirla(c)
}

/// La persona ha dicho que sí.
pub fn poner(s: &mut State) {
    let Some(Dialogo::Extension(c)) = &s.dialogo else {
        return;
    };
    if !se_puede_poner(c) {
        return;
    }
    let (Some(x), cambia) = (c.x.clone(), c.cambia.clone()) else {
        return;
    };
    s.dialogo = None;
    let nombre = x.ficha.nombre.clone();
    match dejar(s, cambia.as_deref(), Arc::new(x)) {
        Ok(antes) => {
            s.mis_extensiones.antes = Some(antes);
            crate::directo::se_ha_contestado(s, &nombre, true);
            let dicho = if cambia.is_some() {
                tf!("«{nombre}» cambiada")
            } else {
                tf!("«{nombre}» puesta")
            };
            avisar(s, dicho, Lleva::VolverDeLaExtension);
        }
        Err(motivo) => s.avisar(Tono::Mal(Sujeto::llamado(&nombre)), motivo),
    }
}

/// La deja puesta y encendida. Dice cuál es y qué había en su sitio.
fn dejar(
    s: &mut State,
    cambia: Option<&str>,
    x: Arc<Extension>,
) -> Result<(String, Option<Arc<Extension>>), String> {
    let puesto = cambia.and_then(|id| s.mis_extensiones.todas.iter().position(|p| p.id == id));
    if puesto.is_none() && s.mis_extensiones.todas.len() >= MAXIMO {
        return Err(tf!("Ya tienes {MAXIMO} extensiones: quita alguna antes"));
    }
    let id = puesto.map_or_else(
        || id_nuevo(&x.ficha.nombre, &s.mis_extensiones.todas),
        |i| s.mis_extensiones.todas[i].id.clone(),
    );
    let mut nueva = Puesta::nueva(&id, x);
    let era = puesto.map(|i| s.mis_extensiones.todas.remove(i));
    if let Some(era) = &era {
        nueva.recuerda.clone_from(&era.recuerda);
    }
    s.mis_extensiones.todas.push(nueva);
    ordenar(&mut s.mis_extensiones.todas);
    s.mis_extensiones.soltar(&id);
    guardar(s, &id, true);
    Ok((id, era.map(|p| p.x)))
}

fn avisar(s: &mut State, texto: String, lleva: Lleva) {
    s.poner_aviso(Aviso {
        texto,
        detalle: String::new(),
        tono: Tono::Bien,
        hasta: None,
        lleva: Some(lleva),
    });
}

/// Enciende o apaga una. La que se apagó por algo se vuelve a leer antes.
pub fn alternar(s: &mut State, id: &str) {
    let Some(p) = s.mis_extensiones.mut_una(id) else {
        return;
    };
    if !p.encendida && p.motivo.is_some() {
        let x = (*p.x).clone();
        return proponer(s, x, Some(id.to_owned()));
    }
    p.encendida = !p.encendida;
    p.fallos = 0;
    if !p.encendida {
        p.callar();
        s.mis_extensiones.soltar(id);
    }
    guardar(s, id, false);
}

/// La lee otra vez, con su código, para mirarla o cambiarla.
pub fn abrir_la_suya(s: &mut State, id: &str) {
    if let Some(x) = s.mis_extensiones.una(id).map(|p| (*p.x).clone()) {
        proponer(s, x, Some(id.to_owned()));
    }
}

pub fn quitar(s: &mut State, id: &str) {
    let Some(i) = s.mis_extensiones.todas.iter().position(|p| p.id == id) else {
        return;
    };
    let era = s.mis_extensiones.todas.remove(i);
    s.mis_extensiones.soltar(id);
    borrar(s, id);
    let nombre = era.nombre().to_owned();
    s.mis_extensiones.antes = Some((id.to_owned(), Some(era.x)));
    avisar(s, tf!("«{nombre}» quitada"), Lleva::VolverDeLaExtension);
}

/// Deshace lo último: la nueva se va, y la que se quitó o se cambió vuelve como estaba. Ya se había aceptado.
pub fn volver(s: &mut State) {
    let Some((id, era)) = s.mis_extensiones.antes.take() else {
        return;
    };
    s.mis_extensiones.todas.retain(|p| p.id != id);
    s.mis_extensiones.soltar(&id);
    let Some(x) = era else {
        return borrar(s, &id);
    };
    s.mis_extensiones.todas.push(Puesta::nueva(&id, x));
    ordenar(&mut s.mis_extensiones.todas);
    guardar(s, &id, true);
}

/// ¿Hay algo que deshacer?
pub fn se_puede_volver(s: &State) -> bool {
    s.mis_extensiones.antes.is_some()
}

/// Han llegado archivos de extensión, del Finder o soltados. Devuelve los que no lo son.
pub fn atender(s: &mut State, rutas: &[PathBuf]) -> Vec<PathBuf> {
    let (suyas, resto): (Vec<PathBuf>, Vec<PathBuf>) =
        rutas.iter().cloned().partition(|r| es_extension(r));
    if let Some(ruta) = suyas.first() {
        match de_archivo(ruta) {
            Ok(x) => proponer(s, x, None),
            Err(motivo) => s.avisar(Tono::Mal(Sujeto::archivo(ruta)), motivo),
        }
    }
    resto
}

/// Los archivos de todas, para llevarlas a otro Mac. Ni lo que recuerdan ni que aquí se aceptaron.
pub fn para_llevar(s: &State) -> Vec<String> {
    s.mis_extensiones
        .todas
        .iter()
        .map(|p| p.x.escribir())
        .collect()
}

/// Suma las que vienen de otro Mac, apagadas: el sí de allí no vale aquí. Las que ya tiene no se repiten, y lo que no se entienda
/// no llega.
pub fn traer(s: &mut State, archivos: &[String]) {
    for archivo in archivos {
        let Ok(x) = Extension::leer(archivo) else {
            continue;
        };
        let suyas = &s.mis_extensiones.todas;
        if suyas.len() >= MAXIMO || suyas.iter().any(|p| *p.x == x) {
            continue;
        }
        let id = id_nuevo(&x.ficha.nombre, suyas);
        let mut p = Puesta::nueva(&id, Arc::new(x));
        p.encendida = false;
        p.motivo = Some(t!("Viene de otro Mac: léela antes de encenderla").to_owned());
        s.mis_extensiones.todas.push(p);
        guardar(s, &id, true);
    }
    ordenar(&mut s.mis_extensiones.todas);
}

/// Guarda una copia para pasársela a otro. Va el archivo solo: ni lo que recuerda ni que aquí se aceptó.
pub fn compartir(s: &mut State, id: &str, tx: &mut Tx) {
    let Some(x) = s.mis_extensiones.una(id).map(|p| Arc::clone(&p.x)) else {
        return;
    };
    let nombre = x.ficha.nombre.clone();
    let opciones = rune::FileDialogOptions {
        file_name: Some(format!("{}.{EXTENSION}", nombre.replace(['/', ':'], "-"))),
        ..rune::FileDialogOptions::default()
    };
    tx.save_file(opciones, move |s: &mut State, elegido, _| match elegido {
        Ok(Some(ruta)) => {
            let hacer = move || escribir_en(&ruta, &x.escribir());
            s.entorno.en_fila_y(hacer, move |s, hecho| match hecho {
                Ok(()) => s.avisar(Tono::Bien, tf!("«{nombre}» guardada para compartir")),
                Err(motivo) => s.avisar(Tono::Mal(Sujeto::llamado(&nombre)), motivo),
            });
        }
        Ok(None) => {}
        Err(e) => runtime::sin_selector(s, &e, t!("archivos")),
    });
}

/// Al abrir una versión nueva se prueban otra vez las encendidas: la que falle queda apagada, con su código intacto.
pub(crate) fn repasar(s: &mut State) {
    let viejas: Vec<(String, Arc<Extension>)> = s
        .mis_extensiones
        .todas
        .iter()
        .filter(|p| p.encendida && p.por_repasar)
        .map(|p| (p.id.clone(), Arc::clone(&p.x)))
        .collect();
    for (id, x) in viejas {
        probar(s, &x, move |hecho| Noticia::Repasada(id, hecho));
    }
}

/// La apaga sin que nadie lo pida, y lo dice una vez.
fn apagar_por(s: &mut State, id: &str, motivo: String) {
    let Some(p) = s.mis_extensiones.mut_una(id) else {
        return;
    };
    let nombre = p.nombre().to_owned();
    p.encendida = false;
    p.fallos = 0;
    p.motivo = Some(motivo);
    p.callar();
    s.mis_extensiones.soltar(id);
    guardar(s, id, false);
    avisar(
        s,
        tf!("«{nombre}» ha fallado y la he apagado"),
        Lleva::VerLaExtension,
    );
}

/// Desde el aviso de que ha fallado: abre la que se apagó, con su porqué.
pub fn ver_la_que_fallo(s: &mut State) {
    let suya = |p: &&Puesta| !p.encendida && p.motivo.is_some();
    if let Some(id) = s
        .mis_extensiones
        .todas
        .iter()
        .find(suya)
        .map(|p| p.id.clone())
    {
        abrir_la_suya(s, &id);
    }
}

/// Con la búsqueda privada puesta o el candado echado no corre ninguna: lo que hay entonces no es para ellas.
fn paradas(s: &State) -> bool {
    s.preferencias.privada || crate::candado::cerrado(s)
}

/// Se ha elegido una acción en el menú de una descarga.
pub fn accion(s: &mut State, id: &str, fila: &str) {
    if paradas(s) {
        return;
    }
    let Some(x) = s.mis_extensiones.una(id).map(|p| Arc::clone(&p.x)) else {
        return;
    };
    let Some(suya) = datos::de_la_fila(s, fila) else {
        return;
    };
    let e = Entrada {
        fila: Some(suya),
        ..datos::entrada(s, &x.ficha)
    };
    let e = e.para(&x.ficha);
    s.mis_extensiones
        .preguntar(&s.entorno, id, String::new(), e);
}

/// Las acciones que hay para esa descarga: la clave y el nombre de cada una.
pub fn acciones(s: &State, fila: &str) -> Vec<(String, String)> {
    if paradas(s) || s.mis_extensiones.de(Clase::Accion).next().is_none() {
        return Vec::new();
    }
    if datos::de_la_fila(s, fila).is_none() {
        return Vec::new();
    }
    let una = |p: &Puesta| (p.id.clone(), p.nombre().to_owned());
    s.mis_extensiones.de(Clase::Accion).map(una).collect()
}

/// Abre un panel en su hoja.
pub fn abrir_panel(s: &mut State, id: &str) {
    if s.mis_extensiones.una(id).is_some_and(|p| p.encendida) {
        s.abrir(Dialogo::PanelDeExtension(id.to_owned()));
    }
}

impl MisExtensiones {
    /// Deja de tener su proceso en marcha.
    fn soltar(&self, id: &str) {
        if let Some(o) = &self.obrero {
            let _ = o.send(Pide::Fuera(id.to_owned()));
        }
    }

    fn preguntar(&mut self, entorno: &runtime::Entorno, id: &str, fila: String, mut e: Entrada) {
        let obrero = self
            .obrero
            .get_or_insert_with(|| obrero::empezar(entorno.buzon()))
            .clone();
        let Some(p) = self.mut_una(id) else { return };
        e.recuerda.clone_from(&p.recuerda);
        p.cuando = Some(Instant::now());
        p.esperan += 1;
        let x = Arc::clone(&p.x);
        let _ = obrero.send(Pide::Llama(id.to_owned(), x, fila, Box::new(e)));
    }
}

/// Cada vuelta: pregunta a las que están a la vista si ha cambiado algo suyo, y a las reglas si ha pasado algo. Dice si hay que pintar.
pub(crate) fn latir(s: &mut State, visible: bool, tx: &mut Tx) -> bool {
    if s.mis_extensiones.todas.is_empty() {
        return false;
    }
    if let Some(texto) = s.mis_extensiones.copiar.take() {
        tx.copy(texto);
        s.avisar(Tono::Bien, t!("Copiado"));
    }
    if paradas(s) {
        let habia = s
            .mis_extensiones
            .todas
            .iter()
            .any(|p| !p.piezas.is_empty() || !p.columna.is_empty());
        s.mis_extensiones.todas.iter_mut().for_each(Puesta::callar);
        s.mis_extensiones.vistas = None;
        return habia;
    }
    lo_que_ha_pasado(s);
    if visible {
        lo_que_se_ve(s);
        // Lo que cambie despierta solo a la app. Aquí se vuelve únicamente a por lo que ha llegado antes de tiempo.
        let recien = |p: &Puesta| p.cuando.is_some_and(|c| c.elapsed() < CADA);
        let suyas = &s.mis_extensiones.todas;
        if suyas.iter().any(|p| recien(p) && se_esta_viendo(s, p)) {
            tx.wake_after(CADA);
        }
    }
    false
}

/// ¿Está a la vista lo que pinta?
fn se_esta_viendo(s: &State, p: &Puesta) -> bool {
    let en_descargas = s.pantalla == Pantalla::Descargas && s.dialogo.is_none();
    p.encendida
        && match p.clase() {
            Clase::Medidor | Clase::Columna => en_descargas,
            Clase::Panel | Clase::Verbo => {
                matches!(&s.dialogo, Some(Dialogo::PanelDeExtension(id)) if *id == p.id)
            }
            _ => false,
        }
}

fn lo_que_se_ve(s: &mut State) {
    let toca = |p: &&Puesta| {
        p.esperan == 0 && p.cuando.is_none_or(|c| c.elapsed() >= CADA) && se_esta_viendo(s, p)
    };
    let tocan: Vec<(String, Arc<Extension>)> = s
        .mis_extensiones
        .todas
        .iter()
        .filter(toca)
        .map(|p| (p.id.clone(), Arc::clone(&p.x)))
        .collect();
    for (id, x) in tocan {
        let e = datos::entrada(s, &x.ficha);
        let filas = if x.ficha.clase == Clase::Columna {
            let suyas = datos::filas(s).into_iter().take(FILAS);
            let una = |f: undaload_extensiones::trato::Descarga| {
                let id = f.id.clone();
                let e = Entrada {
                    fila: Some(f),
                    ..e.clone()
                };
                (id, e.para(&x.ficha))
            };
            suyas.map(una).collect()
        } else {
            vec![(String::new(), e.para(&x.ficha))]
        };
        for (fila, e) in filas {
            // La hora sola no es un cambio que merezca preguntar cada minuto por cada fila, pero sí en lo demás.
            let Some(p) = s.mis_extensiones.mut_una(&id) else {
                break;
            };
            if p.antes.get(&fila) == Some(&e) {
                continue;
            }
            p.antes.insert(fila.clone(), e.clone());
            s.mis_extensiones.preguntar(&s.entorno, &id, fila, e);
        }
    }
}

/// Compara cómo están las descargas con cómo estaban y despierta a las reglas.
fn lo_que_ha_pasado(s: &mut State) {
    if s.mis_extensiones.de(Clase::Regla).next().is_none() {
        s.mis_extensiones.vistas = None;
        return;
    }
    let ahora = datos::como_estan(s);
    let hora = crate::consultor::ahora().div_euclid(3600);
    let antes = s.mis_extensiones.vistas.replace(ahora.clone());
    let otra_hora = s
        .mis_extensiones
        .hora
        .replace(hora)
        .is_some_and(|h| h != hora);
    // La primera vez no ha pasado nada: es como estaba.
    let Some(antes) = antes else { return };
    let mut pasa: Vec<(String, Option<String>)> = ahora
        .iter()
        .filter_map(|(id, como)| {
            let suceso = como.suceso(antes.get(id).copied())?;
            Some((suceso.to_owned(), Some(id.clone())))
        })
        .collect();
    if otra_hora {
        pasa.push(("cada_hora".to_owned(), None));
    }
    if pasa.is_empty() {
        return;
    }
    let reglas: Vec<(String, Arc<Extension>)> = s
        .mis_extensiones
        .de(Clase::Regla)
        .map(|p| (p.id.clone(), Arc::clone(&p.x)))
        .collect();
    for (id, x) in reglas {
        let e = datos::entrada(s, &x.ficha);
        for (suceso, fila) in &pasa {
            let eco = |p: &Puesta| {
                let toque = fila.as_ref().and_then(|f| p.tocadas.get(f));
                toque.is_some_and(|c| c.elapsed() < SIN_ECO)
            };
            if s.mis_extensiones.una(&id).is_some_and(eco) {
                continue;
            }
            let e = Entrada {
                suceso: Some(suceso.clone()),
                fila: fila.as_ref().and_then(|f| datos::de_la_fila(s, f)),
                ..e.clone()
            };
            let e = e.para(&x.ficha);
            s.mis_extensiones
                .preguntar(&s.entorno, &id, String::new(), e);
        }
    }
}

/// Llega algo de su hilo.
pub(crate) fn recibir(s: &mut State, noticia: Noticia) {
    match noticia {
        Noticia::Ensayada(numero, hecho) => {
            if let Some(Dialogo::Extension(c)) = &mut s.dialogo
                && c.numero == numero
            {
                c.paso = match hecho {
                    Ok(muestras) => Paso::Lista(muestras),
                    Err(motivo) => Paso::Falla(motivo),
                };
            }
        }
        Noticia::Repasada(id, Ok(_)) => guardar(s, &id, false),
        Noticia::Repasada(id, Err(motivo)) => apagar_por(s, &id, motivo),
        Noticia::Dice(id, fila, hecho) => ha_contestado(s, &id, fila, hecho),
        Noticia::Escrita {
            llamada,
            pedido,
            cambia,
            hecha,
        } => escribir::acabada(s, &llamada, pedido, cambia, *hecha),
    }
}

fn ha_contestado(s: &mut State, id: &str, fila: String, hecho: Result<Salida, (String, bool)>) {
    let Some(p) = s.mis_extensiones.mut_una(id) else {
        return;
    };
    p.esperan = p.esperan.saturating_sub(1);
    if !p.encendida {
        return;
    }
    let salida = match hecho {
        Ok(salida) => salida,
        Err((motivo, suya)) => {
            // La próxima vez se le vuelve a preguntar aunque no haya cambiado nada.
            p.antes.clear();
            if suya {
                p.fallos += 1;
                if p.fallos >= FALLOS {
                    apagar_por(s, id, motivo);
                }
            }
            return;
        }
    };
    p.fallos = 0;
    let recuerda = salida.recuerda.filter(|r| *r != p.recuerda);
    let cambia = recuerda.is_some();
    if let Some(r) = recuerda {
        p.recuerda = r;
    }
    match p.clase() {
        Clase::Columna => {
            if let Some(c) = salida.columna {
                p.columna.insert(fila, c);
            }
        }
        _ => p.piezas = salida.piezas,
    }
    if cambia {
        guardar(s, id, false);
    }
    if !salida.ordenes.is_empty() && !paradas(s) {
        hacer(s, id, salida.ordenes);
    }
}

/// Hace lo que ha pedido, dentro de lo aceptado. Ya se ha mirado que cada orden esté en su ficha y sea de algo que ve.
fn hacer(s: &mut State, id: &str, ordenes: Vec<Orden>) {
    let ahora = Instant::now();
    let Some(p) = s.mis_extensiones.mut_una(id) else {
        return;
    };
    let nombre = p.nombre().to_owned();
    p.ordenes.retain(|c| ahora.duration_since(*c) < UNA_HORA);
    p.tocadas.retain(|_, c| ahora.duration_since(*c) < SIN_ECO);
    if p.ordenes.len() + ordenes.len() > POR_HORA {
        let motivo = tf!("ha dado más de {POR_HORA} órdenes en una hora");
        return apagar_por(s, id, motivo);
    }
    p.ordenes.extend(ordenes.iter().map(|_| ahora));
    let (mut pausar, mut seguir) = (Vec::new(), Vec::new());
    let mut tocadas = Vec::new();
    for o in ordenes {
        match o {
            Orden::Con(que, fila) => {
                tocadas.push(fila.clone());
                match que {
                    Hace::Pausar => pausar.push(fila),
                    Hace::Seguir => seguir.push(fila),
                    Hace::Primero => {
                        let primera = s.cola.iter().find(|h| **h != fila).cloned();
                        crate::elegidas::mover(s, &[fila], primera.as_deref());
                    }
                    _ => crate::elegidas::mover(s, &[fila], None),
                }
            }
            Orden::Etiquetar(fila, etiqueta) => {
                let suyos = s.biblioteca.de_la_descarga(&fila);
                let suyos: Vec<i64> = suyos.iter().map(|e| e.id).collect();
                crate::biblioteca::acciones::poner_etiqueta(s, &suyos, &etiqueta);
                tocadas.push(fila);
            }
            Orden::Avisar(texto) => decir(s, id, &nombre, &texto),
            Orden::Copiar(texto) => s.mis_extensiones.copiar = Some(texto),
            Orden::Limitar(bytes) => {
                let kib = u32::try_from(bytes.div_ceil(1024)).unwrap_or(0);
                crate::velocidad::poner(s, &crate::velocidad::Cual::Bajada, kib);
            }
            Orden::Tema(cual) => {
                let llano = crate::formato::llano;
                let suyo = s
                    .mis_temas
                    .todos
                    .iter()
                    .find(|t| llano(&t.nombre) == llano(&cual));
                if let Some(id) = suyo.map(|t| t.id.clone()) {
                    crate::mis_temas::elegir(s, &id);
                } else if let Some(i) = crate::temas::Identidad::TODAS
                    .into_iter()
                    .find(|i| llano(i.nombre()) == llano(&cual))
                {
                    crate::vista::elegir_identidad(s, i);
                }
            }
        }
    }
    runtime::varias(s, runtime::Orden::Pausar, pausar);
    runtime::varias(s, runtime::Orden::Seguir, seguir);
    if let Some(p) = s.mis_extensiones.mut_una(id) {
        p.tocadas.extend(tocadas.iter().map(|f| (f.clone(), ahora)));
    }
    if !tocadas.is_empty() {
        // Consta en cada una, como las reglas de siempre.
        runtime::preferir(s, |p| {
            for f in tocadas {
                p.reglas.aplicadas.insert(f, nombre.clone());
            }
        });
    }
}

/// Lo que quiere decirle a la persona: con la app delante, en ella; si no, por macOS. El nombre va siempre, para que se sepa quién habla.
pub(crate) fn decir(s: &mut State, id: &str, nombre: &str, texto: &str) {
    use crate::avisos_del_mac::{AvisoDelMac, Destino};
    let de = format!("extension-{id}");
    let aviso = AvisoDelMac::nuevo(&de, nombre, texto, Destino::Descargas);
    crate::sistema::avisar(s.permiso_avisos, &aviso);
    s.poner_aviso(Aviso {
        texto: texto.to_owned(),
        detalle: nombre.to_owned(),
        tono: Tono::Bien,
        hasta: None,
        lleva: None,
    });
}

/// Lo que contestaría una con los datos de ejemplo, sin arrancar su programa.
fn sin_programa(
    archivo: &str,
    contesta: impl Fn(&Entrada) -> Value,
) -> (Extension, Result<Vec<Muestra>, String>) {
    let x = Extension::leer(archivo).expect("es de muestra");
    let hecho = undaload_extensiones::ensayo::probar(&x, |e| Ok(contesta(e)));
    (x, hecho)
}

/// Para las capturas: una ya puesta, con lo que contesta.
pub(crate) fn poner_de_muestra(s: &mut State, archivo: &str, contesta: impl Fn(&Entrada) -> Value) {
    let (x, hecho) = sin_programa(archivo, &contesta);
    let id = id_nuevo(&x.ficha.nombre, &s.mis_extensiones.todas);
    let mut p = Puesta::nueva(&id, Arc::new(x));
    if let Some(m) = hecho.unwrap_or_default().first() {
        p.piezas.clone_from(&m.salida.piezas);
    }
    for f in s.filas_hechas().iter() {
        let e = Entrada {
            fila: datos::de_la_fila(s, &f.id),
            ..Entrada::default()
        };
        let suya = Salida::leer(&p.x.ficha, &e, contesta(&e));
        if let Some(c) = suya.ok().and_then(|s| s.columna) {
            p.columna.insert(f.id.clone(), c);
        }
    }
    // Ya se le ha preguntado: en una captura no hay a quién.
    p.esperan = 1;
    s.mis_extensiones.todas.push(p);
}

/// Y el cuadro que se lee antes de ponerla.
pub(crate) fn cuadro_de_muestra(
    s: &mut State,
    archivo: &str,
    contesta: impl Fn(&Entrada) -> Value,
    codigo: bool,
) {
    let (x, hecho) = sin_programa(archivo, contesta);
    s.dialogo = Some(Dialogo::Extension(Box::new(Cuadro {
        numero: 0,
        texto: TextEdit::new(x.escribir()),
        x: Some(x),
        cambia: None,
        paso: match hecho {
            Ok(muestras) => Paso::Lista(muestras),
            Err(motivo) => Paso::Falla(motivo),
        },
        codigo,
        pedido: None,
    })));
}

#[cfg(test)]
mod tests;
