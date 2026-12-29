//! Copias en MP4 para llevarse un vídeo a la tele o al móvil, o para abrirlo con cualquier programa del Mac. El
//! original no se toca.
//!
//! Lo que la tele o el Mac ya admiten se copia sin recodificar: cambia el envase, no la imagen. El conversor
//! trabaja encerrado, solo ve el archivo que convierte y escribe en una carpeta oculta del mismo
//! disco; la copia aparece con su nombre cuando está entera. Se le da ya abierto: sabe leerlo, pero no
//! dónde está ni qué hay a su lado.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use tokio::io::{AsyncBufReadExt as _, BufReader};
use tokio::process::Command;

use crate::Result;
use crate::componentes::{Componente, EstadoComponente, GestorComponentes};
use crate::del_mac::DelMac;
use crate::dentro;
use crate::fallos::{Sirve, con_arreglo};
use crate::ordenar::{clonar, es_extra, es_video, extension, libre};
use crate::para_tele::{Flujo, Subtitulos, imagen_vale, sonido_vale};
use crate::procesos::Testigo;
use crate::salud::{self, CausaFallo, ESPACIO_MINIMO_BYTES};
use crate::sin_hdr;
use crate::tecnica::Luz;
use undaload_sistema::caja::{Caja, Permisos};

/// Capítulos que se convierten de una vez, como mucho.
const MAX_VIDEOS: usize = 200;
/// Bits por segundo de la imagen y del sonido juntos cuando hay que recodificar.
const DE_TELE: u64 = 8_400_000;
const DE_MOVIL: u64 = 2_700_000;

/// Para qué se convierte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Para {
    /// Una tele: se respeta la imagen si la admite.
    Tele,
    /// Un móvil: como mucho 720 líneas.
    Movil,
    /// Este Mac: lo que decodifica por hardware se queda como está.
    Mac,
}

impl Para {
    fn etiqueta(self) -> &'static str {
        match self {
            Self::Tele => "tele",
            Self::Movil => "móvil",
            Self::Mac => "Mac",
        }
    }

    /// ¿Se queda la imagen como está?
    fn deja_imagen(self, imagen: &Flujo, mac: DelMac) -> bool {
        // En 4:2:2 y 4:4:4 no hay hardware que valga, y del AV1 solo el perfil corriente.
        let perfil = imagen.perfil.as_deref();
        match (self, imagen.codec.as_str()) {
            (Self::Movil, _) => false,
            (Self::Mac, "hevc") => mac.hevc && imagen_vale(imagen),
            (Self::Mac, "av1") => {
                mac.av1 && perfil.is_none_or(|p| p == "Main") && imagen.luz != Some(Luz::DolbySola)
            }
            _ => imagen_vale(imagen),
        }
    }

    fn deja_sonido(self, sonido: &Flujo) -> bool {
        match self {
            Self::Tele => sonido_vale(sonido),
            Self::Movil => false,
            // Los que abre QuickTime dentro de un MP4.
            Self::Mac => ["aac", "ac3", "eac3", "alac", "flac", "opus"].contains(&&*sonido.codec),
        }
    }
}

/// Lo que ha quedado hecho.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Convertido {
    /// La copia, o el original si ya servía.
    pub ruta: PathBuf,
    /// Cuántos vídeos se han convertido; ninguno si ya servía.
    pub videos: usize,
    /// Cuántos subtítulos se han quedado fuera: en un MP4 no caben los que son dibujos, como los de Blu-ray y DVD.
    pub sin_subtitulos: usize,
}

/// Lo que dice el conversor de un archivo.
#[derive(Clone, Debug, Default, PartialEq)]
struct Pistas {
    duracion: Option<f64>,
    imagen: Option<Flujo>,
    sonidos: Vec<Flujo>,
    textos: Vec<Flujo>,
    /// Los subtítulos que son dibujos: en la copia no caben.
    dibujos: usize,
    medida: Option<(u32, u32)>,
    /// El idioma que dice cada pista de sonido, como venga escrito.
    idiomas: Vec<String>,
    /// Es HEVC con la etiqueta que los aparatos de Apple no abren.
    sin_etiqueta: bool,
}

/// Lo que de verdad hay en una descarga de vídeo.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Medidas {
    /// Columnas de la imagen del vídeo más grande.
    pub ancho: u32,
    /// Líneas.
    pub alto: u32,
    /// Segundos que dura.
    pub duracion: Option<f64>,
    /// Cuántos vídeos hay, sin contar muestras de menos de una décima parte del mayor.
    pub videos: usize,
    /// El idioma de cada pista de sonido que lo dice, como venga escrito.
    pub idiomas: Vec<String>,
}

/// Abre el vídeo de `ruta`, o el mayor de su carpeta, y dice cómo es de verdad.
///
/// # Errors
/// Si no hay ningún vídeo o el conversor no lo reconoce.
pub async fn medir(ruta: &Path, componentes: Option<&GestorComponentes>) -> Result<Medidas> {
    let ffmpeg = componentes
        .ok_or("falta el conversor")?
        .asegurar_conversor(&|_, _| {})
        .await?;
    medir_con(&ffmpeg, ruta).await
}

async fn medir_con(ffmpeg: &Path, ruta: &Path) -> Result<Medidas> {
    let origen = dentro::raiz(ruta)?;
    let raiz = origen.clone();
    let videos = tokio::task::spawn_blocking(move || videos_de(&raiz)).await??;
    let pesa = |v: &PathBuf| v.metadata().map_or(0, |m| m.len());
    let mayor = videos
        .iter()
        .max_by_key(|v| pesa(v))
        .ok_or("no hay vídeo")?;
    let pistas = mirar(ffmpeg, dentro::abrir(&origen, mayor)?).await?;
    let (ancho, alto) = pistas.medida.ok_or("no dice su tamaño")?;
    Ok(Medidas {
        ancho,
        alto,
        duracion: pistas.duracion,
        idiomas: pistas.idiomas,
        videos: videos.iter().filter(|v| pesa(v) > pesa(mayor) / 10).count(),
    })
}

/// Convierte en `donde` un vídeo, o los de una carpeta en otra. `avance` recibe de 0 a 1. Si se
/// suelta a medias, el conversor se para y no queda nada.
///
/// # Errors
/// Si no hay vídeos, no cabe o el conversor no puede con alguno.
pub async fn convertir(
    origen: &Path,
    donde: &Path,
    para: Para,
    componentes: Option<&GestorComponentes>,
    avisar: &(dyn Fn(Componente, EstadoComponente) + Send + Sync),
    avance: &(dyn Fn(f32) + Send + Sync),
) -> Result<Convertido> {
    let ffmpeg = componentes
        .ok_or("falta el conversor")?
        .asegurar_conversor(avisar)
        .await?;
    convertir_con(&ffmpeg, origen, Some(donde), para, avance).await
}

async fn convertir_con(
    ffmpeg: &Path,
    origen: &Path,
    donde: Option<&Path>,
    para: Para,
    avance: &(dyn Fn(f32) + Send + Sync),
) -> Result<Convertido> {
    let origen = dentro::raiz(origen)?;
    let raiz = origen.clone();
    let videos = tokio::task::spawn_blocking(move || videos_de(&raiz)).await??;
    let padre = donde.or(origen.parent()).ok_or("no tiene carpeta")?;
    let mut miradas = Vec::with_capacity(videos.len());
    for v in &videos {
        miradas.push(mirar(ffmpeg, dentro::abrir(&origen, v)?).await?);
    }
    let pendientes = videos
        .iter()
        .zip(&miradas)
        .filter(|(v, p)| !sirve(v, p, para))
        .count();
    if pendientes == 0 {
        return Ok(Convertido {
            ruta: origen,
            videos: 0,
            sin_subtitulos: 0,
        });
    }
    let se_convierten = videos.iter().zip(&miradas);
    let sin_subtitulos = se_convierten
        .filter(|(v, p)| !sirve(v, p, para))
        .map(|(_, p)| p.dibujos)
        .sum();
    comprobar_espacio(padre, &videos, &miradas, para)?;

    let trabajo = Trabajo::nuevo(padre)?;
    let cuantos = videos.len() as f32;
    for (i, (video, pistas)) in videos.iter().zip(&miradas).enumerate() {
        let base = video.file_stem().unwrap_or_default().to_string_lossy();
        let salida = libre(&trabajo.0, &format!("{base}.mp4"));
        if sirve(video, pistas, para) {
            // Va con los demás para que la carpeta esté completa, sin ocupar más.
            clonar(&dentro::abrir(&origen, video)?, &salida)?;
        } else {
            let abierto = dentro::abrir(&origen, video)?;
            uno(
                ffmpeg,
                abierto,
                pistas,
                para,
                &trabajo.0,
                &salida,
                &|parte| {
                    avance((i as f32 + parte) / cuantos);
                },
            )
            .await?;
        }
        avance((i as f32 + 1.0) / cuantos);
    }
    let nombre = origen.file_stem().unwrap_or_default().to_string_lossy();
    let suelto = !origen.is_dir();
    let ruta = if suelto {
        let hecho = std::fs::read_dir(&trabajo.0)?
            .next()
            .ok_or("no salió nada")??
            .path();
        let nombre = format!("{nombre} ({}).mp4", para.etiqueta());
        crate::biblioteca::mover_a_libre(&hecho, padre, &nombre)?
    } else {
        let nombre = origen.file_name().unwrap_or_default().to_string_lossy();
        let nombre = format!("{nombre} ({})", para.etiqueta());
        crate::biblioteca::mover_a_libre(&trabajo.0, padre, &nombre)?
    };
    Ok(Convertido {
        ruta,
        videos: pendientes,
        sin_subtitulos,
    })
}

/// Carpeta oculta en la que se convierte. Al soltarla se borra con lo que quede.
pub(crate) struct Trabajo(pub PathBuf);

impl Trabajo {
    pub fn nuevo(padre: &Path) -> Result<Self> {
        let carpeta = padre.join(format!(
            ".undaload-convertir-{}-{}",
            std::process::id(),
            crate::emision::token_aleatorio()?
        ));
        std::fs::create_dir(&carpeta)?;
        Ok(Self(carpeta))
    }
}

impl Drop for Trabajo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Los vídeos de una descarga, en orden y sin muestras, extras ni enlaces.
fn videos_de(origen: &Path) -> Result<Vec<PathBuf>> {
    let mut hallados = Vec::new();
    let datos = origen.symlink_metadata()?;
    if datos.is_file() {
        if es_video(origen) {
            hallados.push(origen.to_owned());
        }
    } else if datos.is_dir() {
        let mut carpetas = vec![origen.to_owned()];
        while let Some(carpeta) = carpetas.pop() {
            for e in std::fs::read_dir(carpeta)?.flatten() {
                // `metadata` de la entrada no sigue enlaces.
                let (ruta, datos) = (e.path(), e.metadata()?);
                let relativa = ruta.strip_prefix(origen)?;
                if e.file_name().to_string_lossy().starts_with('.')
                    || crate::restos::es_resto(&datos)
                    || es_extra(relativa)
                {
                    continue;
                }
                if datos.is_dir() {
                    carpetas.push(ruta);
                } else if datos.is_file() && es_video(&ruta) {
                    hallados.push(ruta);
                }
            }
        }
        hallados.sort();
    }
    match hallados.len() {
        0 => Err(con_arreglo(
            Sirve::AMano,
            "ahí no hay ningún vídeo que convertir",
        )),
        n if n > MAX_VIDEOS => Err(con_arreglo(
            Sirve::AMano,
            format!("son {n} vídeos: demasiados de una vez"),
        )),
        _ => Ok(hallados),
    }
}

/// ¿Vale ya como está?
fn sirve(ruta: &Path, p: &Pistas, para: Para) -> bool {
    matches!(extension(ruta).as_str(), "mp4" | "m4v")
        && p.imagen.as_ref().is_some_and(|i| {
            // Con la otra etiqueta el Mac no lo abre, aunque pueda con él.
            para.deja_imagen(i, DelMac::este())
                && !(para == Para::Mac && i.codec == "hevc" && p.sin_etiqueta)
        })
        && p.sonidos.iter().all(|s| para.deja_sonido(s))
}

/// Lo que ocupará, como mucho.
fn ocupara(mide: u64, p: &Pistas, para: Para) -> u64 {
    let copia = p
        .imagen
        .as_ref()
        .is_some_and(|i| para.deja_imagen(i, DelMac::este()));
    let ritmo = match para {
        Para::Tele | Para::Mac => DE_TELE,
        Para::Movil => DE_MOVIL,
    };
    match p.duracion {
        Some(d) if !copia => (d * ritmo as f64 / 8.0) as u64,
        _ => mide,
    }
}

fn comprobar_espacio(
    carpeta: &Path,
    videos: &[PathBuf],
    miradas: &[Pistas],
    para: Para,
) -> Result<()> {
    let hace_falta = videos
        .iter()
        .zip(miradas)
        .filter(|(v, p)| !sirve(v, p, para))
        .map(|(v, p)| ocupara(v.symlink_metadata().map_or(0, |m| m.len()), p, para))
        .fold(ESPACIO_MINIMO_BYTES, u64::saturating_add);
    match salud::espacio_libre_bytes(carpeta) {
        Some(libre) if libre < hace_falta => Err(CausaFallo::DiscoLleno
            .mensaje_puntual(Some(hace_falta))
            .into()),
        _ => Ok(()),
    }
}

/// El conversor con el vídeo ya abierto en su entrada, sin poder abrir ningún otro archivo de la persona
/// ni salir a la red.
pub(crate) fn encerrado(ffmpeg: &Path, video: File, escribe: Option<&Path>) -> Result<Command> {
    encerrado_con(ffmpeg, video, escribe, false)
}

/// Como [`encerrado`]. `de_fondo` cede el procesador a lo que esté usando la persona.
pub(crate) fn encerrado_con(
    ffmpeg: &Path,
    video: File,
    escribe: Option<&Path>,
    de_fondo: bool,
) -> Result<Command> {
    let caja = Caja {
        programa: ffmpeg,
        lee: None,
        escribe,
        puerto: None,
    };
    let permisos = Permisos {
        de_fondo,
        ..Permisos::default()
    };
    let mut orden: Command = caja.orden_con(&permisos)?.into();
    orden
        .args(["-nostdin", "-hide_banner", "-protocol_whitelist", "fd"])
        .stdin(video)
        .kill_on_drop(true);
    Ok(orden)
}

/// La imagen, el primer sonido y lo que dura un vídeo suelto.
pub(crate) async fn lo_que_lleva(
    ffmpeg: &Path,
    ruta: &Path,
) -> Result<(Flujo, Option<Flujo>, Option<f64>)> {
    let origen = dentro::raiz(ruta)?;
    let p = mirar(ffmpeg, dentro::abrir(&origen, ruta)?).await?;
    let imagen = p
        .imagen
        .ok_or_else(|| con_arreglo(Sirve::OtraCopia, "no hay vídeo"))?;
    Ok((imagen, p.sonidos.into_iter().next(), p.duracion))
}

async fn mirar(ffmpeg: &Path, video: File) -> Result<Pistas> {
    let salida = encerrado(ffmpeg, video, None)?
        .args(["-i", "fd:"])
        .stdout(Stdio::null())
        .output()
        .await?;
    // Sin salida pedida acaba en error siempre: lo que cuenta es lo que ha dicho.
    let pistas = leer_pistas(&String::from_utf8_lossy(&salida.stderr));
    if pistas.imagen.is_none() {
        return Err(con_arreglo(
            Sirve::OtraCopia,
            "el conversor no reconoce ese vídeo",
        ));
    }
    Ok(pistas)
}

/// La luz de la imagen `numero`, en lo que imprime el conversor al abrir un archivo.
pub(crate) fn luz_de(texto: &str, numero: u32) -> Option<Luz> {
    let imagen = leer_pistas(texto).imagen?;
    imagen.luz.filter(|_| imagen.numero == numero)
}

/// Lee lo que imprime el conversor al abrir un archivo. Las etiquetas y los títulos los escribe
/// quien lo hizo y van en otras líneas o detrás: solo se miran el número, la clase y el códec.
fn leer_pistas(texto: &str) -> Pistas {
    let mut p = Pistas::default();
    // Lo que se dice detrás de una pista, con más sangría, es de ella.
    let mut en_la_imagen = false;
    for linea in texto.lines() {
        if en_la_imagen
            && let Some(dolby) = Luz::de_dolby(linea)
            && let Some(imagen) = &mut p.imagen
        {
            imagen.luz = imagen.luz.map(|dicha| dolby.sin_entenderlo(dicha));
        }
        if let Some(resto) = linea.strip_prefix("  Duration: ") {
            p.duracion = p.duracion.or_else(|| {
                let mut segundos = 0.0;
                for parte in resto.split(',').next()?.split(':') {
                    segundos = segundos * 60.0 + parte.trim().parse::<f64>().ok()?;
                }
                Some(segundos)
            });
        }
        let Some(resto) = linea.strip_prefix("  Stream #0:") else {
            continue;
        };
        en_la_imagen = false;
        let cifras = resto
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(resto.len());
        let (Ok(numero), Some((que_pista, que))) =
            (resto[..cifras].parse(), resto.split_once(": "))
        else {
            continue;
        };
        let Some((clase, detalle)) = que.split_once(": ") else {
            continue;
        };
        let codec: String = detalle
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        // Delante puede ir con qué lo abre el conversor: «av1 (libdav1d) (Main)».
        let mut resto = &detalle[codec.len()..];
        let mut perfil = None;
        while let Some((dice, detras)) = resto.strip_prefix(" (").and_then(|r| r.split_once(')')) {
            if !dice.starts_with("lib") {
                perfil = Some(dice.to_owned());
                break;
            }
            resto = detras;
        }
        let flujo = Flujo {
            numero,
            codec,
            perfil,
            luz: (clase == "Video").then(|| Luz::de_la_pista(detalle)),
        };
        match clase {
            // La carátula de un disco también es una pista de imagen.
            "Video" if p.imagen.is_none() && !detalle.contains("attached pic") => {
                p.medida = detalle.split([',', ' ']).find_map(|trozo| {
                    let (ancho, alto) = trozo.split_once('x')?;
                    // «0x31637661» es la etiqueta del códec, no un tamaño.
                    Some((ancho.parse().ok().filter(|&a| a > 0)?, alto.parse().ok()?))
                });
                p.sin_etiqueta = detalle.contains("(hev1 / ");
                p.imagen = Some(flujo);
                en_la_imagen = true;
            }
            "Audio" => {
                // «1(spa)» o «1[0x2](spa)».
                let marca = que_pista
                    .rsplit_once('(')
                    .and_then(|(_, i)| i.strip_suffix(')'));
                p.idiomas
                    .extend(marca.filter(|i| *i != "und").map(str::to_owned));
                p.sonidos.push(flujo);
            }
            "Subtitle" if Subtitulos::enviables(&flujo.codec) => p.textos.push(flujo),
            "Subtitle" => p.dibujos += 1,
            _ => {}
        }
    }
    p
}

/// La luz que hay que quitarle a la imagen, si se recodifica y es HDR.
fn por_adaptar(p: &Pistas, para: Para, mac: DelMac) -> Option<Luz> {
    let imagen = p.imagen.as_ref()?;
    let luz = imagen.luz.filter(|&l| sin_hdr::hace_falta(l))?;
    (!para.deja_imagen(imagen, mac)).then_some(luz)
}

fn argumentos(p: &Pistas, para: Para, mac: DelMac) -> Vec<String> {
    let mut a: Vec<String> = Vec::new();
    let mut poner = |partes: &[&str]| a.extend(partes.iter().map(|&t| t.to_owned()));
    if let Some(i) = &p.imagen {
        poner(&["-map", &format!("0:{}", i.numero)]);
        if para.deja_imagen(i, mac) {
            poner(&["-c:v", "copy"]);
            if i.codec == "hevc" {
                // Con la otra etiqueta, los aparatos de Apple no lo abren.
                poner(&["-tag:v", "hvc1"]);
            }
        } else {
            poner(&["-c:v", "h264_videotoolbox", "-pix_fmt", "yuv420p"]);
            let (ritmo, medida) = match para {
                Para::Tele | Para::Mac => ("8M", None),
                Para::Movil => ("2500k", Some(("-2", "'min(720,ih)'"))),
            };
            poner(&["-b:v", ritmo]);
            let pasos = por_adaptar(p, para, mac)
                .and_then(|luz| sin_hdr::pasos(luz, medida))
                .or_else(|| medida.map(|(ancho, alto)| format!("scale={ancho}:{alto}")));
            if let Some(pasos) = pasos {
                poner(&["-vf", &pasos]);
            }
        }
    }
    for (i, s) in p.sonidos.iter().enumerate() {
        poner(&["-map", &format!("0:{}", s.numero)]);
        let codec = format!("-c:a:{i}");
        if para.deja_sonido(s) {
            poner(&[&codec, "copy"]);
        } else {
            let ritmo = if para == Para::Movil { "160k" } else { "256k" };
            poner(&[&codec, "aac", &format!("-b:a:{i}"), ritmo]);
            poner(&[&format!("-ac:a:{i}"), "2"]);
        }
    }
    for t in &p.textos {
        poner(&["-map", &format!("0:{}", t.numero)]);
    }
    if !p.textos.is_empty() {
        poner(&["-c:s", "mov_text"]);
    }
    poner(&[
        "-dn",
        "-map_chapters",
        "0",
        "-movflags",
        "+faststart",
        "-f",
        "mp4",
    ]);
    a
}

async fn uno(
    ffmpeg: &Path,
    video: File,
    pistas: &Pistas,
    para: Para,
    carpeta: &Path,
    salida: &Path,
    avance: &(dyn Fn(f32) + Send + Sync),
) -> Result<()> {
    let mac = DelMac::este();
    let argumentos = argumentos(pistas, para, mac);
    let dura = pistas.duracion;
    let luz = por_adaptar(pistas, para, mac);
    let hecho = correr(
        ffmpeg,
        video,
        luz,
        Entrada::Entera,
        &argumentos,
        dura,
        carpeta,
        salida,
        avance,
    )
    .await;
    // En la carpeta solo tiene que quedar lo convertido.
    let _ = std::fs::remove_file(carpeta.join(sin_hdr::TABLA));
    hecho
}

/// Cómo se lee lo que se le da al conversor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Entrada {
    Entera,
    /// Desde ese segundo.
    Desde(f64),
    /// Está mal: se busca más adentro qué trae, y lo ilegible se salta.
    Danada,
}

/// Lo que se le dice al conversor para leer un archivo que está mal.
pub(crate) const A_PESAR_DE_TODO: [&str; 8] = [
    "-fflags",
    "+genpts+discardcorrupt+igndts",
    "-err_detect",
    "ignore_err",
    "-analyzeduration",
    "100M",
    "-probesize",
    "100M",
];

impl Entrada {
    fn argumentos(self) -> Vec<String> {
        match self {
            Self::Entera => Vec::new(),
            Self::Desde(d) => vec!["-ss".to_owned(), format!("{d:.3}")],
            Self::Danada => A_PESAR_DE_TODO.map(str::to_owned).to_vec(),
        }
    }
}

/// Pone al conversor a trabajar y espera a que acabe. Con `adapta`, los argumentos llevan los pasos que pasan esa
/// luz a la de siempre. `entrada` dice cómo se lee; `dura` es lo que durará
/// lo que salga, para saber cuánto lleva.
#[expect(
    clippy::too_many_arguments,
    reason = "son los de una orden del conversor, y solo la usan tres sitios"
)]
pub(crate) async fn correr(
    ffmpeg: &Path,
    video: File,
    adapta: Option<Luz>,
    entrada: Entrada,
    argumentos: &[String],
    dura: Option<f64>,
    carpeta: &Path,
    salida: &Path,
    avance: &(dyn Fn(f32) + Send + Sync),
) -> Result<()> {
    if let Some(luz) = adapta {
        sin_hdr::preparar(ffmpeg, luz, carpeta).await?;
    }
    let mut proceso = encerrado(ffmpeg, video, Some(carpeta))?
        .current_dir(carpeta)
        .args(adapta.iter().flat_map(|_| sin_hdr::CON_EL_APARATO))
        .args(["-loglevel", "error", "-nostats", "-progress", "pipe:1"])
        .args(entrada.argumentos())
        .args(["-i", "fd:"])
        .args(argumentos)
        .arg(salida)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| {
            format!(
                "no se pudo arrancar el conversor: {}",
                crate::fallos::causa(&e)
            )
        })?;
    let _testigo = proceso.id().and_then(|p| Testigo::de(p, false).ok());
    let mut lineas = BufReader::new(proceso.stdout.take().ok_or("sin avance")?).lines();
    while let Some(linea) = lineas.next_line().await? {
        if let (Some(hecho), Some(total)) = (
            linea
                .strip_prefix("out_time_us=")
                .and_then(|n| n.trim().parse::<f64>().ok()),
            dura.filter(|d| *d > 0.0),
        ) {
            avance((hecho / 1e6 / total).clamp(0.0, 1.0) as f32);
        }
    }
    if proceso.wait().await?.success() {
        return Ok(());
    }
    Err(match salud::espacio_libre_bytes(carpeta) {
        Some(libre) if libre < ESPACIO_MINIMO_BYTES => {
            CausaFallo::DiscoLleno.mensaje_puntual(None).into()
        }
        _ => con_arreglo(Sirve::OtraCopia, "el conversor no ha podido con ese vídeo"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `UNDALOAD_FFMPEG=/ruta/a/ffmpeg cargo test -p undaload-engines mide_de_verdad -- --ignored`.
    #[tokio::test]
    #[ignore = "necesita un ffmpeg en UNDALOAD_FFMPEG"]
    async fn mide_de_verdad_un_archivo_y_una_carpeta() {
        let ffmpeg = PathBuf::from(std::env::var_os("UNDALOAD_FFMPEG").expect("UNDALOAD_FFMPEG"));
        let base = std::env::temp_dir().join(format!("undaload-medir-{}", std::process::id()));
        let carpeta = base.join("episodio");
        let temporada = base.join("temporada");
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        std::fs::create_dir_all(&temporada).expect("carpeta");
        let crear = |salida: &Path, tamano: &str, segundos: u32| {
            let fuente = format!("testsrc=size={tamano}:duration={segundos}:rate=10");
            let fin = std::process::Command::new(&ffmpeg)
                .args(["-loglevel", "error", "-f", "lavfi", "-i", &fuente])
                .args(["-c:v", "mpeg4"])
                .arg(salida)
                .status()
                .expect("ffmpeg");
            assert!(fin.success());
        };
        let suelto = base.join("suelto.mkv");
        crear(&suelto, "1920x1080", 4);
        crear(&carpeta.join("Silo S01E01.mkv"), "1280x720", 30);
        crear(&carpeta.join("corto.mkv"), "320x240", 1);
        crear(&temporada.join("Silo S01E01.mkv"), "640x360", 4);
        crear(&temporada.join("Silo S01E02.mkv"), "640x360", 4);

        let uno = medir_con(&ffmpeg, &suelto).await.expect("suelto");
        assert_eq!((uno.ancho, uno.alto, uno.videos), (1920, 1080, 1));
        assert!(
            uno.duracion.is_some_and(|d| (3.5..4.5).contains(&d)),
            "{uno:?}"
        );
        let con_muestra = medir_con(&ffmpeg, &carpeta).await.expect("carpeta");
        assert_eq!(
            (con_muestra.ancho, con_muestra.alto, con_muestra.videos),
            (1280, 720, 1)
        );
        let dos = medir_con(&ffmpeg, &temporada).await.expect("temporada");
        assert_eq!(dos.videos, 2);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn el_tamano_de_la_imagen_no_se_confunde_con_la_etiqueta_del_codec() {
        let pistas = leer_pistas(concat!(
            "  Duration: 00:49:10.00, start: 0.000000, bitrate: 5000 kb/s\n",
            "  Stream #0:0(und): Video: h264 (High) (avc1 / 0x31637661), yuv420p(tv, bt709), ",
            "1920x1080 [SAR 1:1 DAR 16:9], 4800 kb/s, 24 fps (default)\n",
        ));
        assert_eq!(pistas.medida, Some((1920, 1080)));
        assert_eq!(pistas.duracion, Some(2_950.0));
    }

    const DICE: &str = "Input #0, matroska,webm, from 'x.mkv':
  Metadata:
    title           : Stream #0:9: Video: h264 (High)
  Duration: 00:42:10.50, start: 0.000000, bitrate: 2000 kb/s
  Stream #0:0(eng): Video: hevc (Main 10), yuv420p10le(tv), 1920x1080, 23.98 fps (default)
  Stream #0:1(spa): Audio: dts (DTS-HD MA), 48000 Hz, 5.1(side), s32p (24 bit) (default)
      Metadata:
        title           : x
  Stream #0:2[0x3](eng): Audio: ac3, 48000 Hz, stereo, fltp, 192 kb/s
  Stream #0:3(spa): Subtitle: subrip (srt)
  Stream #0:4: Subtitle: hdmv_pgs_subtitle (pgssub)
  Stream #0:5: Video: mjpeg (Baseline), yuvj420p, 600x882, 90k tbr (attached pic)
At least one output file must be specified
";

    #[test]
    fn se_leen_las_pistas_sin_creerse_los_titulos() {
        let p = leer_pistas(DICE);
        assert_eq!(p.duracion, Some(2530.5));
        let imagen = p.imagen.as_ref().unwrap();
        assert_eq!((imagen.numero, imagen.codec.as_str()), (0, "hevc"));
        assert_eq!(imagen.perfil.as_deref(), Some("Main 10"));
        let codecs: Vec<_> = p
            .sonidos
            .iter()
            .map(|s| (s.numero, s.codec.as_str()))
            .collect();
        assert_eq!(codecs, [(1, "dts"), (2, "ac3")]);
        assert_eq!(p.idiomas, ["spa", "eng"]);
        assert_eq!(p.textos.len(), 1, "los subtítulos de dibujo no caben");
        assert_eq!(p.dibujos, 1, "y se cuentan, para decirlo");
        assert_eq!(leer_pistas("nada\n  Stream #0:\n"), Pistas::default());
        assert_eq!(imagen.luz, Some(Luz::Normal));
        assert_eq!(p.sonidos[0].luz, None);
    }

    #[test]
    fn para_la_tele_no_se_toca_lo_que_ya_vale_y_para_el_movil_se_reduce() {
        let p = leer_pistas(DICE);
        let tele = argumentos(&p, Para::Tele, DelMac::default()).join(" ");
        assert!(
            tele.contains("-map 0:0 -c:v copy -tag:v hvc1"),
            "la imagen pasa tal cual: {tele}"
        );
        assert!(tele.contains("-map 0:1 -c:a:0 aac"), "DTS no: {tele}");
        assert!(tele.contains("-map 0:2 -c:a:1 copy"), "AC3 sí: {tele}");
        assert!(tele.contains("-map 0:3 -c:s mov_text"), "{tele}");
        assert!(!tele.contains("0:4") && !tele.contains("0:5"), "{tele}");
        let movil = argumentos(&p, Para::Movil, DelMac::default()).join(" ");
        assert!(movil.contains("h264_videotoolbox") && movil.contains("min(720,ih)"));
        assert!(!sirve(Path::new("a.mkv"), &p, Para::Tele));
        let vale = Pistas {
            sonidos: vec![p.sonidos[1].clone()],
            ..p.clone()
        };
        assert!(sirve(Path::new("a.mp4"), &vale, Para::Tele));
        assert!(!sirve(Path::new("a.mp4"), &vale, Para::Movil));
        assert!(ocupara(9_000_000_000, &p, Para::Movil) < 1_000_000_000);
        assert_eq!(ocupara(9, &p, Para::Tele), 9);
    }

    #[test]
    fn un_hdr_que_se_recodifica_sale_con_la_luz_de_siempre() {
        let con = |codec: &str, puntos: &str, dolby: &str| {
            leer_pistas(&format!(
                "  Stream #0:0: Video: {codec}, yuv420p10le({puntos}), 3840x2160\n    Side data:{dolby}\n  \
                 Stream #0:1: Audio: aac, 48000 Hz\n"
            ))
        };
        let dovi = |perfil: u8, debajo: u8| {
            format!(
                "\n      DOVI configuration record: version: 1.0, profile: {perfil}, level: 6, \
                 compatibility id: {debajo}"
            )
        };
        let mac = DelMac {
            hevc: true,
            av1: true,
        };
        let junto = |p: &Pistas, para| argumentos(p, para, mac).join(" ");
        let pq = "tv, bt2020nc/bt2020/smpte2084";
        let hdr10 = con("hevc (Main 10)", pq, "");
        assert_eq!(
            luz_de("  Stream #0:0: Video: hevc, yuv420p10le(tv), 2x2", 1),
            None
        );
        assert!(
            junto(&hdr10, Para::Tele).contains("-c:v copy"),
            "la tele lo abre"
        );
        let movil = junto(&hdr10, Para::Movil);
        assert!(movil.contains("scale_vt=w=-2:h='min(720,ih)':"), "{movil}");
        assert!(
            movil.contains("-b:v 2500k") && !movil.contains(sin_hdr::TABLA),
            "{movil}"
        );
        let tele = junto(
            &con("av1 (Main)", "tv, bt2020nc/bt2020/arib-std-b67", ""),
            Para::Tele,
        );
        assert!(
            tele.contains("color_trc=arib-std-b67") && tele.contains("-b:v 8M"),
            "{tele}"
        );
        // Con otra imagen debajo, la de debajo; sin ella, ni a la tele ni al Mac se les da como está.
        let con_debajo = con("hevc (Main 10)", "tv", &dovi(8, 1));
        assert_eq!(
            con_debajo.imagen.as_ref().and_then(|i| i.luz),
            Some(Luz::Hdr10)
        );
        assert!(junto(&con_debajo, Para::Tele).contains("-c:v copy"));
        let puro = con("hevc (Main 10)", "pc", &dovi(5, 0));
        for para in [Para::Tele, Para::Mac, Para::Movil] {
            assert!(junto(&puro, para).contains(sin_hdr::TABLA), "{para:?}");
        }
        assert_eq!(por_adaptar(&puro, Para::Mac, mac), Some(Luz::DolbySola));
        assert_eq!(por_adaptar(&hdr10, Para::Mac, mac), None);
    }

    #[test]
    fn para_el_mac_solo_se_recodifica_lo_que_no_abre() {
        let todo = DelMac {
            hevc: true,
            av1: true,
        };
        let con = |imagen: &str, sonido: &str| {
            leer_pistas(&format!(
                "  Stream #0:0: Video: {imagen}, 1920x1080\n  Stream #0:1: Audio: {sonido}, 48000 Hz\n"
            ))
        };
        let av1 = con("av1 (libdav1d) (Main), yuv420p", "opus");
        let hecho = argumentos(&av1, Para::Mac, todo).join(" ");
        assert!(
            hecho.starts_with("-map 0:0 -c:v copy -map 0:1 -c:a:0 copy"),
            "{hecho}"
        );
        let hevc = con("hevc (Main 10), yuv420p10le", "dts (DTS)");
        let hecho = argumentos(&hevc, Para::Mac, todo).join(" ");
        assert!(
            hecho.starts_with("-map 0:0 -c:v copy -tag:v hvc1 -map 0:1 -c:a:0 aac"),
            "que el sonido no valga no toca la imagen: {hecho}"
        );
        // Un Mac sin ese hardware, un perfil de estudio y la tele, que no es el Mac.
        for (pistas, para, mac) in [
            (&av1, Para::Mac, DelMac::default()),
            (
                &con("av1 (libdav1d) (High), yuv444p", "opus"),
                Para::Mac,
                todo,
            ),
            (
                &con("hevc (Rext 4:2:2), yuv422p10le", "aac"),
                Para::Mac,
                todo,
            ),
            (&av1, Para::Tele, todo),
        ] {
            let hecho = argumentos(pistas, para, mac).join(" ");
            assert!(hecho.contains("-c:v h264_videotoolbox"), "{hecho}");
        }
        // Un MP4 con la etiqueta que el Mac no abre sí hay que rehacerlo.
        let mp4 = Path::new("a.mp4");
        let con_etiqueta = |e: &str| con(&format!("hevc (Main) ({e} / 0x31), yuv420p"), "aac");
        assert!(sirve(mp4, &con_etiqueta("hvc1"), Para::Mac));
        assert!(!sirve(mp4, &con_etiqueta("hev1"), Para::Mac));
        assert!(sirve(mp4, &con_etiqueta("hev1"), Para::Tele));
    }

    /// Con vídeos de verdad: los paquetes de imagen salen idénticos, y el Mac abre lo que queda.
    /// `UNDALOAD_FFMPEG=/ruta/a/ffmpeg cargo test -p undaload-engines av1_y_hevc -- --ignored`.
    #[tokio::test]
    #[ignore = "necesita un ffmpeg en UNDALOAD_FFMPEG"]
    async fn av1_y_hevc_cambian_de_envase_sin_tocar_la_imagen() {
        let ffmpeg = PathBuf::from(std::env::var_os("UNDALOAD_FFMPEG").expect("UNDALOAD_FFMPEG"));
        let base = std::env::temp_dir().join(format!("undaload-del-mac-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("carpeta");
        let correr = |argumentos: &[&str]| {
            let fin = std::process::Command::new(&ffmpeg)
                .args(["-loglevel", "error", "-y"])
                .args(argumentos)
                .current_dir(&base)
                .output()
                .expect("ffmpeg");
            assert!(fin.status.success(), "{fin:?}");
            String::from_utf8(fin.stdout).expect("texto")
        };
        for (codec, color) in [("libsvtav1", "yuv420p10le"), ("libx265", "yuv420p10le")] {
            let origen = base.join(format!("{codec}.mkv"));
            let fuente = "testsrc=size=1280x720:rate=24:duration=3";
            let mkv = format!("{codec}.mkv");
            correr(&[
                "-f",
                "lavfi",
                "-i",
                fuente,
                "-f",
                "lavfi",
                "-i",
                "sine=duration=3",
                "-pix_fmt",
                color,
                "-c:v",
                codec,
                "-c:a",
                "libopus",
                &mkv,
            ]);
            let hecho = convertir_con(&ffmpeg, &origen, None, Para::Mac, &|_| {})
                .await
                .expect("convertir");
            assert_eq!(hecho.videos, 1);
            // La última línea: lo que ocupan sus paquetes y su huella.
            let imagen = |ruta: &Path| {
                let ruta = ruta.to_str().expect("texto");
                let copia = ["-map", "0:v", "-c", "copy", "-f", "streamhash", "-"];
                let dicho = correr(&[&["-i", ruta], &copia[..]].concat());
                dicho.lines().last().map(str::to_owned)
            };
            assert_eq!(imagen(&origen), imagen(&hecho.ruta), "{codec}");
            let otra_vez = convertir_con(&ffmpeg, &hecho.ruta, None, Para::Mac, &|_| {}).await;
            assert_eq!(otra_vez.expect("ya vale").videos, 0, "{codec}");
        }
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn de_una_carpeta_salen_los_capitulos_en_orden() {
        let b = std::env::temp_dir().join(format!("undaload-conv-{}", std::process::id()));
        for a in ["T1/b.mkv", "T1/a.mkv", "Sample/x.mkv", "leeme.txt"] {
            let r = b.join(a);
            std::fs::create_dir_all(r.parent().unwrap()).unwrap();
            std::fs::write(r, "x").unwrap();
        }
        let hay: Vec<_> = videos_de(&b)
            .unwrap()
            .iter()
            .map(|v| v.strip_prefix(&b).unwrap().display().to_string())
            .collect();
        assert_eq!(hay, ["T1/a.mkv", "T1/b.mkv"]);
        assert!(videos_de(&b.join("leeme.txt")).is_err());
        let _ = std::fs::remove_dir_all(b);
    }

    #[test]
    fn los_enlaces_no_son_videos_de_la_carpeta() {
        use std::os::unix::fs::symlink;
        let b = std::env::temp_dir().join(format!("undaload-conv-enlaces-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        std::fs::create_dir_all(b.join("obra")).unwrap();
        std::fs::create_dir_all(b.join("privado")).unwrap();
        std::fs::write(b.join("obra/a.mkv"), "x").unwrap();
        std::fs::write(b.join("privado/casa.mkv"), "x").unwrap();
        symlink(b.join("privado/casa.mkv"), b.join("obra/pelicula.mkv")).unwrap();
        symlink(b.join("privado"), b.join("obra/T2")).unwrap();
        assert_eq!(
            videos_de(&b.join("obra")).unwrap(),
            [b.join("obra/a.mkv")],
            "dentro de la carpeta"
        );
        for elegida in ["obra/pelicula.mkv", "obra/T2"] {
            assert!(videos_de(&b.join(elegida)).is_err(), "{elegida}");
        }
        let _ = std::fs::remove_dir_all(b);
    }

    /// Con un conversor de verdad, encerrado como en la app:
    /// `UNDALOAD_FFMPEG=/ruta/a/ffmpeg cargo test -p undaload-engines convierte_de_verdad -- --ignored`.
    #[tokio::test]
    #[ignore = "necesita un ffmpeg en UNDALOAD_FFMPEG"]
    async fn en_vivo_convierte_de_verdad() {
        let ffmpeg = PathBuf::from(std::env::var_os("UNDALOAD_FFMPEG").expect("UNDALOAD_FFMPEG"));
        let b = std::env::temp_dir().join(format!("undaload-conv-vivo-{}", std::process::id()));
        let serie = b.join("Serie");
        std::fs::create_dir_all(&serie).unwrap();
        let texto = b.join("t.srt");
        std::fs::write(&texto, "1\n00:00:00,000 --> 00:00:01,000\nHola\n").unwrap();
        let crear = |nombre: &str, codecs: &[&str]| {
            let fin = std::process::Command::new(&ffmpeg)
                .args(["-loglevel", "error", "-f", "lavfi", "-i"])
                .arg("testsrc2=size=1920x1080:rate=24:duration=3")
                .args(["-f", "lavfi", "-i", "sine=duration=3", "-i"])
                .arg(&texto)
                .args(["-map", "0", "-map", "1", "-map", "2", "-pix_fmt", "yuv420p"])
                .args(codecs)
                .arg(serie.join(nombre))
                .status()
                .unwrap();
            assert!(fin.success(), "{nombre}");
        };
        crear(
            "S01E01.mkv",
            &["-c:v", "h264_videotoolbox", "-c:a", "ac3", "-c:s", "srt"],
        );
        crear(
            "S01E02.mkv",
            &["-c:v", "mpeg4", "-c:a", "libmp3lame", "-c:s", "srt"],
        );
        let vistos = std::sync::Mutex::new(Vec::new());
        let avance = |a| vistos.lock().unwrap().push(a);
        let hecho = convertir_con(&ffmpeg, &serie, None, Para::Tele, &avance)
            .await
            .unwrap();
        assert_eq!(hecho.videos, 2);
        assert_eq!(hecho.ruta.file_name().unwrap(), "Serie (tele)");
        for nombre in ["S01E01.mp4", "S01E02.mp4"] {
            let p = mirar(&ffmpeg, File::open(hecho.ruta.join(nombre)).unwrap())
                .await
                .unwrap();
            println!("{nombre}: {p:?}");
            assert_eq!(p.imagen.as_ref().unwrap().codec, "h264");
            assert!(p.sonidos.len() == 1 && p.textos.len() == 1);
            assert!((p.duracion.unwrap() - 3.0).abs() < 0.3);
            assert!(sirve(&hecho.ruta.join(nombre), &p, Para::Tele));
        }
        assert!(vistos.lock().unwrap().is_sorted(), "{vistos:?}");
        assert_eq!(vistos.lock().unwrap().last(), Some(&1.0));
        // Lo ya convertido se deja como está.
        let otra = convertir_con(&ffmpeg, &hecho.ruta, None, Para::Tele, &|_| ())
            .await
            .unwrap();
        assert_eq!(
            (otra.videos, otra.ruta.file_name()),
            (0, hecho.ruta.file_name())
        );
        let movil = convertir_con(
            &ffmpeg,
            &serie.join("S01E01.mkv"),
            None,
            Para::Movil,
            &|_| (),
        )
        .await
        .unwrap();
        assert!(movil.ruta.ends_with("Serie/S01E01 (móvil).mp4"));
        // Lo que se puso en su sitio después de mirar la carpeta no se lee.
        std::fs::create_dir(b.join("privado")).unwrap();
        std::fs::rename(serie.join("S01E01.mkv"), b.join("privado/casa.mkv")).unwrap();
        std::os::unix::fs::symlink(b.join("privado/casa.mkv"), serie.join("S01E01.mkv")).unwrap();
        assert!(dentro::abrir(&serie.canonicalize().unwrap(), &serie.join("S01E01.mkv")).is_err());
        assert!(
            convertir_con(
                &ffmpeg,
                &serie.join("S01E01.mkv"),
                None,
                Para::Movil,
                &|_| ()
            )
            .await
            .is_err()
        );
        // Uno roto o a medias no deja nada.
        std::fs::write(b.join("roto.mkv"), vec![7; 4096]).unwrap();
        assert!(
            convertir_con(&ffmpeg, &b.join("roto.mkv"), None, Para::Tele, &|_| ())
                .await
                .is_err()
        );
        let otro = serie.join("S01E02.mkv");
        let tarea = convertir_con(&ffmpeg, &otro, None, Para::Movil, &|_| ());
        let _ = tokio::time::timeout(std::time::Duration::from_millis(400), tarea).await;
        let restos = std::fs::read_dir(&serie)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with(".undaload"))
            .count();
        assert_eq!(restos, 0);
        let _ = std::fs::remove_dir_all(b);
    }
}
