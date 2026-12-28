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
pub use light::{
    EnvironmentSettings, LUMENS_PER_WATT, Light, LightKind, LightUnit, SkyModel, ToneMapper,
    decode_radiance_hdr,
};
pub use material::{AlphaMode, PbrMaterial, ProceduralSurface, TextureData};
pub use rig::{Bone, SkeletonRig, SkinWeights};
pub use scene::{Entity, MeshAsset, OverlapReport, Scene, SceneError, SceneRaycastHit, SpatialRelation};
pub use shader_nodes::{BakedPbrMaps, ShaderNodeGraph, ShaderPattern};

#[cfg(test)]
mod tests {
    use super::*;
    use bary_geo::PrimitiveSpec;
    use bary_math::{Ray, Transform, Vec3};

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
        let c = scene.create_primitive_entity("C", PrimitiveSpec::Cube { size: [1.0; 3] }, Transform::IDENTITY, None, vec![]);

        // Self-parent rejected
        assert!(matches!(scene.set_parent(a, Some(a)), Err(SceneError::ParentCycle(x, y)) if x == a && y == a));

        // Nonexistent parent rejected
        assert!(matches!(scene.set_parent(a, Some(EntityId(9999))), Err(SceneError::EntityNotFound(EntityId(9999)))));

        // Valid chain A -> B -> C
        scene.set_parent(b, Some(a)).unwrap();
        scene.set_parent(c, Some(b)).unwrap();

        // 2-node cycle (A under B) rejected
        assert!(scene.would_create_cycle(a, b));
        assert!(matches!(scene.set_parent(a, Some(b)), Err(SceneError::ParentCycle(_, _))));

        // 3-node deep cycle (A under C) rejected
        assert!(scene.would_create_cycle(a, c));
        assert!(matches!(scene.set_parent(a, Some(c)), Err(SceneError::ParentCycle(_, _))));

        // Valid reparenting (C directly under A) succeeds
        assert!(!scene.would_create_cycle(c, a));
        scene.set_parent(c, Some(a)).unwrap();
        assert_eq!(scene.entities[&c].parent, Some(a));

        // Even if corrupted JSON creates a cycle, world_matrix terminates cleanly without looping
        scene.entities.get_mut(&a).unwrap().parent = Some(b);
        let m = scene.world_matrix(a);
        assert!(m.is_finite());
    }

    #[test]
    fn transform_finite_and_zero_quat_guard_works() {
        let mut scene = Scene::new_empty("TransformGuardTest");
        let a = scene.create_primitive_entity("A", PrimitiveSpec::Cube { size: [1.0; 3] }, Transform::IDENTITY, None, vec![]);

        // Reject NaN translation
        let bad_pos = Transform {
            translation: Vec3::new(f32::NAN, 0.0, 0.0),
            ..Transform::IDENTITY
        };
        assert!(matches!(scene.set_entity_transform(a, bad_pos), Err(SceneError::InvalidTransform(_))));

        // Reject Inf scale
        let bad_scale = Transform {
            scale: Vec3::new(1.0, f32::INFINITY, 1.0),
            ..Transform::IDENTITY
        };
        assert!(matches!(scene.set_entity_transform(a, bad_scale), Err(SceneError::InvalidTransform(_))));

        // Reject zero-length quaternion
        let bad_quat = Transform {
            rotation: bary_math::Quat::from_xyzw(0.0, 0.0, 0.0, 0.0),
            ..Transform::IDENTITY
        };
        assert!(matches!(scene.set_entity_transform(a, bad_quat), Err(SceneError::InvalidTransform(_))));

        // Sanitized transform recovers cleanly
        let clean = bad_pos.sanitized();
        assert!(clean.is_finite());
        scene.set_entity_transform(a, clean).unwrap();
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

    #[test]
    fn deep_hierarchy_world_matrix_and_reparent_cycle_stress() {
        let mut scene = Scene::new_empty("DeepChain");
        let mut ids = Vec::new();
        for i in 0..32usize {
            let eid = scene.create_primitive_entity(
                format!("Link_{i}"),
                PrimitiveSpec::Cube { size: [0.2; 3] },
                Transform::from_translation(Vec3::new(0.0, 0.5, 0.0)),
                None,
                vec![],
            );
            if let Some(&prev) = ids.last() {
                scene.set_parent(eid, Some(prev)).unwrap();
            }
            ids.push(eid);
        }
        // Tip of 32-link chain should be at y = 32 * 0.5 = 16.0
        let tip = *ids.last().unwrap();
        let tip_world = scene.world_matrix(tip).transform_point3(Vec3::ZERO);
        assert!((tip_world.y - 16.0).abs() < 1e-3, "tip_world={tip_world:?}");

        // Attempting to parent root under tip (32-node cycle) must be rejected
        assert!(matches!(
            scene.set_parent(ids[0], Some(tip)),
            Err(SceneError::ParentCycle(_, _))
        ));
    }

    #[test]
    fn scene_overlap_mtv_separates_penetrating_entities_cleanly() {
        let mut scene = Scene::new_empty("MtvTest");
        let a = scene.create_primitive_entity(
            "BlockA",
            PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] },
            Transform::from_translation(Vec3::new(0.0, 0.5, 0.0)),
            None,
            vec!["hero".into()],
        );
        let _b = scene.create_primitive_entity(
            "BlockB",
            PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] },
            Transform::from_translation(Vec3::new(0.7, 0.5, 0.0)),
            None,
            vec!["hero".into()],
        );
        let overlaps = scene.check_overlaps(0.005, true);
        assert_eq!(overlaps.len(), 1);
        assert!((overlaps[0].penetration_depth - 0.3).abs() < 1e-3);

        // Apply MTV + small epsilon margin -> overlap disappears completely
        let mtv = Vec3::from_array(overlaps[0].mtv);
        let sep = mtv + mtv.normalize_or(Vec3::X) * 0.01;
        scene.entities.get_mut(&a).unwrap().transform.translation += sep;
        assert!(scene.check_overlaps(0.005, true).is_empty());
    }

    #[test]
    fn physical_light_units_match_blender_cycles_and_gltf_khr_punctual_1_to_1() {
        use std::f32::consts::PI;

        // 1. Point light: Blender 100W == glTF KHR_lights_punctual 5435.1413 cd == 100/(4*pi) W/sr
        let mut pt_w = Light::point(LightId(1), "PtW", Vec3::Y, [1.0; 3], 100.0, 50.0);
        pt_w.unit = LightUnit::Watts;
        let expected_wsr = 100.0 / (4.0 * PI);
        assert!((pt_w.effective_radiometric_intensity() - expected_wsr).abs() < 1e-4);

        let exported_cd = pt_w.to_khr_punctual_intensity();
        assert!((exported_cd - 5_435.141).abs() < 0.01, "expected 5435.14 cd, got {exported_cd}");

        let mut pt_cd = Light::point(LightId(2), "PtCd", Vec3::Y, [1.0; 3], exported_cd, 50.0);
        pt_cd.unit = LightUnit::Candela;
        assert!((pt_cd.effective_radiometric_intensity() - pt_w.effective_radiometric_intensity()).abs() < 1e-4);

        // 2. Directional Sun: Blender 5.0 W/m^2 == glTF KHR_lights_punctual 3415.0 lx
        let mut sun_w = Light::directional(LightId(3), "SunW", Vec3::NEG_Y, [1.0; 3], 5.0);
        sun_w.unit = LightUnit::Watts;
        assert!((sun_w.effective_radiometric_intensity() - 5.0).abs() < 1e-5);
        assert!((sun_w.to_khr_punctual_intensity() - 3415.0).abs() < 1e-3);

        let mut sun_lx = Light::directional(LightId(4), "SunLx", Vec3::NEG_Y, [1.0; 3], 3415.0);
        sun_lx.unit = LightUnit::Lux;
        assert!((sun_lx.effective_radiometric_intensity() - 5.0).abs() < 1e-5);

        // 3. Area light: Blender 500W 0.5x0.5m RectArea == 500 / (pi * 0.25) W/(sr*m^2)
        let mut area_w = Light::rect_area(
            LightId(5), "Softbox", Vec3::new(0.0, 2.0, 0.0), Vec3::ZERO, [0.5, 0.5], [1.0; 3], 500.0, false,
        );
        area_w.unit = LightUnit::Watts;
        assert!((area_w.effective_radiometric_intensity() - 500.0 / (PI * 0.25)).abs() < 1e-3);

        // 4. Legacy unit stays 100% unchanged
        let legacy = Light::point(LightId(6), "Legacy", Vec3::Y, [1.0; 3], 42.5, 20.0);
        assert_eq!(legacy.unit, LightUnit::Legacy);
        assert!((legacy.effective_radiometric_intensity() - 42.5).abs() < 1e-6);
        assert!((legacy.to_khr_punctual_intensity() - 42.5).abs() < 1e-6);
    }
}
