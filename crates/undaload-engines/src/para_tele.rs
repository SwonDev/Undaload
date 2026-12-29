//! Deja un archivo como lo admite la tele elegida y se lo ofrece en la red de casa.
//!
//! Lo que la tele abre se da tal cual. Lo demás se pasa sobre la marcha con el ffmpeg de la app: si
//! decodifica la imagen, se copia sin tocarla y solo cambia el envase. A las de Apple y a las de Google
//! les llega en trozos de MP4; a las demás, que no los entienden, en un solo archivo que va creciendo.
//! Los subtítulos de texto van aparte y los pinta la tele; los que son dibujos, o los que ella no
//! enseña, se pintan en la imagen. El conversor trabaja encerrado y al ritmo al que se ve, y lo que
//! deja se borra al soltar el envío.

use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::process::Command;
use tokio::sync::watch;

use crate::Result;
use crate::componentes::{Componente, EstadoComponente, GestorComponentes};
use crate::emision::{EnCasa, Fuente, Origen, Quien};
use crate::procesos::Testigo;
use crate::salud::{self, CausaFallo, ESPACIO_MINIMO_BYTES};
use crate::sin_hdr;
use crate::tecnica::Luz;
use crate::tele::textos::{self, Formato};
use crate::tele::{Admite, Familia, Puesta, Textos};
use crate::video::segundos_listados;
use undaload_sistema::caja::Caja;

/// Con qué empiezan las carpetas de lo convertido; sigue el número del proceso.
const RESTOS: &str = "undaload-tele-";
const LISTA: &str = "lista.m3u8";
/// La que junta la imagen con sus subtítulos. La escribe la app: la del conversor no menciona la
/// imagen hasta que ha terminado.
const MAESTRA: &str = "maestra.m3u8";
/// La de los trozos de subtítulos; el nombre lo pone el conversor a partir de [`LISTA`].
const LEIBLE: &str = "lista_vtt.m3u8";
/// Unos subtítulos sueltos, copiados junto a los trozos y ya en UTF-8.
const SUELTOS: &str = "sueltos";
/// Los que se van a pintar en la imagen.
const POR_PINTAR: &str = "pintar.ass";
/// Los que se van a mover.
const POR_MOVER: &str = "mover.srt";
/// Lo que se manda seguido, en un solo archivo.
const SEGUIDO: &str = "seguido.ts";
const MUSICA: &str = "musica.mp3";
/// Con esto escrito, una tele ya tiene para empezar.
const PARA_EMPEZAR: u64 = 3 * 1024 * 1024;
/// Una canción se convierte entera antes de mandarla, y así se puede saltar por ella. Lo que dura más
/// se manda mientras se hace.
const CANCION: f64 = 1_800.0;
const ESPERA_CANCION: Duration = Duration::from_secs(40);
/// Leer un archivo entero para sacar sus subtítulos: 20 GB son unos segundos en el disco del Mac y varios
/// minutos en uno externo lento.
const ESPERA_SACAR: Duration = Duration::from_secs(45);
/// Lo que se espera a unos subtítulos sueltos que aún están bajando antes de enviar sin ellos.
const ESPERA_SUBTITULOS: Duration = Duration::from_secs(20);
/// Bits por segundo de la imagen cuando hay que recodificarla.
const RECODIFICADA: u64 = 8_000_000;
/// Un fotograma clave más lejano que esto no es de este sitio: el archivo no cuenta desde cero.
const GOP_MAXIMO: f64 = 60.0;
/// Trozos que tienen que estar listos antes de ofrecerlo: con menos, la tele se para al empezar.
const PRIMEROS: usize = 2;
/// Sin ningún trozo nuevo en este tiempo, lo que falta no está bajando.
const SIN_AVANCE: Duration = Duration::from_secs(90);
/// Lo que se espera a que el archivo diga qué luz trae. Sin saberlo, se da como hasta ahora.
const PARA_MIRAR: Duration = Duration::from_secs(10);

/// Una pista de las que se van a enviar.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Flujo {
    /// Número dentro del archivo.
    pub numero: u32,
    /// Con qué está codificada, como lo llama ffmpeg.
    pub codec: String,
    /// Variante, si se sabe.
    pub perfil: Option<String>,
    /// Con qué luz lo ve quien no entiende Dolby Vision, si es una imagen y ya se ha mirado.
    pub luz: Option<Luz>,
}

impl Flujo {
    /// Puede traer HDR: con ocho bits, no.
    fn puede_brillar(&self) -> bool {
        matches!(self.codec.as_str(), "hevc" | "av1" | "vp9")
            && self
                .perfil
                .as_deref()
                .is_none_or(|p| !matches!(p, "Main" | "Profile 0") || self.codec == "av1")
    }
}

/// Los subtítulos que se están viendo.
#[derive(Clone, Debug)]
pub enum Subtitulos {
    /// Una pista del propio archivo.
    Dentro(Flujo),
    /// Un archivo aparte.
    Suelto(Origen),
}

impl Subtitulos {
    /// ¿Son de texto? Los que son dibujos, como los de Blu-ray y DVD, se pintan en la imagen.
    #[must_use]
    pub fn enviables(codec: &str) -> bool {
        matches!(
            codec,
            "subrip" | "srt" | "ass" | "ssa" | "webvtt" | "mov_text" | "text"
        )
    }

    fn son_dibujos(codec: &str) -> bool {
        matches!(
            codec,
            "hdmv_pgs_subtitle" | "dvd_subtitle" | "dvb_subtitle" | "xsub"
        )
    }
}

/// Cuánto se toca lo que se envía. Se sube un escalón cada vez que la tele no puede con lo que se le da.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Nivel {
    /// Lo menos posible.
    #[default]
    ComoVenga,
    /// Con otro envase, aunque parezca que lo abre.
    Convertido,
    /// Todo de nuevo, en lo que abre cualquier tele.
    DelTodo,
}

/// Una pista y el nombre con el que se ha sacado.
type Sacado = (u32, &'static str);

/// Los subtítulos ya sacados de un archivo, por pista y nombre: en lo convertido, cada salto es preparar otra
/// vez, y no hay por qué volver a leerlo entero.
#[derive(Clone, Debug, Default)]
pub struct Sacados(Arc<Mutex<HashMap<Sacado, Arc<Vec<u8>>>>>);

impl Sacados {
    fn de(&self, pista: u32, nombre: &'static str) -> Option<Arc<Vec<u8>>> {
        let sacados = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        sacados.get(&(pista, nombre)).cloned()
    }

    fn guardar(&self, pista: u32, nombre: &'static str, datos: Vec<u8>) {
        let mut sacados = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        sacados.insert((pista, nombre), Arc::new(datos));
    }
}

/// A qué tele se envía.
#[derive(Clone, Debug, Default)]
pub struct Para {
    /// Lo que admite.
    pub admite: Admite,
    /// Quién puede pedirlo.
    pub quien: Quien,
    /// Cuánto hay que tocarlo.
    pub nivel: Nivel,
    /// Los subtítulos, pintados en la imagen: la tele no los enseña si van aparte.
    pub pintar: bool,
    /// Lo que ya se ha sacado de este mismo archivo.
    pub sacados: Sacados,
}

/// Lo que se quiere ver en la tele.
#[derive(Clone, Debug, Default)]
pub struct Encargo {
    /// Imagen, si no es algo que solo suena.
    pub imagen: Option<Flujo>,
    /// Sonido elegido.
    pub sonido: Option<Flujo>,
    /// Dirección en este Mac del sonido, si va en otro archivo que la imagen.
    pub sonido_aparte: Option<String>,
    /// Es la primera pista de sonido, la que la tele elegiría por su cuenta.
    pub sonido_primero: bool,
    /// Subtítulos que se ven, si hay.
    pub subtitulos: Option<Subtitulos>,
    /// Código de dos letras de su idioma, si se sabe.
    pub idioma: Option<&'static str>,
    /// Lo que se retrasan, en segundos.
    pub retraso: f64,
    /// Segundo desde el que se sigue.
    pub desde: f64,
    /// Cuánto dura, si se sabe.
    pub duracion: Option<f64>,
    /// La tele.
    pub para: Para,
}

/// Un archivo listo para la tele. Al soltarlo deja de ofrecerse y se borra lo convertido.
#[derive(Debug)]
pub struct ParaTele {
    casa: EnCasa,
    mime: String,
    empieza: f64,
    /// Lo que se ha tocado.
    hecho: Nivel,
    /// Se puede saltar por él sin prepararlo otra vez.
    entero: bool,
    subtitulos: ConSubtitulos,
    /// Dónde se piden los que van aparte.
    textos: Option<Textos>,
    conversion: Option<Conversion>,
}

/// Qué ha sido de los subtítulos que se pidieron.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConSubtitulos {
    /// No se pidieron o no se pueden enviar.
    #[default]
    No,
    /// Van dentro del archivo, y para sacarlos tiene que haber bajado entero.
    AunNo,
    /// Sacarlos de dentro tarda demasiado en este disco.
    Lentos,
    /// Los pinta la tele, que los pide aparte.
    Aparte,
    /// Van en la lista de trozos.
    EnLaLista,
    /// Van en la imagen.
    Pintados,
}

impl ConSubtitulos {
    /// Se verán en la tele.
    #[must_use]
    pub fn van(self) -> bool {
        !matches!(self, Self::No | Self::AunNo | Self::Lentos)
    }
}

impl ParaTele {
    /// Dirección para la tele.
    #[must_use]
    pub fn url(&self) -> &str {
        self.casa.url()
    }

    /// Segundo del original en el que empieza: lo convertido no trae lo anterior.
    #[must_use]
    pub fn empieza(&self) -> f64 {
        self.empieza
    }

    /// Qué ha sido de los subtítulos que se pidieron.
    #[must_use]
    pub fn subtitulos(&self) -> ConSubtitulos {
        self.subtitulos
    }

    /// El escalón siguiente, si la tele no ha podido con este.
    #[must_use]
    pub fn siguiente_nivel(&self) -> Option<Nivel> {
        match self.hecho {
            Nivel::ComoVenga if self.mime.starts_with("audio/") => Some(Nivel::DelTodo),
            Nivel::ComoVenga => Some(Nivel::Convertido),
            Nivel::Convertido => Some(Nivel::DelTodo),
            Nivel::DelTodo => None,
        }
    }

    /// La tele ha llegado a pedirlo.
    #[must_use]
    pub fn pedido(&self) -> bool {
        self.casa.pedido()
    }

    /// La persona está eligiendo tele en la lista de macOS, o ya la ha elegido.
    pub fn eligiendo(&self, si: bool) {
        self.casa.eligiendo(si);
    }

    /// Lo que hay que ponerle a la tele para verlo desde el segundo `tiempo` del original, que dura
    /// `duracion`.
    #[must_use]
    pub fn puesta(
        &self,
        numero: u64,
        titulo: &str,
        tiempo: f64,
        duracion: Option<f64>,
        sonar: bool,
    ) -> Puesta {
        Puesta {
            numero,
            url: self.url().to_owned(),
            mime: self.mime.clone(),
            titulo: titulo.to_owned(),
            de_audio: self.mime.starts_with("audio/"),
            // Lo que se manda seguido no deja saltar: empieza por donde empieza.
            desde: if self.entero || crate::emision::es_lista(&self.mime) {
                (tiempo - self.empieza).max(0.0)
            } else {
                0.0
            },
            duracion: duracion.map(|d| (d - self.empieza).max(0.0)),
            textos: self.textos.clone(),
            textos_dentro: self.subtitulos == ConSubtitulos::EnLaLista,
            entero: self.entero,
            sonar,
        }
    }

    /// Por qué se ha parado la conversión a medias, si se ha parado.
    #[must_use]
    pub fn fallo(&self) -> Option<String> {
        let c = self.conversion.as_ref()?;
        (c.terminado() == Some(false)).then(|| c.por_que())
    }

    /// ¿Se puede ir ya a ese segundo del original? En lo convertido, solo a lo que está hecho.
    #[must_use]
    pub fn llega_a(&self, segundo: f64) -> bool {
        if self.entero {
            return true;
        }
        let Some(c) = self.conversion.as_ref().filter(|c| !c.seguida) else {
            return false;
        };
        let lista = std::fs::read_to_string(c.carpeta.join(LISTA)).unwrap_or_default();
        (self.empieza..self.empieza + segundos_listados(&lista)).contains(&segundo)
    }
}

/// Mira la luz de la imagen en el propio archivo, si no se sabe: el reproductor no la cuenta por pista.
async fn mirar_la_luz(ffmpeg: &Path, origen: &Origen, e: &mut Encargo) {
    let Some(imagen) = e
        .imagen
        .as_mut()
        .filter(|i| i.luz.is_none() && i.puede_brillar())
    else {
        return;
    };
    let mirar = async {
        let mut orden = Caja {
            programa: ffmpeg,
            lee: None,
            escribe: None,
            puerto: Some(origen.puerto),
        }
        .orden()
        .ok()?;
        orden.args(["-nostdin", "-hide_banner"]);
        orden.args(["-protocol_whitelist", "http,tcp", "-i", &origen.url]);
        let salida = Command::from(orden)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .kill_on_drop(true)
            .output()
            .await
            .ok()?;
        crate::convertir::luz_de(&String::from_utf8_lossy(&salida.stderr), imagen.numero)
    };
    imagen.luz = tokio::time::timeout(PARA_MIRAR, mirar).await.ok().flatten();
}

/// Prepara `origen` para la tele. Si hace falta el conversor y no está, se instala.
///
/// # Errors
/// Si no hay red de casa, no se puede convertir o lo que falta por bajar no llega.
pub async fn preparar(
    origen: &Origen,
    encargo: &Encargo,
    componentes: Option<&GestorComponentes>,
    avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
) -> Result<ParaTele> {
    let mut encargo = encargo.clone();
    // Para dárselo tal cual no hace falta el conversor: si no está, no se instala solo para mirar.
    let ya_esta = componentes.and_then(|c| c.detectar(Componente::Conversor));
    if let Some(conversor) = ya_esta {
        mirar_la_luz(&conversor.ruta, origen, &mut encargo).await;
    }
    let quien = encargo.para.quien;
    let directo = vale_tal_cual(origen.fuente.nombre(), &encargo);
    if let Some(mime) = directo.as_ref().filter(|_| encargo.subtitulos.is_none()) {
        return Ok(ParaTele {
            casa: origen.fuente.en_casa(quien, Some(mime.clone())).await?,
            mime: mime.clone(),
            empieza: 0.0,
            hecho: Nivel::ComoVenga,
            entero: true,
            subtitulos: ConSubtitulos::No,
            textos: None,
            conversion: None,
        });
    }
    let ffmpeg = componentes
        .ok_or("falta el conversor")?
        .asegurar_conversor(avisar)
        .await?;
    mirar_la_luz(&ffmpeg, origen, &mut encargo).await;
    let encargo = &encargo;
    let mut conversion = Conversion::nueva()?;
    if encargo.imagen.is_none() {
        return conversion.musica(&ffmpeg, origen, encargo).await;
    }
    let plan = conversion
        .repartir_subtitulos(&ffmpeg, origen, encargo)
        .await;
    // Pintarlos o meterlos en una lista es convertir.
    let sin_tocar = matches!(
        plan,
        Reparto::Nada | Reparto::AunNo | Reparto::Lentos | Reparto::Aparte(_)
    );
    if let Some(mime) = directo.filter(|_| sin_tocar) {
        let casa = origen.fuente.en_casa(quien, Some(mime.clone())).await?;
        let textos = conversion.servir_aparte(&casa, &plan, encargo, 0.0).await?;
        return Ok(ParaTele {
            casa,
            mime,
            empieza: 0.0,
            hecho: Nivel::ComoVenga,
            entero: true,
            subtitulos: plan.como_van(),
            textos,
            conversion: Some(conversion),
        });
    }
    let como = Como::de(encargo, origen, &plan);
    comprobar_espacio(origen, encargo, como.copia).await?;
    if let Some(luz) = como.adapta {
        sin_hdr::preparar(&ffmpeg, luz, &conversion.carpeta).await?;
    }
    let empieza = if como.copia {
        inicio_real(&ffmpeg, origen, encargo).await
    } else {
        encargo.desde.max(0.0)
    };
    let en_lista = match &plan {
        Reparto::EnLaLista(e) => Some(e.clone()),
        _ => None,
    };
    conversion.empezar(
        &ffmpeg,
        origen,
        &argumentos(&origen.url, encargo, en_lista.as_ref(), &como),
        como.seguido,
    )?;
    conversion
        .esperar_a_los_primeros(en_lista.is_some())
        .await?;
    let (fuente, mime) = if como.seguido {
        let ruta = conversion.carpeta.join(SEGUIDO);
        let fuente = Fuente::creciendo(&ruta, conversion.acabado.clone())?;
        (fuente, encargo.para.admite.seguido())
    } else {
        let mut lista = LISTA;
        if en_lista.is_some() {
            let codecs = match encargo.para.admite.familia {
                Familia::Google => conversion.codecs().await,
                _ => None,
            };
            let ritmo = ritmo(origen.fuente.mide().await?, encargo, como.copia);
            let texto = maestra(encargo.idioma, ritmo, codecs.as_deref());
            tokio::fs::write(conversion.carpeta.join(MAESTRA), texto).await?;
            lista = MAESTRA;
        }
        let fuente = Fuente::trozos(&conversion.carpeta, lista)?;
        (fuente, "application/x-mpegurl".to_owned())
    };
    let dicho = como.seguido.then(|| mime.clone());
    let casa = fuente.en_casa(quien, dicho).await?;
    let textos = conversion
        .servir_aparte(&casa, &plan, encargo, empieza)
        .await?;
    Ok(ParaTele {
        casa,
        mime,
        empieza,
        hecho: if como.copia {
            Nivel::Convertido
        } else {
            Nivel::DelTodo
        },
        entero: false,
        subtitulos: plan.como_van(),
        textos,
        conversion: Some(conversion),
    })
}

/// Cómo se convierte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Como {
    /// La imagen se copia sin tocarla.
    copia: bool,
    /// El sonido también.
    copia_sonido: bool,
    /// En un solo archivo que va creciendo.
    seguido: bool,
    /// Los subtítulos van en la imagen.
    pinta: Pinta,
    /// Con imagen pequeña: no se sabe si la tele puede con más.
    en_hd: bool,
    /// El original es una lista de trozos que sigue llegando.
    de_lista: bool,
    /// Es un HDR que hay que pasar a la luz de siempre.
    adapta: Option<Luz>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pinta {
    Nada,
    /// Los de [`POR_PINTAR`].
    Textos,
    /// Los dibujos de esta pista.
    Dibujos(u32),
}

impl Como {
    fn de(e: &Encargo, origen: &Origen, plan: &Reparto) -> Self {
        let pinta = match plan {
            Reparto::Pintados => Pinta::Textos,
            Reparto::Encima(n) => Pinta::Dibujos(*n),
            _ => Pinta::Nada,
        };
        let admite = &e.para.admite;
        let copia = e.para.nivel < Nivel::DelTodo
            && pinta == Pinta::Nada
            && e.imagen.as_ref().is_some_and(|i| admite.imagen(i));
        Self {
            copia,
            // Recodificando la imagen, el sonido copiado empezaría antes que ella.
            copia_sonido: copia && e.sonido.as_ref().is_some_and(|s| admite.sonido(s)),
            seguido: admite.familia == Familia::Estandar,
            pinta,
            en_hd: admite.familia != Familia::Apple,
            de_lista: origen.fuente.es_de_trozos(),
            adapta: por_adaptar(e, copia),
        }
    }
}

/// La luz que hay que quitarle a la imagen, si se recodifica y es HDR.
fn por_adaptar(e: &Encargo, copia: bool) -> Option<Luz> {
    let luz = e.imagen.as_ref()?.luz?;
    (!copia && sin_hdr::hace_falta(luz)).then_some(luz)
}

/// Por dónde va a ir cada subtítulo.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Reparto {
    Nada,
    AunNo,
    Lentos,
    /// Ya están en [`POR_MOVER`]: la tele los pide en este formato.
    Aparte(Formato),
    EnLaLista(Entrada),
    /// Ya están en [`POR_PINTAR`].
    Pintados,
    /// Los dibujos de esta pista.
    Encima(u32),
}

impl Reparto {
    fn como_van(&self) -> ConSubtitulos {
        match self {
            Self::Nada => ConSubtitulos::No,
            Self::AunNo => ConSubtitulos::AunNo,
            Self::Lentos => ConSubtitulos::Lentos,
            Self::Aparte(_) => ConSubtitulos::Aparte,
            Self::EnLaLista(_) => ConSubtitulos::EnLaLista,
            Self::Pintados | Self::Encima(_) => ConSubtitulos::Pintados,
        }
    }
}

/// Bits por segundo que hay que anunciar, con margen: no se mide mientras se convierte.
fn ritmo(mide: Option<u64>, e: &Encargo, copia: bool) -> u64 {
    let medio = match (mide, e.duracion) {
        (Some(mide), Some(d)) if copia && d > 1.0 => (mide as f64 * 8.0 / d) as u64,
        _ => RECODIFICADA,
    };
    medio.saturating_mul(3) / 2
}

fn maestra(idioma: Option<&'static str>, ritmo: u64, codecs: Option<&str>) -> String {
    let codecs = codecs.map_or_else(String::new, |c| format!(",CODECS=\"{c}\""));
    let idioma = idioma.map_or_else(String::new, |i| format!(",LANGUAGE=\"{i}\""));
    format!(
        "#EXTM3U\n#EXT-X-VERSION:7\n\
         #EXT-X-MEDIA:TYPE=SUBTITLES,GROUP-ID=\"subs\",NAME=\"Subtítulos\",DEFAULT=YES,\
         AUTOSELECT=YES{idioma},URI=\"{LEIBLE}\"\n\
         #EXT-X-STREAM-INF:BANDWIDTH={ritmo}{codecs},SUBTITLES=\"subs\"\n{LISTA}\n"
    )
}

/// Lo que va a ocupar lo que queda por ver. De lo que aún está llegando no se sabe cuánto mide.
fn ocupara(mide: Option<u64>, e: &Encargo, copia: bool) -> u64 {
    let queda = e.duracion.map(|d| (d - e.desde).max(0.0));
    if let Some(mide) = mide.filter(|_| copia) {
        let parte = match (queda, e.duracion) {
            (Some(q), Some(d)) if d > 0.0 => (q / d).clamp(0.0, 1.0),
            _ => 1.0,
        };
        (mide as f64 * parte) as u64
    } else {
        // Sin saber cuánto dura, lo que mide el original es lo más parecido.
        queda.map_or(mide.unwrap_or_default(), |q| {
            (q * RECODIFICADA as f64 / 8.0) as u64
        })
    }
}

async fn comprobar_espacio(origen: &Origen, e: &Encargo, copia: bool) -> Result<()> {
    let hace_falta =
        ocupara(origen.fuente.mide().await?, e, copia).saturating_add(ESPACIO_MINIMO_BYTES);
    let libre =
        tokio::task::spawn_blocking(|| salud::espacio_libre_bytes(&crate::de_rato::donde_dura()))
            .await?;
    match libre {
        Some(libre) if libre < hace_falta => Err(CausaFallo::DiscoLleno
            .mensaje_puntual(Some(hace_falta))
            .into()),
        _ => Ok(()),
    }
}

/// Segundo del original en el que empieza de verdad lo que sale. Copiando la imagen solo se puede
/// empezar en un fotograma clave, que puede quedar varios segundos antes de lo pedido.
async fn inicio_real(ffmpeg: &Path, origen: &Origen, e: &Encargo) -> f64 {
    let Some(imagen) = e.imagen.as_ref().filter(|_| e.desde > 0.0) else {
        return e.desde.max(0.0);
    };
    let mirar = async {
        let mut orden = Caja {
            programa: ffmpeg,
            lee: None,
            escribe: None,
            puerto: Some(origen.puerto),
        }
        .orden()
        .ok()?;
        orden.args(["-nostdin", "-v", "error", "-protocol_whitelist", "http,tcp"]);
        orden.args(["-ss", &format!("{:.3}", e.desde), "-i", &origen.url]);
        orden.args(["-map", &format!("0:{}", imagen.numero)]);
        orden.args(["-c", "copy", "-copyts", "-frames:v", "1"]);
        orden.args(["-f", "framecrc", "-"]);
        let salida = Command::from(orden)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .output()
            .await
            .ok()?;
        leer_inicio(&String::from_utf8_lossy(&salida.stdout))
    };
    tokio::time::timeout(SIN_AVANCE, mirar)
        .await
        .ok()
        .flatten()
        .filter(|t| (e.desde - GOP_MAXIMO..=e.desde + 1.0).contains(t))
        .map_or(e.desde, |t| t.max(0.0))
}

/// Cuándo se ve el primer fotograma, en lo que cuenta `framecrc`: la base de tiempos y, por línea,
/// pista, orden de decodificación y momento en que se ve.
fn leer_inicio(texto: &str) -> Option<f64> {
    let base = texto.lines().find_map(|l| l.strip_prefix("#tb 0: "))?;
    let (arriba, abajo) = base.trim().split_once('/')?;
    let (arriba, abajo): (f64, f64) = (arriba.parse().ok()?, abajo.parse().ok()?);
    let primero = texto.lines().find(|l| !l.starts_with('#'))?;
    let visto: f64 = primero.split(',').nth(2)?.trim().parse().ok()?;
    (abajo > 0.0).then_some(visto * arriba / abajo)
}

/// Pasa a UTF-8 unos subtítulos. Los que no lo están son casi siempre de Windows en español.
fn a_utf8(datos: Vec<u8>) -> String {
    /// Lo que Windows-1252 pone entre 0x80 y 0x9F; lo demás coincide con Unicode.
    const RAROS: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž',
        '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}',
        'ž', 'Ÿ',
    ];
    let pares = |de: fn([u8; 2]) -> u16| -> Vec<u16> {
        let (pares, _) = datos[2..].as_chunks::<2>();
        pares.iter().map(|p| de(*p)).collect()
    };
    match datos.as_slice() {
        [0xff, 0xfe, ..] => return String::from_utf16_lossy(&pares(u16::from_le_bytes)),
        [0xfe, 0xff, ..] => return String::from_utf16_lossy(&pares(u16::from_be_bytes)),
        _ => {}
    }
    String::from_utf8(datos).unwrap_or_else(|e| {
        e.into_bytes()
            .into_iter()
            .map(|b| match b {
                0x80..=0x9f => RAROS[usize::from(b - 0x80)],
                _ => char::from(b),
            })
            .collect()
    })
}

/// La abren los aparatos de Apple y casi cualquier otro.
pub(crate) fn imagen_vale(f: &Flujo) -> bool {
    Admite::default().imagen(f)
}

/// Lo mismo, para el sonido.
pub(crate) fn sonido_vale(f: &Flujo) -> bool {
    Admite::default().sonido(f)
}

/// Con qué nombre se le da a la tele sin tocarlo, si lo abre y va a sonar la pista elegida.
/// Deja un vídeo como lo abre el navegador de un móvil, desde `desde`. Se ofrece solo a este Mac: quien se lo da
/// al móvil es la página, que va cifrada. Dice también cuánto dura el vídeo entero, si se sabe.
///
/// # Errors
/// Si no es un vídeo, no se puede convertir o falta el conversor.
pub async fn para_un_movil(
    origen: &Origen,
    desde: f64,
    componentes: Option<&GestorComponentes>,
) -> Result<(ParaTele, Option<f64>)> {
    let ruta = origen.ruta().ok_or("ese vídeo aún no está entero")?;
    let ffmpeg = componentes
        .ok_or("falta el conversor")?
        .asegurar_conversor(&|_, _| {})
        .await?;
    let (imagen, sonido, duracion) = crate::convertir::lo_que_lleva(&ffmpeg, &ruta).await?;
    let encargo = Encargo {
        imagen: Some(imagen),
        sonido,
        sonido_primero: true,
        desde,
        duracion,
        para: Para {
            admite: Admite::de_un_movil(),
            quien: Quien::Esta {
                tele: Ipv4Addr::LOCALHOST,
                desde: Ipv4Addr::LOCALHOST,
            },
            ..Para::default()
        },
        ..Encargo::default()
    };
    let hecho = preparar(origen, &encargo, componentes, &|_, _| {}).await?;
    Ok((hecho, duracion))
}

fn vale_tal_cual(nombre: &str, e: &Encargo) -> Option<String> {
    if e.para.nivel > Nivel::ComoVenga
        || (e.sonido.is_some() && !e.sonido_primero)
        || e.sonido_aparte.is_some()
    {
        return None;
    }
    e.para
        .admite
        .tal_cual(nombre, e.imagen.as_ref(), e.sonido.as_ref())
}

/// Borra lo convertido que dejara otra Undaload al cerrarse de golpe. Lo de una que siga abierta no
/// se toca.
pub fn limpiar_restos() {
    // En la temporal, lo de las versiones que lo dejaban allí.
    let donde = [std::env::temp_dir(), crate::de_rato::donde_dura()];
    for entrada in donde.iter().flat_map(std::fs::read_dir).flatten().flatten() {
        let nombre = entrada.file_name();
        let numero = nombre.to_str().and_then(|n| {
            let suyo = n.strip_prefix(RESTOS);
            suyo?.split('-').next()?.parse::<u32>().ok()
        });
        if numero.is_some_and(|n| n != std::process::id() && !vive(n)) {
            let _ = std::fs::remove_dir_all(entrada.path());
        }
    }
}

fn vive(proceso: u32) -> bool {
    puede_vivir(
        &std::process::Command::new("/bin/kill")
            .args(["-0", &proceso.to_string()])
            .stderr(Stdio::null())
            .status(),
    )
}

/// Si no se ha podido preguntar, por ejemplo con el Mac sin procesos libres, se da por vivo: lo
/// suyo puede estar viéndose.
fn puede_vivir(respuesta: &std::io::Result<std::process::ExitStatus>) -> bool {
    respuesta.as_ref().map_or(true, |s| s.success())
}

fn trozos(lista: &str) -> usize {
    lista.matches("#EXTINF").count()
}

/// ¿Hay ya lo necesario para empezar? El conversor apunta cada trozo de subtítulos después del de
/// la imagen: con la lista de la imagen sola, la tele podría empezar sin los primeros.
fn bastan(imagen: &str, textos: Option<&str>) -> bool {
    let hay = trozos(imagen);
    // Uno corto cabe en un trozo: entonces la lista ya está cerrada.
    let empieza = hay >= PRIMEROS || (hay > 0 && imagen.contains("#EXT-X-ENDLIST"));
    empieza && textos.is_none_or(|t| trozos(t) >= hay.min(PRIMEROS))
}

/// De dónde salen los subtítulos para el conversor.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Entrada {
    /// De una pista del original.
    Pista(u32),
    /// De un archivo de la carpeta de trabajo.
    Archivo(String),
}

#[derive(Debug)]
struct Conversion {
    carpeta: PathBuf,
    /// Falta hasta que se arranca.
    proceso: Option<u32>,
    /// Si ha terminado, y si fue bien.
    acabado: watch::Receiver<Option<bool>>,
    /// Escribe un solo archivo, y no trozos.
    seguida: bool,
    testigo: Option<Testigo>,
}

impl Drop for Conversion {
    fn drop(&mut self) {
        if let Some(proceso) = self.proceso.filter(|_| self.acabado.borrow().is_none())
            && let Ok(proceso) = i32::try_from(proceso)
        {
            // SAFETY: es un hijo que aún no se ha recogido, así que el número sigue siendo suyo. Se hace
            // ya, para que no escriba en la carpeta que se borra.
            unsafe { libc::kill(proceso, libc::SIGKILL) };
        }
        self.testigo = None;
        let _ = std::fs::remove_dir_all(&self.carpeta);
    }
}

impl Conversion {
    fn nueva() -> Result<Self> {
        limpiar_restos();
        // Una película en pausa puede estar días en la tele, y macOS vacía la temporal.
        let carpeta = crate::de_rato::donde_dura().join(format!(
            "{RESTOS}{}-{}",
            std::process::id(),
            crate::emision::token_aleatorio()?
        ));
        std::fs::create_dir(&carpeta)?;
        Ok(Self {
            carpeta,
            proceso: None,
            acabado: watch::channel(None).1,
            seguida: false,
            testigo: None,
        })
    }

    /// Decide por dónde va cada subtítulo y deja preparado lo que haga falta. Si no se puede, se envía sin
    /// ellos.
    async fn repartir_subtitulos(&self, ffmpeg: &Path, origen: &Origen, e: &Encargo) -> Reparto {
        let familia = e.para.admite.familia;
        let dentro = match &e.subtitulos {
            None => return Reparto::Nada,
            Some(Subtitulos::Dentro(f)) if Subtitulos::son_dibujos(&f.codec) => {
                return Reparto::Encima(f.numero);
            }
            Some(Subtitulos::Dentro(f)) if !Subtitulos::enviables(&f.codec) => {
                return Reparto::Nada;
            }
            Some(Subtitulos::Dentro(_)) => true,
            Some(Subtitulos::Suelto(_)) => false,
        };
        let Some(entrada) = self.traer_subtitulos(e).await else {
            return Reparto::Nada;
        };
        if familia == Familia::Apple {
            return Reparto::EnLaLista(entrada);
        }
        // Sacarlos es leer el archivo de punta a punta: lo que falta por bajar pararía el envío.
        if dentro && !origen.fuente.entera() {
            return if familia == Familia::Google {
                Reparto::EnLaLista(entrada)
            } else if origen.fuente.es_de_servidor() {
                // No está bajando: esperar no los traería.
                Reparto::Lentos
            } else {
                Reparto::AunNo
            };
        }
        let pintar = e.para.pintar;
        let donde = if pintar { POR_PINTAR } else { POR_MOVER };
        match self
            .sacar_textos(ffmpeg, origen, &entrada, donde, &e.para.sacados)
            .await
        {
            Some(true) => {}
            Some(false) => return Reparto::Nada,
            // En una lista de trozos salen según se convierte, sin leerlo entero antes.
            None if familia == Familia::Google => return Reparto::EnLaLista(entrada),
            None => return Reparto::Lentos,
        }
        match familia {
            _ if pintar => Reparto::Pintados,
            Familia::Google => Reparto::Aparte(Formato::Vtt),
            _ => Reparto::Aparte(Formato::Srt),
        }
    }

    /// Escribe en `donde` todos los subtítulos de `entrada`. Dice si ha podido; nada, si tarda demasiado.
    async fn sacar_textos(
        &self,
        ffmpeg: &Path,
        origen: &Origen,
        entrada: &Entrada,
        donde: &'static str,
        sacados: &Sacados,
    ) -> Option<bool> {
        let destino = self.carpeta.join(donde);
        let numero = match entrada {
            Entrada::Pista(n) => Some(*n),
            Entrada::Archivo(_) => None,
        };
        if let Some(ya) = numero.and_then(|n| sacados.de(n, donde)) {
            return Some(tokio::fs::write(&destino, ya.as_slice()).await.is_ok());
        }
        // Ya está entero: leerlo del disco es varias veces más rápido que pedírselo al servidor.
        let archivo = origen.ruta().filter(|_| numero.is_some());
        let (de, pista) = match entrada {
            Entrada::Pista(n) => {
                let de = archivo.as_ref().map_or_else(
                    || std::ffi::OsString::from(&origen.url),
                    |ruta| {
                        let mut de = std::ffi::OsString::from("file:");
                        de.push(ruta);
                        de
                    },
                );
                (de, format!("0:{n}"))
            }
            Entrada::Archivo(nombre) => (nombre.into(), "0:0".to_owned()),
        };
        let orden = Caja {
            programa: ffmpeg,
            lee: archivo.as_deref(),
            escribe: Some(&self.carpeta),
            puerto: Some(origen.puerto),
        }
        .orden();
        let Ok(mut orden) = orden else {
            return Some(false);
        };
        orden
            .args(["-nostdin", "-v", "error"])
            .args(["-protocol_whitelist", "file,http,tcp"])
            // De la imagen y el sonido no hace falta nada.
            .args(["-discard:v", "all", "-discard:a", "all", "-i"])
            .arg(de)
            .args(["-map", &pista, donde])
            .current_dir(&self.carpeta);
        let sacar = Command::from(orden)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .status();
        let bien = tokio::time::timeout(ESPERA_SACAR, sacar).await.ok()?;
        if !bien.is_ok_and(|s| s.success()) {
            return Some(false);
        }
        if let (Some(n), Ok(datos)) = (numero, tokio::fs::read(&destino).await) {
            sacados.guardar(n, donde, datos);
        }
        Some(true)
    }

    /// Ofrece junto al vídeo, que empieza en el segundo `empieza`, los subtítulos que pide la tele aparte.
    async fn servir_aparte(
        &self,
        casa: &EnCasa,
        plan: &Reparto,
        e: &Encargo,
        empieza: f64,
    ) -> Result<Option<Textos>> {
        let Reparto::Aparte(formato) = plan else {
            return Ok(None);
        };
        let originales = tokio::fs::read(self.carpeta.join(POR_MOVER)).await?;
        let retraso = if e.retraso.is_finite() {
            e.retraso
        } else {
            0.0
        };
        let originales = String::from_utf8_lossy(&originales);
        let movidos = textos::mover(&originales, empieza, retraso, *formato);
        let ruta = self.carpeta.join(formato.archivo());
        tokio::fs::write(&ruta, movidos).await?;
        Ok(Some(Textos {
            url: casa.tambien(Fuente::disco(&ruta)?, None)?,
            idioma: e.idioma,
        }))
    }

    /// Lo que solo suena, en MP3: lo abre cualquiera.
    async fn musica(mut self, ffmpeg: &Path, origen: &Origen, e: &Encargo) -> Result<ParaTele> {
        let sonido = e.sonido.as_ref().ok_or("no hay nada que oír")?;
        let entera = origen.fuente.entera() && e.duracion.is_some_and(|d| d <= CANCION);
        let empieza = if entera { 0.0 } else { e.desde.max(0.0) };
        let mut a: Vec<String> = ["-nostdin", "-v", "error", "-protocol_whitelist", "http,tcp"]
            .map(str::to_owned)
            .to_vec();
        if !entera {
            a.extend(AL_RITMO.map(str::to_owned));
        }
        a.extend(["-ss".into(), format!("{empieza:.3}"), "-i".into()]);
        a.extend([
            origen.url.clone(),
            "-map".into(),
            format!("0:{}", sonido.numero),
        ]);
        a.extend(
            [
                "-map_metadata",
                "-1",
                "-ac",
                "2",
                "-c:a",
                "libmp3lame",
                "-b:a",
                "320k",
                MUSICA,
            ]
            .map(str::to_owned),
        );
        self.empezar(ffmpeg, origen, &a, true)?;
        let ruta = self.carpeta.join(MUSICA);
        let acabada = if entera {
            let mut acabado = self.acabado.clone();
            let fin = acabado.wait_for(Option::is_some);
            matches!(tokio::time::timeout(ESPERA_CANCION, fin).await, Ok(Ok(_)))
        } else {
            false
        };
        if !acabada {
            self.esperar_a_los_primeros(false).await?;
        } else if self.terminado() == Some(false) {
            return Err(self.por_que().into());
        }
        let fuente = if acabada {
            Fuente::disco(&ruta)?
        } else {
            Fuente::creciendo(&ruta, self.acabado.clone())?
        };
        let mime = "audio/mpeg".to_owned();
        Ok(ParaTele {
            casa: fuente.en_casa(e.para.quien, Some(mime.clone())).await?,
            mime,
            empieza,
            hecho: Nivel::DelTodo,
            entero: acabada,
            subtitulos: ConSubtitulos::No,
            textos: None,
            conversion: Some(self),
        })
    }

    /// Con qué está codificado lo que sale, como hay que decirlo en una lista. Se lee del principio que ha
    /// escrito el conversor.
    async fn codecs(&self) -> Option<String> {
        let inicio = tokio::fs::read(self.carpeta.join("inicio.mp4"))
            .await
            .ok()?;
        codecs_de(&inicio)
    }

    /// Deja a mano los subtítulos pedidos. Si no se puede, se envía sin ellos.
    async fn traer_subtitulos(&self, e: &Encargo) -> Option<Entrada> {
        match e.subtitulos.as_ref()? {
            Subtitulos::Dentro(f) => Some(Entrada::Pista(f.numero)),
            Subtitulos::Suelto(origen) => {
                let leer = origen.fuente.leer(crate::sueltos::MAX_BYTES);
                let datos = tokio::time::timeout(ESPERA_SUBTITULOS, leer)
                    .await
                    .ok()?
                    .ok()?;
                let extension = Path::new(origen.fuente.nombre()).extension()?.to_str()?;
                let nombre = match extension.to_ascii_lowercase().as_str() {
                    x @ ("srt" | "ass" | "ssa" | "vtt") => format!("{SUELTOS}.{x}"),
                    _ => return None,
                };
                tokio::fs::write(self.carpeta.join(&nombre), a_utf8(datos))
                    .await
                    .ok()?;
                Some(Entrada::Archivo(nombre))
            }
        }
    }

    fn empezar(
        &mut self,
        ffmpeg: &Path,
        origen: &Origen,
        argumentos: &[String],
        seguida: bool,
    ) -> Result<()> {
        let mut orden = Caja {
            programa: ffmpeg,
            lee: None,
            escribe: Some(&self.carpeta),
            puerto: Some(origen.puerto),
        }
        .orden()?;
        orden.args(argumentos).current_dir(&self.carpeta);
        let mut proceso = Command::from(orden)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| {
                format!(
                    "no se pudo arrancar el conversor: {}",
                    crate::fallos::causa(&e)
                )
            })?;
        self.testigo = proceso.id().and_then(|p| Testigo::de(p, false).ok());
        self.proceso = proceso.id();
        self.seguida = seguida;
        let (cuenta, acabado) = watch::channel(None);
        self.acabado = acabado;
        tokio::spawn(async move {
            let bien = proceso.wait().await.is_ok_and(|s| s.success());
            cuenta.send_replace(Some(bien));
        });
        Ok(())
    }

    /// Ha terminado, y si fue bien.
    fn terminado(&self) -> Option<bool> {
        *self.acabado.borrow()
    }

    fn por_que(&self) -> String {
        match salud::espacio_libre_bytes(&self.carpeta) {
            Some(libre) if libre < ESPACIO_MINIMO_BYTES => {
                CausaFallo::DiscoLleno.mensaje_puntual(None)
            }
            _ => "este archivo no se puede pasar a la tele".to_owned(),
        }
    }

    /// Espera a que haya bastante para empezar sin pararse enseguida.
    async fn esperar_a_los_primeros(&self, con_subtitulos: bool) -> Result<()> {
        let (lista, leible) = (self.carpeta.join(LISTA), self.carpeta.join(LEIBLE));
        let seguido = [SEGUIDO, MUSICA].map(|n| self.carpeta.join(n));
        let mut antes = 0;
        let mut desde = tokio::time::Instant::now();
        loop {
            // Antes de leer: uno corto puede acabar entre la lectura y la pregunta.
            let terminado = self.terminado().is_some();
            let imagen = tokio::fs::read_to_string(&lista).await.unwrap_or_default();
            let textos = if con_subtitulos {
                Some(tokio::fs::read_to_string(&leible).await.unwrap_or_default())
            } else {
                None
            };
            let escrito: u64 = seguido
                .iter()
                .filter_map(|r| Some(r.metadata().ok()?.len()))
                .sum();
            let listo = if self.seguida {
                escrito >= PARA_EMPEZAR || (escrito > 0 && self.terminado() == Some(true))
            } else {
                bastan(&imagen, textos.as_deref())
            };
            if listo {
                return Ok(());
            }
            let hay = if self.seguida {
                escrito
            } else {
                trozos(&imagen) as u64
            };
            if terminado {
                return Err(self.por_que().into());
            }
            if hay > antes {
                (antes, desde) = (hay, tokio::time::Instant::now());
            }
            if desde.elapsed() > SIN_AVANCE {
                return Err(
                    "aún no se ha descargado lo bastante para enviarlo; prueba más tarde".into(),
                );
            }
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
    }
}

/// Al ritmo al que se ve, con un arranque rápido: no llena el disco si se deja a medias.
const AL_RITMO: [&str; 4] = ["-readrate", "1.5", "-readrate_initial_burst", "45"];

/// «avc1.640028,mp4a.40.2», de la ficha del H.264. De otros no se dice nada: se averigua al abrirlo.
fn codecs_de(inicio: &[u8]) -> Option<String> {
    let en = inicio.windows(4).position(|v| v == b"avcC")?;
    // Detrás del nombre: versión, perfil, compatibilidad y nivel.
    let [_, perfil, compatible, nivel] = *inicio.get(en + 4..)?.first_chunk::<4>()?;
    let suena = inicio.windows(4).any(|v| v == b"mp4a");
    let sonido = if suena { ",mp4a.40.2" } else { "" };
    Some(format!(
        "avc1.{perfil:02x}{compatible:02x}{nivel:02x}{sonido}"
    ))
}

fn argumentos(url: &str, e: &Encargo, en_lista: Option<&Entrada>, como: &Como) -> Vec<String> {
    let mut a: Vec<String> = [
        "-nostdin",
        "-hide_banner",
        "-loglevel",
        "error",
        // Solo el servidor de la app: nada de lo que un archivo pueda nombrar por su cuenta.
        "-protocol_whitelist",
        "http,tcp",
    ]
    .map(str::to_owned)
    .to_vec();
    a.extend(AL_RITMO.map(str::to_owned));
    if como.de_lista {
        // Lo que sigue llegando también se ve desde el principio.
        a.extend(["-live_start_index", "0"].map(str::to_owned));
    }
    if como.adapta.is_some() {
        a.extend(sin_hdr::CON_EL_APARATO.map(str::to_owned));
    }
    let desde = format!("{:.3}", e.desde.max(0.0));
    a.extend(["-ss".into(), desde.clone(), "-i".into(), url.into()]);
    if let Some(aparte) = &e.sonido_aparte {
        a.extend(
            [
                "-protocol_whitelist",
                "http,tcp",
                "-ss",
                &desde,
                "-i",
                aparte,
            ]
            .map(str::to_owned),
        );
    }
    // Detrás de la imagen y de su sonido.
    let suelta = 1 + usize::from(e.sonido_aparte.is_some());
    let retraso = if e.retraso.is_finite() {
        e.retraso
    } else {
        0.0
    };
    let pista = match en_lista {
        None => None,
        // Sin retraso salen de la misma lectura que la imagen.
        Some(Entrada::Pista(n)) if retraso == 0.0 => Some(format!("0:{n}")),
        Some(de) => {
            // Entra por su cuenta, para poder correrla en el tiempo.
            let (permitido, origen, pista) = match de {
                Entrada::Pista(n) => ("http,tcp", url, format!("{suelta}:{n}")),
                Entrada::Archivo(nombre) => ("file", nombre.as_str(), format!("{suelta}:0")),
            };
            a.extend(["-protocol_whitelist", permitido, "-ss", &desde].map(str::to_owned));
            a.extend(["-itsoffset".into(), format!("{retraso:.3}")]);
            a.extend(["-i".into(), origen.to_owned()]);
            Some(pista)
        }
    };
    imagen(&mut a, e, como, retraso);
    if let Some(s) = &e.sonido {
        let de = u8::from(e.sonido_aparte.is_some());
        a.extend(["-map".into(), format!("{de}:{}", s.numero)]);
        let como: &[&str] = if como.copia_sonido && s.codec == "aac" && !como.seguido {
            // Dentro de un TS, como los trozos de una publicación, viene envuelto de otra forma y en MP4 no
            // entra. Al que ya viene bien no le hace nada.
            &["-c:a", "copy", "-bsf:a", "aac_adtstoasc"]
        } else if como.copia_sonido {
            &["-c:a", "copy"]
        } else {
            &["-c:a", "aac", "-ac", "2", "-b:a", "256k"]
        };
        a.extend(como.iter().map(|&t| t.to_owned()));
    }
    if let Some(pista) = &pista {
        a.extend(["-map", pista, "-c:s", "webvtt"].map(str::to_owned));
        let sonido = if e.sonido.is_some() { "a:0," } else { "" };
        a.extend([
            "-var_stream_map".into(),
            format!("v:0,{sonido}s:0,sgroup:subs"),
        ]);
    } else {
        a.push("-sn".into());
    }
    a.extend(["-dn", "-map_metadata", "-1"].map(str::to_owned));
    let salida: &[&str] = if como.seguido {
        &[
            "-f",
            "mpegts",
            // Que cuente desde cero: es lo que enseña la tele.
            "-muxdelay",
            "0",
            "-muxpreload",
            "0",
            SEGUIDO,
        ]
    } else {
        &[
            "-f",
            "hls",
            "-hls_time",
            "6",
            "-hls_playlist_type",
            "event",
            "-hls_segment_type",
            "fmp4",
            "-hls_flags",
            "independent_segments+temp_file",
            "-hls_fmp4_init_filename",
            "inicio.mp4",
            "-hls_segment_filename",
            "t%05d.m4s",
            LISTA,
        ]
    };
    a.extend(salida.iter().map(|&t| t.to_owned()));
    a
}

/// La pista de imagen y lo que se le hace.
fn imagen(a: &mut Vec<String>, e: &Encargo, como: &Como, retraso: f64) {
    let Some(i) = &e.imagen else { return };
    if como.copia {
        a.extend(["-map".into(), format!("0:{}", i.numero)]);
        a.extend(["-c:v", "copy"].map(str::to_owned));
        if i.codec == "hevc" && !como.seguido {
            // Con la otra etiqueta, los aparatos de Apple no lo abren.
            a.extend(["-tag:v", "hvc1"].map(str::to_owned));
        }
        return;
    }
    let medida = como.en_hd.then_some(("'min(1920,iw)'", "-2"));
    let menor = medida.map(|(ancho, alto)| format!("scale={ancho}:{alto}"));
    let clara = |medida| como.adapta.and_then(|luz| sin_hdr::pasos(luz, medida));
    if let Pinta::Dibujos(n) = como.pinta {
        // Un Blu-ray recortado guarda los dibujos con las franjas negras: se centran sobre la imagen.
        let encima = match clara(None) {
            Some(clara) => format!(
                "[0:{}]{clara}[clara];[clara][0:{n}]overlay=(W-w)/2:(H-h)/2",
                i.numero
            ),
            None => format!("[0:{}][0:{n}]overlay=(W-w)/2:(H-h)/2", i.numero),
        };
        let pasos: Vec<String> = [Some(encima), menor].into_iter().flatten().collect();
        a.extend(["-filter_complex".into(), format!("{}[v]", pasos.join(","))]);
        a.extend(["-map", "[v]"].map(str::to_owned));
    } else {
        a.extend(["-map".into(), format!("0:{}", i.numero)]);
        // El filtro cuenta desde el principio del original, y aquí se cuenta desde donde se empieza.
        let corre = e.desde.max(0.0) - retraso;
        let textos = (como.pinta == Pinta::Textos).then(|| {
            format!("setpts=PTS+({corre:.3})/TB,subtitles={POR_PINTAR},setpts=PTS-({corre:.3})/TB")
        });
        let pasos: Vec<String> = [clara(medida).or(menor), textos]
            .into_iter()
            .flatten()
            .collect();
        if !pasos.is_empty() {
            a.extend(["-vf".into(), pasos.join(",")]);
        }
    }
    a.extend(
        [
            "-c:v",
            "h264_videotoolbox",
            "-b:v",
            "8M",
            "-pix_fmt",
            "yuv420p",
        ]
        .map(str::to_owned),
    );
    if como.seguido {
        // Para engancharse hace falta un fotograma entero cada poco.
        a.extend(["-g", "50"].map(str::to_owned));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flujo(codec: &str, perfil: Option<&str>) -> Flujo {
        Flujo {
            numero: 1,
            codec: codec.into(),
            perfil: perfil.map(str::to_owned),
            luz: None,
        }
    }

    fn pelicula(imagen: Flujo, sonido: Flujo) -> Encargo {
        Encargo {
            imagen: Some(imagen),
            sonido: Some(sonido),
            sonido_primero: true,
            desde: 12.5,
            ..Encargo::default()
        }
    }

    fn como(e: &Encargo, seguido: bool, pinta: Pinta) -> Como {
        let admite = &e.para.admite;
        let copia = pinta == Pinta::Nada && e.imagen.as_ref().is_some_and(|i| admite.imagen(i));
        Como {
            copia,
            copia_sonido: copia && e.sonido.as_ref().is_some_and(|s| admite.sonido(s)),
            seguido,
            pinta,
            en_hd: seguido,
            de_lista: false,
            adapta: por_adaptar(e, copia),
        }
    }

    #[test]
    fn solo_se_da_tal_cual_lo_que_abre_cualquier_tele() {
        let vale_tal_cual = |n: &str, e: &Encargo| vale_tal_cual(n, e).is_some();
        let normal = pelicula(flujo("h264", Some("High")), flujo("aac", None));
        assert!(vale_tal_cual("a.MP4", &normal));
        assert!(!vale_tal_cual("a.mkv", &normal), "el envase no vale");
        let diez = pelicula(flujo("h264", Some("High 10")), flujo("aac", None));
        assert!(!vale_tal_cual("a.mp4", &diez));
        assert!(!vale_tal_cual(
            "a.mp4",
            &pelicula(flujo("hevc", None), flujo("dts", None))
        ));
        let otra_pista = Encargo {
            sonido_primero: false,
            ..normal.clone()
        };
        assert!(!vale_tal_cual("a.mp4", &otra_pista), "sonaría la primera");
        let mut no_pudo = normal;
        no_pudo.para.nivel = Nivel::Convertido;
        assert!(!vale_tal_cual("a.mp4", &no_pudo), "ya se ha visto que no");
    }

    /// Hay webs que dan la imagen en un archivo y el sonido en otro: a la tele tienen que llegar los dos.
    #[test]
    fn el_sonido_que_va_en_otro_archivo_tambien_llega_a_la_tele() {
        let mut e = pelicula(flujo("h264", Some("High")), flujo("aac", None));
        e.sonido_aparte = Some("http://s".to_owned());
        assert!(vale_tal_cual("a.mp4", &e).is_none(), "iría muda");
        let numero = e.sonido.as_ref().expect("lleva").numero;
        let a = |s: Option<&Entrada>| {
            argumentos("http://u", &e, s, &como(&e, false, Pinta::Nada)).join(" ")
        };
        let sola = a(None);
        assert!(sola.contains("-ss 12.500 -i http://u"), "{sola}");
        assert!(sola.contains("-ss 12.500 -i http://s"), "{sola}");
        assert!(sola.contains(&format!("-map 1:{numero}")), "{sola}");
        // Los subtítulos entran detrás de los dos.
        let con = a(Some(&Entrada::Archivo("s.srt".to_owned())));
        assert!(con.contains("-map 2:0 -c:s webvtt"), "{con}");
    }

    #[test]
    fn los_subtitulos_van_aparte_y_con_su_retraso() {
        let mut e = pelicula(flujo("h264", Some("High")), flujo("aac", None));
        let junto = |e: &Encargo, s: &Entrada| {
            argumentos("http://u", e, Some(s), &como(e, false, Pinta::Nada)).join(" ")
        };
        let dentro = Entrada::Pista(3);
        let a = junto(&e, &dentro);
        assert!(a.contains("-map 0:3 -c:s webvtt") && a.contains("v:0,a:0,s:0,sgroup:subs"));
        assert_eq!(a.matches(" -i ").count(), 1, "una sola lectura");
        e.retraso = -1.5;
        let b = junto(&e, &dentro);
        assert!(b.contains("-ss 12.500 -itsoffset -1.500 -i http://u -map 0:1"));
        assert!(b.contains("-map 1:3 -c:s webvtt"));
        let lista = maestra(Some("es"), 12_000, None);
        assert!(lista.contains(",LANGUAGE=\"es\",URI=\"lista_vtt.m3u8\"\n"));
        assert!(lista.ends_with("BANDWIDTH=12000,SUBTITLES=\"subs\"\nlista.m3u8\n"));
        assert!(!maestra(None, 1, Some("avc1.640028")).contains("LANGUAGE"));
        let c = junto(&e, &Entrada::Archivo("sueltos.srt".into()));
        assert!(c.contains("-protocol_whitelist file -ss 12.500 -itsoffset -1.500 -i sueltos.srt"));
        assert!(c.contains("-map 1:0 "));
        assert!(Subtitulos::enviables("ass") && !Subtitulos::enviables("hdmv_pgs_subtitle"));
    }

    #[test]
    fn se_sabe_donde_empieza_de_verdad() {
        let salida = "#software: Lavf\n#tb 0: 1/1000\n#media_type 0: video\n\
                      0,       3875,       3958,       42,    30245, 0xcdedc808\n";
        assert_eq!(leer_inicio(salida), Some(3.958));
        assert_eq!(leer_inicio("#tb 0: 1/0\n0, 1, 2, 3"), None);
        assert_eq!(leer_inicio(""), None);
    }

    #[test]
    fn los_subtitulos_de_windows_no_pierden_las_tildes() {
        assert_eq!(a_utf8("¿Qué?".into()), "¿Qué?");
        assert_eq!(
            a_utf8(b"\xbfQu\xe9 a\xf1o\x85 \x93s\xed\x94".to_vec()),
            "¿Qué año… “sí”"
        );
        assert_eq!(a_utf8(b"\xff\xfes\0\xed\0".to_vec()), "sí");
        assert_eq!(a_utf8(b"\xfe\xff\0s\0\xed".to_vec()), "sí");
    }

    #[test]
    fn se_calcula_lo_que_ocupara_lo_que_queda() {
        let mut e = pelicula(flujo("h264", Some("High")), flujo("aac", None));
        e.desde = 900.0;
        e.duracion = Some(3_600.0);
        let mide = Some(4_000);
        assert_eq!(
            ocupara(mide, &e, true),
            3_000,
            "copiando, su parte del original"
        );
        assert_eq!(ocupara(mide, &e, false), 2_700 * 1_000_000);
        // Una publicación que aún está llegando no dice cuánto medirá.
        assert_eq!(ocupara(None, &e, true), 2_700 * 1_000_000);
        e.duracion = None;
        assert_eq!(ocupara(mide, &e, false), 4_000);
        assert_eq!(ocupara(None, &e, true), 0);
    }

    #[test]
    fn se_borran_los_restos_de_quien_ya_no_esta() {
        // Un número tan alto no lo tiene ningún proceso de macOS.
        let de = |n: u32| std::env::temp_dir().join(format!("{RESTOS}{n}-prueba"));
        let (ajena, huerfana) = (de(std::process::id()), de(4_000_000));
        let donde_va = crate::de_rato::donde_dura().join(format!("{RESTOS}4000001-prueba"));
        for carpeta in [&ajena, &huerfana, &donde_va] {
            std::fs::create_dir_all(carpeta).expect("carpeta");
        }
        limpiar_restos();
        assert!(ajena.exists() && !huerfana.exists() && !donde_va.exists());
        let sin_respuesta = Err(std::io::ErrorKind::WouldBlock.into());
        assert!(puede_vivir(&sin_respuesta), "ante la duda no se borra");
        let _ = std::fs::remove_dir_all(ajena);
    }

    #[test]
    fn se_sabe_hasta_donde_llega_lo_convertido() {
        let lista =
            "#EXTM3U\n#EXTINF:6.006000,\nt00000.m4s\n#EXTINF:4.5,\nt00001.m4s\n#EXTINF:x,\n";
        assert!((segundos_listados(lista) - 10.506).abs() < 1e-9);
        assert_eq!(segundos_listados(""), 0.0);
    }

    #[test]
    fn no_se_empieza_sin_los_primeros_subtitulos() {
        let lista = |n: usize| format!("#EXTM3U\n{}", "#EXTINF:6.0,\nt.m4s\n".repeat(n));
        assert!(!bastan(&lista(1), None) && bastan(&lista(2), None));
        assert!(!bastan(&lista(2), Some("")), "aún no hay lista");
        assert!(
            !bastan(&lista(2), Some(&lista(1))),
            "va un trozo por detrás"
        );
        assert!(bastan(&lista(2), Some(&lista(2))));
        assert!(bastan(&lista(5), Some(&lista(4))), "los primeros ya están");
        let corta = lista(1) + "#EXT-X-ENDLIST\n";
        assert!(!bastan(&corta, Some("")) && bastan(&corta, Some(&corta)));
    }

    #[test]
    fn la_imagen_que_vale_se_copia_sin_tocarla() {
        let junto = |e: &Encargo| {
            let como = como(e, false, Pinta::Nada);
            argumentos("http://127.0.0.1:1/x/a.mkv", e, None, &como).join(" ")
        };
        let a = junto(&pelicula(
            flujo("hevc", Some("Main 10")),
            flujo("dts", None),
        ));
        assert!(a.contains("-ss 12.500 -i http://127.0.0.1:1/x/a.mkv"));
        assert!(a.contains("-c:v copy -tag:v hvc1"));
        assert!(a.contains("-c:a aac -ac 2"));
        let aac = junto(&pelicula(flujo("h264", None), flujo("aac", None)));
        assert!(
            aac.contains("-c:a copy -bsf:a aac_adtstoasc"),
            "vale para un TS"
        );
        let b = junto(&pelicula(flujo("av1", None), flujo("eac3", None)));
        assert!(b.contains("h264_videotoolbox") && b.contains("-sn"));
        assert!(!b.contains("-c:a copy"), "empezaría antes que la imagen");
    }

    #[test]
    fn un_hdr_se_copia_a_quien_lo_abre_y_a_los_demas_se_les_da_con_su_luz() {
        let con = |luz, admite| {
            let mut e = pelicula(flujo("hevc", Some("Main 10")), flujo("aac", None));
            e.imagen.as_mut().expect("imagen").luz = Some(luz);
            e.para.admite = admite;
            e
        };
        let junto = |e: &Encargo, p| argumentos("http://u", e, None, &como(e, true, p)).join(" ");
        for luz in [Luz::Hdr10, Luz::Hlg] {
            let a = junto(&con(luz, Admite::dlna("", "")), Pinta::Nada);
            assert!(a.contains("-c:v copy") && !a.contains("scale_vt"), "{a}");
        }
        let vieja = con(Luz::Hdr10, Admite::cast("Chromecast"));
        let a = junto(&vieja, Pinta::Nada);
        let aparato =
            "-init_hw_device videotoolbox=luz -filter_hw_device luz -hwaccel videotoolbox";
        assert!(
            a.contains(&format!("{aparato} -ss 12.500 -i http://u")),
            "{a}"
        );
        assert!(a.contains("scale_vt=w='min(1920,iw)':h=-2:"), "{a}");
        assert!(!a.contains("scale='min"), "se achica una sola vez: {a}");
        // Los subtítulos, después: su blanco no es el de un HDR.
        let textos = junto(&vieja, Pinta::Textos);
        assert!(
            textos.contains("format=yuv420p,setpts=PTS+(12.500)/TB,subtitles="),
            "{textos}"
        );
        let dibujos = junto(&vieja, Pinta::Dibujos(4));
        assert!(
            dibujos.contains("format=yuv420p[clara];[clara][0:4]overlay=(W-w)/2:(H-h)/2,scale='min(1920,iw)':-2[v]"),
            "{dibujos}"
        );
        // El Dolby Vision puro no se copia a nadie: al cambiarle el envase nadie sabría que lo es.
        let puro = junto(&con(Luz::DolbySola, Admite::default()), Pinta::Nada);
        assert!(
            puro.contains("lut3d=color.cube") && !puro.contains("-c:v copy"),
            "{puro}"
        );
    }

    #[test]
    fn solo_se_mira_la_luz_de_lo_que_puede_traer_hdr() {
        for (codec, perfil, puede) in [
            ("hevc", Some("Main 10"), true),
            ("hevc", None, true),
            ("hevc", Some("Main"), false),
            ("av1", Some("Main"), true),
            ("vp9", Some("Profile 2"), true),
            ("vp9", Some("Profile 0"), false),
            ("h264", Some("High"), false),
        ] {
            assert_eq!(
                flujo(codec, perfil).puede_brillar(),
                puede,
                "{codec} {perfil:?}"
            );
        }
    }

    #[test]
    fn a_las_que_no_entienden_trozos_se_les_manda_seguido() {
        let mut e = pelicula(flujo("hevc", None), flujo("ac3", None));
        e.para.admite = Admite::dlna("", "");
        let junto =
            |e: &Encargo, p: Pinta| argumentos("http://u", e, None, &como(e, true, p)).join(" ");
        let a = junto(&e, Pinta::Nada);
        assert!(a.ends_with("-f mpegts -muxdelay 0 -muxpreload 0 seguido.ts"));
        assert!(a.contains("-c:v copy -map 0:1 -c:a copy") && !a.contains("hvc1"));
        // Los que no enseña la tele van en la imagen, y a su hora.
        e.retraso = 1.5;
        let b = junto(&e, Pinta::Textos);
        assert!(b.contains("setpts=PTS+(11.000)/TB,subtitles=pintar.ass,setpts=PTS-(11.000)/TB"));
        assert!(b.contains("h264_videotoolbox") && b.contains("-c:a aac"));
        let c = junto(&e, Pinta::Dibujos(4));
        assert!(
            c.contains("[0:1][0:4]overlay=(W-w)/2:(H-h)/2,scale='min(1920,iw)':-2[v] -map [v]")
        );
        // Lo que sigue llegando no empieza por el final.
        let mut lista = como(&e, true, Pinta::Nada);
        lista.de_lista = true;
        let d = argumentos("http://u", &e, None, &lista).join(" ");
        assert!(d.contains("-live_start_index 0 -ss 12.500 -i http://u"));
    }

    #[test]
    fn lo_ya_sacado_de_un_archivo_no_se_vuelve_a_leer() {
        let sacados = Sacados::default();
        assert!(sacados.de(2, POR_MOVER).is_none());
        sacados.clone().guardar(2, POR_MOVER, b"1".to_vec());
        assert_eq!(sacados.de(2, POR_MOVER).as_deref(), Some(&b"1".to_vec()));
        assert!(sacados.de(3, POR_MOVER).is_none() && sacados.de(2, POR_PINTAR).is_none());
    }

    #[test]
    fn se_dice_con_que_esta_codificado() {
        let inicio = b"....avcC\x01\x64\x00\x28\xff....mp4a....";
        assert_eq!(codecs_de(inicio).as_deref(), Some("avc1.640028,mp4a.40.2"));
        assert_eq!(codecs_de(b"..avcC\x01\x64"), None);
        assert_eq!(codecs_de(b"hvcC"), None);
    }
}
