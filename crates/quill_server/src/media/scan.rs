//! Inspect the container at byte zero before the first immutable chunk is written.
//! Subsequent chunks are bound to the original MIME, length, user, track and offset.
//! This is a bounded format check, not a codec decoder or antivirus engine.

use super::*;

fn wave(bytes: &[u8], total: u64) -> bool {
    if total < 44 || bytes.len() < 20 || &bytes[8..12] != b"WAVE" {
        return false;
    }
    let declared = u32::from_le_bytes(bytes[4..8].try_into().expect("four bytes"));
    match &bytes[..4] {
        b"RIFF" => {
            // Streaming encoders may leave the length unspecified.
            if !matches!(declared, 0 | u32::MAX) && u64::from(declared) + 8 != total {
                return false;
            }
            // WAV may carry metadata or padding before the format chunk.
            if &bytes[12..16] != b"fmt " {
                return matches!(
                    &bytes[12..16],
                    b"JUNK" | b"LIST" | b"bext" | b"iXML" | b"PAD " | b"FLLR"
                );
            }
            bytes.len() >= 28
                && u32::from_le_bytes(bytes[16..20].try_into().expect("four bytes")) >= 16
                && bytes[20..22] != [0; 2]
                && bytes[22..24] != [0; 2]
                && bytes[24..28] != [0; 4]
        }
        // RF64 and BW64 use a 64-bit length in the leading ds64 chunk.
        b"RF64" | b"BW64" => {
            bytes.len() >= 28
                && declared == u32::MAX
                && &bytes[12..16] == b"ds64"
                && bytes[20..28] == (total - 8).to_le_bytes()
        }
        _ => false,
    }
}

fn mpeg(data: &[u8]) -> bool {
    data.len() >= 4
        && data[0] == 0xff
        && data[1] & 0xe0 == 0xe0
        && data[1] & 0x18 != 8
        && data[1] & 6 != 0
        && data[2] & 0xf0 != 0xf0
        && data[2] & 12 != 12
}

fn mp3(bytes: &[u8], size: u64) -> bool {
    if !bytes.starts_with(b"ID3") {
        return mpeg(bytes);
    }
    if bytes.len() < 10 || !(2..=4).contains(&bytes[3]) || bytes[6..10].iter().any(|b| *b >= 128) {
        return false;
    }
    let offset = 10
        + bytes[6..10]
            .iter()
            .fold(0usize, |n, &v| (n << 7) + v as usize);
    offset as u64 + 4 <= size && (offset + 4 > bytes.len() || mpeg(&bytes[offset..]))
}

fn ogg(bytes: &[u8]) -> bool {
    if bytes.len() < 28 || !bytes.starts_with(b"OggS\0") || bytes[26] == 0 {
        return false;
    }
    bytes.get(27 + bytes[26] as usize..).is_some_and(|packet| {
        [
            b"OpusHead".as_slice(),
            b"\x01vorbis",
            b"Speex   ",
            b"\x7fFLAC",
        ]
        .iter()
        .any(|magic| packet.starts_with(magic))
    })
}

pub(super) fn validate(mime: &str, bytes: &[u8], total: i64) -> ApiResult<()> {
    let size = total as u64;
    let supported = match mime {
        "audio/wav" => wave(bytes, size),
        "audio/aiff" => {
            size >= 38
                && bytes.starts_with(b"FORM")
                && matches!(bytes.get(8..12), Some(b"AIFF" | b"AIFC"))
        }
        "audio/flac" => {
            size >= 42
                && bytes.starts_with(b"fLaC")
                && bytes.get(4).is_some_and(|x| x & 127 == 0)
                && bytes.get(5..8) == Some(b"\0\0\x22")
        }
        "audio/ogg" => ogg(bytes),
        "audio/mpeg" => mp3(bytes, size),
        "audio/mp4" => {
            bytes.get(4..8) == Some(b"ftyp")
                && matches!(
                    bytes.get(8..12),
                    Some(
                        b"M4A "
                            | b"M4B "
                            | b"isom"
                            | b"iso2"
                            | b"mp41"
                            | b"mp42"
                            | b"qt  "
                            | b"dash"
                    )
                )
        }
        _ => false,
    };
    supported.then_some(()).ok_or(ApiError(
        StatusCode::UNSUPPORTED_MEDIA_TYPE,
        "Unsupported or incomplete audio header",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn long_recordings_use_the_extended_wav_size() {
        let bytes = u64::from(u32::MAX) + 4097;
        let mut prefix = b"RF64\xff\xff\xff\xffWAVEds64\x1c\0\0\0".to_vec();
        prefix.extend((bytes - 8).to_le_bytes());
        assert!(wave(&prefix, bytes));
        assert!(!wave(&prefix, bytes - 2));
    }

    #[test]
    fn audio_containers_require_matching_headers() {
        for (mime, data) in [
            (
                "audio/wav",
                b"RIFF\xf8\x0f\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\x3e\0\0".as_slice(),
            ),
            ("audio/aiff", b"FORM....AIFC"),
            ("audio/flac", b"fLaC\x80\0\0\x22"),
            ("audio/ogg", b"OggS\0.....................\x01\x08OpusHead"),
            ("audio/mp4", b"\0\0\0\x18ftypM4A "),
            ("audio/mpeg", b"ID3\x04\0\0\0\0\0\0\xff\xfb\x90\0"),
        ] {
            assert!(validate(mime, data, 4096).is_ok(), "{mime}");
            assert!(validate(mime, &data[..3], 4096).is_err());
            assert!(validate(mime, b"plain text data", 4096).is_err());
        }
        assert!(validate("audio/wav", b"RIFF....WEBP", 4096).is_err());
        assert!(validate("audio/mpeg", b"ID3\x04\0\0\0\0\x7f\x7f", 4096).is_err());
    }
}
