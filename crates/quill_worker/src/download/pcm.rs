//! The header and selected samples are enough for canonical recordings.
//! Never guess byte offsets in variable-rate or noncanonical formats.
use super::*;

pub(super) struct Clip {
    pub source: Source,
    pub header: [u8; 44],
    pub offset: u64,
    pub end: u64,
}

fn clip(mut header: [u8; 44], size: u64, id: Uuid, (start, end): (u32, u32)) -> Option<Clip> {
    // Exactly one PCM format chunk followed by all samples, 32 bytes/ms.
    if &header[..4] != b"RIFF"
        || &header[8..36] != b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\x3e\0\0\0\x7d\0\0\x02\0\x10\0"
        || &header[36..40] != b"data"
        || u64::from(u32::from_le_bytes(header[4..8].try_into().ok()?)) + 8 != size
        || u64::from(u32::from_le_bytes(header[40..44].try_into().ok()?)) + 44 != size
        || !size.is_multiple_of(2)
    {
        return None;
    }
    let offset = 44 + u64::from(start) * 32;
    let end = (44 + u64::from(end) * 32).min(size);
    let length = u32::try_from(end.checked_sub(offset)?).ok()?;
    if length == 0 {
        return None;
    }
    header[4..8].copy_from_slice(&(length + 36).to_le_bytes());
    header[40..44].copy_from_slice(&length.to_le_bytes());
    Some(Clip {
        source: Source {
            format: "wav",
            size,
            tag: Some(id),
        },
        header,
        offset,
        end,
    })
}

pub(super) async fn probe(worker: &Worker, job: &Job) -> Result<Option<Clip>> {
    let Some(window) = job.window()? else {
        return Ok(None);
    };
    if job.speech_version != Some(1) {
        return Ok(None);
    }
    let reply = send(worker.request(job, "audio")?.header(RANGE, "bytes=0-43")).await?;
    if reply.status() == StatusCode::OK
        || format(&reply)? != "wav"
        || reply.content_length() != Some(44)
    {
        return Ok(None);
    }
    let size = reply
        .headers()
        .get(CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("bytes 0-43/"))
        .and_then(|v| v.parse::<u64>().ok())
        .ok_or("Invalid recording header range")?;
    let id = tag(&reply).ok_or("Missing recording identity")?;
    let source = Source {
        format: "wav",
        size,
        tag: Some(id),
    };
    source.check(&reply, 0, 44)?;
    let bytes = reply.bytes().await?;
    Ok(clip(bytes.as_ref().try_into()?, size, id, window))
}

#[cfg(test)]
mod tests {
    use super::*;
    const HEADER:[u8;44]=*b"RIFF\x24\xfa\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\x3e\0\0\0\x7d\0\0\x02\0\x10\0data\0\xfa\0\0";
    #[test]
    fn select_pcm_samples_and_rewrite_riff_sizes() {
        let range = clip(HEADER, 64044, Uuid::nil(), (1000, 1900)).expect("PCM");
        assert_eq!((range.offset, range.end), (32044, 60844));
        assert_eq!(&range.header[4..8], &28836u32.to_le_bytes());
        assert_eq!(&range.header[40..44], &28800u32.to_le_bytes());
        assert!(clip(HEADER, 64044, Uuid::nil(), (1000, u32::MAX)).is_some());
        assert!(clip(HEADER, 64044, Uuid::nil(), (2000, u32::MAX)).is_none());
        assert!(clip(HEADER, 64045, Uuid::nil(), (0, 1000)).is_none());
        for i in 0..44 {
            let mut other = HEADER;
            other[i] ^= 1;
            assert!(clip(other, 64044, Uuid::nil(), (500, 1000)).is_none());
        }
    }
}
