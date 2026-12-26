use crate::protocol::{JsonRpcRequest, JsonRpcResponse, MCP_PROTOCOL_VERSION};
use crate::state::SharedEngine;
use crate::tools;
#[cfg(feature = "http")]
use axum::extract::State;
#[cfg(feature = "http")]
use axum::http::StatusCode;
#[cfg(feature = "http")]
use axum::routing::{get, post};
#[cfg(feature = "http")]
use axum::{Json, Router};
use serde_json::{Value, json};
use std::io::{BufRead, Write};
#[cfg(feature = "http")]
use std::net::SocketAddr;

/// Controls how many tools `tools/list` advertises to the MCP client.
/// Note: `tools/call` always accepts both Slim and Full tools for compatibility.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpToolProfile {
    /// 5 compact tools (< 1,000 tokens total) — optimal for Claude Code, Cursor, Codex.
    Slim,
    /// Full 78-tool fine-grained scene graph, rigging, physics, and AOV catalog.
    Full,
}

/// Handles MCP JSON-RPC 2.0 protocol lifecycle, tools, and resources.
#[derive(Clone)]
pub struct McpDispatcher {
    shared: SharedEngine,
    profile: McpToolProfile,
}

impl McpDispatcher {
    /// Create a dispatcher advertising the full fine-grained tool catalog.
    pub fn new(shared: SharedEngine) -> Self {
        Self {
            shared,
            profile: McpToolProfile::Full,
        }
    }

    /// Create a low-token Slim MCP dispatcher (5 tools, < 1,000 tokens).
    pub fn new_slim(shared: SharedEngine) -> Self {
        Self {
            shared,
            profile: McpToolProfile::Slim,
        }
    }

    pub fn with_profile(shared: SharedEngine, profile: McpToolProfile) -> Self {
        Self { shared, profile }
    }

    pub fn profile(&self) -> McpToolProfile {
        self.profile
    }

    pub fn shared(&self) -> &SharedEngine {
        &self.shared
    }

    /// Handle one JSON-RPC request. Returns `None` for notifications (no `id`).
    pub fn handle_request(&self, req: JsonRpcRequest) -> Option<JsonRpcResponse> {
        let id = req.id.clone();

        if req.jsonrpc != "2.0" || req.method.is_empty() {
            return Some(JsonRpcResponse::err(
                id.unwrap_or(Value::Null),
                -32600,
                "invalid JSON-RPC 2.0 request",
            ));
        }

        // Notifications have no id and require no JSON-RPC response
        if req.method.starts_with("notifications/") || id.is_none() {
            return None;
        }
        let id = id.unwrap_or(Value::Null);
        if !matches!(id, Value::Null | Value::Number(_) | Value::String(_)) {
            return Some(JsonRpcResponse::err(
                Value::Null,
                -32600,
                "invalid request 'id' type",
            ));
        }
        if let Some(ref p) = req.params
            && !matches!(p, Value::Object(_) | Value::Array(_) | Value::Null)
        {
            return Some(JsonRpcResponse::err(
                id,
                -32600,
                "invalid request 'params' type (must be object or array)",
            ));
        }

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
                    "instructions": "Bary AI-native 3D/CAD & GPU cinema path-tracing engine. Use `bary_run` (Bary-Pipe DSL) to build, CSG-cut, bevel/shell/extrude, snap (`| place(on=\"$base.top\")`), shade, light, export (.stl/.3mf/.svg/.glb/.usda/.html), and GPU path-trace in one call. Use `bary_eval` for millisecond topology/watertight/penetration diagnostics and deterministic autofix; call `bary_spec` or read `bary://spec/pipe` for syntax."
                }),
            )),
            "ping" => Some(JsonRpcResponse::ok(id, json!({}))),
            "tools/list" => {
                let list = match self.profile {
                    McpToolProfile::Slim => tools::list_tools_slim(),
                    McpToolProfile::Full => tools::list_tools(),
                };
                Some(JsonRpcResponse::ok(id, json!({ "tools": list })))
            }
            "tools/call" => {
                let Some(params) = req.params.as_ref().and_then(|v| v.as_object()) else {
                    return Some(JsonRpcResponse::err(
                        id,
                        -32602,
                        "invalid params: 'params' must be an object with tool 'name'",
                    ));
                };
                let Some(tool_name) = params
                    .get("name")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                else {
                    return Some(JsonRpcResponse::err(id, -32602, "missing tool 'name'"));
                };
                let args = match params.get("arguments") {
                    None | Some(Value::Null) => json!({}),
                    Some(v @ Value::Object(_)) => v.clone(),
                    Some(_) => {
                        return Some(JsonRpcResponse::err(
                            id,
                            -32602,
                            "invalid params: 'arguments' must be a JSON object",
                        ));
                    }
                };
                match tools::call_tool_checked(&self.shared, tool_name, args) {
                    Ok(output) => Some(JsonRpcResponse::ok(
                        id,
                        serde_json::to_value(output).unwrap_or(Value::Null),
                    )),
                    Err(tools::ToolDispatchError::UnknownTool(unknown)) => Some(
                        JsonRpcResponse::err(id, -32602, format!("unknown tool '{unknown}'")),
                    ),
                    Err(tools::ToolDispatchError::Execution(msg)) => {
                        let output = crate::protocol::ToolCallOutput::error(msg);
                        Some(JsonRpcResponse::ok(
                            id,
                            serde_json::to_value(output).unwrap_or(Value::Null),
                        ))
                    }
                }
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
                        },
                        {
                            "uri": "bary://spec/pipe",
                            "name": "Bary-Pipe DSL Specification",
                            "mimeType": "text/plain",
                            "description": "Compact (~850 token) grammar, CAD modifiers, material presets, and export/render reference for Bary-Pipe."
                        }
                    ]
                }),
            )),
            "resources/read" => {
                let Some(params) = req.params.as_ref().and_then(|v| v.as_object()) else {
                    return Some(JsonRpcResponse::err(
                        id,
                        -32602,
                        "invalid params: 'params' must be an object with 'uri'",
                    ));
                };
                let Some(uri) = params
                    .get("uri")
                    .and_then(|u| u.as_str())
                    .filter(|s| !s.is_empty())
                else {
                    return Some(JsonRpcResponse::err(
                        id,
                        -32602,
                        "invalid params: missing string 'uri'",
                    ));
                };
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
                    "bary://spec/pipe" => Some(JsonRpcResponse::ok(
                        id,
                        json!({
                            "contents": [{
                                "uri": uri,
                                "mimeType": "text/plain",
                                "text": crate::eval::BARY_PIPE_SPEC,
                            }]
                        }),
                    )),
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
        // Step 1: Parse raw JSON syntax; malformed JSON -> -32700 Parse error
        let raw: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                let err = JsonRpcResponse::err(Value::Null, -32700, format!("parse error: {e}"));
                return serde_json::to_string(&err).ok();
            }
        };

        // Step 2: Validate JSON-RPC 2.0 Request object structure; invalid structure -> -32600 Invalid Request
        let Some(obj) = raw.as_object() else {
            let err = JsonRpcResponse::err(
                Value::Null,
                -32600,
                "invalid request: expected JSON object",
            );
            return serde_json::to_string(&err).ok();
        };

        let id = match obj.get("id") {
            None => None,
            Some(v @ (Value::Null | Value::Number(_) | Value::String(_))) => Some(v.clone()),
            Some(_) => {
                let err = JsonRpcResponse::err(
                    Value::Null,
                    -32600,
                    "invalid request: 'id' must be string, number, or null",
                );
                return serde_json::to_string(&err).ok();
            }
        };
        let err_id = id.clone().unwrap_or(Value::Null);

        if obj.get("jsonrpc").and_then(|v| v.as_str()) != Some("2.0") {
            let err = JsonRpcResponse::err(
                err_id,
                -32600,
                "invalid request: 'jsonrpc' must be \"2.0\"",
            );
            return serde_json::to_string(&err).ok();
        }

        let Some(method) = obj
            .get("method")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        else {
            let err = JsonRpcResponse::err(
                err_id,
                -32600,
                "invalid request: missing non-empty string 'method'",
            );
            return serde_json::to_string(&err).ok();
        };

        let params = match obj.get("params") {
            None => None,
            Some(v @ (Value::Object(_) | Value::Array(_) | Value::Null)) => Some(v.clone()),
            Some(_) => {
                let err = JsonRpcResponse::err(
                    err_id,
                    -32600,
                    "invalid request: 'params' must be object, array, or null",
                );
                return serde_json::to_string(&err).ok();
            }
        };

        let req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id,
            method: method.to_string(),
            params,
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
#[cfg(feature = "http")]
pub async fn serve_http(dispatcher: McpDispatcher, addr: SocketAddr) -> std::io::Result<()> {
    let app = Router::new()
        .route("/health", get(health_handler))
        .route("/mcp", post(mcp_http_handler))
        .with_state(dispatcher);

    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!("Bary Studio Live MCP HTTP server listening on http://{addr}/mcp");
    axum::serve(listener, app).await
}

#[cfg(feature = "http")]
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

#[cfg(feature = "http")]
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
