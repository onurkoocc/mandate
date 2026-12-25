//! What a page of the local app has to do (DEC-23, DEC-24).

/// The algorithms that a registration asks for, in this order: ES256, RS256
/// and Ed25519, by their numbers in COSE.
pub const ALGORITHMS: [i64; 3] = [-7, -257, -8];

/// Whether the person has to be verified.
pub const USER_VERIFICATION: &str = "required";

/// The scheme and the host of every page. A browser refuses to sign on
/// `127.0.0.1`.
pub const ADDRESS: (&str, &str) = ("http", "localhost");
