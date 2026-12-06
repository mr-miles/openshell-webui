//! Command-line flags (each also settable through an environment variable).

use std::{net::SocketAddr, path::PathBuf, time::Duration};

use clap::{ArgAction, Parser, builder::BoolishValueParser};
use url::Url;

use crate::local::metrics::SourceKind;

#[derive(Debug, Clone, Parser)]
#[command(name = "openshell-webui", version, about = "Local web UI for OpenShell gateways")]
pub struct Config {
    /// Listen address. Keep it on loopback: the WebUI has no login.
    #[arg(long, env = "OPENSHELL_UI_ADDR", default_value = "127.0.0.1:8787")]
    pub addr: SocketAddr,

    /// Open the UI in the default browser after start.
    #[arg(long)]
    pub open: bool,

    /// Refuse every action that changes state. The variable takes true/false, 1/0, yes/no or on/off.
    #[arg(long, env = "OPENSHELL_UI_READ_ONLY", action = ArgAction::SetTrue, value_parser = BoolishValueParser::new())]
    pub read_only: bool,

    /// JSON-lines file that records every write action
    /// [default: $XDG_STATE_HOME/openshell-ui/audit.jsonl].
    #[arg(long, env = "OPENSHELL_UI_AUDIT_LOG")]
    pub audit_log: Option<PathBuf>,

    /// Directory with openshell-gateway.{out,err}.log of the local gateway
    /// [default: Homebrew log directory, else the systemd journal].
    #[arg(long, env = "OPENSHELL_UI_GATEWAY_LOG_DIR")]
    pub gateway_log_dir: Option<PathBuf>,

    /// Extra Host header values to accept, e.g. behind a reverse proxy.
    #[arg(long, env = "OPENSHELL_UI_ALLOWED_HOSTS", value_delimiter = ',')]
    pub allowed_host: Vec<String>,

    /// Timeout for one gateway call, in seconds.
    #[arg(long, env = "OPENSHELL_UI_TIMEOUT", default_value_t = 20)]
    pub timeout_secs: u64,

    /// Never ask GitHub for the latest release (the sidebar's update notice).
    #[arg(long, env = "OPENSHELL_UI_NO_UPDATE_CHECK", action = ArgAction::SetTrue, value_parser = BoolishValueParser::new())]
    pub no_update_check: bool,

    /// Where the local gateway's sandbox metrics come from: `docker` (the local Docker
    /// engine's containers) or `http` (a compute driver's metrics stream, at `--metrics-url`).
    #[arg(long, env = "OPENSHELL_UI_METRICS_SOURCE", value_enum, default_value_t = SourceKind::Docker)]
    pub metrics_source: SourceKind,

    /// URL of a compute driver's sandbox metrics stream (server-sent events), for
    /// `--metrics-source http`, e.g. `http://127.0.0.1:9620/v1/sandboxes/metrics`.
    #[arg(long, env = "OPENSHELL_UI_METRICS_URL")]
    pub metrics_url: Option<Url>,
}

impl Config {
    /// Exactly one metrics source: `http` needs a URL, and `docker` takes none.
    pub fn check_metrics(&self) -> Result<(), String> {
        match (self.metrics_source, &self.metrics_url) {
            (SourceKind::Http, None) => Err("--metrics-source http needs --metrics-url".into()),
            (SourceKind::Docker, Some(_)) => Err("--metrics-url is used only with --metrics-source http".into()),
            _ => Ok(()),
        }
    }

    pub fn timeout(&self) -> Duration {
        Duration::from_secs(self.timeout_secs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Config {
        Config::try_parse_from(std::iter::once("openshell-webui").chain(args.iter().copied())).unwrap()
    }

    #[test]
    fn exactly_one_metrics_source_is_configured() {
        assert_eq!(parse(&[]).metrics_source, SourceKind::Docker);
        assert!(parse(&[]).check_metrics().is_ok());

        let http = parse(&["--metrics-source", "http", "--metrics-url", "http://127.0.0.1:9620/v1/sandboxes/metrics"]);
        assert_eq!(http.metrics_source, SourceKind::Http);
        assert!(http.check_metrics().is_ok());

        let missing = parse(&["--metrics-source", "http"]).check_metrics().unwrap_err();
        assert!(missing.contains("--metrics-url"), "{missing}");
        let stray = parse(&["--metrics-url", "http://127.0.0.1:9620/"]).check_metrics().unwrap_err();
        assert!(stray.contains("--metrics-source http"), "{stray}");
    }
}
