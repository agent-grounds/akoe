//! TLS for every mail connection, IMAP and SMTP: the server's certificate is
//! verified against the trusted roots and its name, and a server that fails
//! is refused before any credential is sent (§FS-privacy.1, §AR-networks.4).

use std::sync::Arc;
use std::time::Duration;

use lettre::transport::smtp::client::{Certificate, CertificateStore, TlsParameters};
use rustls::{ClientConfig, RootCertStore};
use rustls_pki_types::{CertificateDer, ServerName};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;

use crate::settings::Trust;

/// Why a secure connection could not be made.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum TlsError {
    /// The roots could not be loaded.
    #[error("the trusted roots are unusable")]
    Roots,
    /// The host is no valid server name.
    #[error("the server name is invalid")]
    Name,
    /// TCP did not connect, or the handshake did not finish in time.
    #[error("the connection did not finish")]
    Connect,
    /// The handshake failed: the certificate does not verify, or the server
    /// speaks no TLS.
    #[error("the server's certificate did not verify")]
    Handshake,
}

/// The Mozilla roots, where `trust` includes them, and the roots it names.
fn parts(trust: &Trust) -> (bool, &[Vec<u8>]) {
    match trust {
        Trust::WebPki => (true, &[]),
        Trust::Roots(ders) => (false, ders),
        Trust::Added(ders) => (true, ders),
    }
}

/// The roots `trust` names: a `ca_file`'s are added to the Mozilla roots,
/// never put in their place (§FS-privacy.1.1).
fn roots(trust: &Trust) -> Result<RootCertStore, TlsError> {
    let mut roots = RootCertStore::empty();
    let (webpki, ders) = parts(trust);
    if webpki {
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    }
    for der in ders {
        roots
            .add(CertificateDer::from(der.clone()))
            .map_err(|_| TlsError::Roots)?;
    }
    Ok(roots)
}

/// A rustls client configuration that trusts `trust` alone.
pub(crate) fn client_config(trust: &Trust) -> Result<Arc<ClientConfig>, TlsError> {
    let roots = roots(trust)?;
    // The provider comes from rustls's features: ring alone (no aws-lc).
    let config = ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(config))
}

/// Connects TCP to `host:port` within `timeout`, with Nagle's algorithm
/// off: a command goes out in several small TLS records, and holding the
/// last for the server's delayed acknowledgement cost every IMAP round trip
/// about 40 ms, most of a refresh's time (§FS-record.1.1).
pub(crate) async fn tcp(host: &str, port: u16, timeout: Duration) -> Result<TcpStream, TlsError> {
    match tokio::time::timeout(timeout, TcpStream::connect((host, port))).await {
        Ok(Ok(s)) => {
            // An option the kernel refuses only costs time, never a step.
            let _ = s.set_nodelay(true);
            Ok(s)
        }
        _ => Err(TlsError::Connect),
    }
}

/// Runs the TLS handshake over `tcp`, verifying the certificate names `host`.
pub(crate) async fn handshake(
    trust: &Trust,
    host: &str,
    tcp: TcpStream,
    timeout: Duration,
) -> Result<TlsStream<TcpStream>, TlsError> {
    let config = client_config(trust)?;
    let name = ServerName::try_from(host.to_owned()).map_err(|_| TlsError::Name)?;
    match tokio::time::timeout(timeout, TlsConnector::from(config).connect(name, tcp)).await {
        Ok(Ok(s)) => Ok(s),
        Ok(Err(_)) => Err(TlsError::Handshake),
        Err(_) => Err(TlsError::Connect),
    }
}

/// lettre's TLS parameters for the SMTP server `host`, trusting `trust` alone.
pub(crate) fn smtp_parameters(trust: &Trust, host: &str) -> Result<TlsParameters, TlsError> {
    let (webpki, ders) = parts(trust);
    let mut b = TlsParameters::builder(host.to_owned()).certificate_store(if webpki {
        CertificateStore::WebpkiRoots
    } else {
        CertificateStore::None
    });
    for der in ders {
        let cert = Certificate::from_der(der.clone()).map_err(|_| TlsError::Roots)?;
        b = b.add_root_certificate(cert);
    }
    b.build_rustls().map_err(|_| TlsError::Roots)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ca_file_adds_its_roots_to_the_mozilla_ones() {
        // §FS-privacy.1.1: a private server's CA is added, and a public server still verifies.
        let ca = akoe_testkit::TestCa::new().root_der();
        let mozilla = webpki_roots::TLS_SERVER_ROOTS.len();
        assert_eq!(roots(&Trust::WebPki).unwrap().len(), mozilla);
        assert_eq!(
            roots(&Trust::Added(vec![ca.clone()])).unwrap().len(),
            mozilla + 1
        );
        assert_eq!(roots(&Trust::Roots(vec![ca])).unwrap().len(), 1);
        assert!(smtp_parameters(&Trust::Added(vec![]), "smtp.example.org").is_ok());
    }

    #[tokio::test]
    async fn a_mail_connection_does_not_wait_to_coalesce_small_writes() {
        // §AR-networks.4: one round trip per IMAP command, not one per delayed acknowledgement.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let s = tcp("127.0.0.1", port, Duration::from_secs(5))
            .await
            .unwrap();
        assert!(s.nodelay().unwrap());
    }
}
