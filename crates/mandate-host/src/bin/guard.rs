//! The program that ends an adapter when its host dies.

#[cfg(target_family = "wasm")]
fn main() {}

#[cfg(not(target_family = "wasm"))]
fn main() {
    mandate_host::guard::wait();
}
