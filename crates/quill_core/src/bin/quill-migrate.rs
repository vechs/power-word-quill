//! Import legacy session archives into campaign storage.
#![allow(
    unused_crate_dependencies,
    reason = "The migration CLI uses the campaign API and inherits the library's other dependencies"
)]

use quill_core::campaigns::{self, Campaign};
use std::path::PathBuf;

fn run() -> Result<Vec<Campaign>, Box<dyn std::error::Error>> {
    let [root, archive, feeds]: [PathBuf; 3] = std::env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .collect::<Vec<_>>()
        .try_into()
        .map_err(|_| "Usage: quill-migrate TRANSCRIPT_ROOT LEGACY_ARCHIVE LEGACY_FEEDS")?;
    campaigns::migrate_legacy(&root, &archive, &feeds)?;
    campaigns::load(&root)
}

fn main() {
    match run() {
        Ok(campaigns) => {
            for campaign in campaigns {
                println!("{} ({})", campaign.name, campaign.server_name);
            }
        }
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    }
}
