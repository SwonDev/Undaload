//! Lo que la persona ha elegido, en un JSON legible. Lo que falte o no se entienda vuelve a su
//! valor de fábrica: un archivo antiguo o dañado nunca impide abrir la app.

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};

use crate::bloqueo::Lista;
use crate::canales::Canal;
use crate::reproduccion::{Esquina, LADO_FLOTANTE};
use serde::{Deserialize, Serialize};
use undaload_engines::control::Horario;
use undaload_engines::fallos::HaFallado as _;
use undaload_engines::fallos::causa;
use undaload_engines::guardado;
use undaload_engines::manager::{ALaVez, Reparto};
use undaload_sources::veto::{self, Donde};

/// Anchuras de fábrica del lateral y de la ficha, en puntos.
pub const LATERAL: f32 = 232.0;
pub const DETALLE: f32 = 340.0;

/// Preferencias guardadas.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferencias {
    /// Tema, por identificador.
    pub tema: String,
    /// En qué idioma habla la app, por su código; vacío es el del Mac.
    pub idioma: String,
    /// A qué idioma se traduce lo que se lee, si se ha elegido uno; vacío, al de la app.
    pub traducir_a: String,
    /// Cómo se leen los libros y los documentos.
    pub lectura: crate::visor::documento::Gusto,
    /// Identidad de color, por identificador.
    pub identidad: String,
    /// Icono de la app, por identificador.
    pub icono: String,
    /// Cuánto se transparenta la ventana, de 0 a 1.
    pub transparencia: f32,
    /// Cuánto sitio se da a cada fila, por identificador.
    pub densidad: String,
    /// Tamaño del texto respecto al de macOS, por identificador.
    pub letra: String,
    /// Cuánto se amplía todo, en tantos por ciento.
    pub ampliacion: u16,
    /// Si el agua se mueve y la ventana se transparenta, por identificador.
    pub efectos: String,
    /// El modelo del asistente se instala solo si falta. Se apaga al posponerlo.
    pub instalar_asistente: bool,
    /// Lo que se le ha escrito mientras llega y está sin contestar: si se cierra la app, lo contesta al volver.
    pub por_contestar: Vec<String>,
    /// La persona prefirió el modelo de Undaload al que ya había en este Mac: no se le vuelve a ofrecer.
    pub asistente_propio: bool,
    /// El servidor elegido lo puso la app, porque ya había en este Mac uno tan bueno como el suyo. Si se va, vuelve al suyo sola.
    pub motor_por_la_app: bool,
    /// Calidad elegida para el asistente, por su nombre técnico; vacía la decide la app.
    pub calidad_asistente: String,
    /// Contexto elegido para el asistente, en tokens; 0 lo decide la app.
    pub contexto_asistente: u32,
    /// Cuánto piensa el asistente antes de contestar: «low», «high» o «xhigh». Vacío, lo que recomienda quien hizo el modelo.
    pub razona_asistente: String,
    /// Cuántos tokens lleva hablados cuando resume lo viejo; 0 lo decide la app.
    pub resume_asistente: u32,
    /// Usar un servidor OpenAI-compatible elegido, en vez del motor de la app.
    pub motor_asistente_elegido: bool,
    /// Dirección base OpenAI-compatible elegida. Vacía mientras se use el motor de la app.
    pub direccion_asistente: String,
    /// Nombre del modelo que espera ese servidor.
    pub modelo_asistente: String,
    /// Límite de bajada en KiB/s; 0 es sin límite.
    pub bajada_kib: u32,
    /// Límite de subida en KiB/s; 0 es sin límite.
    pub subida_kib: u32,
    /// Se deja de compartir al devolver tantas veces lo bajado; 0 es nunca.
    pub ratio: f64,
    /// Se deja de compartir a los tantos días de terminar; 0 es nunca.
    pub dias_compartiendo: u32,
    /// Añadir rastreadores públicos a los torrents que no son privados.
    pub rastreadores_publicos: bool,
    /// Lista de direcciones con las que no se habla.
    pub bloqueo: Lista,
    /// Puerto de escucha; 0 es automático.
    pub puerto: u16,
    /// Límite de conexiones por torrent; vacío conserva el valor automático actual.
    pub conexiones_por_torrent: Option<u16>,
    /// Límite de conexiones entre todos los torrents; vacío conserva el valor automático.
    pub conexiones_totales: Option<u16>,
    /// Entrar en I2P para los torrents de esa red.
    pub i2p: bool,
    /// Abrir el puerto en el router.
    pub abrir_puerto: bool,
    /// Avisar si este Mac cambia de dirección o de red y los puertos dejan de llegarle.
    pub mantener_id_alta: bool,
    /// Buscar y descargar también en eD2k, con el aMule de la app.
    pub ed2k: bool,
    /// Las búsquedas van por la red Tor.
    pub privada: bool,
    /// Si Tor no puede, se para y se espera a que vuelva. Si no, se avisa y se sigue por la conexión normal.
    pub si_tor_falla_esperar: bool,
    /// Los servidores que solo dan sus archivos sin cifrar y de los que, con la búsqueda privada puesta, se baja por la
    /// conexión de la persona. Lo ha dicho ella de cada uno.
    pub sin_cifrar_fuera_de_tor: BTreeSet<String>,
    /// Si el operador corta una web, abrirla por Tor. Nada mientras la persona no lo diga: ver [`crate::corte::quiere`].
    pub si_la_cortan: Option<bool>,
    /// En las búsquedas privadas se pregunta también a Kad, que no puede ir por Tor.
    pub kad_en_privado: bool,
    /// Horas en las que las descargas van despacio.
    pub horario: Horas,
    /// Las suyas, si las ha puesto la persona.
    pub horas_lentas: Tramo,
    /// A cuánto baja y sube como mucho en esas horas, en KiB/s.
    pub lenta_bajada_kib: u32,
    pub lenta_subida_kib: u32,
    /// A qué horas se baja.
    pub bajar: Cuando,
    /// Las suyas, si las ha puesto la persona.
    pub horas_de_bajar: Tramo,
    /// Cuántas bajan a la vez.
    pub a_la_vez: Cuantas,
    /// Archivos de los torrents que no se bajan nunca: «.nfo», «*sample*».
    pub nunca: Vec<String>,
    /// Preguntar, al volver a la app, si se baja el enlace recién copiado.
    pub avisar_de_copiado: bool,
    /// Una letra o un número sin ⌘ hacen algo en el reproductor, en los visores y en la Biblioteca. Quien dicta o pulsa
    /// sin querer puede apagarlas.
    pub letras_sueltas: bool,
    /// Pedir Touch ID o la contraseña del Mac para ver la sección de adultos y las búsquedas recientes.
    pub con_candado: bool,
    /// Dónde sale lo de adultos dentro de la app.
    pub adultos: crate::adultos::Adultos,
    /// Nombrarlo también fuera: Spotlight, Siri, el widget, los avisos del Mac y el móvil.
    pub adultos_fuera: bool,
    /// Cuánto se comparte de lo que no tiene regla propia.
    pub reparto: CuantoSeComparte,
    /// Cuántos torrents terminados se comparten a la vez, como mucho; cero son todos.
    pub compartiendo_a_la_vez: u32,
    /// Tratar los torrents como piden los rastreadores privados: sin DHT, sin pasarse gente y cifrado.
    pub solo_rastreadores: bool,
    /// Descargar los episodios nuevos de las series que se siguen.
    pub bajar_series: bool,
    /// Cambiar lo que se sigue por una copia mejor cuando aparezca.
    pub mejorar: bool,
    /// Quitar de los vídeos los tramos patrocinados.
    pub sin_patrocinios: bool,
    /// Cómo se quisieron los últimos vídeos de cada web, por su servidor.
    pub por_web: std::collections::BTreeMap<String, crate::paginas::Costumbre>,
    /// Añadir solos los `.torrent` y `.magnet` que caigan en la carpeta vigilada.
    pub vigilar: bool,
    /// Carpeta vigilada; vacía es la de Descargas de macOS.
    pub vigilada: PathBuf,
    /// Dónde se guarda lo que no pide otra carpeta; vacía es «Undaload», en la de Descargas de macOS.
    pub carpeta: PathBuf,
    /// Carpetas elegidas para alguna descarga, la última primero.
    pub destinos: Vec<PathBuf>,
    /// Interfaz de red obligatoria (una VPN); vacía es cualquiera.
    pub interfaz: String,
    /// Cuál es esa VPN, para no confundirla con otra que tenga su número.
    pub vpn: Option<crate::la_vpn::Elegida>,
    /// Por dónde sale lo que no son torrents, y ellos si se quiere.
    pub proxy: crate::proxy::Proxy,
    /// Lo que se ha mandado guardar en el router y aún no se ha dicho cómo ha quedado: «4662 TCP».
    pub en_el_router: Vec<String>,
    /// Las reglas que la app ha mandado guardar en la página de un router, para poder quitarlas.
    pub reglas_del_router: Vec<crate::router::ReglaPuesta>,
    /// Lo que ya se le ha dicho de cada router: cada motivo, una vez.
    pub dicho_del_router: Vec<String>,
    /// Los routers en los que la persona ha dejado que la app entre sola. Tener su clave guardada no es haberlo dejado.
    pub entra_en_el_router: Vec<String>,
    /// Avisar cuando termina una descarga y la app está en segundo plano.
    pub avisar: bool,
    /// Sonidos suaves al empezar, terminar o fallar algo.
    pub sonidos: bool,
    /// La persona ha encendido o apagado alguna vez los sonidos o la voz. Antes no se guardaba.
    #[serde(default)]
    pub sonidos_elegidos: bool,
    /// Ya se han encendido la voz y los sonidos nuevos. Falta en lo que guardó una versión que no los tenía.
    #[serde(default)]
    pub voz_estrenada: bool,
    /// A cuánto suenan, del 0 al 100.
    pub volumen_sonidos: u8,
    /// Undine habla. Sin decidir, lo que digan los sonidos.
    pub voz_undine: Option<bool>,
    /// A cuánto habla.
    pub volumen_voz: u8,
    /// El de terminar una descarga suena también de noche y con la ventana oculta.
    pub terminar_siempre: bool,
    /// No celebrar los días grandes.
    pub sin_celebrar: bool,
    /// Solo los días que paran el país.
    pub solo_las_grandes: bool,
    /// El cumpleaños de la persona, si lo ha dicho: «03-14».
    pub cumple: String,
    /// La prenda de Undine; vacío es la que ella quiera.
    pub traje: String,
    /// Cuánto habla Undine sin que se le pregunte.
    pub habla: crate::vista::undine::freno::Habla,
    /// De qué país son los días grandes, con dos letras; vacío es el de este Mac.
    pub fiestas_de: String,
    /// Descomprimir lo que termina, cuando el análisis lo da por bueno.
    pub descomprimir: bool,
    /// Tirar a la Papelera el comprimido cuando ya se ha sacado entero.
    pub tirar_comprimido: bool,
    /// Bajar las versiones nuevas de la app y estrenarlas al cerrarla.
    pub al_dia_sola: bool,
    /// No dormir mientras algo baja.
    pub desvelar: bool,
    /// La copia de la Biblioteca en otro disco, si hay.
    pub respaldo: Option<crate::respaldo::Respaldo>,
    /// El asistente se encarga de todo sin preguntar cada vez. No viaja con la copia: es de este Mac.
    pub encargarse: bool,
    /// Las apps que Undine puede usar siempre, y las que nunca. De las demás pregunta.
    pub apps_de_undine: Vec<crate::agente::apps::Dicha>,
    /// La colección en la que va lo que se quiere ver, y los títulos de lo que aún no se tiene.
    pub quiero_ver: Option<i64>,
    pub por_ver: Vec<String>,
    /// Últimas búsquedas, la más nueva primero.
    pub recientes: Vec<String>,
    /// Buscar en fichas abiertas la carátula de lo que se puede continuar.
    pub caratulas: bool,
    /// Preguntar a fichas públicas qué temporadas, discos o libros tiene lo que se busca.
    pub datos_publicos: bool,
    /// Undine busca en internet y lee webs para contestar.
    pub internet_de_undine: bool,
    /// Buscar en la web lo que ninguna ficha diga de la obra que se abre, con el modelo de la persona. Sin `internet_de_undine`, no.
    pub completar_fichas: bool,
    /// Lo que Undine hace sola cada cierto tiempo, porque se lo ha encargado la persona.
    pub citas: Vec<crate::citas::Cita>,
    /// Que Undine pregunte también a Firecrawl, un servicio de otros. Encenderlo es aceptar sus condiciones: solo lo hace la persona.
    pub firecrawl: bool,
    /// Ya se le ha contado que existe. No se le vuelve a decir.
    pub firecrawl_ofrecido: bool,
    /// Preguntar también por el título de las series y películas de la Biblioteca.
    pub fichas_de_casa: bool,
    /// Y por las que no bajó la app, que estaban en sus carpetas. Nada mientras no se le haya preguntado a la persona.
    pub fichas_de_lo_mio: Option<bool>,
    /// Que Undine apunte lo que sirve otro día: gustos, idioma, lo que ya se ha visto. No sale del Mac.
    pub que_recuerde: bool,
    /// Que eso se pueda preguntar también desde un móvil emparejado. Apagado de fábrica: el móvil lo puede coger otra persona de la casa.
    pub recuerda_en_el_movil: bool,
    /// Leer por dentro los libros y documentos, para buscarlos por lo que dicen. No sale del Mac.
    pub leer_por_dentro: bool,
    /// Ver lo encontrado por obra y no en una lista.
    pub por_obra: bool,
    /// Las copias del primer resultado salen abiertas. Lo cambia plegarlas o abrirlas.
    pub copias_abiertas: bool,
    /// De una serie, el título de lo que no se ha visto no se lee hasta señalarlo.
    pub tapar_titulos: bool,
    /// Apuntar en `recientes` lo que se busca.
    pub recordar_busquedas: bool,
    /// Series de las que se avisa.
    pub series: Vec<String>,
    /// Autoras, artistas, directores y canales que se siguen.
    pub personas: Vec<crate::personas::Persona>,
    /// Canales RSS. Su dirección está en el Llavero, no aquí.
    pub canales: Vec<Canal>,
    /// Los traídos de una copia, a los que les falta la dirección.
    pub canales_por_terminar: Vec<Canal>,
    /// Las webs en las que busca la persona, y cómo se lee cada una.
    pub webs: Vec<undaload_sources::propio::Buscador>,
    /// De las fuentes que trae la app, en las que no se busca, por su identificador.
    pub fuentes_apagadas: std::collections::BTreeSet<String>,
    /// Fuentes quitadas de las que falta borrar la clave del Llavero.
    pub por_olvidar: BTreeSet<String>,
    /// No quiere que se le recuerde que se pueden buscar más webs.
    pub sin_pistas_de_webs: bool,
    /// Sitios libres conocidos que la última vez no iban, y cuándo: durante un tiempo no se cuenta con ellos.
    pub libres_caidas: BTreeMap<String, i64>,
    /// Undine ya se ha presentado y ha ofrecido buscar más.
    pub encuentro_visto: bool,
    /// Indexadores propios (Jackett, Prowlarr). Su clave está en el Llavero, no aquí.
    pub indexadores: Vec<Indexador>,
    /// De qué proyecto es cada programa o modelo bajado, por su descarga: el nombre del archivo no
    /// siempre lo dice.
    pub proyectos: BTreeMap<String, String>,
    /// Cómo se llamaba lo que se pidió a una web, por su descarga: su archivo puede llamarse «pg2000-images-3».
    pub titulos: BTreeMap<String, String>,
    /// Con qué nombre se enseñaba lo que se ha descargado de un resultado, por su descarga: se sigue llamando igual.
    pub tarjetas: BTreeMap<String, String>,
    /// Descargas que se pidió instalar y aún no han terminado.
    pub por_instalar: BTreeSet<String>,
    /// Las que paró «Pausar todas»: «Continuar todas» sigue esas, y no lo que la persona dejó parado a mano.
    pub pausadas_juntas: BTreeSet<String>,
    /// Los juegos que se abren desde aquí, por su descarga.
    pub partidas: BTreeMap<String, crate::jugar::Guardado>,
    /// Los modelos de IA que se están bajando, hasta que quedan en su sitio.
    pub modelos: BTreeMap<String, crate::explorar::bajar::Guardado>,
    /// Cuántos modelos y ejemplos de Civitai se han mirado y cuántos se han apartado por cada motivo. Solo números.
    pub apartado_de_civitai: BTreeMap<String, u64>,
    /// Qué se guarda de lo comprado en itch.io, y dónde.
    pub compras: crate::compras::Gustos,
    /// Dónde guarda la persona sus modelos; vacía es lo que diga su Mac.
    pub carpeta_modelos: PathBuf,
    /// Con qué nombre se ha entrado en cada sitio. La clave está en el Llavero, no aquí.
    pub cuentas: BTreeMap<String, String>,
    /// Webs de vídeos en las que se ha entrado con la cuenta propia. La sesión está en el Llavero.
    pub cuentas_web: std::collections::BTreeSet<String>,
    /// Con qué usuario se entra en cada servidor que lo pide. La contraseña está en el Llavero, no aquí.
    pub accesos: BTreeMap<String, String>,
    /// Con qué nombre están en el Llavero las que se han quitado, por si la app muere antes de borrarlas.
    pub claves_por_borrar: std::collections::BTreeSet<String>,
    /// Las páginas que se abren desde la app van a su navegador, y no al del Mac. Con otro nombre que antes: de fábrica
    /// iban al del Mac, y quedaba guardado aunque nadie lo hubiera elegido.
    #[serde(rename = "paginas_en_undaload")]
    pub paginas_aqui: bool,
    /// Los juegos de Windows que ya están puestos en este Mac, por su descarga o por su archivo.
    pub de_windows: BTreeMap<String, crate::de_windows::Guardado>,
    /// Tiempo jugado de cada juego abierto desde aquí, guardado solo en este Mac.
    pub tiempo_jugado: BTreeMap<String, crate::tiempo_jugado::Registro>,
    /// Lo que el asistente recuerda de la persona.
    pub costumbres: undaload_brain::acciones::Costumbres,
    /// Lo que arregló algo que fallaba, según ella. Sin decir qué era.
    pub arreglos: Vec<crate::agente::averias::Sirvio>,
    /// Lo elegido para la música.
    pub musica: crate::musica::Ajustes,
    /// Lo elegido para ver.
    pub cine: crate::reproduccion::cine::Gustos,
    /// Volumen del reproductor, de 0 a 100.
    pub volumen: f32,
    /// Al final de la barra de tiempo, cuánto dura en vez de cuánto queda.
    pub dice_lo_que_dura: bool,
    /// Tamaño de los subtítulos, en tanto por ciento del suyo.
    pub tamano_subtitulos: f32,
    /// Segundos que se retrasa el sonido en cada salida, por su identificador.
    pub desfases: BTreeMap<String, f64>,
    /// Lo que ocupa el vídeo flotante: el lado de un cuadrado igual de grande, en puntos.
    pub flotante_lado: f32,
    /// Esquina en la que se dejó.
    pub flotante_esquina: Esquina,
    /// Ya se ha contado para qué hace falta el permiso de «Red local».
    pub red_local_explicada: bool,
    /// Aún no se ha descargado nada en este Mac: la carpeta de descargas no se crea ni se mira.
    pub descargas_por_estrenar: bool,
    /// Solo se ha usado la suya, sin permiso para mirar Descargas entera. Quien ya usaba la app lo dio al empezar.
    pub descargas_sin_permiso: bool,
    /// Ni se ha usado la red local. Nadie que ya usara la app tiene ninguna de las dos por estrenar.
    pub red_por_estrenar: bool,
    /// La última tele en la que se ha visto algo.
    pub ultima_tele: String,
    /// Las que no enseñan los subtítulos que van aparte: se pintan en la imagen.
    pub teles_con_textos_pintados: BTreeSet<String>,
    /// Icono de Undaload en la barra de menús también con la ventana abierta. Cerrada, está siempre.
    pub barra: bool,
    /// Qué pasa al cerrar la ventana sin nada en marcha.
    pub al_cerrar: crate::marcha::SinNada,
    /// Qué pasa al pulsar ⌘Q con algo en marcha.
    pub al_salir: crate::marcha::ConAlgo,
    /// Al iniciar sesión se abre en la barra de menús, sin ventana.
    pub iniciar_en_la_barra: bool,
    /// Ya se ha señalado dónde queda Undaload al cerrar la ventana.
    pub barra_explicada: bool,
    /// Sección que se estaba viendo.
    pub seccion: String,
    /// Orden elegido para los resultados.
    pub orden: String,
    /// Anchura del lateral, en puntos.
    pub lateral: f32,
    /// El lateral está recogido.
    pub lateral_cerrado: bool,
    /// Anchura de la ficha, en puntos.
    pub detalle: f32,
    /// Cómo se ve la Biblioteca y su lateral.
    pub biblioteca: crate::biblioteca::Gustos,
    /// Y la lista de Descargas.
    pub lista_descargas: crate::lista::Gustos,
    /// Qué se hace con lo nuevo de cada serie, si se ha dicho algo de ella.
    pub lo_nuevo: BTreeMap<String, crate::reglas::LoNuevo>,
    /// Enseñar en la Biblioteca lo que ha dado de sí la semana.
    pub semana: bool,
    /// Lo que se quiere tener listo para esta noche, y a cuánto baja esta conexión.
    pub noche: crate::noche::Noche,
    /// Lo que la persona quiere que se haga siempre.
    pub reglas: crate::reglas::Reglas,
    /// Lo de la Biblioteca sale en Spotlight.
    pub en_spotlight: bool,
    /// Ya se le ha dicho que, para saber en qué se ha ido el sitio, hay que entrar en sus carpetas.
    pub mirado_el_sitio: bool,
    /// Undine acompaña en el asistente.
    pub undine: bool,
    /// Servidores de herramientas que la persona ha añadido al asistente. Las claves van al Llavero.
    pub servidores_mcp: Vec<crate::agente::mcp::Servidor>,
    /// Otros programas de este Mac pueden usar la app. Apagado de fábrica.
    pub puerta: bool,
    /// Los que han llamado, y a cuáles se les deja.
    pub puerta_de: Vec<crate::puerta::DeFuera>,
    /// Los que se han quitado y aún tienen algo por borrar. Si la app se cierra antes, se borra al abrirla.
    pub servidores_por_olvidar: BTreeSet<String>,
    /// Para qué hay claves guardadas. Ellas están en el Llavero, y esto no viaja con la copia.
    pub claves: Vec<crate::claves::Guardada>,
    /// Pedir Touch ID, o la contraseña del Mac, cada vez que se use una.
    pub claves_con_touch: bool,
    /// Los atajos cambiados, por su orden o su mando. Vacío es que se le ha quitado.
    pub atajos: BTreeMap<String, String>,
    /// Con qué se llama a la paleta desde cualquier app. Vacío, apagado.
    pub atajo_global: String,
    /// Lo que guardó otra versión y esta no conoce: se vuelve a guardar como estaba.
    #[serde(flatten)]
    pub otras: serde_json::Map<String, serde_json::Value>,
}

/// Franja en la que las descargas dejan la red libre, todos los días.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Horas {
    /// Siempre a toda velocidad.
    #[default]
    Nunca,
    /// De 8 a 18.
    Jornada,
    /// De 16 a 24.
    Tarde,
    /// De 8 a 24.
    Dia,
    /// Las que diga la persona.
    Propias,
}

impl Horas {
    /// Todas, en el orden en que se ofrecen.
    pub const TODAS: [Self; 5] = [
        Self::Nunca,
        Self::Jornada,
        Self::Tarde,
        Self::Dia,
        Self::Propias,
    ];

    /// Nombre visible.
    pub fn nombre(self) -> &'static str {
        match self {
            Self::Nunca => t!("Nunca"),
            Self::Jornada => t!("De 8:00 a 18:00"),
            Self::Tarde => t!("De 16:00 a 24:00"),
            Self::Dia => t!("De 8:00 a 24:00"),
            Self::Propias => *MIS_HORAS,
        }
    }

    /// Qué horas son; las `suyas`, si las ha puesto la persona.
    fn tramo(self, suyas: Tramo) -> Option<Tramo> {
        let (desde, hasta) = match self {
            Self::Nunca => return None,
            Self::Jornada => (8, 18),
            Self::Tarde => (16, 0),
            Self::Dia => (8, 0),
            Self::Propias => return Some(suyas),
        };
        Some(Tramo {
            desde,
            hasta,
            dias: Dias::Todos,
        })
    }
}

textos! { const MIS_HORAS: &str = t!("Mis horas"); }

/// Qué días de la semana.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Dias {
    #[default]
    Todos,
    EntreSemana,
    FinDeSemana,
}

impl Dias {
    pub const TODOS: [Self; 3] = [Self::Todos, Self::EntreSemana, Self::FinDeSemana];

    pub fn nombre(self) -> &'static str {
        match self {
            Self::Todos => t!("Todos los días"),
            Self::EntreSemana => t!("Entre semana"),
            Self::FinDeSemana => t!("Fin de semana"),
        }
    }

    /// El bit 0 es el lunes.
    fn mascara(self) -> u8 {
        match self {
            Self::Todos => 0b111_1111,
            Self::EntreSemana => 0b001_1111,
            Self::FinDeSemana => 0b110_0000,
        }
    }
}

/// De una hora en punto a otra. Si acaba antes de empezar, es del día siguiente.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tramo {
    pub desde: u8,
    pub hasta: u8,
    pub dias: Dias,
}

impl Tramo {
    /// Para el motor.
    fn franja(self) -> Horario {
        Horario {
            desde_min: u16::from(self.desde % 24) * 60,
            hasta_min: u16::from(self.hasta % 24) * 60,
            dias: self.dias.mascara(),
            bajada: None,
            subida: None,
        }
    }

    /// «de 23:00 a 7:00».
    pub fn dicho(self) -> String {
        let horas = tf!("de {}:00 a {}:00", self.desde % 24, self.hasta % 24);
        match self.dias {
            Dias::Todos => horas,
            Dias::EntreSemana => tf!("{horas}, entre semana"),
            Dias::FinDeSemana => tf!("{horas}, el fin de semana"),
        }
    }
}

/// A qué horas se baja.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Cuando {
    #[default]
    Siempre,
    /// De 23 a 7.
    DeNoche,
    MisHoras,
}

impl Cuando {
    pub const TODOS: [Self; 3] = [Self::Siempre, Self::DeNoche, Self::MisHoras];

    pub fn nombre(self) -> &'static str {
        match self {
            Self::Siempre => t!("A cualquier hora"),
            Self::DeNoche => t!("De 23:00 a 7:00"),
            Self::MisHoras => *MIS_HORAS,
        }
    }
}

/// Cuántas bajan a la vez, como se guarda: 0 es lo que convenga.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Cuantas(u32);

impl Cuantas {
    /// Sin esperar turno.
    const TODAS: u32 = u32::MAX;
    /// Las que se ofrecen, en su orden.
    pub const OFRECIDAS: [Self; 9] = [
        Self(0),
        Self(1),
        Self(2),
        Self(3),
        Self(5),
        Self(8),
        Self(12),
        Self(20),
        Self(Self::TODAS),
    ];

    pub fn nombre(self) -> String {
        match self.0 {
            0 => t!("Automático").to_owned(),
            Self::TODAS => t!("Todas").to_owned(),
            n => n.to_string(),
        }
    }

    pub fn para_el_motor(self) -> ALaVez {
        match self.0 {
            0 => ALaVez::Automatico,
            Self::TODAS => ALaVez::Todas,
            n => ALaVez::Fijas(n),
        }
    }
}

/// Los que se ofrecen para compartir a la vez, en su orden.
pub const A_COMPARTIR: [u32; 8] = [0, 1, 2, 3, 5, 10, 20, 50];

/// Cómo se lee uno de ellos.
pub fn a_compartir(cuantos: u32) -> String {
    match cuantos {
        0 => t!("Todos").to_owned(),
        n => n.to_string(),
    }
}

/// Cuánto se comparte.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CuantoSeComparte {
    LoJusto,
    #[default]
    Normal,
    TodoLoPosible,
}

impl CuantoSeComparte {
    pub const TODOS: [Self; 3] = [Self::LoJusto, Self::Normal, Self::TodoLoPosible];

    pub fn nombre(self) -> &'static str {
        match self {
            Self::LoJusto => t!("Lo justo"),
            Self::Normal => t!("Normal"),
            Self::TodoLoPosible => t!("Todo lo posible"),
        }
    }

    pub fn para_el_motor(self) -> Reparto {
        match self {
            Self::LoJusto => Reparto::LoJusto,
            Self::Normal => Reparto::Normal,
            Self::TodoLoPosible => Reparto::TodoLoPosible,
        }
    }
}

/// Un indexador Torznab de la persona.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Indexador {
    /// Identificador; nombra su clave en el Llavero.
    pub id: String,
    /// Nombre que dio él mismo.
    pub nombre: String,
    /// Dirección, sin la clave.
    pub base: String,
    /// Se tiene, y no se busca en él.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub apagado: bool,
}

impl Preferencias {
    /// Enciende o apaga los sonidos, la voz o los dos, y se guarda que lo ha decidido la persona.
    pub(crate) fn elegir_sonidos(&mut self, sonidos: bool, voz: bool) {
        (self.sonidos, self.voz_undine, self.sonidos_elegidos) = (sonidos, Some(voz), true);
    }

    /// ¿Habla Undine?
    pub fn habla_undine(&self) -> bool {
        self.undine && self.voz_undine.unwrap_or(self.sonidos)
    }

    /// ¿Van los torrents por el proxy? Entonces nadie puede llamar a este Mac.
    #[must_use]
    pub fn torrents_por_proxy(&self) -> bool {
        self.proxy.encendido && self.proxy.torrents
    }

    /// ¿Ha elegido por dónde se sale, sea una VPN o un proxy? Lo que no sabe ir por ahí se queda parado.
    #[must_use]
    pub fn sale_por_algo(&self) -> bool {
        !self.interfaz.is_empty() || self.proxy.encendido
    }
}

impl Default for Preferencias {
    fn default() -> Self {
        Self {
            tema: "auto".to_owned(),
            idioma: String::new(),
            traducir_a: String::new(),
            lectura: crate::visor::documento::Gusto::default(),
            identidad: crate::temas::Identidad::default().id().to_owned(),
            icono: crate::icono::Icono::default().id().to_owned(),
            transparencia: crate::transparencia::DE_SERIE,
            densidad: crate::apariencia::Densidad::default().id().to_owned(),
            efectos: crate::apariencia::Efectos::default().id().to_owned(),
            letra: crate::apariencia::Letra::default().id().to_owned(),
            ampliacion: crate::apariencia::AMPLIACIONES[0],
            instalar_asistente: true,
            por_contestar: Vec::new(),
            asistente_propio: false,
            motor_por_la_app: false,
            calidad_asistente: String::new(),
            contexto_asistente: 0,
            razona_asistente: String::new(),
            resume_asistente: 0,
            motor_asistente_elegido: false,
            direccion_asistente: String::new(),
            modelo_asistente: String::new(),
            bajada_kib: 0,
            subida_kib: 0,
            ratio: 0.0,
            dias_compartiendo: 0,
            rastreadores_publicos: true,
            bloqueo: Lista::Ninguna,
            puerto: 0,
            conexiones_por_torrent: None,
            conexiones_totales: None,
            i2p: false,
            abrir_puerto: true,
            mantener_id_alta: true,
            ed2k: true,
            privada: false,
            si_tor_falla_esperar: false,
            sin_cifrar_fuera_de_tor: BTreeSet::new(),
            si_la_cortan: None,
            kad_en_privado: false,
            horario: Horas::Nunca,
            horas_lentas: Tramo {
                desde: 9,
                hasta: 14,
                dias: Dias::EntreSemana,
            },
            lenta_bajada_kib: 1024,
            lenta_subida_kib: 128,
            bajar: Cuando::Siempre,
            horas_de_bajar: Tramo {
                desde: 1,
                hasta: 8,
                dias: Dias::Todos,
            },
            a_la_vez: Cuantas::default(),
            nunca: Vec::new(),
            avisar_de_copiado: true,
            letras_sueltas: true,
            con_candado: false,
            adultos: crate::adultos::Adultos::default(),
            adultos_fuera: false,
            reparto: CuantoSeComparte::default(),
            compartiendo_a_la_vez: 0,
            solo_rastreadores: false,
            bajar_series: false,
            mejorar: true,
            sin_patrocinios: false,
            por_web: std::collections::BTreeMap::new(),
            vigilar: false,
            vigilada: PathBuf::new(),
            carpeta: PathBuf::new(),
            destinos: Vec::new(),
            interfaz: String::new(),
            vpn: None,
            en_el_router: Vec::new(),
            reglas_del_router: Vec::new(),
            dicho_del_router: Vec::new(),
            entra_en_el_router: Vec::new(),
            avisar: true,
            sonidos: true,
            sonidos_elegidos: false,
            voz_estrenada: true,
            volumen_sonidos: 70,
            voz_undine: None,
            volumen_voz: 70,
            terminar_siempre: false,
            sin_celebrar: false,
            solo_las_grandes: false,
            cumple: String::new(),
            traje: String::new(),
            habla: crate::vista::undine::freno::Habla::default(),
            fiestas_de: String::new(),
            descomprimir: true,
            tirar_comprimido: false,
            al_dia_sola: true,
            desvelar: true,
            respaldo: None,
            encargarse: false,
            apps_de_undine: Vec::new(),
            quiero_ver: None,
            por_ver: Vec::new(),
            recientes: Vec::new(),
            caratulas: true,
            datos_publicos: true,
            internet_de_undine: true,
            completar_fichas: true,
            citas: Vec::new(),
            firecrawl: false,
            firecrawl_ofrecido: false,
            fichas_de_casa: true,
            fichas_de_lo_mio: None,
            que_recuerde: true,
            recuerda_en_el_movil: false,
            leer_por_dentro: true,
            por_obra: true,
            copias_abiertas: true,
            tapar_titulos: false,
            recordar_busquedas: true,
            series: Vec::new(),
            personas: Vec::new(),
            canales: Vec::new(),
            canales_por_terminar: Vec::new(),
            webs: Vec::new(),
            fuentes_apagadas: std::collections::BTreeSet::new(),
            proxy: crate::proxy::Proxy::default(),
            indexadores: Vec::new(),
            por_olvidar: BTreeSet::new(),
            sin_pistas_de_webs: false,
            libres_caidas: BTreeMap::new(),
            encuentro_visto: false,
            proyectos: BTreeMap::new(),
            titulos: BTreeMap::new(),
            tarjetas: BTreeMap::new(),
            por_instalar: BTreeSet::new(),
            pausadas_juntas: BTreeSet::new(),
            partidas: BTreeMap::new(),
            modelos: BTreeMap::new(),
            apartado_de_civitai: BTreeMap::new(),
            compras: crate::compras::Gustos::default(),
            carpeta_modelos: PathBuf::new(),
            cuentas: BTreeMap::new(),
            cuentas_web: std::collections::BTreeSet::new(),
            accesos: BTreeMap::new(),
            claves_por_borrar: std::collections::BTreeSet::new(),
            paginas_aqui: true,
            de_windows: BTreeMap::new(),
            tiempo_jugado: BTreeMap::new(),
            costumbres: undaload_brain::acciones::Costumbres::default(),
            arreglos: Vec::new(),
            musica: crate::musica::Ajustes::default(),
            cine: crate::reproduccion::cine::Gustos::default(),
            volumen: 80.0,
            dice_lo_que_dura: false,
            tamano_subtitulos: 100.0,
            desfases: BTreeMap::new(),
            flotante_lado: LADO_FLOTANTE,
            red_local_explicada: false,
            descargas_por_estrenar: false,
            descargas_sin_permiso: false,
            red_por_estrenar: false,
            ultima_tele: String::new(),
            teles_con_textos_pintados: BTreeSet::new(),
            flotante_esquina: Esquina::default(),
            barra: false,
            al_cerrar: crate::marcha::SinNada::default(),
            al_salir: crate::marcha::ConAlgo::default(),
            iniciar_en_la_barra: true,
            barra_explicada: false,
            seccion: String::new(),
            orden: String::new(),
            lateral: LATERAL,
            lateral_cerrado: false,
            detalle: DETALLE,
            biblioteca: crate::biblioteca::Gustos::default(),
            lista_descargas: crate::lista::Gustos::default(),
            lo_nuevo: BTreeMap::new(),
            semana: false,
            noche: crate::noche::Noche::default(),
            reglas: crate::reglas::Reglas::default(),
            en_spotlight: true,
            mirado_el_sitio: false,
            undine: true,
            servidores_mcp: Vec::new(),
            puerta: false,
            puerta_de: Vec::new(),
            servidores_por_olvidar: BTreeSet::new(),
            claves: Vec::new(),
            claves_con_touch: false,
            atajos: BTreeMap::new(),
            atajo_global: String::new(),
            otras: serde_json::Map::new(),
        }
    }
}

impl Preferencias {
    /// Cuándo van despacio las descargas, y cuánto.
    pub fn franja_lenta(&self) -> Option<Horario> {
        let tramo = self.horario.tramo(self.horas_lentas)?;
        Some(Horario {
            bajada: NonZeroU32::new(self.lenta_bajada_kib.saturating_mul(1024)),
            subida: NonZeroU32::new(self.lenta_subida_kib.saturating_mul(1024)),
            ..tramo.franja()
        })
    }

    /// «De 8:00 a 18:00», o las suyas.
    pub fn nombre_del_horario(&self) -> String {
        match self.horario {
            Horas::Propias => crate::formato::mayuscula(&self.horas_lentas.dicho()),
            otras => otras.nombre().to_owned(),
        }
    }

    /// Las horas a las que se baja; nada es a cualquiera.
    pub fn tramo_de_bajar(&self) -> Option<Tramo> {
        match self.bajar {
            Cuando::Siempre => None,
            Cuando::DeNoche => Some(Tramo {
                desde: 23,
                hasta: 7,
                dias: Dias::Todos,
            }),
            Cuando::MisHoras => Some(self.horas_de_bajar),
        }
    }

    /// Lo mismo, para el motor.
    pub fn cuando_se_baja(&self) -> Option<Horario> {
        self.tramo_de_bajar().map(Tramo::franja)
    }

    /// Lee las guardadas en `ruta`. Si están dañadas valen las de antes del último cambio, y lo dañado
    /// se aparta.
    pub fn leer(ruta: &Path) -> Self {
        let mut leidas = Self::guardadas(ruta).unwrap_or_default();
        leidas.musica.arreglar();
        leidas.cine.arreglar();
        leidas.sin_lo_vetado();
        leidas
    }

    /// Quita lo que no se busca ni se enseña de lo que guardó una versión anterior o viene de otra copia.
    pub(crate) fn sin_lo_vetado(&mut self) {
        let vale = |texto: &str| !veto::vetado(texto, Donde::Corriente);
        self.recientes.retain(|r| vale(r));
        self.titulos.retain(|_, t| vale(t));
        self.tarjetas.retain(|_, t| vale(t));
        self.personas.retain(|p| vale(&p.nombre));
    }

    /// Como [`Self::leer`]; nada si no las había o no se entienden ni las de antes.
    pub fn guardadas(ruta: &Path) -> Option<Self> {
        guardado::leer(ruta, |datos| {
            Self::entender(datos, &ruta.with_extension("sin-entender.json"))
        })
        .map(Self::con_la_voz_estrenada)
    }

    /// Quien viene de una versión sin voz los estrena encendidos, una sola vez: venían apagados y no se guardaba si era
    /// a propósito. Las novedades lo cuentan, con el interruptor al lado.
    fn con_la_voz_estrenada(mut self) -> Self {
        if !std::mem::replace(&mut self.voz_estrenada, true) {
            (self.sonidos, self.voz_undine) = (true, None);
        }
        self
    }

    /// Un solo valor que no se entienda, como un modo que solo tenga otra versión, no puede devolver a
    /// fábrica los demás: entre ellos están la VPN y Tor. Entonces se guarda en `copia` lo que había.
    fn entender(datos: &[u8], copia: &Path) -> Option<Self> {
        let (leidas, enteras) = Self::lo_que_se_entienda(datos)?;
        if !enteras {
            let _ = guardado::guardar(copia, datos).ha_fallado("ajustes");
        }
        Some(leidas)
    }

    /// Los que dejó otra versión, sin escribir nada: para salir por donde haya elegido la persona.
    pub(crate) fn de_otra_version(ruta: &Path) -> Option<Self> {
        let (leidas, _) = Self::lo_que_se_entienda(&std::fs::read(ruta).ok()?)?;
        Some(leidas)
    }

    /// Y si se ha entendido todo.
    fn lo_que_se_entienda(datos: &[u8]) -> Option<(Self, bool)> {
        use serde_json::{Map, Value};
        if let Ok(leidas) = serde_json::from_slice(datos) {
            return Some((leidas, true));
        }
        let campos: Map<String, Value> = serde_json::from_slice(datos).ok()?;
        let leer = |campos: &Map<String, Value>| {
            serde_json::from_value::<Self>(Value::Object(campos.clone())).ok()
        };
        let mut entendidos = Map::new();
        for (nombre, valor) in campos {
            entendidos.insert(nombre.clone(), valor);
            if leer(&entendidos).is_none() {
                entendidos.remove(&nombre);
            }
        }
        Some((leer(&entendidos)?, false))
    }

    /// Guarda en `ruta`, de golpe: un corte no deja el archivo a medias.
    pub fn guardar(&self, ruta: &Path) -> Result<(), String> {
        let datos = serde_json::to_vec_pretty(self).map_err(|e| causa(&e))?;
        guardado::guardar_con_anterior(ruta, &datos).map_err(|e| causa(&e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn carpeta(nombre: &str) -> PathBuf {
        let c =
            std::env::temp_dir().join(format!("undaload-prefs-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&c);
        std::fs::create_dir_all(&c).unwrap();
        c
    }

    /// Los de una versión sin voz se encienden al leerlos, y lo que se apague después se queda apagado.
    #[test]
    fn la_voz_se_enciende_una_sola_vez() {
        let ruta = carpeta("voz").join("ajustes.json");
        std::fs::write(&ruta, br#"{"sonidos": false, "volumen": 60.0}"#).unwrap();
        let mut p = Preferencias::leer(&ruta);
        assert!(p.sonidos && p.habla_undine() && !p.sonidos_elegidos);
        assert!(
            (p.volumen - 60.0).abs() < f32::EPSILON,
            "lo demás, como estaba"
        );
        p.elegir_sonidos(false, false);
        p.guardar(&ruta).unwrap();
        let p = Preferencias::leer(&ruta);
        assert!(!p.sonidos && !p.habla_undine() && p.sonidos_elegidos);
    }

    #[test]
    fn lo_que_falta_viene_de_fabrica_y_lo_de_otra_version_se_conserva() {
        let c = carpeta("version");
        let ruta = c.join("ajustes.json");
        std::fs::write(&ruta, r#"{"tema":"claro","de_otra_version":{"a":[3]}}"#).unwrap();
        let mut leidas = Preferencias::leer(&ruta);
        assert_eq!(leidas.tema, "claro");
        assert!(leidas.instalar_asistente);
        assert!(!leidas.motor_asistente_elegido);
        assert!(leidas.direccion_asistente.is_empty());
        leidas.volumen = 33.0;
        leidas.guardar(&ruta).unwrap();
        assert_eq!(Preferencias::leer(&ruta), leidas);
        let guardado: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&ruta).unwrap()).unwrap();
        assert_eq!(guardado["de_otra_version"]["a"][0], 3);
        std::fs::remove_dir_all(c).unwrap();
    }

    #[test]
    fn lo_vetado_que_guardo_una_version_anterior_se_va_al_leer() {
        let c = carpeta("vetado");
        let ruta = c.join("ajustes.json");
        let vetado = crate::consultor::vetada_de_muestra();
        let mut p = Preferencias {
            recientes: vec!["sintel".to_owned(), vetado.clone()],
            ..Preferencias::default()
        };
        p.titulos.insert("a".to_owned(), vetado.clone());
        p.tarjetas.insert("a".to_owned(), vetado);
        p.guardar(&ruta).unwrap();
        let leidas = Preferencias::leer(&ruta);
        assert_eq!(leidas.recientes, ["sintel"]);
        assert!(leidas.titulos.is_empty() && leidas.tarjetas.is_empty());
        std::fs::remove_dir_all(c).unwrap();
    }

    #[test]
    fn el_motor_externo_se_guarda_solo_despues_de_elegirlo() {
        let c = carpeta("motor-asistente");
        let ruta = c.join("ajustes.json");
        let preferencias = Preferencias {
            motor_asistente_elegido: true,
            direccion_asistente: "http://192.168.1.8:1234/v1".to_owned(),
            modelo_asistente: "modelo-casa".to_owned(),
            ..Preferencias::default()
        };
        preferencias.guardar(&ruta).unwrap();
        assert_eq!(Preferencias::leer(&ruta), preferencias);
        std::fs::remove_dir_all(c).unwrap();
    }

    /// Un modo que esta versión no conoce no apaga la VPN ni la búsqueda por Tor.
    #[test]
    fn un_valor_que_no_se_entiende_no_se_lleva_a_los_demas() {
        let c = carpeta("valor");
        let ruta = c.join("ajustes.json");
        let escrito = r#"{"horario":"luna llena","interfaz":"utun7","privada":true,
            "series":["Silo"],"puerto":"muchos","nuevo":1}"#;
        std::fs::write(&ruta, escrito).unwrap();
        let leidas = Preferencias::leer(&ruta);
        assert_eq!(leidas.interfaz, "utun7");
        assert!(leidas.privada);
        assert_eq!(leidas.series, ["Silo"]);
        assert_eq!((leidas.horario, leidas.puerto), (Horas::Nunca, 0));
        assert_eq!(leidas.otras["nuevo"], 1);
        let copia = c.join("ajustes.sin-entender.json");
        assert_eq!(std::fs::read_to_string(copia).unwrap(), escrito);
        std::fs::remove_dir_all(c).unwrap();
    }

    #[test]
    fn los_limites_y_i2p_nuevos_empiezan_en_automatico_y_se_guardan() {
        let c = carpeta("red-automatica");
        let ruta = c.join("ajustes.json");
        std::fs::write(&ruta, r#"{"puerto":0}"#).unwrap();
        let mut leidas = Preferencias::leer(&ruta);
        assert_eq!(leidas.conexiones_por_torrent, None);
        assert_eq!(leidas.conexiones_totales, None);
        assert!(!leidas.i2p);

        leidas.puerto = 51413;
        leidas.conexiones_por_torrent = Some(256);
        leidas.conexiones_totales = Some(512);
        leidas.i2p = true;
        leidas.guardar(&ruta).unwrap();
        assert_eq!(Preferencias::leer(&ruta), leidas);
        std::fs::remove_dir_all(c).unwrap();
    }

    #[test]
    fn danadas_o_vacias_valen_las_de_antes() {
        for danado in ["", "{roto", "[]", "\0\0\0"] {
            let c = carpeta("danadas");
            let ruta = c.join("ajustes.json");
            let buenas = Preferencias {
                interfaz: "utun7".into(),
                ..Preferencias::default()
            };
            buenas.guardar(&ruta).unwrap();
            Preferencias {
                volumen: 5.0,
                ..buenas.clone()
            }
            .guardar(&ruta)
            .unwrap();
            std::fs::write(&ruta, danado).unwrap();
            // Se leen más de una vez al arrancar.
            assert_eq!(Preferencias::leer(&ruta), buenas);
            assert_eq!(Preferencias::leer(&ruta), buenas);
            let apartado = std::fs::read_dir(&c)
                .unwrap()
                .flatten()
                .find(|e| e.file_name().to_string_lossy().contains("corrupto"))
                .expect("lo dañado se aparta entero");
            assert_eq!(std::fs::read_to_string(apartado.path()).unwrap(), danado);
            std::fs::remove_dir_all(c).unwrap();
        }
    }
}
