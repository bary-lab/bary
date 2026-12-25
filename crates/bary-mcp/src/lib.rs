//! Bary Studio Native Model Context Protocol (MCP) Server.
//!
//! Designed from the ground up to surpass Blender's script-injection MCP plugins:
//! - Explicit stable IDs (`EntityId`, `MaterialId`, `LightId`, `CameraId`)
//! - Atomic multi-step `scene_batch` transactions with `dry_run` & rollback
//! - Built-in 3D spatial reasoning (`spatial_place_relative`, `spatial_check_overlap`, `spatial_raycast`)
//! - Direct GPU multi-view / multi-channel `viewport_render` returning native MCP PNG images
//! - Dual-mode transport: Headless `stdio` & Live Desktop Workbench Streamable HTTP

pub mod audit;
pub mod protocol;
pub mod server;
pub mod state;
pub mod tools;

pub use audit::{AuditIssue, run_scene_audit};
pub use protocol::{JsonRpcRequest, JsonRpcResponse, ToolCallOutput, ToolContent, ToolDefinition};
pub use server::{McpDispatcher, serve_http, serve_stdio};
pub use state::{GpuViewportBackend, NullViewportBackend, SharedEngine, ViewportBackend};

#[cfg(test)]
mod tests {
    use super::*;
    use bary_command::CommandEngine;
    use serde_json::{Value, json};
    use std::sync::{Arc, Mutex};

    fn test_dispatcher() -> McpDispatcher {
        let engine = Arc::new(Mutex::new(CommandEngine::studio_default()));
        let shared = SharedEngine::new(engine, Arc::new(NullViewportBackend), None);
        McpDispatcher::new(shared)
    }

    #[test]
    fn mcp_lifecycle_batch_spatial_and_render_image_block() {
        let d = test_dispatcher();

        // 1. initialize
        let init: Value = serde_json::from_str(
            &d.handle_raw_json(
                &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}).to_string(),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(init["result"]["serverInfo"]["name"], "bary-studio-mcp");

        // 2. tools/list
        let list: Value = serde_json::from_str(
            &d.handle_raw_json(&json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}).to_string())
                .unwrap(),
        )
        .unwrap();
        let tools_arr = list["result"]["tools"].as_array().unwrap();
        assert!(tools_arr.len() >= 30, "expected >=30 tools, got {}", tools_arr.len());

        // 3. Atomic batch create material + primitive + spatial place
        let batch_call: Value = serde_json::from_str(
            &d.handle_raw_json(
                &json!({
                    "jsonrpc":"2.0",
                    "id":3,
                    "method":"tools/call",
                    "params":{
                        "name":"scene_batch",
                        "arguments":{
                            "label":"Create Ruby Pillar",
                            "commands":[
                                {"op":"create_material","name":"Ruby","base_color":[0.9,0.1,0.2,1.0],"metallic":0.2,"roughness":0.15},
                                {"op":"create_primitive","name":"Pillar","primitive":{"kind":"cylinder","radius":0.4,"height":2.0,"segments":24},"translation":[3.0,5.0,0.0],"tags":["ai_built"]}
                            ]
                        }
                    }
                })
                .to_string(),
            )
            .unwrap(),
        )
        .unwrap();
        assert!(batch_call["result"]["isError"].is_null());

        // 4. viewport_render returns both text telemetry and base64 image block
        let render_call: Value = serde_json::from_str(
            &d.handle_raw_json(
                &json!({
                    "jsonrpc":"2.0",
                    "id":4,
                    "method":"tools/call",
                    "params":{
                        "name":"viewport_render",
                        "arguments":{"width":128,"height":96,"shading":"pbr","quad_view":true}
                    }
                })
                .to_string(),
            )
            .unwrap(),
        )
        .unwrap();
        let content = render_call["result"]["content"].as_array().unwrap();
        assert_eq!(content.len(), 2);
        assert_eq!(content[0]["type"], "text");
        assert_eq!(content[1]["type"], "image");
        assert_eq!(content[1]["mimeType"], "image/png");
        assert!(!content[1]["data"].as_str().unwrap().is_empty());
    }
}
