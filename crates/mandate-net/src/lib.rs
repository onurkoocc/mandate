//! The network gate of Mandate 1.0. No other crate opens a connection or
//! depends on the HTTP and TLS crates. It is empty so far.

use rustls as _;
use sha2 as _;
use ureq as _;
use webpki_roots as _;
