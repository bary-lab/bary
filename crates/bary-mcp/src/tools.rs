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
use serde_json::{Value, json};
use std::path::PathBuf;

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
    vec![
        ToolDefinition {
            name: "scene_summary",
            description: "Return a complete structured summary of the 3D scene: entities (IDs, names, parents, transforms, world AABBs, materials, tags), materials, lights, cameras, triangle/vertex counts, and undo stack depth.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "tag_filter": { "type": "string", "description": "Optional tag filter to return only matching entities." }
                }
            }),
        },
        ToolDefinition {
            name: "scene_inspect",
            description: "Inspect detailed properties of a specific entity by entity_id or exact name, including local/world transforms, world AABB, mesh stats, topology health, and assigned material.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "entity_id": { "type": "integer" },
                    "name": { "type": "string" }
                }
            }),
        },
        ToolDefinition {
            name: "scene_batch",
            description: "Execute an atomic list of Bary Studio Command objects in one transaction. Supports dry_run=true for pre-flight validation without mutation. Any failure rolls back the entire batch; commits appear as a single Undo step.",
            input_schema: json!({
                "type": "object",
                "required": ["commands"],
                "properties": {
                    "label": { "type": "string", "description": "Human-readable Undo label for this batch." },
                    "dry_run": { "type": "boolean", "default": false },
                    "commands": {
                        "type": "array",
                        "items": { "type": "object" },
                        "description": "Ordered array of Command JSON objects (each tagged with 'op')."
                    }
                }
            }),
        },
        ToolDefinition {
            name: "scene_undo",
            description: "Undo the last committed command or atomic batch.",
            input_schema: json!({ "type": "object", "properties": {} }),
        },
        ToolDefinition {
            name: "scene_redo",
            description: "Redo the previously undone command or batch.",
            input_schema: json!({ "type": "object", "properties": {} }),
        },
        ToolDefinition {
            name: "scene_snapshot",
            description: "Save a named in-memory checkpoint of the entire scene so you can explore variations and restore cleanly.",
            input_schema: json!({
                "type": "object",
                "required": ["name"],
                "properties": { "name": { "type": "string" } }
            }),
        },
        ToolDefinition {
            name: "scene_restore",
            description: "Restore the scene to a previously saved named snapshot (undoable).",
            input_schema: json!({
                "type": "object",
                "required": ["name"],
                "properties": { "name": { "type": "string" } }
            }),
        },
        ToolDefinition {
            name: "scene_save",
            description: "Save the full Bary Studio project (.barys JSON) to disk.",
            input_schema: json!({
                "type": "object",
                "required": ["path"],
                "properties": { "path": { "type": "string" } }
            }),
        },
        ToolDefinition {
            name: "scene_load",
            description: "Load a Bary Studio project (.barys JSON) from disk.",
            input_schema: json!({
                "type": "object",
                "required": ["path"],
                "properties": { "path": { "type": "string" } }
            }),
        },
        ToolDefinition {
            name: "scene_clear",
            description: "Clear the scene to empty or reset back to the default studio scene.",
            input_schema: json!({
                "type": "object",
                "properties": { "reset_studio": { "type": "boolean", "default": false } }
            }),
        },
        ToolDefinition {
            name: "entity_create_primitive",
            description: "Create a parametric 3D primitive entity (cube, uv_sphere, ico_sphere, cylinder, cone, torus, plane, capsule) with explicit transform, material, parent, and semantic tags.",
            input_schema: json!({
                "type": "object",
                "required": ["name", "primitive"],
                "properties": {
                    "name": { "type": "string" },
                    "primitive": {
                        "type": "object",
                        "description": "Tagged PrimitiveSpec, e.g. {\"kind\":\"cube\",\"size\":[1,1,1]} or {\"kind\":\"uv_sphere\",\"radius\":0.5,\"segments\":32,\"rings\":16}"
                    },
                    "translation": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
                    "rotation_deg": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
                    "scale": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
                    "material_id": { "type": "integer" },
                    "parent": { "type": "integer" },
                    "tags": { "type": "array", "items": { "type": "string" } },
                    "metadata": { "type": "object" }
                }
            }),
        },
        ToolDefinition {
            name: "entity_transform",
            description: "Set or offset an entity's translation, Euler XYZ rotation (degrees), and scale.",
            input_schema: json!({
                "type": "object",
                "required": ["entity_id"],
                "properties": {
                    "entity_id": { "type": "integer" },
                    "translation": { "type": "array", "items": { "type": "number" } },
                    "rotation_deg": { "type": "array", "items": { "type": "number" } },
                    "scale": { "type": "array", "items": { "type": "number" } },
                    "relative": { "type": "boolean", "default": false }
                }
            }),
        },
        ToolDefinition {
            name: "entity_duplicate",
            description: "Duplicate an existing entity (cloning its mesh) with an optional name and position offset.",
            input_schema: json!({
                "type": "object",
                "required": ["entity_id"],
                "properties": {
                    "entity_id": { "type": "integer" },
                    "new_name": { "type": "string" },
                    "offset": { "type": "array", "items": { "type": "number" } }
                }
            }),
        },
        ToolDefinition {
            name: "entity_delete",
            description: "Delete an entity (and optionally its descendants).",
            input_schema: json!({
                "type": "object",
                "required": ["entity_id"],
                "properties": {
                    "entity_id": { "type": "integer" },
                    "recursive": { "type": "boolean", "default": true }
                }
            }),
        },
        ToolDefinition {
            name: "entity_set_parent",
            description: "Set or clear an entity's parent (validated against hierarchy cycles).",
            input_schema: json!({
                "type": "object",
                "required": ["entity_id"],
                "properties": {
                    "entity_id": { "type": "integer" },
                    "parent": { "type": ["integer", "null"] }
                }
            }),
        },
        ToolDefinition {
            name: "entity_set_tags",
            description: "Replace semantic tags on an entity (useful for grouping, filtering, and AI audits).",
            input_schema: json!({
                "type": "object",
                "required": ["entity_id", "tags"],
                "properties": {
                    "entity_id": { "type": "integer" },
                    "tags": { "type": "array", "items": { "type": "string" } }
                }
            }),
        },
        ToolDefinition {
            name: "entity_set_visibility",
            description: "Show or hide an entity in viewport and offscreen renders.",
            input_schema: json!({
                "type": "object",
                "required": ["entity_id", "visible"],
                "properties": {
                    "entity_id": { "type": "integer" },
                    "visible": { "type": "boolean" }
                }
            }),
        },
        ToolDefinition {
            name: "material_create",
            description: "Create a PBR Metallic-Roughness / Dielectric material (supports clearcoat, glass transmission, IOR, and emission).",
            input_schema: json!({
                "type": "object",
                "required": ["name"],
                "properties": {
                    "name": { "type": "string" },
                    "base_color": { "type": "array", "items": { "type": "number" } },
                    "metallic": { "type": "number" },
                    "roughness": { "type": "number" },
                    "emissive": { "type": "array", "items": { "type": "number" } },
                    "emissive_strength": { "type": "number" },
                    "ior": { "type": "number" },
                    "transmission": { "type": "number" },
                    "clearcoat": { "type": "number" },
                    "clearcoat_roughness": { "type": "number" },
                    "subsurface": { "type": "number" },
                    "subsurface_color": { "type": "array", "items": { "type": "number" } },
                    "subsurface_radius": { "type": "array", "items": { "type": "number" } },
                    "sheen": { "type": "number" },
                    "sheen_tint": { "type": "array", "items": { "type": "number" } },
                    "anisotropy": { "type": "number" },
                    "absorption_color": { "type": "array", "items": { "type": "number" } },
                    "absorption_distance": { "type": "number" },
                    "dispersion": { "type": "number" }
                }
            }),
        },
        ToolDefinition {
            name: "material_update",
            description: "Modify properties of an existing PBR material.",
            input_schema: json!({
                "type": "object",
                "required": ["material_id"],
                "properties": {
                    "material_id": { "type": "integer" },
                    "name": { "type": "string" },
                    "base_color": { "type": "array", "items": { "type": "number" } },
                    "metallic": { "type": "number" },
                    "roughness": { "type": "number" },
                    "emissive": { "type": "array", "items": { "type": "number" } },
                    "emissive_strength": { "type": "number" },
                    "ior": { "type": "number" },
                    "transmission": { "type": "number" },
                    "clearcoat": { "type": "number" },
                    "clearcoat_roughness": { "type": "number" },
                    "subsurface": { "type": "number" },
                    "subsurface_color": { "type": "array", "items": { "type": "number" } },
                    "subsurface_radius": { "type": "array", "items": { "type": "number" } },
                    "sheen": { "type": "number" },
                    "sheen_tint": { "type": "array", "items": { "type": "number" } },
                    "anisotropy": { "type": "number" },
                    "absorption_color": { "type": "array", "items": { "type": "number" } },
                    "absorption_distance": { "type": "number" },
                    "dispersion": { "type": "number" }
                }
            }),
        },
        ToolDefinition {
            name: "material_assign",
            description: "Assign an existing material to an entity.",
            input_schema: json!({
                "type": "object",
                "required": ["entity_id", "material_id"],
                "properties": {
                    "entity_id": { "type": "integer" },
                    "material_id": { "type": "integer" }
                }
            }),
        },
        ToolDefinition {
            name: "light_create",
            description: "Create a Directional, Point, or Spot light in the scene.",
            input_schema: json!({
                "type": "object",
                "required": ["name", "kind"],
                "properties": {
                    "name": { "type": "string" },
                    "kind": { "type": "string", "enum": ["directional", "point", "spot"] },
                    "position": { "type": "array", "items": { "type": "number" } },
                    "direction": { "type": "array", "items": { "type": "number" } },
                    "color": { "type": "array", "items": { "type": "number" } },
                    "intensity": { "type": "number" },
                    "range": { "type": "number" },
                    "cast_shadows": { "type": "boolean" }
                }
            }),
        },
        ToolDefinition {
            name: "light_update",
            description: "Update an existing light's position, direction, color, intensity, range, shadows, or enabled state.",
            input_schema: json!({
                "type": "object",
                "required": ["light_id"],
                "properties": {
                    "light_id": { "type": "integer" },
                    "position": { "type": "array", "items": { "type": "number" } },
                    "direction": { "type": "array", "items": { "type": "number" } },
                    "color": { "type": "array", "items": { "type": "number" } },
                    "intensity": { "type": "number" },
                    "range": { "type": "number" },
                    "cast_shadows": { "type": "boolean" },
                    "enabled": { "type": "boolean" }
                }
            }),
        },
        ToolDefinition {
            name: "light_delete",
            description: "Remove a light by light_id.",
            input_schema: json!({
                "type": "object",
                "required": ["light_id"],
                "properties": { "light_id": { "type": "integer" } }
            }),
        },
        ToolDefinition {
            name: "camera_create",
            description: "Create a new perspective camera and optionally set it as active.",
            input_schema: json!({
                "type": "object",
                "required": ["name", "position", "target"],
                "properties": {
                    "name": { "type": "string" },
                    "position": { "type": "array", "items": { "type": "number" } },
                    "target": { "type": "array", "items": { "type": "number" } },
                    "fov_y_deg": { "type": "number", "default": 45.0 },
                    "set_active": { "type": "boolean", "default": true }
                }
            }),
        },
        ToolDefinition {
            name: "camera_update",
            description: "Move or update the active camera (or a specific camera_id).",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "camera_id": { "type": "integer" },
                    "position": { "type": "array", "items": { "type": "number" } },
                    "target": { "type": "array", "items": { "type": "number" } },
                    "fov_y_deg": { "type": "number" },
                    "set_active": { "type": "boolean", "default": false }
                }
            }),
        },
        ToolDefinition {
            name: "camera_frame_targets",
            description: "Automatically frame the camera to fit specified entity_ids (or the entire hero scene if empty) cleanly in view.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "camera_id": { "type": "integer" },
                    "entity_ids": { "type": "array", "items": { "type": "integer" } },
                    "view_direction": { "type": "array", "items": { "type": "number" } },
                    "padding": { "type": "number", "default": 1.35 }
                }
            }),
        },
        ToolDefinition {
            name: "environment_update",
            description: "Update procedural sky colors, sun direction/color, ambient IBL intensity, exposure, or grid visibility.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "sky_zenith": { "type": "array", "items": { "type": "number" } },
                    "sky_horizon": { "type": "array", "items": { "type": "number" } },
                    "ground_color": { "type": "array", "items": { "type": "number" } },
                    "sun_direction": { "type": "array", "items": { "type": "number" } },
                    "sun_color": { "type": "array", "items": { "type": "number" } },
                    "ambient_intensity": { "type": "number" },
                    "exposure": { "type": "number" },
                    "show_grid": { "type": "boolean" }
                }
            }),
        },
        ToolDefinition {
            name: "spatial_bounds",
            description: "Query exact world-space AABB (min, max, center, size) for an entity or for the entire scene.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "entity_id": { "type": "integer" }
                }
            }),
        },
        ToolDefinition {
            name: "spatial_measure",
            description: "Measure center-to-center distance, surface AABB gap distance, and overlap status between two entities.",
            input_schema: json!({
                "type": "object",
                "required": ["entity_a", "entity_b"],
                "properties": {
                    "entity_a": { "type": "integer" },
                    "entity_b": { "type": "integer" }
                }
            }),
        },
        ToolDefinition {
            name: "spatial_place_relative",
            description: "Declaratively place entity_id relative to target_id using exact world bounding boxes (eliminating floating & clipping): on_top_of, under, left_of, right_of, in_front_of, behind, center_on, align_ground.",
            input_schema: json!({
                "type": "object",
                "required": ["entity_id", "relation"],
                "properties": {
                    "entity_id": { "type": "integer" },
                    "target_id": { "type": "integer" },
                    "relation": {
                        "type": "string",
                        "enum": ["on_top_of", "under", "left_of", "right_of", "in_front_of", "behind", "center_on", "align_ground"]
                    },
                    "gap": { "type": "number", "default": 0.0 }
                }
            }),
        },
        ToolDefinition {
            name: "spatial_raycast",
            description: "Cast an exact BVH-accelerated 3D ray through the scene and return the closest mesh hit (entity_id, distance, world point, normal, triangle_index).",
            input_schema: json!({
                "type": "object",
                "required": ["origin", "direction"],
                "properties": {
                    "origin": { "type": "array", "items": { "type": "number" } },
                    "direction": { "type": "array", "items": { "type": "number" } },
                    "max_distance": { "type": "number", "default": 200.0 }
                }
            }),
        },
        ToolDefinition {
            name: "spatial_check_overlap",
            description: "Scan all visible mesh entities for interpenetration/clipping pairs, reporting overlap dimensions and volumes.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "epsilon": { "type": "number", "default": 0.002 },
                    "ignore_environment": { "type": "boolean", "default": true }
                }
            }),
        },
        ToolDefinition {
            name: "viewport_render",
            description: "Render the scene on the real GPU (PBR, wireframe, normals, depth, entity_id, unlit) as a single camera view or a 2x2 quad-view contact sheet (Perspective/Front/Right/Top). Returns both telemetry JSON and an MCP PNG image block for direct multimodal vision feedback!",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "width": { "type": "integer", "default": 800 },
                    "height": { "type": "integer", "default": 600 },
                    "shading": { "type": "string", "enum": ["pbr", "wireframe", "normals", "depth", "entity_id", "unlit"], "default": "pbr" },
                    "quad_view": { "type": "boolean", "default": false },
                    "show_grid": { "type": "boolean", "default": true },
                    "show_wireframe_overlay": { "type": "boolean", "default": false },
                    "camera_position": { "type": "array", "items": { "type": "number" } },
                    "camera_target": { "type": "array", "items": { "type": "number" } },
                    "fov_y_deg": { "type": "number" },
                    "save_path": { "type": "string", "description": "Optional file path to also save the rendered PNG." },
                    "include_image": { "type": "boolean", "default": true }
                }
            }),
        },
        ToolDefinition {
            name: "io_import",
            description: "Import a 3D asset (.glb, .gltf, .obj, .usda OpenUSD) into the scene (undoable).",
            input_schema: json!({
                "type": "object",
                "required": ["path"],
                "properties": { "path": { "type": "string" } }
            }),
        },
        ToolDefinition {
            name: "io_export",
            description: "Export the visible scene to glTF 2.0 binary (.glb), Wavefront (.obj), or Pixar OpenUSD (.usda).",
            input_schema: json!({
                "type": "object",
                "required": ["path"],
                "properties": { "path": { "type": "string" } }
            }),
        },
        // ---------- Phase 2: Half-Edge Modeling, CSG Boolean, Sculpting & Geometry Nodes ----------
        ToolDefinition {
            name: "mesh_extrude_faces",
            description: "Extrude selected faces on an entity's Half-Edge mesh along their normals or custom direction (supports face_indices or semantic normal_filter e.g. [0,1,0] for top faces).",
            input_schema: json!({
                "type": "object",
                "required": ["entity_id", "distance"],
                "properties": {
                    "entity_id": { "type": "integer" },
                    "distance": { "type": "number" },
                    "face_indices": { "type": "array", "items": { "type": "integer" } },
                    "normal_filter": { "type": "array", "items": { "type": "number" } },
                    "min_dot": { "type": "number", "default": 0.85 },
                    "direction": { "type": "array", "items": { "type": "number" } }
                }
            }),
        },
        ToolDefinition {
            name: "mesh_inset_faces",
            description: "Inset selected faces inward on an entity's Half-Edge mesh with optional depth offset.",
            input_schema: json!({
                "type": "object",
                "required": ["entity_id", "thickness"],
                "properties": {
                    "entity_id": { "type": "integer" },
                    "thickness": { "type": "number" },
                    "depth": { "type": "number", "default": 0.0 },
                    "face_indices": { "type": "array", "items": { "type": "integer" } },
                    "normal_filter": { "type": "array", "items": { "type": "number" } },
                    "min_dot": { "type": "number", "default": 0.85 }
                }
            }),
        },
        ToolDefinition {
            name: "mesh_bevel",
            description: "Chamfer or round hard-surface edges on an entity's Half-Edge mesh.",
            input_schema: json!({
                "type": "object",
                "required": ["entity_id"],
                "properties": {
                    "entity_id": { "type": "integer" },
                    "width": { "type": "number", "default": 0.14 },
                    "segments": { "type": "integer", "default": 1 }
                }
            }),
        },
        ToolDefinition {
            name: "mesh_subdivide",
            description: "Apply Catmull-Clark Subdivision Surface smoothing to an entity's mesh.",
            input_schema: json!({
                "type": "object",
                "required": ["entity_id"],
                "properties": {
                    "entity_id": { "type": "integer" },
                    "iterations": { "type": "integer", "default": 1 }
                }
            }),
        },
        ToolDefinition {
            name: "mesh_smooth",
            description: "Apply volume-preserving Taubin smoothing to an entity's mesh.",
            input_schema: json!({
                "type": "object",
                "required": ["entity_id"],
                "properties": {
                    "entity_id": { "type": "integer" },
                    "iterations": { "type": "integer", "default": 3 },
                    "factor": { "type": "number", "default": 0.4 }
                }
            }),
        },
        ToolDefinition {
            name: "mesh_mirror",
            description: "Mirror an entity's mesh across X (0), Y (1), or Z (2) axis.",
            input_schema: json!({
                "type": "object",
                "required": ["entity_id", "axis"],
                "properties": {
                    "entity_id": { "type": "integer" },
                    "axis": { "type": "integer", "enum": [0, 1, 2] },
                    "keep_original": { "type": "boolean", "default": true }
                }
            }),
        },
        ToolDefinition {
            name: "mesh_boolean",
            description: "Perform exact solid CSG Boolean (union, difference, intersection) between target_entity_id and cutter_entity_id in world space.",
            input_schema: json!({
                "type": "object",
                "required": ["target_entity_id", "cutter_entity_id", "op"],
                "properties": {
                    "target_entity_id": { "type": "integer" },
                    "cutter_entity_id": { "type": "integer" },
                    "op": { "type": "string", "enum": ["union", "difference", "intersection"] },
                    "delete_cutter": { "type": "boolean", "default": false }
                }
            }),
        },
        ToolDefinition {
            name: "sculpt_stroke",
            description: "Apply a high-poly parallel sculpting brush stroke (draw, clay, smooth, grab, inflate, pinch, crease) with optional X/Y/Z symmetry.",
            input_schema: json!({
                "type": "object",
                "required": ["entity_id", "stroke"],
                "properties": {
                    "entity_id": { "type": "integer" },
                    "stroke": {
                        "type": "object",
                        "description": "{\"brush\":\"draw\",\"points\":[[0,0.5,0.5]],\"radius\":0.3,\"strength\":0.1,\"symmetry_x\":true}"
                    }
                }
            }),
        },
        ToolDefinition {
            name: "geo_node_graph_set",
            description: "Attach and immediately evaluate a non-destructive procedural Geometry Node Graph DAG on an entity.",
            input_schema: json!({
                "type": "object",
                "required": ["entity_id", "graph"],
                "properties": {
                    "entity_id": { "type": "integer" },
                    "graph": { "type": "object" }
                }
            }),
        },
        ToolDefinition {
            name: "geo_node_graph_preset",
            description: "Apply a built-in procedural Geometry Node Graph preset (terrain, radial_temple, scattered_crystals) onto an entity.",
            input_schema: json!({
                "type": "object",
                "required": ["entity_id", "preset"],
                "properties": {
                    "entity_id": { "type": "integer" },
                    "preset": { "type": "string", "enum": ["terrain", "radial_temple", "scattered_crystals"] }
                }
            }),
        },
        ToolDefinition {
            name: "geo_node_graph_inspect",
            description: "Read the current procedural Geometry Node Graph JSON attached to an entity.",
            input_schema: json!({
                "type": "object",
                "required": ["entity_id"],
                "properties": { "entity_id": { "type": "integer" } }
            }),
        },
        // ---------- Phase 3: GPU Compute Path Tracer & Procedural PBR Shader Nodes ----------
        ToolDefinition {
            name: "pathtrace_render",
            description: "Render the scene using Bary Studio's Cycles-class native GPU Compute Path Tracer with GGX reflections, glass refraction, global illumination, soft shadows, Depth-of-Field, and À-Trous edge-avoiding wavelet denoising. Returns telemetry + native MCP PNG image.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "width": { "type": "integer", "default": 800 },
                    "height": { "type": "integer", "default": 600 },
                    "samples": { "type": "integer", "default": 48 },
                    "max_bounces": { "type": "integer", "default": 5 },
                    "denoise": { "type": "boolean", "default": true },
                    "aperture": { "type": "number", "default": 0.0 },
                    "focus_distance": { "type": "number", "default": 6.0 },
                    "camera_position": { "type": "array", "items": { "type": "number" } },
                    "camera_target": { "type": "array", "items": { "type": "number" } },
                    "save_path": { "type": "string" },
                    "include_image": { "type": "boolean", "default": true }
                }
            }),
        },
        ToolDefinition {
            name: "shader_graph_preset",
            description: "Bake and bind a procedural PBR Shader Node Graph preset (marble, wood, checker, cyber_grid, brushed_metal) generating Albedo, Normal, and Metallic-Roughness maps on a material.",
            input_schema: json!({
                "type": "object",
                "required": ["material_id", "preset"],
                "properties": {
                    "material_id": { "type": "integer" },
                    "preset": { "type": "string", "enum": ["marble", "wood", "checker", "cyber_grid", "brushed_metal"] },
                    "resolution": { "type": "integer", "default": 256 }
                }
            }),
        },
        ToolDefinition {
            name: "shader_graph_set",
            description: "Bake and bind a custom JSON ShaderNodeGraph onto an existing material.",
            input_schema: json!({
                "type": "object",
                "required": ["material_id", "graph"],
                "properties": {
                    "material_id": { "type": "integer" },
                    "graph": { "type": "object" }
                }
            }),
        },
        // ---------- Phase 4: Animation, Skeletal Rigging, Physics & AI Scene Audit ----------
        ToolDefinition {
            name: "anim_add_keyframe",
            description: "Insert a keyframe (step, linear, or cubic_bezier) onto an animation track for entity transform, material, light, camera, or skeletal bone pose.",
            input_schema: json!({
                "type": "object",
                "required": ["target", "time", "value"],
                "properties": {
                    "target": {
                        "type": "object",
                        "description": "e.g. {\"kind\":\"entity_translation\",\"entity_id\":12} or {\"kind\":\"bone_rotation_euler\",\"entity_id\":12,\"bone_index\":1}"
                    },
                    "time": { "type": "number" },
                    "value": { "type": "array", "items": { "type": "number" } },
                    "interpolation": { "type": "string", "enum": ["step", "linear", "cubic_bezier"], "default": "cubic_bezier" }
                }
            }),
        },
        ToolDefinition {
            name: "anim_set_time",
            description: "Evaluate all animation tracks & skeletal rigs at a given timestamp in seconds.",
            input_schema: json!({
                "type": "object",
                "required": ["time"],
                "properties": { "time": { "type": "number" } }
            }),
        },
        ToolDefinition {
            name: "anim_configure",
            description: "Configure timeline FPS, duration (seconds), and looping.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "fps": { "type": "number" },
                    "duration": { "type": "number" },
                    "looping": { "type": "boolean" }
                }
            }),
        },
        ToolDefinition {
            name: "anim_render_sequence",
            description: "Render a full animation frame sequence (frame_0000.png .. frame_NNNN.png) on the GPU (PBR or PathTrace) into output_dir for video creation.",
            input_schema: json!({
                "type": "object",
                "required": ["output_dir", "frames"],
                "properties": {
                    "output_dir": { "type": "string" },
                    "frames": { "type": "integer", "default": 60 },
                    "width": { "type": "integer", "default": 960 },
                    "height": { "type": "integer", "default": 540 },
                    "pathtrace": { "type": "boolean", "default": false },
                    "samples": { "type": "integer", "default": 16 }
                }
            }),
        },
        ToolDefinition {
            name: "rig_attach_chain",
            description: "Attach an auto-weighted hierarchical bone chain to a mesh entity for Linear Blend Skinning deformation.",
            input_schema: json!({
                "type": "object",
                "required": ["entity_id", "bones"],
                "properties": {
                    "entity_id": { "type": "integer" },
                    "bones": {
                        "type": "array",
                        "description": "Array of {\"name\":\"Root\",\"position\":[0,-1,0]} objects in local mesh space",
                        "items": {
                            "type": "object",
                            "required": ["name", "position"],
                            "properties": {
                                "name": { "type": "string" },
                                "position": { "type": "array", "items": { "type": "number" } }
                            }
                        }
                    }
                }
            }),
        },
        ToolDefinition {
            name: "rig_pose_bone",
            description: "Pose a specific bone in an entity's skeletal rig and immediately deform its skinned mesh.",
            input_schema: json!({
                "type": "object",
                "required": ["entity_id", "bone_index"],
                "properties": {
                    "entity_id": { "type": "integer" },
                    "bone_index": { "type": "integer" },
                    "rotation_deg": { "type": "array", "items": { "type": "number" } },
                    "translation": { "type": "array", "items": { "type": "number" } }
                }
            }),
        },
        ToolDefinition {
            name: "physics_set_rigid_body",
            description: "Attach or remove a Rigid Body collider (sphere/box, static/dynamic, mass, restitution, friction, initial velocity) on an entity.",
            input_schema: json!({
                "type": "object",
                "required": ["entity_id"],
                "properties": {
                    "entity_id": { "type": "integer" },
                    "body": { "type": ["object", "null"] }
                }
            }),
        },
        ToolDefinition {
            name: "physics_attach_cloth",
            description: "Convert a mesh entity (e.g. subdivided Plane) into a real-time XPBD Cloth simulation with wind, stiffness, and optional pinned vertices.",
            input_schema: json!({
                "type": "object",
                "required": ["entity_id"],
                "properties": {
                    "entity_id": { "type": "integer" },
                    "pinned_vertices": { "type": "array", "items": { "type": "integer" } },
                    "stiffness": { "type": "number", "default": 0.92 },
                    "wind": { "type": "array", "items": { "type": "number" } }
                }
            }),
        },
        ToolDefinition {
            name: "physics_step",
            description: "Advance all Rigid Bodies and XPBD Cloth simulations by N steps.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "steps": { "type": "integer", "default": 30 },
                    "dt": { "type": "number", "default": 0.0166667 }
                }
            }),
        },
        ToolDefinition {
            name: "physics_bake_to_keyframes",
            description: "Simulate physics for N frames and bake rigid body motion directly into animation keyframes.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "frames": { "type": "integer", "default": 90 },
                    "fps": { "type": "number", "default": 30.0 }
                }
            }),
        },
        ToolDefinition {
            name: "ai_audit_scene",
            description: "Run an autonomous verify-3d QA audit of the 3D scene: detects mesh penetrations with MTV vectors, floating ungrounded entities with exact drop delta, non-manifold edges & degenerate zero-area triangles per entity, negative-determinant or non-finite transforms, camera frustum clipping/out-of-view entities, and lighting/exposure luminance.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "check_render_exposure": { "type": "boolean", "default": true }
                }
            }),
        },
        ToolDefinition {
            name: "ai_autofix_scene",
            description: "Deterministically repair floating objects, separate mild penetrations using MTV, normalize degenerate/non-finite/negative-scale transforms, strip degenerate zero-area triangles, fix missing lighting/camera framing, and re-run audit as a single undoable transaction, returning before/after quality scores.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "check_render_exposure": { "type": "boolean", "default": false },
                    "fix_floating": { "type": "boolean", "default": true },
                    "fix_overlaps": { "type": "boolean", "default": true },
                    "fix_transforms": { "type": "boolean", "default": true },
                    "fix_degenerate_triangles": { "type": "boolean", "default": true },
                    "fix_lighting": { "type": "boolean", "default": true },
                    "fix_camera": { "type": "boolean", "default": true },
                    "recompute_normals": { "type": "boolean", "default": false },
                    "max_penetration_separation": { "type": "number", "default": 2.0 }
                }
            }),
        },
        ToolDefinition {
            name: "export_bary_ir",
            description: "Export the live scene to the canonical bi-directional BarySceneIR v1 ('bary.scene.v1') format with deterministic Git-friendly key and node ordering. Returns the canonical JSON string and optionally writes a .bary.json file to disk.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Optional output file path (e.g. scene.bary.json)." },
                    "pretty": { "type": "boolean", "default": true }
                }
            }),
        },
        ToolDefinition {
            name: "import_bary_ir",
            description: "Import a canonical BarySceneIR v1 ('bary.scene.v1') scene from an inline JSON string, JSON object, or .bary.json file into the live scene through the transactional command bus (fully undoable via scene_undo).",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "json": { "type": "string", "description": "Canonical bary.scene.v1 JSON string." },
                    "ir": { "type": "object", "description": "Canonical bary.scene.v1 JSON object." },
                    "path": { "type": "string", "description": "Path to a .bary.json file on disk." }
                }
            }),
        },
        ToolDefinition {
            name: "export_bary_web_html",
            description: "Export a zero-external-dependency, < 40 KB self-contained interactive Bary Web HTML showcase embedding canonical bary.scene.v1 JSON, an interactive 3D orbit preview, and a live Scene IR inspector.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Optional output .html file path." },
                    "title": { "type": "string", "description": "HTML page title (defaults to scene name)." },
                    "include_html": { "type": "boolean", "default": true }
                }
            }),
        },
        ToolDefinition {
            name: "viewport_render_turntable",
            description: "Render a 360-degree camera turntable image sequence into output_dir (supports PBR or GPU PathTrace) ready for MP4 showcase encoding.",
            input_schema: json!({
                "type": "object",
                "required": ["output_dir"],
                "properties": {
                    "output_dir": { "type": "string" },
                    "frames": { "type": "integer", "default": 60 },
                    "width": { "type": "integer", "default": 960 },
                    "height": { "type": "integer", "default": 540 },
                    "pathtrace": { "type": "boolean", "default": false },
                    "samples": { "type": "integer", "default": 24 }
                }
            }),
        },
        // ---- Bary Studio v2.0 Cinema Engine AI Director Tools ----
        ToolDefinition {
            name: "cinema_create_asset",
            description: "Create a high-precision micro-beveled cinema or industrial CAD 3D asset (studio_cyclorama, beveled_box, fluted_backdrop, perfume_flacon_glass/liquid/collar/cap, arch_window_wall/mullions, sculpted_vase, jade_bowl, draped_curtain, cyber_facade, lathe, spline_loft, involute_gear, helical_spring, faceted_blade).",
            input_schema: json!({
                "type": "object",
                "required": ["name", "asset"],
                "properties": {
                    "name": { "type": "string" },
                    "asset": { "type": "object", "description": "Tagged CinemaAssetSpec, e.g. {\"asset\":\"beveled_box\",\"size\":[1.4,0.4,1.4],\"bevel\":0.03} or {\"asset\":\"involute_gear\",\"teeth\":36,\"pitch_radius\":0.5,\"spokes\":5}" },
                    "translation": { "type": "array", "items": { "type": "number" } },
                    "rotation_deg": { "type": "array", "items": { "type": "number" } },
                    "scale": { "type": "array", "items": { "type": "number" } },
                    "material_id": { "type": "integer" },
                    "parent": { "type": "integer" },
                    "tags": { "type": "array", "items": { "type": "string" } }
                }
            }),
        },
        ToolDefinition {
            name: "cinema_create_material",
            description: "Create a Principled BSDF v2 Cinema Material with presets (crystal_glass, amber_perfume, rose_perfume, brushed_gold, brushed_titanium, obsidian, carrara_marble, nero_marble, travertine, oak_wood, walnut_wood, plaster, jade_sss, terracotta_sss, velvet, linen_fabric, wet_asphalt, wet_concrete, dark_bronze, carbon_fiber, pool_water, ocean_water, geneva_rhodium) and GPU 3D micro-surface (marble_veins, oak_wood, brushed_metal, wet_asphalt, plaster_stucco, fabric_weave, micro_scratches, carbon_fiber, water_ripples, geneva_stripes), SSS, Beer-Lambert absorption, and glass dispersion overrides.",
            input_schema: json!({
                "type": "object",
                "required": ["name"],
                "properties": {
                    "name": { "type": "string" },
                    "preset": { "type": "string" },
                    "base_color": { "type": "array", "items": { "type": "number" } },
                    "metallic": { "type": "number" },
                    "roughness": { "type": "number" },
                    "ior": { "type": "number" },
                    "transmission": { "type": "number" },
                    "clearcoat": { "type": "number" },
                    "subsurface": { "type": "number" },
                    "subsurface_color": { "type": "array", "items": { "type": "number" } },
                    "anisotropy": { "type": "number" },
                    "sheen": { "type": "number" },
                    "absorption_color": { "type": "array", "items": { "type": "number" } },
                    "absorption_distance": { "type": "number" },
                    "dispersion": { "type": "number" },
                    "procedural_surface": { "type": "object" }
                }
            }),
        },
        ToolDefinition {
            name: "cinema_add_area_light",
            description: "Add an oriented physical RectArea softbox / neon sign or DiskArea beauty dish light aimed cleanly at target, with physical beam spread and optional camera/reflection visibility.",
            input_schema: json!({
                "type": "object",
                "required": ["name", "position", "target"],
                "properties": {
                    "name": { "type": "string" },
                    "is_disk": { "type": "boolean", "default": false },
                    "shape": { "type": "string", "enum": ["rect", "disk"] },
                    "position": { "type": "array", "items": { "type": "number" } },
                    "target": { "type": "array", "items": { "type": "number" } },
                    "up": { "type": "array", "items": { "type": "number" } },
                    "size": { "type": "array", "items": { "type": "number" }, "default": [2.0, 2.0] },
                    "color": { "type": "array", "items": { "type": "number" }, "default": [1.0, 1.0, 1.0] },
                    "intensity": { "type": "number", "default": 10.0 },
                    "spread_deg": { "type": "number", "default": 150.0 },
                    "visible_to_camera": { "type": "boolean", "default": true }
                }
            }),
        },
        ToolDefinition {
            name: "cinema_set_environment",
            description: "Configure Nishita physical sky, HDRI (.hdr), heterogeneous volumetric God-Ray fog, Blender AgX Punchy/Base/ACES color management, physical lens bloom, vignette, chromatic aberration, bokeh blades, and 180-degree shutter motion blur.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "sky_model": { "type": "string", "enum": ["studio_gradient", "nishita_physical", "studio_softbox_dome", "night_city_glow", "black_studio"] },
                    "sun_elevation_deg": { "type": "number" },
                    "sun_azimuth_deg": { "type": "number" },
                    "turbidity": { "type": "number" },
                    "ozone": { "type": "number" },
                    "hdri_path": { "type": "string" },
                    "fog_density": { "type": "number" },
                    "fog_height_falloff": { "type": "number" },
                    "fog_anisotropy": { "type": "number" },
                    "fog_albedo": { "type": "array", "items": { "type": "number" } },
                    "tone_mapper": { "type": "string", "enum": ["agx_punchy", "agx_base", "aces_filmic", "neutral"] },
                    "exposure": { "type": "number" },
                    "ambient_intensity": { "type": "number" },
                    "bloom_intensity": { "type": "number" },
                    "bloom_threshold": { "type": "number" },
                    "vignette": { "type": "number" },
                    "chromatic_aberration": { "type": "number" },
                    "film_grain": { "type": "number" },
                    "bokeh_blades": { "type": "integer" },
                    "shutter_angle": { "type": "number" }
                }
            }),
        },
        ToolDefinition {
            name: "cinema_apply_lighting_rig",
            description: "Apply a one-click cinematography lighting preset (luxury_studio, golden_hour, rembrandt, neon_noir) aimed at target.",
            input_schema: json!({
                "type": "object",
                "required": ["preset"],
                "properties": {
                    "preset": { "type": "string", "enum": ["luxury_studio", "golden_hour", "rembrandt", "neon_noir"] },
                    "target": { "type": "array", "items": { "type": "number" }, "default": [0.0, 0.5, 0.0] },
                    "scale": { "type": "number", "default": 1.0 }
                }
            }),
        },
        ToolDefinition {
            name: "cinema_render_aov",
            description: "Render Cinema GPU PathTraced Beauty + full pixel-aligned AOV channels (albedo, normal, depth, motion_flow, entity_id) into output_dir. Supports format='png' (default 8-bit preview), 'exr' (lossless float32 OpenEXR + unified multilayer aovs_float32.exr), 'npy' (IEEE-754 float32/uint32 NumPy tensors), or 'all' (PNG + EXR + NPY).",
            input_schema: json!({
                "type": "object",
                "required": ["output_dir"],
                "properties": {
                    "output_dir": { "type": "string" },
                    "width": { "type": "integer", "default": 1280 },
                    "height": { "type": "integer", "default": 720 },
                    "samples": { "type": "integer", "default": 64 },
                    "max_bounces": { "type": "integer", "default": 6 },
                    "aperture": { "type": "number", "default": 0.0 },
                    "focus_distance": { "type": "number", "default": 4.0 },
                    "format": { "type": "string", "enum": ["png", "exr", "npy", "all"], "default": "png" },
                    "include_image": { "type": "boolean", "default": true }
                }
            }),
        },
        ToolDefinition {
            name: "cinema_render_sequence",
            description: "Render a cinema GPU path-traced video sequence with TLAS zero-rebuild, power-weighted RIS multi-light sampling, SVGF cross-frame temporal denoising, and 3D motion blur.",
            input_schema: json!({
                "type": "object",
                "required": ["output_dir"],
                "properties": {
                    "output_dir": { "type": "string" },
                    "frames": { "type": "integer", "default": 60 },
                    "width": { "type": "integer", "default": 1280 },
                    "height": { "type": "integer", "default": 720 },
                    "samples": { "type": "integer", "default": 24 },
                    "max_bounces": { "type": "integer", "default": 5 },
                    "aperture": { "type": "number", "default": 0.0 },
                    "focus_distance": { "type": "number", "default": 5.0 },
                    "temporal_reuse": { "type": "boolean", "default": true }
                }
            }),
        },
        ToolDefinition {
            name: "mesh_cleanup",
            description: "Weld duplicate vertices, remove degenerate zero-area triangles, compact vertices, and enforce outward normals on an entity's mesh.",
            input_schema: json!({
                "type": "object",
                "required": ["entity_id"],
                "properties": {
                    "entity_id": { "type": "integer" },
                    "weld_eps": { "type": "number", "default": 0.0001 },
                    "area_eps": { "type": "number", "default": 1e-10 }
                }
            }),
        },
        ToolDefinition {
            name: "bary_run",
            description: "Execute a Bary-Pipe declarative 3D/CAD/Cinema script in a single fast call! Supports parametric math variables, chained primitives & industrial CAD (`box`, `bevel_box`, `capsule`, `lathe`, `gear`, `spring`, `blade`, `loft`), inline piped CSG (`| cut(cyl(0.4, 2) | pos([0.5,0,0]))`), Half-Edge CAD (`| bevel`, `| shell`, `| extrude`, `| inset`, `| mirror`, `| subdiv`, `| smooth`, `| weld`), semantic placement (`| place(on=\"$base.top\")`, `| ground()`), arrays (`| array`, `| radial`), PBR materials, lighting, `cam(\"auto\")`, `audit(autofix=true)`, multi-format export (`STL`/`3MF`/`SVG`/`GLB`/`USD`/`HTML`), and GPU path tracing.",
            input_schema: json!({
                "type": "object",
                "required": ["script"],
                "properties": {
                    "script": { "type": "string", "description": "Bary-Pipe declarative script (single-line or multi-line)." },
                    "skip_renders": { "type": "boolean", "default": false, "description": "Skip render()/render_video() for instant geometry evaluation." },
                    "skip_exports": { "type": "boolean", "default": false, "description": "Skip export() file writes." }
                }
            }),
        },
        ToolDefinition {
            name: "bary_eval",
            description: "Zero-GPU millisecond geometry, topology, volume, surface-area, watertightness, shell-count, bounds, and verify-3d audit (optionally running a Bary-Pipe script first and/or auto-fixing penetration & floating issues).",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "script": { "type": "string", "description": "Optional Bary-Pipe script to execute (renders skipped) before evaluating." },
                    "autofix": { "type": "boolean", "default": false, "description": "Deterministically repair floating, penetration, NaN, and framing issues." }
                }
            }),
        },
        ToolDefinition {
            name: "bary_render",
            description: "Render the active scene via GPU Compute path tracing (`pathtrace`/`fast`), 2x2 orthographic+perspective (`quad`), or pure-CPU (`cpu`) and return an inline PNG image + timing telemetry.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "mode": { "type": "string", "enum": ["pathtrace", "fast", "quad", "cpu", "pbr"], "default": "fast" },
                    "width": { "type": "integer", "default": 960 },
                    "height": { "type": "integer", "default": 540 },
                    "samples": { "type": "integer", "default": 32 },
                    "bounces": { "type": "integer", "default": 6 },
                    "save_path": { "type": "string" },
                    "include_image": { "type": "boolean", "default": true }
                }
            }),
        },
        ToolDefinition {
            name: "bary_scene",
            description: "Compact scene control: summary, inspect entity, undo, redo, snapshot, restore, clear, or export (.stl/.3mf/.svg/.glb/.obj/.usda/.html/.bary.json).",
            input_schema: json!({
                "type": "object",
                "required": ["action"],
                "properties": {
                    "action": { "type": "string", "enum": ["summary", "inspect", "undo", "redo", "snapshot", "restore", "clear", "export"] },
                    "entity_id": { "type": "integer" },
                    "name": { "type": "string" },
                    "path": { "type": "string" }
                }
            }),
        },
        ToolDefinition {
            name: "bary_spec",
            description: "Return the compact Bary-Pipe DSL grammar, CAD modifiers, material presets, and lighting/export cheat sheet (~850 tokens).",
            input_schema: json!({ "type": "object", "properties": {} }),
        },
    ]
}

/// Ultra-compact Slim MCP tool surface (5 tools, < 1,000 tokens total!) — default for `bary mcp`
/// so AI coding agents (Claude Code, Cursor, Codex) pay minimal context overhead while retaining
/// full CAD, CSG, audit/autofix, multi-format export, and GPU cinema path-tracing power.
pub fn list_tools_slim() -> Vec<ToolDefinition> {
    vec![
        ToolDefinition {
            name: "bary_run",
            description: "Run Bary-Pipe 3D/CAD/Cinema script (primitives, parametric math, inline CSG cut/union, bevel/shell/extrude/inset/mirror, semantic place(on=\"$a.top\"), PBR mats, lighting, audit, export STL/3MF/SVG/GLB/USD/HTML, GPU pathtrace). Call bary_spec once if you need syntax.",
            input_schema: json!({
                "type": "object",
                "required": ["script"],
                "properties": {
                    "script": { "type": "string" },
                    "skip_renders": { "type": "boolean" },
                    "skip_exports": { "type": "boolean" }
                }
            }),
        },
        ToolDefinition {
            name: "bary_eval",
            description: "Fast zero-GPU topology, watertightness, volume, surface area, shell count, AABB, and verify-3d penetration/floating audit (optional script & deterministic autofix).",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "script": { "type": "string" },
                    "autofix": { "type": "boolean" }
                }
            }),
        },
        ToolDefinition {
            name: "bary_render",
            description: "Render scene to inline PNG via GPU path tracer (mode: fast|pathtrace|quad|cpu|pbr).",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "mode": { "type": "string", "enum": ["fast", "pathtrace", "quad", "cpu", "pbr"] },
                    "width": { "type": "integer" },
                    "height": { "type": "integer" },
                    "samples": { "type": "integer" },
                    "save_path": { "type": "string" },
                    "include_image": { "type": "boolean" }
                }
            }),
        },
        ToolDefinition {
            name: "bary_scene",
            description: "Scene ops: summary, inspect, undo, redo, snapshot, restore, clear, export.",
            input_schema: json!({
                "type": "object",
                "required": ["action"],
                "properties": {
                    "action": { "type": "string", "enum": ["summary", "inspect", "undo", "redo", "snapshot", "restore", "clear", "export"] },
                    "entity_id": { "type": "integer" },
                    "name": { "type": "string" },
                    "path": { "type": "string" }
                }
            }),
        },
        ToolDefinition {
            name: "bary_spec",
            description: "Return compact Bary-Pipe DSL syntax & material presets (~850 tokens).",
            input_schema: json!({ "type": "object", "properties": {} }),
        },
    ]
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
        list_tools().iter().any(|t| t.name == name)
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
            let width = args.get("width").and_then(|v| v.as_u64()).unwrap_or(960) as u32;
            let height = args.get("height").and_then(|v| v.as_u64()).unwrap_or(540) as u32;
            let include_image = args
                .get("include_image")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let save_path = args.get("save_path").and_then(|v| v.as_str());
            match mode {
                "quad" | "cpu" | "pbr" => {
                    let mut fwd = json!({
                        "width": width,
                        "height": height,
                        "shading": "pbr",
                        "quad_view": mode == "quad",
                        "include_image": include_image
                    });
                    if let Some(p) = save_path {
                        fwd["save_path"] = json!(p);
                    }
                    dispatch_tool(shared, "viewport_render", fwd)
                }
                _ => {
                    let default_spp = if mode == "fast" { 16 } else { 64 };
                    let default_bounces = if mode == "fast" { 4 } else { 8 };
                    let samples = args
                        .get("samples")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(default_spp) as u32;
                    let bounces = args
                        .get("bounces")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(default_bounces) as u32;
                    let mut fwd = json!({
                        "width": width,
                        "height": height,
                        "samples": samples,
                        "max_bounces": bounces,
                        "denoise": true,
                        "include_image": include_image
                    });
                    if let Some(p) = save_path {
                        fwd["save_path"] = json!(p);
                    }
                    dispatch_tool(shared, "pathtrace_render", fwd)
                }
            }
        }
        "bary_scene" => {
            let action = req_str(&args, "action")?;
            match action {
                "summary" => dispatch_tool(shared, "scene_summary", json!({})),
                "inspect" => dispatch_tool(shared, "scene_inspect", args),
                "undo" => dispatch_tool(shared, "scene_undo", json!({})),
                "redo" => dispatch_tool(shared, "scene_redo", json!({})),
                "snapshot" => dispatch_tool(shared, "scene_snapshot", args),
                "restore" => dispatch_tool(shared, "scene_restore", args),
                "clear" => dispatch_tool(shared, "scene_clear", json!({ "reset_studio": false })),
                "export" => {
                    let path = req_str(&args, "path")?;
                    let lower = path.to_ascii_lowercase();
                    if lower.ends_with(".barys") {
                        dispatch_tool(shared, "scene_save", json!({ "path": path }))
                    } else if lower.ends_with(".html") || lower.ends_with(".htm") {
                        dispatch_tool(
                            shared,
                            "export_bary_web_html",
                            json!({ "path": path, "include_html": false }),
                        )
                    } else if lower.ends_with(".bary.json") {
                        dispatch_tool(shared, "export_bary_ir", json!({ "path": path }))
                    } else {
                        dispatch_tool(shared, "io_export", json!({ "path": path }))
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
            Ok(ToolCallOutput::text(json!({
                "entity_id": eid,
                "report": report,
            })))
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
                    json!({
                        "entity_id": e.id,
                        "name": e.name,
                        "parent": e.parent,
                        "visible": e.visible,
                        "translation": e.transform.translation.to_array(),
                        "rotation_deg": e.transform.euler_deg().to_array(),
                        "scale": e.transform.scale.to_array(),
                        "material_id": e.material_id,
                        "mesh_id": e.mesh_id,
                        "tags": e.tags,
                        "world_aabb": aabb.map(|b| json!({
                            "min": b.min.to_array(),
                            "max": b.max.to_array(),
                            "size": b.size().to_array(),
                        })),
                    })
                })
                .collect();
            let materials: Vec<Value> = scene
                .materials
                .values()
                .map(|m| {
                    json!({
                        "material_id": m.id,
                        "name": m.name,
                        "base_color": m.base_color,
                        "metallic": m.metallic,
                        "roughness": m.roughness,
                        "transmission": m.transmission,
                        "emissive": m.emissive,
                        "emissive_strength": m.emissive_strength,
                    })
                })
                .collect();
            let lights: Vec<Value> = scene
                .lights
                .values()
                .map(|l| {
                    json!({
                        "light_id": l.id,
                        "name": l.name,
                        "kind": l.kind,
                        "position": l.position.to_array(),
                        "direction": l.direction.to_array(),
                        "color": l.color,
                        "intensity": l.intensity,
                        "enabled": l.enabled,
                    })
                })
                .collect();
            let cameras: Vec<Value> = scene
                .cameras
                .values()
                .map(|c| {
                    json!({
                        "camera_id": c.id,
                        "name": c.name,
                        "active": c.id == scene.active_camera,
                        "position": c.position.to_array(),
                        "target": c.target.to_array(),
                        "fov_y_deg": c.fov_y_deg,
                    })
                })
                .collect();
            Ok(ToolCallOutput::text(json!({
                "scene_name": scene.name,
                "version": scene.version,
                "total_triangles": scene.total_triangles(),
                "total_vertices": scene.total_vertices(),
                "undo_depth": eng.undo_depth(),
                "redo_depth": eng.redo_depth(),
                "snapshots": eng.snapshot_names(),
                "entities": entities,
                "materials": materials,
                "lights": lights,
                "cameras": cameras,
            })))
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
            let mesh_info = ent.mesh_id.and_then(|mid| scene.meshes.get(&mid)).map(|m| {
                let stats = m.mesh.topology_stats();
                json!({
                    "mesh_id": m.id,
                    "name": m.name,
                    "vertices": stats.vertex_count,
                    "triangles": stats.triangle_count,
                    "boundary_edges": stats.boundary_edges,
                    "non_manifold_edges": stats.non_manifold_edges,
                    "watertight": stats.is_watertight_manifold(),
                })
            });
            #[cfg(feature = "full-tools")]
            {
                let material_info = ent
                    .material_id
                    .and_then(|mid| scene.materials.get(&mid))
                    .cloned();
                Ok(ToolCallOutput::text(json!({
                    "entity": ent,
                    "euler_deg": ent.transform.euler_deg().to_array(),
                    "world_aabb": world_aabb.map(|b| json!({
                        "min": b.min.to_array(),
                        "max": b.max.to_array(),
                        "center": b.center().to_array(),
                        "size": b.size().to_array(),
                    })),
                    "mesh": mesh_info,
                    "material": material_info,
                })))
            }
            #[cfg(not(feature = "full-tools"))]
            {
                let material_info = ent.material_id.and_then(|mid| scene.materials.get(&mid)).map(|m| {
                    json!({
                        "id": m.id,
                        "name": m.name,
                        "base_color": m.base_color,
                        "metallic": m.metallic,
                        "roughness": m.roughness,
                        "ior": m.ior,
                        "transmission": m.transmission,
                    })
                });
                Ok(ToolCallOutput::text(json!({
                    "entity": {
                        "id": ent.id,
                        "name": ent.name,
                        "parent": ent.parent,
                        "visible": ent.visible,
                        "translation": ent.transform.translation.to_array(),
                        "scale": ent.transform.scale.to_array(),
                        "mesh_id": ent.mesh_id,
                        "material_id": ent.material_id,
                        "tags": ent.tags,
                    },
                    "euler_deg": ent.transform.euler_deg().to_array(),
                    "world_aabb": world_aabb.map(|b| json!({
                        "min": b.min.to_array(),
                        "max": b.max.to_array(),
                        "center": b.center().to_array(),
                        "size": b.size().to_array(),
                    })),
                    "mesh": mesh_info,
                    "material": material_info,
                })))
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
                .cloned()
                .ok_or_else(|| "missing 'commands' array".to_string())?;
            let cmds: Vec<Command> =
                serde_json::from_value(cmds_val).map_err(|e| format!("invalid commands: {e}"))?;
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
            Ok(ToolCallOutput::text(json!({ "undone": label })))
        }
        "scene_redo" => {
            let label = {
                let mut eng = shared.engine.lock().map_err(|e| e.to_string())?;
                eng.redo(CommandSource::Mcp).map_err(|e| e.to_string())?
            };
            shared.notify_changed();
            Ok(ToolCallOutput::text(json!({ "redone": label })))
        }
        "scene_snapshot" => {
            let snap_name = req_str(&args, "name")?;
            let mut eng = shared.engine.lock().map_err(|e| e.to_string())?;
            eng.create_snapshot(snap_name);
            Ok(ToolCallOutput::text(json!({ "snapshot": snap_name })))
        }
        "scene_restore" => {
            let snap_name = req_str(&args, "name")?;
            {
                let mut eng = shared.engine.lock().map_err(|e| e.to_string())?;
                eng.restore_snapshot(snap_name, CommandSource::Mcp)
                    .map_err(|e| e.to_string())?;
            }
            shared.notify_changed();
            Ok(ToolCallOutput::text(json!({ "restored": snap_name })))
        }
        "scene_save" => {
            let path = req_str(&args, "path")?;
            let eng = shared.engine.lock().map_err(|e| e.to_string())?;
            eng.save_project(path).map_err(|e| e.to_string())?;
            Ok(ToolCallOutput::text(json!({ "saved": path })))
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
            Ok(ToolCallOutput::text(json!({ "loaded": path })))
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
                .cloned()
                .ok_or_else(|| "missing 'primitive'".to_string())?;
            let primitive: PrimitiveSpec =
                serde_json::from_value(prim_val).map_err(|e| format!("invalid primitive: {e}"))?;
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
            let aniso = opt_f32(&args, "anisotropy");
            let abs_col = opt_vec3(&args, "absorption_color");
            let abs_dist = opt_f32(&args, "absorption_distance");
            let disp = opt_f32(&args, "dispersion");
            if (ccr.is_some()
                || sss.is_some()
                || sss_col.is_some()
                || sss_rad.is_some()
                || sheen.is_some()
                || sheen_tint.is_some()
                || aniso.is_some()
                || abs_col.is_some()
                || abs_dist.is_some()
                || disp.is_some())
                && let Ok(mut eng) = shared.engine.lock()
            {
                if let Some(m) = eng.scene_mut().materials.get_mut(&mid) {
                    if let Some(v) = ccr { m.clearcoat_roughness = v.clamp(0.0, 1.0); }
                    if let Some(v) = sss { m.subsurface = v.clamp(0.0, 1.0); }
                    if let Some(v) = sss_col { m.subsurface_color = v; }
                    if let Some(v) = sss_rad { m.subsurface_radius = [v[0].max(0.001), v[1].max(0.001), v[2].max(0.001)]; }
                    if let Some(v) = sheen { m.sheen = v.clamp(0.0, 1.0); }
                    if let Some(v) = sheen_tint { m.sheen_tint = v; }
                    if let Some(v) = aniso { m.anisotropy = v.clamp(0.0, 1.0); }
                    if let Some(v) = abs_col { m.absorption_color = v; }
                    if let Some(v) = abs_dist { m.absorption_distance = v.max(0.0005); }
                    if let Some(v) = disp { m.dispersion = v.clamp(0.0, 0.25); }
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
            let kind: LightKind = serde_json::from_value(
                args.get("kind")
                    .cloned()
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
            Ok(ToolCallOutput::text(exec_one(shared, cmd)?))
        }
        #[cfg(feature = "full-tools")]
        "light_update" => {
            let cmd = Command::UpdateLight {
                light_id: LightId(req_u64(&args, "light_id")?),
                position: opt_vec3(&args, "position"),
                direction: opt_vec3(&args, "direction"),
                color: opt_vec3(&args, "color"),
                intensity: opt_f32(&args, "intensity"),
                range: opt_f32(&args, "range"),
                cast_shadows: args.get("cast_shadows").and_then(|v| v.as_bool()),
                enabled: args.get("enabled").and_then(|v| v.as_bool()),
            };
            Ok(ToolCallOutput::text(exec_one(shared, cmd)?))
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
            let cmd = Command::UpdateCamera {
                camera_id: args.get("camera_id").and_then(|v| v.as_u64()).map(CameraId),
                position: opt_vec3(&args, "position"),
                target: opt_vec3(&args, "target"),
                fov_y_deg: opt_f32(&args, "fov_y_deg"),
                set_active: args
                    .get("set_active")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
            };
            Ok(ToolCallOutput::text(exec_one(shared, cmd)?))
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
            Ok(ToolCallOutput::text(json!({
                "valid": aabb.is_valid(),
                "min": aabb.min.to_array(),
                "max": aabb.max.to_array(),
                "center": aabb.center().to_array(),
                "size": aabb.size().to_array(),
                "volume": aabb.volume(),
            })))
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
            Ok(ToolCallOutput::text(json!({
                "center_distance": ba.center().distance(bb.center()),
                "surface_aabb_gap": ba.distance_to_aabb(&bb),
                "overlapping": ba.overlaps(&bb, 1e-4),
                "delta_a_to_b": (bb.center() - ba.center()).to_array(),
            })))
        }
        #[cfg(feature = "full-tools")]
        "spatial_place_relative" => {
            let relation: SpatialRelation = serde_json::from_value(
                args.get("relation")
                    .cloned()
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
            Ok(ToolCallOutput::text(json!({
                "hit": hit.is_some(),
                "result": hit,
            })))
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
            Ok(ToolCallOutput::text(json!({
                "overlap_count": overlaps.len(),
                "overlaps": overlaps,
            })))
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
            let shading: ShadingMode = args
                .get("shading")
                .cloned()
                .map(serde_json::from_value)
                .transpose()
                .map_err(|e| format!("invalid shading mode: {e}"))?
                .unwrap_or(ShadingMode::Pbr);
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

            let camera_override = if opt_vec3(&args, "camera_position").is_some()
                || opt_vec3(&args, "camera_target").is_some()
                || opt_f32(&args, "fov_y_deg").is_some()
            {
                let mut cam: Camera = scene_snapshot.active_camera().clone();
                if let Some(p) = opt_vec3(&args, "camera_position") {
                    cam.position = Vec3::from_array(p);
                }
                if let Some(t) = opt_vec3(&args, "camera_target") {
                    cam.target = Vec3::from_array(t);
                }
                if let Some(f) = opt_f32(&args, "fov_y_deg") {
                    cam.fov_y_deg = f.clamp(5.0, 140.0);
                }
                Some(cam)
            } else {
                None
            };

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
            let png_bytes = frame.to_png_bytes()?;
            if let Some(ref path) = save_path {
                if let Some(parent) = path.parent()
                    && !parent.as_os_str().is_empty() {
                        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                    }
                std::fs::write(path, &png_bytes).map_err(|e| e.to_string())?;
            }

            let meta = json!({
                "width": frame.width,
                "height": frame.height,
                "shading": shading,
                "quad_view": quad_view,
                "render_ms": frame.render_ms,
                "draw_calls": frame.draw_calls,
                "triangles": frame.triangles,
                "mean_luminance": frame.mean_luminance(),
                "png_bytes": png_bytes.len(),
                "saved_path": save_path.map(|p| p.display().to_string()),
            });

            if include_image {
                let b64 = base64::engine::general_purpose::STANDARD.encode(&png_bytes);
                Ok(ToolCallOutput::text_and_image(meta, b64))
            } else {
                Ok(ToolCallOutput::text(meta))
            }
        }
        #[cfg(feature = "full-tools")]
        "io_import" => {
            let path = req_str(&args, "path")?;
            let mut imported = Vec::new();
            {
                let mut eng = shared.engine.lock().map_err(|e| e.to_string())?;
                eng.commit_external_mutation(
                    format!("Import {path}"),
                    CommandSource::Mcp,
                    |scene| {
                        imported = bary_io::import_asset(scene, path).map_err(|e| {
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
            Ok(ToolCallOutput::text(json!({
                "imported_count": imported.len(),
                "entity_ids": imported,
            })))
        }
        "io_export" => {
            let path = req_str(&args, "path")?;
            let eng = shared.engine.lock().map_err(|e| e.to_string())?;
            bary_io::export_asset(eng.scene(), path).map_err(|e| e.to_string())?;
            Ok(ToolCallOutput::text(json!({ "exported": path })))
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
            let op: BooleanOp = serde_json::from_value(
                args.get("op")
                    .cloned()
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
            let stroke: SculptStroke = serde_json::from_value(
                args.get("stroke")
                    .cloned()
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
            let graph: GeoNodeGraph = serde_json::from_value(
                args.get("graph")
                    .cloned()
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
            Ok(ToolCallOutput::text(json!({
                "entity_id": eid,
                "geo_node_graph": ent.geo_node_graph,
            })))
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
            let camera_override = if opt_vec3(&args, "camera_position").is_some()
                || opt_vec3(&args, "camera_target").is_some()
            {
                let mut cam = scene_snapshot.active_camera().clone();
                if let Some(p) = opt_vec3(&args, "camera_position") {
                    cam.position = Vec3::from_array(p);
                }
                if let Some(t) = opt_vec3(&args, "camera_target") {
                    cam.target = Vec3::from_array(t);
                }
                Some(cam)
            } else {
                None
            };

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
            let png_bytes = frame.to_png_bytes()?;
            if let Some(ref path) = save_path {
                if let Some(parent) = path.parent()
                    && !parent.as_os_str().is_empty() {
                        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                    }
                std::fs::write(path, &png_bytes).map_err(|e| e.to_string())?;
            }
            let meta = json!({
                "renderer": shared.viewport.renderer_label(),
                "width": frame.width,
                "height": frame.height,
                "samples": samples,
                "max_bounces": max_bounces,
                "denoise": denoise,
                "render_ms": frame.render_ms,
                "triangles": frame.triangles,
                "mean_luminance": frame.mean_luminance(),
                "png_bytes": png_bytes.len(),
                "saved_path": save_path.map(|p| p.display().to_string()),
            });
            if include_image {
                let b64 = base64::engine::general_purpose::STANDARD.encode(&png_bytes);
                Ok(ToolCallOutput::text_and_image(meta, b64))
            } else {
                Ok(ToolCallOutput::text(meta))
            }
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
            let graph: ShaderNodeGraph = serde_json::from_value(
                args.get("graph")
                    .cloned()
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
            let target: TrackTarget = serde_json::from_value(
                args.get("target")
                    .cloned()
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
                .cloned()
                .map(serde_json::from_value)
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
            Ok(ToolCallOutput::text(json!({
                "output_dir": out_dir.display().to_string(),
                "frames_rendered": frames,
                "width": width,
                "height": height,
                "pathtrace": use_pt,
                "total_ms": total_ms,
                "avg_ms_per_frame": total_ms / frames as f64,
            })))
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
                    serde_json::from_value(v.clone())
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
            Ok(ToolCallOutput::text(json!({
                "schema": ir.schema,
                "version": ir.version,
                "node_count": ir.nodes.len(),
                "material_count": ir.materials.len(),
                "light_count": ir.lights.len(),
                "camera_count": ir.cameras.len(),
                "bytes": ir_json.len(),
                "saved_path": save_path.map(|p| p.display().to_string()),
                "ir_json": ir_json,
                "ir": ir,
            })))
        }
        #[cfg(feature = "full-tools")]
        "import_bary_ir" => {
            let ir: bary_io::BarySceneIR = if let Some(raw) = args.get("json").and_then(|v| v.as_str()) {
                serde_json::from_str(raw).map_err(|e| format!("invalid BarySceneIR JSON: {e}"))?
            } else if let Some(obj) = args.get("ir") {
                serde_json::from_value(obj.clone())
                    .map_err(|e| format!("invalid BarySceneIR object: {e}"))?
            } else if let Some(path) = args.get("path").and_then(|v| v.as_str()) {
                let data = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
                serde_json::from_str(&data).map_err(|e| format!("invalid BarySceneIR file: {e}"))?
            } else {
                return Err("provide 'json', 'ir', or 'path'".into());
            };
            let imported_scene =
                bary_io::import_bary_ir_to_scene(&ir).map_err(|e| e.to_string())?;
            let summary = json!({
                "schema": ir.schema,
                "scene_name": imported_scene.name,
                "entity_count": imported_scene.entities.len(),
                "material_count": imported_scene.materials.len(),
                "light_count": imported_scene.lights.len(),
                "camera_count": imported_scene.cameras.len(),
                "undoable": true,
            });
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
            let mut out = json!({
                "title": title,
                "bytes": bytes,
                "within_40kb_budget": bytes < 40_960,
                "saved_path": save_path.map(|p| p.display().to_string()),
            });
            if include_html {
                out["html"] = json!(html);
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
            Ok(ToolCallOutput::text(json!({
                "output_dir": out_dir.display().to_string(),
                "frames_rendered": frames,
                "width": width,
                "height": height,
                "pathtrace": use_pt,
                "total_ms": total_ms,
                "avg_ms_per_frame": total_ms / frames as f64,
            })))
        }
        #[cfg(feature = "full-tools")]
        "cinema_create_asset" => {
            let asset: CinemaAssetSpec = serde_json::from_value(
                args.get("asset")
                    .cloned()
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
                .cloned()
                .map(serde_json::from_value)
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
            if let (Some(up_arr), Some(lid)) = (up_override, out_res.light_id) {
                let up_v = Vec3::from_array(up_arr);
                if up_v.is_finite() && up_v.length_squared() > 1e-8
                    && let Ok(mut eng) = shared.engine.lock()
                {
                    if let Some(l) = eng.scene_mut().lights.get_mut(&lid) {
                        l.up = up_v.normalize();
                    }
                    eng.scene_mut().bump_version();
                }
            }
            Ok(ToolCallOutput::text(out_res))
        }
        #[cfg(feature = "full-tools")]
        "cinema_set_environment" => {
            let sky_model: Option<SkyModel> = args
                .get("sky_model")
                .cloned()
                .map(serde_json::from_value)
                .transpose()
                .map_err(|e| format!("invalid sky_model: {e}"))?;
            let tone_mapper: Option<ToneMapper> = args
                .get("tone_mapper")
                .cloned()
                .map(serde_json::from_value)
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

            let meta = json!({
                "output_dir": out_dir.display().to_string(),
                "width": aovs.beauty.width,
                "height": aovs.beauty.height,
                "samples": samples,
                "format": format,
                "render_ms": aovs.beauty.render_ms,
                "triangles": aovs.beauty.triangles,
                "aovs": written_files,
                "diagnostics": {
                    "mean_luminance": aovs.mean_luminance,
                    "clipped_highlight_ratio": aovs.clipped_highlight_ratio,
                    "crushed_shadow_ratio": aovs.crushed_shadow_ratio,
                }
            });
            if include_image && let Some(ref png) = beauty_png {
                let b64 = base64::engine::general_purpose::STANDARD.encode(png);
                Ok(ToolCallOutput::text_and_image(meta, b64))
            } else {
                Ok(ToolCallOutput::text(meta))
            }
        }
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
            Ok(ToolCallOutput::text(json!({
                "output_dir": out_dir.display().to_string(),
                "frames_rendered": frames,
                "width": width,
                "height": height,
                "samples": samples,
                "temporal_reuse": temporal_reuse,
                "total_ms": total_ms,
                "avg_ms_per_frame": total_ms / frames as f64,
            })))
        }
        #[cfg(not(feature = "full-tools"))]
        "export_bary_ir" | "export_bary_web_html" => Err(
            "exporting .bary.json or .html requires `bary` or `bary-pro` (`full-tools` feature)"
                .into(),
        ),
        other => Err(format!("unknown tool '{other}'")),
    }
}

fn exec_one(shared: &SharedEngine, cmd: Command) -> Result<bary_command::CommandResult, String> {
    let res = {
        let mut eng = shared.engine.lock().map_err(|e| e.to_string())?;
        eng.execute(cmd, CommandSource::Mcp)
            .map_err(|e| e.to_string())?
    };
    shared.notify_changed();
    Ok(res)
}

fn req_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args.get(key)
        .and_then(|v| v.as_str())
        .ok_or_else(|| format!("missing string argument '{key}'"))
}

#[cfg(feature = "full-tools")]
fn req_u64(args: &Value, key: &str) -> Result<u64, String> {
    args.get(key)
        .and_then(|v| v.as_u64())
        .ok_or_else(|| format!("missing integer argument '{key}'"))
}

fn opt_f32(args: &Value, key: &str) -> Option<f32> {
    args.get(key).and_then(|v| v.as_f64()).map(|x| x as f32)
}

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
fn opt_string_vec(args: &Value, key: &str) -> Option<Vec<String>> {
    let arr = args.get(key)?.as_array()?;
    Some(
        arr.iter()
            .filter_map(|v| v.as_str().map(String::from))
            .collect(),
    )
}

#[cfg(feature = "full-tools")]
fn opt_usize_vec(args: &Value, key: &str) -> Option<Vec<usize>> {
    let arr = args.get(key)?.as_array()?;
    Some(
        arr.iter()
            .filter_map(|v| v.as_u64().map(|x| x as usize))
            .collect(),
    )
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
