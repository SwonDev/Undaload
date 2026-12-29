//! Quién es este Mac para los demás aparatos, y cómo se reconoce a cada uno: por la huella de su certificado.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};

use crate::Fallo;

/// Los días que vale el certificado de la página. Los navegadores no quieren los que duran más de un año y pico.
pub const DURA_PAGINA: i64 = 390;

/// La huella de un certificado: SHA-256 de sus bytes. Es lo único que otro aparato no puede copiar.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Huella([u8; 32]);

impl Huella {
    pub(crate) fn de(certificado: &CertificateDer<'_>) -> Self {
        Self(Sha256::digest(certificado.as_ref()).into())
    }

    /// Como la escribe LocalSend: 64 cifras en mayúsculas. Al leerla se admiten también minúsculas.
    #[must_use]
    pub fn leer(texto: &str) -> Option<Self> {
        if texto.len() != 64 || !texto.is_ascii() {
            return None;
        }
        let mut huella = [0; 32];
        for (i, byte) in huella.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&texto[i * 2..i * 2 + 2], 16).ok()?;
        }
        Some(Self(huella))
    }

    /// El principio, en grupos, para compararla a ojo con la que enseña el otro.
    #[must_use]
    pub fn a_la_vista(&self) -> String {
        let grupos: Vec<String> = self.0[..16]
            .chunks(2)
            .map(|p| format!("{:02X}{:02X}", p[0], p[1]))
            .collect();
        grupos.join(" ")
    }

    /// Para lo que no tiene certificado, como un navegador: con qué distinguirlo de los demás.
    pub(crate) fn de_texto(texto: &str) -> Self {
        Self(Sha256::digest(texto).into())
    }

    pub(crate) fn bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl std::fmt::Display for Huella {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.iter().try_for_each(|b| write!(f, "{b:02X}"))
    }
}

impl std::fmt::Debug for Huella {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Huella({:02X}{:02X}…)", self.0[0], self.0[1])
    }
}

/// El certificado de este Mac y su clave. La clave no se enseña ni al depurar.
#[derive(Clone)]
pub struct Identidad {
    certificado: CertificateDer<'static>,
    clave: Vec<u8>,
    huella: Huella,
    desde: i64,
}

impl std::fmt::Debug for Identidad {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Identidad").field(&self.huella).finish()
    }
}

#[derive(Serialize, Deserialize)]
struct Guardada {
    certificado: String,
    clave: String,
    /// Segundos Unix en que se hizo.
    #[serde(default)]
    desde: i64,
}

impl Identidad {
    /// Una nueva. RSA de 2.048 bits porque es lo que lleva LocalSend en todas partes: sus versiones viejas no
    /// se han probado con otra cosa.
    ///
    /// # Errors
    /// Si el sistema no da azar o no se puede firmar.
    pub fn nueva() -> Result<Self, Fallo> {
        let clave =
            rcgen::KeyPair::generate_rsa_for(&rcgen::PKCS_RSA_SHA256, rcgen::RsaKeySize::_2048)
                .map_err(no_se_hizo)?;
        Self::firmada(&clave, rcgen::CertificateParams::default())
    }

    /// La de la página del móvil, a nombre de las direcciones de este Mac. Los navegadores piden un
    /// certificado que no dure de más.
    ///
    /// # Errors
    /// Como [`nueva`](Self::nueva).
    pub fn de_la_pagina(direcciones: &[std::net::Ipv4Addr]) -> Result<Self, Fallo> {
        const DURA: time::Duration = time::Duration::days(DURA_PAGINA);
        let clave =
            rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).map_err(no_se_hizo)?;
        let mut datos = rcgen::CertificateParams::default();
        datos.subject_alt_names = direcciones
            .iter()
            .map(|ip| rcgen::SanType::IpAddress((*ip).into()))
            .collect();
        datos.not_before = time::OffsetDateTime::now_utc() - time::Duration::days(1);
        datos.not_after = datos.not_before + DURA;
        datos.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
        Self::firmada(&clave, datos)
    }

    fn firmada(clave: &rcgen::KeyPair, mut datos: rcgen::CertificateParams) -> Result<Self, Fallo> {
        // Sin el nombre del Mac ni el de la persona: el certificado lo ve cualquiera que llame.
        datos.distinguished_name = rcgen::DistinguishedName::new();
        datos
            .distinguished_name
            .push(rcgen::DnType::CommonName, "Undaload");
        let certificado = datos.self_signed(clave).map_err(no_se_hizo)?;
        Ok(Self::de_partes(
            certificado.der().clone(),
            clave.serialize_der(),
            time::OffsetDateTime::now_utc().unix_timestamp(),
        ))
    }

    fn de_partes(certificado: CertificateDer<'static>, clave: Vec<u8>, desde: i64) -> Self {
        let huella = Huella::de(&certificado);
        Self {
            certificado,
            clave,
            huella,
            desde,
        }
    }

    /// La que enseña a los demás.
    #[must_use]
    pub fn huella(&self) -> Huella {
        self.huella
    }

    /// Días desde que se hizo. El certificado de la página caduca y hay que cambiarlo antes.
    #[must_use]
    pub fn dias(&self) -> i64 {
        (time::OffsetDateTime::now_utc().unix_timestamp() - self.desde) / 86_400
    }

    /// Para el Llavero.
    #[must_use]
    pub fn para_guardar(&self) -> String {
        let guardada = Guardada {
            certificado: STANDARD.encode(&self.certificado),
            clave: STANDARD.encode(&self.clave),
            desde: self.desde,
        };
        serde_json::to_string(&guardada).unwrap_or_default()
    }

    /// La que salió del Llavero.
    #[must_use]
    pub fn leer(guardada: &str) -> Option<Self> {
        let g: Guardada = serde_json::from_str(guardada).ok()?;
        let certificado = STANDARD.decode(g.certificado).ok()?;
        let clave = STANDARD.decode(g.clave).ok()?;
        Some(Self::de_partes(
            CertificateDer::from(certificado),
            clave,
            g.desde,
        ))
    }

    pub(crate) fn certificado(&self) -> CertificateDer<'static> {
        self.certificado.clone()
    }

    pub(crate) fn clave(&self) -> PrivateKeyDer<'static> {
        PrivatePkcs8KeyDer::from(self.clave.clone()).into()
    }
}

fn no_se_hizo(e: rcgen::Error) -> Fallo {
    Fallo::por_dentro("no se pudo hacer el certificado de este Mac", e)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_guarda_y_se_lee_igual_y_no_se_ensena_la_clave() {
        let una = Identidad::nueva().unwrap();
        let otra = Identidad::leer(&una.para_guardar()).unwrap();
        assert_eq!(una.huella(), otra.huella());
        assert_eq!(una.clave, otra.clave);
        assert!(!format!("{una:?}").contains(&STANDARD.encode(&una.clave)[..12]));
        assert!(Identidad::leer("{}").is_none());
    }

    #[test]
    fn la_huella_se_escribe_como_la_de_localsend() {
        let h = Identidad::nueva().unwrap().huella();
        let texto = h.to_string();
        assert_eq!(texto.len(), 64);
        assert_eq!(texto, texto.to_uppercase());
        assert_eq!(Huella::leer(&texto.to_lowercase()), Some(h));
        assert_eq!(h.a_la_vista().replace(' ', ""), texto[..32]);
        for mala in ["", "zz", &texto[1..], &format!("{}ñ", &texto[2..])] {
            assert_eq!(Huella::leer(mala), None, "{mala}");
        }
    }
}
