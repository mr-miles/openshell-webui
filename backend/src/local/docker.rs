//! OpenShell-managed containers on the local Docker engine, with live stats.

use std::{collections::HashMap, path::Path};

use futures::future::BoxFuture;
use serde::Deserialize;

use super::{
    command,
    metrics::{MetricsSource, SourceKind, Workload, parse_percent, parse_size_pair},
};

const MANAGED_FILTER: &str = "label=openshell.ai/managed-by=openshell";

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct PsLine {
    #[serde(rename = "ID")]
    id: String,
    names: String,
    image: String,
    state: String,
    status: String,
    labels: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct StatsLine {
    #[serde(rename = "ID")]
    id: String,
    #[serde(rename = "CPUPerc")]
    cpu_perc: String,
    mem_usage: String,
    #[serde(rename = "NetIO")]
    net_io: String,
    #[serde(rename = "BlockIO", default)]
    block_io: String,
    #[serde(rename = "PIDs")]
    pids: String,
}

/// The local Docker CLI, pointed at the same engine as the local gateway.
#[derive(Debug, Clone, Default)]
pub struct Docker {
    /// `DOCKER_HOST` for the CLI when the WebUI's own environment has none.
    host: Option<String>,
}

impl Docker {
    /// Returns `None` when the docker CLI is not installed. Without a
    /// `DOCKER_HOST` in the environment, uses the one from the gateway's
    /// `gateway.env` in the CLI config directory.
    pub fn detect(config_dir: &Path) -> Option<Self> {
        if !command::exists("docker") {
            return None;
        }
        let host = match std::env::var("DOCKER_HOST") {
            Ok(h) if !h.is_empty() => None,
            _ => std::fs::read_to_string(config_dir.join("gateway.env")).ok().and_then(|env| docker_host(&env)),
        };
        Some(Self { host })
    }

    async fn run(&self, args: &[&str]) -> Result<String, String> {
        match &self.host {
            Some(host) => command::output_with_env("docker", args, &[("DOCKER_HOST", host)]).await,
            None => command::output("docker", args).await,
        }
    }

    /// Lists managed containers and adds stats for the running ones.
    pub async fn containers(&self) -> Result<Vec<Workload>, String> {
        let ps = self.run(&["ps", "-a", "--filter", MANAGED_FILTER, "--format", "{{json .}}"]).await?;
        let mut list = parse_ps(&ps);
        let running: Vec<&str> = list.iter().filter(|c| c.state == "running").map(|c| c.id.as_str()).collect();
        if !running.is_empty() {
            let mut args = vec!["stats", "--no-stream", "--format", "{{json .}}"];
            args.extend(running);
            if let Ok(stats) = self.run(&args).await {
                apply_stats(&mut list, &stats);
            }
        }
        Ok(list)
    }
}

impl MetricsSource for Docker {
    fn kind(&self) -> SourceKind {
        SourceKind::Docker
    }

    fn workloads(&self) -> BoxFuture<'_, Result<Vec<Workload>, String>> {
        Box::pin(self.containers())
    }
}

fn docker_host(env_file: &str) -> Option<String> {
    env_file
        .lines()
        .find_map(|l| l.trim().strip_prefix("DOCKER_HOST="))
        .map(|v| v.trim_matches(['"', '\'']).to_owned())
        .filter(|v| !v.is_empty())
}

fn parse_ps(out: &str) -> Vec<Workload> {
    out.lines()
        .filter_map(|l| serde_json::from_str::<PsLine>(l).ok())
        .map(|p| {
            let labels = parse_labels(&p.labels);
            Workload {
                sandbox: labels.get("openshell.ai/sandbox-name").cloned().unwrap_or_default(),
                workspace: labels.get("openshell.ai/sandbox-namespace").cloned().unwrap_or_default(),
                role: labels.get("openshell.ai/isolation-role").cloned().unwrap_or_default(),
                id: p.id,
                name: p.names,
                image: p.image,
                state: p.state,
                status: p.status,
                ..Workload::default()
            }
        })
        .collect()
}

fn apply_stats(list: &mut [Workload], out: &str) {
    let stats: HashMap<String, StatsLine> =
        out.lines().filter_map(|l| serde_json::from_str::<StatsLine>(l).ok()).map(|s| (s.id.clone(), s)).collect();
    for c in list.iter_mut() {
        // `docker stats` prints short IDs; `docker ps` may too.
        if let Some(s) =
            stats.iter().find(|(id, _)| c.id.starts_with(id.as_str()) || id.starts_with(&c.id)).map(|(_, s)| s)
        {
            c.cpu_percent = parse_percent(&s.cpu_perc);
            (c.memory_bytes, c.memory_limit_bytes) = parse_size_pair(&s.mem_usage);
            (c.net_rx_bytes, c.net_tx_bytes) = parse_size_pair(&s.net_io);
            (c.block_read_bytes, c.block_write_bytes) = parse_size_pair(&s.block_io);
            c.pids = s.pids.trim().parse().ok();
        }
    }
}

fn parse_labels(s: &str) -> HashMap<String, String> {
    s.split(',').filter_map(|kv| kv.split_once('=')).map(|(k, v)| (k.to_owned(), v.to_owned())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_docker_host_from_gateway_env() {
        assert_eq!(
            docker_host("A=1\nDOCKER_HOST=\"unix:///run/docker.sock\"\n"),
            Some("unix:///run/docker.sock".into())
        );
        assert_eq!(docker_host("A=1"), None);
    }

    #[test]
    fn parses_ps_and_stats() {
        let ps = r#"{"ID":"abc123","Names":"sb-demo","Image":"ubuntu","State":"running","Status":"Up 2h","Labels":"openshell.ai/sandbox-name=demo,openshell.ai/sandbox-namespace=team,openshell.ai/isolation-role=workload"}
{"ID":"def456","Names":"sb-old","Image":"ubuntu","State":"exited","Status":"Exited","Labels":""}
garbage"#;
        let mut list = parse_ps(ps);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].sandbox, "demo");
        assert_eq!(list[0].role, "workload");
        assert_eq!(list[0].workspace, "team");

        apply_stats(
            &mut list,
            r#"{"ID":"abc123","CPUPerc":"1.5%","MemUsage":"10MiB / 1GiB","MemPerc":"1%","NetIO":"1kB / 2kB","BlockIO":"3MB / 0B","PIDs":"7"}"#,
        );
        assert_eq!(list[0].cpu_percent, Some(1.5));
        assert_eq!((list[0].memory_bytes, list[0].memory_limit_bytes), (Some(10 << 20), Some(1 << 30)));
        assert_eq!((list[0].net_rx_bytes, list[0].net_tx_bytes), (Some(1_000), Some(2_000)));
        assert_eq!((list[0].block_read_bytes, list[0].block_write_bytes), (Some(3_000_000), Some(0)));
        assert_eq!(list[0].pids, Some(7));
        assert_eq!(list[1].cpu_percent, None);
        let json = serde_json::to_value(&list[0]).unwrap();
        assert_eq!(json["memoryLimitBytes"], 1 << 30);
        assert!(serde_json::to_value(&list[1]).unwrap().get("cpuPercent").is_none());
    }
}
