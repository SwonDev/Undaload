//! «Jugar» a lo de Windows: lo lleva de lo bajado a jugar, con el programa que lo abre puesto aparte.
//!
//! El trabajo lo hace [`recorrido`] en un hilo suyo. Aquí se guarda por dónde va, se le lleva lo que contesta la
//! persona y se pone Mast si falta. Hay dos cosas que solo dice ella, y por eso piden [`DeLaPersona`]: lo que se le
//! pregunta antes de abrir algo de fuera y si el juego va bien.

use std::cell::OnceCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use undaload_brain::agente::juego::Falta;
use undaload_engines::componentes::GestorComponentes;
use undaload_engines::control::TipoContenido;
use undaload_engines::fallos;
use undaload_engines::gate::Gate;
use undaload_engines::salida::Salida;
use undaload_engines::windows::arreglos::{self, Ajuste, Apunte, Fue, Sintoma};
use undaload_engines::windows::comun::{self, Paquete};
use undaload_engines::windows::intentos::{Cambio, Receta};
use undaload_engines::windows::lugar::Lugar;
use undaload_engines::windows::mast::{self, Mast};
use undaload_engines::windows::probados::{self, Llego, Probado, Quien as QuienProbo};
use undaload_engines::windows::recorrido::{
    self, Duda, EsteMac, Fin, Medidas, Motivo, Paso, Pedido, Puesto, Quien, Respuesta,
};
use undaload_engines::windows::versiones::{self, AlDia, Publicada, Versiones};
use undaload_engines::windows::{Causa, Motor, que_es};
use undaload_sources::abierto::Proyecto;
use undaload_sources::source::SourceKind;

use crate::consultor;
use crate::descarga::{self, Acceso};
use crate::errores::Sujeto;
use crate::formato;
use crate::jugar::{self, Marcha, Situacion};
use crate::programas::{self, Instalacion, visto};
use crate::runtime::{self, Buzon, Evento};
use crate::state::{Dialogo, Mensaje, Rol, State, Tono, Verificacion};
use crate::tiempo_jugado;

/// Cómo quedó un juego la última vez.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Estado {
    /// Puesto, y aún no se ha visto arrancar.
    #[default]
    Puesto,
    /// Se abre, tiene ventana y no se cae. Nadie ha dicho que vaya bien.
    Arranca,
    /// La persona ha dicho que se ve, se oye y responde.
    Funciona,
    /// La persona ha dicho que no, o no hubo manera.
    NoFunciona,
}

/// Lo que se recuerda de un juego puesto.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Guardado {
    pub titulo: String,
    /// De dónde salió: si su descarga se quita de la lista, el archivo sigue siendo el mismo.
    pub ruta: PathBuf,
    pub puesto: Puesto,
    #[serde(default)]
    pub estado: Estado,
    /// La persona ha dejado que salga a Internet.
    #[serde(default)]
    pub internet: bool,
    /// Lo dejó cuando el juego iba por fuera de la VPN o el proxy elegidos, con la casilla diciéndolo.
    #[serde(default)]
    pub por_fuera: bool,
    /// Deja que se mire su ventana al arreglarlo, solo para medirla.
    #[serde(default)]
    pub mirar: bool,
    /// Lo que se ha probado para arreglarlo.
    #[serde(default)]
    pub apuntes: Vec<Apunte>,
    /// Con qué se abría antes del último cambio que se dio por bueno, para volver.
    #[serde(default)]
    pub antes: Option<Receta>,
}

impl Guardado {
    /// ¿Se le deja salir a Internet? Un juego va por la conexión del Mac: si eso es ir por fuera de lo que ha elegido la persona
    /// (`red::por_fuera`), no vale un sí dado sin saberlo.
    #[must_use]
    pub fn sale_a_internet(&self, iria_por_fuera: bool) -> bool {
        self.internet && (self.por_fuera || !iria_por_fuera)
    }
}

/// Que lo ha dicho la persona, y no el asistente por su cuenta.
#[derive(Debug)]
pub struct DeLaPersona(());

impl DeLaPersona {
    /// Ha pulsado un botón.
    pub(crate) fn al_pulsar() -> Self {
        Self(())
    }

    /// Lo ha escrito ella. De lo que dice el asistente no sale ninguno.
    pub fn en_su_mensaje(m: &Mensaje) -> Option<Self> {
        (m.rol == Rol::Usuario).then_some(Self(()))
    }
}

/// Lo que se espera de la persona.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pregunta {
    Duda(Duda),
    /// Hay otra manera sin Windows: cómo se llama lo que hay para Mac.
    HayParaMac(String),
    /// Falta el programa que los abre.
    PonerMast,
}

/// Por dónde va.
#[derive(Clone, Debug, PartialEq)]
pub enum Fase {
    Paso(Paso),
    Pregunta(Pregunta),
    /// Bajando o instalando Mast.
    PoniendoMast,
    Abierto {
        pinta: bool,
    },
    /// Se ha probado todo lo que hay para eso: se queda con lo que mejor iba.
    SinArreglo(Sintoma),
    Acabado(Fin),
}

/// Cómo ha quedado tras un cambio, según la persona.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quedo {
    Bien,
    Mejor,
    /// Igual o peor.
    Igual,
}

/// Lo que se le manda al hilo.
enum Dicho {
    Respuesta(Respuesta),
    /// Ciérralo, o deja de prepararlo.
    Parar,
    /// Mast ya está, no lo quiere, o no se ha podido.
    Motor(Result<bool, String>),
}

/// Uno que se está preparando o que está abierto.
pub struct Partida {
    pub titulo: String,
    pub fase: Fase,
    hilo: Option<Sender<Dicho>>,
    ruta: PathBuf,
    /// Se le está preguntando qué le pasa.
    pub eligiendo: bool,
    /// Lo que se está arreglando.
    pub sintoma: Option<Sintoma>,
    /// El cambio que está puesto a prueba, hasta que diga cómo ha quedado.
    pub prueba: Option<Cambio>,
    /// Lo que se abre en cuanto se cierre el de ahora.
    despues: Option<(Receta, Cambio)>,
    /// La persona ha pedido cerrarlo o dejarlo, y aún está en ello.
    pub cerrando: bool,
    /// Lo que se ha medido la última vez.
    pub medidas: Medidas,
    /// Con qué pinta con lo que mejor va, sin contar lo que está a prueba.
    pinta: Option<String>,
    /// Se abrió con Internet por la conexión del Mac, y entonces no era ir por fuera de nada.
    por_el_mac: bool,
}

/// Lo que cuenta el hilo.
#[derive(Debug)]
pub enum Noticia {
    Paso(Paso),
    Duda(Duda),
    FaltaMast,
    Fin(Fin),
    /// Cómo está Mast después de mirarlo, ponerlo al día o repararlo.
    Mast(EstadoDeMast),
    /// Si eso trae algo de Windows y, si ya se sabe que no puede ser, por qué.
    Visto(bool, Option<Motivo>),
    /// Lo que ocupaba la caché gráfica que se ha vaciado.
    Vaciada(Result<u64, String>),
    /// La descarga que trae Mast, o por qué no se puede.
    PedidoMast(Result<String, String>),
}

/// Por dónde va lo de poner Mast, que es uno para todos.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Poniendo {
    Pidiendo,
    Bajando {
        descarga: String,
        vista: bool,
        desde: Instant,
    },
    Instalando {
        descarga: String,
        pregunta: bool,
    },
}

/// Lo que se sabe de lo de Windows en esta sesión.
#[derive(Default)]
pub struct DeWindows {
    pub partidas: HashMap<String, Partida>,
    vistos: HashMap<String, (bool, Option<Motivo>)>,
    mirando: HashSet<String>,
    poniendo: Option<Poniendo>,
    /// Cómo está Mast, si se sabe.
    mast: Option<EstadoDeMast>,
    /// Cuándo se miró por última vez si toca ponerlo al día.
    mirado: Option<Instant>,
    /// Dónde van en las escenas, que no tienen carpeta propia.
    todos: Option<PathBuf>,
    /// El de las pruebas, si no es Mast.
    motor: Option<Arc<dyn Motor>>,
}

/// Cómo está el programa que los abre.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EstadoDeMast {
    NoEsta,
    AlDia(String),
    /// Hay una versión nueva, bajada y probada: se estrena al cerrar los juegos.
    Esperando(String),
    /// Bajándola, probándola o reparándola.
    Poniendo,
    /// No funciona y no se ha podido arreglar.
    Danado(String),
}

impl EstadoDeMast {
    pub fn dicho(&self) -> String {
        match self {
            Self::NoEsta => t!("Aún no está puesto").to_owned(),
            Self::AlDia(v) => tf!("Versión {v}. Se pone al día sola"),
            Self::Esperando(v) => {
                tf!("La versión {v} está lista: se estrena al cerrar los juegos")
            }
            Self::Poniendo => t!("Comprobándolo…").to_owned(),
            Self::Danado(m) => tf!("No responde: {m}"),
        }
    }
}

/// Dónde van todos los juegos de Windows.
fn todos(s: &State) -> Option<PathBuf> {
    let suya = || Some(s.entorno.trabajo()?.with_file_name("windows"));
    s.de_windows.todos.clone().or_else(suya)
}

/// Lo que consta de lo que hay detrás de esa clave.
pub fn guardado<'a>(s: &'a State, id: &str) -> Option<(&'a String, &'a Guardado)> {
    let hay = &s.preferencias.de_windows;
    hay.get_key_value(id).or_else(|| {
        let ruta = visto::ruta_de(s, id)?;
        hay.iter().find(|(_, g)| g.ruta == ruta)
    })
}

/// La clave con la que se guardó, si ya estaba.
fn clave(s: &State, id: &str) -> String {
    guardado(s, id).map_or_else(|| id.to_owned(), |(k, _)| k.clone())
}

fn partida<'a>(s: &'a State, id: &str) -> Option<&'a Partida> {
    let hay = &s.de_windows.partidas;
    hay.get(id).or_else(|| hay.get(&clave(s, id)))
}

fn en_marcha(s: &State, id: &str) -> bool {
    // Mientras su hilo no acabe, el juego se está cerrando.
    partida(s, id).is_some_and(|p| {
        p.hilo.is_some() || !matches!(p.fase, Fase::Acabado(_) | Fase::SinArreglo(_))
    })
}

/// Se está mirando si es de Windows.
pub fn se_esta_mirando(s: &State, id: &str) -> bool {
    s.de_windows.mirando.contains(id)
}

/// ¿Se puede abrir esto con «Jugar»? Solo se sabe cuando ya se ha mirado.
pub fn se_juega(s: &State, id: &str) -> bool {
    guardado(s, id).is_some() || s.de_windows.vistos.get(id).is_some_and(|v| v.0)
}

/// Cómo se llama su botón: lo que pasa al pulsarlo. Mientras se prepara o está abierto lleva a su cuadro, no lo abre otra
/// vez. A un programa no se juega.
pub fn verbo(s: &State, id: &str, ruta: &Path) -> &'static str {
    if let Some(p) = partida(s, id) {
        match &p.fase {
            Fase::Acabado(_) | Fase::SinArreglo(_) => {}
            _ if p.cerrando => return t!("Cómo va"),
            Fase::Pregunta(_) => return t!("Contestar"),
            _ if p.se_dice() => return t!("Contestar"),
            Fase::Abierto { .. } | Fase::Paso(_) | Fase::PoniendoMast => return t!("Cómo va"),
        }
    }
    let juegos = s.entorno.motores().carpeta_para(TipoContenido::Juegos).ok();
    let de_juegos = juegos.is_some_and(|c| ruta.starts_with(c));
    // Si su cuadro ya lo llama juego, su fila también.
    if de_juegos
        || partida(s, id).is_some()
        || guardado(s, id).is_some()
        || probados::de(&titulo_de(s, id, ruta)).is_some()
    {
        t!("Jugar")
    } else {
        t!("Abrir aquí")
    }
}

/// Lo que puede traer detrás el nombre de lo bajado, y no es del juego.
const EXTENSIONES: [&str; 6] = ["exe", "msi", "iso", "zip", "7z", "rar"];

/// Cómo se llama el juego, sin la versión ni el sistema.
fn titulo_de(s: &State, id: &str, ruta: &Path) -> String {
    if let Some((_, g)) = guardado(s, id) {
        return g.titulo.clone();
    }
    let nombre = s.fila_por_id(id).map(|f| f.titulo()).unwrap_or_else(|| {
        let suyo = ruta.file_stem().unwrap_or_default().to_string_lossy();
        crate::obra::leer(&suyo, Some(&ruta.to_string_lossy()))
            .titulo
            .clone()
    });
    // «OpenTTD 16.0 · Windows»: lo de detrás del punto lo pone la app.
    let nombre = nombre.split(" · ").next().unwrap_or_default();
    let nombre = match nombre.rsplit_once('.') {
        Some((suyo, e)) if !suyo.is_empty() && EXTENSIONES.contains(&&*e.to_lowercase()) => suyo,
        _ => nombre,
    };
    let partes: Vec<&str> = nombre.split_whitespace().collect();
    let version = |p: &str| {
        let p = p.trim_start_matches(['v', 'V']);
        p.contains('.') && p.chars().all(|c| c.is_ascii_digit() || c == '.')
    };
    let sirven = partes.iter().take_while(|p| !version(p)).count().max(1);
    partes[..sirven.min(partes.len())].join(" ")
}

/// Lo que consta de un juego que aún no se tiene, para decirlo al buscar.
pub fn lo_que_consta(titulo: &str) -> Option<String> {
    let p = probados::de(titulo)?;
    Some(dicho_de(p).to_owned())
}

fn dicho_de(p: Probado) -> &'static str {
    match (p.llego, p.quien) {
        (Llego::Va, _) => t!("Los autores de Mast lo han jugado en un Mac"),
        (Llego::Empieza, QuienProbo::Aqui) => {
            t!("Probado con Mast: se abre y se ve; nadie lo ha jugado a fondo")
        }
        (Llego::Empieza, QuienProbo::Mast) => t!("Los autores de Mast lo han visto abrirse"),
        (Llego::No, _) => t!("Los autores de Mast lo probaron y no arrancó"),
        (Llego::SinConexion, _) => t!("Solo a solas y sin conexión, según los autores de Mast"),
        (Llego::Proteccion, _) => t!("No puede ser: su protección contra trampas necesita Windows"),
    }
}

/// En cada vuelta: mira lo que falte por saber y sigue poniendo Mast.
pub fn latir(s: &mut State) -> bool {
    mantener(s);
    seguir_poniendo(s)
}

/// Mira en segundo plano si eso es de Windows. Una vez por cada cosa.
pub(crate) fn mirar(s: &mut State, id: &str, ruta: &Path) {
    let hace_falta = {
        let extension = ruta.extension().map(|e| e.to_string_lossy().to_lowercase());
        let suya = extension.as_deref().unwrap_or_default();
        ["exe", "msi", "iso"].contains(&suya)
            || undaload_engines::descomprimir::es_comprimido(ruta)
            || extension.is_none()
    };
    if !hace_falta
        || s.de_windows.vistos.contains_key(id)
        || jugar::es_de_un_juego(s, id)
        || !s.de_windows.mirando.insert(id.to_owned())
    {
        return;
    }
    let (buzon, id, ruta) = (s.entorno.buzon(), id.to_owned(), ruta.to_owned());
    let titulo = titulo_de(s, &id, &ruta);
    s.entorno.asa().spawn_blocking(move || {
        let es = que_es::es_de_windows(&ruta);
        let motivo = es
            .then(|| recorrido::antes_de_nada(&titulo, Some(&ruta), EsteMac::este()))
            .flatten();
        buzon.enviar(Evento::DeWindows(id, Noticia::Visto(es, motivo)));
    });
}

/// Lleva a jugar lo que hay detrás de esa clave: lo prepara si hace falta, y lo abre. Enseña por dónde va.
pub fn jugar(s: &mut State, id: &str) {
    empezar(s, id);
}

/// Prueba lo siguiente que haya para lo que le pasa, sin repetir. Cuando no quede, se queda con lo que mejor iba.
pub fn reparar_juego(s: &mut State, id: &str, sintoma: Sintoma) {
    crate::vista::undine::trabajar_de(s, crate::vista::undine::vestuario::Oficio::Repara);
    let k = clave(s, id);
    let abierto = partida(s, &k).is_some_and(|p| matches!(p.fase, Fase::Abierto { .. }));
    if (en_marcha(s, &k) && !abierto) || !hay_partida(s, &k) {
        ensenar(s, &k);
        return;
    }
    // Lo que estaba a prueba y no ha dicho que vaya mejor, no valía.
    juzgar_la_prueba(s, &k, Fue::Igual);
    if let Some(p) = s.de_windows.partidas.get_mut(&k) {
        p.sintoma = Some(sintoma);
        p.eligiendo = false;
    }
    apuntar(s, &k, |g| {
        if g.estado == Estado::Funciona {
            g.estado = Estado::Arranca;
        }
    });
    ensenar(s, &k);
    probar_otra(s, &k);
}

/// Deja dónde apuntar lo que se hace con uno que ya está puesto. Falso si no lo está.
fn hay_partida(s: &mut State, k: &str) -> bool {
    if let Some(g) = s.preferencias.de_windows.get(k)
        && !s.de_windows.partidas.contains_key(k)
    {
        let nueva = Partida {
            fase: Fase::Acabado(Fin::Dejado),
            ..Partida::nueva(g.titulo.clone(), g.ruta.clone())
        };
        s.de_windows.partidas.insert(k.to_owned(), nueva);
    }
    s.preferencias.de_windows.contains_key(k)
}

/// Pone el siguiente cambio de la lista, o dice que ya no queda.
fn probar_otra(s: &mut State, k: &str) {
    let (Some(p), Some(g), Some(todos)) = (
        s.de_windows.partidas.get(k),
        s.preferencias.de_windows.get(k),
        todos(s),
    ) else {
        return;
    };
    let Some(sintoma) = p.sintoma else { return };
    let usado = p.pinta.as_deref();
    let actual = p.medidas.version.as_deref();
    let anterior = g
        .puesto
        .version
        .as_deref()
        .filter(|v| Some(*v) != actual && Versiones::en(&todos).de(v).is_some());
    let toca = arreglos::siguiente(sintoma, &g.puesto.receta, &g.apuntes, usado, anterior);
    let abierto = matches!(p.fase, Fase::Abierto { .. });
    let Some((receta, cambio)) = toca else {
        apuntar(s, k, |g| g.estado = Estado::NoFunciona);
        if abierto {
            mandar(s, k, Dicho::Parar);
        }
        if let Some(p) = s.de_windows.partidas.get_mut(k) {
            (p.prueba, p.despues) = (None, None);
            p.fase = Fase::SinArreglo(sintoma);
        }
        return;
    };
    let apunte = Apunte {
        sintoma,
        cambio: cambio.clone(),
        receta: receta.clone(),
        fue: Fue::SinDecir,
    };
    apuntar(s, k, |g| g.apuntes.push(apunte));
    if let Some(p) = s.de_windows.partidas.get_mut(k) {
        p.prueba = Some(cambio.clone());
        if abierto {
            // Se abre otra vez, ya con el cambio, en cuanto se cierre. Mientras, el que hay es el de antes.
            p.fase = Fase::Paso(Paso::Abriendo {
                vez: 1,
                cambio: Some(cambio.clone()),
            });
            p.despues = Some((receta, cambio));
            mandar(s, k, Dicho::Parar);
            return;
        }
    }
    arrancar(s, k, Some((receta, cambio)));
}

/// Apunta cómo ha quedado lo que estaba a prueba. Si va mejor o bien, es lo que se queda.
fn juzgar_la_prueba(s: &mut State, k: &str, fue: Fue) {
    let Some(p) = s.de_windows.partidas.get_mut(k) else {
        return;
    };
    if p.prueba.take().is_none() {
        return;
    }
    if matches!(fue, Fue::Mejor | Fue::Bien) {
        p.pinta.clone_from(&p.medidas.grafico);
    }
    apuntar(s, k, |g| {
        let Some(a) = g.apuntes.last_mut().filter(|a| a.fue == Fue::SinDecir) else {
            return;
        };
        a.fue = fue;
        if matches!(fue, Fue::Mejor | Fue::Bien) {
            let nueva = a.receta.clone();
            g.antes = Some(std::mem::replace(&mut g.puesto.receta, nueva));
        }
    });
}

/// La persona dice cómo ha quedado con el último cambio. Solo «bien» lo da por arreglado; con lo demás se sigue.
pub fn como_ha_quedado(s: &mut State, id: &str, quedo: Quedo, _: &DeLaPersona) {
    let k = clave(s, id);
    // Hasta que no se abra con el cambio no hay nada que decir.
    if !s.de_windows.partidas.get(&k).is_some_and(Partida::se_dice) {
        return;
    }
    match quedo {
        Quedo::Bien => {
            juzgar_la_prueba(s, &k, Fue::Bien);
            apuntar(s, &k, |g| g.estado = Estado::Funciona);
            if let Some(p) = s.de_windows.partidas.get_mut(&k) {
                p.sintoma = None;
            }
        }
        Quedo::Mejor | Quedo::Igual => {
            let fue = if quedo == Quedo::Mejor {
                Fue::Mejor
            } else {
                Fue::Igual
            };
            juzgar_la_prueba(s, &k, fue);
            probar_otra(s, &k);
        }
    }
}

/// Deshace el último cambio: el que está a prueba, o el último que se dio por bueno.
pub fn volver_atras(s: &mut State, id: &str) {
    let k = clave(s, id);
    let a_prueba = partida(s, &k).is_some_and(|p| p.prueba.is_some());
    if a_prueba {
        juzgar_la_prueba(s, &k, Fue::Igual);
    } else {
        apuntar(s, &k, |g| {
            if let Some(antes) = g.antes.take() {
                g.puesto.receta = antes;
            }
        });
    }
    if let Some(p) = s.de_windows.partidas.get_mut(&k) {
        (p.sintoma, p.despues) = (None, None);
    }
    // Abierto sigue con el cambio puesto: se cierra, y la próxima vez va como antes.
    parar_juego(s, &k);
}

/// Lo que falta por saber de uno que se ha abierto en esta sesión: si va, o cómo ha quedado con el último cambio. Nada
/// si aún se está abriendo, si no se ha abierto o si ya se sabe.
pub fn por_decir(s: &State, id: &str) -> Option<Falta> {
    let p = partida(s, id)?;
    // Mientras se cierra sigue siendo lo mismo: lo normal es cerrarlo y luego decirlo.
    if !matches!(
        p.fase,
        Fase::Abierto { .. } | Fase::Acabado(Fin::Cerrado { .. })
    ) {
        return None;
    }
    if let Some(c) = &p.prueba {
        return Some(Falta::ComoHaQuedado(dicho_de_cambio(c)));
    }
    let g = guardado(s, id)?.1;
    match g.estado {
        Estado::Arranca if p.eligiendo => Some(Falta::QueLePasa),
        Estado::Arranca => Some(Falta::SiVa),
        // La persona ya ha dicho que no: queda saber qué.
        Estado::NoFunciona => Some(Falta::QueLePasa),
        Estado::Funciona | Estado::Puesto => None,
    }
}

/// Los de Windows que hay, con cómo se llaman: los que se han abierto alguna vez y lo bajado que lo parece.
pub fn los_que_hay(s: &State) -> Vec<(String, String)> {
    let suyo = |ruta: &Path| {
        let extension = ruta.extension().map(|e| e.to_string_lossy().to_lowercase());
        matches!(extension.as_deref(), Some("exe" | "msi"))
    };
    let mut hay: Vec<(String, String)> = Vec::new();
    for f in crate::candado::filas(s).iter().filter(|f| f.terminada()) {
        let Some(ruta) = visto::ruta_de(s, &f.id) else {
            continue;
        };
        if se_juega(s, &f.id) || suyo(&ruta) {
            hay.push((f.id.clone(), titulo_de(s, &f.id, &ruta)));
        }
    }
    hay
}

/// Lo que se ha medido de uno que está abierto.
pub fn medidas_del_juego<'a>(s: &'a State, id: &str) -> Option<&'a Medidas> {
    let p = partida(s, id)?;
    matches!(p.fase, Fase::Abierto { .. }).then_some(&p.medidas)
}

/// Cierra uno que está abierto, o deja de prepararlo. Lo que no haya guardado se pierde.
pub fn parar_juego(s: &mut State, id: &str) {
    if !en_marcha(s, id) {
        return;
    }
    let k = clave(s, id);
    match s.de_windows.partidas.get_mut(&k) {
        Some(p) if p.hilo.is_some() => {
            // Puede tardar unos segundos: mientras, se dice.
            p.cerrando = true;
            let sin_abrir = p.despues.take().is_some();
            if sin_abrir {
                p.prueba = None;
            }
            mandar(s, &k, Dicho::Parar);
            if sin_abrir {
                // El cambio que iba a probarse no se ha llegado a ver.
                apuntar(s, &k, |g| g.apuntes.retain(|a| a.fue != Fue::SinDecir));
            }
        }
        // Aún no había nada en marcha: solo se le estaba preguntando.
        _ => acabar(s, &k, Fin::Dejado),
    }
}

/// Enseña qué se quitaría de uno, y pregunta si se guardan las partidas.
pub fn quitar_juego(s: &mut State, id: &str) {
    if let Some(suyo) = instalado(s, id) {
        crate::desinstalar::preguntar(s, crate::desinstalar::Quitable::DeWindows(suyo));
    }
}

/// La persona dice si va bien: se ve, se oye y responde. Si no, se le pregunta qué le pasa.
pub fn juego_funciona(s: &mut State, id: &str, va: bool, de: &DeLaPersona) {
    let k = clave(s, id);
    if !hay_partida(s, &k) {
        return;
    }
    if va && partida(s, &k).is_some_and(|p| p.prueba.is_some()) {
        como_ha_quedado(s, &k, Quedo::Bien, de);
        return;
    }
    let estado = if va {
        Estado::Funciona
    } else {
        Estado::NoFunciona
    };
    apuntar(s, &k, |g| g.estado = estado);
    if let Some(p) = s.de_windows.partidas.get_mut(&k) {
        p.eligiendo = !va;
    }
    if !va {
        ensenar(s, &k);
    }
}

/// La persona contesta a lo que se le ha preguntado.
pub fn contestar(s: &mut State, id: &str, que: Respuesta, _: &DeLaPersona) {
    let k = clave(s, id);
    let Some(p) = s.de_windows.partidas.get_mut(&k) else {
        return;
    };
    let Fase::Pregunta(pregunta) = p.fase.clone() else {
        return;
    };
    let si = que == Respuesta::Si;
    p.fase = Fase::Paso(Paso::Mirando);
    match pregunta {
        Pregunta::Duda(_) => mandar(s, &k, Dicho::Respuesta(que)),
        // «Sí» es ir a por lo de Mac.
        Pregunta::HayParaMac(nombre) if si => {
            s.de_windows.partidas.remove(&k);
            s.dialogo = None;
            crate::que_es::buscar_programa(s, &nombre);
        }
        Pregunta::HayParaMac(_) => arrancar(s, &k, None),
        Pregunta::PonerMast if si => {
            p.fase = Fase::PoniendoMast;
            poner_mast(s);
        }
        Pregunta::PonerMast => mandar(s, &k, Dicho::Motor(Ok(false))),
    }
}

/// La persona deja, o deja de dejar, que un juego salga a Internet. Vale desde la próxima vez que se abra.
pub fn dejar_internet(s: &mut State, id: &str, si: bool, _: &DeLaPersona) {
    let k = clave(s, id);
    let por_fuera = crate::red::por_fuera(s).is_some();
    apuntar(s, &k, |g| {
        g.internet = si;
        g.por_fuera = si && por_fuera;
    });
}

/// La persona deja, o deja de dejar, que se mire la ventana de un juego al arreglarlo. La imagen se mide aquí y se
/// borra. Vale desde la próxima vez que se abra.
pub fn dejar_mirar(s: &mut State, id: &str, si: bool, _: &DeLaPersona) {
    let k = clave(s, id);
    apuntar(s, &k, |g| g.mirar = si);
}

fn apuntar(s: &mut State, k: &str, cambio: impl FnOnce(&mut Guardado)) {
    if s.preferencias.de_windows.contains_key(k) {
        runtime::preferir(s, |p| {
            if let Some(g) = p.de_windows.get_mut(k) {
                cambio(g);
            }
        });
    }
}

fn mandar(s: &mut State, id: &str, que: Dicho) {
    let k = clave(s, id);
    if let Some(hilo) = s.de_windows.partidas.get(&k).and_then(|p| p.hilo.as_ref()) {
        // Si ya ha acabado, su final está en camino.
        let _ = hilo.send(que);
    }
}

/// Los juegos abiertos con Internet que han pasado a ir por fuera de la VPN o el proxy elegidos. Cortarlos sería cerrarle la
/// partida: se dice, una vez de cada uno.
fn los_que_siguen(s: &mut State) -> Vec<String> {
    if crate::red::por_fuera(s).is_none() {
        return Vec::new();
    }
    let partidas = s.de_windows.partidas.values_mut();
    let siguen = partidas.filter(|p| p.por_el_mac && p.hilo.is_some() && !p.cerrando);
    siguen
        .map(|p| {
            p.por_el_mac = false;
            let titulo = &p.titulo;
            tf!("«{titulo}» sigue por la conexión del Mac hasta que lo cierres")
        })
        .collect()
}

/// Lo dice aparte, si hay alguno.
pub(crate) fn decir_los_que_siguen(s: &mut State) {
    let siguen = los_que_siguen(s);
    if !siguen.is_empty() {
        s.avisar(Tono::Ojo, siguen.join("\n"));
    }
}

/// `dicho`, y detrás esos juegos: un aviso que ha salido bien se va en cuanto llega otro.
pub(crate) fn y_los_que_siguen(s: &mut State, dicho: &str) -> String {
    let mut todo = vec![dicho.to_owned()];
    todo.extend(los_que_siguen(s));
    todo.join("\n")
}

fn ensenar(s: &mut State, id: &str) {
    crate::red::mirar_el_mac(s);
    s.abrir(Dialogo::DeWindows { id: id.to_owned() });
}

/// Lo que hay para Mac con ese mismo nombre.
fn para_mac(titulo: &str) -> Option<String> {
    if let Some(n) = undaload_sources::homebrew::juego_llamado(titulo) {
        return Some(n.to_owned());
    }
    None
}

impl Partida {
    /// Se ha abierto con un cambio puesto, y falta que la persona diga cómo ha quedado.
    pub fn se_dice(&self) -> bool {
        self.prueba.is_some() && matches!(self.fase, Fase::Abierto { .. } | Fase::Acabado(_))
    }

    fn nueva(titulo: String, ruta: PathBuf) -> Self {
        Self {
            titulo,
            fase: Fase::Paso(Paso::Mirando),
            hilo: None,
            ruta,
            eligiendo: false,
            sintoma: None,
            prueba: None,
            despues: None,
            cerrando: false,
            medidas: Medidas::default(),
            pinta: None,
            por_el_mac: false,
        }
    }
}

/// De qué se habla: una descarga o, de lo que no es de ninguna, su archivo.
fn sujeto(s: &State, id: &str) -> Sujeto {
    match id.strip_prefix("ruta:") {
        Some(ruta) => Sujeto::archivo(ruta),
        None => Sujeto::descarga_o(s, id, t!("Juegos de Windows")),
    }
}

fn empezar(s: &mut State, id: &str) {
    let k = clave(s, id);
    if en_marcha(s, &k) {
        ensenar(s, &k);
        return;
    }
    let puesto = s.preferencias.de_windows.get(&k).cloned();
    let Some(ruta) = visto::ruta_de(s, id).or_else(|| Some(puesto.as_ref()?.ruta.clone())) else {
        return;
    };
    // Lo que se baja no se toca sin que el análisis lo dé por bueno; de lo ya puesto responde el de entonces.
    let limpia = puesto.is_some()
        || match s.fila_por_id(id) {
            Some(f) => descarga::acceso(s, &f) == Acceso::Libre,
            None => id.starts_with("ruta:"),
        };
    if !limpia {
        let motivo = s
            .verificaciones
            .get(id)
            .map_or(t!("Aún no se ha analizado"), jugar::no_se_abre);
        s.avisar(Tono::Mal(sujeto(s, id)), motivo);
        return;
    }
    s.estallar();
    let titulo = titulo_de(s, id, &ruta);
    let hay = para_mac(&titulo).filter(|_| puesto.is_none());
    let mut nueva = Partida::nueva(titulo, ruta);
    if let Some(nombre) = &hay {
        nueva.fase = Fase::Pregunta(Pregunta::HayParaMac(nombre.clone()));
    }
    s.de_windows.partidas.insert(k.clone(), nueva);
    ensenar(s, &k);
    if hay.is_none() {
        arrancar(s, &k, None);
    }
}

/// Pone en marcha su hilo.
fn arrancar(s: &mut State, k: &str, probar: Option<(Receta, Cambio)>) {
    let guardado = s.preferencias.de_windows.get(k).cloned();
    let (Some(todos), Some((montar, trabajo))) = (todos(s), s.entorno.para_analizar()) else {
        let motivo = t!("Undaload no puede escribir en su carpeta, así que no hay dónde ponerlo");
        acabar(s, k, Fin::Imposible(Motivo::Otro(motivo.to_owned())));
        return;
    };
    let mast = s
        .de_windows
        .motor
        .is_none()
        .then(|| (Mast::en(&todos), s.entorno.infra()));
    let motor = s
        .de_windows
        .motor
        .clone()
        .unwrap_or_else(|| Arc::new(Mast::en(&todos)));
    crate::red::mirar_el_mac(s);
    let por_fuera = crate::red::por_fuera(s).is_some();
    let internet = guardado
        .as_ref()
        .is_some_and(|g| g.sale_a_internet(por_fuera));
    let Some(p) = s.de_windows.partidas.get_mut(k) else {
        return;
    };
    let (envio, recibo) = channel();
    p.hilo = Some(envio);
    p.por_el_mac = internet && !por_fuera;
    p.cerrando = false;
    p.fase = Fase::Paso(Paso::Mirando);
    let (titulo, ruta) = (p.titulo.clone(), p.ruta.clone());
    let hilo = Hilo {
        id: k.to_owned(),
        buzon: s.entorno.buzon(),
        recibo,
        gate: OnceCell::new(),
        montar: Box::new(montar),
        carpetas: jugar::aplicaciones(&trabajo),
        trabajo,
        paquetes: todos.join(".paquetes"),
        asa: s.entorno.asa(),
        salida: s.entorno.salida.clone(),
        motor: motor.clone(),
        mast,
        todos: todos.clone(),
    };
    let (lugar, plantilla) = (Lugar::de(&todos, k), Lugar::plantilla(&todos));
    let fotos = p.sintoma.is_some_and(Sintoma::se_ve) && guardado.as_ref().is_some_and(|g| g.mirar);
    let hecho = std::thread::Builder::new()
        .name("juego-de-windows".to_owned())
        .spawn(move || {
            let _dentro = hilo.asa.enter();
            mast::barrer_temporales();
            let pedido = Pedido {
                titulo,
                ruta,
                lugar,
                plantilla,
                mac: EsteMac::este(),
                puesto: guardado.map(|g| g.puesto),
                probar,
                fotos,
                internet,
            };
            let fin = recorrido::recorrer(motor.as_ref(), &hilo, pedido);
            hilo.decir(Noticia::Fin(fin));
        });
    if let Err(e) = hecho {
        acabar(s, k, Fin::Imposible(Motivo::Otro(fallos::causa(&e))));
    }
}

/// Lo que el recorrido le pide a la app, desde su hilo.
struct Hilo {
    id: String,
    buzon: Buzon,
    recibo: Receiver<Dicho>,
    gate: OnceCell<Gate>,
    montar: Box<dyn Fn() -> Gate + Send>,
    carpetas: Vec<PathBuf>,
    trabajo: PathBuf,
    paquetes: PathBuf,
    asa: tokio::runtime::Handle,
    salida: Salida,
    motor: Arc<dyn Motor>,
    /// Si el motor es Mast, con qué repararlo.
    mast: Option<(Mast, Arc<consultor::InfraRed>)>,
    todos: PathBuf,
}

impl Hilo {
    /// Mast está puesto: se comprueba que responda, una vez por sesión, y si no se repara.
    fn que_responda(&self, app: PathBuf) -> Result<PathBuf, String> {
        static PROBADOS: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());
        let Some((mast, infra)) = &self.mast else {
            return Ok(app);
        };
        let ya = |a: &PathBuf| PROBADOS.lock().is_ok_and(|p| p.contains(a));
        if ya(&app) || mast.probar(&app).is_ok() {
            let _ = PROBADOS.lock().map(|mut p| p.insert(app.clone()));
            return Ok(app);
        }
        self.decir(Noticia::Mast(EstadoDeMast::Poniendo));
        let taller = Taller {
            mast: mast.clone(),
            todos: self.todos.clone(),
            carpetas: self.carpetas.clone(),
            trabajo: self.trabajo.clone(),
            salida: self.salida.clone(),
        };
        let fin = self
            .asa
            .block_on(taller.reparar(self.gate(), infra, Plantilla::Dejarla));
        self.decir(Noticia::Mast(fin.clone()));
        if let EstadoDeMast::Danado(motivo) = fin {
            return Err(tf!("Mast no responde y no se ha podido arreglar: {motivo}"));
        }
        self.motor
            .detectar(&self.carpetas)
            .map_err(fallos::en_frase)?
            .ok_or_else(|| t!("Falta Mast, el programa que lo abre").to_owned())
    }

    fn decir(&self, n: Noticia) {
        self.buzon.enviar(Evento::DeWindows(self.id.clone(), n));
    }

    fn gate(&self) -> &Gate {
        self.gate.get_or_init(|| (self.montar)())
    }
}

impl Quien for Hilo {
    fn preguntar(&self, duda: Duda) -> Option<Respuesta> {
        self.decir(Noticia::Duda(duda));
        loop {
            match self.recibo.recv() {
                Ok(Dicho::Respuesta(r)) => return Some(r),
                Ok(Dicho::Parar) | Err(_) => return None,
                Ok(_) => {}
            }
        }
    }

    fn contar(&self, paso: Paso) {
        self.decir(Noticia::Paso(paso));
    }

    fn motor(&self) -> Result<Option<PathBuf>, String> {
        loop {
            if let Some(app) = self
                .motor
                .detectar(&self.carpetas)
                .map_err(fallos::en_frase)?
            {
                return self.que_responda(app).map(Some);
            }
            self.decir(Noticia::FaltaMast);
            loop {
                match self.recibo.recv() {
                    // Se vuelve a mirar: que lo instalado sea él lo dice su firma.
                    Ok(Dicho::Motor(Ok(true))) => break,
                    Ok(Dicho::Motor(Err(motivo))) => return Err(motivo),
                    Ok(Dicho::Motor(Ok(false)) | Dicho::Parar) | Err(_) => {
                        return Ok(None);
                    }
                    Ok(_) => {}
                }
            }
        }
    }

    fn motor_de(&self, version: &str) -> Option<PathBuf> {
        Versiones::en(&self.todos).de(version)
    }

    fn analizar(&self, carpeta: &Path) -> Result<(), String> {
        let clave = format!("windows:{}", self.id);
        let mirada =
            undaload_engines::verificacion::verificar_contenido(self.gate(), &clave, carpeta);
        let r = self.asa.block_on(mirada).map_err(fallos::en_frase)?;
        let primero = r.hallazgos.first().map(|h| h.archivo.clone());
        match descarga::de_analisis(Some(&Verificacion::Hecha(r))) {
            Acceso::Libre => Ok(()),
            _ => Err(primero.unwrap_or_default()),
        }
    }

    fn sacar_disco(&self, imagen: &Path, destino: &Path) -> Result<(), String> {
        let montada = undaload_engines::instalar::montar(imagen, self.gate(), &self.trabajo);
        let montada = self.asa.block_on(montada).map_err(fallos::en_frase)?;
        Lugar::traer(&montada.carpeta(), destino).map_err(fallos::en_frase)
    }

    fn bajar(&self, paquete: &Paquete) -> Result<PathBuf, String> {
        self.asa
            .block_on(comun::bajar(paquete, &self.paquetes, &self.salida))
            .map_err(fallos::en_frase)
    }

    fn parar(&self) -> bool {
        // Si la app se está cerrando, lo que ya es de la persona sigue abierto.
        matches!(self.recibo.try_recv(), Ok(Dicho::Parar))
    }

    fn queda(&self) -> Option<u64> {
        undaload_engines::salud::espacio_libre_bytes(self.trabajo.parent()?)
    }
}

/// Llega algo de su hilo.
pub fn recibir(s: &mut State, k: &str, noticia: Noticia) {
    match noticia {
        Noticia::Visto(es, motivo) => {
            s.de_windows.mirando.remove(k);
            s.de_windows.vistos.insert(k.to_owned(), (es, motivo));
        }
        Noticia::Mast(estado) => s.de_windows.mast = Some(estado),
        Noticia::PedidoMast(fin) => pedido_mast(s, fin),
        Noticia::Vaciada(Ok(ocupaba)) => {
            let dicho = tf!(
                "Caché gráfica vaciada: ocupaba {}",
                formato::tamano(ocupaba)
            );
            s.avisar(Tono::Bien, dicho);
        }
        Noticia::Vaciada(Err(m)) => {
            s.avisar(Tono::Mal(sujeto(s, k)), tf!("No se ha podido vaciar: {m}"))
        }
        Noticia::Fin(fin) => acabar(s, k, fin),
        Noticia::Duda(d) => preguntar(s, k, Pregunta::Duda(d)),
        // Con otro juego ya se está poniendo: se espera al mismo.
        Noticia::FaltaMast if s.de_windows.poniendo.is_some() => {
            if let Some(p) = s.de_windows.partidas.get_mut(k) {
                p.fase = Fase::PoniendoMast;
            }
        }
        Noticia::FaltaMast => preguntar(s, k, Pregunta::PonerMast),
        Noticia::Paso(Paso::Puesto(puesto)) => {
            let Some(p) = s.de_windows.partidas.get(k) else {
                return;
            };
            let antes = s.preferencias.de_windows.get(k);
            let arranca = matches!(p.fase, Fase::Abierto { .. });
            let (se_queda, version) = (puesto.receta.version.clone(), puesto.version.clone());
            let de_antes = antes.is_none_or(|g| g.puesto.receta.version == se_queda);
            let estado = match antes.map(|g| g.estado) {
                Some(Estado::Funciona) => Estado::Funciona,
                _ if arranca => Estado::Arranca,
                otro => otro.unwrap_or_default(),
            };
            let nuevo = Guardado {
                titulo: p.titulo.clone(),
                ruta: p.ruta.clone(),
                puesto,
                estado,
                internet: antes.is_some_and(|g| g.internet),
                por_fuera: antes.is_some_and(|g| g.por_fuera),
                mirar: antes.is_some_and(|g| g.mirar),
                // Con otra versión de Mast, lo que no arreglaba nada puede arreglarlo.
                apuntes: antes
                    .filter(|g| g.puesto.version == version)
                    .map(|g| g.apuntes.clone())
                    .unwrap_or_default(),
                antes: antes.and_then(|g| g.antes.clone()),
            };
            if let Some(v) = se_queda.filter(|_| !de_antes) {
                let dicho = tf!("Con la última versión de Mast no arranca: se queda con la {v}");
                let titulo = nuevo.titulo.clone();
                s.avisar_de(Tono::Bien, dicho, &titulo);
            }
            let k = k.to_owned();
            runtime::preferir(s, move |p| {
                p.de_windows.insert(k, nuevo);
            });
        }
        Noticia::Paso(paso) => {
            let Some(p) = s.de_windows.partidas.get_mut(k) else {
                return;
            };
            if let Paso::Medido(m) = paso {
                if p.prueba.is_none() {
                    p.pinta.clone_from(&m.grafico);
                }
                p.medidas = m;
                return;
            }
            if let Paso::Arranca { pinta } = paso {
                p.fase = Fase::Abierto { pinta };
                p.medidas = Medidas::default();
                let dicho = if p.prueba.is_some() {
                    t!("Ya está abierto. Di cómo ha quedado")
                } else {
                    t!("Ya está abierto. Di si va bien")
                };
                let titulo = p.titulo.clone();
                tiempo_jugado::empezar(s, tiempo_jugado::de_windows(k));
                s.avisar_de(Tono::Bien, dicho, &titulo);
            } else {
                p.fase = Fase::Paso(paso);
            }
        }
    }
}

fn preguntar(s: &mut State, k: &str, que: Pregunta) {
    let Some(p) = s.de_windows.partidas.get_mut(k) else {
        return;
    };
    // Ya ha dicho que lo deja: su hilo no espera respuesta.
    if p.cerrando {
        return;
    }
    p.fase = Fase::Pregunta(que);
    let titulo = p.titulo.clone();
    let delante = matches!(&s.dialogo, Some(Dialogo::DeWindows { id }) if id == k);
    // Si ha cerrado el cuadro no se le pone delante otra vez: se le dice, y «Jugar» lo enseña.
    if !delante {
        s.avisar_de(
            Tono::Bien,
            t!("Te espera una pregunta para seguir"),
            &titulo,
        );
    }
}

fn acabar(s: &mut State, k: &str, fin: Fin) {
    let jugado = tiempo_jugado::de_windows(k);
    match &fin {
        Fin::Cerrado { segundos, .. } => tiempo_jugado::acabar(s, &jugado, *segundos),
        _ => tiempo_jugado::cancelar(s, &jugado),
    }
    if matches!(fin, Fin::NoHayManera { .. }) {
        apuntar(s, k, |g| g.estado = Estado::NoFunciona);
    }
    let Some(p) = s.de_windows.partidas.get_mut(k) else {
        return;
    };
    let (titulo, delante) = (
        p.titulo.clone(),
        matches!(&s.dialogo, Some(Dialogo::DeWindows { id }) if id == k),
    );
    p.hilo = None;
    let lo_deja = std::mem::take(&mut p.cerrando);
    if let Some(toca) = p.despues.take() {
        arrancar(s, k, Some(toca));
        return;
    }
    let rendido = matches!(p.fase, Fase::SinArreglo(_));
    if matches!(fin, Fin::ConEsoNo(_)) && p.prueba.is_some() && !lo_deja {
        // Con ese cambio ni arranca: no hace falta preguntar.
        juzgar_la_prueba(s, k, Fue::NoArranca);
        probar_otra(s, k);
        return;
    }
    if !rendido && matches!(fin, Fin::Dejado | Fin::ConEsoNo(_)) {
        s.de_windows.partidas.remove(k);
        // Lo que no se ha llegado a ver no cuenta como probado.
        apuntar(s, k, |g| g.apuntes.retain(|a| a.fue != Fue::SinDecir));
        if delante {
            s.dialogo = None;
        }
    } else if !rendido {
        p.fase = Fase::Acabado(fin.clone());
    }
    if matches!(s.de_windows.mast, Some(EstadoDeMast::Esperando(_))) {
        estrenar(s);
    }
    if rendido {
        return;
    }
    if !delante && let Some(motivo) = por_que_no(&fin) {
        s.avisar(Tono::Mal(Sujeto::llamado(&titulo)), motivo);
    }
}

/// Mast en su publicación.
fn proyecto() -> Proyecto {
    let (autor, nombre) = mast::REPO.split_once('/').unwrap_or_default();
    Proyecto {
        forja: SourceKind::GitHub,
        id: mast::REPO.to_owned(),
        autor: autor.to_owned(),
        nombre: nombre.to_owned(),
        descripcion: String::new(),
        estrellas: 0,
        licencia: Some("AGPL-3.0".to_owned()),
        lenguaje: None,
        actualizado: None,
        archivado: false,
        web: format!("https://github.com/{}", mast::REPO),
        rama: String::new(),
    }
}

/// Con qué nombre se recuerda su descarga.
const NOMBRE: &str = "Mast";

/// Baja Mast de su publicación. Lo demás es lo de cualquier otra app: huella, análisis, firma y Aplicaciones.
fn poner_mast(s: &mut State) {
    if s.de_windows.poniendo.is_some() {
        return;
    }
    s.de_windows.poniendo = Some(Poniendo::Pidiendo);
    let (motores, infra, buzon) = (s.entorno.motores(), s.entorno.infra(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let fin = async {
            let version = consultor::version(&proyecto(), &infra).await?;
            let archivo = version
                .as_ref()
                .and_then(|v| v.archivos.iter().find(|a| mast::es_su_archivo(&a.nombre)))
                .filter(|a| a.sha256.is_some())
                .ok_or(t!(
                    "Ahora mismo no se puede descargar Mast de su publicación"
                ))?;
            motores
                .agregar_directa_con_huella(
                    &archivo.url,
                    Some(&archivo.nombre),
                    motores.carpeta_para(TipoContenido::Programas).ok(),
                    archivo.sha256.as_deref(),
                )
                .map_err(fallos::en_frase)
        }
        .await;
        buzon.enviar(Evento::DeWindows(String::new(), Noticia::PedidoMast(fin)));
    });
}

fn pedido_mast(s: &mut State, fin: Result<String, String>) {
    match fin {
        Ok(descarga) => {
            let suya = descarga.clone();
            runtime::preferir(s, |p| {
                p.proyectos.insert(suya, NOMBRE.to_owned());
            });
            s.de_windows.poniendo = Some(Poniendo::Bajando {
                descarga,
                vista: false,
                desde: Instant::now(),
            });
            s.entorno.pulso().notify_one();
        }
        Err(motivo) => mast_acabado(s, &Err(motivo)),
    }
}

/// Se lo dice a todos los que lo esperan.
fn mast_acabado(s: &mut State, fin: &Result<bool, String>) {
    s.de_windows.poniendo = None;
    for p in s.de_windows.partidas.values_mut() {
        if p.fase == Fase::PoniendoMast {
            p.fase = Fase::Paso(Paso::Mirando);
            if let Some(hilo) = &p.hilo {
                let _ = hilo.send(Dicho::Motor(fin.clone()));
            }
        }
    }
}

fn seguir_poniendo(s: &mut State) -> bool {
    match s.de_windows.poniendo.clone() {
        None | Some(Poniendo::Pidiendo) => false,
        Some(Poniendo::Bajando {
            descarga,
            vista,
            desde,
        }) => {
            let tarde = desde.elapsed() > jugar::APARECE;
            match jugar::situacion(s, &descarga) {
                Situacion::Mal(motivo) => mast_acabado(s, &Err(motivo)),
                Situacion::Falta if tarde || vista => {
                    let motivo = t!("La descarga de Mast se ha quitado de la lista");
                    mast_acabado(s, &Err(motivo.to_owned()));
                }
                Situacion::Falta => return false,
                Situacion::EnCurso => {
                    s.de_windows.poniendo = Some(Poniendo::Bajando {
                        descarga,
                        vista: true,
                        desde,
                    });
                    return false;
                }
                Situacion::Lista(ruta) => {
                    s.de_windows.poniendo = Some(Poniendo::Instalando {
                        descarga: descarga.clone(),
                        pregunta: false,
                    });
                    s.entorno.preparar(descarga, ruta);
                }
            }
            true
        }
        Some(Poniendo::Instalando { descarga, pregunta }) => {
            if !pregunta {
                return false;
            }
            match s.se_pregunta_si_instalar(&descarga) {
                Some(Instalacion::Lista(_)) => return false,
                Some(_) => {
                    s.de_windows.poniendo = Some(Poniendo::Instalando {
                        descarga,
                        pregunta: false,
                    });
                }
                None => mast_acabado(s, &Ok(false)),
            }
            true
        }
    }
}

/// Llega un paso de la instalación de una descarga. Dice si era la de Mast.
pub fn recibir_instalacion(s: &mut State, descarga: &str, paso: &Instalacion) -> bool {
    match &s.de_windows.poniendo {
        Some(Poniendo::Instalando { descarga: suya, .. }) if suya == descarga => {}
        _ => return false,
    }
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
            s.de_windows.poniendo = Some(Poniendo::Instalando {
                descarga: descarga.to_owned(),
                pregunta: true,
            });
        }
        Instalacion::Hecha(_) => {
            s.quitar_la_de_instalar(descarga);
            mast_acabado(s, &Ok(true));
        }
        Instalacion::Fallo(motivo) => {
            s.quitar_la_de_instalar(descarga);
            mast_acabado(s, &Err(tf!("No se pudo instalar Mast: {motivo}")));
        }
        Instalacion::Paquete(_) => {
            s.quitar_la_de_instalar(descarga);
            let motivo =
                t!("Mast viene ahora en un paquete del Instalador: ábrelo tú desde Descargas");
            mast_acabado(s, &Err(motivo.to_owned()));
        }
        Instalacion::Mirando | Instalacion::Copiando => {}
    }
    true
}

/// Lo mismo que [`marcha`] en dos palabras: en su fila de Descargas no cabe más.
pub fn en_su_fila(s: &State, id: &str) -> Option<&'static str> {
    let p = partida(s, id)?;
    Some(match &p.fase {
        Fase::Acabado(_) | Fase::SinArreglo(_) => return None,
        _ if p.cerrando => t!("Cerrando el juego"),
        Fase::Pregunta(_) => t!("Te espera una pregunta"),
        _ if p.se_dice() => t!("Te espera una pregunta"),
        Fase::Abierto { .. } => t!("Abierto"; "un juego"),
        Fase::Paso(_) | Fase::PoniendoMast => t!("Preparando el juego"),
    })
}

/// Por dónde va, mientras se prepara o está abierto.
pub fn marcha(s: &State, id: &str) -> Option<Marcha> {
    let p = partida(s, id)?;
    let sin_cifra = |dicho: String| {
        Some(Marcha {
            dicho,
            avance: None,
        })
    };
    match &p.fase {
        Fase::Acabado(_) | Fase::SinArreglo(_) => None,
        Fase::Abierto { .. } if p.cerrando => sin_cifra(t!("Cerrando el juego").to_owned()),
        _ if p.cerrando => {
            sin_cifra(t!("Dejándolo. Acaba antes lo que tiene entre manos").to_owned())
        }
        Fase::Pregunta(_) => sin_cifra(t!("Te espera una pregunta").to_owned()),
        Fase::Abierto { .. } if p.prueba.is_some() => {
            sin_cifra(t!("Abierto. Di cómo ha quedado").to_owned())
        }
        Fase::Abierto { .. } => sin_cifra(t!("Abierto"; "un juego").to_owned()),
        Fase::PoniendoMast => match &s.de_windows.poniendo {
            Some(Poniendo::Bajando { descarga, .. }) => jugar::bajando(
                s,
                std::slice::from_ref(descarga),
                t!("Descargando Mast, el programa que lo abre"),
            )
            .or_else(|| sin_cifra(t!("Comprobando que no traiga nada malo").to_owned())),
            _ => sin_cifra(t!("Instalando Mast, el programa que lo abre").to_owned()),
        },
        Fase::Paso(paso) => sin_cifra(dicho_de_paso(paso)),
    }
}

fn dicho_de_paso(paso: &Paso) -> String {
    match paso {
        Paso::Mirando => t!("Mirando qué hace falta").to_owned(),
        Paso::Copiando => t!("Dejándolo en su carpeta").to_owned(),
        Paso::Analizando => t!("Comprobando que no traiga nada malo").to_owned(),
        Paso::Bajando(c) => tf!("Descargando {}, de Microsoft", c.nombre()),
        Paso::Poniendo(c) => tf!("Poniendo {}, de Microsoft", c.nombre()),
        Paso::Instalando { a_la_vista: false } => t!("Instalándolo").to_owned(),
        Paso::Instalando { a_la_vista: true } => {
            t!("Sigue los pasos en la ventana de su instalador").to_owned()
        }
        Paso::Abriendo { cambio: None, .. } => {
            t!("Abriéndolo. La primera vez tarda más").to_owned()
        }
        Paso::Abriendo {
            vez: 1,
            cambio: Some(c),
        } => tf!("Probando {}", dicho_de_cambio(c)),
        Paso::Abriendo {
            vez,
            cambio: Some(c),
        } => tf!("No ha arrancado. Intento {vez}: {}", dicho_de_cambio(c)),
        Paso::Arranca { .. } | Paso::Medido(_) | Paso::Puesto(_) => {
            t!("Abierto"; "un juego").to_owned()
        }
    }
}

/// Qué se ha cambiado, para acabar una frase.
pub fn dicho_de_cambio(c: &Cambio) -> String {
    match c {
        Cambio::Version(v) => tf!("con la versión {v} de Mast, la que tenía antes"),
        Cambio::Ajustar(a) => dicho_de_ajuste(*a).to_owned(),
        Cambio::Poner(_) => t!("con piezas de Microsoft que le faltaban").to_owned(),
        Cambio::Pintar(_) => t!("dibujando de otra manera").to_owned(),
    }
}

fn dicho_de_ajuste(a: Ajuste) -> &'static str {
    match a {
        Ajuste::Metal3 => t!("con los gráficos de Apple de antes"),
        Ajuste::EnVentana => t!("en una ventana"),
        Ajuste::PantallaEntera => t!("a pantalla completa"),
        Ajuste::SinRetina => t!("con menos resolución, sin Retina"),
        Ajuste::Pequeno => t!("a 1280 por 720"),
        Ajuste::Windows10 => t!("como si fuera Windows 10"),
        Ajuste::Windows7 => t!("como si fuera Windows 7"),
        Ajuste::MemoriaLimpia => t!("dándole la memoria limpia"),
        Ajuste::PocosNucleos => t!("con cuatro núcleos"),
        Ajuste::SonidoDeMicrosoft => t!("con el sonido de Microsoft"),
    }
}

/// Cómo se le dice a la persona lo que puede estar pasando.
pub fn dicho_de_sintoma(s: Sintoma) -> &'static str {
    undaload_brain::agente::juego::dicho_de_sintoma(s.clave())
}

/// Por qué no ha podido ser. Nada si no ha fallado nada.
pub fn por_que_no(fin: &Fin) -> Option<String> {
    match fin {
        Fin::Imposible(m) => Some(dicho_de_motivo(m)),
        Fin::NoHayManera { causa, .. } => Some(dicho_de_causa(causa)),
        Fin::Cerrado { caida: true, .. } => Some(t!("Se ha cerrado por un fallo suyo").to_owned()),
        Fin::Cerrado { .. } | Fin::ConEsoNo(_) | Fin::Dejado => None,
    }
}

fn dicho_de_causa(c: &Causa) -> String {
    match c {
        Causa::SeCae => t!("Se abre y se cae").to_owned(),
        Causa::SeCierra => t!("Se cierra solo, sin decir por qué").to_owned(),
        Causa::SinVentana => t!("Se queda abierto sin enseñar ninguna ventana").to_owned(),
        Causa::Falta(que) => tf!("Le falta {que}, que no está en Mast ni en el juego"),
        Causa::Pide(c) => tf!("Pide {}, y con él tampoco arranca", c.nombre()),
    }
}

/// Por qué no puede ser, en una frase.
pub fn dicho_de_motivo(m: &Motivo) -> String {
    match m {
        Motivo::DeAntes => {
            t!("Es de un Windows muy antiguo o de MS-DOS: ya no lo abre ni Windows").to_owned()
        }
        Motivo::Controlador => {
            t!("Es un controlador de Windows: solo sirve dentro de Windows").to_owned()
        }
        Motivo::NoEsDeWindows => t!("Dentro no hay nada de Windows que abrir").to_owned(),
        Motivo::SinPrograma => {
            t!("No se ha encontrado ningún programa que abrir dentro").to_owned()
        }
        Motivo::Proteccion(Some(cual)) => tf!(
            "Lleva {cual}, una protección contra trampas que solo va dentro de Windows. Aquí no puede arrancar"
        ),
        Motivo::Proteccion(None) => {
            t!("Su protección contra trampas solo va dentro de Windows. Aquí no puede arrancar")
                .to_owned()
        }
        Motivo::Macos { pide } => tf!("Mast, el programa que lo abre, pide macOS {pide}"),
        Motivo::Memoria { pide, hay } => {
            tf!("Pide unos {pide} GB de memoria y tu Mac tiene {hay}")
        }
        Motivo::Sitio { hace_falta, queda } => tf!(
            "Hacen falta unos {} para prepararlo y quedan {}",
            formato::tamano(*hace_falta),
            formato::tamano(*queda)
        ),
        Motivo::Falta(que) => tf!(
            "Pide partes de Windows que Mast aún no tiene: {}",
            que.iter().take(3).cloned().collect::<Vec<_>>().join(", ")
        ),
        Motivo::NoSeInstala => t!("Su instalador no ha dejado ningún programa puesto").to_owned(),
        Motivo::Analisis(que) if que.is_empty() => {
            t!("El análisis no lo da por bueno, así que no se abre").to_owned()
        }
        Motivo::Analisis(que) => tf!("El análisis no da por bueno «{que}», así que no se abre"),
        Motivo::Otro(motivo) => formato::mayuscula(motivo),
    }
}

/// Cómo está un juego, para quien lo pregunte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Situado {
    /// No es de Windows, o no se ha mirado.
    NoSeSabe,
    /// Se puede probar, y lo que consta de él si consta algo.
    PorProbar(Option<Probado>),
    SinMotor,
    Imposible(String),
    /// En ello, y por dónde.
    Instalando(String),
    Arranca,
    Funciona,
    NoFunciona(Option<String>),
    /// Probando un cambio, y cuál.
    Arreglando(String),
    /// Abierto con un cambio puesto: falta que la persona diga cómo ha quedado.
    PorDecir(String),
    /// Se ha acabado la lista: se queda con lo que mejor iba.
    SinArreglo(Sintoma),
}

impl Situado {
    /// Como lo dice la herramienta del asistente.
    pub fn clave(&self) -> &'static str {
        match self {
            Self::NoSeSabe => "no_se_sabe",
            Self::PorProbar(_) => "por_probar",
            Self::SinMotor => "sin_motor",
            Self::Imposible(_) => "imposible",
            Self::Instalando(_) => "instalando",
            Self::Arranca => "arranca",
            Self::Funciona => "funciona",
            Self::NoFunciona(_) => "no_funciona",
            Self::Arreglando(_) => "arreglando",
            Self::PorDecir(_) => "por_decir",
            Self::SinArreglo(_) => "sin_arreglo",
        }
    }
}

/// Si va a ir, con lo que consta y sin prometer nada. No abre ni baja nada.
pub fn juego_va_a_ir(s: &State, id: &str) -> Situado {
    if let Some(p) = partida(s, id) {
        match (&p.fase, &p.prueba) {
            (Fase::SinArreglo(s), _) => return Situado::SinArreglo(*s),
            (Fase::Abierto { .. } | Fase::Acabado(Fin::Cerrado { .. }), Some(c)) => {
                return Situado::PorDecir(dicho_de_cambio(c));
            }
            (Fase::Paso(_), Some(c)) => return Situado::Arreglando(dicho_de_cambio(c)),
            _ => {}
        }
        match &p.fase {
            Fase::Pregunta(Pregunta::PonerMast) => return Situado::SinMotor,
            Fase::Acabado(Fin::Imposible(m)) => return Situado::Imposible(dicho_de_motivo(m)),
            Fase::Acabado(fin @ Fin::NoHayManera { .. }) => {
                return Situado::NoFunciona(por_que_no(fin));
            }
            Fase::Paso(_) | Fase::PoniendoMast | Fase::Pregunta(_) => {
                let dicho = marcha(s, id).map(|m| m.dicho).unwrap_or_default();
                return Situado::Instalando(dicho);
            }
            Fase::Abierto { .. } | Fase::SinArreglo(_) | Fase::Acabado(_) => {}
        }
    }
    match guardado(s, id).map(|(_, g)| g.estado) {
        Some(Estado::Funciona) => return Situado::Funciona,
        Some(Estado::Arranca) => return Situado::Arranca,
        Some(Estado::NoFunciona) => return Situado::NoFunciona(None),
        Some(Estado::Puesto) => return Situado::PorProbar(None),
        None => {}
    }
    match s.de_windows.vistos.get(id) {
        Some((true, Some(m))) => Situado::Imposible(dicho_de_motivo(m)),
        Some((true, None)) => {
            let ruta = visto::ruta_de(s, id).unwrap_or_default();
            Situado::PorProbar(probados::de(&titulo_de(s, id, &ruta)))
        }
        _ => Situado::NoSeSabe,
    }
}

/// Lo mismo, dicho a la persona. Nada si no hay nada que decir.
pub fn como_esta(s: &State, id: &str) -> Option<String> {
    Some(match juego_va_a_ir(s, id) {
        Situado::NoSeSabe | Situado::PorProbar(None) => return None,
        Situado::PorProbar(Some(p)) => dicho_de(p).to_owned(),
        Situado::SinMotor => t!("Falta Mast, el programa que lo abre").to_owned(),
        Situado::Imposible(m) => m,
        Situado::Instalando(m) => m,
        Situado::Arranca => t!("Arranca. Falta que digas si va bien").to_owned(),
        Situado::Funciona => t!("Funciona: lo has dicho tú").to_owned(),
        Situado::NoFunciona(m) => m.unwrap_or_else(|| t!("No va bien").to_owned()),
        Situado::Arreglando(c) => tf!("Probando {c}"),
        Situado::PorDecir(c) => tf!("Probado {c}. Di cómo ha quedado"),
        Situado::SinArreglo(_) => {
            t!("No se ha podido arreglar: se queda como mejor iba").to_owned()
        }
    })
}

/// Con qué se pone al día y se repara Mast, fuera del hilo de la interfaz.
struct Taller {
    mast: Mast,
    todos: PathBuf,
    carpetas: Vec<PathBuf>,
    trabajo: PathBuf,
    salida: Salida,
}

/// Qué se hace con lo de Microsoft al reparar.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Plantilla {
    Dejarla,
    Rehacerla,
}

impl Taller {
    async fn la_de_ahora(&self) -> Result<Option<PathBuf>, String> {
        let (mast, carpetas) = (self.mast.clone(), self.carpetas.clone());
        tokio::task::spawn_blocking(move || mast.detectar(&carpetas))
            .await
            .map_err(|e| fallos::causa(&e))?
            .map_err(fallos::en_frase)
    }

    /// ¿Hay algún juego abierto? También los de otra vez que estuvo la app.
    fn hay_abiertos(&self) -> bool {
        std::fs::read_dir(&self.todos)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .any(|n| Lugar::de(&self.todos, &n).abierto())
    }

    async fn poner(&self, gate: &Gate, nueva: &Publicada, repetir: bool) -> Result<AlDia, String> {
        let ahora = self.la_de_ahora().await.unwrap_or_default();
        versiones::poner_al_dia(
            &self.mast,
            &self.todos,
            ahora.as_deref(),
            nueva,
            repetir,
            (gate, &self.trabajo),
            &self.salida,
            || self.hay_abiertos(),
        )
        .await
        .map_err(fallos::en_frase)
    }

    /// Cómo está, sin preguntar a nadie de fuera.
    async fn como_esta(&self) -> EstadoDeMast {
        match self.la_de_ahora().await {
            Ok(Some(app)) => EstadoDeMast::AlDia(versiones::numero_de(&app).unwrap_or_default()),
            Ok(None) => EstadoDeMast::NoEsta,
            Err(m) => EstadoDeMast::Danado(m),
        }
    }

    /// Lo de cada día. Con poca batería, con datos limitados o sin conexión no gasta la vez: se vuelve a mirar en una
    /// hora.
    async fn ronda(
        &self,
        gate: &Gate,
        infra: &consultor::InfraRed,
        componentes: Option<&GestorComponentes>,
    ) -> EstadoDeMast {
        let frenada = componentes.is_some_and(|c| c.motivo_de_espera().is_some());
        if frenada || publicada(infra).await.is_err() {
            let _ = std::fs::remove_file(self.todos.join(MIRADO));
            return self.como_esta().await;
        }
        self.al_dia(gate, infra).await
    }

    /// Mira si hay versión nueva y la pone.
    async fn al_dia(&self, gate: &Gate, infra: &consultor::InfraRed) -> EstadoDeMast {
        let puesta = match self.como_esta().await {
            EstadoDeMast::AlDia(puesta) => puesta,
            otro => return otro,
        };
        let fin = async { self.poner(gate, &publicada(infra).await?, false).await };
        match fin.await {
            Ok(AlDia::YaEstaba) => EstadoDeMast::AlDia(puesta),
            Ok(AlDia::Esperando(v)) => EstadoDeMast::Esperando(v),
            Ok(AlDia::Estrenada(v)) => EstadoDeMast::AlDia(v),
            Err(m) => {
                // Sin red, o con una que no pasa la prueba, se sigue con la que va.
                undaload_sistema::diario::anotar("juegos", format!("Mast no se pone al día: {m}"));
                EstadoDeMast::AlDia(puesta)
            }
        }
    }

    /// Comprueba que Mast esté entero y responda. Si no, rehace su copia de procesos, lo vuelve a poner o usa el de
    /// antes. Los juegos y sus partidas no se tocan.
    async fn reparar(
        &self,
        gate: &Gate,
        infra: &consultor::InfraRed,
        plantilla: Plantilla,
    ) -> EstadoDeMast {
        let app = match self.la_de_ahora().await {
            Ok(Some(app)) => Some(app),
            Ok(None) if Versiones::en(&self.todos).actual().is_none() => {
                return EstadoDeMast::NoEsta;
            }
            _ => None,
        };
        let mut fallo = match &app {
            Some(app) => versiones::probada(&self.mast, app).await.err(),
            None => Some("Mast está incompleto".into()),
        };
        if let (Some(_), Some(app)) = (&fallo, &app)
            && !self.hay_abiertos()
        {
            // La copia de sus procesos la hace él: si es lo que está mal, la vuelve a hacer.
            let _ = tokio::fs::remove_dir_all(self.todos.join(".procesos")).await;
            fallo = versiones::probada(&self.mast, app).await.err();
        }
        if fallo.is_some()
            && let Err(m) = async { self.poner(gate, &publicada(infra).await?, true).await }.await
        {
            let antes = versiones::volver_a_la_anterior(&self.mast, &self.todos).await;
            if antes.is_none() {
                return EstadoDeMast::Danado(m);
            }
        }
        let app = match self.la_de_ahora().await {
            Ok(Some(app)) => app,
            Ok(None) => return EstadoDeMast::NoEsta,
            Err(m) => return EstadoDeMast::Danado(m),
        };
        if plantilla == Plantilla::Rehacerla
            && let Err(m) = self.rehacer_lo_comun(app.clone()).await
        {
            return EstadoDeMast::Danado(m);
        }
        EstadoDeMast::AlDia(versiones::numero_de(&app).unwrap_or_default())
    }

    async fn rehacer_lo_comun(&self, app: PathBuf) -> Result<(), String> {
        let (mast, todos, salida) = (self.mast.clone(), self.todos.clone(), self.salida.clone());
        let asa = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            let bajar = |p: &Paquete| {
                asa.block_on(comun::bajar(p, &todos.join(".paquetes"), &salida))
                    .map_err(fallos::en_frase)
            };
            comun::rehacer(&mast, &app, &Lugar::plantilla(&todos), &bajar)
        })
        .await
        .map_err(|e| fallos::causa(&e))?
        .map_err(fallos::en_frase)
    }
}

/// La última versión de su publicación. Las de prueba no cuentan.
async fn publicada(infra: &consultor::InfraRed) -> Result<Publicada, String> {
    let version = consultor::version(&proyecto(), infra).await?;
    version
        .as_ref()
        .and_then(|v| {
            let suyo = v.archivos.iter().find(|a| mast::es_su_archivo(&a.nombre))?;
            Publicada::nueva(&v.etiqueta, &suyo.url, suyo.sha256.as_deref()?)
        })
        .ok_or_else(|| t!("Ahora mismo no se puede descargar Mast de su publicación").to_owned())
}

/// Cada cuánto se mira su publicación, y cada cuánto se mira si toca.
const CADA_DIA: Duration = Duration::from_secs(24 * 60 * 60);
const CADA_HORA: Duration = Duration::from_secs(60 * 60);
/// Su fecha dice cuándo se miró por última vez.
const MIRADO: &str = ".mast-mirado";

/// Una vez al día pone Mast al día, si se usa. Con la app abierta semanas también.
fn mantener(s: &mut State) {
    let hace_poco = |m: Instant| m.elapsed() < CADA_HORA;
    if s.entorno.mudo
        || s.de_windows.motor.is_some()
        || s.preferencias.de_windows.is_empty()
        || s.de_windows.mirado.is_some_and(hace_poco)
        || s.de_windows.mast == Some(EstadoDeMast::Poniendo)
    {
        return;
    }
    s.de_windows.mirado = Some(Instant::now());
    let Some(todos) = todos(s) else { return };
    let marca = todos.join(MIRADO);
    let toca = marca
        .metadata()
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_none_or(|hace| hace >= CADA_DIA);
    if toca {
        s.entorno.en_fila(move || {
            let _ = std::fs::write(&marca, "");
        });
        let componentes = s.entorno.componentes().cloned();
        trabajar_en_mast(s, async move |t, gate, infra| {
            t.ronda(gate, infra, componentes.as_ref()).await
        });
    } else if Versiones::en(&todos).esperando().is_some() {
        estrenar(s);
    } else if s.de_windows.mast.is_none() {
        trabajar_en_mast(s, async |t, _, _| t.como_esta().await);
    }
}

/// Pasa a la versión que estaba esperando a que se cerraran los juegos.
fn estrenar(s: &mut State) {
    trabajar_en_mast(s, async |t, _, _| {
        let ahora = t.la_de_ahora().await.unwrap_or_default();
        let antes = ahora.as_deref().and_then(versiones::numero_de);
        let fin =
            versiones::estrenar_la_que_espera(&t.todos, ahora.as_deref(), || t.hay_abiertos())
                .await;
        match (fin, Versiones::en(&t.todos).esperando()) {
            (Ok(Some(v)), _) => EstadoDeMast::AlDia(v),
            (_, Some(v)) => EstadoDeMast::Esperando(v),
            _ => EstadoDeMast::AlDia(antes.unwrap_or_default()),
        }
    });
}

/// Comprueba Mast de arriba abajo y arregla lo que esté mal. Rehace también lo de Microsoft que comparten los juegos.
/// No toca los juegos ni las partidas.
pub fn reparar_mast(s: &mut State) {
    trabajar_en_mast(s, async |t, gate, infra| {
        t.reparar(gate, infra, Plantilla::Rehacerla).await
    });
}

/// Cómo está Mast. Nada si aún no se ha mirado.
pub fn estado_de_mast(s: &State) -> Option<&EstadoDeMast> {
    s.de_windows.mast.as_ref()
}

fn trabajar_en_mast(
    s: &mut State,
    hacer: impl AsyncFnOnce(&Taller, &Gate, &consultor::InfraRed) -> EstadoDeMast + Send + 'static,
) {
    if s.de_windows.mast == Some(EstadoDeMast::Poniendo) {
        return;
    }
    let Some(todos) = todos(s) else { return };
    let fijadas: BTreeSet<String> = s
        .preferencias
        .de_windows
        .values()
        .flat_map(|g| [&g.puesto.version, &g.puesto.receta.version])
        .flatten()
        .cloned()
        .collect();
    let (buzon, infra, salida) = (
        s.entorno.buzon(),
        s.entorno.infra(),
        s.entorno.salida.clone(),
    );
    let hay = s.entorno.con_analizador(move |gate, trabajo, dentro| {
        let taller = Taller {
            mast: Mast::en(&todos),
            carpetas: jugar::aplicaciones(&trabajo),
            todos,
            trabajo,
            salida,
        };
        let fin = dentro.block_on(hacer(&taller, &gate, &infra));
        Versiones::en(&taller.todos).limpiar(&fijadas);
        buzon.enviar(Evento::DeWindows(String::new(), Noticia::Mast(fin)));
    });
    if hay {
        s.de_windows.mast = Some(EstadoDeMast::Poniendo);
    }
}

/// Un juego de Windows puesto, para quitarlo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instalado {
    pub titulo: String,
    pub clave: String,
    pub carpeta: PathBuf,
    /// Desde cuándo: lo de después son partidas.
    pub desde: u64,
}

fn instalado(s: &State, id: &str) -> Option<Instalado> {
    let (k, g) = guardado(s, id)?;
    Some(Instalado {
        titulo: g.titulo.clone(),
        clave: k.clone(),
        carpeta: Lugar::de(&todos(s)?, k).raiz().to_owned(),
        desde: g.puesto.desde,
    })
}

/// Los que hay puestos, por su nombre.
pub fn instalados(s: &State) -> Vec<Instalado> {
    let claves = s.preferencias.de_windows.keys();
    let mut hay: Vec<Instalado> = claves.filter_map(|k| instalado(s, k)).collect();
    hay.sort_by(|a, b| (&a.titulo, &a.clave).cmp(&(&b.titulo, &b.clave)));
    hay
}

/// El que se puso desde esa descarga.
pub fn instalado_de(s: &State, id: &str) -> Option<Instalado> {
    instalado(s, id).filter(|_| !en_marcha(s, id))
}

/// Ya no está.
pub(crate) fn ya_no_esta(s: &mut State, suyo: &Instalado) {
    s.de_windows.partidas.remove(&suyo.clave);
    let k = suyo.clave.clone();
    runtime::preferir(s, move |p| {
        p.de_windows.remove(&k);
    });
}

/// Vacía los sombreadores que comparten todos. Con uno abierto, no: los está usando.
pub fn vaciar_la_grafica(s: &mut State) {
    let abierto = |p: &Partida| matches!(p.fase, Fase::Abierto { .. } | Fase::Paso(_));
    if s.de_windows.partidas.values().any(abierto) {
        s.avisar(
            Tono::Mal(Sujeto::LaApp),
            t!("Cierra antes los juegos de Windows que tengas abiertos"),
        );
        return;
    }
    let buzon = s.entorno.buzon();
    s.entorno.asa().spawn_blocking(move || {
        let ocupaba = mast::ocupa_la_grafica();
        let fin = mast::vaciar_la_grafica().map(|()| ocupaba);
        let fin = fin.map_err(fallos::en_frase);
        buzon.enviar(Evento::DeWindows(String::new(), Noticia::Vaciada(fin)));
    });
}

/// Lo que se está haciendo con uno, para enseñarlo.
pub fn partida_de<'a>(s: &'a State, id: &str) -> Option<&'a Partida> {
    partida(s, id)
}

/// Mast en un estado, para las escenas.
pub(crate) fn mast_de_muestra(s: &mut State, estado: EstadoDeMast) {
    s.de_windows.mast = Some(estado);
    s.de_windows.todos = Some("/Users/persona/windows".into());
}

/// Uno en una fase, para las escenas: no se abre nada.
pub(crate) fn de_muestra(s: &mut State, id: &str, titulo: &str, fase: Fase) {
    let ruta = PathBuf::from("/Users/persona/Downloads/Undaload/Juegos/juego.exe");
    let nueva = Partida {
        fase,
        ..Partida::nueva(titulo.to_owned(), ruta)
    };
    s.de_windows.partidas.insert(id.to_owned(), nueva);
    s.de_windows.vistos.insert(id.to_owned(), (true, None));
}

#[cfg(test)]
mod tests;
