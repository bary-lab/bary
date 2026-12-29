//! Industrial 3D asset interoperability: glTF 2.0 (.glb/.gltf), Wavefront (.obj),
//! Pixar OpenUSD ASCII (.usda), Binary/ASCII STL (.stl), 3MF (.3mf), Dimensioned CAD SVG Blueprints (.svg),
//! Zero-GPU CPU Studio Preview rasterizer, canonical `BarySceneIR v1` (.bary.json), and
//! self-contained Bary Web HTML showcase export.

#[cfg(feature = "full-io")]
pub mod aov_io;
#[cfg(feature = "full-io")]
pub mod bary_ir;
pub mod cpu_pathtrace;
pub mod cpu_preview;
pub mod gltf_io;
pub mod obj;
pub mod png_enc;
pub mod step;
pub mod stl;
pub mod svg_blueprint;
pub mod threemf;
pub(crate) mod triangulate;
#[cfg(feature = "full-io")]
pub mod usd;
#[cfg(feature = "full-io")]
pub mod web_export;

#[cfg(feature = "full-io")]
pub use aov_io::{
    ExrChannel, encode_exr_f32, encode_npy_f32, encode_npy_u32, write_exr_f32, write_npy_f32,
    write_npy_u32,
};
#[cfg(feature = "full-io")]
pub use bary_ir::{
    BARY_SCENE_IR_SCHEMA, BARY_SCENE_IR_VERSION, BaryAlphaMode, BaryAnimationChannel,
    BaryAnimationClip, BaryAnimationInterpolation, BaryAnimationPath, BaryCamera, BaryEnvironment,
    BaryGeometry, BaryGeometryKind, BaryLight, BaryLightKind, BaryMaterial, BaryNode, BaryPhysics,
    BarySceneIR, BarySceneMeta, BaryTexture, export_bary_ir_file, export_bary_ir_json,
    export_scene_to_bary_ir, import_bary_ir_file, import_bary_ir_json, import_bary_ir_to_scene,
};
pub use cpu_pathtrace::render_cpu_pathtrace;
pub use cpu_preview::render_cpu_studio_preview;
pub use png_enc::encode_rgba8_png;
pub use step::{export_step, export_step_string};
pub use stl::{export_stl, export_stl_bytes, import_stl};
pub use svg_blueprint::{export_svg_blueprint, export_svg_blueprint_string};
pub use threemf::{export_3mf, export_3mf_bytes};
#[cfg(feature = "full-io")]
pub use threemf::{import_3mf, import_3mf_bytes};
#[cfg(feature = "full-io")]
pub use web_export::export_scene_to_bary_web_html;

use bary_scene::{EntityId, Scene};
use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum IoError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("glTF error: {0}")]
    Gltf(String),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("invalid BarySceneIR: {0}")]
    InvalidSceneIr(String),
    #[error("unsupported file format: {0}")]
    UnsupportedFormat(String),
}

pub(crate) fn write_file_ensuring_parent(path: &Path, data: &[u8]) -> Result<(), IoError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, data)?;
    Ok(())
}

/// Auto-dispatch import based on file extension (`.glb`, `.gltf`, `.obj`, `.stl`, `.3mf`, `.usda`).
pub fn import_asset(scene: &mut Scene, path: impl AsRef<Path>) -> Result<Vec<EntityId>, IoError> {
    import_asset_path(scene, path.as_ref(), None)
}

/// Import a 3D asset (`.glb`, `.gltf`, `.obj`, `.stl`, `.3mf`, `.usda`), optionally evaluating glTF
/// skeletal/keyframe animation tracks at `anim_time` seconds (zero env-var mutation!).
pub fn import_asset_at_time(
    scene: &mut Scene,
    path: impl AsRef<Path>,
    anim_time: Option<f32>,
) -> Result<Vec<EntityId>, IoError> {
    import_asset_path(scene, path.as_ref(), anim_time)
}

fn import_asset_path(
    scene: &mut Scene,
    path: &Path,
    anim_time: Option<f32>,
) -> Result<Vec<EntityId>, IoError> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "glb" | "gltf" => gltf_io::import_gltf_at_time(scene, path, anim_time),
        "obj" => obj::import_obj(scene, path),
        "stl" => stl::import_stl(scene, path),
        #[cfg(feature = "full-io")]
        "3mf" => threemf::import_3mf(scene, path),
        #[cfg(feature = "full-io")]
        "usda" | "usd" => usd::import_usda(scene, path),
        _ => Err(IoError::UnsupportedFormat(ext)),
    }
}

/// Auto-dispatch export based on file extension (`.glb`, `.obj`, `.stl`, `.3mf`, `.step`, `.stp`, `.svg`, `.usda`, `.bary.json`, `.html`).
pub fn export_asset(scene: &Scene, path: impl AsRef<Path>) -> Result<(), IoError> {
    export_asset_path(scene, path.as_ref())
}

fn export_asset_path(scene: &Scene, path: &Path) -> Result<(), IoError> {
    let lower = path.to_string_lossy().to_ascii_lowercase();
    if lower.ends_with(".bary.json") {
        #[cfg(feature = "full-io")]
        {
            bary_ir::export_bary_ir_file(scene, path)?;
            return Ok(());
        }
        #[cfg(not(feature = "full-io"))]
        {
            return Err(IoError::UnsupportedFormat(
                "bary.json export requires bary or bary-pro".into(),
            ));
        }
    }
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "glb" => gltf_io::export_glb(scene, path),
        "obj" => obj::export_obj(scene, path),
        "stl" => stl::export_stl(scene, path),
        "3mf" => threemf::export_3mf(scene, path),
        "step" | "stp" => step::export_step(scene, path),
        "svg" => svg_blueprint::export_svg_blueprint(scene, path),
        #[cfg(feature = "full-io")]
        "usda" => usd::export_usda(scene, path),
        #[cfg(feature = "full-io")]
        "html" | "htm" => {
            let html = web_export::export_scene_to_bary_web_html(scene, &scene.name)?;
            write_file_ensuring_parent(path, html.as_bytes())
        }
        _ => Err(IoError::UnsupportedFormat(ext)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glb_obj_and_usda_roundtrip_preserve_scene_geometry() {
        let studio = Scene::new_studio_default();
        let orig_tris = studio.total_triangles();

        // GLB round-trip
        let glb_path = std::env::temp_dir().join("bary_studio_test_roundtrip.glb");
        export_asset(&studio, &glb_path).expect("export glb");
        let mut imported_glb = Scene::new_empty("GlbImport");
        let ids = import_asset(&mut imported_glb, &glb_path).expect("import glb");
        assert_eq!(ids.len(), studio.entities.len());
        assert_eq!(imported_glb.total_triangles(), orig_tris);
        let _ = std::fs::remove_file(&glb_path);

        // OBJ round-trip
        let obj_path = std::env::temp_dir().join("bary_studio_test_roundtrip.obj");
        export_asset(&studio, &obj_path).expect("export obj");
        let mut imported_obj = Scene::new_empty("ObjImport");
        let ids_obj = import_asset(&mut imported_obj, &obj_path).expect("import obj");
        assert_eq!(ids_obj.len(), studio.entities.len());
        assert_eq!(imported_obj.total_triangles(), orig_tris);
        let _ = std::fs::remove_file(&obj_path);
        let _ = std::fs::remove_file(obj_path.with_extension("mtl"));

        // OpenUSD (.usda) round-trip
        let usd_path = std::env::temp_dir().join("bary_studio_test_roundtrip.usda");
        export_asset(&studio, &usd_path).expect("export usda");
        let mut imported_usd = Scene::new_empty("UsdImport");
        let ids_usd = import_asset(&mut imported_usd, &usd_path).expect("import usda");
        assert_eq!(ids_usd.len(), studio.entities.len());
        assert_eq!(imported_usd.total_triangles(), orig_tris);
        assert!(imported_usd.materials.len() >= studio.materials.len());
        let _ = std::fs::remove_file(&usd_path);
    }

    #[test]
    fn bary_ir_v1_lossless_roundtrip_and_deterministic_json() {
        use bary_geo::{BodyMotion, ColliderShape, PrimitiveSpec, RigidBodyState};
        use bary_math::{Transform, Vec3};
        use bary_scene::{AlphaMode, MaterialId, PbrMaterial};

        let mut studio = Scene::new_studio_default();

        // Add parented child + custom PBR material (alpha_mode, double_sided, transmission, ior) + physics
        let glass_mat = studio.add_material(PbrMaterial {
            id: MaterialId(0),
            name: "EmeraldGlass".into(),
            base_color: [0.1, 0.9, 0.55, 0.85],
            metallic: 0.05,
            roughness: 0.08,
            emissive: [0.02, 0.25, 0.12],
            emissive_strength: 1.5,
            ior: 1.52,
            transmission: 0.92,
            alpha_mode: AlphaMode::Blend,
            alpha_cutoff: 0.35,
            double_sided: true,
            ..PbrMaterial::default_clay(MaterialId(0), "EmeraldGlass")
        });
        let parent_id = studio.find_entity_by_name("HeroCube").unwrap();
        let child_id = studio.create_primitive_entity(
            "CrystalCap",
            PrimitiveSpec::Cylinder {
                radius: 0.3,
                height: 0.5,
                segments: 24,
            },
            Transform::from_translation(Vec3::new(0.0, 0.95, 0.0)),
            Some(glass_mat),
            vec!["prop".into(), "glass".into()],
        );
        studio.set_parent(child_id, Some(parent_id)).unwrap();
        studio.entities.get_mut(&child_id).unwrap().rigid_body = Some(RigidBodyState {
            motion: BodyMotion::Dynamic,
            collider: ColliderShape::Box {
                half_extents: [0.3, 0.25, 0.3],
            },
            mass: 2.5,
            ..RigidBodyState::default()
        });

        // Export to BarySceneIR v1
        let ir = export_scene_to_bary_ir(&studio);
        assert_eq!(ir.schema, "bary.scene.v1");
        assert_eq!(ir.version, "1.0.0");
        assert_eq!(ir.meta.generator, "bary-studio");
        assert_eq!(ir.meta.up_axis, "Y");
        assert_eq!(ir.meta.units, "meters");

        // Verify exact camelCase JSON keys & deterministic formatting
        let json1 = export_bary_ir_json(&studio).expect("export json 1");
        let json2 = export_bary_ir_json(&studio).expect("export json 2");
        assert_eq!(json1, json2, "canonical JSON must be byte-identical for clean Git diffs");

        let val: serde_json::Value = serde_json::from_str(&json1).unwrap();
        assert_eq!(val["schema"], "bary.scene.v1");
        assert_eq!(val["meta"]["upAxis"], "Y");
        assert!(val["environment"]["ambientIntensity"].is_number());
        assert!(val["cameras"][0]["fovDeg"].is_number());
        assert!(val["lights"][0]["castShadow"].is_boolean());
        assert!(val["materials"][0]["baseColor"].is_array());
        assert!(val["materials"][0]["alphaMode"].is_string());
        assert!(val["materials"][0]["doubleSided"].is_boolean());
        assert!(val["nodes"][0]["rotationQuat"].is_array());
        assert!(val["nodes"][0]["geometry"]["boundsMin"].is_array());
        assert!(val["nodes"][0]["geometry"]["boundsMax"].is_array());

        // Import back and verify lossless parity
        let restored = import_bary_ir_json(&json1).expect("import bary ir");
        assert_eq!(restored.entities.len(), studio.entities.len());
        assert_eq!(restored.materials.len(), studio.materials.len());
        assert_eq!(restored.lights.len(), studio.lights.len());
        assert_eq!(restored.cameras.len(), studio.cameras.len());
        assert_eq!(restored.total_triangles(), studio.total_triangles());

        // Verify stable IDs, parent link, PBR material fields, and physics survived round-trip
        let restored_child = restored.entities.get(&child_id).expect("child ID preserved");
        assert_eq!(restored_child.parent, Some(parent_id));
        assert_eq!(restored_child.material_id, Some(glass_mat));
        assert_eq!(restored_child.tags, vec!["prop", "glass"]);
        let rb = restored_child.rigid_body.as_ref().expect("physics preserved");
        assert_eq!(rb.motion, BodyMotion::Dynamic);
        assert!((rb.mass - 2.5).abs() < 1e-4);

        let restored_mat = restored.materials.get(&glass_mat).expect("material ID preserved");
        assert_eq!(restored_mat.alpha_mode, AlphaMode::Blend);
        assert!((restored_mat.alpha_cutoff - 0.35).abs() < 1e-4);
        assert!(restored_mat.double_sided);
        assert!((restored_mat.ior - 1.52).abs() < 1e-4);
        assert!((restored_mat.transmission - 0.92).abs() < 1e-4);

        // Second export after import matches first export structurally & deterministically
        let json_roundtrip = export_bary_ir_json(&restored).expect("re-export");
        assert_eq!(json1, json_roundtrip, "BarySceneIR v1 round-trip must be idempotent");
    }

    #[test]
    fn bary_ir_import_rejects_bad_schema_and_parent_cycles() {
        let mut bad_ir = export_scene_to_bary_ir(&Scene::new_studio_default());
        bad_ir.schema = "wrong.schema.v0".into();
        assert!(matches!(
            import_bary_ir_to_scene(&bad_ir),
            Err(IoError::InvalidSceneIr(_))
        ));

        let mut cycle_ir = export_scene_to_bary_ir(&Scene::new_studio_default());
        let id0 = cycle_ir.nodes[0].id.clone();
        let id1 = cycle_ir.nodes[1].id.clone();
        cycle_ir.nodes[0].parent_id = Some(id1);
        cycle_ir.nodes[1].parent_id = Some(id0);
        assert!(matches!(
            import_bary_ir_to_scene(&cycle_ir),
            Err(IoError::InvalidSceneIr(_))
        ));
    }

    #[test]
    fn bary_web_html_export_is_self_contained_and_under_40kb() {
        let mut studio = Scene::new_studio_default();
        studio.name = "Demo </script><img onerror=alert(1)>".into();
        let html = export_scene_to_bary_web_html(&studio, "Bary Studio Showcase").unwrap();
        assert!(html.len() < 40_960, "expected < 40 KB, got {} bytes", html.len());
        assert!(html.contains("<!DOCTYPE html>"));
        assert!(html.contains(r#"id="bary-scene-ir""#));
        assert!(html.contains(r#""schema":"bary.scene.v1""#));
        assert!(html.contains("WebGPU GGX·AgX"));
        assert!(html.contains("fn agxPunchy("));
        assert!(html.contains("fn evalPbr("));
        assert!(html.contains("lights: array<Lgt, 8>"));
        assert!(html.contains("document.createTextNode(n.name)"));
        assert!(!html.contains("</script><img"));
        assert!(!html.contains("http://"), "must have zero external HTTP links");
        assert!(!html.contains("https://"), "must have zero external HTTPS links");
    }

    #[test]
    fn bary_ir_imports_external_ts_string_ids_and_roundtrips_inline_meshes() {
        // Simulate a scene authored in the TypeScript `bary` engine with custom string IDs + meshInline
        let ts_authored = r#"{
            "schema": "bary.scene.v1",
            "version": "1.0.0",
            "meta": { "name": "BaryWebScene", "generator": "bary", "upAxis": "Y", "units": "meters" },
            "environment": { "background": [0.1, 0.12, 0.16], "ambientIntensity": 0.6, "exposure": 1.1 },
            "cameras": [
                { "id": "main-cam", "name": "Main", "position": [0, 3, 6], "target": [0, 0.5, 0], "up": [0, 1, 0], "fovDeg": 50, "near": 0.1, "far": 200, "active": true }
            ],
            "lights": [
                { "id": "key-sun", "name": "Key", "kind": "directional", "color": [1, 0.95, 0.9], "intensity": 3.0, "position": [4, 8, 4], "direction": [-0.4, -0.8, -0.4], "range": 100, "castShadow": true }
            ],
            "materials": [
                { "id": "gold-mat", "name": "Gold", "baseColor": [0.95, 0.8, 0.3, 1.0], "metallic": 0.95, "roughness": 0.18, "emissive": [0, 0, 0], "emissiveStrength": 0, "ior": 1.5, "transmission": 0, "alphaMode": "opaque", "alphaCutoff": 0.5, "doubleSided": false }
            ],
            "nodes": [
                {
                    "id": "pedestal",
                    "name": "Pedestal",
                    "parentId": null,
                    "position": [0, 0.5, 0],
                    "rotationQuat": [0, 0, 0, 1],
                    "scale": [1, 1, 1],
                    "visible": true,
                    "grounded": true,
                    "materialId": "gold-mat",
                    "geometry": { "kind": "box", "params": { "width": 2.0, "height": 1.0, "depth": 2.0 }, "boundsMin": [-1, -0.5, -1], "boundsMax": [1, 0.5, 1] },
                    "tags": ["base"]
                },
                {
                    "id": "custom-pyramid",
                    "name": "Pyramid",
                    "parentId": "pedestal",
                    "position": [0, 0.5, 0],
                    "rotationQuat": [0, 0, 0, 1],
                    "scale": [1, 1, 1],
                    "visible": true,
                    "grounded": true,
                    "materialId": "gold-mat",
                    "geometry": {
                        "kind": "meshInline",
                        "params": {
                            "positions": [0, 1, 0, -0.5, 0, 0.5, 0.5, 0, 0.5, 0, 0, -0.5],
                            "indices": [0, 1, 2, 0, 2, 3, 0, 3, 1, 1, 3, 2]
                        },
                        "boundsMin": [-0.5, 0, -0.5],
                        "boundsMax": [0.5, 1, 0.5]
                    },
                    "tags": ["hero"]
                }
            ]
        }"#;

        let scene = import_bary_ir_json(ts_authored).expect("import TS-authored bary.scene.v1");
        assert_eq!(scene.name, "BaryWebScene");
        assert_eq!(scene.entities.len(), 2);
        let ped_id = scene.find_entity_by_name("Pedestal").unwrap();
        let pyr_id = scene.find_entity_by_name("Pyramid").unwrap();
        assert_eq!(scene.entities[&pyr_id].parent, Some(ped_id));
        assert_eq!(scene.total_triangles(), 12 + 4);

        // Re-export and verify meshInline survived cleanly
        let ir2 = export_scene_to_bary_ir(&scene);
        assert!(ir2.nodes.iter().any(|n| n.name == "Pyramid" && n.geometry.kind == BaryGeometryKind::MeshInline));
    }

    // ---- Helper to pack minimal GLB bytes for Khronos glTF 2.0 & adversarial fuzz tests ----
    fn build_glb(doc: &serde_json::Value, bin: &[u8]) -> Vec<u8> {
        let mut json_bytes = serde_json::to_vec(doc).unwrap();
        while !json_bytes.len().is_multiple_of(4) {
            json_bytes.push(b' ');
        }
        let mut bin_padded = bin.to_vec();
        while !bin_padded.len().is_multiple_of(4) {
            bin_padded.push(0);
        }
        let total = 12 + 8 + json_bytes.len() + if bin_padded.is_empty() { 0 } else { 8 + bin_padded.len() };
        let mut out = Vec::with_capacity(total);
        out.extend_from_slice(&0x4654_6C67u32.to_le_bytes());
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&0x4E4F_534Au32.to_le_bytes());
        out.extend_from_slice(&json_bytes);
        if !bin_padded.is_empty() {
            out.extend_from_slice(&(bin_padded.len() as u32).to_le_bytes());
            out.extend_from_slice(&0x004E_4942u32.to_le_bytes());
            out.extend_from_slice(&bin_padded);
        }
        out
    }

    #[test]
    fn gltf_negative_scale_single_nested_and_double_mirror_preserve_winding_and_normals() {
        use bary_geo::PrimitiveSpec;
        use bary_math::Vec3;

        // Build a valid unit cube GLB and mutate node scales to test:
        // 1) single negative scale [-1, 1, 1]
        // 2) nested parent [-1, 1, 1] -> child [1, 1, 1]
        // 3) double mirror parent [-1, 1, 1] -> child [1, -1, 1]
        let cube = PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] }.build();
        let mut bin = Vec::new();
        for v in &cube.vertices {
            bin.extend_from_slice(bytemuck::bytes_of(&v.position));
        }
        let norm_off = bin.len();
        for v in &cube.vertices {
            bin.extend_from_slice(bytemuck::bytes_of(&v.normal));
        }
        let idx_off = bin.len();
        bin.extend_from_slice(bytemuck::cast_slice(&cube.indices));

        let doc = serde_json::json!({
            "asset": { "version": "2.0" },
            "scene": 0,
            "scenes": [{ "nodes": [0, 1, 3] }],
            "nodes": [
                { "name": "SingleNeg", "mesh": 0, "translation": [2.0, 0.0, 0.0], "scale": [-1.0, 1.0, 1.0] },
                { "name": "ParentNeg", "scale": [-1.0, 1.0, 1.0], "children": [2] },
                { "name": "ChildOfNeg", "mesh": 0, "translation": [3.0, 0.0, 0.0] },
                { "name": "DoubleParentNeg", "scale": [-1.0, 1.0, 1.0], "children": [4] },
                { "name": "DoubleChildNeg", "mesh": 0, "translation": [1.0, 0.0, 0.0], "scale": [1.0, -1.0, 1.0] }
            ],
            "meshes": [{
                "primitives": [{ "attributes": { "POSITION": 0, "NORMAL": 1 }, "indices": 2 }]
            }],
            "accessors": [
                { "bufferView": 0, "componentType": 5126, "count": cube.vertices.len(), "type": "VEC3", "min": [-0.5,-0.5,-0.5], "max": [0.5,0.5,0.5] },
                { "bufferView": 1, "componentType": 5126, "count": cube.vertices.len(), "type": "VEC3" },
                { "bufferView": 2, "componentType": 5125, "count": cube.indices.len(), "type": "SCALAR" }
            ],
            "bufferViews": [
                { "buffer": 0, "byteOffset": 0, "byteLength": cube.vertices.len() * 12 },
                { "buffer": 0, "byteOffset": norm_off, "byteLength": cube.vertices.len() * 12 },
                { "buffer": 0, "byteOffset": idx_off, "byteLength": cube.indices.len() * 4 }
            ],
            "buffers": [{ "byteLength": bin.len() }]
        });
        let glb = build_glb(&doc, &bin);

        let mut imported = Scene::new_empty("NegScaleTest");
        gltf_io::import_gltf_bytes(&mut imported, &glb, None).expect("import neg-scale glb");

        for name in ["SingleNeg", "ChildOfNeg", "DoubleChildNeg"] {
            let eid = imported.find_entity_by_name(name).expect(name);
            let world_mat = imported.world_matrix(eid);
            assert!(
                world_mat.determinant() > 0.0,
                "{name} must have positive world determinant, got {}",
                world_mat.determinant()
            );
            let mid = imported.entities[&eid].mesh_id.unwrap();
            let mesh = &imported.meshes[&mid].mesh;
            assert!(
                mesh.signed_volume() > 0.95,
                "{name} must keep outward CCW winding (vol={})",
                mesh.signed_volume()
            );
            // Verify world-space centroid matches expected mirrored placement
            let aabb = imported.world_aabb(eid).unwrap();
            let expected_x = match name {
                "SingleNeg" => 2.0,
                "ChildOfNeg" => -3.0,
                _ => -1.0,
            };
            assert!(
                (aabb.center() - Vec3::new(expected_x, 0.0, 0.0)).length() < 1e-3,
                "{name} world center mismatch: {:?}",
                aabb.center()
            );
        }
    }

    #[test]
    fn gltf_negative_scale_export_and_reimport_roundtrip_stays_outward() {
        use bary_geo::PrimitiveSpec;
        use bary_math::{Transform, Vec3};

        let mut scene = Scene::new_empty("ExportNeg");
        let eid = scene.create_primitive_entity(
            "MirroredCube",
            PrimitiveSpec::Cube { size: [1.0, 2.0, 1.0] },
            Transform::from_euler_deg(Vec3::new(1.5, 0.0, 0.0), Vec3::ZERO, Vec3::new(-1.0, 1.0, 1.0)),
            None,
            vec![],
        );
        let orig_aabb = scene.world_aabb(eid).unwrap();

        let glb = gltf_io::export_glb_bytes(&scene).expect("export neg scale glb");
        let mut restored = Scene::new_empty("RestoredNeg");
        gltf_io::import_gltf_bytes(&mut restored, &glb, None).expect("reimport");
        let re_eid = restored.find_entity_by_name("MirroredCube").unwrap();
        assert!(restored.world_matrix(re_eid).determinant() > 0.0);
        let re_mesh = &restored.meshes[&restored.entities[&re_eid].mesh_id.unwrap()].mesh;
        assert!(re_mesh.signed_volume() > 1.9, "vol={}", re_mesh.signed_volume());
        let re_aabb = restored.world_aabb(re_eid).unwrap();
        assert!((re_aabb.min - orig_aabb.min).length() < 1e-3);
        assert!((re_aabb.max - orig_aabb.max).length() < 1e-3);
    }

    #[test]
    fn gltf_accessor_sparse_with_base_buffer_view_patches_positions_and_indices() {
        use bary_math::Vec3;

        // Base 3 vertices: (0,0,0), (1,0,0), (0,0,0) [v2 patched via sparse -> (0,2,0)]
        // Base indices: [0, 1, 0] [idx 2 patched via sparse -> 2]
        let base_pos: [[f32; 3]; 3] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 0.0]];
        let sparse_pos_idx: [u16; 1] = [2];
        let sparse_pos_val: [[f32; 3]; 1] = [[0.0, 2.0, 0.0]];
        let base_idx: [u16; 3] = [0, 1, 0];
        let sparse_idx_idx: [u8; 1] = [2];
        let sparse_idx_val: [u16; 1] = [2];

        let mut bin = Vec::new();
        let bv0_off = bin.len();
        bin.extend_from_slice(bytemuck::cast_slice(&base_pos));
        let bv1_off = bin.len();
        bin.extend_from_slice(bytemuck::cast_slice(&sparse_pos_idx));
        while !bin.len().is_multiple_of(4) { bin.push(0); }
        let bv2_off = bin.len();
        bin.extend_from_slice(bytemuck::cast_slice(&sparse_pos_val));
        let bv3_off = bin.len();
        bin.extend_from_slice(bytemuck::cast_slice(&base_idx));
        while !bin.len().is_multiple_of(4) { bin.push(0); }
        let bv4_off = bin.len();
        bin.extend_from_slice(&sparse_idx_idx);
        while !bin.len().is_multiple_of(4) { bin.push(0); }
        let bv5_off = bin.len();
        bin.extend_from_slice(bytemuck::cast_slice(&sparse_idx_val));

        let doc = serde_json::json!({
            "asset": { "version": "2.0" },
            "scene": 0,
            "scenes": [{ "nodes": [0] }],
            "nodes": [{ "name": "SparseWithBase", "mesh": 0 }],
            "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0 }, "indices": 1 }] }],
            "accessors": [
                {
                    "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3",
                    "min": [0.0, 0.0, 0.0], "max": [1.0, 2.0, 0.0],
                    "sparse": {
                        "count": 1,
                        "indices": { "bufferView": 1, "componentType": 5123 },
                        "values": { "bufferView": 2 }
                    }
                },
                {
                    "bufferView": 3, "componentType": 5123, "count": 3, "type": "SCALAR",
                    "sparse": {
                        "count": 1,
                        "indices": { "bufferView": 4, "componentType": 5121 },
                        "values": { "bufferView": 5 }
                    }
                }
            ],
            "bufferViews": [
                { "buffer": 0, "byteOffset": bv0_off, "byteLength": 36 },
                { "buffer": 0, "byteOffset": bv1_off, "byteLength": 2 },
                { "buffer": 0, "byteOffset": bv2_off, "byteLength": 12 },
                { "buffer": 0, "byteOffset": bv3_off, "byteLength": 6 },
                { "buffer": 0, "byteOffset": bv4_off, "byteLength": 1 },
                { "buffer": 0, "byteOffset": bv5_off, "byteLength": 2 }
            ],
            "buffers": [{ "byteLength": bin.len() }]
        });
        let glb = build_glb(&doc, &bin);
        let mut scene = Scene::new_empty("SparseBase");
        gltf_io::import_gltf_bytes(&mut scene, &glb, None).expect("sparse with base");
        let eid = scene.find_entity_by_name("SparseWithBase").unwrap();
        let mesh = &scene.meshes[&scene.entities[&eid].mesh_id.unwrap()].mesh;
        assert_eq!(mesh.indices, vec![0, 1, 2]);
        assert!((mesh.vertices[2].pos() - Vec3::new(0.0, 2.0, 0.0)).length() < 1e-5);
    }

    #[test]
    fn gltf_accessor_sparse_without_base_buffer_view_zero_initializes_and_patches() {
        use bary_math::Vec3;

        // No base bufferView on POSITION! Vertex 0 stays [0,0,0]; vertices 1 and 2 patched via sparse!
        let sparse_idx: [u16; 2] = [1, 2];
        let sparse_val: [[f32; 3]; 2] = [[3.0, 0.0, 0.0], [0.0, 4.0, 0.0]];
        let mut bin = Vec::new();
        let bv0_off = bin.len();
        bin.extend_from_slice(bytemuck::cast_slice(&sparse_idx));
        let bv1_off = bin.len();
        bin.extend_from_slice(bytemuck::cast_slice(&sparse_val));

        let doc = serde_json::json!({
            "asset": { "version": "2.0" },
            "scene": 0,
            "scenes": [{ "nodes": [0] }],
            "nodes": [{ "name": "SparseNoBase", "mesh": 0 }],
            "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0 } }] }],
            "accessors": [{
                "componentType": 5126, "count": 3, "type": "VEC3",
                "min": [0.0, 0.0, 0.0], "max": [3.0, 4.0, 0.0],
                "sparse": {
                    "count": 2,
                    "indices": { "bufferView": 0, "componentType": 5123 },
                    "values": { "bufferView": 1 }
                }
            }],
            "bufferViews": [
                { "buffer": 0, "byteOffset": bv0_off, "byteLength": 4 },
                { "buffer": 0, "byteOffset": bv1_off, "byteLength": 24 }
            ],
            "buffers": [{ "byteLength": bin.len() }]
        });
        let glb = build_glb(&doc, &bin);
        let mut scene = Scene::new_empty("SparseNoBase");
        gltf_io::import_gltf_bytes(&mut scene, &glb, None).expect("sparse without base bufferView");
        let eid = scene.find_entity_by_name("SparseNoBase").unwrap();
        let mesh = &scene.meshes[&scene.entities[&eid].mesh_id.unwrap()].mesh;
        assert_eq!(mesh.vertices[0].pos(), Vec3::ZERO);
        assert_eq!(mesh.vertices[1].pos(), Vec3::new(3.0, 0.0, 0.0));
        assert_eq!(mesh.vertices[2].pos(), Vec3::new(0.0, 4.0, 0.0));
    }

    #[test]
    fn gltf_accessor_sparse_rejects_out_of_bounds_index_and_oversized_count() {
        // Sparse index = 99 while accessor count = 3 -> MUST return Err without panicking!
        let sparse_idx: [u16; 1] = [99];
        let sparse_val: [[f32; 3]; 1] = [[1.0, 2.0, 3.0]];
        let mut bin = Vec::new();
        bin.extend_from_slice(bytemuck::cast_slice(&sparse_idx));
        while !bin.len().is_multiple_of(4) { bin.push(0); }
        let val_off = bin.len();
        bin.extend_from_slice(bytemuck::cast_slice(&sparse_val));

        let doc = serde_json::json!({
            "asset": { "version": "2.0" },
            "scene": 0,
            "scenes": [{ "nodes": [0] }],
            "nodes": [{ "name": "BadSparse", "mesh": 0 }],
            "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0 } }] }],
            "accessors": [{
                "componentType": 5126, "count": 3, "type": "VEC3",
                "sparse": {
                    "count": 1,
                    "indices": { "bufferView": 0, "componentType": 5123 },
                    "values": { "bufferView": 1 }
                }
            }],
            "bufferViews": [
                { "buffer": 0, "byteOffset": 0, "byteLength": 2 },
                { "buffer": 0, "byteOffset": val_off, "byteLength": 12 }
            ],
            "buffers": [{ "byteLength": bin.len() }]
        });
        let glb = build_glb(&doc, &bin);
        let mut scene = Scene::new_empty("BadSparse");
        assert!(gltf_io::import_gltf_bytes(&mut scene, &glb, None).is_err());
    }

    #[test]
    fn gltf_materials_roundtrip_double_sided_alpha_modes_and_khr_extensions() {
        use bary_geo::PrimitiveSpec;
        use bary_math::Transform;
        use bary_scene::{AlphaMode, MaterialId, PbrMaterial};

        let mut scene = Scene::new_empty("MatRoundtrip");
        let m_mask = scene.add_material(PbrMaterial {
            id: MaterialId(0),
            name: "FoliageMask".into(),
            base_color: [0.2, 0.7, 0.3, 0.9],
            metallic: 0.0,
            roughness: 0.65,
            emissive: [0.1, 0.8, 0.2],
            emissive_strength: 6.5,
            ior: 1.33,
            transmission: 0.0,
            alpha_mode: AlphaMode::Mask,
            alpha_cutoff: 0.37,
            double_sided: true,
            ..PbrMaterial::default_clay(MaterialId(0), "")
        });
        let m_glass = scene.add_material(PbrMaterial {
            id: MaterialId(0),
            name: "CrystalBlend".into(),
            base_color: [0.95, 0.98, 1.0, 0.45],
            metallic: 0.0,
            roughness: 0.05,
            emissive: [0.0, 0.0, 0.0],
            emissive_strength: 0.0,
            ior: 1.62,
            transmission: 0.94,
            absorption_color: [0.42, 0.85, 0.78],
            absorption_distance: 0.25,
            dispersion: 0.035,
            alpha_mode: AlphaMode::Blend,
            alpha_cutoff: 0.5,
            double_sided: true,
            ..PbrMaterial::default_clay(MaterialId(0), "")
        });
        let m_opaque = scene.add_material(PbrMaterial {
            id: MaterialId(0),
            name: "MetalOpaque".into(),
            base_color: [0.85, 0.7, 0.3, 1.0],
            metallic: 1.0,
            roughness: 0.2,
            sheen: 0.65,
            sheen_tint: [1.0, 0.75, 0.55],
            sheen_roughness: 0.28,
            alpha_mode: AlphaMode::Opaque,
            double_sided: false,
            ..PbrMaterial::default_clay(MaterialId(0), "")
        });

        scene.create_primitive_entity("Leaf", PrimitiveSpec::Plane { width: 1.0, depth: 1.0, subdivisions_x: 1, subdivisions_z: 1 }, Transform::IDENTITY, Some(m_mask), vec![]);
        scene.create_primitive_entity("Prism", PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] }, Transform::IDENTITY, Some(m_glass), vec![]);
        scene.create_primitive_entity("Ingot", PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] }, Transform::IDENTITY, Some(m_opaque), vec![]);

        let glb = gltf_io::export_glb_bytes(&scene).expect("export glb with KHR extensions");
        let mut restored = Scene::new_empty("MatRestored");
        gltf_io::import_gltf_bytes(&mut restored, &glb, None).expect("import glb with KHR extensions");

        let find_mat = |name: &str| {
            restored
                .materials
                .values()
                .find(|m| m.name == name)
                .expect(name)
        };
        let r_mask = find_mat("FoliageMask");
        assert_eq!(r_mask.alpha_mode, AlphaMode::Mask);
        assert!((r_mask.alpha_cutoff - 0.37).abs() < 1e-4);
        assert!(r_mask.double_sided);
        assert!((r_mask.emissive_strength - 6.5).abs() < 1e-3);
        assert!((r_mask.ior - 1.33).abs() < 1e-3);

        let r_glass = find_mat("CrystalBlend");
        assert_eq!(r_glass.alpha_mode, AlphaMode::Blend);
        assert!(r_glass.double_sided);
        assert!((r_glass.transmission - 0.94).abs() < 1e-3);
        assert!((r_glass.ior - 1.62).abs() < 1e-3);
        assert!((r_glass.absorption_distance - 0.25).abs() < 1e-3);
        assert!((r_glass.absorption_color[0] - 0.42).abs() < 0.02);
        assert!((r_glass.dispersion - 0.035).abs() < 1e-3);

        let r_opaque = find_mat("MetalOpaque");
        assert_eq!(r_opaque.alpha_mode, AlphaMode::Opaque);
        assert!(!r_opaque.double_sided);
        assert!((r_opaque.sheen - 0.65).abs() < 0.05);
        assert!((r_opaque.sheen_roughness - 0.28).abs() < 1e-3);
    }

    #[test]
    fn gltf_camera_perspective_and_aim_roundtrip() {
        use bary_geo::PrimitiveSpec;
        use bary_math::{Transform, Vec3};

        let mut scene = Scene::new_empty("GlbCamParity");
        scene.create_primitive_entity("Anchor", PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] }, Transform::IDENTITY, None, vec![]);
        let cam = scene.active_camera_mut();
        cam.name = "CinemaHeroCam".into();
        cam.position = Vec3::new(3.5, 2.2, 5.8);
        cam.target = Vec3::new(-0.2, 0.4, 0.0);
        cam.fov_y_deg = 34.5;
        cam.near = 0.04;
        cam.far = 320.0;
        let orig_fwd = (cam.target - cam.position).normalize();

        let glb = gltf_io::export_glb_bytes(&scene).expect("export glb with camera");
        let mut restored = Scene::new_empty("GlbCamRestored");
        gltf_io::import_gltf_bytes(&mut restored, &glb, None).expect("import glb with camera");

        let rc = restored.active_camera();
        let rest_fwd = (rc.target - rc.position).normalize();
        assert_eq!(rc.name, "CinemaHeroCam");
        assert!((rc.position - Vec3::new(3.5, 2.2, 5.8)).length() < 1e-3);
        assert!(rest_fwd.dot(orig_fwd) > 0.999, "camera forward drifted: {:?} vs {:?}", rest_fwd, orig_fwd);
        assert!((rc.fov_y_deg - 34.5).abs() < 0.1);
        assert!((rc.near - 0.04).abs() < 1e-3 && (rc.far - 320.0).abs() < 0.2);
    }

    #[test]
    fn gltf_adversarial_45_plus_malformed_glb_and_json_mutations_never_panic() {
        let valid_glb = gltf_io::export_glb_bytes(&Scene::new_studio_default()).unwrap();
        let mut corpus: Vec<(&str, Vec<u8>)> = vec![
            ("empty", vec![]),
            ("1_byte", vec![0x67]),
            ("11_bytes", valid_glb[..11].to_vec()),
            ("12_bytes_hdr_only", valid_glb[..12].to_vec()),
            ("19_bytes_trunc_chunk_hdr", valid_glb[..19].to_vec()),
            ("bad_magic", b"NOT_A_GLB_FILE_AT_ALL_0123456789".to_vec()),
            ("wrong_version_1", {
                let mut b = valid_glb.clone();
                b[4..8].copy_from_slice(&1u32.to_le_bytes());
                b
            }),
            ("wrong_version_99", {
                let mut b = valid_glb.clone();
                b[4..8].copy_from_slice(&99u32.to_le_bytes());
                b
            }),
            ("declared_len_u32_max", {
                let mut b = valid_glb.clone();
                b[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
                b
            }),
            ("declared_len_zero", {
                let mut b = valid_glb.clone();
                b[8..12].copy_from_slice(&0u32.to_le_bytes());
                b
            }),
            ("json_chunk_len_u32_max", {
                let mut b = valid_glb.clone();
                b[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
                b
            }),
            ("bad_first_chunk_type", {
                let mut b = valid_glb.clone();
                b[16..20].copy_from_slice(&0xDEAD_BEEFu32.to_le_bytes());
                b
            }),
            ("invalid_utf8_in_json", {
                let mut b = valid_glb.clone();
                b[20] = 0xFF;
                b[21] = 0xFE;
                b
            }),
            ("trunc_mid_json", valid_glb[..40].to_vec()),
            ("trunc_mid_bin", valid_glb[..valid_glb.len() - 17].to_vec()),
            ("trunc_half", valid_glb[..valid_glb.len() / 2].to_vec()),
            ("json_not_object_array", b"[1, 2, 3]".to_vec()),
            ("json_null", b"null".to_vec()),
            ("json_empty_object", b"{}".to_vec()),
            ("json_huge_accessor_count", serde_json::to_vec(&serde_json::json!({
                "asset": { "version": "2.0" },
                "accessors": [{ "componentType": 5126, "count": 999_999_999u64, "type": "VEC3" }]
            })).unwrap()),
            ("json_huge_buffer_length", serde_json::to_vec(&serde_json::json!({
                "asset": { "version": "2.0" },
                "buffers": [{ "byteLength": 2_000_000_000u64 }]
            })).unwrap()),
            ("json_sparse_count_gt_count", serde_json::to_vec(&serde_json::json!({
                "asset": { "version": "2.0" },
                "accessors": [{
                    "componentType": 5126, "count": 2, "type": "VEC3",
                    "sparse": { "count": 10, "indices": { "bufferView": 0, "componentType": 5123 }, "values": { "bufferView": 0 } }
                }]
            })).unwrap()),
            ("json_oob_buffer_view", build_glb(&serde_json::json!({
                "asset": { "version": "2.0" },
                "scene": 0, "scenes": [{ "nodes": [0] }],
                "nodes": [{ "mesh": 0 }],
                "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0 } }] }],
                "accessors": [{ "bufferView": 0, "componentType": 5126, "count": 10, "type": "VEC3" }],
                "bufferViews": [{ "buffer": 0, "byteOffset": 0, "byteLength": 99999 }],
                "buffers": [{ "byteLength": 16 }]
            }), &[0u8; 16])),
            ("json_huge_byte_offset_overflow", build_glb(&serde_json::json!({
                "asset": { "version": "2.0" },
                "scene": 0, "scenes": [{ "nodes": [0] }],
                "nodes": [{ "mesh": 0 }],
                "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0 } }] }],
                "accessors": [{ "bufferView": 0, "byteOffset": 4_000_000_000u64, "componentType": 5126, "count": 3, "type": "VEC3" }],
                "bufferViews": [{ "buffer": 0, "byteOffset": 0, "byteLength": 36 }],
                "buffers": [{ "byteLength": 36 }]
            }), &[0u8; 36])),
            ("json_stride_smaller_than_elem", build_glb(&serde_json::json!({
                "asset": { "version": "2.0" },
                "scene": 0, "scenes": [{ "nodes": [0] }],
                "nodes": [{ "mesh": 0 }],
                "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0 } }] }],
                "accessors": [{ "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3" }],
                "bufferViews": [{ "buffer": 0, "byteOffset": 0, "byteLength": 36, "byteStride": 4 }],
                "buffers": [{ "byteLength": 36 }]
            }), &[0u8; 36])),
            ("json_external_path_traversal", serde_json::to_vec(&serde_json::json!({
                "asset": { "version": "2.0" },
                "buffers": [{ "uri": "../../../etc/passwd", "byteLength": 16 }]
            })).unwrap()),
            ("json_corrupt_base64_uri", serde_json::to_vec(&serde_json::json!({
                "asset": { "version": "2.0" },
                "buffers": [{ "uri": "data:application/octet-stream;base64,!!!NOT_BASE64!!!", "byteLength": 16 }]
            })).unwrap()),
            ("json_corrupt_png_image", build_glb(&serde_json::json!({
                "asset": { "version": "2.0" },
                "images": [{ "mimeType": "image/png", "bufferView": 0 }],
                "bufferViews": [{ "buffer": 0, "byteOffset": 0, "byteLength": 16 }],
                "buffers": [{ "byteLength": 16 }]
            }), &[0x89, b'P', b'N', b'G', 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11])),
            ("json_cyclic_nodes", build_glb(&serde_json::json!({
                "asset": { "version": "2.0" },
                "scene": 0, "scenes": [{ "nodes": [0] }],
                "nodes": [{ "children": [1] }, { "children": [0] }]
            }), &[])),
            ("json_missing_bin_chunk", build_glb(&serde_json::json!({
                "asset": { "version": "2.0" },
                "buffers": [{ "byteLength": 16 }]
            }), &[])),
        ];

        // Add 18 systematic byte-flip / truncation mutations across the valid GLB container
        for step in 0..18usize {
            let mut mutated = valid_glb.clone();
            let idx = (step * 37) % mutated.len();
            mutated[idx] ^= 0xFF;
            if step % 3 == 0 {
                mutated.truncate(idx.max(1));
            }
            corpus.push(("byte_mutation", mutated));
        }

        assert!(corpus.len() >= 45, "corpus size={}", corpus.len());
        for (label, payload) in &corpus {
            let mut scene = Scene::new_empty("FuzzTarget");
            // Must NEVER panic; either Ok or clean Err
            let _ = gltf_io::import_gltf_bytes(&mut scene, payload, None);
            let _ = label;
        }
    }

    #[test]
    fn usd_concave_l_shape_ngon_ear_clipping_exact_area_and_empty_notch() {
        use bary_math::Vec3;
        // 6-vertex concave L-shape in XY plane:
        // (0,0)-(2,0)-(2,1)-(1,1)-(1,2)-(0,2), area = 2*2 - 1*1 = 3.0
        // Concave notch sits at [1..2] x [1..2]; center of notch is (1.5, 1.5, 0)
        let usda = r#"#usda 1.0
def Xform "World" {
    def Mesh "ConcaveL" {
        int[] faceVertexCounts = [6]
        int[] faceVertexIndices = [0, 1, 2, 3, 4, 5]
        point3f[] points = [(0, 0, 0), (2, 0, 0), (2, 1, 0), (1, 1, 0), (1, 2, 0), (0, 2, 0)]
    }
}
"#;
        let mut scene = Scene::new_empty("UsdL");
        usd::import_usda_str(&mut scene, usda).expect("import concave L");
        let eid = scene.find_entity_by_name("ConcaveL").unwrap();
        let mesh = &scene.meshes[&scene.entities[&eid].mesh_id.unwrap()].mesh;
        assert_eq!(mesh.triangle_count(), 4);

        let mut total_area = 0.0f32;
        let notch_pt = Vec3::new(1.5, 1.5, 0.0);
        for tri in mesh.indices.chunks_exact(3) {
            let a = mesh.vertices[tri[0] as usize].pos();
            let b = mesh.vertices[tri[1] as usize].pos();
            let c = mesh.vertices[tri[2] as usize].pos();
            let cross = (b - a).cross(c - a);
            assert!(cross.z > 0.0, "every triangle must face +Z (CCW), got {cross:?}");
            total_area += 0.5 * cross.length();

            // Verify notch point (1.5, 1.5) is NOT inside any emitted triangle
            let c1 = (b - a).cross(notch_pt - a).z;
            let c2 = (c - b).cross(notch_pt - b).z;
            let c3 = (a - c).cross(notch_pt - c).z;
            let inside = c1 > 1e-4 && c2 > 1e-4 && c3 > 1e-4;
            assert!(!inside, "triangle ({a:?}, {b:?}, {c:?}) leaked into concave notch!");
        }
        assert!((total_area - 3.0).abs() < 1e-4, "exact L area=3.0, got {total_area}");
    }

    #[test]
    fn usd_concave_c_shape_and_arrowhead_ngons_preserve_outward_normals() {
        // 4-vertex concave arrowhead (dart) where vertex 0 is the reflex tip!
        // Naive fan from vertex 0 completely fails or creates negative area; ear-clipping handles it cleanly!
        let usda = r#"#usda 1.0
def Xform "World" {
    def Mesh "Dart" {
        int[] faceVertexCounts = [4]
        int[] faceVertexIndices = [0, 1, 2, 3]
        point3f[] points = [(0, 1, 0), (-1, 0, 0), (0, 3, 0), (1, 0, 0)]
    }
    def Mesh "ConcaveC" {
        int[] faceVertexCounts = [8]
        int[] faceVertexIndices = [0, 1, 2, 3, 4, 5, 6, 7]
        point3f[] points = [
            (0, 0, 0), (3, 0, 0), (3, 1, 0), (1, 1, 0),
            (1, 2, 0), (3, 2, 0), (3, 3, 0), (0, 3, 0)
        ]
    }
}
"#;
        let mut scene = Scene::new_empty("UsdConcave");
        usd::import_usda_str(&mut scene, usda).expect("import dart & C");

        // Dart area: big triangle (base 2, height 3 => 3.0) minus notch (base 2, height 1 => 1.0) = 2.0
        let dart = &scene.meshes[&scene.entities[&scene.find_entity_by_name("Dart").unwrap()].mesh_id.unwrap()].mesh;
        assert_eq!(dart.triangle_count(), 2);
        let dart_area: f32 = dart.indices.chunks_exact(3).map(|t| {
            let a = dart.vertices[t[0] as usize].pos();
            let b = dart.vertices[t[1] as usize].pos();
            let c = dart.vertices[t[2] as usize].pos();
            let cr = (b - a).cross(c - a);
            // Notice dart winding (-1,0)->(0,3)->(1,0) is clockwise in +Z (normal -Z)
            assert!(cr.z < 0.0, "consistent dart winding: {cr:?}");
            0.5 * cr.length()
        }).sum();
        assert!((dart_area - 2.0).abs() < 1e-4, "dart area={dart_area}");

        // C-shape area: 3*3 - 2*1 = 7.0
        let cshape = &scene.meshes[&scene.entities[&scene.find_entity_by_name("ConcaveC").unwrap()].mesh_id.unwrap()].mesh;
        assert_eq!(cshape.triangle_count(), 6);
        let c_area: f32 = cshape.indices.chunks_exact(3).map(|t| {
            let a = cshape.vertices[t[0] as usize].pos();
            let b = cshape.vertices[t[1] as usize].pos();
            let c = cshape.vertices[t[2] as usize].pos();
            let cr = (b - a).cross(c - a);
            assert!(cr.z > 0.0, "C-shape triangle must face +Z: {cr:?}");
            0.5 * cr.length()
        }).sum();
        assert!((c_area - 7.0).abs() < 1e-4, "C-shape area={c_area}");
    }

    #[test]
    fn usd_utf8_cjk_identifier_sanitization_never_collides_and_roundtrips() {
        use bary_geo::PrimitiveSpec;
        use bary_math::Transform;

        let id_cup = usd::sanitize_usd_ident("茶杯");
        let id_vase = usd::sanitize_usd_ident("花瓶");
        let id_digit = usd::sanitize_usd_ident("123 Box!");
        let id_empty = usd::sanitize_usd_ident("");
        assert_ne!(id_cup, id_vase, "distinct CJK names must never collide!");
        for id in [&id_cup, &id_vase, &id_digit, &id_empty] {
            let bytes = id.as_bytes();
            assert!(!bytes.is_empty());
            assert!(bytes[0].is_ascii_alphabetic() || bytes[0] == b'_', "invalid USD start char in {id}");
            assert!(bytes.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'_'), "invalid USD char in {id}");
        }

        let mut scene = Scene::new_empty("CjkUsd");
        scene.create_primitive_entity("茶杯", PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] }, Transform::IDENTITY, None, vec![]);
        scene.create_primitive_entity("花瓶", PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] }, Transform::IDENTITY, None, vec![]);
        let usda = usd::export_usda_string(&scene);

        let mut restored = Scene::new_empty("CjkRestored");
        let ids = usd::import_usda_str(&mut restored, &usda).expect("roundtrip CJK usda");
        assert_eq!(ids.len(), 2);
        assert_eq!(restored.total_triangles(), 24);
    }

    #[test]
    fn usd_materials_emissive_and_opacity_roundtrip_parity() {
        use bary_geo::PrimitiveSpec;
        use bary_math::Transform;
        use bary_scene::{MaterialId, PbrMaterial};

        let mut scene = Scene::new_empty("UsdMatParity");
        let mat_id = scene.add_material(PbrMaterial {
            id: MaterialId(0),
            name: "GlowGlass".into(),
            base_color: [0.3, 0.6, 0.9, 1.0],
            metallic: 0.25,
            roughness: 0.15,
            emissive: [1.0, 0.5, 0.0],
            emissive_strength: 4.0,
            ior: 1.52,
            transmission: 0.8,
            ..PbrMaterial::default_clay(MaterialId(0), "")
        });
        scene.create_primitive_entity("Orb", PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] }, Transform::IDENTITY, Some(mat_id), vec![]);

        let text = usd::export_usda_string(&scene);
        let mut restored = Scene::new_empty("UsdMatRestored");
        usd::import_usda_str(&mut restored, &text).expect("import usda");
        let m = restored
            .materials
            .values()
            .find(|m| m.name.contains("GlowGlass"))
            .expect("GlowGlass material imported");
        assert!((m.metallic - 0.25).abs() < 1e-3);
        assert!((m.roughness - 0.15).abs() < 1e-3);
        assert!((m.ior - 1.52).abs() < 1e-3);
        assert!((m.transmission - 0.8).abs() < 0.02);
        assert!((m.emissive_strength - 4.0).abs() < 0.05);
    }

    #[test]
    fn usd_full_roundtrip_clearcoat_alpha_mask_usdlux_lights_and_camera() {
        use bary_geo::PrimitiveSpec;
        use bary_math::{Transform, Vec3};
        use bary_scene::{AlphaMode, Light, LightKind, MaterialId, PbrMaterial};

        let mut scene = Scene::new_empty("UsdCinemaParity");
        let coat_mat = scene.add_material(PbrMaterial {
            id: MaterialId(0),
            name: "CarClearcoat".into(),
            base_color: [0.85, 0.12, 0.10, 1.0],
            metallic: 0.4,
            roughness: 0.22,
            clearcoat: 0.92,
            clearcoat_roughness: 0.06,
            double_sided: true,
            ..PbrMaterial::default_clay(MaterialId(0), "")
        });
        let leaf_mat = scene.add_material(PbrMaterial {
            id: MaterialId(0),
            name: "LeafCutout".into(),
            base_color: [0.2, 0.65, 0.18, 0.9],
            alpha_mode: AlphaMode::Mask,
            alpha_cutoff: 0.42,
            ..PbrMaterial::default_clay(MaterialId(0), "")
        });
        scene.create_primitive_entity("Hood", PrimitiveSpec::Cube { size: [1.0, 0.2, 1.0] }, Transform::IDENTITY, Some(coat_mat), vec![]);
        scene.create_primitive_entity("Leaf", PrimitiveSpec::Plane { width: 1.0, depth: 1.0, subdivisions_x: 1, subdivisions_z: 1 }, Transform::IDENTITY, Some(leaf_mat), vec![]);

        let aim_dir = Vec3::new(0.4, -0.8, -0.45).normalize();
        let lid1 = scene.alloc_light_id();
        let mut spot_l = Light::point(lid1, "KeySpot", Vec3::new(2.0, 5.0, 3.0), [1.0, 0.92, 0.85], 120.0, 25.0);
        spot_l.kind = LightKind::Spot;
        spot_l.direction = aim_dir;
        spot_l.inner_cone_deg = 18.0;
        spot_l.outer_cone_deg = 36.0;
        spot_l.size = [0.15, 0.15];
        scene.lights.insert(lid1, spot_l);

        let lid2 = scene.alloc_light_id();
        let rect_l = Light::rect_area(
            lid2,
            "SoftboxRect",
            Vec3::new(-3.0, 4.0, 1.0),
            Vec3::new(0.6, -0.7, -0.3).normalize(),
            [2.4, 1.2],
            [0.9, 0.95, 1.0],
            45.0,
            false,
        );
        scene.lights.insert(lid2, rect_l);

        let lid3 = scene.alloc_light_id();
        let mut off_l = Light::point(lid3, "DisabledFill", Vec3::ZERO, [1.0, 1.0, 1.0], 10.0, 10.0);
        off_l.enabled = false;
        scene.lights.insert(lid3, off_l);

        let cam = scene.active_camera_mut();
        cam.name = "HeroCam".into();
        cam.position = Vec3::new(4.0, 2.5, 6.0);
        cam.target = Vec3::new(0.0, 0.5, 0.0);
        cam.fov_y_deg = 32.0;
        cam.near = 0.05;
        cam.far = 250.0;

        let usda = usd::export_usda_string(&scene);
        assert!(usda.contains("ShapingAPI"));
        assert!(usda.contains("def Camera \"HeroCam\""));
        assert!(!usda.contains("DisabledFill"));

        let mut restored = Scene::new_empty("UsdCinemaRestored");
        usd::import_usda_str(&mut restored, &usda).expect("import full usda");

        let rc = restored.materials.values().find(|m| m.name.contains("CarClearcoat")).unwrap();
        assert!((rc.clearcoat - 0.92).abs() < 1e-3);
        assert!((rc.clearcoat_roughness - 0.06).abs() < 1e-3);
        assert!(rc.double_sided);

        let rl = restored.materials.values().find(|m| m.name.contains("LeafCutout")).unwrap();
        assert_eq!(rl.alpha_mode, AlphaMode::Mask);
        assert!((rl.alpha_cutoff - 0.42).abs() < 1e-3);

        let spot = restored.lights.values().find(|l| l.name.contains("KeySpot")).expect("spot light");
        assert_eq!(spot.kind, LightKind::Spot);
        assert!(spot.direction.dot(aim_dir) > 0.999, "spot direction drifted: {:?} vs {:?}", spot.direction, aim_dir);
        assert!((spot.outer_cone_deg - 36.0).abs() < 0.2);
        assert!((spot.inner_cone_deg - 18.0).abs() < 0.3);

        let rect = restored.lights.values().find(|l| l.name.contains("SoftboxRect")).expect("rect light");
        assert_eq!(rect.kind, LightKind::RectArea);
        assert!((rect.size[0] - 2.4).abs() < 1e-2 && (rect.size[1] - 1.2).abs() < 1e-2);
        assert_eq!(restored.lights.len(), 2, "disabled light must not be exported");

        let rcam = restored.active_camera();
        let orig_fwd = (Vec3::new(0.0, 0.5, 0.0) - Vec3::new(4.0, 2.5, 6.0)).normalize();
        let rest_fwd = (rcam.target - rcam.position).normalize();
        assert!((rcam.position - Vec3::new(4.0, 2.5, 6.0)).length() < 1e-3);
        assert!(rest_fwd.dot(orig_fwd) > 0.999);
        assert!((rcam.fov_y_deg - 32.0).abs() < 0.2);
        assert!((rcam.near - 0.05).abs() < 1e-3 && (rcam.far - 250.0).abs() < 0.2);
    }

    #[test]
    fn usd_malformed_negative_counts_oob_nan_and_non_manifold_never_panic() {
        let cases = [
            "",
            "#usda 1.0\ndef Mesh \"Unclosed",
            "def Mesh \"NoBrace\" (",
            "def Mesh \"NegCounts\" { int[] faceVertexCounts = [-1, -999, 0, 2, 99999] int[] faceVertexIndices = [0, 1, 2] point3f[] points = [(0,0,0), (1,0,0), (0,1,0)] }",
            "def Mesh \"OobIndices\" { int[] faceVertexCounts = [3, 3] int[] faceVertexIndices = [-5, 1, 2, 0, 999, 1] point3f[] points = [(0,0,0), (1,0,0), (0,1,0)] }",
            "def Mesh \"NanPoints\" { int[] faceVertexCounts = [3] int[] faceVertexIndices = [0, 1, 2] point3f[] points = [(NaN, inf, -inf), (1, 0, 0), (0, 1, 0)] }",
            "def Mesh \"NonManifoldFin\" { int[] faceVertexCounts = [3, 3, 3] int[] faceVertexIndices = [0, 1, 2, 0, 1, 3, 0, 1, 4] point3f[] points = [(0,0,0),(1,0,0),(0,1,0),(0,0,1),(0,0,-1)] }",
            "def Material \"BrokenMat\" { color3f inputs:diffuseColor = (NaN, inf, bad) float inputs:roughness = NaN }",
        ];
        for text in cases {
            let mut scene = Scene::new_empty("BadUsd");
            let res = usd::import_usda_str(&mut scene, text);
            assert!(res.is_ok(), "malformed usda must degrade gracefully without error/panic");
        }
    }

    #[test]
    fn obj_negative_relative_indices_and_mixed_slash_forms() {
        let obj_text = r#"
# Negative relative indices + mixed v / v//vn / v/vt/vn
v 0 0 0
v 1 0 0
v 1 1 0
v 0 1 0
vt 0 0
vt 1 0
vt 1 1
vt 0 1
vn 0 0 1
o NegQuad
f -4/-4/-1 -3/-3/-1 -2/-2/-1 -1/-1/-1
o NegDoubleSlash
f -4//-1 -3//-1 -2//-1
o NegBare
f -4 -2 -1
"#;
        let mut scene = Scene::new_empty("ObjNeg");
        let ids = obj::import_obj_str(&mut scene, obj_text, "Fallback").expect("import neg obj");
        assert_eq!(ids.len(), 3);
        assert_eq!(scene.total_triangles(), 2 + 1 + 1);
    }

    #[test]
    fn obj_missing_normals_recomputes_real_geometry_normals_not_hardcoded_y() {
        // Vertical quad facing +X (x = 0, spans y & z) with NO `vn` lines!
        let obj_text = r#"
v 0 0 0
v 0 0 1
v 0 1 1
v 0 1 0
f 1 2 3 4
"#;
        let mut scene = Scene::new_empty("ObjNoNormals");
        let ids = obj::import_obj_str(&mut scene, obj_text, "VerticalWall").expect("import obj");
        assert_eq!(ids.len(), 1);
        let mesh = &scene.meshes[&scene.entities[&ids[0]].mesh_id.unwrap()].mesh;
        // Normal of (0,0,0)->(0,0,1)->(0,1,1) is (0,0,1) x (0,1,1) = (-1, 0, 0), NOT hardcoded +Y!
        for v in &mesh.vertices {
            let n = v.norm();
            assert!(n.x.abs() > 0.95 && n.y.abs() < 0.05, "expected ±X normal, got {n:?}");
        }
    }

    #[test]
    fn obj_concave_ngon_ear_clipping_and_missing_uvs() {
        let obj_text = r#"
v 0 0 0
v 2 0 0
v 2 1 0
v 1 1 0
v 1 2 0
v 0 2 0
f 1 2 3 4 5 6
"#;
        let mut scene = Scene::new_empty("ObjConcave");
        let ids = obj::import_obj_str(&mut scene, obj_text, "ConcaveL").expect("import concave obj");
        let mesh = &scene.meshes[&scene.entities[&ids[0]].mesh_id.unwrap()].mesh;
        assert_eq!(mesh.triangle_count(), 4);
        let area: f32 = mesh.indices.chunks_exact(3).map(|t| {
            let a = mesh.vertices[t[0] as usize].pos();
            let b = mesh.vertices[t[1] as usize].pos();
            let c = mesh.vertices[t[2] as usize].pos();
            let cr = (b - a).cross(c - a);
            assert!(cr.z > 0.0);
            0.5 * cr.length()
        }).sum();
        assert!((area - 3.0).abs() < 1e-4, "area={area}");
    }

    #[test]
    fn obj_adversarial_malformed_lines_min_i64_and_nan_never_panic() {
        let obj_text = r#"
v NaN inf -inf
v 1.0
v abc def ghi
vn 0 0 0
vt NaN NaN
f
f / // ///
f 0 0 0
f -9223372036854775808 9223372036854775807 -999999
f 1/999/999 2/-999/-999 3/0/0
f 1 2
o ValidAfterTrash
v 0 0 0
v 1 0 0
v 0 1 0
f -3 -2 -1
"#;
        let mut scene = Scene::new_empty("ObjAdversarial");
        let ids = obj::import_obj_str(&mut scene, obj_text, "BadObj").expect("must not panic");
        assert!(!ids.is_empty());
        for asset in scene.meshes.values() {
            assert_eq!(asset.mesh.topology_diagnostics().non_finite_vertices, 0);
        }
    }

    #[test]
    fn bary_ir_v1_determinism_across_repeated_exports_and_signed_zero() {
        let mut scene = Scene::new_studio_default();
        // Inject -0.0 coordinates into an entity transform to verify canonical normalization
        if let Some(ent) = scene.entities.values_mut().next() {
            ent.transform.translation = bary_math::Vec3::new(-0.0, 0.0, -0.0);
        }
        let json_a = export_bary_ir_json(&scene).expect("export a");
        let json_b = export_bary_ir_json(&scene).expect("export b");
        assert_eq!(json_a, json_b, "repeated BarySceneIR v1 exports must be byte-identical");
        assert!(!json_a.contains("-0.0"), "signed zero must be normalized to 0.0");
    }

    #[test]
    fn industrial_pedestal_scene_exports_ir_glb_and_web_html_under_40kb() {
        use bary_geo::PrimitiveSpec;
        use bary_math::{Transform, Vec3};

        let mut scene = Scene::new_empty("IndustrialPedestal");
        let mut mat = bary_scene::PbrMaterial::default_clay(
            bary_scene::MaterialId(0),
            "BrushedTitanium",
        );
        mat.base_color = [0.72, 0.75, 0.80, 1.0];
        mat.metallic = 0.88;
        mat.roughness = 0.26;
        let mat_id = scene.add_material(mat);
        scene.create_primitive_entity(
            "PedestalPlinth",
            PrimitiveSpec::Cylinder { radius: 1.1, height: 0.35, segments: 24 },
            Transform::from_translation(Vec3::new(0.0, 0.175, 0.0)),
            Some(mat_id),
            vec!["pedestal".into()],
        );
        scene.create_primitive_entity(
            "RobotColumn",
            PrimitiveSpec::Cylinder { radius: 0.32, height: 1.4, segments: 24 },
            Transform::from_translation(Vec3::new(0.0, 1.05, 0.0)),
            Some(mat_id),
            vec!["robotics".into()],
        );

        // 1. Canonical bary.scene.v1 JSON
        let ir_json = export_bary_ir_json(&scene).expect("export ir");
        let ir: BarySceneIR = serde_json::from_str(&ir_json).expect("parse BarySceneIR");
        assert_eq!(ir.schema, BARY_SCENE_IR_SCHEMA);
        assert_eq!(ir.nodes.len(), 2);
        let ir_scene = import_bary_ir_json(&ir_json).expect("reimport scene from IR");
        assert_eq!(ir_scene.entities.len(), 2);

        // 2. Binary GLB export & re-import roundtrip
        let glb_path = std::env::temp_dir().join("bary_studio_v1_pedestal_test.glb");
        export_asset(&scene, &glb_path).expect("export glb");
        let glb_bytes = std::fs::read(&glb_path).expect("read glb");
        assert_eq!(&glb_bytes[0..4], b"glTF");
        let mut reimported = Scene::new_empty("Reimport");
        let imported_ids = import_asset(&mut reimported, &glb_path).expect("import glb");
        assert_eq!(imported_ids.len(), 2);
        let _ = std::fs::remove_file(&glb_path);

        // 3. Single-file interactive Bary Web HTML (< 40 KB)
        let html = export_scene_to_bary_web_html(&scene, "Industrial Pedestal").expect("export html");
        assert!(html.len() < 40_960, "expected < 40 KB HTML, got {} bytes", html.len());
        assert!(html.contains("<!DOCTYPE html>"));
        assert!(html.contains("bary.scene.v1"));
    }

    fn encode_rgba_png(w: u32, h: u32, pixels: &[u8]) -> Vec<u8> {
        let img = image::RgbaImage::from_raw(w, h, pixels.to_vec()).expect("valid rgba dims");
        let mut out = Vec::new();
        let mut cur = std::io::Cursor::new(&mut out);
        img.write_to(&mut cur, image::ImageFormat::Png).expect("encode png");
        out
    }

    #[test]
    fn gltf_real_4_pbr_png_textures_mask_double_sided_emissive_hierarchy_neg_scale_lossless_roundtrip() {
        use bary_geo::PrimitiveSpec;
        use bary_math::Vec3;
        use bary_scene::AlphaMode;

        // 1. Author 4 real distinct PNG 2D textures with non-trivial pixel patterns & dimensions
        let albedo_px: Vec<u8> = (0..(4 * 4usize))
            .flat_map(|i| {
                [
                    ((i * 17 + 40) % 255) as u8,
                    ((i * 29 + 10) % 255) as u8,
                    180,
                    if i.is_multiple_of(2) { 255 } else { 64 },
                ]
            })
            .collect();
        let normal_px: Vec<u8> = (0..(4 * 2))
            .flat_map(|i| [(110 + i * 5) as u8, (128 - i * 3) as u8, 250, 255])
            .collect();
        let mr_px: Vec<u8> = (0..(2 * 4))
            .flat_map(|i| [0, (60 + i * 20) as u8, (180 - i * 15) as u8, 255])
            .collect();
        let emissive_px: Vec<u8> = (0..(3 * 3))
            .flat_map(|i| [(200 + i * 5) as u8, (90 + i * 10) as u8, 30, 255])
            .collect();

        let png_albedo = encode_rgba_png(4, 4, &albedo_px);
        let png_normal = encode_rgba_png(4, 2, &normal_px);
        let png_mr = encode_rgba_png(2, 4, &mr_px);
        let png_emissive = encode_rgba_png(3, 3, &emissive_px);

        // 2. Pack unit cube geometry (positions, normals, UVs, indices) + 4 PNGs into binary buffer
        let cube = PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] }.build();
        let mut bin = Vec::new();
        let align4 = |b: &mut Vec<u8>| {
            while !b.len().is_multiple_of(4) {
                b.push(0);
            }
        };

        let pos_off = bin.len();
        for v in &cube.vertices {
            bin.extend_from_slice(bytemuck::bytes_of(&v.position));
        }
        align4(&mut bin);
        let norm_off = bin.len();
        for v in &cube.vertices {
            bin.extend_from_slice(bytemuck::bytes_of(&v.normal));
        }
        align4(&mut bin);
        let uv_off = bin.len();
        for v in &cube.vertices {
            bin.extend_from_slice(bytemuck::bytes_of(&v.uv));
        }
        align4(&mut bin);
        let idx_off = bin.len();
        bin.extend_from_slice(bytemuck::cast_slice(&cube.indices));

        align4(&mut bin);
        let img0_off = bin.len();
        bin.extend_from_slice(&png_albedo);
        align4(&mut bin);
        let img1_off = bin.len();
        bin.extend_from_slice(&png_normal);
        align4(&mut bin);
        let img2_off = bin.len();
        bin.extend_from_slice(&png_mr);
        align4(&mut bin);
        let img3_off = bin.len();
        bin.extend_from_slice(&png_emissive);

        let doc = serde_json::json!({
            "asset": { "version": "2.0" },
            "extensionsUsed": [
                "KHR_materials_emissive_strength",
                "KHR_materials_clearcoat",
                "KHR_materials_transmission",
                "KHR_materials_ior"
            ],
            "scene": 0,
            "scenes": [{ "nodes": [0] }],
            "nodes": [
                {
                    "name": "MirroredParent",
                    "translation": [1.0, 2.0, 0.0],
                    "scale": [-1.0, 1.0, 1.0],
                    "children": [1]
                },
                {
                    "name": "HeroPbrCube",
                    "mesh": 0,
                    "translation": [2.5, 0.0, -1.0]
                }
            ],
            "meshes": [{
                "name": "HeroMesh",
                "primitives": [{
                    "attributes": { "POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2 },
                    "indices": 3,
                    "material": 0
                }]
            }],
            "materials": [{
                "name": "Hero4MapMat",
                "pbrMetallicRoughness": {
                    "baseColorFactor": [0.92, 0.88, 0.80, 0.95],
                    "baseColorTexture": { "index": 0 },
                    "metallicFactor": 0.78,
                    "roughnessFactor": 0.31,
                    "metallicRoughnessTexture": { "index": 2 }
                },
                "normalTexture": { "index": 1 },
                "emissiveFactor": [1.0, 0.5, 0.2],
                "emissiveTexture": { "index": 3 },
                "alphaMode": "MASK",
                "alphaCutoff": 0.42,
                "doubleSided": true,
                "extensions": {
                    "KHR_materials_emissive_strength": { "emissiveStrength": 4.75 },
                    "KHR_materials_clearcoat": { "clearcoatFactor": 0.72, "clearcoatRoughnessFactor": 0.18 },
                    "KHR_materials_transmission": { "transmissionFactor": 0.35 },
                    "KHR_materials_ior": { "ior": 1.56 }
                }
            }],
            "textures": [
                { "source": 0 },
                { "source": 1 },
                { "source": 2 },
                { "source": 3 }
            ],
            "images": [
                { "name": "BaseColorMap", "mimeType": "image/png", "bufferView": 4 },
                { "name": "NormalMap", "mimeType": "image/png", "bufferView": 5 },
                { "name": "MetallicRoughnessMap", "mimeType": "image/png", "bufferView": 6 },
                { "name": "EmissiveMap", "mimeType": "image/png", "bufferView": 7 }
            ],
            "accessors": [
                { "bufferView": 0, "componentType": 5126, "count": cube.vertices.len(), "type": "VEC3", "min": [-0.5,-0.5,-0.5], "max": [0.5,0.5,0.5] },
                { "bufferView": 1, "componentType": 5126, "count": cube.vertices.len(), "type": "VEC3" },
                { "bufferView": 2, "componentType": 5126, "count": cube.vertices.len(), "type": "VEC2" },
                { "bufferView": 3, "componentType": 5125, "count": cube.indices.len(), "type": "SCALAR" }
            ],
            "bufferViews": [
                { "buffer": 0, "byteOffset": pos_off, "byteLength": cube.vertices.len() * 12 },
                { "buffer": 0, "byteOffset": norm_off, "byteLength": cube.vertices.len() * 12 },
                { "buffer": 0, "byteOffset": uv_off, "byteLength": cube.vertices.len() * 8 },
                { "buffer": 0, "byteOffset": idx_off, "byteLength": cube.indices.len() * 4 },
                { "buffer": 0, "byteOffset": img0_off, "byteLength": png_albedo.len() },
                { "buffer": 0, "byteOffset": img1_off, "byteLength": png_normal.len() },
                { "buffer": 0, "byteOffset": img2_off, "byteLength": png_mr.len() },
                { "buffer": 0, "byteOffset": img3_off, "byteLength": png_emissive.len() }
            ],
            "buffers": [{ "byteLength": bin.len() }]
        });
        let orig_glb = build_glb(&doc, &bin);

        let verify_scene = |scene: &Scene, stage: &str| {
            let parent_id = scene
                .find_entity_by_name("MirroredParent")
                .unwrap_or_else(|| panic!("[{stage}] missing MirroredParent"));
            let child_id = scene
                .find_entity_by_name("HeroPbrCube")
                .unwrap_or_else(|| panic!("[{stage}] missing HeroPbrCube"));
            assert_eq!(
                scene.entities[&child_id].parent,
                Some(parent_id),
                "[{stage}] parent-child link lost"
            );

            // Positive determinant + outward CCW winding + exact mirrored world center (-1.5, 2.0, -1.0)
            assert!(
                scene.world_matrix(child_id).determinant() > 0.0,
                "[{stage}] world determinant must stay positive"
            );
            let aabb = scene.world_aabb(child_id).unwrap();
            assert!(
                (aabb.center() - Vec3::new(-1.5, 2.0, -1.0)).length() < 1e-3,
                "[{stage}] world center mismatch: {:?}",
                aabb.center()
            );
            let mesh = &scene.meshes[&scene.entities[&child_id].mesh_id.unwrap()].mesh;
            assert!(
                mesh.signed_volume() > 0.95,
                "[{stage}] outward CCW winding failed: vol={}",
                mesh.signed_volume()
            );
            // Verify non-trivial UVs preserved
            assert!(
                mesh.vertices.iter().any(|v| (v.uv[0] - 1.0).abs() < 1e-4 && (v.uv[1] - 1.0).abs() < 1e-4),
                "[{stage}] UV corner (1,1) missing"
            );
            assert!(
                mesh.vertices.iter().any(|v| v.uv[0].abs() < 1e-4 && v.uv[1].abs() < 1e-4),
                "[{stage}] UV corner (0,0) missing"
            );

            // Verify all PBR material properties & extensions
            let mat = &scene.materials[&scene.entities[&child_id].material_id.unwrap()];
            assert_eq!(mat.name, "Hero4MapMat");
            assert_eq!(mat.alpha_mode, AlphaMode::Mask);
            assert!((mat.alpha_cutoff - 0.42).abs() < 1e-4);
            assert!(mat.double_sided);
            assert!((mat.metallic - 0.78).abs() < 1e-4);
            assert!((mat.roughness - 0.31).abs() < 1e-4);
            assert!((mat.emissive[0] - 1.0).abs() < 1e-4);
            // glTF 2.0 emissiveFactor [1.0, 0.5, 0.2] is linear -> decoded to sRGB [1.0, 0.73536, 0.48453]
            assert!((mat.emissive[1] - 0.73536).abs() < 1e-3);
            assert!((mat.emissive[2] - 0.48453).abs() < 1e-3);
            assert!((mat.emissive_strength - 4.75).abs() < 1e-3);
            assert!((mat.clearcoat - 0.72).abs() < 1e-4);
            assert!((mat.clearcoat_roughness - 0.18).abs() < 1e-4);
            assert!((mat.transmission - 0.35).abs() < 1e-4);
            assert!((mat.ior - 1.56).abs() < 1e-4);

            // Verify all 4 PNG 2D textures: dimensions, sRGB/linear colorspace, and 100% exact RGBA8 pixels!
            let t_alb = &scene.textures[&mat.albedo_texture.expect("albedo_texture")];
            assert_eq!((t_alb.width, t_alb.height, t_alb.srgb), (4, 4, true));
            assert_eq!(t_alb.pixels, albedo_px, "[{stage}] albedo pixels mismatch");

            let t_nrm = &scene.textures[&mat.normal_texture.expect("normal_texture")];
            assert_eq!((t_nrm.width, t_nrm.height, t_nrm.srgb), (4, 2, false));
            assert_eq!(t_nrm.pixels, normal_px, "[{stage}] normal pixels mismatch");

            let t_mr = &scene.textures[&mat.metallic_roughness_texture.expect("mr_texture")];
            assert_eq!((t_mr.width, t_mr.height, t_mr.srgb), (2, 4, false));
            assert_eq!(t_mr.pixels, mr_px, "[{stage}] metallic_roughness pixels mismatch");

            let t_em = &scene.textures[&mat.emissive_texture.expect("emissive_texture")];
            assert_eq!((t_em.width, t_em.height, t_em.srgb), (3, 3, true));
            assert_eq!(t_em.pixels, emissive_px, "[{stage}] emissive pixels mismatch");
        };

        // Pass 1: Import authored GLB -> Scene
        let mut scene1 = Scene::new_empty("Pass1");
        gltf_io::import_gltf_bytes(&mut scene1, &orig_glb, None).expect("import pass 1");
        verify_scene(&scene1, "pass1_import");

        // Pass 2: Export Scene -> GLB -> Re-import Scene2 (verify 100% lossless round-trip!)
        let exported_glb = gltf_io::export_glb_bytes(&scene1).expect("export glb pass 2");
        let mut scene2 = Scene::new_empty("Pass2");
        gltf_io::import_gltf_bytes(&mut scene2, &exported_glb, None).expect("reimport pass 2");
        verify_scene(&scene2, "pass2_glb_roundtrip");

        // Pass 3: Verify BarySceneIR v1 also preserves all 4 PBR textures, clearcoat & hierarchy!
        let ir_json = export_bary_ir_json(&scene1).expect("export bary ir");
        let scene3 = import_bary_ir_json(&ir_json).expect("import bary ir");
        verify_scene(&scene3, "pass3_bary_ir_roundtrip");
    }

    #[test]
    fn gltf_khr_texture_transform_isolated_baking_never_pollutes_shared_mesh() {
        // Single quad mesh (4 vertices, 2 triangles) referenced by 2 nodes:
        // - Node "TransformedQuad" uses Mat0 with KHR_texture_transform (offset, scale, rotation=90 deg)
        // - Node "PlainQuad" uses Mat1 with identity UVs
        let positions: [[f32; 3]; 4] = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ];
        let uvs: [[f32; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let indices: [u16; 6] = [0, 1, 2, 0, 2, 3];

        let mut bin = Vec::new();
        let pos_off = bin.len();
        bin.extend_from_slice(bytemuck::cast_slice(&positions));
        let uv_off = bin.len();
        bin.extend_from_slice(bytemuck::cast_slice(&uvs));
        let idx_off = bin.len();
        bin.extend_from_slice(bytemuck::cast_slice(&indices));
        while !bin.len().is_multiple_of(4) {
            bin.push(0);
        }
        let png = encode_rgba_png(1, 1, &[255, 255, 255, 255]);
        let img_off = bin.len();
        bin.extend_from_slice(&png);

        let rot = std::f32::consts::FRAC_PI_2; // 90 deg CCW in glTF UV space
        let doc = serde_json::json!({
            "asset": { "version": "2.0" },
            "extensionsUsed": ["KHR_texture_transform"],
            "scene": 0,
            "scenes": [{ "nodes": [0, 1] }],
            "nodes": [
                { "name": "TransformedQuad", "mesh": 0 },
                { "name": "PlainQuad", "mesh": 1, "translation": [2.0, 0.0, 0.0] }
            ],
            "meshes": [
                { "primitives": [{ "attributes": { "POSITION": 0, "TEXCOORD_0": 1 }, "indices": 2, "material": 0 }] },
                { "primitives": [{ "attributes": { "POSITION": 0, "TEXCOORD_0": 1 }, "indices": 2, "material": 1 }] }
            ],
            "materials": [
                {
                    "name": "MatTransformed",
                    "pbrMetallicRoughness": {
                        "baseColorTexture": {
                            "index": 0,
                            "extensions": {
                                "KHR_texture_transform": {
                                    "offset": [0.25, 0.5],
                                    "scale": [2.0, 3.0],
                                    "rotation": rot
                                }
                            }
                        }
                    }
                },
                {
                    "name": "MatPlain",
                    "pbrMetallicRoughness": {
                        "baseColorTexture": { "index": 0 }
                    }
                }
            ],
            "textures": [{ "source": 0 }],
            "images": [{ "mimeType": "image/png", "bufferView": 3 }],
            "accessors": [
                { "bufferView": 0, "componentType": 5126, "count": 4, "type": "VEC3", "min": [0,0,0], "max": [1,1,0] },
                { "bufferView": 1, "componentType": 5126, "count": 4, "type": "VEC2" },
                { "bufferView": 2, "componentType": 5123, "count": 6, "type": "SCALAR" }
            ],
            "bufferViews": [
                { "buffer": 0, "byteOffset": pos_off, "byteLength": 48 },
                { "buffer": 0, "byteOffset": uv_off, "byteLength": 32 },
                { "buffer": 0, "byteOffset": idx_off, "byteLength": 12 },
                { "buffer": 0, "byteOffset": img_off, "byteLength": png.len() }
            ],
            "buffers": [{ "byteLength": bin.len() }]
        });
        let glb = build_glb(&doc, &bin);

        let mut scene = Scene::new_empty("KhrUvTest");
        gltf_io::import_gltf_bytes(&mut scene, &glb, None).expect("import KHR_texture_transform");

        let tf_eid = scene.find_entity_by_name("TransformedQuad").unwrap();
        let pl_eid = scene.find_entity_by_name("PlainQuad").unwrap();
        let tf_mid = scene.entities[&tf_eid].mesh_id.unwrap();
        let pl_mid = scene.entities[&pl_eid].mesh_id.unwrap();
        assert_ne!(tf_mid, pl_mid, "UV-transformed mesh must never share/pollute plain mesh");

        // PlainQuad UVs must remain exact identity
        let pl_mesh = &scene.meshes[&pl_mid].mesh;
        for (v, expected) in pl_mesh.vertices.iter().zip(&uvs) {
            assert!((v.uv[0] - expected[0]).abs() < 1e-5);
            assert!((v.uv[1] - expected[1]).abs() < 1e-5);
        }

        // TransformedQuad UVs must match exact Khronos M = T(0.25, 0.5) * R(pi/2) * S(2, 3):
        // u' = (u*2)*cos(pi/2) + (v*3)*sin(pi/2) + 0.25 = 3*v + 0.25
        // v' = -(u*2)*sin(pi/2) + (v*3)*cos(pi/2) + 0.5 = -2*u + 0.5
        let expected_tf_uvs = [
            [0.25, 0.5],   // (0, 0)
            [0.25, -1.5],  // (1, 0)
            [3.25, -1.5],  // (1, 1)
            [3.25, 0.5],   // (0, 1)
        ];
        let tf_mesh = &scene.meshes[&tf_mid].mesh;
        for (v, exp) in tf_mesh.vertices.iter().zip(&expected_tf_uvs) {
            assert!(
                (v.uv[0] - exp[0]).abs() < 1e-4 && (v.uv[1] - exp[1]).abs() < 1e-4,
                "UV mismatch: got {:?}, expected {:?}",
                v.uv,
                exp
            );
        }
    }

    #[test]
    fn gltf_dirty_meshes_non_indexed_missing_normals_uvs_degenerate_tris_strip_and_lines_never_panic() {
        // Primitive 0: Non-indexed Triangles, NO normals, NO UVs:
        //   tri 0: valid XY triangle (0,0,0)-(2,0,0)-(0,2,0)
        //   tri 1: collinear zero-area sliver (0,0,0)-(1,0,0)-(2,0,0) -> stripped!
        //   tri 2: collapsed point triangle (5,5,5)-(5,5,5)-(5,5,5) -> stripped!
        let p0_pos: [[f32; 3]; 9] = [
            [0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0],
            [0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0],
            [5.0, 5.0, 5.0], [5.0, 5.0, 5.0], [5.0, 5.0, 5.0],
        ];
        // Primitive 1: Non-indexed TriangleStrip (4 verts -> 2 valid triangles) with corrupted [0,0,0] normals
        let p1_pos: [[f32; 3]; 4] = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [1.0, 1.0, 0.0],
        ];
        let p1_zero_nrm: [[f32; 3]; 4] = [[0.0, 0.0, 0.0]; 4];
        // Primitive 2: Lines mode (non-surface -> cleanly skipped!)
        // Primitive 3: 100% degenerate triangle -> cleanly skipped!
        let p3_degen: [[f32; 3]; 3] = [[1.0, 1.0, 1.0]; 3];

        let mut bin = Vec::new();
        let o0 = bin.len();
        bin.extend_from_slice(bytemuck::cast_slice(&p0_pos));
        let o1 = bin.len();
        bin.extend_from_slice(bytemuck::cast_slice(&p1_pos));
        let o2 = bin.len();
        bin.extend_from_slice(bytemuck::cast_slice(&p1_zero_nrm));
        let o3 = bin.len();
        bin.extend_from_slice(bytemuck::cast_slice(&p3_degen));

        let doc = serde_json::json!({
            "asset": { "version": "2.0" },
            "scene": 0,
            "scenes": [{ "nodes": [0] }],
            "nodes": [{ "name": "DirtyScan", "mesh": 0 }],
            "meshes": [{
                "primitives": [
                    { "attributes": { "POSITION": 0 }, "mode": 4 },
                    { "attributes": { "POSITION": 1, "NORMAL": 2 }, "mode": 5 },
                    { "attributes": { "POSITION": 1 }, "mode": 1 },
                    { "attributes": { "POSITION": 3 }, "mode": 4 }
                ]
            }],
            "accessors": [
                { "bufferView": 0, "componentType": 5126, "count": 9, "type": "VEC3", "min": [0,0,0], "max": [5,5,5] },
                { "bufferView": 1, "componentType": 5126, "count": 4, "type": "VEC3", "min": [0,0,0], "max": [1,1,0] },
                { "bufferView": 2, "componentType": 5126, "count": 4, "type": "VEC3" },
                { "bufferView": 3, "componentType": 5126, "count": 3, "type": "VEC3", "min": [1,1,1], "max": [1,1,1] }
            ],
            "bufferViews": [
                { "buffer": 0, "byteOffset": o0, "byteLength": p0_pos.len() * 12 },
                { "buffer": 0, "byteOffset": o1, "byteLength": p1_pos.len() * 12 },
                { "buffer": 0, "byteOffset": o2, "byteLength": p1_zero_nrm.len() * 12 },
                { "buffer": 0, "byteOffset": o3, "byteLength": p3_degen.len() * 12 }
            ],
            "buffers": [{ "byteLength": bin.len() }]
        });
        let glb = build_glb(&doc, &bin);

        let mut scene = Scene::new_empty("DirtyScanScene");
        let ids = gltf_io::import_gltf_bytes(&mut scene, &glb, None).expect("import dirty glb cleanly");
        assert_eq!(ids.len(), 2, "only the 2 valid surface primitives should be created");

        // Prim 0: 1 surviving non-degenerate triangle with recomputed +Z normal
        let m0 = &scene.meshes[&scene.entities[&ids[0]].mesh_id.unwrap()].mesh;
        assert_eq!(m0.triangle_count(), 1);
        let d0 = m0.topology_diagnostics();
        assert_eq!(d0.degenerate_triangles, 0);
        assert_eq!(d0.non_finite_vertices, 0);
        assert!((m0.vertices[0].norm().z - 1.0).abs() < 1e-4, "expected recomputed +Z normal");

        // Prim 1: TriangleStrip expanded to 2 valid triangles, zero normals recomputed to +Z
        let m1 = &scene.meshes[&scene.entities[&ids[1]].mesh_id.unwrap()].mesh;
        assert_eq!(m1.triangle_count(), 2);
        let d1 = m1.topology_diagnostics();
        assert_eq!(d1.degenerate_triangles, 0);
        assert_eq!(d1.non_finite_vertices, 0);
        for v in &m1.vertices {
            assert!((v.norm().z - 1.0).abs() < 1e-4, "strip normal must be recomputed +Z, got {:?}", v.norm());
        }
    }

    #[test]
    fn gltf_khr_texture_transform_texcoord1_and_single_mesh_multi_prim_isolation() {
        // Single glTF mesh[0] with 2 primitives sharing POSITION/TEXCOORD_0/TEXCOORD_1:
        // - prim 0 uses Mat0 with KHR_texture_transform { texCoord: 1, offset: [0.5, 0.25], scale: [2.0, 2.0] }
        // - prim 1 uses Mat1 with default TEXCOORD_0 (no transform)
        let pos: [[f32; 3]; 3] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let uv0: [[f32; 2]; 3] = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
        let uv1: [[f32; 2]; 3] = [[0.1, 0.2], [0.3, 0.4], [0.5, 0.6]];
        let png = encode_rgba_png(1, 1, &[200, 150, 100, 255]);

        let mut bin = Vec::new();
        let o_pos = bin.len();
        bin.extend_from_slice(bytemuck::cast_slice(&pos));
        let o_uv0 = bin.len();
        bin.extend_from_slice(bytemuck::cast_slice(&uv0));
        let o_uv1 = bin.len();
        bin.extend_from_slice(bytemuck::cast_slice(&uv1));
        let o_img = bin.len();
        bin.extend_from_slice(&png);

        let doc = serde_json::json!({
            "asset": { "version": "2.0" },
            "extensionsUsed": ["KHR_texture_transform"],
            "scene": 0,
            "scenes": [{ "nodes": [0] }],
            "nodes": [{ "name": "DualPrim", "mesh": 0 }],
            "meshes": [{
                "primitives": [
                    { "attributes": { "POSITION": 0, "TEXCOORD_0": 1, "TEXCOORD_1": 2 }, "material": 0 },
                    { "attributes": { "POSITION": 0, "TEXCOORD_0": 1, "TEXCOORD_1": 2 }, "material": 1 }
                ]
            }],
            "materials": [
                {
                    "name": "Uv1Transformed",
                    "pbrMetallicRoughness": {
                        "baseColorTexture": {
                            "index": 0,
                            "extensions": {
                                "KHR_texture_transform": {
                                    "texCoord": 1,
                                    "offset": [0.5, 0.25],
                                    "scale": [2.0, 2.0]
                                }
                            }
                        }
                    }
                },
                {
                    "name": "Uv0Plain",
                    "pbrMetallicRoughness": {
                        "baseColorTexture": { "index": 0 }
                    }
                }
            ],
            "textures": [{ "source": 0 }],
            "images": [{ "mimeType": "image/png", "bufferView": 3 }],
            "accessors": [
                { "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3", "min": [0,0,0], "max": [1,1,0] },
                { "bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC2" },
                { "bufferView": 2, "componentType": 5126, "count": 3, "type": "VEC2" }
            ],
            "bufferViews": [
                { "buffer": 0, "byteOffset": o_pos, "byteLength": 36 },
                { "buffer": 0, "byteOffset": o_uv0, "byteLength": 24 },
                { "buffer": 0, "byteOffset": o_uv1, "byteLength": 24 },
                { "buffer": 0, "byteOffset": o_img, "byteLength": png.len() }
            ],
            "buffers": [{ "byteLength": bin.len() }]
        });
        let glb = build_glb(&doc, &bin);

        let mut scene = Scene::new_empty("TexCoord1Test");
        let ids = gltf_io::import_gltf_bytes(&mut scene, &glb, None).expect("import texcoord1");
        assert_eq!(ids.len(), 2);
        let m0 = &scene.meshes[&scene.entities[&ids[0]].mesh_id.unwrap()].mesh;
        let m1 = &scene.meshes[&scene.entities[&ids[1]].mesh_id.unwrap()].mesh;

        // Prim 0: TEXCOORD_1 * 2 + [0.5, 0.25] => [0.7, 0.65], [1.1, 1.05], [1.5, 1.45]
        let exp0 = [[0.7, 0.65], [1.1, 1.05], [1.5, 1.45]];
        for (v, e) in m0.vertices.iter().zip(&exp0) {
            assert!((v.uv[0] - e[0]).abs() < 1e-5 && (v.uv[1] - e[1]).abs() < 1e-5);
        }
        // Prim 1: untouched TEXCOORD_0
        for (v, e) in m1.vertices.iter().zip(&uv0) {
            assert!((v.uv[0] - e[0]).abs() < 1e-5 && (v.uv[1] - e[1]).abs() < 1e-5);
        }
    }

    #[test]
    fn stl_3mf_svg_blueprint_and_cpu_preview_work_without_gpu() {
        let studio = Scene::new_studio_default();
        let orig_tris = studio.total_triangles();
        assert!(orig_tris > 100);

        // 1. Binary STL export + roundtrip import
        let stl_path = std::env::temp_dir().join("bary_studio_test_cad.stl");
        export_asset(&studio, &stl_path).expect("export stl");
        let stl_bytes = std::fs::read(&stl_path).expect("read stl");
        assert_eq!(stl_bytes.len(), 84 + orig_tris * 50);
        let mut imported_stl = Scene::new_empty("StlImport");
        let stl_ids = import_asset(&mut imported_stl, &stl_path).expect("import stl");
        assert_eq!(stl_ids.len(), 1);
        assert_eq!(imported_stl.total_triangles(), orig_tris);
        let _ = std::fs::remove_file(&stl_path);

        // 2. Compressed 3MF OPC ZIP package
        let tmf_bytes = export_3mf_bytes(&studio).expect("export 3mf");
        assert!(tmf_bytes.starts_with(b"PK\x03\x04"), "3MF must be a valid ZIP archive");
        assert!(tmf_bytes.len() > 256);
        let tmf_str = String::from_utf8_lossy(&tmf_bytes);
        assert!(tmf_str.contains("[Content_Types].xml"));
        assert!(tmf_str.contains("3D/3dmodel.model"));

        // 3. Dimensioned 4-View Technical CAD SVG Blueprint
        let svg = export_svg_blueprint_string(&studio);
        assert!(svg.starts_with("<svg"));
        assert!(svg.contains("FRONT ELEVATION (XY)"));
        assert!(svg.contains("RIGHT ELEVATION (ZY)"));
        assert!(svg.contains("TOP PLAN (XZ)"));
        assert!(svg.contains("ISOMETRIC 3D SHADED"));
        assert!(svg.contains("BARY STUDIO · CAD BLUEPRINT"));

        // 4. Pure-CPU Zero-GPU Studio Preview (Single + 2x2 Quad-View)
        let rgba = render_cpu_studio_preview(&studio, 160, 120, false);
        assert_eq!(rgba.len(), 160 * 120 * 4);
        let quad = render_cpu_studio_preview(&studio, 160, 120, true);
        assert_eq!(quad.len(), 160 * 120 * 4);
        // Verify non-constant shaded scene pixels
        let first = &rgba[0..4];
        assert!(
            rgba.chunks_exact(4).any(|px| px != first),
            "CPU studio preview must render shaded geometry"
        );
    }

    #[test]
    fn float32_exr_and_npy_aov_writers_emit_spec_compliant_headers_and_payloads() {
        let w = 8u32;
        let h = 4u32;
        let n = (w * h) as usize;
        let r: Vec<f32> = (0..n).map(|i| i as f32 * 0.25).collect();
        let g: Vec<f32> = (0..n).map(|i| 1.5 + i as f32 * 0.1).collect(); // HDR > 1.0!
        let b: Vec<f32> = (0..n).map(|i| (i as f32).sin()).collect();
        let depth: Vec<f32> = (0..n).map(|i| 2.0 + i as f32 * 0.5).collect();
        let ids: Vec<u32> = (0..n).map(|i| (i as u32 % 5) + 1).collect();

        // 1. Multi-layer OpenEXR 2.0 (channels passed out of order to verify automatic ASCII sorting)
        let exr = encode_exr_f32(
            w,
            h,
            &[
                ExrChannel { name: "R", data: &r },
                ExrChannel { name: "G", data: &g },
                ExrChannel { name: "B", data: &b },
                ExrChannel { name: "depth.Z", data: &depth },
            ],
        )
        .expect("encode exr");
        assert_eq!(&exr[0..4], &[0x76, 0x2F, 0x31, 0x01], "OpenEXR magic");
        assert_eq!(u32::from_le_bytes(exr[4..8].try_into().unwrap()), 2, "OpenEXR v2");
        // Verify sorted channel order B < G < R < depth.Z in header
        let pos_b = exr.windows(2).position(|s| s == b"B\0").unwrap();
        let pos_g = exr.windows(2).position(|s| s == b"G\0").unwrap();
        let pos_r = exr.windows(2).position(|s| s == b"R\0").unwrap();
        let pos_dz = exr.windows(8).position(|s| s == b"depth.Z\0").unwrap();
        assert!(pos_b < pos_g && pos_g < pos_r && pos_r < pos_dz);
        // Verify exact HDR float32 payload size at tail of last scanline (row 3, depth.Z)
        let tail_val = f32::from_le_bytes(exr[exr.len() - 4..].try_into().unwrap());
        assert!((tail_val - depth[n - 1]).abs() < 1e-6);

        // Reject invalid channel dimensions or duplicates cleanly
        assert!(encode_exr_f32(w, h, &[ExrChannel { name: "R", data: &r[..4] }]).is_err());
        assert!(
            encode_exr_f32(
                w,
                h,
                &[ExrChannel { name: "R", data: &r }, ExrChannel { name: "R", data: &g }]
            )
            .is_err()
        );

        // 2. NumPy v1.0 .npy float32 & uint32
        let npy_f = encode_npy_f32(&[h as usize, w as usize], &depth).expect("encode npy f32");
        assert_eq!(&npy_f[0..8], b"\x93NUMPY\x01\x00");
        let hdr_len = u16::from_le_bytes([npy_f[8], npy_f[9]]) as usize;
        assert_eq!((10 + hdr_len) % 64, 0, "NPY header must be 64-byte aligned");
        assert_eq!(npy_f.len(), 10 + hdr_len + n * 4);
        let first_depth = f32::from_le_bytes(npy_f[10 + hdr_len..14 + hdr_len].try_into().unwrap());
        assert!((first_depth - depth[0]).abs() < 1e-6);

        let npy_u = encode_npy_u32(&[h as usize, w as usize], &ids).expect("encode npy u32");
        assert_eq!(&npy_u[0..8], b"\x93NUMPY\x01\x00");
        let hdr_u = u16::from_le_bytes([npy_u[8], npy_u[9]]) as usize;
        assert_eq!(
            u32::from_le_bytes(npy_u[10 + hdr_u..14 + hdr_u].try_into().unwrap()),
            ids[0]
        );
    }

    #[test]
    fn pure_rust_png_encoder_step_ap214_and_cpu_pathtracer_work_zero_gpu() {
        let studio = Scene::new_studio_default();

        // 1. ISO-10303-21 STEP AP214 export
        let step_txt = export_step_string(&studio);
        assert!(step_txt.starts_with("ISO-10303-21;"));
        assert!(step_txt.contains("AUTOMOTIVE_DESIGN"));
        assert!(step_txt.contains("CLOSED_SHELL"));
        assert!(step_txt.contains("MANIFOLD_SOLID_BREP") || step_txt.contains("FACETED_BREP"));
        assert!(step_txt.trim_end().ends_with("END-ISO-10303-21;"));

        // 2. Multi-core SAH-BVH2 CPU Path Tracer (non-black, valid RGBA8)
        let rgba = render_cpu_pathtrace(&studio, studio.active_camera(), 64, 48, 4, 3, true);
        assert_eq!(rgba.len(), 64 * 48 * 4);
        let mean_lum: f64 = rgba
            .chunks_exact(4)
            .map(|px| (0.2126 * px[0] as f64 + 0.7152 * px[1] as f64 + 0.0722 * px[2] as f64) / 255.0)
            .sum::<f64>()
            / (64 * 48) as f64;
        assert!(
            mean_lum > 0.01 && mean_lum < 0.99,
            "expected well-exposed CPU path trace, got mean_lum={mean_lum}"
        );

        // 3. Pure-Rust RGBA8 PNG encoder (valid signature, decodable back with identical pixels!)
        let png = encode_rgba8_png(64, 48, &rgba).expect("encode rgba8 png");
        assert_eq!(&png[0..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
        assert!(png.windows(4).any(|w| w == b"IHDR"));
        assert!(png.windows(4).any(|w| w == b"IDAT"));
        assert!(png.windows(4).any(|w| w == b"IEND"));
        #[cfg(feature = "full-io")]
        {
            let decoded = image::load_from_memory(&png)
                .expect("image crate must decode our pure-Rust PNG cleanly")
                .to_rgba8();
            assert_eq!(decoded.dimensions(), (64, 48));
            assert_eq!(decoded.as_raw().as_slice(), rgba.as_slice());
        }
    }

    #[cfg(feature = "full-io")]
    #[test]
    fn gltf_skeletal_skinning_and_animation_pose() {
        use bary_math::Vec3;

        // Triangle skinned to joint 0, whose animation moves it to (3.0, 2.0, -1.0) at t=0.0
        let positions: [[f32; 3]; 3] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let normals: [[f32; 3]; 3] = [[0.0, 0.0, 1.0]; 3];
        let joints: [[u16; 4]; 3] = [[0, 0, 0, 0]; 3];
        let weights: [[f32; 4]; 3] = [[1.0, 0.0, 0.0, 0.0]; 3];
        let indices: [u16; 3] = [0, 1, 2];
        let ibm: [f32; 16] = bary_math::Mat4::IDENTITY.to_cols_array();
        let times: [f32; 2] = [0.0, 1.0];
        let trans: [[f32; 3]; 2] = [[3.0, 2.0, -1.0], [10.0, 0.0, 0.0]];

        let mut bin = Vec::new();
        let pos_off = bin.len();
        bin.extend_from_slice(bytemuck::cast_slice(&positions));
        let nrm_off = bin.len();
        bin.extend_from_slice(bytemuck::cast_slice(&normals));
        let jnt_off = bin.len();
        bin.extend_from_slice(bytemuck::cast_slice(&joints));
        let wgt_off = bin.len();
        bin.extend_from_slice(bytemuck::cast_slice(&weights));
        let idx_off = bin.len();
        bin.extend_from_slice(bytemuck::cast_slice(&indices));
        while !bin.len().is_multiple_of(4) {
            bin.push(0);
        }
        let ibm_off = bin.len();
        bin.extend_from_slice(bytemuck::cast_slice(&ibm));
        let tim_off = bin.len();
        bin.extend_from_slice(bytemuck::cast_slice(&times));
        let trn_off = bin.len();
        bin.extend_from_slice(bytemuck::cast_slice(&trans));

        let doc = serde_json::json!({
            "asset": { "version": "2.0" },
            "scene": 0,
            "scenes": [{ "nodes": [0, 1] }],
            "nodes": [
                { "name": "SkinnedMesh", "mesh": 0, "skin": 0 },
                { "name": "Joint0", "translation": [0.0, 0.0, 0.0] }
            ],
            "skins": [{ "inverseBindMatrices": 5, "joints": [1] }],
            "animations": [{
                "samplers": [{ "input": 6, "interpolation": "LINEAR", "output": 7 }],
                "channels": [{ "sampler": 0, "target": { "node": 1, "path": "translation" } }]
            }],
            "meshes": [{
                "primitives": [{
                    "attributes": { "POSITION": 0, "NORMAL": 1, "JOINTS_0": 2, "WEIGHTS_0": 3 },
                    "indices": 4
                }]
            }],
            "accessors": [
                { "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3", "min": [0,0,0], "max": [1,1,0] },
                { "bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC3" },
                { "bufferView": 2, "componentType": 5123, "count": 3, "type": "VEC4" },
                { "bufferView": 3, "componentType": 5126, "count": 3, "type": "VEC4" },
                { "bufferView": 4, "componentType": 5123, "count": 3, "type": "SCALAR" },
                { "bufferView": 5, "componentType": 5126, "count": 1, "type": "MAT4" },
                { "bufferView": 6, "componentType": 5126, "count": 2, "type": "SCALAR", "min": [0.0], "max": [1.0] },
                { "bufferView": 7, "componentType": 5126, "count": 2, "type": "VEC3" }
            ],
            "bufferViews": [
                { "buffer": 0, "byteOffset": pos_off, "byteLength": 36 },
                { "buffer": 0, "byteOffset": nrm_off, "byteLength": 36 },
                { "buffer": 0, "byteOffset": jnt_off, "byteLength": 24 },
                { "buffer": 0, "byteOffset": wgt_off, "byteLength": 48 },
                { "buffer": 0, "byteOffset": idx_off, "byteLength": 6 },
                { "buffer": 0, "byteOffset": ibm_off, "byteLength": 64 },
                { "buffer": 0, "byteOffset": tim_off, "byteLength": 8 },
                { "buffer": 0, "byteOffset": trn_off, "byteLength": 24 }
            ],
            "buffers": [{ "byteLength": bin.len() }]
        });
        let glb = build_glb(&doc, &bin);
        let mut sc = Scene::new_empty("SkinTest");
        gltf_io::import_gltf_bytes(&mut sc, &glb, None).expect("import skinned glb");
        let eid = sc.find_entity_by_name("SkinnedMesh").expect("SkinnedMesh");
        let aabb = sc.world_aabb(eid).expect("aabb");
        assert!(
            (aabb.min - Vec3::new(3.0, 2.0, -1.0)).length() < 1e-4,
            "skinned min should follow animated joint0: {:?}",
            aabb.min
        );
        assert!(
            (aabb.max - Vec3::new(4.0, 3.0, -1.0)).length() < 1e-4,
            "skinned max should follow animated joint0: {:?}",
            aabb.max
        );
    }

    #[cfg(feature = "full-io")]
    #[test]
    fn gltf_khr_lights_punctual_roundtrip_and_gpu_instancing_share_mesh() {
        use bary_math::Vec3;
        use bary_scene::{Light, LightKind};

        // 1. KHR_lights_punctual roundtrip (Directional + Point + Spot)
        let mut src = Scene::new_studio_default();
        src.lights.clear();
        let lid1 = src.alloc_light_id();
        src.lights.insert(
            lid1,
            Light::directional(
                lid1,
                "SunKey",
                Vec3::new(-0.3, -0.8, -0.5).normalize(),
                [1.0, 0.92, 0.80],
                4.5,
            ),
        );
        let lid2 = src.alloc_light_id();
        src.lights.insert(
            lid2,
            Light::point(
                lid2,
                "RimPoint",
                Vec3::new(2.0, 3.0, -1.5),
                [0.5, 0.75, 1.0],
                12.0,
                25.0,
            ),
        );
        let lid3 = src.alloc_light_id();
        let mut sp = Light::point(
            lid3,
            "HeroSpot",
            Vec3::new(-1.0, 4.0, 2.0),
            [1.0, 0.6, 0.3],
            20.0,
            30.0,
        );
        sp.kind = LightKind::Spot;
        sp.direction = Vec3::new(0.2, -0.9, -0.3).normalize();
        sp.inner_cone_deg = 15.0;
        sp.outer_cone_deg = 32.0;
        src.lights.insert(lid3, sp);

        let glb = gltf_io::export_glb_bytes(&src).expect("export glb with punctual lights");
        let mut dst = Scene::new_empty("LightRoundtrip");
        gltf_io::import_gltf_bytes(&mut dst, &glb, None).expect("import glb with punctual lights");
        assert_eq!(dst.lights.len(), 3, "expected 3 imported punctual lights");
        let sun = dst.lights.values().find(|l| l.kind == LightKind::Directional).expect("sun");
        assert!((sun.intensity - 4.5).abs() < 1e-3);
        let spot = dst.lights.values().find(|l| l.kind == LightKind::Spot).expect("spot");
        assert!((spot.outer_cone_deg - 32.0).abs() < 0.2);

        // 2. EXT_mesh_gpu_instancing shares 1 MeshId across 3 instances
        let pos: [[f32; 3]; 3] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let idx: [u16; 3] = [0, 1, 2];
        let inst_t: [[f32; 3]; 3] = [[0.0, 0.0, 0.0], [5.0, 0.0, 0.0], [10.0, 2.0, 0.0]];
        let mut bin = Vec::new();
        bin.extend_from_slice(bytemuck::cast_slice(&pos));
        let idx_off = bin.len();
        bin.extend_from_slice(bytemuck::cast_slice(&idx));
        while !bin.len().is_multiple_of(4) {
            bin.push(0);
        }
        let it_off = bin.len();
        bin.extend_from_slice(bytemuck::cast_slice(&inst_t));
        let doc = serde_json::json!({
            "asset": { "version": "2.0" },
            "extensionsUsed": ["EXT_mesh_gpu_instancing"],
            "scene": 0,
            "scenes": [{ "nodes": [0] }],
            "nodes": [{
                "name": "Pebbles",
                "mesh": 0,
                "extensions": { "EXT_mesh_gpu_instancing": { "attributes": { "TRANSLATION": 2 } } }
            }],
            "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0 }, "indices": 1 }] }],
            "accessors": [
                { "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3", "min": [0,0,0], "max": [1,1,0] },
                { "bufferView": 1, "componentType": 5123, "count": 3, "type": "SCALAR" },
                { "bufferView": 2, "componentType": 5126, "count": 3, "type": "VEC3" }
            ],
            "bufferViews": [
                { "buffer": 0, "byteOffset": 0, "byteLength": 36 },
                { "buffer": 0, "byteOffset": idx_off, "byteLength": 6 },
                { "buffer": 0, "byteOffset": it_off, "byteLength": 36 }
            ],
            "buffers": [{ "byteLength": bin.len() }]
        });
        let inst_glb = build_glb(&doc, &bin);
        let mut isc = Scene::new_empty("InstTest");
        gltf_io::import_gltf_bytes(&mut isc, &inst_glb, None).expect("import gpu instancing glb");
        assert_eq!(isc.meshes.len(), 1, "all GPU instances must share 1 MeshId");
        let mesh_ents: Vec<_> = isc.entities.values().filter(|e| e.mesh_id.is_some()).collect();
        assert_eq!(mesh_ents.len(), 3, "expected 3 instanced entities");

        // 2b. Export compaction emits EXT_mesh_gpu_instancing for >= 4 shared-mesh sibling instances and round-trips 1:1
        let mut exp_sc = Scene::new_empty("ExportInst");
        let mat_id = exp_sc.add_material(bary_scene::PbrMaterial::default_clay(
            bary_scene::MaterialId(0),
            "BoltSteel",
        ));
        let first_eid = exp_sc.create_primitive_entity(
            "bolt_0",
            bary_geo::PrimitiveSpec::Cube { size: [0.2, 0.2, 0.2] },
            bary_math::Transform::from_translation(Vec3::new(0.0, 0.5, 0.0)),
            Some(mat_id),
            vec![],
        );
        let shared_mid = exp_sc.entities[&first_eid].mesh_id.unwrap();
        for i in 1..8usize {
            let eid = exp_sc.alloc_entity_id();
            let mut ent = exp_sc.entities[&first_eid].clone();
            ent.id = eid;
            ent.name = format!("bolt_{i}");
            ent.mesh_id = Some(shared_mid);
            ent.transform = bary_math::Transform {
                translation: Vec3::new(i as f32 * 1.5, 0.5, -(i as f32)),
                rotation: bary_math::Quat::from_rotation_y((i as f32) * 0.35),
                scale: Vec3::new(1.0, 1.0 + i as f32 * 0.1, 1.0),
            };
            exp_sc.entities.insert(eid, ent);
        }
        let compact_glb = gltf_io::export_glb_bytes(&exp_sc).expect("export instanced glb");
        let json_len = u32::from_le_bytes(compact_glb[12..16].try_into().unwrap()) as usize;
        let gltf_json: serde_json::Value =
            serde_json::from_slice(&compact_glb[20..20 + json_len]).expect("parse exported glb json");
        let exts = gltf_json["extensionsUsed"].as_array().expect("extensionsUsed");
        assert!(
            exts.iter().any(|v| v == "EXT_mesh_gpu_instancing"),
            "expected EXT_mesh_gpu_instancing in extensionsUsed: {exts:?}"
        );
        assert_eq!(gltf_json["meshes"].as_array().unwrap().len(), 1);
        let inst_nodes: Vec<_> = gltf_json["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|n| n.get("extensions").and_then(|e| e.get("EXT_mesh_gpu_instancing")).is_some())
            .collect();
        assert_eq!(inst_nodes.len(), 1, "all 8 bolts must compact into 1 EXT_mesh_gpu_instancing node");

        let mut rt_sc = Scene::new_empty("RoundTripInst");
        gltf_io::import_gltf_bytes(&mut rt_sc, &compact_glb, None).expect("re-import instanced glb");
        assert_eq!(rt_sc.meshes.len(), 1, "round-tripped bolts share 1 MeshId");
        let rt_mesh_ents: Vec<_> = rt_sc.entities.values().filter(|e| e.mesh_id.is_some()).collect();
        assert_eq!(rt_mesh_ents.len(), 8, "all 8 bolts restored with exact transforms");

        // 3. Multi-scene glTF 2.0 §3.5 imports ONLY `default_scene` (never merges secondary/asset scenes!)
        let multi_doc = serde_json::json!({
            "asset": { "version": "2.0" },
            "scene": 1,
            "scenes": [
                { "name": "HiddenAssets", "nodes": [0] },
                { "name": "ActiveSunset", "nodes": [1] }
            ],
            "nodes": [
                { "name": "BlockerWall", "mesh": 0 },
                { "name": "HeroPavilion", "mesh": 0 }
            ],
            "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0 }, "indices": 1 }] }],
            "accessors": [
                { "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3", "min": [0,0,0], "max": [1,1,0] },
                { "bufferView": 1, "componentType": 5123, "count": 3, "type": "SCALAR" }
            ],
            "bufferViews": [
                { "buffer": 0, "byteOffset": 0, "byteLength": 36 },
                { "buffer": 0, "byteOffset": idx_off, "byteLength": 6 }
            ],
            "buffers": [{ "byteLength": bin.len() }]
        });
        let multi_glb = build_glb(&multi_doc, &bin);
        let mut msc = Scene::new_empty("MultiScene");
        gltf_io::import_gltf_bytes(&mut msc, &multi_glb, None).expect("import multi-scene glb");
        assert!(msc.find_entity_by_name("HeroPavilion").is_some(), "default_scene node must exist");
        assert!(msc.find_entity_by_name("BlockerWall").is_none(), "non-default scene node must NOT be merged!");
    }
}
