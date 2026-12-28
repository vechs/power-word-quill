//! Temporary audio is private to one lease. Resume only verified byte ranges.
mod pcm;
use super::*;
use reqwest::header::{CONTENT_RANGE, CONTENT_TYPE, ETAG, IF_MATCH, RANGE};
use std::path::Path;
use tokio::io::AsyncWriteExt;

struct Source {
    format: &'static str,
    size: u64,
    tag: Option<Uuid>,
}

fn format(reply: &Response) -> Result<&'static str> {
    // Never auto-detect a playlist or allow network input to FFmpeg.
    Ok(
        match reply
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
        {
            Some("audio/ogg") => "ogg",
            Some("audio/wav") => "wav",
            Some("audio/flac") => "flac",
            Some("audio/mpeg") => "mp3",
            Some("audio/aiff") => "aiff",
            Some("audio/mp4") => "mov",
            _ => return Err("Unsupported media".into()),
        },
    )
}

fn tag(reply: &Response) -> Option<Uuid> {
    let raw = reply
        .headers()
        .get(ETAG)?
        .to_str()
        .ok()?
        .strip_prefix('"')?
        .strip_suffix('"')?;
    Uuid::parse_str(raw).ok()
}

impl Source {
    fn begin(reply: &Response, timed: bool) -> Result<Self> {
        if reply.status() != StatusCode::OK || reply.headers().contains_key(CONTENT_RANGE) {
            return Err("Unexpected recording range".into());
        }
        let size = reply
            .content_length()
            .filter(|n| (1..=64 * 1024 * 1024 * 1024).contains(n))
            .ok_or("Invalid recording size")?;
        let tag = tag(reply);
        if timed && tag.is_none() {
            return Err("Missing recording identity".into());
        }
        Ok(Self {
            format: format(reply)?,
            size,
            tag,
        })
    }

    fn check(&self, reply: &Response, offset: u64, end: u64) -> Result<()> {
        let range = format!("bytes {offset}-{}/{}", end - 1, self.size);
        if reply.status() != StatusCode::PARTIAL_CONTENT
            || self.tag.is_none()
            || tag(reply) != self.tag
            || format(reply)? != self.format
            || reply.content_length() != Some(end - offset)
            || reply
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                != Some(&range)
        {
            return Err("Recording changed on retry".into());
        }
        Ok(())
    }
}

impl Worker {
    pub(super) async fn download(
        &self,
        job: &Job,
        path: &Path,
    ) -> Result<(Option<&'static str>, Option<Uuid>)> {
        let mut output = tokio::fs::File::create(path).await?;
        let (mut source, mut offset, clip_end) = if let Some(clip) = pcm::probe(self, job).await? {
            output.write_all(&clip.header).await?;
            (Some(clip.source), clip.offset, Some(clip.end))
        } else {
            (None, 0, None)
        };
        let timed = job.speech_version == Some(1);
        for delay in [0, 1, 2] {
            sleep(Duration::from_secs(delay)).await;
            let mut req = self
                .request(job, "audio")?
                .timeout(Duration::from_secs(7200));
            if let Some(input) = &source {
                let id = input.tag.ok_or("Cannot resume unversioned audio")?;
                let range = match clip_end {
                    Some(end) => format!("bytes={offset}-{}", end - 1),
                    None => format!("bytes={offset}-"),
                };
                req = req
                    .header(RANGE, range)
                    .header(IF_MATCH, format!("\"{id}\""));
            }
            let mut reply = match timeout(Duration::from_secs(45), req.send()).await {
                Ok(Ok(r)) if transient(r.status()) => continue,
                Ok(Ok(r)) => r,
                Ok(Err(e)) if e.is_timeout() || e.is_connect() || e.is_request() => continue,
                Ok(Err(e)) => return Err(e.into()),
                Err(_) => continue,
            };
            if let Some(input) = &source {
                input.check(&reply, offset, clip_end.unwrap_or(input.size))?;
            } else {
                source = Some(Source::begin(&reply, timed)?);
            }
            let input = source.as_ref().expect("source verified");
            let end = clip_end.unwrap_or(input.size);
            while offset < end {
                let Ok(Ok(Some(bytes))) = timeout(Duration::from_secs(45), reply.chunk()).await
                else {
                    break;
                };
                if bytes.len() as u64 > end - offset {
                    return Err("Oversized recording".into());
                }
                output.write_all(&bytes).await?;
                offset += bytes.len() as u64;
            }
            if offset == end {
                output.flush().await?;
                return Ok((
                    clip_end.is_none().then_some(input.format),
                    if timed { input.tag } else { None },
                ));
            }
        }
        Err("Incomplete recording".into())
    }
}
