//! Explorar: mirar qué hay sin saber qué se busca. Es la cara de Buscar en Modelos de IA cuando aún no se
//! ha escrito nada, como el escaparate en Juegos.
//!
//! Se pregunta por páginas a Hugging Face y a Civitai a la vez y se alternan sus respuestas. Las condiciones
//! de Civitai solo dejan usar su catálogo desde otro programa con la cuenta de cada uno, así que sin ella no
//! se le pregunta y se dice. Lo que se ha dejado de querer ver (otra clase, otro orden) no llega a pintarse:
//! cada vuelta lleva el número de los filtros con los que salió.

pub mod bajar;
pub mod muro;
pub mod previa;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use rune::{TextEdit, Tx};
use undaload_brain::acciones::ParaQue;
use undaload_engines::destinos::{Destino, Programa, Sitios};
use undaload_engines::fallos::Diciendo as _;
use undaload_sources::cuentas::Sitio;
use undaload_sources::explorar::{
    self as datos, Clase, Equipo, Ficha, Filtros, Muestra, Opcion, Pagina, Sigue, Tarjeta, Version,
    civitai, huggingface,
};
use undaload_sources::rank;
use undaload_sources::source::SourceKind;

use crate::consultor::{self, InfraRed};
use crate::cuentas;
use crate::escrito::{Leido, Textos};
use crate::runtime::Evento;
use crate::state::{Pantalla, Resultado, State, Tono};

pub use bajar::Bajada;
use muro::{Hacia, Muro};

/// Lo que se espera a un sitio en cada vuelta: si uno tarda, sale lo del otro.
const PLAZO: Duration = Duration::from_secs(12);
/// Con la búsqueda privada: por Tor se tarda más, sobre todo la primera vez.
const PLAZO_POR_TOR: Duration = Duration::from_secs(45);
/// Vueltas seguidas que se dan sin que ninguna traiga nada que enseñar.
const EN_BALDE: u8 = 4;
/// Cuántas tarjetas antes del final se piden más.
const MARGEN: usize = 16;
/// Ejemplos que se recuerdan de cada tarjeta: los demás se piden con su ficha.
const POR_TARJETA: usize = 2;
/// Lo que se puede leer de la presentación de un modelo.
const PRESENTACION: usize = 512 * 1024;

/// A quién se pregunta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Quien {
    /// Hugging Face, por una de las partes en que se divide una clase.
    HuggingFace(usize),
    Civitai,
}

impl Quien {
    fn sitio(self) -> Sitio {
        match self {
            Self::HuggingFace(_) => Sitio::HuggingFace,
            Self::Civitai => Sitio::Civitai,
        }
    }
}

#[derive(Clone, Debug)]
struct Fuente {
    quien: Quien,
    sigue: Sigue,
    /// Por qué no contestó la última vez.
    fallo: Option<String>,
}

/// Lo que se está viendo.
#[derive(Default)]
pub struct Explorar {
    /// Qué se quiere ver.
    pub filtros: Filtros,
    /// Lo escrito para filtrar.
    pub palabras: TextEdit,
    /// Están a la vista los filtros que no son la clase ni el orden.
    pub filtrando: bool,
    /// Lo que ha llegado, en orden.
    pub tarjetas: Vec<Arc<Tarjeta>>,
    claves: HashSet<String>,
    fuentes: Vec<Fuente>,
    /// Cambia con los filtros.
    vuelta: u64,
    /// Se está preguntando.
    pub trayendo: bool,
    /// Ya se ha preguntado alguna vez con estos filtros.
    pub empezado: bool,
    /// Ya se ha decidido si enseñar solo lo que cabe.
    mirado: bool,
    en_balde: u8,
    /// Se ha llegado cerca del final.
    cerca: bool,
    /// Dónde va cada tarjeta. Lo coloca la vista, que es quien sabe el sitio que hay.
    pub muro: RefCell<Muro>,
    /// Con qué vuelta se colocó.
    pub muro_de: std::cell::Cell<u64>,
    /// La tarjeta en la que están las flechas.
    pub activa: Option<usize>,
    /// La ficha abierta: la de una tarjeta del muro o la de un resultado de la búsqueda.
    pub ficha: Option<Abierta>,
    /// La del muro, mientras se mira la de un resultado: al dejarla vuelve a su sitio.
    apartada: Option<Abierta>,
    /// Qué programas hay y dónde guardan sus modelos.
    pub sitios: Option<Sitios>,
    /// Lo que se está bajando, por la clave de su tarjeta y su opción.
    pub bajadas: HashMap<String, Bajada>,
    /// La tarjeta sobre la que está el puntero, para enseñar su vídeo.
    pub encima: Option<usize>,
    /// Ese vídeo.
    pub previa: Option<previa::Previa>,
}

/// Lo que se sabe de la ficha abierta.
#[derive(Clone, Debug, PartialEq)]
pub enum Contenido {
    /// Preguntando.
    Llega,
    /// Todo.
    Esta(Box<Ficha>),
    /// No se pudo, y por qué.
    Fallo(String),
}

/// La ficha de un modelo.
#[derive(Clone, Debug)]
pub struct Abierta {
    /// Lo que ya se sabía por la rejilla.
    pub tarjeta: Arc<Tarjeta>,
    /// Lo demás.
    pub contenido: Contenido,
    /// Qué versión se mira.
    pub version: usize,
    /// Qué opción se bajaría; la recomendada mientras no se elija otra.
    pub opcion: Option<usize>,
    /// Qué ejemplo se ve en grande.
    pub muestra: usize,
    /// La persona ha destapado los ejemplos para adultos de esta ficha.
    pub destapada: bool,
    /// Los ejemplos de cada versión con cómo se hicieron, que llegan aparte.
    ejemplos: HashMap<String, Vec<Muestra>>,
    /// Dónde dejarlo, si se ha elegido.
    pub destino: Option<Destino>,
    /// Se quiso bajar y faltaba la cuenta: al conectarla se sigue.
    pub al_conectar: bool,
    /// Se ve entera la presentación.
    pub entera: bool,
    /// Se ven todas las versiones, y no solo las primeras.
    pub con_todas: bool,
    /// Su galería no está a la vista: su vídeo se para.
    pub fuera: bool,
    /// Está en un idioma que no es el de la app.
    pub ajena: bool,
    /// Con «Reducir movimiento», se ha pedido ver el vídeo.
    pub en_movimiento: bool,
    /// Lo que han escrito de él, ya leído: la descripción y lo nuevo de cada versión.
    pub leidos: Textos,
    /// El resultado de la búsqueda del que es, si no viene del muro.
    pub de_resultado: Option<String>,
    /// Qué versión era ese resultado: es la que se mira al llegar.
    version_pedida: Option<String>,
}

/// Con qué se guarda la descripción entre lo leído.
pub const DESCRIPCION: &str = "descripcion";

/// Y lo nuevo de una versión.
pub fn novedades_de(version: &Version) -> String {
    format!("novedades-{}", version.id)
}

/// Lee lo escrito de una ficha. Nunca en el hilo de la ventana.
fn leer_lo_escrito(f: &Ficha) -> Textos {
    let de_las_versiones = f
        .versiones
        .iter()
        .map(|v| (novedades_de(v), Leido::de(&v.novedades)));
    std::iter::once((DESCRIPCION.to_owned(), Leido::de(&f.descripcion)))
        .chain(de_las_versiones)
        .filter(|(_, l)| !l.vacio())
        .collect()
}

impl Abierta {
    fn nueva(tarjeta: Arc<Tarjeta>, contenido: Contenido) -> Self {
        let leidos = match &contenido {
            // Solo en las escenas viene ya hecha.
            Contenido::Esta(f) => leer_lo_escrito(f),
            _ => Textos::new(),
        };
        Self {
            tarjeta,
            contenido,
            version: 0,
            opcion: None,
            muestra: 0,
            destapada: false,
            ejemplos: HashMap::new(),
            destino: None,
            al_conectar: false,
            entera: false,
            con_todas: false,
            fuera: false,
            ajena: crate::escrito::en_otro_idioma(leidos.values()),
            en_movimiento: false,
            leidos,
            de_resultado: None,
            version_pedida: None,
        }
    }

    /// Lo que se puede traducir de lo que se ve: la descripción y lo nuevo de la versión que se mira.
    pub fn textos(&self) -> Textos {
        let suya = self.version().map(novedades_de);
        self.leidos
            .iter()
            .filter(|(cual, _)| *cual == DESCRIPCION || Some(*cual) == suya.as_ref())
            .map(|(cual, l)| (cual.clone(), l.clone()))
            .collect()
    }

    /// La ficha, si ha llegado.
    pub fn ficha(&self) -> Option<&Ficha> {
        match &self.contenido {
            Contenido::Esta(f) => Some(f),
            _ => None,
        }
    }

    /// ¿No se ha podido traer?
    pub fn fallo(&self) -> bool {
        matches!(self.contenido, Contenido::Fallo(_))
    }

    /// La versión que se mira.
    pub fn version(&self) -> Option<&Version> {
        self.ficha()?.versiones.get(self.version)
    }

    /// La opción que se bajaría.
    pub fn elegida(&self) -> Option<&Opcion> {
        let opciones = &self.version()?.opciones;
        match self.opcion {
            Some(i) => opciones.get(i),
            None => opciones
                .iter()
                .find(|o| o.recomendada)
                .or_else(|| opciones.first().filter(|_| opciones.len() == 1)),
        }
    }

    /// ¿Se puede ver ese ejemplo, o traerlo? El que la plataforma marca para adultos va tapado hasta que se pide, salvo en
    /// la sección de adultos, si va con todo lo demás o si es de Civitai, donde ya se ha pedido al poner la cuenta. Con el
    /// candado echado, ninguno.
    pub fn se_ensena(&self, s: &State, i: usize) -> bool {
        let Some(m) = self.muestras().get(i) else {
            return false;
        };
        let adulta = self.tarjeta.adultos || m.adulta;
        if self.tarjeta.sitio == Sitio::Civitai {
            return crate::candado::deja_ver_lo_de_civitai(s, adulta);
        }
        let pedido =
            self.tarjeta.adultos || self.destapada || !m.adulta || crate::adultos::con_lo_demas(s);
        pedido && crate::candado::se_ensena(s, || adulta)
    }

    /// Los ejemplos que se enseñan.
    pub fn muestras(&self) -> &[Muestra] {
        let de_la_version = self.version().map(|v| {
            self.ejemplos
                .get(&v.id)
                .filter(|m| !m.is_empty())
                .unwrap_or(&v.muestras)
        });
        de_la_version
            .filter(|m| !m.is_empty())
            .unwrap_or(&self.tarjeta.muestras)
    }
}

/// Lo que llega de fuera.
#[derive(Debug)]
pub enum Noticia {
    /// Una vuelta por los sitios: lo de cada uno, en su orden.
    Vuelta(u64, Vec<Result<Pagina, String>>),
    /// La ficha de una tarjeta.
    Ficha(String, Result<(Box<Ficha>, Textos), String>),
    /// Los ejemplos de una versión, con cómo se hicieron.
    Ejemplos {
        /// De qué tarjeta.
        clave: String,
        /// De qué versión.
        version: String,
        /// Los ejemplos.
        muestras: Vec<Muestra>,
    },
    /// Qué programas hay.
    Sitios(Sitios),
    /// Cómo va una descarga.
    Bajada(String, bajar::Noticia),
    /// Lo del vídeo de un ejemplo.
    Previa(previa::Noticia),
}

/// La memoria de este Mac, si se sabe.
pub fn equipo(s: &State) -> Option<Equipo> {
    s.equipo
        .as_ref()
        .map(|e| e.ram_gib)
        .filter(|m| *m > 0.0)
        .map(|memoria_gib| Equipo { memoria_gib })
}

fn fuentes(s: &State, f: &Filtros) -> Vec<Fuente> {
    let nueva = |quien| Fuente {
        quien,
        sigue: Sigue::Principio,
        fallo: None,
    };
    let mut fuentes: Vec<Fuente> = (0..huggingface::partes(f.clase))
        .filter(|parte| huggingface::ruta(f, *parte, &Sigue::Principio).is_some())
        .map(|parte| nueva(Quien::HuggingFace(parte)))
        .collect();
    if cuentas::lista(s, Sitio::Civitai) && civitai::ruta(f, &Sigue::Principio).is_some() {
        fuentes.push(nueva(Quien::Civitai));
    }
    fuentes
}

/// ¿Tiene Civitai de esto y no se le pregunta porque falta la cuenta?
pub fn falta_civitai(s: &State) -> bool {
    !cuentas::lista(s, Sitio::Civitai) && es_de_civitai(&s.explorar.filtros)
}

/// ¿Es algo de lo que Civitai tiene?
pub fn es_de_civitai(f: &Filtros) -> bool {
    civitai::ruta(f, &Sigue::Principio).is_some()
}

/// ¿Va lo de adultos entre lo demás? Lo escrito tiene que valer también allí.
fn con_adultos(s: &State, f: &Filtros) -> bool {
    crate::adultos::con_lo_demas(s) && crate::adultos::vale_entre_lo_suyo(&f.texto)
}

/// ¿Sale lo de Civitai entero, también lo de adultos? Con la cuenta de la persona, siempre: no depende de cómo quiera ver lo
/// demás. Solo lo tapa el candado, y lo escrito tiene que valer también allí.
fn civitai_entero(s: &State, f: &Filtros) -> bool {
    cuentas::lista(s, Sitio::Civitai)
        && !crate::candado::cerrado(s)
        && crate::adultos::vale_entre_lo_suyo(&f.texto)
}

/// Pone en los filtros cómo sale ahora lo de adultos.
fn como_sale(s: &State, f: &mut Filtros) {
    (f.con_adultos, f.civitai_entero) = (con_adultos(s, f), civitai_entero(s, f));
}

/// Lo de adultos sale ya de otra manera: lo que se veía deja de valer, y se vuelve a preguntar al volver a mirarlo.
pub(crate) fn al_dia_con_adultos(s: &mut State) {
    let mut suyos = s.explorar.filtros.clone();
    como_sale(s, &mut suyos);
    let tapado = crate::candado::tapado(s);
    let en_su_clase = s.explorar.filtros.clase == Clase::Adultos;
    if tapado {
        let cerrado = crate::candado::cerrado(s);
        let se_va =
            |a: &mut Abierta| a.tarjeta.adultos && (cerrado || a.tarjeta.sitio != Sitio::Civitai);
        s.explorar.ficha.take_if(se_va);
        s.explorar.apartada.take_if(se_va);
    }
    if s.explorar.filtros == suyos && !(tapado && en_su_clase) {
        return;
    }
    if tapado && en_su_clase {
        s.explorar.filtros.clase = Clase::Todo;
    }
    let e = &mut s.explorar;
    (e.filtros.con_adultos, e.filtros.civitai_entero) = (suyos.con_adultos, suyos.civitai_entero);
    e.vuelta += 1;
    e.fuentes.clear();
    e.tarjetas.clear();
    e.claves.clear();
    (e.trayendo, e.empezado) = (false, false);
    (e.activa, e.encima) = (None, None);
}

/// Empieza de nuevo con los filtros de ahora.
pub fn empezar(s: &mut State) {
    // De serie, solo lo que se puede usar aquí: lo demás está a un clic.
    if !std::mem::replace(&mut s.explorar.mirado, true) && s.explorar.filtros.cabe.is_none() {
        s.explorar.filtros.cabe = equipo(s);
    }
    let mut filtros = s.explorar.filtros.clone();
    como_sale(s, &mut filtros);
    let fuentes = fuentes(s, &filtros);
    s.explorar.filtros = filtros;
    let e = &mut s.explorar;
    e.vuelta += 1;
    e.fuentes = fuentes;
    e.tarjetas.clear();
    e.claves.clear();
    e.trayendo = false;
    e.empezado = true;
    e.en_balde = 0;
    e.cerca = false;
    e.activa = None;
    e.encima = None;
    traer(s);
}

/// Cambia lo que se quiere ver.
pub fn filtrar(s: &mut State, cambio: impl FnOnce(&mut Filtros)) {
    let antes = s.explorar.filtros.clone();
    cambio(&mut s.explorar.filtros);
    let f = &mut s.explorar.filtros;
    // Una familia de otra clase dejaría la rejilla vacía sin que se vea por qué.
    if f.familia
        .is_some_and(|n| !datos::familias(f.clase).any(|x| x.nombre == n))
    {
        f.familia = None;
    }
    if *f != antes {
        s.explorar.ficha = None;
        empezar(s);
    }
}

/// Elige una clase.
pub fn elegir_clase(s: &mut State, clase: Clase) {
    let adultos = clase == Clase::Adultos;
    if adultos && crate::candado::tapado(s) {
        return crate::candado::pedir(s, crate::candado::Para::Modelos);
    }
    // Lo que se escribió para otra clase puede no valer aquí.
    let vale = !adultos || crate::adultos::vale_entre_lo_suyo(&s.explorar.filtros.texto);
    if !vale {
        s.explorar.palabras = TextEdit::new("");
    }
    filtrar(s, |f| {
        f.clase = clase;
        if !vale {
            f.texto.clear();
        }
    });
}

/// Solo lo que cabe en este Mac, o todo.
pub fn alternar_cabe(s: &mut State) {
    let equipo = equipo(s);
    filtrar(s, |f| f.cabe = if f.cabe.is_some() { None } else { equipo });
}

/// Filtra por lo escrito.
pub fn por_palabras(s: &mut State) {
    let texto = s.explorar.palabras.text.trim().to_owned();
    let entre =
        (s.explorar.filtros.clase == Clase::Adultos).then_some(undaload_sources::Category::Adult);
    if rank::consulta_vetada(&texto, entre) {
        // No se le pregunta a nadie.
        s.explorar.palabras = TextEdit::new("");
        return;
    }
    filtrar(s, |f| f.texto = texto);
}

/// Quita todo lo elegido menos la clase.
pub fn quitar_filtros(s: &mut State) {
    s.explorar.palabras = TextEdit::new("");
    filtrar(s, |f| {
        *f = Filtros {
            clase: f.clase,
            orden: f.orden,
            con_adultos: f.con_adultos,
            civitai_entero: f.civitai_entero,
            ..Filtros::default()
        }
    });
}

/// ¿Hay algo elegido que esté dejando cosas fuera?
pub fn con_filtros(s: &State) -> bool {
    let f = &s.explorar.filtros;
    f.familia.is_some() || f.cabe.is_some() || !f.texto.is_empty() || f.autor.is_some()
}

/// Abre Explorar con esto elegido.
fn abrir(s: &mut State, filtros: Filtros) {
    volver(s);
    s.explorar.palabras = TextEdit::new(filtros.texto.clone());
    s.explorar.ficha = None;
    s.explorar.mirado = true;
    if s.explorar.filtros != filtros || !s.explorar.empezado {
        s.explorar.filtros = filtros;
        empezar(s);
    }
}

/// Todo lo que publica alguien. Al volver atrás, la ficha desde la que se vino sigue donde estaba.
pub fn de_su_autor(s: &mut State, sitio: Sitio, autor: &str) {
    crate::donde::guardar_la_busqueda(s, true);
    let mut filtros = Filtros {
        autor: Some((sitio, autor.to_owned())),
        ..Filtros::default()
    };
    como_sale(s, &mut filtros);
    abrir(s, filtros);
}

/// Deja de mirar solo lo de esa persona.
pub fn quitar_autor(s: &mut State) {
    filtrar(s, |f| f.autor = None);
}

/// Busca lo que lleva esa etiqueta, en la misma categoría. También se puede volver.
pub fn por_etiqueta(s: &mut State, etiqueta: &str) {
    crate::donde::guardar_la_busqueda(s, true);
    s.abierto = None;
    s.consulta = TextEdit::new(etiqueta);
    s.categoria = Some(undaload_sources::Category::Modelos);
    crate::runtime::buscar(s);
}

/// Lo que ha pedido el asistente: se enseña y elige la persona.
pub(crate) fn por_encargo(
    s: &mut State,
    para: ParaQue,
    que_quepan: bool,
    palabras: Option<String>,
) {
    let clase = match para {
        ParaQue::Todo => Clase::Todo,
        ParaQue::Chat => Clase::Chat,
        ParaQue::Imagen => Clase::Imagen,
        ParaQue::Video => Clase::Video,
        ParaQue::Transcribir => Clase::Transcribir,
        ParaQue::Voz => Clase::Voz,
        ParaQue::Musica => Clase::Musica,
        ParaQue::TresD => Clase::TresD,
        ParaQue::Lora => Clase::Lora,
    };
    let mut filtros = Filtros {
        clase,
        cabe: equipo(s).filter(|_| que_quepan),
        texto: palabras
            .filter(|p| !rank::consulta_vetada(p, None))
            .unwrap_or_default(),
        ..Filtros::default()
    };
    como_sale(s, &mut filtros);
    abrir(s, filtros);
}

/// Va a Explorar como se dejó, desde el menú o la paleta.
pub fn volver(s: &mut State) {
    s.ir_a(Pantalla::Buscar);
    s.busqueda = None;
    s.abierto = None;
    s.categoria = Some(undaload_sources::Category::Modelos);
}

/// Da otra vuelta por los sitios que tengan más.
fn traer(s: &mut State) {
    let e = &mut s.explorar;
    if e.trayendo {
        return;
    }
    let mut pedidos = Vec::new();
    for (i, fuente) in e.fuentes.iter().enumerate() {
        let ruta = match fuente.quien {
            Quien::HuggingFace(parte) => huggingface::ruta(&e.filtros, parte, &fuente.sigue),
            Quien::Civitai => civitai::ruta(&e.filtros, &fuente.sigue),
        };
        pedidos.extend(ruta.map(|r| (i, fuente.quien, r)));
    }
    if pedidos.is_empty() {
        return;
    }
    e.trayendo = true;
    let (vuelta, filtros, cuantas) = (e.vuelta, e.filtros.clone(), e.fuentes.len());
    let (infra, buzon) = (s.entorno.infra(), s.entorno.buzon());
    let plazo = if s.preferencias.privada {
        PLAZO_POR_TOR
    } else {
        PLAZO
    };
    s.entorno.lanzar(async move {
        let ahora = consultor::ahora();
        let cada = pedidos.into_iter().map(|(i, quien, ruta)| {
            let (infra, filtros) = (&infra, &filtros);
            async move {
                let fin = tokio::time::timeout(plazo, una(infra, quien, &ruta, filtros, ahora))
                    .await
                    .diciendo("fuentes", consultor::CAIDA)
                    .flatten();
                (i, fin)
            }
        });
        let nada = Pagina {
            tarjetas: Vec::new(),
            sigue: Sigue::Fin,
        };
        let mut todas: Vec<_> = (0..cuantas).map(|_| Ok(nada.clone())).collect();
        for (i, fin) in juntos(cada).await {
            todas[i] = fin;
        }
        buzon.enviar(Evento::Explorar(Noticia::Vuelta(vuelta, todas)));
    });
}

/// Espera a todos a la vez.
async fn juntos<T>(tareas: impl Iterator<Item = impl Future<Output = T>>) -> Vec<T> {
    let mut tareas: Vec<_> = tareas.map(|t| (Box::pin(t), None)).collect();
    std::future::poll_fn(move |cx| {
        let mut faltan = false;
        for (tarea, fin) in &mut tareas {
            if fin.is_none() {
                match tarea.as_mut().poll(cx) {
                    std::task::Poll::Ready(v) => *fin = Some(v),
                    std::task::Poll::Pending => faltan = true,
                }
            }
        }
        if faltan {
            return std::task::Poll::Pending;
        }
        std::task::Poll::Ready(tareas.iter_mut().filter_map(|(_, f)| f.take()).collect())
    })
    .await
}

async fn una(
    infra: &InfraRed,
    quien: Quien,
    ruta: &str,
    filtros: &Filtros,
    ahora: i64,
) -> Result<Pagina, String> {
    textos! { const RARO: &str = t!("Ha contestado algo que no se entiende"); }
    match quien {
        Quien::HuggingFace(_) => {
            let (cuerpo, link) = infra.con_enlace(SourceKind::HuggingFace, ruta).await?;
            huggingface::leer(&cuerpo, link.as_deref(), filtros, ahora).diciendo("fuentes", *RARO)
        }
        Quien::Civitai => {
            let cuerpo = infra.con_cuenta(Sitio::Civitai, ruta).await?;
            // Pasa por el filtro todo lo que cuenta cada modelo: que no espere por ello quien pregunta a los demás.
            let filtros = filtros.clone();
            tokio::task::spawn_blocking(move || civitai::leer(&cuerpo, &filtros))
                .await
                .diciendo("fuentes", *RARO)?
                .diciendo("fuentes", *RARO)
        }
    }
}

/// Llega algo de fuera.
pub fn recibir(s: &mut State, noticia: Noticia) {
    match noticia {
        Noticia::Vuelta(vuelta, partes) => recibir_vuelta(s, vuelta, partes),
        Noticia::Ficha(clave, fin) => {
            if let Some(a) = abierta(s, &clave) {
                a.contenido = match fin {
                    Ok((ficha, leidos)) => {
                        // La del resultado que se ha pulsado o, si no, la primera que se pueda bajar.
                        let pedida = a.version_pedida.take();
                        let versiones = &ficha.versiones;
                        a.version = versiones
                            .iter()
                            .position(|v| Some(&v.id) == pedida.as_ref())
                            .or_else(|| versiones.iter().position(|v| v.cerrada.is_none()))
                            .unwrap_or(0);
                        a.ajena = crate::escrito::en_otro_idioma(leidos.values());
                        a.leidos = leidos;
                        if a.de_resultado.is_some() {
                            // Por la búsqueda se sabía poco: el nombre, la licencia y las cifras son los de la ficha.
                            a.tarjeta = Arc::new(ficha.tarjeta.clone());
                        }
                        Contenido::Esta(ficha)
                    }
                    Err(motivo) => Contenido::Fallo(motivo),
                };
                pedir_ejemplos(s);
            }
        }
        Noticia::Ejemplos {
            clave,
            version,
            muestras,
        } => {
            if let Some(a) = abierta(s, &clave) {
                a.ejemplos.insert(version, muestras);
            }
        }
        Noticia::Sitios(sitios) => s.explorar.sitios = Some(sitios),
        Noticia::Bajada(clave, noticia) => bajar::recibir(s, &clave, noticia),
        Noticia::Previa(noticia) => previa::recibir(s, noticia),
    }
}

fn abierta<'a>(s: &'a mut State, clave: &str) -> Option<&'a mut Abierta> {
    s.explorar
        .ficha
        .as_mut()
        .filter(|a| a.tarjeta.clave() == clave)
}

fn recibir_vuelta(s: &mut State, vuelta: u64, partes: Vec<Result<Pagina, String>>) {
    let e = &mut s.explorar;
    if vuelta != e.vuelta {
        return;
    }
    e.trayendo = false;
    let mut nuevas = Vec::new();
    for (fuente, parte) in e.fuentes.iter_mut().zip(partes) {
        match parte {
            Ok(pagina) => {
                if fuente.sigue != Sigue::Fin {
                    fuente.sigue = pagina.sigue;
                    fuente.fallo = None;
                }
                nuevas.push(pagina.tarjetas);
            }
            // Se le vuelve a preguntar lo mismo cuando la persona lo pida.
            Err(motivo) => fuente.fallo = Some(motivo),
        }
    }
    let antes = e.tarjetas.len();
    for mut t in datos::alternar(nuevas) {
        if e.claves.insert(t.clave()) {
            t.muestras.truncate(POR_TARJETA);
            e.tarjetas.push(Arc::new(t));
        }
    }
    if e.tarjetas.len() > antes {
        e.en_balde = 0;
        e.cerca = false;
        return;
    }
    // Lo que se aparta (no cabe, es de adultos) puede vaciar una página entera, y detrás hay más.
    e.en_balde += 1;
    let sin_fallos = e.fuentes.iter().all(|f| f.fallo.is_none());
    if sin_fallos && e.en_balde < EN_BALDE {
        traer(s);
    }
}

impl Explorar {
    /// Tarjetas inventadas, para las escenas: no se pregunta a nadie.
    pub(crate) fn poner_para_escena(&mut self, tarjetas: Vec<Tarjeta>) {
        self.claves = tarjetas.iter().map(Tarjeta::clave).collect();
        self.tarjetas = tarjetas.into_iter().map(Arc::new).collect();
        self.vuelta += 1;
        self.empezado = true;
    }

    /// Como si Civitai no contestara, o ninguno de los dos, para las escenas.
    pub(crate) fn fallar_para_escena(&mut self, motivo: &str, los_dos: bool) {
        self.fuentes = los_dos
            .then_some(Quien::HuggingFace(0))
            .into_iter()
            .chain([Quien::Civitai])
            .map(|quien| Fuente {
                quien,
                sigue: Sigue::Principio,
                fallo: Some(motivo.to_owned()),
            })
            .collect();
    }

    /// Con qué filtros se está: cambia cada vez que se empieza de nuevo.
    pub fn vuelta(&self) -> u64 {
        self.vuelta
    }
}

/// ¿Queda algo por preguntar?
pub fn hay_mas(e: &Explorar) -> bool {
    e.fuentes.iter().any(|f| f.sigue != Sigue::Fin)
}

/// Los sitios que no han contestado, y por qué.
pub fn fallos(e: &Explorar) -> Vec<(Sitio, &str)> {
    let mut fallos: Vec<(Sitio, &str)> = Vec::new();
    for f in &e.fuentes {
        if let Some(motivo) = &f.fallo
            && !fallos.iter().any(|(s, _)| *s == f.quien.sitio())
        {
            fallos.push((f.quien.sitio(), motivo));
        }
    }
    fallos
}

/// Vuelve a preguntar a los que no contestaron.
pub fn repetir(s: &mut State) {
    if s.explorar.fuentes.is_empty() {
        return empezar(s);
    }
    for f in &mut s.explorar.fuentes {
        f.fallo = None;
    }
    s.explorar.en_balde = 0;
    traer(s);
}

/// Se ven estas bandas: cerca del final se piden más.
pub fn al_ver(s: &mut State, bandas: Range<usize>) -> bool {
    let e = &mut s.explorar;
    let ultima = e
        .muro
        .borrow()
        .en_banda(bandas.end.saturating_sub(1))
        .map(|(i, _)| i)
        .max();
    let final_ = bandas.end >= e.muro.borrow().bandas()
        || ultima.is_some_and(|u| u + MARGEN >= e.tarjetas.len());
    if final_ {
        e.cerca = true;
    }
    false
}

/// Lo que toca en cada vuelta de la interfaz. Dice si ha cambiado algo.
pub(crate) fn latir(s: &mut State, tx: &mut Tx) -> bool {
    let mut cambio = previa::latir(s, tx);
    if crate::vista::en_explorar(s) {
        if !s.explorar.empezado {
            empezar(s);
            cambio = true;
        }
        if s.explorar.sitios.is_none() {
            mirar_sitios(s);
        }
        let e = &s.explorar;
        let parado = e.fuentes.iter().any(|f| f.fallo.is_some()) || e.en_balde >= EN_BALDE;
        if std::mem::take(&mut s.explorar.cerca) && !parado && !s.explorar.trayendo {
            traer(s);
            cambio = true;
        }
    }
    // La cuenta es de toda la app: en las pruebas, la de una se mezclaría con la de otra.
    if !cfg!(test) {
        sumar_a_la_cuenta(s, datos::cuenta::recoger());
    }
    cambio | bajar::latir(s)
}

/// Suma lo que se ha apartado de Civitai a lo guardado. En privado no se guarda ni eso.
fn sumar_a_la_cuenta(s: &mut State, nuevo: std::collections::BTreeMap<String, u64>) {
    if nuevo.is_empty() || s.preferencias.privada {
        return;
    }
    for (cual, n) in nuevo {
        *s.preferencias.apartado_de_civitai.entry(cual).or_default() += n;
    }
    s.entorno.guardar(&s.preferencias);
}

/// Mira qué programas hay: se hace al entrar y antes de bajar algo, por si se ha instalado uno.
pub(crate) fn mirar_sitios(s: &mut State) {
    let elegida =
        Some(s.preferencias.carpeta_modelos.clone()).filter(|c| !c.as_os_str().is_empty());
    let descargas = s.entorno.carpeta_de_descargas();
    let Some(casa) = s.entorno.casa() else {
        // En las pruebas y las capturas no hay un Mac que mirar.
        s.explorar.sitios.get_or_insert_with(Sitios::default);
        return;
    };
    let buzon = s.entorno.buzon();
    s.explorar.sitios.get_or_insert_with(Sitios::default);
    s.entorno.lanzar(async move {
        let mirados = tokio::task::spawn_blocking(move || {
            undaload_engines::destinos::detectar(&casa, elegida.as_deref(), &descargas)
        })
        .await;
        if let Ok(sitios) = mirados {
            buzon.enviar(Evento::Explorar(Noticia::Sitios(sitios)));
        }
    });
}

/// La persona elige otra carpeta para sus modelos: vale para este y para los siguientes.
pub fn otra_carpeta(tx: &mut Tx) {
    crate::runtime::elegir_carpeta(tx, |s, raiz| {
        let suya = raiz.clone();
        crate::runtime::preferir(s, |p| p.carpeta_modelos = suya);
        if let Some(a) = &mut s.explorar.ficha {
            a.destino = Some(Destino {
                programa: Programa::Carpeta,
                raiz,
            });
        }
        mirar_sitios(s);
    });
}

/// Abre la ficha de una tarjeta.
pub fn abrir_ficha(s: &mut State, i: usize) {
    let Some(tarjeta) = s.explorar.tarjetas.get(i).cloned() else {
        return;
    };
    s.explorar.activa = Some(i);
    s.explorar.encima = None;
    abrir_tarjeta(s, tarjeta);
}

fn abrir_tarjeta(s: &mut State, tarjeta: Arc<Tarjeta>) {
    s.explorar.ficha = Some(Abierta::nueva(tarjeta, Contenido::Llega));
    mirar_sitios(s);
    pedir_ficha(s);
}

/// La ficha con lo que se le dé, sin preguntar nada.
pub(crate) fn abrir_para_escena(s: &mut State, tarjeta: Arc<Tarjeta>, contenido: Contenido) {
    s.explorar.ficha = Some(Abierta::nueva(tarjeta, contenido));
}

/// Un resultado que es un modelo de los que se saben mirar por dentro, y qué versión suya es.
pub(crate) fn modelo_de(r: &Resultado) -> Option<(Tarjeta, Option<String>)> {
    match &r.proyecto {
        Some(p) if p.forja == SourceKind::HuggingFace => {
            Some((undaload_sources::huggingface::tarjeta(p), None))
        }
        Some(_) => None,
        None => civitai::de_un_resultado(&r.hit),
    }
}

/// La que se ha abierto en el muro.
pub(crate) fn la_del_muro(s: &State) -> Option<&Abierta> {
    s.explorar
        .ficha
        .as_ref()
        .filter(|a| a.de_resultado.is_none())
}

/// La ficha de ese resultado, si es un modelo y se ha pedido la suya.
pub(crate) fn la_del_resultado<'a>(s: &'a State, r: &Resultado) -> Option<&'a Abierta> {
    let a = s.explorar.ficha.as_ref()?;
    (a.de_resultado.as_deref()? == r.clave()).then_some(a)
}

/// Deja la ficha de modelo en lo que se está mirando: la del resultado abierto si es uno, y si no la del muro.
pub(crate) fn seguir_al_resultado(s: &mut State) {
    let abierto = s.ficha().map(Resultado::clave);
    let puesta = s
        .explorar
        .ficha
        .as_ref()
        .and_then(|a| a.de_resultado.clone());
    if puesta.is_some() && puesta != abierto {
        s.explorar.ficha = s.explorar.apartada.take();
    } else if puesta.is_some() || abierto.is_none() {
        return;
    }
    // Las mismas reglas que las imágenes: sin ellas no se pregunta nada de lo que se mira.
    if s.entorno.mudo || s.sin_red || !crate::caratulas::se_pregunta(s) {
        return;
    }
    let Some(r) = s.ficha() else { return };
    let (Some((tarjeta, version)), clave) = (modelo_de(r), r.clave()) else {
        return;
    };
    if tarjeta.sitio == Sitio::Civitai && !cuentas::lista(s, Sitio::Civitai) {
        return;
    }
    poner_la_del_resultado(s, clave, tarjeta, version, Contenido::Llega);
    mirar_sitios(s);
    pedir_ficha(s);
}

/// La pone en lugar de la del muro, que espera.
pub(crate) fn poner_la_del_resultado(
    s: &mut State,
    clave: String,
    tarjeta: Tarjeta,
    version: Option<String>,
    contenido: Contenido,
) {
    let mut nueva = Abierta::nueva(Arc::new(tarjeta), contenido);
    nueva.de_resultado = Some(clave);
    nueva.version_pedida = version;
    let antes = s.explorar.ficha.replace(nueva);
    if let Some(antes) = antes.filter(|a| a.de_resultado.is_none()) {
        s.explorar.apartada = Some(antes);
    }
}

/// Cierra la ficha.
pub fn cerrar_ficha(s: &mut State) {
    s.explorar.ficha = None;
}

/// Pide lo que falta de la ficha abierta.
pub fn pedir_ficha(s: &mut State) {
    let equipo = equipo(s);
    let entero = civitai_entero(s, &Filtros::default());
    let Some(a) = &mut s.explorar.ficha else {
        return;
    };
    a.contenido = Contenido::Llega;
    let t = a.tarjeta.clone();
    let (infra, buzon) = (s.entorno.infra(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let fin = match t.sitio {
            Sitio::HuggingFace => ficha_de_hf(&infra, &t, equipo).await,
            _ => ficha_de_civitai(&infra, &t, equipo, entero).await,
        };
        let fin = match fin {
            Ok(ficha) => tokio::task::spawn_blocking(move || {
                let leidos = leer_lo_escrito(&ficha);
                (Box::new(ficha), leidos)
            })
            .await
            .diciendo("fuentes", *SIN_FICHA),
            Err(motivo) => Err(motivo),
        };
        buzon.enviar(Evento::Explorar(Noticia::Ficha(t.clave(), fin)));
    });
}

textos! { const SIN_FICHA: &str = t!("Ya no está, o ha cambiado desde que se vio"); }

async fn ficha_de_hf(
    infra: &InfraRed,
    vista: &Tarjeta,
    equipo: Option<Equipo>,
) -> Result<Ficha, String> {
    let cliente = infra
        .cliente(SourceKind::HuggingFace)
        .ok_or(t!("Este sitio no se puede consultar"))?;
    let ruta = huggingface::ruta_de_ficha(&vista.id).ok_or(*SIN_FICHA)?;
    let cuerpo = consultor::pedir(&cliente, &ruta).await?;
    let (t, etiquetas) = huggingface::leer_datos(&cuerpo, vista).diciendo("fuentes", *SIN_FICHA)?;
    let ruta = huggingface::ruta_de_archivos(&t).ok_or(*SIN_FICHA)?;
    let presentacion = async {
        let url = huggingface::ruta_de_presentacion(&t)?;
        let bytes = infra.traer(&url, PRESENTACION).await?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    };
    let (archivos, presentacion) = tokio::join!(consultor::pedir(&cliente, &ruta), presentacion);
    huggingface::leer_ficha((t, etiquetas), &archivos?, presentacion.as_deref(), equipo)
        .diciendo("fuentes", *SIN_FICHA)
}

async fn ficha_de_civitai(
    infra: &InfraRed,
    vista: &Tarjeta,
    equipo: Option<Equipo>,
    entero: bool,
) -> Result<Ficha, String> {
    let ruta = civitai::ruta_de_ficha(&vista.id).ok_or(*SIN_FICHA)?;
    let cuerpo = infra.con_cuenta(Sitio::Civitai, &ruta).await?;
    civitai::leer_ficha(&cuerpo, vista, equipo, entero).diciendo("fuentes", *SIN_FICHA)
}

/// De la versión que se mira, cómo se hizo cada ejemplo. Solo lo cuenta Civitai, y aparte.
fn pedir_ejemplos(s: &mut State) {
    let Some(a) = &s.explorar.ficha else {
        return;
    };
    let Some(version) = a.version().map(|v| v.id.clone()) else {
        return;
    };
    if a.tarjeta.sitio != Sitio::Civitai || a.ejemplos.contains_key(&version) {
        return;
    }
    let Some(ruta) = civitai::ruta_de_version(&version) else {
        return;
    };
    let entero = civitai_entero(s, &Filtros::default());
    let (clave, adultos) = (a.tarjeta.clave(), entero || a.tarjeta.adultos);
    let (infra, buzon) = (s.entorno.infra(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        // Si no llega, la ficha se queda con las imágenes sin su receta.
        if let Ok(cuerpo) = infra.con_cuenta(Sitio::Civitai, &ruta).await
            && let Ok(muestras) = civitai::leer_ejemplos(&cuerpo, adultos)
        {
            buzon.enviar(Evento::Explorar(Noticia::Ejemplos {
                clave,
                version,
                muestras,
            }));
        }
    });
}

/// Mira otra versión.
pub fn elegir_version(s: &mut State, i: usize) {
    if let Some(a) = &mut s.explorar.ficha {
        a.version = i;
        a.opcion = None;
        a.muestra = 0;
        a.destino = None;
        pedir_ejemplos(s);
    }
}

/// Copia algo y lo dice.
pub fn copiar(s: &mut State, que: &str, texto: String, tx: &mut Tx) {
    tx.copy(texto);
    s.avisar(Tono::Bien, tf!("{que}, copiado"));
}

/// Con las flechas, la tarjeta de al lado; dice cuál, para que la vista la enseñe.
pub fn mover(s: &mut State, hacia: Hacia) -> Option<f32> {
    let e = &mut s.explorar;
    let muro = e.muro.borrow();
    let i = match e.activa {
        Some(desde) => muro.vecina(desde, hacia)?,
        None if !e.tarjetas.is_empty() => 0,
        None => return None,
    };
    let p = muro.puesta(i)?;
    drop(muro);
    e.activa = Some(i);
    Some(p.y)
}

/// Se ha conectado o quitado una cuenta.
pub(crate) fn al_cambiar_de_cuenta(s: &mut State, sitio: Sitio) {
    if sitio == Sitio::Civitai && s.explorar.empezado {
        // Hay, o deja de haber, otro sitio al que preguntar.
        if s.explorar
            .ficha
            .as_ref()
            .is_some_and(|a| a.tarjeta.sitio == sitio)
        {
            s.explorar.ficha = None;
        }
        empezar(s);
    }
    let seguir = s
        .explorar
        .ficha
        .as_mut()
        .is_some_and(|a| a.tarjeta.sitio == sitio && std::mem::take(&mut a.al_conectar));
    if seguir && cuentas::lista(s, sitio) {
        bajar::pedir(s);
    }
}

/// La persona ha vuelto del navegador, quizá de aceptar algo.
pub(crate) fn al_volver(s: &mut State) {
    bajar::seguir_paradas(s);
}

/// Se enciende o se apaga la búsqueda privada: cambia a quién se le puede preguntar.
pub(crate) fn al_cambiar_de_red(s: &mut State) {
    // Lo pedido por una red no se enseña al pasar a la otra.
    s.explorar.ficha.take_if(|a| a.de_resultado.is_some());
    s.explorar.apartada = None;
    if s.explorar.empezado {
        s.explorar.empezado = false;
        s.explorar.ficha = None;
        s.explorar.tarjetas.clear();
        s.explorar.fuentes.clear();
        s.explorar.vuelta += 1;
        s.explorar.trayendo = false;
    }
}

#[cfg(test)]
mod pruebas;
