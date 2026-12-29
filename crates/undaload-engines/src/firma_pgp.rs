//! Comprobación de la firma con la que yt-dlp publica las huellas de cada versión.
//!
//! Solo admite lo que esa firma es: OpenPGP v4 de un documento binario, RSA y SHA-256 o SHA-512,
//! hecha con la clave primaria cuya huella está fijada aquí. Todo lo demás se rechaza. No sustituye a
//! una implementación completa de OpenPGP: el crate `pgp` añadía 47 dependencias (tres de ellas en
//! versión preliminar) para una única clave, y `rsa` ya estaba en el árbol.

use rsa::pkcs1v15::Pkcs1v15Sign;
use rsa::{BoxedUint, PublicKey};
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha512};

use crate::Result;

/// Clave pública de publicación de yt-dlp (`public.key` de su repositorio, sin la capa ASCII).
const CLAVE_YTDLP: &[u8] = include_bytes!("../recursos/ytdlp-clave.pgp");
/// Huella de esa clave; si el archivo cambiara, no se aceptaría.
const HUELLA_YTDLP: &str = "ac0cbbe6848d6a873464af4e57cf65933b5a7581";

/// Etiqueta de un paquete OpenPGP de firma.
const PAQUETE_FIRMA: u8 = 2;
/// Etiqueta de un paquete OpenPGP de clave pública primaria.
const PAQUETE_CLAVE: u8 = 6;
/// Algoritmo RSA (firma y cifrado).
const ALGORITMO_RSA: u8 = 1;
/// Identificadores de resumen de OpenPGP.
const RESUMEN_SHA256: u8 = 8;
const RESUMEN_SHA512: u8 = 10;

/// Comprueba que `firma` es de yt-dlp y corresponde exactamente a `datos`.
///
/// # Errors
/// Si la firma no es válida, es de otra clave o tiene un formato que no se admite.
pub fn verificar_ytdlp(datos: &[u8], firma: &[u8]) -> Result<()> {
    verificar(datos, firma, CLAVE_YTDLP, HUELLA_YTDLP)
}

fn verificar(datos: &[u8], firma: &[u8], clave: &[u8], huella: &str) -> Result<()> {
    let clave = leer_clave(clave, huella)?;
    let (etiqueta, cuerpo, resto) = paquete(firma)?;
    if etiqueta != PAQUETE_FIRMA || !resto.is_empty() {
        return Err("la firma de yt-dlp no tiene el formato esperado".into());
    }
    let mut lector = Lector(cuerpo);
    let [version, tipo, algoritmo, resumen] = lector.fijo()?;
    // Tipo 0: firma de un documento binario.
    if (version, tipo, algoritmo) != (4, 0, ALGORITMO_RSA) {
        return Err("la firma de yt-dlp usa un algoritmo que no se admite".into());
    }
    let largo_firmado = usize::from(lector.u16()?);
    lector.tomar(largo_firmado)?;
    // Lo firmado es el documento, la cabecera de la firma y un cierre con su longitud.
    let cabecera = &cuerpo[..6 + largo_firmado];
    let largo_sin_firmar = usize::from(lector.u16()?);
    lector.tomar(largo_sin_firmar)?;
    lector.tomar(2)?;
    let valor = lector.entero()?;
    if !lector.0.is_empty() {
        return Err("la firma de yt-dlp tiene datos de más".into());
    }
    // RSA exige la firma con el largo del módulo, y OpenPGP quita los ceros de delante.
    let largo = rsa::traits::PublicKeyParts::size(&clave);
    if valor.len() > largo {
        return Err("la firma de yt-dlp no corresponde a su clave".into());
    }
    let mut completa = vec![0_u8; largo - valor.len()];
    completa.extend_from_slice(valor);

    let cierre_largo = u32::try_from(cabecera.len())?.to_be_bytes();
    let partes: [&[u8]; 4] = [datos, cabecera, &[4, 0xff], &cierre_largo];
    let valida = match resumen {
        RESUMEN_SHA256 => clave.verify(
            Pkcs1v15Sign::new::<Sha256>(),
            &resumir::<Sha256>(&partes),
            &completa,
        ),
        RESUMEN_SHA512 => clave.verify(
            Pkcs1v15Sign::new::<Sha512>(),
            &resumir::<Sha512>(&partes),
            &completa,
        ),
        _ => return Err("la firma de yt-dlp usa un resumen que no se admite".into()),
    };
    valida.map_err(|_| "la firma de yt-dlp no es válida".into())
}

fn resumir<D: Digest>(partes: &[&[u8]]) -> Vec<u8> {
    let mut suma = D::new();
    for parte in partes {
        suma.update(parte);
    }
    suma.finalize().to_vec()
}

/// Lee la clave primaria y exige que su huella sea la fijada.
fn leer_clave(clave: &[u8], huella: &str) -> Result<PublicKey> {
    let (etiqueta, cuerpo, _) = paquete(clave)?;
    let largo = u16::try_from(cuerpo.len())?.to_be_bytes();
    let real = crate::hash::hexadecimal(&resumir::<Sha1>(&[&[0x99], &largo, cuerpo]));
    if etiqueta != PAQUETE_CLAVE || real != huella {
        return Err("la clave de yt-dlp no es la esperada".into());
    }
    let mut lector = Lector(cuerpo);
    let [version, _, _, _, _, algoritmo] = lector.fijo()?;
    if (version, algoritmo) != (4, ALGORITMO_RSA) {
        return Err("la clave de yt-dlp no es RSA".into());
    }
    let modulo = BoxedUint::from_be_slice_vartime(lector.entero()?);
    let exponente = BoxedUint::from_be_slice_vartime(lector.entero()?);
    Ok(PublicKey::new(modulo, exponente)?)
}

/// Separa el primer paquete OpenPGP: etiqueta, cuerpo y lo que sigue.
fn paquete(datos: &[u8]) -> Result<(u8, &[u8], &[u8])> {
    let mut lector = Lector(datos);
    let [cabecera] = lector.fijo()?;
    if cabecera & 0x80 == 0 {
        return Err("la firma de yt-dlp no tiene el formato esperado".into());
    }
    let (etiqueta, largo) = if cabecera & 0x40 == 0 {
        let largo = match cabecera & 3 {
            0 => usize::from(lector.fijo::<1>()?[0]),
            1 => usize::from(lector.u16()?),
            2 => u32::from_be_bytes(lector.fijo()?) as usize,
            _ => return Err("la firma de yt-dlp no tiene el formato esperado".into()),
        };
        ((cabecera >> 2) & 0x0f, largo)
    } else {
        let [primero] = lector.fijo()?;
        let largo = match primero {
            0..=191 => usize::from(primero),
            192..=223 => {
                let [segundo] = lector.fijo()?;
                ((usize::from(primero) - 192) << 8) + usize::from(segundo) + 192
            }
            255 => u32::from_be_bytes(lector.fijo()?) as usize,
            _ => return Err("la firma de yt-dlp no tiene el formato esperado".into()),
        };
        (cabecera & 0x3f, largo)
    };
    let cuerpo = lector.tomar(largo)?;
    Ok((etiqueta, cuerpo, lector.0))
}

/// Lectura secuencial que nunca se sale de los datos.
struct Lector<'datos>(&'datos [u8]);

impl<'datos> Lector<'datos> {
    fn tomar(&mut self, n: usize) -> Result<&'datos [u8]> {
        let (parte, resto) = self
            .0
            .split_at_checked(n)
            .ok_or("la firma de yt-dlp no tiene el formato esperado")?;
        self.0 = resto;
        Ok(parte)
    }

    fn fijo<const N: usize>(&mut self) -> Result<[u8; N]> {
        Ok(self.tomar(N)?.try_into()?)
    }

    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_be_bytes(self.fijo()?))
    }

    /// Entero de precisión arbitraria: dos bytes con su largo en bits y el valor.
    fn entero(&mut self) -> Result<&'datos [u8]> {
        let bits = usize::from(self.u16()?);
        self.tomar(bits.div_ceil(8))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUMAS: &[u8] = include_bytes!("../recursos/ytdlp-2026.12.12-SHA2-256SUMS");
    const FIRMA: &[u8] = include_bytes!("../recursos/ytdlp-2026.12.12-SHA2-256SUMS.sig");

    #[test]
    fn acepta_la_firma_real_de_una_version_publicada() {
        verificar_ytdlp(SUMAS, FIRMA).expect("firma auténtica");
    }

    #[test]
    fn un_byte_cambiado_en_las_huellas_invalida_la_firma() {
        let mut sumas = SUMAS.to_vec();
        sumas[0] ^= 1;
        assert!(verificar_ytdlp(&sumas, FIRMA).is_err());
    }

    #[test]
    fn ningun_byte_de_la_parte_firmada_se_puede_cambiar() {
        // Paquete: 3 de cabecera, 6 fijos, 29 firmados, 2 de largo, 10 sin firmar, 2 de control, 2
        // de largo y 512 de RSA. Ni lo firmado ni el valor admiten cambios.
        for posicion in (3..38).chain(54..FIRMA.len()) {
            let mut firma = FIRMA.to_vec();
            firma[posicion] ^= 1;
            assert!(verificar_ytdlp(SUMAS, &firma).is_err(), "byte {posicion}");
        }
    }

    #[test]
    fn otra_clave_o_una_firma_cortada_se_rechazan() {
        assert!(verificar(SUMAS, FIRMA, CLAVE_YTDLP, &"0".repeat(40)).is_err());
        let mut clave = CLAVE_YTDLP.to_vec();
        clave[100] ^= 1;
        assert!(verificar(SUMAS, FIRMA, &clave, HUELLA_YTDLP).is_err());
        for largo in 0..FIRMA.len() {
            assert!(
                verificar_ytdlp(SUMAS, &FIRMA[..largo]).is_err(),
                "corte en {largo}"
            );
        }
    }
}
