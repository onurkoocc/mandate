//! The key vault of Mandate 1.0. It is empty so far.

use chacha20poly1305 as _;
use getrandom as _;
use zeroize as _;

#[cfg(windows)]
use keyring_core as _;
#[cfg(target_os = "linux")]
use secret_service as _;
#[cfg(windows)]
use windows_native_keyring_store as _;
