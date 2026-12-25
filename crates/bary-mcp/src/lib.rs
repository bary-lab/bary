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

pub use audit::{AuditIssue, AutofixAction, AutofixOptions, run_scene_audit, run_scene_autofix};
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
            resp["result"]["isError"].is_null(),
            "tool {name} returned error: {resp}"
        );
        let text = resp["result"]["content"][0]["text"].as_str().unwrap();
        serde_json::from_str(text).unwrap()
    }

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
        assert_eq!(list["result"]["resources"].as_array().unwrap().len(), 2);

        for uri in ["bary://scene/summary", "bary://scene/history"] {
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
}
