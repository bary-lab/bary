use crate::protocol::{JsonRpcRequest, JsonRpcResponse, MCP_PROTOCOL_VERSION};
use crate::state::SharedEngine;
use crate::tools;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::net::SocketAddr;

/// Handles MCP JSON-RPC 2.0 protocol lifecycle, tools, and resources.
#[derive(Clone)]
pub struct McpDispatcher {
    shared: SharedEngine,
}

impl McpDispatcher {
    pub fn new(shared: SharedEngine) -> Self {
        Self { shared }
    }

    pub fn shared(&self) -> &SharedEngine {
        &self.shared
    }

    /// Handle one JSON-RPC request. Returns `None` for notifications (no `id`).
    pub fn handle_request(&self, req: JsonRpcRequest) -> Option<JsonRpcResponse> {
        let id = req.id.clone();

        // Notifications have no id and require no JSON-RPC response
        if req.method.starts_with("notifications/") || id.is_none() {
            return None;
        }
        let id = id.unwrap_or(Value::Null);

        match req.method.as_str() {
            "initialize" => Some(JsonRpcResponse::ok(
                id,
                json!({
                    "protocolVersion": MCP_PROTOCOL_VERSION,
                    "capabilities": {
                        "tools": { "listChanged": false },
                        "resources": { "subscribe": false, "listChanged": false },
                    },
                    "serverInfo": {
                        "name": "bary-studio-mcp",
                        "version": env!("CARGO_PKG_VERSION"),
                    },
                    "instructions": "Bary Studio AI-native 3D creation engine. Use explicit EntityId/MaterialId (no fragile context state), scene_batch for atomic multi-step builds, spatial_place_relative & spatial_check_overlap to prevent floating/clipping, and viewport_render (including quad_view=true) to visually inspect your work."
                }),
            )),
            "ping" => Some(JsonRpcResponse::ok(id, json!({}))),
            "tools/list" => Some(JsonRpcResponse::ok(
                id,
                json!({ "tools": tools::list_tools() }),
            )),
            "tools/call" => {
                let params = req.params.unwrap_or(Value::Null);
                let Some(tool_name) = params.get("name").and_then(|v| v.as_str()) else {
                    return Some(JsonRpcResponse::err(id, -32602, "missing tool 'name'"));
                };
                let args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let output = tools::call_tool(&self.shared, tool_name, args);
                Some(JsonRpcResponse::ok(
                    id,
                    serde_json::to_value(output).unwrap_or(Value::Null),
                ))
            }
            "resources/list" => Some(JsonRpcResponse::ok(
                id,
                json!({
                    "resources": [
                        {
                            "uri": "bary://scene/summary",
                            "name": "Live Scene Summary",
                            "mimeType": "application/json",
                            "description": "Structured JSON graph of all entities, bounds, materials, lights, and cameras."
                        },
                        {
                            "uri": "bary://scene/history",
                            "name": "Recent Command & AI Activity Log",
                            "mimeType": "application/json",
                            "description": "Ordered log of recent UI and MCP commands with Undo/Redo depth."
                        }
                    ]
                }),
            )),
            "resources/read" => {
                let uri = req
                    .params
                    .as_ref()
                    .and_then(|p| p.get("uri"))
                    .and_then(|u| u.as_str())
                    .unwrap_or("");
                match uri {
                    "bary://scene/summary" => {
                        let out = tools::call_tool(&self.shared, "scene_summary", json!({}));
                        let text = match out.content.first() {
                            Some(crate::protocol::ToolContent::Text { text }) => text.clone(),
                            _ => "{}".into(),
                        };
                        Some(JsonRpcResponse::ok(
                            id,
                            json!({
                                "contents": [{
                                    "uri": uri,
                                    "mimeType": "application/json",
                                    "text": text,
                                }]
                            }),
                        ))
                    }
                    "bary://scene/history" => {
                        let text = match self.shared.engine.lock() {
                            Ok(eng) => serde_json::to_string_pretty(&json!({
                                "undo_depth": eng.undo_depth(),
                                "redo_depth": eng.redo_depth(),
                                "recent_log": eng.recent_log(),
                            }))
                            .unwrap_or_else(|_| "{}".into()),
                            Err(_) => "{}".into(),
                        };
                        Some(JsonRpcResponse::ok(
                            id,
                            json!({
                                "contents": [{
                                    "uri": uri,
                                    "mimeType": "application/json",
                                    "text": text,
                                }]
                            }),
                        ))
                    }
                    _ => Some(JsonRpcResponse::err(
                        id,
                        -32002,
                        format!("unknown resource URI '{uri}'"),
                    )),
                }
            }
            other => Some(JsonRpcResponse::err(
                id,
                -32601,
                format!("method not found: {other}"),
            )),
        }
    }

    pub fn handle_raw_json(&self, line: &str) -> Option<String> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return None;
        }
        let req: JsonRpcRequest = match serde_json::from_str(trimmed) {
            Ok(r) => r,
            Err(e) => {
                let err = JsonRpcResponse::err(Value::Null, -32700, format!("parse error: {e}"));
                return serde_json::to_string(&err).ok();
            }
        };
        self.handle_request(req)
            .and_then(|resp| serde_json::to_string(&resp).ok())
    }
}

/// Serve standard MCP newline-delimited JSON-RPC 2.0 over stdin/stdout (pure headless or embedded).
pub fn serve_stdio(dispatcher: McpDispatcher) -> std::io::Result<()> {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();

    for line_res in stdin.lock().lines() {
        let line = line_res?;
        if let Some(reply) = dispatcher.handle_raw_json(&line) {
            writeln!(out, "{reply}")?;
            out.flush()?;
        }
    }
    Ok(())
}

/// Serve MCP over Streamable HTTP (`POST /mcp`, `GET /health`) for Live Workbench sync & remote agents.
pub async fn serve_http(dispatcher: McpDispatcher, addr: SocketAddr) -> std::io::Result<()> {
    let app = Router::new()
        .route("/health", get(health_handler))
        .route("/mcp", post(mcp_http_handler))
        .with_state(dispatcher);

    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!("Bary Studio Live MCP HTTP server listening on http://{addr}/mcp");
    axum::serve(listener, app).await
}

async fn health_handler(State(dispatcher): State<McpDispatcher>) -> Json<Value> {
    let (entities, tris, version) = dispatcher
        .shared()
        .engine
        .lock()
        .map(|e| {
            (
                e.scene().entities.len(),
                e.scene().total_triangles(),
                e.scene().version,
            )
        })
        .unwrap_or((0, 0, 0));
    Json(json!({
        "status": "ok",
        "server": "bary-studio-mcp",
        "protocol_version": MCP_PROTOCOL_VERSION,
        "entities": entities,
        "triangles": tris,
        "scene_version": version,
    }))
}

async fn mcp_http_handler(
    State(dispatcher): State<McpDispatcher>,
    body: String,
) -> (StatusCode, [(axum::http::header::HeaderName, &'static str); 1], String) {
    let headers = [(
        axum::http::header::CONTENT_TYPE,
        "application/json; charset=utf-8",
    )];
    match dispatcher.handle_raw_json(&body) {
        Some(reply) => (StatusCode::OK, headers, reply),
        None => (StatusCode::ACCEPTED, headers, "{}".to_string()),
    }
}
