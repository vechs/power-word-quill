//! Import legacy session archives or migrate a batch of transfer ZIPs.
#![allow(
    unused_crate_dependencies,
    reason = "The migration CLI uses the campaign API and inherits the library's other dependencies"
)]

use quill_core::{
    campaigns,
    transfer::{self, MigrationMode},
    StorageResult,
};
use std::path::{Path, PathBuf};

const USAGE: &str = "Usage
  quill-migrate --check-zips NEW_ROOT ZIP [ZIP ...]
  quill-migrate --import-zips NEW_ROOT ZIP [ZIP ...]
  quill-migrate TRANSCRIPT_ROOT LEGACY_ARCHIVE LEGACY_FEEDS";

fn run(args: &[PathBuf]) -> StorageResult<()> {
    if let [flag] = args {
        if flag == Path::new("--help") || flag == Path::new("-h") {
            println!("{USAGE}");
            return Ok(());
        }
    }
    if let [flag, root, files @ ..] = args {
        let command = flag.to_str();
        if matches!(command, Some("--check-zips" | "--import-zips")) {
            let (mode, action) = if command == Some("--check-zips") {
                (MigrationMode::Check, "Checked")
            } else {
                (MigrationMode::Install, "Installed")
            };
            let report = transfer::migrate_zips(root, files, mode)?;
            println!(
                "{action} {} campaigns, {} sessions, {} expanded ZIP bytes.",
                report.campaigns, report.sessions, report.expanded_bytes
            );
            if report.legacy != 0 {
                println!(
                    "{} legacy archives use inferred dates and lack original campaign metadata.",
                    report.legacy
                );
            }
            return Ok(());
        }
    }
    let [root, archive, feeds] = args else {
        return Err(USAGE.into());
    };
    if root.to_string_lossy().starts_with('-') {
        return Err(USAGE.into());
    }
    campaigns::migrate_legacy(root, archive, feeds)?;
    for campaign in campaigns::load(root)? {
        if campaign.server_name.is_empty() {
            println!("{}", campaign.name);
        } else {
            println!("{} ({})", campaign.name, campaign.server_name);
        }
    }
    Ok(())
}

fn main() {
    if let Err(error) = run(&std::env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .collect::<Vec<_>>())
    {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
