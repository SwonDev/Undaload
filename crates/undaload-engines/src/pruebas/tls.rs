//! Un servidor HTTPS de este Mac con un certificado que se ha hecho él: nadie que no lo sepa de antes tiene por qué fiarse.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio_rustls::TlsAcceptor;
use tokio_rustls::rustls::pki_types::pem::PemObject as _;
use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio_rustls::rustls::{ServerConfig, crypto::aws_lc_rs};

/// Uno nuevo a nombre de `nombres`, escritos como los quiere `openssl`: con qué se sirve y él mismo. La clave se hace en
/// `carpeta` y no se queda en ella.
pub(crate) fn certificado(
    carpeta: &Path,
    nombres: &str,
) -> (ServerConfig, CertificateDer<'static>) {
    let (clave, cert) = (carpeta.join("c.pem"), carpeta.join("d.pem"));
    let como = carpeta.join("como.cnf");
    // Con extensiones, para que salga en la versión 3: las de antes no las admite ni quien lo sirve.
    std::fs::write(
        &como,
        format!(
            "[req]\ndistinguished_name=n\nx509_extensions=v\n[n]\n[v]\nsubjectAltName={nombres}\n"
        ),
    )
    .expect("configuración");
    let hecho = std::process::Command::new("/usr/bin/openssl")
        .args(["req", "-x509", "-newkey", "rsa:2048", "-nodes"])
        .args(["-days", "2", "-config"])
        .arg(&como)
        .args(["-subj", "/CN=127.0.0.1", "-keyout"])
        .arg(&clave)
        .arg("-out")
        .arg(&cert)
        .output()
        .expect("openssl");
    assert!(hecho.status.success(), "{hecho:?}");
    let suyo = CertificateDer::from_pem_file(&cert).expect("certificado");
    let suya = PrivateKeyDer::from_pem_file(&clave).expect("clave");
    for archivo in [clave, cert, como] {
        std::fs::remove_file(archivo).expect("recoger");
    }
    let config = ServerConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .expect("versiones")
        .with_no_client_auth()
        .with_single_cert(vec![suyo.clone()], suya)
        .expect("servidor");
    (config, suyo)
}

/// Su puerto, cuántas veces le han llamado y cuántas, después de saludar, le han pedido algo. La clave se hace en `carpeta`.
pub(crate) async fn de_mentira(carpeta: &Path) -> (u16, Arc<AtomicUsize>, Arc<AtomicUsize>) {
    let (config, _) = certificado(carpeta, "IP:127.0.0.1");
    let puerta = TlsAcceptor::from(Arc::new(config));
    let escucha = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("puerto");
    let puerto = escucha.local_addr().expect("dirección").port();
    let (llamadas, pedidos) = <(Arc<AtomicUsize>, Arc<AtomicUsize>)>::default();
    let suyos = (llamadas.clone(), pedidos.clone());
    tokio::spawn(async move {
        while let Ok((toma, _)) = escucha.accept().await {
            suyos.0.fetch_add(1, Ordering::SeqCst);
            let Ok(mut toma) = puerta.accept(toma).await else {
                continue;
            };
            if toma.read(&mut [0; 4096]).await.is_ok_and(|n| n > 0) {
                suyos.1.fetch_add(1, Ordering::SeqCst);
                let dice = b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nfalso";
                let _ = toma.write_all(dice).await;
            }
        }
    });
    (puerto, llamadas, pedidos)
}
