//! Lo que se dicen la app y el proceso del reproductor: un JSON por línea. La app ordena por la
//! entrada estándar y el reproductor cuenta por la salida.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Lo que la app pide. No hay más órdenes que estas: aunque mpv sabe hacer muchas otras cosas, no
/// se le pueden pedir desde aquí.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Orden {
    /// Lo que hay que saber de lo que se va a abrir, antes de abrirlo.
    AntesDeAbrir {
        /// Dirección del servidor local con su sonido, si va aparte.
        sonido: Option<String>,
        /// No empieza por el principio, y dice de qué segundo es: se cuenta desde ese.
        a_medias: bool,
        /// Está a mano y este Mac tiene poca memoria: se lee poco por delante.
        leer_poco: bool,
    },
    /// Empieza a ver `url` desde un segundo.
    Abrir {
        /// Dirección del servidor local.
        url: String,
        /// Segundo en el que empezar.
        desde: f64,
        /// Volumen, de 0 a [`VOLUMEN_MAXIMO`].
        volumen: f64,
        /// Enseñar ese segundo y esperar.
        pausa: bool,
        /// Es una lista de trozos que genera la app y que aún crece. Nunca un archivo de fuera: es lo
        /// único que puede llevar a abrir otras direcciones.
        lista: bool,
        /// Solo se oye: la carátula que lleve no se decodifica aquí.
        de_audio: bool,
    },
    /// Empieza a ver un disco, que está donde se le dejó leer al arrancar.
    AbrirDisco {
        /// La imagen, o la carpeta en la que está.
        ruta: PathBuf,
        /// Es un Blu-ray, y no un DVD.
        bluray: bool,
        /// Segundo en el que empezar.
        desde: f64,
        /// Volumen, de 0 a [`VOLUMEN_MAXIMO`].
        volumen: f64,
        /// Enseñar ese segundo y esperar.
        pausa: bool,
    },
    /// Pasa a otro título del disco o a otro montaje del archivo.
    Montaje(i64),
    /// Una tecla del menú del disco.
    Menu(TeclaMenu),
    /// Lo que suena detrás de lo de ahora, sin cortes. Sustituye a lo que hubiera detrás.
    Despues {
        /// Dirección del servidor local.
        url: String,
    },
    /// Detrás ya no va nada.
    SinDespues,
    /// Pasa ya a lo de detrás.
    Pasar,
    /// Lleva el sonido de lo que se oye ahora a `hasta`, de 0 a 1, en esos segundos. No toca el volumen de
    /// la persona.
    Fundir {
        /// Cuánto se oye al acabar: 0 es nada y 1, todo.
        hasta: f64,
        /// Lo que tarda.
        segundos: f64,
    },
    /// Iguala lo fuerte que suena cada cosa, con lo que diga su archivo.
    Nivelar(Nivelado),
    /// Decibelios de cada banda de [`BANDAS`].
    Ecualizar([f32; BANDAS.len()]),
    /// Cada cuántos segundos se cuenta por dónde va.
    Cadencia(f64),
    /// Pausa o sigue.
    Pausa(bool),
    /// Va a un segundo. Sin `exacto` cae en el fotograma clave más cercano, que es inmediato.
    Ir {
        /// Segundo.
        segundo: f64,
        /// Afinar hasta el fotograma.
        exacto: bool,
    },
    /// Va a la frase siguiente de los subtítulos o, hacia atrás, al principio de la que se ve; recién salida, a la
    /// de antes.
    Frase(Sentido),
    /// Volumen, de 0 a [`VOLUMEN_MAXIMO`]. Por encima de 100 se refuerza sin que sature.
    Volumen(f64),
    /// Quita o devuelve el sonido.
    Silencio(bool),
    /// Pista de sonido, por su número.
    Audio(i64),
    /// Pista de subtítulos; `None` los quita.
    Subtitulos(Option<i64>),
    /// Unos segundos subtítulos, arriba, a la vez que los otros; `None` los quita.
    SegundosSubtitulos(Option<i64>),
    /// Cómo se ven los subtítulos.
    AspectoSubtitulos(Aspecto),
    /// Enseña una frase con ese aspecto en lugar de los subtítulos, o vuelve a ellos.
    ProbarSubtitulos(bool),
    /// Los controles tapan esa parte de abajo, de 0 a 1: los subtítulos que irían ahí se ponen encima. Los que
    /// la pista coloca en otro sitio no se mueven.
    ApartarSubtitulos {
        /// Lo que tapan del alto; 0 los devuelve a su sitio.
        parte: f32,
        /// Sin llevarlos hasta allí.
        de_golpe: bool,
    },
    /// En pausa, el fotograma siguiente o el anterior.
    Fotograma(Sentido),
    /// Cómo se ve la imagen.
    Revelar(Revelado),
    /// Copia lo que se ve ahora a su tamaño de verdad, con sus subtítulos si los hay.
    Capturar,
    /// Lo que se le hace al sonido para oír mejor lo que se dice.
    Voces(Voces),
    /// El sonido sale como está en el archivo, para que lo abra el receptor.
    SinTocar(bool),
    /// Lo que se repite.
    Repetir(Repeticion),
    /// Por dónde suena, con el identificador que le da macOS; `None` es por donde suene el Mac.
    Salida(Option<String>),
    /// Cuenta cada segundo lo que pasa por dentro, o deja de contarlo.
    Medir(bool),
    /// Añade un archivo de subtítulos.
    AnadirSubtitulos {
        /// Dirección del servidor local.
        url: String,
        /// Cómo se llama en la lista.
        titulo: String,
        /// Idioma, si se sabe.
        idioma: Option<String>,
        /// Ponerlos ya.
        elegir: bool,
    },
    /// Añade el sonido de otro archivo y, si se dice, lo pone.
    AnadirSonido {
        /// Dirección del servidor local.
        url: String,
        /// Cómo se llama en la lista.
        titulo: String,
        /// Ponerlo ya.
        elegir: bool,
    },
    /// Olvida una pista de subtítulos añadida.
    QuitarSubtitulos(i64),
    /// Segundos que se retrasan los subtítulos; en negativo se adelantan.
    Retraso(f64),
    /// Tamaño de los subtítulos: 1 es el suyo.
    EscalaSubtitulos(f64),
    /// Segundos que se retrasa el sonido respecto a la imagen; en negativo se adelanta.
    Desfase(f64),
    /// A cuántas veces su velocidad se ve; el tono de las voces no cambia.
    Velocidad(f64),
    /// Píxeles que ocupa la imagen en la ventana.
    Tamano {
        /// Ancho.
        ancho: u32,
        /// Alto.
        alto: u32,
    },
    /// La app ha terminado con esa superficie: se puede volver a pintar en ella.
    Libre(u32),
    /// Si lo que se vea en HDR se entrega con toda su luz, en superficies amplias, o pasado a la luz de siempre,
    /// que es como empieza. A lo que no es HDR no le cambia nada.
    Amplia(bool),
}

/// Hasta dónde sube el volumen. A 200 se oye el doble de fuerte que a 100.
pub const VOLUMEN_MAXIMO: f64 = 200.0;

/// Hacia dónde se va.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sentido {
    /// Hacia delante.
    Adelante,
    /// Hacia atrás.
    Atras,
}

/// Lo que se repite.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Repeticion {
    /// Nada.
    #[default]
    No,
    /// Entero, una y otra vez.
    Entero,
    /// Un trozo.
    Trozo {
        /// Segundo en el que empieza.
        desde: f64,
        /// Segundo en el que acaba.
        hasta: f64,
    },
}

/// Cómo se ve la imagen. De serie, como viene.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Revelado {
    /// Luz, de -100 a 100.
    pub brillo: i8,
    /// Diferencia entre lo claro y lo oscuro.
    pub contraste: i8,
    /// Viveza de los colores.
    pub saturacion: i8,
    /// Luz de las sombras.
    pub gamma: i8,
    /// Tono de los colores.
    pub tono: i8,
    /// Ancho entre alto al que se estira; sin nada, el suyo.
    pub forma: Option<f32>,
    /// Ancho entre alto al que se recorta, por el centro.
    pub recorte: Option<f32>,
    /// Cuartos de vuelta, en el sentido del reloj.
    pub giro: u8,
    /// Dada la vuelta de lado a lado.
    pub espejo: bool,
    /// Llena la ventana aunque se pierda algo por los bordes.
    pub llenar: bool,
    /// Cuánto se acerca: 0 es nada y 1, el doble.
    pub zum: f32,
    /// Qué se hace con las rayas de la tele de antes.
    pub rayas: Rayas,
    /// Cómo se agranda lo que tiene menos puntos que la pantalla.
    pub mejora: Mejora,
    /// La abre el procesador y no el chip de vídeo, que con algunos archivos la saca rota.
    pub sin_chip: bool,
}

/// Cómo se agranda un vídeo antiguo o pequeño.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mejora {
    /// Como siempre.
    #[default]
    Ninguna,
    /// Lo rodado con una cámara: bordes limpios, sin inventar nada.
    Pelicula,
    /// Lo dibujado: rehace las líneas.
    Dibujos,
}

/// Qué se hace con las rayas de un vídeo entrelazado.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Rayas {
    /// Se quitan si las trae.
    #[default]
    Solas,
    /// Se quitan aunque el archivo diga que no las trae.
    Quitar,
    /// Se dejan.
    Dejar,
}

/// Lo que se le hace al sonido para oír mejor lo que se dice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Voces {
    /// Las voces, por delante de la música y del ruido.
    pub claras: bool,
    /// De noche: lo flojo se oye y lo fuerte no molesta.
    pub noche: bool,
}

/// Cómo se ven los subtítulos.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Aspecto {
    /// Los que traen su propio aspecto lo conservan.
    pub respetar: bool,
    /// Familia de letra; vacía es la de siempre.
    pub letra: String,
    /// Color de la letra: rojo, verde y azul.
    pub color: [u8; 3],
    /// Lo que los separa de la imagen.
    pub borde: Borde,
    /// De qué color es la franja o la caja, si la llevan.
    pub fondo: [u8; 3],
    /// Cuánto tapa, de 0 a 100. Sin decirlo, lo de cada una: la caja, todo, y la franja deja ver la imagen.
    pub opacidad: Option<f32>,
    /// En negrita.
    pub negrita: bool,
    /// Altura a la que van, de 0, arriba, a 100, abajo.
    pub altura: f32,
}

impl Default for Aspecto {
    fn default() -> Self {
        Self {
            respetar: true,
            letra: String::new(),
            color: [255; 3],
            borde: Borde::Contorno,
            fondo: [0; 3],
            opacidad: None,
            negrita: false,
            altura: 100.0,
        }
    }
}

/// Lo que separa unos subtítulos de la imagen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Borde {
    /// Una línea negra alrededor de cada letra.
    #[default]
    Contorno,
    /// Una sombra suave.
    Sombra,
    /// Una franja oscura detrás, que deja ver la imagen.
    Franja,
    /// Una caja negra detrás.
    Caja,
}

impl Borde {
    /// Cuánto tapa lo que lleva detrás, de 0 a 100, si no se ha dicho otra cosa. Nada si no lleva nada.
    #[must_use]
    pub fn tapa(self) -> Option<f32> {
        match self {
            Self::Contorno | Self::Sombra => None,
            Self::Franja => Some(55.0),
            Self::Caja => Some(100.0),
        }
    }
}

/// Las bandas del ecualizador, en hercios: una por octava.
pub const BANDAS: [u32; 10] = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16_000];
/// Lo más que se sube o se baja una banda, en decibelios.
pub const TOPE_BANDA: f32 = 12.0;

/// Con qué se iguala el volumen de unas canciones y otras.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Nivelado {
    /// Cada una suena como se grabó.
    #[default]
    No,
    /// Todas igual de fuerte.
    Cancion,
    /// Los discos igual de fuerte, y dentro de cada uno se respetan las diferencias.
    Disco,
}

/// Lo que el reproductor cuenta.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Suceso {
    /// La biblioteca está cargada y se le puede ordenar.
    Listo,
    /// Se ha abierto el archivo de esa dirección: el que se pidió o el que iba detrás.
    Abierto(String),
    /// Lo que iba detrás no se puede oír, y por qué.
    NoAbre {
        /// Su dirección.
        url: String,
        /// Lo que dice mpv.
        motivo: String,
    },
    /// Los capítulos que trae.
    Capitulos(Vec<Capitulo>),
    /// Los títulos de un disco, o los montajes de un archivo, y cuál se ve.
    Montajes(Vec<Montaje>),
    /// Cuál de ellos se ve.
    Montaje(i64),
    /// Se ve el menú del disco, y no una película.
    EnElMenu(bool),
    /// Segundo que se está viendo.
    Tiempo(f64),
    /// Cuánto dura.
    Duracion(f64),
    /// Hasta qué segundo se ha leído ya.
    Leido(f64),
    /// En pausa o no.
    Pausa(bool),
    /// Parado porque faltan datos.
    Esperando(bool),
    /// Va a otro segundo, y la imagen que hay aún es la de antes.
    Saltando(bool),
    /// Ha llegado al final, o ha salido de él.
    Final(bool),
    /// Volumen, de 0 a 100.
    Volumen(f64),
    /// Sin sonido o con él.
    Silencio(bool),
    /// Pistas que trae.
    Pistas(Vec<Pista>),
    /// Ancho entre alto de la imagen, tal como hay que verla.
    Proporcion(f64),
    /// Superficies en las que va a pintar; sustituyen a las anteriores.
    Superficies(Vec<u32>),
    /// Hay un fotograma listo en esa superficie.
    Cuadro(u32),
    /// Lo que se ve es HDR y llega a esos nits; sin nada, no lo es.
    Brillo(Option<f32>),
    /// El vídeo HDR ya se ve con su luz en su capa, o ha vuelto a la de siempre.
    EnSuLuz(bool),
    /// Es Dolby Vision perfil 5 y va sin su filtro: los colores no salen bien.
    SinSusColores,
    /// Donde se ve ha cambiado algo que toca a la luz: la pantalla, su brillo o la batería.
    Pantalla,
    /// Lo que pasa por dentro ahora mismo.
    Medidas(Box<Medidas>),
    /// Lo que se pidió copiar está en esa superficie, hasta que se copie otra cosa.
    Captura(u32),
    /// Algo que se pidió no se ha podido hacer, y lo demás sigue. Para el diario.
    SinHacer(String),
    /// No se puede ver, y por qué.
    Fallo(String),
    /// Estaba llenando el disco, y se acaba con él.
    Llenaba,
    /// El proceso ha terminado sin que se le pidiera.
    Muerto,
}

/// Lo que se sabe de lo que se está viendo mientras se ve. Lo que falta es que mpv no lo dice.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Medidas {
    /// Contenedor: «matroska», «mov».
    pub envase: Option<String>,
    /// Píxeles de la imagen, tal como está guardada.
    pub imagen: Option<[u32; 2]>,
    /// Con qué está codificada.
    pub codec: Option<String>,
    /// La decodifica el chip de vídeo.
    pub por_el_chip: bool,
    /// Bits por color.
    pub bits: Option<u32>,
    /// Curva de luz: «pq» y «hlg» son HDR.
    pub luz: Option<String>,
    /// Colores primarios.
    pub color: Option<String>,
    /// Imágenes por segundo que dice el archivo.
    pub fotogramas: Option<f64>,
    /// Imágenes que no han llegado a verse.
    pub perdidos: u64,
    /// Se están quitando las rayas del entrelazado.
    pub sin_rayas: bool,
    /// Bits por segundo de la imagen.
    pub caudal_imagen: Option<f64>,
    /// Con qué está codificado el sonido.
    pub sonido: Option<String>,
    /// Muestras por segundo.
    pub muestreo: Option<u32>,
    /// Canales que trae.
    pub canales: Option<u32>,
    /// Bits por segundo del sonido.
    pub caudal_sonido: Option<f64>,
    /// Segundos ya leídos por delante.
    pub por_delante: Option<f64>,
}

/// Un capítulo del archivo.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Capitulo {
    /// Cómo se llama, si lo dice.
    pub titulo: Option<String>,
    /// Segundo en el que empieza.
    pub desde: f64,
}

/// Uno de los títulos de un disco, o de los montajes que trae un archivo.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Montaje {
    pub id: i64,
    /// Como lo dice el archivo.
    pub titulo: Option<String>,
    /// Es el menú del disco.
    pub menu: bool,
}

/// Lo que se le puede decir al menú de un disco.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TeclaMenu {
    Arriba,
    Abajo,
    Izquierda,
    Derecha,
    Elegir,
    /// Vuelve al menú, o sale del de dentro.
    Volver,
}

/// De qué es una pista.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tipo {
    /// Imagen.
    Imagen,
    /// Carátula o foto fija.
    Caratula,
    /// Sonido.
    Audio,
    /// Subtítulos.
    Subtitulos,
}

/// Una pista del archivo o añadida después.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pista {
    /// Número dentro de su tipo.
    pub id: i64,
    /// De qué es.
    pub tipo: Tipo,
    /// Título, si lo trae.
    pub titulo: Option<String>,
    /// Código de idioma, si lo trae.
    pub idioma: Option<String>,
    /// Con qué está codificada.
    pub codec: Option<String>,
    /// Variante de la codificación.
    pub perfil: Option<String>,
    /// Número de flujo dentro del archivo.
    pub flujo: Option<u32>,
    /// Cuántos canales tiene, si es de sonido.
    pub canales: Option<u32>,
    /// Dirección de la que salió, si se añadió aparte.
    pub origen: Option<String>,
    /// Es la que se ve o se oye.
    pub puesta: bool,
    /// Son los segundos subtítulos.
    #[serde(default)]
    pub segunda: bool,
    /// Solo traduce lo que se dice en otro idioma.
    #[serde(default)]
    pub forzada: bool,
    /// Cuenta también lo que se oye.
    #[serde(default)]
    pub para_sordos: bool,
    /// Cuenta también lo que se ve.
    #[serde(default)]
    pub para_ciegos: bool,
    /// Tamaño de la imagen, si lo es.
    #[serde(default)]
    pub medida: Option<[u32; 2]>,
}

/// Más capítulos que estos no los trae ningún libro.
const MAX_CAPITULOS: usize = 2_000;

/// Lee los capítulos que da mpv, en orden y sin repetir sitio.
pub(crate) fn leer_capitulos(json: &str) -> Vec<Capitulo> {
    let Ok(serde_json::Value::Array(lista)) = serde_json::from_str(json) else {
        return Vec::new();
    };
    let mut capitulos: Vec<Capitulo> = lista
        .iter()
        .take(MAX_CAPITULOS)
        .filter_map(|c| {
            let titulo = c.get("title").and_then(|t| t.as_str()).map(str::trim);
            Some(Capitulo {
                titulo: titulo
                    .filter(|t| !t.is_empty())
                    .map(|t| t.chars().take(200).collect()),
                desde: c.get("time")?.as_f64().filter(|t| t.is_finite())?.max(0.0),
            })
        })
        .collect();
    capitulos.sort_by(|a, b| a.desde.total_cmp(&b.desde));
    capitulos.dedup_by(|b, a| b.desde - a.desde < 0.01);
    capitulos
}

/// Lee los títulos o los montajes que da mpv. Con uno solo no hay nada que elegir.
pub(crate) fn leer_montajes(json: &str) -> Vec<Montaje> {
    const MAX: usize = 200;
    let Ok(serde_json::Value::Array(lista)) = serde_json::from_str(json) else {
        return Vec::new();
    };
    let montajes: Vec<Montaje> = lista
        .iter()
        .take(MAX)
        .filter_map(|m| {
            let titulo = m.get("title").and_then(|t| t.as_str()).map(str::trim);
            Some(Montaje {
                id: m.get("id")?.as_i64()?,
                menu: titulo == Some("Disc Menu"),
                titulo: titulo
                    .filter(|t| !t.is_empty())
                    .map(|t| t.chars().take(200).collect()),
            })
        })
        .collect();
    if montajes.len() < 2 {
        return Vec::new();
    }
    montajes
}

/// Lee la lista de pistas que da mpv.
pub(crate) fn leer_pistas(json: &str) -> Vec<Pista> {
    let Ok(serde_json::Value::Array(lista)) = serde_json::from_str(json) else {
        return Vec::new();
    };
    lista
        .iter()
        .filter_map(|p| {
            let texto = |clave: &str| {
                p.get(clave)
                    .and_then(|v| v.as_str())
                    .filter(|t| !t.trim().is_empty())
                    .map(|t| t.chars().take(120).collect())
            };
            let numero = |clave: &str| {
                p.get(clave)
                    .and_then(|v| v.as_u64())
                    .and_then(|n| n.try_into().ok())
            };
            let consta = |clave: &str| p.get(clave).and_then(|v| v.as_bool()) == Some(true);
            let elegida = consta("selected");
            // Con dos subtítulos a la vez los dos están elegidos: este número dice cuál es cada uno.
            let segunda = elegida && p.get("main-selection").and_then(|v| v.as_i64()) == Some(1);
            Some(Pista {
                id: p.get("id")?.as_i64()?,
                tipo: match p.get("type")?.as_str()? {
                    "video" if consta("image") || consta("albumart") => Tipo::Caratula,
                    "video" => Tipo::Imagen,
                    "audio" => Tipo::Audio,
                    "sub" => Tipo::Subtitulos,
                    _ => return None,
                },
                titulo: texto("title"),
                idioma: texto("lang"),
                codec: texto("codec"),
                perfil: texto("codec-profile"),
                flujo: numero("ff-index"),
                canales: numero("demux-channel-count"),
                origen: p
                    .get("external-filename")
                    .and_then(|v| v.as_str())
                    .map(str::to_owned),
                puesta: elegida && !segunda,
                segunda,
                forzada: consta("forced"),
                para_sordos: consta("hearing-impaired"),
                para_ciegos: consta("visual-impaired"),
                medida: numero("demux-w")
                    .zip(numero("demux-h"))
                    .map(|(ancho, alto)| [ancho, alto]),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_leen_las_pistas_de_mpv() {
        let json = r#"[
            {"id":1,"type":"video","image":false,"albumart":false,"selected":true,"codec":"h264"},
            {"id":1,"type":"audio","title":"English Stereo","lang":"eng","demux-channel-count":2,"selected":true,"codec":"aac","codec-profile":"LC","ff-index":1,"visual-impaired":true},
            {"id":2,"type":"sub","title":"  ","lang":"spa","forced":true,"hearing-impaired":false,"selected":true,"main-selection":1,"external":true,"external-filename":"http://127.0.0.1:1/x/a.srt"},
            {"id":2,"type":"video","image":true,"albumart":true,"selected":false},
            {"id":9,"type":"otra"}, {"type":"sub"}, 7
        ]"#;
        let pistas = leer_pistas(json);
        assert_eq!(pistas.len(), 4);
        assert_eq!(pistas[1].canales, Some(2));
        assert_eq!(pistas[1].codec.as_deref(), Some("aac"));
        assert_eq!(pistas[1].flujo, Some(1));
        assert_eq!(pistas[2].titulo, None);
        assert!(pistas[2].segunda && !pistas[2].puesta);
        assert!(pistas[2].forzada && !pistas[2].para_sordos && !pistas[1].forzada);
        assert!(pistas[1].puesta && !pistas[1].segunda);
        assert_eq!(pistas[2].idioma.as_deref(), Some("spa"));
        assert_eq!(
            pistas[2].origen.as_deref(),
            Some("http://127.0.0.1:1/x/a.srt")
        );
        assert!(pistas[1].para_ciegos && !pistas[2].para_ciegos);
        assert_eq!(pistas[1].origen, None);
        assert_eq!(pistas[3].tipo, Tipo::Caratula);
        assert!(leer_pistas("no es json").is_empty());
    }

    #[test]
    fn se_leen_los_capitulos_de_mpv() {
        let json =
            r#"[{"title":"Dos","time":60.5},{"title":" ","time":0},{"time":-3},{"title":"x"},9]"#;
        let leidos = leer_capitulos(json);
        assert_eq!(
            leidos.len(),
            2,
            "el del segundo cero y el del segundo sesenta"
        );
        assert_eq!((leidos[0].titulo.as_deref(), leidos[0].desde), (None, 0.0));
        assert_eq!(leidos[1].titulo.as_deref(), Some("Dos"));
        assert!(leer_capitulos("{}").is_empty());
    }

    #[test]
    fn una_orden_cabe_en_una_linea_y_vuelve_igual() {
        let orden = Orden::AnadirSubtitulos {
            url: "http://127.0.0.1:1/a/b.srt".into(),
            titulo: "Con\nsalto".into(),
            idioma: None,
            elegir: true,
        };
        let linea = serde_json::to_string(&orden).expect("se escribe");
        assert!(!linea.contains('\n'));
        assert_eq!(
            serde_json::from_str::<Orden>(&linea).expect("se lee"),
            orden
        );
    }
}
