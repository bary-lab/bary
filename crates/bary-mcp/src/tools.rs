#[cfg(feature = "full-tools")]
use crate::audit::{AutofixOptions, run_scene_audit, run_scene_autofix};
use crate::protocol::{ToolCallOutput, ToolDefinition};
use crate::state::SharedEngine;
use base64::Engine as _;
use bary_command::{Command, CommandSource};
#[cfg(feature = "full-tools")]
use bary_geo::{BooleanOp, CinemaAssetSpec, GeoNodeGraph, PrimitiveSpec, RigidBodyState, SculptStroke};
#[cfg(feature = "full-tools")]
use bary_math::Ray;
use bary_math::Vec3;
use crate::render_types::{OffscreenRenderRequest, PathTraceConfig, ShadingMode};
#[cfg(feature = "full-tools")]
use bary_scene::{
    CameraId, InterpolationMode, LightId, LightKind, MaterialId, ProceduralSurface,
    ShaderNodeGraph, SkyModel, SpatialRelation, ToneMapper, TrackTarget,
};
use bary_scene::{Camera, EntityId};
use serde_json::Value;
use std::path::PathBuf;

/// Deserialize a typed MCP argument from a JSON `Value` by routing through the single shared
/// `serde_json::from_slice` (`SliceRead`) deserializer, eliminating ~100 KiB of duplicate
/// `Deserialize::<serde_json::Value>` monomorphizations across `Command` & asset enums.
#[cfg(feature = "full-tools")]
fn from_json_val<T: serde::de::DeserializeOwned>(val: &Value) -> Result<T, serde_json::Error> {
    let bytes = serde_json::to_vec(val)?;
    serde_json::from_slice(&bytes)
}

#[cfg(feature = "full-tools")]
fn parse_tool_catalog(raw: &[u8]) -> Vec<ToolDefinition> {
    let Ok(Value::Array(items)) = serde_json::from_slice::<Value>(raw) else {
        return Vec::new();
    };
    items
        .into_iter()
        .filter_map(|mut v| {
            let obj = v.as_object_mut()?;
            let name = obj.remove("name")?.as_str()?.to_string();
            let description = obj.remove("description")?.as_str()?.to_string();
            let input_schema = obj.remove("inputSchema")?;
            Some(ToolDefinition {
                name: std::borrow::Cow::Owned(name),
                description: std::borrow::Cow::Owned(description),
                input_schema,
            })
        })
        .collect()
}

/// Cached deflate-compressed full 78-tool MCP schema catalog (`full-tools` feature).
#[cfg(feature = "full-tools")]
fn cached_full_tools() -> &'static [ToolDefinition] {
    static FULL_TOOLS: std::sync::OnceLock<Vec<ToolDefinition>> = std::sync::OnceLock::new();
    FULL_TOOLS.get_or_init(|| {
        const COMPRESSED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/tools_full.bin"));
        let raw = miniz_oxide::inflate::decompress_to_vec(COMPRESSED)
            .expect("inflate embedded MCP full tool catalog");
        parse_tool_catalog(&raw)
    })
}

/// Full list of MCP tools (explicit IDs, zero implicit context, atomic batches,
/// spatial intelligence, and multi-view visual feedback).
/// In `bary-lite` (compiled without `full-tools`), returns the ultra-compact 5-tool Slim surface.
#[cfg(not(feature = "full-tools"))]
pub fn list_tools() -> Vec<ToolDefinition> {
    list_tools_slim()
}

/// Full list of MCP tools (explicit IDs, zero implicit context, atomic batches,
/// spatial intelligence, and multi-view visual feedback).
#[cfg(feature = "full-tools")]
pub fn list_tools() -> Vec<ToolDefinition> {
    cached_full_tools().to_vec()
}

/// Ultra-compact Slim MCP tool surface (5 tools, < 1,000 tokens total!) — default for `bary mcp`
/// so AI coding agents (Claude Code, Cursor, Codex) pay minimal context overhead while retaining
/// full CAD, CSG, audit/autofix, multi-format export, and GPU cinema path-tracing power.
pub fn list_tools_slim() -> Vec<ToolDefinition> {
    const SLIM_SPECS: &[(&str, &str, &str)] = &[
        (
            "bary_run",
            "Run Bary-Pipe 3D/CAD/Cinema script (primitives, parametric math, inline CSG cut/union, bevel/shell/extrude/inset/mirror, semantic place(on=\"$a.top\"), PBR mats, lighting, audit, export STL/3MF/SVG/GLB/USD/HTML, GPU pathtrace). Call bary_spec once if you need syntax.",
            r#"{"type":"object","required":["script"],"properties":{"script":{"type":"string"},"skip_renders":{"type":"boolean"},"skip_exports":{"type":"boolean"}}}"#,
        ),
        (
            "bary_eval",
            "Fast zero-GPU topology, watertightness, volume, surface area, shell count, AABB, and verify-3d penetration/floating audit (optional script & deterministic autofix).",
            r#"{"type":"object","properties":{"script":{"type":"string"},"autofix":{"type":"boolean"}}}"#,
        ),
        (
            "bary_render",
            "Render scene to inline PNG via GPU path tracer (mode: fast|pathtrace|quad|cpu|pbr).",
            r#"{"type":"object","properties":{"mode":{"type":"string","enum":["fast","pathtrace","quad","cpu","pbr"]},"width":{"type":"integer"},"height":{"type":"integer"},"samples":{"type":"integer"},"save_path":{"type":"string"},"include_image":{"type":"boolean"}}}"#,
        ),
        (
            "bary_scene",
            "Scene ops: summary, inspect, undo, redo, snapshot, restore, clear, export.",
            r#"{"type":"object","required":["action"],"properties":{"action":{"type":"string","enum":["summary","inspect","undo","redo","snapshot","restore","clear","export"]},"entity_id":{"type":"integer"},"name":{"type":"string"},"path":{"type":"string"}}}"#,
        ),
        (
            "bary_spec",
            "Return compact Bary-Pipe DSL syntax & material presets (~850 tokens).",
            r#"{"type":"object","properties":{}}"#,
        ),
    ];
    SLIM_SPECS
        .iter()
        .map(|&(name, description, schema)| ToolDefinition {
            name: std::borrow::Cow::Borrowed(name),
            description: std::borrow::Cow::Borrowed(description),
            input_schema: serde_json::from_str(schema).unwrap_or(Value::Null),
        })
        .collect()
}

/// Distinguishes protocol-level unknown tool errors (`-32602`) from runtime tool execution errors (`isError: true`).
#[derive(Debug, Clone)]
pub enum ToolDispatchError {
    UnknownTool(String),
    Execution(String),
}

pub fn call_tool(shared: &SharedEngine, name: &str, args: Value) -> ToolCallOutput {
    match call_tool_checked(shared, name, args) {
        Ok(out) => out,
        Err(ToolDispatchError::UnknownTool(t)) => ToolCallOutput::error(format!("unknown tool '{t}'")),
        Err(ToolDispatchError::Execution(msg)) => ToolCallOutput::error(msg),
    }
}

pub fn call_tool_checked(
    shared: &SharedEngine,
    name: &str,
    args: Value,
) -> Result<ToolCallOutput, ToolDispatchError> {
    if !is_known_tool(name) {
        return Err(ToolDispatchError::UnknownTool(name.to_string()));
    }
    dispatch_tool(shared, name, args).map_err(ToolDispatchError::Execution)
}

pub fn is_known_tool(name: &str) -> bool {
    #[cfg(feature = "full-tools")]
    {
        cached_full_tools().iter().any(|t| t.name == name)
    }
    #[cfg(not(feature = "full-tools"))]
    {
        matches!(
            name,
            "bary_run"
                | "bary_eval"
                | "bary_render"
                | "bary_scene"
                | "bary_spec"
                | "scene_summary"
                | "scene_inspect"
                | "scene_undo"
                | "scene_redo"
                | "scene_snapshot"
                | "scene_restore"
                | "scene_save"
                | "scene_clear"
                | "viewport_render"
                | "io_export"
                | "pathtrace_render"
                | "cinema_render_sequence"
        )
    }
}

#[inline(never)]
fn t_obj(pairs: &[(&str, Value)]) -> Value {
    let mut m = serde_json::Map::with_capacity(pairs.len());
    for (k, v) in pairs {
        m.insert((*k).into(), v.clone());
    }
    Value::Object(m)
}

#[inline(never)]
fn t_f3(v: [f32; 3]) -> Value {
    Value::Array(vec![Value::from(v[0]), Value::from(v[1]), Value::from(v[2])])
}

#[inline(never)]
fn t_f4(v: [f32; 4]) -> Value {
    Value::Array(vec![
        Value::from(v[0]),
        Value::from(v[1]),
        Value::from(v[2]),
        Value::from(v[3]),
    ])
}

#[inline(never)]
fn t_aabb(aabb: Option<bary_math::Aabb>, with_center: bool) -> Value {
    match aabb {
        Some(b) if with_center => t_obj(&[
            ("min", t_f3(b.min.to_array())),
            ("max", t_f3(b.max.to_array())),
            ("center", t_f3(b.center().to_array())),
            ("size", t_f3(b.size().to_array())),
        ]),
        Some(b) => t_obj(&[
            ("min", t_f3(b.min.to_array())),
            ("max", t_f3(b.max.to_array())),
            ("size", t_f3(b.size().to_array())),
        ]),
        None => Value::Null,
    }
}

#[inline(never)]
fn t_kv_out(k: &str, v: Value) -> ToolCallOutput {
    ToolCallOutput::text(t_obj(&[(k, v)]))
}

fn dispatch_tool(shared: &SharedEngine, name: &str, args: Value) -> Result<ToolCallOutput, String> {
    match name {
        "bary_run" => {
            let script = args
                .get("script")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "bary_run requires string 'script'".to_string())?;
            let opts = crate::dsl::PipeOptions {
                skip_renders: args
                    .get("skip_renders")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                skip_exports: args
                    .get("skip_exports")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
            };
            let result = crate::dsl::execute_bary_pipe_with_options(shared, script, opts)?;
            Ok(ToolCallOutput::text(result))
        }
        "bary_eval" => {
            if let Some(script) = args.get("script").and_then(|v| v.as_str())
                && !script.trim().is_empty()
            {
                let opts = crate::dsl::PipeOptions {
                    skip_renders: true,
                    skip_exports: true,
                };
                crate::dsl::execute_bary_pipe_with_options(shared, script, opts)?;
            }
            let autofix = args
                .get("autofix")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let eval = crate::eval::eval_scene_json(shared, autofix)?;
            Ok(ToolCallOutput::text(eval))
        }
        "bary_render" => {
            let mode = args
                .get("mode")
                .and_then(|v| v.as_str())
                .unwrap_or("fast");
            let mut fwd = serde_json::Map::new();
            fwd.insert("width".into(), Value::from(args.get("width").and_then(|v| v.as_u64()).unwrap_or(960) as u32));
            fwd.insert("height".into(), Value::from(args.get("height").and_then(|v| v.as_u64()).unwrap_or(540) as u32));
            fwd.insert("include_image".into(), Value::Bool(args.get("include_image").and_then(|v| v.as_bool()).unwrap_or(true)));
            if let Some(p) = args.get("save_path").and_then(|v| v.as_str()) {
                fwd.insert("save_path".into(), Value::from(p));
            }
            let target = match mode {
                "quad" | "cpu" | "pbr" => {
                    fwd.insert("shading".into(), Value::from("pbr"));
                    fwd.insert("quad_view".into(), Value::Bool(mode == "quad"));
                    "viewport_render"
                }
                _ => {
                    let (def_spp, def_b) = if mode == "fast" { (16, 4) } else { (64, 8) };
                    fwd.insert("samples".into(), Value::from(args.get("samples").and_then(|v| v.as_u64()).unwrap_or(def_spp) as u32));
                    fwd.insert("max_bounces".into(), Value::from(args.get("bounces").and_then(|v| v.as_u64()).unwrap_or(def_b) as u32));
                    fwd.insert("denoise".into(), Value::Bool(true));
                    "pathtrace_render"
                }
            };
            dispatch_tool(shared, target, Value::Object(fwd))
        }
        "bary_scene" => {
            let action = req_str(&args, "action")?;
            let empty_obj = || Value::Object(serde_json::Map::new());
            match action {
                "summary" => dispatch_tool(shared, "scene_summary", empty_obj()),
                "inspect" => dispatch_tool(shared, "scene_inspect", args),
                "undo" => dispatch_tool(shared, "scene_undo", empty_obj()),
                "redo" => dispatch_tool(shared, "scene_redo", empty_obj()),
                "snapshot" => dispatch_tool(shared, "scene_snapshot", args),
                "restore" => dispatch_tool(shared, "scene_restore", args),
                "clear" => dispatch_tool(shared, "scene_clear", t_obj(&[("reset_studio", Value::Bool(false))])),
                "export" => {
                    let path = req_str(&args, "path")?;
                    let lower = path.to_ascii_lowercase();
                    if lower.ends_with(".barys") {
                        dispatch_tool(shared, "scene_save", t_obj(&[("path", Value::from(path))]))
                    } else if lower.ends_with(".html") || lower.ends_with(".htm") {
                        dispatch_tool(
                            shared,
                            "export_bary_web_html",
                            t_obj(&[("path", Value::from(path)), ("include_html", Value::Bool(false))]),
                        )
                    } else if lower.ends_with(".bary.json") {
                        dispatch_tool(
                            shared,
                            "export_bary_ir",
                            t_obj(&[("path", Value::from(path)), ("include_ir", Value::Bool(false))]),
                        )
                    } else {
                        dispatch_tool(shared, "io_export", t_obj(&[("path", Value::from(path))]))
                    }
                }
                other => Err(format!("unknown bary_scene action '{other}'")),
            }
        }
        "bary_spec" => Ok(ToolCallOutput {
            content: vec![crate::protocol::ToolContent::Text {
                text: crate::eval::BARY_PIPE_SPEC.to_string(),
            }],
            is_error: None,
        }),
        #[cfg(feature = "full-tools")]
        "mesh_cleanup" => {
            let eid = EntityId(req_u64(&args, "entity_id")?);
            let weld_eps = opt_f32(&args, "weld_eps").unwrap_or(1e-4);
            let area_eps = opt_f32(&args, "area_eps").unwrap_or(1e-10);
            let mut report = bary_geo::MeshCleanReport::default();
            {
                let mut eng = shared.engine.lock().map_err(|e| e.to_string())?;
                eng.commit_external_mutation(
                    format!("Clean Mesh #{eid}"),
                    CommandSource::Mcp,
                    |scene| {
                        let mid = scene
                            .entities
                            .get(&eid)
                            .and_then(|e| e.mesh_id)
                            .ok_or(bary_command::CommandError::Scene(
                                bary_scene::SceneError::EntityNotFound(eid),
                            ))?;
                        let asset = scene.meshes.get_mut(&mid).ok_or(
                            bary_command::CommandError::Scene(
                                bary_scene::SceneError::EntityNotFound(eid),
                            ),
                        )?;
                        report = asset.mesh.clean_mesh(weld_eps, area_eps);
                        Ok(())
                    },
                )
                .map_err(|e| e.to_string())?;
            }
            shared.notify_changed();
            Ok(ToolCallOutput::text(t_obj(&[
                ("entity_id", Value::from(eid.0)),
                ("report", serde_json::to_value(report).unwrap_or(Value::Null)),
            ])))
        }
        "scene_summary" => {
            let tag_filter = args.get("tag_filter").and_then(|v| v.as_str());
            let eng = shared.engine.lock().map_err(|e| e.to_string())?;
            let scene = eng.scene();
            let entities: Vec<Value> = scene
                .entities
                .values()
                .filter(|e| match tag_filter {
                    Some(t) => e.tags.iter().any(|x| x == t),
                    None => true,
                })
                .map(|e| {
                    let aabb = scene.world_aabb(e.id);
                    t_obj(&[
                        ("entity_id", Value::from(e.id.0)),
                        ("name", Value::from(e.name.as_str())),
                        ("parent", e.parent.map(|p| Value::from(p.0)).unwrap_or(Value::Null)),
                        ("visible", Value::Bool(e.visible)),
                        ("translation", t_f3(e.transform.translation.to_array())),
                        ("rotation_deg", t_f3(e.transform.euler_deg().to_array())),
                        ("scale", t_f3(e.transform.scale.to_array())),
                        ("material_id", e.material_id.map(|m| Value::from(m.0)).unwrap_or(Value::Null)),
                        ("mesh_id", e.mesh_id.map(|m| Value::from(m.0)).unwrap_or(Value::Null)),
                        ("tags", Value::Array(e.tags.iter().map(|s| Value::from(s.as_str())).collect())),
                        ("world_aabb", t_aabb(aabb, false)),
                    ])
                })
                .collect();
            let materials: Vec<Value> = scene
                .materials
                .values()
                .map(|m| {
                    t_obj(&[
                        ("material_id", Value::from(m.id.0)),
                        ("name", Value::from(m.name.as_str())),
                        ("base_color", t_f4(m.base_color)),
                        ("metallic", Value::from(m.metallic)),
                        ("roughness", Value::from(m.roughness)),
                        ("transmission", Value::from(m.transmission)),
                        ("emissive", t_f3(m.emissive)),
                        ("emissive_strength", Value::from(m.emissive_strength)),
                    ])
                })
                .collect();
            let lights: Vec<Value> = scene
                .lights
                .values()
                .map(|l| {
                    t_obj(&[
                        ("light_id", Value::from(l.id.0)),
                        ("name", Value::from(l.name.as_str())),
                        ("kind", serde_json::to_value(l.kind).unwrap_or(Value::Null)),
                        ("position", t_f3(l.position.to_array())),
                        ("direction", t_f3(l.direction.to_array())),
                        ("color", t_f3(l.color)),
                        ("intensity", Value::from(l.intensity)),
                        ("enabled", Value::Bool(l.enabled)),
                    ])
                })
                .collect();
            let cameras: Vec<Value> = scene
                .cameras
                .values()
                .map(|c| {
                    t_obj(&[
                        ("camera_id", Value::from(c.id.0)),
                        ("name", Value::from(c.name.as_str())),
                        ("active", Value::Bool(c.id == scene.active_camera)),
                        ("position", t_f3(c.position.to_array())),
                        ("target", t_f3(c.target.to_array())),
                        ("fov_y_deg", Value::from(c.fov_y_deg)),
                    ])
                })
                .collect();
            Ok(ToolCallOutput::text(t_obj(&[
                ("scene_name", Value::from(scene.name.as_str())),
                ("version", Value::from(scene.version)),
                ("total_triangles", Value::from(scene.total_triangles())),
                ("total_vertices", Value::from(scene.total_vertices())),
                ("undo_depth", Value::from(eng.undo_depth())),
                ("redo_depth", Value::from(eng.redo_depth())),
                ("snapshots", Value::Array(eng.snapshot_names().into_iter().map(Value::String).collect())),
                ("entities", Value::Array(entities)),
                ("materials", Value::Array(materials)),
                ("lights", Value::Array(lights)),
                ("cameras", Value::Array(cameras)),
            ])))
        }
        "scene_inspect" => {
            let eng = shared.engine.lock().map_err(|e| e.to_string())?;
            let scene = eng.scene();
            let eid = if let Some(id) = args.get("entity_id").and_then(|v| v.as_u64()) {
                EntityId(id)
            } else if let Some(n) = args.get("name").and_then(|v| v.as_str()) {
                scene
                    .find_entity_by_name(n)
                    .ok_or_else(|| format!("entity named '{n}' not found"))?
            } else {
                return Err("provide entity_id or name".into());
            };
            let ent = scene
                .entities
                .get(&eid)
                .ok_or_else(|| format!("entity {eid} not found"))?;
            let world_aabb = scene.world_aabb(eid);
            let mesh_info = ent
                .mesh_id
                .and_then(|mid| scene.meshes.get(&mid))
                .map(|m| {
                    let stats = m.mesh.topology_stats();
                    t_obj(&[
                        ("mesh_id", Value::from(m.id.0)),
                        ("name", Value::from(m.name.as_str())),
                        ("vertices", Value::from(stats.vertex_count)),
                        ("triangles", Value::from(stats.triangle_count)),
                        ("boundary_edges", Value::from(stats.boundary_edges)),
                        ("non_manifold_edges", Value::from(stats.non_manifold_edges)),
                        ("watertight", Value::Bool(stats.is_watertight_manifold())),
                    ])
                })
                .unwrap_or(Value::Null);
            #[cfg(feature = "full-tools")]
            {
                let material_info = ent
                    .material_id
                    .and_then(|mid| scene.materials.get(&mid))
                    .and_then(|m| serde_json::to_value(m).ok())
                    .unwrap_or(Value::Null);
                Ok(ToolCallOutput::text(t_obj(&[
                    ("entity", serde_json::to_value(ent).unwrap_or(Value::Null)),
                    ("euler_deg", t_f3(ent.transform.euler_deg().to_array())),
                    ("world_aabb", t_aabb(world_aabb, true)),
                    ("mesh", mesh_info),
                    ("material", material_info),
                ])))
            }
            #[cfg(not(feature = "full-tools"))]
            {
                let material_info = ent
                    .material_id
                    .and_then(|mid| scene.materials.get(&mid))
                    .map(|m| {
                        t_obj(&[
                            ("id", Value::from(m.id.0)),
                            ("name", Value::from(m.name.as_str())),
                            ("base_color", t_f4(m.base_color)),
                            ("metallic", Value::from(m.metallic)),
                            ("roughness", Value::from(m.roughness)),
                            ("ior", Value::from(m.ior)),
                            ("transmission", Value::from(m.transmission)),
                        ])
                    })
                    .unwrap_or(Value::Null);
                let ent_val = t_obj(&[
                    ("id", Value::from(ent.id.0)),
                    ("name", Value::from(ent.name.as_str())),
                    ("parent", ent.parent.map(|p| Value::from(p.0)).unwrap_or(Value::Null)),
                    ("visible", Value::Bool(ent.visible)),
                    ("translation", t_f3(ent.transform.translation.to_array())),
                    ("scale", t_f3(ent.transform.scale.to_array())),
                    ("mesh_id", ent.mesh_id.map(|m| Value::from(m.0)).unwrap_or(Value::Null)),
                    ("material_id", ent.material_id.map(|m| Value::from(m.0)).unwrap_or(Value::Null)),
                    ("tags", Value::Array(ent.tags.iter().map(|s| Value::from(s.as_str())).collect())),
                ]);
                Ok(ToolCallOutput::text(t_obj(&[
                    ("entity", ent_val),
                    ("euler_deg", t_f3(ent.transform.euler_deg().to_array())),
                    ("world_aabb", t_aabb(world_aabb, true)),
                    ("mesh", mesh_info),
                    ("material", material_info),
                ])))
            }
        }
        #[cfg(feature = "full-tools")]
        "scene_batch" => {
            let label = args
                .get("label")
                .and_then(|v| v.as_str())
                .unwrap_or("MCP Batch")
                .to_string();
            let dry_run = args
                .get("dry_run")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let cmds_val = args
                .get("commands")
                .ok_or_else(|| "missing 'commands' array".to_string())?;
            let cmds: Vec<Command> =
                from_json_val(cmds_val).map_err(|e| format!("invalid commands: {e}"))?;
            let res = {
                let mut eng = shared.engine.lock().map_err(|e| e.to_string())?;
                eng.execute_batch(cmds, label, CommandSource::Mcp, dry_run)
                    .map_err(|e| e.to_string())?
            };
            if !dry_run {
                shared.notify_changed();
            }
            Ok(ToolCallOutput::text(res))
        }
        "scene_undo" => {
            let label = {
                let mut eng = shared.engine.lock().map_err(|e| e.to_string())?;
                eng.undo(CommandSource::Mcp).map_err(|e| e.to_string())?
            };
            shared.notify_changed();
            Ok(t_kv_out("undone", Value::String(label)))
        }
        "scene_redo" => {
            let label = {
                let mut eng = shared.engine.lock().map_err(|e| e.to_string())?;
                eng.redo(CommandSource::Mcp).map_err(|e| e.to_string())?
            };
            shared.notify_changed();
            Ok(t_kv_out("redone", Value::String(label)))
        }
        "scene_snapshot" => {
            let snap_name = req_str(&args, "name")?;
            let mut eng = shared.engine.lock().map_err(|e| e.to_string())?;
            eng.create_snapshot(snap_name);
            Ok(t_kv_out("snapshot", Value::from(snap_name)))
        }
        "scene_restore" => {
            let snap_name = req_str(&args, "name")?;
            {
                let mut eng = shared.engine.lock().map_err(|e| e.to_string())?;
                eng.restore_snapshot(snap_name, CommandSource::Mcp)
                    .map_err(|e| e.to_string())?;
            }
            shared.notify_changed();
            Ok(t_kv_out("restored", Value::from(snap_name)))
        }
        "scene_save" => {
            let path = req_str(&args, "path")?;
            let eng = shared.engine.lock().map_err(|e| e.to_string())?;
            eng.save_project(path).map_err(|e| e.to_string())?;
            Ok(t_kv_out("saved", Value::from(path)))
        }
        #[cfg(feature = "full-tools")]
        "scene_load" => {
            let path = req_str(&args, "path")?;
            {
                let mut eng = shared.engine.lock().map_err(|e| e.to_string())?;
                eng.load_project(path, CommandSource::Mcp)
                    .map_err(|e| e.to_string())?;
            }
            shared.notify_changed();
            Ok(t_kv_out("loaded", Value::from(path)))
        }
        "scene_clear" => {
            let reset_studio = args
                .get("reset_studio")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let res = exec_one(shared, Command::ClearScene { reset_studio })?;
            Ok(ToolCallOutput::text(res))
        }
        #[cfg(feature = "full-tools")]
        "entity_create_primitive" => {
            let prim_val = args
                .get("primitive")
                .ok_or_else(|| "missing 'primitive'".to_string())?;
            let primitive: PrimitiveSpec =
                from_json_val(prim_val).map_err(|e| format!("invalid primitive: {e}"))?;
            let cmd = Command::CreatePrimitive {
                name: req_str(&args, "name")?.to_string(),
                primitive,
                translation: opt_vec3(&args, "translation").unwrap_or([0.0, 0.0, 0.0]),
                rotation_deg: opt_vec3(&args, "rotation_deg").unwrap_or([0.0, 0.0, 0.0]),
                scale: opt_vec3(&args, "scale").unwrap_or([1.0, 1.0, 1.0]),
                material_id: args
                    .get("material_id")
                    .and_then(|v| v.as_u64())
                    .map(MaterialId),
                parent: args.get("parent").and_then(|v| v.as_u64()).map(EntityId),
                tags: opt_string_vec(&args, "tags").unwrap_or_default(),
                metadata: args.get("metadata").cloned().unwrap_or(Value::Null),
            };
            Ok(ToolCallOutput::text(exec_one(shared, cmd)?))
        }
        #[cfg(feature = "full-tools")]
        "entity_transform" => {
            let cmd = Command::TransformEntity {
                entity_id: EntityId(req_u64(&args, "entity_id")?),
                translation: opt_vec3(&args, "translation"),
                rotation_deg: opt_vec3(&args, "rotation_deg"),
                scale: opt_vec3(&args, "scale"),
                relative: args
                    .get("relative")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
            };
            Ok(ToolCallOutput::text(exec_one(shared, cmd)?))
        }
        #[cfg(feature = "full-tools")]
        "entity_duplicate" => {
            let cmd = Command::DuplicateEntity {
                entity_id: EntityId(req_u64(&args, "entity_id")?),
                new_name: args.get("new_name").and_then(|v| v.as_str()).map(String::from),
                offset: opt_vec3(&args, "offset").unwrap_or([0.0, 0.0, 0.0]),
            };
            Ok(ToolCallOutput::text(exec_one(shared, cmd)?))
        }
        #[cfg(feature = "full-tools")]
        "entity_delete" => {
            let cmd = Command::DeleteEntity {
                entity_id: EntityId(req_u64(&args, "entity_id")?),
                recursive: args
                    .get("recursive")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true),
            };
            Ok(ToolCallOutput::text(exec_one(shared, cmd)?))
        }
        #[cfg(feature = "full-tools")]
        "entity_set_parent" => {
            let cmd = Command::SetParent {
                entity_id: EntityId(req_u64(&args, "entity_id")?),
                parent: args.get("parent").and_then(|v| v.as_u64()).map(EntityId),
            };
            Ok(ToolCallOutput::text(exec_one(shared, cmd)?))
        }
        #[cfg(feature = "full-tools")]
        "entity_set_tags" => {
            let cmd = Command::SetTags {
                entity_id: EntityId(req_u64(&args, "entity_id")?),
                tags: opt_string_vec(&args, "tags").ok_or_else(|| "missing 'tags'".to_string())?,
            };
            Ok(ToolCallOutput::text(exec_one(shared, cmd)?))
        }
        #[cfg(feature = "full-tools")]
        "entity_set_visibility" => {
            let cmd = Command::SetVisibility {
                entity_id: EntityId(req_u64(&args, "entity_id")?),
                visible: args
                    .get("visible")
                    .and_then(|v| v.as_bool())
                    .ok_or_else(|| "missing 'visible'".to_string())?,
            };
            Ok(ToolCallOutput::text(exec_one(shared, cmd)?))
        }
        #[cfg(feature = "full-tools")]
        "material_create" => {
            let cmd = Command::CreateMaterial {
                name: req_str(&args, "name")?.to_string(),
                base_color: opt_vec4(&args, "base_color").unwrap_or([0.8, 0.8, 0.8, 1.0]),
                metallic: opt_f32(&args, "metallic").unwrap_or(0.0),
                roughness: opt_f32(&args, "roughness").unwrap_or(0.45),
                emissive: opt_vec3(&args, "emissive").unwrap_or([0.0, 0.0, 0.0]),
                emissive_strength: opt_f32(&args, "emissive_strength").unwrap_or(0.0),
                ior: opt_f32(&args, "ior").unwrap_or(1.5),
                transmission: opt_f32(&args, "transmission").unwrap_or(0.0),
                clearcoat: opt_f32(&args, "clearcoat").unwrap_or(0.0),
            };
            Ok(ToolCallOutput::text(exec_one(shared, cmd)?))
        }
        #[cfg(feature = "full-tools")]
        "material_update" => {
            let mid = MaterialId(req_u64(&args, "material_id")?);
            let cmd = Command::UpdateMaterial {
                material_id: mid,
                name: args.get("name").and_then(|v| v.as_str()).map(String::from),
                base_color: opt_vec4(&args, "base_color"),
                metallic: opt_f32(&args, "metallic"),
                roughness: opt_f32(&args, "roughness"),
                emissive: opt_vec3(&args, "emissive"),
                emissive_strength: opt_f32(&args, "emissive_strength"),
                ior: opt_f32(&args, "ior"),
                transmission: opt_f32(&args, "transmission"),
                clearcoat: opt_f32(&args, "clearcoat"),
            };
            let res = exec_one(shared, cmd)?;
            let ccr = opt_f32(&args, "clearcoat_roughness");
            let sss = opt_f32(&args, "subsurface");
            let sss_col = opt_vec3(&args, "subsurface_color");
            let sss_rad = opt_vec3(&args, "subsurface_radius");
            let sheen = opt_f32(&args, "sheen");
            let sheen_tint = opt_vec3(&args, "sheen_tint");
            let sheen_roughness = opt_f32(&args, "sheen_roughness");
            let aniso = opt_f32(&args, "anisotropy");
            let abs_col = opt_vec3(&args, "absorption_color");
            let abs_dist = opt_f32(&args, "absorption_distance");
            let disp = opt_f32(&args, "dispersion");
            let norm_scale = opt_f32(&args, "normal_scale");
            let proc_surf: Option<ProceduralSurface> = args
                .get("procedural_surface")
                .map(from_json_val)
                .transpose()
                .map_err(|e| format!("invalid procedural_surface: {e}"))?;
            if (ccr.is_some()
                || sss.is_some()
                || sss_col.is_some()
                || sss_rad.is_some()
                || sheen.is_some()
                || sheen_tint.is_some()
                || sheen_roughness.is_some()
                || aniso.is_some()
                || abs_col.is_some()
                || abs_dist.is_some()
                || disp.is_some()
                || norm_scale.is_some()
                || proc_surf.is_some())
                && let Ok(mut eng) = shared.engine.lock()
            {
                if let Some(m) = eng.scene_mut().materials.get_mut(&mid) {
                    if let Some(v) = ccr { m.clearcoat_roughness = v.clamp(0.0, 1.0); }
                    if let Some(v) = sss { m.subsurface = v.clamp(0.0, 1.0); }
                    if let Some(v) = sss_col { m.subsurface_color = v; }
                    if let Some(v) = sss_rad { m.subsurface_radius = [v[0].max(0.001), v[1].max(0.001), v[2].max(0.001)]; }
                    if let Some(v) = sheen { m.sheen = v.clamp(0.0, 1.0); }
                    if let Some(v) = sheen_tint { m.sheen_tint = v; }
                    if let Some(v) = sheen_roughness { m.sheen_roughness = v.clamp(0.0, 1.0); }
                    if let Some(v) = aniso { m.anisotropy = v.clamp(0.0, 1.0); }
                    if let Some(v) = abs_col { m.absorption_color = v; }
                    if let Some(v) = abs_dist { m.absorption_distance = v.max(0.0005); }
                    if let Some(v) = disp { m.dispersion = v.clamp(0.0, 0.25); }
                    if let Some(v) = norm_scale { m.normal_scale = v.clamp(0.0, 10.0); }
                    if let Some(ps) = proc_surf { m.procedural_surface = ps; }
                }
                eng.scene_mut().bump_version();
            }
            Ok(ToolCallOutput::text(res))
        }
        #[cfg(feature = "full-tools")]
        "material_assign" => {
            let cmd = Command::AssignMaterial {
                entity_id: EntityId(req_u64(&args, "entity_id")?),
                material_id: MaterialId(req_u64(&args, "material_id")?),
            };
            Ok(ToolCallOutput::text(exec_one(shared, cmd)?))
        }
        #[cfg(feature = "full-tools")]
        "light_create" => {
            let kind: LightKind = from_json_val(
                args.get("kind")
                    .ok_or_else(|| "missing 'kind'".to_string())?,
            )
            .map_err(|e| format!("invalid light kind: {e}"))?;
            let cmd = Command::CreateLight {
                name: req_str(&args, "name")?.to_string(),
                kind,
                position: opt_vec3(&args, "position").unwrap_or([0.0, 5.0, 0.0]),
                direction: opt_vec3(&args, "direction").unwrap_or([-0.5, -0.8, -0.3]),
                color: opt_vec3(&args, "color").unwrap_or([1.0, 1.0, 1.0]),
                intensity: opt_f32(&args, "intensity").unwrap_or(3.0),
                range: opt_f32(&args, "range").unwrap_or(25.0),
                cast_shadows: args
                    .get("cast_shadows")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true),
            };
            let res = exec_one(shared, cmd)?;
            let size = args.get("size").and_then(|v| v.as_array()).and_then(|a| {
                if a.len() >= 2 {
                    Some([a[0].as_f64()? as f32, a[1].as_f64()? as f32])
                } else {
                    None
                }
            });
            let inner_cone = opt_f32(&args, "inner_cone_deg");
            let outer_cone = opt_f32(&args, "outer_cone_deg");
            let spread = opt_f32(&args, "spread_deg");
            let vis = args.get("visible_to_camera").and_then(|v| v.as_bool());
            let target_pt = opt_vec3(&args, "target");
            let unit_opt = args
                .get("unit")
                .and_then(|v| v.as_str())
                .and_then(bary_scene::LightUnit::from_str_opt);
            if (size.is_some()
                || inner_cone.is_some()
                || outer_cone.is_some()
                || spread.is_some()
                || vis.is_some()
                || target_pt.is_some()
                || unit_opt.is_some())
                && let Some(lid) = res.light_id
                && let Ok(mut eng) = shared.engine.lock()
            {
                if let Some(l) = eng.scene_mut().lights.get_mut(&lid) {
                    if let Some(s) = size { l.size = [s[0].max(0.02), s[1].max(0.02)]; }
                    if let Some(ic) = inner_cone { l.inner_cone_deg = ic.clamp(1.0, 88.0); }
                    if let Some(oc) = outer_cone { l.outer_cone_deg = oc.clamp(l.inner_cone_deg + 0.5, 89.5); }
                    if let Some(sp) = spread { l.spread_deg = sp.clamp(5.0, 180.0); }
                    if let Some(v) = vis { l.visible_to_camera = v; }
                    if let Some(u) = unit_opt { l.unit = u; }
                    if let Some(tgt) = target_pt {
                        let d = (Vec3::from_array(tgt) - l.position).normalize_or(Vec3::NEG_Y);
                        l.direction = d;
                        l.up = if d.y.abs() > 0.98 { Vec3::Z } else { Vec3::Y };
                    }
                }
                eng.scene_mut().bump_version();
            }
            Ok(ToolCallOutput::text(res))
        }
        #[cfg(feature = "full-tools")]
        "light_update" => {
            let lid = LightId(req_u64(&args, "light_id")?);
            let cmd = Command::UpdateLight {
                light_id: lid,
                position: opt_vec3(&args, "position"),
                direction: opt_vec3(&args, "direction"),
                color: opt_vec3(&args, "color"),
                intensity: opt_f32(&args, "intensity"),
                range: opt_f32(&args, "range"),
                cast_shadows: args.get("cast_shadows").and_then(|v| v.as_bool()),
                enabled: args.get("enabled").and_then(|v| v.as_bool()),
            };
            let res = exec_one(shared, cmd)?;
            let size = args.get("size").and_then(|v| v.as_array()).and_then(|a| {
                if a.len() >= 2 {
                    Some([a[0].as_f64()? as f32, a[1].as_f64()? as f32])
                } else {
                    None
                }
            });
            let inner_cone = opt_f32(&args, "inner_cone_deg");
            let outer_cone = opt_f32(&args, "outer_cone_deg");
            let spread = opt_f32(&args, "spread_deg");
            let vis = args.get("visible_to_camera").and_then(|v| v.as_bool());
            if (size.is_some()
                || inner_cone.is_some()
                || outer_cone.is_some()
                || spread.is_some()
                || vis.is_some())
                && let Ok(mut eng) = shared.engine.lock()
            {
                if let Some(l) = eng.scene_mut().lights.get_mut(&lid) {
                    if let Some(s) = size { l.size = [s[0].max(0.02), s[1].max(0.02)]; }
                    if let Some(ic) = inner_cone { l.inner_cone_deg = ic.clamp(1.0, 88.0); }
                    if let Some(oc) = outer_cone { l.outer_cone_deg = oc.clamp(l.inner_cone_deg + 0.5, 89.5); }
                    if let Some(sp) = spread { l.spread_deg = sp.clamp(5.0, 180.0); }
                    if let Some(v) = vis { l.visible_to_camera = v; }
                }
                eng.scene_mut().bump_version();
            }
            Ok(ToolCallOutput::text(res))
        }
        #[cfg(feature = "full-tools")]
        "light_delete" => {
            let cmd = Command::DeleteLight {
                light_id: LightId(req_u64(&args, "light_id")?),
            };
            Ok(ToolCallOutput::text(exec_one(shared, cmd)?))
        }
        #[cfg(feature = "full-tools")]
        "camera_create" => {
            let cmd = Command::CreateCamera {
                name: req_str(&args, "name")?.to_string(),
                position: opt_vec3(&args, "position")
                    .ok_or_else(|| "missing 'position'".to_string())?,
                target: opt_vec3(&args, "target").ok_or_else(|| "missing 'target'".to_string())?,
                fov_y_deg: opt_f32(&args, "fov_y_deg").unwrap_or(45.0),
                set_active: args
                    .get("set_active")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true),
            };
            Ok(ToolCallOutput::text(exec_one(shared, cmd)?))
        }
        #[cfg(feature = "full-tools")]
        "camera_update" => {
            let cam_id = args.get("camera_id").and_then(|v| v.as_u64()).map(CameraId);
            let ortho_hh = opt_f32(&args, "ortho_half_height");
            let cmd = Command::UpdateCamera {
                camera_id: cam_id,
                position: opt_vec3(&args, "position"),
                target: opt_vec3(&args, "target"),
                fov_y_deg: opt_f32(&args, "fov_y_deg"),
                near: opt_f32(&args, "near"),
                far: opt_f32(&args, "far"),
                shift_x: opt_f32(&args, "shift_x"),
                shift_y: opt_f32(&args, "shift_y"),
                set_active: args
                    .get("set_active")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
            };
            let out = exec_one(shared, cmd)?;
            if let Some(hh) = ortho_hh {
                let mut guard = shared.engine.lock().map_err(|_| "scene lock poisoned".to_string())?;
                let scene = guard.scene_mut();
                let cid = cam_id.unwrap_or(scene.active_camera);
                if let Some(c) = scene.cameras.get_mut(&cid) {
                    c.ortho_half_height = if hh.is_finite() && hh > 1e-4 { hh } else { 0.0 };
                    scene.bump_version();
                }
            }
            Ok(ToolCallOutput::text(out))
        }
        #[cfg(feature = "full-tools")]
        "camera_frame_targets" => {
            let entity_ids = args
                .get("entity_ids")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_u64().map(EntityId))
                        .collect()
                })
                .unwrap_or_default();
            let cmd = Command::FrameTargets {
                camera_id: args.get("camera_id").and_then(|v| v.as_u64()).map(CameraId),
                entity_ids,
                view_direction: opt_vec3(&args, "view_direction"),
                padding: opt_f32(&args, "padding").unwrap_or(1.35),
            };
            Ok(ToolCallOutput::text(exec_one(shared, cmd)?))
        }
        #[cfg(feature = "full-tools")]
        "environment_update" => {
            let cmd = Command::UpdateEnvironment {
                sky_zenith: opt_vec3(&args, "sky_zenith"),
                sky_horizon: opt_vec3(&args, "sky_horizon"),
                ground_color: opt_vec3(&args, "ground_color"),
                sun_direction: opt_vec3(&args, "sun_direction"),
                sun_color: opt_vec3(&args, "sun_color"),
                ambient_intensity: opt_f32(&args, "ambient_intensity"),
                exposure: opt_f32(&args, "exposure"),
                show_grid: args.get("show_grid").and_then(|v| v.as_bool()),
            };
            Ok(ToolCallOutput::text(exec_one(shared, cmd)?))
        }
        #[cfg(feature = "full-tools")]
        "spatial_bounds" => {
            let eng = shared.engine.lock().map_err(|e| e.to_string())?;
            let scene = eng.scene();
            let aabb = if let Some(id) = args.get("entity_id").and_then(|v| v.as_u64()) {
                scene
                    .world_aabb(EntityId(id))
                    .ok_or_else(|| format!("entity {id} not found"))?
            } else {
                scene.scene_bounds(false)
            };
            Ok(ToolCallOutput::text(t_obj(&[
                ("valid", Value::from(aabb.is_valid())),
                ("min", t_f3(aabb.min.to_array())),
                ("max", t_f3(aabb.max.to_array())),
                ("center", t_f3(aabb.center().to_array())),
                ("size", t_f3(aabb.size().to_array())),
                ("volume", Value::from(aabb.volume())),
            ])))
        }
        #[cfg(feature = "full-tools")]
        "spatial_measure" => {
            let a = EntityId(req_u64(&args, "entity_a")?);
            let b = EntityId(req_u64(&args, "entity_b")?);
            let eng = shared.engine.lock().map_err(|e| e.to_string())?;
            let scene = eng.scene();
            let ba = scene
                .world_aabb(a)
                .ok_or_else(|| format!("entity {a} not found"))?;
            let bb = scene
                .world_aabb(b)
                .ok_or_else(|| format!("entity {b} not found"))?;
            Ok(ToolCallOutput::text(t_obj(&[
                ("center_distance", Value::from(ba.center().distance(bb.center()))),
                ("surface_aabb_gap", Value::from(ba.distance_to_aabb(&bb))),
                ("overlapping", Value::from(ba.overlaps(&bb, 1e-4))),
                ("delta_a_to_b", t_f3((bb.center() - ba.center()).to_array())),
            ])))
        }
        #[cfg(feature = "full-tools")]
        "spatial_place_relative" => {
            let relation: SpatialRelation = from_json_val(
                args.get("relation")
                    .ok_or_else(|| "missing 'relation'".to_string())?,
            )
            .map_err(|e| format!("invalid relation: {e}"))?;
            let cmd = Command::PlaceRelative {
                entity_id: EntityId(req_u64(&args, "entity_id")?),
                target_id: args.get("target_id").and_then(|v| v.as_u64()).map(EntityId),
                relation,
                gap: opt_f32(&args, "gap").unwrap_or(0.0),
            };
            Ok(ToolCallOutput::text(exec_one(shared, cmd)?))
        }
        #[cfg(feature = "full-tools")]
        "spatial_raycast" => {
            let origin = Vec3::from_array(
                opt_vec3(&args, "origin").ok_or_else(|| "missing 'origin'".to_string())?,
            );
            let dir = Vec3::from_array(
                opt_vec3(&args, "direction").ok_or_else(|| "missing 'direction'".to_string())?,
            );
            let max_dist = opt_f32(&args, "max_distance").unwrap_or(200.0);
            let mut eng = shared.engine.lock().map_err(|e| e.to_string())?;
            let hit = eng.scene_mut().raycast(&Ray::new(origin, dir), max_dist);
            Ok(ToolCallOutput::text(t_obj(&[
                ("hit", Value::from(hit.is_some())),
                ("result", serde_json::to_value(hit).unwrap_or(Value::Null)),
            ])))
        }
        #[cfg(feature = "full-tools")]
        "spatial_check_overlap" => {
            let eps = opt_f32(&args, "epsilon").unwrap_or(0.002);
            let ignore_env = args
                .get("ignore_environment")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let eng = shared.engine.lock().map_err(|e| e.to_string())?;
            let overlaps = eng.scene().check_overlaps(eps, ignore_env);
            Ok(ToolCallOutput::text(t_obj(&[
                ("overlap_count", Value::from(overlaps.len())),
                ("overlaps", serde_json::to_value(overlaps).unwrap_or(Value::Null)),
            ])))
        }
        "viewport_render" => {
            let width = args
                .get("width")
                .and_then(|v| v.as_u64())
                .unwrap_or(800)
                .clamp(64, 4096) as u32;
            let height = args
                .get("height")
                .and_then(|v| v.as_u64())
                .unwrap_or(600)
                .clamp(64, 4096) as u32;
            let shading: ShadingMode = match args.get("shading").and_then(|v| v.as_str()) {
                None | Some("pbr") => ShadingMode::Pbr,
                Some("wireframe") => ShadingMode::Wireframe,
                Some("normals") => ShadingMode::Normals,
                Some("depth") => ShadingMode::Depth,
                Some("entity_id") => ShadingMode::EntityId,
                Some("unlit") => ShadingMode::Unlit,
                Some("path_trace") => ShadingMode::PathTrace,
                Some(other) => return Err(format!("invalid shading mode: '{other}'")),
            };
            let quad_view = args
                .get("quad_view")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let show_grid = args
                .get("show_grid")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let show_wireframe_overlay = args
                .get("show_wireframe_overlay")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let include_image = args
                .get("include_image")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let save_path = args.get("save_path").and_then(|v| v.as_str()).map(PathBuf::from);

            let scene_snapshot = {
                let eng = shared.engine.lock().map_err(|e| e.to_string())?;
                eng.scene().clone()
            };

            let camera_override = build_camera_override(&args, &scene_snapshot);

            let req = OffscreenRenderRequest {
                width,
                height,
                shading,
                show_grid,
                show_wireframe_overlay,
                quad_view,
                selected_entity: None,
                camera_override,
            };

            let frame = shared.viewport.render_offscreen(&scene_snapshot, &req)?;
            let meta = t_obj(&[
                ("width", Value::from(frame.width)),
                ("height", Value::from(frame.height)),
                ("shading", serde_json::to_value(shading).unwrap_or(Value::Null)),
                ("quad_view", Value::from(quad_view)),
                ("render_ms", Value::from(frame.render_ms)),
                ("draw_calls", Value::from(frame.draw_calls)),
                ("triangles", Value::from(frame.triangles)),
                ("mean_luminance", Value::from(frame.mean_luminance())),
            ]);
            finalize_render_output(&frame, save_path, include_image, meta)
        }
        #[cfg(feature = "full-tools")]
        "io_import" => {
            let path = req_str(&args, "path")?;
            let anim_time = args.get("anim_time").and_then(|v| v.as_f64()).map(|v| v as f32);
            let mut imported = Vec::new();
            {
                let mut eng = shared.engine.lock().map_err(|e| e.to_string())?;
                eng.commit_external_mutation(
                    format!("Import {path}"),
                    CommandSource::Mcp,
                    |scene| {
                        imported = bary_io::import_asset_at_time(scene, path, anim_time).map_err(|e| {
                            bary_command::CommandError::Scene(
                                bary_scene::SceneError::InvalidArgument(e.to_string()),
                            )
                        })?;
                        Ok(())
                    },
                )
                .map_err(|e| e.to_string())?;
            }
            shared.notify_changed();
            Ok(ToolCallOutput::text(t_obj(&[
                ("imported_count", Value::from(imported.len())),
                ("entity_ids", serde_json::to_value(imported).unwrap_or(Value::Null)),
            ])))
        }
        "io_export" => {
            let path = req_str(&args, "path")?;
            let eng = shared.engine.lock().map_err(|e| e.to_string())?;
            bary_io::export_asset(eng.scene(), path).map_err(|e| e.to_string())?;
            Ok(t_kv_out("exported", Value::from(path)))
        }
        #[cfg(feature = "full-tools")]
        "mesh_extrude_faces" => {
            let cmd = Command::MeshExtrude {
                entity_id: EntityId(req_u64(&args, "entity_id")?),
                face_indices: opt_usize_vec(&args, "face_indices").unwrap_or_default(),
                normal_filter: opt_vec3(&args, "normal_filter"),
                min_dot: opt_f32(&args, "min_dot").unwrap_or(0.85),
                distance: opt_f32(&args, "distance")
                    .ok_or_else(|| "missing 'distance'".to_string())?,
                direction: opt_vec3(&args, "direction"),
            };
            Ok(ToolCallOutput::text(exec_one(shared, cmd)?))
        }
        #[cfg(feature = "full-tools")]
        "mesh_inset_faces" => {
            let cmd = Command::MeshInset {
                entity_id: EntityId(req_u64(&args, "entity_id")?),
                face_indices: opt_usize_vec(&args, "face_indices").unwrap_or_default(),
                normal_filter: opt_vec3(&args, "normal_filter"),
                min_dot: opt_f32(&args, "min_dot").unwrap_or(0.85),
                thickness: opt_f32(&args, "thickness")
                    .ok_or_else(|| "missing 'thickness'".to_string())?,
                depth: opt_f32(&args, "depth").unwrap_or(0.0),
            };
            Ok(ToolCallOutput::text(exec_one(shared, cmd)?))
        }
        #[cfg(feature = "full-tools")]
        "mesh_bevel" => {
            let cmd = Command::MeshBevel {
                entity_id: EntityId(req_u64(&args, "entity_id")?),
                width: opt_f32(&args, "width").unwrap_or(0.14),
                segments: args.get("segments").and_then(|v| v.as_u64()).unwrap_or(1) as u32,
            };
            Ok(ToolCallOutput::text(exec_one(shared, cmd)?))
        }
        #[cfg(feature = "full-tools")]
        "mesh_subdivide" => {
            let cmd = Command::MeshSubdivide {
                entity_id: EntityId(req_u64(&args, "entity_id")?),
                iterations: args.get("iterations").and_then(|v| v.as_u64()).unwrap_or(1) as u32,
            };
            Ok(ToolCallOutput::text(exec_one(shared, cmd)?))
        }
        #[cfg(feature = "full-tools")]
        "mesh_smooth" => {
            let cmd = Command::MeshSmooth {
                entity_id: EntityId(req_u64(&args, "entity_id")?),
                iterations: args.get("iterations").and_then(|v| v.as_u64()).unwrap_or(3) as u32,
                factor: opt_f32(&args, "factor").unwrap_or(0.4),
            };
            Ok(ToolCallOutput::text(exec_one(shared, cmd)?))
        }
        #[cfg(feature = "full-tools")]
        "mesh_mirror" => {
            let cmd = Command::MeshMirror {
                entity_id: EntityId(req_u64(&args, "entity_id")?),
                axis: req_u64(&args, "axis")? as u8,
                keep_original: args
                    .get("keep_original")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true),
            };
            Ok(ToolCallOutput::text(exec_one(shared, cmd)?))
        }
        #[cfg(feature = "full-tools")]
        "mesh_boolean" => {
            let op: BooleanOp = from_json_val(
                args.get("op")
                    .ok_or_else(|| "missing 'op'".to_string())?,
            )
            .map_err(|e| format!("invalid boolean op: {e}"))?;
            let cmd = Command::MeshBoolean {
                target_entity_id: EntityId(req_u64(&args, "target_entity_id")?),
                cutter_entity_id: EntityId(req_u64(&args, "cutter_entity_id")?),
                boolean_op: op,
                delete_cutter: args
                    .get("delete_cutter")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
            };
            Ok(ToolCallOutput::text(exec_one(shared, cmd)?))
        }
        #[cfg(feature = "full-tools")]
        "sculpt_stroke" => {
            let stroke: SculptStroke = from_json_val(
                args.get("stroke")
                    .ok_or_else(|| "missing 'stroke'".to_string())?,
            )
            .map_err(|e| format!("invalid sculpt stroke: {e}"))?;
            let cmd = Command::SculptMesh {
                entity_id: EntityId(req_u64(&args, "entity_id")?),
                stroke,
            };
            Ok(ToolCallOutput::text(exec_one(shared, cmd)?))
        }
        #[cfg(feature = "full-tools")]
        "geo_node_graph_set" => {
            let graph: GeoNodeGraph = from_json_val(
                args.get("graph")
                    .ok_or_else(|| "missing 'graph'".to_string())?,
            )
            .map_err(|e| format!("invalid geometry node graph: {e}"))?;
            let cmd = Command::SetGeoNodeGraph {
                entity_id: EntityId(req_u64(&args, "entity_id")?),
                graph,
            };
            Ok(ToolCallOutput::text(exec_one(shared, cmd)?))
        }
        #[cfg(feature = "full-tools")]
        "geo_node_graph_preset" => {
            let preset = req_str(&args, "preset")?;
            let graph = match preset {
                "terrain" => GeoNodeGraph::preset_procedural_terrain(),
                "radial_temple" => GeoNodeGraph::preset_radial_temple(),
                "scattered_crystals" => GeoNodeGraph::preset_scattered_crystals(),
                other => return Err(format!("unknown preset '{other}'")),
            };
            let cmd = Command::SetGeoNodeGraph {
                entity_id: EntityId(req_u64(&args, "entity_id")?),
                graph,
            };
            Ok(ToolCallOutput::text(exec_one(shared, cmd)?))
        }
        #[cfg(feature = "full-tools")]
        "geo_node_graph_inspect" => {
            let eid = EntityId(req_u64(&args, "entity_id")?);
            let eng = shared.engine.lock().map_err(|e| e.to_string())?;
            let ent = eng
                .scene()
                .entities
                .get(&eid)
                .ok_or_else(|| format!("entity {eid} not found"))?;
            Ok(ToolCallOutput::text(t_obj(&[
                ("entity_id", Value::from(eid.0)),
                ("geo_node_graph", serde_json::to_value(&ent.geo_node_graph).unwrap_or(Value::Null)),
            ])))
        }
        "pathtrace_render" => {
            let width = args
                .get("width")
                .and_then(|v| v.as_u64())
                .unwrap_or(800)
                .clamp(64, 4096) as u32;
            let height = args
                .get("height")
                .and_then(|v| v.as_u64())
                .unwrap_or(600)
                .clamp(64, 4096) as u32;
            let samples = args
                .get("samples")
                .and_then(|v| v.as_u64())
                .unwrap_or(48)
                .clamp(1, 1024) as u32;
            let max_bounces = args
                .get("max_bounces")
                .and_then(|v| v.as_u64())
                .unwrap_or(5)
                .clamp(1, 10) as u32;
            let denoise = args
                .get("denoise")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let aperture = opt_f32(&args, "aperture").unwrap_or(0.0).max(0.0);
            let focus_distance = opt_f32(&args, "focus_distance").unwrap_or(6.0).max(0.2);
            let include_image = args
                .get("include_image")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let save_path = args.get("save_path").and_then(|v| v.as_str()).map(PathBuf::from);

            let scene_snapshot = {
                let eng = shared.engine.lock().map_err(|e| e.to_string())?;
                eng.scene().clone()
            };
            let camera_override = build_camera_override(&args, &scene_snapshot);

            let cfg = PathTraceConfig {
                width,
                height,
                samples,
                max_bounces,
                denoise,
                aperture,
                focus_distance,
                sun_angular_deg: 0.65,
                camera_override,
                temporal_reuse: false,
                frame_index: 0,
                neural_denoiser: args
                    .get("neural_denoiser")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
            };
            let frame = shared.viewport.render_pathtrace(&scene_snapshot, &cfg)?;
            let meta = t_obj(&[
                ("renderer", Value::from(shared.viewport.renderer_label())),
                ("width", Value::from(frame.width)),
                ("height", Value::from(frame.height)),
                ("samples", Value::from(samples)),
                ("max_bounces", Value::from(max_bounces)),
                ("denoise", Value::from(denoise)),
                ("render_ms", Value::from(frame.render_ms)),
                ("triangles", Value::from(frame.triangles)),
                ("mean_luminance", Value::from(frame.mean_luminance())),
            ]);
            finalize_render_output(&frame, save_path, include_image, meta)
        }
        #[cfg(feature = "full-tools")]
        "shader_graph_preset" => {
            let mid = MaterialId(req_u64(&args, "material_id")?);
            let preset = req_str(&args, "preset")?;
            let res = args.get("resolution").and_then(|v| v.as_u64()).unwrap_or(256) as u32;
            let mut graph = match preset {
                "marble" => ShaderNodeGraph::preset_marble(),
                "wood" => ShaderNodeGraph::preset_wood(),
                "checker" => ShaderNodeGraph::preset_checker(),
                "cyber_grid" => ShaderNodeGraph::preset_cyber_grid(),
                "brushed_metal" => ShaderNodeGraph::preset_brushed_metal(),
                other => return Err(format!("unknown shader preset '{other}'")),
            };
            graph.resolution = res.clamp(32, 1024);
            Ok(ToolCallOutput::text(exec_one(
                shared,
                Command::SetShaderNodeGraph {
                    material_id: mid,
                    graph,
                },
            )?))
        }
        #[cfg(feature = "full-tools")]
        "shader_graph_set" => {
            let mid = MaterialId(req_u64(&args, "material_id")?);
            let graph: ShaderNodeGraph = from_json_val(
                args.get("graph")
                    .ok_or_else(|| "missing 'graph'".to_string())?,
            )
            .map_err(|e| format!("invalid shader graph: {e}"))?;
            Ok(ToolCallOutput::text(exec_one(
                shared,
                Command::SetShaderNodeGraph {
                    material_id: mid,
                    graph,
                },
            )?))
        }
        #[cfg(feature = "full-tools")]
        "anim_add_keyframe" => {
            let target: TrackTarget = from_json_val(
                args.get("target")
                    .ok_or_else(|| "missing 'target'".to_string())?,
            )
            .map_err(|e| format!("invalid track target: {e}"))?;
            let time = opt_f32(&args, "time").ok_or_else(|| "missing 'time'".to_string())?;
            let raw_arr = args
                .get("value")
                .and_then(|v| v.as_array())
                .ok_or_else(|| "missing 'value' array".to_string())?;
            let mut val = [0.0f32; 4];
            for (i, item) in raw_arr.iter().take(4).enumerate() {
                val[i] = item.as_f64().unwrap_or(0.0) as f32;
            }
            let interpolation: InterpolationMode = args
                .get("interpolation")
                .map(from_json_val)
                .transpose()
                .map_err(|e| format!("invalid interpolation: {e}"))?
                .unwrap_or(InterpolationMode::CubicBezier);
            Ok(ToolCallOutput::text(exec_one(
                shared,
                Command::AnimAddKeyframe {
                    target,
                    time,
                    value: val,
                    interpolation,
                },
            )?))
        }
        #[cfg(feature = "full-tools")]
        "anim_set_time" => {
            let time = opt_f32(&args, "time").ok_or_else(|| "missing 'time'".to_string())?;
            Ok(ToolCallOutput::text(exec_one(
                shared,
                Command::AnimSetTime { time },
            )?))
        }
        #[cfg(feature = "full-tools")]
        "anim_configure" => {
            Ok(ToolCallOutput::text(exec_one(
                shared,
                Command::AnimConfigure {
                    fps: opt_f32(&args, "fps"),
                    duration: opt_f32(&args, "duration"),
                    looping: args.get("looping").and_then(|v| v.as_bool()),
                },
            )?))
        }
        #[cfg(feature = "full-tools")]
        "anim_render_sequence" => {
            let out_dir = PathBuf::from(req_str(&args, "output_dir")?);
            std::fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
            let frames = args
                .get("frames")
                .and_then(|v| v.as_u64())
                .unwrap_or(60)
                .clamp(1, 600) as u32;
            let width = args.get("width").and_then(|v| v.as_u64()).unwrap_or(960) as u32;
            let height = args.get("height").and_then(|v| v.as_u64()).unwrap_or(540) as u32;
            let use_pt = args.get("pathtrace").and_then(|v| v.as_bool()).unwrap_or(false);
            let samples = args.get("samples").and_then(|v| v.as_u64()).unwrap_or(16) as u32;

            let mut scene_copy = {
                let eng = shared.engine.lock().map_err(|e| e.to_string())?;
                eng.scene().clone()
            };
            let dur = scene_copy.animation.duration.max(0.1);
            let mut total_ms = 0.0;
            for f in 0..frames {
                let t = if frames > 1 {
                    (f as f32 / (frames - 1) as f32) * dur
                } else {
                    0.0
                };
                scene_copy.evaluate_animation(t);
                let frame = if use_pt {
                    shared.viewport.render_pathtrace(
                        &scene_copy,
                        &PathTraceConfig {
                            width,
                            height,
                            samples,
                            max_bounces: 4,
                            denoise: true,
                            ..Default::default()
                        },
                    )?
                } else {
                    shared.viewport.render_offscreen(
                        &scene_copy,
                        &OffscreenRenderRequest {
                            width,
                            height,
                            shading: ShadingMode::Pbr,
                            ..Default::default()
                        },
                    )?
                };
                total_ms += frame.render_ms;
                frame.save_png(out_dir.join(format!("frame_{f:04}.png")))?;
            }
            Ok(ToolCallOutput::text(t_obj(&[
                ("output_dir", Value::from(out_dir.display().to_string())),
                ("frames_rendered", Value::from(frames)),
                ("width", Value::from(width)),
                ("height", Value::from(height)),
                ("pathtrace", Value::Bool(use_pt)),
                ("total_ms", Value::from(total_ms)),
                ("avg_ms_per_frame", Value::from(total_ms / frames as f64)),
            ])))
        }
        #[cfg(feature = "full-tools")]
        "rig_attach_chain" => {
            let eid = EntityId(req_u64(&args, "entity_id")?);
            let arr = args
                .get("bones")
                .and_then(|v| v.as_array())
                .ok_or_else(|| "missing 'bones' array".to_string())?;
            let mut bones = Vec::with_capacity(arr.len());
            for item in arr {
                let name = item
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Bone")
                    .to_string();
                let pos = opt_vec3(item, "position")
                    .ok_or_else(|| "bone missing 'position'".to_string())?;
                bones.push((name, pos));
            }
            Ok(ToolCallOutput::text(exec_one(
                shared,
                Command::RigAttachChain {
                    entity_id: eid,
                    bones,
                },
            )?))
        }
        #[cfg(feature = "full-tools")]
        "rig_pose_bone" => {
            Ok(ToolCallOutput::text(exec_one(
                shared,
                Command::RigPoseBone {
                    entity_id: EntityId(req_u64(&args, "entity_id")?),
                    bone_index: req_u64(&args, "bone_index")? as usize,
                    rotation_deg: opt_vec3(&args, "rotation_deg"),
                    translation: opt_vec3(&args, "translation"),
                },
            )?))
        }
        #[cfg(feature = "full-tools")]
        "physics_set_rigid_body" => {
            let body: Option<RigidBodyState> = match args.get("body") {
                Some(Value::Null) | None => None,
                Some(v) => Some(
                    from_json_val(v)
                        .map_err(|e| format!("invalid rigid body: {e}"))?,
                ),
            };
            Ok(ToolCallOutput::text(exec_one(
                shared,
                Command::PhysicsSetRigidBody {
                    entity_id: EntityId(req_u64(&args, "entity_id")?),
                    body,
                },
            )?))
        }
        #[cfg(feature = "full-tools")]
        "physics_attach_cloth" => {
            let pins = args
                .get("pinned_vertices")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_u64().map(|u| u as u32)).collect())
                .unwrap_or_default();
            Ok(ToolCallOutput::text(exec_one(
                shared,
                Command::PhysicsAttachCloth {
                    entity_id: EntityId(req_u64(&args, "entity_id")?),
                    pinned_vertices: pins,
                    stiffness: opt_f32(&args, "stiffness").unwrap_or(0.92),
                    wind: opt_vec3(&args, "wind").unwrap_or([0.6, 0.0, 0.2]),
                },
            )?))
        }
        #[cfg(feature = "full-tools")]
        "physics_step" => {
            let steps = args.get("steps").and_then(|v| v.as_u64()).unwrap_or(30) as u32;
            let dt = opt_f32(&args, "dt").unwrap_or(1.0 / 60.0);
            Ok(ToolCallOutput::text(exec_one(
                shared,
                Command::PhysicsStep { steps, dt },
            )?))
        }
        #[cfg(feature = "full-tools")]
        "physics_bake_to_keyframes" => {
            let frames = args.get("frames").and_then(|v| v.as_u64()).unwrap_or(90) as u32;
            let fps = opt_f32(&args, "fps").unwrap_or(30.0);
            Ok(ToolCallOutput::text(exec_one(
                shared,
                Command::PhysicsBakeToKeyframes { frames, fps },
            )?))
        }
        #[cfg(feature = "full-tools")]
        "ai_audit_scene" => {
            let check_exp = args
                .get("check_render_exposure")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let report = run_scene_audit(shared, check_exp)?;
            Ok(ToolCallOutput::text(report))
        }
        #[cfg(feature = "full-tools")]
        "ai_autofix_scene" => {
            let opts = AutofixOptions {
                check_render_exposure: args
                    .get("check_render_exposure")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                fix_floating: args
                    .get("fix_floating")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true),
                fix_overlaps: args
                    .get("fix_overlaps")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true),
                fix_transforms: args
                    .get("fix_transforms")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true),
                fix_degenerate_triangles: args
                    .get("fix_degenerate_triangles")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true),
                fix_lighting: args
                    .get("fix_lighting")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true),
                fix_camera: args
                    .get("fix_camera")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true),
                recompute_normals: args
                    .get("recompute_normals")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                max_penetration_separation: opt_f32(&args, "max_penetration_separation")
                    .unwrap_or(2.0)
                    .max(0.05),
            };
            let report = run_scene_autofix(shared, opts)?;
            Ok(ToolCallOutput::text(report))
        }
        #[cfg(feature = "full-tools")]
        "export_bary_ir" => {
            let pretty = args.get("pretty").and_then(|v| v.as_bool()).unwrap_or(true);
            let save_path = args.get("path").and_then(|v| v.as_str()).map(PathBuf::from);
            let include_ir = args
                .get("include_ir")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let ir = {
                let eng = shared.engine.lock().map_err(|e| e.to_string())?;
                bary_io::export_scene_to_bary_ir(eng.scene())
            };
            let ir_json = if pretty {
                ir.to_canonical_json().map_err(|e| e.to_string())?
            } else {
                ir.to_compact_json().map_err(|e| e.to_string())?
            };
            if let Some(ref path) = save_path {
                if let Some(parent) = path.parent()
                    && !parent.as_os_str().is_empty()
                {
                    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                std::fs::write(path, &ir_json).map_err(|e| e.to_string())?;
            }
            let mut out = t_obj(&[
                ("schema", Value::from(ir.schema.as_str())),
                ("version", Value::from(ir.version.as_str())),
                ("node_count", Value::from(ir.nodes.len())),
                ("material_count", Value::from(ir.materials.len())),
                ("light_count", Value::from(ir.lights.len())),
                ("camera_count", Value::from(ir.cameras.len())),
                ("bytes", Value::from(ir_json.len())),
                ("saved_path", save_path.map(|p| Value::from(p.display().to_string())).unwrap_or(Value::Null)),
            ]);
            if include_ir {
                out["ir_json"] = Value::from(ir_json);
                out["ir"] = serde_json::to_value(&ir).unwrap_or(Value::Null);
            }
            Ok(ToolCallOutput::text(out))
        }
        #[cfg(feature = "full-tools")]
        "import_bary_ir" => {
            let ir: bary_io::BarySceneIR = if let Some(raw) = args.get("json").and_then(|v| v.as_str()) {
                serde_json::from_slice(raw.as_bytes()).map_err(|e| format!("invalid BarySceneIR JSON: {e}"))?
            } else if let Some(obj) = args.get("ir") {
                from_json_val(obj)
                    .map_err(|e| format!("invalid BarySceneIR object: {e}"))?
            } else if let Some(path) = args.get("path").and_then(|v| v.as_str()) {
                let data = std::fs::read(path).map_err(|e| e.to_string())?;
                serde_json::from_slice(&data).map_err(|e| format!("invalid BarySceneIR file: {e}"))?
            } else {
                return Err("provide 'json', 'ir', or 'path'".into());
            };
            let imported_scene =
                bary_io::import_bary_ir_to_scene(&ir).map_err(|e| e.to_string())?;
            let summary = t_obj(&[
                ("schema", Value::from(ir.schema.as_str())),
                ("scene_name", Value::from(imported_scene.name.as_str())),
                ("entity_count", Value::from(imported_scene.entities.len())),
                ("material_count", Value::from(imported_scene.materials.len())),
                ("light_count", Value::from(imported_scene.lights.len())),
                ("camera_count", Value::from(imported_scene.cameras.len())),
                ("undoable", Value::from(true)),
            ]);
            {
                let mut eng = shared.engine.lock().map_err(|e| e.to_string())?;
                eng.commit_external_mutation(
                    format!("Import BarySceneIR v1 '{}'", imported_scene.name),
                    CommandSource::Mcp,
                    |scene| {
                        *scene = imported_scene;
                        Ok(())
                    },
                )
                .map_err(|e| e.to_string())?;
            }
            shared.notify_changed();
            Ok(ToolCallOutput::text(summary))
        }
        #[cfg(feature = "full-tools")]
        "export_bary_web_html" => {
            let save_path = args.get("path").and_then(|v| v.as_str()).map(PathBuf::from);
            let include_html = args
                .get("include_html")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let (title, html) = {
                let eng = shared.engine.lock().map_err(|e| e.to_string())?;
                let scene = eng.scene();
                let title = args
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or(&scene.name)
                    .to_string();
                let html = bary_io::export_scene_to_bary_web_html(scene, &title)
                    .map_err(|e| e.to_string())?;
                (title, html)
            };
            if let Some(ref path) = save_path {
                if let Some(parent) = path.parent()
                    && !parent.as_os_str().is_empty()
                {
                    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                std::fs::write(path, &html).map_err(|e| e.to_string())?;
            }
            let bytes = html.len();
            let mut out = t_obj(&[
                ("title", Value::from(title)),
                ("bytes", Value::from(bytes)),
                ("within_40kb_budget", Value::from(bytes < 40_960)),
                ("saved_path", save_path.map(|p| Value::from(p.display().to_string())).unwrap_or(Value::Null)),
            ]);
            if include_html {
                out["html"] = Value::from(html);
            }
            Ok(ToolCallOutput::text(out))
        }
        #[cfg(feature = "full-tools")]
        "viewport_render_turntable" => {
            let out_dir = PathBuf::from(req_str(&args, "output_dir")?);
            std::fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
            let frames = args
                .get("frames")
                .and_then(|v| v.as_u64())
                .unwrap_or(60)
                .clamp(1, 360) as u32;
            let width = args.get("width").and_then(|v| v.as_u64()).unwrap_or(960) as u32;
            let height = args.get("height").and_then(|v| v.as_u64()).unwrap_or(540) as u32;
            let use_pt = args.get("pathtrace").and_then(|v| v.as_bool()).unwrap_or(false);
            let samples = args.get("samples").and_then(|v| v.as_u64()).unwrap_or(24) as u32;

            let scene_copy = {
                let eng = shared.engine.lock().map_err(|e| e.to_string())?;
                eng.scene().clone()
            };
            let base_cam = scene_copy.active_camera().clone();
            let mut total_ms = 0.0;

            for f in 0..frames {
                let mut cam = base_cam.clone();
                let yaw = (f as f32 / frames as f32) * std::f32::consts::TAU;
                cam.orbit(yaw, 0.0);
                let frame = if use_pt {
                    shared.viewport.render_pathtrace(
                        &scene_copy,
                        &PathTraceConfig {
                            width,
                            height,
                            samples,
                            max_bounces: 4,
                            denoise: true,
                            camera_override: Some(cam),
                            ..Default::default()
                        },
                    )?
                } else {
                    shared.viewport.render_offscreen(
                        &scene_copy,
                        &OffscreenRenderRequest {
                            width,
                            height,
                            shading: ShadingMode::Pbr,
                            camera_override: Some(cam),
                            ..Default::default()
                        },
                    )?
                };
                total_ms += frame.render_ms;
                frame.save_png(out_dir.join(format!("frame_{f:04}.png")))?;
            }
            Ok(ToolCallOutput::text(t_obj(&[
                ("output_dir", Value::from(out_dir.display().to_string())),
                ("frames_rendered", Value::from(frames)),
                ("width", Value::from(width)),
                ("height", Value::from(height)),
                ("pathtrace", Value::Bool(use_pt)),
                ("total_ms", Value::from(total_ms)),
                ("avg_ms_per_frame", Value::from(total_ms / frames as f64)),
            ])))
        }
        #[cfg(feature = "full-tools")]
        "cinema_create_asset" => {
            let asset: CinemaAssetSpec = from_json_val(
                args.get("asset")
                    .ok_or_else(|| "missing 'asset'".to_string())?,
            )
            .map_err(|e| format!("invalid cinema asset: {e}"))?;
            Ok(ToolCallOutput::text(exec_one(
                shared,
                Command::CreateCinemaAsset {
                    name: req_str(&args, "name")?.to_string(),
                    asset,
                    translation: opt_vec3(&args, "translation").unwrap_or([0.0; 3]),
                    rotation_deg: opt_vec3(&args, "rotation_deg").unwrap_or([0.0; 3]),
                    scale: opt_vec3(&args, "scale").unwrap_or([1.0; 3]),
                    material_id: args.get("material_id").and_then(|v| v.as_u64()).map(MaterialId),
                    parent: args.get("parent").and_then(|v| v.as_u64()).map(EntityId),
                    tags: opt_string_vec(&args, "tags").unwrap_or_default(),
                },
            )?))
        }
        #[cfg(feature = "full-tools")]
        "cinema_create_material" => {
            #[cfg(feature = "full-tools")]
            let procedural_surface: Option<ProceduralSurface> = args
                .get("procedural_surface")
                .map(from_json_val)
                .transpose()
                .map_err(|e| format!("invalid procedural_surface: {e}"))?;
            #[cfg(not(feature = "full-tools"))]
            let procedural_surface = None;
            Ok(ToolCallOutput::text(exec_one(
                shared,
                Command::CreateCinemaMaterial {
                    name: req_str(&args, "name")?.to_string(),
                    preset: args.get("preset").and_then(|v| v.as_str()).map(String::from),
                    base_color: opt_vec4(&args, "base_color"),
                    metallic: opt_f32(&args, "metallic"),
                    roughness: opt_f32(&args, "roughness"),
                    emissive: opt_vec3(&args, "emissive"),
                    emissive_strength: opt_f32(&args, "emissive_strength"),
                    ior: opt_f32(&args, "ior"),
                    transmission: opt_f32(&args, "transmission"),
                    clearcoat: opt_f32(&args, "clearcoat"),
                    clearcoat_roughness: opt_f32(&args, "clearcoat_roughness"),
                    subsurface: opt_f32(&args, "subsurface"),
                    subsurface_color: opt_vec3(&args, "subsurface_color"),
                    subsurface_radius: opt_vec3(&args, "subsurface_radius"),
                    anisotropy: opt_f32(&args, "anisotropy"),
                    sheen: opt_f32(&args, "sheen"),
                    sheen_tint: opt_vec3(&args, "sheen_tint"),
                    absorption_color: opt_vec3(&args, "absorption_color"),
                    absorption_distance: opt_f32(&args, "absorption_distance"),
                    dispersion: opt_f32(&args, "dispersion"),
                    procedural_surface,
                },
            )?))
        }
        #[cfg(feature = "full-tools")]
        "cinema_add_area_light" => {
            let position = opt_vec3(&args, "position").ok_or_else(|| "missing 'position'".to_string())?;
            let target = opt_vec3(&args, "target").ok_or_else(|| "missing 'target'".to_string())?;
            let size = args
                .get("size")
                .and_then(|v| v.as_array())
                .and_then(|a| {
                    if a.len() >= 2 {
                        Some([a[0].as_f64()? as f32, a[1].as_f64()? as f32])
                    } else {
                        None
                    }
                })
                .unwrap_or([2.0, 2.0]);
            let is_disk = args
                .get("is_disk")
                .and_then(|v| v.as_bool())
                .unwrap_or_else(|| args.get("shape").and_then(|v| v.as_str()) == Some("disk"));
            let up_override = opt_vec3(&args, "up");
            let out_res = exec_one(
                shared,
                Command::CreateAreaLight {
                    name: req_str(&args, "name")?.to_string(),
                    is_disk,
                    position,
                    target,
                    size,
                    color: opt_vec3(&args, "color").unwrap_or([1.0, 1.0, 1.0]),
                    intensity: opt_f32(&args, "intensity").unwrap_or(10.0),
                    spread_deg: opt_f32(&args, "spread_deg").unwrap_or(150.0),
                    visible_to_camera: args
                        .get("visible_to_camera")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(true),
                },
            )?;
            let unit_opt = args
                .get("unit")
                .and_then(|v| v.as_str())
                .and_then(bary_scene::LightUnit::from_str_opt);
            if (up_override.is_some() || unit_opt.is_some())
                && let Some(lid) = out_res.light_id
                && let Ok(mut eng) = shared.engine.lock()
            {
                if let Some(l) = eng.scene_mut().lights.get_mut(&lid) {
                    if let Some(up_arr) = up_override {
                        let up_v = Vec3::from_array(up_arr);
                        if up_v.is_finite() && up_v.length_squared() > 1e-8 {
                            l.up = up_v.normalize();
                        }
                    }
                    if let Some(u) = unit_opt {
                        l.unit = u;
                    }
                }
                eng.scene_mut().bump_version();
            }
            Ok(ToolCallOutput::text(out_res))
        }
        #[cfg(feature = "full-tools")]
        "cinema_set_environment" => {
            let sky_model: Option<SkyModel> = args
                .get("sky_model")
                .map(from_json_val)
                .transpose()
                .map_err(|e| format!("invalid sky_model: {e}"))?;
            let tone_mapper: Option<ToneMapper> = args
                .get("tone_mapper")
                .map(from_json_val)
                .transpose()
                .map_err(|e| format!("invalid tone_mapper: {e}"))?;
            Ok(ToolCallOutput::text(exec_one(
                shared,
                Command::SetCinemaEnvironment {
                    sky_model,
                    sun_elevation_deg: opt_f32(&args, "sun_elevation_deg"),
                    sun_azimuth_deg: opt_f32(&args, "sun_azimuth_deg"),
                    turbidity: opt_f32(&args, "turbidity"),
                    ozone: opt_f32(&args, "ozone"),
                    hdri_path: args.get("hdri_path").and_then(|v| v.as_str()).map(String::from),
                    fog_density: opt_f32(&args, "fog_density"),
                    fog_height_falloff: opt_f32(&args, "fog_height_falloff"),
                    fog_anisotropy: opt_f32(&args, "fog_anisotropy"),
                    fog_albedo: opt_vec3(&args, "fog_albedo"),
                    tone_mapper,
                    exposure: opt_f32(&args, "exposure"),
                    ambient_intensity: opt_f32(&args, "ambient_intensity"),
                    bloom_intensity: opt_f32(&args, "bloom_intensity"),
                    bloom_threshold: opt_f32(&args, "bloom_threshold"),
                    vignette: opt_f32(&args, "vignette"),
                    chromatic_aberration: opt_f32(&args, "chromatic_aberration"),
                    film_grain: opt_f32(&args, "film_grain"),
                    bokeh_blades: args.get("bokeh_blades").and_then(|v| v.as_u64()).map(|u| u as u32),
                    shutter_angle: opt_f32(&args, "shutter_angle"),
                },
            )?))
        }
        #[cfg(feature = "full-tools")]
        "cinema_apply_lighting_rig" => {
            Ok(ToolCallOutput::text(exec_one(
                shared,
                Command::ApplyLightingRig {
                    preset: req_str(&args, "preset")?.to_string(),
                    target: opt_vec3(&args, "target").unwrap_or([0.0, 0.5, 0.0]),
                    scale: opt_f32(&args, "scale").unwrap_or(1.0),
                },
            )?))
        }
        #[cfg(feature = "full-tools")]
        "cinema_render_aov" => {
            let out_dir = PathBuf::from(req_str(&args, "output_dir")?);
            std::fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
            let width = args.get("width").and_then(|v| v.as_u64()).unwrap_or(1280) as u32;
            let height = args.get("height").and_then(|v| v.as_u64()).unwrap_or(720) as u32;
            let samples = args.get("samples").and_then(|v| v.as_u64()).unwrap_or(64) as u32;
            let max_bounces = args.get("max_bounces").and_then(|v| v.as_u64()).unwrap_or(6) as u32;
            let aperture = opt_f32(&args, "aperture").unwrap_or(0.0);
            let focus_distance = opt_f32(&args, "focus_distance").unwrap_or(4.0);
            let format = args
                .get("format")
                .and_then(|v| v.as_str())
                .unwrap_or("png")
                .to_ascii_lowercase();
            let include_image = args.get("include_image").and_then(|v| v.as_bool()).unwrap_or(true);

            let scene_snapshot = {
                let eng = shared.engine.lock().map_err(|e| e.to_string())?;
                eng.scene().clone()
            };
            let aovs = shared.viewport.render_pathtrace_aovs(
                &scene_snapshot,
                &PathTraceConfig {
                    width,
                    height,
                    samples,
                    max_bounces,
                    denoise: true,
                    aperture,
                    focus_distance,
                    ..Default::default()
                },
            )?;

            let write_png = matches!(format.as_str(), "png" | "all");
            let write_exr = matches!(format.as_str(), "exr" | "all");
            let write_npy = matches!(format.as_str(), "npy" | "all");
            if !write_png && !write_exr && !write_npy {
                return Err(format!(
                    "unsupported cinema_render_aov format '{format}' (expected png, exr, npy, or all)"
                ));
            }

            let mut written_files: Vec<String> = Vec::new();
            let beauty_png = if write_png || include_image {
                Some(aovs.beauty.to_png_bytes()?)
            } else {
                None
            };
            if write_png {
                if let Some(ref png) = beauty_png {
                    std::fs::write(out_dir.join("beauty.png"), png).map_err(|e| e.to_string())?;
                }
                save_rgba_png(&out_dir.join("albedo.png"), width, height, &aovs.albedo_rgba)?;
                save_rgba_png(&out_dir.join("normal.png"), width, height, &aovs.normal_rgba)?;
                save_rgba_png(&out_dir.join("depth.png"), width, height, &aovs.depth_rgba)?;
                save_rgba_png(&out_dir.join("motion.png"), width, height, &aovs.motion_rgba)?;
                save_rgba_png(&out_dir.join("entity_id.png"), width, height, &aovs.entity_id_rgba)?;
                written_files.extend(
                    ["beauty.png", "albedo.png", "normal.png", "depth.png", "motion.png", "entity_id.png"]
                        .into_iter()
                        .map(String::from),
                );
            }

            if write_exr {
                let w = aovs.beauty.width;
                let h = aovs.beauty.height;
                let n = (w * h) as usize;
                let mut br = Vec::with_capacity(n);
                let mut bg = Vec::with_capacity(n);
                let mut bb = Vec::with_capacity(n);
                for px in &aovs.beauty_hdr_f32 {
                    br.push(px[0]);
                    bg.push(px[1]);
                    bb.push(px[2]);
                }
                let mut ar = Vec::with_capacity(n);
                let mut ag = Vec::with_capacity(n);
                let mut ab = Vec::with_capacity(n);
                for px in &aovs.albedo_f32 {
                    ar.push(px[0]);
                    ag.push(px[1]);
                    ab.push(px[2]);
                }
                let mut nx = Vec::with_capacity(n);
                let mut ny = Vec::with_capacity(n);
                let mut nz = Vec::with_capacity(n);
                for px in &aovs.normal_f32 {
                    nx.push(px[0]);
                    ny.push(px[1]);
                    nz.push(px[2]);
                }
                let mut mx = Vec::with_capacity(n);
                let mut my = Vec::with_capacity(n);
                for px in &aovs.motion_f32 {
                    mx.push(px[0]);
                    my.push(px[1]);
                }
                let eid_f: Vec<f32> = aovs.entity_id_u32.iter().map(|&id| id as f32).collect();

                bary_io::write_exr_f32(
                    out_dir.join("beauty_hdr.exr"),
                    w,
                    h,
                    &[
                        bary_io::ExrChannel { name: "R", data: &br },
                        bary_io::ExrChannel { name: "G", data: &bg },
                        bary_io::ExrChannel { name: "B", data: &bb },
                    ],
                )?;
                bary_io::write_exr_f32(
                    out_dir.join("albedo.exr"),
                    w,
                    h,
                    &[
                        bary_io::ExrChannel { name: "R", data: &ar },
                        bary_io::ExrChannel { name: "G", data: &ag },
                        bary_io::ExrChannel { name: "B", data: &ab },
                    ],
                )?;
                bary_io::write_exr_f32(
                    out_dir.join("depth.exr"),
                    w,
                    h,
                    &[bary_io::ExrChannel { name: "Z", data: &aovs.depth_f32 }],
                )?;
                bary_io::write_exr_f32(
                    out_dir.join("normal.exr"),
                    w,
                    h,
                    &[
                        bary_io::ExrChannel { name: "X", data: &nx },
                        bary_io::ExrChannel { name: "Y", data: &ny },
                        bary_io::ExrChannel { name: "Z", data: &nz },
                    ],
                )?;
                bary_io::write_exr_f32(
                    out_dir.join("motion.exr"),
                    w,
                    h,
                    &[
                        bary_io::ExrChannel { name: "X", data: &mx },
                        bary_io::ExrChannel { name: "Y", data: &my },
                    ],
                )?;
                bary_io::write_exr_f32(
                    out_dir.join("aovs_float32.exr"),
                    w,
                    h,
                    &[
                        bary_io::ExrChannel { name: "R", data: &br },
                        bary_io::ExrChannel { name: "G", data: &bg },
                        bary_io::ExrChannel { name: "B", data: &bb },
                        bary_io::ExrChannel { name: "albedo.R", data: &ar },
                        bary_io::ExrChannel { name: "albedo.G", data: &ag },
                        bary_io::ExrChannel { name: "albedo.B", data: &ab },
                        bary_io::ExrChannel { name: "normal.X", data: &nx },
                        bary_io::ExrChannel { name: "normal.Y", data: &ny },
                        bary_io::ExrChannel { name: "normal.Z", data: &nz },
                        bary_io::ExrChannel { name: "depth.Z", data: &aovs.depth_f32 },
                        bary_io::ExrChannel { name: "motion.X", data: &mx },
                        bary_io::ExrChannel { name: "motion.Y", data: &my },
                        bary_io::ExrChannel { name: "entity_id.ID", data: &eid_f },
                    ],
                )?;
                written_files.extend(
                    [
                        "beauty_hdr.exr",
                        "albedo.exr",
                        "depth.exr",
                        "normal.exr",
                        "motion.exr",
                        "aovs_float32.exr",
                    ]
                    .into_iter()
                    .map(String::from),
                );
            }

            if write_npy {
                let w = aovs.beauty.width as usize;
                let h = aovs.beauty.height as usize;
                let beauty_flat: Vec<f32> = aovs.beauty_hdr_f32.iter().flatten().copied().collect();
                let albedo_flat: Vec<f32> = aovs.albedo_f32.iter().flatten().copied().collect();
                let normal_flat: Vec<f32> = aovs.normal_f32.iter().flatten().copied().collect();
                let motion_flat: Vec<f32> = aovs.motion_f32.iter().flatten().copied().collect();

                bary_io::write_npy_f32(out_dir.join("beauty_hdr.npy"), &[h, w, 3], &beauty_flat)?;
                bary_io::write_npy_f32(out_dir.join("albedo.npy"), &[h, w, 3], &albedo_flat)?;
                bary_io::write_npy_f32(out_dir.join("normal.npy"), &[h, w, 3], &normal_flat)?;
                bary_io::write_npy_f32(out_dir.join("depth.npy"), &[h, w], &aovs.depth_f32)?;
                bary_io::write_npy_f32(out_dir.join("motion.npy"), &[h, w, 2], &motion_flat)?;
                bary_io::write_npy_u32(out_dir.join("entity_id.npy"), &[h, w], &aovs.entity_id_u32)?;
                written_files.extend(
                    [
                        "beauty_hdr.npy",
                        "albedo.npy",
                        "normal.npy",
                        "depth.npy",
                        "motion.npy",
                        "entity_id.npy",
                    ]
                    .into_iter()
                    .map(String::from),
                );
            }

            let meta = t_obj(&[
                ("output_dir", Value::from(out_dir.display().to_string())),
                ("width", Value::from(aovs.beauty.width)),
                ("height", Value::from(aovs.beauty.height)),
                ("samples", Value::from(samples)),
                ("format", Value::from(format)),
                ("render_ms", Value::from(aovs.beauty.render_ms)),
                ("triangles", Value::from(aovs.beauty.triangles)),
                ("aovs", Value::from(written_files)),
                (
                    "diagnostics",
                    t_obj(&[
                        ("mean_luminance", Value::from(aovs.mean_luminance)),
                        ("clipped_highlight_ratio", Value::from(aovs.clipped_highlight_ratio)),
                        ("crushed_shadow_ratio", Value::from(aovs.crushed_shadow_ratio)),
                    ]),
                ),
            ]);
            if include_image && let Some(ref png) = beauty_png {
                let b64 = base64::engine::general_purpose::STANDARD.encode(png);
                Ok(ToolCallOutput::text_and_image(meta, b64))
            } else {
                Ok(ToolCallOutput::text(meta))
            }
        }
        #[cfg(feature = "full-tools")]
        "cinema_render_sequence" => {
            let out_dir = PathBuf::from(req_str(&args, "output_dir")?);
            std::fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
            let frames = args.get("frames").and_then(|v| v.as_u64()).unwrap_or(60).clamp(1, 600) as u32;
            let width = args.get("width").and_then(|v| v.as_u64()).unwrap_or(1280) as u32;
            let height = args.get("height").and_then(|v| v.as_u64()).unwrap_or(720) as u32;
            let samples = args.get("samples").and_then(|v| v.as_u64()).unwrap_or(24) as u32;
            let max_bounces = args.get("max_bounces").and_then(|v| v.as_u64()).unwrap_or(5) as u32;
            let aperture = opt_f32(&args, "aperture").unwrap_or(0.0);
            let focus_distance = opt_f32(&args, "focus_distance").unwrap_or(5.0);
            let temporal_reuse = args.get("temporal_reuse").and_then(|v| v.as_bool()).unwrap_or(true);

            let mut scene_copy = {
                let eng = shared.engine.lock().map_err(|e| e.to_string())?;
                eng.scene().clone()
            };
            shared.viewport.reset_temporal_history();
            let dur = scene_copy.animation.duration.max(0.1);
            let mut total_ms = 0.0;
            for f in 0..frames {
                let t = if frames > 1 { (f as f32 / (frames - 1) as f32) * dur } else { 0.0 };
                scene_copy.evaluate_animation(t);
                let frame = shared.viewport.render_pathtrace(
                    &scene_copy,
                    &PathTraceConfig {
                        width,
                        height,
                        samples,
                        max_bounces,
                        denoise: true,
                        aperture,
                        focus_distance,
                        temporal_reuse,
                        frame_index: f,
                        ..Default::default()
                    },
                )?;
                total_ms += frame.render_ms;
                frame.save_png(out_dir.join(format!("frame_{f:04}.png")))?;
            }
            Ok(ToolCallOutput::text(t_obj(&[
                ("output_dir", Value::from(out_dir.display().to_string())),
                ("frames_rendered", Value::from(frames)),
                ("width", Value::from(width)),
                ("height", Value::from(height)),
                ("samples", Value::from(samples)),
                ("temporal_reuse", Value::Bool(temporal_reuse)),
                ("total_ms", Value::from(total_ms)),
                ("avg_ms_per_frame", Value::from(total_ms / frames as f64)),
            ])))
        }
        #[cfg(not(feature = "full-tools"))]
        "export_bary_ir" | "export_bary_web_html" => Err(
            "exporting .bary.json or .html requires `bary` or `bary-pro` (`full-tools` feature)"
                .into(),
        ),
        other => Err(format!("unknown tool '{other}'")),
    }
}

#[inline(never)]
fn exec_one(shared: &SharedEngine, cmd: Command) -> Result<bary_command::CommandResult, String> {
    let res = {
        let mut eng = shared.engine.lock().map_err(|e| e.to_string())?;
        eng.execute(cmd, CommandSource::Mcp)
            .map_err(|e| e.to_string())?
    };
    shared.notify_changed();
    Ok(res)
}

#[inline(never)]
fn req_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args.get(key)
        .and_then(|v| v.as_str())
        .ok_or_else(|| format!("missing string argument '{key}'"))
}

#[cfg(feature = "full-tools")]
#[inline(never)]
fn req_u64(args: &Value, key: &str) -> Result<u64, String> {
    args.get(key)
        .and_then(|v| v.as_u64())
        .ok_or_else(|| format!("missing integer argument '{key}'"))
}

#[inline(never)]
fn opt_f32(args: &Value, key: &str) -> Option<f32> {
    args.get(key).and_then(|v| v.as_f64()).map(|x| x as f32)
}

#[inline(never)]
fn opt_vec3(args: &Value, key: &str) -> Option<[f32; 3]> {
    let arr = args.get(key)?.as_array()?;
    if arr.len() < 3 {
        return None;
    }
    Some([
        arr[0].as_f64()? as f32,
        arr[1].as_f64()? as f32,
        arr[2].as_f64()? as f32,
    ])
}

#[cfg(feature = "full-tools")]
#[inline(never)]
fn opt_vec4(args: &Value, key: &str) -> Option<[f32; 4]> {
    let arr = args.get(key)?.as_array()?;
    if arr.len() == 3 {
        return Some([
            arr[0].as_f64()? as f32,
            arr[1].as_f64()? as f32,
            arr[2].as_f64()? as f32,
            1.0,
        ]);
    }
    if arr.len() < 4 {
        return None;
    }
    Some([
        arr[0].as_f64()? as f32,
        arr[1].as_f64()? as f32,
        arr[2].as_f64()? as f32,
        arr[3].as_f64()? as f32,
    ])
}

#[cfg(feature = "full-tools")]
#[inline(never)]
fn opt_string_vec(args: &Value, key: &str) -> Option<Vec<String>> {
    let arr = args.get(key)?.as_array()?;
    Some(
        arr.iter()
            .filter_map(|v| v.as_str().map(String::from))
            .collect(),
    )
}

#[cfg(feature = "full-tools")]
#[inline(never)]
fn opt_usize_vec(args: &Value, key: &str) -> Option<Vec<usize>> {
    let arr = args.get(key)?.as_array()?;
    Some(
        arr.iter()
            .filter_map(|v| v.as_u64().map(|x| x as usize))
            .collect(),
    )
}

#[inline(never)]
fn build_camera_override(args: &Value, scene: &bary_scene::Scene) -> Option<Camera> {
    let p = opt_vec3(args, "camera_position");
    let t = opt_vec3(args, "camera_target");
    let f = opt_f32(args, "fov_y_deg");
    let n = opt_f32(args, "camera_near");
    if p.is_none() && t.is_none() && f.is_none() && n.is_none() {
        return None;
    }
    let mut cam = scene.active_camera().clone();
    if let Some(p) = p {
        cam.position = Vec3::from_array(p);
    }
    if let Some(t) = t {
        cam.target = Vec3::from_array(t);
    }
    if let Some(f) = f {
        cam.fov_y_deg = f.clamp(5.0, 140.0);
    }
    if let Some(n) = n {
        cam.near = n.clamp(1e-4, 1e4);
    }
    Some(cam)
}

#[inline(never)]
fn finalize_render_output(
    frame: &crate::render_types::RenderFrameOutput,
    save_path: Option<PathBuf>,
    include_image: bool,
    mut meta: Value,
) -> Result<ToolCallOutput, String> {
    let png_bytes = frame.to_png_bytes()?;
    if let Some(ref path) = save_path {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(path, &png_bytes).map_err(|e| e.to_string())?;
    }
    if let Some(obj) = meta.as_object_mut() {
        obj.insert("png_bytes".into(), Value::from(png_bytes.len()));
        obj.insert(
            "saved_path".into(),
            match save_path {
                Some(p) => Value::from(p.display().to_string()),
                None => Value::Null,
            },
        );
    }
    if include_image {
        let b64 = base64::engine::general_purpose::STANDARD.encode(&png_bytes);
        Ok(ToolCallOutput::text_and_image(meta, b64))
    } else {
        Ok(ToolCallOutput::text(meta))
    }
}

#[cfg(feature = "full-tools")]
fn save_rgba_png(path: &std::path::Path, width: u32, height: u32, rgba: &[u8]) -> Result<(), String> {
    crate::render_types::RenderFrameOutput {
        width,
        height,
        rgba: rgba.to_vec(),
        render_ms: 0.0,
        draw_calls: 0,
        triangles: 0,
    }
    .save_png(path)
}
