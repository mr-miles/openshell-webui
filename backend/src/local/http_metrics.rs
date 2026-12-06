//! Sandbox metrics from a compute driver's metrics endpoint: a stream of
//! server-sent events, each holding every sandbox the driver knows about (the
//! Firecracker driver's `GET /v1/sandboxes/metrics`).
//!
//! One background task keeps the stream open and remembers the latest
//! reading; requests are answered from it, so any number of browser tabs cost
//! the driver one connection. A dropped stream is reopened after a pause that
//! grows up to [`MAX_BACKOFF`]. A reading older than [`STALE_AFTER`] is not
//! served: callers see why the stream is down instead of old figures.

use std::{
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use futures::future::BoxFuture;
use serde::Deserialize;
use url::Url;

use super::metrics::{MetricsSource, SourceKind, Workload, binary_bytes, decimal_bytes};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// The driver sends a reading every few seconds and keep-alives in between;
/// a stream silent for this long is reopened.
const IDLE_TIMEOUT: Duration = Duration::from_secs(30);
const MIN_BACKOFF: Duration = Duration::from_secs(1);
const MAX_BACKOFF: Duration = Duration::from_secs(30);
/// Readings older than this are not served.
pub const STALE_AFTER: Duration = Duration::from_secs(20);

/// One `metrics` event from the driver. Unknown fields are ignored.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Reading {
    #[serde(default)]
    pub sandboxes: Vec<SandboxMetrics>,
}

/// One sandbox in a reading. Figures the driver could not measure are absent.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct SandboxMetrics {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub workspace: String,
    #[serde(default)]
    pub state: String,
    pub vcpus: Option<u32>,
    pub cpu_percent: Option<f64>,
    pub memory_bytes: Option<u64>,
    pub memory_limit_bytes: Option<u64>,
    pub disk_used_bytes: Option<u64>,
    pub disk_size_bytes: Option<u64>,
    pub network_rx_bytes: Option<u64>,
    pub network_tx_bytes: Option<u64>,
    pub uptime_secs: Option<u64>,
}

#[derive(Debug, Default)]
struct Latest {
    reading: Option<(Instant, Reading)>,
    error: Option<String>,
}

/// The metrics stream at `url`, followed in the background.
pub struct HttpMetrics {
    url: Url,
    latest: Arc<Mutex<Latest>>,
}

impl HttpMetrics {
    /// Start following `url`. Needs a Tokio runtime.
    pub fn start(url: Url) -> Self {
        let latest = Arc::new(Mutex::new(Latest::default()));
        tokio::spawn(follow(url.clone(), latest.clone()));
        Self { url, latest }
    }

    fn current(&self, now: Instant) -> Result<Vec<Workload>, String> {
        let latest = self.latest.lock().unwrap_or_else(PoisonError::into_inner);
        match &latest.reading {
            Some((at, reading)) if now.duration_since(*at) <= STALE_AFTER => {
                Ok(reading.sandboxes.iter().map(workload).collect())
            }
            _ => Err(match &latest.error {
                Some(error) => format!("metrics stream {}: {error}", self.url),
                None => format!("no reading from the metrics stream {} yet", self.url),
            }),
        }
    }
}

impl MetricsSource for HttpMetrics {
    fn kind(&self) -> SourceKind {
        SourceKind::Http
    }

    fn workloads(&self) -> BoxFuture<'_, Result<Vec<Workload>, String>> {
        Box::pin(async move { self.current(Instant::now()) })
    }
}

async fn follow(url: Url, latest: Arc<Mutex<Latest>>) {
    let client = match reqwest::Client::builder().connect_timeout(CONNECT_TIMEOUT).build() {
        Ok(client) => client,
        Err(error) => {
            latest.lock().unwrap_or_else(PoisonError::into_inner).error = Some(error.to_string());
            return;
        }
    };
    let mut backoff = MIN_BACKOFF;
    loop {
        let error = match read_stream(&client, &url, &latest, &mut backoff).await {
            Ok(()) => "the stream ended".to_owned(),
            Err(error) => error,
        };
        tracing::debug!(%url, %error, "metrics stream closed; reopening");
        latest.lock().unwrap_or_else(PoisonError::into_inner).error = Some(error);
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(MAX_BACKOFF);
    }
}

/// Read one connection's events into `latest` until it ends. A connection
/// that delivers a reading resets `backoff`.
async fn read_stream(
    client: &reqwest::Client,
    url: &Url,
    latest: &Mutex<Latest>,
    backoff: &mut Duration,
) -> Result<(), String> {
    let mut response = client
        .get(url.clone())
        .header(http::header::ACCEPT, "text/event-stream")
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| e.without_url().to_string())?;
    let mut events = EventParser::default();
    loop {
        let chunk = tokio::time::timeout(IDLE_TIMEOUT, response.chunk())
            .await
            .map_err(|_| format!("no data for {}s", IDLE_TIMEOUT.as_secs()))?
            .map_err(|e| e.without_url().to_string())?;
        let Some(chunk) = chunk else { return Ok(()) };
        for event in events.feed(&chunk) {
            if event.name != "metrics" {
                continue;
            }
            match serde_json::from_str::<Reading>(&event.data) {
                Ok(reading) => {
                    let mut latest = latest.lock().unwrap_or_else(PoisonError::into_inner);
                    latest.reading = Some((Instant::now(), reading));
                    latest.error = None;
                    *backoff = MIN_BACKOFF;
                }
                Err(error) => return Err(format!("unreadable metrics event: {error}")),
            }
        }
    }
}

/// One server-sent event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseEvent {
    pub name: String,
    pub data: String,
}

/// Splits a `text/event-stream` body into events, across chunk boundaries.
#[derive(Debug, Default)]
pub struct EventParser {
    buffer: Vec<u8>,
    name: String,
    data: Vec<String>,
}

impl EventParser {
    /// Add `chunk` and return the events it completes.
    pub fn feed(&mut self, chunk: &[u8]) -> Vec<SseEvent> {
        self.buffer.extend_from_slice(chunk);
        let mut events = Vec::new();
        while let Some(end) = self.buffer.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = self.buffer.drain(..=end).collect();
            let line = String::from_utf8_lossy(&line);
            let line = line.trim_end_matches(['\n', '\r']);
            if line.is_empty() {
                if !self.data.is_empty() {
                    let name = std::mem::take(&mut self.name);
                    events.push(SseEvent {
                        name: if name.is_empty() { "message".to_owned() } else { name },
                        data: self.data.join("\n"),
                    });
                    self.data.clear();
                }
                self.name.clear();
                continue;
            }
            if line.starts_with(':') {
                continue; // a comment, such as a keep-alive
            }
            let (field, value) = line.split_once(':').unwrap_or((line, ""));
            let value = value.strip_prefix(' ').unwrap_or(value);
            match field {
                "event" => value.clone_into(&mut self.name),
                "data" => self.data.push(value.to_owned()),
                _ => {}
            }
        }
        events
    }
}

/// A driver's sandbox as a row: the sandbox's VM, with figures formatted the
/// way `docker stats` shows a container's.
pub fn workload(s: &SandboxMetrics) -> Workload {
    let both = |used: Option<u64>, total: Option<u64>| match (used, total) {
        (Some(used), Some(total)) => format!("{} / {}", binary_bytes(used), binary_bytes(total)),
        (Some(used), None) => binary_bytes(used),
        _ => String::new(),
    };
    #[allow(clippy::cast_precision_loss)] // display only
    let mem_perc = match (s.memory_bytes, s.memory_limit_bytes) {
        (Some(used), Some(limit)) if limit > 0 => format!("{:.1}%", used as f64 / limit as f64 * 100.0),
        _ => String::new(),
    };
    let net_io = match (s.network_rx_bytes, s.network_tx_bytes) {
        (Some(rx), Some(tx)) => format!("{} / {}", decimal_bytes(rx), decimal_bytes(tx)),
        _ => String::new(),
    };
    let status = match s.uptime_secs {
        Some(secs) if s.state == "running" => format!("Up {}", uptime(secs)),
        _ => s.state.clone(),
    };
    Workload {
        id: s.id.clone(),
        name: s.name.clone(),
        image: String::new(),
        state: s.state.clone(),
        status,
        sandbox: s.name.clone(),
        workspace: s.workspace.clone(),
        role: "vm".to_owned(),
        cpu: s.cpu_percent.map(|cpu| format!("{cpu:.1}%")).unwrap_or_default(),
        mem: both(s.memory_bytes, s.memory_limit_bytes),
        mem_perc,
        net_io,
        pids: String::new(),
        disk: both(s.disk_used_bytes, s.disk_size_bytes),
    }
}

fn uptime(secs: u64) -> String {
    match secs {
        0..60 => format!("{secs} seconds"),
        60..3600 => format!("{} minutes", secs / 60),
        3600..86_400 => format!("{} hours", secs / 3600),
        _ => format!("{} days", secs / 86_400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_are_split_across_chunks_and_comments_skipped() {
        let mut parser = EventParser::default();
        assert!(parser.feed(b"event: metr").is_empty());
        assert!(parser.feed(b"ics\ndata: {\"a\":").is_empty());
        let events = parser.feed(b"1}\r\n\r\n: keep-alive\n\ndata:x\ndata: y\n\n");
        assert_eq!(
            events,
            [
                SseEvent { name: "metrics".into(), data: "{\"a\":1}".into() },
                SseEvent { name: "message".into(), data: "x\ny".into() },
            ]
        );
    }

    fn running() -> SandboxMetrics {
        SandboxMetrics {
            id: "sb-1".into(),
            name: "demo".into(),
            workspace: "team".into(),
            state: "running".into(),
            vcpus: Some(2),
            cpu_percent: Some(12.5),
            memory_bytes: Some(512 * 1024 * 1024),
            memory_limit_bytes: Some(2 * 1024 * 1024 * 1024),
            disk_used_bytes: Some(1024 * 1024 * 1024),
            disk_size_bytes: Some(4 * 1024 * 1024 * 1024),
            network_rx_bytes: Some(5_000_000),
            network_tx_bytes: Some(1_200),
            uptime_secs: Some(7_200),
        }
    }

    #[test]
    fn a_running_sandbox_reads_like_a_docker_stats_row() {
        let w = workload(&running());
        assert_eq!((w.id.as_str(), w.sandbox.as_str(), w.workspace.as_str()), ("sb-1", "demo", "team"));
        assert_eq!((w.role.as_str(), w.state.as_str(), w.status.as_str()), ("vm", "running", "Up 2 hours"));
        assert_eq!(w.cpu, "12.5%");
        assert_eq!(w.mem, "512MiB / 2GiB");
        assert_eq!(w.mem_perc, "25.0%");
        assert_eq!(w.net_io, "5MB / 1.2kB");
        assert_eq!(w.disk, "1GiB / 4GiB");
        assert!(w.pids.is_empty());
    }

    #[test]
    fn a_stopped_sandbox_shows_only_what_is_known() {
        let w = workload(&SandboxMetrics {
            id: "sb-2".into(),
            name: "idle".into(),
            state: "stopped".into(),
            disk_used_bytes: Some(1024),
            disk_size_bytes: Some(4096),
            ..SandboxMetrics::default()
        });
        assert_eq!(w.status, "stopped");
        assert_eq!(w.disk, "1KiB / 4KiB");
        assert!(w.cpu.is_empty() && w.mem.is_empty() && w.net_io.is_empty());
    }

    #[test]
    fn readings_are_served_until_stale_and_errors_say_why() {
        let source =
            HttpMetrics { url: "http://127.0.0.1:9620/v1/sandboxes/metrics".parse().unwrap(), latest: Arc::default() };
        let now = Instant::now();
        let error = source.current(now).unwrap_err();
        assert!(error.contains("no reading"), "{error}");

        source.latest.lock().unwrap().reading = Some((now, Reading { sandboxes: vec![running()] }));
        assert_eq!(source.current(now).unwrap().len(), 1);

        source.latest.lock().unwrap().error = Some("connection refused".into());
        let later = now + STALE_AFTER + Duration::from_secs(1);
        let error = source.current(later).unwrap_err();
        assert!(error.contains("connection refused") && error.contains("127.0.0.1:9620"), "{error}");
    }

    #[test]
    fn unknown_fields_in_a_reading_are_ignored() {
        let reading: Reading = serde_json::from_str(
            r#"{"sampled_at_ms":1,"sandboxes":[{"id":"a","name":"n","workspace":"w","state":"running","future":1}]}"#,
        )
        .unwrap();
        assert_eq!(reading.sandboxes[0].cpu_percent, None);
    }

    #[tokio::test]
    async fn a_live_stream_is_followed() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = [0u8; 1024];
            let _ = socket.read(&mut request).await.unwrap();
            let body = "event: metrics\ndata: {\"sandboxes\":[{\"id\":\"sb-1\",\"name\":\"demo\",\"workspace\":\"w\",\"state\":\"running\"}]}\n\n";
            let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n";
            socket.write_all(format!("{head}{body}").as_bytes()).await.unwrap();
            tokio::time::sleep(Duration::from_secs(5)).await;
        });

        let source = HttpMetrics::start(format!("http://{addr}/v1/sandboxes/metrics").parse().unwrap());
        let deadline = Instant::now() + Duration::from_secs(5);
        let rows = loop {
            match source.workloads().await {
                Ok(rows) => break rows,
                Err(_) if Instant::now() < deadline => tokio::time::sleep(Duration::from_millis(20)).await,
                Err(error) => panic!("{error}"),
            }
        };
        assert_eq!(rows[0].sandbox, "demo");
    }
}
