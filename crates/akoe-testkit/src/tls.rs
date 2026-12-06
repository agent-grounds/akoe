//! A test certificate authority for the scripted peers: every peer speaks TLS
//! with a certificate this CA signed, and a test hands the client the CA's root
//! as its only trust anchor, so the client verifies the server's certificate
//! exactly as it would a real one (§FS-privacy.1, §AR-networks.4).
//!
//! A second, unrelated CA gives a certificate that does not verify, for the
//! tests that prove a client refuses before it sends any credential.

use std::sync::Arc;

use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    KeyUsagePurpose,
};
use rustls::ServerConfig;
use rustls_pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};

/// The names every peer certificate is issued for: the loopback address the
/// peers listen on, and `localhost`.
pub const PEER_NAMES: [&str; 2] = ["127.0.0.1", "localhost"];

/// A certificate authority made up for one test run.
pub struct TestCa {
    root: CertificateDer<'static>,
    root_pem: String,
    issuer: Issuer<'static, KeyPair>,
}

impl std::fmt::Debug for TestCa {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TestCa").finish_non_exhaustive()
    }
}

impl TestCa {
    /// A new CA with a fresh key.
    pub fn new() -> Self {
        let mut params =
            CertificateParams::new(Vec::<String>::new()).expect("an empty name list is valid");
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params
            .distinguished_name
            .push(DnType::CommonName, "Akoe Test CA");
        params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
        let key = KeyPair::generate().expect("ring generates a key");
        let cert = params.self_signed(&key).expect("the CA signs itself");
        Self {
            root: cert.der().clone(),
            root_pem: cert.pem(),
            issuer: Issuer::new(params, key),
        }
    }

    /// The CA's certificate in DER: the one root a test client trusts.
    pub fn root_der(&self) -> Vec<u8> {
        self.root.as_ref().to_vec()
    }

    /// The CA's certificate in PEM, as a mail account's `ca_file` holds it
    /// for a test server whose certificate is still verified (§FS-privacy.1).
    pub fn root_pem(&self) -> &str {
        &self.root_pem
    }

    /// A server configuration with a leaf certificate for [`PEER_NAMES`],
    /// signed by this CA.
    pub fn server_config(&self) -> Arc<ServerConfig> {
        let names: Vec<String> = PEER_NAMES.iter().map(|n| (*n).to_owned()).collect();
        let mut params = CertificateParams::new(names).expect("the peer names are valid");
        params
            .distinguished_name
            .push(DnType::CommonName, "akoe-testkit peer");
        params.use_authority_key_identifier_extension = true;
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        let key = KeyPair::generate().expect("ring generates a key");
        let leaf = params
            .signed_by(&key, &self.issuer)
            .expect("the CA signs the leaf");
        let chain = vec![leaf.der().clone(), self.root.clone()];
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der()));
        // The provider comes from rustls's features: ring alone (no aws-lc).
        let config = ServerConfig::builder()
            .with_no_client_auth()
            .with_single_cert(chain, key)
            .expect("the leaf matches its key");
        Arc::new(config)
    }
}

impl Default for TestCa {
    fn default() -> Self {
        Self::new()
    }
}
