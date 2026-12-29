//! El certificado de un servidor de casa. Muchos se lo hacen solos, y macOS no se fía: nadie responde por ellos.
//!
//! La persona puede decir que es el suyo. Entonces se guarda su huella, para ese servidor y ese puerto, y desde ahí vale
//! ese certificado y ninguno más: ni otro de los que hace cualquiera, ni uno por el que responda macOS. Solo se usa aquí.
//!
//! Hay una cosa por encima de lo que diga: si quien hizo el certificado lo ha anulado, no vale. Se anula cuando alguien ha
//! podido llevarse la clave, y entonces la huella no distingue al servidor de quien se hace pasar por él. A los que se
//! hace uno en casa no les afecta: no los anula nadie. Se sabe si el servidor trae el aviso o si macOS ya lo tiene.
//!
//! Las webs van por otros caminos, que no saben nada de esto. Un FTP que cifra, sí: en `directa/ftp.rs`.

use std::sync::{Arc, Mutex, PoisonError};

use rustls_platform_verifier::Verifier;
use tokio_rustls::rustls::client::danger::{
    HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier,
};
use tokio_rustls::rustls::crypto::{
    CryptoProvider, aws_lc_rs, verify_tls12_signature, verify_tls13_signature,
};
use tokio_rustls::rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use tokio_rustls::rustls::{
    CertificateError, ClientConfig, DigitallySignedStruct, Error, SignatureScheme,
};

/// `errSecCertificateExpired`. Este no llega con su nombre, sino escrito.
const CADUCADO: &str = "-67818";

/// Uno que no ha valido, para que la persona diga si es el suyo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Certificado {
    /// De qué servidor es, con su puerto: «nas.local:8920».
    pub donde: String,
    /// La huella SHA-256 del certificado, en minúsculas y seguida.
    pub huella: String,
    pub pega: Pega,
}

/// Por qué no vale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pega {
    /// Nadie en quien confíe macOS responde por él.
    Desconocido,
    Caducado,
    /// Está hecho para otra dirección.
    OtroNombre,
    /// No es el que la persona dijo que era el suyo.
    HaCambiado,
}

impl Certificado {
    /// Entera y en grupos, para compararla a ojo con la que enseña el servidor.
    #[must_use]
    pub fn a_la_vista(&self) -> String {
        let letras: Vec<char> = self.huella.to_ascii_uppercase().chars().collect();
        let grupos: Vec<String> = letras.chunks(4).map(|g| g.iter().collect()).collect();
        grupos.join(" ")
    }
}

/// El último que no ha valido.
#[derive(Clone, Debug, Default)]
pub(crate) struct Visto(Arc<Mutex<Option<NoVale>>>);

#[derive(Clone, Debug)]
pub(crate) enum NoVale {
    /// La persona puede decir que es el suyo.
    Preguntar(Certificado),
    /// Quien lo hizo lo ha anulado: a eso no se le puede decir que sí.
    Anulado,
}

impl Visto {
    pub(crate) fn el_que_no_vale(&self) -> Option<NoVale> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn apuntar(&self, cual: Option<NoVale>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = cual;
    }
}

/// Mira el certificado: el de la huella guardada, si la hay, o el que dé por bueno macOS.
#[derive(Debug)]
struct Portero {
    donde: String,
    fiado: Option<String>,
    macos: Verifier,
    cripto: Arc<CryptoProvider>,
    visto: Visto,
}

impl Portero {
    fn rechazar(&self, huella: String, pega: Pega, e: Error) -> Error {
        self.visto.apuntar(Some(NoVale::Preguntar(Certificado {
            donde: self.donde.clone(),
            huella,
            pega,
        })));
        e
    }
}

/// Lo que se le puede preguntar a la persona. Uno anulado por quien lo hizo o que no se entiende no es de esos.
fn pega(e: &Error) -> Option<Pega> {
    let Error::InvalidCertificate(que) = e else {
        return None;
    };
    match que {
        CertificateError::Revoked
        | CertificateError::BadEncoding
        | CertificateError::BadSignature => None,
        CertificateError::Expired | CertificateError::ExpiredContext { .. } => Some(Pega::Caducado),
        CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. } => {
            Some(Pega::OtroNombre)
        }
        otro if format!("{otro:?}").contains(CADUCADO) => Some(Pega::Caducado),
        _ => Some(Pega::Desconocido),
    }
}

impl ServerCertVerifier for Portero {
    fn verify_server_cert(
        &self,
        suyo: &CertificateDer<'_>,
        los_que_lo_firman: &[CertificateDer<'_>],
        nombre: &ServerName<'_>,
        ocsp: &[u8],
        ahora: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        let huella = crate::hash::sha256_bytes(suyo);
        self.visto.apuntar(None);
        if self.fiado.as_ref().is_some_and(|f| *f != huella) {
            let no = CertificateError::ApplicationVerificationFailure.into();
            return Err(self.rechazar(huella, Pega::HaCambiado, no));
        }
        let dice = self
            .macos
            .verify_server_cert(suyo, los_que_lo_firman, nombre, ocsp, ahora);
        // macOS lo dice antes que ninguna otra pega, también de uno que no conoce.
        if let Err(e @ Error::InvalidCertificate(CertificateError::Revoked)) = dice {
            self.visto.apuntar(Some(NoVale::Anulado));
            return Err(e);
        }
        if self.fiado.is_some() {
            return Ok(ServerCertVerified::assertion());
        }
        dice.map_err(|e| match pega(&e) {
            Some(pega) => self.rechazar(huella, pega, e),
            None => e,
        })
    }

    // Con la huella no basta: el certificado lo ve cualquiera que llame. Tiene que demostrar que la clave es suya.
    fn verify_tls12_signature(
        &self,
        mensaje: &[u8],
        suyo: &CertificateDer<'_>,
        firma: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        let como = &self.cripto.signature_verification_algorithms;
        verify_tls12_signature(mensaje, suyo, firma, como)
    }

    fn verify_tls13_signature(
        &self,
        mensaje: &[u8],
        suyo: &CertificateDer<'_>,
        firma: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        let como = &self.cripto.signature_verification_algorithms;
        verify_tls13_signature(mensaje, suyo, firma, como)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.cripto
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// El cifrado para hablar con ese servidor, y dónde queda apuntado el certificado que no valga.
pub(crate) fn cifrado(donde: String, fiado: Option<&str>) -> Result<(ClientConfig, Visto), Error> {
    let cripto = Arc::new(aws_lc_rs::default_provider());
    let visto = Visto::default();
    let portero = Portero {
        donde,
        fiado: fiado.map(str::to_owned),
        macos: Verifier::new(cripto.clone())?,
        cripto: cripto.clone(),
        visto: visto.clone(),
    };
    let mut config = ClientConfig::builder_with_provider(cripto)
        .with_safe_default_protocol_versions()?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(portero))
        .with_no_client_auth();
    // Lo que ofrece reqwest cuando lo prepara él.
    config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    Ok((config, visto))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use base64::Engine as _;
    use base64::prelude::BASE64_STANDARD;

    use super::*;

    // De las pruebas de rustls-platform-verifier (MIT o Apache-2.0): uno para 127.0.0.1, quien lo firma y el aviso de que
    // está anulado.
    const SUYO: &str = "MIIBjTCCAROgAwIBAgIBAjAKBggqhkjOPQQDAzAVMRMwEQYDVQQKEwpyb290MS1pbnQxMB4XDTI2MDkwODExNDQwMFoXDTI4MDkw\
        ODExNDQwMFowADB2MBAGByqGSM49AgEGBSuBBAAiA2IABLMF6Ea1zmPAMyd+JBmZ0LZeit4o+t+z0CK6EoKbjkFUF+QFD4L4d+uq\
        vAyCikM9V5CTFBnKBToTQva/+MR9XMtf8iqdG9AOj5gIjD/Lm7wQdBmQdV+jTbi2VZct4ynuEaNMMEowEwYDVR0lBAwwCgYIKwYB\
        BQUHAwEwHwYDVR0jBBgwFoAUDCo7KrUzP9RX9XrHj598ak03xjMwEgYDVR0RAQH/BAgwBocEfwAAATAKBggqhkjOPQQDAwNoADBl\
        AjEA83+Z5jrplwuHlXNtPglELgB+4A2nV8HoPGTTb6yh8p8uGyDD9to6ZXM0lk9Ikg7gAjBpqpUCg+x2axdZ3AfguRXl8OnKp6MQ\
        5UHv1RRMd1fp5SuZwoRPOEGkNXeeEUyKT5Y=";
    const QUIEN: &str = "MIIBtTCCATqgAwIBAgIBAjAKBggqhkjOPQQDAzAQMQ4wDAYDVQQKEwVyb290MTAeFw0yNjA5MDgxMTQ0MDBaFw0yNzA5MDkxMTQ0\
        MDBaMBUxEzARBgNVBAoTCnJvb3QxLWludDEwdjAQBgcqhkjOPQIBBgUrgQQAIgNiAAQb3K+SBcqOFK+LUeXsViH2aWYl8VGKofVj\
        JV6a2092QAc3fkfI3KxHoJ3bAhb3+1sVBRa2aQ9wuZxNhK7G0yYcY5rjSyeOciFdyBcAOsf/b4Nni+UrVmO5F8KBeX0OQI2jYzBh\
        MA4GA1UdDwEB/wQEAwICBDAPBgNVHRMBAf8EBTADAQH/MB0GA1UdDgQWBBQMKjsqtTM/1Ff1esePn3xqTTfGMzAfBgNVHSMEGDAW\
        gBRngsnvI0VjhDlC5ERw0KOPRWR+XzAKBggqhkjOPQQDAwNpADBmAjEA6Nk9/Rq33KBTofLfoEE6+u+1d7EJHvd0EJ3CWrpnYBYW\
        NxLWubagDRnYHUp1s0cGAjEA2tK0IJguBcWNWfyWEJoGPw8mODxSveRIYzd9iC1FdVSaimjqBKoEoA4Tiy96LVK7";
    const AVISO: &str = "MIIBOAoBAKCCATEwggEtBgkrBgEFBQcwAQEEggEeMIIBGjCBoaEXMBUxEzARBgNVBAoTCnJvb3QxLWludDEYDzIwMjYwOTA5MTE0\
        NDAwWjB1MHMwOjAJBgUrDgMCGgUABBSYVl0QO2UG5KSoT/898NmVkX7cnQQUDCo7KrUzP9RX9XrHj598ak03xjMCAQKhERgPMjAy\
        NjA5MDgxMTQ0MDBaGA8yMDI2MDkwODExNDQwMFqgERgPMjAyNzA5MDgxMTQ0MDBaMAoGCCqGSM49BAMDA2gAMGUCMCrGNST8a/sj\
        iUpWniArpwe4u7bYReGFkY+xj2NnAbfyZzNqENMXrO+kQgbxnf10BAIxAPCjsaQ7PY6itTVcKJN4NHENbeYvacVY6RuPqzDVfgqq\
        oZjaKs1HdFqlU0m54EVJNg==";
    /// El 9 de septiembre de 2026, dentro de lo que vale el aviso.
    const ENTONCES: Duration = Duration::from_secs(1_788_954_730);

    /// Con uno anulado no se puede seguir como si nada: ni dar por contado lo visto que no ha salido de aquí, ni dejar lo
    /// suyo a la vista. Un tropiezo con una cosa suelta, sí.
    #[test]
    fn un_certificado_anulado_es_cosa_de_todo_el_servidor() {
        use crate::servidores::Fallo;
        assert!(Fallo::Anulado.es_de_todo());
        assert!(!Fallo::Otro("no lo quiere".to_owned()).es_de_todo());
    }

    /// Decir que es el suyo vale para uno que macOS no conoce, y no para uno anulado.
    #[test]
    fn uno_anulado_no_vale_aunque_la_persona_dijera_que_es_el_suyo() {
        let de = |texto: &str| BASE64_STANDARD.decode(texto).expect("base64");
        let (suyo, quien, aviso) = (de(SUYO), de(QUIEN), de(AVISO));
        let (suyo, quien) = (CertificateDer::from(suyo), CertificateDer::from(quien));
        let huella = crate::hash::sha256_bytes(&suyo);
        let cripto = Arc::new(aws_lc_rs::default_provider());
        let mira = |fiado: Option<&str>, aviso: &[u8]| {
            let visto = Visto::default();
            let portero = Portero {
                donde: "127.0.0.1:8920".to_owned(),
                fiado: fiado.map(str::to_owned),
                macos: Verifier::new(cripto.clone()).expect("macOS"),
                cripto: cripto.clone(),
                visto: visto.clone(),
            };
            let nombre = ServerName::try_from("127.0.0.1").expect("dirección");
            let ahora = UnixTime::since_unix_epoch(ENTONCES);
            let quienes = std::slice::from_ref(&quien);
            let vale = portero.verify_server_cert(&suyo, quienes, &nombre, aviso, ahora);
            (vale.is_ok(), visto.el_que_no_vale())
        };
        assert!(matches!(mira(Some(&huella), &[]), (true, None)));
        for fiado in [Some(&*huella), None] {
            let fin = mira(fiado, &aviso);
            assert!(
                matches!(fin, (false, Some(NoVale::Anulado))),
                "{fiado:?}: {fin:?}"
            );
        }
        let fin = mira(None, &[]);
        assert!(
            matches!(fin, (false, Some(NoVale::Preguntar(_)))),
            "{fin:?}"
        );
    }
}
