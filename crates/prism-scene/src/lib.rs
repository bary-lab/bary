//! Headless 3D scene graph, assets, lighting, camera, and spatial reasoning.

pub mod camera;
pub mod ids;
pub mod light;
pub mod material;
pub mod scene;
pub mod shader_nodes;

pub use camera::Camera;
pub use ids::{CameraId, EntityId, LightId, MaterialId, MeshId, TextureId};
pub use light::{EnvironmentSettings, Light, LightKind};
pub use material::{PbrMaterial, TextureData};
pub use scene::{Entity, MeshAsset, OverlapReport, Scene, SceneError, SceneRaycastHit, SpatialRelation};
pub use shader_nodes::{BakedPbrMaps, ShaderNodeGraph, ShaderPattern};

#[cfg(test)]
mod tests {
    use super::*;
    use prism_geo::PrimitiveSpec;
    use prism_math::{Ray, Transform, Vec3};

    #[test]
    fn studio_scene_raycast_and_spatial_placement() {
        let mut scene = Scene::new_studio_default();
        let cube_id = scene.find_entity_by_name("HeroCube").expect("HeroCube exists");

        // Place a brand-new sphere exactly on top of HeroCube with zero gap
        let top_sphere = scene.create_primitive_entity(
            "TopSphere",
            PrimitiveSpec::UvSphere {
                radius: 0.4,
                segments: 24,
                rings: 12,
            },
            Transform::from_translation(Vec3::new(5.0, 5.0, 5.0)),
            None,
            vec!["prop".into()],
        );
        let delta = scene
            .compute_relative_placement_delta(top_sphere, Some(cube_id), SpatialRelation::OnTopOf, 0.0)
            .unwrap();
        scene.entities.get_mut(&top_sphere).unwrap().transform.translation += delta;

        let cube_box = scene.world_aabb(cube_id).unwrap();
        let sphere_box = scene.world_aabb(top_sphere).unwrap();
        assert!((sphere_box.min.y - cube_box.max.y).abs() < 1e-4);
        assert!((sphere_box.center().x - cube_box.center().x).abs() < 1e-4);

        // No overlap between touching objects
        let overlaps = scene.check_overlaps(1e-3, true);
        assert!(overlaps.is_empty(), "expected no overlaps, got {:?}", overlaps);

        // Raycast from above hits TopSphere first
        let ray = Ray::new(Vec3::new(0.0, 10.0, 0.0), Vec3::NEG_Y);
        let hit = scene.raycast(&ray, 50.0).expect("ray should hit TopSphere");
        assert_eq!(hit.entity_id, top_sphere);
    }

    #[test]
    fn parent_cycle_detection_works() {
        let mut scene = Scene::new_empty("CycleTest");
        let a = scene.create_primitive_entity("A", PrimitiveSpec::Cube { size: [1.0; 3] }, Transform::IDENTITY, None, vec![]);
        let b = scene.create_primitive_entity("B", PrimitiveSpec::Cube { size: [1.0; 3] }, Transform::IDENTITY, None, vec![]);
        scene.entities.get_mut(&b).unwrap().parent = Some(a);
        assert!(scene.would_create_cycle(a, b));
        assert!(scene.would_create_cycle(a, a));
        assert!(!scene.would_create_cycle(b, a));
    }
}
