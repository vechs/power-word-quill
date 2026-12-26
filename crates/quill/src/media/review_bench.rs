//! Drive the normal paced, two-track mixer into a clocked sink without an
//! audio device, codec, or access to any recordings.
use super::*;
use std::io::{Seek, Write};

const BLOCKS: usize = 150;
const BLOCK_BYTES: usize = 640;

struct Probe {
    start: Instant,
    writes: Vec<Duration>,
}

impl Write for Probe {
    fn write(&mut self, block: &[u8]) -> io::Result<usize> {
        assert_eq!(block.len(), BLOCK_BYTES);
        self.writes.push(self.start.elapsed());
        Ok(block.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(crate) struct Sample {
    pub misses: usize,
    pub longest_gap: Duration,
}

pub(crate) fn run(mixer: &Mixer) -> io::Result<Sample> {
    let mut tracks = [tempfile::tempfile()?, tempfile::tempfile()?];
    let mut samples = Vec::with_capacity(BLOCKS * BLOCK_BYTES);
    for i in 0..BLOCKS * BLOCK_BYTES / 2 {
        samples.extend_from_slice(&if i % 20 < 10 { 800i16 } else { -800i16 }.to_le_bytes());
    }
    for file in &mut tracks {
        file.write_all(&samples)?;
        file.rewind()?;
    }
    let mut probe = Probe {
        start: Instant::now(),
        writes: Vec::with_capacity(BLOCKS),
    };
    render_tracks(
        &mut tracks,
        samples.len() as u64,
        mixer,
        Speed::default(),
        false,
        &mut probe,
    )?;
    assert_eq!(probe.writes.len(), BLOCKS);
    // Count blocks delivered after the moment a consumer starting on the
    // first write would need them. A long gap need not exhaust the buffer.
    let first = probe.writes[0];
    let misses = probe
        .writes
        .iter()
        .enumerate()
        .filter(|(i, t)| **t > first + Duration::from_millis(*i as u64 * 20))
        .count();
    let longest_gap = probe
        .writes
        .windows(2)
        .map(|pair| pair[1] - pair[0])
        .max()
        .unwrap_or_default();
    Ok(Sample {
        misses,
        longest_gap,
    })
}
