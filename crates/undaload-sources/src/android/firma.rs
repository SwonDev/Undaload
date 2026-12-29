//! La firma de un índice de F-Droid: un JAR con `entry.json`, firmado con la clave del repositorio.
//! La huella de esa clave va escrita aquí; la que traiga el JAR no vale de nada por sí sola.
//!
//! Se comprueba toda la cadena: certificado fijado → firma del `.SF` → resumen del `MANIFEST.MF` →
//! resumen de `entry.json`. De ahí sale el SHA-256 del índice, y del índice el de cada APK.

use std::io::{Cursor, Read};

use aws_lc_rs::signature::{RSA_PKCS1_2048_8192_SHA256, UnparsedPublicKey};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use sha2::{Digest, Sha256};
use x509_parser::prelude::{FromDer, X509Certificate};

/// Lo que puede ocupar cada archivo de dentro: los de verdad miden unos kilobytes.
const TOPE: u64 = 1024 * 1024;

const ALTERADO: &str = "La firma del índice no es válida";

/// El contenido de `entry.json`, si el JAR está firmado por la clave de esa huella.
///
/// # Errors
/// Si falta algo, la firma no es de esa clave o algo no coincide con lo firmado.
pub fn entrada_firmada(jar: &[u8], huella: &str) -> Result<Vec<u8>, String> {
    let mut zip = zip::ZipArchive::new(Cursor::new(jar)).map_err(|_| ALTERADO)?;
    let nombres: Vec<String> = zip
        .file_names()
        .filter_map(|n| n.ok().map(|n| n.into_owned()))
        .collect();
    let de_firma = |final_: &str| {
        let mut hay = nombres
            .iter()
            .filter(|n| n.starts_with("META-INF/") && n.ends_with(final_));
        // Con dos firmas no se sabe cuál manda.
        match (hay.next(), hay.next()) {
            (Some(uno), None) => Ok(uno.clone()),
            _ => Err(ALTERADO),
        }
    };
    let (sf, rsa) = (de_firma(".SF")?, de_firma(".RSA")?);
    let mut leer = |nombre: &str| -> Result<Vec<u8>, String> {
        let archivo = zip.by_name(nombre).map_err(|_| ALTERADO)?;
        let mut datos = Vec::new();
        archivo
            .take(TOPE + 1)
            .read_to_end(&mut datos)
            .map_err(|_| ALTERADO)?;
        (datos.len() as u64 <= TOPE)
            .then_some(datos)
            .ok_or_else(|| ALTERADO.to_owned())
    };
    let entrada = leer("entry.json")?;
    let manifiesto = leer("META-INF/MANIFEST.MF")?;
    let firmas = leer(&sf)?;
    let bloque = leer(&rsa)?;

    let (certificado, firma) = bloque_pkcs7(&bloque).ok_or(ALTERADO)?;
    if hex(&Sha256::digest(certificado)) != huella {
        return Err("El índice no está firmado por la clave de su repositorio".to_owned());
    }
    let (_, certificado) = X509Certificate::from_der(certificado).map_err(|_| ALTERADO)?;
    let clave = &certificado.public_key().subject_public_key.data;
    UnparsedPublicKey::new(&RSA_PKCS1_2048_8192_SHA256, clave.as_ref())
        .verify(&firmas, firma)
        .map_err(|_| ALTERADO)?;

    let del_manifiesto = atributo(&firmas, None, "SHA-256-Digest-Manifest").ok_or(ALTERADO)?;
    let de_la_entrada =
        atributo(&manifiesto, Some("entry.json"), "SHA-256-Digest").ok_or(ALTERADO)?;
    let coincide = |dicho: String, datos: &[u8]| dicho == STANDARD.encode(Sha256::digest(datos));
    if !coincide(del_manifiesto, &manifiesto) || !coincide(de_la_entrada, &entrada) {
        return Err(ALTERADO.to_owned());
    }
    Ok(entrada)
}

pub(super) fn hex(datos: &[u8]) -> String {
    datos.iter().map(|b| format!("{b:02x}")).collect()
}

/// Un atributo de un manifiesto de JAR: de la cabecera o de la sección de `archivo`. Las líneas
/// largas siguen en la de abajo, que empieza por un espacio.
fn atributo(datos: &[u8], archivo: Option<&str>, clave: &str) -> Option<String> {
    let texto = std::str::from_utf8(datos).ok()?.replace("\r\n", "\n");
    let texto = texto.replace("\n ", "");
    let mut secciones = texto.split("\n\n");
    let seccion = match archivo {
        None => secciones.next()?,
        Some(archivo) => {
            let nombre = format!("Name: {archivo}");
            secciones.find(|s| s.lines().any(|l| l == nombre))?
        }
    };
    seccion
        .lines()
        .find_map(|l| l.strip_prefix(clave)?.strip_prefix(": "))
        .map(str::to_owned)
}

/// Un elemento DER: su etiqueta, lo que lleva dentro y entero, con su cabecera.
#[derive(Clone, Copy)]
struct Elemento<'a> {
    etiqueta: u8,
    dentro: &'a [u8],
    entero: &'a [u8],
}

fn elemento(datos: &[u8]) -> Option<(Elemento<'_>, &[u8])> {
    let (&etiqueta, resto) = datos.split_first()?;
    let (&primero, resto) = resto.split_first()?;
    let (largo, resto) = if primero < 0x80 {
        (usize::from(primero), resto)
    } else {
        let cuantos = usize::from(primero & 0x7f);
        if cuantos == 0 || cuantos > 4 || cuantos > resto.len() {
            return None;
        }
        let largo = resto[..cuantos]
            .iter()
            .fold(0usize, |n, b| (n << 8) | usize::from(*b));
        (largo, &resto[cuantos..])
    };
    if largo > resto.len() {
        return None;
    }
    let total = datos.len() - resto.len() + largo;
    let visto = Elemento {
        etiqueta,
        dentro: &resto[..largo],
        entero: &datos[..total],
    };
    Some((visto, &datos[total..]))
}

fn hijos(mut datos: &[u8]) -> Option<Vec<Elemento<'_>>> {
    let mut todos = Vec::new();
    while !datos.is_empty() {
        let (uno, resto) = elemento(datos)?;
        todos.push(uno);
        datos = resto;
    }
    Some(todos)
}

const SECUENCIA: u8 = 0x30;
const CONJUNTO: u8 = 0x31;
const CADENA: u8 = 0x04;
const PRIMERO_EXPLICITO: u8 = 0xa0;
/// El identificador de SHA-256.
const SHA256: [u8; 9] = [0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01];

/// El certificado y la firma de un `SignedData` de PKCS#7 sin atributos firmados, que es como firman
/// estos repositorios.
fn bloque_pkcs7(datos: &[u8]) -> Option<(&[u8], &[u8])> {
    let (contenido, _) = elemento(datos)?;
    let explicito = *hijos(contenido.dentro)?.get(1)?;
    let firmado = elemento(explicito.dentro)?.0;
    let partes = hijos(firmado.dentro)?;
    let certificados = partes.iter().find(|p| p.etiqueta == PRIMERO_EXPLICITO)?;
    let certificado = elemento(certificados.dentro)?.0.entero;
    let firmantes = partes.last().filter(|p| p.etiqueta == CONJUNTO)?;
    let [firmante] = hijos(firmantes.dentro)?[..] else {
        return None;
    };
    // versión, quién, resumen, [atributos], algoritmo, firma.
    let campos = hijos(firmante.dentro)?;
    let [_, _, resumen, algoritmo, firma] = campos[..] else {
        return None;
    };
    let identificador = elemento(resumen.dentro)?.0.dentro;
    (identificador == SHA256 && algoritmo.etiqueta == SECUENCIA && firma.etiqueta == CADENA)
        .then_some((certificado, firma.dentro))
}
