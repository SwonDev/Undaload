//! Estado de la app. La vista es una función pura de [`State`]; todo lo que ocurre fuera del hilo
//! de la interfaz vuelve como un [`Evento`](crate::runtime::Evento) y se aplica en `poll`.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;

use rune::{Live, TextEdit};
use rune_kit::shell::PaneState;
use undaload_brain::AssistantConfig;
use undaload_brain::acciones::{Accion, Faena};
use undaload_brain::assistant::{MachineFacts, SearchPlan};
use undaload_brain::significado::EstadoSignificado;
use undaload_engines::amule::DeEd2k;
use undaload_engines::componentes::{Componente, EstadoComponente};
use undaload_engines::descomprimir::Marcha;
use undaload_engines::detalle::Detalle;
use undaload_engines::emule::Perfil;
use undaload_engines::estadisticas::{Punto, Totales};
use undaload_engines::importar::{Examen, Programa};
use undaload_engines::manager::{Apartado, DeEmule, EnDisco, Importacion, Mudanza, Reserva};
use undaload_engines::salud::Averia;
use undaload_engines::store::Descarga;
use undaload_engines::verificacion::{Avance, Resumen};
use undaload_engines::{EngineKind, EstadoDescarga, Transferencia};
use undaload_sources::abierto::{self, Proyecto};
use undaload_sources::category::Recurso;
use undaload_sources::juego::{Juego, Partida};
use undaload_sources::red_privada::EstadoTor;
use undaload_sources::{Category, SourceKind};

use crate::agrupar::{self, Linea, Obra};
use crate::avisos::Avisos;
use crate::chat::{Eco, Preguntado};
use crate::consultor::{self, Condiciones, Filtros, TandaEd2k};
use crate::criba::{Criba, Facetas, Filtrando};
use crate::embudo::{Cuenta, Libro, Siguiente};
use crate::modelo::Modelo;
use crate::ordenar::{self, Lista};
use crate::preferencias::Preferencias;
use crate::programas::{Consulta, Instalacion, Origen};
use crate::reproduccion::{Aparte, Flotante, Salidas, Viendo};
use crate::runtime::Entorno;
use crate::sistema::Desvelo;
use crate::theme::Tema;
use crate::torrents::Mudando;
use crate::vista::ajustes::Selectores;
use crate::vista::brillos::Brillos;
use crate::vista::marea::Oceano;

/// Muestras de la curva de velocidad: una por segundo, un minuto.
pub const MUESTRAS: usize = 60;

/// Lo que hay en otros programas.
#[derive(Clone, Debug, Default)]
pub struct EnOtros {
    /// Cada uno de torrents que tiene algo.
    pub torrents: Vec<Examen>,
    /// El aMule de este Mac, o el eMule de la carpeta que se ha elegido.
    pub emule: Option<Box<Perfil>>,
    /// Lo de las apps con las que veía, leía y oía.
    pub tuyo: crate::de_otras::Tuyo,
    /// De los que hay, los que la persona ha dejado fuera, por su nombre.
    pub fuera: HashSet<&'static str>,
    /// Lo elegido no era de ninguno.
    pub fallo: Option<String>,
}

/// Cómo ha quedado.
#[derive(Clone, Debug, Default)]
pub struct DeOtros {
    pub torrents: Vec<(Programa, Importacion)>,
    /// El motor de torrents no ha podido con ellos.
    pub fallo: Option<String>,
    /// De cuál, y cómo ha ido.
    pub emule: Option<(&'static str, Result<Box<DeEmule>, String>)>,
    /// Lo de cada app con la que veía, leía u oía, dicho.
    pub tuyo: Vec<(
        undaload_engines::de_otras::App,
        Vec<crate::de_otras::Renglon>,
    )>,
    /// Por qué no se ha podido guardar lo de esas apps: no se ha traído nada de ellas.
    pub tuyo_fallo: Option<String>,
}

/// En qué punto va traer lo de otros programas.
#[derive(Clone, Debug)]
pub enum Traida {
    /// Mirando qué hay.
    Mirando,
    /// Lo encontrado; vacío si no hay ninguno.
    Hallado(EnOtros),
    /// Añadiéndolo. Con lo que se copia, cuánto va, de cien.
    Trayendo(Option<u8>),
    /// Cómo ha quedado.
    Hecho(DeOtros),
    /// No se pudo.
    Fallo(String),
}

/// Secciones de la app, en el orden del lateral.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pantalla {
    /// Buscar en todas las fuentes, con el detalle al lado.
    #[default]
    Buscar,
    /// Pedir las cosas en lenguaje natural.
    Asistente,
    /// Lo que se está bajando y lo recién llegado.
    Descargas,
    /// Los archivos que ya se tienen.
    Biblioteca,
    /// Las carpetas que se comparten y las que comparten otros.
    Compartir,
    /// Qué fuentes responden.
    Fuentes,
    /// Apariencia, carpeta, motores y asistente.
    Ajustes,
}

impl Pantalla {
    /// Todas, en el orden en que se ven.
    pub const TODAS: [Self; 7] = [
        Self::Buscar,
        Self::Asistente,
        Self::Descargas,
        Self::Biblioteca,
        Self::Compartir,
        Self::Fuentes,
        Self::Ajustes,
    ];

    /// Con qué nombre se recuerda.
    pub fn id(self) -> &'static str {
        match self {
            Self::Buscar => "buscar",
            Self::Asistente => "asistente",
            Self::Descargas => "descargas",
            Self::Biblioteca => "biblioteca",
            Self::Compartir => "compartir",
            Self::Fuentes => "fuentes",
            Self::Ajustes => "ajustes",
        }
    }

    /// Nombre visible.
    pub fn titulo(self) -> &'static str {
        match self {
            Self::Buscar => t!("Buscar"),
            Self::Asistente => t!("Asistente"),
            Self::Descargas => t!("Descargas"),
            Self::Biblioteca => t!("Biblioteca"),
            Self::Compartir => t!("Compartir"),
            Self::Fuentes => t!("Fuentes"),
            Self::Ajustes => t!("Ajustes"),
        }
    }
}

/// Un archivo que la fuente declara dentro de un resultado.
#[derive(Clone, Debug, PartialEq)]
pub struct Archivo {
    /// Ruta dentro del contenido.
    pub nombre: String,
    /// Tamaño en bytes, si se declara.
    pub tamano: Option<u64>,
    /// SHA-256, si se declara.
    pub sha256: Option<String>,
}

/// Un resultado de búsqueda.
#[derive(Clone, Debug, PartialEq)]
pub struct Resultado {
    /// Datos normalizados de la fuente.
    pub hit: undaload_sources::hit::SearchHit,
    /// Puntuación combinada, de 0 a 1.
    pub score: f64,
    /// Archivos, cuando la fuente los declara.
    pub archivos: Vec<Archivo>,
    /// Proyecto de código abierto, si lo es.
    pub proyecto: Option<Proyecto>,
    /// Lo que se sabe de él como juego, si se buscaban juegos.
    pub juego: Option<Juego>,
    /// Qué obra es y en qué calidad, leído de su título al llegar.
    pub ficha: undaload_sources::obra::Ficha,
    /// Los demás nombres con los que se comparte en eD2k, del más usado al menos.
    pub otros_nombres: Vec<String>,
    /// Por qué no fiarse, si hay motivo.
    pub aviso: Option<undaload_engines::ed2k::Aviso>,
    /// De dónde sale cuántos lo comparten.
    pub gente: crate::recuento::Cuenta,
}

/// Lo que trae un torrent del que se mira la ficha, sin haberlo añadido.
#[derive(Clone, Debug, PartialEq)]
pub enum PreviaTorrent {
    /// Se está preguntando.
    Pidiendo,
    Lista(Box<undaload_engines::manager::TorrentMirado>),
    /// Con la búsqueda privada no se pregunta a otra gente, y su fuente no da el `.torrent`.
    NoDisponibleEnTor,
    /// No ha llegado.
    Fallo,
}

/// La clave de un archivo de eD2k: su hash, se llame como se llame.
pub fn clave_ed2k(hash: &str) -> String {
    format!("ed2k:{}", hash.to_ascii_lowercase())
}

impl Resultado {
    /// ¿Lo da esa fuente, aunque se enseñe el de otra?
    pub fn esta_en(&self, fuente: SourceKind) -> bool {
        self.hit.source == fuente || self.hit.tambien_en.contains(&fuente)
    }

    /// Identidad estable: la lista se reordena mientras llegan fuentes y la selección no puede
    /// depender de la posición.
    pub fn clave(&self) -> String {
        // De un mismo juego hay una copia por idioma, y todas salen de la misma página.
        if let Some(ultima) = self.partida().and_then(|p| p.piezas.last()) {
            return format!("{}:{}", self.hit.source.id(), ultima.sha256);
        }
        match &self.hit.infohash {
            Some(hash) => hash.to_hex(),
            None => {
                // En eD2k el mismo archivo cambia de nombre según llegan los de los demás.
                if let Some(hash) = self.hash_ed2k() {
                    return clave_ed2k(hash);
                }
                // Dos fichas distintas pueden llamarse igual: las distingue su dirección.
                // El archivo antes que la página: una distribución o un registro reúnen varios.
                let direccion = self
                    .hit
                    .descarga_directa
                    .as_deref()
                    .or(self.hit.torrent_url.as_deref())
                    .or(self.hit.source_url.as_deref());
                let fuente = self.hit.source.id();
                match (direccion, &self.hit.magnet, self.hit.size) {
                    (Some(direccion), ..) => format!("{fuente}:{direccion}"),
                    // En eD2k muchos archivos distintos se llaman igual: el enlace lleva su huella.
                    (None, Some(enlace), _) => format!("{fuente}:{enlace}"),
                    (None, None, Some(bytes)) => {
                        format!("{fuente}:{}:{bytes}", self.hit.title)
                    }
                    (None, None, None) => format!("{fuente}:{}", self.hit.title),
                }
            }
        }
    }

    fn hash_ed2k(&self) -> Option<&str> {
        let enlace = self.hit.magnet.as_deref()?.strip_prefix("ed2k://|file|")?;
        enlace.split('|').nth(2)
    }

    /// La licencia, o dónde hay que ir a por ello, en las fuentes que lo dicen.
    pub fn condiciones(&self) -> Option<&str> {
        let las_dice = matches!(
            self.hit.source,
            SourceKind::DatosGob | SourceKind::OpenAlex | SourceKind::Kiwix
        );
        las_dice
            .then_some(self.hit.category_code.as_deref())
            .flatten()
    }

    /// Lo que hace falta para jugarlo desde aquí, si se puede.
    pub fn partida(&self) -> Option<&Partida> {
        self.juego.as_ref()?.partida.as_ref()
    }

    /// La página del resultado, si se puede abrir en el navegador.
    pub fn web(&self) -> Option<&str> {
        self.hit
            .source_url
            .as_deref()
            .filter(|u| u.starts_with("https://") || u.starts_with("http://"))
    }

    /// Lo que se puede dar a otra persona para que lo baje: sin la clave de esta. Nada si es de un sitio privado.
    pub fn enlace_para_compartir(&self) -> Option<String> {
        use undaload_sources::secreto;
        let magnet = self.hit.magnet.as_deref().filter(|_| !self.hit.private);
        magnet.and_then(secreto::enlace_para_compartir)
    }

    /// Su enlace o, si no se puede dar, su torrent o su página, que tampoco lleven clave.
    pub fn direccion_para_compartir(&self) -> Option<String> {
        use undaload_sources::secreto;
        let torrent = self.hit.torrent_url.as_deref();
        let limpia = |url: &&str| !secreto::en_una_direccion(url);
        self.enlace_para_compartir()
            .or_else(|| torrent.filter(limpia).map(str::to_owned))
            .or_else(|| self.web().filter(limpia).map(str::to_owned))
    }

    /// ¿Se baja de la gente, como los torrents y eD2k? Eso no puede ir por Tor.
    pub fn entre_todos(&self) -> bool {
        self.hit.source == SourceKind::Ed2k
            || self.hit.magnet.is_some()
            || self.hit.torrent_url.is_some()
    }

    fn da_el_enlace_aparte(&self) -> bool {
        matches!(
            self.hit.source,
            SourceKind::PeerTube | SourceKind::Nasa | SourceKind::GoogleFonts
        )
    }

    /// ¿Trae la persona el juego, y de aquí sale solo el programa?
    pub(crate) fn es_rehecho(&self) -> bool {
        false
    }

    /// ¿Se puede descargar? `PeerTube` y la NASA, por ejemplo, dan el enlace aparte, al pedirlo. De un juego
    /// rehecho se baja el programa, no el juego: eso se hace desde su ficha, que lo explica.
    pub fn descargable(&self) -> bool {
        if self.es_rehecho() {
            return false;
        }
        self.hit.magnet.is_some()
            || self.hit.torrent_url.is_some()
            || self.hit.descarga_directa.is_some()
            || self.proyecto.is_some()
            || self.hit.source.es_plataforma()
            || self.partida().is_some()
            || (self.hit.source == SourceKind::Propio
                && self.hit.source_url.is_some()
                && self.hit.category_code.as_deref()
                    == Some(undaload_sources::propio::EN_SU_PAGINA))
            || self.da_el_enlace_aparte()
    }
}

/// Con tantas copias que llevan todo lo buscado, lo de las plataformas espera plegado.
const COPIAS_DE_SOBRA: usize = 3;

/// Lo que contestó una fuente en la búsqueda en curso.
#[derive(Clone, Debug, PartialEq)]
pub enum Respuesta {
    /// Aún no ha contestado.
    Esperando,
    /// Contestó con tantos resultados.
    Lista(usize),
    /// No se pudo consultar, con el motivo.
    Fallo(String),
}

/// Por qué no se ha preguntado a una fuente.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SinPreguntar {
    /// Solo se ha pedido lo de código abierto, o solo lo de otras personas.
    Origen,
    /// eD2k estaba arrancando.
    Arrancando,
    /// eD2k no ha podido arrancar.
    NoArranca,
    /// No puede ir solo por la VPN.
    PorLaVpn,
    /// Necesita lo de bajar vídeos, que se instala al pedir el primero.
    SinInstalar,
    /// Sus condiciones piden entrar con la cuenta de cada uno, y no hay ninguna.
    SinCuenta,
    /// La ha apagado la persona.
    Apagada,
}

/// Kad en una búsqueda privada: va por UDP, y por Tor no puede. No se le pregunta sin que la persona lo diga.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KadAparte {
    /// No hay nada que decir: no es privada, o ya va incluido.
    #[default]
    NoToca,
    /// Se puede pedir.
    Falta,
    /// Pedido, y por la conexión de la persona.
    Preguntando,
    Hecho,
    /// No ha contestado.
    Fallo,
}

/// La búsqueda en curso o la última hecha.
#[derive(Clone, Debug, Default)]
pub struct Busqueda {
    /// Distingue una búsqueda de la anterior: lo que llegue tarde de otra se descarta.
    pub id: u64,
    /// Cuándo empezó.
    pub desde: Option<std::time::Instant>,
    /// Texto buscado.
    pub texto: String,
    /// Lo que escribió la persona para pedirla: lo que diga después es de otra cosa.
    pub dicho: String,
    /// Se hizo en privado: lo que salga de ella lo es, aunque ya se haya apagado.
    pub privada: bool,
    /// Condiciones que puso el asistente.
    pub filtros: Filtros,
    /// Lo que ha contestado cada fuente consultada.
    pub fuentes: Vec<(SourceKind, Respuesta)>,
    /// Las que la persona nombró al pedirla: de esas se dice si no han respondido.
    pub nombradas: Vec<SourceKind>,
    /// A las que se podría haber preguntado, y por qué no se ha hecho.
    pub sin_preguntar: Vec<(SourceKind, SinPreguntar)>,
    /// Cómo está Kad, si es privada.
    pub kad: KadAparte,
    /// Lo que solo ha dado él, por clave.
    pub de_kad: HashSet<String>,
    /// Lo que ha contestado cada buscador de la persona, por su identificador.
    pub buscadores: Vec<(String, Respuesta)>,
    /// Fallaron también la última vez que se les volvió a preguntar: ya no se insiste.
    pub rendidas: HashSet<SourceKind>,
    /// Parecido de cada resultado con lo buscado, por clave.
    pub afinidad: HashMap<String, f32>,
    /// Todo lo recibido, sin ordenar.
    pub brutos: Vec<Resultado>,
    /// Categoría con la que se buscó.
    pub categoria: Option<Category>,
    /// El título de la obra en otros idiomas.
    pub nombres: Vec<String>,
    /// Aún se está preguntando por ese otro título.
    pub ampliando: bool,
    /// Ya han pasado los primeros segundos: la lista puede quedarse quieta.
    pub asentada: bool,
    /// Se está comparando por significado antes de fijar la lista.
    pub afinando: bool,
    /// El puntero anda por la lista: mientras siga ahí, lo que llega no mueve lo que tiene debajo.
    pub sujeta: bool,
    /// Claves en el orden en que se enseñaron; vacío mientras la lista aún se mueve.
    pub fijas: Vec<String>,
    /// El orden de todas, también de las que esconde un filtro, mientras no hay nada fijo.
    pub por_fijar: Vec<String>,
    /// Con qué se queda la persona de lo que ha llegado.
    pub criba: Criba,
    /// Llegados después que merecen estar entre los primeros.
    pub mejores_nuevos: usize,
    /// Se fijó sin que nada cumpliera lo pedido: lo que se ve no se retira al llegar algo que sí.
    pub sin_filtrar: bool,
    /// La copia recomendada de cada obra que ya se está mirando: no cambia sola.
    pub elegidas: HashMap<String, String>,
    /// La que se enseñaba de cada obra marcada al pedir otro orden: es la que se va a descargar, y sigue siéndolo.
    pub marcadas: HashMap<String, String>,
    /// Por fuentes, las claves de sus filas como se están mirando: ni los apartados ni ellas cambian de sitio.
    pub apartados: Vec<String>,
    /// Lo que su fuente dice que es de otra categoría.
    pub de_otra: Vec<Resultado>,
    /// Claves de lo de eD2k que no se enseña nunca.
    pub vetados_ed2k: HashSet<String>,
    /// Lo que se supo de cada fila al llegar.
    pub llegadas: Libro,
    /// Lo que se ha hecho con ellas al combinarlas.
    pub repartidas: Libro,
    /// Cuántas se han apartado que podrían valer.
    pub dudosos: usize,
    /// Cuántas de adultos han salido sin pedirlas.
    pub de_adultos: usize,
    /// Lo de adultos va entre lo demás, porque la persona lo quiere así.
    pub con_adultos: bool,
    /// La ha hecho Undine y no toca nada de adultos: ni se ha pedido, ni va con todo lo demás.
    pub sin_adultos: bool,
    /// Lo que ha llegado y ahora no se enseña.
    pub fuera_de_la_vista: crate::candado::FueraDeLaVista,
    /// La persona ha pedido ver también lo dudoso.
    pub con_dudosos: bool,
    /// Claves de lo dudoso que está en la lista.
    pub dudosas: HashSet<String>,
    /// No ha quedado nada más que lo dudoso, y es lo que se enseña.
    pub solo_dudosos: bool,
    /// Por dónde se puede seguir preguntando.
    pub siguientes: Vec<Siguiente>,
    /// Páginas que se están pidiendo.
    pub trayendo: usize,
    /// Tandas de páginas pedidas sin que la persona haya bajado más.
    pub tandas: u8,
    /// Hasta qué línea se ve.
    pub hasta: usize,
    /// Lo escrito describe algo: qué título puede ser.
    pub que_sera: Option<crate::que_titulo::QueSera>,
    /// Lo escrito en Buscar, por si no sale nada con ese nombre: entonces se mira qué puede ser.
    pub si_no_sale: Option<String>,
    /// Se está mirando si lo escrito lleva una errata.
    pub corrigiendo: bool,
    /// Ya se ha mirado.
    pub corregida: bool,
    /// La que se hará si las fuentes que faltan tampoco tienen lo escrito.
    pub correccion: Option<undaload_sources::errata::Correccion>,
    /// Lo escrito se queda a una letra de un título conocido.
    pub parece: bool,
    /// Lo que se escribió, si se busca otra cosa por ser una errata evidente.
    pub errata: Option<Errata>,
    /// Buscar lo escrito tal cual, sin corregirlo.
    pub literal: bool,
    /// Ya se ha apuntado cómo le ha ido a cada fuente.
    pub chequeada: bool,
    /// De los nombres, los que son de obras de quien se busca, con su año: «The Great Train Robbery 1903».
    pub de_sus_obras: Vec<String>,
    /// Qué es lo que se busca, según las fichas públicas.
    pub ficha: Option<Arc<undaload_sources::fichas::Ficha>>,
    /// Se está preguntando a las fichas.
    pub fichando: bool,
    /// De qué va, si es una serie.
    pub argumento: crate::entera::argumento::Argumento,
    /// Las fichas han contestado que no conocen nada que se llame así.
    pub no_consta: bool,
    /// Los idiomas que se piden, el preferido delante.
    pub lenguas: Vec<undaload_sources::idioma::Lengua>,
    /// Lo que se ha vuelto a preguntar porque faltaba.
    pub vuelta: crate::entera::vuelta::Vuelta,
    /// Qué se ha pedido exactamente, si la ha lanzado el asistente.
    pub pedido: Option<Arc<crate::encontrar::PedidoDicho>>,
    /// Lo mismo, en campos, si lo ha pedido Undine por su camino: entonces decide con ellos.
    pub campos: Option<Arc<crate::unico::Pedida>>,
    /// De la clase que se ha pedido no hay ninguna, y se mira lo que se llame igual: no se dice que sea esa.
    pub no_consta_que_sea: bool,
    /// Lo que se lee delante de lo que se diga de ella: «It.», si ha preguntado cómo se llama.
    pub cabeza: String,
    /// Se ha pedido descargarlo: en cuanto se sepa qué hay, se descarga o se ofrece.
    pub se_descarga: bool,
    /// La quiere descargada, aunque salga cuando ya se ha dicho que no estaba.
    pub la_queria: bool,
    /// Lo que se ha decidido con ella.
    pub dictamen: Option<crate::dictamen::Dictamen>,
    /// Con qué se intentó decidir la última vez. Con lo mismo saldría lo mismo.
    pub cotejada: Option<crate::encontrar::Cotejo>,
    /// Lo que se ha seguido buscando.
    pub rondas: crate::rondas::Rondas,
    /// Se ha esperado a las fuentes todo lo que se les espera: lo que llegue después va detrás.
    pub esperada: bool,
    /// En qué orden se han enseñado los bloques de la obra y sus filas.
    pub puestos: Vec<String>,
    /// Si sus temporadas son pocas y dicen lo que hay de cada una. Se decide una vez, cuando consta cuántas son: si cambiara con cada una
    /// que llega, todo saltaría.
    pub en_tarjetas: Option<bool>,
    /// Por cuáles se ha preguntado cuánta gente los comparte.
    pub recuentos: crate::recuento::Recuentos,
}

impl Busqueda {
    /// Se queda con lo que se decidió al ordenar una copia suya y devuelve el resto de la copia.
    fn decidido(&mut self, ordenada: Self) -> Self {
        let mut ordenada = ordenada;
        let o = &mut ordenada;
        std::mem::swap(&mut self.repartidas, &mut o.repartidas);
        std::mem::swap(&mut self.dudosas, &mut o.dudosas);
        std::mem::swap(&mut self.fijas, &mut o.fijas);
        std::mem::swap(&mut self.por_fijar, &mut o.por_fijar);
        std::mem::swap(&mut self.elegidas, &mut o.elegidas);
        std::mem::swap(&mut self.apartados, &mut o.apartados);
        std::mem::swap(&mut self.puestos, &mut o.puestos);
        self.dudosos = o.dudosos;
        self.de_adultos = o.de_adultos;
        self.solo_dudosos = o.solo_dudosos;
        self.en_tarjetas = o.en_tarjetas;
        self.sin_filtrar = o.sin_filtrar;
        self.mejores_nuevos = o.mejores_nuevos;
        ordenada
    }
}

/// Una búsqueda corregida.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Errata {
    /// Lo que escribió la persona.
    pub escrito: String,
    /// Lo que se está buscando, con sus tildes.
    pub corregido: String,
}

impl Busqueda {
    /// Pone lo de eD2k: cada archivo sigue en su sitio aunque cambie de nombre o de gente.
    pub fn poner_al_dia(&mut self, tanda: TandaEd2k) {
        let por_clave = |filas: Vec<Resultado>| -> HashMap<String, Resultado> {
            filas.into_iter().map(|r| (r.clave(), r)).collect()
        };
        let (mut suyos, mut otros) = (por_clave(tanda.mas), por_clave(tanda.de_otra));
        for clave in suyos.keys().chain(otros.keys()) {
            self.vetados_ed2k.remove(clave);
            self.de_kad.remove(clave);
        }
        self.vetados_ed2k.extend(tanda.vetados);
        // Con otro nombre puede ser de otra categoría: entonces cambia de lista.
        let vetados = &self.vetados_ed2k;
        let poner =
            |lista: &mut Vec<Resultado>, nuevos: &mut HashMap<_, _>, ajenos: &HashSet<_>| {
                let mut son = 0;
                lista.retain_mut(|r| {
                    if r.hit.source != SourceKind::Ed2k {
                        return true;
                    }
                    let clave = r.clave();
                    if let Some(nuevo) = nuevos.remove(&clave) {
                        *r = nuevo;
                    } else if ajenos.contains(&clave) || vetados.contains(&clave) {
                        return false;
                    }
                    son += 1;
                    true
                });
                son += nuevos.len();
                lista.extend(nuevos.drain().map(|(_, r)| r));
                son
            };
        let claves = |de: &HashMap<String, _>| de.keys().cloned().collect::<HashSet<String>>();
        let (de_suyos, de_otros) = (claves(&suyos), claves(&otros));
        let hay = poner(&mut self.brutos, &mut suyos, &de_otros)
            + poner(&mut self.de_otra, &mut otros, &de_suyos);
        // Manda otra vez los que cambian: se cuentan los que hay, no las veces que llegan.
        *self.llegadas.de(SourceKind::Ed2k) = Cuenta {
            llegaron: hay,
            ..Cuenta::default()
        };
    }

    /// Pone lo de Kad cuando va aparte: de lo que ya han dado los servidores no cambia nada, que ellos saben más.
    pub fn poner_lo_de_kad(&mut self, mut tanda: TandaEd2k) {
        let ya: HashSet<String> = self
            .brutos
            .iter()
            .chain(&self.de_otra)
            .filter(|r| r.hit.source == SourceKind::Ed2k)
            .map(Resultado::clave)
            .filter(|c| !self.de_kad.contains(c))
            .collect();
        tanda.mas.retain(|r| !ya.contains(&r.clave()));
        tanda.de_otra.retain(|r| !ya.contains(&r.clave()));
        let suyas: Vec<String> = tanda
            .mas
            .iter()
            .chain(&tanda.de_otra)
            .map(Resultado::clave)
            .collect();
        self.poner_al_dia(tanda);
        self.de_kad.extend(suyas);
    }

    /// Fuentes que siguen sin contestar.
    ///
    /// eD2k no cuenta: tarda un minuto largo y lo suyo entra aparte cuando llega.
    pub fn pendientes(&self) -> usize {
        self.fuentes
            .iter()
            .filter(|(k, r)| *k != SourceKind::Ed2k && *r == Respuesta::Esperando)
            .count()
            + usize::from(self.ampliando)
            + usize::from(self.corrigiendo)
    }

    /// Si eD2k y Kad siguen preguntando.
    pub fn ed2k_pendiente(&self) -> bool {
        self.fuentes
            .iter()
            .any(|(k, r)| *k == SourceKind::Ed2k && *r == Respuesta::Esperando)
            || self.kad == KadAparte::Preguntando
    }

    /// Fuentes que fallaron.
    pub fn fallidas(&self) -> usize {
        self.contar(|r| matches!(r, Respuesta::Fallo(_)))
    }

    /// De esas, las que solo piden esperar un poco: se les vuelve a preguntar solas y no hay nada que contarle a nadie.
    pub fn en_pausa(&self) -> usize {
        self.contar(|r| matches!(r, Respuesta::Fallo(m) if crate::consultor::pide_esperar(m)))
    }

    /// Fuentes que contestaron, aunque no tuvieran nada.
    pub fn contestadas(&self) -> usize {
        self.contar(|r| matches!(r, Respuesta::Lista(_)))
    }

    /// Fuentes a las que se ha preguntado.
    pub fn preguntadas(&self) -> usize {
        self.contar(|_| true)
    }

    /// Cada buscador de la persona cuenta por uno, y no todos juntos. La que falló y ha contestado después, al buscar más a
    /// fondo, ha contestado; y de las que solo se preguntan entonces cuentan las que contestan.
    fn contar(&self, que: impl Fn(&Respuesta) -> bool) -> usize {
        const SIN_NADA: &Respuesta = &Respuesta::Lista(0);
        let de_la_app = self
            .fuentes
            .iter()
            .filter(|(k, _)| {
                !matches!(k, SourceKind::Torznab | SourceKind::Propio) || self.buscadores.is_empty()
            })
            .map(|(k, r)| match r {
                Respuesta::Fallo(_) if self.rondas.contestaron.contains(k) => SIN_NADA,
                _ => r,
            });
        let suyos = self.buscadores.iter().map(|(_, r)| r);
        let de_mas = self
            .rondas
            .contestaron
            .iter()
            .filter(|k| !self.fuentes.iter().any(|(suya, _)| suya == *k))
            .map(|_| SIN_NADA);
        let todas = de_la_app.chain(suyos).chain(de_mas);
        todas.filter(|r| que(r)).count()
    }

    /// Lo que no ha podido decir la búsqueda, para no dar por hecho que no hay nada: «2 de 34 fuentes no
    /// han respondido.». Vacío si han contestado todas.
    pub fn lo_que_falta(&self) -> String {
        if let Some(por_que) = self.sin_nadie() {
            return por_que;
        }
        let sin_contestar = self.sin_contestar(self.fallidas());
        let apagadas = crate::fuentes_de_serie::por_si_estaba_ahi(self);
        let frases = [Some(sin_contestar).filter(|f| !f.is_empty()), apagadas];
        frases.into_iter().flatten().collect::<Vec<_>>().join(" ")
    }

    /// Lo mismo, de `cuantas`: al dar una búsqueda por acabada, la que aún no ha contestado tampoco lo ha hecho.
    pub(crate) fn sin_contestar(&self, cuantas: usize) -> String {
        let (fallidas, total) = (cuantas, self.preguntadas());
        let mut frases = Vec::new();
        let cuales = self.las_que_fallan();
        match fallidas {
            1 if !cuales.is_empty() => frases.push(tf!(
                "1 de {total} fuentes no ha respondido: {}.",
                crate::agente::de_fuentes::en_lista(&cuales)
            )),
            n if !cuales.is_empty() => frases.push(tf!(
                "{n} de {total} fuentes no han respondido: {}.",
                crate::agente::de_fuentes::en_lista(&cuales)
            )),
            0 => {}
            1 => frases.push(tf!("1 de {total} fuentes no ha respondido.")),
            n => frases.push(tf!("{n} de {total} fuentes no han respondido.")),
        }
        frases.extend(self.sin_ed2k().map(str::to_owned));
        frases.join(" ")
    }

    /// Cómo se llaman las que no han respondido, si entre ellas está alguna de las que se nombraron. Esas, delante.
    fn las_que_fallan(&self) -> Vec<String> {
        let mut fallan: Vec<SourceKind> = self
            .fuentes
            .iter()
            .filter(|(k, r)| {
                matches!(r, Respuesta::Fallo(_))
                    && !self.rondas.contestaron.contains(k)
                    && !matches!(k, SourceKind::Torznab | SourceKind::Propio)
            })
            .map(|(k, _)| *k)
            .collect();
        if !fallan.iter().any(|k| self.nombradas.contains(k)) {
            return Vec::new();
        }
        fallan.sort_by_key(|k| !self.nombradas.contains(k));
        fallan.iter().map(|k| k.label().to_owned()).collect()
    }

    /// No había a quién preguntar: por qué, y qué se puede hacer.
    pub fn sin_nadie(&self) -> Option<String> {
        if self.preguntadas() > 0 {
            return None;
        }
        let de_ed2k = |(quien, por): &(SourceKind, SinPreguntar)| {
            (*quien == SourceKind::Ed2k).then_some(*por)
        };
        let por_que = match self.sin_preguntar.iter().find_map(de_ed2k) {
            Some(SinPreguntar::PorLaVpn) => t!(
                "eD2k y Kad preguntan con tu dirección: con la VPN o el proxy que has elegido no participan."
            ),
            _ => self
                .sin_ed2k()
                .unwrap_or(t!("Ninguna de tus fuentes tiene de esto.")),
        };
        let hacer = t!("Si conoces una web que lo tenga, puedes añadirla como fuente.");
        Some(format!("{por_que} {hacer}"))
    }

    /// Si eD2k tendría que haber participado y se quedó fuera, dicho en una frase.
    pub fn sin_ed2k(&self) -> Option<&'static str> {
        self.sin_preguntar.iter().find_map(|falta| match falta {
            (SourceKind::Ed2k, SinPreguntar::Arrancando) => {
                Some(t!("eD2k aún no estaba listo y no se le ha preguntado."))
            }
            (SourceKind::Ed2k, SinPreguntar::NoArranca) => Some(t!(
                "eD2k no arranca y no se le ha preguntado: en Ajustes dice por qué."
            )),
            _ => None,
        })
    }
}

/// Criterio de orden de los resultados.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Orden {
    /// Puntuación combinada.
    #[default]
    Mejores,
    /// Más gente compartiendo.
    Compartidos,
    /// Más grandes primero.
    Tamano,
    /// Más pequeños primero: el segundo clic en «Tamaño».
    TamanoMenor,
    /// Más recientes primero.
    Recientes,
    /// Mejor calidad primero.
    Calidad,
    /// Lo de cada fuente, junto: delante la que tiene lo mejor.
    Fuente,
    /// Y las fuentes por su nombre.
    FuentePorNombre,
    /// Menos gente compartiendo.
    MenosCompartidos,
    /// Más antiguos primero.
    Antiguos,
    /// Peor calidad primero.
    PeorCalidad,
}

impl Orden {
    /// Todos.
    pub const TODOS: [Self; 11] = [
        Self::Mejores,
        Self::Compartidos,
        Self::Tamano,
        Self::TamanoMenor,
        Self::Recientes,
        Self::Calidad,
        Self::Fuente,
        Self::FuentePorNombre,
        Self::MenosCompartidos,
        Self::Antiguos,
        Self::PeorCalidad,
    ];

    /// El otro sentido de lo mismo: el segundo clic en su columna.
    pub fn al_reves(self) -> Self {
        match self {
            Self::Mejores => Self::Mejores,
            Self::Compartidos => Self::MenosCompartidos,
            Self::MenosCompartidos => Self::Compartidos,
            Self::Tamano => Self::TamanoMenor,
            Self::TamanoMenor => Self::Tamano,
            Self::Recientes => Self::Antiguos,
            Self::Antiguos => Self::Recientes,
            Self::Calidad => Self::PeorCalidad,
            Self::PeorCalidad => Self::Calidad,
            Self::Fuente => Self::FuentePorNombre,
            Self::FuentePorNombre => Self::Fuente,
        }
    }

    /// El de su columna, vaya en el sentido que vaya.
    pub fn derecho(self) -> Self {
        match self {
            Self::MenosCompartidos
            | Self::TamanoMenor
            | Self::Antiguos
            | Self::PeorCalidad
            | Self::FuentePorNombre => self.al_reves(),
            derecho => derecho,
        }
    }

    /// Con qué nombre se recuerda.
    pub fn id(self) -> &'static str {
        match self {
            Self::Mejores => "mejores",
            Self::Compartidos => "compartidos",
            Self::Tamano => "tamano",
            Self::TamanoMenor => "tamano-menor",
            Self::Recientes => "recientes",
            Self::Calidad => "calidad",
            Self::Fuente => "fuente",
            Self::FuentePorNombre => "fuente-por-nombre",
            Self::MenosCompartidos => "menos-compartidos",
            Self::Antiguos => "antiguos",
            Self::PeorCalidad => "peor-calidad",
        }
    }
}

/// Quién habla en la conversación.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rol {
    /// La persona.
    Usuario,
    /// El modelo local.
    Asistente,
    /// Algo salió mal; no se envía al modelo.
    Fallo,
}

/// Mensaje de la conversación.
#[derive(Clone, Debug, PartialEq)]
pub struct Mensaje {
    /// Quién lo dice.
    pub rol: Rol,
    /// Qué dice.
    pub texto: String,
    /// Mejores resultados de la búsqueda que lanzó este mensaje. Una vez a la vista no cambian
    /// solos: se pulsaría otra cosa de la que se estaba leyendo.
    pub resultados: Vec<Resultado>,
    /// Lo mismo por obra, tal como quedó.
    pub entera: Option<Arc<crate::entera::ObraEntera>>,
    /// Búsqueda que lanzó, mientras siga recibiendo respuestas.
    pub busqueda: Option<u64>,
    /// Acción que propone.
    pub propuesta: Option<Propuesta>,
    /// Encargo que propone o que está haciendo.
    pub encargo: Option<u64>,
    /// Enseña lo que se recuerda de la persona, para borrarlo.
    pub costumbres: bool,
    /// Ofrece los pasos para abrir los puertos a mano.
    pub guia: bool,
    /// Lo que se pedía y ya estaba en la lista: con cuál seguir, o buscar otra.
    pub en_lista: Option<EnLista>,
    /// Lo que se le recuerda al modelo en vez del texto, cuando este lleva nombres de fuera.
    pub eco: Option<Eco>,
    /// Lo que se buscó, si viene de otra sesión y ya no hay búsqueda.
    pub consulta: Option<String>,
    /// Lo que se decidió con lo que contestaron las fuentes.
    pub veredicto: Option<Box<crate::encontrar::Veredicto>>,
    /// Lo que propuso en otra sesión, contado.
    pub pasado: Option<crate::conversaciones::Pasado>,
    /// Los títulos que aconseja, ya comprobados.
    pub consejo: Option<Box<crate::consejo::Propuestas>>,
    /// Las fuentes que propone, con lo que ha dado cada una.
    pub fuentes: Option<Box<crate::fuente_nueva::Propuestas>>,
    /// La tarea de varios pasos que lleva.
    pub agente: Option<u64>,
    /// Su archivo, para poder seguirla otro día.
    pub tarea: Option<String>,
    /// Lo escrito por otros que se ha leído para contestar. Ya no se olvida en esta conversación.
    pub leido: Vec<String>,
    /// La persona pulsó una respuesta del asistente, o contestó a una suya después de que leyera algo de otros:
    /// las palabras no cuentan como escritas por ella.
    pub elegido: bool,
    /// Lo contó pudiendo apuntarse.
    pub contado: bool,
    /// Respuestas que se ofrecen a lo que pregunta.
    pub opciones: Vec<String>,
    /// Lo escribió la persona desde un móvil de casa: lo delicado que pida se acepta aquí, delante del Mac.
    pub desde_movil: bool,
    /// Dónde sale en lo suyo lo que se ha preguntado.
    pub salen: Vec<crate::recuerdos::Sale>,
    /// Lo que enseña solo se parece a lo que se buscaba: no es eso.
    pub parecidas: bool,
    /// Lo que se puede hacer con todo lo que enseña, de una vez.
    pub para_bajar: Option<crate::hallado::ParaBajar>,
    /// Lo que va detrás de cómo está lo descargado: eso lo escribe la app según va, y esto no cambia.
    pub sabido: Option<String>,
    /// Las páginas de las que sale lo que dice: cómo se llama cada una y su dirección.
    pub consultado: Vec<(String, String)>,
    /// Se están viendo.
    pub consultado_a_la_vista: bool,
    /// No es una respuesta: dice por qué tarda el modelo, o qué hay en Buscar mientras llega.
    pub tarda: bool,
}

impl Mensaje {
    /// Un mensaje sin búsqueda asociada.
    pub fn nuevo(rol: Rol, texto: impl Into<String>) -> Self {
        Self {
            rol,
            texto: texto.into(),
            resultados: Vec::new(),
            entera: None,
            busqueda: None,
            propuesta: None,
            encargo: None,
            costumbres: false,
            guia: false,
            en_lista: None,
            eco: None,
            consulta: None,
            veredicto: None,
            pasado: None,
            consejo: None,
            fuentes: None,
            agente: None,
            tarea: None,
            leido: Vec::new(),
            elegido: false,
            contado: false,
            opciones: Vec::new(),
            desde_movil: false,
            salen: Vec::new(),
            parecidas: false,
            para_bajar: None,
            sabido: None,
            consultado: Vec::new(),
            consultado_a_la_vista: false,
            tarda: false,
        }
    }
}

/// Lo que se pedía ver, abrir o instalar y ya se tiene.
#[derive(Clone, Debug, PartialEq)]
pub struct EnLista {
    /// Qué se quería hacer con ello.
    pub que: Vec<Faena>,
    /// Identificador y nombre de las que encajan, si hay que elegir entre varias.
    pub cuales: Vec<(String, String)>,
    /// Lo que se busca si no es ninguna.
    pub busqueda: SearchPlan,
}

/// Análisis de malware de una descarga terminada.
#[derive(Clone, Debug, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "hay una por descarga terminada, y casi todas son la grande"
)]
pub enum Verificacion {
    /// En marcha.
    Analizando,
    /// Terminado.
    Hecha(Resumen),
    /// No se pudo hacer.
    Fallo(String),
}

/// Lo que se sabe de una descarga de muchos archivos antes de acabar de analizarla, o si no se pudo del todo. Las que se
/// miran de una vez no lo tienen: se deciden enteras.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PorTandas {
    /// Los que ya se han mirado, y todos los que trae.
    pub mirados: usize,
    pub esperados: usize,
    /// Los que han salido limpios, por su nombre desde la carpeta de la descarga: a esos ya se puede llegar.
    pub limpios: HashSet<String>,
    /// Ha aparecido malware: no se llega a ninguno.
    pub malware: bool,
}

impl PorTandas {
    /// Suma lo que cuenta el análisis.
    pub fn sumar(&mut self, a: Avance) {
        self.mirados = a.mirados;
        self.esperados = a.esperados;
        self.malware |= a.malware;
        self.limpios.extend(a.limpios);
    }
}

/// Un alta en marcha: el motor aún no la conoce y no aparece en su lista.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Alta {
    /// Título del resultado.
    pub titulo: String,
    /// Es ya el nombre con el que se guardará.
    pub con_su_nombre: bool,
    /// Por qué falló, si falló.
    pub fallo: Option<String>,
    /// Se le pide a un servidor de Internet, no a quien lo comparte.
    pub de_la_web: bool,
    /// Qué escribir en el buscador para dar con otra copia; nada si no se sabe qué obra es.
    pub consulta: Option<String>,
    /// Para dejarlo.
    pub corte: Corte,
    /// Lo que ya había en la lista al pedirla: no es de esta alta, y cancelarla no lo quita.
    pub previas: HashSet<String>,
    /// Con qué se vuelve a pedir si la app se cierra antes de que entre.
    pub pedido: Option<crate::altas::Pedido>,
    /// De dónde sale y de quién es, para apuntarlo cuando entre.
    pub recibo: Option<undaload_engines::recibo::Recibo>,
    /// Dónde va, y qué regla de la persona lo ha decidido.
    pub decidido: crate::reglas::Decidido,
    /// El lote con el que se pidió: de él se cuenta el conjunto y no cada una.
    pub lote: Option<u64>,
    /// Cómo va la búsqueda de quien lo comparte.
    pub busca: Busca,
    /// No aparecía nadie y se ha dicho, pero se sigue buscando.
    pub sigue: bool,
    /// Las demás copias de lo mismo que daba la búsqueda de la que salió.
    pub otras: Vec<Resultado>,
    /// La que se ofrece en su lugar: tiene gente, y se ha comprobado.
    pub otra: Option<Box<Resultado>>,
}

impl Alta {
    /// Cómo se llama lo que se está pidiendo.
    pub fn nombre(&self) -> String {
        if self.con_su_nombre {
            self.titulo.clone()
        } else {
            crate::obra::titulo(&self.titulo)
        }
    }
}

/// La búsqueda de quien comparte lo que se está añadiendo: la escribe el motor y la lee la lista.
#[derive(Clone, Debug, Default)]
pub struct Busca(pub Arc<undaload_engines::busca::Busqueda>);

impl PartialEq for Busca {
    /// No es parte de lo que se pide.
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// Con qué se corta un alta en marcha.
#[derive(Clone, Debug, Default)]
pub struct Corte(pub Arc<tokio::sync::Notify>);

impl PartialEq for Corte {
    /// No es parte de lo que se enseña.
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// Fila de la pantalla Descargas.
#[derive(Clone, Debug, PartialEq)]
pub struct Fila {
    /// Infohash.
    pub id: String,
    /// Nombre original. El que se enseña es [`Self::titulo`].
    pub nombre: String,
    /// El nombre lo eligió la persona: no se toca.
    pub con_su_nombre: bool,
    /// Proyecto del que es, si se bajó de su autor.
    pub proyecto: Option<String>,
    /// Cómo se llama de verdad, si su archivo no lo dice: lo que lleva escrito una canción o un libro, o el
    /// título con el que se pidió.
    pub dice: Option<String>,
    /// De 0 a 100.
    pub progreso: f64,
    /// Estado normalizado.
    pub estado: EstadoDescarga,
    /// Bytes totales.
    pub tamano: Option<u64>,
    /// Bytes por segundo.
    pub velocidad: Option<u64>,
    /// Bytes por segundo que se comparten.
    pub subida: Option<u64>,
    /// Bytes compartidos en total.
    pub subido: Option<u64>,
    /// Gente conectada.
    pub pares: Option<u32>,
    /// Segundos restantes.
    pub restante: Option<u64>,
    /// El motor está revisando el disco: `progreso` es lo revisado, no lo descargado.
    pub comprobando: bool,
    /// Motor que la lleva.
    pub motor: EngineKind,
    /// Dónde está en disco.
    pub ruta: Option<String>,
    /// El motor responde y la tiene en su lista.
    pub viva: bool,
    /// Está entera y espera su turno para compartirse.
    pub espera_turno: bool,
}

impl Fila {
    /// Lo que ocupa ya en el disco: de una a medias, lo que lleva. Nada si no se sabe cuánto mide.
    pub fn ocupa(&self) -> Option<u64> {
        let mide = self.tamano?;
        // Mientras se revisa, el progreso es de la revisión.
        if self.comprobando || self.terminada() {
            return Some(mide);
        }
        Some((mide as f64 * (self.progreso / 100.0).clamp(0.0, 1.0)) as u64)
    }

    /// ¿Está entera? Un torrent que se dejó de compartir está en pausa, y sigue terminado.
    pub fn terminada(&self) -> bool {
        undaload_engines::engine::terminada(
            self.motor,
            self.estado,
            self.progreso,
            self.comprobando,
        )
    }

    /// Cómo se llama la obra, para enseñarla; si la persona le puso otro nombre, ese.
    pub fn titulo(&self) -> String {
        if self.con_su_nombre {
            return crate::formato::titulo(&self.nombre);
        }
        if let Some(proyecto) = &self.proyecto {
            return proyecto.clone();
        }
        if let Some(dice) = &self.dice {
            return dice.clone();
        }
        crate::obra::de_descarga(&self.id, &self.nombre, self.ruta.as_deref())
    }

    /// Su calidad y su idioma, si su nombre los dice.
    pub fn como_viene(&self) -> Vec<String> {
        if self.con_su_nombre {
            return Vec::new();
        }
        crate::obra::leer(&self.nombre, self.ruta.as_deref())
            .como_viene
            .clone()
    }

    /// Lo que cuenta el motor ahora mismo.
    fn viva(t: &Transferencia, nombre: String, con_su_nombre: bool) -> Self {
        Self {
            id: t.infohash.clone(),
            nombre,
            con_su_nombre,
            proyecto: None,
            dice: None,
            progreso: t.progreso,
            estado: t.estado,
            tamano: t.tamano,
            velocidad: t.velocidad,
            subida: t.subida,
            subido: t.subido,
            pares: t.pares,
            // Cuando no queda ni un segundo no hay nada que anunciar.
            restante: t.restante.filter(|r| *r > 0),
            comprobando: t.comprobando,
            motor: t.motor,
            ruta: t.ruta.as_ref().map(|r| r.to_string_lossy().into_owned()),
            viva: true,
            espera_turno: false,
        }
    }

    /// Lo que recuerda la app de una que ya no está en el motor.
    pub(crate) fn guardada(d: &Descarga, nombre: String, con_su_nombre: bool) -> Self {
        Self {
            id: d.infohash.clone(),
            nombre,
            con_su_nombre,
            proyecto: None,
            dice: None,
            progreso: d.progreso,
            estado: d.estado,
            tamano: d.tamano,
            velocidad: None,
            subida: None,
            subido: None,
            pares: None,
            restante: None,
            comprobando: false,
            motor: d.motor,
            ruta: d.ruta.clone(),
            viva: false,
            espera_turno: false,
        }
    }
}

/// Algo que va de un sitio a otro y mientras tanto se pinta de otra manera. Lo empieza la vista, al ver
/// que ha cambiado, y lo acaba `poll` con el reloj de Rune, que es el de los fotogramas.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Paso {
    /// En su sitio.
    #[default]
    Quieto,
    /// Acaba de salir.
    Sale,
    /// De camino, hasta esa hora.
    Hasta(f64),
}

impl Paso {
    /// Lo que se da para llegar: más que cualquiera de los muelles que lo llevan.
    const DURA: f64 = 0.7;

    /// ¿Va de camino?
    pub fn en_curso(self) -> bool {
        self != Self::Quieto
    }

    /// Devuelve si acaba de llegar.
    fn avanzar(&mut self, ahora: f64) -> bool {
        match *self {
            Self::Quieto => false,
            Self::Sale => {
                *self = Self::Hasta(ahora + Self::DURA);
                false
            }
            Self::Hasta(hora) if ahora < hora => false,
            Self::Hasta(_) => {
                *self = Self::Quieto;
                true
            }
        }
    }
}

/// En qué parte de la lista va una descarga.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grupo {
    /// Baja o espera su turno.
    EnMarcha,
    /// En pausa, con un fallo o esperando a su motor.
    Paradas,
    /// Terminada.
    Terminadas,
}

impl Grupo {
    /// En el orden en que se enseñan.
    pub const TODOS: [Self; 3] = [Self::EnMarcha, Self::Paradas, Self::Terminadas];

    /// El de una descarga.
    pub fn de(f: &Fila) -> Self {
        match f.estado {
            _ if f.terminada() => Self::Terminadas,
            EstadoDescarga::Descargando | EstadoDescarga::EnCola if f.viva => Self::EnMarcha,
            _ => Self::Paradas,
        }
    }

    /// Cómo se llama.
    pub fn nombre(self) -> &'static str {
        match self {
            Self::EnMarcha => t!("En marcha"),
            Self::Paradas => t!("Paradas"),
            Self::Terminadas => t!("Terminadas"),
        }
    }
}

/// Apartado de la ficha de una descarga que empieza cerrado.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Plegado {
    /// Lo que se puede cambiar de esta en particular.
    Torrent,
    /// Tamaño, motor, gente conectada y rastreadores.
    Datos,
    /// Del reproductor: lo que solo hace falta con un vídeo antiguo.
    DeAntes,
}

impl Plegado {
    /// Título visible.
    pub fn titulo(self) -> &'static str {
        match self {
            Self::Torrent => t!("Más de esta descarga"),
            Self::Datos => t!("Datos técnicos"),
            Self::DeAntes => t!("Para vídeos antiguos"),
        }
    }

    /// Clave de su título.
    pub fn clave(self) -> &'static str {
        match self {
            Self::Torrent => "plegar-torrent",
            Self::Datos => "plegar-datos",
            Self::DeAntes => "plegar-de-antes",
        }
    }
}

/// Algo que se ha pedido copiar y ha llegado de otro hilo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Copia {
    Recibo(String),
    /// De qué descarga es y el enlace para compartirla.
    Enlace(String, String),
}

/// Tono de un aviso.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tono {
    /// Salió bien.
    Bien,
    /// Conviene saberlo, y no ha fallado nada: ni suena ni se queda por leer.
    Ojo,
    /// Salió mal, y con qué.
    Mal(crate::errores::Sujeto),
}

impl Tono {
    /// ¿Cuenta algo que ha salido mal?
    pub fn malo(&self) -> bool {
        matches!(self, Self::Mal(_))
    }
}

/// Cómo están las conexiones entrantes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Puertos {
    /// Llegan.
    pub bien: bool,
    /// Explicación completa.
    pub texto: String,
    /// Qué poner en el router, si hacerlo a mano sirve de algo.
    pub guia: Option<GuiaPuertos>,
    /// Por qué macOS no deja entrar conexiones a eD2k, si es el caso.
    pub falta_permiso: Option<undaload_engines::puertos::Permiso>,
    /// Si la ID de eD2k es alta; `None` si no se ha podido preguntar.
    pub id_alta: Option<bool>,
    /// Este Mac ya no tiene la dirección para la que se abrieron.
    pub mudanza: Option<Mudanza>,
    /// No son los puertos: la red deja pasar la web y no el P2P.
    pub filtrada: bool,
    /// macOS corta todo lo que entra: hasta que se quite, nada más importa.
    pub cortafuegos: bool,
    /// Lo que hay más allá del router y no se arregla en él.
    pub delante: Option<Delante>,
    /// Torrents y eD2k, cada uno por su lado.
    pub partes: Partes,
}

impl Puertos {
    /// A los torrents, que escuchan en `escucha`, les ha llegado alguien desde fuera: su puerto está abierto.
    pub fn entra_gente(&mut self, escucha: Option<u16>) {
        if self.delante != Some(Delante::PorOtroLado) {
            self.partes.torrents = Llegan::Si;
            self.partes.ocupado = self.partes.ocupado.filter(|p| Some(*p) != escucha);
        }
    }
}

/// Si desde fuera se llega a algo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Llegan {
    Si,
    No,
    /// Nadie lo ha podido comprobar.
    #[default]
    NoConsta,
}

/// Cómo está cada parte: con una abierta y la otra no, «completa» y «limitada» serían mentira.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Partes {
    pub torrents: Llegan,
    /// `None`: apagado, o no se le ha preguntado.
    pub ed2k: Option<Llegan>,
    /// En el router este puerto ya es de otro: aquí hay que usar otro.
    pub ocupado: Option<u16>,
}

/// Por qué no se llega aunque el router de casa abra.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delante {
    /// Hay otro router, el del operador.
    OtroRouter,
    /// El operador comparte la dirección entre varios clientes.
    IpCompartida,
    /// No se encuentra ninguno: puede que no haya red.
    SinRouter,
    /// Los torrents van por una VPN o un proxy.
    PorOtroLado,
    /// macOS no deja a Undaload usar la red local.
    SinPermiso,
}

/// Lo que hay que poner en el router cuando no se deja configurar solo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuiaPuertos {
    /// Dirección del router.
    pub router: Option<std::net::IpAddr>,
    /// Dirección de este Mac en la red de casa.
    pub mac: Option<std::net::IpAddr>,
    /// Una regla por puerto.
    pub reglas: Vec<ReglaPuerto>,
    /// Lo que hay que poner en el router para que no cambie.
    pub reserva: Option<Reserva>,
}

/// Una redirección: el mismo número por fuera y por dentro.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReglaPuerto {
    /// Número.
    pub puerto: u16,
    /// TCP o UDP.
    pub protocolo: undaload_engines::puertos::Protocolo,
    /// Para qué sirve.
    pub para: &'static str,
}

impl GuiaPuertos {
    /// La dirección que hay que devolverle a este Mac, si las reglas ya están y apuntan a ella.
    pub fn por_recuperar(&self) -> Option<&Reserva> {
        self.reserva
            .as_ref()
            .filter(|r| self.mac.is_some_and(|mac| mac != r.ip))
    }

    /// Lo que hay que poner, en una frase, para pegarlo donde haga falta.
    pub fn resumen(&self) -> String {
        let reserva = self.reserva.as_ref().map(|r| {
            tf!(
                "Reservar la dirección {} para el equipo {}",
                r.ip,
                r.tarjeta
            )
        });
        if self.por_recuperar().is_some() {
            return reserva.unwrap_or_default();
        }
        let reglas = self
            .reglas
            .iter()
            .map(|r| format!("{} {}", r.puerto, r.protocolo.nombre()))
            .collect::<Vec<_>>()
            .join(", ");
        let mac = self
            .mac
            .map_or_else(|| t!("este Mac").to_owned(), |ip| ip.to_string());
        let reserva = reserva.map_or_else(String::new, |r| format!(". {r}"));
        tf!("Redirigir a {mac}, con el mismo puerto fuera y dentro: {reglas}{reserva}")
    }
}

/// Lo que se hace con algo que no se ha podido dar por bueno, si se insiste.
#[derive(Clone, Debug, PartialEq)]
pub enum Luego {
    /// Enseñarlo en el Finder.
    Finder,
    /// Verlo o escucharlo, aquí o en la tele.
    Ver {
        indice: usize,
        ruta: std::path::PathBuf,
        archivos: Vec<undaload_engines::detalle::Archivo>,
        en_tele: bool,
    },
}

/// Un diálogo abierto.
#[expect(
    clippy::large_enum_variant,
    reason = "solo existe uno a la vez, dentro del estado"
)]
#[derive(Clone, Debug)]
pub enum Dialogo {
    /// Un juego de Windows, de lo bajado a jugar.
    DeWindows {
        /// Con qué clave se guarda.
        id: String,
    },
    /// Entrar en itch.io, o elegir qué se guarda de lo comprado.
    Compras(crate::compras::Cuadro),
    /// Lo que trae ahora un canal.
    LoDelCanal {
        /// Cuál.
        id: String,
        /// Por dónde va la lectura.
        paso: crate::canales::dentro::Paso,
    },
    /// Una extensión, antes de ponerla o de cambiarla.
    Extension(Box<crate::mis_extensiones::Cuadro>),
    /// La hoja de un panel hecho por la persona: cuál.
    PanelDeExtension(String),
    /// Lo bajado y lo compartido desde el primer día; los meses, cuando se han sumado.
    Totales(Option<Vec<Punto>>),
    /// Lo que se dice de un archivo a quien lo busque en eD2k.
    Comentario {
        /// Cuál.
        id: String,
        /// Lo escrito.
        texto: TextEdit,
    },
    /// Corregir algo que Undine recuerda.
    Apunte {
        /// Cuál.
        id: i64,
        /// De qué va.
        tema: String,
        /// Lo escrito.
        texto: TextEdit,
    },
    /// Varios archivos que se van a compartir: antes, a una carpeta.
    Juntar {
        /// Cuáles.
        archivos: Vec<PathBuf>,
        /// Cómo se llamará la carpeta.
        nombre: TextEdit,
        /// Se está haciendo.
        haciendo: bool,
        /// Por qué no se ha podido.
        fallo: Option<String>,
    },
    /// Un límite de velocidad escrito a mano.
    Velocidad {
        /// Cuál.
        cual: crate::velocidad::Cual,
        /// Lo escrito.
        texto: TextEdit,
    },
    /// Lo nuevo de esta versión.
    Estreno,
    /// Lo que queda por hacer en un navegador para usar la extensión.
    Navegador { id: &'static str },
    /// Pegar un enlace.
    Anadir {
        /// Lo escrito.
        texto: TextEdit,
        /// Dónde guardarlo; sin elegir, en la carpeta de Undaload.
        carpeta: Option<std::path::PathBuf>,
    },
    /// Lo que se pide para esta noche no llega: qué se hace.
    Noche(Box<crate::noche::Duda>),
    /// Una regla propia, antes de guardarla.
    Regla(Box<crate::reglas::Borrador>),
    /// Por qué proxy se sale.
    Proxy(Box<crate::proxy::Cuadro>),
    /// Añadir una web en la que buscar.
    Web(Box<crate::webs::Cuadro>),
    /// Añadir un indexador propio.
    Indexador {
        /// Dirección.
        base: TextEdit,
        /// Clave.
        clave: TextEdit,
        /// Se está comprobando.
        probando: bool,
        /// Por qué no sirvió.
        fallo: Option<String>,
    },
    /// A quién seguir.
    Seguir {
        /// El nombre escrito.
        texto: TextEdit,
        /// En qué está.
        paso: crate::personas::Paso,
        /// Se pidió hablando: siempre se pregunta, y se ofrece también como serie.
        desde_el_chat: bool,
    },
    /// Añadir un canal RSS.
    Canal {
        /// Dirección.
        url: TextEdit,
        /// Palabras que tienen que estar.
        contiene: TextEdit,
        /// Palabras que no pueden estar.
        excluye: TextEdit,
        /// Descargar lo nuevo.
        bajar: bool,
        /// Qué se sabe de él.
        prueba: PruebaCanal,
        /// El de una copia que se está terminando.
        pendiente: Option<String>,
        /// El que se está cambiando, y su dirección de antes.
        suyo: Option<(String, String)>,
    },
    /// Conectar una cuenta.
    Cuenta {
        /// De qué sitio.
        sitio: undaload_sources::cuentas::Sitio,
        /// La clave pegada.
        clave: TextEdit,
        /// Se está preguntando de quién es.
        comprobando: bool,
        /// Por qué no sirvió.
        fallo: Option<String>,
    },
    /// El usuario y la contraseña que pide el servidor de una descarga.
    Acceso {
        /// Descarga.
        id: String,
        /// Nombre visible.
        nombre: String,
        /// Quién los pide.
        puerta: undaload_engines::directa::Puerta,
        /// Lo escrito.
        usuario: TextEdit,
        clave: TextEdit,
        /// Guardarlos en el Llavero.
        recordar: bool,
        /// Se están probando.
        probando: bool,
        /// Por qué no sirvieron.
        fallo: Option<String>,
    },
    /// La contraseña de un comprimido.
    ClaveDeComprimido {
        /// Descarga.
        id: String,
        /// Nombre visible.
        nombre: String,
        /// Lo escrito.
        clave: TextEdit,
        /// Guardarla en el Llavero para lo demás de la misma fuente.
        recordar: bool,
        /// Se está probando.
        probando: bool,
        /// Por qué no sirvió.
        fallo: Option<String>,
    },
    /// Qué es un archivo y qué se puede hacer con él.
    QueEs(crate::que_es::Asunto),
    /// Uno suelto está dañado: qué se hace.
    Danado {
        ruta: std::path::PathBuf,
        /// Cómo se dice.
        cual: String,
    },
    /// Hacer un comprimido.
    Comprimir(crate::comprimidos::Pedido),
    /// Añadir al asistente un servidor de herramientas.
    ServidorMcp(Box<crate::agente::mcp::Formulario>),
    /// Guardar, cambiar o ver una clave de las que usa el asistente.
    Clave(Box<crate::claves::Cuadro>),
    /// Entrar con la cuenta de la persona en una web de vídeos.
    CuentaWeb {
        /// La página que la pide.
        url: String,
        /// Cómo se llama la web.
        web: String,
        /// La ventana, mientras está abierta.
        ventana: Option<crate::cuentas_web::Ventana>,
        /// Por qué no ha salido bien.
        fallo: Option<String>,
    },
    /// Poner o cambiar la lista de bloqueo.
    ListaBloqueo {
        /// Dirección.
        direccion: TextEdit,
        /// Se está bajando y leyendo.
        leyendo: bool,
        /// Por qué no sirvió.
        fallo: Option<String>,
    },
    /// Los de llegar a todo desde el Mac.
    Llegar(crate::llegar::Cuadro),
    /// Compartir algo de este Mac.
    Compartir(Reparto),
    /// Los de las carpetas que se comparten.
    Carpetas(crate::carpetas::Cuadro),
    /// Los de los aparatos de casa y el móvil.
    Casa(crate::casa::Cuadro),
    /// La paleta de órdenes.
    Ordenes {
        /// Lo escrito.
        texto: TextEdit,
        /// Lo elegido con las flechas.
        elegida: crate::llegar::buscar::Elegida,
    },
    /// Instalar un programa descargado.
    Instalar {
        /// Descarga.
        id: String,
        /// Nombre visible.
        nombre: String,
        /// En qué punto está.
        paso: Instalacion,
    },
    /// Lo que ha apartado el análisis.
    Cuarentena {
        /// El que se quiere devolver a su sitio: antes se pregunta.
        devolver: Option<Apartado>,
    },
    /// Quitar un programa que instaló la app o un juego que preparó.
    Desinstalar {
        /// Cuál.
        que: crate::desinstalar::Quitable,
        /// Lo suyo que también se lleva.
        elegidos: std::collections::BTreeSet<PathBuf>,
        /// De uno de Windows, si se guardan aparte sus partidas.
        con_datos: bool,
        /// En qué punto está.
        paso: crate::desinstalar::Paso,
    },
    /// Desinstalar la propia app.
    Despedida {
        /// Llevarse también lo que ha bajado la persona.
        con_lo_bajado: bool,
        /// En qué punto está.
        paso: crate::despedida::Paso,
    },
    /// Rastreadores nuevos para un torrent.
    Rastreadores {
        /// Descarga.
        id: String,
        /// Direcciones escritas o pegadas.
        texto: TextEdit,
        /// Por qué no sirven.
        fallo: Option<String>,
    },
    /// Otro enlace para una descarga directa.
    OtroEnlace {
        /// Descarga.
        id: String,
        /// Nombre visible.
        nombre: String,
        /// Lo escrito.
        texto: TextEdit,
        /// En qué punto está.
        paso: crate::relevo::Paso,
    },
    /// Traer los torrents de otros programas.
    Traer(Traida),
    /// La red eD2k: conexión y servidores.
    Ed2k {
        /// Dirección escrita para añadir un servidor.
        direccion: TextEdit,
        /// Lo último que se sabe; `None` mientras se pregunta.
        red: Option<Result<undaload_engines::amule::RedEd2k, String>>,
        /// Hay una orden en marcha.
        ocupado: bool,
    },
    /// Los pasos para abrir los puertos a mano.
    Puertos {
        /// Ya se ha comprobado alguna vez desde aquí.
        comprobado: bool,
    },
    /// Las licencias de lo ajeno. La lista se lee al abrirlo y se suelta al cerrarlo.
    Licencias {
        /// Lo que va dentro de la app.
        fichas: std::rc::Rc<Vec<crate::licencias::Ficha>>,
        /// Lo escrito para filtrar.
        filtro: TextEdit,
        /// Posición de la que se está leyendo.
        abierta: Option<usize>,
    },
    /// La calidad y la memoria del asistente.
    Asistente {
        /// Lo que puede este Mac; `None` mientras se mira.
        panorama: Option<crate::modelo::Panorama>,
        /// Se enseñan todas las calidades, con sus cifras.
        todo: bool,
        /// Calidad que se ha pedido borrar y falta confirmar.
        borrar: Option<undaload_brain::eleccion::Calidad>,
    },
    /// Tres propuestas de lo que ya se tiene.
    Hoy(crate::hoy::Hoy),
    /// Lo que ha salido mal y estaba por leer.
    Errores(Vec<crate::errores::PorLeer>),
    /// Contar el primero de los percances con los datos.
    Percance,
    /// Si se tira la copia de seguridad de los datos.
    LoGuardado,
    /// Llegar a un archivo que no se ha podido dar por bueno.
    SinGarantias {
        /// Infohash.
        id: String,
        /// Nombre visible.
        nombre: String,
        /// Repetir el análisis puede cambiar algo.
        repetir: bool,
        /// Lo que se había pedido.
        luego: Luego,
    },
    /// Cómo se usa la app, con sus atajos.
    Ayuda,
    /// El nombre y la versión de la app.
    AcercaDe,
    /// Lo que no cabe: hacer sitio u otra carpeta.
    NoCabe {
        titulo: String,
        tamano: u64,
        libre: u64,
        pendiente: crate::sitio::Pendiente,
    },
    /// Se cambia la carpeta de descargas y en la de ahora hay cosas.
    Mudar {
        nueva: std::path::PathBuf,
        cuantas: usize,
        ocupan: u64,
        /// Lo que queda en la nueva, si no caben.
        no_caben: Option<u64>,
    },
    /// Se ha llevado todo menos esto, con el nombre y por qué.
    Mudado {
        movidas: usize,
        total: usize,
        quedan: Vec<(String, String)>,
    },
    /// Cómo está la conexión, por qué y cómo se arregla.
    Conexion,
    /// Se ha pulsado ⌘Q con algo en marcha: si se deja acabar.
    Salir,
    /// Guardar una copia para otro Mac.
    GuardarCopia {
        /// Si van los torrents que llevan la clave de la persona en su rastreador.
        con_privados: bool,
        /// Si van los torrents de adultos, con su nombre y su carpeta.
        con_adultos: bool,
        /// Si van las conversaciones con el asistente.
        con_conversaciones: bool,
    },
    /// Lo que había antes de traer cada copia, y las que se han elegido para quitarlas.
    CopiasDeAntes(std::collections::BTreeSet<PathBuf>),
    /// Lo que trae una copia, antes de traerlo.
    TraerCopia(Box<crate::copia::Traer>),
    /// Cambiar cómo se llama lo de dentro de una descarga.
    Nombres {
        /// Infohash.
        id: String,
        /// Cada nombre en su campo.
        arbol: crate::nombres::Arbol,
        /// Por qué no se puede aplicar lo escrito.
        fallo: Option<String>,
    },
    /// Confirmar que un solo archivo de un torrent va a la Papelera.
    QuitarArchivo {
        /// Infohash.
        id: String,
        /// Cuál de sus archivos.
        indice: usize,
        /// Su nombre dentro del torrent.
        nombre: String,
        /// Bytes que se recuperan.
        libera: u64,
        /// Bytes bajados que se quedan, porque otros archivos los necesitan.
        queda: u64,
    },
    /// Uno de los de la Biblioteca.
    Biblioteca(crate::biblioteca::acciones::Cuadro),
    /// Confirmar que se quita una descarga.
    Quitar {
        /// Infohash.
        id: String,
        /// Nombre visible.
        nombre: String,
        /// El motor borra lo descargado.
        borra: bool,
        /// Es de la persona, que lo comparte: sus archivos se quedan donde están.
        propia: bool,
        /// Cuántos trozos de lo mismo se van con ella, contándola.
        trozos: usize,
    },
    /// En un minuto el Mac se duerme o se apaga.
    PorApagar,
    /// Confirmar que se deja la VPN elegida por cualquier conexión.
    SinVpn(crate::la_vpn::SeVe),
    /// Confirmar que se quitan varias descargas.
    QuitarVarias {
        /// Cuáles.
        ids: Vec<String>,
        /// Lo que ocupan enteras, como en la barra de elegidas.
        bytes: u64,
        /// Cuántas son de la persona: esas se quedan donde están.
        propias: usize,
        /// A cuántas les borra su motor lo que llevan.
        se_borran: usize,
        /// Si es una sola, cómo se llama.
        la_que_se_borra: Option<String>,
        /// De qué no quedaría ninguna copia al mandarlas a la Papelera.
        sin_copia: Option<String>,
    },
}

/// Lo que se sabe del canal que se está añadiendo.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum PruebaCanal {
    /// Nada todavía.
    #[default]
    Nada,
    /// Leyéndolo.
    Leyendo,
    /// Leído.
    Leido {
        /// Dirección que se leyó: si se cambia, hay que volver a mirar.
        url: String,
        /// Nombre del canal.
        nombre: String,
        /// Títulos que trae hoy.
        titulos: Vec<String>,
    },
    /// No se pudo leer, y por qué.
    Fallo(String),
}

/// Cómo se hace el torrent de lo que se comparte. Sin tocarlo, como siempre.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComoSeHace {
    pub desplegado: bool,
    pub formato: undaload_engines::compartir::Formato,
    /// Lo que mide cada pieza; nada para que lo diga su tamaño.
    pub pieza: Option<u32>,
    /// Webs donde también está.
    pub webs: TextEdit,
}

/// En qué punto está lo que se va a compartir.
#[derive(Clone, Debug, PartialEq)]
pub enum Reparto {
    /// Elegido; falta confirmar.
    Elegido {
        /// Archivo o carpeta.
        ruta: PathBuf,
        /// Publicarlo también en eD2k y Kad; `None` si no está en marcha.
        en_ed2k: Option<bool>,
        /// Solo para quien tenga su `.torrent`, con el rastreador que lo junta.
        privado: Option<Box<TextEdit>>,
        como: Box<ComoSeHace>,
    },
    /// Calculando el torrent.
    Preparando {
        /// Nombre visible.
        nombre: String,
    },
    /// Compartiéndose.
    Hecho {
        /// Nombre visible.
        nombre: String,
        /// Enlace para enviar.
        magnet: String,
        /// Está también en eD2k y Kad.
        en_ed2k: bool,
        /// Su enlace ahí. Una carpeta no tiene.
        ed2k: Option<String>,
        /// Por qué no se publicó en eD2k, si no se pudo.
        aviso: Option<String>,
        /// Es privado, y este es su identificador: se da con su `.torrent`, no con un enlace.
        privado: Option<String>,
    },
    /// No se pudo, y por qué.
    Fallo(String),
}

/// Una acción que propone el asistente, a la espera de que la persona la confirme.
#[derive(Clone, Debug, PartialEq)]
pub struct Propuesta {
    /// Qué hará.
    pub accion: Accion,
    /// Descarga sobre la que actúa, si es una sola: su infohash y su nombre, fijados al proponerla.
    pub sobre: Option<(String, String)>,
    /// El enlace que escribió la persona para esa descarga, fijado al proponerla.
    pub enlace: Option<String>,
    /// Qué ha pasado con ella.
    pub estado: EstadoPropuesta,
}

/// Recorrido de una propuesta.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EstadoPropuesta {
    /// Espera respuesta.
    #[default]
    Pendiente,
    /// En marcha o hecha.
    Aceptada,
    /// Aceptada, pero no se pudo hacer.
    Fallida,
    /// Rechazada.
    Descartada,
}

/// Las copias del primer resultado, que salen abiertas sin pedirlo.
#[derive(Debug, Default)]
pub(crate) struct Primera {
    /// La obra que se abrió sola.
    clave: Option<String>,
    /// Con muchas salen las mejores y se han pedido las demás.
    todas: bool,
    /// Las líneas de copias que había al ponerse a mirar la lista: las que lleguen después esperan, que empujarían lo de
    /// debajo.
    quietas: Option<HashSet<String>>,
}

/// Todo el estado de la ventana.
pub struct State {
    /// Sección visible.
    pub pantalla: Pantalla,
    /// Tema elegido.
    pub tema: Tema,
    /// Identidad y transparencia elegidas, y el paso de una a otra.
    pub apariencia: crate::apariencia::Apariencia,
    /// Los temas que ha hecho o le han pasado.
    pub mis_temas: crate::mis_temas::MisTemas,
    /// Las extensiones que ha hecho o le han pasado.
    pub mis_extensiones: crate::mis_extensiones::MisExtensiones,
    /// Detrás de la ventana no se pinta nada: el escritorio lo pone quien hace la captura.
    pub sin_fondo: bool,
    /// Lo demás que la persona ha elegido.
    pub preferencias: Preferencias,
    /// Las fuentes que acaba de quitar, por si las quiere otra vez.
    pub fuentes_quitadas: Vec<(u64, crate::webs::Quitada)>,
    /// Buscar más webs a fondo: los temas, por dónde va y lo que ha encontrado.
    pub mas_webs: crate::mas_webs::MasWebs,
    /// Quien espera en la conversación a que se pruebe o se arregle alguna.
    pub(crate) esperan_fuentes: crate::agente::Esperan,
    /// Lo que se ve y se pide desde fuera de la ventana.
    pub fuera: crate::fuera::Fuera,
    /// Movimiento de la marea.
    pub oceano: Oceano,
    pub(crate) rendija: crate::rendija::Rendija,
    pub(crate) vueltas: crate::vueltas::Vueltas,
    /// Ha cambiado algo mientras otra ventana la tapaba: se pinta al destaparla.
    pub(crate) por_pintar: bool,
    /// El que sale del mar muy de vez en cuando.
    pub delfin: crate::delfin::Delfin,
    /// La ola gigante que se lleva lo que se borra de golpe.
    pub tsunami: crate::tsunami::Tsunami,
    /// Los días grandes.
    pub celebra: crate::celebra::Celebra,
    /// Undine cuando ayuda a encontrar.
    pub encuentro: crate::vista::undine::gesto::Encuentro,
    /// Lo que se está quitando ahora mismo.
    pub yendose: crate::yendose::Yendose,
    /// La ola del icono, donde se vea.
    pub ola: crate::vista::ola::OlaViva,
    /// La de las pantallas vacías, aparte.
    pub ola_vacia: crate::vista::ola::OlaViva,
    /// El espíritu del agua que da cara al asistente.
    pub undine: crate::vista::undine::Undine,
    /// La ola que recorre la portada que se señala.
    pub portadas: crate::vista::portadas::Recorrido,
    /// Y la que recorre el icono grande que se señala.
    pub tramas: crate::vista::portadas::Recorrido,
    /// La flecha de Descargas, que cae cuando empieza una.
    pub caida: crate::vista::trama::Caida,
    /// El buscador se está viendo; lo fija la vista y decide si el haz se mueve.
    pub con_buscador: Cell<bool>,
    /// El campo de buscar de lo que se ve, si lo hay; lo fija la vista y a él va ⌘F.
    pub(crate) campo_de_aqui: Cell<crate::vista::campo::DeAqui>,
    /// La ficha de al lado, al abrirse y al cerrarse.
    pub recogida: crate::vista::Recogida,
    /// La sección en la que se abrió la ficha de [`Self::abierto`].
    pub ficha_de: Pantalla,
    /// Se abrió desde una sección que no la enseña: al cerrarla se vuelve a ella.
    pub ficha_de_fuera: bool,
    /// Ordenando por fuente, el apartado de la fila en la que se abrió: lo mismo puede estar en varios.
    pub ficha_en: Option<SourceKind>,
    /// Lo que tenía el teclado al abrirla, por su camino: al cerrarla vuelve ahí.
    pub ficha_desde: Option<String>,
    /// Haz del buscador y onda de confirmación.
    pub brillos: Brillos,
    /// Lo que se oye: los sonidos y la voz de Undine.
    pub sonidos: crate::sonidos::Sonidos,
    /// Lo que se celebra, una vez y sin estorbar.
    pub momentos: crate::momentos::Momentos,
    /// Arranques fallidos de eD2k en esta sesión.
    pub fallos_ed2k: u8,
    /// El menú de la app ya está en español.
    pub menu_traducido: Cell<bool>,
    /// Número que enseña ahora el icono del Dock.
    pub dock: crate::dock::Dock,
    /// Undaload en la barra de menús.
    pub bandeja: crate::bandeja::Bandeja,
    /// Lo pedido con una descarga terminada, a falta de entregárselo al sistema.
    pub entregas: Vec<crate::entregar::Entrega>,
    /// Lo que se va diciendo de las descargas a quien no ve la pantalla.
    pub voz: crate::voz::Voz,
    /// Bytes libres y totales del disco de las descargas.
    pub disco: Option<(u64, u64)>,
    /// Lateral.
    pub lateral: PaneState,
    /// Recogido, se ha asomado al llevar el puntero al borde.
    pub asomado: bool,
    /// Hasta qué segundo lleva algo la hoja que se asoma: mientras se esconde no se vacía.
    pub asomo_puesto: Option<f64>,
    /// El puntero ha salido de él con un menú abierto: cuándo se esconde. Hasta que se cierre el menú, nunca.
    pub asomo_sale: Option<f64>,
    /// Anchura de la ficha que acompaña a la lista, en puntos.
    pub ancho_detalle: f32,
    /// Dónde está la ventana, para volver allí.
    pub ventana: Option<crate::disposicion::Ventana>,
    /// Se ha movido o redimensionado y falta guardarlo.
    pub ventana_nueva: bool,
    /// Segundo del reloj de la app en que se guarda lo que ha cambiado de la disposición.
    pub por_guardar: Option<f64>,
    /// Si la app se abre al iniciar sesión, según el sistema; se mira al entrar en Ajustes.
    pub al_iniciar: Option<rune::LoginItemStatus>,
    /// Cuántas veces se ha preguntado o cambiado: lo que conteste una pregunta anterior ya no vale.
    pub(crate) al_iniciar_vez: u32,
    /// A cuánto bajan como mucho entre todas en modo tranquilo.
    pub tope_tranquilo: Option<std::num::NonZeroU32>,
    /// Lo que macOS dice del permiso para avisar; `None` si aún no ha contestado o no lo ofrece.
    pub permiso_avisos: Option<rune_notify::Permission>,
    /// Lo que un lector de pantalla tiene que oír en cuanto se pinte.
    pub anuncios: Vec<String>,

    /// Texto del buscador.
    pub consulta: TextEdit,
    /// Lo escrito es una web, y qué se propone hacer con ella.
    pub web_escrita: crate::web_escrita::WebEscrita,
    /// Lo que se sugiere al escribir en el buscador.
    pub sugerencias: crate::sugerencias::Sugerencias,
    /// Campo que debe tener el cursor en cuanto se vea: escribir es lo primero que se hace.
    pub foco: Option<&'static str>,
    /// Última categoría que se dejó a la vista en la fila deslizable.
    pub categoria_mostrada: Option<Category>,
    /// Categoría elegida; `None` es todo.
    pub categoria: Option<Category>,
    /// Dónde se buscan los programas.
    pub origen: Origen,
    /// Qué clase de material se quiere ver en «Recursos»; `None` es todo.
    pub recurso: Option<Recurso>,
    /// Qué se puede filtrar en la lista, y cuántos hay de cada cosa.
    pub facetas: Facetas,
    /// La hoja de filtros que está abierta.
    pub filtrando: Option<Filtrando>,
    /// Con qué se han comparado los programas de la lista.
    pub aqui: Arc<crate::aqui::Criterio>,
    /// La única que se recomienda de ella, y por qué.
    pub recomendada: Option<crate::agrupar::Recomendada>,
    /// En la búsqueda hay de los que constan en español y de los que no.
    pub mezcla_idiomas: bool,
    /// Lo que hay que dejar en el portapapeles en cuanto se pueda.
    pub por_copiar: Option<Copia>,
    /// Última versión de cada proyecto mirado, por clave.
    pub versiones: HashMap<String, Consulta>,
    /// Qué trae cada paquete ya bajado y qué hay puesto en Aplicaciones.
    pub programas: crate::programas::visto::Programas,
    /// Descarga que corresponde a cada resultado bajado, por clave.
    pub bajados: HashMap<String, String>,
    /// Programas que ha puesto la app en Aplicaciones.
    pub instaladas: Vec<undaload_engines::store::Instalada>,
    /// Descargas que se propondrá instalar al salir limpias.
    pub por_instalar: BTreeSet<String>,
    /// Lo que se acaba de añadir y aún no se ha visto en la lista.
    pub recien_pedidas: HashSet<String>,
    /// Terminadas que se están analizando por primera vez.
    pub sin_mirar: HashSet<String>,
    /// Lo que se está descomprimiendo y lo que no se ha podido abrir.
    pub comprimidos: crate::comprimidos::Comprimidos,
    /// Juegos que se ha pedido jugar, por su clave.
    pub jugadas: HashMap<String, crate::jugar::Jugada>,
    /// Los que ya tienen sus datos preparados, por su clave.
    pub juegos_listos: HashSet<String>,
    /// De lo que se ha mirado, en qué carpeta hay un juego de la persona que abre `ScummVM`; nada si no hay ninguno.
    pub juegos_en_carpeta: HashMap<String, Option<PathBuf>>,
    /// Lo de Windows que se está preparando o está abierto.
    pub de_windows: crate::de_windows::DeWindows,
    /// Los juegos que se están ejecutando ahora mismo, por su clave de tiempo jugado.
    pub jugando_ahora: HashMap<String, std::time::Instant>,
    /// Lo que se enseña en Juegos antes de buscar.
    pub escaparate: crate::juegos::Escaparate,
    /// Búsqueda del asistente y lo que se hará con el primer resultado.
    pub busca_para: Option<(u64, Vec<Faena>)>,
    /// Lo que el asistente propone o está haciendo en varios pasos.
    pub encargos: Vec<crate::encargo::Encargo>,
    /// Número del último, para no repetir ninguno.
    pub ultimo_encargo: u64,
    /// Orden de los resultados.
    pub orden: Orden,
    /// Búsqueda en curso o última; `None` si aún no se ha buscado.
    pub busqueda: Option<Busqueda>,
    /// Qué ha pasado con las condiciones pedidas.
    pub condiciones: Condiciones,
    /// Hay resultados nuevos sin reordenar todavía (se agrupan por vuelta de `poll`).
    pub reordenar_pendiente: bool,
    /// Se están ordenando aparte.
    pub(crate) ordenando: bool,
    /// Sube cada vez que cambia cómo hay que ordenarlos.
    pub(crate) criterio: u64,
    /// La lista ha cambiado entera sin que la persona hiciera nada en ese momento: se pone sin mover las filas.
    pub(crate) de_golpe: bool,
    /// Desde cuándo toca volver a pintar mientras se compila el dibujo por puntos.
    pub(crate) repintar_desde: f64,
    /// Resultados ya ordenados y sin repetidos.
    pub resultados: Vec<Resultado>,
    /// Lo encontrado, por obra.
    pub entera: Option<Arc<crate::entera::ObraEntera>>,
    /// Qué se ve de cada una.
    pub enteras: crate::entera::Vistas,
    /// Resultado abierto.
    pub abierto: Option<Resultado>,
    /// Qué imagen se ve de la ficha abierta, por la clave del resultado.
    pub(crate) vistazo: HashMap<String, usize>,
    /// Lo que se enseña de ella antes de bajarla.
    pub(crate) detalle_vistazo: HashMap<String, crate::vista::vistazo::Contenido>,
    /// Quien lo está trayendo, y de qué ficha: al cerrarla se corta.
    pub(crate) vistazo_en_marcha: Option<(String, tokio::task::AbortHandle)>,
    /// Lo que se ha pedido traducir de la ficha abierta.
    pub(crate) traduccion: Option<crate::escrito::Traduccion>,
    /// La ficha ocupa el panel aunque quepa al lado de la lista, y si venía de estar a su lado: al volver, vuelve ahí.
    pub(crate) entera_desde: Option<bool>,
    /// En la última vista cabía una ficha al lado de la lista. Lo apunta la vista, que es quien sabe el sitio que hay.
    pub(crate) cabe_al_lado: std::cell::Cell<bool>,
    /// Los archivos de su torrent, cuando se piden.
    pub previa_torrent: Option<(String, PreviaTorrent)>,
    /// Las obras de la lista de resultados, con sus copias.
    pub grupos: Vec<Obra>,
    /// Las líneas de la lista: obras y, de las abiertas, sus copias.
    pub lineas: Vec<Linea>,
    /// Las obras con las copias a la vista.
    pub obras_abiertas: HashSet<String>,
    /// Si la persona ha abierto o plegado «En plataformas»; sin haberlo tocado, lo decide la app.
    pub plataformas_abiertas: Option<bool>,
    /// Las copias del primer resultado, que salen abiertas.
    pub(crate) primera: Primera,
    /// Ordenando por fuente, las que se enseñan enteras.
    pub fuentes_desplegadas: HashSet<SourceKind>,
    /// La línea de resultados en la que está el teclado: sus botones entran en el tabulador.
    pub fila_activa: Option<String>,

    /// Conversación.
    pub mensajes: crate::mensajes::Mensajes,
    /// Las guardadas.
    pub conversaciones: crate::conversaciones::Conversaciones,
    /// Texto del mensaje que se está escribiendo.
    pub borrador: TextEdit,
    /// Las tareas de varios pasos del asistente.
    pub agente: crate::agente::Agente,
    /// Lo que se le ha pedido y espera a que el modelo quepa o quede libre.
    pub hueco: crate::hueco::Hueco,
    /// Lo que la app busca sin esperar al modelo.
    pub seguidas: crate::seguidas::Seguidas,
    /// Lo que atiende el modelo con sus herramientas.
    pub unico: crate::unico::Unico,
    /// La conversación con el modelo, por el camino directo.
    pub directo: crate::directo::Directo,
    /// Lo que piden otros programas de este Mac.
    pub puerta: crate::puerta::Puerta,
    /// Va por ese camino.
    pub va_directo: bool,
    /// Lo que ha escrito mientras llega el modelo de Undine y está sin contestar.
    pub(crate) por_contestar: Vec<String>,
    /// Lo que se ha mandado parar, seguir o borrar hablando y aún no consta.
    pub en_camino: Vec<crate::turno::orden::EnCamino>,
    /// Va por el camino único, y no por el de antes.
    pub un_camino: bool,
    /// Los títulos que se están comprobando.
    pub aconsejando: crate::consejo::Aconsejando,
    /// El último cambio que acabó en un torrent, y si salió bien.
    pub ultimo_cambio: Option<(String, bool)>,
    /// El modelo está pensando.
    pub pensando: bool,
    /// Lo que se le contó al preguntarle lo último.
    pub preguntado: Preguntado,
    /// Descarga que se ha pedido ver en cuanto se conozcan sus archivos: identificador, si es en
    /// la tele y el mensaje que lo propuso.
    pub por_ver: Option<(String, bool, usize)>,
    /// Con qué palabras se ha pedido ver algo en la tele, si fue hablando con el asistente.
    pub(crate) tele_dicha: Option<String>,
    /// Lo que se ha pedido así, mientras se mira si hay alguna.
    pub(crate) antes_de_la_tele: crate::reproduccion::antes::Antes,
    /// Lo que se ha pedido ver, mientras se mira qué trae.
    pub por_abrir: Option<crate::reproduccion::PorAbrir>,
    /// Lo que trae cada torrent que se puede ver u oír.
    pub para_ver: HashMap<String, crate::reproduccion::Clase>,
    /// Propuestas aceptadas cuyo resultado aún no ha llegado, por la posición de su mensaje.
    pub esperando: Vec<usize>,
    /// Memoria de lo que la app cuenta sin que se lo pidan.
    pub avisos: Avisos,
    /// Lo que se hace con el resto del Mac.
    pub llegar: crate::llegar::Llegar,
    /// El menú que haya abierto.
    pub(crate) menus: crate::menus::Menus,
    /// Lo que ha terminado y aún no se ha visto.
    pub sin_ver: crate::seguimiento::Vistos,
    /// El aviso de macOS que se ha pulsado cuando aún no se sabía qué descargas hay.
    pub aviso_pulsado: Option<crate::avisos_del_mac::Pulsado>,
    /// El mismo, cuando ya se sabe.
    pub aviso_por_hacer: Option<crate::avisos_del_mac::Pulsado>,
    /// Lo que ha terminado y aún se está mirando: se avisa cuando se sepa cómo está.
    pub por_contar: Vec<crate::avisos_del_mac::PorContar>,
    /// Situación del modelo local.
    pub modelo: Modelo,
    /// Tarea que lo está instalando, para poder pararla.
    pub instalacion: Option<tokio::task::AbortHandle>,
    /// Modelo y direcciones del asistente.
    pub asistente: AssistantConfig,
    /// Servidores OpenAI-compatible encontrados en puertos locales al abrir Ajustes.
    pub motores_asistente: Vec<crate::modelo::MotorCompatible>,
    /// Los modelos de otros programas de este Mac, para no bajar otro.
    pub ya_hay: crate::ya_hay::YaHay,
    /// Se están mirando los puertos locales conocidos.
    pub buscando_motores_asistente: bool,
    /// Dirección que se está editando para un motor elegido.
    pub direccion_asistente: TextEdit,
    /// Modelo que se está editando para un motor elegido.
    pub modelo_asistente: TextEdit,

    /// Motores que responden.
    pub motores: Vec<EngineKind>,
    /// Cuántas descargas se han llevado ya a la carpeta nueva, y cuántas son.
    pub mudando: Option<Mudando>,
    /// Lo que hay en la carpeta vigilada que no ha podido entrar.
    pub sin_recoger: Vec<std::path::PathBuf>,
    /// Por qué no arrancó eD2k la última vez.
    pub fallo_ed2k: Option<String>,
    /// Por qué no sale nada por el proxy, si falla.
    pub fallo_proxy: Option<undaload_sources::net::proxy::Fallo>,
    /// Motores que responden pero no dieron su lista.
    pub fallos_motor: Vec<(EngineKind, String)>,
    /// Lo que dicen los motores.
    pub transferencias: Vec<Transferencia>,
    /// Velocidad total de bajada en el último minuto, una muestra por aviso de los motores.
    pub velocidades: VecDeque<f32>,
    /// Desplazamiento de la curva entre una muestra y la siguiente.
    pub desliz: Live<[f32; 2]>,
    /// Puntos que ocupa una muestra; los fija la vista según el ancho.
    pub paso_curva: Cell<f32>,
    pub(crate) ultima_muestra: Option<f64>,
    pub(crate) muestra_nueva: bool,
    /// Lo que recuerda la app.
    pub registro: Vec<Descarga>,
    /// Cuándo terminó cada una de las terminadas, en segundos Unix.
    pub terminaron: HashMap<String, i64>,
    /// Descargas a las que la persona les puso nombre, por identificador.
    pub puestos: HashSet<String>,
    /// Lo que la persona comparte suyo: ni se analiza ni se toca.
    pub propias: HashSet<String>,
    /// Lo que se ha pedido ver sabiendo que el análisis no lo da por bueno.
    pub a_sabiendas: HashSet<String>,
    /// Altas que el motor aún no ha aceptado, por clave de resultado.
    pub altas: BTreeMap<String, Alta>,
    /// Se está volviendo a pedir lo que quedó a medias al cerrar: no es un alta nueva.
    pub(crate) reanudando: bool,
    /// Desde cuándo se buscaba la que se está volviendo a pedir.
    pub(crate) buscada_desde: Option<std::time::SystemTime>,
    /// Altas que se han cancelado y cuya tarea aún no ha contestado, con lo que ya había al pedirlas.
    pub cortadas: HashMap<String, HashSet<String>>,
    /// Análisis por infohash.
    pub verificaciones: HashMap<String, Verificacion>,
    /// Lo ya mirado de las que se analizan por tandas, por infohash.
    pub por_tandas: HashMap<String, PorTandas>,
    /// Opinión del modelo local ya cargado sobre lo comprobado (solo sube la cautela).
    pub opiniones: HashMap<String, undaload_brain::opinar::Opinion>,
    /// Consultas de opinión en curso o ya resueltas para `(infohash, vez)`.
    pub(crate) opiniones_en_curso: HashSet<(String, undaload_engines::store::Vez)>,

    /// Datos del equipo.
    pub equipo: Option<MachineFacts>,
    /// Aviso visible.
    pub aviso: Option<crate::errores::Aviso>,
    /// Tiene el puntero encima: no se va mientras.
    pub aviso_sujeto: bool,
    /// Los que esperan a que se lea ese.
    pub avisos_detras: VecDeque<crate::errores::Aviso>,
    /// Lo que ha salido mal y la persona aún no ha dado por leído, lo último al final.
    pub por_leer: VecDeque<crate::errores::PorLeer>,
    /// Los momentos del vídeo que se señala.
    pub hojeo: crate::hojear::Hojeo,
    /// Los archivos que no estaban en su sitio, para lo que ofrecen sus avisos.
    pub movidos: crate::movido::Movidos,
    /// Cuántos de ellos no han llegado ni a verse.
    pub sin_salir: usize,
    /// Lo que aMule dice de cada una de las suyas.
    pub ed2k: HashMap<String, DeEd2k>,
    /// Aquellas cuyo archivo no está a la vista, y por qué.
    pub en_disco: HashMap<String, EnDisco>,
    /// Los archivos de los torrents terminados que están sueltos en una carpeta con cosas de otros.
    pub sueltos: HashMap<String, Vec<std::path::PathBuf>>,
    /// Cómo es por dentro un vídeo terminado que se ha mirado; nada mientras se mira.
    pub medidas: HashMap<String, Option<undaload_engines::convertir::Medidas>>,
    /// Lo que hay en la cuarentena; nada hasta mirarla.
    pub apartados: Option<Vec<Apartado>>,
    /// Lo que envía eD2k de lo que comparte la persona: bytes por segundo.
    pub subida_aparte: u64,
    /// De qué dirección se ha avisado ya que no le llegan los puertos: se dice una vez.
    pub mudanza_avisada: Option<std::net::Ipv4Addr>,
    /// Se acaba de usar la red local por primera vez, y el router aún no ha contestado.
    pub(crate) red_recien_estrenada: bool,
    /// Diálogo abierto.
    pub dialogo: Option<Dialogo>,
    /// Los que esperan a que se cierre ese, que tiene algo escrito.
    pub cuadros_detras: VecDeque<Dialogo>,
    /// Lo que se soltó junto a algo que abre su propio cuadro: se atiende cuando ese se cierra.
    pub soltados_detras: VecDeque<Vec<PathBuf>>,
    /// Los datos, si aún se están abriendo.
    pub abriendo: Option<crate::abriendo::Abriendo>,
    /// Se está cambiando la versión, y esta ventana solo lo dice.
    pub(crate) poniendose: Option<crate::poniendose::Poniendose>,
    /// Lo que le ha pasado a los datos y aún no se ha leído. Se enseña el primero.
    pub percances: Vec<crate::percances::Percance>,
    /// La copia de seguridad de los datos, si sigue ahí.
    pub lo_guardado: Option<crate::herencia::LoGuardado>,
    /// La copia de otro Mac que se quedó a medio traer.
    pub copia_a_medias: Option<PathBuf>,
    /// Se está leyendo una, y su cuadro sale al acabar.
    pub copia_leyendose: bool,
    /// Lo que había antes de traer cada copia, la última primero.
    pub copias_de_antes: Vec<crate::copia::de_antes::DeAntes>,
    /// Se está desinstalando: ya no hay datos.
    pub despedida: Option<crate::despedida::Despedida>,
    /// Hay archivos de otra app sobre la ventana.
    pub arrastrando: bool,
    /// Las carpetas que se comparten y las que comparten otros.
    pub carpetas: crate::carpetas::Carpetas,
    /// Los aparatos de casa y los móviles emparejados.
    pub casa: crate::casa::Casa,
    /// La copia de la Biblioteca en otro disco.
    pub respaldo: crate::respaldo::Estado,
    /// La ola que va de un aparato a otro.
    pub paso: crate::vista::paso::Paso,
    /// El único grupo de descargas que se quiere ver, si se ha elegido.
    pub grupo: Option<Grupo>,
    /// De las descargas se quieren ver solo las que tienen un error, sean del grupo que sean.
    pub solo_con_error: bool,
    /// Ver solo las descargas a las que les faltan archivos.
    pub solo_faltan: bool,
    /// Las elegidas en Descargas y dónde caería la que se lleva.
    pub elegidas: crate::elegidas::Elegidas,
    /// Lo marcado en los resultados.
    pub marcados: crate::marcados::Marcados,
    /// Descarga cuyo detalle se está viendo, por infohash.
    pub descarga_abierta: Option<String>,
    /// Lo que se está midiendo de lo que baja.
    pub noche: crate::noche::Medidor,
    /// Los enlaces del diálogo de añadir, si son varios, con lo que se sabe de cada uno.
    pub lote: Option<crate::lote::Lote>,
    /// Número del último lote pedido.
    pub ultimo_lote: u64,
    /// Lotes pedidos de los que falta contar cómo han ido.
    pub lotes_en_marcha: Vec<crate::lote::EnMarcha>,
    /// Una regla que se deduce de lo que se acaba de elegir, a falta de preguntar.
    pub regla_por_ofrecer: Option<crate::reglas::Regla>,
    /// Las que no se han podido llevar a donde dice su regla mientras bajaban: se espera a que lleguen.
    pub reglas_en_vano: HashSet<String>,
    /// La descarga que se está llevando por una regla, y la regla.
    pub regla_en_marcha: Option<(String, String)>,
    /// La última que se quitó, para poder reponerla.
    pub regla_quitada: Option<crate::reglas::Regla>,
    /// Los servidores de herramientas que se han quitado y se pueden volver a poner; el último, al final.
    pub servidores_quitados: Vec<crate::agente::mcp::Quitado>,
    /// Los que se han quitado o apagado en esta sesión: a quien esté hablando con uno se le corta.
    pub servidores_cortados: crate::agente::mcp::Cortados,
    /// Las cuentas quitadas que aún se pueden devolver.
    pub quitadas: Vec<crate::quitadas::Quitada>,
    /// Lo que hay detrás de la dirección pegada en el diálogo de añadir.
    pub pagina: Option<crate::paginas::Pagina>,
    /// El nombre con el que se guardará lo que se está añadiendo.
    pub nombrar: Option<crate::nombrar::Nombrar>,
    /// Los capítulos que se están buscando dentro de su paquete.
    pub capitulos: crate::capitulo::Capitulos,
    /// Con qué nombre quedará el vídeo que se tiene delante, si se baja.
    pub queda: Option<crate::nombrar::Queda>,
    /// Cuánto medía lo escrito ahí, para distinguir un pegado.
    pub largo_enlace: usize,
    /// Se ha pulsado en el enlace ya reconocido para verlo entero.
    pub enlace_entero: bool,
    /// Los vídeos sueltos que ha mandado el navegador, por su dirección: en el campo solo se ve esa.
    pub manifiestos: HashMap<String, undaload_engines::video::Manifiesto>,
    /// Apartados de la ficha que se han abierto.
    pub desplegados: HashSet<Plegado>,
    /// Lo escrito para encontrar un archivo entre los de esa descarga.
    pub filtro_archivos: TextEdit,
    /// Lo que se busca en Descargas.
    pub filtro_descargas: TextEdit,
    /// Se ha pedido buscar en Descargas: el campo sale aunque sean pocas, hasta que se vaya de ahí.
    pub busca_en_descargas: bool,
    /// Su detalle, o por qué no se tiene.
    pub detalle: Option<Result<Detalle, String>>,
    /// Lo pausado o continuado que el motor aún no ha confirmado: se enseña ya como va a quedar.
    pub adelantadas: HashMap<String, EstadoDescarga>,
    /// Torrents con un cambio en marcha, y cómo se cuenta.
    pub cambiando: HashMap<String, &'static str>,
    /// Cómo va la copia de las que se están llevando a otra carpeta.
    pub moviendo: HashMap<String, Arc<Marcha>>,
    /// Lo que la app instala sola y cómo va.
    pub componentes: HashMap<Componente, EstadoComponente>,
    /// Cómo va el orden por significado.
    pub significado: EstadoSignificado,
    /// «¿Dónde salía aquello?»
    pub recuerdos: crate::recuerdos::Estado,
    /// Situación de la búsqueda privada.
    pub tor: EstadoTor,
    /// Cómo va I2P, si está encendido.
    pub i2p: crate::invisible::Estado,
    /// Por dónde va lo que debería ir por Tor. Con la búsqueda privada apagada no se usa.
    pub via: undaload_sources::red_privada::Via,
    /// ClamAV no admite a quien llega por Tor: la fila de la lista de virus dice qué se hace.
    pub lista_sin_tor: bool,
    /// Las descargas que nacieron por Tor, mientras él no pueda: van por otro lado o esperan, y se dice en su fila.
    pub van_por_tor: std::collections::HashSet<String>,
    /// Averías que no se han podido arreglar solas.
    pub averias: Vec<Averia>,
    /// Descargas que se volvieron a analizar al recuperar el antivirus.
    pub repetidas_sin_antivirus: HashSet<String>,
    /// Se está arreglando lo que ha pedido la persona.
    pub arreglando: bool,
    /// Qué fuentes han dejado de funcionar.
    pub chequeo: crate::chequeo::Chequeo,
    /// Lo que se le acaba de preguntar sobre algo que buscó y no salía.
    pub(crate) duda_de_fuente: Option<crate::agente::de_fuentes::Duda>,
    /// Causa en una frase de cada descarga detenida o atascada, por identificador.
    pub motivos: HashMap<String, String>,
    /// De qué es el fallo de cada una de ellas.
    pub causas: HashMap<String, undaload_engines::salud::CausaFallo>,
    /// La página en la que se ve por qué ha fallado una de una web, si aquí no se arregla.
    pub paginas_del_fallo: HashMap<String, String>,
    /// Páginas de vídeos que se han querido ver y ya no están en su web.
    pub retirados: HashSet<String>,
    /// Directas paradas porque su enlace ya no vale.
    pub caducadas: HashSet<String>,
    /// Directas paradas porque su sitio pide algo de la cuenta, y dónde se arregla.
    pub faltas: crate::cuentas::Faltas,
    /// Lo que Undine recuerda de la persona.
    pub recuerda: crate::apuntes::Apuntados,
    /// El encargo de los que se repiten que se está haciendo.
    pub cita: crate::citas::EnMarcha,
    /// Directas paradas porque su servidor pide usuario y contraseña.
    pub en_la_puerta: crate::accesos::Puertas,
    /// Por qué van lentas las que van lentas.
    pub lentitud: crate::lentitud::Lentitud,
    /// Lo que conviene saber de la clave de una cuenta.
    pub avisos_de_cuentas:
        std::collections::BTreeMap<undaload_sources::cuentas::Sitio, &'static str>,
    /// Se ha abierto en el navegador una página en la que hay que aceptar algo.
    pub fuera_a_aceptar: bool,
    /// La ventana tenía el foco en la vuelta anterior.
    pub con_foco_antes: bool,
    /// Lo que se está explorando.
    pub explorar: crate::explorar::Explorar,
    /// Lo comprado en itch.io.
    pub compras: crate::compras::Compras,
    /// Fila sobre la que se está arrastrando un enlace.
    pub soltando_en: Option<String>,
    /// Las descargas que esperan turno, en el orden en que empezarán.
    pub cola: Vec<String>,
    /// De ellas, las que cedieron su sitio porque apenas bajaban.
    pub cedieron: HashSet<String>,
    /// Los torrents terminados que esperan su turno para compartirse.
    pub esperan_turno: HashSet<String>,
    /// Lo que hacen las descargas para que los demás no se queden sin línea.
    pub respiro: undaload_engines::linea::Respiro,
    /// Los torrents que piden sus piezas de la primera a la última.
    pub en_orden: HashSet<String>,
    /// Lo que tapa la sección de adultos y las búsquedas recientes.
    pub candado: crate::candado::Candado,
    /// Las claves que usa el asistente mientras van a su sitio. Guardadas están en el Llavero.
    pub claves: crate::claves::DePaso,
    /// Si se ha copiado un enlace fuera de la app.
    pub copiado: crate::copiado::Copiado,
    /// Lo que no se baja nunca, como se está escribiendo en Ajustes.
    pub nunca_escrito: TextEdit,
    /// Las carpetas de la persona que se comparten en eD2k.
    pub carpetas_ed2k: Vec<PathBuf>,
    /// Se está añadiendo o quitando una: aMule tiene que reiniciarse.
    pub compartiendo_carpeta: bool,
    /// Si en Fuentes están desplegados los sitios sin acceso.
    pub ver_sin_acceso: bool,
    /// Tráfico por día y totales.
    pub historial: Option<(Vec<Punto>, Totales)>,
    /// Las descargas ceden el paso a lo demás.
    pub tranquilo: bool,
    /// Se está en la franja de «Ir despacio».
    pub por_horario: bool,
    /// Es una hora a la que la persona no quiere que se baje nada.
    pub fuera_de_hora: bool,
    /// El Mac no está en ninguna red.
    pub sin_red: bool,
    /// Todo lo de este Mac va por la VPN elegida, también lo que la app no puede atar a ella.
    pub el_mac_por_la_vpn: bool,
    /// Lo que se sabe de la VPN elegida con la app abierta.
    pub(crate) la_vpn: crate::la_vpn::Vista,
    /// Por qué no se puede leer la lista de descargas: lo que se enseña es de antes, sin velocidades.
    pub lista_fallo: Option<String>,
    /// La app acaba de abrirse y los motores aún no han dicho qué hay: que no se vea nada no es que no haya nada.
    pub sin_listar: bool,
    /// Por qué falló cada canal la última vez, por identificador.
    pub fallos_canal: HashMap<String, String>,
    /// De qué no ha dejado leer el Llavero la clave o la dirección, y por qué. No es que no la tenga.
    pub sin_clave: HashMap<String, &'static str>,
    /// Qué pasa con cada cosa que se sigue, por su nombre.
    pub motivos_seguido: BTreeMap<String, crate::motivo::Motivo>,
    /// Cuándo sale lo siguiente de cada serie que se sigue y qué le falta.
    pub proximos: crate::proximos::Recordado,
    /// Lo que se está buscando de lo que falta.
    pub faltan: crate::faltan::Faltan,
    /// De qué episodios se está viendo por qué no se eligieron las demás copias.
    pub porques: HashSet<String>,
    /// Obras nuevas de las personas que se siguen.
    pub estrenos: Vec<crate::personas::Estreno>,
    /// Episodios cuya copia mejor se está comprobando.
    pub(crate) comprobando_mejoras: HashSet<String>,
    /// Episodios nuevos de las series que se siguen.
    pub novedades: Vec<Resultado>,
    /// De cuándo son, y cuáles faltan por bajar.
    pub apuntes: crate::novedades::Apuntes,
    /// Los puertos que la app tiene abiertos en el router; nada hasta mirarlo.
    pub abiertos: Option<Vec<(&'static str, undaload_engines::manager::Abiertos)>>,
    /// Resultado de la última comprobación de puertos.
    pub puertos: Option<Puertos>,
    /// En qué paso va la preparación de aMule.
    pub amule: Option<String>,
    /// Se están comprobando.
    pub comprobando_puertos: bool,
    /// Cómo está la lista de bloqueo, si hay.
    pub bloqueo: Option<undaload_engines::manager::EstadoBloqueo>,
    /// Desplegables de Ajustes.
    pub selectores: Selectores,
    /// Mantiene el Mac despierto mientras algo baja.
    pub desvelo: Desvelo,
    /// Si se veía la portada, y si el buscador va o viene de ella. Nada hasta la primera vista.
    pub en_portada: Cell<(Option<bool>, Paso)>,
    /// Por dónde se iba en cada sitio, y de cuál se viene.
    pub donde: std::rc::Rc<crate::donde::Donde>,
    /// A dónde vuelve el teclado cuando desaparece lo que se pulsa.
    pub del_foco: crate::foco::Foco,
    /// En qué grupo se vio por última vez cada descarga, y cuándo cambió.
    pub mudanzas: RefCell<HashMap<String, (Grupo, Paso)>>,
    /// La música: la cola, la letra y la biblioteca.
    pub musica: crate::musica::Musica,
    /// Lo visto, lo leído y lo terminado.
    pub vistos: crate::vistos::Vistos,
    /// Las apps de las que se ofrece traer lo suyo.
    pub de_otras: crate::de_otras::Estado,
    /// Oír y traducir con macOS, en este Mac.
    pub lengua: crate::lengua::DelMac,
    /// Lo de ver que no es de un vídeo en concreto.
    pub cine: crate::reproduccion::cine::Cine,
    /// Los libros que están en su propia ventana.
    pub lecturas: crate::visor::otras::Lecturas,
    /// Lo que se está viendo.
    pub viendo: Option<Viendo>,
    /// El navegador, que corre en su propio proceso.
    pub navegador: crate::navegador::puente::Puente,
    /// Quien abre los puertos en la página del router sin que la persona tenga que estar.
    pub router_solo: crate::router::solo::Solo,
    /// La ventana pequeña, si lo que se ve está en ella.
    pub flotante: Option<Flotante>,
    /// Por dónde suena, mientras se ve algo.
    pub salidas: Salidas,
    /// Lo que se ve, en el Centro de control.
    pub en_el_centro: crate::reproduccion::EnElCentro,
    /// Los archivos que ya se tienen.
    pub biblioteca: crate::biblioteca::Biblioteca,
    /// El Jellyfin o el Emby de casa.
    pub servidores: crate::servidores::Servidores,
    /// Los visores de lo que no es vídeo ni audio.
    pub visor: crate::visor::Visores,
    /// Lo que se está viendo en otra ventana, si aquí no se puede.
    pub aparte: Option<Aparte>,
    /// Por dónde se dejó cada archivo, por descarga y número. También está en la base, que se
    /// escribe por detrás: lo de aquí es lo último.
    pub por_donde_iba: HashMap<(String, usize), undaload_engines::store::Vista>,
    /// Cómo se ve cada obra, por ella.
    pub como_se_ve: HashMap<String, crate::reproduccion::Como>,
    /// Lo que se puede continuar.
    pub continuar: crate::continuar::Continuar,
    /// Sus imágenes y las portadas de los juegos.
    pub caratulas: crate::caratulas::Caratulas,
    /// Las miniaturas de puntos.
    pub estampas: crate::estampas::Estampas,
    /// La portada de la ficha que ya se ha visto abrirse.
    pub ficha_vista: Option<u64>,
    /// Lo último que ha escrito la persona y ya se le ha enseñado: la conversación y cuál.
    pub dicho: Option<(u64, usize)>,
    /// Si está al final de la charla o ha subido a leer.
    pub(crate) al_final: crate::al_final::AlFinal,
    /// La lista de Descargas ya estaba a la vista en el fotograma anterior.
    pub lista_puesta: std::cell::Cell<bool>,
    /// La lista de Descargas ya hecha.
    pub(crate) lista: crate::lista::Lista,
    /// La versión de la app y cómo va la siguiente.
    pub al_dia: crate::al_dia::AlDia,
    /// Los programas ajenos que lleva la app.
    pub piezas: crate::piezas::Piezas,
    /// Trabajo de fondo: red, motores y eventos.
    pub entorno: Entorno,
    /// Quien duerme o apaga el Mac.
    pub poder: crate::al_acabar::Poder,
}

impl Default for State {
    fn default() -> Self {
        Self {
            pantalla: Pantalla::default(),
            tema: Tema::default(),
            apariencia: crate::apariencia::Apariencia::default(),
            mis_temas: crate::mis_temas::MisTemas::default(),
            mis_extensiones: crate::mis_extensiones::MisExtensiones::default(),
            sin_fondo: false,
            preferencias: Preferencias::default(),
            fuera: crate::fuera::Fuera::default(),
            oceano: Oceano::default(),
            rendija: crate::rendija::Rendija::default(),
            vueltas: crate::vueltas::Vueltas::default(),
            por_pintar: false,
            delfin: crate::delfin::Delfin::default(),
            tsunami: crate::tsunami::Tsunami::default(),
            celebra: crate::celebra::Celebra::default(),
            encuentro: crate::vista::undine::gesto::Encuentro::default(),
            yendose: crate::yendose::Yendose::default(),
            voz: crate::voz::Voz::default(),
            ola: crate::vista::ola::OlaViva::default(),
            ola_vacia: crate::vista::ola::OlaViva::default(),
            undine: crate::vista::undine::Undine::default(),
            portadas: crate::vista::portadas::Recorrido::default(),
            tramas: crate::vista::portadas::Recorrido::default(),
            caida: crate::vista::trama::Caida::default(),
            con_buscador: Cell::new(true),
            campo_de_aqui: Cell::new(None),
            recogida: crate::vista::Recogida::default(),
            ficha_de: Pantalla::default(),
            ficha_de_fuera: false,
            ficha_en: None,
            ficha_desde: None,
            brillos: Brillos::default(),
            sonidos: crate::sonidos::Sonidos::default(),
            momentos: crate::momentos::Momentos::default(),
            al_dia: crate::al_dia::AlDia::default(),
            piezas: crate::piezas::Piezas::default(),
            disco: None,
            asomado: false,
            asomo_puesto: None,
            asomo_sale: None,
            lateral: PaneState::new(crate::preferencias::LATERAL).range(196.0, 300.0),
            ancho_detalle: crate::preferencias::DETALLE,
            ventana: None,
            ventana_nueva: false,
            por_guardar: None,
            al_iniciar: None,
            al_iniciar_vez: 0,
            permiso_avisos: None,
            tope_tranquilo: None,
            anuncios: Vec::new(),
            poder: crate::al_acabar::sin_poder(),
            fuera_de_hora: false,
            consulta: TextEdit::new(""),
            web_escrita: crate::web_escrita::WebEscrita::default(),
            sugerencias: crate::sugerencias::Sugerencias::default(),
            foco: Some("consulta"),
            categoria_mostrada: None,
            categoria: None,
            orden: Orden::default(),
            busqueda: None,
            resultados: Vec::new(),
            entera: None,
            enteras: crate::entera::Vistas::default(),
            reordenar_pendiente: false,
            ordenando: false,
            criterio: 0,
            de_golpe: false,
            repintar_desde: 0.0,
            abierto: None,
            vistazo: HashMap::new(),
            detalle_vistazo: HashMap::new(),
            vistazo_en_marcha: None,
            traduccion: None,
            entera_desde: None,
            cabe_al_lado: std::cell::Cell::new(false),
            previa_torrent: None,
            grupos: Vec::new(),
            lineas: Vec::new(),
            obras_abiertas: HashSet::new(),
            plataformas_abiertas: None,
            primera: Primera::default(),
            fuentes_desplegadas: HashSet::new(),
            fila_activa: None,
            en_orden: HashSet::new(),
            candado: crate::candado::Candado::default(),
            claves: crate::claves::DePaso::default(),
            copiado: crate::copiado::Copiado::default(),
            nunca_escrito: TextEdit::default(),
            carpetas_ed2k: Vec::new(),
            compartiendo_carpeta: false,
            mensajes: crate::mensajes::Mensajes::default(),
            borrador: TextEdit::new(""),
            agente: crate::agente::Agente::default(),
            hueco: crate::hueco::Hueco::default(),
            seguidas: crate::seguidas::Seguidas::default(),
            unico: crate::unico::Unico::default(),
            directo: crate::directo::Directo::default(),
            puerta: crate::puerta::Puerta::default(),
            va_directo: crate::directo::elegido(),
            por_contestar: Vec::new(),
            en_camino: Vec::new(),
            un_camino: crate::unico::elegido(),
            aconsejando: crate::consejo::Aconsejando::default(),
            ultimo_cambio: None,
            pensando: false,
            preguntado: Preguntado::default(),
            avisos: Avisos::default(),
            llegar: crate::llegar::Llegar::default(),
            menus: crate::menus::Menus::default(),
            sin_ver: crate::seguimiento::Vistos::default(),
            aviso_pulsado: None,
            aviso_por_hacer: None,
            por_contar: Vec::new(),
            fuentes_quitadas: Vec::new(),
            mas_webs: crate::mas_webs::MasWebs::default(),
            esperan_fuentes: Default::default(),
            esperando: Vec::new(),
            por_ver: None,
            tele_dicha: None,
            antes_de_la_tele: Default::default(),
            por_abrir: None,
            conversaciones: crate::conversaciones::Conversaciones::default(),
            instaladas: Vec::new(),
            como_se_ve: HashMap::new(),
            continuar: crate::continuar::Continuar::default(),
            para_ver: HashMap::new(),
            visor: crate::visor::Visores::default(),
            biblioteca: crate::biblioteca::Biblioteca::default(),
            servidores: crate::servidores::Servidores::default(),
            modelo: Modelo::default(),
            instalacion: None,
            asistente: AssistantConfig::default(),
            motores_asistente: Vec::new(),
            ya_hay: Default::default(),
            buscando_motores_asistente: false,
            direccion_asistente: TextEdit::default(),
            modelo_asistente: TextEdit::default(),
            motores: Vec::new(),
            mudando: None,
            sin_recoger: Vec::new(),
            fallo_ed2k: None,
            fallo_proxy: None,
            fallos_motor: Vec::new(),
            transferencias: Vec::new(),
            velocidades: VecDeque::new(),
            desliz: Live::new([0.0; 2]),
            paso_curva: Cell::new(0.0),
            ultima_muestra: None,
            muestra_nueva: false,
            registro: Vec::new(),
            terminaron: HashMap::new(),
            puestos: HashSet::new(),
            propias: HashSet::new(),
            a_sabiendas: HashSet::new(),
            altas: BTreeMap::new(),
            reanudando: false,
            buscada_desde: None,
            cortadas: HashMap::new(),
            verificaciones: HashMap::new(),
            por_tandas: HashMap::new(),
            opiniones: HashMap::new(),
            opiniones_en_curso: HashSet::new(),
            equipo: None,
            aviso: None,
            ed2k: HashMap::new(),
            en_disco: HashMap::new(),
            sueltos: HashMap::new(),
            medidas: HashMap::new(),
            apartados: None,
            aviso_sujeto: false,
            avisos_detras: VecDeque::new(),
            por_leer: VecDeque::new(),
            hojeo: crate::hojear::Hojeo::default(),
            movidos: crate::movido::Movidos::default(),
            sin_salir: 0,
            cuadros_detras: VecDeque::new(),
            soltados_detras: VecDeque::new(),
            subida_aparte: 0,
            mudanza_avisada: None,
            red_recien_estrenada: false,
            dialogo: None,
            arrastrando: false,
            carpetas: crate::carpetas::Carpetas::default(),
            casa: crate::casa::Casa::default(),
            respaldo: crate::respaldo::Estado::default(),
            paso: crate::vista::paso::Paso::default(),
            grupo: None,
            solo_con_error: false,
            solo_faltan: false,
            descarga_abierta: None,
            noche: crate::noche::Medidor::default(),
            lote: None,
            ultimo_lote: 0,
            lotes_en_marcha: Vec::new(),
            regla_por_ofrecer: None,
            reglas_en_vano: HashSet::new(),
            regla_en_marcha: None,
            regla_quitada: None,
            servidores_quitados: Vec::new(),
            servidores_cortados: crate::agente::mcp::Cortados::default(),
            quitadas: Vec::new(),
            pagina: None,
            nombrar: None,
            capitulos: crate::capitulo::Capitulos::default(),
            queda: None,
            largo_enlace: 0,
            enlace_entero: false,
            manifiestos: HashMap::new(),
            desplegados: HashSet::new(),
            filtro_archivos: TextEdit::new(""),
            filtro_descargas: TextEdit::new(""),
            busca_en_descargas: false,
            detalle: None,
            adelantadas: HashMap::new(),
            cambiando: HashMap::new(),
            moviendo: HashMap::new(),
            fallos_ed2k: 0,
            menu_traducido: Cell::new(false),
            origen: Origen::Todo,
            recurso: None,
            facetas: Facetas::default(),
            filtrando: None,
            aqui: Arc::default(),
            recomendada: None,
            mezcla_idiomas: false,
            por_copiar: None,
            versiones: HashMap::new(),
            programas: crate::programas::visto::Programas::default(),
            bajados: HashMap::new(),
            por_instalar: BTreeSet::new(),
            recien_pedidas: HashSet::new(),
            sin_mirar: HashSet::new(),
            comprimidos: crate::comprimidos::Comprimidos::default(),
            jugadas: HashMap::new(),
            de_windows: crate::de_windows::DeWindows::default(),
            jugando_ahora: HashMap::new(),
            juegos_listos: HashSet::new(),
            juegos_en_carpeta: HashMap::new(),
            escaparate: crate::juegos::Escaparate::default(),
            caratulas: crate::caratulas::Caratulas::default(),
            estampas: crate::estampas::Estampas::default(),
            ficha_vista: None,
            dicho: None,
            al_final: crate::al_final::AlFinal::default(),
            lista_puesta: std::cell::Cell::new(false),
            lista: crate::lista::Lista::default(),
            busca_para: None,
            encargos: Vec::new(),
            ultimo_encargo: 0,
            dock: crate::dock::Dock::default(),
            bandeja: crate::bandeja::Bandeja::default(),
            entregas: Vec::new(),
            condiciones: Condiciones::Ninguna,
            componentes: HashMap::new(),
            significado: EstadoSignificado::Falta,
            recuerdos: crate::recuerdos::Estado::default(),
            tor: EstadoTor::Apagada,
            i2p: crate::invisible::Estado::default(),
            via: Default::default(),
            lista_sin_tor: false,
            van_por_tor: Default::default(),
            averias: Vec::new(),
            repetidas_sin_antivirus: HashSet::new(),
            arreglando: false,
            chequeo: crate::chequeo::Chequeo::default(),
            duda_de_fuente: None,
            abriendo: None,
            poniendose: None,
            percances: Vec::new(),
            lo_guardado: None,
            copia_a_medias: None,
            copia_leyendose: false,
            copias_de_antes: Vec::new(),
            despedida: None,
            motivos: HashMap::new(),
            causas: HashMap::new(),
            paginas_del_fallo: HashMap::new(),
            retirados: HashSet::new(),
            caducadas: HashSet::new(),
            faltas: HashMap::new(),
            recuerda: crate::apuntes::Apuntados::default(),
            cita: crate::citas::EnMarcha::default(),
            en_la_puerta: HashMap::new(),
            lentitud: crate::lentitud::Lentitud::default(),
            avisos_de_cuentas: std::collections::BTreeMap::new(),
            fuera_a_aceptar: false,
            con_foco_antes: true,
            explorar: crate::explorar::Explorar::default(),
            compras: crate::compras::Compras::default(),
            soltando_en: None,
            elegidas: crate::elegidas::Elegidas::default(),
            marcados: crate::marcados::Marcados::default(),
            cola: Vec::new(),
            cedieron: HashSet::new(),
            esperan_turno: HashSet::new(),
            respiro: undaload_engines::linea::Respiro::default(),
            ver_sin_acceso: false,
            historial: None,
            tranquilo: false,
            por_horario: false,
            sin_red: false,
            el_mac_por_la_vpn: false,
            la_vpn: crate::la_vpn::Vista::default(),
            fallos_canal: HashMap::new(),
            sin_clave: HashMap::new(),
            lista_fallo: None,
            sin_listar: false,
            motivos_seguido: BTreeMap::new(),
            proximos: crate::proximos::Recordado::default(),
            faltan: crate::faltan::Faltan::default(),
            porques: HashSet::new(),
            estrenos: Vec::new(),
            comprobando_mejoras: HashSet::new(),
            novedades: Vec::new(),
            apuntes: crate::novedades::Apuntes::default(),
            abiertos: None,
            puertos: None,
            amule: None,
            comprobando_puertos: false,
            bloqueo: None,
            selectores: Selectores::default(),
            desvelo: Desvelo::default(),
            en_portada: Cell::default(),
            donde: std::rc::Rc::default(),
            del_foco: crate::foco::Foco::default(),
            mudanzas: RefCell::default(),
            musica: crate::musica::Musica::default(),
            vistos: crate::vistos::Vistos::default(),
            de_otras: crate::de_otras::Estado::default(),
            lengua: crate::lengua::DelMac::default(),
            cine: crate::reproduccion::cine::Cine::default(),
            lecturas: crate::visor::otras::Lecturas::default(),
            viendo: None,
            navegador: crate::navegador::puente::Puente::default(),
            router_solo: crate::router::solo::Solo::default(),
            flotante: None,
            salidas: Salidas::default(),
            en_el_centro: crate::reproduccion::EnElCentro::default(),
            aparte: None,
            por_donde_iba: HashMap::new(),
            entorno: Entorno::aislado(),
        }
    }
}

impl State {
    /// Marca los resultados para reordenarse una sola vez al terminar la ráfaga de eventos.
    pub fn marcar_reordenar(&mut self) {
        self.reordenar_pendiente = true;
    }

    /// ¿Está puesta la lista con todo lo recibido? Con miles tarda un poco.
    pub fn lista_al_dia(&self) -> bool {
        !self.ordenando && !self.reordenar_pendiente
    }

    /// Reordena los resultados solo si había cambios pendientes.
    pub fn asegurar_resultados(&mut self) {
        // Con miles se ordenan aparte: hasta que acabe esa vuelta no se empieza otra.
        if self.reordenar_pendiente && !self.ordenando {
            self.ordenar_lista();
        }
    }

    /// Vuelve a ordenar lo recibido porque ha cambiado el criterio. Lo que se estuviera ordenando con el de
    /// antes ya no vale.
    pub fn reordenar(&mut self) {
        self.criterio += 1;
        self.ordenar_lista();
    }

    fn ordenar_lista(&mut self) {
        self.reordenar_pendiente = false;
        crate::por_su_ficha::poner_en_su_sitio(self);
        let muchos = |b: &Busqueda| b.brutos.len() + b.de_otra.len() > ordenar::MUCHOS;
        let aparte = self.busqueda.as_ref().filter(|b| muchos(b)).cloned();
        // Pidiéndolo para otro sistema, que no sea para Mac es lo que se quiere.
        let para_mac = |b: &&Busqueda| {
            undaload_sources::programa::sistema_pedido(&b.texto)
                .is_none_or(|x| x == undaload_sources::programa::Sistema::Mac)
        };
        let sin_mac = self.busqueda.as_ref().filter(para_mac).map(|b| {
            crate::programas::visto::sin_nada_para_mac(self, b.brutos.iter().chain(&b.de_otra))
        });
        let mut lista = Lista {
            sin_mac: sin_mac.unwrap_or_default(),
            busqueda: aparte,
            orden: self.orden,
            con_ficha: self.abierto.is_some() && self.ficha_de == Pantalla::Buscar,
            recurso: self.recurso,
            equipo: crate::explorar::equipo(self),
            ..Lista::default()
        };
        if lista.busqueda.is_some() {
            self.ordenando = true;
            ordenar::aparte(self, lista);
            return;
        }
        lista.busqueda = self.busqueda.take();
        lista.ordenar();
        self.busqueda = lista.busqueda.take();
        self.poner_lista(lista);
    }

    /// Llega una lista que se ha ordenado aparte.
    pub(crate) fn lista_ordenada(&mut self, criterio: u64, mut lista: Lista) {
        self.ordenando = false;
        let suya = match (&mut self.busqueda, lista.busqueda.take()) {
            // Entretanto ha podido llegar más: de lo ordenado solo se toma lo que se ha decidido al hacerlo.
            (Some(b), Some(ordenada)) if b.id == ordenada.id && criterio == self.criterio => {
                b.decidido(ordenada)
            }
            _ => {
                self.reordenar_pendiente = true;
                self.asegurar_resultados();
                return;
            }
        };
        let vieja = std::mem::take(&mut self.resultados);
        // Soltar miles de filas también cuesta.
        self.entorno.lanzar(async move { drop((vieja, suya)) });
        self.poner_lista(lista);
        self.de_golpe = true;
        self.asegurar_resultados();
    }

    fn poner_lista(&mut self, lista: Lista) {
        self.facetas = lista.facetas;
        self.mezcla_idiomas = lista.mezcla_idiomas;
        self.resultados = lista.resultados;
        self.condiciones = lista.condiciones;
        self.grupos = lista.grupos;
        (self.aqui, self.recomendada) = (lista.aqui, lista.recomendada);
        self.abrir_la_primera();
        self.lineas = self.lineas_a_la_vista();
        self.validar_fila_activa();
        self.entera = lista.entera.map(|mut obra| {
            crate::entera::argumento::poner(self, &mut obra);
            Arc::new(obra)
        });
        self.enteras.olvidar_la_casa();
        crate::entera::abrir_de_entrada(self);
        let Some(busqueda) = &self.busqueda else {
            return;
        };
        let id = busqueda.id;
        // Quien pide el libro no quiere ver la película que se llama igual.
        let clase = crate::hallado::la_clase_pedida(self);
        let de_esa = |r: &Resultado| clase.is_none_or(|c| crate::hallado::es_de_clase(r, c));
        let suya = |o: &Arc<crate::entera::ObraEntera>| o.sirve() && o.copias.iter().any(de_esa);
        if let Some(obra) = self.entera.clone().filter(suya)
            && let Some(i) = self.mensajes.iter().rposition(|m| m.busqueda == Some(id))
        {
            // Los números que se nombren hablando son los de lo que se ve, y lo ya contestado no cambia solo.
            if self.mensajes[i].veredicto.is_none() {
                self.mensajes[i].resultados = obra.a_la_vista(&self.enteras.de(id));
            }
            self.mensajes[i].entera = Some(obra);
            return;
        }
        // Lo que no cumple lo pedido no se deja fijo mientras pueda llegar algo que sí.
        let esperar = self.condiciones == Condiciones::NadieCumple
            && (busqueda.pendientes() > 0 || busqueda.ed2k_pendiente());
        let mut mejores = self.mejores();
        mejores.retain(de_esa);
        if let Some(i) = self.mensajes.iter().rposition(|m| m.busqueda == Some(id))
            && self.mensajes[i].resultados.is_empty()
            && self.mensajes[i].veredicto.is_none()
            && !esperar
            && !mejores.is_empty()
        {
            self.mensajes[i].resultados = mejores;
        }
    }

    /// Vuelve a derivar obras y líneas de la lista. Hay que llamarlo tras cambiarla a mano.
    pub fn reagrupar(&mut self) {
        let mut lista = Lista {
            busqueda: self.busqueda.take(),
            orden: self.orden,
            con_ficha: self.abierto.is_some() && self.ficha_de == Pantalla::Buscar,
            resultados: std::mem::take(&mut self.resultados),
            ..Lista::default()
        };
        lista.comparar();
        lista.reagrupar();
        self.busqueda = lista.busqueda;
        self.resultados = lista.resultados;
        self.grupos = lista.grupos;
        (self.aqui, self.recomendada) = (lista.aqui, lista.recomendada);
        self.abrir_la_primera();
        self.lineas = self.lineas_a_la_vista();
        self.validar_fila_activa();
    }

    /// ¿Es de «En plataformas»? Lo apartado que se ha pedido ver va aparte, al final.
    fn es_publicada(&self, r: &Resultado) -> bool {
        r.hit.source.es_plataforma()
            && !self
                .busqueda
                .as_ref()
                .is_some_and(|b| b.dudosas.contains(&r.clave()))
    }

    /// ¿Está plegado «En plataformas»? De fábrica, mientras se busca y cuando ya hay copias de sobra:
    /// así lo que se está mirando no salta y los vídeos sueltos no tapan lo que se guarda entero.
    pub fn plataformas_plegadas(&self) -> bool {
        if let Some(abiertas) = self.plataformas_abiertas {
            return !abiertas;
        }
        let Some(b) = &self.busqueda else {
            return false;
        };
        b.pendientes() > 0 || {
            let claves = consultor::claves(&b.texto, &b.nombres, b.categoria);
            consultor::copias_con_todo(&self.resultados, &claves, COPIAS_DE_SOBRA)
                >= COPIAS_DE_SOBRA
        }
    }

    fn lineas_a_la_vista(&self) -> Vec<Linea> {
        let dudosas = self.busqueda.as_ref().map(|b| &b.dudosas);
        let dudosa = |g: &Obra| {
            dudosas.is_some_and(|d| {
                !d.is_empty()
                    && self
                        .resultados
                        .get(g.recomendada)
                        .is_some_and(|r| d.contains(&r.clave()))
            })
        };
        // Hasta que contestan todas, la cifra baila. Y si no hay otra cosa, no hay de qué apartarlos.
        let parecidas = self
            .busqueda
            .as_ref()
            .filter(|b| b.dudosos > 0 && b.pendientes() == 0 && !b.solo_dudosos)
            .filter(|_| !self.resultados.is_empty())
            .map(|b| b.dudosos);
        // Sin nada publicado, que es lo corriente, no hay que mirar nada más.
        if !self.resultados.iter().any(|r| r.hit.source.es_plataforma()) {
            return self.con_las_del_primero(agrupar::lineas(
                &self.grupos,
                &self.obras_abiertas,
                |_| false,
                false,
                dudosa,
                parecidas,
                &self.fuentes_desplegadas,
            ));
        }
        let publicada = |g: &Obra| {
            self.resultados
                .get(g.recomendada)
                .is_some_and(|r| self.es_publicada(r))
        };
        let plegadas = self.plataformas_plegadas();
        self.con_las_del_primero(agrupar::lineas(
            &self.grupos,
            &self.obras_abiertas,
            publicada,
            plegadas,
            dudosa,
            parecidas,
            &self.fuentes_desplegadas,
        ))
    }

    /// De las copias que salen abiertas sin pedirlo, las primeras y cuántas quedan. Y con alguien mirando la lista, solo
    /// las que ya estaban.
    fn con_las_del_primero(&self, mut lineas: Vec<Linea>) -> Vec<Linea> {
        /// Con más, el segundo resultado quedaría fuera de la vista.
        const DE_ENTRADA: usize = 5;
        let suya = |g: usize| {
            let clave = self.grupos.get(g).map(|g| &g.clave);
            !self.primera.todas && clave.is_some() && clave == self.primera.clave.as_ref()
        };
        let abierta = lineas.iter().find_map(|&l| match l {
            Linea::Copia(g, _) if suya(g) => Some(g),
            _ => None,
        });
        if let Some(g) = abierta {
            let copias = |l: &Linea| matches!(l, Linea::Copia(otra, _) if *otra == g);
            let empieza = lineas.iter().position(copias).unwrap_or_default();
            let hay = lineas.iter().filter(|l| copias(l)).count();
            // Por una no se pone un botón.
            if hay > DE_ENTRADA + 1 {
                let faltan = Linea::MasCopias(g, hay - DE_ENTRADA);
                lineas.splice(empieza + DE_ENTRADA..empieza + hay, [faltan]);
            }
        }
        if let Some(quietas) = &self.primera.quietas {
            lineas.retain(|&l| {
                !matches!(l, Linea::Copia(..) | Linea::MasCopias(..))
                    || quietas.contains(&self.clave_de_linea(l))
            });
        }
        lineas
    }

    /// ¿El primero responde a lo buscado? No, si nada se llama así o si consta que es de otro año o de otra temporada.
    fn responde_el_primero(&self) -> bool {
        let Some(b) = self.busqueda.as_ref().filter(|b| !b.solo_dudosos) else {
            return false;
        };
        let primero = self.grupos.first();
        primero
            .and_then(|g| self.resultados.get(g.recomendada))
            .is_some_and(|r| !crate::consultor::consta_que_es_otra(r, &b.texto))
    }

    /// Las copias del primer resultado salen abiertas, si la persona no las ha plegado y es lo que buscaba: si no lo es,
    /// estorban para llegar a lo demás. Si llega otro mejor, son las suyas;
    /// con alguien mirando ya la lista, no se abre ni se cierra nada.
    fn abrir_la_primera(&mut self) {
        let mirando = self.primera.quietas.is_some()
            || self.fila_activa.is_some()
            || self.busqueda.as_ref().is_none_or(|b| b.sujeta);
        if mirando || !self.preferencias.copias_abiertas {
            return;
        }
        let ahora = self
            .grupos
            .first()
            .filter(|g| g.fuente.is_none() && g.copias.len() > 1 && !g.van_todas())
            .filter(|_| self.responde_el_primero())
            .map(|g| g.clave.clone());
        if ahora == self.primera.clave {
            return;
        }
        if let Some(antes) = self.primera.clave.take() {
            self.obras_abiertas.remove(&antes);
        }
        self.primera.todas = false;
        // La que ya había abierto la persona es suya: se queda entera.
        self.primera.clave = ahora.filter(|clave| self.obras_abiertas.insert(clave.clone()));
    }

    /// Las demás copias del primer resultado.
    pub fn ver_todas_las_copias(&mut self) {
        self.sin_viaje();
        self.primera.todas = true;
        let clave = self.primera.clave.clone();
        let primera = self
            .grupos
            .iter()
            .find(|g| Some(&g.clave) == clave.as_ref());
        // Lo que se pulsa desaparece: se queda en su obra.
        if self.fila_activa.is_some()
            && let Some(obra) = primera
        {
            self.fila_activa = Some(agrupar::clave_de_obra(obra));
        }
        self.rehacer_las_copias();
        self.validar_fila_activa();
    }

    /// Abrir o plegar es pedirlo: lo que esperaba a que nadie mirara sale ya.
    fn rehacer_las_copias(&mut self) {
        let quieta = self.primera.quietas.take().is_some();
        self.lineas = self.lineas_a_la_vista();
        if quieta {
            self.aquietar_las_copias();
        }
    }

    fn aquietar_las_copias(&mut self) {
        let copias = |l: &Linea| matches!(l, Linea::Copia(..) | Linea::MasCopias(..));
        let claves = self.lineas.iter().copied().filter(copias);
        self.primera.quietas = Some(claves.map(|l| self.clave_de_linea(l)).collect());
    }

    /// Abre o pliega «En plataformas».
    pub fn alternar_plataformas(&mut self) {
        self.plataformas_abiertas = Some(self.plataformas_plegadas());
        self.lineas = self.lineas_a_la_vista();
        self.validar_fila_activa();
    }

    /// Enseña todo lo de una fuente, o vuelve a dejar solo lo primero.
    pub fn desplegar_fuente(&mut self, fuente: SourceKind) {
        if !self.fuentes_desplegadas.remove(&fuente) {
            self.fuentes_desplegadas.insert(fuente);
        }
        self.lineas = self.lineas_a_la_vista();
        // Lo que se pulsa puede desaparecer: se queda en su cabecera.
        let cabecera = format!("fuente-{}", fuente.id());
        if self.fila_activa.as_deref() == Some(&format!("mas-de-{}", fuente.id())) {
            self.fila_activa = Some(cabecera);
        }
        self.validar_fila_activa();
    }

    /// Con «Reducir movimiento» las filas no viajan, y Rune no las lleva a su sitio hasta que se vuelve a montar la vista:
    /// se quedarían encima de lo que tienen debajo. Se ponen de una vez.
    pub(crate) fn sin_viaje(&mut self) {
        self.de_golpe |= self.oceano.quieto.get();
    }

    /// Enseña o recoge las copias de una obra.
    pub fn alternar_obra(&mut self, clave: &str) {
        self.sin_viaje();
        let recogida = self.obras_abiertas.remove(clave);
        if !recogida {
            self.obras_abiertas.insert(clave.to_owned());
        }
        // Plegar o abrir las del primero vale para las búsquedas que vengan.
        let es_la_primera = |g: &Obra| g.clave == clave && g.fuente.is_none() && !g.van_todas();
        if self.grupos.first().is_some_and(es_la_primera)
            && self.responde_el_primero()
            && self.preferencias.copias_abiertas == recogida
        {
            crate::runtime::preferir(self, |p| p.copias_abiertas = !recogida);
        }
        if self.primera.clave.as_deref() == Some(clave) {
            self.primera.todas = true;
        }
        // Si se estaba en una de sus copias, se queda en la obra.
        let en_una_copia = self
            .lineas
            .iter()
            .filter(|_| recogida)
            .find_map(|&linea| match linea {
                Linea::Copia(g, _) => {
                    let obra = self.grupos.get(g).filter(|g| g.clave == clave)?;
                    (self.fila_activa.as_deref() == Some(&self.clave_de_linea(linea)))
                        .then(|| agrupar::clave_de_obra(obra))
                }
                Linea::MasCopias(g, _) => {
                    let obra = self.grupos.get(g).filter(|g| g.clave == clave)?;
                    (self.fila_activa.as_deref() == Some(&self.clave_de_linea(linea)))
                        .then(|| agrupar::clave_de_obra(obra))
                }
                _ => None,
            });
        self.rehacer_las_copias();
        if en_una_copia.is_some() {
            self.fila_activa = en_una_copia;
        }
        self.validar_fila_activa();
    }

    /// Con qué se reconoce una línea de la lista de resultados.
    pub fn clave_de_linea(&self, linea: Linea) -> String {
        agrupar::clave_de_linea(&self.grupos, &self.resultados, linea)
    }

    /// Si la fila en la que se estaba ya no se ve, se vuelve a la primera. Y lo marcado que ya no se ve, se suelta.
    fn validar_fila_activa(&mut self) {
        if self.marcados.hay() {
            let siguen: HashSet<String> = self
                .lineas
                .iter()
                .map(|&linea| self.clave_de_linea(linea))
                .collect();
            self.marcados.al_cambiar(|clave| siguen.contains(clave));
        }
        if let Some(activa) = &self.fila_activa
            && !self
                .lineas
                .iter()
                .any(|&linea| *activa == self.clave_de_linea(linea))
        {
            self.fila_activa = None;
        }
    }

    /// La persona pide verlo ordenado con todo lo que hay: la lista vuelve a moverse una vez.
    pub fn soltar_orden(&mut self) {
        let marcadas: HashMap<String, String> = self
            .grupos
            .iter()
            .filter(|g| self.marcados.tiene(&agrupar::clave_de_obra(g)))
            .filter_map(|g| {
                let suya = self.resultados.get(g.recomendada)?;
                Some((agrupar::clave_fija(g).into_owned(), suya.clave()))
            })
            .collect();
        if let Some(busqueda) = &mut self.busqueda {
            busqueda.fijas.clear();
            busqueda.elegidas.clear();
            busqueda.marcadas = marcadas;
            busqueda.apartados.clear();
            busqueda.sin_filtrar = false;
        }
        self.primera.quietas = None;
        self.reordenar();
    }

    /// El puntero se mueve por la lista: se queda como está. Dice si aún se movía.
    pub fn sujetar_lista(&mut self) -> bool {
        let Some(b) = self
            .busqueda
            .as_mut()
            .filter(|b| !b.sujeta && b.fijas.is_empty() && !self.resultados.is_empty())
        else {
            return false;
        };
        b.sujeta = true;
        b.sin_filtrar = self.condiciones == Condiciones::NadieCumple;
        // Con un filtro solo se ven algunas. Fijándolas a ellas, al quitarlo se quedarían delante de las demás.
        let todas = std::mem::take(&mut b.por_fijar);
        b.fijas = if todas.len() > self.resultados.len() {
            todas
        } else {
            self.resultados.iter().map(Resultado::clave).collect()
        };
        let sin_filtro = !b.criba.puesta();
        let obra = self.entera.as_ref().filter(|_| sin_filtro);
        if let Some(obra) = obra.filter(|_| b.puestos.is_empty()) {
            b.puestos = crate::entera::puestos(obra);
        }
        self.aquietar_las_copias();
        // Lo que se esté ordenando aparte la movería.
        self.criterio += 1;
        self.reagrupar();
        true
    }

    /// El puntero ha salido de la lista: ya puede ponerse en su orden, sin que nadie esté a punto de pulsar.
    pub fn soltar_lista(&mut self) {
        let Some(b) = self.busqueda.as_mut().filter(|b| b.sujeta) else {
            return;
        };
        b.sujeta = false;
        if b.pendientes() > 0 && !b.esperada {
            b.puestos.clear();
        }
        if self.abierto.is_none() {
            self.soltar_orden();
        }
    }

    /// Enseña solo lo que consta en español, como si se hubiera escrito al buscar; otra vez, todo.
    pub fn alternar_espanol(&mut self) {
        let Some(b) = &mut self.busqueda else { return };
        b.filtros.idioma = match b.filtros.idioma.as_deref() {
            Some("es") => None,
            _ => Some("es".to_owned()),
        };
        b.filtros.relajados = false;
        b.lenguas = crate::entera::lenguas_pedidas(&b.texto, b.filtros.idioma.as_deref());
        self.soltar_orden();
    }

    /// Los primeros de la búsqueda en curso: los que caben en una respuesta del asistente.
    pub fn mejores(&self) -> Vec<Resultado> {
        self.cuatro_primeras().cloned().collect()
    }

    /// La recomendada de cada una de las cuatro primeras obras: lo que se ve arriba. Lo que cumple lo pedido ya
    /// va delante, y lo que no dice si lo cumple no se calla: quedarse solo con lo primero dejaba una fila de
    /// mil porque casi nadie escribe el idioma en el título.
    fn cuatro_primeras(&self) -> impl Iterator<Item = &Resultado> {
        self.grupos
            .iter()
            .filter_map(|g| self.resultados.get(g.recomendada))
            .take(4)
    }

    /// ¿Han llegado, para el mensaje `i`, mejores resultados de los que enseña?
    pub fn hay_mejores(&self, i: usize) -> bool {
        let Some(mensaje) = self.mensajes.get(i) else {
            return false;
        };
        let vigente = self.busqueda.as_ref().map(|b| b.id);
        !mensaje.resultados.is_empty()
            && mensaje.veredicto.is_none()
            && mensaje.busqueda.is_some()
            && mensaje.busqueda == vigente
            && !mensaje
                .resultados
                .iter()
                .map(Resultado::clave)
                .eq(self.cuatro_primeras().map(Resultado::clave))
    }

    /// Cambia los que enseña el mensaje `i` por los mejores de ahora, a petición de la persona.
    pub fn ver_mejores(&mut self, i: usize) {
        if self.hay_mejores(i) {
            let mejores = self.mejores();
            self.mensajes[i].resultados = mejores;
        }
    }

    /// Cómo ha quedado al cambiarlo desde la app.
    pub(crate) fn poner_al_iniciar(&mut self, estado: rune::LoginItemStatus) {
        self.al_iniciar_vez += 1;
        self.al_iniciar = Some(estado);
    }

    /// Cambia de sección; el mar de las pantallas vacías recibe un empujón.
    pub fn ir_a(&mut self, pantalla: Pantalla) {
        // Ir a otra sección es querer verla, no lo que la tapa.
        crate::reproduccion::apartar(self);
        if self.visor.abierto.is_some() {
            crate::visor::cerrar(self);
        }
        if self.pantalla != pantalla {
            // Abierta desde otra sección, no se queda esperando en Buscar.
            if self.ficha_sola() {
                self.abierto = None;
            }
            self.ficha_de_fuera = false;
            if self.pantalla == Pantalla::Descargas {
                self.soltar_ficha_de(Pantalla::Descargas);
                self.busca_en_descargas = false;
                crate::novedades::quitar_las_miradas(self);
            }
            if self.pantalla == Pantalla::Ajustes {
                crate::vista::ajustes::partes::guardar(self);
            }
            self.pantalla = pantalla;
            crate::vigilante::cambia(pantalla);
            self.casa.api_clave_a_la_vista = false;
            self.oceano.impulsar();
            if pantalla == Pantalla::Ajustes {
                // Lo que se buscó la otra vez tapaba todo lo demás.
                self.selectores.filtro = TextEdit::new("");
                self.selectores.partes.empezar();
                crate::la_vpn::mirar(self);
                crate::sistema::mirar_inicio_de_sesion(self);
                crate::sistema::mirar_permiso(self);
            }
            self.foco = match pantalla {
                Pantalla::Buscar => Some("consulta"),
                Pantalla::Asistente => Some("borrador"),
                _ => None,
            };
            if pantalla == Pantalla::Descargas {
                crate::avisos::visto_descargas(self);
            }
            crate::runtime::al_entrar(self);
        }
    }

    /// Abre la ficha de un resultado desde donde sea. En la conversación y en Descargas sale allí mismo, al lado o, si
    /// no cabe, en su sitio. Desde las demás secciones, en Buscar, y al cerrarla se vuelve.
    pub fn abrir_ficha(&mut self, r: &Resultado) {
        let aqui = matches!(
            self.pantalla,
            Pantalla::Buscar | Pantalla::Asistente | Pantalla::Descargas
        );
        if self.pantalla == Pantalla::Descargas {
            // La fila se queda mientras se esté aquí: si se fuera al pulsarla, no habría adónde volver.
            crate::novedades::mirada(self, &r.clave());
            if self.descarga_abierta.is_some() {
                crate::runtime::mirar(self, None);
            }
        } else {
            self.quitar_novedad(&r.clave());
        }
        if !aqui {
            if self.busqueda.is_none() {
                self.categoria = None;
            }
            self.ir_a(Pantalla::Buscar);
            self.foco = None;
        }
        // Pasar a otra de sus versiones no cambia de dónde se vino; pulsar otra de la lista, sí.
        self.ficha_de_fuera = !aqui || self.ficha_de_fuera && self.donde.con_la_ficha_sola();
        self.ficha_de = self.pantalla;
        self.ficha_en = None;
        self.abierto = Some(r.clone());
    }

    /// ¿Es esta la fila de la ficha que se ve? Por fuentes, la misma obra y hasta la misma copia salen en varios
    /// apartados: es la de aquel en el que se abrió y, si se llegó a ella de otra manera, la de su fuente.
    pub(crate) fn es_la_fila_de_la_ficha(&self, obra: &Obra, copia: Option<&Resultado>) -> bool {
        let Some(abierta) = self.ficha() else {
            return false;
        };
        let clave = abierta.clave();
        let la_tiene = || {
            obra.copias
                .iter()
                .filter_map(|&i| self.resultados.get(i))
                .any(|r| r.clave() == clave)
        };
        let por_fuentes = self.orden.derecho() == Orden::Fuente;
        let suya = match copia {
            Some(r) => r.clave() == clave,
            // Con sus copias a la vista, la marcada es la copia.
            None => {
                agrupar::clave_de(abierta) == obra.clave
                    && !self.obras_abiertas.contains(&obra.clave)
                    && (!por_fuentes || la_tiene())
            }
        };
        let apartado = self
            .ficha_en
            .filter(|&f| abierta.esta_en(f))
            .unwrap_or(abierta.hit.source);
        suya && obra.fuente.is_none_or(|f| f == apartado)
    }

    /// Lo mismo desde una fila que se pulsa entera. Pulsada fuera de su título no se lleva el teclado, y al cerrar la
    /// ficha no habría adónde devolverlo: se apunta que es a su título.
    pub(crate) fn abrir_ficha_de(&mut self, r: &Resultado, fila: &str) {
        self.abrir_ficha(r);
        self.ficha_desde = Some(format!("{fila}/abrir-ficha"));
    }

    /// El resultado cuya ficha se enseña donde se está. La abierta en otra sección la espera allí.
    pub fn ficha(&self) -> Option<&Resultado> {
        self.abierto
            .as_ref()
            .filter(|_| self.ficha_de == self.pantalla)
    }

    /// ¿Es de esta la ficha que se ve?
    pub fn es_la_ficha(&self, r: &Resultado) -> bool {
        self.ficha().is_some_and(|f| f.clave() == r.clave())
    }

    /// Cierra la que se abrió en esa sección. La de otra se queda.
    pub(crate) fn soltar_ficha_de(&mut self, pantalla: Pantalla) {
        if self.ficha_de == pantalla {
            self.abierto = None;
        }
    }

    /// ¿Se está en la ficha de algo que no se ha buscado ahora? No hay lista que poner a su lado.
    pub fn ficha_sola(&self) -> bool {
        self.pantalla == Pantalla::Buscar
            && self.ficha().is_some()
            && self.busqueda.is_none()
            && self.categoria.is_none()
    }

    /// ¿Se ha pedido la ficha entera, aunque quepa al lado de su lista?
    pub fn ficha_entera(&self) -> bool {
        self.entera_desde.is_some() && self.pantalla == Pantalla::Buscar && self.ficha().is_some()
    }

    /// Pone entera la ficha abierta. `desde_su_lado` si ya se veía junto a la lista: al volver, vuelve ahí. Donde no
    /// cabe al lado ya ocupa el panel.
    pub(crate) fn poner_entera(&mut self, desde_su_lado: bool) {
        let en_su_lista = self.pantalla == Pantalla::Buscar && self.busqueda.is_some();
        if en_su_lista && self.cabe_al_lado.get() && self.ficha().is_some() {
            self.entera_desde = Some(desde_su_lado);
        }
    }

    /// Deja la ficha entera otra vez al lado de la lista, si de ahí venía. Dice si lo ha hecho.
    pub(crate) fn encoger_la_ficha(&mut self) -> bool {
        let vuelve =
            self.ficha_entera() && self.cabe_al_lado.get() && self.entera_desde == Some(true);
        self.entera_desde = None;
        vuelve
    }

    /// El resultado de antes o el de después del que se mira, en el orden de la lista, y la clave de su fila.
    pub(crate) fn al_lado_de_la_ficha(&self, adelante: bool) -> Option<(&Resultado, String)> {
        let abierta = self.ficha()?;
        let suyo = |&linea: &Linea| match linea {
            Linea::Obra(g) => self.resultados.get(self.grupos.get(g)?.recomendada),
            // Las copias son la misma obra: se pasa a la siguiente.
            _ => None,
        };
        let obras: Vec<(&Resultado, Linea)> = self
            .lineas
            .iter()
            .filter_map(|l| Some((suyo(l)?, *l)))
            .collect();
        let clave = agrupar::clave_de(abierta);
        let i = obras
            .iter()
            .position(|(r, _)| agrupar::clave_de(r) == clave)?;
        let otro = if adelante {
            i.checked_add(1)
        } else {
            i.checked_sub(1)
        }?;
        let (r, linea) = obras.get(otro)?;
        Some((r, self.clave_de_linea(*linea)))
    }

    /// Pasa al de al lado sin cerrar la ficha. La fila en la que se está va con ella.
    pub(crate) fn pasar_ficha(&mut self, adelante: bool) -> bool {
        let Some((r, fila)) = self
            .al_lado_de_la_ficha(adelante)
            .map(|(r, f)| (r.clone(), f))
        else {
            return false;
        };
        self.abrir_ficha(&r);
        self.ficha_desde = Some(format!("{fila}/abrir-ficha"));
        self.fila_activa = Some(fila);
        self.sujetar_lista();
        true
    }

    /// Descargas de los motores y las recordadas, sin repetir: primero lo que está en marcha.
    pub fn filas(&self) -> Vec<Fila> {
        self.filas_hechas().to_vec()
    }

    /// Las mismas sin copiarlas, para lo que se pregunta en cada fotograma.
    pub(crate) fn filas_hechas(&self) -> std::rc::Rc<[Fila]> {
        crate::lista::filas(self)
    }

    /// Las junta y las ordena. Lo que se mire aquí tiene que estar en lo que compara [`crate::lista`].
    pub(crate) fn hacer_filas(&self) -> Vec<Fila> {
        // Casi siempre todas traen el suyo.
        let nombres_registro = std::cell::LazyCell::new(|| -> HashMap<&str, &str> {
            self.registro
                .iter()
                .filter(|d| !d.nombre.is_empty())
                .map(|d| (d.infohash.as_str(), d.nombre.as_str()))
                .collect()
        });
        let nombre_de = |infohash: &str, propio: &str| -> String {
            if !propio.is_empty() {
                propio.to_owned()
            } else {
                nombres_registro
                    .get(infohash)
                    .map_or_else(|| infohash.to_owned(), |&n| n.to_owned())
            }
        };
        let mut vistas: HashSet<&str> = HashSet::with_capacity(self.transferencias.len());
        let mut filas: Vec<Fila> =
            Vec::with_capacity(self.transferencias.len() + self.registro.len());
        for t in &self.transferencias {
            vistas.insert(t.infohash.as_str());
            filas.push(Fila::viva(
                t,
                nombre_de(&t.infohash, &t.nombre),
                self.puestos.contains(&t.infohash),
            ));
        }
        for d in &self.registro {
            if !vistas.insert(d.infohash.as_str()) {
                continue;
            }
            filas.push(Fila::guardada(
                d,
                nombre_de(&d.infohash, &d.nombre),
                self.puestos.contains(&d.infohash),
            ));
        }
        for f in &mut filas {
            f.espera_turno = self.esperan_turno.contains(&f.id);
            f.proyecto = self.preferencias.proyectos.get(&f.id).cloned();
            f.dice = self.como_se_llama(&f.id, &f.nombre, f.ruta.as_deref());
        }
        self.en_su_orden(&mut filas);
        filas
    }

    /// Como se enseñan: lo que baja, lo que espera, lo parado y lo terminado.
    pub(crate) fn en_su_orden(&self, filas: &mut [Fila]) {
        let turno: HashMap<&str, i64> = self
            .cola
            .iter()
            .zip(1..)
            .map(|(id, i)| (id.as_str(), i))
            .collect();
        filas.sort_by_cached_key(|f| {
            // Las que esperan van en el orden en que empezarán.
            let puesto = match f.estado {
                // Lo último que ha terminado, lo primero. De lo que no se sabe cuándo, detrás.
                _ if f.terminada() => self
                    .terminaron
                    .get(&f.id)
                    .map_or(i64::MAX, |cuando| -cuando),
                EstadoDescarga::EnCola => turno.get(f.id.as_str()).copied().unwrap_or(0),
                _ => 0,
            };
            let peso = match f.estado {
                _ if f.terminada() => 3u8,
                EstadoDescarga::Descargando => 0,
                EstadoDescarga::EnCola | EstadoDescarga::Error => 1,
                EstadoDescarga::Pausada | EstadoDescarga::Completada => 2,
            };
            (peso, puesto, f.nombre.to_lowercase())
        });
    }

    /// Cómo se llama una descarga, para enseñarla; `nombre` es el que se guardó de ella, por si ya no
    /// está en la lista.
    pub(crate) fn titulo_de(&self, id: &str, nombre: &str) -> String {
        if self.puestos.contains(id) {
            return crate::formato::titulo(nombre);
        }
        if let Some(proyecto) = self.preferencias.proyectos.get(id) {
            return proyecto.clone();
        }
        let ruta = self
            .transferencias
            .iter()
            .find(|t| t.infohash == id)
            .and_then(|t| t.ruta.as_ref().map(|r| r.to_string_lossy().into_owned()))
            .or_else(|| {
                let d = self.registro.iter().find(|d| d.infohash == id)?;
                d.ruta.clone()
            });
        self.titulo_aparte(id, nombre, ruta.as_deref())
            .unwrap_or_else(|| crate::obra::de_descarga(id, nombre, ruta.as_deref()))
    }

    /// Como [`Self::titulo_de`]; de una canción, el título que lleva escrito, si se ha leído.
    pub(crate) fn titulo_dicho(&self, id: &str, nombre: &str) -> String {
        let fila = self.fila_por_id(id).filter(|_| self.se_escucha(id));
        let dentro = fila.and_then(|f| self.lo_que_dice(f.ruta.as_deref()));
        dentro.unwrap_or_else(|| self.titulo_de(id, nombre))
    }

    /// ¿Es de escuchar, y no de ver?
    pub(crate) fn se_escucha(&self, id: &str) -> bool {
        self.fila_por_id(id)
            .is_some_and(|f| crate::encargo::clase(self, &f) == "audio")
    }

    /// Da por llegado lo que ya lo está. Devuelve si hay que volver a pintarlo.
    pub(crate) fn acabar_pasos(&mut self, ahora: f64, tx: &mut rune::Tx) -> bool {
        let (en_portada, mut paso) = self.en_portada.get();
        let mut llega = paso.avanzar(ahora);
        self.en_portada.set((en_portada, paso));
        let mut quedan = paso.en_curso();
        for (_, paso) in self.mudanzas.get_mut().values_mut() {
            llega |= paso.avanzar(ahora);
            quedan |= paso.en_curso();
        }
        if quedan {
            // Sin nada más moviéndose no habría un fotograma que lo acabara.
            tx.wake_after(std::time::Duration::from_secs_f64(Paso::DURA));
        }
        llega
    }

    /// ¿Hay alguno que `poll` aún no haya visto salir?
    pub(crate) fn sale_algo(&self) -> bool {
        self.en_portada.get().1 == Paso::Sale
            || self
                .mudanzas
                .borrow()
                .values()
                .any(|(_, p)| *p == Paso::Sale)
    }

    /// Busca una descarga concreta sin construir ni ordenar toda la lista.
    pub(crate) fn fila_por_id(&self, id: &str) -> Option<Fila> {
        let suyo = self.puestos.contains(id);
        let mut fila = if let Some(t) = self.transferencias.iter().find(|t| t.infohash == id) {
            Fila::viva(t, self.nombre(&t.infohash, &t.nombre), suyo)
        } else {
            let d = self.registro.iter().find(|d| d.infohash == id)?;
            Fila::guardada(d, self.nombre(&d.infohash, &d.nombre), suyo)
        };
        fila.espera_turno = self.esperan_turno.contains(id);
        fila.proyecto = self.preferencias.proyectos.get(id).cloned();
        fila.dice = self.como_se_llama(&fila.id, &fila.nombre, fila.ruta.as_deref());
        Some(fila)
    }

    /// Cómo se llama algo cuyo archivo no lo dice.
    fn como_se_llama(&self, id: &str, nombre: &str, ruta: Option<&str>) -> Option<String> {
        self.lo_corregido(ruta)
            .or_else(|| self.en_la_biblioteca(ruta).cloned())
            .or_else(|| self.preferencias.tarjetas.get(id).cloned())
            .or_else(|| self.lo_que_dice(ruta))
            .or_else(|| self.titulo_aparte(id, nombre, ruta))
    }

    /// El título que la persona le ha puesto a una canción.
    fn lo_corregido(&self, ruta: Option<&str>) -> Option<String> {
        let i = self.musica.indice.en(std::path::Path::new(ruta?))?;
        let suyo = self.musica.fichas.get(i)?.propio.titulo.as_ref()?;
        Some(suyo.trim().to_owned()).filter(|t| !t.is_empty())
    }

    /// El que tiene en la Biblioteca un libro: el de su tarjeta o el que le haya puesto la persona.
    fn en_la_biblioteca(&self, ruta: Option<&str>) -> Option<&String> {
        self.biblioteca.libros().get(std::path::Path::new(ruta?))
    }

    /// El que tiene en la Biblioteca un libro. Si no se ha leído, el de su tarjeta o, de lo que se descargó antes de que se
    /// guardara, el del resultado que se pidió, si el nombre del archivo no se le parece en nada.
    fn titulo_aparte(&self, id: &str, nombre: &str, ruta: Option<&str>) -> Option<String> {
        let pedido = || {
            let pedido = self.preferencias.titulos.get(id)?;
            (!crate::obra::se_parecen(nombre, pedido)).then_some(pedido)
        };
        self.en_la_biblioteca(ruta)
            .or_else(|| self.preferencias.tarjetas.get(id))
            .or_else(pedido)
            .cloned()
    }

    /// El título que lleva escrito una canción, con lo que haya corregido la persona. De lo demás, nada.
    fn lo_que_dice(&self, ruta: Option<&str>) -> Option<String> {
        let ruta = std::path::Path::new(ruta?);
        let i = self.musica.indice.en(ruta)?;
        let c = self.musica.fichas.get(i)?;
        let dentro = c.propio.titulo.as_ref().or(c.e.as_ref()?.titulo.as_ref())?;
        Some(dentro.trim().to_owned()).filter(|t| !t.is_empty())
    }

    /// Cómo se llama un archivo de una descarga: lo mismo que ella si es lo único que trae, y si no, él.
    /// `archivos` son los de la descarga, si se saben.
    pub(crate) fn titulo_de_archivo(
        &self,
        id: &str,
        ruta: &std::path::Path,
        archivos: &[undaload_engines::detalle::Archivo],
    ) -> String {
        use crate::obra::{Vino, de_archivo, de_descarga};
        use crate::reproduccion::{es_muestra, es_video};
        let dice = self.lo_que_dice(ruta.to_str());
        let Some(fila) = self.fila_por_id(id) else {
            if id.starts_with("video:") {
                let nombre = ruta.file_stem().unwrap_or_default().to_string_lossy();
                return de_descarga(id, &nombre, None);
            }
            let llego = undaload_sources::archivo::carpeta_de_llegada(ruta);
            let carpeta = llego.and_then(|c| c.file_name()?.to_str());
            return de_archivo(
                ruta,
                carpeta.map_or(Vino::NoSeSabe, Vino::ConOtras),
                dice.as_deref(),
            );
        };
        let videos = archivos
            .iter()
            .filter(|a| a.elegido && es_video(&a.ruta) && !es_muestra(&a.ruta))
            .count();
        // Sin saber qué trae, lo es si la descarga es ese archivo.
        let es_ella = archivos.is_empty() && fila.ruta.as_deref().is_some_and(|r| *ruta == *r);
        let solo = es_ella || videos == 1 && es_video(ruta) && !es_muestra(ruta);
        let es_parte = || crate::continuar::identificar(ruta).parte.is_some();
        if solo && (fila.con_su_nombre || !es_parte()) {
            return fila.titulo();
        }
        let vino = if solo {
            Vino::Solo(&fila.nombre)
        } else {
            Vino::ConOtras(&fila.nombre)
        };
        de_archivo(ruta, vino, dice.as_deref())
    }

    /// Un magnet recién añadido aún no tiene nombre en el motor.
    fn nombre(&self, infohash: &str, propio: &str) -> String {
        if !propio.is_empty() {
            return propio.to_owned();
        }
        self.registro
            .iter()
            .find(|d| d.infohash == infohash && !d.nombre.is_empty())
            .map_or_else(|| infohash.to_owned(), |d| d.nombre.clone())
    }

    /// Descarga que corresponde a un resultado, si ya se añadió.
    pub fn descarga_de(&self, resultado: &Resultado) -> Option<Fila> {
        if let Some(proyecto) = &resultado.proyecto {
            return self.descarga_de_proyecto(&resultado.clave(), proyecto);
        }
        if let Some(partida) = resultado.partida() {
            return self.fila_por_id(&crate::jugar::id_de(partida)?);
        }
        let id = match (&resultado.hit.infohash, &resultado.hit.descarga_directa) {
            // El de un híbrido encontrado por su magnet v2 no se sabe hasta que lo dice el motor.
            (Some(hash), _) => self
                .bajados
                .get(&resultado.clave())
                .cloned()
                .unwrap_or_else(|| hash.to_hex()),
            // Con huella publicada el identificador la incluye.
            (None, Some(url)) => self
                .bajados
                .get(&resultado.clave())
                .cloned()
                .unwrap_or_else(|| {
                    let huella = resultado.hit.procedencia.huella.as_deref();
                    undaload_engines::directa::id_con_huella(url, huella)
                }),
            (None, None) if let Some(huella) = resultado.hash_ed2k() => huella.to_ascii_lowercase(),
            // El archivo no se conoce hasta pedirlo: vale lo que dijo el motor al aceptarlo. De un
            // vídeo se sabe además por su página, también tras volver a abrir la app.
            (None, None) => self.bajados.get(&resultado.clave()).cloned().or_else(|| {
                let pagina = crate::consultor::pagina_de_video(&resultado.hit)?;
                Some(undaload_engines::video::id_para(pagina, Default::default()))
            })?,
        };
        self.fila_por_id(&id)
    }

    /// Lo que se haya bajado de un proyecto: el programa antes que el código.
    fn descarga_de_proyecto(&self, clave: &str, proyecto: &Proyecto) -> Option<Fila> {
        let version = match self.versiones.get(clave) {
            Some(Some(Ok(v))) => v.as_ref(),
            _ => None,
        };
        // De un modelo, el que conviene ahora o el que se bajaba antes sin mirar la memoria.
        let modelo = version.and_then(|v| crate::programas::de_modelo(self, proyecto, v));
        let modelo = modelo.and_then(|e| e.archivos.into_iter().next());
        let del_mac = version.and_then(|v| abierto::para_este_mac(proyecto, v));
        let codigo = abierto::codigo_fuente(proyecto, version);
        let ids = modelo
            .as_ref()
            .into_iter()
            .chain(del_mac)
            .chain(codigo.as_ref())
            .map(|a| undaload_engines::directa::id_con_huella(&a.url, a.sha256.as_deref()))
            .chain(self.bajados.get(clave).cloned());
        ids.into_iter().find_map(|id| self.fila_por_id(&id))
    }

    /// ¿Ha salido de una búsqueda de contenido para adultos?
    pub(crate) fn es_de_busqueda_de_adultos(&self, clave: &str) -> bool {
        self.busqueda.as_ref().is_some_and(|b| {
            (b.categoria == Some(Category::Adult) || undaload_sources::rank::pide_adultos(&b.texto))
                && self.resultados.iter().any(|r| r.clave() == clave)
        })
    }

    /// ¿Ha salido de una búsqueda que, sin pedirlo, daba sobre todo contenido para adultos? Lo que tiene una clase
    /// propia, como un disco o un libro, no lo es por eso.
    pub(crate) fn sale_entre_los_de_adultos(&self, r: &Resultado) -> bool {
        /// Con menos, uno suelto ya sería la mayoría.
        const POCOS: usize = 5;
        let Some(b) = &self.busqueda else {
            return false;
        };
        let puede = matches!(
            r.hit.category,
            Category::Movies | Category::Tv | Category::Otros
        );
        if !puede || !self.resultados.iter().any(|x| x.clave() == r.clave()) {
            return false;
        }
        // Un torrent que dan cinco fuentes es uno.
        let de_adultos: HashMap<String, bool> = b
            .brutos
            .iter()
            // Sus webs solo tienen de eso: que contesten no dice nada de lo que dan las demás.
            .filter(|x| !x.hit.source.es_de_adultos())
            .map(|x| (x.clave(), x.hit.category == Category::Adult))
            .collect();
        let suyos = de_adultos.values().filter(|a| **a).count();
        suyos >= POCOS && suyos * 2 > de_adultos.len()
    }

    /// ¿Ha salido de una búsqueda hecha en privado?
    pub(crate) fn es_de_busqueda_privada(&self, clave: &str) -> bool {
        self.busqueda.as_ref().is_some_and(|b| b.privada)
            && self.resultados.iter().any(|r| r.clave() == clave)
    }

    /// Una novedad deja de serlo al verla o al bajarla.
    pub fn quitar_novedad(&mut self, clave: &str) {
        crate::novedades::quitar(self, clave);
    }

    /// La onda que confirma que algo ha empezado.
    pub(crate) fn estallar(&mut self) {
        self.brillos.estallar(None);
    }

    /// Bytes por segundo que están entrando ahora mismo.
    pub fn velocidad(&self) -> u64 {
        let bajando = |t: &&Transferencia| t.estado == EstadoDescarga::Descargando;
        let suyas = self.transferencias.iter().filter(bajando);
        suyas.filter_map(|t| t.velocidad).sum()
    }

    /// Lo mismo, escrito. Sin poder leer la lista no se sabe, y un cero sería mentira.
    pub fn velocidad_dicha(&self) -> String {
        if self.lista_fallo.is_some() {
            "—".to_owned()
        } else {
            crate::formato::velocidad(self.velocidad())
        }
    }

    /// Añade la velocidad actual a la curva; al quedarse sin descargas la curva se vacía.
    pub fn muestrear(&mut self) {
        let bajando = self
            .transferencias
            .iter()
            .any(|t| t.estado == EstadoDescarga::Descargando);
        if !bajando {
            self.velocidades.clear();
            return;
        }
        if self.velocidades.len() == MUESTRAS {
            self.velocidades.pop_front();
        }
        self.velocidades.push_back(self.velocidad() as f32);
        self.muestra_nueva = true;
    }

    /// Desliza la curva de velocidad de una muestra a la siguiente, para que fluya en vez de
    /// saltar una vez por segundo. Devuelve si aún se mueve.
    #[must_use]
    pub fn deslizar(&mut self, ahora: f64) -> bool {
        if std::mem::take(&mut self.muestra_nueva) {
            self.ultima_muestra = Some(ahora);
        }
        let Some(desde) = self.ultima_muestra else {
            return false;
        };
        let avance = (ahora - desde).clamp(0.0, 1.0) as f32;
        if self.velocidades.is_empty() || avance >= 1.0 {
            self.ultima_muestra = None;
        }
        self.desliz.set([-avance * self.paso_curva.get(), 0.0]);
        self.ultima_muestra.is_some()
    }

    /// Descargas en marcha, contando las que aún se están añadiendo.
    pub fn activas(&self) -> usize {
        let bajando = self
            .transferencias
            .iter()
            .filter(|t| t.estado == EstadoDescarga::Descargando)
            .count();
        bajando + self.altas.values().filter(|a| a.fallo.is_none()).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_libro_cuadra_con_los_filtros_puestos() {
        let fila = |titulo: &str, clase: &str, licencia: Option<&str>| {
            let mut r =
                crate::escenas::resultado(titulo, SourceKind::AmbientCg, Category::Recursos, 0, 0);
            r.hit.category_code = Some(clase.to_owned());
            r.hit.procedencia.licencia = licencia.map(str::to_owned);
            r
        };
        let brutos = vec![
            fila("madera clara", "textura", Some("CC0-1.0")),
            fila("madera sin decir", "textura", None),
            fila("madera de luz", "hdri", Some("CC0-1.0")),
        ];
        let mut llegadas = crate::embudo::Libro::default();
        llegadas.de(SourceKind::AmbientCg).llegaron = brutos.len();
        let mut s = State {
            busqueda: Some(Busqueda {
                texto: "madera".to_owned(),
                categoria: Some(Category::Recursos),
                brutos,
                llegadas,
                ..Busqueda::default()
            }),
            ..State::default()
        };
        let cuenta = |s: &State| {
            let libro = crate::embudo::de(s.busqueda.as_ref().expect("búsqueda"));
            let (_, c) = libro.cuentas().next().expect("una fuente");
            assert!(c.cuadra(), "{c:?}");
            (c.ensenadas, c.filtradas, s.facetas.total)
        };
        s.reordenar();
        assert_eq!(cuenta(&s), (3, 0, 3));
        s.cribar(crate::criba::Por::Licencia, |c| c.con_licencia = true);
        assert_eq!(cuenta(&s), (2, 1, 3));
        s.recurso = Some(Recurso::Textura);
        s.reordenar();
        assert_eq!(cuenta(&s), (1, 2, 2));
    }

    #[test]
    fn la_fila_de_una_descarga_con_huella_publicada_se_reconoce() {
        let url = "https://ejemplo.org/app.apk";
        let huella = "a".repeat(64);
        let mut r = crate::escenas::resultado("App", SourceKind::Fdroid, Category::Android, 0, 0);
        r.hit.infohash = None;
        r.hit.descarga_directa = Some(url.to_owned());
        r.hit.procedencia.huella = Some(huella.clone());
        let id = undaload_engines::directa::id_con_huella(url, Some(&huella));
        let mut s = State {
            transferencias: vec![transferencia(&id, EstadoDescarga::Completada)],
            ..State::default()
        };
        assert_eq!(s.descarga_de(&r).map(|f| f.id), Some(id));
        s.transferencias.clear();
        assert!(s.descarga_de(&r).is_none());
    }

    fn transferencia(id: &str, estado: EstadoDescarga) -> Transferencia {
        Transferencia {
            infohash: id.into(),
            nombre: String::new(),
            progreso: 10.0,
            estado,
            tamano: None,
            motor: EngineKind::Rqbit,
            velocidad: None,
            restante: None,
            ruta: None,
            subida: None,
            subido: None,
            pares: None,
            comprobando: false,
        }
    }

    fn terminada(id: &str, nombre: &str) -> Transferencia {
        Transferencia {
            infohash: id.into(),
            nombre: nombre.into(),
            progreso: 100.0,
            estado: EstadoDescarga::Completada,
            tamano: Some(10),
            motor: EngineKind::Rqbit,
            velocidad: Some(7_400_000),
            restante: None,
            ruta: None,
            subida: None,
            subido: None,
            pares: None,
            comprobando: false,
        }
    }

    /// Lo que acababa de terminar salía el último, debajo de lo de hace días: iban por orden alfabético.
    #[test]
    fn lo_ultimo_que_termina_va_arriba() {
        let mut s = State {
            transferencias: vec![
                terminada("a", "Anteayer"),
                terminada("b", "Barcos sin fecha"),
                terminada("m", "Música de ayer"),
                terminada("s", "Sintel"),
            ],
            ..State::default()
        };
        s.terminaron = [("a", 100), ("m", 200), ("s", 300)]
            .map(|(id, cuando)| (id.to_owned(), cuando))
            .into();
        let orden = |s: &State| -> Vec<String> { s.filas().into_iter().map(|f| f.id).collect() };
        assert_eq!(orden(&s), ["s", "m", "a", "b"]);
        // Lo que está en marcha sigue antes que lo terminado, y la cola en su orden.
        for (i, estado) in [(0, EstadoDescarga::EnCola), (2, EstadoDescarga::EnCola)] {
            s.transferencias[i].estado = estado;
            s.transferencias[i].progreso = 0.0;
        }
        s.cola = vec!["m".into(), "a".into()];
        assert_eq!(orden(&s), ["m", "a", "s", "b"]);
    }

    /// «Bajando a 7,4 MB/s» con todo terminado: el motor da la media de los últimos segundos.
    #[test]
    fn sin_nada_que_baje_la_velocidad_es_cero() {
        let mut s = State {
            transferencias: vec![terminada("s", "Sintel")],
            ..State::default()
        };
        assert_eq!(s.velocidad(), 0);
        let mut otra = terminada("o", "Otra");
        otra.estado = EstadoDescarga::Descargando;
        otra.progreso = 20.0;
        otra.velocidad = Some(1_000_000);
        s.transferencias.push(otra);
        assert_eq!(s.velocidad(), 1_000_000);
    }

    /// El reproductor decía «Canon in D Major» y Descargas, el nombre del archivo.
    #[test]
    fn una_cancion_se_llama_en_descargas_como_dice_por_dentro() {
        use undaload_engines::musica::{Cancion, Etiquetas, Pieza};
        let ruta = "/m/musica-Kevin-MacLeod-Canon-in-D-Major.mp3";
        let mut s = State {
            transferencias: vec![Transferencia {
                ruta: Some(ruta.into()),
                ..terminada("k", "musica-Kevin-MacLeod-Canon-in-D-Major.mp3")
            }],
            ..State::default()
        };
        let limpio = s.filas()[0].titulo();
        assert!(!limpio.contains("musica-"), "{limpio}");
        let suya = Cancion {
            pieza: Pieza {
                ruta: ruta.into(),
                ..Pieza::default()
            },
            e: Some(Etiquetas {
                titulo: Some("Canon in D Major".into()),
                ..Etiquetas::default()
            }),
            ..Cancion::default()
        };
        s.musica.fichas = vec![suya.into()];
        crate::musica::agrupar_ya(&mut s);
        assert_eq!(s.filas()[0].titulo(), "Canon in D Major");
        assert_eq!(
            s.fila_por_id("k").expect("está").titulo(),
            "Canon in D Major"
        );
    }

    #[test]
    fn las_filas_unen_motor_y_registro_sin_repetir() {
        let registro = |id: &str, nombre: &str| Descarga {
            infohash: id.into(),
            nombre: nombre.into(),
            motor: EngineKind::Rqbit,
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: None,
            ruta: None,
        };
        let s = State {
            transferencias: vec![transferencia("aa", EstadoDescarga::Descargando)],
            registro: vec![registro("aa", "Con nombre"), registro("bb", "Antigua")],
            ..State::default()
        };
        let filas = s.filas();
        assert_eq!(filas.len(), 2);
        assert_eq!(filas[0].nombre, "Con nombre", "el nombre sale del registro");
        assert!(filas[0].viva);
        assert!(!filas[1].viva);
        assert_eq!(s.activas(), 1);
    }

    #[test]
    fn cuando_no_queda_ni_un_segundo_no_se_anuncia() {
        let mut s = State::default();
        let mut casi = transferencia("a", EstadoDescarga::Descargando);
        casi.restante = Some(0);
        let mut otra = transferencia("b", EstadoDescarga::Descargando);
        otra.restante = Some(12);
        s.transferencias = vec![casi, otra];
        let restante = |id: &str| {
            s.filas()
                .into_iter()
                .find(|f| f.id == id)
                .expect("fila")
                .restante
        };
        assert_eq!(restante("a"), None);
        assert_eq!(restante("b"), Some(12));
    }

    /// Tras reabrir no queda memoria de lo que se pidió, pero su enlace lleva la huella.
    #[test]
    fn lo_bajado_de_ed2k_se_reconoce_en_los_resultados() {
        let huella = "ab".repeat(16);
        let mut r = crate::escenas::resultado("x", SourceKind::Ed2k, Category::Otros, 1, 1);
        r.hit.infohash = None;
        r.hit.magnet = Some(format!("ed2k://|file|x|6|{}|/", huella.to_uppercase()));
        let mut s = State::default();
        assert!(s.descarga_de(&r).is_none());
        s.registro.push(Descarga {
            infohash: huella.clone(),
            nombre: "otro nombre".into(),
            motor: EngineKind::Amule,
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: Some(6),
            ruta: None,
        });
        assert_eq!(s.descarga_de(&r).expect("la tiene").id, huella);
    }
}
