//! Keep all PNG validation on the network worker. Never pass URLs, animated
//! data, embedded profiles or metadata from a handout to the renderer.
use super::*;
use std::io::Cursor;

/// One named illustration. Bytes are fetched on demand and never deserialised
/// from an untrusted list response.
#[derive(Clone, PartialEq, Eq, Deserialize, Default)]
pub struct MaterialImage {
    /// Stable UUID, unique in this document.
    pub id: String,
    /// Plain text available to all readers, even without a download.
    pub alt: String,
    /// Re-encoded PNG for display. Never sent back by ordinary updates.
    #[serde(skip)]
    pub data: Option<Arc<Vec<u8>>>,
    /// Explicitly selected upload, validated by the worker before sending.
    #[serde(skip)]
    pub png: Option<Arc<String>>,
}

impl std::fmt::Debug for MaterialImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MaterialImage").finish_non_exhaustive()
    }
}

impl SharedMaterial {
    pub(super) fn drop_images(&mut self) {
        self.image = None;
        for image in &mut self.images {
            image.data = None;
        }
    }
}

pub(super) fn valid_images(images: &[MaterialImage]) -> bool {
    images.len() <= 4
        && images.iter().enumerate().all(|(index, image)| {
            uuid(&image.id)
                && !images[..index].iter().any(|i| i.id == image.id)
                && !image.alt.trim().is_empty()
                && image.alt.len() <= 240
                && !image.alt.chars().any(char::is_control)
        })
}

pub(super) fn payload(
    item: &SharedMaterial,
    original: Option<&SharedMaterial>,
) -> io::Result<Value> {
    if !matches!(item.kind.as_str(), "note" | "handout") || !valid_images(&item.images) {
        return Err(invalid());
    }
    let mut images = Vec::with_capacity(item.images.len());
    for image in &item.images {
        let mut row = json!({"id":image.id,"alt":image.alt});
        if let Some(png) = &image.png {
            decode(png)?;
            row["png"] = json!(png.as_str());
        } else if !original.is_some_and(|v| v.images.iter().any(|prior| prior.id == image.id)) {
            return Err(invalid());
        }
        images.push(row);
    }
    Ok(Value::Array(images))
}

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
