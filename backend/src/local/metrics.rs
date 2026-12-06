//! Resource figures for the local gateway's sandboxes, behind one interface
//! with an implementation per source: the local Docker engine
//! ([`super::docker`]) or a compute driver's metrics endpoint
//! ([`super::http_metrics`]). Exactly one is configured
//! (`--metrics-source`).
//!
//! A source returns every workload it knows about; handlers narrow the list
//! to what each caller needs with a [`Filter`].

use futures::future::BoxFuture;
use serde::{Deserialize, Serialize};

/// Where the figures come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind {
    /// OpenShell-managed containers on the local Docker engine.
    Docker,
    /// A compute driver's sandbox metrics stream (server-sent events over HTTP),
    /// such as the Firecracker driver's.
    Http,
}

/// One unit of compute behind a sandbox (a container, or a VM) and its live
/// figures, as numbers; the frontend formats them. A figure the source does
/// not have is absent.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Workload {
    pub id: String,
    pub name: String,
    pub image: String,
    pub state: String,
    pub status: String,
    pub sandbox: String,
    /// The sandbox's workspace.
    pub workspace: String,
    pub role: String,
    /// Percent of one host core.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cpu_percent: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_limit_bytes: Option<u64>,
    /// Bytes received and sent: the container's network, or for a VM all its
    /// vsock traffic with the host (see the source's documentation).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub net_rx_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub net_tx_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub block_read_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub block_write_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pids: Option<u64>,
    /// Host space allocated to the workload's disk, and the disk's size.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disk_allocated_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disk_size_bytes: Option<u64>,
}

/// A source of local sandbox metrics.
pub trait MetricsSource: Send + Sync {
    fn kind(&self) -> SourceKind;

    /// Every workload the source knows about, with its latest figures.
    fn workloads(&self) -> BoxFuture<'_, Result<Vec<Workload>, String>>;
}

/// What one caller wants: all workloads, or those of one workspace and/or
/// sandbox.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Filter {
    pub workspace: Option<String>,
    pub sandbox: Option<String>,
}

impl Filter {
    pub fn apply(&self, workloads: Vec<Workload>) -> Vec<Workload> {
        let wanted = |want: &Option<String>, have: &str| want.as_deref().is_none_or(|w| w.is_empty() || w == have);
        workloads
            .into_iter()
            // A workload whose workspace is unknown (an older gateway's container) matches any.
            .filter(|w| {
                (w.workspace.is_empty() || wanted(&self.workspace, &w.workspace)) && wanted(&self.sandbox, &w.sandbox)
            })
            .collect()
    }
}

/// A size as `docker stats` prints one (`0B`, `1.2kB`, `10.5MiB`, `1.944GiB`),
/// in bytes. Decimal (`kB`, `MB`) and binary (`KiB`, `MiB`) units are both used.
pub fn parse_size(text: &str) -> Option<u64> {
    let text = text.trim();
    let split = text.find(|c: char| c.is_ascii_alphabetic())?;
    let (number, unit) = text.split_at(split);
    let number: f64 = number.trim().parse().ok()?;
    let scale: f64 = match unit.trim() {
        "B" => 1.0,
        "kB" | "KB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        "TB" => 1e12,
        "KiB" => 1024.0,
        "MiB" => 1024.0 * 1024.0,
        "GiB" => 1024.0 * 1024.0 * 1024.0,
        "TiB" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    let bytes = (number * scale).round();
    // Sizes are far below 2^53; anything else is not a size.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    (bytes.is_finite() && bytes >= 0.0).then_some(bytes as u64)
}

/// Both sides of a `docker stats` pair such as `10MiB / 1GiB`.
pub fn parse_size_pair(text: &str) -> (Option<u64>, Option<u64>) {
    match text.split_once('/') {
        Some((a, b)) => (parse_size(a), parse_size(b)),
        None => (parse_size(text), None),
    }
}

/// A `docker stats` percentage such as `1.50%`.
pub fn parse_percent(text: &str) -> Option<f64> {
    text.trim().strip_suffix('%')?.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workload(workspace: &str, sandbox: &str) -> Workload {
        Workload {
            id: format!("{workspace}/{sandbox}"),
            workspace: workspace.into(),
            sandbox: sandbox.into(),
            ..Workload::default()
        }
    }

    #[test]
    fn a_filter_narrows_by_workspace_and_sandbox() {
        let all = vec![workload("team", "a"), workload("team", "b"), workload("other", "a")];
        let ids = |f: Filter| f.apply(all.clone()).into_iter().map(|w| w.id).collect::<Vec<_>>();
        assert_eq!(ids(Filter::default()).len(), 3);
        assert_eq!(ids(Filter { workspace: Some("team".into()), sandbox: None }), ["team/a", "team/b"]);
        assert_eq!(ids(Filter { workspace: Some("other".into()), sandbox: Some("a".into()) }), ["other/a"]);
        assert_eq!(ids(Filter { workspace: Some(String::new()), sandbox: Some("a".into()) }), ["team/a", "other/a"]);

        // Containers of older gateways carry no workspace: they are not hidden by one.
        let unlabelled =
            Filter { workspace: Some("team".into()), sandbox: Some("a".into()) }.apply(vec![workload("", "a")]);
        assert_eq!(unlabelled.len(), 1);
    }

    #[test]
    fn docker_sizes_and_percentages_are_read() {
        assert_eq!(parse_size("0B"), Some(0));
        assert_eq!(parse_size("1.2kB"), Some(1_200));
        assert_eq!(parse_size(" 10.5MiB "), Some(11_010_048));
        assert_eq!(parse_size("2GiB"), Some(2 * 1024 * 1024 * 1024));
        assert_eq!(parse_size("5MB"), Some(5_000_000));
        assert_eq!(parse_size("--"), None);
        assert_eq!(parse_size("12 parsecs"), None);
        assert_eq!(parse_size_pair("10MiB / 1GiB"), (Some(10 * 1024 * 1024), Some(1024 * 1024 * 1024)));
        assert_eq!(parse_size_pair("648B / 0B"), (Some(648), Some(0)));
        assert_eq!(parse_percent("1.50%"), Some(1.5));
        assert_eq!(parse_percent("--"), None);
    }
}
