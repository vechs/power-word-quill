//! Native development host for the portable Knowledge workspace.
use {
    gpui as _, gpui_base as _, gpui_platform as _, quill_design as _, quill_ui as _,
    quill_views as _,
};

fn main() -> Result<(), &'static str> {
    quill_studio::preview()
}
