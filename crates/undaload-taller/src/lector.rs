//! Leer el texto que se ve en una imagen, con el reconocimiento de macOS, en el propio Mac.
//!
//! Va en un proceso suyo, encerrado, que solo recibe píxeles: quien abrió el archivo de fuera fue otro. Lo
//! único que puede escribir es la carpeta en la que macOS guarda el modelo ya preparado para este Mac; sin ella
//! lo prepararía cada vez, y tarda cerca de un minuto.

use std::io::{Read, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::ptr::null_mut;
use std::sync::mpsc::channel;
use std::time::Duration;

use rune_objc::core_graphics::CGImage;
use rune_objc::foundation::NSString;
use rune_objc::runtime::{CGRect, NSRange};
use rune_objc::{AnyObject, autoreleasepool, class, msg_send};
use serde::{Deserialize, Serialize};
use undaload_sistema::caja::{Caja, Permisos};

use crate::mensajes::PaginaPdf;
use crate::oficio::mapa::con_imagen;

/// Argumento con el que se arranca.
pub(crate) const ARGUMENTO: &str = "--lector-de-texto";
/// Lado mayor que se admite.
const LADO: u32 = 8_192;
/// Lo más que se devuelve: una página llena de letra pequeña no llega.
const MAX_RESPUESTA: u64 = 4 << 20;
const MAX_RENGLONES: usize = 4_000;
/// La primera vez macOS prepara el modelo.
const PLAZO: Duration = Duration::from_secs(180);
/// Donde macOS guarda el modelo preparado, dentro de la carpeta de cachés de quien lo pide.
const PREPARADO: &str = "com.apple.e5rt.e5bundlecache";

#[link(name = "Vision", kind = "framework")]
unsafe extern "C" {}

/// Un renglón de texto y dónde está.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Leido {
    /// Lo que pone.
    pub texto: String,
    /// `[x, y, ancho, alto]`, de cero a uno, con el cero arriba a la izquierda.
    pub caja: [f32; 4],
    /// Sus palabras, en orden: qué letras son y dónde están. Vacío, si macOS no lo dice.
    #[serde(default)]
    pub palabras: Vec<(Range<usize>, [f32; 4])>,
}

/// Lo leído en una página escaneada, como el texto de una que lo trae: con cada letra en su sitio, para buscar en ella
/// y seleccionarla.
#[must_use]
pub fn como_pagina(renglones: &[Leido]) -> PaginaPdf {
    let mut pagina = PaginaPdf::default();
    let mut anterior: Option<[f32; 4]> = None;
    for r in renglones {
        if let Some(antes) = anterior {
            pagina.texto.push(if sigue_la_linea(antes, r.caja) {
                ' '
            } else {
                '\n'
            });
            pagina.letras.push([0.0; 4]);
        }
        anterior = Some(r.caja);
        let cuantas = r.texto.chars().count();
        let mut letras = vec![[0.0; 4]; cuantas];
        let entero = [(0..cuantas, r.caja)];
        let palabras = if r.palabras.is_empty() {
            &entero[..]
        } else {
            &r.palabras
        };
        for (cuales, [x, y, w, h]) in palabras {
            // Dentro de una palabra se reparten por igual: para pintarla y seleccionarla basta.
            let ancho = w / cuales.len().max(1) as f32;
            for (i, sitio) in letras
                .iter_mut()
                .take(cuales.end)
                .skip(cuales.start)
                .enumerate()
            {
                *sitio = [x + ancho * i as f32, *y, ancho, *h];
            }
        }
        for (c, sitio) in r.texto.chars().zip(letras) {
            pagina.texto.push(c);
            pagina
                .letras
                .push(if c.is_whitespace() { [0.0; 4] } else { sitio });
        }
    }
    pagina
}

/// ¿Va a la derecha del de antes, a su misma altura?
fn sigue_la_linea([x, y, w, h]: [f32; 4], este: [f32; 4]) -> bool {
    let centro = este[1] + este[3] / 2.0;
    este[0] >= x + w * 0.9 && (y..y + h).contains(&centro)
}

/// Los píxeles que se le dan a leer: rojo, verde y azul, por filas y sin huecos.
#[derive(Clone, Copy, Debug)]
pub struct ParaLeer<'a> {
    /// Ancho.
    pub ancho: u32,
    /// Alto.
    pub alto: u32,
    /// Tres bytes por punto.
    pub rgb: &'a [u8],
}

/// Las carpetas donde macOS deja el modelo preparado para este programa: una por cada nombre con el que lo
/// puede llamar.
pub(crate) fn caches(programa: &Path) -> Vec<PathBuf> {
    let Some(casa) = std::env::var_os("HOME") else {
        return Vec::new();
    };
    let base = PathBuf::from(casa).join("Library/Caches");
    let nombre = programa
        .file_name()
        .map(|n| n.to_string_lossy().into_owned());
    // SAFETY: son métodos de NSBundle sin más condición; el texto se retiene antes de copiarlo.
    let del_paquete = unsafe {
        let paquete: *mut AnyObject = msg_send![class!(NSBundle), mainBundle];
        let id: *mut AnyObject = msg_send![paquete, bundleIdentifier];
        NSString::retain_ptr(id.cast()).map(|t| t.to_string())
    };
    [del_paquete, nombre]
        .into_iter()
        .flatten()
        .filter(|n| !n.is_empty() && !n.contains('/'))
        .map(|n| base.join(n).join(PREPARADO))
        .filter(|c| std::fs::create_dir_all(c).is_ok())
        .collect()
}

/// ¿Ha preparado ya macOS el modelo para este programa? Si no, la primera lectura tarda.
#[must_use]
pub fn preparado() -> bool {
    std::env::current_exe().is_ok_and(|programa| preparado_para(&programa))
}

fn preparado_para(programa: &Path) -> bool {
    caches(programa).iter().any(|c| {
        std::fs::read_dir(c).is_ok_and(|mut d| d.any(|e| e.is_ok_and(|e| e.path().is_dir())))
    })
}

/// Lee lo que pone en una imagen. Espera a que acabe: fuera del hilo de la interfaz.
///
/// # Errors
/// Con una frase para la persona, si no se puede.
pub fn leer_texto(que: ParaLeer) -> Result<Vec<Leido>, String> {
    let programa = std::env::current_exe().map_err(|_| NO_SE_PUEDE.to_owned())?;
    leer_texto_con(&programa, que)
}

/// Lo mismo con otro programa que llame a [`crate::atender`] nada más empezar.
///
/// # Errors
/// Como [`leer_texto`].
pub fn leer_texto_con(programa: &Path, que: ParaLeer) -> Result<Vec<Leido>, String> {
    let puntos = que.ancho as usize * que.alto as usize;
    let cabe = (1..=LADO).contains(&que.ancho) && (1..=LADO).contains(&que.alto);
    if !cabe || que.rgb.len() != puntos * 3 {
        return Err("La imagen es demasiado grande para leerla".to_owned());
    }
    let caches = caches(programa);
    let escribe: Vec<&Path> = caches.iter().map(PathBuf::as_path).collect();
    let caja = Caja {
        programa,
        // macOS mira qué hay al lado del programa para saber de qué app es.
        lee: programa.parent(),
        escribe: None,
        puerto: None,
    };
    let permisos = Permisos {
        escribe: &escribe,
        ..Permisos::default()
    };
    let mut proceso = caja
        .orden_con(&permisos)
        .and_then(|mut orden| {
            orden
                .arg(ARGUMENTO)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
        })
        .map_err(|_| NO_SE_PUEDE.to_owned())?;
    let (Some(mut entrada), Some(salida)) = (proceso.stdin.take(), proceso.stdout.take()) else {
        let _ = proceso.kill();
        return Err(NO_SE_PUEDE.to_owned());
    };
    // Lee mientras se le escribe, para que nadie se quede esperando al otro.
    let (contar, oido) = channel();
    std::thread::spawn(move || {
        let mut dicho = Vec::new();
        let fin = salida.take(MAX_RESPUESTA).read_to_end(&mut dicho);
        let _ = contar.send(fin.map(|_| dicho));
    });
    let _ = entrada
        .write_all(&que.ancho.to_le_bytes())
        .and_then(|()| entrada.write_all(&que.alto.to_le_bytes()))
        .and_then(|()| entrada.write_all(que.rgb));
    drop(entrada);
    let dicho = oido.recv_timeout(PLAZO);
    let _ = proceso.kill();
    let _ = proceso.wait();
    let dicho = dicho
        .ok()
        .and_then(Result::ok)
        .and_then(|d| serde_json::from_slice::<Vec<Leido>>(&d).ok());
    dicho.ok_or_else(|| NO_SE_PUEDE.to_owned())
}

const NO_SE_PUEDE: &str = "No se ha podido leer el texto de la imagen";

/// El texto seguido, como se copiaría: los renglones que van en la misma línea, juntos.
#[must_use]
pub fn seguido(renglones: &[Leido]) -> String {
    let mut texto = String::new();
    let mut anterior: Option<[f32; 4]> = None;
    for r in renglones {
        let misma = anterior.is_some_and(|antes| sigue_la_linea(antes, r.caja));
        if !texto.is_empty() {
            texto.push(if misma { ' ' } else { '\n' });
        }
        texto.push_str(&r.texto);
        anterior = Some(r.caja);
    }
    texto
}

/// Si a este proceso le toca leer, lo hace y devuelve con qué código salir.
pub(crate) fn atender() -> Option<i32> {
    if std::env::args_os().nth(1)? != ARGUMENTO {
        return None;
    }
    let bien = recibir().and_then(|(ancho, alto, puntos)| {
        let renglones = autoreleasepool(|| con_imagen(ancho, alto, &puntos, reconocer).flatten())?;
        let dicho = serde_json::to_vec(&renglones).ok()?;
        std::io::stdout().write_all(&dicho).ok()
    });
    Some(i32::from(bien.is_none()))
}

/// Los píxeles, con un byte de sobra por punto, que es como los quiere macOS.
fn recibir() -> Option<(usize, usize, Vec<u8>)> {
    let mut entrada = std::io::stdin().lock();
    let mut lado = || {
        let mut b = [0; 4];
        entrada.read_exact(&mut b).ok()?;
        let n = u32::from_le_bytes(b);
        (1..=LADO).contains(&n).then_some(n as usize)
    };
    let (ancho, alto) = (lado()?, lado()?);
    let mut rgb = vec![0; ancho * alto * 3];
    entrada.read_exact(&mut rgb).ok()?;
    let puntos = rgb
        .as_chunks::<3>()
        .0
        .iter()
        .flat_map(|[r, g, b]| [*b, *g, *r, 255])
        .collect();
    Some((ancho, alto, puntos))
}

fn reconocer(imagen: &CGImage) -> Option<Vec<Leido>> {
    const PRECISO: isize = 0; // VNRequestTextRecognitionLevelAccurate
    // SAFETY: son objetos de Vision y Foundation creados aquí y soltados al salir; los que se piden prestados
    // no se usan después de soltar a su dueño, y cada mensaje lleva los tipos que declara su cabecera.
    unsafe {
        let peticion: *mut AnyObject = msg_send![class!(VNRecognizeTextRequest), new];
        let () = msg_send![peticion, setRecognitionLevel: PRECISO];
        let () = msg_send![peticion, setUsesLanguageCorrection: true];
        let () = msg_send![peticion, setAutomaticallyDetectsLanguage: true];
        let idiomas: *mut AnyObject = msg_send![class!(NSMutableArray), array];
        for idioma in ["es-ES", "en-US", "fr-FR", "it-IT", "de-DE", "pt-BR"] {
            let idioma = NSString::from_str(idioma);
            let () = msg_send![idiomas, addObject: idioma.as_objc_ptr()];
        }
        let () = msg_send![peticion, setRecognitionLanguages: idiomas];
        let manejador: *mut AnyObject = msg_send![class!(VNImageRequestHandler), alloc];
        let nada: *mut AnyObject = msg_send![class!(NSDictionary), dictionary];
        let imagen: *const CGImage = imagen;
        let manejador: *mut AnyObject =
            msg_send![manejador, initWithCGImage: imagen, options: nada];
        let peticiones: *mut AnyObject = msg_send![class!(NSArray), arrayWithObject: peticion];
        let error: *mut *mut AnyObject = null_mut();
        let bien: bool = msg_send![manejador, performRequests: peticiones, error: error];
        let hallado: *mut AnyObject = msg_send![peticion, results];
        let renglones = (bien && !hallado.is_null()).then(|| {
            let cuantos: usize = msg_send![hallado, count];
            (0..cuantos.min(MAX_RENGLONES))
                .filter_map(|i| {
                    let uno: *mut AnyObject = msg_send![hallado, objectAtIndex: i];
                    renglon(uno)
                })
                .collect::<Vec<_>>()
        });
        let () = msg_send![manejador, release];
        let () = msg_send![peticion, release];
        renglones
    }
}

/// SAFETY: `uno` tiene que ser un `VNRecognizedTextObservation` vivo.
unsafe fn renglon(uno: *mut AnyObject) -> Option<Leido> {
    // SAFETY: lo garantiza quien llama; el texto se retiene antes de copiarlo.
    unsafe {
        let mejores: *mut AnyObject = msg_send![uno, topCandidates: 1_usize];
        let mejor: *mut AnyObject = msg_send![mejores, firstObject];
        if mejor.is_null() {
            return None;
        }
        let texto: *mut AnyObject = msg_send![mejor, string];
        let texto = NSString::retain_ptr(texto.cast())?.to_string();
        let r: CGRect = msg_send![uno, boundingBox];
        let palabras = trozos(&texto)
            .into_iter()
            .filter_map(|(letras, en_utf16)| {
                let error: *mut *mut AnyObject = null_mut();
                let suya: *mut AnyObject =
                    msg_send![mejor, boundingBoxForRange: en_utf16, error: error];
                if suya.is_null() {
                    return None;
                }
                let r: CGRect = msg_send![suya, boundingBox];
                Some((letras, de_arriba(r)))
            })
            .collect();
        Some(Leido {
            texto,
            caja: de_arriba(r),
            palabras,
        })
    }
}

/// Para Vision, el cero está abajo.
fn de_arriba(r: CGRect) -> [f32; 4] {
    [
        r.origin.x,
        1.0 - r.origin.y - r.size.height,
        r.size.width,
        r.size.height,
    ]
    .map(|v| v.clamp(0.0, 1.0) as f32)
}

/// Las palabras de un renglón: qué letras son, y lo mismo como lo cuenta macOS.
fn trozos(texto: &str) -> Vec<(Range<usize>, NSRange)> {
    let mut salen = Vec::new();
    let (mut letra, mut utf16) = (0, 0);
    let mut abierta: Option<(usize, usize)> = None;
    for c in texto.chars().chain([' ']) {
        if c.is_whitespace() {
            if let Some((l, u)) = abierta.take() {
                let en_utf16 = NSRange {
                    location: u,
                    length: utf16 - u,
                };
                salen.push((l..letra, en_utf16));
            }
        } else {
            abierta.get_or_insert((letra, utf16));
        }
        letra += 1;
        utf16 += c.len_utf16();
    }
    salen
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_que_va_en_la_misma_linea_se_copia_seguido() {
        let r = |texto: &str, caja| Leido {
            texto: texto.into(),
            caja,
            palabras: Vec::new(),
        };
        let renglones = [
            r("Capítulo", [0.1, 0.1, 0.2, 0.05]),
            r("primero", [0.32, 0.105, 0.2, 0.05]),
            r("Era de noche.", [0.1, 0.2, 0.4, 0.05]),
        ];
        assert_eq!(seguido(&renglones), "Capítulo primero\nEra de noche.");
        assert_eq!(seguido(&[]), "");
    }

    #[test]
    fn una_pagina_leida_tiene_cada_letra_en_su_sitio() {
        let renglones = [
            Leido {
                texto: "El mar".into(),
                caja: [0.1, 0.1, 0.6, 0.05],
                palabras: vec![(0..2, [0.1, 0.1, 0.2, 0.05]), (3..6, [0.4, 0.1, 0.3, 0.05])],
            },
            Leido {
                texto: "sube".into(),
                caja: [0.1, 0.2, 0.4, 0.05],
                palabras: Vec::new(),
            },
        ];
        let p = como_pagina(&renglones);
        assert_eq!(p.texto, "El mar\nsube");
        assert_eq!(p.letras.len(), p.texto.chars().count());
        let x = |i: usize| (p.letras[i][0] * 100.0).round();
        assert_eq!([x(0), x(1), x(3), x(5)], [10.0, 20.0, 40.0, 60.0]);
        assert_eq!(p.letras[2], [0.0; 4], "un espacio no tiene sitio");
        assert_eq!([x(7), x(10)], [10.0, 40.0]);
    }

    #[test]
    fn las_palabras_se_cuentan_en_letras_y_como_macos() {
        let hay = trozos("  año 🌊 mar");
        let letras: Vec<_> = hay.iter().map(|(l, _)| l.clone()).collect();
        assert_eq!(letras, [2..5, 6..7, 8..11]);
        let suyos: Vec<_> = hay.iter().map(|(_, r)| (r.location, r.length)).collect();
        assert_eq!(suyos, [(2, 3), (6, 2), (9, 3)]);
    }
}
