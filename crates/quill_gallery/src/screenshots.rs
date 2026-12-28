//! Opt-in pixel checks on GPUI's own render target. The rest of the screen is inaccessible.
use gpui::Window;
use std::{
    fs::{self, File},
    io::{BufReader, BufWriter},
    path::Path,
};

/// Capture a synthetic gallery fixture and optionally compare to a previously approved image.
pub(super) fn check(window: &Window, scene: &str) -> Result<(), Box<dyn std::error::Error>> {
    let Some(directory) = std::env::var_os("PWQ_GALLERY_SNAPSHOTS") else {
        return Ok(());
    };
    let image = window.render_to_image()?;
    let size = image.size();
    let (width, height) = (u32::from(size.width), u32::from(size.height));
    let mut rgba = image.into_bytes();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    if rgba
        .as_chunks::<4>()
        .0
        .iter()
        .all(|pixel| pixel == &rgba[..4])
    {
        return Err("The gallery frame is blank".into());
    }
    fs::create_dir_all(&directory)?;
    let name = format!("{scene}.png");
    let path = Path::new(&directory).join(&name);
    // Never write over an earlier run, even when output and baseline coincide.
    let out = BufWriter::new(File::create_new(&path)?);
    let mut encoder = png::Encoder::new(out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&rgba)?;
    writer.finish()?;
    println!("Saved {} ({width} × {height})", path.display());
    if let Some(base) = std::env::var_os("PWQ_GALLERY_BASELINE") {
        let path = Path::new(&base).join(&name);
        let mut reader = png::Decoder::new(BufReader::new(File::open(&path)?)).read_info()?;
        let info = reader.info();
        if (info.width, info.height) != (width, height)
            || info.bit_depth != png::BitDepth::Eight
            || info.color_type != png::ColorType::Rgba
        {
            return Err(format!("Unexpected baseline size or format for {name}").into());
        }
        let mut expected = vec![0; rgba.len()];
        let decoded = reader.next_frame(&mut expected)?;
        if decoded.buffer_size() != expected.len() {
            return Err(format!("Unexpected frame size in {name}").into());
        }
        let changed = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .zip(expected.as_chunks::<4>().0)
            .filter(|(actual, reference)| actual != reference)
            .count();
        if changed != 0 {
            return Err(format!(
                "{changed} pixels changed in {name} compared with {}",
                path.display()
            )
            .into());
        }
        println!("{name} matches the baseline");
    }
    Ok(())
}
