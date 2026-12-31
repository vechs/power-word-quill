//! Bounded peak envelope, built as each chunk is committed. Never reread audio.
//! Other containers, short first chunks and older uploads use the live meter.
const BINS: usize = 1024;

fn pcm(data: &[u8], total: u64) -> bool {
    data.len() >= 44
        && total > 44
        && total <= u64::from(u32::MAX)
        && data.starts_with(b"RIFF")
        && &data[8..22] == b"WAVEfmt \x10\0\0\0\x01\0"
        && matches!(data[22], 1 | 2)
        && data[23] == 0
        && data[32..34] == [2 * data[22], 0]
        && &data[34..40] == b"\x10\0data"
        && (total - 44).is_multiple_of(2 * u64::from(data[22]))
        && data[40..44] == ((total - 44) as u32).to_le_bytes()
}

pub(super) fn append(
    prior: Option<Vec<u8>>,
    offset: u64,
    total: u64,
    data: &[u8],
) -> Option<Vec<u8>> {
    let (mut bins, start, samples) = if offset == 0 {
        if !pcm(data, total) {
            return None;
        }
        (vec![0; BINS], 0, &data[44..])
    } else {
        (prior?, offset.checked_sub(44)?, data)
    };
    let size = total.checked_sub(44)? / 2;
    if size == 0
        || bins.len() != BINS + (start % 2) as usize
        || offset.checked_add(data.len() as u64)? > total
    {
        return None;
    }
    let carry = if bins.len() > BINS { bins.pop() } else { None };
    let mut bytes = carry.into_iter().chain(samples.iter().copied());
    let mut sample = start / 2;
    while let Some(lo) = bytes.next() {
        let Some(hi) = bytes.next() else {
            bins.push(lo);
            break;
        };
        let amplitude = i16::from_le_bytes([lo, hi]).unsigned_abs();
        let index = (sample * BINS as u64 / size) as usize;
        let bin = bins.get_mut(index)?;
        *bin = (*bin).max((amplitude / 128).min(255) as u8);
        sample += 1;
    }
    Some(bins)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resumable_pcm_is_independent_of_chunk_boundaries() {
        let mut wav = vec![0; 44 + 8192];
        wav[..4].copy_from_slice(b"RIFF");
        wav[8..23].copy_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x01");
        wav[32..40].copy_from_slice(b"\x02\0\x10\0data");
        wav[40..44].copy_from_slice(&8192u32.to_le_bytes());
        wav[45] = 128;
        wav[8235] = 64;
        let total = wav.len() as u64;
        let expected = append(None, 0, total, &wav).expect("PCM");
        assert_eq!(expected.len(), BINS);
        assert_eq!((expected[0], expected[BINS - 1]), (255, 128));
        for split in [44, 45, 46, 101, 4097, 8235] {
            let partial = append(None, 0, total, &wav[..split]);
            assert_eq!(
                append(partial, split as u64, total, &wav[split..]).as_ref(),
                Some(&expected)
            );
        }
        assert!(append(None, 44, total, &wav[44..]).is_none());
        wav[34] = 24;
        assert!(append(None, 0, total, &wav).is_none());
    }
}
