//! El cifrado con los demás aparatos. Ninguna autoridad responde por sus certificados: se comprueba que quien
//! habla tiene la clave del suyo, y de quién es se decide por la huella.

use std::sync::Arc;

use tokio_rustls::rustls::client::danger::{
    HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier,
};
use tokio_rustls::rustls::crypto::{
    CryptoProvider, aws_lc_rs, verify_tls12_signature, verify_tls13_signature,
};
use tokio_rustls::rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use tokio_rustls::rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use tokio_rustls::rustls::{
    CertificateError, ClientConfig, DigitallySignedStruct, DistinguishedName, Error, ServerConfig,
    SignatureScheme,
};
use tokio_rustls::{TlsAcceptor, TlsConnector};

use crate::{Fallo, Huella, Identidad};

/// Comprueba el certificado del otro. Con una huella, tiene que ser esa: si no, no se le dice ni qué se le iba
/// a mandar.
#[derive(Debug)]
struct PorSuHuella {
    esperada: Option<Huella>,
    cripto: Arc<CryptoProvider>,
}

impl PorSuHuella {
    fn vale(&self, suyo: &CertificateDer<'_>) -> Result<(), Error> {
        match self.esperada {
            Some(esperada) if Huella::de(suyo) != esperada => {
                Err(CertificateError::ApplicationVerificationFailure.into())
            }
            _ => Ok(()),
        }
    }
}

macro_rules! firmas {
    () => {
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
    };
}

impl ServerCertVerifier for PorSuHuella {
    fn verify_server_cert(
        &self,
        suyo: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        self.vale(suyo).map(|()| ServerCertVerified::assertion())
    }

    firmas!();
}

impl ClientCertVerifier for PorSuHuella {
    fn client_auth_mandatory(&self) -> bool {
        true
    }

    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        suyo: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: UnixTime,
    ) -> Result<ClientCertVerified, Error> {
        self.vale(suyo).map(|()| ClientCertVerified::assertion())
    }

    firmas!();
}

fn cripto() -> Arc<CryptoProvider> {
    Arc::new(aws_lc_rs::default_provider())
}

fn no_vale(e: Error) -> Fallo {
    Fallo::por_dentro("no se pudo preparar el cifrado", e)
}

/// Para recibir a otros aparatos: también ellos tienen que presentarse.
pub(crate) fn para_aparatos(yo: &Identidad) -> Result<TlsAcceptor, Fallo> {
    let cripto = cripto();
    let quien = Arc::new(PorSuHuella {
        esperada: None,
        cripto: Arc::clone(&cripto),
    });
    let config = ServerConfig::builder_with_provider(cripto)
        .with_safe_default_protocol_versions()
        .map_err(no_vale)?
        .with_client_cert_verifier(quien)
        .with_single_cert(vec![yo.certificado()], yo.clave())
        .map_err(no_vale)?;
    Ok(TlsAcceptor::from(Arc::new(config)))
}

/// Para la página: a un navegador no se le pide certificado.
pub(crate) fn para_navegadores(yo: &Identidad) -> Result<TlsAcceptor, Fallo> {
    let mut config = ServerConfig::builder_with_provider(cripto())
        .with_safe_default_protocol_versions()
        .map_err(no_vale)?
        .with_no_client_auth()
        .with_single_cert(vec![yo.certificado()], yo.clave())
        .map_err(no_vale)?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(TlsAcceptor::from(Arc::new(config)))
}

/// Para llamar a otro. Sin huella solo se usa para saber quién es: nunca para mandar nada.
pub(crate) fn para_llamar(yo: &Identidad, esperada: Option<Huella>) -> Result<TlsConnector, Fallo> {
    let cripto = cripto();
    let quien = Arc::new(PorSuHuella {
        esperada,
        cripto: Arc::clone(&cripto),
    });
    let mut config = ClientConfig::builder_with_provider(cripto)
        .with_safe_default_protocol_versions()
        .map_err(no_vale)?
        .dangerous()
        .with_custom_certificate_verifier(quien)
        .with_client_auth_cert(vec![yo.certificado()], yo.clave())
        .map_err(no_vale)?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(TlsConnector::from(Arc::new(config)))
}
