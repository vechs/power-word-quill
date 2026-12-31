//! Limit a timed speech lease to the input the worker actually needs.
use super::*;

// Keep this identical to the worker's PCM probe. Streaming and metadata-
// bearing containers still require the full decoder path.
pub(super) fn pcm(bytes: &[u8], total: i64) -> bool {
    bytes.len() >= 44
        && (44..=i64::from(u32::MAX) + 8).contains(&total)
        && total % 2 == 0
        && &bytes[..4] == b"RIFF"
        && bytes[4..8] == ((total - 8) as u32).to_le_bytes()
        && &bytes[8..40] == b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\x3e\0\0\0\x7d\0\0\x02\0\x10\0data"
        && bytes[40..44] == ((total - 44) as u32).to_le_bytes()
}

// The lease checks that both offsets are unsigned 32-bit milliseconds.
// Resumes may start at any byte, including in the middle of a sample.
pub(super) fn permitted((start, end): (i64, i64), bytes: &Range<i64>) -> bool {
    *bytes == (0..44) || (bytes.start >= 44 + 32 * start && bytes.end <= 44 + 32 * end)
}

// Only requests outside the permitted ranges need a format check. Read
// verified, immutable chunks, including a header split across uploads.
// Missing or unreadable bytes must never select the full-file fallback.
pub(super) async fn canonical(s: &AppState, id: Uuid, size: i64) -> ApiResult<bool> {
    let store = STORAGE.get().ok_or_else(unavailable)?;
    let parts = sqlx::query_as::<_,(i64,i64,String)>(
        "SELECT start_byte,length,digest FROM audio_chunks WHERE upload_id=$1 AND start_byte<44 ORDER BY start_byte"
    ).bind(id).fetch_all(&s.pool).await?;
    let mut header = Vec::with_capacity(44);
    for (start, len, digest) in parts {
        if start != header.len() as i64 {
            return Err(unavailable());
        }
        let chunk = verified_chunk(store, s, id, start, len, &digest).await?;
        header.extend_from_slice(&chunk[..chunk.len().min(44 - header.len())]);
        if header.len() == 44 {
            return Ok(pcm(&header, size));
        }
    }
    Err(unavailable())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timed_input_is_header_or_sample_subset() {
        let window = (1000, 1900);
        for range in [0..44, 32044..60844, 32045..60844, 60843..60844] {
            assert!(permitted(window, &range));
        }
        for range in [0..45, 0..64044, 43..32044, 32043..60844, 32044..60845] {
            assert!(!permitted(window, &range));
        }
        assert!(permitted((0, i64::from(u32::MAX)), &(44..64044)));
    }

    #[test]
    fn pcm_probe_matches_worker_for_mono_and_rejects_ambiguous_offsets() {
        let mut header = *b"RIFF\x24\xfa\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\x3e\0\0\0\x7d\0\0\x02\0\x10\0data\0\xfa\0\0";
        assert!(pcm(&header, 64044));
        assert!(!pcm(&header, 64042));
        assert!(!pcm(&header[..43], 64044));
        header[22] = 2;
        assert!(!pcm(&header, 64044));
    }
}
