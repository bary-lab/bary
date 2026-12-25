//! Headless 3D scene graph, assets, lighting, camera, and spatial reasoning.

pub mod animation;
pub mod camera;
pub mod ids;
pub mod light;
pub mod material;
pub mod rig;
pub mod scene;
pub mod shader_nodes;

pub use animation::{AnimationState, AnimationTrack, InterpolationMode, Keyframe, TrackTarget};
pub use camera::Camera;
pub use ids::{CameraId, EntityId, LightId, MaterialId, MeshId, TextureId};
pub use light::{EnvironmentSettings, Light, LightKind, SkyModel, ToneMapper};
pub use material::{PbrMaterial, ProceduralSurface, TextureData};
pub use rig::{Bone, SkeletonRig, SkinWeights};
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

    #[test]
    fn keyframe_animation_and_skeletal_skinning_evaluate_smoothly() {
        let mut scene = Scene::new_studio_default();
        let cyl = scene.create_primitive_entity(
            "RiggedArm",
            PrimitiveSpec::Cylinder {
                radius: 0.25,
                height: 2.0,
                segments: 16,
            },
            Transform::from_translation(Vec3::new(0.0, 1.0, 0.0)),
            None,
            vec!["rigged".into()],
        );
        let mesh = scene
            .meshes
            .get(&scene.entities[&cyl].mesh_id.unwrap())
            .unwrap()
            .mesh
            .clone();
        let rig = SkeletonRig::auto_bind_chain(
            &mesh,
            &[
                ("Root".into(), Vec3::new(0.0, -1.0, 0.0)),
                ("Mid".into(), Vec3::new(0.0, 0.0, 0.0)),
                ("Tip".into(), Vec3::new(0.0, 1.0, 0.0)),
            ],
        );
        scene.entities.get_mut(&cyl).unwrap().rig = Some(rig);

        // Animate mid bone bending 0° -> 60° over 2 seconds
        scene.animation.add_keyframe(
            TrackTarget::BoneRotationEuler {
                entity_id: cyl,
                bone_index: 1,
            },
            Keyframe {
                time: 0.0,
                value: [0.0, 0.0, 0.0, 0.0],
                interpolation: InterpolationMode::CubicBezier,
            },
        );
        scene.animation.add_keyframe(
            TrackTarget::BoneRotationEuler {
                entity_id: cyl,
                bone_index: 1,
            },
            Keyframe {
                time: 2.0,
                value: [0.0, 0.0, 60.0, 0.0],
                interpolation: InterpolationMode::CubicBezier,
            },
        );

        let rest_box = scene.world_aabb(cyl).unwrap();
        scene.evaluate_animation(2.0);
        let bent_box = scene.world_aabb(cyl).unwrap();
        // Bending around +Z shifts the top of the arm strongly along -X
        assert!(bent_box.min.x < rest_box.min.x - 0.35, "rest={rest_box:?}, bent={bent_box:?}");
    }
}
