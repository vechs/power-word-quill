//! Native development host for the portable Knowledge workspace.
#![allow(
    unused_crate_dependencies,
    reason = "This launcher delegates to the library, which owns the rendering dependencies"
)]

fn main() -> Result<(), &'static str> {
    quill_studio::preview()
}
