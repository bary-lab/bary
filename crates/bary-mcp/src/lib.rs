//! Bary Studio Native Model Context Protocol (MCP) Server.
//!
//! Designed from the ground up to surpass Blender's script-injection MCP plugins:
//! - Explicit stable IDs (`EntityId`, `MaterialId`, `LightId`, `CameraId`)
//! - Atomic multi-step `scene_batch` transactions with `dry_run` & rollback
//! - Built-in 3D spatial reasoning (`spatial_place_relative`, `spatial_check_overlap`, `spatial_raycast`)
//! - Direct GPU multi-view / multi-channel `viewport_render` returning native MCP PNG images
//! - Dual-mode transport: Headless `stdio` & Live Desktop Workbench Streamable HTTP

pub mod audit;
pub mod cli;
pub mod dsl;
pub mod eval;
pub mod protocol;
pub mod render_types;
pub mod server;
pub mod state;
pub mod tools;

pub use audit::{AuditIssue, AutofixAction, AutofixOptions, run_scene_audit, run_scene_autofix};
pub use dsl::{PipeOptions, execute_bary_pipe, execute_bary_pipe_with_options};
pub use eval::{BARY_PIPE_SPEC, eval_scene_json};
pub use protocol::{JsonRpcRequest, JsonRpcResponse, ToolCallOutput, ToolContent, ToolDefinition};
#[cfg(feature = "http")]
pub use server::serve_http;
pub use server::{McpDispatcher, McpToolProfile, serve_stdio};
#[cfg(feature = "gpu")]
pub use state::{GpuViewportBackend, LazyGpuViewportBackend};
pub use state::{CpuViewportBackend, NullViewportBackend, SessionPool, SharedEngine, ViewportBackend};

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

    #[cfg(feature = "full-tools")]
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

    fn call_mcp_tool(d: &McpDispatcher, id: u64, name: &str, arguments: Value) -> Value {
        let resp: Value = serde_json::from_str(
            &d.handle_raw_json(
                &json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "method": "tools/call",
                    "params": { "name": name, "arguments": arguments }
                })
                .to_string(),
            )
            .unwrap(),
        )
        .unwrap();
        assert!(
            resp["error"].is_null(),
            "tool {name} returned JSON-RPC error: {resp}"
        );
        assert!(
            resp["result"]["isError"].is_null(),
            "tool {name} returned error: {resp}"
        );
        let text = resp["result"]["content"][0]["text"].as_str().unwrap();
        serde_json::from_str(text).unwrap()
    }

    #[cfg(feature = "full-tools")]
    #[test]
    fn ai_audit_and_autofix_repairs_floating_penetrating_and_degenerate_scene() {
        use bary_geo::{PrimitiveSpec, TriMesh, Vertex};
        use bary_math::{Transform, Vec2, Vec3};
        use bary_scene::Scene;

        let mut scene = Scene::new_empty("BrokenScene");

        // 1. Floating box high above y=0
        let _floater = scene.create_primitive_entity(
            "FloatingCrate",
            PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] },
            Transform::from_translation(Vec3::new(-3.0, 3.5, 0.0)),
            None,
            vec!["prop".into()],
        );

        // 2. Two overlapping boxes penetrating along X
        let _pen_a = scene.create_primitive_entity(
            "OverlapA",
            PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] },
            Transform::from_translation(Vec3::new(0.0, 0.5, 0.0)),
            None,
            vec!["hero".into()],
        );
        let _pen_b = scene.create_primitive_entity(
            "OverlapB",
            PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] },
            Transform::from_translation(Vec3::new(0.65, 0.5, 0.0)),
            None,
            vec!["hero".into()],
        );

        // 3. Entity with negative scale + degenerate zero-area triangles + non-manifold edge
        let neg_id = scene.create_primitive_entity(
            "BrokenMesh",
            PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] },
            Transform::from_euler_deg(
                Vec3::new(3.0, 0.5, 0.0),
                Vec3::ZERO,
                Vec3::new(-1.0, 1.0, 1.0),
            ),
            None,
            vec!["prop".into()],
        );
        let broken_mid = scene.entities[&neg_id].mesh_id.unwrap();
        // Inject 2 degenerate zero-area triangles and 1 non-manifold fin sharing an edge of 3 triangles
        let mut bad_mesh = TriMesh::from_parts(
            vec![
                Vertex::new(Vec3::new(0.0, 0.0, 0.0), Vec3::Y, Vec2::ZERO),
                Vertex::new(Vec3::new(1.0, 0.0, 0.0), Vec3::Y, Vec2::ZERO),
                Vertex::new(Vec3::new(0.5, 1.0, 0.0), Vec3::Y, Vec2::ZERO),
                Vertex::new(Vec3::new(0.5, 0.0, 1.0), Vec3::Y, Vec2::ZERO),
                Vertex::new(Vec3::new(0.5, 0.0, -1.0), Vec3::Y, Vec2::ZERO),
            ],
            vec![
                0, 1, 2, // tri 1 on edge (0,1)
                0, 1, 3, // tri 2 on edge (0,1)
                0, 1, 4, // tri 3 on edge (0,1) -> non-manifold edge!
                0, 0, 1, // degenerate zero-area tri #1
                2, 2, 2, // degenerate zero-area tri #2
            ],
        );
        bad_mesh.bump_generation();
        scene.meshes.get_mut(&broken_mid).unwrap().mesh = bad_mesh;

        // 4. Entity with NaN translation
        let nan_id = scene.create_primitive_entity(
            "NanEntity",
            PrimitiveSpec::Cube { size: [0.5, 0.5, 0.5] },
            Transform::IDENTITY,
            None,
            vec!["prop".into()],
        );
        scene.entities.get_mut(&nan_id).unwrap().transform.translation =
            Vec3::new(f32::NAN, 1.0, 0.0);

        // 5. Out-of-view entity far behind camera
        let _far_id = scene.create_primitive_entity(
            "FarProp",
            PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] },
            Transform::from_translation(Vec3::new(40.0, 0.5, 40.0)),
            None,
            vec!["prop".into()],
        );

        let engine = Arc::new(Mutex::new(CommandEngine::new(scene)));
        let shared = SharedEngine::new(engine, Arc::new(NullViewportBackend), None);
        let d = McpDispatcher::new(shared);

        // Step A: Audit flags all defect categories
        let audit_before = call_mcp_tool(
            &d,
            10,
            "ai_audit_scene",
            json!({ "check_render_exposure": false }),
        );
        let issues_before = audit_before["issues"].as_array().unwrap();
        let categories: Vec<&str> = issues_before
            .iter()
            .filter_map(|i| i["category"].as_str())
            .collect();
        assert!(categories.contains(&"floating"), "expected floating issue: {categories:?}");
        assert!(categories.contains(&"overlap"), "expected overlap issue: {categories:?}");
        assert!(
            categories.contains(&"topology_non_manifold"),
            "expected non-manifold issue: {categories:?}"
        );
        assert!(
            categories.contains(&"topology_degenerate_triangles"),
            "expected degenerate tri issue: {categories:?}"
        );
        assert!(
            categories.contains(&"negative_scale"),
            "expected negative_scale issue: {categories:?}"
        );
        assert!(
            categories.contains(&"transform_non_finite"),
            "expected transform_non_finite issue: {categories:?}"
        );
        assert!(
            categories.contains(&"camera_out_of_view"),
            "expected camera_out_of_view issue: {categories:?}"
        );
        assert!(
            categories.contains(&"lighting"),
            "expected lighting issue: {categories:?}"
        );

        // Verify overlap includes MTV and floating includes drop_delta
        let ov_issue = issues_before
            .iter()
            .find(|i| i["category"] == "overlap")
            .unwrap();
        assert!(ov_issue["mtv"].is_array());
        let fl_issue = issues_before
            .iter()
            .find(|i| i["category"] == "floating")
            .unwrap();
        assert!(fl_issue["drop_delta"].as_f64().unwrap() < -2.0);

        // Step B: Run deterministic autofix
        let fix_report = call_mcp_tool(
            &d,
            11,
            "ai_autofix_scene",
            json!({ "check_render_exposure": false }),
        );
        assert!(fix_report["fix_count"].as_u64().unwrap() >= 6);
        let score_before = fix_report["score_before"].as_i64().unwrap();
        let score_after = fix_report["score_after"].as_i64().unwrap();
        assert!(
            score_after > score_before + 40,
            "expected big quality improvement: before={score_before}, after={score_after}, report={fix_report}"
        );

        let after_cats: Vec<&str> = fix_report["audit_after"]["issues"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|i| i["category"].as_str())
            .collect();
        assert!(!after_cats.contains(&"floating"), "floating should be fixed: {after_cats:?}");
        assert!(!after_cats.contains(&"overlap"), "overlap should be fixed: {after_cats:?}");
        assert!(
            !after_cats.contains(&"topology_degenerate_triangles"),
            "degenerate triangles should be stripped: {after_cats:?}"
        );
        assert!(
            !after_cats.contains(&"negative_scale"),
            "negative scale should be normalized: {after_cats:?}"
        );
        assert!(
            !after_cats.contains(&"transform_non_finite"),
            "NaN transform should be sanitized: {after_cats:?}"
        );
        assert!(
            !after_cats.contains(&"lighting"),
            "missing lighting should be fixed: {after_cats:?}"
        );

        // Step C: Verify autofix is undoable as a single command-bus transaction
        let undo_out = call_mcp_tool(&d, 12, "scene_undo", json!({}));
        assert!(undo_out["undone"].as_str().unwrap().contains("AI Autofix"));
    }

    #[cfg(feature = "full-tools")]
    #[test]
    fn mcp_bary_ir_export_import_undo_and_web_html_tools() {
        let d = test_dispatcher();

        // 1. Export canonical BarySceneIR v1 (both inline and to file)
        let ir_path = std::env::temp_dir().join("bary_studio_mcp_test.bary.json");
        let exported = call_mcp_tool(
            &d,
            20,
            "export_bary_ir",
            json!({ "path": ir_path.display().to_string() }),
        );
        assert_eq!(exported["schema"], "bary.scene.v1");
        assert_eq!(exported["version"], "1.0.0");
        let orig_nodes = exported["node_count"].as_u64().unwrap();
        assert!(orig_nodes >= 4);
        let ir_json = exported["ir_json"].as_str().unwrap().to_string();
        assert!(ir_path.exists());

        // 2. Clear scene, then import back via import_bary_ir (must be undoable!)
        call_mcp_tool(&d, 21, "scene_clear", json!({ "reset_studio": false }));
        let empty_summary = call_mcp_tool(&d, 22, "scene_summary", json!({}));
        assert_eq!(empty_summary["entities"].as_array().unwrap().len(), 0);

        let imported = call_mcp_tool(&d, 23, "import_bary_ir", json!({ "json": ir_json }));
        assert_eq!(imported["schema"], "bary.scene.v1");
        assert_eq!(imported["entity_count"].as_u64().unwrap(), orig_nodes);
        assert_eq!(imported["undoable"], true);

        let restored_summary = call_mcp_tool(&d, 24, "scene_summary", json!({}));
        assert_eq!(
            restored_summary["entities"].as_array().unwrap().len() as u64,
            orig_nodes
        );

        // Undo reverts the import back to empty scene
        call_mcp_tool(&d, 25, "scene_undo", json!({}));
        let undone_summary = call_mcp_tool(&d, 26, "scene_summary", json!({}));
        assert_eq!(undone_summary["entities"].as_array().unwrap().len(), 0);

        // Redo restores the imported scene again
        call_mcp_tool(&d, 27, "scene_redo", json!({}));
        let redone_summary = call_mcp_tool(&d, 28, "scene_summary", json!({}));
        assert_eq!(
            redone_summary["entities"].as_array().unwrap().len() as u64,
            orig_nodes
        );

        // 3. Export self-contained < 40 KB Bary Web HTML showcase
        let html_path = std::env::temp_dir().join("bary_studio_mcp_test.html");
        let web = call_mcp_tool(
            &d,
            29,
            "export_bary_web_html",
            json!({
                "title": "MCP Showcase",
                "path": html_path.display().to_string()
            }),
        );
        assert_eq!(web["within_40kb_budget"], true);
        assert!(web["bytes"].as_u64().unwrap() < 40_960);
        let html = web["html"].as_str().unwrap();
        assert!(html.contains("<!DOCTYPE html>"));
        assert!(html.contains("bary.scene.v1"));
        assert!(html_path.exists());

        let _ = std::fs::remove_file(&ir_path);
        let _ = std::fs::remove_file(&html_path);
    }

    #[test]
    fn mcp_adversarial_35_plus_malformed_json_rpc_payloads_never_panic() {
        let d = test_dispatcher();
        let payloads: &[&str] = &[
            "",
            "   \n\t  ",
            "{",
            "not json at all",
            "[]",
            "12345",
            "\"hello\"",
            "null",
            "{}",
            r#"{"jsonrpc":"2.0"}"#,
            r#"{"jsonrpc":"2.0","id":1}"#,
            r#"{"jsonrpc":"2.0","id":null,"method":"ping"}"#,
            r#"{"jsonrpc":"2.0","id":"str-id","method":"unknown/method"}"#,
            r#"{"jsonrpc":"2.0","id":999999999999999,"method":"tools/call"}"#,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":null}"#,
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{}}"#,
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":123}}"#,
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"nonexistent_tool","arguments":{}}}"#,
            r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"entity_transform","arguments":{"entity_id":"wrong_type"}}}"#,
            r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"entity_transform","arguments":{"entity_id":999999,"translation":[1,2,3]}}}"#,
            r#"{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"entity_delete","arguments":{"entity_id":999999}}}"#,
            r#"{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"mesh_boolean","arguments":{"target_entity_id":1,"cutter_entity_id":999999,"op":"union"}}}"#,
            r#"{"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"mesh_boolean","arguments":{"target_entity_id":1,"cutter_entity_id":2,"op":"invalid_op"}}}"#,
            r#"{"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"sculpt_stroke","arguments":{"entity_id":1,"stroke":"bad"}}}"#,
            r#"{"jsonrpc":"2.0","id":12,"method":"tools/call","params":{"name":"viewport_render","arguments":{"shading":"invalid_mode"}}}"#,
            r#"{"jsonrpc":"2.0","id":13,"method":"tools/call","params":{"name":"import_bary_ir","arguments":{"json":"{bad json"}}}"#,
            r#"{"jsonrpc":"2.0","id":14,"method":"tools/call","params":{"name":"import_bary_ir","arguments":{"json":"{\"schema\":\"bad\"}"}}}"#,
            r#"{"jsonrpc":"2.0","id":15,"method":"tools/call","params":{"name":"scene_batch","arguments":{"commands":"not_an_array"}}}"#,
            r#"{"jsonrpc":"2.0","id":16,"method":"tools/call","params":{"name":"scene_batch","arguments":{"commands":[{"op":"delete_entity","entity_id":999999}]}}}"#,
            r#"{"jsonrpc":"2.0","id":17,"method":"resources/read","params":{}}"#,
            r#"{"jsonrpc":"2.0","id":18,"method":"resources/read","params":{"uri":"bary://does/not/exist"}}}"#,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            r#"{"jsonrpc":"2.0","method":"ping"}"#,
            r#"{"jsonrpc":"2.0","id":19,"method":"tools/call","params":{"name":"material_create","arguments":{"name":"BadMat","base_color":[1,2]}}}"#,
            r#"{"jsonrpc":"2.0","id":20,"method":"tools/call","params":{"name":"asset_import","arguments":{"path":"/nonexistent/file.glb"}}}"#,
            r#"{"jsonrpc":"2.0","id":21,"method":"tools/call","params":{"name":"asset_import","arguments":{"path":"/nonexistent/file.xyz"}}}"#,
        ];

        assert!(payloads.len() >= 35);
        for p in payloads {
            // Must NEVER panic; any returned string must be valid JSON-RPC 2.0
            if let Some(reply) = d.handle_raw_json(p) {
                let parsed: Value = serde_json::from_str(&reply)
                    .expect("MCP reply must always be valid JSON");
                assert_eq!(parsed["jsonrpc"], "2.0");
            }
        }
    }

    #[cfg(feature = "full-tools")]
    #[test]
    fn mcp_csg_boolean_coplanar_cubes_via_tool_is_undoable() {
        let d = test_dispatcher();
        call_mcp_tool(&d, 100, "scene_clear", json!({ "reset_studio": false }));
        let a = call_mcp_tool(
            &d,
            101,
            "entity_create_primitive",
            json!({
                "name": "CubeA",
                "primitive": { "kind": "cube", "size": [1.0, 1.0, 1.0] },
                "translation": [0.0, 0.5, 0.0]
            }),
        );
        let b = call_mcp_tool(
            &d,
            102,
            "entity_create_primitive",
            json!({
                "name": "CubeB",
                "primitive": { "kind": "cube", "size": [1.0, 1.0, 1.0] },
                "translation": [0.5, 0.5, 0.0]
            }),
        );
        let id_a = a["created_entity"].as_u64().or_else(|| a["entity_id"].as_u64()).unwrap();
        let id_b = b["created_entity"].as_u64().or_else(|| b["entity_id"].as_u64()).unwrap();

        let _res = call_mcp_tool(
            &d,
            103,
            "mesh_boolean",
            json!({
                "target_entity_id": id_a,
                "cutter_entity_id": id_b,
                "op": "difference",
                "delete_cutter": true
            }),
        );
        let sum_after = call_mcp_tool(&d, 104, "scene_summary", json!({}));
        assert_eq!(sum_after["entities"].as_array().unwrap().len(), 1);

        // Undo restores both cubes cleanly
        call_mcp_tool(&d, 105, "scene_undo", json!({}));
        let sum_undone = call_mcp_tool(&d, 106, "scene_summary", json!({}));
        assert_eq!(sum_undone["entities"].as_array().unwrap().len(), 2);
    }

    #[cfg(feature = "full-tools")]
    #[test]
    fn mcp_mesh_edit_on_non_manifold_entity_handled_gracefully() {
        use bary_geo::{TriMesh, Vertex};
        use bary_math::{Transform, Vec2, Vec3};
        use bary_scene::Scene;

        let mut scene = Scene::new_empty("NonManifoldMcp");
        let eid = scene.create_primitive_entity(
            "FinMesh",
            bary_geo::PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] },
            Transform::IDENTITY,
            None,
            vec![],
        );
        let mid = scene.entities[&eid].mesh_id.unwrap();
        scene.meshes.get_mut(&mid).unwrap().mesh = TriMesh::from_parts(
            vec![
                Vertex::new(Vec3::new(0.0, 0.0, 0.0), Vec3::Y, Vec2::ZERO),
                Vertex::new(Vec3::new(1.0, 0.0, 0.0), Vec3::Y, Vec2::ZERO),
                Vertex::new(Vec3::new(0.5, 1.0, 0.0), Vec3::Y, Vec2::ZERO),
                Vertex::new(Vec3::new(0.5, 0.0, 1.0), Vec3::Y, Vec2::ZERO),
                Vertex::new(Vec3::new(0.5, 0.0, -1.0), Vec3::Y, Vec2::ZERO),
            ],
            vec![0, 1, 2, 1, 0, 3, 0, 1, 4],
        );

        let engine = Arc::new(Mutex::new(CommandEngine::new(scene)));
        let shared = SharedEngine::new(engine, Arc::new(NullViewportBackend), None);
        let d = McpDispatcher::new(shared);

        // Subdivide / smooth on non-manifold mesh must NOT panic!
        let _ = call_mcp_tool(&d, 110, "mesh_smooth", json!({ "entity_id": eid.0, "iterations": 2 }));
        let _ = call_mcp_tool(&d, 111, "mesh_subdivide", json!({ "entity_id": eid.0, "iterations": 1 }));
    }

    #[cfg(feature = "full-tools")]
    #[test]
    fn mcp_sculpt_invalid_radius_and_empty_points_safe() {
        let d = test_dispatcher();
        let sum = call_mcp_tool(&d, 120, "scene_summary", json!({}));
        let eid = sum["entities"][0]["entity_id"].as_u64().unwrap();

        let _ = call_mcp_tool(
            &d,
            121,
            "sculpt_stroke",
            json!({
                "entity_id": eid,
                "stroke": {
                    "brush": "draw",
                    "points": [],
                    "radius": -5.0,
                    "strength": 0.1
                }
            }),
        );
    }

    #[test]
    fn mcp_viewport_render_zero_size_and_empty_scene_safe() {
        let d = test_dispatcher();
        call_mcp_tool(&d, 130, "scene_clear", json!({ "reset_studio": false }));

        // Width/height 0 clamped safely to >= 64 by MCP tool handler without panicking
        let resp: Value = serde_json::from_str(
            &d.handle_raw_json(
                &json!({
                    "jsonrpc": "2.0",
                    "id": 131,
                    "method": "tools/call",
                    "params": {
                        "name": "viewport_render",
                        "arguments": { "width": 0, "height": 0, "shading": "pbr" }
                    }
                })
                .to_string(),
            )
            .unwrap(),
        )
        .unwrap();
        assert!(resp["result"]["isError"].is_null(), "resp={resp}");
    }

    #[test]
    fn mcp_resources_list_and_read_summary_history_and_unknown_uri() {
        let d = test_dispatcher();
        let list: Value = serde_json::from_str(
            &d.handle_raw_json(&json!({"jsonrpc":"2.0","id":140,"method":"resources/list"}).to_string())
                .unwrap(),
        )
        .unwrap();
        assert_eq!(list["result"]["resources"].as_array().unwrap().len(), 3);

        for uri in [
            "bary://scene/summary",
            "bary://scene/history",
            "bary://spec/pipe",
        ] {
            let r: Value = serde_json::from_str(
                &d.handle_raw_json(
                    &json!({"jsonrpc":"2.0","id":141,"method":"resources/read","params":{"uri":uri}})
                        .to_string(),
                )
                .unwrap(),
            )
            .unwrap();
            assert!(!r["result"]["contents"][0]["text"].as_str().unwrap().is_empty());
        }

        let bad: Value = serde_json::from_str(
            &d.handle_raw_json(
                &json!({"jsonrpc":"2.0","id":142,"method":"resources/read","params":{"uri":"bary://nope"}})
                    .to_string(),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(bad["error"]["code"], -32002);
    }

    #[test]
    fn mcp_initialize_reports_version_and_ping_succeeds() {
        let d = test_dispatcher();
        let init: Value = serde_json::from_str(
            &d.handle_raw_json(&json!({"jsonrpc":"2.0","id":150,"method":"initialize","params":{}}).to_string())
                .unwrap(),
        )
        .unwrap();
        assert_eq!(init["result"]["serverInfo"]["version"], env!("CARGO_PKG_VERSION"));

        let ping: Value = serde_json::from_str(
            &d.handle_raw_json(&json!({"jsonrpc":"2.0","id":151,"method":"ping"}).to_string())
                .unwrap(),
        )
        .unwrap();
        assert!(ping["result"].is_object());
    }

    #[cfg(feature = "full-tools")]
    #[test]
    fn mcp_adversarial_40_plus_chaos_suite_zero_panics_and_spec_error_codes() {
        let d = test_dispatcher();

        // 1. Parse errors (-32700): malformed / truncated / garbage syntax (12 payloads)
        let parse_err_payloads: &[&str] = &[
            "{",
            "}",
            "[",
            "not json at all",
            r#"{"jsonrpc":"2.0","id":1,"method":"ping""#,
            r#"{"jsonrpc":"2.0","id":1,"method":"ping",}"#,
            r#"{"jsonrpc":"2.0","id":1,"method":"\uZZZZ"}"#,
            r#"{"jsonrpc":"2.0","id":1,"method":"ping"} trailing"#,
            r#"{"jsonrpc":"2.0","id":NaN,"method":"ping"}"#,
            r#"{"jsonrpc":"2.0","id":1,"params":{"a":[1,2,"#,
            "undefined",
            "\x00\x01\x02{broken",
        ];
        for p in parse_err_payloads {
            let reply = d
                .handle_raw_json(p)
                .unwrap_or_else(|| panic!("expected -32700 response for {p:?}"));
            let parsed: Value = serde_json::from_str(&reply).expect("valid JSON response");
            assert_eq!(parsed["jsonrpc"], "2.0");
            assert_eq!(
                parsed["error"]["code"], -32700,
                "payload {p:?} expected -32700, got {parsed}"
            );
        }

        // 2. Invalid Request (-32600): valid JSON, invalid JSON-RPC 2.0 request structure (15 payloads)
        let invalid_req_payloads: &[&str] = &[
            "[]",
            "12345",
            "\"hello\"",
            "null",
            "true",
            "false",
            "{}",
            r#"{"jsonrpc":"1.0","id":1,"method":"ping"}"#,
            r#"{"jsonrpc":2.0,"id":1,"method":"ping"}"#,
            r#"{"jsonrpc":"2.0","id":1}"#,
            r#"{"jsonrpc":"2.0","id":2,"method":""}"#,
            r#"{"jsonrpc":"2.0","id":3,"method":42}"#,
            r#"{"jsonrpc":"2.0","id":[],"method":"ping"}"#,
            r#"{"jsonrpc":"2.0","id":{},"method":"ping"}"#,
            r#"{"jsonrpc":"2.0","id":4,"method":"ping","params":"not_structured"}"#,
            r#"{"jsonrpc":"2.0","id":5,"method":"ping","params":12345}"#,
        ];
        for p in invalid_req_payloads {
            let reply = d
                .handle_raw_json(p)
                .unwrap_or_else(|| panic!("expected -32600 response for {p:?}"));
            let parsed: Value = serde_json::from_str(&reply).expect("valid JSON response");
            assert_eq!(parsed["jsonrpc"], "2.0");
            assert_eq!(
                parsed["error"]["code"], -32600,
                "payload {p:?} expected -32600, got {parsed}"
            );
        }

        // 3. Method not found (-32601) (6 payloads)
        let method_not_found_payloads: &[&str] = &[
            r#"{"jsonrpc":"2.0","id":10,"method":"unknown/method"}"#,
            r#"{"jsonrpc":"2.0","id":"s1","method":"tools/delete"}"#,
            r#"{"jsonrpc":"2.0","id":11,"method":"prompts/list"}"#,
            r#"{"jsonrpc":"2.0","id":12,"method":"resources/subscribe","params":{}}"#,
            r#"{"jsonrpc":"2.0","id":13,"method":"scene/explode"}"#,
            r#"{"jsonrpc":"2.0","id":14,"method":"rpc.discover"}"#,
        ];
        for p in method_not_found_payloads {
            let reply = d
                .handle_raw_json(p)
                .unwrap_or_else(|| panic!("expected -32601 response for {p:?}"));
            let parsed: Value = serde_json::from_str(&reply).expect("valid JSON response");
            assert_eq!(parsed["jsonrpc"], "2.0");
            assert_eq!(
                parsed["error"]["code"], -32601,
                "payload {p:?} expected -32601, got {parsed}"
            );
        }

        // 4. Invalid params (-32602): missing/bad-type params, bad arguments, unknown tools (16 payloads)
        let invalid_params_payloads: &[&str] = &[
            r#"{"jsonrpc":"2.0","id":20,"method":"tools/call"}"#,
            r#"{"jsonrpc":"2.0","id":21,"method":"tools/call","params":null}"#,
            r#"{"jsonrpc":"2.0","id":22,"method":"tools/call","params":[]}"#,
            r#"{"jsonrpc":"2.0","id":23,"method":"tools/call","params":{}}"#,
            r#"{"jsonrpc":"2.0","id":24,"method":"tools/call","params":{"name":""}}"#,
            r#"{"jsonrpc":"2.0","id":25,"method":"tools/call","params":{"name":123}}"#,
            r#"{"jsonrpc":"2.0","id":26,"method":"tools/call","params":{"name":null}}"#,
            r#"{"jsonrpc":"2.0","id":27,"method":"tools/call","params":{"name":"scene_summary","arguments":"bad"}}"#,
            r#"{"jsonrpc":"2.0","id":28,"method":"tools/call","params":{"name":"scene_summary","arguments":[1,2,3]}}"#,
            r#"{"jsonrpc":"2.0","id":29,"method":"tools/call","params":{"name":"scene_summary","arguments":42}}"#,
            r#"{"jsonrpc":"2.0","id":30,"method":"tools/call","params":{"name":"nonexistent_tool","arguments":{}}}"#,
            r#"{"jsonrpc":"2.0","id":31,"method":"tools/call","params":{"name":"__proto__","arguments":{}}}"#,
            r#"{"jsonrpc":"2.0","id":32,"method":"resources/read"}"#,
            r#"{"jsonrpc":"2.0","id":33,"method":"resources/read","params":{}}"#,
            r#"{"jsonrpc":"2.0","id":34,"method":"resources/read","params":{"uri":999}}"#,
            r#"{"jsonrpc":"2.0","id":35,"method":"resources/read","params":{"uri":""}}"#,
        ];
        for p in invalid_params_payloads {
            let reply = d
                .handle_raw_json(p)
                .unwrap_or_else(|| panic!("expected -32602 response for {p:?}"));
            let parsed: Value = serde_json::from_str(&reply).expect("valid JSON response");
            assert_eq!(parsed["jsonrpc"], "2.0");
            assert_eq!(
                parsed["error"]["code"], -32602,
                "payload {p:?} expected -32602, got {parsed}"
            );
        }

        // 5. Runtime tool-execution errors (bad entity IDs, bad types inside arguments) -> isError: true, 0 panics (8 payloads)
        let tool_exec_err_payloads: &[&str] = &[
            r#"{"jsonrpc":"2.0","id":40,"method":"tools/call","params":{"name":"entity_transform","arguments":{"entity_id":"wrong"}}}"#,
            r#"{"jsonrpc":"2.0","id":41,"method":"tools/call","params":{"name":"entity_delete","arguments":{"entity_id":999999}}}"#,
            r#"{"jsonrpc":"2.0","id":42,"method":"tools/call","params":{"name":"mesh_boolean","arguments":{"target_entity_id":1,"cutter_entity_id":2,"op":"xor_bogus"}}}"#,
            r#"{"jsonrpc":"2.0","id":43,"method":"tools/call","params":{"name":"import_bary_ir","arguments":{"json":"{broken"}}}"#,
            r#"{"jsonrpc":"2.0","id":44,"method":"tools/call","params":{"name":"import_bary_ir","arguments":{"json":"{\"schema\":\"wrong\"}"}}}"#,
            r#"{"jsonrpc":"2.0","id":45,"method":"tools/call","params":{"name":"scene_batch","arguments":{"commands":"not_an_array"}}}"#,
            r#"{"jsonrpc":"2.0","id":46,"method":"tools/call","params":{"name":"io_import","arguments":{"path":"/does/not/exist.glb"}}}"#,
            r#"{"jsonrpc":"2.0","id":47,"method":"tools/call","params":{"name":"viewport_render","arguments":{"shading":"bogus_shader"}}}"#,
        ];
        for p in tool_exec_err_payloads {
            let reply = d.handle_raw_json(p).expect("tool execution error reply");
            let parsed: Value = serde_json::from_str(&reply).expect("valid JSON response");
            assert_eq!(parsed["jsonrpc"], "2.0");
            assert_eq!(
                parsed["result"]["isError"], true,
                "payload {p:?} expected tool isError=true, got {parsed}"
            );
        }

        let total_tested = parse_err_payloads.len()
            + invalid_req_payloads.len()
            + method_not_found_payloads.len()
            + invalid_params_payloads.len()
            + tool_exec_err_payloads.len();
        assert!(total_tested >= 55, "expected 55+ adversarial payloads, ran {total_tested}");
    }

    #[test]
    fn mcp_notifications_produce_no_response_per_jsonrpc_spec() {
        let d = test_dispatcher();
        assert!(d.handle_raw_json("").is_none());
        assert!(d.handle_raw_json("   \t\n  ").is_none());
        assert!(d
            .handle_raw_json(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
            .is_none());
        assert!(d
            .handle_raw_json(r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":1}}"#)
            .is_none());
        assert!(d
            .handle_raw_json(r#"{"jsonrpc":"2.0","method":"ping"}"#)
            .is_none());

        // Requests with explicit null / numeric / string IDs echo their exact ID
        for raw_id in ["null", "0", "\"req-alpha\""] {
            let req = format!(r#"{{"jsonrpc":"2.0","id":{raw_id},"method":"ping"}}"#);
            let resp: Value = serde_json::from_str(&d.handle_raw_json(&req).unwrap()).unwrap();
            let expected_id: Value = serde_json::from_str(raw_id).unwrap();
            assert_eq!(resp["id"], expected_id);
        }
    }

    #[cfg(feature = "full-tools")]
    #[test]
    fn mcp_78_tools_schema_completeness_and_unique_names() {
        let tools = tools::list_tools();
        assert_eq!(tools.len(), 78, "expected 78 MCP tools (incl. bary_run, bary_eval, bary_spec)");
        let mut names = std::collections::HashSet::new();
        for t in &tools {
            assert!(!t.name.is_empty());
            assert!(!t.description.is_empty());
            assert!(
                names.insert(t.name.as_ref()),
                "duplicate MCP tool name detected: {}",
                t.name
            );
            assert_eq!(
                t.input_schema["type"], "object",
                "tool {} schema must be object",
                t.name
            );
            assert!(tools::is_known_tool(&t.name));
        }
        assert!(!tools::is_known_tool("definitely_not_a_real_tool"));
    }

    #[cfg(feature = "full-tools")]
    #[test]
    fn mcp_audit_and_autofix_on_industrial_pedestal_scene() {
        let d = test_dispatcher();
        call_mcp_tool(&d, 200, "scene_clear", json!({ "reset_studio": false }));

        // Build pedestal base, penetrating collar, and floating calibration block
        call_mcp_tool(
            &d,
            201,
            "entity_create_primitive",
            json!({
                "name": "PedestalBase",
                "primitive": { "kind": "cube", "size": [1.6, 0.8, 1.6] },
                "translation": [0.0, 0.4, 0.0],
                "tags": ["pedestal", "hero"]
            }),
        );
        call_mcp_tool(
            &d,
            202,
            "entity_create_primitive",
            json!({
                "name": "PenetratingCollar",
                "primitive": { "kind": "cube", "size": [0.9, 0.5, 0.9] },
                "translation": [0.35, 0.45, 0.0],
                "tags": ["robotics", "hero"]
            }),
        );
        call_mcp_tool(
            &d,
            203,
            "entity_create_primitive",
            json!({
                "name": "FloatingCalibrationBlock",
                "primitive": { "kind": "cube", "size": [0.4, 0.4, 0.4] },
                "translation": [-1.8, 2.4, 0.0],
                "tags": ["calibration"]
            }),
        );

        let before = call_mcp_tool(
            &d,
            204,
            "ai_audit_scene",
            json!({ "check_render_exposure": false }),
        );
        let cats_before: Vec<&str> = before["issues"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|i| i["category"].as_str())
            .collect();
        assert!(cats_before.contains(&"overlap"));
        assert!(cats_before.contains(&"floating"));

        let fixed = call_mcp_tool(
            &d,
            205,
            "ai_autofix_scene",
            json!({ "check_render_exposure": false }),
        );
        assert!(fixed["score_after"].as_i64().unwrap() > fixed["score_before"].as_i64().unwrap());
        let cats_after: Vec<&str> = fixed["audit_after"]["issues"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|i| i["category"].as_str())
            .collect();
        assert!(!cats_after.contains(&"overlap"));
        assert!(!cats_after.contains(&"floating"));

        let web = call_mcp_tool(
            &d,
            206,
            "export_bary_web_html",
            json!({ "title": "Industrial Pedestal" }),
        );
        assert_eq!(web["within_40kb_budget"], true);
        assert!(web["bytes"].as_u64().unwrap() < 40_960);
    }

    #[cfg(feature = "full-tools")]
    #[test]
    fn mcp_concurrent_dispatcher_stress_no_deadlock_or_panic() {
        let d = test_dispatcher();
        let handles: Vec<_> = (0..4)
            .map(|tid| {
                let disp = d.clone();
                std::thread::spawn(move || {
                    for i in 0..20u64 {
                        let req = match i % 4 {
                            0 => json!({"jsonrpc":"2.0","id":tid*100+i,"method":"tools/call","params":{"name":"scene_summary","arguments":{}}}).to_string(),
                            1 => json!({"jsonrpc":"2.0","id":tid*100+i,"method":"tools/call","params":{"name":"entity_create_primitive","arguments":{"name":format!("T{tid}_Box_{i}"),"primitive":{"kind":"cube","size":[0.3,0.3,0.3]},"translation":[(tid as f32)*2.0, 0.15, (i as f32)*0.5]}}}).to_string(),
                            2 => json!({"jsonrpc":"2.0","id":tid*100+i,"method":"tools/call","params":{"name":"ai_audit_scene","arguments":{"check_render_exposure":false}}}).to_string(),
                            _ => "{malformed_concurrent_json".to_string(),
                        };
                        let reply = disp.handle_raw_json(&req).expect("reply");
                        let parsed: Value = serde_json::from_str(&reply).expect("valid json");
                        assert_eq!(parsed["jsonrpc"], "2.0");
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().expect("thread must not panic");
        }
        let summary = call_mcp_tool(&d, 999, "scene_summary", json!({}));
        assert!(summary["entities"].as_array().unwrap().len() >= 20);
    }

    #[cfg(feature = "full-tools")]
    #[test]
    fn mcp_scene_batch_dry_run_and_atomic_rollback_via_jsonrpc() {
        let d = test_dispatcher();
        let initial = call_mcp_tool(&d, 300, "scene_summary", json!({}));
        let initial_len = initial["entities"].as_array().unwrap().len();

        // Dry run creates nothing
        let _dry = call_mcp_tool(
            &d,
            301,
            "scene_batch",
            json!({
                "label": "DryBuild",
                "dry_run": true,
                "commands": [
                    { "op": "create_primitive", "name": "TempA", "primitive": { "kind": "cube", "size": [1.0, 1.0, 1.0] } },
                    { "op": "create_primitive", "name": "TempB", "primitive": { "kind": "cube", "size": [1.0, 1.0, 1.0] } }
                ]
            }),
        );
        let after_dry = call_mcp_tool(&d, 302, "scene_summary", json!({}));
        assert_eq!(after_dry["entities"].as_array().unwrap().len(), initial_len);

        // Failing batch rolls back completely
        let fail_reply: Value = serde_json::from_str(
            &d.handle_raw_json(
                &json!({
                    "jsonrpc": "2.0",
                    "id": 303,
                    "method": "tools/call",
                    "params": {
                        "name": "scene_batch",
                        "arguments": {
                            "label": "FailRollback",
                            "commands": [
                                { "op": "create_primitive", "name": "Ghost", "primitive": { "kind": "cube", "size": [1.0, 1.0, 1.0] } },
                                { "op": "delete_entity", "entity_id": 888888 }
                            ]
                        }
                    }
                })
                .to_string(),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(fail_reply["result"]["isError"], true);
        let after_fail = call_mcp_tool(&d, 304, "scene_summary", json!({}));
        assert_eq!(after_fail["entities"].as_array().unwrap().len(), initial_len);
    }

    #[test]
    fn bary_pipe_dsl_builds_csg_snaps_exports_stl_3mf_svg_and_cpu_renders() {
        let engine = Arc::new(Mutex::new(CommandEngine::studio_default()));
        let shared = SharedEngine::new(engine, Arc::new(CpuViewportBackend), None);
        let d = McpDispatcher::new(shared);

        let tmp = std::env::temp_dir().join("bary_pipe_test");
        let _ = std::fs::create_dir_all(&tmp);
        let stl_p = tmp.join("part.stl");
        let tmf_p = tmp.join("part.3mf");
        let svg_p = tmp.join("part.svg");
        let png_p = tmp.join("part_cpu.png");

        let script = format!(
            r#"
            clear()
            $base = bevel_box(2.0, 0.24, 2.0, r=0.025) | ground() | mat("nero_marble")
            $block = box(0.9, 0.5, 0.9) | cut(cyl(0.24, 0.8)) | place(on="$base.top") | mat("rose_gold")
            $gear = gear(teeth=24, r=0.35, thick=0.06, spokes=5) | place(on="$block.top") | mat("brushed_gold")
            $pin = cyl(0.04, 0.14) | pos(0, 0.30, 0) | radial(count=6, radius=0.75) | mat("chrome")
            env("luxury_studio", exp=0.2)
            cam(pos=[-2.2, 1.8, 2.6], target=[0, 0.4, 0], fov=36)
            audit(autofix=true)
            export("{}")
            export("{}")
            export("{}")
            render("{}", w=160, h=120, mode="cpu")
            "#,
            stl_p.display().to_string().replace('\\', "/"),
            tmf_p.display().to_string().replace('\\', "/"),
            svg_p.display().to_string().replace('\\', "/"),
            png_p.display().to_string().replace('\\', "/")
        );

        let out = call_mcp_tool(&d, 401, "bary_run", json!({ "script": script }));
        assert_eq!(out["ok"], true, "bary_run failed: {out}");
        assert!(out["entities"].as_u64().unwrap() >= 9);
        assert!(out["triangles"].as_u64().unwrap() > 200);
        assert!(stl_p.exists() && std::fs::metadata(&stl_p).unwrap().len() > 1000);
        assert!(tmf_p.exists() && std::fs::metadata(&tmf_p).unwrap().len() > 500);
        assert!(svg_p.exists() && std::fs::read_to_string(&svg_p).unwrap().contains("<svg"));
        assert!(png_p.exists() && std::fs::metadata(&png_p).unwrap().len() > 200);

        // Verify v2.4.25 group-aware chained array (3x3 = 9 entities, all shaded) AND batch radial CSG flange (genus=6)!
        let group_script = r#"
            clear()
            $grid = box(0.2, 0.2, 0.2) | array(n=3, step=[0.5, 0, 0]) | array(n=3, step=[0, 0, 0.5]) | mat("rose_gold")
            eval()
        "#;
        let gout = call_mcp_tool(&d, 402, "bary_run", json!({ "script": group_script }));
        assert_eq!(gout["ok"], true, "grid failed: {gout}");
        assert_eq!(gout["entities"].as_u64(), Some(9), "3x3 chained array must spawn 9 entities");

        let flange_script = r#"
            clear()
            $flange = cyl(1.0, 0.2, segs=32) | cut(cyl(0.1, 0.6, segs=12) | radial(n=6, r=0.65))
            eval()
        "#;
        let fout = call_mcp_tool(&d, 403, "bary_run", json!({ "script": flange_script }));
        assert_eq!(fout["ok"], true, "radial batch CSG flange failed: {fout}");
        assert_eq!(fout["entities"].as_u64(), Some(1), "cutters must be cleaned up");
        assert_eq!(fout["eval"]["parts"][0]["watertight"], true, "flange must be watertight");
        assert_eq!(fout["eval"]["parts"][0]["genus"].as_i64(), Some(6), "6 radial holes => genus 6");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn narrowphase_bvh_eliminates_concave_hole_false_positive_and_preserves_pendant_lamp() {
        use bary_geo::{BooleanOp, PrimitiveSpec, TriMesh, csg_boolean};
        use bary_math::{Transform, Vec3};
        use bary_scene::{Entity, EntityId, Light, Scene};

        fn add_mesh_ent(scene: &mut Scene, name: &str, mesh: TriMesh, pos: Vec3) -> EntityId {
            let mid = scene.add_mesh(name, mesh);
            let eid = scene.alloc_entity_id();
            scene.entities.insert(
                eid,
                Entity {
                    id: eid,
                    name: name.to_string(),
                    parent: None,
                    transform: Transform::from_translation(pos),
                    mesh_id: Some(mid),
                    material_id: None,
                    primitive: None,
                    geo_node_graph: None,
                    rig: None,
                    rigid_body: None,
                    cloth: None,
                    visible: true,
                    locked: false,
                    tags: Vec::new(),
                    metadata: Value::Null,
                },
            );
            eid
        }

        let mut scene = Scene::new_empty("NarrowPhaseAudit");
        // 1. Hollow bracket with a clear center through-hole (1.0 x 0.4 x 1.0 box minus r=0.28 cylinder)
        let outer = PrimitiveSpec::Cube { size: [1.0, 0.4, 1.0] }.build();
        let hole = PrimitiveSpec::Cylinder { radius: 0.28, height: 0.8, segments: 24 }.build();
        let bracket = csg_boolean(&outer, &hole, BooleanOp::Difference);
        add_mesh_ent(&mut scene, "Bracket", bracket, Vec3::new(0.0, 0.2, 0.0));

        // 2. Bolt standing cleanly inside the through-hole (r=0.14 < 0.28): AABBs overlap 100%, ZERO real penetration!
        let bolt = PrimitiveSpec::Cylinder { radius: 0.14, height: 0.8, segments: 20 }.build();
        add_mesh_ent(&mut scene, "CenterBolt", bolt, Vec3::new(0.0, 0.4, 0.0));

        // 3. Ceiling pendant lamp hovering at y=2.2m (must NOT be flagged as floating or slammed to y=0!)
        let lamp_mesh = PrimitiveSpec::UvSphere { radius: 0.18, segments: 16, rings: 10 }.build();
        let lamp_eid = add_mesh_ent(&mut scene, "PendantLampShade", lamp_mesh, Vec3::new(0.0, 2.2, 0.0));

        let lid = scene.alloc_light_id();
        scene.lights.insert(
            lid,
            Light::directional(lid, "Sun", Vec3::new(-0.5, -0.8, -0.3), [1.0, 1.0, 1.0], 3.0),
        );
        scene.active_camera_mut().position = Vec3::new(0.0, 1.6, 5.5);
        scene.active_camera_mut().target = Vec3::new(0.0, 1.0, 0.0);

        let engine = Arc::new(Mutex::new(CommandEngine::new(scene)));
        let shared = SharedEngine::new(engine, Arc::new(NullViewportBackend), None);
        let audit = run_scene_audit(&shared, false).unwrap();

        assert!(
            audit["broadphase_overlaps"].as_u64().unwrap() >= 1,
            "broadphase AABB should overlap for bolt inside bracket hole: {audit}"
        );
        assert!(
            audit["narrowphase_eliminated"].as_u64().unwrap() >= 1,
            "narrowphase BVH must eliminate the hollow through-hole false positive: {audit}"
        );
        let issues = audit["issues"].as_array().unwrap();
        assert!(
            !issues.iter().any(|i| i["category"] == "overlap"),
            "bolt inside through-hole must report 0 overlap issues: {audit}"
        );
        assert!(
            !issues.iter().any(|i| i["category"] == "floating"),
            "pendant lamp must not be flagged as floating: {audit}"
        );

        // Autofix must keep pendant lamp elevated at y=2.2m
        let _ = run_scene_autofix(&shared, AutofixOptions::default()).unwrap();
        let eng = shared.engine.lock().unwrap();
        let lamp_y = eng.scene().entities[&lamp_eid].transform.translation.y;
        assert!(
            (lamp_y - 2.2).abs() < 1e-4,
            "autofix must NOT slam pendant lamp to floor, got y={lamp_y}"
        );
    }

    #[test]
    fn narrowphase_bvh_still_catches_real_piercing_and_solid_enclosure() {
        use bary_geo::PrimitiveSpec;
        use bary_math::{Transform, Vec3};
        use bary_scene::{Entity, Light, MeshId, Scene};

        fn add_shared(scene: &mut Scene, name: &str, mid: MeshId, pos: Vec3) {
            let eid = scene.alloc_entity_id();
            scene.entities.insert(
                eid,
                Entity {
                    id: eid,
                    name: name.to_string(),
                    parent: None,
                    transform: Transform::from_translation(pos),
                    mesh_id: Some(mid),
                    material_id: None,
                    primitive: None,
                    geo_node_graph: None,
                    rig: None,
                    rigid_body: None,
                    cloth: None,
                    visible: true,
                    locked: false,
                    tags: Vec::new(),
                    metadata: Value::Null,
                },
            );
        }

        let mut scene = Scene::new_empty("RealPenetration");
        let box_mid = scene.add_mesh("Cube", PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] }.build());
        add_shared(&mut scene, "CubeA", box_mid, Vec3::new(0.0, 0.5, 0.0));
        // Pierces CubeA deeply by 0.4m
        add_shared(&mut scene, "CubeB", box_mid, Vec3::new(0.6, 0.5, 0.0));
        // Small sphere completely buried inside CubeA
        let small_mid = scene.add_mesh(
            "BuriedSphere",
            PrimitiveSpec::UvSphere { radius: 0.1, segments: 12, rings: 8 }.build(),
        );
        add_shared(&mut scene, "BuriedSphere", small_mid, Vec3::new(-0.2, 0.5, 0.0));

        let lid = scene.alloc_light_id();
        scene.lights.insert(
            lid,
            Light::directional(lid, "Sun", Vec3::new(-0.5, -0.8, -0.3), [1.0, 1.0, 1.0], 3.0),
        );

        let engine = Arc::new(Mutex::new(CommandEngine::new(scene)));
        let shared = SharedEngine::new(engine, Arc::new(NullViewportBackend), None);
        let audit = run_scene_audit(&shared, false).unwrap();
        let overlap_count = audit["issues"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["category"] == "overlap")
            .count();
        assert_eq!(
            overlap_count, 2,
            "must detect both piercing CubeA/CubeB and buried BuriedSphere-in-CubeA: {audit}"
        );
    }

    #[cfg(feature = "full-tools")]
    #[test]
    fn multi_session_pool_isolates_concurrent_rollouts() {
        let d = test_dispatcher();
        let d1 = d.clone();
        let d2 = d.clone();

        let h1 = std::thread::spawn(move || {
            for i in 0..8 {
                let req = json!({
                    "jsonrpc": "2.0",
                    "id": i + 1,
                    "method": "tools/call",
                    "params": {
                        "name": "entity_create_primitive",
                        "arguments": {
                            "name": format!("S1Box{i}"),
                            "primitive": { "kind": "cube", "size": [0.5, 0.5, 0.5] }
                        }
                    }
                })
                .to_string();
                let resp = d1.handle_raw_json_for_session(Some("rollout-alpha"), &req).unwrap();
                let parsed: Value = serde_json::from_str(&resp).unwrap();
                assert_ne!(parsed["result"]["isError"], true);
            }
        });

        let h2 = std::thread::spawn(move || {
            for i in 0..3 {
                let req = json!({
                    "jsonrpc": "2.0",
                    "id": i + 100,
                    "method": "tools/call",
                    "params": {
                        "name": "entity_create_primitive",
                        "arguments": {
                            "name": format!("S2Sphere{i}"),
                            "primitive": { "kind": "uv_sphere", "radius": 0.4, "segments": 12, "rings": 8 }
                        }
                    }
                })
                .to_string();
                let resp = d2.handle_raw_json_for_session(Some("rollout-beta"), &req).unwrap();
                let parsed: Value = serde_json::from_str(&resp).unwrap();
                assert_ne!(parsed["result"]["isError"], true);
            }
        });

        h1.join().unwrap();
        h2.join().unwrap();

        let s1 = d.sessions().get_or_create("rollout-alpha");
        let s2 = d.sessions().get_or_create("rollout-beta");
        assert_eq!(s1.engine.lock().unwrap().scene().entities.len(), 8);
        assert_eq!(s2.engine.lock().unwrap().scene().entities.len(), 3);
        assert!(d.sessions().list_ids().contains(&"rollout-alpha".to_string()));
        assert!(d.sessions().remove("rollout-alpha"));
        assert!(!d.sessions().remove("default"));
    }

    #[cfg(feature = "full-tools")]
    #[test]
    fn cinema_render_aov_exports_png_float32_exr_and_npy_channels() {
        let d = test_dispatcher();
        let tmp = std::env::temp_dir().join("bary_aov_all_formats_test");
        let _ = std::fs::remove_dir_all(&tmp);
        let res = call_mcp_tool(
            &d,
            501,
            "cinema_render_aov",
            json!({
                "output_dir": tmp.display().to_string(),
                "width": 32,
                "height": 24,
                "samples": 4,
                "format": "all",
                "include_image": false
            }),
        );
        let aovs = res["aovs"].as_array().unwrap();
        assert_eq!(aovs.len(), 18, "expected 6 PNG + 6 EXR + 6 NPY files: {res}");
        for f in [
            "beauty.png",
            "beauty_hdr.exr",
            "albedo.exr",
            "depth.exr",
            "normal.exr",
            "motion.exr",
            "aovs_float32.exr",
            "beauty_hdr.npy",
            "albedo.npy",
            "normal.npy",
            "depth.npy",
            "motion.npy",
            "entity_id.npy",
        ] {
            let p = tmp.join(f);
            assert!(p.exists(), "missing AOV file {}", p.display());
        }
        let exr = std::fs::read(tmp.join("aovs_float32.exr")).unwrap();
        assert_eq!(&exr[0..4], &[0x76, 0x2F, 0x31, 0x01]);
        let npy = std::fs::read(tmp.join("depth.npy")).unwrap();
        assert_eq!(&npy[0..8], b"\x93NUMPY\x01\x00");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn bary_pipe_import_propagates_all_submeshes_through_rot_and_mat() {
        let d = test_dispatcher();
        let obj_path = std::env::temp_dir().join("bary_v2431_multi_obj.obj");
        let obj_src = "\
o part_a
v 0 0 0
v 1 0 0
v 0 1 0
f 1 2 3
o part_b
v 2 0 0
v 3 0 0
v 2 1 0
f 4 5 6
";
        std::fs::write(&obj_path, obj_src).unwrap();
        let path_str = obj_path.to_string_lossy().replace('\\', "/");
        let script = format!(
            "clear()\n$asm = import(\"{}\") | rot(-90, 0, 0) | mat(\"brass\")\n",
            path_str
        );
        let res = dsl::execute_bary_pipe(d.shared(), &script)
            .expect("multi-part OBJ import pipe");
        assert_eq!(res["entities"].as_u64(), Some(2));
        let eng = d.shared().engine.lock().unwrap();
        for ent in eng.scene().entities.values() {
            assert!(
                ent.material_id.is_some(),
                "entity '{}' missed mat() from multi-part import() group",
                ent.name
            );
            assert!(
                (ent.transform.rotation * bary_math::Vec3::Y).z.abs() > 0.95,
                "entity '{}' missed rot(-90,0,0) from multi-part import() group",
                ent.name
            );
        }
        let _ = std::fs::remove_file(&obj_path);
    }

    #[test]
    fn bary_pipe_env_and_mat_full_optics_and_pbr_parity() {
        let d = test_dispatcher();
        let script = r#"
clear()
env("daylight", tm="aces", turbidity=3.8, ozone=1.4, fog=0.02, fog_falloff=0.35, fog_g=0.72, fog_color=[0.7, 0.8, 0.9], bloom=0.14, bloom_thresh=1.1, ca=0.002, grain=0.03, bokeh=8, shutter=180)
$a = cube(1, 1, 1) | mat("chrome", cc_rough=0.15, aniso=0.85, aniso_rot=0.5, irid=0.6, irid_ior=1.45, irid_nm=520, double_sided=true)
$b = sphere(0.5) | mat("velvet", sheen=0.9, sheen_color=[0.9, 0.7, 0.6], sheen_rough=0.35, sss=0.4, sss_color=[1.0, 0.4, 0.3], abs_color=[0.2, 0.8, 0.5], abs_dist=0.25, alpha=0.65, alpha_mode="mask", alpha_cutoff=0.42)
$c = cylinder(0.3, 1.0) | mat(color=[0.2, 0.5, 0.9], alpha=0.5)
"#;
        dsl::execute_bary_pipe(d.shared(), script).expect("full env + mat parity script");
        let eng = d.shared().engine.lock().unwrap();
        let env = &eng.scene().environment;
        assert_eq!(env.tone_mapper, bary_scene::ToneMapper::AcesFilmic);
        assert!((env.turbidity - 3.8).abs() < 1e-4);
        assert!((env.ozone - 1.4).abs() < 1e-4);
        assert!((env.fog_density - 0.02).abs() < 1e-5);
        assert!((env.fog_height_falloff - 0.35).abs() < 1e-4);
        assert!((env.fog_anisotropy - 0.72).abs() < 1e-4);
        assert!((env.fog_albedo[2] - 0.9).abs() < 1e-4);
        assert!((env.bloom_threshold - 1.1).abs() < 1e-4);
        assert!((env.chromatic_aberration - 0.002).abs() < 1e-5);
        assert!((env.film_grain - 0.03).abs() < 1e-4);
        assert_eq!(env.bokeh_blades, 8);
        assert!((env.shutter_angle - 0.5).abs() < 1e-4); // 180 deg cinema shutter -> 0.5 fraction

        let ents: Vec<_> = eng.scene().entities.values().collect();
        assert_eq!(ents.len(), 3);
        let m0 = &eng.scene().materials[&ents[0].material_id.unwrap()];
        assert!((m0.clearcoat_roughness - 0.15).abs() < 1e-4);
        assert!((m0.anisotropy - 0.85).abs() < 1e-4);
        assert!((m0.anisotropy_rotation - 0.5).abs() < 1e-4);
        assert!((m0.iridescence - 0.6).abs() < 1e-4);
        assert!((m0.iridescence_ior - 1.45).abs() < 1e-4);
        assert!((m0.iridescence_thickness_nm - 520.0).abs() < 1e-3);
        assert!(m0.double_sided);

        let m1 = &eng.scene().materials[&ents[1].material_id.unwrap()];
        assert!((m1.sheen - 0.9).abs() < 1e-4);
        assert!((m1.sheen_tint[0] - 0.9).abs() < 1e-4);
        assert!((m1.sheen_roughness - 0.35).abs() < 1e-4);
        assert!((m1.subsurface - 0.4).abs() < 1e-4);
        assert!((m1.subsurface_color[1] - 0.4).abs() < 1e-4);
        assert!((m1.absorption_color[1] - 0.8).abs() < 1e-4);
        assert!((m1.absorption_distance - 0.25).abs() < 1e-4);
        assert!((m1.base_color[3] - 0.65).abs() < 1e-4);
        assert_eq!(m1.alpha_mode, bary_scene::AlphaMode::Mask);
        assert!((m1.alpha_cutoff - 0.42).abs() < 1e-4);

        let m2 = &eng.scene().materials[&ents[2].material_id.unwrap()];
        assert!((m2.base_color[3] - 0.5).abs() < 1e-4);
        assert_eq!(m2.alpha_mode, bary_scene::AlphaMode::Blend);
    }

    #[test]
    fn dsl_camera_ortho_material_sss_radius_and_vertex_color_pipe() {
        let d = test_dispatcher();
        let script = r##"
clear()
$a = box(1, 2, 1) | color(bottom=[1, 0, 0], top=[0, 0, 1]) | mat(color=[1, 1, 1], sss=0.5, sss_color=[0.9, 0.5, 0.3], sss_radius=[1.0, 0.35, 0.15], normal_scale=1.75)
$b = sphere(0.5) | move(2, 0, 0) | color("#00ff00", alpha=0.8)
cam("auto", ortho=2.5, focus=4.2, fstop=2.8)
"##;
        dsl::execute_bary_pipe(d.shared(), script).expect("ortho + sss_radius + vertex color script");
        let eng = d.shared().engine.lock().unwrap();
        let cam = eng.scene().active_camera();
        assert!((cam.ortho_half_height - 2.5).abs() < 1e-4);
        assert!((cam.dof_focus_distance - 4.2).abs() < 1e-4);
        assert!(cam.dof_aperture > 0.0);

        let ents: Vec<_> = eng.scene().entities.values().collect();
        assert_eq!(ents.len(), 2);
        let m0 = &eng.scene().materials[&ents[0].material_id.unwrap()];
        assert!((m0.subsurface_radius[0] - 1.0).abs() < 1e-4);
        assert!((m0.subsurface_radius[1] - 0.35).abs() < 1e-4);
        assert!((m0.subsurface_radius[2] - 0.15).abs() < 1e-4);
        assert!((m0.normal_scale - 1.75).abs() < 1e-4);

        let mesh0 = &eng.scene().meshes[&ents[0].mesh_id.unwrap()].mesh;
        assert!(mesh0.vertices.iter().any(|v| v.color[0] > 0.99 && v.color[2] < 0.01));
        assert!(mesh0.vertices.iter().any(|v| v.color[2] > 0.99 && v.color[0] < 0.01));

        let mesh1 = &eng.scene().meshes[&ents[1].mesh_id.unwrap()].mesh;
        assert!(mesh1.vertices.iter().all(|v| v.color[1] > 0.99 && (v.color[3] - 0.8).abs() < 1e-4));
    }

    #[test]
    fn dsl_twist_taper_and_color_axis_preserve_shared_mesh_cow() {
        let d = test_dispatcher();
        let script = r#"
clear()
$row = box(1, 2, 1) | array(2, [3, 0, 0])
$twisted = box(1, 2, 1) | twist(90, axis="y") | taper(-0.5, axis="y") | color(bottom=[1, 0, 0], top=[0, 0, 1], axis="x")
"#;
        dsl::execute_bary_pipe(d.shared(), script).expect("twist + taper + x-gradient script");
        let eng = d.shared().engine.lock().unwrap();
        let twisted_ent = eng
            .scene()
            .entities
            .values()
            .find(|e| e.name.contains("twisted"))
            .expect("twisted entity");
        let m = &eng.scene().meshes[&twisted_ent.mesh_id.unwrap()].mesh;
        let top_r = m
            .vertices
            .iter()
            .filter(|v| v.position[1] > 0.5)
            .map(|v| (v.position[0].powi(2) + v.position[2].powi(2)).sqrt())
            .fold(0.0f32, f32::max);
        let bot_r = m
            .vertices
            .iter()
            .filter(|v| v.position[1] < -0.5)
            .map(|v| (v.position[0].powi(2) + v.position[2].powi(2)).sqrt())
            .fold(0.0f32, f32::max);
        assert!(
            (top_r / bot_r - 0.5).abs() < 0.05,
            "taper(-0.5) should halve top radius vs bottom ({top_r} vs {bot_r})"
        );
        // X-axis gradient sets red on -X and blue on +X
        assert!(m.vertices.iter().any(|v| v.position[0] < 0.0 && v.color[0] > 0.9));
        assert!(m.vertices.iter().any(|v| v.position[0] > 0.0 && v.color[2] > 0.9));
    }
}
