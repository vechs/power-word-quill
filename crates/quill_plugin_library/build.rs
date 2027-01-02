//! Admit the offline plugin catalogue before embedding any of its bytes.
#[path = "src/catalog.rs"]
mod catalog;
#[path = "src/error.rs"]
mod error;

pub use error::Error;
use std::{env, fs, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    const SOURCE: &str = "../../plugins/library/index.json";
    println!("cargo::rerun-if-changed={SOURCE}");
    if !fs::symlink_metadata(SOURCE)?.is_file() {
        return Err("Expected a regular plugin catalogue file".into());
    }
    // Serialise the validated snapshot, never reopen the submitted path for embedding.
    let verified = catalog::Catalog::read(fs::File::open(SOURCE)?)?;
    let output = PathBuf::from(env::var_os("OUT_DIR").ok_or("Missing build output directory")?);
    fs::write(output.join("catalog.json"), serde_json::to_vec(&verified)?)?;
    Ok(())
}
