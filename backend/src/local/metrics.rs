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
/// figures, formatted for display. A figure the source does not have is empty.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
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
    #[serde(skip_serializing_if = "String::is_empty")]
    pub cpu: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub mem: String,
    #[serde(rename = "memPerc", skip_serializing_if = "String::is_empty")]
    pub mem_perc: String,
    #[serde(rename = "netIO", skip_serializing_if = "String::is_empty")]
    pub net_io: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub pids: String,
    /// Disk used and its size, where the source knows them.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub disk: String,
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

/// `bytes` with binary units, as `docker stats` shows memory: `512MiB`, `1.5GiB`.
pub fn binary_bytes(bytes: u64) -> String {
    scaled(bytes, 1024.0, &["B", "KiB", "MiB", "GiB", "TiB"])
}

/// `bytes` with decimal units, as `docker stats` shows network I/O: `1.2kB`, `3MB`.
pub fn decimal_bytes(bytes: u64) -> String {
    scaled(bytes, 1000.0, &["B", "kB", "MB", "GB", "TB"])
}

#[allow(clippy::cast_precision_loss)] // display only
fn scaled(bytes: u64, step: f64, units: &[&str]) -> String {
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= step && unit + 1 < units.len() {
        value /= step;
        unit += 1;
    }
    let text = if unit == 0 || value >= 100.0 { format!("{value:.0}") } else { format!("{value:.1}") };
    format!("{}{}", text.strip_suffix(".0").unwrap_or(&text), units[unit])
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
    fn bytes_are_shown_as_docker_shows_them() {
        assert_eq!(binary_bytes(0), "0B");
        assert_eq!(binary_bytes(512 * 1024 * 1024), "512MiB");
        assert_eq!(binary_bytes(3 * 1024 * 1024 * 1024 / 2), "1.5GiB");
        assert_eq!(binary_bytes(2 * 1024 * 1024 * 1024), "2GiB");
        assert_eq!(decimal_bytes(1_234), "1.2kB");
        assert_eq!(decimal_bytes(5_000_000), "5MB");
        assert_eq!(decimal_bytes(999), "999B");
    }
}
