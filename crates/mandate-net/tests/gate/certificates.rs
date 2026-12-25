use std::sync::Arc;

use ed25519_compact::{KeyPair, Seed};
use rcgen::{
    BasicConstraints, CertificateParams, DnType, IsCa, Issuer, PKCS_ED25519, PublicKeyData,
    SerialNumber, SignatureAlgorithm, SigningKey, date_time_ymd,
};
use rustls::crypto::aws_lc_rs::default_provider;
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};
use rustls::{RootCertStore, ServerConfig};
use sha2::{Digest, Sha256};

struct Key(KeyPair);

impl Key {
    fn of(seed: u8) -> Key {
        Key(KeyPair::from_seed(Seed::new([seed; 32])))
    }

    fn pkcs8(&self) -> PrivatePkcs8KeyDer<'static> {
        let mut der = b"\x30\x2e\x02\x01\x00\x30\x05\x06\x03\x2b\x65\x70\x04\x22\x04\x20".to_vec();
        der.extend_from_slice(self.0.sk.seed().as_ref());
        der.into()
    }
}

impl PublicKeyData for Key {
    fn der_bytes(&self) -> &[u8] {
        self.0.pk.as_ref()
    }

    fn algorithm(&self) -> &'static SignatureAlgorithm {
        &PKCS_ED25519
    }
}

impl SigningKey for Key {
    fn sign(&self, msg: &[u8]) -> Result<Vec<u8>, rcgen::Error> {
        Ok(self.0.sk.sign(msg, None).to_vec())
    }
}

pub struct Certificates {
    pub root: CertificateDer<'static>,
    leaf: CertificateDer<'static>,
}

impl Certificates {
    pub fn of(name: &str) -> Certificates {
        Certificates::until(name, 4000)
    }

    pub fn until(name: &str, year: i32) -> Certificates {
        let mut above = CertificateParams::default();
        above.serial_number = Some(SerialNumber::from(1));
        above
            .distinguished_name
            .push(DnType::CommonName, "a made-up root");
        above.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        let root = above.self_signed(&Key::of(7)).expect("a root");
        let mut below = CertificateParams::new([name.to_owned()]).expect("a name");
        below.serial_number = Some(SerialNumber::from(2));
        below.not_after = date_time_ymd(year, 1, 1);
        let issuer = Issuer::new(above, Key::of(7));
        let leaf = below.signed_by(&Key::of(9), &issuer).expect("a leaf");
        Certificates {
            root: root.der().clone(),
            leaf: leaf.der().clone(),
        }
    }

    pub fn root_digest(&self) -> String {
        let digest = Sha256::digest(&self.root);
        let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        format!("sha256:{hex}")
    }

    pub fn store(&self) -> RootCertStore {
        let mut store = RootCertStore::empty();
        store.add(self.root.clone()).expect("a root");
        store
    }

    pub fn server(&self, with_root: bool) -> Arc<ServerConfig> {
        let mut chain = vec![self.leaf.clone()];
        if with_root {
            chain.push(self.root.clone());
        }
        let config = ServerConfig::builder_with_provider(Arc::new(default_provider()))
            .with_safe_default_protocol_versions()
            .expect("the versions of TLS")
            .with_no_client_auth()
            .with_single_cert(chain, Key::of(9).pkcs8().into())
            .expect("a server");
        Arc::new(config)
    }
}
