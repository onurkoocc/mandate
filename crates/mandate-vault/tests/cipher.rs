//! XChaCha20-Poly1305 gives the bytes of draft-irtf-cfrg-xchacha-03, A.3.1,
//! and refuses them when one bit or the bound data differs.

#![allow(clippy::expect_used, clippy::indexing_slicing, missing_docs)]

use std::fmt::Write as _;

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};

const TEXT: &[u8] = b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.";
const BOUND: &[u8] = b"PQRS\xc0\xc1\xc2\xc3\xc4\xc5\xc6\xc7";
fn with<'a>(msg: &'a [u8], aad: &'a [u8]) -> Payload<'a, 'a> {
    Payload { msg, aad }
}

const SEALED: &str = "bd6d179d3e83d43b9576579493c0e939572a1700252bfaccbed2902c21396cbb\
                      731c7f1b0b4aa6440bf3a82f4eda7e39ae64c6708c54c216cb96b72e1213b452\
                      2f8c9ba40db5d945b11b69b982c1bb9e3f3fac2bc369488f76b2383565d3fff9\
                      21f9664c97637da9768812f615c68b13b52e\
                      c0875924c1c7987947deafd8780acf49";

#[test]
fn the_vector_of_the_draft_holds() {
    let key: Vec<u8> = (0x80..0xa0).collect();
    let nonce: Vec<u8> = (0x40..0x58).collect();
    let cipher = XChaCha20Poly1305::new_from_slice(&key).expect("32 bytes");
    let nonce = XNonce::try_from(nonce.as_slice()).expect("24 bytes");

    let mut sealed = cipher.encrypt(&nonce, with(TEXT, BOUND)).expect("sealed");
    let hex = sealed.iter().fold(String::new(), |mut out, b| {
        write!(out, "{b:02x}").expect("a string");
        out
    });
    assert_eq!(hex, SEALED);
    let opened = cipher.decrypt(&nonce, with(&sealed, BOUND));
    assert_eq!(opened.expect("opened"), TEXT);
    assert!(cipher.decrypt(&nonce, with(&sealed, b"other")).is_err());
    sealed[0] ^= 1;
    assert!(cipher.decrypt(&nonce, with(&sealed, BOUND)).is_err());
}
