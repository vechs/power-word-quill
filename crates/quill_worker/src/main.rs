//! Outbound PWQ inference worker. Reads only the input for its current lease.
mod plan;
mod speech;
use reqwest::{
    Url,
    blocking::{Client, RequestBuilder},
    redirect,
};
use serde::Deserialize;
use serde_json::json;
use speech::Completion;
use std::{
    env,
    fs::File,
    io::Read,
    process::{Command, ExitCode, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const LIMIT: usize = 524288;
struct Worker {
    server: Url,
    token: String,
    http: Client,
}
#[derive(Deserialize)]
struct Job {
    id: Uuid,
    lease: Uuid,
    kind: String,
    prompt: Option<String>,
    speech_version: Option<u8>,
    model: Option<String>,
    compute: Option<String>,
    start_ms: Option<u32>,
    end_ms: Option<u32>,
}
fn endpoint(raw: &str) -> Result<Url> {
    let url = Url::parse(raw)?;
    let safe = match url.scheme() {
        "https" => url.host().is_some(),
        "http" => matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")),
        _ => false,
    };
    if !safe
        || url.password().is_some()
        || !url.username().is_empty()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("Expected HTTPS or HTTP on loopback".into());
    }
    Ok(url)
}
fn read_limited(reader: impl Read) -> Result<String> {
    let mut text = String::new();
    reader.take((LIMIT + 1) as u64).read_to_string(&mut text)?;
    if text.len() > LIMIT {
        return Err("Worker result too large".into());
    }
    Ok(text)
}
fn command(mut cmd: Command, cancelled: &AtomicBool) -> Result<()> {
    // The host controls the executable and arguments. Never invoke a shell or
    // pass user text, credentials or remote object names as command arguments.
    let mut child = cmd
        .env_clear()
        .env("PATH", env::var_os("PATH").unwrap_or_default())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return if status.success() {
                Ok(())
            } else {
                Err("Decoder failed".into())
            };
        }
        if cancelled.load(Ordering::Relaxed) || started.elapsed() > Duration::from_secs(6 * 3600) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Decoder timed out".into());
        }
        thread::sleep(Duration::from_millis(250));
    }
}

impl Worker {
    fn new() -> Result<Self> {
        let server = endpoint(&format!(
            "{}/api/v1/worker/",
            env::var("PWQ_SERVER_URL")?.trim_end_matches('/')
        ))?;
        let token = env::var("PWQ_WORKER_TOKEN")?;
        if !token.starts_with("worker_") {
            return Err("Invalid worker token".into());
        }
        let http = Client::builder()
            .redirect(redirect::Policy::none())
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(45))
            .build()?;
        Ok(Self {
            server,
            token,
            http,
        })
    }
    fn request(&self, job: &Job, action: &str) -> Result<RequestBuilder> {
        let url = self.server.join(&format!("{}/{action}", job.id))?;
        let req = if action == "audio" {
            self.http.get(url)
        } else {
            self.http.post(url)
        };
        Ok(req
            .bearer_auth(&self.token)
            .header("Job-Lease", job.lease.to_string()))
    }
    fn llm(&self, job: &Job) -> Result<String> {
        let url = endpoint(
            &env::var("PWQ_OLLAMA_URL")
                .unwrap_or_else(|_| "http://127.0.0.1:11434/api/generate".into()),
        )?;
        let model = env::var("PWQ_OLLAMA_MODEL")?;
        let prompt = job.prompt.as_ref().ok_or("Missing prompt")?;
        let reply = self
            .http
            .post(url)
            .json(&json!({"model":model,"prompt":prompt,"stream":false}))
            .timeout(Duration::from_secs(1800))
            .send()?
            .error_for_status()?;
        #[derive(Deserialize)]
        struct Output {
            response: String,
        }
        let result: Output = serde_json::from_str(&read_limited(reply)?)?;
        Ok(result.response)
    }
    fn speech(
        &self,
        job: &Job,
        cancelled: &AtomicBool,
        progress: &mpsc::Sender<&'static str>,
    ) -> Result<Completion> {
        let model = job.model()?;
        let window = job.window()?;
        let dir = tempfile::tempdir()?;
        let input = dir.path().join("recording");
        let wave = dir.path().join("audio.wav");
        let result = dir.path().join("words");
        let mut reply = self
            .request(job, "audio")?
            .timeout(Duration::from_secs(7200))
            .send()?
            .error_for_status()?;
        let upload = if job.speech_version == Some(1) {
            let etag = reply
                .headers()
                .get("etag")
                .and_then(|value| value.to_str().ok())
                .and_then(|v| v.strip_prefix('"'))
                .and_then(|v| v.strip_suffix('"'))
                .ok_or("Missing recording identity")?;
            Some(Uuid::parse_str(etag)?)
        } else {
            None
        };
        // Only permit the single audio demuxer indicated by the accepted MIME.
        // In particular do not auto-detect playlists or follow network URLs.
        let format = match reply
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
        {
            Some("audio/ogg") => "ogg",
            Some("audio/wav") => "wav",
            Some("audio/flac") => "flac",
            Some("audio/mpeg") => "mp3",
            Some("audio/aiff") => "aiff",
            Some("audio/mp4") => "mov",
            _ => return Err("Unsupported media".into()),
        };
        let size = reply
            .content_length()
            .filter(|s| *s <= 64 * 1024 * 1024 * 1024)
            .ok_or("Invalid size")?;
        if reply.copy_to(&mut File::create(&input)?)? != size {
            return Err("Incomplete recording".into());
        }
        progress.send("preparing")?;
        let mut ff = Command::new(env::var_os("PWQ_FFMPEG").unwrap_or_else(|| "ffmpeg".into()));
        ff.args([
            "-nostdin",
            "-v",
            "error",
            "-protocol_whitelist",
            "file",
            "-f",
            format,
            "-i",
        ])
        .arg(&input);
        if let Some((start, end)) = window {
            ff.args([
                "-ss",
                &format!("{start}ms"),
                "-t",
                &format!("{}ms", end - start),
            ]);
        }
        ff.args(["-vn", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le"])
            .arg(&wave);
        command(ff, cancelled)?;
        progress.send("transcribing")?;
        let mut whisper =
            Command::new(env::var_os("PWQ_WHISPER_CLI").unwrap_or_else(|| "whisper-cli".into()));
        if job.compute.as_deref() == Some("cpu") {
            whisper.arg("-ng");
        }
        if upload.is_some() {
            whisper.arg("-ojf");
        }
        whisper
            .args(["-l", "en"])
            .arg("-m")
            .arg(model)
            .arg("-f")
            .arg(&wave)
            .arg("-otxt")
            .arg("-of")
            .arg(&result);
        command(whisper, cancelled)?;
        let text = read_limited(File::open(result.with_extension("txt"))?)?;
        let speech = upload
            .and_then(|id| speech::read(&result.with_extension("json"), id, &text))
            .and_then(|s| s.rebase(window));
        Ok(Completion::new(text, speech))
    }
    fn once(&self) -> Result<bool> {
        let job: Option<Job> = plan::offer(self.http.post(self.server.join("claim")?))
            .bearer_auth(&self.token)
            .send()?
            .error_for_status()?
            .json()?;
        let Some(job) = job else { return Ok(false) };
        let (progress, updates) = mpsc::channel::<&'static str>();
        let lost_lease = AtomicBool::new(false);
        let result = thread::scope(|scope| {
            let cancelled = &lost_lease;
            let job = &job;
            scope.spawn(move || {
                loop {
                    let phase = match updates.recv_timeout(Duration::from_secs(30)) {
                        Ok(phase) => Some(phase),
                        Err(mpsc::RecvTimeoutError::Timeout) => None,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    };
                    if self
                        .request(job, "heartbeat")
                        .and_then(|r| {
                            let request = if let Some(phase) = phase {
                                r.header("Job-Phase", phase)
                            } else {
                                r
                            };
                            Ok(request.send()?.error_for_status()?)
                        })
                        .is_err()
                    {
                        cancelled.store(true, Ordering::Relaxed);
                        break;
                    }
                }
            });
            let result = match job.kind.as_str() {
                "whisper" | "rewhisper" => self.speech(job, cancelled, &progress),
                "llm" => self.llm(job).map(|text| Completion::new(text, None)),
                _ => Err("Unknown capability".into()),
            };
            drop(progress);
            result
        });
        if lost_lease.load(Ordering::Relaxed) {
            return Err("Worker lost its lease".into());
        }
        let success = result.is_ok();
        let body = result.unwrap_or_default().body(8 * 1024 * 1024)?;
        self.request(&job, "complete")?
            .header("Content-Type", "application/json")
            .body(body)
            .send()?
            .error_for_status()?;
        if success {
            Ok(true)
        } else {
            Err("Worker job failed".into())
        }
    }
}

fn main() -> ExitCode {
    let Ok(worker) = Worker::new() else {
        eprintln!("Set PWQ_SERVER_URL and PWQ_WORKER_TOKEN to connect.");
        return ExitCode::FAILURE;
    };
    let once = env::args().nth(1).as_deref() == Some("--once");
    loop {
        let result = worker.once();
        if result.is_err() {
            eprintln!(
                "Worker operation failed. Check connectivity, credentials and model configuration."
            )
        }
        if once {
            return if result.is_ok() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            };
        }
        if !matches!(result, Ok(true)) {
            thread::sleep(Duration::from_secs(5))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn endpoints() {
        assert!(endpoint("http://127.0.0.1:8080/").is_ok());
        assert!(endpoint("https://pwq.example.org/").is_ok());
        for invalid in [
            "http://example.org/",
            "https://admin:token@example.org/",
            "https://example.org/?token=x",
            "file:///tmp/notes",
        ] {
            assert!(endpoint(invalid).is_err());
        }
    }
    #[test]
    fn oversized_output_is_never_submitted() {
        assert!(read_limited(std::io::repeat(65)).is_err());
    }
}
