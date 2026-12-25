//! The network gate of Mandate 1.0. No other crate names `std::net` or depends
//! on the HTTP and TLS crates. One dependency elsewhere could connect: the D-Bus
//! client of `mandate-vault`, which must be given a Unix socket only. This crate
//! passes no name of its dependencies on. It is empty so far.

use rustls as _;
use sha2 as _;
use ureq as _;
use webpki_roots as _;
