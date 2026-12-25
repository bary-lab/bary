//! Industrial 3D asset interoperability: glTF 2.0 (.glb/.gltf), Wavefront (.obj),
//! Pixar OpenUSD ASCII (.usda), canonical `BarySceneIR v1` (.bary.json), and
//! self-contained Bary Web HTML showcase export.

pub mod bary_ir;
pub mod gltf_io;
pub mod obj;
pub mod usd;
pub mod web_export;

pub use bary_ir::{
    BARY_SCENE_IR_SCHEMA, BARY_SCENE_IR_VERSION, BaryAlphaMode, BaryCamera, BaryEnvironment,
    BaryGeometry, BaryGeometryKind, BaryLight, BaryLightKind, BaryMaterial, BaryNode, BaryPhysics,
    BarySceneIR, BarySceneMeta, export_bary_ir_file, export_bary_ir_json, export_scene_to_bary_ir,
    import_bary_ir_file, import_bary_ir_json, import_bary_ir_to_scene,
};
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

/// Auto-dispatch import based on file extension (`.glb`, `.gltf`, `.obj`, `.usda`).
pub fn import_asset(scene: &mut Scene, path: impl AsRef<Path>) -> Result<Vec<EntityId>, IoError> {
    let path = path.as_ref();
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "glb" | "gltf" => gltf_io::import_gltf(scene, path),
        "obj" => obj::import_obj(scene, path),
        "usda" | "usd" => usd::import_usda(scene, path),
        _ => Err(IoError::UnsupportedFormat(ext)),
    }
}

/// Auto-dispatch export based on file extension (`.glb`, `.obj`, `.usda`, `.bary.json`, `.html`).
pub fn export_asset(scene: &Scene, path: impl AsRef<Path>) -> Result<(), IoError> {
    let path = path.as_ref();
    let lower = path.to_string_lossy().to_ascii_lowercase();
    if lower.ends_with(".bary.json") {
        bary_ir::export_bary_ir_file(scene, path)?;
        return Ok(());
    }
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "glb" => gltf_io::export_glb(scene, path),
        "obj" => obj::export_obj(scene, path),
        "usda" => usd::export_usda(scene, path),
        "html" | "htm" => {
            let html = web_export::export_scene_to_bary_web_html(scene, &scene.name)?;
            if let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
            {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(path, html)?;
            Ok(())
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
        let studio = Scene::new_studio_default();
        let html = export_scene_to_bary_web_html(&studio, "Bary Studio Showcase").unwrap();
        assert!(html.len() < 40_960, "expected < 40 KB, got {} bytes", html.len());
        assert!(html.contains("<!DOCTYPE html>"));
        assert!(html.contains(r#"id="bary-scene-ir""#));
        assert!(html.contains(r#""schema":"bary.scene.v1""#));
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
}
