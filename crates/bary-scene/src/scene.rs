use crate::animation::{AnimationState, TrackTarget};
use crate::camera::Camera;
use crate::ids::{CameraId, EntityId, LightId, MaterialId, MeshId, TextureId};
use crate::light::{EnvironmentSettings, Light};
use crate::material::{PbrMaterial, TextureData};
use crate::rig::SkeletonRig;
use bary_geo::{
    BodyMotion, ClothState, ColliderShape, GeoNodeGraph, MeshBvh, PrimitiveSpec, RigidBodyState,
    SolverBody, TriMesh, step_rigid_bodies,
};
use bary_math::{Aabb, Mat4, Ray, Transform, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum SceneError {
    #[error("entity {0} not found")]
    EntityNotFound(EntityId),
    #[error("mesh {0} not found")]
    MeshNotFound(MeshId),
    #[error("material {0} not found")]
    MaterialNotFound(MaterialId),
    #[error("light {0} not found")]
    LightNotFound(LightId),
    #[error("camera {0} not found")]
    CameraNotFound(CameraId),
    #[error("reparenting entity {0} under {1} would create a cycle")]
    ParentCycle(EntityId, EntityId),
    #[error("invalid transform: {0}")]
    InvalidTransform(String),
    #[error("invalid argument: {0}")]
    InvalidArgument(String),
}

/// A scene node holding transform, hierarchy, optional mesh/material binding, and AI semantic tags.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entity {
    pub id: EntityId,
    pub name: String,
    pub parent: Option<EntityId>,
    pub transform: Transform,
    pub mesh_id: Option<MeshId>,
    pub material_id: Option<MaterialId>,
    pub primitive: Option<PrimitiveSpec>,
    #[serde(default)]
    pub geo_node_graph: Option<GeoNodeGraph>,
    #[serde(default)]
    pub rig: Option<SkeletonRig>,
    #[serde(default)]
    pub rigid_body: Option<RigidBodyState>,
    #[serde(default)]
    pub cloth: Option<ClothState>,
    pub visible: bool,
    pub locked: bool,
    pub tags: Vec<String>,
    #[serde(default)]
    pub metadata: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeshAsset {
    pub id: MeshId,
    pub name: String,
    pub mesh: TriMesh,
}

/// Raycast result in world space.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SceneRaycastHit {
    pub entity_id: EntityId,
    pub entity_name: String,
    pub distance: f32,
    pub triangle_index: u32,
    pub point: [f32; 3],
    pub normal: [f32; 3],
}

/// Reported overlap pair from `Scene::check_overlaps`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OverlapReport {
    pub entity_a: EntityId,
    pub name_a: String,
    pub entity_b: EntityId,
    pub name_b: String,
    pub overlap_size: [f32; 3],
    pub overlap_volume: f32,
    /// Minimum Translation Vector to push `entity_a` cleanly out of `entity_b`.
    #[serde(default)]
    pub mtv: [f32; 3],
    /// Minimum penetration depth along the MTV axis (meters).
    #[serde(default)]
    pub penetration_depth: f32,
}

/// Declarative semantic spatial relation for AI placement (`spatial_place_relative`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpatialRelation {
    OnTopOf,
    Under,
    LeftOf,
    RightOf,
    InFrontOf,
    Behind,
    CenterOn,
    AlignGround,
}

/// Complete headless 3D scene state with deterministic ordering & lazy BVH/world-matrix caches.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Scene {
    pub name: String,
    pub entities: BTreeMap<EntityId, Entity>,
    pub meshes: BTreeMap<MeshId, MeshAsset>,
    pub materials: BTreeMap<MaterialId, PbrMaterial>,
    pub textures: BTreeMap<TextureId, TextureData>,
    pub lights: BTreeMap<LightId, Light>,
    pub cameras: BTreeMap<CameraId, Camera>,
    pub active_camera: CameraId,
    pub environment: EnvironmentSettings,
    #[serde(default)]
    pub animation: AnimationState,
    #[serde(default = "default_gravity")]
    pub gravity: [f32; 3],
    next_id: u64,
    #[serde(default)]
    pub version: u64,
    #[serde(skip)]
    bvh_cache: Vec<(MeshId, u64, MeshBvh)>,
}

impl Default for Scene {
    fn default() -> Self {
        Self::new_empty("Untitled")
    }
}

impl Scene {
    pub fn new_empty(name: impl Into<String>) -> Self {
        let cam_id = CameraId(1);
        let default_mat_id = MaterialId(2);
        let mut cameras = BTreeMap::new();
        cameras.insert(cam_id, Camera::default_perspective(cam_id));
        let mut materials = BTreeMap::new();
        materials.insert(
            default_mat_id,
            PbrMaterial::default_clay(default_mat_id, "DefaultClay"),
        );
        Self {
            name: name.into(),
            entities: BTreeMap::new(),
            meshes: BTreeMap::new(),
            materials,
            textures: BTreeMap::new(),
            lights: BTreeMap::new(),
            cameras,
            active_camera: cam_id,
            environment: EnvironmentSettings::default(),
            animation: AnimationState::default(),
            gravity: [0.0, -9.81, 0.0],
            next_id: 10,
            version: 1,
            bvh_cache: Vec::new(),
        }
    }

    /// Creates an attractive ready-to-render default studio scene (similar to Blender startup, but richer).
    pub fn new_studio_default() -> Self {
        let mut scene = Self::new_empty("Bary Studio");

        // Studio three-point lighting
        let key_id = scene.alloc_light_id();
        scene.lights.insert(
            key_id,
            Light::directional(
                key_id,
                "SunKeyLight",
                Vec3::new(-0.55, -0.78, -0.35),
                [1.0, 0.96, 0.90],
                3.2,
            ),
        );
        let fill_id = scene.alloc_light_id();
        scene.lights.insert(
            fill_id,
            Light::point(
                fill_id,
                "CoolFillLight",
                Vec3::new(-4.5, 3.2, 4.0),
                [0.65, 0.80, 1.0],
                14.0,
                18.0,
            ),
        );
        let rim_id = scene.alloc_light_id();
        scene.lights.insert(
            rim_id,
            Light::point(
                rim_id,
                "WarmRimLight",
                Vec3::new(3.5, 3.0, -4.5),
                [1.0, 0.72, 0.45],
                18.0,
                18.0,
            ),
        );

        // Materials
        let mat_floor = scene.add_material(PbrMaterial {
            id: MaterialId(0),
            name: "StudioFloor".into(),
            base_color: [0.22, 0.24, 0.27, 1.0],
            metallic: 0.05,
            roughness: 0.65,
            ..PbrMaterial::default_clay(MaterialId(0), "StudioFloor")
        });
        let mat_copper = scene.add_material(PbrMaterial {
            id: MaterialId(0),
            name: "BrushedCopper".into(),
            base_color: [0.92, 0.56, 0.36, 1.0],
            metallic: 0.92,
            roughness: 0.22,
            ..PbrMaterial::default_clay(MaterialId(0), "BrushedCopper")
        });
        let mat_cobalt = scene.add_material(PbrMaterial {
            id: MaterialId(0),
            name: "CobaltCeramic".into(),
            base_color: [0.18, 0.48, 0.86, 1.0],
            metallic: 0.08,
            roughness: 0.28,
            clearcoat: 0.6,
            ..PbrMaterial::default_clay(MaterialId(0), "CobaltCeramic")
        });
        let mat_gold = scene.add_material(PbrMaterial {
            id: MaterialId(0),
            name: "PolishedGold".into(),
            base_color: [0.98, 0.80, 0.32, 1.0],
            metallic: 0.98,
            roughness: 0.14,
            ..PbrMaterial::default_clay(MaterialId(0), "PolishedGold")
        });

        // Floor pedestal (placed at y = -0.002 to sit cleanly beneath the y = 0 reference grid)
        scene.create_primitive_entity(
            "StudioFloor",
            PrimitiveSpec::Plane {
                width: 16.0,
                depth: 16.0,
                subdivisions_x: 1,
                subdivisions_z: 1,
            },
            Transform::from_translation(Vec3::new(0.0, -0.002, 0.0)),
            Some(mat_floor),
            vec!["environment".into(), "floor".into()],
        );

        // Hero beveled-feel composition: Pedestal cube + floating gold torus + cobalt sphere
        scene.create_primitive_entity(
            "HeroCube",
            PrimitiveSpec::Cube {
                size: [1.4, 1.4, 1.4],
            },
            Transform::from_euler_deg(Vec3::new(0.0, 0.7, 0.0), Vec3::new(0.0, 22.0, 0.0), Vec3::ONE),
            Some(mat_cobalt),
            vec!["hero".into(), "sculpture".into()],
        );

        scene.create_primitive_entity(
            "CopperSphere",
            PrimitiveSpec::UvSphere {
                radius: 0.65,
                segments: 48,
                rings: 24,
            },
            Transform::from_translation(Vec3::new(-1.85, 0.65, 0.65)),
            Some(mat_copper),
            vec!["hero".into(), "sphere".into()],
        );

        scene.create_primitive_entity(
            "GoldTorus",
            PrimitiveSpec::Torus {
                major_radius: 0.62,
                minor_radius: 0.22,
                major_segments: 48,
                minor_segments: 24,
            },
            Transform::from_euler_deg(
                Vec3::new(1.75, 0.85, 0.4),
                Vec3::new(55.0, -25.0, 15.0),
                Vec3::ONE,
            ),
            Some(mat_gold),
            vec!["hero".into(), "torus".into()],
        );

        scene.bump_version();
        scene
    }

    #[inline]
    pub fn bump_version(&mut self) {
        self.version = self.version.wrapping_add(1).max(1);
    }

    fn alloc_raw(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn alloc_entity_id(&mut self) -> EntityId {
        EntityId(self.alloc_raw())
    }

    pub fn alloc_mesh_id(&mut self) -> MeshId {
        MeshId(self.alloc_raw())
    }

    pub fn alloc_material_id(&mut self) -> MaterialId {
        MaterialId(self.alloc_raw())
    }

    pub fn alloc_light_id(&mut self) -> LightId {
        LightId(self.alloc_raw())
    }

    pub fn alloc_camera_id(&mut self) -> CameraId {
        CameraId(self.alloc_raw())
    }

    pub fn alloc_texture_id(&mut self) -> TextureId {
        TextureId(self.alloc_raw())
    }

    /// Ensure future allocated IDs are strictly greater than `id` (used by IR / project importers).
    pub fn reserve_id_above(&mut self, id: u64) {
        if self.next_id <= id {
            self.next_id = id.saturating_add(1);
        }
    }

    pub fn add_mesh(&mut self, name: impl Into<String>, mesh: TriMesh) -> MeshId {
        let id = self.alloc_mesh_id();
        self.meshes.insert(
            id,
            MeshAsset {
                id,
                name: name.into(),
                mesh,
            },
        );
        self.bump_version();
        id
    }

    pub fn add_material(&mut self, mut mat: PbrMaterial) -> MaterialId {
        let id = if mat.id.0 == 0 || self.materials.contains_key(&mat.id) {
            self.alloc_material_id()
        } else {
            mat.id
        };
        mat.id = id;
        self.materials.insert(id, mat);
        self.bump_version();
        id
    }

    pub fn add_texture(&mut self, mut tex: TextureData) -> TextureId {
        let id = if tex.id.0 == 0 || self.textures.contains_key(&tex.id) {
            self.alloc_texture_id()
        } else {
            tex.id
        };
        tex.id = id;
        self.textures.insert(id, tex);
        self.bump_version();
        id
    }

    /// Bake and bind a procedural `ShaderNodeGraph` onto an existing material.
    pub fn apply_shader_graph(
        &mut self,
        material_id: MaterialId,
        graph: crate::shader_nodes::ShaderNodeGraph,
    ) -> Result<(), SceneError> {
        if !self.materials.contains_key(&material_id) {
            return Err(SceneError::MaterialNotFound(material_id));
        }
        let baked = graph.bake();
        let albedo_id = self.add_texture(baked.albedo);
        let normal_id = self.add_texture(baked.normal);
        let mr_id = self.add_texture(baked.metallic_roughness);
        let mat = self.materials.get_mut(&material_id).unwrap();
        mat.base_color = [1.0, 1.0, 1.0, 1.0];
        mat.metallic = 1.0;
        mat.roughness = 1.0;
        mat.albedo_texture = Some(albedo_id);
        mat.normal_texture = Some(normal_id);
        mat.metallic_roughness_texture = Some(mr_id);
        mat.shader_graph = Some(graph);
        self.bump_version();
        Ok(())
    }

    pub fn create_primitive_entity(
        &mut self,
        name: impl Into<String>,
        spec: PrimitiveSpec,
        transform: Transform,
        material_id: Option<MaterialId>,
        tags: Vec<String>,
    ) -> EntityId {
        let name_str = name.into();
        let mesh = spec.build();
        let mesh_id = self.add_mesh(format!("{name_str}_Mesh"), mesh);
        let mat_id = material_id.or_else(|| self.materials.keys().next().copied());
        let id = self.alloc_entity_id();
        self.entities.insert(
            id,
            Entity {
                id,
                name: name_str,
                parent: None,
                transform,
                mesh_id: Some(mesh_id),
                material_id: mat_id,
                primitive: Some(spec),
                geo_node_graph: None,
                rig: None,
                rigid_body: None,
                cloth: None,
                visible: true,
                locked: false,
                tags,
                metadata: serde_json::Value::Null,
            },
        );
        self.bump_version();
        id
    }

    /// Find entities by exact name or tag (helpful for AI queries without fragile implicit context).
    pub fn find_entity_by_name(&self, name: &str) -> Option<EntityId> {
        self.entities
            .values()
            .find(|e| e.name == name)
            .map(|e| e.id)
    }

    pub fn find_entities_by_tag(&self, tag: &str) -> Vec<EntityId> {
        self.entities
            .values()
            .filter(|e| e.tags.iter().any(|t| t == tag))
            .map(|e| e.id)
            .collect()
    }

    pub fn active_camera(&self) -> &Camera {
        self.cameras
            .get(&self.active_camera)
            .or_else(|| self.cameras.values().next())
            .expect("scene always contains at least one camera")
    }

    pub fn active_camera_mut(&mut self) -> &mut Camera {
        let id = self.active_camera;
        if self.cameras.contains_key(&id) {
            self.cameras.get_mut(&id).unwrap()
        } else {
            self.cameras.values_mut().next().unwrap()
        }
    }

    /// Check whether setting `entity`'s parent to `new_parent` would introduce a cycle.
    pub fn would_create_cycle(&self, entity: EntityId, new_parent: EntityId) -> bool {
        let mut cursor = Some(new_parent);
        let mut visited: Vec<EntityId> = Vec::new();
        while let Some(cur) = cursor {
            if cur == entity || visited.contains(&cur) {
                return true;
            }
            visited.push(cur);
            cursor = self.entities.get(&cur).and_then(|e| e.parent);
        }
        false
    }

    /// Safely set or clear an entity's parent, rejecting missing entities and hierarchy cycles.
    pub fn set_parent(
        &mut self,
        entity: EntityId,
        new_parent: Option<EntityId>,
    ) -> Result<(), SceneError> {
        if !self.entities.contains_key(&entity) {
            return Err(SceneError::EntityNotFound(entity));
        }
        if let Some(pid) = new_parent {
            if !self.entities.contains_key(&pid) {
                return Err(SceneError::EntityNotFound(pid));
            }
            if self.would_create_cycle(entity, pid) {
                return Err(SceneError::ParentCycle(entity, pid));
            }
        }
        self.entities.get_mut(&entity).unwrap().parent = new_parent;
        self.bump_version();
        Ok(())
    }

    /// Safely set an entity's local transform after enforcing finite translation/scale and non-zero quaternion.
    pub fn set_entity_transform(
        &mut self,
        entity: EntityId,
        mut transform: Transform,
    ) -> Result<(), SceneError> {
        transform.validate().map_err(SceneError::InvalidTransform)?;
        transform.rotation = transform.rotation.normalize();
        let ent = self
            .entities
            .get_mut(&entity)
            .ok_or(SceneError::EntityNotFound(entity))?;
        ent.transform = transform;
        self.bump_version();
        Ok(())
    }

    /// Compute full world transform matrix by walking parent chain (cycle-safe even on corrupted graphs).
    pub fn world_matrix(&self, id: EntityId) -> Mat4 {
        let mut chain = Vec::new();
        let mut visited: Vec<EntityId> = Vec::new();
        let mut cur = Some(id);
        while let Some(cid) = cur {
            if visited.contains(&cid) || chain.len() >= 128 {
                break;
            }
            visited.push(cid);
            if let Some(ent) = self.entities.get(&cid) {
                chain.push(ent.transform.to_mat4());
                cur = ent.parent;
            } else {
                break;
            }
        }
        let mut mat = Mat4::IDENTITY;
        for m in chain.into_iter().rev() {
            mat *= m;
        }
        mat
    }

    /// Check effective visibility including ancestor visibility (cycle-safe).
    pub fn is_effectively_visible(&self, id: EntityId) -> bool {
        let mut visited: Vec<EntityId> = Vec::new();
        let mut cur = Some(id);
        while let Some(cid) = cur {
            if visited.contains(&cid) || visited.len() > 128 {
                break;
            }
            visited.push(cid);
            let Some(ent) = self.entities.get(&cid) else {
                return false;
            };
            if !ent.visible {
                return false;
            }
            cur = ent.parent;
        }
        true
    }

    /// Compute tight world-space AABB for an entity (using its transformed mesh vertices).
    pub fn world_aabb(&self, id: EntityId) -> Option<Aabb> {
        let ent = self.entities.get(&id)?;
        let mat = self.world_matrix(id);
        if let Some(mesh_id) = ent.mesh_id
            && let Some(asset) = self.meshes.get(&mesh_id) {
                let mut aabb = Aabb::EMPTY;
                for v in &asset.mesh.vertices {
                    aabb.expand_point(mat.transform_point3(v.pos()));
                }
                if aabb.is_valid() {
                    return Some(aabb);
                }
            }
        Some(Aabb::from_point(mat.transform_point3(Vec3::ZERO)))
    }

    /// Compute combined world AABB of all visible mesh entities (optionally filtering out `floor` tag).
    pub fn scene_bounds(&self, include_floor: bool) -> Aabb {
        let mut total = Aabb::EMPTY;
        for (&id, ent) in &self.entities {
            if !self.is_effectively_visible(id) || ent.mesh_id.is_none() {
                continue;
            }
            if !include_floor && ent.tags.iter().any(|t| t == "floor" || t == "environment") {
                continue;
            }
            if let Some(b) = self.world_aabb(id) {
                total.expand_aabb(b);
            }
        }
        if !total.is_valid() && !include_floor {
            return self.scene_bounds(true);
        }
        total
    }

    /// Ensure cached SAH BVH is up-to-date for a mesh.
    pub fn get_or_build_bvh(&mut self, mesh_id: MeshId) -> Option<&MeshBvh> {
        let mesh_gen = self.meshes.get(&mesh_id)?.mesh.generation;
        if let Some(idx) = self.bvh_cache.iter().position(|(id, _, _)| *id == mesh_id) {
            if self.bvh_cache[idx].1 != mesh_gen {
                let bvh = MeshBvh::build(&self.meshes.get(&mesh_id)?.mesh);
                self.bvh_cache[idx] = (mesh_id, mesh_gen, bvh);
            }
            return Some(&self.bvh_cache[idx].2);
        }
        let bvh = MeshBvh::build(&self.meshes.get(&mesh_id)?.mesh);
        self.bvh_cache.push((mesh_id, mesh_gen, bvh));
        self.bvh_cache.last().map(|(_, _, bvh)| bvh)
    }

    /// Exact BVH-accelerated world-space raycast across all visible entities.
    pub fn raycast(&mut self, ray: &Ray, max_distance: f32) -> Option<SceneRaycastHit> {
        let candidates: Vec<(EntityId, String, MeshId, Mat4)> = self
            .entities
            .values()
            .filter(|e| self.is_effectively_visible(e.id) && e.mesh_id.is_some())
            .map(|e| (e.id, e.name.clone(), e.mesh_id.unwrap(), self.world_matrix(e.id)))
            .collect();

        let mut best_dist = max_distance;
        let mut best: Option<SceneRaycastHit> = None;

        for (eid, ename, mesh_id, world_mat) in candidates {
            let Some(inv_mat) = (world_mat.determinant().abs() > 1e-8).then(|| world_mat.inverse())
            else {
                continue;
            };
            let local_ray = ray.transformed_by(inv_mat);
            // Make sure BVH exists
            let _ = self.get_or_build_bvh(mesh_id);
            let Some((_, _, bvh)) = self.bvh_cache.iter().find(|(id, _, _)| *id == mesh_id) else {
                continue;
            };
            let Some(asset) = self.meshes.get(&mesh_id) else {
                continue;
            };
            if let Some(hit) = bvh.intersect_ray(&asset.mesh, &local_ray, 1e-4, f32::INFINITY) {
                let world_pt = world_mat.transform_point3(hit.point);
                let dist = (world_pt - ray.origin).dot(ray.direction);
                if dist >= 0.0 && dist < best_dist {
                    best_dist = dist;
                    let normal_mat = inv_mat.transpose();
                    let world_n = normal_mat
                        .transform_vector3(hit.normal)
                        .normalize_or(Vec3::Y);
                    best = Some(SceneRaycastHit {
                        entity_id: eid,
                        entity_name: ename,
                        distance: dist,
                        triangle_index: hit.triangle_index,
                        point: world_pt.to_array(),
                        normal: world_n.to_array(),
                    });
                }
            }
        }
        best
    }

    /// Detect overlapping visible mesh entities (ignoring parent-child pairs if desired).
    pub fn check_overlaps(&self, epsilon: f32, ignore_environment: bool) -> Vec<OverlapReport> {
        let items: Vec<(EntityId, String, Aabb)> = self
            .entities
            .values()
            .filter(|e| {
                self.is_effectively_visible(e.id)
                    && e.mesh_id.is_some()
                    && (!ignore_environment
                        || !e.tags.iter().any(|t| t == "floor" || t == "environment"))
            })
            .filter_map(|e| self.world_aabb(e.id).map(|b| (e.id, e.name.clone(), b)))
            .collect();

        let mut reports = Vec::new();
        for i in 0..items.len() {
            for j in (i + 1)..items.len() {
                if items[i].2.overlaps(&items[j].2, epsilon)
                    && let Some(inter) = items[i].2.intersection(&items[j].2) {
                        let vol = inter.volume();
                        if vol > epsilon * epsilon * epsilon {
                            let sz = inter.size();
                            let d = items[i].2.center() - items[j].2.center();
                            let (mtv, penetration_depth) = if sz.x <= sz.y && sz.x <= sz.z {
                                let sign = if d.x >= 0.0 { 1.0 } else { -1.0 };
                                ([sign * sz.x, 0.0, 0.0], sz.x)
                            } else if sz.y <= sz.z {
                                let sign = if d.y >= 0.0 { 1.0 } else { -1.0 };
                                ([0.0, sign * sz.y, 0.0], sz.y)
                            } else {
                                let sign = if d.z >= 0.0 { 1.0 } else { -1.0 };
                                ([0.0, 0.0, sign * sz.z], sz.z)
                            };
                            reports.push(OverlapReport {
                                entity_a: items[i].0,
                                name_a: items[i].1.clone(),
                                entity_b: items[j].0,
                                name_b: items[j].1.clone(),
                                overlap_size: sz.to_array(),
                                overlap_volume: vol,
                                mtv,
                                penetration_depth,
                            });
                        }
                    }
            }
        }
        reports
    }

    /// Compute the exact world-space translation delta required to place `source` relative to `target`.
    pub fn compute_relative_placement_delta(
        &self,
        source: EntityId,
        target: Option<EntityId>,
        relation: SpatialRelation,
        gap: f32,
    ) -> Result<Vec3, SceneError> {
        let src_box = self
            .world_aabb(source)
            .ok_or(SceneError::EntityNotFound(source))?;
        let src_center = src_box.center();

        if relation == SpatialRelation::AlignGround {
            return Ok(Vec3::new(0.0, gap - src_box.min.y, 0.0));
        }

        let target_id = target.ok_or_else(|| {
            SceneError::InvalidArgument("target entity is required for this relation".into())
        })?;
        let tgt_box = self
            .world_aabb(target_id)
            .ok_or(SceneError::EntityNotFound(target_id))?;
        let tgt_center = tgt_box.center();

        let delta = match relation {
            SpatialRelation::OnTopOf => Vec3::new(
                tgt_center.x - src_center.x,
                (tgt_box.max.y + gap) - src_box.min.y,
                tgt_center.z - src_center.z,
            ),
            SpatialRelation::Under => Vec3::new(
                tgt_center.x - src_center.x,
                (tgt_box.min.y - gap) - src_box.max.y,
                tgt_center.z - src_center.z,
            ),
            SpatialRelation::LeftOf => Vec3::new(
                (tgt_box.min.x - gap) - src_box.max.x,
                tgt_box.min.y - src_box.min.y,
                tgt_center.z - src_center.z,
            ),
            SpatialRelation::RightOf => Vec3::new(
                (tgt_box.max.x + gap) - src_box.min.x,
                tgt_box.min.y - src_box.min.y,
                tgt_center.z - src_center.z,
            ),
            SpatialRelation::InFrontOf => Vec3::new(
                tgt_center.x - src_center.x,
                tgt_box.min.y - src_box.min.y,
                (tgt_box.max.z + gap) - src_box.min.z,
            ),
            SpatialRelation::Behind => Vec3::new(
                tgt_center.x - src_center.x,
                tgt_box.min.y - src_box.min.y,
                (tgt_box.min.z - gap) - src_box.max.z,
            ),
            SpatialRelation::CenterOn => tgt_center - src_center,
            SpatialRelation::AlignGround => unreachable!(),
        };
        Ok(delta)
    }

    pub fn total_triangles(&self) -> usize {
        self.entities
            .values()
            .filter(|e| self.is_effectively_visible(e.id))
            .filter_map(|e| e.mesh_id)
            .filter_map(|mid| self.meshes.get(&mid))
            .map(|m| m.mesh.triangle_count())
            .sum()
    }

    pub fn total_vertices(&self) -> usize {
        self.entities
            .values()
            .filter(|e| self.is_effectively_visible(e.id))
            .filter_map(|e| e.mesh_id)
            .filter_map(|mid| self.meshes.get(&mid))
            .map(|m| m.mesh.vertex_count())
            .sum()
    }

    /// Evaluate all keyframe animation tracks at `time` seconds and update any skinned rigs.
    pub fn evaluate_animation(&mut self, time: f32) {
        self.animation.current_time = time;
        let tracks = self.animation.tracks.clone();
        let mut dirty_rigs: Vec<EntityId> = Vec::new();

        for track in &tracks {
            let Some(val) = track.sample(time) else {
                continue;
            };
            match track.target {
                TrackTarget::EntityTranslation { entity_id } => {
                    if let Some(e) = self.entities.get_mut(&entity_id) {
                        e.transform.translation = Vec3::new(val[0], val[1], val[2]);
                    }
                }
                TrackTarget::EntityRotationEuler { entity_id } => {
                    if let Some(e) = self.entities.get_mut(&entity_id) {
                        e.transform.set_euler_deg(Vec3::new(val[0], val[1], val[2]));
                    }
                }
                TrackTarget::EntityScale { entity_id } => {
                    if let Some(e) = self.entities.get_mut(&entity_id) {
                        e.transform.scale = Vec3::new(val[0].max(0.001), val[1].max(0.001), val[2].max(0.001));
                    }
                }
                TrackTarget::MaterialBaseColor { material_id } => {
                    if let Some(m) = self.materials.get_mut(&material_id) {
                        m.base_color = val;
                    }
                }
                TrackTarget::MaterialEmissiveStrength { material_id } => {
                    if let Some(m) = self.materials.get_mut(&material_id) {
                        m.emissive_strength = val[0].max(0.0);
                    }
                }
                TrackTarget::LightIntensity { light_id } => {
                    if let Some(l) = self.lights.get_mut(&light_id) {
                        l.intensity = val[0].max(0.0);
                    }
                }
                TrackTarget::CameraPosition { camera_id } => {
                    if let Some(c) = self.cameras.get_mut(&camera_id) {
                        c.position = Vec3::new(val[0], val[1], val[2]);
                    }
                }
                TrackTarget::CameraTarget { camera_id } => {
                    if let Some(c) = self.cameras.get_mut(&camera_id) {
                        c.target = Vec3::new(val[0], val[1], val[2]);
                    }
                }
                TrackTarget::BoneRotationEuler {
                    entity_id,
                    bone_index,
                } => {
                    if let Some(e) = self.entities.get_mut(&entity_id)
                        && let Some(ref mut rig) = e.rig
                            && let Some(b) = rig.bones.get_mut(bone_index) {
                                b.pose_rotation_deg = Vec3::new(val[0], val[1], val[2]);
                                if !dirty_rigs.contains(&entity_id) {
                                    dirty_rigs.push(entity_id);
                                }
                            }
                }
            }
        }

        for eid in dirty_rigs {
            self.update_skinned_mesh(eid);
        }
        self.bump_version();
    }

    /// Re-evaluate Linear Blend Skinning for a rigged entity and upload to its `MeshAsset`.
    pub fn update_skinned_mesh(&mut self, entity_id: EntityId) {
        let deformed = self
            .entities
            .get(&entity_id)
            .and_then(|e| e.rig.as_ref().map(|r| (e.mesh_id, r.evaluate_skinned_mesh())));
        if let Some((Some(mid), mesh)) = deformed
            && let Some(asset) = self.meshes.get_mut(&mid) {
                asset.mesh = mesh;
            }
        self.bump_version();
    }

    /// Step all Rigid Bodies and XPBD Cloth simulations forward by `dt` seconds.
    pub fn step_physics(&mut self, dt: f32) {
        let gravity = Vec3::from_array(self.gravity);

        // 1. Step Rigid Bodies
        let mut solver_bodies = Vec::new();
        for (&eid, ent) in &self.entities {
            if let Some(ref rb) = ent.rigid_body {
                solver_bodies.push(SolverBody {
                    id: eid.0,
                    pos: ent.transform.translation,
                    vel: Vec3::from_array(rb.velocity),
                    inv_mass: if rb.motion == BodyMotion::Dynamic && rb.mass > 0.0 {
                        1.0 / rb.mass
                    } else {
                        0.0
                    },
                    restitution: rb.restitution,
                    friction: rb.friction,
                    collider: rb.collider,
                });
            }
        }
        if !solver_bodies.is_empty() {
            step_rigid_bodies(&mut solver_bodies, gravity, 0.0, dt);
            for sb in &solver_bodies {
                if let Some(ent) = self.entities.get_mut(&EntityId(sb.id)) {
                    ent.transform.translation = sb.pos;
                    if let Some(ref mut rb) = ent.rigid_body {
                        rb.velocity = sb.vel.to_array();
                    }
                }
            }
        }

        // Collect spherical obstacles for cloth collision (any sphere-collider rigid body or non-cloth sphere mesh!)
        let mut sphere_obstacles: Vec<(Vec3, f32)> = Vec::new();
        for (&eid, ent) in &self.entities {
            if !ent.visible || ent.cloth.is_some() || ent.tags.iter().any(|t| t == "floor" || t == "environment") {
                continue;
            }
            if let Some(ref rb) = ent.rigid_body
                && let ColliderShape::Sphere { radius } = rb.collider {
                    sphere_obstacles.push((ent.transform.translation, radius));
                    continue;
                }
            if let Some(b) = self.world_aabb(eid) {
                let he = b.half_extents();
                let r = (he.x.min(he.y).min(he.z)).max(0.2);
                sphere_obstacles.push((b.center(), r));
            }
        }

        // 2. Step XPBD Cloth meshes
        let cloth_ids: Vec<EntityId> = self
            .entities
            .values()
            .filter(|e| e.cloth.is_some() && e.mesh_id.is_some())
            .map(|e| e.id)
            .collect();
        for cid in cloth_ids {
            let world_mat = self.world_matrix(cid);
            let inv_world = if world_mat.determinant().abs() > 1e-8 {
                world_mat.inverse()
            } else {
                Mat4::IDENTITY
            };
            let local_obstacles: Vec<(Vec3, f32)> = sphere_obstacles
                .iter()
                .map(|&(c, r)| (inv_world.transform_point3(c), r))
                .collect();
            let local_floor_y = inv_world.transform_point3(Vec3::ZERO).y;

            let mesh_id = self.entities[&cid].mesh_id.unwrap();
            let mut cloth = self.entities.get_mut(&cid).unwrap().cloth.take().unwrap();
            if let Some(asset) = self.meshes.get_mut(&mesh_id) {
                cloth.step(&mut asset.mesh, gravity, local_floor_y, &local_obstacles, dt);
            }
            self.entities.get_mut(&cid).unwrap().cloth = Some(cloth);
        }

        self.bump_version();
    }
}

fn default_gravity() -> [f32; 3] {
    [0.0, -9.81, 0.0]
}
