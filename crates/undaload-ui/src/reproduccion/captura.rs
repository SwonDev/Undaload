//! Llevarse lo que se ve: la imagen, a su tamaño de verdad, o el texto que hay escrito en ella.

use std::path::{Path, PathBuf};

use rune::{ClipboardContent, ClipboardImage, Tx};
use undaload_engines::fallos::Diciendo as _;
use undaload_engines::taller::{Documento, Leido, ParaLeer, Pintar, Urgencia};
use undaload_reproductor::{Cuadro, Imagen, Orden};

use super::Fase;
use crate::errores::Sujeto;
use crate::formato;
use crate::runtime::Evento;
use crate::state::{State, Tono};

/// Qué se hace con lo que se copia.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Para {
    /// La imagen, al portapapeles.
    Copiar,
    /// La imagen, en un archivo.
    Guardar,
    /// El texto que hay en ella, al portapapeles.
    Leer,
}

/// Lo que ha salido, para dejarlo en el portapapeles en cuanto se pueda.
pub enum Hecho {
    /// Una imagen ya comprimida.
    Imagen(ClipboardImage),
    /// Guardada ahí.
    Archivo(PathBuf),
    /// Lo que ponía.
    Texto(String),
    /// Por qué no.
    Fallo(String),
}

impl std::fmt::Debug for Hecho {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Imagen(_) => t!("Imagen"),
            Self::Archivo(_) => t!("Archivo"),
            Self::Texto(_) => t!("Texto"),
            Self::Fallo(_) => t!("Fallo"),
        })
    }
}

/// Pide una copia de lo que se está viendo.
pub fn pedir(s: &mut State, para: Para) {
    let Some(v) = s
        .viendo
        .as_mut()
        .filter(|v| v.fase == Fase::Abierto && v.enviable() && !v.en_la_tele())
    else {
        return;
    };
    v.captura = Some(para);
    v.ordenar(Orden::Capturar);
    if para == Para::Leer {
        v.decir(leyendo());
    }
}

/// Lo que se dice mientras se lee.
pub(crate) fn leyendo() -> &'static str {
    if undaload_engines::taller::preparado() {
        t!("Leyendo el texto")
    } else {
        t!("Preparando la lectura de texto: solo pasa la primera vez")
    }
}

/// El reproductor ya la tiene.
pub(super) fn recibir(s: &mut State, numero: u32) {
    let Some(v) = &mut s.viendo else { return };
    let Some(para) = v.captura.take() else { return };
    // Se coge ya: el reproductor la suelta en cuanto se le pida otra o se cierre.
    let cuadro = Cuadro::de_captura(numero);
    let titulo = format!("{} {}", v.titulo, formato::reloj(v.ahora() as u64));
    hacer(s, para, titulo, move || cuadro?.entero());
}

/// Hace lo pedido con una imagen, fuera del hilo de la interfaz. También vale para una foto o una página.
pub(crate) fn hacer(
    s: &State,
    para: Para,
    titulo: String,
    imagen: impl FnOnce() -> Option<Imagen> + Send + 'static,
) {
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        let hecho = tokio::task::spawn_blocking(move || {
            let imagen = imagen().ok_or(t!("No se ha podido copiar la imagen"))?;
            match para {
                Para::Copiar => comprimir(&imagen).map(Hecho::Imagen),
                Para::Guardar => guardar(&comprimir(&imagen)?, &titulo).map(Hecho::Archivo),
                Para::Leer => leer(&imagen).map(Hecho::Texto),
            }
        })
        .await
        .diciendo("captura", t!("No se ha podido copiar la imagen"))
        .flatten()
        .unwrap_or_else(Hecho::Fallo);
        buzon.enviar(Evento::Cine(super::detras::Noticia::Copiado(hecho)));
    });
}

fn comprimir(i: &Imagen) -> Result<ClipboardImage, String> {
    let rgba: Vec<u8> = i
        .rgb
        .as_chunks::<3>()
        .0
        .iter()
        .flat_map(|[r, g, b]| [*r, *g, *b, 255])
        .collect();
    ClipboardImage::from_rgba(i.ancho, i.alto, &rgba)
        .ok_or_else(|| t!("La imagen es demasiado grande para copiarla").to_owned())
}

/// En la carpeta de imágenes de la persona, con el nombre de lo que se veía y su minuto.
fn guardar(i: &ClipboardImage, titulo: &str) -> Result<PathBuf, String> {
    let casa = std::env::var_os("HOME").ok_or(t!("No se encuentra tu carpeta personal"))?;
    guardar_en(&PathBuf::from(casa).join("Pictures/Undaload"), i, titulo)
}

fn guardar_en(carpeta: &Path, i: &ClipboardImage, titulo: &str) -> Result<PathBuf, String> {
    use std::io::Write as _;
    let no = |e: std::io::Error| {
        tf!(
            "No se ha podido guardar en Imágenes: {}",
            undaload_engines::fallos::causa(&e)
        )
    };
    std::fs::create_dir_all(carpeta).map_err(no)?;
    // Los dos puntos no valen en un nombre de archivo del Mac.
    let nombre: String = titulo
        .chars()
        .map(|c| match c {
            '/' | ':' | '\\' => '.',
            c if c.is_control() => ' ',
            c => c,
        })
        .take(120)
        .collect();
    let nombre = nombre.trim_start_matches('.').trim();
    for n in 1..1_000 {
        let suyo = if n == 1 {
            format!("{nombre}.png")
        } else {
            format!("{nombre} ({n}).png")
        };
        let ruta = carpeta.join(suyo);
        let archivo = std::fs::File::options()
            .write(true)
            .create_new(true)
            .open(&ruta);
        match archivo {
            Ok(mut archivo) => {
                archivo.write_all(i.png()).map_err(no)?;
                return Ok(ruta);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(no(e)),
        }
    }
    Err(t!("Ya hay demasiadas con ese nombre").to_owned())
}

fn leer(i: &Imagen) -> Result<String, String> {
    let renglones = undaload_engines::taller::leer_texto(ParaLeer {
        ancho: i.ancho,
        alto: i.alto,
        rgb: &i.rgb,
    })?;
    Ok(undaload_engines::taller::seguido(&renglones))
}

/// Los renglones que hay escritos en una página, y dónde. Fuera del hilo de la interfaz.
///
/// # Errors
/// Con una frase para la persona, si no se puede.
pub(crate) fn renglones(doc: &Documento, numero: u32) -> Result<Vec<Leido>, String> {
    let i = pagina(doc, numero)?;
    undaload_engines::taller::leer_texto(ParaLeer {
        ancho: i.ancho,
        alto: i.alto,
        rgb: &i.rgb,
    })
}

/// ⇧⌘C: el texto que se ve, sea en un vídeo, una foto, un cómic o una página escaneada.
pub fn leer_lo_que_se_ve(s: &mut State) {
    if s.viendo
        .as_ref()
        .is_some_and(|v| !v.de_audio && v.fase == Fase::Abierto)
    {
        pedir(s, Para::Leer);
        return;
    }
    let hojas = crate::visor::a_la_vista(s);
    if hojas.is_empty() {
        s.avisar(
            Tono::Mal(Sujeto::LaApp),
            t!("Abre antes un vídeo, una foto o una página: se copia el texto que se ve en ella"),
        );
        return;
    }
    s.avisar(Tono::Bien, leyendo());
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        let leido = tokio::task::spawn_blocking(move || {
            let paginas = hojas
                .iter()
                .map(|(doc, numero)| leer(&pagina(doc, *numero)?))
                .collect::<Result<Vec<String>, String>>()?;
            Ok::<_, String>(paginas.join("\n\n").trim().to_owned())
        })
        .await
        .diciendo("captura", t!("No se ha podido leer el texto"))
        .flatten();
        let hecho = leido.map_or_else(Hecho::Fallo, Hecho::Texto);
        buzon.enviar(Evento::Cine(super::detras::Noticia::Copiado(hecho)));
    });
}

/// Una página como píxeles, al tamaño en el que mejor se lee la letra.
fn pagina(doc: &Documento, numero: u32) -> Result<Imagen, String> {
    const LADO: f32 = 3_000.0;
    let medida = doc
        .medidas(vec![numero], Urgencia::Ya)
        .esperar()
        .map_err(|e| e.to_string())?;
    let medida = medida
        .into_iter()
        .flatten()
        .next()
        .ok_or(t!("No se puede leer esa página"))?;
    let escala = LADO / medida.ancho.max(medida.alto).max(1.0);
    let lado = |n: f32| (n * escala).round().max(1.0) as u32;
    let lamina = doc
        .pintar(
            Pintar::entera(numero, lado(medida.ancho), lado(medida.alto)),
            Urgencia::Ya,
        )
        .esperar()
        .map_err(|e| e.to_string())?;
    let (ancho, alto) = lamina.mide();
    let rgba = lamina.rgba().ok_or(t!("No se puede leer esa página"))?;
    // Lo transparente se lee sobre blanco, que es como se ve.
    let rgb = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|[r, g, b, a]| [r, g, b].map(|c| c.saturating_add(255 - a)))
        .collect();
    Ok(Imagen { ancho, alto, rgb })
}

/// Un vídeo o, si no, lo del visor.
fn que_se_ve(s: &State) -> Sujeto {
    if s.viendo.as_ref().is_some_and(|v| !v.de_audio) {
        Sujeto::puesto(s)
    } else {
        Sujeto::del_visor(s)
    }
}

/// Deja en el portapapeles lo que haya llegado. Lo hace el latido, que es quien puede.
pub(super) fn latir(s: &mut State, tx: &mut Tx) -> bool {
    let Some(hecho) = s.cine.copiado.take() else {
        return false;
    };
    let (tono, dicho) = match hecho {
        Hecho::Imagen(imagen) => {
            let (ancho, alto) = imagen.size();
            tx.copy_rich(ClipboardContent::default().with_image(imagen));
            (Tono::Bien, tf!("Imagen copiada, de {ancho} × {alto}"))
        }
        Hecho::Archivo(ruta) => {
            let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
            (
                Tono::Bien,
                tf!("Guardada en Imágenes, Undaload: «{nombre}»"),
            )
        }
        Hecho::Texto(texto) if texto.trim().is_empty() => (
            Tono::Mal(que_se_ve(s)),
            t!("No se ve ningún texto").to_owned(),
        ),
        Hecho::Texto(texto) => {
            let primeras: String = texto.lines().next().unwrap_or_default().chars().collect();
            let corto = if primeras.chars().count() > 40 {
                format!("{}…", primeras.chars().take(40).collect::<String>().trim())
            } else {
                primeras
            };
            tx.copy(texto);
            (Tono::Bien, tf!("Texto copiado: «{corto}»"))
        }
        Hecho::Fallo(motivo) => (Tono::Mal(que_se_ve(s)), motivo),
    };
    // Con un vídeo delante los avisos de la app no se ven: se dice sobre la imagen.
    match s.viendo.as_mut().filter(|v| !v.de_audio) {
        Some(v) => v.decir(dicho),
        None => s.avisar(tono, dicho),
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cada_captura_tiene_su_nombre_y_no_pisa_otra() {
        let carpeta =
            std::env::temp_dir().join(format!("undaload-capturas-{}", std::process::id()));
        let i = comprimir(&Imagen {
            ancho: 2,
            alto: 1,
            rgb: vec![255, 0, 0, 0, 0, 255],
        })
        .expect("se comprime");
        let nombres: Vec<String> = (0..2)
            .map(|_| {
                let ruta =
                    guardar_en(&carpeta, &i, "Metropolis (1927) 1:05:30").expect("se guarda");
                assert!(std::fs::read(&ruta).expect("está").starts_with(b"\x89PNG"));
                ruta.file_name().unwrap().to_string_lossy().into_owned()
            })
            .collect();
        assert_eq!(
            nombres,
            [
                "Metropolis (1927) 1.05.30.png",
                "Metropolis (1927) 1.05.30 (2).png"
            ]
        );
        let _ = std::fs::remove_dir_all(carpeta);
    }
}
