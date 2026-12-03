use std::convert::Infallible;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use axum::extract::State;
use axum::http::{header, StatusCode, Uri};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use rust_embed::RustEmbed;
use serde::Serialize;
use tokio::sync::{broadcast, RwLock};
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::{Stream, StreamExt};
use tower_http::cors::CorsLayer;
use tower_http::trace::TraceLayer;

use crate::agent;
use crate::hotspots::HotspotReport;
use crate::jvm;

#[derive(Clone)]
pub struct AppState {
    jcmd: PathBuf,
    pid: u32,
    top: usize,
    latest: Arc<RwLock<Option<AgentFrame>>>,
    tx: broadcast::Sender<AgentFrame>,
}

#[derive(Clone, Serialize)]
pub struct AgentFrame {
    pub tick: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub report: HotspotReport,
}

#[derive(RustEmbed)]
#[folder = "web/"]
struct WebAssets;

pub async fn run(
    jcmd: PathBuf,
    pid: u32,
    port: u16,
    interval: Duration,
    top: usize,
) -> Result<()> {
    let (tx, _) = broadcast::channel::<AgentFrame>(32);
    let state = AppState {
        jcmd: jcmd.clone(),
        pid,
        top,
        latest: Arc::new(RwLock::new(None)),
        tx: tx.clone(),
    };

    spawn_sampler(state.clone(), interval);

    let app = Router::new()
        .route("/api/processes", get(api_processes))
        .route("/api/meta", get(api_meta))
        .route("/api/snapshot", get(api_snapshot))
        .route("/api/stream", get(api_stream))
        .fallback(static_handler)
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
        .with_state(state);

    let addr = format!("127.0.0.1:{port}");
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .with_context(|| format!("bind {addr}"))?;

    eprintln!(
        "jmd dashboard → http://{addr}/  (profiling JVM pid {pid}, every {:?})",
        interval
    );

    axum::serve(listener, app).await.context("http server")?;
    Ok(())
}

fn spawn_sampler(state: AppState, interval: Duration) {
    tokio::spawn(async move {
        let mut tick: u32 = 0;
        let mut prev = None;

        loop {
            tick += 1;
            let jcmd = state.jcmd.clone();
            let pid = state.pid;
            let top = state.top;
            let prev_for_sample = prev.clone();

            let sample = tokio::task::spawn_blocking(move || {
                agent::sample_once(&jcmd, pid, top, prev_for_sample.as_ref())
            })
            .await;

            let frame = match sample {
                Ok(Ok((snap, report))) => {
                    prev = Some(snap);
                    AgentFrame {
                        tick,
                        error: None,
                        report,
                    }
                }
                Ok(Err(e)) => AgentFrame {
                    tick,
                    error: Some(e.to_string()),
                    report: empty_report(state.pid),
                },
                Err(e) => AgentFrame {
                    tick,
                    error: Some(e.to_string()),
                    report: empty_report(state.pid),
                },
            };

            {
                let mut guard = state.latest.write().await;
                *guard = Some(frame.clone());
            }
            let _ = state.tx.send(frame);
            tokio::time::sleep(interval).await;
        }
    });
}

fn empty_report(pid: u32) -> HotspotReport {
    use chrono::Utc;
    crate::hotspots::HotspotReport {
        pid,
        sampled_at: Utc::now(),
        total_bytes: 0,
        total_instances: 0,
        top_by_bytes: Vec::new(),
        growers: Vec::new(),
    }
}

async fn api_meta(State(state): State<AppState>) -> impl IntoResponse {
    #[derive(Serialize)]
    struct Meta {
        pid: u32,
        top: usize,
    }
    axum::Json(Meta {
        pid: state.pid,
        top: state.top,
    })
}

async fn api_processes(State(state): State<AppState>) -> Result<impl IntoResponse, ApiError> {
    let jcmd = state.jcmd.clone();
    let list = tokio::task::spawn_blocking(move || jvm::list_processes(&jcmd))
        .await
        .map_err(|e| ApiError(e.to_string()))?
        .map_err(|e| ApiError(e.to_string()))?;
    Ok(axum::Json(list))
}

async fn api_snapshot(State(state): State<AppState>) -> impl IntoResponse {
    let guard = state.latest.read().await;
    match &*guard {
        Some(frame) => (StatusCode::OK, axum::Json(frame.clone())).into_response(),
        None => (
            StatusCode::ACCEPTED,
            axum::Json(serde_json::json!({ "status": "waiting_for_first_sample" })),
        )
            .into_response(),
    }
}

async fn api_stream(
    State(state): State<AppState>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let rx = state.tx.subscribe();
    let initial = state.latest.read().await.clone();

    let stream = async_stream::stream! {
        if let Some(frame) = initial {
            if let Ok(json) = serde_json::to_string(&frame) {
                yield Ok(Event::default().event("hotspot").data(json));
            }
        }
        let mut broadcast = BroadcastStream::new(rx);
        while let Some(Ok(frame)) = broadcast.next().await {
            if let Ok(json) = serde_json::to_string(&frame) {
                yield Ok(Event::default().event("hotspot").data(json));
            }
        }
    };

    Sse::new(stream).keep_alive(KeepAlive::default())
}

struct ApiError(String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            axum::Json(serde_json::json!({ "error": self.0 })),
        )
            .into_response()
    }
}

async fn static_handler(uri: Uri) -> impl IntoResponse {
    let path = uri.path().trim_start_matches('/');
    let file = if path.is_empty() { "index.html" } else { path };

    match WebAssets::get(file) {
        Some(content) => {
            let mime = mime_guess::from_path(file).first_or_octet_stream();
            Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, mime.as_ref())
                .header(header::CACHE_CONTROL, "no-cache")
                .body(axum::body::Body::from(content.data.into_owned()))
                .unwrap()
        }
        None => {
            if path != "index.html" {
                if let Some(index) = WebAssets::get("index.html") {
                    return Response::builder()
                        .status(StatusCode::OK)
                        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
                        .body(axum::body::Body::from(index.data.into_owned()))
                        .unwrap();
                }
            }
            StatusCode::NOT_FOUND.into_response()
        }
    }
}