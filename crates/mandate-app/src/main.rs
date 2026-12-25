//! The program `mandate-1`.

#[cfg(target_family = "wasm")]
fn main() {}

#[cfg(not(target_family = "wasm"))]
fn main() -> std::process::ExitCode {
    let given = std::env::args_os().skip(1);
    let given: Vec<String> = given
        .map(|one| one.to_string_lossy().into_owned())
        .collect();
    if given.first().is_some_and(|one| one == mandate_app::GUARD) {
        mandate_host::guard::wait();
        return std::process::ExitCode::SUCCESS;
    }
    std::process::ExitCode::from(mandate_app::run(&given))
}
