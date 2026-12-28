//! Generate the styles visible before WASM starts, including native login and
//! the navigation shared by GPUI and the hybrid host. No runtime network I/O.
use quill_design::{metrics, studio_palette};

fn main() {
    println!(":root {{");
    for (name, value) in [
        ("control", metrics::CONTROL),
        ("touch", metrics::TOUCH),
        ("icon", metrics::ICON),
        ("body", metrics::BODY),
        ("caption", metrics::CAPTION),
        ("title", metrics::TITLE),
        ("gap", metrics::GAP),
        ("radius", metrics::RADIUS),
        ("graph-min", metrics::GRAPH_MIN_WIDTH),
    ] {
        println!("--pwq-{name}:{value}px;");
    }
    println!("{} }}", studio_palette(0).css_variables());
    for (index, name) in [(1, "light"), (2, "contrast")] {
        println!(
            "[data-theme={name}] {{ {} }}",
            studio_palette(index).css_variables()
        );
    }
}
