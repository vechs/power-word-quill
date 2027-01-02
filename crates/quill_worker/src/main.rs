//! Outbound PWQ inference worker. Reads only the input for its current lease.
mod download;
mod language;
mod plan;
mod speech;
use quill_config as env;
use reqwest::{Client, RequestBuilder, Response, StatusCode, Url, redirect};
use serde::Deserialize;
use speech::Completion;
use std::{
    fs::File,
    io::Read,
    process::{ExitCode, Stdio},
    time::Duration,
};
use tokio::{
    process::Command,
    time::{sleep, timeout},
};
use uuid::Uuid;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const LIMIT: usize = 524288;
#[derive(Debug)]
struct LostLease;
impl std::fmt::Display for LostLease {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Worker lost its lease")
    }
}
impl std::error::Error for LostLease {}

struct Worker {
    server: Url,
    token: String,
    http: Client,
    language: Option<language::Language>,
}
#[derive(Deserialize)]
struct Job {
    id: Uuid,
    lease: Uuid,
    kind: String,
    prompt: Option<String>,
    speech_version: Option<u8>,
    #[serde(default)]
    diarise: bool,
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
    if text.contains('\0') {
        return Err("Invalid worker result".into());
    }
    Ok(text)
}
async fn command(mut cmd: Command) -> Result<()> {
    // Cancellation drops the status future and terminates its child.
    let status = timeout(
        Duration::from_secs(6 * 3600),
        cmd.env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .status(),
    )
    .await??;
    if !status.success() {
        return Err("Decoder failed".into());
    }
    Ok(())
}

// A revoked worker or expired lease must not report a failed job. Another
// worker may already be processing the replacement lease.
fn refused(status: StatusCode) -> bool {
    matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN)
}

fn transient(status: StatusCode) -> bool {
    status.is_server_error()
        || matches!(
            status,
            StatusCode::TOO_MANY_REQUESTS | StatusCode::REQUEST_TIMEOUT
        )
}

// Only an idempotent exchange on a single lease can be retried. A claim,
// a prompt or an unauthorised request must never be replayed.
async fn send(request: RequestBuilder) -> Result<Response> {
    for delay in [0, 1, 2] {
        sleep(Duration::from_secs(delay)).await;
        let sent = request
            .try_clone()
            .ok_or("Missing request body")?
            .timeout(Duration::from_secs(20))
            .send()
            .await;
        match sent {
            Ok(reply) if reply.status().is_success() => return Ok(reply),
            Ok(reply) if refused(reply.status()) => return Err(LostLease.into()),
            Ok(reply) if transient(reply.status()) => continue,
            Err(e) if e.is_timeout() || e.is_connect() || e.is_request() => continue,
            _ => return Err("Lease refused".into()),
        }
    }
    Err("Lease unavailable".into())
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
            language: language::Language::load()?,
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
    async fn heartbeat(&self, job: &Job, phase: Option<&str>) -> Result<()> {
        let req = self.request(job, "heartbeat")?;
        send(match phase {
            Some(name) => req.header("Job-Phase", name),
            None => req,
        })
        .await
        .map_err(|_| LostLease)?;
        Ok(())
    }

    async fn speech(&self, job: &Job) -> Result<Completion> {
        let model = job.model()?;
        let diariser = job
            .diarise
            .then(|| plan::diariser().ok_or("Missing diariser"))
            .transpose()?;
        let window = job.window()?;
        let dir = tempfile::tempdir()?;
        let input = dir.path().join("recording");
        let wave = dir.path().join("audio.wav");
        let result = dir.path().join("words");
        let (format, upload) =
            timeout(Duration::from_secs(7200), self.download(job, &input)).await??;
        self.heartbeat(job, Some("preparing")).await?;
        if let Some(format) = format {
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
            command(ff).await?;
            tokio::fs::remove_file(input).await?;
        } else {
            // Canonical PCM clips already have exactly the decoder format.
            tokio::fs::rename(input, &wave).await?;
        }
        self.heartbeat(job, Some("transcribing")).await?;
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
        command(whisper).await?;
        let turns = if let Some(program) = diariser {
            let output = dir.path().join("turns.json");
            let mut adapter = Command::new(program);
            adapter.arg(&wave).arg(&output);
            command(adapter).await?;
            Some(output)
        } else {
            None
        };
        tokio::task::spawn_blocking(move || {
            let _keep_staging = dir;
            let text = read_limited(File::open(result.with_extension("txt"))?)?;
            let mut speech =
                upload.and_then(|id| speech::read(&result.with_extension("json"), id, &text));
            // Turn and decoder times share the clip clock until this point.
            if let (Some(path), Some(detail)) = (turns, speech.as_mut()) {
                detail.attribute(&path)?;
            }
            let speech = speech.and_then(|s| s.rebase(window));
            Ok(Completion::new(text, speech))
        })
        .await?
    }
    async fn once(&self) -> Result<bool> {
        let job: Option<Job> = plan::offer(
            self.http.post(self.server.join("claim")?),
            self.language.as_ref(),
        )
        .bearer_auth(&self.token)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
        let Some(job) = job else { return Ok(false) };
        // Keep the renewals active across *all* blocking stages, including
        // audio transfer and an Ollama reply. A lost lease drops the job.
        let renew = async {
            loop {
                sleep(Duration::from_secs(30)).await;
                if self.heartbeat(&job, None).await.is_err() {
                    break;
                }
            }
        };
        let work = async {
            match job.kind.as_str() {
                "whisper" | "rewhisper" => self.speech(&job).await,
                "llm" => self.llm(&job).await,
                _ => Err("Unknown capability".into()),
            }
        };
        let result = tokio::select! {
            biased;
            () = renew => return Err(LostLease.into()),
            result = work => result,
        };
        if result.as_ref().is_err_and(|e| e.is::<LostLease>()) {
            return Err(LostLease.into());
        }
        let success = result.is_ok();
        let body = result.unwrap_or_default().body(8 * 1024 * 1024)?;
        send(
            self.request(&job, "complete")?
                .header("Content-Type", "application/json")
                .body(body),
        )
        .await?;
        if success {
            Ok(true)
        } else {
            Err("Worker job failed".into())
        }
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    if let Err(error) = env::init("worker") {
        eprintln!("{error}");
        return ExitCode::FAILURE;
    }
    let command = std::env::args().nth(1);
    if command.as_deref() == Some("--print-config") {
        println!("{}", env::report("worker"));
        return ExitCode::SUCCESS;
    }
    let Ok(worker) = Worker::new() else {
        eprintln!("Check PWQ_SERVER_URL, PWQ_WORKER_TOKEN and the language model configuration.");
        return ExitCode::FAILURE;
    };
    if command.as_deref() == Some("--check-config") {
        println!("Worker configuration valid. No jobs claimed.");
        return ExitCode::SUCCESS;
    }
    let once = command.as_deref() == Some("--once");
    #[cfg(unix)]
    let Ok(mut term) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
    else {
        eprintln!("Could not listen for worker shutdown.");
        return ExitCode::FAILURE;
    };
    let shutdown = async {
        #[cfg(unix)]
        tokio::select! {
            _ = term.recv() => (),
            _ = tokio::signal::ctrl_c() => (),
        }
        #[cfg(not(unix))]
        {
            let _ = tokio::signal::ctrl_c().await;
        }
    };
    tokio::pin!(shutdown);
    loop {
        let started = std::cell::Cell::new(false);
        let work = async {
            started.set(true);
            worker.once().await
        };
        tokio::pin!(work);
        let result = tokio::select! {
            biased;
            () = &mut shutdown => {
                if !started.get() {
                    return ExitCode::SUCCESS;
                }
                // Preserve heartbeats and the single completion path. If the
                // deadline wins, drop the work and let the server expire its
                // lease. Never guess whether an interrupted receipt committed.
                eprintln!("Worker draining.");
                return match timeout(Duration::from_secs(30), work).await {
                    Ok(Ok(_)) => ExitCode::SUCCESS,
                    Ok(Err(_)) => ExitCode::FAILURE,
                    Err(_) => {
                        eprintln!("Worker drain timed out. Check the job receipt before retrying.");
                        ExitCode::FAILURE
                    }
                };
            }
            result = &mut work => result,
        };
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
            tokio::select! {
                biased;
                () = &mut shutdown => return ExitCode::SUCCESS,
                () = sleep(Duration::from_secs(5)) => (),
            }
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
    fn unusable_output_is_never_submitted() {
        assert!(read_limited("Story\0fragment".as_bytes()).is_err());
        assert!(read_limited(std::io::repeat(65)).is_err());
    }
}
