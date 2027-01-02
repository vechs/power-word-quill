//! Validate a single static catalogue without contacting a server.
use quill_plugin_library::Catalog;
use std::{fs::File, process::ExitCode};

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let (Some(path), None) = (args.next(), args.next()) else {
        eprintln!("Usage: check-library path/to/index.json");
        return ExitCode::FAILURE;
    };
    match File::open(path) {
        Ok(file) if Catalog::verify(&file).is_ok() => ExitCode::SUCCESS,
        _ => {
            eprintln!("Could not read or validate the plugin catalogue.");
            ExitCode::FAILURE
        }
    }
}
