use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rustls::client::WebPkiServerVerifier;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{CertificateError, DigitallySignedStruct, Error, RootCertStore, SignatureScheme};
use sha2::{Digest, Sha256};

use crate::outcome::Trust;
use crate::settings::Root;

pub(crate) fn digest(der: &[u8]) -> String {
    let hex: String = Sha256::digest(der)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("sha256:{hex}")
}

pub(crate) fn is_sound(root: &Root) -> bool {
    let hex = root.digest.strip_prefix("sha256:").unwrap_or_default();
    let is_hex = |b: u8| matches!(b, b'0'..=b'9' | b'a'..=b'f');
    let is_own = |der: &Vec<u8>| digest(der) == root.digest;
    hex.len() == 64 && hex.bytes().all(is_hex) && root.certificate.as_ref().is_none_or(is_own)
}

#[derive(Debug, Default)]
pub(crate) struct Judged {
    pub(crate) trust: Option<Trust>,
    pub(crate) refusal: Option<&'static str>,
    pub(crate) offered: Option<String>,
}

#[derive(Debug)]
pub(crate) struct Judge {
    pub(crate) provider: Arc<CryptoProvider>,
    pub(crate) public: Arc<RootCertStore>,
    pub(crate) named: Vec<Root>,
    pub(crate) judged: Mutex<Judged>,
}

impl Judge {
    pub(crate) fn judged(&self) -> MutexGuard<'_, Judged> {
        self.judged.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn store(&self, chain: &[&CertificateDer<'_>]) -> RootCertStore {
        let mut store = RootCertStore::empty();
        for root in &self.named {
            let kept = root.certificate.clone().map(CertificateDer::from);
            let offered = chain.iter().find(|der| digest(der) == root.digest);
            if let Some(der) = kept.or_else(|| offered.map(|der| (*der).clone().into_owned())) {
                let _ = store.add(der);
            }
        }
        store
    }
}

fn is_unknown(error: &Error) -> bool {
    use CertificateError::{BadSignature, UnknownIssuer};
    matches!(
        error,
        Error::InvalidCertificate(UnknownIssuer | BadSignature)
    )
}

impl ServerCertVerifier for Judge {
    fn verify_server_cert(
        &self,
        leaf: &CertificateDer<'_>,
        others: &[CertificateDer<'_>],
        name: &ServerName<'_>,
        ocsp: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        let verify = |roots: Arc<RootCertStore>| {
            WebPkiServerVerifier::builder_with_provider(roots, self.provider.clone())
                .build()
                .map_err(|_| Error::InvalidCertificate(CertificateError::UnknownIssuer))?
                .verify_server_cert(leaf, others, name, ocsp, now)
        };
        let mut found = verify(self.public.clone());
        let mut trust = Trust::Public;
        if found.as_ref().is_err_and(is_unknown) {
            let chain: Vec<_> = std::iter::once(leaf).chain(others).collect();
            found = verify(Arc::new(self.store(&chain)));
            trust = Trust::Private;
            if found.as_ref().is_err_and(is_unknown) {
                self.judged().offered = chain.last().map(|der| digest(der));
            }
        }
        let mut judged = self.judged();
        match &found {
            Ok(_) => judged.trust = Some(trust),
            Err(error) if is_unknown(error) => judged.refusal = Some("tls_private_root"),
            Err(_) => judged.refusal = Some("tls_certificate"),
        }
        drop(judged);
        found
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        let algorithms = &self.provider.signature_verification_algorithms;
        verify_tls12_signature(message, cert, dss, algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        let algorithms = &self.provider.signature_verification_algorithms;
        verify_tls13_signature(message, cert, dss, algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}
