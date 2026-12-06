//! Endpoints for data from this machine: the local gateway's sandbox metrics
//! and its logs.

use axum::{
    Json, Router,
    extract::{Query, State},
    http::StatusCode,
    routing::get,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    error::{ApiError, ApiResult},
    local::metrics::{Filter, SourceKind, Workload},
    state::AppState,
    validate,
};

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/local/workloads", get(workloads)).route("/api/local/gateway-log", get(gateway_log))
}

#[derive(Serialize)]
struct Workloads {
    source: SourceKind,
    workloads: Vec<Workload>,
}

/// Every workload of the configured metrics source, narrowed by `?workspace=`
/// and `?sandbox=` to what the caller shows.
async fn workloads(State(s): State<AppState>, Query(filter): Query<Filter>) -> ApiResult<Json<Workloads>> {
    let source =
        s.metrics.as_ref().ok_or_else(|| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "docker CLI not available"))?;
    let all = source.workloads().await.map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, e))?;
    Ok(Json(Workloads { source: source.kind(), workloads: filter.apply(all) }))
}

#[derive(Deserialize)]
struct LogQuery {
    n: Option<String>,
}

async fn gateway_log(State(s): State<AppState>, Query(q): Query<LogQuery>) -> Json<Value> {
    let n = validate::clamp(q.n.as_deref(), 300, 1, 5000) as usize;
    let lines = s.gateway_logs.tail(n).await;
    Json(json!({ "dir": s.gateway_logs.describe(), "lines": lines }))
}
