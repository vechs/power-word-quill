//! Keep all PNG validation on the network worker. Never pass URLs, animated
//! data, embedded profiles or metadata from a handout to the renderer.
use super::*;
use std::io::Cursor;

pub(super) fn decode(encoded: &str) -> io::Result<Vec<u8>> {
    if encoded.len() > 699_052 {
        return Err(invalid());
    }
    let bytes = STANDARD.decode(encoded).map_err(|_| invalid())?;
    if bytes.len() > 512 * 1024 {
        return Err(invalid());
    }
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_limits(png::Limits { bytes: 32 << 20 });
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(|_| invalid())?;
    let info = reader.info();
    if info.animation_control.is_some()
        || !(1..=2048).contains(&info.width)
        || !(1..=2048).contains(&info.height)
    {
        return Err(invalid());
    }
    let mut pixels = vec![
        0;
        reader
            .output_buffer_size()
            .filter(|n| *n <= 16 << 20)
            .ok_or_else(invalid)?
    ];
    let frame = reader.next_frame(&mut pixels).map_err(|_| invalid())?;
    reader.finish().map_err(|_| invalid())?;
    let mut clean = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut clean, frame.width, frame.height);
        encoder.set_color(frame.color_type);
        encoder.set_depth(frame.bit_depth);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder.write_header().map_err(|_| invalid())?;
        writer
            .write_image_data(&pixels[..frame.buffer_size()])
            .map_err(|_| invalid())?;
        writer.finish().map_err(|_| invalid())?;
    }
    Ok(clean)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_static_images_only() {
        fn sample(width: u32) -> String {
            let mut bytes = Vec::new();
            {
                let mut encoder = png::Encoder::new(&mut bytes, width, 1);
                encoder
                    .add_text_chunk("private".into(), "Metadata".into())
                    .expect("text");
                let mut writer = encoder.write_header().expect("header");
                writer
                    .write_image_data(&vec![0; width as usize])
                    .expect("image");
            }
            STANDARD.encode(bytes)
        }
        assert!(decode(&sample(2049)).is_err());
        let data = decode(&sample(32)).expect("static");
        assert!(!data.windows(8).any(|w| w == b"Metadata"));
        assert!(decode("https://example.invalid/").is_err());
        assert!(decode(&"A".repeat(699_053)).is_err());
        assert!(decode(&STANDARD.encode(&data[..36])).is_err());
    }
}
