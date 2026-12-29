//! Lo que se dicen la app y el navegador: una línea de JSON cada vez, por su entrada y su salida.

use std::fmt;
use std::io::{self, BufRead, Read as _, Write};
use std::path::PathBuf;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use undaload_cuenta::Galleta;

use crate::pagina::{Asa, Elemento, Hecho, Mirada, Probado, Texto};
use crate::puerta::Puerta;
use crate::router::{Encargo, Puerto, Sobra};

/// Lo más que mide una línea. Lo que más ocupa es el texto de una página para el asistente.
pub const MAX_LINEA: u64 = 4 * 1024 * 1024;

/// Por dónde sale el navegador. Lo pone la app.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Camino {
    /// Dónde escucha el intermediario, en `127.0.0.1`.
    pub puerto: u16,
    /// Sin ella no deja pasar: que otro programa de este Mac no salga por la VPN ni por Tor de la persona.
    pub clave: String,
    /// Por dónde va, para enseñarlo.
    pub por: Por,
}

// Con la clave se sale por la VPN de la persona: no puede acabar en un registro por escribirla con `{:?}`.
impl fmt::Debug for Camino {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Camino")
            .field("puerto", &self.puerto)
            .field("por", &self.por)
            .finish_non_exhaustive()
    }
}

/// Un usuario y su clave, de los que ha guardado la persona. Los pone la app en su sitio; quien piensa no los ve.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Credencial {
    /// Vacío si solo hay clave.
    pub usuario: String,
    pub clave: String,
}

// Ni el usuario: quién es la persona en una web tampoco es para un registro.
impl fmt::Debug for Credencial {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Credencial(…)")
    }
}

/// Cómo se va por el router.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Como {
    /// La app tiene su clave: se le pide al llegar a ella.
    pub con_clave: bool,
    /// Lo ha pedido el asistente y la persona ya ha dicho que sí: se mueve, rellena y guarda sola, y si no puede seguir lo
    /// dice en vez de esperar.
    pub encargado: bool,
    /// La persona solo quiere abrirlo: sin guía delante, y sin mirar ni tocar nada.
    #[serde(default)]
    pub a_solas: bool,
}

/// Por qué se ha quedado ahí yendo encargada.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Parado {
    /// Pide la clave y no hay, o la que hay no vale.
    Clave,
    /// La clave vale, y aun así la vuelve a pedir una y otra vez.
    Caduca,
    /// Hay que decir cuál es este Mac, o encender algo.
    Elegir,
    /// El puerto lo tiene otro aparato.
    Ocupado(Puerto),
    /// Se ha mandado guardar y no sale en la lista.
    SinGuardar,
    /// La página pregunta algo que no es seguir ni guardar.
    Pregunta,
    /// No se reconoce la página.
    Perdida,
    /// El router no contesta o no se puede abrir.
    NoAbre,
    /// La persona ha tocado la página: sigue ella.
    SigueElla,
}

/// Por dónde va lo que se navega.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Por {
    /// La conexión de siempre.
    Normal,
    /// La VPN elegida en Ajustes.
    Vpn(String),
    /// El proxy de la persona.
    Proxy,
    /// Tor, con la búsqueda privada.
    Tor,
}

/// Cómo va Tor. Hasta que está listo no se abre ninguna página, y se dice por qué.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tor {
    /// Entrando, y cuánto lleva, de cien.
    Conectando(u8),
    Listo,
    /// Se ha cortado o no ha entrado a la primera, y lo está volviendo a intentar.
    Volviendo,
    /// No puede, y por qué. Se sigue intentando.
    No(String),
    /// Se ha dado por perdido, y se está diciendo: no se abre nada hasta que haya dado tiempo a leerlo.
    Avisando,
    /// La persona prefiere esperar a que vuelva.
    Esperando,
    /// Ya se ha avisado: se sigue por la conexión normal, con una sesión nueva y vacía, hasta que vuelva.
    Normal,
}

/// Una plataforma en la que se puede entrar con la cuenta de uno, con su sesión aparte. De la clave de su API, que es
/// otra cosa, el navegador no sabe nada.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlataformaWeb {
    Civitai,
    HuggingFace,
}

impl PlataformaWeb {
    /// ¿Es una página suya, y cifrada? Cuentan sus subdominios; los que se le parecen, no.
    #[must_use]
    pub fn admite(self, url: &str) -> bool {
        let Ok(url) = url::Url::parse(url) else {
            return false;
        };
        if url.scheme() != "https" {
            return false;
        }
        let Some(host) = url.host_str() else {
            return false;
        };
        let suyo = match self {
            Self::Civitai => "civitai.com",
            Self::HuggingFace => "huggingface.co",
        };
        host.strip_suffix(suyo)
            .is_some_and(|antes| antes.is_empty() || antes.ends_with('.'))
    }

    /// El de su almacén en WebKit. No se cambian: la sesión guardada se perdería.
    pub(crate) const fn almacen(self) -> &'static str {
        match self {
            Self::Civitai => "C477A1D1-7A43-4E17-93AA-3C2A736BD884",
            Self::HuggingFace => "B5A29D5C-3C76-4B77-943A-79F76A72CC60",
        }
    }

    /// Con qué nombre sale por el intermediario: así no comparte camino con las demás.
    #[must_use]
    pub const fn quien(self) -> &'static str {
        match self {
            Self::Civitai => "civitai",
            Self::HuggingFace => "huggingface",
        }
    }

    /// Cómo se llama.
    #[must_use]
    pub const fn nombre(self) -> &'static str {
        match self {
            Self::Civitai => "Civitai",
            Self::HuggingFace => "Hugging Face",
        }
    }
}

/// Una fuente de la persona, con un almacén de `WebKit` para ella sola. El número lo da la app y no cambia: con otro, la
/// sesión guardada se perdería.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Fuente(pub [u8; 16]);

impl Fuente {
    /// El de su almacén, escrito como los quiere macOS.
    pub(crate) fn almacen(self) -> String {
        let mut letras = String::new();
        for (i, b) in self.0.iter().enumerate() {
            if matches!(i, 4 | 6 | 8 | 10) {
                letras.push('-');
            }
            letras.push_str(&format!("{b:02X}"));
        }
        letras
    }

    /// Con qué nombre sale por el intermediario: por Tor, cada una por su camino.
    #[must_use]
    pub fn quien(self) -> String {
        format!("fuente-{}", self.almacen())
    }
}

/// Para qué se abre la web de una fuente.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Para {
    /// Poner la cuenta.
    Entrar,
    /// Pasar la comprobación de que quien entra es una persona.
    Comprobar,
}

/// Se va a entrar en una fuente. Lo que se escriba allí lo escribe la persona, y no lo ve nadie más.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnFuente {
    pub fuente: Fuente,
    /// La página por la que se entra.
    pub url: String,
    /// De quién son las galletas que se le dan a la app: «https://foro.example».
    pub origen: String,
    /// Cómo la llama la persona.
    pub nombre: String,
    pub para: Para,
}

/// Con qué sesión se abre una página.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Entra {
    /// Con la del navegador, que recuerda dónde ha entrado la persona.
    #[default]
    Suya,
    /// Con ninguna, y sin dejar rastro al cerrarla: así se abre lo que se mira desde una ficha.
    SinRastro,
    /// Con la que tiene la persona en esa plataforma, que va aparte de las demás. Por Tor, con ninguna.
    Con(PlataformaWeb),
    /// Con la de esa fuente. El asistente no entra en ella. Por Tor, con ninguna que se guarde.
    Fuente(Fuente),
    /// Por Tor y con ninguna, porque la corta el operador.
    PorTor,
}

/// Qué pasa con una página que no se ha abierto y puede que la corte el operador.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Corte {
    /// Lo parece, y se está probando por Tor.
    Probando,
    /// La corta: se abre por Tor.
    PorTor,
    /// Lo parece, y la persona no ha dicho aún si las quiere por Tor.
    Preguntar,
    /// La corta, y Tor no puede, con por qué.
    TorNoPuede(String),
    /// No es cosa del operador, o la persona no quiere.
    No,
}

/// Cómo se ve, igual que la app.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Aspecto {
    pub tema: String,
    pub identidad: String,
    /// Si es uno de la persona, su archivo entero: el navegador no mira en los datos de la app.
    pub suyo: String,
    pub transparencia: f32,
    pub densidad: String,
    pub letra: String,
    pub efectos: String,
}

/// Lo que la app le pide.
#[expect(
    clippy::large_enum_variant,
    reason = "van de una en una y no se guardan"
)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Orden {
    /// Lo primero, una sola vez.
    Empezar(Box<Empezar>),
    /// Abrir una página en otra pestaña y ponerse delante.
    Abrir(String),
    /// Lo mismo, con otra sesión que la suya.
    AbrirCon(String, Entra),
    /// Abrir una web en la que se entra, sin dejar rastro, y que al acabar manda a `vuelta`: ahí espera la app, y se le
    /// cuenta con [`Aviso::Vuelve`]. Cada página espera la suya.
    AbrirParaEntrar { url: String, vuelta: String },
    /// Abrir la web de una fuente para que la persona entre en ella.
    EntrarEnFuente(EnFuente),
    /// La persona tiene que pasar algo: su cuenta, o la comprobación de que es una persona. En esa dirección o, sin ella, en
    /// la página que tiene delante. Se contesta con [`Aviso::HaPasado`] y ese número.
    QuePaseElla {
        numero: u64,
        url: Option<String>,
        para: Puerta,
    },
    /// Borrar la sesión que haya en el navegador de esa fuente, y cerrar lo suyo.
    OlvidarFuente(Fuente),
    /// Cerrar las páginas de una plataforma y borrar su sesión.
    OlvidarSesion(PlataformaWeb),
    /// Ponerse delante.
    Delante,
    /// La app se ve de otra manera.
    Aspecto(Aspecto),
    /// El candado de lo de adultos se ha cerrado, o se ha abierto.
    Candado(bool),
    /// Ahora sale por otro sitio. El intermediario es el mismo.
    Por(Por),
    /// Tor va de otra manera.
    Tor(Tor),
    /// Lo de ese sitio va ya por otra salida de Tor: se pide otra vez.
    OtraSalida(String),
    /// La página que esperaba con ese número puede ir por la conexión de la persona.
    PorMiConexion(u64),
    /// Se empieza de cero: ninguna página de antes sigue abierta, y los caminos de Tor son otros.
    IdentidadNueva,
    /// Lo que se sabe de esa página, que no se ha abierto: en qué pestaña y cuál es.
    Corte(u64, String, Corte),
    /// El filtro está preparado en esta carpeta.
    Filtro(PathBuf),
    /// No se ha podido traer el filtro, y por qué.
    SinFiltro(String),
    /// Lo que se pidió bajar ya está en Undaload, o por qué no.
    Bajado(Result<String, String>),
    /// La persona dijo que sí a entrar sin cifrar en ese servidor, y el intermediario ya lo deja.
    SinCifrar(String),
    /// Lo que pide el asistente, con el número al que hay que contestar.
    Asistente(u64, Pedido),
    /// Abrir la página del router y acompañar hasta que los puertos estén puestos.
    Router(Box<Encargo>, Como),
    /// La clave del router que ha pedido la guía, o que no la hay.
    ClaveRouter(Option<Credencial>),
    /// El intermediario ya lleva a él, o por qué no se puede.
    RouterListo(Result<(), String>),
    /// Cómo ha ido la comprobación desde fuera: si llegan, y con qué palabras.
    RouterFin { bien: bool, dice: String },
    /// Undaload usa ya estos en lugar de los que tenía otro aparato, o por qué no ha podido cambiar.
    RouterPuertos(Result<Vec<Puerto>, String>),
}

/// Con qué empieza.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Empezar {
    pub camino: Camino,
    /// Donde guarda lo suyo: historial, marcadores y filtro.
    pub carpeta: PathBuf,
    /// Donde deja lo que baja con la sesión de una web, hasta que la app lo recoge.
    pub espera: PathBuf,
    pub aspecto: Aspecto,
    /// Lo primero que se abre; sin nada, la página de inicio.
    pub abrir: Option<String>,
    /// Con qué sesión se abre.
    #[serde(default)]
    pub entra: Entra,
    /// Solo entra en el router, y no se enseña hasta que la persona lo pida con [`Orden::Delante`].
    #[serde(default)]
    pub callado: bool,
}

/// Moverse por las pestañas y por lo ya visto.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnPestana {
    /// A la página de antes.
    Atras,
    Recargar,
    /// A la pestaña de al lado, dando la vuelta.
    Otra,
    /// Cerrar la que se ve, si no es la única.
    Cerrar,
}

/// Lo que pide el asistente. La única dirección es la de [`Pedido::Abrir`], y la app ya ha comprobado que la ha dicho la
/// persona: con lo demás solo se mueve por lo que ya está en la página.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pedido {
    /// El texto de la página que se ve.
    Leer,
    /// Lo que se puede pulsar o rellenar en ella.
    Elementos,
    /// Enseñarle a la persona cuál es.
    Senalar(Asa),
    /// Pulsarlo, si sigue siendo lo mismo que se enseñó.
    Pulsar(Elemento),
    /// Pulsarlo con la página incomunicada, sin que nadie haya dicho que sí. Se contesta con [`Contestado::Probado`].
    Probar(Elemento),
    /// Darle a una tecla estando en él, también con la página incomunicada.
    Tecla(Elemento, Tecla),
    /// Correr la página, o la lista en la que está ese mando. Se contesta [`Hecho::NoHaQuedado`] si ya no hay más.
    Mover(Option<Elemento>, Hacia),
    /// Ir adonde lleva un enlace, sin pulsarlo. Solo si [`Elemento::solo_lleva`].
    Ir(Elemento),
    /// Escribir en él, si sigue siendo lo mismo que se enseñó.
    Rellenar(Elemento, String),
    /// Ponerle ese archivo de este Mac, que lo ha elegido la persona. Solo en un campo de archivo.
    Subir(Elemento, PathBuf),
    /// Entrar en la página que se ve con esa cuenta, si es de ese origen. La app ya ha comprobado que va cifrado y que es
    /// para él.
    Entrar(String, Credencial),
    /// Abrir esa web, o buscar eso, y contestar cuando haya llegado.
    Abrir(String),
    Pestana(EnPestana),
}

/// Las teclas que se le dejan al asistente. Intro no está: en un formulario es pulsar su botón, y se pide permiso para él.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tecla {
    Escape,
    Arriba,
    Abajo,
    Izquierda,
    Derecha,
}

impl Tecla {
    /// Como la llama la web.
    pub(crate) const fn en_la_web(self) -> &'static str {
        match self {
            Self::Escape => "Escape",
            Self::Arriba => "ArrowUp",
            Self::Abajo => "ArrowDown",
            Self::Izquierda => "ArrowLeft",
            Self::Derecha => "ArrowRight",
        }
    }
}

/// Hacia dónde se corre una página o una lista.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hacia {
    PaginaAbajo,
    PaginaArriba,
    Final,
}

/// Lo que se le contesta al asistente.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Contestado {
    Texto(Texto),
    Elementos(Mirada),
    Hecho(Hecho),
    Probado(Probado),
    /// Lo que se ve no es una página, sino un documento. Está en la carpeta de espera, y quien lo lea lo borra.
    Documento {
        ruta: PathBuf,
        direccion: String,
        tipo: String,
        disposicion: Option<String>,
    },
    /// No se ha podido, con palabras de la app.
    No(String),
}

/// Lo que el navegador le dice a la app.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Aviso {
    /// Ya hay ventana.
    Listo,
    /// No se ha podido abrir, y por qué.
    Impedido(String),
    /// La persona quiere bajar esto.
    Bajar(Vec<String>),
    /// Lo mismo, y sale de la página que lleva el asistente.
    BajarParaElAsistente(Vec<String>),
    /// La página que lleva el asistente da un archivo con su sesión, y se le ha preguntado a la persona si lo guarda. De los
    /// que baje ella por su cuenta no se dice nada de esto. Sigue en [`Self::Baja`], en
    /// [`Self::NoGuarda`] o en [`Self::NoBaja`], con el mismo nombre.
    PideGuardar(String),
    /// Ha dicho que no, o ha cerrado la página que lo daba.
    NoGuarda(String),
    /// Ha dicho que sí, y empieza a bajar. Acaba en [`Self::Archivo`] o en [`Self::NoBaja`].
    Baja(String),
    /// Ese no ha llegado entero, o la página ha dejado de preguntar por él.
    NoBaja(String),
    /// Un archivo que solo daba la web con su sesión. Está en la carpeta de espera, sin analizar.
    Archivo {
        ruta: PathBuf,
        nombre: String,
        /// Lo que hace que empezó a bajar.
        #[serde(default)]
        hace: Duration,
        /// Es de los que se han contado con [`Self::PideGuardar`]. Si no se sabe, no lo es.
        #[serde(default)]
        del_asistente: bool,
    },
    /// macOS se lo ha dado a este proceso, que es de la misma app, y era para ella: enlaces o archivos que la
    /// persona ha abierto desde fuera.
    DelMac {
        enlaces: Vec<String>,
        archivos: Vec<PathBuf>,
    },
    /// La web en la que se entraba manda a la dirección que dijo [`Orden::AbrirParaEntrar`], con lo que trae detrás.
    Vuelve(String),
    /// La persona ha acabado con la web de esa fuente: las galletas que ha dejado para su origen, que pueden ser ninguna. Sin
    /// lista, la ha cerrado sin decir que ha entrado.
    SesionDeFuente(Fuente, Option<Vec<Galleta>>),
    /// La persona ha pasado lo que había delante, o lo ha dejado.
    HaPasado(u64, bool),
    /// La persona quiere entrar sin cifrar en ese servidor.
    PideSinCifrar(String),
    /// Esa página no se abre por la conexión normal, en esa pestaña: puede que la corte el operador.
    NoLlega(u64, String),
    /// La persona dice si quiere por Tor las que corte el operador, y con qué página se le ha preguntado.
    QuiereCortadas(bool, u64, String),
    /// La persona quiere que se vuelva a intentar entrar en Tor.
    PideTor,
    /// Tor no puede, y la persona prefiere esperar a que vuelva.
    EsperaATor,
    /// La persona quiere que ese sitio la vea llegar por otra salida de Tor.
    PideOtraSalida(String),
    /// La persona quiere abrir una página, y solo esa, por su conexión. El número lo pone el navegador.
    PideMiConexion(u64),
    /// La persona quiere empezar de cero por Tor.
    PideIdentidadNueva,
    /// Lo del asistente.
    Contesta(u64, Contestado),
    /// Ya hay ventana para el router: que el intermediario lleve a él.
    PideRouter,
    /// Se ha mandado guardar esta en el router: aunque se cierre ahora, ese puerto puede quedarse abierto.
    RouterGuarda(Puerto),
    /// Ese lo tiene otro aparato en el router: que Undaload use otro.
    RouterOcupado(Puerto),
    /// Esa, que puso la app, ya no está en la lista del router.
    RouterQuita(Sobra),
    /// La página pide la clave, y la app dijo que la tenía.
    PideClaveRouter,
    /// Yendo encargada, no puede seguir.
    RouterParado(Parado),
    /// Las reglas están puestas: que se mire desde fuera.
    RouterPuesto,
    /// Se ha cerrado, o se ha dejado.
    RouterFuera,
    /// La persona ha dejado de mirar cómo iba, y sigue en ello.
    RouterSinMirar,
    /// La persona ha tocado la página o ha parado al asistente: lo que tuviera a medias ya no vale.
    LoLlevaLaPersona,
    /// Ya no queda nada de la sesión de esa plataforma.
    SesionOlvidada(PlataformaWeb),
}

/// Escribe una línea.
///
/// # Errors
/// Si ya no hay nadie al otro lado.
pub fn decir(a: &mut impl Write, que: &impl Serialize) -> io::Result<()> {
    let mut linea = serde_json::to_vec(que)?;
    linea.push(b'\n');
    a.write_all(&linea)?;
    a.flush()
}

/// Lee la siguiente. Nada si se ha acabado o si lo que llega no cabe: con quien manda de más no se sigue
/// hablando.
pub fn oir(de: &mut impl BufRead) -> Option<String> {
    let mut linea = String::new();
    let leido = de.take(MAX_LINEA).read_line(&mut linea).ok()?;
    (leido > 0 && linea.ends_with('\n')).then_some(linea)
}

/// Entiende una línea. Lo que no se entiende se deja pasar: puede ser de otra versión.
#[must_use]
pub fn entender<T: DeserializeOwned>(linea: &str) -> Option<T> {
    serde_json::from_str(linea).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn va_y_vuelve_y_una_linea_sin_fin_se_corta() {
        let ordenes = [
            Orden::Abrir("https://example.org/\n{}".to_owned()),
            Orden::Por(Por::Vpn("utun4".to_owned())),
            Orden::Asistente(7, Pedido::Senalar(Asa { vuelta: 1, n: 3 })),
        ];
        let mut hilo = Vec::new();
        for o in &ordenes {
            decir(&mut hilo, o).expect("escribe");
        }
        let mut lee = hilo.as_slice();
        for o in &ordenes {
            let linea = oir(&mut lee).expect("hay otra");
            assert_eq!(entender::<Orden>(&linea).as_ref(), Some(o));
        }
        assert!(oir(&mut lee).is_none());
        let larga = vec![b'a'; MAX_LINEA as usize + 10];
        assert!(oir(&mut larga.as_slice()).is_none());
        assert!(entender::<Orden>("{\"otra\":1}").is_none());
    }

    #[test]
    fn la_clave_del_camino_no_se_escribe() {
        let camino = Camino {
            puerto: 1,
            clave: "secreta".to_owned(),
            por: Por::Tor,
        };
        assert!(!format!("{camino:?}").contains("secreta"));
        let suya = Credencial {
            usuario: "ana".to_owned(),
            clave: "secreta".to_owned(),
        };
        let orden = format!("{:?}", Orden::ClaveRouter(Some(suya)));
        assert!(
            !orden.contains("secreta") && !orden.contains("ana"),
            "{orden}"
        );
    }

    #[test]
    fn las_sesiones_web_solo_se_asignan_a_su_dominio_cifrado() {
        assert!(PlataformaWeb::Civitai.admite("https://civitai.com/models/1"));
        assert!(PlataformaWeb::Civitai.admite("https://www.civitai.com/models/1"));
        assert!(PlataformaWeb::HuggingFace.admite("https://huggingface.co/org/model"));
        assert!(!PlataformaWeb::Civitai.admite("https://civitai.com.example.net/models/1"));
        assert!(!PlataformaWeb::Civitai.admite("http://civitai.com/models/1"));
        assert!(!PlataformaWeb::HuggingFace.admite("https://civitai.com/models/1"));
    }

    /// Si cambiara cómo se escribe, la persona tendría que volver a entrar en todas sus fuentes.
    #[test]
    fn cada_fuente_tiene_su_almacen_y_no_cambia() {
        let suya = Fuente([
            0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0, 1, 2, 3, 4, 5, 6, 0xff,
        ]);
        assert_eq!(suya.almacen(), "01234567-89AB-CDEF-0001-0203040506FF");
        assert_eq!(suya.quien(), "fuente-01234567-89AB-CDEF-0001-0203040506FF");
        assert_ne!(suya.almacen(), Fuente([0; 16]).almacen());
    }

    #[test]
    fn abrir_con_sesion_se_transmite_sin_credenciales() {
        let orden = Orden::AbrirCon(
            "https://civitai.com/models/42".to_owned(),
            Entra::Con(PlataformaWeb::Civitai),
        );
        let mut bytes = Vec::new();
        decir(&mut bytes, &orden).expect("se escribe");
        let linea = oir(&mut bytes.as_slice()).expect("una orden");
        assert_eq!(entender::<Orden>(&linea), Some(orden));
        assert!(!String::from_utf8_lossy(&bytes).contains("api_key"));
    }
}
