//! The digest and the size of the source of the core readers and writers. It
//! stands in their manifests, so a package pins them, and it is the same on
//! every system.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

use sha2::{Digest, Sha256};

fn sources(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() {
            files.extend(sources(&path)?);
        } else if path.extension().is_some_and(|kind| kind == "rs") {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

fn main() -> io::Result<()> {
    let own = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default());
    let folder = own.join("..").join("mandate-files").join("src");
    println!("cargo::rerun-if-changed={}", folder.display());
    let mut files = sources(&folder)?;
    files.push(own.join("src").join("core.rs"));
    println!("cargo::rerun-if-changed=src/core.rs");
    let mut hash = Sha256::new();
    let mut bytes = 0_usize;
    for file in files {
        let text = fs::read_to_string(&file)?.replace('\r', "");
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        hash.update(format!("{name}\n{}\n", text.len()));
        hash.update(&text);
        bytes = bytes.saturating_add(text.len());
    }
    let hex = hash.finalize().iter().fold(String::new(), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    });
    println!("cargo::rustc-env=MANDATE_CORE_DIGEST=sha256:{hex}");
    println!("cargo::rustc-env=MANDATE_CORE_BYTES={bytes}");
    Ok(())
}
