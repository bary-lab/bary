//! Industrial 3D asset interoperability: glTF 2.0 (.glb/.gltf), Wavefront (.obj),
//! and Pixar OpenUSD ASCII (.usda).

pub mod gltf_io;
pub mod obj;
pub mod usd;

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

/// Auto-dispatch export based on file extension (`.glb`, `.obj`, `.usda`).
pub fn export_asset(scene: &Scene, path: impl AsRef<Path>) -> Result<(), IoError> {
    let path = path.as_ref();
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "glb" => gltf_io::export_glb(scene, path),
        "obj" => obj::export_obj(scene, path),
        "usda" => usd::export_usda(scene, path),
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
}
